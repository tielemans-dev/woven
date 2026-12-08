// Everything runs on the main thread, callbacks included, but the four of bc_host's that ask the ad
// blocker about a page (ad_block_request).

#ifndef BROWSER_CORE_PUBLIC_BROWSER_CORE_H_
#define BROWSER_CORE_PUBLIC_BROWSER_CORE_H_

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifdef _WIN32
#define BC_EXPORT __declspec(dllexport)
#else
#define BC_EXPORT __attribute__((visibility("default")))
#endif

typedef uint64_t bc_id;

typedef struct bc_rect {
  double x, y, width, height;
} bc_rect;

#define BC_MODIFIER_SHIFT 1
#define BC_MODIFIER_CONTROL 2
#define BC_MODIFIER_ALT 4
#define BC_MODIFIER_META 8

typedef struct bc_key {
  const char* key;
  uint32_t modifiers;
  bool editing;
  const char* latin_key;
} bc_key;

#define BC_PAGE_FINE 0
#define BC_PAGE_CRASHED 1
#define BC_PAGE_HUNG 2
#define BC_PAGE_NETWORK_ERROR 3

typedef struct bc_tab_state {
  const char* url;
  bool can_go_back;
  bool can_go_forward;
  bool loading;
  bool unloaded;
  bool away_from_pinned_url;
  bool audible;
  bool muted;
  double volume;
  const char* icon;
  int trouble;
  int net_error;
  bool system_engine;
  bool camera;
  bool microphone;
  bool sharing;
  bool shared;
  bool share_instead;
  bool media;
  bool media_playing;
  const char* media_title;
  const char* media_artist;
  bool media_previous;
  bool media_next;
  bool media_picture_in_picture;
  bool media_video;
  bool developer_mode;
} bc_tab_state;

typedef struct bc_find_state {
  bool open;
  const char* text;
  int matches;
  int selected;
} bc_find_state;

typedef struct bc_suggestion {
  const char* url;
  const char* text;
  const char* detail;
  bc_id tab;
  const char* completion;
  bool removable;
  const char* keyword;
  const char* site;
  int64_t last_visit;
} bc_suggestion;

typedef struct bc_history_entry {
  int offset;
  const char* url;
  const char* title;
  const uint8_t* favicon;
  size_t favicon_size;
} bc_history_entry;

typedef struct bc_archived_tab {
  bc_id id;
  const char* url;
  const char* title;
  double archived;
  bool little;
  double snoozed_until;
  bc_id space;
} bc_archived_tab;

typedef struct bc_extension_command {
  const char* name;
  const char* description;
  const char* key;
  uint32_t modifiers;
  bool suggested;
} bc_extension_command;

typedef struct bc_extension {
  const char* id;
  const char* name;
  bool enabled;
  bool pinned;
  const char* options;
  const bc_extension_command* commands;
  size_t command_count;
  bool removable;
  bool incognito;
  bool crashed;
} bc_extension;

typedef struct bc_extension_action {
  const char* id;
  const char* title;
  const uint8_t* icon;
  size_t icon_size;
  const char* badge;
  uint32_t badge_color;
  bool enabled;
  bool pinned;
} bc_extension_action;

typedef struct bc_extension_question {
  bc_id id;
  const char* extension;
  const char* name;
  const uint8_t* icon;
  size_t icon_size;
  const char* title;
  const char* heading;
  const char* accept;
  const char* cancel;
  const char* const* warnings;
  const char* const* details;
  size_t warning_count;
} bc_extension_question;

#define BC_DOWNLOAD_RUNNING 0
#define BC_DOWNLOAD_PAUSED 1
#define BC_DOWNLOAD_DONE 2
#define BC_DOWNLOAD_CANCELLED 3
#define BC_DOWNLOAD_FAILED 4
#define BC_DOWNLOAD_REMOVED 5

typedef struct bc_download {
  bc_id id;
  const char* name;
  const char* url;
  const char* path;
  int64_t received;
  int64_t total;
  int state;
  bool open_when_done;
  bool held;
  double started;
  bc_id profile;
  bool off_the_record;
} bc_download;

typedef struct bc_agent_download {
  const char* agent;
  bc_id tab;
  uint64_t request;
  bc_id download;
  const char* name;
  const char* url;
  int state;
  int64_t bytes;
  const char* path;
  bool tab_empty;
} bc_agent_download;

#define BC_SITE_ALLOW 0
#define BC_SITE_BLOCK 1
#define BC_SITE_ASK 2
// Set in a bc_site_permission's choices while Chrome's embargo after repeated dismissals blocks
// the permission on the site. Setting BC_SITE_ALLOW or BC_SITE_ASK lifts it.
#define BC_SITE_EMBARGOED (1u << 31)

typedef struct bc_site_permission {
  int type;
  const char* name;
  int value;
  uint32_t choices;
  const char* key;
  const char* state;
} bc_site_permission;

#define BC_CONNECTION_SECURE 0
#define BC_CONNECTION_NOT_SECURE 1
#define BC_CONNECTION_INTERNAL 2

#define BC_PICTURE_IN_PICTURE_NONE 0
#define BC_PICTURE_IN_PICTURE_ENTER 1
#define BC_PICTURE_IN_PICTURE_EXIT 2

typedef struct bc_login {
  const char* site;
  const char* username;
  bool never;
  const char* key;
} bc_login;

typedef struct bc_autofill_entry {
  const char* title;
  const char* detail;
  bool card;
  const char* key;
} bc_autofill_entry;

#define BC_AD_BLOCKING_NONE 0
#define BC_AD_BLOCKING_ON 1
#define BC_AD_BLOCKING_OFF 2

#define BC_DEVELOPER_MODE_NONE 0
#define BC_DEVELOPER_MODE_ON 1
#define BC_DEVELOPER_MODE_OFF 2

#define BC_DEVICE_SERIAL 0
#define BC_DEVICE_HID 1
#define BC_DEVICE_USB 2
#define BC_DEVICE_BLUETOOTH 3

#define BC_SCAN_LIVE 0
#define BC_SCAN_SCANNING 1
#define BC_SCAN_STOPPED 2
#define BC_SCAN_OFF 3
#define BC_SCAN_DENIED 4

#define BC_PAIR_PIN 0
#define BC_PAIR_CONFIRM 1
#define BC_PAIR_PASSKEY 2

typedef struct bc_chooser_device {
  const char* id;
  const char* name;
  const char* detail;
} bc_chooser_device;

typedef struct bc_site_device {
  const char* name;
  const char* kind;
  int type;
  bool removable;
} bc_site_device;

typedef struct bc_site_controls {
  const char* site;
  int connection;
  const char* connection_summary;
  const bc_site_permission* permissions;
  size_t count;
  const char* reset;
  int picture_in_picture;
  bool certificate;
  bool system_engine;
  bool system_engine_offered;
  const bc_login* logins;
  size_t login_count;
  int ad_blocking;
  const char* ad_blocked;
  int developer_mode;
  const bc_site_device* devices;
  size_t device_count;
} bc_site_controls;

#define BC_CAST_AVAILABLE 0
#define BC_CAST_CONNECTING 1
#define BC_CAST_CONNECTED 2
#define BC_CAST_DISCONNECTING 3
#define BC_CAST_UNAVAILABLE 4

typedef struct bc_cast_device {
  const char* id;
  const char* name;
  int state;
  const char* status;
} bc_cast_device;


typedef enum bc_closed_next {
  BC_CLOSED_NEXT_NONE = 0,
  BC_CLOSED_NEXT_TAB = 1,
  BC_CLOSED_NEXT_WINDOW = 2,
} bc_closed_next;

typedef enum bc_agent_failure {
  BC_AGENT_FAILURE_NONE = 0,
  BC_AGENT_FAILURE_ACTION = 1,
  BC_AGENT_FAILURE_RESTARTED = 2,
  BC_AGENT_FAILURE_NOT_ITS_SPACE = 3,
  BC_AGENT_FAILURE_HELD = 4,
  BC_AGENT_FAILURE_POINTING = 5,
  BC_AGENT_FAILURE_SYSTEM_ENGINE = 6,
  BC_AGENT_FAILURE_NOT_WEB_PAGE = 7,
  BC_AGENT_FAILURE_LOADING = 8,
  BC_AGENT_FAILURE_PASSWORD_FIELD = 9,
  BC_AGENT_FAILURE_NO_OPTION = 10,
  BC_AGENT_FAILURE_NOT_SECURE = 11,
  BC_AGENT_FAILURE_WENT_ON_NOT_SECURE = 12,
} bc_agent_failure;

typedef struct bc_agent_activity {
  const char* agent;
  bc_id tab;
  const char* action;
  const char* refused;
  int failure;
  const char* site;
} bc_agent_activity;

// What an agent's tab may do is the app's policy (woven-agents' permission), not the core's: the
// core sends a question with the kind asked and the facts it knows, and does what the answer says.
typedef enum bc_agent_permission_kind {
  BC_AGENT_PERMISSION_CAMERA = 0,
  BC_AGENT_PERMISSION_CAMERA_PAN_TILT_ZOOM = 1,
  BC_AGENT_PERMISSION_MICROPHONE = 2,
  BC_AGENT_PERMISSION_LOCATION = 3,
  BC_AGENT_PERMISSION_CLIPBOARD_READ = 4,
  BC_AGENT_PERMISSION_CLIPBOARD_WRITE = 5,
  BC_AGENT_PERMISSION_SCREEN_CAPTURE = 6,
  BC_AGENT_PERMISSION_NOTIFICATIONS = 7,
  BC_AGENT_PERMISSION_FILE_PICKER = 8,
  BC_AGENT_PERMISSION_MIDI = 9,
  BC_AGENT_PERMISSION_LOCAL_FONTS = 10,
  BC_AGENT_PERMISSION_WINDOW_MANAGEMENT = 11,
  BC_AGENT_PERMISSION_IDLE_DETECTION = 12,
  BC_AGENT_PERMISSION_SENSORS = 13,
  BC_AGENT_PERMISSION_LOCAL_NETWORK = 14,
  BC_AGENT_PERMISSION_CAPTURED_SURFACE_CONTROL = 15,
  BC_AGENT_PERMISSION_SPEAKER_SELECTION = 16,
  BC_AGENT_PERMISSION_KEYBOARD_LOCK = 17,
  BC_AGENT_PERMISSION_POINTER_LOCK = 18,
  BC_AGENT_PERMISSION_AUTOMATIC_FULLSCREEN = 19,
  BC_AGENT_PERMISSION_VR = 20,
  BC_AGENT_PERMISSION_AR = 21,
  BC_AGENT_PERMISSION_HAND_TRACKING = 22,
  BC_AGENT_PERMISSION_WEB_APP_INSTALLATION = 23,
  BC_AGENT_PERMISSION_NFC = 24,
  BC_AGENT_PERMISSION_SMART_CARD = 25,
  BC_AGENT_PERMISSION_WEB_PRINTING = 26,
  BC_AGENT_PERMISSION_FILE_HANDLE = 27,
  BC_AGENT_PERMISSION_COLOR_PICKER = 28,
  BC_AGENT_PERMISSION_PRINT = 29,
  BC_AGENT_PERMISSION_CLIENT_CERTIFICATE = 30,
  BC_AGENT_PERMISSION_CAST = 31,
  BC_AGENT_PERMISSION_EXTENSION_INSTALL = 32,
  BC_AGENT_PERMISSION_FEDERATED_SIGN_IN = 33,
  BC_AGENT_PERMISSION_SHARE = 34,
  BC_AGENT_PERMISSION_APP_INSTALL = 35,
  BC_AGENT_PERMISSION_DIGITAL_IDENTITY = 36,
  BC_AGENT_PERMISSION_OTHER = 37,
  BC_AGENT_PERMISSION_LEFT_AS_TODAY = 38,
} bc_agent_permission_kind;

