#include "browser_core/favorites.h"

#include <algorithm>
#include <functional>
#include <iterator>
#include <limits>
#include <map>
#include <string>
#include <tuple>
#include <utility>

#include "base/functional/bind.h"
#include "base/location.h"
#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/host.h"
#include "browser_core/profiles.h"
#include "browser_core/session.h"
#include "browser_core/space.h"
#include "browser_core/split_view.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "content/public/browser/web_contents.h"

namespace browser_core {

namespace {

constexpr size_t kEnd = std::numeric_limits<size_t>::max();

struct Fav {
  GURL url;
  std::string profile;
  bc_id space = 0;
  int site = 0;
  int group = 0;
  bool doomed = false;
};

struct State {
  std::vector<bc_id> tabs;
  std::map<bc_id, Fav> favs;
  int next_site = 1;
  std::vector<SplitView> splits;
  int next_group = 1;
};

State& Get() {
  static base::NoDestructor<State> state;
  return *state;
}

int CurrentScope() {
  return UserSettings().favorites_scope;
}

void SetScopeValue(int scope) {
  UserSettings().favorites_scope = scope;
}

void ReportChanged() {
  SessionChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce([] {
        if (Host().favorites_changed) {
          Host().favorites_changed(Host().context);
        }
      }));
}

bool SameList(const Fav& a, const Fav& b) {
  return CurrentScope() == BC_FAVORITES_SPACE ? a.space == b.space : a.profile == b.profile;
}

std::vector<bc_id> ListOf(const State& state, const Fav& like, bc_id except = 0) {
  std::vector<bc_id> list;
  for (bc_id tab : state.tabs) {
    const Fav& fav = state.favs.at(tab);
    if (tab != except && !fav.doomed && SameList(fav, like)) {
      list.push_back(tab);
    }
  }
  return list;
}

std::vector<std::vector<bc_id>> UnitsOf(const State& state, const std::vector<bc_id>& list) {
  std::vector<std::vector<bc_id>> units;
  std::map<const SplitView*, size_t> at;
  for (bc_id tab : list) {
    const SplitView* split = SplitHolding(state.splits, tab);
    if (!split) {
      units.push_back({tab});
      continue;
    }
    auto [it, fresh] = at.try_emplace(split, units.size());
    if (fresh) {
      units.emplace_back();
    }
    units[it->second].push_back(tab);
  }
  return units;
}

void Insert(State& state, bc_id tab, size_t index) {
  const std::vector<bc_id> mine = ListOf(state, state.favs.at(tab), tab);
  const std::vector<std::vector<bc_id>> units = UnitsOf(state, mine);
  auto at = index < units.size() ? std::ranges::find(state.tabs, units[index].front())
            : mine.empty()        ? state.tabs.end()
                                  : std::ranges::find(state.tabs, mine.back()) + 1;
  state.tabs.insert(at, tab);
}

void InsertAfter(State& state, bc_id tab, bc_id after) {
  state.tabs.insert(std::ranges::find(state.tabs, after) + 1, tab);
}

std::string ListKey(const Fav& fav) {
  return CurrentScope() == BC_FAVORITES_SPACE ? "space " + base::NumberToString(fav.space)
                                              : "profile " + fav.profile;
}

std::vector<bc_id> Copies(const State& state, bc_id tab) {
  std::vector<bc_id> copies = {tab};
  const Fav& of = state.favs.at(tab);
  if (CurrentScope() == BC_FAVORITES_EVERY) {
    for (const auto& [other, fav] : state.favs) {
      if (other != tab && !fav.doomed && fav.site == of.site) {
        copies.push_back(other);
      }
    }
  }
  return copies;
}

bc_id CopyOf(const State& state, const std::vector<bc_id>& tabs, bc_id was) {
  if (!was || std::ranges::contains(tabs, was)) {
    return was;
  }
  auto fav = state.favs.find(was);
  if (fav == state.favs.end()) {
    return 0;
  }
  auto it = std::ranges::find_if(tabs, [&](bc_id tab) {
    auto each = state.favs.find(tab);
    return each != state.favs.end() && each->second.site == fav->second.site;
  });
  return it == tabs.end() ? 0 : *it;
}

void Regroup(State& state) {
  std::map<std::pair<std::string, int>, int64_t> keys;
  std::map<bc_id, int64_t> key;
  for (bc_id tab : state.tabs) {
    const Fav& fav = state.favs.at(tab);
    if (!fav.doomed && fav.group) {
      auto [it, fresh] =
          keys.try_emplace({ListKey(fav), fav.group}, static_cast<int64_t>(keys.size()) + 1);
      key[tab] = it->second;
    }
  }
  std::vector<SplitView> splits;
  for (std::vector<bc_id>& tabs : SplitsIn(state.tabs, key)) {
    for (size_t i = Space::kMaxPanes; i < tabs.size(); ++i) {
      key.erase(tabs[i]);
    }
    tabs.resize(std::min(tabs.size(), Space::kMaxPanes));
    const int group = state.favs.at(tabs.front()).group;
    const SplitView* same = nullptr;
    const SplitView* like = nullptr;
    for (const SplitView& old : state.splits) {
      if (old.tabs == tabs) {
        same = &old;
        break;
      }
      if (!like && std::ranges::any_of(old.tabs, [&](bc_id tab) {
            auto fav = state.favs.find(tab);
            return fav != state.favs.end() && fav->second.group == group;
          })) {
        like = &old;
      }
    }
    SplitView made{.tabs = tabs};
    if (const SplitView* from = same ? same : like) {
      made.stacked = from->stacked;
      made.name = from->name;
      made.icon = from->icon;
      if (from->tabs.size() == tabs.size()) {
        made.layout = from->layout;
      }
      if (from->shares.size() == tabs.size()) {
        made.shares = from->shares;
      }
      made.expanded = CopyOf(state, tabs, from->expanded);
      made.focused = CopyOf(state, tabs, from->focused);
    }
    splits.push_back(std::move(made));
  }
  for (auto& [tab, fav] : state.favs) {
    if (!SplitHolding(splits, tab)) {
      fav.group = 0;
      key.erase(tab);
    }
  }
  state.tabs = Gathered(state.tabs, key);
  state.splits = std::move(splits);
}

Window* AnyWindow() {
  for (Window* window : Window::All()) {
    if (!window->own_space()) {
      return window;
    }
  }
  return nullptr;
}

const Space* ShownSpace() {
  Window* window = AnyWindow();
  return window ? Space::FromId(window->space()) : nullptr;
}

std::vector<std::string> ShowingProfiles() {
  std::vector<std::string> profiles;
  for (const Space* space : Space::All()) {
    if (!space->agent() && !std::ranges::contains(profiles, space->profile())) {
      profiles.push_back(space->profile());
    }
  }
  if (const Space* shown = ShownSpace(); shown && !shown->agent()) {
    std::ranges::stable_partition(profiles,
                                  [&](const std::string& each) { return each == shown->profile(); });
  }
  return profiles;
}

std::vector<std::string> ProfilesWithFavorites(const State& state) {
  std::vector<std::string> profiles;
  for (bc_id tab : state.tabs) {
    const Fav& fav = state.favs.at(tab);
    if (!fav.doomed && !std::ranges::contains(profiles, fav.profile)) {
      profiles.push_back(fav.profile);
    }
  }
  return profiles;
}

std::vector<int> MergedSites(const State& state, const std::vector<std::string>& profiles) {
  std::vector<int> sites;
  for (const std::string& profile : profiles) {
    for (bc_id tab : state.tabs) {
      const Fav& fav = state.favs.at(tab);
      if (!fav.doomed && fav.profile == profile && !std::ranges::contains(sites, fav.site)) {
        sites.push_back(fav.site);
      }
    }
  }
  return sites;
}

bc_id InstanceOf(const State& state, const std::string& profile, int site) {
  for (bc_id tab : state.tabs) {
    const Fav& fav = state.favs.at(tab);
    if (!fav.doomed && fav.profile == profile && fav.site == site) {
      return tab;
    }
  }
  return 0;
}

bc_id AnyInstanceOf(const State& state, int site) {
  for (bc_id tab : state.tabs) {
    const Fav& fav = state.favs.at(tab);
    if (!fav.doomed && fav.site == site) {
      return tab;
    }
  }
  return 0;
}

std::string ProfileDirOf(bc_id tab) {
  const Tab* of = Tab::Get(tab);
  return of ? of->profile_dir() : std::string();
}

struct Template {
  GURL url;
  std::string title;
  std::string name;
  std::string icon;
};

Template TemplateOf(const State& state, bc_id tab) {
  Template made{.url = state.favs.at(tab).url};
  if (const Tab* from = Tab::Get(tab)) {
    const SavedTab saved = from->Save();
    if (!saved.history.empty()) {
      made.title = base::UTF16ToUTF8(saved.history[saved.current].title());
    }
    made.name = from->name();
    made.icon = from->icon();
  }
  return made;
}

SavedTab SavedFrom(const Template& made) {
  SavedTab saved;
  sessions::SerializedNavigationEntry& page = saved.history.emplace_back();
  page.set_virtual_url(made.url);
  page.set_original_request_url(made.url);
  page.set_title(base::UTF8ToUTF16(made.title));
  saved.name = made.name;
  saved.icon = made.icon;
  return saved;
}

bc_id Make(State& state,
           const Template& made,
           const std::string& profile,
           bc_id space,
           int site,
           int group,
           size_t index,
           bc_id after = 0) {
  Window* window = AnyWindow();
  Profile* in = window ? ProfileFor(profile) : nullptr;
  if (!in || DirOf(in) != profile) {
    return 0;
  }
  const bc_id tab = Tab::Restore(in, SavedFrom(made));
  if (!tab) {
    return 0;
  }
  state.favs[tab] = {
      .url = made.url, .profile = profile, .space = space, .site = site, .group = group};
  if (after) {
    InsertAfter(state, tab, after);
  } else {
    Insert(state, tab, index);
  }
  return tab;
}

void Retire(bc_id tab) {
  if (Tab::Get(tab)) {
    Window::CloseTab(tab);
  } else {
    Favorites::Remove(tab);
  }
}

void FillIn(State& state) {
  const std::vector<std::string> profiles = ShowingProfiles();
  const std::vector<int> sites = MergedSites(state, profiles);
  for (const std::string& profile : profiles) {
    bc_id after = 0;
    for (int site : sites) {
      if (const bc_id have = InstanceOf(state, profile, site)) {
        after = have;
      } else if (const bc_id from = AnyInstanceOf(state, site)) {
        if (const bc_id made = Make(state, TemplateOf(state, from), profile, 0, site,
                                    state.favs.at(from).group, 0, after)) {
          after = made;
        }
      }
    }
  }
}

void CopyToSpaces(State& state) {
  const std::vector<Space*> spaces = Space::All();
  const Space* shown = ShownSpace();
  for (const std::string& profile : ProfilesWithFavorites(state)) {
    std::vector<const Space*> holders;
    for (const Space* space : spaces) {
      if (!space->agent() && space->profile() == profile) {
        holders.push_back(space);
      }
    }
    if (holders.empty()) {
      continue;
    }
    const Space* first =
        shown && !shown->agent() && shown->profile() == profile ? shown : holders.front();
    std::vector<bc_id> list;
    for (bc_id tab : state.tabs) {
      const Fav& fav = state.favs.at(tab);
      if (!fav.doomed && fav.profile == profile) {
        list.push_back(tab);
      }
    }
    for (bc_id tab : list) {
      state.favs.at(tab).space = first->id();
    }
    for (const Space* holder : holders) {
      if (holder == first) {
        continue;
      }
      for (bc_id tab : list) {
        const Fav& fav = state.favs.at(tab);
        Make(state, TemplateOf(state, tab), profile, holder->id(), fav.site, fav.group, kEnd);
      }
    }
  }
}

int Rank(bc_id tab) {
  return Window::Showing(tab) ? 2 : Tab::Loaded(tab) ? 1 : 0;
}

std::vector<FavoriteUnit> MatchedUnits(const State& state, const std::vector<bc_id>& list) {
  std::vector<FavoriteUnit> units;
  for (const std::vector<bc_id>& tabs : UnitsOf(state, list)) {
    FavoriteUnit& unit = units.emplace_back(FavoriteUnit{.tabs = tabs});
    for (bc_id tab : tabs) {
      unit.urls.push_back(state.favs.at(tab).url.spec());
      unit.rank = std::max(unit.rank, Rank(tab));
    }
  }
  return units;
}

void MergeSpaces(State& state) {
  const std::vector<Space*> spaces = Space::All();
  const Space* shown = ShownSpace();
  std::vector<bc_id> rebuilt;
  std::vector<bc_id> losers;
  for (const std::string& profile : ProfilesWithFavorites(state)) {
    std::vector<bc_id> owners;
    if (shown && shown->profile() == profile) {
      owners.push_back(shown->id());
    }
    for (const Space* space : spaces) {
      if (space->profile() == profile && !std::ranges::contains(owners, space->id())) {
        owners.push_back(space->id());
      }
    }
    owners.push_back(0);
    std::vector<std::vector<FavoriteUnit>> lists;
    for (bc_id owner : owners) {
      std::vector<bc_id> list;
      for (bc_id tab : state.tabs) {
        const Fav& fav = state.favs.at(tab);
        const bc_id of = std::ranges::contains(owners, fav.space) ? fav.space : 0;
        if (!fav.doomed && fav.profile == profile && of == owner) {
          list.push_back(tab);
        }
      }
      lists.push_back(MatchedUnits(state, list));
    }
    for (const FavoriteUnit& unit : MergeUnits(lists, losers)) {
      const int group = unit.tabs.size() > 1 ? state.next_group++ : 0;
      for (bc_id tab : unit.tabs) {
        state.favs.at(tab).group = group;
      }
      rebuilt.insert(rebuilt.end(), unit.tabs.begin(), unit.tabs.end());
    }
  }
  for (bc_id tab : rebuilt) {
    state.favs.at(tab).space = 0;
  }
  for (bc_id tab : losers) {
    state.favs.at(tab).doomed = true;
  }
  for (bc_id tab : state.tabs) {
    if (!std::ranges::contains(rebuilt, tab)) {
      rebuilt.push_back(tab);
    }
  }
  state.tabs = std::move(rebuilt);
  SetScopeValue(BC_FAVORITES_PROFILE);
  Regroup(state);
  for (bc_id tab : losers) {
    Retire(tab);
  }
}

void LinkProfiles(State& state) {
  std::vector<std::string> profiles = ShowingProfiles();
  for (const std::string& profile : ProfilesWithFavorites(state)) {
    if (!std::ranges::contains(profiles, profile)) {
      profiles.push_back(profile);
    }
  }
  std::map<std::tuple<std::vector<std::string>, int, size_t>, int> sites;
  std::map<std::pair<std::vector<std::string>, int>, int> groups;
  for (const std::string& profile : profiles) {
    std::vector<bc_id> list;
    for (bc_id tab : state.tabs) {
      const Fav& fav = state.favs.at(tab);
      if (!fav.doomed && fav.profile == profile) {
        list.push_back(tab);
      }
    }
    std::map<std::vector<std::string>, int> counts;
    for (const FavoriteUnit& unit : MatchedUnits(state, list)) {
      const int count = counts[unit.urls]++;
      int group = 0;
      if (unit.tabs.size() > 1) {
        auto [it, fresh] = groups.try_emplace({unit.urls, count}, state.next_group);
        if (fresh) {
          ++state.next_group;
        }
        group = it->second;
      }
      for (size_t i = 0; i < unit.tabs.size(); ++i) {
        auto [it, fresh] = sites.try_emplace({unit.urls, count, i}, state.next_site);
        if (fresh) {
          ++state.next_site;
        }
        Fav& fav = state.favs.at(unit.tabs[i]);
        fav.site = it->second;
        fav.group = group;
      }
    }
  }
  SetScopeValue(BC_FAVORITES_EVERY);
  const std::vector<int> order = MergedSites(state, profiles);
  std::vector<bc_id> rebuilt;
  for (const std::string& profile : profiles) {
    std::vector<bc_id> list;
    for (bc_id tab : state.tabs) {
      const Fav& fav = state.favs.at(tab);
      if (!fav.doomed && fav.profile == profile) {
        list.push_back(tab);
      }
    }
    std::ranges::stable_sort(list, {}, [&](bc_id tab) {
      return std::ranges::find(order, state.favs.at(tab).site) - order.begin();
    });
    rebuilt.insert(rebuilt.end(), list.begin(), list.end());
  }
  for (bc_id tab : state.tabs) {
    if (!std::ranges::contains(rebuilt, tab)) {
      rebuilt.push_back(tab);
    }
  }
  state.tabs = std::move(rebuilt);
  FillIn(state);
}

}

