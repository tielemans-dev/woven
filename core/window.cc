#include "browser_core/window.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <iterator>
#include <map>
#include <numeric>
#include <optional>
#include <set>
#include <utility>
#include <vector>

#include "base/auto_reset.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/logging.h"
#include "base/memory/ptr_util.h"
#include "base/no_destructor.h"
#include "base/numerics/safe_conversions.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/agent_page_area.h"
#include "browser_core/agent_session.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/agent_space_rule.h"
#include "browser_core/agent_tabs_close.h"
#include "browser_core/archive.h"
#include "browser_core/auto_archive.h"
#include "browser_core/boost_colors.h"
#include "browser_core/browser_window_stand_in.h"
#include "browser_core/closed_rule.h"
#include "browser_core/closed_windows.h"
#include "browser_core/closing_way_back.h"
#include "browser_core/dialog_keys.h"
#include "browser_core/extensions.h"
#include "browser_core/favorites.h"
#include "browser_core/focus_leaving_rule.h"
#include "browser_core/handed.h"
#include "browser_core/host.h"
#include "browser_core/idle_unload.h"
#include "browser_core/install_question.h"
#include "browser_core/mini_player.h"
#include "browser_core/native_ad_block.h"
#include "browser_core/password_offer.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/profiles.h"
#include "browser_core/script_dialog.h"
#include "browser_core/secure_connections_rule.h"
#include "browser_core/session.h"
#include "browser_core/side_panel.h"
#include "browser_core/space.h"
#include "browser_core/suggest.h"
#include "browser_core/sync.h"
#include "browser_core/sync_spaces.h"
#include "browser_core/tab.h"
#include "browser_core/tile.h"
#include "browser_core/window_frames.h"
#include "build/build_config.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/devtools/devtools_contents_resizing_strategy.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/extensions/api/side_panel/side_panel_service.h"
#include "chrome/browser/extensions/extension_action_runner.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/profiles/profiles_state.h"
#include "chrome/browser/renderer_host/chrome_navigation_ui_data.h"
#include "chrome/browser/tab_contents/tab_util.h"
#include "chrome/browser/tab_list/tab_removed_reason.h"
#include "chrome/browser/ui/browser_active_state_manager/browser_active_state_manager.h"
#include "chrome/browser/ui/browser_tabrestore.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_manager.h"
#include "chrome/browser/ui/exclusive_access/fullscreen_controller.h"
#include "chrome/browser/ui/extensions/extension_side_panel_utils.h"
#include "chrome/browser/ui/interaction/browser_elements.h"
#include "chrome/browser/ui/navigator/browser_navigator.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/navigator/browser_navigator_params_utils.h"
#include "chrome/browser/ui/tabs/public/tab_dialog_manager.h"
#include "chrome/browser/ui/tabs/public/tab_features.h"
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "chrome/browser/ui/tabs/tab_model.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/views/interaction/browser_elements_views_impl.h"
#include "chrome/common/webui_url_constants.h"
#include "components/sessions/content/session_tab_helper.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "components/sessions/core/serialized_user_agent_override.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_user_data.h"
#include "content/public/common/referrer.h"
#include "content/public/common/url_constants.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/common/extension.h"
#include "extensions/common/mojom/api_permission_id.mojom-shared.h"
#include "extensions/common/permissions/permissions_data.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/gfx/image/image_skia_rep.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/views/view.h"
#include "ui/views/view_tracker.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_delegate.h"
#include "ui/views/window/client_view.h"

#if BUILDFLAG(IS_LINUX)
#include "browser_core/platform/linux/wayland.h"
#endif

namespace browser_core {

namespace {

bool InTabStrip(content::WebContents* contents) {
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(contents);
  return tab && tab->GetBrowserWindowInterface();
}

std::map<bc_id, std::unique_ptr<Window>>& Windows() {
  static base::NoDestructor<std::map<bc_id, std::unique_ptr<Window>>> windows;
  return *windows;
}

class AgentDialogHold {
 public:
  explicit AgentDialogHold(content::WebContents* contents) {
    views::Widget* dialog = Window::TabDialog(contents);
    if (!dialog || !dialog->widget_delegate()) {
      return;
    }
    could_ = dialog->widget_delegate()->CanActivate();
    dialog->widget_delegate()->SetCanActivate(false);
    dialog_ = dialog->GetWeakPtr();
  }
  AgentDialogHold(const AgentDialogHold&) = delete;
  AgentDialogHold& operator=(const AgentDialogHold&) = delete;
  ~AgentDialogHold() {
    if (dialog_ && !dialog_->IsClosed() && dialog_->widget_delegate()) {
      dialog_->widget_delegate()->SetCanActivate(could_);
    }
  }

 private:
  base::WeakPtr<views::Widget> dialog_;
  bool could_ = true;
};

std::vector<bc_id>& Order() {
  static base::NoDestructor<std::vector<bc_id>> order;
  return *order;
}

bool ToFront(bc_id id) {
  if (!Order().empty() && Order().front() == id) {
    return false;
  }
  std::erase(Order(), id);
  Order().insert(Order().begin(), id);
  return true;
}

struct ClosedTab {
  bc_id id = 0;
  bc_id space = 0;
  base::Uuid space_node;
  size_t index = 0;
  SavedTab saved;
  bc_id split_with = 0;
  size_t split_index = 0;
  bool stacked = false;
  std::string split_layout;
  std::vector<double> split_shares;
  std::string split_name;
  std::string split_icon;
  bool little = false;
  std::string profile;
};

constexpr size_t kMaxDeletedSpaces = 25;

constexpr size_t kMaxClears = 10;

constexpr int kSplitGap = 10;

constexpr int kExpandedOther = 220;

std::vector<double> ExpandedShares(size_t count, size_t focused, int length) {
  const double span = length + kSplitGap;
  const double other = std::min<double>(kExpandedOther + kSplitGap, span / count) / span;
  std::vector<double> shares(count, other);
  shares[focused] = 1 - other * (count - 1);
  return shares;
}

std::vector<bc_id> PanesWith(bc_id tab) {
  if (const Space* space = Space::Holding(tab)) {
    return space->Panes(tab);
  }
  if (std::vector<bc_id> panes = Favorites::Panes(tab); !panes.empty()) {
    return panes;
  }
  return {tab};
}

struct SplitLook {
  bool stacked = false;
  std::vector<double> shares;
  bc_id expanded = 0;
  std::string layout;
};

SplitLook LookOf(bc_id tab) {
  if (const Space* space = Space::Holding(tab)) {
    return {space->Stacked(tab), space->Shares(tab), space->Expanded(tab), space->SplitLayout(tab)};
  }
  if (const SplitView* split = Favorites::SplitOf(tab)) {
    return {split->stacked, split->shares, split->expanded, split->layout};
  }
  return {};
}

std::set<bc_id>& DeletingSpaces() {
  static base::NoDestructor<std::set<bc_id>> deleting;
  return *deleting;
}

void ReleaseFromAgent(bc_id tab) {
  EndTabSession(tab, BC_AGENT_SESSION_RELEASED);
  handed::Left(tab);
}

std::vector<ClosedTab>& ClosedTabs() {
  static base::NoDestructor<std::vector<ClosedTab>> closed;
  return *closed;
}

std::map<bc_id, std::vector<ClosedTab>>& PrivateClosed() {
  static base::NoDestructor<std::map<bc_id, std::vector<ClosedTab>>> closed;
  return *closed;
}

std::set<bc_id>& TimerClosing() {
  static base::NoDestructor<std::set<bc_id>> closing;
  return *closing;
}

FollowedScreens& Followed() {
  static base::NoDestructor<FollowedScreens> followed;
  return *followed;
}

struct DeletedSpace {
  bc_id id = 0;
  SavedSpace saved;
  std::vector<bc_id> today;
  bc_id shown = 0;
  size_t at = 0;
};

std::vector<DeletedSpace>& DeletedSpaces() {
  static base::NoDestructor<std::vector<DeletedSpace>> deleted;
  return *deleted;
}

std::map<bc_id, GURL>& ForgottenPages() {
  static base::NoDestructor<std::map<bc_id, GURL>> forgotten;
  return *forgotten;
}

void KeepClosed(bc_id id) {
  const bool by_user = !TimerClosing().erase(id);
  Tab* tab = Tab::Get(id);
  if (auto forgotten = ForgottenPages().extract(id);
      forgotten && tab && tab->Url() == forgotten.mapped()) {
    return;
  }
  if (tab && tab->keeps_nothing()) {
    return;
  }
  Space* space = Space::Holding(id);
  if (!tab || !space || space->IsPinned(id) || space->agent()) {
    return;
  }
  SavedTab saved = tab->Save();
  if (saved.history.empty()) {
    return;
  }
  const size_t index = std::ranges::find(space->today(), id) - space->today().begin();
  if (space->off_the_record()) {
    PrivateClosed()[space->id()].push_back(
        {.id = id, .space = space->id(), .index = index, .saved = std::move(saved)});
    return;
  }
  if (space->blank()) {
    Archive(id, saved.history[saved.current].virtual_url(), tab->Title(), space->node().id,
            false, false, space->profile());
    return;
  }
  Archive(id, saved.history[saved.current].virtual_url(), tab->Title(), space->node().id,
          space->little(), by_user, space->profile());
  const std::vector<bc_id> panes = space->Panes(id);
  const size_t split_index = std::ranges::find(panes, id) - panes.begin();
  ClosedTabs().push_back({.id = id,
                          .space = space->id(),
                          .index = index,
                          .saved = std::move(saved),
                          .split_with = panes.size() < 2 ? 0 : panes[split_index == 0 ? 1 : 0],
                          .split_index = split_index,
                          .stacked = space->Stacked(id),
                          .split_layout = space->SplitLayout(id),
                          .split_shares = space->Shares(id),
                          .split_name = space->SplitName(id),
                          .split_icon = space->SplitIcon(id),
                          .little = space->little(),
                          .profile = space->profile()});
  const std::vector<bc_id> with_history = ArchiveWithHistory();
  std::erase_if(ClosedTabs(), [&with_history](const ClosedTab& closed) {
    if (!ArchiveHolds(closed.id)) {
      return true;
    }
    auto row = std::ranges::find(Archived(), closed.id, &ArchivedTab::tab);
    return row != Archived().end() && row->reopens &&
           !std::ranges::contains(with_history, closed.id);
  });
}

std::optional<ClosedTab> TakeClosed(bc_id id) {
  auto closed = std::ranges::find(ClosedTabs(), id, &ClosedTab::id);
  if (closed == ClosedTabs().end()) {
    return std::nullopt;
  }
  ClosedTab tab = std::move(*closed);
  ClosedTabs().erase(closed);
  Unarchive(id);
  return tab;
}

void RemakeSplit(Space& space, bc_id tab, const ClosedTab& closed) {
  if (!closed.split_layout.empty()) {
    space.SetSplitLayout(tab, closed.split_layout);
  }
  if (!closed.split_shares.empty()) {
    space.SetShares(tab, closed.split_shares);
  }
  if (closed.stacked) {
    space.SetStacked(tab, true);
  }
  if (!closed.split_name.empty()) {
    space.SetSplitName(tab, closed.split_name);
  }
  if (!closed.split_icon.empty()) {
    space.SetSplitIcon(tab, closed.split_icon);
  }
}

bc_id CopyToProfile(bc_id tab, const std::string& dir) {
  const Tab* from = Tab::Get(tab);
  Profile* profile = ProfileFor(dir);
  if (!from || !profile || DirOf(profile) != dir) {
    return 0;
  }
  return Tab::Restore(profile, from->Save());
}

bool OffTheRecord(const Tab* tab) {
  return tab && tab->profile() && tab->profile()->IsOffTheRecord();
}

void Seen(bc_id tab) {
  if (Tab* seen = Tab::Get(tab)) {
    seen->set_last_seen(base::Time::Now());
    seen->LeftSight();
  }
  ScheduleAutoArchive();
  ThreadTabHidden(tab);
}

void StretchOnResize(content::WebContents* contents, bool stretch) {
  stretch = stretch && !contents->IsFullscreen();
  for (content::WebContents* each :
       {contents, DevToolsWindow::GetInTabWebContents(contents, nullptr)}) {
    if (each) {
      platform::StretchOnResize(each->GetRenderWidgetHostView(), stretch);
    }
  }
}

std::map<bc_id, base::ScopedClosureRunner>& MovingPages() {
  static base::NoDestructor<std::map<bc_id, base::ScopedClosureRunner>> moving;
  return *moving;
}

void HoldWhileMoving(content::WebContents* contents) {
  if (!contents || MovingPages().contains(Tab::IdOf(contents))) {
    return;
  }
  MovingPages().emplace(Tab::IdOf(contents),
                        contents->IncrementCapturerCount(gfx::Size(), false,
                                                         false,
                                                         false));
}

base::TimeTicks g_handover_click;
bc_id g_adopted = 0;
gfx::Size g_left_size;
gfx::Size g_last_agent_page_size;

std::string Handing(bc_id window, bc_id tab) {
  return base::StrCat(
      {"window ", base::NumberToString(window), ", tab ", base::NumberToString(tab)});
}

secure_connections_rule::Started g_started;

class HeldLoad : public content::WebContentsUserData<HeldLoad> {
 public:
  static void Start(content::WebContents* contents) {
    const Begun begun = contents ? Begin(contents) : Begun();
    secure_connections_rule::Keep(g_started, begun.tab, begun.load);
  }

 private:
  friend class content::WebContentsUserData<HeldLoad>;

  struct Begun {
    bc_id tab = 0;
    int64_t load = 0;
  };

  static Begun Begin(content::WebContents* contents) {
    HeldLoad* held = FromWebContents(contents);
    if (!held) {
      return {};
    }
    const bc_id space_id = held->space_;
    content::NavigationController::LoadURLParams load = std::move(held->load_);
    const bool https_default = held->https_default_;
    const bool no_https_upgrade = held->no_https_upgrade_;
    const bool from_sync = held->from_sync_;
    contents->RemoveUserData(UserDataKey());
    Space* space = Space::FromId(space_id);
    if (!space) {
      return {};
    }
    const bc_id tab = Tab::IdOf(contents);
    if (!Space::Holding(tab)) {
      space->Expect(tab);
    }
    if (load.frame_tree_node_id.is_null()) {
      std::unique_ptr<ChromeNavigationUIData> ui_data =
          ChromeNavigationUIData::CreateForMainFrameNavigation(contents, https_default,
                                                               no_https_upgrade);
      ui_data->set_navigation_initiated_from_sync(from_sync);
      load.navigation_ui_data = std::move(ui_data);
    }
    const base::WeakPtr<content::NavigationHandle> started =
        contents->GetController().LoadURLWithParams(load);
    return {.tab = tab, .load = started ? started->GetNavigationId() : 0};
  }

  HeldLoad(content::WebContents* contents, bc_id space, NavigateParams& params)
      : content::WebContentsUserData<HeldLoad>(*contents),
        space_(space),
        load_(LoadURLParamsFromNavigateParams(&params)),
        https_default_(params.is_using_https_as_default_scheme),
        no_https_upgrade_(params.url_typed_with_http_scheme ||
                          params.captive_portal_window_type !=
                              captive_portal::CaptivePortalWindowType::kNone),
        from_sync_(params.navigation_initiated_from_sync) {}

  const bc_id space_;
  content::NavigationController::LoadURLParams load_;
  const bool https_default_;
  const bool no_https_upgrade_;
  const bool from_sync_;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(HeldLoad);

void MakeHeldBy(Space& space, NavigateParams& params) {
  Profile* profile = params.browser->GetProfile();
  scoped_refptr<content::SiteInstance> site =
      params.opener ? scoped_refptr<content::SiteInstance>(params.opener->GetSiteInstance())
                    : tab_util::GetSiteInstanceForNewTab(profile, params.url);
  content::WebContents::CreateParams create(profile, std::move(site));
  create.main_frame_name = params.frame_name;
  if (params.opener) {
    create.opener_id = params.opener->GetGlobalId();
  }
  create.opened_by_another_window = params.opened_by_another_window;
  create.initially_hidden = params.disposition == WindowOpenDisposition::kNewBackgroundTab;
#if defined(USE_AURA)
  if (params.browser->GetWindow() && params.browser->GetWindow()->GetNativeWindow()) {
    create.context = params.browser->GetWindow()->GetNativeWindow();
  }
#endif
  std::unique_ptr<content::WebContents> made = content::WebContents::Create(create);
  HeldLoad::CreateForWebContents(made.get(), space.id(), params);
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<content::WebContents> contents) {
                       Window::GiveAgentPageItsSize(contents.get());
                       HeldLoad::Start(contents.get());
                     },
                     made->GetWeakPtr()));
  params.contents_to_insert = std::move(made);
}

bc_id MadeFor(bc_id tab, bc_id source) {
  Space* space = Space::Holding(tab);
  Space* sources = !space && source ? Space::Holding(source) : nullptr;
  if (sources && sources->agent()) {
    sources->Expect(tab);
    space = sources;
  }
  return space ? space->id() : 0;
}

ClosingWayBack& UserClosing() {
  static base::NoDestructor<ClosingWayBack> closing;
  return *closing;
}

}

void HandoverClicked() {
  g_handover_click = base::TimeTicks::Now();
}