typedef enum bc_agent_permission_question {
  // Whether the kind is refused: 1 or 0.
  BC_AGENT_PERMISSION_REFUSES = 0,
  // Whether a page's ask for the kind is refused, given the handover facts: 1 or 0.
  BC_AGENT_PERMISSION_REFUSES_ASK = 1,
  // Whether the kind's status reads as refused, given the handover facts: 1 or 0.
  BC_AGENT_PERMISSION_REFUSES_STATUS = 2,
  // Whether a refusal's entry counts as the user's hold: 1 or 0.
  BC_AGENT_PERMISSION_USERS_HOLD_ENTRY = 3,
  // Whether a handle on a file is refused: 1 or 0.
  BC_AGENT_PERMISSION_REFUSES_FILE_HANDLE = 4,
  // Whether a load that asks for a client certificate is ended: 1 or 0.
  BC_AGENT_PERMISSION_REFUSES_CLIENT_CERTIFICATE = 5,
  // What becomes of a permission question: a bc_agent_permission_taken.
  BC_AGENT_PERMISSION_TAKES_REQUEST = 6,
  // Whether a page's popup (a select's system menu or a window) is refused: 1 or 0.
  BC_AGENT_PERMISSION_REFUSES_PAGE_POPUP = 7,
  // What becomes of a question of where a download goes: a bc_agent_permission_download.
  BC_AGENT_PERMISSION_DOWNLOAD_QUESTION = 8,
} bc_agent_permission_question;

#define BC_AGENT_PERMISSION_FACT_AGENTS (1u << 0)
#define BC_AGENT_PERMISSION_FACT_HELD (1u << 1)
#define BC_AGENT_PERMISSION_FACT_HANDED (1u << 2)
#define BC_AGENT_PERMISSION_FACT_ON_GIVEN_ORIGIN (1u << 3)
#define BC_AGENT_PERMISSION_FACT_USERS_PRESS (1u << 4)
#define BC_AGENT_PERMISSION_FACT_CAMERA (1u << 5)
#define BC_AGENT_PERMISSION_FACT_MICROPHONE (1u << 6)
#define BC_AGENT_PERMISSION_FACT_CALL_DOCUMENT (1u << 7)
#define BC_AGENT_PERMISSION_FACT_CANCELLED_QUESTION (1u << 8)
#define BC_AGENT_PERMISSION_FACT_SITE_STORAGE (1u << 9)
#define BC_AGENT_PERMISSION_FACT_ANY_TO_OFFER (1u << 10)
#define BC_AGENT_PERMISSION_FACT_LINK_HANDLER_OFFER (1u << 11)
#define BC_AGENT_PERMISSION_FACT_SYSTEM_MENU (1u << 12)
#define BC_AGENT_PERMISSION_FACT_USERS_SAVE_AS (1u << 13)
#define BC_AGENT_PERMISSION_FACT_USERS_SETTING (1u << 14)

typedef enum bc_agent_permission_taken {
  BC_AGENT_PERMISSION_TAKEN_NO = 0,
  BC_AGENT_PERMISSION_TAKEN_CANCELLED = 1,
  BC_AGENT_PERMISSION_TAKEN_DROPPED = 2,
} bc_agent_permission_taken;

typedef enum bc_agent_permission_download {
  BC_AGENT_PERMISSION_DOWNLOAD_LEFT = 0,
  BC_AGENT_PERMISSION_DOWNLOAD_GOES_ON = 1,
  BC_AGENT_PERMISSION_DOWNLOAD_CANCELLED = 2,
} bc_agent_permission_download;

typedef struct bc_agent_response {
  int status;
  const char* type;
  const char* body;
  size_t size;
  bool cut;
  const char* error;
  int failure;
} bc_agent_response;

typedef struct bc_read_answer {
  int status;
  const char* url;
  const char* redirect;
  const char* type;
  const char* body;
  size_t size;
  bool cut;
  const char* error;
} bc_read_answer;

#define BC_LIVE_PULL_REQUESTS 1

#define BC_LIVE_ANSWERED 0
#define BC_LIVE_SIGNED_OUT 1
#define BC_LIVE_FAILED 2

#define BC_LIVE_REVIEW_REQUESTS 0
#define BC_LIVE_CREATED 1

#define BC_LIVE_OPEN 0
#define BC_LIVE_DRAFT 1

// The strings are UTF-8 and last only for the call.
typedef struct bc_live_item {
  int list;
  const char* repo;
  uint32_t number;
  const char* title;
  int state;
} bc_live_item;

#define BC_AGENT_SESSION_DISCONNECTED 0
#define BC_AGENT_SESSION_RELEASED 1
#define BC_AGENT_SESSION_TAKEN_BACK 2
#define BC_AGENT_SESSION_PASSKEY 3

typedef struct bc_side_panel {
  const char* extension;
  const char* name;
  const uint8_t* icon;
  size_t icon_size;
  const char* title;
  double width;
} bc_side_panel;

#define BC_OFFER_KIND_PASSWORD 0
#define BC_OFFER_KIND_PASSWORD_UPDATE 1
#define BC_OFFER_KIND_ADDRESS 2
#define BC_OFFER_KIND_CARD 3

typedef struct bc_offer {
  int kind;
  const char* title;
  const char* site;
  const char* username;
  const char* const* usernames;
  size_t username_count;
  size_t password_length;
  const char* accept;
  const char* decline;
  const char* never;
  const char* details;
} bc_offer;

#define BC_DIALOG_ALERT 0
#define BC_DIALOG_CONFIRM 1
#define BC_DIALOG_PROMPT 2
#define BC_DIALOG_LEAVE 3
#define BC_DIALOG_SIGN_IN 4
#define BC_DIALOG_OPEN_APP 5

typedef struct bc_page_dialog {
  bc_id id;
  int kind;
  const char* title;
  const char* message;
  const char* text;
  const char* accept;
  const char* cancel;
  const char* check;
  const char* username;
  const char* password;
} bc_page_dialog;

typedef struct bc_page_menu_item {
  int command;
  const char* title;
  int parent;
  bool enabled;
  bool checked;
} bc_page_menu_item;

#define BC_LINK_DRAG_OVER 0
#define BC_LINK_DRAG_LEFT 1
#define BC_LINK_DRAG_DROP 2

#define BC_SYNC_SIGNED_OUT 0
#define BC_SYNC_SIGNING_IN 1
#define BC_SYNC_FIRST_DEVICE 2
#define BC_SYNC_NEEDS_SECRET 3
#define BC_SYNC_PAIRING 4
#define BC_SYNC_ON 5

#define BC_SYNC_PROBLEM_NONE 0
#define BC_SYNC_PROBLEM_WRONG_WORDS 1
#define BC_SYNC_PROBLEM_DECLINED 2
#define BC_SYNC_PROBLEM_EXPIRED 3
#define BC_SYNC_PROBLEM_REMOVED 4
#define BC_SYNC_PROBLEM_SERVER 5

typedef struct bc_sync_state {
  int status;
  int problem;
  const char* server;
  bool default_server;
  const char* email;
  const char* code;
  bool settings;
  bool extensions;
  bool google;
  const char* google_email;
  bool google_remove_failed;
} bc_sync_state;

#define BC_SYNC_SETTINGS 0
#define BC_SYNC_EXTENSIONS 1

typedef struct bc_sync_pairing {
  const char* id;
  const char* name;
  const char* os;
  const char* code;
  double asked_at;
  double signed_in_at;
} bc_sync_pairing;

typedef struct bc_other_tab {
  const char* url;
  const char* title;
  const char* computer;
  const char* os;
  double seen;
} bc_other_tab;

typedef struct bc_sync_device {
  const char* id;
  const char* name;
  const char* os;
  bool current;
} bc_sync_device;

#define BC_SYNC_TROUBLE_NONE 0
#define BC_SYNC_TROUBLE_OFFLINE 1
#define BC_SYNC_TROUBLE_THROTTLED 2
#define BC_SYNC_TROUBLE_STOPPED 3
#define BC_SYNC_TROUBLE_UPDATE 4
#define BC_SYNC_TROUBLE_SERVER 5
#define BC_SYNC_TROUBLE_REFUSED 6
#define BC_SYNC_TROUBLE_SIGN_IN 7

#define BC_SYNC_KIND_SPACES 0
#define BC_SYNC_KIND_BOOKMARKS 1
#define BC_SYNC_KIND_PASSWORDS 2
#define BC_SYNC_KIND_OPEN_TABS 3
#define BC_SYNC_KIND_SETTINGS 4
#define BC_SYNC_KIND_EXTENSIONS 5
#define BC_SYNC_KIND_OTHER 6

typedef struct bc_sync_activity {
  double last_synced;
  int trouble;
  double since;
  int refused;
  int refused_kind;
} bc_sync_activity;

#define BC_SHARE_FOLDER 0
#define BC_SHARE_SPACE 1
#define BC_SHARE_TABS 2

#define BC_SHARE_PROBLEM_NONE 0
#define BC_SHARE_PROBLEM_SIGNED_OUT 1
#define BC_SHARE_PROBLEM_EMPTY 2
#define BC_SHARE_PROBLEM_TOO_BIG 3
#define BC_SHARE_PROBLEM_TOO_MANY 4
#define BC_SHARE_PROBLEM_SERVER 5

typedef struct bc_share {
  const char* id;
  const char* link;
  int kind;
  const char* title;
  size_t tabs;
  size_t folders;
  bool has_color;
  uint32_t color;
  const char* icon;
  double shared_at;
} bc_share;

typedef struct bc_share_found {
  int kind;
  const char* title;
  const char* host;
  size_t tabs;
  size_t folders;
  bool has_color;
  uint32_t color;
  const char* icon;
} bc_share_found;

// Any callback may be null, and a string it's passed lasts only for the call.

// The saved session, Spaces.json, as the core restores and collects it. The app owns the file:
// reading it, its older shapes, when it's written, and the sidebar backups kept from it. Strings
// are UTF-8 and last only for the call that passes them; NULL and "" are both none. Indexes are
// -1 for none. A node is a Space's, folder's or tab's sync key: its id and its base64 position.
typedef struct bc_saved_node {
  const char* id;
  const char* position;
} bc_saved_node;