int Favorites::scope() {
  return CurrentScope();
}

void Favorites::SetScope(int scope) {
  if (scope < BC_FAVORITES_EVERY || scope > BC_FAVORITES_SPACE || scope == CurrentScope()) {
    return;
  }
  State& state = Get();
  while (CurrentScope() != scope) {
    if (scope > CurrentScope()) {
      if (CurrentScope() == BC_FAVORITES_EVERY) {
        FillIn(state);
        SetScopeValue(BC_FAVORITES_PROFILE);
      } else {
        SetScopeValue(BC_FAVORITES_SPACE);
        CopyToSpaces(state);
      }
    } else if (CurrentScope() == BC_FAVORITES_SPACE) {
      MergeSpaces(state);
    } else {
      LinkProfiles(state);
    }
    Regroup(state);
  }
  ReportChanged();
}

std::vector<bc_id> Favorites::All() {
  const State& state = Get();
  std::vector<bc_id> tabs;
  std::ranges::copy_if(state.tabs, std::back_inserter(tabs),
                       [&](bc_id tab) { return !state.favs.at(tab).doomed; });
  return tabs;
}

std::vector<bc_id> Favorites::Of(const std::string& profile) {
  const State& state = Get();
  std::vector<bc_id> tabs;
  std::ranges::copy_if(state.tabs, std::back_inserter(tabs), [&](bc_id tab) {
    const Fav& fav = state.favs.at(tab);
    return !fav.doomed && fav.profile == profile;
  });
  return tabs;
}

