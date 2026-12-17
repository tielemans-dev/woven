#include "browser_core/split_view.h"

#include <limits>
#include <map>
#include <string>
#include <vector>

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

using Tabs = std::vector<bc_id>;

TEST(SplitViewTest, FindsTheSplitHoldingATab) {
  std::vector<SplitView> splits = {{.tabs = {1, 2}}, {.tabs = {3, 4, 5}}};
  ASSERT_NE(SplitHolding(splits, 4), nullptr);
  EXPECT_EQ(SplitHolding(splits, 4)->tabs, (Tabs{3, 4, 5}));
  EXPECT_EQ(SplitHolding(splits, 6), nullptr);
}

TEST(SplitViewTest, SharesAddUpToOneOrAreEven) {
  EXPECT_EQ(ScaledShares({1, 3}, 2), (std::vector<double>{0.25, 0.75}));
  EXPECT_EQ(ScaledShares({}, 3), std::vector<double>());
  EXPECT_FALSE(ScaledShares({1, 1}, 3));
  EXPECT_FALSE(ScaledShares({1, 0}, 2));
  EXPECT_FALSE(ScaledShares({1, std::numeric_limits<double>::infinity()}, 2));
  EXPECT_FALSE(
      ScaledShares({std::numeric_limits<double>::max(), std::numeric_limits<double>::max()}, 2));
}

TEST(SplitViewTest, MixedDirectionsRetainTheSiblingSizeAndRotate) {
  SplitView panes{.tabs = {1, 2}, .shares = {0.6, 0.4}};
  EXPECT_EQ(panes.Insert(3, 2, false, true), 2u);
  EXPECT_EQ(panes.layout, "H.V..");
  EXPECT_EQ(panes.shares, (std::vector<double>{0.6, 0.2, 0.2}));
  EXPECT_EQ(panes.Insert(4, 1, true, true), 0u);
  EXPECT_EQ(panes.layout, "HV..V..");
  EXPECT_EQ(panes.tabs, (Tabs{4, 1, 2, 3}));
  auto frames = SplitFrames(panes.layout, panes.shares, {20, 33, 990, 690}, 10);
  ASSERT_EQ(frames.size(), 4u);
  EXPECT_EQ(frames[0].width, 590);
  EXPECT_EQ(frames[1].y, 383);
  EXPECT_EQ(frames[2].x, 620);
  EXPECT_EQ(frames[2].width, 390);
  EXPECT_EQ(frames[3].height, 340);
  panes.Remove(2);
  EXPECT_EQ(panes.layout, "HV...");
  EXPECT_EQ(panes.shares, (std::vector<double>{0.3, 0.3, 0.4}));
  panes.RotateTo(true);
  EXPECT_EQ(panes.layout, "VH...");
  panes.Remove(3);
  EXPECT_FALSE(panes.stacked);
  EXPECT_TRUE(panes.layout.empty());
  EXPECT_EQ(panes.shares, (std::vector<double>{0.5, 0.5}));
}

TEST(SplitViewTest, EveryValidFourPaneTreeSurvivesDroppingAnyLeaf) {
  size_t valid = 0;
  for (int code = 0; code < 2187; ++code) {
    std::string layout;
    for (int v = code; layout.size() < 7; v /= 3) {
      layout.push_back(std::string_view(".HV")[v % 3]);
    }
    SplitView panes{.tabs = {1, 2, 3, 4}, .shares = {0.1, 0.2, 0.3, 0.4}};
    if (!panes.SetLayout(layout)) {
      EXPECT_TRUE(panes.layout.empty());
      continue;
    }
    ++valid;
    for (bc_id id : panes.tabs) {
      SplitView smaller = panes;
      smaller.Remove(id);
      EXPECT_EQ(smaller.tabs.size(), 3u);
      ASSERT_EQ(smaller.shares.size(), 3u);
      EXPECT_NEAR(smaller.shares[0] + smaller.shares[1] + smaller.shares[2], 1, 1e-10);
      if (!smaller.layout.empty()) {
        EXPECT_EQ(SplitFrames(smaller.layout, smaller.shares, {0, 0, 500, 700}, 10).size(), 3u);
      }
    }
  }
  EXPECT_EQ(valid, 40u);
}

