#include <windows.h>

#include <appmodel.h>
#include <propsys.h>
#include <windowsx.h>
#include <wtsapi32.h>

#include <commctrl.h>
#include <commdlg.h>
#include <dwmapi.h>
#include <msctf.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <shobjidl.h>
#include <wincodec.h>
#include <wrl/client.h>

#include <winrt/Windows.ApplicationModel.DataTransfer.h>
#include <winrt/Windows.Data.Xml.Dom.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Storage.Streams.h>
#include <winrt/Windows.UI.Notifications.h>

#include <algorithm>
#include <atomic>
#include <cstdarg>
#include <cmath>
#include <cstdio>
#include <ctime>
#include <functional>
#include <iterator>
#include <map>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "../host.h"

static bool Checked() {
  static const bool checked = GetEnvironmentVariableW(L"BROWSER_DRIVE", nullptr, 0) > 0 ||
                              GetEnvironmentVariableW(L"BROWSER_CHECK", nullptr, 0) > 0;
  return checked;
}

#pragma comment(lib, "shlwapi.lib")

extern "C" void browser_fade(void* hwnd, double from, double to, double seconds);
extern "C" void browser_fade_none(void*, double, double, double) {}
#pragma comment(linker, "/alternatename:browser_fade=browser_fade_none")
extern "C" void bc_window_focus_page(uint64_t window);
extern "C" void bc_window_focus_page_none(uint64_t) {}
#pragma comment(linker, "/alternatename:bc_window_focus_page=bc_window_focus_page_none")
extern "C" const char* host_floating_name(void* hwnd);
extern "C" bool browser_log_on(const char* area);
extern "C" void host_hide_menu_window(void);

namespace {

enum class Life : uint8_t { kHidden, kPlaced, kShown, kKey, kHiding };
enum class OverlayEvent : uint8_t {
  kShow,
  kHide,
  kFaded,
  kPressed,
  kClickedOutside,
  kScaleChanged,
  kDeviceLost,
  kMinimized,
  kRestored,
  kActivated,
  kDeactivated,
};
constexpr uint8_t kKeyboard = 1 << 0, kOverMinimized = 1 << 1, kLater = 1 << 2;
constexpr uint16_t kTakePointer = 1 << 0, kPlace = 1 << 1, kTellScale = 1 << 2,
                   kOnScreen = 1 << 3, kTakeKeyboard = 1 << 4, kLetGo = 1 << 5,
                   kOffScreen = 1 << 6, kGiveBack = 1 << 7, kDismiss = 1 << 10;

uint16_t Step(Life& life, OverlayEvent event, uint8_t flags = 0) {
  constexpr uint16_t kKeepOff = 1 << 8, kDraw = 1 << 9;
  const bool keyboard = flags & kKeyboard, minimized = flags & kOverMinimized, later = flags & kLater;
  const Life was = life;
  const bool on_screen = was == Life::kShown || was == Life::kKey || was == Life::kHiding;
  uint16_t actions = 0;
  switch (event) {
    case OverlayEvent::kShow:
      if (minimized) {
        if (was == Life::kPlaced) break;
        life = Life::kHidden;
        actions = kLetGo | kGiveBack | kOffScreen | kDismiss;
      } else if (later) {
        life = was == Life::kHidden || was == Life::kPlaced ? Life::kPlaced : was;
      } else if (was == Life::kKey) {
        actions = kPlace | kTellScale;
      } else if (keyboard) {
        life = Life::kKey;
        actions = kTakePointer | kPlace | kTellScale | kOnScreen | kTakeKeyboard;
      } else {
        life = Life::kShown;
        actions = kPlace | kTellScale | kOnScreen;
      }
      break;
    case OverlayEvent::kHide: {
      const bool fade = later;
      if (was == Life::kHidden || was == Life::kPlaced) {
        life = Life::kHidden;
      } else if (fade && was == Life::kHiding) {
      } else if (fade) {
        life = Life::kHiding;
        actions = kLetGo | kGiveBack;
      } else {
        life = Life::kHidden;
        actions = kLetGo | kGiveBack | kOffScreen;
      }
      break;
    }
    case OverlayEvent::kFaded:
      if (was == Life::kHiding) {
        life = Life::kHidden;
        actions = kLetGo | kGiveBack | kOffScreen;
      }
      break;
    case OverlayEvent::kPressed:
      break;
    case OverlayEvent::kClickedOutside:
      if (was == Life::kShown || was == Life::kKey) actions = kDismiss;
      break;
    case OverlayEvent::kScaleChanged:
      if (on_screen) actions = kTellScale;
      break;
    case OverlayEvent::kDeviceLost:
      if (on_screen) actions = kDraw;
      break;
    case OverlayEvent::kMinimized:
      if (was == Life::kShown || was == Life::kKey) {
        life = Life::kPlaced;
        actions = kLetGo;
      } else if (was == Life::kHiding) {
        life = Life::kHidden;
        actions = kLetGo;
      }
      break;
    case OverlayEvent::kRestored:
      if (was == Life::kPlaced) {
        life = Life::kShown;
        actions = kTellScale;
      } else if (was == Life::kHidden) {
        actions = kKeepOff;
      }
      break;
    case OverlayEvent::kActivated:
      if (was == Life::kShown) {
        life = Life::kKey;
        actions = kTakePointer;
      } else if (was != Life::kKey) {
        actions = kGiveBack;
      }
      break;
    case OverlayEvent::kDeactivated:
      if (was == Life::kKey) life = Life::kShown;
      break;
  }
  return actions;
}

bool Shows(Life life) {
  return life == Life::kPlaced || life == Life::kShown || life == Life::kKey;
}

bool OnScreen(Life life) {
  return life == Life::kShown || life == Life::kKey || life == Life::kHiding;
}

void LogIn(const char* area, const char* format, ...) {
  if (!browser_log_on(area)) {
    return;
  }
  char line[512];
  int length = snprintf(line, sizeof(line), "browser: [%s] ", area);
  va_list args;
  va_start(args, format);
  vsnprintf(line + length, sizeof(line) - length - 1, format, args);
  va_end(args);
  length = static_cast<int>(strlen(line));
  line[length] = '\n';
  fwrite(line, 1, length + 1, stderr);
}

std::string ClassName(HWND hwnd) {
  char name[64] = "none";
  if (hwnd) {
    GetClassNameA(hwnd, name, sizeof(name));
  }
  return name;
}

bool TabDialogOf(HWND hwnd, HWND root) {
  return hwnd && root && GetWindow(hwnd, GW_OWNER) == root && !host_floating_name(hwnd) &&
         ClassName(hwnd).rfind("Chrome_WidgetWin_", 0) == 0;
}

const char* FloatingName(HWND hwnd) {
  const char* name = host_floating_name(hwnd);
  return name ? name : "a floating window";
}

std::wstring Wide(const char* utf8) {
  if (!utf8) {
    return {};
  }
  const int length = MultiByteToWideChar(CP_UTF8, 0, utf8, -1, nullptr, 0);
  std::wstring wide(length > 0 ? length - 1 : 0, L'\0');
  if (length > 1) {
    MultiByteToWideChar(CP_UTF8, 0, utf8, -1, wide.data(), length);
  }
  return wide;
}

std::string Utf8(const std::wstring& wide) {
  const int length =
      WideCharToMultiByte(CP_UTF8, 0, wide.c_str(), -1, nullptr, 0, nullptr, nullptr);
  std::string utf8(length > 0 ? length - 1 : 0, '\0');
  if (length > 1) {
    WideCharToMultiByte(CP_UTF8, 0, wide.c_str(), -1, utf8.data(), length, nullptr, nullptr);
  }
  return utf8;
}

HWND Hwnd(void* view) {
  return static_cast<HWND>(view);
}

HWND Root(void* ui_view) {
  return ui_view ? GetAncestor(Hwnd(ui_view), GA_ROOT) : nullptr;
}

double Scale(HWND hwnd) {
  const UINT dpi = hwnd ? GetDpiForWindow(hwnd) : GetDpiForSystem();
  return (dpi ? dpi : 96) / 96.0;
}

void ContentSize(HWND root, double* width, double* height) {
  RECT client{};
  GetClientRect(root, &client);
  const double scale = Scale(root);
  *width = client.right / scale;
  *height = client.bottom / scale;
}

void WindowSize(HWND hwnd, double* width, double* height) {
  RECT rect{};
  GetWindowRect(hwnd, &rect);
  const double scale = Scale(hwnd);
  *width = (rect.right - rect.left) / scale;
  *height = (rect.bottom - rect.top) / scale;
}

UINT const kRunTask = WM_APP + 1;

LRESULT CALLBACK TaskProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
  if (message == kRunTask) {
    auto* task = reinterpret_cast<std::function<void()>*>(lparam);
    (*task)();
    delete task;
    return 0;
  }
  return DefWindowProcW(hwnd, message, wparam, lparam);
}

void Later(std::function<void()> task) {
  static HWND tasks = [] {
    WNDCLASSW window_class{};
    window_class.lpfnWndProc = TaskProc;
    window_class.hInstance = GetModuleHandleW(nullptr);
    window_class.lpszClassName = L"BrowserHostTasks";
    RegisterClassW(&window_class);
    return CreateWindowExW(0, window_class.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE,
                           nullptr, window_class.hInstance, nullptr);
  }();
  PostMessageW(tasks, kRunTask, 0, reinterpret_cast<LPARAM>(new std::function<void()>(task)));
}

std::map<UINT_PTR, std::function<void()>>& Timed() {
  static std::map<UINT_PTR, std::function<void()>> all;
  return all;
}

void CALLBACK TimedOut(HWND, UINT, UINT_PTR id, DWORD) {
  KillTimer(nullptr, id);
  auto timed = Timed().extract(id);
  if (!timed.empty()) {
    timed.mapped()();
  }
}

void After(double seconds, std::function<void()> task) {
  const UINT ms = static_cast<UINT>(std::lround(seconds * 1000));
  const UINT_PTR id = SetTimer(nullptr, 0, ms, TimedOut);
  if (id) {
    Timed()[id] = std::move(task);
  }
}

struct Floating {
  HWND hwnd = nullptr;
  const char* name = nullptr;
  bool mouse_through = false;
  std::optional<RECT> plate;
  void (*dismissed)(void) = nullptr;
  double margin_above = 0, margin_sides = 0, margin_below = 0;
  int fades = 0;
  int shows = 0;
  int overlay = -1;
  Life life = Life::kHidden;
  bool keyboard = false;
  std::optional<std::pair<double, double>> place;
  bool ui_closes = false;
  HWND keyboard_from = nullptr;
};

void LeaveOverlay(int index);
void DismissOverlay(int index);
void TooltipOverlayHiding(int index);

bool Pressed() {
  for (int button : {VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2}) {
    if (GetKeyState(button) < 0 || GetAsyncKeyState(button) < 0) {
      return true;
    }
  }
  return false;
}

std::map<HWND, Floating*>& FloatingByHwnd() {
  static std::map<HWND, Floating*> all;
  return all;
}

struct Menu {
  HWND hwnd = nullptr;
  bool (*pointer)(int, double, double) = nullptr;
  void (*dismissed)(void) = nullptr;
  bool (*choose)(const char*) = nullptr;
  Life life = Life::kHidden;
  RECT frame{};
  HWND browser = nullptr;
  HWND parent = nullptr;
  HWND had_keyboard = nullptr;
  bool give_back = true;
  unsigned showing = 0;
  bool resting = false;
  POINT rest{};
};
Menu g_menu;
HHOOK g_menu_mouse_hook = nullptr;
HHOOK g_menu_key_hook = nullptr;

void KeyboardFromHidden(HWND hwnd);
void TakePointer(HWND hwnd, uint16_t actions);
void TellScale(HWND hwnd);
void PutAway(HWND hwnd, HWND back, uint16_t actions);

bool HasMargin(const Floating& floating) {
  return floating.margin_above > 0 || floating.margin_sides > 0 || floating.margin_below > 0;
}

RECT PanelRect(const Floating& floating) {
  if (!HasMargin(floating)) {
    return RECT{};
  }
  RECT client{};
  GetClientRect(floating.hwnd, &client);
  const double scale = Scale(floating.hwnd);
  const long sides = std::lround(floating.margin_sides * scale);
  return RECT{sides, std::lround(floating.margin_above * scale), client.right - sides,
              client.bottom - std::lround(floating.margin_below * scale)};
}

void PanelSize(const Floating& floating, double* width, double* height) {
  WindowSize(floating.hwnd, width, height);
  *width -= 2 * floating.margin_sides;
  *height -= floating.margin_above + floating.margin_below;
}

void ClipToOwner(const Floating& floating) {
  HWND root = GetWindow(floating.hwnd, GW_OWNER);
  if (!HasMargin(floating) || !root) {
    return;
  }
  RECT frame{}, window{}, inside{};
  if (FAILED(DwmGetWindowAttribute(root, DWMWA_EXTENDED_FRAME_BOUNDS, &frame, sizeof frame))) {
    GetWindowRect(root, &frame);
  }
  GetWindowRect(floating.hwnd, &window);
  IntersectRect(&inside, &frame, &window);
  HRGN had = CreateRectRgn(0, 0, 0, 0);
  const bool clipped = GetWindowRgn(floating.hwnd, had) != ERROR;
  if (EqualRect(&inside, &window)) {
    DeleteObject(had);
    if (clipped) {
      SetWindowRgn(floating.hwnd, nullptr, IsWindowVisible(floating.hwnd));
    }
    return;
  }
  RECT panel = PanelRect(floating);
  MapWindowPoints(floating.hwnd, nullptr, reinterpret_cast<POINT*>(&panel), 2);
  OffsetRect(&panel, -window.left, -window.top);
  OffsetRect(&inside, -window.left, -window.top);
  HRGN shown = CreateRectRgnIndirect(&inside);
  HRGN own = CreateRectRgnIndirect(&panel);
  CombineRgn(shown, shown, own, RGN_OR);
  DeleteObject(own);
  const bool same = clipped && EqualRgn(had, shown);
  DeleteObject(had);
  if (same) {
    DeleteObject(shown);
    return;
  }
  SetWindowRgn(floating.hwnd, shown, IsWindowVisible(floating.hwnd));
}

LRESULT CALLBACK FloatingProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam,
                              UINT_PTR, DWORD_PTR data) {
  auto* floating = reinterpret_cast<Floating*>(data);
  switch (message) {
    case WM_NCCALCSIZE:
      if (wparam) {
        return 0;
      }
      break;
    case WM_WINDOWPOSCHANGING: {
      auto* pos = reinterpret_cast<WINDOWPOS*>(lparam);
      if (!OnScreen(floating->life)) {
        pos->flags &= ~SWP_SHOWWINDOW;
      }
      const int width = pos->cx, height = pos->cy;
      const LRESULT result = DefSubclassProc(hwnd, message, wparam, lparam);
      if (!(pos->flags & SWP_NOSIZE)) {
        pos->cx = width;
        pos->cy = height;
      }
      return result;
    }
    case WM_NCHITTEST:
      if (floating->mouse_through) {
        return HTTRANSPARENT;
      }
      if (floating->plate) {
        POINT at{GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
        ScreenToClient(hwnd, &at);
        if (!PtInRect(&*floating->plate, at)) {
          return HTTRANSPARENT;
        }
      }
      if (const RECT panel = PanelRect(*floating); !IsRectEmpty(&panel)) {
        POINT at{GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
        ScreenToClient(hwnd, &at);
        if (!PtInRect(&panel, at)) {
          return HTTRANSPARENT;
        }
      }
      break;
    case WM_WINDOWPOSCHANGED:
      if ((~reinterpret_cast<const WINDOWPOS*>(lparam)->flags) & (SWP_NOMOVE | SWP_NOSIZE)) {
        ClipToOwner(*floating);
      }
      break;
    case WM_MOUSEACTIVATE:
      if (floating->mouse_through ||
          (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE)) {
        return MA_NOACTIVATE;
      }
      break;
    case WM_SHOWWINDOW:
      if (lparam == SW_PARENTCLOSING) {
        PutAway(hwnd, nullptr, Step(floating->life, OverlayEvent::kMinimized));
      } else if (lparam == SW_PARENTOPENING &&
                 (Step(floating->life, OverlayEvent::kRestored) & kTellScale)) {
        TellScale(hwnd);
      }
      break;
    case WM_ACTIVATE:
      if (LOWORD(wparam) != WA_INACTIVE) {
        const uint16_t actions = Step(floating->life, OverlayEvent::kActivated);
        floating->keyboard = floating->life == Life::kKey;
        TakePointer(hwnd, actions);
        if (actions & kGiveBack) {
          KeyboardFromHidden(hwnd);
        }
      } else {
        Step(floating->life, OverlayEvent::kDeactivated);
      }
      if (LOWORD(wparam) == WA_INACTIVE && Shows(floating->life)) {
        const HWND to = reinterpret_cast<HWND>(lparam);
        LogIn("focus", "%s loses the keyboard to %p %s%s, pressed %d", FloatingName(hwnd),
              static_cast<void*>(to), ClassName(to).c_str(),
              to && to == GetWindow(hwnd, GW_OWNER) ? " (its browser window)" : "", Pressed());
        if (Shows(g_menu.life) && to == g_menu.hwnd) {
          break;
        }
        if (floating->keyboard && to && to == GetWindow(hwnd, GW_OWNER) && !Pressed()) {
          LogIn("focus", "%s takes the keyboard back", FloatingName(hwnd));
          break;
        }
        if (floating->keyboard && !Pressed() && TabDialogOf(to, GetWindow(hwnd, GW_OWNER))) {
          LogIn("focus", "%s takes the keyboard back from a tab's dialog", FloatingName(hwnd));
          Later([hwnd, to] {
            if (IsWindowVisible(hwnd) && GetForegroundWindow() == to) {
              SetForegroundWindow(hwnd);
              SetFocus(hwnd);
            }
          });
          break;
        }
        floating->keyboard = false;
        if (floating->overlay >= 0) {
          LeaveOverlay(floating->overlay);
        } else if (void (*dismissed)(void) = floating->dismissed) {
          Later([dismissed] { dismissed(); });
        }
      }
      break;
    case WM_CLOSE:
      if (floating->ui_closes) {
        break;
      }
      if (floating->overlay >= 0) {
        DismissOverlay(floating->overlay);
      } else if (void (*dismissed)(void) = floating->dismissed) {
        Later([dismissed] { dismissed(); });
      }
      return 0;
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}

void OffTaskbar(HWND hwnd) {
  SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & ~WS_EX_APPWINDOW);
}

void OwnShadow(HWND hwnd) {
  DWM_WINDOW_CORNER_PREFERENCE corners = DWMWCP_DONOTROUND;
  DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners, sizeof corners);
  DWMNCRENDERINGPOLICY policy = DWMNCRP_DISABLED;
  DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &policy, sizeof policy);
  DWM_SYSTEMBACKDROP_TYPE backdrop = DWMSBT_NONE;
  DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop, sizeof backdrop);
}

