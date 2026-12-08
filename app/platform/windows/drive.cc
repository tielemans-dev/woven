#include <windows.h>

#include <dwmapi.h>
#include <shlobj.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <sstream>
#include <optional>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "../host.h"
#include "browser_core.h"

extern "C" {
bool host_menu_window_choose(const char* title);
bool host_menu_window_dismiss(void);
bool host_drive_pointer(unsigned message, long x, long y);
bool host_drive_key(unsigned vk, long lparam);
uint64_t host_browser_window_id(size_t index);
const char* host_floating_name(void* hwnd);
bool host_floating_panel(void* hwnd, RECT* panel);
void host_floating_lives(void (*each)(void* context, const char* name, void* hwnd, int life),
                         void* context);
bool host_save_dialog_answer(const char* path);
bool browser_drive_compose(void* hwnd, const char* text, size_t start, size_t end, bool selected);
bool browser_drive_commit(void* hwnd, const char* text);
bool browser_drive_marked(void* hwnd, size_t* start, size_t* length);
bool browser_drive_fingers(void* hwnd, float x, float y, float dx, float dy, int phase);
int browser_drive_ui2(const char* line);
void* host_drop_target(void* hwnd);
void host_drive_drags(HRESULT (*drag)(IDataObject*, DWORD, DWORD*, POINT*));
void host_drive_real_input(void);
bool host_drive_window_part(void* hwnd, double x, double y, double width, double height,
                            const char* path, long* pixels_wide, long* pixels_high);
void* host_drive_little_tray(void);
bool host_drive_little_tray_click(void);
bool host_drive_little_tray_place(RECT* icon, RECT* area);
}

