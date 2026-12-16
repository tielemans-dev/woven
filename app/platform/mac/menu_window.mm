#import <Cocoa/Cocoa.h>

#include <initializer_list>
#include <vector>

#include "menu_window.h"

bool HostStaged();
NSScreen* HostStageScreen();

void HostAddOver(NSWindow* parent, NSWindow* child);
void HostMakeOverlay(NSWindow* window);
NSView* HostRevealView(void* ui_view);

namespace {

NSWindow* g_window;
NSView* g_view;
NSVisualEffectView* g_glass;
bool (*g_pointer)(int, double, double);
void (*g_dismissed)(void);
bool (*g_undo)(void);
bool (*g_choose)(const char*);
bool g_shown;
NSRect g_frame;
NSWindow* g_browser_window;
NSWindow* g_parent;
__weak NSWindow* g_had_keyboard;
bool g_give_back;
unsigned g_showing;
NSInteger g_press_taken = -1;

enum Pointer { kMoved, kPressed, kRightPressed, kReleased, kScrolled };

NSPoint InView(NSView* view, double x, double y) {
  return NSMakePoint(x, view.flipped ? y : NSHeight(view.bounds) - y);
}

NSPoint ToScreen(NSView* view, double x, double y) {
  NSPoint in_window = [view convertPoint:InView(view, x, y) toView:nil];
  return [view.window convertPointToScreen:in_window];
}

NSPoint FromScreen(NSView* view, NSPoint screen) {
  NSPoint in_view = [view convertPoint:[view.window convertPointFromScreen:screen] fromView:nil];
  return NSMakePoint(in_view.x, view.flipped ? in_view.y : NSHeight(view.bounds) - in_view.y);
}

NSView* PlacedIn(void* ui_view, bool in_reveal) {
  NSView* ui = (__bridge NSView*)ui_view;
  NSView* reveal = in_reveal ? HostRevealView(ui_view) : nil;
  return reveal ?: ui.window.contentView;
}

void TakeOff() {
  for (NSWindow* window in NSApp.windows) {
    if ([window.childWindows containsObject:g_window]) {
      [window removeChildWindow:g_window];
    }
  }
  [g_window orderOut:nil];
  g_window.level = NSNormalWindowLevel;
  g_glass.hidden = YES;
}

void TakeOffIfBack(const char* when) {
  if (g_shown || !g_window.visible) {
    return;
  }
  fprintf(stderr, "browser: menu window back on screen %s, taken off\n", when);
  TakeOff();
}

void Dismiss(bool give_back) {
  if (!g_shown) {
    return;
  }
  g_give_back = g_give_back && give_back;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_dismissed) {
      g_dismissed();
    }
  });
}

NSEvent* Track(NSEvent* event) {
  if (!g_shown) {
    switch (event.type) {
      case NSEventTypeLeftMouseDown:
      case NSEventTypeRightMouseDown:
      case NSEventTypeOtherMouseDown:
        g_press_taken = -1;
        break;
      case NSEventTypeLeftMouseUp:
      case NSEventTypeRightMouseUp:
      case NSEventTypeOtherMouseUp:
        if (event.buttonNumber == g_press_taken) {
          g_press_taken = -1;
          return nil;
        }
        break;
      case NSEventTypeLeftMouseDragged:
      case NSEventTypeRightMouseDragged:
      case NSEventTypeOtherMouseDragged:
        if (event.buttonNumber == g_press_taken) {
          return nil;
        }
        break;
      default:
        break;
    }
    return event;
  }
  if (event.type == NSEventTypeKeyDown) {
    const NSEventModifierFlags flags = event.modifierFlags;
    if (flags & (NSEventModifierFlagCommand | NSEventModifierFlagControl)) {
      const NSEventModifierFlags held = flags & NSEventModifierFlagDeviceIndependentFlagsMask;
      if (held == NSEventModifierFlagCommand && [event.charactersIgnoringModifiers isEqual:@"z"] &&
          g_undo && g_undo()) {
        return nil;
      }
      Dismiss(true);
      // Start closing the popup before dispatching the shortcut.
      // An unmatched key must never be typed into the underlying page.
      dispatch_async(dispatch_get_main_queue(), ^{
        [NSApp.mainMenu performKeyEquivalent:event];
      });
      return nil;
    }
    return event;
  }
  int kind;
  switch (event.type) {
    case NSEventTypeMouseMoved:
    case NSEventTypeLeftMouseDragged:
    case NSEventTypeRightMouseDragged:
    case NSEventTypeOtherMouseDragged:
      kind = kMoved;
      break;
    case NSEventTypeRightMouseDown:
      kind = kRightPressed;
      break;
    case NSEventTypeLeftMouseDown:
    case NSEventTypeOtherMouseDown:
      kind = kPressed;
      break;
    case NSEventTypeLeftMouseUp:
    case NSEventTypeRightMouseUp:
    case NSEventTypeOtherMouseUp:
      kind = kReleased;
      break;
    default:
      kind = kScrolled;
      break;
  }
  NSPoint at = event.locationInWindow;
  if (event.window) {
    at = [event.window convertPointToScreen:at];
  }
  const bool taken = g_pointer(kind, at.x - NSMinX(g_frame), NSMaxY(g_frame) - at.y);
  if (kind == kPressed || kind == kRightPressed) {
    g_press_taken = taken ? event.buttonNumber : -1;
  } else if (kind == kReleased && event.buttonNumber == g_press_taken) {
    g_press_taken = -1;
    return nil;
  }
  return taken ? nil : event;
}

}

