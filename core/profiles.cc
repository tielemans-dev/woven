#include "browser_core/profiles.h"

#include <algorithm>
#include <map>
#include <memory>
#include <set>
#include <utility>
#include <vector>

#include "base/barrier_closure.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/i18n/language_tag_list_helper.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/auto_archive.h"
#include "browser_core/downloads.h"
#include "browser_core/extensions.h"
#include "browser_core/favorites.h"
#include "browser_core/history_deletions.h"
#include "browser_core/host.h"
#include "browser_core/mini_player_default.h"
#include "browser_core/search.h"
#include "browser_core/session.h"
#include "browser_core/space.h"
#include "browser_core/system_engine.h"
#include "browser_core/webrtc.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/delete_profile_helper.h"
#include "chrome/browser/profiles/keep_alive/profile_keep_alive_types.h"
#include "chrome/browser/profiles/keep_alive/scoped_profile_keep_alive.h"
#include "chrome/browser/profiles/nuke_profile_directory_utils.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_attributes_entry.h"
#include "chrome/browser/profiles/profile_attributes_storage.h"
#include "chrome/browser/profiles/profile_destroyer.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/profiles/profile_metrics.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "chrome/browser/ui/browser_window/public/browser_collection.h"
#include "chrome/browser/ui/browser_window/public/browser_collection_observer.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/browser_window/public/profile_browser_collection.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/zoom/chrome_zoom_level_prefs.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/browser/cookie_settings.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/pref_names.h"
#include "components/language/core/browser/language_prefs.h"
#include "components/language/core/browser/pref_names.h"
#include "components/spellcheck/browser/pref_names.h"
#include "ui/base/l10n/l10n_util.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/base_window.h"

#if BUILDFLAG(IS_MAC)
#include "browser_core/platform/keychain.h"
#endif

namespace browser_core {

namespace {

std::map<std::string, std::unique_ptr<ScopedProfileKeepAlive>>& Used() {
  static base::NoDestructor<std::map<std::string, std::unique_ptr<ScopedProfileKeepAlive>>> used;
  return *used;
}

std::map<std::string, bc_id>& Ids() {
  static base::NoDestructor<std::map<std::string, bc_id>> ids;
  return *ids;
}

base::FilePath PathOf(const std::string& dir) {
  ProfileManager* manager = g_browser_process->profile_manager();
  return manager ? manager->user_data_dir().AppendASCII(dir) : base::FilePath();
}

void ReportChanged() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce([] {
        if (Host().spaces_changed) {
          Host().spaces_changed(Host().context);
        }
      }));
}

std::set<std::string>& Expected() {
  static base::NoDestructor<std::set<std::string>> expected;
  return *expected;
}
std::set<std::string>& Late() {
  static base::NoDestructor<std::set<std::string>> late;
  return *late;
}
base::RepeatingCallback<void(const std::string&, Profile*)>& Arrived() {
  static base::NoDestructor<base::RepeatingCallback<void(const std::string&, Profile*)>> arrived;
  return *arrived;
}

void OnLoaded(const std::string& dir, base::OnceClosure loaded, Profile* profile) {
  const bool quitting =
      browser_shutdown::IsTryingToQuit() || browser_shutdown::HasShutdownStarted();
  if (profile && !quitting) {
    UseProfile(profile);
  }
  Expected().erase(dir);
  if (Late().erase(dir) && !quitting && Arrived()) {
    Arrived().Run(dir, profile);
  }
  std::move(loaded).Run();
}

class SessionEnd : public ProfileObserver,
                   public BrowserCollectionObserver,
                   public TabStripModelObserver {
 public:
  explicit SessionEnd(Profile* profile) : profile_(profile) {
    observation_.Observe(profile);
    if (ProfileBrowserCollection* browsers = ProfileBrowserCollection::GetForProfile(profile)) {
      browsers_.Observe(browsers);
    }
  }

  bool BrowserClosing() { return TabStripModelObserver::IsObservingAny(this); }

  void OnProfileWillBeDestroyed(Profile* profile) override;

  void OnBrowserClosed(BrowserWindowInterface* browser) override {
    browser->GetTabStripModel()->AddObserver(this);
  }

  void OnTabStripModelDestroyed(TabStripModel* tab_strip_model) override;

 private:
  raw_ptr<Profile> profile_;
  base::ScopedObservation<Profile, ProfileObserver> observation_{this};
  base::ScopedObservation<ProfileBrowserCollection, BrowserCollectionObserver> browsers_{this};
};

