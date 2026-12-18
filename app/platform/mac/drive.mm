#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>

#include <algorithm>
#include <cerrno>
#include <csignal>
#include <cstdio>
#include <map>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include <unistd.h>

#include "browser_core.h"
#include "../host.h"
#include "menu_window.h"

NSStatusBarButton* HostLittleStatusButton();
void HostCheckStage(NSWindow* window);

@interface DriveDrag : NSObject
@property(nonatomic) NSPasteboard* draggingPasteboard;
@property(nonatomic) NSPoint draggingLocation;
@end

@implementation DriveDrag
- (id)draggingSource {
  return nil;
}

- (NSDragOperation)draggingSourceOperationMask {
  return NSDragOperationEvery;
}
@end

@interface DriveBackdropView : NSView
@property(nonatomic) int level;
@property(nonatomic, copy) NSString* place;
@end

@implementation DriveBackdropView
- (void)drawRect:(NSRect)rect {
  [[NSColor colorWithSRGBRed:self.level / 255.0
                       green:self.level / 255.0
                        blue:self.level / 255.0
                       alpha:1] setFill];
  NSRectFill(rect);
  NSString* line = [NSString stringWithFormat:@"browser: backdrop %d drawn, %@", self.level,
                                              self.place];
  dispatch_async(dispatch_get_main_queue(), ^{
    fprintf(stderr, "%s\n", line.UTF8String);
  });
}
@end

@interface CGVirtualDisplayDescriptor : NSObject
@property(retain, nonatomic) dispatch_queue_t queue;
@property(retain, nonatomic) NSString* name;
@property(nonatomic) unsigned int maxPixelsWide;
@property(nonatomic) unsigned int maxPixelsHigh;
@property(nonatomic) CGSize sizeInMillimeters;
@property(nonatomic) unsigned int vendorID;
@property(nonatomic) unsigned int productID;
@property(nonatomic) unsigned int serialNum;
@end

@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned int)width
                       height:(unsigned int)height
                  refreshRate:(double)refreshRate;
@end

@interface CGVirtualDisplaySettings : NSObject
@property(retain, nonatomic) NSArray* modes;
@property(nonatomic) unsigned int hiDPI;
@end

@interface CGVirtualDisplay : NSObject
@property(readonly, nonatomic) unsigned int displayID;
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor*)descriptor;
- (BOOL)applySettings:(CGVirtualDisplaySettings*)settings;
@end

extern NSPoint g_driven_pointer;
extern bool g_driven_pointer_known;
bool HostMakeOverlayKey(const char* name);
bool HostIsMenuWindow(NSWindow* window);

namespace {

void StepEvent(long step, const char* name, std::vector<const char*> fields = {}) {
  ui_drive_event(step, "driver", name, "-", fields.data(), fields.size());
}

__weak NSWindow* g_pip;
NSPoint g_pip_held_at;
bool g_pip_held = false;

bool g_walk_ctrl = false;

NSPoint (*g_mouse_location)(id, SEL);
NSPoint MouseLocation(id self, SEL selector) {
  return g_pip_held ? g_driven_pointer : g_mouse_location(self, selector);
}

NSWindow* MiniPlayer() {
  for (NSWindow* window in NSApp.windows) {
    if (window.visible && !window.parentWindow && window.level >= NSFloatingWindowLevel &&
        [NSStringFromClass(window.class) hasPrefix:@"NativeWidgetMac"]) {
      HostCheckStage(window);
      return window;
    }
  }
  return nil;
}

void LogPip(NSWindow* window) {
  HostCheckStage(window);
  const NSRect frame = window.frame;
  fprintf(stderr, "browser: pip at %.0f %.0f %.0f %.0f\n", NSMinX(frame),
          NSHeight(NSScreen.screens.firstObject.frame) - NSMaxY(frame), NSWidth(frame),
          NSHeight(frame));
}

const std::map<std::string, unsigned short> kKeyCodes = {
    {"a", 0},  {"s", 1},  {"d", 2},  {"f", 3},  {"h", 4},  {"g", 5},       {"z", 6},
    {"x", 7},  {"c", 8},  {"v", 9},  {"b", 11}, {"q", 12}, {"w", 13},      {"e", 14},
    {"r", 15}, {"y", 16}, {"t", 17}, {"o", 31}, {"u", 32}, {"i", 34},      {"p", 35},
    {"l", 37}, {"j", 38}, {"k", 40}, {"n", 45}, {"m", 46}, {"return", 36}, {"tab", 48},
    {" ", 49}, {"space", 49}, {".", 47}, {"escape", 53}, {"1", 18},   {"2", 19},
    {"3", 20}, {"4", 21}, {"5", 23}, {"6", 22}, {"7", 26}, {"8", 28},      {"9", 25},
    {"0", 29}, {"-", 27}, {"+", 27}, {"[", 33}, {"]", 30}, {"up", 126}, {"down", 125},
    {"left", 123}, {"right", 124}, {"backspace", 51}, {",", 43}, {"delete", 117},
    {"pageup", 116}, {"pagedown", 121}, {"/", 44}, {"?", 44}, {"=", 24}, {"&", 26}, {"_", 27},
    {":", 41}, {"@", 19}, {"!", 18}, {"(", 25}, {")", 29}, {"%", 23}, {"#", 20}, {"f12", 111},
    {"f10", 109}, {"f6", 97}, {"{", 33}, {"}", 30}, {"$", 21},
    {"\"", 19}, {"'", 39},
};
const std::map<std::string, std::string> kCharacters = {
    {"return", "\r"},
    {"tab", "\t"},
    {"space", " "},
    {"escape", "\x1b"},
    {"backspace", "\x7f"},
    {"up", "\xEF\x9C\x80"},
    {"down", "\xEF\x9C\x81"},
    {"left", "\xEF\x9C\x82"},
    {"right", "\xEF\x9C\x83"},
    {"delete", "\xEF\x9C\xA8"},
    {"pageup", "\xEF\x9C\xAC"},
    {"pagedown", "\xEF\x9C\xAD"},
    {"f12", "\xEF\x9C\x8F"},
    {"f10", "\xEF\x9C\x8D"},
    {"f6", "\xEF\x9C\x89"},
};

constexpr short kDoneSubtype = 0x5350;
constexpr short kPipLetGoSubtype = 0x5351;

NSWindow* g_backdrop;

__weak NSMenu* g_tracked;

__weak NSWindow* g_full_screen_window;
bool g_full_screen_entering = false;

void LogFullScreenStep(bool entering, const char* step, NSWindow* window) {
  const double ms = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1e6;
  g_full_screen_entering = entering;
  if (window) {
    const NSSize size = [window contentRectForFrameRect:window.frame].size;
    fprintf(stderr, "browser: full screen %s %s %.0fx%.0f at %.1f ms\n", entering ? "enter" : "exit",
            step, size.width, size.height, ms);
  } else {
    fprintf(stderr, "browser: full screen %s %s at %.1f ms\n", entering ? "enter" : "exit", step,
            ms);
  }
}

CGVirtualDisplay* g_display;

NSScreen* ScreenOf(unsigned display) {
  for (NSScreen* screen in NSScreen.screens) {
    if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display) {
      return screen;
    }
  }
  return nil;
}

void AwaitScreens(bool (^ready)(void), void (^then)(bool)) {
  __block bool finished = false;
  __block id observer;
  void (^check)(bool) = ^(bool last) {
    const bool there = ready();
    if (finished || (!there && !last)) {
      return;
    }
    finished = true;
    [NSNotificationCenter.defaultCenter removeObserver:observer];
    observer = nil;
    then(there);
  };
  observer = [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidChangeScreenParametersNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                check(false);
              }];
  check(false);
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
    check(true);
  });
}

void MakeMain(unsigned display, void (^then)(bool)) {
  const CGDirectDisplayID before = CGMainDisplayID();
  CGDisplayConfigRef config;
  if (CGBeginDisplayConfiguration(&config) != kCGErrorSuccess) {
    then(false);
    return;
  }
  CGConfigureDisplayOrigin(config, display, 0, 0);
  CGConfigureDisplayOrigin(config, before, (int32_t)CGDisplayPixelsWide(display), 0);
  if (CGCompleteDisplayConfiguration(config, kCGConfigureForAppOnly) != kCGErrorSuccess) {
    then(false);
    return;
  }
  AwaitScreens(
      ^{
        return [NSScreen.screens.firstObject.deviceDescription[@"NSScreenNumber"]
                   unsignedIntValue] == display;
      },
      then);
}

void AddDisplay(unsigned width, unsigned height, bool main, void (^done)(void)) {
  Class descriptor_class = NSClassFromString(@"CGVirtualDisplayDescriptor");
  Class settings_class = NSClassFromString(@"CGVirtualDisplaySettings");
  Class mode_class = NSClassFromString(@"CGVirtualDisplayMode");
  Class display_class = NSClassFromString(@"CGVirtualDisplay");
  if (!descriptor_class || !settings_class || !mode_class || !display_class) {
    fprintf(stderr, "browser: display not added: this macOS has no CGVirtualDisplay\n");
    done();
    return;
  }
  CGVirtualDisplayDescriptor* descriptor = [[descriptor_class alloc] init];
  descriptor.queue = dispatch_get_main_queue();
  descriptor.name = @"Drive";
  descriptor.maxPixelsWide = width;
  descriptor.maxPixelsHigh = height;
  descriptor.sizeInMillimeters = CGSizeMake(width * 0.254, height * 0.254);
  descriptor.vendorID = 0xb0c;
  descriptor.productID = 0x415;
  descriptor.serialNum = 1;
  CGVirtualDisplay* display = [[display_class alloc] initWithDescriptor:descriptor];
  CGVirtualDisplaySettings* settings = [[settings_class alloc] init];
  settings.hiDPI = 0;
  settings.modes = @[ [[mode_class alloc] initWithWidth:width height:height refreshRate:60] ];
  if (!display || !display.displayID || ![display applySettings:settings]) {
    fprintf(stderr, "browser: display not added: CoreGraphics refused the virtual display\n");
    done();
    return;
  }
  g_display = display;
  const unsigned id = display.displayID;
  void (^log)(bool) = ^(bool added) {
    if (!added) {
      fprintf(stderr, "browser: display not added: AppKit has no screen for display %u%s\n", id,
              main ? " as the main one" : "");
    } else {
      const CGFloat top = NSHeight(NSScreen.screens.firstObject.frame);
      const NSRect frame = ScreenOf(id).frame;
      fprintf(stderr, "browser: display added at %.0f %.0f %.0f %.0f\n", NSMinX(frame),
              top - NSMaxY(frame), NSWidth(frame), NSHeight(frame));
    }
    done();
  };
  AwaitScreens(
      ^{
        return ScreenOf(id) != nil;
      },
      ^(bool added) {
        added && main ? MakeMain(id, log) : log(added);
      });
}

size_t g_driven = 0;

NSWindow* MainWindow() {
  if (NSWindow* first_run = (__bridge NSWindow*)host_first_run_window()) {
    return first_run;
  }
  NSWindow* window = (__bridge NSWindow*)host_browser_window(g_driven);
  return window.visible ? window : nil;
}

void Pointed(NSWindow* window, NSPoint location) {
  g_driven_pointer = [window convertPointToScreen:location];
  g_driven_pointer_known = true;
}

void PostMouse(NSWindow* window,
               NSEventType type,
               double x,
               double y,
               int count,
               NSEventModifierFlags flags = 0,
               CGMouseButton other = kCGMouseButtonCenter) {
  Pointed(window, NSMakePoint(x, NSHeight(window.frame) - y));
  NSEvent* event = [NSEvent mouseEventWithType:type
                                      location:NSMakePoint(x, NSHeight(window.frame) - y)
                                 modifierFlags:flags
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                   eventNumber:0
                                    clickCount:count
                                      pressure:1];
  const bool right = type == NSEventTypeRightMouseDown || type == NSEventTypeRightMouseUp;
  if (right || type == NSEventTypeOtherMouseDown || type == NSEventTypeOtherMouseUp) {
    CGEventRef numbered = CGEventCreateCopy(event.CGEvent);
    CGEventSetIntegerValueField(numbered, kCGMouseEventButtonNumber,
                                right ? kCGMouseButtonRight : other);
    event = [NSEvent eventWithCGEvent:numbered];
    CFRelease(numbered);
  }
  [NSApp postEvent:event atStart:NO];
}

void PostPip(NSWindow* window, NSEventType type, double x, double y) {
  const NSPoint in = [window convertPointFromScreen:NSMakePoint(g_pip_held_at.x + x,
                                                                g_pip_held_at.y - y)];
  PostMouse(window, type, in.x, NSHeight(window.frame) - in.y, 1);
}

// Where the last move left the pointer, in its window's coordinates, so the next move can tell
// which tracking areas it left and entered. Weak, so a closed window forgets it.
__weak NSWindow* g_moved_in;
NSPoint g_moved_at;

NSEvent* EnterExit(NSEventType type, NSEvent* move) {
  return [NSEvent enterExitEventWithType:type
                                location:move.locationInWindow
                           modifierFlags:0
                               timestamp:move.timestamp
                            windowNumber:move.windowNumber
                                 context:nil
                             eventNumber:0
                          trackingNumber:0
                                userData:nullptr];
}

