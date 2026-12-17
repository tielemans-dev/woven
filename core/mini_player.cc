#include "browser_core/mini_player.h"

#include <algorithm>
#include <cmath>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/location.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/stringprintf.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "browser_core/hooks.h"
#include "browser_core/mini_player_place.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/ui/views/overlay/minimize_button.h"
#include "chrome/browser/ui/views/overlay/video_overlay_window_views.h"
#include "components/prefs/pref_registry_simple.h"
#include "components/prefs/pref_service.h"
#include "components/viz/common/frame_timing_details.h"
#include "content/public/browser/web_contents.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/compositor/compositor.h"
#include "ui/compositor/compositor_animation_observer.h"
#include "ui/compositor/layer.h"
#include "ui/display/display.h"
#include "ui/display/screen.h"
#include "ui/events/event.h"
#include "ui/events/event_constants.h"
#include "ui/gfx/animation/animation.h"
#include "ui/gfx/geometry/insets.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rounded_corners_f.h"
#include "ui/gfx/geometry/size.h"
#include "ui/gfx/geometry/vector2d.h"
#include "ui/gfx/geometry/vector2d_conversions.h"
#include "ui/gfx/geometry/vector2d_f.h"
#include "ui/views/animation/ink_drop.h"
#include "ui/views/background.h"
#include "ui/views/border.h"
#include "ui/views/controls/highlight_path_generator.h"
#include "ui/views/controls/image_view.h"
#include "ui/views/controls/label.h"
#include "ui/views/view.h"
#include "ui/views/view_utils.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_observer.h"

#if BUILDFLAG(IS_LINUX)
#include "browser_core/platform/linux/wayland.h"
#endif

namespace browser_core {

namespace {

#if BUILDFLAG(IS_MAC)
constexpr int kSizing = ui::EF_COMMAND_DOWN;
#else
constexpr int kSizing = ui::EF_CONTROL_DOWN;
#endif

constexpr float kNotchScale = 1.1f;

std::optional<gfx::Point> g_pressed;

base::WeakPtr<views::Widget> g_made;

int g_shows = 0;

bool g_pointer_in = false;

#if BUILDFLAG(IS_MAC)
bc_id g_took_from = 0;
bc_id g_give_back_to = 0;

void GiveKeyboardBack(views::Widget* window) {
  Window* to = Window::FromId(std::exchange(g_give_back_to, 0));
  if (!to || !to->widget() || !window->IsActive()) {
    return;
  }
  LOG(ERROR) << "browser: mini player pressed gave the keyboard back";
  to->widget()->Activate();
}

bool g_keyboard_back_on_return = false;

// A click on the Mini Player while another app is in front makes it key without bringing woven
// forward. Coming back to woven then leaves the keyboard in the player, so the front window
// takes it, as it would have had the player never been clicked.
void KeyboardBackOnReturn() {
  g_keyboard_back_on_return = false;
  Window* front = Window::Front();
  if (!g_made || !g_made->IsVisible() || !g_made->IsActive() || !front || !front->widget()) {
    return;
  }
  LOG(ERROR) << "browser: mini player gave the keyboard to its window as the app came back";
  front->widget()->Activate();
}
#endif

class MiniPlayerWatch : public views::WidgetObserver {
 public:
  void Watch(views::Widget* widget) {
#if BUILDFLAG(IS_MAC)
    StopFollowingSpaces();
#endif
    observation_.Reset();
    observation_.Observe(widget);
  }

#if BUILDFLAG(IS_MAC)
  // The place hook runs before the window's Init(), so the window floats over other apps from
  // its first show.
  void OnWidgetCreated(views::Widget* widget) override {
    platform::FloatOverOtherApps(widget);
    floated_ = widget->GetWeakPtr();
  }
#endif

