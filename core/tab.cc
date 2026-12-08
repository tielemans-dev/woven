#include "browser_core/tab.h"

#include <algorithm>
#include <cstdio>
#include <map>
#include <set>
#include <string>
#include <utility>

#include "base/auto_reset.h"
#include "base/barrier_callback.h"
#include "base/barrier_closure.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/ref_counted_memory.h"
#include "base/memory/ptr_util.h"
#include "base/no_destructor.h"
#include "base/strings/stringprintf.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "browser_core/agent_autofill.h"
#include "browser_core/agent_space_page.h"
#include "browser_core/arrange.h"
#include "browser_core/autofill_menu.h"
#include "browser_core/boosts.h"
#include "browser_core/card_video.h"
#include "browser_core/dialog_keys.h"
#include "browser_core/favorites.h"
#include "browser_core/focus_leaving.h"
#include "browser_core/forget_pages.h"
#include "browser_core/handed.h"
#include "browser_core/held_keys.h"
#include "browser_core/host.h"
#include "browser_core/leave_dialog.h"
#include "browser_core/link_target.h"
#include "browser_core/page_press.h"
#include "browser_core/page_translate.h"
#include "browser_core/password_offer.h"
#include "browser_core/pinned_url.h"
#include "browser_core/platform/keyboard.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/point.h"
#include "browser_core/profiles.h"
#include "browser_core/script_dialog.h"
#include "browser_core/session.h"
#include "browser_core/shortcut_key.h"
#include "browser_core/developer_mode.h"
#include "browser_core/drm_request.h"
#include "browser_core/site_controls.h"
#include "browser_core/space.h"
#include "browser_core/system_engine.h"
#include "browser_core/tile.h"
#include "browser_core/top_bar_probe.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/favicon/favicon_service_factory.h"
#include "chrome/browser/history/history_service_factory.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/media/webrtc/media_capture_devices_dispatcher.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/navigator/browser_navigator.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/recently_audible_helper.h"
#include "chrome/browser/ui/tab_sharing/tab_sharing_infobar_delegate.h"
#include "chrome/browser/ui/tabs/tab_muted_utils.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/error_page/content/browser/net_error_auto_reloader.h"
#include "components/favicon/content/content_favicon_driver.h"
#include "components/favicon/core/favicon_service.h"
#include "components/favicon_base/favicon_types.h"
#include "components/favicon_base/select_favicon_frames.h"
#include "components/history/core/browser/history_service.h"
#include "components/history/core/browser/history_types.h"
#include "components/infobars/content/content_infobar_manager.h"
#include "components/infobars/core/infobar.h"
#include "components/input/native_web_keyboard_event.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/performance_manager/public/performance_manager.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/dom_storage_context.h"
#include "content/public/browser/favicon_status.h"
#include "content/public/browser/focused_node_details.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_details.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/reload_type.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/storage_partition.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_user_data.h"
#include "content/public/browser/web_contents_view_delegate.h"
#include "content/public/common/drop_data.h"
#include "content/public/common/result_codes.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "net/base/registry_controlled_domains/registry_controlled_domain.h"
#include "services/data_decoder/public/cpp/decode_image.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/common/input/web_mouse_event.h"
#include "third_party/blink/public/mojom/frame/sudden_termination_disabler_type.mojom-shared.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "ui/events/keycodes/dom/dom_key.h"
#include "ui/events/keycodes/dom/keycode_converter.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/favicon_size.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/gfx/image/image_skia_rep.h"
#include "ui/gfx/skia_span_util.h"
#include "url/gurl.h"

namespace browser_core {

namespace {

constexpr int kFaviconPixels = 32;

bool SamePixels(const SkBitmap& a, const SkBitmap& b) {
  if (a.drawsNothing() || b.drawsNothing() || a.info() != b.info()) {
    return false;
  }
  const base::span<const uint8_t> a_bytes = gfx::SkPixmapToSpan(a.pixmap());
  const base::span<const uint8_t> b_bytes = gfx::SkPixmapToSpan(b.pixmap());
  const size_t row = a.info().minRowBytes();
  for (size_t y = 0; y < static_cast<size_t>(a.height()); ++y) {
    if (a_bytes.subspan(y * a.rowBytes(), row) != b_bytes.subspan(y * b.rowBytes(), row)) {
      return false;
    }
  }
  return true;
}

struct ListedPage {
  int offset;
  GURL url;
  std::string spec;
  std::string title;
  scoped_refptr<base::RefCountedMemory> favicon;
};

struct ListedFavicon {
  size_t at;
  favicon_base::FaviconRawBitmapResult result;
};

void ReportHistory(bc_id tab,
                   bool forward,
                   std::vector<ListedPage> pages,
                   std::vector<ListedFavicon> favicons) {
  if (!Host().tab_history) {
    return;
  }
  for (const ListedFavicon& favicon : favicons) {
    if (favicon.result.is_valid()) {
      pages[favicon.at].favicon = favicon.result.bitmap_data;
    }
  }
  std::vector<bc_history_entry> entries;
  for (const ListedPage& page : pages) {
    entries.push_back({page.offset, page.spec.c_str(), page.title.c_str(),
                       page.favicon ? page.favicon->data() : nullptr,
                       page.favicon ? page.favicon->size() : 0});
  }
  Host().tab_history(Host().context, tab, forward, entries.data(), entries.size());
}

bool& CapturesStopped() {
  static bool stopped = false;
  return stopped;
}

std::map<bc_id, std::unique_ptr<Tab>>& Tabs() {
  static base::NoDestructor<std::map<bc_id, std::unique_ptr<Tab>>> tabs;
  return *tabs;
}

void LogFullScreenAsked(bool entered) {
  fprintf(stderr, "browser: full screen %s asked at %.1f ms\n", entered ? "enter" : "exit",
          base::TimeTicks::Now().since_origin().InMillisecondsF());
}

bool Died(base::TerminationStatus status) {
  switch (status) {
    case base::TERMINATION_STATUS_ABNORMAL_TERMINATION:
    case base::TERMINATION_STATUS_PROCESS_WAS_KILLED:
    case base::TERMINATION_STATUS_PROCESS_CRASHED:
    case base::TERMINATION_STATUS_LAUNCH_FAILED:
    case base::TERMINATION_STATUS_OOM:
    case base::TERMINATION_STATUS_EVICTED_FOR_MEMORY:
      return true;
    default:
      return false;
  }
}

Tab* g_waking = nullptr;

class TabLink : public content::WebContentsUserData<TabLink> {
 public:
  bc_id id() const { return id_; }

 private:
  friend class content::WebContentsUserData<TabLink>;

  TabLink(content::WebContents* contents, bc_id id)
      : content::WebContentsUserData<TabLink>(*contents), id_(id) {}

  const bc_id id_;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(TabLink);

std::set<bc_id>& PageFocused() {
  static base::NoDestructor<std::set<bc_id>> tabs;
  return *tabs;
}

void Forget(bc_id id) {
  PageFocused().erase(id);
  auto it = Tabs().find(id);
  if (it == Tabs().end()) {
    return;
  }
  std::unique_ptr<Tab> tab = std::move(it->second);
  Tabs().erase(it);
  handed::Left(id);
  base::SingleThreadTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, std::move(tab));
}

TabSharingInfoBarDelegate* ShareInsteadInfoBar(content::WebContents* contents) {
  auto* manager = contents ? infobars::ContentInfoBarManager::FromWebContents(contents) : nullptr;
  if (!manager) {
    return nullptr;
  }
  for (infobars::InfoBar* infobar : manager->infobars()) {
    if (infobar->delegate()->GetIdentifier() !=
        infobars::InfoBarDelegate::TAB_SHARING_INFOBAR_DELEGATE) {
      continue;
    }
    auto* sharing = static_cast<TabSharingInfoBarDelegate*>(infobar->delegate());
    constexpr auto kInstead = TabSharingInfoBarDelegate::kShareThisTabInstead;
    return (sharing->GetButtons() & kInstead) && sharing->IsButtonEnabled(kInstead) ? sharing
                                                                                    : nullptr;
  }
  return nullptr;
}

}

bc_id Tab::IdOf(content::WebContents* contents) {
  if (const TabLink* link = TabLink::FromWebContents(contents)) {
    return link->id();
  }
  if (g_waking && !g_waking->web_contents()) {
    g_waking->Attach(contents);
    return g_waking->id_;
  }
  const bc_id id = NewId();
  Tab* tab = (Tabs()[id] = base::WrapUnique(
                  new Tab(id, Profile::FromBrowserContext(contents->GetBrowserContext()))))
                 .get();
  tab->Attach(contents);
  return id;
}

Tab* Tab::FromWebContents(content::WebContents* contents) {
  const TabLink* link = contents ? TabLink::FromWebContents(contents) : nullptr;
  return link ? Get(link->id()) : nullptr;
}

Tab* Tab::Get(bc_id id) {
  auto it = Tabs().find(id);
  return it == Tabs().end() ? nullptr : it->second.get();
}

content::WebContents* Tab::FromId(bc_id id) {
  const Tab* tab = Get(id);
  return tab ? tab->web_contents() : nullptr;
}

void Tab::LinkTargetChanged(BrowserWindowInterface* browser,
                            content::WebContents* source,
                            const GURL& url) {
  if (Window::ForBrowser(browser)) {
    Get(IdOf(source))->ReportLinkTarget(url);
  }
}

bool Tab::LinkDragged(content::WebContents* contents,
                      content::PageLinkDrag phase,
                      const content::DropData& data,
                      const gfx::PointF& point) {
  Tab* tab = FromWebContents(contents);
  if (!tab || !Host().tab_link_dragged) {
    return false;
  }
  if (phase == content::PageLinkDrag::kLeft) {
    Host().tab_link_dragged(Host().context, tab->id_, BC_LINK_DRAG_LEFT, "", 0, 0);
    return false;
  }
  if (data.url_infos.empty() || !data.url_infos.front().url.SchemeIsHTTPOrHTTPS()) {
    return false;
  }
  const int dragged =
      phase == content::PageLinkDrag::kDrop ? BC_LINK_DRAG_DROP : BC_LINK_DRAG_OVER;
  const gfx::PointF at = platform::LaidOutPagePoint(contents->GetNativeView(), point);
  return Host().tab_link_dragged(Host().context, tab->id_, dragged,
                                 data.url_infos.front().url.spec().c_str(), at.x(), at.y());
}

std::vector<Tab*> Tab::All() {
  std::vector<Tab*> all;
  for (auto& [id, tab] : Tabs()) {
    all.push_back(tab.get());
  }
  return all;
}

void PageInFieldsSpacesChanged() {
  Tab::InFieldsMayChange();
}

void Tab::InFieldsMayChange() {
  for (bc_id id : std::set<bc_id>(PageFocused())) {
    if (Tab* tab = Get(id)) {
      tab->UpdateInField();
    }
  }
}

bc_id Tab::Restore(Profile* profile, const SavedTab& saved) {
  return profile ? Make(profile, std::string(), saved) : 0;
}

bc_id Tab::Restore(const std::string& dir, const SavedTab& saved) {
  if (Profile* profile = ProfileFor(dir)) {
    return Make(profile, std::string(), saved);
  }
  return ProfileExpected(dir) ? Make(nullptr, dir, saved) : 0;
}

std::vector<bc_id> Tab::ProfileArrived(const std::string& dir, Profile* profile) {
  std::vector<bc_id> arrived;
  for (auto& [id, tab] : Tabs()) {
    if (dir.empty() || tab->waiting_for_ != dir) {
      continue;
    }
    tab->waiting_for_.clear();
    if (profile) {
      tab->profile_ = profile->GetWeakPtr();
    }
    tab->TakeStorage(std::exchange(tab->waiting_storage_, std::string()));
    tab->StateChanged();
    tab->FindFavicon(tab->Url());
    arrived.push_back(id);
  }
  return arrived;
}

bc_id Tab::Make(Profile* profile, const std::string& waiting_for, const SavedTab& saved) {
  if (saved.history.empty()) {
    return 0;
  }
  const bc_id id = NewId();
  Tab* tab = (Tabs()[id] = base::WrapUnique(new Tab(id, profile))).get();
  tab->waiting_for_ = waiting_for;
  SavedTab& unloaded = tab->unloaded_.emplace();
  unloaded.history = saved.history;
  unloaded.current = std::clamp(saved.current, 0, static_cast<int>(saved.history.size()) - 1);
  unloaded.muted = saved.muted;
  tab->TakeStorage(saved.session_storage);
  tab->name_ = saved.name;
  tab->icon_ = saved.icon;
  if (!saved.last_seen.is_null()) {
    tab->last_seen_ = saved.last_seen;
  }
  LOG(ERROR) << "browser: tab " << id << " without its page";
  tab->StateChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Tab::ReportTitle, tab->weak_factory_.GetWeakPtr()));
  tab->FindFavicon(tab->Url());
  return id;
}