void Adopt(Floating& floating,
           void* view,
           const char* name,
           bool mouse_through,
           void (*dismissed)(void)) {
  floating.hwnd = Hwnd(view);
  floating.name = name;
  floating.mouse_through = mouse_through;
  floating.dismissed = dismissed;
  ShowWindow(floating.hwnd, SW_HIDE);
  OffTaskbar(floating.hwnd);
  SetWindowPos(floating.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
  if (mouse_through) {
    SetWindowLongPtrW(floating.hwnd, GWL_EXSTYLE,
                      GetWindowLongPtrW(floating.hwnd, GWL_EXSTYLE) | WS_EX_NOACTIVATE);
  }
  SetWindowSubclass(floating.hwnd, FloatingProc, 1, reinterpret_cast<DWORD_PTR>(&floating));
  RECT client{};
  GetClientRect(floating.hwnd, &client);
  SetWindowPos(floating.hwnd, nullptr, 0, 0, client.right, client.bottom,
               SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
  FloatingByHwnd()[floating.hwnd] = &floating;
  OwnShadow(floating.hwnd);
}

LRESULT CALLBACK FramelessProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam, UINT_PTR,
                               DWORD_PTR) {
  if (message == WM_NCCALCSIZE && wparam) {
    return 0;
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}

LRESULT CALLBACK PreviewWindowMade(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HCBT_CREATEWND) {
    const HWND hwnd = reinterpret_cast<HWND>(wparam);
    const LONG style = reinterpret_cast<CBT_CREATEWNDW*>(lparam)->lpcs->style;
    wchar_t name[16] = L"";
    GetClassNameW(hwnd, name, 16);
    if (!(style & (WS_THICKFRAME | WS_CHILD)) && wcscmp(name, L"Zed::Window") == 0) {
      SetWindowSubclass(hwnd, FramelessProc, 1, 0);
      OwnShadow(hwnd);
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void Forget(Floating& floating) {
  if (auto it = FloatingByHwnd().find(floating.hwnd);
      it != FloatingByHwnd().end() && it->second == &floating) {
    RemoveWindowSubclass(floating.hwnd, FloatingProc, 1);
    FloatingByHwnd().erase(it);
  }
}

void WatchOwner(HWND root);

HWND TopOwner(HWND hwnd) {
  while (HWND owner = GetWindow(hwnd, GW_OWNER)) {
    hwnd = owner;
  }
  return hwnd;
}

bool Topmost(HWND hwnd) {
  return GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST;
}

HWND InsertAfter(HWND hwnd) {
  HWND root = TopOwner(hwnd);
  if (root == hwnd) {
    return HWND_TOP;
  }
  for (HWND above = GetWindow(root, GW_HWNDPREV); above; above = GetWindow(above, GW_HWNDPREV)) {
    if (IsWindowVisible(above) && TopOwner(above) != root) {
      return Topmost(above) && !Topmost(hwnd) ? HWND_TOP : above;
    }
  }
  return HWND_TOP;
}

void SameBand(HWND hwnd) {
  HWND root = TopOwner(hwnd);
  const bool on_top = root != hwnd && Topmost(root);
  if (Topmost(hwnd) != on_top) {
    SetWindowPos(hwnd, on_top ? HWND_TOPMOST : HWND_NOTOPMOST, 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
  }
}

void TakePointer(HWND hwnd, uint16_t actions) {
  if (const HWND held = GetCapture(); (actions & kTakePointer) && held && held != hwnd) {
    ReleaseCapture();
  }
}

void TellScale(HWND hwnd) {
  SendMessageW(hwnd, WM_DPICHANGED_AFTERPARENT, 0, 0);
}

void PlaceAndShow(HWND hwnd, int x, int y, int width, int height, uint16_t actions) {
  TakePointer(hwnd, actions);
  SameBand(hwnd);
  const HWND after = InsertAfter(hwnd);
  if (actions & kPlace) {
    SetWindowPos(hwnd, after, x, y, width, height, SWP_NOACTIVATE);
  }
  if (actions & kTellScale) {
    TellScale(hwnd);
  }
  if (actions & kTakeKeyboard) {
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
  } else if ((actions & kOnScreen) && !IsWindowVisible(hwnd)) {
    SendMessageW(hwnd, WM_SHOWWINDOW, TRUE, 0);
    SetWindowPos(hwnd, after, 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
  }
}

bool AppInFront() {
  DWORD process = 0;
  GetWindowThreadProcessId(GetForegroundWindow(), &process);
  return process == GetCurrentProcessId();
}

void LogPanel(const Floating& floating) {
  HWND root = GetWindow(floating.hwnd, GW_OWNER);
  RECT browser{}, window{};
  if (FAILED(DwmGetWindowAttribute(root, DWMWA_EXTENDED_FRAME_BOUNDS, &browser, sizeof browser))) {
    GetWindowRect(root, &browser);
  }
  GetWindowRect(floating.hwnd, &window);
  const RECT panel = PanelRect(floating);
  const long x = window.left - browser.left, y = window.top - browser.top;
  fprintf(stderr, "browser: %s panel %ld %ld %ld %ld in its window %ld %ld %ld %ld\n",
          floating.name, x + panel.left, y + panel.top, panel.right - panel.left,
          panel.bottom - panel.top, x, y, window.right - window.left, window.bottom - window.top);
}

void Show(Floating& floating, void* ui_view, double left, double top, double width, double height,
          bool keyboard) {
  HWND root = Root(ui_view);
  if (!floating.hwnd || !root) {
    return;
  }
  double own_width, own_height;
  PanelSize(floating, &own_width, &own_height);
  width = (width < 0 ? own_width : width) + 2 * floating.margin_sides;
  height = (height < 0 ? own_height : height) + floating.margin_above + floating.margin_below;
  left -= floating.margin_sides;
  top -= floating.margin_above;
  const double scale = Scale(root);
  POINT origin{std::lround(left * scale), std::lround(top * scale)};
  ClientToScreen(root, &origin);
  SetWindowLongPtrW(floating.hwnd, GWLP_HWNDPARENT, reinterpret_cast<LONG_PTR>(root));
  WatchOwner(root);
  floating.place = std::pair{left, top};
  const bool take = keyboard && AppInFront();
  const uint16_t actions = Step(floating.life, OverlayEvent::kShow,
                                (take ? kKeyboard : 0) | (IsIconic(root) ? kOverMinimized : 0));
  PlaceAndShow(floating.hwnd, origin.x, origin.y, static_cast<int>(std::lround(width * scale)),
               static_cast<int>(std::lround(height * scale)), actions);
  ClipToOwner(floating);
  PutAway(floating.hwnd, root, actions);
  if (HasMargin(floating) && IsWindowVisible(floating.hwnd)) {
    LogPanel(floating);
  }
  if (!(actions & kDismiss)) {
    return;
  }
  if (floating.overlay >= 0) {
    LeaveOverlay(floating.overlay);
  } else if (void (*dismissed)(void) = floating.dismissed) {
    Later([dismissed] { dismissed(); });
  }
}

void LogShown(const Floating& floating, const char* what) {
  if (floating.hwnd && IsWindowVisible(floating.hwnd)) {
    fprintf(stderr, "browser: %s window shown\n", what);
  }
}

std::map<HWND, HWND>& FocusAfterOverlay() {
  static std::map<HWND, HWND> views;
  return views;
}

void GiveKeyboard(HWND to) {
  HWND focus = nullptr;
  if (auto held = FocusAfterOverlay().find(to); held != FocusAfterOverlay().end()) {
    focus = held->second;
    FocusAfterOverlay().erase(held);
  }
  if (!to || !IsWindowVisible(to) || IsIconic(to)) {
    return;
  }
  SetForegroundWindow(to);
  if (focus && IsWindow(focus)) {
    SetFocus(focus);
  }
}

void PutAway(HWND hwnd, HWND back, uint16_t actions) {
  const bool had_keyboard = GetForegroundWindow() == hwnd;
  if ((actions & kLetGo) && GetCapture() == hwnd) {
    ReleaseCapture();
  }
  if (actions & kOffScreen) {
    ShowWindow(hwnd, SW_HIDE);
  }
  if (!(actions & kGiveBack)) {
    return;
  }
  if (had_keyboard) {
    GiveKeyboard(back);
  } else {
    FocusAfterOverlay().erase(back);
  }
}

void Hide(Floating& floating) {
  const uint16_t actions = Step(floating.life, OverlayEvent::kHide);
  floating.keyboard = false;
  HWND from = std::exchange(floating.keyboard_from, nullptr);
  if (!floating.hwnd) {
    return;
  }
  HWND owner = GetWindow(floating.hwnd, GW_OWNER);
  HWND back = from && IsWindow(from) && IsWindowVisible(from) && GetWindow(from, GW_OWNER) == owner
                  ? from
                  : owner;
  if (back != owner && (actions & kGiveBack)) {
    FocusAfterOverlay().erase(owner);
  }
  PutAway(floating.hwnd, back, actions);
}

void KeyboardFromHidden(HWND hwnd) {
  Later([hwnd] {
    if (!IsWindow(hwnd) || GetForegroundWindow() != hwnd) {
      return;
    }
    const auto found = FloatingByHwnd().find(hwnd);
    const Life life = found != FloatingByHwnd().end() ? found->second->life
                      : g_menu.hwnd == hwnd                ? g_menu.life
                                                           : Life::kHidden;
    const bool shown = life == Life::kShown || life == Life::kKey;
    HWND owner = GetWindow(hwnd, GW_OWNER);
    if (shown || !owner || !IsWindowVisible(owner) || IsIconic(owner)) {
      return;
    }
    fprintf(stderr, "browser: %s hidden, its browser window takes the keyboard\n",
            FloatingName(hwnd));
    GiveKeyboard(owner);
  });
}

void FadeIn(Floating& floating, void* ui_view, double left, double top, double fade,
            const char* what) {
  const bool there = floating.hwnd && IsWindowVisible(floating.hwnd) &&
                     GetWindow(floating.hwnd, GW_OWNER) == Root(ui_view);
  browser_fade(floating.hwnd, there ? -1 : 0, 1, fade);
  Show(floating, ui_view, left, top, -1, -1, false);
  const int fades = ++floating.fades;
  if (fade <= 0) {
    LogShown(floating, what);
    return;
  }
  Floating* faded = &floating;
  After(fade, [faded, fades, what] {
    if (faded->fades == fades) {
      LogShown(*faded, what);
    }
  });
}

void FadeOut(Floating& floating, double fade, std::function<void()> hidden) {
  const int fades = ++floating.fades;
  if (fade <= 0 || !floating.hwnd || !IsWindowVisible(floating.hwnd)) {
    Hide(floating);
    hidden();
    return;
  }
  floating.keyboard = false;
  PutAway(floating.hwnd, GetWindow(floating.hwnd, GW_OWNER),
          Step(floating.life, OverlayEvent::kHide, kLater));
  browser_fade(floating.hwnd, -1, 0, fade);
  Floating* faded = &floating;
  After(fade, [faded, fades, hidden] {
    if (faded->fades == fades) {
      PutAway(faded->hwnd, GetWindow(faded->hwnd, GW_OWNER),
              Step(faded->life, OverlayEvent::kFaded));
      hidden();
    }
  });
}

void Resize(Floating& floating, double height) {
  if (!floating.hwnd) {
    return;
  }
  RECT rect{};
  GetWindowRect(floating.hwnd, &rect);
  height += floating.margin_above + floating.margin_below;
  SetWindowPos(floating.hwnd, nullptr, 0, 0, rect.right - rect.left,
               static_cast<int>(std::lround(height * Scale(floating.hwnd))),
               SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
}

std::vector<HWND>& UiViews() {
  static std::vector<HWND> views;
  return views;
}

std::vector<HWND>& MadeUiViews() {
  static std::vector<HWND> views;
  return views;
}

void* UiViewOf(HWND root) {
  for (HWND view : UiViews()) {
    if (IsWindow(view) && GetAncestor(view, GA_ROOT) == root) {
      return view;
    }
  }
  return nullptr;
}

bool (*g_dragged)(void*, int, double, double, const host_dragged*, size_t) = nullptr;

std::wstring DraggedText(IDataObject* data, CLIPFORMAT format) {
  FORMATETC wanted{format, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
  STGMEDIUM medium{};
  if (FAILED(data->GetData(&wanted, &medium))) {
    return {};
  }
  std::wstring text;
  if (const auto* chars = static_cast<const wchar_t*>(GlobalLock(medium.hGlobal))) {
    const size_t most = GlobalSize(medium.hGlobal) / sizeof(wchar_t);
    text.assign(chars, std::find(chars, chars + most, L'\0'));
    GlobalUnlock(medium.hGlobal);
  }
  ReleaseStgMedium(&medium);
  return text;
}

std::vector<std::string> DraggedFiles(IDataObject* data) {
  FORMATETC wanted{CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
  STGMEDIUM medium{};
  std::vector<std::string> urls;
  if (FAILED(data->GetData(&wanted, &medium))) {
    return urls;
  }
  auto drop = static_cast<HDROP>(medium.hGlobal);
  const UINT count = DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0);
  for (UINT i = 0; i < count; i++) {
    std::wstring path(DragQueryFileW(drop, i, nullptr, 0), L'\0');
    DragQueryFileW(drop, i, path.data(), static_cast<UINT>(path.size() + 1));
    wchar_t url[4096];
    DWORD length = ARRAYSIZE(url);
    if (SUCCEEDED(UrlCreateFromPathW(path.c_str(), url, &length, 0))) {
      urls.push_back(Utf8(url));
    }
  }
  ReleaseStgMedium(&medium);
  return urls;
}

CLIPFORMAT TabFormat() {
  static const auto format = static_cast<CLIPFORMAT>(RegisterClipboardFormatW(L"dev.ilo.browser.tab"));
  return format;
}

uint64_t DraggedTab(IDataObject* data) {
  const std::wstring text = DraggedText(data, TabFormat());
  unsigned long pid = 0;
  unsigned long long tab = 0;
  if (swscanf(text.c_str(), L"%lu %llu", &pid, &tab) != 2 || pid != GetCurrentProcessId()) {
    return 0;
  }
  return tab;
}

class DropTarget final : public IDropTarget {
 public:
  explicit DropTarget(HWND holder) : holder_(holder) {
    CoCreateInstance(CLSID_DragDropHelper, nullptr, CLSCTX_INPROC_SERVER,
                     IID_PPV_ARGS(&helper_));
  }

  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override {
    if (id != __uuidof(IUnknown) && id != __uuidof(IDropTarget)) {
      *out = nullptr;
      return E_NOINTERFACE;
    }
    *out = static_cast<IDropTarget*>(this);
    AddRef();
    return S_OK;
  }
  ULONG STDMETHODCALLTYPE AddRef() override { return ++references_; }
  ULONG STDMETHODCALLTYPE Release() override {
    const ULONG left = --references_;
    if (!left) {
      delete this;
    }
    return left;
  }

  HRESULT STDMETHODCALLTYPE DragEnter(IDataObject* data, DWORD, POINTL at, DWORD* effect) override {
    tab_ = DraggedTab(data);
    urls_ = tab_ ? std::vector<std::string>() : DraggedFiles(data);
    files_ = !urls_.empty();
    if (urls_.empty() && !tab_) {
      std::wstring url =
          DraggedText(data, static_cast<CLIPFORMAT>(RegisterClipboardFormatW(CFSTR_INETURLW)));
      if (url.empty()) {
        url = DraggedText(data, CF_UNICODETEXT);
        const size_t start = url.find_first_not_of(L" \t\r\n");
        url = start == std::wstring::npos
                  ? std::wstring()
                  : url.substr(start, url.find_last_not_of(L" \t\r\n") - start + 1);
      }
      if (!url.empty()) {
        urls_.push_back(Utf8(url));
      }
    }
    Tell(HOST_DRAG_OVER, at, effect);
    if (helper_) {
      POINT point{at.x, at.y};
      helper_->DragEnter(holder_, data, &point, *effect);
    }
    return S_OK;
  }

  HRESULT STDMETHODCALLTYPE DragOver(DWORD, POINTL at, DWORD* effect) override {
    Tell(HOST_DRAG_OVER, at, effect);
    if (helper_) {
      POINT point{at.x, at.y};
      helper_->DragOver(&point, *effect);
    }
    return S_OK;
  }

  HRESULT STDMETHODCALLTYPE DragLeave() override {
    if (helper_) {
      helper_->DragLeave();
    }
    Tell(HOST_DRAG_LEFT, at_, nullptr);
    urls_.clear();
    tab_ = 0;
    return S_OK;
  }

  HRESULT STDMETHODCALLTYPE Drop(IDataObject* data, DWORD, POINTL at, DWORD* effect) override {
    Tell(HOST_DRAG_DROP, at, effect);
    if (helper_) {
      POINT point{at.x, at.y};
      helper_->Drop(data, &point, *effect);
    }
    Tell(HOST_DRAG_LEFT, at, nullptr);
    urls_.clear();
    tab_ = 0;
    return S_OK;
  }

 private:
  ~DropTarget() {
    if (helper_) {
      helper_->Release();
    }
  }

  void Tell(int phase, POINTL at, DWORD* effect) {
    at_ = at;
    POINT point{at.x, at.y};
    ScreenToClient(holder_, &point);
    const double scale = Scale(holder_);
    std::vector<host_dragged> items;
    if (tab_) {
      items.push_back({"", false, tab_});
    }
    for (const std::string& url : urls_) {
      items.push_back({url.c_str(), files_, 0});
    }
    const bool taken = g_dragged && g_dragged(holder_, phase, point.x / scale, point.y / scale,
                                              items.data(), items.size());
    if (effect) {
      *effect = !taken                      ? DROPEFFECT_NONE
                : tab_                      ? *effect & DROPEFFECT_MOVE
                : *effect & DROPEFFECT_COPY ? DROPEFFECT_COPY
                : *effect & DROPEFFECT_LINK ? DROPEFFECT_LINK
                                            : DROPEFFECT_NONE;
    }
  }

  HWND holder_;
  ULONG references_ = 1;
  IDropTargetHelper* helper_ = nullptr;
  std::vector<std::string> urls_;
  bool files_ = false;
  uint64_t tab_ = 0;
  POINTL at_{};
};

std::map<HWND, DropTarget*>& DropTargets() {
  static std::map<HWND, DropTarget*> targets;
  return targets;
}

bool RestoredRect(HWND root, RECT* rect) {
  WINDOWPLACEMENT placement{sizeof placement};
  MONITORINFO monitor{sizeof monitor};
  if (!GetWindowPlacement(root, &placement) ||
      !GetMonitorInfoW(MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST), &monitor)) {
    return false;
  }
  *rect = placement.rcNormalPosition;
  OffsetRect(rect, monitor.rcWork.left - monitor.rcMonitor.left,
             monitor.rcWork.top - monitor.rcMonitor.top);
  return true;
}

void Logical(const RECT& rect, double* x, double* y, double* width, double* height) {
  const double scale = GetDpiForSystem() / 96.0;
  *x = rect.left / scale;
  *y = rect.top / scale;
  *width = (rect.right - rect.left) / scale;
  *height = (rect.bottom - rect.top) / scale;
}

struct ClosedFrame {
  RECT rect{};
  bool maximized = false;
};

std::map<HWND, ClosedFrame>& ClosedFrames() {
  static std::map<HWND, ClosedFrame> frames;
  return frames;
}

int FrameHit(HWND root, POINT at);

LRESULT CALLBACK HolderProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
  switch (message) {
    case WM_NCHITTEST:
      if (FrameHit(GetAncestor(hwnd, GA_ROOT), {GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)})) {
        return HTTRANSPARENT;
      }
      break;
    case WM_SIZE:
      if (HWND ui = GetWindow(hwnd, GW_CHILD)) {
        SetWindowPos(ui, nullptr, 0, 0, LOWORD(lparam), HIWORD(lparam),
                     SWP_NOZORDER | SWP_NOACTIVATE);
      }
      return 0;
    case WM_PARENTNOTIFY:
      if (LOWORD(wparam) == WM_LBUTTONDOWN || LOWORD(wparam) == WM_RBUTTONDOWN ||
          LOWORD(wparam) == WM_MBUTTONDOWN) {
        if (HWND ui = GetWindow(hwnd, GW_CHILD); ui && GetFocus() != ui) {
          SetFocus(ui);
        }
      }
      return 0;
    case WM_ERASEBKGND:
      return 1;
    case WM_NCDESTROY:
      if (HWND root = GetAncestor(hwnd, GA_ROOT); root && root != hwnd && !IsIconic(root)) {
        ClosedFrame closed{.maximized = IsZoomed(root) != FALSE};
        if (closed.maximized ? RestoredRect(root, &closed.rect)
                             : GetWindowRect(root, &closed.rect) != FALSE) {
          ClosedFrames()[hwnd] = closed;
        }
      }
      if (auto found = DropTargets().find(hwnd); found != DropTargets().end()) {
        RevokeDragDrop(hwnd);
        found->second->Release();
        DropTargets().erase(found);
      }
      break;
  }
  return DefWindowProcW(hwnd, message, wparam, lparam);
}

void MenuForegroundChanged(HWND root, bool ours);
void LinkPreviewForegroundChanged(HWND front);
void OtherAppInFront();

void (*g_key_window_changed)(void*) = nullptr;
void (*g_resigning_active)(void) = nullptr;
void (*g_became_active)(void) = nullptr;
void (*g_reduce_motion_changed)(void) = nullptr;
bool g_active = true;

void (*g_window_main_changed)(void* ui_view, bool main) = nullptr;

void TellMain(HWND front) {
  static auto* told = new std::map<HWND, bool>;
  if (!g_window_main_changed) {
    return;
  }
  DWORD process = 0;
  GetWindowThreadProcessId(front, &process);
  HWND owner = front && process == GetCurrentProcessId() ? GetAncestor(front, GA_ROOT) : nullptr;
  while (HWND next = owner ? GetWindow(owner, GW_OWNER) : nullptr) {
    owner = next;
  }
  for (HWND view : UiViews()) {
    if (!IsWindow(view)) {
      told->erase(view);
      continue;
    }
    const bool main = owner && GetAncestor(view, GA_ROOT) == owner;
    if (auto it = told->find(view); it != told->end() && it->second == main) {
      continue;
    }
    (*told)[view] = main;
    g_window_main_changed(view, main);
  }
}

void CALLBACK ForegroundChanged(HWINEVENTHOOK, DWORD, HWND hwnd, LONG, LONG, DWORD, DWORD) {
  TellMain(hwnd);
  DWORD process = 0;
  GetWindowThreadProcessId(hwnd, &process);
  const bool ours = process == GetCurrentProcessId();
  if (ours && !g_active && g_became_active) {
    g_became_active();
  } else if (!ours && g_active && g_resigning_active) {
    g_resigning_active();
  }
  MenuForegroundChanged(GetAncestor(hwnd, GA_ROOT), ours);
  if (ours) {
    LinkPreviewForegroundChanged(hwnd);
  } else if (hwnd) {
    OtherAppInFront();
  }
  g_active = ours;
  if (ours && g_key_window_changed) {
    if (void* ui_view = UiViewOf(GetAncestor(hwnd, GA_ROOT))) {
      g_key_window_changed(ui_view);
    }
  }
}

bool OurThread(DWORD thread) {
  HANDLE handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, thread);
  if (!handle) {
    return false;
  }
  const bool ours = GetProcessIdOfThread(handle) == GetCurrentProcessId();
  CloseHandle(handle);
  return ours;
}

void AppActivating(bool active, DWORD thread) {
  if (active && !g_active) {
    g_active = true;
    if (g_became_active) {
      g_became_active();
    }
  } else if (!active && g_active && !OurThread(thread)) {
    g_active = false;
    if (g_resigning_active) {
      g_resigning_active();
    }
  }
  if (!active && !OurThread(thread)) {
    OtherAppInFront();
  }
}

std::map<void*, uint64_t>& WindowIds() {
  static std::map<void*, uint64_t> ids;
  return ids;
}

void CALLBACK WindowHid(HWINEVENTHOOK, DWORD, HWND hwnd, LONG object, LONG child, DWORD, DWORD) {
  if (object != OBJID_WINDOW || child != CHILDID_SELF || !hwnd || GetForegroundWindow() != hwnd ||
      IsWindowVisible(hwnd)) {
    return;
  }
  HWND root = GetWindow(hwnd, GW_OWNER);
  if (!TabDialogOf(hwnd, root) || !UiViewOf(root) || !IsWindowVisible(root) || IsIconic(root)) {
    return;
  }
  fprintf(stderr, "browser: a tab's dialog hid with the keyboard, which goes to its window\n");
  SetForegroundWindow(root);
  if (auto id = WindowIds().find(UiViewOf(root)); id != WindowIds().end()) {
    bc_window_focus_page(id->second);
  }
}

void WatchForeground() {
  static HWINEVENTHOOK hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND,
                                              nullptr, ForegroundChanged, 0, 0,
                                              WINEVENT_OUTOFCONTEXT);
  (void)hook;
  static HWINEVENTHOOK hid =
      SetWinEventHook(EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE, nullptr, WindowHid,
                      GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
  (void)hid;
}

Floating g_overlays[6];
const char* const kOverlayNames[std::size(g_overlays)] = {"command bar", "icon picker",
                                                         "theme picker", "folder preview",
                                                         "boost editor", "tab switcher"};
int const kFolderPreview = 3;
bool CloseOverlay(int index) {
  Floating& floating = g_overlays[index];
  ++floating.shows;
  const bool was_shown = Shows(floating.life);
  TooltipOverlayHiding(index);
  Hide(floating);
  if (was_shown) {
    fprintf(stderr, "browser: %s hidden\n", kOverlayNames[index]);
  }
  return was_shown;
}

void DismissOverlay(int index) {
  if (CloseOverlay(index) && g_overlays[index].dismissed) {
    void (*dismissed)(void) = g_overlays[index].dismissed;
    Later([dismissed] { dismissed(); });
  }
}

void LeaveOverlay(int index) {
  const int shows = g_overlays[index].shows;
  Later([index, shows] {
    if (g_overlays[index].shows == shows) {
      DismissOverlay(index);
    }
  });
}
struct Corner {
  Floating floating;
  double right = 0;
  double top = 0;
};
std::map<void*, Corner> g_find_bars;
std::map<void*, Corner> g_offers;
std::map<void*, std::pair<double, double>> g_pane_corners;
std::map<void*, double> g_page_lefts;
Floating g_drop_targets;
Floating g_dialog;
HWND g_dialog_lent = nullptr;
Floating g_site_controls;

struct LinkPreview {
  Floating floating;
  void (*dismissed)(void) = nullptr;
  HWND root = nullptr;
  struct Hole {
    RECT rect;
    int diameter;
    bool operator==(const Hole& other) const {
      return EqualRect(&rect, &other.rect) && diameter == other.diameter;
    }
  };
  std::optional<Hole> hole;
};
LinkPreview g_link_preview;
UINT_PTR const kLinkPreviewOwner = 2;

struct LinkPreviewFrame {
  POINT inset;
  SIZE border;
  POINT origin;
  RECT client;
};

LinkPreviewFrame MeasureLinkPreview(HWND hwnd, HWND root) {
  LinkPreviewFrame frame{};
  GetClientRect(root, &frame.client);
  ClientToScreen(root, &frame.origin);
  RECT window{};
  GetWindowRect(hwnd, &window);
  RECT content{};
  GetClientRect(hwnd, &content);
  POINT corner{0, 0};
  ClientToScreen(hwnd, &corner);
  frame.inset = {corner.x - window.left, corner.y - window.top};
  frame.border = {(window.right - window.left) - content.right,
                  (window.bottom - window.top) - content.bottom};
  return frame;
}

void ShapeLinkPreview() {
  HWND hwnd = g_link_preview.floating.hwnd;
  HWND root = g_link_preview.root;
  if (!hwnd || !root) {
    return;
  }
  const LinkPreviewFrame frame = MeasureLinkPreview(hwnd, root);
  HRGN region = CreateRectRgn(0, 0, frame.client.right, frame.client.bottom);
  if (const auto& hole = g_link_preview.hole) {
    HRGN page = CreateRoundRectRgn(hole->rect.left, hole->rect.top, hole->rect.right + 1,
                                   hole->rect.bottom + 1, hole->diameter, hole->diameter);
    CombineRgn(region, region, page, RGN_DIFF);
    DeleteObject(page);
  }
  OffsetRgn(region, frame.inset.x, frame.inset.y);
  SetWindowRgn(hwnd, region, IsWindowVisible(hwnd));
}

void PlaceLinkPreview() {
  HWND hwnd = g_link_preview.floating.hwnd;
  HWND root = g_link_preview.root;
  if (!hwnd || !root || IsIconic(root)) {
    return;
  }
  const LinkPreviewFrame frame = MeasureLinkPreview(hwnd, root);
  SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, reinterpret_cast<LONG_PTR>(root));
  ShapeLinkPreview();
  PlaceAndShow(hwnd, frame.origin.x - frame.inset.x, frame.origin.y - frame.inset.y,
               frame.client.right + frame.border.cx, frame.client.bottom + frame.border.cy,
               Step(g_link_preview.floating.life, OverlayEvent::kShow));
}

LRESULT CALLBACK LinkPreviewOwnerProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam,
                                      UINT_PTR, DWORD_PTR) {
  if (message == WM_WINDOWPOSCHANGED && hwnd == g_link_preview.root) {
    Later([] { PlaceLinkPreview(); });
  } else if (message == WM_DESTROY && hwnd == g_link_preview.root) {
    host_hide_link_preview();
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}

Floating g_capture;
HWND g_capture_over = nullptr;
SIZE g_capture_size = {};

void CaptureWindowSized(HWND root) {
  RECT client = {};
  if (root != g_capture_over || !g_capture.hwnd || !IsWindowVisible(g_capture.hwnd) ||
      !GetClientRect(root, &client) ||
      (client.right - client.left == g_capture_size.cx &&
       client.bottom - client.top == g_capture_size.cy)) {
    return;
  }
  host_hide_capture();
  if (void (*dismissed)(void) = g_capture.dismissed) {
    Later([dismissed] { dismissed(); });
  }
}

Floating g_toast;
Floating g_tooltip;
double g_tooltip_margin = 0;
int g_tooltip_overlay = -1;
void (*g_tooltip_away)(void) = nullptr;
Floating g_card;
double g_card_margin = 0;
Floating g_link_target;
double g_link_margin = 0;
void (*g_link_pointer)(double, double) = nullptr;
void* g_link_shown_over = nullptr;
struct Reveal {
  Floating floating;
  void (*pointer_moved)(void*, double) = nullptr;
};
std::map<void*, Reveal> g_reveals;

std::set<HWND>& SidebarRight() {
  static std::set<HWND> right;
  return right;
}

double RevealLeft(void* ui_view, double width) {
  HWND root = Root(ui_view);
  if (!SidebarRight().count(root)) {
    return 0;
  }
  double content_width, content_height;
  ContentSize(root, &content_width, &content_height);
  return content_width - width;
}
void* g_toast_over = nullptr;

Floating g_foot_bar;
void* g_foot_bar_over = nullptr;
double g_foot_bar_left = 0, g_foot_bar_right = 0, g_foot_bar_bottom = 0;
double g_foot_bar_width = 0, g_foot_bar_height = 0;

std::pair<double, double> FootBarOrigin() {
  double content_width, content_height;
  ContentSize(Root(g_foot_bar_over), &content_width, &content_height);
  const double across = content_width - g_foot_bar_left - g_foot_bar_right;
  return {g_foot_bar_left + (across - g_foot_bar_width) / 2,
          content_height - g_foot_bar_bottom - g_foot_bar_height};
}

void PlaceFootBar() {
  HWND root = g_foot_bar_over ? Root(g_foot_bar_over) : nullptr;
  if (!root || !g_foot_bar.hwnd || !IsWindowVisible(g_foot_bar.hwnd)) {
    return;
  }
  auto [left, top] = FootBarOrigin();
  g_foot_bar.place = std::pair{left, top};
  const double scale = Scale(root);
  POINT origin{std::lround(left * scale), std::lround(top * scale)};
  ClientToScreen(root, &origin);
  SetWindowPos(g_foot_bar.hwnd, nullptr, origin.x, origin.y, 0, 0,
               SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
}

Floating g_mini_bar;
void* g_mini_bar_over = nullptr;
double g_mini_bar_margin = 0;

struct Place {
  double left, top, width, height;
};
Place ToastPlace(void* ui_view) {
  double content_width, content_height, width, height;
  ContentSize(Root(ui_view), &content_width, &content_height);
  WindowSize(g_toast.hwnd, &width, &height);
  const double right = g_pane_corners[ui_view].first;
  const double left = g_page_lefts[ui_view];
  return {left, content_height - height, (std::max)(content_width - right - left, 0.0), height};
}

void PlaceToast() {
  HWND root = g_toast_over ? Root(g_toast_over) : nullptr;
  if (!root || !g_toast.hwnd || !IsWindowVisible(g_toast.hwnd)) {
    return;
  }
  auto [left, top, width, height] = ToastPlace(g_toast_over);
  const double scale = Scale(root);
  POINT origin{std::lround(left * scale), std::lround(top * scale)};
  ClientToScreen(root, &origin);
  SetWindowPos(g_toast.hwnd, nullptr, origin.x, origin.y, std::lround(width * scale),
               std::lround(height * scale), SWP_NOZORDER | SWP_NOACTIVATE);
}

HHOOK g_mouse_hook = nullptr;

bool g_drive_real = false;
bool DesktopPointerHeard() {
  static const bool driven = GetEnvironmentVariableW(L"BROWSER_DRIVE", nullptr, 0) > 0;
  return !driven || g_drive_real;
}

void PointerMoved(POINT point) {
  if (g_link_pointer && g_link_shown_over && IsWindowVisible(g_link_target.hwnd)) {
    HWND root = Root(g_link_shown_over);
    POINT in = point;
    ScreenToClient(root, &in);
    const double scale = Scale(root);
    g_link_pointer(in.x / scale, in.y / scale);
  }
  for (auto& [ui_view, reveal] : g_reveals) {
    if (reveal.pointer_moved && IsWindowVisible(reveal.floating.hwnd)) {
      HWND root = Root(ui_view);
      POINT in = point;
      ScreenToClient(root, &in);
      reveal.pointer_moved(ui_view, in.x / Scale(root));
    }
  }
}

LRESULT CALLBACK MouseMoved(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HC_ACTION && wparam == WM_MOUSEMOVE && DesktopPointerHeard()) {
    PointerMoved(reinterpret_cast<MOUSEHOOKSTRUCT*>(lparam)->pt);
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void WatchPointer() {
  if (!g_mouse_hook) {
    g_mouse_hook = SetWindowsHookExW(WH_MOUSE, MouseMoved, nullptr, GetCurrentThreadId());
  }
}

void MaybeStopWatchingPointer() {
  bool needed = g_link_target.hwnd && IsWindowVisible(g_link_target.hwnd);
  for (auto& [ui_view, reveal] : g_reveals) {
    needed = needed || IsWindowVisible(reveal.floating.hwnd);
  }
  if (!needed && g_mouse_hook) {
    UnhookWindowsHookEx(g_mouse_hook);
    g_mouse_hook = nullptr;
  }
}

void ShowCorner(Corner& corner, void* ui_view, bool keyboard) {
  HWND root = Root(ui_view);
  double content_width, content_height, width, height;
  ContentSize(root, &content_width, &content_height);
  PanelSize(corner.floating, &width, &height);
  auto [extra_right, extra_top] = g_pane_corners[ui_view];
  Show(corner.floating, ui_view, content_width - corner.right - extra_right - width,
       corner.top + extra_top, -1, -1, keyboard);
}

void (*g_control_released)(void) = nullptr;
HHOOK g_key_hook = nullptr;

void KeyChanged() {
  if (g_control_released && (GetKeyState(VK_CONTROL) & 0x8000) == 0) {
    void (*released)(void) = g_control_released;
    g_control_released = nullptr;
    Later([released] { released(); });
    UnhookWindowsHookEx(g_key_hook);
    g_key_hook = nullptr;
  }
}

LRESULT CALLBACK KeyPressed(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HC_ACTION) {
    KeyChanged();
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

std::vector<MSG> g_held_keys;
bool g_holding_keys = false;
HWND g_keys_for = nullptr;
HHOOK g_held_hook = nullptr;
UINT_PTR g_hold_timer = 0;
constexpr UINT kHoldKeysMs = 1000;

ITfThreadMgr* ThreadManager() {
  static ITfThreadMgr* manager = [] {
    const CLSID thread_manager = {
        0x529a9e6b, 0x6587, 0x4f23, {0xab, 0x9e, 0x9c, 0x7d, 0x68, 0x3e, 0x3c, 0x50}};
    ITfThreadMgr* made = nullptr;
    CoCreateInstance(thread_manager, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&made));
    return made;
  }();
  return manager;
}

ITfDocumentMgr* EmptyDocument() {
  static ITfDocumentMgr* empty = [] {
    ITfDocumentMgr* made = nullptr;
    if (ITfThreadMgr* manager = ThreadManager()) {
      manager->CreateDocumentMgr(&made);
    }
    return made;
  }();
  return empty;
}

HWND g_held_from = nullptr;
ITfDocumentMgr* g_held_document = nullptr;

void GiveHeldKey(const MSG& held, HWND to) {
  static ITfKeystrokeMgr* keystrokes = [] {
    ITfKeystrokeMgr* manager = nullptr;
    if (ITfThreadMgr* threads = ThreadManager()) {
      threads->QueryInterface(IID_PPV_ARGS(&manager));
    }
    return manager;
  }();
  BOOL eaten = FALSE;
  if (keystrokes) {
    if (held.message == WM_KEYDOWN || held.message == WM_SYSKEYDOWN) {
      if (SUCCEEDED(keystrokes->TestKeyDown(held.wParam, held.lParam, &eaten)) && eaten) {
        keystrokes->KeyDown(held.wParam, held.lParam, &eaten);
      }
    } else if (SUCCEEDED(keystrokes->TestKeyUp(held.wParam, held.lParam, &eaten)) && eaten) {
      keystrokes->KeyUp(held.wParam, held.lParam, &eaten);
    }
  }
  if (!eaten) {
    PostMessageW(to, held.message, held.wParam, held.lParam);
  }
}

void ReleaseKeys(HWND from) {
  if ((from && g_keys_for && from != g_keys_for) || !g_holding_keys) {
    return;
  }
  g_holding_keys = false;
  if (g_hold_timer) {
    KillTimer(nullptr, g_hold_timer);
    g_hold_timer = 0;
  }
  const bool to_bar = g_keys_for || from;
  HWND to = g_keys_for ? g_keys_for : (from ? from : GetFocus());
  g_keys_for = nullptr;
  if (!g_held_keys.empty()) {
    fprintf(stderr, "browser: held %zu key events for %s\n", g_held_keys.size(),
            to_bar ? "GPUIPanel" : "BrowserCoreNSWindow");
  }
  const HWND held_from = std::exchange(g_held_from, nullptr);
  bool composes = false;
  if (ITfDocumentMgr* document = std::exchange(g_held_document, nullptr)) {
    if (GetFocus() == held_from && SUCCEEDED(ThreadManager()->SetFocus(document))) {
      composes = !to_bar && to == held_from;
    }
    document->Release();
  }
  for (const MSG& held : g_held_keys) {
    if (composes) {
      GiveHeldKey(held, to);
    } else {
      PostMessageW(to, held.message, held.wParam, held.lParam);
    }
  }
  g_held_keys.clear();
}

void CALLBACK HoldTimedOut(HWND, UINT, UINT_PTR id, DWORD) {
  if (id == g_hold_timer) {
    ReleaseKeys(nullptr);
  }
}

LRESULT CALLBACK HeldKeys(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HC_ACTION && g_holding_keys && wparam == PM_REMOVE) {
    MSG* msg = reinterpret_cast<MSG*>(lparam);
    switch (msg->message) {
      case WM_KEYDOWN:
      case WM_SYSKEYDOWN:
      case WM_KEYUP:
      case WM_SYSKEYUP:
        g_held_keys.push_back(*msg);
        msg->message = WM_NULL;
        break;
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void HoldKeys(HWND window) {
  if (!g_held_hook) {
    g_held_hook = SetWindowsHookExW(WH_GETMESSAGE, HeldKeys, nullptr, GetCurrentThreadId());
  }
  if (g_hold_timer) {
    KillTimer(nullptr, g_hold_timer);
  }
  g_holding_keys = true;
  g_keys_for = window;
  g_hold_timer = SetTimer(nullptr, 0, kHoldKeysMs, HoldTimedOut);
  ITfThreadMgr* manager = ThreadManager();
  ITfDocumentMgr* empty = EmptyDocument();
  if (g_held_document || !manager || !empty) {
    return;
  }
  ITfDocumentMgr* focused = nullptr;
  if (SUCCEEDED(manager->GetFocus(&focused)) && focused && focused != empty &&
      SUCCEEDED(manager->SetFocus(empty))) {
    g_held_from = GetFocus();
    g_held_document = focused;
  } else if (focused) {
    focused->Release();
  }
}

HHOOK g_escape_hook = nullptr;
HWND g_escape_pressed_in = nullptr;
bool g_key_repeated = false;

LRESULT CALLBACK HeldEscape(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HC_ACTION && wparam == PM_REMOVE) {
    MSG* msg = reinterpret_cast<MSG*>(lparam);
    if (msg->message == WM_KEYDOWN || msg->message == WM_SYSKEYDOWN) {
      g_key_repeated = msg->lParam & (1 << 30);
    }
    if (msg->wParam == VK_ESCAPE) {
      const HWND root = msg->hwnd ? GetAncestor(msg->hwnd, GA_ROOT) : nullptr;
      const bool repeat = msg->lParam & (1 << 30);
      switch (msg->message) {
        case WM_KEYUP:
        case WM_SYSKEYUP:
          g_escape_pressed_in = nullptr;
          break;
        case WM_KEYDOWN:
        case WM_SYSKEYDOWN:
          if (!repeat) {
            g_escape_pressed_in = root;
          } else if (g_escape_pressed_in && root != g_escape_pressed_in) {
            msg->message = WM_NULL;
          }
          break;
      }
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void WatchHeldEscape() {
  if (!g_escape_hook) {
    g_escape_hook = SetWindowsHookExW(WH_GETMESSAGE, HeldEscape, nullptr, GetCurrentThreadId());
  }
}

HWND MenuBase(void* ui_view, bool in_reveal) {
  if (in_reveal) {
    if (auto it = g_reveals.find(ui_view);
        it != g_reveals.end() && it->second.floating.hwnd &&
        IsWindowVisible(it->second.floating.hwnd)) {
      return it->second.floating.hwnd;
    }
  }
  return Root(ui_view);
}

void PostMenuDismiss(bool give_back) {
  if (!Shows(g_menu.life)) {
    return;
  }
  g_menu.give_back = g_menu.give_back && give_back;
  if (void (*dismissed)(void) = g_menu.dismissed) {
    Later([dismissed] { dismissed(); });
  }
}

void Disown(HWND root) {
  if (!root) {
    return;
  }
  if (HWND owner = g_menu.hwnd ? GetWindow(g_menu.hwnd, GW_OWNER) : nullptr;
      owner && (owner == root || GetWindow(owner, GW_OWNER) == root)) {
    PostMenuDismiss(false);
    host_hide_menu_window();
    SetWindowLongPtrW(g_menu.hwnd, GWLP_HWNDPARENT, 0);
  }
  for (auto& [hwnd, floating] : FloatingByHwnd()) {
    if (GetWindow(hwnd, GW_OWNER) == root) {
      if (floating->overlay >= 0) {
        DismissOverlay(floating->overlay);
      } else {
        Hide(*floating);
      }
      if (floating == &g_dialog) {
        g_dialog_lent = nullptr;
      }
      SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
    }
  }
}

void Minimized(HWND root) {
  if (Shows(g_menu.life) && g_menu.browser == root) {
    PostMenuDismiss(false);
  }
  for (int index = 0; index < int(std::size(g_overlays)); ++index) {
    if (Shows(g_overlays[index].life) && GetWindow(g_overlays[index].hwnd, GW_OWNER) == root) {
      DismissOverlay(index);
    }
  }
}

UINT_PTR const kOwner = 3;

void ScaleChanged(HWND root) {
  std::vector<HWND> told;
  for (auto& [hwnd, floating] : FloatingByHwnd()) {
    if (TopOwner(hwnd) == root && (Step(floating->life, OverlayEvent::kScaleChanged) & kTellScale)) {
      told.push_back(hwnd);
    }
  }
  if (g_menu.hwnd && TopOwner(g_menu.hwnd) == root &&
      (Step(g_menu.life, OverlayEvent::kScaleChanged) & kTellScale)) {
    told.push_back(g_menu.hwnd);
  }
  Later([told] {
    for (HWND hwnd : told) {
      if (IsWindow(hwnd)) {
        TellScale(hwnd);
      }
    }
  });
}

void PlaceCorners(HWND root) {
  for (auto* corners : {&g_find_bars, &g_offers}) {
    for (auto& [ui_view, corner] : *corners) {
      if (corner.floating.hwnd && IsWindowVisible(corner.floating.hwnd) && Root(ui_view) == root) {
        double content_width, content_height, width, height;
        ContentSize(root, &content_width, &content_height);
        PanelSize(corner.floating, &width, &height);
        auto [extra_right, extra_top] = g_pane_corners[ui_view];
        const double scale = Scale(root);
        const Floating& floating = corner.floating;
        const double left = content_width - corner.right - extra_right - width;
        POINT origin{std::lround((left - floating.margin_sides) * scale),
                     std::lround((corner.top + extra_top - floating.margin_above) * scale)};
        ClientToScreen(root, &origin);
        SetWindowPos(corner.floating.hwnd, nullptr, origin.x, origin.y, 0, 0,
                     SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
      }
    }
  }
  if (g_toast_over && Root(g_toast_over) == root) {
    PlaceToast();
  }
  if (g_foot_bar_over && Root(g_foot_bar_over) == root) {
    PlaceFootBar();
  }
}

void Moved(HWND root) {
  if (Shows(g_menu.life) && g_menu.browser == root) {
    PostMenuDismiss(true);
  }
  const double scale = Scale(root);
  for (auto& [ui_view, reveal] : g_reveals) {
    if (Root(ui_view) == root && reveal.floating.place && SidebarRight().count(root)) {
      double width, height;
      WindowSize(reveal.floating.hwnd, &width, &height);
      reveal.floating.place->first = RevealLeft(ui_view, width);
    }
  }
  for (auto& [hwnd, floating] : FloatingByHwnd()) {
    if (floating->place && IsWindowVisible(hwnd) && GetWindow(hwnd, GW_OWNER) == root) {
      POINT origin{std::lround(floating->place->first * scale),
                   std::lround(floating->place->second * scale)};
      ClientToScreen(root, &origin);
      SetWindowPos(hwnd, nullptr, origin.x, origin.y, 0, 0,
                   SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
  }
  PlaceCorners(root);
  for (auto& [hwnd, floating] : FloatingByHwnd()) {
    if (IsWindowVisible(hwnd) && GetWindow(hwnd, GW_OWNER) == root) {
      ClipToOwner(*floating);
    }
  }
}

HWND KeepsKeyboard(HWND root) {
  if (Shows(g_menu.life)) {
    return nullptr;
  }
  HWND keeps = nullptr;
  for (auto& [hwnd, floating] : FloatingByHwnd()) {
    if (Shows(floating->life) && IsWindowVisible(hwnd) && GetWindow(hwnd, GW_OWNER) == root &&
        (floating == &g_dialog ? root != g_dialog_lent : floating->keyboard && !keeps)) {
      keeps = hwnd;
    }
  }
  return keeps;
}

void KeepKeyboard(HWND root) {
  if (!KeepsKeyboard(root)) {
    return;
  }
  Later([root] {
    HWND hwnd = KeepsKeyboard(root);
    if (!hwnd || GetForegroundWindow() == hwnd) {
      return;
    }
    const char* name = host_floating_name(hwnd);
    if (GetForegroundWindow() != root) {
      fprintf(stderr, "browser: %s leaves the keyboard: its window is no longer in front\n",
              name ? name : "window");
      return;
    }
    fprintf(stderr, "browser: %s takes the keyboard back from its window\n",
            name ? name : "window");
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
  });
}

LRESULT CALLBACK OwnerProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam, UINT_PTR,
                           DWORD_PTR) {
  const UINT flags =
      message == WM_WINDOWPOSCHANGED ? reinterpret_cast<const WINDOWPOS*>(lparam)->flags : 0;
  if (flags & SWP_HIDEWINDOW) {
    Disown(hwnd);
  } else if (message == WM_WINDOWPOSCHANGED && IsIconic(hwnd)) {
    Minimized(hwnd);
  } else if (message == WM_WINDOWPOSCHANGED && (~flags & (SWP_NOMOVE | SWP_NOSIZE))) {
    Moved(hwnd);
    if (~flags & SWP_NOSIZE) {
      CaptureWindowSized(hwnd);
    }
  } else if (message == WM_ACTIVATE && LOWORD(wparam) != WA_INACTIVE) {
    KeepKeyboard(hwnd);
  } else if (message == WM_DPICHANGED) {
    ScaleChanged(hwnd);
  } else if (message == WM_NCDESTROY) {
    RemoveWindowSubclass(hwnd, OwnerProc, kOwner);
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}

void WatchOwner(HWND root) {
  SetWindowSubclass(root, OwnerProc, kOwner, 0);
}

bool MenuTakesPointer(WPARAM message, POINT pt) {
  if (Shows(g_menu.life) && g_menu.pointer) {
    int kind = -1;
    switch (message) {
      case WM_MOUSEMOVE:
      case WM_NCMOUSEMOVE:
        kind = 0;
        break;
      case WM_LBUTTONDOWN:
      case WM_NCLBUTTONDOWN:
      case WM_MBUTTONDOWN:
      case WM_NCMBUTTONDOWN:
      case WM_XBUTTONDOWN:
      case WM_NCXBUTTONDOWN:
        kind = 1;
        break;
      case WM_RBUTTONDOWN:
      case WM_NCRBUTTONDOWN:
        kind = 2;
        break;
      case WM_LBUTTONUP:
      case WM_NCLBUTTONUP:
      case WM_RBUTTONUP:
      case WM_NCRBUTTONUP:
      case WM_MBUTTONUP:
      case WM_NCMBUTTONUP:
      case WM_XBUTTONUP:
      case WM_NCXBUTTONUP:
        kind = 3;
        break;
      case WM_MOUSEWHEEL:
      case WM_MOUSEHWHEEL:
        kind = 4;
        break;
    }
    if (kind >= 0) {
      const double scale = Scale(g_menu.hwnd);
      const bool taken = g_menu.pointer(kind, (pt.x - g_menu.frame.left) / scale,
                                        (pt.y - g_menu.frame.top) / scale);
      if (taken && kind == 3) {
        ReleaseCapture();
      }
      return taken;
    }
  }
  return false;
}

LRESULT CALLBACK MenuMouse(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HC_ACTION && DesktopPointerHeard()) {
    const POINT pt = reinterpret_cast<MOUSEHOOKSTRUCT*>(lparam)->pt;
    const bool moved = wparam == WM_MOUSEMOVE || wparam == WM_NCMOUSEMOVE;
    if (moved && g_menu.resting && pt.x == g_menu.rest.x && pt.y == g_menu.rest.y) {
      return 1;
    }
    g_menu.resting = g_menu.resting && !moved;
    if (MenuTakesPointer(wparam, pt)) {
      return 1;
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

bool MenuTakesKey(WPARAM wparam, LPARAM lparam) {
  const bool down = (HIWORD(lparam) & KF_UP) == 0;
  if (Shows(g_menu.life) && down) {
    const bool chord = (GetKeyState(VK_CONTROL) & 0x8000) || (GetKeyState(VK_MENU) & 0x8000) ||
                       (GetKeyState(VK_LWIN) & 0x8000) || (GetKeyState(VK_RWIN) & 0x8000);
    const bool modifier = wparam == VK_CONTROL || wparam == VK_MENU || wparam == VK_SHIFT ||
                          wparam == VK_LWIN || wparam == VK_RWIN;
    if (chord && !modifier) {
      PostMenuDismiss(true);
      return true;
    }
  }
  return false;
}

LRESULT CALLBACK MenuKeys(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HC_ACTION && MenuTakesKey(wparam, lparam)) {
    return 1;
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void InstallMenuHooks() {
  const DWORD thread = GetCurrentThreadId();
  if (!g_menu_mouse_hook) {
    g_menu_mouse_hook = SetWindowsHookExW(WH_MOUSE, MenuMouse, nullptr, thread);
  }
  if (!g_menu_key_hook) {
    g_menu_key_hook = SetWindowsHookExW(WH_KEYBOARD, MenuKeys, nullptr, thread);
  }
}

void RemoveMenuHooks() {
  if (g_menu_mouse_hook) {
    UnhookWindowsHookEx(g_menu_mouse_hook);
    g_menu_mouse_hook = nullptr;
  }
  if (g_menu_key_hook) {
    UnhookWindowsHookEx(g_menu_key_hook);
    g_menu_key_hook = nullptr;
  }
}

void MenuForegroundChanged(HWND root, bool ours) {
  if (!Shows(g_menu.life)) {
    return;
  }
  if (!ours) {
    PostMenuDismiss(false);
  } else if (root == g_menu.hwnd) {
  } else if (root == g_menu.browser || root == g_menu.parent) {
    if (IsWindowVisible(g_menu.hwnd)) {
      SetForegroundWindow(g_menu.hwnd);
    }
  } else {
    PostMenuDismiss(false);
  }
}

BOOL CALLBACK CollectMonitor(HMONITOR monitor, HDC, LPRECT, LPARAM data) {
  auto* works = reinterpret_cast<std::vector<RECT>*>(data);
  MONITORINFO info{sizeof info};
  if (GetMonitorInfoW(monitor, &info)) {
    if (info.dwFlags & MONITORINFOF_PRIMARY) {
      works->insert(works->begin(), info.rcWork);
    } else {
      works->push_back(info.rcWork);
    }
  }
  return TRUE;
}

using Microsoft::WRL::ComPtr;

class FileDropSource : public IDropSource {
 public:
  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
    if (iid == __uuidof(IUnknown) || iid == __uuidof(IDropSource)) {
      *out = static_cast<IDropSource*>(this);
      AddRef();
      return S_OK;
    }
    *out = nullptr;
    return E_NOINTERFACE;
  }
  ULONG STDMETHODCALLTYPE AddRef() override { return ++refs_; }
  ULONG STDMETHODCALLTYPE Release() override {
    const ULONG refs = --refs_;
    if (refs == 0) {
      delete this;
    }
    return refs;
  }
  HRESULT STDMETHODCALLTYPE QueryContinueDrag(BOOL escape, DWORD keys) override {
    if (keys != keys_ || escape) {
      keys_ = keys;
      LogIn("drag", "buttons %lu escape %d", keys, escape);
    }
    if (escape || (keys & MK_RBUTTON)) {
      cancelled_ = true;
      return DRAGDROP_S_CANCEL;
    }
    if (!(keys & MK_LBUTTON)) {
      return DRAGDROP_S_DROP;
    }
    return S_OK;
  }
  bool cancelled() const { return cancelled_; }
  HRESULT STDMETHODCALLTYPE GiveFeedback(DWORD effect) override {
    if (effect != effect_) {
      effect_ = effect;
      LogIn("drag", "the target takes effect %lu", effect);
    }
    return DRAGDROP_S_USEDEFAULTCURSORS;
  }

 private:
  ULONG refs_ = 1;
  DWORD keys_ = ~0ul;
  DWORD effect_ = ~0ul;
  bool cancelled_ = false;
};

HRESULT (*g_drive_drag)(IDataObject* data, DWORD allowed, DWORD* effect, POINT* at) = nullptr;

HRESULT Drag(IDataObject* data, IDropSource* source, DWORD allowed, DWORD* effect, POINT* at) {
  if (g_drive_drag) {
    return g_drive_drag(data, allowed, effect, at);
  }
  const HRESULT dropped = DoDragDrop(data, source, allowed, effect);
  GetCursorPos(at);
  return dropped;
}

ComPtr<IDataObject> FileDataObject(const std::wstring& path) {
  PIDLIST_ABSOLUTE pidl = nullptr;
  if (FAILED(SHParseDisplayName(path.c_str(), nullptr, &pidl, 0, nullptr)) || !pidl) {
    return nullptr;
  }
  ComPtr<IShellFolder> parent;
  PCUITEMID_CHILD child = nullptr;
  ComPtr<IDataObject> data;
  if (SUCCEEDED(SHBindToParent(pidl, IID_PPV_ARGS(&parent), &child))) {
    parent->GetUIObjectOf(nullptr, 1, &child, __uuidof(IDataObject), nullptr,
                          reinterpret_cast<void**>(data.GetAddressOf()));
  }
  CoTaskMemFree(pidl);
  return data;
}

std::wstring AppPath(const std::wstring& name) {
  const std::wstring key = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\" + name;
  for (HKEY root : {HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}) {
    wchar_t path[MAX_PATH] = {};
    DWORD bytes = sizeof path;
    if (RegGetValueW(root, key.c_str(), nullptr, RRF_RT_REG_SZ, nullptr, path, &bytes) ==
            ERROR_SUCCESS &&
        path[0]) {
      std::wstring found(path);
      if (found.size() > 1 && found.front() == L'"' && found.back() == L'"') {
        found = found.substr(1, found.size() - 2);
      }
      return found;
    }
  }
  return {};
}

}

bool host_app_icon(const char* app, size_t size, uint8_t* rgba) {
  std::wstring path = Wide(app);
  if (path.find_first_of(L"/\\") == std::wstring::npos) {
    path = AppPath(path);
  }
  std::replace(path.begin(), path.end(), L'/', L'\\');
  if (path.empty() || GetFileAttributesW(path.c_str()) == INVALID_FILE_ATTRIBUTES || !size) {
    return false;
  }
  const HRESULT com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  bool ok = false;
  {
    ComPtr<IShellItemImageFactory> factory;
    ComPtr<IWICImagingFactory> wic;
    ComPtr<IWICBitmap> source;
    ComPtr<IWICBitmapScaler> scaler;
    HBITMAP bitmap = nullptr;
    const UINT pixels = static_cast<UINT>(size);
    const HRESULT item =
        SHCreateItemFromParsingName(path.c_str(), nullptr, IID_PPV_ARGS(&factory));
    const HRESULT image =
        SUCCEEDED(item) ? factory->GetImage({static_cast<LONG>(pixels), static_cast<LONG>(pixels)},
                                            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK, &bitmap)
                        : item;
    if ((FAILED(image) || !bitmap) && Checked()) {
      fprintf(stderr, "browser: import icon for %s failed: 0x%08lx\n", app,
              static_cast<unsigned long>(image));
    }
    if (SUCCEEDED(image) && bitmap &&
        SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                   IID_PPV_ARGS(&wic))) &&
        SUCCEEDED(wic->CreateBitmapFromHBITMAP(bitmap, nullptr, WICBitmapUsePremultipliedAlpha,
                                               &source)) &&
        SUCCEEDED(wic->CreateBitmapScaler(&scaler)) &&
        SUCCEEDED(scaler->Initialize(source.Get(), pixels, pixels,
                                     WICBitmapInterpolationModeHighQualityCubic)) &&
        SUCCEEDED(scaler->CopyPixels(nullptr, pixels * 4, pixels * pixels * 4, rgba))) {
      for (size_t at = 0; at < size * size * 4; at += 4) {
        std::swap(rgba[at], rgba[at + 2]);
      }
      ok = true;
    }
    if (bitmap) {
      DeleteObject(bitmap);
    }
  }
  if (SUCCEEDED(com)) {
    CoUninitialize();
  }
  return ok;
}

namespace {

bool PreviewPng(const std::wstring& path, std::vector<uint8_t>* png, double* width, double* height,
                bool* image) {
  ComPtr<IShellItemImageFactory> factory;
  if (FAILED(SHCreateItemFromParsingName(path.c_str(), nullptr, IID_PPV_ARGS(&factory)))) {
    return false;
  }
  HBITMAP bitmap = nullptr;
  *image = SUCCEEDED(factory->GetImage({96, 96}, SIIGBF_THUMBNAILONLY, &bitmap)) && bitmap;
  if (!*image && (FAILED(factory->GetImage({52, 52}, SIIGBF_ICONONLY, &bitmap)) || !bitmap)) {
    return false;
  }
  BITMAP info{};
  GetObjectW(bitmap, sizeof info, &info);
  *width = info.bmWidth;
  *height = info.bmHeight;

  ComPtr<IWICImagingFactory> wic;
  ComPtr<IWICBitmap> source;
  ComPtr<IStream> stream;
  ComPtr<IWICBitmapEncoder> encoder;
  ComPtr<IWICBitmapFrameEncode> frame;
  ComPtr<IPropertyBag2> options;
  WICPixelFormatGUID format = GUID_WICPixelFormat32bppBGRA;
  STATSTG stat{};
  bool ok = false;
  HGLOBAL global = nullptr;
  if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                 IID_PPV_ARGS(&wic))) &&
      SUCCEEDED(wic->CreateBitmapFromHBITMAP(bitmap, nullptr, WICBitmapUsePremultipliedAlpha,
                                             &source)) &&
      SUCCEEDED(CreateStreamOnHGlobal(nullptr, TRUE, &stream)) &&
      SUCCEEDED(wic->CreateEncoder(GUID_ContainerFormatPng, nullptr, &encoder)) &&
      SUCCEEDED(encoder->Initialize(stream.Get(), WICBitmapEncoderNoCache)) &&
      SUCCEEDED(encoder->CreateNewFrame(&frame, &options)) &&
      SUCCEEDED(frame->Initialize(options.Get())) &&
      SUCCEEDED(frame->SetSize(info.bmWidth, info.bmHeight)) &&
      SUCCEEDED(frame->SetPixelFormat(&format)) &&
      SUCCEEDED(frame->WriteSource(source.Get(), nullptr)) && SUCCEEDED(frame->Commit()) &&
      SUCCEEDED(encoder->Commit()) && SUCCEEDED(stream->Stat(&stat, STATFLAG_NONAME)) &&
      SUCCEEDED(GetHGlobalFromStream(stream.Get(), &global)) && global) {
    if (void* data = GlobalLock(global)) {
      const auto* bytes = static_cast<const uint8_t*>(data);
      png->assign(bytes, bytes + static_cast<size_t>(stat.cbSize.QuadPart));
      GlobalUnlock(global);
      ok = !png->empty();
    }
  }
  DeleteObject(bitmap);
  return ok;
}

constexpr uint32_t kIloGreen = 0x0B8045;

HICON DotIcon(uint32_t rgb, const wchar_t* label = nullptr) {
  const int size = 32;
  BITMAPINFO info{};
  info.bmiHeader.biSize = sizeof info.bmiHeader;
  info.bmiHeader.biWidth = size;
  info.bmiHeader.biHeight = -size;
  info.bmiHeader.biPlanes = 1;
  info.bmiHeader.biBitCount = 32;
  info.bmiHeader.biCompression = BI_RGB;
  uint8_t* bits = nullptr;
  HBITMAP color =
      CreateDIBSection(nullptr, &info, DIB_RGB_COLORS, reinterpret_cast<void**>(&bits), nullptr, 0);
  if (!color) {
    return nullptr;
  }
  const double red = (rgb >> 16) & 0xFF, green = (rgb >> 8) & 0xFF, blue = rgb & 0xFF;
  const double center = (size - 1) / 2.0;
  const double radius = size / 2.0 - 1;
  for (int y = 0; y < size; ++y) {
    for (int x = 0; x < size; ++x) {
      const double distance = std::hypot(x - center, y - center);
      const double a = distance <= radius - 0.5  ? 1.0
                       : distance >= radius + 0.5 ? 0.0
                                                  : radius + 0.5 - distance;
      uint8_t* pixel = bits + (y * size + x) * 4;
      pixel[0] = static_cast<uint8_t>(blue * a);
      pixel[1] = static_cast<uint8_t>(green * a);
      pixel[2] = static_cast<uint8_t>(red * a);
      pixel[3] = static_cast<uint8_t>(a * 255 + 0.5);
    }
  }
  if (label) {
    uint8_t* text = nullptr;
    HBITMAP written = CreateDIBSection(nullptr, &info, DIB_RGB_COLORS,
                                       reinterpret_cast<void**>(&text), nullptr, 0);
    HDC dc = CreateCompatibleDC(nullptr);
    if (written && dc) {
      HGDIOBJ old_bitmap = SelectObject(dc, written);
      const bool two = wcslen(label) > 1;
      HFONT font = CreateFontW(two ? -17 : -22, 0, 0, 0, FW_BOLD, FALSE, FALSE, FALSE,
                               DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                               ANTIALIASED_QUALITY, DEFAULT_PITCH, L"Segoe UI");
      HGDIOBJ old_font = SelectObject(dc, font);
      SetBkMode(dc, TRANSPARENT);
      SetTextColor(dc, RGB(255, 255, 255));
      RECT box{0, 0, size, size};
      DrawTextW(dc, label, -1, &box, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
      GdiFlush();
      for (int at = 0; at < size * size; ++at) {
        uint8_t* pixel = bits + at * 4;
        const double white = text[at * 4 + 1] / 255.0;
        for (int channel = 0; channel < 3; ++channel) {
          pixel[channel] = static_cast<uint8_t>(pixel[channel] * (1 - white) + pixel[3] * white);
        }
      }
      SelectObject(dc, old_font);
      SelectObject(dc, old_bitmap);
      DeleteObject(font);
    }
    if (dc) {
      DeleteDC(dc);
    }
    if (written) {
      DeleteObject(written);
    }
  }
  HBITMAP mask = CreateBitmap(size, size, 1, 1, nullptr);
  ICONINFO icon{};
  icon.fIcon = TRUE;
  icon.hbmColor = color;
  icon.hbmMask = mask;
  HICON result = CreateIconIndirect(&icon);
  DeleteObject(color);
  DeleteObject(mask);
  return result;
}

ITaskbarList3* Taskbar() {
  static ComPtr<ITaskbarList3> taskbar = [] {
    ComPtr<ITaskbarList3> list;
    if (SUCCEEDED(CoCreateInstance(__uuidof(TaskbarList), nullptr, CLSCTX_INPROC_SERVER,
                                   IID_PPV_ARGS(&list))) &&
        SUCCEEDED(list->HrInit())) {
      return list;
    }
    return ComPtr<ITaskbarList3>{};
  }();
  return taskbar.Get();
}

}

namespace {

namespace wdt = winrt::Windows::ApplicationModel::DataTransfer;
namespace wss = winrt::Windows::Storage::Streams;
namespace wf = winrt::Windows::Foundation;

void ShowShareSheet(HWND root, std::function<void(const wdt::DataPackage&)> fill) {
  if (!root) {
    return;
  }
  try {
    static bool ready = false;
    if (!ready) {
      winrt::init_apartment(winrt::apartment_type::single_threaded);
      ready = true;
    }
    auto interop =
        winrt::get_activation_factory<wdt::DataTransferManager, IDataTransferManagerInterop>();
    wdt::DataTransferManager manager{nullptr};
    winrt::check_hresult(interop->GetForWindow(
        root, winrt::guid_of<wdt::DataTransferManager>(), winrt::put_abi(manager)));
    manager.DataRequested([fill](const wdt::DataTransferManager&,
                                 const wdt::DataRequestedEventArgs& args) {
      fill(args.Request().Data());
    });
    winrt::check_hresult(interop->ShowShareUIForWindow(root));
  } catch (const winrt::hresult_error& error) {
    fwprintf(stderr, L"browser: the share sheet failed: %ls\n", error.message().c_str());
  }
}

}

namespace {

struct LaunchWindow {
  HWND hwnd = nullptr;
  HWND owner = nullptr;
  HBITMAP picture = nullptr;
  SIZE picture_size{};
  LONG foot = 0;
  LONG grows = 0;
  bool right = false;
  HBRUSH background = nullptr;
};
LaunchWindow g_launch;

std::wstring LaunchPicturePath(const char* profile_dir, double width, double height) {
  wchar_t name[64];
  swprintf(name, 64, L"\\launch-picture-%.0fx%.0f.png", width, height);
  return Wide(profile_dir) + name;
}

bool SystemIsLight() {
  DWORD light = 1;
  DWORD size = sizeof light;
  RegGetValueW(HKEY_CURRENT_USER,
               L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
               L"AppsUseLightTheme", RRF_RT_REG_DWORD, nullptr, &light, &size);
  return light != 0;
}

HBITMAP LoadLaunchPicture(const std::wstring& path, LONG height, bool right, SIZE* size,
                          COLORREF* edge) {
  const HRESULT com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  HBITMAP bitmap = nullptr;
  {
    ComPtr<IWICImagingFactory> wic;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> frame;
    ComPtr<IWICFormatConverter> converter;
    UINT width = 0, high = 0;
    if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                   IID_PPV_ARGS(&wic))) &&
        SUCCEEDED(wic->CreateDecoderFromFilename(path.c_str(), nullptr, GENERIC_READ,
                                                 WICDecodeMetadataCacheOnDemand, &decoder)) &&
        SUCCEEDED(decoder->GetFrame(0, &frame)) && SUCCEEDED(frame->GetSize(&width, &high)) &&
        width > 0 && static_cast<LONG>(high) == height &&
        SUCCEEDED(wic->CreateFormatConverter(&converter)) &&
        SUCCEEDED(converter->Initialize(frame.Get(), GUID_WICPixelFormat32bppBGR,
                                        WICBitmapDitherTypeNone, nullptr, 0,
                                        WICBitmapPaletteTypeCustom))) {
      BITMAPINFO info{};
      info.bmiHeader.biSize = sizeof info.bmiHeader;
      info.bmiHeader.biWidth = static_cast<LONG>(width);
      info.bmiHeader.biHeight = -static_cast<LONG>(high);
      info.bmiHeader.biPlanes = 1;
      info.bmiHeader.biBitCount = 32;
      info.bmiHeader.biCompression = BI_RGB;
      uint8_t* bits = nullptr;
      bitmap = CreateDIBSection(nullptr, &info, DIB_RGB_COLORS, reinterpret_cast<void**>(&bits),
                                nullptr, 0);
      if (bitmap && SUCCEEDED(converter->CopyPixels(nullptr, width * 4, width * 4 * high, bits))) {
        const uint8_t* pixel = bits + ((high / 2) * width + (right ? 0 : width - 1)) * 4;
        *edge = RGB(pixel[2], pixel[1], pixel[0]);
        *size = {static_cast<LONG>(width), static_cast<LONG>(high)};
      } else if (bitmap) {
        DeleteObject(bitmap);
        bitmap = nullptr;
      }
    }
  }
  if (SUCCEEDED(com)) {
    CoUninitialize();
  }
  return bitmap;
}

int TopEdge(HWND root);

LRESULT CALLBACK LaunchProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
  switch (message) {
    case WM_NCACTIVATE:
      return DefWindowProcW(hwnd, message, TRUE, lparam);
    case WM_NCCALCSIZE: {
      RECT* rect = wparam ? &reinterpret_cast<NCCALCSIZE_PARAMS*>(lparam)->rgrc[0]
                          : reinterpret_cast<RECT*>(lparam);
      const LONG top = rect->top;
      const LRESULT result = DefWindowProcW(hwnd, message, wparam, lparam);
      rect->top = top + (IsZoomed(hwnd) ? TopEdge(hwnd) : 0);
      return result;
    }
    case WM_ERASEBKGND:
      return 1;
    case WM_PAINT: {
      PAINTSTRUCT paint;
      HDC dc = BeginPaint(hwnd, &paint);
      RECT client;
      GetClientRect(hwnd, &client);
      FillRect(dc, &client, g_launch.background);
      if (g_launch.picture) {
        HDC source = CreateCompatibleDC(dc);
        HGDIOBJ old = SelectObject(source, g_launch.picture);
        const LONG width = g_launch.picture_size.cx;
        const LONG foot = g_launch.foot;
        const LONG grows = g_launch.grows;
        const LONG left = g_launch.right ? client.right - width : 0;
        const auto place = [&](LONG from, LONG to, LONG at) {
          if (to > from) {
            BitBlt(dc, left, at, width, to - from, source, 0, from, SRCCOPY);
          }
        };
        place(0, foot + (std::min)(grows, 0L), 0);
        place(foot, g_launch.picture_size.cy, foot + grows);
        if (grows > 0) {
          place(foot - grows, foot, foot);
        }
        SelectObject(source, old);
        DeleteDC(source);
      }
      EndPaint(hwnd, &paint);
      return 0;
    }
  }
  return DefWindowProcW(hwnd, message, wparam, lparam);
}

void WritePng(const std::wstring& path, const std::vector<uint8_t>& pixels, UINT width,
              UINT height) {
  bool written = false;
  {
    ComPtr<IWICImagingFactory> wic;
    ComPtr<IWICBitmap> source;
    ComPtr<IWICStream> stream;
    ComPtr<IWICBitmapEncoder> encoder;
    ComPtr<IWICBitmapFrameEncode> frame;
    ComPtr<IPropertyBag2> options;
    WICPixelFormatGUID format = GUID_WICPixelFormat32bppBGR;
    written =
        SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                   IID_PPV_ARGS(&wic))) &&
        SUCCEEDED(wic->CreateBitmapFromMemory(width, height, GUID_WICPixelFormat32bppBGR,
                                              width * 4, static_cast<UINT>(pixels.size()),
                                              const_cast<BYTE*>(pixels.data()), &source)) &&
        SUCCEEDED(wic->CreateStream(&stream)) &&
        SUCCEEDED(stream->InitializeFromFilename(path.c_str(), GENERIC_WRITE)) &&
        SUCCEEDED(wic->CreateEncoder(GUID_ContainerFormatPng, nullptr, &encoder)) &&
        SUCCEEDED(encoder->Initialize(stream.Get(), WICBitmapEncoderNoCache)) &&
        SUCCEEDED(encoder->CreateNewFrame(&frame, &options)) &&
        SUCCEEDED(frame->Initialize(options.Get())) && SUCCEEDED(frame->SetSize(width, height)) &&
        SUCCEEDED(frame->SetPixelFormat(&format)) &&
        SUCCEEDED(frame->WriteSource(source.Get(), nullptr)) && SUCCEEDED(frame->Commit()) &&
        SUCCEEDED(encoder->Commit());
  }
  if (!written) {
    DeleteFileW(path.c_str());
  }
}

void CaptureLaunchWindow(HWND window) {
  const char* path = getenv("BROWSER_LAUNCH_CAPTURE");
  RECT frame{};
  if (!path || !*path || !GetWindowRect(window, &frame)) {
    return;
  }
  const int width = frame.right - frame.left;
  const int height = frame.bottom - frame.top;
  if (width < 1 || height < 1) {
    return;
  }
  BITMAPINFO info{};
  info.bmiHeader = {sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB};
  void* bits = nullptr;
  HDC screen = GetDC(nullptr);
  if (HBITMAP bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &bits, nullptr, 0)) {
    HDC dc = CreateCompatibleDC(screen);
    HGDIOBJ was = SelectObject(dc, bitmap);
    const bool printed = PrintWindow(window, dc, PW_RENDERFULLCONTENT);
    GdiFlush();
    SelectObject(dc, was);
    DeleteDC(dc);
    if (printed) {
      const auto* start = static_cast<const uint8_t*>(bits);
      const std::vector<uint8_t> pixels(start, start + static_cast<size_t>(width) * height * 4);
      const HRESULT com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
      WritePng(Wide(path), pixels, static_cast<UINT>(width), static_cast<UINT>(height));
      if (SUCCEEDED(com)) {
        CoUninitialize();
      }
    }
    DeleteObject(bitmap);
  }
  ReleaseDC(nullptr, screen);
}

}

void HostLater(void (*task)(void)) {
  Later(task);
}

namespace {

UINT_PTR const kFrame = 3;

std::map<HWND, bool>& WindowButtonsShown() {
  static std::map<HWND, bool> shown;
  return shown;
}

int TopEdge(HWND root) {
  const UINT dpi = GetDpiForWindow(root);
  return GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
}

bool OverSplitHandle(HWND root, POINT at) {
  const double half = 16 * Scale(root);
  int pages = 0;
  bool over = false;
  for (HWND child = GetWindow(root, GW_CHILD); child; child = GetWindow(child, GW_HWNDNEXT)) {
    wchar_t name[18] = {};
    if (!IsWindowVisible(child) || !GetClassNameW(child, name, std::size(name)) ||
        wcsncmp(name, L"Chrome_WidgetWin_", 17) != 0) {
      continue;
    }
    RECT page;
    GetWindowRect(child, &page);
    MapWindowPoints(HWND_DESKTOP, root, reinterpret_cast<POINT*>(&page), 2);
    ++pages;
    over |= at.y < page.top && std::abs(at.x - (page.left + page.right) / 2.0) <= half;
  }
  return pages > 1 && over;
}

int FrameHit(HWND root, POINT at) {
  if (!root || !(GetWindowLongPtrW(root, GWL_STYLE) & WS_CAPTION)) {
    return 0;
  }
  ScreenToClient(root, &at);
  RECT client{};
  GetClientRect(root, &client);
  const int edge = TopEdge(root);
  if (!IsZoomed(root) && at.y >= 0 && at.y < edge && !OverSplitHandle(root, at)) {
    return at.x < 2 * edge                   ? HTTOPLEFT
           : at.x >= client.right - 2 * edge ? HTTOPRIGHT
                                             : HTTOP;
  }
  const double scale = Scale(root);
  const bool right = SidebarRight().count(root);
  const double across = right ? client.right / scale - at.x / scale : at.x / scale;
  auto shown = WindowButtonsShown().find(root);
  if (shown != WindowButtonsShown().end() && shown->second && std::abs(across - 43) <= 11 &&
      std::abs(at.y / scale - 22) <= 11) {
    return HTMAXBUTTON;
  }
  return 0;
}

std::map<HWND, HWND>& FrameUi() {
  static std::map<HWND, HWND> ui;
  return ui;
}

void (*g_ui_keyboard_left)(void* ui_view) = nullptr;

LRESULT CALLBACK FrameChildProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam, UINT_PTR,
                                DWORD_PTR) {
  if (message == WM_NCHITTEST &&
      FrameHit(GetAncestor(hwnd, GA_ROOT), {GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)})) {
    return HTTRANSPARENT;
  }
  if (message == WM_KILLFOCUS && g_ui_keyboard_left) {
    Later([hwnd] {
      if (IsWindow(hwnd) && GetFocus() != hwnd && g_ui_keyboard_left) {
        g_ui_keyboard_left(GetParent(hwnd));
      }
    });
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}

std::vector<HWND>& LittleViews() {
  static std::vector<HWND> views;
  return views;
}

bool IsLittle(HWND root) {
  return std::any_of(LittleViews().begin(), LittleViews().end(),
                     [root](HWND view) { return GetAncestor(view, GA_ROOT) == root; });
}

HWND WindowBehind(HWND root) {
  for (HWND next = GetWindow(root, GW_HWNDNEXT); next; next = GetWindow(next, GW_HWNDNEXT)) {
    BOOL cloaked = FALSE;
    DwmGetWindowAttribute(next, DWMWA_CLOAKED, &cloaked, sizeof cloaked);
    RECT rect{};
    GetWindowRect(next, &rect);
    const LONG_PTR extended = GetWindowLongPtrW(next, GWL_EXSTYLE);
    if (IsWindowVisible(next) && !cloaked && !IsIconic(next) && IsWindowEnabled(next) &&
        !(extended & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) && !IsRectEmpty(&rect)) {
      return next;
    }
  }
  return nullptr;
}

HHOOK g_giving_way = nullptr;
HWND g_giving_way_root = nullptr;
bool g_gave_way = false;
int g_give_ways = 0;

LRESULT CALLBACK HoldActivation(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HCBT_ACTIVATE && !reinterpret_cast<CBTACTIVATESTRUCT*>(lparam)->fMouse) {
    return 1;
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void StopGivingWay() {
  if (g_giving_way) {
    UnhookWindowsHookEx(std::exchange(g_giving_way, nullptr));
  }
  g_giving_way_root = nullptr;
  g_gave_way = false;
}

void StopGivingWayLater() {
  Later([give_way = g_give_ways] {
    if (give_way == g_give_ways) {
      StopGivingWay();
    }
  });
}

void LittleHiding(HWND root) {
  if (GetForegroundWindow() != root || !IsLittle(root)) {
    return;
  }
  HWND behind = WindowBehind(root);
  DWORD owner = 0;
  if (!behind || (GetWindowThreadProcessId(behind, &owner), owner == GetCurrentProcessId())) {
    return;
  }
  if (!g_giving_way) {
    g_giving_way = SetWindowsHookExW(WH_CBT, HoldActivation, nullptr, GetCurrentThreadId());
  }
  g_giving_way_root = root;
  g_gave_way = false;
  After(5, [give_way = ++g_give_ways] {
    if (give_way == g_give_ways && g_giving_way) {
      StopGivingWay();
      fprintf(stderr, "browser: little window gave way for 5 s without going\n");
    }
  });
  wchar_t title[128] = L"";
  InternalGetWindowText(behind, title, static_cast<int>(std::size(title)));
  if (!SetForegroundWindow(behind)) {
    g_gave_way = true;
    if (Checked()) {
      fprintf(stderr, "browser: little window couldn't give way to %s\n", Utf8(title).c_str());
    }
    return;
  }
  if (Checked()) {
    fprintf(stderr, "browser: little window gave way to %s\n", Utf8(title).c_str());
  }
}

void OtherAppInFront() {
  DWORD process = 0;
  HWND front = GetForegroundWindow();
  if (g_giving_way && !g_gave_way && front && GetWindowThreadProcessId(front, &process) &&
      process != GetCurrentProcessId()) {
    g_gave_way = true;
    if (!g_giving_way_root) {
      StopGivingWayLater();
    }
  }
}

LRESULT CALLBACK FrameProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam, UINT_PTR,
                           DWORD_PTR) {
  switch (message) {
    case WM_WINDOWPOSCHANGING:
      if (reinterpret_cast<WINDOWPOS*>(lparam)->flags & SWP_HIDEWINDOW) {
        LittleHiding(hwnd);
      } else if ((reinterpret_cast<WINDOWPOS*>(lparam)->flags & SWP_SHOWWINDOW) &&
                 hwnd == g_giving_way_root) {
        StopGivingWay();
      }
      break;
    case WM_NCCALCSIZE: {
      if (!wparam || !(GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_CAPTION)) {
        break;
      }
      auto* params = reinterpret_cast<NCCALCSIZE_PARAMS*>(lparam);
      const LONG top = params->rgrc[0].top;
      const LRESULT result = DefSubclassProc(hwnd, message, wparam, lparam);
      params->rgrc[0].top = top + (IsZoomed(hwnd) ? TopEdge(hwnd) : 0);
      return result;
    }
    case WM_NCHITTEST:
      if (const int hit = FrameHit(hwnd, {GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)})) {
        return hit;
      }
      break;
    case WM_NCMOUSEMOVE:
      if (auto ui = FrameUi().find(hwnd); ui != FrameUi().end()) {
        TRACKMOUSEEVENT leave{sizeof leave, TME_LEAVE | TME_NONCLIENT, hwnd, 0};
        TrackMouseEvent(&leave);
        SendMessageW(ui->second, WM_NCMOUSEMOVE, wparam, lparam);
      }
      break;
    case WM_NCMOUSELEAVE:
      if (auto ui = FrameUi().find(hwnd); ui != FrameUi().end()) {
        SendMessageW(ui->second, WM_NCMOUSEMOVE, HTNOWHERE, MAKELPARAM(-32000, -32000));
      }
      break;
    case WM_NCLBUTTONDOWN:
    case WM_NCLBUTTONDBLCLK:
      if (wparam == HTMAXBUTTON) {
        return 0;
      }
      break;
    case WM_NCLBUTTONUP:
      if (wparam == HTMAXBUTTON) {
        PostMessageW(hwnd, WM_SYSCOMMAND, IsZoomed(hwnd) ? SC_RESTORE : SC_MAXIMIZE, 0);
        return 0;
      }
      break;
    case WM_ACTIVATEAPP:
      AppActivating(wparam, static_cast<DWORD>(lparam));
      break;
    case WM_NCDESTROY:
      if (hwnd == g_giving_way_root) {
        g_giving_way_root = nullptr;
        if (g_gave_way) {
          StopGivingWayLater();
        }
      }
      WindowButtonsShown().erase(hwnd);
      SidebarRight().erase(hwnd);
      FrameUi().erase(hwnd);
      std::erase_if(LittleViews(), [hwnd](HWND view) {
        return !IsWindow(view) || GetAncestor(view, GA_ROOT) == hwnd;
      });
      break;
    case WM_SETTINGCHANGE:
      if (wparam == SPI_SETCLIENTAREAANIMATION && g_reduce_motion_changed) {
        g_reduce_motion_changed();
      }
      break;
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}

void TakeTitleBar(void* ui_view) {
  HWND root = Root(ui_view);
  DWORD_PTR data = 0;
  if (!root || GetWindowSubclass(root, FrameProc, kFrame, &data)) {
    return;
  }
  SetWindowSubclass(root, FrameProc, kFrame, 0);
  if (HWND ui = GetWindow(Hwnd(ui_view), GW_CHILD)) {
    SetWindowSubclass(ui, FrameChildProc, kFrame, 0);
    FrameUi()[root] = ui;
  }
  Later([root] {
    if (IsWindow(root)) {
      SetWindowPos(root, nullptr, 0, 0, 0, 0,
                   SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
  });
}

struct MemoryWatch {
  HANDLE low = nullptr;
  HANDLE high = nullptr;
  HANDLE wait = nullptr;
  void (*pressed)(void) = nullptr;
};
MemoryWatch g_memory;

void WaitForMemory(bool low);

void CALLBACK MemoryChanged(PVOID low, BOOLEAN) {
  Later([low = low != nullptr] {
    if (low) {
      g_memory.pressed();
    }
    WaitForMemory(!low);
  });
}

void WaitForMemory(bool low) {
  if (g_memory.wait) {
    UnregisterWaitEx(g_memory.wait, nullptr);
    g_memory.wait = nullptr;
  }
  RegisterWaitForSingleObject(&g_memory.wait, low ? g_memory.low : g_memory.high, MemoryChanged,
                              low ? &g_memory : nullptr, INFINITE, WT_EXECUTEONLYONCE);
}

}

extern "C" {

void host_centered(double width, double height, double* x, double* y) {
  RECT work;
  SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
  const double scale = GetDpiForSystem() / 96.0;
  *x = (work.left + work.right) / 2.0 / scale - width / 2;
  *y = (work.top + work.bottom) / 2.0 / scale - height / 2;
}

void host_preview_frameless() {
  SetWindowsHookExW(WH_CBT, PreviewWindowMade, nullptr, GetCurrentThreadId());
}

void host_show_launch_window(const char* profile_dir, double x, double y, double width,
                             double height, bool maximized, double picture_width,
                             double picture_height, double foot_top, bool right) {
  static const wchar_t* launch_class = [] {
    WNDCLASSW window_class{};
    window_class.lpfnWndProc = LaunchProc;
    window_class.hInstance = GetModuleHandleW(nullptr);
    window_class.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    window_class.hIcon = LoadIconW(GetModuleHandleW(L"chrome.dll"), MAKEINTRESOURCEW(101));
    window_class.lpszClassName = L"BrowserLaunch";
    RegisterClassW(&window_class);
    return window_class.lpszClassName;
  }();
  const double scale = GetDpiForSystem() / 96.0;
  g_launch.owner = CreateWindowExW(0, launch_class, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr,
                                   GetModuleHandleW(nullptr), nullptr);
  HWND window = CreateWindowExW(
      WS_EX_LAYERED | WS_EX_TRANSPARENT, launch_class, L"", WS_OVERLAPPEDWINDOW,
      static_cast<int>(std::lround(x * scale)), static_cast<int>(std::lround(y * scale)),
      static_cast<int>(std::lround(width * scale)), static_cast<int>(std::lround(height * scale)),
      g_launch.owner, nullptr, GetModuleHandleW(nullptr), nullptr);
  if (!window) {
    host_close_launch_window();
    return;
  }
  SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
  const bool light = SystemIsLight();
  const BOOL dark = !light;
  DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark, sizeof dark);
  RECT client{};
  GetClientRect(window, &client);
  COLORREF color = light ? RGB(232, 232, 232) : RGB(38, 38, 38);
  if (!maximized && picture_width > 0) {
    const LONG grows = std::lround(height * scale) - std::lround(picture_height * scale);
    g_launch.picture =
        LoadLaunchPicture(LaunchPicturePath(profile_dir, picture_width, picture_height),
                          client.bottom - grows, right, &g_launch.picture_size, &color);
    g_launch.grows = grows;
    g_launch.right = right;
    g_launch.foot = std::clamp(std::lround(foot_top * scale), 0L, g_launch.picture_size.cy);
  }
  g_launch.background = CreateSolidBrush(color);
  g_launch.hwnd = window;
  if (g_launch.picture) {
    fprintf(stderr, "browser: launch picture shown\n");
  }
  ShowWindow(window, maximized ? SW_SHOWMAXIMIZED : SW_SHOW);
  UpdateWindow(window);
}

void host_close_launch_window(void) {
  if (g_launch.hwnd) {
    CaptureLaunchWindow(g_launch.hwnd);
    DestroyWindow(g_launch.hwnd);
  }
  if (g_launch.owner) {
    DestroyWindow(g_launch.owner);
  }
  if (g_launch.picture) {
    DeleteObject(g_launch.picture);
  }
  if (g_launch.background) {
    DeleteObject(g_launch.background);
  }
  g_launch = {};
}

bool host_save_launch_pixels(void* ui_view, const char* profile_dir, const uint8_t* pixels,
                             size_t columns, size_t rows) {
  HWND root = Root(ui_view);
  double x = 0, y = 0, frame_width = 0, frame_height = 0;
  const bool framed = root && host_window_frame(ui_view, &x, &y, &frame_width, &frame_height);
  const std::wstring dir = Wide(profile_dir);
  WIN32_FIND_DATAW found;
  HANDLE find = FindFirstFileW((dir + L"\\launch-picture-*").c_str(), &found);
  if (find != INVALID_HANDLE_VALUE) {
    do {
      DeleteFileW((dir + L"\\" + found.cFileName).c_str());
    } while (FindNextFileW(find, &found));
    FindClose(find);
  }
  const bool full_screen = root && !(GetWindowLongPtrW(root, GWL_STYLE) & WS_CAPTION);
  if (!framed || !IsWindowVisible(root) || full_screen || !pixels || columns < 1 || rows < 1) {
    return false;
  }
  std::thread([path = LaunchPicturePath(profile_dir, frame_width, frame_height),
               pixels = std::vector<uint8_t>(pixels, pixels + columns * rows * 4),
               columns = static_cast<UINT>(columns), rows = static_cast<UINT>(rows)] {
    const HRESULT com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    WritePng(path, pixels, columns, rows);
    if (SUCCEEDED(com)) {
      CoUninitialize();
    }
  }).detach();
  return true;
}

void host_watch_finished_launching(void (*finished)(void)) {
  finished();
}

size_t host_screens(double* frames, size_t count) {
  std::vector<RECT> works;
  EnumDisplayMonitors(nullptr, nullptr, CollectMonitor, reinterpret_cast<LPARAM>(&works));
  const double scale = GetDpiForSystem() / 96.0;
  for (size_t i = 0; i < works.size() && i < count; ++i) {
    frames[i * 4] = works[i].left / scale;
    frames[i * 4 + 1] = works[i].top / scale;
    frames[i * 4 + 2] = (works[i].right - works[i].left) / scale;
    frames[i * 4 + 3] = (works[i].bottom - works[i].top) / scale;
  }
  return works.size();
}

bool host_pointer(double* x, double* y) {
  POINT point{};
  if (!GetCursorPos(&point)) {
    return false;
  }
  const double scale = GetDpiForSystem() / 96.0;
  *x = point.x / scale;
  *y = point.y / scale;
  return true;
}

bool host_window_frame(void* ui_view, double* x, double* y, double* width, double* height) {
  HWND root = Root(ui_view);
  RECT rect{};
  if (auto closed = ClosedFrames().find(Hwnd(ui_view)); !root && closed != ClosedFrames().end()) {
    if (closed->second.maximized) {
      return false;
    }
    rect = closed->second.rect;
  } else if (!root || IsIconic(root) || IsZoomed(root)) {
    return false;
  } else {
    GetWindowRect(root, &rect);
  }
  Logical(rect, x, y, width, height);
  return true;
}

bool host_window_restored_frame(void* ui_view, double* x, double* y, double* width,
                                double* height) {
  HWND root = Root(ui_view);
  RECT rect{};
  if (auto closed = ClosedFrames().find(Hwnd(ui_view)); !root && closed != ClosedFrames().end()) {
    if (!closed->second.maximized) {
      return false;
    }
    rect = closed->second.rect;
  } else if (!root || !IsZoomed(root) || !RestoredRect(root, &rect)) {
    return false;
  }
  Logical(rect, x, y, width, height);
  return true;
}

void host_watch_fd(int, void (*)(void)) {}

void* host_ui_view(void) {
  static const wchar_t* holder_class = [] {
    WNDCLASSW window_class{};
    window_class.lpfnWndProc = HolderProc;
    window_class.hInstance = GetModuleHandleW(nullptr);
    window_class.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    window_class.lpszClassName = L"BrowserUI";
    RegisterClassW(&window_class);
    OleInitialize(nullptr);
    return window_class.lpszClassName;
  }();
  WatchForeground();
  WatchHeldEscape();
  HWND holder = CreateWindowExW(0, holder_class, L"", WS_POPUP | WS_CLIPCHILDREN, 0, 0, 0, 0,
                                nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
  UiViews().push_back(holder);
  MadeUiViews().push_back(holder);
  auto* target = new DropTarget(holder);
  if (SUCCEEDED(RegisterDragDrop(holder, target))) {
    DropTargets()[holder] = target;
  } else {
    target->Release();
  }
  return holder;
}

void host_start_window_move(void* ui_view) {
  HWND root = Root(ui_view);
  HWND ui = GetWindow(Hwnd(ui_view), GW_CHILD);
  Later([root, ui] {
    if (!IsWindow(root)) {
      return;
    }
    ReleaseCapture();
    SendMessageW(root, WM_SYSCOMMAND, SC_MOVE | HTCAPTION, 0);
    if (IsWindow(ui)) {
      POINT at{};
      GetCursorPos(&at);
      ScreenToClient(ui, &at);
      PostMessageW(ui, WM_LBUTTONUP, 0, MAKELPARAM(at.x, at.y));
    }
  });
}

bool host_window_maximized(void* ui_view) {
  HWND root = Root(ui_view);
  return root && IsZoomed(root);
}

void host_maximize_window(void* ui_view) {
  HWND root = Root(ui_view);
  if (!root) {
    return;
  }
  HWND key = GetForegroundWindow();
  DWORD process = 0;
  GetWindowThreadProcessId(key, &process);
  const bool in_front = process == GetCurrentProcessId();
  if (!in_front) {
    key = GetActiveWindow();
  }
  SendMessageW(root, WM_SYSCOMMAND, SC_MAXIMIZE, 0);
  if (key && key != root && key != g_launch.hwnd) {
    if (in_front) {
      SetForegroundWindow(key);
    } else {
      SetActiveWindow(key);
    }
  }
  if (g_launch.hwnd) {
    SetWindowPos(g_launch.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
  }
}

namespace {
bool g_jump_list_wanted = false;
bool g_jump_list_set = false;
void WriteJumpList();
constexpr double kJumpListAfter = 2;
}

namespace {
HWND g_held = nullptr;
UINT_PTR const kHeld = 4;
HWND FirstRunWindow();

LRESULT CALLBACK HeldProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam, UINT_PTR,
                          DWORD_PTR) {
  if (hwnd == g_held) {
    if (message == WM_WINDOWPOSCHANGING) {
      auto* position = reinterpret_cast<WINDOWPOS*>(lparam);
      position->flags &= ~SWP_SHOWWINDOW;
      position->flags |= SWP_NOACTIVATE;
    } else if (message == WM_ACTIVATE && LOWORD(wparam) != WA_INACTIVE) {
      if (HWND first_run = FirstRunWindow()) {
        Later([first_run] {
          if (g_held && IsWindow(first_run)) {
            SetForegroundWindow(first_run);
          }
        });
      }
    } else if (message == WM_SETTINGCHANGE && wparam == SPI_SETCLIENTAREAANIMATION &&
               g_reduce_motion_changed) {
      g_reduce_motion_changed();
    }
  }
  return DefSubclassProc(hwnd, message, wparam, lparam);
}
}

void host_hold_window(void* ui_view) {
  HWND root = Root(ui_view);
  if (!root) {
    return;
  }
  g_held = root;
  SetWindowSubclass(root, HeldProc, kHeld, 0);
  ShowWindow(root, SW_HIDE);
  if (Checked()) {
    fprintf(stderr, "browser: window held off screen\n");
  }
}

void host_show_window(void* ui_view) {
  HWND root = Root(ui_view);
  if (root && root == g_held) {
    g_held = nullptr;
    RemoveWindowSubclass(root, HeldProc, kHeld);
  }
  TakeTitleBar(ui_view);
  ShowWindow(root, SW_SHOW);
  SetForegroundWindow(root);
  if (g_jump_list_wanted && !std::exchange(g_jump_list_set, true)) {
    After(kJumpListAfter, WriteJumpList);
  }
  if (g_launch.hwnd) {
    SetWindowPos(g_launch.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
  }
}

void host_show_window_behind(void* ui_view, void* above_ui_view) {
  HWND root = Root(ui_view);
  if (!root) {
    return;
  }
  TakeTitleBar(ui_view);
  HWND above = Root(above_ui_view);
  if (!above) {
    host_show_window(ui_view);
    return;
  }
  SetWindowPos(root, above, 0, 0, 0, 0,
               SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

void host_cascaded(void* ui_view, double* x, double* y, double* width, double* height) {
  HWND root = Root(ui_view);
  RECT rect{};
  GetWindowRect(root, &rect);
  const double scale = Scale(root);
  const double step = GetSystemMetrics(SM_CYCAPTION) / scale;
  *x = rect.left / scale + step;
  *y = rect.top / scale + step;
  *width = (rect.right - rect.left) / scale;
  *height = (rect.bottom - rect.top) / scale;
}

void host_set_window_title(void* ui_view, const char* title) {
  SetWindowTextW(Root(ui_view), Wide(title).c_str());
}

void host_set_window_light(void* ui_view, bool light) {}

bool host_has_window_material(void) {
  return false;
}

void host_set_app_appearance(int appearance) {}

void host_activate(void* ui_view) {
  HWND root = Root(ui_view);
  if (IsIconic(root)) {
    ShowWindow(root, SW_RESTORE);
  }
  SetForegroundWindow(root);
}

void host_set_window_little(void* ui_view, bool grows) {
  LittleViews().push_back(Hwnd(ui_view));
}
void host_grow_little_window(void* ui_view) {}

void host_set_window_shown(void* ui_view, bool shown) {}
bool host_window_shown(void* ui_view) {
  return true;
}

namespace {
std::wstring BrowserModelId();

}

void host_add_dock_items(int (*little)(void), void (*chosen)(int item)) {
  g_jump_list_wanted = true;
  if (!UiViews().empty() && !std::exchange(g_jump_list_set, true)) {
    After(kJumpListAfter, WriteJumpList);
  }
}

void host_watch_key_window(void (*changed)(void* ui_view)) {
  g_key_window_changed = changed;
  WatchForeground();
}

void host_watch_full_screen(void (*)(void*, bool)) {}

void host_window_opened(void* ui_view, uint64_t window) {
  WindowIds()[ui_view] = window;
  TellMain(GetForegroundWindow());
}

void host_watch_window_main(void (*changed)(void* ui_view, bool main)) {
  g_window_main_changed = changed;
  WatchForeground();
  TellMain(GetForegroundWindow());
}

void host_watch_swipes(bool (*)(void*, double, double, bool)) {}
void host_watch_option_taps(void (*)(void*)) {}

void host_watch_ui_keyboard(void (*left)(void* ui_view)) {
  g_ui_keyboard_left = left;
}

bool host_after_menus(void (*)(void)) { return false; }

void host_watch_resigning_active(void (*resigning)(void)) {
  g_resigning_active = resigning;
  WatchForeground();
}

void host_watch_active(void (*became_active)(void)) {
  g_became_active = became_active;
  WatchForeground();
}

constexpr wchar_t kProgId[] = L"WovenHTML";

bool ChoiceIsOurs(const wchar_t* scheme) {
  std::wstring path =
      L"Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\";
  path += scheme;
  path += L"\\UserChoice";
  HKEY key = nullptr;
  if (RegOpenKeyExW(HKEY_CURRENT_USER, path.c_str(), 0, KEY_QUERY_VALUE, &key) != ERROR_SUCCESS) {
    return false;
  }
  wchar_t progid[128] = {};
  DWORD size = sizeof progid - sizeof(wchar_t);
  DWORD type = 0;
  const LONG read =
      RegQueryValueExW(key, L"ProgId", nullptr, &type, reinterpret_cast<BYTE*>(progid), &size);
  RegCloseKey(key);
  return read == ERROR_SUCCESS && type == REG_SZ && lstrcmpiW(progid, kProgId) == 0;
}

bool host_reduce_motion(void) {
  BOOL animations = TRUE;
  return SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animations, 0) && !animations;
}

void host_watch_reduce_motion(void (*changed)(void)) {
  g_reduce_motion_changed = changed;
}

bool host_twelve_hour_clock(void) {
  wchar_t format[80] = {};
  if (!GetLocaleInfoEx(LOCALE_NAME_USER_DEFAULT, LOCALE_STIMEFORMAT, format, ARRAYSIZE(format))) {
    return false;
  }
  bool quoted = false;
  for (const wchar_t* c = format; *c; ++c) {
    if (*c == L'\'') {
      quoted = !quoted;
    } else if (!quoted && *c == L'h') {
      return true;
    }
  }
  return false;
}

bool host_is_default_browser(void) {
  return ChoiceIsOurs(L"http") && ChoiceIsOurs(L"https");
}

void host_make_default_browser(void (*answered)(void)) {
  Later([answered] {
    ShellExecuteW(nullptr, L"open", L"ms-settings:defaultapps?registeredAppUser=woven", nullptr,
                  nullptr, SW_SHOWNORMAL);
    answered();
  });
}

double host_since_launch(void) {
  FILETIME created, exited, kernel, user, now;
  GetProcessTimes(GetCurrentProcess(), &created, &exited, &kernel, &user);
  GetSystemTimePreciseAsFileTime(&now);
  auto ticks = [](FILETIME time) {
    return (static_cast<ULONGLONG>(time.dwHighDateTime) << 32) | time.dwLowDateTime;
  };
  return (ticks(now) - ticks(created)) / 1e4;
}

void host_forget_window(void* ui_view) {
  Disown(Root(ui_view));
  FocusAfterOverlay().erase(Root(ui_view));
  for (auto* corners : {&g_find_bars, &g_offers}) {
    if (auto it = corners->find(ui_view); it != corners->end()) {
      Forget(it->second.floating);
      corners->erase(it);
    }
  }
  if (auto it = g_reveals.find(ui_view); it != g_reveals.end()) {
    Forget(it->second.floating);
    g_reveals.erase(it);
  }
  if (g_foot_bar_over == ui_view) {
    host_hide_foot_bar();
  }
  if (g_mini_bar_over == ui_view) {
    host_hide_mini_bar();
  }
  if (g_toast_over == ui_view) {
    host_hide_toast();
  }
  if (g_link_shown_over == ui_view) {
    g_link_shown_over = nullptr;
    host_hide_link_target(0);
  }
  g_pane_corners.erase(ui_view);
  g_page_lefts.erase(ui_view);
  std::erase(UiViews(), Hwnd(ui_view));
  ClosedFrames().erase(Hwnd(ui_view));
}

void host_add_overlay(int overlay, void* overlay_view, double, void (*dismissed)(void)) {
  Adopt(g_overlays[overlay], overlay_view, kOverlayNames[overlay], false, dismissed);
  g_overlays[overlay].overlay = overlay;
}

void host_set_shadow_margin(void* view, double above, double sides, double below) {
  const auto found = FloatingByHwnd().find(Hwnd(view));
  if (found == FloatingByHwnd().end()) {
    return;
  }
  Floating& floating = *found->second;
  floating.margin_above = above;
  floating.margin_sides = sides;
  floating.margin_below = below;
}

void host_set_overlay_shape(int, const double*, size_t) {}
void host_set_overlay_radius(int, double) {}
void host_set_overlay_elevation(int, float, double, float, double, double) {}
void host_set_overlay_growth(int, double, double) {}
void host_set_overlay_shrink(int) {}
void host_set_overlay_motion(int, double, double, double, double, double, double, double) {}
void host_set_overlays_still(bool) {}

void host_show_overlay(int overlay,
                       void* ui_view,
                       bool centered,
                       double left,
                       double top,
                       double width) {
  for (int each = 0; each < int(std::size(g_overlays)); ++each) {
    if (each != overlay) {
      DismissOverlay(each);
    }
  }
  double content_width, content_height;
  ContentSize(Root(ui_view), &content_width, &content_height);
  if (centered) {
    left = (content_width - width) / 2;
    top = content_height / 2 - top;
  } else if (left + width > content_width - 8) {
    left = content_width - 8 - width;
  }
  Floating& floating = g_overlays[overlay];
  if (HWND key = GetForegroundWindow(); key != floating.hwnd) {
    wchar_t name[18] = {};
    const bool chromium = key && GetClassNameW(key, name, std::size(name)) &&
                          wcsncmp(name, L"Chrome_WidgetWin_", 17) == 0;
    floating.keyboard_from = chromium && GetWindow(key, GW_OWNER) == Root(ui_view) ? key : nullptr;
  }
  Step(floating.life, OverlayEvent::kShow, kLater);
  const int shows = ++floating.shows;
  Later([=, &floating] {
    if (shows != floating.shows || !floating.hwnd) {
      ReleaseKeys(floating.hwnd);
      return;
    }
    HWND root = Root(ui_view);
    if (!root || !IsWindowVisible(root) || IsIconic(root)) {
      ReleaseKeys(nullptr);
      DismissOverlay(overlay);
      return;
    }
    const bool was_shown = IsWindowVisible(floating.hwnd);
    if (!was_shown) {
      const double scale = Scale(root);
      POINT origin{std::lround((left - floating.margin_sides) * scale),
                   std::lround((top - floating.margin_above) * scale)};
      ClientToScreen(root, &origin);
      double own_width, own_height;
      WindowSize(floating.hwnd, &own_width, &own_height);
      SetWindowPos(floating.hwnd, nullptr, origin.x, origin.y,
                   static_cast<int>(std::lround((width + 2 * floating.margin_sides) * scale)),
                   static_cast<int>(std::lround(own_height * scale)),
                   SWP_NOACTIVATE | SWP_NOZORDER);
      SendMessageW(floating.hwnd, WM_PAINT, 0, 0);
    }
    Show(floating, ui_view, left, top, width, -1, true);
    if (overlay != kFolderPreview && GetForegroundWindow() != floating.hwnd) {
      ReleaseKeys(nullptr);
      DismissOverlay(overlay);
      return;
    }
    ReleaseKeys(floating.hwnd);
    if (!IsWindowVisible(floating.hwnd)) {
      return;
    }
    double own_width, own_height;
    PanelSize(floating, &own_width, &own_height);
    fprintf(stderr, "browser: %s at %g %g %g %g\n", kOverlayNames[overlay], left, top, width,
            std::round(own_height));
    if (!was_shown) {
      fprintf(stderr, "browser: %s shown\n", kOverlayNames[overlay]);
    }
  });
}

void host_set_overlay_height(int overlay, double height) {
  Floating& floating = g_overlays[overlay];
  if (!floating.hwnd) {
    return;
  }
  RECT rect{};
  GetWindowRect(floating.hwnd, &rect);
  const double tall = height + floating.margin_above + floating.margin_below;
  if (rect.bottom - rect.top == static_cast<int>(std::lround(tall * Scale(floating.hwnd)))) {
    return;
  }
  Resize(floating, height);
  fprintf(stderr, "browser: %s height %g\n", kOverlayNames[overlay], height);
  if (HasMargin(floating) && IsWindowVisible(floating.hwnd)) {
    LogPanel(floating);
  }
}

void host_hide_overlay(int overlay) {
  CloseOverlay(overlay);
}

void host_dismiss_overlay(int overlay) {
  DismissOverlay(overlay);
}

void host_hold_keys(void) {
  HoldKeys(nullptr);
}

void host_release_held_keys(void) {
  if (g_holding_keys && !g_keys_for) {
    ReleaseKeys(nullptr);
  }
}

void host_add_find_bar(void* ui_view, void* find_bar_view, double right, double top) {
  Corner& corner = g_find_bars[ui_view];
  Adopt(corner.floating, find_bar_view, "find bar", false, nullptr);
  corner.right = right;
  corner.top = top;
}

void host_press_page(void*, double, double) {}

void host_show_find_bar(void* ui_view, bool keyboard) {
  if (auto it = g_find_bars.find(ui_view); it != g_find_bars.end()) {
    HWND hwnd = it->second.floating.hwnd;
    const bool was_shown = hwnd && IsWindowVisible(hwnd);
    ShowCorner(it->second, ui_view, keyboard);
    if (keyboard) {
      ReleaseKeys(hwnd);
    }
    if (!was_shown && hwnd && IsWindowVisible(hwnd)) {
      fprintf(stderr, "browser: find bar shown\n");
    }
  }
}

void host_add_offer(void* ui_view, void* offer_view, double right, double top) {
  Corner& corner = g_offers[ui_view];
  Adopt(corner.floating, offer_view, "offer", false, nullptr);
  corner.right = right;
  corner.top = top;
}

void host_show_offer(void* ui_view) {
  if (auto it = g_offers.find(ui_view); it != g_offers.end()) {
    ShowCorner(it->second, ui_view, false);
    if (IsWindowVisible(it->second.floating.hwnd)) {
      fprintf(stderr, "browser: offer shown\n");
    }
  }
}

void host_hide_offer(void* ui_view) {
  if (auto it = g_offers.find(ui_view); it != g_offers.end()) {
    const bool shown = IsWindowVisible(it->second.floating.hwnd);
    Hide(it->second.floating);
    if (shown) {
      fprintf(stderr, "browser: offer hidden\n");
    }
  }
}

void host_set_pane_corner(void* ui_view, double left, double right, double top) {
  g_pane_corners[ui_view] = {right, top};
  g_page_lefts[ui_view] = left;
  if (HWND root = Root(ui_view)) {
    PlaceCorners(root);
  }
}

void host_add_drop_targets(void* view) {
  Adopt(g_drop_targets, view, "drop targets", true, nullptr);
}

void host_show_drop_targets(void* ui_view) {
  double width, height;
  ContentSize(Root(ui_view), &width, &height);
  const bool shown = g_drop_targets.hwnd && IsWindowVisible(g_drop_targets.hwnd);
  Show(g_drop_targets, ui_view, 0, 0, width, height, false);
  if (!shown && g_drop_targets.hwnd && IsWindowVisible(g_drop_targets.hwnd)) {
    fprintf(stderr, "browser: drop targets shown\n");
  }
}

void host_hide_drop_targets(void) {
  const bool shown = g_drop_targets.hwnd && IsWindowVisible(g_drop_targets.hwnd);
  Hide(g_drop_targets);
  if (shown) {
    fprintf(stderr, "browser: drop targets hidden\n");
  }
}

void host_add_dialog(void* dialog_view) {
  Adopt(g_dialog, dialog_view, "dialog", false, nullptr);
  g_dialog.ui_closes = true;
}

static HWND g_dialog_asking = nullptr;
static bool g_dialog_rests = false;

void host_show_dialog(void* ui_view, double x, double y, double width, double height,
                      bool keyboard) {
  HWND root = Root(ui_view);
  const bool shown = g_dialog.hwnd && IsWindowVisible(g_dialog.hwnd);
  const bool back = keyboard && shown && g_dialog_rests;
  g_dialog_rests = !keyboard;
  if (!keyboard) {
    g_dialog_lent = root;
  } else if (!shown || back) {
    g_dialog_lent = nullptr;
  }
  if (width <= 0) {
    x = y = 0;
    ContentSize(root, &width, &height);
  }
  Show(g_dialog, ui_view, x, y, width, height, keyboard);
  if (!keyboard) {
    if (g_dialog.hwnd && GetForegroundWindow() == g_dialog.hwnd) {
      GiveKeyboard(root);
    }
    return;
  }
  if (back && root && GetForegroundWindow() == root) {
    SetForegroundWindow(g_dialog.hwnd);
  }
  if (g_dialog.hwnd && IsWindowVisible(g_dialog.hwnd) && !AppInFront()) {
    SetActiveWindow(g_dialog.hwnd);
  }
  if (root && root != g_dialog_asking && g_dialog.hwnd && IsWindowVisible(g_dialog.hwnd) &&
      !AppInFront()) {
    FLASHWINFO flash{sizeof flash, root, FLASHW_TRAY | FLASHW_TIMERNOFG, 0, 0};
    FlashWindowEx(&flash);
    g_dialog_asking = root;
    fprintf(stderr, "browser: dialog shown in the background, its window asking for attention\n");
  }
}

void host_hide_dialog(void) {
  Hide(g_dialog);
  g_dialog_lent = nullptr;
  g_dialog_rests = false;
  if (g_dialog_asking && IsWindow(g_dialog_asking) && GetForegroundWindow() != g_dialog_asking) {
    FLASHWINFO stop{sizeof stop, g_dialog_asking, FLASHW_STOP, 0, 0};
    FlashWindowEx(&stop);
  }
  g_dialog_asking = nullptr;
}

void host_add_site_controls(void* view, void (*dismissed)(void)) {
  Adopt(g_site_controls, view, "site controls", false, dismissed);
}

void host_set_site_controls_shape(const double*, size_t) {}

void host_show_site_controls(void* ui_view, double left, double top, double width, double height) {
  Show(g_site_controls, ui_view, left, top, width, height, true);
  fprintf(stderr, "browser: site controls at %g %g %g %g\n", left, top, width, height);
  fprintf(stderr, "browser: site controls shown\n");
}

void host_set_site_controls_height(double height) {
  if (!g_site_controls.hwnd || !IsWindowVisible(g_site_controls.hwnd)) {
    return;
  }
  RECT rect{};
  GetWindowRect(g_site_controls.hwnd, &rect);
  if (rect.bottom - rect.top ==
      static_cast<int>(std::lround(height * Scale(g_site_controls.hwnd)))) {
    return;
  }
  Resize(g_site_controls, height);
  fprintf(stderr, "browser: site controls height %g\n", height);
}

void host_site_controls_drew(double, double, double, double) {}

void host_release_site_controls(void) {
  if (!g_site_controls.hwnd || !IsWindowVisible(g_site_controls.hwnd) ||
      g_site_controls.mouse_through) {
    return;
  }
  g_site_controls.mouse_through = true;
  g_site_controls.keyboard = false;
  PutAway(g_site_controls.hwnd, GetWindow(g_site_controls.hwnd, GW_OWNER),
          Step(g_site_controls.life, OverlayEvent::kHide, kLater));
  fprintf(stderr, "browser: site controls released\n");
}

void host_hide_site_controls(void) {
  const bool shown = g_site_controls.hwnd && IsWindowVisible(g_site_controls.hwnd);
  Hide(g_site_controls);
  g_site_controls.mouse_through = false;
  if (shown) {
    fprintf(stderr, "browser: site controls hidden\n");
  }
}

void* host_add_link_preview(void* view, void (*dismissed)(void)) {
  Adopt(g_link_preview.floating, view, "link preview", false, nullptr);
  g_link_preview.dismissed = dismissed;
  SetWindowLongPtrW(g_link_preview.floating.hwnd, GWL_EXSTYLE,
                    GetWindowLongPtrW(g_link_preview.floating.hwnd, GWL_EXSTYLE) |
                        WS_EX_NOACTIVATE);
  return view;
}

void host_show_link_preview(void* ui_view) {
  HWND root = Root(ui_view);
  if (!g_link_preview.floating.hwnd || !root) {
    return;
  }
  if (g_link_preview.root && g_link_preview.root != root) {
    host_hide_link_preview();
  }
  if (g_link_preview.root != root) {
    SetWindowSubclass(root, LinkPreviewOwnerProc, kLinkPreviewOwner, 0);
  }
  g_link_preview.root = root;
  Step(g_link_preview.floating.life, OverlayEvent::kShow, kLater);
  g_link_preview.hole.reset();
  g_link_preview.floating.mouse_through = false;
  Later([root] {
    if (g_link_preview.root == root) {
      PlaceLinkPreview();
      fprintf(stderr, "browser: link preview shown\n");
    }
  });
}

void host_link_preview_drew(double left,
                            double top,
                            double width,
                            double height,
                            double radius,
                            double) {
  if (!g_link_preview.root) {
    return;
  }
  std::optional<LinkPreview::Hole> hole;
  if (width >= 1 && height >= 1) {
    const double scale = Scale(g_link_preview.root);
    radius = (std::min)({radius, width / 2, height / 2});
    hole = LinkPreview::Hole{
        RECT{static_cast<LONG>(std::lround(left * scale)),
             static_cast<LONG>(std::lround(top * scale)),
             static_cast<LONG>(std::lround((left + width) * scale)),
             static_cast<LONG>(std::lround((top + height) * scale))},
        static_cast<int>(std::lround(2 * radius * scale))};
  }
  if (!(hole == g_link_preview.hole)) {
    g_link_preview.hole = hole;
    ShapeLinkPreview();
  }
}

void host_release_link_preview(void) {
  if (!g_link_preview.root || g_link_preview.floating.mouse_through) {
    return;
  }
  g_link_preview.floating.mouse_through = true;
  fprintf(stderr, "browser: link preview released\n");
}

void host_hide_link_preview(void) {
  host_release_link_preview();
  if (!g_link_preview.root) {
    return;
  }
  RemoveWindowSubclass(g_link_preview.root, LinkPreviewOwnerProc, kLinkPreviewOwner);
  g_link_preview.root = nullptr;
  g_link_preview.hole.reset();
  Hide(g_link_preview.floating);
  g_link_preview.floating.mouse_through = false;
  fprintf(stderr, "browser: link preview hidden\n");
}

void host_add_capture(void* view, void (*dismissed)(void)) {
  Adopt(g_capture, view, "capture", false, dismissed);
}

void host_show_capture(void* ui_view, double left, double top, double width, double height) {
  Show(g_capture, ui_view, left, top, width, height, true);
  g_capture_over = Root(ui_view);
  RECT client = {};
  GetClientRect(g_capture_over, &client);
  g_capture_size = {client.right - client.left, client.bottom - client.top};
  if (g_capture.hwnd && IsWindowVisible(g_capture.hwnd)) {
    fprintf(stderr, "browser: capture shown at %g %g %g %g\n", left, top, width, height);
  }
}

void host_capture_camera(bool camera) {
  SetCursor(LoadCursorW(nullptr, camera ? IDC_CROSS : IDC_ARROW));
}

void host_hide_capture(void) {
  if (!g_capture.hwnd || !IsWindowVisible(g_capture.hwnd)) {
    return;
  }
  Hide(g_capture);
  fprintf(stderr, "browser: capture hidden\n");
}

namespace {

bool DesktopShown(std::wstring* file, COLORREF* colour, RECT* screen) {
  HMONITOR monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
  MONITORINFO info{sizeof info};
  if (!GetMonitorInfoW(monitor, &info)) {
    return false;
  }
  *screen = info.rcMonitor;
  DWORD type = 0, size = sizeof type;
  RegGetValueW(HKEY_CURRENT_USER,
               L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Wallpapers",
               L"BackgroundType", RRF_RT_REG_DWORD, nullptr, &type, &size);
  if (type == 3) {
    fprintf(stderr, "browser: desktop picture none, Spotlight\n");
    return false;
  }
  *colour = GetSysColor(COLOR_DESKTOP);
  ComPtr<IDesktopWallpaper> wallpaper;
  if (SUCCEEDED(CoCreateInstance(CLSID_DesktopWallpaper, nullptr, CLSCTX_ALL,
                                 IID_PPV_ARGS(&wallpaper)))) {
    COLORREF background = 0;
    if (SUCCEEDED(wallpaper->GetBackgroundColor(&background))) {
      *colour = background;
    }
    UINT count = 0;
    wallpaper->GetMonitorDevicePathCount(&count);
    for (UINT index = 0; index < count; ++index) {
      LPWSTR id = nullptr;
      RECT rect{};
      LPWSTR path = nullptr;
      if (SUCCEEDED(wallpaper->GetMonitorDevicePathAt(index, &id)) &&
          SUCCEEDED(wallpaper->GetMonitorRECT(id, &rect)) && EqualRect(&rect, screen) &&
          SUCCEEDED(wallpaper->GetWallpaper(id, &path)) && path) {
        *file = path;
      }
      CoTaskMemFree(path);
      CoTaskMemFree(id);
      if (!file->empty()) {
        return true;
      }
    }
  }
  wchar_t path[MAX_PATH] = {};
  if (SystemParametersInfoW(SPI_GETDESKWALLPAPER, MAX_PATH, path, 0)) {
    *file = path;
  }
  return true;
}

bool DesktopPixels(const std::wstring& file, COLORREF colour, UINT width, UINT height,
                   std::vector<uint8_t>* pixels) {
  pixels->assign(static_cast<size_t>(width) * height * 4, 0xff);
  if (file.empty()) {
    for (size_t at = 0; at < pixels->size(); at += 4) {
      (*pixels)[at] = GetBValue(colour);
      (*pixels)[at + 1] = GetGValue(colour);
      (*pixels)[at + 2] = GetRValue(colour);
    }
    return true;
  }
  ComPtr<IWICImagingFactory> wic;
  ComPtr<IWICBitmapDecoder> decoder;
  ComPtr<IWICBitmapFrameDecode> frame;
  ComPtr<IWICFormatConverter> converter;
  ComPtr<IWICBitmapScaler> scaler;
  UINT pictured_width = 0, pictured_height = 0;
  if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                              IID_PPV_ARGS(&wic))) ||
      FAILED(wic->CreateDecoderFromFilename(file.c_str(), nullptr, GENERIC_READ,
                                            WICDecodeMetadataCacheOnDemand, &decoder)) ||
      FAILED(decoder->GetFrame(0, &frame)) ||
      FAILED(frame->GetSize(&pictured_width, &pictured_height)) || !pictured_width ||
      !pictured_height || FAILED(wic->CreateFormatConverter(&converter)) ||
      FAILED(converter->Initialize(frame.Get(), GUID_WICPixelFormat32bppBGRA,
                                   WICBitmapDitherTypeNone, nullptr, 0,
                                   WICBitmapPaletteTypeCustom))) {
    return false;
  }
  const double fill = (std::max)(static_cast<double>(width) / pictured_width,
                                 static_cast<double>(height) / pictured_height);
  const UINT drawn_width = (std::max)(width, static_cast<UINT>(std::ceil(pictured_width * fill)));
  const UINT drawn_height =
      (std::max)(height, static_cast<UINT>(std::ceil(pictured_height * fill)));
  const WICRect middle{static_cast<INT>((drawn_width - width) / 2),
                       static_cast<INT>((drawn_height - height) / 2), static_cast<INT>(width),
                       static_cast<INT>(height)};
  return SUCCEEDED(wic->CreateBitmapScaler(&scaler)) &&
         SUCCEEDED(scaler->Initialize(converter.Get(), drawn_width, drawn_height,
                                      WICBitmapInterpolationModeHighQualityCubic)) &&
         SUCCEEDED(scaler->CopyPixels(&middle, width * 4, static_cast<UINT>(pixels->size()),
                                      pixels->data()));
}

bool EncodePng(const std::vector<uint8_t>& pixels, UINT width, UINT height,
               std::vector<uint8_t>* png) {
  ComPtr<IWICImagingFactory> wic;
  ComPtr<IWICBitmap> source;
  ComPtr<IStream> stream;
  ComPtr<IWICBitmapEncoder> encoder;
  ComPtr<IWICBitmapFrameEncode> frame;
  ComPtr<IPropertyBag2> options;
  WICPixelFormatGUID format = GUID_WICPixelFormat32bppBGRA;
  STATSTG stat{};
  HGLOBAL global = nullptr;
  if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                              IID_PPV_ARGS(&wic))) ||
      FAILED(wic->CreateBitmapFromMemory(width, height, GUID_WICPixelFormat32bppBGRA, width * 4,
                                         static_cast<UINT>(pixels.size()),
                                         const_cast<BYTE*>(pixels.data()), &source)) ||
      FAILED(CreateStreamOnHGlobal(nullptr, TRUE, &stream)) ||
      FAILED(wic->CreateEncoder(GUID_ContainerFormatPng, nullptr, &encoder)) ||
      FAILED(encoder->Initialize(stream.Get(), WICBitmapEncoderNoCache)) ||
      FAILED(encoder->CreateNewFrame(&frame, &options)) ||
      FAILED(frame->Initialize(options.Get())) || FAILED(frame->SetSize(width, height)) ||
      FAILED(frame->SetPixelFormat(&format)) ||
      FAILED(frame->WriteSource(source.Get(), nullptr)) || FAILED(frame->Commit()) ||
      FAILED(encoder->Commit()) || FAILED(stream->Stat(&stat, STATFLAG_NONAME)) ||
      FAILED(GetHGlobalFromStream(stream.Get(), &global)) || !global) {
    return false;
  }
  void* data = GlobalLock(global);
  if (!data) {
    return false;
  }
  const auto* bytes = static_cast<const uint8_t*>(data);
  png->assign(bytes, bytes + static_cast<size_t>(stat.cbSize.QuadPart));
  GlobalUnlock(global);
  return !png->empty();
}

}

