use std::cell::Cell;
use std::ffi::CString;
use std::rc::Rc;
use std::sync::Arc;

use browser::agents::{
    self, Agents, Browser, Failure, GlobalAgents, PageAction, TabInfo, TaskSpace,
};
use browser::log;
use gpui::{App, AppContext};

use crate::{WINDOWS, bar_picks_host, bc, ids, name};

thread_local! {
    static CALLING: Cell<bool> = const { Cell::new(false) };
}

pub fn calling() -> bool {
    CALLING.get()
}

fn call<T>(core: impl FnOnce() -> T) -> T {
    CALLING.set(true);
    let answer = core();
    CALLING.set(false);
    answer
}

struct Core;

fn private_space_for(agent: &str, agent_name: &str, like: u64) -> u64 {
    let (Ok(id), Ok(named)) = (CString::new(agent), CString::new(agent_name)) else {
        return 0;
    };
    let space = unsafe {
        bc::bc_space_create_for_agent_private(named.as_ptr(), id.as_ptr(), named.as_ptr(), like)
    };
    log!("browser: made private space {space} for agent {agent} from {like}");
    space
}

fn pause_media_of(agent: &str) {
    let Ok(id) = CString::new(agent) else {
        return;
    };
    log!("browser: task {agent} pauses its media");
    unsafe { bc::bc_agent_pause_media(id.as_ptr()) };
}

fn profile_search_url() -> Option<crate::bc_api::ProfileSearchUrl> {
    static FOUND: std::sync::OnceLock<Option<crate::bc_api::ProfileSearchUrl>> =
        std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let found = crate::bc_api::profile_search_url();
        let by = if found.is_some() { "profile" } else { "window" };
        log!("browser: core searches by {by}");
        found
    })
}

impl Browser for Core {
    fn is_default_browser(&self) -> bool {
        unsafe { crate::platform::host_is_default_browser() }
    }

    fn agent_spaces(&self, agent: &str) -> Vec<u64> {
        (ids(bc::bc_spaces).into_iter())
            .filter(|&space| name(bc::bc_space_agent, space) == agent)
            .collect()
    }

    fn make_agent_space(&self, agent: &str, space_name: &str, profile: u64, _: &mut App) -> u64 {
        let app = agents::Client::from_id(agent).map_or(space_name, |client| client.name());
        let (Ok(id), Ok(named), Ok(app)) = (
            CString::new(agent),
            CString::new(space_name),
            CString::new(app),
        ) else {
            return 0;
        };
        let space = unsafe {
            bc::bc_space_create_for_agent(named.as_ptr(), id.as_ptr(), app.as_ptr(), profile)
        };
        browser::log!("browser: made space {space} for agent {agent}");
        space
    }

    fn space_tabs(&self, space: u64, cx: &App) -> Vec<TabInfo> {
        (self.space_tab_ids(space, cx).into_iter())
            .map(|tab| self.tab(tab, cx))
            .collect()
    }

    fn space_tab_ids(&self, space: u64, _: &App) -> Vec<u64> {
        let pinned = tabs(bc::bc_space_pinned, space).into_iter();
        let pinned = pinned.filter(|&row| !unsafe { bc::bc_folder(row, &mut false) });
        pinned.chain(tabs(bc::bc_space_today, space)).collect()
    }

    fn agent_tabs(&self, agent: &str, cx: &App) -> Vec<TabInfo> {
        let Ok(agent) = CString::new(agent) else {
            return Vec::new();
        };
        let list = |tabs: *mut bc::bc_id, capacity| unsafe {
            bc::bc_agent_list_tabs(agent.as_ptr(), tabs, capacity)
        };
        let mut tabs = vec![0; list(std::ptr::null_mut(), 0)];
        let count = list(tabs.as_mut_ptr(), tabs.len());
        tabs.truncate(count);
        (tabs.into_iter()).map(|tab| self.tab(tab, cx)).collect()
    }

