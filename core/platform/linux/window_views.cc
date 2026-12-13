#include "browser_core/platform/window_views.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <map>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

#include "base/callback_list.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_multi_source_observation.h"
#include "base/scoped_observation.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/host.h"
#include "browser_core/mini_player.h"
#include "browser_core/page_edge_strips.h"
#include "browser_core/platform/focus_ring_aura.h"
#include "browser_core/platform/linux/ui_text_input.h"
#include "browser_core/platform/linux/wayland.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/lifetime/termination_notification.h"
#include "chrome/browser/picture_in_picture/auto_picture_in_picture_tab_helper.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/ui/views/native_widget_factory.h"
#include "components/input/native_web_keyboard_event.h"
#include "components/viz/common/frame_timing_details.h"
#include "content/public/browser/keyboard_event_processing_result.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_delegate.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/aura/client/focus_change_observer.h"
#include "ui/aura/client/focus_client.h"
#include "ui/aura/window.h"
#include "ui/aura/window_observer.h"
#include "ui/aura/window_tracker.h"
#include "ui/aura/window_tree_host_platform.h"
#include "ui/base/ime/input_method.h"
#include "ui/base/mojom/ui_base_types.mojom-shared.h"
#include "ui/compositor/compositor.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_solid_color.h"
#include "ui/events/event.h"
#include "ui/events/event_handler.h"
#include "ui/events/event_target.h"
#include "ui/events/keycodes/dom/keycode_converter.h"
#include "ui/gfx/geometry/insets.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/gfx/geometry/rounded_corners_f.h"
#include "ui/gfx/geometry/size_conversions.h"
#include "ui/gfx/geometry/transform.h"
#include "ui/gfx/x/connection.h"
#include "ui/gfx/x/event.h"
#include "ui/gfx/x/event_observer.h"
#include "ui/gfx/x/shape.h"
#include "ui/gfx/x/window_event_manager.h"
#include "ui/gfx/x/xproto.h"
#include "ui/base/hit_test.h"
#include "ui/platform_window/platform_window.h"
#include "ui/platform_window/wm/wm_move_resize_handler.h"
#include "ui/views/focus/focus_manager.h"
#include "ui/views/views_delegate.h"
#include "ui/views/widget/desktop_aura/desktop_native_widget_aura.h"
#include "ui/views/widget/desktop_aura/desktop_window_tree_host_platform.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_delegate.h"
#include "ui/views/widget/widget_observer.h"
#include "ui/views/window/non_client_view.h"

