#include "browser_core/popup_marks.h"

namespace browser_core {

PopupMarks::PopupMarks() = default;
PopupMarks::~PopupMarks() = default;

bool PopupMarks::Set(uint64_t tab, size_t blocked) {
  if (blocked == Blocked(tab)) {
    return false;
  }
  if (blocked == 0) {
    blocked_.erase(tab);
  } else {
    blocked_[tab] = blocked;
  }
  return true;
}

size_t PopupMarks::Blocked(uint64_t tab) const {
  auto found = blocked_.find(tab);
  return found == blocked_.end() ? 0 : found->second;
}

void PopupMarks::Forget(uint64_t tab) {
  blocked_.erase(tab);
}

}
