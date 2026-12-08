#include "browser_core/session.h"

#include <algorithm>
#include <cstdio>
#include <deque>
#include <functional>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "base/base64.h"
#include "base/callback_list.h"
#include "base/compiler_specific.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/no_destructor.h"
#include "base/pickle.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "browser_core/ad_block.h"
#include "browser_core/agent_tabs_close.h"
#include "browser_core/archive.h"
#include "browser_core/auto_archive.h"
#include "browser_core/closed_rule.h"
#include "browser_core/closed_windows.h"
#include "browser_core/crash_reports.h"
#include "browser_core/favorites.h"
#include "browser_core/handed.h"
#include "browser_core/host.h"
#include "browser_core/idle_unload.h"
#include "browser_core/kept_rule.h"
#include "browser_core/launch_space_rule.h"
#include "browser_core/profiles.h"
#include "browser_core/session_keep_rule.h"
#include "browser_core/space.h"
#include "browser_core/sync_settings.h"
#include "browser_core/sync_spaces.h"
#include "browser_core/system_engine.h"
#include "browser_core/tab.h"
#include "browser_core/webrtc.h"
#include "browser_core/window.h"
#include "chrome/browser/browser_process.h"
#include "build/build_config.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "components/sessions/content/content_serialized_navigation_builder.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "components/sessions/core/session_constants.h"
#include "components/sync/protocol/unique_position.pb.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/storage_partition.h"
#include "content/public/browser/web_contents.h"
#include "ui/native_theme/native_theme.h"
#include "ui/views/widget/widget.h"
#include "url/gurl.h"

