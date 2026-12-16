#import <AVFoundation/AVFoundation.h>
#import <Cocoa/Cocoa.h>
#import <CoreServices/CoreServices.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/QuartzCore.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <VideoToolbox/VideoToolbox.h>
#import <Vision/Vision.h>
#import <objc/runtime.h>

#include <dlfcn.h>
#include <execinfo.h>
#include <pthread.h>
#include <sys/sysctl.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cmath>
#include <initializer_list>
#include <iterator>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "../host.h"

static bool Checked() {
  static const bool checked = getenv("BROWSER_DRIVE") || getenv("BROWSER_CHECK");
  return checked;
}

static CGDirectDisplayID ReadStageDisplay() {
  const char* named = getenv("HEADLESS_STAGE_DISPLAY");
  if (!named) {
    return 0;
  }
  char* end = nullptr;
  errno = 0;
  const unsigned long long display = strtoull(named, &end, 10);
  if (!isdigit(static_cast<unsigned char>(named[0])) || *end || errno || display == 0 ||
      display > UINT32_MAX) {
    fprintf(stderr, "browser: HEADLESS_STAGE_DISPLAY names no display, so woven stays closed\n");
    _exit(1);
  }
  return static_cast<CGDirectDisplayID>(display);
}

static CGDirectDisplayID StageDisplay() {
  static const CGDirectDisplayID display = ReadStageDisplay();
  return display;
}

bool HostStaged() {
  return StageDisplay() != 0;
}

static NSScreen* StageScreen() {
  for (NSScreen* screen in NSScreen.screens) {
    if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == StageDisplay()) {
      return screen;
    }
  }
  return nil;
}

[[noreturn]] static void LeaveWithoutStage() {
  fprintf(stderr, "browser: display %u to stage on is gone, so woven quits\n", StageDisplay());
  for (NSWindow* window in NSApp.windows) {
    [window orderOut:nil];
  }
  _exit(1);
}

NSScreen* HostStageScreen() {
  NSScreen* stage = StageScreen();
  if (!stage) {
    LeaveWithoutStage();
  }
  return stage;
}

static NSRect OnStage(NSRect frame) {
  const NSRect stage = HostStageScreen().frame;
  const CGFloat width = std::min(NSWidth(frame), NSWidth(stage));
  const CGFloat height = std::min(NSHeight(frame), NSHeight(stage));
  return NSMakeRect(std::clamp(NSMinX(frame), NSMinX(stage), NSMaxX(stage) - width),
                    std::clamp(NSMinY(frame), NSMinY(stage), NSMaxY(stage) - height), width,
                    height);
}

bool HostIsMenuWindow(NSWindow* window);

namespace {
bool (*g_dragged)(void*, int, double, double, const host_dragged*, size_t);
}

@interface HostFileDragSource : NSObject <NSDraggingSource>
@property(nonatomic) void (*ended)(bool);
@end

@implementation HostFileDragSource
@synthesize ended = _ended;

- (NSDragOperation)draggingSession:(NSDraggingSession*)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
  return NSDragOperationCopy;
}

- (void)draggingSession:(NSDraggingSession*)session
           endedAtPoint:(NSPoint)point
              operation:(NSDragOperation)operation {
  self.ended(operation != NSDragOperationNone);
}
@end

static NSPasteboardType const kTabDragType = @"dev.ilo.browser.tab";

@interface HostTabDragSource : NSObject <NSDraggingSource>
@property(nonatomic) void (*ended)(uint64_t, int, bool, double, double);
@property(nonatomic) uint64_t tab;
@end

@implementation HostTabDragSource
@synthesize ended = _ended;
@synthesize tab = _tab;

- (NSDragOperation)draggingSession:(NSDraggingSession*)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
  return context == NSDraggingContextWithinApplication ? NSDragOperationMove : NSDragOperationNone;
}

- (void)draggingSession:(NSDraggingSession*)session
           endedAtPoint:(NSPoint)point
              operation:(NSDragOperation)operation {
  const double y = NSHeight(NSScreen.screens.firstObject.frame) - point.y;
  NSEvent* event = NSApp.currentEvent;
  const bool escape = event.type == NSEventTypeKeyDown && event.keyCode == 53;
  const int how = operation != NSDragOperationNone ? HOST_TAB_TAKEN
                  : escape                         ? HOST_TAB_CANCELLED
                                                   : HOST_TAB_LET_GO;
  self.ended(self.tab, how, true, point.x, y);
}
@end

@interface HostUIView : NSView
@end

@implementation HostUIView {
  std::vector<std::string> _urls;
  std::vector<bool> _files;
  uint64_t _tab;
}

- (instancetype)initWithFrame:(NSRect)frame {
  if ((self = [super initWithFrame:frame])) {
    [self registerForDraggedTypes:@[
      kTabDragType, NSPasteboardTypeFileURL, NSPasteboardTypeURL, NSPasteboardTypeString
    ]];
  }
  return self;
}

- (BOOL)tell:(int)phase info:(id<NSDraggingInfo>)info {
  if (!g_dragged) {
    return NO;
  }
  NSPoint point = [self convertPoint:info.draggingLocation fromView:nil];
  std::vector<host_dragged> items;
  if (_tab) {
    items.push_back({"", false, _tab});
  }
  for (size_t i = 0; i < _urls.size(); i++) {
    items.push_back({_urls[i].c_str(), _files[i], 0});
  }
  return g_dragged((__bridge void*)self, phase, point.x, NSHeight(self.bounds) - point.y,
                   items.data(), items.size());
}

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)info {
  _urls.clear();
  _files.clear();
  _tab = 0;
  NSPasteboard* pasteboard = info.draggingPasteboard;
  NSArray<NSString*>* tab =
      [[pasteboard stringForType:kTabDragType] componentsSeparatedByString:@" "];
  if (tab.count == 2 && tab[0].longLongValue == getpid()) {
    _tab = strtoull(tab[1].UTF8String, nullptr, 10);
    return [self draggingUpdated:info];
  }
  NSArray<NSURL*>* files =
      [pasteboard readObjectsForClasses:@[ NSURL.class ]
                                options:@{NSPasteboardURLReadingFileURLsOnlyKey : @YES}];
  for (NSURL* url in files) {
    _urls.push_back(url.absoluteString.UTF8String);
    _files.push_back(true);
  }
  if (_urls.empty()) {
    for (NSURL* url in [pasteboard readObjectsForClasses:@[ NSURL.class ] options:@{}]) {
      _urls.push_back(url.absoluteString.UTF8String);
      _files.push_back(false);
    }
  }
  NSString* text = [pasteboard stringForType:NSPasteboardTypeString];
  if (_urls.empty() && text) {
    NSCharacterSet* space = NSCharacterSet.whitespaceAndNewlineCharacterSet;
    _urls.push_back([text stringByTrimmingCharactersInSet:space].UTF8String);
    _files.push_back(false);
  }
  return [self draggingUpdated:info];
}

- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)info {
  if (![self tell:HOST_DRAG_OVER info:info]) {
    return NSDragOperationNone;
  }
  return _tab ? NSDragOperationMove : NSDragOperationCopy;
}

- (void)draggingExited:(id<NSDraggingInfo>)info {
  [self tell:HOST_DRAG_LEFT info:info];
}

- (void)draggingEnded:(id<NSDraggingInfo>)info {
  [self tell:HOST_DRAG_LEFT info:info];
  _urls.clear();
  _files.clear();
  _tab = 0;
}

- (BOOL)performDragOperation:(id<NSDraggingInfo>)info {
  return [self tell:HOST_DRAG_DROP info:info];
}

- (BOOL)wantsPeriodicDraggingUpdates {
  return NO;
}
@end

@interface HostShadowWindow : NSWindow
@end

@implementation HostShadowWindow
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen*)screen {
  return frame;
}
@end

@interface HostPageHolder : NSView
@end

@implementation HostPageHolder
- (BOOL)isFlipped {
  return YES;
}

- (NSView*)hitTest:(NSPoint)point {
  NSView* hit = [super hitTest:point];
  return hit == self ? nil : hit;
}
@end

@interface HostShareDelegate : NSObject <NSSharingServicePickerDelegate>
@property(copy) NSString* title;
@end

@implementation HostShareDelegate
- (void)sharingServicePicker:(NSSharingServicePicker*)picker
     didChooseSharingService:(NSSharingService*)service {
  service.subject = self.title;
}
@end

namespace {

struct Browser {
  NSWindow* window;
  NSView* ui_view;
  NSVisualEffectView* material;

  NSWindow* find_bar;
  NSView* find_bar_view;
  bool find_bar_shown = false;
  double find_bar_right = 0;
  double find_bar_top = 0;
  bool find_bar_keyboard = false;

  NSWindow* offer;
  NSView* offer_view;
  bool offer_shown = false;
  double offer_right = 0;
  double offer_top = 0;
  bool offer_keyboard = false;

  double page_right = 0;
  double page_top = 0;
  double page_left = 0;

  NSWindow* reveal;
  NSView* reveal_view;
  void (*reveal_pointer)(void* ui_view, double x);
  double reveal_width = 0;
  double reveal_frame_width = 0;
  bool reveal_near = false;
  bool reveal_shown = false;
  uint64_t reveal_gen = 0;
  id reveal_monitor;
  id temporary_monitor;
  uint64_t last_input = 0;
  bool sidebar_right = false;

  bool little = false;
  bool grows = false;
  enum class Opening { kNone, kHeld, kGrowing };
  Opening opening = Opening::kNone;
  CATransform3D opening_small = CATransform3DIdentity;
  bool opening_fades = false;
  BOOL opening_opaque = YES;
  BOOL opening_shadow = YES;

  bool held = false;

  NSMutableArray* watches = [NSMutableArray array];
  bool resize_watched = false;
};

std::vector<std::unique_ptr<Browser>> g_browsers;

void (*g_ui_keyboard_left)(void* ui_view);

Browser* BrowserWithView(void* ui_view) {
  for (auto& browser : g_browsers) {
    if ((__bridge void*)browser->ui_view == ui_view) {
      return browser.get();
    }
  }
  return nullptr;
}

Browser* BrowserOf(NSWindow* window) {
  for (auto& browser : g_browsers) {
    if (window && browser->window == window) {
      return browser.get();
    }
  }
  return nullptr;
}

// A tab switch can leave the window itself as the first responder until
// Chromium focuses the new page. The next tab shortcut still needs a target.
static void RestoreTabResponder(NSEvent* event) {
  NSWindow* window = event.window;
  const auto modifiers = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
  if (modifiers != NSEventModifierFlagCommand || !window || window.firstResponder != window ||
      (NSApp.keyWindow && NSApp.keyWindow != window)) {
    return;
  }
  NSString* key = event.charactersIgnoringModifiers;
  if (key.length == 1 && [@"123456789" containsString:key]) {
    if (Browser* browser = BrowserOf(window)) {
      host_focus_page_view((__bridge void*)browser->ui_view);
    }
  }
}

static bool IsTabDialogOf(NSWindow* window, Browser* browser) {
  return browser && window && window.parentWindow == browser->window &&
         [window isKindOfClass:NSClassFromString(@"NativeWidgetMacNSWindow")];
}

Browser* FrontBrowser() {
  for (NSWindow* window in NSApp.orderedWindows) {
    if (Browser* browser = BrowserOf(window)) {
      return browser;
    }
  }
  for (auto& browser : g_browsers) {
    if (browser->window) {
      return browser.get();
    }
  }
  return nullptr;
}

constexpr double kOverlayGrow = 0.2;
constexpr double kOverlayGrowFade = 0.1;
constexpr double kOverlayShrunk = 0.05;
constexpr double kOverlayShrink = 0.11;
constexpr double kLittleGrow = 0.12;
constexpr NSSize kLittleGrowFrom = {40, 28};
constexpr double kLittleHold = 0.5;

struct Overlay {
  explicit Overlay(const char* name) : name(name) {}
  const char* name;
  NSWindow* window = nil;
  NSView* view = nil;
  NSVisualEffectView* blur = nil;
  Browser* over = nullptr;
  __weak NSWindow* keyboard_from = nil;
  bool shown = false;
  void (*dismissed)(void) = nullptr;
  // The new-tab page shares a window with transient popovers. Its owner
  // dismisses it on navigation, not on a click in the surrounding chrome.
  bool page = false;
  uint64_t presentation = 0;
  double radius = 0;
  bool centered = false;
  double left = 0;
  double top = 0;
  double width = 0;
  std::vector<double> corners;
  NSWindow* shadow = nil;
  CALayer* shadow_layer = nil;
  CALayer* outline_layer = nil;
  CAShapeLayer* shadow_mask = nil;
  bool grows = false;
  double grow_x = 0;
  double grow_y = 0;
  float outline_opacity = 0;
  double outline_radius = 0;
  float shadow_opacity = 0;
  double shadow_radius = 0;
  double shadow_drop = 0;
  double reach() const { return 3 * shadow_radius + shadow_drop; }
  bool shrinks = false;
  double grow_from = kOverlayShrunk;
  double grow_time = kOverlayGrow;
  double grow_fade = kOverlayGrowFade;
  double fade_out = 0;
  CAMediaTimingFunction* curve = nil;
  bool key_at_hide = false;
  bool unseen = false;
  int shows_queued = 0;
};

Overlay g_overlays[] = {Overlay("command bar"), Overlay("icon picker"), Overlay("theme picker"),
                        Overlay("folder preview"), Overlay("boost editor"),
                        Overlay("tab switcher")};

Overlay g_site_controls_overlay("site controls");

static dispatch_block_t g_grow_after_shows;

struct GrowAfterShows {
  ~GrowAfterShows() {
    for (const Overlay& overlay : g_overlays) {
      if (overlay.shows_queued > 0) {
        return;
      }
    }
    if (dispatch_block_t grow = g_grow_after_shows) {
      g_grow_after_shows = nil;
      grow();
    }
  }
};

Overlay* OverlayAt(int index) {
  return index >= 0 && index < int(std::size(g_overlays)) && g_overlays[index].window
             ? &g_overlays[index]
             : nullptr;
}

const char* ClassName(id object) {
  return object ? NSStringFromClass([object class]).UTF8String : "nothing";
}

void KeepFirstResponder(Overlay& overlay) {
  NSResponder* responder = overlay.window.firstResponder;
  if (responder != overlay.view) {
    fprintf(stderr, "browser: %s takes its window's keys back from %s\n", overlay.name,
            ClassName(responder));
    [overlay.window makeFirstResponder:overlay.view];
  }
}

Browser* g_dialog_over;
NSWindow* g_dialog;
NSView* g_dialog_view;
bool g_dialog_shown = false;
bool g_dialog_leaving = false;
NSTimeInterval g_active_since = 0;
NSEdgeInsets g_dialog_insets;
bool g_dialog_lent = false;

Browser* g_site_controls_over;
NSWindow* g_site_controls;
NSView* g_site_controls_view;
bool g_site_controls_shown = false;
bool g_site_controls_released = false;
double g_site_controls_left;
double g_site_controls_top;
void (*g_site_controls_dismissed)(void);

Browser* g_link_preview_over;
NSWindow* g_link_preview;
NSView* g_link_preview_view;
HostPageHolder* g_link_preview_page;
bool g_link_preview_shown = false;
bool g_link_preview_released = false;
void (*g_link_preview_dismissed)(void);

Browser* g_capture_over;
NSWindow* g_capture;
NSView* g_capture_view;
bool g_capture_shown = false;
NSRect g_capture_frame;
void (*g_capture_dismissed)(void);
NSCursor* g_capture_cursor;
bool g_capture_camera = true;
id g_capture_monitor;

Browser* g_toast_over;
NSWindow* g_toast;
NSView* g_toast_view;
bool g_toast_shown = false;

Browser* g_foot_bar_over;
NSWindow* g_foot_bar;
NSView* g_foot_bar_view;
bool g_foot_bar_shown = false;
unsigned g_foot_bar_changes = 0;
double g_foot_bar_left = 0;
double g_foot_bar_right = 0;
double g_foot_bar_bottom = 0;
NSSize g_foot_bar_size;

void PlaceFootBar() {
  NSWindow* window = g_foot_bar_over->window;
  NSRect content = [window contentRectForFrameRect:window.frame];
  const double across = NSWidth(content) - g_foot_bar_left - g_foot_bar_right;
  [g_foot_bar setFrame:NSMakeRect(NSMinX(content) + g_foot_bar_left +
                                      (across - g_foot_bar_size.width) / 2,
                                  NSMinY(content) + g_foot_bar_bottom, g_foot_bar_size.width,
                                  g_foot_bar_size.height)
               display:NO];
}

Browser* g_mini_bar_over;
NSWindow* g_mini_bar;
NSView* g_mini_bar_view;
bool g_mini_bar_shown = false;
unsigned g_mini_bar_changes = 0;
NSRect g_mini_bar_place;
double g_mini_bar_margin = 0;
id g_mini_bar_monitor;

void PlaceMiniBar() {
  NSWindow* window = g_mini_bar_over->window;
  NSRect content = [window contentRectForFrameRect:window.frame];
  const NSRect frame = NSInsetRect(g_mini_bar_place, -g_mini_bar_margin, -g_mini_bar_margin);
  [g_mini_bar setFrame:NSMakeRect(NSMinX(content) + NSMinX(frame),
                                  NSMaxY(content) - NSMinY(frame) - NSHeight(frame),
                                  NSWidth(frame), NSHeight(frame))
               display:NO];
}

void PlaceMiniBarClicks(NSPoint screen) {
  NSPoint at = [g_mini_bar convertPointFromScreen:screen];
  at.y = NSHeight(g_mini_bar.frame) - at.y;
  const NSRect bar = NSMakeRect(g_mini_bar_margin, g_mini_bar_margin, NSWidth(g_mini_bar_place),
                                NSHeight(g_mini_bar_place));
  g_mini_bar.ignoresMouseEvents = !NSPointInRect(at, bar);
}
bool g_toast_takes = false;
NSRect g_toast_plate = NSZeroRect;
id g_toast_monitor;

Browser* g_tooltip_over;
NSWindow* g_tooltip;
NSView* g_tooltip_view;
bool g_tooltip_shown = false;
double g_tooltip_left = 0;
double g_tooltip_top = 0;
double g_tooltip_margin = 0;
int g_tooltip_overlay = -1;
unsigned g_tooltip_changes = 0;
void (*g_tooltip_away)(void);

Browser* g_card_over;
NSWindow* g_card;
NSView* g_card_view;
bool g_card_shown = false;
double g_card_left = 0;
double g_card_top = 0;
double g_card_margin = 0;
NSRect g_card_plate = NSZeroRect;
unsigned g_card_changes = 0;
void (*g_card_away)(void);
id g_card_monitor;

Browser* g_link_over;
NSWindow* g_link;
NSView* g_link_view;
bool g_link_shown = false;
double g_link_left = 0;
double g_link_top = 0;
double g_link_margin = 0;
unsigned g_link_changes = 0;
void (*g_link_pointer)(double x, double y);
id g_link_monitor;

Browser* g_drop_targets_over;
NSWindow* g_drop_targets;
NSView* g_drop_targets_view;
bool g_drop_targets_shown = false;

id g_control_monitor;
id g_control_observer;
void (*g_control_released)(void);

NSAlert* g_alert;

NSScreen* WindowScreen() {
  NSScreen* main = NSScreen.screens.firstObject;
  if (StageDisplay()) {
    return HostStageScreen();
  }
  if (strcmp(getenv("BROWSER_DISPLAY") ?: "", "builtin") != 0) {
    return main;
  }
  for (NSScreen* screen in NSScreen.screens) {
    if (CGDisplayIsBuiltin([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue])) {
      return screen;
    }
  }
  return main;
}

NSRect Unconstrained(id, SEL, NSRect frame, NSScreen*) {
  return StageDisplay() ? OnStage(frame) : frame;
}

char kNeverKey;
BOOL (*g_panel_can_become_key)(id, SEL);

BOOL PanelCanBecomeKey(id window, SEL key) {
  return !objc_getAssociatedObject(window, &kNeverKey) && g_panel_can_become_key(window, key);
}

void NeverKey(NSWindow* window) {
  static Class panel = NSClassFromString(@"GPUIPanel");
  if (!panel || ![[window class] isSubclassOfClass:panel]) {
    static bool told;
    if (!told) {
      told = true;
      fprintf(stderr, "browser: an overlay of class %s isn't GPUI's panel, so it can take keys\n",
              ClassName(window));
    }
    return;
  }
  static bool replaced = [] {
    SEL key = @selector(canBecomeKeyWindow);
    IMP own = class_replaceMethod(panel, key, (IMP)PanelCanBecomeKey,
                                  method_getTypeEncoding(class_getInstanceMethod(panel, key)));
    if (!own) {
      own = class_getMethodImplementation(class_getSuperclass(panel), key);
    }
    g_panel_can_become_key = reinterpret_cast<BOOL (*)(id, SEL)>(own);
    return true;
  }();
  (void)replaced;
  objc_setAssociatedObject(window, &kNeverKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

constexpr NSWindowLevel kOverLevel = NSNormalWindowLevel + 1;

bool IsOurs(NSWindow* child) {
  static Class panel = NSClassFromString(@"GPUIPanel");
  return [child isKindOfClass:panel] || [child isKindOfClass:HostShadowWindow.class] ||
         child.class == NSWindow.class;
}

void SetOverLevel(NSWindow* child, NSWindow* parent, bool raised) {
  const NSWindowLevel level = parent.level + (raised ? kOverLevel - NSNormalWindowLevel : 0);
  if (child.level != level) {
    child.collectionBehavior |= NSWindowCollectionBehaviorManaged;
    child.level = level;
  }
}

void LevelOver(NSWindow* parent, bool raised) {
  NSArray<NSWindow*>* children = [parent.childWindows
      sortedArrayUsingComparator:^NSComparisonResult(NSWindow* a, NSWindow* b) {
        return a.orderedIndex > b.orderedIndex   ? NSOrderedAscending
               : a.orderedIndex < b.orderedIndex ? NSOrderedDescending
                                                 : NSOrderedSame;
      }];
  for (NSWindow* child in children) {
    if (IsOurs(child)) {
      SetOverLevel(child, parent, raised);
    }
  }
}

void AddOver(NSWindow* parent, NSWindow* child) {
  if (!parent || !child) {
    return;
  }
  SetOverLevel(child, parent, NSApp.active && parent.mainWindow);
  [parent addChildWindow:child ordered:NSWindowAbove];
}

NSHashTable<NSMenu*>* g_menus_open;
void (*g_after_menus)(void);

void WatchMenus() {
  if (g_menus_open) {
    return;
  }
  g_menus_open = [NSHashTable weakObjectsHashTable];
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSMenuDidBeginTrackingNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    [g_menus_open addObject:notification.object];
                  }];
  [center addObserverForName:NSMenuDidEndTrackingNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    [g_menus_open removeObject:notification.object];
                    if (g_menus_open.allObjects.count > 0 || !g_after_menus) {
                      return;
                    }
                    void (*apply)(void) = g_after_menus;
                    g_after_menus = nullptr;
                    dispatch_async(dispatch_get_main_queue(), ^{
                      apply();
                    });
                  }];
}

void (*g_window_main_changed)(void* ui_view, bool main);

void TellMain(NSWindow* window, bool main) {
  if (!g_window_main_changed) {
    return;
  }
  if (Browser* browser = BrowserOf(window)) {
    g_window_main_changed((__bridge void*)browser->ui_view, main || StageDisplay());
  }
}

void WatchMainWindow() {
  static bool watching = false;
  if (watching) {
    return;
  }
  watching = true;
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSWindowDidBecomeMainNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    LevelOver(notification.object, NSApp.active);
                    TellMain(notification.object, NSApp.active);
                  }];
  [center addObserverForName:NSWindowDidResignMainNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    LevelOver(notification.object, false);
                    TellMain(notification.object, false);
                  }];
  [center addObserverForName:NSApplicationDidBecomeActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    g_active_since = NSProcessInfo.processInfo.systemUptime;
                    LevelOver(NSApp.mainWindow, true);
                    TellMain(NSApp.mainWindow, true);
                  }];
  [center addObserverForName:NSApplicationWillResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    for (NSWindow* window in NSApp.windows) {
                      LevelOver(window, false);
                      TellMain(window, false);
                    }
                  }];
}

void WatchDisplayGone() {
  static bool watching = false;
  if (watching) {
    return;
  }
  watching = true;
  static bool active_as_display_went = false;
  static CFTimeInterval reclaim_until = 0;
  void (^reclaim)(void) = ^{
    dispatch_async(dispatch_get_main_queue(), ^{
      if (NSApp.active) {
        return;
      }
      fprintf(stderr, "browser: active again after its display went away\n");
      [NSApp activateIgnoringOtherApps:YES];
    });
  };
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSApplicationDidChangeScreenParametersNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    for (NSWindow* window in NSApp.windows) {
                      if (NSApp.active && BrowserOf(window) &&
                          (window.styleMask & NSWindowStyleMaskFullScreen)) {
                        active_as_display_went = true;
                      }
                    }
                  }];
  [center addObserverForName:NSWindowDidExitFullScreenNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    if (!active_as_display_went || !BrowserOf(notification.object)) {
                      return;
                    }
                    active_as_display_went = false;
                    reclaim_until = CACurrentMediaTime() + 1;
                    reclaim();
                  }];
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    if (CACurrentMediaTime() < reclaim_until) {
                      reclaim();
                    }
                  }];
}

void MakeOverlay(NSWindow* window) {
  for (NSWindowButton button :
       {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton}) {
    [window standardWindowButton:button].hidden = YES;
  }
  window.level = NSNormalWindowLevel;
  window.excludedFromWindowsMenu = YES;
  ((NSPanel*)window).hidesOnDeactivate = NO;
  SEL constrain = @selector(constrainFrameRect:toScreen:);
  class_addMethod(object_getClass(window), constrain, (IMP)Unconstrained,
                  method_getTypeEncoding(class_getInstanceMethod(NSWindow.class, constrain)));
}

void PlaceFindBar(Browser* browser) {
  NSRect content = [browser->window contentRectForFrameRect:browser->window.frame];
  NSSize size = browser->find_bar.frame.size;
  const double left = NSMinX(content) + browser->page_left;
  const double available = NSWidth(content) - browser->page_left - browser->page_right;
  // Site controls belong to the window toolbar, even in a split.
  // A negative inset keeps Find centered over the focused pane.
  const bool in_toolbar = browser->find_bar_right >= 0;
  const double x = in_toolbar ? NSMaxX(content) - browser->find_bar_right - size.width
                              : left + (available - size.width) / 2.0;
  const double top = browser->find_bar_top + (in_toolbar ? 0 : browser->page_top);
  [browser->find_bar setFrameOrigin:NSMakePoint(x, NSMaxY(content) - top - size.height)];
}

void PlaceOffer(Browser* browser) {
  NSRect content = [browser->window contentRectForFrameRect:browser->window.frame];
  NSSize size = browser->offer.frame.size;
  const double top = browser->find_bar_shown
                         ? browser->find_bar_top + browser->find_bar.frame.size.height + 8
                         : browser->offer_top;
  [browser->offer
      setFrameOrigin:NSMakePoint(NSMaxX(content) - browser->page_right - browser->offer_right -
                                     size.width,
                                 NSMaxY(content) - browser->page_top - top - size.height)];
}

NSWindow* KeyWindowOver(Browser* browser) {
  if (browser->find_bar_shown && browser->find_bar_keyboard) {
    return browser->find_bar;
  }
  if (browser->offer_shown && browser->offer_keyboard) {
    return browser->offer;
  }
  return browser->window;
}

NSWindow* KeyWindowAfter(Overlay& overlay, Browser* browser) {
  NSWindow* back = overlay.keyboard_from;
  overlay.keyboard_from = nil;
  return back.visible && back.parentWindow == browser->window ? back : KeyWindowOver(browser);
}

void GiveKeyboardBackAfter(Overlay& overlay, Browser* browser) {
  NSWindow* back = KeyWindowAfter(overlay, browser);
  NSWindow* key = NSApp.keyWindow;
  Browser* key_browser = BrowserOf(key);
  const bool own_window = key && !key_browser && !key.parentWindow && key != overlay.window &&
                          !HostIsMenuWindow(key);
  if ((key_browser && key_browser != browser) || own_window) {
    return;
  }
  [back makeKeyWindow];
}

NSRect DialogFrame(Browser* browser) {
  NSWindow* window = browser->window;
  if (NSEdgeInsetsEqual(g_dialog_insets, NSEdgeInsetsZero)) {
    return window.frame;
  }
  NSRect content = [window contentRectForFrameRect:window.frame];
  return NSMakeRect(NSMinX(content) + g_dialog_insets.left,
                    NSMinY(content) + g_dialog_insets.bottom,
                    NSWidth(content) - g_dialog_insets.left - g_dialog_insets.right,
                    NSHeight(content) - g_dialog_insets.top - g_dialog_insets.bottom);
}

void PlaceSiteControls() {
  NSWindow* window = g_site_controls_over->window;
  NSRect content = [window contentRectForFrameRect:window.frame];
  NSSize size = g_site_controls.frame.size;
  [g_site_controls setFrameOrigin:NSMakePoint(NSMinX(content) + g_site_controls_left,
                                              NSMaxY(content) - g_site_controls_top - size.height)];
}

void DismissSiteControls() {
  if (!g_site_controls_shown || g_site_controls_released) {
    return;
  }
  host_release_site_controls();
  if (g_site_controls_dismissed) {
    dispatch_async(dispatch_get_main_queue(), ^{
      g_site_controls_dismissed();
    });
  }
}

void DismissLinkPreview() {
  if (!g_link_preview_shown || g_link_preview_released) {
    return;
  }
  host_release_link_preview();
  if (g_link_preview_dismissed) {
    dispatch_async(dispatch_get_main_queue(), ^{
      g_link_preview_dismissed();
    });
  }
}

void DismissCapture() {
  if (!g_capture_shown) {
    return;
  }
  host_hide_capture();
  if (g_capture_dismissed) {
    dispatch_async(dispatch_get_main_queue(), ^{
      g_capture_dismissed();
    });
  }
}