void Tab::TakeStorage(const std::string& storage) {
  if (storage.empty() || std::ranges::any_of(All(), [&](const Tab* other) {
        return other != this && other->SessionStorageId() == storage;
      })) {
    return;
  }
  if (!profile()) {
    waiting_storage_ = storage;
    return;
  }
  storage_ =
      profile()->GetDefaultStoragePartition()->GetDOMStorageContext()->RecreateSessionStorage(
          storage);
  storage_->SetShouldPersist(true);
}

Tab::Tab(bc_id id, Profile* profile)
    : id_(id), profile_(profile ? profile->GetWeakPtr() : nullptr) {}

std::string Tab::profile_dir() const {
  return waiting_for_.empty() ? DirOf(profile()) : waiting_for_;
}

Tab::~Tab() = default;

void Tab::Attach(content::WebContents* contents) {
  Observe(contents);
  if (contents->CompletedFirstVisuallyNonEmptyPaint()) {
    background_.Changed(contents->GetBackgroundColor(), false, base::TimeTicks::Now());
  }
  TabLink::CreateForWebContents(contents, id_);
  if (!capture_observation_.IsObserving() && !CapturesStopped() &&
      !browser_shutdown::HasShutdownStarted()) {
    capture_observation_.Observe(
        MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator().get());
  }
  media_observer_.reset();
  infobar_observation_.Reset();
  ScriptDialogs::Attach(contents);
  PagePresses::CreateForWebContents(contents, id_);
  TopBarProbe::CreateForWebContents(contents);
  Boosts::CreateForWebContents(contents, id_);
  Arrange::CreateForWebContents(contents, id_);
  PagePoint::CreateForWebContents(contents, id_);
  PageTranslate::CreateForWebContents(contents, id_);
  ObserveHelpers();
  if (contents->IsLoading() || contents->GetController().GetPendingEntry()) {
    user_load_.Joined(
        performance_manager::PerformanceManager::GetPrimaryPageNodeForWebContents(contents),
        contents->GetVisibility() == content::Visibility::VISIBLE, IsAgentTab(contents));
  }
  ReportStateSoon();
}

void Tab::ObserveHelpers() {
  content::WebContents* contents = web_contents();
  if (!favicon_observation_.IsObserving()) {
    if (auto* driver = favicon::ContentFaviconDriver::FromWebContents(contents)) {
      favicon_observation_.Observe(driver);
    }
  }
  if (!audible_subscription_) {
    if (auto* audible = RecentlyAudibleHelper::FromWebContents(contents)) {
      audible_subscription_ = audible->RegisterRecentlyAudibleChangedCallback(
          base::IgnoreArgs<bool>(
              base::BindRepeating(&Tab::ReportStateSoon, base::Unretained(this))));
    }
  }
  if (!infobar_observation_.IsObserving()) {
    if (auto* infobars = infobars::ContentInfoBarManager::FromWebContents(contents)) {
      infobar_observation_.Observe(infobars);
    }
  }
  AutofillMenu::Watch(contents);
  PasswordOffer::WatchKey(contents);
  if (auto* translate = PageTranslate::FromWebContents(contents)) {
    translate->ObserveDriver();
  }
}

void Tab::HelpersArrived(content::WebContents* contents) {
  if (Tab* tab = FromWebContents(contents)) {
    tab->ObserveHelpers();
  }
}

std::vector<content::WebContents*> Tab::Pages() {
  std::vector<content::WebContents*> pages;
  for (const auto& [id, tab] : Tabs()) {
    if (content::WebContents* contents = tab->web_contents()) {
      pages.push_back(contents);
    }
  }
  return pages;
}

GURL Tab::PointerLink(bc_id id) {
  const Tab* tab = Get(id);
  return tab ? tab->link_target_ : GURL();
}

void Tab::StopHearingCaptures() {
  CapturesStopped() = true;
  for (const auto& [id, tab] : Tabs()) {
    tab->capture_observation_.Reset();
  }
}

bool Tab::Loaded(bc_id id) {
  content::WebContents* contents = FromId(id);
  if (!contents) {
    return false;
  }
  const Tab* tab = FromWebContents(contents);
  return tab->system_page_ || (!contents->GetController().NeedsReload() && !tab->waiting_);
}

GURL Tab::PageUrl(content::WebContents* contents) {
  if (const Tab* tab = FromWebContents(contents); tab && tab->system_page_) {
    return tab->system_page_->url();
  }
  if (const Tab* tab = FromWebContents(contents); tab && tab->waiting_) {
    return tab->waiting_->url;
  }
  content::NavigationEntry* entry = contents->GetController().GetLastCommittedEntry();
  return entry && !entry->IsInitialEntry() ? entry->GetURL() : contents->GetVisibleURL();
}

gfx::NativeView Tab::PageViewOf(content::WebContents* contents) {
  const Tab* tab = FromWebContents(contents);
  return tab && tab->system_page_ ? tab->system_page_->view() : contents->GetNativeView();
}

void Tab::FocusPage(content::WebContents* contents) {
  if (Tab* tab = FromWebContents(contents); tab && tab->system_page_) {
    tab->system_page_->Focus();
  } else {
    contents->Focus();
  }
}

void Tab::FocusPageEnd(content::WebContents* contents, bool last) {
  if (Tab* tab = FromWebContents(contents); tab && tab->system_page_) {
    tab->system_page_->FocusEnd(last);
  } else {
    contents->FocusThroughTabTraversal(last);
  }
}

bool Tab::AskAppAboutKey(bool (*callback)(void*, bc_id, const bc_key*),
                         bc_id tab,
                         const input::NativeWebKeyboardEvent& event,
                         bool editing) {
  if (!callback || event.GetType() != blink::WebInputEvent::Type::kRawKeyDown ||
      event.skip_if_unhandled) {
    dialog_keys::KeyGate(event, !callback                 ? "let go: no callback"
                                : event.skip_if_unhandled ? "let go: skip_if_unhandled"
                                                          : "let go: not a key going down");
    return false;
  }
  uint32_t modifiers = 0;
  bool split_key = false;
  const std::string name = KeyName(event, &modifiers, &split_key);
  const int command =
      BUILDFLAG(IS_MAC) ? blink::WebInputEvent::kMetaKey : blink::WebInputEvent::kControlKey;
  const std::string latin = (event.GetModifiers() & command) && !split_key
                                ? platform::LatinKey(event)
                                : std::string();
  const bc_key key = {name.c_str(), modifiers, editing, latin.c_str()};
  auto asking = held_keys::AskingAbout(tab, event);
  const bool used = callback(Host().context, tab, &key);
  dialog_keys::KeyGate(event,
                       used ? "asked the app, which used it" : "asked the app, which didn't");
  if (callback == Host().tab_key_unhandled) {
    held_keys::Answered(tab, event, used);
  }
  return used;
}

