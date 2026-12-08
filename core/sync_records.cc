#include "browser_core/sync_records.h"

#include <iterator>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/check.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/no_destructor.h"
#include "base/notreached.h"
#include "base/scoped_observation.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "browser_core/host.h"
#include "browser_core/sync_guard.h"
#include "browser_core/sync_records.pb.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "chrome/browser/sync/data_type_store_service_factory.h"
#include "chrome/common/channel_info.h"
#include "components/sync/base/data_type.h"
#include "components/sync/base/report_unrecoverable_error.h"
#include "components/sync/model/client_tag_based_data_type_processor.h"
#include "components/sync/model/data_type_store.h"
#include "components/sync/model/data_type_store_service.h"
#include "components/sync/model/data_type_sync_bridge.h"
#include "components/sync/model/entity_change.h"
#include "components/sync/model/forwarding_data_type_controller_delegate.h"
#include "components/sync/model/in_memory_metadata_change_list.h"
#include "components/sync/model/metadata_batch.h"
#include "components/sync/model/mutable_data_batch.h"
#include "components/sync/protocol/entity_data.h"
#include "components/sync/service/data_type_controller.h"

namespace browser_core::sync_records {
namespace {

constexpr base::TimeDelta kSettle = base::Seconds(1);

// What each BC_SYNC_RECORDS_* syncs as: its data type, and what its client tags start with
// before SyncPasswordTag hides them.
struct Kind {
  syncer::DataType type;
  const char* tag;
};
constexpr Kind kKinds[] = {
    {syncer::ILO_SETTING, "ilo setting "},
};
static_assert(BC_SYNC_RECORDS_SETTINGS == 0);
constexpr int kKindCount = std::size(kKinds);

bool IsKind(int kind) {
  return kind >= 0 && kind < kKindCount;
}

const std::string* BytesIn(const sync_pb::EntitySpecifics& specifics) {
  if (specifics.has_ilo_setting()) {
    return &specifics.ilo_setting().entity();
  }
  return nullptr;
}

std::unique_ptr<syncer::EntityData> DataOf(syncer::DataType type,
                                           const std::string& key,
                                           const std::string& bytes) {
  auto data = std::make_unique<syncer::EntityData>();
  switch (type) {
    case syncer::ILO_SETTING:
      data->specifics.mutable_ilo_setting()->set_entity(bytes);
      break;
    default:
      NOTREACHED();
  }
  data->name = key;
  return data;
}

// The app's records of each kind as it last gave them; nothing is a record it deleted.
struct Given {
  bool any = false;
  std::map<std::string, std::optional<std::string>> records;
};

Given& GivenOf(int kind) {
  static base::NoDestructor<std::vector<Given>> given(kKindCount);
  return (*given)[kind];
}

class Bridge;
std::map<std::pair<Profile*, int>, Bridge*>& Bridges();

class Bridge : public syncer::DataTypeSyncBridge, public ProfileObserver {
 public:
  Bridge(Profile* profile, int kind)
      : syncer::DataTypeSyncBridge(std::make_unique<syncer::ClientTagBasedDataTypeProcessor>(
            kKinds[kind].type,
            base::BindRepeating(&syncer::ReportUnrecoverableError, chrome::GetChannel()))),
        kind_(kind),
        type_(kKinds[kind].type) {
    profile_observation_.Observe(profile);
    DataTypeStoreServiceFactory::GetForProfile(profile)->GetStoreFactory().Run(
        type_, base::BindOnce(&Bridge::OnStoreCreated, weak_factory_.GetWeakPtr()));
  }

  void Changed() {
    if (store_ && !timer_.IsRunning()) {
      timer_.Start(FROM_HERE, kSettle, base::BindOnce(&Bridge::Look, base::Unretained(this)));
    }
  }

  std::unique_ptr<syncer::MetadataChangeList> CreateMetadataChangeList() override {
    return std::make_unique<syncer::InMemoryMetadataChangeList>();
  }

  std::optional<syncer::ModelError> MergeFullSyncData(
      std::unique_ptr<syncer::MetadataChangeList> metadata_changes,
      syncer::EntityChangeList changes) override {
    return ApplyIncrementalSyncChanges(std::move(metadata_changes), std::move(changes));
  }

