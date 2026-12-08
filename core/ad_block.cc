#include "browser_core/ad_block.h"

#include <algorithm>
#include <cstdio>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

#include "base/base_paths.h"
#include "base/command_line.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/location.h"
#include "base/logging.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/scoped_observation.h"
#include "base/strings/string_split.h"
#include "base/strings/string_util.h"
#include "base/task/single_thread_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "browser_core/ad_block_carry.h"
#include "browser_core/ad_block_list_check.h"
#include "browser_core/ad_block_off_sites.h"
#include "browser_core/extensions.h"
#include "browser_core/hooks.h"
#include "browser_core/native_ad_block.h"
#include "browser_core/native_ad_block_lists.h"
#include "browser_core/session.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/policy/chrome_browser_policy_connector.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_keyed_service_factory.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "components/keyed_service/core/keyed_service.h"
#include "components/policy/core/common/configuration_policy_provider.h"
#include "components/policy/core/common/policy_bundle.h"
#include "components/policy/core/common/policy_map.h"
#include "components/policy/core/common/policy_namespace.h"
#include "components/policy/core/common/policy_service.h"
#include "components/policy/core/common/policy_types.h"
#include "components/pref_registry/pref_registry_syncable.h"
#include "components/prefs/pref_service.h"
#include "components/sessions/content/session_tab_helper.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/reload_type.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/api/web_request/web_request_api_helpers.h"
#include "extensions/browser/disable_reason.h"
#include "extensions/browser/event_listener_map.h"
#include "extensions/browser/event_router.h"
#include "extensions/browser/extension_action.h"
#include "extensions/browser/extension_action_manager.h"
#include "extensions/browser/extension_prefs.h"
#include "extensions/browser/extension_registrar.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/extension_registry_observer.h"
#include "extensions/browser/extension_util.h"
#include "extensions/browser/permissions/permissions_updater.h"
#include "extensions/browser/unpacked_installer.h"
#include "extensions/common/constants.h"
#include "extensions/common/extension.h"
#include "extensions/common/permissions/permissions_data.h"
#include "extensions/common/url_pattern.h"
#include "extensions/common/url_pattern_set.h"
#include "net/base/isolation_info.h"
#include "net/base/registry_controlled_domains/registry_controlled_domain.h"
#include "services/network/public/cpp/shared_url_loader_factory.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "url/url_constants.h"

