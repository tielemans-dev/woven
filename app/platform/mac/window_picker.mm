#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include <cmath>

#include "../host.h"

namespace {
constexpr uint8_t kCancelled = 0;
constexpr uint8_t kReady = 1;
constexpr uint8_t kLarge = 2;
constexpr uint8_t kFailed = 3;
constexpr NSUInteger kLimit = 5 * 1024 * 1024;

NSData* EncodeWindow(CGImageRef image) {
  if (!image || CGImageGetWidth(image) > 4096 || CGImageGetHeight(image) > 4096)
    return nil;
  NSMutableData* data = [NSMutableData data];
  CGImageDestinationRef dest = CGImageDestinationCreateWithData(
      (__bridge CFMutableDataRef)data, (__bridge CFStringRef)UTTypePNG.identifier, 1, nullptr);
  if (!dest) return nil;
  CGImageDestinationAddImage(dest, image, nullptr);
  bool ok = CGImageDestinationFinalize(dest);
  CFRelease(dest);
  return ok ? data : nil;
}
}

API_AVAILABLE(macos(14.0))
@interface WovenWindowPicker : NSObject <SCContentSharingPickerObserver>
@property(nonatomic) uint64_t request;
@property(nonatomic) WovenWindowImage callback;
@property(nonatomic, weak) NSWindow* owner;
@property(nonatomic, strong) SCContentSharingPickerConfiguration* previous;
@property(nonatomic) BOOL capturing;
- (void)finish:(uint8_t)status image:(NSData*)data;
@end

static WovenWindowPicker* current API_AVAILABLE(macos(14.0));

@implementation WovenWindowPicker

- (void)finish:(uint8_t)status image:(NSData*)data {
  if (current != self) return;
  SCContentSharingPicker* picker = SCContentSharingPicker.sharedPicker;
  [picker removeObserver:self];
  picker.active = NO;
  picker.defaultConfiguration = self.previous;
  WovenWindowImage callback = self.callback;
  uint64_t request = self.request;
  if (!self.owner.visible) status = kCancelled;
  current = nil;
  if (status != kReady) data = nil;
  callback(request, status, static_cast<const uint8_t*>(data.bytes), data.length);
}

- (void)contentSharingPicker:(SCContentSharingPicker*)picker
          didCancelForStream:(SCStream*)stream {
  if (stream) return;
  dispatch_async(dispatch_get_main_queue(), ^{
    [self finish:kCancelled image:nil];
  });
}

- (void)contentSharingPickerStartDidFailWithError:(NSError*)error {
  dispatch_async(dispatch_get_main_queue(), ^{
    [self finish:kFailed image:nil];
  });
}

- (void)contentSharingPicker:(SCContentSharingPicker*)picker
         didUpdateWithFilter:(SCContentFilter*)filter
                   forStream:(SCStream*)stream {
  if (stream) return;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (current != self || self.capturing) return;
    if (!self.owner.visible || filter.style != SCShareableContentStyleWindow) {
      [self finish:kCancelled image:nil];
      return;
    }
    const CGSize size = filter.contentRect.size;
    const double scale = filter.pointPixelScale;
    if (!std::isfinite(size.width) || !std::isfinite(size.height) ||
        !std::isfinite(scale) || size.width < 1 || size.height < 1 || scale <= 0 ||
        size.width > 16384 || size.height > 16384) {
      [self finish:kFailed image:nil];
      return;
    }
    const double ratio = MIN(scale, 3072.0 / MAX(size.width, size.height));
    SCStreamConfiguration* settings = [[SCStreamConfiguration alloc] init];
    settings.width = MAX(1.0, std::round(size.width * ratio));
    settings.height = MAX(1.0, std::round(size.height * ratio));
    settings.showsCursor = NO;
    settings.ignoreShadowsSingleWindow = YES;
    self.capturing = YES;
    [SCScreenshotManager captureImageWithFilter:filter
        configuration:settings
        completionHandler:^(CGImageRef image, NSError* error) {
          NSData* data = error ? nil : EncodeWindow(image);
          uint8_t status = !data.length ? kFailed : data.length > kLimit ? kLarge : kReady;
          dispatch_async(dispatch_get_main_queue(), ^{
            [self finish:status image:data];
          });
        }];
  });
}
@end

bool host_window_picker_start(uint64_t request, WovenWindowImage callback) {
  if (!NSThread.isMainThread || !request || !callback || !NSApp.active ||
      !NSApp.keyWindow.visible || getenv("HEADLESS_STAGE_DISPLAY") ||
      getenv("BROWSER_DRIVE") || getenv("BROWSER_CHECK")) {
    return false;
  }
  if (@available(macOS 14.0, *)) {
    SCContentSharingPicker* picker = SCContentSharingPicker.sharedPicker;
    if (current || picker.active) return false;
    WovenWindowPicker* selection = [[WovenWindowPicker alloc] init];
    selection.request = request;
    selection.callback = callback;
    selection.owner = NSApp.keyWindow;
    selection.previous = picker.defaultConfiguration;
    current = selection;
    SCContentSharingPickerConfiguration* config =
        [[SCContentSharingPickerConfiguration alloc] init];
    config.allowedPickerModes = SCContentSharingPickerModeSingleWindow;
    config.allowsChangingSelectedContent = NO;
    NSString* own = NSBundle.mainBundle.bundleIdentifier;
    if (own.length) config.excludedBundleIDs = @[own];
    picker.defaultConfiguration = config;
    [picker addObserver:selection];
    picker.active = YES;
    [picker presentPickerUsingContentStyle:SCShareableContentStyleWindow];
    __weak WovenWindowPicker* pending = selection;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 90 * NSEC_PER_SEC),
                   dispatch_get_main_queue(), ^{
      [pending finish:kCancelled image:nil];
    });
    return true;
  }
  return false;
}

void host_window_picker_cancel(uint64_t request) {
  if (!NSThread.isMainThread) return;
  if (@available(macOS 14.0, *)) {
    if (current.request == request) [current finish:kCancelled image:nil];
  }
}
