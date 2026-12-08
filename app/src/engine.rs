use super::*;
use browser::navigator::{Navigator, Security, SpaceState, TabState, Tabs};
use browser::shell::LiveSource;
use std::time::Instant;

pub(crate) struct Engine {
    pub(crate) window: bc::bc_id,
    pub(crate) ui_view: *mut c_void,
    pub(crate) view: *mut c_void,
    pub(crate) videos: RefCell<HashMap<u64, Video>>,
}

pub(crate) struct Video {
    pub(crate) player: *mut c_void,
    pub(crate) side: u32,
    pub(crate) pixels: Vec<u8>,
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { platform::host_video_close(self.player) };
    }
}

fn open_preview_in(
    window: u64,
    over: u64,
    url: SharedString,
    link: Point<Pixels>,
    page: (Bounds<Pixels>, f32),
    archived: Option<u64>,
) {
    update_app_later(move |cx| {
        let Ok(text) = CString::new(url.as_ref()) else {
            return;
        };
        let at = rect(link_preview::resting(page.0));
        let preview = unsafe { bc::bc_tab_open_preview(over, text.as_ptr(), at) };
        if preview == 0 {
            log!("browser: link preview over {over} not opened");
            return;
        }
        link_preview::show(window, preview, over, url, page, link, archived, cx);
    });
}

impl Browser for Engine {
    fn select(&self, tab: u64, _: &mut App) {
        browser::handover_clicked();
        unsafe { bc::bc_window_select(self.window, tab) };
    }

    fn close(&self, tab: u64, split: bool, address: &dyn Fn(u64) -> SharedString, cx: &mut App) {
        let left = match browser::agents::global(cx) {
            Some(agents) => agents.update(cx, |agents, cx| {
                agents.close_leaves(tab, split, address, cx)
            }),
            None => vec![tab],
        };
        if left.contains(&tab) {
            unsafe { bc::bc_tab_close(tab, split) };
            return;
        }
        for pane in left {
            unsafe { bc::bc_tab_close(pane, false) };
        }
    }