// Lucide's camera (https://github.com/lucide-icons/lucide, commit
// 7faf87628a1ad6175975bc595344337ce14a7db4), ISC License; see NOTICE.
constexpr const char* kCameraBody =
    "M13.997 4a2 2 0 0 1 1.76 1.05l.486.9A2 2 0 0 0 18.003 7H20a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4"
    "a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h1.997a2 2 0 0 0 1.759-1.048l.489-.904A2 2 0 0 1 10.004 4z";

NSCursor* CameraCursor() {
  NSString* svg = [NSString
      stringWithFormat:
          @"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" "
          @"viewBox=\"0 0 24 24\" stroke-linecap=\"round\" stroke-linejoin=\"round\">"
          @"<path d=\"%s\" fill=\"rgb(30,41,48)\" stroke=\"rgba(0,0,0,0.6)\" stroke-width=\"3\"/>"
          @"<circle cx=\"12\" cy=\"13\" r=\"3\" fill=\"none\" stroke=\"rgba(0,0,0,0.6)\" "
          @"stroke-width=\"3.5\"/>"
          @"<path d=\"%s\" fill=\"none\" stroke=\"rgb(215,215,215)\" stroke-width=\"1\"/>"
          @"<circle cx=\"12\" cy=\"13\" r=\"3\" fill=\"none\" stroke=\"white\" "
          @"stroke-width=\"1.5\"/></svg>",
          kCameraBody, kCameraBody];
  NSImage* image = [[NSImage alloc] initWithData:[svg dataUsingEncoding:NSUTF8StringEncoding]];
  return image ? [[NSCursor alloc] initWithImage:image hotSpot:NSMakePoint(12, 12)]
               : NSCursor.crosshairCursor;
}

void SetCaptureCursor() {
  [(g_capture_camera ? g_capture_cursor : NSCursor.arrowCursor) set];
}

void PlaceToast() {
  NSRect frame = g_toast_over->window.frame;
  const double height = NSHeight(g_toast.frame);
  const double left = NSMinX(frame) + g_toast_over->page_left;
  const double right = NSMaxX(frame) - g_toast_over->page_right;
  [g_toast setFrame:NSMakeRect(left, NSMinY(frame), std::max(right - left, 0.0), height)
            display:NO];
}

void PlaceTooltip() {
  Overlay* overlay = OverlayAt(g_tooltip_overlay);
  NSWindow* window = overlay ? overlay->window : g_tooltip_over->window;
  NSRect content = [window contentRectForFrameRect:window.frame];
  NSSize size = g_tooltip.frame.size;
  [g_tooltip setFrameOrigin:NSMakePoint(NSMinX(content) + g_tooltip_left - g_tooltip_margin,
                                        NSMaxY(content) - g_tooltip_top + g_tooltip_margin -
                                            size.height)];
}

void PlaceHoverCard() {
  NSWindow* window = g_card_over->window;
  NSRect content = [window contentRectForFrameRect:window.frame];
  NSSize size = g_card.frame.size;
  [g_card setFrameOrigin:NSMakePoint(NSMinX(content) + g_card_left - g_card_margin,
                                     NSMaxY(content) - g_card_top + g_card_margin - size.height)];
}

void PlaceLinkTarget() {
  NSWindow* window = g_link_over->window;
  NSRect content = [window contentRectForFrameRect:window.frame];
  NSSize size = g_link.frame.size;
  [g_link setFrameOrigin:NSMakePoint(NSMinX(content) + g_link_left - g_link_margin,
                                     NSMaxY(content) - g_link_top + g_link_margin - size.height)];
}

CGPathRef OverlayPath(const Overlay& overlay, CGRect bounds) {
  const size_t count = overlay.corners.size() / 3;
  if (count < 3) {
    return CGPathCreateWithRoundedRect(bounds, overlay.radius, overlay.radius, nullptr);
  }
  auto corner = [&](size_t index) {
    const double* at = &overlay.corners[3 * (index % count)];
    return CGPointMake(CGRectGetMinX(bounds) + at[0], CGRectGetMaxY(bounds) - at[1]);
  };
  CGMutablePathRef path = CGPathCreateMutable();
  const CGPoint first = corner(0);
  const CGPoint last = corner(count - 1);
  CGPathMoveToPoint(path, nullptr, (first.x + last.x) / 2, (first.y + last.y) / 2);
  for (size_t index = 0; index < count; index++) {
    const CGPoint at = corner(index);
    const CGPoint next = corner(index + 1);
    CGPathAddArcToPoint(path, nullptr, at.x, at.y, next.x, next.y,
                        overlay.corners[3 * index + 2]);
  }
  CGPathCloseSubpath(path);
  return path;
}

void MaskOverlayBlur(Overlay& overlay) {
  if (!overlay.blur) {
    return;
  }
  const NSSize size = overlay.window.frame.size;
  if (overlay.corners.empty()) {
    const double radius = overlay.radius;
    NSImage* mask = [NSImage imageWithSize:NSMakeSize(2 * radius + 1, 2 * radius + 1)
                                   flipped:NO
                            drawingHandler:^BOOL(NSRect rect) {
                              [NSColor.blackColor setFill];
                              [[NSBezierPath bezierPathWithRoundedRect:rect
                                                               xRadius:radius
                                                               yRadius:radius] fill];
                              return YES;
                            }];
    mask.capInsets = NSEdgeInsetsMake(radius, radius, radius, radius);
    mask.resizingMode = NSImageResizingModeStretch;
    overlay.blur.maskImage = mask;
    return;
  }
  Overlay* shaped = &overlay;
  NSImage* mask = [NSImage imageWithSize:size
                                 flipped:NO
                          drawingHandler:^BOOL(NSRect rect) {
                            CGContextRef context = NSGraphicsContext.currentContext.CGContext;
                            CGPathRef path = OverlayPath(*shaped, rect);
                            CGContextAddPath(context, path);
                            CGContextSetFillColorWithColor(context, NSColor.blackColor.CGColor);
                            CGContextFillPath(context);
                            CGPathRelease(path);
                            return YES;
                          }];
  mask.resizingMode = NSImageResizingModeStretch;
  overlay.blur.maskImage = mask;
}

void PlaceOverlayShadow(Overlay& overlay) {
  if (!overlay.shadow) {
    return;
  }
  const double reach = overlay.reach();
  const NSRect frame = NSInsetRect(overlay.window.frame, -reach, -reach);
  if (NSEqualRects(frame, overlay.shadow.frame)) {
    return;
  }
  [overlay.shadow setFrame:frame display:NO];
  const CGRect bounds = CGRectMake(0, 0, NSWidth(frame), NSHeight(frame));
  CGPathRef shape = OverlayPath(overlay, CGRectInset(bounds, reach, reach));
  CGMutablePathRef outside = CGPathCreateMutable();
  CGPathAddRect(outside, nullptr, bounds);
  CGPathAddPath(outside, nullptr, shape);
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  overlay.shadow_layer.superlayer.frame = bounds;
  overlay.shadow_layer.frame = bounds;
  overlay.shadow_layer.shadowPath = shape;
  overlay.outline_layer.frame = bounds;
  overlay.outline_layer.shadowPath = shape;
  overlay.shadow_mask.frame = bounds;
  overlay.shadow_mask.path = outside;
  [CATransaction commit];
  CGPathRelease(outside);
  CGPathRelease(shape);
}

void AddBlurAndShadow(Overlay& overlay) {
  overlay.window.styleMask = NSWindowStyleMaskBorderless;
  overlay.window.hasShadow = NO;
  if (overlay.radius <= 0) {
    return;
  }
  overlay.blur = [[NSVisualEffectView alloc] initWithFrame:overlay.view.frame];
  overlay.blur.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  overlay.blur.blendingMode = NSVisualEffectBlendingModeBehindWindow;
  overlay.blur.material = NSVisualEffectMaterialHUDWindow;
  overlay.blur.state = NSVisualEffectStateActive;
  MaskOverlayBlur(overlay);
  [overlay.view.superview addSubview:overlay.blur
                          positioned:NSWindowBelow
                          relativeTo:overlay.view];
  overlay.shadow = [[HostShadowWindow alloc] initWithContentRect:NSZeroRect
                                                       styleMask:NSWindowStyleMaskBorderless
                                                         backing:NSBackingStoreBuffered
                                                           defer:YES];
  overlay.shadow.releasedWhenClosed = NO;
  overlay.shadow.opaque = NO;
  overlay.shadow.backgroundColor = NSColor.clearColor;
  overlay.shadow.hasShadow = NO;
  overlay.shadow.ignoresMouseEvents = YES;
  NSView* shadow_view = overlay.shadow.contentView;
  shadow_view.wantsLayer = YES;
  CALayer* holder = [CALayer layer];
  overlay.shadow_mask = [CAShapeLayer layer];
  overlay.shadow_mask.fillRule = kCAFillRuleEvenOdd;
  holder.mask = overlay.shadow_mask;
  overlay.shadow_layer = [CALayer layer];
  overlay.shadow_layer.shadowColor = NSColor.blackColor.CGColor;
  overlay.shadow_layer.shadowOpacity = overlay.shadow_opacity;
  overlay.shadow_layer.shadowRadius = overlay.shadow_radius;
  overlay.shadow_layer.shadowOffset = CGSizeMake(0, -overlay.shadow_drop);
  [holder addSublayer:overlay.shadow_layer];
  overlay.outline_layer = [CALayer layer];
  overlay.outline_layer.shadowColor = NSColor.blackColor.CGColor;
  overlay.outline_layer.shadowOpacity = overlay.outline_opacity;
  overlay.outline_layer.shadowRadius = overlay.outline_radius;
  overlay.outline_layer.shadowOffset = CGSizeZero;
  [holder addSublayer:overlay.outline_layer];
  [shadow_view.layer addSublayer:holder];
}

void MatchWindowLook(Overlay& overlay, Browser* browser) {
  if (overlay.blur && browser && browser->material) {
    overlay.blur.appearance = browser->material.appearance;
  }
}

void RaiseOverlays(Browser* browser, NSWindow* window) {
  for (Overlay& overlay : g_overlays) {
    if (overlay.shown && overlay.over == browser) {
      [overlay.window orderWindow:NSWindowAbove relativeTo:window.windowNumber];
    }
  }
}

static bool g_overlays_still = false;

static CATransform3D RevealMorphTransform(Browser* browser, NSView* container) {
  CALayer* layer = container.layer;
  const NSSize size = container.bounds.size;
  const double pivot_x = browser->sidebar_right ? size.width : 0.0;
  const double pivot_y = size.height * 0.5;
  const double px = pivot_x - layer.anchorPoint.x * size.width;
  const double py = pivot_y - layer.anchorPoint.y * size.height;
  const double tuck = browser->sidebar_right ? 36.0 : -36.0;
  CATransform3D transform = CATransform3DMakeTranslation(px + tuck, py, 0.0);
  transform = CATransform3DScale(transform, 0.55, 0.92, 1.0);
  return CATransform3DTranslate(transform, -px, -py, 0.0);
}

void PlaceReveal(Browser* browser, bool animate = false) {
  NSRect content = [browser->window contentRectForFrameRect:browser->window.frame];
  const bool hidden = browser->reveal_width <= 0.5;
  const double frame_width =
      hidden ? (browser->reveal_frame_width > 0.5 ? browser->reveal_frame_width : 304.0)
             : browser->reveal_width;
  browser->reveal_frame_width = frame_width;
  const CGFloat x =
      browser->sidebar_right ? NSMaxX(content) - frame_width : NSMinX(content);
  const NSRect want = NSMakeRect(x, NSMinY(content), frame_width, NSHeight(content));
  if (!NSEqualRects(browser->reveal.frame, want)) {
    [browser->reveal setFrame:want display:NO];
  }
  NSView* container = browser->reveal_view.superview;
  if (!container) {
    browser->reveal.ignoresMouseEvents = hidden ? YES : NO;
    browser->reveal.alphaValue = hidden ? 0.0 : 1.0;
    browser->reveal_shown = !hidden;
    return;
  }
  container.wantsLayer = YES;
  CALayer* layer = container.layer;
  const bool full_screen = (browser->window.styleMask & NSWindowStyleMaskFullScreen) != 0;
  CGFloat outer_radius = 0.0;
  if (!full_screen) {
    CALayer* frame_layer = browser->window.contentView.superview.layer;
    outer_radius = frame_layer.cornerRadius > 0.0 ? frame_layer.cornerRadius : 10.0;
  }
  layer.masksToBounds = outer_radius > 0.0;
  layer.cornerRadius = outer_radius;
  layer.maskedCorners = browser->sidebar_right
                            ? (kCALayerMaxXMinYCorner | kCALayerMaxXMaxYCorner)
                            : (kCALayerMinXMinYCorner | kCALayerMinXMaxYCorner);
  const bool visible = !hidden;
  const bool sheet_morph =
      !g_overlays_still && (browser->reveal_width <= 0.5 || browser->reveal_width >= 200.0);
  if (!animate || !sheet_morph) {
    ++browser->reveal_gen;
    browser->reveal_shown = visible;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [layer removeAnimationForKey:@"reveal-morph"];
    [layer removeAnimationForKey:@"reveal-fade"];
    layer.sublayerTransform =
        visible ? CATransform3DIdentity : RevealMorphTransform(browser, container);
    layer.opacity = visible ? 1.0f : 0.0f;
    [CATransaction commit];
    browser->reveal.ignoresMouseEvents = visible ? NO : YES;
    browser->reveal.alphaValue = visible ? 1.0 : 0.0;
    return;
  }
  if (visible == browser->reveal_shown) {
    return;
  }
  const uint64_t gen = ++browser->reveal_gen;
  browser->reveal_shown = visible;
  CALayer* live = layer.presentationLayer;
  const bool mid_flight =
      live && ([layer animationForKey:@"reveal-morph"] || [layer animationForKey:@"reveal-fade"]);
  const CATransform3D tucked = RevealMorphTransform(browser, container);
  if (visible) {
    const CATransform3D from_transform = mid_flight ? live.sublayerTransform : tucked;
    const float from_opacity = mid_flight ? live.opacity : 0.0f;
    browser->reveal.ignoresMouseEvents = NO;
    browser->reveal.alphaValue = 1.0;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [layer removeAnimationForKey:@"reveal-morph"];
    [layer removeAnimationForKey:@"reveal-fade"];
    layer.sublayerTransform = CATransform3DIdentity;
    layer.opacity = 1.0f;
    [CATransaction commit];
    CASpringAnimation* morph = [CASpringAnimation animationWithKeyPath:@"sublayerTransform"];
    morph.mass = 0.85;
    morph.stiffness = 460.0;
    morph.damping = 34.0;
    morph.initialVelocity = 0.0;
    morph.fromValue = [NSValue valueWithCATransform3D:from_transform];
    morph.toValue = [NSValue valueWithCATransform3D:CATransform3DIdentity];
    morph.duration = morph.settlingDuration;
    CABasicAnimation* fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
    fade.fromValue = @(from_opacity);
    fade.toValue = @1.0;
    fade.duration = 0.10;
    fade.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.2:0.8:0.2:1.0];
    [layer addAnimation:morph forKey:@"reveal-morph"];
    [layer addAnimation:fade forKey:@"reveal-fade"];
  } else {
    const CATransform3D from_transform =
        mid_flight ? live.sublayerTransform : CATransform3DIdentity;
    const float from_opacity = mid_flight ? live.opacity : 1.0f;
    browser->reveal.ignoresMouseEvents = YES;
    [CATransaction begin];
    [CATransaction setCompletionBlock:^{
      if (browser->reveal_gen == gen && !browser->reveal_shown) {
        browser->reveal.alphaValue = 0.0;
      }
    }];
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [layer removeAnimationForKey:@"reveal-morph"];
    [layer removeAnimationForKey:@"reveal-fade"];
    layer.sublayerTransform = tucked;
    layer.opacity = 0.0f;
    [CATransaction commit];
    CAMediaTimingFunction* curve =
        [CAMediaTimingFunction functionWithControlPoints:0.32:0.72:0.0:1.0];
    CABasicAnimation* morph = [CABasicAnimation animationWithKeyPath:@"sublayerTransform"];
    morph.fromValue = [NSValue valueWithCATransform3D:from_transform];
    morph.toValue = [NSValue valueWithCATransform3D:tucked];
    morph.duration = 0.15;
    morph.timingFunction = curve;
    CABasicAnimation* fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
    fade.fromValue = @(from_opacity);
    fade.toValue = @0.0;
    fade.duration = 0.12;
    fade.timingFunction = curve;
    [layer addAnimation:morph forKey:@"reveal-morph"];
    [layer addAnimation:fade forKey:@"reveal-fade"];
    [CATransaction commit];
  }
}

NSMutableArray<NSEvent*>* g_held_keys;
bool g_holding_keys = false;
NSWindow* g_keys_for;
NSWindow* g_keys_to;
NSTimeInterval g_keys_released;
unsigned g_hold = 0;
constexpr double kHoldKeys = 1;
NSTimeInterval g_holding_for_time = -1;
unsigned short g_holding_for_key = 0;

bool HoldsFor(NSEvent* event) {
  return event.type == NSEventTypeKeyDown && event.timestamp == g_holding_for_time &&
         event.keyCode == g_holding_for_key;
}

NSEvent* Retarget(NSEvent* event, NSWindow* window) {
  if (!window || event.windowNumber == window.windowNumber) {
    return event;
  }
  const bool flags = event.type == NSEventTypeFlagsChanged;
  return [NSEvent keyEventWithType:event.type
                          location:NSZeroPoint
                     modifierFlags:event.modifierFlags
                         timestamp:event.timestamp
                      windowNumber:window.windowNumber
                           context:nil
                        characters:flags ? @"" : event.characters
       charactersIgnoringModifiers:flags ? @"" : event.charactersIgnoringModifiers
                         isARepeat:flags ? NO : event.ARepeat
                           keyCode:event.keyCode];
}

void ReleaseKeys(NSWindow* from) {
  if (from && g_keys_for && from != g_keys_for) {
    return;
  }
  NSWindow* to = NSApp.keyWindow;
  g_keys_to = to;
  g_keys_released = NSProcessInfo.processInfo.systemUptime;
  if (!g_holding_keys) {
    return;
  }
  g_holding_keys = false;
  g_keys_for = nil;
  ++g_hold;
  if (g_held_keys.count) {
    fprintf(stderr, "browser: held %lu key events for %s\n", (unsigned long)g_held_keys.count,
            to ? NSStringFromClass(to.class).UTF8String : "none");
  }
  for (NSEvent* event in g_held_keys.reverseObjectEnumerator) {
    [NSApp postEvent:Retarget(event, to) atStart:YES];
  }
  [g_held_keys removeAllObjects];
}

struct PassedKey {
  NSTimeInterval timestamp;
  NSEventType type;
};
constexpr size_t kPassedKeys = 256;
PassedKey g_passed_keys[kPassedKeys];
size_t g_passed_count = 0;

bool KeyPassed(NSEvent* event) {
  for (size_t i = 0; i < std::min(g_passed_count, kPassedKeys); i++) {
    const PassedKey& passed = g_passed_keys[i];
    if (passed.timestamp == event.timestamp && passed.type == event.type) {
      return true;
    }
  }
  return false;
}

void PassKey(NSEvent* event) {
  g_passed_keys[g_passed_count++ % kPassedKeys] = {event.timestamp, event.type};
}

void WatchHeldKeys() {
  if (g_held_keys) {
    return;
  }
  g_held_keys = [NSMutableArray array];
  constexpr NSEventMask kKeys = NSEventMaskKeyDown | NSEventMaskKeyUp | NSEventMaskFlagsChanged;
  [NSEvent addLocalMonitorForEventsMatchingMask:kKeys
                                        handler:^NSEvent*(NSEvent* event) {
                                          if (KeyPassed(event)) {
                                            return event;
                                          }
                                          if (g_holding_keys && !HoldsFor(event)) {
                                            [g_held_keys addObject:event];
                                            return nil;
                                          }
                                          PassKey(event);
                                          if (g_keys_to && event.timestamp <= g_keys_released) {
                                            return Retarget(event, g_keys_to);
                                          }
                                          g_keys_to = nil;
                                          return event;
                                        }];
}

void HoldKeys(NSWindow* window) {
  WatchHeldKeys();
  g_holding_keys = true;
  g_keys_for = window;
  NSEvent* shortcut = NSApp.currentEvent;
  const bool key = shortcut.type == NSEventTypeKeyDown;
  g_holding_for_time = key ? shortcut.timestamp : -1;
  g_holding_for_key = key ? shortcut.keyCode : 0;
  const unsigned hold = ++g_hold;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(kHoldKeys * NSEC_PER_SEC)),
                 dispatch_get_main_queue(), ^{
                   if (g_hold == hold) {
                     ReleaseKeys(nil);
                   }
                 });
}

void WatchHeldEscape() {
  static bool watching = false;
  if (watching) {
    return;
  }
  watching = true;
  constexpr unsigned short kEscape = 53;
  static NSInteger pressed_in = 0;
  [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown | NSEventMaskKeyUp
                                        handler:^NSEvent*(NSEvent* event) {
                                          if (event.keyCode != kEscape) {
                                            return event;
                                          }
                                          if (event.type == NSEventTypeKeyUp) {
                                            pressed_in = 0;
                                          } else if (!event.ARepeat) {
                                            pressed_in = NSApp.keyWindow.windowNumber;
                                          } else if (pressed_in &&
                                                     NSApp.keyWindow.windowNumber != pressed_in) {
                                            return nil;
                                          }
                                          return event;
                                        }];
}

}

namespace {

void SetWindowMaterialLight(NSVisualEffectView* material, bool light) {
  material.material = NSVisualEffectMaterialHUDWindow;
  material.appearance =
      [NSAppearance appearanceNamed:light ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua];
}

NSVisualEffectView* WindowMaterial(NSRect frame, bool light) {
  NSVisualEffectView* material = [[NSVisualEffectView alloc] initWithFrame:frame];
  material.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  material.blendingMode = NSVisualEffectBlendingModeBehindWindow;
  material.state = NSVisualEffectStateActive;
  material.emphasized = YES;
  SetWindowMaterialLight(material, light);
  return material;
}

bool SystemIsLight() {
  NSAppearanceName name = [NSApp.effectiveAppearance
      bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]];
  return [name isEqualToString:NSAppearanceNameAqua];
}

NSWindow* g_launch_window;
NSView* g_launch_picture;
bool g_awaiting_activation;
__weak NSWindow* g_held_behind;

NSString* LaunchPicturePath(const char* profile_dir, double width, double height) {
  return [NSString stringWithFormat:@"%s/launch-picture-%.0fx%.0f.png", profile_dir, width, height];
}

void CaptureLaunchWindow() {
  const char* path = getenv("BROWSER_LAUNCH_CAPTURE");
  if (!path || !g_launch_window) {
    return;
  }
  using CreateImage = CGImageRef (*)(CGRect, CGWindowListOption, CGWindowID, CGWindowImageOption);
  static const auto create_image =
      reinterpret_cast<CreateImage>(dlsym(RTLD_DEFAULT, "CGWindowListCreateImage"));
  CGImageRef image =
      create_image ? create_image(CGRectNull, kCGWindowListOptionIncludingWindow,
                                  (CGWindowID)g_launch_window.windowNumber,
                                  kCGWindowImageBoundsIgnoreFraming)
                   : nullptr;
  NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
  CGImageDestinationRef png =
      image ? CGImageDestinationCreateWithURL((__bridge CFURLRef)url, CFSTR("public.png"), 1,
                                              nullptr)
            : nullptr;
  if (png) {
    CGImageDestinationAddImage(png, image, nullptr);
    CGImageDestinationFinalize(png);
    CFRelease(png);
  }
  if (image) {
    CGImageRelease(image);
  }
}

}

static void Replace(Class kind, SEL selector, IMP replacement, IMP* original);

static IMP g_activate_ignoring_other_apps;
static IMP g_activate;

static bool HeldActivation() {
  if (StageDisplay()) {
    return true;
  }
  if (!g_awaiting_activation) {
    return false;
  }
  NSWindow* in_front = nil;
  for (NSWindow* window in NSApp.orderedWindows) {
    if (window.parentWindow || window.level != NSNormalWindowLevel) {
      continue;
    }
    if (in_front) {
      [window orderWindow:NSWindowBelow relativeTo:in_front.windowNumber];
    } else {
      [window orderBack:nil];
    }
    in_front = window;
  }
  if (Checked()) {
    fprintf(stderr, "browser: activation held for the system's\n");
  }
  return true;
}

static void ActivateIgnoringOtherApps(NSApplication* self, SEL selector, BOOL ignoring) {
  if (!HeldActivation()) {
    ((void (*)(id, SEL, BOOL))g_activate_ignoring_other_apps)(self, selector, ignoring);
  }
}

static void Activate(NSApplication* self, SEL selector) {
  if (!HeldActivation()) {
    ((void (*)(id, SEL))g_activate)(self, selector);
  }
}

static IMP g_activate_with_options;

static BOOL ActivateWithOptions(NSRunningApplication* self,
                                SEL selector,
                                NSApplicationActivationOptions options) {
  if ([self isEqual:NSRunningApplication.currentApplication] && HeldActivation()) {
    return NO;
  }
  return ((BOOL(*)(id, SEL, NSApplicationActivationOptions))g_activate_with_options)(
      self, selector, options);
}

void HostUserActed() {
  if (!std::exchange(g_awaiting_activation, false)) {
    return;
  }
  if (Checked()) {
    fprintf(stderr, "browser: activations let go, as the user acted\n");
  }
}

static void HoldActivationsUntilActive() {
  g_awaiting_activation = true;
  Replace(NSApp.class, @selector(activateIgnoringOtherApps:), (IMP)ActivateIgnoringOtherApps,
          &g_activate_ignoring_other_apps);
  if ([NSApp respondsToSelector:@selector(activate)]) {
    Replace(NSApp.class, @selector(activate), (IMP)Activate, &g_activate);
  }
  Replace(NSRunningApplication.class, @selector(activateWithOptions:), (IMP)ActivateWithOptions,
          &g_activate_with_options);
  static id watching;
  watching = [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidBecomeActiveNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                g_awaiting_activation = false;
                if (Checked()) {
                  fprintf(stderr, "browser: activated by the system at %.1f ms\n",
                          host_since_launch());
                }
                if (NSWindow* held = g_held_behind) {
                  g_held_behind = nil;
                  [held makeKeyAndOrderFront:nil];
                  fprintf(stderr, "browser: launched behind, brought forward by the activation\n");
                }
                [NSNotificationCenter.defaultCenter removeObserver:watching];
                watching = nil;
              }];
}

static IMP g_set_activation_policy;
static IMP g_stage_order_window;
static IMP g_stage_order_front_regardless;
static IMP g_stage_set_frame;
static IMP g_stage_set_frame_animated;
static IMP g_stage_set_frame_origin;
static IMP g_stage_set_frame_top_left;
static IMP g_stage_set_collection_behavior;
static char kOnStage;

static void ForceMainAppearance(NSWindow* window) {
  static const bool forced = strcmp(getenv("HEADLESS_FORCE_MAIN_APPEARANCE") ?: "1", "0") != 0;
  SEL force = NSSelectorFromString(@"_setForceMainAppearance:");
  if (forced && [window respondsToSelector:force]) {
    ((void (*)(id, SEL, BOOL))[window methodForSelector:force])(window, force, YES);
  }
}

static NSWindowCollectionBehavior StageBehavior(NSWindowCollectionBehavior behavior) {
  behavior &= ~(NSWindowCollectionBehaviorCanJoinAllSpaces |
                NSWindowCollectionBehaviorMoveToActiveSpace |
                NSWindowCollectionBehaviorFullScreenAuxiliary);
  if (@available(macOS 13.0, *)) {
    behavior &= ~NSWindowCollectionBehaviorCanJoinAllApplications;
  }
  return behavior;
}

static void SetCollectionBehaviorOnStage(NSWindow* self, SEL selector,
                                         NSWindowCollectionBehavior behavior) {
  ((void (*)(id, SEL, NSWindowCollectionBehavior))g_stage_set_collection_behavior)(
      self, selector, StageBehavior(behavior));
}