namespace browser_core::platform {

namespace {

x11::Window XWindowOf(views::Widget* widget) {
  return static_cast<x11::Window>(widget->GetNativeWindow()->GetHost()->GetAcceleratedWidget());
}

bool IsWithin(x11::Window window, x11::Window ancestor) {
  x11::Connection* connection = x11::Connection::Get();
  while (window != x11::Window::None) {
    if (window == ancestor) {
      return true;
    }
    auto tree = connection->QueryTree({window}).Sync();
    if (!tree || tree->parent == tree->root) {
      return false;
    }
    window = tree->parent;
  }
  return false;
}

x11::Window InputFocus() {
  auto focus = x11::Connection::Get()->GetInputFocus().Sync();
  return focus ? focus->focus : x11::Window::None;
}

void SetInputFocus(x11::Window window) {
  x11::Connection::Get()
      ->SetInputFocus({x11::InputFocus::Parent, window, x11::Time::CurrentTime})
      .IgnoreError();
}

std::optional<x11::KeyEvent> X11KeyOf(const ui::KeyEvent& event) {
  const int code = ui::KeycodeConverter::DomCodeToNativeKeycode(event.code());
  if (code == ui::KeycodeConverter::InvalidNativeKeycode()) {
    return std::nullopt;
  }
  constexpr auto kNone = x11::KeyButMask{};
  return x11::KeyEvent{
      .opcode = event.type() == ui::EventType::kKeyPressed ? x11::KeyEvent::Press
                                                           : x11::KeyEvent::Release,
      .detail = static_cast<x11::KeyCode>(code),
      .root = x11::Connection::Get()->default_root(),
      .state = (event.IsShiftDown() ? x11::KeyButMask::Shift : kNone) |
               (event.IsCapsLockOn() ? x11::KeyButMask::Lock : kNone) |
               (event.IsControlDown() ? x11::KeyButMask::Control : kNone) |
               (event.IsAltDown() ? x11::KeyButMask::Mod1 : kNone),
      .same_screen = true,
  };
}

ui::PlatformWindow* PlatformWindowOf(views::Widget* widget) {
  return static_cast<aura::WindowTreeHostPlatform*>(widget->GetNativeWindow()->GetHost())
      ->platform_window();
}

float ScaleOf(views::Widget* widget) {
  return widget->GetNativeWindow()->GetHost()->device_scale_factor();
}

gfx::Size ContentPixelsOf(views::Widget* widget) {
  return widget->GetNativeWindow()->GetHost()->GetBoundsInPixels().size();
}

gfx::Size ContentSizeOf(views::Widget* widget) {
  return gfx::ScaleToFlooredSize(ContentPixelsOf(widget), 1 / ScaleOf(widget));
}

bool HasKeyboard(views::Widget* widget) {
  if (widget->IsActive()) {
    return true;
  }
  for (views::Widget* owned : views::Widget::GetAllOwnedWidgets(widget->GetNativeView())) {
    if (owned->IsActive()) {
      return true;
    }
  }
  return false;
}

views::Widget* MiniPlayerToTakeKeyboardFrom() {
  auto* manager = PictureInPictureWindowManager::GetInstance();
  views::Widget* floating = nullptr;
  if (content::WebContents* child = manager->GetChildWebContents()) {
    content::WebContents* opener = manager->GetWebContents();
    auto* helper = opener ? AutoPictureInPictureTabHelper::FromWebContents(opener) : nullptr;
    if (!helper || !helper->IsInAutoPictureInPicture()) {
      return nullptr;
    }
    floating = views::Widget::GetTopLevelWidgetForNativeView(child->GetNativeView());
  } else {
    for (aura::Window* window : views::DesktopWindowTreeHostPlatform::GetAllOpenWindows()) {
      views::Widget* widget = window ? views::Widget::GetWidgetForNativeWindow(window) : nullptr;
      if (widget && widget->GetName() == "PictureInPictureWindow") {
        floating = widget;
      }
    }
  }
  return floating && HasKeyboard(floating) ? floating : nullptr;
}

views::Widget* ActiveBubbleOver(views::Widget* widget) {
  using Host = views::DesktopWindowTreeHostPlatform;
  Host* browser =
      Host::GetHostForWidget(widget->GetNativeWindow()->GetHost()->GetAcceleratedWidget());
  if (!browser) {
    return nullptr;
  }
  for (aura::Window* window : Host::GetAllOpenWindows()) {
    views::Widget* bubble = window ? views::Widget::GetWidgetForNativeWindow(window) : nullptr;
    if (!bubble || bubble == widget || !bubble->IsActive() || !window->GetHost()) {
      continue;
    }
    Host* host = Host::GetHostForWidget(window->GetHost()->GetAcceleratedWidget());
    if (host && host->window_parent() == browser) {
      return bubble;
    }
  }
  return nullptr;
}

struct Slot {
  std::unique_ptr<aura::Window> holder;
  raw_ptr<aura::Window> page = nullptr;
  raw_ptr<aura::Window> devtools = nullptr;
  gfx::Insets insets;
  gfx::Rect page_in_devtools;
  bool bottom_corners_only = false;
  std::optional<double> corner_radius;
  float scale = 1;
  gfx::PointF scaled_about;
};

struct Drawn {
  float scale = 1;
  gfx::PointF about;
  float opacity = 1;
};

gfx::RectF ShownFrame(const Slot& slot) {
  const gfx::Rect frame = slot.holder->bounds();
  const gfx::PointF& about = slot.scaled_about;
  const float s = slot.scale;
  return gfx::RectF(about.x() + s * (frame.x() - about.x()),
                    about.y() + s * (frame.y() - about.y()), s * frame.width(), s * frame.height());
}

using Staying = std::vector<aura::Window*>;

std::vector<gfx::Rect> RoundShape(const gfx::Size& size, double radius, bool bottom_only) {
  std::vector<gfx::Rect> rects;
  const int r = std::min<int>(std::lround(radius), std::min(size.width(), size.height()) / 2);
  auto inset_at = [r](int row) {
    const double dy = r - row - 0.5;
    return static_cast<int>(std::lround(r - std::sqrt(r * r - dy * dy)));
  };
  for (int row = 0; row < r; ++row) {
    const int inset = bottom_only ? 0 : inset_at(row);
    rects.emplace_back(inset, row, size.width() - 2 * inset, 1);
  }
  rects.emplace_back(0, r, size.width(), size.height() - 2 * r);
  for (int row = 0; row < r; ++row) {
    const int inset = inset_at(row);
    rects.emplace_back(inset, size.height() - 1 - row, size.width() - 2 * inset, 1);
  }
  return rects;
}

std::vector<gfx::Rect> Without(const gfx::Rect& whole, const std::vector<gfx::Rect>& holes) {
  std::vector<int> edges = {whole.y(), whole.bottom()};
  for (const gfx::Rect& hole : holes) {
    edges.push_back(std::clamp(hole.y(), whole.y(), whole.bottom()));
    edges.push_back(std::clamp(hole.bottom(), whole.y(), whole.bottom()));
  }
  std::ranges::sort(edges);
  edges.erase(std::unique(edges.begin(), edges.end()), edges.end());
  std::vector<gfx::Rect> rects;
  for (size_t i = 0; i + 1 < edges.size(); ++i) {
    const int top = edges[i];
    const int bottom = edges[i + 1];
    std::vector<std::pair<int, int>> spans;
    for (const gfx::Rect& hole : holes) {
      if (!hole.IsEmpty() && hole.y() <= top && hole.bottom() >= bottom) {
        spans.emplace_back(hole.x(), hole.right());
      }
    }
    std::ranges::sort(spans);
    int x = whole.x();
    for (const auto& [left, right] : spans) {
      if (left > x) {
        rects.emplace_back(x, top, std::min(left, whole.right()) - x, bottom - top);
      }
      x = std::max(x, right);
      if (x >= whole.right()) {
        break;
      }
    }
    if (x < whole.right()) {
      rects.emplace_back(x, top, whole.right() - x, bottom - top);
    }
  }
  return rects;
}

x11::Rectangle XRectangle(const gfx::Rect& rect) {
  return {static_cast<int16_t>(rect.x()), static_cast<int16_t>(rect.y()),
          static_cast<uint16_t>(rect.width()), static_cast<uint16_t>(rect.height())};
}

struct AppWindowComposer {
  std::unique_ptr<views::Widget> widget;
  std::unique_ptr<UITextInput> input;
  std::vector<uintptr_t> surfaces;
  uintptr_t focused = 0;
  base::CallbackListSubscription terminating;
};

std::unique_ptr<AppWindowComposer>& Composer() {
  static base::NoDestructor<std::unique_ptr<AppWindowComposer>> composer;
  return *composer;
}

void EndAppWindowTextInputs() {
  std::unique_ptr<AppWindowComposer> composer = std::move(Composer());
  if (!composer) {
    return;
  }
  composer->input->SetCaret(std::nullopt);
  for (uintptr_t surface : composer->surfaces) {
    ComposeThroughWindow(reinterpret_cast<void*>(surface), nullptr);
  }
  composer->input.reset();
  composer->widget.reset();
}

class WindowViews;

std::map<views::Widget*, std::unique_ptr<WindowViews>>& AllWindowViews();

class WindowViews : public views::WidgetObserver,
                    public aura::WindowObserver,
                    public aura::client::FocusChangeObserver,
                    public ui::EventHandler,
                    public x11::EventObserver {
 public:
  using ui::EventHandler::OnEvent;

  WindowViews(views::Widget* widget, x11::Window ui)
      : widget_(widget), ui_(ui), ui_text_input_(widget) {
    observation_.Observe(widget);
    content()->AddPreTargetHandler(this);
    if (OnWayland()) {
      content()->AddPreTargetHandler(&keys_kept_, ui::EventTarget::Priority::kSystem);
    }
    if (auto* client = aura::client::GetFocusClient(content())) {
      focus_observation_.Observe(client);
    }
    if (ui_ != x11::Window::None) {
      x11::Connection* connection = x11::Connection::Get();
      children_events_ =
          connection->ScopedSelectEvent(window(), x11::EventMask::SubstructureNotify);
      x11_observation_.Observe(connection);
      connection->ReparentWindow({ui_, window(), 0, 0});
      connection->MapWindow({ui_});
      SizeUI();
    }
  }

  aura::Window* content() const { return widget_->GetNativeView(); }
  x11::Window window() const { return XWindowOf(widget_); }
  bool ui_has_keyboard() const { return ui_has_keyboard_; }
  bool ui_holds_for_page() const { return ui_holds_for_page_; }
  bool overlay_has_keyboard() const { return overlay_has_keyboard_; }
  std::vector<Slot>& panes() { return panes_; }
  Slot& side_panel() { return side_panel_; }
  Slot& preview() { return preview_; }
  FocusRing& ring() { return ring_; }
  void set_corner_radius(double radius) { corner_radius_ = radius; }
  void set_page_scale(float scale) { page_scale_ = scale; }
  bool held() const { return held_; }
  void set_held(bool held) { held_ = held; }
  void set_preview_color(SkColor4f color) { preview_color_ = color; }
  UITextInput& ui_text_input() { return ui_text_input_; }

  aura::Window* HolderFor(Slot& slot) {
    if (!slot.holder) {
      slot.holder = std::make_unique<aura::Window>(nullptr);
      slot.holder->set_owned_by_parent(false);
      slot.holder->Init(ui::LAYER_SOLID_COLOR);
      slot.holder->layer()->AsSolidColor()->SetColor(SkColors::kTransparent);
      slot.holder->SetName("BrowserCorePane");
      slot.holder->layer()->SetMasksToBounds(true);
      slot.holder->layer()->SetIsFastRoundedCorner(true);
      content()->AddChild(slot.holder.get());
    }
    return slot.holder.get();
  }

  static void Detach(aura::Window* holder, aura::Window* view, const Staying& staying) {
    if (holder && view && view->parent() == holder) {
      if (!std::ranges::contains(staying, view)) {
        view->Hide();
      }
      holder->RemoveChild(view);
    }
  }

  base::ScopedClosureRunner DrawUnseen(aura::Window* page) {
    page->Hide();
    content()->AddChild(page);
    content()->StackChildAtBottom(page);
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
    if (page->parent() == content()) {
      content()->RemoveChild(page);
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
    Detach(slot.holder.get(), slot.page, staying);
    Detach(slot.holder.get(), slot.devtools, staying);
    slot.page = nullptr;
    slot.devtools = nullptr;
    if (slot.holder) {
      slot.holder->Hide();
    }
  }

  void ShowPreview(aura::Window* page,
                   const gfx::Rect& frame,
                   double corner_radius,
                   base::OnceClosure shown) {
    aura::Window* holder = HolderFor(preview_);
    if (preview_.page != page) {
      Empty(preview_);
      preview_drawn_ = Drawn();
      if (page->parent()) {
        page->parent()->RemoveChild(page);
      }
      holder->AddChild(page);
      Keep(preview_, page, nullptr);
    }
    page->Show();
    holder->layer()->AsSolidColor()->SetColor(preview_color_);
    preview_.corner_radius = corner_radius;
    const gfx::Size size = ContentSizeOf(widget_);
    preview_.insets = gfx::Insets::TLBR(frame.y(), frame.x(), size.height() - frame.bottom(),
                                        size.width() - frame.right());
    content()->StackChildAtTop(holder);
    holder->Show();
    LayOut(preview_, size);
    DrawPreview();
    ShowThrough();
    WhenPreviewShown(holder->layer()->GetCompositor(), std::move(shown));
  }

  void WhenPreviewShown(ui::Compositor* compositor, base::OnceClosure shown) {
    const uint64_t placed = ++preview_placed_;
    if (!compositor) {
      return;
    }
    compositor->RequestSuccessfulPresentationTimeForNextFrame(base::BindOnce(
        [](base::WeakPtr<WindowViews> views, uint64_t placed, base::OnceClosure shown,
           const viz::FrameTimingDetails&) {
          if (views && views->preview_placed_ == placed) {
            std::move(shown).Run();
          }
        },
        weak_factory_.GetWeakPtr(), placed, std::move(shown)));
  }

  void DrawPreview(aura::Window* page, float scale, const gfx::PointF& about, float opacity) {
    if (preview_.page != page) {
      return;
    }
    preview_drawn_ = {scale, about, opacity};
    DrawPreview();
  }

  void DrawPreview() {
    aura::Window* holder = preview_.holder.get();
    if (!holder) {
      return;
    }
    const Drawn& drawn = preview_drawn_;
    gfx::Transform transform;
    if (drawn.scale != 1) {
      const float in_x = drawn.about.x() - holder->bounds().x();
      const float in_y = drawn.about.y() - holder->bounds().y();
      transform.Translate(in_x, in_y);
      transform.Scale(drawn.scale, drawn.scale);
      transform.Translate(-in_x, -in_y);
    }
    if (holder->transform() != transform) {
      holder->SetTransform(transform);
    }
    holder->layer()->SetOpacity(drawn.opacity);
  }

  void LayOut() {
    const gfx::Size size = ContentSizeOf(widget_);
    for (Slot& slot : panes_) {
      LayOut(slot, size);
    }
    LayOut(side_panel_, size);
    LayOut(preview_, size);
    DrawPreview();
    ring_.Fit();
    ScalePanes();
  }

  void ScalePanes() {
    gfx::Rect frames;
    for (const Slot& slot : panes_) {
      if (slot.holder && slot.page) {
        frames.Union(slot.holder->bounds());
      }
    }
    const gfx::PointF about(frames.x() + frames.width() / 2.f, frames.y() + frames.height() / 2.f);
    for (Slot& slot : panes_) {
      if (!slot.holder) {
        continue;
      }
      slot.scale = page_scale_;
      slot.scaled_about = about;
      const float in_x = about.x() - slot.holder->bounds().x();
      const float in_y = about.y() - slot.holder->bounds().y();
      gfx::Transform transform;
      if (page_scale_ != 1) {
        transform.Translate(in_x, in_y);
        transform.Scale(page_scale_, page_scale_);
        transform.Translate(-in_x, -in_y);
      }
      if (slot.holder->transform() != transform) {
        slot.holder->SetTransform(transform);
      }
    }
  }

  void LayOut(Slot& slot, const gfx::Size& window_size) {
    if (!slot.holder || !slot.page) {
      return;
    }
    gfx::Rect frame(window_size);
    frame.Inset(slot.insets);
    slot.holder->SetBounds(frame);
    const gfx::Rect bounds(frame.size());
    if (slot.devtools) {
      slot.devtools->SetBounds(bounds);
      gfx::Rect page = slot.page_in_devtools;
      page.Intersect(bounds);
      slot.page->SetBounds(page);
    } else {
      slot.page->SetBounds(bounds);
    }
    const float r = slot.corner_radius.value_or(corner_radius_);
    slot.holder->layer()->SetRoundedCornerRadius(
        slot.bottom_corners_only ? gfx::RoundedCornersF(0, 0, r, r) : gfx::RoundedCornersF(r));
  }

  void ShowThrough() {
    const float scale = ScaleOf(widget_);
    const gfx::Size pixels = ContentPixelsOf(widget_);
    const std::vector<gfx::Rect> bands = ResizeBandsOf(widget_, pixels, scale);
    const int strip = static_cast<int>(std::lround(kPageEdgeStrip * scale));
    std::vector<const Slot*> shown;
    auto add = [&](const Slot& slot) {
      if (slot.holder && slot.page && slot.holder->IsVisible()) {
        shown.push_back(&slot);
      }
    };
    for (const Slot& slot : panes_) {
      add(slot);
    }
    add(side_panel_);
    add(preview_);
    if (OnWayland()) {
      std::vector<gfx::Rect> region;
      for (const Slot* slot : shown) {
        const gfx::Rect page = PageWithoutEdgeStrips(
            gfx::ToEnclosingRect(gfx::ScaleRect(ShownFrame(*slot), scale)), pixels.width(), strip,
            EdgeSides::kBoth);
        if (!page.IsEmpty()) {
          region.push_back(page);
        }
      }
      region.insert(region.end(), bands.begin(), bands.end());
      if (region.empty()) {
        region.emplace_back();
      }
      PlatformWindowOf(widget_)->SetInputRegion(region);
      if (widget_->IsVisible() && region != input_region_) {
        input_region_ = region;
        SetInputRegionNow(widget_, region, scale);
      }
      return;
    }
    if (ui_ == x11::Window::None) {
      return;
    }
    std::vector<gfx::Rect> holes;
    for (const Slot* slot : shown) {
      const gfx::Rect frame = gfx::ToEnclosingRect(gfx::ScaleRect(ShownFrame(*slot), scale));
      for (gfx::Rect row : RoundShape(
               frame.size(), slot->corner_radius.value_or(corner_radius_) * slot->scale * scale,
               slot->bottom_corners_only)) {
        row.Offset(frame.OffsetFromOrigin());
        row = PageWithoutEdgeStrips(row, pixels.width(), strip, EdgeSides::kBoth);
        if (!row.IsEmpty()) {
          holes.push_back(row);
        }
      }
    }
    std::vector<gfx::Rect> bounding = Without(gfx::Rect(pixels), holes);
    std::vector<gfx::Rect> input = Without(gfx::Rect(pixels), bands);
    if (bounding == ui_bounding_ && input == ui_input_) {
      return;
    }
    std::vector<x11::Rectangle> rectangles;
    for (const gfx::Rect& rect : bounding) {
      rectangles.push_back(XRectangle(rect));
    }
    std::vector<x11::Rectangle> input_rectangles;
    for (const gfx::Rect& rect : input) {
      input_rectangles.push_back(XRectangle(rect));
    }
    ui_bounding_ = std::move(bounding);
    ui_input_ = std::move(input);
    x11::Shape& shape = x11::Connection::Get()->shape();
    shape.Rectangles(x11::Shape::RectanglesRequest{
        .operation = x11::Shape::So::Set,
        .destination_kind = x11::Shape::Sk::Bounding,
        .ordering = x11::ClipOrdering::Unsorted,
        .destination_window = ui_,
        .rectangles = std::move(rectangles),
    });
    shape.Rectangles(x11::Shape::RectanglesRequest{
        .operation = x11::Shape::So::Set,
        .destination_kind = x11::Shape::Sk::Input,
        .ordering = x11::ClipOrdering::Unsorted,
        .destination_window = ui_,
        .rectangles = std::move(input_rectangles),
    });
  }

  void OverlayTakesKeyboard(bool takes) {
    overlay_has_keyboard_ = takes;
    early_keys_.clear();
    ui_text_input_.SetKeyboard(ui_has_keyboard_ || overlay_has_keyboard_);
    if (OnWayland()) {
      lend_awaits_ui_text_input_ = takes && PageComposing();
      if (!lend_awaits_ui_text_input_) {
        PageLendsFocusToOverlay(takes);
      }
    }
    if (takes) {
      return;
    }
    if (OnWayland()) {
      PostFocusDialogView();
    }
    const x11::Window focus = OnWayland() ? x11::Window::None : InputFocus();
    if (ui_ != x11::Window::None && !ui_has_keyboard_ && IsWithin(focus, ui_)) {
      UITakesKeyboard();
    }
    std::vector<base::OnceClosure> let_go = std::exchange(overlay_let_go_, {});
    if (!OnWayland() && IsWithin(focus, window())) {
      return;
    }
    for (base::OnceClosure& each : let_go) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(each));
    }
  }

