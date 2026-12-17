#include "browser_core/agent_sign_in_rule.h"

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

TEST(AgentSignInRuleTest, ReadsUsernameAndPassword) {
  const auto login = GivenLogin("ada@example.com\nhunter2");
  ASSERT_TRUE(login);
  EXPECT_EQ(login->first, u"ada@example.com");
  EXPECT_EQ(login->second, u"hunter2");
}

TEST(AgentSignInRuleTest, AllowsAnEmptyUsername) {
  const auto login = GivenLogin("\nhunter2");
  ASSERT_TRUE(login);
  EXPECT_TRUE(login->first.empty());
  EXPECT_EQ(login->second, u"hunter2");
}

TEST(AgentSignInRuleTest, NeedsAPassword) {
  EXPECT_FALSE(GivenLogin(""));
  EXPECT_FALSE(GivenLogin("ada@example.com"));
  EXPECT_FALSE(GivenLogin("ada@example.com\n"));
}

TEST(AgentSignInRuleTest, RefusesMoreThanTwoLines) {
  EXPECT_FALSE(GivenLogin("ada\nhunter2\nextra"));
}

TEST(AgentSignInRuleTest, CancellingDropsOrStopsUntilEnterIsPressed) {
  EXPECT_EQ(CancelPage(false, false, false), PageCancel::kNone);
  EXPECT_EQ(CancelPage(true, false, false), PageCancel::kDropQueued);
  EXPECT_EQ(CancelPage(false, true, false), PageCancel::kStopRunning);
  EXPECT_EQ(CancelPage(false, true, true), PageCancel::kTooLate);
  EXPECT_EQ(CancelPage(false, false, true), PageCancel::kNone);
}

TEST(AgentSignInRuleTest, KeepsThePasswordsOwnSpaces) {
  const auto login = GivenLogin("ada\n  two words  ");
  ASSERT_TRUE(login);
  EXPECT_EQ(login->second, u"  two words  ");
}

}
}