  void OnWidgetVisibilityChanged(views::Widget* widget, bool visible) override {
#if BUILDFLAG(IS_MAC)
    if (!visible) {
      StopFollowingSpaces();
      return;
    }
    if (floated_.get() != widget) {
      LOG(ERROR) << "browser: mini player shown before it could float over other apps";
      platform::FloatOverOtherApps(widget);
      floated_ = widget->GetWeakPtr();
    }
    // Shown while another app's full-screen window is in front, the window can land on a Space
    // the user isn't on; one already on the active Space, as on a tab switch, is left alone.
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&MiniPlayerWatch::BringToActiveSpace, base::Unretained(this),
                                  widget->GetWeakPtr(), 0));
    if (!space_switches_) {
      space_switches_ = platform::WatchSpaceSwitches(base::BindRepeating(
          &MiniPlayerWatch::SpaceSwitched, base::Unretained(this), widget->GetWeakPtr()));
    }
#else
    if (!visible) {
      return;
    }
#endif
    LogHandover("mini player shows", widget->GetWindowBoundsInScreen().size().ToString());
    if (ui::Compositor* compositor = widget->GetCompositor()) {
      compositor->RequestSuccessfulPresentationTimeForNextFrame(base::BindOnce(
          [](base::WeakPtr<views::Widget> widget, const viz::FrameTimingDetails& timing) {
            if (!widget) {
              return;
            }
            std::string detail = widget->GetWindowBoundsInScreen().size().ToString();
            if (const std::optional<base::TimeDelta> presented =
                    SinceHandoverClicked(timing.presentation_feedback.timestamp)) {
              detail += base::StringPrintf(", presented at %.1f ms", presented->InMillisecondsF());
            }
            LogHandover("mini player on screen", detail);
          },
          widget->GetWeakPtr()));
    }
  }

  void OnWidgetActivationChanged(views::Widget* widget, bool active) override {
    if (!active) {
      return;
    }
#if BUILDFLAG(IS_MAC)
    if (!platform::AppIsActive()) {
      if (!std::exchange(g_keyboard_back_on_return, true)) {
        LOG(ERROR) << "browser: mini player took the keyboard with the app away";
        platform::WhenAppActive(base::BindOnce([] {
          base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
              FROM_HERE, base::BindOnce(&KeyboardBackOnReturn));
        }));
      }
      return;
    }
    Window* from = Window::MiniPlayerTookKeyboard();
    g_took_from = from ? from->id() : 0;
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce([] { g_took_from = 0; }));
#else
    Window::MiniPlayerTookKeyboard();
#endif
  }

  void OnWidgetDestroying(views::Widget* widget) override {
#if BUILDFLAG(IS_MAC)
    StopFollowingSpaces();
#endif
    observation_.Reset();
  }

 private:
#if BUILDFLAG(IS_MAC)
  // Ardia waits as long after a Space switch: the switch's own animation takes a moment, and a
  // window brought back within it flickers.
  static constexpr base::TimeDelta kAfterSwitch = base::Milliseconds(600);

  void SpaceSwitched(base::WeakPtr<views::Widget> widget) {
    space_recovery_.Start(FROM_HERE, kAfterSwitch,
                          base::BindOnce(&MiniPlayerWatch::BringToActiveSpace,
                                         base::Unretained(this), widget, 1));
  }

  // Moves a shown player left on another Space to the active one, trying `retries` more times
  // after a wait if the window server keeps it there.
  void BringToActiveSpace(base::WeakPtr<views::Widget> widget, int retries) {
    if (!widget || !widget->IsVisible() || !platform::OnOtherSpace(widget.get())) {
      return;
    }
    widget->MoveToActiveFullscreenSpace();
    LOG(ERROR) << "browser: mini player brought back to the active Space";
    if (retries > 0) {
      space_recovery_.Start(FROM_HERE, kAfterSwitch,
                            base::BindOnce(&MiniPlayerWatch::BringToActiveSpace,
                                           base::Unretained(this), widget, retries - 1));
    }
  }

  void StopFollowingSpaces() {
    space_recovery_.Stop();
    space_switches_.RunAndReset();
  }

  base::WeakPtr<views::Widget> floated_;
  base::OneShotTimer space_recovery_;
  base::ScopedClosureRunner space_switches_;
#endif
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
};

MiniPlayerWatch& Watching() {
  static base::NoDestructor<MiniPlayerWatch> watch;
  return *watch;
}

[[maybe_unused]] base::TimeTicks PointerTime() {
  return platform::PointerEventTime().value_or(base::TimeTicks::Now());
}