typedef struct bc_saved_tab {
  // Its pages, each a navigation in base64 as Chromium pickles it, which the app never reads.
  const char* const* history;
  size_t history_count;
  int current;
  const char* pinned_url;
  // Last seen, in milliseconds since the Unix epoch; 0 for none.
  double seen;
  const char* name;
  const char* icon;
  bool split;
  bool stacked;
  const char* split_name;
  const char* split_icon;
  double share;
  bool expanded;
  bool focused;
  bool muted;
  // A pinned tab's folder in its Space's folders, a Today tab's in its today_folders.
  int folder;
  bc_saved_node node;
  const char* profile;
  int site;
  const char* session_storage;
} bc_saved_tab;

typedef struct bc_saved_folder {
  const char* name;
  const char* icon;
  bool open;
  int live;
  // The folder it's in, in the same list.
  int folder;
  // How many of its Space's pinned tabs are above it.
  size_t at;
  bc_saved_node node;
} bc_saved_folder;

typedef struct bc_saved_space {
  const char* name;
  bc_saved_node node;
  bool has_color;
  uint32_t color;
  const char* icon;
  const char* theme;
  bool touched;
  bool pinned_open;
  const char* profile;
  const char* agent_id;
  const char* agent_name;
  const bc_saved_tab* pinned;
  size_t pinned_count;
  const bc_saved_folder* folders;
  size_t folders_count;
  const bc_saved_tab* today;
  size_t today_count;
  const bc_saved_folder* today_folders;
  size_t today_folders_count;
  // Its own favorites, when favorites are a Space's.
  const bc_saved_tab* favorites;
  size_t favorites_count;
  // The tab it shows: in pinned then today, in the session's favorites, or in its own favorites.
  int shown;
  int shown_favorite;
  int shown_own_favorite;
} bc_saved_space;

typedef struct bc_saved_window {
  // In the session's spaces.
  int space;
  int x, y, width, height;
  double sidebar_width;
  const char* kept;
  bool fullscreen;
  bool maximized;
} bc_saved_window;

typedef struct bc_saved_archived {
  const char* url;
  const char* title;
  double archived;
  bool little;
  const char* space;
  bool reopens;
  const char* profile;
  // The closed tab with its pages, and where it was, when the archive keeps them; NULL for none.
  const bc_saved_tab* saved;
  size_t index;
} bc_saved_archived;

typedef struct bc_saved_closed_window {
  double closed;
  const char* space;
  const char* tab;
  int x, y, width, height;
  double sidebar_width;
  bool fullscreen;
  bool maximized;
  const char* profile;
} bc_saved_closed_window;

typedef struct bc_saved_session {
  const bc_saved_tab* favorites;
  size_t favorites_count;
  const bc_saved_space* spaces;
  size_t spaces_count;
  const bc_saved_window* windows;
  size_t windows_count;
  const bc_saved_archived* archive;
  size_t archive_count;
  const bc_saved_closed_window* closed_windows;
  size_t closed_windows_count;
  // BC_FAVORITES_*: how this session holds favorites.
  int favorites_scope;
  const char* kept;
  uint64_t last_id;
  // Given by the core only: the folder of the profile a Space or favorite with no profile is in,
  // whose sidebar backups take it.
  const char* start_profile;
} bc_saved_session;

typedef struct bc_history_page {
  const char* url;
  const char* title;
  int64_t last_visit;
  int32_t visits;
  int32_t typed;
} bc_history_page;

#define BC_AD_BLOCK_ALLOW 0
#define BC_AD_BLOCK_BLOCK 1
#define BC_AD_BLOCK_REDIRECT 2
#define BC_AD_BLOCK_REWRITE 3
#define BC_AD_BLOCK_AT_RESPONSE 4

typedef void (*bc_writer)(void* out, const char* text, size_t size);

typedef struct bc_arrange_state bc_arrange_state;
typedef struct bc_arrange_element bc_arrange_element;
typedef struct bc_point_element bc_point_element;

#define BC_CAPTCHA_WORDS "captcha\nnot a robot\nverify you are human\nsecurity challenge\n"

typedef struct bc_held_page {
  uint64_t document;
  bool password;
  bool one_time_code;
  bool captcha;
} bc_held_page;

// The Settings the core acts on or syncs with other devices. The app keeps them and their file:
// it gives them with bc_set_settings before bc_main (or from bc_app_host) and again on each change,
// and hears the core's own changes (a synced setting, a crash report offered, Widevine fetched,
// the archive note dismissed, an ad-block list chosen) through bc_host.settings_changed. Strings
// last only for the call; NULL is "not chosen".
typedef struct bc_settings {
  double archive_after;
  double little_archive_after;
  bool archive_noted;
  bool little_windows;
  bool warn_before_quitting;
  bool restore_windows;
  bool warn_moving_profiles;
  bool unload_idle_tabs;
  bool ad_blocking;
  // Whether the ad blocker hides cookie notices with uBlock Origin's own cookie-notice lists,
  // EasyList's and its own. Changing it turns both lists on or off.
  bool cookie_notices_hidden;
  // A line for each list turned on or off against its default, as "key\t1" or "key\t0".
  const char* ad_block_lists;
  const char* ad_block_filters;
  bool send_crash_reports;
  // When the newest crash report offered was made, in ms since the epoch.
  double crash_report_offered;
  bool relay_calls;
  bool link_previews;
  bool system_engine;
  bool auto_picture_in_picture;
  int hover_kinds;
  bool widevine;
  bool ask_where_to_save;
  double page_zoom;
  bool notification_prompts;
  // 0 follows the system, 1 is light, 2 dark.
  int appearance;
  bool space_header;
  bool block_third_party_cookies;
  bool spell_check;
  // Accept-Language tags joined by commas.
  const char* languages;
  double agent_tabs_close_after;
} bc_settings;