    fn close_below(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_close_below(tab) };
    }

    fn duplicate(&self, tab: u64, _: &mut App) -> u64 {
        unsafe { bc::bc_tab_duplicate(tab) }
    }

    fn move_to_space(
        &self,
        tab: u64,
        space: u64,
        address: &dyn Fn(u64) -> SharedString,
        cx: &mut App,
    ) {
        if let Some(agents) = browser::agents::global(cx) {
            agents.update(cx, |agents, cx| agents.move_returns(tab, address, cx));
        }
        unsafe { bc::bc_tab_move_to_space(tab, space) };
    }

    fn move_folder_to_space(&self, folder: u64, space: u64, _: &mut App) {
        unsafe { bc::bc_folder_move_to_space(folder, space) };
    }

    fn warn_moving_profiles(&self, _: &mut App) -> bool {
        unsafe { bc::bc_warn_moving_profiles() }
    }

    fn set_warn_moving_profiles(&self, warn: bool, _: &mut App) {
        unsafe { bc::bc_set_warn_moving_profiles(warn) };
    }

    fn set_pinned(&self, tab: u64, pinned: bool, _: &mut App) {
        unsafe { bc::bc_tab_set_pinned(tab, pinned) };
        agents_core::update(move |agents, _| agents.users_pin(tab));
    }

    fn move_to_favorites(&self, tab: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_tab_move_to_favorites(tab, index) };
        agents_core::update(move |agents, _| agents.users_pin(tab));
    }

    fn move_split_to_favorites(&self, tab: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_tab_move_split_to_favorites(tab, index) };
        agents_core::update(move |agents, _| agents.users_pin(tab));
    }

    fn move_tab(&self, tab: u64, pinned: bool, folder: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_tab_move(tab, pinned, folder, index) };
        agents_core::update(move |agents, _| agents.users_pin(tab));
    }

    fn open_at(
        &self,
        urls: &[String],
        pinned: bool,
        folder: u64,
        index: usize,
        _: &mut App,
    ) -> u64 {
        let tabs = urls
            .iter()
            .enumerate()
            .map(|(at, url)| (at, open_tab_behind(self.window, url, at > 0)));
        let tabs: Vec<u64> = tabs
            .filter(|&(_, tab)| tab != 0)
            .map(|(_, tab)| tab)
            .collect();
        for (at, &tab) in tabs.iter().enumerate() {
            unsafe { bc::bc_tab_move(tab, pinned, folder, index + at) };
        }
        let first = tabs.first().copied().unwrap_or(0);
        if first != 0 {
            unsafe { bc::bc_window_select(self.window, first) };
        }
        first
    }

    fn open_behind(&self, urls: &[String], pinned: bool, folder: u64, index: usize, _: &mut App) {
        let tabs = urls
            .iter()
            .map(|url| open_tab_behind(self.window, url, true));
        for (at, tab) in tabs.filter(|&tab| tab != 0).enumerate() {
            unsafe { bc::bc_tab_move(tab, pinned, folder, index + at) };
        }
    }

    fn create_folder(&self, space: u64, name: &str, folder: u64, index: usize, _: &mut App) -> u64 {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_folder_create(space, name.as_ptr(), folder, index) }
    }

    fn create_today_folder(&self, space: u64, name: &str, tabs: &[u64], _: &mut App) -> u64 {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_folder_create_today(space, name.as_ptr(), tabs.as_ptr(), tabs.len()) }
    }

    fn rename_folder(&self, folder: u64, name: &str, _: &mut App) {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_folder_rename(folder, name.as_ptr()) };
    }

    fn set_folder_icon(&self, folder: u64, icon: &str, _: &mut App) {
        let icon = CString::new(icon).unwrap_or_default();
        unsafe { bc::bc_folder_set_icon(folder, icon.as_ptr()) };
    }

    fn duplicate_folder(&self, folder: u64, _: &mut App) -> u64 {
        unsafe { bc::bc_folder_duplicate(folder) }
    }

    fn set_folder_open(&self, folder: u64, open: bool, _: &mut App) {
        unsafe { bc::bc_folder_set_open(folder, open) };
    }

    fn set_pinned_open(&self, space: u64, open: bool, _: &mut App) {
        unsafe { bc::bc_space_set_pinned_open(space, open) };
    }

    fn battery_saver_off_for_now(&self, _: &mut App) {
        unsafe { bc::bc_battery_saver_off_for_now() };
    }

    fn move_folder(&self, folder: u64, to: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_folder_move(folder, true, to, index) };
    }

    fn move_folder_to_today(&self, folder: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_folder_move(folder, false, 0, index) };
    }

    fn delete_folder(&self, folder: u64, _: &mut App) {
        unsafe { bc::bc_folder_delete(folder) };
    }

    fn create_live_folder(&self, space: u64, source: LiveSource, name: &str, _: &mut App) -> u64 {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_folder_live_create(space, spaces::live_source(source), name.as_ptr()) }
    }

    fn end_live_folder(&self, folder: u64, _: &mut App) {
        unsafe { bc::bc_folder_live_end(folder) };
    }

    fn fetch_live_folder(&self, folder: u64, _: LiveSource, refresh: bool, _: &mut App) {
        unsafe { bc::bc_folder_live_fetch(folder, refresh) };
    }

    fn separate(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_separate(tab) };
    }

    fn move_in_split(&self, tab: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_tab_move_in_split(tab, index) };
    }

    fn set_split_stacked(&self, tab: u64, stacked: bool, _: &mut App) {
        unsafe { bc::bc_tab_set_split_stacked(tab, stacked) };
    }

    fn set_split_name(&self, tab: u64, name: &str, _: &mut App) {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_tab_set_split_name(tab, name.as_ptr()) };
    }

    fn set_split_icon(&self, tab: u64, icon: &str, _: &mut App) {
        let icon = CString::new(icon).unwrap_or_default();
        unsafe { bc::bc_tab_set_split_icon(tab, icon.as_ptr()) };
    }

    fn set_split_shares(&self, tab: u64, shares: Option<&[f64]>, _: &mut App) {
        let (shares, count) = shares.map_or((std::ptr::null(), 0), |shares| {
            (shares.as_ptr(), shares.len())
        });
        unsafe { bc::bc_tab_set_split_shares(tab, shares, count) };
    }

    fn set_split_expanded(&self, tab: u64, expanded: bool, _: &mut App) {
        unsafe { bc::bc_tab_set_split_expanded(tab, expanded) };
    }

    fn split_with(&self, tab: u64, with: u64, left: bool, _: &mut App) {
        unsafe {
            bc::bc_tab_split_with(tab, with, left);
            bc::bc_window_select(self.window, tab);
        }
    }

    fn open_split_at(&self, url: &str, with: u64, left: bool, stacked: bool, _: &mut App) {
        let (window, url) = (self.window, url.to_string());
        update_app_later(move |cx| {
            let tab = open_tab_behind(window, &url, false);
            if tab == 0 {
                return;
            }
            let joined = unsafe { bc::bc_tab_split_with(tab, with, left) };
            unsafe {
                if stacked {
                    bc::bc_tab_set_split_stacked(with, true);
                }
                bc::bc_window_select(window, tab);
            }
            if joined {
                split_opened(window, tab, cx);
            }
        });
    }

    fn show_drop_targets(&self, shown: bool, cx: &mut App) {
        let window = self.window;
        let ui_view = self.ui_view;
        cx.defer(move |cx| {
            if WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == window)) {
                drop_targets::show(shown, ui_view, cx);
            }
        });
    }

    fn pointer(&self, _: &mut App) -> Option<Point<Pixels>> {
        let (mut x, mut y, mut left, mut top, mut width, mut height) = (0., 0., 0., 0., 0., 0.);
        let known = unsafe {
            platform::host_pointer(&mut x, &mut y)
                && platform::host_window_frame(
                    self.ui_view,
                    &mut left,
                    &mut top,
                    &mut width,
                    &mut height,
                )
        };
        known.then(|| point(px((x - left) as f32), px((y - top) as f32)))
    }

    fn over_page_blends(&self) -> bool {
        #[cfg(target_os = "linux")]
        return gpui_linux::overlays_blend();
        #[cfg(not(target_os = "linux"))]
        true
    }

    fn back_to_pinned_url(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_back_to_pinned_url(tab) };
    }

    fn follow(&self, tab: u64, url: &str, _: &mut App) {
        let url = CString::new(url).unwrap_or_default();
        unsafe { bc::bc_tab_follow(tab, url.as_ptr()) };
    }

    fn set_muted(&self, tab: u64, muted: bool, _: &mut App) {
        unsafe { bc::bc_tab_set_muted(tab, muted) };
    }

    fn share_instead(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_share_instead(tab) };
    }

    fn media(&self, tab: u64, action: MediaAction, _: &mut App) {
        let action = match action {
            MediaAction::Play => bc::BC_MEDIA_PLAY,
            MediaAction::Pause => bc::BC_MEDIA_PAUSE,
            MediaAction::Previous => bc::BC_MEDIA_PREVIOUS,
            MediaAction::Next => bc::BC_MEDIA_NEXT,
            MediaAction::PictureInPicture => bc::BC_MEDIA_PICTURE_IN_PICTURE,
        };
        unsafe { bc::bc_tab_media(tab, action as i32) };
    }

    fn show_video(&self, tab: u64, frame: Option<Bounds<Pixels>>, radius: f32, _: &mut App) {
        let frame = rect(frame.unwrap_or_default());
        unsafe { bc::bc_tab_show_video(tab, self.window, frame, radius.into()) };
    }

    fn set_volume(&self, tab: u64, volume: f32, _: &mut App) {
        unsafe { bc::bc_tab_set_volume(tab, volume as f64) };
    }

    fn cast(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_cast(tab) };
    }

    fn cast_close(&self, _: &mut App) {
        unsafe { bc::bc_cast_close() };
    }

    fn cast_to(&self, tab: u64, id: SharedString, _: &mut App) {
        let id = CString::new(id.as_ref()).unwrap_or_default();
        unsafe { bc::bc_tab_cast_to(tab, id.as_ptr()) };
    }

    fn choose_device(&self, tab: u64, id: SharedString, _: &mut App) {
        let id = CString::new(id.as_ref()).unwrap_or_default();
        unsafe { bc::bc_tab_choose_device(tab, id.as_ptr()) };
    }

    fn cancel_chooser(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_cancel_chooser(tab) };
    }

    fn scan_devices(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_scan_devices(tab) };
    }

    fn device_settings(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_device_settings(tab) };
    }

    fn pair(&self, tab: u64, pin: Option<SharedString>, _: &mut App) {
        let pin = pin.map(|pin| CString::new(pin.as_ref()).unwrap_or_default());
        let pin = pin.as_ref().map_or(std::ptr::null(), |pin| pin.as_ptr());
        unsafe { bc::bc_tab_pair(tab, pin) };
    }

    fn cancel_pair(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_cancel_pair(tab) };
    }

    fn clear(&self, _: &mut App) -> u64 {
        unsafe { bc::bc_window_clear(self.window) }
    }

    fn undo_clear(&self, clear: u64, _: &mut App) -> usize {
        unsafe { bc::bc_window_undo_clear(self.window, clear) }
    }

    fn undo_delete_space(&self, space: u64, _: &mut App) -> bool {
        unsafe { bc::bc_window_undo_delete_space(self.window, space) != 0 }
    }

    fn reopen_closed_tab(&self, _: &mut App) {
        unsafe { bc::bc_window_reopen_closed_tab(self.window) };
    }

    fn reopens_closed(&self) -> bool {
        unsafe { bc::bc_window_closed_next(self.window) != bc::bc_closed_next_BC_CLOSED_NEXT_NONE }
    }

    fn reopen_tab(&self, closed: u64, _: &mut App) -> u64 {
        unsafe { bc::bc_window_reopen_tab(self.window, closed) }
    }

    fn open_preview(
        &self,
        over: u64,
        url: SharedString,
        link: Point<Pixels>,
        page: (Bounds<Pixels>, f32),
        cx: &mut App,
    ) {
        crate::woven2::peeked_later(self.window, Some(url.clone()), cx);
        open_preview_in(self.window, over, url, link, page, None);
    }

    fn open_archived_preview(
        &self,
        over: u64,
        archived: u64,
        url: SharedString,
        link: Point<Pixels>,
        page: (Bounds<Pixels>, f32),
        _: &mut App,
    ) {
        open_preview_in(self.window, over, url, link, page, Some(archived));
    }

    fn link_previews(&self) -> bool {
        LINK_PREVIEWS.get() && unsafe { bc::bc_link_previews() }
    }

    fn close_preview(&self, over: u64, cx: &mut App) -> bool {
        link_preview::close_over(self.window, over, cx)
    }

    fn pinned_url(&self, tab: u64) -> String {
        name(bc::bc_tab_pinned_url, tab).to_string()
    }

    fn typed_url(&self, text: &str) -> Option<String> {
        let window = self.window;
        url_for(text, |text, url, capacity| unsafe {
            bc::bc_typed_url(window, text, url, capacity)
        })
    }

    fn set_pinned_url(&self, tab: u64, url: &str, _: &mut App) {
        let url = CString::new(url).unwrap_or_default();
        unsafe { bc::bc_tab_set_pinned_url(tab, url.as_ptr()) };
    }

    fn tab_name(&self, tab: u64) -> String {
        name(bc::bc_tab_name, tab).to_string()
    }

    fn undo_archive_remove(&self, removal: u64, _: &mut App) -> usize {
        unsafe { bc::bc_archive_undo_remove(removal) }
    }

    fn undo_remove_suggestion(&self, removal: u64, _: &mut App) -> bool {
        log!("browser: put back removal {removal}");
        unsafe { bc::bc_window_undo_remove_suggestion(self.window, removal) }
    }

    fn redo_remove_suggestion(&self, removal: u64, _: &mut App) -> bool {
        log!("browser: remove again removal {removal}");
        unsafe { bc::bc_window_redo_remove_suggestion(self.window, removal) }
    }

    fn restore_archived(&self, archived: u64, _: &mut App) {
        unsafe { bc::bc_window_restore_archived(self.window, archived) };
    }

    fn act_on_download(&self, download: u64, action: DownloadAction, _: &mut App) {
        let action = match action {
            DownloadAction::Open => bc::BC_DOWNLOAD_OPEN,
            DownloadAction::Show => bc::BC_DOWNLOAD_SHOW,
            DownloadAction::Pause => bc::BC_DOWNLOAD_PAUSE,
            DownloadAction::Resume => bc::BC_DOWNLOAD_RESUME,
            DownloadAction::Cancel => bc::BC_DOWNLOAD_CANCEL,
            DownloadAction::Remove => bc::BC_DOWNLOAD_REMOVE,
            DownloadAction::Keep => bc::BC_DOWNLOAD_KEEP,
        };
        unsafe { bc::bc_download_act(download, action as i32) };
    }

    fn clear_downloads(&self, private: Option<u64>, _: &mut App) {
        unsafe { bc::bc_downloads_clear(private.unwrap_or(0), private.is_some()) };
    }

    fn download_icon(&self, download: u64, _: &mut App) {
        unsafe { bc::bc_download_icon(download) };
    }

    fn file_preview(&self, download: u64, path: &str, _: &mut App) {
        if let Ok(path) = CString::new(path) {
            unsafe { platform::host_file_preview(path.as_ptr(), download, file_preview) };
        }
    }

    fn open_video(&self, id: u64, path: &str, side: u32, _: &mut App) -> bool {
        let Ok(path) = CString::new(path) else {
            return false;
        };
        let player = unsafe { platform::host_video_open(path.as_ptr(), side as c_int) };
        if player.is_null() {
            return false;
        }
        let pixels = vec![0; side as usize * side as usize * 4];
        self.videos.borrow_mut().insert(
            id,
            Video {
                player,
                side,
                pixels,
            },
        );
        true
    }

    fn video_frame(&self, id: u64, _: &mut App) -> Option<Arc<gpui::RenderImage>> {
        let mut videos = self.videos.borrow_mut();
        let video = videos.get_mut(&id)?;
        if !unsafe { platform::host_video_frame(video.player, video.pixels.as_mut_ptr()) } {
            return None;
        }
        let frame = image::RgbaImage::from_raw(video.side, video.side, video.pixels.clone())?;
        Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
            frame,
        )])))
    }

    fn close_video(&self, id: u64, _: &mut App) {
        self.videos.borrow_mut().remove(&id);
    }

    fn list_captures(&self, cx: &mut App) {
        list_captures(cx);
    }

    fn trash(&self, path: &str, _: &mut App) -> bool {
        CString::new(path).is_ok_and(|path| unsafe { platform::host_trash(path.as_ptr()) })
    }

    fn drag_file(&self, path: &str, _: &mut App) -> bool {
        CString::new(path)
            .is_ok_and(|path| unsafe { platform::host_drag_file(path.as_ptr(), file_drag_ended) })
    }

    fn remove_archived(&self, archived: u64, _: &mut App) -> u64 {
        unsafe { bc::bc_archive_remove(archived) }
    }

    fn clear_archive(&self, _: &mut App) -> u64 {
        unsafe { bc::bc_archive_clear() }
    }

    fn list_history(
        &self,
        profile: u64,
        request: u64,
        before: i64,
        text: &str,
        max: usize,
        _: &mut App,
    ) -> bool {
        let Ok(text) = CString::new(text) else {
            return false;
        };
        unsafe { bc::bc_profile_list_history(profile, request, before, text.as_ptr(), max) }
    }

    fn remove_history(&self, profile: u64, url: &str, begin: i64, end: i64, _: &mut App) -> bool {
        let Ok(url) = CString::new(url) else {
            return false;
        };
        unsafe { bc::bc_window_remove_history(self.window, profile, url.as_ptr(), begin, end) != 0 }
    }

    fn clear_history(&self, profile: u64, begin: i64, end: i64, _: &mut App) -> u64 {
        unsafe { bc::bc_window_clear_history(self.window, profile, begin, end) }
    }

    fn page_favicon(&self, url: &str, _: &mut App) {
        if let Ok(url) = CString::new(url) {
            unsafe { bc::bc_page_favicon(url.as_ptr()) };
        }
    }

    fn url_site(&self, url: &str) -> Option<String> {
        crate::url_site(url)
    }

    fn day_starts(&self) -> [f64; 4] {
        let mut starts = [0.; 4];
        unsafe { platform::host_day_starts(starts.as_mut_ptr()) };
        starts
    }

    fn last_seen(&self, tab: u64) -> f64 {
        unsafe { bc::bc_tab_last_seen(tab) }
    }

    fn go_back(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_go_back(tab) };
    }

    fn go_forward(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_go_forward(tab) };
    }

    fn tab_history(&self, tab: u64, forward: bool, _: &mut App) {
        unsafe { bc::bc_tab_history(tab, forward) };
    }

    fn go_to_history(&self, tab: u64, offset: i32, _: &mut App) {
        unsafe { bc::bc_tab_go_to_history(tab, offset) };
    }

    fn open_history(&self, tab: u64, offset: i32, _: &mut App) {
        unsafe { bc::bc_tab_open_history(tab, offset) };
    }

    fn reload(&self, tab: u64, bypass_cache: bool, _: &mut App) {
        unsafe { bc::bc_tab_reload(tab, bypass_cache) };
    }

    fn clear_site(&self, tab: u64, cookies: bool, _: &mut App) {
        unsafe { bc::bc_tab_clear_site(tab, cookies) };
    }

    fn clear_site_data(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_clear_site_data(tab) };
    }

    fn set_developer_mode(&self, tab: u64, on: bool, _: &mut App) {
        unsafe { bc::bc_tab_set_developer_mode(tab, on) };
    }

    fn answer_permission(&self, tab: u64, answer: shell::Answer, _: &mut App) {
        let answer = match answer {
            shell::Answer::Allow => bc::BC_PERMISSION_ALLOW,
            shell::Answer::Block => bc::BC_PERMISSION_BLOCK,
            shell::Answer::Dismiss => bc::BC_PERMISSION_DISMISS,
        };
        unsafe { bc::bc_tab_answer_permission(tab, answer as i32) };
    }

    fn stop_agent(&self, agent: SharedString, _: &mut App) {
        agents_core::update(move |agents, cx| match browser::agents::is_task(&agent) {
            true => agents.stop_task(&agent, cx),
            false => agents.stop_agent(&agent, cx),
        });
    }

    fn task(&self, agent: SharedString, action: browser::agents::task::TaskAction, _: &mut App) {
        let window = self.window;
        agents_core::update(move |agents, cx| {
            let (opened, _) = agents.task_action(&agent, action, cx);
            if let Some(tab) = opened {
                unsafe { bc::bc_window_select(window, tab) };
            }
        });
    }

    fn keeps_picture(&self, tab: u64, url: &str, cx: &App) -> bool {
        browser::agents::global(cx)
            .is_some_and(|agents| agents.read(cx).keeps_picture_at(tab, url, cx))
    }

    fn card_pictured(
        &self,
        agent: SharedString,
        tab: u64,
        picture: Option<Arc<gpui::RenderImage>>,
        _: &mut App,
    ) {
        agents_core::update(move |agents, cx| agents.card_pictured(&agent, tab, picture, cx));
    }

    fn show_page_dialog(&self, shown: Option<shell::ShownPageDialog>, cx: &mut App) {
        if self.window != front().0 {
            return;
        }
        let Some((tab, asked, over, rests)) = shown else {
            dialog::withdraw_page(cx);
            return;
        };
        let field = |placeholder: &SharedString, text: &SharedString, secure| dialog::Field {
            placeholder: placeholder.clone(),
            text: text.clone(),
            secure,
            rows: None,
        };
        let none = SharedString::default();
        let fields = match asked.kind {
            shell::DialogKind::Prompt => vec![field(&none, &asked.text, false)],
            shell::DialogKind::SignIn => {
                let shell::SavedSignIn { username, password } =
                    asked.filled.clone().unwrap_or_default();
                vec![
                    field(&asked.username, &username, false),
                    field(&asked.password, &password, true),
                ]
            }
            _ => Vec::new(),
        };
        let question = dialog::Question {
            choice: None,
            icon: None,
            message: asked.title.clone(),
            detail: asked.message.clone(),
            list: Vec::new(),
            action: asked.accept.clone(),
            cancel: asked.cancel.clone(),
            tone: match asked.kind {
                shell::DialogKind::Leave => dialog::Tone::Destructive,
                _ => dialog::Tone::Accent,
            },
            also: None,
            fields,
            check: (!asked.check.is_empty()).then(|| asked.check.clone()),
            on_return: match asked.kind == shell::DialogKind::OpenApp {
                true => dialog::Return::Cancel,
                false => dialog::Return::Action,
            },
        };
        let window = self.window;
        let shell_of = move || {
            WINDOWS.with_borrow(|windows| {
                windows
                    .iter()
                    .find(|w| w.id == window)
                    .and_then(|w| w.shell.upgrade())
            })
        };
        let focus_pane = Rc::new(move |cx: &mut App| {
            if let Some(shell) = shell_of() {
                shell.update(cx, |shell, cx| shell.focus_dialog_pane(tab, cx));
            }
        });
        let kind = asked.kind;
        let answered = Box::new(move |reply: dialog::Reply, cx: &mut App| {
            let mut texts = reply.texts.into_iter();
            let (text, password) = match kind {
                shell::DialogKind::Prompt => (texts.next().unwrap_or_default(), String::new()),
                shell::DialogKind::SignIn => (
                    texts.next().unwrap_or_default(),
                    texts.next().unwrap_or_default(),
                ),
                _ => (String::new(), String::new()),
            };
            let reply = shell::PageReply {
                accept: reply.accept,
                text,
                password,
                checked: reply.checked,
            };
            match shell_of() {
                Some(shell) => shell.update(cx, |shell, cx| {
                    shell.answer_page_dialog(tab, asked.id, reply, cx)
                }),
                None => answer_page_dialog(tab, asked.id, reply),
            }
        });
        dialog::ask_page(
            (tab, asked.id),
            question,
            over,
            rests,
            focus_pane,
            answered,
            cx,
        );
    }

    fn answer_page_dialog(&self, tab: u64, id: u64, reply: shell::PageReply, _: &mut App) {
        answer_page_dialog(tab, id, reply);
    }

    fn show_offer(&self, tab: u64) {
        unsafe { bc::bc_tab_show_offer(tab) };
    }

    fn translation_target(&self) -> Option<SharedString> {
        crate::translate_host::target().map(SharedString::from)
    }

    fn reads_language(&self, language: &str) -> bool {
        crate::translate_host::reads(language)
    }

    fn language_name(&self, language: &str) -> SharedString {
        crate::translate_host::language_name(language).into()
    }

    fn keep_always_translated(&self, languages: &[SharedString], _: &mut App) {
        crate::translate_host::save_always(languages);
    }

    fn translate(&self, tab: u64, from: &str, to: &str, _: &mut App) {
        crate::translate_host::translate(tab, from, to);
    }

    fn use_original(&self, tab: u64, _: &mut App) {
        crate::translate_host::use_original(tab);
    }

    fn translation_settings(&self, _: &mut App) {
        crate::translate_host::open_settings();
    }

    fn stop(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_stop(tab) };
    }

    fn zoom(&self, tab: u64, step: i32, cx: &mut App) {
        if tab == 0 {
            return;
        }
        zoom_tab(self.window, tab, step, cx);
    }

    fn view_source(&self, tab: u64, _: &mut App) {
        if tab != 0 {
            unsafe { bc::bc_tab_view_source(tab) };
        }
    }

    fn save_page(&self, tab: u64, _: &mut App) {
        if tab != 0 {
            unsafe { bc::bc_tab_save_page(tab) };
        }
    }

    fn save_markdown(&self, name: &str, markdown: String, links: usize, cx: &mut App) {
        let save = move |path: std::path::PathBuf| match std::fs::write(&path, markdown) {
            Ok(()) => log!("browser: exported {links} links to {}", path.display()),
            Err(error) => log!("couldn't export to {}: {error}", path.display()),
        };
        if !cfg!(feature = "prod")
            && let Some(file) = std::env::var_os("BROWSER_EXPORT_FILE")
        {
            return save(file.into());
        }
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&home, Some(name));
        cx.foreground_executor()
            .spawn(async move {
                if let Ok(Ok(Some(path))) = chosen.await {
                    save(path);
                }
            })
            .detach();
    }

    fn close_page_menu(&self, tab: u64, command: Option<i32>, _: &mut App) {
        unsafe { bc::bc_tab_close_page_menu(tab, command.unwrap_or(0)) };
    }

    fn print(&self, tab: u64, _: &mut App) {
        if tab != 0 {
            unsafe { bc::bc_tab_print(tab) };
        }
    }

    fn devtools(&self, tab: u64, what: i32, _: &mut App) {
        if tab != 0 {
            unsafe { bc::bc_tab_devtools(tab, what) };
        }
    }

    fn task_manager(&self, _: &mut App) {
        unsafe { bc::bc_window_task_manager(self.window) };
    }

    fn start_trace(&self) -> bool {
        unsafe { bc::bc_trace_start() }
    }

    fn stop_trace(&self) {
        unsafe { bc::bc_trace_stop() };
    }

    fn trace_note(&self, stop: Option<Rc<dyn Fn(&mut App)>>, cx: &mut App) {
        let Some(stop) = stop else {
            return toast::hide_resting(cx);
        };
        let button = toast::Button {
            label: toast::Label::Text(shell::STOP.into()),
            name: "stop",
            run: Rc::new(move |_, cx| stop(cx)),
        };
        with_overlays(
            move |cx| toast::show_resting(shell::RECORDING, vec![button], cx),
            cx,
        );
    }

    fn set_menus(&self, bar: &shell::MenuBar, cx: &mut App) {
        MENUS.with_borrow_mut(|menus| menus.bar = bar.clone());
        if front().0 == self.window {
            show_menus(cx);
        }
    }

    fn set_edit_titles(&self, undo: Option<&str>, redo: Option<&str>, cx: &mut App) {
        MENUS.with_borrow_mut(|menus| {
            menus.undo = undo.map(Into::into);
            menus.redo = redo.map(Into::into);
        });
        if front().0 == self.window {
            show_menus(cx);
        }
    }

    fn set_window_title(&self, title: &str, _: &mut App) {
        let title = CString::new(title).unwrap_or_default();
        unsafe { platform::host_set_window_title(self.ui_view, title.as_ptr()) };
    }

    fn run_extension(&self, id: &str, anchor: Bounds<Pixels>, _: &mut App) -> bool {
        let Ok(id) = CString::new(id) else {
            return false;
        };
        unsafe { bc::bc_window_run_extension(self.window, id.as_ptr(), rect(anchor)) }
    }

    fn run_extension_command(&self, id: &str, name: &str, _: &mut App) -> bool {
        let (Ok(id), Ok(name)) = (CString::new(id), CString::new(name)) else {
            return false;
        };
        unsafe { bc::bc_window_run_extension_command(self.window, id.as_ptr(), name.as_ptr()) }
    }

    fn set_extension_pinned(&self, profile: u64, id: &str, pinned: bool, _: &mut App) {
        if let Ok(id) = CString::new(id) {
            unsafe { bc::bc_extension_set_pinned(profile, id.as_ptr(), pinned) };
        }
    }

    fn remove_extension(&self, profile: u64, id: &str, _: &mut App) -> bool {
        let Ok(id) = CString::new(id) else {
            return false;
        };
        unsafe { bc::bc_extension_remove(profile, id.as_ptr()) }
    }

    fn turn_on_extension(&self, profile: u64, id: &str, _: &mut App) -> bool {
        let Ok(id) = CString::new(id) else {
            return false;
        };
        unsafe { bc::bc_extension_turn_on(profile, id.as_ptr()) }
    }

    fn extension_crash_told(&self, profile: u64, id: &str, _: &mut App) {
        if let Ok(id) = CString::new(id) {
            unsafe { bc::bc_extension_crash_told(profile, id.as_ptr()) };
        }
    }

    fn open_extension_options(&self, url: &str, _: &mut App) {
        open_tab(self.window, url);
    }

    fn manage_extensions(&self, id: Option<&str>, _: &mut App) {
        match id {
            Some(id) => open_tab(self.window, &format!("chrome://extensions/?id={id}")),
            None => open_tab(self.window, "chrome://extensions"),
        }
    }

    fn add_extension(&self, _: &mut App) {
        open_tab(self.window, WEB_STORE);
    }

    fn lay_out_side_panel(&self, frame: Bounds<Pixels>, _: &mut App) {
        unsafe { bc::bc_window_set_side_panel_frame(self.window, rect(frame)) };
    }

    fn close_side_panel(&self, _: &mut App) {
        unsafe { bc::bc_window_close_side_panel(self.window) };
    }

    fn has_side_panel(&self, id: &str) -> bool {
        let Ok(id) = CString::new(id) else {
            return false;
        };
        unsafe { bc::bc_window_has_side_panel(self.window, id.as_ptr()) }
    }

    fn toggle_side_panel(&self, id: &str, _: &mut App) {
        if let Ok(id) = CString::new(id) {
            unsafe { bc::bc_window_toggle_side_panel(self.window, id.as_ptr()) };
        }
    }

    fn set_side_panel_width(&self, width: f32, _: &mut App) {
        unsafe { bc::bc_window_set_side_panel_width(self.window, width.into()) };
    }

    fn view_history(&self, _: &mut App) {
        open_tab(self.window, "chrome://history");
    }

    fn open_page(&self, url: &str, _: &mut App) {
        open_tab(self.window, url);
    }

    fn new_note(&self, space: u64, beside: Option<u64>, cx: &mut App) {
        let profile = unsafe { bc::bc_space_profile(space) };
        let url = browser::notes::new_document(&name(bc::bc_profile_notes_service, profile));
        log!(
            "browser: new note {url}{}",
            if beside.is_some() { " split" } else { "" }
        );
        match beside {
            Some(with) => {
                let window = self.window;
                cx.defer(move |cx| open_split(window, url, "", with, cx));
            }
            None => open_tab(self.window, url),
        }
    }

    fn new_board(
        &self,
        space: u64,
        id: String,
        capture: Option<Vec<u8>>,
        opened: Box<dyn FnOnce(u64, &mut App)>,
        cx: &mut App,
    ) {
        let profile = unsafe { bc::bc_space_profile(space) };
        let Some(folder) = bar_picks_host::folder(profile) else {
            return;
        };
        let window = self.window;
        let made = cx.background_spawn({
            let id = id.clone();
            async move { browser::boards::make(&folder, &id) }
        });
        cx.spawn(async move |cx| {
            if let Err(error) = made.await {
                log!("browser: new board {id} failed: {error}");
                return;
            }
            if let Some(png) = capture {
                capture_host::put_on_board(profile, &id, &png);
            }
            cx.update(|cx| {
                let tab = open_tab_behind(window, &browser::boards::url(&id), false);
                if tab == 0 {
                    return;
                }
                unsafe {
                    bc::bc_tab_set_pinned(tab, true);
                    bc::bc_window_select(window, tab);
                }
                log!("browser: new board {id} tab {tab}");
                opened(tab, cx);
            });
        })
        .detach();
    }

    fn site_search_settings(&self, _: &mut App) {
        open_tab(self.window, "chrome://settings/searchEngines");
    }

    fn clear_browsing_data(&self, _: &mut App) {
        open_tab(self.window, CLEAR_BROWSING_DATA);
    }

    fn profile_folder(&self, profile: u64) -> Option<std::path::PathBuf> {
        bar_picks_host::folder(profile)
    }

    fn load_boosts(&self, profile: u64, cx: &mut App) {
        boosts_host::load(profile, cx);
    }

    fn show_boosts(&self, changes: Vec<browser::boosts::Change>, _: &mut App) {
        boosts_host::show(changes);
    }

    fn zap(&self, tab: u64, on: bool, _: &mut App) {
        log!("browser: zap {tab} {}", if on { "on" } else { "off" });
        unsafe { bc::bc_tab_boost_zap(tab, on) };
    }

    fn arrange(
        &self,
        tab: u64,
        look: Option<&browser::boosts::arrange::Look>,
        _: &mut App,
    ) -> bool {
        let Some(look) = look else {
            log!("browser: arrange {tab} off");
            unsafe { bc::bc_tab_arrange(tab, false, std::ptr::null()) };
            return false;
        };
        let words: Vec<(CString, CString)> = (browser::boosts::arrange::KINDS.iter())
            .filter_map(|&(kind, word)| Some((CString::new(kind).ok()?, CString::new(word).ok()?)))
            .collect();
        let kinds: Vec<bc::bc_arrange_kind> = (words.iter())
            .map(|(kind, word)| bc::bc_arrange_kind {
                kind: kind.as_ptr(),
                word: word.as_ptr(),
            })
            .collect();
        let other = CString::new(browser::boosts::arrange::OTHER).unwrap_or_default();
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
        let on = unsafe { bc::bc_tab_arrange(tab, true, &look) };
        log!(
            "browser: arrange {tab} {}",
            if on { "on" } else { "refused" }
        );
        on
    }

    fn arrange_do(&self, tab: u64, ask: browser::boosts::arrange::Ask, _: &mut App) {
        use browser::boosts::arrange::Ask;
        let action = match ask {
            Ask::Outer => bc::BC_ARRANGE_DO_OUTER,
            Ask::Inner => bc::BC_ARRANGE_DO_INNER,
            Ask::Undo => bc::BC_ARRANGE_DO_UNDO,
            Ask::Hide => bc::BC_ARRANGE_DO_HIDE,
            Ask::PutBack => bc::BC_ARRANGE_DO_PUT_BACK,
            Ask::StaysOnScreen => bc::BC_ARRANGE_DO_STAYS_ON_SCREEN,
            Ask::ScrollsWithPage => bc::BC_ARRANGE_DO_SCROLLS_WITH_PAGE,
            Ask::Reset => bc::BC_ARRANGE_DO_RESET,
        };
        log!("browser: arrange {tab} {ask:?}");
        unsafe { bc::bc_tab_arrange_do(tab, action as std::os::raw::c_int) };
    }

    fn show_mini_bar(
        &self,
        shown: Option<(browser::mini_bar::Shown, browser::mini_bar::OnPress)>,
        cx: &mut App,
    ) {
        let window = self.window;
        cx.defer(move |cx| with_overlays(move |cx| browser::mini_bar::show(window, shown, cx), cx));
    }

    fn show_foot_bar(
        &self,
        bar: Option<(Bounds<Pixels>, Size<Pixels>, browser::foot_bar::Bar)>,
        cx: &mut App,
    ) {
        let window = self.window;
        cx.defer(move |cx| {
            with_overlays(
                move |cx| match bar {
                    Some((page, content, bar)) => {
                        browser::foot_bar::show(window, page, content, bar, cx)
                    }
                    None if browser::foot_bar::shown_over(cx) == Some(window) => {
                        browser::foot_bar::hide(cx)
                    }
                    None => {}
                },
                cx,
            )
        });
    }

    fn set_arrangement(&self, profile: u64, site: &str, bytes: &str) -> browser::boosts::Arranged {
        boosts_host::set_arrangement(profile, site, bytes)
    }

    fn keep_arrangement(&self, profile: u64, site: &str, bytes: &str) -> bool {
        boosts_host::keep_arrangement(profile, site, bytes)
    }

    fn edit_file(&self, path: &std::path::Path, _: &mut App) {
        boosts_host::edit_file(path);
    }

    fn show_file(&self, path: &std::path::Path, _: &mut App) {
        boosts_host::show_file(path);
    }

    fn agent_history(&self, profile: u64) -> String {
        bar_picks_host::sessions(profile)
    }

    fn set_agent_history(&self, profile: u64, text: &str) {
        bar_picks_host::set_sessions(profile, text);
    }

    fn remove_kept_threads(&self, profile: u64, _: &mut App) {
        let folder = agents_core::profile_folder(profile);
        agents_core::update(move |agents, cx| agents.remove_kept_threads_of(&folder, cx));
    }

    fn agent_answers(&self, key: &str, cx: &App) -> Vec<(String, bool)> {
        let Some(agents) = browser::agents::global(cx) else {
            return Vec::new();
        };
        (agents.read(cx).grants(key).into_iter())
            .map(|(site, may)| (site.to_string(), may))
            .collect()
    }

    fn tabs_to_hand(
        &self,
        agent: Option<&str>,
        space_in_view: u64,
        tabs: &[u64],
        cx: &App,
    ) -> Vec<u64> {
        let Some(agents) = browser::agents::global(cx) else {
            return Vec::new();
        };
        (agents.read(cx)).fits_among(agent, space_in_view, tabs, cx)
    }

    fn revoke_agent_answer(&self, key: &str, site: &str, cx: &mut App) {
        if let Some(agents) = browser::agents::global(cx) {
            agents.update(cx, |agents, cx| agents.revoke(key, Some(site), cx));
        }
    }

    fn close_other_window(&self, _: &mut App) -> bool {
        unsafe { platform::host_close_other_window() }
    }

    fn show_space(&self, space: u64, _: &mut App) {
        unsafe { bc::bc_window_show_space(self.window, space) };
    }

    fn space_tab(&self, space: u64) -> u64 {
        unsafe { bc::bc_window_space_tab(self.window, space) }
    }

    fn space_agent(&self, space: u64) -> SharedString {
        name(bc::bc_space_agent, space)
    }

    fn create_space(&self, name: &str, profile: u64, after: u64, _: &mut App) -> u64 {
        let space = create_space(name, after);
        if profile != 0 {
            unsafe { bc::bc_space_set_profile(space, profile) };
        }
        space
    }

    fn rename_space(&self, space: u64, name: &str, _: &mut App) {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_space_set_name(space, name.as_ptr()) };
    }

    fn rename_tab(&self, tab: u64, name: &str, _: &mut App) {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_tab_rename(tab, name.as_ptr()) };
    }

    fn set_icon(&self, tab: u64, icon: &str, _: &mut App) {
        let icon = CString::new(icon).unwrap_or_default();
        unsafe { bc::bc_tab_set_icon(tab, icon.as_ptr()) };
    }

    fn delete_space(&self, space: u64, _: &mut App) -> bool {
        unsafe { bc::bc_space_delete(space) }
    }

    fn move_space(&self, space: u64, after: u64, _: &mut App) {
        unsafe { bc::bc_space_move(space, after) };
    }

    fn restore_sidebar(&self, time: u64, _: &mut App) {
        unsafe { bc::bc_window_restore_sidebar(self.window, time as f64) };
    }

    fn set_space_color(&self, space: u64, color: Option<u32>, _: &mut App) {
        unsafe { bc::bc_space_set_color(space, color.is_some(), color.unwrap_or(0)) };
    }

    fn set_space_icon(&self, space: u64, icon: &str, _: &mut App) {
        let icon = CString::new(icon).unwrap_or_default();
        unsafe { bc::bc_space_set_icon(space, icon.as_ptr()) };
    }

    fn set_space_theme(&self, space: u64, theme: &str, _: &mut App) {
        let theme = CString::new(theme).unwrap_or_default();
        unsafe { bc::bc_space_set_theme(space, theme.as_ptr()) };
    }

    fn set_space_profile(&self, space: u64, profile: u64, _: &mut App) {
        unsafe { bc::bc_space_set_profile(space, profile) };
    }

    fn create_profile(&self, name: &str, _: &mut App) -> u64 {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_profile_create(name.as_ptr()) }
    }

    fn rename_profile(&self, profile: u64, name: &str, _: &mut App) {
        let name = CString::new(name).unwrap_or_default();
        unsafe { bc::bc_profile_rename(profile, name.as_ptr()) };
    }

    fn import_host(&self) -> Rc<dyn browser::import::Host> {
        Rc::new(import_host::CoreImport)
    }

    fn account_host(&self) -> Option<Rc<dyn browser::account::Host>> {
        (!env!("SYNC_SERVER").is_empty()).then(settings::browser_account)
    }

    fn delete_profile(&self, profile: u64, _: &mut App) {
        unsafe { bc::bc_profile_delete(profile) };
    }

    fn favorites_scope(&self, _: &mut App) -> shell::FavoritesScope {
        shell::FavoritesScope::from_core(unsafe { bc::bc_favorites_scope() })
    }

    fn secure_connections(&self, profile: u64) -> Option<bool> {
        let mut on = false;
        unsafe { bc::bc_profile_secure_connections(profile, &mut on) }.then_some(on)
    }

    fn set_secure_connections(&self, profile: u64, on: bool, _: &mut App) -> bool {
        unsafe { bc::bc_profile_set_secure_connections(profile, on) }
    }

    fn keeps_passkeys(&self) -> bool {
        crate::platform::keeps_passkeys()
    }

    fn context_menu(
        &self,
        items: Vec<MenuEntry>,
        at: Point<Pixels>,
        in_reveal: bool,
        look: menu::Look,
        chosen: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    ) {
        show_menu(
            self.ui_view,
            items,
            at,
            in_reveal,
            look,
            menu::picked(chosen),
            cx,
        );
    }

    fn confirm(
        &self,
        message: String,
        detail: String,
        action: &'static str,
        confirmed: Box<dyn FnOnce(&mut App)>,
        cx: &mut App,
    ) {
        let window = Some(self.window);
        with_overlays(
            move |cx| dialog::ask(window, message, detail, action, confirmed, cx),
            cx,
        );
    }

    fn tell(
        &self,
        question: dialog::Question,
        confirmed: Box<dyn FnOnce(Vec<String>, &mut App)>,
        cx: &mut App,
    ) -> bool {
        if !dialog::can_pose(cx) {
            return false;
        }
        let window = Some(self.window);
        with_overlays(move |cx| dialog::pose(window, question, confirmed, cx), cx);
        true
    }

    fn focus_ui(&self, _: &mut App) {
        focus_ui(self.window, self.view, false);
    }

    fn hold_keyboard_for_page(&self, _: &mut App) {
        focus_ui(self.window, self.view, true);
    }

    fn focus_page(&self, _: &mut App) {
        unsafe { bc::bc_window_focus_page(self.window) };
    }

    fn focus_page_end(&self, last: bool, _: &mut App) {
        unsafe { bc::bc_window_focus_page_end(self.window, last) };
    }

    fn lay_out_page(&self, frame: Bounds<Pixels>, radius: f32, _: &mut App) {
        set_page_frame(self.window, (frame, radius));
    }

    fn set_agent_page_size(&self, size: Size<Pixels>, _: &mut App) {
        unsafe {
            bc::bc_window_set_agent_page_size(
                self.window,
                f64::from(f32::from(size.width)),
                f64::from(f32::from(size.height)),
            )
        };
    }

    fn preview_page_moved(&self, page: (Bounds<Pixels>, f32), cx: &mut App) {
        let window = self.window;
        cx.defer(move |cx| link_preview::page_moved(window, page, cx));
    }

    fn set_focus_color(&self, color: u32, _: &mut App) {
        unsafe { bc::bc_window_set_focus_color(self.window, color) };
    }

    fn set_page_color(&self, color: u32, _: &mut App) {
        unsafe { bc::bc_window_set_page_color(self.window, color) };
    }

    fn set_window_light(&self, light: bool, _: &mut App) {
        unsafe { platform::host_set_window_light(self.ui_view, light) };
    }

    fn capture_look(&self, tab: u64, look: menu::Look, cx: &mut App) {
        capture::set_look(tab, look, cx);
    }

    fn set_appearance(&self, appearance: Appearance, _: &mut App) {
        give_host_appearance(appearance);
    }

    fn keep_lone_header(&self, kept: bool, _: &mut App) {
        unsafe { bc::bc_set_space_header(kept) };
    }

    fn page_moving(&self, moving: bool, _: &mut App) {
        unsafe { bc::bc_window_page_moving(self.window, moving) };
    }

    fn set_page_scale(&self, scale: f32, _: &mut App) {
        unsafe { bc::bc_window_set_page_scale(self.window, f64::from(scale)) };
    }

    fn set_pane_corner(&self, left: f32, right: f32, top: f32, _: &mut App) {
        let (left, right, top) = (f64::from(left), f64::from(right), f64::from(top));
        unsafe { platform::host_set_pane_corner(self.ui_view, left, right, top) };
    }

    fn show_window_buttons(&self, shown: bool, _: &mut App) {
        unsafe { platform::host_show_window_buttons(self.ui_view, shown) };
    }

    fn set_sidebar_right(&self, right: bool, _: &mut App) {
        unsafe { platform::host_set_sidebar_right(self.ui_view, right) };
    }

    fn little_drawn(&self, _: &mut App) {
        unsafe { platform::host_grow_little_window(self.ui_view) };
    }

    #[cfg(target_os = "macos")]
    fn window_button_geometry(&self, _: &mut App) -> Option<browser::shell::WindowButtonGeometry> {
        let (mut centres, mut y, mut diameter) = ([0f64; 3], 0f64, 0f64);
        let read = unsafe {
            platform::host_window_buttons(self.ui_view, centres.as_mut_ptr(), &mut y, &mut diameter)
        };
        read.then(|| browser::shell::WindowButtonGeometry {
            centres: centres.map(|x| x as f32),
            y: y as f32,
            diameter: diameter as f32,
        })
    }

    fn toggle_full_screen(&self, _: &mut App) {
        match cfg!(target_os = "macos") {
            true => unsafe { platform::host_press_window_button(self.ui_view, 2) },
            false => unsafe { bc::bc_window_toggle_full_screen(self.window) },
        }
    }

    fn press_window_button(&self, button: WindowButton, _: &mut App) {
        if cfg!(target_os = "windows")
            && matches!(button, WindowButton::Zoom)
            && self.window_full_screen()
        {
            unsafe { bc::bc_window_toggle_full_screen(self.window) };
            return;
        }
        let button = match button {
            WindowButton::Close => 0,
            WindowButton::Minimize => 1,
            WindowButton::Zoom => 2,
        };
        unsafe { platform::host_press_window_button(self.ui_view, button) };
    }

    fn set_on_top(&self, on: bool, _: &mut App) {
        unsafe { platform::host_set_window_on_top(self.ui_view, on) };
    }

    fn can_stay_on_top(&self) -> bool {
        #[cfg(target_os = "linux")]
        return frames::stays_on_top();
        #[cfg(not(target_os = "linux"))]
        return true;
    }

    fn start_window_move(&self, _: &mut App) {
        #[cfg(target_os = "windows")]
        unsafe {
            platform::host_start_window_move(self.ui_view)
        };
        #[cfg(not(target_os = "windows"))]
        unsafe {
            bc::bc_window_start_move(self.window)
        };
        #[cfg(target_os = "linux")]
        crate::drive::window_move_asked();
    }

    fn start_window_resize(&self, right: bool, _: &mut App) {
        #[cfg(target_os = "linux")]
        unsafe {
            bc::bc_window_start_resize(self.window, right)
        };
        #[cfg(not(target_os = "linux"))]
        let _ = right;
    }

    fn window_maximized(&self) -> bool {
        #[cfg(target_os = "windows")]
        return unsafe { platform::host_window_maximized(self.ui_view) };
        #[cfg(not(target_os = "windows"))]
        return cfg!(target_os = "linux") && unsafe { bc::bc_window_is_maximized(self.window) };
    }

    fn window_tiled(&self) -> bool {
        cfg!(target_os = "linux")
            && crate::bc_api::window_is_tiled().is_some_and(|tiled| unsafe { tiled(self.window) })
    }

    fn window_translucent(&self) -> bool {
        #[cfg(target_os = "linux")]
        return unsafe {
            let (mut width, mut height) = (0., 0.);
            !bc::bc_window_wayland_surface(self.window, &mut width, &mut height).is_null()
        };
        #[cfg(not(target_os = "linux"))]
        return false;
    }

    fn window_full_screen(&self) -> bool {
        cfg!(any(target_os = "linux", target_os = "windows"))
            && unsafe { bc::bc_window_is_full_screen(self.window) }
    }

    fn show_reveal(&self, width: f32, _: &mut App) {
        unsafe { platform::host_show_reveal(self.ui_view, width.into()) };
    }

    fn hide_reveal(&self, _: &mut App) {
        unsafe { platform::host_hide_reveal(self.ui_view) };
    }

    fn option_reveals_sidebar(&self) -> bool {
        unsafe { bc::bc_option_reveals_sidebar() }
    }

    fn saved_sidebar_width(&self) -> Option<f32> {
        let width = unsafe { bc::bc_window_sidebar_width(self.window) };
        (width > 0.).then_some(width as f32)
    }

    fn set_sidebar_width(&self, width: f32, _: &mut App) {
        unsafe { bc::bc_window_set_sidebar_width(self.window, width.into()) };
    }

    fn kept(&self) -> String {
        crate::bc_api::read_kept(self.window)
    }

    fn keep(&self, text: &str) {
        crate::bc_api::write_kept(self.window, text);
    }

    fn node_key(&self, id: u64) -> Option<String> {
        crate::bc_api::key_of(id)
    }

    fn key_node(&self, key: &str) -> Option<u64> {
        crate::bc_api::node_of(key)
    }

    fn detent(&self, _: &mut App) {
        if unsafe { bc::bc_haptics() } {
            unsafe { platform::host_detent() };
        }
    }

    fn watch_control(&self, _: &mut App) {
        unsafe { platform::host_watch_control(control_released) };
    }

    fn copy(&self, text: &str, cx: &mut App) {
        #[cfg(target_os = "linux")]
        system::copy(text, cx);
        #[cfg(not(target_os = "linux"))]
        {
            _ = cx;
            let text = CString::new(text.replace('\0', "")).unwrap_or_default();
            unsafe { platform::host_copy(text.as_ptr()) };
        }
    }

    fn pasted(&self, cx: &mut App, done: browser::clipboard::Done) {
        #[cfg(target_os = "linux")]
        browser::clipboard::read_text(cx, done);
        #[cfg(not(target_os = "linux"))]
        {
            let length = unsafe { platform::host_paste(std::ptr::null_mut(), 0) };
            let mut text = vec![0u8; length.saturating_add(1)];
            unsafe { platform::host_paste(text.as_mut_ptr().cast(), text.len()) };
            text.truncate(length);
            let text =
                Some(String::from_utf8_lossy(&text).into_owned()).filter(|text| !text.is_empty());
            cx.defer(move |cx| done(text, cx));
        }
    }

    fn open_elsewhere(&self, url: &str, _: &mut App) {
        if let Ok(url) = CString::new(url) {
            unsafe { platform::host_open_elsewhere(url.as_ptr()) };
        }
    }

    fn can_use_system_engine(&self) -> bool {
        unsafe { bc::bc_system_engine_available() }
    }

    fn use_system_engine(&self, tab: u64, _: &mut App) {
        use_system_engine(tab);
    }

    fn leave_system_engine(&self, tab: u64, _: &mut App) {
        leave_system_engine(tab);
    }

    fn close_media_note(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_close_media_note(tab) };
    }

    fn widevine(&self) -> Widevine {
        Widevine::from_core(unsafe { bc::bc_widevine() })
    }

    fn download_widevine(&self, _: &mut App) {
        unsafe { bc::bc_widevine_download() };
    }

    fn restart(&self, cx: &mut App) {
        restart_browser(cx);
    }

    fn safe_start(&self) -> bool {
        crate::safe_start_host::held()
    }

    fn ad_blocking(&self) -> bool {
        unsafe { bc::bc_ad_blocking() }
    }

    fn playready_needs(&self) -> shell::PlayReady {
        shell::PlayReady::from_core(unsafe { bc::bc_playready_needs() })
    }

    fn share_services(&self, url: &str) -> Vec<SharedString> {
        unsafe extern "C" fn each(context: *mut c_void, name: *const c_char) {
            let names = unsafe { &mut *(context as *mut Vec<SharedString>) };
            names.push(
                unsafe { CStr::from_ptr(name) }
                    .to_string_lossy()
                    .into_owned()
                    .into(),
            );
        }
        let mut names: Vec<SharedString> = Vec::new();
        if let Ok(url) = CString::new(url) {
            let context = &mut names as *mut Vec<SharedString> as *mut c_void;
            unsafe { platform::host_share_services(url.as_ptr(), each, context) };
        }
        names
    }

    fn share(&self, url: &str, title: &str, service: usize, _: &mut App) {
        if let (Ok(url), Ok(title)) = (CString::new(url), CString::new(title)) {
            unsafe { platform::host_share_with(url.as_ptr(), title.as_ptr(), service) };
        }
    }

    fn has_share_sheet(&self) -> bool {
        has_share_sheet()
    }

    fn show_share_sheet(&self, tab: u64, url: &str, title: &str, at: Point<Pixels>, cx: &mut App) {
        if let Some(window) = tab_window(tab, cx) {
            share_page(&window, url, title, Bounds::new(at, Size::default()));
        }
    }

    fn toast(&self, text: &str, key: Option<(&str, &str)>, time: Duration, cx: &mut App) {
        let text = text.to_string();
        let key = key.map(|(keys, what)| (keys.to_string(), what.to_string()));
        let show = move |cx: &mut App| {
            let key = key
                .as_ref()
                .map(|(keys, what)| (keys.as_str(), what.as_str()));
            toast::show(&text, key, time, cx)
        };
        with_overlays(show, cx);
    }

    fn toast_share(
        &self,
        text: &str,
        share: Rc<dyn Fn(Point<Pixels>, &mut App)>,
        time: Duration,
        cx: &mut App,
    ) {
        let text = text.to_string();
        let show = move |cx: &mut App| {
            let button = toast::Button {
                label: toast::Label::Glyph("icons/share.svg"),
                name: "share",
                run: share,
            };
            toast::show_copied(&text, vec![button], time, cx)
        };
        with_overlays(show, cx);
    }

    fn share_from_toast(&self, url: &str, title: &str, at: Point<Pixels>, _: &mut App) {
        let (Ok(url), Ok(title)) = (CString::new(url), CString::new(title)) else {
            return;
        };
        let (x, y) = (f64::from(at.x), f64::from(at.y));
        let view = TOAST_VIEW.get();
        unsafe { platform::host_share(view, x, y, 1., 1., url.as_ptr(), title.as_ptr()) };
    }

    fn toast_undo(&self, text: &str, undo: Rc<dyn Fn(&mut App)>, time: Duration, cx: &mut App) {
        let text = text.to_string();
        with_overlays(move |cx| toast::show_undo(&text, undo, time, cx), cx);
    }

    fn hide_undo_toast(&self, cx: &mut App) {
        toast::hide_undo(cx);
    }

    fn undo_toast_showing(&self, cx: &App) -> bool {
        toast::offers_undo(cx)
    }

    fn in_front(&self) -> bool {
        front().0 == self.window
    }

    fn toast_button(
        &self,
        text: &str,
        (label, name): (&'static str, &'static str),
        run: Rc<dyn Fn(&mut App)>,
        time: Duration,
        cx: &mut App,
    ) {
        let text = text.to_string();
        let button = toast::Button {
            label: toast::Label::Text(label.into()),
            name,
            run: Rc::new(move |_, cx| run(cx)),
        };
        with_overlays(
            move |cx| toast::show_with_buttons(&text, vec![button], time, cx),
            cx,
        );
    }

    fn enter_full_screen(&self, cx: &mut App) -> bool {
        #[cfg(target_os = "macos")]
        {
            let _ = cx;
            unsafe { platform::host_enter_full_screen(self.ui_view) }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let already = self.window_full_screen();
            let window = self.window;
            if !already {
                cx.defer(move |_| {
                    unsafe { bc::bc_window_toggle_full_screen(window) };
                    let now = unsafe { bc::bc_window_is_full_screen(window) };
                    log!(
                        "browser: window {window} asked for full screen, now {}",
                        now as u8
                    );
                });
            }
            already
        }
    }

    #[cfg(target_os = "macos")]
    fn full_screen_now(&self) -> bool {
        unsafe { platform::host_window_full_screen(self.ui_view) }
    }

    #[cfg(target_os = "macos")]
    fn on_active_space(&self) -> bool {
        unsafe { platform::host_window_on_active_space(self.ui_view) }
    }

    fn full_screen_note(&self, shown: bool, cx: &mut App) {
        match shown {
            true => with_overlays(toast::show_full_screen, cx),
            false => toast::hide_full_screen(cx),
        }
    }

    fn hang_note(&self, tab: u64, shown: bool, cx: &mut App) {
        if !shown {
            toast::hide_held(tab, cx);
            return;
        }
        let button = |label: &str, name, run: fn(u64)| toast::Button {
            label: toast::Label::Text(label.to_owned().into()),
            name,
            run: Rc::new(move |_, _| run(tab)),
        };
        let buttons = vec![
            button(shell::WAIT, "wait", |tab| unsafe { bc::bc_tab_wait(tab) }),
            button(shell::RELOAD, "reload", |tab| unsafe {
                bc::bc_tab_reload(tab, false)
            }),
        ];
        with_overlays(
            move |cx| toast::show_held(shell::NOT_RESPONDING, buttons, tab, cx),
            cx,
        );
    }

    fn tooltip(&self, tip: Option<(tooltip::Tip, tooltip::Anchor)>, cx: &mut App) {
        match tip {
            Some((tip, anchor)) => tooltip::hover(self.window, tip, anchor, cx),
            None => tooltip::dismiss(cx),
        }
    }

    fn link_cards(&self) -> bool {
        crate::link_cards::on()
    }

    fn link_card(&self, tab: u64) -> u64 {
        crate::link_cards::ask(tab)
    }

    fn link_target(
        &self,
        plate: Option<(link_target::Plate, Bounds<Pixels>, link_target::Side)>,
        cx: &mut App,
    ) {
        match plate {
            Some((plate, frame, side)) => link_target::show(self.window, plate, frame, side, cx),
            None => link_target::hide(cx),
        }
    }

    fn command_bar(
        &self,
        editing: Option<(u64, SharedString)>,
        shown: Vec<SharedString>,
        tabs: Vec<BarTab>,
        field: Option<Bounds<Pixels>>,
        cx: &mut App,
    ) {
        _ = (shown, tabs, field);
        let window = self.window;
        cx.defer(move |cx| {
            with_overlays(move |cx| _ = crate::woven2::field(window, editing, cx), cx);
        });
    }

    fn ask_field(&self, cx: &mut App) {
        let window = self.window;
        cx.defer(move |cx| {
            with_overlays(
                move |cx| {
                    _ = crate::woven2::field_in(window, None, woven_ui::field::FieldMode::Ask, cx)
                },
                cx,
            );
        });
    }

    fn toggle_woven_sidebar(&self, cx: &mut App) -> bool {
        crate::woven2::toggle_sidebar(self.window, cx)
    }

    fn woven_active(&self) -> bool {
        crate::woven2::active(self.window)
    }

    fn woven_sidebar_visible(&self, cx: &App) -> bool {
        crate::woven2::sidebar_visible(self.window, cx)
    }

    fn open_downloads(&self, cx: &mut App) -> bool {
        crate::woven2::open_downloads(self.window, cx)
    }

    fn split_bar(&self, with: u64, _: Bounds<Pixels>, _: Bounds<Pixels>, cx: &mut App) {
        crate::woven2::split_field(self.window, with, cx);
    }

    fn files_available(&self, _: &App) -> bool {
        browser::agents::wall::available().is_ok()
    }

    fn field_window_typing(&self, cx: &mut App) -> bool {
        offer::typing(self.window, cx) || boost_editor::typing(cx)
    }

    fn app_active(&self) -> bool {
        #[cfg(target_os = "linux")]
        return needs_you::app_active();
        #[cfg(not(target_os = "linux"))]
        unsafe {
            platform::host_app_active()
        }
    }

    fn page_has_keyboard(&self, _: &App) -> Option<bool> {
        #[cfg(target_os = "linux")]
        return Some(unsafe { !bc::bc_window_keyboard_is_ui(self.window) });
        #[cfg(not(target_os = "linux"))]
        None
    }

    fn find(&self, tab: u64, cx: &mut App) {
        let window = self.window;
        unsafe { bc::bc_tab_find_open(tab, std::ptr::null_mut(), 0) };
        crate::woven2::find(window, tab, cx);
    }

    fn site_controls(
        &self,
        tab: u64,
        place: site_controls::Place,
        window: gpui::Size<Pixels>,
        favicon: Option<std::sync::Arc<gpui::Image>>,
        extensions: Vec<site_controls::Extension>,
        profiles: Option<site_controls::Profiles>,
        cx: &mut App,
    ) {
        if crate::woven2::open_site_controls(self.window, tab, cx) {
            return;
        }
        with_overlays(
            move |cx| site_controls::show(tab, place, window, favicon, extensions, profiles, cx),
            cx,
        );
    }

    fn site_controls_extensions(
        &self,
        tab: u64,
        extensions: Vec<site_controls::Extension>,
        cx: &mut App,
    ) {
        site_controls::set_extensions(tab, extensions, cx);
    }

    fn capture(
        &self,
        tab: u64,
        frame: Bounds<Pixels>,
        radius: f32,
        full_page: bool,
        press: Option<Point<Pixels>>,
        library: bool,
        look: menu::Look,
        cx: &mut App,
    ) {
        with_overlays(
            move |cx| match full_page {
                true => capture::full_page(tab, cx),
                false => capture::start(tab, frame, radius, library, look, press, cx),
            },
            cx,
        );
    }

    fn capture_portrait(
        &self,
        tab: u64,
        frame: Bounds<Pixels>,
        radius: f32,
        background: capture::portrait::Background,
        cx: &mut App,
    ) {
        settings::save_portrait_background(background);
        with_overlays(
            move |cx| capture::portrait(tab, frame, radius, background, cx),
            cx,
        );
    }

    fn desktop_picture_offered(&self) -> bool {
        cfg!(any(target_os = "macos", target_os = "windows"))
    }

    fn page_picture(&self, tab: u64, request: u64, _: &mut App) {
        unsafe { bc::bc_tab_picture(tab, request, 0, 0) };
    }

    fn tab_switcher(&self, ask: browser::tab_switcher::Ask, cx: &mut App) {
        browser::tab_switcher::ask(ask, cx);
    }

    fn fetch_recent(&self, tab: u64, _: &mut App) {
        recent_host::fetch(self.window, tab);
    }

    fn broom(&self) -> Option<shell::Broom> {
        broom_host::shown(self.window)
    }

    fn start_broom(&self, cx: &mut App) {
        broom_host::start(self.window, cx);
    }

    fn window(&self) -> u64 {
        self.window
    }

    fn shown_now(&self) -> u64 {
        unsafe { bc::bc_window_selected(self.window) }
    }

    fn find_next(&self, tab: u64, forward: bool, cx: &mut App) {
        crate::woven2::find_next(self.window, tab, forward, cx);
    }

    fn jump_to_selection(&self, tab: u64, _: &mut App) {
        if tab != 0 {
            unsafe { bc::bc_tab_jump_to_selection(tab) };
        }
    }

    fn settings(&self, cx: &mut App) {
        settings::show(cx);
    }

    fn off_limits(&self, cx: &mut App) {
        settings::show_room(woven_ui::settings::SettingsRoom::Threads, cx);
    }

    fn agents_settings(&self, cx: &mut App) {
        settings::show_room(woven_ui::settings::SettingsRoom::Providers, cx);
    }

    fn keep_sidebar_right(&self, right: bool, cx: &mut App) {
        settings::set_sidebar_right(right, cx);
    }

    fn shortcuts(&self, cx: &mut App) {
        settings::show_room(woven_ui::settings::SettingsRoom::Shortcuts, cx);
    }

    fn about(&self, cx: &mut App) {
        settings::show_room(woven_ui::settings::SettingsRoom::About, cx);
    }

    fn updates(&self) -> bool {
        updates_available()
    }

    fn check_for_updates(&self, cx: &mut App) {
        check_for_updates(cx);
    }

    fn import(&self, cx: &mut App) {
        settings::show_import(cx);
    }

    fn passwords(&self, space: u64, cx: &mut App) {
        let profile = unsafe { bc::bc_space_profile(space) };
        settings::show_passwords(Some(profile).filter(|&profile| profile != 0), cx);
    }

    fn show_autofill(&self, tab: u64, logins: bool) -> bool {
        let shown = unsafe { bc::bc_tab_show_autofill(tab, logins) };
        log!(
            "browser: autofill {tab} {}",
            if shown { "dropdown" } else { "no field" }
        );
        shown
    }

    fn crash_reports(&self, _: &App) -> Option<bool> {
        let offered = !settings::crash_reports_collector().is_empty();
        offered.then(|| unsafe { bc::bc_send_crash_reports() })
    }

    fn set_crash_reports(&self, on: bool, cx: &mut App) {
        settings::set_send_crash_reports(on, cx);
    }

    fn threads(&self, cx: &App) -> Option<bool> {
        Some(browser::agents::global(cx).is_some_and(|agents| agents.read(cx).threads()))
    }

    fn set_threads(&self, on: bool, cx: &mut App) {
        agents_core::start(cx);
        if let Some(agents) = browser::agents::global(cx) {
            agents.update(cx, |agents, cx| agents.set_threads(on, cx));
        }
    }

    fn start_agents(&self, cx: &mut App) {
        agents_core::start_now(cx);
    }

    fn daily_count(&self, _: &App) -> Option<bool> {
        crate::daily_count_host::named().then(crate::daily_count_host::on)
    }

    fn set_daily_count(&self, on: bool, cx: &mut App) {
        crate::daily_count_host::set_on(on, cx);
    }

    fn new_window(&self, cx: &mut App) {
        let id = self.window;
        let asked = Instant::now();
        cx.defer(move |cx| {
            let from = WINDOWS.with_borrow(|windows| {
                let this = windows.iter().find(|w| w.id == id && w.regular());
                this.or_else(|| windows.iter().find(|w| w.regular()))
                    .cloned()
            });
            if from.is_some()
                && let Some(opened) = open_window(from, None, cx)
            {
                open_bar_when_shown(id, opened, asked, cx);
            }
        });
    }

    fn drag_tab(&self, tab: u64, row: Bounds<Pixels>, grab: Point<f32>, _: &mut App) -> bool {
        let Some(ui_view) = ui_view_of(self.window) else {
            return false;
        };
        let [x, y, width, height] = [row.origin.x, row.origin.y, row.size.width, row.size.height]
            .map(|n| f64::from(f32::from(n)));
        unsafe {
            platform::host_drag_tab(
                ui_view,
                tab,
                x,
                y,
                width,
                height,
                grab.x.into(),
                grab.y.into(),
                tab_drag_ended,
            )
        }
    }

    fn show_in_window(&self, window: u64, tab: u64, cx: &mut App) {
        cx.defer(move |_| {
            if WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == window)) {
                unsafe { bc::bc_window_select(window, tab) };
            }
        });
    }

    fn tab_to_new_window(&self, tab: u64, at: Option<Point<f32>>, grab: Point<f32>, cx: &mut App) {
        let id = self.window;
        cx.defer(move |cx| {
            let from = WINDOWS.with_borrow(|windows| {
                (windows.iter())
                    .find(|w| w.id == id && w.regular())
                    .cloned()
            });
            let Some(from) = from else {
                return;
            };
            let bounds = at.and_then(|at| {
                let (mut x, mut y, mut width, mut height) = (0., 0., 0., 0.);
                unsafe {
                    platform::host_window_frame(
                        from.ui_view,
                        &mut x,
                        &mut y,
                        &mut width,
                        &mut height,
                    )
                }
                .then(|| bc::bc_rect {
                    x: f64::from(at.x - grab.x),
                    y: f64::from(at.y - grab.y),
                    width,
                    height,
                })
            });
            let Some(new) = open_window_at(Some(from), bounds, cx) else {
                return;
            };
            unsafe { bc::bc_window_select(new, tab) };
            log!("browser: window {new} took {tab} from window {id}");
            update_window_in(new, cx, |shell, cx| shell.came_by_window_drag(tab, id, cx));
        });
    }

    fn screen_point(&self, at: Point<f32>) -> Option<Point<f32>> {
        let (mut x, mut y, mut width, mut height) = (0., 0., 0., 0.);
        unsafe {
            platform::host_window_frame(self.ui_view, &mut x, &mut y, &mut width, &mut height)
        }
        .then(|| gpui::point(x as f32 + at.x, y as f32 + at.y))
    }

    fn tab_window(&self, tab: u64) -> u64 {
        unsafe { bc::bc_tab_window(tab) }
    }

    fn windows(&self) -> Vec<shell::OpenWindow> {
        let ids: Vec<u64> = WINDOWS.with_borrow(|windows| {
            (windows.iter())
                .filter(|window| window.regular())
                .map(|window| window.id)
                .collect()
        });
        (ids.into_iter())
            .map(|id| shell::OpenWindow {
                id,
                space: unsafe { bc::bc_window_space(id) },
                selected: unsafe { bc::bc_window_selected(id) },
            })
            .collect()
    }

    fn move_tab_to_window(&self, tab: u64, window: u64, cx: &mut App) {
        let from = self.window;
        cx.defer(move |cx| {
            if !WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == window && w.regular()))
            {
                return;
            }
            unsafe {
                bc::bc_window_select(window, tab);
                bc::bc_window_activate(window);
            }
            log!("browser: window {window} took {tab} from window {from}");
            update_window_in(window, cx, |shell, cx| {
                shell.came_by_window_move(tab, from, cx)
            });
        });
    }

    fn close_window_by_id(&self, window: u64, cx: &mut App) {
        cx.spawn(async move |_| {
            if WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == window && w.regular()))
            {
                unsafe { bc::bc_window_close(window) };
            }
        })
        .detach();
    }

    fn show_window(&self, window: u64, cx: &mut App) {
        cx.defer(move |_| {
            if WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == window && w.regular()))
            {
                unsafe { bc::bc_window_activate(window) };
            }
        });
    }

    fn is_default_browser(&self) -> bool {
        unsafe { platform::host_is_default_browser() }
    }

    fn make_default_browser(&self, _: &mut App) {
        unsafe { platform::host_make_default_browser(settings::default_browser_answered) };
    }

    fn setting(&self, space: u64, setting: shell::Setting, _: &App) -> Option<bool> {
        match setting {
            shell::Setting::RestoreWindows => Some(unsafe { bc::bc_restore_windows() }),
            shell::Setting::AdBlocking => Some(unsafe { bc::bc_ad_blocking() }),
            shell::Setting::SavePasswords => {
                let (profile, mut offers) = (unsafe { bc::bc_space_profile(space) }, false);
                let what = bc::BC_SAVE_PASSWORDS as i32;
                unsafe { bc::bc_profile_offers_to_save(profile, what, &mut offers) }
                    .then_some(offers)
            }
        }
    }

    fn set_setting(&self, space: u64, setting: shell::Setting, on: bool, _: &mut App) {
        match setting {
            shell::Setting::RestoreWindows => unsafe { bc::bc_set_restore_windows(on) },
            shell::Setting::AdBlocking => unsafe { bc::bc_set_ad_blocking(on) },
            shell::Setting::SavePasswords => unsafe {
                let profile = bc::bc_space_profile(space);
                bc::bc_profile_set_offers_to_save(profile, bc::BC_SAVE_PASSWORDS as i32, on);
            },
        }
    }

    fn set_archive_after(&self, space: u64, seconds: f64, _: &mut App) {
        let profile = unsafe { bc::bc_space_profile(space) };
        if !unsafe { bc::bc_profile_set_archive_after(profile, seconds) } {
            unsafe { bc::bc_set_archive_after(seconds) };
        }
    }

    fn search_engines(&self, space: u64) -> (Vec<(SharedString, SharedString)>, SharedString) {
        settings::search_engines(unsafe { bc::bc_space_profile(space) }).unwrap_or_default()
    }

    fn set_search_engine(&self, space: u64, keyword: &str, name: &str, _: &mut App) {
        settings::set_search_engine(unsafe { bc::bc_space_profile(space) }, keyword, name);
    }

    fn welcome(&self, cx: &mut App) {
        let shell = WINDOWS.with_borrow(|windows| {
            (windows.iter())
                .find(|each| each.id == self.window)
                .map(|each| each.shell.clone())
        });
        if let Some(browser) =
            shell.and_then(|shell| shell.read_with(cx, |shell, _| shell.browser()).ok())
        {
            crate::open_woven_onboarding(self.window, browser, cx);
        }
    }

    fn new_private_window(&self, cx: &mut App) {
        let id = self.window;
        let asked = Instant::now();
        cx.defer(move |cx| {
            let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).cloned());
            let profile = unsafe { bc::bc_space_profile(bc::bc_window_space(id)) };
            if from.is_some()
                && profile != 0
                && let Some(opened) = open_window(from, Some(Own::Private(profile)), cx)
            {
                open_bar_when_shown(id, opened, asked, cx);
            }
        });
    }

    fn new_blank_window(&self, cx: &mut App) {
        let id = self.window;
        cx.defer(move |cx| {
            let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).cloned());
            let profile = unsafe { bc::bc_space_profile(bc::bc_window_space(id)) };
            if from.is_some() && profile != 0 {
                open_window(from, Some(Own::Blank(profile)), cx);
            }
        });
    }

    fn move_out_of_blank(&self, tab: u64, space: u64, cx: &mut App) {
        let id = self.window;
        cx.defer(move |_| {
            let Some(main) = main_window_for(space) else {
                return;
            };
            unsafe {
                if bc::bc_window_space(main) != space {
                    bc::bc_window_show_space(main, space);
                }
                bc::bc_tab_move_to_space(tab, space);
                bc::bc_window_select(main, tab);
            }
            log!("browser: blank window {id} moved {tab} to window {main} space {space}");
        });
    }

    fn new_little_window(&self, home: u64, cx: &mut App) {
        let id = self.window;
        cx.defer(move |cx| {
            let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).cloned());
            if let Some(from) = from {
                open_little(from, home, cx);
            }
        });
    }

    fn open_tab_in_little(&self, tab: u64, cx: &mut App) {
        let id = self.window;
        cx.defer(move |cx| {
            let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).cloned());
            let Some(little) = from.and_then(|from| open_little(from, 0, cx)) else {
                return;
            };
            if unsafe { bc::bc_window_take_tab(little, tab) } == 0 {
                log!("browser: little window {little} refused {tab}");
                unsafe { bc::bc_window_close(little) };
                return;
            }
            log!("browser: little window {little} took {tab} from window {id}");
        });
    }

    fn open_in_main_window(&self, tab: u64, space: u64, cx: &mut App) {
        let id = self.window;
        cx.defer(move |_| {
            let Some(main) = main_window_for(space) else {
                log!("browser: little window {id} has no main window for {tab}");
                return;
            };
            let space = little_home(space, main);
            crate::sign_in_close::link_tab_left(tab);
            unsafe {
                if bc::bc_window_space(main) != space {
                    bc::bc_window_show_space(main, space);
                }
                bc::bc_tab_move_to_space(tab, space);
            }
            let today = unsafe {
                let count = bc::bc_space_today(space, std::ptr::null_mut(), 0);
                let mut today = vec![0; count];
                let count = bc::bc_space_today(space, today.as_mut_ptr(), today.len());
                today.truncate(count);
                today
            };
            let moved = if today.contains(&tab) {
                tab
            } else {
                today.first().copied().unwrap_or(0)
            };
            if moved == 0 {
                log!("browser: little window {id} couldn't put {tab} in space {space}");
                return;
            }
            unsafe {
                bc::bc_window_select(main, moved);
                bc::bc_window_activate(main);
            }
            let copied = if moved == tab {
                String::new()
            } else {
                format!(" as {moved}")
            };
            log!("browser: little window {id} put {tab} in window {main} space {space}{copied}");
            unsafe { bc::bc_window_close(id) };
        });
    }

    fn little_profile(&self, profile: u64, url: &str, cx: &mut App) {
        let (id, url) = (self.window, url.to_string());
        cx.defer(move |cx| {
            little_sites_host::remember(&url, profile);
            let own = unsafe { bc::bc_space_profile(bc::bc_window_space(id)) };
            if profile == own || url.is_empty() {
                log!("browser: little window {id} keeps profile {profile}");
                return;
            }
            let window =
                WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).cloned());
            let Some(window) = window else {
                return;
            };
            let own_home = window.little.unwrap_or(0);
            let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).cloned());
            let home = home_in_profile(own_home, profile);
            let Some(opened) = home.and_then(|home| open_little(from.unwrap_or(window), home, cx))
            else {
                log!("browser: little window {id} has no Space in profile {profile}");
                return;
            };
            let tab = open_tab_behind(opened, &url, false);
            if tab != 0 {
                unsafe { bc::bc_window_select(opened, tab) };
            }
            log!("browser: little window {id} reopened {url} in profile {profile} as {opened}");
            unsafe { bc::bc_window_close(id) };
        });
    }

    fn close_window(&self, cx: &mut App) {
        let id = self.window;
        cx.spawn(async move |_| {
            if WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == id)) {
                unsafe { bc::bc_window_close(id) };
            }
        })
        .detach();
    }

    fn quit(&self, cx: &mut App) {
        cx.defer(save_launch_picture);
        if !unsafe { bc::bc_warn_before_quitting() } || front().1.is_null() {
            return cx.defer(|_| quit_because("the user's Quit, which had nothing to ask"));
        }
        let question = dialog::Question {
            choice: None,
            icon: None,
            message: concat!("Quit ", env!("PRODUCT_NAME"), "?").into(),
            detail: "".into(),
            list: Vec::new(),
            action: "Quit".into(),
            cancel: "Cancel".into(),
            tone: dialog::Tone::Accent,
            also: Some((
                "Quit, and don’t ask again".into(),
                Box::new(|_| {
                    log!("browser: warn before quitting off");
                    unsafe { bc::bc_set_warn_before_quitting(false) };
                    quit_because("the user's Quit, answered");
                }),
            )),
            fields: Vec::new(),
            check: None,
            on_return: dialog::Return::Action,
        };
        let quit = Box::new(|_: Vec<String>, _: &mut App| {
            quit_because("the user's Quit, answered");
        });
        with_overlays(move |cx| dialog::pose(None, question, quit, cx), cx);
    }
}