static void OntoStage(NSWindow* window) {
  if (!objc_getAssociatedObject(window, &kOnStage)) {
    objc_setAssociatedObject(window, &kOnStage, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    window.animationBehavior = NSWindowAnimationBehaviorNone;
    ForceMainAppearance(window);
    if (StageBehavior(window.collectionBehavior) != window.collectionBehavior) {
      window.collectionBehavior = StageBehavior(window.collectionBehavior);
    }
  }
  const NSRect frame = window.frame;
  const NSRect onto = OnStage(frame);
  if (NSEqualRects(frame, onto)) {
    return;
  }
  [window setFrame:onto display:NO];
  fprintf(stderr, "browser: %s at %.0f %.0f %.0fx%.0f moved onto the stage\n", ClassName(window),
          NSMinX(frame), NSMinY(frame), NSWidth(frame), NSHeight(frame));
}

static void OrderOnStage(NSWindow* self,
                         SEL selector,
                         NSWindowOrderingMode mode,
                         NSInteger relative_to) {
  if (mode != NSWindowOut) {
    OntoStage(self);
  }
  ((void (*)(id, SEL, NSWindowOrderingMode, NSInteger))g_stage_order_window)(self, selector, mode,
                                                                            relative_to);
}

static void OrderFrontRegardlessOnStage(NSWindow* self, SEL selector) {
  OntoStage(self);
  ((void (*)(id, SEL))g_stage_order_front_regardless)(self, selector);
}

static void SetFrameOnStage(NSWindow* self, SEL selector, NSRect frame, BOOL display) {
  ((void (*)(id, SEL, NSRect, BOOL))g_stage_set_frame)(self, selector, OnStage(frame), display);
}

static void SetFrameAnimatedOnStage(NSWindow* self,
                                    SEL selector,
                                    NSRect frame,
                                    BOOL display,
                                    BOOL) {
  ((void (*)(id, SEL, NSRect, BOOL, BOOL))g_stage_set_frame_animated)(self, selector,
                                                                      OnStage(frame), display, NO);
}

static void SetFrameOriginOnStage(NSWindow* self, SEL selector, NSPoint origin) {
  const NSRect onto = OnStage({origin, self.frame.size});
  if (!NSEqualSizes(onto.size, self.frame.size)) {
    [self setFrame:onto display:NO];
    return;
  }
  ((void (*)(id, SEL, NSPoint))g_stage_set_frame_origin)(self, selector, onto.origin);
}

static void SetFrameTopLeftOnStage(NSWindow* self, SEL selector, NSPoint point) {
  const NSSize size = self.frame.size;
  const NSRect onto = OnStage({{point.x, point.y - size.height}, size});
  if (!NSEqualSizes(onto.size, size)) {
    [self setFrame:onto display:NO];
    return;
  }
  ((void (*)(id, SEL, NSPoint))g_stage_set_frame_top_left)(
      self, selector, NSMakePoint(NSMinX(onto), NSMaxY(onto)));
}

void HostCheckStage(NSWindow* window) {
  if (StageDisplay() &&
      (!NSContainsRect(HostStageScreen().frame, window.frame) ||
       window.collectionBehavior != StageBehavior(window.collectionBehavior))) {
    fprintf(stderr, "browser: %s left the stage, so woven quits\n", ClassName(window));
    [window orderOut:nil];
    _exit(1);
  }
}

static void StayWindowed(NSWindow*, SEL, id) {}

static void Cancel(NSSavePanel*, SEL, void (^done)(NSModalResponse)) {
  dispatch_async(dispatch_get_main_queue(), ^{
    done(NSModalResponseCancel);
  });
}

static void CancelSheet(NSSavePanel*, SEL, NSWindow*, void (^done)(NSModalResponse)) {
  dispatch_async(dispatch_get_main_queue(), ^{
    done(NSModalResponseCancel);
  });
}

static NSModalResponse CancelModal(NSSavePanel*, SEL) {
  return NSModalResponseCancel;
}

static BOOL TakesFirstClick(NSView*, SEL, NSEvent*) {
  return YES;
}

static BOOL SetActivationPolicyProhibited(NSApplication* self,
                                          SEL selector,
                                          NSApplicationActivationPolicy) {
  return ((BOOL(*)(id, SEL, NSApplicationActivationPolicy))g_set_activation_policy)(
      self, selector, NSApplicationActivationPolicyProhibited);
}

static void ShowAgainOnStage() {
  static bool showing;
  if (showing) {
    return;
  }
  showing = true;
  dispatch_async(dispatch_get_main_queue(), ^{
    showing = false;
    HostStageScreen();
    [NSApp unhideWithoutActivation];
    fprintf(stderr, "browser: hidden by the system, shown again on the stage\n");
  });
}

__attribute__((constructor)) static void KeepOffTheUsersScreen() {
  if (!StageDisplay()) {
    return;
  }
  Replace(NSApplication.class, @selector(setActivationPolicy:), (IMP)SetActivationPolicyProhibited,
          &g_set_activation_policy);
  Replace(NSApplication.class, @selector(activateIgnoringOtherApps:),
          (IMP)ActivateIgnoringOtherApps, &g_activate_ignoring_other_apps);
  if ([NSApplication instancesRespondToSelector:@selector(activate)]) {
    Replace(NSApplication.class, @selector(activate), (IMP)Activate, &g_activate);
  }
  Replace(NSRunningApplication.class, @selector(activateWithOptions:), (IMP)ActivateWithOptions,
          &g_activate_with_options);
  static IMP constrained;
  Replace(NSWindow.class, @selector(constrainFrameRect:toScreen:), (IMP)Unconstrained,
          &constrained);
  Replace(NSWindow.class, @selector(orderWindow:relativeTo:), (IMP)OrderOnStage,
          &g_stage_order_window);
  Replace(NSWindow.class, @selector(orderFrontRegardless), (IMP)OrderFrontRegardlessOnStage,
          &g_stage_order_front_regardless);
  Replace(NSWindow.class, @selector(setFrame:display:), (IMP)SetFrameOnStage, &g_stage_set_frame);
  Replace(NSWindow.class, @selector(setFrame:display:animate:), (IMP)SetFrameAnimatedOnStage,
          &g_stage_set_frame_animated);
  Replace(NSWindow.class, @selector(setFrameOrigin:), (IMP)SetFrameOriginOnStage,
          &g_stage_set_frame_origin);
  Replace(NSWindow.class, @selector(setFrameTopLeftPoint:), (IMP)SetFrameTopLeftOnStage,
          &g_stage_set_frame_top_left);
  Replace(NSWindow.class, @selector(setCollectionBehavior:), (IMP)SetCollectionBehaviorOnStage,
          &g_stage_set_collection_behavior);
  static IMP fullscreen;
  Replace(NSWindow.class, @selector(toggleFullScreen:), (IMP)StayWindowed, &fullscreen);
  if (!getenv("BROWSER_DRIVE")) {
    static IMP begin, sheet, modal;
    Replace(NSSavePanel.class, @selector(beginWithCompletionHandler:), (IMP)Cancel, &begin);
    Replace(NSSavePanel.class, @selector(beginSheetModalForWindow:completionHandler:),
            (IMP)CancelSheet, &sheet);
    Replace(NSSavePanel.class, @selector(runModal), (IMP)CancelModal, &modal);
  }
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationWillFinishLaunchingNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                NSApp.activationPolicy = NSApplicationActivationPolicyProhibited;
                static IMP page_first_click;
                if (Class page = NSClassFromString(@"RenderWidgetHostViewCocoa")) {
                  Replace(page, @selector(acceptsFirstMouse:), (IMP)TakesFirstClick,
                          &page_first_click);
                }
              }];
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidChangeScreenParametersNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                HostStageScreen();
              }];
  [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidHideNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification*) {
                                                ShowAgainOnStage();
                                              }];
}

void host_show_launch_window(const char* profile_dir, double x, double y, double width,
                             double height, bool, double picture_width, double picture_height,
                             double foot_top, bool right) {
  if (StageDisplay()) {
    HostStageScreen();
    NSApp.activationPolicy = NSApplicationActivationPolicyProhibited;
    fprintf(stderr, "browser: staged on display %u, %s\n", StageDisplay(),
            NSApp.activationPolicy == NSApplicationActivationPolicyProhibited ? "never active"
                                                                              : "can be active");
  }
  const NSRect frame =
      NSMakeRect(x, NSHeight(NSScreen.screens.firstObject.frame) - y - height, width, height);
  NSWindow* window = [[NSWindow alloc]
      initWithContentRect:frame
                styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                          NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                          NSWindowStyleMaskFullSizeContentView
                  backing:NSBackingStoreBuffered
                    defer:NO];
  window.releasedWhenClosed = NO;
  window.titlebarAppearsTransparent = YES;
  window.titleVisibility = NSWindowTitleHidden;
  window.ignoresMouseEvents = YES;
  for (NSWindowButton button : {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton}) {
    [window standardWindowButton:button].hidden = YES;
  }
  window.backgroundColor = [NSColor colorWithWhite:SystemIsLight() ? 0.91 : 0.15 alpha:1];
  NSView* content = window.contentView;
  NSString* path = LaunchPicturePath(profile_dir, picture_width, picture_height);
  NSImage* picture = picture_width > 0 ? [[NSImage alloc] initWithContentsOfFile:path] : nil;
  NSBitmapImageRep* pixels = (NSBitmapImageRep*)picture.representations.firstObject;
  const CGFloat scale = window.backingScaleFactor;
  if ([pixels isKindOfClass:NSBitmapImageRep.class] && pixels.CGImage &&
      pixels.pixelsHigh == lround(picture_height * scale)) {
    NSColor* edge = [pixels colorAtX:right ? 0 : pixels.pixelsWide - 1 y:pixels.pixelsHigh / 2];
    window.backgroundColor = [edge colorWithAlphaComponent:1];
    const long rows = pixels.pixelsHigh;
    const long columns = pixels.pixelsWide;
    const long foot = std::clamp(lround(foot_top * scale), 0L, rows);
    const long grows = lround(height * scale) - rows;
    NSView* shown = [[NSView alloc]
        initWithFrame:NSMakeRect(right ? width - columns / scale : 0, 0, columns / scale, height)];
    shown.autoresizingMask = right ? NSViewMinXMargin : NSViewMaxXMargin;
    auto place = [&](long from, long to, long at) {
      if (to <= from) {
        return;
      }
      CGImageRef rows_of = CGImageCreateWithImageInRect(pixels.CGImage,
                                                        CGRectMake(0, from, columns, to - from));
      const NSSize size = NSMakeSize(columns / scale, (to - from) / scale);
      NSImageView* part =
          [NSImageView imageViewWithImage:[[NSImage alloc] initWithCGImage:rows_of size:size]];
      CGImageRelease(rows_of);
      part.imageScaling = NSImageScaleNone;
      part.frame = NSMakeRect(0, height - (at + to - from) / scale, size.width, size.height);
      [shown addSubview:part];
    };
    place(0, foot + std::min(grows, 0L), 0);
    place(foot, rows, foot + grows);
    if (grows > 0) {
      place(foot - grows, foot, foot);
    }
    [content addSubview:shown];
    g_launch_picture = shown;
    fprintf(stderr, "browser: launch picture shown\n");
  }
  [window makeKeyAndOrderFront:nil];
  const bool by_system = getppid() == 1;
  if (by_system && !StageDisplay()) {
    HoldActivationsUntilActive();
  } else if (!StageDisplay()) {
    [NSApp activateIgnoringOtherApps:YES];
  }
  fprintf(stderr, "browser: launched by %s\n", by_system ? "the system" : "its parent");
  [CATransaction flush];
  g_launch_window = window;
}

void host_close_launch_window(void) {
  [g_launch_window orderOut:nil];
  g_launch_window = nil;
  [g_launch_picture removeFromSuperview];
  g_launch_picture = nil;
  [CATransaction flush];
}

AEEventHandlerUPP g_quit_handler;
SRefCon g_quit_refcon;

OSErr LogQuitEvent(const AppleEvent* event, AppleEvent* reply, SRefCon) {
  pid_t sender = 0;
  OSType reason = 0;
  DescType type;
  Size size;
  AEGetAttributePtr(event, keySenderPIDAttr, typeSInt32, &type, &sender, sizeof(sender), &size);
  AEGetParamPtr(event, kAEQuitReason, typeType, &type, &reason, sizeof(reason), &size);
  NSString* name =
      sender ? [NSRunningApplication runningApplicationWithProcessIdentifier:sender].localizedName
             : nil;
  const char why[5] = {char(reason >> 24), char(reason >> 16), char(reason >> 8), char(reason), 0};
  fprintf(stderr, "browser: quit Apple Event from %d %s, reason %s\n", sender,
          name && Checked() ? name.UTF8String : "unknown", reason ? why : "none");
  return g_quit_handler(event, reply, g_quit_refcon);
}

void LogExit() {
  if (pthread_main_np()) {
    fprintf(stderr, "browser: exit on the main thread\n");
    return;
  }
  uint64_t thread = 0;
  pthread_threadid_np(nullptr, &thread);
  char name[64] = "";
  pthread_getname_np(pthread_self(), name, sizeof(name));
  fprintf(stderr, "browser: exit on thread %llx %s, queue %s\n", thread, name,
          dispatch_queue_get_label(DISPATCH_CURRENT_QUEUE_LABEL));
  void* calls[64];
  backtrace_symbols_fd(calls, backtrace(calls, 64), STDERR_FILENO);
}

void host_watch_finished_launching(void (*finished)(void)) {
  [NSUserDefaults.standardUserDefaults registerDefaults:@{
    @"NSAutoFillSystemInsertMenuEnabled" : @NO,
  }];
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidFinishLaunchingNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                WatchHeldKeys();
                if (AEGetEventHandler(kCoreEventClass, kAEQuitApplication, &g_quit_handler,
                                      &g_quit_refcon, false) == noErr &&
                    g_quit_handler) {
                  AEInstallEventHandler(kCoreEventClass, kAEQuitApplication, LogQuitEvent, nullptr,
                                        false);
                }
                atexit(LogExit);
                NSAppleEventDescriptor* launch =
                    NSAppleEventManager.sharedAppleEventManager.currentAppleEvent;
                if (launch.eventClass == kCoreEventClass && launch.eventID == kAEOpenApplication) {
                  finished();
                  return;
                }
                dispatch_async(dispatch_get_main_queue(), ^{
                  finished();
                });
              }];
}

bool host_save_launch_picture(void* ui_view, const char* profile_dir, double width, bool right) {
  NSWindow* window = ((__bridge NSView*)ui_view).window;
  const NSSize size = window.frame.size;
  NSString* path = LaunchPicturePath(profile_dir, size.width, size.height);
  NSFileManager* files = NSFileManager.defaultManager;
  NSString* dir = [NSString stringWithUTF8String:profile_dir];
  for (NSString* name in [files contentsOfDirectoryAtPath:dir error:nil]) {
    if ([name hasPrefix:@"launch-picture-"]) {
      [files removeItemAtPath:[dir stringByAppendingPathComponent:name] error:nil];
    }
  }
  if (!window.visible || (window.styleMask & NSWindowStyleMaskFullScreen) || width < 1) {
    return false;
  }
  using CreateImage = CGImageRef (*)(CGRect, CGWindowListOption, CGWindowID, CGWindowImageOption);
  static const auto create_image =
      reinterpret_cast<CreateImage>(dlsym(RTLD_DEFAULT, "CGWindowListCreateImage"));
  CGImageRef whole =
      create_image ? create_image(CGRectNull, kCGWindowListOptionIncludingWindow,
                                  (CGWindowID)window.windowNumber, kCGWindowImageBoundsIgnoreFraming)
                   : nullptr;
  if (!whole) {
    return false;
  }
  const CGFloat scale = (CGFloat)CGImageGetWidth(whole) / size.width;
  const CGFloat columns = round(width * scale);
  CGImageRef sidebar = CGImageCreateWithImageInRect(
      whole, CGRectMake(right ? CGImageGetWidth(whole) - columns : 0, 0, columns,
                        CGImageGetHeight(whole)));
  CGImageRelease(whole);
  if (!sidebar) {
    return false;
  }
  NSURL* url = [NSURL fileURLWithPath:path];
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
    CGImageDestinationRef png =
        CGImageDestinationCreateWithURL((__bridge CFURLRef)url, CFSTR("public.png"), 1, nullptr);
    if (png) {
      CGImageDestinationAddImage(png, sidebar, nullptr);
      CGImageDestinationFinalize(png);
      CFRelease(png);
    }
    CGImageRelease(sidebar);
  });
  return true;
}

void host_centered(double width, double height, double* x, double* y) {
  NSScreen* main = NSScreen.screens.firstObject;
  NSRect visible = WindowScreen().visibleFrame;
  *x = NSMidX(visible) - width / 2;
  *y = NSHeight(main.frame) - NSMidY(visible) - height / 2;
}

void* host_ui_view(void) {
  auto browser = std::make_unique<Browser>();
  browser->ui_view = [[HostUIView alloc] initWithFrame:NSZeroRect];
  g_browsers.push_back(std::move(browser));
  return (__bridge void*)g_browsers.back()->ui_view;
}

void host_set_window_little(void* ui_view, bool grows) {
  if (Browser* browser = BrowserWithView(ui_view)) {
    browser->little = true;
    browser->grows = grows;
  }
}


static bool g_pressed_key = false;

static void EndLittleOpening(void* ui_view, Browser::Opening stage, const char* how) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || browser->opening != stage) {
    return;
  }
  browser->opening = Browser::Opening::kNone;
  NSWindow* window = browser->window;
  window.opaque = browser->opening_opaque;
  window.hasShadow = browser->opening_shadow;
  [window invalidateShadow];
  fprintf(stderr, "browser: little window %s\n", how);
}

static void HoldLittleWindow(Browser* browser, NSWindow* window) {
  NSView* frame_view = window.contentView.superview;
  frame_view.wantsLayer = YES;
  CALayer* layer = frame_view.layer;
  if (!layer) {
    fprintf(stderr, "browser: little window can't grow, as its frame has no layer\n");
    return;
  }
  const NSRect frame = window.frame;
  NSPoint from = NSMakePoint(NSWidth(frame) / 2, NSHeight(frame) / 2);
  if (!NSApp.active || !g_pressed_key) {
    const NSPoint pointer = NSEvent.mouseLocation;
    from = NSMakePoint(pointer.x - NSMinX(frame), pointer.y - NSMinY(frame));
  }
  const NSRect rest = layer.frame;
  const NSRect small = NSMakeRect(from.x - kLittleGrowFrom.width / 2,
                                  from.y - kLittleGrowFrom.height / 2, kLittleGrowFrom.width,
                                  kLittleGrowFrom.height);
  const double scale_x = NSWidth(small) / NSWidth(rest);
  const double scale_y = NSHeight(small) / NSHeight(rest);
  const double dx = NSMinX(small) - scale_x * NSMinX(rest) - layer.position.x * (1 - scale_x);
  const double dy = NSMinY(small) - scale_y * NSMinY(rest) - layer.position.y * (1 - scale_y);
  browser->opening_small =
      CATransform3DScale(CATransform3DMakeTranslation(dx, dy, 0), scale_x, scale_y, 1);
  browser->opening_fades = g_overlays_still;
  browser->opening_opaque = window.opaque;
  browser->opening_shadow = window.hasShadow;
  browser->opening = Browser::Opening::kHeld;
  window.opaque = NO;
  window.hasShadow = NO;
  CABasicAnimation* hold = [CABasicAnimation
      animationWithKeyPath:browser->opening_fades ? @"opacity" : @"transform"];
  hold.fromValue = browser->opening_fades
                       ? @0
                       : [NSValue valueWithCATransform3D:browser->opening_small];
  hold.toValue = hold.fromValue;
  hold.duration = kLittleHold;
  void* ui_view = (__bridge void*)browser->ui_view;
  [CATransaction begin];
  [CATransaction setCompletionBlock:^{
    EndLittleOpening(ui_view, Browser::Opening::kHeld, "shown ungrown");
  }];
  [layer addAnimation:hold forKey:@"little opening"];
  [CATransaction commit];
  fprintf(stderr, "browser: little window grows from %g %g\n", from.x, NSHeight(frame) - from.y);
}

void host_grow_little_window(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || browser->opening != Browser::Opening::kHeld) {
    return;
  }
  browser->opening = Browser::Opening::kGrowing;
  const bool fades = browser->opening_fades;
  CABasicAnimation* grow =
      [CABasicAnimation animationWithKeyPath:fades ? @"opacity" : @"transform"];
  grow.fromValue = fades ? @0 : [NSValue valueWithCATransform3D:browser->opening_small];
  grow.toValue = fades ? @1 : [NSValue valueWithCATransform3D:CATransform3DIdentity];
  grow.duration = kLittleGrow;
  grow.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
  [CATransaction begin];
  [CATransaction setCompletionBlock:^{
    EndLittleOpening(ui_view, Browser::Opening::kGrowing, "grown");
  }];
  [browser->window.contentView.superview.layer addAnimation:grow forKey:@"little opening"];
  [CATransaction commit];
}

static void ToActiveSpace(NSWindow* window) {
  window.collectionBehavior |= NSWindowCollectionBehaviorMoveToActiveSpace;
  __weak NSWindow* weak = window;
  dispatch_async(dispatch_get_main_queue(), ^{
    weak.collectionBehavior &= ~NSWindowCollectionBehaviorMoveToActiveSpace;
  });
}

static char g_shown_watch;

static void ToActiveSpaceOnceShown(NSWindow* window) {
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  if (id waiting = objc_getAssociatedObject(window, &g_shown_watch)) {
    [center removeObserver:waiting];
    objc_setAssociatedObject(window, &g_shown_watch, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  if (window.visible && (window.occlusionState & NSWindowOcclusionStateVisible)) {
    ToActiveSpace(window);
    return;
  }
  window.collectionBehavior |= NSWindowCollectionBehaviorMoveToActiveSpace;
  __weak NSWindow* weak = window;
  void (^occluded)(NSNotification*) = ^(NSNotification*) {
    NSWindow* shown = weak;
    if (!shown || !(shown.occlusionState & NSWindowOcclusionStateVisible)) {
      return;
    }
    shown.collectionBehavior &= ~NSWindowCollectionBehaviorMoveToActiveSpace;
    [NSNotificationCenter.defaultCenter
        removeObserver:objc_getAssociatedObject(shown, &g_shown_watch)];
    objc_setAssociatedObject(shown, &g_shown_watch, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  };
  id watch = [center addObserverForName:NSWindowDidChangeOcclusionStateNotification
                                 object:window
                                  queue:nil
                             usingBlock:occluded];
  objc_setAssociatedObject(window, &g_shown_watch, watch, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

static void ToShownDesktop(Browser* browser, NSWindow* window) {
  NSWindow* full_screen = nil;
  for (auto& each : g_browsers) {
    if (each.get() != browser && (each->window.styleMask & NSWindowStyleMaskFullScreen)) {
      full_screen = each->window;
      if (full_screen.onActiveSpace) {
        break;
      }
    }
  }
  if (full_screen) {
    window.collectionBehavior =
        (window.collectionBehavior & ~(NSWindowCollectionBehaviorPrimary |
                                       NSWindowCollectionBehaviorFullScreenPrimary)) |
        NSWindowCollectionBehaviorFullScreenAuxiliary;
    if (full_screen.onActiveSpace) {
      fprintf(stderr, "browser: little window over full screen\n");
    } else {
      __block bool said = false;
      __weak NSWindow* weak = full_screen;
      void (^say)(void) = ^{
        if (!said && weak.onActiveSpace) {
          said = true;
          fprintf(stderr, "browser: little window over full screen\n");
        }
      };
      NSNotificationCenter* center = NSWorkspace.sharedWorkspace.notificationCenter;
      __block id watch = nil;
      watch = [center addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification
                                  object:nil
                                   queue:NSOperationQueue.mainQueue
                              usingBlock:^(NSNotification*) {
                                say();
                                if (said) {
                                  [center removeObserver:watch];
                                  watch = nil;
                                }
                              }];
      dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (watch) {
          [center removeObserver:watch];
          watch = nil;
        }
      });
    }
  }
  ToActiveSpaceOnceShown(window);
}

static bool WindowBehind(NSWindow* window, CGWindowID* behind, pid_t* owner) {
  NSArray* windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
      kCGWindowListOptionOnScreenBelowWindow | kCGWindowListExcludeDesktopElements,
      (CGWindowID)window.windowNumber));
  for (NSDictionary* info in windows) {
    if ([info[(id)kCGWindowLayer] intValue] == 0 && [info[(id)kCGWindowAlpha] doubleValue] > 0) {
      *behind = [info[(id)kCGWindowNumber] unsignedIntValue];
      *owner = [info[(id)kCGWindowOwnerPID] intValue];
      return true;
    }
  }
  return false;
}

static bool InFrontOf(NSWindow* window, CGWindowID behind) {
  NSArray* windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
      kCGWindowListOptionOnScreenAboveWindow, behind));
  for (NSDictionary* info in windows) {
    if ([info[(id)kCGWindowNumber] integerValue] == window.windowNumber) {
      return true;
    }
  }
  return false;
}

static IMP g_order_out;

static void OrderLittleOut(NSWindow* self, SEL selector, id sender) {
  Browser* browser = BrowserOf(self);
  NSWindow* key = NSApp.keyWindow;
  while (key && key != self) {
    key = key.parentWindow;
  }
  CGWindowID behind = 0;
  pid_t owner = 0;
  NSRunningApplication* to = nil;
  if (browser && browser->little && key && NSApp.active && self.visible &&
      WindowBehind(self, &behind, &owner) && owner != getpid()) {
    to = [NSRunningApplication runningApplicationWithProcessIdentifier:owner];
  }
  if (to) {
    if (@available(macOS 14, *)) {
      [NSApp yieldActivationToApplication:to];
      [to activateFromApplication:NSRunningApplication.currentApplication options:0];
    }
    [NSApp deactivate];
  }
  ((void (*)(id, SEL, id))g_order_out)(self, selector, sender);
  if (!to) {
    return;
  }
  for (NSWindow* each in NSApp.orderedWindows) {
    if (BrowserOf(each) && each != self && each.visible && InFrontOf(each, behind)) {
      [each orderWindow:NSWindowBelow relativeTo:behind];
    }
  }
  if (Checked()) {
    fprintf(stderr, "browser: little window gave way to %s\n", to.localizedName.UTF8String ?: "");
  }
}

static void WatchLittleOrderingOut(NSWindow* window) {
  const SEL selector = @selector(orderOut:);
  Class kind = window.class;
  if (class_getMethodImplementation(kind, selector) == (IMP)OrderLittleOut) {
    return;
  }
  Method inherited = class_getInstanceMethod(kind, selector);
  g_order_out = method_getImplementation(inherited);
  if (!class_addMethod(kind, selector, (IMP)OrderLittleOut, method_getTypeEncoding(inherited))) {
    g_order_out = method_setImplementation(class_getInstanceMethod(kind, selector),
                                           (IMP)OrderLittleOut);
  }
}

static IMP g_order_front;
static IMP g_make_key_and_order_front;
static IMP g_order_front_regardless;
static IMP g_order_window;

static bool StaysHeld(NSWindow* window) {
  Browser* browser = BrowserOf(window);
  return browser && browser->held;
}

static void OrderHeldFront(NSWindow* self, SEL selector, id sender) {
  if (!StaysHeld(self)) {
    ((void (*)(id, SEL, id))g_order_front)(self, selector, sender);
  }
}

static void MakeHeldKeyAndOrderFront(NSWindow* self, SEL selector, id sender) {
  if (!StaysHeld(self)) {
    ((void (*)(id, SEL, id))g_make_key_and_order_front)(self, selector, sender);
  }
}

static void OrderHeldFrontRegardless(NSWindow* self, SEL selector) {
  if (!StaysHeld(self)) {
    ((void (*)(id, SEL))g_order_front_regardless)(self, selector);
  }
}

static void OrderHeldWindow(NSWindow* self,
                            SEL selector,
                            NSWindowOrderingMode mode,
                            NSInteger relative_to) {
  if (mode == NSWindowOut || !StaysHeld(self)) {
    ((void (*)(id, SEL, NSWindowOrderingMode, NSInteger))g_order_window)(self, selector, mode,
                                                                        relative_to);
  }
}

static void Replace(Class kind, SEL selector, IMP replacement, IMP* original) {
  if (class_getMethodImplementation(kind, selector) == replacement) {
    return;
  }
  Method inherited = class_getInstanceMethod(kind, selector);
  *original = method_getImplementation(inherited);
  if (!class_addMethod(kind, selector, replacement, method_getTypeEncoding(inherited))) {
    *original = method_setImplementation(class_getInstanceMethod(kind, selector), replacement);
  }
}

void host_hold_window(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  NSWindow* window = browser->ui_view.window;
  browser->window = window;
  browser->held = true;
  Class kind = window.class;
  Replace(kind, @selector(orderFront:), (IMP)OrderHeldFront, &g_order_front);
  Replace(kind, @selector(makeKeyAndOrderFront:), (IMP)MakeHeldKeyAndOrderFront,
          &g_make_key_and_order_front);
  Replace(kind, @selector(orderFrontRegardless), (IMP)OrderHeldFrontRegardless,
          &g_order_front_regardless);
  Replace(kind, @selector(orderWindow:relativeTo:), (IMP)OrderHeldWindow, &g_order_window);
  [window orderOut:nil];
  if (Checked()) {
    fprintf(stderr, "browser: window held off screen\n");
  }
}

static void PlaceTitlebarSide(Browser* browser);

static void ShowWindow(void* ui_view, NSWindow* above, bool unseen);

void host_show_window(void* ui_view) {
  ShowWindow(ui_view, nil, false);
}

void host_press_page(void* ui_view, double x, double y) {
  Browser* browser = BrowserWithView(ui_view);
  NSWindow* window = browser ? browser->window : nil;
  if (!window) {
    return;
  }
  const NSPoint at = NSMakePoint(x, NSHeight(window.contentView.bounds) - y);
  for (NSEventType type : {NSEventTypeLeftMouseDown, NSEventTypeLeftMouseUp}) {
    [NSApp postEvent:[NSEvent mouseEventWithType:type
                                        location:at
                                   modifierFlags:0
                                       timestamp:NSProcessInfo.processInfo.systemUptime
                                    windowNumber:window.windowNumber
                                         context:nil
                                      eventNumber:0
                                       clickCount:1
                                         pressure:type == NSEventTypeLeftMouseDown ? 1 : 0]
             atStart:NO];
  }
}

void host_show_settings(void* ui_view) {
  NSWindow* window = ((__bridge NSView*)ui_view).window;
  // Finish the sidebar mouse event before ordering its separate window. On
  // a private display AppKit never makes the app active, so ordering a normal
  // window can silently leave it behind the parent browser after restoration.
  if (StageDisplay()) {
    __weak NSWindow* pending = window;
    dispatch_async(dispatch_get_main_queue(), ^{
      NSWindow* shown = pending;
      if (shown.visible) {
        host_raise_window((__bridge void*)shown.contentView);
        if (Checked()) {
          fprintf(stderr, "browser: staged Settings ordered at %ld, level %ld\n",
                  (long)shown.windowNumber, (long)shown.level);
        }
      }
    });
  } else if (NSApp.active) {
    [window makeKeyAndOrderFront:nil];
  }
}

void host_raise_window(void* ui_view) {
  NSWindow* window = ui_view ? ((__bridge NSView*)ui_view).window : nil;
  if (!window) {
    return;
  }
  for (auto& browser : g_browsers) {
    if (browser->window && browser->window != window) {
      LevelOver(browser->window, false);
      [browser->window orderBack:nil];
    }
  }
  [window orderFrontRegardless];
  [window makeKeyWindow];
}

void host_show_window_behind(void* ui_view, void* above_ui_view) {
  Browser* above = above_ui_view ? BrowserWithView(above_ui_view) : nullptr;
  ShowWindow(ui_view, above ? above->window : nil, false);
}

