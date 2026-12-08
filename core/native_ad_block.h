#ifndef BROWSER_CORE_NATIVE_AD_BLOCK_H_
#define BROWSER_CORE_NATIVE_AD_BLOCK_H_

#include <cstdint>

#include "base/functional/callback_forward.h"

namespace content {
class NavigationThrottleRegistry;
class RenderFrameHost;
class WebContents;
}

namespace network {
class URLLoaderFactoryBuilder;
}

class GURL;

namespace browser_core {

bool NativeAdBlock();

void HoldPopup(content::WebContents* popup,
               content::WebContents* opener,
               const GURL& url,
               bool in_front,
               bool agent);

bool HoldPopupReport(content::WebContents* contents, base::OnceClosure report);

void SetNativeAdBlockOn(bool on);

void ProxyForNativeAdBlock(network::URLLoaderFactoryBuilder& factory_builder,
                           content::RenderFrameHost* frame,
                           int64_t page);

void WatchNativeAdBlocked(content::WebContents* contents,
                          base::RepeatingCallback<void(int)> blocked);
void StopWatchingNativeAdBlocked();

void AddNativeAdBlockPage(content::NavigationThrottleRegistry& registry);

}

#endif
