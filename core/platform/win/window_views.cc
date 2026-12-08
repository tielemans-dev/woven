#include "browser_core/platform/window_views.h"

#include <windows.h>

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/auto_reset.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/location.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/numerics/safe_conversions.h"
#include "base/scoped_multi_source_observation.h"
#include "base/scoped_observation.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/alt_tap_rule.h"
#include "browser_core/dialog_keys.h"
#include "browser_core/host.h"
#include "browser_core/page_edge_strips.h"
#include "browser_core/platform/focus_ring_aura.h"
#include "browser_core/session.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/installer/util/install_util.h"
#include "chrome/installer/util/shell_util.h"
#include "content/public/browser/web_contents.h"
#include "ui/aura/client/focus_change_observer.h"
#include "ui/aura/client/focus_client.h"
#include "ui/aura/client/window_types.h"
#include "ui/aura/env.h"
#include "ui/aura/env_observer.h"
#include "ui/aura/window.h"
#include "ui/aura/window_observer.h"
#include "ui/aura/window_tracker.h"
#include "ui/aura/window_tree_host.h"
#include "ui/base/ime/input_method.h"
#include "ui/base/win/hwnd_subclass.h"
#include "ui/base/win/shell.h"
#include "ui/display/win/screen_win.h"
#include "ui/gfx/geometry/insets.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "ui/gfx/geometry/transform.h"
#include "ui/views/focus/native_view_focus_manager.h"
#include "ui/views/widget/desktop_aura/desktop_native_widget_aura.h"
#include "ui/views/widget/native_widget_aura.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_observer.h"
#include "ui/views/win/hwnd_util.h"
#include "ui/views/window/non_client_view.h"

namespace browser_core::platform {

namespace {

std::string Describe(aura::Window* window) {
  if (!window) {
    return "nothing";
  }
  views::Widget* widget = views::Widget::GetWidgetForNativeView(window);
  return (widget ? widget->GetName() : std::string("no widget")) + " / " + window->GetName();
}

std::string ClassOf(HWND hwnd) {
  char name[64] = "";
  if (hwnd) {
    GetClassNameA(hwnd, name, sizeof(name));
  }
  return name;
}

class PopupLog : public views::NativeViewFocusChangeListener,
                 public aura::EnvObserver,
                 public aura::WindowObserver {
 public:
  PopupLog() {
    views::NativeViewFocusManager::GetInstance()->AddFocusChangeListener(this);
    aura::Env::GetInstance()->AddObserver(this);
  }

  void OnNativeFocusChanged(gfx::NativeView focused_now) override {
    VLOG(1) << "native focus now " << Describe(focused_now);
  }

  void OnWindowInitialized(aura::Window* window) override {
    if (window->GetType() == aura::client::WINDOW_TYPE_POPUP ||
        window->GetType() == aura::client::WINDOW_TYPE_MENU) {
      popups_.insert(window);
      window->AddObserver(this);
    }
  }

  void OnWindowVisibilityChanged(aura::Window* window, bool visible) override {
    if (popups_.contains(window)) {
      VLOG(1) << "popup " << Describe(window) << (visible ? " shown at " : " hidden at ")
              << window->GetBoundsInScreen().ToString();
    }
  }

  void OnWindowDestroying(aura::Window* window) override {
    if (popups_.erase(window)) {
      window->RemoveObserver(this);
    }
  }

 private:
  std::set<raw_ptr<aura::Window>> popups_;
};

void ShowInactive(views::Widget* holder) {
  if (holder->IsVisible()) {
    return;
  }
  HWND hwnd = views::HWNDForWidget(holder);
  const LONG_PTR style = GetWindowLongPtr(hwnd, GWL_EXSTYLE);
  SetWindowLongPtr(hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE);
  holder->ShowInactive();
  SetWindowLongPtr(hwnd, GWL_EXSTYLE, style);
}

namespace alt_taps {

alt_tap_rule::AltTaps<HWND>& Taps() {
  static alt_tap_rule::AltTaps<HWND> taps;
  return taps;
}

bool Held(int key) {
  return (GetKeyState(key) & 0x8000) != 0;
}

bool PointerPressed(UINT message) {
  switch (message) {
    case WM_LBUTTONDOWN:
    case WM_LBUTTONDBLCLK:
    case WM_RBUTTONDOWN:
    case WM_RBUTTONDBLCLK:
    case WM_MBUTTONDOWN:
    case WM_MBUTTONDBLCLK:
    case WM_XBUTTONDOWN:
    case WM_XBUTTONDBLCLK:
    case WM_NCLBUTTONDOWN:
    case WM_NCRBUTTONDOWN:
    case WM_NCMBUTTONDOWN:
    case WM_NCXBUTTONDOWN:
    case WM_MOUSEWHEEL:
    case WM_MOUSEHWHEEL:
    case WM_POINTERDOWN:
      return true;
  }
  return false;
}

bool InUI(HWND root, HWND hwnd);

void Tap(HWND root) {
  if (!Host().window_option_tapped) {
    return;
  }
  for (Window* window : Window::All()) {
    if (window->widget() && views::HWNDForWidget(window->widget()) == root) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce([](bc_id id) { Host().window_option_tapped(Host().context, id); },
                         window->id()));
    }
  }
}

void Take(const MSG& msg) {
  const HWND root = msg.hwnd ? GetAncestor(msg.hwnd, GA_ROOT) : nullptr;
  switch (msg.message) {
    case WM_KEYDOWN:
    case WM_SYSKEYDOWN:
      Taps().KeyDown(root, msg.wParam == VK_MENU, (msg.lParam & (1 << 30)) != 0,
                     Held(VK_CONTROL) || Held(VK_SHIFT) || Held(VK_LWIN) || Held(VK_RWIN));
      break;
    case WM_KEYUP:
    case WM_SYSKEYUP:
      if (msg.wParam == VK_MENU &&
          Taps().KeyUp(root, true, InUI(root, msg.hwnd)) == alt_tap_rule::Up::kTap) {
        Tap(root);
      }
      break;
    default:
      if (PointerPressed(msg.message)) {
        Taps().Pointer();
      }
  }
}

LRESULT CALLBACK Heard(int code, WPARAM removed, LPARAM msg) {
  if (code == HC_ACTION && removed == PM_REMOVE) {
    Take(*reinterpret_cast<const MSG*>(msg));
  }
  return CallNextHookEx(nullptr, code, removed, msg);
}

void Watch() {
  static HHOOK hook = SetWindowsHookExW(WH_GETMESSAGE, Heard, nullptr, GetCurrentThreadId());
  (void)hook;
}

void Deactivated(HWND root) {
  Taps().Deactivated(root);
}

bool KeyMenu(HWND hwnd, UINT message, WPARAM w_param, LPARAM l_param, LRESULT* result) {
  if (message != WM_SYSCOMMAND || (w_param & 0xFFF0) != SC_KEYMENU || l_param != 0) {
    return false;
  }
  const HWND root = GetAncestor(hwnd, GA_ROOT);
  if (Taps().PageLeftAlt(root)) {
    Tap(root);
  }
  *result = 0;
  return true;
}

}