class MoveWatch : public views::WidgetObserver {
 public:
  explicit MoveWatch(views::Widget* widget)
      : outline_(platform::WatchOutlineMoves(
            widget,
            base::BindRepeating(&MoveWatch::OutlineMoved, base::Unretained(this)))) {
    moves_.Window(widget->GetWindowBoundsInScreen().origin(), PointerTime());
    observation_.Observe(widget);
  }

  gfx::Vector2dF Velocity(base::TimeTicks released) const {
    return MiniPlayerReleaseVelocity(moves_.moves(), released);
  }
  gfx::Vector2dF LastMove(base::TimeTicks released) const {
    return MiniPlayerLastMove(moves_.moves(), released);
  }

  void OnWidgetBoundsChanged(views::Widget* widget, const gfx::Rect& bounds) override {
    moves_.Window(bounds.origin(), PointerTime());
  }
  void OnWidgetDestroying(views::Widget* widget) override { observation_.Reset(); }

 private:
  void OutlineMoved(const gfx::Point& at) { moves_.Outline(at, PointerTime()); }

  MiniPlayerMoves moves_;
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
  base::ScopedClosureRunner outline_;
};

class Settle : public ui::CompositorAnimationObserver, public views::WidgetObserver {
 public:
  void Start(views::Widget* widget, const gfx::Rect& rest, const gfx::Vector2dF& velocity) {
    Stop();
    const gfx::Rect from = widget->GetWindowBoundsInScreen();
    ui::Compositor* compositor = widget->GetCompositor();
    if (!compositor || gfx::Animation::PrefersReducedMotion()) {
      widget->SetBounds(rest);
      return;
    }
    widget_ = widget;
    compositor_ = compositor;
    rest_ = rest;
    offset_ = gfx::Vector2dF(from.x() - rest.x(), from.y() - rest.y());
    velocity_ = velocity;
    seconds_ = MiniPlayerSettleSeconds(offset_, velocity_);
    start_.reset();
    observation_.Observe(widget);
    compositor->AddAnimationObserver(this);
  }

  void Stop() {
    if (compositor_) {
      compositor_->RemoveAnimationObserver(this);
    }
    compositor_ = nullptr;
    widget_ = nullptr;
    observation_.Reset();
  }

  std::optional<gfx::Rect> Rest(const views::Widget* widget) const {
    return widget_ && widget_ == widget ? std::optional<gfx::Rect>(rest_) : std::nullopt;
  }

  void OnAnimationStep(base::TimeTicks now) override {
    if (!start_) {
      start_ = now;
    }
    const double seconds = (now - *start_).InSecondsF();
    gfx::Rect at = rest_;
    views::Widget* widget = widget_;
    if (seconds >= seconds_) {
      Stop();
    } else {
      at.Offset(gfx::ToRoundedVector2d(MiniPlayerSpring(offset_, velocity_, seconds)));
    }
    widget->SetBounds(at);
  }
  void OnCompositingShuttingDown(ui::Compositor* compositor) override { Stop(); }

  void OnWidgetDestroying(views::Widget* widget) override { Stop(); }

 private:
  raw_ptr<views::Widget> widget_ = nullptr;
  raw_ptr<ui::Compositor> compositor_ = nullptr;
  gfx::Rect rest_;
  gfx::Vector2dF offset_;
  gfx::Vector2dF velocity_;
  double seconds_ = 0;
  std::optional<base::TimeTicks> start_;
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
};

Settle& Settling() {
  static base::NoDestructor<Settle> settle;
  return *settle;
}

[[maybe_unused]] void LetGo(views::Widget* window, const MoveWatch& watch,
                            base::TimeTicks released) {
  const gfx::Rect bounds = window->GetWindowBoundsInScreen();
  const gfx::Vector2dF velocity = watch.Velocity(released);
  const std::optional<gfx::Rect> rest =
      MiniPlayerRest(bounds, velocity, watch.LastMove(released),
                     display::Screen::Get()->GetDisplayMatching(bounds).work_area());
  LOG(ERROR) << "browser: mini player let go at " << bounds.x() << " " << bounds.y()
             << " moving at " << std::lround(velocity.x()) << " " << std::lround(velocity.y())
             << (rest ? ", settling at " + base::NumberToString(rest->x()) + " " +
                            base::NumberToString(rest->y())
                      : std::string(", staying"));
  if (rest && *rest != bounds) {
    Settling().Start(window, *rest, velocity);
  }
}