static bool g_took_first_runs_place;

static __weak NSWindow* g_under_first_run;

static double g_first_run_reveal = 0;

constexpr CGFloat kUnseen = 0.01;

static id g_under_watch;

static void SetUnderFirstRun(NSWindow* window) {
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  if (g_under_watch) {
    [center removeObserver:g_under_watch];
    g_under_watch = nil;
  }
  g_under_first_run = window;
  if (!window) {
    return;
  }
  g_under_watch = [center addObserverForName:NSWindowDidChangeOcclusionStateNotification
                                      object:window
                                       queue:nil
                                  usingBlock:^(NSNotification* notification) {
                                    NSWindow* under = notification.object;
                                    if (under == g_under_first_run &&
                                        under.alphaValue != kUnseen) {
                                      under.alphaValue = kUnseen;
                                    }
                                  }];
}

static void SayOverlayShown(const Overlay& overlay, NSWindow* window) {
  const NSRect content = [window contentRectForFrameRect:window.frame];
  const NSRect frame = overlay.window.frame;
  fprintf(stderr, "browser: %s at %g %g %g %g\n", overlay.name, NSMinX(frame) - NSMinX(content),
          NSMaxY(content) - NSMaxY(frame), NSWidth(frame), NSHeight(frame));
  const NSRect shadow = overlay.shadow.frame;
  const NSRect around = NSInsetRect(frame, -overlay.reach(), -overlay.reach());
  fprintf(stderr, "browser: %s shadow off by %g %g %g %g\n", overlay.name,
          NSMinX(shadow) - NSMinX(around), NSMaxY(around) - NSMaxY(shadow),
          NSWidth(shadow) - NSWidth(around), NSHeight(shadow) - NSHeight(around));
  fprintf(stderr, "browser: %s shown\n", overlay.name);
}

static void RevealUnseenOverlays(NSWindow* window) {
  for (Overlay& overlay : g_overlays) {
    if (!std::exchange(overlay.unseen, false) || !overlay.shown || !overlay.over ||
        overlay.over->window != window) {
      continue;
    }
    NSWindow* shown = overlay.window;
    NSWindow* shadow = overlay.shadow;
    shown.ignoresMouseEvents = NO;
    [NSAnimationContext
        runAnimationGroup:^(NSAnimationContext* context) {
          context.duration = g_first_run_reveal;
          context.timingFunction =
              [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
          shown.animator.alphaValue = 1;
          shadow.animator.alphaValue = 1;
        }
        completionHandler:nil];
    [shown makeKeyAndOrderFront:nil];
    ReleaseKeys(shown);
    SayOverlayShown(overlay, window);
  }
}

static void ShowWindow(void* ui_view, NSWindow* above, bool unseen) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  NSView* view = browser->ui_view;
  NSWindow* window = view.window;
  if (window && window == g_under_first_run && !above) {
    SetUnderFirstRun(nil);
    window.alphaValue = 1;
    [window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
    RevealUnseenOverlays(window);
    return;
  }
  browser->window = window;
  if (browser->held) {
    window.animationBehavior = NSWindowAnimationBehaviorNone;
    g_took_first_runs_place = true;
  }
  browser->held = false;
  PlaceTitlebarSide(browser);
  if (browser->little) {
    ToShownDesktop(browser, window);
    window.animationBehavior = NSWindowAnimationBehaviorNone;
    WatchLittleOrderingOut(window);
  }
  window.title = [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleName"];
  browser->material = WindowMaterial(view.bounds, SystemIsLight());
  [view addSubview:browser->material positioned:NSWindowBelow relativeTo:nil];
  window.alphaValue = unseen ? kUnseen : 1;
  if (g_launch_window && !above) {
    window.animationBehavior = NSWindowAnimationBehaviorNone;
    CaptureLaunchWindow();
    if (g_launch_picture) {
      [view addSubview:g_launch_picture];
    }
  }
  WatchMenus();
  WatchMainWindow();
  WatchDisplayGone();
  __weak NSWindow* shown = window;
  dispatch_async(dispatch_get_main_queue(), ^{
    TellMain(shown, NSApp.active && shown.isMainWindow);
  });
  WatchHeldEscape();
  if (above) {
    [window orderWindow:NSWindowBelow relativeTo:above.windowNumber];
  } else {
    if (browser->grows) {
      browser->grows = false;
      HoldLittleWindow(browser, window);
    }
    if (g_awaiting_activation) {
      [window orderBack:nil];
      g_held_behind = window;
      if (g_launch_window) {
        fprintf(stderr, "browser: launched behind\n");
      }
    } else {
      [window makeKeyAndOrderFront:nil];
      [NSApp activateIgnoringOtherApps:YES];
    }
    [g_launch_window orderOut:nil];
    g_launch_window = nil;
    RevealUnseenOverlays(window);
  }

  constexpr NSEventMask kMouseDown =
      NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
  static bool watching_clicks = false;
  if (!watching_clicks) {
    watching_clicks = true;
    [NSEvent addLocalMonitorForEventsMatchingMask:kMouseDown | NSEventMaskKeyDown
                                          handler:^NSEvent*(NSEvent* event) {
                                            g_pressed_key = event.type == NSEventTypeKeyDown;
                                            if (g_pressed_key) {
                                              RestoreTabResponder(event);
                                            }
                                            return event;
                                          }];
    [NSEvent addLocalMonitorForEventsMatchingMask:kMouseDown
                                          handler:^NSEvent*(NSEvent* event) {
                                            if (HostIsMenuWindow(event.window)) {
                                              return event;
                                            }
                                            for (auto& each : g_browsers) {
                                              if (!event.window) {
                                                break;
                                              }
                                              if (event.window == each->window) {
                                                if (NSApp.isActive &&
                                                    event.timestamp > g_active_since &&
                                                    !each->window.keyWindow &&
                                                    IsTabDialogOf(NSApp.keyWindow, each.get())) {
                                                  fprintf(stderr,
                                                          "browser: a press takes the keyboard "
                                                          "from its window's tab dialog\n");
                                                  [each->window makeKeyWindow];
                                                }
                                                each->find_bar_keyboard = false;
                                                each->offer_keyboard = false;
                                                if (each->find_bar.keyWindow ||
                                                    each->offer.keyWindow) {
                                                  [each->window makeKeyWindow];
                                                }
                                                NSView* content = each->window.contentView;
                                                NSView* hit = [content.superview
                                                    hitTest:event.locationInWindow];
                                                if (hit && [hit isDescendantOf:content] &&
                                                    ![hit isDescendantOf:each->ui_view]) {
                                                  if (g_dialog_shown &&
                                                      g_dialog_over == each.get() &&
                                                      g_dialog.keyWindow &&
                                                      !NSEdgeInsetsEqual(g_dialog_insets,
                                                                         NSEdgeInsetsZero) &&
                                                      NSApp.isActive &&
                                                      event.timestamp > g_active_since) {
                                                    g_dialog_lent = true;
                                                    fprintf(stderr,
                                                            "browser: a press in the pane beside "
                                                            "takes the keyboard from the dialog\n");
                                                    [each->window makeKeyWindow];
                                                  }
                                                  if (g_ui_keyboard_left) {
                                                    g_ui_keyboard_left(
                                                        (__bridge void*)each->ui_view);
                                                  }
                                                }
                                              } else if (event.window == each->find_bar) {
                                                each->find_bar_keyboard = true;
                                                each->offer_keyboard = false;
                                              } else if (event.window == each->offer) {
                                                each->offer_keyboard = true;
                                                each->find_bar_keyboard = false;
                                              }
                                            }
                                            for (int index = 0;
                                                 index < int(std::size(g_overlays)); index++) {
                                              const Overlay& overlay = g_overlays[index];
                                              if (overlay.page && overlay.over &&
                                                  (event.window == overlay.over->reveal ||
                                                   event.window == overlay.over->window)) {
                                                continue;
                                              }
                                              if (event.window != overlay.window && !overlay.unseen) {
                                                host_dismiss_overlay(index);
                                              }
                                            }
                                            if (event.window != g_site_controls) {
                                              DismissSiteControls();
                                            }
                                            if (event.window != g_capture) {
                                              DismissCapture();
                                            }
                                            if (event.window != g_link_preview) {
                                              DismissLinkPreview();
                                            }
                                            return event;
                                          }];
  }
  if (!std::exchange(browser->resize_watched, true)) {
    id watch = [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowDidResizeNotification
                    object:window
                     queue:nil
                usingBlock:^(NSNotification*) {
                  if (browser->find_bar_shown) {
                    PlaceFindBar(browser);
                  }
                  if (browser->offer_shown) {
                    PlaceOffer(browser);
                  }
                  if (g_dialog_shown && g_dialog_over == browser) {
                    [g_dialog setFrame:DialogFrame(browser) display:YES];
                  }
                  if (g_toast_shown && g_toast_over == browser) {
                    PlaceToast();
                  }
                  if (g_foot_bar_shown && g_foot_bar_over == browser) {
                    PlaceFootBar();
                  }
                  if (g_mini_bar_shown && g_mini_bar_over == browser) {
                    PlaceMiniBar();
                  }
                  if (g_site_controls_shown && g_site_controls_over == browser) {
                    PlaceSiteControls();
                    PlaceOverlayShadow(g_site_controls_overlay);
                  }
                  if (g_capture_shown && g_capture_over == browser) {
                    DismissCapture();
                  }
                  if (g_link_preview_shown && g_link_preview_over == browser) {
                    [g_link_preview setFrame:browser->window.frame display:YES];
                  }
                }];
    [browser->watches addObject:watch];
  }
}

size_t host_screens(double* frames, size_t count) {
  NSScreen* main = NSScreen.screens.firstObject;
  NSScreen* first = WindowScreen();
  NSMutableArray<NSScreen*>* screens = [NSMutableArray arrayWithObject:first];
  if (!StageDisplay() && strcmp(getenv("BROWSER_DISPLAY") ?: "", "builtin") != 0) {
    for (NSScreen* screen in NSScreen.screens) {
      if (screen != first) {
        [screens addObject:screen];
      }
    }
  }
  for (size_t i = 0; i < MIN(count, (size_t)screens.count); i++) {
    const NSRect visible = screens[i].visibleFrame;
    frames[i * 4] = NSMinX(visible);
    frames[i * 4 + 1] = NSHeight(main.frame) - NSMaxY(visible);
    frames[i * 4 + 2] = NSWidth(visible);
    frames[i * 4 + 3] = NSHeight(visible);
  }
  return screens.count;
}

NSPoint g_driven_pointer;
bool g_driven_pointer_known = false;

static NSPoint Pointer() {
  return g_driven_pointer_known ? g_driven_pointer : NSEvent.mouseLocation;
}

bool host_app_icon(const char* bundle_id, size_t size, uint8_t* rgba) {
  @autoreleasepool {
    NSWorkspace* workspace = NSWorkspace.sharedWorkspace;
    NSURL* app = [workspace URLForApplicationWithBundleIdentifier:@(bundle_id)];
    if (!app) {
      return false;
    }
    NSImage* icon = [workspace iconForFile:app.path];
    NSBitmapImageRep* bitmap =
        [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                pixelsWide:(NSInteger)size
                                                pixelsHigh:(NSInteger)size
                                             bitsPerSample:8
                                           samplesPerPixel:4
                                                  hasAlpha:YES
                                                  isPlanar:NO
                                            colorSpaceName:NSDeviceRGBColorSpace
                                               bytesPerRow:(NSInteger)size * 4
                                              bitsPerPixel:32];
    if (!icon || !bitmap) {
      return false;
    }
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    [icon drawInRect:NSMakeRect(0, 0, size, size)
            fromRect:NSZeroRect
           operation:NSCompositingOperationCopy
            fraction:1];
    [NSGraphicsContext restoreGraphicsState];
    memcpy(rgba, bitmap.bitmapData, size * size * 4);
    return true;
  }
}

bool host_pointer(double* x, double* y) {
  const NSPoint point = Pointer();
  *x = point.x;
  *y = NSHeight(NSScreen.screens.firstObject.frame) - point.y;
  return true;
}

bool host_window_frame(void* ui_view, double* x, double* y, double* width, double* height) {
  Browser* browser = BrowserWithView(ui_view);
  NSWindow* window = browser ? browser->window : nil;
  if (!window || (window.styleMask & NSWindowStyleMaskFullScreen)) {
    return false;
  }
  const NSRect frame = window.frame;
  *x = NSMinX(frame);
  *y = NSHeight(NSScreen.screens.firstObject.frame) - NSMaxY(frame);
  *width = NSWidth(frame);
  *height = NSHeight(frame);
  return true;
}

void host_cascaded(void* ui_view, double* x, double* y, double* width, double* height) {
  Browser* browser = BrowserWithView(ui_view);
  NSWindow* window = browser ? browser->window : nil;
  if (!window) {
    return;
  }
  NSScreen* main = NSScreen.screens.firstObject;
  NSRect frame = window.frame;
  NSRect visible = (window.screen ?: WindowScreen()).visibleFrame;
  NSPoint top_left = [window cascadeTopLeftFromPoint:NSZeroPoint];
  if (top_left.x + NSWidth(frame) > NSMaxX(visible)) {
    top_left.x = NSMinX(visible);
  }
  if (top_left.y - NSHeight(frame) < NSMinY(visible)) {
    top_left.y = NSMaxY(visible);
  }
  *x = top_left.x;
  *y = NSHeight(main.frame) - top_left.y;
  *width = NSWidth(frame);
  *height = NSHeight(frame);
}

void host_set_window_title(void* ui_view, const char* title) {
  Browser* browser = BrowserWithView(ui_view);
  if (browser && browser->window) {
    browser->window.title = @(title);
  }
}

void host_set_window_light(void* ui_view, bool light) {
  Browser* browser = BrowserWithView(ui_view);
  if (browser && browser->material) {
    SetWindowMaterialLight(browser->material, light);
    for (Overlay& overlay : g_overlays) {
      if (overlay.shown && overlay.over == browser) {
        MatchWindowLook(overlay, browser);
      }
    }
    if (g_site_controls_shown && g_site_controls_over == browser) {
      MatchWindowLook(g_site_controls_overlay, browser);
    }
  }
}

bool host_has_window_material(void) {
  return true;
}

void host_set_app_appearance(int appearance) {
  NSApp.appearance = appearance == 1   ? [NSAppearance appearanceNamed:NSAppearanceNameAqua]
                     : appearance == 2 ? [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua]
                                       : nil;
}

void host_activate(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  NSWindow* window = browser ? browser->window : nil;
  if (!window) {
    return;
  }
  if (browser->little) {
    ToShownDesktop(browser, window);
  }
  if (window.miniaturized) {
    [window deminiaturize:nil];
  }
  [window makeKeyAndOrderFront:nil];
  if (NSWindow* over = KeyWindowOver(browser); over != window) {
    [over makeKeyWindow];
  }
}

void host_set_window_shown(void* ui_view, bool shown) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  NSWindow* window = browser->window;
  if (shown && browser->little) {
    ToShownDesktop(browser, window);
  }
  if (!shown) {
    [window orderOut:nil];
  } else if (window.miniaturized) {
    [window deminiaturize:nil];
  } else {
    [window orderFront:nil];
  }
}

bool host_window_is_key(void* ui_view) {
  return ((__bridge NSView*)ui_view).window.isKeyWindow;
}

bool host_window_shown(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  return browser && browser->window.visible;
}

static int (*g_dock_little)(void);
static void (*g_dock_chosen)(int);
static IMP g_engine_dock_menu;
static void InstallReopen();

@interface DockItems : NSObject
- (void)chose:(NSMenuItem*)item;
@end

@implementation DockItems
- (void)chose:(NSMenuItem*)item {
  HostUserActed();
  g_dock_chosen((int)item.tag);
}
@end

static DockItems* g_dock_items;

static NSMenu* DockMenu(id delegate, SEL selector, NSApplication* app) {
  NSMenu* menu = g_engine_dock_menu
                     ? ((NSMenu * (*)(id, SEL, NSApplication*)) g_engine_dock_menu)(delegate,
                                                                                    selector, app)
                     : nil;
  if (!menu) {
    menu = [[NSMenu alloc] initWithTitle:@""];
  }
  NSInteger at = menu.numberOfItems;
  const SEL command = NSSelectorFromString(@"commandFromDock:");
  for (NSInteger index = menu.numberOfItems - 1; index >= 0; index--) {
    if ([menu itemAtIndex:index].action == command) {
      at = index;
      [menu removeItemAtIndex:index];
    }
  }
  auto add = [&](NSString* title, NSInteger tag) {
    NSMenuItem* item = [[NSMenuItem alloc] initWithTitle:title
                                                  action:@selector(chose:)
                                           keyEquivalent:@""];
    item.target = g_dock_items;
    item.tag = tag;
    [menu insertItem:item atIndex:at++];
  };
  add(@"New Window", 3);
  add(@"New Private Window", 4);
  const int little = g_dock_little();
  if (little >= 0) {
    add(@"New Little Window", 0);
  }
  switch (little) {
    case 1:
      add(@"Hide All Little Windows", 2);
      break;
    case 2:
      add(@"Show All Little Windows", 1);
      break;
  }
  return menu;
}

void host_add_dock_items(int (*little)(void), void (*chosen)(int item)) {
  Class kind = object_getClass(NSApp.delegate);
  if (!kind || g_dock_items) {
    return;
  }
  g_dock_little = little;
  g_dock_chosen = chosen;
  g_dock_items = [[DockItems alloc] init];
  InstallReopen();
  const SEL selector = @selector(applicationDockMenu:);
  if (Method method = class_getInstanceMethod(kind, selector)) {
    g_engine_dock_menu = method_setImplementation(method, (IMP)DockMenu);
  } else {
    class_addMethod(kind, selector, (IMP)DockMenu, "@@:@");
  }
}

static void (*g_little_clicked)(void);
static NSStatusItem* g_little_status_item;

@interface LittleStatusTarget : NSObject
- (void)clicked:(id)sender;
@end

@implementation LittleStatusTarget
- (void)clicked:(id)sender {
  HostUserActed();
  if (g_little_clicked) {
    g_little_clicked();
  }
}
@end

static LittleStatusTarget* g_little_status_target;

NSStatusBarButton* HostLittleStatusButton() {
  return g_little_status_item.button;
}

void host_set_little_task(const char* title, const char* arguments) {}

void host_set_little_status_item(void (*clicked)(void)) {
  if (HostStaged()) {
    return;
  }
  g_little_clicked = clicked;
  if (!clicked) {
    if (g_little_status_item) {
      [NSStatusBar.systemStatusBar removeStatusItem:g_little_status_item];
      g_little_status_item = nil;
    }
    return;
  }
  if (g_little_status_item) {
    return;
  }
  if (!g_little_status_target) {
    g_little_status_target = [[LittleStatusTarget alloc] init];
  }
  NSStatusItem* item =
      [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
  NSImage* image = [NSImage imageWithSystemSymbolName:@"macwindow.badge.plus"
                             accessibilityDescription:@"New Little Window"];
  if (image) {
    item.button.image = image;
  } else {
    item.button.title = @"woven";
  }
  item.button.toolTip = @"New Little Window";
  item.button.target = g_little_status_target;
  item.button.action = @selector(clicked:);
  g_little_status_item = item;
}

void host_watch_key_window(void (*changed)(void* ui_view)) {
  [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidBecomeKeyNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification* notification) {
                                                if (Browser* browser =
                                                        BrowserOf(notification.object)) {
                                                  changed((__bridge void*)browser->ui_view);
                                                }
                                              }];
}

void host_watch_window_main(void (*changed)(void* ui_view, bool main)) {
  g_window_main_changed = changed;
  for (auto& browser : g_browsers) {
    if (browser->window) {
      TellMain(browser->window, NSApp.active && browser->window.isMainWindow);
    }
  }
}

void host_watch_full_screen(void (*changed)(void* ui_view, bool entered)) {
  for (NSNotificationName name in
       @[ NSWindowDidEnterFullScreenNotification, NSWindowDidExitFullScreenNotification ]) {
    const bool entered = name == NSWindowDidEnterFullScreenNotification;
    [NSNotificationCenter.defaultCenter addObserverForName:name
                                                    object:nil
                                                     queue:nil
                                                usingBlock:^(NSNotification* notification) {
                                                  if (Browser* browser =
                                                          BrowserOf(notification.object)) {
                                                    changed((__bridge void*)browser->ui_view,
                                                            entered);
                                                  }
                                                }];
  }
}

static bool (*g_swiped)(void* ui_view, double x, double y, bool back);

bool SwipeBetweenPages(NSWindow* window, NSPoint in_window, bool back) {
  Browser* browser = BrowserOf(window);
  if (!browser || !g_swiped) return false;
  NSView* view = browser->ui_view;
  const NSPoint at = [view convertPoint:in_window fromView:nil];
  const double y = view.isFlipped ? at.y : NSHeight(view.bounds) - at.y;
  return g_swiped((__bridge void*)view, at.x, y, back);
}

void host_watch_swipes(bool (*swiped)(void* ui_view, double x, double y, bool back)) {
  g_swiped = swiped;
  [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskSwipe
                                        handler:^NSEvent*(NSEvent* event) {
                                          if (event.deltaX == 0) return event;
                                          return SwipeBetweenPages(event.window,
                                                                   event.locationInWindow,
                                                                   event.deltaX > 0)
                                                     ? nil
                                                     : event;
                                        }];
}

void host_watch_ui_keyboard(void (*left)(void* ui_view)) {
  g_ui_keyboard_left = left;
}

static NSEventModifierFlags g_lasso_modifier;
static void (*g_lasso)(void*);
static uint64_t g_selection_event;

void host_selection_actions(bool enabled, uint8_t modifier, void (*selected)(void*,double,double),
                            void (*region)(void*)) {
  static id watcher = nil;
  ++g_selection_event;
  if (watcher) {
    [NSEvent removeMonitor:watcher];
    watcher = nil;
  }
  g_lasso = region;
  switch (modifier) {
    case 1: g_lasso_modifier = NSEventModifierFlagOption; break;
    case 2: g_lasso_modifier = NSEventModifierFlagShift; break;
    case 3: g_lasso_modifier = NSEventModifierFlagControl; break;
    case 4: g_lasso_modifier = NSEventModifierFlagCommand; break;
    default: g_lasso_modifier = 0;
  }
  if (!enabled) return;
  // A local monitor only. No system input hooks and no interception of events.
  __block NSPoint down = NSZeroPoint;
  __block __weak NSWindow* pressed = nil;
  watcher = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown |
                NSEventMaskLeftMouseUp | NSEventMaskRightMouseDown | NSEventMaskKeyDown
      handler:^NSEvent*(NSEvent* event) {
    const auto seq = ++g_selection_event;
    if (event.type == NSEventTypeLeftMouseDown) {
      down = event.locationInWindow;
      pressed = event.window;
      return event;
    }
    NSWindow* start = pressed;
    pressed = nil;
    if (event.type != NSEventTypeLeftMouseUp || !start || start != event.window) return event;
    NSPoint pos = event.locationInWindow;
    if (event.clickCount < 2 && std::hypot(pos.x-down.x,pos.y-down.y) < 3) return event;
    Browser* browser = BrowserOf(start);
    if (!browser) return event;
    NSView* page = [start.firstResponder isKindOfClass:NSView.class] ? (NSView*)start.firstResponder : nil;
    if (!page || strcmp(object_getClassName(page),"RenderWidgetHostViewCocoa") != 0 ||
        !NSPointInRect([page convertPoint:pos fromView:nil], page.bounds)) return event;
    __weak NSWindow* window = start;
    __weak NSView* target = page;
    // Chromium commits the new selection after processing mouseUp.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 50 * NSEC_PER_MSEC),dispatch_get_main_queue(),^{
      if (seq != g_selection_event || !window || !target || window.firstResponder != target) return;
      Browser* now = BrowserOf(window);
      if (!now) return;
      NSView* view = now->ui_view;
      NSPoint at = [view convertPoint:pos fromView:nil];
      selected((__bridge void*)view, at.x, (view.isFlipped ? at.y : NSHeight(view.bounds)-at.y)+6);
    });
    return event;
  }];
}

void host_watch_option_taps(void (*tapped)(void* ui_view)) {
  static void (*g_tapped)(void* ui_view);
  g_tapped = tapped;
  static bool alone = false;
  static NSEventModifierFlags held = 0;
  static NSTimeInterval seen = -1;
  static NSTimeInterval first_tap = -1, began = -1;
  static __weak NSWindow* tapped_in = nil;
  constexpr NSEventMask kBetween = NSEventMaskKeyDown | NSEventMaskLeftMouseDown |
                                   NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown |
                                   NSEventMaskScrollWheel | NSEventMaskMagnify;
  [NSEvent
      addLocalMonitorForEventsMatchingMask:NSEventMaskFlagsChanged | kBetween
                                   handler:^NSEvent*(NSEvent* event) {
                                     if (event.type != NSEventTypeFlagsChanged) {
                                       alone = false;
                                       first_tap = -1;
                                       return event;
                                     }
                                     if (event.timestamp <= seen) {
                                       return event;
                                     }
                                     seen = event.timestamp;
                                     constexpr NSEventModifierFlags kModifiers =
                                         NSEventModifierFlagCommand | NSEventModifierFlagShift |
                                         NSEventModifierFlagOption | NSEventModifierFlagControl;
                                     const NSEventModifierFlags was = held;
                                     held = event.modifierFlags & kModifiers;
                                     if (g_lasso_modifier && held == g_lasso_modifier && was == 0) {
                                       began = seen;
                                       alone = true;
                                     } else if (g_lasso_modifier && was == g_lasso_modifier &&
                                                held == 0 && alone && seen-began < 0.4) {
                                       alone = false;
                                       NSWindow* window = NSApp.keyWindow ?: event.window;
                                       if (window && tapped_in == window && seen-first_tap < 0.45) {
                                         first_tap = -1;
                                         if (Browser* browser = BrowserOf(window)) {
                                           g_lasso((__bridge void*)browser->ui_view);
                                         }
                                       } else {
                                         first_tap = seen;
                                         tapped_in = window;
                                       }
                                     } else if (held == NSEventModifierFlagOption && was == 0) {
                                       first_tap = -1;
                                       alone = true;
                                     } else if (held == 0 && was == NSEventModifierFlagOption &&
                                                alone) {
                                       alone = false;
                                       if (Browser* browser = BrowserOf(NSApp.keyWindow)) {
                                         g_tapped((__bridge void*)browser->ui_view);
                                       }
                                     } else {
                                       first_tap = -1;
                                       alone = false;
                                     }
                                     return event;
                                   }];
}

static NSResponder* PageSelectionView(NSWindow* window) {
  NSResponder* view = window.firstResponder;
  if (!view || strcmp(object_getClassName(view), "RenderWidgetHostViewCocoa") != 0 ||
      ![(NSView*)view isDescendantOf:window.contentView] ||
      [view validRequestorForSendType:NSPasteboardTypeString returnType:nil] != view ||
      [view validRequestorForSendType:nil returnType:NSPasteboardTypeString] == view ||
      ![view respondsToSelector:@selector(writeSelectionToPasteboard:types:)]) {
    return nil;
  }
  return view;
}

static bool (*g_find_selection)(void*, bool);
static bool (*g_edit_field)(void*, const char*, bool);

@interface HostEditTarget : NSObject <NSMenuItemValidation>
@end

@implementation HostEditTarget
- (BOOL)findSelection:(NSMenuItem*)item perform:(BOOL)perform {
  NSWindow* window = NSApp.keyWindow;
  NSResponder* view = window.firstResponder;
  if (!view) {
    return NO;
  }
  if (strcmp(object_getClassName(view), "RenderWidgetHostViewCocoa") == 0) {
    Browser* browser = BrowserOf(window);
    return browser && PageSelectionView(window) && g_find_selection &&
           g_find_selection((__bridge void*)browser->ui_view, perform);
  }
  if (![view isKindOfClass:NSTextView.class] || ![(NSTextView*)view selectedRange].length ||
      [[(NSTextView*)view delegate] isKindOfClass:NSSecureTextField.class]) {
    return NO;
  }
  if (perform) {
    [(NSTextView*)view performFindPanelAction:item];
  }
  return YES;
}
- (BOOL)route:(NSMenuItem*)item perform:(BOOL)perform {
  SEL action = item.action;
  if (action == @selector(useSelection:)) {
    return [self findSelection:item perform:perform];
  }
  NSResponder* view = NSApp.keyWindow.firstResponder;
  if ([view isKindOfClass:NSClassFromString(@"GPUIView")]) {
    return g_edit_field && g_edit_field((__bridge void*)view, sel_getName(action), perform);
  }
  if (view && strcmp(object_getClassName(view), "RenderWidgetHostViewCocoa") == 0) {
    BOOL selection = [view validRequestorForSendType:NSPasteboardTypeString returnType:nil] == view;
    BOOL editable = [view validRequestorForSendType:nil returnType:NSPasteboardTypeString] == view;
    BOOL transform = action == @selector(uppercaseWord:) || action == @selector(lowercaseWord:) ||
                     action == @selector(capitalizeWord:);
    if ((action == @selector(delete:) || action == @selector(cut:) || transform) && !editable) {
      return NO;
    }
    if ((action == @selector(paste:) || action == @selector(pasteAndMatchStyle:)) && !editable) {
      return NO;
    }
    if (action == @selector(copy:) && !editable && !selection) {
      return NO;
    }
  }
  id target = [NSApp targetForAction:action];
  if (!target || target == self) {
    return NO;
  }
  if ([target respondsToSelector:@selector(validateMenuItem:)] &&
      ![target validateMenuItem:item]) {
    return NO;
  }
  if ([target respondsToSelector:@selector(validateUserInterfaceItem:)] &&
      ![target validateUserInterfaceItem:item]) {
    return NO;
  }
  return !perform || [NSApp sendAction:action to:target from:item];
}
- (BOOL)validateMenuItem:(NSMenuItem*)item {
  return [self route:item perform:NO];
}
- (void)useSelection:(NSMenuItem*)item { [self findSelection:item perform:YES]; }
- (void)cut:(id)item { [self route:item perform:YES]; }
- (void)copy:(id)item { [self route:item perform:YES]; }
- (void)paste:(id)item { [self route:item perform:YES]; }
- (void)pasteAndMatchStyle:(id)item { [self route:item perform:YES]; }
- (void)delete:(id)item { [self route:item perform:YES]; }
- (void)selectAll:(id)item { [self route:item perform:YES]; }
- (void)undo:(id)item { [self route:item perform:YES]; }
- (void)redo:(id)item { [self route:item perform:YES]; }
- (void)uppercaseWord:(id)item { [self route:item perform:YES]; }
- (void)lowercaseWord:(id)item { [self route:item perform:YES]; }
- (void)capitalizeWord:(id)item { [self route:item perform:YES]; }
@end

