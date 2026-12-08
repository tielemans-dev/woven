#ifndef BROWSER_CORE_SETTINGS_VALUES_H_
#define BROWSER_CORE_SETTINGS_VALUES_H_

#include <map>
#include <optional>
#include <string>
#include <string_view>

#include "base/values.h"
#include "browser_core/agent_tabs_close_rule.h"

namespace browser_core {

namespace sync_settings_pb {
class SettingEntity;
}

namespace settings_values {

struct Values {
  bool block_third_party_cookies = false;
  bool spell_check = true;
  std::optional<std::string> languages;
  double agent_tabs_close_after = agent_tabs_close_rule::kDefault;
};

std::optional<std::string> Languages(std::string_view text);

void ToEntities(const Values& values, std::map<std::string, sync_settings_pb::SettingEntity>& all);
void FromEntity(const sync_settings_pb::SettingEntity& entity, Values& values);

inline constexpr char kBlockThirdPartyCookies[] = "block_third_party_cookies";
inline constexpr char kSpellCheck[] = "spell_check";
inline constexpr char kLanguages[] = "languages";

}
}

#endif