namespace browser_core {

namespace {

constexpr char kId[] = "oghkpboejbohceocapipmnjifoklonij";

constexpr char kFilterListsSource[] = "";

constexpr char kUpdatePeriodHours[] = "168";
constexpr base::TimeDelta kFirstUpdate = base::Seconds(37);
constexpr base::TimeDelta kFirstUpdateOfStaleLists = base::Seconds(2);

constexpr base::TimeDelta kUpdateAfter = base::Days(5);

constexpr char kOldOffSitesPref[] = "browser_core_off_sites";

constexpr char kFiltersSwitch[] = "ad-block-filters";

constexpr char kListsSwitch[] = "ad-block-lists";

constexpr int kSchemes = URLPattern::SCHEME_HTTP | URLPattern::SCHEME_HTTPS;

constexpr char kReadyEvent[] = "runtime.onRestartRequired";

constexpr base::TimeDelta kLongestHold = base::Seconds(10);

constexpr const char* kGroups[] = {"default",      "ads",        "privacy", "malware",
                                   "multipurpose", "annoyances", "regions"};

int GroupRank(const std::string& group) {
  for (size_t i = 0; i < std::size(kGroups); ++i) {
    if (group == kGroups[i]) {
      return static_cast<int>(i);
    }
  }
  return -1;
}

struct Listed {
  std::string key;
  std::string group;
  std::string title;
  bool on = false;
  base::FilePath file;
  std::vector<GURL> addresses;
  base::TimeDelta update_after;
};

std::vector<Listed>& Lists() {
  static base::NoDestructor<std::vector<Listed>> lists;
  return *lists;
}

base::FilePath LocalCopy(const base::FilePath& folder, const base::DictValue& entry) {
  std::vector<std::string> addresses;
  if (const std::string* one = entry.FindString("contentURL")) {
    addresses.push_back(*one);
  } else if (const base::ListValue* several = entry.FindList("contentURL")) {
    for (const base::Value& address : *several) {
      if (address.is_string()) {
        addresses.push_back(address.GetString());
      }
    }
  }
  for (const std::string& address : addresses) {
    if (address.find("://") != std::string::npos) {
      continue;
    }
    const base::FilePath file = folder.AppendASCII(address);
    if (base::PathExists(file)) {
      return file;
    }
  }
  return base::FilePath();
}

std::vector<GURL> Addresses(const base::DictValue& entry) {
  std::vector<GURL> addresses;
  for (const char* field : {"cdnURLs", "contentURL"}) {
    std::vector<std::string> strings;
    if (const std::string* one = entry.FindString(field)) {
      strings.push_back(*one);
    } else if (const base::ListValue* several = entry.FindList(field)) {
      for (const base::Value& address : *several) {
        if (address.is_string()) {
          strings.push_back(address.GetString());
        }
      }
    }
    for (const std::string& address : strings) {
      if (const GURL url(address); url.SchemeIs(url::kHttpsScheme)) {
        addresses.push_back(url);
      }
    }
  }
  return addresses;
}

std::vector<Listed> ReadLists(const base::FilePath& path) {
  std::vector<Listed> lists;
  std::string json;
  if (!base::ReadFileToString(path, &json)) {
    LOG(ERROR) << "uBlock Origin's lists couldn't be read from " << path;
    return lists;
  }
  std::optional<base::DictValue> assets = base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
  if (!assets) {
    return lists;
  }
  for (const auto [key, value] : *assets) {
    const base::DictValue* entry = value.GetIfDict();
    const std::string* content = entry ? entry->FindString("content") : nullptr;
    const std::string* group = entry ? entry->FindString("group") : nullptr;
    const std::string* title = entry ? entry->FindString("title") : nullptr;
    if (content && *content == "filters" && group && GroupRank(*group) >= 0 && title) {
      base::FilePath file = DownloadedAdBlockList(key);
      if (!base::PathExists(file)) {
        file = LocalCopy(path.DirName().DirName(), *entry);
      }
      const std::optional<double> days = entry->FindDouble("updateAfter");
      lists.push_back({key, *group, *title, !entry->FindBool("off").value_or(false),
                       std::move(file), Addresses(*entry),
                       days && *days > 0 ? base::Days(*days) : kUpdateAfter});
    }
  }
  std::ranges::sort(lists, {}, [](const Listed& list) {
    return std::tuple(GroupRank(list.group), base::ToLowerASCII(list.title));
  });
  return lists;
}

const base::DictValue* AdminOverwrite() {
  if (!g_browser_process || !g_browser_process->browser_policy_connector()) {
    return nullptr;
  }
  const base::Value* overwrite =
      g_browser_process->browser_policy_connector()
          ->GetPolicyService()
          ->GetPolicies(policy::PolicyNamespace(policy::POLICY_DOMAIN_EXTENSIONS, kId))
          .GetValue("toOverwrite", base::Value::Type::DICT);
  return overwrite ? overwrite->GetIfDict() : nullptr;
}

const base::ListValue* AdminLists() {
  const base::DictValue* overwrite = AdminOverwrite();
  const base::ListValue* lists = overwrite ? overwrite->FindList("filterLists") : nullptr;
  return lists && !lists->empty() ? lists : nullptr;
}

const base::ListValue* AdminFilters() {
  const base::DictValue* overwrite = AdminOverwrite();
  return overwrite ? overwrite->FindList("filters") : nullptr;
}

bool UserOn(const Listed& list) {
  const std::map<std::string, bool>& chosen = UserSettings().ad_block_lists;
  const auto it = chosen.find(list.key);
  return it == chosen.end()
             ? AdBlockListOnByDefault(list.key, list.on, UserSettings().cookie_notices_hidden)
             : it->second;
}

std::optional<std::string> UserFilters() {
  if (UserSettings().ad_block_filters) {
    return UserSettings().ad_block_filters;
  }
  const base::CommandLine& command_line = *base::CommandLine::ForCurrentProcess();
  if (!command_line.HasSwitch(kFiltersSwitch)) {
    return std::nullopt;
  }
  return base::JoinString(base::SplitString(command_line.GetSwitchValueASCII(kFiltersSwitch), "\n",
                                            base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY),
                          "\n");
}

void CarryFiltersOver() {
  static bool tried = false;
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!NativeAdBlock() || UserFilters() || AdminFilters() || !manager || tried) {
    return;
  }
  for (Profile* profile : manager->GetLoadedProfiles()) {
    if (!profile->IsRegularProfile()) {
      continue;
    }
    tried = true;
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
        base::BindOnce(&ad_block_carry::OldFilters,
                       profile->GetPath()
                           .Append(extensions::kLocalExtensionSettingsDirectoryName)
                           .AppendASCII(kId)),
        base::BindOnce([](std::optional<std::string> filters) {
          if (!filters || UserFilters() || AdminFilters()) {
            return;
          }
          if (filters->empty()) {
            UserSettings().ad_block_filters = std::string();
            SettingsChanged();
          } else {
            SetAdBlockFilters(*filters);
          }
        }));
    return;
  }
}

