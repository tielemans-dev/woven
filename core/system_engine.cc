#include "browser_core/system_engine.h"

#include <stdio.h>

#include <algorithm>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/barrier_callback.h"
#include "base/command_line.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/string_util.h"
#include "base/supports_user_data.h"
#include "base/task/bind_post_task.h"
#include "base/task/single_thread_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "base/uuid.h"
#include "base/values.h"
#include "browser_core/clear_both_engines.h"
#include "browser_core/favorites.h"
#include "browser_core/quit_stores_wait.h"
#include "browser_core/session.h"
#include "browser_core/site_controls.h"
#include "browser_core/space.h"
#include "browser_core/system_engine_cookies.h"
#include "browser_core/system_stores.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/browsing_data/chrome_browsing_data_remover_delegate.h"
#include "chrome/browser/browsing_data/chrome_browsing_data_remover_delegate_factory.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_keyed_service_factory.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/common/pref_names.h"
#include "components/keep_alive_registry/keep_alive_types.h"
#include "components/keep_alive_registry/scoped_keep_alive.h"
#include "components/keyed_service/core/keyed_service.h"
#include "components/pref_registry/pref_registry_syncable.h"
#include "components/prefs/pref_registry_simple.h"
#include "components/prefs/pref_service.h"
#include "components/prefs/scoped_user_pref_update.h"
#include "components/services/storage/public/mojom/local_storage_control.mojom.h"
#include "components/services/storage/public/mojom/storage_usage_info.mojom.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/browsing_data_remover.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/restore_type.h"
#include "content/public/browser/storage_partition.h"
#include "content/public/browser/web_contents.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "mojo/public/cpp/bindings/remote.h"
#include "net/cookies/canonical_cookie.h"
#include "net/cookies/cookie_access_result.h"
#include "net/cookies/cookie_options.h"
#include "services/network/public/mojom/cookie_manager.mojom.h"
#include "third_party/blink/public/common/storage_key/storage_key.h"
#include "third_party/blink/public/mojom/dom_storage/storage_area.mojom.h"
#include "url/origin.h"
#include "url/url_constants.h"

namespace browser_core::system_engine {

namespace {

class ClearService : public KeyedService {
 public:
  ClearService(Profile* profile, content::BrowsingDataRemoverDelegate* chrome)
      : profile_(profile),
        clear_(chrome,
               base::BindRepeating(&ClearService::ClearStore, base::Unretained(this)),
               base::BindRepeating(&ClearService::ClearChoices, base::Unretained(this))) {
    profile->GetBrowsingDataRemover()->SetEmbedderDelegate(&clear_);
  }

  void Shutdown() override {
    profile_->GetBrowsingDataRemover()->SetEmbedderDelegate(clear_.chrome());
  }

 private:
  void ClearStore(base::Time begin, bool everything, base::OnceClosure done) {
    if (!StoreUsed(profile_)) {
      std::move(done).Run();
      return;
    }
    platform::SystemPage::ClearSince(
        StoreOf(profile_), begin,
        everything ? platform::SiteData::kAll : platform::SiteData::kCookies, std::move(done));
  }

  void ClearChoices() {
    if (profile_->IsOffTheRecord()) {
      return;
    }
    Choices(*profile_->GetPrefs()).Clear();
  }

  const raw_ptr<Profile> profile_;
  ClearBothEngines clear_;
};

class Factory : public ProfileKeyedServiceFactory {
 public:
  static Factory* GetInstance() {
    static base::NoDestructor<Factory> instance;
    return instance.get();
  }

  Factory()
      : ProfileKeyedServiceFactory("BrowserCoreSystemEngine",
                                   ProfileSelections::Builder()
                                       .WithRegular(ProfileSelection::kOwnInstance)
                                       .WithGuest(ProfileSelection::kOwnInstance)
                                       .Build()) {
    DependsOn(ChromeBrowsingDataRemoverDelegateFactory::GetInstance());
  }

 private:
  std::unique_ptr<KeyedService> BuildServiceInstanceForBrowserContext(
      content::BrowserContext* context) const override {
    Profile* profile = Profile::FromBrowserContext(context);
    ChromeBrowsingDataRemoverDelegate* chrome =
        ChromeBrowsingDataRemoverDelegateFactory::GetForProfile(profile);
    return chrome ? std::make_unique<ClearService>(profile, chrome) : nullptr;
  }

  bool ServiceIsCreatedWithBrowserContext() const override { return true; }

  void RegisterProfilePrefs(user_prefs::PrefRegistrySyncable* registry) override {
    RegisterChoicePrefs(registry);
    registry->RegisterStringPref(kSystemStorePref, std::string());
  }
};

constexpr char kTestHostSwitch[] = "streaming-test-host";

std::string_view TestHost() {
  static const base::NoDestructor<std::string> test_host(
      base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII(kTestHostSwitch));
  return *test_host;
}

Choices ChoicesOf(Profile* profile) {
  return Choices(*profile->GetPrefs(), TestHost());
}

class PrivateStore : public base::SupportsUserData::Data {
 public:
  static constexpr char kKey[] = "browser_core_private_system_store";

