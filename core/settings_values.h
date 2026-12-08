#ifndef BROWSER_CORE_SETTINGS_VALUES_H_
#define BROWSER_CORE_SETTINGS_VALUES_H_

#include <optional>
#include <string>
#include <string_view>

#include "base/values.h"
#include "browser_core/agent_tabs_close_rule.h"

namespace browser_core {

namespace settings_values {

struct Values {
  bool block_third_party_cookies = false;
  bool spell_check = true;
  std::optional<std::string> languages;
  double agent_tabs_close_after = agent_tabs_close_rule::kDefault;
};

std::optional<std::string> Languages(std::string_view text);

}
}

#endif
