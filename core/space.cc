#include "browser_core/space.h"

#include <algorithm>
#include <cstdint>
#include <iterator>
#include <map>
#include <memory>
#include <set>
#include <type_traits>
#include <utility>

#include "base/functional/bind.h"
#include "base/location.h"
#include "base/memory/ptr_util.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/agent_page_area.h"
#include "browser_core/agent_space_rule.h"
#include "browser_core/auto_archive.h"
#include "browser_core/boost_colors.h"
#include "browser_core/favorites.h"
#include "browser_core/host.h"
#include "browser_core/page_in_field_rule.h"
#include "browser_core/page_log_rule.h"
#include "browser_core/session.h"

namespace browser_core {

namespace {

std::map<bc_id, std::unique_ptr<Space>>& Spaces() {
  static base::NoDestructor<std::map<bc_id, std::unique_ptr<Space>>> spaces;
  return *spaces;
}

std::vector<bc_id>& SpaceOrder() {
  static base::NoDestructor<std::vector<bc_id>> order;
  return *order;
}

std::set<bc_id>& ChangesToReport() {
  static base::NoDestructor<std::set<bc_id>> spaces;
  return *spaces;
}

void Order(const std::vector<Space::Node*>& nodes) {
  constexpr size_t kNone = SIZE_MAX;
  std::vector<size_t> ends;
  std::vector<size_t> before(nodes.size(), kNone);
  for (size_t i = 0; i < nodes.size(); ++i) {
    const syncer::UniquePosition& position = nodes[i]->position;
    if (!position.IsValid()) {
      continue;
    }
    auto end = std::ranges::partition_point(
        ends, [&](size_t last) { return nodes[last]->position.LessThan(position); });
    if (end != ends.begin()) {
      before[i] = *(end - 1);
    }
    if (end == ends.end()) {
      ends.push_back(i);
    } else {
      *end = i;
    }
  }
  std::vector<bool> kept(nodes.size());
  for (size_t i = ends.empty() ? kNone : ends.back(); i != kNone; i = before[i]) {
    kept[i] = true;
  }
  for (size_t i = 0; i < nodes.size(); ++i) {
    Space::Node& node = *nodes[i];
    if (!node.id.is_valid()) {
      node.id = base::Uuid::GenerateRandomV4();
    }
    if (kept[i]) {
      continue;
    }
    size_t next = i + 1;
    while (next < nodes.size() && !kept[next]) {
      ++next;
    }
    const syncer::UniquePosition::Suffix suffix = syncer::UniquePosition::RandomSuffix();
    const syncer::UniquePosition* above = i ? &nodes[i - 1]->position : nullptr;
    const syncer::UniquePosition* below = next < nodes.size() ? &nodes[next]->position : nullptr;
    node.position = above && below ? syncer::UniquePosition::Between(*above, *below, suffix)
                    : above        ? syncer::UniquePosition::After(*above, suffix)
                    : below        ? syncer::UniquePosition::Before(*below, suffix)
                                   : syncer::UniquePosition::InitialPosition(suffix);
  }
}

void ReportSpacesChanged() {
  SessionChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce([] {
        if (Host().spaces_changed) {
          Host().spaces_changed(Host().context);
        }
      }));
}

}

Space* Space::Create(std::string name, bc_id id, std::optional<Agent> agent, size_t at) {
  if (!id || Spaces().contains(id)) {
    id = NewId();
  }
  Space* space = new Space(id, std::move(name), std::move(agent));
  Spaces()[id] = base::WrapUnique(space);
  std::vector<bc_id>& order = SpaceOrder();
  order.insert(order.begin() + std::min(at, order.size()), id);
  PlaceSpaces();
  ReportSpacesChanged();
  return space;
}

Space* Space::CreateOwn(std::string profile, Own own) {
  const bc_id id = NewId();
  Space* space = new Space(id, std::string(), std::nullopt);
  space->profile_ = std::move(profile);
  space->own_ = own;
  Spaces()[id] = base::WrapUnique(space);
  return space;
}

void Space::Delete(bc_id id) {
  auto it = Spaces().find(id);
  if (it == Spaces().end()) {
    return;
  }
  const bool listed = !it->second->own();
  Spaces().erase(it);
  BoostSpaceGone(id);
  if (listed) {
    std::erase(SpaceOrder(), id);
    ReportSpacesChanged();
  }
}

void Space::MoveAfter(bc_id id, bc_id after) {
  std::vector<bc_id>& order = SpaceOrder();
  auto it = std::ranges::find(order, id);
  if (it == order.end() || after == id) {
    return;
  }
  size_t to = 0;
  if (after) {
    auto at = std::ranges::find(order, after);
    if (at == order.end()) {
      return;
    }
    to = static_cast<size_t>(at - order.begin()) + 1;
  }
  const size_t from = static_cast<size_t>(it - order.begin());
  if (to == from) {
    return;
  }
  order.erase(it);
  order.insert(order.begin() + (to > from ? to - 1 : to), id);
  FromId(id)->node_.position = syncer::UniquePosition();
  PlaceSpaces();
  ReportSpacesChanged();
}

Space* Space::FromId(bc_id id) {
  auto it = Spaces().find(id);
  return it == Spaces().end() ? nullptr : it->second.get();
}