  ~PrivateStore() override { platform::SystemPage::ReleaseStore(id); }

  const std::string id = base::Uuid::GenerateRandomV4().AsLowercaseString();
};

base::FilePath DataFolder() {
  ProfileManager* manager = g_browser_process->profile_manager();
  return manager ? manager->user_data_dir() : base::FilePath();
}

PrefService& LocalState() {
  return *g_browser_process->local_state();
}

void DeleteStoreOf(const std::string& id) {
  if (id.empty()) {
    return;
  }
  platform::SystemPage::DeleteStore(id, base::DoNothing());
  std::vector<std::string> given = GivenStores(LocalState());
  if (std::erase(given, id)) {
    SetGivenStores(LocalState(), given);
  }
}

void NameLoadedStores(ProfileManager& manager, std::set<std::string>& named) {
  for (Profile* profile : manager.GetLoadedProfiles()) {
    if (std::string id = profile->GetPrefs()->GetString(kSystemStorePref); !id.empty()) {
      named.insert(std::move(id));
    }
  }
}

struct OldStoresOnDisk {
  std::set<std::string> named;
  std::set<base::FilePath> present;
};

OldStoresOnDisk ReadOldStores(const base::FilePath& folder, int profiles_created) {
  OldStoresOnDisk disk{StoresNamedOnDisk(folder), {}};
  for (const base::FilePath& path : OldProfilePaths(folder, profiles_created)) {
    if (base::DirectoryExists(path)) {
      disk.present.insert(path);
    }
  }
  return disk;
}

void MarkOldStoresSwept() {
  LocalState().SetBoolean(kOldStoresSweptPref, true);
  LocalState().CommitPendingWrite();
}

bool Quitting() {
  return browser_shutdown::IsTryingToQuit() || browser_shutdown::HasShutdownStarted();
}

OldStores OldStoresStep() {
  PrefService& local_state = LocalState();
  const bool created = local_state.GetInitializationStatus() ==
                       PrefService::INITIALIZATION_STATUS_CREATED_NEW_PREF_STORE;
  return OldStoresFor(created, local_state.GetBoolean(kOldStoresSweptPref));
}

void OldStoresDeleted(std::vector<bool> deleted) {
  if (Quitting()) {
    return;
  }
  if (std::ranges::all_of(deleted, [](bool each) { return each; })) {
    MarkOldStoresSwept();
    fprintf(stderr, "browser: old system stores swept\n");
  }
}

void DeleteOldStores(const std::vector<std::string>& listed,
                     const base::FilePath& folder,
                     int profiles_created,
                     OldStoresOnDisk disk) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager || Quitting()) {
    return;
  }
  NameLoadedStores(*manager, disk.named);
  for (std::string& id : GivenStores(LocalState())) {
    disk.named.insert(std::move(id));
  }
  const std::vector<std::string> gone =
      OldStoresUnnamed(listed, folder, profiles_created, disk.named, disk.present);
  if (gone.empty()) {
    OldStoresDeleted({});
    return;
  }
  const auto deleted = base::BarrierCallback<bool>(gone.size(), base::BindOnce(&OldStoresDeleted));
  for (const std::string& id : gone) {
    platform::SystemPage::DeleteStore(id, deleted);
  }
}

void SweepOldStores() {
  if (OldStoresStep() != OldStores::kSweep) {
    return;
  }
  PrefService& local_state = LocalState();
  const base::FilePath folder = DataFolder();
  const int profiles_created = local_state.GetInteger(prefs::kProfilesNumCreated);
  platform::SystemPage::ListStores(base::BindOnce(
      [](const base::FilePath& in, int count, std::vector<std::string> listed) {
        base::ThreadPool::PostTaskAndReplyWithResult(
            FROM_HERE, {base::MayBlock(), base::TaskPriority::BEST_EFFORT},
            base::BindOnce(&ReadOldStores, in, count),
            base::BindOnce(&DeleteOldStores, std::move(listed), in, count));
      },
      folder, profiles_created));
}

void Sweep(std::set<std::string> named) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager || Quitting()) {
    return;
  }
  NameLoadedStores(*manager, named);
  const std::vector<std::string> given = GivenStores(LocalState());
  for (const std::string& id : StoresUnnamed(given, named)) {
    platform::SystemPage::DeleteStore(id, base::DoNothing());
  }
  if (std::set<std::string>(given.begin(), given.end()) != named) {
    SetGivenStores(LocalState(), {named.begin(), named.end()});
  }
  SweepOldStores();
}

