#include "browser_core/space.h"

#include <algorithm>
#include <cstdint>
#include <iterator>
#include <map>
#include <set>
#include <string>
#include <vector>

#include "base/no_destructor.h"
#include "base/test/task_environment.h"
#include "browser_core/auto_archive.h"
#include "browser_core/closing_way_back.h"
#include "browser_core/favorites.h"
#include "browser_core/host.h"
#include "browser_core/session.h"
#include "testing/gtest/include/gtest/gtest.h"
#include "url/gurl.h"

namespace browser_core {

bc_id NewId() {
  static bc_id last = 1000;
  return ++last;
}

std::map<bc_id, int>& SpaceChangesTold() {
  static base::NoDestructor<std::map<bc_id, int>> told;
  return *told;
}

const bc_host& Host() {
  static const bc_host host = [] {
    bc_host counting{};
    counting.space_changed = [](void*, bc_id space) { ++SpaceChangesTold()[space]; };
    return counting;
  }();
  return host;
}

void SessionChanged() {}

void ScheduleAutoArchive() {}

void BoostSpacesChanged() {}
void PageLogsSpacesChanged() {}
void PageInFieldsSpacesChanged() {}
void AgentPagesSpacesChanged() {}
void BoostSpaceGone(bc_id) {}

std::set<bc_id>& ShownFavorites() {
  static base::NoDestructor<std::set<bc_id>> tabs;
  return *tabs;
}

bool Favorites::ShownIn(bc_id tab, const Space&) {
  return ShownFavorites().contains(tab);
}

namespace {

using Rows = std::vector<bc_id>;

class SpaceTest : public testing::Test {
 protected:
  void SetUp() override {
    work_ = Space::Create("Work");
    home_ = Space::Create("Home");
  }

  void TearDown() override {
    Space::Delete(work_->id());
    Space::Delete(home_->id());
    ShownFavorites().clear();
  }

  bc_id NextInWork(bc_id tab) const {
    return work_->NextAfterLeaving(tab, [](bc_id) { return true; });
  }

  void Fill() {
    work_->AddPinned(1, 0, 0, Url(1));
    docs_ = work_->AddFolder("Docs", 0, 1);
    work_->AddPinned(2, docs_, 0, Url(2));
    notes_ = work_->AddFolder("Notes", docs_, 1);
    work_->AddPinned(3, notes_, 0, Url(3));
    work_->AddPinned(4, notes_, 1, Url(4));
    ASSERT_TRUE(work_->Split(4, 3, GURL()));
    work_->AddPinned(5, docs_, 2, Url(5));
    work_->AddPinned(6, 0, 2, Url(6));
    work_->SetFolderIcon(docs_, "star");
    work_->SetOpen(notes_, false);
    home_->AddPinned(7, 0, 0, Url(7));
    ASSERT_EQ(work_->pinned_rows(), (Rows{1, docs_, 2, notes_, 3, 4, 5, 6}));
  }

  static GURL Url(bc_id tab) { return GURL("https://example.com/" + std::to_string(tab)); }

  void FillToday() {
    for (bc_id tab = 11; tab <= 15; ++tab) {
      work_->AddAt(tab, work_->today().size());
    }
  }