    fn tab(&self, tab: u64, cx: &App) -> TabInfo {
        let pinned = unsafe { bc::bc_tab_pinned_url(tab, std::ptr::null_mut(), 0) } > 0;
        let shell = WINDOWS.with_borrow(|windows| windows.first().map(|w| w.shell.clone()));
        let Some(shell) = shell.and_then(|shell| shell.upgrade()) else {
            return TabInfo {
                id: tab,
                pinned,
                ..TabInfo::default()
            };
        };
        let shell = shell.read(cx);
        TabInfo {
            id: tab,
            title: shell.title(tab).into(),
            url: shell.page(tab).url.clone().into(),
            pinned,
        }
    }

    fn off_limits(&self, tab: u64, cx: &App) -> Option<&'static str> {
        agents::off_limits(&self.tab(tab, cx).url, &name(bc::bc_tab_pinned_url, tab))
    }

    fn space_of(&self, tab: u64, cx: &App) -> u64 {
        let mut spaces = ids(bc::bc_spaces).into_iter();
        (spaces.find(|&space| self.space_tab_ids(space, cx).contains(&tab))).unwrap_or(0)
    }

    fn may_act(
        &self,
        agent: &str,
        tab: u64,
        action: &str,
        _: &mut App,
    ) -> Result<(), (Failure, String)> {
        let (Ok(agent), Ok(action)) = (CString::new(agent), CString::new(action)) else {
            return Err((Failure::Other, "The agent's name can't be used.".into()));
        };
        let (mut reason, mut failure) = ([0u8; 512], 0);
        let may = call(|| unsafe {
            let reason = reason.as_mut_ptr().cast();
            bc::bc_agent_may_act(
                agent.as_ptr(),
                tab,
                action.as_ptr(),
                reason,
                512,
                &mut failure,
            )
        });
        match may {
            true => Ok(()),
            false => {
                let end = reason
                    .iter()
                    .position(|&byte| byte == 0)
                    .unwrap_or(reason.len());
                let why = String::from_utf8_lossy(&reason[..end]).into_owned();
                Err((failure_of(failure), why))
            }
        }
    }

    fn read_text(&self, tab: u64, request: u64) {
        unsafe { bc::bc_tab_read_text(tab, request) };
    }

    fn page_log(&self, agent: &str, tab: u64) -> (String, bool) {
        let Ok(agent) = CString::new(agent) else {
            return (String::new(), false);
        };
        let mut developer_mode = false;
        let mut capacity = 0;
        loop {
            let mut log = vec![0u8; capacity];
            let length = unsafe {
                bc::bc_agent_page_log(
                    agent.as_ptr(),
                    tab,
                    &mut developer_mode,
                    log.as_mut_ptr().cast(),
                    log.len(),
                )
            };
            if length < capacity {
                log.truncate(length);
                return (String::from_utf8_lossy(&log).into_owned(), developer_mode);
            }
            capacity = length + 1;
        }
    }

    fn disconnected(&self, agent: &str, _: &mut App) {
        if let Ok(agent) = CString::new(agent) {
            call(|| unsafe { bc::bc_agent_disconnected(agent.as_ptr()) });
        }
    }

    fn open_tab(&self, agent: &str, profile: u64, url: &str, _: &mut App) -> u64 {
        let (Ok(agent), Ok(url)) = (CString::new(agent), CString::new(url)) else {
            return 0;
        };
        call(|| unsafe { bc::bc_agent_open_tab(agent.as_ptr(), profile, url.as_ptr()) })
    }

    fn profiles(&self) -> Vec<agents::profiles::Profile> {
        (ids(bc::bc_profiles).into_iter())
            .map(|id| agents::profiles::Profile {
                id,
                folder: profile_folder(id),
                name: name(bc::bc_profile_name, id).to_string(),
            })
            .collect()
    }

    fn pick_profile(&self, profiles: &[u64], url: &str, request: u64) {
        let Ok(url) = CString::new(url) else {
            return update(move |agents, cx| agents.profile_picked(request, 0, cx));
        };
        unsafe {
            bc::bc_profile_pick_for_site(profiles.as_ptr(), profiles.len(), url.as_ptr(), request)
        };
    }

    fn front_space(&self) -> u64 {
        unsafe { bc::bc_window_space(crate::front().0) }
    }

    fn navigate(&self, agent: &str, tab: u64, url: &str, _: &mut App) -> bool {
        let (Ok(agent), Ok(url)) = (CString::new(agent), CString::new(url)) else {
            return false;
        };
        call(|| unsafe { bc::bc_agent_navigate(agent.as_ptr(), tab, url.as_ptr()) })
    }

    fn page(
        &self,
        agent: &str,
        tab: u64,
        request: u64,
        action: PageAction,
        element: i64,
        text: &str,
    ) {
        let action = match action {
            PageAction::Snapshot => bc::BC_AGENT_PAGE_SNAPSHOT,
            PageAction::Click => bc::BC_AGENT_PAGE_CLICK,
            PageAction::Type => bc::BC_AGENT_PAGE_TYPE,
            PageAction::TypeSubmit => bc::BC_AGENT_PAGE_TYPE_SUBMIT,
            PageAction::Key => bc::BC_AGENT_PAGE_KEY,
            PageAction::ScrollDown => bc::BC_AGENT_PAGE_SCROLL_DOWN,
            PageAction::ScrollUp => bc::BC_AGENT_PAGE_SCROLL_UP,
            PageAction::ScrollTo => bc::BC_AGENT_PAGE_SCROLL_TO,
            PageAction::Back => bc::BC_AGENT_PAGE_BACK,
            PageAction::Forward => bc::BC_AGENT_PAGE_FORWARD,
            PageAction::Screenshot => bc::BC_AGENT_PAGE_SCREENSHOT,
            PageAction::Quiet => bc::BC_AGENT_PAGE_QUIET,
            PageAction::Select => bc::BC_AGENT_PAGE_SELECT,
            PageAction::FileField => bc::BC_AGENT_PAGE_FILE_FIELD,
            PageAction::Hit => bc::BC_AGENT_PAGE_HIT,
            PageAction::ClickAt => bc::BC_AGENT_PAGE_CLICK_AT,
            PageAction::TypeAt => bc::BC_AGENT_PAGE_TYPE_AT,
            PageAction::TypeAtSubmit => bc::BC_AGENT_PAGE_TYPE_AT_SUBMIT,
            PageAction::Drag => bc::BC_AGENT_PAGE_DRAG,
        };
        let text = text.split('\0').next().unwrap_or_default();
        let (Ok(agent), Ok(text)) = (CString::new(agent), CString::new(text)) else {
            return;
        };
        unsafe {
            bc::bc_agent_page(
                agent.as_ptr(),
                tab,
                request,
                action as i32,
                element,
                text.as_ptr(),
            )
        };
    }

    fn url_for(&self, text: &str) -> Option<String> {
        crate::url_for(text, |text, url, capacity| unsafe {
            bc::bc_typed_url(0, text, url, capacity)
        })
    }

    fn search_url(&self, space: u64, words: &str) -> Option<String> {
        let profile = unsafe { bc::bc_space_profile(space) };
        if let Some(search) = profile_search_url() {
            return crate::url_for(words, |words, url, capacity| unsafe {
                search(profile, words, url, capacity)
            });
        }
        let window = WINDOWS.with_borrow(|windows| {
            (windows.iter())
                .filter(|window| window.regular())
                .find(|window| unsafe { bc::bc_space_profile(bc::bc_window_space(window.id)) } == profile)
                .map(|window| window.id)
        })?;
        crate::url_for(words, |words, url, capacity| unsafe {
            bc::bc_search_url(window, std::ptr::null(), words, url, capacity)
        })
    }

    fn hand_off(&self, agent: &str, tab: u64) -> bool {
        let Ok(agent) = CString::new(agent) else {
            return false;
        };
        call(|| unsafe { bc::bc_agent_hand_off(agent.as_ptr(), tab) })
    }

    fn hand_back(&self, tab: u64) -> bool {
        unsafe { bc::bc_tab_hand_back(tab) }
    }

    fn close_tab(&self, agent: &str, tab: u64, discard: bool, _: &mut App) -> agents::Closed {
        let Ok(agent) = CString::new(agent) else {
            return agents::Closed::Refused;
        };
        match unsafe { bc::bc_agent_close_tab(agent.as_ptr(), tab, discard) } as u32 {
            bc::BC_AGENT_CLOSED => agents::Closed::Closed,
            bc::BC_AGENT_CLOSE_PINNED => agents::Closed::Pinned,
            bc::BC_AGENT_CLOSE_PENDING => agents::Closed::Pending,
            _ => agents::Closed::Refused,
        }
    }

    fn archive_handed(&self, agent: &str, tab: u64, discard: bool, _: &mut App) -> agents::Closed {
        let Ok(agent) = CString::new(agent) else {
            return agents::Closed::Refused;
        };
        match unsafe { bc::bc_agent_archive_tab(agent.as_ptr(), tab, discard) } as u32 {
            bc::BC_AGENT_CLOSED => agents::Closed::Closed,
            bc::BC_AGENT_CLOSE_RETURNED => agents::Closed::Returned,
            bc::BC_AGENT_CLOSE_ASKS => agents::Closed::Asks,
            bc::BC_AGENT_CLOSE_PINNED => agents::Closed::Pinned,
            _ => agents::Closed::Refused,
        }
    }

    fn close_user_tab(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_close(tab, false) };
    }

    fn answer_download(&self, download: u64, keep: bool) {
        unsafe { bc::bc_agent_download_answer(download, keep) };
    }

    fn file_field_drop(&self, field: u64) {
        unsafe { bc::bc_file_field_drop(field) };
    }

    fn file_field_put(&self, field: u64, paths: &[std::path::PathBuf]) -> bool {
        let paths: Option<Vec<CString>> = (paths.iter())
            .map(|path| CString::new(path.to_str()?).ok())
            .collect();
        let Some(paths) = paths else { return false };
        let pointers: Vec<*const std::ffi::c_char> =
            paths.iter().map(|path| path.as_ptr()).collect();
        unsafe { bc::bc_file_field_put(field, pointers.as_ptr(), pointers.len()) }
    }

    fn pdf_read(&self, bytes: &[u8], first: usize, count: usize) -> u64 {
        let (Ok(first), Ok(count)) = (i32::try_from(first), i32::try_from(count)) else {
            return 0;
        };
        unsafe { bc::bc_pdf_read(bytes.as_ptr(), bytes.len(), first, count) }
    }

    fn set_pinned(&self, tab: u64, pinned: bool, _: &mut App) {
        unsafe { bc::bc_tab_set_pinned(tab, pinned) };
    }

    fn move_today(&self, tab: u64, index: usize, _: &mut App) {
        unsafe { bc::bc_tab_move(tab, false, 0, index) };
    }

    fn url_site(&self, url: &str) -> Option<String> {
        crate::url_site(url)
    }

    fn remove_pinned(&self, tab: u64, _: &mut App) {
        unsafe {
            bc::bc_tab_set_pinned(tab, false);
            bc::bc_tab_close(tab, true);
        }
    }

    fn split(&self, tab: u64, _: &App) -> Vec<u64> {
        let mut split = [0; agents::tools::SPLIT_TABS];
        let count = unsafe { bc::bc_tab_split(tab, split.as_mut_ptr(), split.len()) };
        split[..count.min(split.len())].to_vec()
    }

    fn split_with(&self, tab: u64, with: u64, _: &mut App) -> bool {
        unsafe { bc::bc_tab_split_with(tab, with, false) }
    }

    fn separate(&self, tab: u64, _: &mut App) {
        unsafe { bc::bc_tab_separate(tab) };
    }

    fn set_muted(&self, tab: u64, muted: bool) {
        unsafe { bc::bc_tab_set_muted(tab, muted) };
    }

    fn pause_media(&self, agent: &str) {
        pause_media_of(agent);
    }

    fn make_task_space(&self, agent: &str, agent_name: &str, from: TaskSpace, cx: &mut App) -> u64 {
        let like = match from {
            TaskSpace::ProfileOf(like) if self.private_space(like) => return 0,
            TaskSpace::ProfileOf(like) => like,
            TaskSpace::PrivateSessionOf(like) => return private_space_for(agent, agent_name, like),
        };
        let profile = unsafe { bc::bc_space_profile(like) };
        self.make_agent_space(agent, agent_name, profile, cx)
    }

    fn delete_space(&self, space: u64, _: &mut App) {
        unsafe { bc::bc_space_delete(space) };
    }

    fn task_spaces(&self) -> Vec<u64> {
        (ids(bc::bc_spaces).into_iter())
            .filter(|&space| agents::is_task(&name(bc::bc_space_agent, space)))
            .collect()
    }

    fn move_tab(&self, tab: u64, space: u64, _: &mut App) {
        unsafe { bc::bc_tab_move_to_space(tab, space) }
    }

    fn shows(&self, tab: u64, space: u64, cx: &App) -> bool {
        if space == 0 || !name(bc::bc_space_agent, space).is_empty() {
            return false;
        }
        if self.space_tab_ids(space, cx).contains(&tab) {
            return true;
        }
        ids(bc::bc_favorites).contains(&tab)
            && match unsafe { bc::bc_favorite_space(tab) } {
                0 => unsafe { bc::bc_tab_profile(tab) == bc::bc_space_profile(space) },
                own => own == space,
            }
    }

    fn give_tab(&self, tab: u64, space: u64, _: &mut App) -> bool {
        unsafe { bc::bc_tab_give_to_agent(tab, space) }
    }

    fn may_be_given(&self, tab: u64, _: &App) -> bool {
        unsafe { bc::bc_tab_may_be_given(tab) }
    }

    fn return_tab(&self, tab: u64, _: &mut App) -> bool {
        unsafe { bc::bc_tab_return_from_agent(tab) }
    }

    fn put_in_today_folder(&self, tab: u64, with: &[u64], called: &str, cx: &mut App) -> bool {
        let space = self.space_of(tab, cx);
        let today = tabs(bc::bc_space_today, space);
        let loose = |tab: &u64| today.contains(tab) && unsafe { bc::bc_folder_of(*tab) } == 0;
        if space == 0 || !loose(&tab) {
            return false;
        }
        let lower = called.to_lowercase();
        let same = |folder: &u64| name(bc::bc_folder_name, *folder).to_lowercase() == lower;
        let folders = today.iter().map(|&each| unsafe { bc::bc_folder_of(each) });
        if let Some(folder) = folders.filter(|&folder| folder != 0).find(same) {
            unsafe { bc::bc_tab_move(tab, false, folder, usize::MAX) };
            return true;
        }
        let mut tabs: Vec<u64> = (with.iter().copied())
            .filter(|each| *each != tab && loose(each))
            .collect();
        tabs.push(tab);
        let Some(called) = CString::new(called).ok().filter(|_| tabs.len() >= 2) else {
            return false;
        };
        unsafe {
            bc::bc_folder_create_today(space, called.as_ptr(), tabs.as_ptr(), tabs.len()) != 0
        }
    }

    fn in_use(&self, tab: u64, cx: &App) -> bool {
        let shell = WINDOWS.with_borrow(|windows| windows.first().map(|w| w.shell.clone()));
        (shell.and_then(|shell| shell.upgrade())).is_some_and(|shell| {
            let page = shell.read(cx).page(tab);
            page.camera || page.microphone
        })
    }

    fn user_space(&self, like: u64) -> u64 {
        let profile = unsafe { bc::bc_space_profile(like) };
        let users = |space: u64| {
            space != 0
                && name(bc::bc_space_agent, space).is_empty()
                && unsafe { bc::bc_space_profile(space) } == profile
                && !self.private_space(space)
        };
        let shown = unsafe { bc::bc_window_space(crate::front().0) };
        match users(shown) {
            true => shown,
            false => ids(bc::bc_spaces)
                .into_iter()
                .find(|&space| users(space))
                .unwrap_or(shown),
        }
    }

    fn space_profile(&self, space: u64) -> String {
        profile_folder(unsafe { bc::bc_space_profile(space) })
    }

    fn profile_space(&self, profile: &str) -> u64 {
        let users = |space: u64| {
            space != 0
                && name(bc::bc_space_agent, space).is_empty()
                && profile_folder(unsafe { bc::bc_space_profile(space) }) == profile
        };
        let shown = unsafe { bc::bc_window_space(crate::front().0) };
        match users(shown) {
            true => shown,
            false => (ids(bc::bc_spaces).into_iter())
                .find(|&space| users(space))
                .unwrap_or(0),
        }
    }

    fn has_profile(&self, profile: &str) -> bool {
        (ids(bc::bc_profiles).into_iter()).any(|each| profile_folder(each) == profile)
    }

    fn private_space(&self, space: u64) -> bool {
        space != 0
            && WINDOWS.with_borrow(|windows| {
                (windows.iter()).any(|window| {
                    window.private && unsafe { bc::bc_window_space(window.id) } == space
                })
            })
    }

    fn user_spaces(&self, profile: &str) -> Vec<u64> {
        (ids(bc::bc_spaces).into_iter())
            .filter(|&space| {
                name(bc::bc_space_agent, space).is_empty()
                    && profile_folder(unsafe { bc::bc_space_profile(space) }) == profile
                    && !self.private_space(space)
            })
            .collect()
    }

    fn posted(&self, _: u64, _: &App) -> bool {
        false
    }

    fn request(&self, agent: &str, tab: u64, request: u64, sent: &agents::request::Request) {
        let headers: String = (sent.headers.iter())
            .map(|(name, value)| format!("{name}: {value}\n"))
            .collect();
        let method = CString::new(sent.method.as_str());
        let url = CString::new(sent.url.as_str());
        let (Ok(agent), Ok(method), Ok(url), Ok(headers)) =
            (CString::new(agent), method, url, CString::new(headers))
        else {
            let error = Some("The request can't hold a NUL character.".to_string());
            let response = agents::request::Response {
                error,
                ..Default::default()
            };
            return update(move |agents, cx| agents.request_done(request, response, cx));
        };
        let body = sent.body.as_bytes();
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
    }

    fn read(&self, profile: u64, read: u64, url: &str, max_bytes: usize, timeout_ms: i64) {
        let Ok(url) = CString::new(url) else {
            let answer = agents::saved_read::Answer {
                error: Some("The address can't hold a NUL character.".to_string()),
                ..Default::default()
            };
            return update(move |agents, cx| agents.read_done(read, answer, cx));
        };
        unsafe { bc::bc_profile_read(profile, read, url.as_ptr(), max_bytes, timeout_ms) };
    }

    fn open_sign_in(&self, url: &str, title: &str, cx: &mut App) -> Option<(u64, u64)> {
        let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).cloned())?;
        let profile = unsafe { bc::bc_space_profile(bc::bc_window_space(from.id)) };
        if profile == 0 {
            return None;
        }
        let (mut x, mut y, mut width, mut height) = (0., 0., 0., 0.);
        let opener = unsafe {
            crate::platform::host_window_frame(
                from.ui_view,
                &mut x,
                &mut y,
                &mut width,
                &mut height,
            )
        };
        use browser::tokens::shell::{SIGN_IN_HEIGHT, SIGN_IN_WIDTH};
        let size = (f64::from(SIGN_IN_WIDTH), f64::from(SIGN_IN_HEIGHT));
        let at = opener.then(|| {
            let opener = browser::window_frames::Frame {
                x,
                y,
                width,
                height,
            };
            let frame = browser::window_frames::over(opener, size, &crate::screens());
            bc::bc_rect {
                x: frame.x,
                y: frame.y,
                width: frame.width,
                height: frame.height,
            }
        });
        let at = at.unwrap_or_else(|| {
            let (x, y) = crate::platform::centered(size.0, size.1);
            bc::bc_rect {
                x,
                y,
                width: size.0,
                height: size.1,
            }
        });
        let own = Some(crate::browser_windows::Own::SignIn(profile));
        let window = crate::window_opening::open_window_as(Some(from), own, None, Some(at), cx)?;
        let title = gpui::SharedString::from(title.to_string());
        crate::browser_windows::update_window_in(window, cx, |shell, cx| {
            shell.set_sign_in_title(title.clone(), cx)
        });
        let tab = crate::tabs::open_typed(window, url, "", false);
        if tab == 0 {
            unsafe { bc::bc_window_close(window) };
            return None;
        }
        unsafe { bc::bc_tab_keep_nothing(tab) };
        unsafe { bc::bc_window_select(window, tab) };
        let title = gpui::SharedString::from(title.to_string());
        crate::browser_windows::update_shells_in(cx, |shell, cx| {
            shell.set_title(tab, title.clone(), cx)
        });
        browser::log!("browser: sign-in page {tab} in sign-in window {window}");
        Some((tab, window))
    }

    fn close_sign_in(&self, tab: u64, window: u64, cx: &mut App) {
        let space = unsafe { bc::bc_window_space(window) };
        match self.space_tab_ids(space, cx).as_slice() {
            [only] if *only == tab => unsafe { bc::bc_window_close(window) },
            _ => unsafe { bc::bc_tab_close(tab, false) },
        }
    }
}