namespace browser_core {

namespace {

struct SavedWindow {
  int space = 0;
  gfx::Rect bounds;
  double sidebar_width = 0;
  std::string kept;
  bool fullscreen = false;
  bool maximized = false;
};

struct ArchivedHistory {
  size_t index = 0;
  SavedTab tab;
};

struct Saved {
  std::vector<SavedTab> favorites;
  std::vector<SavedSpace> spaces;
  std::vector<SavedWindow> windows;
  std::vector<ArchivedTab> archive;
  std::vector<std::optional<ArchivedHistory>> archive_history;
  std::vector<ClosedWindow> closed_windows;
  int favorites_scope = BC_FAVORITES_PROFILE;
  std::string kept;
  bc_id last_id = 0;
};

// Until the session is read, the app's Settings are only kept: reading it applies them all.
bool g_settings_applied = false;

std::string& Kept() {
  static base::NoDestructor<std::string> kept;
  return *kept;
}

std::vector<SavedWindow>& LoadedWindows() {
  static base::NoDestructor<std::vector<SavedWindow>> windows;
  return *windows;
}
void UseFrames(std::vector<SavedWindow> windows) {
  LoadedWindows() = std::move(windows);
  if (!UserSettings().restore_windows && !LoadedWindows().empty()) {
    LoadedWindows().erase(LoadedWindows().begin() + 1, LoadedWindows().end());
    LoadedWindows().front().fullscreen = false;
  }
}
std::vector<bc_id>& RestoredSpaces() {
  static base::NoDestructor<std::vector<bc_id>> spaces;
  return *spaces;
}

std::vector<LaunchSpace> LaunchSpaces() {
  std::vector<LaunchSpace> spaces;
  for (bc_id id : RestoredSpaces()) {
    const Space* space = Space::FromId(id);
    spaces.push_back({.agents = !space || space->agent().has_value(),
                      .profile = space ? space->profile() : std::string()});
  }
  return spaces;
}

void ShowAtLaunch(Window& window, size_t at) {
  const bc_id id = RestoredSpaces()[at];
  const Space* space = Space::FromId(id);
  window.ShowSpace(id, UserSettings().restore_windows && space && !space->agent());
}

constexpr int kMaxNavigationSize = 63 * 1024;

std::string Text(const char* text) {
  return text ? std::string(text) : std::string();
}

template <typename T>
base::span<const T> Each(const T* items, size_t count) {
  return items ? UNSAFE_BUFFERS(base::span<const T>(items, count)) : base::span<const T>();
}

Space::Node ReadNode(const bc_saved_node& from) {
  Space::Node node;
  if (from.id) {
    node.id = base::Uuid::ParseLowercase(from.id);
  }
  std::string bytes;
  sync_pb::UniquePosition position;
  if (from.position && base::Base64Decode(from.position, &bytes) &&
      position.ParseFromString(bytes)) {
    node.position = syncer::UniquePosition::FromProto(position);
  }
  return node;
}

SavedTab SaveFavorite(bc_id id, bc_id above) {
  const Tab* saving = Tab::Get(id);
  SavedTab tab = saving ? saving->Save() : SavedTab();
  if (tab.history.empty()) {
    return tab;
  }
  tab.session_storage = saving->SessionStorageId();
  tab.pinned_url = Favorites::Url(id);
  tab.profile = Favorites::ProfileOf(id);
  tab.site = Favorites::SiteOf(id);
  if (const SplitView* split = Favorites::SplitOf(id)) {
    tab.split = above && std::ranges::contains(split->tabs, above);
    tab.stacked = split->stacked;
    if (!split->shares.empty()) {
      tab.share = split->shares[std::ranges::find(split->tabs, id) - split->tabs.begin()];
    }
    tab.expanded = split->expanded == id;
    tab.focused = Favorites::Focused(id) == id;
  }
  return tab;
}

void RestoreFavoriteSplits(const std::vector<SavedTab>& saved, const std::vector<bc_id>& tabs) {
  std::map<std::string, SplitView> runs;
  const auto finish = [](SplitView& run) {
    if (run.tabs.size() > 1) {
      Favorites::RestoreSplit(run);
    }
    run = SplitView();
  };
  for (size_t i = 0; i < saved.size() && i < tabs.size(); ++i) {
    SplitView& run = runs[saved[i].profile];
    if (!saved[i].split) {
      finish(run);
    }
    if (!tabs[i]) {
      continue;
    }
    run.tabs.push_back(tabs[i]);
    run.stacked = run.stacked || saved[i].stacked;
    run.shares.push_back(saved[i].share);
    if (saved[i].expanded) {
      run.expanded = tabs[i];
    }
    if (saved[i].focused) {
      run.focused = tabs[i];
    }
  }
  for (auto& [profile, run] : runs) {
    finish(run);
  }
}

}

SavedTab SaveTab(content::WebContents& contents) {
  content::NavigationController& history = contents.GetController();
  SavedTab tab;
  const int current = history.GetCurrentEntryIndex();
  const int pending = history.GetPendingEntryIndex();
  const int end =
      std::min(current + sessions::gMaxPersistNavigationCount + 1, history.GetEntryCount());
  for (int i = std::max(current - sessions::gMaxPersistNavigationCount, 0); i < end; ++i) {
    content::NavigationEntry* entry =
        i == pending ? history.GetPendingEntry() : history.GetEntryAtIndex(i);
    if (entry->IsInitialEntry()) {
      continue;
    }
    if (i == current) {
      tab.current = tab.history.size();
    }
    tab.history.push_back(sessions::ContentSerializedNavigationBuilder::FromNavigationEntry(
        tab.history.size(), entry));
  }
  if (tab.history.empty() && history.GetPendingEntry()) {
    tab.history.push_back(
        sessions::ContentSerializedNavigationBuilder::FromNavigationEntry(0, history.GetPendingEntry()));
  }
  const Tab* owner = Tab::FromWebContents(&contents);
  if (platform::SystemPage* page = owner ? owner->system_page() : nullptr) {
    if (!tab.history.empty()) {
      tab.history.resize(tab.current + 1);
    }
    const GURL url = page->url();
    if (url.is_valid() && (tab.history.empty() || tab.history.back().virtual_url() != url)) {
      sessions::SerializedNavigationEntry& entry = tab.history.emplace_back();
      entry.set_index(tab.history.size() - 1);
      entry.set_virtual_url(url);
      entry.set_original_request_url(url);
      entry.set_title(page->title());
      entry.set_transition_type(ui::PAGE_TRANSITION_LINK);
      entry.set_timestamp(base::Time::Now());
    }
    if (!tab.history.empty()) {
      tab.current = tab.history.size() - 1;
    }
  }
  const Tab* waiting = Tab::FromWebContents(&contents);
  if (tab.history.empty() && waiting && waiting->waiting()) {
    const content::NavigationController::LoadURLParams& load = *waiting->waiting();
    sessions::SerializedNavigationEntry& entry = tab.history.emplace_back();
    entry.set_virtual_url(load.url);
    entry.set_original_request_url(load.url);
    entry.set_title(waiting->waiting_title());
    entry.set_referrer_url(load.referrer.url);
    entry.set_referrer_policy(static_cast<int>(load.referrer.policy));
    entry.set_transition_type(load.transition_type);
    entry.set_timestamp(base::Time::Now());
  }
  return tab;
}

SavedSpace SaveSpace(const Space& space,
                     bc_id shown,
                     std::vector<bc_id>* today,
                     bool handed_as_users) {
  SavedSpace to;
  to.name = space.name();
  to.node = space.node();
  to.color = space.color();
  to.icon = space.icon();
  to.theme = space.theme();
  to.touched = space.touched();
  to.profile = space.profile();
  to.agent = space.agent();
  to.pinned_open = space.pinned_open();
  int index = 0;
  std::map<bc_id, int> folders;
  const auto folder_of = [&](bc_id id) {
    auto it = folders.find(space.FolderOf(id));
    return it == folders.end() ? -1 : it->second;
  };
  const auto node_of = [&](bc_id id) {
    const Space::Node* node = space.NodeOf(id);
    return node ? *node : Space::Node();
  };
  const auto named_folder = [](const std::map<bc_id, bc_id>& named, bc_id id) {
    auto folder = named.find(id);
    return folder == named.end() ? bc_id{0} : folder->second;
  };
  std::map<bc_id, int> today_folders;
  for (bc_id folder : space.TodayFolders()) {
    today_folders[folder] = static_cast<int>(to.today_folders.size());
    to.today_folders.push_back({.name = space.FolderName(folder),
                                .icon = space.FolderIcon(folder),
                                .open = space.IsOpen(folder),
                                .node = node_of(folder)});
  }
  handed_back::Pinned pinned_rows{.rows = space.pinned_rows()};
  handed_back::Today today_rows{.rows = space.today()};
  if (handed_as_users && !space.agent()) {
    pinned_rows = handed::PinnedWith(space);
    today_rows = handed::TodayWith(space);
  }
  for (auto [ids, tabs] : {std::pair(&std::as_const(pinned_rows.rows), &to.pinned),
                           std::pair(&std::as_const(today_rows.rows), &to.today)}) {
    bc_id above = 0;
    for (bc_id id : *ids) {
      const handed::Mark* mark = handed_as_users ? handed::Of(id) : nullptr;
      if (mark && space.agent()) {
        continue;
      }
      if (space.IsFolder(id)) {
        to.folders.push_back({.name = space.FolderName(id),
                              .icon = space.FolderIcon(id),
                              .open = space.IsOpen(id),
                              .live = space.FolderLive(id),
                              .folder = folder_of(id),
                              .at = to.pinned.size(),
                              .node = node_of(id)});
        folders[id] = static_cast<int>(to.folders.size()) - 1;
        continue;
      }
      const Tab* saving = Tab::Get(id);
      SavedTab tab = saving ? saving->Save() : SavedTab();
      if (tab.history.empty()) {
        continue;
      }
      tab.session_storage = saving->SessionStorageId();
      if (mark) {
        tab.node = mark->node;
        if (mark->pin) {
          tab.pinned_url = mark->pin->url;
          auto folder = folders.find(named_folder(pinned_rows.folders, id));
          tab.folder = folder == folders.end() ? -1 : folder->second;
        } else {
          tab.last_seen = Window::Showing(id) ? base::Time::Now() : saving->last_seen();
          auto folder = today_folders.find(named_folder(today_rows.folders, id));
          tab.folder = folder == today_folders.end() ? -1 : folder->second;
        }
        above = id;
        tabs->push_back(std::move(tab));
        ++index;
        continue;
      }
      if (id == shown) {
        to.shown = index;
      }
      tab.split = above && std::ranges::contains(space.Panes(id), above);
      tab.stacked = tab.split && space.Stacked(id);
      if (tab.split) {
        tab.split_name = space.SplitName(id);
        tab.split_icon = space.SplitIcon(id);
      }
      if (std::vector<double> shares = space.Shares(id); !shares.empty()) {
        std::vector<bc_id> panes = space.Panes(id);
        tab.share = shares[std::ranges::find(panes, id) - panes.begin()];
      }
      tab.expanded = space.Expanded(id) == id;
      above = id;
      tab.pinned_url = space.PinnedUrl(id);
      if (tabs == &to.pinned) {
        tab.folder = folder_of(id);
      } else if (auto it = today_folders.find(space.FolderOf(id)); it != today_folders.end()) {
        tab.folder = it->second;
      }
      tab.node = node_of(id);
      if (tabs == &to.today) {
        tab.last_seen = Window::Showing(id) ? base::Time::Now() : saving->last_seen();
        if (today) {
          today->push_back(id);
        }
      }
      tabs->push_back(std::move(tab));
      ++index;
    }
  }
  bc_id above_favorite = 0;
  for (bc_id id : Favorites::OwnedBy(space.id())) {
    SavedTab tab = SaveFavorite(id, above_favorite);
    if (tab.history.empty()) {
      continue;
    }
    above_favorite = id;
    if (id == shown) {
      to.shown_own_favorite = to.favorites.size();
    }
    to.favorites.push_back(std::move(tab));
  }
  return to;
}

namespace {

Saved Collect() {
  Saved saved;
  std::vector<Window*> windows = Window::All();
  std::erase_if(windows, [](const Window* each) { return each->own_space(); });
  saved.favorites_scope = UserSettings().favorites_scope;
  saved.kept = Kept();
  saved.last_id = LastId();
  std::map<bc_id, int> spaces;
  std::map<bc_id, int> favorites;
  std::map<std::string, bc_id> above;
  for (bc_id id : Favorites::All()) {
    SavedTab tab =
        Favorites::SpaceOf(id) ? SavedTab() : SaveFavorite(id, above[Favorites::ProfileOf(id)]);
    if (tab.history.empty()) {
      continue;
    }
    above[Favorites::ProfileOf(id)] = id;
    favorites[id] = saved.favorites.size();
    saved.favorites.push_back(std::move(tab));
  }
  for (Space* space : Space::All()) {
    if (space->private_session()) {
      continue;
    }
    spaces[space->id()] = saved.spaces.size();
    bc_id shown = 0;
    for (const Window* each : windows) {
      if ((shown = each->SelectedIn(space->id()))) {
        break;
      }
    }
    SavedSpace& to = saved.spaces.emplace_back(
        SaveSpace(*space, shown, nullptr, true));
    if (auto favorite = favorites.find(shown); favorite != favorites.end()) {
      to.shown_favorite = favorite->second;
    }
  }
  for (const Window* window : windows) {
    auto space = spaces.find(window->space());
    views::Widget* widget = window->widget();
    saved.windows.push_back(
        {.space = space == spaces.end() ? 0 : space->second,
         .bounds = window->RestoredFrame(),
         .sidebar_width = window->sidebar_width(),
         .kept = window->kept(),
         .fullscreen = widget && widget->IsFullscreen() && !window->FullScreenForPage(),
#if !BUILDFLAG(IS_MAC)
         .maximized = widget && widget->IsMaximized() && !widget->IsFullscreen(),
#endif
        });
  }
  saved.archive = Archived();
  const std::vector<bc_id> histories = ArchiveWithHistory();
  const std::set<bc_id> with_history(histories.begin(), histories.end());
  for (const ArchivedTab& row : saved.archive) {
    size_t index = 0;
    const SavedTab* tab = with_history.contains(row.tab)
                              ? Window::ClosedHistory(row.tab, &index)
                              : nullptr;
    saved.archive_history.push_back(
        tab ? std::optional<ArchivedHistory>(ArchivedHistory{.index = index, .tab = *tab})
            : std::nullopt);
  }
  saved.closed_windows = ClosedWindows();
  return saved;
}

std::string SidebarProfile(const std::string& dir) {
  Profile* start = dir.empty() ? StartProfile() : nullptr;
  return start ? DirOf(start) : dir;
}

// The session as the app writes it. What it points to lasts as long as this.
class ForApp {
 public:
  explicit ForApp(Saved saved) : saved_(std::move(saved)) {
    spaces_.reserve(saved_.spaces.size());
    for (const SavedSpace& space : saved_.spaces) {
      spaces_.push_back(ForSpace(space));
    }
    for (const SavedWindow& window : saved_.windows) {
      windows_.push_back({.space = window.space,
                          .x = window.bounds.x(),
                          .y = window.bounds.y(),
                          .width = window.bounds.width(),
                          .height = window.bounds.height(),
                          .sidebar_width = window.sidebar_width,
                          .kept = window.kept.c_str(),
                          .fullscreen = window.fullscreen,
                          .maximized = window.maximized});
    }
    archive_.reserve(saved_.archive.size());
    for (size_t at = 0; at < saved_.archive.size(); ++at) {
      const ArchivedTab& tab = saved_.archive[at];
      bc_saved_archived& row = archive_.emplace_back();
      row.url = Keep(tab.url.spec());
      row.title = tab.title.c_str();
      row.archived = tab.archived.InMillisecondsFSinceUnixEpochIgnoringNull();
      row.little = tab.little;
      row.space = tab.space.is_valid() ? Keep(tab.space.AsLowercaseString()) : nullptr;
      row.reopens = tab.reopens;
      row.profile = tab.profile.c_str();
      if (at < saved_.archive_history.size() && saved_.archive_history[at]) {
        row.saved = &single_.emplace_back(ForTab(saved_.archive_history[at]->tab));
        row.index = saved_.archive_history[at]->index;
      }
    }
    for (const ClosedWindow& window : saved_.closed_windows) {
      closed_windows_.push_back(
          {.closed = window.closed.InMillisecondsFSinceUnixEpochIgnoringNull(),
           .space = Keep(window.space.AsLowercaseString()),
           .tab = window.tab.is_valid() ? Keep(window.tab.AsLowercaseString()) : nullptr,
           .x = window.bounds.x(),
           .y = window.bounds.y(),
           .width = window.bounds.width(),
           .height = window.bounds.height(),
           .sidebar_width = window.sidebar_width,
           .fullscreen = window.fullscreen,
           .maximized = window.maximized,
           .profile = window.profile.c_str()});
    }
    std::tie(session_.favorites, session_.favorites_count) = ForTabs(saved_.favorites);
    session_.spaces = spaces_.data();
    session_.spaces_count = spaces_.size();
    session_.windows = windows_.data();
    session_.windows_count = windows_.size();
    session_.archive = archive_.data();
    session_.archive_count = archive_.size();
    session_.closed_windows = closed_windows_.data();
    session_.closed_windows_count = closed_windows_.size();
    session_.favorites_scope = saved_.favorites_scope;
    session_.kept = saved_.kept.c_str();
    session_.last_id = saved_.last_id;
    session_.start_profile = Keep(SidebarProfile(std::string()));
  }