std::vector<uint8_t> StorageBytes(const std::u16string& text) {
  const bool latin1 = std::ranges::all_of(text, [](char16_t c) { return c <= 0xff; });
  std::vector<uint8_t> bytes = {static_cast<uint8_t>(latin1 ? 1 : 0)};
  for (char16_t c : text) {
    bytes.push_back(static_cast<uint8_t>(c & 0xff));
    if (!latin1) {
      bytes.push_back(static_cast<uint8_t>(c >> 8));
    }
  }
  return bytes;
}

std::optional<std::u16string> StorageText(const std::vector<uint8_t>& bytes) {
  if (bytes.empty()) {
    return std::u16string();
  }
  std::u16string text;
  if (bytes[0] == 1) {
    for (size_t i = 1; i < bytes.size(); ++i) {
      text.push_back(bytes[i]);
    }
    return text;
  }
  if (bytes[0] != 0 || bytes.size() % 2 != 1) {
    return std::nullopt;
  }
  for (size_t i = 1; i + 1 < bytes.size(); i += 2) {
    text.push_back(static_cast<char16_t>(bytes[i] | bytes[i + 1] << 8));
  }
  return text;
}

bool OriginOfSite(const url::Origin& origin, const std::string& site) {
  return (origin.scheme() == url::kHttpScheme || origin.scheme() == url::kHttpsScheme) &&
         platform::HostOfSite(origin.host(), site);
}

size_t ItemsIn(const platform::StorageByOrigin& storage) {
  size_t items = 0;
  for (const auto& [origin, each] : storage) {
    items += each.size();
  }
  return items;
}

std::vector<net::CanonicalCookie> SiteCookies(const net::CookieList& all, const std::string& site) {
  std::vector<net::CanonicalCookie> of_site;
  for (const net::CanonicalCookie& cookie : all) {
    if (!cookie.IsPartitioned() && platform::HostOfSite(cookie.DomainWithoutDot(), site)) {
      of_site.push_back(cookie);
    }
  }
  return of_site;
}

class ChromiumReader {
 public:
  using Done =
      base::OnceCallback<void(std::vector<net::CanonicalCookie>, platform::StorageByOrigin)>;

  static void Run(Profile* profile, const std::string& site, const url::Origin& page, Done done) {
    new ChromiumReader(profile, site, page, std::move(done));
  }

 private:
  ChromiumReader(Profile* profile, const std::string& site, const url::Origin& page, Done done)
      : profile_(profile->GetWeakPtr()), site_(site), page_(page), done_(std::move(done)) {
    profile->GetDefaultStoragePartition()->GetCookieManagerForBrowserProcess()->GetAllCookies(
        mojo::WrapCallbackWithDefaultInvokeIfNotRun(
            base::BindOnce(&ChromiumReader::GotCookies, weak_factory_.GetWeakPtr()),
            net::CookieList()));
  }

  void GotCookies(const net::CookieList& all) {
    cookies_ = SiteCookies(all, site_);
    storage::mojom::LocalStorageControl* control = Control();
    if (!control) {
      Finish();
      return;
    }
    control->GetUsage(mojo::WrapCallbackWithDefaultInvokeIfNotRun(
        base::BindOnce(&ChromiumReader::GotOrigins, weak_factory_.GetWeakPtr()),
        std::vector<storage::mojom::StorageUsageInfoPtr>()));
  }

  void GotOrigins(std::vector<storage::mojom::StorageUsageInfoPtr> usage) {
    std::set<url::Origin> origins;
    if (OriginOfSite(page_, site_)) {
      origins.insert(page_);
    }
    for (const storage::mojom::StorageUsageInfoPtr& each : usage) {
      if (each->storage_key.IsFirstPartyContext() &&
          OriginOfSite(each->storage_key.origin(), site_)) {
        origins.insert(each->storage_key.origin());
      }
    }
    storage::mojom::LocalStorageControl* control = Control();
    if (origins.empty() || !control) {
      Finish();
      return;
    }
    pending_ = origins.size();
    areas_.reserve(origins.size());
    for (const url::Origin& origin : origins) {
      mojo::Remote<blink::mojom::StorageArea>& area = areas_.emplace_back();
      control->BindStorageArea(blink::StorageKey::CreateFirstParty(origin),
                               area.BindNewPipeAndPassReceiver());
      area->GetAll(mojo::NullRemote(),
                   mojo::WrapCallbackWithDefaultInvokeIfNotRun(
                       base::BindOnce(&ChromiumReader::GotItems, weak_factory_.GetWeakPtr(),
                                      origin),
                       std::vector<blink::mojom::KeyValuePtr>()));
    }
  }

