#include "browser_core/downloads.h"

#include <algorithm>
#include <cstdio>
#include <functional>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/supports_user_data.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/task/single_thread_task_runner.h"
#include "base/values.h"
#include "browser_core/agent_download_hold.h"
#include "browser_core/agent_page.h"
#include "browser_core/agent_session.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/auto_archive.h"
#include "browser_core/download_file_removed.h"
#include "browser_core/host.h"
#include "browser_core/profiles.h"
#include "browser_core/space.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/download/chrome_download_manager_delegate.h"
#include "chrome/browser/download/download_crx_util.h"
#include "chrome/browser/download/download_item_model.h"
#include "chrome/browser/icon_loader.h"
#include "chrome/browser/icon_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_keyed_service_factory.h"
#include "chrome/common/pref_names.h"
#include "components/download/content/public/all_download_item_notifier.h"
#include "components/download/public/common/download_item.h"
#include "components/keyed_service/core/keyed_service.h"
#include "components/pref_registry/pref_registry_syncable.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/web_contents.h"
#include "net/base/filename_util.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/gfx/image/image_skia_rep.h"

namespace browser_core {

namespace {

constexpr size_t kMaxListed = 500;

struct DownloadId : base::SupportsUserData::Data {
  static constexpr char kKey[] = "browser_core::DownloadId";
  bc_id id = NewId();
};

bc_id IdOf(download::DownloadItem* item) {
  auto* data = static_cast<DownloadId*>(item->GetUserData(DownloadId::kKey));
  if (!data) {
    auto id = std::make_unique<DownloadId>();
    data = id.get();
    item->SetUserData(DownloadId::kKey, std::move(id));
  }
  return data->id;
}

Profile* ProfileOf(download::DownloadItem* item) {
  return Profile::FromBrowserContext(content::DownloadItemUtils::GetBrowserContext(item));
}

int StateOf(const download::DownloadItem& item) {
  switch (item.GetState()) {
    case download::DownloadItem::IN_PROGRESS:
      return item.IsPaused() ? BC_DOWNLOAD_PAUSED : BC_DOWNLOAD_RUNNING;
    case download::DownloadItem::COMPLETE:
      return BC_DOWNLOAD_DONE;
    case download::DownloadItem::CANCELLED:
      return BC_DOWNLOAD_CANCELLED;
    default:
      return BC_DOWNLOAD_FAILED;
  }
}

class Downloads : public download::AllDownloadItemNotifier::Observer {
 public:
  void Observe(Profile* profile) {
    content::DownloadManager* manager = profile->GetDownloadManager();
    if (std::ranges::any_of(notifiers_,
                            [manager](const auto& each) { return each->GetManager() == manager; })) {
      return;
    }
    notifiers_.push_back(
        std::make_unique<download::AllDownloadItemNotifier>(manager, this));
    Changed();
    ScheduleAutoArchive();
  }

  std::vector<download::DownloadItem*> Listed() {
    std::vector<download::DownloadItem*> listed;
    for (const auto& notifier : notifiers_) {
      content::DownloadManager* manager = notifier->GetManager();
      if (!manager) {
        continue;
      }
      Profile* profile = Profile::FromBrowserContext(manager->GetBrowserContext());
      content::DownloadManager::DownloadVector all;
      manager->GetAllDownloads(&all);
      for (download::DownloadItem* item : all) {
        if (!download_crx_util::IsTrustedExtensionDownload(profile, *item) &&
            !item->IsTemporary() && !item->IsTransient() &&
            !item->GetFileNameToReportUser().empty() && !item->GetTargetFilePath().empty() &&
            !item->GetURL().is_empty() && DownloadItemModel(item).ShouldShowInUi()) {
          listed.push_back(item);
        }
      }
    }
    std::ranges::sort(listed, std::ranges::greater(), &download::DownloadItem::GetStartTime);
    if (listed.size() > kMaxListed) {
      listed.resize(kMaxListed);
    }
    return listed;
  }

