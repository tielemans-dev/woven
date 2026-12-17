use super::*;
use std::time::Duration;

#[cfg(target_os = "linux")]
#[path = "../platform/linux/temporary.rs"]
pub(crate) mod idle;

struct Session {
    profile: u64,
    #[cfg(target_os = "linux")]
    activity: idle::Activity,
    _timer: gpui::Task<()>,
}

thread_local! {
    static SESSIONS: RefCell<HashMap<u64, Session>> = RefCell::default();
    static PRIVATE_WINDOWS: RefCell<HashMap<u64, Vec<u64>>> = RefCell::default();
}

pub fn active(id: u64) -> bool {
    SESSIONS.with_borrow(|sessions| sessions.contains_key(&id))
}

pub fn private_opened(profile: u64, id: u64) {
    PRIVATE_WINDOWS.with_borrow_mut(|profiles| profiles.entry(profile).or_default().push(id));
}

pub fn private_ended(profile: u64) {
    PRIVATE_WINDOWS.with_borrow_mut(|profiles| {
        if profiles.get(&profile).is_some_and(Vec::is_empty) {
            profiles.remove(&profile);
        }
    });
}

pub fn closed(id: u64) {
    PRIVATE_WINDOWS.with_borrow_mut(|profiles| {
        for windows in profiles.values_mut() {
            windows.retain(|other| *other != id);
        }
    });
    if SESSIONS
        .with_borrow_mut(|sessions| sessions.remove(&id))
        .is_some()
    {
        log!("browser: ended temporary session {id}");
    }
}

fn notice(text: &'static str, cx: &mut App) {
    with_overlays(
        move |cx| toast::show(text, None, Duration::from_secs(5), cx),
        cx,
    );
}

pub fn reserved(profile: u64, cx: &mut App) -> bool {
    if PRIVATE_WINDOWS.with_borrow(|profiles| profiles.get(&profile).is_some_and(Vec::is_empty)) {
        notice(
            "This profile is still clearing Private data. Try again in a moment.",
            cx,
        );
        return true;
    }
    let reserved = SESSIONS
        .with_borrow(|sessions| sessions.values().any(|session| session.profile == profile));
    if reserved {
        notice(
            "End the temporary session for this profile before opening another Private window.",
            cx,
        );
    }
    reserved
}

fn available(profile: u64, cx: &mut App) -> bool {
    if reserved(profile, cx) {
        return false;
    }
    if PRIVATE_WINDOWS.with_borrow(|profiles| profiles.contains_key(&profile)) {
        notice(
            "A Private window already uses this profile. Close it before starting a separate sign-in.",
            cx,
        );
        return false;
    }
    profile != 0 && !bc_safe::quitting()
}

fn source(id: u64, tab: u64, site: &str, cx: &App) -> Option<(BrowserWindow, u64)> {
    let window = WINDOWS
        .with_borrow(|windows| windows.iter().find(|w| w.id == id && w.regular()).cloned())?;
    let owner = window.shell.upgrade()?;
    let shell = owner.read(cx);
    let home = bc_safe::window_space(id);
    if home == 0
        || home != shell.space()
        || bc_safe::window_selected(id) != tab
        || bc_safe::tab_held(tab)
        || shell.temporary_site(tab).as_deref() != Some(site)
    {
        return None;
    }
    Some((window, bc_safe::space_profile(home)))
}