typedef struct bc_host {
  uint32_t size;
  void* context;
  void (*launching)(void* context);
  void (*started)(void* context);
  void (*stopping)(void* context);
  void (*window_closed)(void* context, bc_id window);
  void (*tab_opened)(void* context, bc_id window, bc_id tab, bc_id opener, bool foreground);
  void (*tab_popup)(void* context, bc_id window, bc_id tab, bc_id opener, bc_rect requested,
                    bool placed);
  void (*tab_loaded)(void* context, bc_id tab, const char* url);
  void (*tab_state_changed)(void* context, bc_id tab, const bc_tab_state* state);
  void (*tab_title_changed)(void* context, bc_id tab, const char* title);
  void (*tab_favicon_changed)(void* context, bc_id tab, const uint8_t* png, size_t size);
  void (*tab_background_color_changed)(void* context, bc_id tab, bool has_color, uint32_t color);
  void (*tab_history)(void* context, bc_id tab, bool forward, const bc_history_entry* entries,
                      size_t count);
  void (*tab_fullscreen_changed)(void* context, bc_id tab, bool fullscreen);
  void (*tab_find_changed)(void* context, bc_id tab, const bc_find_state* state);
  void (*tab_permission_asked)(void* context,
                               bc_id tab,
                               const char* site,
                               const char* const* permissions,
                               size_t count);
  void (*window_suggestions)(void* context, bc_id window, const char* text,
                             const bc_suggestion* suggestions, size_t count);
  void (*tab_closed)(void* context, bc_id tab);
  void (*space_changed)(void* context, bc_id space);
  void (*spaces_changed)(void* context);
  void (*favorites_changed)(void* context);
  void (*window_space_shown)(void* context, bc_id window, bc_id space);
  void (*window_selected)(void* context, bc_id window, bc_id tab);
  bool (*tab_key_before_page)(void* context, bc_id tab, const bc_key* key);
  bool (*tab_key_unhandled)(void* context, bc_id tab, const bc_key* key);
  bool (*tab_focus_leaving)(void* context, bc_id tab, bool reverse);
  bool (*tab_press_before_page)(void* context, bc_id tab, uint32_t modifiers, double x, double y);
  void (*tab_press_moved)(void* context, bc_id tab, double x, double y);
  bool (*tab_press_released)(void* context, bc_id tab, double x, double y);
  void (*tab_page_pressed)(void* context, bc_id tab);
  void (*tab_page_in_field)(void* context, bc_id tab, bool in_field);
  void (*tab_boost_zapped)(void* context, bc_id tab, const char* selector);
  void (*tab_boost_zap_ended)(void* context, bc_id tab);
  void (*held_keys_unclaimed)(void* context);
  void (*archive_changed)(void* context, const bc_archived_tab* tabs, size_t count);
  void (*page_favicon)(void* context, const char* url, const uint8_t* png, size_t size);
  void (*downloads_changed)(void* context, const bc_download* downloads, size_t count);
  void (*download_icon)(void* context, bc_id download, const uint8_t* png, size_t size);
  void (*window_show_downloads)(void* context, bc_id window);
  void (*extensions_changed)(void* context,
                             bc_id profile,
                             const bc_extension* extensions,
                             size_t count);
  void (*window_extension_popup)(void* context, bc_id window, const char* extension);
  void (*window_extension_actions)(void* context,
                                   bc_id window,
                                   const bc_extension_action* actions,
                                   size_t count);
  void (*private_session_ended)(void* context, bc_id profile);
  void (*tab_site_controls)(void* context, bc_id tab, const bc_site_controls* controls);
  void (*tab_cast)(void* context,
                   bc_id tab,
                   const char* header,
                   const bc_cast_device* devices,
                   size_t count);
  void (*tab_chooser)(void* context,
                      bc_id tab,
                      const char* site,
                      int kind,
                      const bc_chooser_device* devices,
                      size_t count,
                      int scan);
  void (*tab_pair)(void* context, bc_id tab, const char* device, int kind, const char* passkey);
  void (*tab_element_box)(void* context, bc_id tab, double x, double y, bc_rect box);
  void (*tab_captured)(void* context,
                       bc_id tab,
                       uint64_t request,
                       const uint8_t* png,
                       size_t size,
                       int width,
                       int height);
  void (*board_capture_added)(void* context, bc_id profile, const char* id, bool arrived);
  void (*window_open_link)(void* context,
                           bc_id window,
                           const char* url,
                           bc_id profile,
                           bool private_window);
  void (*window_open_little)(void* context, bc_id window, const char* url, bc_id profile);
  void (*window_reopen_little)(void* context, bc_id window, bc_id closed, bc_id profile);
  void (*window_reopen)(void* context, bc_id window, bc_id closed, bc_rect frame, bool maximized);
  void (*window_page_elsewhere)(void* context, bc_id window, bc_id tab);
  // The pixels are the app's to copy during the call.
  void (*tab_pictured)(void* context,
                       bc_id tab,
                       uint64_t request,
                       const uint8_t* bgra,
                       int width,
                       int height);
  void (*window_extension_question)(void* context,
                                    bc_id window,
                                    const bc_extension_question* question);
  void (*window_side_panel)(void* context, bc_id window, const bc_side_panel* panel);
  void (*tab_media_unsupported)(void* context, bc_id tab, const char* key_system);
  void (*widevine_changed)(void* context, int state);
  void (*tab_offer_changed)(void* context, bc_id tab, const bc_offer* offer);
  void (*tab_passwords_changed)(void* context, bc_id tab, int passwords);
  void (*profile_logins_changed)(void* context,
                                 bc_id profile,
                                 const bc_login* logins,
                                 size_t count);
  void (*profile_autofill_changed)(void* context,
                                   bc_id profile,
                                   const bc_autofill_entry* entries,
                                   size_t count);
  void (*passwords_imported)(void* context,
                             bc_id profile,
                             int result,
                             size_t imported,
                             size_t conflicted,
                             size_t skipped);
  void (*open_links)(void* context, const char* const* urls, size_t count);
  void (*tab_link_target)(void* context,
                          bc_id tab,
                          const char* url,
                          size_t domain_begin,
                          size_t domain_end);
  void (*tab_page_menu)(void* context,
                        bc_id window,
                        bc_id tab,
                        double x,
                        double y,
                        const bc_page_menu_item* items,
                        size_t count);
  void (*agent_activity)(void* context, const bc_agent_activity* entry);
  void (*window_resized)(void* context, bc_id window, double width, double height);
  void (*agent_session_ended)(void* context, const char* agent, bc_id tab, int why);
  void (*tab_dialog)(void* context, bc_id tab, const bc_page_dialog* dialog);
  bool (*tab_link_to_site)(void* context, bc_id tab, const char* url, double x, double y);
  void (*crash_report_offered)(void* context);
  void (*ui_composed)(void* context, bc_id window, const char* text);
  void (*ui_committed)(void* context, bc_id window, const char* text);
  void (*history_added)(void* context, bc_id profile, size_t added);
  void (*history_deleted)(void* context, bc_id profile, bool all, int64_t begin, int64_t end,
                          const char* const* urls, size_t count);
  void (*tab_text)(void* context, bc_id tab, uint64_t request, const char* text);
  void (*tab_language)(void* context, bc_id tab, const char* language);
  void (*tab_translate_texts)(void* context, bc_id tab, uint64_t request, const char* texts);
  void (*agent_page_done)(void* context,
                          bc_id tab,
                          uint64_t request,
                          const char* text,
                          bool error,
                          int failure);
  void (*agent_page_element)(void* context, bc_id tab, uint64_t request, bc_rect box);
  void (*agent_download)(void* context, const bc_agent_download* download);
  void (*agent_request_done)(void* context, uint64_t request, const bc_agent_response* response);
  void (*agent_close_answered)(void* context, bc_id tab, int answer);
  void (*window_downloads_question)(void* context, bc_id window, int count, bool last_private);
  bool (*tab_link_dragged)(void* context, bc_id tab, int phase, const char* url, double x,
                           double y);
  void (*archive_note_changed)(void* context);
  void (*trace_recorded)(void* context, const char* json, size_t size);
  void (*window_activated)(void* context, bc_id window);
  void (*window_option_tapped)(void* context, bc_id window);
  void (*addresses_added)(void* context, bc_id profile, size_t added);
  void (*sync_changed)(void* context, const bc_sync_state* state);
  void (*sync_pairing_asked)(void* context, const bc_sync_pairing* pairing);
  void (*sync_devices_changed)(void* context, const bc_sync_device* devices, size_t count);
  // The core changed a setting itself; |settings| are all of them as they are now. Never calls
  // into the core.
  void (*settings_changed)(void* context, const bc_settings* settings);
  // The core wants the saved session: the app gives it with bc_session_read, in this call or
  // later.
  void (*session_load)(void* context);
  // The session changed. The app asks for it with bc_session_save when it next writes the file.
  void (*session_changed)(void* context);
  // The session to write, from bc_session_save or given by the core. |now| when it must be in the
  // file before this returns: at a quit, or as a closing window keeps it. Never calls into the core.
  void (*session_write)(void* context, const bc_saved_session* session, bool now);
  bool (*tab_link_to_preview)(void* context, bc_id tab, const char* url, double x, double y);
  void (*launched_again)(void* context);
  bool (*quit_going_ahead)(void* context, bool restarting);
  void (*battery_saver_changed)(void* context, bool active, int percent);
  void (*tab_frozen)(void* context, bc_id tab, bool frozen);
  // The strings last only for the call.
  void (*other_tabs_changed)(void* context, bc_id profile, const bc_other_tab* tabs, size_t count);
  void (*app_new_window)(void* context, bool private_window);
  // The strings last only for the call.
  void (*history_listed)(void* context, bc_id profile, uint64_t request,
                         const bc_history_page* pages, size_t count, bool more);
  // On the main thread.
  void (*ad_block_use)(void* context, const char* folder, const char* lists, const char* filters);
  // The four that ask, alone of every callback, come on a sequence of the core's own, never the
  // main thread.
  int (*ad_block_request)(void* context, const char* url, const char* source_url, const char* type,
                          bc_writer write, void* out);
  int (*ad_block_response)(void* context, const char* url, const char* source_url,
                           const char* type, const char* method, const char* headers);
  void (*ad_block_page)(void* context, const char* url, bc_writer write, void* out);
  void (*ad_block_hide)(void* context, const char* classes, const char* ids,
                        const char* exceptions, bc_writer write, void* out);
  // It lasts only for the call.
  void (*tab_arrange_state)(void* context, bc_id tab, const bc_arrange_state* state);
  void (*tab_arrange_ended)(void* context, bc_id tab);
  void (*tab_arrange_saved)(void* context, bc_id tab, const char* site, const char* arrangement,
                            size_t size);
  void (*tab_arrangement_fits)(void* context, bc_id tab, const char* site,
                               const uint32_t* misfits, size_t count);
  void (*tab_unsnoozed)(void* context, bc_id tab);
  // |element| lasts only for the call.
  void (*tab_point_hover)(void* context, bc_id tab, const bc_arrange_element* element,
                          bc_rect box);
  // It lasts only for the call.
  void (*tab_point_picked)(void* context, bc_id tab, const bc_point_element* element);
  void (*tab_point_ended)(void* context, bc_id tab);
  void (*tab_shown_in)(void* context, bc_id tab, bc_rect frame);
  // The items last only for the call.
  void (*folder_live_answered)(void* context, bc_id folder, int answer, int64_t answered,
                               const bc_live_item* items, size_t count);
  // The items last only for the call.
  void (*tab_recent_answered)(void* context, bc_id tab, int answer, int64_t answered,
                              const bc_live_item* items, size_t count);
  // They last only for the call.
  void (*link_card_fetched)(void* context,
                            uint64_t card,
                            int status,
                            const char* url,
                            const char* mime,
                            const uint8_t* bytes,
                            size_t size);
  // The strings last only for the call.
  void (*share_made)(void* context,
                     uint64_t request,
                     const bc_share* share,
                     size_t left_out,
                     bool replaced,
                     int problem);
  // The strings last only for the call.
  void (*shares_listed)(void* context, const bc_share* shares, size_t count, int problem);
  void (*tab_share_found)(void* context, bc_id tab, const bc_share_found* found);
  // |id| lasts only for the call.
  void (*unshared)(void* context, const char* id, int problem);
  void (*file_field_done)(void* context, bc_id field, int result, int count);
  // |answer| lasts only for the call.
  void (*profile_read_done)(void* context, uint64_t read, const bc_read_answer* answer);
  const char* product;
  void (*pdf_read_done)(void* context, bc_id read, int result, int page_count, int pages_read);
  void (*profile_picked)(void* context, uint64_t request, bc_id profile, int why);
  void (*held_page)(void* context, bc_id tab, const bc_held_page* page);
  void (*held_files_chosen)(void* context, bc_id tab);
  void (*tab_top_bar_changed)(void* context, bc_id tab, bool top_center_occupied,
                              double header_height);
  // On the main thread, and never calls into the core. |question| is a
  // bc_agent_permission_question, |kind| a bc_agent_permission_kind, |facts| BC_AGENT_PERMISSION_FACT_*.
  int (*agent_permission)(void* context, int question, int kind, uint32_t facts);
  // A BC_DIALOG_SIGN_IN dialog's user name and password, as the browser saved them for its site,
  // to fill it with unless something is typed in it. Never for a page in an Agent Space. The
  // strings last only for the call.
  void (*tab_dialog_filled)(void* context, bc_id tab, bc_id dialog, const char* username,
                            const char* password);
  // |blocked| is how many pop-ups the page's blocker holds; 0 once they're opened or gone.
  void (*tab_popups_blocked)(void* context, bc_id tab, size_t blocked);
} bc_host;

// Call it once, on the main thread; it runs the main run loop.
BC_EXPORT int bc_main(int argc, const char** argv, const bc_host* host);

#if defined(_WIN32)
#define BC_APP_LIBRARY L"Browser.dll"
#else
#define BC_APP_LIBRARY "libBrowser.so"
#endif
#define BC_APP_ENTRY "bc_app_host"
typedef const bc_host* (*bc_app_entry)(int* argc, const char*** argv);

typedef struct bc_api {
  size_t (*profile_search_url)(bc_id profile, const char* text, char* url, size_t capacity);
  // True while a Wayland compositor tiles the window against any edge.
  bool (*window_is_tiled)(bc_id window);
  // The text the app keeps with a window's restore data, or with the session when |window| is 0.
  // Returns its length; at most 16 KiB of UTF-8, never read by the core. keep() replaces it.
  size_t (*kept)(bc_id window, char* out, size_t capacity);
  void (*keep)(bc_id window, const char* text);
  // A Space's or a tab's key as it is in the saved session, which a relaunch gives back: 0 when
  // it has none, and 0 for a key that no Space or tab has now.
  size_t (*node_key)(bc_id id, char* out, size_t capacity);
  bc_id (*key_node)(const char* key);
  // Every "Always allow" a profile gave a site to open an app, a line each as "origin\tscheme".
  // Returns its length.
  size_t (*profile_app_opens)(bc_id profile, char* out, size_t capacity);
  // Takes back an origin's "Always allow" for |scheme|: the site asks again next time.
  void (*profile_forget_app_open)(bc_id profile, const char* origin, const char* scheme);
  // The hosts a profile keeps at a zoom other than its default, a line each as "host\tpercent".
  // Returns its length.
  size_t (*profile_zoomed_sites)(bc_id profile, char* out, size_t capacity);
  // Puts |host| back at the profile's default zoom, with every tab showing it.
  void (*profile_reset_zoom)(bc_id profile, const char* host);
  // A tab's zoom in percent, or 0 while it's at its profile's default zoom.
  int (*tab_zoom_percent)(bc_id tab);
  // The tools the page in |tab| offers agents through WebMCP (document.modelContext), its top
  // frame's alone, as a JSON array of {name, title, description, input_schema, read_only}: the
  // page's own words, which may lie. "[]" when |agent| may not act in the tab. Returns its length.
  size_t (*agent_page_tools)(const char* agent, bc_id tab, char* out, size_t capacity);
  // Runs the top frame's tool |name| with |input|, a JSON object, as the page's own code. |done|
  // is called once, on the main thread, with the page's answer, or NULL when it failed; the answer
  // lasts only for the call. Returns false, and never calls |done|, when |agent| may not act in
  // the tab or its top frame offers no tool of that name.
  bool (*agent_use_page_tool)(const char* agent,
                              bc_id tab,
                              const char* name,
                              const char* input,
                              void (*done)(void* context, const char* answer),
                              void* context);
} bc_api;

