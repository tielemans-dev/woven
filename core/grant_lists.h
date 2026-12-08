#ifndef BROWSER_CORE_GRANT_LISTS_H_
#define BROWSER_CORE_GRANT_LISTS_H_

#include <string>
#include <vector>

#include "base/values.h"

namespace browser_core::grant_lists {

// An "Always allow" answer to a site's ask to open an app: the site's serialized origin and the
// link's scheme, as Chrome keeps them in its per-origin protocol pref ({origin: {scheme: true}}).
struct AppOpen {
  std::string origin;
  std::string scheme;

  bool operator==(const AppOpen&) const = default;
};

// Every scheme an origin may open without asking, by origin and then scheme.
std::vector<AppOpen> AppOpens(const base::DictValue& allowed);

// A zoom level kept for a host, as the profile's zoom map holds it.
struct ZoomLevel {
  std::string host;
  double level = 0;
};

struct Zoomed {
  std::string host;
  int percent = 100;

  bool operator==(const Zoomed&) const = default;
};

// The hosts kept at a zoom other than |default_level|, with their percent, by host.
std::vector<Zoomed> ZoomedSites(const std::vector<ZoomLevel>& levels, double default_level);

// One line a grant: "origin\tscheme" or "host\tpercent".
std::string Lines(const std::vector<AppOpen>& opens);
std::string Lines(const std::vector<Zoomed>& zoomed);

}

#endif