std::map<Profile*, std::unique_ptr<SessionEnd>>& Sessions() {
  static base::NoDestructor<std::map<Profile*, std::unique_ptr<SessionEnd>>> sessions;
  return *sessions;
}

std::vector<base::WeakPtr<Profile>>& Ended() {
  static base::NoDestructor<std::vector<base::WeakPtr<Profile>>> ended;
  return *ended;
}

bool HasEnded(Profile* off_the_record) {
  return std::ranges::any_of(Ended(), [off_the_record](const base::WeakPtr<Profile>& each) {
    return each.get() == off_the_record;
  });
}

std::set<bc_id>& Unheard() {
  static base::NoDestructor<std::set<bc_id>> unheard;
  return *unheard;
}

void ReportEnded(bc_id profile, const char* how) {
  if (!Unheard().erase(profile)) {
    return;
  }
  if (browser_shutdown::IsTryingToQuit()) {
    LOG(ERROR) << "browser: private session over in the quit, as " << how;
    return;
  }
  LOG(ERROR) << "browser: private session over, as " << how;
  std::vector<bc_id> agents;
  for (const Space* space : Space::All()) {
    if (space->private_session() && space->profile() == ProfileDir(profile)) {
      agents.push_back(space->id());
    }
  }
  for (bc_id space : agents) {
    Window::DeleteSpace(space);
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](bc_id profile) {
                       if (Host().private_session_ended) {
                         Host().private_session_ended(Host().context, profile);
                       }
                     },
                     profile));
}

bool PrivateWindowOpen(Profile* profile) {
  return std::ranges::any_of(Window::All(), [dir = DirOf(profile)](const Window* window) {
    const Space* space = Space::FromId(window->space());
    return window->off_the_record() && space && space->profile() == dir;
  });
}

void SessionEnd::OnProfileWillBeDestroyed(Profile* profile) {
  const bc_id id = ProfileId(DirOf(profile));
  std::erase_if(Ended(), [](const base::WeakPtr<Profile>& each) { return !each; });
  Ended().push_back(profile->GetWeakPtr());
  Sessions().erase(profile);
  ReportEnded(id, "Chrome destroyed its profile");
}

void SessionEnd::OnTabStripModelDestroyed(TabStripModel* tab_strip_model) {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Profile> off_the_record) {
                       if (off_the_record) {
                         EndPrivateSession(off_the_record->GetOriginalProfile());
                       }
                     },
                     profile_->GetWeakPtr()));
}

int Order(const std::string& dir) {
  int number = 0;
  if (dir == "Default" || !base::StringToInt(dir.substr(dir.rfind(' ') + 1), &number)) {
    return dir == "Default" ? -1 : 0;
  }
  return number;
}

ProfileAttributesEntry* AttributesOf(bc_id profile) {
  ProfileManager* manager = g_browser_process->profile_manager();
  const std::string dir = ProfileDir(profile);
  return manager && !dir.empty()
             ? manager->GetProfileAttributesStorage().GetProfileAttributesWithPath(PathOf(dir))
             : nullptr;
}

}

Profile* StartProfile() {
  static Profile* start = nullptr;
  if (!start) {
    start = ProfileManager::GetLastUsedProfileIfLoaded();
  }
  return start;
}

Profile* ProfileFor(const std::string& dir) {
  if (ProfileExpected(dir)) {
    return nullptr;
  }
  ProfileManager* manager = g_browser_process->profile_manager();
  Profile* profile = manager && !dir.empty() ? manager->GetProfileByPath(PathOf(dir)) : nullptr;
  return profile ? profile : StartProfile();
}

void ExpectProfiles(const std::set<std::string>& dirs,
                    base::RepeatingCallback<void(const std::string&, Profile*)> arrived) {
  ProfileManager* manager = g_browser_process->profile_manager();
  Arrived() = std::move(arrived);
  for (const std::string& dir : dirs) {
    if (!manager || dir.empty()) {
      continue;
    }
    Late().insert(dir);
    if (!manager->GetProfileByPath(PathOf(dir))) {
      Expected().insert(dir);
    }
  }
}