constexpr char kLeftPref[] = "browser_core.mini_player_left";

std::optional<gfx::Rect> LastLeft() {
  const base::DictValue& left = g_browser_process->local_state()->GetDict(kLeftPref);
  const std::optional<int> x = left.FindInt("x");
  const std::optional<int> y = left.FindInt("y");
  const std::optional<int> width = left.FindInt("width");
  const std::optional<int> height = left.FindInt("height");
  if (!x || !y || !width || !height || *width <= 0 || *height <= 0) {
    return std::nullopt;
  }
  return gfx::Rect(*x, *y, *width, *height);
}

gfx::Rect Placed(VideoOverlayWindowViews* window,
                 const gfx::Rect& bounds,
                 bool shown,
                 const gfx::Rect& work_area) {
  if (g_made.get() != window) {
    g_made = window->GetWeakPtr();
    Watching().Watch(window);
  }
  gfx::Rect placed = bounds;
  if (shown && window->IsVisible()) {
    placed.AdjustToFit(work_area);
    return placed;
  }
  Settling().Stop();
  ++g_shows;
  g_pointer_in = false;
  placed = FirstMiniPlayerPlace(bounds.size(), LastLeft(), work_area);
  LOG(ERROR) << "browser: mini player placed at " << placed.x() << " " << placed.y() << " "
             << placed.width() << " " << placed.height() << " on " << work_area.x() << " "
             << work_area.y() << " " << work_area.width() << " " << work_area.height();
  return placed;
}

void Left(VideoOverlayWindowViews* window) {
  if (!window->IsVisible()) {
    return;
  }
  const gfx::Rect left = Settling().Rest(window).value_or(window->GetWindowBoundsInScreen());
  Settling().Stop();
  g_browser_process->local_state()->SetDict(kLeftPref, base::DictValue()
                                                           .Set("x", left.x())
                                                           .Set("y", left.y())
                                                           .Set("width", left.width())
                                                           .Set("height", left.height()));
  LOG(ERROR) << "browser: mini player left at " << left.x() << " " << left.y() << " "
             << left.width() << " " << left.height();
}

void Place(VideoOverlayWindowViews* window, gfx::Rect bounds) {
  bounds.AdjustToFit(display::Screen::Get()->GetDisplayMatching(bounds).work_area());
  window->SetBounds(bounds);
}

void Size(VideoOverlayWindowViews* window, float scale) {
  const gfx::Rect bounds = window->GetWindowBoundsInScreen();
  if (bounds.IsEmpty() || !(scale > 0)) {
    return;
  }
  const float shape = static_cast<float>(bounds.height()) / bounds.width();
  const gfx::Size least = window->GetMinimumSize();
  gfx::Size most = window->GetMaximumSize();
  most.SetToMax(least);
  float width = std::clamp(bounds.width() * scale, static_cast<float>(least.width()),
                           static_cast<float>(most.width()));
  width = std::clamp(width * shape, static_cast<float>(least.height()),
                     static_cast<float>(most.height())) /
          shape;
  const gfx::Size size(std::round(width), std::round(width * shape));
  gfx::Rect sized(size);
  sized.set_origin(bounds.CenterPoint() - gfx::Vector2d(size.width() / 2, size.height() / 2));
  Place(window, sized);
}

void Scrolled(VideoOverlayWindowViews* window, const gfx::Vector2dF& offset, int flags) {
  if (flags & kSizing) {
    Size(window, std::pow(kNotchScale, offset.y() / ui::MouseWheelEvent::kWheelDelta));
    return;
  }
  gfx::Rect bounds = window->GetWindowBoundsInScreen();
  bounds.Offset(gfx::ToRoundedVector2d(offset));
  Place(window, bounds);
}

