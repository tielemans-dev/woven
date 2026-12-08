#include <algorithm>
#include <cstdint>
#include <iterator>
#include <optional>
#include <string>
#include <vector>

#include "base/numerics/safe_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/time/time.h"
#include "browser_core/api_internal.h"
#include "browser_core/closed_windows.h"
#include "browser_core/held_keys.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/navigator/browser_navigator_params_utils.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/display/screen.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "ui/gfx/geometry/size_f.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_delegate.h"
#include "url/gurl.h"

using browser_core::api::ToRect;
using browser_core::api::OpenWidget;
using browser_core::api::ProfileOf;
using browser_core::api::LoadedProfile;

bc_id bc_window_open(bc_rect bounds, void* ui_view) {
  browser_core::Window* window = browser_core::Window::Open(ToRect(bounds), ui_view);
  return window ? window->id() : 0;
}

void bc_hold_keys(bool in_core) {
  browser_core::held_keys::Hold(in_core);
}

void bc_give_held_keys(void (*take)(void* context, const bc_key* keys, size_t count),
                       void* context) {
  browser_core::held_keys::Give(take, context);
}

bool bc_window_restore(bc_id id) {
  browser_core::Window* window = browser_core::Window::FromId(id);
  return window && browser_core::RestoreSession(*window);
}

size_t bc_saved_window_frames(bc_rect* frames, size_t count) {
  const std::vector<gfx::Rect> saved = browser_core::SavedWindowFrames();
  for (size_t i = 0; i < std::min(count, saved.size()); ++i) {
    frames[i] = {static_cast<double>(saved[i].x()), static_cast<double>(saved[i].y()),
                 static_cast<double>(saved[i].width()), static_cast<double>(saved[i].height())};
  }
  return saved.size();
}

bool bc_saved_window_maximized(size_t index) {
  return browser_core::SavedWindowMaximized(index);
}

bc_id bc_window_open_saved(size_t index, bc_rect bounds, void* ui_view) {
  if (index == 0 || index >= browser_core::SavedWindowFrames().size()) {
    return 0;
  }
  browser_core::Window* window =
      browser_core::Window::Open(ToRect(bounds), ui_view, true);
  if (!window) {
    return 0;
  }
  if (!browser_core::RestoreSavedWindow(*window, index) &&
      !browser_core::Space::All().empty()) {
    window->ShowSpace(browser_core::Space::All().front()->id());
  }
  return window->id();
}

void bc_window_close(bc_id id) {
  if (browser_core::Window* window = browser_core::Window::FromId(id)) {
    window->Close();
  }
}

void bc_window_set_title(bc_id id, const char* title) {
  views::Widget* widget = OpenWidget(id);
  if (widget && widget->widget_delegate() && title) {
    widget->widget_delegate()->SetTitle(base::UTF8ToUTF16(title));
  }
}

void bc_window_activate(bc_id id) {
  views::Widget* widget = OpenWidget(id);
  if (!widget) {
    return;
  }
  if (widget->IsMinimized()) {
    widget->Restore();
  }
  widget->Activate();
}

static void ForgetOpenersLeaving(const browser_core::Window& window, bc_id space) {
  browser_core::Space* left = browser_core::Space::FromId(window.space());
  if (left && left->id() != space) {
    window.KeepWayBack(*left);
    left->ForgetOpeners();
  }
}

void bc_window_show_space(bc_id window_id, bc_id space) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    ForgetOpenersLeaving(*window, space);
    window->ShowSpace(space);
  }
}

void bc_window_show_space_empty(bc_id window_id, bc_id space) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    ForgetOpenersLeaving(*window, space);
    window->ShowSpace(space, false);
  }
}

double bc_window_sidebar_width(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->sidebar_width() : 0;
}

void bc_window_set_sidebar_width(bc_id window_id, double width) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetSidebarWidth(width);
  }
}

bc_id bc_window_space_tab(bc_id window_id, bc_id space) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->TabToShowIn(space) : 0;
}

void bc_window_set_page_frame(bc_id window_id, bc_rect frame, double corner_radius) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetPageFrame(ToRect(frame), corner_radius);
  }
}

void bc_window_set_agent_page_size(bc_id window_id, double width, double height) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetAgentPageSize(gfx::ToRoundedSize(gfx::SizeF(width, height)));
  }
}

