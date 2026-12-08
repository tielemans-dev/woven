#include <algorithm>
#include <cstdint>
#include <string>
#include <vector>

#include "base/functional/bind.h"
#include "base/logging.h"
#include "base/strings/utf_string_conversions.h"
#include "base/time/time.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/agent_permissions.h"
#include "browser_core/api_internal.h"
#include "browser_core/archive.h"
#include "browser_core/card_video.h"
#include "browser_core/clear_site.h"
#include "browser_core/downloads.h"
#include "browser_core/favorites.h"
#include "browser_core/handed.h"
#include "browser_core/handed_place.h"
#include "browser_core/host.h"
#include "browser_core/link_card.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/profiles.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/search.h"
#include "browser_core/tab.h"
#include "browser_core/tab_recent.h"
#include "browser_core/tile.h"
#include "browser_core/typed_http.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/devtools/devtools_toggle_action.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/navigator/browser_navigator_params_utils.h"
#include "components/tabs/public/tab_interface.h"
#include "components/zoom/page_zoom.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/page_zoom.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/display/screen.h"
#include "ui/gfx/geometry/point_conversions.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "ui/gfx/geometry/size_f.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_delegate.h"
#include "url/gurl.h"

using browser_core::api::ClosePictureInPicture;
using browser_core::api::ToRect;
using browser_core::api::CopyString;
using browser_core::api::SplitMoved;
using browser_core::api::ProfileOf;
using browser_core::api::LoadInTab;
using browser_core::api::FollowInTab;
using browser_core::api::PageUrlOf;

uint64_t bc_tab_link_card(bc_id tab) {
  return browser_core::StartLinkCard(tab);
}

void bc_link_card_picture(uint64_t card, const char* url) {
  if (url) {
    browser_core::AskLinkCardPicture(card, url);
  }
}

void bc_link_card_cancel(uint64_t card) {
  browser_core::CancelLinkCard(card);
}

void bc_tab_recent_fetch(bc_id tab) {
  browser_core::FetchTabRecent(tab);
}

void bc_tab_forget_page(bc_id id) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->ForgetPage();
  }
}

void bc_tab_keep_nothing(bc_id id) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->KeepNothing();
  }
}

bc_id bc_tab_profile(bc_id id) {
  const browser_core::Tab* tab = browser_core::Tab::Get(id);
  const std::string dir = tab ? tab->profile_dir() : std::string();
  return dir.empty() ? 0 : browser_core::ProfileId(dir);
}

double bc_tab_last_seen(bc_id id) {
  const browser_core::Tab* tab = browser_core::Tab::Get(id);
  if (!tab) {
    return 0;
  }
  const base::Time seen = browser_core::Window::Showing(id) ? base::Time::Now() : tab->last_seen();
  return seen.InMillisecondsFSinceUnixEpoch();
}

static bc_id OpenTyped(bc_id window_id, const char* url, bool when_shown, const char* typed) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  Profile* profile = window ? ProfileOf(*window) : nullptr;
  const GURL to(url ? url : "");
  const bool typed_http = typed && browser_core::TypedHttp(typed, to);
  content::WebContents* contents =
      window && profile ? window->OpenTab(profile, to, when_shown, typed_http) : nullptr;
  if (!contents) {
    return 0;
  }
  const bc_id tab = browser_core::Tab::IdOf(contents);
  if (browser_core::Space* space = browser_core::Space::FromId(window->space())) {
    if (when_shown) {
      // Opened behind: the same placement as a link opened behind (right below the shown tab,
      // or the top of Today when that is pinned or a favorite), never the top of Today.
      space->Add(tab, window->selected(), false);
    } else {
      space->AddOpenedOver(tab, window->selected());
    }
  }
  return tab;
}

bc_id bc_tab_open(bc_id window_id, const char* url, bool when_shown) {
  return OpenTyped(window_id, url, when_shown, nullptr);
}

bc_id bc_tab_open_typed(bc_id window_id, const char* url, bool when_shown, const char* typed) {
  return OpenTyped(window_id, url, when_shown, typed);
}