bool host_desktop_picture(void* context,
                          void (*png)(void* context, const uint8_t* data, size_t size)) {
  const HRESULT com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  std::wstring file;
  COLORREF colour = RGB(0, 0, 0);
  RECT screen{};
  std::vector<uint8_t> pixels, encoded;
  const bool shown = DesktopShown(&file, &colour, &screen);
  const UINT width = static_cast<UINT>(screen.right - screen.left);
  const UINT height = static_cast<UINT>(screen.bottom - screen.top);
  const bool found = shown && width && height &&
                     DesktopPixels(file, colour, width, height, &pixels) &&
                     EncodePng(pixels, width, height, &encoded);
  if (SUCCEEDED(com)) {
    CoUninitialize();
  }
  if (!found) {
    if (shown) {
      fprintf(stderr, "browser: desktop picture none, unread\n");
    }
    return false;
  }
  if (file.empty()) {
    fprintf(stderr, "browser: desktop picture %ux%u, colour %02x%02x%02x\n", width, height,
            GetRValue(colour), GetGValue(colour), GetBValue(colour));
  } else {
    fprintf(stderr, "browser: desktop picture %ux%u, a picture\n", width, height);
  }
  png(context, encoded.data(), encoded.size());
  return true;
}

void host_copy_png(const uint8_t* png, size_t size) {
  static const UINT png_format = RegisterClipboardFormatW(L"PNG");
  if (!OpenClipboard(nullptr)) {
    return;
  }
  EmptyClipboard();
  if (HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, size)) {
    memcpy(GlobalLock(memory), png, size);
    GlobalUnlock(memory);
    if (SetClipboardData(png_format, memory)) {
      fprintf(stderr, "browser: clipboard png %zu bytes\n", size);
    } else {
      GlobalFree(memory);
    }
  }
  CloseClipboard();
}