static void AttachEditingMenus(NSMenu* edit) {
  if (!edit || [edit itemWithTitle:@"Spelling and Grammar"]) {
    return;
  }
  static HostEditTarget* target = [HostEditTarget new];
  NSInteger select = [edit indexOfItemWithTitle:@"Select All"];
  if (select >= 0) {
    [edit insertItemWithTitle:@"Delete" action:@selector(delete:) keyEquivalent:@"" atIndex:select];
  }
  NSMenu* find = [edit itemWithTitle:@"Find"].submenu;
  NSInteger jump = [find indexOfItemWithTitle:@"Jump to Selection"];
  if (find && jump >= 0) {
    NSMenuItem* use = [find insertItemWithTitle:@"Use Selection for Find"
                                        action:@selector(useSelection:)
                                 keyEquivalent:@""
                                       atIndex:jump];
    use.target = target;
    use.tag = NSFindPanelActionSetFindString;
  }
  NSInteger at = [edit indexOfItemWithTitle:@"AutoFill"];
  if (at < 0) {
    at = edit.numberOfItems;
  }
  auto submenu = [&](NSString* title) {
    NSMenuItem* item = [edit insertItemWithTitle:title action:nullptr keyEquivalent:@"" atIndex:at++];
    item.submenu = [[NSMenu alloc] initWithTitle:title];
    return item.submenu;
  };
  auto add = [](NSMenu* menu, NSString* name, SEL action) {
    [menu addItemWithTitle:name action:action keyEquivalent:@""];
  };
  NSMenu* spelling = submenu(@"Spelling and Grammar");
  add(spelling, @"Show Spelling and Grammar", @selector(showGuessPanel:));
  add(spelling, @"Check Document Now", @selector(checkSpelling:));
  [spelling addItem:NSMenuItem.separatorItem];
  add(spelling, @"Check Spelling While Typing", @selector(toggleContinuousSpellChecking:));
  add(spelling, @"Check Grammar With Spelling", @selector(toggleGrammarChecking:));
  NSMenu* substitutions = submenu(@"Substitutions");
  add(substitutions, @"Show Substitutions", @selector(orderFrontSubstitutionsPanel:));
  [substitutions addItem:NSMenuItem.separatorItem];
  add(substitutions, @"Smart Quotes", @selector(toggleAutomaticQuoteSubstitution:));
  add(substitutions, @"Smart Dashes", @selector(toggleAutomaticDashSubstitution:));
  add(substitutions, @"Text Replacement", @selector(toggleAutomaticTextReplacement:));
  NSMenu* transform = submenu(@"Transformations");
  add(transform, @"Make Uppercase", @selector(uppercaseWord:));
  add(transform, @"Make Lowercase", @selector(lowercaseWord:));
  add(transform, @"Capitalize", @selector(capitalizeWord:));
  for (NSString* name in @[@"Undo", @"Redo", @"Cut", @"Copy", @"Paste", @"Paste and Match Style",
                            @"Delete", @"Select All"]) {
    [edit itemWithTitle:name].target = target;
  }
  for (NSMenuItem* item in transform.itemArray) {
    item.target = target;
  }
  NSMenu* speech = submenu(@"Speech");
  add(speech, @"Start Speaking", @selector(startSpeaking:));
  add(speech, @"Stop Speaking", @selector(stopSpeaking:));
  [edit insertItem:NSMenuItem.separatorItem atIndex:at];
}

void host_attach_system_menus(bool (*find_selection)(void*, bool),
                              bool (*edit_field)(void*, const char*, bool)) {
  g_find_selection = find_selection;
  g_edit_field = edit_field;
  AttachEditingMenus([NSApp.mainMenu itemWithTitle:@"Edit"].submenu);
  for (NSMenuItem* menu in NSApp.mainMenu.itemArray) {
    NSMenuItem* item = [menu.submenu itemWithTitle:@"Services"];
    if (item && item.submenu) {
      NSApp.servicesMenu = item.submenu;
      return;
    }
  }
}

bool host_after_menus(void (*apply)(void)) {
  if (g_menus_open.allObjects.count == 0) {
    return false;
  }
  g_after_menus = apply;
  return true;
}

void host_watch_resigning_active(void (*resigning)(void)) {
  [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationWillResignActiveNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification*) {
                                                resigning();
                                              }];
}

void host_watch_session_lock(void (*locked)(void)) {
  NSNotificationCenter* workspace = NSWorkspace.sharedWorkspace.notificationCenter;
  for (NSString* name in @[ NSWorkspaceWillSleepNotification,
                            NSWorkspaceSessionDidResignActiveNotification,
                            NSWorkspaceScreensDidSleepNotification ]) {
    [workspace addObserverForName:name object:nil queue:NSOperationQueue.mainQueue
                       usingBlock:^(NSNotification*) { locked(); }];
  }
  [NSDistributedNotificationCenter.defaultCenter
      addObserverForName:@"com.apple.screenIsLocked"
                  object:nil
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification*) { locked(); }];
}

void host_watch_active(void (*became_active)(void)) {
  [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidBecomeActiveNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification*) {
                                                became_active();
                                              }];
}

bool host_caret_blink(double* on, double* off) {
  NSUserDefaults* defaults = NSUserDefaults.standardUserDefaults;
  double period = [defaults doubleForKey:@"NSTextInsertionPointBlinkPeriod"];
  double shown = [defaults doubleForKey:@"NSTextInsertionPointBlinkPeriodOn"];
  double hidden = [defaults doubleForKey:@"NSTextInsertionPointBlinkPeriodOff"];
  *on = shown > 0 ? shown : period;
  *off = hidden > 0 ? hidden : period;
  return *on > 0 && *off > 0;
}

bool host_reduce_motion(void) {
  return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

void host_watch_reduce_motion(void (*changed)(void)) {
  [NSWorkspace.sharedWorkspace.notificationCenter
      addObserverForName:NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification
                  object:nil
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification*) {
                changed();
              }];
}

bool host_twelve_hour_clock(void) {
  NSString* format = [NSDateFormatter dateFormatFromTemplate:@"j"
                                                     options:0
                                                      locale:NSLocale.autoupdatingCurrentLocale];
  return [format containsString:@"a"];
}

bool host_is_default_browser(void) {
  NSString* mine = NSBundle.mainBundle.bundleIdentifier;
  for (NSString* link in @[ @"http://", @"https://" ]) {
    NSURL* url = [NSURL URLWithString:link];
    NSURL* app = [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:url];
    if (!app || ![[NSBundle bundleWithURL:app].bundleIdentifier isEqualToString:mine]) {
      return false;
    }
  }
  return true;
}

void host_make_default_browser(void (*answered)(void)) {
  if (HostStaged()) {
    dispatch_async(dispatch_get_main_queue(), ^{
      answered();
    });
    return;
  }
  NSWorkspace* workspace = NSWorkspace.sharedWorkspace;
  NSURL* app = NSBundle.mainBundle.bundleURL;
  void (^done)(void) = ^{
    dispatch_async(dispatch_get_main_queue(), ^{
      answered();
    });
  };
  [workspace setDefaultApplicationAtURL:app
                   toOpenURLsWithScheme:@"http"
                      completionHandler:^(NSError* error) {
                        if (error) {
                          done();
                          return;
                        }
                        [NSWorkspace.sharedWorkspace setDefaultApplicationAtURL:app
                                                           toOpenURLsWithScheme:@"https"
                                                              completionHandler:^(NSError*) {
                                                                done();
                                                              }];
                      }];
  if (@available(macOS 26.4, *)) {
  } else {
    [workspace setDefaultApplicationAtURL:app toOpenContentType:UTTypeHTML completionHandler:nil];
  }
  NSString* asker = @"com.apple.coreservices.uiagent";
  for (NSRunningApplication* agent in
       [NSRunningApplication runningApplicationsWithBundleIdentifier:asker]) {
    [agent activateWithOptions:NSApplicationActivateAllWindows];
  }
}

double host_since_launch(void) {
  struct kinfo_proc process;
  size_t size = sizeof(process);
  int name[] = {CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()};
  if (sysctl(name, 4, &process, &size, nullptr, 0) != 0) {
    return 0;
  }
  struct timeval now;
  gettimeofday(&now, nullptr);
  struct timeval start = process.kp_proc.p_starttime;
  return (now.tv_sec - start.tv_sec) * 1e3 + (now.tv_usec - start.tv_usec) / 1e3;
}

bool host_begin_temporary_session(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->window || browser->temporary_monitor) {
    return false;
  }
  browser->last_input = clock_gettime_nsec_np(CLOCK_MONOTONIC);
  const NSEventMask input =
      NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown |
      NSEventMaskKeyDown | NSEventMaskScrollWheel | NSEventMaskSwipe | NSEventMaskLeftMouseDragged;
  __weak NSWindow* owner = browser->window;
  browser->temporary_monitor = [NSEvent
      addLocalMonitorForEventsMatchingMask:input
                                   handler:^NSEvent*(NSEvent* event) {
                                     for (NSWindow* w = event.window; w; w = w.parentWindow) {
                                       if (w == owner) {
                                         if (Browser* target = BrowserWithView(ui_view)) {
                                           target->last_input = clock_gettime_nsec_np(CLOCK_MONOTONIC);
                                         }
                                         break;
                                       }
                                     }
                                     return event;
                                   }];
  return browser->temporary_monitor != nil;
}

double host_temporary_idle_seconds(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  return browser && browser->temporary_monitor
             ? (clock_gettime_nsec_np(CLOCK_MONOTONIC) - browser->last_input) / 1e9
             : -1.;
}

void host_forget_window(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  for (int index = 0; index < int(std::size(g_overlays)); index++) {
    if (g_overlays[index].shown && g_overlays[index].over == browser) {
      host_dismiss_overlay(index);
    }
  }
  if (g_dialog_shown && g_dialog_over == browser) {
    host_hide_dialog();
  }
  if (g_toast_shown && g_toast_over == browser) {
    host_hide_toast();
  }
  if (g_foot_bar_shown && g_foot_bar_over == browser) {
    host_hide_foot_bar();
  }
  if (g_mini_bar_shown && g_mini_bar_over == browser) {
    host_hide_mini_bar();
  }
  if (g_tooltip_over == browser) {
    host_hide_tooltip(0);
  }
  if (g_card_over == browser) {
    host_hide_hover_card();
  }
  if (g_link_shown && g_link_over == browser) {
    host_hide_link_target(0);
  }
  if (g_drop_targets_shown && g_drop_targets_over == browser) {
    host_hide_drop_targets();
  }
  if (browser->temporary_monitor) {
    [NSEvent removeMonitor:browser->temporary_monitor];
    browser->temporary_monitor = nil;
  }
  if (browser->reveal_monitor) {
    [NSEvent removeMonitor:browser->reveal_monitor];
    browser->reveal_monitor = nil;
  }
  if (g_site_controls_shown && g_site_controls_over == browser) {
    DismissSiteControls();
    host_hide_site_controls();
  }
  if (g_link_preview_shown && g_link_preview_over == browser) {
    DismissLinkPreview();
    host_hide_link_preview();
  }
  if (g_capture_shown && g_capture_over == browser) {
    DismissCapture();
  }
  if (g_toast_monitor && g_toast_over == browser) {
    host_toast_takes_clicks(false);
  }
  for (id watch in browser->watches) {
    [NSNotificationCenter.defaultCenter removeObserver:watch];
  }
  [browser->watches removeAllObjects];
  [browser->material removeFromSuperview];
  browser->material = nil;
  browser->find_bar_shown = false;
  browser->offer_shown = false;
  browser->window = nil;
  browser->ui_view = nil;
  browser->find_bar = nil;
  browser->find_bar_view = nil;
  browser->offer = nil;
  browser->offer_view = nil;
  browser->reveal = nil;
  browser->reveal_view = nil;
}

void host_set_overlay_elevation(int index,
                                float outline_opacity,
                                double outline_radius,
                                float shadow_opacity,
                                double shadow_radius,
                                double shadow_drop) {
  Overlay* overlay = index == HOST_SITE_CONTROLS ? &g_site_controls_overlay
                     : index >= 0 && index < int(std::size(g_overlays)) ? &g_overlays[index]
                                                                          : nullptr;
  if (!overlay || (overlay->outline_opacity == outline_opacity &&
                   overlay->outline_radius == outline_radius &&
                   overlay->shadow_opacity == shadow_opacity &&
                   overlay->shadow_radius == shadow_radius && overlay->shadow_drop == shadow_drop)) {
    return;
  }
  overlay->outline_opacity = outline_opacity;
  overlay->outline_radius = outline_radius;
  overlay->shadow_opacity = shadow_opacity;
  overlay->shadow_radius = shadow_radius;
  overlay->shadow_drop = shadow_drop;
  if (!overlay->shadow_layer) {
    return;
  }
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  overlay->shadow_layer.shadowOpacity = shadow_opacity;
  overlay->shadow_layer.shadowRadius = shadow_radius;
  overlay->shadow_layer.shadowOffset = CGSizeMake(0, -shadow_drop);
  overlay->outline_layer.shadowOpacity = outline_opacity;
  overlay->outline_layer.shadowRadius = outline_radius;
  [CATransaction commit];
  [overlay->shadow setFrame:NSZeroRect display:NO];
}

static void KeyboardFromHidden(const Overlay& overlay);

void host_add_overlay(int index, void* overlay_view, double radius, void (*dismissed)(void)) {
  if (index < 0 || index >= int(std::size(g_overlays))) {
    return;
  }
  Overlay& overlay = g_overlays[index];
  overlay.view = (__bridge NSView*)overlay_view;
  overlay.dismissed = dismissed;
  overlay.radius = radius;
  overlay.window = overlay.view.window;
  MakeOverlay(overlay.window);
  AddBlurAndShadow(overlay);
  overlay.view.layer.contentsGravity = kCAGravityTopLeft;
  Overlay* each = &overlay;
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    if (!each->page) {
                      host_dismiss_overlay(index);
                    }
                  }];
  [center addObserverForName:NSWindowDidBecomeKeyNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    NSWindow* window = notification.object;
                    if (HostIsMenuWindow(window)) {
                      return;
                    }
                    if (each->shown && each->unseen) {
                      NSWindow* card = (__bridge NSWindow*)host_first_run_window();
                      if (window == each->window && card) {
                        [card makeKeyWindow];
                      }
                      return;
                    }
                    Browser* browser = BrowserOf(window);
                    if (each->shown && window == each->window) {
                      KeepFirstResponder(*each);
                    } else if (window == each->window) {
                      KeyboardFromHidden(*each);
                    } else if (each->shown) {
                      if (each->page && each->over && window == each->over->reveal) {
                        return;
                      }
                      if (browser == each->over || IsTabDialogOf(window, each->over)) {
                        fprintf(stderr,
                                "browser: %s takes the keyboard back from its window's %s\n",
                                each->name, ClassName(window.firstResponder));
                        [each->window makeKeyWindow];
                      } else {
                        fprintf(stderr, "browser: %s closes as %s takes the keyboard\n",
                                each->name, ClassName(window));
                        host_dismiss_overlay(index);
                      }
                    } else if (index == 0 && !g_dialog_shown && browser &&
                               std::none_of(std::begin(g_overlays), std::end(g_overlays),
                                            [](const Overlay& other) { return other.shown; })) {
                      if (NSWindow* over = KeyWindowOver(browser); over != window) {
                        [over makeKeyWindow];
                      }
                    }
                  }];
}

static void KeyboardFromHidden(const Overlay& overlay) {
  Browser* over = overlay.over;
  if (!over || std::none_of(g_browsers.begin(), g_browsers.end(),
                            [over](const auto& browser) { return browser.get() == over; })) {
    return;
  }
  fprintf(stderr, "browser: %s hidden, its browser window takes the keyboard\n", overlay.name);
  [KeyWindowOver(over) makeKeyWindow];
}

bool HostMakeOverlayKey(const char* name) {
  for (Overlay& overlay : g_overlays) {
    if (overlay.window && strcmp(overlay.name, name) == 0) {
      overlay.key_at_hide = true;
      return true;
    }
  }
  return false;
}

void host_set_overlay_shape(int index, const double* corners, size_t count) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay) {
    return;
  }
  overlay->corners.assign(corners, corners + 3 * count);
  MaskOverlayBlur(*overlay);
  [overlay->shadow setFrame:NSZeroRect display:NO];
}

void host_set_overlay_page(int index, bool page) {
  if (Overlay* overlay = OverlayAt(index)) {
    overlay->page = page;
  }
}

void host_set_overlay_radius(int index, double radius) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay || overlay->radius == radius) {
    return;
  }
  overlay->radius = radius;
  MaskOverlayBlur(*overlay);
  [overlay->shadow setFrame:NSZeroRect display:NO];
}

void host_set_overlays_still(bool still) {
  g_overlays_still = still;
}

static CATransform3D ShrunkOverlay(const Overlay& overlay, NSView* container, double inset) {
  CALayer* layer = container.layer;
  const NSSize size = container.bounds.size;
  const double grow_x = overlay.grow_x + inset;
  const double grow_y = overlay.grow_y + inset;
  const double x = grow_x - layer.anchorPoint.x * size.width;
  const double y = (container.isFlipped ? grow_y : size.height - grow_y) -
                   layer.anchorPoint.y * size.height;
  CATransform3D shrunk = CATransform3DMakeTranslation(x, y, 0);
  const double scale = g_overlays_still ? 1 : overlay.grow_from;
  shrunk = CATransform3DScale(shrunk, scale, scale, 1);
  return CATransform3DTranslate(shrunk, -x, -y, 0);
}

static void TakeOffShadow(Overlay& overlay) {
  [overlay.shadow.parentWindow removeChildWindow:overlay.shadow];
  [overlay.shadow orderOut:nil];
}

static void GrowOverlay(Overlay& overlay) {
  NSView* container = overlay.view.superview;
  container.wantsLayer = YES;
  CALayer* layer = container.layer;
  NSView* shadow = overlay.shadow.contentView;
  for (CALayer* each in @[ layer, shadow.layer ]) {
    [each removeAnimationForKey:@"shrink"];
  }
  [layer removeAnimationForKey:@"shrink fade"];
  auto grow = [&overlay](NSView* view, double inset) {
    CABasicAnimation* grow = [CABasicAnimation animationWithKeyPath:@"sublayerTransform"];
    grow.fromValue = [NSValue valueWithCATransform3D:ShrunkOverlay(overlay, view, inset)];
    grow.toValue = [NSValue valueWithCATransform3D:CATransform3DIdentity];
    grow.duration = overlay.grow_time;
    grow.timingFunction =
        overlay.curve ?: [CAMediaTimingFunction functionWithControlPoints:0.15:0.75:0.35:1];
    [view.layer addAnimation:grow forKey:@"grow"];
  };
  grow(container, 0);
  grow(shadow, overlay.reach());
  CABasicAnimation* fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
  fade.fromValue = @0;
  fade.toValue = @1;
  fade.duration = overlay.grow_fade;
  fade.timingFunction = overlay.curve;
  [layer addAnimation:fade forKey:@"fade"];
  overlay.shadow.alphaValue = 0;
  CAMediaTimingFunction* curve = overlay.curve;
  [NSAnimationContext
      runAnimationGroup:^(NSAnimationContext* context) {
        context.duration = overlay.grow_time;
        if (curve) {
          context.timingFunction = curve;
        }
        overlay.shadow.animator.alphaValue = 1;
      }
      completionHandler:nil];
}

static void ShrinkOverlay(Overlay& overlay, NSWindow* parent) {
  CALayer* layer = overlay.view.superview.layer;
  NSView* shadow = overlay.shadow.contentView;
  NSWindow* window = overlay.window;
  window.ignoresMouseEvents = YES;
  Overlay* shrinking = &overlay;
  [CATransaction begin];
  [CATransaction setCompletionBlock:^{
    window.ignoresMouseEvents = NO;
    if (shrinking->shown) {
      return;
    }
    [layer removeAnimationForKey:@"shrink"];
    [layer removeAnimationForKey:@"shrink fade"];
    [shadow.layer removeAnimationForKey:@"shrink"];
    [parent removeChildWindow:window];
    [window orderOut:nil];
    TakeOffShadow(*shrinking);
  }];
  CAMediaTimingFunction* timing =
      overlay.curve ?: [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseIn];
  const double seconds = overlay.fade_out > 0 ? overlay.fade_out : kOverlayShrink;
  CABasicAnimation* shrink = [CABasicAnimation animationWithKeyPath:@"sublayerTransform"];
  shrink.toValue =
      [NSValue valueWithCATransform3D:ShrunkOverlay(overlay, overlay.view.superview, 0)];
  CABasicAnimation* shrink_shadow = [CABasicAnimation animationWithKeyPath:@"sublayerTransform"];
  shrink_shadow.toValue =
      [NSValue valueWithCATransform3D:ShrunkOverlay(overlay, shadow, overlay.reach())];
  CABasicAnimation* fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
  fade.toValue = @0;
  for (CABasicAnimation* animation in @[ shrink, shrink_shadow, fade ]) {
    animation.duration = seconds;
    animation.timingFunction = timing;
    animation.fillMode = kCAFillModeForwards;
    animation.removedOnCompletion = NO;
  }
  if (overlay.shrinks) {
    [layer addAnimation:shrink forKey:@"shrink"];
    [shadow.layer addAnimation:shrink_shadow forKey:@"shrink"];
  }
  [layer addAnimation:fade forKey:@"shrink fade"];
  [CATransaction commit];
  [NSAnimationContext
      runAnimationGroup:^(NSAnimationContext* context) {
        context.duration = seconds;
        context.timingFunction = timing;
        overlay.shadow.animator.alphaValue = 0;
      }
      completionHandler:nil];
}

void host_set_overlay_shrink(int index) {
  if (Overlay* overlay = OverlayAt(index)) {
    overlay->shrinks = true;
  }
}

void host_set_overlay_motion(int index,
                             double from,
                             double seconds,
                             double out,
                             double x1,
                             double y1,
                             double x2,
                             double y2) {
  if (Overlay* overlay = OverlayAt(index)) {
    overlay->grow_from = from;
    overlay->grow_time = seconds;
    overlay->grow_fade = seconds;
    overlay->fade_out = out;
    overlay->curve = [CAMediaTimingFunction functionWithControlPoints:x1:y1:x2:y2];
  }
}

void host_set_overlay_growth(int index, double x, double y) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay) {
    return;
  }
  overlay->grows = true;
  overlay->grow_x = x;
  overlay->grow_y = y;
}

void host_show_overlay(int index,
                       void* ui_view,
                       bool centered,
                       double left,
                       double top,
                       double width) {
  Overlay* overlay = OverlayAt(index);
  Browser* browser = BrowserWithView(ui_view);
  if (!overlay || !browser || !browser->window) {
    return;
  }
  const bool moved = overlay->centered != centered || overlay->left != left ||
                     overlay->top != top || overlay->width != width;
  overlay->centered = centered;
  overlay->left = left;
  overlay->top = top;
  overlay->width = width;
  if (overlay->shown && overlay->over == browser) {
    if (!moved) {
      [overlay->window makeKeyAndOrderFront:nil];
      ReleaseKeys(overlay->window);
      return;
    }
  } else {
    for (int other = 0; other < int(std::size(g_overlays)); other++) {
      if (other != index) {
        host_dismiss_overlay(other);
      }
    }
    host_hide_overlay(index);
    overlay->presentation++;
    overlay->shown = true;
    overlay->over = browser;
    MatchWindowLook(*overlay, browser);
    NSWindow* key = NSApp.keyWindow;
    overlay->keyboard_from = IsTabDialogOf(key, browser) ? key : nil;
    HoldKeys(overlay->window);
  }
  overlay->shows_queued++;
  dispatch_async(dispatch_get_main_queue(), ^{
    overlay->shows_queued--;
    GrowAfterShows grow_after;
    if (!overlay->shown) {
      ReleaseKeys(overlay->window);
    }
    if (!overlay->shown || overlay->over != browser) {
      return;
    }
    NSWindow* window = browser->window;
    NSRect content = [window contentRectForFrameRect:window.frame];
    const double height = NSHeight(overlay->window.frame);
    NSRect frame;
    if (centered) {
      frame = NSMakeRect(NSMidX(content) - width / 2, NSMidY(content) + top - height, width,
                         height);
    } else {
      frame = NSMakeRect(NSMinX(content) + left, NSMaxY(content) - top - height,
                         fmin(width, NSWidth(content) - left - (index == 0 ? 0 : 8)), height);
    }
    [overlay->window setFrame:frame display:NO];
    [overlay->view.layer setNeedsDisplay];
    [overlay->view.layer displayIfNeeded];
    PlaceOverlayShadow(*overlay);
    overlay->shadow.alphaValue = 1;
    ToActiveSpace(overlay->window);
    ToActiveSpace(overlay->shadow);
    if (overlay->shadow && overlay->shadow.parentWindow != window) {
      [overlay->shadow.parentWindow removeChildWindow:overlay->shadow];
      AddOver(window, overlay->shadow);
    }
    if (overlay->window.parentWindow && overlay->window.parentWindow != window) {
      [overlay->window.parentWindow removeChildWindow:overlay->window];
    }
    const bool unseen = browser->held || window == g_under_first_run;
    overlay->unseen = unseen;
    overlay->window.ignoresMouseEvents = unseen;
    if (unseen) {
      overlay->shadow.alphaValue = 0;
    }
    [NSAnimationContext
        runAnimationGroup:^(NSAnimationContext* context) {
          context.duration = 0;
          overlay->window.animator.alphaValue = unseen ? kUnseen : 1;
        }
        completionHandler:nil];
    AddOver(window, overlay->window);
    if (unseen) {
      fprintf(stderr, "browser: %s waits under first run\n", overlay->name);
      return;
    }
    if (overlay->grows) {
      GrowOverlay(*overlay);
    }
    [overlay->window makeKeyAndOrderFront:nil];
    ReleaseKeys(overlay->window);
    SayOverlayShown(*overlay, window);
  });
}

void host_set_overlay_height(int index, double height) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay) {
    return;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    if (NSHeight(overlay->window.frame) == height) {
      return;
    }
    NSRect frame = overlay->window.frame;
    [overlay->window
        setFrame:NSMakeRect(NSMinX(frame), NSMaxY(frame) - height, NSWidth(frame), height)
         display:YES];
    if (!overlay->corners.empty()) {
      MaskOverlayBlur(*overlay);
    }
    [overlay->view.layer setNeedsDisplay];
    [overlay->view.layer displayIfNeeded];
    PlaceOverlayShadow(*overlay);
    fprintf(stderr, "browser: %s height %g\n", overlay->name, height);
  });
}

void host_hide_overlay(int index) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay || !overlay->shown) {
    return;
  }
  overlay->shown = false;
  if (g_tooltip_shown && g_tooltip_overlay == index) {
    host_hide_tooltip(0);
    if (g_tooltip_away) {
      g_tooltip_away();
    }
  }
  Browser* browser = overlay->over;
  if (overlay->grows && (overlay->shrinks || overlay->fade_out > 0) && overlay->window.visible) {
    ShrinkOverlay(*overlay, browser->window);
  } else {
    [browser->window removeChildWindow:overlay->window];
    [overlay->window orderOut:nil];
    TakeOffShadow(*overlay);
  }
  GiveKeyboardBackAfter(*overlay, browser);
  fprintf(stderr, "browser: %s hidden\n", overlay->name);
  if (overlay->key_at_hide) {
    overlay->key_at_hide = false;
    fprintf(stderr, "browser: made %s key\n", overlay->name);
    [overlay->window makeKeyWindow];
  }
}

void host_dismiss_overlay(int index) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay || !overlay->shown) {
    return;
  }
  host_hide_overlay(index);
  if (void (*dismissed)(void) = overlay->dismissed) {
    // A click in the sidebar can dismiss one task and present another in the
    // same panel before this callback runs. Never clear the new presentation.
    const auto presentation = overlay->presentation;
    dispatch_async(dispatch_get_main_queue(), ^{
      if (presentation == overlay->presentation) {
        dismissed();
      }
    });
  }
}

void host_take_overlay_keyboard(int index) {
  Overlay* overlay = OverlayAt(index);
  if (!overlay || !overlay->shown || overlay->unseen || !overlay->window.visible ||
      !NSApp.active) {
    return;
  }
  if (overlay->window.keyWindow) {
    KeepFirstResponder(*overlay);
    return;
  }
  NSWindow* key = NSApp.keyWindow;
  if (key && (HostIsMenuWindow(key) || BrowserOf(key) != overlay->over)) {
    return;
  }
  fprintf(stderr, "browser: %s takes the keyboard back from %s\n", overlay->name,
          key ? ClassName(key.firstResponder) : "no window");
  [overlay->window makeKeyWindow];
  KeepFirstResponder(*overlay);
}

void host_hold_keys(void) {
  HoldKeys(nil);
}

void host_release_held_keys(void) {
  if (g_holding_keys && !g_keys_for) {
    ReleaseKeys(nil);
  }
}