std::vector<bc_id> Favorites::In(const Space& space) {
  std::vector<bc_id> tabs;
  std::ranges::copy_if(Get().tabs, std::back_inserter(tabs),
                       [&](bc_id tab) { return ShownIn(tab, space); });
  return tabs;
}

std::vector<bc_id> Favorites::OwnedBy(bc_id space) {
  const State& state = Get();
  std::vector<bc_id> tabs;
  std::ranges::copy_if(state.tabs, std::back_inserter(tabs), [&](bc_id tab) {
    const Fav& fav = state.favs.at(tab);
    return !fav.doomed && fav.space == space;
  });
  return tabs;
}

bool Favorites::ShownIn(bc_id tab, const Space& space) {
  auto it = Get().favs.find(tab);
  if (it == Get().favs.end() || it->second.doomed || space.own()) {
    return false;
  }
  return CurrentScope() == BC_FAVORITES_SPACE ? it->second.space == space.id()
                                              : it->second.profile == space.profile();
}

std::string Favorites::ProfileOf(bc_id tab) {
  auto it = Get().favs.find(tab);
  return it == Get().favs.end() ? std::string() : it->second.profile;
}

bc_id Favorites::SpaceOf(bc_id tab) {
  auto it = Get().favs.find(tab);
  return it == Get().favs.end() ? 0 : it->second.space;
}

