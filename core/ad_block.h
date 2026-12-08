#ifndef BROWSER_CORE_AD_BLOCK_H_
#define BROWSER_CORE_AD_BLOCK_H_

#include <optional>
#include <string>
#include <vector>

#include "content/public/browser/content_browser_client.h"

class GURL;
class Profile;

namespace content {
class BrowserContext;
class NavigationThrottleRegistry;
class RenderFrameHost;
class WebContents;
}

namespace net {
class IsolationInfo;
}

namespace network {
class URLLoaderFactoryBuilder;
}

namespace url {
class Origin;
}

namespace browser_core {

void RegisterAdBlockPrefs();

void SetUpAdBlock();

bool IsAdBlocker(const std::string& id);

void AddAdBlockHold(content::NavigationThrottleRegistry& registry);

void ApplyAdBlocking();

void ApplyAdBlockChoices();

void ProxyForAdBlock(content::BrowserContext* context,
                     content::RenderFrameHost* frame,
                     content::ContentBrowserClient::URLLoaderFactoryType type,
                     const url::Origin& request_initiator,
                     const net::IsolationInfo& isolation_info,
                     ukm::SourceIdObj ukm_source_id,
                     network::URLLoaderFactoryBuilder& factory_builder);

bool AdBlockingOffAt(content::BrowserContext* context, const GURL& url);

std::optional<bool> AdBlockingOnSite(content::WebContents* contents);

void SetAdBlockingOnSite(content::WebContents* contents, bool on);

std::vector<std::string> AdBlockingOffSites(Profile* profile);

void TurnOnAdBlockingOnSite(Profile* profile, const std::string& site);

std::string AdBlockedOn(content::WebContents* contents);

}

#endif
