#include "browser_core/sync_spaces.h"

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/logging.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/uuid.h"
#include "browser_core/auto_archive.h"
#include "browser_core/checked.h"
#include "browser_core/favorites.h"
#include "browser_core/handed.h"
#include "browser_core/profiles.h"
#include "browser_core/session.h"
#include "browser_core/space_default.h"
#include "browser_core/space.h"
#include "browser_core/sync_other_tabs.h"
#include "browser_core/sync_shown.h"
#include "browser_core/sync_spaces.pb.h"
#include "browser_core/sync_spaces_handed.h"
#include "browser_core/sync_spaces_index.h"
#include "browser_core/sync_spaces_newer.h"
#include "browser_core/sync_today_folders.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "chrome/browser/sync/data_type_store_service_factory.h"
#include "chrome/browser/sync/device_info_sync_service_factory.h"
#include "chrome/browser/sync/sync_service_factory.h"
#include "chrome/common/channel_info.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "components/sync/base/data_type.h"
#include "components/sync/base/deletion_origin.h"
#include "components/sync/base/report_unrecoverable_error.h"
#include "components/sync/base/unique_position.h"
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
#include "components/sync/protocol/unique_position.pb.h"
#include "components/sync/service/data_type_controller.h"
#include "components/sync/service/sync_service.h"
#include "components/sync_device_info/device_info.h"
#include "components/sync_device_info/device_info_sync_service.h"
#include "components/sync_device_info/device_info_tracker.h"
#include "ui/base/idle/idle.h"
#include "ui/base/page_transition_types.h"
#include "url/gurl.h"
#include "url/url_constants.h"

