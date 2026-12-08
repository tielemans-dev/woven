#include <algorithm>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "base/compiler_specific.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/notreached.h"
#include "base/numerics/safe_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "browser_core/ad_block.h"
#include "browser_core/agent_page.h"
#include "browser_core/api_internal.h"
#include "browser_core/arrange.h"
#include "browser_core/arrangement.h"
#include "browser_core/autofill_menu.h"
#include "browser_core/autofill_offer.h"
#include "browser_core/bluetooth_pair.h"
#include "browser_core/board.h"
#include "browser_core/boosts.h"
#include "browser_core/capture.h"
#include "browser_core/cast_dialog.h"
#include "browser_core/developer_mode.h"
#include "browser_core/device_chooser.h"
#include "browser_core/drm_request.h"
#include "browser_core/find.h"
#include "browser_core/host.h"
#include "browser_core/page_dialog.h"
#include "browser_core/page_menu.h"
#include "browser_core/page_text.h"
#include "browser_core/page_translate.h"
#include "browser_core/password_offer.h"
#include "browser_core/permission_question.h"
#include "browser_core/platform/playready.h"
#include "browser_core/point.h"
#include "browser_core/profiles.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/site_controls.h"
#include "browser_core/system_engine.h"
#include "browser_core/tab.h"
#include "browser_core/widevine.h"
#include "build/build_config.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/navigator/browser_navigator_params_utils.h"
#include "components/tabs/public/tab_interface.h"
#include "components/zoom/page_zoom.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "url/gurl.h"

using browser_core::api::CopyString;
using browser_core::api::LoadedProfile;

bool bc_system_engine_available(void) {
  return browser_core::system_engine::Available();
}

bool bc_system_engine_on(void) {
  return browser_core::system_engine::On();
}

void bc_set_system_engine_on(bool on) {
  browser_core::system_engine::SetOn(on);
}

static size_t CopyLines(const std::vector<std::string>& all, char* out, size_t capacity) {
  std::string lines;
  for (const std::string& each : all) {
    lines += (lines.empty() ? "" : "\n") + each;
  }
  return CopyString(lines, out, capacity);
}

size_t bc_system_engine_sites(bc_id profile_id, char* sites, size_t capacity) {
  return CopyLines(browser_core::system_engine::Sites(LoadedProfile(profile_id)), sites, capacity);
}

size_t bc_system_engine_kept_sites(bc_id profile_id, char* sites, size_t capacity) {
  return CopyLines(browser_core::system_engine::KeptSites(LoadedProfile(profile_id)), sites,
                   capacity);
}

void bc_system_engine_use_site(bc_id profile_id, const char* site, bool on) {
  if (Profile* profile = LoadedProfile(profile_id); profile && site) {
    browser_core::system_engine::UseSite(profile, site, on);
  }
}

bool bc_tab_set_system_engine(bc_id id, bool on) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  const GURL url = contents ? browser_core::Tab::PageUrl(contents) : GURL();
  if (!url.SchemeIsHTTPOrHTTPS() || !browser_core::system_engine::Allowed(id)) {
    return false;
  }
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  if (on) {
    if (!browser_core::Tab::FromWebContents(contents)->UseSystemEngine(url)) {
      return false;
    }
    browser_core::system_engine::Remember(profile, url);
    return true;
  }
  browser_core::system_engine::Forget(profile, url);
  browser_core::CloseMediaNote(contents);
  browser_core::system_engine::ReturnToChromium(profile, url);
  return true;
}

void bc_tab_close_media_note(bc_id id) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    browser_core::CloseMediaNote(contents);
  }
}

int bc_widevine(void) {
  return browser_core::widevine::State();
}

void bc_widevine_download(void) {
  browser_core::widevine::Download();
}

void bc_widevine_remove(void) {
  browser_core::widevine::Remove();
}

int bc_playready_needs() {
  return browser_core::platform::PlayReadyNeeds();
}

void bc_tab_stop(bc_id id) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    browser_core::Tab::FromWebContents(contents)->Stop();
  }
}

size_t bc_tab_find_open(bc_id id, char* text, size_t capacity) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  const std::u16string open =
      contents ? browser_core::FindInPage::GetOrCreateForWebContents(contents)->Open()
               : std::u16string();
  return CopyString(base::UTF16ToUTF8(open), text, capacity);
}

void bc_tab_find(bc_id id, const char* text, bool forward) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id); contents && text) {
    browser_core::FindInPage::GetOrCreateForWebContents(contents)->Find(base::UTF8ToUTF16(text),
                                                                        forward);
  }
}

