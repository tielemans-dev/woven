#ifndef BROWSER_CORE_KEPT_RULE_H_
#define BROWSER_CORE_KEPT_RULE_H_

#include <cstddef>
#include <string>

namespace browser_core::kept_rule {

// What the app keeps with a window's restore data (and, with window 0, with the session): text
// the core stores and gives back without reading it.
inline constexpr size_t kMost = 16 * 1024;

// |text| as kept: empty when it is missing, longer than kMost, or not UTF-8 (the session file
// is JSON).
std::string Clamp(const char* text);

}

#endif