  std::optional<syncer::ModelError> ApplyIncrementalSyncChanges(
      std::unique_ptr<syncer::MetadataChangeList> metadata_changes,
      syncer::EntityChangeList changes) override {
    if (!store_) {
      return std::nullopt;
    }
    std::unique_ptr<syncer::DataTypeStore::WriteBatch> batch =
        store_->CreateWriteBatch(std::move(metadata_changes));
    std::vector<std::pair<std::string, std::optional<std::string>>> came;
    for (const std::unique_ptr<syncer::EntityChange>& change : changes) {
      const std::string& key = change->storage_key();
      if (change->type() == syncer::EntityChange::ACTION_DELETE) {
        known_.erase(key);
        batch->DeleteData(key);
        came.emplace_back(key, std::nullopt);
        continue;
      }
      const std::string* bytes = BytesIn(change->data().specifics);
      if (!bytes || KeyOf(*bytes) != key) {
        continue;
      }
      known_[key] = *bytes;
      batch->WriteData(key, *bytes);
      came.emplace_back(key, *bytes);
    }
    store_->CommitWriteBatch(std::move(batch),
                             base::BindOnce(&Bridge::OnCommit, weak_factory_.GetWeakPtr()));
    Tell(came);
    Changed();
    return std::nullopt;
  }

  std::unique_ptr<syncer::DataBatch> GetDataForCommit(StorageKeyList keys) override {
    auto batch = std::make_unique<syncer::MutableDataBatch>();
    for (const std::string& key : keys) {
      if (auto it = known_.find(key); it != known_.end()) {
        batch->Put(key, DataOf(type_, key, it->second));
      }
    }
    return batch;
  }

  std::unique_ptr<syncer::DataBatch> GetAllDataForDebugging() override {
    auto batch = std::make_unique<syncer::MutableDataBatch>();
    for (const auto& [key, bytes] : known_) {
      batch->Put(key, DataOf(type_, key, bytes));
    }
    return batch;
  }

  std::string GetClientTag(const syncer::EntityData& data) const override {
    const std::string key = GetStorageKey(data);
    return key.empty() ? std::string() : SyncPasswordTag(kKinds[kind_].tag + key);
  }

  std::string GetStorageKey(const syncer::EntityData& data) const override {
    const std::string* bytes = BytesIn(data.specifics);
    return bytes ? KeyOf(*bytes).value_or(std::string()) : std::string();
  }

  void ApplyDisableSyncChanges(
      std::unique_ptr<syncer::MetadataChangeList> metadata_changes) override {
    timer_.Stop();
    known_.clear();
    if (!store_) {
      return;
    }
    store_->DeleteAllDataAndMetadata(std::move(metadata_changes), base::DoNothing());
  }

  bool IsEntityDataValid(const syncer::EntityData& data) const override {
    return !GetStorageKey(data).empty();
  }

  sync_pb::EntitySpecifics TrimAllSupportedFieldsFromRemoteSpecifics(
      const sync_pb::EntitySpecifics& specifics) const override {
    return sync_pb::EntitySpecifics();
  }

  void OnProfileWillBeDestroyed(Profile* profile) override {
    timer_.Stop();
    profile_observation_.Reset();
    store_.reset();
    Bridges().erase({profile, kind_});
  }

 private:
  void OnStoreCreated(const std::optional<syncer::ModelError>& error,
                      std::unique_ptr<syncer::DataTypeStore> store) {
    if (error) {
      change_processor()->ReportError(*error);
      return;
    }
    store_ = std::move(store);
    store_->ReadAllData(base::BindOnce(&Bridge::OnReadAllData, weak_factory_.GetWeakPtr()));
  }

  void OnReadAllData(const std::optional<syncer::ModelError>& error,
                     std::unique_ptr<syncer::DataTypeStore::RecordList> records) {
    if (error) {
      change_processor()->ReportError(*error);
      return;
    }
    for (const syncer::DataTypeStore::Record& record : *records) {
      if (KeyOf(record.value) == record.id) {
        known_[record.id] = record.value;
      }
    }
    store_->ReadAllMetadata(base::BindOnce(&Bridge::OnReadAllMetadata, weak_factory_.GetWeakPtr()));
  }

  void OnReadAllMetadata(const std::optional<syncer::ModelError>& error,
                         std::unique_ptr<syncer::MetadataBatch> metadata) {
    if (error) {
      change_processor()->ReportError(*error);
      return;
    }
    change_processor()->ModelReadyToSync(std::move(metadata));
    Changed();
  }