void bc_tab_find_close(bc_id id) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (browser_core::FindInPage* find =
          contents ? browser_core::FindInPage::FromWebContents(contents) : nullptr) {
    find->Close();
  }
}

void bc_tab_element_at(bc_id id, double x, double y) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    browser_core::PageCapture::GetOrCreateForWebContents(contents)->ElementAt(gfx::PointF(x, y));
  }
}

void bc_tab_capture(bc_id id, uint64_t request, bool full_page, bc_rect rect) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    browser_core::PageCapture::GetOrCreateForWebContents(contents)->Capture(
        request, full_page, gfx::RectF(rect.x, rect.y, rect.width, rect.height));
  }
}

void bc_tab_picture(bc_id id, uint64_t request, int width, int height) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    browser_core::PicturePage(contents, request, gfx::Size(std::max(width, 0), std::max(height, 0)));
  }
}

void bc_tab_read_text(bc_id id, uint64_t request) {
  if (content::WebContents* contents = browser_core::Tab::FromId(id)) {
    base::ScopedClosureRunner lift = browser_core::LiftWhileWorking(*contents);
    browser_core::PageText::GetOrCreateForWebContents(contents)->Read(request, std::move(lift));
  } else if (browser_core::Host().tab_text) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](bc_id tab, uint64_t request) {
                         if (browser_core::Host().tab_text) {
                           browser_core::Host().tab_text(browser_core::Host().context, tab,
                                                         request, nullptr);
                         }
                       },
                       id, request));
  }
}

void bc_tab_translate_read(bc_id id, uint64_t request) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  auto* translate = contents && browser_core::Tab::Loaded(id)
                        ? browser_core::PageTranslate::FromWebContents(contents)
                        : nullptr;
  if (translate) {
    translate->Read(request);
  } else {
    browser_core::PageTranslate::ReportNoTexts(id, request);
  }
}

void bc_tab_translate_show(bc_id id, uint64_t request, const char* texts) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  auto* translate = contents ? browser_core::PageTranslate::FromWebContents(contents) : nullptr;
  if (translate && texts) {
    translate->Show(request, texts);
  }
}

void bc_tab_translate_revert(bc_id id) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (auto* translate =
          contents ? browser_core::PageTranslate::FromWebContents(contents) : nullptr) {
    translate->Revert();
  }
}

void bc_tab_capture_end(bc_id id) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (browser_core::PageCapture* capture =
          contents ? browser_core::PageCapture::FromWebContents(contents) : nullptr) {
    capture->End();
  }
}

bool bc_board_add_capture(bc_id profile, const char* id, const uint8_t* png, size_t size) {
  if (!id || !png || size == 0) {
    return false;
  }
  const std::string dir = browser_core::ProfileDir(profile);
  Profile* loaded = dir.empty() ? nullptr : browser_core::ProfileFor(dir);
  if (!loaded || browser_core::DirOf(loaded) != dir) {
    return false;
  }
  auto added = base::BindOnce(
      [](bc_id profile, std::string id, bool arrived) {
        if (browser_core::Host().board_capture_added) {
          browser_core::Host().board_capture_added(browser_core::Host().context, profile,
                                                   id.c_str(), arrived);
        }
      },
      profile, std::string(id));
  // SAFETY: the app passes the PNG tab_captured gave it, |size| bytes.
  return browser_core::AddCapture(loaded, id, UNSAFE_BUFFERS(base::span<const uint8_t>(png, size)),
                                  std::move(added));
}

void bc_tab_answer_permission(bc_id id, int answer) {
  browser_core::PermissionQuestion::Answer(id, answer);
}

bool bc_tab_permission_quiet(bc_id id) {
  return browser_core::PermissionQuestion::Quiet(id);
}

void bc_tab_answer_dialog(bc_id tab,
                          bc_id dialog,
                          bool accept,
                          const char* text,
                          const char* password,
                          bool checked) {
  browser_core::PageDialog::Answer(
      tab, dialog,
      {.accept = accept,
       .text = base::UTF8ToUTF16(text ? text : ""),
       .password = base::UTF8ToUTF16(password ? password : ""),
       .checked = checked});
}

void bc_tab_site_controls(bc_id id) {
  browser_core::SiteControls::Open(id);
}

void bc_site_controls_close(void) {
  browser_core::SiteControls::Close();
}

void bc_tab_cast(bc_id id) {
  browser_core::CastDialog::Open(id);
}

void bc_cast_close(void) {
  browser_core::CastDialog::Close();
}

void bc_tab_cast_to(bc_id id, const char* device) {
  browser_core::CastDialog::To(id, device);
}

void bc_tab_choose_device(bc_id id, const char* device) {
  browser_core::DeviceChooser::Choose(id, device);
}