namespace {

void StepEvent(long step, const char* name, std::vector<const char*> fields = {}) {
  ui_drive_event(step, "driver", name, "-", fields.data(), fields.size());
}

UINT const kCommand = WM_APP + 1;
UINT const kStep = WM_APP + 2;
UINT_PTR const kStepTimer = 1;
UINT const kStepLate = WM_APP + 3;
LPARAM const kDriverLeave = 0x44524956;

int const kCtrl = 1;
int const kShift = 2;
int const kAlt = 4;
int const kAltKey = 8;

struct Step {
  std::function<void()> run;
  UINT wait = 0;
};

HWND g_driver = nullptr;
std::deque<std::pair<long, std::string>> g_commands;
std::deque<Step> g_steps;
bool g_running = false;
size_t g_driven = 0;
int g_flags = 0;
bool g_key_ctrl = false;
bool g_walk_ctrl = false;
int g_button_keys = 0;
HWND g_pressed = nullptr;
HWND g_hovered = nullptr;
std::deque<std::pair<HWND, LPARAM>> g_posted_moves;
bool g_real = false;
bool Extended(UINT vk);
ULONG_PTR const kRealTag = 0x49000000;
ULONG_PTR const kRealNumber = 0x00FFFFFF;
ULONG_PTR g_real_sent = 0;
ULONG_PTR g_real_heard = 0;
UINT g_real_vk = 0;
bool g_real_up = false;
HHOOK g_real_mouse_hook = nullptr;
HHOOK g_real_key_hook = nullptr;
HWND g_real_aim = nullptr;
POINT g_real_move{};
ULONG_PTR g_real_move_number = 0;
bool g_real_move_again = false;
bool g_real_move_away = false;
void RealMoveTo(POINT at, bool again = false);
std::vector<INPUT> g_real_held;
bool g_real_holding = false;
bool g_real_resending = false;

bool EnvIs(const wchar_t* name, const wchar_t* value) {
  wchar_t got[16] = L"";
  return GetEnvironmentVariableW(name, got, 16) > 0 && wcscmp(got, value) == 0;
}
bool OwnDesktop() {
  return EnvIs(L"GITHUB_ACTIONS", L"true") || EnvIs(L"BROWSER_DRIVE_OWN_DESKTOP", L"1");
}
struct Click {
  HWND hwnd = nullptr;
  POINT at{};
  UINT button = 0;
  ULONGLONG time = 0;
} g_last_click;
bool (*g_menus)(void* ui_view, const char* title, bool bar) = nullptr;
bool (*g_dialog)(const char* label) = nullptr;

std::wstring ClassOf(HWND hwnd) {
  wchar_t name[64] = L"";
  GetClassNameW(hwnd, name, 64);
  return name;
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

std::wstring Wide(const std::string& utf8) {
  const int length = MultiByteToWideChar(CP_UTF8, 0, utf8.c_str(), -1, nullptr, 0);
  std::wstring wide(length > 0 ? length - 1 : 0, L'\0');
  if (length > 1) {
    MultiByteToWideChar(CP_UTF8, 0, utf8.c_str(), -1, wide.data(), length);
  }
  return wide;
}

bool IsChromium(HWND hwnd) {
  return ClassOf(hwnd).rfind(L"Chrome_WidgetWin_", 0) == 0;
}

bool IsGpui(HWND hwnd) {
  return ClassOf(hwnd) == L"Zed::Window";
}

double Scale(HWND hwnd) {
  const UINT dpi = hwnd ? GetDpiForWindow(hwnd) : GetDpiForSystem();
  return (dpi ? dpi : 96) / 96.0;
}

HWND Browser(size_t index) {
  return static_cast<HWND>(host_browser_window(index));
}

long BrowserIndex(HWND hwnd) {
  for (size_t index = 0; index < 64; index++) {
    if (hwnd && Browser(index) == hwnd) {
      return static_cast<long>(index);
    }
  }
  return -1;
}

HWND Driven() {
  if (HWND first_run = static_cast<HWND>(host_first_run_window())) {
    return first_run;
  }
  return Browser(g_driven);
}

bool Ours(HWND hwnd) {
  return hwnd && GetWindowThreadProcessId(hwnd, nullptr) == GetCurrentThreadId();
}

HWND BrowserWindow() {
  if (HWND root = Browser(g_driven)) {
    return root;
  }
  for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
    if (Ours(top) && !IsWindowVisible(top) && FindWindowExW(top, nullptr, L"BrowserUI", nullptr)) {
      return top;
    }
  }
  return nullptr;
}

bool Hits(HWND hwnd, POINT screen) {
  if (!IsWindowVisible(hwnd) || !IsWindowEnabled(hwnd) || IsIconic(hwnd) ||
      (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT)) {
    return false;
  }
  RECT rect;
  GetWindowRect(hwnd, &rect);
  if (!PtInRect(&rect, screen)) {
    return false;
  }
  HRGN region = CreateRectRgn(0, 0, 0, 0);
  const bool outside = GetWindowRgn(hwnd, region) != ERROR &&
                       !PtInRegion(region, screen.x - rect.left, screen.y - rect.top);
  DeleteObject(region);
  if (outside) {
    return false;
  }
  return !Ours(hwnd) ||
         SendMessageW(hwnd, WM_NCHITTEST, 0, MAKELPARAM(screen.x, screen.y)) != HTTRANSPARENT;
}

bool Over(HWND top, HWND root) {
  for (HWND owner = GetWindow(top, GW_OWNER); owner; owner = GetWindow(owner, GW_OWNER)) {
    if (owner == root) {
      return true;
    }
  }
  return false;
}

HWND Descend(HWND hwnd, POINT screen) {
  for (HWND child = GetWindow(hwnd, GW_CHILD); child; child = GetWindow(child, GW_HWNDNEXT)) {
    if (Hits(child, screen)) {
      return IsChromium(child) ? child : Descend(child, screen);
    }
  }
  return hwnd;
}

struct Target {
  HWND hwnd = nullptr;
  POINT client{};
  POINT screen{};
};

Target At(HWND hwnd, POINT screen) {
  Target target{hwnd, screen, screen};
  ScreenToClient(hwnd, &target.client);
  return target;
}

POINT OnScreen(HWND base, double x, double y) {
  const double scale = Scale(base);
  POINT screen{static_cast<LONG>(std::lround(x * scale)),
               static_cast<LONG>(std::lround(y * scale))};
  ClientToScreen(base, &screen);
  return screen;
}

bool TargetAt(double x, double y, Target* target) {
  HWND root = Driven();
  if (!root) {
    return false;
  }
  const POINT screen = OnScreen(root, x, y);
  for (HWND top = GetTopWindow(nullptr); top && top != root; top = GetWindow(top, GW_HWNDNEXT)) {
    if (Ours(top) && Over(top, root) && Hits(top, screen)) {
      *target = At(Descend(top, screen), screen);
      return true;
    }
  }
  *target = At(Descend(root, screen), screen);
  return true;
}

POINT InKey(HWND key, double x, double y) {
  RECT panel{};
  if (!host_floating_panel(key, &panel)) {
    return OnScreen(key, x, y);
  }
  const double scale = Scale(key);
  return POINT{panel.left + std::lround(x * scale), panel.top + std::lround(y * scale)};
}

bool TargetInKey(double x, double y, Target* target) {
  HWND key = GetActiveWindow();
  if (!key) {
    return false;
  }
  const POINT screen = InKey(key, x, y);
  *target = At(Descend(key, screen), screen);
  return true;
}

std::string Landed(HWND hwnd) {
  const HWND root = GetAncestor(hwnd, GA_ROOT);
  if (const char* floating = host_floating_name(root)) {
    return floating;
  }
  if (BrowserIndex(root) >= 0) {
    for (HWND at = hwnd; at && at != root; at = GetParent(at)) {
      if (IsChromium(at) || ClassOf(at) == L"Chrome_RenderWidgetHostHWND") {
        return "a browser window's page";
      }
    }
    return "a browser window's UI";
  }
  return Utf8(ClassOf(root));
}

LRESULT CALLBACK HearRealPointer(int code, WPARAM wparam, LPARAM lparam) {
  const auto* hook = reinterpret_cast<MOUSEHOOKSTRUCT*>(lparam);
  if (code == HC_ACTION && (hook->dwExtraInfo & ~kRealNumber) == kRealTag) {
    g_real_heard = (std::max)(g_real_heard, hook->dwExtraInfo & kRealNumber);
    switch (wparam) {
      case WM_LBUTTONDOWN:
      case WM_RBUTTONDOWN:
      case WM_MBUTTONDOWN:
      case WM_XBUTTONDOWN:
      case WM_LBUTTONDBLCLK:
      case WM_NCLBUTTONDOWN:
      case WM_NCRBUTTONDOWN:
        fprintf(stderr, "browser: drive: real press in %s\n", Landed(hook->hwnd).c_str());
        break;
      case WM_LBUTTONUP: {
        std::string held;
        for (const auto& [vk, name] : {std::pair{VK_CONTROL, "ctrl"}, std::pair{VK_SHIFT, "shift"},
                                       std::pair{VK_MENU, "alt"}}) {
          if (GetKeyState(vk) & 0x8000) {
            held += held.empty() ? name : std::string(" ") + name;
          }
        }
        fprintf(stderr, "browser: drive: real release in %s, holding %s\n",
                Landed(hook->hwnd).c_str(), held.empty() ? "nothing" : held.c_str());
        break;
      }
      case WM_MOUSEWHEEL:
      case WM_MOUSEHWHEEL: {
        static HWND last = nullptr;
        if (std::exchange(last, hook->hwnd) != hook->hwnd) {
          fprintf(stderr, "browser: drive: real wheel in %s, %s\n", Landed(hook->hwnd).c_str(),
                  Utf8(ClassOf(hook->hwnd)).c_str());
        }
        break;
      }
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

LRESULT CALLBACK HearRealKey(int code, WPARAM wparam, LPARAM lparam) {
  const bool up = (static_cast<DWORD>(lparam) & 0x80000000u) != 0;
  if (code == HC_ACTION && g_real_vk && wparam == g_real_vk && up == g_real_up) {
    g_real_heard = g_real_sent;
    if (!up && wparam != VK_CONTROL && wparam != VK_SHIFT && wparam != VK_MENU) {
      const HWND focus = GetFocus();
      fprintf(stderr, "browser: drive: real key %#x in %s\n", static_cast<unsigned>(wparam),
              Landed(focus ? focus : GetActiveWindow()).c_str());
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

bool OursInFront() {
  DWORD process = 0;
  GetWindowThreadProcessId(GetForegroundWindow(), &process);
  return process == GetCurrentProcessId();
}

void BringInFront() {
  const HWND front = GetForegroundWindow();
  const HWND aim = g_real_aim && IsWindowVisible(g_real_aim) ? g_real_aim : Driven();
  const HWND root = GetAncestor(aim, GA_ROOT);
  if (!root) {
    return;
  }
  const HWND popup = GetLastActivePopup(root);
  INPUT alt[2]{};
  alt[0].type = alt[1].type = INPUT_KEYBOARD;
  alt[0].ki.wVk = alt[1].ki.wVk = VK_MENU;
  alt[1].ki.dwFlags = KEYEVENTF_KEYUP;
  SendInput(2, alt, sizeof alt[0]);
  SetForegroundWindow(popup && IsWindowVisible(popup) ? popup : root);
  fprintf(stderr, "browser: drive: brings the app in front of another app's %s: %s\n",
          front ? Utf8(ClassOf(front)).c_str() : "nothing", OursInFront() ? "in front" : "not");
}

void SendReal(INPUT input) {
  const bool move = input.type == INPUT_MOUSE &&
                    !(input.mi.dwFlags & ~(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE |
                                           MOUSEEVENTF_VIRTUALDESK));
  const bool let_go =
      input.type == INPUT_KEYBOARD
          ? (input.ki.dwFlags & KEYEVENTF_KEYUP) != 0
          : (input.mi.dwFlags & (MOUSEEVENTF_LEFTUP | MOUSEEVENTF_RIGHTUP | MOUSEEVENTF_MIDDLEUP)) != 0;
  if (g_real_holding) {
    g_real_held.push_back(input);
    return;
  }
  if (!move && !let_go && !OursInFront()) {
    BringInFront();
    if (!OursInFront()) {
      const HWND front = GetForegroundWindow();
      fprintf(stderr, "browser: drive: real input withheld, another app's %s is in front\n",
              front ? Utf8(ClassOf(front)).c_str() : "nothing");
      return;
    }
    if (!g_real_resending) {
      g_real_holding = true;
      g_real_held.push_back(input);
      g_steps.push_front({[] {
        g_real_holding = false;
        fprintf(stderr, "browser: drive: after the app's turn, the keyboard is in %s\n",
                Landed(GetForegroundWindow()).c_str());
        g_real_resending = true;
        for (const INPUT& held : std::exchange(g_real_held, {})) {
          SendReal(held);
        }
        g_real_resending = false;
      }});
      g_steps.push_front({[] {}});
      g_steps.push_front({[] {}});
      return;
    }
  }
  const DWORD thread = GetCurrentThreadId();
  if (g_real_mouse_hook) {
    UnhookWindowsHookEx(g_real_mouse_hook);
  }
  if (g_real_key_hook) {
    UnhookWindowsHookEx(g_real_key_hook);
  }
  g_real_mouse_hook = SetWindowsHookExW(WH_MOUSE, HearRealPointer, nullptr, thread);
  g_real_key_hook = SetWindowsHookExW(WH_KEYBOARD, HearRealKey, nullptr, thread);
  const ULONG_PTR number = ++g_real_sent & kRealNumber;
  if (input.type == INPUT_KEYBOARD) {
    input.ki.dwExtraInfo = kRealTag | number;
    g_real_vk = input.ki.wVk;
    g_real_up = (input.ki.dwFlags & KEYEVENTF_KEYUP) != 0;
  } else {
    input.mi.dwExtraInfo = kRealTag | number;
    g_real_vk = 0;
  }
  if (SendInput(1, &input, sizeof input) != 1) {
    fprintf(stderr, "browser: drive: SendInput failed, error %lu\n", GetLastError());
    g_real_heard = number;
  } else if (((move || let_go) && !OursInFront()) || (move && g_real_move_away)) {
    g_real_heard = number;
  }
}

void AwaitReal(ULONGLONG since) {
  if (g_real_heard >= g_real_sent) {
    return;
  }
  if (GetTickCount64() - since > 1000) {
    if (g_real_move_number > g_real_heard && !g_real_move_again) {
      g_real_move_again = true;
      const POINT at = g_real_move;
      fprintf(stderr, "browser: drive: real move to %ld,%ld not heard, sent again\n", at.x, at.y);
      RealMoveTo({at.x + 1, at.y}, true);
      RealMoveTo(at, true);
      g_steps.push_front({[] { AwaitReal(GetTickCount64()); }, 1});
      return;
    }
    fprintf(stderr, "browser: drive: real input %llu not heard in a second\n",
            static_cast<unsigned long long>(g_real_sent));
    g_real_heard = g_real_sent;
    return;
  }
  g_steps.push_front({[since] { AwaitReal(since); }, 1});
}

void RealKey(UINT vk, bool up) {
  INPUT input{};
  input.type = INPUT_KEYBOARD;
  input.ki.wVk = static_cast<WORD>(vk);
  input.ki.wScan = static_cast<WORD>(MapVirtualKeyW(vk, MAPVK_VK_TO_VSC));
  input.ki.dwFlags = (up ? KEYEVENTF_KEYUP : 0) | (Extended(vk) ? KEYEVENTF_EXTENDEDKEY : 0);
  SendReal(input);
}

void RealModifiers(int to) {
  static const std::pair<int, UINT> keys[] = {{kCtrl, VK_CONTROL}, {kShift, VK_SHIFT},
                                              {kAlt, VK_MENU},     {0, VK_LWIN},
                                              {0, VK_RWIN}};
  for (auto key = std::rbegin(keys); key != std::rend(keys); ++key) {
    if (!(to & key->first) && (GetAsyncKeyState(key->second) & 0x8000)) {
      if (key->second == VK_LWIN || key->second == VK_RWIN) {
        fprintf(stderr, "browser: drive: lets go of the Windows key the desktop held\n");
      }
      RealKey(key->second, true);
    }
  }
  for (const auto& [modifier, vk] : keys) {
    if ((to & modifier) && !(GetAsyncKeyState(vk) & 0x8000)) {
      RealKey(vk, false);
    }
  }
}

void RealPointerTo(POINT at) {
  POINT now{};
  if (GetCursorPos(&now) && now.x == at.x && now.y == at.y) {
    return;
  }
  RealMoveTo(at);
}

void RealMoveTo(POINT at, bool again) {
  INPUT input{};
  input.type = INPUT_MOUSE;
  const auto along = [](LONG at, int start, int size) {
    return static_cast<LONG>(std::lround((at - GetSystemMetrics(start)) * 65535.0 /
                                         (GetSystemMetrics(size) - 1)));
  };
  input.mi.dx = along(at.x, SM_XVIRTUALSCREEN, SM_CXVIRTUALSCREEN);
  input.mi.dy = along(at.y, SM_YVIRTUALSCREEN, SM_CYVIRTUALSCREEN);
  input.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
  RECT frame{};
  const HWND driven = Driven();
  g_real_move_away = driven && GetWindowRect(driven, &frame) && !PtInRect(&frame, at) &&
                     !Ours(GetAncestor(WindowFromPoint(at), GA_ROOT));
  SendReal(input);
  g_real_move_away = false;
  g_real_move_again = again;
  g_real_move = at;
  g_real_move_number = g_real_sent;
}

WORD XButton(UINT button) {
  return button == MK_XBUTTON1 ? XBUTTON1 : button == MK_XBUTTON2 ? XBUTTON2 : 0;
}

void RealPointer(DWORD flags, DWORD data = 0) {
  INPUT input{};
  input.type = INPUT_MOUSE;
  input.mi.dwFlags = flags;
  input.mi.mouseData = data;
  SendReal(input);
}

DWORD RealFlags(UINT button, bool up) {
  if (button == MK_RBUTTON) {
    return up ? MOUSEEVENTF_RIGHTUP : MOUSEEVENTF_RIGHTDOWN;
  }
  if (button == MK_MBUTTON) {
    return up ? MOUSEEVENTF_MIDDLEUP : MOUSEEVENTF_MIDDLEDOWN;
  }
  if (XButton(button)) {
    return up ? MOUSEEVENTF_XUP : MOUSEEVENTF_XDOWN;
  }
  return up ? MOUSEEVENTF_LEFTUP : MOUSEEVENTF_LEFTDOWN;
}

void HoldKeys(int modifiers, UINT buttons = 0) {
  if (g_real) {
    RealModifiers(modifiers | g_flags | (g_key_ctrl ? kCtrl : 0));
    return;
  }
  BYTE state[256];
  GetKeyboardState(state);
  const int held = modifiers | g_flags | (g_key_ctrl ? kCtrl : 0);
  const auto set = [&state](int key, bool down) { state[key] = down ? 0x80 : 0; };
  set(VK_CONTROL, held & kCtrl);
  set(VK_LCONTROL, held & kCtrl);
  set(VK_SHIFT, held & kShift);
  set(VK_LSHIFT, held & kShift);
  set(VK_MENU, held & kAlt);
  set(VK_LMENU, held & kAlt);
  set(VK_LBUTTON, buttons & MK_LBUTTON);
  set(VK_RBUTTON, buttons & MK_RBUTTON);
  set(VK_MBUTTON, buttons & MK_MBUTTON);
  set(VK_XBUTTON1, buttons & MK_XBUTTON1);
  set(VK_XBUTTON2, buttons & MK_XBUTTON2);
  SetKeyboardState(state);
}

WPARAM MouseKeys(int modifiers, UINT buttons) {
  const int held = modifiers | g_flags;
  return buttons | ((held & kCtrl) ? MK_CONTROL : 0) | ((held & kShift) ? MK_SHIFT : 0);
}

LPARAM ClientParam(const Target& target) {
  return MAKELPARAM(target.client.x, target.client.y);
}

void Enter(const Target& target) {
  if (g_real) {
    return;
  }
  if (g_hovered && g_hovered != target.hwnd && IsWindow(g_hovered)) {
    PostMessageW(g_hovered, WM_MOUSELEAVE, 0, kDriverLeave);
  }
  g_hovered = target.hwnd;
}

Target Captured(const Target& target) {
  const HWND held = GetCapture();
  return held && held != target.hwnd && Ours(held) ? At(held, target.screen) : target;
}

void Move(const Target& to, int modifiers, UINT buttons) {
  g_real_aim = to.hwnd;
  HoldKeys(modifiers, buttons);
  if (g_real) {
    if (buttons) {
      g_button_keys = modifiers;
    }
    RealPointerTo(to.screen);
    return;
  }
  if (host_drive_pointer(WM_MOUSEMOVE, to.screen.x, to.screen.y)) {
    return;
  }
  const Target target = Captured(to);
  if (target.hwnd == to.hwnd && Ours(target.hwnd)) {
    const LPARAM screen = MAKELPARAM(target.screen.x, target.screen.y);
    const LRESULT hit = SendMessageW(target.hwnd, WM_NCHITTEST, 0, screen);
    if (hit != HTCLIENT && hit != HTTRANSPARENT && hit != HTNOWHERE) {
      Enter(target);
      PostMessageW(target.hwnd, WM_NCMOUSEMOVE, hit, screen);
      return;
    }
  }
  Enter(target);
  if (g_posted_moves.size() == 64) {
    g_posted_moves.pop_front();
  }
  g_posted_moves.emplace_back(target.hwnd, ClientParam(target));
  PostMessageW(target.hwnd, WM_MOUSEMOVE, MouseKeys(modifiers, buttons), ClientParam(target));
}

UINT Down(UINT button) {
  return button == MK_RBUTTON   ? WM_RBUTTONDOWN
         : button == MK_MBUTTON ? WM_MBUTTONDOWN
         : XButton(button)      ? WM_XBUTTONDOWN
                                : WM_LBUTTONDOWN;
}

UINT Up(UINT button) {
  return button == MK_RBUTTON   ? WM_RBUTTONUP
         : button == MK_MBUTTON ? WM_MBUTTONUP
         : XButton(button)      ? WM_XBUTTONUP
                                : WM_LBUTTONUP;
}

WPARAM ButtonParam(int modifiers, UINT held, UINT button) {
  return MouseKeys(modifiers, held) | (static_cast<WPARAM>(XButton(button)) << 16);
}

void Press(const Target& at, UINT button, int modifiers, bool second) {
  g_real_aim = at.hwnd;
  HoldKeys(modifiers, button);
  if (g_real) {
    g_button_keys = modifiers;
    RealPointerTo(at.screen);
    RealPointer(RealFlags(button, false), XButton(button));
    return;
  }
  const UINT down = Down(button);
  if (host_drive_pointer(down, at.screen.x, at.screen.y)) {
    return;
  }
  const Target target = Captured(at);
  Enter(target);
  HWND root = GetAncestor(target.hwnd, GA_ROOT);
  const LRESULT activate = SendMessageW(target.hwnd, WM_MOUSEACTIVATE,
                                        reinterpret_cast<WPARAM>(root), MAKELPARAM(HTCLIENT, down));
  const bool eaten = activate == MA_ACTIVATEANDEAT || activate == MA_NOACTIVATEANDEAT;
  const bool double_click =
      second && (GetClassLongPtrW(target.hwnd, GCL_STYLE) & CS_DBLCLKS) && button == MK_LBUTTON;
  if (!eaten) {
    PostMessageW(target.hwnd, double_click ? WM_LBUTTONDBLCLK : down,
                 ButtonParam(modifiers, button, button), ClientParam(target));
  }
  if ((activate == MA_ACTIVATE || activate == MA_ACTIVATEANDEAT) && GetActiveWindow() != root) {
    SetActiveWindow(root);
  }
  if (eaten) {
    return;
  }
  for (HWND child = target.hwnd; GetWindowLongPtrW(child, GWL_STYLE) & WS_CHILD;) {
    if (GetWindowLongPtrW(child, GWL_EXSTYLE) & WS_EX_NOPARENTNOTIFY) {
      break;
    }
    HWND parent = GetParent(child);
    if (!parent) {
      break;
    }
    POINT in = target.screen;
    ScreenToClient(parent, &in);
    SendMessageW(parent, WM_PARENTNOTIFY, MAKEWPARAM(down, XButton(button)),
                 MAKELPARAM(in.x, in.y));
    child = parent;
  }
}

void Release(const Target& at, UINT button, int modifiers) {
  g_real_aim = at.hwnd;
  HoldKeys(modifiers);
  if (g_real) {
    g_button_keys = 0;
    RealPointerTo(at.screen);
    RealPointer(RealFlags(button, true), XButton(button));
    return;
  }
  if (host_drive_pointer(Up(button), at.screen.x, at.screen.y)) {
    return;
  }
  const Target target = Captured(at);
  PostMessageW(target.hwnd, Up(button), ButtonParam(modifiers, 0, button), ClientParam(target));
}

UINT WaitBeforeClick(const Target& target, UINT button) {
  const ULONGLONG since = GetTickCount64() - g_last_click.time;
  const bool close_by =
      std::abs(target.screen.x - g_last_click.at.x) <= GetSystemMetrics(SM_CXDOUBLECLK) &&
      std::abs(target.screen.y - g_last_click.at.y) <= GetSystemMetrics(SM_CYDOUBLECLK);
  if (g_last_click.hwnd != target.hwnd || g_last_click.button != button || !close_by ||
      since > GetDoubleClickTime()) {
    return 0;
  }
  return static_cast<UINT>(GetDoubleClickTime() - since + 50);
}

void AddPress(const Target& target, UINT button, int modifiers) {
  if (const UINT wait = WaitBeforeClick(target, button)) {
    g_steps.push_back({[] {}, wait});
  }
  g_steps.push_back({[=] { Move(target, 0, 0); }});
  g_steps.push_back({[=] {
    Press(target, button, modifiers, false);
    g_last_click = {target.hwnd, target.screen, button, GetTickCount64()};
  }});
}

void AddClick(const Target& target, UINT button, int modifiers, bool twice) {
  if (const UINT wait = WaitBeforeClick(target, button)) {
    g_steps.push_back({[] {}, wait});
  }
  g_steps.push_back({[=] { Move(target, modifiers, 0); }});
  for (int press = 0; press < (twice ? 2 : 1); press++) {
    g_steps.push_back({[=] { Press(target, button, modifiers, press == 1); }});
    g_steps.push_back({[=] {
      Release(target, button, modifiers);
      g_last_click = {target.hwnd, target.screen, button, GetTickCount64()};
    }});
  }
}

int Modifiers(std::istringstream& words, const std::string& key = "") {
  int modifiers = 0;
  bool cmd = false, ctrl = false;
  std::string word;
  while (words >> word) {
    cmd = cmd || word == "cmd";
    ctrl = ctrl || word == "ctrl";
    modifiers |= word == "cmd"      ? kCtrl
                 : word == "shift"  ? kShift
                 : word == "alt"    ? kCtrl | kAlt
                 : word == "winalt" ? kAlt
                                    : 0;
  }
  if (ctrl) {
    modifiers |= key == "tab" && !cmd ? kCtrl : kAlt;
  }
  return modifiers;
}

int PointerModifiers(std::istringstream& words) {
  int modifiers = 0;
  std::string word;
  while (words >> word) {
    modifiers |= word == "cmd" ? kCtrl : word == "shift" ? kShift : word == "alt" ? kAlt : 0;
  }
  return modifiers;
}

UINT VirtualKey(const std::string& key, int* modifiers) {
  static const std::pair<const char*, UINT> named[] = {
      {"return", VK_RETURN},  {"escape", VK_ESCAPE}, {"tab", VK_TAB},      {"space", VK_SPACE},
      {"backspace", VK_BACK}, {"delete", VK_DELETE}, {"pageup", VK_PRIOR}, {"pagedown", VK_NEXT},
      {"up", VK_UP},          {"down", VK_DOWN},     {"left", VK_LEFT},    {"right", VK_RIGHT},
      {"home", VK_HOME},      {"f4", VK_F4},         {"f6", VK_F6},        {"f10", VK_F10},
      {"f12", VK_F12}};
  for (const auto& [name, vk] : named) {
    if (key == name) {
      return vk;
    }
  }
  const std::wstring character = Wide(key);
  if (character.size() != 1) {
    return 0;
  }
  const SHORT scan = VkKeyScanW(character[0]);
  if (scan == -1) {
    return 0;
  }
  *modifiers |=
      ((scan & 0x100) ? kShift : 0) | ((scan & 0x200) ? kCtrl : 0) | ((scan & 0x400) ? kAlt : 0);
  return LOBYTE(scan);
}

bool Extended(UINT vk) {
  switch (vk) {
    case VK_PRIOR:
    case VK_NEXT:
    case VK_END:
    case VK_HOME:
    case VK_LEFT:
    case VK_UP:
    case VK_RIGHT:
    case VK_DOWN:
    case VK_INSERT:
    case VK_DELETE:
    case VK_LWIN:
    case VK_RWIN:
      return true;
  }
  return false;
}

HWND KeyTarget() {
  if (HWND focus = GetFocus()) {
    return focus;
  }
  if (HWND active = GetActiveWindow()) {
    return active;
  }
  return Driven();
}

void PostKey(UINT vk, int modifiers, bool down, bool repeat = false) {
  g_real_aim = KeyTarget();
  HoldKeys(modifiers);
  if (g_real) {
    RealKey(vk, !down);
    return;
  }
  BYTE state[256];
  GetKeyboardState(state);
  state[vk] = down ? 0x80 : 0;
  SetKeyboardState(state);
  const int held = modifiers | g_flags;
  LPARAM lparam = 1 | (MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) << 16);
  lparam |= Extended(vk) ? 1 << 24 : 0;
  lparam |= (held & kAlt) ? 1 << 29 : 0;
  lparam |= (!down || repeat) ? 1 << 30 : 0;
  lparam |= !down ? 1u << 31 : 0;
  if (host_drive_key(vk, static_cast<long>(lparam))) {
    return;
  }
  const bool system = ((held & kAlt || vk == VK_MENU) && !(held & kCtrl)) || vk == VK_F10;
  const UINT message =
      down ? (system ? WM_SYSKEYDOWN : WM_KEYDOWN) : (system ? WM_SYSKEYUP : WM_KEYUP);
  PostMessageW(KeyTarget(), message, vk, lparam);
}

void PostModifiers(int from, int to) {
  if (g_real) {
    RealModifiers(to);
    return;
  }
  static const std::pair<int, UINT> keys[] = {{kCtrl, VK_CONTROL}, {kShift, VK_SHIFT}};
  for (const auto& [modifier, vk] : keys) {
    if ((from & modifier) != (to & modifier)) {
      from = (to & modifier) ? from | modifier : from & ~modifier;
      PostKey(vk, from, (to & modifier) != 0);
    }
  }
  if ((from & kAltKey) != (to & kAltKey)) {
    const bool down = (to & kAltKey) != 0;
    PostKey(VK_MENU, down ? from | kAlt | kAltKey : from & ~(kAlt | kAltKey), down);
  }
}

void AddKey(UINT vk, int modifiers) {
  g_steps.push_back({[=] {
    const int held = g_flags | (std::exchange(g_key_ctrl, false) ? kCtrl : 0);
    PostModifiers(held, g_flags | modifiers);
    PostKey(vk, modifiers, true);
  }});
  g_steps.push_back({[=] { PostKey(vk, modifiers, false); }});
  g_steps.push_back({[=] {
    const int kept = modifiers & kCtrl & ~g_flags;
    PostModifiers(g_flags | modifiers, g_flags | kept);
    g_key_ctrl = kept != 0;
    g_walk_ctrl = g_key_ctrl && (vk == VK_TAB || g_walk_ctrl);
    HoldKeys(0);
  }});
}

void LetGoKeyCtrl() {
  g_walk_ctrl = false;
  if (std::exchange(g_key_ctrl, false)) {
    PostModifiers(g_flags | kCtrl, g_flags);
    HoldKeys(0);
  }
}

double CornerRadius(HWND hwnd, double scale) {
  HRGN region = CreateRectRgn(0, 0, 0, 0);
  RECT client;
  GetClientRect(hwnd, &client);
  double radius = 0;
  if (GetWindowRgn(hwnd, region) != ERROR) {
    for (int diameter = 2; diameter <= 128 && !radius; ++diameter) {
      HRGN round =
          CreateRoundRectRgn(0, 0, client.right + 1, client.bottom + 1, diameter, diameter);
      HRGN bottom = CreateRectRgn(0, 0, client.right, client.bottom / 2);
      CombineRgn(bottom, bottom, round, RGN_OR);
      if (EqualRgn(region, round) || EqualRgn(region, bottom)) {
        radius = diameter / (2 * scale);
      }
      DeleteObject(round);
      DeleteObject(bottom);
    }
  }
  DeleteObject(region);
  return radius;
}

void LogLayout(HWND root) {
  RECT client;
  GetClientRect(root, &client);
  const double scale = Scale(root);
  const double width = client.right / scale, height = client.bottom / scale;
  std::string line;
  char part[160];
  snprintf(part, sizeof part, "browser: layout content %.0fx%.0f", width, height);
  line += part;
  const HWND focus = GetFocus();
  std::string keyboard = "none";
  for (HWND child = GetWindow(GetWindow(root, GW_CHILD), GW_HWNDLAST); child;
       child = GetWindow(child, GW_HWNDPREV)) {
    if (!IsWindowVisible(child)) {
      continue;
    }
    const char* name = IsChromium(child)                ? "WebContentsViewCocoa"
                       : ClassOf(child) == L"BrowserUI" ? "GPUIView"
                                                        : nullptr;
    if (!name) {
      continue;
    }
    RECT rect;
    GetWindowRect(child, &rect);
    MapWindowPoints(HWND_DESKTOP, root, reinterpret_cast<POINT*>(&rect), 2);
    snprintf(part, sizeof part, "%.0f,%.0f %.0fx%.0f", rect.left / scale,
             (client.bottom - rect.bottom) / scale, (rect.right - rect.left) / scale,
             (rect.bottom - rect.top) / scale);
    line += std::string(", ") + name + " " + part;
    if (IsChromium(child) && focus && (focus == child || IsChild(child, focus))) {
      keyboard = part;
    }
    if (const double radius = IsChromium(child) ? CornerRadius(child, scale) : 0; radius > 0) {
      snprintf(part, sizeof part, " radius %.0f", radius);
      line += part;
    }
  }
  bc_rect ring{};
  if (bc_window_focus_ring(host_browser_window_id(g_driven), &ring)) {
    snprintf(part, sizeof part, ", BrowserCoreFocusRing %.0f,%.0f %.0fx%.0f", ring.x,
             height - (ring.y + ring.height), ring.width, ring.height);
    line += part;
  }
  line += "\nbrowser: layout buttons hidden hidden hidden";
  bc_rect dialog{};
  const bool has_dialog = bc_window_dialog(host_browser_window_id(g_driven), &dialog);
  if (has_dialog) {
    snprintf(part, sizeof part, "\nbrowser: layout child %.0f,%.0f %.0fx%.0f", dialog.x, dialog.y,
             dialog.width, dialog.height);
    line += part;
  }
  line += "\nbrowser: layout keyboard " + keyboard;
  POINT origin{0, 0};
  ClientToScreen(root, &origin);
  for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
    if (!Ours(top) || GetWindow(top, GW_OWNER) != root || !IsWindowVisible(top)) {
      continue;
    }
    RECT rect;
    if (!host_floating_panel(top, &rect)) {
      GetWindowRect(top, &rect);
    }
    const double x = (rect.left - origin.x) / scale, y = (rect.top - origin.y) / scale;
    const double across = (rect.right - rect.left) / scale;
    const double down = (rect.bottom - rect.top) / scale;
    if (has_dialog && IsChromium(top) && x <= dialog.x && y <= dialog.y &&
        x + across >= dialog.x + dialog.width && y + down >= dialog.y + dialog.height) {
      continue;
    }
    snprintf(part, sizeof part, "\nbrowser: layout child %.0f,%.0f %.0fx%.0f", x, y, across, down);
    line += part;
  }
  MONITORINFO monitor{sizeof monitor};
  GetMonitorInfoW(MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST), &monitor);
  RECT frame;
  GetWindowRect(root, &frame);
  const bool full =
      !(GetWindowLongPtrW(root, GWL_STYLE) & WS_CAPTION) && EqualRect(&frame, &monitor.rcMonitor);
  snprintf(part, sizeof part, "\nbrowser: layout full screen %d", full);
  line += part;
  fprintf(stderr, "%s\n", line.c_str());
}

void LogFrame(const char* name, HWND root) {
  RECT frame;
  GetWindowRect(root, &frame);
  const double scale = Scale(root);
  fprintf(stderr, "browser: frame %s %.0f %.0f %.0f %.0f\n", name, frame.left / scale,
          frame.top / scale, (frame.right - frame.left) / scale,
          (frame.bottom - frame.top) / scale);
}

bool PlaceFrame(double x, double y, double width, double height) {
  HWND root = Driven();
  if (!root) {
    return false;
  }
  const double scale = Scale(root);
  SetWindowPos(root, nullptr, static_cast<int>(x * scale), static_cast<int>(y * scale),
               static_cast<int>(width * scale), static_cast<int>(height * scale),
               SWP_NOZORDER | SWP_NOACTIVATE);
  return true;
}

bool ResizeContent(HWND root, double width, double height) {
  if (!root) {
    return false;
  }
  RECT frame, client;
  GetWindowRect(root, &frame);
  GetClientRect(root, &client);
  const double scale = Scale(root);
  const int extra_width = (frame.right - frame.left) - client.right;
  const int extra_height = (frame.bottom - frame.top) - client.bottom;
  SetWindowPos(root, nullptr, 0, 0, static_cast<int>(width * scale) + extra_width,
               static_cast<int>(height * scale) + extra_height,
               SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
  return true;
}

std::string Describe(HWND hwnd) {
  if (!hwnd) {
    return "none";
  }
  const long index = BrowserIndex(hwnd);
  if (index >= 0) {
    return index == static_cast<long>(g_driven) ? "driven" : "window " + std::to_string(index + 1);
  }
  RECT rect;
  GetWindowRect(hwnd, &rect);
  const double scale = Scale(hwnd);
  char text[160];
  snprintf(text, sizeof text, "%s %.0fx%.0f window", Utf8(ClassOf(hwnd)).c_str(),
           (rect.right - rect.left) / scale, (rect.bottom - rect.top) / scale);
  return text;
}

std::string KeyName(HWND key) {
  if (!key) {
    return "none";
  }
  if (BrowserIndex(key) >= 0) {
    return "BrowserCoreNSWindow";
  }
  if (IsGpui(key)) {
    return GetWindow(key, GW_OWNER) ? "GPUIPanel" : "GPUIWindow";
  }
  if (IsChromium(key)) {
    return "NativeWidgetMacNSWindow";
  }
  return Utf8(ClassOf(key));
}

std::string FocusName(HWND focus, HWND key) {
  if (!focus) {
    return key ? KeyName(key) : "none";
  }
  if (IsGpui(focus)) {
    return GetAncestor(focus, GA_ROOT) == focus ? "GPUIView" : "AccessKitSubclassOfGPUIView";
  }
  if (ClassOf(focus) == L"BrowserUI") {
    return "AccessKitSubclassOfGPUIView";
  }
  if (BrowserIndex(focus) >= 0) {
    return "BrowserCoreNSWindow";
  }
  if ((IsChromium(focus) && GetParent(focus)) || ClassOf(focus) == L"Chrome_RenderWidgetHostHWND") {
    return "RenderWidgetHostViewCocoa";
  }
  if (IsChromium(focus)) {
    return "BridgedContentView";
  }
  return Utf8(ClassOf(focus));
}

std::string Marked() {
  HWND focus = GetFocus();
  size_t start = 0, length = 0;
  if (!focus || !IsGpui(focus) || !browser_drive_marked(focus, &start, &length)) {
    return "none";
  }
  return std::to_string(start) + "," + std::to_string(length);
}

void ReportDone(long number) {
  HWND key = GetActiveWindow();
  DWORD process = 0;
  GetWindowThreadProcessId(GetForegroundWindow(), &process);
  const std::string key_name = KeyName(key);
  const std::string focus_name = FocusName(GetFocus(), key);
  const bool active = process == GetCurrentProcessId();
  const std::string marked = Marked();
  fprintf(stderr, "browser: drive %ld done, key %s, focus %s, active %d, marked %s\n", number,
          key_name.c_str(), focus_name.c_str(), active, marked.c_str());
  StepEvent(number, "step.done",
            {"key", key_name.c_str(), "focus", focus_name.c_str(), "active", active ? "1" : "0",
             "marked", marked.c_str()});
}

bool g_ime_on = false;
std::optional<std::string> g_composition;

bool g_japanese = false;
bool g_korean = false;
constexpr UINT kImeHangul = VK_HANGUL;
constexpr UINT kImeHiragana = 0xF2;
constexpr UINT kImeOnOff = VK_KANJI;

HKL LanguageLayout(WORD language) {
  HKL layouts[32];
  const int count = GetKeyboardLayoutList(32, layouts);
  for (int i = 0; i < count; ++i) {
    if (LOWORD(reinterpret_cast<UINT_PTR>(layouts[i])) == language) {
      return layouts[i];
    }
  }
  return nullptr;
}

HKL JapaneseLayout() {
  return LanguageLayout(0x0411);
}

void SendVirtualKey(UINT vk) {
  INPUT inputs[2]{};
  inputs[0].type = inputs[1].type = INPUT_KEYBOARD;
  inputs[0].ki.wVk = inputs[1].ki.wVk = static_cast<WORD>(vk);
  inputs[1].ki.dwFlags = KEYEVENTF_KEYUP;
  SendInput(2, inputs, sizeof inputs[0]);
}

void AwaitKeyTitle(const std::string& text, int tries) {
  wchar_t title[512] = L"";
  GetWindowTextW(GetActiveWindow(), title, 512);
  const std::string shown = Utf8(title);
  if (text.empty() || shown.find(text) != std::string::npos) {
    fprintf(stderr, "browser: key window titled %s\n", shown.c_str());
  } else if (tries == 0) {
    fprintf(stderr, "browser: no key window titled %s, the key window titled %s\n", text.c_str(),
            shown.c_str());
  } else {
    g_steps.push_front({[text, tries] { AwaitKeyTitle(text, tries - 1); }});
    g_steps.push_front({[] {}, 100});
  }
}

void WaitForKeys(int tries) {
  if (tries > 0 && HIWORD(GetQueueStatus(QS_KEY))) {
    g_steps.push_front({[tries] { WaitForKeys(tries - 1); }, 16});
  }
}

bool AddSentKey(UINT vk) {
  g_steps.push_back({[vk] {
    DWORD process = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &process);
    if (process != GetCurrentProcessId()) {
      fprintf(stderr, "browser: drive: the IME's key went to another app's window\n");
      return;
    }
    SendVirtualKey(vk);
  }, 30});
  g_steps.push_back({[] { WaitForKeys(100); }, 16});
  g_steps.push_back({[] {}, 150});
  return true;
}

int AddImeKey(const std::string& key, int modifiers) {
  const bool letter = key.size() == 1 && key[0] >= 'a' && key[0] <= 'z';
  if ((g_japanese || g_korean) && !((modifiers | g_flags) & (kCtrl | kAlt))) {
    int held = modifiers;
    const UINT vk = VirtualKey(key, &held);
    return vk && !held && AddSentKey(vk) ? 1 : 0;
  }
  if (!g_ime_on || ((modifiers | g_flags) & (kCtrl | kAlt)) || !(g_composition || letter)) {
    return 0;
  }
  HWND focus = GetFocus();
  if (!focus || !IsGpui(focus)) {
    return -1;
  }
  const std::string composed = g_composition.value_or("");
  if (key == "return") {
    g_composition.reset();
    g_steps.push_back({[=] { browser_drive_commit(focus, composed.c_str()); }});
  } else if (key == "escape") {
    g_composition.reset();
    g_steps.push_back({[=] { browser_drive_compose(focus, "", 0, 0, false); }});
  } else if (key == "space") {
    const std::string converted = "\xE6\x97\xA5\xE6\x9C\xAC\xE8\xAA\x9E";
    g_composition = converted;
    g_steps.push_back({[=] { browser_drive_compose(focus, converted.c_str(), 0, 3, true); }});
  } else if (letter) {
    const std::string text = composed + key;
    g_composition = text;
    g_steps.push_back(
        {[=] { browser_drive_compose(focus, text.c_str(), text.size(), text.size(), true); }});
  }
  return 1;
}

HWND PictureInPicture() {
  for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
    if (Ours(top) && IsWindowVisible(top) && !GetWindow(top, GW_OWNER) &&
        (GetWindowLongPtrW(top, GWL_EXSTYLE) & WS_EX_TOPMOST) && BrowserIndex(top) < 0 &&
        ClassOf(top).rfind(L"Chrome_WidgetWin", 0) == 0) {
      return top;
    }
  }
  return nullptr;
}

const char* HitName(LRESULT hit) {
  switch (hit) {
    case HTCAPTION: return "caption";
    case HTCLIENT: return "client";
    case HTLEFT: return "left";
    case HTRIGHT: return "right";
    case HTTOP: return "top";
    case HTBOTTOM: return "bottom";
    case HTTOPLEFT: return "topleft";
    case HTTOPRIGHT: return "topright";
    case HTBOTTOMLEFT: return "bottomleft";
    case HTBOTTOMRIGHT: return "bottomright";
    case HTCLOSE: return "close";
    case HTNOWHERE: return "nowhere";
    default: return "other";
  }
}

bool Unsupported(const std::string& action) {
  fprintf(stderr, "browser: drive: unsupported %s\n", action.c_str());
  return false;
}

IDataObject* g_drag = nullptr;
HWND g_drag_view = nullptr;
IDropTarget* g_drag_target = nullptr;

IDataObject* DragData(const std::string& kind, const std::string& value) {
  if (kind != "file" && kind != "url" && kind != "text" && kind != "tab") {
    return nullptr;
  }
  IDataObject* data = nullptr;
  if (FAILED(SHCreateDataObject(nullptr, 0, nullptr, nullptr, IID_PPV_ARGS(&data)))) {
    return nullptr;
  }
  const auto put = [data](UINT format, const void* bytes, size_t size) {
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, size);
    memcpy(GlobalLock(memory), bytes, size);
    GlobalUnlock(memory);
    FORMATETC wanted{static_cast<CLIPFORMAT>(format), nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    STGMEDIUM medium{};
    medium.tymed = TYMED_HGLOBAL;
    medium.hGlobal = memory;
    if (FAILED(data->SetData(&wanted, &medium, TRUE))) {
      GlobalFree(memory);
    }
  };
  const std::wstring wide = Wide(value);
  const size_t size = (wide.size() + 1) * sizeof(wchar_t);
  if (kind == "tab") {
    const std::wstring tab = std::to_wstring(GetCurrentProcessId()) + L" " + wide;
    put(RegisterClipboardFormatW(L"dev.ilo.browser.tab"), tab.c_str(),
        (tab.size() + 1) * sizeof(wchar_t));
    return data;
  }
  if (kind == "file") {
    std::vector<BYTE> files(sizeof(DROPFILES) + size + sizeof(wchar_t), 0);
    auto* header = reinterpret_cast<DROPFILES*>(files.data());
    header->pFiles = sizeof(DROPFILES);
    header->fWide = TRUE;
    memcpy(files.data() + sizeof(DROPFILES), wide.c_str(), size);
    put(CF_HDROP, files.data(), files.size());
  } else {
    if (kind == "url") {
      put(RegisterClipboardFormatW(CFSTR_INETURLW), wide.c_str(), size);
    }
    put(CF_UNICODETEXT, wide.c_str(), size);
  }
  return data;
}

void EndDrag() {
  if (g_drag) {
    g_drag->Release();
  }
  g_drag = nullptr;
  g_drag_view = nullptr;
  g_drag_target = nullptr;
}

bool DragOver(double x, double y, std::istringstream& words, bool* taken) {
  if (!g_drag) {
    std::string kind, value;
    words >> kind;
    std::getline(words >> std::ws, value);
    g_drag = DragData(kind, value);
    if (!g_drag) {
      return false;
    }
  }
  Target target;
  if (!TargetAt(x, y, &target)) {
    return false;
  }
  HWND view = nullptr;
  IDropTarget* drop = nullptr;
  for (HWND hwnd = target.hwnd; hwnd && !view;
       hwnd = (GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_CHILD) ? GetParent(hwnd) : nullptr) {
    drop = static_cast<IDropTarget*>(host_drop_target(hwnd));
    if (drop || GetPropW(hwnd, L"OleDropTargetInterface")) {
      view = hwnd;
    }
  }
  if (view && !drop && IsChromium(view)) {
    drop = static_cast<IDropTarget*>(GetPropW(view, L"OleDropTargetInterface"));
  }
  if (view && !drop) {
    fprintf(stderr, "browser: drive: unsupported drag over %s\n", Utf8(ClassOf(view)).c_str());
    return false;
  }
  const POINTL at{target.screen.x, target.screen.y};
  DWORD effect = DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE;
  if (view != g_drag_view) {
    if (g_drag_target) {
      g_drag_target->DragLeave();
    }
    g_drag_view = view;
    g_drag_target = drop;
    if (drop) {
      drop->DragEnter(g_drag, MK_LBUTTON, at, &effect);
    }
  } else if (drop) {
    drop->DragOver(MK_LBUTTON, at, &effect);
  }
  *taken = drop && effect != DROPEFFECT_NONE;
  fprintf(stderr, "browser: drag over %s %s\n",
          !view              ? "nothing"
          : IsChromium(view) ? "WebContentsViewCocoa"
                             : "HostUIView",
          *taken ? "taken" : "refused");
  return true;
}

struct AppDrag {
  bool held = true;
  bool taken = false;
  DWORD effect = DROPEFFECT_NONE;
  POINT at{};
};
AppDrag* g_app_drag = nullptr;

bool AppDragTo(double x, double y) {
  if (!g_app_drag || !g_app_drag->held) {
    return false;
  }
  std::istringstream none;
  if (!DragOver(x, y, none, &g_app_drag->taken)) {
    g_app_drag->taken = false;
    if (g_drag_target) {
      g_drag_target->DragLeave();
    }
    g_drag_view = nullptr;
    g_drag_target = nullptr;
  }
  return true;
}

bool AppDragLetGo(double x, double y, int modifiers) {
  if (!g_app_drag || !g_app_drag->held) {
    return false;
  }
  AppDragTo(x, y);
  g_app_drag->at = OnScreen(Driven(), x, y);
  if (g_app_drag->taken) {
    DWORD effect = DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE;
    g_drag_target->Drop(g_drag, MK_LBUTTON, {g_app_drag->at.x, g_app_drag->at.y}, &effect);
    g_app_drag->effect = effect;
  } else if (g_drag_target) {
    g_drag_target->DragLeave();
  }
  fprintf(stderr, "browser: drive: the app's drag let go, effect %lu\n", g_app_drag->effect);
  EndDrag();
  HoldKeys(modifiers, 0);
  g_app_drag->held = false;
  if (g_real) {
    g_button_keys = 0;
    RealPointerTo(g_app_drag->at);
    RealPointer(MOUSEEVENTF_LEFTUP);
  }
  return true;
}

HRESULT DriveDrag(IDataObject* data, DWORD, DWORD* effect, POINT* at) {
  if (g_drag_target) {
    g_drag_target->DragLeave();
  }
  EndDrag();
  ReleaseCapture();
  data->AddRef();
  g_drag = data;
  AppDrag drag;
  g_app_drag = &drag;
  fprintf(stderr, "browser: drive: holds the app's drag\n");
  MSG message;
  while (drag.held) {
    const BOOL got = GetMessageW(&message, nullptr, 0, 0);
    if (got <= 0) {
      if (got == 0) {
        PostQuitMessage(static_cast<int>(message.wParam));
      }
      if (g_drag_target) {
        g_drag_target->DragLeave();
      }
      EndDrag();
      break;
    }
    TranslateMessage(&message);
    DispatchMessageW(&message);
  }
  g_app_drag = nullptr;
  *effect = drag.effect;
  *at = drag.at;
  return drag.held ? DRAGDROP_S_CANCEL : DRAGDROP_S_DROP;
}

bool Run(const std::string& line) {
  if (const int ui2 = browser_drive_ui2(line.c_str())) {
    return ui2 > 0;
  }
  std::istringstream words(line);
  std::string action;
  words >> action;
  const std::string rest =
      line.size() > action.size() ? line.substr(action.size() + 1) : std::string();
  const bool click = action == "click" || action == "clickkey";
  static const char* const kInput[] = {
      "click",      "rightclick",    "middleclick",    "doubleclick", "clickkey",
      "sideclick",  "rightclickkey", "doubleclickkey", "drag",        "dragover",
      "dragdrop",   "dragleave",     "press",          "dragto",      "release",
      "rightpress", "rightdragto",   "rightrelease",   "move",        "scroll",
      "swipe",      "wheel",         "keydown",        "keyup",       "type",
      "ime",        "insert",        "choose",         "dismiss",     "savepanel",
      "realkey"};
  for (const char* input : kInput) {
    if (action == input) {
      g_steps.push_back({[click] {
        if (!(click && g_walk_ctrl)) {
          LetGoKeyCtrl();
        }
      }});
      break;
    }
  }
  if (action == "pageswipe" || action == "display" || action == "hide" || action == "backdrop" ||
      action == "openmenu") {
    return Unsupported(action);
  }
  if (action == "fullscreen") {
    const bc_id window = host_browser_window_id(g_driven);
    if (!window) {
      return false;
    }
    bc_window_toggle_full_screen(window);
    return true;
  }
  if (action == "dragover" || action == "dragdrop") {
    double x, y;
    bool taken = false;
    if (!(words >> x >> y) || !DragOver(x, y, words, &taken)) {
      return false;
    }
    if (action == "dragdrop") {
      bool dropped = false;
      if (taken) {
        Target target;
        TargetAt(x, y, &target);
        DWORD effect = DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE;
        g_drag_target->Drop(g_drag, MK_LBUTTON, {target.screen.x, target.screen.y}, &effect);
        dropped = effect != DROPEFFECT_NONE;
      } else if (g_drag_target) {
        g_drag_target->DragLeave();
      }
      fprintf(stderr, "browser: drag %s\n", dropped ? "dropped" : "refused");
      EndDrag();
    }
    return true;
  }
  if (action == "tabpicture") {
    double x, y, width, height;
    std::string path;
    if (!(words >> x >> y >> width >> height) || !std::getline(words >> std::ws, path)) {
      return false;
    }
    Target target;
    long wide = 0, high = 0;
    if (!TargetAt(x + 1, y + 1, &target) ||
        !host_drive_window_part(target.hwnd, x, y, width, height, path.c_str(), &wide, &high)) {
      return false;
    }
    fprintf(stderr, "browser: tab picture %ldx%ld\n", wide, high);
    return true;
  }
  if (action == "dragleave") {
    if (g_drag_target) {
      g_drag_target->DragLeave();
    }
    EndDrag();
    return true;
  }
  if (action == "window") {
    size_t number;
    if (!(words >> number) || number == 0 || !Browser(number - 1)) {
      return false;
    }
    std::string behind;
    if (words >> behind && behind != "behind") {
      return false;
    }
    g_driven = number - 1;
    fprintf(stderr, "browser: drive window %zu%s\n", number, behind.empty() ? "" : " behind");
    if (!behind.empty()) {
      return true;
    }
    HWND root = Driven();
    const bool on_top = GetWindowLongPtrW(root, GWL_EXSTYLE) & WS_EX_TOPMOST;
    for (size_t index = 0; index < 64 && !on_top; index++) {
      HWND other = Browser(index);
      const bool topmost = other && (GetWindowLongPtrW(other, GWL_EXSTYLE) & WS_EX_TOPMOST);
      if (other && other != root && !topmost) {
        SetWindowPos(other, root, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
      }
    }
    SetActiveWindow(root);
    return true;
  }
  if (action == "minimize") {
    HWND root = static_cast<HWND>(host_browser_window(g_driven));
    if (!root) {
      for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
        if (Ours(top) && IsIconic(top) && FindWindowExW(top, nullptr, L"BrowserUI", nullptr)) {
          root = top;
          break;
        }
      }
    }
    if (!root) {
      return false;
    }
    ShowWindow(root, IsIconic(root) ? SW_SHOWNOACTIVATE : SW_SHOWMINNOACTIVE);
    return true;
  }
  if (action == "realkey") {
    if (!OwnDesktop()) {
      fprintf(stderr, "browser: drive: realkey refused, the desktop isn't the check's own\n");
      return false;
    }
    std::string key;
    words >> key;
    int typed = 0;
    const UINT vk = VirtualKey(key, &typed);
    if (!vk || typed) {
      return false;
    }
    std::vector<WORD> keys;
    std::string word;
    while (words >> word) {
      const WORD modifier = word == "win"     ? VK_LWIN
                            : word == "ctrl"  ? VK_CONTROL
                            : word == "shift" ? VK_SHIFT
                            : word == "alt"   ? VK_MENU
                                              : 0;
      if (!modifier) {
        return false;
      }
      keys.push_back(modifier);
    }
    keys.push_back(static_cast<WORD>(vk));
    const auto send = [](WORD vk, bool up) {
      INPUT input{};
      input.type = INPUT_KEYBOARD;
      input.ki.wVk = vk;
      input.ki.dwFlags =
          (up ? KEYEVENTF_KEYUP : 0) | (vk == VK_LWIN || Extended(vk) ? KEYEVENTF_EXTENDEDKEY : 0);
      SendInput(1, &input, sizeof input);
    };
    for (size_t at = 0; at < keys.size(); ++at) {
      const WORD down = keys[at];
      g_steps.push_back({[send, down] { send(down, false); }, at + 1 < keys.size() ? 15u : 80u});
    }
    for (auto up = keys.rbegin(); up != keys.rend(); ++up) {
      const WORD each = *up;
      g_steps.push_back({[send, each] { send(each, true); }, 15});
    }
    g_steps.push_back({[] {
      const HWND front = GetForegroundWindow();
      const HWND driven = Driven();
      fprintf(stderr, "browser: drive: after realkey, %s in front, the driven window %s\n",
              front ? Utf8(ClassOf(front)).c_str() : "nothing",
              !driven                ? "gone"
              : IsIconic(driven)     ? "minimized"
              : IsWindowVisible(driven) ? "shown"
                                        : "hidden");
    }});
    return true;
  }
  if (action == "pip") {
    HWND pip = PictureInPicture();
    if (!pip) {
      fprintf(stderr, "browser: pip none\n");
      return true;
    }
    RECT rect;
    GetWindowRect(pip, &rect);
    const double scale = Scale(pip);
    std::string step;
    words >> step;
    if (step.empty()) {
      fprintf(stderr, "browser: pip at %.0f %.0f %.0f %.0f\n", rect.left / scale, rect.top / scale,
              (rect.right - rect.left) / scale, (rect.bottom - rect.top) / scale);
      return true;
    }
    double x, y;
    const bool hold = step == "press" || step == "dragto" || step == "release";
    if ((step != "hit" && step != "doubleclick" && step != "wheel" && !hold) ||
        !(words >> x >> y) || (hold && !g_real)) {
      return false;
    }
    static RECT pressed;
    if (step == "press") {
      pressed = rect;
    }
    const RECT& from = hold ? pressed : rect;
    const LONG at_x = from.left + std::lround(x * scale);
    const LONG at_y = from.top + std::lround(y * scale);
    if (hold) {
      const Target target = At(pip, POINT{at_x, at_y});
      if (step == "press") {
        AddPress(target, MK_LBUTTON, 0);
      } else if (step == "dragto") {
        g_steps.push_back({[=] { Move(target, 0, MK_LBUTTON); }});
      } else {
        g_steps.push_back({[=] { Release(target, MK_LBUTTON, 0); }});
      }
      return true;
    }
    if (step == "doubleclick") {
      AddClick(At(pip, POINT{at_x, at_y}), MK_LBUTTON, 0, true);
      return true;
    }
    if (step == "wheel") {
      int notches;
      if (!(words >> notches) || !notches) {
        return false;
      }
      const int modifiers = PointerModifiers(words);
      const int along = notches > 0 ? -WHEEL_DELTA : WHEEL_DELTA;
      const auto aim = [pip, x, y, scale] {
        RECT now;
        GetWindowRect(pip, &now);
        return At(pip, POINT{now.left + std::lround(x * scale), now.top + std::lround(y * scale)});
      };
      for (int notch = 0; notch < std::abs(notches); notch++) {
        g_steps.push_back({[=] { Move(aim(), modifiers, 0); }});
        g_steps.push_back({[=] {
          HoldKeys(modifiers);
          if (g_real) {
            RealPointer(MOUSEEVENTF_WHEEL, static_cast<DWORD>(along));
            return;
          }
          const Target target = aim();
          PostMessageW(target.hwnd, WM_MOUSEWHEEL, MAKEWPARAM(MouseKeys(modifiers, 0), along),
                       MAKELPARAM(target.screen.x, target.screen.y));
        }});
      }
      g_steps.push_back({[] { HoldKeys(0); }});
      return true;
    }
    const LRESULT hit = SendMessageW(pip, WM_NCHITTEST, 0, MAKELPARAM(at_x, at_y));
    fprintf(stderr, "browser: pip hit %s\n", HitName(hit));
    return true;
  }
  if (action == "overlays") {
    std::string shown;
    for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
      if (Ours(top) && GetWindow(top, GW_OWNER) && IsWindowVisible(top)) {
        RECT rect;
        GetWindowRect(top, &rect);
        const double scale = Scale(top);
        char text[160];
        snprintf(text, sizeof text, "%s%s %.0fx%.0f at %.0f,%.0f", shown.empty() ? "" : ", ",
                 Utf8(ClassOf(top)).c_str(), (rect.right - rect.left) / scale,
                 (rect.bottom - rect.top) / scale, rect.left / scale, rect.top / scale);
        shown += text;
      }
    }
    fprintf(stderr, "browser: overlays shown %s\n", shown.empty() ? "none" : shown.c_str());
    return true;
  }
  if (action == "lives") {
    std::string line;
    host_floating_lives(
        [](void* context, const char* name, void* hwnd_pointer, int life) {
          static const char* const kLives[] = {"hidden", "placed", "shown", "key", "hiding"};
          const HWND hwnd = static_cast<HWND>(hwnd_pointer);
          std::string& out = *static_cast<std::string*>(context);
          out += out.empty() ? "" : ", ";
          out += name ? name : "unnamed";
          out += " ";
          out += life >= 0 && life < static_cast<int>(std::size(kLives)) ? kLives[life] : "?";
          GUITHREADINFO thread{sizeof(GUITHREADINFO)};
          GetGUIThreadInfo(GetWindowThreadProcessId(hwnd, nullptr), &thread);
          out += IsWindowVisible(hwnd) ? " on screen" : "";
          out += thread.hwndActive == hwnd ? " active" : "";
          out += thread.hwndFocus == hwnd ? " focus" : "";
          out += thread.hwndCapture == hwnd ? " capture" : "";
          HWND owner = GetWindow(hwnd, GW_OWNER);
          const UINT dpi = GetDpiForWindow(hwnd), over = owner ? GetDpiForWindow(owner) : dpi;
          if (dpi != over) {
            out += " dpi " + std::to_string(dpi) + " over " + std::to_string(over);
          }
        },
        &line);
    fprintf(stderr, "browser: lives %s\n", line.empty() ? "none" : line.c_str());
    return true;
  }
  if (action == "dpis") {
    std::string line = "system " + std::to_string(GetDpiForSystem()) + ", window " +
                       std::to_string(GetDpiForWindow(Driven()));
    for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
      if (const char* name = Ours(top) ? host_floating_name(top) : nullptr) {
        line += std::string(", ") + name + " " + std::to_string(GetDpiForWindow(top));
      }
    }
    fprintf(stderr, "browser: dpis %s\n", line.c_str());
    return true;
  }
  if (action == "peek") {
    HWND root = Driven();
    for (HWND child = root ? GetWindow(root, GW_CHILD) : nullptr; child;
         child = GetWindow(child, GW_HWNDNEXT)) {
      if (IsWindowVisible(child) && IsChromium(child)) {
        RECT rect;
        GetWindowRect(child, &rect);
        MapWindowPoints(HWND_DESKTOP, root, reinterpret_cast<POINT*>(&rect), 2);
        fprintf(stderr, "browser: peek page %ld %ld %ld %ld\n", rect.left, rect.top,
                rect.right - rect.left, rect.bottom - rect.top);
        return true;
      }
    }
    fprintf(stderr, "browser: peek page none\n");
    return true;
  }
  if (action == "stack") {
    HWND root = Driven();
    if (!root) {
      return false;
    }
    RECT over;
    GetWindowRect(root, &over);
    std::string stack;
    for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
      RECT rect, both;
      DWORD cloaked = 0;
      DwmGetWindowAttribute(top, DWMWA_CLOAKED, &cloaked, sizeof cloaked);
      if (top != root && (!IsWindowVisible(top) || cloaked || !GetWindowRect(top, &rect) ||
                          !IntersectRect(&both, &rect, &over))) {
        continue;
      }
      std::string name;
      if (top == root) {
        name = "driven";
      } else if (!Ours(top)) {
        wchar_t title[128] = L"";
        InternalGetWindowText(top, title, static_cast<int>(std::size(title)));
        name = "other " + Utf8(title);
      } else if (const char* floating = host_floating_name(top)) {
        name = floating;
      } else {
        name = Describe(top);
      }
      stack += (stack.empty() ? "" : ", ") + name;
      if (top == root) {
        break;
      }
    }
    fprintf(stderr, "browser: stack %s\n", stack.c_str());
    return true;
  }
  if (action == "reshow") {
    std::vector<HWND> hidden;
    for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
      if (Ours(top) && IsGpui(top) && GetWindow(top, GW_OWNER) && !IsWindowVisible(top)) {
        hidden.push_back(top);
      }
    }
    for (HWND hwnd : hidden) {
      ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    fprintf(stderr, "browser: reshown %zu\n", hidden.size());
    return true;
  }
  if (!Driven()) {
    return false;
  }
  if (action == "maximize") {
    HWND root = Driven();
    g_steps.push_back({[root] {
      PostMessageW(root, WM_SYSCOMMAND, IsZoomed(root) ? SC_RESTORE : SC_MAXIMIZE, 0);
    }});
    return true;
  }
  if (action == "placement") {
    HWND root = Driven();
    WINDOWPLACEMENT placement{sizeof placement};
    if (!root || !GetWindowPlacement(root, &placement)) {
      return false;
    }
    MONITORINFO monitor{sizeof monitor};
    GetMonitorInfoW(MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST), &monitor);
    RECT normal = placement.rcNormalPosition;
    OffsetRect(&normal, monitor.rcWork.left - monitor.rcMonitor.left,
               monitor.rcWork.top - monitor.rcMonitor.top);
    const char* state = placement.showCmd == SW_SHOWMAXIMIZED   ? "maximized"
                        : placement.showCmd == SW_SHOWMINIMIZED ? "minimized"
                                                                : "normal";
    const double scale = Scale(root);
    fprintf(stderr, "browser: placement %s %.0f %.0f %.0f %.0f\n", state, normal.left / scale,
            normal.top / scale, (normal.right - normal.left) / scale,
            (normal.bottom - normal.top) / scale);
    return true;
  }
  if (action == "click" || action == "rightclick" || action == "middleclick" ||
      action == "doubleclick" || action == "clickkey" || action == "rightclickkey" ||
      action == "doubleclickkey") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    Target target;
    const bool in_key = action.size() > 3 && action.compare(action.size() - 3, 3, "key") == 0;
    if (!(in_key ? TargetInKey(x, y, &target) : TargetAt(x, y, &target))) {
      return false;
    }
    const UINT button = action.rfind("right", 0) == 0    ? MK_RBUTTON
                        : action.rfind("middle", 0) == 0 ? MK_MBUTTON
                                                         : MK_LBUTTON;
    AddClick(target, button, in_key ? 0 : PointerModifiers(words),
             action.rfind("double", 0) == 0);
    return true;
  }
  if (action == "sideclick") {
    double x, y;
    std::string way;
    Target target;
    if (!(words >> x >> y >> way) || (way != "back" && way != "forward") ||
        !TargetAt(x, y, &target)) {
      return false;
    }
    AddClick(target, way == "back" ? MK_XBUTTON1 : MK_XBUTTON2, 0, false);
    return true;
  }
  if (action == "drag") {
    double x, y, x2, y2;
    Target from;
    if (!(words >> x >> y >> x2 >> y2) || !TargetAt(x, y, &from)) {
      return false;
    }
    const Target to = At(from.hwnd, OnScreen(Driven(), x2, y2));
    AddPress(from, MK_LBUTTON, 0);
    g_steps.push_back({[=] { Move(to, 0, MK_LBUTTON); }});
    g_steps.push_back({[=] { Release(to, MK_LBUTTON, 0); }});
    return true;
  }
  if (action == "dragkey") {
    double x, y, x2, y2;
    Target from;
    if (!(words >> x >> y >> x2 >> y2) || !TargetInKey(x, y, &from)) {
      return false;
    }
    HWND key = GetActiveWindow();
    const Target half = At(from.hwnd, InKey(key, (x + x2) / 2, (y + y2) / 2));
    const Target to = At(from.hwnd, InKey(key, x2, y2));
    AddPress(from, MK_LBUTTON, 0);
    g_steps.push_back({[=] { Move(half, 0, MK_LBUTTON); }});
    g_steps.push_back({[=] { Move(to, 0, MK_LBUTTON); }});
    g_steps.push_back({[=] { Release(to, MK_LBUTTON, 0); }});
    return true;
  }
  if (action == "press" || action == "dragto" || action == "release" || action == "rightpress" ||
      action == "rightdragto" || action == "rightrelease") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    const bool right = action.rfind("right", 0) == 0;
    const std::string step = right ? action.substr(5) : action;
    const UINT button = right ? MK_RBUTTON : MK_LBUTTON;
    const int keys = PointerModifiers(words);
    if (step == "press") {
      Target target;
      if (!TargetAt(x, y, &target)) {
        return false;
      }
      g_pressed = target.hwnd;
      AddPress(target, button, keys);
      return true;
    }
    Target target;
    if (g_pressed && IsWindow(g_pressed)) {
      target = At(g_pressed, OnScreen(Driven(), x, y));
    } else if (!TargetAt(x, y, &target)) {
      return false;
    }
    if (step == "dragto") {
      g_steps.push_back({[=] {
        if (!AppDragTo(x, y)) {
          Move(target, keys, button);
        }
      }});
    } else {
      g_pressed = nullptr;
      g_steps.push_back({[=] {
        if (!AppDragLetGo(x, y, keys)) {
          Release(target, button, keys);
        }
      }});
    }
    return true;
  }
  if (action == "move") {
    double x, y;
    Target target;
    if (!(words >> x >> y) || !TargetAt(x, y, &target)) {
      return false;
    }
    g_steps.push_back({[=] { Move(target, 0, 0); }});
    return true;
  }
  if (action == "scroll" || action == "scrollkey" || action == "swipe" || action == "wheel") {
    double x, y, dx = 0, dy = 0;
    int count = 1, pause = 0;
    if (!(words >> x >> y)) {
      return false;
    }
    const bool in_key = action == "scrollkey";
    if ((action == "scroll" || in_key) && !(words >> dy >> count)) {
      return false;
    }
    if (action == "swipe" && !(words >> dx >> dy >> count)) {
      return false;
    }
    if (action == "swipe") {
      words >> pause;
    }
    if (action == "wheel" && !(words >> dx)) {
      return false;
    }
    Target target;
    if (count < 1 || !(in_key ? TargetInKey(x, y, &target) : TargetAt(x, y, &target))) {
      return false;
    }
    if (g_real && action != "wheel") {
      g_steps.push_back({[] {
        if (!OursInFront()) {
          BringInFront();
        }
      }});
    }
    if (action == "swipe" && IsGpui(target.hwnd)) {
      const float at_x = static_cast<float>(target.client.x);
      const float at_y = static_cast<float>(target.client.y);
      const float across = static_cast<float>(dx);
      const float along = static_cast<float>(dy);
      g_steps.push_back({[=] { Move(target, 0, 0); }});
      for (int event = 0; event < count; event++) {
        g_steps.push_back(
            {[=] {
               HoldKeys(0);
               browser_drive_fingers(target.hwnd, at_x, at_y, across, along, event == 0 ? 0 : 1);
             },
             event + 1 < count ? 8u : static_cast<UINT>(pause > 0 ? pause : 0)});
      }
      g_steps.push_back({[=] { browser_drive_fingers(target.hwnd, at_x, at_y, 0, 0, 2); }});
      return true;
    }
    const int across = action == "wheel" ? static_cast<int>(-dx * WHEEL_DELTA)
                                         : static_cast<int>(std::lround(-dx * 1.2));
    const int along = static_cast<int>(std::lround(-dy * 1.2));
    g_steps.push_back({[=] { Move(target, 0, 0); }});
    for (int event = 0; event < count; event++) {
      g_steps.push_back(
          {[=] {
             HoldKeys(0);
             if (g_real && action == "wheel") {
               if (along) {
                 RealPointer(MOUSEEVENTF_WHEEL, static_cast<DWORD>(along));
               }
               if (across) {
                 RealPointer(MOUSEEVENTF_HWHEEL, static_cast<DWORD>(across));
               }
               return;
             }
             const LPARAM at = MAKELPARAM(target.screen.x, target.screen.y);
             if (host_drive_pointer(WM_MOUSEWHEEL, target.screen.x, target.screen.y)) {
               return;
             }
             if (along) {
               PostMessageW(target.hwnd, WM_MOUSEWHEEL, MAKEWPARAM(MouseKeys(0, 0), along), at);
             }
             if (across) {
               PostMessageW(target.hwnd, WM_MOUSEHWHEEL, MAKEWPARAM(MouseKeys(0, 0), across), at);
             }
           },
           action == "wheel" ? 0u : 8u});
    }
    if (pause > 0) {
      g_steps.push_back({[] {}, static_cast<UINT>(pause)});
    }
    return true;
  }
  if (action == "resize") {
    double width, height;
    return words >> width >> height && ResizeContent(Driven(), width, height);
  }
  if (action == "resizekey") {
    double width, height;
    return words >> width >> height && ResizeContent(GetActiveWindow(), width, height);
  }
  if (action == "place") {
    double x, y, width, height;
    return words >> x >> y >> width >> height && PlaceFrame(x, y, width, height);
  }
  if (action == "order") {
    std::string order;
    for (HWND top = GetTopWindow(nullptr); top; top = GetWindow(top, GW_HWNDNEXT)) {
      const long index = IsWindowVisible(top) ? BrowserIndex(top) : -1;
      if (index < 0) {
        continue;
      }
      const std::string name = "window " + std::to_string(index + 1);
      order += " " + name;
      LogFrame(name.c_str(), top);
    }
    const long key = BrowserIndex(GetActiveWindow());
    fprintf(stderr, "browser: order%s, key %s\n", order.c_str(),
            key < 0 ? "none" : ("window " + std::to_string(key + 1)).c_str());
    return true;
  }
  if (action == "layout") {
    LogLayout(Driven());
    return true;
  }
  if (action == "dpi") {
    int percent = 0;
    if (!(words >> percent) || percent < 100 || percent > 500) {
      return false;
    }
    std::string name;
    std::getline(words >> std::ws, name);
    g_steps.push_back({[percent, name] {
      HWND root = Driven();
      if (!name.empty()) {
        root = nullptr;
        for (HWND top = GetTopWindow(nullptr); top && !root; top = GetWindow(top, GW_HWNDNEXT)) {
          const char* floating = Ours(top) ? host_floating_name(top) : nullptr;
          root = floating && name == floating ? top : nullptr;
        }
        if (!root) {
          fprintf(stderr, "browser: dpi found no %s\n", name.c_str());
          return;
        }
      }
      RECT rect{};
      GetWindowRect(root, &rect);
      const WORD dpi = static_cast<WORD>(MulDiv(USER_DEFAULT_SCREEN_DPI, percent, 100));
      SendMessageW(root, WM_DPICHANGED, MAKEWPARAM(dpi, dpi), reinterpret_cast<LPARAM>(&rect));
      if (!name.empty()) {
        fprintf(stderr, "browser: dpi %d told %s\n", dpi, name.c_str());
      }
    }, 300});
    return true;
  }
  if (action == "pasteboard") {
    std::wstring text;
    if (OpenClipboard(nullptr)) {
      if (HANDLE data = GetClipboardData(CF_UNICODETEXT)) {
        if (const auto* wide = static_cast<const wchar_t*>(GlobalLock(data))) {
          text = wide;
          GlobalUnlock(data);
        }
      }
      CloseClipboard();
    }
    fprintf(stderr, "browser: pasteboard text %s\n", Utf8(text).c_str());
    return true;
  }
  if (action == "statusitem") {
    if (rest == "click") {
      return host_drive_little_tray_click();
    }
    RECT icon{}, area{};
    if (rest == "place") {
      if (!host_drive_little_tray_place(&icon, &area)) {
        fprintf(stderr, "browser: status item placed nowhere\n");
      } else {
        fprintf(stderr, "browser: status item at %ld %ld %ld %ld in area %ld %ld %ld %ld\n",
                icon.left, icon.top, icon.right, icon.bottom, area.left, area.top, area.right,
                area.bottom);
      }
      return true;
    }
    fprintf(stderr, "browser: status item %s\n", host_drive_little_tray() ? "shown" : "none");
    return true;
  }
  if (action == "title") {
    AwaitKeyTitle(rest, 100);
    return true;
  }
  if (action == "front") {
    HWND first = nullptr;
    for (HWND top = GetTopWindow(nullptr); top && !first; top = GetWindow(top, GW_HWNDNEXT)) {
      const bool listed = !GetWindow(top, GW_OWNER) ||
                          (GetWindowLongPtrW(top, GWL_EXSTYLE) & WS_EX_APPWINDOW);
      first = Ours(top) && IsWindowVisible(top) && listed ? top : nullptr;
    }
    const std::string key = Describe(GetActiveWindow());
    fprintf(stderr, "browser: front %s, main %s, key %s, ax focused %s, ax main %s\n",
            Describe(first).c_str(), key.c_str(), key.c_str(), key.c_str(), key.c_str());
    return true;
  }
  if (action == "menu" || action == "menubar") {
    HWND ui_view = FindWindowExW(BrowserWindow(), nullptr, L"BrowserUI", nullptr);
    return g_menus && ui_view && g_menus(ui_view, rest.c_str(), action == "menubar");
  }
  if (action == "choose") {
    return host_menu_window_choose(rest.c_str()) || (g_dialog && g_dialog(rest.c_str())) ||
           host_choose(rest.c_str());
  }
  if (action == "dismiss") {
    return host_menu_window_dismiss();
  }
  if (action == "savepanel") {
    fprintf(stderr, host_save_dialog_answer(rest.c_str()) ? "browser: save panel answered\n"
                                                          : "browser: no save panel\n");
    return true;
  }
  if (action == "agentspace") {
    std::string agent, name;
    if (!(words >> agent) || !std::getline(words >> std::ws, name) || name.empty()) {
      return false;
    }
    const bc_id space = bc_space_create_for_agent(name.c_str(), agent.c_str(), name.c_str(), 0);
    fprintf(stderr, "browser: made space %llu for agent %s\n", (unsigned long long)space,
            agent.c_str());
    return true;
  }
  if (action == "agentopen") {
    std::string agent, url;
    if (!(words >> agent >> url)) {
      return false;
    }
    const bc_id tab = bc_agent_open_tab(agent.c_str(), 0, url.c_str());
    if (!tab) {
      return false;
    }
    fprintf(stderr, "browser: agent %s opened %llu\n", agent.c_str(), (unsigned long long)tab);
    return true;
  }
  if (action == "agentnavigate") {
    std::string agent, url;
    bc_id tab;
    if (!(words >> agent >> tab >> url)) {
      return false;
    }
    const bool went = bc_agent_navigate(agent.c_str(), tab, url.c_str());
    fprintf(stderr, "browser: agent %s navigated %llu: %d\n", agent.c_str(),
            (unsigned long long)tab, went ? 1 : 0);
    return true;
  }
  if (action == "agentmayact") {
    std::string agent;
    bc_id tab;
    if (!(words >> agent >> tab)) {
      return false;
    }
    std::string what;
    if (!(words >> what)) {
      what = "navigate";
    }
    char reason[256];
    int failure = BC_AGENT_FAILURE_NONE;
    const bool may =
        bc_agent_may_act(agent.c_str(), tab, what.c_str(), reason, sizeof reason, &failure);
    fprintf(stderr, "browser: agent %s may act on %llu: %d\n", agent.c_str(),
            (unsigned long long)tab, may);
    if (!may) {
      fprintf(stderr, "browser: agent %s refused %llu: %s\n", agent.c_str(),
              (unsigned long long)tab, reason);
    }
    return true;
  }
  if (action == "agentrelease") {
    std::string agent;
    bc_id tab;
    if (!(words >> agent >> tab)) {
      return false;
    }
    const bool released = bc_agent_release_tab(agent.c_str(), tab);
    fprintf(stderr, "browser: agent %s released %llu: %d\n", agent.c_str(), (unsigned long long)tab,
            released);
    return true;
  }
  if (action == "agentdisconnect") {
    std::string agent;
    if (!(words >> agent)) {
      return false;
    }
    const size_t ended = bc_agent_disconnected(agent.c_str());
    fprintf(stderr, "browser: agent %s disconnected, %zu sessions ended\n", agent.c_str(), ended);
    return true;
  }
  if (action == "takeback") {
    bc_id tab;
    if (!(words >> tab)) {
      return false;
    }
    const bool took = bc_tab_take_back(tab);
    fprintf(stderr, "browser: took back %llu: %d\n", (unsigned long long)tab, took);
    return true;
  }
  if (action == "age") {
    double seconds;
    if (!(words >> seconds)) {
      return false;
    }
    bc_age_tabs_for_testing(seconds);
    return true;
  }
  if (action == "battery") {
    int percent;
    std::string power;
    if (!(words >> percent >> power) || (power != "plugged" && power != "unplugged")) {
      return false;
    }
    bc_battery_for_testing(percent, power == "plugged");
    return true;
  }
  if (action == "pair") {
    bc_id tab;
    std::string kind;
    if (!(words >> tab >> kind)) {
      return false;
    }
    const int pair = kind == "pin" ? BC_PAIR_PIN : kind == "confirm" ? BC_PAIR_CONFIRM
                   : kind == "passkey" ? BC_PAIR_PASSKEY : -1;
    if (pair < 0) {
      return false;
    }
    bc_tab_pair_for_testing(tab, pair);
    return true;
  }
  if (action == "keydown" || action == "keyup") {
    std::string key, repeat;
    words >> key >> repeat;
    int modifiers = 0;
    const UINT vk = VirtualKey(key, &modifiers);
    if (!vk) {
      return false;
    }
    const bool down = action == "keydown";
    g_steps.push_back({[=] { PostKey(vk, modifiers, down, repeat == "repeat"); }});
    g_steps.push_back({[] { HoldKeys(0); }});
    return true;
  }
  if (action == "key") {
    std::string key;
    words >> key;
    int modifiers = Modifiers(words, key);
    if (const int ime = AddImeKey(key, modifiers)) {
      return ime > 0;
    }
    const UINT vk = VirtualKey(key, &modifiers);
    if (!vk) {
      return false;
    }
    AddKey(vk, modifiers);
    return true;
  }
  if (action == "flags") {
    int modifiers = 0;
    std::string word;
    while (words >> word) {
      modifiers |= word == "cmd" || word == "ctrl" ? kCtrl
                   : word == "shift"               ? kShift
                   : word == "alt"                 ? kCtrl | kAlt
                   : word == "winalt"              ? kAlt | kAltKey
                                                   : 0;
    }
    g_steps.push_back({[=] {
      const int from = g_flags | (std::exchange(g_key_ctrl, false) ? kCtrl : 0);
      g_walk_ctrl = false;
      g_flags = 0;
      PostModifiers(from, modifiers);
      g_flags = modifiers;
      HoldKeys(0);
    }});
    return true;
  }
  if (action == "type") {
    for (char character : rest) {
      int modifiers = 0;
      const std::string key(1, character);
      const int ime = AddImeKey(key, 0);
      if (ime < 0) {
        return false;
      }
      if (ime > 0) {
        continue;
      }
      const UINT vk = VirtualKey(key, &modifiers);
      if (!vk) {
        return false;
      }
      AddKey(vk, modifiers);
    }
    return true;
  }
  if (action == "ime") {
    std::string state;
    words >> state;
    if (state != "on" && state != "off" && state != "ja" && state != "ko") {
      return false;
    }
    if (state == "ko") {
      HKL korean = LanguageLayout(0x0412);
      if (!korean) {
        fprintf(stderr, "browser: drive: no Korean IME\n");
        return false;
      }
      g_steps.push_back({[korean] { ActivateKeyboardLayout(korean, 0); }});
      g_korean = AddSentKey(kImeHangul);
      return true;
    }
    if (std::exchange(g_korean, false)) {
      AddSentKey(kImeHangul);
    }
    if (state == "ja") {
      HKL japanese = JapaneseLayout();
      if (!japanese) {
        fprintf(stderr, "browser: drive: no Japanese IME\n");
        return false;
      }
      g_steps.push_back({[japanese] { ActivateKeyboardLayout(japanese, 0); }});
      g_japanese = AddSentKey(kImeHiragana);
      return true;
    }
    if (std::exchange(g_japanese, false)) {
      AddSentKey(kImeOnOff);
    }
    g_ime_on = state == "on";
    g_composition.reset();
    g_steps.push_back({[] {}});
    return true;
  }
  if (action == "insert") {
    const std::wstring text = Wide(rest);
    g_steps.push_back({[=] {
      for (wchar_t unit : text) {
        PostMessageW(KeyTarget(), WM_CHAR, unit, 1);
      }
    }});
    return true;
  }
  return false;
}

