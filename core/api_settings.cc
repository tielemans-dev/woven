#include <cstdint>
#include <optional>
#include <string>

#include "base/functional/bind.h"
#include "base/time/time.h"
#include "browser_core/ad_block.h"
#include "browser_core/api_internal.h"
#include "browser_core/archive.h"
#include "browser_core/auto_archive.h"
#include "browser_core/battery_saver.h"
#include "browser_core/crash_reports.h"
#include "browser_core/daily_count.h"
#include "browser_core/extensions.h"
#include "browser_core/favicon.h"
#include "browser_core/idle_unload.h"
#include "browser_core/install_question.h"
#include "browser_core/link_target.h"
#include "browser_core/profiles.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/settings_values.h"
#include "browser_core/webrtc.h"
#include "browser_core/window.h"
#include "build/build_config.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/navigator/browser_navigator_params_utils.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/display/screen.h"
#include "ui/views/widget/widget.h"
#include "url/gurl.h"

using browser_core::api::ToRect;
using browser_core::api::CopyString;
using browser_core::api::LoadedProfile;

void bc_extension_answer(bc_id question, bool accept) {
  browser_core::InstallQuestion::Answer(question, accept);
}

void bc_extensions_report() {
  browser_core::ReportExtensions();
}

void bc_extension_set_pinned(bc_id profile_id, const char* id, bool pinned) {
  if (Profile* profile = LoadedProfile(profile_id); profile && id) {
    browser_core::SetExtensionPinned(profile, id, pinned);
  }
}

bool bc_extension_remove(bc_id profile_id, const char* id) {
  Profile* profile = LoadedProfile(profile_id);
  return profile && id && browser_core::RemoveExtension(profile, id);
}

void bc_extension_crash_told(bc_id profile_id, const char* id) {
  if (Profile* profile = LoadedProfile(profile_id); profile && id) {
    browser_core::ExtensionCrashTold(profile, id);
  }
}

bool bc_extension_turn_on(bc_id profile_id, const char* id) {
  Profile* profile = LoadedProfile(profile_id);
  return profile && id && browser_core::TurnOnExtension(profile, id);
}

bool bc_window_run_extension(bc_id window_id, const char* id, bc_rect anchor) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && id && window->RunExtension(id, ToRect(anchor));
}

bool bc_window_run_extension_command(bc_id window_id, const char* id, const char* name) {
  browser_core::Window* window = browser_core::Window::FromId(window_id);
  return window && id && name && window->RunExtensionCommand(id, name);
}

bc_id bc_archive_clear(void) {
  return browser_core::RemoveAllArchived();
}

bc_id bc_archive_remove(bc_id archived) {
  return browser_core::RemoveArchived(archived);
}

size_t bc_archive_undo_remove(bc_id removal) {
  return browser_core::UndoRemoved(removal);
}

double bc_archive_after(void) {
  return browser_core::UserSettings().archive_after.InSecondsF();
}

void bc_set_archive_after(double seconds) {
  if (!(seconds > 0)) {
    return;
  }
  browser_core::UserSettings().archive_after = base::Seconds(seconds);
  browser_core::ScheduleAutoArchive();
  browser_core::SessionChanged();
}

double bc_little_archive_after(void) {
  return browser_core::UserSettings().little_archive_after.InSecondsF();
}

void bc_set_little_archive_after(double seconds) {
  if (!(seconds > 0)) {
    return;
  }
  browser_core::UserSettings().little_archive_after = base::Seconds(seconds);
  browser_core::ScheduleAutoArchive();
  browser_core::SessionChanged();
}

bool bc_little_windows(void) {
  return browser_core::UserSettings().little_windows;
}

void bc_set_little_windows(bool on) {
  browser_core::UserSettings().little_windows = on;
  browser_core::SessionChanged();
}

bool bc_haptics(void) {
  return browser_core::UserSettings().haptics;
}

void bc_set_haptics(bool haptics) {
  browser_core::UserSettings().haptics = haptics;
  browser_core::SessionChanged();
}

int bc_appearance(void) {
  return browser_core::UserSettings().appearance;
}

void bc_set_appearance(int appearance) {
  if (appearance < 0 || appearance > 2 || appearance == browser_core::UserSettings().appearance) {
    return;
  }
  browser_core::UserSettings().appearance = appearance;
  browser_core::ApplyAppearance();
  browser_core::SessionChanged();
}

bool bc_space_header(void) {
  return browser_core::UserSettings().space_header;
}

