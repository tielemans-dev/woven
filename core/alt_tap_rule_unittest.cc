#include "browser_core/alt_tap_rule.h"

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::alt_tap_rule {
namespace {

constexpr int kWindow = 1;
constexpr int kOther = 2;

void Press(AltTaps<int>& taps, int root = kWindow, bool chord = false) {
  taps.KeyDown(root, true, false, chord);
}

TEST(AltTapRule, LoneAltInTheAppsUITapsAtOnce) {
  AltTaps<int> taps;
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kTap);
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, LoneAltOnAPageWaitsForThePageToLeaveIt) {
  AltTaps<int> taps;
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kWaitForPage);
  EXPECT_TRUE(taps.PageLeftAlt(kWindow));
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, APageThatKeepsAltNeverTaps) {
  AltTaps<int> taps;
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kWaitForPage);
  taps.KeyDown(kWindow, false, false, false);
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, TheSecondAltIsHeardWhileThePageAnswersTheFirst) {
  AltTaps<int> taps;
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kWaitForPage);
  Press(taps);
  EXPECT_TRUE(taps.PageLeftAlt(kWindow));
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kWaitForPage);
  EXPECT_TRUE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, AKeyPressedBetweenIsACombo) {
  AltTaps<int> taps;
  Press(taps);
  taps.KeyDown(kWindow, false, false, false);
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kNothing);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kNothing);
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, AltWithShiftCtrlOrWinHeldIsAChord) {
  AltTaps<int> taps;
  Press(taps, kWindow, true);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kNothing);
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, HeldAltRepeatsStayOneTap) {
  AltTaps<int> taps;
  Press(taps);
  taps.KeyDown(kWindow, true, true, false);
  taps.KeyDown(kWindow, true, true, false);
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kTap);
}

TEST(AltTapRule, AClickOrScrollBetweenIsNoTap) {
  AltTaps<int> taps;
  Press(taps);
  taps.Pointer();
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kNothing);
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kWaitForPage);
  taps.Pointer();
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
}

TEST(AltTapRule, AltTabLeavesTheWindowBeforeTheUp) {
  AltTaps<int> taps;
  Press(taps);
  taps.Deactivated(kWindow);
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kNothing);
}

TEST(AltTapRule, AnotherWindowsDeactivationLeavesThePressAlone) {
  AltTaps<int> taps;
  Press(taps);
  taps.Deactivated(kOther);
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kTap);
}

TEST(AltTapRule, AnUpInAnotherWindowIsNoTap) {
  AltTaps<int> taps;
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kOther, true, true), Up::kNothing);
  EXPECT_EQ(taps.KeyUp(kWindow, true, true), Up::kNothing);
}

TEST(AltTapRule, AnotherWindowsKeyMenuIsNotThisPagesAlt) {
  AltTaps<int> taps;
  Press(taps);
  EXPECT_EQ(taps.KeyUp(kWindow, true, false), Up::kWaitForPage);
  EXPECT_FALSE(taps.PageLeftAlt(kOther));
}

TEST(AltTapRule, AKeyMenuWithNoLoneAltIsNoTap) {
  AltTaps<int> taps;
  EXPECT_FALSE(taps.PageLeftAlt(kWindow));
  EXPECT_FALSE(taps.PageLeftAlt(0));
}

}
}
