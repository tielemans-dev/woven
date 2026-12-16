#import <Cocoa/Cocoa.h>
#import <UserNotifications/UserNotifications.h>

#include "../host.h"

void HostUserActed();
bool HostStaged();

namespace {

void (*g_clicked)(uint64_t id);
bool g_asked;

NSString* const kNeed = @"need";

}

@interface NeedsYouDelegate : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation NeedsYouDelegate

- (void)userNotificationCenter:(UNUserNotificationCenter*)center
    didReceiveNotificationResponse:(UNNotificationResponse*)response
             withCompletionHandler:(void (^)(void))completionHandler {
  NSNumber* need = response.notification.request.content.userInfo[kNeed];
  if (need && [response.actionIdentifier isEqualToString:UNNotificationDefaultActionIdentifier]) {
    const uint64_t id = need.unsignedLongLongValue;
    dispatch_async(dispatch_get_main_queue(), ^{
      HostUserActed();
      [NSApp activateIgnoringOtherApps:YES];
      if (g_clicked) {
        g_clicked(id);
      }
    });
  }
  completionHandler();
}

- (void)userNotificationCenter:(UNUserNotificationCenter*)center
       willPresentNotification:(UNNotification*)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completionHandler {
  UNNotificationPresentationOptions options =
      UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList;
  if (notification.request.content.sound) {
    options |= UNNotificationPresentationOptionSound;
  }
  completionHandler(options);
}

@end

namespace {

UNUserNotificationCenter* Center() {
  static NeedsYouDelegate* delegate = [[NeedsYouDelegate alloc] init];
  UNUserNotificationCenter* center = UNUserNotificationCenter.currentNotificationCenter;
  if (!center.delegate) {
    center.delegate = delegate;
  } else if (center.delegate != delegate) {
    fprintf(stderr, "browser: needs you clicks are another's\n");
  }
  return center;
}

void Post(UNUserNotificationCenter* center, uint64_t id, NSString* title, NSString* body,
          NSString* tone) {
  UNMutableNotificationContent* content = [[UNMutableNotificationContent alloc] init];
  content.title = title;
  content.body = body;
  content.userInfo = @{kNeed : @(id)};
  if ([tone isEqualToString:@"default"]) {
    content.sound = UNNotificationSound.defaultSound;
  } else if (tone.length) {
    content.sound = [UNNotificationSound soundNamed:tone];
  }
  NSString* name = [NSString stringWithFormat:@"needs-you-%llu", id];
  UNNotificationRequest* request = [UNNotificationRequest requestWithIdentifier:name
                                                                        content:content
                                                                        trigger:nil];
  [center addNotificationRequest:request
           withCompletionHandler:^(NSError* error) {
             fprintf(stderr, "browser: needs you posted %llu%s%s\n", id, error ? ": " : "",
                     error ? error.localizedDescription.UTF8String : "");
           }];
}

}

bool host_app_active(void) {
  return NSApp.isActive;
}

void host_needs_you_badge(int count) {
  if (HostStaged()) {
    return;
  }
  NSApp.dockTile.badgeLabel = count > 0 ? [NSString stringWithFormat:@"%d", count] : nil;
  fprintf(stderr, "browser: dock badge %s\n",
          NSApp.dockTile.badgeLabel ? NSApp.dockTile.badgeLabel.UTF8String : "none");
}

void host_watch_needs_you(void (*clicked)(uint64_t id)) {
  g_clicked = clicked;
}

bool host_preview_task_sound(const char* tone) {
  NSString* name = @(tone);
  if ([name isEqualToString:@"default"]) {
    if (!HostStaged()) {
      NSBeep();
    }
    return true;
  }
  NSSound* sound = nil;
  if ([name hasSuffix:@".wav"]) {
    NSString* home = NSProcessInfo.processInfo.environment[@"HOME"];
    if (!home.length || ![name.lastPathComponent isEqualToString:name]) {
      return false;
    }
    NSString* path = [[home stringByAppendingPathComponent:@"Library/Sounds"]
        stringByAppendingPathComponent:name];
    sound = [[NSSound alloc] initWithContentsOfFile:path byReference:NO];
  } else {
    sound = [NSSound soundNamed:name];
  }
  if (HostStaged()) {
    fprintf(stderr, "browser: staged task tone %s, silent\n", sound ? "decoded" : "unavailable");
    return sound != nil;
  }
  static NSSound* preview;
  [preview stop];
  preview = sound;
  return [preview play];
}

void host_needs_you_notify(uint64_t id, const char* title, const char* body, const char* sound) {
  if (HostStaged()) {
    return;
  }
  UNUserNotificationCenter* center = Center();
  NSString* heading = @(title);
  NSString* tone = @(sound);
  NSString* words = @(body);
  [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings* settings) {
    switch (settings.authorizationStatus) {
      case UNAuthorizationStatusNotDetermined: {
        if (g_asked) {
          return;
        }
        g_asked = true;
        [center requestAuthorizationWithOptions:(UNAuthorizationOptionAlert | UNAuthorizationOptionSound)
                              completionHandler:^(BOOL granted, NSError*) {
                                fprintf(stderr, "browser: needs you asked: %s\n",
                                        granted ? "allowed" : "refused");
                                if (granted) {
                                  Post(center, id, heading, words, tone);
                                }
                              }];
        return;
      }
      case UNAuthorizationStatusDenied:
        fprintf(stderr, "browser: needs you not allowed\n");
        return;
      default:
        Post(center, id, heading, words, tone);
    }
  }];
}
