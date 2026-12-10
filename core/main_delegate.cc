#include "browser_core/main_delegate.h"

#include <cstdio>
#include <stdlib.h>

#include <algorithm>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <variant>
#include <vector>

#include "base/base_switches.h"
#include "base/command_line.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/logging.h"
#include "base/no_destructor.h"
#include "base/path_service.h"
#include "base/scoped_multi_source_observation.h"
#include "base/scoped_observation.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "browser_core/ad_block.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/agent_devices.h"
#include "browser_core/agent_file_field.h"
#include "browser_core/agent_job_voter.h"
#include "browser_core/agent_page.h"
#include "browser_core/agent_permissions.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/arrange.h"
#include "browser_core/auto_archive.h"
#include "browser_core/battery_saver.h"
#include "browser_core/card_video.h"
#include "browser_core/cast_dialog.h"
#include "browser_core/bluetooth_pair.h"
#include "browser_core/device_chooser.h"
#include "browser_core/crash_reports.h"
#include "browser_core/downloads.h"
#include "browser_core/board.h"
#include "browser_core/boosts.h"
#include "browser_core/developer_mode.h"
#include "browser_core/drm_request.h"
#include "browser_core/focus_leaving.h"
#include "browser_core/held_page.h"
#include "browser_core/hooks.h"
#include "browser_core/host.h"
#include "browser_core/install_question.h"
#include "browser_core/leave_dialog.h"
#include "browser_core/link_preview.h"
#include "browser_core/mini_player.h"
#include "browser_core/notes.h"
#include "browser_core/open_app_dialog.h"
#include "browser_core/page_menu.h"
#include "browser_core/password_offer.h"
#include "browser_core/permission_question.h"
#include "browser_core/platform/keyboard.h"
#include "browser_core/platform/keychain.h"
#include "browser_core/platform/native_hosts.h"
#include "browser_core/pref_bridge_profile.h"
#include "browser_core/profiles.h"
#include "browser_core/search.h"
#include "browser_core/secure_connections.h"
#include "browser_core/session.h"
#include "browser_core/sign_in_dialog.h"
#include "browser_core/sync.h"
#include "browser_core/system_engine.h"
#include "browser_core/tab.h"
#include "browser_core/utility_client.h"
#include "browser_core/webrtc.h"
#include "browser_core/widevine.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/chrome_browser_main.h"
#include "chrome/browser/chrome_browser_main_extra_parts.h"
#include "chrome/browser/chrome_content_browser_client.h"
#include "chrome/browser/devtools/chrome_devtools_manager_delegate.h"
#include "chrome/browser/lifetime/application_lifetime.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/lifetime/termination_notification.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/profiles/profile_manager_observer.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "chrome/browser/ui/startup/features.h"
#include "chrome/browser/ui/startup/startup_tab.h"
#include "chrome/browser/ui/startup/startup_tab_provider.h"
#include "chrome/browser/ui/ui_features.h"
#include "chrome/common/chrome_content_client.h"
#include "chrome/common/chrome_paths.h"
#include "chrome/common/chrome_switches.h"
#include "chrome/common/pref_names.h"
#include "chrome/common/profiler/main_thread_stack_sampling_profiler.h"
#include "components/keep_alive_registry/keep_alive_types.h"
#include "components/keep_alive_registry/scoped_keep_alive.h"
#include "components/performance_manager/public/features.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/client_certificate_delegate.h"
#include "content/public/browser/digital_identity_interstitial_type.h"
#include "content/public/browser/digital_identity_provider.h"
#include "content/public/browser/overlay_window.h"
#include "content/public/browser/video_picture_in_picture_window_controller.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_view_delegate.h"
#include "content/public/browser/webid/identity_request_dialog_controller.h"
#include "content/public/common/child_process_id.h"
#include "content/public/common/content_features.h"
#include "content/public/common/content_switches.h"
#include "net/ssl/client_cert_identity.h"
#include "net/ssl/ssl_cert_request_info.h"
#include "services/network/public/mojom/network_context.mojom.h"
#include "third_party/blink/public/common/features.h"
#include "third_party/blink/public/common/web_preferences/web_preferences.h"
#include "third_party/blink/public/mojom/navigation/navigation_params.mojom-shared.h"
#include "ui/base/window_open_disposition.h"
#include "url/gurl.h"
#include "url/origin.h"

#if BUILDFLAG(IS_LINUX)
#include "base/files/file_util.h"
#endif

