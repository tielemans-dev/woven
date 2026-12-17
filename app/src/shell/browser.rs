use std::{collections::HashMap, rc::Rc, sync::Arc, time::Duration};

use gpui::{App, Bounds, Pixels, Point, RenderImage, SharedString, Size, point, px, size};

use crate::theme::Appearance;
use crate::tokens::shell::{WINDOW_BUTTON_SIZE, WINDOW_BUTTON_Y};

use super::live_folders::LiveSource;
use super::{
    Answer, BarSpace, BarTab, DownloadAction, MenuBar, MenuEntry, PageReply, ShownPageDialog,
};

pub trait Browser {
    fn select(&self, tab: u64, cx: &mut App);
    fn close(&self, tab: u64, split: bool, address: &dyn Fn(u64) -> SharedString, cx: &mut App);
    fn close_below(&self, tab: u64, cx: &mut App);
    fn duplicate(&self, tab: u64, cx: &mut App) -> u64;
    fn move_to_space(
        &self,
        tab: u64,
        space: u64,
        address: &dyn Fn(u64) -> SharedString,
        cx: &mut App,
    );
    fn move_folder_to_space(&self, folder: u64, space: u64, cx: &mut App);
    fn warn_moving_profiles(&self, cx: &mut App) -> bool;
    fn set_pinned(&self, tab: u64, pinned: bool, cx: &mut App);
    fn move_to_favorites(&self, tab: u64, index: usize, cx: &mut App);
    fn move_split_to_favorites(&self, tab: u64, index: usize, cx: &mut App);
    fn move_tab(&self, tab: u64, pinned: bool, folder: u64, index: usize, cx: &mut App);
    fn open_at(
        &self,
        urls: &[String],
        pinned: bool,
        folder: u64,
        index: usize,
        cx: &mut App,
    ) -> u64;
    fn open_behind(&self, urls: &[String], pinned: bool, folder: u64, index: usize, cx: &mut App);
    fn create_folder(&self, space: u64, name: &str, folder: u64, index: usize, cx: &mut App)
    -> u64;
    fn create_today_folder(&self, _space: u64, _name: &str, _tabs: &[u64], _cx: &mut App) -> u64 {
        0
    }
    fn rename_folder(&self, folder: u64, name: &str, cx: &mut App);
    fn set_folder_icon(&self, folder: u64, icon: &str, cx: &mut App);
    fn duplicate_folder(&self, folder: u64, cx: &mut App) -> u64;
    fn set_folder_open(&self, folder: u64, open: bool, cx: &mut App);
    fn set_pinned_open(&self, space: u64, open: bool, cx: &mut App);
    fn battery_saver_off_for_now(&self, _cx: &mut App) {}
    fn move_folder(&self, folder: u64, to: u64, index: usize, cx: &mut App);
    fn move_folder_to_today(&self, _folder: u64, _index: usize, _cx: &mut App) {}
    fn delete_folder(&self, folder: u64, cx: &mut App);
    fn create_live_folder(&self, space: u64, source: LiveSource, name: &str, cx: &mut App) -> u64;
    fn end_live_folder(&self, folder: u64, cx: &mut App);
    fn fetch_live_folder(&self, folder: u64, source: LiveSource, refresh: bool, cx: &mut App);
    fn separate(&self, tab: u64, cx: &mut App);
    fn move_in_split(&self, tab: u64, index: usize, cx: &mut App);
    fn set_split_stacked(&self, tab: u64, stacked: bool, cx: &mut App);
    fn set_split_name(&self, tab: u64, name: &str, cx: &mut App);
    fn set_split_icon(&self, tab: u64, icon: &str, cx: &mut App);
    fn set_split_shares(&self, tab: u64, shares: Option<&[f64]>, cx: &mut App);
    fn set_split_expanded(&self, tab: u64, expanded: bool, cx: &mut App);
    fn split_with(&self, tab: u64, with: u64, left: bool, cx: &mut App);
    fn supports_mixed_splits(&self) -> bool {
        false
    }
    fn set_split_layout(&self, _tab: u64, _layout: &str, _cx: &mut App) {}
    fn split_beside(&self, tab: u64, with: u64, before: bool, stacked: bool, cx: &mut App) {
        self.split_with(tab, with, before, cx);
        if stacked {
            self.set_split_stacked(with, true, cx);
        }
    }
    fn open_split_at(&self, url: &str, with: u64, left: bool, stacked: bool, cx: &mut App);
    fn show_drop_targets(&self, shown: bool, cx: &mut App);
    fn pointer(&self, cx: &mut App) -> Option<Point<Pixels>>;
    fn over_page_blends(&self) -> bool;
    fn back_to_pinned_url(&self, tab: u64, cx: &mut App);
    fn follow(&self, _tab: u64, _url: &str, _cx: &mut App) {}
    fn recent_reached(&self) -> bool {
        crate::recent::REACHED
    }
    fn fetch_recent(&self, _tab: u64, _cx: &mut App) {}
    fn set_muted(&self, tab: u64, muted: bool, cx: &mut App);
    fn supports_task_tiles(&self) -> bool {
        false
    }
    fn show_task_tile(
        &self,
        _tab: u64,
        _at: Bounds<Pixels>,
        _radius: f32,
        _window: &gpui::Window,
    ) -> bool {
        false
    }
    fn end_task_tile(&self, _tab: u64) {}
    fn share_instead(&self, tab: u64, cx: &mut App);
    fn media(&self, tab: u64, action: MediaAction, cx: &mut App);
    fn show_video(&self, tab: u64, frame: Option<Bounds<Pixels>>, corner_radius: f32, cx: &mut App);
    fn set_volume(&self, tab: u64, volume: f32, cx: &mut App);
    fn cast(&self, tab: u64, cx: &mut App);
    fn cast_close(&self, cx: &mut App);
    fn cast_to(&self, tab: u64, id: SharedString, cx: &mut App);
    fn choose_device(&self, tab: u64, id: SharedString, cx: &mut App);
    fn cancel_chooser(&self, tab: u64, cx: &mut App);
    fn scan_devices(&self, tab: u64, cx: &mut App);
    fn device_settings(&self, tab: u64, cx: &mut App);
    fn pair(&self, tab: u64, pin: Option<SharedString>, cx: &mut App);
    fn cancel_pair(&self, tab: u64, cx: &mut App);
    fn clear(&self, cx: &mut App) -> u64;
    fn undo_clear(&self, clear: u64, cx: &mut App) -> usize;
    fn undo_delete_space(&self, space: u64, cx: &mut App) -> bool;
    fn reopen_closed_tab(&self, cx: &mut App);
    fn reopens_closed(&self) -> bool;
    fn open_preview(
        &self,
        over: u64,
        url: SharedString,
        link: Point<Pixels>,
        page: (Bounds<Pixels>, f32),
        cx: &mut App,
    );
    fn open_archived_preview(
        &self,
        over: u64,
        archived: u64,
        url: SharedString,
        link: Point<Pixels>,
        page: (Bounds<Pixels>, f32),
        cx: &mut App,
    );
    fn link_previews(&self) -> bool;
    fn preview_page_moved(&self, _page: (Bounds<Pixels>, f32), _: &mut App) {}
    fn close_preview(&self, over: u64, cx: &mut App) -> bool;
    fn reopen_tab(&self, closed: u64, cx: &mut App) -> u64;
    fn pinned_url(&self, tab: u64) -> String;
    fn set_pinned_url(&self, tab: u64, url: &str, cx: &mut App);
    fn typed_url(&self, text: &str) -> Option<String>;
    fn tab_name(&self, tab: u64) -> String;
    fn undo_archive_remove(&self, removal: u64, cx: &mut App) -> usize;
    fn undo_remove_suggestion(&self, removal: u64, cx: &mut App) -> bool;
    fn redo_remove_suggestion(&self, removal: u64, cx: &mut App) -> bool;
    fn restore_archived(&self, archived: u64, cx: &mut App);
    fn remove_archived(&self, archived: u64, cx: &mut App) -> u64;
    fn clear_profile_archive(&self, profile: u64, cx: &mut App) -> Option<u64>;
    fn list_history(
        &self,
        _profile: u64,
        _request: u64,
        _before: i64,
        _text: &str,
        _max: usize,
        _cx: &mut App,
    ) -> bool {
        false
    }
    fn remove_history(
        &self,
        _profile: u64,
        _url: &str,
        _begin: i64,
        _end: i64,
        _cx: &mut App,
    ) -> u64 {
        0
    }
    fn clear_history(&self, _profile: u64, _begin: i64, _end: i64, _cx: &mut App) -> u64 {
        0
    }
    fn act_on_download(&self, download: u64, action: DownloadAction, cx: &mut App);
    fn clear_downloads(&self, private: Option<u64>, cx: &mut App);
    fn download_icon(&self, download: u64, cx: &mut App);
    fn file_preview(&self, download: u64, path: &str, cx: &mut App);
    fn open_video(&self, id: u64, path: &str, side: u32, cx: &mut App) -> bool;
    fn video_frame(&self, id: u64, cx: &mut App) -> Option<Arc<RenderImage>>;
    fn close_video(&self, id: u64, cx: &mut App);
    fn list_captures(&self, cx: &mut App);
    fn trash(&self, path: &str, cx: &mut App) -> bool;
    fn drag_file(&self, path: &str, cx: &mut App) -> bool;
    fn page_favicon(&self, url: &str, cx: &mut App);
    fn url_site(&self, url: &str) -> Option<String>;
    fn day_starts(&self) -> [f64; 4];
    fn last_seen(&self, _tab: u64) -> f64 {
        0.
    }
    fn go_back(&self, tab: u64, cx: &mut App);
    fn go_forward(&self, tab: u64, cx: &mut App);
    fn tab_history(&self, tab: u64, forward: bool, cx: &mut App);
    fn go_to_history(&self, tab: u64, offset: i32, cx: &mut App);
    fn open_history(&self, tab: u64, offset: i32, cx: &mut App);
    fn reload(&self, tab: u64, bypass_cache: bool, cx: &mut App);
    fn clear_site(&self, tab: u64, cookies: bool, cx: &mut App);
    fn clear_site_data(&self, tab: u64, cx: &mut App);
    fn set_developer_mode(&self, tab: u64, on: bool, cx: &mut App);
    fn answer_permission(&self, tab: u64, answer: Answer, cx: &mut App);
    fn show_page_dialog(&self, shown: Option<ShownPageDialog>, cx: &mut App);
    fn answer_page_dialog(&self, tab: u64, id: u64, reply: PageReply, cx: &mut App);
    fn show_offer(&self, _tab: u64) {}
    fn translation_target(&self) -> Option<SharedString> {
        None
    }
    fn reads_language(&self, _language: &str) -> bool {
        false
    }
    fn language_name(&self, language: &str) -> SharedString {
        SharedString::from(language.to_owned())
    }
    fn keep_always_translated(&self, _languages: &[SharedString], _cx: &mut App) {}
    fn translate(&self, _tab: u64, _from: &str, _to: &str, _cx: &mut App) {}
    fn use_original(&self, _tab: u64, _cx: &mut App) {}
    fn translation_settings(&self, _cx: &mut App) {}
    fn stop(&self, tab: u64, cx: &mut App);
    fn zoom(&self, tab: u64, step: i32, cx: &mut App);
    fn view_source(&self, tab: u64, cx: &mut App);
    fn save_page(&self, tab: u64, cx: &mut App);
    fn save_markdown(&self, name: &str, markdown: String, links: usize, cx: &mut App);
    fn print(&self, tab: u64, cx: &mut App);
    fn devtools(&self, tab: u64, what: i32, cx: &mut App);
    fn task_manager(&self, cx: &mut App);
    fn start_trace(&self) -> bool;
    fn stop_trace(&self);
    fn trace_note(&self, stop: Option<Rc<dyn Fn(&mut App)>>, cx: &mut App);
    fn set_menus(&self, bar: &MenuBar, cx: &mut App);
    fn set_window_title(&self, title: &str, cx: &mut App);
    fn run_extension(&self, id: &str, anchor: Bounds<Pixels>, cx: &mut App) -> bool;
    fn run_extension_command(&self, id: &str, name: &str, cx: &mut App) -> bool;
    fn set_extension_pinned(&self, profile: u64, id: &str, pinned: bool, cx: &mut App);
    fn remove_extension(&self, profile: u64, id: &str, cx: &mut App) -> bool;
    fn turn_on_extension(&self, profile: u64, id: &str, cx: &mut App) -> bool;
    fn extension_crash_told(&self, profile: u64, id: &str, cx: &mut App);
    fn open_extension_options(&self, url: &str, cx: &mut App);
    fn manage_extensions(&self, id: Option<&str>, cx: &mut App);
    fn add_extension(&self, cx: &mut App);
    fn lay_out_side_panel(&self, frame: Bounds<Pixels>, cx: &mut App);
    fn close_side_panel(&self, cx: &mut App);
    fn has_side_panel(&self, id: &str) -> bool;
    fn toggle_side_panel(&self, id: &str, cx: &mut App);
    fn set_side_panel_width(&self, width: f32, cx: &mut App);
    fn view_history(&self, cx: &mut App);
    fn open_page(&self, url: &str, cx: &mut App);
    fn new_note(&self, space: u64, beside: Option<u64>, cx: &mut App);
    fn new_board(
        &self,
        space: u64,
        id: String,
        capture: Option<Vec<u8>>,
        opened: Box<dyn FnOnce(u64, &mut App)>,
        cx: &mut App,
    );
    fn site_search_settings(&self, cx: &mut App);
    fn clear_browsing_data(&self, cx: &mut App);
    fn profile_folder(&self, _profile: u64) -> Option<std::path::PathBuf> {
        None
    }
    fn agent_history(&self, _profile: u64) -> String {
        String::new()
    }
    fn set_agent_history(&self, _profile: u64, _text: &str) {}
    fn remove_kept_threads(&self, _profile: u64, _cx: &mut App) {}
    fn load_boosts(&self, profile: u64, cx: &mut App) {
        if let Some(folder) = self.profile_folder(profile) {
            let changes = crate::boosts::with(|boosts| boosts.load(profile, folder));
            self.show_boosts(changes, cx);
        }
    }
    fn show_boosts(&self, _changes: Vec<crate::boosts::Change>, _cx: &mut App) {}
    fn zap(&self, _tab: u64, _on: bool, _cx: &mut App) {}
    fn arrange(
        &self,
        _tab: u64,
        _look: Option<&crate::boosts::arrange::Look>,
        _cx: &mut App,
    ) -> bool {
        false
    }
    fn arrange_do(&self, _tab: u64, _ask: crate::boosts::arrange::Ask, _cx: &mut App) {}
    fn show_mini_bar(
        &self,
        _shown: Option<(crate::mini_bar::Shown, crate::mini_bar::OnPress)>,
        _cx: &mut App,
    ) {
    }
    fn show_foot_bar(
        &self,
        _bar: Option<(Bounds<Pixels>, Size<Pixels>, crate::foot_bar::Bar)>,
        _cx: &mut App,
    ) {
    }
    fn set_arrangement(&self, _profile: u64, _site: &str, _bytes: &str) -> crate::boosts::Arranged {
        crate::boosts::Arranged::New
    }
    fn keep_arrangement(&self, _profile: u64, _site: &str, _bytes: &str) -> bool {
        false
    }
    fn edit_file(&self, _path: &std::path::Path, _cx: &mut App) {}
    fn show_file(&self, _path: &std::path::Path, _cx: &mut App) {}
    fn agent_answers(&self, _key: &str, _cx: &App) -> Vec<(String, bool)> {
        Vec::new()
    }
    fn revoke_agent_answer(&self, _key: &str, _site: &str, _cx: &mut App) {}
    fn tabs_to_hand(
        &self,
        _agent: Option<&str>,
        _space_in_view: u64,
        _tabs: &[u64],
        _cx: &App,
    ) -> Vec<u64> {
        Vec::new()
    }
    fn close_other_window(&self, cx: &mut App) -> bool;
    fn show_space(&self, space: u64, cx: &mut App);
    fn space_tab(&self, space: u64) -> u64;
    fn space_agent(&self, _space: u64) -> SharedString {
        SharedString::default()
    }
    fn create_space(&self, name: &str, profile: u64, after: u64, cx: &mut App) -> u64;
    fn rename_space(&self, space: u64, name: &str, cx: &mut App);
    fn rename_tab(&self, tab: u64, name: &str, cx: &mut App);
    fn set_icon(&self, tab: u64, icon: &str, cx: &mut App);
    fn delete_space(&self, space: u64, cx: &mut App) -> bool;
    fn move_space(&self, _space: u64, _after: u64, _cx: &mut App) {}
    fn restore_sidebar(&self, time: u64, cx: &mut App);
    fn set_space_color(&self, space: u64, color: Option<u32>, cx: &mut App);
    fn set_space_icon(&self, space: u64, icon: &str, cx: &mut App);
    fn set_space_theme(&self, space: u64, theme: &str, cx: &mut App);
    fn set_space_profile(&self, space: u64, profile: u64, cx: &mut App) -> bool;
    fn create_profile(&self, name: &str, cx: &mut App) -> u64;
    fn rename_profile(&self, profile: u64, name: &str, cx: &mut App);
    fn import_host(&self) -> Rc<dyn crate::import::Host>;
    fn account_host(&self) -> Option<Rc<dyn crate::account::Host>> {
        None
    }
    fn delete_profile(&self, profile: u64, cx: &mut App);
    fn secure_connections(&self, profile: u64) -> Option<bool>;
    fn set_secure_connections(&self, profile: u64, on: bool, cx: &mut App) -> bool;
    fn favorites_scope(&self, cx: &mut App) -> super::FavoritesScope;
    fn keeps_passkeys(&self) -> bool;
    fn context_menu(
        &self,
        items: Vec<MenuEntry>,
        position: Point<Pixels>,
        in_reveal: bool,
        look: crate::menu::Look,
        chosen: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    );
    fn close_page_menu(&self, tab: u64, command: Option<i32>, cx: &mut App);
    fn confirm(
        &self,
        message: String,
        detail: String,
        action: &'static str,
        confirmed: Box<dyn FnOnce(&mut App)>,
        cx: &mut App,
    );
    fn tell(
        &self,
        question: crate::dialog::Question,
        confirmed: Box<dyn FnOnce(Vec<String>, &mut App)>,
        cx: &mut App,
    ) -> bool;
    fn focus_ui(&self, cx: &mut App);
    fn hold_keyboard_for_page(&self, cx: &mut App) {
        self.focus_ui(cx)
    }
    fn focus_page(&self, cx: &mut App);
    fn focus_selected_page(&self, _tab: u64, cx: &mut App) {
        self.focus_page(cx);
    }
    fn focus_page_end(&self, last: bool, cx: &mut App);
    fn lay_out_page(&self, frame: Bounds<Pixels>, radius: f32, cx: &mut App);
    fn lay_out_page_input(
        &self,
        _pages: &[Bounds<Pixels>],
        _viewport: Size<Pixels>,
        _cx: &mut App,
    ) {
    }
    fn set_agent_page_size(&self, size: Size<Pixels>, cx: &mut App);
    fn set_focus_color(&self, color: u32, cx: &mut App);
    fn set_page_color(&self, color: u32, cx: &mut App);
    fn set_window_light(&self, light: bool, cx: &mut App);
    fn set_appearance(&self, appearance: Appearance, cx: &mut App);
    fn keep_lone_header(&self, kept: bool, cx: &mut App);
    fn page_moving(&self, moving: bool, cx: &mut App);
    fn set_page_scale(&self, scale: f32, cx: &mut App);
    fn set_pane_corner(&self, left: f32, right: f32, top: f32, cx: &mut App);
    fn show_window_buttons(&self, shown: bool, cx: &mut App);
    fn set_sidebar_right(&self, _right: bool, _cx: &mut App) {}
    fn keep_sidebar_right(&self, right: bool, cx: &mut App) {
        cx.set_global(super::SidebarRight(right));
        cx.refresh_windows();
    }
    fn little_drawn(&self, cx: &mut App);
    fn toggle_full_screen(&self, _cx: &mut App) {}
    fn press_window_button(&self, button: WindowButton, cx: &mut App);
    fn set_on_top(&self, on: bool, cx: &mut App);
    fn can_stay_on_top(&self) -> bool {
        true
    }
    fn window_button_geometry(&self, _cx: &mut App) -> Option<WindowButtonGeometry> {
        None
    }
    fn start_window_move(&self, cx: &mut App);
    fn start_window_resize(&self, right: bool, cx: &mut App);
    fn window_maximized(&self) -> bool;
    fn window_tiled(&self) -> bool {
        false
    }
    fn window_full_screen(&self) -> bool;
    fn window_translucent(&self) -> bool {
        false
    }
    fn show_reveal(&self, width: f32, cx: &mut App);
    fn saved_sidebar_width(&self) -> Option<f32>;
    fn kept(&self) -> String {
        String::new()
    }
    fn keep(&self, _text: &str) {}
    fn node_key(&self, _id: u64) -> Option<String> {
        None
    }
    fn key_node(&self, _key: &str) -> Option<u64> {
        None
    }
    fn set_sidebar_width(&self, width: f32, cx: &mut App);
    fn hide_reveal(&self, cx: &mut App);
    fn option_reveals_sidebar(&self) -> bool;
    fn detent(&self, cx: &mut App);
    fn watch_control(&self, cx: &mut App);
    fn copy(&self, text: &str, cx: &mut App);
    fn pasted(&self, cx: &mut App, done: crate::clipboard::Done);
    fn elsewhere(&self) -> Option<super::drm_note::Elsewhere> {
        super::drm_note::Elsewhere::on(self.os(), || self.is_default_browser())
    }
    fn open_elsewhere(&self, _url: &str, _cx: &mut App) {}
    fn can_use_system_engine(&self) -> bool {
        false
    }
    fn use_system_engine(&self, _tab: u64, _cx: &mut App) {}
    fn leave_system_engine(&self, _tab: u64, _cx: &mut App) {}
    fn widevine(&self) -> crate::widevine::Widevine {
        crate::widevine::Widevine::None
    }
    fn download_widevine(&self, _cx: &mut App) {}
    fn restart(&self, _cx: &mut App) {}
    fn safe_start(&self) -> bool {
        false
    }
    fn ad_blocking(&self) -> bool {
        false
    }
    fn picks_ad_filters(&self) -> bool {
        false
    }
    fn add_ad_filter(&self, _profile: u64, _site: &str, _selector: &str, _cx: &mut App) {}
    fn playready_needs(&self) -> super::PlayReady {
        super::PlayReady::None
    }
    fn share_services(&self, url: &str) -> Vec<SharedString>;
    fn share(&self, url: &str, title: &str, service: usize, cx: &mut App);
    fn has_share_sheet(&self) -> bool {
        false
    }
    fn show_share_sheet(
        &self,
        _tab: u64,
        _url: &str,
        _title: &str,
        _at: Point<Pixels>,
        _cx: &mut App,
    ) {
    }
    fn toast_share(
        &self,
        text: &str,
        _share: Rc<dyn Fn(Point<Pixels>, &mut App)>,
        time: Duration,
        cx: &mut App,
    ) {
        self.toast(text, None, time, cx);
    }
    fn share_from_toast(&self, _url: &str, _title: &str, _at: Point<Pixels>, _cx: &mut App) {}
    fn close_media_note(&self, _tab: u64, _cx: &mut App) {}
    fn toast(&self, text: &str, key: Option<(&str, &str)>, time: Duration, cx: &mut App);
    fn toast_undo(&self, text: &str, undo: Rc<dyn Fn(&mut App)>, time: Duration, cx: &mut App);
    fn in_front(&self) -> bool;
    fn toast_button(
        &self,
        text: &str,
        button: (&'static str, &'static str),
        run: Rc<dyn Fn(&mut App)>,
        time: Duration,
        cx: &mut App,
    );
    fn hide_undo_toast(&self, cx: &mut App);
    fn undo_toast_showing(&self, cx: &App) -> bool;
    fn set_edit_titles(&self, undo: Option<&str>, redo: Option<&str>, cx: &mut App);
    fn full_screen_note(&self, shown: bool, cx: &mut App);
    fn enter_full_screen(&self, cx: &mut App) -> bool;
    fn full_screen_now(&self) -> bool {
        self.window_full_screen()
    }
    fn on_active_space(&self) -> bool {
        true
    }
    fn hang_note(&self, tab: u64, shown: bool, cx: &mut App);
    fn tooltip(&self, tip: Option<(crate::tooltip::Tip, crate::tooltip::Anchor)>, cx: &mut App);
    fn tab_switcher(&self, ask: crate::tab_switcher::Ask, cx: &mut App);
    fn broom(&self) -> Option<super::Broom> {
        None
    }
    fn start_broom(&self, _cx: &mut App) {}
    fn make_today_folders(
        &self,
        _space: u64,
        _new: &[(String, Vec<u64>)],
        _joins: &[(u64, Vec<u64>)],
        _cx: &mut App,
    ) -> Option<Vec<u64>> {
        None
    }
    fn unsort_today(
        &self,
        _space: u64,
        _made: &[u64],
        _joined: &[u64],
        _rows: &[u64],
        _cx: &mut App,
    ) {
    }
    fn link_cards(&self) -> bool {
        false
    }
    fn link_card(&self, _tab: u64) -> u64 {
        0
    }
    fn link_target(
        &self,
        plate: Option<(
            crate::link_target::Plate,
            Bounds<Pixels>,
            crate::link_target::Side,
        )>,
        cx: &mut App,
    );
    fn command_bar(
        &self,
        editing: Option<(u64, SharedString)>,
        shown: Vec<SharedString>,
        tabs: Vec<BarTab>,
        field: Option<Bounds<Pixels>>,
        cx: &mut App,
    );
    fn home_address(&self, cx: &mut App) {
        self.command_bar(None, Vec::new(), Vec::new(), None, cx);
    }
    fn command_bar_in(
        &self,
        editing: Option<(u64, SharedString)>,
        shown: Vec<SharedString>,
        tabs: Vec<BarTab>,
        bar: Bounds<Pixels>,
        cx: &mut App,
    ) {
        _ = (editing, shown, tabs, bar, cx);
    }
    fn spaces_menu(&self, spaces: Vec<BarSpace>, bar: Bounds<Pixels>, cx: &mut App) {
        _ = (spaces, bar, cx);
    }
    fn search_tabs(&self, tabs: Vec<BarTab>, cx: &mut App) {
        _ = (tabs, cx);
    }
    fn command_bar_open(&self, cx: &App) -> bool {
        _ = cx;
        false
    }
    fn when_bar_drawn(&self, then: Box<dyn FnOnce(&mut App)>, cx: &mut App) -> bool {
        _ = (then, cx);
        false
    }
    fn shown_now(&self) -> u64 {
        0
    }
    fn files_available(&self, _: &App) -> bool {
        false
    }
    fn field_window_typing(&self, cx: &mut App) -> bool;
    fn page_has_keyboard(&self, cx: &App) -> Option<bool>;
    fn app_active(&self) -> bool {
        false
    }
    fn command_bar_follows(&self, tabs: Vec<BarTab>, open_tabs: Vec<BarTab>, cx: &mut App) -> bool {
        _ = (tabs, open_tabs, cx);
        false
    }
    fn command_bar_tab_shown(&self, tab: u64, cx: &mut App) -> bool {
        _ = (tab, cx);
        false
    }
    fn compose_task(&self, _composer: gpui::Entity<super::ask::Composer>, cx: &mut App) {
        self.ask_field(cx);
    }
    fn close_composer(&self, _focus_page: bool, _cx: &mut App) {}
    fn float_mini(&self, _window: &gpui::Window) {}
    fn task_details(&self, _agent: String, _cx: &mut App) {}
    fn task_log(&self, _agent: String, _cx: &mut App) {}
    fn ask_field(&self, cx: &mut App) {
        _ = cx;
    }
    fn toggle_woven_sidebar(&self, cx: &mut App) -> bool {
        _ = cx;
        false
    }
    fn reveal_woven_tab(&self, _tab: u64, _cx: &mut App) {}
    fn woven_active(&self) -> bool {
        false
    }
    fn woven_sidebar_visible(&self, cx: &App) -> bool {
        _ = cx;
        false
    }
    fn open_reader(
        &self,
        _page: super::quick::SelectionPage,
        _translation: Option<super::quick::SelectedTranslation>,
        _cx: &mut App,
    ) {
    }
    fn open_history_panel(&self, _archive: bool, _cx: &mut App) -> bool {
        false
    }
    fn open_downloads(&self, cx: &mut App) -> bool {
        _ = cx;
        false
    }
    fn split_bar(&self, with: u64, pane: Bounds<Pixels>, card: Bounds<Pixels>, cx: &mut App) {
        _ = (with, pane, card, cx);
    }
    fn find(&self, tab: u64, cx: &mut App);
    #[allow(clippy::too_many_arguments)]
    fn site_controls(
        &self,
        tab: u64,
        place: crate::site_controls::Place,
        window: Size<Pixels>,
        favicon: Option<std::sync::Arc<gpui::Image>>,
        extensions: Vec<crate::site_controls::Extension>,
        profiles: Option<crate::site_controls::Profiles>,
        cx: &mut App,
    );
    fn site_controls_extensions(
        &self,
        tab: u64,
        extensions: Vec<crate::site_controls::Extension>,
        cx: &mut App,
    );
    fn selected_text(&self) -> Option<String> {
        None
    }
    fn menu_selection(&self, _tab: u64) -> Option<String> {
        self.selected_text()
    }
    fn recognize_text(&self) -> super::quick::Recognize {
        |_, _| None
    }
    fn lasso(
        &self,
        _tab: u64,
        _frame: Bounds<Pixels>,
        _radius: f32,
        _region: super::quick::Region,
        _look: crate::menu::Look,
        _cx: &mut App,
    ) {
    }
    fn capture(
        &self,
        tab: u64,
        frame: Bounds<Pixels>,
        radius: f32,
        whole: Option<crate::capture::Whole>,
        press: Option<Point<Pixels>>,
        library: bool,
        look: crate::menu::Look,
        cx: &mut App,
    );
    fn capture_portrait(
        &self,
        tab: u64,
        frame: Bounds<Pixels>,
        radius: f32,
        background: crate::capture::portrait::Background,
        cx: &mut App,
    );
    fn desktop_picture_offered(&self) -> bool {
        false
    }
    fn capture_look(&self, _tab: u64, _look: crate::menu::Look, _cx: &mut App) {}
    fn page_picture(&self, tab: u64, request: u64, cx: &mut App);
    fn window(&self) -> u64 {
        0
    }
    fn settings(&self, cx: &mut App);
    fn context_settings(&self, cx: &mut App) {
        self.settings(cx);
    }
    fn vault_settings(&self, cx: &mut App) {
        self.settings(cx);
    }
    fn off_limits(&self, _cx: &mut App) {}
    fn agents_settings(&self, _cx: &mut App) {}
    fn task_defaults(&self, cx: &mut App) {
        self.agents_settings(cx);
    }
    fn shortcuts(&self, cx: &mut App);
    fn about(&self, cx: &mut App);
    fn diagnostics(&self, cx: &mut App);
    fn updates(&self) -> bool {
        false
    }
    fn check_for_updates(&self, _: &mut App) {}
    fn import(&self, cx: &mut App);
    fn passwords(&self, space: u64, cx: &mut App);
    fn show_autofill(&self, tab: u64, logins: bool) -> bool;
    fn task(&self, agent: SharedString, action: crate::agents::task::TaskAction, cx: &mut App);
    fn keeps_picture(&self, _tab: u64, _url: &str, _cx: &App) -> bool {
        false
    }
    fn card_pictured(
        &self,
        _agent: SharedString,
        _tab: u64,
        _picture: Option<Arc<RenderImage>>,
        _cx: &mut App,
    ) {
    }
    fn stop_agent(&self, agent: SharedString, cx: &mut App);
    fn find_next(&self, tab: u64, forward: bool, cx: &mut App);
    fn jump_to_selection(&self, tab: u64, cx: &mut App);
    fn quit(&self, cx: &mut App);
    fn new_window(&self, cx: &mut App);
    fn welcome(&self, _cx: &mut App) {}
    fn is_default_browser(&self) -> bool {
        true
    }
    fn make_default_browser(&self, _cx: &mut App) {}
    fn os(&self) -> crate::default_browser::Os {
        crate::default_browser::Os::current()
    }
    fn search_engines(&self, _space: u64) -> (Vec<(SharedString, SharedString)>, SharedString) {
        Default::default()
    }
    fn set_search_engine(&self, _space: u64, _keyword: &str, _name: &str, _cx: &mut App) {}