void host_add_find_bar(void* ui_view, void* find_bar_view, double right, double top) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  NSView* view = (__bridge NSView*)find_bar_view;
  NSWindow* find_bar = view.window;
  const bool added = browser->find_bar != find_bar;
  browser->find_bar_view = view;
  browser->find_bar = find_bar;
  browser->find_bar_right = right;
  browser->find_bar_top = top;
  if (added) {
    MakeOverlay(browser->find_bar);
    browser->find_bar.styleMask = NSWindowStyleMaskBorderless;
    browser->find_bar.hasShadow = NO;
    [browser->watches addObject:[NSNotificationCenter.defaultCenter
                                    addObserverForName:NSWindowDidResizeNotification
                                                object:find_bar
                                                 queue:nil
                                            usingBlock:^(NSNotification*) {
                                              if (browser->find_bar_shown && browser->window) {
                                                PlaceFindBar(browser);
                                              }
                                            }]];
  }
  if (browser->find_bar_shown && browser->window) {
    PlaceFindBar(browser);
  }
}

void host_show_find_bar(void* ui_view, bool keyboard) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->find_bar || !browser->window) {
    return;
  }
  NSWindow* find_bar = browser->find_bar;
  browser->find_bar_keyboard = browser->find_bar_keyboard || keyboard;
  if (keyboard) {
    browser->offer_keyboard = false;
  }
  if (browser->find_bar_shown) {
    if (keyboard && find_bar.visible) {
      [find_bar makeKeyAndOrderFront:nil];
      ReleaseKeys(find_bar);
    } else if (keyboard) {
      HoldKeys(find_bar);
    }
    return;
  }
  browser->find_bar_shown = true;
  if (keyboard) {
    HoldKeys(find_bar);
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!browser->find_bar_shown) {
      ReleaseKeys(find_bar);
      return;
    }
    [browser->find_bar_view.layer setNeedsDisplay];
    [browser->find_bar_view.layer displayIfNeeded];
    [find_bar invalidateShadow];
    PlaceFindBar(browser);
    AddOver(browser->window, find_bar);
    if (browser->find_bar_keyboard) {
      [find_bar makeKeyAndOrderFront:nil];
      ReleaseKeys(find_bar);
    } else {
      RaiseOverlays(browser, find_bar);
    }
    if (browser->offer_shown) {
      PlaceOffer(browser);
    }
    fprintf(stderr, "browser: find bar shown\n");
  });
}

NSView* FindPageView(NSView* root, NSView* skip) {
  if (!root || root == skip || root.hidden) {
    return nil;
  }
  if (strcmp(object_getClassName(root), "RenderWidgetHostViewCocoa") == 0) {
    return root;
  }
  for (NSView* child in root.subviews) {
    if (NSView* found = FindPageView(child, skip)) {
      return found;
    }
  }
  return nil;
}

static size_t SelectionBytes(NSString* text,uint8_t* out,size_t len) {
  if (!text.length || text.length > len) return 0;
  NSData* data = [text dataUsingEncoding:NSUTF8StringEncoding];
  if (!data.length || data.length > len) return 0;
  memcpy(out, data.bytes, data.length);
  return data.length;
}

size_t host_selected_text(void* ui_view,uint8_t* out,size_t len) {
  Browser* browser = BrowserWithView(ui_view);
  NSResponder* view = browser ? PageSelectionView(browser->window) : nil;
  if (!view) return 0;
  // Chromium exposes non-editable selection through the native Services API.
  // Never read or overwrite the user's clipboard to find it.
  NSPasteboard* p = [NSPasteboard pasteboardWithUniqueName];
  NSString* text = nil;
  if ([(id)view writeSelectionToPasteboard:p types:@[NSPasteboardTypeString]]) {
    text = [p stringForType:NSPasteboardTypeString];
  }
  [p releaseGlobally];
  return SelectionBytes(text,out,len);
}

size_t host_recognize_text(const uint8_t* png,size_t length,bool code,uint8_t* out,size_t len) {
  @autoreleasepool {
    if (!length || length > 64*1024*1024) return 0;
    NSData* data = [NSData dataWithBytesNoCopy:const_cast<uint8_t*>(png) length:length freeWhenDone:NO];
    VNImageRequestHandler* handler = [[VNImageRequestHandler alloc] initWithData:data options:@{}];
    // The accurate model can spend tens of seconds warming up. Printed
    // browser text normally needs only the fast recognizer.
    for (auto level : {VNRequestTextRecognitionLevelFast,VNRequestTextRecognitionLevelAccurate}) {
      VNRecognizeTextRequest* request = [VNRecognizeTextRequest new];
      request.recognitionLevel = level;
      request.usesLanguageCorrection = !code;
      if (![handler performRequests:@[request] error:nil]) continue;
      NSMutableArray<NSString*>* lines = [NSMutableArray array];
      size_t count = 0;
      for (VNRecognizedTextObservation* line in request.results) {
        NSString* item = [line topCandidates:1].firstObject.string;
        if (!item.length) continue;
        count += item.length;
        if (count > len) return 0;
        [lines addObject:item];
      }
      if (lines.count) return SelectionBytes([lines componentsJoinedByString:@"\n"],out,len);
    }
    return 0;
  }
}

void host_release_find_bar_keyboard(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->window) {
    return;
  }
  browser->find_bar_keyboard = false;
  if (browser->find_bar.keyWindow || !NSApp.keyWindow) {
    [browser->window makeKeyWindow];
  }
}

void host_focus_page_view(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->window) {
    return;
  }
  NSWindow* window = browser->window;
  NSResponder* first = window.firstResponder;
  const bool needs_page =
      !first || first == window || first == window.contentView ||
      ([first isKindOfClass:NSView.class] && [(NSView*)first isDescendantOf:browser->ui_view]);
  if (!needs_page) {
    return;
  }
  if (NSView* page = FindPageView(window.contentView, browser->ui_view)) {
    if (browser->reveal && NSApp.keyWindow == browser->reveal) {
      [window makeKeyWindow];
    }
    [window makeFirstResponder:page];
  }
}

void host_add_offer(void* ui_view, void* offer_view, double right, double top) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  browser->offer_view = (__bridge NSView*)offer_view;
  browser->offer = browser->offer_view.window;
  browser->offer_right = right;
  browser->offer_top = top;
  MakeOverlay(browser->offer);
  browser->offer.styleMask = NSWindowStyleMaskBorderless;
  browser->offer.hasShadow = YES;
}

void host_show_offer(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->offer || !browser->window || browser->offer_shown) {
    return;
  }
  browser->offer_shown = true;
  NSWindow* offer = browser->offer;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!browser->offer_shown) {
      return;
    }
    [browser->offer_view.layer setNeedsDisplay];
    [browser->offer_view.layer displayIfNeeded];
    [offer invalidateShadow];
    PlaceOffer(browser);
    AddOver(browser->window, offer);
    RaiseOverlays(browser, offer);
    if (g_dialog_shown && g_dialog_over == browser && g_dialog.visible) {
      [g_dialog orderWindow:NSWindowAbove relativeTo:offer.windowNumber];
    }
    fprintf(stderr, "browser: offer shown\n");
  });
}

void host_hide_offer(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->offer_shown) {
    return;
  }
  browser->offer_shown = false;
  browser->offer_keyboard = false;
  const bool had_keyboard = browser->offer.keyWindow;
  [browser->window removeChildWindow:browser->offer];
  [browser->offer orderOut:nil];
  if (had_keyboard) {
    [browser->window makeKeyWindow];
  }
  fprintf(stderr, "browser: offer hidden\n");
}

void host_set_pane_corner(void* ui_view, double left, double right, double top) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  browser->page_left = left;
  browser->page_right = right;
  browser->page_top = top;
  if (browser->find_bar_shown) {
    PlaceFindBar(browser);
  }
  if (browser->offer_shown) {
    PlaceOffer(browser);
  }
  if (g_toast_shown && g_toast_over == browser) {
    PlaceToast();
  }
}

void host_add_drop_targets(void* view) {
  g_drop_targets_view = (__bridge NSView*)view;
  g_drop_targets = g_drop_targets_view.window;
  MakeOverlay(g_drop_targets);
  g_drop_targets.styleMask = NSWindowStyleMaskBorderless;
  g_drop_targets.hasShadow = NO;
  g_drop_targets.ignoresMouseEvents = YES;
}

void host_show_drop_targets(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_drop_targets || !browser || !browser->window) {
    return;
  }
  if (g_drop_targets_shown && g_drop_targets_over != browser) {
    host_hide_drop_targets();
  }
  if (g_drop_targets_shown) {
    return;
  }
  g_drop_targets_shown = true;
  g_drop_targets_over = browser;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_drop_targets_shown || g_drop_targets_over != browser ||
        g_drop_targets.parentWindow) {
      return;
    }
    NSWindow* window = browser->window;
    [g_drop_targets setFrame:[window contentRectForFrameRect:window.frame] display:NO];
    [g_drop_targets_view.layer setNeedsDisplay];
    [g_drop_targets_view.layer displayIfNeeded];
    AddOver(window, g_drop_targets);
    fprintf(stderr, "browser: drop targets shown\n");
  });
}

void host_hide_drop_targets(void) {
  g_drop_targets_shown = false;
  if (!g_drop_targets.parentWindow) {
    return;
  }
  [g_drop_targets.parentWindow removeChildWindow:g_drop_targets];
  [g_drop_targets orderOut:nil];
  fprintf(stderr, "browser: drop targets hidden\n");
}

void host_add_dialog(void* dialog_view) {
  g_dialog_view = (__bridge NSView*)dialog_view;
  g_dialog = g_dialog_view.window;
  MakeOverlay(g_dialog);
  g_dialog.hasShadow = NO;
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSWindowDidBecomeKeyNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                if (notification.object == g_dialog) {
                  g_dialog_lent = false;
                }
                if (g_dialog_shown && !g_dialog_lent && !g_dialog_leaving &&
                    notification.object != g_dialog &&
                    !HostIsMenuWindow(notification.object) &&
                    (NSEdgeInsetsEqual(g_dialog_insets, NSEdgeInsetsZero) ||
                     notification.object == g_dialog_over->window)) {
                  [g_dialog makeKeyWindow];
                }
              }];
}

void host_show_dialog(void* ui_view, double x, double y, double width, double height,
                      bool keyboard) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_dialog || !browser || !browser->window) {
    return;
  }
  NSRect content = [browser->window contentRectForFrameRect:browser->window.frame];
  g_dialog_insets = width > 0 ? NSEdgeInsetsMake(y, x, NSHeight(content) - y - height,
                                                 NSWidth(content) - x - width)
                              : NSEdgeInsetsZero;
  if (g_dialog_shown) {
    if (g_dialog_over != browser) {
      return;
    }
    [g_dialog setFrame:DialogFrame(browser) display:YES];
    if (!keyboard) {
      g_dialog_lent = true;
      if (g_dialog.isKeyWindow) {
        [browser->window makeKeyWindow];
      }
    } else if (g_dialog_lent) {
      g_dialog_lent = false;
      if (browser->window.isKeyWindow) {
        [g_dialog makeKeyWindow];
      }
    }
    return;
  }
  g_dialog_shown = true;
  g_dialog_lent = !keyboard;
  g_dialog_leaving = false;
  g_dialog.ignoresMouseEvents = NO;
  g_dialog_over = browser;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_dialog_shown) {
      return;
    }
    [g_dialog setFrame:DialogFrame(browser) display:NO];
    [g_dialog_view.layer setNeedsDisplay];
    [g_dialog_view.layer displayIfNeeded];
    AddOver(browser->window, g_dialog);
    if (g_dialog_lent) {
      [g_dialog orderFront:nil];
    } else {
      [g_dialog makeKeyAndOrderFront:nil];
    }
    fprintf(stderr, "browser: dialog window shown%s\n", g_dialog_lent ? " at rest" : "");
  });
}

void host_hide_dialog(void) {
  if (!g_dialog_shown) {
    return;
  }
  g_dialog_shown = false;
  g_dialog_lent = false;
  g_dialog_leaving = false;
  g_dialog.ignoresMouseEvents = NO;
  Browser* browser = g_dialog_over;
  const bool key = g_dialog.isKeyWindow || !NSApp.keyWindow;
  [browser->window removeChildWindow:g_dialog];
  [g_dialog orderOut:nil];
  if (key) {
    [KeyWindowOver(browser) makeKeyWindow];
  }
}

void host_dialog_leaving(void) {
  if (!g_dialog_shown || g_dialog_leaving) {
    return;
  }
  g_dialog_leaving = true;
  g_dialog.ignoresMouseEvents = YES;
  if (g_dialog.isKeyWindow) {
    [KeyWindowOver(g_dialog_over) makeKeyWindow];
  }
  fprintf(stderr, "browser: dialog gives the keyboard back\n");
}

void host_add_site_controls(void* view, void (*dismissed)(void)) {
  g_site_controls_view = (__bridge NSView*)view;
  g_site_controls = g_site_controls_view.window;
  g_site_controls_dismissed = dismissed;
  MakeOverlay(g_site_controls);
  Overlay& overlay = g_site_controls_overlay;
  overlay.view = g_site_controls_view;
  overlay.window = g_site_controls;
  AddBlurAndShadow(overlay);
  g_site_controls_view.layer.contentsGravity = kCAGravityTopLeft;
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    DismissSiteControls();
                  }];
  [center addObserverForName:NSWindowDidBecomeKeyNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    NSWindow* window = notification.object;
                    if (!g_site_controls_shown || g_site_controls_released ||
                        window == g_site_controls || !g_site_controls.visible ||
                        HostIsMenuWindow(window)) {
                      return;
                    }
                    if (BrowserOf(window) == g_site_controls_over ||
                        IsTabDialogOf(window, g_site_controls_over)) {
                      [g_site_controls makeKeyWindow];
                    } else {
                      DismissSiteControls();
                    }
                  }];
}

void host_set_site_controls_shape(const double* corners, size_t count) {
  g_site_controls_overlay.corners.assign(corners, corners + 3 * count);
}

namespace {

void ShapeSiteControls() {
  Overlay& overlay = g_site_controls_overlay;
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  overlay.blur.frame = overlay.view.frame;
  overlay.shadow_layer.superlayer.affineTransform = CGAffineTransformIdentity;
  [CATransaction commit];
  MaskOverlayBlur(overlay);
  [overlay.shadow setFrame:NSZeroRect display:NO];
  PlaceOverlayShadow(overlay);
}

}

void host_show_site_controls(void* ui_view, double left, double top, double width, double height) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_site_controls || !browser || !browser->window) {
    return;
  }
  if (g_site_controls_shown && g_site_controls_over != browser) {
    host_hide_site_controls();
  }
  g_site_controls_shown = true;
  g_site_controls_released = false;
  g_site_controls_over = browser;
  g_site_controls_left = left;
  g_site_controls_top = top;
  g_site_controls.ignoresMouseEvents = NO;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_site_controls_shown || g_site_controls_released || g_site_controls_over != browser) {
      return;
    }
    NSWindow* window = browser->window;
    Overlay& overlay = g_site_controls_overlay;
    MatchWindowLook(overlay, browser);
    [g_site_controls setFrame:NSMakeRect(0, 0, width, height) display:NO];
    PlaceSiteControls();
    [g_site_controls_view.layer setNeedsDisplay];
    [g_site_controls_view.layer displayIfNeeded];
    ShapeSiteControls();
    overlay.blur.alphaValue = 0;
    overlay.shadow.alphaValue = 0;
    if (overlay.shadow && overlay.shadow.parentWindow != window) {
      [overlay.shadow.parentWindow removeChildWindow:overlay.shadow];
      AddOver(window, overlay.shadow);
    }
    AddOver(window, g_site_controls);
    [g_site_controls makeKeyAndOrderFront:nil];
    fprintf(stderr, "browser: site controls at %g %g %g %g\n", left, top, width, height);
    fprintf(stderr, "browser: site controls shown\n");
  });
}

void host_set_site_controls_height(double height) {
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_site_controls_shown || NSHeight(g_site_controls.frame) == height) {
      return;
    }
    NSRect frame = g_site_controls.frame;
    [g_site_controls
        setFrame:NSMakeRect(NSMinX(frame), NSMaxY(frame) - height, NSWidth(frame), height)
         display:NO];
    [g_site_controls_view.layer setNeedsDisplay];
    [g_site_controls_view.layer displayIfNeeded];
    ShapeSiteControls();
    fprintf(stderr, "browser: site controls height %g\n", height);
  });
}

void host_site_controls_drew(double scale, double opacity, double x, double y) {
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_site_controls_shown) {
      return;
    }
    Overlay& overlay = g_site_controls_overlay;
    const NSRect full = overlay.view.frame;
    const double up = NSHeight(full) - y;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    overlay.blur.frame =
        NSMakeRect(NSMinX(full) + x * (1 - scale), NSMinY(full) + up * (1 - scale),
                   NSWidth(full) * scale, NSHeight(full) * scale);
    overlay.blur.alphaValue = opacity;
    CALayer* holder = overlay.shadow_layer.superlayer;
    const double reach = overlay.reach();
    const CGPoint about = CGPointMake(reach + x, reach + up);
    const CGPoint middle = holder.position;
    holder.affineTransform =
        CGAffineTransformMake(scale, 0, 0, scale, (1 - scale) * (about.x - middle.x),
                              (1 - scale) * (about.y - middle.y));
    [CATransaction commit];
    overlay.shadow.alphaValue = opacity;
  });
}

void host_release_site_controls(void) {
  if (!g_site_controls_shown || g_site_controls_released) {
    return;
  }
  g_site_controls_released = true;
  g_site_controls.ignoresMouseEvents = YES;
  if (g_site_controls.keyWindow) {
    Browser* browser = g_site_controls_over;
    [KeyWindowOver(browser) makeKeyWindow];
  }
  fprintf(stderr, "browser: site controls released\n");
}

void host_hide_site_controls(void) {
  if (!g_site_controls_shown) {
    return;
  }
  host_release_site_controls();
  g_site_controls_shown = false;
  [g_site_controls_over->window removeChildWindow:g_site_controls];
  [g_site_controls orderOut:nil];
  TakeOffShadow(g_site_controls_overlay);
  fprintf(stderr, "browser: site controls hidden\n");
}

void* host_add_link_preview(void* view, void (*dismissed)(void)) {
  g_link_preview_view = (__bridge NSView*)view;
  g_link_preview = g_link_preview_view.window;
  g_link_preview_dismissed = dismissed;
  MakeOverlay(g_link_preview);
  g_link_preview.hasShadow = NO;
  g_link_preview_page = [[HostPageHolder alloc] initWithFrame:g_link_preview_view.frame];
  g_link_preview_page.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  g_link_preview_page.wantsLayer = YES;
  [g_link_preview_view.superview addSubview:g_link_preview_page
                                 positioned:NSWindowAbove
                                 relativeTo:g_link_preview_view];
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSWindowDidBecomeKeyNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSWindow* window = notification.object;
                if (!g_link_preview_shown || g_link_preview_released ||
                    window == g_link_preview || !g_link_preview.visible) {
                  return;
                }
                if (BrowserOf(window) == g_link_preview_over ||
                    IsTabDialogOf(window, g_link_preview_over)) {
                  [g_link_preview makeKeyWindow];
                } else {
                  DismissLinkPreview();
                }
              }];
  return (__bridge void*)g_link_preview_page;
}

void host_show_link_preview(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_link_preview || !browser || !browser->window) {
    return;
  }
  if (g_link_preview_shown && g_link_preview_over != browser) {
    host_hide_link_preview();
  }
  g_link_preview_shown = true;
  g_link_preview_released = false;
  g_link_preview_over = browser;
  g_link_preview.ignoresMouseEvents = NO;
  g_link_preview_page.alphaValue = 0;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_link_preview_shown || g_link_preview_released || g_link_preview_over != browser) {
      return;
    }
    NSWindow* window = browser->window;
    [g_link_preview setFrame:window.frame display:NO];
    [g_link_preview_view.layer setNeedsDisplay];
    [g_link_preview_view.layer displayIfNeeded];
    AddOver(window, g_link_preview);
    [g_link_preview makeKeyAndOrderFront:nil];
    fprintf(stderr, "browser: link preview shown\n");
  });
}

void host_link_preview_drew(double left,
                            double top,
                            double width,
                            double height,
                            double radius,
                            double opacity) {
  dispatch_async(dispatch_get_main_queue(), ^{
    NSView* page = g_link_preview_page.subviews.firstObject;
    if (!g_link_preview_shown || !page || NSWidth(page.frame) <= 0 || NSHeight(page.frame) <= 0) {
      return;
    }
    CALayer* layer = g_link_preview_page.layer;
    const NSRect rest = page.frame;
    const NSSize size = g_link_preview_page.bounds.size;
    const bool down = layer.geometryFlipped;
    auto up = [&](double y, double height) { return down ? y : size.height - y - height; };
    const double scale_x = width / NSWidth(rest);
    const double scale_y = height / NSHeight(rest);
    const double anchor_x = layer.anchorPoint.x * size.width;
    const double anchor_y = layer.anchorPoint.y * size.height;
    const double rest_y = up(NSMinY(rest), NSHeight(rest));
    const double now_y = up(top, height);
    const double dx = left - scale_x * NSMinX(rest) - anchor_x * (1 - scale_x);
    const double dy = now_y - scale_y * rest_y - anchor_y * (1 - scale_y);
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.sublayerTransform = scale_x == 1 && scale_y == 1 && dx == 0 && dy == 0
                                  ? CATransform3DIdentity
                                  : CATransform3DScale(CATransform3DMakeTranslation(dx, dy, 0),
                                                       scale_x, scale_y, 1);
    page.layer.cornerRadius = 2 * radius / (scale_x + scale_y);
    [CATransaction commit];
    g_link_preview_page.alphaValue = opacity;
  });
}

void host_release_link_preview(void) {
  if (!g_link_preview_shown || g_link_preview_released) {
    return;
  }
  g_link_preview_released = true;
  g_link_preview.ignoresMouseEvents = YES;
  if (g_link_preview.keyWindow) {
    [KeyWindowOver(g_link_preview_over) makeKeyWindow];
  }
  fprintf(stderr, "browser: link preview released\n");
}

void host_hide_link_preview(void) {
  if (!g_link_preview_shown) {
    return;
  }
  host_release_link_preview();
  g_link_preview_shown = false;
  [g_link_preview_over->window removeChildWindow:g_link_preview];
  [g_link_preview orderOut:nil];
  g_link_preview_page.layer.sublayerTransform = CATransform3DIdentity;
  g_link_preview_page.alphaValue = 1;
  fprintf(stderr, "browser: link preview hidden\n");
}

void host_add_capture(void* view, void (*dismissed)(void)) {
  g_capture_view = (__bridge NSView*)view;
  g_capture = g_capture_view.window;
  g_capture_dismissed = dismissed;
  g_capture_cursor = CameraCursor();
  MakeOverlay(g_capture);
  g_capture.styleMask = NSWindowStyleMaskBorderless;
  g_capture.hasShadow = NO;
  [g_capture disableCursorRects];
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    DismissCapture();
                  }];
  [center addObserverForName:NSWindowDidBecomeKeyNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    NSWindow* window = notification.object;
                    if (!g_capture_shown || window == g_capture || !g_capture.visible ||
                        HostIsMenuWindow(window)) {
                      return;
                    }
                    if (BrowserOf(window) == g_capture_over ||
                        IsTabDialogOf(window, g_capture_over)) {
                      [g_capture makeKeyWindow];
                    } else {
                      DismissCapture();
                    }
                  }];
}

void host_show_capture(void* ui_view, double left, double top, double width, double height) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_capture || !browser || !browser->window) {
    return;
  }
  if (g_capture_shown && g_capture_over != browser) {
    host_hide_capture();
  }
  g_capture_shown = true;
  g_capture_over = browser;
  g_capture_camera = true;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_capture_shown || g_capture_over != browser || g_capture.parentWindow) {
      return;
    }
    NSWindow* window = browser->window;
    NSRect content = [window contentRectForFrameRect:window.frame];
    g_capture_frame = NSMakeRect(NSMinX(content) + left, NSMaxY(content) - top - height, width,
                                 height);
    [g_capture setFrame:g_capture_frame display:NO];
    [g_capture_view.layer setNeedsDisplay];
    [g_capture_view.layer displayIfNeeded];
    AddOver(window, g_capture);
    [g_capture makeKeyAndOrderFront:nil];
    SetCaptureCursor();
    g_capture_monitor = [NSEvent
        addLocalMonitorForEventsMatchingMask:NSEventMaskMouseMoved | NSEventMaskLeftMouseDragged |
                                             NSEventMaskLeftMouseUp | NSEventMaskMouseEntered
                                     handler:^NSEvent*(NSEvent* event) {
                                       if (event.window == g_capture) {
                                         SetCaptureCursor();
                                       }
                                       return event;
                                     }];
    fprintf(stderr, "browser: capture shown at %g %g %g %g\n", left, top, width, height);
  });
}

void host_capture_camera(bool camera) {
  g_capture_camera = camera;
  if (g_capture_shown && g_capture.parentWindow) {
    SetCaptureCursor();
  }
}

void host_hide_capture(void) {
  if (!g_capture_shown) {
    return;
  }
  g_capture_shown = false;
  if (g_capture_monitor) {
    [NSEvent removeMonitor:g_capture_monitor];
    g_capture_monitor = nil;
  }
  Browser* browser = g_capture_over;
  const bool key = g_capture.keyWindow;
  if (g_capture.parentWindow) {
    [browser->window removeChildWindow:g_capture];
  }
  [g_capture orderOut:nil];
  if (key) {
    [KeyWindowOver(browser) makeKeyWindow];
  }
  [NSCursor.arrowCursor set];
  fprintf(stderr, "browser: capture hidden\n");
}

namespace {

NSPasteboard* CopyPasteboard() {
  return NSPasteboard.generalPasteboard;
}

NSString* CaptureName() {
  NSDateFormatter* format = [[NSDateFormatter alloc] init];
  format.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
  format.dateFormat = @"'Capture' yyyy-MM-dd 'at' HH.mm.ss";
  return [[format stringFromDate:NSDate.date] stringByAppendingString:@".png"];
}

}

void host_capture_name(char* name, size_t capacity) {
  if (capacity) {
    strlcpy(name, CaptureName().UTF8String, capacity);
  }
}

void host_copy_png(const uint8_t* png, size_t size) {
  NSPasteboard* pasteboard = CopyPasteboard();
  [pasteboard clearContents];
  [pasteboard setData:[NSData dataWithBytes:png length:size] forType:NSPasteboardTypePNG];
  fprintf(stderr, "browser: pasteboard png %lu bytes, %s\n",
          (unsigned long)[pasteboard dataForType:NSPasteboardTypePNG].length,
          [pasteboard.name isEqualToString:NSPasteboardNameGeneral] ? "general" : "private");
}

bool host_desktop_picture(void* context,
                          void (*png)(void* context, const uint8_t* data, size_t size)) {
  NSScreen* screen = NSScreen.mainScreen;
  NSURL* url = screen ? [NSWorkspace.sharedWorkspace desktopImageURLForScreen:screen] : nil;
  NSImage* image = url ? [[NSImage alloc] initWithContentsOfURL:url] : nil;
  if (!image) {
    return false;
  }
  NSSize points = screen.frame.size;
  CGFloat scale = screen.backingScaleFactor;
  NSInteger width = (NSInteger)(points.width * scale), height = (NSInteger)(points.height * scale);
  NSBitmapImageRep* bitmap =
      [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nil
                                              pixelsWide:width
                                              pixelsHigh:height
                                           bitsPerSample:8
                                         samplesPerPixel:4
                                                hasAlpha:YES
                                                isPlanar:NO
                                          colorSpaceName:NSCalibratedRGBColorSpace
                                             bytesPerRow:0
                                            bitsPerPixel:0];
  if (!bitmap || image.size.width <= 0 || image.size.height <= 0) {
    return false;
  }
  CGFloat fill = MAX(width / image.size.width, height / image.size.height);
  NSSize drawn = NSMakeSize(image.size.width * fill, image.size.height * fill);
  [NSGraphicsContext saveGraphicsState];
  NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
  [image drawInRect:NSMakeRect((width - drawn.width) / 2, (height - drawn.height) / 2, drawn.width,
                               drawn.height)
           fromRect:NSZeroRect
          operation:NSCompositingOperationCopy
           fraction:1];
  [NSGraphicsContext restoreGraphicsState];
  NSData* data = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
  if (!data) {
    return false;
  }
  png(context, (const uint8_t*)data.bytes, data.length);
  return true;
}

void host_save_png(void* ui_view, const uint8_t* png, size_t size) {
  if (HostStaged()) {
    return;
  }
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->window) {
    return;
  }
  NSData* data = [NSData dataWithBytes:png length:size];
  NSSavePanel* panel = [NSSavePanel savePanel];
  panel.allowedContentTypes = @[ UTTypePNG ];
  panel.nameFieldStringValue = CaptureName();
  [panel beginSheetModalForWindow:browser->window
                completionHandler:^(NSModalResponse response) {
                  if (response == NSModalResponseOK) {
                    [data writeToURL:panel.URL atomically:YES];
                  }
                }];
  fprintf(stderr, "browser: capture save panel shown\n");
}

