#ifndef BROWSER_CORE_SESSION_H_
#define BROWSER_CORE_SESSION_H_

#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <vector>

#include "base/functional/callback_forward.h"
#include "base/time/time.h"
#include "browser_core/public/browser_core.h"
#include "browser_core/settings_values.h"
#include "browser_core/space.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "ui/gfx/geometry/rect.h"
#include "url/gurl.h"

class Profile;

namespace content {
class WebContents;
}

namespace browser_core {

class Window;

struct SavedTab {
  std::vector<sessions::SerializedNavigationEntry> history;
  int current = 0;
  GURL pinned_url;
  std::string name;
  std::string icon;
  base::Time last_seen;
  bool split = false;
  bool stacked = false;
  std::string split_layout;
  std::string split_name;
  std::string split_icon;
  double share = 0;
  bool expanded = false;
  bool focused = false;
  int folder = -1;
  Space::Node node;
  bool muted = false;
  std::string session_storage;
  std::string profile;
  int site = 0;
};

SavedTab SaveTab(content::WebContents& contents);

struct SavedFolder {
  std::string name;
  std::string icon;
  bool open = true;
  int live = 0;
  int folder = -1;
  size_t at = 0;
  Space::Node node;
};

struct SavedSpace {
  std::string name;
  Space::Node node;
  std::optional<uint32_t> color;
  std::string icon;
  std::string theme;
  bool touched = true;
  std::string profile;
  std::optional<Space::Agent> agent;
  std::vector<SavedTab> pinned;
  std::vector<SavedFolder> folders;
  bool pinned_open = true;
  std::vector<SavedTab> today;
  std::vector<SavedFolder> today_folders;
  int shown = -1;
  int shown_favorite = -1;
  std::vector<SavedTab> favorites;
  int shown_own_favorite = -1;
};

SavedSpace SaveSpace(const Space& space,
                     bc_id shown,
                     std::vector<bc_id>* today = nullptr,
                     bool handed_as_users = false);

Space* RestoreSpace(Window& window,
                    const std::string& profile,
                    const SavedSpace& saved,
                    bc_id id = 0,
                    size_t at = SIZE_MAX,
                    bool launching = false);

void LoadSession(base::OnceClosure loaded);

void SessionChanged();

void KeepSession();

// Starts saving again after a close or quit that kept the session was called
// off, once no regular window is still closing and one is left open.
void ResumeSession();

void FlushSession();

bool SessionKept();

const std::string& KeptState();
void SetKeptState(std::string text);

double SavedSidebarWidth();

std::vector<gfx::Rect> SavedWindowFrames();

bool SavedWindowMaximized(size_t index);

bool RestoreSavedWindow(Window& window, size_t index);

struct Settings {
  base::TimeDelta archive_after = base::Hours(12);
  base::TimeDelta little_archive_after = base::Hours(6);
  bool little_windows = true;
  bool haptics = true;
  bool warn_before_quitting = true;
  bool archive_noted = false;
  bool restore_windows = true;
  bool warn_moving_profiles = true;
  int favorites_scope = BC_FAVORITES_PROFILE;
  bool unload_idle_tabs = true;
  bool ad_blocking = true;
  std::map<std::string, bool> ad_block_lists;
  bool cookie_notices_hidden = true;
  std::optional<std::string> ad_block_filters;
  bool send_crash_reports = false;
  bool relay_calls = false;
  bool link_previews = true;
  bool system_engine = true;
  bool auto_picture_in_picture = true;
  bool option_reveals_sidebar = true;
  int hover_kinds = 15;
  double crash_report_offered = 0;
  bool widevine = false;
  bool ask_where_to_save = false;
  double page_zoom = 1;
  bool notification_prompts = true;
  int appearance = 0;
  bool space_header = false;
  bool restore_pinned_urls = false;
  settings_values::Values values;
};

Settings& UserSettings();

void ApplyAppearance();

bool RestoreSession(Window& window);

bool RestoreSidebar(Window& window, base::Time time);

}

#endif