  void WhenOverlayLetsGo(base::OnceClosure let_go) {
    overlay_let_go_.push_back(std::move(let_go));
  }

  void UITextInputChanged() {
    if (lend_awaits_ui_text_input_ && overlay_has_keyboard_ && ui_text_input_.attached()) {
      lend_awaits_ui_text_input_ = false;
      PageLendsFocusToOverlay(true);
    }
  }

  bool PageComposing() {
    ui::InputMethod* ime = widget_->GetInputMethod();
    ui::TextInputClient* client = ime ? ime->GetTextInputClient() : nullptr;
    return client && client != &ui_text_input_ && client->HasCompositionText();
  }

  void PageLendsFocusToOverlay(bool takes) {
    aura::client::FocusClient* client = aura::client::GetFocusClient(content());
    aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
    if (takes) {
      overlay_lent_.RemoveAll();
      if (focused && InSlot(focused)) {
        overlay_lent_.Add(focused);
        client->ResetFocusWithinActiveWindow(content());
      }
      return;
    }
    if (overlay_lent_.windows().empty()) {
      return;
    }
    aura::Window* page = overlay_lent_.Pop();
    if (client && !ui_has_keyboard_ && focused == content() && InSlot(page)) {
      client->FocusWindow(page);
    }
  }

  void PageTakesKeyboard() {
    if (ui_has_keyboard_) {
      ui_has_keyboard_ = false;
      ui_holds_for_page_ = false;
      ui_text_input_.SetKeyboard(overlay_has_keyboard_);
    }
    if (ui_ != x11::Window::None && IsWithin(InputFocus(), ui_)) {
      SetInputFocus(window());
    }
  }

