use std::ffi::{CStr, CString, c_char, c_void};

use crate::bc;
use crate::import::found::{Address, Page};

pub use bc::bc_arrange_lift as ArrangeLift;
pub use bc::bc_host as Host;
pub use bc::bc_id as Id;
pub use bc::bc_key as Key;
pub use bc::bc_rect as Rect;
pub use bc::bc_sync_activity as SyncActivity;

type CopyText = unsafe extern "C" fn(*mut c_char, usize) -> usize;
type CopyTextOf = unsafe extern "C" fn(Id, *mut c_char, usize) -> usize;
type CopyIds = unsafe extern "C" fn(*mut Id, usize) -> usize;
type CopyIdsOf = unsafe extern "C" fn(Id, *mut Id, usize) -> usize;

fn sized_text(copy: impl Fn(*mut c_char, usize) -> usize) -> String {
    let length = copy(std::ptr::null_mut(), 0);
    let mut text = vec![0u8; length + 1];
    copy(text.as_mut_ptr().cast(), text.len());
    text.truncate(length);
    String::from_utf8_lossy(&text).into_owned()
}

fn text(copy: CopyText) -> String {
    sized_text(|out, capacity| unsafe { copy(out, capacity) })
}

fn text_of(copy: CopyTextOf, id: Id) -> String {
    sized_text(|out, capacity| unsafe { copy(id, out, capacity) })
}

fn ids(copy: CopyIds) -> Vec<Id> {
    let count = unsafe { copy(std::ptr::null_mut(), 0) };
    let mut ids = vec![0; count];
    let count = unsafe { copy(ids.as_mut_ptr(), ids.len()) };
    ids.truncate(count);
    ids
}

fn ids_of(copy: CopyIdsOf, id: Id) -> Vec<Id> {
    let count = unsafe { copy(id, std::ptr::null_mut(), 0) };
    let mut ids = vec![0; count];
    let count = unsafe { copy(id, ids.as_mut_ptr(), ids.len()) };
    ids.truncate(count);
    ids
}

fn nul_ended(bytes: &[u8]) -> String {
    let end = (bytes.iter().position(|&byte| byte == 0)).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn c_text(text: &str) -> Option<CString> {
    CString::new(text).ok()
}

fn c_text_or_blank(text: &str) -> CString {
    c_text(text).unwrap_or_default()
}

pub fn sync_set_server(server: &str) -> bool {
    let server = c_text_or_blank(server);
    unsafe { bc::bc_sync_set_server(server.as_ptr()) }
}

pub fn sync_sign_in() {
    unsafe { bc::bc_sync_sign_in() }
}

pub fn sync_sign_in_google() {
    unsafe { bc::bc_sync_sign_in_google() }
}

pub fn sync_read_google() {
    unsafe { bc::bc_sync_read_google() }
}

pub fn sync_remove_google() {
    unsafe { bc::bc_sync_remove_google() }
}

pub fn sync_cancel() {
    unsafe { bc::bc_sync_cancel() }
}

pub fn sync_sign_out() {
    unsafe { bc::bc_sync_sign_out() }
}

pub fn sync_recovery_words() -> String {
    let mut words = [0u8; 256];
    unsafe { bc::bc_sync_recovery_words(words.as_mut_ptr().cast(), words.len()) };
    nul_ended(&words)
}

pub fn sync_enter_recovery_words(words: &str) -> bool {
    let words = c_text_or_blank(words);
    unsafe { bc::bc_sync_enter_recovery_words(words.as_ptr()) }
}

pub fn sync_start_over() {
    unsafe { bc::bc_sync_start_over() }
}

pub fn sync_request_pairing() {
    unsafe { bc::bc_sync_request_pairing() }
}

pub fn sync_read_devices() {
    unsafe { bc::bc_sync_read_devices() }
}

pub fn sync_remove_device(id: &str) {
    let id = c_text_or_blank(id);
    unsafe { bc::bc_sync_remove_device(id.as_ptr()) }
}

pub fn sync_choose(what: u32, on: bool) {
    unsafe { bc::bc_sync_choose(what as i32, on) }
}

pub fn sync_activity() -> SyncActivity {
    let mut activity = SyncActivity::default();
    unsafe { bc::bc_sync_read_activity(&mut activity) };
    activity
}

pub fn sync_delete_account() {
    unsafe { bc::bc_sync_delete_account() }
}

pub fn profiles() -> Vec<Id> {
    ids(bc::bc_profiles)
}

pub fn profile_name(profile: Id) -> String {
    text_of(bc::bc_profile_name, profile)
}

pub fn profile_search_engines(profile: Id) -> String {
    text_of(bc::bc_profile_search_engines, profile)
}

pub fn profile_search_engine(profile: Id) -> String {
    text_of(bc::bc_profile_search_engine, profile)
}

pub fn profile_set_search_engine(profile: Id, keyword: &str) -> Option<bool> {
    let keyword = c_text(keyword)?;
    Some(unsafe { bc::bc_profile_set_search_engine(profile, keyword.as_ptr()) })
}

pub fn profile_set_download_folder(profile: Id, path: &str) -> Option<bool> {
    let path = c_text(path)?;
    Some(unsafe { bc::bc_profile_set_download_folder(profile, path.as_ptr()) })
}

pub fn profile_offers_to_save(profile: Id, what: u32) -> Option<bool> {
    let mut offers = false;
    let known = unsafe { bc::bc_profile_offers_to_save(profile, what as i32, &mut offers) };
    known.then_some(offers)
}

pub fn profile_set_offers_to_save(profile: Id, what: u32, offer: bool) -> bool {
    unsafe { bc::bc_profile_set_offers_to_save(profile, what as i32, offer) }
}

pub fn spaces() -> Vec<Id> {
    ids(bc::bc_spaces)
}

pub fn space_name(space: Id) -> String {
    text_of(bc::bc_space_name, space)
}

pub fn space_agent(space: Id) -> String {
    text_of(bc::bc_space_agent, space)
}

pub fn space_profile(space: Id) -> Id {
    unsafe { bc::bc_space_profile(space) }
}

pub fn space_color(space: Id) -> Option<u32> {
    let mut color = 0;
    let known = unsafe { bc::bc_space_color(space, &mut color) };
    known.then_some(color)
}

pub fn space_icon(space: Id) -> String {
    text_of(bc::bc_space_icon, space)
}

pub fn space_agent_name(space: Id) -> String {
    text_of(bc::bc_space_agent_name, space)
}

pub fn space_theme(space: Id) -> String {
    text_of(bc::bc_space_theme, space)
}

pub fn space_create(name: &str, after: Id) -> Id {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_space_create(name.as_ptr(), after) }
}

pub fn space_pinned(space: Id) -> Vec<Id> {
    ids_of(bc::bc_space_pinned, space)
}

pub fn space_today(space: Id) -> Vec<Id> {
    ids_of(bc::bc_space_today, space)
}

pub fn space_pinned_open(space: Id) -> bool {
    unsafe { bc::bc_space_pinned_open(space) }
}

pub fn folder(id: Id) -> Option<bool> {
    let mut open = false;
    let known = unsafe { bc::bc_folder(id, &mut open) };
    known.then_some(open)
}

pub fn folder_name(folder: Id) -> String {
    text_of(bc::bc_folder_name, folder)
}

pub fn folder_icon(folder: Id) -> String {
    text_of(bc::bc_folder_icon, folder)
}

pub fn folder_live(folder: Id) -> i32 {
    unsafe { bc::bc_folder_live(folder) }
}

pub fn folder_of(id: Id) -> Id {
    unsafe { bc::bc_folder_of(id) }
}

pub fn favorites() -> Vec<Id> {
    ids(bc::bc_favorites)
}

pub fn favorite_space(tab: Id) -> Id {
    unsafe { bc::bc_favorite_space(tab) }
}

pub fn archive_note() -> bool {
    unsafe { bc::bc_archive_note() }
}

pub fn dismiss_archive_note() {
    unsafe { bc::bc_dismiss_archive_note() }
}

pub fn tab_profile(tab: Id) -> Id {
    unsafe { bc::bc_tab_profile(tab) }
}

pub fn tab_window(tab: Id) -> Id {
    unsafe { bc::bc_tab_window(tab) }
}

pub fn tab_split(tab: Id) -> Vec<Id> {
    let mut split = [0; woven_state::panes::MAX_PANES];
    let count = unsafe { bc::bc_tab_split(tab, split.as_mut_ptr(), split.len()) };
    split[..count.min(split.len())].to_vec()
}

pub fn tab_split_with(tab: Id, with: Id, left: bool) -> bool {
    unsafe { bc::bc_tab_split_with(tab, with, left) }
}

pub fn tab_split_focused(tab: Id) -> Id {
    unsafe { bc::bc_tab_split_focused(tab) }
}

pub fn tab_split_share(tab: Id) -> f64 {
    unsafe { bc::bc_tab_split_share(tab) }
}

pub fn tab_split_stacked(tab: Id) -> bool {
    unsafe { bc::bc_tab_split_stacked(tab) }
}

pub fn tab_split_expanded(tab: Id) -> Id {
    unsafe { bc::bc_tab_split_expanded(tab) }
}