#if BUILDFLAG(IS_WIN) || BUILDFLAG(IS_LINUX)
#include "browser_core/platform/app_library.h"
#endif
#if BUILDFLAG(IS_WIN)
#include "base/values.h"
#include "base/win/win_util.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#endif
#if BUILDFLAG(IS_LINUX)
#include "base/nix/xdg_util.h"
#include "browser_core/platform/linux/wayland.h"
#include "ui/ozone/public/ozone_switches.h"
#endif
#if !BUILDFLAG(IS_WIN) && !BUILDFLAG(IS_LINUX)
extern "C" int ChromeMain(int argc, const char** argv);
#endif

namespace browser_core {

namespace {

bc_host g_host;

std::string& ProductName() {
  static base::NoDestructor<std::string> name;
  return *name;
}

std::u16string ShownProductName() {
  return base::UTF8ToUTF16(ProductName());
}

bool Opens(const GURL& url) {
  return url.is_valid() && (url.SchemeIsHTTPOrHTTPS() || url.SchemeIsFile());
}

void OpenLinks(const std::vector<GURL>& urls) {
  std::vector<std::string> specs;
  for (const GURL& url : urls) {
    if (Opens(url)) {
      specs.push_back(url.spec());
    }
  }
  if (specs.empty() || !g_host.open_links) {
    return;
  }
  std::vector<const char*> links;
  for (const std::string& spec : specs) {
    links.push_back(spec.c_str());
  }
  g_host.open_links(g_host.context, links.data(), links.size());
}

#if !BUILDFLAG(IS_MAC)
constexpr char kNewLittleWindow[] = "new-little-window";

void OpenCommandLine(const base::CommandLine& command_line,
                     const base::FilePath& cur_dir,
                     Profile* profile,
                     bool process_startup) {
#if BUILDFLAG(IS_LINUX)
  if (std::optional<std::string> token =
          base::nix::GetXdgActivationTokenFromCommandLine(command_line)) {
    base::nix::SetActivationToken(std::move(*token));
  }
#endif
  if (command_line.HasSwitch(kNewLittleWindow)) {
    if (!process_startup && g_host.window_open_little) {
      g_host.window_open_little(g_host.context, 0, "", 0);
    }
    return;
  }
  if (!profile) {
    profile = ProfileManager::GetLastUsedProfileIfLoaded();
  }
  std::vector<GURL> urls;
  if (profile) {
    for (const StartupTab& tab :
         StartupTabProviderImpl().GetCommandLineTabs(command_line, cur_dir, profile)) {
      urls.push_back(tab.url);
    }
  }
  const bool private_window = command_line.HasSwitch("incognito");
  const bool new_window = private_window || command_line.HasSwitch("new-window");
  if (std::ranges::any_of(urls, &Opens)) {
    OpenLinks(urls);
  } else if (!process_startup && new_window && g_host.app_new_window) {
    g_host.app_new_window(g_host.context, private_window);
  } else if (!process_startup && g_host.launched_again) {
    g_host.launched_again(g_host.context);
  }
}
#endif

base::FilePath FindNativeHost(const std::string& name) {
  fprintf(stderr, "browser: native host lookup %s\n", name.c_str());
  base::FilePath manifest = platform::FindOtherBrowsersNativeHost(name);
  if (!manifest.empty()) {
    fprintf(stderr, "browser: native host %s from %s\n", name.c_str(),
            manifest.DirName().AsUTF8Unsafe().c_str());
  }
  return manifest;
}

void RegisterLocalState(PrefRegistrySimple* registry) {
  RegisterMiniPlayerPrefs(registry);
  system_engine::RegisterLocalStatePrefs(registry);
}

class ExtraParts : public ChromeBrowserMainExtraParts,
                   public ProfileManagerObserver,
                   public ProfileObserver {
 public:
  void PreCreateThreads() override {
    crash_reports::LeaveOutFolders();
    InstallBatterySampler();
#if BUILDFLAG(IS_WIN)
    if (base::win::IsJoinedToAzureAD()) {
      g_browser_process->local_state()->SetDefaultPrefValue(prefs::kCloudApAuthEnabled,
                                                            base::Value(1));
    }
#endif
  }

  void PreProfileInit() override {
    system_engine::RegisterProfilePrefs();
    RegisterSearchPrefs();
    RegisterArchivePrefs();
    RegisterDownloadPrefs();
    developer_mode::RegisterProfilePrefs();
    Boosts::RegisterPrefs();
    notes::RegisterProfilePrefs();
    pref_bridge::RegisterProfilePrefs();
    Arrange::RegisterProfilePrefs();
    RegisterAdBlockPrefs();
    RegisterWebRtc();
    RegisterBoards();
    widevine::Start();
  }

  void PostProfileInit(Profile* profile, bool is_initial_profile) override {
    crash_reports::ProfileStarted(profile);
  }

  void PreBrowserStart() override {
    LeaveDialog::Install();
    WatchFloatingPages();
    keep_alive_ = std::make_unique<ScopedKeepAlive>(KeepAliveOrigin::APP_CONTROLLER,
                                                    KeepAliveRestartOption::DISABLED);
    app_terminating_ = browser_shutdown::AddAppTerminatingCallback(
        base::BindOnce(&ExtraParts::OnAppTerminating, base::Unretained(this)));
  }

  void PostBrowserStart() override {
#if BUILDFLAG(IS_LINUX)
    platform::FloatPictureInPictureBubbles();
#endif
    system_engine::MarkNewDataFolder();
    if (Profile* profile = StartProfile()) {
      UseProfile(profile);
    }
    sync::Start();
    WatchBatterySaver();
    AddAgentJobVoter();
    LoadSession(base::BindOnce([] {
      if (g_host.started) {
        g_host.started(g_host.context);
      }
      crash_reports::Started();
      system_engine::SweepStores();
    }));
  }

  void PostMainMessageLoopRun() override {
    widevine::Stop();
    FlushSession();
    Window::CloseAll();
    Tab::StopHearingCaptures();
    platform::StopHearingLayouts();
    ReleaseProfiles();
    if (g_host.stopping) {
      g_host.stopping(g_host.context);
    }
    stopped_ = base::TimeTicks::Now();
    ProfileManager* manager = g_browser_process->profile_manager();
    if (!manager) {
      return;
    }
    manager_observation_.Observe(manager);
    for (Profile* profile : manager->GetLoadedProfiles()) {
      profile_observations_.AddObservation(profile);
      for (Profile* off_the_record : profile->GetAllOffTheRecordProfiles()) {
        profile_observations_.AddObservation(off_the_record);
      }
    }
  }

  void PostDestroyThreads() override {
    if (!stopped_.is_null()) {
      LogStage("threads stopped");
    }
  }

  void OnProfileManagerDestroying() override {
    LogStage("profiles going");
    manager_observation_.Reset();
  }

  void OnProfileWillBeDestroyed(Profile* profile) override {
    std::string name = profile->GetBaseName().AsUTF8Unsafe();
    LogStage("profile " + name + (profile->IsOffTheRecord() ? " private" : "") + " going");
    profile_observations_.RemoveObservation(profile);
  }

 private:
  void LogStage(const std::string& stage) {
    fprintf(stderr, "browser: quit: %s at %lld ms\n", stage.c_str(),
            static_cast<long long>((base::TimeTicks::Now() - stopped_).InMilliseconds()));
  }

  void OnAppTerminating() {
    fprintf(stderr, "browser: terminating, %s\n",
            ShutdownName(browser_shutdown::GetShutdownType()));
    system_engine::WriteStoresAtQuit();
    for (Tab* tab : Tab::All()) {
      tab->ForgetKept();
    }
    keep_alive_.reset();
    if (std::ranges::any_of(Window::All(), [](const Window* each) { return !each->own_space(); })) {
      KeepSession();
    }
    ChromeDevToolsManagerDelegate::AllowBrowserToClose();
    PrefService* local_state = g_browser_process->local_state();
    const bool restarting = local_state->GetBoolean(prefs::kRestartLastSessionOnShutdown);
    if (g_host.quit_going_ahead && g_host.quit_going_ahead(g_host.context, restarting) &&
        restarting) {
      fprintf(stderr, "browser: restart taken by the app\n");
      local_state->ClearPref(prefs::kRestartLastSessionOnShutdown);
    }
  }

  static const char* ShutdownName(browser_shutdown::ShutdownType type) {
    switch (type) {
      case browser_shutdown::ShutdownType::kNotValid:
        return "no shutdown type";
      case browser_shutdown::ShutdownType::kWindowClose:
        return "the last window closed";
      case browser_shutdown::ShutdownType::kBrowserExit:
        return "an exit asked for";
      case browser_shutdown::ShutdownType::kEndSession:
        return "the session ending";
      case browser_shutdown::ShutdownType::kSilentExit:
        return "a silent exit";
      case browser_shutdown::ShutdownType::kOtherExit:
        return "another exit";
    }
    return "an unknown shutdown type";
  }

  std::unique_ptr<ScopedKeepAlive> keep_alive_;
  base::CallbackListSubscription app_terminating_;
  base::TimeTicks stopped_;
  base::ScopedObservation<ProfileManager, ProfileManagerObserver> manager_observation_{this};
  base::ScopedMultiSourceObservation<Profile, ProfileObserver> profile_observations_{this};
};

class AgentDigitalIdentityProvider : public content::DigitalIdentityProvider {
 public:
  explicit AgentDigitalIdentityProvider(std::unique_ptr<content::DigitalIdentityProvider> chrome)
      : chrome_(std::move(chrome)) {}

