#include "browser_core/session_keep_rule.h"

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

constexpr SessionKeepRule::Windows kCalledOff{.regular_open = true};

TEST(SessionKeepRule, SavesUntilAWindowClosesThenKeepsOnce) {
  SessionKeepRule rule;
  EXPECT_TRUE(rule.saves());
  EXPECT_TRUE(rule.Keep());
  EXPECT_FALSE(rule.saves());
  EXPECT_FALSE(rule.Keep());
}

TEST(SessionKeepRule, ACalledOffCloseSavesNewTabsAgain) {
  SessionKeepRule rule;
  rule.Keep();
  // A tab opened (and its session storage id given) while kept isn't saved...
  EXPECT_FALSE(rule.saves());
  // ...until "Stay" on a page calls the close off: it is written at once.
  EXPECT_TRUE(rule.Resume(kCalledOff));
  EXPECT_TRUE(rule.saves());
  // A second close keeps the session as it is now, not as before the first.
  EXPECT_TRUE(rule.Keep());
}

TEST(SessionKeepRule, ACalledOffQuitSavesAgain) {
  SessionKeepRule rule;
  rule.Keep();
  EXPECT_FALSE(rule.Resume({.quitting = true, .regular_open = true}));
  EXPECT_FALSE(rule.saves());
  EXPECT_TRUE(rule.Resume(kCalledOff));
  EXPECT_TRUE(rule.saves());
}

TEST(SessionKeepRule, StaysKeptWhileAnotherRegularWindowCloses) {
  SessionKeepRule rule;
  rule.Keep();
  EXPECT_FALSE(rule.Resume({.regular_closing = true, .regular_open = true}));
  EXPECT_FALSE(rule.saves());
}

TEST(SessionKeepRule, StaysKeptWhenNoRegularWindowIsLeft) {
  SessionKeepRule rule;
  rule.Keep();
  EXPECT_FALSE(rule.Resume({}));
  EXPECT_FALSE(rule.saves());
}

TEST(SessionKeepRule, ALastWindowClosedStaysKeptUntilTheNextOneOpens) {
  SessionKeepRule rule;
  EXPECT_TRUE(rule.Keep());
  // The app keeps running with no window, and what it kept is what comes back.
  EXPECT_FALSE(rule.Resume({}));
  EXPECT_FALSE(rule.saves());
  // The window that brings the Spaces back starts saving again, once.
  EXPECT_TRUE(rule.Resume(kCalledOff));
  EXPECT_TRUE(rule.saves());
  EXPECT_FALSE(rule.Resume(kCalledOff));
  // A second close keeps the session as it is then.
  EXPECT_TRUE(rule.Keep());
}

TEST(SessionKeepRule, ResumingASavingSessionWritesNothing) {
  SessionKeepRule rule;
  EXPECT_FALSE(rule.Resume(kCalledOff));
  EXPECT_TRUE(rule.saves());
}

}
}