policy::PolicyBundle Settings() {
  policy::PolicyMap map;
  const auto set = [&map](const char* name, base::Value value) {
    map.Set(name, policy::POLICY_LEVEL_MANDATORY, policy::POLICY_SCOPE_MACHINE,
            policy::POLICY_SOURCE_ENTERPRISE_DEFAULT, std::move(value), nullptr);
  };
  set("advancedSettings",
      base::Value(base::ListValue().Append(
          base::ListValue().Append("autoUpdatePeriod").Append(kUpdatePeriodHours))));
  const base::CommandLine& command_line = *base::CommandLine::ForCurrentProcess();
  const std::string lists = command_line.HasSwitch(kListsSwitch)
                                ? command_line.GetSwitchValueASCII(kListsSwitch)
                                : kFilterListsSource;
  set("adminSettings",
      base::Value(base::WriteJson(base::DictValue().Set("assetsBootstrapLocation", lists))
                      .value_or(std::string())));
  base::DictValue ilo;
  if (!Lists().empty()) {
    base::ListValue on;
    base::ListValue off;
    on.Append("user-filters");
    for (const Listed& list : Lists()) {
      (UserOn(list) ? on : off).Append(list.key);
    }
    ilo.Set("on", std::move(on));
    ilo.Set("off", std::move(off));
  }
  if (std::optional<std::string> filters = UserFilters()) {
    ilo.Set("filters", *filters);
  }
  set("ilo", base::Value(std::move(ilo)));
  policy::PolicyBundle bundle;
  bundle.Get(policy::PolicyNamespace(policy::POLICY_DOMAIN_EXTENSIONS, kId)) = std::move(map);
  return bundle;
}

class Policy : public policy::ConfigurationPolicyProvider {
 public:
  Policy() { UpdatePolicy(Settings()); }

  void Update() { UpdatePolicy(Settings()); }

  void RefreshPolicies(policy::PolicyFetchReason reason) override { Update(); }
};

Policy* ThePolicy() {
  static base::NoDestructor<Policy> policy;
  return policy.get();
}

policy::ConfigurationPolicyProvider* PolicyProvider() {
  return ThePolicy();
}

void Apply() {
  ThePolicy()->Update();
  base::FilePath resources;
  if (!NativeAdBlock() || Lists().empty() ||
      !base::PathService::Get(base::DIR_ASSETS, &resources)) {
    return;
  }
  std::vector<base::FilePath> files;
  for (const AdBlockList& list : AdBlockLists()) {
    const auto listed = std::ranges::find(Lists(), list.key, &Listed::key);
    if (list.on && listed != Lists().end() && !listed->file.empty()) {
      files.push_back(listed->file);
    }
  }
  UseNativeAdBlock(resources.Append(FILE_PATH_LITERAL("ublock")), files, AdBlockFilters());
}