pub fn tab_split_name(tab: Id) -> String {
    text_of(bc::bc_tab_split_name, tab)
}

pub fn tab_split_icon(tab: Id) -> String {
    text_of(bc::bc_tab_split_icon, tab)
}

pub fn tab_background_color(tab: Id) -> Option<u32> {
    let mut color = 0;
    let known = unsafe { bc::bc_tab_background_color(tab, &mut color) };
    known.then_some(color)
}

pub fn tab_forget_page(tab: Id) {
    unsafe { bc::bc_tab_forget_page(tab) }
}

pub fn tab_open_typed(window: Id, url: &str, when_shown: bool, typed: &str) -> Id {
    match (c_text(url), c_text(typed)) {
        (Some(url), Some(typed)) => unsafe {
            bc::bc_tab_open_typed(window, url.as_ptr(), when_shown, typed.as_ptr())
        },
        _ => 0,
    }
}

pub fn tab_set_system_engine(tab: Id, on: bool) -> bool {
    unsafe { bc::bc_tab_set_system_engine(tab, on) }
}

pub fn tab_permission_quiet(tab: Id) -> bool {
    unsafe { bc::bc_tab_permission_quiet(tab) }
}

pub fn tab_answer_dialog(
    tab: Id,
    dialog: Id,
    accept: bool,
    text: &str,
    password: &str,
    checked: bool,
) {
    let text = c_text_or_blank(text);
    let password = c_text_or_blank(password);
    unsafe {
        bc::bc_tab_answer_dialog(
            tab,
            dialog,
            accept,
            text.as_ptr(),
            password.as_ptr(),
            checked,
        )
    }
}

pub fn tab_close_page_menu(tab: Id, command: i32) {
    unsafe { bc::bc_tab_close_page_menu(tab, command) }
}

pub fn window_select(window: Id, tab: Id) {
    unsafe { bc::bc_window_select(window, tab) }
}

pub fn url_for(
    text: &str,
    get: impl Fn(*const c_char, *mut c_char, usize) -> usize,
) -> Option<String> {
    let text = c_text(text)?;
    let mut url = vec![0u8; 2048];
    let length = get(text.as_ptr(), url.as_mut_ptr().cast(), url.len());
    if length >= url.len() {
        url.resize(length + 1, 0);
        get(text.as_ptr(), url.as_mut_ptr().cast(), url.len());
    }
    url.truncate(length);
    (length > 0).then(|| String::from_utf8_lossy(&url).into_owned())
}

pub fn url_site(url: &str) -> Option<String> {
    url_for(url, |url, site, capacity| unsafe {
        bc::bc_url_site(url, site, capacity)
    })
}

pub fn search_url(window: Id, text: &str) -> Option<String> {
    url_for(text, |text, url, capacity| unsafe {
        bc::bc_search_url(window, std::ptr::null(), text, url, capacity)
    })
}

pub fn profile_remove_login(profile: Id, key: &str, username: &str, never: bool) {
    let key = c_text_or_blank(key);
    let username = c_text_or_blank(username);
    unsafe { bc::bc_profile_remove_login(profile, key.as_ptr(), username.as_ptr(), never) }
}

pub fn sync_answer_pairing(id: &str, add: bool) {
    let id = c_text_or_blank(id);
    unsafe { bc::bc_sync_answer_pairing(id.as_ptr(), add) }
}

pub fn system_engine_available() -> bool {
    unsafe { bc::bc_system_engine_available() }
}

pub fn system_engine_sites(profile: Id) -> String {
    text_of(bc::bc_system_engine_sites, profile)
}

pub fn system_engine_use_site(profile: Id, site: &str, on: bool) -> Option<()> {
    let site = c_text(site)?;
    unsafe { bc::bc_system_engine_use_site(profile, site.as_ptr(), on) };
    Some(())
}

pub fn developer_mode_sites(profile: Id) -> String {
    text_of(bc::bc_developer_mode_sites, profile)
}

pub fn developer_mode_turn_off_site(profile: Id, site: &str) -> Option<()> {
    let site = c_text(site)?;
    unsafe { bc::bc_developer_mode_turn_off_site(profile, site.as_ptr()) };
    Some(())
}

pub fn crash_reports_collector() -> String {
    text(bc::bc_crash_reports_collector)
}

pub const SITE_ALLOW: i32 = bc::BC_SITE_ALLOW as i32;
pub const SITE_BLOCK: i32 = bc::BC_SITE_BLOCK as i32;
pub const SITE_ASK: i32 = bc::BC_SITE_ASK as i32;

pub fn quitting() -> bool {
    unsafe { bc::bc_quitting() }
}

pub fn little_windows() -> bool {
    unsafe { bc::bc_little_windows() }
}

pub fn extensions_report() {
    unsafe { bc::bc_extensions_report() }
}

pub fn window_open(bounds: Rect, ui_view: *mut c_void) -> Id {
    unsafe { bc::bc_window_open(bounds, ui_view) }
}

pub fn window_open_private(bounds: Rect, ui_view: *mut c_void, profile: Id) -> Id {
    unsafe { bc::bc_window_open_private(bounds, ui_view, profile) }
}

pub fn window_open_little(bounds: Rect, ui_view: *mut c_void, profile: Id) -> Id {
    unsafe { bc::bc_window_open_little(bounds, ui_view, profile) }
}

pub fn window_open_blank(bounds: Rect, ui_view: *mut c_void, profile: Id) -> Id {
    unsafe { bc::bc_window_open_blank(bounds, ui_view, profile) }
}

pub fn window_open_saved(index: usize, bounds: Rect, ui_view: *mut c_void) -> Id {
    unsafe { bc::bc_window_open_saved(index, bounds, ui_view) }
}

pub fn window_close(window: Id) {
    unsafe { bc::bc_window_close(window) }
}

pub fn window_restore(window: Id) -> bool {
    unsafe { bc::bc_window_restore(window) }
}

pub fn window_space(window: Id) -> Id {
    unsafe { bc::bc_window_space(window) }
}

pub fn window_show_space(window: Id, space: Id) {
    unsafe { bc::bc_window_show_space(window, space) }
}

pub fn window_show_space_empty(window: Id, space: Id) {
    unsafe { bc::bc_window_show_space_empty(window, space) }
}

pub fn window_sidebar_width(window: Id) -> f64 {
    unsafe { bc::bc_window_sidebar_width(window) }
}

pub fn window_set_sidebar_width(window: Id, width: f64) {
    unsafe { bc::bc_window_set_sidebar_width(window, width) }
}

pub fn window_focus_page(window: Id) {
    unsafe { bc::bc_window_focus_page(window) }
}

pub fn window_is_full_screen(window: Id) -> bool {
    unsafe { bc::bc_window_is_full_screen(window) }
}

pub fn window_toggle_full_screen(window: Id) {
    unsafe { bc::bc_window_toggle_full_screen(window) }
}

pub fn window_toggle_maximized(window: Id) {
    unsafe { bc::bc_window_toggle_maximized(window) }
}

pub fn window_wayland_surface(window: Id) -> (*mut c_void, f64, f64) {
    let (mut width, mut height) = (0., 0.);
    let surface = unsafe { bc::bc_window_wayland_surface(window, &mut width, &mut height) };
    (surface, width, height)
}

pub fn saved_window_frames() -> Vec<Rect> {
    let count = unsafe { bc::bc_saved_window_frames(std::ptr::null_mut(), 0) };
    let mut frames = vec![
        Rect {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.
        };
        count
    ];
    let count = unsafe { bc::bc_saved_window_frames(frames.as_mut_ptr(), frames.len()) };
    frames.truncate(count);
    frames
}

pub fn saved_window_maximized(index: usize) -> bool {
    unsafe { bc::bc_saved_window_maximized(index) }
}

pub fn profile_download_folder(profile: Id) -> String {
    text_of(bc::bc_profile_download_folder, profile)
}

pub fn tab_find(tab: Id, text: &str, forward: bool) -> Option<()> {
    let text = c_text(text)?;
    unsafe { bc::bc_tab_find(tab, text.as_ptr(), forward) };
    Some(())
}

pub fn tab_find_open(tab: Id) {
    unsafe { bc::bc_tab_find_open(tab, std::ptr::null_mut(), 0) };
}

pub fn tab_find_close(tab: Id) {
    unsafe { bc::bc_tab_find_close(tab) }
}

pub fn tab_zoom(tab: Id, step: i32) -> i32 {
    unsafe { bc::bc_tab_zoom(tab, step) }
}

pub fn tab_picture_in_picture(tab: Id) {
    unsafe { bc::bc_tab_picture_in_picture(tab) }
}

pub fn tab_set_site_permission(tab: Id, kind: i32, value: i32) {
    unsafe { bc::bc_tab_set_site_permission(tab, kind, value) }
}

pub fn tab_site_controls(tab: Id) {
    unsafe { bc::bc_tab_site_controls(tab) }
}

pub fn site_controls_close() {
    unsafe { bc::bc_site_controls_close() }
}

pub fn tab_pinned_url(tab: Id) -> String {
    text_of(bc::bc_tab_pinned_url, tab)
}

pub fn ad_blocking_off_sites(profile: Id) -> String {
    text_of(bc::bc_ad_blocking_off_sites, profile)
}