  void OnCommit(const std::optional<syncer::ModelError>& error) {
    if (error) {
      change_processor()->ReportError(*error);
    }
  }

  // Hands the app what other devices changed. It may give its records back from inside.
  void Tell(const std::vector<std::pair<std::string, std::optional<std::string>>>& came) {
    if (came.empty() || !Host().sync_records_changed) {
      return;
    }
    std::vector<bc_sync_record> records;
    records.reserve(came.size());
    for (const auto& [key, bytes] : came) {
      records.push_back({
          .key = key.c_str(),
          .bytes = bytes ? reinterpret_cast<const uint8_t*>(bytes->data()) : nullptr,
          .size = bytes ? bytes->size() : 0,
      });
    }
    Host().sync_records_changed(Host().context, kind_, records.data(), records.size());
  }

  // Sends other devices each record the app gave that differs from what they have.
  void Look() {
    const Given& given = GivenOf(kind_);
    if (!given.any || !store_ || !change_processor()->IsTrackingMetadata()) {
      return;
    }
    std::unique_ptr<syncer::DataTypeStore::WriteBatch> batch = store_->CreateWriteBatch();
    for (const auto& [key, bytes] : given.records) {
      auto it = known_.find(key);
      if (!bytes) {
        if (it != known_.end()) {
          change_processor()->Delete(key, syncer::DeletionOrigin::Unspecified(),
                                     batch->GetMetadataChangeList());
          batch->DeleteData(key);
          known_.erase(it);
        }
        continue;
      }
      if (it != known_.end() && it->second == *bytes) {
        continue;
      }
      change_processor()->Put(key, DataOf(type_, key, *bytes), batch->GetMetadataChangeList());
      batch->WriteData(key, *bytes);
      known_[key] = *bytes;
    }
    store_->CommitWriteBatch(std::move(batch),
                             base::BindOnce(&Bridge::OnCommit, weak_factory_.GetWeakPtr()));
  }

  const int kind_;
  const syncer::DataType type_;
  base::ScopedObservation<Profile, ProfileObserver> profile_observation_{this};
  std::unique_ptr<syncer::DataTypeStore> store_;
  // Each record as other devices have it, and as kept in |store_|.
  std::map<std::string, std::string> known_;
  base::OneShotTimer timer_;
  base::WeakPtrFactory<Bridge> weak_factory_{this};
};

std::map<std::pair<Profile*, int>, Bridge*>& Bridges() {
  static base::NoDestructor<std::map<std::pair<Profile*, int>, Bridge*>> bridges;
  return *bridges;
}

}

std::optional<std::string> KeyOf(std::string_view bytes) {
  sync_records_pb::Record record;
  if (!record.ParseFromString(bytes) || !record.has_key() || record.key().empty()) {
    return std::nullopt;
  }
  return record.key();
}

std::unique_ptr<syncer::DataTypeController> Controller(Profile* profile, int kind) {
  CHECK(IsKind(kind));
  Bridge*& bridge = Bridges()[{profile, kind}];
  if (!bridge) {
    bridge = new Bridge(profile, kind);
  }
  syncer::DataTypeControllerDelegate* delegate =
      bridge->change_processor()->GetControllerDelegate().get();
  return std::make_unique<syncer::DataTypeController>(
      kKinds[kind].type, std::make_unique<syncer::ForwardingDataTypeControllerDelegate>(delegate),
      std::make_unique<syncer::ForwardingDataTypeControllerDelegate>(delegate));
}

}

void bc_sync_records_put(int kind, const bc_sync_record* records, size_t count) {
  using namespace browser_core::sync_records;
  if (!IsKind(kind) || (count && !records)) {
    return;
  }
  Given& given = GivenOf(kind);
  given.any = true;
  for (size_t at = 0; at < count; ++at) {
    const bc_sync_record& record = records[at];
    if (!record.key || !*record.key) {
      continue;
    }
    if (!record.bytes) {
      given.records[record.key] = std::nullopt;
      continue;
    }
    std::string bytes(reinterpret_cast<const char*>(record.bytes), record.size);
    if (KeyOf(bytes) == record.key) {
      given.records[record.key] = std::move(bytes);
    }
  }
  for (const auto& [which, bridge] : Bridges()) {
    if (which.second == kind) {
      bridge->Changed();
    }
  }
}
