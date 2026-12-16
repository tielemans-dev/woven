#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>

#include "glass.h"

namespace {

char g_glass_key;

struct Shape {
  NSRect plate;
  double radius;
  NSSize size;
};
char g_shape_key;

struct Look {
  double opacity;
  bool light;
};
char g_look_key;

bool SameShape(const Shape& a, const Shape& b) {
  return NSEqualRects(a.plate, b.plate) && a.radius == b.radius && NSEqualSizes(a.size, b.size);
}

}

bool host_set_glass(void* ui_view,
                    double left,
                    double top,
                    double width,
                    double height,
                    double radius,
                    double opacity,
                    bool light) {
  NSView* view = (__bridge NSView*)ui_view;
  NSView* holder = view.superview;
  const NSSize size = view.bounds.size;
  if (!holder || size.width <= 0 || size.height <= 0) {
    return false;
  }
  NSVisualEffectView* glass = objc_getAssociatedObject(view, &g_glass_key);
  if (!glass) {
    glass = [[NSVisualEffectView alloc] initWithFrame:view.frame];
    glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    glass.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    glass.material = NSVisualEffectMaterialHUDWindow;
    glass.state = NSVisualEffectStateActive;
    [holder addSubview:glass positioned:NSWindowBelow relativeTo:view];
    objc_setAssociatedObject(view, &g_glass_key, glass, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  const NSRect plate = NSMakeRect(left, top, width, height);
  const Shape shape{plate, radius, size};
  NSValue* drawn = objc_getAssociatedObject(view, &g_shape_key);
  Shape was{};
  if (drawn) {
    [drawn getValue:&was size:sizeof(was)];
  }
  if (!drawn || !SameShape(was, shape)) {
    if (radius == 0.0 && left == 0.0 && top == 0.0 && height == size.height && width > 0) {
      glass.autoresizingMask = NSViewHeightSizable;
      glass.maskImage = nil;
      glass.frame = NSMakeRect(view.frame.origin.x, view.frame.origin.y, width, height);
    } else {
      glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
      glass.frame = view.frame;
      NSImage* mask = [NSImage imageWithSize:size
                                     flipped:YES
                              drawingHandler:^BOOL(NSRect) {
                                [NSColor.blackColor setFill];
                                [[NSBezierPath bezierPathWithRoundedRect:plate
                                                                 xRadius:radius
                                                                 yRadius:radius] fill];
                                return YES;
                              }];
      mask.resizingMode = NSImageResizingModeStretch;
      glass.maskImage = mask;
    }
    objc_setAssociatedObject(view, &g_shape_key,
                             [NSValue valueWithBytes:&shape objCType:@encode(Shape)],
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  NSValue* looked = objc_getAssociatedObject(view, &g_look_key);
  Look old{};
  if (looked) {
    [looked getValue:&old size:sizeof(old)];
  }
  if (!looked || old.opacity != opacity) {
    glass.alphaValue = opacity;
  }
  if (!looked || old.light != light) {
    glass.appearance =
        [NSAppearance appearanceNamed:light ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua];
  }
  if (!looked || old.opacity != opacity || old.light != light) {
    const Look next{opacity, light};
    objc_setAssociatedObject(view, &g_look_key,
                             [NSValue valueWithBytes:&next objCType:@encode(Look)],
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  return true;
}