std::optional<base::TimeDelta> SinceHandoverClicked(base::TimeTicks at) {
  const base::TimeDelta since = at - g_handover_click;
  if (g_handover_click.is_null() || at.is_null() || since > base::Seconds(3)) {
    return std::nullopt;
  }
  return since;
}

void LogHandover(const char* stage, const std::string& detail) {
  const std::optional<base::TimeDelta> since = SinceHandoverClicked(base::TimeTicks::Now());
  if (!since) {
    return;
  }
  fprintf(stderr, "browser: handover %s +%.1f ms (%s)\n", stage, since->InMillisecondsF(),
          detail.c_str());
}

class Window::ClientView : public views::ClientView {
 public:
  ClientView(views::Widget* widget, views::View* contents, base::WeakPtr<Window> window)
      : views::ClientView(widget, contents), window_(std::move(window)) {}

  views::CloseRequestResult OnWindowCloseRequested() override {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Window::Close, window_));
    return views::CloseRequestResult::kCannotClose;
  }

 private:
  base::WeakPtr<Window> window_;
};

Window* Window::Open(const gfx::Rect& bounds, void* ui_view, bool behind) {
  if (browser_shutdown::IsTryingToQuit()) {
    return nullptr;
  }
  const bc_id id = NewId();
  Window* window = new Window(id, bounds, ui_view, behind);
  Windows()[id] = base::WrapUnique(window);
  if (behind) {
    Order().push_back(id);
  } else {
    ToFront(id);
  }
  return window;
}

Window* Window::OpenOwn(const gfx::Rect& bounds, void* ui_view, Profile* profile, Space::Own own) {
  Window* window = Open(bounds, ui_view);
  if (!window) {
    return nullptr;
  }
  window->own_space_ = true;
  if (own == Space::Own::kLittle) {
    platform::SetLittle(window->widget_.get(), true);
  }
  if (own == Space::Own::kPrivate) {
    window->off_the_record_ = true;
    window->BrowserFor(StartPrivateSession(profile));
  }
  window->ShowSpace(Space::CreateOwn(DirOf(profile), own)->id(), false);
  return window;
}

Window* Window::FromId(bc_id id) {
  auto it = Windows().find(id);
  return it == Windows().end() ? nullptr : it->second.get();
}

std::vector<Window*> Window::All() {
  std::vector<Window*> all;
  for (bc_id id : Order()) {
    if (Window* window = FromId(id)) {
      all.push_back(window);
    }
  }
  return all;
}

Window* Window::ForBrowser(const BrowserWindowInterface* browser) {
  for (auto& [id, window] : Windows()) {
    for (auto& [profile, held] : window->browsers_) {
      if (held.browser == browser) {
        return window.get();
      }
    }
  }
  return nullptr;
}

void Window::CloseAll() {
  while (!Windows().empty()) {
    Windows().begin()->second->Destroy();
  }
}

Window* Window::Showing(bc_id tab) {
  for (auto& [id, window] : Windows()) {
    if (std::ranges::contains(window->panes_, tab)) {
      return window.get();
    }
  }
  return nullptr;
}

void Window::GiveAgentPageItsSize(content::WebContents* contents) {
  content::RenderWidgetHostView* view = contents ? contents->GetRenderWidgetHostView() : nullptr;
  if (!contents || (view && view->IsShowing() && Showing(Tab::IdOf(contents)))) {
    return;
  }
  std::vector<Window*> windows;
  std::vector<gfx::Size> front_to_back;
  for (bc_id id : Order()) {
    if (Window* window = FromId(id); window && !window->own_space_) {
      windows.push_back(window);
      front_to_back.push_back(window->AgentPageSize());
    }
  }
  const AgentPagePlace place = PlaceAgentPage(front_to_back, g_last_agent_page_size);
  if (place.window) {
    platform::GiveAgentPageScreenOf(contents, windows[*place.window]->widget_.get());
    Followed().Follow(Tab::IdOf(contents));
  } else if (Followed().Unfollow(Tab::IdOf(contents))) {
    platform::GiveAgentPageScreenOf(contents, nullptr);
  }
  if (place.area.IsEmpty()) {
    return;
  }
  if (tiles::Holds(Tab::IdOf(contents))) {
    platform::ResizeTilePage(contents, place.area);
  } else {
    contents->Resize(gfx::Rect(place.area));
  }
}

void Window::GiveAgentPagesTheirSize() {
  for (Tab* tab : Tab::All()) {
    content::WebContents* contents = tab->web_contents();
    if (contents && IsAgentTab(contents)) {
      GiveAgentPageItsSize(contents);
    }
  }
}

void Window::SetAgentPageSize(const gfx::Size& size) {
  if (agent_page_size_ == size) {
    return;
  }
  agent_page_size_ = size;
  GiveAgentPagesTheirSize();
}

void AgentPagesSpacesChanged() {
  for (bc_id tab : Followed().Left([](bc_id tab) { return AgentSpaceOf(tab) != nullptr; })) {
    platform::GiveAgentPageScreenOf(Tab::FromId(tab), nullptr);
  }
}

Window* Window::Front() {
  return Order().empty() ? nullptr : FromId(Order().front());
}

Window* Window::MiniPlayerTookKeyboard() {
  Window* from = Front();
  if (from && from->left_) {
    from = nullptr;
  }
  for (auto& [id, window] : Windows()) {
    window->left_ = false;
  }
  return from;
}

void Window::PageViewChanged(bc_id tab) {
  for (Window* window : All()) {
    if (std::ranges::contains(window->panes_, tab)) {
      window->LayOutPage();
      if (window->selected_ == tab) {
        window->FocusPageSoon();
      }
    }
  }
}

Window* Window::Picturing(bc_id tab) {
  for (Window* window : All()) {
    if (!window->let_go_ || window->closing_ || !window->selected_) {
      continue;
    }
    if (std::ranges::contains(PanesWith(window->selected_), tab)) {
      return window;
    }
  }
  return nullptr;
}

void Window::HoldPictured() {
  for (bc_id pane : panes_) {
    if (Picturing(pane)) {
      HoldWhileMoving(Tab::FromId(pane));
    }
  }
}

void Window::AdoptFreedPages() {
  if (!browser_shutdown::IsTryingToQuit()) {
    for (Window* window : All()) {
      if (Picturing(window->selected_) == window && !Showing(window->selected_)) {
        window->Select(window->selected_);
      }
    }
  }
  std::map<bc_id, base::ScopedClosureRunner> moved;
  moved.swap(MovingPages());
}

Window* Window::Holding(bc_id tab) {
  const Tab* held = Tab::Get(tab);
  if (!held) {
    return nullptr;
  }
  if (content::WebContents* contents = held->web_contents()) {
    tabs::TabInterface* in = tabs::TabInterface::MaybeGetFromContents(contents);
    return in ? ForBrowser(in->GetBrowserWindowInterface()) : nullptr;
  }
  const Space* space = Space::Holding(tab);
  const bool private_session = space && space->private_session();
  for (Window* window : All()) {
    const Space* shown = private_session ? Space::FromId(window->space_) : nullptr;
    if (private_session && !window->closing_ && window->off_the_record_ && shown &&
        shown->profile() == space->profile()) {
      return window;
    }
    if (private_session || window->closing_ || window->off_the_record_ != OffTheRecord(held) ||
        window->own_space_ != (space && space->own())) {
      continue;
    }
    if (!window->own_space_ || space->id() == window->space_) {
      return window;
    }
  }
  return nullptr;
}

content::WebContents* Window::PageOf(bc_id tab) {
  Tab* held = Tab::Get(tab);
  if (!held || held->web_contents()) {
    return held ? held->web_contents() : nullptr;
  }
  Window* window = Holding(tab);
  return window ? held->Wake(*window) : nullptr;
}

void Window::PanesChanged() {
  for (Window* window : All()) {
    if (window->let_go_) {
      continue;
    }
    const bc_id selected = window->selected_;
    if (!selected) {
      continue;
    }
    const SplitLook look = LookOf(selected);
    if (PanesWith(selected) != window->panes_) {
      window->Select(selected);
    } else if (look.stacked != window->stacked_ || look.expanded != window->expanded_ ||
               look.layout != window->split_layout_ ||
               (!window->expanded_ && look.shares != window->shares_)) {
      window->LayOutPage();
    }
  }
}

bool Window::SplitTogether(content::WebContents* contents, content::WebContents* other) {
  const Tab* tab = Tab::FromWebContents(contents);
  const Tab* with = Tab::FromWebContents(other);
  return tab && with && tab != with && std::ranges::contains(PanesWith(tab->id()), with->id());
}

void Window::LayOutShowing(bc_id tab) {
  for (auto& [id, window] : Windows()) {
    if (std::ranges::contains(window->panes_, tab)) {
      window->LayOutPage();
    }
  }
}

void Window::PageCommittedInNewView(bc_id tab) {
  for (Window* window : All()) {
    if (window->selected_ == tab) {
      window->FocusPageSoon();
    }
  }
}

void Window::OnPageClicked(bc_id tab) {
  for (auto& [id, window] : Windows()) {
    if (window->selected_ != tab && std::ranges::contains(window->panes_, tab)) {
      window->Select(tab);
      content::WebContents* pressed = Tab::FromId(tab);
      if (pressed && window->widget_ && window->widget_->IsActive() &&
          platform::KeyboardForPage(window->widget_.get())) {
        Tab::FocusPage(pressed);
      }
    }
  }
}

void Window::PagePressed(content::WebContents* contents) {
  if (!Host().tab_page_pressed || !IsAgentTab(contents)) {
    return;
  }
  const bc_id tab = Tab::IdOf(contents);
  if (Showing(tab)) {
    Host().tab_page_pressed(Host().context, tab);
  }
}

void Window::DialogPressed(views::Widget* window, views::Widget* dialog) {
  for (auto& [id, each] : Windows()) {
    if (each->widget() != window) {
      continue;
    }
    for (bc_id tab : each->panes_) {
      content::WebContents* contents = Tab::FromId(tab);
      if (!IsAgentTab(contents)) {
        continue;
      }
      tabs::TabDialogManager* dialogs = DialogsOf(contents);
      if (dialogs && dialogs->IsDialogManaged(dialog)) {
        PagePressed(contents);
        return;
      }
    }
    return;
  }
}

tabs::TabDialogManager* Window::DialogsOf(content::WebContents* contents) {
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  tabs::TabFeatures* features = tab ? tab->GetTabFeatures() : nullptr;
  return features ? features->tab_dialog_manager() : nullptr;
}

views::Widget* Window::TabDialog(content::WebContents* contents) {
  tabs::TabDialogManager* dialogs = DialogsOf(contents);
  if (!dialogs) {
    return nullptr;
  }
  for (const auto& [id, window] : Windows()) {
    views::Widget* parent = window->widget();
    if (!parent) {
      continue;
    }
    for (views::Widget* child : views::Widget::GetAllChildWidgets(parent->GetNativeView())) {
      if (dialogs->IsDialogManaged(child)) {
        return child;
      }
    }
  }
  return nullptr;
}

bool Window::ActivateContents(content::WebContents* contents) {
  const bc_id tab = Tab::IdOf(contents);
  if (tiles::Holds(tab)) {
    fprintf(stderr, "browser: tile %llu refused focus (page)\n",
            static_cast<unsigned long long>(tab));
    return false;
  }
  if (IsAgentTab(contents)) {
    fprintf(stderr, "browser: agent's tab %llu refused focus (page)\n",
            static_cast<unsigned long long>(tab));
    return false;
  }
  if (Window* window = tab ? Holding(tab) : nullptr; window && window->selected_ != tab) {
    window->Select(tab);
  }
  return true;
}

bool Window::CanDockDevTools(BrowserWindowInterface* browser) {
  return ForBrowser(browser);
}

void Window::UpdateDevTools(BrowserWindowInterface* browser, content::WebContents* inspected) {
  Window* window = ForBrowser(browser);
  if (window && std::ranges::contains(window->panes_, Tab::IdOf(inspected))) {
    window->LayOutPage();
    window->FocusPageSoon();
  }
}

void Window::ShowDevTools(BrowserWindowInterface* browser, content::WebContents* inspected) {
  Window* window = ForBrowser(browser);
  content::WebContents* devtools = DevToolsWindow::GetInTabWebContents(inspected, nullptr);
  if (!window || !devtools) {
    return;
  }
  window->devtools_to_show_ = devtools->GetWeakPtr();
  UpdateDevTools(browser, inspected);
}

void Window::TrimPageMenu(BrowserWindowInterface* browser, ui::SimpleMenuModel& menu) {
  if (!ForBrowser(browser)) {
    return;
  }
  static constexpr int kTrimmed[] = {
      IDC_CONTENT_CONTEXT_SEARCHLENSFORIMAGE,
      IDC_CONTENT_CONTEXT_SEARCHLENSFORVIDEOFRAME,
      IDC_CONTENT_CONTEXT_LENS_REGION_SEARCH,
      IDC_CONTENT_CONTEXT_WEB_REGION_SEARCH,
      IDC_CONTENT_CONTEXT_LENS_OVERLAY,
      IDC_CONTENT_CONTEXT_OPEN_IN_READING_MODE,
      IDC_CONTENT_CONTEXT_LISTEN_TO_THIS_PAGE,
      IDC_CONTENT_CONTEXT_GENERATE_QR_CODE,
      IDC_SEND_TAB_TO_SELF,
      IDC_CONTENT_CONTEXT_SHARING_SUBMENU,
      IDC_CONTENT_CONTEXT_COPYLINKTEXT,
      IDC_CONTENT_CONTEXT_ADD_LINK_TO_READING_LIST,
      IDC_CONTENT_CONTEXT_SAVE_TO_MEMORY_BANKS,
      IDC_CONTENT_CONTEXT_GLIC,
      IDC_CONTENT_CONTEXT_GLICSHAREIMAGE,
      IDC_CONTENT_CONTEXT_RELOAD_GLIC,
      IDC_CONTENT_CONTEXT_ARCHIVE_GLIC,
      IDC_CONTENT_CONTEXT_TRANSLATE,
      IDC_CONTENT_CONTEXT_PARTIAL_TRANSLATE,
  };
  for (int id : kTrimmed) {
    if (std::optional<size_t> index = menu.GetIndexOfCommandId(id)) {
      menu.RemoveItemAt(*index);
    }
  }
  for (size_t i = 0; i < menu.GetItemCount();) {
    if (menu.GetTypeAt(i) == ui::MenuModel::TYPE_SEPARATOR &&
        (i == 0 || menu.GetTypeAt(i - 1) == ui::MenuModel::TYPE_SEPARATOR)) {
      menu.RemoveItemAt(i);
    } else {
      ++i;
    }
  }
}

Window* Window::ForUnplaced(const NavigateParams& params) {
  if (params.browser || params.source_contents || params.contents_to_insert) {
    return nullptr;
  }
  switch (params.disposition) {
    case WindowOpenDisposition::kNewForegroundTab:
    case WindowOpenDisposition::kNewBackgroundTab:
    case WindowOpenDisposition::kNewWindow:
    case WindowOpenDisposition::kNewPopup:
      break;
    default:
      return nullptr;
  }
  Profile* profile = params.initiating_profile;
  if (!profile || profile->IsOffTheRecord()) {
    return nullptr;
  }
  const std::string dir = DirOf(profile);
  for (Window* window : All()) {
    const Space* shown = Space::FromId(window->space_);
    if (!window->closing_ && !window->off_the_record_ && !window->own_space_ && shown &&
        !shown->agent() && shown->profile() == dir) {
      return window;
    }
  }
  return nullptr;
}

void Window::AdjustNavigate(NavigateParams& params) {
  if (Window* front = ForUnplaced(params)) {
    if (BrowserWindowInterface* browser = front->BrowserFor(params.initiating_profile)) {
      params.browser = browser;
    }
  }
  Window* window = params.browser ? ForBrowser(params.browser) : nullptr;
  if (!window) {
    return;
  }
  window->popup_.reset();
  window->popup_placed_ = false;
  if (params.started_from_context_menu &&
      (params.disposition == WindowOpenDisposition::kNewWindow ||
       params.disposition == WindowOpenDisposition::kOffTheRecord)) {
    Profile* profile = params.browser->GetProfile();
    const bool private_window = profile->IsOffTheRecord() ||
                                params.disposition == WindowOpenDisposition::kOffTheRecord;
    params.disposition = WindowOpenDisposition::kIgnoreAction;
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE,
        base::BindOnce(
            [](base::WeakPtr<Window> window, const std::string& url, bc_id profile_id,
               bool in_private) {
              if (window && Host().window_open_link) {
                Host().window_open_link(Host().context, window->id(), url.c_str(), profile_id,
                                        in_private);
              }
            },
            window->weak_factory_.GetWeakPtr(), params.url.spec(),
            ProfileId(DirOf(profile->GetOriginalProfile())), private_window));
    return;
  }
  Tab* source = params.source_contents ? Tab::FromWebContents(params.source_contents) : nullptr;
#if BUILDFLAG(IS_LINUX)
  if (source && params.disposition == WindowOpenDisposition::kNewWindow &&
      !params.started_from_context_menu && params.user_gesture && !params.contents_to_insert &&
      !params.post_data && source->last_press_held_alt()) {
    params.disposition = WindowOpenDisposition::kNewSplitView;
  }