  bool IsLastCommittedOriginLowRisk(content::RenderFrameHost& frame) const override {
    return chrome_->IsLastCommittedOriginLowRisk(frame);
  }

  DigitalIdentityInterstitialAbortCallback ShowDigitalIdentityInterstitial(
      content::WebContents& contents,
      const url::Origin& origin,
      content::DigitalIdentityInterstitialType type,
      DigitalIdentityInterstitialCallback callback) override {
    if (NoDigitalIdentity(&contents)) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(std::move(callback), RequestStatusForMetrics::kErrorUserDeclined));
      return base::OnceClosure();
    }
    return chrome_->ShowDigitalIdentityInterstitial(contents, origin, type, std::move(callback));
  }

  void Get(content::WebContents* contents,
           const url::Origin& origin,
           base::ValueView request,
           DigitalIdentityCallback callback) override {
    if (!Declined(contents, callback)) {
      chrome_->Get(contents, origin, request, std::move(callback));
    }
  }

  void Create(content::WebContents* contents,
              const url::Origin& origin,
              base::ValueView request,
              DigitalIdentityCallback callback) override {
    if (!Declined(contents, callback)) {
      chrome_->Create(contents, origin, request, std::move(callback));
    }
  }

 private:
  static bool Declined(content::WebContents* contents, DigitalIdentityCallback& callback) {
    if (!NoDigitalIdentity(contents)) {
      return false;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE,
        base::BindOnce(std::move(callback),
                       base::expected<DigitalCredential, RequestStatusForMetrics>(
                           base::unexpected(RequestStatusForMetrics::kErrorUserDeclined))));
    return true;
  }