  ForApp(const ForApp&) = delete;
  ForApp& operator=(const ForApp&) = delete;

  const bc_saved_session* get() const { return &session_; }

 private:
  const char* Keep(std::string text) { return texts_.emplace_back(std::move(text)).c_str(); }

  bc_saved_node ForNode(const Space::Node& node) {
    std::string position;
    if (node.position.IsValid()) {
      node.position.SerializeToString(&position);
    }
    return {.id = node.id.is_valid() ? Keep(node.id.AsLowercaseString()) : nullptr,
            .position = node.position.IsValid() ? Keep(base::Base64Encode(position)) : nullptr};
  }

  bc_saved_tab ForTab(const SavedTab& tab) {
    std::vector<const char*>& history = histories_.emplace_back();
    for (const sessions::SerializedNavigationEntry& navigation : tab.history) {
      base::Pickle pickle;
      navigation.WriteToPickle(kMaxNavigationSize, &pickle);
      history.push_back(Keep(base::Base64Encode(pickle.AsBytes())));
    }
    bc_saved_tab to{};
    to.history = history.data();
    to.history_count = history.size();
    to.current = tab.current;
    to.pinned_url = tab.pinned_url.is_valid() ? Keep(tab.pinned_url.spec()) : nullptr;
    to.seen = tab.last_seen.is_null() ? 0 : tab.last_seen.InMillisecondsFSinceUnixEpoch();
    to.name = tab.name.c_str();
    to.icon = tab.icon.c_str();
    to.split = tab.split;
    to.stacked = tab.stacked;
    to.split_name = tab.split_name.c_str();
    to.split_icon = tab.split_icon.c_str();
    to.share = tab.share;
    to.expanded = tab.expanded;
    to.focused = tab.focused;
    to.muted = tab.muted;
    to.folder = tab.folder;
    to.node = ForNode(tab.node);
    to.profile = tab.profile.c_str();
    to.site = tab.site;
    to.session_storage = tab.session_storage.c_str();
    return to;
  }

  std::pair<const bc_saved_tab*, size_t> ForTabs(const std::vector<SavedTab>& tabs) {
    std::vector<bc_saved_tab> list;
    for (const SavedTab& tab : tabs) {
      list.push_back(ForTab(tab));
    }
    const std::vector<bc_saved_tab>& kept = tab_lists_.emplace_back(std::move(list));
    return {kept.data(), kept.size()};
  }