Space* Space::WithNode(const base::Uuid& node) {
  if (!node.is_valid()) {
    return nullptr;
  }
  for (Space* space : All()) {
    if (!space->agent() && space->node().id == node) {
      return space;
    }
  }
  return nullptr;
}

std::vector<Space*> Space::All() {
  std::vector<Space*> all;
  for (bc_id id : SpaceOrder()) {
    all.push_back(FromId(id));
  }
  return all;
}

Space* Space::Holding(bc_id tab) {
  for (auto& [id, space] : Spaces()) {
    if (space->Has(tab)) {
      return space.get();
    }
  }
  for (auto& [id, space] : Spaces()) {
    if (space->expected_.contains(tab)) {
      return space.get();
    }
  }
  return nullptr;
}

Space* Space::HoldingFolder(bc_id folder) {
  for (auto& [id, space] : Spaces()) {
    if (space->IsFolder(folder)) {
      return space.get();
    }
  }
  return nullptr;
}

bool Space::AgentMayAct(const std::string& agent, bc_id tab) {
  const Space* space = Holding(tab);
  return space && space->agent() && agent_space_rule::AgentHas(agent, space->agent()->id);
}

Space::Space(bc_id id, std::string name, std::optional<Agent> agent)
    : id_(id), agent_(std::move(agent)), name_(std::move(name)) {}

bool Space::Has(bc_id tab) const {
  return IsPinned(tab) || std::ranges::contains(today_, tab);
}

std::vector<bc_id> Space::pinned() const {
  std::vector<bc_id> tabs;
  std::ranges::copy_if(pinned_, std::back_inserter(tabs),
                       [this](bc_id id) { return !IsFolder(id); });
  return tabs;
}

bool Space::IsPinned(bc_id tab) const {
  return !IsFolder(tab) && std::ranges::contains(pinned_, tab);
}

const Space::Node* Space::NodeOf(bc_id id) const {
  auto it = nodes_.find(id);
  return it == nodes_.end() ? nullptr : &it->second;
}

bc_id Space::TabWithNode(const base::Uuid& node) const {
  for (const auto& [id, each] : nodes_) {
    if (each.id == node && !IsFolder(id)) {
      return id;
    }
  }
  return 0;
}

void Space::RestoreNodes(const Node& space, const std::map<bc_id, Node>& rows) {
  if (space.id.is_valid()) {
    const bool moved = !node_.position.Equals(space.position);
    node_ = space;
    if (moved) {
      std::ranges::stable_sort(SpaceOrder(), [](bc_id a, bc_id b) {
        const syncer::UniquePosition &at = FromId(a)->node_.position,
                                     &bt = FromId(b)->node_.position;
        return at.IsValid() && (!bt.IsValid() || at.LessThan(bt));
      });
    }
    PlaceSpaces();
    if (moved) {
      ReportSpacesChanged();
    }
  }
  for (const auto& [id, node] : rows) {
    if (node.id.is_valid() && nodes_.contains(id)) {
      nodes_[id] = node;
    }
  }
  ReportChanged();
}

bool Space::IsTodayFolder(bc_id id) const {
  auto it = folders_.find(id);
  return it != folders_.end() && it->second.today;
}

std::vector<bc_id> Space::TodayFolders() const {
  std::vector<bc_id> folders;
  for (bc_id tab : today_) {
    const bc_id folder = FolderOf(tab);
    if (folder && !std::ranges::contains(folders, folder)) {
      folders.push_back(folder);
    }
  }
  return folders;
}

std::vector<bc_id> Space::TodayFolderTabs(bc_id folder) const {
  std::vector<bc_id> tabs;
  if (IsTodayFolder(folder)) {
    std::ranges::copy_if(today_, std::back_inserter(tabs),
                         [&](bc_id tab) { return FolderOf(tab) == folder; });
  }
  return tabs;
}

bc_id Space::FolderOf(bc_id id) const {
  auto it = folder_of_.find(id);
  return it == folder_of_.end() ? 0 : it->second;
}

std::string Space::FolderName(bc_id folder) const {
  auto it = folders_.find(folder);
  return it == folders_.end() ? std::string() : it->second.name;
}

std::string Space::FolderIcon(bc_id folder) const {
  auto it = folders_.find(folder);
  return it == folders_.end() ? std::string() : it->second.icon;
}

bool Space::IsOpen(bc_id folder) const {
  auto it = folders_.find(folder);
  return it != folders_.end() && it->second.open;
}

int Space::FolderLive(bc_id folder) const {
  auto it = folders_.find(folder);
  return it == folders_.end() ? 0 : it->second.live;
}

bool Space::TakesLiveFolder(int source) const {
  return !agent() && !own() && source == BC_LIVE_PULL_REQUESTS && !LiveFolderOf(source);
}

bc_id Space::LiveFolderOf(int source) const {
  if (!source) {
    return 0;
  }
  for (const auto& [id, folder] : folders_) {
    if (folder.live == source) {
      return id;
    }
  }
  return 0;
}

GURL Space::PinnedUrl(bc_id tab) const {
  auto it = pinned_urls_.find(tab);
  return it == pinned_urls_.end() ? GURL() : it->second;
}