void TrackMove(NSView* view, NSEvent* move, NSView* hit, const NSPoint* last) {
  if (view.hiddenOrHasHiddenAncestor) {
    return;
  }
  NSPoint at = [view convertPoint:move.locationInWindow fromView:nil];
  for (NSTrackingArea* area in view.trackingAreas) {
    NSTrackingAreaOptions options = area.options;
    NSRect rect = options & NSTrackingInVisibleRect ? view.visibleRect : area.rect;
    bool active = options & NSTrackingActiveAlways ||
                  (options & NSTrackingActiveInActiveApp && NSApp.active) ||
                  (options & NSTrackingActiveInKeyWindow && view.window.keyWindow) ||
                  (options & NSTrackingActiveWhenFirstResponder &&
                   view.window.firstResponder == view);
    const bool holds = NSPointInRect(at, rect);
    if (options & NSTrackingMouseEnteredAndExited && active && last) {
      const bool held = NSPointInRect([view convertPoint:*last fromView:nil], rect);
      if (held && !holds && [area.owner respondsToSelector:@selector(mouseExited:)]) {
        [area.owner mouseExited:EnterExit(NSEventTypeMouseExited, move)];
      } else if (!held && holds && [area.owner respondsToSelector:@selector(mouseEntered:)]) {
        [area.owner mouseEntered:EnterExit(NSEventTypeMouseEntered, move)];
      }
    }
    if (options & NSTrackingMouseMoved && active && holds && area.owner != hit &&
        [area.owner respondsToSelector:@selector(mouseMoved:)]) {
      [area.owner mouseMoved:move];
    }
  }
  for (NSView* subview in view.subviews) {
    TrackMove(subview, move, hit, last);
  }
}

void Convert(NSWindow* from, NSWindow* to, double* x, double* y) {
  NSPoint screen = [from convertPointToScreen:NSMakePoint(*x, NSHeight(from.frame) - *y)];
  NSPoint at = [to convertPointFromScreen:screen];
  *x = at.x;
  *y = NSHeight(to.frame) - at.y;
}

NSWindow* WindowAt(NSWindow* browser, double x, double y) {
  NSPoint screen = [browser convertPointToScreen:NSMakePoint(x, NSHeight(browser.frame) - y)];
  NSInteger number = 0;
  while ((number = [NSWindow windowNumberAtPoint:screen belowWindowWithWindowNumber:number])) {
    NSWindow* window = [NSApp windowWithWindowNumber:number];
    if (!window) {
      continue;
    }
    if (!window.visible) {
      break;
    }
    if (!window.ignoresMouseEvents) {
      return window;
    }
  }
  return browser;
}

void LogPassed(NSWindow* browser, double x, double y) {
  NSPoint screen = [browser convertPointToScreen:NSMakePoint(x, NSHeight(browser.frame) - y)];
  NSMutableSet<NSNumber*>* listed = [NSMutableSet set];
  NSInteger number = 0;
  while ((number = [NSWindow windowNumberAtPoint:screen belowWindowWithWindowNumber:number]) &&
         listed.count < 64) {
    [listed addObject:@(number)];
  }
  for (NSWindow* window in NSApp.windows) {
    if (window == browser || !window.visible || window.alphaValue == 0 ||
        !NSPointInRect(screen, window.frame)) {
      continue;
    }
    const NSRect frame = window.frame;
    fprintf(stderr,
            "browser: drive click passed %s %ld at %.0f,%.0f %.0fx%.0f, listed %d, ignores mouse "
            "%d, level %ld, on screen %d\n",
            NSStringFromClass([window class]).UTF8String, (long)window.windowNumber,
            frame.origin.x, frame.origin.y, frame.size.width, frame.size.height,
            [listed containsObject:@(window.windowNumber)], window.ignoresMouseEvents,
            (long)window.level, (window.occlusionState & NSWindowOcclusionStateVisible) != 0);
  }
}

void MoveIn(NSWindow* target, double x, double y) {
  NSEvent* move = [NSEvent mouseEventWithType:NSEventTypeMouseMoved
                                     location:NSMakePoint(x, NSHeight(target.frame) - y)
                                modifierFlags:0
                                    timestamp:NSProcessInfo.processInfo.systemUptime
                                 windowNumber:target.windowNumber
                                      context:nil
                                  eventNumber:0
                                   clickCount:0
                                     pressure:0];
  NSView* content = target.contentView;
  NSView* hit =
      [content hitTest:[content.superview convertPoint:move.locationInWindow fromView:nil]];
  Pointed(target, move.locationInWindow);
  [hit mouseMoved:move];
  const NSPoint last = g_moved_at;
  TrackMove(content, move, hit, g_moved_in == target ? &last : nullptr);
  g_moved_in = target;
  g_moved_at = move.locationInWindow;
  [NSApp postEvent:move atStart:NO];
}

void Click(NSWindow* window, double x, double y, int count, NSEventModifierFlags flags = 0) {
  PostMouse(window, NSEventTypeLeftMouseDown, x, y, count, flags);
  PostMouse(window, NSEventTypeLeftMouseUp, x, y, count, flags);
}

NSButton* TitleButtonAt(NSWindow* window, double x, double y) {
  for (NSWindowButton kind : {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton}) {
    NSButton* button = [window standardWindowButton:kind];
    if (!button || button.hidden || !button.window) {
      continue;
    }
    NSPoint at = [button convertPoint:NSMakePoint(x, NSHeight(window.frame) - y) fromView:nil];
    if (NSPointInRect(at, button.bounds)) {
      return button;
    }
  }
  return nil;
}

void ClickOrPress(NSWindow* window, double x, double y, NSEventModifierFlags flags) {
  if (NSButton* button = TitleButtonAt(window, x, y)) {
    if (button.enabled) {
      [button performClick:nil];
    }
    return;
  }
  Click(window, x, y, 1, flags);
}

NSEventModifierFlags Modifiers(std::istringstream& words) {
  NSEventModifierFlags flags = 0;
  std::string modifier;
  while (words >> modifier) {
    flags |= modifier == "cmd"     ? NSEventModifierFlagCommand
             : modifier == "shift" ? NSEventModifierFlagShift
             : modifier == "alt"   ? NSEventModifierFlagOption
             : modifier == "ctrl"  ? NSEventModifierFlagControl
                                   : 0;
  }
  return flags;
}

bool Key(NSWindow* window,
         const std::string& key,
         NSEventModifierFlags flags,
         std::initializer_list<NSEventType> types = {NSEventTypeKeyDown, NSEventTypeKeyUp},
         bool repeat = false) {
  auto code = kKeyCodes.find(key);
  if (code == kKeyCodes.end()) {
    return false;
  }
  auto special = kCharacters.find(key);
  NSString* characters = @((special == kCharacters.end() ? key : special->second).c_str());
  if ((flags & NSEventModifierFlagShift) && key.size() == 1 && key[0] >= 'a' && key[0] <= 'z') {
    characters = characters.uppercaseString;
  }
  if ((flags & NSEventModifierFlagShift) && key.size() == 1 && key[0] >= '0' && key[0] <= '9') {
    static constexpr char kShifted[] = ")!@#$%^&*(";
    characters = [NSString stringWithFormat:@"%c", kShifted[key[0] - '0']];
  }
  if (key == "up" || key == "down" || key == "left" || key == "right") {
    flags |= NSEventModifierFlagFunction | NSEventModifierFlagNumericPad;
  } else if (key == "delete" || key == "pageup" || key == "pagedown" || key == "f12" ||
             key == "f10" || key == "f6") {
    flags |= NSEventModifierFlagFunction;
  }
  for (NSEventType type : types) {
    [NSApp postEvent:[NSEvent keyEventWithType:type
                                      location:NSZeroPoint
                                 modifierFlags:flags
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                    characters:characters
                   charactersIgnoringModifiers:characters
                                     isARepeat:repeat
                                       keyCode:code->second]
             atStart:NO];
  }
  return true;
}

constexpr CGEventField kWindowNumberField = (CGEventField)51;
extern "C" void CGEventSetWindowLocation(CGEventRef event, CGPoint location);
extern "C" void browser_drive_needs_you_clicked(const char* agent);
extern "C" int browser_drive_ui2(const char* line);
extern "C" bool browser_drive_probe_find(const char* id, void** view, double* x, double* y);

}

bool SwipeBetweenPages(NSWindow* window, NSPoint in_window, bool back);

namespace {

DriveDrag* g_drag;
id<NSDraggingDestination> g_drag_view;
NSPasteboardType const kFileList = @"NSFilenamesPboardType";

id<NSDraggingDestination> DragDestination(NSWindow* window,
                                          NSPoint location,
                                          NSPasteboard* pasteboard) {
  NSView* view = [window.contentView.superview hitTest:location];
  NSSet* carried = [NSSet setWithArray:pasteboard.types];
  for (; view; view = view.superview) {
    if ([carried intersectsSet:[NSSet setWithArray:view.registeredDraggedTypes]]) {
      return (id<NSDraggingDestination>)view;
    }
  }
  if ([carried containsObject:kFileList] &&
      ([window isKindOfClass:NSClassFromString(@"GPUIWindow")] ||
       [window isKindOfClass:NSClassFromString(@"GPUIPanel")]) &&
      [window respondsToSelector:@selector(draggingEntered:)]) {
    return (id<NSDraggingDestination>)window;
  }
  return nil;
}

void EndDrag() {
  id<NSDraggingDestination> view = g_drag_view;
  if ([view respondsToSelector:@selector(draggingEnded:)]) {
    [view draggingEnded:(id<NSDraggingInfo>)g_drag];
  }
  [g_drag.draggingPasteboard releaseGlobally];
  g_drag = nil;
  g_drag_view = nil;
}

bool DragOver(NSWindow* window, double x, double y, std::istringstream& words) {
  if (!g_drag) {
    std::string kind, text;
    words >> kind;
    std::getline(words >> std::ws, text);
    NSString* value = @(text.c_str());
    NSPasteboard* pasteboard = [NSPasteboard pasteboardWithUniqueName];
    if (kind == "url" || kind == "file") {
      NSURL* url = kind == "url" ? [NSURL URLWithString:value] : [NSURL fileURLWithPath:value];
      [pasteboard writeObjects:@[ url ]];
      if (kind == "file") {
        [pasteboard addTypes:@[ kFileList ] owner:nil];
        [pasteboard setPropertyList:@[ value ] forType:kFileList];
      }
    } else if (kind == "text") {
      [pasteboard setString:value forType:NSPasteboardTypeString];
    } else if (kind == "tab") {
      [pasteboard setString:[NSString stringWithFormat:@"%d %@", getpid(), value]
                    forType:@"dev.ilo.browser.tab"];
    } else {
      [pasteboard releaseGlobally];
      return false;
    }
    g_drag = [[DriveDrag alloc] init];
    g_drag.draggingPasteboard = pasteboard;
  }
  g_drag.draggingLocation = NSMakePoint(x, NSHeight(window.frame) - y);
  id<NSDraggingDestination> view =
      DragDestination(window, g_drag.draggingLocation, g_drag.draggingPasteboard);
  id<NSDraggingInfo> info = (id<NSDraggingInfo>)g_drag;
  NSDragOperation operation = NSDragOperationNone;
  if (view != g_drag_view) {
    id<NSDraggingDestination> left = g_drag_view;
    if ([left respondsToSelector:@selector(draggingExited:)]) {
      [left draggingExited:info];
    }
    g_drag_view = view;
    if ([view respondsToSelector:@selector(draggingEntered:)]) {
      operation = [view draggingEntered:info];
    }
  } else if ([view respondsToSelector:@selector(draggingUpdated:)]) {
    operation = [view draggingUpdated:info];
  }
  fprintf(stderr, "browser: drag over %s %s\n", view ? object_getClassName(view) : "nothing",
          operation ? "taken" : "refused");
  return operation != NSDragOperationNone;
}

void Scroll(NSWindow* window, double x, double y, double dy, int count, void (^done)(void)) {
  long window_number = window.windowNumber;
  __block int left = count;
  dispatch_source_t timer =
      dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
  dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 8 * NSEC_PER_MSEC, NSEC_PER_MSEC);
  dispatch_source_set_event_handler(timer, ^{
    CGEventRef event =
        CGEventCreateScrollWheelEvent2(nullptr, kCGScrollEventUnitPixel, 1, (int32_t)-dy, 0, 0);
    CGEventSetIntegerValueField(event, kWindowNumberField, window_number);
    CGEventSetWindowLocation(event, CGPointMake(x, y));
    [NSApp postEvent:[NSEvent eventWithCGEvent:event] atStart:NO];
    CFRelease(event);
    if (--left == 0) {
      dispatch_source_cancel(timer);
      done();
    }
  });
  dispatch_resume(timer);
}