  download::DownloadItem* Find(bc_id id) {
    for (download::DownloadItem* item : Listed()) {
      if (IdOf(item) == id) {
        return item;
      }
    }
    return nullptr;
  }

  download::DownloadItem* FindAny(bc_id id) {
    for (const auto& notifier : notifiers_) {
      content::DownloadManager* manager = notifier->GetManager();
      content::DownloadManager::DownloadVector all;
      if (manager) {
        manager->GetAllDownloads(&all);
      }
      for (download::DownloadItem* item : all) {
        if (IdOf(item) == id) {
          return item;
        }
      }
    }
    return nullptr;
  }

 private:
  void OnManagerInitialized(content::DownloadManager* manager) override {
    Changed();
    ScheduleAutoArchive();
  }
  void OnManagerGoingDown(content::DownloadManager* manager) override { Changed(); }
  void OnDownloadCreated(content::DownloadManager* manager,
                         download::DownloadItem* item) override {
    HoldForAgent(item);
    Changed();
  }
  void OnDownloadUpdated(content::DownloadManager* manager,
                         download::DownloadItem* item) override {
    if (ResolvedToPause(item)) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(
                         [](base::WeakPtr<Downloads> downloads, bc_id id) {
                           download::DownloadItem* item =
                               downloads ? downloads->FindAny(id) : nullptr;
                           if (item) {
                             PauseHeld(item);
                           }
                         },
                         weak_factory_.GetWeakPtr(), IdOf(item)));
    }
    std::string agent;
    bc_id tab = 0;
    const int state = StateOf(*item);
    if (AgentDownloadOf(item, &agent, &tab) && state != BC_DOWNLOAD_RUNNING &&
        state != BC_DOWNLOAD_PAUSED) {
      ForgetAgentDownload(item);
      const bool done = state == BC_DOWNLOAD_DONE;
      ReportAgentDownload({.agent = std::move(agent),
                           .tab = tab,
                           .download = IdOf(item),
                           .name = item->GetFileNameToReportUser().AsUTF8Unsafe(),
                           .url = item->GetURL().spec(),
                           .state = state,
                           .bytes = done ? item->GetReceivedBytes() : 0,
                           .path = done ? item->GetTargetFilePath().AsUTF8Unsafe() : ""});
    }
    if (state != BC_DOWNLOAD_RUNNING && state != BC_DOWNLOAD_PAUSED) {
      ScheduleAutoArchive();
    }
    CloseTabLeftBlank(item);
    Changed();
  }