std::vector<bc_id> Space::Panes(bc_id tab) const {
  if (auto split = SplitOf(tab); split != splits_.end()) {
    return split->tabs;
  }
  return Has(tab) ? std::vector<bc_id>{tab} : std::vector<bc_id>();
}

void Space::SetName(std::string name) {
  touched_ |= name != name_;
  name_ = std::move(name);
  ReportSpacesChanged();
}

void Space::SetColor(std::optional<uint32_t> color) {
  color_ = color;
  ReportSpacesChanged();
}

void Space::SetIcon(std::string icon) {
  touched_ |= icon != icon_;
  icon_ = std::move(icon);
  ReportSpacesChanged();
}

void Space::SetTheme(std::string theme) {
  theme_ = std::move(theme);
  ReportSpacesChanged();
}

void Space::SetProfile(std::string profile) {
  profile_ = std::move(profile);
  ReportSpacesChanged();
}

void Space::SetPrivateSession() {
  if (agent_ && pinned_.empty() && today_.empty()) {
    private_session_ = true;
  }
}

void Space::AddOpenedOver(bc_id tab, bc_id shown) {
  Add(tab, 0, false);
  if (shown) {
    ForgetOpeners();
    openers_[tab] = shown;
  }
}

void Space::Add(bc_id tab, bc_id opener, bool foreground) {
  expected_.erase(tab);
  const bool pinned_opener = opener && IsPinned(opener);
  auto at = pinned_opener ? today_.begin() : std::ranges::find(today_, opener);
  if (!opener || (!pinned_opener && at == today_.end())) {
    today_.insert(today_.begin(), tab);
    ReportChanged();
    return;
  }
  if (foreground) {
    ForgetOpeners();
  }
  openers_[tab] = opener;
  if (!pinned_opener) {
    ++at;
  }
  if (!foreground) {
    std::set<bc_id> family = {opener};
    for (; at != today_.end() && family.contains(OpenerOf(*at)); ++at) {
      family.insert(*at);
    }
  }
  today_.insert(today_.begin() + OutsideSplits(today_, at - today_.begin()), tab);
  if (!pinned_opener && IsTodayFolder(FolderOf(opener))) {
    folder_of_[tab] = FolderOf(opener);
  }
  ReportChanged();
}

void Space::AddAt(bc_id tab, size_t index) {
  expected_.erase(tab);
  today_.insert(today_.begin() + OutsideSplits(today_, index), tab);
  ReportChanged();
}

void Space::AddPinned(bc_id tab, bc_id folder, size_t index, GURL url) {
  expected_.erase(tab);
  if (!IsFolder(folder) || IsTodayFolder(folder)) {
    folder = 0;
  }
  pinned_.insert(pinned_.begin() + PinnedAt(folder, index), tab);
  if (folder) {
    folder_of_[tab] = folder;
  }
  pinned_urls_[tab] = std::move(url);
  ReportChanged();
}

void Space::SetPinnedUrl(bc_id tab, GURL url) {
  if (!IsPinned(tab) || !url.is_valid() || pinned_urls_[tab] == url) {
    return;
  }
  pinned_urls_[tab] = std::move(url);
  ReportChanged();
}

void Space::Pin(bc_id tab, base::FunctionRef<GURL(bc_id)> url_of) {
  if (!std::ranges::contains(today_, tab) || own()) {
    return;
  }
  for (bc_id pane : Panes(tab)) {
    std::erase(today_, pane);
    pinned_.push_back(pane);
    pinned_urls_[pane] = url_of(pane);
    folder_of_.erase(pane);
  }
  ReportChanged();
}

void Space::Unpin(bc_id tab) {
  if (!IsPinned(tab)) {
    return;
  }
  const std::vector<bc_id> panes = Panes(tab);
  for (bc_id pane : panes) {
    std::erase(pinned_, pane);
    pinned_urls_.erase(pane);
    folder_of_.erase(pane);
  }
  today_.insert(today_.begin(), panes.begin(), panes.end());
  ReportChanged();
}

void Space::Move(bc_id tab,
                 bool pinned,
                 bc_id folder,
                 size_t index,
                 base::FunctionRef<GURL(bc_id)> url_of) {
  const bool is_folder = IsFolder(tab);
  const bool into_today_folder = IsTodayFolder(folder);
  if ((!Has(tab) && !is_folder) || (is_folder && !pinned) || (folder && !IsFolder(folder)) ||
      (pinned && own()) || (is_folder && Within(folder, tab)) || IsTodayFolder(tab) ||
      (pinned && into_today_folder) || (into_today_folder && is_folder)) {
    return;
  }
  if (!pinned && !into_today_folder) {
    folder = 0;
  }
  const bool was_pinned = IsPinned(tab) || is_folder;
  std::vector<bc_id> rows;
  if (is_folder) {
    auto first = std::ranges::find(pinned_, tab);
    rows.assign(first, pinned_.begin() + EndOf(tab));
    pinned_.erase(first, pinned_.begin() + EndOf(tab));
  } else {
    rows = Panes(tab);
    for (bc_id pane : rows) {
      std::erase(was_pinned ? pinned_ : today_, pane);
    }
  }
  if (pinned) {
    pinned_.insert(pinned_.begin() + PinnedAt(folder, index), rows.begin(), rows.end());
  } else if (into_today_folder) {
    const std::vector<bc_id> in = TodayFolderTabs(folder);
    const size_t at = index < in.size() ? std::ranges::find(today_, in[index]) - today_.begin()
                      : in.empty()      ? today_.size()
                                        : std::ranges::find(today_, in.back()) - today_.begin() + 1;
    today_.insert(today_.begin() + OutsideSplits(today_, at), rows.begin(), rows.end());
  } else {
    today_.insert(today_.begin() + OutsideSplits(today_, index), rows.begin(), rows.end());
  }
  for (bc_id row : is_folder ? std::vector<bc_id>{tab} : rows) {
    if (folder) {
      folder_of_[row] = folder;
    } else {
      folder_of_.erase(row);
    }
  }
  for (bc_id pane : is_folder ? std::vector<bc_id>() : rows) {
    if (pinned && !was_pinned) {
      pinned_urls_[pane] = url_of(pane);
    } else if (!pinned) {
      pinned_urls_.erase(pane);
    }
    ForgetOpener(pane);
  }
  ReportChanged();
}