  base::test::TaskEnvironment task_environment_;
  Space* work_ = nullptr;
  Space* home_ = nullptr;
  bc_id docs_ = 0;
  bc_id notes_ = 0;
};

TEST_F(SpaceTest, ManyChangesInOneTaskTellTheAppOncePerSpace) {
  task_environment_.RunUntilIdle();
  SpaceChangesTold().clear();
  for (bc_id tab = 1; tab <= 300; ++tab) {
    work_->AddAt(tab, work_->today().size());
    work_->RestoreNodes(Space::Node(), {});
  }
  home_->AddAt(301, 0);
  task_environment_.RunUntilIdle();
  EXPECT_EQ(SpaceChangesTold(), (std::map<bc_id, int>{{work_->id(), 1}, {home_->id(), 1}}));

  work_->Remove(1);
  task_environment_.RunUntilIdle();
  EXPECT_EQ(SpaceChangesTold()[work_->id()], 2);
  EXPECT_EQ(work_->today().size(), 299u);
}

TEST_F(SpaceTest, AnExpectedTabIsTheSpacesFromWhenItsMadeUntilItsPlacedOrGone) {
  work_->Expect(7);
  EXPECT_EQ(Space::Holding(7), work_);
  EXPECT_FALSE(work_->Has(7));
  EXPECT_EQ(work_->today(), Rows{});
  work_->Add(7, 0, false);
  EXPECT_EQ(Space::Holding(7), work_);
  EXPECT_EQ(work_->today(), Rows{7});
  work_->Remove(7);
  EXPECT_EQ(Space::Holding(7), nullptr);
  work_->Expect(8);
  work_->Remove(8);
  EXPECT_EQ(Space::Holding(8), nullptr);
  home_->Expect(9);
  work_->Add(9, 0, false);
  EXPECT_EQ(Space::Holding(9), work_);
}

TEST_F(SpaceTest, ATabAPageOpenedIsItsOpenersSpacesAfterTheOpenerClosedOrLeft) {
  work_->Add(5, 0, false);
  work_->Expect(7);
  work_->Remove(5);
  EXPECT_EQ(Space::Holding(7), work_);
  work_->Add(6, 0, false);
  work_->Expect(8);
  work_->Remove(6);
  home_->Add(6, 0, false);
  EXPECT_EQ(Space::Holding(8), work_);
}

TEST_F(SpaceTest, ASpaceIsFoundByItsNodeWhileItIsTheUsers) {
  const base::Uuid work = work_->node().id;
  ASSERT_TRUE(work.is_valid());
  EXPECT_EQ(Space::WithNode(work), work_);
  EXPECT_EQ(Space::WithNode(base::Uuid()), nullptr);

  Space* agent = Space::Create("Claude Code", 0, Space::Agent{.id = "claude", .name = "Claude"});
  const base::Uuid agents = agent->node().id;
  EXPECT_EQ(Space::WithNode(agents), nullptr);
  Space::Delete(agent->id());

  Space::Delete(work_->id());
  EXPECT_EQ(Space::WithNode(work), nullptr);
  work_ = Space::Create("Work");
}

TEST_F(SpaceTest, AFolderMovesWholeAndInOrderToTheBottomOfThePinnedTabs) {
  Fill();
  const base::Uuid node = work_->NodeOf(docs_)->id;

  home_->TakeFolder(*work_, docs_, {});

  EXPECT_EQ(home_->pinned_rows(), (Rows{7, docs_, 2, notes_, 3, 4, 5}));
  EXPECT_EQ(work_->pinned_rows(), (Rows{1, 6}));
  EXPECT_EQ(Space::HoldingFolder(docs_), home_);
  EXPECT_EQ(Space::HoldingFolder(notes_), home_);
  EXPECT_EQ(Space::Holding(3), home_);

  EXPECT_EQ(home_->FolderOf(docs_), 0u);
  EXPECT_EQ(home_->FolderOf(2), docs_);
  EXPECT_EQ(home_->FolderOf(notes_), docs_);
  EXPECT_EQ(home_->FolderOf(3), notes_);
  EXPECT_EQ(home_->FolderOf(4), notes_);
  EXPECT_EQ(home_->FolderOf(5), docs_);

  EXPECT_EQ(home_->FolderName(docs_), "Docs");
  EXPECT_EQ(home_->FolderIcon(docs_), "star");
  EXPECT_TRUE(home_->IsOpen(docs_));
  EXPECT_EQ(home_->FolderName(notes_), "Notes");
  EXPECT_FALSE(home_->IsOpen(notes_));

  for (bc_id tab : Rows{2, 3, 4, 5}) {
    EXPECT_EQ(home_->PinnedUrl(tab), Url(tab));
    EXPECT_FALSE(work_->Has(tab));
  }
  EXPECT_EQ(home_->Panes(3), (Rows{3, 4}));
  EXPECT_TRUE(work_->Panes(3).empty());

  ASSERT_TRUE(home_->NodeOf(docs_));
  EXPECT_NE(home_->NodeOf(docs_)->id, node);
  EXPECT_TRUE(home_->NodeOf(3));
  EXPECT_FALSE(work_->NodeOf(docs_));
  EXPECT_FALSE(work_->NodeOf(3));
  EXPECT_TRUE(home_->NodeOf(7)->position.LessThan(home_->NodeOf(docs_)->position));
}

TEST_F(SpaceTest, AnExistingSplitCanTakeASecondAxisWithoutLosingItsTabs) {
  FillToday();
  ASSERT_TRUE(work_->Split(12, 11, GURL()));
  ASSERT_TRUE(work_->SetShares(11, {3, 2}));
  ASSERT_TRUE(work_->Split(13, 12, GURL(), false, true));
  EXPECT_EQ(work_->SplitLayout(11), "H.V..");
  EXPECT_EQ(work_->Shares(12), (std::vector<double>{0.6, 0.2, 0.2}));
  ASSERT_TRUE(work_->Split(14, 11, GURL(), false, true));
  EXPECT_EQ(work_->Panes(11), (Rows{11, 14, 12, 13}));
  EXPECT_EQ(work_->today(), (Rows{11, 14, 12, 13, 15}));
  EXPECT_FALSE(work_->Split(15, 11, GURL()));
  EXPECT_FALSE(work_->SetSplitLayout(11, "H.V.."));
  EXPECT_EQ(work_->SplitLayout(13), "HV..V..");
  work_->Separate(12);
  EXPECT_EQ(work_->today(), (Rows{11, 14, 13, 12, 15}));
  EXPECT_EQ(work_->SplitLayout(11), "HV...");
  EXPECT_EQ(work_->Shares(11), (std::vector<double>{0.3, 0.3, 0.4}));
  work_->Remove(11);
  EXPECT_EQ(work_->Panes(13), (Rows{14, 13}));
  EXPECT_EQ(work_->Shares(13), (std::vector<double>{0.6, 0.4}));
  EXPECT_TRUE(work_->SplitLayout(13).empty());
}

TEST_F(SpaceTest, ASplitsNameAndIconAreItsOwnAndGoWithIt) {
  Fill();
  EXPECT_TRUE(work_->SetSplitName(4, "Reading"));
  EXPECT_TRUE(work_->SetSplitIcon(3, "📚"));
  EXPECT_FALSE(work_->SetSplitName(1, "Alone"));
  EXPECT_EQ(work_->SplitName(3), "Reading");
  EXPECT_EQ(work_->SplitIcon(4), "📚");
  EXPECT_EQ(work_->SplitName(1), "");

  home_->TakeFolder(*work_, docs_, {});
  EXPECT_EQ(home_->SplitName(3), "Reading");
  EXPECT_EQ(home_->SplitIcon(4), "📚");

  home_->Separate(4);
  EXPECT_EQ(home_->SplitName(3), "");
  ASSERT_TRUE(home_->Split(4, 3, GURL()));
  EXPECT_EQ(home_->SplitName(3), "");
  EXPECT_EQ(home_->SplitIcon(4), "");
}

std::string Broken(const Space& space);

TEST_F(SpaceTest, ASpaceWhoseTabsAreCopiedKeepsEveryRowFolderSplitAndNode) {
  Fill();
  FillToday();
  work_->Add(20, 12, false);
  ASSERT_TRUE(work_->SetSplitName(3, "Reading"));
  const base::Uuid docs_node = work_->NodeOf(docs_)->id;
  const base::Uuid pinned_node = work_->NodeOf(3)->id;
  const Rows today = work_->today();

  std::map<bc_id, bc_id> copies;
  for (bc_id tab : work_->pinned_rows()) {
    if (!work_->IsFolder(tab)) {
      copies[tab] = tab + 100;
    }
  }
  for (bc_id tab : today) {
    copies[tab] = tab + 100;
  }
  work_->Retab(copies);

  EXPECT_EQ(work_->pinned_rows(), (Rows{101, docs_, 102, notes_, 103, 104, 105, 106}));
  Rows moved;
  for (bc_id tab : today) {
    moved.push_back(tab + 100);
  }
  EXPECT_EQ(work_->today(), moved);
  EXPECT_EQ(work_->FolderOf(103), notes_);
  EXPECT_EQ(work_->FolderOf(105), docs_);
  EXPECT_EQ(work_->PinnedUrl(104), Url(4));
  EXPECT_EQ(work_->Panes(103), (Rows{103, 104}));
  EXPECT_EQ(work_->SplitName(104), "Reading");
  EXPECT_EQ(work_->FolderName(docs_), "Docs");
  EXPECT_FALSE(work_->IsOpen(notes_));
  ASSERT_TRUE(work_->NodeOf(103));
  EXPECT_EQ(work_->NodeOf(103)->id, pinned_node);
  EXPECT_EQ(work_->NodeOf(docs_)->id, docs_node);
  EXPECT_FALSE(work_->Has(3));
  EXPECT_EQ(Space::Holding(103), work_);
  EXPECT_EQ(Space::Holding(3), nullptr);
  EXPECT_EQ(Broken(*work_), "");
}

TEST_F(SpaceTest, TabsCopiedToAnotherProfileTakeTheirPlaces) {
  Fill();

  home_->TakeFolder(*work_, docs_, {{2, 12}, {3, 13}, {4, 14}, {5, 15}});

  EXPECT_EQ(home_->pinned_rows(), (Rows{7, docs_, 12, notes_, 13, 14, 15}));
  EXPECT_EQ(home_->FolderOf(13), notes_);
  EXPECT_EQ(home_->PinnedUrl(14), Url(4));
  EXPECT_EQ(home_->Panes(13), (Rows{13, 14}));
  EXPECT_FALSE(home_->Has(3));
  EXPECT_EQ(work_->pinned_rows(), (Rows{1, 6}));
}

TEST_F(SpaceTest, OnlyAFolderMovesAndNeverIntoAWindowsOwnSpace) {
  Fill();
  Space* little = Space::CreateOwn("Default", Space::Own::kLittle);

  little->TakeFolder(*work_, docs_, {});
  home_->TakeFolder(*work_, 2, {});
  work_->TakeFolder(*work_, docs_, {});

  EXPECT_EQ(work_->pinned_rows(), (Rows{1, docs_, 2, notes_, 3, 4, 5, 6}));
  EXPECT_TRUE(little->pinned_rows().empty());
  EXPECT_EQ(home_->pinned_rows(), (Rows{7}));
  Space::Delete(little->id());
}

TEST_F(SpaceTest, ASpaceHasOneLiveFolderOfASourceAndOnlyTheUsersHaveAny) {
  Fill();
  work_->SetFolderLive(docs_, BC_LIVE_PULL_REQUESTS);
  EXPECT_EQ(work_->FolderLive(docs_), BC_LIVE_PULL_REQUESTS);
  EXPECT_EQ(work_->LiveFolderOf(BC_LIVE_PULL_REQUESTS), docs_);
  work_->SetFolderLive(notes_, BC_LIVE_PULL_REQUESTS);
  work_->SetFolderLive(notes_, 7);
  EXPECT_EQ(work_->FolderLive(notes_), 0);

  Space* agent = Space::Create("Claude Code", 0, Space::Agent{.id = "claude", .name = "Claude"});
  const bc_id agents = agent->AddFolder("Pull Requests", 0, 0);
  agent->SetFolderLive(agents, BC_LIVE_PULL_REQUESTS);
  EXPECT_EQ(agent->FolderLive(agents), 0);
  Space::Delete(agent->id());

  const bc_id homes = home_->AddFolder("Pull Requests", 0, 1);
  home_->SetFolderLive(homes, BC_LIVE_PULL_REQUESTS);
  home_->TakeFolder(*work_, docs_, {});
  EXPECT_EQ(home_->FolderLive(docs_), 0);
  EXPECT_EQ(home_->LiveFolderOf(BC_LIVE_PULL_REQUESTS), homes);
  EXPECT_EQ(work_->LiveFolderOf(BC_LIVE_PULL_REQUESTS), 0u);

  Space* agents_space = Space::Create("Codex", 0, Space::Agent{.id = "codex", .name = "Codex"});
  agents_space->TakeFolder(*home_, homes, {});
  EXPECT_TRUE(agents_space->IsFolder(homes));
  EXPECT_EQ(agents_space->FolderLive(homes), 0);
  EXPECT_FALSE(agents_space->TakesLiveFolder(BC_LIVE_PULL_REQUESTS));
  EXPECT_EQ(home_->LiveFolderOf(BC_LIVE_PULL_REQUESTS), 0u);
  EXPECT_TRUE(home_->TakesLiveFolder(BC_LIVE_PULL_REQUESTS));
  home_->TakeFolder(*agents_space, homes, {});
  EXPECT_EQ(home_->FolderLive(homes), 0);
  Space::Delete(agents_space->id());
  home_->SetFolderLive(homes, BC_LIVE_PULL_REQUESTS);

  home_->SetFolderLive(homes, 0);
  EXPECT_EQ(home_->LiveFolderOf(BC_LIVE_PULL_REQUESTS), 0u);
  EXPECT_TRUE(home_->IsFolder(homes));
}

TEST_F(SpaceTest, ASpaceMovedTakesANewPlaceAndTheOthersKeepTheirs) {
  Space* play = Space::Create("Play");
  auto order = [] {
    Rows ids;
    for (Space* space : Space::All()) {
      ids.push_back(space->id());
    }
    return ids;
  };
  const syncer::UniquePosition work = work_->node().position;
  const syncer::UniquePosition home = home_->node().position;

  Space::MoveAfter(play->id(), 0);
  EXPECT_EQ(order(), (Rows{play->id(), work_->id(), home_->id()}));
  EXPECT_TRUE(work_->node().position.Equals(work));
  EXPECT_TRUE(home_->node().position.Equals(home));
  EXPECT_TRUE(play->node().position.LessThan(work));

  Space::MoveAfter(play->id(), work_->id());
  EXPECT_EQ(order(), (Rows{work_->id(), play->id(), home_->id()}));
  Space::MoveAfter(play->id(), home_->id());
  EXPECT_EQ(order(), (Rows{work_->id(), home_->id(), play->id()}));
  const syncer::UniquePosition last = play->node().position;
  EXPECT_TRUE(home.LessThan(last));
  Space::MoveAfter(play->id(), home_->id());
  Space::MoveAfter(play->id(), play->id());
  Space::MoveAfter(play->id(), 999999);
  EXPECT_EQ(order(), (Rows{work_->id(), home_->id(), play->id()}));
  EXPECT_TRUE(play->node().position.Equals(last));
  Space::Delete(play->id());
}

TEST_F(SpaceTest, ATodayTabIsANodeOfItsOwnThatKeepsItsIdPinnedAndUnpinned) {
  Fill();
  work_->AddAt(20, 0);
  work_->AddAt(21, 1);
  work_->AddAt(22, 0);
  ASSERT_EQ(work_->today(), (Rows{22, 20, 21}));
  const Space::Node* top = work_->NodeOf(22);
  ASSERT_TRUE(top && work_->NodeOf(20) && work_->NodeOf(21));
  EXPECT_TRUE(top->position.LessThan(work_->NodeOf(20)->position));
  EXPECT_TRUE(work_->NodeOf(20)->position.LessThan(work_->NodeOf(21)->position));
  const base::Uuid id = work_->NodeOf(21)->id;
  EXPECT_NE(id, work_->NodeOf(20)->id);

  work_->Move(21, true, 0, 0, [](bc_id) { return Url(21); });
  ASSERT_TRUE(work_->NodeOf(21));
  EXPECT_EQ(work_->NodeOf(21)->id, id);
  EXPECT_TRUE(work_->NodeOf(21)->position.LessThan(work_->NodeOf(1)->position));
  work_->Move(21, false, 0, 0, [](bc_id) { return GURL(); });
  ASSERT_TRUE(work_->NodeOf(21));
  EXPECT_EQ(work_->NodeOf(21)->id, id);
  EXPECT_TRUE(work_->NodeOf(21)->position.LessThan(work_->NodeOf(22)->position));

  work_->Remove(20);
  EXPECT_FALSE(work_->NodeOf(20));

  Space* little = Space::CreateOwn("Default", Space::Own::kLittle);
  little->AddAt(30, 0);
  EXPECT_FALSE(little->NodeOf(30));
  Space::Delete(little->id());
}

TEST_F(SpaceTest, ATabOpenedBehindLandsRightBelowItsOpenerAfterTheTabsItAlreadyOpened) {
  work_->Add(20, 0, false);
  work_->Add(21, 0, false);  // a tab with no opener goes to the top of Today
  EXPECT_EQ(work_->today(), (Rows{21, 20}));
  work_->Add(22, 21, false);  // ⌘-click in a page
  EXPECT_EQ(work_->today(), (Rows{21, 22, 20}));
  work_->Add(23, 21, false);  // the bar's ⌘↩ from the same tab
  EXPECT_EQ(work_->today(), (Rows{21, 22, 23, 20}));
  work_->Add(24, 0, true);  // ⌘T still goes to the top of Today
  EXPECT_EQ(work_->today(), (Rows{24, 21, 22, 23, 20}));
}

TEST_F(SpaceTest, ATabOpenedBehindFromAPinnedOrFavoriteTabLandsAtTheTopOfToday) {
  Fill();
  work_->Add(20, 0, false);
  work_->Add(21, 1, false);
  EXPECT_EQ(work_->today(), (Rows{21, 20}));
  work_->Add(22, 1, false);
  EXPECT_EQ(work_->today(), (Rows{21, 22, 20}));
  ShownFavorites() = {30};
  work_->Add(23, 30, false);
  EXPECT_EQ(work_->today(), (Rows{23, 21, 22, 20}));
}

TEST_F(SpaceTest, ATabOpenedOverAnotherClosesBackToIt) {
  Fill();
  work_->Add(20, 0, false);
  work_->Add(21, 0, false);
  work_->AddOpenedOver(22, 20);
  EXPECT_EQ(work_->today(), (Rows{22, 21, 20}));
  EXPECT_EQ(NextInWork(22), 20);
  work_->Remove(22);
  work_->AddOpenedOver(23, 1);
  EXPECT_EQ(work_->today(), (Rows{23, 21, 20}));
  EXPECT_EQ(NextInWork(23), 1);
  work_->Remove(23);
  ShownFavorites() = {30};
  work_->AddOpenedOver(24, 30);
  EXPECT_EQ(NextInWork(24), 30);
  ShownFavorites().clear();
  EXPECT_EQ(NextInWork(24), 21);
}

TEST_F(SpaceTest, ATabOpenedOverAnotherForgetsItOnceTheUserGoesElsewhere) {
  work_->Add(20, 0, false);
  work_->Add(21, 0, false);
  work_->AddOpenedOver(22, 20);
  work_->UserShowed(20, 22);
  EXPECT_EQ(NextInWork(22), 20);
  work_->UserShowed(22, 21);
  work_->UserShowed(21, 22);
  EXPECT_EQ(NextInWork(22), 21);
  work_->AddOpenedOver(23, 20);
  work_->AddOpenedOver(24, 20);
  EXPECT_EQ(work_->today(), (Rows{24, 23, 22, 21, 20}));
  EXPECT_EQ(NextInWork(24), 20);
  EXPECT_EQ(NextInWork(23), 22);
}

TEST_F(SpaceTest, AClosedTabGivesWayToTheTabUnderItWhicheverLandsFirst) {
  ShownFavorites() = {30};
  ClosingWayBack way_back;
  work_->AddOpenedOver(24, 30);
  way_back.Closing(24);
  EXPECT_EQ(way_back.Closed(24, NextInWork(24)), 30);
  work_->Remove(24);
  work_->AddOpenedOver(25, 30);
  way_back.Closing(25);
  way_back.Left(25, NextInWork(25));
  work_->ForgetOpeners();
  EXPECT_EQ(NextInWork(25), 0);
  EXPECT_EQ(way_back.Closed(25, NextInWork(25)), 30);
  work_->Remove(25);
}

TEST_F(SpaceTest, AClosedTabKeptByItsPageForgetsTheWayBack) {
  ShownFavorites() = {30};
  ClosingWayBack way_back;
  work_->AddOpenedOver(24, 30);
  way_back.Closing(24);
  way_back.Left(24, NextInWork(24));
  work_->ForgetOpeners();
  way_back.Stayed(24);
  EXPECT_EQ(way_back.Closed(24, NextInWork(24)), 0);
  work_->AddOpenedOver(25, 30);
  way_back.Closing(25);
  way_back.Left(25, NextInWork(25));
  work_->ForgetOpeners();
  way_back.Left(25, NextInWork(25));
  EXPECT_EQ(way_back.Closed(25, 0), 30);
  way_back.Left(26, 30);
  EXPECT_EQ(way_back.Closed(26, 21), 21);
}

TEST_F(SpaceTest, ATodaysFolderBringsItsTabsTogetherAtTheFirstOnesPlace) {
  FillToday();
  const bc_id folder = work_->AddTodayFolder("Trip", {12, 14});
  ASSERT_TRUE(folder);
  EXPECT_TRUE(work_->IsTodayFolder(folder));
  EXPECT_EQ(Space::HoldingFolder(folder), work_);
  EXPECT_EQ(work_->today(), (Rows{11, 12, 14, 13, 15}));
  EXPECT_EQ(work_->TodayFolders(), Rows{folder});
  EXPECT_EQ(work_->TodayFolderTabs(folder), (Rows{12, 14}));
  EXPECT_EQ(work_->FolderName(folder), "Trip");
  EXPECT_TRUE(work_->IsOpen(folder));
  EXPECT_EQ(work_->FolderOf(13), 0u);
  EXPECT_TRUE(work_->pinned_rows().empty());
  ASSERT_TRUE(work_->NodeOf(folder));
}

TEST_F(SpaceTest, ATodaysFolderIsRefusedTabsItCantHold) {
  Fill();
  FillToday();
  EXPECT_FALSE(work_->AddTodayFolder("One", {11}));
  EXPECT_FALSE(work_->AddTodayFolder("Twice", {11, 11}));
  EXPECT_FALSE(work_->AddTodayFolder("Pinned", {1, 11}));
  EXPECT_FALSE(work_->AddTodayFolder("Another Space's", {11, 7}));
  ASSERT_TRUE(work_->Split(13, 12, GURL()));
  EXPECT_FALSE(work_->AddTodayFolder("Half a split", {12, 15}));
  const bc_id whole = work_->AddTodayFolder("A whole split", {12, 13});
  EXPECT_TRUE(whole);
  EXPECT_FALSE(work_->AddTodayFolder("Already in one", {12, 15}));
  EXPECT_EQ(work_->TodayFolders(), Rows{whole});

  Space* agent = Space::Create("Claude Code", 0, Space::Agent{.id = "claude", .name = "Claude"});
  agent->AddAt(21, 0);
  agent->AddAt(22, 1);
  EXPECT_FALSE(agent->AddTodayFolder("Agent's", {21, 22}));
  Space::Delete(agent->id());
  Space* little = Space::CreateOwn("Default", Space::Own::kLittle);
  little->AddAt(31, 0);
  little->AddAt(32, 1);
  EXPECT_FALSE(little->AddTodayFolder("Little's", {31, 32}));
  Space::Delete(little->id());
}

TEST_F(SpaceTest, AnOpenedTabJoinsItsOpenersFolderAndTheLastOutTakesTheFolder) {
  FillToday();
  const bc_id folder = work_->AddTodayFolder("Trip", {12, 13});
  work_->Add(16, 12, false);
  EXPECT_EQ(work_->FolderOf(16), folder);
  EXPECT_EQ(work_->TodayFolderTabs(folder), (Rows{12, 16, 13}));

  work_->Move(12, false, 0, 0, [](bc_id) { return GURL(); });
  work_->Remove(16);
  EXPECT_EQ(work_->FolderOf(12), 0u);
  EXPECT_TRUE(work_->IsTodayFolder(folder));
  EXPECT_EQ(work_->TodayFolderTabs(folder), Rows{13});
  work_->Move(13, false, 0, 0, [](bc_id) { return GURL(); });
  EXPECT_FALSE(work_->IsFolder(folder));
  EXPECT_EQ(Space::HoldingFolder(folder), nullptr);
  EXPECT_TRUE(work_->TodayFolders().empty());
}

TEST_F(SpaceTest, ASpaceWithNoTodaysFolderIsLeftAsItWas) {
  Fill();
  FillToday();
  const auto folders = [&] {
    std::vector<bc_id> of;
    for (bc_id tab = 1; tab <= 7; ++tab) {
      of.push_back(work_->FolderOf(tab));
    }
    return of;
  };
  const Rows pinned = work_->pinned_rows();
  const std::vector<bc_id> before = folders();
  work_->Add(16, 0, false);
  work_->Remove(16);
  EXPECT_EQ(work_->pinned_rows(), pinned);
  EXPECT_EQ(folders(), before);
  EXPECT_EQ(work_->today(), (Rows{11, 12, 13, 14, 15}));
  EXPECT_TRUE(work_->TodayFolders().empty());

  const bc_id folder = work_->AddTodayFolder("Trip", {12, 13});
  ASSERT_TRUE(folder);
  work_->Remove(12);
  work_->Remove(13);
  EXPECT_FALSE(work_->IsFolder(folder));
  EXPECT_TRUE(work_->TodayFolders().empty());
  EXPECT_EQ(work_->pinned_rows(), pinned);
  EXPECT_EQ(folders(), before);
}

TEST_F(SpaceTest, ATodaysFoldersRunIsUnbroken) {
  FillToday();
  const bc_id folder = work_->AddTodayFolder("Trip", {12, 13, 14});
  work_->Move(15, false, 0, 2, [](bc_id) { return GURL(); });
  EXPECT_EQ(work_->today(), (Rows{11, 12, 15, 13, 14}));
  EXPECT_EQ(work_->FolderOf(15), folder);

  work_->Move(11, false, folder, 0, [](bc_id) { return GURL(); });
  EXPECT_EQ(work_->TodayFolderTabs(folder), (Rows{11, 12, 15, 13, 14}));

  work_->Move(15, true, 0, 0, &Url);
  EXPECT_EQ(work_->FolderOf(15), 0u);
  EXPECT_EQ(work_->pinned_rows(), Rows{15});
  EXPECT_EQ(work_->TodayFolderTabs(folder), (Rows{11, 12, 13, 14}));
}

TEST_F(SpaceTest, ATodaysFolderTakesNoPinnedTabAndNoFolder) {
  Fill();
  FillToday();
  const bc_id folder = work_->AddTodayFolder("Trip", {12, 13});
  work_->Move(1, true, folder, 0, &Url);
  EXPECT_TRUE(work_->IsPinned(1));
  EXPECT_EQ(work_->FolderOf(1), 0u);
  work_->Move(docs_, true, folder, 0, &Url);
  work_->Move(folder, true, 0, 0, &Url);
  EXPECT_EQ(work_->FolderOf(docs_), 0u);
  EXPECT_TRUE(work_->IsTodayFolder(folder));
  EXPECT_FALSE(std::ranges::contains(work_->pinned_rows(), folder));
}

TEST_F(SpaceTest, AFolderCrossesTheDividerWholeBothWays) {
  Fill();
  FillToday();
  const bc_id trip = work_->AddTodayFolder("Trip", {12, 13});
  work_->MoveFolder(trip, true, 0, 1, &Url);
  EXPECT_FALSE(work_->IsTodayFolder(trip));
  EXPECT_EQ(work_->pinned_rows(), (Rows{1, trip, 12, 13, docs_, 2, notes_, 3, 4, 5, 6}));
  EXPECT_EQ(work_->PinnedUrl(12), Url(12));
  EXPECT_EQ(work_->today(), (Rows{11, 14, 15}));

  work_->MoveFolder(docs_, false, 0, 1, &Url);
  EXPECT_TRUE(work_->IsTodayFolder(docs_));
  EXPECT_FALSE(work_->IsFolder(notes_));
  EXPECT_EQ(work_->today(), (Rows{11, 2, 3, 4, 5, 14, 15}));
  EXPECT_EQ(work_->TodayFolderTabs(docs_), (Rows{2, 3, 4, 5}));
  EXPECT_FALSE(work_->PinnedUrl(2).is_valid());
  EXPECT_EQ(work_->pinned_rows(), (Rows{1, trip, 12, 13, 6}));

  const bc_id empty = work_->AddFolder("Empty", 0, 0);
  work_->MoveFolder(empty, false, 0, 0, &Url);
  EXPECT_FALSE(work_->IsTodayFolder(empty));
  work_->SetFolderLive(trip, BC_LIVE_PULL_REQUESTS);
  work_->MoveFolder(trip, false, 0, 0, &Url);
  EXPECT_FALSE(work_->IsTodayFolder(trip));

  Space* agent = Space::Create("Claude Code", 0, Space::Agent{.id = "claude", .name = "Claude"});
  const bc_id agents = agent->AddFolder("Agent's", 0, 0);
  agent->AddPinned(41, agents, 0, Url(41));
  agent->MoveFolder(agents, false, 0, 0, &Url);
  EXPECT_FALSE(agent->IsTodayFolder(agents));
  Space::Delete(agent->id());
}

TEST_F(SpaceTest, ATodaysFolderMovesWholeToTheTopOfAnotherSpacesToday) {
  FillToday();
  home_->AddAt(17, 0);
  ASSERT_TRUE(work_->Split(13, 12, GURL()));
  const Rows split = work_->Panes(12);
  const bc_id folder = work_->AddTodayFolder("Trip", {12, 13, 14});
  ASSERT_TRUE(folder);

  Space* agent = Space::Create("Claude Code", 0, Space::Agent{.id = "claude", .name = "Claude"});
  agent->TakeFolder(*work_, folder, {});
  EXPECT_FALSE(agent->IsFolder(folder));
  EXPECT_TRUE(work_->IsTodayFolder(folder));
  Space::Delete(agent->id());

  home_->TakeFolder(*work_, folder, {});
  EXPECT_TRUE(home_->IsTodayFolder(folder));
  EXPECT_FALSE(work_->IsFolder(folder));
  EXPECT_EQ(home_->today().back(), 17u);
  EXPECT_EQ(home_->TodayFolderTabs(folder).size(), 3u);
  EXPECT_EQ(home_->Panes(12), split);
  EXPECT_TRUE(work_->Panes(12).empty());
  EXPECT_EQ(work_->today(), (Rows{11, 15}));
}

TEST_F(SpaceTest, ASpaceMadeWithAnIdAlreadyTakenGetsItsOwn) {
  Space* again = Space::Create("Again", work_->id());
  EXPECT_NE(again->id(), work_->id());
  EXPECT_EQ(Space::FromId(work_->id()), work_);
  EXPECT_EQ(work_->name(), "Work");
  Rows ids;
  for (Space* space : Space::All()) {
    ids.push_back(space->id());
  }
  EXPECT_EQ(ids, (Rows{work_->id(), home_->id(), again->id()}));
  Space::Delete(again->id());
}

TEST_F(SpaceTest, NoPinnedRowIsPutInATodaysFolder) {
  FillToday();
  const bc_id trip = work_->AddTodayFolder("Trip", {12, 13});
  ASSERT_TRUE(trip);
  work_->AddPinned(30, trip, 0, Url(30));
  EXPECT_TRUE(work_->IsPinned(30));
  EXPECT_EQ(work_->FolderOf(30), 0u);
  const bc_id inside = work_->AddFolder("Inside", trip, 0);
  ASSERT_TRUE(inside);
  EXPECT_EQ(work_->FolderOf(inside), 0u);
  EXPECT_FALSE(work_->IsTodayFolder(inside));
  EXPECT_EQ(work_->pinned_rows(), (Rows{inside, 30}));
  EXPECT_EQ(work_->TodayFolderTabs(trip), (Rows{12, 13}));
}

TEST_F(SpaceTest, APinnedFolderGoesToTodayOnlyAsAFolderTodayCanKeep) {
  Fill();
  work_->SetFolderLive(notes_, BC_LIVE_PULL_REQUESTS);
  work_->MoveFolder(docs_, false, 0, 0, &Url);
  EXPECT_FALSE(work_->IsTodayFolder(docs_));
  EXPECT_EQ(work_->FolderLive(notes_), BC_LIVE_PULL_REQUESTS);
  EXPECT_EQ(work_->pinned_rows(), (Rows{1, docs_, 2, notes_, 3, 4, 5, 6}));

  const bc_id empty = work_->AddFolder("Empty", 0, 0);
  work_->MoveFolder(empty, false, 0, 0, &Url);
  EXPECT_FALSE(work_->IsTodayFolder(empty));
  EXPECT_TRUE(work_->IsFolder(empty));
  EXPECT_TRUE(work_->today().empty());

  const bc_id solo = work_->AddFolder("Solo", 0, 0);
  work_->AddPinned(31, solo, 0, Url(31));
  work_->MoveFolder(solo, false, 0, 0, &Url);
  EXPECT_TRUE(work_->IsTodayFolder(solo));
  EXPECT_FALSE(work_->IsPinned(31));
  EXPECT_EQ(work_->FolderOf(31), solo);
  EXPECT_EQ(work_->today(), (Rows{31}));
}

TEST_F(SpaceTest, ATodaysFolderKeepsASplitWholeAndInItsOrder) {
  FillToday();
  ASSERT_TRUE(work_->Split(13, 12, GURL()));
  const bc_id trip = work_->AddTodayFolder("Trip", {14, 13, 12});
  ASSERT_TRUE(trip);
  EXPECT_EQ(work_->today(), (Rows{11, 14, 12, 13, 15}));
  EXPECT_EQ(work_->Panes(13), (Rows{12, 13}));
  work_->DeleteFolder(trip);

  const bc_id again = work_->AddTodayFolder("Again", {12, 15, 13});
  ASSERT_TRUE(again);
  EXPECT_EQ(work_->today(), (Rows{11, 14, 12, 13, 15}));
  EXPECT_EQ(work_->TodayFolderTabs(again), (Rows{12, 13, 15}));
}

class SeededDice {
 public:
  explicit SeededDice(uint64_t seed) : state_(seed) {}

