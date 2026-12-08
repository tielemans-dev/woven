#include "browser_core/agent_interstitial_rule.h"

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

TEST(AgentInterstitialRuleTest, AnAgentMayLookAtAWarningButNeverActOnIt) {
  EXPECT_FALSE(InterstitialRefusal(true, InterstitialAct::kLook));
  EXPECT_TRUE(InterstitialRefusal(true, InterstitialAct::kInput));
  EXPECT_TRUE(InterstitialRefusal(true, InterstitialAct::kNavigate));
}

TEST(AgentInterstitialRuleTest, ClicksKeysAndNavigationsAreFreeOnAnyOtherPage) {
  EXPECT_FALSE(InterstitialRefusal(false, InterstitialAct::kLook));
  EXPECT_FALSE(InterstitialRefusal(false, InterstitialAct::kInput));
  EXPECT_FALSE(InterstitialRefusal(false, InterstitialAct::kNavigate));
}

TEST(AgentInterstitialRuleTest, TheRefusalSaysWhyAndWhoDecides) {
  std::optional<std::string> why = InterstitialRefusal(true, InterstitialAct::kInput);
  ASSERT_TRUE(why);
  EXPECT_NE(why->find("certificate"), std::string::npos);
  EXPECT_NE(why->find("Safe Browsing"), std::string::npos);
  EXPECT_NE(why->find("user"), std::string::npos);
  EXPECT_EQ(why, InterstitialRefusal(true, InterstitialAct::kNavigate));
}

}
}