  enum class Asked { kNo, kToKeep, kToHold };
  void UITakesKeyboard(Asked asked = Asked::kNo) {
    if (asked == Asked::kToKeep) {
      ui_holds_for_page_ = false;
    } else if (asked == Asked::kToHold) {
      ui_holds_for_page_ = ui_holds_for_page_ || !ui_has_keyboard_;
    } else if (!ui_has_keyboard_) {
      ui_holds_for_page_ =
          std::ranges::none_of(panes_, [](const Slot& slot) { return slot.page; });
    }
    ui_has_keyboard_ = true;
    ui_lent_ = false;
    ui_lent_to_bubble_ = false;
    page_lent_.RemoveAll();
    if (auto* client = aura::client::GetFocusClient(content())) {
      client->ResetFocusWithinActiveWindow(content());
    }
    if (views::FocusManager* focus = widget_->GetFocusManager()) {
      focus->SetStoredFocusView(nullptr);
    }
    ui_text_input_.SetKeyboard(true);
    if (ui_ == x11::Window::None) {
      return;
    }
    const x11::Window focus = InputFocus();
    if (IsWithin(focus, ui_) || !IsWithin(focus, window())) {
      return;
    }
    if (x11::Window main = UIMain(); main != x11::Window::None) {
      SetInputFocus(main);
    }
  }

  void OnWidgetBoundsChanged(views::Widget*, const gfx::Rect&) override {
    if (!held_) {
      LayOut();
    }
    if (!OnWayland()) {
      if (ui_ != x11::Window::None) {
        SizeUI();
        ShowThrough();
      }
      return;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&WindowViews::ShowThrough, weak_factory_.GetWeakPtr()));
    TellSize();
  }

  void OnWidgetShowStateChanged(views::Widget*) override {
    ShowThrough();
    if (OnWayland()) {
      AfterStateConfigured(widget_,
                           base::BindOnce(&WindowViews::TellSize, weak_factory_.GetWeakPtr()));
    }
  }