void Swipe(NSWindow* window, double x, double y, double dx, double dy, int count, int rest_ms,
           bool cancel, void (^done)(void)) {
  long window_number = window.windowNumber;
  void (^post)(double, double, int64_t) = ^(double across, double along, int64_t phase) {
    CGEventRef event = CGEventCreateScrollWheelEvent2(nullptr, kCGScrollEventUnitPixel, 2,
                                                      (int32_t)along, (int32_t)across, 0);
    CGEventSetIntegerValueField(event, kCGScrollWheelEventScrollPhase, phase);
    CGEventSetIntegerValueField(event, kWindowNumberField, window_number);
    CGEventSetWindowLocation(event, CGPointMake(x, y));
    [NSApp postEvent:[NSEvent eventWithCGEvent:event] atStart:NO];
    CFRelease(event);
  };
  __block int sent = 0;
  dispatch_source_t timer =
      dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
  dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 8 * NSEC_PER_MSEC, NSEC_PER_MSEC);
  dispatch_source_set_event_handler(timer, ^{
    post(dx, dy, sent == 0 ? kCGScrollPhaseBegan : kCGScrollPhaseChanged);
    if (++sent < count) {
      return;
    }
    dispatch_source_cancel(timer);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)rest_ms * NSEC_PER_MSEC),
                   dispatch_get_main_queue(), ^{
                     post(0, 0, cancel ? kCGScrollPhaseCancelled : kCGScrollPhaseEnded);
                     done();
                   });
  });
  dispatch_resume(timer);
}

bool g_ime_on = false;
NSString* g_composition;
IMP g_handle_event;
IMP g_interpret_key_events;
IMP g_handle_event_by_input_method;

bool g_korean = false;
struct Jamo {
  char key;
  unichar alone;
  int initial;
  int final;
  int vowel;
};
constexpr Jamo kJamo[] = {
    {'r', 0x3131, 0, 1, -1},   {'s', 0x3134, 2, 4, -1},   {'e', 0x3137, 3, 7, -1},
    {'f', 0x3139, 5, 8, -1},   {'a', 0x3141, 6, 16, -1},  {'q', 0x3142, 7, 17, -1},
    {'t', 0x3145, 9, 19, -1},  {'d', 0x3147, 11, 21, -1}, {'w', 0x3148, 12, 22, -1},
    {'c', 0x314A, 14, 23, -1}, {'z', 0x314B, 15, 24, -1}, {'x', 0x314C, 16, 25, -1},
    {'v', 0x314D, 17, 26, -1}, {'g', 0x314E, 18, 27, -1}, {'k', 0x314F, -1, 0, 0},
    {'o', 0x3150, -1, 0, 1},   {'i', 0x3151, -1, 0, 2},   {'j', 0x3153, -1, 0, 4},
    {'p', 0x3154, -1, 0, 5},   {'u', 0x3155, -1, 0, 6},   {'h', 0x3157, -1, 0, 8},
    {'y', 0x315B, -1, 0, 12},  {'n', 0x315C, -1, 0, 13},  {'b', 0x3160, -1, 0, 17},
    {'m', 0x3161, -1, 0, 18},  {'l', 0x3163, -1, 0, 20},
};
const Jamo* g_first = nullptr;
const Jamo* g_vowel = nullptr;
const Jamo* g_last = nullptr;

NSString* Syllable(const Jamo* first, const Jamo* vowel, const Jamo* last) {
  unichar c;
  if (first && vowel) {
    c = 0xAC00 + (first->initial * 21 + vowel->vowel) * 28 + (last ? last->final : 0);
  } else if (first || vowel) {
    c = (first ?: vowel)->alone;
  } else {
    return @"";
  }
  return [NSString stringWithCharacters:&c length:1];
}

void MarkKorean(id<NSTextInputClient> client) {
  NSString* text = Syllable(g_first, g_vowel, g_last);
  g_composition = text.length ? text : nil;
  [client setMarkedText:text
          selectedRange:NSMakeRange(text.length, 0)
       replacementRange:NSMakeRange(NSNotFound, 0)];
}

void CommitKorean(id<NSTextInputClient> client,
                  const Jamo* first,
                  const Jamo* vowel,
                  const Jamo* last) {
  [client insertText:Syllable(first, vowel, last) replacementRange:NSMakeRange(NSNotFound, 0)];
  g_first = g_vowel = g_last = nullptr;
  g_composition = nil;
}

bool KoreanKey(id<NSTextInputClient> client, NSEvent* event) {
  NSString* characters = event.characters;
  const Jamo* jamo = nullptr;
  for (const Jamo& each : kJamo) {
    if (characters.length == 1 && [characters characterAtIndex:0] == each.key) {
      jamo = &each;
    }
  }
  if (!jamo) {
    if (!g_composition) {
      return false;
    }
    if (event.keyCode == 51) {
      if (g_last) {
        g_last = nullptr;
      } else if (g_first && g_vowel) {
        g_vowel = nullptr;
      } else {
        g_first = g_vowel = nullptr;
      }
      MarkKorean(client);
      return true;
    }
    CommitKorean(client, g_first, g_vowel, g_last);
    return false;
  }
  if (jamo->vowel < 0) {
    if (g_first && g_vowel && !g_last && jamo->final) {
      g_last = jamo;
    } else {
      if (g_composition) {
        CommitKorean(client, g_first, g_vowel, g_last);
      }
      g_first = jamo;
    }
  } else if (g_first && !g_vowel) {
    g_vowel = jamo;
  } else {
    const Jamo* moving = g_last;
    if (g_composition) {
      CommitKorean(client, g_first, g_vowel, nullptr);
    }
    g_first = moving;
    g_vowel = jamo;
  }
  MarkKorean(client);
  return true;
}

bool ImeKey(id<NSTextInputClient> client, NSEvent* event) {
  constexpr NSEventModifierFlags kShortcut =
      NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption;
  if (!g_ime_on || event.type != NSEventTypeKeyDown || (event.modifierFlags & kShortcut)) {
    return false;
  }
  if (g_korean) {
    return KoreanKey(client, event);
  }
  NSString* characters = event.characters;
  bool letter = characters.length == 1 && [NSCharacterSet.lowercaseLetterCharacterSet
                                              characterIsMember:[characters characterAtIndex:0]];
  if (!g_composition && !letter) {
    return false;
  }
  NSRange none = NSMakeRange(NSNotFound, 0);
  switch (event.keyCode) {
    case 36:
      [client insertText:g_composition replacementRange:none];
      g_composition = nil;
      return true;
    case 53:
      [client setMarkedText:@"" selectedRange:NSMakeRange(0, 0) replacementRange:none];
      g_composition = nil;
      return true;
    case 49:
      g_composition = @"日本語";
      [client setMarkedText:g_composition
              selectedRange:NSMakeRange(0, g_composition.length)
           replacementRange:none];
      return true;
  }
  if (!letter) {
    return true;
  }
  g_composition = [g_composition ?: @"" stringByAppendingString:characters];
  [client setMarkedText:g_composition
          selectedRange:NSMakeRange(g_composition.length, 0)
       replacementRange:none];
  return true;
}

BOOL HandleEvent(NSTextInputContext* context, SEL selector, NSEvent* event) {
  if (([(id)context.client isKindOfClass:NSClassFromString(@"GPUIView")] ||
       [(id)context.client isKindOfClass:NSClassFromString(@"RuneView")]) &&
      ImeKey(context.client, event)) {
    return YES;
  }
  return ((BOOL (*)(id, SEL, NSEvent*))g_handle_event)(context, selector, event);
}

void HandleEventByInputMethod(NSTextInputContext* context,
                              SEL selector,
                              NSEvent* event,
                              void (^handled)(BOOL)) {
  if ([(id)context.client isKindOfClass:NSClassFromString(@"WKWebView")] &&
      ImeKey(context.client, event)) {
    handled(YES);
    return;
  }
  ((void (*)(id, SEL, NSEvent*, void (^)(BOOL)))g_handle_event_by_input_method)(context, selector,
                                                                                event, handled);
}

void InterpretKeyEvents(NSView* view, SEL selector, NSArray<NSEvent*>* events) {
  if (events.count == 1 && ImeKey((id<NSTextInputClient>)view, events[0])) {
    return;
  }
  ((void (*)(id, SEL, NSArray*))g_interpret_key_events)(view, selector, events);
}

void HookIme() {
  if (g_handle_event) {
    return;
  }
  g_handle_event =
      method_setImplementation(class_getInstanceMethod(NSTextInputContext.class,
                                                       @selector(handleEvent:)),
                               (IMP)HandleEvent);
  g_interpret_key_events = method_setImplementation(
      class_getInstanceMethod(NSClassFromString(@"RenderWidgetHostViewCocoa"),
                              @selector(interpretKeyEvents:)),
      (IMP)InterpretKeyEvents);
  if (Method method =
          class_getInstanceMethod(NSTextInputContext.class,
                                  NSSelectorFromString(@"handleEventByInputMethod:completionHandler:"))) {
    g_handle_event_by_input_method =
        method_setImplementation(method, (IMP)HandleEventByInputMethod);
  }
}

void OrderFrontCharacterPalette(id, SEL, id) {
  fprintf(stderr, "browser: character palette shown\n");
}

NSPasteboard* g_pasteboard;
IMP g_pasteboard_with_name;

NSSavePanel* g_save_panel;
void (^g_save_panel_done)(NSModalResponse);
NSURL* g_save_panel_url;
IMP g_save_panel_class;
IMP g_begin_panel;
IMP g_begin_sheet;
IMP g_panel_url;

void BeginPanel(NSSavePanel* self, SEL selector, void (^done)(NSModalResponse)) {
  if ([self isKindOfClass:NSOpenPanel.class]) {
    ((void (*)(id, SEL, void (^)(NSModalResponse)))g_begin_panel)(self, selector, done);
    return;
  }
  g_save_panel = self;
  g_save_panel_done = done;
  fprintf(stderr, "browser: save panel offers %s in %s\n",
          self.nameFieldStringValue.UTF8String ?: "", self.directoryURL.path.UTF8String ?: "");
}

void BeginSheet(NSSavePanel* self, SEL selector, NSWindow* parent,
                void (^done)(NSModalResponse)) {
  if ([self isKindOfClass:NSOpenPanel.class]) {
    ((void (*)(id, SEL, NSWindow*, void (^)(NSModalResponse)))g_begin_sheet)(self, selector, parent,
                                                                             done);
    return;
  }
  BeginPanel(self, @selector(beginWithCompletionHandler:), done);
}

NSURL* PanelURL(NSSavePanel* self, SEL selector) {
  if (self == g_save_panel && g_save_panel_url) {
    return g_save_panel_url;
  }
  return ((NSURL * (*)(id, SEL)) g_panel_url)(self, selector);
}

NSString* g_open_panel_path;
NSOpenPanel* g_open_panel;
NSURL* g_open_panel_url;
IMP g_open_panel_class;
IMP g_open_begin_panel;
IMP g_open_begin_sheet;
IMP g_open_urls;

void AnswerOpenPanel(NSOpenPanel* panel, void (^done)(NSModalResponse)) {
  NSURL* url = g_open_panel_path.length
                   ? [NSURL fileURLWithPath:g_open_panel_path
                                isDirectory:panel.canChooseDirectories && !panel.canChooseFiles]
                   : nil;
  g_open_panel_path = nil;
  dispatch_async(dispatch_get_main_queue(), ^{
    g_open_panel = panel;
    g_open_panel_url = url;
    fprintf(stderr, "browser: open panel %s\n", url ? "answered" : "cancelled");
    done(url ? NSModalResponseOK : NSModalResponseCancel);
    g_open_panel = nil;
    g_open_panel_url = nil;
  });
}

void OpenBeginPanel(NSOpenPanel* self, SEL selector, void (^done)(NSModalResponse)) {
  if (!g_open_panel_path) {
    ((void (*)(id, SEL, void (^)(NSModalResponse)))g_open_begin_panel)(self, selector, done);
    return;
  }
  AnswerOpenPanel(self, done);
}

void OpenBeginSheet(NSOpenPanel* self, SEL selector, NSWindow* parent,
                    void (^done)(NSModalResponse)) {
  if (!g_open_panel_path) {
    ((void (*)(id, SEL, NSWindow*, void (^)(NSModalResponse)))g_open_begin_sheet)(
        self, selector, parent, done);
    return;
  }
  AnswerOpenPanel(self, done);
}

NSArray<NSURL*>* OpenPanelURLs(NSOpenPanel* self, SEL selector) {
  if (self == g_open_panel && g_open_panel_url) {
    return @[ g_open_panel_url ];
  }
  return ((NSArray<NSURL*>* (*)(id, SEL))g_open_urls)(self, selector);
}

void HookOwn(Class kind, SEL selector, IMP imp, IMP* before) {
  Method method = class_getInstanceMethod(kind, selector);
  IMP had = method_getImplementation(method);
  if (had == imp) {
    return;
  }
  *before = had;
  class_replaceMethod(kind, selector, imp, method_getTypeEncoding(method));
}

NSOpenPanel* OpenPanel(id self, SEL selector) {
  NSOpenPanel* panel = ((NSOpenPanel * (*)(id, SEL)) g_open_panel_class)(self, selector);
  Class kind = object_getClass(panel);
  HookOwn(kind, @selector(beginWithCompletionHandler:), (IMP)OpenBeginPanel, &g_open_begin_panel);
  HookOwn(kind, @selector(beginSheetModalForWindow:completionHandler:), (IMP)OpenBeginSheet,
          &g_open_begin_sheet);
  HookOwn(kind, @selector(URLs), (IMP)OpenPanelURLs, &g_open_urls);
  return panel;
}