  void GotItems(const url::Origin& origin, std::vector<blink::mojom::KeyValuePtr> data) {
    platform::StorageItems items;
    for (const blink::mojom::KeyValuePtr& each : data) {
      std::optional<std::u16string> key = StorageText(each->key);
      std::optional<std::u16string> value = StorageText(each->value);
      if (key && value) {
        items[*key] = *value;
      }
    }
    if (!items.empty()) {
      storage_[origin] = std::move(items);
    }
    if (--pending_ == 0) {
      Finish();
    }
  }

  storage::mojom::LocalStorageControl* Control() {
    return profile_ ? profile_->GetDefaultStoragePartition()->GetLocalStorageControl() : nullptr;
  }

  void Finish() {
    std::move(done_).Run(std::move(cookies_), std::move(storage_));
    delete this;
  }

  const base::WeakPtr<Profile> profile_;
  const std::string site_;
  const url::Origin page_;
  Done done_;
  std::vector<net::CanonicalCookie> cookies_;
  platform::StorageByOrigin storage_;
  std::vector<mojo::Remote<blink::mojom::StorageArea>> areas_;
  size_t pending_ = 0;
  base::WeakPtrFactory<ChromiumReader> weak_factory_{this};
};

class ChromiumWriter {
 public:
  using Done = base::OnceCallback<void(size_t cookies, size_t items)>;

  static void Run(content::StoragePartition* partition,
                  const std::vector<net::CanonicalCookie>& cookies,
                  const platform::StorageByOrigin& storage,
                  Done done) {
    (new ChromiumWriter(std::move(done)))->Write(partition, cookies, storage);
  }

 private:
  explicit ChromiumWriter(Done done) : done_(std::move(done)) {}

  void Write(content::StoragePartition* partition,
             const std::vector<net::CanonicalCookie>& cookies,
             const platform::StorageByOrigin& storage) {
    for (const net::CanonicalCookie& cookie : cookies) {
      ++pending_;
      const GURL source((cookie.SecureAttribute() ? "https://" : "http://") +
                        cookie.DomainWithoutDot() + cookie.Path());
      partition->GetCookieManagerForBrowserProcess()->SetCanonicalCookie(
          cookie, source, net::CookieOptions::MakeAllInclusive(),
          mojo::WrapCallbackWithDropHandler(
              base::BindOnce(&ChromiumWriter::CookieSet, weak_factory_.GetWeakPtr()),
              base::BindOnce(&ChromiumWriter::Wrote, weak_factory_.GetWeakPtr(),
                             true, false)));
    }
    storage::mojom::LocalStorageControl* control = partition->GetLocalStorageControl();
    for (const auto& [origin, items] : storage) {
      if (!control) {
        break;
      }
      mojo::Remote<blink::mojom::StorageArea>& area = areas_.emplace_back();
      control->BindStorageArea(blink::StorageKey::CreateFirstParty(origin),
                               area.BindNewPipeAndPassReceiver());
      for (const auto& [key, value] : items) {
        ++pending_;
        area->Put(StorageBytes(key), StorageBytes(value), std::nullopt,
                  nullptr,
                  mojo::WrapCallbackWithDefaultInvokeIfNotRun(
                      base::BindOnce(&ChromiumWriter::Wrote, weak_factory_.GetWeakPtr(),
                                     false),
                      false));
      }
    }
    if (pending_ == 0) {
      Finish();
    }
  }

  void CookieSet(net::CookieAccessResult result) {
    Wrote(true, result.status.IsInclude());
  }

  void Wrote(bool cookie, bool took) {
    if (took) {
      ++(cookie ? cookies_ : items_);
    }
    if (--pending_ == 0) {
      Finish();
    }
  }

  void Finish() {
    std::move(done_).Run(cookies_, items_);
    delete this;
  }

  Done done_;
  std::vector<mojo::Remote<blink::mojom::StorageArea>> areas_;
  size_t pending_ = 0;
  size_t cookies_ = 0;
  size_t items_ = 0;
  base::WeakPtrFactory<ChromiumWriter> weak_factory_{this};
};

void WriteToAgentPage(base::WeakPtr<Profile> profile,
                      const std::string& site,
                      base::OnceClosure done,
                      std::vector<net::CanonicalCookie> system,
                      const net::CookieList& all) {
  if (!profile) {
    std::move(done).Run();
    return;
  }
  const size_t read = system.size();
  const std::vector<net::CanonicalCookie> newer =
      Newer(std::move(system), Store::kSystem, SiteCookies(all, site));
  ChromiumWriter::Run(
      profile->GetDefaultStoragePartition(), newer, {},
      base::BindOnce(
          [](const std::string& site, size_t kept, base::OnceClosure done, size_t cookies, size_t) {
            fprintf(stderr,
                    "browser: copied %zu cookies for %s into an agent's page, %zu newer there "
                    "kept\n",
                    cookies, site.c_str(), kept);
            std::move(done).Run();
          },
          site, read - newer.size(), std::move(done)));
}