  void OnWidgetActivationChanged(views::Widget*, bool active) override {
    const bool preview = preview_had_keyboard_ && PreviewShows();
    if (!active && preview) {
      if (views::FocusManager* focus = widget_->GetFocusManager()) {
        focus->SetStoredFocusView(nullptr);
      }
    }
    if (active && preview) {
      PreviewTakesBackKeyboard();
    }
    if (!OnWayland()) {
      if (active) {
        PostFocusDialog();
      }
      return;
    }
    if (active) {
      if (std::exchange(ui_lent_to_bubble_, false) && !ui_has_keyboard_ && !preview) {
        UITakesKeyboard();
      }
      return;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&WindowViews::UILendsToBubble, weak_factory_.GetWeakPtr()));
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE,
        base::BindOnce(&WindowViews::TakeKeyboardFromMiniPlayer, weak_factory_.GetWeakPtr()));
  }

  void UILendsToBubble() {
    if (ui_has_keyboard_ && !widget_->IsActive() && ActiveBubbleOver(widget_)) {
      ui_lent_to_bubble_ = true;
      PageTakesKeyboard();
    }
  }

  bool EndLoans() {
    const bool lent = ui_lent_ || ui_lent_to_bubble_ || !page_lent_.windows().empty();
    ui_lent_ = false;
    ui_lent_to_bubble_ = false;
    page_lent_.RemoveAll();
    return lent;
  }

  void PostFocusDialog() {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&WindowViews::FocusDialog, weak_factory_.GetWeakPtr()));
  }

  void FocusDialog() {
    views::FocusManager* focus = widget_->GetFocusManager();
    if (!focus || focus->GetFocusedView() || ui_has_keyboard_ || overlay_has_keyboard_ ||
        (preview_had_keyboard_ && PreviewShows()) || !widget_->IsActive()) {
      return;
    }
    for (views::Widget* dialog : views::Widget::GetAllOwnedWidgets(widget_->GetNativeView())) {
      if (dialog == widget_ || !dialog->IsVisible() || !dialog->widget_delegate() ||
          dialog->widget_delegate()->GetModalType() != ui::mojom::ModalType::kChild) {
        continue;
      }
      if (views::View* first = dialog->widget_delegate()->GetInitiallyFocusedView()) {
        first->RequestFocus();
      }
      return;
    }
  }

  bool PreviewShows() const {
    return preview_.page && preview_.holder && preview_.holder->IsVisible();
  }

  void PreviewTakesBackKeyboard() {
    aura::client::FocusClient* client = aura::client::GetFocusClient(content());
    aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
    if (client && !ui_has_keyboard_ && (!focused || focused == content())) {
      client->FocusWindow(preview_.page);
    }
  }

  void TakeKeyboardFromMiniPlayer() {
    static base::NoDestructor<base::WeakPtr<views::Widget>> taken_from;
    static int taken_at_show = 0;
    views::Widget* floating = MiniPlayerToTakeKeyboardFrom();
    if (!floating || (floating == taken_from->get() && taken_at_show == MiniPlayerShows())) {
      return;
    }
    *taken_from = floating->GetWeakPtr();
    taken_at_show = MiniPlayerShows();
    LOG(ERROR) << "browser: mini player gave the keyboard back";
    if (!TakeKeyboardBack(widget_)) {
      widget_->Activate();
    }
  }

  void TellSize() {
    if (!Host().window_resized) {
      return;
    }
    const gfx::Size size = ContentSizeOf(widget_);
    for (Window* window : Window::All()) {
      if (window->widget() == widget_) {
        Host().window_resized(Host().context, window->id(), size.width(), size.height());
      }
    }
  }

  void OnWidgetDestroying(views::Widget* widget) override {
    weak_factory_.InvalidateWeakPtrs();
    ui_text_input_.SetKeyboard(false);
    x11_observation_.Reset();
    children_events_ = x11::ScopedEventSelector();
    focus_observation_.Reset();
    content()->RemovePreTargetHandler(this);
    if (OnWayland()) {
      content()->RemovePreTargetHandler(&keys_kept_);
    }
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

  void OnWindowDestroying(aura::Window* window) override {
    kept_.RemoveObservation(window);
    auto forget = [window](Slot& slot) {
      if (slot.page == window) {
        slot.page = nullptr;
      }
      if (slot.devtools == window) {
        slot.devtools = nullptr;
      }
    };
    std::ranges::for_each(panes_, forget);
    forget(side_panel_);
    forget(preview_);
    if (preview_.holder && !preview_.page && preview_.holder->IsVisible()) {
      preview_.holder->Hide();
      ShowThrough();
    }
  }

  void OnWindowFocused(aura::Window* gained_focus, aura::Window* lost_focus) override {
    if (gained_focus && !OnWayland()) {
      PostFocusDialog();
    } else if (gained_focus) {
      PostFocusDialogView();
    }
    if (gained_focus && gained_focus != content()) {
      preview_had_keyboard_ = preview_.holder && preview_.holder->Contains(gained_focus);
    }
    if (gained_focus && gained_focus != content()) {
      if (InSlot(gained_focus)) {
        ui_lent_ = false;
        page_lent_.RemoveAll();
      } else if (ui_has_keyboard_) {
        ui_lent_ = true;
      } else if (lost_focus && InSlot(lost_focus)) {
        page_lent_.RemoveAll();
        page_lent_.Add(lost_focus);
      }
      PageTakesKeyboard();
    } else if (ui_lent_) {
      UITakesKeyboard();
    } else if (!page_lent_.windows().empty()) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(&WindowViews::PageTakesBackKeyboard, weak_factory_.GetWeakPtr()));
    }
  }

  void PostFocusDialogView() {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&WindowViews::FocusDialogView, weak_factory_.GetWeakPtr()));
  }

  void FocusDialogView() {
    views::FocusManager* focus = widget_->GetFocusManager();
    aura::client::FocusClient* client = aura::client::GetFocusClient(content());
    aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
    views::Widget* dialog = focused ? views::Widget::GetWidgetForNativeView(focused) : nullptr;
    if (!focus || focus->GetFocusedView() || ui_has_keyboard_ || overlay_has_keyboard_ ||
        !dialog || dialog == widget_.get() || dialog->GetTopLevelWidget() != widget_.get() ||
        dialog->IsClosed() || !dialog->IsVisible() || !dialog->widget_delegate() ||
        dialog->widget_delegate()->GetModalType() != ui::mojom::ModalType::kChild) {
      return;
    }
    if (views::View* first = dialog->widget_delegate()->GetInitiallyFocusedView()) {
      first->RequestFocus();
    }
  }

  void WatchOptionTap(const ui::KeyEvent& event) {
    const bool option = event.key_code() == ui::VKEY_MENU;
    const int others = ui::EF_CONTROL_DOWN | ui::EF_SHIFT_DOWN | ui::EF_COMMAND_DOWN;
    if (event.type() == ui::EventType::kKeyPressed) {
      option_alone_ = option && !(event.flags() & others);
      return;
    }
    if (!option || !std::exchange(option_alone_, false) || !Host().window_option_tapped) {
      return;
    }
    for (Window* window : Window::All()) {
      if (window->widget() == widget_) {
        Host().window_option_tapped(Host().context, window->id());
      }
    }
  }

  void OnScrollEvent(ui::ScrollEvent* event) override { option_alone_ = false; }

  void OnKeyEvent(ui::KeyEvent* event) override {
    if (!ui_has_keyboard_ && !overlay_has_keyboard_ && ui_ != x11::Window::None) {
      WatchOptionTap(*event);
    }
    if (ui_has_keyboard_ || overlay_has_keyboard_) {
      event->StopPropagation();
    }
    if (ui_has_keyboard_ && !overlay_has_keyboard_ && ui_ != x11::Window::None) {
      std::optional<x11::KeyEvent> key = X11KeyOf(*event);
      if (x11::Window main = UIMain(); key && main != x11::Window::None) {
        key->event = main;
        x11::Connection* connection = x11::Connection::Get();
        if (IsWithin(InputFocus(), window())) {
          SetInputFocus(main);
        }
        connection->SendEvent(*key, main, x11::EventMask::NoEvent);
        connection->Flush();
      }
    }
    if (!ui_has_keyboard_ && !overlay_has_keyboard_ &&
        event->type() == ui::EventType::kKeyPressed &&
        ReachesNoPage(static_cast<aura::Window*>(event->target()))) {
      KeyToBrowser(event);
      return;
    }
    if (overlay_has_keyboard_ && ui_ != x11::Window::None) {
      if (std::optional<x11::KeyEvent> key = X11KeyOf(*event)) {
        early_keys_.push_back(*key);
        SendEarlyKeys();
      }
    }
  }

  void OnMouseEvent(ui::MouseEvent* event) override {
    if (event->type() == ui::EventType::kMousePressed ||
        event->type() == ui::EventType::kMousewheel) {
      option_alone_ = false;
    }
    if (event->type() != ui::EventType::kMousePressed) {
      return;
    }
    if (overlay_has_keyboard_ && ui_ != x11::Window::None) {
      SetInputFocus(window());
    }
    if (InSlot(static_cast<aura::Window*>(event->target()))) {
      ui_lent_to_bubble_ = false;
      PageTakesKeyboard();
    }
  }

  void WindowManagerStateChanged() {
    x11::Connection* connection = x11::Connection::Get();
    std::vector<x11::Atom> states;
    connection->GetArrayProperty(window(), connection->GetAtom("_NET_WM_STATE"), &states);
    const bool full_screen =
        std::ranges::contains(states, connection->GetAtom("_NET_WM_STATE_FULLSCREEN"));
    const bool ended = window_manager_full_screen_ && !full_screen;
    window_manager_full_screen_ = full_screen;
    if (!ended || !widget_->IsFullscreen()) {
      return;
    }
    for (Window* each : Window::All()) {
      if (each->widget() == widget_) {
        each->LeaveFullScreen();
        return;
      }
    }
  }

  void OnEvent(const x11::Event& event) override {
    if (auto* property = event.As<x11::PropertyNotifyEvent>()) {
      if (property->window == window() &&
          property->atom == x11::Connection::Get()->GetAtom("_NET_WM_STATE")) {
        WindowManagerStateChanged();
      }
      return;
    }
    if (auto* focus = event.As<x11::FocusEvent>()) {
      if (focus->opcode == x11::FocusEvent::Out) {
        SendEarlyKeys();
      }
      if (focus->event != window() || focus->mode == x11::NotifyMode::Grab ||
          focus->mode == x11::NotifyMode::Ungrab || overlay_has_keyboard_) {
        return;
      }
      const bool in = focus->opcode == x11::FocusEvent::In;
      if (focus->detail != x11::NotifyDetail::Inferior) {
        retook_ = false;
      }
      const bool ui_took = IsWithin(InputFocus(), ui_);
      switch (focus->detail) {
        case x11::NotifyDetail::Inferior:
          if (!in) {
            if (ui_took) {
              UITakesKeyboard();
            }
          } else if (ui_has_keyboard_ && !retook_) {
            retook_ = true;
            UITakesKeyboard();
          }
          break;
        case x11::NotifyDetail::Virtual:
        case x11::NotifyDetail::NonlinearVirtual:
          if (in && ui_took) {
            UITakesKeyboard();
          }
          break;
        case x11::NotifyDetail::Ancestor:
        case x11::NotifyDetail::Nonlinear:
          if (in && ui_has_keyboard_) {
            UITakesKeyboard();
          }
          break;
        default:
          break;
      }
      return;
    }
    auto* map = event.As<x11::MapNotifyEvent>();
    if (map && map->event == window() && map->window != window() && map->window != ui_) {
      x11::Connection::Get()->ConfigureWindow(
          {.window = map->window, .stack_mode = x11::StackMode::Below});
    }
  }

  bool ReachesNoPage(aura::Window* target) const {
    if (!target) {
      return false;
    }
    if (target == content()) {
      views::FocusManager* focus = widget_->GetFocusManager();
      return !focus || !focus->GetFocusedView();
    }
    return std::ranges::any_of(panes_, [target](const Slot& slot) {
      return slot.holder &&
             (target == slot.holder.get() || target == slot.page || target == slot.devtools);
    });
  }

  void KeyToBrowser(ui::KeyEvent* event) {
    content::WebContents* contents = nullptr;
    for (Window* window : Window::All()) {
      if (window->widget() == widget_) {
        contents = Tab::FromId(window->selected());
      }
    }
    if (!contents || !contents->GetDelegate()) {
      return;
    }
    event->StopPropagation();
    const input::NativeWebKeyboardEvent key(*event);
    fprintf(stderr, "browser: key for tab %llu, with no page view to hear it, to the browser\n",
            static_cast<unsigned long long>(Tab::IdOf(contents)));
    base::WeakPtr<content::WebContents> alive = contents->GetWeakPtr();
    const content::KeyboardEventProcessingResult before =
        contents->GetDelegate()->PreHandleKeyboardEvent(contents, key);
    if (before != content::KeyboardEventProcessingResult::NOT_HANDLED &&
        before != content::KeyboardEventProcessingResult::NOT_HANDLED_IS_SHORTCUT) {
      return;
    }
    if (alive && alive->GetDelegate()) {
      alive->GetDelegate()->HandleKeyboardEvent(alive.get(), key);
    }
  }

  bool InSlot(aura::Window* window) const {
    auto holds = [window](const Slot& slot) {
      return slot.holder && slot.holder->Contains(window);
    };
    return std::ranges::any_of(panes_, holds) || holds(side_panel_) || holds(preview_);
  }

  void SendEarlyKeys() {
    if (early_keys_.empty()) {
      return;
    }
    const x11::Window focus = InputFocus();
    if (focus == x11::Window::None || focus == window() || IsWithin(focus, ui_)) {
      return;
    }
    x11::Connection* connection = x11::Connection::Get();
    for (x11::KeyEvent& key : early_keys_) {
      key.event = focus;
      connection->SendEvent(key, focus, x11::EventMask::NoEvent);
    }
    connection->Flush();
    fprintf(stderr, "browser: sent %zu key events typed before the overlay had the input focus\n",
            early_keys_.size());
    early_keys_.clear();
  }

 private:
  class KeysKept : public ui::EventHandler {
   public:
    explicit KeysKept(const WindowViews* views) : views_(views) {}
    void OnKeyEvent(ui::KeyEvent* event) override {
      if (views_->ui_has_keyboard_ || views_->overlay_has_keyboard_) {
        event->StopPropagation();
      }
    }

   private:
    const raw_ptr<const WindowViews> views_;
  };

  void PageTakesBackKeyboard() {
    if (page_lent_.windows().empty()) {
      return;
    }
    aura::Window* page = page_lent_.Pop();
    aura::client::FocusClient* client = aura::client::GetFocusClient(content());
    aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
    if (client && !ui_has_keyboard_ && (!focused || focused == content()) && InSlot(page)) {
      client->FocusWindow(page);
    }
  }

  void SizeUI() {
    const gfx::Size pixels = ContentPixelsOf(widget_);
    x11::Connection* connection = x11::Connection::Get();
    connection->ConfigureWindow(
        {.window = ui_, .x = 0, .y = 0, .width = pixels.width(), .height = pixels.height()});
    if (x11::Window main = UIMain(); main != x11::Window::None) {
      connection->ConfigureWindow(
          {.window = main, .x = 0, .y = 0, .width = pixels.width(), .height = pixels.height()});
    }
  }

  x11::Window UIMain() {
    if (ui_main_ == x11::Window::None) {
      auto tree = x11::Connection::Get()->QueryTree({ui_}).Sync();
      if (tree && !tree->children.empty()) {
        ui_main_ = tree->children.front();
      }
    }
    return ui_main_;
  }

  raw_ptr<views::Widget> widget_;
  x11::Window ui_;
  std::vector<Slot> panes_;
  Slot side_panel_;
  Slot preview_;
  SkColor4f preview_color_ = SkColors::kWhite;
  uint64_t preview_placed_ = 0;
  Drawn preview_drawn_;
  FocusRing ring_;
  double corner_radius_ = 0;
  float page_scale_ = 1;
  bool held_ = false;
  std::vector<gfx::Rect> input_region_;
  std::vector<gfx::Rect> ui_bounding_;
  std::vector<gfx::Rect> ui_input_;
  bool window_manager_full_screen_ = false;
  bool ui_has_keyboard_ = false;
  bool overlay_has_keyboard_ = false;
  KeysKept keys_kept_{this};
  std::vector<base::OnceClosure> overlay_let_go_;
  bool ui_holds_for_page_ = false;
  bool ui_lent_ = false;
  aura::WindowTracker page_lent_;
  bool preview_had_keyboard_ = false;
  bool ui_lent_to_bubble_ = false;
  aura::WindowTracker overlay_lent_;
  bool lend_awaits_ui_text_input_ = false;
  std::vector<x11::KeyEvent> early_keys_;
  bool retook_ = false;
  bool option_alone_ = false;
  x11::Window ui_main_ = x11::Window::None;
  UITextInput ui_text_input_;
  aura::WindowTracker unseen_;
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
  base::ScopedMultiSourceObservation<aura::Window, aura::WindowObserver> kept_{this};
  base::ScopedObservation<aura::client::FocusClient, aura::client::FocusChangeObserver>
      focus_observation_{this};
  x11::ScopedEventSelector children_events_;
  base::ScopedObservation<x11::Connection, x11::EventObserver> x11_observation_{this};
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

