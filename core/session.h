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
                    size_t at = SIZE_MAX);

// Asks the app for the saved session; |loaded| runs once it's restored what the launch needs.
void LoadSession(base::OnceClosure loaded);

// The saved session the app read, or none; see bc_session_read.
void ReadSession(const bc_saved_session* session);

// Gives the app the session if it changed since it was last written; see bc_session_save.
void SaveSession(bool even_unchanged);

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

// The app keeps the user's Settings and their file, and gives these through bc_set_settings; the
// core keeps only favorites_scope in Spaces.json, as it says how that file holds favorites.
struct Settings {
  base::TimeDelta archive_after = base::Hours(12);
  base::TimeDelta little_archive_after = base::Hours(6);
  bool little_windows = true;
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
  int hover_kinds = 15;
  double crash_report_offered = 0;
  bool widevine = false;
  bool ask_where_to_save = false;
  double page_zoom = 1;
  bool notification_prompts = true;
  int appearance = 0;
  bool space_header = false;
  settings_values::Values values;
};

Settings& UserSettings();

// Takes the app's Settings. Until the session is read they're only kept, as reading it applies
// them all; after, the core acts on each that changed.
void UseSettings(Settings next);

// Tells the app and other devices of a change the core made to UserSettings() itself.
void SettingsChanged();

void ApplyAppearance();

bool RestoreSession(Window& window);

// Puts back a sidebar backup the app read, in place of the shown Space's profile's Spaces.
bool RestoreSidebar(Window& window, const bc_saved_session& sidebar);

}

#endif