static Profile* SearchProfile(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  Profile* profile = window ? ProfileOf(*window) : nullptr;
  return profile ? profile : browser_core::StartProfile();
}

size_t bc_typed_url(bc_id window, const char* text, char* url, size_t capacity) {
  Profile* profile = SearchProfile(window);
  const GURL typed = profile && text ? browser_core::TypedUrl(profile, text) : GURL();
  return typed.is_valid() ? CopyString(typed.spec(), url, capacity) : 0;
}

size_t bc_search_url(bc_id window,
                     const char* keyword,
                     const char* text,
                     char* url,
                     size_t capacity) {
  Profile* profile = SearchProfile(window);
  const std::u16string engine = keyword ? base::UTF8ToUTF16(keyword) : std::u16string();
  const GURL search = profile && text ? browser_core::SearchUrl(profile, engine, text) : GURL();
  return search.is_valid() ? CopyString(search.spec(), url, capacity) : 0;
}

bc_id bc_tab_open_preview(bc_id opener_id, const char* url, bc_rect frame) {
  content::WebContents* opener = browser_core::Tab::FromId(opener_id);
  tabs::TabInterface* tab = opener ? tabs::TabInterface::MaybeGetFromContents(opener) : nullptr;
  browser_core::Window* window =
      tab ? browser_core::Window::ForBrowser(tab->GetBrowserWindowInterface()) : nullptr;
  content::WebContents* preview =
      window && url ? window->OpenPreview(*opener, GURL(url), ToRect(frame).size()) : nullptr;
  return preview ? browser_core::Tab::IdOf(preview) : 0;
}

void bc_tab_show_in(bc_id id, void* view, bc_rect frame, double corner_radius) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (!contents || !view || browser_core::Window::Showing(id)) {
    return;
  }
  browser_core::tiles::ShowInCard(id);
  browser_core::Window* window = browser_core::Window::Holding(id);
  auto shown = [](bc_id id, bc_rect frame) {
    if (browser_core::Host().tab_shown_in) {
      browser_core::Host().tab_shown_in(browser_core::Host().context, id, frame);
    }
  };
  browser_core::platform::ShowPageIn(window ? window->widget() : nullptr,
                                     contents->GetNativeView(), view, ToRect(frame),
                                     corner_radius, base::BindOnce(shown, id, frame));
  contents->Focus();
}

bool bc_tab_show_tile(bc_id tab,
                      void* view,
                      bc_rect frame,
                      double corner_radius,
                      bool takes_wheel) {
  const gfx::Rect rounded(gfx::ToRoundedPoint(gfx::PointF(frame.x, frame.y)),
                          gfx::ToRoundedSize(gfx::SizeF(frame.width, frame.height)));
  return browser_core::tiles::Show(tab, view, rounded, corner_radius, takes_wheel);
}

void bc_tab_end_tile(bc_id tab) {
  browser_core::tiles::EndTile(tab);
}

void bc_tab_draw_preview(bc_id id, double scale, double about_x, double about_y, double opacity) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (!contents || browser_core::Window::Showing(id) || !(scale > 0)) {
    return;
  }
  browser_core::Window* window = browser_core::Window::Holding(id);
  browser_core::platform::DrawPageIn(window ? window->widget() : nullptr, contents->GetNativeView(),
                                     static_cast<float>(scale), gfx::PointF(about_x, about_y),
                                     static_cast<float>(std::clamp(opacity, 0.0, 1.0)));
}

void bc_window_keep_preview(bc_id window_id, bc_id id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  browser_core::Space* space = window ? browser_core::Space::FromId(window->space()) : nullptr;
  if (!space || !browser_core::Tab::FromId(id) || browser_core::Space::Holding(id) ||
      browser_core::Favorites::Has(id)) {
    return;
  }
  space->Add(id, 0, true);
  window->Select(id);
}

