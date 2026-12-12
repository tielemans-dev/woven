#include "browser_core/platform/window_views.h"

#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <memory>
#include <utility>
#include <vector>

#include "base/apple/foundation_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/scoped_observation.h"
#include "base/strings/stringprintf.h"
#include "base/task/sequenced_task_runner.h"
#include "base/time/time.h"
#include "browser_core/page_edge_strips.h"
#import "components/remote_cocoa/app_shim/bridged_content_view.h"
#include "content/public/browser/frame_shown.h"
#include "content/public/browser/page_screen_mac.h"
#include "content/public/browser/page_tile_mac.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/stretch_content_on_resize_mac.h"
#include "content/public/browser/web_contents.h"
#include "third_party/skia/include/core/SkColor.h"
#import "ui/base/cocoa/views_hostable.h"
#include "ui/compositor/compositor.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_observer.h"
#include "ui/events/base_event_utils.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rounded_corners_f.h"
#include "ui/gfx/geometry/transform.h"
#include "ui/views/widget/widget.h"

namespace browser_core::platform {
namespace {

// A page drawn in its window's compositor, as Chrome's tabs are (#4389): the page's
// ui::Layer sits under the window's, so showing it again makes no compositor of its own.
class PageLayer final : public ui::ViewsHostableView::Host {
 public:
  PageLayer(ui::ViewsHostableView* page, ui::Layer* window)
      : page_(page), layer_(ui::Layer::Create(ui::LAYER_NOT_DRAWN)) {
    layer_->SetName("BrowserCorePage");
    layer_->SetMasksToBounds(true);
    layer_->SetVisible(false);
    window->Add(layer_.get());
    page_->ViewsHostableAttach(this);
  }

  ~PageLayer() {
    if (page_) {
      page_->ViewsHostableDetach();
    }
  }

  ui::Layer* layer() { return layer_.get(); }
  bool In(ui::Layer* window) const { return page_ && layer_->parent() == window; }

  ui::Layer* GetUiLayer() const override { return layer_.get(); }
  remote_cocoa::mojom::Application* GetRemoteCocoaApplication() const override { return nullptr; }
  uint64_t GetNSViewId() const override { return 0; }
  void OnHostableViewDestroying() override {
    std::exchange(page_, nullptr)->ViewsHostableDetach();
    layer_->SetVisible(false);
  }
  base::ScopedClosureRunner CreateVideoCaptureLock() override { return {}; }

 private:
  raw_ptr<ui::ViewsHostableView> page_;
  std::unique_ptr<ui::Layer> layer_;
};

// Tells the window's view when the window's layer goes, as the window closes, so its pages leave
// the compositor that goes with it.
class WindowLayerWatch final : public ui::LayerObserver {
 public:
  WindowLayerWatch(ui::Layer* layer, base::OnceClosure gone) : gone_(std::move(gone)) {
    observation_.Observe(layer);
  }

  void LayerDestroyed(ui::Layer*) override {
    observation_.Reset();
    std::move(gone_).Run();
  }

 private:
  base::OnceClosure gone_;
  base::ScopedObservation<ui::Layer, ui::LayerObserver> observation_{this};
};

// Pages draw in their window's compositor (#4389). BROWSER_OWN_COMPOSITOR=1 gives each page its
// own again, a one-release opt-out.
bool SharedCompositor() {
  static const bool shared = !getenv("BROWSER_OWN_COMPOSITOR");
  return shared;
}

}  // namespace
}  // namespace browser_core::platform

@interface BrowserCorePageLayer : NSObject
@end

@implementation BrowserCorePageLayer {
 @public
  std::unique_ptr<browser_core::platform::PageLayer> _host;
}
@end

