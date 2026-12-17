#include <algorithm>
#include <cstdint>
#include <iterator>
#include <map>
#include <optional>
#include <string>
#include <vector>

#include "base/functional/bind.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/api_internal.h"
#include "browser_core/favorites.h"
#include "browser_core/live_folder.h"
#include "browser_core/profiles.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "build/build_config.h"

using browser_core::api::CopyString;
using browser_core::api::SplitMoved;
using browser_core::api::PageUrlOf;

bc_id bc_space_create(const char* name, bc_id after) {
  const std::vector<browser_core::Space*> all = browser_core::Space::All();
  auto it = std::ranges::find(all, after, &browser_core::Space::id);
  const size_t at = it == all.end() ? SIZE_MAX : static_cast<size_t>(it - all.begin()) + 1;
  browser_core::Space* space = browser_core::Space::Create(name ? name : "", 0, std::nullopt, at);
  space->SetProfile(browser_core::DirOf(browser_core::StartProfile()));
  return space->id();
}

void bc_space_move(bc_id space, bc_id after) {
  browser_core::Space::MoveAfter(space, after);
}

size_t bc_space_agent(bc_id id, char* agent, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return CopyString(space && space->agent() ? space->agent()->id : std::string(), agent, capacity);
}

size_t bc_space_agent_name(bc_id id, char* name, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return CopyString(space && space->agent() ? space->agent()->name : std::string(), name,
                    capacity);
}

bc_id bc_space_profile(bc_id id) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return space ? browser_core::ProfileId(space->profile()) : 0;
}

bool bc_space_set_profile(bc_id id, bc_id profile) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  const std::string dir = browser_core::ProfileDir(profile);
  if (!space || space->own() || space->agent() || space->private_session() || dir.empty()) {
    return false;
  }
  browser_core::LoadProfiles({dir},
                             base::BindOnce(&browser_core::Window::SetSpaceProfile, id, dir));
  return true;
}

size_t bc_spaces(bc_id* spaces, size_t capacity) {
  std::vector<browser_core::Space*> all = browser_core::Space::All();
  for (size_t i = 0; i < std::min(capacity, all.size()); ++i) {
    spaces[i] = all[i]->id();
  }
  return all.size();
}

size_t bc_space_name(bc_id id, char* name, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return space ? CopyString(space->name(), name, capacity) : 0;
}

void bc_space_set_name(bc_id id, const char* name) {
  if (browser_core::Space* space = browser_core::Space::FromId(id)) {
    space->SetName(name ? name : "");
  }
}

bool bc_space_color(bc_id id, uint32_t* color) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  if (!space || !space->color()) {
    return false;
  }
  if (color) {
    *color = *space->color();
  }
  return true;
}

void bc_space_set_color(bc_id id, bool has_color, uint32_t color) {
  if (browser_core::Space* space = browser_core::Space::FromId(id)) {
    space->SetColor(has_color ? std::optional(color & 0xffffff) : std::nullopt);
  }
}

size_t bc_space_icon(bc_id id, char* icon, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return space ? CopyString(space->icon(), icon, capacity) : 0;
}

void bc_space_set_icon(bc_id id, const char* icon) {
  if (browser_core::Space* space = browser_core::Space::FromId(id)) {
    space->SetIcon(icon ? icon : "");
  }
}

size_t bc_space_theme(bc_id id, char* theme, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return space ? CopyString(space->theme(), theme, capacity) : 0;
}

void bc_space_set_theme(bc_id id, const char* theme) {
  if (browser_core::Space* space = browser_core::Space::FromId(id)) {
    space->SetTheme(theme ? theme : "");
  }
}

bool bc_space_delete(bc_id id) {
  return browser_core::Window::DeleteSpace(id);
}

size_t bc_space_today(bc_id id, bc_id* tabs, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  if (!space) {
    return 0;
  }
  const std::vector<bc_id>& today = space->today();
  std::copy_n(today.begin(), std::min(capacity, today.size()), tabs);
  return today.size();
}