std::vector<NativeAdBlockList> ListsToKeepCurrent() {
  std::vector<NativeAdBlockList> lists;
  for (const AdBlockList& list : AdBlockLists()) {
    const auto listed = std::ranges::find(Lists(), list.key, &Listed::key);
    if (list.on && listed != Lists().end() && !listed->addresses.empty()) {
      lists.push_back({listed->key, listed->addresses, listed->update_after, listed->file});
    }
  }
  return lists;
}

base::TimeTicks& LastLook() {
  static base::TimeTicks last;
  return last;
}

void UpdateLists() {
  static bool updating = false;
  LastLook() = base::TimeTicks::Now();
  if (!NativeAdBlock() || !UserSettings().ad_blocking || updating) {
    return;
  }
  updating = true;
  UpdateNativeAdBlockLists(ListsToKeepCurrent(), g_browser_process->shared_url_loader_factory(),
                           base::BindOnce([](std::vector<std::string> keys) {
                             updating = false;
                             for (const std::string& key : keys) {
                               const auto listed = std::ranges::find(Lists(), key, &Listed::key);
                               if (listed != Lists().end()) {
                                 listed->file = DownloadedAdBlockList(key);
                               }
                             }
                             if (!keys.empty()) {
                               Apply();
                             }
                           }));
}

void KeepListsCurrent() {
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      base::BindOnce(&AnyNativeAdBlockListLongOutOfDate, ListsToKeepCurrent()),
      base::BindOnce([](bool long_out_of_date) {
        static base::NoDestructor<base::OneShotTimer> first;
        first->Start(FROM_HERE, long_out_of_date ? kFirstUpdateOfStaleLists : kFirstUpdate,
                     base::BindOnce(&UpdateLists));
      }));
}

void ReadListsOnce() {
  static bool read = false;
  base::FilePath resources;
  if (std::exchange(read, true) || !base::PathService::Get(base::DIR_ASSETS, &resources)) {
    return;
  }
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      base::BindOnce(&ReadLists, resources.Append(FILE_PATH_LITERAL("ublock"))
                                     .Append(FILE_PATH_LITERAL("assets"))
                                     .Append(FILE_PATH_LITERAL("assets.json"))),
      base::BindOnce([](std::vector<Listed> lists) {
        Lists() = std::move(lists);
        Apply();
        if (NativeAdBlock()) {
          KeepListsCurrent();
        }
      }));
}

std::string PatternFor(const GURL& url) {
  const std::string domain = net::registry_controlled_domains::GetDomainAndRegistry(
      url, net::registry_controlled_domains::INCLUDE_PRIVATE_REGISTRIES);
  return domain.empty() ? "*://" + std::string(url.host()) + "/*" : "*://*." + domain + "/*";
}

class PrefsFactory : public ProfileKeyedServiceFactory {
 public:
  static PrefsFactory* GetInstance() {
    static base::NoDestructor<PrefsFactory> instance;
    return instance.get();
  }

  PrefsFactory() : ProfileKeyedServiceFactory("BrowserCoreAdBlock") {}

 private:
  std::unique_ptr<KeyedService> BuildServiceInstanceForBrowserContext(
      content::BrowserContext* context) const override {
    return nullptr;
  }

  void RegisterProfilePrefs(user_prefs::PrefRegistrySyncable* registry) override {
    RegisterAdBlockOffSitesPrefs(registry);
  }
};

PrefService* OffSitePrefs(Profile* profile) {
  PrefService* prefs = profile->GetOriginalProfile()->GetPrefs();
  if (!prefs->GetBoolean(kAdBlockOffSitesCarriedPref)) {
    const extensions::ExtensionPrefs* old =
        extensions::ExtensionPrefs::Get(profile->GetOriginalProfile());
    CarryOverAdBlockOffSites(prefs, old ? old->ReadPrefAsList(kId, kOldOffSitesPref) : nullptr);
  }
  return prefs;
}

const base::ListValue& OffSiteList(Profile* profile) {
  return OffSitePrefs(profile)->GetList(kAdBlockOffSitesPref);
}