class PaneKeyboard : public aura::client::FocusChangeObserver,
                     public ui::HWNDMessageFilter,
                     public views::WidgetObserver {
 public:
  PaneKeyboard(views::Widget* widget, base::RepeatingClosure took_keyboard)
      : widget_(widget),
        hwnd_(views::HWNDForWidget(widget)),
        client_(aura::client::GetFocusClient(widget->GetNativeView())),
        took_keyboard_(std::move(took_keyboard)) {
    if (client_) {
      client_->AddObserver(this);
    }
    ui::HWNDSubclass::AddFilterToTarget(hwnd_, this);
    observation_.Observe(widget);
  }

  ~PaneKeyboard() override { Stop(); }

  void OnWindowFocused(aura::Window* gained_focus, aura::Window*) override {
    if (gained_focus) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(&PaneKeyboard::PageFocusedWithKeyboard, weak_factory_.GetWeakPtr()));
    }
    const bool take =
        gained_focus && GetFocus() != hwnd_ && GetActiveWindow() == GetAncestor(hwnd_, GA_ROOT);
    VLOG(1) << "pane " << hwnd_ << " focuses " << Describe(gained_focus)
            << (take ? ", taking the keyboard" : "");
    if (!take) {
      return;
    }
    {
      base::AutoReset<bool> taking(&taking_, true);
      SetFocus(hwnd_);
    }
    if (!HasKeyboard()) {
      VLOG(1) << "pane " << hwnd_ << " couldn't take the keyboard, which " << GetFocus() << " "
              << ClassOf(GetFocus()) << " has";
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(&PaneKeyboard::LetGoWithoutKeyboard, weak_factory_.GetWeakPtr()));
    }
  }

  bool FilterMessage(HWND hwnd,
                     UINT message,
                     WPARAM w_param,
                     LPARAM l_param,
                     LRESULT* result) override {
    if (alt_taps::KeyMenu(hwnd, message, w_param, l_param, result)) {
      return true;
    }
    ui::InputMethod* input_method = widget_->GetInputMethod();
    if (message == WM_SETFOCUS) {
      took_keyboard_.Run();
      if (input_method) {
        input_method->OnFocus();
      }
      aura::Window* focused = client_ && !taking_ ? client_->GetFocusedWindow() : nullptr;
      VLOG(1) << "pane " << hwnd_ << " has the keyboard"
              << (focused ? ", focusing again " + Describe(focused) : std::string());
      if (focused) {
        aura::WindowTracker tracker;
        tracker.Add(focused);
        client_->FocusWindow(nullptr);
        if (tracker.Contains(focused)) {
          client_->FocusWindow(focused);
        }
      }
    } else if (message == WM_KILLFOCUS) {
      HWND to = reinterpret_cast<HWND>(w_param);
      if (to && IsChild(hwnd_, to)) {
        return false;
      }
      VLOG(1) << "pane " << hwnd_ << " loses the keyboard to " << to << " " << ClassOf(to)
              << ", blurring its page";
      if (input_method) {
        input_method->OnBlur();
      }
      if (client_) {
        client_->FocusWindow(nullptr);
      }
    }
    return false;
  }

  void OnWidgetDestroying(views::Widget*) override { Stop(); }

  void OnWidgetBoundsChanged(views::Widget*, const gfx::Rect& bounds) override {
    VLOG(1) << "pane " << hwnd_ << " bounds now " << bounds.ToString();
  }

 private:
  void Stop() {
    if (client_) {
      client_->RemoveObserver(this);
      client_ = nullptr;
    }
    ui::HWNDSubclass::RemoveFilterFromAllTargets(this);
    observation_.Reset();
  }

  bool HasKeyboard() const {
    HWND focus = GetFocus();
    return focus && (focus == hwnd_ || IsChild(hwnd_, focus));
  }

  void PageFocusedWithKeyboard() {
    if (client_ && HasKeyboard()) {
      dialog_keys::PageViewFocused(client_->GetFocusedWindow());
    }
  }

  void LetGoWithoutKeyboard() {
    if (client_ && !HasKeyboard()) {
      VLOG(1) << "pane " << hwnd_ << " blurs its page, without the keyboard";
      client_->FocusWindow(nullptr);
    }
  }

  raw_ptr<views::Widget> widget_;
  HWND hwnd_;
  raw_ptr<aura::client::FocusClient> client_;
  base::RepeatingClosure took_keyboard_;
  bool taking_ = false;
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
  base::WeakPtrFactory<PaneKeyboard> weak_factory_{this};
};

namespace presses {

HHOOK g_hook = nullptr;
int g_waiting = 0;
HWND g_pressed = nullptr;

LRESULT CALLBACK Sent(int code, WPARAM own, LPARAM sent) {
  const auto* message = reinterpret_cast<const CWPSTRUCT*>(sent);
  if (code != HC_ACTION) {
    return CallNextHookEx(nullptr, code, own, sent);
  }
  const UINT told = LOWORD(message->wParam);
  if (message->message == WM_MOUSEACTIVATE ||
      (message->message == WM_PARENTNOTIFY &&
       (told == WM_LBUTTONDOWN || told == WM_RBUTTONDOWN || told == WM_MBUTTONDOWN ||
        told == WM_XBUTTONDOWN) &&
       GetAncestor(message->hwnd, GA_ROOT) != message->hwnd)) {
    g_pressed = message->hwnd;
  }
  return CallNextHookEx(nullptr, code, own, sent);
}

void Wait(HWND root) {
  if (g_pressed && GetAncestor(g_pressed, GA_ROOT) == root) {
    g_pressed = nullptr;
  }
  if (g_waiting++ == 0) {
    g_pressed = nullptr;
    g_hook = SetWindowsHookExW(WH_CALLWNDPROC, Sent, nullptr, GetCurrentThreadId());
  }
}

void StopWaiting() {
  if (--g_waiting == 0) {
    UnhookWindowsHookEx(std::exchange(g_hook, nullptr));
    g_pressed = nullptr;
  }
}

HWND Pressed(HWND root) {
  return g_pressed && GetAncestor(g_pressed, GA_ROOT) == root ? std::exchange(g_pressed, nullptr)
                                                              : nullptr;
}

}