BC_EXPORT const bc_api* bc_get_api(uint32_t* size);

BC_EXPORT void bc_quit(void);

BC_EXPORT void bc_restart(void);

BC_EXPORT bool bc_quitting(void);

BC_EXPORT bc_id bc_window_open(bc_rect bounds, void* ui_view);

BC_EXPORT void* bc_wayland_display(void (*dispatched)(void));

BC_EXPORT double bc_display_scale(void);

BC_EXPORT void* bc_window_wayland_surface(bc_id window, double* width, double* height);

BC_EXPORT void bc_window_ui_takes_keyboard(bc_id window);

BC_EXPORT void bc_window_ui_holds_keyboard(bc_id window);

BC_EXPORT bool bc_window_keyboard_is_ui(bc_id window);

BC_EXPORT bool bc_window_keyboard_in_child(bc_id window);

BC_EXPORT bool bc_window_keyboard_page(bc_id window, bc_rect* frame);

BC_EXPORT bool bc_window_focus_ring(bc_id window, bc_rect* frame);

BC_EXPORT bool bc_window_dialog(bc_id window, bc_rect* frame);

BC_EXPORT bool bc_window_devtools(bc_id window, bc_rect* devtools, bc_rect* page);

BC_EXPORT size_t bc_window_popups(bc_id window, bc_rect* frames, size_t count);

BC_EXPORT void bc_window_overlay_takes_keyboard(bc_id window, bool takes);

BC_EXPORT void bc_window_minimize(bc_id window);

BC_EXPORT void bc_window_toggle_maximized(bc_id window);

BC_EXPORT void bc_window_ui_text_input(bc_id window, bool focused, double x, double y,
                                       double height);

BC_EXPORT void bc_app_window_text_input(void* surface, bool focused, double x, double y,
                                        double height);

BC_EXPORT void bc_app_window_text_input_end(void* surface);

BC_EXPORT void bc_hold_keys(bool in_core);

// |take| runs during the call.
BC_EXPORT void bc_give_held_keys(void (*take)(void* context, const bc_key* keys, size_t count),
                                 void* context);

BC_EXPORT bool bc_window_restore(bc_id window);

BC_EXPORT size_t bc_saved_window_frames(bc_rect* frames, size_t count);

BC_EXPORT bool bc_saved_window_maximized(size_t index);

BC_EXPORT bc_id bc_window_open_saved(size_t index, bc_rect bounds, void* ui_view);

BC_EXPORT void bc_window_close(bc_id window);

BC_EXPORT void bc_window_answer_downloads(bc_id window, bool cancel);

BC_EXPORT void bc_window_set_title(bc_id window, const char* title);

BC_EXPORT void bc_window_activate(bc_id window);

BC_EXPORT bc_id bc_space_create(const char* name, bc_id after);

BC_EXPORT void bc_space_move(bc_id space, bc_id after);

BC_EXPORT bc_id bc_space_create_for_agent(const char* name,
                                          const char* agent,
                                          const char* agent_name,
                                          bc_id profile);

BC_EXPORT bc_id bc_space_create_for_agent_private(const char* name,
                                                  const char* agent,
                                                  const char* agent_name,
                                                  bc_id like);

BC_EXPORT size_t bc_space_agent(bc_id space, char* agent, size_t capacity);

BC_EXPORT size_t bc_space_agent_name(bc_id space, char* name, size_t capacity);

BC_EXPORT bool bc_agent_may_act(const char* agent,
                                bc_id tab,
                                const char* action,
                                char* reason,
                                size_t capacity,
                                int* failure);

BC_EXPORT bool bc_agent_release_tab(const char* agent, bc_id tab);

BC_EXPORT size_t bc_agent_disconnected(const char* agent);

BC_EXPORT void bc_agent_set_working(const char* agent, bool working);
BC_EXPORT void bc_agent_pause_media(const char* agent);

BC_EXPORT bc_id bc_agent_open_tab(const char* agent, bc_id profile, const char* url);

BC_EXPORT bool bc_agent_navigate(const char* agent, bc_id tab, const char* url);

#define BC_AGENT_CLOSED 0
#define BC_AGENT_CLOSE_REFUSED 1
#define BC_AGENT_CLOSE_PINNED 2
#define BC_AGENT_CLOSE_ASKS 3
#define BC_AGENT_CLOSE_PENDING 4
#define BC_AGENT_CLOSE_RETURNED 5

BC_EXPORT int bc_agent_close_tab(const char* agent, bc_id tab, bool discard);
BC_EXPORT int bc_agent_archive_tab(const char* agent, bc_id tab, bool discard);

BC_EXPORT size_t bc_agent_list_tabs(const char* agent, bc_id* tabs, size_t capacity);

BC_EXPORT size_t bc_agent_page_log(const char* agent,
                                   bc_id tab,
                                   bool* developer_mode,
                                   char* log,
                                   size_t capacity);

#define BC_AGENT_PAGE_SNAPSHOT 0
#define BC_AGENT_PAGE_CLICK 1
#define BC_AGENT_PAGE_TYPE 2
#define BC_AGENT_PAGE_TYPE_SUBMIT 3
#define BC_AGENT_PAGE_KEY 4
#define BC_AGENT_PAGE_SCROLL_DOWN 5
#define BC_AGENT_PAGE_SCROLL_UP 6
#define BC_AGENT_PAGE_BACK 7
#define BC_AGENT_PAGE_FORWARD 8
#define BC_AGENT_PAGE_SCREENSHOT 9
#define BC_AGENT_PAGE_QUIET 10
#define BC_AGENT_PAGE_SELECT 11
#define BC_AGENT_PAGE_SCROLL_TO 12
#define BC_AGENT_PAGE_FILE_FIELD 13
// Acting by position, where the outline has no usable element. |text|'s first line holds pixels
// in the tab's latest screenshot: HIT's "x y" (or "x y x y" for a drag's two ends) answers with
// {"at": [{"element", "role", "name", "password", "extension"}, ...]}, element 0 where nothing can
// be named. The acts then take |element| as the element they were checked on, which must still be
// there: CLICK_AT "x y", TYPE_AT "x y" then a newline and the text, DRAG "x y x y to-element".
#define BC_AGENT_PAGE_HIT 14
#define BC_AGENT_PAGE_CLICK_AT 15
#define BC_AGENT_PAGE_TYPE_AT 16
#define BC_AGENT_PAGE_TYPE_AT_SUBMIT 17
#define BC_AGENT_PAGE_DRAG 18

#define BC_SECRET_KIND_CARD 1
#define BC_SECRET_KIND_CODE 2
#define BC_SECRET_KIND_OTHER 3

BC_EXPORT void bc_agent_page(const char* agent,
                             bc_id tab,
                             uint64_t request,
                             int action,
                             int64_t element,
                             const char* text);

BC_EXPORT void bc_agent_request(const char* agent,
                                bc_id tab,
                                uint64_t request,
                                const char* method,
                                const char* url,
                                const char* headers,
                                const char* body,
                                size_t size);

BC_EXPORT bool bc_tab_take_back(bc_id tab);

BC_EXPORT bool bc_agent_hand_off(const char* agent, bc_id tab);

BC_EXPORT bool bc_tab_hand_back(bc_id tab);

BC_EXPORT bool bc_tab_held(bc_id tab);

#define BC_FILE_FIELD_PUT 0
#define BC_FILE_FIELD_NONE 1
#define BC_FILE_FIELD_LEFT 2
#define BC_FILE_FIELD_CLOSED 3

BC_EXPORT bool bc_file_field_choose(bc_id field, bc_id window);

BC_EXPORT void bc_file_field_drop(bc_id field);

BC_EXPORT bool bc_file_field_put(bc_id field, const char* const* paths, size_t count);

#define BC_PDF_READ 0
#define BC_PDF_LOCKED 1
#define BC_PDF_BROKEN 2
#define BC_PDF_CLOSED 3
#define BC_PDF_TIMEOUT 4

#define BC_PDF_MOST_PAGES 30

BC_EXPORT bc_id bc_pdf_read(const uint8_t* bytes, size_t size, int first, int count);

BC_EXPORT size_t bc_pdf_page_text(bc_id read, int index, char* text, size_t capacity);

BC_EXPORT size_t bc_pdf_page_picture(bc_id read, int index, uint8_t* jpeg, size_t capacity);

BC_EXPORT void bc_pdf_drop(bc_id read);

BC_EXPORT bool bc_tab_give_to_agent(bc_id tab, bc_id space);

BC_EXPORT bool bc_tab_return_from_agent(bc_id tab);

typedef struct bc_handed_place {
  bc_id home;
  bool pinned;
  bc_id folder;
  size_t index;
  bc_id tile;
} bc_handed_place;

BC_EXPORT bool bc_tab_handed_place(bc_id tab, bc_handed_place* place);

BC_EXPORT bc_id bc_tab_handed_tile(bc_id tile);

BC_EXPORT bool bc_tab_may_be_given(bc_id tab);

BC_EXPORT bc_id bc_space_profile(bc_id space);

BC_EXPORT bool bc_space_set_profile(bc_id space, bc_id profile);

BC_EXPORT size_t bc_profiles(bc_id* profiles, size_t capacity);

BC_EXPORT size_t bc_profile_name(bc_id profile, char* name, size_t capacity);

BC_EXPORT bool bc_profile_rename(bc_id profile, const char* name);

BC_EXPORT bc_id bc_profile_create(const char* name);

BC_EXPORT bool bc_profile_delete(bc_id profile);

BC_EXPORT size_t bc_profile_download_folder(bc_id profile, char* path, size_t capacity);
BC_EXPORT size_t bc_profile_dir(bc_id profile, char* path, size_t capacity);
BC_EXPORT bool bc_profile_set_download_folder(bc_id profile, const char* path);
#define BC_SAVE_PASSWORDS 0
#define BC_SAVE_ADDRESSES 1
#define BC_SAVE_CARDS 2
BC_EXPORT bool bc_profile_offers_to_save(bc_id profile, int what, bool* offers);
BC_EXPORT bool bc_profile_set_offers_to_save(bc_id profile, int what, bool offer);
BC_EXPORT bool bc_profile_secure_connections(bc_id profile, bool* on);
BC_EXPORT bool bc_profile_set_secure_connections(bc_id profile, bool on);
BC_EXPORT void bc_profile_read(bc_id profile,
                               uint64_t read,
                               const char* url,
                               size_t max_bytes,
                               int64_t timeout_ms);