std::string Tab::KeyName(const input::NativeWebKeyboardEvent& event,
                         uint32_t* modifiers,
                         bool* split_key) {
  const int held = event.GetModifiers();
  const HeldKeys keys = {.shift = (held & blink::WebInputEvent::kShiftKey) != 0,
                         .control = (held & blink::WebInputEvent::kControlKey) != 0,
                         .alt = (held & blink::WebInputEvent::kAltKey) != 0,
                         .meta = (held & blink::WebInputEvent::kMetaKey) != 0};
#if BUILDFLAG(IS_MAC)
  constexpr KeysPlatform kPlatform = KeysPlatform::kMac;
#elif BUILDFLAG(IS_WIN)
  constexpr KeysPlatform kPlatform = KeysPlatform::kWindows;
#else
  constexpr KeysPlatform kPlatform = KeysPlatform::kLinux;
#endif
  const std::string code =
      ui::KeycodeConverter::DomCodeToCodeString(static_cast<ui::DomCode>(event.dom_code));
  const std::string split =
      SplitKeysHeld(keys, kPlatform) ? SplitKeyName(code, platform::SplitLayoutOf(event))
      : TabKeysHeld(keys, kPlatform) ? TabKeyName(code, platform::TabKeysOf(event))
                                     : std::string();
  if (split_key) {
    *split_key = !split.empty();
  }
  const std::string name =
      ShortcutKeyName(ui::KeycodeConverter::DomKeyToKeyString(ui::DomKey(event.dom_key)),
                      event.windows_key_code, split, keys, BUILDFLAG(IS_MAC));
  *modifiers = 0;
  for (auto [web, flag] : {std::pair{blink::WebInputEvent::kShiftKey, BC_MODIFIER_SHIFT},
                           std::pair{blink::WebInputEvent::kControlKey, BC_MODIFIER_CONTROL},
                           std::pair{blink::WebInputEvent::kAltKey, BC_MODIFIER_ALT},
                           std::pair{blink::WebInputEvent::kMetaKey, BC_MODIFIER_META}}) {
    if (held & web) {
      *modifiers |= flag;
    }
  }
  return name;
}

GURL Tab::Url() const {
  if (web_contents()) {
    return PageUrl(web_contents());
  }
  return unloaded_ ? unloaded_->history[unloaded_->current].virtual_url() : GURL();
}

Tab::Captures Tab::captures() const {
  content::WebContents* contents = web_contents();
  if (!contents || system_page_) {
    return {};
  }
  const scoped_refptr<MediaStreamCaptureIndicator> capture =
      MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator();
  return {.camera = capture->IsCapturingVideo(contents),
          .microphone = capture->IsCapturingAudio(contents),
          .screen = capture->IsCapturingTab(contents) || capture->IsCapturingWindow(contents) ||
                    capture->IsCapturingDisplay(contents)};
}

bool Tab::At(const GURL& url) const {
  if (content::WebContents* contents = web_contents()) {
    content::NavigationEntry* entry =
        system_page_ || waiting_ ? nullptr : contents->GetController().GetLastCommittedEntry();
    const GURL requested =
        entry && !entry->IsInitialEntry() ? entry->GetOriginalRequestURL() : GURL();
    return AtPinnedUrl(url, PageUrl(contents), requested);
  }
  if (!unloaded_ || unloaded_->history.empty()) {
    return false;
  }
  const sessions::SerializedNavigationEntry& entry = unloaded_->history[unloaded_->current];
  return AtPinnedUrl(url, entry.virtual_url(), entry.original_request_url());
}

void Tab::ForgetPage() {
  const GURL url = Url();
  if (!url.is_valid()) {
    return;
  }
  Window::ForgetPage(id_, url);
  Profile* profile = this->profile();
  if (!profile || profile->IsOffTheRecord()) {
    return;
  }
  if (history::HistoryService* history =
          HistoryServiceFactory::GetForProfile(profile, ServiceAccessType::EXPLICIT_ACCESS)) {
    history->DeleteURLs({url});
  }
}

void Tab::KeepNothing() {
  if (forgetting_) {
    return;
  }
  forgetting_.emplace();
  forgetting_->Asked(Url());
  NoteKept();
}

void Tab::NoteKept() {
  content::WebContents* contents = web_contents();
  if (!forgetting_ || !contents) {
    return;
  }
  content::NavigationController& controller = contents->GetController();
  for (int i = 0; i < controller.GetEntryCount(); ++i) {
    const content::NavigationEntry* entry = controller.GetEntryAtIndex(i);
    for (const GURL& hop : entry->GetRedirectChain()) {
      forgetting_->Asked(hop);
    }
    forgetting_->Asked(entry->GetURL());
    forgetting_->Kept(entry->GetUniqueID());
  }
  if (const content::NavigationEntry* pending = controller.GetPendingEntry()) {
    forgetting_->Asked(pending->GetURL());
    forgetting_->Kept(pending->GetUniqueID());
  }
}

void Tab::ForgetKept() {
  if (const std::optional<PagesToForget> forgetting = std::exchange(forgetting_, std::nullopt)) {
    ForgetPages(*forgetting, profile(), id_);
  }
}

std::string Tab::SessionStorageId() const {
  if (content::WebContents* contents = web_contents()) {
    return contents->GetController().GetDefaultSessionStorageNamespace()->id();
  }
  return storage_ ? storage_->id() : waiting_storage_;
}

SavedTab Tab::Save() const {
  SavedTab saved = web_contents() ? SaveTab(*web_contents()) : unloaded_.value_or(SavedTab());
  saved.name = name_;
  saved.icon = icon_;
  saved.muted = muted();
  return saved;
}

bool Tab::ResetUnloadedTo(const GURL& pinned) {
  if (!unloaded_ || !ResetToPinnedUrl(unloaded_->history, unloaded_->current, pinned)) {
    return false;
  }
  StateChanged();
  ReportTitle();
  return true;
}

bool Tab::Repoint(const GURL& url, const std::u16string& title) {
  if (!unloaded_ || unloaded_->history.empty() || !url.is_valid()) {
    return false;
  }
  SavedTab& saved = *unloaded_;
  if (saved.history[saved.current].virtual_url() != url) {
    saved.history.resize(saved.current + 1);
    sessions::SerializedNavigationEntry& page = saved.history.emplace_back();
    page.set_index(static_cast<int>(saved.history.size()) - 1);
    page.set_virtual_url(url);
    page.set_original_request_url(url);
    page.set_transition_type(ui::PAGE_TRANSITION_LINK);
    page.set_timestamp(base::Time::Now());
    saved.current = page.index();
  }
  saved.history[saved.current].set_title(title);
  StateChanged();
  ReportTitle();
  FindFavicon(url);
  return true;
}

void Tab::Unload(base::OnceClosure then) {
  UnloadPage(false, std::move(then));
}

void Tab::UnloadPage(bool copied_back, base::OnceClosure then) {
  base::ScopedClosureRunner done(std::move(then));
  content::WebContents* contents = web_contents();
  tabs::TabInterface* in = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (!in || waiting_) {
    return;
  }
  TabStripModel* tabs = in->GetBrowserWindowInterface()->GetTabStripModel();
  if (browser_shutdown::IsTryingToQuit() || tabs->closing_all()) {
    return;
  }
  if (system_page_ && !copied_back) {
    // The system's engine holds this page's newest cookies and storage; copy
    // them back first so the page wakes signed in, in either engine.
    if (copying_back_) {
      return;
    }
    copying_back_ = true;
    system_engine::CopyPageBack(
        Profile::FromBrowserContext(contents->GetBrowserContext()), *system_page_,
        base::BindOnce(
            [](base::WeakPtr<Tab> tab, int page, base::ScopedClosureRunner done) {
              if (!tab) {
                return;
              }
              tab->copying_back_ = false;
              if (tab->system_page_ && tab->system_pages_ != page) {
                return;
              }
              tab->UnloadPage(true, done.Release());
            },
            weak_factory_.GetWeakPtr(), system_pages_, std::move(done)));
    return;
  }
  SavedTab saved = SaveTab(*contents);
  if (saved.history.empty()) {
    return;
  }
  unloaded_.emplace();
  unloaded_->history = std::move(saved.history);
  unloaded_->current = saved.current;
  unloaded_->muted = muted();
  storage_ = contents->GetController().GetDefaultSessionStorageNamespace();
  if (system_page_) {
    DropSystemPage();
  }
  if (std::exchange(crashed_, false)) {
    CoverChangedSoon();
  }
  ClearHang();
  reload_after_kill_.reset();
  focus_when_ready_ = false;
  net_error_ = 0;
  shown_on_.reset();
  {
    base::AutoReset<bool> unloading(&unloading_, true);
    ScriptDialogs::Cancel(contents);
    tabs->DetachAndDeleteWebContentsAt(tabs->GetIndexOfWebContents(contents));
  }
  storage_->SetShouldPersist(true);
  LOG(ERROR) << "browser: tab " << id_ << " without its page";
  StateChanged();
}

content::WebContents* Tab::Wake(Window& window) {
  if (web_contents() || !unloaded_ || !profile() || handed::KeepsATile(id_)) {
    return web_contents();
  }
  content::WebContents* contents = nullptr;
  {
    base::AutoReset<Tab*> waking(&g_waking, this);
    contents = window.RestoreTab(profile(), unloaded_->history, unloaded_->current,
                                 storage_.get());
  }
  if (!contents) {
    return nullptr;
  }
  storage_.reset();
  if (!web_contents()) {
    Attach(contents);
  }
  DCHECK_EQ(web_contents(), contents);
  handed::BoundHistory(id_);
  NoteKept();
  const bool muted = std::exchange(unloaded_, std::nullopt)->muted;
  if (muted) {
    SetMuted(true);
  }
  LOG(ERROR) << "browser: tab " << id_ << " has its page";
  Restored();
  return contents;
}

bool Tab::AsksBeforeLeaving() const {
  content::WebContents* contents = web_contents();
  if (!contents) {
    return false;
  }
  bool asks = false;
  contents->GetPrimaryMainFrame()->ForEachRenderFrameHost([&asks](content::RenderFrameHost* frame) {
    asks = asks || (frame->IsRenderFrameLive() &&
                    frame->GetSuddenTerminationDisablerState(
                        blink::mojom::SuddenTerminationDisablerType::kBeforeUnloadHandler));
  });
  return asks;
}

void Tab::Close() {
  if (web_contents()) {
    return;
  }
  ReportClosed();
  if (storage_) {
    storage_->SetShouldPersist(SessionKept());
  }
  Forget(id_);
}

void Tab::ReportClosed() {
  ForgetKept();
  if (const std::optional<bool> said = in_field_.Closed(); said && Host().tab_page_in_field) {
    Host().tab_page_in_field(Host().context, id_, *said);
  }
  Window::OnTabClosing(id_);
  if (Host().tab_closed) {
    Host().tab_closed(Host().context, id_);
  }
}

void Tab::Restored() {
  StateChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Tab::ReportTitle, weak_factory_.GetWeakPtr()));
  if (auto* driver = favicon::ContentFaviconDriver::FromWebContents(web_contents())) {
    driver->FetchFavicon(web_contents()->GetController().GetLastCommittedEntry()->GetURL(),
                         false);
  }
}