int Favorites::SiteOf(bc_id tab) {
  auto it = Get().favs.find(tab);
  return it == Get().favs.end() ? 0 : it->second.site;
}

bool Favorites::Has(bc_id tab) {
  return Get().favs.contains(tab);
}

GURL Favorites::Url(bc_id tab) {
  auto it = Get().favs.find(tab);
  return it == Get().favs.end() ? GURL() : it->second.url;
}

void Favorites::Add(bc_id tab, GURL url, size_t index, bc_id space) {
  State& state = Get();
  if (state.favs.contains(tab)) {
    return;
  }
  const bool each_space = CurrentScope() == BC_FAVORITES_SPACE;
  state.favs[tab] = {.url = std::move(url),
                     .profile = ProfileDirOf(tab),
                     .space = each_space ? space : 0,
                     .site = state.next_site++};
  Insert(state, tab, index);
  if (CurrentScope() == BC_FAVORITES_EVERY) {
    const Template made = TemplateOf(state, tab);
    const Fav fav = state.favs.at(tab);
    for (const std::string& profile : ShowingProfiles()) {
      if (profile != fav.profile) {
        Make(state, made, profile, 0, fav.site, 0, index);
      }
    }
  }
  ReportChanged();
}

void Favorites::Restore(bc_id tab, GURL url, bc_id space, int site) {
  State& state = Get();
  if (state.favs.contains(tab)) {
    return;
  }
  const int named = site > 0 ? site : state.next_site;
  state.next_site = std::max(state.next_site, named + 1);
  state.favs[tab] = {
      .url = std::move(url), .profile = ProfileDirOf(tab), .space = space, .site = named};
  Insert(state, tab, kEnd);
  ReportChanged();
}