NSSavePanel* SavePanel(id self, SEL selector) {
  NSSavePanel* panel = ((NSSavePanel * (*)(id, SEL)) g_save_panel_class)(self, selector);
  Class kind = object_getClass(panel);
  IMP begin = method_setImplementation(
      class_getInstanceMethod(kind, @selector(beginWithCompletionHandler:)), (IMP)BeginPanel);
  if (begin != (IMP)BeginPanel) {
    g_begin_panel = begin;
  }
  IMP sheet = method_setImplementation(
      class_getInstanceMethod(kind, @selector(beginSheetModalForWindow:completionHandler:)),
      (IMP)BeginSheet);
  if (sheet != (IMP)BeginSheet) {
    g_begin_sheet = sheet;
  }
  IMP url = method_setImplementation(class_getInstanceMethod(kind, @selector(URL)), (IMP)PanelURL);
  if (url != (IMP)PanelURL) {
    g_panel_url = url;
  }
  return panel;
}

const char* CursorName() {
  NSCursor* now = NSCursor.currentCursor;
  struct {
    NSCursor* cursor;
    const char* name;
  } known[] = {{NSCursor.arrowCursor, "arrow"},
               {NSCursor.IBeamCursor, "ibeam"},
               {NSCursor.pointingHandCursor, "hand"},
               {NSCursor.resizeLeftRightCursor, "left-right"},
               {NSCursor.resizeLeftCursor, "left"},
               {NSCursor.resizeRightCursor, "right"},
               {NSCursor.resizeUpDownCursor, "up-down"}};
  for (auto& entry : known) {
    if (now == entry.cursor) {
      return entry.name;
    }
  }
  return "other";
}

void AwaitCursor(NSWindow* window, double x, double y, std::string want, int tries,
                 void (^done)(void)) {
  NSWindow* target = WindowAt(window, x, y);
  double tx = x, ty = y;
  Convert(window, target, &tx, &ty);
  MoveIn(target, tx, ty);
  NSView* content = target.contentView;
  NSView* hit = [content hitTest:[content.superview
                                     convertPoint:NSMakePoint(tx, NSHeight(target.frame) - ty)
                                         fromView:nil]];
  const char* name = CursorName();
  if (want.empty() || want == name || tries == 0) {
    fprintf(stderr, "browser: cursor %s over %s\n", name,
            NSStringFromClass(hit.class).UTF8String);
    done();
    return;
  }
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(),
                 ^{
                   AwaitCursor(window, x, y, want, tries - 1, done);
                 });
}

void AwaitKeyTitle(NSString* text, int tries, void (^done)(void)) {
  NSString* title = NSApp.keyWindow.title ?: @"";
  if (text.length == 0 || [title containsString:text]) {
    fprintf(stderr, "browser: key window titled %s\n", title.UTF8String);
    done();
    return;
  }
  if (tries == 0) {
    NSMutableArray<NSString*>* shown = [NSMutableArray array];
    for (NSWindow* window in NSApp.windows) {
      if (window.visible) {
        [shown addObject:[NSString stringWithFormat:@"%@%@", window.title,
                                                    window.keyWindow ? @" (key)" : @""]];
      }
    }
    fprintf(stderr, "browser: no key window titled %s, windows %s\n", text.UTF8String,
            [shown componentsJoinedByString:@" | "].UTF8String);
    done();
    return;
  }
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(),
                 ^{
                   AwaitKeyTitle(text, tries - 1, done);
                 });
}

NSHashTable<NSWindow*>* g_alive_marked;
NSUInteger g_alive_marked_count;

void AwaitAlive(NSUInteger most, int tries, void (^done)(void)) {
  const NSUInteger count = g_alive_marked.allObjects.count;
  if (count <= most || tries == 0) {
    fprintf(stderr, "browser: alive %lu of %lu\n", (unsigned long)count,
            (unsigned long)g_alive_marked_count);
    done();
    return;
  }
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(),
                 ^{
                   AwaitAlive(most, tries - 1, done);
                 });
}

void AnswerSavePanel(NSString* path, int tries, void (^done)(void)) {
  if (g_save_panel_done) {
    void (^answer)(NSModalResponse) = g_save_panel_done;
    g_save_panel_done = nil;
    g_save_panel_url = path ? [NSURL fileURLWithPath:path isDirectory:NO] : nil;
    fprintf(stderr, "browser: save panel %s\n", path ? "answered" : "cancelled");
    answer(path ? NSModalResponseOK : NSModalResponseCancel);
    g_save_panel = nil;
    g_save_panel_url = nil;
    done();
    return;
  }
  if (tries == 0) {
    fprintf(stderr, "browser: no save panel\n");
    done();
    return;
  }
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(),
                 ^{
                   AnswerSavePanel(path, tries - 1, done);
                 });
}

NSPasteboard* GeneralPasteboard(id, SEL) {
  return g_pasteboard;
}

NSPasteboard* PasteboardWithName(id self, SEL selector, NSPasteboardName name) {
  if ([name isEqualToString:NSPasteboardNameGeneral]) {
    return g_pasteboard;
  }
  return ((NSPasteboard * (*)(id, SEL, NSPasteboardName)) g_pasteboard_with_name)(self, selector,
                                                                                  name);
}

void AppendViews(NSMutableString* line, NSView* content, NSView* parent) {
  for (NSView* view in parent.subviews) {
    NSString* name = NSStringFromClass(view.class);
    if (view.class == NSView.class || [name isEqual:@"BrowserCoreWindowView"] ||
        [name isEqual:@"HostUIView"]) {
      AppendViews(line, content, view);
      continue;
    }
    NSRect frame = [parent convertRect:view.frame toView:content];
    [line appendFormat:@", %@ %.0f,%.0f %.0fx%.0f", NSStringFromClass(view.class),
                       NSMinX(frame), NSMinY(frame), NSWidth(frame), NSHeight(frame)];
    if (view.layer.masksToBounds && view.layer.cornerRadius > 0) {
      [line appendFormat:@" radius %.0f", view.layer.cornerRadius];
      if ([view.layer.cornerCurve isEqual:kCACornerCurveContinuous]) {
        [line appendString:@" continuous"];
      }
    }
  }
}

NSString* Describe(id element) {
  if (!element) {
    return @"none";
  }
  for (size_t index = 0; index < 64; index++) {
    if ((__bridge void*)element == host_browser_window(index)) {
      return index == g_driven ? @"driven" : [NSString stringWithFormat:@"window %zu", index + 1];
    }
  }
  if ([element isKindOfClass:NSString.class]) {
    return element;
  }
  if (![element isKindOfClass:NSWindow.class]) {
    return NSStringFromClass([element class]);
  }
  NSWindow* window = element;
  return [NSString stringWithFormat:@"%@ %.0fx%.0f %@", NSStringFromClass(window.class),
                                    NSWidth(window.frame), NSHeight(window.frame),
                                    window.accessibilityRole];
}

id FirstNormalWindow() {
  NSArray* windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
      kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
  for (NSDictionary* info in windows) {
    if ([info[(id)kCGWindowOwnerPID] intValue] == getpid() &&
        [info[(id)kCGWindowLayer] intValue] == 0) {
      NSInteger number = [info[(id)kCGWindowNumber] integerValue];
      return [NSApp windowWithWindowNumber:number]
                 ?: [NSString stringWithFormat:@"number %ld", (long)number];
    }
  }
  return nil;
}

void Layout(NSWindow* window) {
  NSView* content = window.contentView;
  NSMutableString* line = [NSMutableString
      stringWithFormat:@"browser: layout content %.0fx%.0f", NSWidth(content.bounds),
                       NSHeight(content.bounds)];
  AppendViews(line, content, content);
  [line appendString:@"\nbrowser: layout buttons"];
  for (NSWindowButton type :
       {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton}) {
    NSButton* button = [window standardWindowButton:type];
    if (button.hidden) {
      [line appendString:@" hidden"];
      continue;
    }
    NSRect frame = [button convertRect:button.bounds toView:nil];
    [line appendFormat:@" %.1f,%.1f", NSMidX(frame), NSHeight(window.frame) - NSMidY(frame)];
  }
  NSRect bounds = [window contentRectForFrameRect:window.frame];
  for (NSWindow* child in window.childWindows) {
    if (child.alphaValue == 0) {
      continue;
    }
    NSRect frame = child.frame;
    [line appendFormat:@"\nbrowser: layout child %.0f,%.0f %.0fx%.0f",
                       NSMinX(frame) - NSMinX(bounds), NSMaxY(bounds) - NSMaxY(frame),
                       NSWidth(frame), NSHeight(frame)];
  }
  NSResponder* responder = window.firstResponder;
  NSView* page = [responder isKindOfClass:NSView.class] ? (NSView*)responder : nil;
  while (page && ![NSStringFromClass(page.class) isEqual:@"WebContentsViewCocoa"]) {
    page = page.superview;
  }
  if (page) {
    NSRect frame = [page.superview convertRect:page.frame toView:content];
    [line appendFormat:@"\nbrowser: layout keyboard %.0f,%.0f %.0fx%.0f", NSMinX(frame),
                       NSMinY(frame), NSWidth(frame), NSHeight(frame)];
  } else {
    [line appendString:@"\nbrowser: layout keyboard none"];
  }
  [line appendFormat:@"\nbrowser: layout full screen %d",
                     (window.styleMask & NSWindowStyleMaskFullScreen) != 0];
  fprintf(stderr, "%s\n", line.UTF8String);
}

bool ChooseMenuItem(NSMenu* menu, NSString* title) {
  NSRange split = [title rangeOfString:@" › "];
  if (split.location != NSNotFound) {
    NSString* parent = [title substringToIndex:split.location];
    NSString* item_title = [title substringFromIndex:NSMaxRange(split)];
    for (NSMenuItem* item in menu.itemArray) {
      if (!item.submenu) {
        continue;
      }
      if ([item.title isEqualToString:parent] ? ChooseMenuItem(item.submenu, item_title)
                                               : ChooseMenuItem(item.submenu, title)) {
        return true;
      }
    }
    return false;
  }
  NSInteger index = [menu indexOfItemWithTitle:title];
  if (index >= 0) {
    [menu performActionForItemAtIndex:index];
    return true;
  }
  for (NSMenuItem* item in menu.itemArray) {
    if (item.submenu && ChooseMenuItem(item.submenu, title)) {
      return true;
    }
  }
  return false;
}

bool ChooseTracked(NSString* title) {
  NSMenu* menu = g_tracked;
  NSInteger index = [menu indexOfItemWithTitle:title];
  if (index < 0 || ![menu itemAtIndex:index].enabled) {
    return false;
  }
  [menu performActionForItemAtIndex:index];
  [menu cancelTracking];
  return true;
}

void ModalTexts(NSView* view, NSMutableArray<NSView*>* texts) {
  if ([view isKindOfClass:NSTextField.class] || [view isKindOfClass:NSButton.class]) {
    [texts addObject:view];
  }
  for (NSView* subview in view.subviews) {
    ModalTexts(subview, texts);
  }
}

bool ChooseModal(NSString* title) {
  NSMutableArray<NSView*>* texts = [NSMutableArray array];
  ModalTexts(NSApp.modalWindow.contentView, texts);
  for (NSView* view in texts) {
    if ([view isKindOfClass:NSButton.class] && [((NSButton*)view).title isEqual:title]) {
      [(NSButton*)view performClick:nil];
      return true;
    }
  }
  return false;
}

__weak NSWindow* g_asked_key;
IMP g_make_key;
IMP g_make_key_front;

void MakeKey(NSWindow* self, SEL selector) {
  g_asked_key = self;
  ((void (*)(id, SEL))g_make_key)(self, selector);
}

void MakeKeyFront(NSWindow* self, SEL selector, id sender) {
  g_asked_key = self;
  ((void (*)(id, SEL, id))g_make_key_front)(self, selector, sender);
}

class DrivenMenuFocus {
 public:
  explicit DrivenMenuFocus(NSWindow* window) {
    if (!getenv("HEADLESS_STAGE_DISPLAY") || !getenv("BROWSER_DRIVE_MENU_FOCUS") ||
        NSApp.active || NSApp.keyWindow) {
      return;
    }
    NSWindow* key = g_asked_key.visible ? g_asked_key : window;
    if (!key || !key.visible) {
      return;
    }
    HostCheckStage(key);
    method_ = class_getInstanceMethod(NSApp.class, @selector(keyWindow));
    requested_ = imp_implementationWithBlock(^NSWindow*(id) { return key; });
    original_ = method_setImplementation(method_, requested_);
  }
  ~DrivenMenuFocus() {
    if (method_) {
      method_setImplementation(method_, original_);
      imp_removeBlock(requested_);
    }
  }

 private:
  Method method_ = nullptr;
  IMP requested_ = nullptr;
  IMP original_ = nullptr;
};

long g_running = 0;

