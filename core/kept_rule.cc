#include "browser_core/kept_rule.h"

#include <string_view>

#include "base/strings/utf_string_conversions.h"

namespace browser_core::kept_rule {

std::string Clamp(const char* text) {
  if (!text) {
    return std::string();
  }
  const std::string_view view(text);
  if (view.size() > kMost || !base::IsStringUTF8(view)) {
    return std::string();
  }
  return std::string(view);
}

}