void Space::Expect(bc_id tab) {
  expected_.insert(tab);
}

void Space::Remove(bc_id tab) {
  expected_.erase(tab);
  if (IsFolder(tab) || (std::erase(today_, tab) == 0 && std::erase(pinned_, tab) == 0)) {
    return;
  }
  pinned_urls_.erase(tab);
  folder_of_.erase(tab);
  ForgetOpener(tab);
  LeaveSplit(tab);
  ReportChanged();
}

bc_id Space::AddFolder(std::string name, bc_id folder, size_t index) {
  if (own()) {
    return 0;
  }
  if (!IsFolder(folder) || IsTodayFolder(folder)) {
    folder = 0;
  }
  const bc_id id = NewId();
  pinned_.insert(pinned_.begin() + PinnedAt(folder, index), id);
  folders_[id] = {.name = std::move(name)};
  if (folder) {
    folder_of_[id] = folder;
  }
  ReportChanged();
  return id;
}

bc_id Space::AddTodayFolder(std::string name, const std::vector<bc_id>& tabs) {
  if (agent() || own() || tabs.size() < 2 ||
      std::set(tabs.begin(), tabs.end()).size() < tabs.size()) {
    return 0;
  }
  for (bc_id tab : tabs) {
    if (!std::ranges::contains(today_, tab) || FolderOf(tab) ||
        !std::ranges::all_of(Panes(tab),
                             [&](bc_id pane) { return std::ranges::contains(tabs, pane); })) {
      return 0;
    }
  }
  std::vector<bc_id> rows;
  for (bc_id tab : tabs) {
    if (!std::ranges::contains(rows, tab)) {
      std::ranges::copy(Panes(tab), std::back_inserter(rows));
    }
  }
  const size_t first = std::ranges::find(today_, tabs.front()) - today_.begin();
  const size_t before = std::ranges::count_if(
      today_.begin(), today_.begin() + first,
      [&](bc_id tab) { return std::ranges::contains(tabs, tab); });
  std::erase_if(today_, [&](bc_id tab) { return std::ranges::contains(tabs, tab); });
  today_.insert(today_.begin() + (first - before), rows.begin(), rows.end());
  const bc_id id = NewId();
  folders_[id] = {.name = std::move(name), .today = true};
  for (bc_id tab : tabs) {
    folder_of_[tab] = id;
  }
  ReportChanged();
  return id;
}

void Space::MoveFolder(bc_id folder,
                       bool pinned,
                       bc_id to,
                       size_t index,
                       base::FunctionRef<GURL(bc_id)> url_of) {
  if (!IsFolder(folder)) {
    return;
  }
  const bool today = IsTodayFolder(folder);
  if (pinned && !today) {
    Move(folder, true, to, index, url_of);
    return;
  }
  if (pinned) {
    if (own() || (to && (!IsFolder(to) || IsTodayFolder(to)))) {
      return;
    }
    const std::vector<bc_id> tabs = TodayFolderTabs(folder);
    std::erase_if(today_, [&](bc_id tab) { return std::ranges::contains(tabs, tab); });
    const size_t at = PinnedAt(to, index);
    std::vector<bc_id> rows = {folder};
    rows.insert(rows.end(), tabs.begin(), tabs.end());
    pinned_.insert(pinned_.begin() + at, rows.begin(), rows.end());
    folders_[folder].today = false;
    if (to) {
      folder_of_[folder] = to;
    }
    for (bc_id tab : tabs) {
      pinned_urls_[tab] = url_of(tab);
      ForgetOpener(tab);
    }
    ReportChanged();
    return;
  }
  if (to || agent() || own() || FolderLive(folder)) {
    return;
  }
  std::vector<bc_id> tabs;
  if (today) {
    tabs = TodayFolderTabs(folder);
    std::erase_if(today_, [&](bc_id tab) { return std::ranges::contains(tabs, tab); });
  } else {
    const size_t end = EndOf(folder);
    const auto first = std::ranges::find(pinned_, folder);
    std::vector<bc_id> rows(first + 1, pinned_.begin() + end);
    std::ranges::copy_if(rows, std::back_inserter(tabs), [&](bc_id row) { return !IsFolder(row); });
    if (tabs.empty() || std::ranges::any_of(rows, [&](bc_id row) { return FolderLive(row); })) {
      return;
    }
    pinned_.erase(first, pinned_.begin() + end);
    for (bc_id row : rows) {
      if (IsFolder(row)) {
        folders_.erase(row);
        folder_of_.erase(row);
      }
    }
    folder_of_.erase(folder);
    folders_[folder].today = true;
    for (bc_id tab : tabs) {
      pinned_urls_.erase(tab);
      folder_of_[tab] = folder;
    }
  }
  const size_t at = TodayAt(index);
  today_.insert(today_.begin() + at, tabs.begin(), tabs.end());
  ReportChanged();
}