std::vector<URLPattern> OffSitePatterns(Profile* profile) {
  std::vector<URLPattern> patterns;
  for (const base::Value& site : OffSiteList(profile)) {
    URLPattern pattern(kSchemes);
    if (site.is_string() && pattern.Parse(site.GetString()) == URLPattern::ParseResult::kSuccess) {
      patterns.push_back(std::move(pattern));
    }
  }
  return patterns;
}

extensions::URLPatternSet OffSites(Profile* profile) {
  extensions::URLPatternSet sites;
  for (const URLPattern& pattern : OffSitePatterns(profile)) {
    sites.AddPattern(pattern);
  }
  return sites;
}

void ApplyOffSites(Profile* profile, const extensions::Extension& extension) {
  extensions::URLPatternSet sites = OffSites(profile);
  extensions::PermissionsUpdater updater(profile);
  if (sites.is_empty()) {
    if (!extension.permissions_data()->UsesDefaultPolicyHostRestrictions()) {
      updater.SetUsesDefaultHostRestrictions(&extension);
    }
    return;
  }
  const int context = extensions::util::GetBrowserContextId(profile);
  sites.AddPatterns(extensions::PermissionsData::GetDefaultPolicyBlockedHosts(context));
  updater.SetPolicyHostRestrictions(
      &extension, sites, extensions::PermissionsData::GetDefaultPolicyAllowedHosts(context));
}

void KeepOffSites(Profile* profile, base::ListValue sites) {
  OffSitePrefs(profile)->SetList(kAdBlockOffSitesPref, std::move(sites));
  if (const extensions::Extension* extension =
          extensions::ExtensionRegistry::Get(profile)->enabled_extensions().GetByID(kId)) {
    ApplyOffSites(profile, *extension);
  }
  extension_web_request_api_helpers::ClearCacheOnNavigation();
}

bool Ready(content::BrowserContext* context) {
  for (const auto& listener :
       extensions::EventRouter::Get(context)->listeners().GetEventListenersByName(kReadyEvent)) {
    if (listener->extension_id() == kId && listener->browser_context() == context) {
      return true;
    }
  }
  return false;
}

class Hold : public content::NavigationThrottle {
 public:
  using content::NavigationThrottle::NavigationThrottle;

  static void ReleaseReady() {
    std::vector<base::WeakPtr<Hold>> holds;
    holds.swap(Held());
    for (const base::WeakPtr<Hold>& hold : holds) {
      if (!hold) {
        continue;
      }
      if (Ready(hold->Context())) {
        hold->Release();
      } else {
        Held().push_back(hold);
      }
    }
  }

  ThrottleCheckResult WillStartRequest() override {
    if (Ready(Context())) {
      return PROCEED;
    }
    held_ = base::TimeTicks::Now();
    Held().push_back(weak_factory_.GetWeakPtr());
    timer_.Start(FROM_HERE, kLongestHold, this, &Hold::Release);
    return DEFER;
  }
  const char* GetNameForLogging() override { return "browser_core::AdBlockHold"; }

 private:
  static std::vector<base::WeakPtr<Hold>>& Held() {
    static base::NoDestructor<std::vector<base::WeakPtr<Hold>>> held;
    return *held;
  }

  content::BrowserContext* Context() {
    return navigation_handle()->GetWebContents()->GetBrowserContext();
  }

  void Release() {
    timer_.Stop();
    weak_factory_.InvalidateWeakPtrs();
    fprintf(stderr, "browser: ad blocking held a page %d ms, %s\n",
            static_cast<int>((base::TimeTicks::Now() - held_).InMilliseconds()),
            Ready(Context()) ? "ready" : "not ready");
    Resume();
  }

  base::TimeTicks held_;
  base::OneShotTimer timer_;
  base::WeakPtrFactory<Hold> weak_factory_{this};
};