#endif
  const bc_id source_id = source ? Tab::IdOf(params.source_contents) : 0;
  const Space* source_space = source ? Space::Holding(source_id) : nullptr;
  const bool for_agent = source_space && source_space->agent() && !Showing(source_id);
  if (source && params.contents_to_insert) {
    HoldPopup(params.contents_to_insert.get(), params.source_contents, params.url,
              params.disposition == WindowOpenDisposition::kNewForegroundTab ||
                  params.disposition == WindowOpenDisposition::kNewPopup,
              source_space && source_space->agent());
  }
  window->agent_opener_ = 0;
  window->agents_source_ = 0;
  if (for_agent && (params.disposition == WindowOpenDisposition::kNewForegroundTab ||
                    params.disposition == WindowOpenDisposition::kNewBackgroundTab ||
                    params.disposition == WindowOpenDisposition::kNewPopup ||
                    params.disposition == WindowOpenDisposition::kNewWindow ||
                    params.disposition == WindowOpenDisposition::kNewSplitView)) {
    params.disposition = WindowOpenDisposition::kNewBackgroundTab;
    params.window_action = NavigateParams::WindowAction::kNoAction;
    window->agent_opener_ = source_id;
    window->ForgetNextTabsOpenerSoon();
    if (params.contents_to_insert) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(
                         [](base::WeakPtr<content::WebContents> contents) {
                           Window::GiveAgentPageItsSize(contents.get());
                         },
                         params.contents_to_insert->GetWeakPtr()));
    }
  }
  Profile* clicked_in = params.browser->GetProfile();
  const bool little_click = source &&
                            params.disposition == WindowOpenDisposition::kNewSplitView &&
                            source->last_press_held_command() &&
                            !params.started_from_context_menu && !clicked_in->IsOffTheRecord();
  if (little_click && !UserSettings().little_windows) {
    params.disposition = WindowOpenDisposition::kNewBackgroundTab;
  } else if (little_click && Host().window_open_little) {
    params.disposition = WindowOpenDisposition::kIgnoreAction;
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](base::WeakPtr<Window> window, const std::string& url, bc_id profile_id) {
                         if (window && Host().window_open_little) {
                           Host().window_open_little(Host().context, window->id(), url.c_str(),
                                                     profile_id);
                         }
                       },
                       window->weak_factory_.GetWeakPtr(), params.url.spec(),
                       ProfileId(DirOf(clicked_in))));
    return;
  }
  if (source && params.disposition == WindowOpenDisposition::kNewWindow &&
      !params.started_from_context_menu && params.user_gesture && !params.contents_to_insert &&
      !params.post_data && params.url.SchemeIsHTTPOrHTTPS() && Host().tab_link_to_preview &&
      !RefusesInAgentSpace(agent_space_rule::Ask::kLinkPreview, params.source_contents)) {
    const gfx::PointF click = source->last_click();
    if (Host().tab_link_to_preview(Host().context, Tab::IdOf(params.source_contents),
                                   params.url.spec().c_str(), click.x(), click.y())) {
      source->link_preview_ask().Keep(params.url.spec());
      params.disposition = WindowOpenDisposition::kIgnoreAction;
      return;
    }
  }
  const bool split = source && params.disposition == WindowOpenDisposition::kNewSplitView;
  window->split_with_ = split ? Tab::IdOf(params.source_contents) : 0;
  if (source && params.disposition == WindowOpenDisposition::kNewPopup) {
    const blink::mojom::WindowFeatures& features = params.window_features;
    const gfx::Rect& asked = features.bounds;
    window->popup_ = bc_rect{
        static_cast<double>(asked.x()), static_cast<double>(asked.y()),
        features.has_width ? static_cast<double>(asked.width()) : 0.,
        features.has_height ? static_cast<double>(asked.height()) : 0.};
    window->popup_placed_ = features.has_x && features.has_y;
  }
  if (split || params.disposition == WindowOpenDisposition::kNewPopup ||
      params.disposition == WindowOpenDisposition::kNewWindow) {
    params.disposition = WindowOpenDisposition::kNewForegroundTab;
  }
  if (params.url.SchemeIs(content::kChromeUIScheme) &&
      params.url.host() == chrome::kChromeUIDownloadsHost) {
    params.disposition = WindowOpenDisposition::kIgnoreAction;
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](base::WeakPtr<Window> window) {
                         if (window && Host().window_show_downloads) {
                           Host().window_show_downloads(Host().context, window->id());
                         }
                       },
                       window->weak_factory_.GetWeakPtr()));
  }
  if (source_space && source_space->agent() && !params.contents_to_insert &&
      (params.disposition == WindowOpenDisposition::kNewForegroundTab ||
       params.disposition == WindowOpenDisposition::kNewBackgroundTab)) {
    if (!params.url.is_empty() && !params.url.SchemeIs(url::kAboutScheme) &&
        !params.url.SchemeIs(content::kChromeUIScheme)) {
      MakeHeldBy(*Space::Holding(source_id), params);
    } else {
      window->agents_source_ = source_id;
      window->ForgetNextTabsOpenerSoon();
    }
  }
}

void Window::ForgetNextTabsOpenerSoon() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Window::ForgetNextTabsOpener, weak_factory_.GetWeakPtr()));
}

void Window::ForgetNextTabsOpener() {
  agent_opener_ = 0;
  agents_source_ = 0;
}

void Window::OnTabClosing(bc_id tab) {
  Space* space = Space::Holding(tab);
  const bc_id next =
      UserClosing().Closed(tab, space ? space->NextAfterLeaving(tab, &Tab::Loaded) : 0);
  if (!space && !Favorites::Has(tab)) {
    return;
  }
  const auto regular_closing = [](const auto& entry) {
    return entry.second->closing_ && !entry.second->own_space_;
  };
  if (!(space && space->own()) &&
      (browser_shutdown::IsTryingToQuit() || std::ranges::any_of(Windows(), regular_closing))) {
    KeepSession();
  }
  bc_id beside = 0;
  if (!space) {
    const std::vector<bc_id> panes = Favorites::Panes(tab);
    const auto at = std::ranges::find(panes, tab);
    auto right = std::find_if(at == panes.end() ? at : at + 1, panes.end(), &Tab::Loaded);
    auto left = std::find_if(std::make_reverse_iterator(at), panes.rend(), &Tab::Loaded);
    beside = right != panes.end() ? *right : left != panes.rend() ? *left : 0;
  }
  if (space) {
    space->Remove(tab);
  } else {
    Favorites::Remove(tab);
  }
  for (Window* window : All()) {
    auto remembered =
        space ? window->selected_in_space_.find(space->id()) : window->selected_in_space_.end();
    if (remembered != window->selected_in_space_.end() && remembered->second == tab) {
      if (next) {
        remembered->second = next;
      } else {
        window->selected_in_space_.erase(remembered);
      }
    }
    if (window->selected_ == tab) {
      window->selected_ = 0;
      Space* shown = space || beside ? nullptr : Space::FromId(window->space_);
      window->next_after_closing_ = beside ? beside
                                    : shown ? shown->NextAfterLeaving(tab, &Tab::Loaded)
                                            : next;
#if BUILDFLAG(IS_LINUX)
      views::Widget* widget = window->widget_.get();
      if (!window->closing_ && widget->IsActive() && platform::KeyboardForPage(widget)) {
        platform::UITakesKeyboard(widget, true);
      }
#endif
      window->selecting_after_closing_ = true;
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(&Window::SelectAfterClosing, window->weak_factory_.GetWeakPtr()));
    } else if (!window->selected_ && window->next_after_closing_ == tab) {
      window->next_after_closing_ = next;
    }
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Window::PanesChanged));
  if (space && space->pinned().empty() && space->today().empty() &&
      DeletingSpaces().contains(space->id())) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](bc_id id) {
                         Space* deleting = Space::FromId(id);
                         if (deleting && deleting->pinned().empty() &&
                             deleting->today().empty() && DeletingSpaces().erase(id)) {
                           Favorites::SpaceDeleting(id);
                           Space::Delete(id);
                         }
                       },
                       space->id()));
  }
}

void Window::Unload(bc_id tab, bool split) {
  Space* space = Space::Holding(tab);
  if ((space ? !space->IsPinned(tab) : !Favorites::Has(tab)) || !Tab::Get(tab)) {
    return;
  }
  const std::vector<bc_id> going = split ? PanesWith(tab) : std::vector<bc_id>{tab};
  std::map<bc_id, GURL> pinned_urls;
  for (bc_id each : going) {
    pinned_urls[each] = space ? space->PinnedUrl(each) : Favorites::Url(each);
  }
  const auto staying = [&going](bc_id other) {
    return !std::ranges::contains(going, other) && Tab::Loaded(other);
  };
  const bc_id next = space ? space->NextAfterLeaving(tab, staying) : 0;
  if (space && !split) {
    space->Separate(tab);
  } else if (!split) {
    Favorites::Separate(tab);
  }
  for (Window* window : All()) {
    if (std::ranges::contains(going, window->selected_)) {
      Space* shown = space ? nullptr : Space::FromId(window->space_);
      if (const bc_id its_next = shown ? shown->NextAfterLeaving(tab, staying) : next) {
        window->Pick(its_next);
      } else {
        window->ShowNothing();
      }
    }
    std::erase_if(window->selected_in_space_, [&going](const auto& entry) {
      return std::ranges::contains(going, entry.second);
    });
  }
  PanesChanged();
  for (bc_id each : going) {
    Tab* unloading = Tab::Get(each);
    if (!unloading) {
      continue;
    }
    // Closing puts a pinned tab or favourite back at its address, as Arc does,
    // so it wakes there with no wander behind it.
    const GURL pinned = pinned_urls.contains(each) ? pinned_urls[each] : GURL();
    unloading->Unload(base::BindOnce(
        [](bc_id id, GURL pinned) {
          if (Tab* tab = Tab::Get(id)) {
            tab->ResetUnloadedTo(pinned);
          }
        },
        each, pinned));
  }
}

void Window::MoveToFavorites(bc_id tab, size_t index) {
  if (Favorites::Has(tab)) {
    Favorites::Move(tab, index);
    return;
  }
  Tab* moving = Tab::Get(tab);
  Space* space = Space::Holding(tab);
  if (!moving || !space || space->own() || space->off_the_record()) {
    return;
  }
  if (space->agent() && Favorites::scope() == BC_FAVORITES_SPACE) {
    return;
  }
  Favorites::Add(tab, space->IsPinned(tab) ? space->PinnedUrl(tab) : moving->Url(), index,
                 space->id());
  space->Remove(tab);
  if (space->agent()) {
    ReleaseFromAgent(tab);
    tiles::End(tab);
    TrackExtensionScriptsAsItsSpaceSays(tab);
  }
  PanesChanged();
  moving->StateChanged();
}

void Window::MoveSplitToFavorites(bc_id tab, size_t index) {
  if (Favorites::Has(tab)) {
    Favorites::Move(tab, index);
    return;
  }
  Space* space = Space::Holding(tab);
  const std::vector<bc_id> panes = space ? space->Panes(tab) : std::vector<bc_id>();
  if (panes.size() < 2) {
    MoveToFavorites(tab, index);
    return;
  }
  if (space->own() || space->off_the_record() ||
      (space->agent() && Favorites::scope() == BC_FAVORITES_SPACE) ||
      std::ranges::any_of(panes, [](bc_id pane) { return !Tab::Get(pane); })) {
    return;
  }
  SplitView split{.tabs = panes,
                  .stacked = space->Stacked(tab),
                  .shares = space->Shares(tab),
                  .expanded = space->Expanded(tab),
                  .name = space->SplitName(tab),
                  .icon = space->SplitIcon(tab),
                  .focused = tab,
                  .layout = space->SplitLayout(tab)};
  for (Window* window : All()) {
    if (std::ranges::contains(panes, window->selected_)) {
      split.focused = window->selected_;
      break;
    }
  }
  std::vector<GURL> urls;
  for (bc_id pane : panes) {
    urls.push_back(space->IsPinned(pane) ? space->PinnedUrl(pane) : Tab::Get(pane)->Url());
  }
  Favorites::AddSplit(std::move(split), urls, index, space->id());
  for (bc_id pane : panes) {
    space->Remove(pane);
    if (space->agent()) {
      ReleaseFromAgent(pane);
      tiles::End(pane);
      TrackExtensionScriptsAsItsSpaceSays(pane);
    }
  }
  PanesChanged();
  for (bc_id pane : panes) {
    Tab::Get(pane)->StateChanged();
  }
}

bc_id Window::GiveFavorite(bc_id tab, bc_id space) {
  Tab* giving = Tab::Get(tab);
  Space* to = Space::FromId(space);
  if (!giving || !to || !to->agent() || DeletingSpaces().contains(space) ||
      Favorites::Panes(tab).size() != 1 || Favorites::ProfileOf(tab) != to->profile()) {
    return 0;
  }
  const bc_id keeper = Favorites::StandIn(tab);
  if (!keeper) {
    return 0;
  }
  for (Window* window : All()) {
    if (window->selected_ == tab) {
      const Space* shown = Space::FromId(window->space_);
      if (const bc_id next = shown ? shown->NextAfterLeaving(tab, &Tab::Loaded) : 0) {
        window->Pick(next);
      } else {
        window->ShowNothing();
      }
    }
    std::erase_if(window->selected_in_space_,
                  [tab](const auto& entry) { return entry.second == tab; });
  }
  giving->SetPageMayClose(false);
  to->AddAt(tab, 0);
  if (!Favorites::Replace(tab, keeper)) {
    to->Remove(tab);
    CloseTab(keeper, true);
    return 0;
  }
  TrackExtensionScriptsAsItsSpaceSays(tab);
  PanesChanged();
  giving->StateChanged();
  return keeper;
}

bool Window::ReturnFavorite(bc_id tab, bc_id keeper) {
  Tab* returning = Tab::Get(tab);
  Space* in = Space::Holding(tab);
  if (!returning || !in || !in->agent()) {
    return false;
  }
  const bc_id next = in->NextAfterLeaving(tab, &Tab::Loaded);
  if (!Favorites::Replace(keeper, tab)) {
    return false;
  }
  in->Remove(tab);
  EndTabSession(tab, BC_AGENT_SESSION_RELEASED);
  handed::Left(tab);
  FollowMove(tab, tab, in->id(), 0, next, false);
  tiles::End(tab);
  CloseTab(keeper, true);
  TrackExtensionScriptsAsItsSpaceSays(tab);
  PanesChanged();
  returning->StateChanged();
  return true;
}

void Window::Unfavorite(bc_id tab, bool pinned, bc_id folder, size_t index) {
  Window* window = Holding(tab);
  Space* shown = window ? Space::FromId(window->space_) : nullptr;
  if (!shown || shown->agent() || shown->own() || !Favorites::ShownIn(tab, *shown)) {
    return;
  }
  const std::vector<bc_id> panes = Favorites::Panes(tab);
  const SplitView* split = Favorites::SplitOf(tab);
  const SplitView look = split ? *split : SplitView();
  std::vector<GURL> urls;
  for (bc_id pane : panes) {
    urls.push_back(Favorites::Url(pane));
  }
  for (bc_id pane : panes) {
    Favorites::Unfavorite(pane);
  }
  const bool into_today_folder = !pinned && shown->IsTodayFolder(folder);
  for (size_t i = 0; i < panes.size(); ++i) {
    const bc_id pane = panes[i];
    if (pinned) {
      shown->AddPinned(pane, folder, index, urls[i]);
    } else {
      shown->AddAt(pane, into_today_folder ? 0 : index);
    }
    if (i > 0) {
      shown->Split(pane, panes[i - 1], urls[i], false);
    }
  }
  if (panes.size() > 1) {
    shown->SetStacked(tab, look.stacked);
    shown->SetSplitLayout(tab, look.layout);
    shown->SetShares(tab, look.shares);
    if (look.expanded) {
      shown->SetExpanded(look.expanded, true);
    }
    shown->SetSplitName(tab, look.name);
    shown->SetSplitIcon(tab, look.icon);
  }
  if (into_today_folder) {
    shown->Move(tab, false, folder, index, [](bc_id) { return GURL(); });
  }
  for (bc_id pane : panes) {
    if (Tab* moving = Tab::Get(pane)) {
      moving->set_last_seen(base::Time::Now());
      moving->StateChanged();
    }
  }
  PanesChanged();
}

void Window::SetSpaceProfile(bc_id space, const std::string& profile) {
  Space* in = Space::FromId(space);
  if (!in || in->own() || in->agent() || in->private_session() || in->profile() == profile ||
      DeletingSpaces().contains(space)) {
    return;
  }
  // Every tab is copied into the new profile first, so a page that can't be copied leaves
  // the Space exactly where it was. The copies take the old tabs' places.
  std::vector<bc_id> tabs;
  for (bc_id row : in->pinned_rows()) {
    if (!in->IsFolder(row)) {
      tabs.push_back(row);
    }
  }
  tabs.insert(tabs.end(), in->today().begin(), in->today().end());
  std::map<bc_id, bc_id> copies;
  for (bc_id tab : tabs) {
    const bc_id copy = CopyToProfile(tab, profile);
    if (!copy) {
      for (const auto& [old, made] : copies) {
        CloseTab(made, true);
      }
      return;
    }
    copies[tab] = copy;
  }
  in->Retab(copies);
  in->SetProfile(profile);
  for (auto& [id, window] : Windows()) {
    for (auto& [held_space, selected] : window->selected_in_space_) {
      if (auto copy = copies.find(selected); held_space == space && copy != copies.end()) {
        selected = copy->second;
      }
    }
    if (auto copy = copies.find(window->selected_); copy != copies.end()) {
      window->selected_ = copy->second;
    }
    if (auto copy = copies.find(window->waiting_); copy != copies.end()) {
      window->waiting_ = copy->second;
    }
  }
  for (const auto& [old, made] : copies) {
    if (Tab* page = Tab::Get(old)) {
      page->SetPageMayClose(false);
    }
    CloseTab(old, true);
  }
  Favorites::SpaceMoved(space);
  HiddenFavoritesGone();
  PanesChanged();
}

