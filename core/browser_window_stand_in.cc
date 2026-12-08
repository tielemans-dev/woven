// Adapted from Ardia's ac_browser_window.mm (github.com/mantrakp04/ardia,
// engine/ardiacore/src/ardia/core, commit fce3a02ffb917d2902af4ce47b398ce8b03a440d).
// Copyright 2026 Mantra Patel. Licensed under the Apache License, Version 2.0; changed for this
// project: cut down to what a Browser needs, with the app's UI in place of Ardia's.

#include "browser_core/browser_window_stand_in.h"

#include <cstdio>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/agent_permissions.h"
#include "browser_core/held_keys.h"
#include "build/build_config.h"
#include "browser_core/autofill_offer.h"
#include "browser_core/dialog_keys.h"
#include "browser_core/host.h"
#include "browser_core/platform/window_views.h"
#include "browser_core/side_panel.h"
#include "browser_core/site_controls.h"
#include "browser_core/tab.h"
#include "browser_core/window.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/themes/theme_service.h"
#include "chrome/browser/ui/autofill/autofill_bubble_base.h"
#include "chrome/browser/ui/autofill/save_address_bubble_controller.h"
#include "chrome/browser/ui/autofill/update_address_bubble_controller.h"
#include "chrome/browser/ui/browser_window/public/browser_window_features.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_manager.h"
#include "chrome/browser/ui/exclusive_access/fullscreen_controller.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/unload_controller.h"
#include "chrome/browser/ui/views/bubble_anchor_util_views.h"
#include "chrome/browser/ui/views/eye_dropper/eye_dropper.h"
#include "components/input/native_web_keyboard_event.h"
#include "content/public/browser/eye_dropper.h"
#include "content/public/browser/keyboard_event_processing_result.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/mojom/window_show_state.mojom.h"
#include "ui/content_accelerators/accelerator_util.h"
#include "ui/display/types/display_constants.h"
#include "ui/gfx/range/range.h"
#include "ui/native_theme/native_theme.h"
#include "ui/views/focus/focus_manager.h"
#include "ui/views/widget/widget.h"