size_t bc_space_pinned(bc_id id, bc_id* tabs, size_t capacity) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  if (!space) {
    return 0;
  }
  const std::vector<bc_id>& pinned = space->pinned_rows();
  std::copy_n(pinned.begin(), std::min(capacity, pinned.size()), tabs);
  return pinned.size();
}

bool bc_folder(bc_id id, bool* open) {
  browser_core::Space* space = browser_core::Space::HoldingFolder(id);
  if (space && open) {
    *open = space->IsOpen(id);
  }
  return space;
}

size_t bc_folder_name(bc_id folder, char* name, size_t capacity) {
  browser_core::Space* space = browser_core::Space::HoldingFolder(folder);
  return space ? CopyString(space->FolderName(folder), name, capacity) : 0;
}

bc_id bc_folder_of(bc_id id) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!space) {
    space = browser_core::Space::HoldingFolder(id);
  }
  return space ? space->FolderOf(id) : 0;
}

bc_id bc_folder_create(bc_id id, const char* name, bc_id folder, size_t index) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return space ? space->AddFolder(name ? name : "", folder, index) : 0;
}

bc_id bc_folder_create_today(bc_id id, const char* name, const bc_id* tabs, size_t count) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  if (!space || !tabs || space->agent() || space->own()) {
    return 0;
  }
  std::vector<bc_id> in(tabs, tabs + count);
  if (std::ranges::any_of(in, [&](bc_id tab) { return space->Panes(tab).size() > 1; })) {
    return 0;
  }
  return space->AddTodayFolder(name ? name : "", in);
}

void bc_folder_rename(bc_id folder, const char* name) {
  if (browser_core::Space* space = browser_core::Space::HoldingFolder(folder)) {
    space->RenameFolder(folder, name ? name : "");
  }
}

bool bc_space_pinned_open(bc_id id) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  return !space || space->pinned_open();
}

void bc_space_set_pinned_open(bc_id id, bool open) {
  if (browser_core::Space* space = browser_core::Space::FromId(id)) {
    space->SetPinnedOpen(open);
  }
}

size_t bc_folder_icon(bc_id folder, char* icon, size_t capacity) {
  browser_core::Space* space = browser_core::Space::HoldingFolder(folder);
  return space ? CopyString(space->FolderIcon(folder), icon, capacity) : 0;
}

void bc_folder_set_icon(bc_id folder, const char* icon) {
  if (browser_core::Space* space = browser_core::Space::HoldingFolder(folder)) {
    space->SetFolderIcon(folder, icon ? icon : "");
  }
}

bc_id bc_folder_duplicate(bc_id folder) {
  browser_core::Space* space = browser_core::Space::HoldingFolder(folder);
  if (!space || space->IsTodayFolder(folder)) {
    return 0;
  }
  const std::vector<bc_id> rows = space->pinned_rows();
  const auto at = std::ranges::find(rows, folder);
  const bc_id holder = space->FolderOf(folder);
  const size_t index = std::ranges::count_if(
      rows.begin(), at, [&](bc_id row) { return space->FolderOf(row) == holder; });
  std::map<bc_id, bc_id> copies;
  std::map<bc_id, size_t> held;
  const auto copy_folder = [&](bc_id from, bc_id into, size_t to) {
    const bc_id copy = space->AddFolder(space->FolderName(from), into, to);
    space->SetFolderIcon(copy, space->FolderIcon(from));
    space->SetOpen(copy, space->IsOpen(from));
    copies[from] = copy;
    return copy;
  };
  const bc_id copy = copy_folder(folder, holder, index + 1);
  if (!copy) {
    return 0;
  }
  for (auto row = std::next(at); row != rows.end(); ++row) {
    auto in = copies.find(space->FolderOf(*row));
    if (in == copies.end()) {
      break;
    }
    const bc_id into = in->second;
    if (space->IsFolder(*row)) {
      copy_folder(*row, into, held[into]++);
      continue;
    }
    const browser_core::Tab* tab = browser_core::Tab::Get(*row);
    const bc_id copied = tab && tab->profile()
                             ? browser_core::Tab::Restore(tab->profile(), tab->Save())
                             : 0;
    if (copied) {
      space->AddPinned(copied, into, held[into]++, space->PinnedUrl(*row));
    }
  }
  return copy;
}