void ForgetActiveProfiles() {
  if (PrefService* local_state = g_browser_process->local_state()) {
    local_state->ClearPref(prefs::kProfilesLastActive);
  }
}

bool ProfileExpected(const std::string& dir) {
  return !dir.empty() && Expected().contains(dir);
}

std::string HomeFor(const std::string& dir) {
  return ProfileExpected(dir) ? dir : DirOf(ProfileFor(dir));
}

std::string DirOf(Profile* profile) {
  return profile ? profile->GetBaseName().AsUTF8Unsafe() : std::string();
}

std::string DirOf(content::WebContents* contents) {
  return contents ? DirOf(Profile::FromBrowserContext(contents->GetBrowserContext()))
                  : std::string();
}

void LoadProfiles(const std::set<std::string>& dirs, base::OnceClosure done) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    std::move(done).Run();
    return;
  }
  base::RepeatingClosure loaded = base::BarrierClosure(dirs.size(), std::move(done));
  for (const std::string& dir : dirs) {
    manager->CreateProfileAsync(PathOf(dir), base::BindOnce(&OnLoaded, dir, loaded));
  }
}

void UseProfile(Profile* profile) {
  std::unique_ptr<ScopedProfileKeepAlive>& kept = Used()[DirOf(profile)];
  if (kept) {
    return;
  }
  kept = std::make_unique<ScopedProfileKeepAlive>(profile, ProfileKeepAliveOrigin::kAppWindow);
  SetUpSearch(profile);
  GiveArchiveDefault(profile);
  ObserveDownloads(profile);
  ObserveExtensions(profile);
  ObserveHistoryDeletions(profile);
  FollowProxy(profile);
  ApplyAutoPictureInPicture();
  ApplyEveryday(std::nullopt);
}

Profile* ProfileOrLoad(bc_id id) {
  const std::string dir = ProfileDir(id);
  Profile* profile = dir.empty() ? nullptr : ProfileFor(dir);
  if (profile && DirOf(profile) == dir) {
    return profile;
  }
  static base::NoDestructor<std::set<std::string>> asked;
  if (!dir.empty() && asked->insert(dir).second) {
    LoadProfiles({dir}, base::BindOnce(&ReportChanged));
  }
  return nullptr;
}

void ReleaseProfiles() {
  Used().clear();
}

void ApplyAutoPictureInPicture() {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    return;
  }
  const bool on = UserSettings().auto_picture_in_picture;
  for (Profile* profile : manager->GetLoadedProfiles()) {
    SetMiniPlayerDefault(*HostContentSettingsMapFactory::GetForProfile(profile), on);
  }
}

void ApplyEveryday(std::optional<Everyday> changed) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    return;
  }
  const Settings& settings = UserSettings();
  const auto writes = [&](Everyday which, bool chromes_own) {
    return changed == which || !chromes_own;
  };
  for (Profile* profile : manager->GetLoadedProfiles()) {
    if (writes(Everyday::kAskWhereToSave, !settings.ask_where_to_save)) {
      profile->GetPrefs()->SetBoolean(prefs::kPromptForDownload, settings.ask_where_to_save);
    }
    if (ChromeZoomLevelPrefs* zoom = profile->GetZoomLevelPrefs();
        zoom && writes(Everyday::kPageZoom, settings.page_zoom == 1)) {
      zoom->SetDefaultZoomLevelPref(blink::ZoomFactorToZoomLevel(settings.page_zoom));
    }
    if (writes(Everyday::kNotificationPrompts, settings.notification_prompts)) {
      HostContentSettingsMapFactory::GetForProfile(profile)->SetDefaultContentSetting(
          ContentSettingsType::NOTIFICATIONS,
          settings.notification_prompts ? CONTENT_SETTING_ASK : CONTENT_SETTING_BLOCK);
    }
    const settings_values::Values& values = settings.values;
    if (writes(Everyday::kThirdPartyCookies, !values.block_third_party_cookies)) {
      profile->GetPrefs()->SetInteger(
          prefs::kCookieControlsMode,
          static_cast<int>(values.block_third_party_cookies
                               ? content_settings::CookieControlsMode::kBlockThirdParty
                               : content_settings::CookieControlsMode::kIncognitoOnly));
    }
    if (writes(Everyday::kSpellCheck, values.spell_check)) {
      profile->GetPrefs()->SetBoolean(spellcheck::prefs::kSpellCheckEnable, values.spell_check);
    }
    if (values.languages && writes(Everyday::kLanguages, false)) {
      language::LanguagePrefs(profile->GetPrefs())
          .SetUserSelectedLanguagesList(
              base::i18n::GetLanguageTagListFromString(*values.languages));
    }
  }
}