void Load(Profile* profile) {
  base::FilePath resources;
  if (!base::PathService::Get(base::DIR_ASSETS, &resources)) {
    return;
  }
  scoped_refptr<extensions::UnpackedInstaller> installer =
      extensions::UnpackedInstaller::Create(profile);
  installer->set_be_noisy_on_failure(false);
  installer->set_allow_incognito_access(true);
  std::string id;
  if (installer->LoadFromCommandLine(resources.Append(FILE_PATH_LITERAL("ublock")), &id,
                                     false) &&
      id != kId) {
    LOG(ERROR) << "uBlock Origin loaded as " << id << ", not " << kId
               << ": its manifest lacks app/ublock.ini's key";
  }
}

class Follower : public extensions::ExtensionRegistryObserver,
                 public extensions::EventRouter::Observer {
 public:
  explicit Follower(Profile* profile)
      : profile_(profile), event_router_(extensions::EventRouter::Get(profile)) {
    observation_.Observe(extensions::ExtensionRegistry::Get(profile));
    event_router_->RegisterObserver(this, kReadyEvent);
  }
  ~Follower() override { event_router_->UnregisterObserver(this); }

  void OnListenerAdded(const extensions::EventListenerInfo& details) override {
    if (details.extension_id == kId) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(&Hold::ReleaseReady));
    }
  }

  void OnExtensionLoaded(content::BrowserContext* browser_context,
                         const extensions::Extension* extension) override {
    if (extension->id() != kId) {
      return;
    }
    ApplyOffSites(profile_, *extension);
    if (!UserSettings().ad_blocking) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(&ApplyAdBlocking));
    }
  }
  void OnExtensionInstalled(content::BrowserContext* browser_context,
                            const extensions::Extension* extension,
                            bool is_update) override {
    if (extension->id() != kId) {
      return;
    }
    if (extension->location() != extensions::mojom::ManifestLocation::kCommandLine) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(&Follower::LoadAgain, weak_factory_.GetWeakPtr()));
    } else {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE, base::BindOnce(&ApplyAdBlocking));
    }
  }
  void OnShutdown(extensions::ExtensionRegistry* registry) override;

 private:
  void LoadAgain() { Load(profile_); }

  const raw_ptr<Profile> profile_;
  const raw_ptr<extensions::EventRouter> event_router_;
  base::ScopedObservation<extensions::ExtensionRegistry, extensions::ExtensionRegistryObserver>
      observation_{this};
  base::WeakPtrFactory<Follower> weak_factory_{this};
};

std::map<Profile*, std::unique_ptr<Follower>>& Followers() {
  static base::NoDestructor<std::map<Profile*, std::unique_ptr<Follower>>> followers;
  return *followers;
}

void Follower::OnShutdown(extensions::ExtensionRegistry* registry) {
  Followers().erase(profile_);
}

void LoadInto(Profile* profile) {
  if (profile->IsOffTheRecord()) {
    return;
  }
  const bool uses_ublock = !NativeAdBlock();
  const bool held = uses_ublock && SafeStart();
  if (uses_ublock && !held) {
    Followers()[profile] = std::make_unique<Follower>(profile);
    Load(profile);
  }
  ReadListsOnce();
  HoldExtensionsForSafeStart(profile, held ? 1 : 0);
}

}

void RegisterAdBlockPrefs() {
  PrefsFactory::GetInstance();
}

void SetUpAdBlock() {
  g_browser_core_load_bundled_extensions = &LoadInto;
  g_browser_core_policy_provider = &PolicyProvider;
}

bool IsAdBlocker(const std::string& id) {
  return id == kId;
}

