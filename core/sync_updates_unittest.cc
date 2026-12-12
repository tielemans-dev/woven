#include <memory>
#include <string>

#include "base/memory/raw_ptr.h"
#include "base/test/task_environment.h"
#include "browser_core/sync_guard.h"
#include "components/sync/base/client_tag_hash.h"
#include "components/sync/base/data_type.h"
#include "components/sync/base/passphrase_enums.h"
#include "components/sync/engine/cancelation_signal.h"
#include "components/sync/engine/cycle/status_controller.h"
#include "components/sync/engine/data_type_worker.h"
#include "components/sync/protocol/data_type_state.pb.h"
#include "components/sync/protocol/entity_specifics.pb.h"
#include "components/sync/protocol/sync_entity.pb.h"
#include "components/sync/test/fake_cryptographer.h"
#include "components/sync/test/mock_data_type_processor.h"
#include "components/sync/test/mock_nudge_handler.h"
#include "components/sync/test/single_type_mock_server.h"
#include "testing/gtest/include/gtest/gtest.h"

extern bool (*g_browser_core_sync_keep_update)(syncer::DataType type,
                                               bool encrypted,
                                               const sync_pb::SyncEntity& update);

namespace browser_core {
namespace {

constexpr char kKey[] = "passphrase";

sync_pb::EntitySpecifics Bookmark() {
  sync_pb::EntitySpecifics specifics;
  specifics.mutable_bookmark()->set_url("https://example.test/");
  specifics.mutable_bookmark()->set_full_title("Example");
  return specifics;
}

sync_pb::EntitySpecifics Extension() {
  sync_pb::EntitySpecifics specifics;
  specifics.mutable_extension()->set_id(std::string(32, 'a'));
  specifics.mutable_extension()->set_enabled(true);
  return specifics;
}

class SyncUpdatesTest : public testing::Test {
 protected:
  void Start(syncer::DataType type) {
    type_ = type;
    sync_pb::DataTypeState state;
    state.mutable_progress_marker()->set_data_type_id(
        syncer::GetSpecificsFieldNumberFromDataType(type));
    state.mutable_progress_marker()->set_token("token");
    state.set_initial_sync_state(sync_pb::DataTypeState_InitialSyncState_INITIAL_SYNC_DONE);
    server_ = std::make_unique<syncer::SingleTypeMockServer>(type);
    worker_ = std::make_unique<syncer::DataTypeWorker>(
        type, state, &cryptographer_, false,
        syncer::PassphraseType::kCustomPassphrase, &nudge_handler_, &cancelation_signal_);
    auto processor = std::make_unique<syncer::MockDataTypeProcessor>();
    processor_ = processor.get();
    worker_->ConnectSync(std::move(processor));
    cryptographer_.AddEncryptionKey(kKey);
    cryptographer_.SelectPrimaryEncryptionKey(kKey);
    worker_->EnableEncryption();
  }

  void TearDown() override { g_browser_core_sync_keep_update = nullptr; }

  sync_pb::SyncEntity Update(const std::string& tag, const sync_pb::EntitySpecifics& specifics) {
    return server_->UpdateFromServer(10, syncer::ClientTagHash::FromUnhashed(type_, tag),
                                     specifics);
  }

  sync_pb::EntitySpecifics Encrypt(const sync_pb::EntitySpecifics& specifics) {
    sync_pb::EntitySpecifics encrypted;
    syncer::AddDefaultFieldValue(type_, &encrypted);
    EXPECT_TRUE(
        cryptographer_.EncryptString(specifics.SerializeAsString(), encrypted.mutable_encrypted()));
    return encrypted;
  }

  bool Takes(const sync_pb::SyncEntity& update) {
    worker_->ProcessGetUpdatesResponse(server_->GetProgress(), server_->GetContext(), {&update},
                                       &status_);
    worker_->ApplyUpdates(&status_, true);
    for (size_t n = 0; n < processor_->GetNumUpdateResponses(); ++n) {
      for (const syncer::UpdateResponseData* data : processor_->GetNthUpdateResponse(n)) {
        if (data->entity.id == update.id_string()) {
          return true;
        }
      }
    }
    return false;
  }

