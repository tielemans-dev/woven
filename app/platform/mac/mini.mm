#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>

#include <initializer_list>

#include "../host.h"

namespace {

// Register one named shortcut with the system. Never monitor global input.
EventHotKeyRef key = nullptr;
EventHandlerRef handler = nullptr;
constexpr OSType signature = 0x57764d69;  // WvMi
uint8_t current = 0;
void (*open_mini)(void) = nullptr;
NSRunningApplication* previous = nil;

bool IsCheck() {
  return getenv("HEADLESS_STAGE_DISPLAY") || getenv("BROWSER_DRIVE") || getenv("BROWSER_CHECK");
}

OSStatus Pressed(EventHandlerCallRef, EventRef event, void*) {
  EventHotKeyID id = {};
  if (!open_mini || IsCheck() ||
      GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, nullptr, sizeof(id),
                        nullptr, &id) != noErr ||
      id.signature != signature || id.id != current) {
    return eventNotHandledErr;
  }
  NSRunningApplication* front = NSWorkspace.sharedWorkspace.frontmostApplication;
  if (front && front.processIdentifier != NSProcessInfo.processInfo.processIdentifier) {
    previous = front;
  }
  open_mini();
  return noErr;
}

}  // namespace

bool host_mini_key(uint8_t kind, void (*show)(void)) {
  if (IsCheck() || kind > 3) {
    return kind == 0;
  }
  if (current == kind) {
    return true;
  }
  EventHotKeyRef next = nullptr;
  if (kind) {
    if (!handler) {
      const EventTypeSpec pressed = {kEventClassKeyboard, kEventHotKeyPressed};
      if (InstallApplicationEventHandler(Pressed, 1, &pressed, nullptr, &handler) != noErr) {
        return false;
      }
    }
    const UInt32 modifiers = optionKey | (kind == 2 ? controlKey : kind == 3 ? shiftKey : 0);
    if (RegisterEventHotKey(kVK_Space, modifiers, {signature, kind}, GetApplicationEventTarget(), 0,
                            &next) != noErr) {
      return false;
    }
  }
  if (key && UnregisterEventHotKey(key) != noErr) {
    if (next) {
      UnregisterEventHotKey(next);
    }
    return false;
  }
  key = next;
  current = kind;
  open_mini = kind ? show : nullptr;
  return true;
}

void host_mini_show(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  for (NSWindowButton button : {NSWindowCloseButton, NSWindowMiniaturizeButton,
                                NSWindowZoomButton}) {
    [window standardWindowButton:button].hidden = YES;
  }
  window.level = NSFloatingWindowLevel;
  window.excludedFromWindowsMenu = YES;
  if ([window isKindOfClass:NSPanel.class]) {
    ((NSPanel*)window).hidesOnDeactivate = NO;
  }
  if (!IsCheck()) {
    window.collectionBehavior =
        NSWindowCollectionBehaviorMoveToActiveSpace | NSWindowCollectionBehaviorFullScreenAuxiliary;
    [NSApp activate];
  }
  [window makeKeyAndOrderFront:nil];
  if (getenv("HEADLESS_STAGE_DISPLAY")) {
    [window orderFrontRegardless];
  }
}

void host_mini_return(void) {
  NSRunningApplication* target = previous;
  previous = nil;
  if (!IsCheck() && NSApp.isActive && target && !target.terminated) {
    [target activateWithOptions:0];
  }
}