void bc_tab_cancel_chooser(bc_id id) {
  browser_core::DeviceChooser::Cancel(id);
}

void bc_tab_scan_devices(bc_id id) {
  browser_core::DeviceChooser::Scan(id);
}

void bc_tab_device_settings(bc_id id) {
  browser_core::DeviceChooser::Settings(id);
}

void bc_tab_pair(bc_id id, const char* pin) {
  browser_core::BluetoothPair::Pair(id, pin);
}

void bc_tab_cancel_pair(bc_id id) {
  browser_core::BluetoothPair::Cancel(id);
}

void bc_tab_pair_for_testing(bc_id id, int kind) {
  browser_core::BluetoothPair::ShowForTesting(id, kind);
}

void bc_tab_remove_site_device(bc_id id, size_t index) {
  browser_core::SiteControls::RemoveDevice(id, index);
}

void bc_tab_set_site_permission(bc_id id, int type, int value) {
  browser_core::SiteControls::SetPermission(id, type, value);
}

void bc_tab_reset_site_permissions(bc_id id) {
  browser_core::SiteControls::Reset(id);
}

void bc_tab_set_ad_blocking(bc_id id, bool on) {
  browser_core::SiteControls::SetAdBlocking(id, on);
}

size_t bc_ad_blocking_off_sites(bc_id profile_id, char* sites, size_t capacity) {
  std::string lines;
  if (Profile* profile = LoadedProfile(profile_id)) {
    for (const std::string& site : browser_core::AdBlockingOffSites(profile)) {
      lines += (lines.empty() ? "" : "\n") + site;
    }
  }
  return CopyString(lines, sites, capacity);
}

void bc_ad_blocking_turn_on_site(bc_id profile_id, const char* site) {
  if (Profile* profile = LoadedProfile(profile_id); profile && site) {
    browser_core::TurnOnAdBlockingOnSite(profile, site);
  }
}

void bc_tab_set_developer_mode(bc_id id, bool on) {
  if (browser_core::Tab* tab = browser_core::Tab::Get(id)) {
    browser_core::developer_mode::Set(tab->profile(), tab->Url(), on);
  }
}
size_t bc_developer_mode_sites(bc_id profile_id, char* sites, size_t capacity) {
  std::string lines;
  if (Profile* profile = LoadedProfile(profile_id)) {
    for (const std::string& site : browser_core::developer_mode::Sites(profile)) {
      lines += (lines.empty() ? "" : "\n") + site;
    }
  }
  return CopyString(lines, sites, capacity);
}
void bc_developer_mode_turn_off_site(bc_id profile_id, const char* site) {
  if (Profile* profile = LoadedProfile(profile_id); profile && site) {
    browser_core::developer_mode::TurnOff(profile, site);
  }
}

void bc_profile_set_boost(bc_id profile, const char* site, const char* css) {
  browser_core::Boosts::Set(profile, site ? site : "", css ? css : "");
}

void bc_space_set_boost_colors(bc_id space, const bc_boost_colors* colors) {
  browser_core::Boosts::SetSpaceColors(space, colors);
}

namespace {

int ScriptState(browser_core::boost_script::State state) {
  switch (state) {
    case browser_core::boost_script::State::kOn:
      return BC_BOOST_SCRIPT_ON;
    case browser_core::boost_script::State::kNew:
      return BC_BOOST_SCRIPT_NEW;
    case browser_core::boost_script::State::kChanged:
      return BC_BOOST_SCRIPT_CHANGED;
    case browser_core::boost_script::State::kTooLarge:
      return BC_BOOST_SCRIPT_TOO_LARGE;
  }
  NOTREACHED();
}

std::string_view Bytes(const char* script, size_t size) {
  return script ? std::string_view(script, size) : std::string_view();
}

}

int bc_profile_set_boost_script(bc_id profile, const char* site, const char* script, size_t size) {
  return ScriptState(browser_core::Boosts::SetScript(
      profile, site ? site : "",
      script ? std::optional<std::string_view>(Bytes(script, size)) : std::nullopt));
}

int bc_profile_boost_script_state(bc_id profile,
                                  const char* site,
                                  const char* script,
                                  size_t size) {
  return ScriptState(
      browser_core::Boosts::ScriptState(profile, site ? site : "", Bytes(script, size)));
}

bool bc_profile_turn_on_boost_script(bc_id profile,
                                     const char* site,
                                     const char* script,
                                     size_t size) {
  return browser_core::Boosts::TurnOnScript(profile, site ? site : "", Bytes(script, size));
}

void bc_profile_forget_boost_script(bc_id profile, const char* site) {
  browser_core::Boosts::ForgetScript(profile, site ? site : "");
}