gfx::Insets InsetsOf(const gfx::Rect& frame, const gfx::Size& window) {
  return gfx::Insets::TLBR(frame.y(), frame.x(), window.height() - frame.bottom(),
                           window.width() - frame.right());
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

void DetachOthers(aura::Window* holder,
                  aura::Window* keep,
                  aura::Window* keep_too,
                  const Staying& staying) {
  const aura::Window::Windows& children = holder->children();
  for (aura::Window* child : std::vector<aura::Window*>(children.begin(), children.end())) {
    if (child != keep && child != keep_too) {
      WindowViews::Detach(holder, child, staying);
    }
  }
}

}

views::NativeWidget* NewNativeWidget(views::Widget* widget, base::RepeatingClosure) {
  return new views::DesktopNativeWidgetAura(widget);
}

void SetLittle(views::Widget*, bool) {}

void AddWindowViews(views::Widget* widget, void* ui_view) {
  const auto ui = OnWayland() ? x11::Window::None
                              : static_cast<x11::Window>(reinterpret_cast<uintptr_t>(ui_view));
  AllWindowViews()[widget] = std::make_unique<WindowViews>(widget, ui);
  ViewsOf(widget)->ShowThrough();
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
  const bool hidden = !widget->IsVisible();
  const gfx::Size size = ContentSizeOf(widget);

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
    aura::Window* holder = views->HolderFor(slot);
    aura::Window* devtools = pane.devtools ? pane.devtools->view : nullptr;
    DetachOthers(holder, pane.page, devtools, staying);
    if (devtools) {
      Hold(holder, devtools, hidden);
      slot.page_in_devtools = pane.devtools->page_frame;
    }
    Hold(holder, pane.page, hidden);
    if (devtools) {
      if (pane.devtools->page_under) {
        holder->StackChildBelow(pane.page, devtools);
      } else {
        holder->StackChildAbove(pane.page, devtools);
      }
    }
    views->Keep(slot, pane.page, devtools);
    SkColor4f color = SkColors::kTransparent;
    if (pane.color) {
      color = SkColor4f::FromColor(
          SkColorSetRGB(*pane.color >> 16, *pane.color >> 8 & 0xff, *pane.color & 0xff));
      if (i == 0) {
        views->set_preview_color(color);
      }
    }
    holder->layer()->AsSolidColor()->SetColor(color);
    slot.insets = InsetsOf(pane.frame, size);
    hidden ? holder->Hide() : holder->Show();
  }
  if (panes.size() > 1 && focused < panes.size()) {
    views->ring().Show(views->HolderFor(slots[focused]), ring_color, corner_radius);
  } else {
    views->ring().Hide();
  }

  Slot& panel = views->side_panel();
  if (side_panel) {
    aura::Window* holder = views->HolderFor(panel);
    DetachOthers(holder, side_panel->page, nullptr, staying);
    Hold(holder, side_panel->page, hidden);
    views->Keep(panel, side_panel->page, nullptr);
    panel.insets = InsetsOf(side_panel->frame, size);
    panel.bottom_corners_only = true;
    hidden ? holder->Hide() : holder->Show();
  } else {
    views->Empty(panel, staying);
  }
  views->LayOut();
  views->ShowThrough();
  if (panes.empty()) {
    views->UITakesKeyboard();
  }
}