pub fn ad_block_filters() -> String {
    text(bc::bc_ad_block_filters)
}

pub fn ad_block_filters_locked() -> bool {
    unsafe { bc::bc_ad_block_filters_locked() }
}

pub fn set_ad_block_filters(filters: &str) {
    let filters = c_text_or_blank(filters);
    unsafe { bc::bc_set_ad_block_filters(filters.as_ptr()) }
}

pub fn ad_block_lists() -> String {
    text(bc::bc_ad_block_lists)
}

pub fn ad_block_lists_locked() -> bool {
    unsafe { bc::bc_ad_block_lists_locked() }
}

pub fn set_ad_block_list(key: &str, on: bool) {
    let key = c_text_or_blank(key);
    unsafe { bc::bc_set_ad_block_list(key.as_ptr(), on) }
}

pub fn ad_blocking_turn_on_site(profile: Id, site: &str) {
    let site = c_text_or_blank(site);
    unsafe { bc::bc_ad_blocking_turn_on_site(profile, site.as_ptr()) }
}

pub fn tab_set_pinned_url(tab: Id, url: &str) {
    let url = c_text_or_blank(url);
    unsafe { bc::bc_tab_set_pinned_url(tab, url.as_ptr()) }
}

pub fn tab_rename(tab: Id, name: &str) {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_tab_rename(tab, name.as_ptr()) }
}

pub fn profile_create(name: &str) -> Id {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_profile_create(name.as_ptr()) }
}

pub fn space_set_icon(space: Id, icon: &str) {
    let icon = c_text_or_blank(icon);
    unsafe { bc::bc_space_set_icon(space, icon.as_ptr()) }
}

pub fn space_set_theme(space: Id, theme: &str) {
    let theme = c_text_or_blank(theme);
    unsafe { bc::bc_space_set_theme(space, theme.as_ptr()) }
}

pub fn space_set_color(space: Id, has_color: bool, color: u32) {
    unsafe { bc::bc_space_set_color(space, has_color, color) }
}

pub fn space_set_profile(space: Id, profile: Id) -> bool {
    unsafe { bc::bc_space_set_profile(space, profile) }
}

pub fn folder_create(space: Id, name: &str, folder: Id, index: usize) -> Id {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_folder_create(space, name.as_ptr(), folder, index) }
}

pub fn tab_move(tab: Id, pinned: bool, folder: Id, index: usize) {
    unsafe { bc::bc_tab_move(tab, pinned, folder, index) }
}

pub fn tab_move_to_favorites(tab: Id, index: usize) {
    unsafe { bc::bc_tab_move_to_favorites(tab, index) }
}

pub fn tab_move_to_space(tab: Id, space: Id) {
    unsafe { bc::bc_tab_move_to_space(tab, space) }
}

pub fn tab_set_split_name(tab: Id, name: &str) -> bool {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_tab_set_split_name(tab, name.as_ptr()) }
}

pub fn tab_set_split_icon(tab: Id, icon: &str) -> bool {
    let icon = c_text_or_blank(icon);
    unsafe { bc::bc_tab_set_split_icon(tab, icon.as_ptr()) }
}

pub fn tab_set_split_stacked(tab: Id, stacked: bool) -> bool {
    unsafe { bc::bc_tab_set_split_stacked(tab, stacked) }
}

fn history_text(pages: &[Page]) -> Vec<(CString, CString, &Page)> {
    pages
        .iter()
        .filter_map(|page| {
            let url = c_text(&page.url)?;
            let title = c_text_or_blank(&page.title);
            Some((url, title, page))
        })
        .collect()
}

pub fn profile_add_history(profile: Id, pages: &[Page]) -> bool {
    let text = history_text(pages);
    let rows: Vec<bc::bc_history_page> = text
        .iter()
        .map(|(url, title, page)| bc::bc_history_page {
            url: url.as_ptr(),
            title: title.as_ptr(),
            last_visit: page.last_visit,
            visits: page.visits.min(i32::MAX as u32) as i32,
            typed: page.typed.min(i32::MAX as u32) as i32,
        })
        .collect();
    unsafe { bc::bc_profile_add_history(profile, rows.as_ptr(), rows.len()) }
}

pub fn profile_add_addresses(profile: Id, addresses: &[Address]) -> bool {
    let values: Vec<Vec<(i32, CString, i32)>> = (addresses.iter())
        .map(|address| {
            (address.fields.iter())
                .filter_map(|field| {
                    let value = c_text(&field.value)?;
                    Some((field.kind, value, field.status))
                })
                .collect()
        })
        .collect();
    let fields: Vec<Vec<bc::bc_address_field>> = (values.iter())
        .map(|address| {
            (address.iter())
                .map(|(kind, value, status)| bc::bc_address_field {
                    type_: *kind,
                    value: value.as_ptr(),
                    status: *status,
                })
                .collect()
        })
        .collect();
    let rows: Vec<bc::bc_address> = (fields.iter())
        .map(|fields| bc::bc_address {
            fields: fields.as_ptr(),
            count: fields.len(),
        })
        .collect();
    unsafe { bc::bc_profile_add_addresses(profile, rows.as_ptr(), rows.len()) }
}

pub fn profile_import_passwords(profile: Id, path: &str) -> Option<bool> {
    let path = c_text(path)?;
    Some(unsafe { bc::bc_profile_import_passwords(profile, path.as_ptr()) })
}

pub fn tab_show_in(tab: Id, view: *mut c_void, frame: Rect, corner_radius: f64) {
    unsafe { bc::bc_tab_show_in(tab, view, frame, corner_radius) }
}

pub fn tab_show_tile(tab: Id, view: *mut c_void, frame: Rect, corner_radius: f64) -> bool {
    !view.is_null() && unsafe { bc::bc_tab_show_tile(tab, view, frame, corner_radius, false) }
}

pub fn tab_end_tile(tab: Id) {
    unsafe { bc::bc_tab_end_tile(tab) }
}

pub fn tab_open_preview(opener: Id, url: &CStr, frame: Rect) -> Id {
    unsafe { bc::bc_tab_open_preview(opener, url.as_ptr(), frame) }
}

pub fn tab_stop(tab: Id) {
    unsafe { bc::bc_tab_stop(tab) }
}

pub fn tab_close(tab: Id, split: bool) {
    unsafe { bc::bc_tab_close(tab, split) }
}

pub fn tab_go_back(tab: Id) {
    unsafe { bc::bc_tab_go_back(tab) }
}

pub fn tab_go_forward(tab: Id) {
    unsafe { bc::bc_tab_go_forward(tab) }
}

pub fn tab_reload(tab: Id, bypass_cache: bool) {
    unsafe { bc::bc_tab_reload(tab, bypass_cache) }
}

pub fn window_keep_preview(window: Id, tab: Id) {
    unsafe { bc::bc_window_keep_preview(window, tab) }
}

pub fn window_keep_archived_preview(window: Id, tab: Id, archived: Id) {
    unsafe { bc::bc_window_keep_archived_preview(window, tab, archived) }
}

pub fn window_take_tab(window: Id, tab: Id) -> Id {
    unsafe { bc::bc_window_take_tab(window, tab) }
}

pub fn window_activate(window: Id) {
    unsafe { bc::bc_window_activate(window) }
}

pub fn window_reopen_tab(window: Id, closed: Id) -> Id {
    unsafe { bc::bc_window_reopen_tab(window, closed) }
}

pub fn tab_reset_site_permissions(tab: Id) {
    unsafe { bc::bc_tab_reset_site_permissions(tab) }
}

pub fn tab_remove_site_device(tab: Id, index: usize) {
    unsafe { bc::bc_tab_remove_site_device(tab, index) }
}

pub fn tab_set_developer_mode(tab: Id, on: bool) {
    unsafe { bc::bc_tab_set_developer_mode(tab, on) }
}

pub fn tab_set_ad_blocking(tab: Id, on: bool) {
    unsafe { bc::bc_tab_set_ad_blocking(tab, on) }
}

pub fn tab_show_certificate(tab: Id) {
    unsafe { bc::bc_tab_show_certificate(tab) }
}

pub fn tab_answer_offer(tab: Id, answer: i32, username: &str) {
    let username = c_text_or_blank(username);
    unsafe { bc::bc_tab_answer_offer(tab, answer, username.as_ptr()) }
}

pub fn answer_crash_report(send: bool) {
    unsafe { bc::bc_answer_crash_report(send) }
}

pub fn tab_link_card(tab: Id) -> u64 {
    unsafe { bc::bc_tab_link_card(tab) }
}

pub fn link_card_picture(card: u64, url: &CStr) {
    unsafe { bc::bc_link_card_picture(card, url.as_ptr()) }
}

pub fn link_card_cancel(card: u64) {
    unsafe { bc::bc_link_card_cancel(card) }
}

fn grown_bytes(mut get: impl FnMut(*mut u8, usize) -> usize) -> Vec<u8> {
    let mut capacity = 0;
    loop {
        let mut bytes = vec![0u8; capacity];
        let length = get(bytes.as_mut_ptr(), bytes.len());
        if length < capacity {
            bytes.truncate(length);
            return bytes;
        }
        capacity = length + 1;
    }
}