void Favorites::SetUrl(bc_id tab, GURL url) {
  State& state = Get();
  auto it = state.favs.find(tab);
  if (it == state.favs.end() || it->second.doomed || !url.is_valid()) {
    return;
  }
  const int site = it->second.site;
  bool changed = false;
  for (auto& [other, fav] : state.favs) {
    const bool same = other == tab || (CurrentScope() == BC_FAVORITES_EVERY && fav.site == site);
    if (same && !fav.doomed && fav.url != url) {
      fav.url = url;
      changed = true;
    }
  }
  if (changed) {
    ReportChanged();
  }
}

void Favorites::Move(bc_id tab, size_t index) {
  State& state = Get();
  auto it = state.favs.find(tab);
  if (it == state.favs.end() || it->second.doomed) {
    return;
  }
  for (bc_id each : Copies(state, tab)) {
    const SplitView* split = SplitHolding(state.splits, each);
    const std::vector<bc_id> unit = split ? split->tabs : std::vector<bc_id>{each};
    for (bc_id pane : unit) {
      std::erase(state.tabs, pane);
    }
    Insert(state, unit.front(), index);
    for (size_t i = 1; i < unit.size(); ++i) {
      InsertAfter(state, unit[i], unit[i - 1]);
    }
  }
  ReportChanged();
}

