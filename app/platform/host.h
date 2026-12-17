#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void drive_start(void);

bool drive_view_shown(void* view);

bool drive_view_key(void* view);

// Typed events for driven checks (#2561), written by the UI's one writer to the file
// BROWSER_DRIVE_EVENTS names. Set the driver's step as it begins each command; `fields` holds
// `count` strings, its keys and values in turn. Nothing is written unless the driver is on.
void ui_drive_step(uint64_t step);
void ui_drive_event(uint64_t step, const char* layer, const char* name, const char* subject,
                    const char* const* fields, size_t count);

void host_centered(double width, double height, double* x, double* y);

void host_preview_frameless(void);

void host_show_launch_window(const char* profile_dir, double x, double y, double width,
                             double height, bool maximized, double picture_width,
                             double picture_height, double foot_top, bool right);

size_t host_screens(double* frames, size_t count);

bool host_pointer(double* x, double* y);

bool host_window_frame(void* ui_view, double* x, double* y, double* width, double* height);

void host_close_launch_window(void);

void host_watch_finished_launching(void (*finished)(void));

bool host_save_launch_picture(void* ui_view, const char* profile_dir, double width, bool right);
bool host_save_launch_pixels(void* ui_view, const char* profile_dir, const uint8_t* pixels,
                             size_t columns, size_t rows);

bool host_app_icon(const char* app, size_t size, uint8_t* rgba);

void* host_ui_view(void);

void host_watch_fd(int fd, void (*ready)(void));

void host_window_opened(void* ui_view, uint64_t window);

void host_window_closed(void* ui_view);

void host_window_active(void* ui_view, bool active, bool whole_window);

void host_capture_name(char* name, size_t capacity);

void host_set_window_little(void* ui_view, bool grows);

void host_grow_little_window(void* ui_view);

void host_show_window(void* ui_view);

void host_hold_window(void* ui_view);

void host_show_window_behind(void* ui_view, void* above_ui_view);

void host_cascaded(void* ui_view, double* x, double* y, double* width, double* height);

void host_set_window_title(void* ui_view, const char* title);

void host_set_window_light(void* ui_view, bool light);

bool host_has_window_material(void);

void host_set_app_appearance(int appearance);

void host_activate(void* ui_view);

void host_set_window_shown(void* ui_view, bool shown);
bool host_window_shown(void* ui_view);

void host_add_dock_items(int (*little)(void), void (*chosen)(int item));

void host_set_little_status_item(void (*clicked)(void));

void host_set_little_task(const char* title, const char* arguments);

void host_watch_key_window(void (*changed)(void* ui_view));

bool host_window_is_key(void* ui_view);

void host_watch_window_main(void (*changed)(void* ui_view, bool main));

void host_watch_full_screen(void (*changed)(void* ui_view, bool entered));

void host_watch_swipes(bool (*swiped)(void* ui_view, double x, double y, bool back));

void host_watch_option_taps(void (*tapped)(void* ui_view));

void host_watch_ui_keyboard(void (*left)(void* ui_view));

bool host_after_menus(void (*apply)(void));
#if defined(__APPLE__)
void host_attach_system_menus(bool (*find_selection)(void* ui_view, bool perform),
                              bool (*edit_field)(void* view, const char* action, bool perform));
#endif

void host_watch_resigning_active(void (*resigning)(void));

void host_watch_active(void (*became_active)(void));
#if defined(__APPLE__) || defined(_WIN32)
void host_watch_session_lock(void (*locked)(void));
#endif
#ifdef __APPLE__
void host_selection_actions(bool enabled, uint8_t modifier,
                            void (*selected)(void*,double,double),void (*region)(void*));
size_t host_selected_text(void* ui_view,uint8_t* out,size_t len);
size_t host_recognize_text(const uint8_t* png,size_t length,bool code,uint8_t* out,size_t len);
typedef void (*WovenDictationEvent)(uint64_t session, uint8_t event, const char* text);
bool host_dictation_start(uint64_t session, WovenDictationEvent callback);
void host_dictation_end(uint64_t session, bool commit);
typedef void (*WovenWindowImage)(uint64_t request, uint8_t status,
                                 const uint8_t* png, size_t length);