void AddAdBlockHold(content::NavigationThrottleRegistry& registry) {
  content::NavigationHandle& navigation = registry.GetNavigationHandle();
  const GURL& url = navigation.GetURL();
  if (NativeAdBlock()) {
    if (!UserSettings().ad_blocking || !url.SchemeIsHTTPOrHTTPS()) {
      return;
    }
    content::RenderFrameHost* parent = navigation.GetParentFrameOrOuterDocument();
    if (!parent) {
      AddNativeAdBlockPage(registry);
      if (ad_block_list_check::PageLooks(LastLook(), base::TimeTicks::Now())) {
        UpdateLists();
      }
      return;
    }
    const GURL page = parent->GetOutermostMainFrame()->GetLastCommittedURL();
    Profile* profile =
        Profile::FromBrowserContext(navigation.GetWebContents()->GetBrowserContext());
    if (page.SchemeIsHTTPOrHTTPS() && !OffSites(profile->GetOriginalProfile()).MatchesURL(page)) {
      AddNativeAdBlockPage(registry);
    }
    return;
  }
  content::BrowserContext* context = navigation.GetWebContents()->GetBrowserContext();
  Profile* profile = Profile::FromBrowserContext(context);
  if (!url.SchemeIsHTTPOrHTTPS() || !Followers().contains(profile->GetOriginalProfile()) ||
      !extensions::ExtensionRegistry::Get(profile)->enabled_extensions().Contains(kId) ||
      (profile->IsOffTheRecord() && (!profile->IsPrimaryOTRProfile() ||
                                     !extensions::util::IsIncognitoEnabled(kId, profile))) ||
      Ready(context) || OffSites(profile->GetOriginalProfile()).MatchesURL(url)) {
    return;
  }
  registry.AddThrottle(std::make_unique<Hold>(registry));
}

void ApplyAdBlocking() {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    return;
  }
  Apply();
  const bool on = UserSettings().ad_blocking;
  if (NativeAdBlock()) {
    CarryFiltersOver();
    SetNativeAdBlockOn(on);
    return;
  }
  for (Profile* profile : manager->GetLoadedProfiles()) {
    extensions::ExtensionRegistrar* registrar = extensions::ExtensionRegistrar::Get(profile);
    extensions::ExtensionRegistry* registry = extensions::ExtensionRegistry::Get(profile);
    if (!registrar || !registry || !registry->GetInstalledExtension(kId)) {
      continue;
    }
    const bool enabled = registry->enabled_extensions().Contains(kId);
    if (on && !enabled) {
      registrar->EnableExtension(kId);
    } else if (!on && enabled) {
      registrar->DisableExtension(kId, {extensions::disable_reason::DISABLE_USER_ACTION});
    }
  }
}

void ProxyForAdBlock(content::BrowserContext* context,
                     content::RenderFrameHost* frame,
                     content::ContentBrowserClient::URLLoaderFactoryType type,
                     const url::Origin& request_initiator,
                     const net::IsolationInfo& isolation_info,
                     ukm::SourceIdObj ukm_source_id,
                     network::URLLoaderFactoryBuilder& factory_builder) {
  using Type = content::ContentBrowserClient::URLLoaderFactoryType;
  if (!NativeAdBlock() || !UserSettings().ad_blocking || type == Type::kDownload ||
      type == Type::kDevTools) {
    return;
  }
  GURL page;
  if (type == Type::kNavigation) {
    if (!frame || !frame->GetParentOrOuterDocument()) {
      return;
    }
    page = frame->GetOutermostMainFrame()->GetLastCommittedURL();
  } else if (isolation_info.top_frame_origin()) {
    page = isolation_info.top_frame_origin()->GetURL();
  } else {
    page = request_initiator.GetURL();
  }
  if (!page.SchemeIsHTTPOrHTTPS() ||
      OffSites(Profile::FromBrowserContext(context)->GetOriginalProfile()).MatchesURL(page)) {
    return;
  }
  ProxyForNativeAdBlock(factory_builder, frame, ukm_source_id.ToInt64());
}

bool AdBlockingOffAt(content::BrowserContext* context, const GURL& url) {
  return OffSites(Profile::FromBrowserContext(context)->GetOriginalProfile()).MatchesURL(url);
}

std::optional<bool> AdBlockingOnSite(content::WebContents* contents) {
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  const GURL& url = contents->GetLastCommittedURL();
  const bool on =
      NativeAdBlock()
          ? UserSettings().ad_blocking
          : extensions::ExtensionRegistry::Get(profile)->enabled_extensions().Contains(kId);
  if (profile->IsOffTheRecord() || !url.SchemeIsHTTPOrHTTPS() || !on) {
    return std::nullopt;
  }
  return !OffSites(profile).MatchesURL(url);
}