void host_capture_name(char* name, size_t capacity) {
  SYSTEMTIME now;
  GetLocalTime(&now);
  if (capacity && snprintf(name, capacity, "Capture %04d-%02d-%02d at %02d.%02d.%02d.png",
                           now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute,
                           now.wSecond) < 0) {
    name[0] = 0;
  }
}

}

namespace {

HWND g_save_dialog = nullptr;
std::wstring g_save_answer;

LRESULT CALLBACK SaveDialogEvent(int code, WPARAM wparam, LPARAM lparam) {
  wchar_t name[8] = L"";
  HWND hwnd = reinterpret_cast<HWND>(wparam);
  if (code == HCBT_ACTIVATE && !g_save_dialog && GetClassNameW(hwnd, name, 8) &&
      wcscmp(name, L"#32770") == 0) {
    g_save_dialog = hwnd;
    fprintf(stderr, "browser: capture save panel shown\n");
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

void TooltipOverlayHiding(int index) {
  if (g_tooltip_overlay == index) {
    g_tooltip_overlay = -1;
    const bool shown = g_tooltip.hwnd && IsWindowVisible(g_tooltip.hwnd);
    FadeOut(g_tooltip, 0, [] {});
    if (shown && g_tooltip_away) {
      g_tooltip_away();
    }
  }
}

}

extern "C" {

bool host_save_dialog_answer(const char* path) {
  if (!g_save_dialog) {
    return false;
  }
  g_save_answer = Wide(path);
  PostMessageW(g_save_dialog, WM_CLOSE, 0, 0);
  return true;
}

void host_save_png(void* ui_view, const uint8_t* png, size_t size) {
  HWND root = Root(ui_view);
  Later([root, png = std::vector<uint8_t>(png, png + size)] {
    wchar_t path[MAX_PATH];
    SYSTEMTIME now;
    GetLocalTime(&now);
    swprintf_s(path, L"Capture %04d-%02d-%02d at %02d.%02d.%02d.png", now.wYear, now.wMonth,
               now.wDay, now.wHour, now.wMinute, now.wSecond);
    OPENFILENAMEW save{};
    save.lStructSize = sizeof save;
    save.hwndOwner = IsWindow(root) ? root : nullptr;
    save.lpstrFilter = L"PNG image\0*.png\0";
    save.lpstrFile = path;
    save.nMaxFile = MAX_PATH;
    save.lpstrDefExt = L"png";
    save.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST;
    HHOOK hook = SetWindowsHookExW(WH_CBT, SaveDialogEvent, nullptr, GetCurrentThreadId());
    bool chosen = GetSaveFileNameW(&save);
    if (hook) {
      UnhookWindowsHookEx(hook);
    }
    g_save_dialog = nullptr;
    if (!g_save_answer.empty()) {
      chosen = wcscpy_s(path, g_save_answer.c_str()) == 0;
      g_save_answer.clear();
    }
    if (!chosen) {
      return;
    }
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE) {
      return;
    }
    DWORD written = 0;
    WriteFile(file, png.data(), static_cast<DWORD>(png.size()), &written, nullptr);
    CloseHandle(file);
    if (Checked()) {
      fprintf(stderr, "browser: capture saved %s\n", Utf8(path).c_str());
    }
  });
}

void host_share_png(const uint8_t* png,
                    size_t size,
                    void* view,
                    double,
                    double,
                    double,
                    double,
                    bool) {
  HWND root = Root(view);
  if (!root || !png || size == 0) {
    return;
  }
  wss::InMemoryRandomAccessStream stream;
  wss::DataWriter writer(stream);
  writer.WriteBytes(winrt::array_view<const uint8_t>(png, png + size));
  try {
    writer.StoreAsync().get();
    writer.DetachStream();
  } catch (const winrt::hresult_error& error) {
    fwprintf(stderr, L"browser: couldn't hold the shared image: %ls\n", error.message().c_str());
    return;
  }
  stream.Seek(0);
  auto reference = wss::RandomAccessStreamReference::CreateFromStream(stream);
  wchar_t name[64];
  SYSTEMTIME now;
  GetLocalTime(&now);
  wsprintfW(name, L"Screenshot %04u-%02u-%02u %02u.%02u.%02u.png", now.wYear, now.wMonth, now.wDay,
            now.wHour, now.wMinute, now.wSecond);
  winrt::hstring title{name};
  ShowShareSheet(root, [reference, title](const wdt::DataPackage& data) {
    data.Properties().Title(title);
    data.SetBitmap(reference);
  });
}

void host_add_toast(void* toast_view) {
  Adopt(g_toast, toast_view, "toast", true, nullptr);
  g_toast.plate = RECT{};
}

void host_toast_takes_clicks(bool takes) {
  g_toast.mouse_through = !takes;
}

void host_set_toast_plate(double x, double y, double width, double height) {
  const double scale = Scale(g_toast.hwnd);
  g_toast.plate = RECT{std::lround(x * scale), std::lround(y * scale),
                       std::lround((x + width) * scale), std::lround((y + height) * scale)};
}

void host_show_toast(void* ui_view) {
  g_toast_over = ui_view;
  auto [left, top, width, height] = ToastPlace(ui_view);
  Show(g_toast, ui_view, left, top, width, height, false);
  LogShown(g_toast, "toast");
}

void host_hide_toast(void) {
  g_toast_over = nullptr;
  g_toast.plate = RECT{};
  const bool shown = g_toast.hwnd && IsWindowVisible(g_toast.hwnd);
  Hide(g_toast);
  if (shown) {
    PostMessageW(g_toast.hwnd, WM_MOUSELEAVE, 0, 0);
  }
}

void host_add_foot_bar(void* foot_bar_view) {
  Adopt(g_foot_bar, foot_bar_view, "foot bar", false, nullptr);
  SetWindowLongPtrW(g_foot_bar.hwnd, GWL_EXSTYLE,
                    GetWindowLongPtrW(g_foot_bar.hwnd, GWL_EXSTYLE) | WS_EX_NOACTIVATE);
}

void host_show_foot_bar(void* ui_view,
                        double left,
                        double right,
                        double bottom,
                        double width,
                        double height) {
  g_foot_bar_over = ui_view;
  g_foot_bar_left = left;
  g_foot_bar_right = right;
  g_foot_bar_bottom = bottom;
  g_foot_bar_width = width;
  g_foot_bar_height = height;
  const bool shown = IsWindowVisible(g_foot_bar.hwnd);
  auto [x, y] = FootBarOrigin();
  Show(g_foot_bar, ui_view, x, y, width, height, false);
  if (!shown) {
    LogShown(g_foot_bar, "foot bar");
  }
}

void host_hide_foot_bar(void) {
  g_foot_bar_over = nullptr;
  Hide(g_foot_bar);
}

void host_add_mini_bar(void* mini_bar_view, double margin) {
  Adopt(g_mini_bar, mini_bar_view, "mini bar", false, nullptr);
  g_mini_bar_margin = margin;
  SetWindowLongPtrW(g_mini_bar.hwnd, GWL_EXSTYLE,
                    GetWindowLongPtrW(g_mini_bar.hwnd, GWL_EXSTYLE) | WS_EX_NOACTIVATE);
}

void host_show_mini_bar(void* ui_view, double x, double y, double width, double height) {
  g_mini_bar_over = ui_view;
  const bool shown = IsWindowVisible(g_mini_bar.hwnd);
  const double margin = g_mini_bar_margin;
  if (HWND root = Root(ui_view)) {
    const double scale = Scale(root);
    g_mini_bar.plate = RECT{std::lround(margin * scale), std::lround(margin * scale),
                            std::lround((margin + width) * scale),
                            std::lround((margin + height) * scale)};
  }
  Show(g_mini_bar, ui_view, x - margin, y - margin, width + 2 * margin, height + 2 * margin,
       false);
  if (!shown) {
    LogShown(g_mini_bar, "mini bar");
  }
}

void host_hide_mini_bar(void) {
  g_mini_bar_over = nullptr;
  Hide(g_mini_bar);
}

void host_add_tooltip(void* tooltip_view, double margin, void (*away)(void)) {
  Adopt(g_tooltip, tooltip_view, "tooltip", true, nullptr);
  g_tooltip_away = away;
  g_tooltip_margin = margin;
}

void host_show_tooltip(void* ui_view, int overlay, double left, double top, double fade) {
  if (overlay >= 0) {
    if (overlay >= int(std::size(g_overlays))) {
      return;
    }
    const Floating& owner = g_overlays[overlay];
    if (!Shows(owner.life) || !owner.place || GetWindow(owner.hwnd, GW_OWNER) != Root(ui_view)) {
      return;
    }
    left += owner.place->first;
    top += owner.place->second;
  }
  g_tooltip_overlay = overlay;
  FadeIn(g_tooltip, ui_view, left - g_tooltip_margin, top - g_tooltip_margin, fade, "tooltip");
}

void host_hide_tooltip(double fade) {
  FadeOut(g_tooltip, fade, [] {});
}

void host_add_hover_card(void* card_view, double margin, void (*)(void)) {
  Adopt(g_card, card_view, "hover card", false, nullptr);
  SetWindowLongPtrW(g_card.hwnd, GWL_EXSTYLE,
                    GetWindowLongPtrW(g_card.hwnd, GWL_EXSTYLE) | WS_EX_NOACTIVATE);
  g_card_margin = margin;
}

void host_show_hover_card(void* ui_view, double left, double top, double width, double height) {
  if (HWND root = Root(ui_view)) {
    const double scale = Scale(root);
    g_card.plate = RECT{std::lround(g_card_margin * scale), std::lround(g_card_margin * scale),
                        std::lround((g_card_margin + width) * scale),
                        std::lround((g_card_margin + height) * scale)};
  }
  Show(g_card, ui_view, left - g_card_margin, top - g_card_margin, -1, -1, false);
  HWND root = Root(ui_view);
  RECT frame;
  if (root && g_card.hwnd && IsWindowVisible(g_card.hwnd) && GetWindowRect(g_card.hwnd, &frame)) {
    POINT at{frame.left, frame.top};
    ScreenToClient(root, &at);
    const double scale = Scale(root);
    fprintf(stderr, "browser: hover card window at %g %g\n", at.x / scale + g_card_margin,
            at.y / scale + g_card_margin);
  }
  LogShown(g_card, "hover card");
}

void host_hide_hover_card(void) {
  Hide(g_card);
}

void host_watch_memory_pressure(void (*pressed)(void)) {
  if (g_memory.pressed) {
    return;
  }
  g_memory.low = CreateMemoryResourceNotification(LowMemoryResourceNotification);
  g_memory.high = CreateMemoryResourceNotification(HighMemoryResourceNotification);
  if (!g_memory.low || !g_memory.high) {
    return;
  }
  g_memory.pressed = pressed;
  Later([] {});
  WaitForMemory(true);
}

void host_add_link_target(void* link_view, double margin, void (*pointer)(double x, double y)) {
  Adopt(g_link_target, link_view, "link target", true, nullptr);
  g_link_margin = margin;
  g_link_pointer = pointer;
}

void host_show_link_target(void* ui_view, double left, double top, double fade) {
  g_link_shown_over = ui_view;
  FadeIn(g_link_target, ui_view, left - g_link_margin, top - g_link_margin, fade, "link target");
  WatchPointer();
}

void host_hide_link_target(double fade) {
  FadeOut(g_link_target, fade, MaybeStopWatchingPointer);
}

void host_outline_overlay(void*, double, double, double, double, double) {}

bool host_mouse_down(void) {
  return Pressed();
}

void host_focus(void* view) {
  HWND hwnd = Hwnd(view);
  HWND root = GetAncestor(hwnd, GA_ROOT);
  HWND front = GetForegroundWindow();
  if (front != root && FloatingByHwnd().contains(front) && GetWindow(front, GW_OWNER) == root) {
    FocusAfterOverlay()[root] = hwnd;
    return;
  }
  FocusAfterOverlay().erase(root);
  if (front != root) {
    SetForegroundWindow(root);
  }
  SetFocus(hwnd);
}

void host_add_menu_window(void* view,
                          bool (*pointer)(int kind, double x, double y),
                          void (*dismissed)(void),
                          bool (*choose)(const char* title)) {
  g_menu.hwnd = Hwnd(view);
  g_menu.pointer = pointer;
  g_menu.dismissed = dismissed;
  g_menu.choose = choose;
  ShowWindow(g_menu.hwnd, SW_HIDE);
  OffTaskbar(g_menu.hwnd);
  SetWindowSubclass(
      g_menu.hwnd,
      [](HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam, UINT_PTR, DWORD_PTR) -> LRESULT {
        if (message == WM_NCCALCSIZE && wparam) {
          return 0;
        }
        if (message == WM_WINDOWPOSCHANGING && !OnScreen(g_menu.life)) {
          reinterpret_cast<WINDOWPOS*>(lparam)->flags &= ~SWP_SHOWWINDOW;
        }
        if (message == WM_ACTIVATE) {
          const uint16_t actions =
              Step(g_menu.life, LOWORD(wparam) != WA_INACTIVE ? OverlayEvent::kActivated
                                                              : OverlayEvent::kDeactivated);
          TakePointer(hwnd, actions);
          if (actions & kGiveBack) {
            KeyboardFromHidden(hwnd);
          }
        }
        if (message == WM_SHOWWINDOW && lparam == SW_PARENTCLOSING) {
          PutAway(hwnd, nullptr, Step(g_menu.life, OverlayEvent::kMinimized));
        } else if (message == WM_SHOWWINDOW && lparam == SW_PARENTOPENING &&
                   (Step(g_menu.life, OverlayEvent::kRestored) & kTellScale)) {
          TellScale(hwnd);
        }
        if (message == WM_CLOSE) {
          PostMenuDismiss(true);
          return 0;
        }
        return DefSubclassProc(hwnd, message, wparam, lparam);
      },
      1, 0);
  SetWindowPos(g_menu.hwnd, nullptr, 0, 0, 0, 0,
               SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
  OwnShadow(g_menu.hwnd);
  WatchForeground();
}

void host_show_menu_window(void* ui_view,
                           bool in_reveal,
                           double left,
                           double top,
                           double width,
                           double height) {
  HWND base = MenuBase(ui_view, in_reveal);
  HWND root = Root(ui_view);
  if (!g_menu.hwnd || !base || !root) {
    return;
  }
  if (!Shows(g_menu.life)) {
    HWND key = GetForegroundWindow();
    g_menu.had_keyboard = key == g_menu.hwnd ? nullptr : key;
  }
  Step(g_menu.life, OverlayEvent::kShow, kLater);
  g_menu.give_back = true;
  g_menu.parent = base;
  g_menu.browser = root;
  const double scale = Scale(base);
  POINT origin{static_cast<LONG>(left * scale), static_cast<LONG>(top * scale)};
  ClientToScreen(base, &origin);
  const RECT frame{origin.x, origin.y, origin.x + static_cast<LONG>(width * scale),
                   origin.y + static_cast<LONG>(height * scale)};
  g_menu.frame = frame;
  const unsigned showing = ++g_menu.showing;
  Later([=] {
    if (showing != g_menu.showing) {
      return;
    }
    if (!IsWindowVisible(base) || IsIconic(root)) {
      PostMenuDismiss(false);
      return;
    }
    SetWindowLongPtrW(g_menu.hwnd, GWLP_HWNDPARENT, reinterpret_cast<LONG_PTR>(base));
    WatchOwner(root);
    const int wide = frame.right - frame.left, high = frame.bottom - frame.top;
    SetWindowPos(g_menu.hwnd, nullptr, frame.left, frame.top, wide, high,
                 SWP_NOACTIVATE | SWP_NOZORDER);
    SendMessageW(g_menu.hwnd, WM_PAINT, 0, 0);
    PlaceAndShow(g_menu.hwnd, frame.left, frame.top, wide, high,
                 Step(g_menu.life, OverlayEvent::kShow, kKeyboard));
    g_menu.resting = GetCursorPos(&g_menu.rest);
    InstallMenuHooks();
    fprintf(stderr, "browser: menu window at %.0f,%.0f %.0fx%.0f\n", left, top, width, height);
    if (GetForegroundWindow() != g_menu.hwnd) {
      PostMenuDismiss(false);
    }
  });
}

void host_hide_menu_window(void) {
  if (g_menu.life == Life::kHidden) {
    return;
  }
  const uint16_t actions = Step(g_menu.life, OverlayEvent::kHide);
  ++g_menu.showing;
  RemoveMenuHooks();
  HWND back = g_menu.had_keyboard && IsWindowVisible(g_menu.had_keyboard) ? g_menu.had_keyboard
                                                                         : g_menu.browser;
  g_menu.had_keyboard = nullptr;
  PutAway(g_menu.hwnd, g_menu.give_back ? back : nullptr, actions);
  fprintf(stderr, "browser: menu window hidden\n");
}

void host_menu_area(void* ui_view, bool in_reveal, double* area) {
  HWND base = MenuBase(ui_view, in_reveal);
  if (!base) {
    area[0] = area[1] = area[2] = area[3] = 0;
    return;
  }
  MONITORINFO info{sizeof info};
  GetMonitorInfoW(MonitorFromWindow(base, MONITOR_DEFAULTTONEAREST), &info);
  const double scale = Scale(base);
  POINT top_left{info.rcWork.left, info.rcWork.top};
  POINT bottom_right{info.rcWork.right, info.rcWork.bottom};
  ScreenToClient(base, &top_left);
  ScreenToClient(base, &bottom_right);
  area[0] = top_left.x / scale;
  area[1] = top_left.y / scale;
  area[2] = bottom_right.x / scale;
  area[3] = bottom_right.y / scale;
}

bool host_menu_window_choose(const char* title) {
  return Shows(g_menu.life) && g_menu.choose && g_menu.choose(title);
}

bool host_menu_window_dismiss(void) {
  if (!Shows(g_menu.life) || !g_menu.dismissed) {
    return false;
  }
  g_menu.dismissed();
  return true;
}

}

namespace {

void LinkPreviewForegroundChanged(HWND front) {
  HWND root = g_link_preview.root;
  if (!root || g_link_preview.floating.mouse_through || GetAncestor(front, GA_ROOTOWNER) == root) {
    return;
  }
  host_release_link_preview();
  if (void (*dismissed)(void) = g_link_preview.dismissed) {
    Later([dismissed] { dismissed(); });
  }
}

HWND g_alert = nullptr;
std::string g_alert_message;
std::vector<std::pair<std::wstring, int>> g_alert_buttons;

HRESULT CALLBACK AlertEvent(HWND hwnd, UINT event, WPARAM, LPARAM, LONG_PTR texts) {
  if (event == TDN_CREATED) {
    g_alert = hwnd;
    if (Checked()) {
      fprintf(stderr, "browser: alert shown %s\n", g_alert_message.c_str());
    }
    if (GetEnvironmentVariableW(L"BROWSER_DRIVE", nullptr, 0) > 0) {
      fprintf(stderr, "browser: modal shown %s\n", reinterpret_cast<const char*>(texts));
    }
  } else if (event == TDN_DESTROYED) {
    g_alert = nullptr;
  }
  return S_OK;
}

}

extern "C" {

int host_ask(const char* message, const char* detail, const char* const* buttons, size_t count,
             bool returns) {
  std::wstring title = Wide(message), text = Wide(detail);
  std::vector<std::wstring> labels;
  std::vector<TASKDIALOG_BUTTON> task_buttons;
  for (size_t i = 0; i < count; ++i) {
    labels.push_back(Wide(buttons[i]));
  }
  int cancel = -1;
  for (size_t i = 0; i < count; ++i) {
    if (labels[i] == L"Cancel") {
      cancel = static_cast<int>(i);
      task_buttons.push_back({IDCANCEL, labels[i].c_str()});
    } else {
      task_buttons.push_back({static_cast<int>(100 + i), labels[i].c_str()});
    }
  }
  TASKDIALOGCONFIG config{};
  config.cbSize = sizeof config;
  config.hwndParent = GetForegroundWindow();
  config.dwFlags = cancel >= 0 ? TDF_ALLOW_DIALOG_CANCELLATION : 0;
  config.pszMainInstruction = title.c_str();
  config.pszContent = text.c_str();
  config.cButtons = static_cast<UINT>(task_buttons.size());
  config.pButtons = task_buttons.data();
  config.nDefaultButton = task_buttons.empty() ? 0 : task_buttons[0].nButtonID;
  if (!returns && cancel >= 0) {
    config.nDefaultButton = IDCANCEL;
  }
  g_alert_message = message ? message : "";
  std::string texts = g_alert_message + ", " + (detail ? detail : "");
  g_alert_buttons.clear();
  for (const TASKDIALOG_BUTTON& button : task_buttons) {
    texts += ", " + Utf8(button.pszButtonText);
    g_alert_buttons.emplace_back(button.pszButtonText, button.nButtonID);
  }
  config.pfCallback = AlertEvent;
  config.lpCallbackData = reinterpret_cast<LONG_PTR>(texts.c_str());
  using TaskDialogIndirectFn = HRESULT(WINAPI*)(const TASKDIALOGCONFIG*, int*, int*, BOOL*);
  auto task_dialog = reinterpret_cast<TaskDialogIndirectFn>(
      GetProcAddress(LoadLibraryW(L"comctl32.dll"), "TaskDialogIndirect"));
  int pressed = 0;
  if (task_dialog && SUCCEEDED(task_dialog(&config, &pressed, nullptr, nullptr))) {
    return pressed == IDCANCEL ? cancel : pressed - 100;
  }
  const int answer = MessageBoxW(config.hwndParent, (title + L"\n\n" + text).c_str(), L"",
                                 cancel >= 0 ? MB_OKCANCEL : MB_OK);
  return answer == IDCANCEL ? cancel : 0;
}

void host_show_window_buttons(void* ui_view, bool shown) {
  if (HWND root = Root(ui_view)) {
    WindowButtonsShown()[root] = shown;
  }
}

void host_set_sidebar_right(void* ui_view, bool right) {
  HWND root = Root(ui_view);
  if (!root) {
    return;
  }
  if (right) {
    SidebarRight().insert(root);
  } else {
    SidebarRight().erase(root);
  }
}

void host_set_window_on_top(void* ui_view, bool on) {
  SetWindowPos(Root(ui_view), on ? HWND_TOPMOST : HWND_NOTOPMOST, 0, 0, 0, 0,
               SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

void host_press_window_button(void* ui_view, int button) {
  HWND root = Root(ui_view);
  const WPARAM command = button == 0   ? SC_CLOSE
                         : button == 1 ? SC_MINIMIZE
                         : IsZoomed(root) ? SC_RESTORE
                                          : SC_MAXIMIZE;
  PostMessageW(root, WM_SYSCOMMAND, command, 0);
}

void host_add_reveal(void* ui_view,
                     void* reveal_view,
                     void (*pointer_moved)(void* ui_view, double x)) {
  Reveal& reveal = g_reveals[ui_view];
  Adopt(reveal.floating, reveal_view, "reveal", false, nullptr);
  reveal.pointer_moved = pointer_moved;
}

void host_show_reveal(void* ui_view, double width) {
  auto it = g_reveals.find(ui_view);
  if (it == g_reveals.end()) {
    return;
  }
  double content_width, content_height;
  ContentSize(Root(ui_view), &content_width, &content_height);
  const bool was_shown = it->second.floating.hwnd && IsWindowVisible(it->second.floating.hwnd);
  Show(it->second.floating, ui_view, RevealLeft(ui_view, width), 0, width, content_height, false);
  if (!was_shown) {
    LogShown(it->second.floating, "reveal");
  }
  WatchPointer();
}

void host_hide_reveal(void* ui_view) {
  if (auto it = g_reveals.find(ui_view); it != g_reveals.end()) {
    Hide(it->second.floating);
  }
  MaybeStopWatchingPointer();
}

namespace {
HWND g_first_run = nullptr;
}

namespace {
HWND FirstRunWindow() {
  return g_first_run;
}
}

void* host_first_run_window(void) {
  return g_first_run && IsWindowVisible(g_first_run) ? g_first_run : nullptr;
}

void host_add_first_run(void* first_run_view) {
  g_first_run = Hwnd(first_run_view);
  ShowWindow(g_first_run, SW_HIDE);
  LONG_PTR style = GetWindowLongPtrW(g_first_run, GWL_STYLE);
  SetWindowLongPtrW(g_first_run, GWL_STYLE, style & ~(WS_THICKFRAME | WS_MAXIMIZEBOX));
  SetWindowSubclass(g_first_run, FramelessProc, 1, 0);
  RECT client{};
  GetClientRect(g_first_run, &client);
  SetWindowPos(g_first_run, nullptr, 0, 0, client.right, client.bottom,
               SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
  OwnShadow(g_first_run);
}

void host_show_first_run(void) {
  if (!g_first_run) {
    return;
  }
  MONITORINFO monitor{sizeof(monitor)};
  GetMonitorInfoW(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY), &monitor);
  RECT own{};
  GetWindowRect(g_first_run, &own);
  const RECT work = monitor.rcWork;
  const int width = own.right - own.left, height = own.bottom - own.top;
  SetWindowPos(g_first_run, nullptr, (work.left + work.right - width) / 2,
               (work.top + work.bottom - height) / 2, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
  ShowWindow(g_first_run, SW_SHOW);
  SetForegroundWindow(g_first_run);
  host_close_launch_window();
  fprintf(stderr, "browser: first run shown\n");
}

void host_set_first_run_frame(double width, double height, double radius, uint64_t frame) {}

void host_close_first_run(void) {
  if (g_first_run) {
    ShowWindow(g_first_run, SW_HIDE);
  }
  g_first_run = nullptr;
}

bool host_close_other_window(void) {
  HWND window = GetForegroundWindow();
  if (!window) {
    return false;
  }
  DWORD process = 0;
  GetWindowThreadProcessId(window, &process);
  if (process != GetCurrentProcessId() || UiViewOf(window) || FloatingByHwnd().count(window) ||
      GetWindow(window, GW_OWNER) || !(GetWindowLongPtrW(window, GWL_STYLE) & WS_SYSMENU)) {
    return false;
  }
  PostMessageW(window, WM_CLOSE, 0, 0);
  return true;
}

void host_detent(void) {}

namespace {
int g_waiting = 0;

void ShowOverlay() {
  ITaskbarList3* taskbar = Taskbar();
  if (!taskbar) {
    return;
  }
  const std::wstring count = g_waiting > 9 ? L"9+" : std::to_wstring(g_waiting);
  HICON dot = g_waiting > 0 ? DotIcon(kIloGreen, count.c_str()) : nullptr;
  const std::wstring described =
      g_waiting == 1 ? L"A task needs you" : count + L" tasks need you";
  const wchar_t* says = g_waiting > 0 ? described.c_str() : nullptr;
  for (HWND view : UiViews()) {
    if (IsWindow(view)) {
      taskbar->SetOverlayIcon(GetAncestor(view, GA_ROOT), dot, says);
    }
  }
  if (dot) {
    DestroyIcon(dot);
  }
}
}

void host_needs_you_badge(int count) {
  g_waiting = count;
  ShowOverlay();
  fprintf(stderr, "browser: taskbar badge %s\n",
          count > 9 ? "9+" : count > 0 ? std::to_string(count).c_str() : "none");
}

bool host_app_active(void) {
  return g_active;
}

bool host_window_is_key(void* ui_view) {
  HWND root = Root(ui_view);
  return root && IsWindowVisible(root) && GetForegroundWindow() == root;
}

namespace {
HANDLE g_awake = nullptr;
}

void host_keep_awake(bool on, const char* reason) {
  if (!g_awake) {
    if (!on) {
      return;
    }
    std::wstring said = Wide(reason);
    REASON_CONTEXT context = {POWER_REQUEST_CONTEXT_VERSION, POWER_REQUEST_CONTEXT_SIMPLE_STRING};
    context.Reason.SimpleReasonString = said.data();
    g_awake = PowerCreateRequest(&context);
    if (g_awake == INVALID_HANDLE_VALUE) {
      g_awake = nullptr;
      return;
    }
  }
  if (on) {
    PowerSetRequest(g_awake, PowerRequestSystemRequired);
  } else {
    PowerClearRequest(g_awake, PowerRequestSystemRequired);
  }
}

namespace {

void (*g_needs_you_clicked)(uint64_t) = nullptr;

std::wstring BrowserModelId() {
  constexpr PROPERTYKEY kAppId = {
      {0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 5};
  for (HWND view : UiViews()) {
    ComPtr<IPropertyStore> store;
    if (!IsWindow(view) ||
        FAILED(SHGetPropertyStoreForWindow(GetAncestor(view, GA_ROOT), IID_PPV_ARGS(&store)))) {
      continue;
    }
    PROPVARIANT value;
    PropVariantInit(&value);
    std::wstring id;
    if (SUCCEEDED(store->GetValue(kAppId, &value)) && value.vt == VT_LPWSTR && value.pwszVal) {
      id = value.pwszVal;
    }
    PropVariantClear(&value);
    if (!id.empty()) {
      return id;
    }
  }
  UINT32 length = 0;
  if (GetCurrentApplicationUserModelId(&length, nullptr) == ERROR_INSUFFICIENT_BUFFER) {
    std::wstring id(length, L'\0');
    if (GetCurrentApplicationUserModelId(&length, id.data()) == ERROR_SUCCESS) {
      id.resize(length - 1);
      return id;
    }
  }
  return {};
}

std::vector<winrt::Windows::UI::Notifications::ToastNotification>& Toasts() {
  static auto* toasts = new std::vector<winrt::Windows::UI::Notifications::ToastNotification>;
  return *toasts;
}

}

void host_watch_needs_you(void (*clicked)(uint64_t id)) {
  g_needs_you_clicked = clicked;
  Later([] {});
}

void host_needs_you_notify(uint64_t id, const char* title, const char* body, const char* tone) {
  namespace wun = winrt::Windows::UI::Notifications;
  namespace wdx = winrt::Windows::Data::Xml::Dom;
  try {
    wdx::XmlDocument xml;
    xml.LoadXml(*tone
        ? L"<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual></toast>"
        : L"<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual>"
          L"<audio silent='true'/></toast>");
    auto texts = xml.GetElementsByTagName(L"text");
    texts.Item(0).AppendChild(xml.CreateTextNode(Wide(title)));
    texts.Item(1).AppendChild(xml.CreateTextNode(Wide(body)));
    wun::ToastNotification toast(xml);
    toast.Activated([id](const wun::ToastNotification&, const wf::IInspectable&) {
      Later([id] {
        if (g_needs_you_clicked) {
          g_needs_you_clicked(id);
        }
      });
    });
    const std::wstring model = BrowserModelId();
    if (model.empty()) {
      fprintf(stderr, "browser: needs you posted %llu: no AppUserModelID\n",
              static_cast<unsigned long long>(id));
      return;
    }
    wun::ToastNotificationManager::CreateToastNotifier(model).Show(toast);
    Toasts().push_back(toast);
    if (Toasts().size() > 8) {
      Toasts().erase(Toasts().begin());
    }
    fprintf(stderr, "browser: needs you posted %llu\n", static_cast<unsigned long long>(id));
  } catch (const winrt::hresult_error& error) {
    fprintf(stderr, "browser: needs you posted %llu: %ls\n", static_cast<unsigned long long>(id),
            error.message().c_str());
  }
}

void host_watch_control(void (*released)(void)) {
  if ((GetKeyState(VK_CONTROL) & 0x8000) == 0) {
    Later([released] { released(); });
    return;
  }
  g_control_released = released;
  if (!g_key_hook) {
    g_key_hook = SetWindowsHookExW(WH_KEYBOARD, KeyPressed, nullptr, GetCurrentThreadId());
  }
}

void host_take_drops(bool (*dragged)(void* ui_view, int phase, double x, double y,
                                     const host_dragged* items, size_t count)) {
  g_dragged = dragged;
}

void* host_drop_target(void* hwnd) {
  auto found = DropTargets().find(Hwnd(hwnd));
  return found == DropTargets().end() ? nullptr : static_cast<IDropTarget*>(found->second);
}

void host_drive_drags(HRESULT (*drag)(IDataObject*, DWORD, DWORD*, POINT*)) {
  g_drive_drag = drag;
}

void host_drive_real_input(void) {
  g_drive_real = true;
}

bool host_trash(const char* path) {
  std::wstring from = Wide(path) + L'\0';
  SHFILEOPSTRUCTW operation{};
  operation.wFunc = FO_DELETE;
  operation.pFrom = from.c_str();
  operation.fFlags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
  return SHFileOperationW(&operation) == 0 ||
         GetFileAttributesW(Wide(path).c_str()) == INVALID_FILE_ATTRIBUTES;
}

static HBITMAP WindowPart(void* ui_view, double x, double y, double width, double height,
                          SIZE* size) {
  HWND view = Hwnd(ui_view);
  HWND root = Root(ui_view);
  if (!view || !root) {
    return nullptr;
  }
  RECT window{};
  GetWindowRect(root, &window);
  POINT origin{0, 0};
  ClientToScreen(view, &origin);
  const double scale = Scale(view);
  const int part_width = static_cast<int>(std::lround(width * scale));
  const int part_height = static_cast<int>(std::lround(height * scale));
  if (part_width < 1 || part_height < 1) {
    return nullptr;
  }
  HDC screen = GetDC(nullptr);
  HDC whole_dc = CreateCompatibleDC(screen);
  HBITMAP whole =
      CreateCompatibleBitmap(screen, window.right - window.left, window.bottom - window.top);
  HGDIOBJ whole_was = SelectObject(whole_dc, whole);
  const bool printed = PrintWindow(root, whole_dc, PW_RENDERFULLCONTENT);
  BITMAPINFO info{};
  info.bmiHeader = {sizeof(BITMAPINFOHEADER), part_width, -part_height, 1, 32, BI_RGB};
  void* bits = nullptr;
  HBITMAP part = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
  const int from_x = static_cast<int>(std::lround(x * scale));
  const int from_y = static_cast<int>(std::lround(y * scale));
  bool copied = false;
  if (part) {
    HDC part_dc = CreateCompatibleDC(screen);
    HGDIOBJ part_was = SelectObject(part_dc, part);
    copied = printed ? BitBlt(part_dc, 0, 0, part_width, part_height, whole_dc,
                              origin.x - window.left + from_x, origin.y - window.top + from_y,
                              SRCCOPY)
                     : BitBlt(part_dc, 0, 0, part_width, part_height, screen, origin.x + from_x,
                              origin.y + from_y, SRCCOPY);
    GdiFlush();
    for (int i = 0; i < part_width * part_height; i++) {
      static_cast<BYTE*>(bits)[i * 4 + 3] = 255;
    }
    SelectObject(part_dc, part_was);
    DeleteDC(part_dc);
  }
  SelectObject(whole_dc, whole_was);
  DeleteObject(whole);
  DeleteDC(whole_dc);
  ReleaseDC(nullptr, screen);
  if (!copied && part) {
    DeleteObject(part);
    part = nullptr;
  }
  if (part) {
    *size = {part_width, part_height};
  }
  return part;
}

extern "C" bool host_drive_window_part(void* hwnd, double x, double y, double width,
                                       double height, const char* path, long* pixels_wide,
                                       long* pixels_high) {
  SIZE size{};
  HBITMAP part = WindowPart(hwnd, x, y, width, height, &size);
  if (!part) {
    fprintf(stderr, "browser: drive: no picture of that part of the window\n");
    return false;
  }
  const DWORD bytes = static_cast<DWORD>(size.cx * size.cy * 4);
  std::vector<BYTE> pixels(bytes);
  BITMAPINFO info{};
  info.bmiHeader = {sizeof(BITMAPINFOHEADER), size.cx, -size.cy, 1, 32, BI_RGB};
  HDC screen = GetDC(nullptr);
  GetDIBits(screen, part, 0, size.cy, pixels.data(), &info, DIB_RGB_COLORS);
  ReleaseDC(nullptr, screen);
  DeleteObject(part);
  BITMAPFILEHEADER file{};
  file.bfType = 0x4D42;
  file.bfOffBits = sizeof(BITMAPFILEHEADER) + sizeof(BITMAPINFOHEADER);
  file.bfSize = file.bfOffBits + bytes;
  FILE* out = _wfopen(Wide(path).c_str(), L"wb");
  if (!out) {
    fprintf(stderr, "browser: drive: can't write %s\n", path);
    return false;
  }
  fwrite(&file, sizeof file, 1, out);
  fwrite(&info.bmiHeader, sizeof info.bmiHeader, 1, out);
  fwrite(pixels.data(), 1, bytes, out);
  fclose(out);
  *pixels_wide = size.cx;
  *pixels_high = size.cy;
  return true;
}

bool host_drag_tab(void* ui_view, uint64_t tab, double x, double y, double width, double height,
                   double grab_x, double grab_y,
                   void (*ended)(uint64_t, int, bool, double, double)) {
  if (!Root(ui_view)) {
    return false;
  }
  ComPtr<IDataObject> data;
  if (FAILED(SHCreateDataObject(nullptr, 0, nullptr, nullptr, IID_PPV_ARGS(&data)))) {
    return false;
  }
  const std::wstring text =
      std::to_wstring(GetCurrentProcessId()) + L" " + std::to_wstring(tab);
  const size_t size = (text.size() + 1) * sizeof(wchar_t);
  HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, size);
  memcpy(GlobalLock(memory), text.c_str(), size);
  GlobalUnlock(memory);
  FORMATETC format{TabFormat(), nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
  STGMEDIUM medium{};
  medium.tymed = TYMED_HGLOBAL;
  medium.hGlobal = memory;
  if (FAILED(data->SetData(&format, &medium, TRUE))) {
    GlobalFree(memory);
    return false;
  }
  SIZE picture_size{};
  if (HBITMAP picture = WindowPart(ui_view, x, y, width, height, &picture_size)) {
    ComPtr<IDragSourceHelper> helper;
    const double scale = Scale(Hwnd(ui_view));
    SHDRAGIMAGE image{picture_size,
                      {static_cast<LONG>(std::lround(grab_x * scale)),
                       static_cast<LONG>(std::lround(grab_y * scale))},
                      picture, CLR_NONE};
    if (SUCCEEDED(CoCreateInstance(CLSID_DragDropHelper, nullptr, CLSCTX_INPROC_SERVER,
                                   IID_PPV_ARGS(&helper))) &&
        SUCCEEDED(helper->InitializeFromBitmap(&image, data.Get()))) {
      fprintf(stderr, "browser: tab %llu drag picture %ldx%ld\n",
              static_cast<unsigned long long>(tab), picture_size.cx, picture_size.cy);
    } else {
      DeleteObject(picture);
    }
  }
  Later([data, tab, ended] {
    auto* source = new FileDropSource();
    ComPtr<IDropSource> holding;
    holding.Attach(source);
    DWORD effect = DROPEFFECT_NONE;
    POINT at{};
    const HRESULT dropped = Drag(data.Get(), holding.Get(), DROPEFFECT_MOVE, &effect, &at);
    RECT point{at.x, at.y, at.x, at.y};
    double x = 0, y = 0, width = 0, height = 0;
    Logical(point, &x, &y, &width, &height);
    const int how = dropped == DRAGDROP_S_DROP && effect != DROPEFFECT_NONE ? HOST_TAB_TAKEN
                    : source->cancelled()                                   ? HOST_TAB_CANCELLED
                                                                            : HOST_TAB_LET_GO;
    LogIn("drag", "tab %llu ends: %lx, effect %lu", static_cast<unsigned long long>(tab),
          static_cast<unsigned long>(dropped), effect);
    ended(tab, how, true, x, y);
  });
  return true;
}

bool host_drag_file(const char* path, void (*ended)(bool)) {
  std::wstring wide = Wide(path);
  if (GetFileAttributesW(wide.c_str()) == INVALID_FILE_ATTRIBUTES) {
    return false;
  }
  ComPtr<IDataObject> data = FileDataObject(wide);
  if (!data) {
    return false;
  }
  Later([data, ended] {
    ComPtr<IDropSource> source;
    source.Attach(new FileDropSource());
    DWORD effect = DROPEFFECT_NONE;
    POINT at{};
    GetCursorPos(&at);
    const HWND over = WindowFromPoint(at);
    LogIn("drag", "starts at %ld %ld over %p %s", at.x, at.y, static_cast<void*>(over),
          ClassName(over).c_str());
    const HRESULT dropped = Drag(data.Get(), source.Get(), DROPEFFECT_COPY, &effect, &at);
    LogIn("drag", "ends: %lx, effect %lu", static_cast<unsigned long>(dropped), effect);
    if (ended) {
      ended(dropped == DRAGDROP_S_DROP && effect != DROPEFFECT_NONE);
    }
  });
  return true;
}

void host_file_preview(const char* path,
                       uint64_t id,
                       void (*done)(uint64_t, const uint8_t*, size_t, double, double, bool)) {
  std::thread([wide = Wide(path), id, done] {
    const bool com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED));
    std::vector<uint8_t> png;
    double width = 0, height = 0;
    bool image = false;
    const bool ok = PreviewPng(wide, &png, &width, &height, &image);
    if (com) {
      CoUninitialize();
    }
    Later([done, id, png = std::move(png), width, height, image, ok] {
      if (ok) {
        done(id, png.data(), png.size(), width, height, image);
      } else {
        done(id, nullptr, 0, 0, 0, false);
      }
    });
  }).detach();
}

void* host_video_open(const char*, int) {
  return nullptr;
}

bool host_video_frame(void*, uint8_t*) {
  return false;
}

void host_video_close(void*) {}

void host_copy(const char* text) {
  std::wstring wide = Wide(text);
  if (!OpenClipboard(nullptr)) {
    return;
  }
  EmptyClipboard();
  const size_t bytes = (wide.size() + 1) * sizeof(wchar_t);
  if (HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, bytes)) {
    memcpy(GlobalLock(memory), wide.c_str(), bytes);
    GlobalUnlock(memory);
    if (!SetClipboardData(CF_UNICODETEXT, memory)) {
      GlobalFree(memory);
    }
  }
  CloseClipboard();
}

namespace {

DWORD g_secret_sequence = 0;

void CALLBACK ClearSecret(HWND, UINT, UINT_PTR timer, DWORD) {
  KillTimer(nullptr, timer);
  if (GetClipboardSequenceNumber() == g_secret_sequence && OpenClipboard(nullptr)) {
    EmptyClipboard();
    CloseClipboard();
  }
}

void SetClipboardDword(const wchar_t* format, DWORD value) {
  if (HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, sizeof value)) {
    memcpy(GlobalLock(memory), &value, sizeof value);
    GlobalUnlock(memory);
    if (!SetClipboardData(RegisterClipboardFormatW(format), memory)) {
      GlobalFree(memory);
    }
  }
}

}

bool host_copy_secret(const char* text, uint32_t seconds) {
  std::wstring wide = Wide(text);
  if (!OpenClipboard(nullptr)) {
    return false;
  }
  EmptyClipboard();
  const size_t bytes = (wide.size() + 1) * sizeof(wchar_t);
  if (HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, bytes)) {
    memcpy(GlobalLock(memory), wide.c_str(), bytes);
    GlobalUnlock(memory);
    if (!SetClipboardData(CF_UNICODETEXT, memory)) {
      GlobalFree(memory);
    }
  }
  SetClipboardDword(L"ExcludeClipboardContentFromMonitorProcessing", 0);
  SetClipboardDword(L"CanIncludeInClipboardHistory", 0);
  SetClipboardDword(L"CanUploadToCloudClipboard", 0);
  CloseClipboard();
  g_secret_sequence = GetClipboardSequenceNumber();
  SetTimer(nullptr, 0, seconds * 1000, ClearSecret);
  return true;
}

void host_forget_secret(void) {
  if (g_secret_sequence && GetClipboardSequenceNumber() == g_secret_sequence &&
      OpenClipboard(nullptr)) {
    EmptyClipboard();
    CloseClipboard();
  }
  g_secret_sequence = 0;
}

bool host_key_repeated(void) {
  return g_key_repeated;
}

size_t host_paste(char* text, size_t capacity) {
  std::string held;
  if (OpenClipboard(nullptr)) {
    if (HANDLE memory = GetClipboardData(CF_UNICODETEXT)) {
      if (const wchar_t* wide = static_cast<const wchar_t*>(GlobalLock(memory))) {
        held = Utf8(wide);
        GlobalUnlock(memory);
      }
    }
    CloseClipboard();
  }
  if (capacity) {
    snprintf(text, capacity, "%s", held.c_str());
  }
  return held.size();
}

void host_open_full_disk_access(void) {}

void host_open_elsewhere(const char* url) {
  const std::string page = url;
  if (page.rfind("http://", 0) != 0 && page.rfind("https://", 0) != 0) {
    return;
  }
  if (Checked()) {
    fprintf(stderr, "browser: open in default browser %s\n", url);
  }
  if (GetEnvironmentVariableW(L"BROWSER_DRIVE", nullptr, 0) > 0) {
    return;
  }
  Later([page = Wide(url)] {
    ShellExecuteW(nullptr, L"open", page.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
  });
}

void host_share(void* ui_view,
                double,
                double,
                double,
                double,
                const char* url,
                const char* title) {
  if (ui_view && g_toast_over && Hwnd(ui_view) == g_toast.hwnd) {
    ui_view = g_toast_over;
  }
  HWND root = Root(ui_view);
  if (!root || !url) {
    return;
  }
  if (Checked()) {
    fprintf(stderr, "browser: share %s\n", url);
  }
  if (GetEnvironmentVariableW(L"BROWSER_DRIVE", nullptr, 0) > 0) {
    return;
  }
  winrt::hstring link{Wide(url)};
  winrt::hstring name{title ? Wide(title) : std::wstring()};
  ShowShareSheet(root, [link, name](const wdt::DataPackage& data) {
    if (!name.empty()) {
      data.Properties().Title(name);
    }
    try {
      data.SetWebLink(wf::Uri(link));
    } catch (const winrt::hresult_error&) {
    }
    data.SetText(link);
  });
}

void host_share_services(const char*, void (*)(void*, const char*), void*) {}
void host_share_with(const char*, const char*, size_t) {}

void host_day_starts(double starts[4]) {
  const time_t now = time(nullptr);
  tm today{};
  localtime_s(&today, &now);
  today.tm_hour = today.tm_min = today.tm_sec = 0;
  today.tm_isdst = -1;
  tm yesterday = today;
  yesterday.tm_mday -= 1;
  wchar_t first[2] = L"0";
  GetLocaleInfoEx(LOCALE_NAME_USER_DEFAULT, LOCALE_IFIRSTDAYOFWEEK, first, 2);
  const int first_day = ((first[0] - L'0') + 1) % 7;
  tm week = today;
  week.tm_mday -= (today.tm_wday - first_day + 7) % 7;
  tm last_week = week;
  last_week.tm_mday -= 7;
  starts[0] = mktime(&today) * 1000.0;
  starts[1] = mktime(&yesterday) * 1000.0;
  starts[2] = mktime(&week) * 1000.0;
  starts[3] = mktime(&last_week) * 1000.0;
}

bool host_choose(const char* title) {
  if (!g_alert) {
    return false;
  }
  for (const auto& [label, id] : g_alert_buttons) {
    if (label == Wide(title)) {
      PostMessageW(g_alert, TDM_CLICK_BUTTON, id, 0);
      return true;
    }
  }
  return false;
}

void* host_browser_window(size_t index) {
  if (index >= MadeUiViews().size() || !IsWindow(MadeUiViews()[index])) {
    return nullptr;
  }
  HWND root = Root(MadeUiViews()[index]);
  return root != MadeUiViews()[index] && IsWindowVisible(root) ? root : nullptr;
}

uint64_t host_browser_window_id(size_t index) {
  if (index >= MadeUiViews().size()) {
    return 0;
  }
  auto it = WindowIds().find(MadeUiViews()[index]);
  return it == WindowIds().end() ? 0 : it->second;
}

bool host_drive_pointer(unsigned message, long x, long y) {
  const POINT point{x, y};
  if (message == WM_MOUSEMOVE && g_mouse_hook) {
    PointerMoved(point);
  }
  return g_menu_mouse_hook && MenuTakesPointer(message, point);
}

bool host_drive_key(unsigned vk, long lparam) {
  if (g_key_hook) {
    KeyChanged();
  }
  return g_menu_key_hook && MenuTakesKey(vk, lparam);
}

const char* host_floating_name(void* hwnd) {
  if (auto it = FloatingByHwnd().find(static_cast<HWND>(hwnd)); it != FloatingByHwnd().end()) {
    return it->second->name;
  }
  return g_menu.hwnd && g_menu.hwnd == hwnd ? "menu" : nullptr;
}

bool host_floating_panel(void* hwnd, RECT* panel) {
  auto it = FloatingByHwnd().find(static_cast<HWND>(hwnd));
  if (it == FloatingByHwnd().end() || !HasMargin(*it->second)) {
    return false;
  }
  *panel = PanelRect(*it->second);
  MapWindowPoints(it->second->hwnd, HWND_DESKTOP, reinterpret_cast<POINT*>(panel), 2);
  return true;
}

void host_floating_lives(void (*each)(void* context, const char* name, void* hwnd, int life),
                         void* context) {
  for (const auto& [hwnd, floating] : FloatingByHwnd()) {
    each(context, floating->name, hwnd, static_cast<int>(floating->life));
  }
  if (g_menu.hwnd) {
    each(context, "menu", g_menu.hwnd, static_cast<int>(g_menu.life));
  }
}

}

namespace {

constexpr UINT kTrayMessage = WM_APP + 69;
constexpr UINT kTrayId = 1;
HWND g_tray = nullptr;
void (*g_tray_clicked)(void) = nullptr;
void (*g_session_locked)(void) = nullptr;
UINT g_taskbar_created = 0;
std::wstring g_little_title;
std::wstring g_little_arguments;

constexpr PROPERTYKEY kTitle = {
    {0xF29F85E0, 0x4FF9, 0x1068, {0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9}}, 2};

std::wstring ExePath() {
  std::wstring path(MAX_PATH, L'\0');
  const DWORD length = GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
  path.resize(length);
  return path;
}

bool TrayIcon(DWORD message) {
  NOTIFYICONDATAW data = {sizeof(data)};
  data.hWnd = g_tray;
  data.uID = kTrayId;
  if (message != NIM_DELETE) {
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = kTrayMessage;
    ExtractIconExW(ExePath().c_str(), 0, nullptr, &data.hIcon, 1);
    wcsncpy_s(data.szTip, g_little_title.c_str(), _TRUNCATE);
  }
  const bool done = Shell_NotifyIconW(message, &data);
  if (done && message == NIM_ADD) {
    data.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &data);
  }
  if (data.hIcon) {
    DestroyIcon(data.hIcon);
  }
  return done;
}

LRESULT CALLBACK TrayProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
  if (message == WM_WTSSESSION_CHANGE && g_session_locked &&
      (wparam == WTS_SESSION_LOCK || wparam == WTS_CONSOLE_DISCONNECT ||
       wparam == WTS_REMOTE_DISCONNECT || wparam == WTS_SESSION_LOGOFF)) {
    g_session_locked();
    return 0;
  }
  if (message == WM_POWERBROADCAST && wparam == PBT_APMSUSPEND && g_session_locked) {
    g_session_locked();
    return TRUE;
  }
  if (message == WM_NCDESTROY && g_session_locked) {
    WTSUnRegisterSessionNotification(hwnd);
    g_tray = nullptr;
  }
  if (message == kTrayMessage) {
    switch (LOWORD(lparam)) {
      case NIN_SELECT:
      case NIN_KEYSELECT:
        if (g_tray_clicked) {
          g_tray_clicked();
        }
        return 0;
    }
    return 0;
  }
  if (g_taskbar_created && message == g_taskbar_created && g_tray_clicked) {
    TrayIcon(NIM_ADD);
    return 0;
  }
  return DefWindowProcW(hwnd, message, wparam, lparam);
}

void EnsureTrayWindow() {
  if (g_tray) {
    return;
  }
  WNDCLASSEXW window_class = {sizeof(window_class)};
  window_class.lpfnWndProc = TrayProc;
  window_class.hInstance = GetModuleHandleW(nullptr);
  window_class.lpszClassName = L"IloLittleTray";
  RegisterClassExW(&window_class);
  g_tray = CreateWindowExW(WS_EX_TOOLWINDOW, L"IloLittleTray", L"", WS_POPUP, 0, 0, 0, 0,
                           nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
  g_taskbar_created = RegisterWindowMessageW(L"TaskbarCreated");
  if (g_tray && !WTSRegisterSessionNotification(g_tray, NOTIFY_FOR_THIS_SESSION)) {
    fprintf(stderr, "browser: session lock notifications unavailable\n");
  }
}

}

extern "C" {

void host_watch_session_lock(void (*locked)(void)) {
  g_session_locked = locked;
  EnsureTrayWindow();
}

void host_set_little_status_item(void (*clicked)(void)) {
  if (!clicked) {
    if (g_tray_clicked) {
      TrayIcon(NIM_DELETE);
      fprintf(stderr, "browser: notification icon removed\n");
    }
    g_tray_clicked = nullptr;
    return;
  }
  const bool shown = g_tray_clicked;
  g_tray_clicked = clicked;
  if (shown) {
    return;
  }
  EnsureTrayWindow();
  fprintf(stderr, "browser: notification icon %s\n", TrayIcon(NIM_ADD) ? "shown" : "refused");
}

void host_set_little_task(const char* title, const char* arguments) {
  g_little_title = Wide(title);
  g_little_arguments = Wide(arguments);
  if (g_jump_list_set) {
    WriteJumpList();
  }
}

}

namespace {

void WriteJumpListNow(const std::wstring& id,
                      const std::wstring& little_title,
                      const std::wstring& little_arguments) {
  const auto refused = [](const char* step, HRESULT result) {
    fprintf(stderr, "browser: jump list refused at %s: 0x%08lx\n", step,
            static_cast<unsigned long>(result));
  };
  ComPtr<ICustomDestinationList> list;
  ComPtr<IObjectCollection> tasks;
  HRESULT result = CoCreateInstance(CLSID_DestinationList, nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(&list));
  if (FAILED(result)) {
    return refused("the list", result);
  }
  result = CoCreateInstance(CLSID_EnumerableObjectCollection, nullptr, CLSCTX_INPROC_SERVER,
                            IID_PPV_ARGS(&tasks));
  if (FAILED(result)) {
    return refused("the tasks", result);
  }
  if (FAILED(result = list->SetAppID(id.c_str()))) {
    return refused("its app id", result);
  }
  std::vector<std::pair<std::wstring, std::wstring>> all = {
      {L"New window", L"--new-window"}, {L"New private window", L"--incognito"}};
  if (!little_title.empty()) {
    all.emplace_back(little_title, little_arguments);
  }
  const std::wstring exe = ExePath();
  for (const auto& [title, arguments] : all) {
    ComPtr<IShellLinkW> link;
    ComPtr<IPropertyStore> store;
    result = CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link));
    if (FAILED(result) || FAILED(result = link.As(&store))) {
      return refused("the task", result);
    }
    link->SetPath(exe.c_str());
    link->SetArguments(arguments.c_str());
    link->SetIconLocation(exe.c_str(), 0);
    link->SetDescription(title.c_str());
    PROPVARIANT value;
    PropVariantInit(&value);
    value.vt = VT_LPWSTR;
    result = SHStrDupW(title.c_str(), &value.pwszVal);
    if (SUCCEEDED(result)) {
      result = store->SetValue(kTitle, value);
    }
    PropVariantClear(&value);
    if (FAILED(result) || FAILED(result = store->Commit())) {
      return refused("its title", result);
    }
    if (FAILED(result = tasks->AddObject(link.Get()))) {
      return refused("the task", result);
    }
  }
  UINT slots = 0;
  ComPtr<IObjectArray> removed;
  ComPtr<IObjectArray> array;
  if (FAILED(result = tasks.As(&array)) ||
      FAILED(result = list->BeginList(&slots, IID_PPV_ARGS(&removed))) ||
      FAILED(result = list->AddUserTasks(array.Get())) || FAILED(result = list->CommitList())) {
    return refused("the commit", result);
  }
  fprintf(stderr, "browser: jump list set\n");
  if (!little_title.empty()) {
    if (Checked()) {
      fprintf(stderr, "browser: jump list task %ls: %ls\n", little_title.c_str(),
              little_arguments.c_str());
    }
  }
}