void Tab::LoadWhenShown(content::NavigationController::LoadURLParams load) {
  StopWaiting();
  waiting_ = std::make_unique<content::NavigationController::LoadURLParams>(std::move(load));
  StateChanged();
  FindFavicon(waiting_->url);
  FindTitle(waiting_->url);
}

void Tab::FindTitle(const GURL& url) {
  history::HistoryService* history =
      profile() ? HistoryServiceFactory::GetForProfile(profile(), ServiceAccessType::EXPLICIT_ACCESS)
                : nullptr;
  if (!history) {
    return;
  }
  history->QueryURL(
      url,
      base::BindOnce(
          [](base::WeakPtr<Tab> tab, const GURL& url, history::QueryURLResult result) {
            if (tab && tab->waiting_ && tab->waiting_->url == url && result.success &&
                !result.row.title().empty()) {
              tab->waiting_title_ = result.row.title();
              SessionChanged();
              tab->ReportTitle();
            }
          },
          weak_factory_.GetWeakPtr(), url),
      &history_tracker_);
}

void Tab::FindFavicon(const GURL& url) {
  favicon::FaviconService* service =
      profile() ? FaviconServiceFactory::GetForProfile(profile(), ServiceAccessType::EXPLICIT_ACCESS)
                : nullptr;
  if (!service) {
    return;
  }
  service->GetRawFaviconForPageURL(
      url, {favicon_base::IconType::kFavicon}, kFaviconPixels,
      true,
      base::BindOnce(
          [](base::WeakPtr<Tab> tab, const favicon_base::FaviconRawBitmapResult& result) {
            if (tab && !Loaded(tab->id_) && result.is_valid() && Host().tab_favicon_changed) {
              tab->favicon_shown_elsewhere_ = true;
              Host().tab_favicon_changed(Host().context, tab->id_, result.bitmap_data->data(),
                                         result.bitmap_data->size());
            }
          },
          weak_factory_.GetWeakPtr()),
      &favicon_tracker_);
}

void Tab::LoadWaiting() {
  if (!waiting_) {
    return;
  }
  const std::unique_ptr<content::NavigationController::LoadURLParams> load = std::move(waiting_);
  StopWaiting();
  web_contents()->GetController().LoadURLWithParams(*load);
  StateChanged();
}

void Tab::StopWaiting() {
  waiting_.reset();
  waiting_title_.clear();
  history_tracker_.TryCancelAll();
}

void Tab::SetPageMayClose(bool may) {
  if (page_may_close_ == may) {
    return;
  }
  page_may_close_ = may;
  if (web_contents()) {
    web_contents()->NotifyPreferencesChanged();
  }
}

void Tab::SetMuted(bool muted) {
  if (!web_contents()) {
    if (unloaded_) {
      unloaded_->muted = muted;
    }
    ReportStateSoon();
    return;
  }
  SetTabAudioMuted(web_contents(), muted, TabMutedReason::kAudioIndicator, std::string());
  if (system_page_) {
    system_page_->SetMuted(muted);
  }
}

bool Tab::UseSystemEngine(const GURL& url) {
  if (!url.SchemeIsHTTPOrHTTPS() || !system_engine::Allowed(id_)) {
    return false;
  }
  if (system_page_) {
    system_page_->Load(url);
    return true;
  }
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  std::unique_ptr<platform::SystemPage> page =
      platform::SystemPage::Create(system_engine::StoreOf(profile), url, this);
  if (!page) {
    return false;
  }
  StopWaiting();
  system_page_ = std::move(page);
  if (web_contents()->IsAudioMuted()) {
    system_page_->SetMuted(true);
  }
  content::NavigationController& history = web_contents()->GetController();
  content::NavigationEntry* entry = history.GetLastCommittedEntry();
  if (entry && !entry->IsInitialEntry() && !history.NeedsReload()) {
    web_contents()->Discard(base::DoNothing());
  }
  favicon_ = gfx::Image();
  ForgetMediaUnsupported(web_contents());
  EngineChanged();
  system_engine::CopyToSystemEngine(
      profile, url,
      base::BindOnce(
          [](base::WeakPtr<Tab> tab, int page, platform::StorageByOrigin storage) {
            if (tab && tab->system_page_ && tab->system_pages_ == page) {
              tab->system_page_->Start(std::move(storage));
            }
          },
          weak_factory_.GetWeakPtr(), ++system_pages_));
  return true;
}

void Tab::UseChromium(const GURL& url) {
  if (!system_page_) {
    return;
  }
  HandBack(url, [&] {
    if (url.is_valid()) {
      web_contents()->GetController().LoadURL(url, content::Referrer(), ui::PAGE_TRANSITION_LINK,
                                              std::string());
    }
  });
}

void Tab::Load(const GURL& url, base::FunctionRef<void()> load) {
  if (!system_page_) {
    load();
    return;
  }
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  if (url.SchemeIsHTTPOrHTTPS() &&
      (net::registry_controlled_domains::SameDomainOrHost(
           url, system_page_->url(), net::registry_controlled_domains::INCLUDE_PRIVATE_REGISTRIES) ||
       system_engine::Remembered(profile, url))) {
    system_page_->Load(url);
    return;
  }
  HandBack(url, load);
}

bool Tab::CanGoBack() {
  content::NavigationController& history = web_contents()->GetController();
  if (!system_page_) {
    return history.CanGoBack() && handed::MayStep(id_, -1);
  }
  if (system_page_->can_go_back()) {
    return true;
  }
  content::NavigationEntry* entry = history.GetLastCommittedEntry();
  if (!entry || entry->IsInitialEntry()) {
    return false;
  }
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  return !system_engine::Remembered(profile, entry->GetURL()) || history.CanGoBack();
}

bool Tab::CanGoForward() {
  return system_page_ ? system_page_->can_go_forward()
                      : web_contents()->GetController().CanGoForward() && handed::MayStep(id_, 1);
}

void Tab::GoBack() {
  content::NavigationController& history = web_contents()->GetController();
  if (system_page_ && system_page_->can_go_back()) {
    system_page_->GoBack();
    return;
  }
  if (!CanGoBack()) {
    return;
  }
  if (!system_page_) {
    history.GoBack();
    return;
  }
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  const bool past = system_engine::Remembered(profile, history.GetLastCommittedEntry()->GetURL());
  HandBack(history.GetEntryAtOffset(past ? -1 : 0)->GetURL(), [&] {
    if (past) {
      history.GoBack();
    } else {
      history.SetNeedsReload();
      history.LoadIfNecessary();
    }
  });
}

void Tab::GoForward() {
  if (!CanGoForward()) {
    return;
  }
  if (system_page_) {
    system_page_->GoForward();
  } else {
    web_contents()->GetController().GoForward();
  }
}

void Tab::ListHistory(bool forward) {
  std::vector<ListedPage> pages;
  if (!system_page_) {
    const SavedTab saved = Save();
    const int step = forward ? 1 : -1;
    for (int i = saved.current + step; i >= 0 && i < static_cast<int>(saved.history.size());
         i += step) {
      if (!handed::MayStep(id_, i - saved.current)) {
        continue;
      }
      const sessions::SerializedNavigationEntry& entry = saved.history[i];
      pages.push_back({i - saved.current, entry.virtual_url(), entry.virtual_url().spec(),
                       base::UTF16ToUTF8(entry.title()), nullptr});
    }
  }
  favicon::FaviconService* service =
      profile() ? FaviconServiceFactory::GetForProfile(profile(), ServiceAccessType::EXPLICIT_ACCESS)
                : nullptr;
  if (pages.empty() || !service) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&ReportHistory, id_, forward, std::move(pages),
                                  std::vector<ListedFavicon>()));
    return;
  }
  std::vector<GURL> urls;
  for (const ListedPage& page : pages) {
    urls.push_back(page.url);
  }
  base::RepeatingCallback<void(ListedFavicon)> found = base::BarrierCallback<ListedFavicon>(
      urls.size(), base::BindOnce(&ReportHistory, id_, forward, std::move(pages)));
  for (size_t at = 0; at < urls.size(); ++at) {
    service->GetRawFaviconForPageURL(
        urls[at], {favicon_base::IconType::kFavicon}, kFaviconPixels, true,
        base::BindOnce(
            [](base::RepeatingCallback<void(ListedFavicon)> found, size_t at,
               const favicon_base::FaviconRawBitmapResult& result) { found.Run({at, result}); },
            found, at),
        &favicon_tracker_);
  }
}

void Tab::GoToOffset(int offset) {
  if (system_page_ || !web_contents() || offset == 0) {
    return;
  }
  content::NavigationController& history = web_contents()->GetController();
  if (history.CanGoToOffset(offset)) {
    history.GoToOffset(offset);
  }
}

void Tab::Stop() {
  if (system_page_) {
    system_page_->Stop();
  } else {
    web_contents()->Stop();
  }
}

void Tab::DropSystemPage() {
  system_page_.reset();
  ForgetOutputRestricted();
  favicon_ = gfx::Image();
  system_page_title_.reset();
  EngineChanged();
}

void Tab::HandBack(const GURL& url, base::FunctionRef<void()> load) {
  fprintf(stderr, "browser: tab %llu back to Chromium for %s\n",
          static_cast<unsigned long long>(id_), url.spec().c_str());
  system_page_.reset();
  load();
  DropSystemPage();
}

void Tab::EngineChanged() {
  Window::PageViewChanged(id_);
  SiteControls::PageChanged(id_);
  StateChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Tab::ReportTitle, weak_factory_.GetWeakPtr()));
  CoverChangedSoon();
}

void Tab::OnBackgroundColorChanged() {
  TellBackground(background_.Changed(web_contents()->GetBackgroundColor(),
                                     Window::Showing(id_) != nullptr, base::TimeTicks::Now()));
}

void Tab::CoverChangedSoon() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Tab::CoverChanged, weak_factory_.GetWeakPtr()));
}

void Tab::CoverChanged() {
  TellBackground(background_.Covered(system_page_ || crashed_, Window::Showing(id_) != nullptr,
                                     base::TimeTicks::Now()));
}