namespace browser_core {

namespace {

bool AskApp(bool (*callback)(void*, bc_id, const bc_key*),
            BrowserWindowInterface* browser,
            const input::NativeWebKeyboardEvent& event) {
  content::WebContents* contents =
      browser ? browser->GetTabStripModel()->GetActiveWebContents() : nullptr;
  if (!contents) {
    dialog_keys::KeyGate(event, "let go: the window has no active page");
  }
  return contents && Tab::AskAppAboutKey(callback, Tab::IdOf(contents), event,
                                         contents->IsFocusedElementEditable());
}

}

NoLocationBar::NoLocationBar() : LocationBar(nullptr) {}
NoLocationBar::~NoLocationBar() = default;

void NoLocationBar::UpdateContentSettingsIcons() {
  SiteControls::PopupsChanged(GetWebContents());
}

OmniboxView* NoLocationBar::GetOmniboxView() {
  return nullptr;
}
OmniboxPopupView* NoLocationBar::GetOmniboxPopupView() {
  return nullptr;
}
OmniboxController* NoLocationBar::GetOmniboxController() {
  return nullptr;
}
bool NoLocationBar::ShouldCloseOmniboxPopup(ui::MouseEvent* event) {
  return false;
}
content::WebContents* NoLocationBar::GetWebContents() {
  return browser_ ? browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
}
LocationBarModel* NoLocationBar::GetLocationBarModel() {
  return nullptr;
}
std::optional<bubble_anchor_util::AnchorConfiguration> NoLocationBar::GetChipAnchor() {
  return std::nullopt;
}
ChipController* NoLocationBar::GetChipController() {
  return nullptr;
}
ui::TrackedElement* NoLocationBar::GetAnchorOrNull() {
  return nullptr;
}
BrowserWindowInterface* NoLocationBar::GetBrowser() {
  return browser_;
}
Profile* NoLocationBar::GetProfile() {
  return browser_ ? browser_->GetProfile() : nullptr;
}
bool NoLocationBar::IsInitialized() const {
  return true;
}
bool NoLocationBar::IsVisible() const {
  return false;
}
bool NoLocationBar::IsDrawn() const {
  return false;
}
bool NoLocationBar::IsFullscreen() const {
  return false;
}
bool NoLocationBar::IsEditingOrEmpty() const {
  return false;
}
bool NoLocationBar::IsMouseHovered() const {
  return false;
}
bool NoLocationBar::IsFocusWithin() const {
  return false;
}
gfx::Rect NoLocationBar::Bounds() const {
  return gfx::Rect();
}
gfx::Rect NoLocationBar::BoundsInScreen() const {
  return gfx::Rect();
}
gfx::Size NoLocationBar::MinimumSize() const {
  return gfx::Size();
}
gfx::Size NoLocationBar::PreferredSize() const {
  return gfx::Size();
}
bool NoLocationBar::HasSecurityStateChanged() {
  return false;
}
LocationBarTesting* NoLocationBar::GetLocationBarForTesting() {
  return nullptr;
}

namespace {

class NoBubble : public autofill::AutofillBubbleBase {
 public:
  void Hide() override {}
  bool IsMouseHovered() const override { return false; }
};

autofill::AutofillBubbleBase* NoBubbleShown() {
  static NoBubble bubble;
  return &bubble;
}

}

autofill::AutofillBubbleBase* NoAutofillBubbles::ShowSaveCreditCardBubble(
    content::WebContents* web_contents,
    autofill::SaveCardBubbleController* controller,
    bool) {
  autofill::AutofillBubbleBase* offer = AutofillOffer::ShowCard(web_contents, controller);
  return offer ? offer : NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowIbanBubble(content::WebContents*,
                                                                autofill::IbanBubbleController*,
                                                                bool,
                                                                autofill::IbanBubbleType) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowOfferNotificationBubble(
    content::WebContents*,
    autofill::OfferNotificationBubbleController*,
    bool) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowSaveAutofillAiDataBubble(
    content::WebContents*,
    autofill::AutofillAiImportDataController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowAutofillAiLocalSaveNotification(
    content::WebContents*,
    autofill::AutofillAiImportDataController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowSaveAddressProfileBubble(
    content::WebContents* web_contents,
    std::unique_ptr<autofill::SaveAddressBubbleController> controller,
    bool) {
  autofill::AutofillBubbleBase* offer =
      AutofillOffer::ShowAddress(web_contents, std::move(controller));
  return offer ? offer : NoBubbleShown();
}
#if BUILDFLAG(ENABLE_DICE_SUPPORT)
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowAddressSignInPromo(
    content::WebContents*,
    const autofill::AutofillProfile&) {
  return NoBubbleShown();
}
#endif
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowUpdateAddressProfileBubble(
    content::WebContents*,
    std::unique_ptr<autofill::UpdateAddressBubbleController>,
    bool) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowFilledCardInformationBubble(
    content::WebContents*,
    autofill::FilledCardInformationBubbleController*,
    bool) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowVirtualCardEnrollBubble(
    content::WebContents*,
    autofill::VirtualCardEnrollBubbleController*,
    bool) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowVirtualCardEnrollConfirmationBubble(
    content::WebContents*,
    autofill::VirtualCardEnrollBubbleController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowMandatoryReauthBubble(
    content::WebContents*,
    autofill::MandatoryReauthBubbleController*,
    bool,
    autofill::MandatoryReauthBubbleType) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowSaveCardConfirmationBubble(
    content::WebContents*,
    autofill::SaveCardBubbleController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowSaveIbanConfirmationBubble(
    content::WebContents*,
    autofill::IbanBubbleController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowOmniboxAutofillBubble(
    content::WebContents*,
    autofill::OmniboxAutofillBubbleController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowPaymentsChurnedUsersBubble(
    content::WebContents*,
    autofill::PaymentsChurnedUsersBubbleController*,
    bool) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowPaymentsChurnedUsersConfirmationBubble(
    content::WebContents*,
    autofill::PaymentsChurnedUsersBubbleController*) {
  return NoBubbleShown();
}
autofill::AutofillBubbleBase* NoAutofillBubbles::ShowWalletReminderNoticeBubble(
    content::WebContents*,
    autofill::WalletReminderNoticeBubbleController*,
    bool) {
  return NoBubbleShown();
}

NoFindBar::NoFindBar() = default;
NoFindBar::~NoFindBar() = default;

FindBarController* NoFindBar::GetFindBarController() const {
  return controller_;
}
void NoFindBar::SetFindBarController(FindBarController* controller) {
  controller_ = controller;
}
void NoFindBar::Show(bool animate, bool focus) {
  visible_ = true;
}
void NoFindBar::Hide(bool animate) {
  visible_ = false;
}
void NoFindBar::SetFindTextAndSelectedRange(const std::u16string& find_text,
                                            const gfx::Range& selected_range) {
  find_text_ = find_text;
}
std::u16string_view NoFindBar::GetFindText() const {
  return find_text_;
}
gfx::Range NoFindBar::GetSelectedRange() const {
  return gfx::Range();
}
bool NoFindBar::IsFindBarVisible() const {
  return visible_;
}
bool NoFindBar::HasGlobalFindPasteboard() const {
  return BUILDFLAG(IS_MAC);
}
bool NoFindBar::CanPopulateFromSelectedText() {
  return true;
}
const FindBarTesting* NoFindBar::GetFindBarTesting() const {
  return nullptr;
}
bool NoFindBar::HasFocus() const {
  return false;
}
views::Widget* NoFindBar::GetHostWidget() {
  return nullptr;
}

BrowserWindowStandIn::BrowserWindowStandIn(base::WeakPtr<Window> window)
    : window_(std::move(window)), location_bar_(std::make_unique<NoLocationBar>()) {}

BrowserWindowStandIn::~BrowserWindowStandIn() {
  side_panel_.reset();
  autofill_bubbles_data_.reset();
  if (browser_) {
    browser_->GetFeatures().TearDownPreBrowserWindowDestruction();
  }
  if (window_) {
    window_->OnBrowserGone(browser_);
  }
}

void BrowserWindowStandIn::SetBrowser(BrowserWindowInterface* browser) {
  browser_ = browser;
  autofill_bubbles_data_.reset();
  autofill_bubbles_data_.emplace(browser->GetUnownedUserDataHost(), autofill_bubbles_);
  location_bar_->set_browser(browser);
  side_panel_ = std::make_unique<SidePanel>(browser);
  if (views::Widget* widget = this->widget()) {
    widget_observation_.Observe(widget);
  }
}

void BrowserWindowStandIn::LetGoOfPage() {
  ExclusiveAccessManager* manager = browser_ ? ExclusiveAccessManager::From(browser_) : nullptr;
  FullscreenController* controller = manager ? manager->fullscreen_controller() : nullptr;
  if (!controller || !controller->IsWindowFullscreenForTabOrPending()) {
    return;
  }
  base::WeakPtr<BrowserWindowStandIn> alive = weak_factory_.GetWeakPtr();
  letting_go_ = true;
  controller->WindowFullscreenStateChanged();
  if (alive) {
    letting_go_ = false;
  }
}

void BrowserWindowStandIn::DeleteBrowserWindow() {
  delete this;
}

views::Widget* BrowserWindowStandIn::widget() const {
  return window_ ? window_->widget() : nullptr;
}

bool BrowserWindowStandIn::IsActive() const {
  return widget() && widget()->IsActive();
}

bool BrowserWindowStandIn::IsMaximized() const {
  return widget() && widget()->IsMaximized();
}

bool BrowserWindowStandIn::IsMinimized() const {
  return widget() && widget()->IsMinimized();
}

bool BrowserWindowStandIn::IsFullscreen() const {
  return !letting_go_ && widget() && widget()->IsFullscreen();
}

gfx::NativeWindow BrowserWindowStandIn::GetNativeWindow() const {
  return widget() ? widget()->GetNativeWindow() : gfx::NativeWindow();
}

gfx::Rect BrowserWindowStandIn::GetRestoredBounds() const {
  return widget() ? widget()->GetRestoredBounds() : gfx::Rect();
}

ui::mojom::WindowShowState BrowserWindowStandIn::GetRestoredState() const {
  return ui::mojom::WindowShowState::kNormal;
}

gfx::Rect BrowserWindowStandIn::GetBounds() const {
  return widget() ? widget()->GetWindowBoundsInScreen() : gfx::Rect();
}

void BrowserWindowStandIn::Show() {
  if (!widget()) {
    return;
  }
  if (widget()->IsVisible()) {
    widget()->Activate();
    return;
  }
  widget()->Show();
}

bool BrowserWindowStandIn::IsVisible() const {
  return widget() && widget()->IsVisible();
}

void BrowserWindowStandIn::ShowInactive() {
  if (widget()) {
    widget()->ShowInactive();
  }
}

void BrowserWindowStandIn::Close() {
  if (window_ && window_->KeepsBrowsers()) {
    return;
  }
  if (browser_) {
    UnloadController::From(browser_)->OnWindowClosing();
  }
}

void BrowserWindowStandIn::Activate() {
#if BUILDFLAG(IS_WIN)
  if (widget() && widget()->IsActive()) {
    return;
  }
#endif
  if (widget()) {
    widget()->Activate();
  }
}

void BrowserWindowStandIn::Maximize() {
  if (widget()) {
    widget()->Maximize();
  }
}

void BrowserWindowStandIn::Minimize() {
  if (widget()) {
    widget()->Minimize();
  }
}

void BrowserWindowStandIn::Restore() {
  if (widget()) {
    widget()->Restore();
  }
}

void BrowserWindowStandIn::SetBounds(const gfx::Rect& bounds) {
  if (widget()) {
    widget()->SetBounds(bounds);
  }
}

void BrowserWindowStandIn::FlashFrame(bool flash) {
  if (widget()) {
    widget()->FlashFrame(flash);
  }
}

ui::ZOrderLevel BrowserWindowStandIn::GetZOrderLevel() const {
  return widget() ? widget()->GetZOrderLevel() : ui::ZOrderLevel::kNormal;
}

void BrowserWindowStandIn::SetZOrderLevel(ui::ZOrderLevel order) {
  if (widget()) {
    widget()->SetZOrderLevel(order);
  }
}

bool BrowserWindowStandIn::IsOnCurrentWorkspace() const {
  return true;
}

bool BrowserWindowStandIn::IsVisibleOnScreen() const {
  return IsVisible();
}

bool BrowserWindowStandIn::DoBrowserControlsShrinkRendererSize(
    const content::WebContents* contents) const {
  return false;
}

ui::NativeTheme* BrowserWindowStandIn::GetNativeTheme() {
  return ui::NativeTheme::GetInstanceForNativeUi();
}

const ui::ThemeProvider* BrowserWindowStandIn::GetThemeProvider() const {
  return browser_ ? &ThemeService::GetThemeProviderForProfile(browser_->GetProfile()) : nullptr;
}

const ui::ColorProvider* BrowserWindowStandIn::GetColorProvider() const {
  return widget() ? widget()->GetColorProvider() : nullptr;
}

int BrowserWindowStandIn::GetTopControlsHeight() const {
  return 0;
}

std::vector<StatusBubble*> BrowserWindowStandIn::GetStatusBubbles() {
  return {};
}

gfx::Size BrowserWindowStandIn::GetContentsSize() const {
  return widget() ? widget()->GetClientAreaBoundsInScreen().size() : gfx::Size();
}

autofill::AutofillBubbleHandler* BrowserWindowStandIn::GetAutofillBubbleHandler() {
  return &autofill_bubbles_;
}

LocationBar* BrowserWindowStandIn::GetLocationBar() const {
  return location_bar_.get();
}

ui::AcceleratorProvider* BrowserWindowStandIn::GetAcceleratorProvider() {
  return this;
}

void BrowserWindowStandIn::UpdateToolbar(content::WebContents* contents) {
  if (!contents && browser_) {
    ResetToolbarTabState(browser_->GetTabStripModel()->GetActiveWebContents());
  }
}

void BrowserWindowStandIn::ResetToolbarTabState(content::WebContents* contents) {
  if (Tab* tab = contents ? Tab::FromWebContents(contents) : nullptr) {
    tab->StateChanged();
  }
}

bool BrowserWindowStandIn::UpdateToolbarSecurityState() {
  return false;
}

bool BrowserWindowStandIn::IsTabStripEditable() const {
  return true;
}

bool BrowserWindowStandIn::IsToolbarVisible() const {
  return false;
}

bool BrowserWindowStandIn::IsToolbarShowing() const {
  return false;
}

bool BrowserWindowStandIn::IsLocationBarVisible() const {
  return false;
}

ShowTranslateBubbleResult BrowserWindowStandIn::ShowTranslateBubble(
    content::WebContents* contents,
    translate::TranslateStep step,
    const std::string& source_language,
    const std::string& target_language,
    translate::TranslateErrors error_type,
    bool is_user_gesture) {
  return ShowTranslateBubbleResult::kBrowserWindowNotValid;
}

DownloadBubbleUIController* BrowserWindowStandIn::GetDownloadBubbleUIController() {
  return nullptr;
}

void BrowserWindowStandIn::ConfirmBrowserCloseWithPendingDownloads(
    int download_count,
    DownloadCloseType dialog_type,
    base::OnceCallback<void(bool)> callback) {
#if !BUILDFLAG(IS_MAC)
  if (window_) {
    window_->AskAboutDownloads(download_count, dialog_type != DownloadCloseType::kBrowserShutdown,
                               std::move(callback));
    return;
  }
#endif
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(std::move(callback), true));
}

content::KeyboardEventProcessingResult BrowserWindowStandIn::PreHandleKeyboardEvent(
    const input::NativeWebKeyboardEvent& event) {
  content::WebContents* contents =
      browser_ ? browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
  if (contents && held_keys::Holds(Tab::IdOf(contents), event)) {
    dialog_keys::KeyGate(event, "kept: held for a field of the app's");
    return content::KeyboardEventProcessingResult::HANDLED;
  }
  return AskApp(Host().tab_key_before_page, browser_, event)
             ? content::KeyboardEventProcessingResult::HANDLED
             : content::KeyboardEventProcessingResult::NOT_HANDLED;
}

bool BrowserWindowStandIn::HandleKeyboardEvent(const input::NativeWebKeyboardEvent& event) {
  content::WebContents* contents =
      browser_ ? browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
  const bc_id tab = contents ? Tab::IdOf(contents) : 0;
  if (held_keys::AnsweredLate(event)) {
    dialog_keys::KeyGate(event, "dropped: the page answered after the app stopped waiting");
    return true;
  }
  const base::TimeTicks key = event.TimeStamp();
  const bool ran = RunPageLeftKey(event);
  if (Tab* each = ran && tab ? Tab::Get(tab) : nullptr) {
    each->PageKeyTakenBack(key);
  }
  return ran;
}

bool BrowserWindowStandIn::RunPageLeftKey(const input::NativeWebKeyboardEvent& event) {
  views::Widget* widget = this->widget();
  views::FocusManager* focus_manager = widget ? widget->GetFocusManager() : nullptr;
  views::FocusManager* dialog_keys = focus_manager;
#if BUILDFLAG(IS_WIN)
  if (views::Widget* dialog = widget ? platform::PageDialog(widget) : nullptr) {
    dialog_keys = dialog->GetFocusManager();
  }
#endif
  if (dialog_keys &&
      dialog_keys->IsAcceleratorRegistered(ui::GetAcceleratorFromNativeWebKeyboardEvent(event)) &&
      unhandled_keyboard_event_handler_.HandleKeyboardEvent(event, dialog_keys)) {
    return true;
  }
  if (AskApp(Host().tab_key_unhandled, browser_, event)) {
    return true;
  }
  return focus_manager &&
         unhandled_keyboard_event_handler_.HandleKeyboardEvent(event, focus_manager);
}

std::unique_ptr<FindBar> BrowserWindowStandIn::CreateFindBar() {
  return std::make_unique<NoFindBar>();
}

web_modal::WebContentsModalDialogHost* BrowserWindowStandIn::GetWebContentsModalDialogHost() {
  return window_.get();
}

web_modal::WebContentsModalDialogHost* BrowserWindowStandIn::GetWebContentsModalDialogHostFor(
    content::WebContents* web_contents) {
  return window_.get();
}

void BrowserWindowStandIn::ShowHatsDialog(
    const std::string& site_id,
    const std::optional<std::string>& hats_histogram_name,
    const std::optional<uint64_t> hats_survey_ukm_id,
    base::OnceClosure success_callback,
    base::OnceClosure failure_callback,
    const SurveyBitsData& product_specific_bits_data,
    const SurveyStringData& product_specific_string_data) {
  std::move(failure_callback).Run();
}

ExclusiveAccessContext* BrowserWindowStandIn::GetExclusiveAccessContext() {
  return this;
}

std::string BrowserWindowStandIn::GetWorkspace() const {
  return std::string();
}

bool BrowserWindowStandIn::IsVisibleOnAllWorkspaces() const {
  return false;
}

void BrowserWindowStandIn::ShowEmojiPanel() {
  if (widget()) {
    widget()->ShowEmojiPanel();
  }
}

std::unique_ptr<content::EyeDropper> BrowserWindowStandIn::OpenEyeDropper(
    content::RenderFrameHost* frame,
    content::EyeDropperListener* listener) {
  if (NoColorPicker(frame)) {
    return nullptr;
  }
  return ShowEyeDropper(frame, listener);
}

bool BrowserWindowStandIn::IsUnframedModeEnabled() const {
  return false;
}

bool BrowserWindowStandIn::GetCanResize() {
  return true;
}

ui::mojom::WindowShowState BrowserWindowStandIn::GetWindowShowState() const {
  if (IsMinimized()) {
    return ui::mojom::WindowShowState::kMinimized;
  }
  if (IsFullscreen()) {
    return ui::mojom::WindowShowState::kFullscreen;
  }
  if (IsMaximized()) {
    return ui::mojom::WindowShowState::kMaximized;
  }
  return ui::mojom::WindowShowState::kNormal;
}

BrowserView* BrowserWindowStandIn::AsBrowserView() {
  return nullptr;
}

Profile* BrowserWindowStandIn::GetProfile() {
  return browser_ ? browser_->GetProfile() : nullptr;
}

void BrowserWindowStandIn::EnterFullscreen(const url::Origin& origin,
                                           ExclusiveAccessBubbleType bubble_type,
                                           FullscreenTabParams fullscreen_tab_params) {
#if BUILDFLAG(IS_WIN)
  base::WeakPtr<BrowserWindowStandIn> alive = weak_factory_.GetWeakPtr();
  ExclusiveAccessManager* manager = browser_ ? ExclusiveAccessManager::From(browser_) : nullptr;
  FullscreenController* controller = manager ? manager->fullscreen_controller() : nullptr;
  Tab* tab = controller && controller->IsTabFullscreen()
                 ? Tab::FromWebContents(controller->exclusive_access_tab())
                 : nullptr;
  if (tab) {
    tab->EnteredFullScreen();
  }
  if (!alive) {
    return;
  }
#endif
  PutFullscreen(true, fullscreen_tab_params.display_id);
}

void BrowserWindowStandIn::ExitFullscreen() {
  PutFullscreen(false, display::kInvalidDisplayId);
}

void BrowserWindowStandIn::PutFullscreen(bool fullscreen, int64_t display_id) {
  views::Widget* widget = this->widget();
  if (!widget) {
    return;
  }
  base::WeakPtr<BrowserWindowStandIn> alive = weak_factory_.GetWeakPtr();
  if (!BUILDFLAG(IS_MAC) && !fullscreen && window_) {
    window_->LeaveFullScreen();
  } else {
    platform::HoldPagesForResize(widget);
    widget->SetFullscreen(fullscreen, display_id);
  }
#if !BUILDFLAG(IS_MAC)
  ExclusiveAccessManager* manager = alive ? ExclusiveAccessManager::From(browser_) : nullptr;
  if (manager) {
    manager->fullscreen_controller()->WindowFullscreenStateChanged();
  }
#endif
}

void BrowserWindowStandIn::UpdateExclusiveAccessBubble(
    const ExclusiveAccessBubbleParams& params,
    ExclusiveAccessBubbleHideCallback first_hide_callback) {
  if (first_hide_callback) {
    std::move(first_hide_callback).Run(ExclusiveAccessBubbleHideReason::kNotShown);
  }
}

bool BrowserWindowStandIn::IsExclusiveAccessBubbleDisplayed() const {
  return false;
}

content::WebContents* BrowserWindowStandIn::GetWebContentsForExclusiveAccess() {
  return browser_ ? browser_->GetTabStripModel()->GetActiveWebContents() : nullptr;
}

bool BrowserWindowStandIn::CanUserEnterFullscreen() const {
  return true;
}

bool BrowserWindowStandIn::CanUserExitFullscreen() const {
  return true;
}

bool BrowserWindowStandIn::GetAcceleratorForCommandId(int command_id,
                                                      ui::Accelerator* accelerator) const {
  return false;
}

void BrowserWindowStandIn::OnWidgetShowStateChanged(views::Widget* widget) {
#if !BUILDFLAG(IS_MAC)
  if (!IsFullscreen() && window_ && window_->FullScreenForPage()) {
    window_->LeaveFullScreen();
  }
#endif
  ExclusiveAccessManager* manager = ExclusiveAccessManager::From(browser_);
  if (!manager) {
    return;
  }
  FullscreenController* controller = manager->fullscreen_controller();
  content::WebContents* page = controller->exclusive_access_tab();
  if (page && controller->IsTabFullscreen() && IsFullscreen() &&
      controller->GetFullscreenState(page).target_display_id !=
          FullscreenController::GetDisplayId(*page)) {
    fprintf(stderr, "browser: page full screen ended, its display gone\n");
    page->ExitFullscreen(true);
  }
  controller->WindowFullscreenStateChanged();
}

void BrowserWindowStandIn::OnWidgetDestroying(views::Widget* widget) {
  widget_observation_.Reset();
}

}
