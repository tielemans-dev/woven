#include "browser_core/widevine.h"

#include "browser_core/public/browser_core.h"
#include "build/build_config.h"
#include "third_party/widevine/cdm/buildflags.h"

#if BUILDFLAG(IS_LINUX) && BUILDFLAG(ENABLE_WIDEVINE_CDM_COMPONENT)
#define BROWSER_CORE_OFFERS_WIDEVINE 1
#endif

#if defined(BROWSER_CORE_OFFERS_WIDEVINE)
#include <algorithm>

#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/scoped_observation.h"
#include "base/task/thread_pool.h"
#include "base/version.h"
#include "browser_core/host.h"
#include "browser_core/session.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/component_updater/widevine_cdm_component_installer.h"
#include "chrome/common/chrome_paths.h"
#include "chrome/common/media/cdm_registration.h"
#include "components/component_updater/component_updater_service.h"
#include "components/update_client/crx_update_item.h"
#include "components/update_client/update_client_errors.h"
#endif

namespace browser_core::widevine {

#if defined(BROWSER_CORE_OFFERS_WIDEVINE)

namespace {

constexpr char kComponentId[] = "oimompecagnajdejgnnjijobebaeigek";

component_updater::ComponentUpdateService* Updater() {
  return g_browser_process ? g_browser_process->component_updater() : nullptr;
}

}

class Downloader : public component_updater::ServiceObserver {
 public:
  static Downloader& Get() {
    static base::NoDestructor<Downloader> downloader;
    return *downloader;
  }

  void Start() {
    if (component_updater::ComponentUpdateService* updater = Updater()) {
      observation_.Observe(updater);
    }
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
        base::BindOnce([] { return !GetSoftwareSecureWidevine().empty(); }),
        base::BindOnce(&Downloader::Read, weak_factory_.GetWeakPtr()));
  }

  void Stop() { observation_.Reset(); }

  int state() const { return state_; }
  bool loaded() const { return loaded_; }

  void Begin() {
    if (state_ != BC_WIDEVINE_ABSENT && state_ != BC_WIDEVINE_FAILED) {
      return;
    }
    component_updater::ComponentUpdateService* updater = Updater();
    if (!updater) {
      return Set(BC_WIDEVINE_FAILED);
    }
    UserSettings().widevine = true;
    SettingsChanged();
    Set(BC_WIDEVINE_DOWNLOADING);
    if (std::ranges::contains(updater->GetComponentIDs(), kComponentId)) {
      Update();
    } else {
      component_updater::RegisterWidevineCdmComponent(
          updater, base::BindOnce(&Downloader::Update, weak_factory_.GetWeakPtr()));
    }
  }

  void Remove() {
    UserSettings().widevine = false;
    SettingsChanged();
    if (component_updater::ComponentUpdateService* updater = Updater()) {
      updater->UnregisterComponent(kComponentId);
    }
    base::FilePath dir;
    if (base::PathService::Get(chrome::DIR_COMPONENT_UPDATED_WIDEVINE_CDM, &dir)) {
      base::ThreadPool::PostTask(
          FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
          base::BindOnce(base::IgnoreResult(&base::DeletePathRecursively), dir));
    }
    Set(BC_WIDEVINE_ABSENT);
  }

 private:
  friend class base::NoDestructor<Downloader>;

  Downloader() = default;
  ~Downloader() override = default;

  void Read(bool loaded) {
    loaded_ = loaded;
    if (loaded && state_ == BC_WIDEVINE_ABSENT) {
      Set(BC_WIDEVINE_READY);
    }
  }

  void Update() {
    component_updater::ComponentUpdateService* updater = Updater();
    if (!updater) {
      return Set(BC_WIDEVINE_FAILED);
    }
    updater->GetOnDemandUpdater().OnDemandUpdate(
        kComponentId, component_updater::OnDemandUpdater::Priority::FOREGROUND,
        base::BindOnce(&Downloader::Updated, weak_factory_.GetWeakPtr()));
  }

  void Updated(update_client::Error) {
    if (state_ == BC_WIDEVINE_DOWNLOADING) {
      Set(BC_WIDEVINE_FAILED);
    }
  }

  void OnEvent(const update_client::CrxUpdateItem& item) override {
    if (item.id != kComponentId) {
      return;
    }
    switch (item.state) {
      case update_client::ComponentState::kUpdated:
        return Set(loaded_ ? BC_WIDEVINE_READY : BC_WIDEVINE_RESTART);
      case update_client::ComponentState::kUpToDate:
        if (state_ == BC_WIDEVINE_DOWNLOADING) {
          const bool installed = item.component &&
                                 item.component->version.IsValid() &&
                                 item.component->version > base::Version("0.0.0.0");
          Set(!installed ? BC_WIDEVINE_FAILED
                         : (loaded_ ? BC_WIDEVINE_READY : BC_WIDEVINE_RESTART));
        }
        return;
      case update_client::ComponentState::kUpdateError:
        if (state_ == BC_WIDEVINE_DOWNLOADING) {
          Set(BC_WIDEVINE_FAILED);
        }
        return;
      default:
        return;
    }
  }

  void Set(int state) {
    if (state == state_) {
      return;
    }
    state_ = state;
    if (Host().widevine_changed) {
      Host().widevine_changed(Host().context, state);
    }
  }

  int state_ = BC_WIDEVINE_ABSENT;
  bool loaded_ = false;
  base::ScopedObservation<component_updater::ComponentUpdateService,
                          component_updater::ServiceObserver>
      observation_{this};
  base::WeakPtrFactory<Downloader> weak_factory_{this};
};

void Start() {
  Downloader::Get().Start();
}

void Stop() {
  Downloader::Get().Stop();
}

bool MayUpdate(const std::string& component) {
  return component == kComponentId && UserSettings().widevine;
}

int State() {
  return Downloader::Get().state();
}

bool Loaded() {
  return Downloader::Get().loaded();
}

void Download() {
  Downloader::Get().Begin();
}

void Remove() {
  Downloader::Get().Remove();
}

#else

void Start() {}

void Stop() {}

bool MayUpdate(const std::string&) {
  return false;
}

int State() {
  return BC_WIDEVINE_NONE;
}

bool Loaded() {
  return false;
}

void Download() {}

void Remove() {}

#endif

}
