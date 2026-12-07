#include "browser_core/session_keep_rule.h"

namespace browser_core {

bool SessionKeepRule::Keep() {
  if (kept_) {
    return false;
  }
  kept_ = true;
  return true;
}

bool SessionKeepRule::Resume(const Windows& windows) {
  if (!kept_ || windows.quitting || windows.regular_closing || !windows.regular_open) {
    return false;
  }
  kept_ = false;
  return true;
}

}