  const std::unique_ptr<content::DigitalIdentityProvider> chrome_;
};

class ContentBrowserClient : public ChromeContentBrowserClient {
 public:
  std::unique_ptr<content::BrowserMainParts> CreateBrowserMainParts(
      bool is_integration_test) override {
    std::unique_ptr<content::BrowserMainParts> parts =
        ChromeContentBrowserClient::CreateBrowserMainParts(is_integration_test);
    static_cast<ChromeBrowserMainParts*>(parts.get())->AddParts(std::make_unique<ExtraParts>());
    return parts;
  }

  void ConfigureNetworkContextParams(
      content::BrowserContext* context,
      bool in_memory,
      const base::FilePath& relative_partition_path,
      network::mojom::NetworkContextParams* network_context_params,
      cert_verifier::mojom::CertVerifierCreationParams* cert_verifier_creation_params) override {
    ChromeContentBrowserClient::ConfigureNetworkContextParams(
        context, in_memory, relative_partition_path, network_context_params,
        cert_verifier_creation_params);
    if (!in_memory && relative_partition_path.empty() &&
        network_context_params->persist_session_cookies) {
      network_context_params->restore_old_session_cookies = true;
    }
  }

  blink::mojom::ScriptInjectionPolicy GetScriptInjectionPolicyForFrame(
      content::RenderFrameHost* frame,
      const GURL& url) override {
    if (RuleTabOf(content::WebContents::FromRenderFrameHost(frame)).agents) {
      return blink::mojom::ScriptInjectionPolicy::kNavigationProtection;
    }
    return ChromeContentBrowserClient::GetScriptInjectionPolicyForFrame(frame, url);
  }

  bool IsClipboardPasteAllowed(content::RenderFrameHost* frame) override {
    if (RefusesInAgentSpace(agent_space_rule::Ask::kPaste, frame)) {
      NoteRefused(agent_permission_rule::Kind::kClipboardRead, frame);
      return false;
    }
    return ChromeContentBrowserClient::IsClipboardPasteAllowed(frame);
  }
  bool IsFileSystemAccessApiFilePickerAllowed(content::WebContents* contents) override {
    if (RefusesInAgentSpace(agent_space_rule::Ask::kFilePicker, contents)) {
      NoteRefused(agent_permission_rule::Kind::kFilePicker, contents);
      return false;
    }
    return ChromeContentBrowserClient::IsFileSystemAccessApiFilePickerAllowed(contents);
  }