void bc_set_space_header(bool shown) {
  browser_core::UserSettings().space_header = shown;
  browser_core::SessionChanged();
}

bool bc_link_previews(void) {
  return browser_core::UserSettings().link_previews;
}

void bc_set_link_previews(bool previews) {
  browser_core::UserSettings().link_previews = previews;
  browser_core::SessionChanged();
}

bool bc_option_reveals_sidebar(void) {
  return browser_core::UserSettings().option_reveals_sidebar;
}

void bc_set_option_reveals_sidebar(bool reveals) {
  browser_core::UserSettings().option_reveals_sidebar = reveals;
  browser_core::SessionChanged();
}

int bc_hover_kinds(void) {
  return browser_core::UserSettings().hover_kinds;
}

void bc_set_hover_kinds(int kinds) {
  browser_core::UserSettings().hover_kinds = kinds;
  browser_core::SessionChanged();
}

bool bc_archive_note(void) {
  return browser_core::ArchiveNoteShown();
}

void bc_dismiss_archive_note(void) {
  browser_core::DismissArchiveNote();
}

bool bc_warn_before_quitting(void) {
  return browser_core::UserSettings().warn_before_quitting;
}

void bc_set_warn_before_quitting(bool warn) {
  browser_core::UserSettings().warn_before_quitting = warn;
  browser_core::SessionChanged();
}

bool bc_restore_windows(void) {
  return browser_core::UserSettings().restore_windows;
}

void bc_set_restore_windows(bool restore) {
  browser_core::UserSettings().restore_windows = restore;
  browser_core::SessionChanged();
}

bool bc_warn_moving_profiles(void) {
  return browser_core::UserSettings().warn_moving_profiles;
}

void bc_set_warn_moving_profiles(bool warn) {
  browser_core::UserSettings().warn_moving_profiles = warn;
  browser_core::SessionChanged();
}

bool bc_unload_idle_tabs(void) {
  return browser_core::UserSettings().unload_idle_tabs;
}

void bc_set_unload_idle_tabs(bool unload) {
  browser_core::UserSettings().unload_idle_tabs = unload;
  browser_core::SessionChanged();
  browser_core::UnloadIdleTabsSoon();
}

void bc_age_tabs_for_testing(double seconds) {
  browser_core::AgeTabsForTesting(base::Seconds(seconds));
}

bool bc_battery_saver_active(void) {
  return browser_core::BatterySaverActive();
}

void bc_battery_saver_off_for_now(void) {
  browser_core::TurnOffBatterySaverForNow();
}

bool bc_battery_saver_enabled(void) {
  return browser_core::BatterySaverEnabled();
}

void bc_set_battery_saver_enabled(bool enabled) {
  browser_core::SetBatterySaverEnabled(enabled);
}

void bc_battery_for_testing(int percent, bool plugged) {
  browser_core::SetBatteryForTesting(percent, plugged);
}

bool bc_ask_where_to_save(void) {
  return browser_core::UserSettings().ask_where_to_save;
}

void bc_set_ask_where_to_save(bool ask) {
  browser_core::UserSettings().ask_where_to_save = ask;
  browser_core::ApplyEveryday(browser_core::Everyday::kAskWhereToSave);
  browser_core::SessionChanged();
}

double bc_page_zoom(void) {
  return browser_core::UserSettings().page_zoom;
}

void bc_set_page_zoom(double factor) {
  if (!(factor > 0)) {
    return;
  }
  browser_core::UserSettings().page_zoom = factor;
  browser_core::ApplyEveryday(browser_core::Everyday::kPageZoom);
  browser_core::SessionChanged();
}

bool bc_notification_prompts(void) {
  return browser_core::UserSettings().notification_prompts;
}

void bc_set_notification_prompts(bool on) {
  browser_core::UserSettings().notification_prompts = on;
  browser_core::ApplyEveryday(browser_core::Everyday::kNotificationPrompts);
  browser_core::SessionChanged();
}

bool bc_block_third_party_cookies(void) {
  return browser_core::UserSettings().values.block_third_party_cookies;
}

void bc_set_block_third_party_cookies(bool block) {
  browser_core::UserSettings().values.block_third_party_cookies = block;
  browser_core::ApplyEveryday(browser_core::Everyday::kThirdPartyCookies);
  browser_core::SessionChanged();
}

bool bc_spell_check(void) {
  return browser_core::UserSettings().values.spell_check;
}

void bc_set_spell_check(bool on) {
  browser_core::UserSettings().values.spell_check = on;
  browser_core::ApplyEveryday(browser_core::Everyday::kSpellCheck);
  browser_core::SessionChanged();
}

