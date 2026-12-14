#include "browser_core/auto_archive.h"

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "base/command_line.h"
#include "base/functional/bind.h"
#include "base/functional/function_ref.h"
#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/timer/wall_clock_timer.h"
#include "browser_core/agent_session.h"
#include "browser_core/archive_rule.h"
#include "browser_core/downloads.h"
#include "browser_core/handed.h"
#include "browser_core/host.h"
#include "browser_core/profiles.h"
#include "browser_core/session.h"
#include "browser_core/space.h"
#include "browser_core/sync_spaces.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_keyed_service_factory.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "components/keyed_service/core/keyed_service.h"
#include "components/performance_manager/public/graph/page_node.h"
#include "components/performance_manager/public/performance_manager.h"
#include "components/pref_registry/pref_registry_syncable.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/web_contents.h"

namespace browser_core {

namespace {

constexpr char kArchiveAfterSwitch[] = "archive-tabs-after";
constexpr char kLittleArchiveAfterSwitch[] = "archive-little-after";

constexpr char kArchiveAfter[] = "browser_core.archive_after";
constexpr char kSortTabs[] = "browser_core.sort_tabs";

class PrefsFactory : public ProfileKeyedServiceFactory {
 public:
  static PrefsFactory* GetInstance() {
    static base::NoDestructor<PrefsFactory> instance;
    return instance.get();
  }

  PrefsFactory() : ProfileKeyedServiceFactory("BrowserCoreAutoArchive") {}

 private:
  std::unique_ptr<KeyedService> BuildServiceInstanceForBrowserContext(
      content::BrowserContext* context) const override {
    return nullptr;
  }

