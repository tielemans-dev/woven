#include "browser_core/agent_point_rule.h"

#include <algorithm>
#include <cmath>
#include <iterator>
#include <map>

#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "browser_core/ax_text.h"

namespace browser_core::agent_point_rule {

namespace {

// The roles the outline gives a ref to: woven-agents' page::INTERACTIVE.
constexpr std::string_view kActable[] = {
    "button",   "link",     "textbox",          "searchbox",     "combobox",  "checkbox",
    "radio",    "switch",   "slider",           "spinbutton",    "listbox",   "option",
    "menuitem", "menuitemcheckbox",             "menuitemradio", "tab",       "treeitem",
    "Date",     "DateTime", "InputTime",        "ColorWell",
};

// Far deeper than any page's nesting: only a broken tree's loop gets here.
constexpr int kDeepest = 256;

std::optional<int> BackendOf(const base::DictValue& node) {
  if (const std::optional<int> id = node.FindInt("backendDOMNodeId")) {
    return id;
  }
  if (const std::optional<double> id = node.FindDouble("backendDOMNodeId")) {
    return static_cast<int>(*id);
  }
  return std::nullopt;
}

std::string RoleOf(const base::DictValue& node) {
  const std::string* role = node.FindStringByDottedPath("role.value");
  return role ? *role : std::string();
}

}

Pointed::Pointed() = default;
Pointed::~Pointed() = default;
Pointed::Pointed(Pointed&&) = default;
Pointed& Pointed::operator=(Pointed&&) = default;

std::optional<Pointed> Parse(std::string_view text, size_t count) {
  const size_t end = text.find('\n');
  const std::string_view line = text.substr(0, end);
  Pointed pointed;
  for (std::string_view each :
       base::SplitStringPiece(line, " ", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    double number = 0;
    if (!base::StringToDouble(each, &number) || !std::isfinite(number)) {
      return std::nullopt;
    }
    pointed.numbers.push_back(number);
  }
  if (pointed.numbers.size() != count) {
    return std::nullopt;
  }
  if (end != std::string_view::npos) {
    pointed.text = std::string(text.substr(end + 1));
  }
  return pointed;
}

std::optional<Point> InPage(Point pixel, double scale, double zoom, double width, double height) {
  if (!std::isfinite(pixel.x) || !std::isfinite(pixel.y) || !(scale > 0) || !(zoom > 0) ||
      !(width > 0) || !(height > 0)) {
    return std::nullopt;
  }
  if (pixel.x < 0 || pixel.y < 0 || pixel.x >= width * scale || pixel.y >= height * scale) {
    return std::nullopt;
  }
  return Point{pixel.x / (scale * zoom), pixel.y / (scale * zoom)};
}

Square Around(Point at, double side, double width, double height) {
  side = std::max(0.0, std::min({side, width, height}));
  const double x = std::clamp(at.x - side / 2, 0.0, std::max(0.0, width - side));
  const double y = std::clamp(at.y - side / 2, 0.0, std::max(0.0, height - side));
  return {x, y, side};
}

bool IsActable(std::string_view role) {
  return std::ranges::find(kActable, role) != std::end(kActable);
}

Hit HitOf(const base::ListValue& nodes, int node) {
  std::map<std::string, const base::DictValue*> by_id;
  const base::DictValue* at = nullptr;
  for (const base::Value& each : nodes) {
    const base::DictValue* dict = each.GetIfDict();
    if (!dict) {
      continue;
    }
    if (const std::string* id = dict->FindString("nodeId")) {
      by_id[*id] = dict;
    }
    if (!at && BackendOf(*dict) == node) {
      at = dict;
    }
  }
  Hit hit;
  for (int depth = 0; at && depth < kDeepest; ++depth) {
    hit.extension = hit.extension || Has(*at, "fromExtension");
    const std::string role = RoleOf(*at);
    const std::optional<int> backend = BackendOf(*at);
    if (!hit.named && backend && !at->FindBool("ignored").value_or(false) && IsActable(role)) {
      const std::string* name = at->FindStringByDottedPath("name.value");
      hit.named = Named{*backend, role, name ? *name : std::string()};
    }
    const std::string* parent = at->FindString("parentId");
    const auto found = parent ? by_id.find(*parent) : by_id.end();
    at = found == by_id.end() ? nullptr : found->second;
  }
  return hit;
}

}