  std::pair<const bc_saved_folder*, size_t> ForFolders(const std::vector<SavedFolder>& folders) {
    std::vector<bc_saved_folder> list;
    for (const SavedFolder& folder : folders) {
      list.push_back({.name = folder.name.c_str(),
                      .icon = folder.icon.c_str(),
                      .open = folder.open,
                      .live = folder.live,
                      .folder = folder.folder,
                      .at = folder.at,
                      .node = ForNode(folder.node)});
    }
    const std::vector<bc_saved_folder>& kept = folder_lists_.emplace_back(std::move(list));
    return {kept.data(), kept.size()};
  }

  bc_saved_space ForSpace(const SavedSpace& space) {
    bc_saved_space to{};
    to.name = space.name.c_str();
    to.node = ForNode(space.node);
    to.has_color = space.color.has_value();
    to.color = space.color.value_or(0);
    to.icon = space.icon.c_str();
    to.theme = space.theme.c_str();
    to.touched = space.touched;
    to.pinned_open = space.pinned_open;
    to.profile = space.profile.c_str();
    to.agent_id = space.agent ? space.agent->id.c_str() : nullptr;
    to.agent_name = space.agent ? space.agent->name.c_str() : nullptr;
    std::tie(to.pinned, to.pinned_count) = ForTabs(space.pinned);
    std::tie(to.folders, to.folders_count) = ForFolders(space.folders);
    std::tie(to.today, to.today_count) = ForTabs(space.today);
    std::tie(to.today_folders, to.today_folders_count) = ForFolders(space.today_folders);
    std::tie(to.favorites, to.favorites_count) = ForTabs(space.favorites);
    to.shown = space.shown;
    to.shown_favorite = space.shown_favorite;
    to.shown_own_favorite = space.shown_own_favorite;
    return to;
  }

  const Saved saved_;
  std::deque<std::string> texts_;
  std::deque<std::vector<const char*>> histories_;
  std::deque<std::vector<bc_saved_tab>> tab_lists_;
  std::deque<std::vector<bc_saved_folder>> folder_lists_;
  std::deque<bc_saved_tab> single_;
  std::vector<bc_saved_space> spaces_;
  std::vector<bc_saved_window> windows_;
  std::vector<bc_saved_archived> archive_;
  std::vector<bc_saved_closed_window> closed_windows_;
  bc_saved_session session_{};
};

// A tab as the app read it, or none when one of its pages isn't readable.
std::optional<SavedTab> ReadTab(const bc_saved_tab& from) {
  SavedTab tab;
  for (const char* const page : Each(from.history, from.history_count)) {
    std::optional<std::vector<uint8_t>> bytes = page ? base::Base64Decode(page) : std::nullopt;
    if (!bytes) {
      return std::nullopt;
    }
    base::Pickle pickle = base::Pickle::WithUnownedBuffer(*bytes);
    base::PickleIterator iterator(pickle);
    if (!tab.history.emplace_back().ReadFromPickle(&iterator)) {
      return std::nullopt;
    }
  }
  if (from.current < 0 || from.current >= static_cast<int>(tab.history.size())) {
    return std::nullopt;
  }
  tab.current = from.current;
  tab.pinned_url = GURL(Text(from.pinned_url));
  if (from.seen != 0) {
    tab.last_seen = base::Time::FromMillisecondsSinceUnixEpoch(from.seen);
  }
  tab.name = Text(from.name);
  tab.icon = Text(from.icon);
  tab.split = from.split;
  tab.stacked = from.split && from.stacked;
  if (from.split) {
    tab.split_name = Text(from.split_name);
    tab.split_icon = Text(from.split_icon);
  }
  tab.share = from.share;
  tab.expanded = from.expanded;
  tab.focused = from.focused;
  tab.muted = from.muted;
  tab.folder = from.folder;
  tab.node = ReadNode(from.node);
  tab.profile = Text(from.profile);
  tab.site = std::max(from.site, 0);
  tab.session_storage = Text(from.session_storage);
  return tab;
}

// Reads |from| into |to|; where each landed in it, -1 for one left out.
std::vector<int> ReadTabs(base::span<const bc_saved_tab> from, std::vector<SavedTab>& to) {
  std::vector<int> at;
  for (const bc_saved_tab& each : from) {
    std::optional<SavedTab> tab = ReadTab(each);
    at.push_back(tab ? static_cast<int>(to.size()) : -1);
    if (tab) {
      to.push_back(std::move(*tab));
    }
  }
  return at;
}

int Moved(int index, const std::vector<int>& at) {
  return index >= 0 && static_cast<size_t>(index) < at.size() ? at[index] : -1;
}

SavedFolder ReadFolder(const bc_saved_folder& from) {
  return {.name = Text(from.name),
          .icon = Text(from.icon),
          .open = from.open,
          .live = from.live,
          .folder = from.folder,
          .at = from.at,
          .node = ReadNode(from.node)};
}

SavedSpace ReadSpace(const bc_saved_space& from, const std::vector<int>& favorites) {
  SavedSpace to;
  to.name = Text(from.name);
  to.node = ReadNode(from.node);
  if (from.has_color) {
    to.color = from.color & 0xffffff;
  }
  to.icon = Text(from.icon);
  to.theme = Text(from.theme);
  to.touched = from.touched;
  to.pinned_open = from.pinned_open;
  to.profile = Text(from.profile);
  if (from.agent_id && *from.agent_id) {
    to.agent = Space::Agent{.id = from.agent_id, .name = Text(from.agent_name)};
  }
  const std::vector<int> pinned = ReadTabs(Each(from.pinned, from.pinned_count), to.pinned);
  const std::vector<int> today = ReadTabs(Each(from.today, from.today_count), to.today);
  for (const bc_saved_folder& each : Each(from.folders, from.folders_count)) {
    SavedFolder& folder = to.folders.emplace_back(ReadFolder(each));
    // A pinned tab above it that couldn't be read leaves it that much higher.
    const size_t above = std::min(folder.at, pinned.size());
    folder.at = static_cast<size_t>(
        std::count_if(pinned.begin(), pinned.begin() + above, [](int at) { return at >= 0; }));
  }
  for (const bc_saved_folder& each : Each(from.today_folders, from.today_folders_count)) {
    to.today_folders.push_back(ReadFolder(each));
  }
  const int pinned_count = static_cast<int>(pinned.size());
  if (from.shown < pinned_count) {
    to.shown = Moved(from.shown, pinned);
  } else if (const int shown = Moved(from.shown - pinned_count, today); shown >= 0) {
    to.shown = static_cast<int>(to.pinned.size()) + shown;
  }
  to.shown_favorite = Moved(from.shown_favorite, favorites);
  const std::vector<int> own =
      ReadTabs(Each(from.favorites, from.favorites_count), to.favorites);
  to.shown_own_favorite = Moved(from.shown_own_favorite, own);
  return to;
}

// The session as the app read it, with what Chromium can't read of it left out.
Saved FromApp(const bc_saved_session& from) {
  Saved saved;
  const std::vector<int> favorites =
      ReadTabs(Each(from.favorites, from.favorites_count), saved.favorites);
  for (const bc_saved_space& space : Each(from.spaces, from.spaces_count)) {
    saved.spaces.push_back(ReadSpace(space, favorites));
  }
  const int last_space = std::max(static_cast<int>(saved.spaces.size()) - 1, 0);
  for (const bc_saved_window& window : Each(from.windows, from.windows_count)) {
    saved.windows.push_back(
        {.space = std::clamp(window.space, 0, last_space),
         .bounds = gfx::Rect(window.x, window.y, window.width, window.height),
         .sidebar_width = window.sidebar_width,
         .kept = kept_rule::Clamp(window.kept),
         .fullscreen = window.fullscreen,
         .maximized = window.maximized});
  }
  for (const bc_saved_archived& row : Each(from.archive, from.archive_count)) {
    const GURL url(Text(row.url));
    if (!url.is_valid()) {
      continue;
    }
    saved.archive.push_back({.url = url,
                             .title = Text(row.title),
                             .archived = base::Time::FromMillisecondsSinceUnixEpoch(row.archived),
                             .little = row.little,
                             .space = base::Uuid::ParseLowercase(Text(row.space)),
                             .reopens = row.reopens,
                             .profile = Text(row.profile)});
    std::optional<SavedTab> kept = row.saved ? ReadTab(*row.saved) : std::nullopt;
    saved.archive_history.push_back(
        kept ? std::optional<ArchivedHistory>(
                   ArchivedHistory{.index = row.index, .tab = std::move(*kept)})
             : std::nullopt);
  }
  for (const bc_saved_closed_window& window : Each(from.closed_windows, from.closed_windows_count)) {
    saved.closed_windows.push_back(
        {.closed = base::Time::FromMillisecondsSinceUnixEpoch(window.closed),
         .bounds = gfx::Rect(window.x, window.y, window.width, window.height),
         .maximized = window.maximized,
         .fullscreen = window.fullscreen,
         .sidebar_width = window.sidebar_width,
         .space = base::Uuid::ParseLowercase(Text(window.space)),
         .tab = base::Uuid::ParseLowercase(Text(window.tab)),
         .profile = Text(window.profile)});
  }
  saved.favorites_scope = from.favorites_scope;
  saved.kept = kept_rule::Clamp(from.kept);
  saved.last_id = from.last_id;
  return saved;
}

void PutBackSidebar(Window& window, const std::string& dir, const Saved& saved) {
  Profile* profile = ProfileFor(dir);
  const bool any = std::ranges::any_of(saved.spaces, [](const SavedSpace& space) {
    return !space.agent;
  });
  if (!profile || DirOf(profile) != dir || !any) {
    return;
  }
  std::vector<bc_id> old;
  for (Space* space : Space::All()) {
    if (!space->agent() && SidebarProfile(space->profile()) == dir) {
      old.push_back(space->id());
    }
  }
  const Space* shown = Space::FromId(window.space());
  const base::Uuid shown_node = shown ? shown->node().id : base::Uuid();
  std::vector<bc_id> favorites;
  if (Favorites::scope() == BC_FAVORITES_PROFILE) {
    for (bc_id tab : Favorites::Of(dir)) {
      if (!Favorites::SpaceOf(tab)) {
        Window::CloseTab(tab);
      }
    }
    for (const SavedTab& saved_tab : saved.favorites) {
      const bc_id tab = favorites.emplace_back(Tab::Restore(profile, saved_tab));
      if (tab) {
        Favorites::Restore(tab,
                           saved_tab.pinned_url.is_valid()
                               ? saved_tab.pinned_url
                               : saved_tab.history[saved_tab.current].virtual_url(),
                           0, saved_tab.site);
      }
    }
    RestoreFavoriteSplits(saved.favorites, favorites);
  } else if (Favorites::scope() == BC_FAVORITES_EVERY) {
    const std::vector<bc_id> now = Favorites::Of(dir);
    for (const SavedTab& saved_tab : saved.favorites) {
      auto same = std::ranges::find_if(now, [&](bc_id tab) {
        return saved_tab.site > 0 && Favorites::SiteOf(tab) == saved_tab.site;
      });
      favorites.push_back(same == now.end() ? 0 : *same);
    }
  }
  bc_id show = 0;
  for (const SavedSpace& saved_space : saved.spaces) {
    if (saved_space.agent) {
      continue;
    }
    Space* space = RestoreSpace(window, DirOf(profile), saved_space);
    const int favorite = saved_space.shown_favorite;
    if (favorite >= 0 && static_cast<size_t>(favorite) < favorites.size() &&
        favorites[favorite]) {
      window.SetSelectedIn(space->id(), favorites[favorite]);
    }
    if (!show || (shown_node.is_valid() && saved_space.node.id == shown_node)) {
      show = space->id();
    }
  }
  Favorites::Complete();
  window.ShowSpace(show);
  for (bc_id space : old) {
    Window::DeleteSpace(space);
  }
  fprintf(stderr, "browser: sidebar of %s restored, %zu Spaces\n", dir.c_str(),
          saved.spaces.size());
}

void LoadLaterProfiles(std::set<std::string> dirs);
void LaterProfileArrived(const std::string& dir, Profile* profile);

// When the session is written is the app's: the core says it changed, and the app asks for it a
// while after. A close that keeps the session, and a quit, write it at once.
class Saver {
 public:
  Saver()
      : closing_all_(chrome::AddClosingAllBrowsersCallback(
            base::BindRepeating(&Saver::OnClosingAll, base::Unretained(this)))) {}