bool host_window_picker_start(uint64_t request, WovenWindowImage callback);
void host_window_picker_cancel(uint64_t request);
bool host_mini_key(uint8_t kind, void (*show)(void));
void host_mini_return(void);
void host_mini_show(void* view);
#endif

bool host_reduce_motion(void);

void host_watch_reduce_motion(void (*changed)(void));

bool host_caret_blink(double* on, double* off);

bool host_twelve_hour_clock(void);

bool host_is_default_browser(void);

void host_make_default_browser(void (*answered)(void));

double host_since_launch(void);

#if defined(__APPLE__)
bool host_begin_temporary_session(void* ui_view);
double host_temporary_idle_seconds(void* ui_view);
#endif
void host_forget_window(void* ui_view);

#define HOST_COMMAND_BAR 0
#define HOST_ICON_PICKER 1
#define HOST_THEME_PICKER 2
#define HOST_FOLDER_PREVIEW 3
#define HOST_BOOST_EDITOR 4
#define HOST_TAB_SWITCHER 5
#define HOST_SITE_CONTROLS 7

void host_set_overlay_elevation(int overlay,
                                float outline_opacity,
                                double outline_radius,
                                float shadow_opacity,
                                double shadow_radius,
                                double shadow_drop);

void host_set_shadow_margin(void* view, double above, double sides, double below);

void host_add_overlay(int overlay, void* overlay_view, double radius, void (*dismissed)(void));

void host_set_overlay_shape(int overlay, const double* corners, size_t count);

void host_set_overlay_radius(int overlay, double radius);
#ifdef __APPLE__
void host_set_overlay_page(int overlay, bool page);
#endif

void host_set_overlay_growth(int overlay, double x, double y);

void host_set_overlay_shrink(int overlay);

void host_set_overlay_motion(int overlay,
                             double from,
                             double seconds,
                             double out,
                             double x1,
                             double y1,
                             double x2,
                             double y2);
void host_set_overlays_still(bool still);

void host_show_overlay(int overlay,
                       void* ui_view,
                       bool centered,
                       double left,
                       double top,
                       double width);

void host_set_overlay_height(int overlay, double height);

bool host_can_draw_emoji(const char* emoji);

void host_hide_overlay(int overlay);

void host_dismiss_overlay(int overlay);

void host_take_overlay_keyboard(int overlay);

void host_hold_keys(void);

void host_release_held_keys(void);

void host_add_find_bar(void* ui_view, void* find_bar_view, double right, double top);

void host_show_find_bar(void* ui_view, bool keyboard);
void host_release_find_bar_keyboard(void* ui_view);
void host_focus_page_view(void* ui_view);

void host_add_offer(void* ui_view, void* offer_view, double right, double top);

void host_show_offer(void* ui_view);

void host_hide_offer(void* ui_view);

void host_set_pane_corner(void* ui_view, double left, double right, double top);

void host_add_drop_targets(void* view);

void host_show_drop_targets(void* ui_view);

void host_hide_drop_targets(void);

void host_add_dialog(void* dialog_view);

void host_show_dialog(void* ui_view, double x, double y, double width, double height,
                      bool keyboard);

void host_hide_dialog(void);

void host_dialog_leaving(void);

void host_add_site_controls(void* view, void (*dismissed)(void));

void host_set_site_controls_shape(const double* corners, size_t count);

void host_show_site_controls(void* ui_view, double left, double top, double width, double height);

void host_set_site_controls_height(double height);

void host_site_controls_drew(double scale, double opacity, double x, double y);

void host_release_site_controls(void);

void host_hide_site_controls(void);

void* host_add_link_preview(void* view, void (*dismissed)(void));

void host_show_link_preview(void* ui_view);

void host_link_preview_drew(double left,
                            double top,
                            double width,
                            double height,
                            double radius,
                            double opacity);

void host_release_link_preview(void);

void host_hide_link_preview(void);

void host_add_capture(void* view, void (*dismissed)(void));

void host_show_capture(void* ui_view, double left, double top, double width, double height);

void host_capture_camera(bool camera);

void host_hide_capture(void);