bool HostIsMenuWindow(NSWindow* window) {
  return window && window == g_window;
}

void host_menu_window_on_undo(bool (*undo)(void)) {
  g_undo = undo;
}

void host_add_menu_window(void* view,
                          bool (*pointer)(int kind, double x, double y),
                          void (*dismissed)(void),
                          bool (*choose)(const char* title)) {
  g_view = (__bridge NSView*)view;
  g_window = g_view.window;
  g_pointer = pointer;
  g_dismissed = dismissed;
  g_choose = choose;
  HostMakeOverlay(g_window);
  g_window.styleMask = NSWindowStyleMaskBorderless;
  g_window.hasShadow = NO;
  g_glass = [[NSVisualEffectView alloc] initWithFrame:g_view.frame];
  g_glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  g_glass.blendingMode = NSVisualEffectBlendingModeBehindWindow;
  g_glass.material = NSVisualEffectMaterialHUDWindow;
  g_glass.state = NSVisualEffectStateActive;
  g_glass.hidden = YES;
  [g_view.superview addSubview:g_glass positioned:NSWindowBelow relativeTo:g_view];
  constexpr NSEventMask kEvents =
      NSEventMaskMouseMoved | NSEventMaskLeftMouseDragged | NSEventMaskRightMouseDragged |
      NSEventMaskOtherMouseDragged | NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
      NSEventMaskOtherMouseDown | NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp |
      NSEventMaskOtherMouseUp | NSEventMaskScrollWheel | NSEventMaskKeyDown;
  [NSEvent addLocalMonitorForEventsMatchingMask:kEvents handler:^NSEvent*(NSEvent* event) {
    return Track(event);
  }];
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:NSWindowDidChangeOcclusionStateNotification
                      object:g_window
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    TakeOffIfBack("while hidden");
                  }];
  [center addObserverForName:NSApplicationDidResignActiveNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification*) {
                    Dismiss(false);
                  }];
  [center addObserverForName:NSWindowDidBecomeKeyNotification
                      object:nil
                       queue:nil
                  usingBlock:^(NSNotification* notification) {
                    NSWindow* window = notification.object;
                    if (!g_shown || window == g_window) {
                      return;
                    }
                    const bool tab_dialog =
                        window.parentWindow == g_browser_window &&
                        [window isKindOfClass:NSClassFromString(@"NativeWidgetMacNSWindow")];
                    if (window == g_browser_window || window == g_parent || tab_dialog) {
                      [g_window makeKeyWindow];
                    } else {
                      Dismiss(false);
                    }
                  }];
  for (NSNotificationName name : {NSWindowWillStartLiveResizeNotification,
                                  NSWindowDidResizeNotification, NSWindowDidMoveNotification,
                                  NSWindowWillEnterFullScreenNotification,
                                  NSWindowWillExitFullScreenNotification,
                                  NSWindowWillCloseNotification,
                                  NSWindowDidMiniaturizeNotification}) {
    [center addObserverForName:name
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification* notification) {
                      if (g_shown && notification.object == g_browser_window) {
                        Dismiss(name != NSWindowWillCloseNotification);
                      }
                    }];
  }
}

