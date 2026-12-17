#include "browser_core/site_controls.h"

#include <algorithm>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/ptr_util.h"
#include "base/no_destructor.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/ad_block.h"
#include "browser_core/developer_mode.h"
#include "browser_core/drm_request.h"
#include "browser_core/host.h"
#include "browser_core/native_ad_block.h"
#include "browser_core/popup_marks.h"
#include "components/blocked_content/popup_blocker_tab_helper.h"
#include "browser_core/passwords.h"
#include "browser_core/permission_question.h"
#include "browser_core/system_engine.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/certificate_viewer.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/permissions/permission_decision_auto_blocker_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/page_info/chrome_page_info_delegate.h"
#include "chrome/browser/ui/page_info/chrome_page_info_ui_delegate.h"
#include "components/content_settings/browser/page_specific_content_settings.h"
#include "components/content_settings/core/browser/permission_settings_registry.h"
#include "components/content_settings/core/browser/website_settings_info.h"
#include "components/content_settings/core/browser/website_settings_registry.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/permissions/object_permission_context_base.h"
#include "components/permissions/permission_decision_auto_blocker.h"
#include "components/strings/grit/components_branded_strings.h"
#include "components/strings/grit/components_strings.h"
#include "components/url_formatter/elide_url.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/ssl_status.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/extension_action.h"
#include "net/cert/x509_certificate.h"
#include "services/media_session/public/mojom/media_session.mojom.h"
#include "ui/base/l10n/l10n_util.h"
#include "url/gurl.h"