void host_copy_png(const uint8_t* png, size_t size);

bool host_desktop_picture(void* context,
                          void (*png)(void* context, const uint8_t* data, size_t size));

void host_save_png(void* ui_view, const uint8_t* png, size_t size);

void host_share_png(const uint8_t* png,
                    size_t size,
                    void* view,
                    double x,
                    double y,
                    double width,
                    double height,
                    bool messages);

void host_add_toast(void* toast_view);

void host_toast_takes_clicks(bool takes);

void host_set_toast_plate(double x, double y, double width, double height);

void host_show_toast(void* ui_view);

void host_hide_toast(void);

void host_add_foot_bar(void* foot_bar_view);

void host_show_foot_bar(void* ui_view,
                        double left,
                        double right,
                        double bottom,
                        double width,
                        double height);

void host_hide_foot_bar(void);

void host_add_mini_bar(void* mini_bar_view, double margin);

void host_show_mini_bar(void* ui_view, double x, double y, double width, double height);

void host_hide_mini_bar(void);

void host_add_tooltip(void* tooltip_view, double margin, void (*away)(void));

void host_show_tooltip(void* ui_view, int overlay, double left, double top, double fade);

void host_hide_tooltip(double fade);

void host_add_hover_card(void* card_view, double margin, void (*away)(void));

void host_show_hover_card(void* ui_view, double left, double top, double width, double height);

void host_hide_hover_card(void);

void host_watch_memory_pressure(void (*pressed)(void));

void host_add_link_target(void* link_view, double margin, void (*pointer)(double x, double y));

void host_show_link_target(void* ui_view, double left, double top, double fade);

void host_hide_link_target(double fade);

void host_outline_overlay(void* overlay_view, double left, double top, double width, double height,
                          double radius);

bool host_mouse_down(void);

void host_focus(void* view);

int host_ask(const char* message, const char* detail, const char* const* buttons, size_t count,
             bool returns);

void host_show_window_buttons(void* ui_view, bool shown);

void host_set_sidebar_right(void* ui_view, bool right);

bool host_window_buttons(void* ui_view, double centres[3], double* y, double* diameter);

void host_press_window_button(void* ui_view, int button);

bool host_enter_full_screen(void* ui_view);

bool host_window_full_screen(void* ui_view);

bool host_window_on_active_space(void* ui_view);

void host_set_window_on_top(void* ui_view, bool on);

#ifdef _WIN32
void host_start_window_move(void* ui_view);
bool host_window_maximized(void* ui_view);
bool host_window_restored_frame(void* ui_view, double* x, double* y, double* width, double* height);
void host_maximize_window(void* ui_view);
#endif

void host_add_reveal(void* ui_view,
                     void* reveal_view,
                     void (*pointer_moved)(void* ui_view, double x));

void host_show_reveal(void* ui_view, double width);

void host_hide_reveal(void* ui_view);

void host_add_first_run(void* first_run_view);

void host_set_first_run_frame(double width, double height, double radius, uint64_t frame);

bool host_grow_first_run(double reveal);

void host_show_first_run(void);

void host_close_first_run(void);

bool host_close_other_window(void);

void host_detent(void);

bool host_app_active(void);

void host_needs_you_badge(int count);

void host_needs_you_notify(uint64_t id, const char* title, const char* body, const char* tone);
#if defined(__APPLE__)
bool host_preview_task_sound(const char* tone);
#endif
void host_watch_needs_you(void (*clicked)(uint64_t id));

void host_keep_awake(bool on, const char* reason);

void host_watch_control(void (*released)(void));

typedef struct {
  const char* url;
  bool file;
  uint64_t tab;
} host_dragged;

enum { HOST_DRAG_OVER, HOST_DRAG_LEFT, HOST_DRAG_DROP };

void host_take_drops(bool (*dragged)(void* ui_view, int phase, double x, double y,
                                     const host_dragged* items, size_t count));

bool host_trash(const char* path);

bool host_drag_file(const char* path, void (*ended)(bool taken));