BC_EXPORT size_t bc_profile_search_engines(bc_id profile, char* engines, size_t capacity);
BC_EXPORT size_t bc_profile_search_engine(bc_id profile, char* keyword, size_t capacity);
BC_EXPORT size_t bc_profile_search_url(bc_id profile, const char* text, char* url, size_t capacity);
BC_EXPORT bool bc_profile_set_search_engine(bc_id profile, const char* keyword);
BC_EXPORT double bc_profile_archive_after(bc_id profile);
#define BC_ARCHIVE_NEVER -1.0
BC_EXPORT bool bc_profile_set_archive_after(bc_id profile, double seconds);
BC_EXPORT bool bc_profile_sort_tabs(bc_id profile);
BC_EXPORT bool bc_profile_set_sort_tabs(bc_id profile, bool on);

BC_EXPORT size_t bc_profile_notes_service(bc_id profile, char* service, size_t capacity);
BC_EXPORT void bc_profile_set_notes_service(bc_id profile, const char* service);

BC_EXPORT bool bc_profile_add_history(bc_id profile, const bc_history_page* pages, size_t count);

BC_EXPORT bool bc_profile_list_history(bc_id profile, uint64_t request, int64_t before,
                                       const char* text, size_t max);

#define BC_PICK_HISTORY 1

BC_EXPORT void bc_profile_pick_for_site(const bc_id* profiles,
                                        size_t count,
                                        const char* url,
                                        uint64_t request);

typedef struct bc_address_field {
  int32_t type;
  const char* value;
  int32_t status;
} bc_address_field;

typedef struct bc_address {
  const bc_address_field* fields;
  size_t count;
} bc_address;

BC_EXPORT bool bc_profile_add_addresses(bc_id profile, const bc_address* addresses, size_t count);

BC_EXPORT size_t bc_spaces(bc_id* spaces, size_t capacity);

BC_EXPORT size_t bc_space_name(bc_id space, char* name, size_t capacity);

BC_EXPORT void bc_space_set_name(bc_id space, const char* name);

BC_EXPORT bool bc_space_color(bc_id space, uint32_t* color);

BC_EXPORT void bc_space_set_color(bc_id space, bool has_color, uint32_t color);

BC_EXPORT size_t bc_space_icon(bc_id space, char* icon, size_t capacity);

BC_EXPORT void bc_space_set_icon(bc_id space, const char* icon);

BC_EXPORT size_t bc_space_theme(bc_id space, char* theme, size_t capacity);

BC_EXPORT void bc_space_set_theme(bc_id space, const char* theme);

typedef struct bc_boost_colors {
  uint32_t background;
  uint32_t text;
  uint32_t accent;
  uint32_t accent_text;
} bc_boost_colors;

BC_EXPORT void bc_space_set_boost_colors(bc_id space, const bc_boost_colors* colors);

BC_EXPORT bool bc_space_delete(bc_id space);

BC_EXPORT size_t bc_space_today(bc_id space, bc_id* tabs, size_t capacity);

BC_EXPORT size_t bc_space_pinned(bc_id space, bc_id* tabs, size_t capacity);

BC_EXPORT bool bc_space_pinned_open(bc_id space);

BC_EXPORT void bc_space_set_pinned_open(bc_id space, bool open);

BC_EXPORT bool bc_folder(bc_id id, bool* open);

BC_EXPORT size_t bc_folder_name(bc_id folder, char* name, size_t capacity);

BC_EXPORT bc_id bc_folder_of(bc_id id);

BC_EXPORT bc_id bc_folder_create(bc_id space, const char* name, bc_id folder, size_t index);

BC_EXPORT bc_id bc_folder_create_today(bc_id space, const char* name, const bc_id* tabs,
                                       size_t count);

BC_EXPORT void bc_folder_rename(bc_id folder, const char* name);
BC_EXPORT void bc_folder_set_open(bc_id folder, bool open);

BC_EXPORT size_t bc_folder_icon(bc_id folder, char* icon, size_t capacity);

BC_EXPORT void bc_folder_set_icon(bc_id folder, const char* icon);

BC_EXPORT bc_id bc_folder_duplicate(bc_id folder);

BC_EXPORT void bc_folder_move(bc_id folder, bool pinned, bc_id to, size_t index);

BC_EXPORT void bc_folder_delete(bc_id folder);

BC_EXPORT bc_id bc_folder_live_create(bc_id space, int source, const char* name);

BC_EXPORT int bc_folder_live(bc_id folder);

BC_EXPORT void bc_folder_live_end(bc_id folder);

BC_EXPORT void bc_folder_live_fetch(bc_id folder, bool refresh);

BC_EXPORT void bc_tab_recent_fetch(bc_id tab);

#define BC_FAVORITES_EVERY 0
#define BC_FAVORITES_PROFILE 1
#define BC_FAVORITES_SPACE 2

BC_EXPORT size_t bc_favorites(bc_id* tabs, size_t capacity);

BC_EXPORT bc_id bc_favorite_space(bc_id tab);

BC_EXPORT int bc_favorites_scope(void);
BC_EXPORT void bc_set_favorites_scope(int scope);

BC_EXPORT bc_id bc_tab_profile(bc_id tab);

BC_EXPORT double bc_tab_last_seen(bc_id tab);

BC_EXPORT size_t bc_tab_split(bc_id tab, bc_id* tabs, size_t capacity);

BC_EXPORT bc_id bc_tab_split_focused(bc_id tab);

BC_EXPORT bool bc_tab_split_with(bc_id tab, bc_id with, bool left);

BC_EXPORT void bc_tab_separate(bc_id tab);

BC_EXPORT bool bc_tab_move_in_split(bc_id tab, size_t index);

BC_EXPORT bool bc_tab_split_stacked(bc_id tab);

BC_EXPORT bool bc_tab_set_split_stacked(bc_id tab, bool stacked);

BC_EXPORT double bc_tab_split_share(bc_id tab);

BC_EXPORT bool bc_tab_set_split_shares(bc_id tab, const double* shares, size_t count);

BC_EXPORT bc_id bc_tab_split_expanded(bc_id tab);

BC_EXPORT bool bc_tab_set_split_expanded(bc_id tab, bool expanded);

BC_EXPORT size_t bc_tab_split_name(bc_id tab, char* name, size_t capacity);

BC_EXPORT bool bc_tab_set_split_name(bc_id tab, const char* name);

BC_EXPORT size_t bc_tab_split_icon(bc_id tab, char* icon, size_t capacity);

BC_EXPORT bool bc_tab_set_split_icon(bc_id tab, const char* icon);

BC_EXPORT void bc_window_show_space(bc_id window, bc_id space);

BC_EXPORT double bc_window_sidebar_width(bc_id window);
BC_EXPORT void bc_window_set_sidebar_width(bc_id window, double width);

BC_EXPORT bc_id bc_window_space_tab(bc_id window, bc_id space);

BC_EXPORT void bc_window_set_page_frame(bc_id window, bc_rect frame, double corner_radius);

BC_EXPORT void bc_window_set_agent_page_size(bc_id window, double width, double height);

BC_EXPORT void bc_window_set_focus_color(bc_id window, uint32_t color);

BC_EXPORT void bc_window_set_page_color(bc_id window, uint32_t color);

BC_EXPORT bool bc_tab_background_color(bc_id tab, uint32_t* color);

BC_EXPORT void bc_window_page_moving(bc_id window, bool moving);

BC_EXPORT void bc_window_set_page_scale(bc_id window, double scale);

// A tab of 0 shows the empty page.
BC_EXPORT void bc_window_select(bc_id window, bc_id tab);

BC_EXPORT void bc_window_focus_page(bc_id window);

BC_EXPORT void bc_window_focus_page_end(bc_id window, bool last);

BC_EXPORT bc_id bc_window_clear(bc_id window);

BC_EXPORT size_t bc_window_undo_clear(bc_id window, bc_id clear);

BC_EXPORT bc_id bc_window_undo_delete_space(bc_id window, bc_id space);

// Puts back a sidebar backup: its Spaces take the place of those of the shown Space's profile.
// False when the shown Space can't take one (an agent's, a private window's).
BC_EXPORT bool bc_window_restore_sidebar(bc_id window, const bc_saved_session* sidebar);

BC_EXPORT bc_id bc_window_reopen_closed_tab(bc_id window);

BC_EXPORT bc_closed_next bc_window_closed_next(bc_id window);

BC_EXPORT bc_id bc_window_open_closed(bc_id closed, bc_rect bounds, void* ui_view);

BC_EXPORT bc_id bc_window_reopen_tab(bc_id window, bc_id closed);

BC_EXPORT bc_id bc_window_restore_archived(bc_id window, bc_id archived);

BC_EXPORT bool bc_window_run_extension(bc_id window, const char* id, bc_rect anchor);

BC_EXPORT bool bc_window_run_extension_command(bc_id window, const char* id, const char* name);

BC_EXPORT void bc_extension_set_pinned(bc_id profile, const char* id, bool pinned);

BC_EXPORT bool bc_extension_remove(bc_id profile, const char* id);

BC_EXPORT void bc_extension_crash_told(bc_id profile, const char* id);

BC_EXPORT bool bc_extension_turn_on(bc_id profile, const char* id);

BC_EXPORT void bc_extension_answer(bc_id question, bool accept);

BC_EXPORT void bc_extensions_report(void);

BC_EXPORT bc_id bc_archive_clear(void);

BC_EXPORT bool bc_tab_snooze(bc_id tab, double until);

BC_EXPORT bool bc_archive_snooze(bc_id archived, double until);

BC_EXPORT bc_id bc_archive_remove(bc_id archived);

BC_EXPORT size_t bc_archive_undo_remove(bc_id removal);

// Takes the app's Settings; see bc_settings. The core acts on what changed.
BC_EXPORT void bc_set_settings(const bc_settings* settings);

// The saved session for bc_host.session_load; NULL when there's none, or it isn't readable.
BC_EXPORT void bc_session_read(const bc_saved_session* session);
// Gives the session to bc_host.session_write when it changed since it was last written, or
// |even_unchanged|, unless a closed window keeps it as it was.
BC_EXPORT void bc_session_save(bool even_unchanged);

BC_EXPORT bool bc_archive_note(void);
BC_EXPORT void bc_dismiss_archive_note(void);

BC_EXPORT void bc_age_tabs_for_testing(double seconds);
BC_EXPORT bool bc_battery_saver_active(void);
BC_EXPORT void bc_battery_saver_off_for_now(void);
BC_EXPORT bool bc_battery_saver_enabled(void);
BC_EXPORT void bc_set_battery_saver_enabled(bool enabled);
BC_EXPORT void bc_battery_for_testing(int percent, bool plugged);
BC_EXPORT size_t bc_ad_block_lists(char* lists, size_t capacity);
BC_EXPORT bool bc_ad_block_lists_locked(void);
BC_EXPORT void bc_set_ad_block_list(const char* key, bool on);
BC_EXPORT size_t bc_ad_block_filters(char* filters, size_t capacity);
BC_EXPORT bool bc_ad_block_filters_locked(void);
BC_EXPORT void bc_set_ad_block_filters(const char* filters);

BC_EXPORT size_t bc_crash_reports_collector(char* host, size_t capacity);
BC_EXPORT void bc_answer_crash_report(bool send);