bool ProbedInput(const std::string& action, const std::string& id, bool last) {
  void* found = nullptr;
  double x = 0, y = 0;
  if (!browser_drive_probe_find(id.c_str(), &found, &x, &y)) {
    if (last) {
      fprintf(stderr, "browser: %s %s not painted\n", action.c_str(), id.c_str());
    }
    return false;
  }
  NSView* view = (__bridge NSView*)found;
  NSWindow* target = view.window;
  if (!target || !target.visible) {
    if (last) {
      fprintf(stderr, "browser: %s %s not shown\n", action.c_str(), id.c_str());
    }
    return false;
  }
  const NSPoint in_view = NSMakePoint(x, view.flipped ? y : NSHeight(view.bounds) - y);
  const NSPoint in_window = [view convertPoint:in_view toView:nil];
  const double at_x = in_window.x;
  const double at_y = NSHeight(target.frame) - in_window.y;
  NSWindow* front = WindowAt(target, at_x, at_y);
  if (front != target) {
    if (last) {
      fprintf(stderr, "browser: %s %s occluded by %s\n", action.c_str(), id.c_str(),
              front ? NSStringFromClass(front.class).UTF8String : "none");
      fprintf(stderr, "browser: wanted window %ld at level %ld, got %ld at level %ld\n",
              (long)target.windowNumber, (long)target.level, (long)front.windowNumber, (long)front.level);
    }
    return false;
  }
  fprintf(stderr, "browser: %s %s at %.0f %.0f in %s\n", action.c_str(), id.c_str(), at_x, at_y,
          NSStringFromClass(target.class).UTF8String);
  MoveIn(target, at_x, at_y);
  if (action == "rightclickid") {
    PostMouse(target, NSEventTypeRightMouseDown, at_x, at_y, 1);
    PostMouse(target, NSEventTypeRightMouseUp, at_x, at_y, 1);
  } else if (action == "clickid") {
    Click(target, at_x, at_y, 1);
  }
  return true;
}

void ProbedInputOnceReady(std::string action, std::string id, long number, int tries,
                          void (^done)(void)) {
  if (ProbedInput(action, id, tries == 0)) {
    done();
    return;
  }
  if (tries == 0) {
    fprintf(stderr, "browser: drive %ld: can't do that\n", number);
    StepEvent(number, "step.refused");
    done();
    return;
  }
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
    ProbedInputOnceReady(action, id, number, tries - 1, done);
  });
}