std::vector<base::OnceClosure>& OverlayLetGo() {
  static base::NoDestructor<std::vector<base::OnceClosure>> let_go;
  return *let_go;
}
HWINEVENTHOOK g_front_changes = nullptr;

void CALLBACK FrontChanged(HWINEVENTHOOK, DWORD, HWND, LONG, LONG, DWORD, DWORD) {
  UnhookWinEvent(std::exchange(g_front_changes, nullptr));
  for (base::OnceClosure& each : std::exchange(OverlayLetGo(), {})) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(each));
  }
}

struct Slot {
  std::unique_ptr<views::Widget> widget;
  std::unique_ptr<PaneKeyboard> keyboard;
  raw_ptr<aura::Window> page = nullptr;
  raw_ptr<aura::Window> devtools = nullptr;
  raw_ptr<aura::Window> strips_page = nullptr;
  raw_ptr<aura::Window> strips_devtools = nullptr;
  gfx::Insets insets;
  gfx::Rect page_in_devtools;
  bool bottom_corners_only = false;
  std::optional<double> corner_radius;
};

struct Drawn {
  float scale = 1;
  gfx::PointF about;
  float opacity = 1;
};

using Staying = std::vector<aura::Window*>;

gfx::Insets InsetsOf(const gfx::Rect& frame, const gfx::Size& window) {
  return gfx::Insets::TLBR(frame.y(), frame.x(), window.height() - frame.bottom(),
                           window.width() - frame.right());
}

class EdgeStrips : public ui::HWNDMessageFilter {
 public:
  EdgeStrips() = default;
  EdgeStrips(const EdgeStrips&) = delete;
  EdgeStrips& operator=(const EdgeStrips&) = delete;
  ~EdgeStrips() override { ui::HWNDSubclass::RemoveFilterFromAllTargets(this); }

  void Watch(HWND pane) {
    Add(pane);
    EnumChildWindows(pane, &EdgeStrips::Each, reinterpret_cast<LPARAM>(this));
  }

  bool FilterMessage(HWND hwnd, UINT message, WPARAM w_param, LPARAM l_param,
                     LRESULT* result) override {
    if (message == WM_PARENTNOTIFY && LOWORD(w_param) == WM_CREATE) {
      Add(reinterpret_cast<HWND>(l_param));
      return false;
    }
    if (message != WM_NCHITTEST) {
      return false;
    }
    HWND root = GetAncestor(hwnd, GA_ROOT);
    if (!root) {
      return false;
    }
    POINT at{static_cast<short>(LOWORD(l_param)), static_cast<short>(HIWORD(l_param))};
    ScreenToClient(root, &at);
    RECT client{};
    GetClientRect(root, &client);
    const double strip =
        kPageEdgeStrip * GetDpiForWindow(root) / static_cast<double>(USER_DEFAULT_SCREEN_DPI);
    if (InPageEdgeStrip(at.x, client.right, strip, EdgeSides::kBoth)) {
      *result = HTTRANSPARENT;
      return true;
    }
    return false;
  }

 private:
  static BOOL CALLBACK Each(HWND child, LPARAM strips) {
    reinterpret_cast<EdgeStrips*>(strips)->Add(child);
    return TRUE;
  }

  void Add(HWND window) {
    if (window && GetWindowThreadProcessId(window, nullptr) == GetCurrentThreadId()) {
      ui::HWNDSubclass::AddFilterToTarget(window, this);
    }
  }
};

class WindowViews;

std::map<views::Widget*, std::unique_ptr<WindowViews>>& AllWindowViews();