  base::OnceClosure SelectClientCertificate(
      content::BrowserContext* context,
      content::ChildProcessId process_id,
      content::WebContents* contents,
      net::SSLCertRequestInfo* request,
      net::ClientCertIdentityList certificates,
      std::unique_ptr<content::ClientCertificateDelegate> delegate) override {
    if (NoClientCertificate(contents, !certificates.empty())) {
      return base::OnceClosure();
    }
    return ChromeContentBrowserClient::SelectClientCertificate(
        context, process_id, contents, request, std::move(certificates), std::move(delegate));
  }

  std::unique_ptr<content::IdentityRequestDialogController> CreateIdentityRequestDialogController(
      content::WebContents* contents) override {
    if (NoFederatedSignIn(contents)) {
      return std::make_unique<content::IdentityRequestDialogController>();
    }
    return ChromeContentBrowserClient::CreateIdentityRequestDialogController(contents);
  }

  std::unique_ptr<content::DigitalIdentityProvider> CreateDigitalIdentityProvider() override {
    std::unique_ptr<content::DigitalIdentityProvider> chrome =
        ChromeContentBrowserClient::CreateDigitalIdentityProvider();
    return chrome ? std::make_unique<AgentDigitalIdentityProvider>(std::move(chrome)) : nullptr;
  }

  bool CanCreateWindow(content::RenderFrameHost* opener,
                       const GURL& opener_url,
                       const GURL& opener_top_level_frame_url,
                       const url::Origin& source_origin,
                       content::mojom::WindowContainerType container_type,
                       const GURL& target_url,
                       const content::Referrer& referrer,
                       const std::string& frame_name,
                       WindowOpenDisposition disposition,
                       const blink::mojom::WindowFeatures& features,
                       bool user_gesture,
                       bool opener_suppressed,
                       bool* no_javascript_access) override {
    if (disposition == WindowOpenDisposition::kNewPictureInPicture &&
        RefusesInAgentSpace(agent_space_rule::Ask::kPictureInPicture, opener)) {
      return false;
    }
    return ChromeContentBrowserClient::CanCreateWindow(
        opener, opener_url, opener_top_level_frame_url, source_origin, container_type, target_url,
        referrer, frame_name, disposition, features, user_gesture, opener_suppressed,
        no_javascript_access);
  }

  content::UsbDelegate* GetUsbDelegate() override {
    if (!usb_delegate_) {
      usb_delegate_ = MakeUsbDelegate();
    }
    return usb_delegate_.get();
  }
  content::HidDelegate* GetHidDelegate() override {
    if (!hid_delegate_) {
      hid_delegate_ = MakeHidDelegate();
    }
    return hid_delegate_.get();
  }
  content::SerialDelegate* GetSerialDelegate() override {
    if (!serial_delegate_) {
      serial_delegate_ = MakeSerialDelegate();
    }
    return serial_delegate_.get();
  }
  content::BluetoothDelegate* GetBluetoothDelegate() override {
    if (!bluetooth_delegate_) {
      bluetooth_delegate_ = MakeBluetoothDelegate();
    }
    return bluetooth_delegate_.get();
  }

  std::unique_ptr<content::WebContentsViewDelegate> GetWebContentsViewDelegate(
      content::WebContents* web_contents) override {
    return AnswerFocusLeaving(
        web_contents, ChromeContentBrowserClient::GetWebContentsViewDelegate(web_contents));
  }

  std::unique_ptr<content::VideoOverlayWindow> CreateWindowForVideoPictureInPicture(
      content::VideoPictureInPictureWindowController* controller) override {
    return NewVideoWindow(
        controller, base::BindOnce(
                        [](ContentBrowserClient* client,
                           content::VideoPictureInPictureWindowController* controller) {
                          return client->ChromeContentBrowserClient::
                              CreateWindowForVideoPictureInPicture(controller);
                        },
                        base::Unretained(this), base::Unretained(controller)));
  }

  void WillCreateURLLoaderFactory(
      content::BrowserContext* browser_context,
      content::RenderFrameHost* frame,
      int render_process_id,
      URLLoaderFactoryType type,
      const url::Origin& request_initiator,
      const net::IsolationInfo& isolation_info,
      std::optional<int64_t> navigation_id,
      ukm::SourceIdObj ukm_source_id,
      network::URLLoaderFactoryBuilder& factory_builder,
      mojo::PendingRemote<network::mojom::TrustedURLLoaderHeaderClient>* header_client,
      bool* bypass_redirect_checks,
      bool* disable_secure_dns,
      network::mojom::URLLoaderFactoryOverridePtr* factory_override,
      scoped_refptr<base::SequencedTaskRunner> navigation_response_task_runner,
      bool is_for_network_service) override {
    ChromeContentBrowserClient::WillCreateURLLoaderFactory(
        browser_context, frame, render_process_id, type, request_initiator, isolation_info,
        navigation_id, ukm_source_id, factory_builder, header_client, bypass_redirect_checks,
        disable_secure_dns, factory_override, navigation_response_task_runner,
        is_for_network_service);
    ProxyForAdBlock(browser_context, frame, type, request_initiator, isolation_info, ukm_source_id,
                    factory_builder);
  }

