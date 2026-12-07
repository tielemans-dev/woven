#ifndef BROWSER_CORE_PLATFORM_LINUX_WAYLAND_H_
#define BROWSER_CORE_PLATFORM_LINUX_WAYLAND_H_

#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/callback_forward.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/size.h"
#include "ui/views/widget/widget.h"

namespace views {
class WidgetDelegate;
}

namespace browser_core::platform {

bool OnWayland();

void* JoinWaylandDisplay(void (*dispatched)());

void AfterStateConfigured(views::Widget* widget, base::OnceClosure done);
void* WaylandSurfaceOf(views::Widget* widget, gfx::Size* size);

bool TakeKeyboardBack(views::Widget* widget);

void SetInputRegionNow(views::Widget* widget, const std::vector<gfx::Rect>& region, float scale);

void SetUpWindow(views::Widget::InitParams& params, views::WidgetDelegate& delegate);

std::vector<gfx::Rect> ResizeBandsOf(views::Widget* widget, const gfx::Size& pixels, float scale);

void StartMove(views::Widget* widget, std::optional<gfx::Point> press = std::nullopt);

void StartResize(views::Widget* widget, bool right);

// Whether the compositor tiles the window against any edge; always false on X11.
bool IsTiled(views::Widget* widget);

bool KeyboardIsUI(views::Widget* widget);

bool KeyboardInChild(views::Widget* widget);

std::optional<gfx::Rect> KeyboardPageFrame(views::Widget* widget);

std::u16string ChildTitle(views::Widget* widget);

std::vector<gfx::Rect> PopupFrames(views::Widget* widget);

void OverlayTakesKeyboard(views::Widget* widget, bool takes);

void SetUITextInput(views::Widget* widget, std::optional<gfx::Rect> caret);

void HoldPageComposition(views::Widget* widget, bool hold, bool claimed);

void SetAppWindowTextInput(void* surface, std::optional<gfx::Rect> caret);
void EndAppWindowTextInput(void* surface);

void ComposeThroughWindow(void* surface, views::Widget* widget);

void AnswerClipboardRequests();

void FloatPictureInPictureBubbles();

}

#endif