pub unsafe extern "C" fn profile_picked(
    _: *mut std::ffi::c_void,
    request: u64,
    profile: bc::bc_id,
    why: std::ffi::c_int,
) {
    let profile = match why as u32 == bc::BC_PICK_HISTORY {
        true => profile,
        false => 0,
    };
    update(move |agents, cx| agents.profile_picked(request, profile, cx));
}

pub unsafe extern "C" fn profile_read_done(
    _: *mut std::ffi::c_void,
    read: u64,
    answer: *const bc::bc_read_answer,
) {
    let answer = unsafe { agents::saved_read::Answer::from_core(&*answer) };
    update(move |agents, cx| agents.read_done(read, answer, cx));
}

pub unsafe extern "C" fn pdf_read_done(
    _: *mut std::ffi::c_void,
    read: u64,
    result: std::ffi::c_int,
    page_count: std::ffi::c_int,
    pages_read: std::ffi::c_int,
) {
    let pages = (0..pages_read.max(0))
        .map(|index| {
            let length = unsafe { bc::bc_pdf_page_text(read, index, std::ptr::null_mut(), 0) };
            let mut text = vec![0u8; length + 1];
            let length =
                unsafe { bc::bc_pdf_page_text(read, index, text.as_mut_ptr().cast(), text.len()) };
            text.truncate(length);
            let size = unsafe { bc::bc_pdf_page_picture(read, index, std::ptr::null_mut(), 0) };
            let picture = (size > 0).then(|| {
                let mut jpeg = vec![0u8; size];
                let size =
                    unsafe { bc::bc_pdf_page_picture(read, index, jpeg.as_mut_ptr(), jpeg.len()) };
                jpeg.truncate(size);
                jpeg
            });
            (String::from_utf8_lossy(&text).into_owned(), picture)
        })
        .collect();
    unsafe { bc::bc_pdf_drop(read) };
    let pdf = agents::files::read::Pdf {
        result,
        page_count: page_count.max(0) as usize,
        pages,
    };
    update(move |agents, cx| agents.pdf_read_done(read, pdf, cx));
}