namespace browser_core {

namespace {

using content_settings::SettingSource;
using media_session::mojom::MediaSessionAction;

int DeviceTypeOf(ContentSettingsType type) {
  switch (type) {
    case ContentSettingsType::SERIAL_CHOOSER_DATA:
      return BC_DEVICE_SERIAL;
    case ContentSettingsType::HID_CHOOSER_DATA:
      return BC_DEVICE_HID;
    case ContentSettingsType::BLUETOOTH_CHOOSER_DATA:
      return BC_DEVICE_BLUETOOTH;
    default:
      return BC_DEVICE_USB;
  }
}

std::unique_ptr<SiteControls>& Shown() {
  static base::NoDestructor<std::unique_ptr<SiteControls>> shown;
  return *shown;
}

SiteControls* ShownFor(bc_id tab) {
  return Shown() && Tab::IdOf(Shown()->web_contents()) == tab ? Shown().get() : nullptr;
}

const content_settings::PermissionSettingsInfo::Delegate* DelegateFor(ContentSettingsType type) {
  const content_settings::PermissionSettingsInfo* info =
      content_settings::PermissionSettingsRegistry::GetInstance()->Get(type);
  return info ? &info->delegate() : nullptr;
}

int ValueOf(const content_settings::PermissionSettingsInfo::Delegate& delegate,
            const PermissionSetting& setting) {
  if (delegate.IsAnyPermissionAllowed(setting)) {
    return BC_SITE_ALLOW;
  }
  return delegate.IsUndecided(setting) ? BC_SITE_ASK : BC_SITE_BLOCK;
}

uint32_t ChoicesFor(const content_settings::PermissionSettingsInfo::Delegate& delegate,
                    ChromePageInfoUiDelegate& ui_delegate,
                    const PageInfo::PermissionInfo& permission) {
  if (permission.source != SettingSource::kUser) {
    return 0;
  }
  uint32_t choices = 1u << BC_SITE_BLOCK;
  if (ui_delegate.ShouldShowAllow(permission.type)) {
    choices |= 1u << BC_SITE_ALLOW;
  }
  if (delegate.IsUndecided(permission.default_setting) ||
      ui_delegate.ShouldShowAsk(permission.type)) {
    choices |= 1u << BC_SITE_ASK;
  }
  return choices;
}

bool Embargoed(content::WebContents* contents,
               const GURL& url,
               const PageInfo::PermissionInfo& permission) {
  if (permission.source != SettingSource::kUser ||
      !permissions::PermissionDecisionAutoBlocker::IsEnabledForContentSetting(permission.type)) {
    return false;
  }
  permissions::PermissionDecisionAutoBlocker* blocker =
      PermissionDecisionAutoBlockerFactory::GetForProfile(
          Profile::FromBrowserContext(contents->GetBrowserContext()));
  return blocker && blocker->IsEmbargoed(url, permission.type);
}

bool Resettable(ChromePageInfoUiDelegate& ui_delegate, const PageInfo::PermissionInfo& permission) {
  return permission.source == SettingSource::kUser && permission.setting &&
         (ui_delegate.ShouldShowAllow(permission.type) ||
          ui_delegate.ShouldShowAsk(permission.type));
}

PopupMarks& TheMarks() {
  static base::NoDestructor<PopupMarks> marks;
  return *marks;
}

size_t PopupsBlockedIn(content::WebContents* contents) {
  const blocked_content::PopupBlockerTabHelper* helper =
      blocked_content::PopupBlockerTabHelper::FromWebContents(contents);
  return helper ? helper->GetBlockedPopupsCount() : 0;
}

void OpenBlockedPopups(content::WebContents* contents) {
  blocked_content::PopupBlockerTabHelper* helper =
      blocked_content::PopupBlockerTabHelper::FromWebContents(contents);
  if (!helper) {
    return;
  }
  const blocked_content::PopupBlockerTabHelper::PopupIdMap blocked =
      helper->GetBlockedPopupRequests();
  for (const auto& [id, url] : blocked) {
    helper->ShowBlockedPopup(id, WindowOpenDisposition::kCurrentTab);
  }
}

bool Differs(content::WebContents* contents, const PageInfo::PermissionInfo& permission) {
  if (permission.type == ContentSettingsType::POPUPS && PopupsBlockedIn(contents) > 0) {
    return true;
  }
  if (permission.type == ContentSettingsType::NOTIFICATIONS &&
      PermissionQuestion::Quiet(Tab::IdOf(contents))) {
    return true;
  }
  if (permission.setting || permission.source != SettingSource::kUser ||
      permission.type == ContentSettingsType::SOUND ||
      permission.type == ContentSettingsType::AUTO_PICTURE_IN_PICTURE ||
      permission.type == ContentSettingsType::FILE_SYSTEM_WRITE_GUARD) {
    return true;
  }
  const auto* settings =
      content_settings::PageSpecificContentSettings::GetForFrame(contents->GetPrimaryMainFrame());
  return settings && settings->HasContentSettingChangedViaPageInfo(permission.type);
}

platform::SystemPage* SystemPageOf(content::WebContents* contents) {
  const Tab* tab = Tab::FromWebContents(contents);
  return tab ? tab->system_page() : nullptr;
}

int PictureInPictureOf(content::WebContents* contents) {
  content::MediaSession* session =
      SystemPageOf(contents) ? nullptr : content::MediaSession::GetIfExists(contents);
  if (!session) {
    return BC_PICTURE_IN_PICTURE_NONE;
  }
  const std::vector<MediaSessionAction> actions = session->GetMediaSessionActionsSync();
  const auto info = session->GetMediaSessionInfoSync();
  if (info->picture_in_picture_state ==
      media_session::mojom::MediaPictureInPictureState::kInPictureInPicture) {
    return std::ranges::contains(actions, MediaSessionAction::kExitPictureInPicture)
               ? BC_PICTURE_IN_PICTURE_EXIT
               : BC_PICTURE_IN_PICTURE_NONE;
  }
  const bool playing =
      info->playback_state == media_session::mojom::MediaPlaybackState::kPlaying;
  return playing && std::ranges::contains(actions, MediaSessionAction::kEnterPictureInPicture)
             ? BC_PICTURE_IN_PICTURE_ENTER
             : BC_PICTURE_IN_PICTURE_NONE;
}

net::X509Certificate* CertificateOf(content::WebContents* contents) {
  if (SystemPageOf(contents)) {
    return nullptr;
  }
  content::NavigationEntry* entry = contents->GetController().GetVisibleEntry();
  return entry ? entry->GetSSL().certificate.get() : nullptr;
}

const char* KeyOf(ContentSettingsType type) {
  const content_settings::WebsiteSettingsInfo* info =
      content_settings::WebsiteSettingsRegistry::GetInstance()->Get(type);
  return info ? info->name().c_str() : "";
}

int AdBlockingOf(content::WebContents* contents) {
  const std::optional<bool> on = AdBlockingOnSite(contents);
  return !on ? BC_AD_BLOCKING_NONE : *on ? BC_AD_BLOCKING_ON : BC_AD_BLOCKING_OFF;
}

int DeveloperModeOf(content::WebContents* contents) {
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  const GURL& url = contents->GetLastCommittedURL();
  if (!developer_mode::Switchable(profile, url)) {
    return BC_DEVELOPER_MODE_NONE;
  }
  return developer_mode::On(profile, url) ? BC_DEVELOPER_MODE_ON : BC_DEVELOPER_MODE_OFF;
}

}

void SiteControls::Open(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  if (!contents) {
    return;
  }
  Shown().reset();
  Shown() = base::WrapUnique(new SiteControls(contents));
}

void SiteControls::Close() {
  Shown().reset();
}

void SiteControls::SetPermission(bc_id tab, int type, int value) {
  SiteControls* controls = ShownFor(tab);
  if (!controls || !controls->page_info_) {
    return;
  }
  auto permission =
      std::ranges::find(controls->permissions_, static_cast<ContentSettingsType>(type),
                        &PageInfo::PermissionInfo::type);
  const auto* delegate =
      permission != controls->permissions_.end() ? DelegateFor(permission->type) : nullptr;
  if (!delegate || value < 0 || value > BC_SITE_ASK ||
      !(ChoicesFor(*delegate, *controls->ui_delegate_, *permission) & (1u << value))) {
    return;
  }
  std::optional<PermissionSetting> setting;
  if (value != BC_SITE_ASK || !delegate->IsUndecided(permission->default_setting)) {
    setting = delegate->ToPermissionSetting(value == BC_SITE_ALLOW   ? CONTENT_SETTING_ALLOW
                                            : value == BC_SITE_BLOCK ? CONTENT_SETTING_BLOCK
                                                                     : CONTENT_SETTING_ASK);
  }
  const ContentSettingsType kind = permission->type;
  const std::optional<url::Origin> origin = permission->requesting_origin;
  if (kind == ContentSettingsType::NOTIFICATIONS && value != BC_SITE_ASK &&
      PermissionQuestion::Quiet(tab)) {
    PermissionQuestion::Answer(
        tab, value == BC_SITE_ALLOW ? BC_PERMISSION_ALLOW : BC_PERMISSION_BLOCK);
  }
  controls->page_info_->OnSitePermissionChanged(kind, setting, origin, false);
  if (kind == ContentSettingsType::POPUPS && value == BC_SITE_ALLOW) {
    OpenBlockedPopups(controls->web_contents());
    PopupsChanged(controls->web_contents());
  }
}

void SiteControls::PopupsChanged(content::WebContents* contents) {
  if (!contents) {
    return;
  }
  const bc_id tab = Tab::IdOf(contents);
  if (TheMarks().Set(tab, PopupsBlockedIn(contents)) && Host().tab_popups_blocked) {
    Host().tab_popups_blocked(Host().context, tab, TheMarks().Blocked(tab));
  }
  PageChanged(tab);
}

void SiteControls::RemoveDevice(bc_id tab, size_t index) {
  SiteControls* controls = ShownFor(tab);
  if (!controls || !controls->page_info_ || index >= controls->devices_.size()) {
    return;
  }
  const PageInfoUI::ChosenObjectInfo& device = *controls->devices_[index];
  if (device.chooser_object->source == content_settings::SettingSource::kPolicy) {
    return;
  }
  const base::Value value(device.chooser_object->value.Clone());
  controls->page_info_->OnSiteChosenObjectDeleted(*device.ui_info, value);
}

void SiteControls::Reset(bc_id tab) {
  SiteControls* controls = ShownFor(tab);
  if (!controls || !controls->page_info_) {
    return;
  }
  const PermissionInfoList permissions = controls->permissions_;
  for (const PageInfo::PermissionInfo& permission : permissions) {
    if (Resettable(*controls->ui_delegate_, permission)) {
      controls->page_info_->OnSitePermissionChanged(permission.type, std::nullopt,
                                                    permission.requesting_origin,
                                                    false);
    }
  }
}

void SiteControls::PageChanged(bc_id tab) {
  if (SiteControls* controls = ShownFor(tab)) {
    controls->Read();
  }
}

void SiteControls::LoginsChanged(Profile* profile) {
  SiteControls* controls = Shown().get();
  if (controls && Profile::FromBrowserContext(controls->web_contents()->GetBrowserContext())
                          ->GetOriginalProfile() == profile) {
    controls->Changed();
  }
}

void SiteControls::SetAdBlocking(bc_id tab, bool on) {
  SiteControls* controls = ShownFor(tab);
  if (!controls || SystemPageOf(controls->web_contents())) {
    return;
  }
  SetAdBlockingOnSite(controls->web_contents(), on);
  controls->Changed();
}

void SiteControls::PictureInPicture(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  content::MediaSession* session =
      contents ? content::MediaSession::GetIfExists(contents) : nullptr;
  switch (contents ? PictureInPictureOf(contents) : BC_PICTURE_IN_PICTURE_NONE) {
    case BC_PICTURE_IN_PICTURE_ENTER:
      session->EnterPictureInPicture();
      break;
    case BC_PICTURE_IN_PICTURE_EXIT:
      session->ExitPictureInPicture();
      break;
  }
}

void SiteControls::ShowCertificate(bc_id tab) {
  content::WebContents* contents = Tab::FromId(tab);
  net::X509Certificate* certificate = contents ? CertificateOf(contents) : nullptr;
  if (certificate) {
    ShowCertificateViewer(contents, contents->GetTopLevelNativeWindow(), certificate,
                          CertificateViewerEntrypoint::kPageInfo);
  }
}

SiteControls::SiteControls(content::WebContents* contents)
    : content::WebContentsObserver(contents), tab_(Tab::IdOf(contents)) {
  if (Window* window = Window::Showing(tab_)) {
    window_ = window->id();
    window->ShowEveryExtensionAction(true);
  }
  actions_.Observe(extensions::ExtensionActionDispatcher::Get(contents->GetBrowserContext()));
  Read();
}

SiteControls::~SiteControls() {
  if (NativeAdBlock()) {
    StopWatchingNativeAdBlocked();
  }
  if (Window* window = Window::FromId(window_)) {
    window->ShowEveryExtensionAction(false);
  }
}

void SiteControls::Read() {
  platform::SystemPage* page = SystemPageOf(web_contents());
  const GURL url = page ? page->url() : web_contents()->GetLastCommittedURL();
  url_ = url;
  page_info_.reset();
  permissions_.clear();
  ui_delegate_ = std::make_unique<ChromePageInfoUiDelegate>(web_contents(), url);
  site_ = base::UTF16ToUTF8(url_formatter::FormatUrlForSecurityDisplay(
      url, url_formatter::SchemeDisplay::OMIT_CRYPTOGRAPHIC));
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  system_engine_ = system_engine::Remembered(profile, url) && system_engine::Allowed(tab_);
  system_engine_offered_ =
      !system_engine_ && !page && system_engine::Allowed(tab_) &&
      (MediaUnsupported(web_contents()) || system_engine::NoteClosed(profile, url));
  if (page) {
    connection_ = page->secure() ? BC_CONNECTION_SECURE : BC_CONNECTION_NOT_SECURE;
    connection_summary_ = l10n_util::GetStringUTF16(
        page->secure() ? IDS_PAGE_INFO_SECURE_SUMMARY : IDS_PAGE_INFO_NOT_SECURE_SUMMARY);
  } else if (PageInfo::IsFileOrInternalPage(url)) {
    connection_ = BC_CONNECTION_INTERNAL;
    connection_summary_ = l10n_util::GetStringUTF16(
        url.SchemeIsFile() ? IDS_PAGE_INFO_FILE_PAGE : IDS_PAGE_INFO_INTERNAL_PAGE);
  } else {
    page_info_ = std::make_unique<PageInfo>(
        std::make_unique<ChromePageInfoDelegate>(web_contents()), web_contents(), url);
    page_info_->InitializeUiState(this, base::DoNothing());
  }
  if (NativeAdBlock()) {
    native_blocked_ = -1;
    WatchNativeAdBlocked(web_contents(), base::BindRepeating(&SiteControls::NativeAdBlocked,
                                                             weak_factory_.GetWeakPtr()));
  }
  Changed();
}

void SiteControls::SetPermissionInfo(const PermissionInfoList& permission_info_list,
                                     ChosenObjectInfoList chosen_object_info_list) {
  permissions_ = permission_info_list;
  if (PermissionQuestion::Quiet(tab_) &&
      std::ranges::find(permissions_, ContentSettingsType::NOTIFICATIONS,
                        &PageInfo::PermissionInfo::type) == permissions_.end()) {
    PageInfo::PermissionInfo notifications;
    notifications.type = ContentSettingsType::NOTIFICATIONS;
    notifications.source = content_settings::SettingSource::kUser;
    notifications.default_setting =
        HostContentSettingsMapFactory::GetForProfile(web_contents()->GetBrowserContext())
            ->GetDefaultPermissionSetting(ContentSettingsType::NOTIFICATIONS, nullptr);
    permissions_.push_back(std::move(notifications));
  }
  devices_ = std::move(chosen_object_info_list);
  Changed();
}

void SiteControls::SetIdentityInfo(const IdentityInfo& identity_info) {
  const std::unique_ptr<SecurityDescription> description = GetSecurityDescription(identity_info);
  connection_summary_ = description ? description->summary : std::u16string();
  connection_ = identity_info.identity_status == PageInfo::SITE_IDENTITY_STATUS_INTERNAL_PAGE
                    ? BC_CONNECTION_INTERNAL
                : description && description->summary_style == SecuritySummaryColor::GREEN
                    ? BC_CONNECTION_SECURE
                    : BC_CONNECTION_NOT_SECURE;
  Changed();
}

void SiteControls::PrimaryPageChanged(content::Page& page) {
  if (!SystemPageOf(web_contents())) {
    Read();
  }
}

void SiteControls::MediaStartedPlaying(const MediaPlayerInfo& info,
                                       const content::MediaPlayerId& id) {
  Changed();
}

void SiteControls::MediaStoppedPlaying(const MediaPlayerInfo& info,
                                       const content::MediaPlayerId& id,
                                       MediaStoppedReason reason) {
  Changed();
}

void SiteControls::MediaPictureInPictureChanged(bool is_picture_in_picture) {
  Changed();
}

void SiteControls::WebContentsDestroyed() {
  Close();
}

void SiteControls::OnExtensionActionUpdated(extensions::ExtensionAction* action,
                                            content::WebContents* contents,
                                            content::BrowserContext* context) {
  if (contents == web_contents() && IsAdBlocker(action->extension_id())) {
    Changed();
  }
}

void SiteControls::NativeAdBlocked(int blocked) {
  native_blocked_ = blocked;
  Changed();
}

void SiteControls::OnShuttingDown() {
  actions_.Reset();
}

void SiteControls::Changed() {
  if (reporting_) {
    return;
  }
  reporting_ = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&SiteControls::Report, weak_factory_.GetWeakPtr()));
}

