#ifndef BROWSER_CORE_TAB_H_
#define BROWSER_CORE_TAB_H_

#include <memory>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include "base/callback_list.h"
#include "base/functional/callback.h"
#include "base/functional/function_ref.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "browser_core/agent_job_voter.h"
#include "browser_core/link_preview_rule.h"
#include "browser_core/page_in_field_rule.h"
#include "browser_core/pages_to_forget.h"
#include "browser_core/platform/system_page.h"
#include "browser_core/protected_move_rule.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/tab_background.h"
#include "browser_core/top_bar_probe_rule.h"
#include "chrome/browser/media/webrtc/media_stream_capture_indicator.h"
#include "components/favicon/core/favicon_driver.h"
#include "components/favicon/core/favicon_driver_observer.h"
#include "components/infobars/core/infobar_manager.h"
#include "content/public/browser/media_player_id.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/session_storage_namespace_handle.h"
#include "content/public/browser/web_contents_observer.h"
#include "mojo/public/cpp/bindings/receiver.h"
#include "services/media_session/public/mojom/media_session.mojom.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/native_ui_types.h"
#include "url/gurl.h"

class BrowserWindowInterface;
class Profile;
class SkBitmap;
namespace content {
class RenderWidgetHost;
struct DropData;
enum class PageLinkDrag;
}