pub unsafe extern "C" fn file_field_done(
    _: *mut std::ffi::c_void,
    field: u64,
    result: std::ffi::c_int,
    count: std::ffi::c_int,
) {
    update(move |agents, cx| agents.file_field_done(field, result, count.max(0) as usize, cx));
}

pub unsafe extern "C" fn agent_permission(
    _: *mut std::ffi::c_void,
    question: std::ffi::c_int,
    kind: std::ffi::c_int,
    facts: u32,
) -> std::ffi::c_int {
    browser::permission::answer(question, kind, facts)
}

fn tabs(
    copy: unsafe extern "C" fn(bc::bc_id, *mut bc::bc_id, usize) -> usize,
    space: u64,
) -> Vec<u64> {
    let count = unsafe { copy(space, std::ptr::null_mut(), 0) };
    let mut tabs = vec![0; count];
    let count = unsafe { copy(space, tabs.as_mut_ptr(), tabs.len()) };
    tabs.truncate(count);
    tabs
}

fn path() -> std::path::PathBuf {
    std::path::Path::new(&crate::profile_dir()).join(browser::agents::SAVED)
}

pub fn start(cx: &mut App) {
    start_reading(false, cx);
}

pub fn start_now(cx: &mut App) {
    start_reading(true, cx);
}

