#include "browser_core/closed_rule.h"

#include <algorithm>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::closed_rule {
namespace {

const base::Time kStart = base::Time::FromSecondsSinceUnixEpoch(1'800'000'000);

Closed Tab(uint64_t id, int minute, bool by_user, std::string profile = "Default") {
  return {.id = id, .at = kStart + base::Minutes(minute), .profile = profile, .by_user = by_user};
}

Closed Window(uint64_t id, int minute, std::string profile = "Default") {
  return {.id = id,
          .window = true,
          .at = kStart + base::Minutes(minute),
          .profile = profile,
          .by_user = true};
}

uint64_t NextId(const std::vector<Closed>& newest_first, const std::string& profile = "Default") {
  std::optional<size_t> next = Next(newest_first, profile);
  return next ? newest_first[*next].id : 0;
}

TEST(ClosedRule, AfterTheTimerTakesATabTheUsersCloseComesBack) {
  const std::vector<Closed> archive = {Tab(2, 10, false), Tab(1, 5, true)};
  EXPECT_EQ(NextId(archive), 1u);
  EXPECT_EQ(archive.size(), 2u);
}

TEST(ClosedRule, AClosedWindowComesBackWhenItClosedLast) {
  const std::vector<Closed> tabs = {Tab(1, 5, true)};
  const std::vector<Closed> windows = {Window(7, 9)};
  const std::vector<Closed> merged = Merged(tabs, windows);
  ASSERT_EQ(merged.size(), 2u);
  EXPECT_EQ(NextId(merged), 7u);
  EXPECT_TRUE(merged[*Next(merged, "Default")].window);
  EXPECT_EQ(NextId(Merged(tabs, {})), 1u);
}

TEST(ClosedRule, AWindowsTabsArchivedAsItClosedComeAfterIt) {
  const std::vector<Closed> merged = Merged({Tab(1, 9, true)}, {Window(7, 9)});
  EXPECT_EQ(merged[0].id, 1u);
  EXPECT_EQ(merged[1].id, 7u);
}

TEST(ClosedRule, OneSavedBeforeWhoClosedItWasKeptIsLeftAlone) {
  const Closed closed{.at = kStart};
  EXPECT_FALSE(Next({closed}, "").has_value());
}

TEST(ClosedRule, ThirtyClosedTabsComeBackOneByOne) {
  std::vector<Closed> archive;
  for (int minute = 30; minute >= 1; --minute) {
    archive.push_back(Tab(minute, minute, true));
  }
  for (uint64_t expected = 30; expected >= 1; --expected) {
    std::optional<size_t> next = Next(archive, "Default");
    ASSERT_TRUE(next) << "nothing came back after " << 30 - expected << " tabs";
    EXPECT_EQ(archive[*next].id, expected);
    archive.erase(archive.begin() + *next);
  }
  EXPECT_FALSE(Next(archive, "Default").has_value());
}

TEST(ClosedRule, TheTimersTabsStayInTheArchiveAndNeverComeBack) {
  std::vector<Closed> archive = {Tab(3, 3, false), Tab(2, 2, true), Tab(1, 1, false)};
  archive.erase(archive.begin() + *Next(archive, "Default"));
  EXPECT_FALSE(Next(archive, "Default").has_value());
  ASSERT_EQ(archive.size(), 2u);
  EXPECT_EQ(archive[0].id, 3u);
  EXPECT_EQ(archive[1].id, 1u);
}

TEST(ClosedRule, ATabDeletedInTheLibraryLeavesTheListAndItsUndoPutsItBack) {
  std::vector<Closed> archive = {Tab(2, 2, true), Tab(1, 1, true)};
  const Closed deleted = archive.front();
  archive.erase(archive.begin());
  EXPECT_EQ(NextId(archive), 1u);
  archive.insert(archive.begin(), deleted);
  EXPECT_EQ(NextId(archive), 2u);
}

TEST(ClosedRule, TheListFollowsTheWindowsProfile) {
  const std::vector<Closed> archive = {Tab(2, 2, true, "Profile 1"), Tab(1, 1, true)};
  EXPECT_EQ(NextId(archive, "Default"), 1u);
  EXPECT_EQ(NextId(archive, "Profile 1"), 2u);
  EXPECT_EQ(NextId(archive, "Profile 2"), 0u);
}

TEST(ClosedRule, TheTwentySixthCloseDropsTheOldestsHistoryAndKeepsItsPage) {
  std::vector<Closed> archive;
  for (int minute = 26; minute >= 1; --minute) {
    archive.push_back(Tab(minute, minute, true));
    archive.push_back(Tab(100 + minute, minute, false));
  }
  const std::vector<uint64_t> with_history = WithHistory(archive);
  EXPECT_EQ(with_history.size(), kWithHistory);
  EXPECT_FALSE(std::ranges::contains(with_history, 1u)) << "the oldest kept its history";
  EXPECT_TRUE(std::ranges::contains(with_history, 2u));
  EXPECT_TRUE(std::ranges::contains(with_history, 26u));
  for (size_t reopened = 0; reopened < kWithHistory; ++reopened) {
    archive.erase(archive.begin() + *Next(archive, "Default"));
  }
  EXPECT_EQ(NextId(archive), 1u);
}

class Dice {
 public:
  explicit Dice(uint64_t seed) : seed_(seed) {}

  uint64_t Next() {
    uint64_t z = (seed_ += 0x9e3779b97f4a7c15u);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9u;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebu;
    return z ^ (z >> 31);
  }

  size_t Below(size_t n) { return static_cast<size_t>(Next() % n); }

  bool Coin() { return Below(2) != 0; }

 private:
  uint64_t seed_;
};

std::vector<Closed> NewestFirst(Dice& dice, bool window, uint64_t& id) {
  std::vector<Closed> closed;
  int minute = 0;
  for (size_t count = dice.Below(40); count > 0; --count) {
    minute -= static_cast<int>(dice.Below(3));
    closed.push_back({.id = ++id,
                      .window = window,
                      .at = kStart + base::Minutes(minute),
                      .profile = dice.Coin() ? "Default" : "Profile 1",
                      .by_user = window || dice.Below(4) != 0});
  }
  return closed;
}

TEST(ClosedRule, EveryCloseComesBackNewestFirstAndATabBeforeAWindowClosedWithIt) {
  for (uint64_t seed = 0; seed < 5000; ++seed) {
    Dice dice(seed);
    uint64_t id = 0;
    const std::vector<Closed> tabs = NewestFirst(dice, false, id);
    const std::vector<Closed> windows = NewestFirst(dice, true, id);
    const std::vector<Closed> merged = Merged(tabs, windows);
    ASSERT_EQ(merged.size(), tabs.size() + windows.size());
    std::vector<uint64_t> ids;
    for (const Closed& closed : merged) {
      ids.push_back(closed.id);
    }
    std::ranges::sort(ids);
    for (size_t at = 0; at < ids.size(); ++at) {
      ASSERT_EQ(ids[at], at + 1) << seed;
    }
    for (size_t at = 1; at < merged.size(); ++at) {
      const Closed& newer = merged[at - 1];
      const Closed& older = merged[at];
      ASSERT_GE(newer.at, older.at) << seed;
      if (newer.at == older.at) {
        ASSERT_TRUE(!newer.window || older.window) << seed;
        if (newer.window == older.window) {
          ASSERT_LT(newer.id, older.id) << seed;
        }
      }
    }
    for (const std::string profile : {"Default", "Profile 1", "Profile 2"}) {
      const auto mine = std::ranges::find_if(merged, [&](const Closed& closed) {
        return closed.by_user && closed.profile == profile;
      });
      const std::optional<size_t> next = Next(merged, profile);
      ASSERT_EQ(next.has_value(), mine != merged.end()) << seed;
      if (next) {
        ASSERT_EQ(*next, static_cast<size_t>(mine - merged.begin())) << seed;
      }
    }
    std::vector<uint64_t> kept;
    for (const Closed& closed : merged) {
      if (closed.by_user && kept.size() < kWithHistory) {
        kept.push_back(closed.id);
      }
    }
    ASSERT_EQ(WithHistory(merged), kept) << seed;
  }
}

}
}
