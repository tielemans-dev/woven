#include "browser_core/page_in_field_rule.h"

namespace browser_core {

std::optional<bool> PageInField::Update(const Now& now) {
  const bool in_field = now.editable && now.focused && now.key;
  const bool moved = in_field && said_ && now.agents != agents_;
  agents_ = now.agents;
  if (in_field == said_ && !moved) {
    return std::nullopt;
  }
  said_ = in_field;
  return in_field;
}

std::optional<bool> PageInField::Closed() {
  return Update(Now{});
}

}