TEST(SplitViewTest, BadSavedLayoutsCannotChangeTheSplit) {
  SplitView panes{.tabs = {1, 2, 3}};
  EXPECT_TRUE(panes.SetLayout("H.V.."));
  for (const char* bad : {"V..", "X.V..", "..H.V", "V.H.H..", "V...H"}) {
    EXPECT_FALSE(panes.SetLayout(bad));
    EXPECT_EQ(panes.layout, "H.V..");
  }
}

TEST(SplitViewTest, ListsTheSplitsOfAListByKey) {
  const std::map<bc_id, int64_t> key = {{2, 7}, {3, 9}, {5, 7}, {6, 9}, {8, 4}};
  EXPECT_EQ(SplitsIn({1, 2, 3, 4, 5, 6, 8}, key), (std::vector<Tabs>{{2, 5}, {3, 6}}));
}

TEST(SplitViewTest, GathersASplitsTabsAtItsFirst) {
  const std::map<bc_id, int64_t> key = {{2, 7}, {5, 7}};
  EXPECT_EQ(Gathered({1, 2, 3, 4, 5, 6}, key), (Tabs{1, 2, 5, 3, 4, 6}));
  EXPECT_EQ(Gathered({1, 2, 3}, {}), (Tabs{1, 2, 3}));
}

TEST(SplitViewTest, MergesSplitsOnlyWithTheSameSplit) {
  const std::vector<FavoriteUnit> first = {
      {.tabs = {1}, .urls = {"a"}},
      {.tabs = {2, 3}, .urls = {"b", "c"}},
  };
  const std::vector<FavoriteUnit> second = {
      {.tabs = {11, 12}, .urls = {"b", "c"}},
      {.tabs = {13}, .urls = {"b"}},
      {.tabs = {14, 15}, .urls = {"c", "b"}},
      {.tabs = {16}, .urls = {"a"}},
  };
  std::vector<bc_id> losers;
  const std::vector<FavoriteUnit> merged = MergeUnits({first, second}, losers);
  std::vector<Tabs> tabs;
  for (const FavoriteUnit& unit : merged) {
    tabs.push_back(unit.tabs);
  }
  EXPECT_EQ(tabs, (std::vector<Tabs>{{1}, {2, 3}, {13}, {14, 15}}));
  EXPECT_EQ(losers, (Tabs{11, 12, 16}));
}

TEST(SplitViewTest, KeepsTheDuplicateRankedHigherWhereTheFirstWas) {
  std::vector<bc_id> losers;
  const std::vector<FavoriteUnit> merged =
      MergeUnits({{{.tabs = {1}, .urls = {"a"}}, {.tabs = {2, 3}, .urls = {"b", "c"}, .rank = 0}},
                  {{.tabs = {12, 13}, .urls = {"b", "c"}, .rank = 2}}},
                 losers);
  ASSERT_EQ(merged.size(), 2u);
  EXPECT_EQ(merged[1].tabs, (Tabs{12, 13}));
  EXPECT_EQ(losers, (Tabs{2, 3}));
}

TEST(SplitViewTest, CountsLikeSplitsInTheirList) {
  std::vector<bc_id> losers;
  const std::vector<FavoriteUnit> merged =
      MergeUnits({{{.tabs = {1, 2}, .urls = {"a", "b"}}, {.tabs = {3, 4}, .urls = {"a", "b"}}},
                  {{.tabs = {11, 12}, .urls = {"a", "b"}}}},
                 losers);
  EXPECT_EQ(merged.size(), 2u);
  EXPECT_EQ(losers, (Tabs{11, 12}));
}

}
}