void bc_tab_boost_zap(bc_id id, bool on) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (browser_core::Boosts* boosts =
          contents ? browser_core::Boosts::FromWebContents(contents) : nullptr) {
    boosts->Zap(on);
  }
}

void bc_arrange_set_lift(const bc_arrange_lift* lift) {
  if (!lift) {
    return;
  }
  const auto size = [](double value) { return browser_core::arrangement::Within(value, 0, 64, 0); };
  browser_core::Arrange::SetLift({.rim = lift->rim,
                                  .outline = lift->outline,
                                  .shadow = lift->shadow,
                                  .outline_blur = size(lift->outline_blur),
                                  .shadow_y = size(lift->shadow_y),
                                  .shadow_blur = size(lift->shadow_blur)});
}

bool bc_tab_arrange(bc_id id, bool on, const bc_arrange_look* look) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  browser_core::Arrange* arrange =
      contents ? browser_core::Arrange::FromWebContents(contents) : nullptr;
  if (!arrange) {
    return false;
  }
  if (!on || !look) {
    arrange->End(false);
    return false;
  }
  browser_core::Arrange::Look marks = {
      .accent = look->accent,
      .label = look->label,
      .ink = look->ink,
      .line_width = look->line,
      .radius = look->radius,
      .other = look->other ? look->other : "",
  };
  const browser_core::Arrange::Look defaults;
  marks.rest = browser_core::arrangement::Within(look->rest, 0.05, 1, defaults.rest);
  marks.room_omega =
      browser_core::arrangement::Within(look->room_omega, 5, 100, defaults.room_omega);
  marks.land_response =
      browser_core::arrangement::Within(look->land_response, 0.05, 1, defaults.land_response);
  marks.land_damping =
      browser_core::arrangement::Within(look->land_damping, 0.2, 0.99, defaults.land_damping);
  for (size_t i = 0; look->kinds && i < look->count; ++i) {
    if (look->kinds[i].kind && look->kinds[i].word) {
      marks.kinds.emplace_back(look->kinds[i].kind, look->kinds[i].word);
    }
  }
  return arrange->Start(marks);
}

int bc_tab_may_point(bc_id id, const char* agent) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  return contents ? browser_core::PagePoint::May(*contents, agent ? agent : "")
                  : BC_POINT_NOT_WEB;
}

int bc_tab_point(bc_id id, const char* agent, bool on) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  browser_core::PagePoint* point =
      contents ? browser_core::PagePoint::FromWebContents(contents) : nullptr;
  if (!point) {
    return BC_POINT_NOT_WEB;
  }
  if (!on) {
    point->End(false);
    return BC_POINT_CAN;
  }
  return point->Start(agent ? agent : "");
}

void bc_tab_point_do(bc_id id, int action) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (browser_core::PagePoint* point =
          contents ? browser_core::PagePoint::FromWebContents(contents) : nullptr) {
    point->Do(action);
  }
}

void bc_tab_arrange_do(bc_id id, int action) {
  content::WebContents* contents = browser_core::Tab::FromId(id);
  if (browser_core::Arrange* arrange =
          contents ? browser_core::Arrange::FromWebContents(contents) : nullptr) {
    arrange->Do(action);
  }
}

int bc_profile_set_arrangement(bc_id profile,
                               const char* site,
                               const char* arrangement,
                               size_t size) {
  return browser_core::Arrange::Set(
      profile, site ? site : "",
      arrangement ? std::optional<std::string_view>(std::string_view(arrangement, size))
                  : std::nullopt);
}

bool bc_profile_turn_on_arrangement(bc_id profile,
                                    const char* site,
                                    const char* arrangement,
                                    size_t size) {
  return site && arrangement &&
         browser_core::Arrange::TurnOn(profile, site, std::string_view(arrangement, size));
}

void bc_tab_picture_in_picture(bc_id id) {
  browser_core::SiteControls::PictureInPicture(id);
}

void bc_tab_show_certificate(bc_id id) {
  browser_core::SiteControls::ShowCertificate(id);
}

void bc_tab_answer_offer(bc_id id, int answer, const char* username) {
  if (browser_core::AutofillOffer::Answer(id, answer)) {
    return;
  }
  browser_core::PasswordOffer::Answer(id, answer, username);
}

void bc_tab_show_offer(bc_id id) {
  browser_core::PasswordOffer::ShowAgain(id);
}

bool bc_tab_show_autofill(bc_id id, bool logins) {
  return browser_core::AutofillMenu::Show(id, logins);
}

void bc_tab_close_page_menu(bc_id id, int command) {
  browser_core::PageMenu::Close(id, command);
}