namespace browser_core::platform {
namespace {

const char kPageLayerKey = 0;

PageLayer* PageLayerOf(NSView* page) {
  BrowserCorePageLayer* held = objc_getAssociatedObject(page, &kPageLayerKey);
  return held ? held->_host.get() : nullptr;
}

// Takes the page out of its window's compositor, so it draws itself again, as in a tile.
void DetachPage(NSView* page) {
  if (page && objc_getAssociatedObject(page, &kPageLayerKey)) {
    objc_setAssociatedObject(page, &kPageLayerKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
}

// Puts the page in the window's compositor, out of any other window's.
void AttachPage(NSView* page, ui::Layer* window) {
  if (!window) {
    return;
  }
  if (PageLayer* held = PageLayerOf(page); held && held->In(window)) {
    return;
  }
  DetachPage(page);
  if (![page conformsToProtocol:@protocol(ViewsHostable)]) {
    return;
  }
  ui::ViewsHostableView* hostable = [(id<ViewsHostable>)page viewsHostableView];
  if (!hostable) {
    return;
  }
  BrowserCorePageLayer* held = [[BrowserCorePageLayer alloc] init];
  held->_host = std::make_unique<PageLayer>(hostable, window);
  objc_setAssociatedObject(page, &kPageLayerKey, held, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

gfx::RoundedCornersF CornersOf(NSView* view) {
  const CALayer* layer = view.layer;
  const float radius = layer.masksToBounds ? layer.cornerRadius : 0;
  const CACornerMask mask = layer.maskedCorners;
  const bool flipped = view.isFlipped;
  auto at = [&](CACornerMask top, CACornerMask bottom) {
    return (mask & (flipped ? top : bottom)) ? radius : 0.f;
  };
  return gfx::RoundedCornersF(at(kCALayerMinXMinYCorner, kCALayerMinXMaxYCorner),
                              at(kCALayerMaxXMinYCorner, kCALayerMaxXMaxYCorner),
                              at(kCALayerMaxXMaxYCorner, kCALayerMaxXMinYCorner),
                              at(kCALayerMinXMaxYCorner, kCALayerMinXMinYCorner));
}

}  // namespace
}  // namespace browser_core::platform

@interface BrowserCorePane : NSObject
@property(weak, nonatomic) NSView* page;
@property(weak, nonatomic) NSView* devtools;
@property(nonatomic) NSEdgeInsets insets;
@property(nonatomic) NSRect pageInDevTools;
@end

@implementation BrowserCorePane
@synthesize page = _page;
@synthesize devtools = _devtools;
@synthesize insets = _insets;
@synthesize pageInDevTools = _pageInDevTools;
@end

@interface BrowserCoreFocusRing : NSView
@end

@implementation BrowserCoreFocusRing
- (NSView*)hitTest:(NSPoint)point {
  return nil;
}
@end

@protocol BrowserCoreOcclusionChecker
+ (instancetype)sharedInstance;
- (void)performOcclusionStateUpdates;
@end

@protocol BrowserCoreOccludedWindow
- (BOOL)isOccluded;
@end

@interface BrowserCoreWindowView : NSView
@property(strong, nonatomic) NSView* uiView;
@property(copy, nonatomic) NSArray<BrowserCorePane*>* panes;
@property(nonatomic) NSUInteger focused;
@property(strong, nonatomic) BrowserCoreFocusRing* ring;
@property(strong, nonatomic) BrowserCorePane* sidePanel;
@property(strong, nonatomic) NSHashTable<NSView*>* leaving;
@property(strong, nonatomic) NSHashTable<NSView*>* awaited;
@property(nonatomic) NSUInteger holds;
@property(strong, nonatomic) CADisplayLink* leavingGoes API_AVAILABLE(macos(14.0));
@property(copy, nonatomic) void (^leavingGone)(void);
@property(nonatomic) double pageScale;
@property(nonatomic) BOOL little;
@property(nonatomic) ui::Layer* windowLayer;
@property(weak, nonatomic) NSView* compositorView;
@property(strong, nonatomic) NSHashTable<NSView*>* layered;
- (void)layOutPage;
- (void)layerPage:(NSView*)page;
- (void)shareWindowLayer:(ui::Layer*)layer;
- (void)arrangePageLayers;
- (void)scalePages;
- (void)letLeavingGo;
- (void)letLeavingGoAtNextFrame:(void (^)(void))gone;
- (void)keepLeaving;
@end

@implementation BrowserCoreWindowView {
  std::unique_ptr<browser_core::platform::WindowLayerWatch> _windowLayerWatch;
}
@synthesize uiView = _uiView;
@synthesize panes = _panes;
@synthesize focused = _focused;
@synthesize ring = _ring;
@synthesize sidePanel = _sidePanel;
@synthesize leaving = _leaving;
@synthesize awaited = _awaited;
@synthesize holds = _holds;
@synthesize leavingGoes = _leavingGoes;
@synthesize leavingGone = _leavingGone;
@synthesize pageScale = _pageScale;
@synthesize little = _little;
@synthesize windowLayer = _windowLayer;
@synthesize compositorView = _compositorView;
@synthesize layered = _layered;

- (BOOL)isFlipped {
  return YES;
}

- (NSView*)hitTest:(NSPoint)point {
  NSPoint local = [self convertPoint:point fromView:self.superview];
  const browser_core::EdgeSides sides = browser_core::SidebarEdge(
      self.little,
      self.window.windowTitlebarLayoutDirection == NSUserInterfaceLayoutDirectionRightToLeft);
  if (self.uiView && [self mouse:local inRect:self.bounds] &&
      browser_core::InPageEdgeStrip(local.x, NSWidth(self.bounds), browser_core::kPageEdgeStrip,
                                    sides)) {
    NSView* ui = [self.uiView hitTest:local];
    return ui ? ui : self.uiView;
  }
  NSView* hit = [super hitTest:point];
  if (!hit || self.leaving.count == 0) {
    return hit;
  }
  BOOL leaving = NO;
  for (NSView* page in self.leaving) {
    leaving = leaving || [hit isDescendantOf:page];
  }
  if (!leaving) {
    return hit;
  }
  for (NSView* subview in [self.subviews reverseObjectEnumerator]) {
    if (![self.leaving containsObject:subview]) {
      if (NSView* under = [subview hitTest:local]) {
        return under;
      }
    }
  }
  return self;
}

- (void)letLeavingGo {
  [self keepLeaving];
  for (NSView* page in self.leaving.allObjects) {
    if (page.superview == self) {
      [page removeFromSuperview];
    }
  }
  [self.leaving removeAllObjects];
  [self arrangePageLayers];
}

- (void)shareWindowLayer:(ui::Layer*)layer {
  self.windowLayer = layer;
  __weak BrowserCoreWindowView* weak_self = self;
  _windowLayerWatch = std::make_unique<browser_core::platform::WindowLayerWatch>(
      layer, base::BindOnce(^{
        BrowserCoreWindowView* view = weak_self;
        view.windowLayer = nullptr;
        for (NSView* page in view.layered.allObjects) {
          browser_core::platform::DetachPage(page);
        }
        [view.layered removeAllObjects];
      }));
}

- (void)layerPage:(NSView*)page {
  if (!self.windowLayer || !page) {
    return;
  }
  browser_core::platform::AttachPage(page, self.windowLayer);
  if (!self.layered) {
    self.layered = [NSHashTable weakObjectsHashTable];
  }
  [self.layered addObject:page];
}

// Mirrors the page views' frames, corners, order and scale onto their layers in the window's
// compositor. The views stay for input, focus and accessibility; they draw nothing once layered.
- (void)arrangePageLayers {
  ui::Layer* window = self.windowLayer;
  if (!window) {
    return;
  }
  NSMutableSet<NSView*>* scaled = [NSMutableSet set];
  for (BrowserCorePane* pane in self.panes) {
    for (NSView* view in @[ pane.page ?: NSNull.null, pane.devtools ?: NSNull.null ]) {
      if ([view isKindOfClass:NSView.class] && view.superview == self) {
        [scaled addObject:view];
      }
    }
  }
  CGRect frames = CGRectNull;
  for (NSView* view in scaled) {
    frames = CGRectUnion(frames, view.frame);
  }
  const double scale = self.pageScale > 0 ? self.pageScale : 1;
  const CGPoint about = CGRectIsNull(frames) ? CGPointZero
                                             : CGPointMake(CGRectGetMidX(frames), CGRectGetMidY(frames));
  for (NSView* page in self.layered.allObjects) {
    browser_core::platform::PageLayer* held = browser_core::platform::PageLayerOf(page);
    if (!held || !held->In(window)) {
      [self.layered removeObject:page];
      continue;
    }
    if (page.superview != self) {
      held->layer()->SetVisible(false);
    }
  }
  // Each property is set only when it changes, so a switch commits the window's layers once.
  std::vector<ui::Layer*> order;
  for (NSView* page in self.subviews) {
    browser_core::platform::PageLayer* held = browser_core::platform::PageLayerOf(page);
    if (!held || !held->In(window)) {
      continue;
    }
    ui::Layer* layer = held->layer();
    order.push_back(layer);
    const NSRect frame = page.frame;
    const gfx::Rect bounds(NSMinX(frame), NSMinY(frame), NSWidth(frame), NSHeight(frame));
    if (layer->bounds() != bounds) {
      layer->SetBounds(bounds);
    }
    const gfx::RoundedCornersF corners = browser_core::platform::CornersOf(page);
    if (layer->rounded_corner_radii() != corners) {
      layer->SetRoundedCornerRadius(corners);
      layer->SetIsFastRoundedCorner(true);
    }
    gfx::Transform transform;
    if (scale != 1 && [scaled containsObject:page]) {
      transform.Translate((1 - scale) * (about.x - NSMinX(frame)),
                          (1 - scale) * (about.y - NSMinY(frame)));
      transform.Scale(scale, scale);
    }
    if (layer->transform() != transform) {
      layer->SetTransform(transform);
    }
    if (layer->visible() != !page.hidden) {
      layer->SetVisible(!page.hidden);
    }
  }
  std::vector<ui::Layer*> stacked;
  for (ui::Layer* child : window->children()) {
    if (std::ranges::contains(order, child)) {
      stacked.push_back(child);
    }
  }
  if (stacked != order) {
    for (ui::Layer* layer : order) {
      window->StackAtTop(layer);
    }
  }
}

- (void)letLeavingGoAtNextFrame:(void (^)(void))gone {
  [self keepLeaving];
  if (@available(macOS 14, *)) {
    self.leavingGone = gone;
    self.leavingGoes = [self displayLinkWithTarget:self selector:@selector(nextFrame:)];
    [self.leavingGoes addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    return;
  }
  [self letLeavingGo];
  gone();
}

- (void)nextFrame:(CADisplayLink*)link API_AVAILABLE(macos(14.0)) {
  void (^gone)(void) = self.leavingGone;
  const bool any = self.leaving.count > 0;
  [self letLeavingGo];
  if (gone && any) {
    gone();
  }
}

- (void)keepLeaving {
  if (@available(macOS 14, *)) {
    [self.leavingGoes invalidate];
    self.leavingGoes = nil;
  }
  self.leavingGone = nil;
}

- (void)resizeSubviewsWithOldSize:(NSSize)oldSize {
  [super resizeSubviewsWithOldSize:oldSize];
  [self layOutPage];
}

- (NSRect)frameOf:(BrowserCorePane*)pane {
  NSRect bounds = self.bounds;
  NSEdgeInsets insets = pane.insets;
  return NSMakeRect(insets.left, insets.top, NSWidth(bounds) - insets.left - insets.right,
                    NSHeight(bounds) - insets.top - insets.bottom);
}

- (void)layOutPage {
  for (BrowserCorePane* pane in self.panes) {
    NSView* page = pane.page;
    if (page.superview != self) {
      continue;
    }
    NSRect frame = [self frameOf:pane];
    NSView* devtools = pane.devtools;
    if (devtools.superview != self) {
      page.frame = frame;
      continue;
    }
    devtools.frame = frame;
    page.frame = NSIntersectionRect(
        NSOffsetRect(pane.pageInDevTools, NSMinX(frame), NSMinY(frame)), frame);
  }
  if (self.ring.superview == self && self.focused < self.panes.count) {
    self.ring.frame = [self frameOf:self.panes[self.focused]];
  }
  if (self.sidePanel.page.superview == self) {
    self.sidePanel.page.frame = [self frameOf:self.sidePanel];
  }
  [self scalePages];
}

- (void)scalePages {
  NSMutableArray<CALayer*>* layers = [NSMutableArray array];
  for (BrowserCorePane* pane in self.panes) {
    for (NSView* view in @[ pane.page ?: NSNull.null, pane.devtools ?: NSNull.null ]) {
      if ([view isKindOfClass:NSView.class] && view.superview == self && view.layer) {
        [layers addObject:view.layer];
      }
    }
  }
  if (self.ring.superview == self && self.ring.layer) {
    [layers addObject:self.ring.layer];
  }
  CALayer* space = self.layer;
  auto frame = [space](CALayer* layer) { return [layer convertRect:layer.bounds toLayer:space]; };
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  CGRect frames = CGRectNull;
  for (CALayer* layer in layers) {
    layer.transform = CATransform3DIdentity;
    frames = CGRectUnion(frames, frame(layer));
  }
  const double scale = self.pageScale > 0 ? self.pageScale : 1;
  if (scale != 1 && !CGRectIsNull(frames)) {
    const CGPoint about = CGPointMake(CGRectGetMidX(frames), CGRectGetMidY(frames));
    for (CALayer* layer in layers) {
      const CGRect own = frame(layer);
      const CGPoint want = CGPointMake(about.x + scale * (CGRectGetMinX(own) - about.x),
                                       about.y + scale * (CGRectGetMinY(own) - about.y));
      const CATransform3D scaled = CATransform3DMakeScale(scale, scale, 1);
      layer.transform = scaled;
      const CGRect at = frame(layer);
      const double dx = want.x - CGRectGetMinX(at);
      const double dy = want.y - CGRectGetMinY(at);
      layer.transform = CATransform3DConcat(scaled, CATransform3DMakeTranslation(dx, dy, 0));
      if (std::abs(CGRectGetMinY(frame(layer)) - want.y) > 0.5) {
        layer.transform = CATransform3DConcat(scaled, CATransform3DMakeTranslation(dx, -dy, 0));
      }
    }
  }
  [CATransaction commit];
  [self arrangePageLayers];
}
@end

@interface BrowserCoreTileView : NSView
@property(nonatomic) BOOL takesWheel;
@end

@implementation BrowserCoreTileView
@synthesize takesWheel = _takesWheel;

- (BOOL)isFlipped {
  return YES;
}

- (NSView*)hitTest:(NSPoint)point {
  if (self.takesWheel && NSApp.currentEvent.type == NSEventTypeScrollWheel) {
    return [super hitTest:point];
  }
  return nil;
}
@end

@interface BrowserCoreTileScale : NSView
@end

@implementation BrowserCoreTileScale
- (BOOL)isFlipped {
  return YES;
}
@end

namespace browser_core::platform {

namespace {

BridgedContentView* ContentView(views::Widget* widget) {
  return base::apple::ObjCCastStrict<BridgedContentView>(
      widget->GetNativeWindow().GetNativeNSWindow().contentView);
}

BrowserCoreWindowView* WindowView(views::Widget* widget) {
  return base::apple::ObjCCastStrict<BrowserCoreWindowView>(ContentView(widget).embeddedView);
}

BrowserCoreTileView* TileOf(NSView* page) {
  return base::apple::ObjCCast<BrowserCoreTileView>(page.superview.superview);
}

void Unhide(NSView* view, bool hidden) {
  view.autoresizingMask = NSViewNotSizable;
  view.hidden = hidden;
  view.wantsLayer = YES;
}

void RoundCorners(NSView* view, double radius, CACornerMask corners) {
  view.layer.cornerCurve = kCACornerCurveContinuous;
  view.layer.cornerRadius = radius;
  view.layer.maskedCorners = corners;
  view.layer.masksToBounds = radius > 0 && corners;
}

CACornerMask CornersReached(NSView* view, NSRect rect, NSSize frame) {
  const bool left = NSMinX(rect) <= 0;
  const bool right = NSMaxX(rect) >= frame.width;
  const bool top = NSMinY(rect) <= 0;
  const bool bottom = NSMaxY(rect) >= frame.height;
  const bool min_y = view.isFlipped ? top : bottom;
  const bool max_y = view.isFlipped ? bottom : top;
  return (left && min_y ? kCALayerMinXMinYCorner : 0) |
         (right && min_y ? kCALayerMaxXMinYCorner : 0) |
         (left && max_y ? kCALayerMinXMaxYCorner : 0) |
         (right && max_y ? kCALayerMaxXMaxYCorner : 0);
}

void UpdateOcclusion(NSWindow* window) {
  if (![window respondsToSelector:@selector(isOccluded)] ||
      ![static_cast<id<BrowserCoreOccludedWindow>>(window) isOccluded]) {
    return;
  }
  Class<BrowserCoreOcclusionChecker> checker = NSClassFromString(@"WindowOcclusionCheckerMac");
  [[checker sharedInstance] performOcclusionStateUpdates];
}

constexpr base::TimeDelta kLeavingAtMost = base::Seconds(1);

void HoldLeaving(BrowserCoreWindowView* view,
                 base::span<const Pane> panes,
                 NSSet<NSView*>* arrivals) {
  const NSUInteger hold = ++view.holds;
  const base::TimeTicks since = base::TimeTicks::Now();
  fprintf(stderr, "browser: switch keeps the page it left\n");
  [view keepLeaving];
  __weak BrowserCoreWindowView* weak_view = view;
  for (const Pane& pane : panes) {
    NSView* page_view = pane.page.GetNativeNSView();
    if (![arrivals containsObject:page_view]) {
      continue;
    }
    [view.awaited addObject:page_view];
    __weak NSView* weak_page = page_view;
    content::CallWhenFrameShown(pane.widget, base::BindOnce(^{
      BrowserCoreWindowView* shown_in = weak_view;
      if (NSView* drawn = weak_page) {
        [shown_in.awaited removeObject:drawn];
      }
      if (shown_in.awaited.count == 0 && shown_in.leaving.count > 0) {
        [shown_in letLeavingGoAtNextFrame:^{
          fprintf(stderr, "browser: switch let the page it left go after %.1f ms\n",
                  (base::TimeTicks::Now() - since).InMillisecondsF());
        }];
      }
    }));
  }
  base::SequencedTaskRunner::GetCurrentDefault()->PostDelayedTask(
      FROM_HERE, base::BindOnce(^{
        BrowserCoreWindowView* shown_in = weak_view;
        if (shown_in.holds == hold && (shown_in.leaving.count > 0 || shown_in.leavingGone)) {
          fprintf(stderr, "browser: switch let the page it left go at the limit\n");
          [shown_in.awaited removeAllObjects];
          [shown_in letLeavingGo];
        }
      }),
      kLeavingAtMost);
}

bool SamePages(NSArray<BrowserCorePane*>* shown, base::span<const Pane> panes) {
  if (shown.count != panes.size()) {
    return false;
  }
  for (size_t i = 0; i < panes.size(); ++i) {
    if (shown[i].page != panes[i].page.GetNativeNSView()) {
      return false;
    }
  }
  return true;
}

constexpr CACornerMask kAllCorners = kCALayerMinXMinYCorner | kCALayerMaxXMinYCorner |
                                     kCALayerMinXMaxYCorner | kCALayerMaxXMaxYCorner;

}

void AddWindowViews(views::Widget* widget, void* ui_view) {
  BridgedContentView* content = ContentView(widget);
  BrowserCoreWindowView* view = [[BrowserCoreWindowView alloc] initWithFrame:content.bounds];
  view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  if (NSView* ui = (__bridge NSView*)ui_view) {
    ui.frame = view.bounds;
    ui.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [view addSubview:ui];
    view.uiView = ui;
  }
  [content addSubview:view];
  content.embeddedView = view;
  if (!SharedCompositor() || !widget->GetLayer()) {
    return;
  }
  // The window's compositor draws in the bridge's ViewsCompositorSuperview, under every other
  // view. Pages drawn in it must be over the UI view, so it moves there; it takes no input.
  for (NSView* subview in content.subviews) {
    if ([subview isKindOfClass:NSClassFromString(@"ViewsCompositorSuperview")]) {
      [subview removeFromSuperview];
      subview.frame = view.bounds;
      subview.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
      [view addSubview:subview positioned:NSWindowAbove relativeTo:view.uiView];
      view.compositorView = subview;
      [view shareWindowLayer:widget->GetLayer()];
      widget->GetLayer()->SetFillsBoundsOpaquely(false);
      widget->GetCompositor()->SetBackgroundColor(SK_ColorTRANSPARENT);
      fprintf(stderr, "browser: pages share the window's compositor\n");
      break;
    }
  }
}

void SetLittle(views::Widget* widget, bool little) {
  WindowView(widget).little = little;
}

void ShowPages(views::Widget* widget,
               base::span<const Pane> panes,
               double corner_radius,
               size_t focused,
               uint32_t ring_color,
               std::optional<SidePanelPage> side_panel) {
  BrowserCoreWindowView* view = WindowView(widget);
  const bool had_page = view.panes.count > 0;
  NSMutableSet<NSView*>* staying = [NSMutableSet set];
  for (const Pane& pane : panes) {
    [staying addObject:pane.page.GetNativeNSView()];
    if (pane.devtools) {
      [staying addObject:pane.devtools->view.GetNativeNSView()];
    }
  }
  NSView* panel_view = side_panel ? side_panel->page.GetNativeNSView() : nil;
  if (panel_view) {
    [staying addObject:panel_view];
  }
  const bool hidden = !widget->IsVisible();
  if (!view.leaving) {
    view.leaving = [NSHashTable weakObjectsHashTable];
    view.awaited = [NSHashTable weakObjectsHashTable];
  }
  for (NSView* page in view.leaving.allObjects) {
    if ([staying containsObject:page]) {
      [view.leaving removeObject:page];
    }
  }
  for (NSView* page in view.awaited.allObjects) {
    if (![staying containsObject:page]) {
      [view.awaited removeObject:page];
    }
  }
  NSMutableSet<NSView*>* arrivals = [NSMutableSet set];
  for (const Pane& pane : panes) {
    NSView* page_view = pane.page.GetNativeNSView();
    if (!hidden && pane.widget && page_view.superview != view) {
      [arrivals addObject:page_view];
    }
  }
  const bool arriving = arrivals.count > 0;
  if (hidden || !SamePages(view.panes, panes)) {
    [view keepLeaving];
  }
  NSWindow* window = view.window;
  for (NSView* subview in [view.subviews copy]) {
    if (subview == view.uiView || subview == view.ring || subview == view.compositorView ||
        [staying containsObject:subview]) {
      continue;
    }
    const bool kept = [view.leaving containsObject:subview];
    // With pages in the window's compositor, one frame draws both, so nothing is held.
    if (view.windowLayer || (!arriving && !(kept && (view.awaited.count > 0 || view.leavingGone)))) {
      [view.leaving removeObject:subview];
      [subview removeFromSuperview];
      continue;
    }
    if (!kept) {
      [view.leaving addObject:subview];
      NSView* keyboard = base::apple::ObjCCast<NSView>(window.firstResponder);
      if ([keyboard isDescendantOf:subview]) {
        [window makeFirstResponder:nil];
      }
    }
  }
  const bool holding = arriving && view.leaving.count > 0;
  NSView* lowest_leaving = nil;
  for (NSView* subview in view.subviews) {
    if ([view.leaving containsObject:subview]) {
      lowest_leaving = subview;
      break;
    }
  }
  NSRect bounds = view.bounds;
  auto insets = [&](const gfx::Rect& frame) {
    NSRect rect = frame.ToCGRect();
    return NSEdgeInsetsMake(NSMinY(rect), NSMinX(rect), NSHeight(bounds) - NSMaxY(rect),
                            NSWidth(bounds) - NSMaxX(rect));
  };
  NSMutableArray<BrowserCorePane*>* shown = [NSMutableArray array];
  for (const Pane& pane : panes) {
    NSView* page_view = pane.page.GetNativeNSView();
    NSView* devtools_view = pane.devtools ? pane.devtools->view.GetNativeNSView() : nil;
    BrowserCorePane* record = [[BrowserCorePane alloc] init];
    record.page = page_view;
    record.devtools = devtools_view;
    [view layerPage:page_view];
    [view layerPage:devtools_view];
    Unhide(page_view, hidden);
    if (devtools_view) {
      Unhide(devtools_view, hidden);
      RoundCorners(devtools_view, corner_radius, kAllCorners);
      record.pageInDevTools = pane.devtools->page_frame.ToCGRect();
      RoundCorners(page_view, corner_radius,
                   CornersReached(page_view, record.pageInDevTools, pane.frame.size().ToCGSize()));
      if (devtools_view.superview != view) {
        [view addSubview:devtools_view positioned:NSWindowAbove relativeTo:view.uiView];
      }
    } else {
      RoundCorners(page_view, corner_radius, kAllCorners);
    }
    if (page_view.superview != view) {
      BrowserCoreTileView* tile = TileOf(page_view);
      if (lowest_leaving) {
        [view addSubview:page_view positioned:NSWindowBelow relativeTo:lowest_leaving];
      } else {
        [view addSubview:page_view];
      }
      [tile removeFromSuperview];
    }
    if (devtools_view) {
      NSArray<NSView*>* subviews = view.subviews;
      const bool page_over =
          [subviews indexOfObject:page_view] > [subviews indexOfObject:devtools_view];
      if (page_over == pane.devtools->page_under) {
        [view addSubview:page_view
              positioned:pane.devtools->page_under ? NSWindowBelow : NSWindowAbove
              relativeTo:devtools_view];
      }
    }
    record.insets = insets(pane.frame);
    [shown addObject:record];
  }
  if (panel_view) {
    BrowserCorePane* record = [[BrowserCorePane alloc] init];
    record.page = panel_view;
    record.insets = insets(side_panel->frame);
    [view layerPage:panel_view];
    Unhide(panel_view, hidden);
    RoundCorners(panel_view, corner_radius,
                 panel_view.isFlipped ? kCALayerMinXMaxYCorner | kCALayerMaxXMaxYCorner
                                      : kCALayerMinXMinYCorner | kCALayerMaxXMinYCorner);
    if (panel_view.superview != view) {
      [view addSubview:panel_view];
    }
    view.sidePanel = record;
  } else {
    view.sidePanel = nil;
  }
  view.panes = shown;
  view.focused = focused;
  if (shown.count > 1) {
    if (!view.ring) {
      view.ring = [[BrowserCoreFocusRing alloc] init];
      view.ring.wantsLayer = YES;
      view.ring.layer.borderWidth = 2;
    }
    view.ring.layer.cornerCurve = kCACornerCurveContinuous;
    view.ring.layer.cornerRadius = corner_radius;
    view.ring.layer.borderColor = [NSColor colorWithSRGBRed:((ring_color >> 16) & 0xff) / 255.0
                                                      green:((ring_color >> 8) & 0xff) / 255.0
                                                       blue:(ring_color & 0xff) / 255.0
                                                      alpha:1]
                                      .CGColor;
    if (view.subviews.lastObject != view.ring) {
      [view addSubview:view.ring positioned:NSWindowAbove relativeTo:nil];
    }
  } else {
    [view.ring removeFromSuperview];
  }
  [view layOutPage];
  if ((!had_page && !panes.empty()) || arriving) {
    UpdateOcclusion(view.window);
  }
  if (holding) {
    HoldLeaving(view, panes, arrivals);
  }
}

void ScalePages(views::Widget* widget, double scale) {
  BrowserCoreWindowView* view = WindowView(widget);
  view.pageScale = scale;
  [view scalePages];
}

double PointsPerDip(views::Widget*) {
  return 1;
}

gfx::PointF LaidOutPagePoint(gfx::NativeView, const gfx::PointF& point) {
  return point;
}

void HoldPagesForResize(views::Widget*) {}

bool PagesHeldForResize(views::Widget*) {
  return false;
}

void HidePages(views::Widget* widget) {
  BrowserCoreWindowView* view = WindowView(widget);
  for (BrowserCorePane* pane in view.panes) {
    pane.page.hidden = YES;
    pane.devtools.hidden = YES;
  }
  view.sidePanel.page.hidden = YES;
  [view.awaited removeAllObjects];
  [view letLeavingGo];
}

void ShowPageIn(views::Widget*,
                gfx::NativeView page,
                void* view,
                const gfx::Rect& frame,
                double corner_radius,
                base::OnceClosure) {
  NSView* holder = (__bridge NSView*)view;
  NSView* page_view = page.GetNativeNSView();
  if (!holder || !page_view) {
    return;
  }
  DetachPage(page_view);
  Unhide(page_view, false);
  RoundCorners(page_view, corner_radius, kAllCorners);
  if (page_view.superview != holder) {
    [holder addSubview:page_view];
  }
  NSRect rect = frame.ToCGRect();
  if (!holder.isFlipped) {
    rect.origin.y = NSHeight(holder.bounds) - NSMaxY(rect);
  }
  page_view.frame = rect;
  UpdateOcclusion(holder.window);
}

void DrawPageIn(views::Widget*, gfx::NativeView, float, const gfx::PointF&, float) {}

namespace {

void FitTile(NSView* tile, NSView* page) {
  NSView* scale = page.superview;
  const NSSize own = page.frame.size;
  const NSSize shown = tile.bounds.size;
  if (own.width <= 0 || shown.width <= 0) {
    return;
  }
  const NSRect frame = NSMakeRect(0, 0, shown.width, shown.height);
  if (!NSEqualRects(scale.frame, frame)) {
    scale.frame = frame;
  }
  const NSSize bounds = NSMakeSize(own.width, shown.height * own.width / shown.width);
  if (!NSEqualSizes(scale.bounds.size, bounds)) {
    [scale setBoundsSize:bounds];
  }
}

}

bool CanTile() {
  return true;
}

void ShowTile(content::WebContents* contents,
              void* view,
              const gfx::Rect& frame,
              double corner_radius,
              bool takes_wheel) {
  NSView* holder = (__bridge NSView*)view;
  NSView* page_view = contents->GetNativeView().GetNativeNSView();
  if (!holder || !page_view) {
    return;
  }
  DetachPage(page_view);
  BrowserCoreTileView* tile = TileOf(page_view);
  if (!tile && page_view.superview) {
    [page_view removeFromSuperview];
  }
  content::SetPageTile(contents, true);
  const bool placed = !tile || tile.superview != holder;
  if (!tile) {
    tile = [[BrowserCoreTileView alloc] initWithFrame:NSZeroRect];
    tile.wantsLayer = YES;
    NSView* scale = [[BrowserCoreTileScale alloc] initWithFrame:NSZeroRect];
    scale.autoresizingMask = NSViewNotSizable;
    [tile addSubview:scale];
    Unhide(page_view, false);
    [page_view setFrameOrigin:NSZeroPoint];
    [scale addSubview:page_view];
  }
  if (tile.superview != holder) {
    [holder addSubview:tile];
    tile.autoresizingMask = holder.isFlipped ? NSViewNotSizable : NSViewMinYMargin;
  }
  tile.takesWheel = takes_wheel;
  RoundCorners(tile, corner_radius, kAllCorners);
  tile.layer.masksToBounds = YES;
  NSRect rect = frame.ToCGRect();
  if (!holder.isFlipped) {
    rect.origin.y = NSHeight(holder.bounds) - NSMaxY(rect);
  }
  tile.frame = rect;
  FitTile(tile, page_view);
  if (placed) {
    UpdateOcclusion(holder.window);
  }
}

void ResizeTilePage(content::WebContents* contents, const gfx::Size& size) {
  NSView* page_view = contents->GetNativeView().GetNativeNSView();
  BrowserCoreTileView* tile = page_view ? TileOf(page_view) : nil;
  content::RenderWidgetHostView* widget = contents->GetRenderWidgetHostView();
  if (!tile || !widget) {
    contents->Resize(gfx::Rect(size));
    return;
  }
  const NSSize own = NSMakeSize(size.width(), size.height());
  if (NSEqualSizes(page_view.frame.size, own)) {
    return;
  }
  NSView* scale = page_view.superview;
  [scale setBoundsSize:scale.frame.size];
  content::SetPageTile(contents, false);
  [page_view setFrameSize:own];
  NSView* view = widget->GetNativeView().GetNativeNSView();
  if (view.superview == page_view && !NSEqualRects(view.frame, page_view.bounds)) {
    view.frame = page_view.bounds;
  }
  content::SetPageTile(contents, true);
  FitTile(tile, page_view);
}

void GiveAgentPageScreenOf(content::WebContents* contents, views::Widget* window) {
  content::SetPageScreenWindow(contents, window ? window->GetNativeWindow() : gfx::NativeWindow());
}

std::string DescribeTile(content::WebContents* contents) {
  NSView* page_view = contents->GetNativeView().GetNativeNSView();
  BrowserCoreTileView* tile = page_view ? TileOf(page_view) : nil;
  content::RenderWidgetHostView* widget = contents->GetRenderWidgetHostView();
  if (!tile || !widget || !tile.superview) {
    return {};
  }
  NSRect at = tile.frame;
  if (!tile.superview.isFlipped) {
    at.origin.y = NSHeight(tile.superview.bounds) - NSMaxY(at);
  }
  const NSSize page = page_view.frame.size;
  return base::StringPrintf("page %gx%g dsf %g in tile %gx%g at (%g,%g) window scale %g",
                            page.width, page.height, widget->GetDeviceScaleFactor(),
                            NSWidth(at), NSHeight(at), NSMinX(at), NSMinY(at),
                            tile.window ? tile.window.backingScaleFactor : 0.0);
}

void EndTile(content::WebContents* contents, bool leaves_window) {
  NSView* page_view = contents->GetNativeView().GetNativeNSView();
  BrowserCoreTileView* tile = TileOf(page_view);
  if (tile && leaves_window) {
    [page_view removeFromSuperview];
    [tile removeFromSuperview];
  }
  content::SetPageTile(contents, false);
  if (leaves_window) {
    content::UpdatePageVisibility(contents);
  }
}

void PlacedOutOfTile(content::WebContents* contents) {
  NSView* page_view = contents->GetNativeView().GetNativeNSView();
  if (BrowserCoreTileView* tile = TileOf(page_view)) {
    [page_view removeFromSuperview];
    [tile removeFromSuperview];
  }
  content::UpdatePageVisibility(contents);
}

void ParkTile(content::WebContents* contents) {
  BrowserCoreTileView* tile = TileOf(contents->GetNativeView().GetNativeNSView());
  if (!tile) {
    return;
  }
  NSRect frame = tile.frame;
  frame.size = NSZeroSize;
  tile.frame = frame;
  tile.takesWheel = NO;
}

void HideTile(content::WebContents* contents, bool hidden) {
  TileOf(contents->GetNativeView().GetNativeNSView()).alphaValue = hidden ? 0 : 1;
}

void TilePageChanged(content::WebContents* contents) {
  NSView* page_view = contents->GetNativeView().GetNativeNSView();
  content::RenderWidgetHostView* widget = contents->GetRenderWidgetHostView();
  if (!TileOf(page_view) || !widget) {
    return;
  }
  NSView* view = widget->GetNativeView().GetNativeNSView();
  if (view.superview == page_view && !NSEqualRects(view.frame, page_view.bounds)) {
    view.frame = page_view.bounds;
  }
}

bool FocusSettledOnActivation() {
  return false;
}

void PassPointerThrough(views::Widget*) {
}

void FloatOverOtherApps(views::Widget* widget) {
  widget->SetActivationIndependence(true);
  widget->SetCanAppearInExistingFullscreenSpaces(true);
  // Independence also turns off canHide, so ⌘H would leave the window on screen.
  widget->GetNativeWindow().GetNativeNSWindow().canHide = YES;
}

bool OnOtherSpace(views::Widget* widget) {
  NSWindow* window = widget->GetNativeWindow().GetNativeNSWindow();
  return window.visible && !window.onActiveSpace;
}

base::ScopedClosureRunner WatchSpaceSwitches(base::RepeatingClosure switched) {
  NSNotificationCenter* center = NSWorkspace.sharedWorkspace.notificationCenter;
  id observer = [center addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification
                                    object:nil
                                     queue:NSOperationQueue.mainQueue
                                usingBlock:^(NSNotification*) {
                                  switched.Run();
                                }];
  return base::ScopedClosureRunner(base::BindOnce(
      [](NSNotificationCenter* center, id observer) { [center removeObserver:observer]; }, center,
      observer));
}

bool AppIsActive() {
  return NSApp.active;
}

void WhenAppActive(base::OnceClosure active) {
  auto run = std::make_shared<base::OnceClosure>(std::move(active));
  __block id observer = nil;
  observer = [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidBecomeActiveNotification
                  object:NSApp
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification*) {
                [NSNotificationCenter.defaultCenter removeObserver:observer];
                observer = nil;
                std::move(*run).Run();
              }];
}

base::ScopedClosureRunner WatchOutlineMoves(views::Widget*,
                                            base::RepeatingCallback<void(const gfx::Point&)>) {
  return base::ScopedClosureRunner();
}

std::optional<base::TimeTicks> PointerEventTime() {
  NSEvent* event = NSApp.currentEvent;
  constexpr NSEventMask kPointer = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseDragged |
                                   NSEventMaskLeftMouseUp | NSEventMaskMouseMoved;
  if (!event || !(NSEventMaskFromType(event.type) & kPointer)) {
    return std::nullopt;
  }
  return ui::EventTimeStampFromSeconds(event.timestamp);
}

bool PageDialogsInOwnWindow() {
  return false;
}

bool KeyboardForPage(views::Widget* widget) {
  NSWindow* window = widget->GetNativeWindow().GetNativeNSWindow();
  if (window.firstResponder == window || window.firstResponder == window.contentView) {
    return true;
  }
  BrowserCoreWindowView* view = WindowView(widget);
  NSView* focused = base::apple::ObjCCast<NSView>(window.firstResponder);
  if (![focused isDescendantOf:view] || [focused isDescendantOf:view.uiView]) {
    return false;
  }
  for (BrowserCorePane* pane in view.panes) {
    if (pane.devtools && [focused isDescendantOf:pane.devtools]) {
      return false;
    }
  }
  return !view.sidePanel || ![focused isDescendantOf:view.sidePanel.page];
}

void ReleaseKeyboard(views::Widget* widget) {
  [widget->GetNativeWindow().GetNativeNSWindow() makeFirstResponder:nil];
}

bool EndKeyboardLoans(views::Widget*) {
  return false;
}

bool OverlayHasKeyboard(views::Widget* widget) {
  if (!widget) {
    return false;
  }
  NSWindow* window = widget->GetNativeWindow().GetNativeNSWindow();
  for (NSWindow* over = NSApp.keyWindow.parentWindow; over; over = over.parentWindow) {
    if (over == window) {
      return true;
    }
  }
  return false;
}

void WhenOverlayLetsGo(views::Widget* widget, base::OnceClosure let_go) {
  NSWindow* overlay = NSApp.keyWindow;
  if (!overlay) {
    return;
  }
  auto held = std::make_shared<base::OnceClosure>(std::move(let_go));
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  __block id observer = [center addObserverForName:NSWindowDidResignKeyNotification
                                            object:overlay
                                             queue:nil
                                        usingBlock:^(NSNotification*) {
                                          [center removeObserver:observer];
                                          observer = nil;
                                          base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
                                              FROM_HERE, std::move(*held));
                                        }];
}

void KeepKeyboard(views::Widget* widget, base::OnceClosure change) {
  NSWindow* window = widget->GetNativeWindow().GetNativeNSWindow();
  NSResponder* had = window.firstResponder;
  std::move(change).Run();
  NSView* had_view = base::apple::ObjCCast<NSView>(had);
  if (window.firstResponder != had && (had == window || had_view.window == window)) {
    [window makeFirstResponder:had];
  }
}

void StretchOnResize(content::RenderWidgetHostView* view, bool stretch) {
  content::SetStretchContentOnResize(view, stretch);
}

base::ScopedClosureRunner DrawUnseen(views::Widget*, gfx::NativeView) {
  return base::ScopedClosureRunner();
}

}