void CopyToAgentPage(Profile* profile, const std::string& site, base::OnceClosure done) {
  done = base::BindPostTaskToCurrentDefault(std::move(done));
  if (profile->IsOffTheRecord() || !StoreUsed(profile)) {
    std::move(done).Run();
    return;
  }
  platform::SystemPage::GetCookies(
      StoreOf(profile), site,
      base::BindOnce(
          [](base::WeakPtr<Profile> profile, const std::string& site, base::OnceClosure done,
             std::vector<net::CanonicalCookie> system) {
            if (!profile || system.empty()) {
              std::move(done).Run();
              return;
            }
            profile->GetDefaultStoragePartition()
                ->GetCookieManagerForBrowserProcess()
                ->GetAllCookies(mojo::WrapCallbackWithDefaultInvokeIfNotRun(
                    base::BindOnce(&WriteToAgentPage, profile, site, std::move(done),
                                   std::move(system)),
                    net::CookieList()));
          },
          profile->GetWeakPtr(), site, std::move(done)));
}

bool ShowsSite(Profile* profile, const std::string& site) {
  return std::ranges::any_of(Tab::Pages(), [&](content::WebContents* each) {
    platform::SystemPage* page = Tab::FromWebContents(each)->system_page();
    return each->GetBrowserContext() == profile && page && SiteOf(page->url()) == site;
  });
}

void SiteChanged(Profile* profile, const std::string& site) {
  for (content::WebContents* each : Tab::Pages()) {
    if (each->GetBrowserContext() == profile && SiteOf(Tab::PageUrl(each)) == site) {
      SiteControls::PageChanged(Tab::IdOf(each));
    }
  }
}

void HandBack(base::WeakPtr<Profile> profile,
              const std::string& site,
              const std::vector<bc_id>& tabs) {
  for (bc_id id : tabs) {
    content::WebContents* contents = Tab::FromId(id);
    Tab* tab = contents ? Tab::FromWebContents(contents) : nullptr;
    platform::SystemPage* page = tab ? tab->system_page() : nullptr;
    if (page && profile && SiteOf(page->url()) == site && !Remembered(profile.get(), page->url())) {
      tab->UseChromium(page->url());
    }
  }
}

void WriteToSystemEngine(const platform::SystemStore& store,
                         const std::string& site,
                         std::vector<net::CanonicalCookie> cookies,
                         size_t kept,
                         base::OnceCallback<void(platform::StorageByOrigin)> done,
                         platform::StorageByOrigin storage) {
  platform::SystemPage::SetCookies(
      store, cookies,
      base::BindOnce(
          [](const std::string& site, size_t kept,
             base::OnceCallback<void(platform::StorageByOrigin)> done,
             platform::StorageByOrigin storage, size_t copied) {
            fprintf(stderr,
                    "browser: copied %zu cookies and %zu storage items for %s into the system's "
                    "engine\n",
                    copied, ItemsIn(storage), site.c_str());
            if (kept) {
              fprintf(stderr, "browser: kept %zu newer cookies for %s in the system's engine\n",
                      kept, site.c_str());
            }
            std::move(done).Run(std::move(storage));
          },
          site, kept, std::move(done), std::move(storage)));
}

class Throttle : public content::NavigationThrottle {
 public:
  using content::NavigationThrottle::NavigationThrottle;

  ThrottleCheckResult WillStartRequest() override { return Check(); }
  ThrottleCheckResult WillRedirectRequest() override { return Check(); }
  const char* GetNameForLogging() override { return "BrowserCoreSystemEngineThrottle"; }