fn path_texts(paths: &[std::path::PathBuf]) -> Option<Vec<CString>> {
    (paths.iter())
        .map(|path| CString::new(path.to_str()?).ok())
        .collect()
}

pub fn windows() -> Vec<Id> {
    ids(bc::bc_windows)
}

pub fn window_selected(window: Id) -> Id {
    unsafe { bc::bc_window_selected(window) }
}

pub fn quit() {
    unsafe { bc::bc_quit() }
}

pub fn restart() {
    unsafe { bc::bc_restart() }
}

pub fn hold_keys(in_core: bool) {
    unsafe { bc::bc_hold_keys(in_core) }
}

unsafe extern "C" fn held_keys_trampoline<F: FnMut(&[Key])>(
    context: *mut c_void,
    keys: *const Key,
    count: usize,
) {
    let take = unsafe { &mut *context.cast::<F>() };
    match count {
        0 => take(&[]),
        _ => take(unsafe { std::slice::from_raw_parts(keys, count) }),
    }
}

pub fn give_held_keys<F: FnMut(&[Key])>(mut take: F) {
    unsafe { bc::bc_give_held_keys(Some(held_keys_trampoline::<F>), (&raw mut take).cast()) }
}

pub fn drop_held_keys() {
    unsafe { bc::bc_give_held_keys(None, std::ptr::null_mut()) }
}

pub fn window_ui_takes_keyboard(window: Id) {
    unsafe { bc::bc_window_ui_takes_keyboard(window) }
}

pub fn window_ui_holds_keyboard(window: Id) {
    unsafe { bc::bc_window_ui_holds_keyboard(window) }
}

pub fn window_keyboard_is_ui(window: Id) -> bool {
    unsafe { bc::bc_window_keyboard_is_ui(window) }
}

pub fn window_ui_text_input(window: Id, focused: bool, x: f64, y: f64, height: f64) {
    unsafe { bc::bc_window_ui_text_input(window, focused, x, y, height) }
}

pub fn app_window_text_input(surface: *mut c_void, focused: bool, x: f64, y: f64, height: f64) {
    unsafe { bc::bc_app_window_text_input(surface, focused, x, y, height) }
}

pub fn app_window_text_input_end(surface: *mut c_void) {
    unsafe { bc::bc_app_window_text_input_end(surface) }
}

pub fn wayland_display(dispatched: extern "C" fn()) -> *mut c_void {
    let dispatched: unsafe extern "C" fn() = dispatched;
    unsafe { bc::bc_wayland_display(Some(dispatched)) }
}

pub fn display_scale() -> f64 {
    unsafe { bc::bc_display_scale() }
}

pub fn answer_clipboard_requests() {
    unsafe { bc::bc_answer_clipboard_requests() }
}

pub fn main(args: &[CString], host: &Host) -> i32 {
    let mut argv: Vec<*const c_char> = args.iter().map(|arg| arg.as_ptr()).collect();
    unsafe { bc::bc_main(argv.len() as i32, argv.as_mut_ptr(), host) }
}

pub fn window_set_page_frame(window: Id, frame: Rect, corner_radius: f64) {
    unsafe { bc::bc_window_set_page_frame(window, frame, corner_radius) }
}

pub fn window_set_side_panel_frame(window: Id, frame: Rect) {
    unsafe { bc::bc_window_set_side_panel_frame(window, frame) }
}

pub fn window_answer_downloads(window: Id, cancel: bool) {
    unsafe { bc::bc_window_answer_downloads(window, cancel) }
}

pub fn extension_answer(question: Id, accept: bool) {
    unsafe { bc::bc_extension_answer(question, accept) }
}

pub fn tab_recent_fetch(tab: Id) {
    unsafe { bc::bc_tab_recent_fetch(tab) }
}

pub fn tab_element_at(tab: Id, x: f64, y: f64) {
    unsafe { bc::bc_tab_element_at(tab, x, y) }
}

pub fn tab_capture(tab: Id, request: u64, full_page: bool, rect: Rect) {
    unsafe { bc::bc_tab_capture(tab, request, full_page, rect) }
}

pub fn tab_capture_end(tab: Id) {
    unsafe { bc::bc_tab_capture_end(tab) }
}

pub fn board_add_capture(profile: Id, id: &str, png: &[u8]) -> bool {
    let Some(id) = c_text(id) else {
        return false;
    };
    unsafe { bc::bc_board_add_capture(profile, id.as_ptr(), png.as_ptr(), png.len()) }
}

pub fn tab_translate_read(tab: Id, request: u64) {
    unsafe { bc::bc_tab_translate_read(tab, request) }
}

pub fn tab_translate_revert(tab: Id) {
    unsafe { bc::bc_tab_translate_revert(tab) }
}

pub fn tab_translate_show(tab: Id, request: u64, texts: &str) {
    let texts = c_text_or_blank(texts);
    unsafe { bc::bc_tab_translate_show(tab, request, texts.as_ptr()) }
}

pub fn profile_set_boost(profile: Id, site: &str, css: &str) -> Option<()> {
    let (site, css) = (c_text(site)?, c_text(css)?);
    unsafe { bc::bc_profile_set_boost(profile, site.as_ptr(), css.as_ptr()) };
    Some(())
}

pub fn profile_set_arrangement(profile: Id, site: &str, bytes: &str) -> Option<i32> {
    let site = c_text(site)?;
    Some(match bytes.is_empty() {
        true => unsafe {
            bc::bc_profile_set_arrangement(profile, site.as_ptr(), std::ptr::null(), 0)
        },
        false => unsafe {
            let bytes_ptr = bytes.as_ptr().cast::<c_char>();
            bc::bc_profile_set_arrangement(profile, site.as_ptr(), bytes_ptr, bytes.len())
        },
    })
}

pub fn profile_turn_on_arrangement(profile: Id, site: &str, bytes: &str) -> Option<bool> {
    let site = c_text(site)?;
    let bytes_ptr = bytes.as_ptr().cast::<c_char>();
    Some(unsafe {
        bc::bc_profile_turn_on_arrangement(profile, site.as_ptr(), bytes_ptr, bytes.len())
    })
}

pub fn arrange_set_lift(lift: &ArrangeLift) {
    unsafe { bc::bc_arrange_set_lift(lift) }
}

pub fn window_suggest(window: Id, site: Option<&str>, text: &str, complete: bool) -> Option<()> {
    let site = site.map(CString::new).transpose().ok()?;
    let site = site.as_ref().map_or(std::ptr::null(), |site| site.as_ptr());
    let text = c_text(text)?;
    unsafe { bc::bc_window_suggest(window, site, text.as_ptr(), complete) };
    Some(())
}

pub fn typed_url(window: Id, text: &str) -> Option<String> {
    url_for(text, |text, url, capacity| unsafe {
        bc::bc_typed_url(window, text, url, capacity)
    })
}

pub fn search_url_for_site(window: Id, site: Option<&str>, text: &str) -> Option<String> {
    let site = site.map(CString::new).transpose().ok()?;
    let site = site.as_ref().map_or(std::ptr::null(), |site| site.as_ptr());
    url_for(text, |text, url, capacity| unsafe {
        bc::bc_search_url(window, site, text, url, capacity)
    })
}

pub fn tab_navigate_typed(tab: Id, url: &str, typed: &str) -> Option<()> {
    let (url, typed) = (c_text(url)?, c_text(typed)?);
    unsafe { bc::bc_tab_navigate_typed(tab, url.as_ptr(), typed.as_ptr()) };
    Some(())
}

pub fn send_daily_count(
    version: &str,
    channel: &str,
    first: bool,
    weekly: bool,
    monthly: bool,
    sent: unsafe extern "C" fn(*mut c_void, bool),
) {
    let version = c_text_or_blank(version);
    let channel = c_text_or_blank(channel);
    unsafe {
        bc::bc_send_daily_count(
            version.as_ptr(),
            channel.as_ptr(),
            first,
            weekly,
            monthly,
            Some(sent),
            std::ptr::null_mut(),
        )
    }
}

pub fn tab_has_pinned_url(tab: Id) -> bool {
    unsafe { bc::bc_tab_pinned_url(tab, std::ptr::null_mut(), 0) > 0 }
}

pub fn tab_set_pinned(tab: Id, pinned: bool) {
    unsafe { bc::bc_tab_set_pinned(tab, pinned) }
}

pub fn tab_set_muted(tab: Id, muted: bool) {
    unsafe { bc::bc_tab_set_muted(tab, muted) }
}

pub fn tab_separate(tab: Id) {
    unsafe { bc::bc_tab_separate(tab) }
}

pub fn tab_keep_nothing(tab: Id) {
    unsafe { bc::bc_tab_keep_nothing(tab) }
}

pub fn tab_read_text(tab: Id, request: u64) {
    unsafe { bc::bc_tab_read_text(tab, request) }
}

pub fn tab_held(tab: Id) -> bool {
    unsafe { bc::bc_tab_held(tab) }
}

pub fn tab_hand_back(tab: Id) -> bool {
    unsafe { bc::bc_tab_hand_back(tab) }
}

pub fn tab_give_to_agent(tab: Id, space: Id) -> bool {
    unsafe { bc::bc_tab_give_to_agent(tab, space) }
}