bool OnEvent(VideoOverlayWindowViews* window, ui::Event* event) {
  switch (event->type()) {
    case ui::EventType::kMousewheel:
    case ui::EventType::kScroll:
    case ui::EventType::kGesturePinchUpdate:
    case ui::EventType::kMousePressed:
      Settling().Stop();
      break;
    default:
      break;
  }
  switch (event->type()) {
    case ui::EventType::kMousewheel:
      Scrolled(window, gfx::Vector2dF(event->AsMouseWheelEvent()->offset()), event->flags());
      break;
    case ui::EventType::kScroll:
      Scrolled(window,
               gfx::Vector2dF(event->AsScrollEvent()->x_offset(),
                              event->AsScrollEvent()->y_offset()),
               event->flags());
      break;
    case ui::EventType::kGesturePinchUpdate:
      Size(window, event->AsGestureEvent()->details().scale());
      break;
    case ui::EventType::kMousePressed: {
      g_pressed.reset();
#if BUILDFLAG(IS_MAC)
      g_give_back_to = std::exchange(g_took_from, 0);
#endif
      const ui::MouseEvent* mouse = event->AsMouseEvent();
      if (!mouse->IsOnlyLeftMouseButton()) {
        return false;
      }
      if (window->ControlsHitTestContainsPoint(mouse->location())) {
        LOG(ERROR) << "browser: mini player pressed on its controls";
        return false;
      }
      if (!(mouse->flags() & ui::EF_IS_DOUBLE_CLICK)) {
        g_pressed = mouse->location();
        LOG(ERROR) << "browser: mini player pressed at " << g_pressed->ToString();
        return false;
      }
      event->SetHandled();
      PictureInPictureWindowManager::GetInstance()->ExitPictureInPictureViaWindowUi(
          PictureInPictureWindowManager::UiBehavior::kCloseWindowAndFocusOpener);
      return true;
    }
    case ui::EventType::kMouseDragged: {
      const gfx::Point at = event->AsMouseEvent()->location();
      if (!g_pressed || !views::View::ExceededDragThreshold(at - *g_pressed)) {
        return false;
      }
      const gfx::Point press = *g_pressed;
      g_pressed.reset();
      event->SetHandled();
      LOG(ERROR) << "browser: mini player moving from " << press.ToString();
#if BUILDFLAG(IS_LINUX)
      platform::StartMove(window, press);
#else
      if (window->IsMoveLoopSupported()) {
        const base::WeakPtr<views::Widget> moved = window->GetWeakPtr();
        MoveWatch watch(window);
        window->RunMoveLoop(press.OffsetFromOrigin(), views::Widget::MoveLoopSource::kMouse,
                            views::Widget::MoveLoopEscapeBehavior::kDontHide);
        if (moved) {
          LetGo(moved.get(), watch, PointerTime());
#if BUILDFLAG(IS_MAC)
          GiveKeyboardBack(moved.get());
#endif
        }
      }
#endif
      return true;
    }
    case ui::EventType::kMouseReleased:
      g_pressed.reset();
#if BUILDFLAG(IS_MAC)
      GiveKeyboardBack(window);
#endif
      return false;
    case ui::EventType::kMouseEntered:
    case ui::EventType::kMouseMoved:
      if (!g_pointer_in) {
        g_pointer_in = true;
        LOG(ERROR) << "browser: mini player pointer in, controls "
                   << (window->AreControlsVisible() ? "shown" : "hidden");
      }
      return false;
    case ui::EventType::kMouseExited:
      g_pointer_in = false;
      return false;
    default:
      return false;
  }
  event->SetHandled();
  return true;
}

constexpr float kCornerRadius = 6;
constexpr SkColor kRim = SkColorSetA(SK_ColorWHITE, 0x2B);
constexpr SkColor kScrim = SkColorSetA(SK_ColorBLACK, 0x59);
constexpr int kButtonInset = 12;
constexpr gfx::Size kCloseSize(28, 28);
constexpr gfx::Size kBackSize(29, 28);
constexpr SkColor kButton = SkColorSetA(SK_ColorWHITE, 0x17);
constexpr float kButtonHover = 0.045f;

constexpr int kTitleGap = 8;
constexpr int kFaviconGap = 4;

constexpr int kRimId = 0x1b0;