void Space::RenameFolder(bc_id folder, std::string name) {
  if (auto it = folders_.find(folder); it != folders_.end()) {
    it->second.name = std::move(name);
    ReportChanged();
  }
}

void Space::SetFolderIcon(bc_id folder, std::string icon) {
  if (auto it = folders_.find(folder); it != folders_.end() && it->second.icon != icon) {
    it->second.icon = std::move(icon);
    ReportChanged();
  }
}

void Space::SetFolderLive(bc_id folder, int source) {
  auto it = folders_.find(folder);
  if (it == folders_.end() || it->second.live == source) {
    return;
  }
  if (source && !TakesLiveFolder(source)) {
    return;
  }
  it->second.live = source;
  ReportChanged();
}

void Space::SetOpen(bc_id folder, bool open) {
  if (auto it = folders_.find(folder); it != folders_.end() && it->second.open != open) {
    it->second.open = open;
    ReportChanged();
  }
}

void Space::SetPinnedOpen(bool open) {
  if (pinned_open_ != open) {
    pinned_open_ = open;
    ReportChanged();
  }
}

void Space::DeleteFolder(bc_id folder) {
  if (!IsFolder(folder)) {
    return;
  }
  const bc_id holder = FolderOf(folder);
  for (auto& [id, its_folder] : folder_of_) {
    if (its_folder == folder) {
      its_folder = holder;
    }
  }
  std::erase_if(folder_of_, [](const auto& entry) { return entry.second == 0; });
  folder_of_.erase(folder);
  folders_.erase(folder);
  std::erase(pinned_, folder);
  ReportChanged();
}

void Space::TakeFolder(Space& from, bc_id folder, const std::map<bc_id, bc_id>& copies) {
  if (&from == this || !from.IsFolder(folder) || own()) {
    return;
  }
  if (from.IsTodayFolder(folder)) {
    TakeTodayFolder(from, folder, copies);
    return;
  }
  const auto here = [&](bc_id row) {
    auto copy = copies.find(row);
    return copy == copies.end() ? row : copy->second;
  };
  const size_t end = from.EndOf(folder);
  auto first = std::ranges::find(from.pinned_, folder);
  const std::vector<bc_id> rows(first, from.pinned_.begin() + end);
  from.pinned_.erase(first, from.pinned_.begin() + end);
  for (bc_id row : rows) {
    if (row != folder) {
      folder_of_[here(row)] = from.FolderOf(row);
    }
    from.folder_of_.erase(row);
    if (auto entry = from.folders_.extract(row)) {
      Folder& moved = entry.mapped();
      if (moved.live && !TakesLiveFolder(moved.live)) {
        moved.live = 0;
      }
      folders_[row] = std::move(moved);
    } else {
      if (auto url = from.pinned_urls_.extract(row)) {
        pinned_urls_[here(row)] = std::move(url.mapped());
      }
      from.ForgetOpener(row);
    }
    pinned_.push_back(here(row));
  }
  const std::set<bc_id> taken(rows.begin(), rows.end());
  for (auto split = from.splits_.begin(); split != from.splits_.end();) {
    if (!std::ranges::all_of(split->tabs, [&](bc_id tab) { return taken.contains(tab); })) {
      ++split;
      continue;
    }
    SplitView view = std::move(*split);
    split = from.splits_.erase(split);
    std::ranges::transform(view.tabs, view.tabs.begin(), here);
    view.expanded = here(view.expanded);
    splits_.push_back(std::move(view));
  }
  for (bc_id row : rows) {
    from.LeaveSplit(row);
  }
  ReportChanged();
  from.ReportChanged();
}

void Space::Retab(const std::map<bc_id, bc_id>& copies) {
  const auto here = [&](bc_id row) {
    auto copy = copies.find(row);
    return copy == copies.end() ? row : copy->second;
  };
  const auto keyed = [&](auto& map) {
    std::remove_reference_t<decltype(map)> renamed;
    for (auto& [row, value] : map) {
      renamed.emplace(here(row), std::move(value));
    }
    map = std::move(renamed);
  };
  std::ranges::transform(pinned_, pinned_.begin(), here);
  std::ranges::transform(today_, today_.begin(), here);
  keyed(nodes_);
  keyed(pinned_urls_);
  keyed(folder_of_);
  std::map<bc_id, bc_id> openers;
  for (const auto& [tab, opener] : openers_) {
    openers[here(tab)] = here(opener);
  }
  openers_ = std::move(openers);
  std::set<bc_id> expected;
  std::ranges::transform(expected_, std::inserter(expected, expected.end()), here);
  expected_ = std::move(expected);
  for (SplitView& split : splits_) {
    std::ranges::transform(split.tabs, split.tabs.begin(), here);
    split.expanded = here(split.expanded);
    split.focused = here(split.focused);
  }
  ReportChanged();
}