void bc_folder_set_open(bc_id folder, bool open) {
  if (browser_core::Space* space = browser_core::Space::HoldingFolder(folder)) {
    space->SetOpen(folder, open);
  }
}

void bc_folder_move(bc_id folder, bool pinned, bc_id to, size_t index) {
  if (browser_core::Space* space = browser_core::Space::HoldingFolder(folder)) {
    space->MoveFolder(folder, pinned, to, index, &PageUrlOf);
  }
}

void bc_folder_move_to_space(bc_id folder, bc_id space) {
  browser_core::Space* from = browser_core::Space::HoldingFolder(folder);
  const bool agents = from && from->agent();
  browser_core::Window::MoveFolderToSpace(folder, space);
  browser_core::Space* to = browser_core::Space::HoldingFolder(folder);
  if (!agents || !to || to == from || to->agent()) {
    return;
  }
  for (bc_id row : to->pinned_rows()) {
    if (!to->IsFolder(row) && to->Within(row, folder)) {
      browser_core::FillForUser(row);
    }
  }
}

void bc_folder_delete(bc_id folder) {
  if (browser_core::Space* space = browser_core::Space::HoldingFolder(folder)) {
    space->DeleteFolder(folder);
  }
}

bc_id bc_folder_live_create(bc_id id, int source, const char* name) {
  browser_core::Space* space = browser_core::Space::FromId(id);
  if (!space || !space->TakesLiveFolder(source)) {
    return 0;
  }
  const bc_id folder = space->AddFolder(name ? name : "", 0, SIZE_MAX);
  space->SetFolderLive(folder, source);
  return folder;
}

int bc_folder_live(bc_id folder) {
  browser_core::Space* space = browser_core::Space::HoldingFolder(folder);
  return space ? space->FolderLive(folder) : 0;
}

void bc_folder_live_end(bc_id folder) {
  browser_core::DropLiveFolderFetch(folder);
  if (browser_core::Space* space = browser_core::Space::HoldingFolder(folder)) {
    space->SetFolderLive(folder, 0);
  }
}

void bc_folder_live_fetch(bc_id folder, bool refresh) {
  browser_core::FetchLiveFolder(folder, refresh);
}

size_t bc_favorites(bc_id* tabs, size_t capacity) {
  const std::vector<bc_id> favorites = browser_core::Favorites::All();
  std::copy_n(favorites.begin(), std::min(capacity, favorites.size()), tabs);
  return favorites.size();
}

bc_id bc_favorite_space(bc_id tab) {
  return browser_core::Favorites::SpaceOf(tab);
}

int bc_favorites_scope(void) {
  return browser_core::Favorites::scope();
}

void bc_set_favorites_scope(int scope) {
  browser_core::Favorites::SetScope(scope);
  browser_core::Window::HiddenFavoritesGone();
}

size_t bc_tab_split(bc_id id, bc_id* tabs, size_t capacity) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  const std::vector<bc_id> panes =
      space ? space->Panes(id) : browser_core::Favorites::Panes(id);
  std::copy_n(panes.begin(), std::min(capacity, panes.size()), tabs);
  return panes.size();
}

bc_id bc_tab_split_focused(bc_id id) {
  if (browser_core::Favorites::Has(id)) {
    return browser_core::Favorites::Focused(id);
  }
  return browser_core::Space::Holding(id) ? id : 0;
}

static bool JoinPanes(bc_id id, bc_id with, bool left, std::optional<bool> stacked) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!space || browser_core::Space::Holding(with) != space ||
      !space->Split(id, with, PageUrlOf(id), left, stacked)) {
    return false;
  }
  SplitMoved(*space, id);
  browser_core::Window::PanesChanged();
  return true;
}

bool bc_tab_split_with(bc_id id, bc_id with, bool left) {
  return JoinPanes(id, with, left, std::nullopt);
}