  void OverrideWebPreferences(content::WebContents* web_contents,
                              content::SiteInstance& main_frame_site,
                              blink::web_pref::WebPreferences* prefs) override {
    ChromeContentBrowserClient::OverrideWebPreferences(web_contents, main_frame_site, prefs);
    const Tab* tab = Tab::FromWebContents(web_contents);
    if (tab && tab->page_may_close()) {
      prefs->allow_scripts_to_close_windows = true;
    }
  }

  void CreateThrottlesForNavigation(content::NavigationThrottleRegistry& registry) override {
    ChromeContentBrowserClient::CreateThrottlesForNavigation(registry);
    system_engine::CreateThrottlesForNavigation(registry);
    AddLinkPreviewThrottle(registry);
    AddAdBlockHold(registry);
  }

  bool HandleExternalProtocol(
      const GURL& url,
      content::WebContents::Getter web_contents_getter,
      content::FrameTreeNodeId frame_tree_node_id,
      content::NavigationUIData* navigation_data,
      bool is_primary_main_frame,
      bool is_in_fenced_frame_tree,
      network::mojom::WebSandboxFlags sandbox_flags,
      ui::PageTransition page_transition,
      bool has_user_gesture,
      const std::optional<url::Origin>& initiating_origin,
      content::RenderFrameHost* initiator_document,
      const net::IsolationInfo& isolation_info,
      mojo::PendingRemote<network::mojom::URLLoaderFactory>* out_factory) override {
    content::WebContents* contents = web_contents_getter.Run();
    if (contents && !OpenAppDialog::MayOpen(contents)) {
      LOG(ERROR) << "browser: agent tab " << Tab::IdOf(contents) << " refused " << url.scheme();
      AgentPage::AppRefused(contents, url);
      return true;
    }
    return ChromeContentBrowserClient::HandleExternalProtocol(
        url, std::move(web_contents_getter), frame_tree_node_id, navigation_data,
        is_primary_main_frame, is_in_fenced_frame_tree, sandbox_flags, page_transition,
        has_user_gesture, initiating_origin, initiator_document, isolation_info, out_factory);
  }

 private:
  std::unique_ptr<content::UsbDelegate> usb_delegate_;
  std::unique_ptr<content::HidDelegate> hid_delegate_;
  std::unique_ptr<content::SerialDelegate> serial_delegate_;
  std::unique_ptr<content::BluetoothDelegate> bluetooth_delegate_;
};

class ContentClient : public ChromeContentClient {
 public:
  void SetActiveURL(const GURL& url, std::string top_origin) override {}
};

}

const bc_host& Host() {
  return g_host;
}

namespace {

bc_id g_last_id = 0;
bc_id g_first_of_launch = 0;
constexpr bc_id kIdsSinceSaved = 1000;

}

bc_id NewId() {
  return ++g_last_id;
}

bc_id LastId() {
  return g_last_id;
}

void StartIdsAfter(bc_id last) {
  g_last_id = std::max(g_last_id, last + kIdsSinceSaved);
  g_first_of_launch = g_last_id + 1;
}

bool FromEarlierLaunch(bc_id id) {
  return id < g_first_of_launch;
}