  void Load(base::OnceClosure loaded) {
    loading_ = std::move(loaded);
    if (Host().session_load) {
      Host().session_load(Host().context);
    } else {
      Read(std::nullopt);
    }
  }

  void Read(std::optional<Saved> saved) {
    if (!loading_) {
      return;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Saver::OnRead, base::Unretained(this), std::move(loading_),
                                  std::move(saved)));
  }

  void Changed() {
    if (keep_.saves()) {
      pending_ = true;
      if (Host().session_changed) {
        Host().session_changed(Host().context);
      }
    }
  }

  void Save(bool even_unchanged) {
    if ((pending_ || even_unchanged) && keep_.saves()) {
      Write(false);
    }
  }

  void Keep() {
    if (keep_.saves()) {
      Write(true);
      keep_.Keep();
      if (!browser_shutdown::IsTryingToQuit()) {
        // A closed last window leaves the app running on Mac, and the next
        // window puts back what was open as the first of them closed.
        snapshot_ = Collect();
        UseFrames(snapshot_->windows);
      }
    }
  }

  void Resume(const SessionKeepRule::Windows& windows) {
    if (keep_.Resume(windows)) {
      fprintf(stderr, "browser: session saved again after a close was called off\n");
      snapshot_.reset();
      Changed();
      sync_spaces::Changed();
    }
  }

  bool has_snapshot() const { return snapshot_.has_value(); }
  std::optional<Saved> TakeSnapshot() { return std::exchange(snapshot_, std::nullopt); }

  bool kept() const { return !keep_.saves(); }

  void Flush() {
    if (pending_) {
      Write(true);
    }
  }

  std::optional<Saved> TakeLoaded() { return std::exchange(loaded_, std::nullopt); }

 private:
  void Write(bool now) {
    pending_ = false;
    if (Host().session_write) {
      const ForApp session(Collect());
      Host().session_write(Host().context, session.get(), now);
    }
  }