pub fn tab_may_be_given(tab: Id) -> bool {
    unsafe { bc::bc_tab_may_be_given(tab) }
}

pub fn tab_return_from_agent(tab: Id) -> bool {
    unsafe { bc::bc_tab_return_from_agent(tab) }
}

pub fn space_delete(space: Id) -> bool {
    unsafe { bc::bc_space_delete(space) }
}

pub fn space_create_for_agent(
    name: &str,
    agent: &str,
    agent_name: &str,
    profile: Id,
) -> Option<Id> {
    let (name, agent, agent_name) = (c_text(name)?, c_text(agent)?, c_text(agent_name)?);
    Some(unsafe {
        bc::bc_space_create_for_agent(name.as_ptr(), agent.as_ptr(), agent_name.as_ptr(), profile)
    })
}

pub fn space_create_for_agent_private(
    name: &str,
    agent: &str,
    agent_name: &str,
    like: Id,
) -> Option<Id> {
    let (name, agent, agent_name) = (c_text(name)?, c_text(agent)?, c_text(agent_name)?);
    Some(unsafe {
        bc::bc_space_create_for_agent_private(
            name.as_ptr(),
            agent.as_ptr(),
            agent_name.as_ptr(),
            like,
        )
    })
}

pub fn folder_create_today(space: Id, name: &str, tabs: &[Id]) -> Option<Id> {
    let name = c_text(name)?;
    Some(unsafe { bc::bc_folder_create_today(space, name.as_ptr(), tabs.as_ptr(), tabs.len()) })
}

pub fn profile_pick_for_site(profiles: &[Id], url: &str, request: u64) -> Option<()> {
    let url = c_text(url)?;
    unsafe {
        bc::bc_profile_pick_for_site(profiles.as_ptr(), profiles.len(), url.as_ptr(), request)
    };
    Some(())
}

pub fn profile_read(
    profile: Id,
    read: u64,
    url: &str,
    max_bytes: usize,
    timeout_ms: i64,
) -> Option<()> {
    let url = c_text(url)?;
    unsafe { bc::bc_profile_read(profile, read, url.as_ptr(), max_bytes, timeout_ms) };
    Some(())
}

pub fn agent_set_working(agent: &str, working: bool) -> Option<()> {
    let agent = c_text(agent)?;
    unsafe { bc::bc_agent_set_working(agent.as_ptr(), working) };
    Some(())
}

pub fn agent_pause_media(agent: &str) -> Option<()> {
    let agent = c_text(agent)?;
    unsafe { bc::bc_agent_pause_media(agent.as_ptr()) };
    Some(())
}

pub fn agent_list_tabs(agent: &str) -> Vec<Id> {
    let Some(agent) = c_text(agent) else {
        return Vec::new();
    };
    let list =
        |tabs: *mut Id, capacity| unsafe { bc::bc_agent_list_tabs(agent.as_ptr(), tabs, capacity) };
    let mut tabs = vec![0; list(std::ptr::null_mut(), 0)];
    let count = list(tabs.as_mut_ptr(), tabs.len());
    tabs.truncate(count);
    tabs
}

pub fn agent_may_act(agent: &str, tab: Id, action: &str) -> Option<Result<(), (i32, String)>> {
    let (agent, action) = (c_text(agent)?, c_text(action)?);
    let (mut reason, mut failure) = ([0u8; 512], 0);
    let may = unsafe {
        bc::bc_agent_may_act(
            agent.as_ptr(),
            tab,
            action.as_ptr(),
            reason.as_mut_ptr().cast(),
            reason.len(),
            &mut failure,
        )
    };
    Some(match may {
        true => Ok(()),
        false => Err((failure, nul_ended(&reason))),
    })
}

pub fn agent_page_log(agent: &str, tab: Id) -> (String, bool) {
    let Some(agent) = c_text(agent) else {
        return (String::new(), false);
    };
    let mut developer_mode = false;
    let log = grown_bytes(|log, capacity| unsafe {
        bc::bc_agent_page_log(
            agent.as_ptr(),
            tab,
            &mut developer_mode,
            log.cast(),
            capacity,
        )
    });
    (String::from_utf8_lossy(&log).into_owned(), developer_mode)
}

pub fn agent_disconnected(agent: &str) -> Option<()> {
    let agent = c_text(agent)?;
    unsafe { bc::bc_agent_disconnected(agent.as_ptr()) };
    Some(())
}

pub fn agent_open_tab(agent: &str, profile: Id, url: &str) -> Option<Id> {
    let (agent, url) = (c_text(agent)?, c_text(url)?);
    Some(unsafe { bc::bc_agent_open_tab(agent.as_ptr(), profile, url.as_ptr()) })
}

pub fn agent_navigate(agent: &str, tab: Id, url: &str) -> Option<bool> {
    let (agent, url) = (c_text(agent)?, c_text(url)?);
    Some(unsafe { bc::bc_agent_navigate(agent.as_ptr(), tab, url.as_ptr()) })
}

pub fn agent_page(
    agent: &str,
    tab: Id,
    request: u64,
    action: i32,
    element: i64,
    text: &str,
) -> Option<()> {
    let text = text.split('\0').next().unwrap_or_default();
    let (agent, text) = (c_text(agent)?, c_text(text)?);
    unsafe { bc::bc_agent_page(agent.as_ptr(), tab, request, action, element, text.as_ptr()) };
    if action == bc::BC_AGENT_PAGE_SIGN_IN as i32 {
        use zeroize::Zeroize;
        text.into_bytes_with_nul().zeroize();
    }
    Some(())
}

pub fn agent_hand_off(agent: &str, tab: Id) -> Option<bool> {
    let agent = c_text(agent)?;
    Some(unsafe { bc::bc_agent_hand_off(agent.as_ptr(), tab) })
}

pub fn agent_close_tab(agent: &str, tab: Id, discard: bool) -> Option<u32> {
    let agent = c_text(agent)?;
    Some(unsafe { bc::bc_agent_close_tab(agent.as_ptr(), tab, discard) } as u32)
}

pub fn agent_archive_tab(agent: &str, tab: Id, discard: bool) -> Option<u32> {
    let agent = c_text(agent)?;
    Some(unsafe { bc::bc_agent_archive_tab(agent.as_ptr(), tab, discard) } as u32)
}

pub fn agent_download_answer(download: Id, keep: bool) {
    unsafe { bc::bc_agent_download_answer(download, keep) }
}

pub fn agent_request(
    agent: &str,
    tab: Id,
    request: u64,
    method: &str,
    url: &str,
    headers: &str,
    body: &[u8],
) -> Option<()> {
    let (agent, method) = (c_text(agent)?, c_text(method)?);
    let (url, headers) = (c_text(url)?, c_text(headers)?);
    unsafe {
        bc::bc_agent_request(
            agent.as_ptr(),
            tab,
            request,
            method.as_ptr(),
            url.as_ptr(),
            headers.as_ptr(),
            body.as_ptr().cast(),
            body.len(),
        )
    };
    Some(())
}

pub fn file_field_drop(field: Id) {
    unsafe { bc::bc_file_field_drop(field) }
}

pub fn file_field_put(field: Id, paths: &[std::path::PathBuf]) -> bool {
    let Some(paths) = path_texts(paths) else {
        return false;
    };
    let pointers: Vec<*const c_char> = paths.iter().map(|path| path.as_ptr()).collect();
    unsafe { bc::bc_file_field_put(field, pointers.as_ptr(), pointers.len()) }
}

pub fn pdf_read(bytes: &[u8], first: usize, count: usize) -> Id {
    let (Ok(first), Ok(count)) = (i32::try_from(first), i32::try_from(count)) else {
        return 0;
    };
    unsafe { bc::bc_pdf_read(bytes.as_ptr(), bytes.len(), first, count) }
}

pub fn pdf_page_text(read: Id, index: i32) -> String {
    sized_text(|out, capacity| unsafe { bc::bc_pdf_page_text(read, index, out, capacity) })
}

pub fn pdf_page_picture(read: Id, index: i32) -> Option<Vec<u8>> {
    let size = unsafe { bc::bc_pdf_page_picture(read, index, std::ptr::null_mut(), 0) };
    (size > 0).then(|| {
        let mut jpeg = vec![0u8; size];
        let size = unsafe { bc::bc_pdf_page_picture(read, index, jpeg.as_mut_ptr(), jpeg.len()) };
        jpeg.truncate(size);
        jpeg
    })
}

pub fn pdf_drop(read: Id) {
    unsafe { bc::bc_pdf_drop(read) }
}

pub fn profile_dir(profile: Id) -> String {
    text_of(bc::bc_profile_dir, profile)
}

pub fn profile_notes_service(profile: Id) -> String {
    text_of(bc::bc_profile_notes_service, profile)
}

pub fn tab_name(tab: Id) -> String {
    text_of(bc::bc_tab_name, tab)
}

pub fn tab_close_below(tab: Id) {
    unsafe { bc::bc_tab_close_below(tab) }
}

pub fn tab_duplicate(tab: Id) -> Id {
    unsafe { bc::bc_tab_duplicate(tab) }
}

pub fn folder_move_to_space(folder: Id, space: Id) {
    unsafe { bc::bc_folder_move_to_space(folder, space) }
}

