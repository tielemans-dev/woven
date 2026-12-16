#include "browser_core/mini_player_place.h"

#include <cmath>
#include <optional>
#include <vector>

#include "base/time/time.h"
#include "testing/gtest/include/gtest/gtest.h"
#include "ui/gfx/geometry/point.h"

namespace browser_core {
namespace {

constexpr gfx::Rect kWorkArea(0, 37, 1728, 1080);

TEST(MiniPlayerPlaceTest, TheFirstShowsTenInFromTheTopRight) {
  EXPECT_EQ(FirstMiniPlayerPlace(gfx::Size(345, 194), std::nullopt, kWorkArea),
            gfx::Rect(1728 - 10 - 345, 37 + 10, 345, 194));
}

TEST(MiniPlayerPlaceTest, OneOfAnotherShapeKeepsTheCornerTheLastWasLeftAt) {
  const gfx::Rect bottom_left(20, 37 + 1080 - 20 - 194, 345, 194);
  EXPECT_EQ(FirstMiniPlayerPlace(gfx::Size(300, 300), bottom_left, kWorkArea),
            gfx::Rect(20, 37 + 1080 - 20 - 300, 300, 300));
  const gfx::Rect top_right(1728 - 10 - 345, 47, 345, 194);
  EXPECT_EQ(FirstMiniPlayerPlace(gfx::Size(258, 194), top_right, kWorkArea),
            gfx::Rect(1728 - 10 - 258, 47, 258, 194));
}

TEST(MiniPlayerPlaceTest, APositionOnAnotherDisplayDoesNotMoveTheNextPlayerThere) {
  constexpr gfx::Rect kOther(-1440, 30, 1440, 870);
  const gfx::Size size(320, 180);
  EXPECT_EQ(FirstMiniPlayerPlace(size, gfx::Rect(200, 180, 320, 180), kOther),
            gfx::Rect(-330, 40, 320, 180));
  EXPECT_EQ(FirstMiniPlayerPlace(size, gfx::Rect(-330, 40, 320, 180), kWorkArea),
            gfx::Rect(1398, 47, 320, 180));
  EXPECT_EQ(FirstMiniPlayerPlace(size, gfx::Rect(-860, 80, 320, 180), kOther),
            gfx::Rect(-860, 80, 320, 180));
}

TEST(MiniPlayerPlaceTest, ItsKeptOnTheScreen) {
  EXPECT_EQ(FirstMiniPlayerPlace(gfx::Size(345, 194), gfx::Rect(1600, 500, 345, 194), kWorkArea),
            gfx::Rect(1728 - 345, 500, 345, 194));
  EXPECT_EQ(FirstMiniPlayerPlace(gfx::Size(345, 194), std::nullopt, gfx::Rect(0, 0, 350, 200)),
            gfx::Rect(0, 6, 345, 194));
}

constexpr gfx::Size kSize(345, 194);

gfx::Rect At(int x, int y) {
  return gfx::Rect(gfx::Point(x, y), kSize);
}

TEST(MiniPlayerRestTest, AThrowLandsItInTheCornerWithinFortyFiveDegrees) {
  EXPECT_EQ(MiniPlayerRest(At(1373, 47), gfx::Vector2dF(-1500, 900), gfx::Vector2dF(), kWorkArea),
            At(10, 913));
  EXPECT_EQ(MiniPlayerRest(At(700, 480), gfx::Vector2dF(), gfx::Vector2dF(8, 8), kWorkArea),
            At(1373, 913));
}

TEST(MiniPlayerRestTest, AThrowWithNoCornerThatNearGoesOnToTheSide) {
  EXPECT_EQ(MiniPlayerRest(At(100, 480), gfx::Vector2dF(-2000, 0), gfx::Vector2dF(), kWorkArea),
            At(10, 480));
}

TEST(MiniPlayerRestTest, AReleaseNearASideOrTwoCatchesItThere) {
  EXPECT_EQ(MiniPlayerRest(At(40, 480), gfx::Vector2dF(100, 0), gfx::Vector2dF(), kWorkArea),
            At(10, 480));
  EXPECT_EQ(MiniPlayerRest(At(1350, 900), gfx::Vector2dF(), gfx::Vector2dF(), kWorkArea),
            At(1373, 913));
  EXPECT_EQ(MiniPlayerRest(At(-50, 480), gfx::Vector2dF(), gfx::Vector2dF(), kWorkArea),
            At(10, 480));
}

TEST(MiniPlayerRestTest, ASlowReleaseAwayFromTheSidesStays) {
  EXPECT_EQ(MiniPlayerRest(At(700, 480), gfx::Vector2dF(300, 0), gfx::Vector2dF(5, 0), kWorkArea),
            std::nullopt);
}

std::vector<MiniPlayerMove> DragLeft(base::TimeTicks start) {
  return {{start, gfx::Point(1350, 250)},
          {start + base::Milliseconds(50), gfx::Point(1300, 250)},
          {start + base::Milliseconds(100), gfx::Point(1250, 250)},
          {start + base::Milliseconds(150), gfx::Point(1200, 250)},
          {start + base::Milliseconds(200), gfx::Point(1160, 250)}};
}

TEST(MiniPlayerReleaseTest, ARestBeforeTheReleaseReadsAsOne) {
  const base::TimeTicks start = base::TimeTicks() + base::Seconds(10);
  const base::TimeTicks released = start + base::Milliseconds(400);
  EXPECT_EQ(MiniPlayerReleaseVelocity(DragLeft(start), released), gfx::Vector2dF());
  EXPECT_EQ(MiniPlayerLastMove(DragLeft(start), released), gfx::Vector2dF());
  EXPECT_EQ(MiniPlayerRest(gfx::Rect(1160, 250, 345, 194),
                           MiniPlayerReleaseVelocity(DragLeft(start), released),
                           MiniPlayerLastMove(DragLeft(start), released), kWorkArea),
            std::nullopt);
}

TEST(MiniPlayerReleaseTest, AThrowStillReadsAsOne) {
  const base::TimeTicks start = base::TimeTicks() + base::Seconds(10);
  const base::TimeTicks released = start + base::Milliseconds(210);
  const gfx::Vector2dF velocity = MiniPlayerReleaseVelocity(DragLeft(start), released);
  EXPECT_NEAR(velocity.x(), -90 / 0.11, 0.01);
  EXPECT_EQ(velocity.y(), 0);
  EXPECT_GT(velocity.Length(), kMiniPlayerThrowSpeed);
  EXPECT_EQ(MiniPlayerLastMove(DragLeft(start), released), gfx::Vector2dF(-40, 0));
}

MiniPlayerMoves OutlineDragLeft(base::TimeTicks start, base::TimeTicks released) {
  MiniPlayerMoves moves;
  const gfx::Point window(1350, 250);
  moves.Window(window, start);
  for (const MiniPlayerMove& move : DragLeft(start)) {
    moves.Outline(move.at, move.when);
    moves.Window(window, move.when);
  }
  moves.Outline(gfx::Point(1160, 250), released);
  moves.Window(window, released);
  moves.Window(gfx::Point(1160, 250), released);
  return moves;
}

TEST(MiniPlayerReleaseTest, AnOutlineLetGoAfterARestStays) {
  const base::TimeTicks start = base::TimeTicks() + base::Seconds(10);
  const base::TimeTicks released = start + base::Milliseconds(700);
  const MiniPlayerMoves moves = OutlineDragLeft(start, released);
  EXPECT_EQ(moves.moves(), DragLeft(start));
  EXPECT_EQ(MiniPlayerReleaseVelocity(moves.moves(), released), gfx::Vector2dF());
  EXPECT_EQ(MiniPlayerRest(gfx::Rect(1160, 250, 345, 194),
                           MiniPlayerReleaseVelocity(moves.moves(), released),
                           MiniPlayerLastMove(moves.moves(), released), kWorkArea),
            std::nullopt);
}

TEST(MiniPlayerReleaseTest, AnOutlineThrownStillReadsAsOne) {
  const base::TimeTicks start = base::TimeTicks() + base::Seconds(10);
  const base::TimeTicks released = start + base::Milliseconds(210);
  const MiniPlayerMoves moves = OutlineDragLeft(start, released);
  EXPECT_NEAR(MiniPlayerReleaseVelocity(moves.moves(), released).x(), -90 / 0.11, 0.01);
  EXPECT_EQ(MiniPlayerLastMove(moves.moves(), released), gfx::Vector2dF(-40, 0));
}

TEST(MiniPlayerReleaseTest, WithTheWindowMovingItsBoundsAreTheMoves) {
  const base::TimeTicks start = base::TimeTicks() + base::Seconds(10);
  MiniPlayerMoves moves;
  for (const MiniPlayerMove& move : DragLeft(start)) {
    moves.Window(move.at, move.when);
    moves.Window(move.at, move.when + base::Milliseconds(5));
  }
  EXPECT_EQ(moves.moves(), DragLeft(start));
}

TEST(MiniPlayerReleaseTest, WithNoMoveThatOldItsFromTheFirst) {
  const base::TimeTicks start = base::TimeTicks() + base::Seconds(10);
  const std::vector<MiniPlayerMove> flick = {
      {start, gfx::Point(700, 480)}, {start + base::Milliseconds(40), gfx::Point(600, 480)}};
  EXPECT_NEAR(MiniPlayerReleaseVelocity(flick, start + base::Milliseconds(50)).x(), -2000, 0.01);
  EXPECT_EQ(MiniPlayerReleaseVelocity(flick, start), gfx::Vector2dF());
  EXPECT_EQ(MiniPlayerReleaseVelocity({}, start), gfx::Vector2dF());
}

TEST(MiniPlayerSpringTest, ItStartsAtTheReleasesSpeedAndSettles) {
  const gfx::Vector2dF offset(1363, -866);
  const gfx::Vector2dF velocity(-1500, 900);
  EXPECT_EQ(MiniPlayerSpring(offset, velocity, 0), offset);
  const gfx::Vector2dF moved = MiniPlayerSpring(offset, velocity, 1e-4) - offset;
  EXPECT_NEAR(moved.x() / 1e-4, velocity.x(), 5);
  EXPECT_NEAR(moved.y() / 1e-4, velocity.y(), 5);
  const double settle = MiniPlayerSettleSeconds(offset, velocity);
  EXPECT_GT(settle, 0.9);
  EXPECT_LT(settle, 1.6);
  for (double seconds = settle; seconds < settle + 1; seconds += 0.01) {
    EXPECT_LE(MiniPlayerSpring(offset, velocity, seconds).Length(), 0.5 * std::sqrt(2.0))
        << seconds;
  }
  EXPECT_EQ(MiniPlayerSettleSeconds(gfx::Vector2dF(), gfx::Vector2dF()), 0);
}

}
}