  size_t Below(size_t end) { return end ? static_cast<size_t>(Next() % end) : 0; }

 private:
  uint64_t Next() {
    uint64_t mixed = state_ += 0x9e3779b97f4a7c15u;
    mixed = (mixed ^ (mixed >> 30)) * 0xbf58476d1ce4e5b9u;
    mixed = (mixed ^ (mixed >> 27)) * 0x94d049bb133111ebu;
    return mixed ^ (mixed >> 31);
  }

  uint64_t state_;
};

std::string Broken(const Space& space) {
  const Rows& pinned = space.pinned_rows();
  const Rows& today = space.today();
  const std::set<bc_id> pinned_set(pinned.begin(), pinned.end());
  const std::set<bc_id> today_set(today.begin(), today.end());
  if (pinned_set.size() != pinned.size() || today_set.size() != today.size()) {
    return "a row is listed twice";
  }
  for (bc_id row : today) {
    if (pinned_set.contains(row)) {
      return "tab " + std::to_string(row) + " is pinned and today";
    }
    if (space.IsFolder(row)) {
      return "folder " + std::to_string(row) + " is a today tab";
    }
  }
  const auto rows_of = [&](bc_id row) -> const Rows& {
    return pinned_set.contains(row) ? pinned : today;
  };
  for (const Rows* list : {&pinned, &today}) {
    for (bc_id row : *list) {
      bc_id up = row;
      for (size_t steps = 0; up; ++steps, up = space.FolderOf(up)) {
        if (steps > pinned.size() + today.size()) {
          return "row " + std::to_string(row) + "'s folders go round";
        }
      }
    }
  }
  Rows open;
  for (bc_id row : pinned) {
    const bc_id folder = space.FolderOf(row);
    if (space.IsTodayFolder(row) || space.IsTodayFolder(folder)) {
      return "pinned row " + std::to_string(row) + " is in today's folders";
    }
    if (folder && !space.IsFolder(folder)) {
      return "pinned row " + std::to_string(row) + " is in a folder that's gone";
    }
    while (!open.empty() && open.back() != folder) {
      open.pop_back();
    }
    if (folder && open.empty()) {
      return "pinned row " + std::to_string(row) + " is outside its folder's run";
    }
    if (space.IsFolder(row)) {
      open.push_back(row);
    }
  }
  std::map<bc_id, size_t> first, last, count;
  for (size_t at = 0; at < today.size(); ++at) {
    const bc_id folder = space.FolderOf(today[at]);
    if (!folder) {
      continue;
    }
    if (!space.IsTodayFolder(folder)) {
      return "today tab " + std::to_string(today[at]) + " is in a pinned folder";
    }
    first.try_emplace(folder, at);
    last[folder] = at;
    ++count[folder];
  }
  for (const auto& [folder, at] : first) {
    if (last[folder] - at + 1 != count[folder]) {
      return "today's folder " + std::to_string(folder) + " is split up";
    }
  }
  for (bc_id folder : space.TodayFolders()) {
    if (!space.IsTodayFolder(folder) || space.TodayFolderTabs(folder).empty()) {
      return "today's folder " + std::to_string(folder) + " is empty";
    }
  }
  for (const Rows* list : {&pinned, &today}) {
    for (bc_id row : *list) {
      if (space.IsFolder(row)) {
        continue;
      }
      const Rows panes = space.Panes(row);
      if (panes.size() == 1 && panes.front() == row) {
        continue;
      }
      if (panes.size() < 2 || panes.size() > Space::kMaxPanes ||
          std::set<bc_id>(panes.begin(), panes.end()).size() != panes.size() ||
          !std::ranges::contains(panes, row)) {
        return "tab " + std::to_string(row) + "'s split has the wrong panes";
      }
      const Rows& its = rows_of(row);
      auto at = std::ranges::find(its, panes.front());
      for (bc_id pane : panes) {
        if (at == its.end() || *at != pane) {
          return "tab " + std::to_string(row) + "'s split isn't together in its order";
        }
        if (space.FolderOf(pane) != space.FolderOf(row) || space.Panes(pane) != panes) {
          return "tab " + std::to_string(row) + "'s split is in two places";
        }
        ++at;
      }
    }
  }
  return std::string();
}

TEST_F(SpaceTest, AnyRunOfChangesKeepsTheSpaceWhole) {
  constexpr int kRuns = 500;
  constexpr int kSteps = 40;
  bc_id next_tab = 1'000'000'000;
  for (int seed = 0; seed < kRuns; ++seed) {
    SeededDice dice(seed);
    const auto below = [&](size_t end) { return dice.Below(end); };
    const auto chance = [&] { return dice.Below(2) == 0; };
    Space* space = Space::Create("Random");
    for (int step = 0; step < kSteps; ++step) {
      Rows tabs = space->pinned();
      std::ranges::copy(space->today(), std::back_inserter(tabs));
      Rows folders;
      std::ranges::copy_if(space->pinned_rows(), std::back_inserter(folders),
                           [&](bc_id row) { return space->IsFolder(row); });
      std::ranges::copy(space->TodayFolders(), std::back_inserter(folders));
      const auto any_tab = [&] { return tabs.empty() ? bc_id{0} : tabs[below(tabs.size())]; };
      const auto any_folder = [&] {
        return folders.empty() || below(3) == 0 ? bc_id{0} : folders[below(folders.size())];
      };
      const auto any_row = [&] { return chance() ? any_tab() : any_folder(); };
      const size_t index = below(tabs.size() + 2);
      const auto url_of = [](bc_id tab) { return Url(tab); };
      const bc_id tab = any_tab();
      const bc_id other = any_tab();
      const bc_id row = any_row();
      const bc_id folder = any_folder();
      const bc_id to = any_folder();
      const bool yes = chance();
      const bool also = chance();
      switch (below(14)) {
        case 0:
          space->Add(next_tab++, yes ? tab : 0, also);
          break;
        case 1:
          space->AddAt(next_tab++, index);
          break;
        case 2:
          space->AddPinned(next_tab, folder, index, Url(next_tab));
          ++next_tab;
          break;
        case 3:
          space->AddFolder("Folder", folder, index);
          break;
        case 4: {
          Rows picked;
          for (size_t count = 2 + below(3); count > 0; --count) {
            const bc_id each = any_tab();
            if (each && !std::ranges::contains(picked, each)) {
              picked.push_back(each);
            }
          }
          if (yes) {
            Rows whole;
            for (bc_id each : picked) {
              for (bc_id pane : space->Panes(each)) {
                if (!std::ranges::contains(whole, pane)) {
                  whole.push_back(pane);
                }
              }
            }
            picked = whole;
          }
          space->AddTodayFolder("Today", picked);
          break;
        }
        case 5:
          space->Pin(tab, url_of);
          break;
        case 6:
          space->Unpin(tab);
          break;
        case 7:
          space->Move(row, yes, folder, index, url_of);
          break;
        case 8:
          space->MoveFolder(folder, yes, to, index, url_of);
          break;
        case 9:
          space->DeleteFolder(folder);
          break;
        case 10:
          space->Split(tab, other, Url(tab), yes);
          break;
        case 11:
          space->Separate(tab);
          break;
        case 12:
          space->MoveInSplit(tab, below(Space::kMaxPanes));
          break;
        case 13:
          space->Remove(tab);
          break;
      }
      const std::string broken = Broken(*space);
      ASSERT_EQ(broken, "") << "seed " << seed << " step " << step;
    }
    Space::Delete(space->id());
    task_environment_.RunUntilIdle();
  }
}

}
}