size_t bc_languages(char* languages, size_t capacity) {
  return CopyString(browser_core::EverydayLanguages(), languages, capacity);
}

bool bc_set_languages(const char* languages) {
  std::optional<std::string> list =
      browser_core::settings_values::Languages(languages ? languages : "");
  if (!list || !browser_core::ChromiumTakesLanguages(*list)) {
    return false;
  }
  browser_core::UserSettings().values.languages = std::move(list);
  browser_core::ApplyEveryday(browser_core::Everyday::kLanguages);
  browser_core::SessionChanged();
  return true;
}

bool bc_ad_blocking(void) {
  return browser_core::UserSettings().ad_blocking;
}

void bc_set_ad_blocking(bool on) {
  browser_core::UserSettings().ad_blocking = on;
  browser_core::ApplyAdBlocking();
  browser_core::SessionChanged();
}

bool bc_cookie_notices_hidden(void) {
  return browser_core::UserSettings().cookie_notices_hidden;
}

void bc_set_cookie_notices_hidden(bool on) {
  browser_core::SetCookieNoticesHidden(on);
}

size_t bc_ad_block_lists(char* lists, size_t capacity) {
  std::string lines;
  for (const browser_core::AdBlockList& list : browser_core::AdBlockLists()) {
    lines += (lines.empty() ? "" : "\n") + list.key + "\t" + list.group + "\t" +
             (list.on ? "1" : "0") + "\t" + list.title;
  }
  return CopyString(lines, lists, capacity);
}

bool bc_ad_block_lists_locked(void) {
  return browser_core::AdBlockListsLocked();
}

void bc_set_ad_block_list(const char* key, bool on) {
  if (key) {
    browser_core::SetAdBlockList(key, on);
  }
}

size_t bc_ad_block_filters(char* filters, size_t capacity) {
  return CopyString(browser_core::AdBlockFilters(), filters, capacity);
}

bool bc_ad_block_filters_locked(void) {
  return browser_core::AdBlockFiltersLocked();
}

void bc_set_ad_block_filters(const char* filters) {
  browser_core::SetAdBlockFilters(filters ? filters : "");
}

bool bc_relay_calls(void) {
  return browser_core::UserSettings().relay_calls;
}

void bc_set_relay_calls(bool on) {
  browser_core::UserSettings().relay_calls = on;
  browser_core::ApplyWebRtc();
  browser_core::SessionChanged();
}

bool bc_auto_picture_in_picture(void) {
  return browser_core::UserSettings().auto_picture_in_picture;
}

void bc_set_auto_picture_in_picture(bool on) {
  browser_core::UserSettings().auto_picture_in_picture = on;
  browser_core::ApplyAutoPictureInPicture();
  browser_core::SessionChanged();
}

size_t bc_crash_reports_collector(char* host, size_t capacity) {
  return CopyString(browser_core::crash_reports::CollectorHost(), host, capacity);
}

bool bc_send_crash_reports(void) {
  return browser_core::crash_reports::Sending();
}

void bc_set_send_crash_reports(bool send) {
  browser_core::crash_reports::SetSending(send);
}

void bc_answer_crash_report(bool send) {
  browser_core::crash_reports::Answer(send);
}

void bc_send_daily_count(const char* version,
                         const char* channel,
                         bool first,
                         bool weekly,
                         bool monthly,
                         void (*sent)(void* context, bool ok),
                         void* context) {
  browser_core::daily_count::Send(
      version ? version : "", channel ? channel : "", first, weekly, monthly,
      base::BindOnce(
          [](void (*sent)(void* context, bool ok), uintptr_t context, bool ok) {
            if (sent) {
              sent(reinterpret_cast<void*>(context), ok);
            }
          },
          sent, reinterpret_cast<uintptr_t>(context)));
}

void bc_page_favicon(const char* url) {
  if (url) {
    browser_core::FindFavicon(url);
  }
}

size_t bc_url_site(const char* url, char* site, size_t capacity) {
  return CopyString(browser_core::SiteOf(GURL(url ? url : "")), site, capacity);
}

namespace browser_core::api {

bool RestorePinnedUrls() {
  return UserSettings().restore_pinned_urls;
}

void SetRestorePinnedUrls(bool restore) {
  UserSettings().restore_pinned_urls = restore;
  SessionChanged();
}

bc_id ArchiveClearProfile(bc_id profile) {
  return RemoveArchivedOf(profile);
}

}
