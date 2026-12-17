#include "browser_core/archive.h"

#include <algorithm>
#include <map>
#include <utility>

#include "base/functional/bind.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/archive_rule.h"
#include "browser_core/closed_rule.h"
#include "browser_core/host.h"
#include "browser_core/profiles.h"
#include "browser_core/session.h"
#include "browser_core/space.h"

namespace browser_core {

namespace {

constexpr base::TimeDelta kKeepFor = base::Days(30);
constexpr size_t kMaxArchived = 500;

std::vector<ArchivedTab>& Tabs() {
  static base::NoDestructor<std::vector<ArchivedTab>> tabs;
  return *tabs;
}

struct Removal {
  bc_id id = 0;
  std::vector<std::pair<size_t, ArchivedTab>> tabs;
};

constexpr size_t kMaxRemovals = 25;

std::vector<Removal>& Removals() {
  static base::NoDestructor<std::vector<Removal>> removals;
  return *removals;
}

bool g_report_posted = false;

void Report() {
  g_report_posted = false;
  if (!Host().archive_changed && !Host().archive_with_profiles) {
    return;
  }
  std::map<base::Uuid, const Space*> spaces;
  for (const Space* space : Space::All()) {
    if (!space->agent() && !space->own() && !space->private_session() &&
        space->node().id.is_valid()) {
      spaces.emplace(space->node().id, space);
    }
  }
  std::vector<bc_archived_tab> tabs;
  tabs.reserve(Tabs().size());
  std::vector<bc_id> profiles;
  profiles.reserve(Tabs().size());
  for (const ArchivedTab& tab : Tabs()) {
    const auto found = spaces.find(tab.space);
    const Space* space = found == spaces.end() ? nullptr : found->second;
    if (space && space->profile() != tab.profile) {
      space = nullptr;
    }
    profiles.push_back(tab.profile.empty() ? 0 : ProfileId(tab.profile));
    tabs.push_back({.id = tab.id,
                    .url = tab.url.spec().c_str(),
                    .title = tab.title.c_str(),
                    .archived = tab.archived.InMillisecondsFSinceUnixEpochIgnoringNull(),
                    .little = tab.little,
                    .space = space ? space->id() : 0});
  }
  if (Host().archive_with_profiles) {
    Host().archive_with_profiles(Host().context, tabs.data(), profiles.data(), tabs.size());
  } else {
    Host().archive_changed(Host().context, tabs.data(), tabs.size());
  }
}

void PostReport() {
  if (g_report_posted) {
    return;
  }
  g_report_posted = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, base::BindOnce(&Report));
}

void Changed() {
  SessionChanged();
  PostReport();
}

void Prune() {
  const base::Time oldest = base::Time::Now() - kKeepFor;
  std::erase_if(Tabs(), [oldest](const ArchivedTab& tab) { return tab.archived < oldest; });
  if (Tabs().size() > kMaxArchived) {
    Tabs().resize(kMaxArchived);
  }
}

}

const std::vector<ArchivedTab>& Archived() {
  return Tabs();
}

void LoadArchive(std::vector<ArchivedTab> archived) {
  Tabs() = std::move(archived);
  for (ArchivedTab& tab : Tabs()) {
    tab.id = NewId();
  }
  Prune();
  if (!Tabs().empty()) {
    PostReport();
  }
}

void Archive(bc_id tab,
             const GURL& url,
             const std::string& title,
             const base::Uuid& space,
             bool little,
             bool reopens,
             const std::string& profile) {
  Tabs().insert(Tabs().begin(), {.id = NewId(),
                                 .url = url,
                                 .title = title,
                                 .archived = base::Time::Now(),
                                 .tab = tab,
                                 .little = little,
                                 .space = space,
                                 .reopens = reopens,
                                 .profile = profile});
  Prune();
  Changed();
}

bool ArchiveHolds(bc_id tab) {
  if (!tab) {
    return false;
  }
  return std::ranges::contains(Tabs(), tab, &ArchivedTab::tab) ||
         std::ranges::any_of(Removals(), [tab](const Removal& removal) {
           return std::ranges::any_of(removal.tabs,
                                      [tab](const auto& each) { return each.second.tab == tab; });
         });
}

std::vector<bc_id> ArchiveWithHistory() {
  std::vector<closed_rule::Closed> rows;
  rows.reserve(Tabs().size());
  for (const ArchivedTab& row : Tabs()) {
    rows.push_back({.id = row.tab, .at = row.archived, .by_user = row.reopens});
  }
  std::vector<bc_id> tabs = closed_rule::WithHistory(rows);
  std::erase(tabs, 0);
  return tabs;
}

void Unarchive(bc_id tab) {
  if (std::erase_if(Tabs(), [tab](const ArchivedTab& archived) { return archived.tab == tab; })) {
    Changed();
  }
}

std::optional<ArchivedTab> TakeArchived(bc_id id) {
  auto it = std::ranges::find(Tabs(), id, &ArchivedTab::id);
  if (it == Tabs().end()) {
    return std::nullopt;
  }
  ArchivedTab tab = std::move(*it);
  Tabs().erase(it);
  Changed();
  return tab;
}

void ClearArchive() {
  if (!Tabs().empty()) {
    Tabs().clear();
    Changed();
  }
}

static bc_id Keep(Removal removal) {
  removal.id = NewId();
  const bc_id id = removal.id;
  Removals().push_back(std::move(removal));
  if (Removals().size() > kMaxRemovals) {
    Removals().erase(Removals().begin());
  }
  Changed();
  return id;
}

bc_id RemoveArchived(bc_id id) {
  auto it = std::ranges::find(Tabs(), id, &ArchivedTab::id);
  if (it == Tabs().end()) {
    return 0;
  }
  Removal removal;
  removal.tabs.emplace_back(static_cast<size_t>(it - Tabs().begin()), std::move(*it));
  Tabs().erase(it);
  return Keep(std::move(removal));
}

bc_id RemoveAllArchived() {
  if (Tabs().empty()) {
    return 0;
  }
  Removal removal;
  for (size_t index = 0; index < Tabs().size(); ++index) {
    removal.tabs.emplace_back(index, std::move(Tabs()[index]));
  }
  Tabs().clear();
  return Keep(std::move(removal));
}

bc_id RemoveArchivedOf(bc_id profile) {
  if (!profile) {
    return 0;
  }
  Removal removal;
  removal.tabs = archive_rule::TakeOut(Tabs(), [profile](const ArchivedTab& tab) {
    return !tab.profile.empty() && ProfileId(tab.profile) == profile;
  });
  if (removal.tabs.empty()) {
    return 0;
  }
  return Keep(std::move(removal));
}

size_t UndoRemoved(bc_id removal_id) {
  auto found = std::ranges::find(Removals(), removal_id, &Removal::id);
  if (found == Removals().end()) {
    return 0;
  }
  Removal removal = std::move(*found);
  Removals().erase(found);
  const size_t count = removal.tabs.size();
  archive_rule::PutBack(Tabs(), std::move(removal.tabs));
  Changed();
  return count;
}

}