namespace browser_core::api {

bool TabSplitBeside(bc_id id, bc_id with, bool before, bool stacked) {
  return JoinPanes(id, with, before, stacked);
}

size_t TabSplitLayout(bc_id tab, char* out, size_t capacity) {
  if (Space* space = Space::Holding(tab)) {
    return CopyString(space->SplitLayout(tab), out, capacity);
  }
  const SplitView* split = Favorites::SplitOf(tab);
  return CopyString(split ? split->layout : std::string(), out, capacity);
}

bool TabSetSplitLayout(bc_id tab, const char* layout) {
  Space* space = Space::Holding(tab);
  if (!layout ||
      !(space ? space->SetSplitLayout(tab, layout) : Favorites::SetSplitLayout(tab, layout))) {
    return false;
  }
  Window::PanesChanged();
  return true;
}

}

void bc_tab_separate(bc_id id) {
  if (browser_core::Space* space = browser_core::Space::Holding(id)) {
    space->Separate(id);
  } else {
    browser_core::Favorites::Separate(id);
  }
  browser_core::Window::PanesChanged();
}

bool bc_tab_move_in_split(bc_id id, size_t index) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!(space ? space->MoveInSplit(id, index)
              : browser_core::Favorites::MoveInSplit(id, index))) {
    return false;
  }
  browser_core::Window::PanesChanged();
  return true;
}

bool bc_tab_split_stacked(bc_id id) {
  if (browser_core::Space* space = browser_core::Space::Holding(id)) {
    return space->Stacked(id);
  }
  const browser_core::SplitView* split = browser_core::Favorites::SplitOf(id);
  return split && split->stacked;
}

double bc_tab_split_share(bc_id id) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  const browser_core::SplitView* favorite =
      space ? nullptr : browser_core::Favorites::SplitOf(id);
  std::vector<bc_id> panes = space      ? space->Panes(id)
                             : favorite ? favorite->tabs
                                        : std::vector<bc_id>();
  if (panes.size() < 2) {
    return 0;
  }
  std::vector<double> shares = space ? space->Shares(id) : favorite->shares;
  return shares.empty() ? 1.0 / panes.size() : shares[std::ranges::find(panes, id) - panes.begin()];
}

bool bc_tab_set_split_shares(bc_id id, const double* shares, size_t count) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  std::vector<double> given =
      shares ? std::vector<double>(shares, shares + count) : std::vector<double>();
  if (!(space ? space->SetShares(id, std::move(given))
              : browser_core::Favorites::SetShares(id, std::move(given)))) {
    return false;
  }
  browser_core::Window::PanesChanged();
  return true;
}

bc_id bc_tab_split_expanded(bc_id id) {
  if (browser_core::Space* space = browser_core::Space::Holding(id)) {
    return space->Expanded(id);
  }
  const browser_core::SplitView* split = browser_core::Favorites::SplitOf(id);
  return split ? split->expanded : 0;
}

bool bc_tab_set_split_expanded(bc_id id, bool expanded) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!(space ? space->SetExpanded(id, expanded)
              : browser_core::Favorites::SetExpanded(id, expanded))) {
    return false;
  }
  browser_core::Window::PanesChanged();
  return true;
}

size_t bc_tab_split_name(bc_id id, char* name, size_t capacity) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  return CopyString(space ? space->SplitName(id) : std::string(), name, capacity);
}

bool bc_tab_set_split_name(bc_id id, const char* name) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  return space && space->SetSplitName(id, name ? name : "");
}

size_t bc_tab_split_icon(bc_id id, char* icon, size_t capacity) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  return CopyString(space ? space->SplitIcon(id) : std::string(), icon, capacity);
}

bool bc_tab_set_split_icon(bc_id id, const char* icon) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  return space && space->SetSplitIcon(id, icon ? icon : "");
}

bool bc_tab_set_split_stacked(bc_id id, bool stacked) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!(space ? space->SetStacked(id, stacked)
              : browser_core::Favorites::SetStacked(id, stacked))) {
    return false;
  }
  browser_core::Window::PanesChanged();
  return true;
}
