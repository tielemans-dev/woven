#include "browser_core/settings_values.h"

#include <map>
#include <string>

#include "browser_core/agent_tabs_close_rule.h"
#include "browser_core/sync_settings.pb.h"
#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core::settings_values {
namespace {

using Entity = sync_settings_pb::SettingEntity;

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

TEST(SettingsValuesTest, ThreeFollowTheAccountAndCloseTimeStays) {
  Values values;
  std::map<std::string, Entity> all;
  ToEntities(values, all);
  EXPECT_TRUE(all.contains(kBlockThirdPartyCookies));
  EXPECT_TRUE(all.contains(kSpellCheck));
  EXPECT_FALSE(all.contains(kLanguages));
  EXPECT_FALSE(all.contains("agent_tabs_close_after"));
  values.languages = "nl";
  ToEntities(values, all);
  EXPECT_EQ(all[kLanguages].text(), "nl");
}

TEST(SettingsValuesTest, EachRoundTripsThroughItsEntity) {
  Values values;
  values.block_third_party_cookies = true;
  values.spell_check = false;
  values.languages = "fr,de";
  std::map<std::string, Entity> all;
  ToEntities(values, all);
  Values other;
  for (const auto& [name, entity] : all) {
    Entity sent;
    ASSERT_TRUE(sent.ParseFromString(entity.SerializeAsString()));
    FromEntity(sent, other);
  }
  EXPECT_TRUE(other.block_third_party_cookies);
  EXPECT_FALSE(other.spell_check);
  EXPECT_EQ(other.languages, "fr,de");
}

TEST(SettingsValuesTest, ALanguagesEntityWithoutItsTextChangesNothing) {
  Values values;
  values.languages = "nl";
  Entity old;
  old.set_name(kLanguages);
  Entity read;
  ASSERT_TRUE(read.ParseFromString(old.SerializeAsString()));
  EXPECT_FALSE(read.has_text());
  FromEntity(read, values);
  EXPECT_EQ(values.languages, "nl");
  Entity bad;
  bad.set_name(kLanguages);
  bad.set_text("not a list");
  FromEntity(bad, values);
  EXPECT_EQ(values.languages, "nl");
}

TEST(SettingsValuesTest, AFieldFromANewerVersionIsKeptAndTheRestReads) {
  Entity entity;
  entity.set_name(kSpellCheck);
  entity.set_on(false);
  const std::string bytes = entity.SerializeAsString() + std::string("\x4a\x03" "abc", 5);
  Entity read;
  ASSERT_TRUE(read.ParseFromString(bytes));
  EXPECT_EQ(read.name(), kSpellCheck);
  EXPECT_FALSE(read.on());
  EXPECT_EQ(read.SerializeAsString(), bytes);
}

}
}
