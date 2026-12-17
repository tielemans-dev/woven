use super::*;
use browser::bc_safe;

pub(crate) const CLEAR_BROWSING_DATA: &str = "chrome://settings/clearBrowserData";

pub(crate) unsafe extern "C" fn open_links(
    _: *mut c_void,
    urls: *const *const c_char,
    count: usize,
) {
    let urls: Vec<String> = unsafe { std::slice::from_raw_parts(urls, count) }
        .iter()
        .map(|&url| {
            unsafe { CStr::from_ptr(url) }
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let launching = LAUNCH_LINKS.with_borrow_mut(|links| {
        links
            .as_mut()
            .map(|links| links.extend(urls.iter().cloned()))
            .is_some()
    });
    if launching {
        return;
    }
    let Some(window) = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).cloned())
    else {
        return;
    };
    if let Some(shown) = open_links_in(window.id, &urls) {
        let ui_view = WINDOWS.with_borrow(|windows| {
            windows
                .iter()
                .find(|w| w.id == shown)
                .map_or(window.ui_view, |w| w.ui_view)
        });
        unsafe { platform::host_activate(ui_view) };
    }
    finished_launching();
}

pub(crate) unsafe extern "C" fn launched_again(_: *mut c_void) {
    if LAUNCH_LINKS.with_borrow(Option::is_some) {
        return;
    }
    let Some(window) = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).cloned())
    else {
        return;
    };
    log!("browser: launched again: window {} to the front", window.id);
    unsafe { platform::host_activate(window.ui_view) };
}

pub(crate) unsafe extern "C" fn app_new_window(_: *mut c_void, private_window: bool) {
    log!(
        "browser: launched again for a new window, private {}",
        private_window as u8
    );
    update_app_later(move |cx| new_window_in_front(private_window, "launch", cx));
}

pub(crate) fn new_window_in_front(private_window: bool, from: &str, cx: &mut App) {
    let command = match private_window {
        true => shell::Command::NewPrivateWindow,
        false => shell::Command::NewWindow,
    };
    let front = WINDOWS.with_borrow(|windows| {
        (windows.iter().find(|w| w.regular())).and_then(|w| w.shell.upgrade())
    });
    if let Some(shell) = front {
        shell.update(cx, |shell, cx| shell.run(command, from, cx));
    }
}

pub(crate) fn launch_asks_private_window() -> bool {
    std::env::args().any(|arg| arg == "--incognito")
}

pub(crate) fn open_in_profile(profile: bc::bc_id, url: &str) {
    open_in_window(front().0, profile, url);
}

pub(crate) fn open_in_users_window(profile: bc::bc_id, url: &str) {
    let regular = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).map(|w| w.id));
    open_in_window(regular.unwrap_or(0), profile, url);
}

fn open_in_window(window: bc::bc_id, profile: bc::bc_id, url: &str) {
    if window == 0 {
        return;
    }
    let users = |space: bc::bc_id| space != 0 && bc_safe::space_agent(space).is_empty();
    let theirs = |space: bc::bc_id| users(space) && bc_safe::space_profile(space) == profile;
    let shown = bc_safe::window_space(window);
    let space = match theirs(shown) {
        true => Some(shown),
        false => bc_safe::spaces().into_iter().find(|&space| theirs(space)),
    };
    let Some(space) = space.or(users(shown).then_some(shown)) else {
        return;
    };
    if space != shown {
        bc_safe::window_show_space(window, space);
    }
    open_tab(window, url);
}

pub(crate) fn open_links_in(front: bc::bc_id, urls: &[String]) -> Option<bc::bc_id> {
    let mut window = None;
    let mut little = Vec::new();
    for url in urls {
        let routed = link_rules_host::route(url);
        if routed == browser::link_rules::LITTLE {
            little.push(url.clone());
            continue;
        }
        let (shown, tab, space) = open_link_in(front, url, routed);
        window = Some(shown);
        if space == 0 {
            continue;
        }
        log!("browser: link from another app {url}: tab {tab} in space {space} of window {shown}");
    }
    if !little.is_empty() {
        update_app_later(move |cx| open_links_in_little(front, little, cx));
    }
    window
}

pub(crate) fn open_link_in(
    front: bc::bc_id,
    url: &str,
    routed: bc::bc_id,
) -> (bc::bc_id, u64, bc::bc_id) {
    let showing = (routed != 0).then(|| {
        WINDOWS.with_borrow(|windows| {
            let shows = |w: &&BrowserWindow| bc_safe::window_space(w.id) == routed;
            windows
                .iter()
                .filter(|w| w.regular())
                .find(shows)
                .map(|w| w.id)
        })
    });
    let window = showing.flatten().unwrap_or(front);
    let space = match routed {
        0 => users_space_of(window),
        routed => routed,
    };
    if space == 0 {
        return (window, 0, 0);
    }
    if space != bc_safe::window_space(window) {
        bc_safe::window_show_space(window, space);
    }
    let tab = open_tab_behind(window, url, false);
    if tab != 0 {
        bc_safe::window_select(window, tab);
    }
    (window, tab, space)
}

pub(crate) fn users_space_of(window: bc::bc_id) -> bc::bc_id {
    let users = |space: bc::bc_id| space != 0 && bc_safe::space_agent(space).is_empty();
    let shown = bc_safe::window_space(window);
    if users(shown) {
        return shown;
    }
    let last = WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .find(|w| w.id == window)
            .map_or(0, |w| w.users_space)
    });
    let spaces = bc_safe::spaces();
    match spaces.contains(&last) && users(last) {
        true => last,
        false => spaces.into_iter().find(|&space| users(space)).unwrap_or(0),
    }
}

pub(crate) unsafe extern "C" fn window_open_link(
    _: *mut c_void,
    window: bc::bc_id,
    url: *const c_char,
    profile: bc::bc_id,
    private: bool,
) {
    let url = unsafe { CStr::from_ptr(url) }
        .to_string_lossy()
        .into_owned();
    update_app(|cx| {
        let from = WINDOWS.with_borrow(|windows| {
            let this = windows
                .iter()
                .find(|w| w.id == window && (private || w.regular()));
            this.or_else(|| windows.iter().find(|w| w.regular()))
                .cloned()
        });
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if private
            && crate::temporary::active(window)
            && bc_safe::space_profile(bc_safe::window_space(window)) == profile
        {
            open_tab(window, &url);
            return;
        }
        let private = private.then_some(Own::Private(profile));
        if let Some(opened) = from.and_then(|from| open_window(Some(from), private, cx)) {
            open_tab(opened, &url);
        }
    });
}