  void CloseTabLeftBlank(download::DownloadItem* item) {
    const bool placed = !item->GetTargetFilePath().empty() ||
                        item->GetState() == download::DownloadItem::CANCELLED;
    if (!placed || item->IsSavePackageDownload() || !looked_for_blank_.insert(IdOf(item)).second) {
      return;
    }
    content::WebContents* contents = content::DownloadItemUtils::GetWebContents(item);
    const Tab* tab = contents ? Tab::FromWebContents(contents) : nullptr;
    if (!tab || AgentSpaceOf(tab->id()) || !contents->GetController().IsInitialNavigation()) {
      return;
    }
    fprintf(stderr, "browser: tab %llu closed, as its link was a download\n",
            static_cast<unsigned long long>(tab->id()));
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](bc_id id) {
                         content::WebContents* blank = Tab::FromId(id);
                         if (blank && blank->GetController().IsInitialNavigation()) {
                           Window::CloseTab(id, true);
                         }
                       },
                       tab->id()));
  }

  struct AgentReport {
    std::string agent;
    bc_id tab = 0;
    uint64_t request = 0;
    bc_id download = 0;
    std::string name;
    std::string url;
    int state = BC_DOWNLOAD_PAUSED;
    int64_t bytes = 0;
    std::string path;
    bool tab_empty = false;
  };

  void HoldForAgent(download::DownloadItem* item) {
    content::WebContents* contents = content::DownloadItemUtils::GetWebContents(item);
    const bc_id tab = contents ? Tab::IdOf(contents) : 0;
    const Space* space = tab ? AgentSpaceOf(tab) : nullptr;
    if (!space || item->GetState() != download::DownloadItem::IN_PROGRESS) {
      return;
    }
    const uint64_t request = AgentPage::TakeJob(contents);
    if (!request && IsHeld(tab)) {
      return;
    }
    MarkAgentDownload(item, space->agent()->id, tab);
    const base::FilePath name = net::GenerateFileName(
        item->GetURL(), item->GetContentDisposition(), std::string(),
        item->GetSuggestedFilename(), item->GetMimeType(), "download");
    ReportAgentDownload({.agent = space->agent()->id,
                         .tab = tab,
                         .request = request,
                         .download = IdOf(item),
                         .name = name.AsUTF8Unsafe(),
                         .url = item->GetURL().spec(),
                         .tab_empty = !contents->GetLastCommittedURL().SchemeIsHTTPOrHTTPS()});
  }

  void ReportAgentDownload(AgentReport report) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](const AgentReport& report) {
                         if (!Host().agent_download) {
                           return;
                         }
                         const bc_agent_download download = {
                             .agent = report.agent.c_str(),
                             .tab = report.tab,
                             .request = report.request,
                             .download = report.download,
                             .name = report.name.c_str(),
                             .url = report.url.c_str(),
                             .state = report.state,
                             .bytes = report.bytes,
                             .path = report.path.c_str(),
                             .tab_empty = report.tab_empty,
                         };
                         Host().agent_download(Host().context, &download);
                       },
                       std::move(report)));
  }
  void OnDownloadRemoved(content::DownloadManager* manager,
                         download::DownloadItem* item) override {
    Changed();
  }

  void Changed() {
    if (report_posted_) {
      return;
    }
    report_posted_ = true;
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Downloads::Report, weak_factory_.GetWeakPtr()));
  }

  void Report() {
    report_posted_ = false;
    if (!Host().downloads_changed) {
      return;
    }
    const std::vector<download::DownloadItem*> items = Listed();
    std::vector<std::string> text;
    text.reserve(items.size() * 3);
    std::vector<bc_download> downloads;
    downloads.reserve(items.size());
    for (download::DownloadItem* item : items) {
      Profile* profile = ProfileOf(item);
      const std::string& name = text.emplace_back(item->GetFileNameToReportUser().AsUTF8Unsafe());
      const std::string& url = text.emplace_back(item->GetURL().spec());
      const std::string& path = text.emplace_back(item->GetTargetFilePath().AsUTF8Unsafe());
      downloads.push_back({.id = IdOf(item),
                           .name = name.c_str(),
                           .url = url.c_str(),
                           .path = path.c_str(),
                           .received = item->GetReceivedBytes(),
                           .total = item->GetTotalBytes(),
                           .state = DownloadFileRemoved(*item) ? BC_DOWNLOAD_REMOVED
                                                               : StateOf(*item),
                           .open_when_done = item->GetOpenWhenComplete(),
                           .held = item->IsDangerous() || item->IsInsecure(),
                           .started = item->GetStartTime().InMillisecondsFSinceUnixEpoch(),
                           .profile = profile ? ProfileId(DirOf(profile->GetOriginalProfile())) : 0,
                           .off_the_record = profile && profile->IsOffTheRecord()});
    }
    Host().downloads_changed(Host().context, downloads.data(), downloads.size());
  }

  std::vector<std::unique_ptr<download::AllDownloadItemNotifier>> notifiers_;
  std::set<bc_id> looked_for_blank_;
  bool report_posted_ = false;
  base::WeakPtrFactory<Downloads> weak_factory_{this};
};

Downloads& TheDownloads() {
  static base::NoDestructor<Downloads> downloads;
  return *downloads;
}

download::DownloadItem* Find(bc_id id) {
  return TheDownloads().Find(id);
}

void ReportIcon(bc_id id, gfx::Image icon) {
  if (!Host().download_icon) {
    return;
  }
  std::optional<std::vector<uint8_t>> png;
  if (!icon.IsEmpty()) {
    png = gfx::PNGCodec::EncodeBGRASkBitmap(icon.AsImageSkia().GetRepresentation(2).GetBitmap(),
                                            false);
  }
  Host().download_icon(Host().context, id, png ? png->data() : nullptr, png ? png->size() : 0);
}

