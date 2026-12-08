#include "browser_core/page_dialog_take.h"

#include <functional>
#include <vector>

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::page_dialog_take {
namespace {

struct Entry {
  uint64_t id;
  uint64_t tab;
  std::function<void()> answered;
};

// What PageDialog::Answer does with the taken entry: the callback runs inside
// the call, after the entry is out of the list.
bool Answer(std::vector<Entry>& dialogs, uint64_t id, uint64_t tab) {
  std::optional<Entry> taken = Take(dialogs, id, tab);
  if (!taken) {
    return false;
  }
  taken->answered();
  return true;
}

TEST(PageDialogTake, AnAnswerRunsTheCallbackBeforeAnswerReturnsAndOnce) {
  int ran = 0;
  std::vector<Entry> dialogs;
  dialogs.push_back({1, 10, [&] { ++ran; }});
  EXPECT_TRUE(Answer(dialogs, 1, 10));
  EXPECT_EQ(ran, 1);
  EXPECT_TRUE(dialogs.empty());
  EXPECT_FALSE(Answer(dialogs, 1, 10));
  EXPECT_EQ(ran, 1);
}

TEST(PageDialogTake, ADialogOfAnotherTabIsLeftAlone) {
  int ran = 0;
  std::vector<Entry> dialogs;
  dialogs.push_back({1, 10, [&] { ++ran; }});
  EXPECT_FALSE(Answer(dialogs, 1, 11));
  EXPECT_EQ(ran, 0);
  EXPECT_EQ(dialogs.size(), 1u);
}

TEST(PageDialogTake, APageAskingAgainInsideItsAnswerKeepsTheNewDialog) {
  int second = 0;
  std::vector<Entry> dialogs;
  dialogs.push_back({1, 10, [&] {
                       // Growing the list may move every entry in it.
                       for (uint64_t id = 2; id < 40; ++id) {
                         dialogs.push_back({id, 10, [&] { ++second; }});
                       }
                     }});
  EXPECT_TRUE(Answer(dialogs, 1, 10));
  ASSERT_EQ(dialogs.size(), 38u);
  EXPECT_TRUE(Answer(dialogs, 2, 10));
  EXPECT_EQ(second, 1);
}

TEST(PageDialogTake, APageClosingItsTabInsideItsAnswerLeavesNoneOfItsDialogs) {
  std::vector<Entry> dialogs;
  dialogs.push_back({1, 10, [&] { std::erase_if(dialogs, [](const Entry& e) { return e.tab == 10; }); }});
  dialogs.push_back({2, 10, [] {}});
  dialogs.push_back({3, 20, [] {}});
  EXPECT_TRUE(Answer(dialogs, 1, 10));
  ASSERT_EQ(dialogs.size(), 1u);
  EXPECT_EQ(dialogs[0].id, 3u);
  EXPECT_FALSE(Answer(dialogs, 2, 10));
}

}
}
