#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

#include "base/functional/bind.h"
#include "base/strings/string_split.h"
#include "base/time/time.h"
#include "browser_core/ad_block.h"
#include "browser_core/agent_tabs_close_rule.h"
#include "browser_core/api_internal.h"
#include "browser_core/archive.h"
#include "browser_core/auto_archive.h"
#include "browser_core/battery_saver.h"
#include "browser_core/crash_reports.h"
#include "browser_core/daily_count.h"
#include "browser_core/extensions.h"
#include "browser_core/favicon.h"
#include "browser_core/host.h"
#include "browser_core/idle_unload.h"
#include "browser_core/install_question.h"
#include "browser_core/link_target.h"
#include "browser_core/profiles.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/session.h"
#include "browser_core/settings_values.h"
#include "browser_core/sync_settings.h"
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

namespace browser_core {
namespace {

Settings FromC(const bc_settings& in) {
  Settings out = UserSettings();
  if (in.archive_after > 0) {
    out.archive_after = base::Seconds(in.archive_after);
  }
  if (in.little_archive_after > 0) {
    out.little_archive_after = base::Seconds(in.little_archive_after);
  }
  out.archive_noted = in.archive_noted;
  out.little_windows = in.little_windows;
  out.warn_before_quitting = in.warn_before_quitting;
  out.restore_windows = in.restore_windows;
  out.warn_moving_profiles = in.warn_moving_profiles;
  out.unload_idle_tabs = in.unload_idle_tabs;
  out.ad_blocking = in.ad_blocking;
  out.cookie_notices_hidden = in.cookie_notices_hidden;
  out.ad_block_lists.clear();
  for (std::string_view line :
       base::SplitStringPiece(in.ad_block_lists ? in.ad_block_lists : "", "\n",
                              base::KEEP_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    const size_t tab = line.rfind('\t');
    const std::string_view on = tab == std::string_view::npos ? "" : line.substr(tab + 1);
    if (tab > 0 && (on == "0" || on == "1")) {
      out.ad_block_lists[std::string(line.substr(0, tab))] = on == "1";
    }
  }
  out.ad_block_filters = in.ad_block_filters ? std::optional<std::string>(in.ad_block_filters)
                                             : std::nullopt;
  out.send_crash_reports = in.send_crash_reports;
  out.crash_report_offered = in.crash_report_offered;
  out.relay_calls = in.relay_calls;
  out.link_previews = in.link_previews;
  out.system_engine = in.system_engine;
  out.auto_picture_in_picture = in.auto_picture_in_picture;
  out.hover_kinds = in.hover_kinds;
  out.widevine = in.widevine;
  out.ask_where_to_save = in.ask_where_to_save;
  if (in.page_zoom > 0) {
    out.page_zoom = in.page_zoom;
  }
  out.notification_prompts = in.notification_prompts;
  if (in.appearance >= 0 && in.appearance <= 2) {
    out.appearance = in.appearance;
  }
  out.space_header = in.space_header;
  out.values.block_third_party_cookies = in.block_third_party_cookies;
  out.values.spell_check = in.spell_check;
  out.values.languages =
      in.languages ? settings_values::Languages(in.languages) : std::nullopt;
  out.values.agent_tabs_close_after = agent_tabs_close_rule::Choice(in.agent_tabs_close_after);
  return out;
}

}

void SettingsChanged() {
  const Settings& now = UserSettings();
  std::string lists;
  for (const auto& [key, on] : now.ad_block_lists) {
    lists += key + (on ? "\t1\n" : "\t0\n");
  }
  const bc_settings settings = {
      .archive_after = now.archive_after.InSecondsF(),
      .little_archive_after = now.little_archive_after.InSecondsF(),
      .archive_noted = now.archive_noted,
      .little_windows = now.little_windows,
      .warn_before_quitting = now.warn_before_quitting,
      .restore_windows = now.restore_windows,
      .warn_moving_profiles = now.warn_moving_profiles,
      .unload_idle_tabs = now.unload_idle_tabs,
      .ad_blocking = now.ad_blocking,
      .cookie_notices_hidden = now.cookie_notices_hidden,
      .ad_block_lists = lists.c_str(),
      .ad_block_filters = now.ad_block_filters ? now.ad_block_filters->c_str() : nullptr,
      .send_crash_reports = now.send_crash_reports,
      .crash_report_offered = now.crash_report_offered,
      .relay_calls = now.relay_calls,
      .link_previews = now.link_previews,
      .system_engine = now.system_engine,
      .auto_picture_in_picture = now.auto_picture_in_picture,
      .hover_kinds = now.hover_kinds,
      .widevine = now.widevine,
      .ask_where_to_save = now.ask_where_to_save,
      .page_zoom = now.page_zoom,
      .notification_prompts = now.notification_prompts,
      .appearance = now.appearance,
      .space_header = now.space_header,
      .block_third_party_cookies = now.values.block_third_party_cookies,
      .spell_check = now.values.spell_check,
      .languages = now.values.languages ? now.values.languages->c_str() : nullptr,
      .agent_tabs_close_after = now.values.agent_tabs_close_after,
  };
  if (Host().settings_changed) {
    Host().settings_changed(Host().context, &settings);
  }
  sync_settings::Changed();
}

}

void bc_set_settings(const bc_settings* settings) {
  if (settings) {
    browser_core::UseSettings(browser_core::FromC(*settings));
  }
}

void bc_session_read(const bc_saved_session* session) {
  browser_core::ReadSession(session);
}

void bc_session_save(bool even_unchanged) {
  browser_core::SaveSession(even_unchanged);
}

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

bool bc_archive_note(void) {
  return browser_core::ArchiveNoteShown();
}

void bc_dismiss_archive_note(void) {
  browser_core::DismissArchiveNote();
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

size_t bc_crash_reports_collector(char* host, size_t capacity) {
  return CopyString(browser_core::crash_reports::CollectorHost(), host, capacity);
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
