#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>

#include "../glass.h"
#include "browser_core.h"

void HostAddOver(NSWindow*, NSWindow*);
void HostMakeOverlay(NSWindow*);
bool HostStaged();

extern "C" {
void* rune_create(void*, const void*, bool, float, float, float);
void rune_drop(void*);
double rune_frame(void*, uint64_t*, float*, bool*);
float rune_height(void*);
void rune_resize(void*, float, float, float);
void rune_prepare(void*, bool, bc_id);
void rune_pointer(void*, bool, float, float);
void rune_text(void*, const char*, bool, size_t, size_t);
void rune_key(void*, uint16_t);
bool rune_pressed(void*);
bool rune_update(void*, const void*);
void rune_caret(void*, float*);
void rune_submit(void*);
void rune_dismiss(void*);
void rune_state(void*);
}

@interface RunePanel : NSPanel
@property BOOL takesKeyboard;
@end
@implementation RunePanel
- (BOOL)canBecomeKeyWindow {
  return self.takesKeyboard;
}
@end

@interface RuneView : NSView <NSTextInputClient>
@property void* surface;
@property CADisplayLink* link;
@property NSTimer* timer;
@property NSString* marked;
@property NSRange selection;
@property NSUInteger draws;
@property double opened;
@property BOOL field;
@property BOOL dark;
- (void)drawFrame;
- (void)visibility:(NSNotification*)note;
- (void)hide;
@end

static __weak NSWindow* parent;
static bc_id browser;
static RuneView *rail, *field;
static RunePanel *railPanel, *fieldPanel;
static id monitor, resize, closing;

static void Place() {
  const NSRect frame = parent.frame;
  [railPanel setFrameOrigin:NSMakePoint(NSMinX(frame) + 60,
                                        NSMaxY(frame) - 62 - railPanel.frame.size.height)];
  const CGFloat x =
      MAX(NSMaxX(railPanel.frame) + 16, round(NSMidX(frame) - fieldPanel.frame.size.width / 2));
  [fieldPanel setFrameOrigin:NSMakePoint(MIN(x, NSMaxX(frame) - fieldPanel.frame.size.width - 12),
                                         NSMaxY(frame) - 94 - fieldPanel.frame.size.height)];
}

static void Show(RuneView* view, bool find) {
  const double start = CACurrentMediaTime();
  NSWindow* panel = view.window;
  view.marked = nil;
  if (view.field)
    view.opened = start;
  rune_prepare(view.surface, find, bc_window_selected(browser));
  const double prepared = CACurrentMediaTime();
  [view drawFrame];
  const double drawn = CACurrentMediaTime();
  double attached = drawn;
  if (!panel.visible) {
    HostAddOver(parent, panel);
    attached = CACurrentMediaTime();
    [panel orderFront:nil];
  }
  const double ordered = CACurrentMediaTime();
  if (view.field) {
    [view visibility:nil];
    [panel makeKeyWindow];
    const double keyed = CACurrentMediaTime();
    [panel makeFirstResponder:view];
    const double focused = CACurrentMediaTime();
    fprintf(stderr,
            "rune: field phases ms prepare %.3f draw %.3f attach %.3f order %.3f key %.3f "
            "responder %.3f total %.3f\n",
            (prepared - start) * 1000, (drawn - prepared) * 1000, (attached - drawn) * 1000,
            (ordered - attached) * 1000, (keyed - ordered) * 1000, (focused - keyed) * 1000,
            (focused - start) * 1000);
  } else {
    fprintf(stderr, "rune: rail shown %.3f ms\n", 1000 * (CACurrentMediaTime() - start));
  }
}

static void Dismiss() {
  if (!fieldPanel.visible)
    return;
  [field hide];
  [parent makeKeyWindow];
  rune_dismiss(field.surface);
}

// A background Rune task can finish after teardown. Resolve the panel on the main queue.
extern "C" void rune_wake(bool for_field) {
  dispatch_async(dispatch_get_main_queue(), ^{
    RuneView* view = for_field ? field : rail;
    if (view.window.visible)
      view.link.paused = NO;
  });
}