void bc_window_keep_archived_preview(bc_id window_id, bc_id id, bc_id archived) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (!window || !contents) {
    return;
  }
  const auto& all = browser_core::Archived();
  auto entry = std::ranges::find(all, archived, &browser_core::ArchivedTab::id);
  browser_core::Space* closed_in =
      entry == all.end() || window->own_space() ? nullptr
                                                : browser_core::Space::WithNode(entry->space);
  if (closed_in && closed_in->profile() != browser_core::DirOf(contents)) {
    closed_in = nullptr;
  }
  browser_core::Space* space =
      closed_in ? closed_in : browser_core::Space::FromId(window->space());
  if (!space || browser_core::Space::Holding(id) || browser_core::Favorites::Has(id)) {
    return;
  }
  browser_core::TakeArchived(archived);
  space->Add(id, 0, true);
  window->Select(id);
}

void bc_tab_show(bc_id id, bc_rect frame) {
  content::WebContents* contents = browser_core::Window::PageOf(id);
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  browser_core::Window* window =
      tab ? browser_core::Window::ForBrowser(tab->GetBrowserWindowInterface()) : nullptr;
  if (window) {
    window->Show(contents, ToRect(frame));
  }
}

static void NavigateTyped(bc_id id, const char* url, const char* typed) {
  const GURL to(url ? url : "");
  const bool typed_http = typed && browser_core::TypedHttp(typed, to);
  const browser_core::Tab* tab = browser_core::Tab::Get(id);
  browser_core::Window* window = tab ? browser_core::Window::Holding(id) : nullptr;
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (window && space && space->IsPinned(id) && tab->Url() != to) {
    window->OpenFromPinned(id, to, typed_http);
    return;
  }
  LoadInTab(id, to, ui::PAGE_TRANSITION_TYPED, typed_http);
}

void bc_tab_navigate(bc_id id, const char* url) {
  NavigateTyped(id, url, nullptr);
}

void bc_tab_navigate_typed(bc_id id, const char* url, const char* typed) {
  NavigateTyped(id, url, typed);
}

void bc_tab_follow(bc_id id, const char* url) {
  FollowInTab(id, GURL(url ? url : ""), false);
}

void bc_tab_back_to_pinned_url(bc_id id) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  const browser_core::Tab* tab = browser_core::Tab::Get(id);
  const GURL url = space ? space->PinnedUrl(id) : browser_core::Favorites::Url(id);
  if (!url.is_valid() || !tab) {
    return;
  }
  if (!tab->At(url)) {
    LoadInTab(id, url, ui::PAGE_TRANSITION_AUTO_BOOKMARK, false);
  }
}

void bc_tab_go_back(bc_id id) {
  if (content::WebContents* contents = browser_core::Window::PageOf(id)) {
    browser_core::Tab::FromWebContents(contents)->GoBack();
  }
}

void bc_tab_go_forward(bc_id id) {
  if (content::WebContents* contents = browser_core::Window::PageOf(id)) {
    browser_core::Tab::FromWebContents(contents)->GoForward();
  }
}

void bc_tab_history(bc_id id, bool forward) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->ListHistory(forward);
  }
}

void bc_tab_go_to_history(bc_id id, int offset) {
  if (content::WebContents* contents = browser_core::Window::PageOf(id)) {
    browser_core::Tab::FromWebContents(contents)->GoToOffset(offset);
  }
}

bc_id bc_tab_open_history(bc_id id, int offset) {
  browser_core::Window* window = browser_core::Window::Holding(id);
  return window ? window->OpenHistory(id, offset) : 0;
}

void bc_tab_reload(bc_id id, bool bypass_cache) {
  if (content::WebContents* contents = browser_core::Window::PageOf(id)) {
    browser_core::Tab::FromWebContents(contents)->Reload(bypass_cache);
  }
}

void bc_tab_wait(bc_id id) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    browser_core::Tab::FromWebContents(contents)->Wait();
  }
}

void bc_tab_clear_site(bc_id id, bool cookies) {
  browser_core::ClearSiteAndReload(
      id, cookies ? browser_core::platform::SiteData::kCookies
                  : browser_core::platform::SiteData::kCache);
}

void bc_tab_clear_site_data(bc_id id) {
  browser_core::ClearSiteAndReload(id, browser_core::platform::SiteData::kAll);
}

void bc_tab_jump_to_selection(bc_id id) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    contents->CenterSelection();
  }
}