void Restyle(views::View* button, const gfx::Size& size) {
  if (!button) {
    return;
  }
  button->SetSize(size);
  if (button->GetBackground()) {
    return;
  }
  button->SetBackground(views::CreateRoundedRectBackground(kButton, kCornerRadius));
  views::InstallRoundRectHighlightPathGenerator(button, gfx::Insets(), kCornerRadius);
  if (views::InkDrop::Get(button)) {
    views::InkDrop::Get(button)->SetHighlightOpacity(kButtonHover);
  }
}

template <typename T>
T* ChildOf(views::View* parent) {
  if (!parent) {
    return nullptr;
  }
  for (views::View* child : parent->children()) {
    if (T* found = views::AsViewClass<T>(child)) {
      return found;
    }
  }
  return nullptr;
}

views::Label* Origin(VideoOverlayWindowViews* window) {
  return ChildOf<views::Label>(window->GetTitleView());
}

views::View* PlaceTitle(VideoOverlayWindowViews* window,
                        const gfx::Size& size,
                        views::View* close) {
  views::View* minimize = ChildOf<OverlayWindowMinimizeButton>(window->GetControlsContainerView());
  const int middle = kButtonInset + kCloseSize.height() / 2;
  int end = size.width() - kButtonInset - kBackSize.width();
  if (minimize) {
    minimize->SetY(middle - minimize->height() / 2);
    if (minimize->GetVisible()) {
      end = std::min(end, minimize->x());
    }
  }
  views::View* title = window->GetTitleView();
  views::ImageView* favicon = ChildOf<views::ImageView>(title);
  views::Label* origin = Origin(window);
  if (!close || !favicon || !origin) {
    return minimize;
  }
  favicon->SetPosition(
      gfx::Point(close->bounds().right() + kTitleGap, middle - favicon->height() / 2));
  const int left = favicon->bounds().right() + kFaviconGap;
  origin->SetBounds(left, middle - origin->height() / 2, std::max(0, end - kTitleGap - left),
                    origin->height());
  title->SetBounds(0, 0, size.width(), 2 * kButtonInset + kCloseSize.height());
  return minimize;
}

void LaidOut(VideoOverlayWindowViews* window) {
  views::View* root = window->GetRootView();
  views::View* contents = window->GetContentsView();
  if (!root || !root->layer() || !contents) {
    return;
  }
#if !BUILDFLAG(IS_WIN)
  root->layer()->SetRoundedCornerRadius(gfx::RoundedCornersF(kCornerRadius));
  root->layer()->SetIsFastRoundedCorner(true);
#endif
  views::View* rim = contents->GetViewByID(kRimId);
  if (!rim) {
    rim = contents->AddChildView(std::make_unique<views::View>());
    rim->SetID(kRimId);
    rim->SetPaintToLayer();
    rim->layer()->SetFillsBoundsOpaquely(false);
    rim->SetCanProcessEventsWithinSubtree(false);
    rim->SetBorder(views::CreateRoundedRectBorder(1, kCornerRadius, kRim));
    window->GetControlsScrimView()->SetBackground(views::CreateSolidBackground(kScrim));
    window->GetControlsTopScrimView()->SetBackground(nullptr);
    window->GetControlsBottomScrimView()->SetBackground(nullptr);
  }
  const gfx::Size size = window->GetBounds().size();
  rim->SetBoundsRect(gfx::Rect(size));
  views::View* close = window->GetCloseControlsView();
  views::View* back = window->GetBackToTabControlsView();
  Restyle(close, kCloseSize);
  Restyle(back, kBackSize);
  if (close) {
    close->SetPosition(gfx::Point(kButtonInset, kButtonInset));
  }
  if (back) {
    back->SetPosition(gfx::Point(size.width() - kButtonInset - kBackSize.width(), kButtonInset));
  }
  views::View* minimize = PlaceTitle(window, size, close);
  views::View* origin = Origin(window);
  LOG(ERROR) << "browser: mini player look " << size.ToString() << " close "
             << (close ? close->bounds().ToString() : "none") << " back "
             << (back ? back->bounds().ToString() : "none") << " origin "
             << (origin ? origin->bounds().ToString() : "none") << " minimize "
             << (minimize && minimize->GetVisible() ? minimize->bounds().ToString() : "none");
}