enum { HOST_TAB_TAKEN, HOST_TAB_LET_GO, HOST_TAB_CANCELLED };
bool host_drag_tab(void* ui_view, uint64_t tab, double x, double y, double width, double height,
                   double grab_x, double grab_y,
                   void (*ended)(uint64_t tab, int how, bool placed, double x, double y));

void host_file_preview(const char* path, uint64_t id,
                       void (*done)(uint64_t id, const uint8_t* png, size_t size, double width,
                                    double height, bool image));

void* host_video_open(const char* path, int side);

bool host_video_frame(void* video, uint8_t* pixels);

void host_video_close(void* video);

void host_copy(const char* text);
bool host_copy_secret(const char* text, uint32_t seconds);
void host_forget_secret(void);

bool host_key_repeated(void);

size_t host_paste(char* text, size_t capacity);

void host_open_elsewhere(const char* url);

void host_open_full_disk_access(void);

void host_share(void* ui_view,
                double x,
                double y,
                double width,
                double height,
                const char* url,
                const char* title);

void host_share_services(const char* url,
                         void (*each)(void* context, const char* name),
                         void* context);

void host_share_with(const char* url, const char* title, size_t index);

void host_day_starts(double starts[4]);

bool host_keep_keychain_key(void);

enum {
  HOST_KEY_CARRIED = 0,
  HOST_KEY_NONE = 1,
  HOST_KEY_FAILED = 2,
};

int host_carry_keychain_key(const char* from);

bool host_ask_to_try_again(const char* title, const char* message);

bool host_keeps_passkeys(void);

bool host_updates_available(void);

bool host_updated_by_store(void);

bool host_nightly_build(void);

bool host_nightly_feed(void);

void host_follow_nightly(bool nightly);

enum {
  HOST_UPDATE_IDLE = 0,
  HOST_UPDATE_CHECKING = 1,
  HOST_UPDATE_CURRENT = 2,
  HOST_UPDATE_FOUND = 3,
  HOST_UPDATE_DOWNLOADING = 4,
  HOST_UPDATE_READY = 5,
  HOST_UPDATE_FAILED = 6,
  HOST_UPDATE_AVAILABLE = 7,
};

void host_start_updater(void (*restart)(void), void (*changed)(int stage, const char* version));

void host_take_install(bool (*installed)(uint64_t build, uint64_t own));

void host_check_for_updates(void);

void host_check_for_updates_quietly(void);

void host_set_automatic_update_checks(bool on);

void host_install_update(void);

bool host_relaunch_into_update(void);

void host_finish_update(void);

void host_take_update_notes(void (*notes)(const char* url));

bool host_choose(const char* title);

void* host_browser_window(size_t index);

void* host_first_run_window(void);

typedef struct {
  bool (*allowed)(uint64_t event, const char* sender, const char* action);
  size_t (*windows)(uint64_t* windows, size_t capacity);
  uint64_t (*window_space)(uint64_t window);
  uint64_t (*window_tab)(uint64_t window);
  size_t (*window_name)(uint64_t window, char* name, size_t capacity);
  size_t (*spaces)(uint64_t* spaces, size_t capacity);
  size_t (*space_name)(uint64_t space, char* name, size_t capacity);
  size_t (*tabs)(uint64_t window, uint64_t space, uint64_t* tabs, size_t capacity);
  size_t (*tab_title)(uint64_t tab, char* title, size_t capacity);
  size_t (*tab_url)(uint64_t tab, char* url, size_t capacity);
  bool (*focus_space)(uint64_t event, const char* sender, uint64_t window, uint64_t space,
                      char* why, size_t capacity);
  bool (*select_tab)(uint64_t event, const char* sender, uint64_t window, uint64_t tab, char* why,
                     size_t capacity);
  uint64_t (*new_window)(uint64_t event, const char* sender, char* why, size_t capacity);
  uint64_t (*new_tab)(uint64_t event, const char* sender, uint64_t window, uint64_t space,
                      const char* url, char* why, size_t capacity);
} host_scripting;

void host_set_scripting(const host_scripting* scripting);
#ifdef __APPLE__
void host_show_settings(void* ui_view);
void host_raise_window(void* ui_view);
void host_press_page(void* ui_view, double x, double y);
#endif

#ifdef __cplusplus
}
#endif