void Window::TabsArrived(const std::vector<bc_id>& tabs) {
  for (auto& [id, window] : Windows()) {
    const bc_id waiting = window->waiting_;
    const Space* shown = Space::FromId(window->space_);
    if (!waiting || !std::ranges::contains(tabs, waiting) || !shown ||
        !(shown->Has(waiting) || Favorites::ShownIn(waiting, *shown))) {
      continue;
    }
    window->Select(waiting);
  }
}

void Window::HiddenFavoritesGone() {
  for (auto& [id, window] : Windows()) {
    std::erase_if(window->selected_in_space_, [](const auto& entry) {
      const Space* in = Space::FromId(entry.first);
      return Favorites::Has(entry.second) && !(in && Favorites::ShownIn(entry.second, *in));
    });
    const Space* shown = Space::FromId(window->space_);
    if (!shown || !Favorites::Has(window->selected_) ||
        Favorites::ShownIn(window->selected_, *shown)) {
      continue;
    }
    const auto free = [&window](bc_id tab) { return !window->ShownElsewhere(tab); };
    const std::vector<bc_id> pinned = shown->pinned();
    auto today = std::ranges::find_if(shown->today(), free);
    auto first = std::ranges::find_if(pinned, free);
    if (today != shown->today().end()) {
      window->Pick(*today);
    } else if (first != pinned.end()) {
      window->Pick(*first);
    } else {
      window->ShowNothing();
    }
  }
}

void Window::ForgetPage(bc_id tab, const GURL& url) {
  ForgottenPages()[tab] = url;
}

void Window::CloseTab(bc_id tab, bool discard) {
  if (Tab* closing = Tab::Get(tab); closing && !closing->web_contents()) {
    KeepClosed(tab);
    closing->Close();
    return;
  }
  content::WebContents* contents = Tab::FromId(tab);
  tabs::TabInterface* in = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (!in || !in->GetBrowserWindowInterface()) {
    return;
  }
  TabStripModel* tabs = in->GetBrowserWindowInterface()->GetTabStripModel();
  const int index = tabs->GetIndexOfWebContents(contents);
  if (index == TabStripModel::kNoTab) {
    return;
  }
  if (discard) {
    ScriptDialogs::Cancel(contents);
    tabs->DetachAndDeleteWebContentsAt(index);
    return;
  }
  UserClosing().Closing(tab);
  tabs->CloseWebContentsAt(index, TabCloseTypes::CLOSE_USER_GESTURE);
}

void Window::ClosingKept(bc_id tab) {
  UserClosing().Stayed(tab);
  TimerClosing().erase(tab);
  if (const Space* space = Space::Holding(tab); space && DeletingSpaces().erase(space->id())) {
    std::erase_if(DeletedSpaces(),
                  [&](const DeletedSpace& deleted) { return deleted.id == space->id(); });
  }
}

const SavedTab* Window::ClosedHistory(bc_id tab, size_t* index) {
  auto closed = std::ranges::find(ClosedTabs(), tab, &ClosedTab::id);
  if (closed == ClosedTabs().end()) {
    return nullptr;
  }
  *index = closed->index;
  return &closed->saved;
}

void Window::LoadClosedHistory(const ArchivedTab& row, size_t index, SavedTab saved) {
  ClosedTabs().push_back({.id = row.tab,
                          .space_node = row.space,
                          .index = index,
                          .saved = std::move(saved),
                          .little = row.little,
                          .profile = row.profile});
}

void Window::CloseForArchive(bc_id tab) {
  TimerClosing().insert(tab);
  CloseTab(tab);
}

void Window::CloseUnused() {
  if (const Space* own = Space::FromId(space_)) {
    for (bc_id tab : own->today()) {
      TimerClosing().insert(tab);
    }
  }
  Close();
}

void Window::KeepWayBack(const Space& left) const {
  if (selected_ && UserClosing().IsClosing(selected_)) {
    UserClosing().Left(selected_, left.NextAfterLeaving(selected_, &Tab::Loaded));
  }
}

void Window::CloseBelow(bc_id tab) {
  Space* space = Space::Holding(tab);
  if (!space || space->IsPinned(tab)) {
    return;
  }
  const std::vector<bc_id>& today = space->today();
  const std::vector<bc_id> below(std::ranges::find(today, space->Panes(tab).back()) + 1,
                                 today.end());
  for (Window* window : All()) {
    if (std::ranges::contains(below, window->selected_)) {
      window->Pick(tab);
    }
  }
  for (auto id = below.rbegin(); id != below.rend(); ++id) {
    CloseTab(*id);
  }
}

bc_id Window::TakeTab(bc_id tab) {
  Space* from = Space::Holding(tab);
  Space* to = Space::FromId(space_);
  if (!own_space_ || off_the_record_ || !from || !to || from == to || !to->today().empty() ||
      from->own() || from->off_the_record() || from->agent().has_value() ||
      from->profile() != to->profile() || from->IsPinned(tab) || Favorites::Has(tab) ||
      from->Panes(tab).size() > 1 || DeletingSpaces().contains(from->id())) {
    return 0;
  }
  const bc_id next = from->NextAfterLeaving(tab, &Tab::Loaded);
  to->AddAt(tab, 0);
  from->Remove(tab);
  Select(tab);
  for (auto& [id, window] : Windows()) {
    if (id == id_) {
      continue;
    }
    if (window->selected_ == tab) {
      window->selected_ = next;
      if (next) {
        window->Pick(next);
      } else {
        window->ShowNothing();
      }
    } else if (window->SelectedIn(from->id()) == tab) {
      window->SetSelectedIn(from->id(), next);
    }
  }
  PanesChanged();
  return tab;
}

void Window::MoveToSpace(bc_id tab, bc_id space, bool to_agent, bool follows) {
  Space* from = Space::Holding(tab);
  Space* to = Space::FromId(space);
  if (!from || !to || from == to || DeletingSpaces().contains(space)) {
    return;
  }
  const bool keeps_private = from->private_session();
  bool from_runs = false;
  for (const Window* window : All()) {
    if (window->space_ == from->id()) {
      from_runs = window->off_the_record_ && !window->closing_;
    }
  }
  const bool gives_back_private =
      !to_agent &&
      agent_space_rule::MovesIntoPrivate(
          {.from_private_window = from->own() && from->off_the_record() && !from->private_session(),
           .to_private_agents = to->agent().has_value() && to->private_session(),
           .same_profile = from->profile() == to->profile(),
           .session_runs = from_runs});
  if (keeps_private) {
    bool session_runs = false;
    for (const Window* window : All()) {
      if (window->space_ == space) {
        session_runs = !window->closing_ && !DeletingSpaces().contains(from->id());
      }
    }
    if (to_agent ||
        !agent_space_rule::MovesOutOfPrivate(
            {.to_agents = to->agent().has_value(),
             .to_private_window = to->own() && to->off_the_record() && !to->private_session(),
             .same_profile = to->profile() == from->profile(),
             .session_runs = session_runs})) {
      return;
    }
  } else if (!gives_back_private &&
             (to->agent().has_value() != to_agent || from->off_the_record() || to->own() ||
              to->private_session())) {
    return;
  }
  const bc_id moved = from->profile() == to->profile() ? tab : CopyToProfile(tab, to->profile());
  if (!moved) {
    return;
  }
  const bool pinned = from->IsPinned(tab) && !to_agent && !to->own();
  const GURL url = from->PinnedUrl(tab);
  const bc_id next = from->NextAfterLeaving(tab, &Tab::Loaded);
  for (bc_id each : {tab, moved}) {
    if (Tab* page = Tab::Get(each)) {
      page->SetPageMayClose(false);
    }
  }
  const Space::Node* node =
      pinned || keeps_private || gives_back_private ? nullptr : from->NodeOf(tab);
  const base::Uuid kept = node ? node->id : base::Uuid();
  if (pinned) {
    to->AddPinned(moved, 0, to->pinned_rows().size(), url);
  } else {
    to->AddAt(moved, 0);
  }
  from->Remove(tab);
  if (from->agent()) {
    EndTabSession(tab, BC_AGENT_SESSION_RELEASED);
    handed::Left(tab);
  }
  if (kept.is_valid()) {
    to->RestoreNodes(to->node(), {{moved, Space::Node{kept, syncer::UniquePosition()}}});
  }
  FollowMove(tab, moved, from->id(), space, next, follows && !to_agent && !gives_back_private);
  if (from->agent()) {
    tiles::End(tab);
  }
  if (moved != tab) {
    CloseTab(tab);
  }
  if (from->agent().has_value() != to->agent().has_value()) {
    TrackExtensionScriptsAsItsSpaceSays(moved);
  }
  PanesChanged();
}

void Window::MoveFolderToSpace(bc_id folder, bc_id space) {
  Space* from = Space::HoldingFolder(folder);
  Space* to = Space::FromId(space);
  if (!from || !to || from == to || to->agent() || to->own() || from->off_the_record() ||
      DeletingSpaces().contains(space)) {
    return;
  }
  std::vector<bc_id> tabs = from->TodayFolderTabs(folder);
  for (bc_id row : from->pinned_rows()) {
    if (!from->IsFolder(row) && from->Within(row, folder)) {
      tabs.push_back(row);
    }
  }
  std::map<bc_id, bc_id> copies;
  if (from->profile() != to->profile()) {
    for (bc_id tab : tabs) {
      const bc_id copy = CopyToProfile(tab, to->profile());
      if (!copy) {
        for (const auto& [tab_copied, made] : copies) {
          CloseTab(made);
        }
        return;
      }
      copies[tab] = copy;
    }
  }
  to->TakeFolder(*from, folder, copies);
  if (Space::HoldingFolder(folder) != to) {
    for (const auto& [tab, made] : copies) {
      CloseTab(made);
    }
    return;
  }
  const bc_id next = from->NextAfterLeaving(folder, &Tab::Loaded);
  for (bc_id tab : tabs) {
    auto copy = copies.find(tab);
    const bc_id moved = copy == copies.end() ? tab : copy->second;
    if (from->agent()) {
      ReleaseFromAgent(tab);
    }
    FollowMove(tab, moved, from->id(), space, next);
    if (from->agent()) {
      tiles::End(tab);
      TrackExtensionScriptsAsItsSpaceSays(moved);
    }
  }
  for (const auto& [tab, made] : copies) {
    CloseTab(tab);
  }
  PanesChanged();
}

void Window::FollowMove(bc_id tab, bc_id moved, bc_id from, bc_id space, bc_id next, bool follows) {
  for (auto& [id, window] : Windows()) {
    if (window->selected_ == tab && window->let_go_) {
      window->Pick(next);
    } else if (window->selected_ == tab && (window->own_space_ || !follows)) {
      if (next) {
        window->Pick(next);
      }
      if (window->selected_ == tab) {
        window->ShowNothing();
      }
    } else if (window->selected_ == tab) {
      window->selected_ = next;
      window->SetSelectedIn(space, moved);
      window->ShowSpace(space);
    } else if (window->SelectedIn(from) == tab) {
      window->SetSelectedIn(from, next);
    }
  }
}

void Window::GiveBack(bc_id tab) {
  Space* in = Space::Holding(tab);
  if (!handed::Of(tab) || !in || !in->agent() || handed::Return(tab)) {
    return;
  }
  std::vector<Space*> users = Space::All();
  std::erase_if(users, [](Space* each) {
    return each->agent() || each->own() || DeletingSpaces().contains(each->id());
  });
  auto other = std::ranges::find(users, in->profile(), &Space::profile);
  if (other == users.end()) {
    other = users.begin();
  }
  if (other == users.end()) {
    return;
  }
  if (in->IsPinned(tab)) {
    in->Unpin(tab);
  }
  MoveToSpace(tab, (*other)->id(), false,
              (*other)->profile() == in->profile());
  if (Space::Holding(tab) == *other) {
    handed::UsersAgain(tab);
  }
}

bool Window::DeleteSpace(bc_id space) {
  std::vector<Space*> staying = Space::All();
  std::erase_if(staying, [](Space* each) { return DeletingSpaces().contains(each->id()); });
  auto it = std::ranges::find(staying, space, &Space::id);
  if (it == staying.end() || staying.size() < 2) {
    return false;
  }
  Space* neighbour = it != staying.begin() ? *(it - 1) : *(it + 1);
  if ((*it)->agent()) {
    std::vector<bc_id> users;
    for (const auto& [tab, mark] : handed::All()) {
      if (Space::Holding(tab) == *it) {
        users.push_back(tab);
      }
    }
    for (bc_id tab : users) {
      GiveBack(tab);
    }
  }
  if (!(*it)->private_session()) {
    DeletedSpace& deleted = DeletedSpaces().emplace_back();
    deleted.id = space;
    const std::vector<Space*> all = Space::All();
    deleted.at = static_cast<size_t>(std::ranges::find(all, space, &Space::id) - all.begin());
    const std::vector<Window*> windows = All();
    deleted.shown = windows.empty() ? 0 : windows.front()->SelectedIn(space);
    deleted.saved = SaveSpace(**it, deleted.shown, &deleted.today);
    if (DeletedSpaces().size() > kMaxDeletedSpaces) {
      DeletedSpaces().erase(DeletedSpaces().begin());
    }
  }
  for (auto& [id, window] : Windows()) {
    if (window->space_ == space) {
      window->ShowSpace(neighbour->id());
    }
    window->selected_in_space_.erase(space);
  }
  std::vector<bc_id> tabs = (*it)->pinned();
  std::ranges::copy((*it)->today(), std::back_inserter(tabs));
  if (tabs.empty()) {
    Favorites::SpaceDeleting(space);
    Space::Delete(space);
    return true;
  }
  DeletingSpaces().insert(space);
  for (bc_id tab : tabs) {
    CloseTab(tab);
  }
  return true;
}

Window::Window(bc_id id, const gfx::Rect& bounds, void* ui_view, bool behind)
    : id_(id), sidebar_width_(SavedSidebarWidth()) {
  delegate_ = std::make_unique<views::WidgetDelegate>();
  delegate_->SetCanFullscreen(true);
  delegate_->SetCanResize(true);
  delegate_->SetCanMaximize(true);
  delegate_->SetCanMinimize(true);
  delegate_->SetClientViewFactory(base::BindOnce(
      [](base::WeakPtr<Window> window, views::Widget* widget,
         views::View* contents) -> std::unique_ptr<views::ClientView> {
        return std::make_unique<ClientView>(widget, contents, std::move(window));
      },
      weak_factory_.GetWeakPtr()));

  widget_ = std::make_unique<views::Widget>();
  views::Widget::InitParams params(views::Widget::InitParams::CLIENT_OWNS_WIDGET,
                                   views::Widget::InitParams::TYPE_WINDOW);
  params.delegate = delegate_.get();
  params.native_widget = platform::NewNativeWidget(
      widget_.get(), base::BindRepeating(&Window::LeaveFullScreen, weak_factory_.GetWeakPtr()));
  params.bounds = bounds;
  params.name = "BrowserCoreWindow";
#if BUILDFLAG(IS_LINUX)
  platform::SetUpWindow(params, *delegate_);
#endif
  widget_->Init(std::move(params));
  widget_observation_.Observe(widget_.get());
#if BUILDFLAG(IS_LINUX)
  KeepNormalFrame(normal_frames_, widget_->GetWindowBoundsInScreen());
#endif
  platform::AddWindowViews(widget_.get(), ui_view);
  if (behind) {
    widget_->ShowInactive();
  } else {
    widget_->Show();
  }
}

Window::~Window() {
  for (web_modal::ModalDialogHostObserver& observer : dialog_observers_) {
    observer.OnHostDestroying();
  }
}

BrowserWindowInterface* Window::BrowserFor(Profile* profile) {
  if (closing_ || browser_shutdown::IsTryingToQuit()) {
    return nullptr;
  }
  if (auto it = browsers_.find(profile); it != browsers_.end()) {
    BrowserWindowInterface* browser = it->second.browser;
    if (!browser->IsDeleteScheduled() && !browser->capabilities()->IsAttemptingToCloseBrowser()) {
      return browser;
    }
  }
  if (GetBrowserWindowCreationStatusForProfile(*profile) !=
      BrowserWindowInterface::CreationStatus::kOk) {
    return nullptr;
  }

  auto* stand_in = new BrowserWindowStandIn(weak_factory_.GetWeakPtr());
  BrowserWindowCreateParams params(BrowserWindowInterface::TYPE_NORMAL, *profile,
                                   false);
  params.window = stand_in;
  params.omit_from_session_restore = true;
  params.should_trigger_session_restore = false;
  BrowserWindowInterface* browser = CreateBrowserWindow(std::move(params));
  stand_in->SetBrowser(browser);
  browser->GetTabStripModel()->AddObserver(this);
  if (auto* elements = BrowserElements::From(browser)->AsA<BrowserElementsViewsImpl>()) {
    elements->Init(widget_->GetRootView());
  }
  browsers_[profile] = Held{browser};
  return browser;
}