class FloatingPageWatch : public PictureInPictureWindowManager::Observer,
                          public views::WidgetObserver {
 public:
  void OnEnterPictureInPicture() override {
    PictureInPictureWindowManager* manager = PictureInPictureWindowManager::GetInstance();
    content::WebContents* page = manager->GetChildWebContents();
    content::WebContents* opener = manager->GetWebContents();
    if (!page || !opener) {
      return;
    }
    Window* window = Window::Holding(Tab::IdOf(opener));
    views::Widget* widget = window ? window->widget() : nullptr;
    const display::Screen* screen = display::Screen::Get();
    std::string from;
    display::Display display;
    if (widget && widget->GetNativeWindow()) {
      from = "from a window at " + widget->GetWindowBoundsInScreen().ToString() +
             (widget->IsVisible() ? " shown" : " hidden");
      display = screen->GetDisplayNearestWindow(widget->GetNativeWindow());
    } else {
      from = "from no window";
      display = screen->GetDisplayForNewWindows();
    }
    from += display.is_valid() ? " on a display at " + display.bounds().ToString() +
                                     " with its work area at " + display.work_area().ToString()
                               : " with no display";
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&FloatingPageWatch::Made, base::Unretained(this),
                                  page->GetWeakPtr(), std::move(from)));
  }

  void OnWidgetBoundsChanged(views::Widget* widget, const gfx::Rect&) override {
    const gfx::Rect bounds = widget->GetWindowBoundsInScreen();
    if (bounds.origin() == placed_.origin()) {
      return;
    }
    observation_.Reset();
    LOG(ERROR) << "browser: floating page moved to " << bounds.ToString() << " on " << On(widget);
  }

  void OnWidgetDestroying(views::Widget* widget) override { observation_.Reset(); }

 private:
  void Made(base::WeakPtr<content::WebContents> page, const std::string& from) {
    views::Widget* widget =
        page ? views::Widget::GetTopLevelWidgetForNativeView(page->GetNativeView()) : nullptr;
    if (!widget) {
      LOG(ERROR) << "browser: floating page had no window a task after it asked, opened " << from;
      return;
    }
    placed_ = widget->GetWindowBoundsInScreen();
    observation_.Reset();
    observation_.Observe(widget);
    LOG(ERROR) << "browser: floating page placed at " << placed_.ToString() << " on " << On(widget)
               << (widget->IsVisible() ? ", shown" : ", not shown yet") << ", opened " << from;
  }

  static std::string On(views::Widget* widget) {
    const display::Display display =
        display::Screen::Get()->GetDisplayNearestWindow(widget->GetNativeWindow());
    return display.is_valid() ? "a display at " + display.bounds().ToString() +
                                    " with its work area at " + display.work_area().ToString()
                              : "no display";
  }

  gfx::Rect placed_;
  base::ScopedObservation<views::Widget, views::WidgetObserver> observation_{this};
};

FloatingPageWatch& FloatingPage() {
  static base::NoDestructor<FloatingPageWatch> watch;
  return *watch;
}

}

void SetUpMiniPlayer() {
  g_browser_core_mini_player_event = &OnEvent;
  g_browser_core_mini_player_place = &Placed;
  g_browser_core_mini_player_left = &Left;
  g_browser_core_mini_player_laid_out = &LaidOut;
}

void WatchFloatingPages() {
  PictureInPictureWindowManager::GetInstance()->AddObserver(&FloatingPage());
}

void RegisterMiniPlayerPrefs(PrefRegistrySimple* registry) {
  registry->RegisterDictionaryPref(kLeftPref);
}

bool MiniPlayerHasKeyboard() {
  return g_made && g_made->IsVisible() && g_made->IsActive();
}

int MiniPlayerShows() {
  return g_shows;
}

void CameBackTo(Window& window) {
  PictureInPictureWindowManager* manager = PictureInPictureWindowManager::GetInstance();
  content::WebContents* contents = manager->GetWebContents();
  if (!manager->IsInPictureInPicture() || !contents || manager->GetChildWebContents() ||
      Window::Showing(Tab::IdOf(contents)) != &window) {
    return;
  }
  LOG(ERROR) << "browser: mini player back in its tab";
  PictureInPictureWindowManager::ExitPictureInPictureSoon();
}

}