impl Navigator for Engine {
    fn open_url(&self, url: &str, _: &mut App) {
        open_tab(self.window, url);
    }

    fn new_tab(&self, cx: &mut App) {
        if let Some(shell) = shell_with_view(self.ui_view).upgrade() {
            shell.update(cx, |shell, cx| shell.run(Command::NewTab, "ui2", cx));
        }
    }

    fn select_tab(&self, tab: u64, cx: &mut App) {
        let shown = (shell_with_view(self.ui_view).upgrade())
            .is_some_and(|shell| shell.update(cx, |shell, cx| shell.script_select(tab, cx)));
        if !shown {
            Browser::select(self, tab, cx);
        }
    }

    fn close_tab(&self, tab: u64, cx: &mut App) {
        let tabs = self.snapshot_tabs_and_spaces(cx);
        let address = |tab: u64| -> SharedString {
            tabs.tab(tab)
                .map_or_else(SharedString::default, |tab| tab.url.clone().into())
        };
        Browser::close(self, tab, false, &address, cx);
    }

    fn select_space(&self, space: u64, cx: &mut App) {
        let shown = (shell_with_view(self.ui_view).upgrade())
            .is_some_and(|shell| shell.update(cx, |shell, cx| shell.script_show_space(space, cx)));
        if !shown {
            Browser::show_space(self, space, cx);
        }
    }