void Favorites::Remove(bc_id tab) {
  State& state = Get();
  if (!state.favs.erase(tab)) {
    return;
  }
  std::erase(state.tabs, tab);
  if (SplitView* split = SplitHolding(state.splits, tab)) {
    split->Remove(tab);
    if (split->tabs.size() < 2) {
      for (bc_id left : split->tabs) {
        state.favs.at(left).group = 0;
      }
      std::erase_if(state.splits, [&](const SplitView& each) { return &each == split; });
    }
  }
  ReportChanged();
}

void Favorites::Unfavorite(bc_id tab) {
  State& state = Get();
  auto it = state.favs.find(tab);
  if (it == state.favs.end()) {
    return;
  }
  std::vector<bc_id> others;
  if (CurrentScope() == BC_FAVORITES_EVERY) {
    for (auto& [other, fav] : state.favs) {
      if (other != tab && !fav.doomed && fav.site == it->second.site) {
        fav.doomed = true;
        others.push_back(other);
      }
    }
  }
  Remove(tab);
  for (bc_id other : others) {
    Retire(other);
  }
}

bc_id Favorites::StandIn(bc_id tab) {
  State& state = Get();
  auto it = state.favs.find(tab);
  Profile* in =
      it == state.favs.end() || it->second.doomed ? nullptr : ProfileFor(it->second.profile);
  if (!in || DirOf(in) != it->second.profile) {
    return 0;
  }
  return Tab::Restore(in, SavedFrom(TemplateOf(state, tab)));
}

bool Favorites::Replace(bc_id tab, bc_id with) {
  State& state = Get();
  auto it = state.favs.find(tab);
  if (it == state.favs.end() || it->second.doomed || state.favs.contains(with) ||
      ProfileDirOf(with) != it->second.profile) {
    return false;
  }
  state.favs[with] = it->second;
  state.favs.erase(tab);
  std::ranges::replace(state.tabs, tab, with);
  if (SplitView* split = SplitHolding(state.splits, tab)) {
    std::ranges::replace(split->tabs, tab, with);
    if (split->expanded == tab) {
      split->expanded = with;
    }
    if (split->focused == tab) {
      split->focused = with;
    }
  }
  ReportChanged();
  return true;
}

void Favorites::SpaceMoved(bc_id space) {
  State& state = Get();
  const Space* in = Space::FromId(space);
  if (!in) {
    return;
  }
  if (CurrentScope() == BC_FAVORITES_EVERY) {
    Complete();
    return;
  }
  if (CurrentScope() != BC_FAVORITES_SPACE) {
    return;
  }
  std::vector<bc_id> left;
  for (bc_id tab : OwnedBy(space)) {
    if (state.favs.at(tab).profile == in->profile()) {
      continue;
    }
    const Fav& fav = state.favs.at(tab);
    if (Make(state, TemplateOf(state, tab), in->profile(), space, fav.site, fav.group, kEnd)) {
      left.push_back(tab);
    }
  }
  for (bc_id tab : left) {
    state.favs.at(tab).doomed = true;
  }
  Regroup(state);
  ReportChanged();
  for (bc_id tab : left) {
    Retire(tab);
  }
}