@implementation RuneView
- (BOOL)isFlipped {
  return YES;
}
- (BOOL)acceptsFirstResponder {
  return self.field;
}
- (BOOL)acceptsFirstMouse:(NSEvent*)event {
  return YES;
}
- (void)dealloc {
  if (_surface)
    rune_drop(_surface);
}
- (void)visibility:(NSNotification*)note {
  if (_opened && (self.window.occlusionState & NSWindowOcclusionStateVisible)) {
    fprintf(stderr, "rune: field visible %.3f ms\n", 1000 * (CACurrentMediaTime() - _opened));
    _opened = 0;
  }
}
- (void)hide {
  _opened = 0;
  [_timer invalidate];
  _timer = nil;
  _link.paused = YES;
  if (self.window.parentWindow)
    [parent removeChildWindow:self.window];
  [self.window orderOut:nil];
}
- (void)tick:(CADisplayLink*)sender {
  if (self.window.visible)
    [self drawFrame];
  else
    sender.paused = YES;
}
- (void)drawFrame {
  [_timer invalidate];
  _timer = nil;
  uint64_t cpu = 0;
  float y;
  bool drew;
  double next = rune_frame(_surface, &cpu, &y, &drew);
  // A queued edit can change the number of matches during the frame.
  const CGFloat height = rune_height(_surface);
  if (self.bounds.size.height != height) {
    const CGFloat width = self.bounds.size.width;
    [self.window setContentSize:NSMakeSize(width, height)];
    Place();
    host_set_glass((__bridge void*)self, 0, 0, width, height, 18, 1, !_dark);
    rune_resize(_surface, width, height, self.layer.contentsScale);
    next = rune_frame(_surface, &cpu, &y, &drew);
  }
  if (drew)
    ++_draws;
  fprintf(stderr, "rune: frame %s %lu cpu_us %llu next %.4f y %.2f\n", _field ? "field" : "rail",
          _draws, cpu, next, y);
  _link.paused = next != 0;
  if (next > 0) {
    __weak RuneView* weak = self;
    _timer = [NSTimer scheduledTimerWithTimeInterval:next
                                             repeats:NO
                                               block:^(NSTimer*) {
                                                 if (weak.window.visible)
                                                   [weak drawFrame];
                                               }];
  }
}
- (void)pointer:(NSEvent*)event down:(BOOL)down {
  const NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
  rune_pointer(_surface, down, p.x, p.y);
  [self drawFrame];
  if (rune_pressed(_surface))
    Show(field, false);
}
- (void)mouseDown:(NSEvent*)event {
  [self pointer:event down:YES];
}
- (void)mouseUp:(NSEvent*)event {
  [self pointer:event down:NO];
}
- (void)keyDown:(NSEvent*)event {
  if (![self.inputContext handleEvent:event])
    [self interpretKeyEvents:@[ event ]];
}
- (void)doCommandBySelector:(SEL)action {
  if (action == @selector(insertNewline:))
    rune_submit(_surface);
  else if (action == @selector(cancelOperation:))
    Dismiss();
  else {
    rune_key(_surface, NSApp.currentEvent.keyCode);
    [self drawFrame];
  }
}
- (BOOL)hasMarkedText {
  return _marked.length > 0;
}
- (NSRange)markedRange {
  return self.hasMarkedText ? NSMakeRange(0, _marked.length) : NSMakeRange(NSNotFound, 0);
}
- (NSRange)selectedRange {
  return _selection;
}
- (NSArray*)validAttributesForMarkedText {
  return @[];
}
- (void)setMarkedText:(id)value selectedRange:(NSRange)range replacementRange:(NSRange)replacement {
  _marked = [value isKindOfClass:NSAttributedString.class] ? [value string] : value;
  _selection = NSIntersectionRange(range, NSMakeRange(0, _marked.length));
  auto bytes = [&](NSUInteger end) {
    return [[_marked substringToIndex:end] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
  };
  rune_text(_surface, _marked.UTF8String, true, bytes(_selection.location),
            bytes(NSMaxRange(_selection)));
  [self drawFrame];
}
- (void)unmarkText {
  if (self.hasMarkedText)
    [self insertText:_marked replacementRange:NSMakeRange(NSNotFound, 0)];
}
- (void)insertText:(id)value replacementRange:(NSRange)replacement {
  NSString* text = [value isKindOfClass:NSAttributedString.class] ? [value string] : value;
  _marked = nil;
  rune_text(_surface, text.UTF8String, false, 0, 0);
  [self drawFrame];
}
- (NSAttributedString*)attributedSubstringForProposedRange:(NSRange)range
                                               actualRange:(NSRangePointer)actual {
  return nil;
}
- (NSUInteger)characterIndexForPoint:(NSPoint)point {
  return NSNotFound;
}
- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(NSRangePointer)actual {
  float r[4];
  rune_caret(_surface, r);
  NSRect rect = NSMakeRect(r[0], r[1], r[2], r[3]);
  return [self.window convertRectToScreen:[self convertRect:rect toView:nil]];
}
@end

static RuneView* Create(NSPanel* panel, const void* init, bool is_field, bool dark) {
  HostMakeOverlay(panel);
  panel.opaque = NO;
  panel.backgroundColor = NSColor.clearColor;
  panel.hasShadow = YES;
  RuneView* view = [[RuneView alloc] initWithFrame:panel.contentView.bounds];
  view.field = is_field;
  view.dark = dark;
  view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  CAMetalLayer* layer = [CAMetalLayer layer];
  layer.opaque = NO;
  layer.contentsScale = parent.backingScaleFactor;
  view.layer = layer;
  view.wantsLayer = YES;
  [panel.contentView addSubview:view];
  [NSNotificationCenter.defaultCenter addObserver:view
                                         selector:@selector(visibility:)
                                             name:NSWindowDidChangeOcclusionStateNotification
                                           object:panel];
  const NSSize size = view.bounds.size;
  host_set_glass((__bridge void*)view, 0, 0, size.width, size.height, 18, 1, !dark);
  view.surface = rune_create((__bridge void*)layer, init, is_field, size.width, size.height,
                             layer.contentsScale);
  if (!view.surface)
    return nil;
  view.link = [view displayLinkWithTarget:view selector:@selector(tick:)];
  view.link.paused = YES;
  [view.link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
  return view;
}

static void Stop() {
  [rail hide];
  [field hide];
  [rail.link invalidate];
  [field.link invalidate];
  if (monitor)
    [NSEvent removeMonitor:monitor];
  if (resize)
    [NSNotificationCenter.defaultCenter removeObserver:resize];
  if (closing)
    [NSNotificationCenter.defaultCenter removeObserver:closing];
  monitor = resize = closing = nil;
  rail = field = nil;
  railPanel = fieldPanel = nil;
  parent = nil;
}

extern "C" void rune_sync(const void* snapshot) {
  if (!rail)
    return;
  if (rune_update(rail.surface, snapshot))
    [rail drawFrame];
  if (rune_update(field.surface, snapshot) && fieldPanel.visible)
    [field drawFrame];
}

extern "C" void rune_close_field() {
  if (fieldPanel.visible)
    [field hide];
  if (parent && !parent.keyWindow)
    [parent makeKeyWindow];
}

extern "C" bool rune_panels(void* view, const char* command, const void* init, bool dark) {
  if (!HostStaged())
    return false;
  if (!strcmp(command, "off")) {
    Dismiss();
    Stop();
    return true;
  }
  if (!strcmp(command, "state") && rail) {
    fprintf(stderr, "rune: rail %d field %d key %d selected %llu frames %lu %lu\n",
            railPanel.visible, fieldPanel.visible, fieldPanel.keyWindow,
            bc_window_selected(browser), rail.draws, field.draws);
    rune_state(rail.surface);
    rune_state(field.surface);
    return true;
  }
  if (strcmp(command, "on") || bc_windows(&browser, 1) != 1)
    return false;
  Stop();
  parent = ((__bridge NSView*)view).window;
  if (!parent)
    return false;
  auto panel = [](CGFloat width, CGFloat height) {
    return [[RunePanel alloc]
        initWithContentRect:NSMakeRect(0, 0, width, height)
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                    backing:NSBackingStoreBuffered
                      defer:NO];
  };
  railPanel = panel(216, 196);
  fieldPanel = panel(458, 144);
  // A click on the rail must not start a second key-window transition under One Field.
  fieldPanel.takesKeyboard = YES;
  Place();
  rail = Create(railPanel, init, false, dark);
  field = Create(fieldPanel, init, true, dark);
  if (!rail || !field) {
    Stop();
    return false;
  }
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  resize = [center addObserverForName:NSWindowDidResizeNotification
                               object:parent
                                queue:nil
                           usingBlock:^(NSNotification*) {
                             Place();
                           }];
  closing = [center addObserverForName:NSWindowWillCloseNotification
                                object:parent
                                 queue:nil
                            usingBlock:^(NSNotification*) {
                              Stop();
                            }];
  const auto mask = NSEventMaskKeyDown | NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown;
  monitor = [NSEvent
      addLocalMonitorForEventsMatchingMask:mask
                                   handler:^NSEvent*(NSEvent* event) {
                                     if (event.type != NSEventTypeKeyDown) {
                                       if (event.window != fieldPanel)
                                         Dismiss();
                                       return event;
                                     }
                                     if (event.window != parent && event.window != railPanel &&
                                         event.window != fieldPanel)
                                       return event;
                                     if (fieldPanel.visible && field.hasMarkedText)
                                       return event;
                                     if ((event.modifierFlags &
                                          NSEventModifierFlagDeviceIndependentFlagsMask) ==
                                             NSEventModifierFlagCommand &&
                                         (event.keyCode == 17 || event.keyCode == 3)) {
                                       Show(field, event.keyCode == 3);
                                       return nil;
                                     }
                                     if (fieldPanel.visible && event.keyCode == 53) {
                                       Dismiss();
                                       return nil;
                                     }
                                     return event;
                                   }];
  Show(rail, false);
  return true;
}