  void RegisterProfilePrefs(user_prefs::PrefRegistrySyncable* registry) override {
    registry->RegisterDoublePref(kArchiveAfter, 0);
    registry->RegisterBooleanPref(kSortTabs, true);
  }
};

bool g_default_read = false;

std::optional<base::TimeDelta> Given(const char* name) {
  int seconds = 0;
  const std::string value = base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII(name);
  if (base::StringToInt(value, &seconds) && seconds > 0) {
    return base::Seconds(seconds);
  }
  return std::nullopt;
}

std::optional<base::TimeDelta> ArchiveAfter(Profile* profile) {
  static const std::optional<base::TimeDelta> given = Given(kArchiveAfterSwitch);
  return given ? given : ProfileArchiveAfter(profile);
}

std::optional<base::TimeDelta> ArchiveAfter(const Space& space) {
  if (ProfileExpected(space.profile())) {
    return std::nullopt;
  }
  return ArchiveAfter(ProfileFor(space.profile()));
}

void ForEachDueDownload(base::FunctionRef<void(bc_id, base::Time)> each) {
  ForEachEndedDownload([&](bc_id id, Profile* profile, base::Time ended) {
    const std::optional<base::Time> due = archive_rule::DueAt(ended, ArchiveAfter(profile));
    if (due) {
      each(id, *due);
    }
  });
}

base::TimeDelta LittleArchiveAfter() {
  static const std::optional<base::TimeDelta> given = Given(kLittleArchiveAfterSwitch);
  return given.value_or(UserSettings().little_archive_after);
}

void ForEachUnusedLittle(base::FunctionRef<void(Window*, base::Time)> each) {
  const base::TimeDelta after = LittleArchiveAfter();
  for (Window* window : Window::All()) {
    if (window->little() && !window->active() && !window->closing()) {
      each(window, window->inactive_since() + after);
    }
  }
}

base::WallClockTimer& Timer() {
  static base::NoDestructor<base::WallClockTimer> timer;
  return *timer;
}

bool g_schedule_posted = false;

void ForEachUnseen(base::FunctionRef<void(bc_id, Tab*, base::Time)> each) {
  if (!sync_spaces::Heard()) {
    return;
  }
  const std::map<bc_id, base::Time> elsewhere = sync_spaces::ShownElsewhere();
  for (Space* space : Space::All()) {
    const std::optional<base::TimeDelta> after =
        archive_rule::InSpace(space->agent().has_value(), ArchiveAfter(*space));
    for (bc_id id : std::vector<bc_id>(space->today())) {
      Tab* tab = Tab::Get(id);
      if (!tab || Window::Showing(id) || Window::Picturing(id)) {
        continue;
      }
      auto shown = elsewhere.find(id);
      const std::optional<base::Time> due = archive_rule::ShownElsewhere(
          archive_rule::DueAt(tab->last_seen(), after),
          shown != elsewhere.end() ? std::optional(shown->second) : std::nullopt);
      if (due) {
        each(id, tab, *due);
      }
    }
  }
}

void Schedule();

bool g_archived = false;

void NoteChanged() {
  if (Host().archive_note_changed) {
    Host().archive_note_changed(Host().context);
  }
}

bool CanArchive(const Tab& tab) {
  const bool held = IsHeld(tab.id()) || handed::Of(tab.id()) ||
                    (Host().tab_has_draft && Host().tab_has_draft(Host().context, tab.id()));
  content::WebContents* contents = tab.web_contents();
  if (!contents) {
    return !tab.waiting_for_profile() && archive_rule::CanArchive({.held = held});
  }
  auto page = performance_manager::PerformanceManager::GetPrimaryPageNodeForWebContents(contents);
  if (!page) {
    return false;
  }
  const Tab::Captures capture = tab.captures();
  return archive_rule::CanArchive({
      .edited = page->HadUserEdits(),
      .asks_before_leaving = tab.AsksBeforeLeaving(),
      .in_call = page->UsesWebRTC(),
      .recording =
          capture.camera || capture.microphone || capture.screen || contents->IsBeingCaptured(),
      .audible = contents->IsCurrentlyAudible(),
      .picture_in_picture =
          contents->HasPictureInPictureVideo() || contents->HasPictureInPictureDocument(),
      .held = held,
  });
}

void ArchiveDue() {
  if (browser_shutdown::IsTryingToQuit()) {
    return;
  }
  const base::Time now = base::Time::Now();
  std::vector<bc_id> due;
  ForEachUnseen([&](bc_id id, Tab* tab, base::Time at) {
    if (at > now) {
      return;
    }
    tab->set_last_seen(now);
    if (CanArchive(*tab)) {
      due.push_back(id);
    }
  });
  for (bc_id id : due) {
    Window::CloseForArchive(id);
  }
  std::vector<bc_id> little;
  ForEachUnusedLittle([&](Window* window, base::Time at) {
    if (at > now) {
      return;
    }
    const Space* space = Space::FromId(window->space());
    if (space && std::ranges::any_of(space->today(), [](bc_id id) {
          const Tab* tab = Tab::Get(id);
          return tab && !CanArchive(*tab);
        })) {
      window->set_inactive_since(now);
    } else {
      little.push_back(window->id());
    }
  });
  for (bc_id id : little) {
    if (Window* window = Window::FromId(id)) {
      window->CloseUnused();
    }
  }
  std::vector<bc_id> downloads;
  ForEachDueDownload([&](bc_id id, base::Time at) {
    if (at <= now) {
      downloads.push_back(id);
    }
  });
  for (bc_id id : downloads) {
    ActOnDownload(id, BC_DOWNLOAD_REMOVE);
  }
  if (!due.empty() && !g_archived) {
    g_archived = true;
    if (!UserSettings().archive_noted) {
      NoteChanged();
    }
  }
  Schedule();
}

void Schedule() {
  g_schedule_posted = false;
  std::optional<base::Time> next;
  ForEachUnseen([&](bc_id, Tab*, base::Time due) { next = next ? std::min(*next, due) : due; });
  ForEachUnusedLittle([&](Window*, base::Time due) { next = next ? std::min(*next, due) : due; });
  ForEachDueDownload([&](bc_id, base::Time due) { next = next ? std::min(*next, due) : due; });
  if (next) {
    Timer().Start(FROM_HERE, *next, base::BindOnce(&ArchiveDue));
  } else {
    Timer().Stop();
  }
}

}

void RegisterArchivePrefs() {
  PrefsFactory::GetInstance();
}

void GiveArchiveDefault(Profile* profile) {
  PrefService* prefs = profile->GetOriginalProfile()->GetPrefs();
  if (g_default_read && !prefs->HasPrefPath(kArchiveAfter)) {
    prefs->SetDouble(kArchiveAfter, UserSettings().archive_after.InSecondsF());
  }
}

void ArchiveDefaultRead() {
  g_default_read = true;
  for (Profile* profile : g_browser_process->profile_manager()->GetLoadedProfiles()) {
    GiveArchiveDefault(profile);
  }
}

std::optional<base::TimeDelta> ProfileArchiveAfter(Profile* profile) {
  const double seconds =
      profile ? profile->GetOriginalProfile()->GetPrefs()->GetDouble(kArchiveAfter) : 0;
  return archive_rule::FromPref(seconds, UserSettings().archive_after);
}

bool SetProfileArchiveAfter(Profile* profile, std::optional<base::TimeDelta> after) {
  if (!profile || (after && !after->is_positive())) {
    return false;
  }
  profile->GetOriginalProfile()->GetPrefs()->SetDouble(
      kArchiveAfter, after ? after->InSecondsF() : archive_rule::kNever);
  ScheduleAutoArchive();
  return true;
}

bool ProfileSortTabs(Profile* profile) {
  return profile && profile->GetOriginalProfile()->GetPrefs()->GetBoolean(kSortTabs);
}

bool SetProfileSortTabs(Profile* profile, bool on) {
  if (!profile) {
    return false;
  }
  profile->GetOriginalProfile()->GetPrefs()->SetBoolean(kSortTabs, on);
  return true;
}

bool ArchiveNoteShown() {
  return g_archived && !UserSettings().archive_noted;
}

void DismissArchiveNote() {
  if (!ArchiveNoteShown()) {
    return;
  }
  UserSettings().archive_noted = true;
  SessionChanged();
  NoteChanged();
}

void ScheduleAutoArchive() {
  if (g_schedule_posted) {
    return;
  }
  g_schedule_posted = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, base::BindOnce(&Schedule));
}

}
