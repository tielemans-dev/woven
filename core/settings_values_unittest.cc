#include "browser_core/settings_values.h"

#include "browser_core/agent_tabs_close_rule.h"
#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::settings_values {
namespace {

TEST(SettingsValuesTest, DefaultsAreChromiumsAndFifteenMinutes) {
  const Values values;
  EXPECT_FALSE(values.block_third_party_cookies);
  EXPECT_TRUE(values.spell_check);
  EXPECT_FALSE(values.languages);
  EXPECT_EQ(values.agent_tabs_close_after, 900);
}

TEST(SettingsValuesTest, LanguagesKeepTheirOrderWithoutRepeatsOrSpaces) {
  EXPECT_EQ(Languages("en-US, nl ,fr"), "en-US,nl,fr");
  EXPECT_EQ(Languages("nl,en,NL,en"), "nl,en");
  EXPECT_EQ(Languages("zh-Hant-TW"), "zh-Hant-TW");
}

TEST(SettingsValuesTest, LanguagesRefuseAnEmptyListOrATagThatIsntOne) {
  EXPECT_FALSE(Languages(""));
  EXPECT_FALSE(Languages(" , "));
  EXPECT_FALSE(Languages("en,,nl"));
  EXPECT_FALSE(Languages("english"));
  EXPECT_FALSE(Languages("en_US"));
  EXPECT_FALSE(Languages("e"));
  EXPECT_FALSE(Languages("en-toolongsubtag"));
  EXPECT_FALSE(Languages("en;q=0.9"));
}

}
}