void Tab::BackgroundSettled() {
  TellBackground(background_.Settled(Window::Showing(id_) != nullptr, base::TimeTicks::Now()));
}

void Tab::TellBackground(TabBackground::Step step) {
  if (step.wait) {
    background_wait_.Start(FROM_HERE, *step.wait, this, &Tab::BackgroundSettled);
  }
  if (step.tell && Host().tab_background_color_changed) {
    const std::optional<uint32_t> color = background_.color();
    Host().tab_background_color_changed(Host().context, id_, color.has_value(),
                                        color.value_or(0));
  }
}

void Tab::FetchSystemPageFavicon() {
  favicon::FaviconService* service = FaviconServiceFactory::GetForProfile(
      Profile::FromBrowserContext(web_contents()->GetBrowserContext()),
      ServiceAccessType::EXPLICIT_ACCESS);
  if (!system_page_) {
    return;
  }
  if (!service) {
    system_page_icon_ = SystemPageIconState::kNoneKnown;
    return;
  }
  service->GetRawFaviconForPageURL(
      system_page_->url(), {favicon_base::IconType::kFavicon}, kFaviconPixels,
      true,
      base::BindOnce(
          [](base::WeakPtr<Tab> tab, int document,
             const favicon_base::FaviconRawBitmapResult& result) {
            if (!tab || !tab->system_page_ || tab->system_page_document_ != document ||
                tab->system_page_icon_ != SystemPageIconState::kAsking) {
              return;
            }
            if (result.is_valid()) {
              tab->ShowSystemPageIcon(result.bitmap_data->data(), result.bitmap_data->size());
            } else if (tab->system_page_icon_none_) {
              tab->ShowSystemPageIcon(nullptr, 0);
            } else {
              tab->system_page_icon_ = SystemPageIconState::kNoneKnown;
            }
          },
          weak_factory_.GetWeakPtr(), system_page_document_),
      &favicon_tracker_);
}

void Tab::SystemPageIcon(const GURL& icon_url, std::vector<uint8_t> bytes) {
  if (!system_page_) {
    return;
  }
  const int document = system_page_document_;
  if (bytes.empty()) {
    SystemPageHasNoIcon(document);
    return;
  }
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  favicon::FaviconService* service =
      profile->IsOffTheRecord()
          ? nullptr
          : FaviconServiceFactory::GetForProfile(profile, ServiceAccessType::EXPLICIT_ACCESS);
  if (!service) {
    DecodeSystemPageIcon(document, icon_url, std::move(bytes), false);
    return;
  }
  service->GetRawFaviconForPageURL(
      system_page_->url(), {favicon_base::IconType::kFavicon}, kFaviconPixels,
      false,
      base::BindOnce(
          [](base::WeakPtr<Tab> tab, int document, const GURL& icon_url,
             std::vector<uint8_t> bytes, const favicon_base::FaviconRawBitmapResult& kept) {
            if (!tab || !tab->system_page_ || tab->system_page_document_ != document) {
              return;
            }
            if (kept.is_valid() && !kept.expired && kept.icon_url == icon_url) {
              fprintf(stderr, "browser: tab %llu icon already kept\n",
                      static_cast<unsigned long long>(tab->id_));
              if (tab->system_page_icon_ != SystemPageIconState::kShown) {
                tab->ShowSystemPageIcon(kept.bitmap_data->data(), kept.bitmap_data->size());
              }
              return;
            }
            tab->DecodeSystemPageIcon(document, icon_url, std::move(bytes), true);
          },
          weak_factory_.GetWeakPtr(), document, icon_url, std::move(bytes)),
      &favicon_tracker_);
}

void Tab::DecodeSystemPageIcon(int document,
                               const GURL& icon_url,
                               std::vector<uint8_t> bytes,
                               bool keep) {
  constexpr uint64_t kMaxDecodedBytes = 1024 * 1024 * 4;
  data_decoder::DecodeImageIsolated(
      bytes, data_decoder::mojom::ImageCodec::kDefault, true, kMaxDecodedBytes,
      gfx::Size(kFaviconPixels, kFaviconPixels),
      base::BindOnce(&Tab::SystemPageIconDecoded, weak_factory_.GetWeakPtr(), document, icon_url,
                     keep));
}

void Tab::SystemPageIconDecoded(int document,
                                const GURL& icon_url,
                                bool keep,
                                const SkBitmap& bitmap) {
  if (!system_page_ || system_page_document_ != document) {
    return;
  }
  if (bitmap.drawsNothing()) {
    SystemPageHasNoIcon(document);
    return;
  }
  float score = 0;
  const gfx::ImageSkia image = CreateFaviconImageSkia(
      {bitmap}, {gfx::Size(bitmap.width(), bitmap.height())}, gfx::kFaviconSize, &score);
  std::optional<std::vector<uint8_t>> png;
  if (!image.isNull()) {
    png = gfx::PNGCodec::EncodeBGRASkBitmap(image.GetRepresentation(2).GetBitmap(),
                                            false);
  }
  if (!png) {
    SystemPageHasNoIcon(document);
    return;
  }
  ShowSystemPageIcon(png->data(), png->size());
  if (!keep) {
    return;
  }
  if (favicon::FaviconService* service = FaviconServiceFactory::GetForProfile(
          Profile::FromBrowserContext(web_contents()->GetBrowserContext()),
          ServiceAccessType::EXPLICIT_ACCESS)) {
    service->SetFavicons({system_page_->url()}, icon_url, favicon_base::IconType::kFavicon,
                         gfx::Image(image));
    fprintf(stderr, "browser: tab %llu icon kept\n", static_cast<unsigned long long>(id_));
  }
}

void Tab::SystemPageHasNoIcon(int document) {
  if (system_page_document_ != document) {
    return;
  }
  switch (system_page_icon_) {
    case SystemPageIconState::kAsking:
      system_page_icon_none_ = true;
      break;
    case SystemPageIconState::kNoneKnown:
      ShowSystemPageIcon(nullptr, 0);
      break;
    case SystemPageIconState::kShown:
      break;
  }
}

void Tab::ShowSystemPageIcon(const uint8_t* png, size_t size) {
  system_page_icon_ = SystemPageIconState::kShown;
  if (Host().tab_favicon_changed) {
    favicon_shown_elsewhere_ = true;
    Host().tab_favicon_changed(Host().context, id_, png, size);
  }
}

void Tab::SystemPageChanged() {
  StateChanged();
}

void Tab::SystemPageCommitted() {
  if (!system_page_) {
    return;
  }
  const GURL url = system_page_->url();
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  if (!profile->IsOffTheRecord() && url.SchemeIsHTTPOrHTTPS()) {
    if (history::HistoryService* history = HistoryServiceFactory::GetForProfile(
            profile, ServiceAccessType::IMPLICIT_ACCESS)) {
      history->AddPage(url, base::Time::Now(), history::SOURCE_BROWSED);
    }
  }
  ++system_page_document_;
  system_page_icon_ = SystemPageIconState::kAsking;
  system_page_icon_none_ = false;
  FetchSystemPageFavicon();
  SiteControls::PageChanged(id_);
  system_page_title_.reset();
  ForgetOutputRestricted(url);
  MovedPageCommitted(web_contents());
  StateChanged();
}

void Tab::SystemPageLoaded() {
  if (system_page_ && Host().tab_loaded) {
    Host().tab_loaded(Host().context, id_, system_page_->url().spec().c_str());
  }
}

void Tab::SystemPageLeft(const GURL& url) {
  if (!system_page_) {
    return;
  }
  Profile* profile = Profile::FromBrowserContext(web_contents()->GetBrowserContext());
  if (system_engine::Remembered(profile, url)) {
    system_page_->Load(url);
  } else {
    UseChromium(url);
  }
}

void Tab::SystemPageOpen(const GURL& url) {
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(web_contents());
  if (!tab) {
    return;
  }
  NavigateParams params(tab->GetBrowserWindowInterface(), url, ui::PAGE_TRANSITION_LINK);
  params.disposition = WindowOpenDisposition::NEW_FOREGROUND_TAB;
  params.source_contents = web_contents();
  Navigate(&params);
}

bool Tab::SystemPageKey(const input::NativeWebKeyboardEvent& event,
                        bool before_page,
                        bool editing) {
  return AskAppAboutKey(before_page ? Host().tab_key_before_page : Host().tab_key_unhandled, id_,
                        event, editing);
}

bool Tab::SystemPageFocusLeft(bool reverse) {
  return FocusLeftPage(web_contents(), reverse);
}

void Tab::SystemPageClicked() {
  Window::PagePressed(web_contents());
  Window::OnPageClicked(id_);
}

void Tab::SystemPageOutputRestricted() {
  if (!system_page_ || output_restricted_at_.is_valid() || !Host().tab_media_unsupported) {
    return;
  }
  output_restricted_at_ = system_page_->url();
  fprintf(stderr, "browser: tab %llu output restricted\n", static_cast<unsigned long long>(id_));
  Host().tab_media_unsupported(Host().context, id_, "output-restricted");
}

void Tab::ForgetOutputRestricted(const GURL& url) {
  if (!output_restricted_at_.is_valid() ||
      net::registry_controlled_domains::SameDomainOrHost(
          url, output_restricted_at_,
          net::registry_controlled_domains::INCLUDE_PRIVATE_REGISTRIES)) {
    return;
  }
  output_restricted_at_ = GURL();
  if (Host().tab_media_unsupported) {
    Host().tab_media_unsupported(Host().context, id_, "");
  }
}

bool Tab::muted() const {
  return web_contents() ? web_contents()->IsAudioMuted() : unloaded_ && unloaded_->muted;
}

void Tab::DidOpenRequestedURL(content::WebContents* new_contents,
                              content::RenderFrameHost* source_render_frame_host,
                              const GURL& url,
                              const content::Referrer& referrer,
                              WindowOpenDisposition disposition,
                              ui::PageTransition transition,
                              bool started_from_context_menu,
                              bool renderer_initiated) {
  Space* space = Space::Holding(id_);
  if (!space || !space->agent()) {
    return;
  }
  const bc_id opened = Tab::IdOf(new_contents);
  if (!Space::Holding(opened)) {
    space->Expect(opened);
  }
}

