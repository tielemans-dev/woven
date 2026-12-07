#include <algorithm>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "base/functional/bind.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/api_internal.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/base/clipboard/clipboard_buffer.h"
#include "ui/display/display.h"
#include "ui/display/screen.h"
#include "ui/gfx/geometry/rect.h"

#if BUILDFLAG(IS_LINUX)
#include "browser_core/platform/linux/wayland.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/gfx/geometry/size.h"
#endif

#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
#include "browser_core/platform/focus_ring_aura.h"
#include "ui/views/widget/widget.h"
#endif

using browser_core::api::OpenWidget;
using browser_core::api::CopyString;

void* bc_wayland_display(void (*dispatched)(void)) {
#if BUILDFLAG(IS_LINUX)
  return browser_core::platform::JoinWaylandDisplay(dispatched);
#else
  return nullptr;
#endif
}

double bc_display_scale(void) {
  display::Screen* screen = display::Screen::Get();
  return screen ? screen->GetPrimaryDisplay().device_scale_factor() : 1;
}

void* bc_window_wayland_surface(bc_id id, double* width, double* height) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  gfx::Size size;
  void* surface = widget ? browser_core::platform::WaylandSurfaceOf(widget, &size) : nullptr;
  *width = size.width();
  *height = size.height();
  return surface;
#else
  return nullptr;
#endif
}

void bc_window_ui_takes_keyboard(bc_id id) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  browser_core::platform::UITakesKeyboard(OpenWidget(id), false);
#endif
  if (browser_core::Window* window = browser_core::Window::FromId(id)) {
    window->UIAsksForKeyboard();
  }
}

void bc_window_ui_holds_keyboard(bc_id id) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  browser_core::platform::UITakesKeyboard(OpenWidget(id), true);
#endif
}

bool bc_window_keyboard_is_ui(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  return browser_core::platform::KeyboardIsUI(OpenWidget(id));
#else
  return false;
#endif
}

bool bc_window_keyboard_in_child(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  return browser_core::platform::KeyboardInChild(OpenWidget(id));
#else
  return false;
#endif
}

bool bc_window_keyboard_page(bc_id id, bc_rect* frame) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  const std::optional<gfx::Rect> page =
      widget ? browser_core::platform::KeyboardPageFrame(widget) : std::nullopt;
  if (!page) {
    return false;
  }
  *frame = {static_cast<double>(page->x()), static_cast<double>(page->y()),
            static_cast<double>(page->width()), static_cast<double>(page->height())};
  return true;
#else
  return false;
#endif
}

bool bc_window_focus_ring(bc_id id, bc_rect* frame) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  views::Widget* widget = OpenWidget(id);
  const std::optional<gfx::Rect> ring =
      widget ? browser_core::platform::FocusRingFrame(widget) : std::nullopt;
  if (!ring) {
    return false;
  }
  *frame = {static_cast<double>(ring->x()), static_cast<double>(ring->y()),
            static_cast<double>(ring->width()), static_cast<double>(ring->height())};
  return true;
#else
  return false;
#endif
}

bool bc_window_dialog(bc_id id, bc_rect* frame) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  views::Widget* widget = OpenWidget(id);
  const std::optional<gfx::Rect> dialog =
      widget ? browser_core::platform::DialogFrame(widget) : std::nullopt;
  if (!dialog) {
    return false;
  }
  *frame = {static_cast<double>(dialog->x()), static_cast<double>(dialog->y()),
            static_cast<double>(dialog->width()), static_cast<double>(dialog->height())};
  return true;
#else
  return false;
#endif
}

bool bc_window_devtools(bc_id id, bc_rect* devtools, bc_rect* page) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  views::Widget* widget = OpenWidget(id);
  const auto frames = widget ? browser_core::platform::DevToolsFrames(widget) : std::nullopt;
  if (!frames) {
    return false;
  }
  const auto put = [](const gfx::Rect& rect, bc_rect* out) {
    *out = {static_cast<double>(rect.x()), static_cast<double>(rect.y()),
            static_cast<double>(rect.width()), static_cast<double>(rect.height())};
  };
  put(frames->first, devtools);
  put(frames->second, page);
  return true;
#else
  return false;
#endif
}

size_t bc_window_popups(bc_id id, bc_rect* frames, size_t count) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  const std::vector<gfx::Rect> popups =
      widget ? browser_core::platform::PopupFrames(widget) : std::vector<gfx::Rect>();
  for (size_t i = 0; i < std::min(count, popups.size()); ++i) {
    frames[i] = {static_cast<double>(popups[i].x()), static_cast<double>(popups[i].y()),
                 static_cast<double>(popups[i].width()), static_cast<double>(popups[i].height())};
  }
  return popups.size();