HANDLE g_step_backstop = nullptr;
WPARAM g_step_timer = 0;

void CALLBACK StepLate(PVOID timer, BOOLEAN) {
  PostMessageW(g_driver, kStepLate, reinterpret_cast<WPARAM>(timer), 0);
}

void SetStepTimer(UINT wait) {
  static WPARAM timers = 0;
  SetTimer(g_driver, kStepTimer, wait, nullptr);
  if (g_step_backstop) {
    DeleteTimerQueueTimer(nullptr, g_step_backstop, nullptr);
    g_step_backstop = nullptr;
  }
  g_step_timer = ++timers;
  CreateTimerQueueTimer(&g_step_backstop, nullptr, StepLate, reinterpret_cast<PVOID>(g_step_timer),
                        wait + 2000, 0, WT_EXECUTEONLYONCE);
}

std::string Queued() {
  static constexpr std::pair<DWORD, const char*> kinds[] = {{QS_POSTMESSAGE, "posted"},
                                                             {QS_SENDMESSAGE, "sent"},
                                                             {QS_INPUT, "input"},
                                                             {QS_PAINT, "paint"},
                                                             {QS_TIMER, "timer"}};
  const DWORD queued = HIWORD(GetQueueStatus(QS_ALLINPUT));
  std::string said;
  for (const auto& [flag, name] : kinds) {
    if (queued & flag) {
      said += said.empty() ? name : std::string(", ") + name;
    }
  }
  return said.empty() ? "nothing" : said;
}