namespace browser_core {

class Window;

class Tab : public content::WebContentsObserver,
            public favicon::FaviconDriverObserver,
            public MediaStreamCaptureIndicator::Observer,
            public infobars::InfoBarManager::Observer,
            public media_session::mojom::MediaSessionObserver,
            public platform::SystemPage::Delegate {
 public:
  static bc_id IdOf(content::WebContents* contents);
  static Tab* FromWebContents(content::WebContents* contents);
  static void HelpersArrived(content::WebContents* contents);
  static Tab* Get(bc_id id);
  static content::WebContents* FromId(bc_id id);
  static std::vector<Tab*> All();
  static void ClosesStopped();
  static void InFieldsMayChange();
  static bool Loaded(bc_id id);
  static GURL PageUrl(content::WebContents* contents);
  static void LinkTargetChanged(BrowserWindowInterface* browser,
                                content::WebContents* source,
                                const GURL& url);
  static bool LinkDragged(content::WebContents* contents,
                          content::PageLinkDrag phase,
                          const content::DropData& data,
                          const gfx::PointF& point);
  static std::vector<content::WebContents*> Pages();
  static GURL PointerLink(bc_id id);
  static void StopHearingCaptures();
  static gfx::NativeView PageViewOf(content::WebContents* contents);
  static void FocusPage(content::WebContents* contents);
  static void FocusPageEnd(content::WebContents* contents, bool last);
  static bool AskAppAboutKey(bool (*callback)(void*, bc_id, const bc_key*),
                             bc_id tab,
                             const input::NativeWebKeyboardEvent& event,
                             bool editing);
  static std::string KeyName(const input::NativeWebKeyboardEvent& event,
                             uint32_t* modifiers,
                             bool* split_key = nullptr);

  static bc_id Restore(Profile* profile, const SavedTab& saved);
  static bc_id Restore(const std::string& dir, const SavedTab& saved);
  static std::vector<bc_id> ProfileArrived(const std::string& dir, Profile* profile);

  Tab(const Tab&) = delete;
  Tab& operator=(const Tab&) = delete;
  ~Tab() override;

  bc_id id() const { return id_; }
  Profile* profile() const { return profile_.get(); }
  std::string profile_dir() const;
  bool waiting_for_profile() const { return !waiting_for_.empty(); }
  GURL Url() const;
  struct Captures {
    bool camera = false;
    bool microphone = false;
    bool screen = false;
  };
  Captures captures() const;
  bool At(const GURL& url) const;
  void ForgetPage();
  void KeepNothing();
  bool keeps_nothing() const { return forgetting_.has_value(); }
  void ForgetKept();
  SavedTab Save() const;
  std::string SessionStorageId() const;

  // Unloads the page; `then` runs once it is gone or the unload is declined.
  // A system's-engine page first copies its cookies and storage back.
  void Unload(base::OnceClosure then = {});
  bool unloading() const { return unloading_; }
  // Once unloaded, puts the saved history back to `pinned` alone; false if
  // there is nothing saved or it is already at `pinned`.
  bool ResetUnloadedTo(const GURL& pinned);
  bool Repoint(const GURL& url, const std::u16string& title);
  bool AsksBeforeLeaving() const;
  bool may_ask_after_close() const { return unreturned_close_ != 0; }
  void CloseEnded() { unreturned_close_ = 0; }
  content::WebContents* Wake(Window& window);
  void Close();

  void Restored();

  void LoadWhenShown(content::NavigationController::LoadURLParams load);
  const content::NavigationController::LoadURLParams* waiting() const { return waiting_.get(); }
  const std::u16string& waiting_title() const { return waiting_title_; }

  void StateChanged();

  const std::string& name() const { return name_; }
  const gfx::Image& favicon() const { return favicon_; }
  void Rename(const std::string& name);
  void set_name(const std::string& name) { name_ = name; }
  std::string Title();
  const std::string& icon() const { return icon_; }
  void SetIcon(const std::string& icon);
  void set_icon(const std::string& icon) { icon_ = icon; }

  void SetMuted(bool muted);
  void SetVolume(double volume);
  void ShareInstead();
  void Media(int action);
  void PauseMedia();
  bool muted() const;

  void SetPageMayClose(bool may);
  bool page_may_close() const { return page_may_close_; }

  platform::SystemPage* system_page() const { return system_page_.get(); }
  bool UseSystemEngine(const GURL& url);
  void UseChromium(const GURL& url = GURL());
  void Load(const GURL& url, base::FunctionRef<void()> load);
  bool CanGoBack();
  bool CanGoForward();
  void GoBack();
  void GoForward();
  void ListHistory(bool forward);
  void GoToOffset(int offset);
  void Reload(bool bypass_cache);
  void Stop();

  void SetPageColor(SkColor color);
  std::optional<uint32_t> BackgroundColor() const { return background_.color(); }

  static void PageHung(content::WebContents* contents,
                       content::RenderWidgetHost* widget,
                       base::RepeatingClosure restart_hang_monitor);
  static void GameRunning(content::WebContents* contents, bool running);
  void Wait();
  void LeftSight();
  bool crashed() const { return crashed_; }

  gfx::PointF last_click() const { return last_click_; }
  bool last_press_held_command() const { return last_press_held_command_; }
  base::TimeTicks last_press_at() const { return last_press_at_; }
  bool last_press_held_alt() const { return last_press_held_alt_; }
  const DocumentPresses& presses() const { return presses_; }
  void PageKeyTakenBack(base::TimeTicks key) { presses_.TakenBack(key); }

  bool opened_as_preview() const { return opened_as_preview_; }
  void set_opened_as_preview() { opened_as_preview_ = true; }
  LinkPreviewAsk& link_preview_ask() { return link_preview_ask_; }

  base::Time last_seen() const { return last_seen_; }
  void set_last_seen(base::Time time) { last_seen_ = time; }

  void EnteredFullScreen();

  void TopBarProbed(const TopBarProbeResult& result);

 private:
  Tab(bc_id id, Profile* profile);
  static bc_id Make(Profile* profile, const std::string& waiting_for, const SavedTab& saved);
  void TakeStorage(const std::string& storage);

  void Attach(content::WebContents* contents);
  void ObserveHelpers();
  void ReportClosed();
  void UpdateInField();
  void FindFavicon(const GURL& url);
  void FindTitle(const GURL& url);
  void StopWaiting();

  void DidStartNavigation(content::NavigationHandle* navigation) override;
  void DidRedirectNavigation(content::NavigationHandle* navigation) override;
  void DidOpenRequestedURL(content::WebContents* new_contents,
                           content::RenderFrameHost* source_render_frame_host,
                           const GURL& url,
                           const content::Referrer& referrer,
                           WindowOpenDisposition disposition,
                           ui::PageTransition transition,
                           bool started_from_context_menu,
                           bool renderer_initiated) override;
  void DidFinishNavigation(content::NavigationHandle* navigation) override;
  void NavigationEntryCommitted(const content::LoadCommittedDetails& details) override;
  void DidStartLoading() override;
  void DidStopLoading() override;
  void DidFirstVisuallyNonEmptyPaint() override;
  void NavigationEntriesDeleted() override;
  void DidFinishLoad(content::RenderFrameHost* frame, const GURL& url) override;
  void RenderFrameHostChanged(content::RenderFrameHost* old_host,
                              content::RenderFrameHost* new_host) override;
  void RenderViewReady() override;
  void PrimaryMainFrameRenderProcessGone(base::TerminationStatus status) override;
  void OnRendererResponsive(content::RenderProcessHost* process) override;
  void TitleWasSet(content::NavigationEntry* entry) override;
  void DidToggleFullscreenModeForTab(bool entered_fullscreen, bool will_cause_resize) override;
  void DidUpdateAudioMutingState(bool muted) override;
  void OnBackgroundColorChanged() override;
  void DidGetUserInteraction(const blink::WebInputEvent& event) override;
  void OnVisibilityChanged(content::Visibility visibility) override;
  void OnWebContentsFocused(content::RenderWidgetHost* render_widget_host) override;
  void OnWebContentsLostFocus(content::RenderWidgetHost* render_widget_host) override;
  void OnFocusChangedInPage(const content::FocusedNodeDetails& details) override;
  void MediaStartedPlaying(const MediaPlayerInfo& info, const content::MediaPlayerId& id) override;
  void MediaStoppedPlaying(const MediaPlayerInfo& info,
                           const content::MediaPlayerId& id,
                           MediaStoppedReason reason) override;
  void BeforeUnloadFired(bool proceed) override;
  void AwaitHandlers();
  void HandlersReturned(int close);
  void WebContentsDestroyed() override;

  void SystemPageChanged() override;
  void SystemPageCommitted() override;
  void SystemPageLoaded() override;
  void SystemPageLeft(const GURL& url) override;
  void SystemPageOpen(const GURL& url) override;
  bool SystemPageKey(const input::NativeWebKeyboardEvent& event,
                     bool before_page,
                     bool editing) override;
  bool SystemPageFocusLeft(bool reverse) override;
  void SystemPageClicked() override;
  void SystemPageOutputRestricted() override;
  void SystemPageIcon(const GURL& icon_url, std::vector<uint8_t> bytes) override;

  void OnFaviconUpdated(favicon::FaviconDriver* driver,
                        NotificationIconType type,
                        const GURL& icon_url,
                        bool icon_url_changed,
                        const gfx::Image& image) override;

  void OnIsCapturingVideoChanged(content::WebContents* contents, bool capturing) override;
  void OnIsCapturingAudioChanged(content::WebContents* contents, bool capturing) override;
  void OnIsBeingMirroredChanged(content::WebContents* contents, bool mirrored) override;
  void OnIsCapturingTabChanged(content::WebContents* contents, bool capturing) override;
  void OnIsCapturingWindowChanged(content::WebContents* contents, bool capturing) override;
  void OnIsCapturingDisplayChanged(content::WebContents* contents, bool capturing) override;
  void CaptureChanged(content::WebContents* contents);

  void OnInfoBarAdded(infobars::InfoBar* infobar) override;
  void OnInfoBarRemoved(infobars::InfoBar* infobar, bool animate) override;
  void OnInfoBarReplaced(infobars::InfoBar* old_infobar, infobars::InfoBar* new_infobar) override;
  void OnManagerWillBeDestroyed(infobars::InfoBarManager* manager) override;

  void MediaSessionInfoChanged(media_session::mojom::MediaSessionInfoPtr info) override;
  void ApplyVolume(bool again);
  void MediaSessionMetadataChanged(
      const std::optional<media_session::MediaMetadata>& metadata) override;
  void MediaSessionActionsChanged(
      const std::vector<media_session::mojom::MediaSessionAction>& actions) override;
  void MediaSessionImagesChanged(
      const base::flat_map<media_session::mojom::MediaSessionImageType,
                           std::vector<media_session::MediaImage>>& images) override {}
  void MediaSessionPositionChanged(
      const std::optional<media_session::MediaPosition>& position) override {}

  void ReportStateSoon();
  void ReportState();
  void ReportFavicon(bool loading);
  void ReportTitle();
  void LoadWaiting();
  void ReportLinkTarget(const GURL& url);
  int Trouble() const;
  void ClearHang();
  void LayOutSoon();
  void UnloadDead();
  void UnloadPage(bool copied_back, base::OnceClosure then);
  void NoteKept();
  void ShowOnPageColor();
  void DropSystemPage();
  void ForgetOutputRestricted(const GURL& url = GURL());
  void HandBack(const GURL& url, base::FunctionRef<void()> load);
  void EngineChanged();
  void CoverChangedSoon();
  void CoverChanged();
  void BackgroundSettled();
  void TellBackground(TabBackground::Step step);
  void FetchSystemPageFavicon();
  void DecodeSystemPageIcon(int document,
                            const GURL& icon_url,
                            std::vector<uint8_t> bytes,
                            bool keep);
  void SystemPageIconDecoded(int document, const GURL& icon_url, bool keep, const SkBitmap& bitmap);
  void SystemPageHasNoIcon(int document);
  void ShowSystemPageIcon(const uint8_t* png, size_t size);

  const bc_id id_;
  bool page_editable_ = false;
  bool page_focused_ = false;
  PageInField in_field_;
  base::WeakPtr<Profile> profile_;
  std::string waiting_for_;
  std::string waiting_storage_;
  std::optional<SavedTab> unloaded_;
  scoped_refptr<content::SessionStorageNamespaceHandle> storage_;
  bool unloading_ = false;
  bool copying_back_ = false;
  int closes_ = 0;
  int unreturned_close_ = 0;
  std::optional<PagesToForget> forgetting_;
  UserLoad user_load_;
  std::string name_;
  std::string icon_;
  double volume_ = 1;
  bool ducked_ = false;
  base::Time last_seen_ = base::Time::Now();
  std::optional<SkColor> page_color_;
  bool state_report_posted_ = false;
  gfx::PointF last_click_;
  bool last_press_held_command_ = false;
  base::TimeTicks last_press_at_;
  DocumentPresses presses_;
  bool opened_as_preview_ = false;
  LinkPreviewAsk link_preview_ask_;
  bool last_press_held_alt_ = false;
  bool fullscreen_ = false;
  bool page_may_close_ = false;
  GURL link_target_;
  gfx::Image favicon_;
  bool favicon_shown_elsewhere_ = false;
  base::ScopedObservation<favicon::FaviconDriver, favicon::FaviconDriverObserver>
      favicon_observation_{this};
  base::CallbackListSubscription audible_subscription_;
  base::ScopedObservation<MediaStreamCaptureIndicator, MediaStreamCaptureIndicator::Observer>
      capture_observation_{this};
  base::ScopedObservation<infobars::InfoBarManager, infobars::InfoBarManager::Observer>
      infobar_observation_{this};
  mojo::Receiver<media_session::mojom::MediaSessionObserver> media_observer_{this};
  std::set<content::MediaPlayerId> playing_;
  std::unique_ptr<content::NavigationController::LoadURLParams> waiting_;
  std::u16string waiting_title_;
  bool crashed_ = false;
  base::RepeatingClosure restart_hang_monitor_;
  int hung_process_ = 0;
  std::optional<bool> reload_after_kill_;
  bool focus_when_ready_ = false;
  int net_error_ = 0;
  std::optional<SkColor> shown_on_;
  TabBackground background_;
  base::OneShotTimer background_wait_;
  std::unique_ptr<platform::SystemPage> system_page_;
  int system_pages_ = 0;
  std::optional<std::string> system_page_title_;
  std::string reported_title_;
  GURL output_restricted_at_;
  base::CancelableTaskTracker favicon_tracker_;
  base::CancelableTaskTracker history_tracker_;
  int system_page_document_ = 0;
  enum class SystemPageIconState {
    kAsking,
    kNoneKnown,
    kShown,
  };
  SystemPageIconState system_page_icon_ = SystemPageIconState::kShown;
  bool system_page_icon_none_ = false;
  TopBarProbeResult top_bar_{.top_center_occupied = true};
  base::WeakPtrFactory<Tab> weak_factory_{this};
};

}

#endif
