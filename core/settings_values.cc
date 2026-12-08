#include "browser_core/settings_values.h"

#include <set>
#include <utility>
#include <vector>

#include "base/strings/string_split.h"
#include "base/strings/string_util.h"

namespace browser_core::settings_values {
namespace {

bool IsTag(std::string_view tag) {
  const std::vector<std::string_view> parts =
      base::SplitStringPiece(tag, "-", base::KEEP_WHITESPACE, base::SPLIT_WANT_ALL);
  for (size_t i = 0; i < parts.size(); ++i) {
    const std::string_view part = parts[i];
    const size_t least = i == 0 ? 2 : 1;
    const size_t most = i == 0 ? 3 : 8;
    if (part.size() < least || part.size() > most) {
      return false;
    }
    for (char c : part) {
      if (i == 0 ? !base::IsAsciiAlpha(c) : !base::IsAsciiAlphaNumeric(c)) {
        return false;
      }
    }
  }
  return !parts.empty();
}

}

std::optional<std::string> Languages(std::string_view text) {
  std::vector<std::string> tags;
  std::set<std::string> seen;
  for (std::string_view tag :
       base::SplitStringPiece(text, ",", base::TRIM_WHITESPACE, base::SPLIT_WANT_ALL)) {
    if (!IsTag(tag)) {
      return std::nullopt;
    }
    if (seen.insert(base::ToLowerASCII(tag)).second) {
      tags.emplace_back(tag);
    }
  }
  if (tags.empty()) {
    return std::nullopt;
  }
  return base::JoinString(tags, ",");
}

}