  void OnClosingAll(bool closing) {
    if (closing) {
      ForgetActiveProfiles();
    } else {
      ResumeSession();
    }
    if (!closing || !keep_.saves() ||
        browser_shutdown::GetShutdownType() != browser_shutdown::ShutdownType::kEndSession) {
      return;
    }
    keep_.Keep();
    Write(true);
  }

  void OnRead(base::OnceClosure loaded, std::optional<Saved> saved) {
    if (saved && saved->last_id) {
      StartIdsAfter(saved->last_id);
    }
    if (saved) {
      std::vector<std::pair<bc_id, ArchivedHistory>> histories;
      for (size_t at = 0; at < saved->archive_history.size(); ++at) {
        if (std::optional<ArchivedHistory>& history = saved->archive_history[at]) {
          saved->archive[at].tab = NewId();
          histories.emplace_back(saved->archive[at].tab, std::move(*history));
        }
      }
      LoadArchive(std::exchange(saved->archive, {}));
      for (auto& [tab, history] : histories) {
        auto row = std::ranges::find(Archived(), tab, &ArchivedTab::tab);
        if (row != Archived().end()) {
          Window::LoadClosedHistory(*row, history.index, std::move(history.tab));
        }
      }
      LoadClosedWindows(std::exchange(saved->closed_windows, {}));
      UserSettings().favorites_scope = saved->favorites_scope;
      Kept() = std::move(saved->kept);
      UseFrames(std::exchange(saved->windows, {}));
    }
    ApplyAdBlocking();
    ApplyAutoPictureInPicture();
    ApplyWebRtc();
    ApplyAppearance();
    ArchiveDefaultRead();
    g_settings_applied = true;
    sync_settings::Read();
    std::set<std::string> now;
    std::set<std::string> later;
    if (saved) {
      std::vector<size_t> shown;
      for (const SavedWindow& window : LoadedWindows()) {
        shown.push_back(static_cast<size_t>(window.space));
      }
      if (shown.empty()) {
        shown.push_back(0);
      }
      for (size_t at = 0; at < saved->spaces.size(); ++at) {
        const SavedSpace& space = saved->spaces[at];
        const bool needed = space.agent || std::ranges::contains(shown, at);
        (needed ? now : later).insert(space.profile);
        const int favorite = space.shown_favorite;
        if (needed && favorite >= 0 && static_cast<size_t>(favorite) < saved->favorites.size()) {
          now.insert(saved->favorites[favorite].profile);
        }
      }
      for (const SavedTab& favorite : saved->favorites) {
        later.insert(favorite.profile);
      }
      for (const std::string& dir : now) {
        later.erase(dir);
      }
      now.erase(std::string());
      later.erase(std::string());
    }
    loaded_ = std::move(saved);
    ExpectProfiles(later, base::BindRepeating(&LaterProfileArrived));
    LoadProfiles(now, base::BindOnce(
                          [](base::OnceClosure loaded, std::set<std::string> later) {
                            std::move(loaded).Run();
                            base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
                                FROM_HERE, base::BindOnce(&LoadLaterProfiles, std::move(later)));
                          },
                          std::move(loaded), std::move(later)));
  }

  base::CallbackListSubscription closing_all_;
  base::OnceClosure loading_;
  std::optional<Saved> loaded_;
  SessionKeepRule keep_;
  std::optional<Saved> snapshot_;
  bool pending_ = false;
};

Saver* g_saver = nullptr;


}

void LoadSession(base::OnceClosure loaded) {
  g_saver = new Saver();
  g_saver->Load(std::move(loaded));
}

void ReadSession(const bc_saved_session* session) {
  if (g_saver) {
    g_saver->Read(session && session->spaces_count ? std::optional(FromApp(*session))
                                                   : std::nullopt);
  }
}

void SaveSession(bool even_unchanged) {
  if (g_saver) {
    g_saver->Save(even_unchanged);
  }
}

void SessionChanged() {
  if (g_saver) {
    g_saver->Changed();
  }
  if (!SessionKept()) {
    // While a closed window's session is kept, Spaces are emptying out and
    // come back with the next window: other devices are not told of that.
    sync_spaces::Changed();
  }
  sync_settings::Changed();
}

void KeepSession() {
  if (g_saver) {
    g_saver->Keep();
  }
}

void ResumeSession() {
  if (!g_saver) {
    return;
  }
  SessionKeepRule::Windows windows{.quitting = browser_shutdown::IsTryingToQuit()};
  for (const Window* window : Window::All()) {
    if (!window->own_space()) {
      (window->closing() ? windows.regular_closing : windows.regular_open) = true;
    }
  }
  g_saver->Resume(windows);
}

void FlushSession() {
  if (g_saver) {
    g_saver->Flush();
  }
}

bool SessionKept() {
  return g_saver && g_saver->kept();
}

Settings& UserSettings() {
  static Settings settings;
  return settings;
}

void UseSettings(Settings next) {
  Settings& now = UserSettings();
  next.favorites_scope = now.favorites_scope;
  if (!g_settings_applied) {
    now = std::move(next);
    return;
  }
  if (next.values.languages != now.values.languages && next.values.languages &&
      !ChromiumTakesLanguages(*next.values.languages)) {
    next.values.languages = now.values.languages;
  }
  const Settings was = now;
  // These act on their change themselves.
  const bool sending = next.send_crash_reports;
  const bool system_engine = next.system_engine;
  const bool cookie_notices_hidden = next.cookie_notices_hidden;
  next.send_crash_reports = was.send_crash_reports;
  next.system_engine = was.system_engine;
  next.cookie_notices_hidden = was.cookie_notices_hidden;
  now = std::move(next);
  crash_reports::SetSending(sending);
  system_engine::SetOn(system_engine);
  if (cookie_notices_hidden != was.cookie_notices_hidden) {
    SetCookieNoticesHidden(cookie_notices_hidden);
  }
  if (now.archive_after != was.archive_after ||
      now.little_archive_after != was.little_archive_after) {
    ScheduleAutoArchive();
  }
  if (now.unload_idle_tabs != was.unload_idle_tabs) {
    UnloadIdleTabsSoon();
  }
  if (now.ad_blocking != was.ad_blocking || now.ad_block_lists != was.ad_block_lists ||
      now.ad_block_filters != was.ad_block_filters) {
    ApplyAdBlocking();
  }
  if (now.relay_calls != was.relay_calls) {
    ApplyWebRtc();
  }
  if (now.auto_picture_in_picture != was.auto_picture_in_picture) {
    ApplyAutoPictureInPicture();
  }
  if (now.appearance != was.appearance) {
    ApplyAppearance();
  }
  if (now.values.agent_tabs_close_after != was.values.agent_tabs_close_after) {
    ThreadTabsRearm();
  }
  const std::pair<bool, Everyday> everyday[] = {
      {now.ask_where_to_save != was.ask_where_to_save, Everyday::kAskWhereToSave},
      {now.page_zoom != was.page_zoom, Everyday::kPageZoom},
      {now.notification_prompts != was.notification_prompts, Everyday::kNotificationPrompts},
      {now.values.block_third_party_cookies != was.values.block_third_party_cookies,
       Everyday::kThirdPartyCookies},
      {now.values.spell_check != was.values.spell_check, Everyday::kSpellCheck},
      {now.values.languages != was.values.languages, Everyday::kLanguages},
  };
  for (const auto& [changed, which] : everyday) {
    if (changed) {
      ApplyEveryday(which);
    }
  }
  sync_settings::Changed();
}

