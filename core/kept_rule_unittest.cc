#include "browser_core/kept_rule.h"

#include <string>

#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::kept_rule {
namespace {

TEST(KeptRule, TextWithinTheLimitIsKeptAsGiven) {
  EXPECT_EQ(Clamp("{\"hidden\":true}"), "{\"hidden\":true}");
  EXPECT_EQ(Clamp(""), "");
  EXPECT_EQ(Clamp("caf\xC3\xA9"), "caf\xC3\xA9");
}

TEST(KeptRule, NothingGivenKeepsNothing) {
  EXPECT_EQ(Clamp(nullptr), "");
}

TEST(KeptRule, TextOverTheLimitIsDroppedWhole) {
  EXPECT_EQ(Clamp(std::string(kMost, 'a').c_str()).size(), kMost);
  EXPECT_EQ(Clamp(std::string(kMost + 1, 'a').c_str()), "");
}

TEST(KeptRule, TextThatIsNotUtf8CannotGoInTheSessionFile) {
  EXPECT_EQ(Clamp("\xFF\xFE"), "");
  EXPECT_EQ(Clamp("a\xC3"), "");
}

}
}