// |sent| runs after the call returns, on the main thread.
BC_EXPORT void bc_send_daily_count(const char* version,
                                   const char* channel,
                                   bool first,
                                   bool weekly,
                                   bool monthly,
                                   void (*sent)(void* context, bool ok),
                                   void* context);

#define BC_DOWNLOAD_OPEN 0
#define BC_DOWNLOAD_SHOW 1
#define BC_DOWNLOAD_PAUSE 2
#define BC_DOWNLOAD_RESUME 3
#define BC_DOWNLOAD_CANCEL 4
#define BC_DOWNLOAD_REMOVE 5
#define BC_DOWNLOAD_KEEP 6

BC_EXPORT void bc_download_act(bc_id download, int action);

BC_EXPORT void bc_downloads_clear(bc_id profile, bool off_the_record);

BC_EXPORT void bc_agent_download_answer(bc_id download, bool keep);

BC_EXPORT void bc_download_icon(bc_id download);

BC_EXPORT void bc_page_favicon(const char* url);

BC_EXPORT size_t bc_url_site(const char* url, char* site, size_t capacity);

BC_EXPORT void bc_window_suggest(bc_id window, const char* keyword, const char* text,
                                 bool complete);

BC_EXPORT bc_id bc_window_remove_suggestion(bc_id window, const char* url);

BC_EXPORT bc_id bc_window_remove_history(bc_id window, bc_id profile, const char* url,
                                         int64_t begin, int64_t end);

BC_EXPORT bc_id bc_window_clear_history(bc_id window, bc_id profile, int64_t begin, int64_t end);

BC_EXPORT bool bc_window_undo_remove_suggestion(bc_id window, bc_id removal);

BC_EXPORT bool bc_window_redo_remove_suggestion(bc_id window, bc_id removal);

BC_EXPORT bc_id bc_tab_open(bc_id window, const char* url, bool when_shown);

BC_EXPORT bc_id bc_tab_open_typed(bc_id window, const char* url, bool when_shown,
                                  const char* typed);

BC_EXPORT size_t bc_typed_url(bc_id window, const char* text, char* url, size_t capacity);

BC_EXPORT size_t bc_search_url(bc_id window,
                               const char* keyword,
                               const char* text,
                               char* url,
                               size_t capacity);

BC_EXPORT bc_id bc_tab_open_preview(bc_id opener, const char* url, bc_rect frame);

BC_EXPORT void bc_tab_show_in(bc_id tab, void* view, bc_rect frame, double corner_radius);

BC_EXPORT void bc_tab_draw_preview(bc_id tab,
                                   double scale,
                                   double about_x,
                                   double about_y,
                                   double opacity);

BC_EXPORT bool bc_tab_show_tile(bc_id tab,
                                void* view,
                                bc_rect frame,
                                double corner_radius,
                                bool takes_wheel);

BC_EXPORT void bc_tab_end_tile(bc_id tab);

BC_EXPORT void bc_window_keep_preview(bc_id window, bc_id tab);

BC_EXPORT void bc_window_keep_archived_preview(bc_id window, bc_id tab, bc_id archived);

BC_EXPORT void bc_tab_show(bc_id tab, bc_rect frame);

BC_EXPORT void bc_tab_navigate(bc_id tab, const char* url);

BC_EXPORT void bc_tab_navigate_typed(bc_id tab, const char* url, const char* typed);

BC_EXPORT void bc_tab_follow(bc_id tab, const char* url);

BC_EXPORT void bc_tab_go_back(bc_id tab);
BC_EXPORT void bc_tab_go_forward(bc_id tab);

BC_EXPORT void bc_tab_history(bc_id tab, bool forward);

BC_EXPORT void bc_tab_go_to_history(bc_id tab, int offset);

BC_EXPORT bc_id bc_tab_open_history(bc_id tab, int offset);

BC_EXPORT void bc_tab_reload(bc_id tab, bool bypass_cache);

BC_EXPORT void bc_tab_wait(bc_id tab);

BC_EXPORT void bc_tab_stop(bc_id tab);

BC_EXPORT void bc_tab_clear_site(bc_id tab, bool cookies);

BC_EXPORT void bc_tab_clear_site_data(bc_id tab);

BC_EXPORT bool bc_system_engine_available(void);

BC_EXPORT bool bc_system_engine_on(void);
BC_EXPORT void bc_set_system_engine_on(bool on);

BC_EXPORT size_t bc_system_engine_sites(bc_id profile, char* sites, size_t capacity);
BC_EXPORT size_t bc_system_engine_kept_sites(bc_id profile, char* sites, size_t capacity);
BC_EXPORT void bc_system_engine_use_site(bc_id profile, const char* site, bool on);

BC_EXPORT bool bc_tab_set_system_engine(bc_id tab, bool on);

BC_EXPORT void bc_tab_close_media_note(bc_id tab);

#define BC_WIDEVINE_NONE 0
#define BC_WIDEVINE_ABSENT 1
#define BC_WIDEVINE_DOWNLOADING 2
#define BC_WIDEVINE_FAILED 3
#define BC_WIDEVINE_RESTART 4
#define BC_WIDEVINE_READY 5

BC_EXPORT int bc_widevine(void);

BC_EXPORT void bc_widevine_download(void);

BC_EXPORT void bc_widevine_remove(void);

#define BC_PLAYREADY_NONE 0
#define BC_PLAYREADY_WINDOWS_11 1
#define BC_PLAYREADY_X64 2
#define BC_PLAYREADY_HARDWARE 3
BC_EXPORT int bc_playready_needs(void);

BC_EXPORT size_t bc_tab_find_open(bc_id tab, char* text, size_t capacity);

BC_EXPORT void bc_tab_find(bc_id tab, const char* text, bool forward);

BC_EXPORT void bc_tab_find_close(bc_id tab);

BC_EXPORT void bc_tab_element_at(bc_id tab, double x, double y);

BC_EXPORT void bc_tab_capture(bc_id tab, uint64_t request, bool full_page, bc_rect rect);

BC_EXPORT void bc_tab_picture(bc_id tab, uint64_t request, int width, int height);

BC_EXPORT void bc_tab_read_text(bc_id tab, uint64_t request);

BC_EXPORT void bc_tab_translate_read(bc_id tab, uint64_t request);

BC_EXPORT void bc_tab_translate_show(bc_id tab, uint64_t request, const char* texts);

BC_EXPORT void bc_tab_translate_revert(bc_id tab);

BC_EXPORT void bc_tab_capture_end(bc_id tab);

BC_EXPORT bool bc_board_add_capture(bc_id profile, const char* id, const uint8_t* png, size_t size);

#define BC_PERMISSION_ALLOW 0
#define BC_PERMISSION_BLOCK 1
#define BC_PERMISSION_DISMISS 2

BC_EXPORT void bc_tab_answer_permission(bc_id tab, int answer);
BC_EXPORT bool bc_tab_permission_quiet(bc_id tab);

BC_EXPORT void bc_tab_answer_dialog(bc_id tab,
                                    bc_id dialog,
                                    bool accept,
                                    const char* text,
                                    const char* password,
                                    bool checked);

BC_EXPORT void bc_tab_site_controls(bc_id tab);

BC_EXPORT void bc_site_controls_close(void);

BC_EXPORT void bc_tab_cast(bc_id tab);

BC_EXPORT void bc_cast_close(void);

BC_EXPORT void bc_tab_cast_to(bc_id tab, const char* id);

BC_EXPORT void bc_tab_choose_device(bc_id tab, const char* id);

BC_EXPORT void bc_tab_cancel_chooser(bc_id tab);

BC_EXPORT void bc_tab_scan_devices(bc_id tab);

BC_EXPORT void bc_tab_device_settings(bc_id tab);

BC_EXPORT void bc_tab_pair(bc_id tab, const char* pin);

BC_EXPORT void bc_tab_cancel_pair(bc_id tab);

BC_EXPORT void bc_tab_pair_for_testing(bc_id tab, int kind);

BC_EXPORT void bc_tab_remove_site_device(bc_id tab, size_t index);

BC_EXPORT void bc_tab_set_site_permission(bc_id tab, int type, int value);

BC_EXPORT void bc_tab_reset_site_permissions(bc_id tab);

BC_EXPORT void bc_tab_set_ad_blocking(bc_id tab, bool on);
BC_EXPORT size_t bc_ad_blocking_off_sites(bc_id profile, char* sites, size_t capacity);
BC_EXPORT void bc_ad_blocking_turn_on_site(bc_id profile, const char* site);

BC_EXPORT void bc_tab_set_developer_mode(bc_id tab, bool on);
BC_EXPORT size_t bc_developer_mode_sites(bc_id profile, char* sites, size_t capacity);
BC_EXPORT void bc_developer_mode_turn_off_site(bc_id profile, const char* site);

BC_EXPORT void bc_profile_set_boost(bc_id profile, const char* site, const char* css);
BC_EXPORT void bc_tab_boost_zap(bc_id tab, bool on);

#define BC_BOOST_SCRIPT_ON 0
#define BC_BOOST_SCRIPT_NEW 1
#define BC_BOOST_SCRIPT_CHANGED 2
#define BC_BOOST_SCRIPT_TOO_LARGE 3
#define BC_BOOST_SCRIPT_MAX_BYTES 262144

BC_EXPORT int bc_profile_set_boost_script(bc_id profile, const char* site, const char* script,
                                          size_t size);
BC_EXPORT int bc_profile_boost_script_state(bc_id profile, const char* site, const char* script,
                                            size_t size);
BC_EXPORT bool bc_profile_turn_on_boost_script(bc_id profile, const char* site, const char* script,
                                               size_t size);
BC_EXPORT void bc_profile_forget_boost_script(bc_id profile, const char* site);

typedef struct bc_arrange_kind {
  const char* kind;
  const char* word;
} bc_arrange_kind;
typedef struct bc_arrange_look {
  uint32_t accent;
  uint32_t label;
  uint32_t ink;
  double line;
  double radius;
  const bc_arrange_kind* kinds;
  size_t count;
  const char* other;
  double rest;
  double room_omega;
  double land_response;
  double land_damping;
} bc_arrange_look;

BC_EXPORT bool bc_tab_arrange(bc_id tab, bool on, const bc_arrange_look* look);

typedef struct bc_arrange_lift {
  uint32_t rim;
  uint32_t outline;
  uint32_t shadow;
  double outline_blur;
  double shadow_y;
  double shadow_blur;
} bc_arrange_lift;
BC_EXPORT void bc_arrange_set_lift(const bc_arrange_lift* lift);

#define BC_ARRANGE_DO_OUTER 0
#define BC_ARRANGE_DO_INNER 1
#define BC_ARRANGE_DO_UNDO 2
#define BC_ARRANGE_DO_HIDE 3
#define BC_ARRANGE_DO_PUT_BACK 4
#define BC_ARRANGE_DO_STAYS_ON_SCREEN 5
#define BC_ARRANGE_DO_SCROLLS_WITH_PAGE 6
#define BC_ARRANGE_DO_RESET 7
BC_EXPORT void bc_tab_arrange_do(bc_id tab, int action);