std::string EverydayLanguages() {
  if (const std::optional<std::string>& chosen = UserSettings().values.languages) {
    return *chosen;
  }
  Profile* profile = StartProfile();
  return profile ? profile->GetPrefs()->GetString(language::prefs::kAcceptLanguages)
                 : std::string();
}

bool ChromiumTakesLanguages(const std::string& languages) {
  // Malformed tags don't parse, so they count against the list as ones Chromium won't take.
  const size_t listed =
      base::SplitString(languages, ",", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY).size();
  return l10n_util::KeepAcceptedLanguages(base::i18n::GetLanguageTagListFromString(languages))
             .size() == listed;
}

Profile* StartPrivateSession(Profile* profile) {
  if (Profile* ending = profile->GetPrimaryOTRProfile(false);
      ending && !PrivateWindowOpen(profile) && HasEnded(ending)) {
    ProfileDestroyer::DestroyOTRProfileImmediately(ending);
  }
  Profile* off_the_record = profile->GetPrimaryOTRProfile(true);
  if (off_the_record && !Sessions().contains(off_the_record)) {
    Sessions()[off_the_record] = std::make_unique<SessionEnd>(off_the_record);
    Unheard().insert(ProfileId(DirOf(profile)));
  }
  if (off_the_record) {
    ObserveDownloads(off_the_record);
  }
  return off_the_record;
}

Profile* PrivateProfileOf(Profile* profile) {
  Profile* off_the_record = profile->GetPrimaryOTRProfile(false);
  return off_the_record && !HasEnded(off_the_record) ? off_the_record : nullptr;
}

void EndPrivateSession(Profile* profile) {
  Profile* off_the_record = profile->GetPrimaryOTRProfile(false);
  if (!off_the_record) {
    LOG(ERROR) << "browser: private session to end has no off-the-record profile";
    ReportEnded(ProfileId(DirOf(profile)), "its off-the-record profile has gone");
    return;
  }
  auto session = Sessions().find(off_the_record);
  if (session == Sessions().end()) {
    LOG(ERROR) << "browser: private session to end has ended";
    ReportEnded(ProfileId(DirOf(profile)), "its off-the-record profile is going");
    return;
  }
  if (PrivateWindowOpen(profile)) {
    LOG(ERROR) << "browser: private session to end has a private window open";
    return;
  }
  if (browser_shutdown::IsTryingToQuit() || browser_shutdown::HasShutdownStarted()) {
    LOG(ERROR) << "browser: private session to end is left to the quit";
    return;
  }
  if (session->second->BrowserClosing()) {
    LOG(ERROR) << "browser: private session to end waits for a closed Browser to go";
    return;
  }
  std::vector<BrowserWindowInterface*> kept;
  if (ProfileBrowserCollection* browsers =
          ProfileBrowserCollection::GetForProfile(off_the_record)) {
    browsers->ForEach([&kept](BrowserWindowInterface* browser) {
      kept.push_back(browser);
      return true;
    });
  }
  if (!kept.empty()) {
    for (BrowserWindowInterface* browser : kept) {
      LOG(ERROR) << "browser: private session outlived its windows, kept by a Browser of type "
                 << static_cast<int>(browser->GetType()) << " with "
                 << browser->GetTabStripModel()->count() << " tabs, "
                 << (Window::ForBrowser(browser) ? "the core's" : "not the core's");
      if (!browser->capabilities()->IsAttemptingToCloseBrowser()) {
        browser->GetWindow()->Close();
      }
    }
    return;
  }
  LOG(ERROR) << "browser: private session outlived its windows and Browsers";
  ProfileDestroyer::DestroyOTRProfileWhenAppropriate(off_the_record);
}