void Favorites::SpaceDeleting(bc_id space) {
  State& state = Get();
  if (CurrentScope() != BC_FAVORITES_SPACE) {
    return;
  }
  const std::vector<bc_id> owned = OwnedBy(space);
  for (bc_id tab : owned) {
    state.favs.at(tab).doomed = true;
  }
  if (!owned.empty()) {
    ReportChanged();
  }
  for (bc_id tab : owned) {
    Retire(tab);
  }
}

void Favorites::ProfileDeleting(const std::string& profile) {
  State& state = Get();
  const std::vector<bc_id> going = Of(profile);
  for (bc_id tab : going) {
    state.favs.at(tab).doomed = true;
  }
  if (!going.empty()) {
    ReportChanged();
  }
  for (bc_id tab : going) {
    Retire(tab);
  }
}

void Favorites::Complete() {
  if (CurrentScope() == BC_FAVORITES_EVERY) {
    FillIn(Get());
    Regroup(Get());
    ReportChanged();
  }
}

std::vector<bc_id> Favorites::Panes(bc_id tab) {
  const State& state = Get();
  if (!state.favs.contains(tab)) {
    return {};
  }
  const SplitView* split = SplitHolding(state.splits, tab);
  return split ? split->tabs : std::vector<bc_id>{tab};
}

const SplitView* Favorites::SplitOf(bc_id tab) {
  return SplitHolding(Get().splits, tab);
}

bc_id Favorites::Focused(bc_id tab) {
  const State& state = Get();
  if (!state.favs.contains(tab)) {
    return 0;
  }
  const SplitView* split = SplitHolding(state.splits, tab);
  if (!split) {
    return tab;
  }
  return std::ranges::contains(split->tabs, split->focused) ? split->focused : split->tabs.front();
}

void Favorites::SetFocused(bc_id tab) {
  SplitView* split = SplitHolding(Get().splits, tab);
  if (split && split->focused != tab) {
    split->focused = tab;
    SessionChanged();
  }
}

void Favorites::Separate(bc_id tab) {
  State& state = Get();
  if (!state.favs.contains(tab) || !SplitHolding(state.splits, tab)) {
    return;
  }
  for (bc_id each : Copies(state, tab)) {
    SplitView* split = SplitHolding(state.splits, each);
    if (!split) {
      continue;
    }
    split->Remove(each);
    const bc_id last = split->tabs.back();
    state.favs.at(each).group = 0;
    if (split->tabs.size() < 2) {
      for (bc_id left : split->tabs) {
        state.favs.at(left).group = 0;
      }
      std::erase_if(state.splits, [&](const SplitView& view) { return &view == split; });
    }
    std::erase(state.tabs, each);
    InsertAfter(state, each, last);
  }
  ReportChanged();
}

bool Favorites::MoveInSplit(bc_id tab, size_t index) {
  State& state = Get();
  const SplitView* in = SplitHolding(state.splits, tab);
  if (!state.favs.contains(tab) || !in || index >= in->tabs.size()) {
    return false;
  }
  for (bc_id each : Copies(state, tab)) {
    SplitView* split = SplitHolding(state.splits, each);
    if (!split || index >= split->tabs.size()) {
      continue;
    }
    const auto first = std::ranges::find(state.tabs, split->tabs.front());
    std::erase(split->tabs, each);
    split->tabs.insert(split->tabs.begin() + index, each);
    std::ranges::copy(split->tabs, first);
  }
  ReportChanged();
  return true;
}

bool Favorites::SetStacked(bc_id tab, bool stacked) {
  SplitView* split = SplitHolding(Get().splits, tab);
  if (!split) {
    return false;
  }
  split->RotateTo(stacked);
  ReportChanged();
  return true;
}

bool Favorites::SetSplitLayout(bc_id tab, std::string layout) {
  SplitView* split = SplitHolding(Get().splits, tab);
  if (!split || !split->SetLayout(std::move(layout))) {
    return false;
  }
  ReportChanged();
  return true;
}