 private:
  ThrottleCheckResult Check() {
    content::NavigationHandle* navigation = navigation_handle();
    content::WebContents* contents = navigation->GetWebContents();
    if (!contents || !navigation->IsInPrimaryMainFrame()) {
      return PROCEED;
    }
    if (Tab* tab = Tab::FromWebContents(contents)) {
      return Decide(tab);
    }
    if (!Kept()) {
      return PROCEED;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Throttle::Placed, weak_factory_.GetWeakPtr()));
    return DEFER;
  }

  bool Kept() {
    content::NavigationHandle* navigation = navigation_handle();
    const GURL& url = navigation->GetURL();
    return !navigation->IsPost() && url.SchemeIsHTTPOrHTTPS() &&
           Remembered(Profile::FromBrowserContext(navigation->GetWebContents()->GetBrowserContext()),
                      url);
  }

  void Placed() {
    content::WebContents* contents = navigation_handle()->GetWebContents();
    Tab* tab = contents ? Tab::FromWebContents(contents) : nullptr;
    const ThrottleCheckResult result = tab ? Decide(tab) : PROCEED;
    if (result.action() == DEFER) {
      return;
    }
    if (result.action() == PROCEED) {
      Resume();
    } else {
      CancelDeferredNavigation(result);
    }
  }

  ThrottleCheckResult Decide(Tab* tab) {
    if (tab->system_page()) {
      return CANCEL_AND_IGNORE;
    }
    if (tab->waiting()) {
      return CANCEL_AND_IGNORE;
    }
    content::WebContents* contents = navigation_handle()->GetWebContents();
    if (!Kept() || Previewing(Tab::IdOf(contents))) {
      return PROCEED;
    }
    if (!Allowed(Tab::IdOf(contents))) {
      return ForAgent(contents);
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](base::WeakPtr<content::WebContents> contents, const GURL& url) {
                         if (Tab* tab = contents ? Tab::FromWebContents(contents.get()) : nullptr) {
                           tab->UseSystemEngine(url);
                         }
                       },
                       contents->GetWeakPtr(), navigation_handle()->GetURL()));
    return CANCEL_AND_IGNORE;
  }

  ThrottleCheckResult ForAgent(content::WebContents* contents) {
    const Space* space = Window::SpaceOf(contents);
    if (!space) {
      space = Space::Holding(Tab::IdOf(contents));
    }
    if (!space || !space->agent()) {
      return PROCEED;
    }
    content::NavigationHandle* navigation = navigation_handle();
    const std::string site = SiteOf(navigation->GetURL());
    const std::vector<GURL>& chain = navigation->GetRedirectChain();
    const Arrival arrival = {
        .browser_initiated = !navigation->IsRendererInitiated(),
        .history = navigation->IsHistory() ||
                   navigation->GetRestoreType() != content::RestoreType::kNotRestored,
        .started_at_site = !chain.empty() && SiteOf(chain.front()) == site,
        .at_site = site == copied_ ||
                   (!contents->WasDiscarded() && SiteOf(contents->GetLastCommittedURL()) == site),
    };
    if (!CopiesSession(arrival)) {
      return PROCEED;
    }
    copied_ = site;
    wait_.Start(base::BindOnce(&Throttle::GoOn, base::Unretained(this), site));
    CopyToAgentPage(Profile::FromBrowserContext(contents->GetBrowserContext()), site,
                    base::BindOnce(&Throttle::Copied, weak_factory_.GetWeakPtr()));
    return DEFER;
  }

  void Copied() { wait_.Answered(); }

  void GoOn(const std::string& site, bool answered) {
    if (!answered) {
      fprintf(stderr,
              "browser: no answer from the system's store for %s in %lld s, an agent's page goes "
              "on without the session\n",
              site.c_str(), static_cast<long long>(StoreWait::kWait.InSeconds()));
    }
    Resume();
  }

  std::string copied_;
  StoreWait wait_;
  base::WeakPtrFactory<Throttle> weak_factory_{this};
};

}

void RegisterProfilePrefs() {
  Factory::GetInstance();
}

bool Available() {
  return platform::SystemPage::Available();
}

bool On() {
  return UserSettings().system_engine;
}

void SetOn(bool on) {
  if (UserSettings().system_engine == on) {
    return;
  }
  UserSettings().system_engine = on;
  SettingsChanged();
  std::set<std::pair<content::BrowserContext*, std::string>> returned;
  for (content::WebContents* each : Tab::Pages()) {
    platform::SystemPage* page = Tab::FromWebContents(each)->system_page();
    if (!on && page && returned.emplace(each->GetBrowserContext(), SiteOf(page->url())).second) {
      ReturnToChromium(Profile::FromBrowserContext(each->GetBrowserContext()), page->url());
    }
    SiteControls::PageChanged(Tab::IdOf(each));
  }
}

bool Allowed(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  const Space* space = contents ? Window::SpaceOf(contents) : Space::Holding(tab);
  return Available() && On() && !(space && space->agent());
}

bool Previewing(bc_id tab) {
  const Tab* each = Tab::Get(tab);
  return each && each->opened_as_preview() && !Space::Holding(tab) && !Favorites::Has(tab);
}

bool Remembered(Profile* profile, const GURL& url) {
  return profile && Available() && On() && ChoicesOf(profile).Remembered(url);
}

void Remember(Profile* profile, const GURL& url) {
  if (profile) {
    ChoicesOf(profile).Remember(url);
  }
}

void Forget(Profile* profile, const GURL& url) {
  if (profile) {
    ChoicesOf(profile).Forget(url);
  }
}

bool NoteClosed(Profile* profile, const GURL& url) {
  return profile && ChoicesOf(profile).NoteClosed(url);
}

void CloseNote(Profile* profile, const GURL& url) {
  if (profile) {
    ChoicesOf(profile).CloseNote(url);
  }
}