pub fn tab_move_split_to_favorites(tab: Id, index: usize) {
    unsafe { bc::bc_tab_move_split_to_favorites(tab, index) }
}

pub fn folder_rename(folder: Id, name: &str) {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_folder_rename(folder, name.as_ptr()) }
}

pub fn folder_set_icon(folder: Id, icon: &str) {
    let icon = c_text_or_blank(icon);
    unsafe { bc::bc_folder_set_icon(folder, icon.as_ptr()) }
}

pub fn folder_create_today_or_blank(space: Id, name: &str, tabs: &[Id]) -> Id {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_folder_create_today(space, name.as_ptr(), tabs.as_ptr(), tabs.len()) }
}

pub fn folder_duplicate(folder: Id) -> Id {
    unsafe { bc::bc_folder_duplicate(folder) }
}

pub fn folder_set_open(folder: Id, open: bool) {
    unsafe { bc::bc_folder_set_open(folder, open) }
}

pub fn space_set_pinned_open(space: Id, open: bool) {
    unsafe { bc::bc_space_set_pinned_open(space, open) }
}

pub fn battery_saver_off_for_now() {
    unsafe { bc::bc_battery_saver_off_for_now() }
}

pub fn folder_move(folder: Id, pinned: bool, to: Id, index: usize) {
    unsafe { bc::bc_folder_move(folder, pinned, to, index) }
}

pub fn folder_delete(folder: Id) {
    unsafe { bc::bc_folder_delete(folder) }
}

pub fn folder_live_create(space: Id, source: i32, name: &str) -> Id {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_folder_live_create(space, source, name.as_ptr()) }
}

pub fn folder_live_end(folder: Id) {
    unsafe { bc::bc_folder_live_end(folder) }
}

pub fn folder_live_fetch(folder: Id, refresh: bool) {
    unsafe { bc::bc_folder_live_fetch(folder, refresh) }
}

pub fn tab_move_in_split(tab: Id, index: usize) -> bool {
    unsafe { bc::bc_tab_move_in_split(tab, index) }
}

pub fn tab_set_split_shares(tab: Id, shares: Option<&[f64]>) -> bool {
    let (shares, count) = shares.map_or((std::ptr::null(), 0), |shares| {
        (shares.as_ptr(), shares.len())
    });
    unsafe { bc::bc_tab_set_split_shares(tab, shares, count) }
}

pub fn tab_set_split_expanded(tab: Id, expanded: bool) -> bool {
    unsafe { bc::bc_tab_set_split_expanded(tab, expanded) }
}

pub fn tab_back_to_pinned_url(tab: Id) {
    unsafe { bc::bc_tab_back_to_pinned_url(tab) }
}

pub fn tab_follow(tab: Id, url: &str) {
    let url = c_text_or_blank(url);
    unsafe { bc::bc_tab_follow(tab, url.as_ptr()) }
}

pub fn tab_share_instead(tab: Id) {
    unsafe { bc::bc_tab_share_instead(tab) }
}

pub fn tab_media(tab: Id, action: i32) {
    unsafe { bc::bc_tab_media(tab, action) }
}

pub fn tab_show_video(tab: Id, window: Id, frame: Rect, corner_radius: f64) {
    unsafe { bc::bc_tab_show_video(tab, window, frame, corner_radius) }
}

pub fn tab_set_volume(tab: Id, volume: f64) {
    unsafe { bc::bc_tab_set_volume(tab, volume) }
}

pub fn tab_cast(tab: Id) {
    unsafe { bc::bc_tab_cast(tab) }
}

pub fn cast_close() {
    unsafe { bc::bc_cast_close() }
}

pub fn tab_cast_to(tab: Id, id: &str) {
    let id = c_text_or_blank(id);
    unsafe { bc::bc_tab_cast_to(tab, id.as_ptr()) }
}

pub fn tab_choose_device(tab: Id, id: &str) {
    let id = c_text_or_blank(id);
    unsafe { bc::bc_tab_choose_device(tab, id.as_ptr()) }
}

pub fn tab_cancel_chooser(tab: Id) {
    unsafe { bc::bc_tab_cancel_chooser(tab) }
}

pub fn tab_scan_devices(tab: Id) {
    unsafe { bc::bc_tab_scan_devices(tab) }
}

pub fn tab_device_settings(tab: Id) {
    unsafe { bc::bc_tab_device_settings(tab) }
}

pub fn tab_pair(tab: Id, pin: Option<&str>) {
    let pin = pin.map(c_text_or_blank);
    let pin = pin.as_ref().map_or(std::ptr::null(), |pin| pin.as_ptr());
    unsafe { bc::bc_tab_pair(tab, pin) }
}

pub fn tab_cancel_pair(tab: Id) {
    unsafe { bc::bc_tab_cancel_pair(tab) }
}

pub fn window_clear(window: Id) -> Id {
    unsafe { bc::bc_window_clear(window) }
}

pub fn window_undo_clear(window: Id, clear: Id) -> usize {
    unsafe { bc::bc_window_undo_clear(window, clear) }
}

pub fn window_undo_delete_space(window: Id, space: Id) -> Id {
    unsafe { bc::bc_window_undo_delete_space(window, space) }
}

pub fn window_reopen_closed_tab(window: Id) -> Id {
    unsafe { bc::bc_window_reopen_closed_tab(window) }
}

pub fn window_reopens_closed(window: Id) -> bool {
    unsafe { bc::bc_window_closed_next(window) != bc::bc_closed_next_BC_CLOSED_NEXT_NONE }
}

pub fn archive_undo_remove(removal: Id) -> usize {
    unsafe { bc::bc_archive_undo_remove(removal) }
}

pub fn window_undo_remove_suggestion(window: Id, removal: Id) -> bool {
    unsafe { bc::bc_window_undo_remove_suggestion(window, removal) }
}

pub fn window_redo_remove_suggestion(window: Id, removal: Id) -> bool {
    unsafe { bc::bc_window_redo_remove_suggestion(window, removal) }
}

pub fn window_restore_archived(window: Id, archived: Id) -> Id {
    unsafe { bc::bc_window_restore_archived(window, archived) }
}

pub fn download_act(download: Id, action: i32) {
    unsafe { bc::bc_download_act(download, action) }
}

pub fn downloads_clear(private: Option<Id>) {
    unsafe { bc::bc_downloads_clear(private.unwrap_or(0), private.is_some()) }
}

pub fn download_icon(download: Id) {
    unsafe { bc::bc_download_icon(download) }
}

pub fn archive_remove(archived: Id) -> Id {
    unsafe { bc::bc_archive_remove(archived) }
}

pub fn archive_clear() -> Id {
    unsafe { bc::bc_archive_clear() }
}

pub fn profile_list_history(
    profile: Id,
    request: u64,
    before: i64,
    text: &str,
    max: usize,
) -> Option<bool> {
    let text = c_text(text)?;
    Some(unsafe { bc::bc_profile_list_history(profile, request, before, text.as_ptr(), max) })
}

pub fn window_remove_history(
    window: Id,
    profile: Id,
    url: &str,
    begin: i64,
    end: i64,
) -> Option<Id> {
    let url = c_text(url)?;
    Some(unsafe { bc::bc_window_remove_history(window, profile, url.as_ptr(), begin, end) })
}

pub fn window_clear_history(window: Id, profile: Id, begin: i64, end: i64) -> Id {
    unsafe { bc::bc_window_clear_history(window, profile, begin, end) }
}

pub fn page_favicon(url: &str) -> Option<()> {
    let url = c_text(url)?;
    unsafe { bc::bc_page_favicon(url.as_ptr()) };
    Some(())
}

pub fn tab_last_seen(tab: Id) -> f64 {
    unsafe { bc::bc_tab_last_seen(tab) }
}

pub fn tab_history(tab: Id, forward: bool) {
    unsafe { bc::bc_tab_history(tab, forward) }
}

pub fn tab_go_to_history(tab: Id, offset: i32) {
    unsafe { bc::bc_tab_go_to_history(tab, offset) }
}

pub fn tab_open_history(tab: Id, offset: i32) -> Id {
    unsafe { bc::bc_tab_open_history(tab, offset) }
}

pub fn tab_clear_site(tab: Id, cookies: bool) {
    unsafe { bc::bc_tab_clear_site(tab, cookies) }
}

pub fn tab_clear_site_data(tab: Id) {
    unsafe { bc::bc_tab_clear_site_data(tab) }
}

pub fn tab_answer_permission(tab: Id, answer: i32) {
    unsafe { bc::bc_tab_answer_permission(tab, answer) }
}

pub fn tab_show_offer(tab: Id) {
    unsafe { bc::bc_tab_show_offer(tab) }
}

pub fn tab_view_source(tab: Id) {
    unsafe { bc::bc_tab_view_source(tab) }
}

pub fn tab_save_page(tab: Id) {
    unsafe { bc::bc_tab_save_page(tab) }
}

pub fn tab_print(tab: Id) {
    unsafe { bc::bc_tab_print(tab) }
}

pub fn tab_devtools(tab: Id, what: i32) {
    unsafe { bc::bc_tab_devtools(tab, what) }
}