void Next() {
  if (g_steps.empty()) {
    g_running = false;
    if (g_commands.empty()) {
      return;
    }
    auto [number, line] = g_commands.front();
    g_commands.pop_front();
    g_running = true;
    fprintf(stderr, "browser: drive %ld: %s\n", number, line.c_str());
    ui_drive_step(number);
    StepEvent(number, "step.begin", {"cmd", line.c_str()});
    if (!Run(line)) {
      g_steps.clear();
      fprintf(stderr, "browser: drive %ld: can't do that\n", number);
      StepEvent(number, "step.refused");
    }
    if (g_real) {
      g_steps.push_back(
          {[] { RealModifiers(g_flags | g_button_keys | (g_key_ctrl ? kCtrl : 0)); }});
    }
    g_steps.push_back({[] {}});
    g_steps.push_back({[] {}});
    g_steps.push_back({[number] { ReportDone(number); }});
  }
  Step step = std::move(g_steps.front());
  g_steps.pop_front();
  const ULONG_PTR sent = g_real_sent;
  step.run();
  if (g_real_sent != sent) {
    g_steps.push_front({[since = GetTickCount64()] { AwaitReal(since); }, step.wait});
    step.wait = 1;
  }
  if (step.wait) {
    SetStepTimer(step.wait);
  } else {
    PostMessageW(g_driver, kStep, 0, 0);
  }
}

