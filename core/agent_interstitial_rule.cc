#include "browser_core/agent_interstitial_rule.h"

namespace browser_core {

std::optional<std::string> InterstitialRefusal(bool shown, InterstitialAct act) {
  if (!shown || act == InterstitialAct::kLook) {
    return std::nullopt;
  }
  return "The tab shows a certificate or Safe Browsing warning. An agent can't get past one: tell "
         "the user, who decides.";
}

}