void Tab::DidStartNavigation(content::NavigationHandle* navigation) {
  if (navigation->IsInPrimaryMainFrame()) {
    StopWaiting();
    if (forgetting_) {
      forgetting_->Asked(navigation->GetURL());
    }
    PasswordOffer::WatchKey(web_contents());
    StateChanged();
    if (!navigation->IsSameDocument()) {
      ReportLinkTarget(GURL());
      user_load_.Started(
          navigation->GetNavigationId(),
          performance_manager::PerformanceManager::GetPrimaryPageNodeForWebContents(web_contents()),
          web_contents()->GetVisibility() == content::Visibility::VISIBLE,
          IsAgentTab(web_contents()));
    }
  }
}

void Tab::DidRedirectNavigation(content::NavigationHandle* navigation) {
  if (navigation->IsInPrimaryMainFrame() && forgetting_) {
    forgetting_->Asked(navigation->GetURL());
  }
}

void Tab::DidFinishNavigation(content::NavigationHandle* navigation) {
  if (!navigation->IsInPrimaryMainFrame()) {
    return;
  }
  user_load_.Finished(navigation->GetNavigationId(), navigation->HasCommitted());
  if (navigation->HasCommitted() && !navigation->IsSameDocument()) {
    CloseEnded();
    TopBarProbed({.top_center_occupied = true});
    net_error_ = navigation->IsErrorPage() ? navigation->GetNetErrorCode() : 0;
    if (net_error_) {
      LOG(ERROR) << "browser: tab " << id_ << " error " << net_error_;
    }
    ShowOnPageColor();
    ClearHang();
    background_wait_.Stop();
    link_preview_ask_.Forget();
    TellBackground(background_.LeftPage(Window::Showing(id_) != nullptr));
    if (std::exchange(crashed_, false)) {
      tiles::Died(id_, false);
      LayOutSoon();
      CoverChangedSoon();
    }
  }
  const content::NavigationEntry* entry = web_contents()->GetController().GetLastCommittedEntry();
  if (navigation->HasCommitted() && !system_page_ && entry && !entry->GetTitle().empty() &&
      Title() != reported_title_) {
    ReportTitle();
  }
  StateChanged();
}

void Tab::NavigationEntryCommitted(const content::LoadCommittedDetails& details) {
  if (forgetting_ && details.entry) {
    forgetting_->Kept(details.entry->GetUniqueID());
  }
}

void Tab::DidStartLoading() {
  StateChanged();
}

void Tab::DidStopLoading() {
  user_load_.Stopped();
  StateChanged();
}

void Tab::DidFirstVisuallyNonEmptyPaint() {
  user_load_.Painted();
}

void Tab::NavigationEntriesDeleted() {
  StateChanged();
}

void Tab::StateChanged() {
  SessionChanged();
  ReportStateSoon();
}

void Tab::ReportStateSoon() {
  if (state_report_posted_) {
    return;
  }
  state_report_posted_ = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Tab::ReportState, weak_factory_.GetWeakPtr()));
}

void Tab::ReportState() {
  state_report_posted_ = false;
  if (!Host().tab_state_changed) {
    return;
  }
  const Space* space = Space::Holding(id_);
  const GURL pinned_url = space ? space->PinnedUrl(id_) : Favorites::Url(id_);
  content::WebContents* contents = web_contents();
  if (!contents) {
    const std::string url = Url().spec();
    const int count = unloaded_ ? static_cast<int>(unloaded_->history.size()) : 0;
    const int current = unloaded_ ? unloaded_->current : 0;
    const bc_tab_state state = {
        .url = url.c_str(),
        .can_go_back = current > 0 && handed::MayStep(id_, -1),
        .can_go_forward = current + 1 < count && handed::MayStep(id_, 1),
        .loading = false,
        .unloaded = true,
        .away_from_pinned_url = pinned_url.is_valid() && !At(pinned_url),
        .audible = false,
        .muted = muted(),
        .icon = icon_.c_str(),
        .trouble = BC_PAGE_FINE,
        .net_error = 0,
        .system_engine = false,
        .media_title = "",
        .media_artist = "",
        .developer_mode = developer_mode::On(profile(), Url()),
    };
    Host().tab_state_changed(Host().context, id_, &state);
    return;
  }
  content::NavigationController& history = contents->GetController();
  platform::SystemPage* page = system_page_.get();
  const std::string url =
      (page ? page->url() : waiting_ ? waiting_->url : contents->GetVisibleURL()).spec();
  const RecentlyAudibleHelper* audible = RecentlyAudibleHelper::FromWebContents(contents);
  const scoped_refptr<MediaStreamCaptureIndicator> capture =
      MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator();
  const bool sharing = capture->IsCapturingTab(contents) ||
                       capture->IsCapturingWindow(contents) ||
                       capture->IsCapturingDisplay(contents);
  content::MediaSession* session = page ? nullptr : content::MediaSession::GetIfExists(contents);
  const media_session::mojom::MediaSessionInfoPtr media =
      session ? session->GetMediaSessionInfoSync() : nullptr;
  const bool controllable = media && media->is_controllable;
  const platform::SystemMedia system_media = page ? page->media() : platform::SystemMedia();
  std::string media_title;
  std::string media_artist;
  if (controllable) {
    media_title = base::UTF16ToUTF8(session->GetMediaSessionMetadata().title);
    media_artist = base::UTF16ToUTF8(session->GetMediaSessionMetadata().artist);
  } else if (system_media.has) {
    media_title =
        base::UTF16ToUTF8(system_media.title.empty() ? page->title() : system_media.title);
    media_artist = base::UTF16ToUTF8(system_media.artist);
  }
  const bc_tab_state state = {
      .url = url.c_str(),
      .can_go_back = CanGoBack(),
      .can_go_forward = CanGoForward(),
      .loading = page ? page->loading() : contents->ShouldShowLoadingUI(),
      .unloaded = !page && (history.NeedsReload() || waiting_),
      .away_from_pinned_url = pinned_url.is_valid() && !At(pinned_url),
      .audible = page ? page->audible() : audible && audible->WasRecentlyAudible(),
      .muted = page ? page->muted() : contents->IsAudioMuted(),
      .volume = volume_,
      .icon = icon_.c_str(),
      .trouble = Trouble(),
      .net_error = Trouble() == BC_PAGE_NETWORK_ERROR ? net_error_ : 0,
      .system_engine = page != nullptr,
      .camera = !page && capture->IsCapturingVideo(contents),
      .microphone = !page && capture->IsCapturingAudio(contents),
      .sharing = !page && sharing,
      .shared = !page && capture->IsBeingMirrored(contents),
      .share_instead = !page && ShareInsteadInfoBar(contents),
      .media = controllable || system_media.has,
      .media_playing = controllable ? media->playback_state ==
                                          media_session::mojom::MediaPlaybackState::kPlaying
                                    : system_media.has && system_media.playing,
      .media_title = media_title.c_str(),
      .media_artist = media_artist.c_str(),
      .media_previous =
          controllable
              ? std::ranges::contains(session->GetMediaSessionActionsSync(),
                                      media_session::mojom::MediaSessionAction::kPreviousTrack)
              : system_media.has && system_media.named,
      .media_next =
          controllable
              ? std::ranges::contains(session->GetMediaSessionActionsSync(),
                                      media_session::mojom::MediaSessionAction::kNextTrack)
              : system_media.has && system_media.named,
      .media_picture_in_picture =
          controllable &&
          (media->picture_in_picture_state !=
               media_session::mojom::MediaPictureInPictureState::kInPictureInPicture ||
           CardShowsVideo(contents)) &&
          std::ranges::contains(session->GetMediaSessionActionsSync(),
                                media_session::mojom::MediaSessionAction::kEnterPictureInPicture),
      .media_video = controllable && CardCanShowVideo(contents),
      .developer_mode = developer_mode::On(profile(), GURL(url)),
  };
  Host().tab_state_changed(Host().context, id_, &state);
  if (page) {
    if (Title() != system_page_title_) {
      system_page_title_ = Title();
      ReportTitle();
    }
    return;
  }
  ReportFavicon(state.loading);
}

void Tab::ReportFavicon(bool loading) {
  if (!Host().tab_favicon_changed) {
    return;
  }
  content::NavigationEntry* entry = web_contents()->GetController().GetLastCommittedEntry();
  gfx::Image favicon;
  if (entry && entry->GetFavicon().valid) {
    favicon = entry->GetFavicon().image;
  } else if (loading || web_contents()->GetController().NeedsReload()) {
    return;
  }
  if (favicon.AsImageSkia().BackedBySameObjectAs(favicon_.AsImageSkia())) {
    return;
  }
  const SkBitmap* bitmap =
      favicon.IsEmpty() ? nullptr : &favicon.AsImageSkia().GetRepresentation(2).GetBitmap();
  const bool same = bitmap && !favicon_shown_elsewhere_ && !favicon_.IsEmpty() &&
                    SamePixels(*bitmap, favicon_.AsImageSkia().GetRepresentation(2).GetBitmap());
  favicon_ = favicon;
  if (same) {
    return;
  }
  favicon_shown_elsewhere_ = false;
  std::optional<std::vector<uint8_t>> png;
  if (bitmap) {
    png = gfx::PNGCodec::EncodeBGRASkBitmap(*bitmap, false);
  }
  Host().tab_favicon_changed(Host().context, id_, png ? png->data() : nullptr,
                             png ? png->size() : 0);
}

void Tab::OnFaviconUpdated(favicon::FaviconDriver* driver,
                           NotificationIconType type,
                           const GURL& icon_url,
                           bool icon_url_changed,
                           const gfx::Image& image) {
  if (type == NON_TOUCH_16_DIP) {
    StateChanged();
  }
}

void Tab::DidFinishLoad(content::RenderFrameHost* frame, const GURL& url) {
  if (frame->IsInPrimaryMainFrame() && !web_contents()->WasDiscarded() && Host().tab_loaded) {
    Host().tab_loaded(Host().context, id_, url.spec().c_str());
  }
}

void Tab::SetPageColor(SkColor color) {
  page_color_ = color;
  content::RenderWidgetHostView* view =
      web_contents() ? web_contents()->GetRenderWidgetHostView() : nullptr;
  if (view) {
    view->SetBackgroundColor(color);
  }
  ShowOnPageColor();
}