LRESULT CALLBACK DriverProc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
  switch (message) {
    case kCommand: {
      auto* line = reinterpret_cast<std::string*>(lparam);
      g_commands.emplace_back(static_cast<long>(wparam), *line);
      delete line;
      if (!g_running) {
        Next();
      }
      return 0;
    }
    case kStep:
      Next();
      return 0;
    case WM_TIMER:
      if (wparam == kStepTimer) {
        KillTimer(hwnd, kStepTimer);
        g_step_timer = 0;
        Next();
      }
      return 0;
    case kStepLate:
      if (wparam && wparam == g_step_timer) {
        KillTimer(hwnd, kStepTimer);
        g_step_timer = 0;
        fprintf(stderr, "browser: drive: the step's timer didn't come 2 s past its time, the queue "
                        "holding %s\n", Queued().c_str());
        Next();
      }
      return 0;
  }
  return DefWindowProcW(hwnd, message, wparam, lparam);
}

LRESULT CALLBACK DropRealPointer(int code, WPARAM wparam, LPARAM lparam) {
  auto* message = reinterpret_cast<MSG*>(lparam);
  if (code != HC_ACTION || wparam != PM_REMOVE || g_real) {
    return CallNextHookEx(nullptr, code, wparam, lparam);
  }
  if ((message->message == WM_MOUSELEAVE || message->message == WM_NCMOUSELEAVE) &&
      message->lParam != kDriverLeave && message->hwnd == g_hovered) {
    message->message = WM_NULL;
  } else if (message->message == WM_MOUSEMOVE) {
    const auto posted =
        std::ranges::find(g_posted_moves, std::pair(message->hwnd, message->lParam));
    if (posted != g_posted_moves.end()) {
      g_posted_moves.erase(g_posted_moves.begin(), posted + 1);
    } else {
      fprintf(stderr, "browser: drive: dropped the desktop's pointer moving at %d %d\n",
              static_cast<short>(LOWORD(message->lParam)),
              static_cast<short>(HIWORD(message->lParam)));
      message->message = WM_NULL;
    }
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

}

LRESULT CALLBACK WatchKeyboard(int code, WPARAM wparam, LPARAM lparam) {
  if (code == HCBT_ACTIVATE || code == HCBT_SETFOCUS) {
    HWND hwnd = reinterpret_cast<HWND>(wparam);
    const std::string name = code == HCBT_ACTIVATE
                                 ? KeyName(hwnd)
                                 : FocusName(hwnd, GetAncestor(hwnd, GA_ROOT));
    fprintf(stderr, "browser: drive: %s %s\n", code == HCBT_ACTIVATE ? "activates" : "focuses",
            name.c_str());
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

LRESULT CALLBACK WatchZoom(int code, WPARAM wparam, LPARAM lparam) {
  static std::map<HWND, bool> zoomed;
  const auto* sent = reinterpret_cast<CWPRETSTRUCT*>(lparam);
  if (code == HC_ACTION && sent->message == WM_SIZE &&
      (sent->wParam == SIZE_MAXIMIZED || sent->wParam == SIZE_RESTORED) &&
      GetAncestor(sent->hwnd, GA_ROOT) == sent->hwnd &&
      FindWindowExW(sent->hwnd, nullptr, L"BrowserUI", nullptr)) {
    const bool now = sent->wParam == SIZE_MAXIMIZED;
    const auto was = zoomed.find(sent->hwnd);
    if (was == zoomed.end() ? now : was->second != now) {
      fprintf(stderr, "browser: window zoomed %d\n", now ? 1 : 0);
    }
    zoomed[sent->hwnd] = now;
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}

extern "C" {

bool drive_view_shown(void* view) {
  return IsWindowVisible(static_cast<HWND>(view));
}

bool drive_view_key(void* view) {
  return GetForegroundWindow() == GetAncestor(static_cast<HWND>(view), GA_ROOT);
}

void drive_watch_menus(bool (*menus)(void* ui_view, const char* title, bool bar),
                       bool (*dialog)(const char* label)) {
  g_menus = menus;
  g_dialog = dialog;
}

void drive_start(void) {
  WNDCLASSW window_class{};
  window_class.lpfnWndProc = DriverProc;
  window_class.hInstance = GetModuleHandleW(nullptr);
  window_class.lpszClassName = L"BrowserDriver";
  RegisterClassW(&window_class);
  g_driver = CreateWindowExW(0, window_class.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE,
                             nullptr, window_class.hInstance, nullptr);
  if (EnvIs(L"BROWSER_DRIVE_REAL", L"1")) {
    g_real = OwnDesktop();
    if (g_real) {
      host_drive_real_input();
    }
    fprintf(stderr, g_real ? "browser: drive: real input\n"
                           : "browser: drive: real input refused, this desktop isn't the check's "
                             "own: BROWSER_DRIVE_OWN_DESKTOP=1 says one is\n");
  }
  SetWindowsHookExW(WH_GETMESSAGE, DropRealPointer, nullptr, GetCurrentThreadId());
  host_drive_drags(DriveDrag);
  SetWindowsHookExW(WH_CBT, WatchKeyboard, nullptr, GetCurrentThreadId());
  SetWindowsHookExW(WH_CALLWNDPROCRET, WatchZoom, nullptr, GetCurrentThreadId());
  HWND driver = g_driver;
  std::thread([driver] {
    HANDLE input = GetStdHandle(STD_INPUT_HANDLE);
    std::string pending;
    char buffer[1024];
    DWORD read = 0;
    long number = 0;
    while (ReadFile(input, buffer, sizeof buffer, &read, nullptr) && read > 0) {
      pending.append(buffer, read);
      for (size_t end; (end = pending.find('\n')) != std::string::npos;) {
        std::string line = pending.substr(0, end);
        pending.erase(0, end + 1);
        line.erase(line.find_last_not_of("\r") + 1);
        PostMessageW(driver, kCommand, ++number, reinterpret_cast<LPARAM>(new std::string(line)));
      }
    }
  }).detach();
}

}
