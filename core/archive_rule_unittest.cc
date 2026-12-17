#include "browser_core/archive_rule.h"

#include <limits>
#include <optional>
#include <utility>
#include <vector>

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::archive_rule {
namespace {

TEST(ArchiveRule, NeverCloseLiveMediaOrUserWorkOnATimer) {
  EXPECT_TRUE(CanArchive({}));
  for (bool Activity::* held :
       {&Activity::edited, &Activity::asks_before_leaving, &Activity::in_call, &Activity::recording,
        &Activity::audible, &Activity::picture_in_picture, &Activity::held}) {
    Activity activity;
    activity.*held = true;
    EXPECT_FALSE(CanArchive(activity));
  }
}

TEST(ArchiveRule, AProfilesOwnTimeElseTheDefault) {
  EXPECT_EQ(FromPref(3600, base::Hours(12)), base::Hours(1));
  EXPECT_EQ(FromPref(0, base::Hours(12)), base::Hours(12));
}

TEST(ArchiveRule, NeverArchivesNothingPastThirtyDays) {
  const base::Time now = base::Time::Now();
  const std::optional<base::TimeDelta> never = FromPref(kNever, base::Hours(12));
  EXPECT_EQ(never, std::nullopt);
  for (base::TimeDelta unseen : {base::Days(30), base::Days(31), base::Days(365)}) {
    EXPECT_EQ(DueAt(now - unseen, never), std::nullopt);
  }
  const std::optional<base::Time> due = DueAt(now - base::Days(31), FromPref(30 * 86400., {}));
  ASSERT_TRUE(due);
  EXPECT_LT(*due, now);
}

TEST(ArchiveRule, AnAgentsSpaceTakesNoTab) {
  const base::Time now = base::Time::Now();
  EXPECT_EQ(InSpace(false, base::Hours(1)), base::Hours(1));
  const std::optional<base::TimeDelta> agents = InSpace(true, base::Hours(1));
  EXPECT_EQ(agents, std::nullopt);
  EXPECT_EQ(DueAt(now - base::Days(365), agents), std::nullopt);
}

TEST(ArchiveRule, ATabBackWaitsItsWholeTimeAgain) {
  const base::Time back = base::Time::Now();
  const std::optional<base::TimeDelta> after = InSpace(false, base::Hours(12));
  const std::optional<base::Time> due = DueAt(back, after);
  ASSERT_TRUE(due);
  EXPECT_EQ(*due, back + base::Hours(12));
  EXPECT_GT(*due, back);
  EXPECT_LT(*DueAt(back - base::Hours(20), after), back);
}

TEST(ArchiveRule, ATabAnotherComputerShowsWaitsForItsListUpToThirtyDays) {
  const base::Time now = base::Time::Now();
  const std::optional<base::TimeDelta> after = InSpace(false, base::Hours(12));
  const std::optional<base::Time> due = DueAt(now - base::Days(3), after);
  ASSERT_TRUE(due);
  EXPECT_LT(*due, now);
  const std::optional<base::Time> held = ShownElsewhere(due, now - base::Days(2));
  ASSERT_TRUE(held);
  EXPECT_EQ(*held, now - base::Days(2) + base::Days(30));
  EXPECT_LT(*ShownElsewhere(due, now - base::Days(31)), now);
  EXPECT_EQ(ShownElsewhere(due, std::nullopt), due);
  EXPECT_EQ(ShownElsewhere(DueAt(now, base::Days(60)), now), now + base::Days(60));
  EXPECT_EQ(ShownElsewhere(DueAt(now, FromPref(kNever, base::Hours(12))), now), std::nullopt);
}

TEST(ArchiveRule, ATabSeenAtTheStartOfTimeWithAnEndlessWaitIsNeverDue) {
  const base::Time seen = base::Time::FromTimeT(std::numeric_limits<time_t>::min());
  ASSERT_TRUE(seen.is_min());
  const std::optional<base::TimeDelta> after = FromPref(1e300, base::Hours(12));
  ASSERT_TRUE(after && after->is_max());
  EXPECT_EQ(DueAt(seen, after), base::Time::Max());
}

const base::Time kNow = base::Time::FromMillisecondsSinceUnixEpoch(1'700'000'000'000);

std::vector<double> PrefSeconds() {
  return {kNever,
          0,
          -0.0,
          -1.5,
          -2,
          -std::numeric_limits<double>::infinity(),
          std::numeric_limits<double>::quiet_NaN(),
          std::numeric_limits<double>::denorm_min(),
          1e-9,
          0.5,
          1,
          3600,
          12 * 3600.,
          30 * 86400.,
          1e15,
          1e300,
          std::numeric_limits<double>::max(),
          std::numeric_limits<double>::infinity()};
}

std::vector<std::optional<base::TimeDelta>> Afters() {
  std::vector<std::optional<base::TimeDelta>> afters = {std::nullopt};
  for (double seconds : PrefSeconds()) {
    afters.push_back(FromPref(seconds, base::Hours(12)));
  }
  afters.push_back(base::TimeDelta::Max());
  return afters;
}

std::vector<base::Time> Times() {
  return {base::Time(),
          base::Time::Min(),
          base::Time::Max(),
          base::Time::UnixEpoch(),
          kNow - base::Days(10000),
          kNow - base::Days(31),
          kNow - base::Days(30),
          kNow - base::Hours(12) - base::Microseconds(1),
          kNow - base::Hours(12),
          kNow - base::Microseconds(1),
          kNow,
          kNow + base::Microseconds(1),
          kNow + base::Days(2),
          kNow + base::Days(10000)};
}

TEST(ArchiveRule, OnlyNeverNeverArchivesAndAnythingElseNotAfterIsTheDefault) {
  for (double seconds : PrefSeconds()) {
    const std::optional<base::TimeDelta> after = FromPref(seconds, base::Hours(12));
    EXPECT_EQ(after.has_value(), seconds != kNever) << seconds;
    if (after) {
      EXPECT_FALSE(after->is_negative()) << seconds;
      EXPECT_EQ(*after, seconds > 0 ? base::Seconds(seconds) : base::Hours(12)) << seconds;
    }
  }
}

TEST(ArchiveRule, ATabIsNeverDueBeforeItWasLastSeenAndLaterAfterNeverComesSooner) {
  size_t tried = 0;
  for (base::Time seen : Times()) {
    for (const std::optional<base::TimeDelta>& after : Afters()) {
      const std::optional<base::Time> due = DueAt(seen, after);
      ++tried;
      ASSERT_EQ(due.has_value(), after.has_value());
      if (!due) {
        continue;
      }
      EXPECT_GE(*due, seen);
      for (const std::optional<base::TimeDelta>& longer : Afters()) {
        if (longer && *longer >= *after) {
          EXPECT_GE(*DueAt(seen, longer), *due);
        }
      }
      for (base::Time later : Times()) {
        if (later >= seen) {
          EXPECT_GE(*DueAt(later, after), *due);
        }
      }
      const bool archived_now = *due <= kNow;
      for (const std::optional<base::TimeDelta>& shorter : Afters()) {
        if (shorter && *shorter <= *after && archived_now) {
          EXPECT_LE(*DueAt(seen, shorter), kNow);
        }
      }
    }
  }
  EXPECT_EQ(tried, Times().size() * Afters().size());
}

TEST(ArchiveRule, AnAgentsSpaceNeverArchivesWhateverTheTimes) {
  for (const std::optional<base::TimeDelta>& after : Afters()) {
    EXPECT_EQ(InSpace(true, after), std::nullopt);
    EXPECT_EQ(InSpace(false, after), after);
    for (base::Time seen : Times()) {
      for (base::Time since : Times()) {
        EXPECT_EQ(ShownElsewhere(DueAt(seen, InSpace(true, after)), since), std::nullopt);
      }
    }
  }
}

TEST(ArchiveRule, BeingShownElsewhereOnlyEverHoldsATabLongerAndForThirtyDaysAtMost) {
  for (base::Time seen : Times()) {
    for (const std::optional<base::TimeDelta>& after : Afters()) {
      const std::optional<base::Time> due = DueAt(seen, after);
      EXPECT_EQ(ShownElsewhere(due, std::nullopt), due);
      for (base::Time since : Times()) {
        const std::optional<base::Time> held = ShownElsewhere(due, since);
        ASSERT_EQ(held.has_value(), due.has_value());
        if (!held) {
          continue;
        }
        EXPECT_GE(*held, *due);
        EXPECT_GE(*held, since + kShownElsewhereFor);
        EXPECT_TRUE(*held == *due || *held == since + kShownElsewhereFor);
        for (base::Time later : Times()) {
          if (later >= since) {
            EXPECT_GE(*ShownElsewhere(due, later), *held);
          }
        }
        if (since + kShownElsewhereFor <= kNow && *due <= kNow) {
          EXPECT_LE(*held, kNow);
        }
      }
    }
  }
}

TEST(ArchiveRule, TakingOutOneProfilesTabsPutsThemBackInOneStep) {
  std::vector<int> items = {1, 2, 3, 4, 5, 6};
  std::vector<std::pair<size_t, int>> taken =
      TakeOut(items, [](int item) { return item % 2 == 0; });
  EXPECT_EQ(items, (std::vector<int>{1, 3, 5}));
  EXPECT_EQ(taken, (std::vector<std::pair<size_t, int>>{{1, 2}, {3, 4}, {5, 6}}));
  PutBack(items, std::move(taken));
  EXPECT_EQ(items, (std::vector<int>{1, 2, 3, 4, 5, 6}));

  EXPECT_TRUE(TakeOut(items, [](int) { return false; }).empty());
  EXPECT_EQ(items, (std::vector<int>{1, 2, 3, 4, 5, 6}));
}

}
}