fn start_reading(now: bool, cx: &mut App) {
    if agents::global(cx).is_some() {
        return;
    }
    let socket = agents::address(std::path::Path::new(&crate::profile_dir()));
    #[allow(unused_mut)]
    let mut bridge = std::env::current_exe()
        .unwrap_or_default()
        .with_file_name(agents::bridge::NAME);
    #[cfg(target_os = "windows")]
    if crate::updated_by_store()
        && let Ok(local) = std::env::var("LOCALAPPDATA")
    {
        bridge = agents::bridge::store_alias(&local);
    }
    let bridge = agents::bridge::launch(&bridge, agents::bridge::flatpak_id().as_deref());
    profile_search_url();
    let made = Agents::new(
        Rc::new(Core),
        Arc::new(agents::System),
        Some(path()),
        socket,
        bridge,
    );
    let made = cx.new(|cx| {
        let mut made = made;
        made.end_old_tasks(cx);
        made
    });
    cx.set_global(GlobalAgents(made.clone()));
    cx.observe(&made, |agents, cx| {
        crate::broom_host::agents_changed(cx);
        let cards = agents.read(cx).shown_cards(cx);
        let when = agents.read(cx).notify();
        browser::needs_you::follow(&cards, when, cx);
        browser::awake::follow(cards.iter().map(|card| card.dot), cx);
        let ended = agents.update(cx, |agents, cx| agents.take_ended(cx));
        for (home, past) in ended {
            let profile = unsafe { bc::bc_space_profile(home) };
            if profile == 0 {
                continue;
            }
            let kept = browser::agent_history::read(&bar_picks_host::sessions(profile));
            let kept = browser::agent_history::kept(kept, past, browser::usage::now());
            bar_picks_host::set_sessions(profile, &browser::agent_history::write(&kept));
            browser::log!(
                "browser: agents history keeps {} in profile {profile}",
                kept[0].id
            );
        }
        let archived = agents.read(cx).archived_tasks(cx);
        let shells: Vec<_> = WINDOWS
            .with_borrow(|windows| windows.iter().map(|window| window.shell.clone()).collect());
        let stood = agents.read(cx).past_stand_ins();
        let waiting = (cards.iter())
            .filter(|card| card.dot == browser::agents::task::Dot::Waiting)
            .map(|card| card.home)
            .collect();
        browser::shell::send_agents(archived, waiting, &shells, cx);
        browser::shell::send_past_stand_ins(&stood, &shells, cx);
    })
    .detach();
    if now {
        if let Ok(saved) = std::fs::read_to_string(path()) {
            made.update(cx, |agents, cx| agents.load(&saved, cx));
        }
        return;
    }
    cx.spawn(async move |cx| {
        let read = cx.background_spawn(async { std::fs::read_to_string(path()) });
        if let Ok(saved) = read.await {
            made.update(cx, |agents, cx| agents.load(&saved, cx));
        }
    })
    .detach();
}