void Tab::ShowOnPageColor() {
  const content::NavigationEntry* entry =
      web_contents() ? web_contents()->GetController().GetLastCommittedEntry() : nullptr;
  const bool empty = !entry || entry->IsInitialEntry();
  const std::optional<SkColor> color = net_error_ || empty ? page_color_ : std::nullopt;
  if (web_contents() && color != shown_on_) {
    shown_on_ = color;
    web_contents()->SetPageBaseBackgroundColor(color);
  }
}

void Tab::RenderFrameHostChanged(content::RenderFrameHost* old_host,
                                 content::RenderFrameHost* new_host) {
  if (new_host != web_contents()->GetPrimaryMainFrame()) {
    return;
  }
  if (page_color_ && new_host->GetView()) {
    new_host->GetView()->SetBackgroundColor(*page_color_);
  }
  tiles::PageViewChanged(id_);
}

void Tab::RenderViewReady() {
  if (page_color_) {
    SetPageColor(*page_color_);
  }
  if (std::exchange(crashed_, false)) {
    tiles::Died(id_, false);
    LayOutSoon();
    CoverChangedSoon();
    StateChanged();
  }
  if (std::exchange(focus_when_ready_, false)) {
    Window::PageViewChanged(id_);
  } else {
    Window::PageCommittedInNewView(id_);
  }
}

void Tab::TitleWasSet(content::NavigationEntry* entry) {
  if (system_page_) {
    return;
  }
  SessionChanged();
  ReportTitle();
}

void Tab::Rename(const std::string& name) {
  name_ = name;
  SessionChanged();
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Tab::ReportTitle, weak_factory_.GetWeakPtr()));
}

void Tab::SetIcon(const std::string& icon) {
  icon_ = icon;
  StateChanged();
}

std::string Tab::Title() {
  if (!name_.empty()) {
    return name_;
  }
  if (waiting_) {
    return base::UTF16ToUTF8(waiting_title_);
  }
  if (web_contents()) {
    return base::UTF16ToUTF8(system_page_ ? system_page_->title() : web_contents()->GetTitle());
  }
  if (!unloaded_) {
    return std::string();
  }
  const sessions::SerializedNavigationEntry& entry = unloaded_->history[unloaded_->current];
  return entry.title().empty() ? entry.virtual_url().spec() : base::UTF16ToUTF8(entry.title());
}

void Tab::ReportTitle() {
  reported_title_ = Title();
  if (Host().tab_title_changed) {
    Host().tab_title_changed(Host().context, id_, reported_title_.c_str());
  }
}

void Tab::DidGetUserInteraction(const blink::WebInputEvent& event) {
  if (event.GetType() == blink::WebInputEvent::Type::kMouseDown ||
      event.GetType() == blink::WebInputEvent::Type::kRawKeyDown) {
    const int command =
        BUILDFLAG(IS_MAC) ? blink::WebInputEvent::kMetaKey : blink::WebInputEvent::kControlKey;
    last_press_held_command_ = event.GetModifiers() & command;
    last_press_at_ = base::TimeTicks::Now();
    last_press_held_alt_ = event.GetModifiers() & blink::WebInputEvent::kAltKey;
  }
  const bool users = !(event.GetModifiers() & blink::WebInputEvent::kFromDebugger);
  const int64_t document = web_contents()->GetPrimaryMainFrame()->GetPageUkmSourceId();
  if (!users) {
    presses_.Agents(document, base::TimeTicks::Now());
  } else if (event.GetType() != blink::WebInputEvent::Type::kGestureScrollBegin) {
    presses_.Users(document, base::TimeTicks::Now(),
                   blink::WebInputEvent::IsKeyboardEventType(event.GetType())
                       ? std::optional(event.TimeStamp())
                       : std::nullopt);
  }
  if (users && (event.GetType() == blink::WebInputEvent::Type::kMouseDown ||
                event.GetType() == blink::WebInputEvent::Type::kTouchStart)) {
    Window::PagePressed(web_contents());
  }
  if (event.GetType() == blink::WebInputEvent::Type::kMouseDown) {
    last_click_ = static_cast<const blink::WebMouseEvent&>(event).PositionInWidget();
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Window::OnPageClicked, id_));
  }
}

void Tab::ReportLinkTarget(const GURL& url) {
  if (url.is_empty() && link_target_.is_empty()) {
    return;
  }
  link_target_ = url;
  if (!Host().tab_link_target) {
    return;
  }
  const LinkTarget target = FormatLinkTarget(url);
  Host().tab_link_target(Host().context, id_, target.text.c_str(), target.domain_begin,
                         target.domain_end);
}

void Tab::EnteredFullScreen() {
  if (fullscreen_) {
    return;
  }
  fullscreen_ = true;
  LogFullScreenAsked(true);
  if (Host().tab_fullscreen_changed) {
    Host().tab_fullscreen_changed(Host().context, id_, true);
  }
}

void Tab::TopBarProbed(const TopBarProbeResult& result) {
  if (TopBarProbeChanged(&top_bar_, result) && Host().tab_top_bar_changed) {
    Host().tab_top_bar_changed(Host().context, id_, top_bar_.top_center_occupied,
                               top_bar_.header_height_px);
  }
}

void Tab::DidToggleFullscreenModeForTab(bool entered_fullscreen, bool will_cause_resize) {
  if (entered_fullscreen) {
    EnteredFullScreen();
    return;
  }
  if (!fullscreen_) {
    return;
  }
  fullscreen_ = false;
  LogFullScreenAsked(false);
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](bc_id id) {
                       if (Host().tab_fullscreen_changed) {
                         Host().tab_fullscreen_changed(Host().context, id, false);
                       }
                     },
                     id_));
}

void Tab::DidUpdateAudioMutingState(bool muted) {
  ReportStateSoon();
}

void Tab::OnVisibilityChanged(content::Visibility visibility) {
  user_load_.Shown(visibility == content::Visibility::VISIBLE, IsAgentTab(web_contents()));
  if (visibility == content::Visibility::VISIBLE && waiting_) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Tab::LoadWaiting, weak_factory_.GetWeakPtr()));
  }
}

void Tab::OnWebContentsFocused(content::RenderWidgetHost* render_widget_host) {
  dialog_keys::PageFocused(web_contents());
  page_focused_ = true;
  PageFocused().insert(id_);
  UpdateInField();
}

void Tab::OnWebContentsLostFocus(content::RenderWidgetHost* render_widget_host) {
  page_focused_ = false;
  PageFocused().erase(id_);
  UpdateInField();
}

void Tab::OnFocusChangedInPage(const content::FocusedNodeDetails& details) {
  page_editable_ = details.editable_level != content::EditableLevel::kNotEditable;
  UpdateInField();
}

void Tab::UpdateInField() {
  const Space* space = Space::Holding(id_);
  const Window* window = Window::Holding(id_);
  const std::optional<bool> said = in_field_.Update({.agents = space && space->agent(),
                                                     .editable = page_editable_,
                                                     .focused = page_focused_,
                                                     .key = window && window->active()});
  if (said && Host().tab_page_in_field) {
    Host().tab_page_in_field(Host().context, id_, *said);
  }
}

void Tab::PrimaryMainFrameRenderProcessGone(base::TerminationStatus status) {
  if (unloading_ || system_page_ || web_contents()->WasDiscarded()) {
    return;
  }
  LOG(ERROR) << "browser: tab " << id_ << " page gone, status " << static_cast<int>(status);
  ClearHang();
  TopBarProbed({});
  if (reload_after_kill_) {
    focus_when_ready_ = true;
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Tab::Reload, weak_factory_.GetWeakPtr(),
                                  *std::exchange(reload_after_kill_, std::nullopt)));
  } else if (Died(status) && !browser_shutdown::HasShutdownStarted()) {
    if (tiles::KeepsCrashed(id_)) {
      crashed_ = true;
      tiles::Died(id_, true);
      LayOutSoon();
      CoverChangedSoon();
    } else {
      web_contents()->GetController().SetNeedsReload();
    }
  }
  StateChanged();
}

void Tab::PageHung(content::WebContents* contents,
                   content::RenderWidgetHost* widget,
                   base::RepeatingClosure restart_hang_monitor) {
  Tab* tab = FromWebContents(contents);
  if (!tab) {
    return;
  }
  tab->restart_hang_monitor_ = std::move(restart_hang_monitor);
  tab->hung_process_ = widget->GetProcess()->GetDeprecatedID();
  LOG(ERROR) << "browser: tab " << tab->id_ << " page hung";
  tab->ReportStateSoon();
}

void Tab::GameRunning(content::WebContents* contents, bool running) {
  if (Tab* tab = FromWebContents(contents)) {
    LOG(ERROR) << "browser: tab " << tab->id_ << " game " << (running ? "running" : "over");
  }
  if (auto* reloader = error_page::NetErrorAutoReloader::FromWebContents(contents)) {
    reloader->SetHeld(running);
  }
}

void Tab::OnRendererResponsive(content::RenderProcessHost* process) {
  if (hung_process_ && process->GetDeprecatedID() == hung_process_) {
    ClearHang();
    ReportStateSoon();
  }
}

void Tab::Wait() {
  if (!restart_hang_monitor_) {
    return;
  }
  base::RepeatingClosure restart = std::move(restart_hang_monitor_);
  ClearHang();
  restart.Run();
  ReportStateSoon();
}

void Tab::Reload(bool bypass_cache) {
  if (system_page_) {
    system_page_->Reload(bypass_cache);
    return;
  }
  content::RenderProcessHost* hung =
      hung_process_ ? content::RenderProcessHost::FromID(hung_process_) : nullptr;
  ClearHang();
  if (hung && hung->IsInitializedAndNotDead()) {
    const bool page = hung == web_contents()->GetPrimaryMainFrame()->GetProcess();
    hung->Shutdown(content::RESULT_CODE_HUNG);
    if (page) {
      reload_after_kill_ = bypass_cache;
      ReportStateSoon();
      return;
    }
  }
  web_contents()->GetController().Reload(
      bypass_cache ? content::ReloadType::BYPASSING_CACHE : content::ReloadType::NORMAL,
      true);
}

void Tab::ClearHang() {
  restart_hang_monitor_.Reset();
  hung_process_ = 0;
}

void Tab::LeftSight() {
  if (!crashed_) {
    return;
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Tab> tab) {
                       if (tab && !tiles::KeepsCrashed(tab->id_)) {
                         tab->UnloadDead();
                       }
                     },
                     weak_factory_.GetWeakPtr()));
}