bool Run(const std::string& line, void (^done)(void)) {
  NSWindow* window = MainWindow();
  std::istringstream words(line);
  std::string action;
  words >> action;
  if (const int ui2 = browser_drive_ui2(line.c_str())) {
    if (ui2 > 0) {
      done();
    }
    return ui2 > 0;
  }
  if (action == "clickid" || action == "rightclickid" || action == "hoverid") {
    std::string id;
    if (!(words >> id)) {
      return false;
    }
    ProbedInputOnceReady(action, id, g_running, 100, done);
    return true;
  }
  static const char* const kInput[] = {
      "pip",         "click",        "rightclick",    "middleclick",    "doubleclick",
      "clickkey",    "sideclick",    "rightclickkey", "doubleclickkey", "drag",
      "dragkey",     "dragover",     "dragdrop",      "dragleave",      "press",
      "dragto",      "release",      "rightpress",    "rightdragto",    "rightrelease",
      "move",        "scroll",       "scrollkey",     "swipe",          "pageswipe",
      "wheel",       "keydown",      "keyup",         "type",           "ime",
      "insert",      "choose",       "dismiss",       "savepanel",      "openpanel"};
  const bool click = action == "click" || action == "clickkey";
  for (const char* input : kInput) {
    g_walk_ctrl = g_walk_ctrl && (click || action != input);
  }
  const NSEventModifierFlags walk = g_walk_ctrl ? NSEventModifierFlagControl : 0;
  if (action == "pip") {
    NSWindow* pip = g_pip_held ? g_pip : MiniPlayer();
    if (!pip) {
      fprintf(stderr, "browser: pip none\n");
      done();
      return true;
    }
    g_pip = pip;
    std::string step;
    if (!(words >> step)) {
      LogPip(pip);
      done();
      return true;
    }
    if (step == "key") {
      [pip makeKeyWindow];
      done();
      return true;
    }
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    if (step == "move") {
      MoveIn(pip, x, y);
      done();
      return true;
    }
    if (step == "doubleclick") {
      Click(pip, x, y, 1);
      Click(pip, x, y, 2);
      done();
      return true;
    }
    if (step == "wheel") {
      double notches;
      if (!(words >> notches)) {
        return false;
      }
      CGEventRef event = CGEventCreateScrollWheelEvent2(nullptr, kCGScrollEventUnitPixel, 1,
                                                        (int32_t)(-notches * 120), 0, 0);
      CGEventSetIntegerValueField(event, kWindowNumberField, pip.windowNumber);
      CGEventSetWindowLocation(event, CGPointMake(x, y));
      CGEventSetFlags(event, (CGEventFlags)Modifiers(words));
      Pointed(pip, NSMakePoint(x, NSHeight(pip.frame) - y));
      [NSApp postEvent:[NSEvent eventWithCGEvent:event] atStart:NO];
      CFRelease(event);
      done();
      return true;
    }
    if (step == "press" || step == "drag") {
      g_pip_held_at = NSMakePoint(NSMinX(pip.frame), NSMaxY(pip.frame));
      g_pip_held = true;
      PostPip(pip, NSEventTypeLeftMouseDown, x, y);
    }
    if (step == "press" || step == "dragto" || step == "release") {
      if (!g_pip_held) {
        return false;
      }
      if (step != "press") {
        PostPip(pip, step == "dragto" ? NSEventTypeLeftMouseDragged : NSEventTypeLeftMouseUp, x,
                y);
      }
      if (step == "release") {
        [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                            location:NSZeroPoint
                                       modifierFlags:0
                                           timestamp:0
                                        windowNumber:0
                                             context:nil
                                             subtype:kPipLetGoSubtype
                                               data1:0
                                               data2:0]
                 atStart:NO];
      }
      done();
      return true;
    }
    double dx, dy;
    int ms;
    if (step != "drag" || !(words >> dx >> dy >> ms) || ms < 0) {
      g_pip_held = false;
      return false;
    }
    const int steps = std::max(1, ms * 60 / 1000);
    std::thread([=] {
      for (int at = 1; at <= steps + 1; at++) {
        usleep(1000000 / 60);
        CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, ^{
          if (at <= steps) {
            PostPip(pip, NSEventTypeLeftMouseDragged, x + dx * at / steps, y + dy * at / steps);
            return;
          }
          if (!Run("pip release " + std::to_string(x + dx) + " " + std::to_string(y + dy),
                   done)) {
            done();
          }
        });
        CFRunLoopWakeUp(CFRunLoopGetMain());
      }
    }).detach();
    return true;
  }
  if (action == "window") {
    size_t number;
    if (!(words >> number) || number == 0 || !host_browser_window(number - 1)) {
      return false;
    }
    std::string behind;
    if (words >> behind && behind != "behind") {
      return false;
    }
    g_driven = number - 1;
    fprintf(stderr, "browser: drive window %zu%s\n", number, behind.empty() ? "" : " behind");
    if (behind.empty()) {
      [(__bridge NSWindow*)host_browser_window(g_driven) makeKeyAndOrderFront:nil];
    }
    done();
    return true;
  }
  if (action == "minimize") {
    NSWindow* driven = (__bridge NSWindow*)host_browser_window(g_driven);
    if (driven.miniaturized) {
      [driven deminiaturize:nil];
    } else {
      [driven miniaturize:nil];
    }
    done();
    return true;
  }
  if (action == "active") {
    [NSNotificationCenter.defaultCenter
        postNotificationName:NSApplicationDidBecomeActiveNotification
                      object:NSApp];
    done();
    return true;
  }
  if (action == "yield") {
    pid_t pid;
    if (!(words >> pid)) {
      return false;
    }
    NSRunningApplication* to = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    if (!to) {
      for (NSRunningApplication* each in NSWorkspace.sharedWorkspace.runningApplications) {
        if (each.processIdentifier == pid) {
          to = each;
          fprintf(stderr, "browser: yield to %d found in the running apps alone\n", pid);
          break;
        }
      }
    }
    if (!to) {
      const bool up = kill(pid, 0) == 0 || errno == EPERM;
      fprintf(stderr,
              "browser: yield to %d refused: no app has that pid; the process %s, and macOS lists "
              "no app with it\n",
              pid, up ? "is up" : "isn't");
      return false;
    }
    if (@available(macOS 14, *)) {
      [NSApp yieldActivationToApplication:to];
      [to activateFromApplication:NSRunningApplication.currentApplication options:0];
    }
    fprintf(stderr, "browser: yielded to %d\n", pid);
    done();
    return true;
  }
  if (action == "hide") {
    if (NSApp.hidden) {
      [NSApp unhide:nil];
    } else {
      [NSApp hide:nil];
    }
    done();
    return true;
  }
  if (action == "display") {
    std::string what;
    unsigned width, height;
    if (!(words >> what)) {
      return false;
    }
    if (what == "add" && !g_display && words >> width >> height) {
      std::string main;
      words >> main;
      AddDisplay(width, height, main == "main", done);
      return true;
    }
    if (what == "remove" && g_display) {
      const unsigned id = g_display.displayID;
      g_display = nil;
      AwaitScreens(
          ^{
            return ScreenOf(id) == nil;
          },
          ^(bool removed) {
            fprintf(stderr, "browser: display %s\n", removed ? "removed" : "not removed");
            done();
          });
      return true;
    }
    return false;
  }
  if (action == "quit") {
    // Quit from the Dock, which asks nothing, for a run with no window to quit from.
    [NSApp terminate:nil];
    done();
    return true;
  }
  if (action == "reopen") {
    NSAppleEventDescriptor* reopen = [NSAppleEventDescriptor
        appleEventWithEventClass:kCoreEventClass
                         eventID:kAEReopenApplication
                targetDescriptor:NSAppleEventDescriptor.currentProcessDescriptor
                        returnID:kAutoGenerateReturnID
                   transactionID:kAnyTransactionID];
    NSError* error = nil;
    if (![reopen sendEventWithOptions:NSAppleEventSendNoReply timeout:5 error:&error]) {
      fprintf(stderr, "browser: reopen not sent: %s\n", error.localizedDescription.UTF8String);
    }
    done();
    return true;
  }
  if (!window) {
    return false;
  }
  if (action == "click") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    if (target != window) {
      const NSRect frame = target.frame;
      fprintf(stderr, "browser: drive click went to %s %ld at %.0f,%.0f %.0fx%.0f\n",
              NSStringFromClass([target class]).UTF8String, (long)target.windowNumber,
              frame.origin.x, frame.origin.y, frame.size.width, frame.size.height);
    } else {
      LogPassed(window, x, y);
    }
    Convert(window, target, &x, &y);
    ClickOrPress(target, x, y, Modifiers(words) | walk);
    done();
    return true;
  }
  if (action == "clickkey") {
    double x, y;
    if (!NSApp.keyWindow || !(words >> x >> y)) {
      return false;
    }
    ClickOrPress(NSApp.keyWindow, x, y, walk);
    done();
    return true;
  }
  if (action == "doubleclickkey") {
    double x, y;
    if (!NSApp.keyWindow || !(words >> x >> y)) {
      return false;
    }
    Click(NSApp.keyWindow, x, y, 1);
    Click(NSApp.keyWindow, x, y, 2);
    done();
    return true;
  }
  if (action == "rightclickkey") {
    double x, y;
    if (!NSApp.keyWindow || !(words >> x >> y)) {
      return false;
    }
    PostMouse(NSApp.keyWindow, NSEventTypeRightMouseDown, x, y, 1);
    PostMouse(NSApp.keyWindow, NSEventTypeRightMouseUp, x, y, 1);
    done();
    return true;
  }
  if (action == "rightclick") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    PostMouse(target, NSEventTypeRightMouseDown, x, y, 1);
    PostMouse(target, NSEventTypeRightMouseUp, x, y, 1);
    done();
    return true;
  }
  if (action == "sideclick") {
    double x, y;
    std::string way;
    if (!(words >> x >> y >> way) || (way != "back" && way != "forward")) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    const CGMouseButton button = static_cast<CGMouseButton>(way == "back" ? 3 : 4);
    PostMouse(target, NSEventTypeOtherMouseDown, x, y, 1, 0, button);
    PostMouse(target, NSEventTypeOtherMouseUp, x, y, 1, 0, button);
    done();
    return true;
  }
  if (action == "middleclick") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    PostMouse(target, NSEventTypeOtherMouseDown, x, y, 1);
    PostMouse(target, NSEventTypeOtherMouseUp, x, y, 1);
    done();
    return true;
  }
  if (action == "doubleclick") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    Click(target, x, y, 1);
    Click(target, x, y, 2);
    done();
    return true;
  }
  if (action == "dragkey") {
    double x, y, x2, y2;
    NSWindow* key = NSApp.keyWindow;
    if (!key || !(words >> x >> y >> x2 >> y2)) {
      return false;
    }
    PostMouse(key, NSEventTypeLeftMouseDown, x, y, 1);
    PostMouse(key, NSEventTypeLeftMouseDragged, (x + x2) / 2, (y + y2) / 2, 1);
    PostMouse(key, NSEventTypeLeftMouseDragged, x2, y2, 1);
    PostMouse(key, NSEventTypeLeftMouseUp, x2, y2, 1);
    done();
    return true;
  }
  if (action == "drag") {
    double x, y, x2, y2;
    if (!(words >> x >> y >> x2 >> y2)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    Convert(window, target, &x2, &y2);
    PostMouse(target, NSEventTypeLeftMouseDown, x, y, 1);
    PostMouse(target, NSEventTypeLeftMouseDragged, x2, y2, 1);
    PostMouse(target, NSEventTypeLeftMouseUp, x2, y2, 1);
    done();
    return true;
  }
  static NSWindow* pressed;
  if (action == "rightpress" || action == "rightdragto" || action == "rightrelease") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    if (action == "rightpress") {
      pressed = WindowAt(window, x, y);
    }
    NSWindow* target = pressed ?: window;
    Convert(window, target, &x, &y);
    NSEventType type = action == "rightpress"    ? NSEventTypeRightMouseDown
                       : action == "rightdragto" ? NSEventTypeRightMouseDragged
                                                 : NSEventTypeRightMouseUp;
    PostMouse(target, type, x, y, 1);
    if (action == "rightrelease") {
      pressed = nil;
    }
    done();
    return true;
  }
  if (action == "press" || action == "dragto" || action == "release") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    if (action == "press") {
      pressed = WindowAt(window, x, y);
    }
    NSWindow* target = pressed ?: window;
    Convert(window, target, &x, &y);
    NSEventType type = action == "press"    ? NSEventTypeLeftMouseDown
                       : action == "dragto" ? NSEventTypeLeftMouseDragged
                                            : NSEventTypeLeftMouseUp;
    PostMouse(target, type, x, y, 1, Modifiers(words));
    if (action == "release") {
      pressed = nil;
    }
    done();
    return true;
  }
  if (action == "move") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    MoveIn(target, x, y);
    done();
    return true;
  }
  if (action == "scroll" || action == "scrollkey") {
    double x, y, dy;
    int count;
    NSWindow* in = action == "scrollkey" ? (NSApp.keyWindow ?: g_asked_key) : window;
    if (!in || !(words >> x >> y >> dy >> count) || count < 1) {
      return false;
    }
    Scroll(in, x, y, dy, count, done);
    return true;
  }
  if (action == "swipe") {
    double x, y, dx, dy;
    int count, rest = 0;
    if (!(words >> x >> y >> dx >> dy >> count) || count < 1) {
      return false;
    }
    std::string finish;
    words >> rest >> finish;
    if (!finish.empty() && finish != "cancel") {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    Swipe(target, x, y, dx, dy, count, rest, finish == "cancel", done);
    return true;
  }
  if (action == "pageswipe") {
    double x, y;
    std::string way;
    if (!(words >> x >> y >> way) || (way != "back" && way != "forward")) {
      return false;
    }
    SwipeBetweenPages(window, NSMakePoint(x, NSHeight(window.frame) - y),
                      way == "back");
    done();
    return true;
  }
  if (action == "dragover" || action == "dragdrop") {
    double x, y;
    if (!(words >> x >> y)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    bool taken = DragOver(target, x, y, words);
    if (!g_drag) {
      return false;
    }
    if (action == "dragdrop") {
      id<NSDraggingDestination> view = g_drag_view;
      bool dropped = taken && [view respondsToSelector:@selector(performDragOperation:)] &&
                     [view performDragOperation:(id<NSDraggingInfo>)g_drag];
      if (dropped && [view respondsToSelector:@selector(concludeDragOperation:)]) {
        [view concludeDragOperation:(id<NSDraggingInfo>)g_drag];
      }
      fprintf(stderr, "browser: drag %s\n", dropped ? "dropped" : "refused");
      EndDrag();
    }
    done();
    return true;
  }
  if (action == "dragleave") {
    id<NSDraggingDestination> view = g_drag_view;
    if ([view respondsToSelector:@selector(draggingExited:)]) {
      [view draggingExited:(id<NSDraggingInfo>)g_drag];
    }
    EndDrag();
    done();
    return true;
  }
  if (action == "wheel") {
    double x, y, dx;
    if (!(words >> x >> y >> dx)) {
      return false;
    }
    NSWindow* target = WindowAt(window, x, y);
    Convert(window, target, &x, &y);
    CGEventRef event =
        CGEventCreateScrollWheelEvent2(nullptr, kCGScrollEventUnitLine, 2, 0, (int32_t)dx, 0);
    CGEventSetIntegerValueField(event, kWindowNumberField, target.windowNumber);
    CGEventSetWindowLocation(event, CGPointMake(x, y));
    [NSApp postEvent:[NSEvent eventWithCGEvent:event] atStart:NO];
    CFRelease(event);
    done();
    return true;
  }
  if (action == "resize") {
    double width, height;
    if (!(words >> width >> height)) {
      return false;
    }
    NSRect frame = window.frame;
    [window setFrame:NSMakeRect(NSMinX(frame), NSMaxY(frame) - height, width, height) display:YES];
    done();
    return true;
  }
  if (action == "fullscreen") {
    [window toggleFullScreen:nil];
    done();
    return true;
  }
  if (action == "place") {
    double x, y, width, height;
    if (!(words >> x >> y >> width >> height)) {
      return false;
    }
    const CGFloat top = NSHeight(NSScreen.screens.firstObject.frame);
    [window setFrame:NSMakeRect(x, top - y - height, width, height) display:YES];
    done();
    return true;
  }
  if (action == "screen") {
    double visible[4];
    if (host_screens(visible, 1) < 1) {
      return false;
    }
    fprintf(stderr, "browser: screen visible %.0f %.0f %.0f %.0f\n", visible[0], visible[1],
            visible[2], visible[3]);
    const CGFloat top = NSHeight(NSScreen.screens.firstObject.frame);
    const NSPoint middle =
        NSMakePoint(visible[0] + visible[2] / 2, top - visible[1] - visible[3] / 2);
    for (NSScreen* screen in NSScreen.screens) {
      const NSRect frame = screen.frame;
      if (NSPointInRect(middle, frame)) {
        fprintf(stderr, "browser: screen at %.0f %.0f %.0f %.0f\n", NSMinX(frame),
                top - NSMaxY(frame), NSWidth(frame), NSHeight(frame));
        done();
        return true;
      }
    }
    return false;
  }
  if (action == "order") {
    NSMutableString* order = [NSMutableString string];
    const CGFloat top = NSHeight(NSScreen.screens.firstObject.frame);
    const auto name_of = [](NSWindow* each) -> NSString* {
      for (size_t index = 0; index < 64; index++) {
        if ((__bridge void*)each == host_browser_window(index)) {
          return [NSString stringWithFormat:@"window %zu", index + 1];
        }
      }
      return nil;
    };
    for (NSWindow* each in NSApp.orderedWindows) {
      NSString* name = each.visible ? name_of(each) : nil;
      if (!name) {
        continue;
      }
      [order appendFormat:@" %@", name];
      const NSRect frame = each.frame;
      fprintf(stderr, "browser: frame %s %.0f %.0f %.0f %.0f\n", name.UTF8String, NSMinX(frame),
              top - NSMaxY(frame), NSWidth(frame), NSHeight(frame));
    }
    fprintf(stderr, "browser: order%s, key %s\n", order.UTF8String,
            (name_of(NSApp.keyWindow) ?: @"none").UTF8String);
    done();
    return true;
  }
  if (action == "desktop") {
    NSMutableString* shown = [NSMutableString string];
    for (size_t index = 0; index < 64; index++) {
      NSWindow* each = (__bridge NSWindow*)host_browser_window(index);
      if (each && each.visible && each.onActiveSpace) {
        [shown appendFormat:@" window %zu", index + 1];
      }
    }
    fprintf(stderr, "browser: desktop shown%s\n", shown.UTF8String);
    done();
    return true;
  }
  if (action == "cursor") {
    double x, y;
    std::string want;
    if (!(words >> x >> y)) {
      return false;
    }
    words >> want;
    if (x < 0) {
      x += NSWidth(window.contentView.frame);
    }
    AwaitCursor(window, x, y, want, 50, done);
    return true;
  }
  if (action == "layout") {
    Layout(window);
    done();
    return true;
  }
  if (action == "needsyou") {
    std::string agent;
    if (!(words >> agent)) {
      return false;
    }
    browser_drive_needs_you_clicked(agent.c_str());
    done();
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
    done();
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
    done();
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
    done();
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
    done();
    return true;
  }
  if (action == "agentrelease") {
    std::string agent;
    bc_id tab;
    if (!(words >> agent >> tab)) {
      return false;
    }
    const bool released = bc_agent_release_tab(agent.c_str(), tab);
    fprintf(stderr, "browser: agent %s released %llu: %d\n", agent.c_str(),
            (unsigned long long)tab, released);
    done();
    return true;
  }
  if (action == "agentdisconnect") {
    std::string agent;
    if (!(words >> agent)) {
      return false;
    }
    const size_t ended = bc_agent_disconnected(agent.c_str());
    fprintf(stderr, "browser: agent %s disconnected, %zu sessions ended\n", agent.c_str(), ended);
    done();
    return true;
  }
  if (action == "takeback") {
    bc_id tab;
    if (!(words >> tab)) {
      return false;
    }
    const bool took = bc_tab_take_back(tab);
    fprintf(stderr, "browser: took back %llu: %d\n", (unsigned long long)tab, took);
    done();
    return true;
  }
  if (action == "age") {
    double seconds;
    if (!(words >> seconds)) {
      return false;
    }
    bc_age_tabs_for_testing(seconds);
    done();
    return true;
  }
  if (action == "battery") {
    int percent;
    std::string power;
    if (!(words >> percent >> power) || (power != "plugged" && power != "unplugged")) {
      return false;
    }
    bc_battery_for_testing(percent, power == "plugged");
    done();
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
    done();
    return true;
  }
  if (action == "stack") {
    NSArray* windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
    const auto bounds = [](NSDictionary* info) {
      CGRect rect = CGRectNull;
      CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)info[(id)kCGWindowBounds],
                                             &rect);
      return rect;
    };
    CGRect over = CGRectNull;
    for (NSDictionary* info in windows) {
      if ([info[(id)kCGWindowNumber] integerValue] == window.windowNumber) {
        over = bounds(info);
      }
    }
    NSMutableArray<NSString*>* stack = [NSMutableArray array];
    for (NSDictionary* info in windows) {
      const NSInteger number = [info[(id)kCGWindowNumber] integerValue];
      if (number == window.windowNumber) {
        [stack addObject:@"driven"];
        break;
      }
      if ([info[(id)kCGWindowLayer] intValue] != 0 || [info[(id)kCGWindowAlpha] doubleValue] == 0 ||
          !CGRectIntersectsRect(bounds(info), over)) {
        continue;
      }
      if ([info[(id)kCGWindowOwnerPID] intValue] == getpid()) {
        [stack addObject:Describe([NSApp windowWithWindowNumber:number]
                                      ?: [NSString stringWithFormat:@"number %ld", (long)number])];
      } else {
        [stack addObject:[NSString stringWithFormat:@"other %@", info[(id)kCGWindowOwnerName]]];
      }
    }
    fprintf(stderr, "browser: stack %s\n", [stack componentsJoinedByString:@", "].UTF8String);
    done();
    return true;
  }
  if (action == "onscreen") {
    NSArray* windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
    NSMutableArray<NSString*>* shown = [NSMutableArray array];
    for (NSDictionary* info in windows) {
      if ([info[(id)kCGWindowOwnerPID] intValue] != getpid() ||
          [info[(id)kCGWindowAlpha] doubleValue] == 0) {
        continue;
      }
      CGRect rect = CGRectNull;
      CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)info[(id)kCGWindowBounds],
                                             &rect);
      [shown addObject:[NSString stringWithFormat:@"%.0fx%.0f", rect.size.width,
                                                  rect.size.height]];
    }
    fprintf(stderr, "browser: onscreen %s\n", [shown componentsJoinedByString:@" "].UTF8String);
    done();
    return true;
  }
  if (action == "levels") {
    NSArray<NSWindow*>* ordered = [window.childWindows
        sortedArrayUsingComparator:^NSComparisonResult(NSWindow* a, NSWindow* b) {
          return a.orderedIndex < b.orderedIndex   ? NSOrderedAscending
                 : a.orderedIndex > b.orderedIndex ? NSOrderedDescending
                                                   : NSOrderedSame;
        }];
    NSMutableArray<NSString*>* children = [NSMutableArray array];
    for (NSWindow* child in ordered) {
      [children addObject:[NSString stringWithFormat:@"%s %ld", object_getClassName(child),
                                                     (long)child.level]];
    }
    fprintf(stderr, "browser: levels window %ld, %s\n", (long)window.level,
            [children componentsJoinedByString:@", "].UTF8String);
    done();
    return true;
  }
  if (action == "alive") {
    std::string what;
    words >> what;
    if (what == "mark") {
      g_alive_marked = [NSHashTable weakObjectsHashTable];
      for (size_t index = 0; index < 64; index++) {
        if (NSWindow* each = (__bridge NSWindow*)host_browser_window(index)) {
          [g_alive_marked addObject:each];
        }
      }
      g_alive_marked_count = g_alive_marked.allObjects.count;
      fprintf(stderr, "browser: alive marked %lu\n", (unsigned long)g_alive_marked_count);
      done();
      return true;
    }
    if (!g_alive_marked || what.empty() || what.find_first_not_of("0123456789") != what.npos) {
      return false;
    }
    AwaitAlive(std::stoul(what), 100, done);
    return true;
  }
  if (action == "pagekey" && getenv("HEADLESS_STAGE_DISPLAY") && !NSApp.active &&
      !NSApp.keyWindow && window.visible) {
    std::string state;
    if (!(words >> state) || (state != "on" && state != "off")) {
      return false;
    }
    HostCheckStage(window);
    NSNotificationName name = state == "on" ? NSWindowDidBecomeKeyNotification
                                            : NSWindowDidResignKeyNotification;
    Method query = class_getInstanceMethod(window.class, @selector(isKeyWindow));
    IMP original = method_getImplementation(query);
    BOOL key = state == "on";
    IMP requested = imp_implementationWithBlock(^BOOL(NSWindow* candidate) {
      if (candidate == window) {
        return key;
      }
      return ((BOOL (*)(id, SEL))original)(candidate, @selector(isKeyWindow));
    });
    method_setImplementation(query, requested);
    [NSNotificationCenter.defaultCenter postNotificationName:name object:window];
    method_setImplementation(query, original);
    imp_removeBlock(requested);
    done();
    return true;
  }
  if (action == "menukeytransfer" && getenv("HEADLESS_STAGE_DISPLAY") && !NSApp.active) {
    NSWindow* owner = (__bridge NSWindow*)host_browser_window(g_driven);
    for (NSWindow* menu in NSApp.windows) {
      if (HostIsMenuWindow(menu) && menu.visible && menu.parentWindow && owner) {
        [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidResignKeyNotification
                                                          object:menu.parentWindow];
        done();
        return true;
      }
    }
    return false;
  }
  if (action == "menuback") {
    for (NSWindow* window in NSApp.windows) {
      if (HostIsMenuWindow(window) && !window.visible) {
        window.level = NSNormalWindowLevel + 1;
        [window orderFront:nil];
        fprintf(stderr, "browser: menu window ordered back in\n");
      }
    }
    done();
    return true;
  }
  if (action == "front") {
    fprintf(stderr, "browser: front %s, main %s, key %s, ax focused %s, ax main %s\n",
            Describe(FirstNormalWindow()).UTF8String, Describe(NSApp.mainWindow).UTF8String,
            Describe(NSApp.keyWindow).UTF8String,
            Describe(NSApp.accessibilityFocusedWindow).UTF8String,
            Describe(NSApp.accessibilityMainWindow).UTF8String);
    done();
    return true;
  }
  if (action == "title") {
    AwaitKeyTitle(@(line.substr(std::min(line.size(), action.size() + 1)).c_str()), 100, done);
    return true;
  }
  if (action == "savepanel") {
    AnswerSavePanel(@(line.substr(std::min(line.size(), action.size() + 1)).c_str()), 50, done);
    return true;
  }
  if (action == "savecancel") {
    AnswerSavePanel(nil, 50, done);
    return true;
  }
  if (action == "openpanel" || action == "opencancel") {
    g_open_panel_path = action == "opencancel"
                            ? @""
                            : @(line.substr(std::min(line.size(), action.size() + 1)).c_str());
    fprintf(stderr, "browser: open panel armed\n");
    done();
    return true;
  }
  if (action == "copyfile" && g_pasteboard) {
    std::string path;
    std::getline(words >> std::ws, path);
    NSString* file = @(path.c_str());
    if (!file.absolutePath) {
      return false;
    }
    [g_pasteboard clearContents];
    if (![g_pasteboard writeObjects:@[ [NSURL fileURLWithPath:file] ]]) {
      return false;
    }
    done();
    return true;
  }
  if (action == "pasteboard") {
    fprintf(stderr, "browser: pasteboard types %s\n",
            [g_pasteboard.types componentsJoinedByString:@" "].UTF8String ?: "");
    fprintf(stderr, "browser: pasteboard text %s\n",
            [g_pasteboard stringForType:NSPasteboardTypeString].UTF8String ?: "");
    done();
    return true;
  }
  if (action == "backdrop") {
    std::string grey;
    if (!(words >> grey)) {
      return false;
    }
    if (grey == "off") {
      [g_backdrop orderOut:nil];
    } else {
      if (!g_backdrop) {
        g_backdrop = [[NSWindow alloc] initWithContentRect:window.frame
                                                 styleMask:NSWindowStyleMaskBorderless
                                                   backing:NSBackingStoreBuffered
                                                     defer:NO];
        g_backdrop.releasedWhenClosed = NO;
        g_backdrop.hasShadow = NO;
        g_backdrop.contentView = [[DriveBackdropView alloc] initWithFrame:NSZeroRect];
      }
      DriveBackdropView* view = (DriveBackdropView*)g_backdrop.contentView;
      view.level = std::stoi(grey);
      NSRect screen = window.screen.frame;
      view.place = [NSString
          stringWithFormat:@"window at %.0f,%.0f %.0fx%.0f on %.0fx%.0f",
                           NSMinX(window.frame) - NSMinX(screen),
                           NSMaxY(screen) - NSMaxY(window.frame), NSWidth(window.frame),
                           NSHeight(window.frame), NSWidth(screen), NSHeight(screen)];
      view.needsDisplay = YES;
      [g_backdrop setFrame:NSInsetRect(window.frame, -100, -100) display:YES];
      [g_backdrop orderWindow:NSWindowBelow relativeTo:window.windowNumber];
    }
    done();
    return true;
  }
  if (action == "menu") {
    DrivenMenuFocus focus(window);
    NSString* title = @(line.substr(std::min(line.size(), action.size() + 1)).c_str());
    NSRange split = [title rangeOfString:@" › "];
    if (split.location != NSNotFound) {
      NSMenu* top = [NSApp.mainMenu itemWithTitle:[title substringToIndex:split.location]].submenu;
      if (top) {
        if (!ChooseMenuItem(top, [title substringFromIndex:NSMaxRange(split)])) {
          return false;
        }
        done();
        return true;
      }
    }
    for (NSMenuItem* top in NSApp.mainMenu.itemArray) {
      if (top.submenu && ChooseMenuItem(top.submenu, title)) {
        done();
        return true;
      }
    }
    return false;
  }
  if (action == "openmenu") {
    NSString* title = @(line.substr(std::min(line.size(), action.size() + 1)).c_str());
    NSMenu* menu = [NSApp.mainMenu itemWithTitle:title].submenu;
    if (!menu) {
      return false;
    }
    NSView* view = window.contentView;
    dispatch_async(dispatch_get_main_queue(), ^{
      [menu popUpMenuPositioningItem:nil
                          atLocation:NSMakePoint(40, NSHeight(view.bounds) - 40)
                              inView:view];
    });
    done();
    return true;
  }
  if (action == "dock") {
    NSString* title = @(line.substr(std::min(line.size(), action.size() + 1)).c_str());
    id<NSApplicationDelegate> delegate = NSApp.delegate;
    NSMenu* menu = [delegate respondsToSelector:@selector(applicationDockMenu:)]
                       ? [delegate applicationDockMenu:NSApp]
                       : nil;
    if (!menu) {
      return false;
    }
    if (title.length) {
      NSInteger index = [menu indexOfItemWithTitle:title];
      if (index < 0) {
        return false;
      }
      [menu performActionForItemAtIndex:index];
    } else {
      NSMutableArray<NSString*>* titles = [NSMutableArray array];
      for (NSMenuItem* item in menu.itemArray) {
        if (!item.separatorItem && !item.hidden) {
          [titles addObject:item.title];
        }
      }
      fprintf(stderr, "browser: dock menu %s\n", [titles componentsJoinedByString:@", "].UTF8String);
    }
    done();
    return true;
  }
  if (action == "statusitem") {
    NSStatusBarButton* button = HostLittleStatusButton();
    std::string what;
    words >> what;
    if (what == "click") {
      if (!button) {
        return false;
      }
      [button performClick:nil];
    } else if (what == "capture") {
      std::string path;
      std::getline(words >> std::ws, path);
      if (!button || path.empty()) {
        return false;
      }
      NSBitmapImageRep* picture = [button bitmapImageRepForCachingDisplayInRect:button.bounds];
      [button cacheDisplayInRect:button.bounds toBitmapImageRep:picture];
      NSData* png = [picture representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
      if (![png writeToFile:@(path.c_str()) atomically:YES]) {
        return false;
      }
      fprintf(stderr, "browser: status item captured %.0fx%.0f\n", button.bounds.size.width,
              button.bounds.size.height);
    } else {
      fprintf(stderr, "browser: status item %s\n", button ? "shown" : "none");
    }
    done();
    return true;
  }
  if (action == "menubar") {
    DrivenMenuFocus focus(window);
    NSString* title = @(line.substr(std::min(line.size(), action.size() + 1)).c_str());
    NSMenu* menu = [NSApp.mainMenu itemWithTitle:title].submenu;
    if (!menu) {
      return false;
    }
    NSMutableArray<NSString*>* titles = [NSMutableArray array];
    auto add = ^(NSMenuItem* item, NSString* name) {
      if (item.state == NSControlStateValueOn) {
        name = [name stringByAppendingString:@" (checked)"];
      }
      [titles addObject:item.enabled ? name : [name stringByAppendingString:@" (disabled)"]];
    };
    [menu update];
    NSMenuItem* services = [menu itemWithTitle:@"Services"];
    if (services) {
      fprintf(stderr, "browser: services attached %d hidden %d enabled %d available %d\n",
              services.submenu && services.submenu == NSApp.servicesMenu,
              services.hidden, services.enabled, NSApp.servicesMenu != nil);
    }
    for (NSMenuItem* item in menu.itemArray) {
      if (item.separatorItem || item.hidden) {
        continue;
      }
      if (!item.submenu || item == services || item.submenu == NSApp.servicesMenu) {
        add(item, item.title);
        continue;
      }
      [item.submenu update];
      for (NSMenuItem* inner in item.submenu.itemArray) {
        if (!inner.separatorItem && !inner.hidden) {
          add(inner, [NSString stringWithFormat:@"%@ › %@", item.title, inner.title]);
        }
      }
    }
    fprintf(stderr, "browser: menu bar %s: %s\n", title.UTF8String,
            [titles componentsJoinedByString:@", "].UTF8String);
    done();
    return true;
  }
  if (action == "choose") {
    std::string title = line.substr(std::min(line.size(), action.size() + 1));
    if (!host_menu_window_choose(title.c_str()) && !host_choose(title.c_str()) &&
        !ChooseTracked(@(title.c_str())) && !ChooseModal(@(title.c_str()))) {
      return false;
    }
    dispatch_async(dispatch_get_main_queue(), done);
    return true;
  }
  if (action == "makekey") {
    std::string name = line.substr(std::min(line.size(), action.size() + 1));
    if (!HostMakeOverlayKey(name.c_str())) {
      return false;
    }
    done();
    return true;
  }
  if (action == "dismiss") {
    if (!host_menu_window_dismiss()) {
      NSMenu* menu = g_tracked;
      if (!menu) {
        return false;
      }
      [menu cancelTracking];
    }
    dispatch_async(dispatch_get_main_queue(), done);
    return true;
  }
  if (action == "ime") {
    std::string state;
    words >> state;
    if (state != "on" && state != "off" && state != "ko") {
      return false;
    }
    HookIme();
    g_ime_on = state != "off";
    g_korean = state == "ko";
    g_composition = nil;
    g_first = g_vowel = g_last = nullptr;
    done();
    return true;
  }
  NSWindow* key_window = NSApp.keyWindow;
  if (!key_window && getenv("HEADLESS_STAGE_DISPLAY")) {
    NSWindow* requested = g_asked_key;
    if (requested.visible && requested.parentWindow == window) {
      key_window = requested;
    }
  }
  key_window = key_window ?: window;
  if (action == "resizekey") {
    double width, height;
    if (!(words >> width >> height)) {
      return false;
    }
    NSRect frame = key_window.frame;
    NSSize size = [key_window frameRectForContentRect:NSMakeRect(0, 0, width, height)].size;
    [key_window setFrame:NSMakeRect(NSMinX(frame), NSMaxY(frame) - size.height, size.width,
                                    size.height)
                 display:YES];
    done();
    return true;
  }
  if (action == "keydown" || action == "keyup") {
    std::string key, repeat;
    words >> key >> repeat;
    const NSEventType type = action == "keydown" ? NSEventTypeKeyDown : NSEventTypeKeyUp;
    if (!Key(key_window, key, Modifiers(words), {type}, repeat == "repeat")) {
      return false;
    }
    done();
    return true;
  }
  if (action == "key" || action == "flags") {
    std::string key;
    if (action == "key") {
      words >> key;
    }
    NSEventModifierFlags flags = Modifiers(words);
    g_walk_ctrl = action == "key" && (flags & NSEventModifierFlagControl) &&
                  (key == "tab" || g_walk_ctrl);
    if (action == "flags") {
      static NSEventModifierFlags held = 0;
      constexpr unsigned short kControl = 59;
      const std::pair<NSEventModifierFlags, unsigned short> keys[] = {
          {NSEventModifierFlagControl, kControl},
          {NSEventModifierFlagShift, 56},
          {NSEventModifierFlagOption, 58},
          {NSEventModifierFlagCommand, 55}};
      auto post = [&](unsigned short code) {
        [NSApp postEvent:[NSEvent keyEventWithType:NSEventTypeFlagsChanged
                                          location:NSZeroPoint
                                     modifierFlags:held
                                         timestamp:NSProcessInfo.processInfo.systemUptime
                                      windowNumber:key_window.windowNumber
                                           context:nil
                                        characters:@""
                       charactersIgnoringModifiers:@""
                                         isARepeat:NO
                                           keyCode:code]
                 atStart:NO];
      };
      if (held == flags) {
        post(kControl);
      }
      for (const auto& [modifier, code] : keys) {
        if ((held ^ flags) & modifier) {
          held ^= modifier;
          post(code);
        }
      }
    } else if (!Key(key_window, key, flags)) {
      return false;
    }
    done();
    return true;
  }
  if (action == "type") {
    std::string text = line.substr(std::min(line.size(), action.size() + 1));
    for (char character : text) {
      const bool capital = character >= 'A' && character <= 'Z';
      const std::string key(1, capital ? character - 'A' + 'a' : character);
      if (!Key(key_window, key, capital ? NSEventModifierFlagShift : 0)) {
        return false;
      }
    }
    done();
    return true;
  }
  if (action == "insert") {
    std::string text = line.substr(std::min(line.size(), action.size() + 1));
    id responder = key_window.firstResponder;
    if (![responder conformsToProtocol:@protocol(NSTextInputClient)]) {
      return false;
    }
    [(id<NSTextInputClient>)responder insertText:@(text.c_str())
                                replacementRange:NSMakeRange(NSNotFound, 0)];
    done();
    return true;
  }
  return false;
}