void ApplyAppearance() {
#if !BUILDFLAG(IS_MAC)
  using Scheme = ui::NativeTheme::PreferredColorScheme;
  const int appearance = UserSettings().appearance;
  ui::NativeTheme::SetPreferredColorSchemeOverride(appearance == 1   ? std::optional(Scheme::kLight)
                                                   : appearance == 2 ? std::optional(Scheme::kDark)
                                                                     : std::nullopt);
#endif
}

const std::string& KeptState() {
  return Kept();
}

void SetKeptState(std::string text) {
  if (Kept() != text) {
    Kept() = std::move(text);
    SessionChanged();
  }
}

double SavedSidebarWidth() {
  return LoadedWindows().empty() ? 0 : LoadedWindows().front().sidebar_width;
}

std::vector<gfx::Rect> SavedWindowFrames() {
  std::vector<gfx::Rect> frames;
  for (const SavedWindow& window : LoadedWindows()) {
    frames.push_back(window.bounds);
  }
  return frames;
}

bool SavedWindowMaximized(size_t index) {
  return index < LoadedWindows().size() && LoadedWindows()[index].maximized;
}

bool RestoreSavedWindow(Window& window, size_t index) {
  if (index >= LoadedWindows().size()) {
    return false;
  }
  const SavedWindow& saved = LoadedWindows()[index];
  window.SetSidebarWidth(saved.sidebar_width);
  window.RestoreKept(saved.kept);
  const size_t saved_at = static_cast<size_t>(saved.space);
  if (saved_at >= RestoredSpaces().size() || !RestoredSpaces()[saved_at]) {
    return false;
  }
  const size_t at = SpaceShownAtLaunch(LaunchSpaces(), saved_at).value_or(saved_at);
  const bc_id space = RestoredSpaces()[at];
  for (const Window* each : Window::All()) {
    if (bc_id tab = &window == each ? 0 : each->SelectedIn(space)) {
      window.SetSelectedIn(space, tab);
      break;
    }
  }
  ShowAtLaunch(window, at);
  if (index == 0 && saved.fullscreen && window.widget()) {
    window.widget()->SetFullscreen(true);
  }
  return true;
}

Space* RestoreSpace(Window& window,
                    const std::string& profile,
                    const SavedSpace& saved_space,
                    bc_id id,
                    size_t at) {
  Space* space = Space::Create(saved_space.name, id, saved_space.agent, at);
  space->SetColor(saved_space.color);
  space->SetIcon(saved_space.icon);
  space->SetTheme(saved_space.theme);
  space->SetPinnedOpen(saved_space.pinned_open);
  space->SetTouched(saved_space.touched);
  space->SetProfile(profile);
  const bool whole = UserSettings().restore_windows;
  const bool selects = whole && !saved_space.agent;
  const auto restore = [&](const SavedTab& saved_tab, int index) -> bc_id {
    const bc_id tab = Tab::Restore(profile, saved_tab);
    if (tab && selects && index == saved_space.shown) {
      window.SetSelectedIn(space->id(), tab);
    }
    return tab;
  };
  const int pinned = static_cast<int>(saved_space.pinned.size());
  std::vector<bc_id> pinned_ids(saved_space.pinned.size());
  std::vector<bc_id> today_ids(saved_space.today.size());
  std::vector<bc_id> folder_ids;
  const auto in = [&](int folder) {
    return folder >= 0 && folder < static_cast<int>(folder_ids.size()) ? folder_ids[folder] : 0;
  };
  std::map<bc_id, Space::Node> nodes;
  const auto restore_folders = [&](size_t above) {
    while (folder_ids.size() < saved_space.folders.size() &&
           saved_space.folders[folder_ids.size()].at <= above) {
      const SavedFolder& saved_folder = saved_space.folders[folder_ids.size()];
      const bc_id folder = space->AddFolder(saved_folder.name, in(saved_folder.folder),
                                            space->pinned_rows().size());
      space->SetOpen(folder, saved_folder.open);
      space->SetFolderIcon(folder, saved_folder.icon);
      space->SetFolderLive(folder, saved_folder.live);
      nodes[folder] = saved_folder.node;
      folder_ids.push_back(folder);
    }
  };
  for (int j = 0; j < pinned; ++j) {
    restore_folders(j);
    const SavedTab& saved_tab = saved_space.pinned[j];
    if (bc_id tab = pinned_ids[j] = restore(saved_tab, j)) {
      nodes[tab] = saved_tab.node;
      space->AddPinned(tab, in(saved_tab.folder), space->pinned_rows().size(),
                       saved_tab.pinned_url.is_valid()
                           ? saved_tab.pinned_url
                           : saved_tab.history[saved_tab.current].virtual_url());
    }
  }
  restore_folders(saved_space.pinned.size());
  space->RestoreNodes(saved_space.node, nodes);
  std::vector<bc_id> own_favorites;
  for (size_t j = 0; j < saved_space.favorites.size(); ++j) {
    const SavedTab& saved_tab = saved_space.favorites[j];
    const bc_id tab = own_favorites.emplace_back(Tab::Restore(profile, saved_tab));
    if (tab) {
      Favorites::Restore(tab,
                         saved_tab.pinned_url.is_valid()
                             ? saved_tab.pinned_url
                             : saved_tab.history[saved_tab.current].virtual_url(),
                         space->id(), saved_tab.site);
      if (selects && static_cast<int>(j) == saved_space.shown_own_favorite) {
        window.SetSelectedIn(space->id(), tab);
      }
    }
  }
  RestoreFavoriteSplits(saved_space.favorites, own_favorites);
  for (size_t j = saved_space.today.size(); j-- > 0;) {
    if (!whole) {
      const SavedTab& saved_tab = saved_space.today[j];
      if (!saved_space.agent && saved_tab.current >= 0 &&
          static_cast<size_t>(saved_tab.current) < saved_tab.history.size()) {
        const sessions::SerializedNavigationEntry& entry = saved_tab.history[saved_tab.current];
        Archive(0, entry.virtual_url(), base::UTF16ToUTF8(entry.title()), space->node().id,
                false, false, space->profile());
      }
      continue;
    }
    if (bc_id tab = today_ids[j] = restore(saved_space.today[j], pinned + static_cast<int>(j))) {
      space->Add(tab, 0, false);
    }
  }
  std::map<bc_id, Space::Node> today_nodes;
  for (size_t j = 0; j < today_ids.size(); ++j) {
    if (today_ids[j]) {
      today_nodes[today_ids[j]] = saved_space.today[j].node;
    }
  }
  std::vector<std::vector<bc_id>> in_today_folder(saved_space.today_folders.size());
  std::vector<bool> apart(saved_space.today_folders.size());
  int last = -1;
  for (size_t j = 0; j < today_ids.size(); ++j) {
    if (!today_ids[j]) {
      continue;
    }
    const int folder = saved_space.today[j].folder;
    if (folder >= 0 && folder < static_cast<int>(in_today_folder.size())) {
      apart[folder] = apart[folder] || (folder != last && !in_today_folder[folder].empty());
      in_today_folder[folder].push_back(today_ids[j]);
    }
    last = folder;
  }
  for (size_t j = 0; j < in_today_folder.size(); ++j) {
    const SavedFolder& saved_folder = saved_space.today_folders[j];
    if (apart[j]) {
      continue;
    }
    if (bc_id folder = space->AddTodayFolder(saved_folder.name, in_today_folder[j])) {
      space->SetOpen(folder, saved_folder.open);
      space->SetFolderIcon(folder, saved_folder.icon);
      today_nodes[folder] = saved_folder.node;
    }
  }
  if (!today_nodes.empty()) {
    space->RestoreNodes(saved_space.node, today_nodes);
  }
  for (auto [tabs, ids] : {std::pair(&saved_space.pinned, &pinned_ids),
                           std::pair(&saved_space.today, &today_ids)}) {
    std::vector<double> shares;
    bc_id expanded = 0;
    for (size_t j = 0; j < ids->size(); ++j) {
      const SavedTab& tab = (*tabs)[j];
      if (!tab.split || j == 0) {
        shares.clear();
        expanded = 0;
      } else if ((*ids)[j] && (*ids)[j - 1] && space->Split((*ids)[j], (*ids)[j - 1], GURL())) {
        if (tab.stacked) {
          space->SetStacked((*ids)[j], true);
        }
        if (!tab.split_name.empty()) {
          space->SetSplitName((*ids)[j], tab.split_name);
        }
        if (!tab.split_icon.empty()) {
          space->SetSplitIcon((*ids)[j], tab.split_icon);
        }
      }
      if ((*ids)[j]) {
        shares.push_back(tab.share);
        if (tab.expanded) {
          expanded = (*ids)[j];
        }
      }
      if (tab.split && (*ids)[j] && (j + 1 == ids->size() || !(*tabs)[j + 1].split)) {
        space->SetShares((*ids)[j], shares);
        if (expanded) {
          space->SetExpanded(expanded, true);
        }
      }
    }
  }
  return space;
}