void Space::TakeTodayFolder(Space& from, bc_id folder, const std::map<bc_id, bc_id>& copies) {
  if (agent()) {
    return;
  }
  const auto here = [&](bc_id row) {
    auto copy = copies.find(row);
    return copy == copies.end() ? row : copy->second;
  };
  const std::vector<bc_id> tabs = from.TodayFolderTabs(folder);
  std::erase_if(from.today_, [&](bc_id tab) { return std::ranges::contains(tabs, tab); });
  std::vector<bc_id> rows;
  std::ranges::transform(tabs, std::back_inserter(rows), here);
  today_.insert(today_.begin(), rows.begin(), rows.end());
  folders_[folder] = std::move(from.folders_[folder]);
  from.folders_.erase(folder);
  for (bc_id tab : tabs) {
    from.folder_of_.erase(tab);
    from.ForgetOpener(tab);
    folder_of_[here(tab)] = folder;
  }
  const std::set<bc_id> taken(tabs.begin(), tabs.end());
  for (auto split = from.splits_.begin(); split != from.splits_.end();) {
    if (!std::ranges::all_of(split->tabs, [&](bc_id tab) { return taken.contains(tab); })) {
      ++split;
      continue;
    }
    SplitView view = std::move(*split);
    split = from.splits_.erase(split);
    std::ranges::transform(view.tabs, view.tabs.begin(), here);
    view.expanded = here(view.expanded);
    splits_.push_back(std::move(view));
  }
  for (bc_id tab : tabs) {
    from.LeaveSplit(tab);
  }
  ReportChanged();
  from.ReportChanged();
}

bool Space::Split(bc_id tab, bc_id with, GURL url, bool left, std::optional<bool> stacked) {
  if (tab == with || !Has(tab) || !Has(with)) {
    return false;
  }
  const std::vector<bc_id> panes = Panes(with);
  if (panes.size() >= kMaxPanes || std::ranges::contains(panes, tab)) {
    return false;
  }
  const bool was_pinned = IsPinned(tab);
  const GURL pinned_url = PinnedUrl(tab);
  LeaveSplit(tab);
  std::erase(was_pinned ? pinned_ : today_, tab);
  const bool pinned = IsPinned(with);
  std::vector<bc_id>& list = pinned ? pinned_ : today_;
  const auto first = std::ranges::find(list, panes.front());
  if (auto split = SplitOf(with); split != splits_.end()) {
    const size_t at = split->Insert(tab, with, left, stacked);
    list.insert(first + at, tab);
  } else {
    list.insert(first + (left ? 0 : 1), tab);
    splits_.push_back({.tabs = left ? std::vector<bc_id>{tab, with} : std::vector<bc_id>{with, tab},
                       .stacked = stacked.value_or(false)});
  }
  if (pinned) {
    pinned_urls_[tab] = was_pinned ? pinned_url : std::move(url);
  } else {
    pinned_urls_.erase(tab);
  }
  if (bc_id folder = FolderOf(with)) {
    folder_of_[tab] = folder;
  } else {
    folder_of_.erase(tab);
  }
  ForgetOpener(tab);
  ReportChanged();
  return true;
}

bool Space::MoveInSplit(bc_id tab, size_t index) {
  auto split = SplitOf(tab);
  if (split == splits_.end() || index >= split->tabs.size()) {
    return false;
  }
  std::vector<bc_id>& list = IsPinned(tab) ? pinned_ : today_;
  const auto first = std::ranges::find(list, split->tabs.front());
  std::erase(split->tabs, tab);
  split->tabs.insert(split->tabs.begin() + index, tab);
  std::ranges::copy(split->tabs, first);
  ReportChanged();
  return true;
}

bool Space::Stacked(bc_id tab) const {
  auto split = SplitOf(tab);
  return split != splits_.end() && split->stacked;
}

bool Space::SetStacked(bc_id tab, bool stacked) {
  auto split = SplitOf(tab);
  if (split == splits_.end()) {
    return false;
  }
  split->RotateTo(stacked);
  ReportChanged();
  return true;
}

std::string Space::SplitLayout(bc_id tab) const {
  auto split = SplitOf(tab);
  return split != splits_.end() ? split->layout : std::string();
}

bool Space::SetSplitLayout(bc_id tab, std::string layout) {
  auto split = SplitOf(tab);
  if (split == splits_.end() || !split->SetLayout(std::move(layout))) {
    return false;
  }
  ReportChanged();
  return true;
}

std::string Space::SplitName(bc_id tab) const {
  auto split = SplitOf(tab);
  return split != splits_.end() ? split->name : std::string();
}

std::string Space::SplitIcon(bc_id tab) const {
  auto split = SplitOf(tab);
  return split != splits_.end() ? split->icon : std::string();
}

bool Space::SetSplitName(bc_id tab, std::string name) {
  auto split = SplitOf(tab);
  if (split == splits_.end()) {
    return false;
  }
  split->name = std::move(name);
  ReportChanged();
  return true;
}

bool Space::SetSplitIcon(bc_id tab, std::string icon) {
  auto split = SplitOf(tab);
  if (split == splits_.end()) {
    return false;
  }
  split->icon = std::move(icon);
  ReportChanged();
  return true;
}

