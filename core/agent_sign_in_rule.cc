#include "browser_core/agent_sign_in_rule.h"

#include <algorithm>

#include "base/strings/utf_string_conversions.h"

namespace browser_core {

std::optional<std::pair<std::u16string, std::u16string>> GivenLogin(std::string_view given) {
  const size_t line = given.find('\n');
  if (line == std::string_view::npos) {
    return std::nullopt;
  }
  std::u16string username = base::UTF8ToUTF16(given.substr(0, line));
  std::u16string password = base::UTF8ToUTF16(given.substr(line + 1));
  if (password.empty() || password.find(u'\n') != std::u16string::npos) {
    std::ranges::fill(username, u'\0');
    std::ranges::fill(password, u'\0');
    return std::nullopt;
  }
  return std::make_pair(std::move(username), std::move(password));
}

PageCancel CancelPage(bool queued, bool running, bool submitted_sign_in) {
  if (queued) {
    return PageCancel::kDropQueued;
  }
  if (!running) {
    return PageCancel::kNone;
  }
  return submitted_sign_in ? PageCancel::kTooLate : PageCancel::kStopRunning;
}

}