    fn crash_reports(&self, _cx: &App) -> Option<bool> {
        None
    }
    fn set_crash_reports(&self, _on: bool, _cx: &mut App) {}
    fn threads(&self, _cx: &App) -> Option<bool> {
        None
    }
    fn set_threads(&self, _on: bool, _cx: &mut App) {}
    fn start_agents(&self, _cx: &mut App) {}
    fn daily_count(&self, _cx: &App) -> Option<bool> {
        None
    }
    fn set_daily_count(&self, _on: bool, _cx: &mut App) {}
    fn setting(&self, _space: u64, _setting: Setting, _cx: &App) -> Option<bool> {
        None
    }
    fn set_setting(&self, _space: u64, _setting: Setting, _on: bool, _cx: &mut App) {}
    fn set_archive_after(&self, _space: u64, _seconds: f64, _cx: &mut App) {}
    fn new_private_window(&self, cx: &mut App);
    fn temporary_sign_in(&self, _tab: u64, _site: String, _cx: &mut App) {}
    fn temporary_session(&self) -> bool {
        false
    }
    fn temporary_input(&self) {}
    fn end_temporary_session(&self, _cx: &mut App) {}
    fn new_blank_window(&self, cx: &mut App);
    fn move_out_of_blank(&self, tab: u64, space: u64, cx: &mut App);
    fn close_window(&self, cx: &mut App);
    fn drag_tab(&self, _tab: u64, _row: Bounds<Pixels>, _grab: Point<f32>, _cx: &mut App) -> bool {
        false
    }
    fn show_in_window(&self, _window: u64, _tab: u64, _cx: &mut App) {}
    fn tab_to_new_window(
        &self,
        _tab: u64,
        _at: Option<Point<f32>>,
        _grab: Point<f32>,
        _cx: &mut App,
    ) {
    }
    fn screen_point(&self, _at: Point<f32>) -> Option<Point<f32>> {
        None
    }
    fn tab_window(&self, _tab: u64) -> u64 {
        0
    }
    fn tab_exists(&self, tab: u64) -> bool;
    fn windows(&self) -> Vec<OpenWindow> {
        Vec::new()
    }
    fn move_tab_to_window(&self, _tab: u64, _window: u64, _cx: &mut App) {}
    fn close_window_by_id(&self, _window: u64, _cx: &mut App) {}
    fn show_window(&self, _window: u64, _cx: &mut App) {}
    fn new_little_window(&self, home: u64, cx: &mut App);
    fn open_tab_in_little(&self, tab: u64, cx: &mut App);
    fn open_in_main_window(&self, tab: u64, space: u64, cx: &mut App);
    fn little_profile(&self, profile: u64, url: &str, cx: &mut App);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OpenWindow {
    pub id: u64,
    pub space: u64,
    pub selected: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WindowButton {
    Close,
    Minimize,
    Zoom,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WindowButtonGeometry {
    pub centres: [f32; 3],
    pub y: f32,
    pub diameter: f32,
}

impl Default for WindowButtonGeometry {
    fn default() -> Self {
        let centres = super::WINDOW_BUTTONS.map(|(x, _)| x);
        Self {
            centres,
            y: WINDOW_BUTTON_Y,
            diameter: WINDOW_BUTTON_SIZE,
        }
    }
}

impl WindowButtonGeometry {
    pub fn frames(&self) -> [Bounds<Pixels>; 3] {
        let (radius, side) = (self.diameter / 2., px(self.diameter));
        let top = px(self.y - radius);
        let frame = |x: f32| Bounds::new(point(px(x - radius), top), size(side, side));
        self.centres.map(frame)
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Page {
    pub url: SharedString,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub loading: bool,
    pub unloaded: bool,
    pub away_from_pinned_url: bool,
    pub audible: bool,
    pub muted: bool,
    pub volume: Volume,
    pub icon: SharedString,
    pub trouble: Trouble,
    pub system_engine: bool,
    pub camera: bool,
    pub microphone: bool,
    pub sharing: bool,
    pub shared: bool,
    pub share_instead: bool,
    pub media: bool,
    pub media_playing: bool,
    pub media_title: SharedString,
    pub media_artist: SharedString,
    pub media_previous: bool,
    pub media_next: bool,
    pub media_picture_in_picture: bool,
    pub media_video: bool,
    pub developer_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    Play,
    Pause,
    Previous,
    Next,
    PictureInPicture,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume(pub f32);

impl Default for Volume {
    fn default() -> Self {
        Volume(1.)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Setting {
    RestoreWindows,
    AdBlocking,
    SavePasswords,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Trouble {
    #[default]
    Fine,
    Crashed,
    Hung,
    NetworkError(i32),
}

#[derive(Clone, Default)]
pub struct Split {
    pub tabs: Vec<u64>,
    pub stacked: bool,
    pub layout: SharedString,
    pub shares: Vec<f64>,
    pub expanded: u64,
    pub name: SharedString,
    pub icon: SharedString,
}

#[derive(Clone, Default)]
pub struct Folders {
    pub folders: HashMap<u64, (SharedString, bool)>,
    pub parents: HashMap<u64, u64>,
    pub pinned_shut: bool,
    pub icons: HashMap<u64, SharedString>,
    pub live: HashMap<u64, LiveSource>,
}