class WindowViews : public views::WidgetObserver,
                    public aura::WindowObserver,
                    public ui::HWNDMessageFilter {
 public:
  WindowViews(views::Widget* widget, HWND ui) : widget_(widget), ui_(ui) {
    observation_.Observe(widget);
    ui::HWNDSubclass::AddFilterToTarget(window(), this);
    alt_taps::Watch();
  }

  ~WindowViews() override {
    ui::HWNDSubclass::RemoveFilterFromAllTargets(this);
    if (std::exchange(in_back_, false)) {
      presses::StopWaiting();
    }
  }

  HWND window() const { return views::HWNDForWidget(widget_); }
  HWND ui() const { return ui_; }
  std::vector<Slot>& panes() { return panes_; }
  Slot& side_panel() { return side_panel_; }
  Slot& preview() { return preview_; }
  FocusRing& ring() { return ring_; }
  double corner_radius() const { return corner_radius_; }
  void set_corner_radius(double radius) { corner_radius_ = radius; }
  bool held() const { return held_; }
  void set_held(bool held) { held_ = held; }
  bool ui_holds_for_page() const { return ui_holds_for_page_; }
  void set_ui_holds_for_page(bool holds) { ui_holds_for_page_ = holds; }

  views::Widget* WidgetFor(Slot& slot) {
    if (!slot.widget) {
      slot.widget = std::make_unique<views::Widget>();
      views::Widget::InitParams params(views::Widget::InitParams::CLIENT_OWNS_WIDGET,
                                       views::Widget::InitParams::TYPE_CONTROL);
      params.child = true;
      params.parent = widget_->GetNativeView();
      params.activatable = views::Widget::InitParams::Activatable::kYes;
      params.native_widget = new views::DesktopNativeWidgetAura(slot.widget.get());
      params.name = "BrowserCorePane";
      slot.widget->Init(std::move(params));
      views::NativeWidgetAura::RegisterNativeWidgetForWindow(
          widget_->native_widget_private(), slot.widget->GetNativeView()->GetRootWindow());
      slot.keyboard = std::make_unique<PaneKeyboard>(
          slot.widget.get(),
          base::BindRepeating(&WindowViews::PaneTookKeyboard, base::Unretained(this),
                              slot.widget.get()));
    }
    return slot.widget.get();
  }

  void PaneTookKeyboard(views::Widget* holder) {
    set_ui_holds_for_page(false);
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&WindowViews::PaneKeptKeyboard, weak_factory_.GetWeakPtr(),
                                  holder->GetWeakPtr()));
  }

  void PaneKeptKeyboard(base::WeakPtr<views::Widget> holder) {
    const HWND pane = holder ? views::HWNDForWidget(holder.get()) : nullptr;
    const HWND focus = GetFocus();
    if (!pane || !focus || (focus != pane && !IsChild(pane, focus))) {
      return;
    }
    for (Window* window : Window::All()) {
      if (window->widget() != widget_) {
        continue;
      }
      content::WebContents* shown = Tab::FromId(window->selected());
      if (shown && holder->GetNativeView()->Contains(shown->GetNativeView())) {
        dialog_keys::PageFocused(shown);
      }
    }
  }

  HWND ShownPane() {
    for (Window* window : Window::All()) {
      if (window->widget() != widget_) {
        continue;
      }
      content::WebContents* shown = Tab::FromId(window->selected());
      if (!shown) {
        return nullptr;
      }
      for (Slot& slot : panes_) {
        if (slot.widget && slot.widget->GetNativeView()->Contains(shown->GetNativeView())) {
          HWND pane = views::HWNDForWidget(slot.widget.get());
          return IsWindowVisible(pane) ? pane : nullptr;
        }
      }
    }
    return nullptr;
  }

  HWND ChildHolding(HWND hwnd) const {
    if (!hwnd || !IsChild(window(), hwnd)) {
      return nullptr;
    }
    while (GetParent(hwnd) != window()) {
      hwnd = GetParent(hwnd);
    }
    return hwnd;
  }

  static void Detach(aura::Window* holder, aura::Window* view, const Staying& staying) {
    if (holder && view && view->parent() == holder) {
      if (!std::ranges::contains(staying, view)) {
        view->Hide();
      }
      holder->RemoveChild(view);
    }
  }

  void Keep(Slot& slot, aura::Window* page, aura::Window* devtools) {
    for (aura::Window* view : {page, devtools}) {
      if (view && !kept_.IsObservingSource(view)) {
        kept_.AddObservation(view);
      }
    }
    slot.page = page;
    slot.devtools = devtools;
  }

  void Empty(Slot& slot, const Staying& staying = {}) {
    aura::Window* holder = slot.widget ? slot.widget->GetNativeView() : nullptr;
    Detach(holder, slot.page, staying);
    Detach(holder, slot.devtools, staying);
    slot.page = nullptr;
    slot.devtools = nullptr;
    slot.strips_page = nullptr;
    slot.strips_devtools = nullptr;
    if (slot.widget) {
      slot.widget->Hide();
    }
  }

  base::ScopedClosureRunner DrawUnseen(aura::Window* page) {
    aura::Window* content = widget_->GetNativeView();
    page->Hide();
    content->AddChild(page);
    content->StackChildAtBottom(page);
    unseen_.Add(page);
    auto tracked = std::make_unique<aura::WindowTracker>();
    tracked->Add(page);
    return base::ScopedClosureRunner(base::BindOnce(
        [](base::WeakPtr<WindowViews> views, std::unique_ptr<aura::WindowTracker> tracked) {
          if (views && !tracked->windows().empty()) {
            views->Unsee(tracked->windows().front());
          }
        },
        weak_factory_.GetWeakPtr(), std::move(tracked)));
  }

  void Unsee(aura::Window* page) {
    if (!unseen_.Contains(page)) {
      return;
    }
    unseen_.Remove(page);
    if (page->parent() == widget_->GetNativeView()) {
      widget_->GetNativeView()->RemoveChild(page);
    }
  }

  float UIScale() const {
    const UINT dpi = dpi_ ? dpi_ : GetDpiForWindow(window());
    return dpi ? dpi / static_cast<float>(USER_DEFAULT_SCREEN_DPI) : 1;
  }

  static float PageScale(const Slot& slot) {
    return slot.widget->GetNativeView()->GetHost()->device_scale_factor();
  }

  gfx::Size ContentSize() const {
    RECT client;
    GetClientRect(window(), &client);
    return gfx::ScaleToFlooredSize(gfx::Size(client.right, client.bottom), 1 / UIScale());
  }

  void SizeUI() {
    RECT client;
    GetClientRect(window(), &client);
    SetWindowPos(ui_, HWND_BOTTOM, 0, 0, client.right, client.bottom,
                 SWP_NOACTIVATE | SWP_NOOWNERZORDER);
  }

  void LayOut() {
    SizeUI();
    const float scale = UIScale();
    const gfx::Size size = ContentSize();
    for (Slot& slot : panes_) {
      LayOut(slot, size, scale);
    }
    LayOut(side_panel_, size, scale);
    LayOut(preview_, size, scale);
    ring_.Fit();
  }

  void LayOut(Slot& slot, const gfx::Size& window_size, float scale) {
    if (!slot.widget || !slot.page) {
      return;
    }
    gfx::Rect frame(window_size);
    frame.Inset(slot.insets);
    const gfx::Rect pixels = gfx::ScaleToEnclosingRect(frame, scale);
    HWND hwnd = views::HWNDForWidget(slot.widget.get());
    SetWindowPos(hwnd, HWND_TOP, pixels.x(), pixels.y(), pixels.width(), pixels.height(),
                 SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    if (slot.strips_page != slot.page || slot.strips_devtools != slot.devtools) {
      edge_strips_.Watch(hwnd);
      slot.strips_page = slot.page;
      slot.strips_devtools = slot.devtools;
    }
    const float to_page = scale / PageScale(slot);
    const gfx::Rect bounds =
        gfx::ScaleToEnclosingRectIgnoringError(gfx::Rect(pixels.size()), 1 / PageScale(slot));
    if (slot.devtools) {
      slot.devtools->SetBounds(bounds);
      gfx::Rect page = gfx::ScaleToEnclosingRectIgnoringError(slot.page_in_devtools, to_page);
      page.Intersect(bounds);
      slot.page->SetBounds(page);
    } else {
      slot.page->SetBounds(bounds);
    }
    double radius = slot.corner_radius.value_or(corner_radius_);
    gfx::Rect shown(pixels.size());
    if (&slot == &preview_) {
      shown = DrawnIn(frame, scale, to_page, shown);
      radius *= preview_drawn_.scale;
    }
    const int diameter = base::ClampRound(2 * radius * scale);
    HRGN region = shown.IsEmpty() ? CreateRectRgn(0, 0, 0, 0)
                                  : CreateRoundRectRgn(shown.x(), shown.y(), shown.right() + 1,
                                                       shown.bottom() + 1, diameter, diameter);
    if (slot.bottom_corners_only) {
      HRGN top = CreateRectRgn(0, 0, pixels.width(), pixels.height() / 2);
      CombineRgn(region, region, top, RGN_OR);
      DeleteObject(top);
    }
    HRGN current = CreateRectRgn(0, 0, 0, 0);
    const bool same = GetWindowRgn(hwnd, current) != ERROR && EqualRgn(current, region);
    DeleteObject(current);
    if (same) {
      DeleteObject(region);
    } else {
      SetWindowRgn(hwnd, region, TRUE);
    }
  }

  void ShowPreview(aura::Window* page, const gfx::Rect& frame, double corner_radius) {
    views::Widget* holder = WidgetFor(preview_);
    aura::Window* parent = holder->GetNativeView();
    if (preview_.page != page) {
      Empty(preview_);
      preview_drawn_ = Drawn();
      if (page->parent()) {
        page->parent()->RemoveChild(page);
      }
      parent->AddChild(page);
      Keep(preview_, page, nullptr);
    }
    page->Show();
    preview_.corner_radius = corner_radius;
    preview_.insets = InsetsOf(frame, ContentSize());
    ShowInactive(holder);
    LayOut();
  }

  void DrawPreview(aura::Window* page, float scale, const gfx::PointF& about, float opacity) {
    if (preview_.page != page) {
      return;
    }
    preview_drawn_ = {scale, about, opacity};
    LayOut(preview_, ContentSize(), UIScale());
  }

  gfx::Rect DrawnIn(const gfx::Rect& frame, float scale, float to_page, const gfx::Rect& pixels) {
    const Drawn& drawn = preview_drawn_;
    aura::Window* content = preview_.widget->GetNativeView();
    const float in_x = drawn.about.x() - frame.x();
    const float in_y = drawn.about.y() - frame.y();
    gfx::Transform transform;
    if (drawn.scale != 1) {
      transform.Translate(in_x * to_page, in_y * to_page);
      transform.Scale(drawn.scale, drawn.scale);
      transform.Translate(-in_x * to_page, -in_y * to_page);
    }
    if (content->transform() != transform) {
      content->SetTransform(transform);
    }
    content->layer()->SetOpacity(drawn.opacity);
    if (drawn.opacity <= 0) {
      return gfx::Rect();
    }
    if (drawn.scale == 1) {
      return pixels;
    }
    const gfx::RectF shown(in_x * (1 - drawn.scale), in_y * (1 - drawn.scale),
                           frame.width() * drawn.scale, frame.height() * drawn.scale);
    return gfx::ToEnclosingRect(gfx::ScaleRect(shown, scale));
  }

  void OnWindowDestroying(aura::Window* window) override {
    kept_.RemoveObservation(window);
    const bool preview_went = preview_.page == window;
    auto forget = [window](Slot& slot) {
      if (slot.page == window) {
        slot.page = nullptr;
      }
      if (slot.devtools == window) {
        slot.devtools = nullptr;
      }
      if (slot.strips_page == window) {
        slot.strips_page = nullptr;
      }
      if (slot.strips_devtools == window) {
        slot.strips_devtools = nullptr;
      }
    };
    std::ranges::for_each(panes_, forget);
    forget(side_panel_);
    forget(preview_);
    if (preview_went && preview_.widget) {
      preview_.widget->Hide();
    }
  }

  void OnWidgetBoundsChanged(views::Widget*, const gfx::Rect&) override {
    if (held_) {
      SizeUI();
    } else {
      LayOut();
    }
  }

  void OnWidgetDestroying(views::Widget* widget) override {
    ring_.Hide();
    for (Slot& slot : panes_) {
      Empty(slot);
    }
    Empty(side_panel_);
    Empty(preview_);
    while (!unseen_.windows().empty()) {
      Unsee(unseen_.windows().front());
    }
    panes_.clear();
    side_panel_ = Slot();
    preview_ = Slot();
    AllWindowViews().erase(widget);
  }

  bool FilterMessage(HWND hwnd,
                     UINT message,
                     WPARAM w_param,
                     LPARAM l_param,
                     LRESULT* result) override {
    if (message == WM_ENDSESSION && w_param) {
      chrome::SessionEnding();
      return false;
    }
    if (alt_taps::KeyMenu(hwnd, message, w_param, l_param, result)) {
      return true;
    }
    if (message == WM_ACTIVATE && LOWORD(w_param) == WA_INACTIVE) {
      alt_taps::Deactivated(hwnd);
      HWND focus = GetFocus();
      had_keyboard_ = focus && IsChild(hwnd, focus) ? focus : nullptr;
      pressed_ = nullptr;
      if (!std::exchange(in_back_, true)) {
        presses::Wait(hwnd);
      }
    } else if (message == WM_ACTIVATE) {
      pressed_ = ChildHolding(presses::Pressed(hwnd));
      if (std::exchange(in_back_, false)) {
        presses::StopWaiting();
      }
    } else if (message == WM_SETFOCUS) {
      HWND from = reinterpret_cast<HWND>(w_param);
      HWND had = std::exchange(had_keyboard_, nullptr);
      HWND pressed = std::exchange(pressed_, nullptr);
      if (had && from != hwnd && !(from && IsChild(hwnd, from)) && IsChild(hwnd, had) &&
          IsWindowVisible(had) && !(pressed && pressed != ChildHolding(had))) {
        SetFocus(had);
      }
    } else if (message == WM_SIZE) {
      if (w_param != SIZE_MINIMIZED && !GetFocus() && GetActiveWindow() == hwnd) {
        HWND had = std::exchange(had_keyboard_, nullptr);
        SetFocus(had && IsChild(hwnd, had) && IsWindowVisible(had) ? had : hwnd);
      }
      SizeChanged(w_param);
    } else if (message == WM_DPICHANGED) {
      dpi_ = LOWORD(w_param);
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(&WindowViews::ScaleChanged, weak_factory_.GetWeakPtr()));
    }
    return false;
  }

  void ScaleChanged() {
    if (held_) {
      SizeUI();
    } else {
      LayOut();
    }
  }

 private:
  void SizeChanged(WPARAM kind) {
    if (kind != SIZE_MINIMIZED && kind != SIZE_RESTORED && kind != SIZE_MAXIMIZED) {
      return;
    }
    const bool minimized = kind == SIZE_MINIMIZED;
    if (minimized != minimized_) {
      minimized_ = minimized;
      widget_->OnNativeWidgetVisibilityChanged(!minimized);
    }
  }

  raw_ptr<views::Widget> widget_;
  HWND ui_;
  std::vector<Slot> panes_;
  Slot side_panel_;
  Slot preview_;
  Drawn preview_drawn_;
  EdgeStrips edge_strips_;
  FocusRing ring_;
  double corner_radius_ = 0;
  bool held_ = false;
  bool ui_holds_for_page_ = false;
  HWND had_keyboard_ = nullptr;
  HWND pressed_ = nullptr;
  bool in_back_ = false;
  UINT dpi_ = 0;
  bool minimized_ = false;
  aura::WindowTracker unseen_;
  base::ScopedMultiSourceObservation<aura::Window, aura::WindowObserver> kept_{this};
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
  base::WeakPtrFactory<WindowViews> weak_factory_{this};
};