std::vector<double> Space::Shares(bc_id tab) const {
  auto split = SplitOf(tab);
  return split != splits_.end() ? split->shares : std::vector<double>();
}

bool Space::SetShares(bc_id tab, std::vector<double> shares) {
  auto split = SplitOf(tab);
  auto scaled =
      split == splits_.end() ? std::nullopt : ScaledShares(std::move(shares), split->tabs.size());
  if (!scaled) {
    return false;
  }
  split->shares = std::move(*scaled);
  split->expanded = 0;
  ReportChanged();
  return true;
}

bc_id Space::Expanded(bc_id tab) const {
  auto split = SplitOf(tab);
  return split != splits_.end() ? split->expanded : 0;
}

bool Space::SetExpanded(bc_id tab, bool expanded) {
  auto split = SplitOf(tab);
  if (split == splits_.end()) {
    return false;
  }
  if (split->layout.empty()) {
    split->shares.clear();
  }
  split->expanded = expanded ? tab : 0;
  ReportChanged();
  return true;
}

void Space::Separate(bc_id tab) {
  auto split = SplitOf(tab);
  if (split == splits_.end()) {
    return;
  }
  split->Remove(tab);
  const bc_id last = split->tabs.back();
  if (split->tabs.size() < 2) {
    splits_.erase(split);
  }
  std::vector<bc_id>& list = IsPinned(tab) ? pinned_ : today_;
  std::erase(list, tab);
  list.insert(std::ranges::find(list, last) + 1, tab);
  ReportChanged();
}

bc_id Space::NextAfterLeaving(bc_id leaving, base::FunctionRef<bool(bc_id)> loaded) const {
  if (auto split = SplitOf(leaving); split != splits_.end()) {
    auto pane = std::ranges::find(split->tabs, leaving);
    auto right = std::find_if(pane + 1, split->tabs.end(), loaded);
    if (right != split->tabs.end()) {
      return *right;
    }
    auto left = std::find_if(std::make_reverse_iterator(pane), split->tabs.rend(), loaded);
    if (left != split->tabs.rend()) {
      return *left;
    }
  }
  const std::vector<bc_id> tabs = pinned();
  if (auto pinned = std::ranges::find(tabs, leaving); pinned != tabs.end()) {
    if (!today_.empty()) {
      return today_.front();
    }
    auto below = std::find_if(pinned + 1, tabs.end(), loaded);
    if (below != tabs.end()) {
      return *below;
    }
    auto above = std::find_if(std::make_reverse_iterator(pinned), tabs.rend(), loaded);
    return above != tabs.rend() ? *above : 0;
  }
  auto it = std::ranges::find(today_, leaving);
  if (it == today_.end()) {
    return today_.empty() ? LastLoadedPinned(loaded) : today_.front();
  }
  const size_t index = it - today_.begin();
  if (bc_id child = NearestOpenedBy(leaving, index)) {
    return child;
  }
  if (bc_id opener = OpenerOf(leaving)) {
    if (bc_id sibling = NearestOpenedBy(opener, index)) {
      return sibling;
    }
    if (Has(opener) || Favorites::ShownIn(opener, *this)) {
      return opener;
    }
  }
  if (index + 1 < today_.size()) {
    return today_[index + 1];
  }
  if (index > 0) {
    return today_[index - 1];
  }
  return LastLoadedPinned(loaded);
}

bc_id Space::LastLoadedPinned(base::FunctionRef<bool(bc_id)> loaded) const {
  const std::vector<bc_id> tabs = pinned();
  auto pinned = std::find_if(tabs.rbegin(), tabs.rend(), loaded);
  return pinned != tabs.rend() ? *pinned : 0;
}

void Space::UserShowed(bc_id was, bc_id shown) {
  const bc_id was_opener = OpenerOf(was);
  const bc_id opener = OpenerOf(shown);
  if (opener != was_opener && opener != was && was_opener != shown) {
    ForgetOpeners();
  }
}

void Space::ForgetOpeners() {
  openers_.clear();
}

bc_id Space::OpenerOf(bc_id tab) const {
  auto it = openers_.find(tab);
  return it == openers_.end() ? 0 : it->second;
}

bc_id Space::NearestOpenedBy(bc_id opener, size_t index) const {
  for (size_t i = index + 1; i < today_.size(); ++i) {
    if (OpenerOf(today_[i]) == opener) {
      return today_[i];
    }
  }
  for (size_t i = index; i-- > 0;) {
    if (OpenerOf(today_[i]) == opener) {
      return today_[i];
    }
  }
  return 0;
}

std::vector<SplitView>::iterator Space::SplitOf(bc_id tab) {
  return std::ranges::find_if(
      splits_, [tab](const SplitView& split) { return std::ranges::contains(split.tabs, tab); });
}

std::vector<SplitView>::const_iterator Space::SplitOf(bc_id tab) const {
  return std::ranges::find_if(
      splits_, [tab](const SplitView& split) { return std::ranges::contains(split.tabs, tab); });
}