pub fn ask(id: u64, tab: u64, site: String, cx: &mut App) {
    let Some((_, profile)) = source(id, tab, &site, cx) else {
        return;
    };
    if !available(profile, cx) {
        return;
    }
    let question = dialog::Question {
        message: "Open a temporary sign-in?".into(),
        detail: format!("Open {site} in a fresh Private window with separate cookies. This session won’t sync. It ends when you close the window or after an hour of inactivity. Downloaded files stay on this computer.").into(),
        action: "Open site".into(),
        cancel: "Cancel".into(),
        tone: dialog::Tone::Accent,
        on_return: dialog::Return::Action,
        icon: None,
        list: Vec::new(),
        also: None,
        fields: Vec::new(),
        check: None,
        choice: None,
    };
    let confirmed = Box::new(move |_: Vec<String>, cx: &mut App| {
        let Some((from, current)) =
            source(id, tab, &site, cx).filter(|(_, current)| *current == profile)
        else {
            return notice(
                "The tab or profile changed. Open the site and try again.",
                cx,
            );
        };
        if !available(current, cx) {
            return;
        }
        let Some(opened) = open_window(Some(from), Some(Own::Private(current)), cx) else {
            return notice("The Private window couldn’t open.", cx);
        };
        #[cfg(target_os = "macos")]
        if !ui_view_of(opened)
            .is_some_and(|view| unsafe { platform::host_begin_temporary_session(view) })
        {
            bc_safe::window_close(opened);
            return notice("Temporary sign-in is unavailable on this Mac.", cx);
        }
        let lifetime = lifetime();
        let timer = cx.spawn(async move |cx| {
            let mut left = lifetime;
            loop {
                #[cfg(target_os = "linux")]
                let delay = idle::delay(left);
                #[cfg(target_os = "macos")]
                let delay = left;
                cx.background_executor().timer(delay).await;
                let Some(next) = cx.update(|cx| remaining(opened, current, lifetime, cx)) else {
                    break;
                };
                #[cfg(target_os = "linux")]
                if !next.is_zero() && next <= idle::WARNING && lifetime > idle::WARNING {
                    cx.update(|cx| idle::warn(opened, next, cx));
                }
                if next.is_zero() {
                    log!("browser: temporary session {opened} idle");
                    bc_safe::window_close(opened);
                    left = lifetime;
                } else {
                    left = next;
                }
            }
        });
        SESSIONS.with_borrow_mut(|sessions| {
            sessions.insert(
                opened,
                Session {
                    profile: current,
                    #[cfg(target_os = "linux")]
                    activity: idle::Activity::new(opened, cx),
                    _timer: timer,
                },
            )
        });
        log!(
            "browser: temporary session {opened} profile {current} idle limit {}",
            lifetime.as_secs()
        );
        open_tab(opened, &format!("{site}/"));
        update_window_in(opened, cx, |_, cx| cx.notify());
    });
    with_overlays(
        move |cx| dialog::pose(Some(id), question, confirmed, cx),
        cx,
    );
}

fn lifetime() -> Duration {
    if !cfg!(feature = "prod")
        && std::env::var_os("BROWSER_DRIVE").is_some()
        && (std::env::var_os("HEADLESS_STAGE_DISPLAY").is_some()
            || cfg!(target_os = "linux") && std::env::var_os("BROWSER_HEADLESS").is_some())
        && let Some(n) = std::env::var("BROWSER_TEMPORARY_SECONDS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|n| (2..3600).contains(n))
    {
        return Duration::from_secs(n);
    }
    Duration::from_secs(3600)
}

fn remaining(id: u64, profile: u64, limit: Duration, cx: &App) -> Option<Duration> {
    if !active(id) || bc_safe::quitting() {
        return None;
    }
    let window =
        WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id && w.private).cloned())?;
    let space = bc_safe::window_space(id);
    if space == 0 || bc_safe::space_profile(space) != profile {
        return None;
    }
    #[cfg(target_os = "macos")]
    let elapsed = Duration::try_from_secs_f64(unsafe {
        platform::host_temporary_idle_seconds(window.ui_view)
    })
    .ok()?;
    #[cfg(target_os = "linux")]
    let elapsed =
        SESSIONS.with_borrow(|sessions| sessions.get(&id).map(|s| s.activity.elapsed()))?;
    let left = limit.saturating_sub(elapsed);
    if !left.is_zero() {
        return Some(left);
    }
    let owner = window.shell.upgrade()?;
    let shell = owner.read(cx);
    let busy = bc_safe::space_today(space)
        .into_iter()
        .chain(bc_safe::space_pinned(space))
        .any(|tab| {
            shell.page(tab).media_playing || shell.page(tab).audible || bc_safe::tab_held(tab)
        });
    Some(if busy { limit } else { Duration::ZERO })
}

pub fn end(id: u64, cx: &mut App) {
    if !active(id) {
        return;
    }
    with_overlays(
        move |cx| {
            dialog::ask_returning(Some(id), "End this temporary session?".into(),
            "This closes the Private window and clears its sign-ins and site data. Downloaded files remain on this computer.".into(),
            "End session", dialog::Return::Cancel, Box::new(move |cx| {
                cx.defer(move |_| {
                    if active(id) {bc_safe::window_close(id);}
                });
            }),cx);
        },
        cx,
    );
}