content::WebContents* Window::RestoreTab(
    Profile* profile,
    base::span<const sessions::SerializedNavigationEntry> history,
    int current,
    content::SessionStorageNamespaceHandle* storage) {
  BrowserWindowInterface* browser = BrowserFor(profile);
  if (!browser) {
    return nullptr;
  }
  base::AutoReset<bool> opening(&opening_tab_, true);
  return chrome::AddRestoredTab(
      browser, history, browser->GetTabStripModel()->count(), current, "",
      std::nullopt, false, false, base::TimeTicks(), base::Time(),
      storage, sessions::SerializedUserAgentOverride(),
      {}, true, std::nullopt);
}

void Window::Suggest(Profile* profile,
                     const std::u16string& keyword,
                     const std::u16string& text,
                     bool complete) {
  if (closing_) {
    return;
  }
  if (!suggestions_ || suggestions_->profile() != profile) {
    suggestions_ = std::make_unique<Suggestions>(id_, profile);
  }
  suggestions_->Start(keyword, text, complete);
}

void Window::LetProfileGo(Profile* profile) {
  for (auto& [id, window] : Windows()) {
    if (window->suggestions_ && window->suggestions_->profile() == profile) {
      window->suggestions_.reset();
    }
  }
}

bc_id Window::RemoveSuggestion(const GURL& url) {
  return suggestions_ ? suggestions_->Remove(url) : 0;
}

bool Window::UndoRemoveSuggestion(bc_id removal) {
  return suggestions_ && suggestions_->Restore(removal);
}

bool Window::RedoRemoveSuggestion(bc_id removal) {
  return suggestions_ && suggestions_->RemoveAgain(removal);
}

bc_id Window::RemoveHistory(Profile* profile, const GURL& url, base::Time begin, base::Time end) {
  if (closing_ || !profile) {
    return 0;
  }
  if (!suggestions_ || suggestions_->profile() != profile) {
    suggestions_ = std::make_unique<Suggestions>(id_, profile);
  }
  return suggestions_->RemoveVisits(url, begin, end);
}

bc_id Window::ClearHistory(Profile* profile, base::Time begin, base::Time end) {
  if (closing_ || !profile) {
    return 0;
  }
  if (!suggestions_ || suggestions_->profile() != profile) {
    suggestions_ = std::make_unique<Suggestions>(id_, profile);
  }
  return suggestions_->ClearVisits(begin, end);
}

content::WebContents* Window::OpenTab(Profile* profile,
                                      const GURL& url,
                                      bool when_shown,
                                      bool typed_http) {
  BrowserWindowInterface* browser = BrowserFor(profile);
  if (!browser) {
    return nullptr;
  }
  NavigateParams params(browser, url, ui::PAGE_TRANSITION_TYPED);
  params.disposition = WindowOpenDisposition::kNewBackgroundTab;
  params.url_typed_with_http_scheme = typed_http;
  if (when_shown && url.SchemeIsHTTPOrHTTPS()) {
    return OpenBehind(params);
  }
  base::AutoReset<bool> opening(&opening_tab_, true);
  Navigate(&params);
  return params.navigated_or_inserted_contents;
}

content::WebContents* Window::OpenHeld(Space& space,
                                       Profile* profile,
                                       const GURL& url,
                                       int64_t* load) {
  *load = 0;
  BrowserWindowInterface* browser = BrowserFor(profile);
  if (!browser) {
    return nullptr;
  }
  NavigateParams params(browser, url, ui::PAGE_TRANSITION_TYPED);
  params.disposition = WindowOpenDisposition::kNewBackgroundTab;
  MakeHeldBy(space, params);
  base::AutoReset<bool> opening(&opening_tab_, true);
  secure_connections_rule::Ask(g_started);
  Navigate(&params);
  content::WebContents* made = params.navigated_or_inserted_contents;
  GiveAgentPageItsSize(made);
  HeldLoad::Start(made);
  *load = secure_connections_rule::TakeFor(g_started, made ? Tab::IdOf(made) : 0);
  return made;
}

content::WebContents* Window::OpenFromPinned(bc_id pinned, const GURL& url, bool typed_http) {
  const Tab* from = Tab::Get(pinned);
  content::WebContents* contents =
      from && from->profile() ? OpenTab(from->profile(), url, false, typed_http)
                              : nullptr;
  if (contents) {
    const bc_id tab = Tab::IdOf(contents);
    ReportTabOpened(tab, pinned, true, 0, std::nullopt,
                    false, MadeFor(tab, pinned));
    contents = Tab::FromId(tab);
  }
  return contents;
}

content::WebContents* Window::OpenPreview(content::WebContents& opener,
                                          const GURL& url,
                                          const gfx::Size& size) {
  Profile* profile = Profile::FromBrowserContext(opener.GetBrowserContext());
  BrowserWindowInterface* browser = BrowserFor(profile);
  if (!browser) {
    return nullptr;
  }
  content::WebContents::CreateParams create(profile,
                                            tab_util::GetSiteInstanceForNewTab(profile, url));
  create.initially_hidden = true;
#if defined(USE_AURA)
  create.context = widget_->GetNativeWindow();
#endif
  NavigateParams params(browser, content::WebContents::Create(create));
  params.disposition = WindowOpenDisposition::kNewBackgroundTab;
  base::AutoReset<bool> opening(&opening_tab_, true);
  Navigate(&params);
  content::WebContents* preview = params.navigated_or_inserted_contents;
  if (!preview) {
    return nullptr;
  }
  Tab* tab = Tab::Get(Tab::IdOf(preview));
  if (tab && page_color_) {
    tab->SetPageColor(
        SkColorSetRGB(*page_color_ >> 16, *page_color_ >> 8 & 0xff, *page_color_ & 0xff));
  }
  if (tab) {
    tab->set_opened_as_preview();
  }
  preview->Resize(gfx::Rect(size));
  NavigateParams load(browser, url, ui::PAGE_TRANSITION_LINK);
  Tab* asker = Tab::FromWebContents(&opener);
  if (asker && asker->link_preview_ask().Take(url.spec())) {
    load.referrer = content::Referrer(opener.GetLastCommittedURL(),
                                      network::mojom::ReferrerPolicy::kStrictOriginWhenCrossOrigin);
  }
  preview->GetController().LoadURLWithParams(LoadURLParamsFromNavigateParams(preview, &load));
  return preview;
}

void Window::Show(content::WebContents* contents, const gfx::Rect& frame) {
  if (!InTabStrip(contents)) {
    page_frame_ = frame;
    return;
  }
  TabStripModel* tabs =
      tabs::TabInterface::GetFromContents(contents)->GetBrowserWindowInterface()->GetTabStripModel();
  content::WebContents* leaving = tabs->GetActiveWebContents();
  const bc_id left = leaving && leaving != contents ? Tab::IdOf(leaving) : 0;
  const bc_id freed = left && Picturing(left) ? left : 0;
  PasswordOffer::Moving moving(freed);
  HoldPictured();
#if BUILDFLAG(IS_MAC)
  // Pages in the window's compositor (#4389): the window's layers change before the page is
  // shown, so the compositor's first frame after the switch already has it.
  // BROWSER_OWN_COMPOSITOR=1 is a one-release opt-out to each page's own compositor.
  static const bool lay_out_first = !getenv("BROWSER_OWN_COMPOSITOR");
#else
  constexpr bool lay_out_first = false;
#endif
  if (leaving != contents && !lay_out_first) {
    tabs->ActivateTabAt(tabs->GetIndexOfWebContents(contents));
  }
  const bc_id tab = Tab::IdOf(contents);
  std::vector<bc_id> panes = PanesWith(tab);
  for (bc_id pane : panes_) {
    if (!std::ranges::contains(panes, pane)) {
      Seen(pane);
    }
  }
  std::vector<bc_id> taken;
  for (bc_id pane : panes) {
    if (tiles::TakenByWindow(pane)) {
      taken.push_back(pane);
    }
  }
  panes_ = std::move(panes);
  const bool newly_shown = shown_.get() != contents;
  shown_ = contents->GetWeakPtr();
  SetLetGo(false);
  page_frame_ = frame;
  if (freed) {
    g_left_size = focused_frame_.size();
  }
  if (!platform::PagesHeldForResize(widget_.get())) {
    LayOutPage();
  }
  if (lay_out_first && leaving != contents) {
    tabs->ActivateTabAt(tabs->GetIndexOfWebContents(contents));
  }
  for (bc_id pane : taken) {
    tiles::PlacedByWindow(pane);
  }
  if (newly_shown && !IsAgentTab(contents)) {
    tabs::TabFeatures* features = tabs::TabInterface::GetFromContents(contents)->GetTabFeatures();
    if (tabs::TabDialogManager* dialogs = features ? features->tab_dialog_manager() : nullptr;
        dialogs && dialogs->UpdateDialogVisibility()) {
      dialogs->UpdateModalDialogBounds();
    }
  }
  if (freed) {
    LogHandover("giver let go", Handing(id_, freed));
  }
  if (tab == g_adopted) {
    g_adopted = 0;
    const std::string detail = base::StrCat({Handing(id_, tab), ", ", g_left_size.ToString(),
                                             " to ", focused_frame_.size().ToString()});
    LogHandover("taker laid out the page", detail);
    contents->GetPrimaryMainFrame()->InsertVisualStateCallback(base::BindOnce(
        [](const std::string& detail, bool) { LogHandover("taker's page drew a frame", detail); },
        detail));
  }
  FocusPageSoon();
  ReportActiveBrowser();
}

void Window::LayOutPage() {
  if (widget_->IsClosed()) {
    return;
  }
  std::vector<content::WebContents*> shown;
  for (bc_id pane : panes_) {
    if (content::WebContents* contents = Tab::FromId(pane)) {
      shown.push_back(contents);
    }
  }
  if (shown_ && shown_->IsFullscreen()) {
    shown = {shown_.get()};
  }
  const SplitLook look = panes_.empty() ? SplitLook() : LookOf(panes_.front());
  stacked_ = look.stacked;
  split_layout_ = look.layout;
  shares_ = look.shares;
  std::vector<platform::Pane> panes;
  size_t focused = 0;
  std::optional<gfx::Rect> focused_frame;
  const int count = static_cast<int>(shown.size());
  const int start = stacked_ ? page_frame_.y() : page_frame_.x();
  const int span = (stacked_ ? page_frame_.height() : page_frame_.width()) + kSplitGap;
  expanded_ = look.expanded;
  if (const auto at = std::ranges::find(panes_, expanded_);
      expanded_ && at != panes_.end() && shown.size() == panes_.size()) {
    shares_ = ExpandedShares(shown.size(), at - panes_.begin(), span - kSplitGap);
  }
  const bool even = shares_.size() != shown.size();
  std::vector<bc_rect> mixed;
  if (!split_layout_.empty() && shown.size() == panes_.size()) {
    mixed = SplitFrames(
        split_layout_, shares_,
        {static_cast<double>(page_frame_.x()), static_cast<double>(page_frame_.y()),
         static_cast<double>(page_frame_.width()), static_cast<double>(page_frame_.height())},
        kSplitGap);
  }
  auto edge = [&](int index) {
    return start + (even ? span * index / count
                         : base::ClampRound(span * std::accumulate(shares_.begin(),
                                                                   shares_.begin() + index, 0.0)));
  };
  for (int i = 0; i < count; ++i) {
    content::WebContents* contents = shown[i];
    Tab* tab = Tab::FromWebContents(contents);
    const int from = edge(i);
    const int to = edge(i + 1) - kSplitGap;
    const gfx::Rect frame = mixed.size() == shown.size()
                                ? gfx::Rect(mixed[i].x, mixed[i].y, mixed[i].width, mixed[i].height)
                            : stacked_
                                ? gfx::Rect(page_frame_.x(), from, page_frame_.width(), to - from)
                                : gfx::Rect(from, page_frame_.y(), to - from, page_frame_.height());
    const bool died = tab && tab->crashed();
    if (contents == shown_.get()) {
      focused = died ? shown.size() : panes.size();
      focused_frame = frame;
    }
    if (died) {
      continue;
    }
    if (tab && page_color_) {
      tab->SetPageColor(SkColorSetRGB(*page_color_ >> 16, *page_color_ >> 8 & 0xff,
                                      *page_color_ & 0xff));
    }
    StretchOnResize(contents, page_moving_ || MovingPages().contains(Tab::IdOf(contents)));
    platform::Pane& pane = panes.emplace_back(Tab::PageViewOf(contents), frame);
    pane.color = page_color_;
    if (!tab || !tab->system_page()) {
      pane.widget = contents->GetRenderWidgetHostView();
    }
    DevToolsContentsResizingStrategy strategy;
    if (content::WebContents* devtools = DevToolsWindow::GetInTabWebContents(contents, &strategy)) {
      platform::DockedDevTools docked = {devtools->GetNativeView(), gfx::Rect(),
                                         strategy.hide_inspected_contents()};
      // The strategy's widths are DIPs, so split the pane in DIPs and hand back points.
      const double points_per_dip = platform::PointsPerDip(widget_.get());
      gfx::Rect devtools_frame;
      gfx::Rect page_frame;
      ApplyDevToolsContentsResizingStrategy(
          strategy, gfx::Rect(gfx::ScaleToRoundedSize(pane.frame.size(), 1 / points_per_dip)),
          &devtools_frame, &page_frame);
      docked.page_frame = gfx::ScaleToRoundedRect(page_frame, points_per_dip);
      const bool toolbox = !DevToolsWindow::AsDevToolsWindow(devtools);
      const bool covered = !docked.page_under && docked.page_frame == gfx::Rect(pane.frame.size());
      if (!toolbox || !covered) {
        pane.devtools = docked;
      }
      if (!covered && devtools == devtools_to_show_.get()) {
        devtools_to_show_ = nullptr;
        devtools_to_focus_ = devtools->GetWeakPtr();
        FocusPageSoon();
      }
    }
  }
  SidePanel* side_panel = ShownSidePanel();
  content::WebContents* panel_page = side_panel ? side_panel->contents() : nullptr;
  if (panel_page) {
    StretchOnResize(panel_page, page_moving_);
  }
  std::optional<platform::SidePanelPage> panel;
  if (panel_page && !side_panel_frame_.IsEmpty() && !(shown_ && shown_->IsFullscreen())) {
    panel = platform::SidePanelPage{panel_page->GetNativeView(), side_panel_frame_};
  }
  std::vector<std::unique_ptr<AgentDialogHold>> held;
  for (content::WebContents* contents : shown) {
    if (IsAgentTab(contents)) {
      held.push_back(std::make_unique<AgentDialogHold>(contents));
    }
  }
  platform::ShowPages(widget_.get(), panes, page_corner_radius_, focused, focus_color_, panel);
  held.clear();
  if (panel_page != side_panel_laid_out_.get()) {
    side_panel_laid_out_ = panel_page ? panel_page->GetWeakPtr() : nullptr;
    ReportSidePanelSoon();
  }
  if (!focused_frame) {
    focused_frame = panes.empty() ? page_frame_ : panes.front().frame;
  }
  if (*focused_frame != focused_frame_) {
    focused_frame_ = *focused_frame;
    for (web_modal::ModalDialogHostObserver& observer : dialog_observers_) {
      observer.OnPositionRequiresUpdate();
    }
  }
}

void Window::ShowSpace(bc_id space, bool page) {
  const Space* in = Space::FromId(space);
  if (!in || space == space_ || in->own() != own_space_ || (own_space_ && space_) ||
      in->private_session()) {
    return;
  }
  const bc_id tab = page ? TabToShowIn(space) : 0;
  if (space_) {
    const bc_id picked =
        std::exchange(selecting_after_closing_, false) ? std::exchange(next_after_closing_, 0) : 0;
    selected_in_space_[space_] = selected_ ? selected_ : picked;
  }
  space_ = space;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Window> window, bc_id space) {
                       BoostSpacesChanged();
                       if (window && Host().window_space_shown) {
                         Host().window_space_shown(Host().context, window->id(), space);
                       }
                     },
                     weak_factory_.GetWeakPtr(), space));
  if (tab) {
    Select(tab);
  } else {
    ShowNothing();
  }
}

bc_id Window::TabToShowIn(bc_id space) const {
  Space* in = Space::FromId(space);
  if (!in || space == space_) {
    return in ? selected_ : 0;
  }
  const auto free = [this](bc_id tab) { return !ShownElsewhere(tab); };
  auto last = selected_in_space_.find(space);
  const bc_id was = last == selected_in_space_.end() ? 0
                    : Favorites::Has(last->second)   ? Favorites::Focused(last->second)
                                                     : last->second;
  if (was && free(was) && (in->Has(was) || Favorites::ShownIn(was, *in))) {
    return was;
  }
  if (auto today = std::ranges::find_if(in->today(), free); today != in->today().end()) {
    return *today;
  }
  const std::vector<bc_id> pinned = in->pinned();
  auto first = std::ranges::find_if(pinned, free);
  return first == pinned.end() ? 0 : *first;
}