namespace {

bool& StaleSessionDataDeleted() {
  static bool deleted = false;
  return deleted;
}
void DeleteStaleSessionData() {
  if (std::exchange(StaleSessionDataDeleted(), true) || !g_browser_process->profile_manager()) {
    return;
  }
  for (Profile* profile : g_browser_process->profile_manager()->GetLoadedProfiles()) {
    if (!profile->IsOffTheRecord()) {
      profile->GetDefaultStoragePartition()->DeleteStaleSessionData();
    }
  }
}

void LoadLaterProfiles(std::set<std::string> dirs) {
  if (browser_shutdown::IsTryingToQuit() || browser_shutdown::HasShutdownStarted()) {
    return;
  }
  LoadProfiles(dirs, base::DoNothing());
}

void LaterProfileArrived(const std::string& dir, Profile* profile) {
  LOG(ERROR) << "browser: profile " << dir << (profile ? "" : " couldn't load,") << " arrived at "
             << base::Time::Now().InMillisecondsSinceUnixEpoch();
  Profile* in = profile ? profile : StartProfile();
  const std::vector<bc_id> tabs = Tab::ProfileArrived(dir, in);
  if (profile && StaleSessionDataDeleted()) {
    profile->GetDefaultStoragePartition()->DeleteStaleSessionData();
  }
  Favorites::Complete();
  Window::HiddenFavoritesGone();
  Window::TabsArrived(tabs);
  ScheduleAutoArchive();
}

bool RestoreSavedSession(Window& window);

bool ReopenSavedSession(Window& window);

}

bool RestoreSession(Window& window) {
  const bool reopening = g_saver && g_saver->has_snapshot() &&
                         std::ranges::none_of(Window::All(), [&window](const Window* each) {
                           return each != &window && !each->own_space();
                         });
  const bool restored = reopening ? ReopenSavedSession(window) : RestoreSavedSession(window);
  if (reopening) {
    ResumeSession();
  }
  DeleteStaleSessionData();
  return restored;
}

namespace {

void PutBackSession(Window& window, Saved* saved);

bool RestoreSavedSession(Window& window) {
  std::optional<Saved> saved = g_saver ? g_saver->TakeLoaded() : std::nullopt;
  if (!saved || !StartProfile() || !Space::All().empty()) {
    return false;
  }
  PutBackSession(window, &*saved);
  return true;
}

// Brings back what was open when the last window closed, in place of what that
// close left of it, with the Spaces of agents as they are.
bool ReopenSavedSession(Window& window) {
  std::optional<Saved> saved = g_saver->TakeSnapshot();
  if (!saved || !StartProfile()) {
    return false;
  }
  std::vector<int> moved;
  std::vector<SavedSpace> staying;
  for (SavedSpace& space : saved->spaces) {
    moved.push_back(space.agent ? -1 : static_cast<int>(staying.size()));
    if (!space.agent) {
      staying.push_back(std::move(space));
    }
  }
  if (staying.empty()) {
    return false;
  }
  saved->spaces = std::move(staying);
  for (SavedWindow& each : saved->windows) {
    const size_t at = static_cast<size_t>(each.space);
    each.space = at < moved.size() ? moved[at] : -1;
  }
  for (bc_id tab : Favorites::All()) {
    if (!Favorites::SpaceOf(tab)) {
      Window::CloseTab(tab);
    }
  }
  for (Space* space : Space::All()) {
    if (!space->agent() && !space->own()) {
      Space::Delete(space->id());
    }
  }
  PutBackSession(window, &*saved);
  return true;
}

void PutBackSession(Window& window, Saved* saved) {
  std::vector<bc_id> favorites;
  for (const SavedTab& saved_tab : saved->favorites) {
    const bc_id tab = favorites.emplace_back(Tab::Restore(saved_tab.profile, saved_tab));
    if (tab) {
      Favorites::Restore(tab,
                         saved_tab.pinned_url.is_valid()
                             ? saved_tab.pinned_url
                             : saved_tab.history[saved_tab.current].virtual_url(),
                         0, saved_tab.site);
    }
  }
  RestoreFavoriteSplits(saved->favorites, favorites);
  RestoredSpaces().clear();
  for (const SavedSpace& saved_space : saved->spaces) {
    Space* space = RestoreSpace(window, HomeFor(saved_space.profile), saved_space);
    RestoredSpaces().push_back(space->id());
    if (UserSettings().restore_windows && !saved_space.agent && saved_space.shown_favorite >= 0 &&
        favorites[saved_space.shown_favorite]) {
      window.SetSelectedIn(space->id(), favorites[saved_space.shown_favorite]);
    }
  }
  Favorites::Complete();
  if (!RestoreSavedWindow(window, 0)) {
    if (const std::optional<size_t> at = SpaceShownAtLaunch(LaunchSpaces(), std::nullopt)) {
      ShowAtLaunch(window, *at);
    }
  }
}

}

bool RestoreSidebar(Window& window, const bc_saved_session& sidebar) {
  const Space* shown = Space::FromId(window.space());
  if (!g_saver || !shown || shown->agent() || window.off_the_record()) {
    return false;
  }
  const std::string dir = SidebarProfile(shown->profile());
  Profile* profile = ProfileFor(dir);
  if (!profile || DirOf(profile) != dir) {
    return false;
  }
  PutBackSidebar(window, dir, FromApp(sidebar));
  return true;
}

}