std::map<views::Widget*, std::unique_ptr<WindowViews>>& AllWindowViews() {
  static base::NoDestructor<std::map<views::Widget*, std::unique_ptr<WindowViews>>> all;
  return *all;
}

WindowViews* ViewsOf(views::Widget* widget) {
  auto it = AllWindowViews().find(widget);
  return it == AllWindowViews().end() ? nullptr : it->second.get();
}

bool alt_taps::InUI(HWND root, HWND hwnd) {
  for (const auto& entry : AllWindowViews()) {
    if (entry.second->window() == root) {
      HWND ui = entry.second->ui();
      return ui && hwnd && (hwnd == ui || IsChild(ui, hwnd));
    }
  }
  return false;
}

void Hold(aura::Window* parent, aura::Window* view, bool hidden) {
  if (view->parent() != parent) {
    if (view->parent()) {
      view->parent()->RemoveChild(view);
    }
    parent->AddChild(view);
  }
  if (hidden) {
    view->Hide();
  } else {
    view->Show();
  }
}

}

views::NativeWidget* NewNativeWidget(views::Widget* widget, base::RepeatingClosure) {
  return new views::DesktopNativeWidgetAura(widget);
}

void SetLittle(views::Widget*, bool) {}

void AddWindowViews(views::Widget* widget, void* ui_view) {
  HWND ui = static_cast<HWND>(ui_view);
  HWND window = views::HWNDForWidget(widget);
  ui::win::SetAppIdForWindow(ShellUtil::GetBrowserModelId(InstallUtil::IsPerUserInstall()), window);
  if (ui) {
    SetWindowLongPtr(ui, GWL_STYLE,
                     (GetWindowLongPtr(ui, GWL_STYLE) & ~WS_POPUP) | WS_CHILD | WS_VISIBLE);
    SetParent(ui, window);
  }
  if (VLOG_IS_ON(1)) {
    static base::NoDestructor<PopupLog> popup_log;
  }
  auto views = std::make_unique<WindowViews>(widget, ui);
  WindowViews* raw = views.get();
  AllWindowViews()[widget] = std::move(views);
  if (ui) {
    raw->LayOut();
  }
}