void host_share_png(const uint8_t* png,
                    size_t size,
                    void* view,
                    double x,
                    double y,
                    double width,
                    double height,
                    bool messages) {
  if (HostStaged()) {
    return;
  }
  NSString* folder = [NSTemporaryDirectory()
      stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
  [NSFileManager.defaultManager createDirectoryAtPath:folder
                          withIntermediateDirectories:YES
                                           attributes:nil
                                                error:nil];
  NSURL* file = [NSURL fileURLWithPath:[folder stringByAppendingPathComponent:CaptureName()]];
  if (![[NSData dataWithBytes:png length:size] writeToURL:file atomically:YES]) {
    return;
  }
  if (messages) {
    [[NSSharingService sharingServiceNamed:NSSharingServiceNameComposeMessage]
        performWithItems:@[ file ]];
    fprintf(stderr, "browser: capture sent to messages\n");
    return;
  }
  NSView* anchor = (__bridge NSView*)view;
  if (!anchor.window) {
    return;
  }
  NSRect rect = NSMakeRect(x, anchor.flipped ? y : NSHeight(anchor.bounds) - y - height, width,
                           height);
  NSSharingServicePicker* picker = [[NSSharingServicePicker alloc] initWithItems:@[ file ]];
  [picker showRelativeToRect:rect ofView:anchor preferredEdge:NSRectEdgeMinY];
  fprintf(stderr, "browser: capture share menu shown\n");
}

void PlaceToastClicks(NSPoint screen, NSInteger event = -1) {
  NSPoint at = [g_toast convertPointFromScreen:screen];
  at.y = NSHeight(g_toast.frame) - at.y;
  const bool passed = g_toast.ignoresMouseEvents;
  g_toast.ignoresMouseEvents = !(g_toast_takes && NSPointInRect(at, g_toast_plate));
  if (passed != g_toast.ignoresMouseEvents) {
    fprintf(stderr, "browser: pointer %s the toast's plate at %.0f,%.0f, event %ld\n",
            passed ? "on" : "off", at.x, at.y, (long)event);
  }
}

void host_toast_takes_clicks(bool takes) {
  g_toast_takes = takes;
  if (!takes) {
    [NSEvent removeMonitor:g_toast_monitor];
    g_toast_monitor = nil;
    if (!g_toast.ignoresMouseEvents) {
      fprintf(stderr, "browser: pointer off the toast's plate, its buttons gone\n");
    }
    g_toast.ignoresMouseEvents = YES;
    return;
  }
  if (!g_toast_monitor) {
    g_toast_monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskMouseMoved
                                                            handler:^NSEvent*(NSEvent* event) {
                                                              NSPoint at = event.locationInWindow;
                                                              if (event.window) {
                                                                at = [event.window
                                                                    convertPointToScreen:at];
                                                              }
                                                              PlaceToastClicks(
                                                                  at, event.eventNumber);
                                                              return event;
                                                            }];
  }
  PlaceToastClicks(Pointer());
}

void host_set_toast_plate(double x, double y, double width, double height) {
  g_toast_plate = NSMakeRect(x, y, width, height);
  if (g_toast_takes) {
    PlaceToastClicks(Pointer());
  }
}

void host_add_toast(void* toast_view) {
  g_toast_view = (__bridge NSView*)toast_view;
  g_toast = g_toast_view.window;
  MakeOverlay(g_toast);
  g_toast.styleMask = NSWindowStyleMaskBorderless;
  g_toast.hasShadow = NO;
  g_toast.ignoresMouseEvents = YES;
  NeverKey(g_toast);
  // The window is listed in the app's AXWindows while a toast is up; without these it reads to
  // VoiceOver as a nameless AXUnknown window. Its buttons are still reached by hit test.
  g_toast.accessibilitySubrole = NSAccessibilityFloatingWindowSubrole;
  g_toast.title = @"Notification";
}

void host_show_toast(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_toast || !browser || !browser->window) {
    return;
  }
  if (g_toast_shown && g_toast_over != browser) {
    host_hide_toast();
  }
  if (g_toast_shown) {
    return;
  }
  g_toast_shown = true;
  g_toast_over = browser;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_toast_shown || g_toast_over != browser) {
      return;
    }
    [g_toast_view
        mouseMoved:[NSEvent mouseEventWithType:NSEventTypeMouseMoved
                                      location:NSMakePoint(-1, NSHeight(g_toast_view.bounds) + 1)
                                 modifierFlags:NSEvent.modifierFlags
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:g_toast.windowNumber
                                       context:nil
                                   eventNumber:0
                                    clickCount:0
                                      pressure:0]];
    PlaceToast();
    [g_toast_view.layer setNeedsDisplay];
    [g_toast_view.layer displayIfNeeded];
    AddOver(browser->window, g_toast);
    RaiseOverlays(browser, g_toast);
    fprintf(stderr, "browser: toast window shown\n");
  });
}

void host_hide_toast(void) {
  if (!g_toast_shown) {
    return;
  }
  g_toast_shown = false;
  g_toast_plate = NSZeroRect;
  [g_toast_over->window removeChildWindow:g_toast];
  [g_toast orderOut:nil];
}

void host_add_foot_bar(void* foot_bar_view) {
  g_foot_bar_view = (__bridge NSView*)foot_bar_view;
  g_foot_bar = g_foot_bar_view.window;
  MakeOverlay(g_foot_bar);
  g_foot_bar.styleMask = NSWindowStyleMaskBorderless;
  g_foot_bar.hasShadow = YES;
  NeverKey(g_foot_bar);
}

void host_show_foot_bar(void* ui_view,
                        double left,
                        double right,
                        double bottom,
                        double width,
                        double height) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_foot_bar || !browser || !browser->window) {
    return;
  }
  if (g_foot_bar_shown && g_foot_bar_over != browser) {
    host_hide_foot_bar();
  }
  g_foot_bar_shown = true;
  g_foot_bar_over = browser;
  g_foot_bar_left = left;
  g_foot_bar_right = right;
  g_foot_bar_bottom = bottom;
  g_foot_bar_size = NSMakeSize(width, height);
  const unsigned change = ++g_foot_bar_changes;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (change != g_foot_bar_changes) {
      return;
    }
    PlaceFootBar();
    [g_foot_bar_view.layer setNeedsDisplay];
    [g_foot_bar_view.layer displayIfNeeded];
    [g_foot_bar invalidateShadow];
    if (g_foot_bar.parentWindow != browser->window) {
      AddOver(browser->window, g_foot_bar);
      RaiseOverlays(browser, g_foot_bar);
      fprintf(stderr, "browser: foot bar shown\n");
    }
  });
}

void host_add_mini_bar(void* mini_bar_view, double margin) {
  g_mini_bar_view = (__bridge NSView*)mini_bar_view;
  g_mini_bar = g_mini_bar_view.window;
  g_mini_bar_margin = margin;
  MakeOverlay(g_mini_bar);
  g_mini_bar.styleMask = NSWindowStyleMaskBorderless;
  g_mini_bar.hasShadow = NO;
  g_mini_bar.ignoresMouseEvents = YES;
  NeverKey(g_mini_bar);
}

void host_show_mini_bar(void* ui_view, double x, double y, double width, double height) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_mini_bar || !browser || !browser->window) {
    return;
  }
  if (g_mini_bar_shown && g_mini_bar_over != browser) {
    host_hide_mini_bar();
  }
  g_mini_bar_shown = true;
  g_mini_bar_over = browser;
  g_mini_bar_place = NSMakeRect(x, y, width, height);
  const unsigned change = ++g_mini_bar_changes;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (change != g_mini_bar_changes) {
      return;
    }
    PlaceMiniBar();
    [g_mini_bar_view.layer setNeedsDisplay];
    [g_mini_bar_view.layer displayIfNeeded];
    if (!g_mini_bar_monitor) {
      g_mini_bar_monitor =
          [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskMouseMoved
                                                handler:^NSEvent*(NSEvent* event) {
                                                  NSPoint at = event.locationInWindow;
                                                  if (event.window) {
                                                    at = [event.window convertPointToScreen:at];
                                                  }
                                                  PlaceMiniBarClicks(at);
                                                  return event;
                                                }];
    }
    PlaceMiniBarClicks(Pointer());
    if (g_mini_bar.parentWindow != browser->window) {
      AddOver(browser->window, g_mini_bar);
      RaiseOverlays(browser, g_mini_bar);
      fprintf(stderr, "browser: mini bar shown\n");
    }
  });
}

void host_hide_foot_bar(void) {
  if (!g_foot_bar_shown) {
    return;
  }
  g_foot_bar_shown = false;
  ++g_foot_bar_changes;
  [g_foot_bar.parentWindow removeChildWindow:g_foot_bar];
  [g_foot_bar orderOut:nil];
  fprintf(stderr, "browser: foot bar hidden\n");
}

void host_hide_mini_bar(void) {
  if (!g_mini_bar_shown) {
    return;
  }
  g_mini_bar_shown = false;
  ++g_mini_bar_changes;
  if (g_mini_bar_monitor) {
    [NSEvent removeMonitor:g_mini_bar_monitor];
    g_mini_bar_monitor = nil;
  }
  g_mini_bar.ignoresMouseEvents = YES;
  [g_mini_bar.parentWindow removeChildWindow:g_mini_bar];
  [g_mini_bar orderOut:nil];
  fprintf(stderr, "browser: mini bar hidden\n");
}

void host_add_tooltip(void* tooltip_view, double margin, void (*away)(void)) {
  g_tooltip_margin = margin;
  g_tooltip_view = (__bridge NSView*)tooltip_view;
  g_tooltip = g_tooltip_view.window;
  g_tooltip_away = away;
  MakeOverlay(g_tooltip);
  g_tooltip.styleMask = NSWindowStyleMaskBorderless;
  g_tooltip.hasShadow = NO;
  g_tooltip.ignoresMouseEvents = YES;
  NeverKey(g_tooltip);
  g_tooltip.accessibilityRole = NSAccessibilityHelpTagRole;
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  void (^left_window)(NSNotification*) = ^(NSNotification*) {
    if (g_tooltip_shown && g_tooltip_away) {
      g_tooltip_away();
    }
  };
  [center addObserverForName:NSWindowDidResignKeyNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    if (g_tooltip_shown && notification.object == g_tooltip_over->window) {
                      left_window(notification);
                    }
                  }];
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:left_window];
}

void FadeTooltip(double alpha, double seconds, void (^done)(void)) {
  [NSAnimationContext
      runAnimationGroup:^(NSAnimationContext* context) {
        context.duration = seconds;
        context.timingFunction =
            [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        g_tooltip.animator.alphaValue = alpha;
      }
      completionHandler:done];
}

void host_show_tooltip(void* ui_view, int overlay, double left, double top, double fade) {
  Browser* browser = BrowserWithView(ui_view);
  Overlay* owner = overlay >= 0 ? OverlayAt(overlay) : nullptr;
  if (!g_tooltip || !browser || !browser->window ||
      (overlay >= 0 && (!owner || !owner->shown || owner->over != browser))) {
    return;
  }
  if (g_tooltip_shown && g_tooltip_over != browser) {
    host_hide_tooltip(0);
  }
  const bool left_overlay = overlay < 0 && g_tooltip_overlay >= 0;
  g_tooltip_left = left;
  g_tooltip_top = top;
  g_tooltip_shown = true;
  g_tooltip_over = browser;
  g_tooltip_overlay = overlay;
  const unsigned change = ++g_tooltip_changes;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (change != g_tooltip_changes) {
      return;
    }
    PlaceTooltip();
    {
      NSWindow* over = owner ? owner->window : browser->window;
      NSRect content = [over contentRectForFrameRect:over.frame];
      fprintf(stderr, "browser: tooltip window at %g %g\n",
              NSMinX(g_tooltip.frame) - NSMinX(content) + g_tooltip_margin,
              NSMaxY(content) - NSMaxY(g_tooltip.frame) + g_tooltip_margin);
    }
    [g_tooltip_view.layer setNeedsDisplay];
    [g_tooltip_view.layer displayIfNeeded];
    const bool reparented = g_tooltip.parentWindow != browser->window;
    if (reparented) {
      [g_tooltip.parentWindow removeChildWindow:g_tooltip];
      g_tooltip.alphaValue = 0;
      AddOver(browser->window, g_tooltip);
    }
    if (owner) {
      [g_tooltip orderWindow:NSWindowAbove relativeTo:owner->window.windowNumber];
    } else if (reparented || left_overlay) {
      RaiseOverlays(browser, g_tooltip);
    }
    if (g_link_preview_shown && g_link_preview_over == browser) {
      [g_tooltip orderWindow:NSWindowAbove relativeTo:g_link_preview.windowNumber];
    }
    FadeTooltip(1, fade, ^{
      if (change == g_tooltip_changes) {
        fprintf(stderr, "browser: tooltip window shown\n");
      }
    });
  });
}

void host_hide_tooltip(double fade) {
  if (!g_tooltip_shown && fade > 0) {
    return;
  }
  g_tooltip_shown = false;
  const unsigned change = ++g_tooltip_changes;
  void (^gone)(void) = ^{
    if (change != g_tooltip_changes) {
      return;
    }
    [g_tooltip.parentWindow removeChildWindow:g_tooltip];
    [g_tooltip orderOut:nil];
  };
  if (fade == 0) {
    gone();
    return;
  }
  FadeTooltip(0, fade, gone);
}

void host_add_hover_card(void* card_view, double margin, void (*away)(void)) {
  g_card_margin = margin;
  g_card_view = (__bridge NSView*)card_view;
  g_card = g_card_view.window;
  g_card_away = away;
  MakeOverlay(g_card);
  g_card.styleMask = NSWindowStyleMaskBorderless;
  g_card.hasShadow = NO;
  g_card.ignoresMouseEvents = YES;
  NeverKey(g_card);
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  void (^left_window)(NSNotification*) = ^(NSNotification*) {
    if (g_card_shown && g_card_away) {
      g_card_away();
    }
  };
  [center addObserverForName:NSWindowDidResignKeyNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    if (g_card_shown && notification.object == g_card_over->window) {
                      left_window(notification);
                    }
                  }];
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:left_window];
}

bool PlaceCardClicks(NSPoint screen) {
  NSPoint at = [g_card convertPointFromScreen:screen];
  at.y = NSHeight(g_card.frame) - at.y;
  const bool was = g_card.ignoresMouseEvents;
  g_card.ignoresMouseEvents = !NSPointInRect(at, g_card_plate);
  return was != g_card.ignoresMouseEvents;
}

void MovedOverCard(NSPoint screen, NSEvent* move) {
  [g_card_view mouseMoved:[NSEvent mouseEventWithType:NSEventTypeMouseMoved
                                             location:[g_card convertPointFromScreen:screen]
                                        modifierFlags:move.modifierFlags
                                            timestamp:move.timestamp
                                         windowNumber:g_card.windowNumber
                                              context:nil
                                          eventNumber:0
                                           clickCount:0
                                             pressure:0]];
}

void CardHearsMove(NSEvent* move) {
  if (!g_card_monitor) {
    return;
  }
  NSPoint at = move.locationInWindow;
  if (move.window) {
    at = [move.window convertPointToScreen:at];
  }
  if (PlaceCardClicks(at) && move.window != g_card && move.type == NSEventTypeMouseMoved) {
    MovedOverCard(at, move);
  }
}

void WatchCard() {
  if (g_card_monitor) {
    return;
  }
  constexpr NSEventMask kEnds = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
                                NSEventMaskOtherMouseDown | NSEventMaskScrollWheel;
  g_card_monitor = [NSEvent
      addLocalMonitorForEventsMatchingMask:NSEventMaskMouseMoved | NSEventMaskLeftMouseDragged |
                                           kEnds
                                   handler:^NSEvent*(NSEvent* event) {
                                     if (NSEventMaskFromType(event.type) & kEnds) {
                                       if (event.window != g_card && g_card_shown && g_card_away) {
                                         g_card_away();
                                       }
                                       return event;
                                     }
                                     CardHearsMove(event);
                                     return event;
                                   }];
}

void host_show_hover_card(void* ui_view, double left, double top, double width, double height) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_card || !browser || !browser->window) {
    return;
  }
  if (g_card_shown && g_card_over != browser) {
    host_hide_hover_card();
  }
  g_card_left = left;
  g_card_top = top;
  g_card_plate = NSMakeRect(g_card_margin, g_card_margin, width, height);
  g_card_shown = true;
  g_card_over = browser;
  const unsigned change = ++g_card_changes;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (change != g_card_changes) {
      return;
    }
    PlaceHoverCard();
    {
      NSWindow* over = browser->window;
      NSRect content = [over contentRectForFrameRect:over.frame];
      fprintf(stderr, "browser: hover card window at %g %g\n",
              NSMinX(g_card.frame) - NSMinX(content) + g_card_margin,
              NSMaxY(content) - NSMaxY(g_card.frame) + g_card_margin);
    }
    [g_card_view.layer setNeedsDisplay];
    [g_card_view.layer displayIfNeeded];
    if (g_card.parentWindow != browser->window) {
      [g_card.parentWindow removeChildWindow:g_card];
      AddOver(browser->window, g_card);
      RaiseOverlays(browser, g_card);
    }
    WatchCard();
    PlaceCardClicks(Pointer());
    fprintf(stderr, "browser: hover card window shown\n");
  });
}

void host_hide_hover_card() {
  g_card_shown = false;
  ++g_card_changes;
  g_card.ignoresMouseEvents = YES;
  [NSEvent removeMonitor:g_card_monitor];
  g_card_monitor = nil;
  [g_card.parentWindow removeChildWindow:g_card];
  [g_card orderOut:nil];
}

void host_watch_memory_pressure(void (*pressed)(void)) {
  static dispatch_source_t source;
  if (source) {
    return;
  }
  source = dispatch_source_create(DISPATCH_SOURCE_TYPE_MEMORYPRESSURE, 0,
                                  DISPATCH_MEMORYPRESSURE_WARN | DISPATCH_MEMORYPRESSURE_CRITICAL,
                                  dispatch_get_main_queue());
  dispatch_source_set_event_handler(source, ^{
    pressed();
  });
  dispatch_resume(source);
}

void host_add_link_target(void* link_view, double margin, void (*pointer)(double x, double y)) {
  g_link_margin = margin;
  g_link_view = (__bridge NSView*)link_view;
  g_link = g_link_view.window;
  g_link_pointer = pointer;
  MakeOverlay(g_link);
  g_link.styleMask = NSWindowStyleMaskBorderless;
  g_link.hasShadow = NO;
  g_link.ignoresMouseEvents = YES;
}

void host_show_link_target(void* ui_view, double left, double top, double fade) {
  Browser* browser = BrowserWithView(ui_view);
  if (!g_link || !browser || !browser->window) {
    return;
  }
  if (g_link_shown && g_link_over != browser) {
    host_hide_link_target(0);
  }
  g_link_left = left;
  g_link_top = top;
  g_link_shown = true;
  g_link_over = browser;
  const unsigned change = ++g_link_changes;
  if (!g_link_monitor) {
    g_link_monitor = [NSEvent
        addLocalMonitorForEventsMatchingMask:NSEventMaskMouseMoved
                                     handler:^NSEvent*(NSEvent* event) {
                                       if (!g_link_shown) {
                                         return event;
                                       }
                                       NSPoint at = event.locationInWindow;
                                       if (event.window) {
                                         at = [event.window convertPointToScreen:at];
                                       }
                                       NSWindow* window = g_link_over->window;
                                       NSRect content =
                                           [window contentRectForFrameRect:window.frame];
                                       g_link_pointer(at.x - NSMinX(content),
                                                      NSMaxY(content) - at.y);
                                       return event;
                                     }];
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    if (change != g_link_changes) {
      return;
    }
    PlaceLinkTarget();
    [g_link_view.layer setNeedsDisplay];
    [g_link_view.layer displayIfNeeded];
    if (g_link.parentWindow != browser->window) {
      [g_link.parentWindow removeChildWindow:g_link];
      g_link.alphaValue = 0;
      AddOver(browser->window, g_link);
      RaiseOverlays(browser, g_link);
    }
    [NSAnimationContext
        runAnimationGroup:^(NSAnimationContext* context) {
          context.duration = fade;
          context.timingFunction =
              [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
          g_link.animator.alphaValue = 1;
        }
        completionHandler:^{
          if (change == g_link_changes) {
            fprintf(stderr, "browser: link target window shown\n");
          }
        }];
  });
}

void host_hide_link_target(double fade) {
  if (!g_link_shown && fade > 0) {
    return;
  }
  g_link_shown = false;
  if (g_link_monitor) {
    [NSEvent removeMonitor:g_link_monitor];
    g_link_monitor = nil;
  }
  const unsigned change = ++g_link_changes;
  void (^gone)(void) = ^{
    if (change != g_link_changes) {
      return;
    }
    [g_link.parentWindow removeChildWindow:g_link];
    [g_link orderOut:nil];
  };
  if (fade == 0) {
    gone();
    return;
  }
  [NSAnimationContext
      runAnimationGroup:^(NSAnimationContext* context) {
        context.duration = fade;
        context.timingFunction =
            [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        g_link.animator.alphaValue = 0;
      }
      completionHandler:gone];
}

void host_outline_overlay(void*, double, double, double, double, double) {}

bool host_mouse_down(void) {
  return NSEvent.pressedMouseButtons != 0;
}

void host_show_window_buttons(void* ui_view, bool shown) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  for (NSWindowButton button :
       {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton}) {
    [browser->window standardWindowButton:button].hidden = !shown;
  }
}

static char kSidebarRight;
static IMP g_titlebar_direction;

static NSUserInterfaceLayoutDirection TitlebarDirection(NSWindow* self, SEL selector) {
  if (NSNumber* right = objc_getAssociatedObject(self, &kSidebarRight)) {
    return right.boolValue ? NSUserInterfaceLayoutDirectionRightToLeft
                           : NSUserInterfaceLayoutDirectionLeftToRight;
  }
  return ((NSUserInterfaceLayoutDirection (*)(id, SEL))g_titlebar_direction)(self, selector);
}

static bool AnswerTitlebarDirection(NSWindow* window) {
  if (g_titlebar_direction) {
    return true;
  }
  Class kind = window.class;
  SEL selector = @selector(windowTitlebarLayoutDirection);
  Method own = class_getInstanceMethod(kind, selector);
  if (!own) {
    return false;
  }
  g_titlebar_direction = method_getImplementation(own);
  if (!class_addMethod(kind, selector, (IMP)TitlebarDirection, method_getTypeEncoding(own))) {
    method_setImplementation(own, (IMP)TitlebarDirection);
  }
  return true;
}

static void PlaceTitlebarSide(Browser* browser) {
  NSWindow* window = browser->window;
  if (!AnswerTitlebarDirection(window)) {
    fprintf(stderr, "browser: the title bar's direction can't be answered\n");
    return;
  }
  const NSUserInterfaceLayoutDirection was = window.windowTitlebarLayoutDirection;
  objc_setAssociatedObject(window, &kSidebarRight, @(browser->sidebar_right),
                           OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  if (window.windowTitlebarLayoutDirection == was) {
    return;
  }
  NSView* frame = window.contentView.superview;
  const NSSize size = frame.frame.size;
  [frame setFrameSize:NSMakeSize(size.width + 1, size.height)];
  [frame setFrameSize:size];
}

void host_set_sidebar_right(void* ui_view, bool right) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || browser->sidebar_right == right) {
    return;
  }
  browser->sidebar_right = right;
  if (browser->window) {
    PlaceTitlebarSide(browser);
  }
  if (browser->reveal_monitor) {
    PlaceReveal(browser);
  }
}

static CGFloat DrawnDiameter(NSButton* button) {
  NSBitmapImageRep* picture = [button bitmapImageRepForCachingDisplayInRect:button.bounds];
  [button cacheDisplayInRect:button.bounds toBitmapImageRep:picture];
  const NSInteger row = picture.pixelsHigh / 2;
  CGFloat most = 0;
  for (NSInteger x = 0; x < picture.pixelsWide; x++) {
    most = MAX(most, [picture colorAtX:x y:row].alphaComponent);
  }
  NSInteger drawn = 0;
  for (NSInteger x = 0; most > 0 && x < picture.pixelsWide; x++) {
    drawn += [picture colorAtX:x y:row].alphaComponent >= most / 2;
  }
  return drawn * NSWidth(button.bounds) / MAX(picture.pixelsWide, 1);
}

bool host_window_buttons(void* ui_view, double centres[3], double* y, double* diameter) {
  static double g_centres[3], g_y, g_diameter;
  if (g_diameter == 0) {
    Browser* browser = BrowserWithView(ui_view);
    if (!browser || (browser->window.styleMask & NSWindowStyleMaskFullScreen)) {
      return false;
    }
    NSWindow* window = browser->window;
    const NSWindowButton types[] = {NSWindowCloseButton, NSWindowMiniaturizeButton,
                                    NSWindowZoomButton};
    double read[3];
    double row = 0;
    for (int i = 0; i < 3; i++) {
      NSButton* button = [window standardWindowButton:types[i]];
      if (!button || button.hidden) {
        return false;
      }
      NSRect frame = [button convertRect:button.bounds toView:nil];
      read[i] = browser->sidebar_right ? NSWidth(window.frame) - NSMidX(frame) : NSMidX(frame);
      row = NSHeight(window.frame) - NSMidY(frame);
    }
    const CGFloat drawn = DrawnDiameter([window standardWindowButton:NSWindowCloseButton]);
    if (drawn <= 0) {
      return false;
    }
    for (int i = 0; i < 3; i++) {
      g_centres[i] = read[i];
    }
    g_y = row;
    g_diameter = drawn;
  }
  for (int i = 0; i < 3; i++) {
    centres[i] = g_centres[i];
  }
  *y = g_y;
  *diameter = g_diameter;
  return true;
}

void host_detent(void) {
  [NSHapticFeedbackManager.defaultPerformer
      performFeedbackPattern:NSHapticFeedbackPatternLevelChange
             performanceTime:NSHapticFeedbackPerformanceTimeNow];
}

void ControlReleased() {
  if (!g_control_monitor) {
    return;
  }
  [NSEvent removeMonitor:g_control_monitor];
  g_control_monitor = nil;
  [NSNotificationCenter.defaultCenter removeObserver:g_control_observer];
  g_control_observer = nil;
  void (*released)(void) = g_control_released;
  dispatch_async(dispatch_get_main_queue(), ^{
    released();
  });
}

void host_take_drops(bool (*dragged)(void* ui_view, int phase, double x, double y,
                                     const host_dragged* items, size_t count)) {
  g_dragged = dragged;
}

void host_watch_control(void (*released)(void)) {
  g_control_released = released;
  if (g_control_monitor) {
    return;
  }
  NSEventMask mask = NSEventMaskFlagsChanged | NSEventMaskKeyDown | NSEventMaskLeftMouseDown |
                     NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
  g_control_monitor = [NSEvent
      addLocalMonitorForEventsMatchingMask:mask
                                   handler:^NSEvent*(NSEvent* event) {
                                     bool key = event.type == NSEventTypeFlagsChanged ||
                                                event.type == NSEventTypeKeyDown;
                                     if (!key ||
                                         !(event.modifierFlags & NSEventModifierFlagControl)) {
                                       ControlReleased();
                                     }
                                     return event;
                                   }];
  g_control_observer = [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidResignActiveNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                ControlReleased();
              }];
}

bool host_trash(const char* path) {
  NSURL* file = [NSURL fileURLWithPath:@(path)];
  return [NSFileManager.defaultManager trashItemAtURL:file resultingItemURL:nil error:nil] ||
         ![file checkResourceIsReachableAndReturnError:nil];
}

bool host_drag_file(const char* path, void (*ended)(bool taken)) {
  static HostFileDragSource* source;
  NSString* file = @(path);
  NSEvent* event = NSApp.currentEvent;
  Browser* browser = BrowserOf(event.window);
  if (!browser || event.type != NSEventTypeLeftMouseDragged ||
      ![NSFileManager.defaultManager fileExistsAtPath:file]) {
    return false;
  }
  NSView* view = browser->ui_view;
  NSDraggingItem* item =
      [[NSDraggingItem alloc] initWithPasteboardWriter:[NSURL fileURLWithPath:file]];
  NSPoint point = [view convertPoint:event.locationInWindow fromView:nil];
  [item setDraggingFrame:NSMakeRect(point.x - 16, point.y - 16, 32, 32)
                contents:[NSWorkspace.sharedWorkspace iconForFile:file]];
  source = [[HostFileDragSource alloc] init];
  source.ended = ended;
  return [view beginDraggingSessionWithItems:@[ item ] event:event source:source] != nil;
}

bool host_drag_tab(void* ui_view, uint64_t tab, double x, double y, double width, double height,
                   double grab_x, double grab_y,
                   void (*ended)(uint64_t tab, int how, bool placed, double x, double y)) {
  static HostTabDragSource* source;
  Browser* browser = BrowserWithView(ui_view);
  NSEvent* event = NSApp.currentEvent;
  NSWindow* window = browser ? browser->window : nil;
  if (!window || event.type != NSEventTypeLeftMouseDragged || width < 1 || height < 1) {
    return false;
  }
  NSView* view = browser->ui_view;
  using CreateImage = CGImageRef (*)(CGRect, CGWindowListOption, CGWindowID, CGWindowImageOption);
  static const auto create_image =
      reinterpret_cast<CreateImage>(dlsym(RTLD_DEFAULT, "CGWindowListCreateImage"));
  CGImageRef whole =
      create_image ? create_image(CGRectNull, kCGWindowListOptionIncludingWindow,
                                  (CGWindowID)window.windowNumber, kCGWindowImageBoundsIgnoreFraming)
                   : nullptr;
  NSImage* picture = nil;
  if (whole) {
    const CGFloat scale = (CGFloat)CGImageGetWidth(whole) / NSWidth(view.bounds);
    CGImageRef row = CGImageCreateWithImageInRect(
        whole, CGRectMake(round(x * scale), round(y * scale), round(width * scale),
                          round(height * scale)));
    CGImageRelease(whole);
    if (row) {
      picture = [[NSImage alloc] initWithCGImage:row size:NSMakeSize(width, height)];
      CGImageRelease(row);
    }
  }
  NSPasteboardItem* carried = [[NSPasteboardItem alloc] init];
  [carried setString:[NSString stringWithFormat:@"%d %llu", getpid(), (unsigned long long)tab]
             forType:kTabDragType];
  NSDraggingItem* item = [[NSDraggingItem alloc] initWithPasteboardWriter:carried];
  const NSPoint at = [view convertPoint:event.locationInWindow fromView:nil];
  [item setDraggingFrame:NSMakeRect(at.x - grab_x, at.y - (height - grab_y), width, height)
                contents:picture];
  source = [[HostTabDragSource alloc] init];
  source.ended = ended;
  source.tab = tab;
  NSDraggingSession* session = [view beginDraggingSessionWithItems:@[ item ]
                                                             event:event
                                                            source:source];
  session.animatesToStartingPositionsOnCancelOrFail = NO;
  return session != nil;
}

