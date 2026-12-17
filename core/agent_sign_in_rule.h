#ifndef BROWSER_CORE_AGENT_SIGN_IN_RULE_H_
#define BROWSER_CORE_AGENT_SIGN_IN_RULE_H_

#include <optional>
#include <string>
#include <string_view>
#include <utility>

namespace browser_core {

// A sign-in's login the host got from a password manager the user turned on, as
// "username\npassword": the username may be empty, the password may not. nullopt for anything else,
// with whatever it read wiped.
std::optional<std::pair<std::u16string, std::u16string>> GivenLogin(std::string_view given);

// What stopping one of an agent's page requests does: a queued one is dropped, a running one stops
// before its next step. A sign-in that already pressed Enter can't take the press back, so it runs
// on and answers as usual.
enum class PageCancel { kNone, kDropQueued, kStopRunning, kTooLate };
PageCancel CancelPage(bool queued, bool running, bool submitted_sign_in);

}

#endif