bc_id Window::SelectedIn(bc_id space) const {
  if (space == space_) {
    return selected_;
  }
  auto it = selected_in_space_.find(space);
  return it == selected_in_space_.end() ? 0 : it->second;
}

void Window::SetSelectedIn(bc_id space, bc_id tab) {
  selected_in_space_[space] = tab;
}

void Window::SetSidebarWidth(double width) {
  sidebar_width_ = width;
  SessionChanged();
}

void Window::SetKept(std::string text) {
  if (kept_ != text) {
    kept_ = std::move(text);
    SessionChanged();
  }
}

void Window::ShowNothing() {
  HoldPictured();
  selected_ = 0;
  waiting_ = 0;
  for (bc_id pane : std::exchange(panes_, {})) {
    Seen(pane);
  }
  shown_ = nullptr;
  SetLetGo(false);
  LayOutPage();
  ReportSelected();
}

void Window::SetPageFrame(const gfx::Rect& frame, double corner_radius) {
  page_frame_ = frame;
  page_corner_radius_ = corner_radius;
  if (!shown_) {
    return;
  }
  const bool held = platform::PagesHeldForResize(widget_.get());
  if (!InTabStrip(shown_.get())) {
    std::erase_if(panes_, [](bc_id pane) {
      content::WebContents* contents = Tab::FromId(pane);
      return !contents || !InTabStrip(contents);
    });
    shown_ = nullptr;
    if (held) {
      LayOutPage();
    }
    return;
  }
  Show(shown_.get(), frame);
  if (held) {
    LayOutPage();
  }
}

void Window::SetFocusColor(uint32_t color) {
  if (focus_color_ != color) {
    focus_color_ = color;
    LayOutPage();
  }
}

void Window::SetPageColor(uint32_t color) {
  if (page_color_ != color) {
    page_color_ = color;
    LayOutPage();
  }
}

void Window::SetPageMoving(bool moving) {
  page_moving_ = moving;
  for (bc_id pane : panes_) {
    if (content::WebContents* contents = Tab::FromId(pane)) {
      StretchOnResize(contents, moving);
    }
  }
  if (SidePanel* side_panel = ShownSidePanel(); side_panel && side_panel->contents()) {
    StretchOnResize(side_panel->contents(), moving);
  }
}

void Window::SetPageScale(double scale) {
  platform::ScalePages(widget_.get(), std::isnan(scale) ? 1.0 : std::clamp(scale, 0.5, 1.0));
}

void Window::Select(bc_id tab) {
  const Tab* selecting = Tab::Get(tab);
  waiting_ = 0;
  const Space* holding = Space::Holding(tab);
  if (!selecting ||
      (own_space_ ? !holding || holding->id() != space_
                  : (holding && holding->own()) || OffTheRecord(selecting))) {
    return;
  }
  if (std::ranges::any_of(PanesWith(tab), [](bc_id pane) {
        const Tab* in = Tab::Get(pane);
        return in && in->waiting_for_profile();
      })) {
    ShowNothing();
    waiting_ = tab;
    return;
  }
  for (bc_id pane : PanesWith(tab)) {
    if (Tab* waking = Tab::Get(pane); waking && !waking->web_contents()) {
      waking->Wake(*this);
    }
  }
  content::WebContents* contents = Tab::FromId(tab);
  tabs::TabInterface* in = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (!in || !ForBrowser(in->GetBrowserWindowInterface())) {
    return;
  }
  bc_id other_space = 0;
  if (Space* space = Space::Holding(tab); space && space_ && space->id() != space_) {
    other_space = space->id();
  }
  const Space* shown = Space::FromId(space_);
  if (shown && Favorites::Has(tab) && !Favorites::ShownIn(tab, *shown)) {
    auto spaces = Space::All();
    auto first = std::ranges::find_if(
        spaces, [tab](const Space* each) { return Favorites::ShownIn(tab, *each); });
    if (first == spaces.end()) {
      return;
    }
    other_space = (*first)->id();
  }
  Adopt(tab);
  Favorites::SetFocused(tab);
  if (other_space) {
    SetSelectedIn(other_space, tab);
    ShowSpace(other_space);
    return;
  }
  selected_ = tab;
  Show(contents, page_frame_);
  ReportSelected();
  UnloadIdleTabsSoon();
}

void Window::Adopt(bc_id tab) {
  for (bc_id pane : PanesWith(tab)) {
    content::WebContents* contents = Tab::FromId(pane);
    tabs::TabInterface* in =
        contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
    BrowserWindowInterface* from = in ? in->GetBrowserWindowInterface() : nullptr;
    if (!from || ForBrowser(from) == this || !ForBrowser(from)) {
      continue;
    }
    BrowserWindowInterface* to =
        BrowserFor(Profile::FromBrowserContext(contents->GetBrowserContext()));
    if (!to) {
      return;
    }
    if (pane == tab) {
      LogHandover("taker takes the tab", Handing(id_, tab));
      g_adopted = tab;
    }
    if (Window* showing = Showing(pane); showing && showing != this) {
      if (pane == tab) {
        g_left_size = showing->focused_frame_.size();
      }
      HoldWhileMoving(contents);
      showing->LetGo();
      LogHandover("giver let go", Handing(showing->id(), pane));
    }
    TabStripModel* tabs = from->GetTabStripModel();
    PasswordOffer::Moving moving(pane);
    std::unique_ptr<tabs::TabModel> moved =
        tabs->DetachTabAtForInsertion(tabs->GetIndexOfWebContents(contents));
    base::AutoReset<bool> opening(&opening_tab_, true);
    to->GetTabStripModel()->InsertDetachedTabAt(to->GetTabStripModel()->count(), std::move(moved),
                                                AddTabTypes::ADD_NONE);
    LogHandover("tab moved between Browsers", Handing(id_, pane));
  }
}

void Window::LetGo(bool tell) {
  panes_.clear();
  shown_ = nullptr;
  if (tell) {
    SetLetGo(true);
  } else {
    let_go_ = true;
  }
  LayOutPage();
}

void Window::SetLetGo(bool let_go) {
  if (std::exchange(let_go_, let_go) == let_go) {
    return;
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Window> window, bc_id tab) {
                       if (window && Host().window_page_elsewhere) {
                         Host().window_page_elsewhere(Host().context, window->id(), tab);
                       }
                     },
                     weak_factory_.GetWeakPtr(), let_go ? selected_ : 0));
}

void Window::HandOver(Window& to, bool others_only) {
  std::vector<BrowserWindowInterface*> browsers;
  for (auto& [profile, held] : browsers_) {
    browsers.push_back(held.browser);
  }
  for (BrowserWindowInterface* browser : browsers) {
    TabStripModel* tabs = browser->GetTabStripModel();
    BrowserWindowInterface* into = to.BrowserFor(browser->GetProfile());
    if (!into) {
      return;
    }
    for (int index = tabs->count() - 1; index >= 0; --index) {
      const Space* holding = Space::Holding(Tab::IdOf(tabs->GetWebContentsAt(index)));
      if (others_only && (!holding || holding->id() == space_)) {
        continue;
      }
      std::unique_ptr<tabs::TabModel> moved = tabs->DetachTabAtForInsertion(index);
      base::AutoReset<bool> opening(&to.opening_tab_, true);
      into->GetTabStripModel()->InsertDetachedTabAt(into->GetTabStripModel()->count(),
                                                    std::move(moved), AddTabTypes::ADD_NONE);
    }
  }
}

bool Window::ShownElsewhere(bc_id tab) const {
  Window* showing = Showing(tab);
  return showing && showing != this;
}

void Window::Pick(bc_id tab) {
  if (!ShownElsewhere(tab)) {
    Select(tab);
    return;
  }
  const Space* space = Space::FromId(space_);
  const std::vector<bc_id> none;
  const std::vector<bc_id>& today = space ? space->today() : none;
  auto free = std::ranges::find_if(today, [this](bc_id each) { return !ShownElsewhere(each); });
  if (free != today.end()) {
    Select(*free);
  } else {
    ShowNothing();
  }
}

bc_id Window::Clear() {
  Space* space = Space::FromId(space_);
  if (!space) {
    return 0;
  }
  std::vector<Cleared> frame;
  std::vector<SavedFolder> folders;
  std::map<bc_id, int> folder_at;
  const std::vector<bc_id>& today = space->today();
  const bool last = std::ranges::all_of(
      today, [this](bc_id tab) { return std::ranges::contains(panes_, tab); });
  for (size_t index = 0; index < today.size(); ++index) {
    if (last || !Showing(today[index])) {
      const bool split = index > 0 && std::ranges::contains(space->Panes(today[index]),
                                                            today[index - 1]);
      int folder = -1;
      if (const bc_id in = space->FolderOf(today[index]); space->IsTodayFolder(in)) {
        auto [at, added] = folder_at.try_emplace(in, static_cast<int>(folders.size()));
        if (added) {
          const Space::Node* node = space->NodeOf(in);
          folders.push_back({.name = space->FolderName(in),
                             .icon = space->FolderIcon(in),
                             .open = space->IsOpen(in),
                             .node = node ? *node : Space::Node()});
        }
        folder = at->second;
      }
      frame.push_back({today[index], index, split, today[index] == selected_, folder});
    }
  }
  for (auto cleared = frame.rbegin(); cleared != frame.rend(); ++cleared) {
    CloseTab(cleared->tab);
  }
  if (frame.empty()) {
    return 0;
  }
  const bc_id id = NewId();
  cleared_.push_back({id, std::move(frame), std::move(folders)});
  if (cleared_.size() > kMaxClears) {
    cleared_.erase(cleared_.begin());
  }
  return id;
}

size_t Window::UndoClear(bc_id clear) {
  auto it = std::ranges::find(cleared_, clear, &ClearedTabs::id);
  if (it == cleared_.end()) {
    return 0;
  }
  std::vector<Cleared> frame = std::move(it->tabs);
  const std::vector<SavedFolder> folders = std::move(it->folders);
  cleared_.erase(it);
  std::vector<std::vector<bc_id>> in_folder(folders.size());
  Space* folders_space = nullptr;
  size_t reopened = 0;
  bc_id above = 0;
  bc_id shown = 0;
  for (const Cleared& cleared : frame) {
    std::optional<ClosedTab> tab = TakeClosed(cleared.tab);
    const bc_id id = tab ? Reopen(tab->space, cleared.index, tab->saved) : 0;
    if (id) {
      ++reopened;
      if (Space* space = Space::Holding(id);
          space && cleared.split && above && space->Split(id, above, GURL())) {
        RemakeSplit(*space, id, *tab);
      }
      if (cleared.selected) {
        shown = id;
      }
      if (cleared.folder >= 0 && cleared.folder < static_cast<int>(folders.size())) {
        in_folder[cleared.folder].push_back(id);
        folders_space = Space::Holding(id);
      }
    }
    above = id;
  }
  for (size_t j = 0; folders_space && j < folders.size(); ++j) {
    if (bc_id folder = folders_space->AddTodayFolder(folders[j].name, in_folder[j])) {
      folders_space->SetOpen(folder, folders[j].open);
      folders_space->SetFolderIcon(folder, folders[j].icon);
      folders_space->RestoreNodes(Space::Node(), {{folder, folders[j].node}});
    }
  }
  if (shown) {
    Select(shown);
  }
  return reopened;
}

bc_id Window::UndoDeleteSpace(bc_id id) {
  if (own_space_) {
    return 0;
  }
  std::vector<DeletedSpace>& deleted = DeletedSpaces();
  auto it = std::ranges::find(deleted, id, &DeletedSpace::id);
  Profile* profile = it == deleted.end() ? nullptr : ProfileFor(it->saved.profile);
  if (!profile || Space::FromId(id)) {
    return 0;
  }
  DeletedSpace space = std::move(*it);
  deleted.erase(it);
  const int pinned = static_cast<int>(space.saved.pinned.size());
  const int shown = space.saved.shown;
  std::vector<SavedTab> today;
  bool above = false;
  for (size_t i = 0; i < space.today.size(); ++i) {
    const bc_id tab = space.today[i];
    const int index = pinned + static_cast<int>(i);
    if (!std::ranges::contains(Archived(), tab, &ArchivedTab::tab)) {
      if (index == shown) {
        space.saved.shown = -1;
      } else if (index < shown) {
        --space.saved.shown;
      }
      above = false;
      continue;
    }
    if (!TakeClosed(tab)) {
      Unarchive(tab);
    }
    SavedTab& saved = today.emplace_back(std::move(space.saved.today[i]));
    saved.split = saved.split && above;
    above = true;
  }
  space.saved.today = std::move(today);
  RestoreSpace(*this, DirOf(profile), space.saved, space.id, space.at);
  if (Favorites::Has(space.shown) && !Favorites::SpaceOf(space.shown)) {
    SetSelectedIn(space.id, space.shown);
  }
  ShowSpace(space.id);
  return space.id;
}

std::optional<closed_rule::Closed> Window::NextClosed() const {
  const Space* shown = Space::FromId(space_);
  if (!shown) {
    return std::nullopt;
  }
  std::vector<closed_rule::Closed> tabs;
  for (const ArchivedTab& row : Archived()) {
    tabs.push_back(
        {.id = row.id, .at = row.archived, .profile = row.profile, .by_user = row.reopens});
  }
  std::vector<closed_rule::Closed> windows;
  if (Host().window_reopen) {
    for (const ClosedWindow& window : ClosedWindows()) {
      windows.push_back({.id = window.id,
                         .window = true,
                         .at = window.closed,
                         .profile = window.profile,
                         .by_user = true});
    }
  }
  const std::vector<closed_rule::Closed> list = closed_rule::Merged(tabs, windows);
  const std::optional<size_t> next = closed_rule::Next(list, shown->profile());
  if (!next) {
    return std::nullopt;
  }
  return list[*next];
}

bc_closed_next Window::ClosedNext() const {
  if (off_the_record_) {
    auto own = PrivateClosed().find(space_);
    return own == PrivateClosed().end() || own->second.empty() ? BC_CLOSED_NEXT_NONE
                                                               : BC_CLOSED_NEXT_TAB;
  }
  const std::optional<closed_rule::Closed> next = NextClosed();
  if (!next) {
    return BC_CLOSED_NEXT_NONE;
  }
  if (next->window) {
    return own_space_ ? BC_CLOSED_NEXT_NONE : BC_CLOSED_NEXT_WINDOW;
  }
  const ArchivedTab& row = *std::ranges::find(Archived(), next->id, &ArchivedTab::id);
  const bool held = row.tab && std::ranges::contains(ClosedTabs(), row.tab, &ClosedTab::id);
  if (row.little && held && UserSettings().little_windows) {
    return BC_CLOSED_NEXT_TAB;
  }
  return own_space_ ? BC_CLOSED_NEXT_NONE : BC_CLOSED_NEXT_TAB;
}

bc_id Window::ReopenClosedTab() {
  if (off_the_record_) {
    auto own = PrivateClosed().find(space_);
    if (own == PrivateClosed().end() || own->second.empty()) {
      return 0;
    }
    const ClosedTab closed = std::move(own->second.back());
    own->second.pop_back();
    const bc_id tab = Reopen(space_, closed.index, closed.saved);
    if (tab) {
      Select(tab);
    }
    return tab;
  }
  const std::optional<closed_rule::Closed> next = NextClosed();
  if (!next) {
    return 0;
  }
  if (next->window) {
    if (own_space_) {
      return 0;
    }
    const ClosedWindow& window = *std::ranges::find(ClosedWindows(), next->id, &ClosedWindow::id);
    const bc_rect frame{static_cast<double>(window.bounds.x()),
                        static_cast<double>(window.bounds.y()),
                        static_cast<double>(window.bounds.width()),
                        static_cast<double>(window.bounds.height())};
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](base::WeakPtr<Window> from, bc_id closed, bc_rect frame, bool maximized) {
                         if (from && Host().window_reopen) {
                           Host().window_reopen(Host().context, from->id(), closed, frame,
                                                maximized);
                         }
                       },
                       weak_factory_.GetWeakPtr(), window.id, frame, window.maximized));
    return 0;
  }
  const ArchivedTab row = *std::ranges::find(Archived(), next->id, &ArchivedTab::id);
  const bool held = row.tab && std::ranges::contains(ClosedTabs(), row.tab, &ClosedTab::id);
  if (row.little && held && UserSettings().little_windows) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](base::WeakPtr<Window> window, bc_id closed, bc_id profile) {
                         if (window && profile && Host().window_reopen_little) {
                           Host().window_reopen_little(Host().context, window->id(), closed,
                                                       profile);
                         }
                       },
                       weak_factory_.GetWeakPtr(), row.tab, ProfileId(row.profile)));
    return 0;
  }
  if (own_space_) {
    return 0;
  }
  if (held) {
    if (const bc_id tab = ReopenClosed(row.tab, true)) {
      return tab;
    }
  }
  return RestoreArchived(row.id);
}