static NSData* PNGOf(CGImageRef image) {
  NSMutableData* png = [NSMutableData data];
  CGImageDestinationRef destination = CGImageDestinationCreateWithData(
      (__bridge CFMutableDataRef)png, CFSTR("public.png"), 1, nullptr);
  if (!destination) {
    return nil;
  }
  CGImageDestinationAddImage(destination, image, nullptr);
  bool written = CGImageDestinationFinalize(destination);
  CFRelease(destination);
  return written ? png : nil;
}

void host_file_preview(const char* path, uint64_t id,
                       void (*done)(uint64_t id, const uint8_t* png, size_t size, double width,
                                    double height, bool image)) {
  NSString* file = @(path);
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
    NSData* thumbnail = nil;
    size_t width = 0, height = 0;
    CGImageSourceRef source =
        CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:file], nullptr);
    if (source) {
      NSDictionary* options = @{
        (__bridge NSString*)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
        (__bridge NSString*)kCGImageSourceCreateThumbnailWithTransform : @YES,
        (__bridge NSString*)kCGImageSourceThumbnailMaxPixelSize : @96,
      };
      CGImageRef image = CGImageSourceGetCount(source) > 0
                             ? CGImageSourceCreateThumbnailAtIndex(
                                   source, 0, (__bridge CFDictionaryRef)options)
                             : nullptr;
      if (image) {
        thumbnail = PNGOf(image);
        width = CGImageGetWidth(image);
        height = CGImageGetHeight(image);
        CGImageRelease(image);
      }
      CFRelease(source);
    }
    if (!thumbnail) {
      AVURLAsset* asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:file] options:nil];
      AVAssetImageGenerator* generator = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
      generator.appliesPreferredTrackTransform = YES;
      generator.maximumSize = CGSizeMake(96, 96);
      CGImageRef image = [generator copyCGImageAtTime:kCMTimeZero actualTime:nullptr error:nil];
      if (image) {
        thumbnail = PNGOf(image);
        width = CGImageGetWidth(image);
        height = CGImageGetHeight(image);
        CGImageRelease(image);
      }
    }
    dispatch_async(dispatch_get_main_queue(), ^{
      if (thumbnail) {
        done(id, static_cast<const uint8_t*>(thumbnail.bytes), thumbnail.length, width, height,
             true);
        return;
      }
      if (![NSFileManager.defaultManager fileExistsAtPath:file]) {
        done(id, nullptr, 0, 0, 0, false);
        return;
      }
      const NSInteger side = 64;
      NSBitmapImageRep* bitmap =
          [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr
                                                  pixelsWide:side
                                                  pixelsHigh:side
                                               bitsPerSample:8
                                             samplesPerPixel:4
                                                    hasAlpha:YES
                                                    isPlanar:NO
                                              colorSpaceName:NSDeviceRGBColorSpace
                                                 bytesPerRow:0
                                                bitsPerPixel:0];
      [NSGraphicsContext saveGraphicsState];
      NSGraphicsContext.currentContext =
          [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
      [[NSWorkspace.sharedWorkspace iconForFile:file] drawInRect:NSMakeRect(0, 0, side, side)];
      [NSGraphicsContext restoreGraphicsState];
      NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
      done(id, static_cast<const uint8_t*>(png.bytes), png.length, side, side, false);
    });
  });
}

@interface BrowserVideo : NSObject
@property(nonatomic) AVPlayer* player;
@property(nonatomic) AVPlayerItemVideoOutput* output;
@property(nonatomic) int side;
@property(nonatomic) id ended;
@end

@implementation BrowserVideo
@end

void* host_video_open(const char* path, int side) {
  NSURL* url = [NSURL fileURLWithPath:@(path)];
  BrowserVideo* video = [[BrowserVideo alloc] init];
  video.side = side;
  video.player = [AVPlayer playerWithURL:url];
  video.player.muted = YES;
  video.player.actionAtItemEnd = AVPlayerActionAtItemEndNone;
  __weak AVPlayer* player = video.player;
  video.ended = [NSNotificationCenter.defaultCenter
      addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                  object:video.player.currentItem
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification*) {
                [player seekToTime:kCMTimeZero];
                [player play];
              }];
  [video.player play];
  return (__bridge_retained void*)video;
}

bool host_video_frame(void* handle, uint8_t* pixels) {
  BrowserVideo* video = (__bridge BrowserVideo*)handle;
  AVPlayerItem* item = video.player.currentItem;
  if (item.status != AVPlayerItemStatusReadyToPlay) {
    return false;
  }
  CGFloat side = video.side;
  if (!video.output) {
    CGSize size = item.presentationSize;
    if (size.width <= 0 || size.height <= 0) {
      return false;
    }
    CGFloat scale = side / std::min(size.width, size.height);
    video.output = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:@{
      (__bridge NSString*)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
      (__bridge NSString*)kCVPixelBufferWidthKey : @(std::ceil(size.width * scale)),
      (__bridge NSString*)kCVPixelBufferHeightKey : @(std::ceil(size.height * scale)),
    }];
    [item addOutput:video.output];
  }
  CMTime time = [video.output itemTimeForHostTime:CACurrentMediaTime()];
  if (![video.output hasNewPixelBufferForItemTime:time]) {
    return false;
  }
  CVPixelBufferRef buffer =
      [video.output copyPixelBufferForItemTime:time itemTimeForDisplay:nullptr];
  if (!buffer) {
    return false;
  }
  CGImageRef frame = nullptr;
  VTCreateCGImageFromCVPixelBuffer(buffer, nullptr, &frame);
  CVPixelBufferRelease(buffer);
  if (!frame) {
    return false;
  }
  CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
  CGContextRef context = CGBitmapContextCreate(
      pixels, video.side, video.side, 8, video.side * 4, space,
      static_cast<CGBitmapInfo>(kCGImageAlphaPremultipliedFirst) | kCGBitmapByteOrder32Little);
  CGColorSpaceRelease(space);
  if (context) {
    CGFloat width = CGImageGetWidth(frame), height = CGImageGetHeight(frame);
    CGFloat scale = side / std::min(width, height);
    CGRect filled = CGRectMake((side - width * scale) / 2, (side - height * scale) / 2,
                               width * scale, height * scale);
    CGContextDrawImage(context, filled, frame);
    CGContextRelease(context);
  }
  CGImageRelease(frame);
  return context != nullptr;
}

void host_video_close(void* handle) {
  BrowserVideo* video = (__bridge_transfer BrowserVideo*)handle;
  [NSNotificationCenter.defaultCenter removeObserver:video.ended];
  [video.player pause];
  [video.player replaceCurrentItemWithPlayerItem:nil];
}

void host_copy(const char* text) {
  NSPasteboard* pasteboard = CopyPasteboard();
  [pasteboard clearContents];
  [pasteboard setString:@(text) forType:NSPasteboardTypeString];
}

static NSInteger g_secret_count = -1;

bool host_copy_secret(const char* text, uint32_t seconds) {
  NSPasteboard* pasteboard = CopyPasteboard();
  const NSInteger count =
      [pasteboard prepareForNewContentsWithOptions:NSPasteboardContentsCurrentHostOnly];
  g_secret_count = count;
  [pasteboard setString:@(text) forType:NSPasteboardTypeString];
  [pasteboard setData:[NSData data] forType:@"org.nspasteboard.ConcealedType"];
  [pasteboard setData:[NSData data] forType:@"org.nspasteboard.TransientType"];
  NSDate* copied = [NSDate date];
  dispatch_source_t clear = dispatch_source_create(
      DISPATCH_SOURCE_TYPE_TIMER, 0, DISPATCH_TIMER_STRICT, dispatch_get_main_queue());
  dispatch_source_set_timer(clear,
                            dispatch_time(DISPATCH_TIME_NOW, (int64_t)seconds * NSEC_PER_SEC),
                            DISPATCH_TIME_FOREVER, 100 * NSEC_PER_MSEC);
  dispatch_source_set_event_handler(clear, ^{
    dispatch_source_cancel(clear);
    const NSInteger now = pasteboard.changeCount;
    if (now == count) {
      [pasteboard clearContents];
    }
    fprintf(stderr, "browser: secret clear %.0f ms after the copy, %s (count %ld, now %ld)\n",
            -copied.timeIntervalSinceNow * 1000, now == count ? "cleared" : "kept", (long)count,
            (long)now);
  });
  dispatch_resume(clear);
  return true;
}

void host_forget_secret(void) {
  NSPasteboard* pasteboard = CopyPasteboard();
  if (g_secret_count >= 0 && pasteboard.changeCount == g_secret_count) {
    [pasteboard clearContents];
  }
  g_secret_count = -1;
}

bool host_key_repeated(void) {
  NSEvent* event = NSApp.currentEvent;
  return event.type == NSEventTypeKeyDown && event.ARepeat;
}

size_t host_paste(char* text, size_t capacity) {
  const char* held = [CopyPasteboard() stringForType:NSPasteboardTypeString].UTF8String ?: "";
  if (capacity) {
    strlcpy(text, held, capacity);
  }
  return strlen(held);
}

void host_open_full_disk_access(void) {
  fprintf(stderr, "browser: open full disk access\n");
  if (getenv("BROWSER_DRIVE")) {
    return;
  }
  [NSWorkspace.sharedWorkspace
      openURL:[NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?"
                                   @"Privacy_AllFiles"]];
}

void host_open_elsewhere(const char* url) {
  NSURL* page = [NSURL URLWithString:@(url)];
  if (![page.scheme isEqualToString:@"http"] && ![page.scheme isEqualToString:@"https"]) {
    return;
  }
  if (Checked()) {
    fprintf(stderr, "browser: open in safari %s\n", url);
  }
  if (getenv("BROWSER_DRIVE")) {
    return;
  }
  NSURL* safari =
      [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:@"com.apple.Safari"];
  if (!safari) {
    if (Checked()) {
      fprintf(stderr, "browser: no Safari to open %s\n", url);
    }
    return;
  }
  [NSWorkspace.sharedWorkspace openURLs:@[ page ]
                   withApplicationAtURL:safari
                          configuration:[NSWorkspaceOpenConfiguration configuration]
                      completionHandler:nil];
}

void host_share(void* ui_view,
                double x,
                double y,
                double width,
                double height,
                const char* url,
                const char* title) {
  if (HostStaged()) {
    return;
  }
  Browser* browser = BrowserWithView(ui_view);
  const bool from_toast = !browser && g_toast_shown && ui_view == (__bridge void*)g_toast_view;
  if (from_toast) {
    browser = g_toast_over;
  }
  NSURL* link = [NSURL URLWithString:@(url)];
  if (!browser || !browser->window || !link) {
    return;
  }
  NSView* content = browser->window.contentView;
  NSRect rect = NSMakeRect(x, content.flipped ? y : NSHeight(content.bounds) - y - height, width,
                           height);
  if (from_toast) {
    const NSRect in_toast = NSMakeRect(
        x, g_toast_view.flipped ? y : NSHeight(g_toast_view.bounds) - y - height, width, height);
    const NSRect on_screen =
        [g_toast convertRectToScreen:[g_toast_view convertRect:in_toast toView:nil]];
    rect = [content convertRect:[browser->window convertRectFromScreen:on_screen] fromView:nil];
  }
  if (Checked()) {
    fprintf(stderr, "browser: share %s\n", url);
  }
  if (getenv("BROWSER_DRIVE")) {
    return;
  }
  static NSSharingServicePicker* picker;
  static HostShareDelegate* delegate;
  delegate = [[HostShareDelegate alloc] init];
  delegate.title = @(title);
  picker = [[NSSharingServicePicker alloc] initWithItems:@[ link ]];
  picker.delegate = delegate;
  [picker showRelativeToRect:rect
                      ofView:content
               preferredEdge:content.flipped ? NSRectEdgeMaxY : NSRectEdgeMinY];
}

namespace {

NSArray<NSSharingService*>* ShareServices(NSURL* link) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
  return [NSSharingService sharingServicesForItems:@[ link ]];
#pragma clang diagnostic pop
}

}

void host_share_services(const char* url,
                         void (*each)(void* context, const char* name),
                         void* context) {
  NSURL* link = [NSURL URLWithString:@(url)];
  if (!link) {
    return;
  }
  for (NSSharingService* service in ShareServices(link)) {
    each(context, service.menuItemTitle.UTF8String ?: "");
  }
}

void host_share_with(const char* url, const char* title, size_t index) {
  NSURL* link = [NSURL URLWithString:@(url)];
  NSArray<NSSharingService*>* services = link ? ShareServices(link) : @[];
  if (index >= services.count) {
    return;
  }
  NSSharingService* service = services[index];
  if (Checked()) {
    fprintf(stderr, "browser: share %s with %s\n", url, service.menuItemTitle.UTF8String ?: "");
  }
  if (getenv("BROWSER_DRIVE")) {
    return;
  }
  service.subject = @(title);
  [service performWithItems:@[ link ]];
}

void host_day_starts(double starts[4]) {
  NSCalendar* calendar = NSCalendar.currentCalendar;
  NSDate* now = NSDate.date;
  NSDate* today = [calendar startOfDayForDate:now];
  NSDate* week = today;
  [calendar rangeOfUnit:NSCalendarUnitWeekOfYear startDate:&week interval:nil forDate:now];
  NSDate* dates[] = {
      today,
      [calendar dateByAddingUnit:NSCalendarUnitDay value:-1 toDate:today options:0],
      week,
      [calendar dateByAddingUnit:NSCalendarUnitWeekOfYear value:-1 toDate:week options:0],
  };
  for (int i = 0; i < 4; i++) {
    starts[i] = dates[i].timeIntervalSince1970 * 1000;
  }
}

bool host_window_on_active_space(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  return !browser || !browser->window || browser->window.onActiveSpace;
}

bool host_window_full_screen(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  return browser && browser->window && (browser->window.styleMask & NSWindowStyleMaskFullScreen);
}

bool host_enter_full_screen(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->window) {
    return false;
  }
  NSWindow* window = browser->window;
  if (window.styleMask & NSWindowStyleMaskFullScreen) {
    return true;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!(window.styleMask & NSWindowStyleMaskFullScreen)) {
      [window toggleFullScreen:nil];
    }
  });
  return false;
}

static NSHashTable<NSWindow*>* g_on_top;

static void LevelOnTop(NSWindow* window) {
  const bool on = [g_on_top containsObject:window] &&
                  !(window.styleMask & NSWindowStyleMaskFullScreen);
  window.level = on ? NSFloatingWindowLevel : NSNormalWindowLevel;
  LevelOver(window, NSApp.active && window.mainWindow);
}

void host_set_window_on_top(void* ui_view, bool on) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser || !browser->window) {
    return;
  }
  if (!g_on_top) {
    g_on_top = [NSHashTable weakObjectsHashTable];
    NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
    [center addObserverForName:NSWindowWillEnterFullScreenNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification* notification) {
                      NSWindow* window = notification.object;
                      if ([g_on_top containsObject:window]) {
                        window.level = NSNormalWindowLevel;
                        LevelOver(window, NSApp.active && window.mainWindow);
                      }
                    }];
    [center addObserverForName:NSWindowDidExitFullScreenNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification* notification) {
                      NSWindow* window = notification.object;
                      if ([g_on_top containsObject:window]) {
                        LevelOnTop(window);
                      }
                    }];
  }
  if (on) {
    [g_on_top addObject:browser->window];
  } else {
    [g_on_top removeObject:browser->window];
  }
  LevelOnTop(browser->window);
}

void host_press_window_button(void* ui_view, int button) {
  Browser* browser = ui_view ? BrowserWithView(ui_view) : nullptr;
  NSWindow* window = browser ? browser->window : nil;
  if (!ui_view && (button == 1 || button == 3)) {
    window = NSApp.keyWindow ?: NSApp.mainWindow;
    while (window.parentWindow && !(window.styleMask & NSWindowStyleMaskTitled)) {
      window = window.parentWindow;
    }
  }
  if (!window && button != 4) {
    return;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    switch (button) {
      case 0:
        [window performClose:nil];
        break;
      case 1:
        [window miniaturize:nil];
        break;
      case 3:
        [window zoom:nil];
        break;
      case 4:
        [NSApp arrangeInFront:nil];
        break;
      default:
        [window toggleFullScreen:nil];
    }
  });
}

void host_add_reveal(void* ui_view,
                     void* reveal_view,
                     void (*pointer_moved)(void* ui_view, double x)) {
  Browser* browser = BrowserWithView(ui_view);
  if (!browser) {
    return;
  }
  browser->reveal_view = (__bridge NSView*)reveal_view;
  browser->reveal_view.layer.contentsGravity = kCAGravityTopLeft;
  NSWindow* reveal = browser->reveal_view.window;
  browser->reveal = reveal;
  browser->reveal_pointer = pointer_moved;
  MakeOverlay(reveal);
  reveal.styleMask = NSWindowStyleMaskBorderless;
  ((NSPanel*)reveal).becomesKeyOnlyIfNeeded = YES;
  reveal.hasShadow = NO;
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [browser->watches addObject:[center addObserverForName:NSWindowDidResizeNotification
                                                  object:browser->window
                                                   queue:nil
                                              usingBlock:^(NSNotification*) {
                                                if (browser->reveal_monitor) {
                                                  PlaceReveal(browser);
                                                }
                                              }]];
  [browser->watches addObject:[center addObserverForName:NSApplicationDidResignActiveNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification*) {
                                                if (browser->reveal_monitor) {
                                                  browser->reveal_pointer(ui_view, INFINITY);
                                                }
                                              }]];
}

void host_show_reveal(void* ui_view, double width) {
  dispatch_async(dispatch_get_main_queue(), ^{
    Browser* browser = BrowserWithView(ui_view);
    if (!browser || !browser->reveal || !browser->window ||
        (browser->reveal_monitor && browser->reveal_width == width)) {
      return;
    }
    browser->reveal_width = width;
    if (browser->reveal_monitor) {
      PlaceReveal(browser, true);
      return;
    }
    PlaceReveal(browser, false);
    [browser->reveal_view.layer setNeedsDisplay];
    [browser->reveal_view.layer displayIfNeeded];
    NSWindow* top = NSApp.orderedWindows.firstObject;
    const bool preserve_top =
        top && top != browser->window && top != browser->reveal && top.isVisible;
    AddOver(browser->window, browser->reveal);
    if (preserve_top) {
      [top orderWindow:NSWindowAbove relativeTo:browser->reveal.windowNumber];
    }
    browser->reveal_monitor = [NSEvent
        addLocalMonitorForEventsMatchingMask:NSEventMaskMouseMoved | NSEventMaskLeftMouseDragged
                                     handler:^NSEvent*(NSEvent* event) {
                                       NSPoint at = event.locationInWindow;
                                       if (event.window) {
                                         at = [event.window convertPointToScreen:at];
                                       }
                                       at = [browser->window convertPointFromScreen:at];
                                       const bool hidden = browser->reveal_width <= 0.5;
                                       const bool near = at.x <= 304.0;
                                       if (hidden && !near && !browser->reveal_near) {
                                         return event;
                                       }
                                       browser->reveal_near = near;
                                       browser->reveal_pointer(ui_view, at.x);
                                       return event;
                                     }];
    fprintf(stderr, "browser: reveal window shown\n");
  });
}

void host_hide_reveal(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!browser || !browser->reveal_monitor) {
      return;
    }
    [NSEvent removeMonitor:browser->reveal_monitor];
    browser->reveal_monitor = nil;
    const bool had_keyboard = browser->reveal.keyWindow;
    [browser->window removeChildWindow:browser->reveal];
    [browser->reveal orderOut:nil];
    if (had_keyboard) {
      [browser->window makeKeyWindow];
    }
  });
}

void host_focus(void* view) {
  NSView* ns_view = (__bridge NSView*)view;
  NSWindow* window = ns_view.window;
  // The sidebar is a child panel. After a tab switch, making the editor
  // first responder alone can show a caret while keys still go to the panel.
  NSWindow* key = NSApp.keyWindow;
  if (Browser* browser = BrowserOf(window)) {
    if (!key || key == browser->reveal) {
      [window makeKeyWindow];
    }
  }
  [window makeFirstResponder:ns_view];
}

static NSWindow* g_first_run;
static NSView* g_first_run_view;

void* host_first_run_window(void) {
  return g_first_run.visible ? (__bridge void*)g_first_run : nullptr;
}

static BOOL (*g_engine_reopen)(id, SEL, NSApplication*, BOOL);

static BOOL ReopenToFirstRun(id self, SEL selector, NSApplication* app, BOOL visible) {
  if (!g_first_run) {
    bool minimized = false;
    for (NSWindow* window in NSApp.windows) {
      minimized = minimized || window.miniaturized;
    }
    if (!visible && !minimized && g_dock_chosen) {
      // A click on the Dock icon with no window open brings back one, with the
      // Spaces as they were, and not a window of the engine's own.
      HostUserActed();
      g_dock_chosen(5);
      return NO;
    }
    return g_engine_reopen ? g_engine_reopen(self, selector, app, visible) : YES;
  }
  if (g_first_run.visible) {
    [g_first_run makeKeyAndOrderFront:nil];
  }
  if (Checked()) {
    fprintf(stderr, "browser: reopen brought first run to the front\n");
  }
  return NO;
}

static void InstallReopen() {
  static bool once = false;
  if (once) {
    return;
  }
  once = true;
  const SEL selector = @selector(applicationShouldHandleReopen:hasVisibleWindows:);
  Class kind = object_getClass(NSApp.delegate);
  if (Method method = kind ? class_getInstanceMethod(kind, selector) : nullptr) {
    g_engine_reopen = (BOOL (*)(id, SEL, NSApplication*, BOOL))method_setImplementation(
        method, (IMP)ReopenToFirstRun);
  } else if (kind) {
    class_addMethod(kind, selector, (IMP)ReopenToFirstRun,
                    protocol_getMethodDescription(@protocol(NSApplicationDelegate), selector, NO,
                                                  YES)
                        .types);
  }
}

void host_add_first_run(void* first_run_view) {
  g_first_run_view = (__bridge NSView*)first_run_view;
  g_first_run = g_first_run_view.window;
  static bool once = false;
  if (!once) {
    once = true;
    InstallReopen();
    [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowWillCloseNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification* notification) {
                  if (!g_first_run || notification.object == g_first_run) {
                    return;
                  }
                  dispatch_async(dispatch_get_main_queue(), ^{
                    NSWindow* key = NSApp.keyWindow;
                    if (g_first_run.visible && (!key || !key.visible)) {
                      [g_first_run makeKeyAndOrderFront:nil];
                    }
                  });
                }];
  }
  g_first_run.styleMask = NSWindowStyleMaskBorderless | NSWindowStyleMaskFullSizeContentView;
  g_first_run.hasShadow = YES;
  g_first_run.tabbingMode = NSWindowTabbingModeDisallowed;
}

static NSImage* FirstRunMask(double radius) {
  const CGFloat edge = radius * 2 + 1;
  NSImage* mask = [NSImage imageWithSize:NSMakeSize(edge, edge)
                                 flipped:NO
                          drawingHandler:^BOOL(NSRect rect) {
                            [NSColor.blackColor setFill];
                            [[NSBezierPath bezierPathWithRoundedRect:rect
                                                             xRadius:radius
                                                             yRadius:radius] fill];
                            return YES;
                          }];
  mask.capInsets = NSEdgeInsetsMake(radius, radius, radius, radius);
  mask.resizingMode = NSImageResizingModeStretch;
  return mask;
}

static NSSize g_first_run_card;
static double g_first_run_radius;
static uint64_t g_first_run_drawn;

static void PlaceFirstRunGlass(bool commit) {
  NSView* content = g_first_run.contentView;
  const NSRect bounds = content.bounds;
  const NSRect card = NSMakeRect(round(NSMidX(bounds) - g_first_run_card.width / 2),
                                 round(NSMidY(bounds) - g_first_run_card.height / 2),
                                 g_first_run_card.width, g_first_run_card.height);
  for (NSView* view in content.subviews) {
    if ([view isKindOfClass:NSVisualEffectView.class]) {
      NSVisualEffectView* glass = (NSVisualEffectView*)view;
      glass.autoresizingMask = NSViewNotSizable;
      glass.frame = card;
      glass.maskImage = FirstRunMask(g_first_run_radius);
    }
  }
  if (commit) {
    [CATransaction flush];
    if (Checked()) {
      fprintf(stderr, "browser: first run glass %.1f %.1f committed at frame %llu\n",
              card.size.width, card.size.height, (unsigned long long)g_first_run_drawn);
    }
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    [g_first_run invalidateShadow];
  });
}

void host_set_first_run_frame(double width, double height, double radius, uint64_t frame) {
  if (!g_first_run) {
    return;
  }
  g_first_run_drawn = frame;
  g_first_run_card = NSMakeSize(width, height);
  g_first_run_radius = radius;
  PlaceFirstRunGlass(true);
}

static bool StageManagerOn() {
  return [[[NSUserDefaults alloc] initWithSuiteName:@"com.apple.WindowManager"]
      boolForKey:@"GloballyEnabled"];
}

bool host_grow_first_run(double reveal) {
  if (!g_first_run.visible || g_first_run_card.width <= 0 || StageManagerOn()) {
    return false;
  }
  NSWindow* held = nil;
  NSView* held_view = nil;
  for (auto& browser : g_browsers) {
    if (!browser->held) {
      continue;
    }
    if (held) {
      return false;
    }
    held = browser->window;
    held_view = browser->ui_view;
  }
  if (!held || held.miniaturized || (held.styleMask & NSWindowStyleMaskFullScreen)) {
    return false;
  }
  const NSRect from = g_first_run.frame;
  const NSRect to = held.frame;
  NSScreen* screen = g_first_run.screen;
  if (!screen || !NSContainsRect(screen.frame, to) || !NSContainsRect(to, from) ||
      fabs(NSMidX(to) - NSMidX(from)) > 1 || fabs(NSMidY(to) - NSMidY(from)) > 1) {
    return false;
  }
  NSWindow* first_run = g_first_run;
  void (^grow)(void) = ^{
    [first_run setFrame:to display:NO];
    PlaceFirstRunGlass(false);
    [g_first_run_view.layer setNeedsDisplay];
    [g_first_run_view.layer displayIfNeeded];
  };
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_first_run != first_run || !first_run.visible || !StaysHeld(held) ||
        !NSEqualRects(held.frame, to) || !NSEqualRects(first_run.frame, from)) {
      return;
    }
    const bool overlay_queued =
        std::any_of(std::begin(g_overlays), std::end(g_overlays),
                    [](const Overlay& overlay) { return overlay.shows_queued > 0; });
    if (!overlay_queued) {
      grow();
    }
    ShowWindow((__bridge void*)held_view, first_run, true);
    SetUnderFirstRun(held);
    if (overlay_queued) {
      g_grow_after_shows = ^{
        if (g_first_run == first_run && first_run.visible && g_under_first_run == held &&
            NSEqualRects(held.frame, to) && NSEqualRects(first_run.frame, from)) {
          grow();
        }
      };
    }
  });
  g_first_run_reveal = reveal;
  return true;
}

void host_show_first_run(void) {
  if (!g_first_run) {
    return;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!g_first_run) {
      return;
    }
    NSRect visible = WindowScreen().visibleFrame;
    NSSize size = g_first_run.frame.size;
    [g_first_run setFrameOrigin:NSMakePoint(round(NSMidX(visible) - size.width / 2),
                                            round(NSMidY(visible) - size.height / 2))];
    [g_first_run_view.layer setNeedsDisplay];
    [g_first_run_view.layer displayIfNeeded];
    [g_first_run makeKeyAndOrderFront:nil];
    host_close_launch_window();
    fprintf(stderr, "browser: first run shown\n");
  });
}

void host_close_first_run(void) {
  if (g_took_first_runs_place) {
    g_took_first_runs_place = false;
    g_first_run.animationBehavior = NSWindowAnimationBehaviorNone;
  }
  g_under_first_run.alphaValue = 1;
  SetUnderFirstRun(nil);
  [g_first_run orderOut:nil];
  g_first_run = nil;
  g_first_run_view = nil;
  g_first_run_card = NSZeroSize;
}

bool host_close_other_window(void) {
  NSWindow* key = NSApp.keyWindow;
  if (!key || BrowserOf(key) || key.parentWindow ||
      !(key.styleMask & NSWindowStyleMaskClosable)) {
    return false;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    [key performClose:nil];
  });
  return true;
}

int host_ask(const char* message, const char* detail, const char* const* buttons, size_t count,
             bool returns) {
  if (HostStaged() && !getenv("BROWSER_DRIVE")) {
    return -1;
  }
  NSAlert* alert = [[NSAlert alloc] init];
  alert.messageText = @(message);
  alert.informativeText = @(detail);
  for (size_t i = 0; i < count; ++i) {
    [alert addButtonWithTitle:@(buttons[i])];
  }
  if (!returns && count > 0) {
    alert.buttons.firstObject.keyEquivalent = @"";
  }
  g_alert = alert;
  if (Checked()) {
    fprintf(stderr, "browser: alert shown %s\n", message);
  }
  NSModalResponse response = [alert runModal];
  g_alert = nil;
  return static_cast<int>(response - NSAlertFirstButtonReturn);
}

void* host_browser_window(size_t index) {
  return index < g_browsers.size() ? (__bridge void*)g_browsers[index]->window : nullptr;
}

bool host_choose(const char* title) {
  NSString* chosen = @(title);
  for (NSButton* button in g_alert.buttons) {
    if ([button.title isEqual:chosen]) {
      [button performClick:nil];
      return true;
    }
  }
  return false;
}

void HostAddOver(NSWindow* parent, NSWindow* child) {
  AddOver(parent, child);
}

void HostMakeOverlay(NSWindow* window) {
  MakeOverlay(window);
}

NSView* HostRevealView(void* ui_view) {
  Browser* browser = BrowserWithView(ui_view);
  return browser ? browser->reveal_view : nil;
}

static id<NSObject> g_awake;

void host_keep_awake(bool on, const char* reason) {
  if (on && !g_awake) {
    g_awake = [NSProcessInfo.processInfo
        beginActivityWithOptions:NSActivityIdleSystemSleepDisabled
                          reason:@(reason)];
  } else if (!on && g_awake) {
    [NSProcessInfo.processInfo endActivity:g_awake];
    g_awake = nil;
  }
}