namespace browser_core::sync_spaces {
namespace {

using Entity = sync_spaces_pb::SpaceEntity;

constexpr base::TimeDelta kSettle = base::Seconds(1);

constexpr int64_t kSeenStep = 60 * 60;

constexpr base::TimeDelta kShownSettle = base::Minutes(2);

constexpr base::TimeDelta kInUse = base::Minutes(10);

std::string TodayKey(const base::Uuid& id) {
  return kTodayPrefix + Key(id);
}

std::string Bytes(const syncer::UniquePosition& position) {
  std::string bytes;
  position.SerializeToString(&bytes);
  return bytes;
}

syncer::UniquePosition PositionOf(const Entity& entity) {
  sync_pb::UniquePosition proto;
  return proto.ParseFromString(entity.position()) ? syncer::UniquePosition::FromProto(proto)
                                                  : syncer::UniquePosition();
}

bool PlacedBefore(const syncer::UniquePosition& a, const syncer::UniquePosition& b) {
  return a.IsValid() && (!b.IsValid() || a.LessThan(b));
}

bool Newer(const std::unique_ptr<syncer::EntityChange>& change) {
  if (change->type() == syncer::EntityChange::ACTION_DELETE) {
    return false;
  }
  const std::optional<Entity> entity = Parse(change->data());
  return entity && WrittenByNewer(*entity);
}

bool Handed(const std::string& node) {
  return std::ranges::any_of(handed::All(), [&](const auto& each) {
    return each.second.node.id.is_valid() && Key(each.second.node.id) == node;
  });
}

Space* UntouchedDefault() {
  std::vector<Space*> own = Space::All();
  std::erase_if(own, [](Space* space) { return !Synced(space); });
  if (own.size() != 1) {
    return nullptr;
  }
  Space* space = own.front();
  const FirstSpace first = {
      .named = space->touched(),
      .coloured = space->color().has_value() || !space->theme().empty(),
      .today_tabs = space->today().size(),
      .pinned_rows = space->pinned_rows().size(),
      .favorites = Favorites::In(*space).size(),
  };
  return GivesWay(first) ? space : nullptr;
}

bool Syncs(const GURL& url) {
  return url.is_valid() && !url.SchemeIs(url::kDataScheme) && !url.SchemeIsBlob() &&
         !url.SchemeIs(url::kJavaScriptScheme) && !url.SchemeIsFileSystem() &&
         !url.SchemeIs(url::kAboutScheme);
}

int64_t SeenHere(bc_id row, const Tab& tab) {
  return (Window::Showing(row) ? base::Time::Now() : tab.last_seen()).ToTimeT();
}

bool InUse() {
  return ui::CalculateIdleTime() < kInUse.InSeconds();
}

syncer::DeviceInfoSyncService* DevicesOf(Profile* profile) {
  return profile ? DeviceInfoSyncServiceFactory::GetForProfile(profile) : nullptr;
}

std::vector<std::string> ShownHere() {
  std::vector<std::string> tabs;
  for (Space* space : Space::All()) {
    if (!Synced(space)) {
      continue;
    }
    for (bc_id row : space->today()) {
      const Space::Node* node = space->NodeOf(row);
      if (node && node->id.is_valid() && Window::Showing(row)) {
        tabs.push_back(Key(node->id));
      }
    }
  }
  return tabs;
}

std::map<std::string, Entity> Current(const std::map<std::string, Entity>& known) {
  std::map<std::string, Entity> all;
  for (Space* space : Space::All()) {
    if (!Synced(space)) {
      continue;
    }
    const std::string space_key = Key(space->node().id);
    Entity& entity = all[space_key];
    entity.set_id(space_key);
    entity.set_kind(Entity::SPACE);
    entity.set_position(Bytes(space->node().position));
    entity.set_name(space->name());
    if (space->color()) {
      entity.set_color(*space->color());
    }
    entity.set_icon(space->icon());
    entity.set_theme(space->theme());
    for (bc_id row : space->pinned_rows()) {
      const Space::Node* node = space->NodeOf(row);
      if (!node || !node->id.is_valid()) {
        continue;
      }
      Entity& each = all[Key(node->id)];
      each.set_id(Key(node->id));
      each.set_space(space_key);
      if (const Space::Node* folder = space->NodeOf(space->FolderOf(row))) {
        each.set_parent(Key(folder->id));
      }
      each.set_position(Bytes(node->position));
      if (space->IsFolder(row)) {
        each.set_kind(Entity::FOLDER);
        each.set_name(space->FolderName(row));
        each.set_icon(space->FolderIcon(row));
      } else {
        each.set_kind(Entity::PIN);
        each.set_url(space->PinnedUrl(row).spec());
        if (Tab* tab = Tab::Get(row)) {
          each.set_name(tab->name());
          each.set_title(tab->Title());
          each.set_icon(tab->icon());
        }
      }
    }
    for (bc_id folder : space->TodayFolders()) {
      const Space::Node* node = space->NodeOf(folder);
      if (!node || !node->id.is_valid()) {
        continue;
      }
      Entity& each = all[TodayKey(node->id)];
      each.set_id(TodayKey(node->id));
      each.set_kind(Entity::TODAY_FOLDER);
      each.set_space(space_key);
      each.set_position(Bytes(node->position));
      each.set_name(space->FolderName(folder));
      each.set_icon(space->FolderIcon(folder));
    }
    for (bc_id row : space->today()) {
      const Space::Node* node = space->NodeOf(row);
      Tab* tab = Tab::Get(row);
      if (!node || !node->id.is_valid() || !tab) {
        continue;
      }
      const std::string key = TodayKey(node->id);
      auto was = known.find(key);
      const GURL url = tab->Url();
      if (!Syncs(url)) {
        if (was != known.end()) {
          all[key] = was->second;
        }
        continue;
      }
      Entity& each = all[key];
      each.set_id(key);
      each.set_kind(Entity::TODAY);
      each.set_space(space_key);
      if (const Space::Node* folder = space->NodeOf(space->FolderOf(row));
          folder && folder->id.is_valid()) {
        SetTodayFolder(each, Key(folder->id));
      }
      each.set_position(Bytes(node->position));
      each.set_url(url.spec());
      each.set_name(tab->name());
      each.set_title(tab->Title());
      each.set_icon(tab->icon());
      const int64_t here = SeenHere(row, *tab);
      const bool sent = was != known.end() && was->second.has_seen();
      each.set_seen(sent && here < was->second.seen() + kSeenStep ? was->second.seen() : here);
    }
    for (const auto& [tab, mark] : handed::All()) {
      if (mark.home == space->id() && mark.node.id.is_valid()) {
        SendAsKnown(mark.pin ? Key(mark.node.id) : TodayKey(mark.node.id), known, all);
      }
    }
  }
  return all;
}

bool IsToday(const Space& space, bc_id row) {
  return row && (std::ranges::contains(space.today(), row) || space.IsTodayFolder(row));
}

bool SameKind(const Entity& entity, const Local& local) {
  if (entity.kind() == Entity::SPACE || !local.row) {
    return entity.kind() == Entity::SPACE && !local.row;
  }
  const bool folder = entity.kind() == Entity::FOLDER || entity.kind() == Entity::TODAY_FOLDER;
  return folder == local.space->IsFolder(local.row);
}

bool SameFields(const Entity& a, const Entity& b, bool ignore_title) {
  return a.has_id() == b.has_id() && a.id() == b.id() && a.has_kind() == b.has_kind() &&
         a.kind() == b.kind() && a.has_space() == b.has_space() && a.space() == b.space() &&
         a.has_parent() == b.has_parent() && a.parent() == b.parent() &&
         a.has_position() == b.has_position() && a.position() == b.position() &&
         a.has_name() == b.has_name() && a.name() == b.name() && a.has_url() == b.has_url() &&
         a.url() == b.url() &&
         (ignore_title || (a.has_title() == b.has_title() && a.title() == b.title())) &&
         a.has_color() == b.has_color() && a.color() == b.color() &&
         a.has_icon() == b.has_icon() && a.icon() == b.icon() && a.has_theme() == b.has_theme() &&
         a.theme() == b.theme() && a.has_seen() == b.has_seen() && a.seen() == b.seen() &&
         a.has_today_folder() == b.has_today_folder() && a.today_folder() == b.today_folder() &&
         std::ranges::equal(a.shown(), b.shown()) && a.unknown_fields() == b.unknown_fields();
}

bool SameEntity(const Entity& a, const Entity& b, bool ignore_title) {
  const bool same = SameFields(a, b, ignore_title);
#if DCHECK_IS_ON()
  Entity a_compared = a;
  Entity b_compared = b;
  if (ignore_title) {
    a_compared.clear_title();
    b_compared.clear_title();
  }
  DCHECK_EQ(same, a_compared.SerializeAsString() == b_compared.SerializeAsString());
#endif
  return same;
}

class Bridge;
std::map<Profile*, Bridge*>& Bridges();

class Bridge : public syncer::DataTypeSyncBridge,
               public ProfileObserver,
               public syncer::DeviceInfoTracker::Observer {
 public:
  explicit Bridge(Profile* profile)
      : syncer::DataTypeSyncBridge(std::make_unique<syncer::ClientTagBasedDataTypeProcessor>(
            syncer::ILO_SPACE,
            base::BindRepeating(&syncer::ReportUnrecoverableError, chrome::GetChannel()))) {
    profile_observation_.Observe(profile);
    DataTypeStoreServiceFactory::GetForProfile(profile)->GetStoreFactory().Run(
        syncer::ILO_SPACE,
        base::BindOnce(&Bridge::OnStoreCreated, weak_factory_.GetWeakPtr()));
  }

  void Changed() {
    if (store_ && !paused_ && !timer_.IsRunning()) {
      timer_.Start(FROM_HERE, kSettle, base::BindOnce(&Bridge::Look, base::Unretained(this)));
    }
  }

  bool paused() const { return paused_; }

  bool off() const { return ready_ && !change_processor()->IsTrackingMetadata(); }

  void ShownChanged() {
    if (store_ && !paused_ && change_processor()->IsTrackingMetadata() && !Space::All().empty()) {
      WaitToShow(InUse());
    }
  }

  void DevicesHeard(base::Time started) {
    if (shown_.DevicesHeard(started, AccountDevices())) {
      ScheduleAutoArchive();
    }
  }

  std::map<std::string, base::Time> ShownElsewhere() {
    if (shown_.lists().empty()) {
      return {};
    }
    return shown_.Elsewhere([&](const std::string& device) { return Ours(device); },
                            AccountDevices());
  }

  void StopShowing(base::OnceClosure done) {
    shown_timer_.Stop();
    if (!store_ || paused_ || shown_.leaving() || !change_processor()->IsTrackingMetadata()) {
      std::move(done).Run();
      return;
    }
    std::unique_ptr<syncer::DataTypeStore::WriteBatch> batch = store_->CreateWriteBatch();
    shown_.Leave([&](const std::string& device) { return Ours(device); }, *batch,
                 std::move(done));
    if (!shown_.leaving()) {
      return;
    }
    store_->CommitWriteBatch(std::move(batch),
                             base::BindOnce(&Bridge::OnCommit, weak_factory_.GetWeakPtr()));
  }

  std::unique_ptr<syncer::MetadataChangeList> CreateMetadataChangeList() override {
    return std::make_unique<syncer::InMemoryMetadataChangeList>();
  }

  std::optional<syncer::ModelError> MergeFullSyncData(
      std::unique_ptr<syncer::MetadataChangeList> metadata_changes,
      syncer::EntityChangeList changes) override {
    restoring_ = false;
    Space* untouched = UntouchedDefault();
    const bool account_has_spaces =
        std::ranges::any_of(changes, [](const std::unique_ptr<syncer::EntityChange>& change) {
          if (change->type() == syncer::EntityChange::ACTION_DELETE) {
            return false;
          }
          const std::optional<Entity> entity = Parse(change->data());
          return entity && entity->kind() == Entity::SPACE;
        });
    std::optional<syncer::ModelError> error =
        ApplyIncrementalSyncChanges(std::move(metadata_changes), std::move(changes));
    if (!error && !paused_ && untouched && account_has_spaces) {
      Drop(untouched->id());
    }
    Changed();
    return error;
  }

  std::optional<syncer::ModelError> ApplyIncrementalSyncChanges(
      std::unique_ptr<syncer::MetadataChangeList> metadata_changes,
      syncer::EntityChangeList changes) override {
    if (!store_) {
      return std::nullopt;
    }
    if (paused_ || std::ranges::any_of(changes, Newer)) {
      if (!paused_) {
        LOG(ERROR) << "browser: sync spaces paused, as a newer ilo wrote them";
      }
      paused_ = true;
      timer_.Stop();
      shown_timer_.Stop();
      return std::nullopt;
    }
    std::unique_ptr<syncer::DataTypeStore::WriteBatch> batch =
        store_->CreateWriteBatch(std::move(metadata_changes));
    std::vector<Entity> put;
    std::vector<std::string> deleted;
    bool shown = false;
    for (const std::unique_ptr<syncer::EntityChange>& change : changes) {
      const std::string& key = change->storage_key();
      if (shown_.Take(*change, *batch, base::Time::Now())) {
        shown = true;
        continue;
      }
      if (change->type() == syncer::EntityChange::ACTION_DELETE) {
        known_.erase(key);
        waiting_.erase(key);
        batch->DeleteData(key);
        deleted.push_back(key);
        continue;
      }
      std::optional<Entity> entity = Parse(change->data());
      if (!entity) {
        continue;
      }
      known_[key] = *entity;
      batch->WriteData(key, entity->SerializeAsString());
      put.push_back(*std::move(entity));
    }
    store_->CommitWriteBatch(std::move(batch),
                             base::BindOnce(&Bridge::OnCommit, weak_factory_.GetWeakPtr()));
    if (!put.empty() || !deleted.empty()) {
      Apply(std::move(put), deleted);
      Changed();
    }
    shown_.Applied();
    if (shown) {
      ScheduleAutoArchive();
    }
    return std::nullopt;
  }

  std::unique_ptr<syncer::DataBatch> GetDataForCommit(StorageKeyList keys) override {
    auto batch = std::make_unique<syncer::MutableDataBatch>();
    for (const std::string& key : keys) {
      if (auto it = known_.find(key); it != known_.end()) {
        batch->Put(key, DataOf(it->second));
      } else if (auto list = shown_.lists().find(key); list != shown_.lists().end()) {
        batch->Put(key, DataOf(list->second));
      }
    }
    return batch;
  }

  std::unique_ptr<syncer::DataBatch> GetAllDataForDebugging() override {
    auto batch = std::make_unique<syncer::MutableDataBatch>();
    for (const auto& [key, entity] : known_) {
      batch->Put(key, DataOf(entity));
    }
    for (const auto& [key, list] : shown_.lists()) {
      batch->Put(key, DataOf(list));
    }
    return batch;
  }

  std::string GetClientTag(const syncer::EntityData& data) const override {
    std::optional<Entity> entity = Parse(data);
    if (!entity) {
      entity = ParseShown(data);
    }
    return entity ? entity->id() : std::string();
  }

  std::string GetStorageKey(const syncer::EntityData& data) const override {
    return GetClientTag(data);
  }

  void ApplyDisableSyncChanges(
      std::unique_ptr<syncer::MetadataChangeList> metadata_changes) override {
    timer_.Stop();
    shown_timer_.Stop();
    known_.clear();
    shown_.Clear();
    waiting_.clear();
    pages_.clear();
    restoring_ = false;
    paused_ = false;
    ScheduleAutoArchive();
    if (!store_) {
      return;
    }
    store_->DeleteAllDataAndMetadata(std::move(metadata_changes), base::DoNothing());
  }

  bool IsEntityDataValid(const syncer::EntityData& data) const override { return Valid(data); }

  sync_pb::EntitySpecifics TrimAllSupportedFieldsFromRemoteSpecifics(
      const sync_pb::EntitySpecifics& specifics) const override {
    return sync_pb::EntitySpecifics();
  }

  void OnProfileWillBeDestroyed(Profile* profile) override {
    timer_.Stop();
    shown_timer_.Stop();
    shown_.Stop();
    devices_observation_.Reset();
    profile_observation_.Reset();
    store_.reset();
    Bridges().erase(profile);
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
      Entity entity;
      if (!entity.ParseFromString(record.value)) {
        continue;
      }
      if (IsShownKey(record.id)) {
        shown_.Load(record.id, std::move(entity), base::Time::Now());
      } else {
        known_[record.id] = std::move(entity);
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
    ready_ = true;
    if (syncer::DeviceInfoSyncService* devices = DevicesOf(profile_observation_.GetSource())) {
      devices_observation_.Observe(devices->GetDeviceInfoTracker());
    }
    if (off()) {
      ScheduleAutoArchive();
    }
    Changed();
  }

  void OnDeviceInfoChange() override { ScheduleAutoArchive(); }

  std::vector<std::string> AccountDevices() {
    std::vector<std::string> guids;
    if (syncer::DeviceInfoSyncService* devices = DevicesOf(profile_observation_.GetSource())) {
      for (const syncer::DeviceInfo* device : devices->GetDeviceInfoTracker()->GetAllDeviceInfo()) {
        guids.push_back(device->guid());
      }
    }
    return guids;
  }

  bool Ours(const std::string& device) {
    syncer::DeviceInfoSyncService* devices = DevicesOf(profile_observation_.GetSource());
    return device == change_processor()->TrackedCacheGuid() ||
           (devices && devices->GetDeviceInfoTracker()->IsRecentLocalCacheGuid(device));
  }

  ShownWrite ShownWriteNow(bool used) {
    return shown_.Plan(change_processor()->TrackedCacheGuid(),
                       [&](const std::string& device) { return Ours(device); }, AccountDevices(),
                       ShownHere(), used, base::Time::Now());
  }

  void WaitToShow(bool used) {
    if (shown_.leaving()) {
      return;
    }
    if (shown_timer_.IsRunning()) {
      renew_ = renew_ || used;
      return;
    }
    renew_ = used;
    if (!ShownWriteNow(renew_).empty()) {
      shown_timer_.Start(FROM_HERE, kShownSettle,
                         base::BindOnce(&Bridge::Show, base::Unretained(this)));
    }
  }

  void Show() {
    const bool used = std::exchange(renew_, false);
    if (!store_ || paused_ || shown_.leaving() || !change_processor()->IsTrackingMetadata() ||
        Space::All().empty()) {
      return;
    }
    ShownWrite write = ShownWriteNow(used);
    if (write.empty()) {
      return;
    }
    std::unique_ptr<syncer::DataTypeStore::WriteBatch> batch = store_->CreateWriteBatch();
    shown_.Write(std::move(write), *batch);
    store_->CommitWriteBatch(std::move(batch),
                             base::BindOnce(&Bridge::OnCommit, weak_factory_.GetWeakPtr()));
  }

  void OnCommit(const std::optional<syncer::ModelError>& error) {
    if (error) {
      change_processor()->ReportError(*error);
    }
  }

  void Look() {
    if (!store_ || paused_ || !change_processor()->IsTrackingMetadata() || Space::All().empty()) {
      return;
    }
    if (restoring_) {
      restoring_ = false;
      const std::map<std::string, Entity> current = Current(known_);
      std::vector<Entity> missed;
      for (const auto& [key, entity] : known_) {
        if (!current.contains(key)) {
          missed.push_back(entity);
        }
      }
      Apply(std::move(missed), {});
    }
    WaitToShow(InUse());
    std::map<std::string, Entity> current = Current(known_);
    std::unique_ptr<syncer::DataTypeStore::WriteBatch> batch = store_->CreateWriteBatch();
    std::map<std::string, std::string> pages;
    size_t sent = 0;
    size_t gone = 0;
    size_t bytes = 0;
    for (auto& [key, entity] : current) {
      auto it = known_.find(key);
      const bool today = entity.kind() == Entity::TODAY;
      if (today) {
        auto was = pages_.find(key);
        const bool keep = it != known_.end() && it->second.kind() == Entity::TODAY &&
                          (was == pages_.end() || was->second == entity.url());
        pages[key] = entity.url();
        if (keep) {
          entity.set_url(it->second.url());
        }
      }
      if (it != known_.end() && SameEntity(it->second, entity, today)) {
        continue;
      }
      change_processor()->Put(key, DataOf(entity), batch->GetMetadataChangeList());
      std::string data = entity.SerializeAsString();
      bytes += data.size();
      batch->WriteData(key, std::move(data));
      known_.insert_or_assign(key, std::move(entity));
      ++sent;
    }
    for (auto it = known_.begin(); it != known_.end();) {
      if (current.contains(it->first) || waiting_.contains(it->first)) {
        ++it;
        continue;
      }
      change_processor()->Delete(it->first, syncer::DeletionOrigin::Unspecified(),
                                 batch->GetMetadataChangeList());
      batch->DeleteData(it->first);
      it = known_.erase(it);
      ++gone;
    }
    pages_ = std::move(pages);
    if (sent || gone) {
      store_->CommitWriteBatch(std::move(batch),
                               base::BindOnce(&Bridge::OnCommit, weak_factory_.GetWeakPtr()));
      LOG(ERROR) << "browser: sync spaces sent " << sent << " deleted " << gone << " bytes "
                 << bytes;
    }
  }

  void Apply(std::vector<Entity> put, const std::vector<std::string>& deleted) {
    std::erase_if(put, [](const Entity& entity) { return Handed(NodeKey(entity.id())); });
    std::map<std::string, Local> index = Index();
    std::set<std::string> putting;
    for (const Entity& entity : put) {
      putting.insert(NodeKey(entity.id()));
    }
    for (const std::string& key : deleted) {
      auto it = index.find(NodeKey(key));
      if (it == index.end() || (it->second.row && putting.contains(it->first)) ||
          (it->second.row && IsToday(*it->second.space, it->second.row) != (key != NodeKey(key)))) {
        continue;
      }
      Remove(it->second);
      index = Index();
    }
    for (const std::string& key : waiting_) {
      if (auto it = known_.find(key); it != known_.end()) {
        put.push_back(it->second);
      }
    }
    waiting_.clear();
    std::ranges::stable_sort(put, [](const Entity& a, const Entity& b) {
      if ((a.kind() == Entity::SPACE) != (b.kind() == Entity::SPACE)) {
        return a.kind() == Entity::SPACE;
      }
      return PlacedBefore(PositionOf(a), PositionOf(b));
    });
    for (bool progress = true; progress && !put.empty();) {
      progress = false;
      for (auto it = put.begin(); it != put.end();) {
        const bool ready =
            it->kind() == Entity::SPACE ||
            (index.contains(it->space()) &&
             (it->kind() == Entity::TODAY || it->parent().empty() || index.contains(it->parent())));
        if (!ready) {
          ++it;
          continue;
        }
        Place(index, *it, [&] { return Put(*it, index); });
        it = put.erase(it);
        progress = true;
      }
    }
    for (Entity& entity : put) {
      if (index.contains(entity.space())) {
        entity.clear_parent();
        Place(index, entity, [&] { return Put(entity, index); });
      } else {
        waiting_.insert(entity.id());
      }
    }
    MakeTodayFolders();
    RefreshOtherTabs();
  }

  void MakeTodayFolders() {
    std::map<std::string, Local> index;
    for (const auto& [key, folder] : known_) {
      if (folder.kind() != Entity::TODAY_FOLDER) {
        continue;
      }
      if (index.empty()) {
        index = Index();
      }
      auto space = index.find(folder.space());
      if (index.contains(NodeKey(key)) || space == index.end() || space->second.row) {
        continue;
      }
      Space& in = *space->second.space;
      std::vector<bc_id> tabs;
      for (bc_id row : in.today()) {
        const Space::Node* node = in.NodeOf(row);
        auto tab = node ? known_.find(TodayKey(node->id)) : known_.end();
        if (tab != known_.end() && TodayFolderOf(tab->second, known_) == key) {
          tabs.push_back(row);
        }
      }
      if (const bc_id made = in.AddTodayFolder(folder.name(), tabs)) {
        in.SetFolderIcon(made, folder.icon());
        in.RestoreNodes(in.node(),
                        {{made, {base::Uuid::ParseLowercase(NodeKey(key)), PositionOf(folder)}}});
        index = Index();
      }
    }
  }

  void Drop(bc_id space) {
    Space* dropped = Space::FromId(space);
    std::vector<Space*> others = Space::All();
    std::erase_if(others, [&](Space* each) { return each == dropped || !Synced(each); });
    if (!dropped || others.empty()) {
      return;
    }
    const std::vector<bc_id> today = dropped->today();
    for (auto it = today.rbegin(); it != today.rend(); ++it) {
      Window::MoveToSpace(*it, others.front()->id());
    }
    Window::DeleteSpace(space);
  }

  void Remove(const Local& local) {
    if (!local.row) {
      Window::DeleteSpace(local.space->id());
    } else if (local.space->IsFolder(local.row)) {
      local.space->DeleteFolder(local.row);
    } else {
      LOG(ERROR) << "browser: synced close " << local.row;
      Window::CloseTab(local.row);
    }
  }

  Local Put(const Entity& entity, const std::map<std::string, Local>& index) {
    const std::string node_key = NodeKey(entity.id());
    const Space::Node node{base::Uuid::ParseLowercase(node_key), PositionOf(entity)};
    auto here = index.find(node_key);
    if (here != index.end() && !SameKind(entity, here->second)) {
      return {};
    }
    if (entity.kind() == Entity::SPACE) {
      Space* space = here != index.end() ? here->second.space : nullptr;
      if (!space) {
        space = Space::Create(entity.name());
        space->SetProfile(DirOf(StartProfile()));
      }
      space->SetName(entity.name());
      space->SetColor(entity.has_color() ? std::optional(entity.color()) : std::nullopt);
      space->SetIcon(entity.icon());
      space->SetTheme(entity.theme());
      space->RestoreNodes(node, {});
      return {space, 0};
    }
    auto in = index.find(entity.space());
    if (in == index.end() || in->second.row) {
      return {};
    }
    Space* space = in->second.space;
    if (entity.kind() == Entity::TODAY_FOLDER) {
      PutTodayFolder(entity, space, here != index.end() ? here->second : Local());
      return {};
    }
    if (here != index.end() && here->second.space != space && entity.kind() == Entity::TODAY &&
        IsToday(*here->second.space, here->second.row)) {
      Window::MoveToSpace(here->second.row, space->id());
      const std::map<std::string, Local> moved = Index();
      if (auto now = moved.find(node_key); now != moved.end() && now->second.space == space) {
        return {space, PutToday(entity, space, now->second.row, moved)};
      }
    }
    if (here != index.end() && here->second.space != space) {
      Remove(here->second);
      here = index.end();
    }
    bc_id row = here != index.end() ? here->second.row : 0;
    if (entity.kind() == Entity::TODAY) {
      return {space, PutToday(entity, space, row, index)};
    }
    auto parent = entity.parent().empty() ? index.end() : index.find(entity.parent());
    bc_id folder = parent != index.end() && parent->second.space == space ? parent->second.row : 0;
    if (!space->IsFolder(folder) || space->IsTodayFolder(folder)) {
      folder = 0;
    }
    size_t at = 0;
    for (bc_id sibling : space->pinned_rows()) {
      const Space::Node* each = space->NodeOf(sibling);
      if (sibling != row && space->FolderOf(sibling) == folder && each &&
          PlacedBefore(each->position, node.position)) {
        ++at;
      }
    }
    const GURL url(entity.url());
    if (!row && entity.kind() == Entity::FOLDER) {
      row = space->AddFolder(entity.name(), folder, at);
      space->SetFolderIcon(row, entity.icon());
    } else if (!row) {
      SavedTab saved;
      sessions::SerializedNavigationEntry& page = saved.history.emplace_back();
      page.set_index(0);
      page.set_virtual_url(url);
      page.set_original_request_url(url);
      page.set_title(base::UTF8ToUTF16(entity.title()));
      page.set_transition_type(ui::PAGE_TRANSITION_AUTO_BOOKMARK);
      page.set_timestamp(base::Time::Now());
      saved.name = entity.name();
      saved.icon = entity.icon();
      row = Tab::Restore(space->profile(), saved);
      if (!row) {
        return {};
      }
      space->AddPinned(row, folder, at, url);
    } else {
      const Space::Node* was = space->NodeOf(row);
      const bool today = IsToday(*space, row);
      if (space->IsTodayFolder(row)) {
        space->MoveFolder(row, true, folder, at, [](bc_id tab) {
          const Tab* each = Tab::Get(tab);
          return each ? each->Url() : GURL();
        });
      } else if (today || space->FolderOf(row) != folder || !was ||
                 !was->position.Equals(node.position)) {
        space->Move(row, true, folder, at, [&](bc_id) { return url; });
      }
      if (space->IsFolder(row)) {
        space->RenameFolder(row, entity.name());
        space->SetFolderIcon(row, entity.icon());
      } else if (url != space->PinnedUrl(row)) {
        space->SetPinnedUrl(row, url);
      }
    }
    space->RestoreNodes(space->node(), {{row, node}});
    return {space, row};
  }

  void PutTodayFolder(const Entity& entity, Space* space, const Local& here) {
    const bc_id row = here.space == space ? here.row : 0;
    if (!row || !space->IsFolder(row)) {
      return;
    }
    if (!space->IsTodayFolder(row)) {
      space->MoveFolder(row, false, 0, 0, [](bc_id) { return GURL(); });
      if (!space->IsTodayFolder(row)) {
        return;
      }
    }
    space->RenameFolder(row, entity.name());
    space->SetFolderIcon(row, entity.icon());
    space->RestoreNodes(space->node(),
                        {{row, {base::Uuid::ParseLowercase(NodeKey(entity.id())),
                                PositionOf(entity)}}});
  }

  bc_id PutToday(const Entity& entity,
                 Space* space,
                 bc_id row,
                 const std::map<std::string, Local>& index) {
    const Space::Node node{base::Uuid::ParseLowercase(NodeKey(entity.id())), PositionOf(entity)};
    const GURL url(entity.url());
    const std::u16string title = base::UTF8ToUTF16(entity.title());
    bc_id folder = 0;
    if (const std::string in = TodayFolderOf(entity, known_); !in.empty()) {
      auto it = index.find(NodeKey(in));
      if (it != index.end() && it->second.space == space &&
          space->IsTodayFolder(it->second.row)) {
        folder = it->second.row;
      }
    }
    size_t at = 0;
    for (bc_id sibling : folder ? space->TodayFolderTabs(folder) : space->today()) {
      const Space::Node* each = space->NodeOf(sibling);
      if (sibling != row && each && PlacedBefore(each->position, node.position)) {
        ++at;
      }
    }
    const base::Time seen = entity.has_seen()
                                ? std::min(base::Time::FromTimeT(entity.seen()), base::Time::Now())
                                : base::Time::Now();
    if (!row) {
      if (!Syncs(url)) {
        return 0;
      }
      SavedTab saved;
      sessions::SerializedNavigationEntry& page = saved.history.emplace_back();
      page.set_index(0);
      page.set_virtual_url(url);
      page.set_original_request_url(url);
      page.set_title(title);
      page.set_transition_type(ui::PAGE_TRANSITION_LINK);
      page.set_timestamp(base::Time::Now());
      saved.name = entity.name();
      saved.icon = entity.icon();
      saved.last_seen = seen;
      row = Tab::Restore(space->profile(), saved);
      if (!row) {
        return 0;
      }
      if (folder) {
        space->AddAt(row, 0);
        space->Move(row, false, folder, at, [](bc_id) { return GURL(); });
      } else {
        space->AddAt(row, at);
      }
    } else {
      const Space::Node* was = space->NodeOf(row);
      if (!IsToday(*space, row) || space->FolderOf(row) != folder || !was ||
          !was->position.Equals(node.position)) {
        space->Move(row, false, folder, at, [](bc_id) { return GURL(); });
      }
      Tab* tab = Tab::Get(row);
      if (tab && Syncs(url) && url != tab->Url() && !Window::Showing(row)) {
        auto repoint = base::BindOnce(
            [](bc_id row, const GURL& url, const std::u16string& title) {
              if (Tab* tab = Tab::Get(row)) {
                tab->Repoint(url, title);
              }
            },
            row, url, title);
        if (tab->web_contents()) {
          tab->Unload(std::move(repoint));
        } else {
          std::move(repoint).Run();
        }
      }
      if (tab && seen > tab->last_seen()) {
        tab->set_last_seen(seen);
      }
    }
    space->RestoreNodes(space->node(), {{row, node}});
    const Tab* tab = Tab::Get(row);
    if (Checked()) {
      LOG(ERROR) << "browser: synced today " << row << " in space " << space->id() << " at " << at
                 << (tab && tab->web_contents() ? " loaded " : " unloaded ") << url.spec();
    }
    return row;
  }

  base::ScopedObservation<Profile, ProfileObserver> profile_observation_{this};
  std::unique_ptr<syncer::DataTypeStore> store_;
  std::map<std::string, Entity> known_;
  std::set<std::string> waiting_;
  std::map<std::string, std::string> pages_;
  bool restoring_ = true;
  bool paused_ = false;
  base::OneShotTimer timer_;
  bool ready_ = false;
  ShownRecords shown_{*change_processor()};
  base::OneShotTimer shown_timer_;
  bool renew_ = false;
  base::ScopedObservation<syncer::DeviceInfoTracker, syncer::DeviceInfoTracker::Observer>
      devices_observation_{this};
  base::WeakPtrFactory<Bridge> weak_factory_{this};
};

std::map<Profile*, Bridge*>& Bridges() {
  static base::NoDestructor<std::map<Profile*, Bridge*>> bridges;
  return *bridges;
}

void AskForSpaces() {
  Profile* start = StartProfile();
  if (syncer::SyncService* service = start ? SyncServiceFactory::GetForProfile(start) : nullptr) {
    service->TriggerRefresh(syncer::SyncService::TriggerRefreshSource::kUnknown,
                            {syncer::ILO_SPACE, syncer::DEVICE_INFO});
  }
}

Hearing& AccountHearing() {
  static base::NoDestructor<Hearing> hearing(base::BindRepeating(&ScheduleAutoArchive),
                                             base::BindRepeating(&AskForSpaces));
  return *hearing;
}

}

std::unique_ptr<syncer::DataTypeController> Controller(Profile* profile) {
  Bridge*& bridge = Bridges()[profile];
  if (!bridge) {
    bridge = new Bridge(profile);
  }
  syncer::DataTypeControllerDelegate* delegate =
      bridge->change_processor()->GetControllerDelegate().get();
  return std::make_unique<syncer::DataTypeController>(
      syncer::ILO_SPACE,
      std::make_unique<syncer::ForwardingDataTypeControllerDelegate>(delegate),
      std::make_unique<syncer::ForwardingDataTypeControllerDelegate>(delegate));
}

void Changed() {
  for (const auto& [profile, bridge] : Bridges()) {
    bridge->Changed();
  }
}

void Away() {
  AccountHearing().Away();
}

void Off() {
  AccountHearing().Off();
}

void SyncActive(bool active) {
  AccountHearing().Active(active);
}

void Downloaded(base::Time started, bool spaces, bool devices) {
  if (spaces) {
    AccountHearing().Downloaded(started);
  }
  if (auto bridge = Bridges().find(StartProfile()); devices && bridge != Bridges().end()) {
    bridge->second->DevicesHeard(started);
  }
}

bool Heard() {
  auto bridge = Bridges().find(StartProfile());
  return (bridge != Bridges().end() && bridge->second->off()) || AccountHearing().heard();
}

std::map<bc_id, base::Time> ShownElsewhere() {
  std::map<bc_id, base::Time> rows;
  auto bridge = Bridges().find(StartProfile());
  if (bridge == Bridges().end()) {
    return rows;
  }
  const std::map<std::string, base::Time> tabs = bridge->second->ShownElsewhere();
  if (tabs.empty()) {
    return rows;
  }
  for (Space* space : Space::All()) {
    for (bc_id row : space->today()) {
      const Space::Node* node = space->NodeOf(row);
      auto shown = node && node->id.is_valid() ? tabs.find(Key(node->id)) : tabs.end();
      if (shown != tabs.end()) {
        rows[row] = shown->second;
      }
    }
  }
  return rows;
}

void ShownChanged() {
  if (auto bridge = Bridges().find(StartProfile()); bridge != Bridges().end()) {
    bridge->second->ShownChanged();
  }
}

void StopShowing(base::OnceClosure done) {
  auto bridge = Bridges().find(StartProfile());
  if (bridge == Bridges().end()) {
    std::move(done).Run();
    return;
  }
  bridge->second->StopShowing(std::move(done));
}

bool NeedsUpdate() {
  return std::ranges::any_of(Bridges(), [](const auto& each) { return each.second->paused(); });
}

}