bc_id Window::ReopenClosed(bc_id id, bool show) {
  auto found = std::ranges::find(ClosedTabs(), id, &ClosedTab::id);
  const Space* current = Space::FromId(space_);
  const bool fits = found != ClosedTabs().end() && current &&
                    current->profile() == found->profile &&
                    (own_space_ ? current->little() && found->little && current->today().empty()
                                : !found->little);
  std::optional<ClosedTab> taken = fits ? TakeClosed(id) : std::nullopt;
  if (!taken) {
    return 0;
  }
  const ClosedTab closed = std::move(*taken);
  const Space* original =
      closed.space ? Space::FromId(closed.space) : Space::WithNode(closed.space_node);
  const bool in_place = !own_space_ && original && original->profile() == closed.profile &&
                        !original->agent() && !original->own() && !original->off_the_record();
  const bc_id tab =
      Reopen(in_place ? original->id() : space_, in_place ? closed.index : 0, closed.saved);
  if (!tab) {
    return 0;
  }
  for (ClosedTab& other : ClosedTabs()) {
    if (other.split_with == closed.id) {
      other.split_with = tab;
    }
  }
  Space* space = Space::Holding(tab);
  const bool remade = space && space->Panes(closed.split_with).size() == 1;
  if (space && closed.split_with &&
      space->Split(tab, closed.split_with, Tab::Get(tab)->Url(), false)) {
    space->MoveInSplit(tab, closed.split_index);
    if (remade || !closed.split_layout.empty()) {
      RemakeSplit(*space, tab, closed);
    }
    PanesChanged();
  }
  if (show || own_space_) {
    Select(tab);
  }
  return tab;
}

bool Window::RunExtension(const std::string& id, const gfx::Rect& anchor) {
  content::WebContents* contents = Tab::FromId(selected_);
  BrowserWindowInterface* browser =
      contents ? BrowserFor(Profile::FromBrowserContext(contents->GetBrowserContext())) : nullptr;
  if (!browser) {
    return false;
  }
  if (!popup_anchor_.view()) {
    popup_anchor_.SetView(
        widget_->GetContentsView()->AddChildView(std::make_unique<views::View>()));
  }
  popup_anchor_.view()->SetBoundsRect(anchor);
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(contents->GetBrowserContext())
          ->enabled_extensions()
          .GetByID(id);
  extensions::ExtensionActionRunner* runner =
      extensions::ExtensionActionRunner::GetForWebContents(contents);
  extensions::SidePanelService* service =
      extensions::SidePanelService::Get(contents->GetBrowserContext());
  if (!off_the_record_ && extension && runner && service && !runner->GetBlockedActions(id) &&
      service->HasSidePanelActionForTab(*extension,
                                        sessions::SessionTabHelper::IdForTab(contents).id())) {
    extensions::side_panel_util::ToggleExtensionSidePanel(browser, id);
    return true;
  }
  return browser_core::RunExtension(id_, browser, contents, id, popup_anchor_.view());
}

void Window::ShowEveryExtensionAction(bool every) {
  if (actions_) {
    actions_->ShowEvery(every);
  }
}

void Window::SetSidePanelFrame(const gfx::Rect& frame) {
  if (frame != side_panel_frame_) {
    side_panel_frame_ = frame;
    LayOutPage();
  }
}

void Window::CloseSidePanel() {
  if (SidePanel* side_panel = ShownSidePanel()) {
    side_panel->Close();
  }
}

bool Window::HasSidePanel(const std::string& id) {
  content::WebContents* contents = Tab::FromId(selected_);
  if (!contents || off_the_record_) {
    return false;
  }
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(contents->GetBrowserContext())
          ->enabled_extensions()
          .GetByID(id);
  extensions::SidePanelService* service =
      extensions::SidePanelService::Get(contents->GetBrowserContext());
  return extension && service &&
         extension->permissions_data()->HasAPIPermission(
             extensions::mojom::APIPermissionID::kSidePanel) &&
         service->HasSidePanelContextMenuActionForTab(
             *extension, sessions::SessionTabHelper::IdForTab(contents).id());
}

void Window::ToggleSidePanel(const std::string& id) {
  content::WebContents* contents = Tab::FromId(selected_);
  tabs::TabInterface* tab = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (tab && HasSidePanel(id)) {
    extensions::side_panel_util::ToggleExtensionSidePanel(tab->GetBrowserWindowInterface(), id);
  }
}

void Window::SetSidePanelWidth(int width) {
  if (SidePanel* side_panel = ShownSidePanel()) {
    side_panel->SaveWidth(width);
  }
}

void Window::SidePanelChanged(BrowserWindowInterface* browser) {
  SidePanel* side_panel = ShownSidePanel();
  if (side_panel && side_panel->browser() == browser) {
    LayOutPage();
    FocusPageSoon();
  }
  ReportSidePanelSoon();
}

SidePanel* Window::ShownSidePanel() const {
  tabs::TabInterface* tab = shown_ && !off_the_record_
                                ? tabs::TabInterface::MaybeGetFromContents(shown_.get())
                                : nullptr;
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  return browser && ForBrowser(browser) == this ? SidePanel::From(browser) : nullptr;
}

void Window::ReportSidePanelSoon() {
  if (side_panel_report_posted_) {
    return;
  }
  side_panel_report_posted_ = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Window::ReportSidePanel, weak_factory_.GetWeakPtr()));
}

void Window::ReportSidePanel() {
  side_panel_report_posted_ = false;
  if (!Host().window_side_panel) {
    return;
  }
  SidePanel* side_panel = ShownSidePanel();
  content::WebContents* page = side_panel ? side_panel->contents() : nullptr;
  std::optional<ToldSidePanel> told;
  if (page) {
    std::vector<uint8_t> icon;
    if (const gfx::Image image = side_panel->icon(); !image.IsEmpty()) {
      icon = gfx::PNGCodec::EncodeBGRASkBitmap(
                 image.AsImageSkia().GetRepresentation(2).GetBitmap(),
                 false)
                 .value_or(std::vector<uint8_t>());
    }
    told = ToldSidePanel{.extension = side_panel->extension_id(),
                         .title = base::UTF16ToUTF8(page->GetTitle()),
                         .icon = std::move(icon),
                         .width = side_panel->SavedWidth()};
  }
  if (told == side_panel_told_) {
    return;
  }
  side_panel_told_ = std::move(told);
  if (!side_panel_told_) {
    Host().window_side_panel(Host().context, id_, nullptr);
    return;
  }
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(page->GetBrowserContext())
          ->enabled_extensions()
          .GetByID(side_panel_told_->extension);
  const std::string name = extension ? extension->name() : std::string();
  const bc_side_panel shown = {
      .extension = side_panel_told_->extension.c_str(),
      .name = name.c_str(),
      .icon = side_panel_told_->icon.empty() ? nullptr : side_panel_told_->icon.data(),
      .icon_size = side_panel_told_->icon.size(),
      .title = side_panel_told_->title.c_str(),
      .width = static_cast<double>(side_panel_told_->width)};
  Host().window_side_panel(Host().context, id_, &shown);
}

bool Window::RunExtensionCommand(const std::string& id, const std::string& name) {
  content::WebContents* contents = Tab::FromId(selected_);
  return contents && browser_core::RunExtensionCommand(contents, id, name);
}

bc_id Window::RestoreArchived(bc_id id) {
  const Space* current = Space::FromId(space_);
  const auto row = std::ranges::find(Archived(), id, &ArchivedTab::id);
  if (own_space_ || !current || current->agent() || current->off_the_record() ||
      row == Archived().end() || row->profile != current->profile()) {
    return 0;
  }
  std::optional<ArchivedTab> archived = TakeArchived(id);
  if (!archived) {
    return 0;
  }
  std::optional<ClosedTab> closed = TakeClosed(archived->tab);
  SavedTab saved;
  if (closed) {
    saved = std::move(closed->saved);
  } else {
    sessions::SerializedNavigationEntry& page = saved.history.emplace_back();
    page.set_virtual_url(archived->url);
    page.set_original_request_url(archived->url);
    page.set_title(base::UTF8ToUTF16(archived->title));
  }
  const Space* closed_in = Space::WithNode(archived->space);
  const bool in_place = closed_in && closed_in->profile() == archived->profile &&
                        !closed_in->agent() && !closed_in->own() && !closed_in->off_the_record();
  const bc_id tab = Reopen(in_place ? closed_in->id() : space_, 0, saved);
  Select(tab);
  return tab;
}

bc_id Window::Duplicate(bc_id tab) {
  if (handed::HistoryBound(tab)) {
    return 0;
  }
  const Tab* from = Tab::Get(tab);
  Space* space = Favorites::Has(tab) ? Space::FromId(space_) : Space::Holding(tab);
  if (!from || !from->profile() || !space || DirOf(from->profile()) != space->profile() ||
      OffTheRecord(from) != off_the_record_) {
    return 0;
  }
  content::WebContents* contents = from->web_contents();
  bc_id id = 0;
  if (!contents) {
    id = Tab::Restore(from->profile(), from->Save());
  }
  BrowserWindowInterface* browser = contents ? BrowserFor(from->profile()) : nullptr;
  if (browser) {
    id = CloneInto(*browser, *contents);
  }
  if (!id) {
    return 0;
  }
  auto at = std::ranges::find(space->today(), tab);
  space->AddAt(id, at == space->today().end() ? 0 : at - space->today().begin() + 1);
  Select(id);
  return id;
}

bc_id Window::OpenHistory(bc_id tab, int offset) {
  if (handed::HistoryBound(tab)) {
    return 0;
  }
  const Tab* from = Tab::Get(tab);
  Space* space = Favorites::Has(tab) ? Space::FromId(space_) : Space::Holding(tab);
  if (!from || !from->profile() || !space || DirOf(from->profile()) != space->profile() ||
      OffTheRecord(from) != off_the_record_) {
    return 0;
  }
  if (offset != 0 && from->system_page()) {
    return 0;
  }
  SavedTab saved = from->Save();
  saved.current += offset;
  if (saved.current < 0 || saved.current >= static_cast<int>(saved.history.size())) {
    return 0;
  }
  const bc_id id = Tab::Restore(from->profile(), saved);
  if (!id) {
    return 0;
  }
  space->Add(id, tab, false);
  return id;
}

bc_id Window::CloneInto(BrowserWindowInterface& browser, content::WebContents& contents) {
  TabStripModel* tabs = browser.GetTabStripModel();
  std::unique_ptr<content::WebContents> copy = contents.Clone();
  content::WebContents* copied = copy.get();
  {
    base::AutoReset<bool> opening(&opening_tab_, true);
    tabs->InsertWebContentsAt(tabs->count(), std::move(copy), AddTabTypes::ADD_NONE);
  }
  const bc_id id = Tab::IdOf(copied);
  Tab* from = Tab::FromWebContents(&contents);
  Tab* to = Tab::Get(id);
  to->set_name(from->name());
  to->set_icon(from->icon());
  if (contents.IsAudioMuted()) {
    to->SetMuted(true);
  }
  to->Restored();
  return id;
}

bc_id Window::Reopen(bc_id space_id, size_t index, const SavedTab& saved) {
  Space* space = Space::FromId(space_id);
  if (!space) {
    space = Space::FromId(space_);
    index = 0;
  }
  Profile* profile = space ? ProfileFor(space->profile()) : nullptr;
  const bc_id tab = space && profile && !closing_ ? Tab::Restore(profile, saved) : 0;
  if (!tab) {
    return 0;
  }
  space->AddAt(tab, index);
  return tab;
}

void Window::SelectAfterClosing() {
  if (!std::exchange(selecting_after_closing_, false)) {
    return;
  }
  const bc_id next = std::exchange(next_after_closing_, 0);
  if (next && Tab::Get(next)) {
    Pick(next);
  } else {
    ShowNothing();
  }
}

void Window::ReportSelected() {
  SessionChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Window> window, bc_id tab) {
                       if (window && (window->closing_ || window->widget_->IsClosed())) {
                         window = nullptr;
                       }
                       if (window && Host().window_selected) {
                         Host().window_selected(Host().context, window->id(), tab);
                       }
                       if (window) {
                         if (!window->actions_) {
                           window->actions_ = std::make_unique<WindowActions>(window->id());
                         }
                         window->actions_->Show(Tab::FromId(tab));
                       }
                       AdoptFreedPages();
                     },
                     weak_factory_.GetWeakPtr(), selected_));
}

void Window::Close() {
  if (closing_) {
    return;
  }
  Window* to = nullptr;
  for (Window* window : All()) {
    if (window != this && !window->closing_ && !window->own_space_) {
      to = window;
      break;
    }
  }
  const bool hand_over = to && !own_space_ && !browser_shutdown::IsTryingToQuit();
  if (to && own_space_ && !off_the_record_ && !browser_shutdown::IsTryingToQuit()) {
    HandOver(*to, true);
  }
  if (off_the_record_ && !browser_shutdown::IsTryingToQuit()) {
    const Space* shown = Space::FromId(space_);
    for (Window* window : All()) {
      const Space* its = Space::FromId(window->space_);
      if (window != this && !window->closing_ && window->off_the_record_ && shown && its &&
          its->profile() == shown->profile()) {
        HandOver(*window, true);
        break;
      }
    }
  }
  if (const Space* shown = hand_over ? Space::FromId(space_) : nullptr) {
    const Space::Node* tab = shown->NodeOf(selected_);
    views::Widget* widget = widget_.get();
    KeepClosedWindow({.closed = base::Time::Now(),
                      .bounds = RestoredFrame(),
#if !BUILDFLAG(IS_MAC)
                      .maximized = widget && widget->IsMaximized() && !widget->IsFullscreen(),
#endif
                      .fullscreen = widget && widget->IsFullscreen() && !FullScreenForPage(),
                      .sidebar_width = sidebar_width_,
                      .space = shown->node().id,
                      .tab = tab ? tab->id : base::Uuid(),
                      .profile = shown->profile()});
  }
  if (hand_over) {
    for (bc_id pane : panes_) {
      HoldWhileMoving(Tab::FromId(pane));
    }
    LetGo(false);
    HandOver(*to);
  }
  closing_ = true;
  close_stopped_ = chrome::AddClosingAllBrowsersCallback(
      base::BindRepeating(&Window::OnCloseStopped, base::Unretained(this)));
  if (hand_over) {
    AdoptFreedPages();
  }
  if (browsers_.empty()) {
    Destroy();
    return;
  }
  std::vector<BrowserWindowInterface*> browsers;
  for (auto& [profile, held] : browsers_) {
    browsers.push_back(held.browser);
  }
  for (BrowserWindowInterface* browser : browsers) {
    browser->GetWindow()->Close();
  }
}

void Window::OnCloseStopped(bool closing) {
  if (closing || browsers_.empty() || std::ranges::any_of(browsers_, [](const auto& entry) {
        return entry.second.browser->capabilities()->IsAttemptingToCloseBrowser();
      })) {
    return;
  }
  closing_ = false;
  close_stopped_ = {};
  ResumeSession();
}

bool Window::KeepsBrowsers() const {
  return off_the_record_ && !closing_ && !browser_shutdown::IsTryingToQuit();
}

void Window::OnBrowserGone(BrowserWindowInterface* browser) {
  std::erase_if(browsers_, [browser](const auto& entry) { return entry.second.browser == browser; });
  if (Profile* profile = browser->GetProfile();
      profile->IsOffTheRecord() && !browsers_.contains(profile)) {
    LetProfileGo(profile);
  }
  if (closing_ && browsers_.empty()) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Window::Destroy, weak_factory_.GetWeakPtr()));
  }
}

void Window::AskAboutDownloads(int count,
                               bool last_private,
                               base::OnceCallback<void(bool)> answer) {
  if (downloads_answer_) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(std::move(downloads_answer_), false));
  }
  if (!Host().window_downloads_question) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(std::move(answer), true));
    return;
  }
  downloads_answer_ = std::move(answer);
  Host().window_downloads_question(Host().context, id_, count, last_private);
}

void Window::AnswerDownloads(bool cancel) {
  if (!downloads_answer_) {
    return;
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(std::move(downloads_answer_), cancel));
}

void Window::Destroy() {
  if (downloads_answer_) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(std::move(downloads_answer_), false));
  }
  const bool last_regular = std::ranges::none_of(Windows(), [this](const auto& entry) {
    const Window* other = entry.second.get();
    return other != this && !other->own_space_ && !other->closing_;
  });
  if (!own_space_ && last_regular) {
    KeepSession();
  }
  if ((own_space_ || last_regular) && !browser_shutdown::IsTryingToQuit()) {
    for (Tab* tab : Tab::All()) {
      const Space* space = Space::Holding(tab->id());
      const bool its = own_space_ ? space && space->id() == space_
                                  : !(space && space->own()) && !OffTheRecord(tab);
      if (!tab->web_contents() && its) {
        if (space && (space->little() || space->blank())) {
          KeepClosed(tab->id());
        }
        tab->Close();
      }
    }
  }
  if (!own_space_ && !AgentPageSize().IsEmpty()) {
    g_last_agent_page_size = AgentPageSize();
  }
  if (off_the_record_) {
    PrivateClosed().erase(space_);
  }
  std::erase(Order(), id_);
  auto it = Windows().find(id_);
  std::unique_ptr<Window> self = std::move(it->second);
  Windows().erase(it);
  widget_observation_.Reset();
  suggestions_.reset();
  widget_->CloseNow();
  if (own_space_) {
    const Space* space = Space::FromId(space_);
    const std::string profile = space ? space->profile() : std::string();
    Space::Delete(space_);
    if (off_the_record_ && !profile.empty()) {
      EndPrivateSession(ProfileFor(profile));
    } else if (off_the_record_) {
      LOG(ERROR) << "browser: private window " << id_
                 << " closed with no Space to end its session";
    }
  } else if (std::ranges::any_of(Windows(), [](const auto& entry) {
               return !entry.second->own_space_;
             })) {
    ResumeSession();
    SessionChanged();
  }
  if (!browser_shutdown::IsTryingToQuit()) {
    sync_spaces::ShownChanged();
  }
  if (!own_space_ && !browser_shutdown::IsTryingToQuit()) {
    GiveAgentPagesTheirSize();
  }
  InstallQuestion::WindowClosing(id_);
  if (Host().window_closed) {
    Host().window_closed(Host().context, id_);
  }
}