void Install(const bc_host& host) {
  g_host = host;
  ProductName() = host.product ? host.product : "";
  g_host.product = nullptr;
  g_browser_core_product_name = &ShownProductName;
  g_browser_core_supplies_windows = true;
  g_browser_core_adjust_navigate = &Window::AdjustNavigate;
  g_browser_core_cast_dialog = &CastDialog::For;
  g_browser_core_no_http_warning = &TakesHttpWarning;
  g_browser_core_can_dock_devtools = &Window::CanDockDevTools;
  g_browser_core_update_devtools = &Window::UpdateDevTools;
  g_browser_core_show_devtools = &Window::ShowDevTools;
  g_browser_core_trim_page_menu = &Window::TrimPageMenu;
  g_browser_core_show_page_menu = &PageMenu::Show;
  g_browser_core_update_target_url = &Tab::LinkTargetChanged;
  content::SetPageLinkDragHandler(&Tab::LinkDragged);
  g_browser_core_permission_prompt = &PermissionQuestion::Create;
  g_browser_core_device_chooser = &DeviceChooser::Show;
  g_browser_core_page_file_dialog = &AgentFileField::PageMayOpen;
  g_browser_core_page_files_chosen = &AgentFileField::PageChose;
  g_browser_core_bluetooth_pair = &BluetoothPair::Show;
  g_browser_core_extension_install_dialog = &InstallQuestion::Ask;
  g_browser_core_populate_frame_binders = &PopulateFrameBinders;
  g_browser_core_password_prompt = &PasswordOffer::Prompt;
#if BUILDFLAG(IS_MAC)
  g_browser_core_open_links = &OpenLinks;
#else
  g_browser_core_open_command_line = &OpenCommandLine;
#endif
  g_browser_core_page_hung = &Tab::PageHung;
  g_browser_core_offline_game = &Tab::GameRunning;
  g_browser_core_split_together = &Window::SplitTogether;
  g_browser_core_activate_contents = &Window::ActivateContents;
  g_browser_core_find_native_host = &FindNativeHost;
  g_browser_core_login_handler = &SignInDialog::Create;
  g_browser_core_external_protocol_dialog = &OpenAppDialog::Ask;
  sync::Install();
  SetUpAdBlock();
  SetUpMiniPlayer();
  g_browser_core_register_local_state = &RegisterLocalState;
  g_browser_core_component_allowed = &widevine::MayUpdate;
  g_browser_core_no_passwords = [](content::WebContents* contents) {
    return IsAgentTab(contents) || sync::InSignInWindow(contents);
  };
  g_browser_core_no_autofill = &IsAgentTab;
  g_browser_core_password_forms_rendered = &held_page::FormsRendered;
  g_browser_core_no_permission = &NoPermission;
  g_browser_core_permission_refused = &PermissionRefused;
  g_browser_core_takes_permission_request = &TakesPermissionRequest;
  g_browser_core_no_media_access = &NoMediaAccess;
  g_browser_core_no_clipboard_write = &NoClipboardWrite;
  g_browser_core_no_file_handle = &NoFileHandle;
  g_browser_core_no_print = &NoPrint;
  g_browser_core_takes_download_question = &TakesDownloadQuestion;
  g_browser_core_no_page_popup = &NoPagePopup;
#if BUILDFLAG(IS_MAC) || BUILDFLAG(IS_WIN)
  g_browser_core_no_share = &NoShare;
#endif
  g_browser_core_no_app_install = &NoAppInstall;
  g_browser_core_refuse_passkey = &RefuseAgentPasskey;
#if BUILDFLAG(IS_MAC)
  g_browser_core_touch_id_keychain_group = &platform::PasskeyKeychainGroup;
#endif
}

int Run(int argc, const char** argv, const bc_host& host) {
#if BUILDFLAG(IS_WIN) || BUILDFLAG(IS_LINUX)
  return 1;
#else
  Install(host);
  const bool browser = std::none_of(argv, argv + argc, [](const char* arg) {
    return std::string_view(arg).starts_with("--type=");
  });
  const int status = ChromeMain(argc, argv);
  if (browser) {
    fprintf(stderr, "browser: exited with status %d\n", status);
  }
  return status;
#endif
}

void Quit() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE,
                                                              base::BindOnce(&chrome::AttemptExit));
}

void Restart() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&chrome::AttemptRestart));
}

MainDelegate::MainDelegate(const StartupTimestamps& timestamps)
    : ChromeMainDelegate(timestamps) {}

MainDelegate::~MainDelegate() = default;