void ShowPages(views::Widget* widget,
               base::span<const Pane> panes,
               double corner_radius,
               size_t focused,
               uint32_t ring_color,
               std::optional<SidePanelPage> side_panel) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return;
  }
  views->set_corner_radius(corner_radius);
  views->set_held(false);
  const bool hidden = !widget->IsVisible() || IsIconic(views->window());
  const gfx::Size size = views->ContentSize();

  Staying staying;
  for (const Pane& pane : panes) {
    staying.push_back(pane.page);
    if (pane.devtools) {
      staying.push_back(pane.devtools->view);
    }
  }
  if (side_panel) {
    staying.push_back(side_panel->page);
  }

  Slot& preview = views->preview();
  if (preview.page && std::ranges::contains(staying, preview.page.get())) {
    views->Empty(preview, staying);
  }

  std::vector<Slot>& slots = views->panes();
  for (size_t i = panes.size(); i < slots.size(); ++i) {
    views->Empty(slots[i], staying);
  }
  if (slots.size() < panes.size()) {
    slots.resize(panes.size());
  }
  for (size_t i = 0; i < panes.size(); ++i) {
    const Pane& pane = panes[i];
    Slot& slot = slots[i];
    views::Widget* holder = views->WidgetFor(slot);
    aura::Window* parent = holder->GetNativeView();
    aura::Window* devtools = pane.devtools ? pane.devtools->view : nullptr;
    for (aura::Window* child : aura::Window::Windows(parent->children())) {
      if (child != pane.page && child != devtools) {
        WindowViews::Detach(parent, child, staying);
      }
    }
    if (devtools) {
      Hold(parent, devtools, hidden);
      slot.page_in_devtools = pane.devtools->page_frame;
    }
    const bool arrived = slot.page != pane.page;
    Hold(parent, pane.page, hidden);
    if (arrived && VLOG_IS_ON(1)) {
      views::Widget* top = views::Widget::GetTopLevelWidgetForNativeView(pane.page);
      views::Widget* root = top;
      while (root && root->parent()) {
        root = root->parent();
      }
      VLOG(1) << "pane " << i << " page " << Describe(pane.page) << ": top-level widget "
              << (top ? top->GetName() : std::string("none")) << ", in "
              << (root ? root->GetName() : std::string("none"));
    }
    if (devtools) {
      if (pane.devtools->page_under) {
        parent->StackChildBelow(pane.page, devtools);
      } else {
        parent->StackChildAbove(pane.page, devtools);
      }
    }
    views->Keep(slot, pane.page, devtools);
    slot.insets = InsetsOf(pane.frame, size);
    hidden ? holder->Hide() : ShowInactive(holder);
  }
  if (panes.size() > 1 && focused < panes.size()) {
    Slot& ringed = slots[focused];
    aura::Window* holder = views->WidgetFor(ringed)->GetNativeView();
    views->ring().Show(holder, ring_color,
                       corner_radius * views->UIScale() / WindowViews::PageScale(ringed));
  } else {
    views->ring().Hide();
  }

  Slot& panel = views->side_panel();
  if (side_panel) {
    views::Widget* holder = views->WidgetFor(panel);
    aura::Window* parent = holder->GetNativeView();
    for (aura::Window* child : aura::Window::Windows(parent->children())) {
      if (child != side_panel->page) {
        WindowViews::Detach(parent, child, staying);
      }
    }
    Hold(parent, side_panel->page, hidden);
    views->Keep(panel, side_panel->page, nullptr);
    panel.insets = InsetsOf(side_panel->frame, size);
    panel.bottom_corners_only = true;
    hidden ? holder->Hide() : ShowInactive(holder);
  } else {
    views->Empty(panel, staying);
  }
  views->LayOut();
}