std::vector<bc_id> Profiles() {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    return {};
  }
  std::vector<std::string> dirs;
  for (ProfileAttributesEntry* entry :
       manager->GetProfileAttributesStorage().GetAllProfilesAttributes()) {
    if (!entry->IsOmitted() && !entry->IsEphemeral() &&
        !IsProfileDirectoryMarkedForDeletion(entry->GetPath())) {
      dirs.push_back(entry->GetPath().BaseName().AsUTF8Unsafe());
    }
  }
  std::ranges::sort(dirs, {}, &Order);
  std::ranges::stable_partition(dirs,
                                [](const std::string& dir) { return dir == DirOf(StartProfile()); });
  std::vector<bc_id> profiles;
  for (const std::string& dir : dirs) {
    profiles.push_back(ProfileId(dir));
  }
  return profiles;
}

bc_id ProfileId(const std::string& dir) {
  auto [it, made] = Ids().try_emplace(dir, 0);
  if (made) {
    it->second = NewId();
  }
  return it->second;
}

std::string ProfileDir(bc_id profile) {
  for (const auto& [dir, id] : Ids()) {
    if (id == profile) {
      return dir;
    }
  }
  return std::string();
}

base::FilePath ProfileFolder(bc_id profile) {
  const std::string dir = ProfileDir(profile);
  return dir.empty() ? base::FilePath() : PathOf(dir);
}

std::string ProfileName(bc_id profile) {
  ProfileAttributesEntry* entry = AttributesOf(profile);
  if (!entry) {
    return std::string();
  }
  return entry->IsUsingDefaultName() ? "Default" : base::UTF16ToUTF8(entry->GetLocalProfileName());
}

bool RenameProfile(bc_id profile, const std::string& name) {
  ProfileAttributesEntry* entry = AttributesOf(profile);
  if (!entry || name.empty()) {
    return false;
  }
  entry->SetLocalProfileName(base::UTF8ToUTF16(name), false);
  ReportChanged();
  return true;
}

bc_id CreateProfile(const std::string& name, base::OnceCallback<void(Profile*)> made) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    return 0;
  }
  const base::FilePath path = manager->GenerateNextProfileDirectoryPath();
  manager->CreateProfileAsync(
      path, base::BindOnce(
                [](std::u16string name, base::OnceCallback<void(Profile*)> made,
                   Profile* profile) {
                  if (profile) {
                    if (ProfileAttributesEntry* entry =
                            g_browser_process->profile_manager()
                                ->GetProfileAttributesStorage()
                                .GetProfileAttributesWithPath(profile->GetPath())) {
                      entry->SetLocalProfileName(name, false);
                    }
                    UseProfile(profile);
                  }
                  ReportChanged();
                  std::move(made).Run(profile);
                },
                base::UTF8ToUTF16(name), std::move(made)));
  return ProfileId(path.BaseName().AsUTF8Unsafe());
}

static void ScheduleDeletion(const base::FilePath& path) {
  if (ProfileManager* manager = g_browser_process->profile_manager()) {
    manager->GetDeleteProfileHelper().MaybeScheduleProfileForDeletion(
        path, base::DoNothing(), ProfileMetrics::DELETE_PROFILE_SETTINGS);
  }
}

bool DeleteProfile(bc_id profile) {
  ProfileManager* manager = g_browser_process->profile_manager();
  const std::string dir = ProfileDir(profile);
  if (!manager || dir.empty() || dir == DirOf(StartProfile()) || Profiles().size() < 2) {
    return false;
  }
  for (Space* space : Space::All()) {
    if (space->profile() == dir) {
      return false;
    }
  }
  if (Profile* loaded = ProfileFor(dir);
      DirOf(loaded) == dir && loaded->HasPrimaryOTRProfile()) {
    return false;
  }
  Favorites::ProfileDeleting(dir);
  Profile* loaded = ProfileFor(dir);
  if (DirOf(loaded) == dir) {
    Window::LetProfileGo(loaded);
  } else {
    loaded = nullptr;
  }
  Used().erase(dir);
  base::OnceClosure delete_store =
      base::BindOnce(&system_engine::DeleteStore, PathOf(dir),
                     base::BindOnce(&ScheduleDeletion, PathOf(dir)));
#if BUILDFLAG(IS_MAC)
  platform::DeletePasskeys(loaded, PathOf(dir), std::move(delete_store));
#else
  std::move(delete_store).Run();
#endif
  Ids().erase(dir);
  ReportChanged();
  return true;
}

}
