#include "browser_core/grant_lists.h"

#include "base/values.h"
#include "testing/gtest/include/gtest/gtest.h"
#include "third_party/blink/public/common/page/page_zoom.h"

namespace browser_core::grant_lists {
namespace {

TEST(GrantListsTest, AppOpensListEachAllowedSchemeByOriginThenScheme) {
  base::DictValue allowed;
  allowed.Set("https://zoom.us",
              base::DictValue().Set("zoommtg", true).Set("zoomus", true).Set("mailto", false));
  allowed.Set("https://app.slack.com", base::DictValue().Set("slack", true));
  allowed.Set("https://empty.example", base::DictValue());
  allowed.Set("https://odd.example", "zoommtg");
  allowed.Set("", base::DictValue().Set("zoommtg", true));

  const std::vector<AppOpen> opens = AppOpens(allowed);

  EXPECT_EQ(opens, (std::vector<AppOpen>{
                       {"https://app.slack.com", "slack"},
                       {"https://zoom.us", "zoommtg"},
                       {"https://zoom.us", "zoomus"},
                   }));
  EXPECT_EQ(Lines(opens),
            "https://app.slack.com\tslack\nhttps://zoom.us\tzoommtg\nhttps://zoom.us\tzoomus");
}

TEST(GrantListsTest, NoAnswersListNothing) {
  EXPECT_TRUE(AppOpens(base::DictValue()).empty());
  EXPECT_EQ(Lines(std::vector<AppOpen>()), "");
  EXPECT_TRUE(ZoomedSites({}, 0).empty());
  EXPECT_EQ(Lines(std::vector<Zoomed>()), "");
}

TEST(GrantListsTest, ZoomedSitesLeaveOutTheDefaultAndRoundToAPercent) {
  const double big = blink::ZoomFactorToZoomLevel(1.25);
  const double small = blink::ZoomFactorToZoomLevel(0.9);
  const std::vector<Zoomed> zoomed = ZoomedSites(
      {{"news.example", big}, {"docs.example", small}, {"plain.example", 0}, {"", big}}, 0);

  EXPECT_EQ(zoomed, (std::vector<Zoomed>{{"docs.example", 90}, {"news.example", 125}}));
  EXPECT_EQ(Lines(zoomed), "docs.example\t90\nnews.example\t125");
}

TEST(GrantListsTest, ASiteAtAnotherDefaultIsListedAtItsOwnZoom) {
  const double default_level = blink::ZoomFactorToZoomLevel(1.1);
  const std::vector<Zoomed> zoomed =
      ZoomedSites({{"wide.example", default_level}, {"plain.example", 0}}, default_level);

  EXPECT_EQ(zoomed, (std::vector<Zoomed>{{"plain.example", 100}}));
}

}
}