void WriteJumpList() {
  const std::wstring id = BrowserModelId();
  if (id.empty()) {
    return;
  }
  static auto* lock = new std::mutex;
  static auto* asked = new std::atomic<uint64_t>(0);
  const uint64_t ask = ++*asked;
  std::thread([id, ask, title = g_little_title, arguments = g_little_arguments] {
    std::lock_guard<std::mutex> hold(*lock);
    if (ask != asked->load()) {
      return;
    }
    const bool com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED));
    WriteJumpListNow(id, title, arguments);
    if (com) {
      CoUninitialize();
    }
  }).detach();
}

}

extern "C" {

void* host_drive_little_tray(void) {
  return g_tray_clicked ? g_tray : nullptr;
}

bool host_drive_little_tray_click(void) {
  if (!g_tray_clicked || !g_tray) {
    return false;
  }
  SendMessageW(g_tray, kTrayMessage, 0, MAKELPARAM(NIN_SELECT, kTrayId));
  return true;
}

bool host_drive_little_tray_place(RECT* icon, RECT* area) {
  NOTIFYICONIDENTIFIER id = {sizeof(id)};
  id.hWnd = g_tray;
  id.uID = kTrayId;
  HWND taskbar = FindWindowW(L"Shell_TrayWnd", nullptr);
  HWND notify = taskbar ? FindWindowExW(taskbar, nullptr, L"TrayNotifyWnd", nullptr) : nullptr;
  return g_tray_clicked && g_tray && notify && SUCCEEDED(Shell_NotifyIconGetRect(&id, icon)) &&
         GetWindowRect(notify, area);
}

}