std::optional<int> MainDelegate::BasicStartupComplete() {
  base::CommandLine* command_line = base::CommandLine::ForCurrentProcess();
  if (!command_line->HasSwitch(switches::kProcessType)) {
#if BUILDFLAG(IS_WIN) || BUILDFLAG(IS_LINUX)
    std::vector<std::string> given;
    for (const base::CommandLine::StringType& arg : command_line->argv()) {
#if BUILDFLAG(IS_WIN)
      given.push_back(base::WideToUTF8(arg));
#else
      given.push_back(arg);
#endif
    }
    std::vector<std::string> app_switches;
    const bc_host* host = platform::LoadApp(given, &app_switches);
    if (!host) {
      LOG(ERROR) << "no app: the engine has no " << BC_APP_LIBRARY << " beside it with "
                 << BC_APP_ENTRY;
      return 1;
    }
    Install(CopyHost(host));
    base::CommandLine::StringVector app_argv(1);
    for (const std::string& app_switch : app_switches) {
#if BUILDFLAG(IS_WIN)
      app_argv.push_back(base::UTF8ToWide(app_switch));
#else
      app_argv.push_back(app_switch);
#endif
    }
    command_line->AppendArguments(base::CommandLine(app_argv), false);
#endif
#if BUILDFLAG(IS_LINUX)
    if (!command_line->HasSwitch(switches::kOzonePlatform)) {
      const bool wayland = getenv("WAYLAND_DISPLAY") && *getenv("WAYLAND_DISPLAY");
      command_line->AppendSwitchASCII(switches::kOzonePlatform, wayland ? "wayland" : "x11");
    }
#endif
    command_line->AppendSwitch(switches::kNoStartupWindow);
    command_line->AppendSwitch(switches::kNoFirstRun);
    command_line->AppendSwitch(switches::kNoDefaultBrowserCheck);
    std::string features = command_line->GetSwitchValueASCII(switches::kEnableFeatures);
    features += features.empty() ? "" : ",";
    command_line->AppendSwitchASCII(
        switches::kEnableFeatures,
        features + features::kWebContentsDiscard.name + "," +
            blink::features::kGetDisplayMediaRequiresUserActivation.name +
            (getenv("BROWSER_OWN_COMPOSITOR") ? "" : ",HideDelegatedFrameHostMac"));
    std::string disabled = command_line->GetSwitchValueASCII(switches::kDisableFeatures);
    disabled += disabled.empty() ? "" : ",";
    command_line->AppendSwitchASCII(
        switches::kDisableFeatures,
        disabled + features::kClearSessionStorageDiskStateOnStartup.name + "," +
            features::kExtensionsPinnedByDefault.name + "," +
            performance_manager::features::kUrgentPageDiscarding.name);
    std::string blink = command_line->GetSwitchValueASCII(switches::kEnableBlinkFeatures);
    blink += blink.empty() ? "" : ",";
    command_line->AppendSwitchASCII(switches::kEnableBlinkFeatures,
                                    blink + "PasswordReveal,AltClickSplitView,WebMCP,DeclarativeWebMCP");
#if BUILDFLAG(IS_MAC)
    platform::NameKeychainItem();
#endif
  }
  return ChromeMainDelegate::BasicStartupComplete();
}

void MainDelegate::PreSandboxStartup() {
  if (!base::CommandLine::ForCurrentProcess()->HasSwitch(switches::kProcessType)) {
    crash_reports::PlaceReports();
  }
  ChromeMainDelegate::PreSandboxStartup();
#if BUILDFLAG(IS_LINUX)
  const base::FilePath policies(base::PathExists(base::FilePath("/.flatpak-info"))
                                    ? "/app/ilo/extensions/policies"
                                    : "/etc/woven/policies");
  base::PathService::OverrideAndCreateIfNeeded(chrome::DIR_POLICY_FILES, policies,
                                               true, false);
#endif
  crash_reports::LeaveOutPages();
  crash_reports::LeaveOutFolders();
}

#if BUILDFLAG(IS_LINUX)
void MainDelegate::ZygoteForked() {
  ChromeMainDelegate::ZygoteForked();
  crash_reports::LeaveOutPages();
  crash_reports::LeaveOutFolders();
}
#endif

content::ContentClient* MainDelegate::CreateContentClient() {
  static base::NoDestructor<ContentClient> content_client;
  return content_client.get();
}

#if BUILDFLAG(IS_MAC)
std::optional<int> MainDelegate::PreBrowserMain() {
  std::optional<int> exit_code = ChromeMainDelegate::PreBrowserMain();
  if (!exit_code && g_host.launching) {
    g_host.launching(g_host.context);
  }
  return exit_code;
}
#else
std::optional<int> MainDelegate::PostEarlyInitialization(InvokedIn invoked_in) {
  std::optional<int> exit_code = ChromeMainDelegate::PostEarlyInitialization(invoked_in);
  if (!exit_code && std::holds_alternative<InvokedInBrowserProcess>(invoked_in) &&
      g_host.launching) {
    g_host.launching(g_host.context);
  }
  return exit_code;
}
#endif

content::ContentBrowserClient* MainDelegate::CreateContentBrowserClient() {
  chrome_content_browser_client_ = std::make_unique<ContentBrowserClient>();
  chrome_content_browser_client_->SetSamplingProfiler(std::move(sampling_profiler_));
  return chrome_content_browser_client_.get();
}

content::ContentUtilityClient* MainDelegate::CreateContentUtilityClient() {
  utility_client_ = std::make_unique<UtilityClient>();
  return utility_client_.get();
}

}