pub fn profile_folder(profile: u64) -> String {
    (crate::bar_picks_host::folder(profile))
        .and_then(|folder| Some(folder.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

pub fn update(change: impl FnOnce(&mut Agents, &mut gpui::Context<Agents>) + 'static) {
    crate::update_app_later(move |cx| {
        if let Some(agents) = agents::global(cx) {
            agents.update(cx, change);
        }
    });
}

pub(crate) fn failure_of(code: std::ffi::c_int) -> Failure {
    match code as bc::bc_agent_failure {
        bc::bc_agent_failure_BC_AGENT_FAILURE_ACTION => Failure::Action,
        bc::bc_agent_failure_BC_AGENT_FAILURE_RESTARTED => Failure::Restarted,
        bc::bc_agent_failure_BC_AGENT_FAILURE_NOT_ITS_SPACE => Failure::NotItsSpace,
        bc::bc_agent_failure_BC_AGENT_FAILURE_HELD => Failure::Held,
        bc::bc_agent_failure_BC_AGENT_FAILURE_POINTING => Failure::Pointing,
        bc::bc_agent_failure_BC_AGENT_FAILURE_SYSTEM_ENGINE => Failure::SystemEngine,
        bc::bc_agent_failure_BC_AGENT_FAILURE_NOT_WEB_PAGE => Failure::NotWebPage,
        bc::bc_agent_failure_BC_AGENT_FAILURE_LOADING => Failure::Loading,
        bc::bc_agent_failure_BC_AGENT_FAILURE_PASSWORD_FIELD => Failure::PasswordField,
        bc::bc_agent_failure_BC_AGENT_FAILURE_NO_OPTION => Failure::NoOption,
        bc::bc_agent_failure_BC_AGENT_FAILURE_NOT_SECURE => Failure::NotSecure,
        bc::bc_agent_failure_BC_AGENT_FAILURE_WENT_ON_NOT_SECURE => Failure::WentOnNotSecure,
        _ => Failure::Other,
    }
}
