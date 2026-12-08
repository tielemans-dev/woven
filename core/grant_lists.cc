#include "browser_core/grant_lists.h"

#include <algorithm>
#include <cmath>
#include <tuple>

#include "base/strings/string_number_conversions.h"
#include "third_party/blink/public/common/page/page_zoom.h"

namespace browser_core::grant_lists {

std::vector<AppOpen> AppOpens(const base::DictValue& allowed) {
  std::vector<AppOpen> opens;
  for (const auto [origin, schemes] : allowed) {
    const base::DictValue* dict = schemes.GetIfDict();
    if (origin.empty() || !dict) {
      continue;
    }
    for (const auto [scheme, on] : *dict) {
      if (!scheme.empty() && on.GetIfBool().value_or(false)) {
        opens.push_back({origin, scheme});
      }
    }
  }
  std::ranges::sort(opens, [](const AppOpen& a, const AppOpen& b) {
    return std::tie(a.origin, a.scheme) < std::tie(b.origin, b.scheme);
  });
  return opens;
}

std::vector<Zoomed> ZoomedSites(const std::vector<ZoomLevel>& levels, double default_level) {
  std::vector<Zoomed> zoomed;
  for (const ZoomLevel& each : levels) {
    if (each.host.empty() || blink::ZoomValuesEqual(each.level, default_level)) {
      continue;
    }
    const double factor = blink::ZoomLevelToZoomFactor(each.level);
    zoomed.push_back({each.host, static_cast<int>(std::lround(factor * 100))});
  }
  std::ranges::sort(zoomed, {}, &Zoomed::host);
  return zoomed;
}

std::string Lines(const std::vector<AppOpen>& opens) {
  std::string lines;
  for (const AppOpen& open : opens) {
    lines += (lines.empty() ? "" : "\n") + open.origin + "\t" + open.scheme;
  }
  return lines;
}

std::string Lines(const std::vector<Zoomed>& zoomed) {
  std::string lines;
  for (const Zoomed& each : zoomed) {
    lines += (lines.empty() ? "" : "\n") + each.host + "\t" + base::NumberToString(each.percent);
  }
  return lines;
}

}