void host_show_menu_window(void* ui_view,
                           bool in_reveal,
                           double left,
                           double top,
                           double width,
                           double height) {
  NSView* in = PlacedIn(ui_view, in_reveal);
  if (!g_window || !in.window) {
    return;
  }
  if (!g_shown) {
    NSWindow* key = NSApp.keyWindow;
    g_had_keyboard = key == g_window ? nil : key;
    g_give_back = true;
  }
  g_shown = true;
  g_parent = in.window;
  g_browser_window = ((__bridge NSView*)ui_view).window;
  const NSPoint origin = ToScreen(in, left, top);
  const NSRect frame = NSMakeRect(origin.x, origin.y - height, width, height);
  g_frame = frame;
  NSEvent* press = NSApp.currentEvent;
  const unsigned showing = ++g_showing;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (showing != g_showing) {
      return;
    }
    [g_window setFrame:frame display:NO];
    [g_view.layer setNeedsDisplay];
    [g_view.layer displayIfNeeded];
    const bool attaching = g_window.parentWindow != g_parent;
    if (attaching) {
      [g_window.parentWindow removeChildWindow:g_window];
      HostAddOver(g_parent, g_window);
      if (g_window.level < g_parent.level) {
        g_window.level = g_parent.level;
      }
    }
    // The last layout of a closing picker can arrive after a shortcut has
    // opened One Field. Repositioning must not take its keyboard back.
    if (attaching || !g_window.visible) {
      [g_window makeKeyAndOrderFront:nil];
    }
    fprintf(stderr, "browser: menu window at %.0f,%.0f %.0fx%.0f\n", left, top, width, height);
    if (press) {
      const double ms = (NSProcessInfo.processInfo.systemUptime - press.timestamp) * 1000;
      fprintf(stderr, "browser: menu window shown %.1f ms after the press\n", ms);
    }
  });
}

void host_set_menu_glass(const double* panels, size_t count, bool light) {
  if (!g_glass) {
    return;
  }
  struct Panel {
    NSRect rect;
    double radius;
  };
  std::vector<Panel> shapes;
  for (size_t index = 0; index < count; index++) {
    const double* at = &panels[5 * index];
    shapes.push_back({NSMakeRect(at[0], at[1], at[2], at[3]), at[4]});
  }
  NSImage* mask = [NSImage imageWithSize:g_frame.size
                                 flipped:YES
                          drawingHandler:^BOOL(NSRect) {
                            [NSColor.blackColor setFill];
                            for (const Panel& panel : shapes) {
                              [[NSBezierPath bezierPathWithRoundedRect:panel.rect
                                                               xRadius:panel.radius
                                                               yRadius:panel.radius] fill];
                            }
                            return YES;
                          }];
  mask.resizingMode = NSImageResizingModeStretch;
  g_glass.maskImage = mask;
  g_glass.appearance =
      [NSAppearance appearanceNamed:light ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua];
  g_glass.hidden = count == 0;
}

void host_hide_menu_window(void) {
  if (!g_shown) {
    return;
  }
  g_shown = false;
  ++g_showing;
  TakeOff();
  dispatch_async(dispatch_get_main_queue(), ^{
    TakeOffIfBack("after its hide");
  });
  NSWindow* back = g_had_keyboard.visible ? g_had_keyboard : g_browser_window;
  g_had_keyboard = nil;
  if (g_give_back && NSApp.active && back.visible) {
    [back makeKeyWindow];
  }
  fprintf(stderr, "browser: menu window hidden\n");
}

void host_menu_area(void* ui_view, bool in_reveal, double* area) {
  NSView* in = PlacedIn(ui_view, in_reveal);
  NSScreen* screen = in.window.screen ?: (HostStaged() ? HostStageScreen() : NSScreen.mainScreen);
  const NSRect visible = screen.visibleFrame;
  const NSPoint top_left = FromScreen(in, NSMakePoint(NSMinX(visible), NSMaxY(visible)));
  const NSPoint bottom_right = FromScreen(in, NSMakePoint(NSMaxX(visible), NSMinY(visible)));
  area[0] = top_left.x;
  area[1] = top_left.y;
  area[2] = bottom_right.x;
  area[3] = bottom_right.y;
}

bool host_menu_window_choose(const char* title) {
  return g_shown && g_choose && g_choose(title);
}

bool host_menu_window_dismiss(void) {
  if (!g_shown || !g_dismissed) {
    return false;
  }
  g_dismissed();
  return true;
}