void ScalePages(views::Widget*, double) {}

gfx::PointF LaidOutPagePoint(gfx::NativeView page, const gfx::PointF& point) {
  aura::WindowTreeHost* host = page ? page->GetHost() : nullptr;
  const HWND root = host ? GetAncestor(host->GetAcceleratedWidget(), GA_ROOT) : nullptr;
  for (const auto& each : AllWindowViews()) {
    if (root && each.second->window() == root) {
      return gfx::ScalePoint(point, host->device_scale_factor() / each.second->UIScale());
    }
  }
  return point;
}

void HoldPagesForResize(views::Widget* widget) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->set_held(true);
  }
}

bool PagesHeldForResize(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  return views && views->held();
}

void HidePages(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return;
  }
  for (Slot& slot : views->panes()) {
    if (slot.widget) {
      slot.widget->Hide();
    }
  }
  if (views->side_panel().widget) {
    views->side_panel().widget->Hide();
  }
}

void ShowPageIn(views::Widget* widget,
                gfx::NativeView page,
                void*,
                const gfx::Rect& frame,
                double corner_radius,
                base::OnceClosure) {
  WindowViews* views = widget ? ViewsOf(widget) : nullptr;
  if (views && page) {
    views->ShowPreview(page, frame, corner_radius);
  }
}

void DrawPageIn(views::Widget* widget,
                gfx::NativeView page,
                float scale,
                const gfx::PointF& about,
                float opacity) {
  WindowViews* views = widget ? ViewsOf(widget) : nullptr;
  if (views && page) {
    views->DrawPreview(page, scale, about, opacity);
  }
}

std::optional<std::pair<gfx::Rect, gfx::Rect>> DevToolsFrames(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return std::nullopt;
  }
  for (Slot& slot : views->panes()) {
    if (slot.widget && slot.page && slot.devtools && slot.devtools->IsVisible()) {
      gfx::Rect frame(views->ContentSize());
      frame.Inset(slot.insets);
      const gfx::Vector2d at = frame.OffsetFromOrigin();
      const float to_app = WindowViews::PageScale(slot) / views->UIScale();
      return std::pair(gfx::ScaleToRoundedRect(slot.devtools->bounds(), to_app) + at,
                       gfx::ScaleToRoundedRect(slot.page->bounds(), to_app) + at);
    }
  }
  return std::nullopt;
}

std::optional<gfx::Rect> FocusRingFrame(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return std::nullopt;
  }
  for (Slot& slot : views->panes()) {
    if (slot.widget && views->ring().In(slot.widget->GetNativeView())) {
      gfx::Rect frame(views->ContentSize());
      frame.Inset(slot.insets);
      return frame;
    }
  }
  return std::nullopt;
}

views::Widget* PageDialog(views::Widget* widget) {
  for (views::Widget* dialog : views::Widget::GetAllOwnedWidgets(widget->GetNativeView())) {
    if (dialog->IsVisible() && dialog->IsModal()) {
      return dialog;
    }
  }
  return nullptr;
}

std::optional<gfx::Rect> DialogFrame(views::Widget* widget) {
  views::Widget* dialog = PageDialog(widget);
  if (!dialog) {
    return std::nullopt;
  }
  gfx::Rect frame = dialog->GetWindowBoundsInScreen();
  frame.Offset(-widget->GetClientAreaBoundsInScreen().OffsetFromOrigin());
  if (dialog->non_client_view() && dialog->non_client_view()->frame_view()) {
    frame.Inset(dialog->non_client_view()->frame_view()->GetInsets());
  }
  WindowViews* views = ViewsOf(widget);
  const float to_app =
      views ? widget->GetNativeView()->GetHost()->device_scale_factor() / views->UIScale() : 1;
  return gfx::ScaleToRoundedRect(frame, to_app);
}

bool FocusSettledOnActivation() {
  return false;
}

namespace {

class PassThrough : public ui::HWNDMessageFilter, public views::WidgetObserver {
 public:
  explicit PassThrough(views::Widget* widget) {
    ui::HWNDSubclass::AddFilterToTarget(views::HWNDForWidget(widget), this);
    observation_.Observe(widget);
  }

  bool FilterMessage(HWND, UINT message, WPARAM, LPARAM, LRESULT* result) override {
    if (message != WM_NCHITTEST) {
      return false;
    }
    *result = HTTRANSPARENT;
    return true;
  }

  void OnWidgetDestroying(views::Widget*) override {
    ui::HWNDSubclass::RemoveFilterFromAllTargets(this);
    observation_.Reset();
    delete this;
  }

 private:
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
};

class OutlineMoves : public ui::HWNDMessageFilter {
 public:
  OutlineMoves(HWND window, base::RepeatingCallback<void(const gfx::Point&)> moved)
      : moved_(std::move(moved)) {
    ui::HWNDSubclass::AddFilterToTarget(window, this);
  }
  ~OutlineMoves() override { ui::HWNDSubclass::RemoveFilterFromAllTargets(this); }

