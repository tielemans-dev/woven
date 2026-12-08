#ifndef BROWSER_CORE_AGENT_INTERSTITIAL_RULE_H_
#define BROWSER_CORE_AGENT_INTERSTITIAL_RULE_H_

#include <optional>
#include <string>

namespace browser_core {

// A certificate or Safe Browsing warning is the user's to get past, never an agent's: on a tab that
// shows one an agent may look, and may not click, type, press a key, or navigate around it.
enum class InterstitialAct {
  kLook,
  kInput,
  kNavigate,
};

std::optional<std::string> InterstitialRefusal(bool shown, InterstitialAct act);

}

#endif
