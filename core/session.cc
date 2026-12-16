#include "browser_core/session.h"

#include <algorithm>
#include <cstdio>
#include <functional>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/base64.h"
#include "base/callback_list.h"
#include "base/files/file_enumerator.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/files/important_file_writer.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/i18n/time_formatting.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/pickle.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/single_thread_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "base/values.h"
#include "browser_core/ad_block.h"
#include "browser_core/archive.h"
#include "browser_core/auto_archive.h"
#include "browser_core/closed_rule.h"
#include "browser_core/closed_windows.h"
#include "browser_core/favorites.h"
#include "browser_core/handed.h"
#include "browser_core/host.h"
#include "browser_core/kept_rule.h"
#include "browser_core/launch_space_rule.h"
#include "browser_core/pinned_url.h"
#include "browser_core/profiles.h"
#include "browser_core/session_keep_rule.h"
#include "browser_core/sidebar_backups.h"
#include "browser_core/space.h"
#include "browser_core/sync_settings.h"
#include "browser_core/sync_spaces.h"
#include "browser_core/tab.h"
#include "browser_core/webrtc.h"
#include "browser_core/window.h"
#include "chrome/browser/browser_process.h"
#include "build/build_config.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/common/chrome_paths.h"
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
  Settings settings;
  std::string kept;
  bc_id last_id = 0;
};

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

void WriteNode(const Space::Node& node, base::DictValue& dict) {
  if (!node.id.is_valid() || !node.position.IsValid()) {
    return;
  }
  std::string position;
  node.position.SerializeToString(&position);
  dict.Set("id", node.id.AsLowercaseString());
  dict.Set("position", base::Base64Encode(position));
}