void bc_window_set_focus_color(bc_id window_id, uint32_t color) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetFocusColor(color & 0xffffff);
  }
}

void bc_window_set_page_color(bc_id window_id, uint32_t color) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetPageColor(color & 0xffffff);
  }
}

bool bc_tab_background_color(bc_id id, uint32_t* color) {
  browser_core::Tab* tab = browser_core::Tab::Get(id);
  const std::optional<uint32_t> kept = tab ? tab->BackgroundColor() : std::nullopt;
  if (!kept) {
    return false;
  }
  if (color) {
    *color = *kept;
  }
  return true;
}

void bc_window_page_moving(bc_id window_id, bool moving) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetPageMoving(moving);
  }
}

void bc_window_set_page_scale(bc_id window_id, double scale) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetPageScale(scale);
  }
}

void bc_window_select(bc_id window_id, bc_id tab) {
  browser_core::HandoverClicked();
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    if (!tab) {
      window->ShowEmptyPage();
      return;
    }
    const bc_id was = window->selected();
    browser_core::Space* from = browser_core::Space::Holding(was);
    browser_core::Space* to = browser_core::Space::Holding(tab);
    if (to) {
      to->UserShowed(was, tab);
    }
    if (from && from != to) {
      from->UserShowed(was, tab);
    }
    window->Select(tab);
  }
}

void bc_window_focus_page(bc_id window_id) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->GiveKeyboardToPage();
  }
}

void bc_window_focus_page_end(bc_id window_id, bool last) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->GiveKeyboardToPageEnd(last);
  }
}

bc_id bc_window_clear(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->Clear() : 0;
}

size_t bc_window_undo_clear(bc_id window_id, bc_id clear) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->UndoClear(clear) : 0;
}

bc_id bc_window_undo_delete_space(bc_id window_id, bc_id space) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->UndoDeleteSpace(space) : 0;
}

bool bc_window_restore_sidebar(bc_id window_id, double time) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && browser_core::RestoreSidebar(
                       *window, base::Time::FromMillisecondsSinceUnixEpoch(
                                    static_cast<int64_t>(time)));
}

bc_id bc_window_reopen_closed_tab(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->ReopenClosedTab() : 0;
}

bc_closed_next bc_window_closed_next(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->ClosedNext() : BC_CLOSED_NEXT_NONE;
}

bc_id bc_window_open_closed(bc_id closed, bc_rect bounds, void* ui_view) {
  const auto& all = browser_core::ClosedWindows();
  if (std::ranges::find(all, closed, &browser_core::ClosedWindow::id) == all.end()) {
    return 0;
  }
  browser_core::Window* window = browser_core::Window::Open(ToRect(bounds), ui_view);
  if (!window) {
    return 0;
  }
  const std::optional<browser_core::ClosedWindow> record = browser_core::TakeClosedWindow(closed);
  if (record) {
    window->SetSidebarWidth(record->sidebar_width);
  }
  browser_core::Space* space = record ? browser_core::Space::WithNode(record->space) : nullptr;
  if (!space && !browser_core::Space::All().empty()) {
    space = browser_core::Space::All().front();
  }
  if (space) {
    if (record && record->tab.is_valid()) {
      std::vector<bc_id> tabs = space->pinned();
      std::ranges::copy(space->today(), std::back_inserter(tabs));
      for (bc_id tab : tabs) {
        const browser_core::Space::Node* node = space->NodeOf(tab);
        if (node && node->id == record->tab) {
          window->SetSelectedIn(space->id(), tab);
          break;
        }
      }
    }
    window->ShowSpace(space->id());
  }
  if (record && record->fullscreen && window->widget()) {
    window->widget()->SetFullscreen(true);
  }
  return window->id();
}

bc_id bc_window_reopen_tab(bc_id window_id, bc_id closed) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->ReopenClosed(closed, false) : 0;
}

bc_id bc_window_restore_archived(bc_id window_id, bc_id archived) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->RestoreArchived(archived) : 0;
}

void bc_window_answer_downloads(bc_id window_id, bool cancel) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->AnswerDownloads(cancel);
  }
}