bool KeptInChromium(Profile* profile, const GURL& url) {
  return profile && ChoicesOf(profile).KeptInChromium(url);
}

std::vector<std::string> Sites(Profile* profile) {
  return profile ? ChoicesOf(profile).Sites() : std::vector<std::string>();
}

std::vector<std::string> KeptSites(Profile* profile) {
  return profile ? ChoicesOf(profile).KeptSites() : std::vector<std::string>();
}

void UseSite(Profile* profile, const std::string& site, bool on) {
  if (!profile) {
    return;
  }
  const GURL url("https://" + site + "/");
  if (!ChoicesOf(profile).Offered(site) || !url.is_valid()) {
    return;
  }
  if (on) {
    Remember(profile, url);
  } else {
    Forget(profile, url);
    CloseNote(profile, url);
    if (ShowsSite(profile, SiteOf(url))) {
      ReturnToChromium(profile, url);
    }
  }
  SiteChanged(profile, SiteOf(url));
}

void ForgetChoices(Profile* profile, const GURL& url) {
  if (profile) {
    ChoicesOf(profile).ForgetChoices(url);
  }
}

platform::SystemStore StoreOf(Profile* profile) {
  if (profile->IsOffTheRecord()) {
    if (!profile->GetUserData(PrivateStore::kKey)) {
      profile->SetUserData(PrivateStore::kKey, std::make_unique<PrivateStore>());
    }
    return {static_cast<PrivateStore*>(profile->GetUserData(PrivateStore::kKey))->id, false};
  }
  PrefService* prefs = profile->GetPrefs();
  std::string id = prefs->GetString(kSystemStorePref);
  if (id.empty()) {
    id = base::Uuid::GenerateRandomV4().AsLowercaseString();
    prefs->SetString(kSystemStorePref, id);
    std::vector<std::string> given = GivenStores(LocalState());
    given.push_back(id);
    SetGivenStores(LocalState(), given);
  }
  return {id, true};
}

bool StoreUsed(Profile* profile) {
  return profile->IsOffTheRecord() ? profile->GetUserData(PrivateStore::kKey) != nullptr
                                   : !profile->GetPrefs()->GetString(kSystemStorePref).empty();
}

void CopyToSystemEngine(Profile* profile,
                        const GURL& url,
                        base::OnceCallback<void(platform::StorageByOrigin)> done) {
  const std::string site = SiteOf(url);
  ChromiumReader::Run(
      profile, site, url::Origin::Create(url),
      base::BindOnce(
          [](base::WeakPtr<Profile> profile, const platform::SystemStore& store,
             const std::string& site, base::OnceCallback<void(platform::StorageByOrigin)> done,
             std::vector<net::CanonicalCookie> cookies, platform::StorageByOrigin storage) {
            if (!profile) {
              return;
            }
            if (cookies.empty() || !StoreUsed(profile.get())) {
              WriteToSystemEngine(store, site, std::move(cookies), 0, std::move(done),
                                  std::move(storage));
              return;
            }
            platform::SystemPage::GetCookies(
                store, site,
                base::BindOnce(
                    [](const platform::SystemStore& store, const std::string& site,
                       std::vector<net::CanonicalCookie> cookies,
                       base::OnceCallback<void(platform::StorageByOrigin)> done,
                       platform::StorageByOrigin storage, std::vector<net::CanonicalCookie> held) {
                      const size_t read = cookies.size();
                      std::vector<net::CanonicalCookie> newer =
                          Newer(std::move(cookies), Store::kChromium, held);
                      const size_t kept = read - newer.size();
                      WriteToSystemEngine(store, site, std::move(newer), kept, std::move(done),
                                          std::move(storage));
                    },
                    store, site, std::move(cookies), std::move(done), std::move(storage)));
          },
          profile->GetWeakPtr(), StoreOf(profile), site, std::move(done)));
}