Space::Node ReadNode(const base::DictValue& dict) {
  Space::Node node;
  if (const std::string* id = dict.FindString("id")) {
    node.id = base::Uuid::ParseLowercase(*id);
  }
  std::string bytes;
  sync_pb::UniquePosition position;
  if (const std::string* base64 = dict.FindString("position");
      base64 && base::Base64Decode(*base64, &bytes) && position.ParseFromString(bytes)) {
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
    tab.split_layout = split->layout;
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
    run.layout = saved[i].split_layout;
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

std::string ScopeName(int scope) {
  switch (scope) {
    case BC_FAVORITES_EVERY:
      return "every";
    case BC_FAVORITES_SPACE:
      return "space";
    default:
      return "profile";
  }
}

int ScopeFromName(const std::string& name) {
  return name == "every"   ? BC_FAVORITES_EVERY
         : name == "space" ? BC_FAVORITES_SPACE
                           : BC_FAVORITES_PROFILE;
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
        tab.split_layout = space.SplitLayout(id);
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
  saved.settings = UserSettings();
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

std::optional<std::string> ToJson(const Saved& saved) {
  const auto write_folder = [](const std::vector<SavedFolder>& folders, int folder,
                               base::DictValue& dict) {
    if (folder >= 0 && folders[folder].node.id.is_valid()) {
      dict.Set("parent", folders[folder].node.id.AsLowercaseString());
    }
  };
  const auto to_list = [&](const std::vector<SavedTab>& tabs,
                           const std::vector<SavedFolder>* folders = nullptr,
                           bool today = false) {
    base::ListValue list;
    for (const SavedTab& tab : tabs) {
      base::ListValue history;
      for (const sessions::SerializedNavigationEntry& navigation : tab.history) {
        base::Pickle pickle;
        navigation.WriteToPickle(kMaxNavigationSize, &pickle);
        history.Append(base::Base64Encode(pickle.AsBytes()));
      }
      base::DictValue dict;
      dict.Set("history", std::move(history));
      dict.Set("current", tab.current);
      if (tab.pinned_url.is_valid()) {
        dict.Set("pinned_url", tab.pinned_url.spec());
      }
      if (!tab.last_seen.is_null()) {
        dict.Set("seen", tab.last_seen.InMillisecondsFSinceUnixEpoch());
      }
      if (!tab.name.empty()) {
        dict.Set("name", tab.name);
      }
      if (!tab.icon.empty()) {
        dict.Set("icon", tab.icon);
      }
      if (tab.split) {
        dict.Set("split", true);
      }
      if (tab.stacked) {
        dict.Set("stacked", true);
      }
      if (!tab.split_layout.empty()) {
        dict.Set("split_layout", tab.split_layout);
      }
      if (!tab.split_name.empty()) {
        dict.Set("split_name", tab.split_name);
      }
      if (!tab.split_icon.empty()) {
        dict.Set("split_icon", tab.split_icon);
      }
      if (tab.share) {
        dict.Set("share", tab.share);
      }
      if (tab.expanded) {
        dict.Set("expanded", true);
      }
      if (tab.muted) {
        dict.Set("muted", true);
      }
      if (tab.focused) {
        dict.Set("focused", true);
      }
      if (folders) {
        write_folder(*folders, tab.folder, dict);
      }
      if (today && tab.folder >= 0) {
        dict.Set("today_folder", tab.folder);
      }
      WriteNode(tab.node, dict);
      if (!tab.profile.empty()) {
        dict.Set("profile", tab.profile);
      }
      if (tab.site) {
        dict.Set("site", tab.site);
      }
      if (!tab.session_storage.empty()) {
        dict.Set("session_storage", tab.session_storage);
      }
      list.Append(std::move(dict));
    }
    return list;
  };
  base::ListValue spaces;
  for (const SavedSpace& space : saved.spaces) {
    base::ListValue pinned = to_list(space.pinned, &space.folders);
    for (auto folder = space.folders.rbegin(); folder != space.folders.rend(); ++folder) {
      base::DictValue row = base::DictValue().Set("folder", folder->name).Set("open", folder->open);
      if (!folder->icon.empty()) {
        row.Set("icon", folder->icon);
      }
      if (folder->live == BC_LIVE_PULL_REQUESTS) {
        row.Set("live", "pull-requests");
      }
      write_folder(space.folders, folder->folder, row);
      WriteNode(folder->node, row);
      pinned.Insert(pinned.begin() + folder->at, base::Value(std::move(row)));
    }
    base::DictValue dict = base::DictValue()
                               .Set("name", space.name)
                               .Set("pinned", std::move(pinned))
                               .Set("today", to_list(space.today, nullptr, true))
                               .Set("shown", space.shown);
    WriteNode(space.node, dict);
    if (!space.today_folders.empty()) {
      base::ListValue today_folders;
      for (const SavedFolder& folder : space.today_folders) {
        base::DictValue row =
            base::DictValue().Set("folder", folder.name).Set("open", folder.open);
        if (!folder.icon.empty()) {
          row.Set("icon", folder.icon);
        }
        WriteNode(folder.node, row);
        today_folders.Append(std::move(row));
      }
      dict.Set("today_folders", std::move(today_folders));
    }
    if (space.shown_favorite >= 0) {
      dict.Set("shown_favorite", space.shown_favorite);
    }
    if (!space.favorites.empty()) {
      dict.Set("favorites", to_list(space.favorites));
      if (space.shown_own_favorite >= 0) {
        dict.Set("shown_own_favorite", space.shown_own_favorite);
      }
    }
    if (space.color) {
      dict.Set("color", static_cast<int>(*space.color));
    }
    if (!space.icon.empty()) {
      dict.Set("icon", space.icon);
    }
    if (!space.theme.empty()) {
      dict.Set("theme", space.theme);
    }
    if (!space.pinned_open) {
      dict.Set("pinned_open", false);
    }
    if (!space.touched) {
      dict.Set("untouched", true);
    }
    if (!space.profile.empty()) {
      dict.Set("profile", space.profile);
    }
    if (space.agent) {
      dict.Set("agent",
               base::DictValue().Set("id", space.agent->id).Set("name", space.agent->name));
    }
    spaces.Append(std::move(dict));
  }
  base::DictValue root;
  root.Set("favorites", to_list(saved.favorites));
  root.Set("spaces", std::move(spaces));
  base::ListValue windows;
  for (const SavedWindow& window : saved.windows) {
    base::DictValue dict = base::DictValue().Set("space", window.space);
    if (!window.bounds.IsEmpty()) {
      dict.Set("bounds", base::ListValue()
                             .Append(window.bounds.x())
                             .Append(window.bounds.y())
                             .Append(window.bounds.width())
                             .Append(window.bounds.height()));
    }
    if (window.sidebar_width > 0) {
      dict.Set("sidebar_width", window.sidebar_width);
    }
    if (!window.kept.empty()) {
      dict.Set("kept", window.kept);
    }
    if (window.fullscreen) {
      dict.Set("fullscreen", true);
    }
    if (window.maximized) {
      dict.Set("maximized", true);
    }
    windows.Append(std::move(dict));
  }
  root.Set("windows", std::move(windows));
  if (!saved.kept.empty()) {
    root.Set("kept", saved.kept);
  }
  base::ListValue archive;
  for (size_t at = 0; at < saved.archive.size(); ++at) {
    const ArchivedTab& tab = saved.archive[at];
    archive.Append(base::DictValue()
                       .Set("url", tab.url.spec())
                       .Set("title", tab.title)
                       .Set("archived", tab.archived.InMillisecondsFSinceUnixEpochIgnoringNull())
                       .Set("little", tab.little));
    if (tab.space.is_valid()) {
      archive.back().GetDict().Set("space", tab.space.AsLowercaseString());
    }
    closed_rule::Save({.profile = tab.profile, .by_user = tab.reopens}, archive.back().GetDict());
    if (at < saved.archive_history.size() && saved.archive_history[at]) {
      const std::optional<ArchivedHistory>& history = saved.archive_history[at];
      base::ListValue written = to_list({history->tab});
      archive.back().GetDict().Set("saved", std::move(written.front()));
      archive.back().GetDict().Set("index", static_cast<int>(history->index));
    }
  }
  root.Set("archive", std::move(archive));
  base::ListValue closed_windows;
  for (const ClosedWindow& window : saved.closed_windows) {
    closed_windows.Append(closed_rule::SaveWindow(window));
  }
  root.Set("closed_windows", std::move(closed_windows));
  root.Set("last_id", base::NumberToString(saved.last_id));
  root.Set("settings", base::DictValue()
                           .Set("archive_after", saved.settings.archive_after.InSecondsF())
                           .Set("little_archive_after",
                                saved.settings.little_archive_after.InSecondsF())
                           .Set("little_windows", saved.settings.little_windows)
                           .Set("haptics", saved.settings.haptics)
                           .Set("warn_before_quitting", saved.settings.warn_before_quitting)
                           .Set("archive_noted", saved.settings.archive_noted)
                           .Set("restore_windows", saved.settings.restore_windows)
                           .Set("warn_moving_profiles", saved.settings.warn_moving_profiles)
                           .Set("favorites_scope", ScopeName(saved.settings.favorites_scope))
                           .Set("unload_idle_tabs", saved.settings.unload_idle_tabs)
                           .Set("ad_blocking", saved.settings.ad_blocking)
                           .Set("cookie_notices_hidden", saved.settings.cookie_notices_hidden)
                           .Set("send_crash_reports", saved.settings.send_crash_reports)
                           .Set("relay_calls", saved.settings.relay_calls)
                           .Set("link_previews", saved.settings.link_previews)
                           .Set("system_engine", saved.settings.system_engine)
                           .Set("auto_picture_in_picture",
                                saved.settings.auto_picture_in_picture)
                           .Set("option_reveals_sidebar", saved.settings.option_reveals_sidebar)
                           .Set("hover_kinds", saved.settings.hover_kinds)
                           .Set("crash_report_offered", saved.settings.crash_report_offered)
                           .Set("widevine", saved.settings.widevine)
                           .Set("ask_where_to_save", saved.settings.ask_where_to_save)
                           .Set("page_zoom", saved.settings.page_zoom)
                           .Set("notification_prompts", saved.settings.notification_prompts)
                           .Set("appearance", saved.settings.appearance)
                           .Set("space_header", saved.settings.space_header)
                           .Set("restore_pinned_urls", saved.settings.restore_pinned_urls));
  base::DictValue lists;
  for (const auto& [key, on] : saved.settings.ad_block_lists) {
    lists.Set(key, on);
  }
  base::DictValue& settings = *root.FindDict("settings");
  settings.Set("ad_block_lists", std::move(lists));
  if (saved.settings.ad_block_filters) {
    settings.Set("ad_block_filters", *saved.settings.ad_block_filters);
  }
  settings_values::Write(saved.settings.values, settings);
  return base::WriteJson(root);
}

std::optional<SavedTab> ReadTab(const base::Value& value) {
  const base::DictValue* dict = value.GetIfDict();
  const base::ListValue* history = dict ? dict->FindList("history") : nullptr;
  if (!history) {
    return std::nullopt;
  }
  SavedTab tab;
  for (const base::Value& navigation : *history) {
    const std::string* base64 = navigation.GetIfString();
    std::optional<std::vector<uint8_t>> bytes =
        base64 ? base::Base64Decode(*base64) : std::nullopt;
    if (!bytes) {
      return std::nullopt;
    }
    base::Pickle pickle = base::Pickle::WithUnownedBuffer(*bytes);
    base::PickleIterator iterator(pickle);
    if (!tab.history.emplace_back().ReadFromPickle(&iterator)) {
      return std::nullopt;
    }
  }
  tab.current = dict->FindInt("current").value_or(0);
  if (tab.current < 0 || tab.current >= static_cast<int>(tab.history.size())) {
    return std::nullopt;
  }
  if (const std::string* url = dict->FindString("pinned_url")) {
    tab.pinned_url = GURL(*url);
  }
  if (std::optional<double> seen = dict->FindDouble("seen")) {
    tab.last_seen = base::Time::FromMillisecondsSinceUnixEpoch(*seen);
  }
  if (const std::string* name = dict->FindString("name")) {
    tab.name = *name;
  }
  if (const std::string* icon = dict->FindString("icon")) {
    tab.icon = *icon;
  }
  tab.split = dict->FindBool("split").value_or(false);
  tab.stacked = tab.split && dict->FindBool("stacked").value_or(false);
  if (const std::string* layout = dict->FindString("split_layout");
      layout && tab.split && layout->size() <= 2 * Space::kMaxPanes - 1) {
    tab.split_layout = *layout;
  }
  if (const std::string* name = dict->FindString("split_name"); name && tab.split) {
    tab.split_name = *name;
  }
  if (const std::string* icon = dict->FindString("split_icon"); icon && tab.split) {
    tab.split_icon = *icon;
  }
  tab.share = dict->FindDouble("share").value_or(0);
  tab.expanded = dict->FindBool("expanded").value_or(false);
  tab.focused = dict->FindBool("focused").value_or(false);
  tab.muted = dict->FindBool("muted").value_or(false);
  if (const std::string* profile = dict->FindString("profile")) {
    tab.profile = *profile;
  }
  tab.site = std::max(dict->FindInt("site").value_or(0), 0);
  if (const std::string* storage = dict->FindString("session_storage")) {
    tab.session_storage = *storage;
  }
  return tab;
}

std::optional<Saved> Read(const base::FilePath& path) {
  std::string json;
  if (!base::ReadFileToString(path, &json)) {
    return std::nullopt;
  }
  std::optional<base::DictValue> root = base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
  const base::ListValue* spaces = root ? root->FindList("spaces") : nullptr;
  if (!spaces) {
    return std::nullopt;
  }
  Saved saved;
  std::vector<int> favorites;
  if (const base::ListValue* list = root->FindList("favorites")) {
    for (const base::Value& value : *list) {
      std::optional<SavedTab> tab = ReadTab(value);
      favorites.push_back(tab ? static_cast<int>(saved.favorites.size()) : -1);
      if (tab) {
        saved.favorites.push_back(std::move(*tab));
      }
    }
  }
  for (const base::Value& value : *spaces) {
    const base::DictValue* space = value.GetIfDict();
    const std::string* name = space ? space->FindString("name") : nullptr;
    const base::ListValue* today = space ? space->FindList("today") : nullptr;
    if (!name || !today) {
      continue;
    }
    SavedSpace& to = saved.spaces.emplace_back();
    to.name = *name;
    to.node = ReadNode(*space);
    if (std::optional<int> color = space->FindInt("color")) {
      to.color = static_cast<uint32_t>(*color) & 0xffffff;
    }
    if (const std::string* icon = space->FindString("icon")) {
      to.icon = *icon;
    }
    if (const std::string* theme = space->FindString("theme")) {
      to.theme = *theme;
    }
    to.pinned_open = space->FindBool("pinned_open").value_or(true);
    to.touched = !space->FindBool("untouched").value_or(false);
    if (const std::string* profile = space->FindString("profile")) {
      to.profile = *profile;
    }
    const base::DictValue* agent = space->FindDict("agent");
    const std::string* agent_id = agent ? agent->FindString("id") : nullptr;
    const std::string* agent_name = agent ? agent->FindString("name") : nullptr;
    if (agent_id && !agent_id->empty() && agent_name) {
      to.agent = Space::Agent{.id = *agent_id, .name = *agent_name};
    }
    if (const base::ListValue* list = space->FindList("today_folders")) {
      for (const base::Value& row : *list) {
        const base::DictValue* dict = row.GetIfDict();
        const std::string* folder = dict ? dict->FindString("folder") : nullptr;
        SavedFolder& read = to.today_folders.emplace_back();
        if (folder) {
          read.name = *folder;
          read.icon = dict->FindString("icon") ? *dict->FindString("icon") : std::string();
          read.open = dict->FindBool("open").value_or(true);
          read.node = ReadNode(*dict);
        }
      }
    }
    const int shown = space->FindInt("shown").value_or(-1);
    const int shown_favorite = space->FindInt("shown_favorite").value_or(-1);
    if (shown_favorite >= 0 && shown_favorite < static_cast<int>(favorites.size())) {
      to.shown_favorite = favorites[shown_favorite];
    }
    std::vector<int> own;
    if (const base::ListValue* list = space->FindList("favorites")) {
      for (const base::Value& row : *list) {
        std::optional<SavedTab> tab = ReadTab(row);
        own.push_back(tab ? static_cast<int>(to.favorites.size()) : -1);
        if (tab) {
          to.favorites.push_back(std::move(*tab));
        }
      }
    }
    const int shown_own = space->FindInt("shown_own_favorite").value_or(-1);
    if (shown_own >= 0 && shown_own < static_cast<int>(own.size())) {
      to.shown_own_favorite = own[shown_own];
    }
    const base::ListValue no_pinned;
    const base::ListValue* pinned = space->FindList("pinned");
    int index = 0;
    int kept = 0;
    std::map<std::string, int> folder_ids;
    std::vector<int> holders;
    const auto folder_of = [&](const base::DictValue& dict) {
      if (const std::string* parent = dict.FindString("parent")) {
        auto it = folder_ids.find(*parent);
        return it == folder_ids.end() ? -1 : it->second;
      }
      const size_t depth = std::max(dict.FindInt("depth").value_or(0), 0);
      holders.resize(std::min(depth, holders.size()));
      return holders.empty() ? -1 : holders.back();
    };
    for (auto [list, tabs] : {std::pair(pinned ? pinned : &no_pinned, &to.pinned),
                              std::pair(today, &to.today)}) {
      for (const base::Value& row : *list) {
        const base::DictValue* dict = row.GetIfDict();
        const std::string* folder = dict ? dict->FindString("folder") : nullptr;
        if (folder && tabs == &to.pinned) {
          SavedFolder& read = to.folders.emplace_back(SavedFolder{
              .name = *folder,
              .icon = dict->FindString("icon") ? *dict->FindString("icon") : std::string(),
              .open = dict->FindBool("open").value_or(true),
              .live = dict->FindString("live") && *dict->FindString("live") == "pull-requests"
                          ? BC_LIVE_PULL_REQUESTS
                          : 0,
              .folder = folder_of(*dict),
              .at = to.pinned.size(),
              .node = ReadNode(*dict),
          });
          const int at = static_cast<int>(to.folders.size()) - 1;
          holders.push_back(at);
          if (read.node.id.is_valid()) {
            folder_ids[read.node.id.AsLowercaseString()] = at;
          }
          continue;
        }
        std::optional<SavedTab> tab = ReadTab(row);
        if (index++ == shown && tab) {
          to.shown = kept;
        }
        if (tab && tabs == &to.pinned) {
          tab->folder = folder_of(*dict);
        }
        if (tab && tabs == &to.today) {
          const int folder = dict->FindInt("today_folder").value_or(-1);
          tab->folder = folder >= 0 && folder < static_cast<int>(to.today_folders.size()) &&
                                !to.today_folders[folder].name.empty()
                            ? folder
                            : -1;
        }
        if (tab) {
          tab->node = ReadNode(*dict);
        }
        if (tab) {
          tabs->push_back(std::move(*tab));
          ++kept;
        }
      }
    }
  }
  if (saved.spaces.empty()) {
    return std::nullopt;
  }
  const int last_space = static_cast<int>(saved.spaces.size()) - 1;
  if (const base::ListValue* windows = root->FindList("windows")) {
    for (const base::Value& value : *windows) {
      const base::DictValue* window = value.GetIfDict();
      if (!window) {
        continue;
      }
      SavedWindow& to = saved.windows.emplace_back();
      to.space = std::clamp(window->FindInt("space").value_or(0), 0, last_space);
      const base::ListValue* bounds = window->FindList("bounds");
      if (bounds && bounds->size() == 4 &&
          std::ranges::all_of(*bounds, [](const base::Value& each) { return each.is_int(); })) {
        to.bounds = gfx::Rect((*bounds)[0].GetInt(), (*bounds)[1].GetInt(), (*bounds)[2].GetInt(),
                              (*bounds)[3].GetInt());
      }
      to.sidebar_width = window->FindDouble("sidebar_width").value_or(0);
      if (const std::string* kept = window->FindString("kept")) {
        to.kept = kept_rule::Clamp(kept->c_str());
      }
      to.fullscreen = window->FindBool("fullscreen").value_or(false);
      to.maximized = window->FindBool("maximized").value_or(false);
    }
  } else {
    saved.windows.push_back(
        {.space = std::clamp(root->FindInt("shown").value_or(0), 0, last_space),
         .sidebar_width = root->FindDouble("sidebar_width").value_or(0),
         .fullscreen = root->FindBool("fullscreen").value_or(false)});
  }
  if (const std::string* kept = root->FindString("kept")) {
    saved.kept = kept_rule::Clamp(kept->c_str());
  }
  if (const base::ListValue* archive = root->FindList("archive")) {
    for (const base::Value& value : *archive) {
      const base::DictValue* tab = value.GetIfDict();
      const std::string* url = tab ? tab->FindString("url") : nullptr;
      const std::string* title = tab ? tab->FindString("title") : nullptr;
      std::optional<double> archived = tab ? tab->FindDouble("archived") : std::nullopt;
      if (url && title && archived && GURL(*url).is_valid()) {
        const std::string* space = tab->FindString("space");
        closed_rule::Closed closed;
        closed_rule::Load(*tab, closed);
        saved.archive.push_back(
            {.url = GURL(*url),
             .title = *title,
             .archived = base::Time::FromMillisecondsSinceUnixEpoch(*archived),
             .little = tab->FindBool("little").value_or(false),
             .space = space ? base::Uuid::ParseLowercase(*space) : base::Uuid(),
             .reopens = closed.by_user,
             .profile = std::move(closed.profile)});
        const base::Value* written = tab->Find("saved");
        std::optional<SavedTab> kept = written ? ReadTab(*written) : std::nullopt;
        const int index = std::max(0, tab->FindInt("index").value_or(0));
        saved.archive_history.push_back(
            kept ? std::optional<ArchivedHistory>(ArchivedHistory{
                       .index = static_cast<size_t>(index), .tab = std::move(*kept)})
                 : std::nullopt);
      }
    }
  }
  if (const base::ListValue* closed_windows = root->FindList("closed_windows")) {
    for (const base::Value& value : *closed_windows) {
      const base::DictValue* dict = value.GetIfDict();
      std::optional<ClosedWindow> window = dict ? closed_rule::LoadWindow(*dict) : std::nullopt;
      if (window) {
        saved.closed_windows.push_back(std::move(*window));
      }
    }
  }
  if (const std::string* last_id = root->FindString("last_id")) {
    base::StringToUint64(*last_id, &saved.last_id);
  }
  if (const base::DictValue* settings = root->FindDict("settings")) {
    const double archive_after = settings->FindDouble("archive_after").value_or(0);
    if (archive_after > 0) {
      saved.settings.archive_after = base::Seconds(archive_after);
    }
    const double little_archive_after = settings->FindDouble("little_archive_after").value_or(0);
    if (little_archive_after > 0) {
      saved.settings.little_archive_after = base::Seconds(little_archive_after);
    }
    saved.settings.little_windows = settings->FindBool("little_windows").value_or(true);
    saved.settings.haptics = settings->FindBool("haptics").value_or(true);
    saved.settings.warn_before_quitting =
        settings->FindBool("warn_before_quitting").value_or(true);
    saved.settings.archive_noted = settings->FindBool("archive_noted").value_or(false);
    saved.settings.warn_moving_profiles =
        settings->FindBool("warn_moving_profiles").value_or(true);
    saved.settings.restore_windows = settings->FindBool("restore_windows").value_or(true);
    if (const std::string* scope = settings->FindString("favorites_scope")) {
      saved.settings.favorites_scope = ScopeFromName(*scope);
    }
    saved.settings.unload_idle_tabs = settings->FindBool("unload_idle_tabs").value_or(true);
    saved.settings.ad_blocking = settings->FindBool("ad_blocking").value_or(true);
    saved.settings.cookie_notices_hidden =
        settings->FindBool("cookie_notices_hidden").value_or(true);
    if (const base::DictValue* lists = settings->FindDict("ad_block_lists")) {
      for (const auto [key, on] : *lists) {
        if (on.is_bool()) {
          saved.settings.ad_block_lists[key] = on.GetBool();
        }
      }
    }
    if (const std::string* filters = settings->FindString("ad_block_filters")) {
      saved.settings.ad_block_filters = *filters;
    }
    saved.settings.send_crash_reports =
        settings->FindBool("send_crash_reports").value_or(false);
    saved.settings.relay_calls = settings->FindBool("relay_calls").value_or(false);
    saved.settings.link_previews = settings->FindBool("link_previews").value_or(true);
    saved.settings.system_engine = settings->FindBool("system_engine").value_or(true);
    saved.settings.auto_picture_in_picture =
        settings->FindBool("auto_picture_in_picture").value_or(true);
    saved.settings.option_reveals_sidebar =
        settings->FindBool("option_reveals_sidebar").value_or(true);
    saved.settings.hover_kinds = settings->FindInt("hover_kinds").value_or(15);
    saved.settings.crash_report_offered =
        settings->FindDouble("crash_report_offered").value_or(0);
    saved.settings.widevine = settings->FindBool("widevine").value_or(false);
    saved.settings.ask_where_to_save = settings->FindBool("ask_where_to_save").value_or(false);
    const double page_zoom = settings->FindDouble("page_zoom").value_or(1);
    saved.settings.page_zoom = page_zoom > 0 ? page_zoom : 1;
    saved.settings.notification_prompts =
        settings->FindBool("notification_prompts").value_or(true);
    const int appearance = settings->FindInt("appearance").value_or(0);
    saved.settings.appearance = appearance >= 0 && appearance <= 2 ? appearance : 0;
    saved.settings.space_header = settings->FindBool("space_header").value_or(false);
    saved.settings.restore_pinned_urls =
        settings->FindBool("restore_pinned_urls").value_or(false);
    saved.settings.values = settings_values::Read(*settings);
  }
  return saved;
}

base::FilePath BackupsDir(Profile* profile) {
  return profile->GetPath().Append(FILE_PATH_LITERAL("Sidebar Backups"));
}

base::FilePath BackupPath(const base::FilePath& dir, base::Time time) {
  return dir.AppendASCII(base::NumberToString(time.InMillisecondsSinceUnixEpoch()) + ".json");
}

std::vector<base::Time> ListBackups(const base::FilePath& dir) {
  std::vector<base::Time> times;
  base::FileEnumerator files(dir, false, base::FileEnumerator::FILES,
                             FILE_PATH_LITERAL("*.json"));
  for (base::FilePath file = files.Next(); !file.empty(); file = files.Next()) {
    int64_t milliseconds = 0;
    if (base::StringToInt64(file.BaseName().RemoveExtension().MaybeAsASCII(), &milliseconds)) {
      times.push_back(base::Time::FromMillisecondsSinceUnixEpoch(milliseconds));
    }
  }
  std::ranges::sort(times, std::greater());
  return times;
}

std::vector<base::Time> BackUp(const base::FilePath& dir,
                               std::optional<Saved> saved,
                               base::Time now,
                               bool force) {
  std::vector<base::Time> times = ListBackups(dir);
  now = base::Time::FromMillisecondsSinceUnixEpoch(now.InMillisecondsSinceUnixEpoch());
  if (saved && (force || times.empty() || (now - times.front()).magnitude() >= kBackupGap)) {
    std::optional<std::string> json = ToJson(*saved);
    if (json && base::CreateDirectory(dir) &&
        base::ImportantFileWriter::WriteFileAtomically(BackupPath(dir, now), *json)) {
      times.insert(times.begin(), now);
    }
  }
  std::vector<base::Time> kept = BackupsKept(times, now);
  for (base::Time time : times) {
    if (!std::ranges::contains(kept, time)) {
      base::DeleteFile(BackupPath(dir, time));
    }
  }
  return kept;
}

std::pair<std::optional<Saved>, std::vector<base::Time>> ReadBackup(const base::FilePath& dir,
                                                                    base::Time chosen,
                                                                    Saved current,
                                                                    base::Time now) {
  std::optional<Saved> saved = Read(BackupPath(dir, chosen));
  return {std::move(saved), BackUp(dir, std::move(current), now, true)};
}

std::string SidebarProfile(const std::string& dir) {
  Profile* start = dir.empty() ? StartProfile() : nullptr;
  return start ? DirOf(start) : dir;
}

Saved ProfileSidebar(const Saved& saved, const std::string& dir) {
  Saved sidebar;
  std::vector<int> favorites;
  for (const SavedTab& favorite : saved.favorites) {
    const bool kept = SidebarProfile(favorite.profile) == dir;
    favorites.push_back(kept ? static_cast<int>(sidebar.favorites.size()) : -1);
    if (kept) {
      sidebar.favorites.push_back(favorite);
    }
  }
  for (const SavedSpace& space : saved.spaces) {
    if (!space.agent && SidebarProfile(space.profile) == dir) {
      SavedSpace& to = sidebar.spaces.emplace_back(space);
      if (to.shown_favorite >= 0) {
        to.shown_favorite = favorites[to.shown_favorite];
      }
    }
  }
  return sidebar;
}

void ReportBackups(const std::string& dir, const std::vector<base::Time>& times) {
  fprintf(stderr, "browser: sidebar backups of %s: %zu\n", dir.c_str(), times.size());
  if (!Host().sidebar_backups_changed) {
    return;
  }
  std::vector<std::string> labels;
  for (base::Time time : times) {
    labels.push_back(base::UTF16ToUTF8(base::TimeFormatFriendlyDate(time) + u", " +
                                       base::TimeFormatTimeOfDay(time)));
  }
  std::vector<bc_sidebar_backup> backups;
  for (size_t i = 0; i < times.size(); ++i) {
    backups.push_back({.time = times[i].InMillisecondsFSinceUnixEpoch(),
                       .label = labels[i].c_str()});
  }
  Host().sidebar_backups_changed(Host().context, ProfileId(dir), backups.data(), backups.size());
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

class Saver : public base::ImportantFileWriter::BackgroundDataSerializer {
 public:
  explicit Saver(const base::FilePath& path)
      : task_runner_(base::ThreadPool::CreateSequencedTaskRunner(
            {base::MayBlock(), base::TaskPriority::USER_VISIBLE,
             base::TaskShutdownBehavior::BLOCK_SHUTDOWN})),
        writer_(path, task_runner_),
        closing_all_(chrome::AddClosingAllBrowsersCallback(
            base::BindRepeating(&Saver::OnClosingAll, base::Unretained(this)))) {}

  void Load(base::OnceClosure loaded) {
    task_runner_->PostTaskAndReplyWithResult(
        FROM_HERE, base::BindOnce(&Read, writer_.path()),
        base::BindOnce(&Saver::OnRead, base::Unretained(this), std::move(loaded)));
  }

  void Changed() {
    if (keep_.saves()) {
      writer_.ScheduleWriteWithBackgroundDataSerializer(this);
    }
  }

  void Keep() {
    if (keep_.saves()) {
      writer_.ScheduleWriteWithBackgroundDataSerializer(this);
      writer_.DoScheduledWrite();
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
    if (writer_.HasPendingWrite()) {
      writer_.DoScheduledWrite();
    }
  }

  std::optional<Saved> TakeLoaded() { return std::exchange(loaded_, std::nullopt); }
  const std::optional<Saved>& loaded() const { return loaded_; }

  base::ImportantFileWriter::BackgroundDataProducerCallback
  GetSerializedDataProducerForBackgroundSequence() override {
    Saved saved = Collect();
    BackUpSidebars(saved);
    return base::BindOnce(&ToJson, std::move(saved));
  }

  void ListSidebars() {
    for (const Space* space : Space::All()) {
      const std::string dir = SidebarProfile(space->profile());
      if (!space->agent() && !sidebars_.contains(dir)) {
        PostBackUp(dir, std::nullopt);
      }
    }
  }

  bool RestoreSidebar(Window& window, base::Time time) {
    const Space* shown = Space::FromId(window.space());
    if (!shown || shown->agent() || window.off_the_record()) {
      return false;
    }
    const std::string dir = SidebarProfile(shown->profile());
    Profile* profile = ProfileFor(dir);
    if (!profile || DirOf(profile) != dir) {
      return false;
    }
    sidebars_[dir].busy = true;
    task_runner_->PostTaskAndReplyWithResult(
        FROM_HERE,
        base::BindOnce(&ReadBackup, BackupsDir(profile), time, ProfileSidebar(Collect(), dir),
                       base::Time::Now()),
        base::BindOnce(&Saver::OnReadBackup, base::Unretained(this), window.id(), dir));
    return true;
  }

 private:
  struct Sidebar {
    std::vector<base::Time> backups;
    bool busy = false;
  };

  void BackUpSidebars(const Saved& saved) {
    const base::Time now = base::Time::Now();
    std::set<std::string> dirs;
    for (const SavedSpace& space : saved.spaces) {
      if (!space.agent) {
        dirs.insert(SidebarProfile(space.profile));
      }
    }
    for (const std::string& dir : dirs) {
      auto it = sidebars_.find(dir);
      if (it != sidebars_.end() &&
          (it->second.busy || (!it->second.backups.empty() &&
                               (now - it->second.backups.front()).magnitude() < kBackupGap))) {
        continue;
      }
      PostBackUp(dir, ProfileSidebar(saved, dir));
    }
  }

  void PostBackUp(const std::string& dir, std::optional<Saved> saved) {
    Profile* profile = ProfileFor(dir);
    if (!profile || DirOf(profile) != dir) {
      return;
    }
    sidebars_[dir].busy = true;
    task_runner_->PostTaskAndReplyWithResult(
        FROM_HERE,
        base::BindOnce(&BackUp, BackupsDir(profile), std::move(saved), base::Time::Now(),
                       false),
        base::BindOnce(&Saver::OnBackedUp, base::Unretained(this), dir));
  }

  void OnBackedUp(const std::string& dir, std::vector<base::Time> backups) {
    sidebars_[dir] = {.backups = backups};
    ReportBackups(dir, backups);
  }

  void OnReadBackup(bc_id window,
                    const std::string& dir,
                    std::pair<std::optional<Saved>, std::vector<base::Time>> read) {
    OnBackedUp(dir, std::move(read.second));
    Window* showing = Window::FromId(window);
    if (!showing || !read.first) {
      fprintf(stderr, "browser: sidebar of %s not restored\n", dir.c_str());
      return;
    }
    PutBackSidebar(*showing, dir, *read.first);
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
    if (std::optional<std::string> json = ToJson(Collect())) {
      base::ImportantFileWriter::WriteFileAtomically(writer_.path(), *json);
    }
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
      UserSettings() = saved->settings;
      Kept() = std::move(saved->kept);
      UseFrames(std::exchange(saved->windows, {}));
    }
    ApplyAdBlocking();
    ApplyAutoPictureInPicture();
    ApplyWebRtc();
    ApplyAppearance();
    ArchiveDefaultRead();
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

  scoped_refptr<base::SequencedTaskRunner> task_runner_;
  base::ImportantFileWriter writer_;
  base::CallbackListSubscription closing_all_;
  std::optional<Saved> loaded_;
  SessionKeepRule keep_;
  std::map<std::string, Sidebar> sidebars_;
  std::optional<Saved> snapshot_;
};

Saver* g_saver = nullptr;


}

void LoadSession(base::OnceClosure loaded) {
  base::FilePath dir;
  base::PathService::Get(chrome::DIR_USER_DATA, &dir);
  g_saver = new Saver(dir.Append(FILE_PATH_LITERAL("Spaces.json")));
  g_saver->Load(std::move(loaded));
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
                    size_t at,
                    bool launching) {
  Space* space = Space::Create(saved_space.name, id, saved_space.agent, at);
  space->SetColor(saved_space.color);
  space->SetIcon(saved_space.icon);
  space->SetTheme(saved_space.theme);
  space->SetPinnedOpen(saved_space.pinned_open);
  space->SetTouched(saved_space.touched);
  space->SetProfile(profile);
  const bool home_pinned = launching && !saved_space.agent && UserSettings().restore_pinned_urls;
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
    const GURL pinned_url = saved_tab.pinned_url.is_valid()
                                ? saved_tab.pinned_url
                                : saved_tab.history[saved_tab.current].virtual_url();
    std::optional<SavedTab> home;
    if (home_pinned) {
      SavedTab copy = saved_tab;
      if (HomeAtLaunch(true, copy.history, copy.current, pinned_url)) {
        home = std::move(copy);
      }
    }
    if (bc_id tab = pinned_ids[j] = restore(home ? *home : saved_tab, j)) {
      nodes[tab] = saved_tab.node;
      space->AddPinned(tab, in(saved_tab.folder), space->pinned_rows().size(), pinned_url);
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
        if (!tab.split_layout.empty()) {
          space->SetSplitLayout((*ids)[j], tab.split_layout);
        }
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

void PutBackSession(Window& window, Saved* saved, bool launching = false);

bool RestoreSavedSession(Window& window) {
  std::optional<Saved> saved = g_saver ? g_saver->TakeLoaded() : std::nullopt;
  if (!saved || !StartProfile() || !Space::All().empty()) {
    return false;
  }
  PutBackSession(window, &*saved, true);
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

void PutBackSession(Window& window, Saved* saved, bool launching) {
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
    Space* space = RestoreSpace(window, HomeFor(saved_space.profile), saved_space, 0, SIZE_MAX,
                                launching);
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
  g_saver->ListSidebars();
}

}

bool RestoreSidebar(Window& window, base::Time time) {
  return g_saver && g_saver->RestoreSidebar(window, time);
}

}