#else
  return 0;
#endif
}

size_t bc_window_child_title(bc_id id, char* title, size_t capacity) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  return CopyString(widget ? base::UTF16ToUTF8(browser_core::platform::ChildTitle(widget))
                           : std::string(),
                    title, capacity);
#else
  return CopyString(std::string(), title, capacity);
#endif
}

void bc_answer_clipboard_requests(void) {
#if BUILDFLAG(IS_LINUX)
  browser_core::platform::AnswerClipboardRequests();
#endif
}

void bc_clipboard_read_text(void (*done)(void* context, const char* text), void* context) {
  if (!done) {
    return;
  }
  ui::Clipboard::GetForCurrentThread()->ReadText(
      ui::ClipboardBuffer::kCopyPaste, std::nullopt,
      base::BindOnce(
          [](void (*done)(void* context, const char* text), uintptr_t context,
             std::u16string text) {
            base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
                FROM_HERE,
                base::BindOnce(
                    [](void (*done)(void* context, const char* text), uintptr_t context,
                       const std::string& text) {
                      done(reinterpret_cast<void*>(context), text.c_str());
                    },
                    done, context, base::UTF16ToUTF8(text)));
          },
          done, reinterpret_cast<uintptr_t>(context)));
}

void bc_window_overlay_takes_keyboard(bc_id id, bool takes) {
#if BUILDFLAG(IS_LINUX)
  if (views::Widget* widget = OpenWidget(id)) {
    browser_core::platform::OverlayTakesKeyboard(widget, takes);
    browser_core::Window::FromId(id)->OverlayTakesKeyboard(takes);
  }
#endif
}

void bc_window_minimize(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  if (views::Widget* widget = OpenWidget(id)) {
    widget->Minimize();
  }
#endif
}

void bc_window_toggle_maximized(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  if (!widget) {
    return;
  }
  if (widget->IsFullscreen()) {
    browser_core::Window::FromId(id)->LeaveFullScreen();
  } else if (widget->IsMaximized()) {
    widget->Restore();
  } else {
    widget->Maximize();
  }
#endif
}

void bc_window_ui_text_input(bc_id id, bool focused, double x, double y, double height) {
#if BUILDFLAG(IS_LINUX)
  if (views::Widget* widget = OpenWidget(id)) {
    std::optional<gfx::Rect> caret;
    if (focused) {
      caret = gfx::ToEnclosingRect(gfx::RectF(x, y, 0, height));
    }
    browser_core::platform::SetUITextInput(widget, caret);
  }
#endif
}

extern "C" BC_EXPORT void bc_app_window_text_input(void* surface, bool focused, double x, double y,
                                                   double height) {
#if BUILDFLAG(IS_LINUX)
  if (!surface) {
    return;
  }
  std::optional<gfx::Rect> caret;
  if (focused) {
    caret = gfx::ToEnclosingRect(gfx::RectF(x, y, 0, height));
  }
  browser_core::platform::SetAppWindowTextInput(surface, caret);
#endif
}

extern "C" BC_EXPORT void bc_app_window_text_input_end(void* surface) {
#if BUILDFLAG(IS_LINUX)
  browser_core::platform::EndAppWindowTextInput(surface);
#endif
}

void bc_window_start_move(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  if (views::Widget* widget = OpenWidget(id)) {
    browser_core::platform::StartMove(widget);
  }
#endif
}

void bc_window_start_resize(bc_id id, bool right) {
#if BUILDFLAG(IS_LINUX)
  if (views::Widget* widget = OpenWidget(id)) {
    browser_core::platform::StartResize(widget, right);
  }
#endif
}

bool bc_window_is_maximized(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  return widget && widget->IsMaximized();
#else
  return false;
#endif
}

bool bc_window_is_full_screen(bc_id id) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  views::Widget* widget = OpenWidget(id);
  return widget && widget->IsFullscreen();
#else
  return false;
#endif
}

void bc_window_toggle_full_screen(bc_id id) {
#if BUILDFLAG(IS_LINUX) || BUILDFLAG(IS_WIN)
  views::Widget* widget = OpenWidget(id);
  if (!widget) {
    return;
  }
  if (widget->IsFullscreen()) {
    browser_core::Window::FromId(id)->LeaveFullScreen();
  } else {
    widget->SetFullscreen(true);
  }
#endif
}

namespace browser_core::api {

bool WindowIsTiled(bc_id id) {
#if BUILDFLAG(IS_LINUX)
  views::Widget* widget = OpenWidget(id);
  return widget && platform::IsTiled(widget);
#else
  return false;
#endif
}

}