void bc_window_suggest(bc_id window_id, const char* keyword, const char* text, bool complete) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  Profile* profile = window ? ProfileOf(*window) : nullptr;
  if (window && profile) {
    window->Suggest(profile, keyword ? base::UTF8ToUTF16(keyword) : std::u16string(),
                    text ? base::UTF8ToUTF16(text) : std::u16string(), complete);
  }
}

bc_id bc_window_remove_suggestion(bc_id window_id, const char* url) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && url ? window->RemoveSuggestion(GURL(url)) : 0;
}

bool bc_window_undo_remove_suggestion(bc_id window_id, bc_id removal) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && window->UndoRemoveSuggestion(removal);
}

bool bc_window_redo_remove_suggestion(bc_id window_id, bc_id removal) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && window->RedoRemoveSuggestion(removal);
}

bc_id bc_window_remove_history(bc_id window_id,
                               bc_id profile,
                               const char* url,
                               int64_t begin,
                               int64_t end) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  const auto time = [](int64_t microseconds) {
    return base::Time::UnixEpoch() + base::Microseconds(microseconds);
  };
  return window && url ? window->RemoveHistory(LoadedProfile(profile), GURL(url), time(begin),
                                               time(end))
                       : 0;
}

bc_id bc_window_clear_history(bc_id window_id, bc_id profile, int64_t begin, int64_t end) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  const auto time = [](int64_t microseconds) {
    return base::Time::UnixEpoch() + base::Microseconds(microseconds);
  };
  return window ? window->ClearHistory(LoadedProfile(profile), time(begin), time(end)) : 0;
}

size_t bc_windows(bc_id* windows, size_t capacity) {
  std::vector<browser_core::Window*> all = browser_core::Window::All();
  std::erase_if(all, [](const browser_core::Window* each) { return each->own_space(); });
  for (size_t i = 0; i < all.size() && i < capacity && windows; ++i) {
    windows[i] = all[i]->id();
  }
  return all.size();
}

bc_id bc_window_space(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->space() : 0;
}

bc_id bc_window_selected(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->selected() : 0;
}

bc_id bc_tab_window(bc_id tab) {
  browser_core::Window* window = browser_core::Window::Showing(tab);
  return window ? window->id() : 0;
}

bc_id bc_window_open_private(bc_rect bounds, void* ui_view, bc_id profile_id) {
  Profile* profile = LoadedProfile(profile_id);
  browser_core::Window* window =
      profile ? browser_core::Window::OpenOwn(ToRect(bounds), ui_view, profile,
                                              browser_core::Space::Own::kPrivate)
              : nullptr;
  return window ? window->id() : 0;
}

bc_id bc_window_open_little(bc_rect bounds, void* ui_view, bc_id profile_id) {
  if (!browser_core::UserSettings().little_windows) {
    return 0;
  }
  Profile* profile = LoadedProfile(profile_id);
  browser_core::Window* window =
      profile ? browser_core::Window::OpenOwn(ToRect(bounds), ui_view, profile,
                                              browser_core::Space::Own::kLittle)
              : nullptr;
  return window ? window->id() : 0;
}

bc_id bc_window_open_blank(bc_rect bounds, void* ui_view, bc_id profile_id) {
  Profile* profile = LoadedProfile(profile_id);
  browser_core::Window* window =
      profile ? browser_core::Window::OpenOwn(ToRect(bounds), ui_view, profile,
                                              browser_core::Space::Own::kBlank)
              : nullptr;
  return window ? window->id() : 0;
}

bc_id bc_window_take_tab(bc_id window_id, bc_id tab) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window ? window->TakeTab(tab) : 0;
}

void bc_window_set_side_panel_frame(bc_id window_id, bc_rect frame) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetSidePanelFrame(ToRect(frame));
  }
}

void bc_window_close_side_panel(bc_id window_id) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->CloseSidePanel();
  }
}

bool bc_window_has_side_panel(bc_id window_id, const char* id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && id && window->HasSidePanel(id);
}

void bc_window_toggle_side_panel(bc_id window_id, const char* id) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id); window && id) {
    window->ToggleSidePanel(id);
  }
}

void bc_window_set_side_panel_width(bc_id window_id, double width) {
  if (browser_core::Window* window = browser_core::Window::FromId(window_id)) {
    window->SetSidePanelWidth(base::ClampRound(width));
  }
}