gfx::NativeView Window::GetHostView() const {
  return widget_->GetNativeView();
}

gfx::Point Window::GetDialogPosition(const gfx::Size& size) {
  dialog_keys::Watch(widget_.get());
  const gfx::Rect frame =
      gfx::ScaleToRoundedRect(focused_frame_, 1 / platform::PointsPerDip(widget_.get()));
  return gfx::Point(frame.CenterPoint().x() - size.width() / 2, frame.y());
}

gfx::Size Window::GetMaximumDialogSize() {
  return gfx::ScaleToRoundedSize(focused_frame_.size(),
                                 1 / platform::PointsPerDip(widget_.get()));
}

bool Window::ShouldConstrainDialogBoundsByHost() {
  return !platform::PageDialogsInOwnWindow();
}

void Window::AddObserver(web_modal::ModalDialogHostObserver* observer) {
  dialog_observers_.AddObserver(observer);
  tiles::DialogComing();
  dialog_keys::Watch(widget_.get());
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Window> window) {
                       if (window) {
                         dialog_keys::Watch(window->widget());
                       }
                     },
                     weak_factory_.GetWeakPtr()));
}

void Window::RemoveObserver(web_modal::ModalDialogHostObserver* observer) {
  dialog_observers_.RemoveObserver(observer);
}

void Window::OnTabStripModelChanged(TabStripModel* tab_strip_model,
                                    const TabStripModelChange& change,
                                    const TabStripSelectionChange& selection) {
  if (change.type() == TabStripModelChange::kRemoved) {
    for (const TabStripModelChange::RemovedTab& removed : change.GetRemove()->contents) {
      Tab* tab = Tab::FromWebContents(removed.contents);
      if (tab && removed.remove_reason == TabRemovedReason::kInsertedIntoOtherTabStrip) {
        tab->CloseEnded();
      }
    }
    const Space* own = own_space_ ? Space::FromId(space_) : nullptr;
    if ((closing_ && !(own && (own->little() || own->blank()))) ||
        browser_shutdown::IsTryingToQuit()) {
      return;
    }
    for (const TabStripModelChange::RemovedTab& removed : change.GetRemove()->contents) {
      const Tab* tab = Tab::FromWebContents(removed.contents);
      if (removed.remove_reason == TabRemovedReason::kDeleted && !(tab && tab->unloading())) {
        KeepClosed(Tab::IdOf(removed.contents));
      }
    }
    return;
  }
  if (change.type() != TabStripModelChange::kInserted) {
    return;
  }
  for (const TabStripModelChange::ContentsWithIndex& inserted : change.GetInsert()->contents) {
    Tab::HelpersArrived(inserted.contents);
    if (!opening_tab_) {
      HeldLoad::Start(inserted.contents);
    }
  }
  const bc_id agents_source = std::exchange(agents_source_, 0);
  if (opening_tab_) {
    return;
  }
  const bc_id split_with = std::exchange(split_with_, 0);
  const bc_id agent_opener = std::exchange(agent_opener_, 0);
  const std::optional<bc_rect> popup = std::exchange(popup_, std::nullopt);
  const bool popup_placed = std::exchange(popup_placed_, false);
  for (const TabStripModelChange::ContentsWithIndex& inserted : change.GetInsert()->contents) {
    if (tab_strip_model->active_index() == inserted.index && !widget_->IsActive() &&
        platform::EndKeyboardLoans(widget_.get())) {
      page_had_keyboard_ = true;
    }
    tabs::TabInterface* opener = tab_strip_model->GetOpenerOfTabAt(inserted.index);
    bc_id opened_by = agent_opener;
    if (!opened_by && opener) {
      opened_by = Tab::IdOf(opener->GetContents());
    }
    const bc_id tab = Tab::IdOf(inserted.contents);
    const bc_id made_for = MadeFor(tab, agents_source);
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE,
        base::BindOnce(&Window::ReportTabOpened, weak_factory_.GetWeakPtr(), tab, opened_by,
                       !agent_opener && tab_strip_model->active_index() == inserted.index,
                       split_with, popup, popup_placed, made_for));
  }
}

void Window::OnWidgetActivationChanged(views::Widget* widget, bool active) {
  if (active) {
    if (std::exchange(left_, false)) {
      CameBackTo(*this);
    }
    if (platform::FocusSettledOnActivation()) {
      FocusPage();
    } else {
      FocusPageSoon();
    }
    if (ToFront(id_)) {
      SessionChanged();
    }
    UnloadIdleTabsSoon();
    if (Host().window_activated) {
      Host().window_activated(Host().context, id_);
    }
    sync::WindowActivated();
  } else {
    inactive_since_ = base::Time::Now();
    if (little()) {
      ScheduleAutoArchive();
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Window::CheckLeft, weak_factory_.GetWeakPtr()));
  }
  Tab::InFieldsMayChange();
  ReportActiveBrowser();
}

void Window::CheckLeft() {
  if (active()) {
    return;
  }
  if (platform::OverlayHasKeyboard(widget_.get())) {
    platform::WhenOverlayLetsGo(widget_.get(),
                                base::BindOnce(&Window::CheckLeft, weak_factory_.GetWeakPtr()));
    return;
  }
  if (!MiniPlayerHasKeyboard()) {
    left_ = true;
  }
}

bool Window::little() const {
  const Space* own = own_space_ ? Space::FromId(space_) : nullptr;
  return own && own->little();
}

bool Window::active() const {
  return widget_ && widget_->IsActive();
}

void Window::ReportActiveBrowser() {
  const bool key = widget_ && widget_->IsActive();
  if (key && !shown_) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Window::ActivateSpaceBrowser, weak_factory_.GetWeakPtr()));
    return;
  }
  tabs::TabInterface* tab = key ? tabs::TabInterface::MaybeGetFromContents(shown_.get()) : nullptr;
  MarkActive(tab ? tab->GetBrowserWindowInterface() : nullptr);
}

void Window::ActivateSpaceBrowser() {
  if (closing_ || shown_ || !widget_ || !widget_->IsActive()) {
    return;
  }
  const Space* space = own_space_ ? nullptr : Space::FromId(space_);
  Profile* profile = space && !space->agent() ? ProfileFor(space->profile()) : nullptr;
  if (BrowserWindowInterface* browser =
          profile && DirOf(profile) == space->profile() ? BrowserFor(profile) : nullptr) {
    MarkActive(browser);
  }
}

void Window::MarkActive(BrowserWindowInterface* shown) {
  BrowserWindowInterface* active = nullptr;
  for (auto& [profile, held] : browsers_) {
    if (held.browser->IsDeleteScheduled()) {
      continue;
    }
    if (held.browser == shown) {
      active = held.browser;
    } else if (auto* state = BrowserActiveStateManager::From(held.browser.get())) {
      state->DidBecomeInactive();
    }
  }
  auto* state = BrowserActiveStateManager::From(active);
  if (!state || state->IsActive()) {
    return;
  }
  state->DidBecomeActive();
  Profile* start = StartProfile();
  if (start && active->GetProfile()->GetOriginalProfile() != start) {
    profiles::SetLastUsedProfile(start->GetBaseName());
  }
}

void Window::OnWidgetVisibilityChanged(views::Widget* widget, bool visible) {
  if (visible) {
    LayOutPage();
    FocusPageSoon();
    return;
  }
  page_had_keyboard_ = page_had_keyboard_ || platform::KeyboardForPage(widget_.get());
  platform::HidePages(widget_.get());
}

void Window::LeaveFullScreen() {
  if (FullScreenForPage()) {
    platform::HoldPagesForResize(widget_.get());
  }
#if !BUILDFLAG(IS_MAC)
  std::vector<Profile*> profiles;
  for (const auto& [profile, held] : browsers_) {
    profiles.push_back(profile);
  }
  base::WeakPtr<Window> letting_go = weak_factory_.GetWeakPtr();
  for (Profile* profile : profiles) {
    const auto held = browsers_.find(profile);
    if (held == browsers_.end()) {
      continue;
    }
    static_cast<BrowserWindowStandIn*>(held->second.browser->GetWindow())->LetGoOfPage();
    if (!letting_go) {
      return;
    }
  }
  if (widget_->IsFullscreen()) {
    base::WeakPtr<Window> alive = weak_factory_.GetWeakPtr();
    widget_->SetFullscreen(false);
    if (!alive) {
      return;
    }
  }
#endif
  for (const auto& [profile, held] : browsers_) {
    ExclusiveAccessManager* manager = ExclusiveAccessManager::From(held.browser);
    FullscreenController* controller = manager ? manager->fullscreen_controller() : nullptr;
    if (controller && controller->IsWindowFullscreenForTabOrPending()) {
      controller->WindowFullscreenStateChanged();
    }
  }
}

gfx::Rect Window::RestoredFrame() const {
  if (!widget_) {
    return gfx::Rect();
  }
  const gfx::Rect restored = widget_->GetRestoredBounds();
#if BUILDFLAG(IS_LINUX)
  if (widget_->IsMaximized() && !widget_->IsFullscreen() &&
      restored == widget_->GetWindowBoundsInScreen()) {
    return FrameBeforeMaximized(normal_frames_, restored);
  }
#endif
  return restored;
}

bool Window::FullScreenForPage() const {
  for (const auto& [profile, held] : browsers_) {
    ExclusiveAccessManager* manager = ExclusiveAccessManager::From(held.browser);
    FullscreenController* controller = manager ? manager->fullscreen_controller() : nullptr;
    if (controller && controller->IsFullscreenCausedByTab()) {
      return true;
    }
  }
  return false;
}

void Window::OnWidgetBoundsChanged(views::Widget* widget, const gfx::Rect& new_bounds) {
#if BUILDFLAG(IS_LINUX)
  if (!widget->IsMaximized() && !widget->IsFullscreen() && !widget->IsMinimized()) {
    KeepNormalFrame(normal_frames_, widget->GetWindowBoundsInScreen());
  }
#endif
  if (!own_space_) {
    SessionChanged();
  }
}

void Window::GiveKeyboardToPage() {
  overlay_lend_.PageAsked();
  platform::ReleaseKeyboard(widget_.get());
  FocusPage();
  FocusPageSoon();
}

void Window::GiveKeyboardToPageEnd(bool last) {
  if (!shown_) {
    return;
  }
  const bool given = focus_leaving_rule::Enter(IsAgentTab(shown_.get()), [&] {
    GiveKeyboardToPage();
    if (widget_->IsActive()) {
      Tab::FocusPageEnd(shown_.get(), last);
    }
  });
  if (!given) {
    fprintf(stderr, "browser: window %llu kept the keyboard from agent's tab %llu\n",
            static_cast<unsigned long long>(id_), static_cast<unsigned long long>(selected_));
  }
}

void Window::OverlayTakesKeyboard(bool takes) {
  if (takes) {
    overlay_lend_.Take(selected_);
    return;
  }
  switch (overlay_lend_.LetGo(selected_, !!shown_, [](bc_id tab) { return !!Tab::Get(tab); })) {
    case OverlayLend::Goes::kToUI:
      return;
    case OverlayLend::Goes::kToPage:
      page_had_keyboard_ = true;
      GiveKeyboardToPage();
      return;
    case OverlayLend::Goes::kBack:
      break;
  }
#if BUILDFLAG(IS_LINUX)
  focus_leaving_rule::Enter(IsAgentTab(shown_.get()), [&] { FocusPage(); });
#endif
}

void Window::FocusPageSoon() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Window::FocusPage, weak_factory_.GetWeakPtr()));
}

void Window::FocusPage() {
  if (!shown_ || !widget_->IsActive()) {
    return;
  }
#if BUILDFLAG(IS_LINUX)
  if (platform::OverlayHasKeyboard(widget_.get())) {
    return;
  }
#endif
  if (content::WebContents* devtools = devtools_to_focus_.get()) {
    devtools_to_focus_ = nullptr;
    page_had_keyboard_ = false;
    devtools->SetInitialFocus();
    return;
  }
  const bool had = std::exchange(page_had_keyboard_, false);
  if (IsAgentTab(shown_.get())) {
    return;
  }
  if (had || platform::KeyboardForPage(widget_.get())) {
    Tab::FocusPage(shown_.get());
  }
}

content::WebContents* Window::OpenBehind(NavigateParams& params) {
  content::WebContents::CreateParams create(params.browser->GetProfile());
  create.initially_hidden = true;
  create.desired_renderer_state = content::WebContents::CreateParams::kNoRendererProcess;
  std::unique_ptr<content::WebContents> made = content::WebContents::Create(create);
  content::WebContents* contents = made.get();
  {
    base::AutoReset<bool> opening(&opening_tab_, true);
    params.browser->GetTabStripModel()->AddWebContents(std::move(made), -1, params.transition,
                                                       AddTabTypes::ADD_NONE);
  }
  Tab::Get(Tab::IdOf(contents))->LoadWhenShown(
      LoadURLParamsFromNavigateParams(contents, &params));
  return contents;
}

Space* Window::SpaceOf(content::WebContents* contents) {
  if (Space* space = Space::Holding(Tab::IdOf(contents))) {
    return space;
  }
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(contents);
  BrowserWindowInterface* browser = tab ? tab->GetBrowserWindowInterface() : nullptr;
  Window* window = browser ? ForBrowser(browser) : nullptr;
  if (!window) {
    return nullptr;
  }
  TabStripModel* tab_strip_model = browser->GetTabStripModel();
  const int index = tab_strip_model->GetIndexOfWebContents(contents);
  tabs::TabInterface* opener =
      index == TabStripModel::kNoTab ? nullptr : tab_strip_model->GetOpenerOfTabAt(index);
  return window->SpaceForOpened(contents, opener ? Tab::IdOf(opener->GetContents()) : 0,
                                0);
}

Space* Window::SpaceForOpened(content::WebContents* contents, bc_id opener, bc_id made_for) const {
  using agent_space_rule::Listed;
  Space* openers = opener ? Space::Holding(opener) : nullptr;
  Space* shown = Space::FromId(space_);
  Space* first = nullptr;
  if (!contents->GetBrowserContext()->IsOffTheRecord()) {
    const std::string dir = DirOf(contents);
    for (Space* space : Space::All()) {
      if (agent_space_rule::TakesATabWithNowhereElse({
              .agents = space->agent().has_value(),
              .a_windows_own = space->own(),
              .of_the_tabs_profile = space->profile() == dir,
          })) {
        first = space;
        break;
      }
    }
  }
  switch (agent_space_rule::ListedIn({
      .made_for_a_space = made_for != 0,
      .its_space_is_there = Space::FromId(made_for) != nullptr,
      .opener_in_users_space = openers && !openers->agent(),
      .window_shows_users_space = shown && !shown->agent(),
      .profile_has_users_space = first != nullptr,
  })) {
    case Listed::kInTheSpaceItWasMadeFor:
      return Space::FromId(made_for);
    case Listed::kInItsOpenersSpace:
      return openers;
    case Listed::kInTheSpaceShown:
      return shown;
    case Listed::kInTheUsersFirstSpace:
      return first;
    case Listed::kClosed:
      return nullptr;
  }
  return nullptr;
}

void Window::ReportTabOpened(bc_id tab,
                             bc_id opener,
                             bool foreground,
                             bc_id split_with,
                             std::optional<bc_rect> popup,
                             bool popup_placed,
                             bc_id made_for) {
  content::WebContents* contents = Tab::FromId(tab);
  if (!contents) {
    return;
  }
  if (HoldPopupReport(contents, base::BindOnce(&Window::ReportTabOpened, weak_factory_.GetWeakPtr(),
                                               tab, opener, foreground, split_with, popup,
                                               popup_placed, made_for))) {
    return;
  }
  content::WebContents* opened_by = opener ? Tab::FromId(opener) : nullptr;
  const Tab* pressed = opened_by ? Tab::FromWebContents(opened_by) : nullptr;
  if (pressed && !pressed->last_press_at().is_null()) {
    const base::TimeDelta since = base::TimeTicks::Now() - pressed->last_press_at();
    if (since < base::Seconds(3)) {
      fprintf(stderr, "browser: tab %llu listed +%.2f ms after the press in tab %llu\n",
              static_cast<unsigned long long>(tab), since.InMillisecondsF(),
              static_cast<unsigned long long>(opener));
    }
  }
  Space* space = SpaceForOpened(contents, opener, made_for);
  if (!space) {
    CloseTab(tab, true);
    return;
  }
  space->Add(tab, opener, foreground);
  const bool split = split_with && space->Split(tab, split_with, Tab::PageUrl(Tab::FromId(tab)),
                                                false);
  if (foreground && space->id() == space_) {
    Select(tab);
  }
  if (split) {
    PanesChanged();
  }
  if (popup && Host().tab_popup) {
    Host().tab_popup(Host().context, id_, tab, opener, *popup, popup_placed);
  }
  if (Host().tab_opened) {
    Host().tab_opened(Host().context, id_, tab, opener, foreground);
  }
}

}