void PostDone(long number) {
  [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                      location:NSZeroPoint
                                 modifierFlags:0
                                     timestamp:0
                                  windowNumber:0
                                       context:nil
                                       subtype:kDoneSubtype
                                         data1:number
                                         data2:0]
           atStart:NO];
}

}

bool drive_view_shown(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  return window.visible && window.alphaValue > 0;
}

bool drive_view_key(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  NSWindow* key = NSApp.keyWindow ?: g_asked_key;
  return window && window == key && window.visible;
}

void drive_start(void) {
  NSEvent* (^report_done)(NSEvent*) = ^NSEvent*(NSEvent* event) {
    if (event.subtype != kDoneSubtype) {
      return event;
    }
    NSWindow* key = NSApp.keyWindow;
    NSResponder* focus = (key ?: MainWindow()).firstResponder;
    NSString* marked = @"none";
    if ([focus conformsToProtocol:@protocol(NSTextInputClient)]) {
      NSRange range = [(id<NSTextInputClient>)focus markedRange];
      if (range.location != NSNotFound) {
        marked = [NSString stringWithFormat:@"%lu,%lu", range.location, range.length];
      }
    }
    const char* key_name = key ? NSStringFromClass(key.class).UTF8String : "none";
    const char* focus_name = NSStringFromClass(focus.class).UTF8String;
    fprintf(stderr, "browser: drive %ld done, key %s, focus %s, active %d, marked %s\n",
            (long)event.data1, key_name, focus_name, NSApp.active, marked.UTF8String);
    StepEvent((long)event.data1, "step.done",
              {"key", key_name, "focus", focus_name, "active", NSApp.active ? "1" : "0", "marked",
               marked.UTF8String});
    return nil;
  };
  [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskApplicationDefined handler:report_done];
  [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskApplicationDefined
                                        handler:^NSEvent*(NSEvent* event) {
                                          if (event.subtype != kPipLetGoSubtype) {
                                            return event;
                                          }
                                          g_pip_held = false;
                                          return nil;
                                        }];
  g_make_key = method_setImplementation(
      class_getInstanceMethod(NSWindow.class, @selector(makeKeyWindow)), (IMP)MakeKey);
  g_make_key_front = method_setImplementation(
      class_getInstanceMethod(NSWindow.class, @selector(makeKeyAndOrderFront:)), (IMP)MakeKeyFront);
  g_mouse_location = (NSPoint(*)(id, SEL))method_setImplementation(
      class_getClassMethod(NSEvent.class, @selector(mouseLocation)), (IMP)MouseLocation);
  for (NSNotificationName name : {NSWindowDidMoveNotification, NSWindowDidResizeNotification}) {
    [NSNotificationCenter.defaultCenter addObserverForName:name
                                                    object:nil
                                                     queue:nil
                                                usingBlock:^(NSNotification* notification) {
                                                  if (g_pip && notification.object == g_pip) {
                                                    LogPip(g_pip);
                                                  }
                                                }];
  }
  for (NSNotificationName name :
       {NSWindowWillCloseNotification, NSWindowDidChangeOcclusionStateNotification}) {
    bool closing = [name isEqualToString:NSWindowWillCloseNotification];
    [NSNotificationCenter.defaultCenter
        addObserverForName:name
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification* notification) {
                  if (g_pip && notification.object == g_pip && (closing || !g_pip.visible)) {
                    g_pip = nil;
                    g_pip_held = false;
                    fprintf(stderr, "browser: pip gone\n");
                  }
                }];
  }
  method_setImplementation(class_getInstanceMethod(NSApplication.class,
                                                   @selector(orderFrontCharacterPalette:)),
                           (IMP)OrderFrontCharacterPalette);
  g_pasteboard = [NSPasteboard pasteboardWithUniqueName];
  method_setImplementation(class_getClassMethod(NSPasteboard.class, @selector(generalPasteboard)),
                           (IMP)GeneralPasteboard);
  g_pasteboard_with_name = method_setImplementation(
      class_getClassMethod(NSPasteboard.class, @selector(pasteboardWithName:)),
      (IMP)PasteboardWithName);
  g_save_panel_class = method_setImplementation(
      class_getClassMethod(NSSavePanel.class, @selector(savePanel)), (IMP)SavePanel);
  g_open_panel_class = method_setImplementation(
      class_getClassMethod(NSOpenPanel.class, @selector(openPanel)), (IMP)OpenPanel);
  [NSWorkspace.sharedWorkspace.notificationCenter
      addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                fprintf(stderr, "browser: desktop space changed\n");
              }];
  [NSWorkspace.sharedWorkspace.notificationCenter
      addObserverForName:NSWorkspaceDidActivateApplicationNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSRunningApplication* app = notification.userInfo[NSWorkspaceApplicationKey];
                if ([app isEqual:NSRunningApplication.currentApplication]) {
                  return;
                }
                NSMutableString* windows = [NSMutableString string];
                NSArray* list = CFBridgingRelease(CGWindowListCopyWindowInfo(
                    kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
                for (NSDictionary* info in list) {
                  if ([info[(id)kCGWindowOwnerPID] intValue] != app.processIdentifier) {
                    continue;
                  }
                  CGRect r;
                  CGRectMakeWithDictionaryRepresentation(
                      (__bridge CFDictionaryRef)info[(id)kCGWindowBounds], &r);
                  [windows appendFormat:@" %@:%.0fx%.0f", info[(id)kCGWindowLayer],
                                        r.size.width, r.size.height];
                }
                fprintf(stderr, "browser: app activated %s, windows%s\n",
                        app.bundleIdentifier ? app.bundleIdentifier.UTF8String : "unbundled",
                        windows.length ? windows.UTF8String : " none");
              }];
  for (NSNotificationName name :
       {NSWindowDidEnterFullScreenNotification, NSWindowDidExitFullScreenNotification}) {
    bool entered = [name isEqualToString:NSWindowDidEnterFullScreenNotification];
    [NSNotificationCenter.defaultCenter addObserverForName:name
                                                    object:nil
                                                     queue:nil
                                                usingBlock:^(NSNotification*) {
                                                  fprintf(stderr, "browser: window %s full screen\n",
                                                          entered ? "entered" : "left");
                                                  LogFullScreenStep(entered, "did", nil);
                                                  g_full_screen_window = nil;
                                                }];
  }
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSWindowDidChangeScreenNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSWindow* window = notification.object;
                if (window != (__bridge NSWindow*)host_browser_window(g_driven)) {
                  return;
                }
                const NSSize size = window.screen.frame.size;
                fprintf(stderr, "browser: window on screen %.0fx%.0f, full screen %d\n", size.width,
                        size.height, (window.styleMask & NSWindowStyleMaskFullScreen) != 0);
              }];
  for (NSNotificationName name :
       {NSWindowDidResignKeyNotification, NSWindowDidBecomeKeyNotification}) {
    const char* what =
        [name isEqualToString:NSWindowDidBecomeKeyNotification] ? "became" : "resigned";
    [NSNotificationCenter.defaultCenter
        addObserverForName:name
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification* notification) {
                  if (notification.object == (__bridge NSWindow*)host_browser_window(g_driven)) {
                    fprintf(stderr, "browser: window %s key\n", what);
                  }
                }];
  }
  for (NSNotificationName name :
       {NSWindowWillEnterFullScreenNotification, NSWindowWillExitFullScreenNotification}) {
    bool entering = [name isEqualToString:NSWindowWillEnterFullScreenNotification];
    [NSNotificationCenter.defaultCenter addObserverForName:name
                                                    object:nil
                                                     queue:nil
                                                usingBlock:^(NSNotification* notification) {
                                                  g_full_screen_window = notification.object;
                                                  LogFullScreenStep(entering, "will", nil);
                                                }];
  }
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSWindowDidResizeNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                if (notification.object == g_full_screen_window) {
                  NSWindow* window = notification.object;
                  LogFullScreenStep(g_full_screen_entering, "resized", window);
                }
              }];
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSMenuDidBeginTrackingNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSMenu* menu = notification.object;
                if (menu == NSApp.mainMenu) {
                  return;
                }
                g_tracked = menu;
                NSMutableArray<NSString*>* titles = [NSMutableArray array];
                for (NSMenuItem* item in menu.itemArray) {
                  if (!item.separatorItem && !item.hidden) {
                    [titles addObject:item.title];
                  }
                }
                fprintf(stderr, "browser: menu tracked %s\n",
                        [titles componentsJoinedByString:@", "].UTF8String);
              }];
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSWindowDidBecomeKeyNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSWindow* window = notification.object;
                if (window != NSApp.modalWindow) {
                  return;
                }
                NSMutableArray<NSView*>* views = [NSMutableArray array];
                ModalTexts(window.contentView, views);
                NSMutableArray<NSString*>* texts = [NSMutableArray array];
                for (NSView* view in views) {
                  NSString* text = [view isKindOfClass:NSButton.class]
                                       ? ((NSButton*)view).title
                                       : ((NSTextField*)view).stringValue;
                  if (text.length && !view.hidden) {
                    [texts addObject:text];
                  }
                }
                fprintf(stderr, "browser: modal shown %s\n",
                        [texts componentsJoinedByString:@", "].UTF8String);
              }];
  __block BOOL zoomed = NO;
  [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidResizeNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification* notification) {
                                                NSWindow* window = notification.object;
                                                if (window != MainWindow() ||
                                                    window.zoomed == zoomed) {
                                                  return;
                                                }
                                                zoomed = window.zoomed;
                                                fprintf(stderr, "browser: window zoomed %d\n",
                                                        zoomed);
                                              }];
  std::thread([] {
    long number = 0;
    auto command = [&number](std::string line) {
      line.erase(line.find_last_not_of("\r\n") + 1);
      long n = ++number;
      CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, ^{
        const bool input = line.starts_with("type ") || line.starts_with("insert ") ||
                           line.starts_with("ime ");
        const char* shown = input ? "(text input)" : line.c_str();
        fprintf(stderr, "browser: drive %ld: %s\n", n, shown);
        g_running = n;
        ui_drive_step(n);
        StepEvent(n, "step.begin", {"cmd", shown});
        if (!Run(line, ^{
              PostDone(n);
            })) {
          fprintf(stderr, "browser: drive %ld: can't do that\n", n);
          StepEvent(n, "step.refused");
          PostDone(n);
        }
      });
      CFRunLoopWakeUp(CFRunLoopGetMain());
    };
    std::string pending;
    char buffer[1024];
    for (;;) {
      ssize_t got = read(STDIN_FILENO, buffer, sizeof buffer);
      if (got < 0 && errno == EINTR) {
        continue;
      }
      if (got <= 0) {
        break;
      }
      pending.append(buffer, got);
      for (size_t end; (end = pending.find('\n')) != std::string::npos;) {
        command(pending.substr(0, end));
        pending.erase(0, end + 1);
      }
    }
    if (!pending.empty()) {
      command(pending);
    }
  }).detach();
}