pub fn window_task_manager(window: Id) {
    unsafe { bc::bc_window_task_manager(window) }
}

pub fn trace_start() -> bool {
    unsafe { bc::bc_trace_start() }
}

pub fn trace_stop() {
    unsafe { bc::bc_trace_stop() }
}

pub fn window_run_extension(window: Id, id: &str, anchor: Rect) -> Option<bool> {
    let id = c_text(id)?;
    Some(unsafe { bc::bc_window_run_extension(window, id.as_ptr(), anchor) })
}

pub fn window_run_extension_command(window: Id, id: &str, name: &str) -> Option<bool> {
    let (id, name) = (c_text(id)?, c_text(name)?);
    Some(unsafe { bc::bc_window_run_extension_command(window, id.as_ptr(), name.as_ptr()) })
}

pub fn extension_set_pinned(profile: Id, id: &str, pinned: bool) -> Option<()> {
    let id = c_text(id)?;
    unsafe { bc::bc_extension_set_pinned(profile, id.as_ptr(), pinned) };
    Some(())
}

pub fn extension_remove(profile: Id, id: &str) -> Option<bool> {
    let id = c_text(id)?;
    Some(unsafe { bc::bc_extension_remove(profile, id.as_ptr()) })
}

pub fn extension_turn_on(profile: Id, id: &str) -> Option<bool> {
    let id = c_text(id)?;
    Some(unsafe { bc::bc_extension_turn_on(profile, id.as_ptr()) })
}

pub fn extension_crash_told(profile: Id, id: &str) -> Option<()> {
    let id = c_text(id)?;
    unsafe { bc::bc_extension_crash_told(profile, id.as_ptr()) };
    Some(())
}

pub fn window_close_side_panel(window: Id) {
    unsafe { bc::bc_window_close_side_panel(window) }
}

pub fn window_has_side_panel(window: Id, id: &str) -> Option<bool> {
    let id = c_text(id)?;
    Some(unsafe { bc::bc_window_has_side_panel(window, id.as_ptr()) })
}

pub fn window_toggle_side_panel(window: Id, id: &str) -> Option<()> {
    let id = c_text(id)?;
    unsafe { bc::bc_window_toggle_side_panel(window, id.as_ptr()) };
    Some(())
}

pub fn window_set_side_panel_width(window: Id, width: f64) {
    unsafe { bc::bc_window_set_side_panel_width(window, width) }
}

pub fn tab_boost_zap(tab: Id, on: bool) {
    unsafe { bc::bc_tab_boost_zap(tab, on) }
}

pub fn tab_arrange_off(tab: Id) -> bool {
    unsafe { bc::bc_tab_arrange(tab, false, std::ptr::null()) }
}

fn arrange_words<'a>(kinds: &[(&'a str, &'a str)]) -> Vec<(CString, CString)> {
    (kinds.iter())
        .filter_map(|&(kind, word)| Some((c_text(kind)?, c_text(word)?)))
        .collect()
}

pub fn tab_arrange(tab: Id, look: &crate::boosts::arrange::Look) -> bool {
    use crate::boosts::arrange::{KINDS, OTHER};
    let words = arrange_words(&KINDS);
    let kinds: Vec<bc::bc_arrange_kind> = (words.iter())
        .map(|(kind, word)| bc::bc_arrange_kind {
            kind: kind.as_ptr(),
            word: word.as_ptr(),
        })
        .collect();
    let other = c_text_or_blank(OTHER);
    let look = bc::bc_arrange_look {
        accent: look.accent,
        label: look.label,
        ink: look.ink,
        line: look.line.into(),
        radius: look.radius.into(),
        kinds: kinds.as_ptr(),
        count: kinds.len(),
        other: other.as_ptr(),
        rest: look.rest.into(),
        room_omega: look.room_omega.into(),
        land_response: look.land_response.into(),
        land_damping: look.land_damping.into(),
    };
    unsafe { bc::bc_tab_arrange(tab, true, &look) }
}

pub fn tab_arrange_do(tab: Id, action: i32) {
    unsafe { bc::bc_tab_arrange_do(tab, action) }
}

pub fn window_space_tab(window: Id, space: Id) -> Id {
    unsafe { bc::bc_window_space_tab(window, space) }
}

pub fn space_set_name(space: Id, name: &str) {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_space_set_name(space, name.as_ptr()) }
}

pub fn tab_set_icon(tab: Id, icon: &str) {
    let icon = c_text_or_blank(icon);
    unsafe { bc::bc_tab_set_icon(tab, icon.as_ptr()) }
}

pub fn space_move(space: Id, after: Id) {
    unsafe { bc::bc_space_move(space, after) }
}

pub fn window_restore_sidebar(window: Id, time: f64) -> bool {
    unsafe { bc::bc_window_restore_sidebar(window, time) }
}

pub fn profile_rename(profile: Id, name: &str) -> bool {
    let name = c_text_or_blank(name);
    unsafe { bc::bc_profile_rename(profile, name.as_ptr()) }
}

pub fn profile_delete(profile: Id) -> bool {
    unsafe { bc::bc_profile_delete(profile) }
}

pub fn favorites_scope() -> i32 {
    unsafe { bc::bc_favorites_scope() }
}

pub fn profile_secure_connections(profile: Id) -> Option<bool> {
    let mut on = false;
    unsafe { bc::bc_profile_secure_connections(profile, &mut on) }.then_some(on)
}

pub fn profile_set_secure_connections(profile: Id, on: bool) -> bool {
    unsafe { bc::bc_profile_set_secure_connections(profile, on) }
}

pub fn profile_archive_after(profile: Id) -> f64 {
    unsafe { bc::bc_profile_archive_after(profile) }
}

pub fn profile_set_archive_after(profile: Id, seconds: f64) -> bool {
    unsafe { bc::bc_profile_set_archive_after(profile, seconds) }
}

pub fn window_focus_page_end(window: Id, last: bool) {
    unsafe { bc::bc_window_focus_page_end(window, last) }
}

pub fn window_set_agent_page_size(window: Id, width: f64, height: f64) {
    unsafe { bc::bc_window_set_agent_page_size(window, width, height) }
}

pub fn window_set_focus_color(window: Id, color: u32) {
    unsafe { bc::bc_window_set_focus_color(window, color) }
}

pub fn window_set_page_color(window: Id, color: u32) {
    unsafe { bc::bc_window_set_page_color(window, color) }
}

pub fn window_page_moving(window: Id, moving: bool) {
    unsafe { bc::bc_window_page_moving(window, moving) }
}

pub fn window_set_page_scale(window: Id, scale: f64) {
    unsafe { bc::bc_window_set_page_scale(window, scale) }
}

pub fn window_start_move(window: Id) {
    unsafe { bc::bc_window_start_move(window) }
}

pub fn window_start_resize(window: Id, right: bool) {
    unsafe { bc::bc_window_start_resize(window, right) }
}

pub fn window_is_maximized(window: Id) -> bool {
    unsafe { bc::bc_window_is_maximized(window) }
}

pub fn option_reveals_sidebar() -> bool {
    unsafe { bc::bc_option_reveals_sidebar() }
}

pub fn haptics() -> bool {
    unsafe { bc::bc_haptics() }
}

pub fn tab_close_media_note(tab: Id) {
    unsafe { bc::bc_tab_close_media_note(tab) }
}

pub fn widevine() -> i32 {
    unsafe { bc::bc_widevine() }
}

pub fn widevine_download() {
    unsafe { bc::bc_widevine_download() }
}

pub fn playready_needs() -> i32 {
    unsafe { bc::bc_playready_needs() }
}

pub fn tab_wait(tab: Id) {
    unsafe { bc::bc_tab_wait(tab) }
}

pub fn tab_picture(tab: Id, request: u64, width: i32, height: i32) {
    unsafe { bc::bc_tab_picture(tab, request, width, height) }
}

pub fn tab_jump_to_selection(tab: Id) {
    unsafe { bc::bc_tab_jump_to_selection(tab) }
}

pub fn tab_show_autofill(tab: Id, logins: bool) -> bool {
    unsafe { bc::bc_tab_show_autofill(tab, logins) }
}

pub fn languages() -> String {
    text(bc::bc_languages)
}

pub fn set_languages(languages: &str) -> bool {
    let Some(languages) = c_text(languages) else {
        return false;
    };
    unsafe { bc::bc_set_languages(languages.as_ptr()) }
}

macro_rules! prefs {
    ($($get:ident = $c_get:ident, $set:ident = $c_set:ident: $kind:ty;)*) => {$(
        pub fn $get() -> $kind {
            unsafe { bc::$c_get() }
        }

        pub fn $set(value: $kind) {
            unsafe { bc::$c_set(value) }
        }
    )*};
}