size_t Space::OutsideSplits(const std::vector<bc_id>& tabs, size_t index) const {
  index = std::min(index, tabs.size());
  while (index > 0 && index < tabs.size()) {
    auto split = SplitOf(tabs[index]);
    if (split == splits_.end() || !std::ranges::contains(split->tabs, tabs[index - 1])) {
      break;
    }
    ++index;
  }
  return index;
}

bool Space::Within(bc_id id, bc_id folder) const {
  for (; id; id = FolderOf(id)) {
    if (id == folder) {
      return true;
    }
  }
  return false;
}

size_t Space::TodayAt(size_t index) const {
  size_t at = 0;
  for (size_t row = 0; at < today_.size() && row < index; ++row) {
    const bc_id folder = FolderOf(today_[at]);
    do {
      ++at;
    } while (at < today_.size() && folder && FolderOf(today_[at]) == folder);
    at = OutsideSplits(today_, at);
  }
  return at;
}

void Space::KeepTodayFolders() {
  std::map<bc_id, size_t> last;
  for (size_t at = 0; at < today_.size(); ++at) {
    if (const bc_id folder = FolderOf(today_[at]); IsTodayFolder(folder)) {
      last[folder] = at;
    } else if (folder) {
      folder_of_.erase(today_[at]);
    }
  }
  if (last.empty()) {
    if (std::erase_if(folders_, [](const auto& entry) { return entry.second.today; })) {
      std::erase_if(folder_of_,
                    [&](const auto& entry) { return !folders_.contains(entry.second); });
    }
    return;
  }
  for (size_t at = 0; at < today_.size(); ++at) {
    const bc_id folder = FolderOf(today_[at]);
    if (!folder) {
      continue;
    }
    for (const size_t end = last[folder]; at < end; ++at) {
      folder_of_[today_[at + 1]] = folder;
    }
  }
  std::erase_if(folders_, [&](const auto& entry) {
    return entry.second.today &&
           std::ranges::none_of(today_, [&](bc_id tab) { return FolderOf(tab) == entry.first; });
  });
  std::erase_if(folder_of_, [&](const auto& entry) { return !folders_.contains(entry.second); });
}

size_t Space::EndOf(bc_id folder) const {
  if (!folder) {
    return pinned_.size();
  }
  size_t end = std::ranges::find(pinned_, folder) - pinned_.begin();
  if (end < pinned_.size()) {
    for (++end; end < pinned_.size() && Within(pinned_[end], folder); ++end) {
    }
  }
  return end;
}

size_t Space::PinnedAt(bc_id folder, size_t index) const {
  size_t at = folder ? std::ranges::find(pinned_, folder) - pinned_.begin() + 1 : 0;
  const size_t end = EndOf(folder);
  for (; at < end; ++at) {
    if (FolderOf(pinned_[at]) == folder && index-- == 0) {
      break;
    }
  }
  return OutsideSplits(pinned_, std::min(at, end));
}

void Space::LeaveSplit(bc_id tab) {
  auto split = SplitOf(tab);
  if (split == splits_.end()) {
    return;
  }
  split->Remove(tab);
  if (split->tabs.size() < 2) {
    splits_.erase(split);
  }
}

void Space::ForgetOpener(bc_id tab) {
  const bc_id opener = OpenerOf(tab);
  openers_.erase(tab);
  for (auto& [child, its_opener] : openers_) {
    if (its_opener == tab) {
      its_opener = opener;
    }
  }
  std::erase_if(openers_, [](const auto& entry) { return entry.second == 0; });
}

void Space::PlaceRows() {
  const std::vector<bc_id> no_today;
  const std::vector<bc_id>& today = own() ? no_today : today_;
  std::set<bc_id> rows(pinned_.begin(), pinned_.end());
  rows.insert(today.begin(), today.end());
  const std::vector<bc_id> today_folders = own() ? std::vector<bc_id>() : TodayFolders();
  rows.insert(today_folders.begin(), today_folders.end());
  std::erase_if(nodes_, [&](const auto& node) { return !rows.contains(node.first); });
  std::map<bc_id, std::vector<Node*>> siblings;
  for (bc_id row : pinned_) {
    siblings[FolderOf(row)].push_back(&nodes_[row]);
  }
  for (const auto& [folder, nodes] : siblings) {
    Order(nodes);
  }
  std::vector<Node*> today_nodes;
  for (bc_id row : today) {
    today_nodes.push_back(&nodes_[row]);
  }
  Order(today_nodes);
  std::vector<Node*> folder_nodes;
  for (bc_id folder : today_folders) {
    folder_nodes.push_back(&nodes_[folder]);
  }
  Order(folder_nodes);
}

void Space::PlaceSpaces() {
  std::vector<Node*> nodes;
  for (Space* space : All()) {
    nodes.push_back(&space->node_);
  }
  Order(nodes);
}

void Space::ReportChanged() {
  KeepTodayFolders();
  PlaceRows();
  SessionChanged();
  ScheduleAutoArchive();
  if (!ChangesToReport().insert(id_).second) {
    return;
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](bc_id id) {
                       ChangesToReport().erase(id);
                       BoostSpacesChanged();
                       PageLogsSpacesChanged();
                       PageInFieldsSpacesChanged();
                       AgentPagesSpacesChanged();
                       if (FromId(id) && Host().space_changed) {
                         Host().space_changed(Host().context, id);
                       }
                     },
                     id_));
}

}