bool Favorites::SetShares(bc_id tab, std::vector<double> shares) {
  SplitView* split = SplitHolding(Get().splits, tab);
  std::optional<std::vector<double>> scaled =
      split ? ScaledShares(std::move(shares), split->tabs.size()) : std::nullopt;
  if (!scaled) {
    return false;
  }
  split->shares = std::move(*scaled);
  split->expanded = 0;
  ReportChanged();
  return true;
}

bool Favorites::SetExpanded(bc_id tab, bool expanded) {
  SplitView* split = SplitHolding(Get().splits, tab);
  if (!split) {
    return false;
  }
  if (split->layout.empty()) {
    split->shares.clear();
  }
  split->expanded = expanded ? tab : 0;
  ReportChanged();
  return true;
}

void Favorites::AddSplit(SplitView split,
                         const std::vector<GURL>& urls,
                         size_t index,
                         bc_id space) {
  State& state = Get();
  if (split.tabs.size() < 2 || split.tabs.size() > Space::kMaxPanes ||
      urls.size() != split.tabs.size() ||
      std::ranges::any_of(split.tabs, [&](bc_id tab) { return state.favs.contains(tab); })) {
    return;
  }
  const bool each_space = CurrentScope() == BC_FAVORITES_SPACE;
  const int group = state.next_group++;
  for (size_t i = 0; i < split.tabs.size(); ++i) {
    const bc_id tab = split.tabs[i];
    state.favs[tab] = {.url = urls[i],
                       .profile = ProfileDirOf(tab),
                       .space = each_space ? space : 0,
                       .site = state.next_site++,
                       .group = group};
    if (i == 0) {
      Insert(state, tab, index);
    } else {
      InsertAfter(state, tab, split.tabs[i - 1]);
    }
  }
  if (!std::ranges::contains(split.tabs, split.focused)) {
    split.focused = split.tabs.front();
  }
  if (!std::ranges::contains(split.tabs, split.expanded)) {
    split.expanded = 0;
  }
  if (split.shares.size() != split.tabs.size()) {
    split.shares.clear();
  }
  const std::vector<bc_id> tabs = split.tabs;
  state.splits.push_back(std::move(split));
  if (CurrentScope() == BC_FAVORITES_EVERY) {
    const std::string profile = state.favs.at(tabs.front()).profile;
    for (const std::string& other : ShowingProfiles()) {
      if (other == profile) {
        continue;
      }
      bc_id after = 0;
      for (bc_id tab : tabs) {
        const Fav fav = state.favs.at(tab);
        if (const bc_id made = Make(state, TemplateOf(state, tab), other, 0, fav.site, group,
                                    index, after)) {
          after = made;
        }
      }
    }
    Regroup(state);
  }
  ReportChanged();
}

void Favorites::RestoreSplit(SplitView split) {
  State& state = Get();
  if (split.tabs.size() < 2 || split.tabs.size() > Space::kMaxPanes) {
    return;
  }
  for (bc_id tab : split.tabs) {
    auto fav = state.favs.find(tab);
    if (fav == state.favs.end() || fav->second.doomed || SplitHolding(state.splits, tab) ||
        ListKey(fav->second) != ListKey(state.favs.at(split.tabs.front()))) {
      return;
    }
  }
  const int group = state.next_group++;
  std::map<bc_id, int64_t> key;
  for (bc_id tab : split.tabs) {
    state.favs.at(tab).group = group;
    key[tab] = 1;
  }
  std::vector<bc_id> list = Gathered(state.tabs, key);
  const auto first =
      std::ranges::find_if(list, [&](bc_id tab) { return std::ranges::contains(split.tabs, tab); });
  std::ranges::copy(split.tabs, first);
  state.tabs = std::move(list);
  if (!std::ranges::contains(split.tabs, split.focused)) {
    split.focused = split.tabs.front();
  }
  if (!std::ranges::contains(split.tabs, split.expanded)) {
    split.expanded = 0;
  }
  split.shares =
      ScaledShares(std::move(split.shares), split.tabs.size()).value_or(std::vector<double>());
  if (!split.SetLayout(split.layout)) {
    split.layout.clear();
  }
  state.splits.push_back(std::move(split));
  ReportChanged();
}

}
