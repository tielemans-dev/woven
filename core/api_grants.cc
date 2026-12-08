#include <string>
#include <vector>

#include "browser_core/api_internal.h"
#include "browser_core/grant_lists.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/tab.h"
#include "chrome/browser/external_protocol/external_protocol_handler.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/web_contents.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace browser_core::api {

size_t AppOpens(bc_id profile_id, char* out, size_t capacity) {
  Profile* profile = LoadedProfile(profile_id);
  if (!profile) {
    return CopyString(std::string(), out, capacity);
  }
  const base::DictValue& allowed =
      profile->GetPrefs()->GetDict(prefs::kProtocolHandlerPerOriginAllowedProtocols);
  return CopyString(grant_lists::Lines(grant_lists::AppOpens(allowed)), out, capacity);
}

void ForgetAppOpen(bc_id profile_id, const char* origin, const char* scheme) {
  Profile* profile = LoadedProfile(profile_id);
  if (!profile || !origin || !scheme || !*scheme) {
    return;
  }
  const url::Origin from = url::Origin::Create(GURL(origin));
  if (from.opaque()) {
    return;
  }
  ExternalProtocolHandler::SetBlockState(scheme, from, ExternalProtocolHandler::UNKNOWN, profile);
}

size_t ZoomedSites(bc_id profile_id, char* out, size_t capacity) {
  Profile* profile = LoadedProfile(profile_id);
  if (!profile) {
    return CopyString(std::string(), out, capacity);
  }
  content::HostZoomMap* zooms = content::HostZoomMap::GetDefaultForBrowserContext(profile);
  std::vector<grant_lists::ZoomLevel> levels;
  for (const content::HostZoomMap::ZoomLevelChange& each : zooms->GetAllZoomLevels()) {
    if (each.mode == content::HostZoomMap::ZOOM_CHANGED_FOR_HOST) {
      levels.push_back({each.host, each.zoom_level});
    }
  }
  return CopyString(
      grant_lists::Lines(grant_lists::ZoomedSites(levels, zooms->GetDefaultZoomLevel())), out,
      capacity);
}

void ResetZoom(bc_id profile_id, const char* host) {
  Profile* profile = LoadedProfile(profile_id);
  if (!profile || !host || !*host) {
    return;
  }
  content::HostZoomMap* zooms = content::HostZoomMap::GetDefaultForBrowserContext(profile);
  zooms->SetZoomLevelForHost(host, zooms->GetDefaultZoomLevel());
}

int TabZoomPercent(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  const zoom::ZoomController* zoom =
      contents ? zoom::ZoomController::FromWebContents(contents) : nullptr;
  return !zoom || zoom->IsAtDefaultZoom() ? 0 : zoom->GetZoomPercent();
}

}