void Tab::UnloadDead() {
  if (!crashed_ || !web_contents()) {
    return;
  }
  crashed_ = false;
  tiles::Died(id_, false);
  CoverChanged();
  web_contents()->GetController().SetNeedsReload();
  StateChanged();
}

void Tab::LayOutSoon() {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Window::LayOutShowing, id_));
}

int Tab::Trouble() const {
  if (crashed_) {
    return BC_PAGE_CRASHED;
  }
  if (!web_contents() || waiting_ || web_contents()->GetController().NeedsReload()) {
    return BC_PAGE_FINE;
  }
  if (hung_process_) {
    return BC_PAGE_HUNG;
  }
  return net_error_ ? BC_PAGE_NETWORK_ERROR : BC_PAGE_FINE;
}

void Tab::OnIsCapturingVideoChanged(content::WebContents* contents, bool) {
  CaptureChanged(contents);
}

void Tab::OnIsCapturingAudioChanged(content::WebContents* contents, bool) {
  CaptureChanged(contents);
}

void Tab::OnIsBeingMirroredChanged(content::WebContents* contents, bool) {
  CaptureChanged(contents);
}

void Tab::OnIsCapturingTabChanged(content::WebContents* contents, bool) {
  CaptureChanged(contents);
}

void Tab::OnIsCapturingWindowChanged(content::WebContents* contents, bool) {
  CaptureChanged(contents);
}

void Tab::OnIsCapturingDisplayChanged(content::WebContents* contents, bool) {
  CaptureChanged(contents);
}

void Tab::ShareInstead() {
  if (TabSharingInfoBarDelegate* sharing = ShareInsteadInfoBar(web_contents())) {
    sharing->ShareThisTabInstead();
  }
}

void Tab::Media(int action) {
  if (system_page_) {
    switch (action) {
      case BC_MEDIA_PLAY:
        system_page_->Media(platform::MediaAction::kPlay);
        break;
      case BC_MEDIA_PAUSE:
        system_page_->Media(platform::MediaAction::kPause);
        break;
      case BC_MEDIA_NEXT:
        system_page_->Media(platform::MediaAction::kNext);
        break;
      case BC_MEDIA_PREVIOUS:
        system_page_->Media(platform::MediaAction::kPrevious);
        break;
    }
    return;
  }
  content::MediaSession* session =
      web_contents() ? content::MediaSession::GetIfExists(web_contents()) : nullptr;
  if (!session) {
    return;
  }
  constexpr auto kUI = media_session::mojom::MediaSession::SuspendType::kUI;
  switch (action) {
    case BC_MEDIA_PLAY:
      session->Resume(kUI);
      break;
    case BC_MEDIA_PAUSE:
      session->Suspend(kUI);
      break;
    case BC_MEDIA_NEXT:
      session->NextTrack();
      break;
    case BC_MEDIA_PREVIOUS:
      session->PreviousTrack();
      break;
    case BC_MEDIA_PICTURE_IN_PICTURE:
      if (!RefusesInAgentSpace(agent_space_rule::Ask::kPictureInPicture, web_contents()) &&
          !FloatCardVideo(web_contents())) {
        session->EnterPictureInPicture();
      }
      break;
  }
}

namespace {

void PauseMediaIn(content::RenderFrameHost* frame) {
  if (!frame || !frame->IsRenderFrameLive()) {
    return;
  }
  frame->ExecuteJavaScriptInIsolatedWorld(
      u"for (const media of document.querySelectorAll('video, audio')) media.pause();",
      content::RenderFrameHost::JavaScriptResultCallback(), ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

}

void Tab::MediaStartedPlaying(const MediaPlayerInfo&, const content::MediaPlayerId& id) {
  if (!media_observer_.is_bound()) {
    content::MediaSession::Get(web_contents())
        ->AddObserver(media_observer_.BindNewPipeAndPassRemote());
  }
  playing_.insert(id);
  content::RenderFrameHost* frame = content::RenderFrameHost::FromID(id.frame_routing_id);
  if (frame && !frame->HasTransientUserActivation() &&
      RefusesInAgentSpace(agent_space_rule::Ask::kAutoplay, web_contents())) {
    LOG(ERROR) << "browser: tab " << id_ << " autoplay paused";
    PauseMediaIn(frame);
  }
}

void Tab::MediaStoppedPlaying(const MediaPlayerInfo&,
                              const content::MediaPlayerId& id,
                              MediaStoppedReason) {
  playing_.erase(id);
}

void Tab::PauseMedia() {
  if (playing_.empty()) {
    return;
  }
  LOG(ERROR) << "browser: tab " << id_ << " media paused";
  std::set<content::GlobalRenderFrameHostId> frames;
  for (const content::MediaPlayerId& player : playing_) {
    frames.insert(player.frame_routing_id);
  }
  for (const content::GlobalRenderFrameHostId& frame : frames) {
    PauseMediaIn(content::RenderFrameHost::FromID(frame));
  }
  if (content::MediaSession* session =
          web_contents() ? content::MediaSession::GetIfExists(web_contents()) : nullptr) {
    session->Suspend(media_session::mojom::MediaSession::SuspendType::kUI);
  }
}

void Tab::MediaSessionInfoChanged(media_session::mojom::MediaSessionInfoPtr) {
  ApplyVolume(false);
  ReportStateSoon();
}

void Tab::SetVolume(double volume) {
  volume_ = std::clamp(volume, 0.0, 1.0);
  ApplyVolume(true);
  ReportStateSoon();
}

void Tab::ApplyVolume(bool again) {
  content::MediaSession* session =
      web_contents() ? content::MediaSession::GetIfExists(web_contents()) : nullptr;
  if (!session) {
    return;
  }
  using State = media_session::mojom::MediaSessionInfo::SessionState;
  const State state = session->GetMediaSessionInfoSync()->state;
  if (volume_ >= 1) {
    if (ducked_) {
      ducked_ = false;
      session->SetDuckingVolumeMultiplier(0.2);
      if (state == State::kDucking) {
        session->StopDucking();
      }
    }
    return;
  }
  session->SetDuckingVolumeMultiplier(volume_);
  if (state != State::kActive && !(state == State::kDucking && again)) {
    return;
  }
  if (state == State::kDucking) {
    session->StopDucking();
  }
  session->StartDucking();
  ducked_ = true;
  LOG(ERROR) << "browser: tab " << id_ << " media at volume "
             << base::StringPrintf("%.2f", volume_);
}

void Tab::MediaSessionMetadataChanged(const std::optional<media_session::MediaMetadata>&) {
  ReportStateSoon();
}

void Tab::MediaSessionActionsChanged(const std::vector<media_session::mojom::MediaSessionAction>&) {
  ReportStateSoon();
}

void Tab::OnInfoBarAdded(infobars::InfoBar*) {
  ReportStateSoon();
}

void Tab::OnInfoBarRemoved(infobars::InfoBar*, bool) {
  ReportStateSoon();
}

void Tab::OnInfoBarReplaced(infobars::InfoBar*, infobars::InfoBar*) {
  ReportStateSoon();
}

void Tab::OnManagerWillBeDestroyed(infobars::InfoBarManager*) {
  infobar_observation_.Reset();
}

void Tab::CaptureChanged(content::WebContents* contents) {
  if (contents && contents == web_contents()) {
    ReportStateSoon();
  }
}

void Tab::BeforeUnloadFired(bool proceed) {
  if (!proceed) {
    LOG(ERROR) << "browser: close kept by page " << id_;
    CloseEnded();
    Window::ClosingKept(id_);
    return;
  }
  LOG(ERROR) << "browser: close of page " << id_ << " went on";
  AwaitHandlers();
  LeaveDialog::Withdraw(web_contents());
}

void Tab::AwaitHandlers() {
  content::RenderFrameHost* main = web_contents()->GetPrimaryMainFrame();
  std::vector<content::RenderFrameHost*> roots;
  main->ForEachRenderFrameHostWithAction([main, &roots](content::RenderFrameHost* frame) {
    if (&frame->GetPage() != &main->GetPage()) {
      return content::RenderFrameHost::FrameIterationAction::kSkipChildren;
    }
    content::RenderFrameHost* parent = frame->GetParent();
    if (!parent || parent->GetRenderWidgetHost() != frame->GetRenderWidgetHost()) {
      roots.push_back(frame);
    }
    return content::RenderFrameHost::FrameIterationAction::kContinue;
  });
  unreturned_close_ = ++closes_;
  const base::RepeatingClosure returned = base::BarrierClosure(
      roots.size(),
      base::BindOnce(&Tab::HandlersReturned, weak_factory_.GetWeakPtr(), unreturned_close_));
  for (content::RenderFrameHost* root : roots) {
    root->GetCanonicalUrl(mojo::WrapCallbackWithDefaultInvokeIfNotRun(
        base::BindOnce([](const base::RepeatingClosure& returned,
                          const std::optional<GURL>&) { returned.Run(); },
                       returned),
        std::optional<GURL>()));
  }
}

void Tab::HandlersReturned(int close) {
  if (unreturned_close_ == close) {
    unreturned_close_ = 0;
  }
}

void Tab::ClosesStopped() {
  for (Tab* tab : All()) {
    content::WebContents* contents = tab->web_contents();
    tabs::TabInterface* in = contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
    BrowserWindowInterface* browser = in ? in->GetBrowserWindowInterface() : nullptr;
    if (!browser || !browser->capabilities()->IsAttemptingToCloseBrowser()) {
      tab->CloseEnded();
    }
  }
}

void Tab::WebContentsDestroyed() {
  user_load_.Closed();
  background_wait_.Stop();
  background_.LeftPage(false);
  tiles::End(id_);
  favicon_observation_.Reset();
  infobar_observation_.Reset();
  media_observer_.reset();
  audible_subscription_ = {};
  CloseEnded();
  if (unloading_) {
    system_page_.reset();
    Observe(nullptr);
    return;
  }
  ReportClosed();
  system_page_.reset();
  web_contents()->GetController().GetDefaultSessionStorageNamespace()->SetShouldPersist(
      SessionKept());
  weak_factory_.InvalidateWeakPtrs();
  Observe(nullptr);
  Forget(id_);
}

}