void SiteControls::Report() {
  reporting_ = false;
  if (!Host().tab_site_controls) {
    return;
  }
  Passwords* passwords =
      Passwords::Of(Profile::FromBrowserContext(web_contents()->GetBrowserContext()));
  if (passwords && !passwords->ready()) {
    return;
  }
  const int ad_blocking =
      SystemPageOf(web_contents()) ? BC_AD_BLOCKING_NONE : AdBlockingOf(web_contents());
  if (ad_blocking == BC_AD_BLOCKING_ON && NativeAdBlock() && native_blocked_ < 0) {
    return;
  }
  const std::vector<Passwords::Login> logins =
      passwords ? passwords->ForPage(url_) : std::vector<Passwords::Login>();
  const std::vector<bc_login> c_logins = Passwords::ToC(logins);
  std::vector<std::string> names;
  std::vector<std::string> states;
  std::vector<bc_site_permission> permissions;
  bool resettable = false;
  for (const PageInfo::PermissionInfo& permission : permissions_) {
    const auto* delegate = DelegateFor(permission.type);
    if (!delegate || !Differs(web_contents(), permission)) {
      continue;
    }
    names.push_back(base::UTF16ToUTF8(PageInfoUI::PermissionTypeToUIString(permission.type)));
    states.push_back(base::UTF16ToUTF8(
        PageInfoUI::PermissionStateToUIString(ui_delegate_.get(), permission)));
    permissions.push_back({
        .type = static_cast<int>(permission.type),
        .value = ValueOf(*delegate, permission.setting.value_or(permission.default_setting)),
        .choices = ChoicesFor(*delegate, *ui_delegate_, permission) |
                   (Embargoed(web_contents(), url_, permission) ? BC_SITE_EMBARGOED : 0u),
        .key = KeyOf(permission.type),
    });
    resettable |= Resettable(*ui_delegate_, permission);
  }
  for (size_t i = 0; i < permissions.size(); ++i) {
    permissions[i].name = names[i].c_str();
    permissions[i].state = states[i].c_str();
  }
  std::vector<std::string> device_names;
  std::vector<std::string> device_kinds;
  std::vector<bc_site_device> devices;
  for (const std::unique_ptr<PageInfoUI::ChosenObjectInfo>& device : devices_) {
    permissions::ObjectPermissionContextBase* context =
        page_info_ ? page_info_->GetChooserContextFromUIInfo(*device->ui_info) : nullptr;
    device_names.push_back(context ? base::UTF16ToUTF8(context->GetObjectDisplayNameForUI(
                                         device->chooser_object->value))
                                   : std::string());
    device_kinds.push_back(
        base::UTF16ToUTF8(l10n_util::GetStringUTF16(device->ui_info->description_string_id)));
    devices.push_back({
        .type = DeviceTypeOf(device->ui_info->content_settings_type),
        .removable = device->chooser_object->source != content_settings::SettingSource::kPolicy,
    });
  }
  for (size_t i = 0; i < devices.size(); ++i) {
    devices[i].name = device_names[i].c_str();
    devices[i].kind = device_kinds[i].c_str();
  }
  const std::string connection = base::UTF16ToUTF8(connection_summary_);
  std::string ad_blocked;
  if (ad_blocking == BC_AD_BLOCKING_ON) {
    ad_blocked = !NativeAdBlock()      ? AdBlockedOn(web_contents())
                 : native_blocked_ > 0 ? base::NumberToString(native_blocked_)
                                       : std::string();
  }
  const std::string reset =
      resettable ? base::UTF16ToUTF8(l10n_util::GetPluralStringFUTF16(
                       IDS_PAGE_INFO_RESET_PERMISSIONS, static_cast<int>(permissions.size())))
                 : std::string();
  const bc_site_controls controls = {
      .site = site_.c_str(),
      .connection = connection_,
      .connection_summary = connection.c_str(),
      .permissions = permissions.data(),
      .count = permissions.size(),
      .reset = reset.c_str(),
      .picture_in_picture = PictureInPictureOf(web_contents()),
      .certificate = CertificateOf(web_contents()) != nullptr,
      .system_engine = system_engine_,
      .system_engine_offered = system_engine_offered_,
      .logins = c_logins.data(),
      .login_count = c_logins.size(),
      .ad_blocking = ad_blocking,
      .ad_blocked = ad_blocked.c_str(),
      .developer_mode = DeveloperModeOf(web_contents()),
      .devices = devices.data(),
      .device_count = devices.size(),
  };
  Host().tab_site_controls(Host().context, tab_, &controls);
}

}