void bc_tab_set_pinned(bc_id id, bool pinned) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!space || !browser_core::Tab::Get(id)) {
    return;
  }
  if (pinned) {
    space->Pin(id, &PageUrlOf);
  } else {
    space->Unpin(id);
  }
  SplitMoved(*space, id);
}

void bc_tab_move_to_favorites(bc_id id, size_t index) {
  const browser_core::Space* from = browser_core::Space::Holding(id);
  const bool agents = from && from->agent();
  browser_core::Window::MoveToFavorites(id, index);
  if (agents && browser_core::Favorites::Has(id)) {
    browser_core::FillForUser(id);
  }
}

void bc_tab_move_split_to_favorites(bc_id id, size_t index) {
  const browser_core::Space* from = browser_core::Space::Holding(id);
  const std::vector<bc_id> panes = from && from->agent() ? from->Panes(id) : std::vector<bc_id>();
  browser_core::Window::MoveSplitToFavorites(id, index);
  for (bc_id pane : panes) {
    if (browser_core::Favorites::Has(pane)) {
      browser_core::FillForUser(pane);
    }
  }
}

void bc_tab_move(bc_id id, bool pinned, bc_id folder, size_t index) {
  if (browser_core::Favorites::Has(id)) {
    browser_core::Window::Unfavorite(id, pinned, folder, index);
    return;
  }
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (!space || !browser_core::Tab::Get(id)) {
    return;
  }
  space->Move(id, pinned, folder, index, &PageUrlOf);
  SplitMoved(*space, id);
}

int bc_tab_zoom(bc_id id, int step) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  zoom::ZoomController* zoom = contents ? zoom::ZoomController::FromWebContents(contents) : nullptr;
  if (!zoom) {
    return 100;
  }
  zoom::PageZoom::Zoom(contents, static_cast<content::PageZoom>(std::clamp(step, -1, 1)));
  return zoom->GetZoomPercent();
}

void bc_tab_devtools(bc_id id, int what) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (!tab) {
    return;
  }
  switch (what) {
    case BC_DEVTOOLS_CONSOLE:
      DevToolsWindow::ToggleDevToolsWindow(tab->GetBrowserWindowInterface(),
                                           DevToolsToggleAction::ShowConsolePanel(),
                                           DevToolsOpenedByAction::kConsoleShortcut);
      break;
    case BC_DEVTOOLS_INSPECT:
      DevToolsWindow::ToggleDevToolsWindow(tab->GetBrowserWindowInterface(),
                                           DevToolsToggleAction::Inspect(),
                                           DevToolsOpenedByAction::kInspectorModeShortcut);
      break;
    default:
      DevToolsWindow::ToggleDevToolsWindow(tab->GetBrowserWindowInterface(),
                                           DevToolsToggleAction::Toggle(),
                                           DevToolsOpenedByAction::kToggleShortcut);
  }
}

void bc_tab_view_source(bc_id id) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (contents && contents->GetController().CanViewSource()) {
    contents->GetPrimaryMainFrame()->ViewSource();
  }
}

void bc_tab_print(bc_id id) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (contents &&
      browser_core::NoPrint(contents->GetPrimaryMainFrame(), true)) {
    return;
  }
  if (tab && tab->IsActivated() && chrome::CanPrint(tab->GetBrowserWindowInterface())) {
    chrome::Print(tab->GetBrowserWindowInterface());
  }
}

void bc_tab_save_page(bc_id id) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (tab && tab->IsActivated() && chrome::CanSavePage(tab->GetBrowserWindowInterface())) {
    chrome::SavePage(tab->GetBrowserWindowInterface());
  }
}

void bc_window_task_manager(bc_id window_id) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  content::WebContents* contents = window ? browser_core::Tab::FromId(window->selected()) : nullptr;
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  chrome::OpenTaskManager(tab ? tab->GetBrowserWindowInterface() : nullptr);
}

bc_id bc_tab_duplicate(bc_id id) {
  browser_core::Window* window = browser_core::Window::Holding(id);
  return window ? window->Duplicate(id) : 0;
}

void bc_download_act(bc_id download, int action) {
  browser_core::ActOnDownload(download, action);
}