void ScalePages(views::Widget* widget, double scale) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return;
  }
  views->set_page_scale(static_cast<float>(scale));
  views->ScalePanes();
  views->ShowThrough();
}

gfx::PointF LaidOutPagePoint(gfx::NativeView page, const gfx::PointF& point) {
  aura::Window* root = page ? page->GetRootWindow() : nullptr;
  if (!root) {
    return point;
  }
  gfx::PointF drawn = point;
  aura::Window::ConvertPointToTarget(page, root, &drawn);
  float x = 0;
  float y = 0;
  for (aura::Window* each = page; each && each != root; each = each->parent()) {
    x += each->bounds().x();
    y += each->bounds().y();
  }
  return gfx::PointF(drawn.x() - x, drawn.y() - y);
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
    if (slot.holder) {
      slot.holder->Hide();
    }
  }
  if (views->side_panel().holder) {
    views->side_panel().holder->Hide();
  }
  views->ShowThrough();
}

base::ScopedClosureRunner DrawUnseen(views::Widget* widget, gfx::NativeView page) {
  WindowViews* views = ViewsOf(widget);
  if (!views || !page || page->GetRootWindow()) {
    return base::ScopedClosureRunner();
  }
  return views->DrawUnseen(page);
}

void ShowPageIn(views::Widget* widget,
                gfx::NativeView page,
                void*,
                const gfx::Rect& frame,
                double corner_radius,
                base::OnceClosure shown) {
  WindowViews* views = widget ? ViewsOf(widget) : nullptr;
  if (views && page) {
    views->ShowPreview(page, frame, corner_radius, std::move(shown));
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

std::optional<gfx::Rect> FocusRingFrame(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return std::nullopt;
  }
  for (Slot& slot : views->panes()) {
    if (slot.holder && views->ring().In(slot.holder.get())) {
      return slot.holder->bounds();
    }
  }
  return std::nullopt;
}

void PassPointerThrough(views::Widget* widget) {
  if (!OnWayland()) {
    PlatformWindowOf(widget)->SetInputRegion(std::vector<gfx::Rect>{gfx::Rect()});
  }
}

base::ScopedClosureRunner WatchOutlineMoves(views::Widget*,
                                            base::RepeatingCallback<void(const gfx::Point&)>) {
  return base::ScopedClosureRunner();
}

std::optional<base::TimeTicks> PointerEventTime() {
  return std::nullopt;
}

bool PageDialogsInOwnWindow() {
  return false;
}

bool FocusSettledOnActivation() {
  return true;
}

bool KeyboardForPage(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (views && views->ui_has_keyboard()) {
    return views->ui_holds_for_page();
  }
  if (views && OnWayland() && ActiveBubbleOver(widget)) {
    return false;
  }
  aura::client::FocusClient* client = aura::client::GetFocusClient(widget->GetNativeView());
  aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
  if (!views || !focused || focused == widget->GetNativeView()) {
    return true;
  }
  for (Slot& slot : views->panes()) {
    if (slot.holder && slot.holder->Contains(focused)) {
      return !slot.devtools || !slot.devtools->Contains(focused);
    }
  }
  return views->preview().holder && views->preview().holder->Contains(focused);
}

void ReleaseKeyboard(views::Widget* widget) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->PageTakesKeyboard();
  }
}

bool EndKeyboardLoans(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  return views && views->EndLoans();
}

bool OverlayHasKeyboard(views::Widget* widget) {
  WindowViews* views = widget ? ViewsOf(widget) : nullptr;
  return views && views->overlay_has_keyboard();
}

void WhenOverlayLetsGo(views::Widget* widget, base::OnceClosure let_go) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->WhenOverlayLetsGo(std::move(let_go));
  }
}

void KeepKeyboard(views::Widget* widget, base::OnceClosure change) {
  WindowViews* views = ViewsOf(widget);
  const bool ui = views && views->ui_has_keyboard();
  aura::WindowTracker focused;
  if (auto* client = aura::client::GetFocusClient(widget->GetNativeView())) {
    if (aura::Window* window = client->GetFocusedWindow()) {
      focused.Add(window);
    }
  }
  std::move(change).Run();
  if (ui) {
    if (!views->ui_has_keyboard()) {
      views->UITakesKeyboard();
    }
    return;
  }
  if (focused.windows().empty()) {
    return;
  }
  aura::Window* window = focused.windows().front();
  auto* client = aura::client::GetFocusClient(window);
  if (client && client->GetFocusedWindow() != window &&
      widget->GetNativeView()->Contains(window)) {
    client->FocusWindow(window);
  }
}

void StartMove(views::Widget* widget, std::optional<gfx::Point> press) {
  ui::PlatformWindow* platform_window = PlatformWindowOf(widget);
  ui::WmMoveResizeHandler* handler = ui::GetWmMoveResizeHandler(*platform_window);
  if (!handler) {
    return;
  }
  gfx::Point pointer;
  if (!OnWayland()) {
    if (press) {
      pointer = platform_window->GetBoundsInPixels().origin() +
                gfx::ScaleToRoundedPoint(*press, ScaleOf(widget)).OffsetFromOrigin();
    } else if (auto reply = x11::Connection::Get()->QueryPointer({XWindowOf(widget)}).Sync()) {
      pointer = gfx::Point(reply->root_x, reply->root_y);
    }
  }
  handler->DispatchHostWindowDragMovement(HTCAPTION, pointer);
}

void StartResize(views::Widget* widget, bool right) {
  ui::PlatformWindow* platform_window = PlatformWindowOf(widget);
  ui::WmMoveResizeHandler* handler = ui::GetWmMoveResizeHandler(*platform_window);
  if (!handler) {
    return;
  }
  gfx::Point pointer;
  if (!OnWayland()) {
    if (auto reply = x11::Connection::Get()->QueryPointer({XWindowOf(widget)}).Sync()) {
      pointer = gfx::Point(reply->root_x, reply->root_y);
    }
  }
  handler->DispatchHostWindowDragMovement(right ? HTRIGHT : HTLEFT, pointer);
}

void UITakesKeyboard(views::Widget* widget, bool until_page) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->UITakesKeyboard(until_page ? WindowViews::Asked::kToHold : WindowViews::Asked::kToKeep);
  }
}

bool KeyboardIsUI(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  return views && views->ui_has_keyboard();
}

bool KeyboardInChild(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views || views->ui_has_keyboard()) {
    return false;
  }
  if (OnWayland() && ActiveBubbleOver(widget)) {
    return true;
  }
  aura::client::FocusClient* client = aura::client::GetFocusClient(widget->GetNativeView());
  aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
  return focused && focused != widget->GetNativeView() && !views->InSlot(focused);
}