  bool FilterMessage(HWND window, UINT message, WPARAM, LPARAM l_param, LRESULT*) override {
    if (message == WM_MOVING) {
      proposed_ = gfx::Rect(*reinterpret_cast<const RECT*>(l_param));
      moved_.Run(display::win::GetScreenWin()->ScreenToDIPRect(nullptr, *proposed_).origin());
    } else if (message == WM_EXITSIZEMOVE && proposed_) {
      RECT landed;
      ::GetWindowRect(window, &landed);
      display::win::ScreenWin* screen = display::win::GetScreenWin();
      LOG(ERROR) << "browser: outline move ended at " << proposed_->origin().ToString() << " ("
                 << screen->ScreenToDIPRect(nullptr, *proposed_).origin().ToString()
                 << " DIPs), the window at " << gfx::Rect(landed).origin().ToString() << " ("
                 << screen->ScreenToDIPRect(window, gfx::Rect(landed)).origin().ToString()
                 << " DIPs)";
    }
    return false;
  }

 private:
  base::RepeatingCallback<void(const gfx::Point&)> moved_;
  std::optional<gfx::Rect> proposed_;
};

}

base::ScopedClosureRunner WatchOutlineMoves(
    views::Widget* widget,
    base::RepeatingCallback<void(const gfx::Point&)> moved) {
  BOOL contents = TRUE;
  if (!SystemParametersInfo(SPI_GETDRAGFULLWINDOWS, 0, &contents, 0) || contents) {
    return base::ScopedClosureRunner();
  }
  return base::ScopedClosureRunner(base::DoNothingWithBoundArgs(
      std::make_unique<OutlineMoves>(views::HWNDForWidget(widget), std::move(moved))));
}

void PassPointerThrough(views::Widget* widget) {
  new PassThrough(widget);
}

std::optional<base::TimeTicks> PointerEventTime() {
  return std::nullopt;
}

bool PageDialogsInOwnWindow() {
  return true;
}

bool KeyboardForPage(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  HWND focus = GetFocus();
  if (!views || !focus || focus == views->window()) {
    return true;
  }
  if (focus == views->ui() || IsChild(views->ui(), focus)) {
    return views->ui_holds_for_page();
  }
  for (Slot& slot : views->panes()) {
    if (!slot.widget || focus != views::HWNDForWidget(slot.widget.get())) {
      continue;
    }
    aura::client::FocusClient* client =
        aura::client::GetFocusClient(slot.widget->GetNativeView());
    aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
    return !slot.devtools || !focused || !slot.devtools->Contains(focused);
  }
  return views->preview().widget && focus == views::HWNDForWidget(views->preview().widget.get());
}

void ReleaseKeyboard(views::Widget* widget) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->set_ui_holds_for_page(false);
    const HWND window = views->window();
    const HWND pane =
        GetActiveWindow() == window && !IsIconic(window) ? views->ShownPane() : nullptr;
    const HWND focus = GetFocus();
    const bool pane_has = focus && (focus == pane || IsChild(pane, focus));
    SetFocus(pane && !pane_has ? pane : window);
  }
}

bool EndKeyboardLoans(views::Widget*) {
  return false;
}

bool OverlayHasKeyboard(views::Widget* widget) {
  if (!widget) {
    return false;
  }
  const HWND window = views::HWNDForWidget(widget);
  for (HWND owner = GetWindow(GetForegroundWindow(), GW_OWNER); owner;
       owner = GetWindow(owner, GW_OWNER)) {
    if (owner == window) {
      return true;
    }
  }
  return false;
}

void WhenOverlayLetsGo(views::Widget* widget, base::OnceClosure let_go) {
  OverlayLetGo().push_back(std::move(let_go));
  if (!g_front_changes) {
    g_front_changes = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr,
                                      &FrontChanged, 0, 0, WINEVENT_OUTOFCONTEXT);
  }
}

void UITakesKeyboard(views::Widget* widget, bool until_page) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return;
  }
  HWND focus = GetFocus();
  const bool ui_had = focus && (focus == views->ui() || IsChild(views->ui(), focus));
  views->set_ui_holds_for_page(until_page && (views->ui_holds_for_page() || !ui_had));
}

void KeepKeyboard(views::Widget* widget, base::OnceClosure change) {
  WindowViews* views = ViewsOf(widget);
  HWND had = GetFocus();
  aura::WindowTracker focused;
  if (views) {
    for (Slot& slot : views->panes()) {
      if (slot.widget && had == views::HWNDForWidget(slot.widget.get())) {
        if (auto* client = aura::client::GetFocusClient(slot.widget->GetNativeView())) {
          if (aura::Window* window = client->GetFocusedWindow()) {
            focused.Add(window);
          }
        }
      }
    }
  }
  std::move(change).Run();
  if (!views || GetFocus() == had || !IsWindow(had) ||
      (had != views->window() && !IsChild(views->window(), had))) {
    return;
  }
  SetFocus(had);
  if (!focused.windows().empty()) {
    aura::Window* window = focused.windows().front();
    if (auto* client = aura::client::GetFocusClient(window)) {
      client->FocusWindow(window);
    }
  }
}

bool CanTile() {
  return false;
}

void ShowTile(content::WebContents*, void*, const gfx::Rect&, double, bool) {}

void ResizeTilePage(content::WebContents* contents, const gfx::Size& size) {
  contents->Resize(gfx::Rect(size));
}

void GiveAgentPageScreenOf(content::WebContents*, views::Widget*) {}

std::string DescribeTile(content::WebContents*) {
  return {};
}

void EndTile(content::WebContents*, bool) {}

void PlacedOutOfTile(content::WebContents*) {}

void ParkTile(content::WebContents*) {}

void HideTile(content::WebContents*, bool) {}

void TilePageChanged(content::WebContents*) {}

void StretchOnResize(content::RenderWidgetHostView*, bool) {
}

base::ScopedClosureRunner DrawUnseen(views::Widget* widget, gfx::NativeView page) {
  WindowViews* views = ViewsOf(widget);
  if (!views || !page || page->GetRootWindow()) {
    return base::ScopedClosureRunner();
  }
  return views->DrawUnseen(page);
}

}
