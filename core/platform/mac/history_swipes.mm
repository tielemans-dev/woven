#include "browser_core/platform/history_swipes.h"

#import <AppKit/AppKit.h>

#include <cstdint>
#include <cstdio>

#include "browser_core/tab.h"
#import "chrome/browser/renderer_host/chrome_render_widget_host_view_mac_delegate.h"
#import "chrome/browser/renderer_host/chrome_render_widget_host_view_mac_history_swiper.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/render_view_host.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/web_contents.h"

@interface ChromeRenderWidgetHostViewMacDelegate (WovenSwipes) <HistorySwiperDelegate>
@end

@interface WovenSwipingDelegate : ChromeRenderWidgetHostViewMacDelegate
@end

@implementation WovenSwipingDelegate {
  int32_t _processId;
  int32_t _routingId;
}

- (instancetype)initWithRenderWidgetHost:(content::RenderWidgetHost*)host {
  self = [super initWithRenderWidgetHost:host];
  if (self) {
    _processId = host->GetProcess()->GetDeprecatedID();
    _routingId = host->GetRoutingID();
  }
  return self;
}

- (browser_core::Tab*)tab {
  content::RenderWidgetHost* host = content::RenderWidgetHost::FromID(_processId, _routingId);
  content::RenderViewHost* view = host ? content::RenderViewHost::From(host) : nullptr;
  content::WebContents* contents = view ? content::WebContents::FromRenderViewHost(view) : nullptr;
  return contents ? browser_core::Tab::FromWebContents(contents) : nullptr;
}

- (BOOL)canNavigateInDirection:(history_swiper::NavigationDirection)direction
                      onWindow:(NSWindow*)window {
  browser_core::Tab* tab = [self tab];
  if (!tab) {
    return [super canNavigateInDirection:direction onWindow:window];
  }
  return direction == history_swiper::kForwards ? tab->CanGoForward() : tab->CanGoBack();
}

- (void)navigateInDirection:(history_swiper::NavigationDirection)direction
                   onWindow:(NSWindow*)window {
  browser_core::Tab* tab = [self tab];
  if (!tab) {
    [super navigateInDirection:direction onWindow:window];
    return;
  }
  const bool back = direction == history_swiper::kBackwards;
  fprintf(stderr, "browser: tab %llu swiped %s with two fingers\n",
          static_cast<unsigned long long>(tab->id()), back ? "back" : "forward");
  if (back) {
    tab->GoBack();
  } else {
    tab->GoForward();
  }
}

@end

namespace browser_core::platform {

void* SwipingDelegateFor(content::RenderWidgetHost* host) {
  WovenSwipingDelegate* delegate = [[WovenSwipingDelegate alloc] initWithRenderWidgetHost:host];
  return const_cast<void*>(CFAutorelease((__bridge_retained CFTypeRef)delegate));
}

}