prefs! {
    agent_tabs_close_after = bc_agent_tabs_close_after, set_agent_tabs_close_after = bc_set_agent_tabs_close_after: f64;
    archive_after = bc_archive_after, set_archive_after = bc_set_archive_after: f64;
    page_zoom = bc_page_zoom, set_page_zoom = bc_set_page_zoom: f64;
    appearance = bc_appearance, set_appearance = bc_set_appearance: i32;
    space_header = bc_space_header, set_space_header = bc_set_space_header: bool;
    restore_windows = bc_restore_windows, set_restore_windows = bc_set_restore_windows: bool;
    warn_before_quitting = bc_warn_before_quitting,
        set_warn_before_quitting = bc_set_warn_before_quitting: bool;
    ask_where_to_save = bc_ask_where_to_save, set_ask_where_to_save = bc_set_ask_where_to_save: bool;
    unload_idle_tabs = bc_unload_idle_tabs, set_unload_idle_tabs = bc_set_unload_idle_tabs: bool;
    warn_moving_profiles = bc_warn_moving_profiles,
        set_warn_moving_profiles = bc_set_warn_moving_profiles: bool;
    ad_blocking = bc_ad_blocking, set_ad_blocking = bc_set_ad_blocking: bool;
    notification_prompts = bc_notification_prompts,
        set_notification_prompts = bc_set_notification_prompts: bool;
    relay_calls = bc_relay_calls, set_relay_calls = bc_set_relay_calls: bool;
    link_previews = bc_link_previews, set_link_previews = bc_set_link_previews: bool;
    auto_picture_in_picture = bc_auto_picture_in_picture,
        set_auto_picture_in_picture = bc_set_auto_picture_in_picture: bool;
    send_crash_reports = bc_send_crash_reports,
        set_send_crash_reports = bc_set_send_crash_reports: bool;
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ffi::c_char;

    use super::*;

    thread_local! {
        static CORE_TEXT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static CORE_IDS: RefCell<Vec<Id>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn copy_core_text(out: *mut c_char, capacity: usize) -> usize {
        CORE_TEXT.with(|text| {
            let text = text.borrow();
            if !out.is_null() && capacity > 0 {
                let written = text.len().min(capacity - 1);
                unsafe {
                    std::ptr::copy_nonoverlapping(text.as_ptr(), out.cast(), written);
                    *out.add(written) = 0;
                }
            }
            text.len()
        })
    }

    unsafe extern "C" fn copy_core_text_of(id: Id, out: *mut c_char, capacity: usize) -> usize {
        assert_eq!(id, 7);
        unsafe { copy_core_text(out, capacity) }
    }

    unsafe extern "C" fn copy_core_ids(out: *mut Id, capacity: usize) -> usize {
        CORE_IDS.with(|ids| {
            let ids = ids.borrow();
            if !out.is_null() {
                let written = ids.len().min(capacity);
                unsafe { std::ptr::copy_nonoverlapping(ids.as_ptr(), out, written) };
            }
            ids.len()
        })
    }

    unsafe extern "C" fn copy_core_ids_of(id: Id, out: *mut Id, capacity: usize) -> usize {
        assert_eq!(id, 7);
        unsafe { copy_core_ids(out, capacity) }
    }

    fn core_says(text: &[u8]) {
        CORE_TEXT.with(|core| *core.borrow_mut() = text.to_vec());
    }

    #[test]
    fn text_comes_back_whole_without_its_ending_nul() {
        core_says(b"example.com\nwoven.dev");
        assert_eq!(text(copy_core_text), "example.com\nwoven.dev");
        assert_eq!(text_of(copy_core_text_of, 7), "example.com\nwoven.dev");
    }

    #[test]
    fn empty_text_is_an_empty_string() {
        core_says(b"");
        assert_eq!(text(copy_core_text), "");
    }

    #[test]
    fn text_that_isnt_utf8_comes_back_lossy() {
        core_says(b"caf\xff");
        assert_eq!(text(copy_core_text), "caf\u{fffd}");
    }

    #[test]
    fn ids_come_back_as_the_core_counts_them() {
        CORE_IDS.with(|ids| *ids.borrow_mut() = vec![3, 1, 4]);
        assert_eq!(ids(copy_core_ids), [3, 1, 4]);
        CORE_IDS.with(|ids| ids.borrow_mut().clear());
        assert!(ids(copy_core_ids).is_empty());
    }

    #[test]
    fn ids_of_an_object_come_back_as_the_core_counts_them() {
        CORE_IDS.with(|ids| *ids.borrow_mut() = vec![5, 9]);
        assert_eq!(ids_of(copy_core_ids_of, 7), [5, 9]);
        CORE_IDS.with(|ids| ids.borrow_mut().clear());
        assert!(ids_of(copy_core_ids_of, 7).is_empty());
    }

    #[test]
    fn a_url_longer_than_the_first_buffer_is_asked_for_again() {
        let long = "a".repeat(3000);
        let get = |_: *const c_char, out: *mut c_char, capacity: usize| {
            if capacity > long.len() {
                unsafe { std::ptr::copy_nonoverlapping(long.as_ptr(), out.cast(), long.len()) };
            }
            long.len()
        };
        assert_eq!(url_for("words", get), Some(long.clone()));
    }

    #[test]
    fn an_empty_or_unsendable_url_question_has_no_answer() {
        let nothing = |_: *const c_char, _: *mut c_char, _: usize| 0;
        assert_eq!(url_for("words", nothing), None);
        assert_eq!(url_for("wor\0ds", |_, _, _| 5), None);
    }

    #[test]
    fn fixed_buffers_end_at_their_first_nul() {
        assert_eq!(nul_ended(b"apple pear\0\0junk"), "apple pear");
        assert_eq!(nul_ended(b"no ending"), "no ending");
        assert_eq!(nul_ended(b"\0"), "");
    }

    #[test]
    fn site_values_are_the_cores_numbers() {
        assert_eq!(
            [SITE_ALLOW, SITE_BLOCK, SITE_ASK],
            [
                bc::BC_SITE_ALLOW as i32,
                bc::BC_SITE_BLOCK as i32,
                bc::BC_SITE_ASK as i32
            ]
        );
    }

    #[test]
    fn history_without_a_sendable_url_is_dropped_and_a_bad_title_goes_blank() {
        let page = |url: &str, title: &str| Page {
            url: url.into(),
            title: title.into(),
            last_visit: 0,
            visits: 1,
            typed: 0,
        };
        let pages = [
            page("https://a.example", "A"),
            page("https://b\0.example", "B"),
            page("https://c.example", "C\0"),
        ];
        let text = history_text(&pages);
        let sent: Vec<_> = text
            .iter()
            .map(|(url, title, _)| (url.as_bytes(), title.as_bytes()))
            .collect();
        assert_eq!(
            sent,
            [
                (&b"https://a.example"[..], &b"A"[..]),
                (&b"https://c.example"[..], &b""[..])
            ]
        );
    }

    #[test]
    fn a_log_longer_than_the_first_guess_is_asked_for_again() {
        let long = b"line\n".repeat(300);
        let mut asked = Vec::new();
        let got = grown_bytes(|out, capacity| {
            asked.push(capacity);
            if capacity > long.len() {
                unsafe { std::ptr::copy_nonoverlapping(long.as_ptr(), out, long.len()) };
            }
            long.len()
        });
        assert_eq!(got, long);
        assert_eq!(asked, [0, long.len() + 1]);
        assert!(grown_bytes(|_, _| 0).is_empty());
    }

    #[test]
    fn held_keys_reach_the_closure_and_none_is_an_empty_slice() {
        fn deliver<F: FnMut(&[Key])>(take: &mut F, keys: *const Key, count: usize) {
            unsafe { held_keys_trampoline::<F>((take as *mut F).cast(), keys, count) }
        }
        let mut seen = Vec::new();
        let mut take = |keys: &[Key]| seen.push(keys.len());
        let keys = [Key {
            key: std::ptr::null(),
            modifiers: 1,
            editing: false,
            latin_key: std::ptr::null(),
        }; 2];
        deliver(&mut take, std::ptr::null(), 0);
        deliver(&mut take, keys.as_ptr(), keys.len());
        assert_eq!(seen, [0, 2]);
    }

    #[test]
    fn file_paths_that_cant_be_sent_refuse_them_all() {
        let path = |text: &str| std::path::PathBuf::from(text);
        let sent = path_texts(&[path("/tmp/a"), path("/tmp/b")]).unwrap();
        assert_eq!(sent[1].as_bytes(), b"/tmp/b");
        assert!(path_texts(&[path("/tmp/a"), path("/tmp/b\0")]).is_none());
        assert!(path_texts(&[]).unwrap().is_empty());
    }

    #[test]
    fn text_with_a_nul_is_never_sent() {
        assert_eq!(c_text("site.com").unwrap().as_bytes(), b"site.com");
        assert!(c_text("site\0.com").is_none());
    }

    #[test]
    fn text_with_a_nul_goes_blank_where_blank_was_sent_before() {
        assert_eq!(
            c_text_or_blank("https://sync.example").as_bytes(),
            b"https://sync.example"
        );
        assert_eq!(c_text_or_blank("https://\0sync").as_bytes(), b"");
    }

    #[test]
    fn arrange_words_drop_a_pair_that_cant_be_sent_and_keep_the_rest_in_order() {
        let words = arrange_words(&[("nav", "menu"), ("ad\0", "advert"), ("hero", "banner\0")]);
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].0.as_bytes(), b"nav");
        assert_eq!(words[0].1.as_bytes(), b"menu");
        let all = arrange_words(&crate::boosts::arrange::KINDS);
        assert_eq!(all.len(), crate::boosts::arrange::KINDS.len());
    }
}
