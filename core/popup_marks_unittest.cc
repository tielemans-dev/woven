#include "browser_core/popup_marks.h"

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

TEST(PopupMarksTest, ATabWithNothingBlockedHasNoMark) {
  PopupMarks marks;
  EXPECT_EQ(marks.Blocked(7), 0u);
  EXPECT_FALSE(marks.Set(7, 0));
}

TEST(PopupMarksTest, ASetSaysOnlyWhenTheCountMoved) {
  PopupMarks marks;
  EXPECT_TRUE(marks.Set(7, 1));
  EXPECT_FALSE(marks.Set(7, 1));
  EXPECT_TRUE(marks.Set(7, 2));
  EXPECT_EQ(marks.Blocked(7), 2u);
}

TEST(PopupMarksTest, OpeningThemClearsTheMark) {
  PopupMarks marks;
  marks.Set(7, 3);
  EXPECT_TRUE(marks.Set(7, 0));
  EXPECT_EQ(marks.Blocked(7), 0u);
}

TEST(PopupMarksTest, TabsKeepTheirOwnCountsAndForgetThem) {
  PopupMarks marks;
  marks.Set(1, 1);
  marks.Set(2, 4);
  marks.Forget(1);
  EXPECT_EQ(marks.Blocked(1), 0u);
  EXPECT_EQ(marks.Blocked(2), 4u);
}

}
}