    fn reload(&self, tab: u64, cx: &mut App) {
        Browser::reload(self, tab, false, cx);
    }

    fn stop_loading(&self, tab: u64, cx: &mut App) {
        Browser::stop(self, tab, cx);
    }

    fn go_back(&self, tab: u64, cx: &mut App) {
        Browser::go_back(self, tab, cx);
    }

    fn go_forward(&self, tab: u64, cx: &mut App) {
        Browser::go_forward(self, tab, cx);
    }

    fn find_in_page(&self, tab: u64, cx: &mut App) {
        Browser::find(self, tab, cx);
    }

    fn toggle_devtools(&self, tab: u64, cx: &mut App) {
        Browser::devtools(self, tab, 0, cx);
    }

    fn new_window(&self, cx: &mut App) {
        Browser::new_window(self, cx);
    }

    fn security_state(&self, tab: u64, cx: &App) -> Security {
        (shell_with_view(self.ui_view).upgrade()).map_or_else(Security::default, |shell| {
            Security::of(&shell.read(cx).page(tab).url)
        })
    }

    fn snapshot_tabs_and_spaces(&self, cx: &App) -> Tabs {
        let Some(shell) = shell_with_view(self.ui_view).upgrade() else {
            return Tabs::default();
        };
        let shell = shell.read(cx);
        let spaces = (shell.script_spaces().into_iter())
            .map(|space| {
                let favorites = shell.script_favorites(space);
                let pinned = shell.script_pinned(space);
                let tabs = (favorites.iter().copied())
                    .chain(
                        (shell.script_tabs(space).into_iter()).filter(|id| !favorites.contains(id)),
                    )
                    .map(|id| TabState {
                        id,
                        title: shell.title(id).to_string(),
                        url: shell.page(id).url.to_string(),
                        pinned: favorites.contains(&id) || pinned.contains(&id),
                    })
                    .collect();
                SpaceState {
                    id: space,
                    name: shell
                        .script_space_name(space)
                        .unwrap_or_default()
                        .to_string(),
                    tabs,
                }
            })
            .collect();
        Tabs {
            spaces,
            space: shell.script_space(),
            selected: shell.selected(),
        }
    }
}