class PrefsFactory : public ProfileKeyedServiceFactory {
 public:
  static PrefsFactory* GetInstance() {
    static base::NoDestructor<PrefsFactory> instance;
    return instance.get();
  }

  PrefsFactory() : ProfileKeyedServiceFactory("BrowserCoreDownloads") {}

 private:
  std::unique_ptr<KeyedService> BuildServiceInstanceForBrowserContext(
      content::BrowserContext* context) const override {
    return nullptr;
  }

  void RegisterProfilePrefs(user_prefs::PrefRegistrySyncable* registry) override {
    registry->SetDefaultPrefValue(prefs::kPromptForDownload, base::Value(false));
  }
};

}

void RegisterDownloadPrefs() {
  PrefsFactory::GetInstance();
}

void ObserveDownloads(Profile* profile) {
  static const bool held = [] {
    ChromeDownloadManagerDelegate::SetCompletionHold(base::BindRepeating(&HoldCompletion));
    return true;
  }();
  (void)held;
  TheDownloads().Observe(profile);
}

void ActOnDownload(bc_id id, int action) {
  download::DownloadItem* item = Find(id);
  if (!item) {
    return;
  }
  switch (action) {
    case BC_DOWNLOAD_OPEN:
      if (!DownloadFileRemoved(*item)) {
        item->OpenDownload();
      }
      break;
    case BC_DOWNLOAD_SHOW:
      if (!DownloadFileRemoved(*item)) {
        item->ShowDownloadInShell();
      }
      break;
    case BC_DOWNLOAD_PAUSE:
      item->Pause();
      break;
    case BC_DOWNLOAD_RESUME:
      item->Resume(true);
      break;
    case BC_DOWNLOAD_CANCEL:
      item->Cancel(true);
      break;
    case BC_DOWNLOAD_REMOVE:
      item->Remove();
      break;
    case BC_DOWNLOAD_KEEP:
      if (item->IsInsecure()) {
        item->ValidateInsecureDownload();
      } else if (item->IsDangerous()) {
        item->ValidateDangerousDownload();
      }
      break;
  }
}

void ClearDownloads(bc_id profile, bool off_the_record) {
  for (download::DownloadItem* item : TheDownloads().Listed()) {
    Profile* of = ProfileOf(item);
    const bool session = of && of->IsOffTheRecord();
    if (session != off_the_record ||
        (off_the_record && ProfileId(DirOf(of->GetOriginalProfile())) != profile)) {
      continue;
    }
    if (item->GetState() != download::DownloadItem::IN_PROGRESS) {
      item->Remove();
    }
  }
}

void ForEachEndedDownload(
    base::FunctionRef<void(bc_id id, Profile* profile, base::Time ended)> each) {
  for (download::DownloadItem* item : TheDownloads().Listed()) {
    if (item->GetState() == download::DownloadItem::IN_PROGRESS) {
      continue;
    }
    Profile* profile = ProfileOf(item);
    const base::Time ended =
        item->GetEndTime().is_null() ? item->GetStartTime() : item->GetEndTime();
    each(IdOf(item), profile ? profile->GetOriginalProfile() : nullptr, ended);
  }
}

void AnswerAgentDownload(bc_id id, bool keep) {
  download::DownloadItem* item = TheDownloads().FindAny(id);
  if (!item) {
    return;
  }
  if (keep) {
    AllowAgentDownload(item);
  } else {
    RefuseAgentDownload(item);
  }
}

void FindDownloadIcon(bc_id id) {
  download::DownloadItem* item = Find(id);
  IconManager* icons = g_browser_process->icon_manager();
  if (!item || !icons) {
    return;
  }
  static base::NoDestructor<base::CancelableTaskTracker> tracker;
  icons->LoadIcon(item->GetTargetFilePath(), IconLoader::SMALL, 2,
                  base::BindOnce(&ReportIcon, id), tracker.get());
}

}