void SetAdBlockingOnSite(content::WebContents* contents, bool on) {
  const std::optional<bool> now = AdBlockingOnSite(contents);
  if (!now || *now == on) {
    return;
  }
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  const GURL url = contents->GetLastCommittedURL();
  base::ListValue sites;
  for (const base::Value& site : OffSiteList(profile)) {
    URLPattern pattern(kSchemes);
    if (on && site.is_string() &&
        pattern.Parse(site.GetString()) == URLPattern::ParseResult::kSuccess &&
        pattern.MatchesURL(url)) {
      continue;
    }
    sites.Append(site.Clone());
  }
  if (!on) {
    sites.Append(PatternFor(url));
  }
  KeepOffSites(profile, std::move(sites));
  contents->GetController().Reload(content::ReloadType::NORMAL, true);
}

std::vector<std::string> AdBlockingOffSites(Profile* profile) {
  std::vector<std::string> sites;
  for (const URLPattern& pattern : OffSitePatterns(profile)) {
    sites.push_back(pattern.host());
  }
  return sites;
}

void TurnOnAdBlockingOnSite(Profile* profile, const std::string& site) {
  base::ListValue sites;
  bool found = false;
  for (const base::Value& kept : OffSiteList(profile)) {
    URLPattern pattern(kSchemes);
    if (kept.is_string() && pattern.Parse(kept.GetString()) == URLPattern::ParseResult::kSuccess &&
        pattern.host() == site) {
      found = true;
      continue;
    }
    sites.Append(kept.Clone());
  }
  if (found) {
    KeepOffSites(profile, std::move(sites));
  }
}

std::vector<AdBlockList> AdBlockLists() {
  const base::ListValue* admin = AdminLists();
  std::vector<AdBlockList> lists;
  for (const Listed& list : Lists()) {
    lists.push_back({.key = list.key,
                     .group = list.group,
                     .title = list.title,
                     .on = admin ? admin->contains(list.key) : UserOn(list)});
  }
  return lists;
}

bool AdBlockListsLocked() {
  return AdminLists() != nullptr;
}

void SetAdBlockList(const std::string& key, bool on) {
  const auto list = std::ranges::find(Lists(), key, &Listed::key);
  if (list == Lists().end() || AdminLists()) {
    return;
  }
  if (on == AdBlockListOnByDefault(key, list->on, UserSettings().cookie_notices_hidden)) {
    UserSettings().ad_block_lists.erase(key);
  } else {
    UserSettings().ad_block_lists[key] = on;
  }
  SettingsChanged();
  Apply();
  if (on) {
    UpdateLists();
  }
}

void SetCookieNoticesHidden(bool hidden) {
  UserSettings().cookie_notices_hidden = hidden;
  for (std::string_view key : kCookieNoticeAdBlockLists) {
    UserSettings().ad_block_lists.erase(std::string(key));
  }
  SettingsChanged();
  Apply();
  if (hidden) {
    UpdateLists();
  }
}

std::string AdBlockFilters() {
  if (const base::ListValue* admin = AdminFilters()) {
    std::vector<std::string> lines;
    for (const base::Value& line : *admin) {
      if (line.is_string()) {
        lines.push_back(line.GetString());
      }
    }
    return base::JoinString(lines, "\n");
  }
  return UserFilters().value_or(std::string());
}

bool AdBlockFiltersLocked() {
  return AdminFilters() != nullptr;
}

void SetAdBlockFilters(const std::string& filters) {
  if (AdminFilters()) {
    return;
  }
  UserSettings().ad_block_filters = std::string(base::TrimWhitespaceASCII(filters, base::TRIM_ALL));
  SettingsChanged();
  Apply();
}

std::string AdBlockedOn(content::WebContents* contents) {
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(profile)->enabled_extensions().GetByID(kId);
  extensions::ExtensionAction* action =
      extension ? extensions::ExtensionActionManager::Get(profile)->GetExtensionAction(*extension)
                : nullptr;
  if (!action) {
    return std::string();
  }
  std::string count =
      action->GetDisplayBadgeText(sessions::SessionTabHelper::IdForTab(contents).id());
  return std::ranges::any_of(count, base::IsAsciiDigit<char>) ? count : std::string();
}

}
