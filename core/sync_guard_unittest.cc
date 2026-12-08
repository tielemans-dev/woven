#include "browser_core/sync_guard.h"

#include <memory>
#include <string>

#include "base/base64url.h"
#include "base/hash/sha1.h"
#include "build/build_config.h"
#include "components/sync/protocol/device_info_specifics.pb.h"
#include "components/sync/protocol/entity_data.h"
#include "components/sync/protocol/entity_specifics.pb.h"
#include "components/sync/protocol/password_specifics.pb.h"
#include "testing/gtest/include/gtest/gtest.h"

namespace browser_core {
namespace {

using syncer::PassphraseType;

std::unique_ptr<syncer::CommitRequestData> Change(const std::string& name,
                                                  const sync_pb::EntitySpecifics& specifics) {
  auto change = std::make_unique<syncer::CommitRequestData>();
  change->entity = std::make_unique<syncer::EntityData>();
  change->entity->name = name;
  change->entity->specifics = specifics;
  return change;
}

sync_pb::EntitySpecifics Encrypted() {
  sync_pb::EntitySpecifics specifics;
  specifics.mutable_encrypted()->set_key_name("key");
  specifics.mutable_encrypted()->set_blob("ciphertext");
  return specifics;
}

sync_pb::EntitySpecifics EncryptedPassword() {
  sync_pb::EntitySpecifics specifics;
  specifics.mutable_password()->mutable_encrypted()->set_key_name("key");
  specifics.mutable_password()->mutable_encrypted()->set_blob("ciphertext");
  specifics.mutable_password()->mutable_encrypted_notes_backup()->set_blob("notes");
  return specifics;
}

bool Ciphertext(syncer::DataType type, const sync_pb::EntitySpecifics& specifics) {
  syncer::CommitRequestDataList commit;
  commit.push_back(Change("encrypted", specifics));
  return SyncCommitIsCiphertext(type, commit);
}

TEST(SyncGuardTest, HoldsUntilThePassphraseEncrypts) {
  for (syncer::DataType type : {syncer::BOOKMARKS, syncer::PASSWORDS, syncer::SESSIONS}) {
    EXPECT_TRUE(HoldSyncCommit(type, false, PassphraseType::kKeystorePassphrase));
    EXPECT_TRUE(HoldSyncCommit(type, true, PassphraseType::kKeystorePassphrase));
    EXPECT_TRUE(HoldSyncCommit(type, true, PassphraseType::kImplicitPassphrase));
    EXPECT_TRUE(HoldSyncCommit(type, false, PassphraseType::kCustomPassphrase));
    EXPECT_FALSE(HoldSyncCommit(type, true, PassphraseType::kCustomPassphrase));
  }
  EXPECT_FALSE(HoldSyncCommit(syncer::NIGORI, false, PassphraseType::kKeystorePassphrase));
  EXPECT_FALSE(HoldSyncCommit(syncer::DEVICE_INFO, false, PassphraseType::kKeystorePassphrase));
  EXPECT_TRUE(HoldSyncCommit(syncer::OUTGOING_PASSWORD_SHARING_INVITATION, true,
                             PassphraseType::kCustomPassphrase));
}

TEST(SyncGuardTest, CommitsCiphertextOnly) {
  EXPECT_TRUE(Ciphertext(syncer::BOOKMARKS, Encrypted()));
  EXPECT_TRUE(Ciphertext(syncer::PASSWORDS, EncryptedPassword()));

  sync_pb::EntitySpecifics bookmark;
  bookmark.mutable_bookmark()->set_url("https://example.test/");
  EXPECT_FALSE(Ciphertext(syncer::BOOKMARKS, bookmark));
  sync_pb::EntitySpecifics both = Encrypted();
  both.mutable_bookmark()->set_url("https://example.test/");
  EXPECT_FALSE(Ciphertext(syncer::BOOKMARKS, both));

  sync_pb::EntitySpecifics password = EncryptedPassword();
  password.mutable_password()->mutable_unencrypted_metadata()->set_url("https://example.test/");
  EXPECT_FALSE(Ciphertext(syncer::PASSWORDS, password));
  password = EncryptedPassword();
  password.mutable_password()->mutable_client_only_encrypted_data()->set_origin(
      "https://example.test/");
  EXPECT_FALSE(Ciphertext(syncer::PASSWORDS, password));
  EXPECT_FALSE(Ciphertext(syncer::PASSWORDS, Encrypted()));

  EXPECT_TRUE(Ciphertext(syncer::BOOKMARKS, sync_pb::EntitySpecifics()));
  sync_pb::EntitySpecifics nigori;
  nigori.mutable_nigori()->set_keybag_is_frozen(true);
  EXPECT_TRUE(Ciphertext(syncer::NIGORI, nigori));
}

TEST(SyncGuardTest, NamesNothing) {
  syncer::CommitRequestDataList commit;
  commit.push_back(Change("encrypted", EncryptedPassword()));
  commit.push_back(Change("encrypted", sync_pb::EntitySpecifics()));
  commit.push_back(Change("", sync_pb::EntitySpecifics()));
  EXPECT_TRUE(SyncCommitIsCiphertext(syncer::PASSWORDS, commit));
  commit.push_back(Change("https://example.test/", EncryptedPassword()));
  EXPECT_FALSE(SyncCommitIsCiphertext(syncer::PASSWORDS, commit));

  syncer::CommitRequestDataList deleted;
  deleted.push_back(Change("Example", sync_pb::EntitySpecifics()));
  EXPECT_FALSE(SyncCommitIsCiphertext(syncer::BOOKMARKS, deleted));

  syncer::CommitRequestDataList device;
  sync_pb::EntitySpecifics info;
  info.mutable_device_info()->set_client_name("laptop");
  device.push_back(Change("laptop", info));
  EXPECT_TRUE(SyncCommitIsCiphertext(syncer::DEVICE_INFO, device));
}

TEST(SyncGuardTest, TrimsDeviceInfo) {
  sync_pb::EntitySpecifics specifics;
  sync_pb::DeviceInfoSpecifics& info = *specifics.mutable_device_info();
  info.set_cache_guid("guid");
  info.set_client_name("alices-thinkpad");
  info.set_os_type(sync_pb::SyncEnums::OS_TYPE_LINUX);
  info.set_device_form_factor(sync_pb::SyncEnums::DEVICE_FORM_FACTOR_DESKTOP);
  info.set_last_updated_timestamp(1234);
  info.set_pulse_interval_in_minutes(30);
  info.set_model("ThinkPad X1");
  info.set_manufacturer("LENOVO");
  info.set_sync_user_agent("Chrome LINUX 156.0.8078.47");
  info.set_signin_scoped_device_id("device");
  info.mutable_sharing_fields()->set_sender_id_fcm_token_v2("token");
  info.mutable_paask_fields()->set_secret("secret");
  info.mutable_invalidation_fields()->add_interested_data_type_ids(32904);
  syncer::CommitRequestDataList commit;
  commit.push_back(Change("alices-thinkpad", specifics));
  commit.push_back(Change("", sync_pb::EntitySpecifics()));

  TrimSyncCommit(syncer::DEVICE_INFO, commit);
  const std::string label = SyncDeviceLabel("ThinkPad X1");
  EXPECT_EQ(label.find("alice"), std::string::npos);
  EXPECT_EQ(commit[0]->entity->name, label);
  sync_pb::DeviceInfoSpecifics expected;
  expected.set_cache_guid("guid");
  expected.set_client_name(label);
  expected.set_device_type(info.device_type());
  expected.set_os_type(sync_pb::SyncEnums::OS_TYPE_LINUX);
  expected.set_device_form_factor(sync_pb::SyncEnums::DEVICE_FORM_FACTOR_DESKTOP);
  expected.set_last_updated_timestamp(1234);
  expected.set_pulse_interval_in_minutes(30);
  EXPECT_EQ(commit[0]->entity->specifics.device_info().SerializeAsString(),
            expected.SerializeAsString());
  EXPECT_TRUE(commit[1]->entity->is_deleted());

  syncer::CommitRequestDataList bookmarks;
  bookmarks.push_back(Change("encrypted", Encrypted()));
  TrimSyncCommit(syncer::BOOKMARKS, bookmarks);
  EXPECT_EQ(bookmarks[0]->entity->specifics.SerializeAsString(), Encrypted().SerializeAsString());
}

TEST(SyncGuardTest, LabelsTheDevice) {
#if BUILDFLAG(IS_MAC)
  EXPECT_EQ(SyncDeviceLabel(""), "woven on Mac");
  EXPECT_EQ(SyncDeviceLabel("MacBookPro18,3"), "woven on Mac (MacBookPro18,3)");
#elif BUILDFLAG(IS_LINUX)
  EXPECT_EQ(SyncDeviceLabel(""), "woven on Linux");
  EXPECT_EQ(SyncDeviceLabel("ThinkPad X1"), "woven on Linux (ThinkPad X1)");
#endif
}

// The same vector is asserted by testNamesALoginAsTheDesktopDoes in
// mobile/ios/Sync/Tests/IloSyncTests/PasswordWriteTests.swift.
TEST(SyncGuardTest, PasswordTagsMatchThePhone) {
  SyncSecret secret;
  for (size_t i = 0; i < secret.size(); ++i) {
    secret[i] = static_cast<uint8_t>(i);
  }
  SetSyncPasswordTagKey(secret);
  EXPECT_EQ(SyncPasswordTag("https%3A//shop.example.test%3A8443/account/log%20in|user-name|"
                            "pat%20o'neil%7C%C3%AB%3A%23%25|pass-word|"
                            "https%3A//shop.example.test%3A8443/"),
            "dm3dd7p7xoLBNMvONjMnJTshVSfhr02Ou4jnAQKnTsY");
  SetSyncPasswordTagKey(std::nullopt);
}

TEST(SyncGuardTest, PasswordTagsAreKeyed) {
  const std::string tag = "https%3A//example.test/|username|alice|password|https://example.test/";
  SyncSecret secret;
  secret.fill(0x33);
  SyncSecret other;
  other.fill(0x44);

  SetSyncPasswordTagKey(std::nullopt);
  const std::string unkeyed = SyncPasswordTag(tag);
  EXPECT_NE(unkeyed, tag);
  EXPECT_EQ(SyncPasswordTag(tag), unkeyed);

  SetSyncPasswordTagKey(secret);
  const std::string keyed = SyncPasswordTag(tag);
  EXPECT_EQ(keyed.find("example"), std::string::npos);
  EXPECT_EQ(keyed.find("alice"), std::string::npos);
  EXPECT_NE(keyed, unkeyed);
  EXPECT_NE(keyed, SyncPasswordTag(tag + "x"));
  std::string sha1;
  base::Base64UrlEncode(base::SHA1HashString(tag), base::Base64UrlEncodePolicy::OMIT_PADDING,
                        &sha1);
  EXPECT_NE(keyed, sha1);

  SetSyncPasswordTagKey(other);
  EXPECT_NE(SyncPasswordTag(tag), keyed);
  SetSyncPasswordTagKey(secret);
  EXPECT_EQ(SyncPasswordTag(tag), keyed);
  SetSyncPasswordTagKey(std::nullopt);
  EXPECT_EQ(SyncPasswordTag(tag), unkeyed);
}

}
}