pub(crate) fn name(
    copy: unsafe extern "C" fn(bc::bc_id, *mut c_char, usize) -> usize,
    id: u64,
) -> SharedString {
    let length = unsafe { copy(id, std::ptr::null_mut(), 0) };
    let mut name = vec![0u8; length + 1];
    unsafe { copy(id, name.as_mut_ptr().cast(), name.len()) };
    name.truncate(length);
    String::from_utf8_lossy(&name).into_owned().into()
}

pub(crate) fn ids(copy: unsafe extern "C" fn(*mut bc::bc_id, usize) -> usize) -> Vec<bc::bc_id> {
    let count = unsafe { copy(std::ptr::null_mut(), 0) };
    let mut ids = vec![0; count];
    let count = unsafe { copy(ids.as_mut_ptr(), ids.len()) };
    ids.truncate(count);
    ids
}

pub(crate) fn core_text(text: *const c_char) -> SharedString {
    match text.is_null() {
        true => SharedString::default(),
        false => unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into(),
    }
}

fn open_bar_when_shown(from: bc::bc_id, opened: bc::bc_id, asked: Instant, cx: &mut App) {
    let shell_of = |id: bc::bc_id| {
        WINDOWS.with_borrow(|windows| {
            (windows.iter().find(|w| w.id == id)).and_then(|w| w.shell.upgrade())
        })
    };
    let full_screen = shell_of(from).is_some_and(|shell| shell.read(cx).in_window_full_screen());
    let shown = crate::window_opening::drawn_before_shown();
    if let Some(shown) = shown {
        let ms = shown.duration_since(asked).as_secs_f64() * 1000.;
        log!("browser: new window first frame at {ms:.1} ms");
    }
    let drawn = shown.is_some();
    if let Some(shell) = shell_of(opened) {
        shell.update(cx, |shell, cx| {
            shell.open_bar_when_shown(asked, full_screen, drawn);
            cx.notify();
        });
    }
}

fn zoom_tab(window: bc::bc_id, tab: u64, step: i32, cx: &mut App) {
    let percent = unsafe { bc::bc_tab_zoom(tab, step) };
    log!("browser: zoom {tab} {percent}%");
    let reset: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| zoom_tab(window, tab, 0, cx));
    cx.defer(move |cx| {
        if !crate::woven2::zoomed(window, tab, percent, cx) {
            with_overlays(move |cx| zoom_hud::show(tab, percent, reset, cx), cx);
        }
    });
}