std::optional<gfx::Rect> KeyboardPageFrame(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views || views->ui_has_keyboard()) {
    return std::nullopt;
  }
  aura::client::FocusClient* client = aura::client::GetFocusClient(widget->GetNativeView());
  aura::Window* focused = client ? client->GetFocusedWindow() : nullptr;
  if (!focused) {
    return std::nullopt;
  }
  for (Slot& slot : views->panes()) {
    if (slot.holder && slot.holder->Contains(focused) &&
        !(slot.devtools && slot.devtools->Contains(focused))) {
      return slot.holder->bounds();
    }
  }
  return std::nullopt;
}

std::u16string ChildTitle(views::Widget* widget) {
  if (!KeyboardInChild(widget)) {
    return {};
  }
  if (views::Widget* bubble = OnWayland() ? ActiveBubbleOver(widget) : nullptr) {
    return bubble->widget_delegate() ? bubble->widget_delegate()->GetWindowTitle()
                                     : std::u16string();
  }
  aura::client::FocusClient* client = aura::client::GetFocusClient(widget->GetNativeView());
  for (aura::Window* window = client->GetFocusedWindow();
       window && window != widget->GetNativeView(); window = window->parent()) {
    views::Widget* child = views::Widget::GetWidgetForNativeView(window);
    if (child && child != widget && child->widget_delegate()) {
      return child->widget_delegate()->GetWindowTitle();
    }
  }
  return {};
}

std::vector<gfx::Rect> PopupFrames(views::Widget* widget) {
  using Host = views::DesktopWindowTreeHostPlatform;
  Host* browser =
      Host::GetHostForWidget(widget->GetNativeWindow()->GetHost()->GetAcceleratedWidget());
  std::vector<gfx::Rect> frames;
  if (!browser) {
    return frames;
  }
  const aura::Window::Windows open = Host::GetAllOpenWindows();
  for (auto window = open.rbegin(); window != open.rend(); ++window) {
    views::Widget* popup = *window ? views::Widget::GetWidgetForNativeView(*window) : nullptr;
    if (!popup || popup == widget || !popup->IsVisible() || !(*window)->GetHost()) {
      continue;
    }
    Host* parent = Host::GetHostForWidget((*window)->GetHost()->GetAcceleratedWidget());
    while (parent && parent != browser) {
      parent = parent->window_parent();
    }
    if (parent) {
      gfx::Rect frame = popup->GetWindowBoundsInScreen();
      frame.Offset(-widget->GetClientAreaBoundsInScreen().OffsetFromOrigin());
      frames.push_back(frame);
    }
  }
  return frames;
}

void OverlayTakesKeyboard(views::Widget* widget, bool takes) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->OverlayTakesKeyboard(takes);
  }
}

void SetUITextInput(views::Widget* widget, std::optional<gfx::Rect> caret) {
  if (WindowViews* views = ViewsOf(widget)) {
    views->ui_text_input().SetCaret(caret);
    views->UITextInputChanged();
  }
}

void HoldPageComposition(views::Widget* widget, bool hold, bool claimed) {
  if (!OnWayland()) {
    return;
  }
  if (WindowViews* views = ViewsOf(widget)) {
    views->ui_text_input().HoldForPage(hold, claimed);
  }
}

void SetAppWindowTextInput(void* surface, std::optional<gfx::Rect> caret) {
  if (!OnWayland()) {
    return;
  }
  std::unique_ptr<AppWindowComposer>& composer = Composer();
  if (!composer) {
    composer = std::make_unique<AppWindowComposer>();
    composer->widget = std::make_unique<views::Widget>();
    views::Widget::InitParams params(views::Widget::InitParams::CLIENT_OWNS_WIDGET,
                                     views::Widget::InitParams::TYPE_WINDOW_FRAMELESS);
    params.bounds = gfx::Rect(1, 1);
    params.native_widget = new views::DesktopNativeWidgetAura(composer->widget.get());
    composer->widget->Init(std::move(params));
    composer->input = std::make_unique<UITextInput>(composer->widget.get(), true);
    composer->input->SetKeyboard(true);
    composer->terminating =
        browser_shutdown::AddAppTerminatingCallback(base::BindOnce(&EndAppWindowTextInputs));
  }
  const uintptr_t key = reinterpret_cast<uintptr_t>(surface);
  if (!std::ranges::contains(composer->surfaces, key)) {
    composer->surfaces.push_back(key);
    ComposeThroughWindow(surface, composer->widget.get());
  }
  if (caret) {
    if (composer->focused != key) {
      composer->input->SetCaret(std::nullopt);
      composer->focused = key;
    }
    composer->input->SetCaret(caret);
  } else if (composer->focused == key) {
    composer->focused = 0;
    composer->input->SetCaret(std::nullopt);
  }
}

void EndAppWindowTextInput(void* surface) {
  std::unique_ptr<AppWindowComposer>& composer = Composer();
  const uintptr_t key = reinterpret_cast<uintptr_t>(surface);
  if (!composer || !std::ranges::contains(composer->surfaces, key)) {
    return;
  }
  if (composer->focused == key) {
    composer->focused = 0;
    composer->input->SetCaret(std::nullopt);
  }
  ComposeThroughWindow(surface, nullptr);
  std::erase(composer->surfaces, key);
  if (composer->surfaces.empty()) {
    EndAppWindowTextInputs();
  }
}

double PointsPerDip(views::Widget*) {
  return 1;
}

std::optional<gfx::Rect> DialogFrame(views::Widget* widget) {
  for (views::Widget* dialog : views::Widget::GetAllOwnedWidgets(widget->GetNativeView())) {
    if (dialog->IsVisible()) {
      gfx::Rect frame = dialog->GetWindowBoundsInScreen();
      frame.Offset(-widget->GetClientAreaBoundsInScreen().OffsetFromOrigin());
      if (dialog->non_client_view() && dialog->non_client_view()->frame_view()) {
        frame.Inset(dialog->non_client_view()->frame_view()->GetInsets());
      }
      return frame;
    }
  }
  return std::nullopt;
}

std::optional<std::pair<gfx::Rect, gfx::Rect>> DevToolsFrames(views::Widget* widget) {
  WindowViews* views = ViewsOf(widget);
  if (!views) {
    return std::nullopt;
  }
  for (Slot& slot : views->panes()) {
    if (slot.holder && slot.page && slot.devtools && slot.devtools->IsVisible()) {
      const gfx::Vector2d at = slot.holder->bounds().OffsetFromOrigin();
      return std::pair(slot.devtools->bounds() + at, slot.page->bounds() + at);
    }
  }
  return std::nullopt;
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

void AnswerClipboardRequests() {
  if (OnWayland()) {
    return;
  }
  x11::Connection* connection = x11::Connection::Get();
  connection->ReadResponses();
  std::vector<x11::Event> requests;
  for (x11::Event& event : connection->events()) {
    if (event.As<x11::SelectionRequestEvent>()) {
      requests.push_back(std::move(event));
      event = x11::Event();
    }
  }
  for (const x11::Event& request : requests) {
    connection->DispatchEvent(request);
  }
  connection->Flush();
}

void FloatPictureInPictureBubbles() {
  if (OnWayland()) {
    return;
  }
  views::ViewsDelegate::GetInstance()->set_native_widget_factory(base::BindRepeating(
      [](const views::Widget::InitParams& params,
         views::internal::NativeWidgetDelegate* delegate) -> views::NativeWidget* {
        if (params.type != views::Widget::InitParams::TYPE_BUBBLE || !params.parent) {
          return nullptr;
        }
        content::WebContents* floating =
            PictureInPictureWindowManager::GetInstance()->GetChildWebContents();
        if (!floating ||
            views::Widget::GetTopLevelWidgetForNativeView(params.parent) !=
                views::Widget::GetTopLevelWidgetForNativeView(floating->GetNativeView())) {
          return nullptr;
        }
        return ::CreateNativeWidget(NativeWidgetType::kDesktopNativeWidgetAura,
                                    const_cast<views::Widget::InitParams*>(&params), delegate);
      }));
}

}