namespace {

// Reads `pages`' storage and the system's cookies for `site`, writes both into
// Chromium, then runs `done` while the profile is still alive.
void CopyBack(Profile* profile,
              const std::string& site,
              const std::vector<platform::SystemPage*>& pages,
              base::OnceClosure done) {
  using Read = std::pair<url::Origin, platform::StorageItems>;
  auto write = base::BindOnce(
      [](base::WeakPtr<Profile> profile, const std::string& site, base::OnceClosure done,
         std::vector<Read> reads, std::vector<net::CanonicalCookie> cookies) {
        if (!profile) {
          return;
        }
        platform::StorageByOrigin storage;
        for (auto& [origin, items] : reads) {
          if (OriginOfSite(origin, site)) {
            storage[origin].merge(items);
          }
        }
        ChromiumWriter::Run(
            profile->GetDefaultStoragePartition(), cookies, storage,
            base::BindOnce(
                [](base::WeakPtr<Profile> profile, const std::string& site,
                   base::OnceClosure done, size_t cookies, size_t items) {
                  fprintf(stderr,
                          "browser: copied %zu cookies and %zu storage items for %s back to "
                          "Chromium\n",
                          cookies, items, site.c_str());
                  if (profile) {
                    std::move(done).Run();
                  }
                },
                profile, site, std::move(done)));
      },
      profile->GetWeakPtr(), site, std::move(done));
  auto read_cookies = base::BindOnce(
      [](base::WeakPtr<Profile> profile, const std::string& site,
         base::OnceCallback<void(std::vector<Read>, std::vector<net::CanonicalCookie>)> write,
         std::vector<Read> reads) {
        if (!profile) {
          return;
        }
        if (!StoreUsed(profile.get())) {
          std::move(write).Run(std::move(reads), {});
          return;
        }
        platform::SystemPage::GetCookies(StoreOf(profile.get()), site,
                                         base::BindOnce(std::move(write), std::move(reads)));
      },
      profile->GetWeakPtr(), site, std::move(write));
  base::RepeatingCallback<void(Read)> read =
      base::BarrierCallback<Read>(pages.size(), std::move(read_cookies));
  for (platform::SystemPage* page : pages) {
    page->GetStorage(base::BindOnce(
        [](base::RepeatingCallback<void(Read)> read, url::Origin origin,
           platform::StorageItems items) { read.Run({std::move(origin), std::move(items)}); },
        read));
  }
}

}

void ReturnToChromium(Profile* profile, const GURL& url) {
  const std::string site = SiteOf(url);
  std::vector<bc_id> tabs;
  std::vector<platform::SystemPage*> pages;
  for (content::WebContents* each : Tab::Pages()) {
    platform::SystemPage* page = Tab::FromWebContents(each)->system_page();
    if (each->GetBrowserContext() == profile && page && SiteOf(page->url()) == site) {
      tabs.push_back(Tab::IdOf(each));
      pages.push_back(page);
    }
  }
  CopyBack(profile, site, pages,
           base::BindOnce(
               [](base::WeakPtr<Profile> profile, const std::string& site,
                  const std::vector<bc_id>& tabs) { HandBack(profile, site, tabs); },
               profile->GetWeakPtr(), site, std::move(tabs)));
}

void CopyPageBack(Profile* profile, platform::SystemPage& page, base::OnceClosure done) {
  CopyBack(profile, SiteOf(page.url()), {&page}, std::move(done));
}

void DeleteStore(const base::FilePath& path, base::OnceClosure then) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (Profile* loaded = manager ? manager->GetProfileByPath(path) : nullptr) {
    DeleteStoreOf(loaded->GetPrefs()->GetString(kSystemStorePref));
    std::move(then).Run();
    return;
  }
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      base::BindOnce(&StoreNamedOnDisk, path),
      base::BindOnce(
          [](base::OnceClosure then, const std::string& id) {
            DeleteStoreOf(id);
            std::move(then).Run();
          },
          std::move(then)));
}

void RegisterLocalStatePrefs(PrefRegistrySimple* registry) {
  RegisterGivenStores(registry);
  registry->RegisterBooleanPref(kOldStoresSweptPref, false);
}

void MarkNewDataFolder() {
  if (OldStoresStep() == OldStores::kMark) {
    MarkOldStoresSwept();
  }
}

void SweepStores() {
  if (!Available()) {
    return;
  }
  content::GetUIThreadTaskRunner({base::TaskPriority::BEST_EFFORT})
      ->PostTask(FROM_HERE, base::BindOnce([] {
                   const base::FilePath folder = DataFolder();
                   if (folder.empty() || Quitting()) {
                     return;
                   }
                   base::ThreadPool::PostTaskAndReplyWithResult(
                       FROM_HERE, {base::MayBlock(), base::TaskPriority::BEST_EFFORT},
                       base::BindOnce(&StoresNamedOnDisk, folder), base::BindOnce(&Sweep));
                 }));
}

void WriteStoresAtQuit() {
  auto held = std::make_unique<ScopedKeepAlive>(KeepAliveOrigin::APP_CONTROLLER,
                                                KeepAliveRestartOption::DISABLED);
  WaitForStores(base::BindOnce(&platform::SystemPage::WriteStores),
                base::BindOnce(
                    [](std::unique_ptr<ScopedKeepAlive>, std::optional<std::string> line) {
                      if (line) {
                        fprintf(stderr, "browser: quit: %s\n", line->c_str());
                      }
                    },
                    std::move(held)));
}

void CreateThrottlesForNavigation(content::NavigationThrottleRegistry& registry) {
  if (Available() && registry.GetNavigationHandle().IsInPrimaryMainFrame()) {
    registry.AddThrottle(std::make_unique<Throttle>(registry));
  }
}

}