void bc_agent_download_answer(bc_id download, bool keep) {
  browser_core::AnswerAgentDownload(download, keep);
}

void bc_downloads_clear(bc_id profile, bool off_the_record) {
  browser_core::ClearDownloads(profile, off_the_record);
}

void bc_download_icon(bc_id download) {
  browser_core::FindDownloadIcon(download);
}

size_t bc_tab_name(bc_id id, char* name, size_t capacity) {
  const browser_core::Tab* tab = browser_core::Tab::Get(id);
  return CopyString(tab ? tab->name() : std::string(), name, capacity);
}

size_t bc_tab_pinned_url(bc_id id, char* url, size_t capacity) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  const GURL pinned = space ? space->PinnedUrl(id) : browser_core::Favorites::Url(id);
  return CopyString(pinned.spec(), url, capacity);
}

void bc_tab_set_pinned_url(bc_id id, const char* url) {
  browser_core::Tab* tab = browser_core::Tab::Get(id);
  if (!url || !tab) {
    return;
  }
  if (browser_core::Space* space = browser_core::Space::Holding(id)) {
    space->SetPinnedUrl(id, GURL(url));
  } else {
    browser_core::Favorites::SetUrl(id, GURL(url));
  }
  tab->StateChanged();
}

void bc_tab_rename(bc_id id, const char* name) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->Rename(name ? name : "");
  }
}

void bc_tab_set_icon(bc_id id, const char* icon) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->SetIcon(icon ? icon : "");
  }
}

void bc_tab_set_page_may_close(bc_id id, bool may) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  if (may && space && space->agent()) {
    return;
  }
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->SetPageMayClose(may);
  }
}

void bc_tab_set_muted(bc_id id, bool muted) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->SetMuted(muted);
  }
}

void bc_tab_set_volume(bc_id id, double volume) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->SetVolume(volume);
  }
}

void bc_tab_share_instead(bc_id id) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->ShareInstead();
  }
}

void bc_tab_media(bc_id id, int action) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    tab->Media(action);
  }
}

void bc_tab_show_video(bc_id tab, bc_id window, bc_rect frame, double corner_radius) {
  browser_core::ShowCardVideo(tab, window, ToRect(frame), corner_radius);
}

void bc_tab_close_below(bc_id id) {
  browser_core::Window::CloseBelow(id);
}

void bc_tab_move_to_space(bc_id id, bc_id space) {
  browser_core::Space* from = browser_core::Space::Holding(id);
  const bool agents = from && from->agent();
  browser_core::Window::MoveToSpace(id, space);
  browser_core::Space* to = browser_core::Space::Holding(id);
  if (agents && to && !to->agent()) {
    browser_core::FillForUser(id);
  }
  if (!agents && to && to->agent() && to != from) {
    content::WebContents* contents = browser_core::Tab::FromId(id);
    browser_core::handed::BindHistory(id);
    browser_core::EndCardVideo(id);
    ClosePictureInPicture(contents);
    browser_core::ClosePrintPreview(contents);
    browser_core::CloseTabDialogs(contents);
    browser_core::Window::GiveAgentPageItsSize(contents);
  }
}

void bc_tab_close(bc_id id, bool split) {
  browser_core::Space* space = browser_core::Space::Holding(id);
  const auto given_back = [space](bc_id tab) {
    if (!browser_core::handed_place::CloseGivesBack(browser_core::handed::Of(tab) != nullptr,
                                                    space && space->agent())) {
      return false;
    }
    LOG(ERROR) << "browser: close of tab " << tab << " an agent has from the user, in Space "
               << space->id() << ": given back";
    browser_core::Window::GiveBack(tab);
    return true;
  };
  if (given_back(id)) {
    return;
  }
  if ((space && space->IsPinned(id)) || browser_core::Favorites::Has(id)) {
    browser_core::Window::Unload(id, split);
    return;
  }
  const std::vector<bc_id> tabs = space && split ? space->Panes(id) : std::vector<bc_id>{id};
  for (bc_id tab : tabs) {
    if (!given_back(tab)) {
      browser_core::Window::CloseTab(tab);
    }
  }
}