 private:
  base::test::SingleThreadTaskEnvironment task_environment_;
  syncer::DataType type_ = syncer::BOOKMARKS;
  syncer::FakeCryptographer cryptographer_;
  syncer::MockNudgeHandler nudge_handler_;
  syncer::CancelationSignal cancelation_signal_;
  syncer::StatusController status_;
  std::unique_ptr<syncer::SingleTypeMockServer> server_;
  std::unique_ptr<syncer::DataTypeWorker> worker_;
  raw_ptr<syncer::MockDataTypeProcessor> processor_ = nullptr;
};

TEST_F(SyncUpdatesTest, ChromiumTakesAPlainUpdateOfAnEncryptedType) {
  Start(syncer::BOOKMARKS);
  EXPECT_TRUE(Takes(Update("plain", Bookmark())));
}

TEST_F(SyncUpdatesTest, TakesOnlyWhatTheAccountsDevicesWrite) {
  g_browser_core_sync_keep_update = &KeepSyncUpdate;
  Start(syncer::BOOKMARKS);
  EXPECT_FALSE(Takes(Update("plain", Bookmark())));
  EXPECT_TRUE(Takes(Update("encrypted", Encrypt(Bookmark()))));

  sync_pb::SyncEntity folder = Update("bookmark_bar", sync_pb::EntitySpecifics());
  syncer::AddDefaultFieldValue(syncer::BOOKMARKS, folder.mutable_specifics());
  folder.set_server_defined_unique_tag("bookmark_bar");
  EXPECT_TRUE(Takes(folder));
  sync_pb::SyncEntity filled = Update("other_bookmarks", Bookmark());
  filled.set_server_defined_unique_tag("other_bookmarks");
  EXPECT_FALSE(Takes(filled));
}

TEST_F(SyncUpdatesTest, TakesNoPlainExtension) {
  g_browser_core_sync_keep_update = &KeepSyncUpdate;
  Start(syncer::EXTENSIONS);
  EXPECT_FALSE(Takes(Update("plain", Extension())));
  EXPECT_TRUE(Takes(Update("encrypted", Encrypt(Extension()))));
}

TEST(SyncUpdatesRuleTest, KeepsDeletionsAndWhatIsntEncrypted) {
  sync_pb::SyncEntity deletion;
  deletion.set_deleted(true);
  EXPECT_TRUE(KeepSyncUpdate(syncer::BOOKMARKS, true, deletion));

  sync_pb::SyncEntity device;
  device.mutable_specifics()->mutable_device_info()->set_cache_guid("guid");
  EXPECT_TRUE(KeepSyncUpdate(syncer::DEVICE_INFO, false, device));

  sync_pb::SyncEntity plain;
  *plain.mutable_specifics() = Bookmark();
  EXPECT_FALSE(KeepSyncUpdate(syncer::BOOKMARKS, true, plain));
  EXPECT_TRUE(KeepSyncUpdate(syncer::BOOKMARKS, false, plain));

  sync_pb::SyncEntity both;
  *both.mutable_specifics() = Bookmark();
  both.mutable_specifics()->mutable_encrypted()->set_key_name(kKey);
  both.mutable_specifics()->mutable_encrypted()->set_blob("ciphertext");
  EXPECT_FALSE(KeepSyncUpdate(syncer::BOOKMARKS, true, both));
  sync_pb::SyncEntity hollow;
  hollow.mutable_specifics()->mutable_encrypted()->set_key_name(kKey);
  EXPECT_FALSE(KeepSyncUpdate(syncer::BOOKMARKS, true, hollow));

  sync_pb::SyncEntity password;
  password.mutable_specifics()->mutable_password()->mutable_encrypted()->set_key_name(kKey);
  password.mutable_specifics()->mutable_password()->mutable_encrypted()->set_blob("ciphertext");
  EXPECT_TRUE(KeepSyncUpdate(syncer::PASSWORDS, true, password));
  password.mutable_specifics()->mutable_password()->mutable_unencrypted_metadata()->set_url(
      "https://example.test/");
  EXPECT_FALSE(KeepSyncUpdate(syncer::PASSWORDS, true, password));
}

}
}