#define BC_ARRANGE_POINTING 0
#define BC_ARRANGE_CARRYING 1
#define BC_ARRANGE_PREVIEW 2
#define BC_ARRANGE_SELECTED 3
#define BC_ARRANGE_NONE 0
#define BC_ARRANGE_SETTLES 1
#define BC_ARRANGE_TRADES 2
#define BC_ARRANGE_FLOATS 3
#define BC_ARRANGE_REFUSED 4
#define BC_ARRANGE_FITS 0
#define BC_ARRANGE_DOESNT_FIT 1
#define BC_ARRANGE_NOT_SHOWN 2
#define BC_ARRANGE_COVERED 3

typedef struct bc_arrange_element {
  const char* kind;
  const char* name;
} bc_arrange_element;

typedef struct bc_arrange_state {
  int step;
  bc_arrange_element element;
  int change;
  bc_arrange_element before;
  bc_arrange_element after;
  int refused;
  bool on_screen;
  bool can_undo;
  bool can_reset;
  bc_rect box;
} bc_arrange_state;

#define BC_ARRANGEMENT_ON 0
#define BC_ARRANGEMENT_NEW 1
#define BC_ARRANGEMENT_CHANGED 2
#define BC_ARRANGEMENT_REFUSED 3
#define BC_ARRANGEMENT_MAX_BYTES 65536
#define BC_ARRANGEMENT_MAX_CHANGES 64

BC_EXPORT int bc_profile_set_arrangement(bc_id profile, const char* site, const char* arrangement,
                                         size_t size);
BC_EXPORT bool bc_profile_turn_on_arrangement(bc_id profile, const char* site,
                                              const char* arrangement, size_t size);

#define BC_POINT_CAN 0
#define BC_POINT_NOT_WEB 1
#define BC_POINT_PRIVATE 2
#define BC_POINT_OTHER_AGENT 3
#define BC_POINT_ARRANGING 4
BC_EXPORT int bc_tab_may_point(bc_id tab, const char* agent);

BC_EXPORT int bc_tab_point(bc_id tab, const char* agent, bool on);

#define BC_POINT_DO_OUTER 0
#define BC_POINT_DO_INNER 1
BC_EXPORT void bc_tab_point_do(bc_id tab, int action);

typedef struct bc_point_element {
  bc_arrange_element element;
  const char* address;
  const char* title;
  const char* tag;
  const char* text;
  const char* selector;
  const char* color;
  const char* background;
  const char* font;
  const char* font_size;
  const char* padding;
  bc_rect box;
  bool withheld;
  const uint8_t* png;
  size_t size;
  int width;
  int height;
} bc_point_element;

BC_EXPORT void bc_tab_picture_in_picture(bc_id tab);

BC_EXPORT void bc_tab_show_certificate(bc_id tab);

#define BC_OFFER_ACCEPT 0
#define BC_OFFER_NEVER 1
#define BC_OFFER_NOT_NOW 2

BC_EXPORT void bc_tab_answer_offer(bc_id tab, int answer, const char* username);

#define BC_PASSWORDS_NONE 0
#define BC_PASSWORDS_SAVED 1
#define BC_PASSWORDS_OFFER 2

BC_EXPORT void bc_tab_show_offer(bc_id tab);

BC_EXPORT bool bc_tab_show_autofill(bc_id tab, bool logins);

BC_EXPORT void bc_tab_close_page_menu(bc_id tab, int command);

BC_EXPORT void bc_profile_read_logins(bc_id profile);
BC_EXPORT void bc_profile_remove_login(bc_id profile,
                                       const char* key,
                                       const char* username,
                                       bool never);
BC_EXPORT void bc_profile_read_autofill(bc_id profile);
BC_EXPORT void bc_profile_remove_autofill(bc_id profile, const char* key);
#define BC_PASSWORDS_IMPORTED 0
#define BC_PASSWORDS_IMPORT_UNREADABLE 1
#define BC_PASSWORDS_IMPORT_NOT_EXPORT 2
#define BC_PASSWORDS_IMPORT_TOO_LARGE 3
#define BC_PASSWORDS_IMPORT_FAILED 4
BC_EXPORT bool bc_profile_import_passwords(bc_id profile, const char* path);

BC_EXPORT void bc_tab_jump_to_selection(bc_id tab);

BC_EXPORT void bc_tab_set_pinned(bc_id tab, bool pinned);

BC_EXPORT void bc_tab_move_to_favorites(bc_id tab, size_t index);

BC_EXPORT void bc_tab_move_split_to_favorites(bc_id tab, size_t index);

BC_EXPORT void bc_tab_move(bc_id tab, bool pinned, bc_id folder, size_t index);

BC_EXPORT void bc_tab_back_to_pinned_url(bc_id tab);

BC_EXPORT size_t bc_tab_pinned_url(bc_id tab, char* url, size_t capacity);

BC_EXPORT void bc_tab_set_pinned_url(bc_id tab, const char* url);

BC_EXPORT bc_id bc_tab_duplicate(bc_id tab);

BC_EXPORT size_t bc_tab_name(bc_id tab, char* name, size_t capacity);

BC_EXPORT void bc_tab_rename(bc_id tab, const char* name);

BC_EXPORT void bc_tab_set_icon(bc_id tab, const char* icon);

BC_EXPORT void bc_tab_set_muted(bc_id tab, bool muted);

BC_EXPORT void bc_tab_set_volume(bc_id tab, double volume);

BC_EXPORT void bc_tab_share_instead(bc_id tab);

#define BC_MEDIA_PLAY 0
#define BC_MEDIA_PAUSE 1
#define BC_MEDIA_NEXT 2
#define BC_MEDIA_PICTURE_IN_PICTURE 3
#define BC_MEDIA_PREVIOUS 4

BC_EXPORT void bc_tab_media(bc_id tab, int action);

BC_EXPORT void bc_tab_show_video(bc_id tab, bc_id window, bc_rect frame, double corner_radius);

BC_EXPORT void bc_tab_close_below(bc_id tab);

BC_EXPORT void bc_tab_move_to_space(bc_id tab, bc_id space);

BC_EXPORT int bc_tab_zoom(bc_id tab, int step);

#define BC_DEVTOOLS_TOGGLE 0
#define BC_DEVTOOLS_CONSOLE 1
#define BC_DEVTOOLS_INSPECT 2

BC_EXPORT void bc_tab_devtools(bc_id tab, int what);

BC_EXPORT void bc_tab_view_source(bc_id tab);

BC_EXPORT void bc_tab_print(bc_id tab);

BC_EXPORT void bc_tab_save_page(bc_id tab);

BC_EXPORT void bc_window_task_manager(bc_id window);

BC_EXPORT bool bc_trace_start(void);

BC_EXPORT void bc_trace_stop(void);

BC_EXPORT void bc_tab_close(bc_id tab, bool split);

BC_EXPORT void bc_tab_set_page_may_close(bc_id tab, bool may);

BC_EXPORT void bc_tab_forget_page(bc_id tab);

BC_EXPORT void bc_tab_keep_nothing(bc_id tab);

BC_EXPORT size_t bc_windows(bc_id* windows, size_t capacity);
BC_EXPORT bc_id bc_window_space(bc_id window);
BC_EXPORT bc_id bc_window_selected(bc_id window);
BC_EXPORT bc_id bc_tab_window(bc_id tab);
BC_EXPORT void bc_window_show_space_empty(bc_id window, bc_id space);

BC_EXPORT bc_id bc_window_open_private(bc_rect bounds, void* ui_view, bc_id profile);

BC_EXPORT bc_id bc_window_open_little(bc_rect bounds, void* ui_view, bc_id profile);

BC_EXPORT bc_id bc_window_open_blank(bc_rect bounds, void* ui_view, bc_id profile);

BC_EXPORT bc_id bc_window_take_tab(bc_id window, bc_id tab);

BC_EXPORT void bc_window_set_side_panel_frame(bc_id window, bc_rect frame);

BC_EXPORT void bc_window_close_side_panel(bc_id window);

BC_EXPORT bool bc_window_has_side_panel(bc_id window, const char* id);

BC_EXPORT void bc_window_toggle_side_panel(bc_id window, const char* id);

BC_EXPORT void bc_window_set_side_panel_width(bc_id window, double width);

BC_EXPORT void bc_window_start_move(bc_id window);

BC_EXPORT void bc_window_start_resize(bc_id window, bool right);

BC_EXPORT bool bc_window_is_maximized(bc_id window);

BC_EXPORT bool bc_window_is_full_screen(bc_id window);

BC_EXPORT void bc_window_toggle_full_screen(bc_id window);

BC_EXPORT bool bc_sync_set_server(const char* server);

BC_EXPORT void bc_sync_sign_in(void);

BC_EXPORT void bc_sync_sign_in_google(void);

BC_EXPORT void bc_sync_cancel(void);

BC_EXPORT void bc_sync_sign_out(void);

BC_EXPORT size_t bc_sync_recovery_words(char* words, size_t capacity);

BC_EXPORT bool bc_sync_enter_recovery_words(const char* words);

BC_EXPORT void bc_sync_start_over(void);

BC_EXPORT void bc_sync_request_pairing(void);

BC_EXPORT void bc_sync_answer_pairing(const char* id, bool add);

BC_EXPORT void bc_sync_read_devices(void);

BC_EXPORT void bc_sync_remove_device(const char* id);

BC_EXPORT void bc_sync_read_google(void);

BC_EXPORT void bc_sync_remove_google(void);

BC_EXPORT void bc_sync_read_activity(bc_sync_activity* activity);

BC_EXPORT void bc_sync_choose(int what, bool on);

BC_EXPORT void bc_sync_delete_account(void);

BC_EXPORT bool bc_share_count(int kind,
                              const bc_id* items,
                              size_t count,
                              size_t* tabs,
                              size_t* folders,
                              size_t* left_out);

BC_EXPORT uint64_t bc_share_make(int kind, const bc_id* items, size_t count);

BC_EXPORT void bc_share_list(void);

BC_EXPORT void bc_unshare(const char* id);

BC_EXPORT bc_id bc_tab_answer_share(bc_id tab, bc_id space, bool add);

BC_EXPORT size_t bc_window_child_title(bc_id window, char* title, size_t capacity);

BC_EXPORT void bc_answer_clipboard_requests(void);

// |done| runs on the UI's thread from a task of its own, never during the call.
BC_EXPORT void bc_clipboard_read_text(void (*done)(void* context, const char* text),
                                      void* context);

BC_EXPORT void bc_folder_move_to_space(bc_id folder, bc_id space);

#define BC_PAGE_MENU_PREVIEW_LINK (-1)

BC_EXPORT uint64_t bc_tab_link_card(bc_id tab);

BC_EXPORT void bc_link_card_picture(uint64_t card, const char* url);

BC_EXPORT void bc_link_card_cancel(uint64_t card);

#define BC_LINK_CARD_PRIVATE (-20001)
#define BC_LINK_CARD_PROXY (-20002)
#define BC_LINK_CARD_REDIRECT (-20003)
#define BC_LINK_CARD_TOO_BIG (-20004)

#ifdef __cplusplus
}
#endif

#endif
