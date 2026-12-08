use browser::boosts;

use super::*;

const NO_BOOSTS: &str = "no-boosts";

thread_local! {
    static READ_SWITCH: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn all_off() -> bool {
    std::path::Path::new(&format!("{}/{NO_BOOSTS}", crate::profile_dir())).exists()
}

pub(crate) fn show(changes: Vec<boosts::Change>) {
    for change in changes {
        let css = match change.shows {
            boosts::Shows::Css(css) => css,
            boosts::Shows::Arrangement(bytes) => {
                let state = set_arrangement(change.profile, &change.site, &bytes);
                if !bytes.is_empty() {
                    boosts::with(|boosts| boosts.set_arranged(change.profile, &change.site, state));
                }
                continue;
            }
        };
        if bc_safe::profile_set_boost(change.profile, &change.site, &css).is_some() {
            log!("browser: boost shown {} ({} bytes)", change.site, css.len());
        }
    }
}

pub(crate) fn set_arrangement(profile: u64, site: &str, bytes: &str) -> boosts::Arranged {
    let Some(state) = bc_safe::profile_set_arrangement(profile, site, bytes) else {
        return boosts::Arranged::Refused;
    };
    let state = match state as u32 {
        bc::BC_ARRANGEMENT_ON => boosts::Arranged::On,
        bc::BC_ARRANGEMENT_NEW => boosts::Arranged::New,
        bc::BC_ARRANGEMENT_CHANGED => boosts::Arranged::Changed,
        _ => boosts::Arranged::Refused,
    };
    log!(
        "browser: arrangement for {site} ({} bytes) {state:?}",
        bytes.len()
    );
    state
}

pub(crate) fn keep_arrangement(profile: u64, site: &str, bytes: &str) -> bool {
    let Some(kept) = bc_safe::profile_turn_on_arrangement(profile, site, bytes) else {
        return false;
    };
    log!(
        "browser: arrangement for {site} ({} bytes) kept {kept}",
        bytes.len()
    );
    kept
}

pub(crate) fn set_arrange_lift() {
    let lift = browser::elevation::Level::Popover.lift();
    let lift = bc::bc_arrange_lift {
        rim: lift.rim,
        outline: lift.outline,
        shadow: lift.shadow,
        outline_blur: lift.outline_blur.into(),
        shadow_y: lift.shadow_y.into(),
        shadow_blur: lift.shadow_blur.into(),
    };
    bc_safe::arrange_set_lift(&lift);
}

pub(crate) unsafe extern "C" fn tab_arrange_ended(_: *mut c_void, tab: bc::bc_id) {
    update_app_later(move |cx| {
        if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
            shell.update(cx, |shell, cx| shell.arrange_ended(tab, cx));
        }
    });
}

pub(crate) unsafe extern "C" fn tab_arrange_state(
    _: *mut c_void,
    tab: bc::bc_id,
    state: *const bc::bc_arrange_state,
) {
    use boosts::arrange::{Element, Outcome, Refused, State, Step};
    let state = unsafe { &*state };
    let text = |text: *const c_char| {
        if text.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        }
    };
    let element = |element: &bc::bc_arrange_element| Element {
        kind: text(element.kind),
        name: text(element.name),
    };
    let r = &state.box_;
    let state = State {
        step: match state.step as u32 {
            bc::BC_ARRANGE_CARRYING => Step::Carrying,
            bc::BC_ARRANGE_PREVIEW => Step::Preview,
            bc::BC_ARRANGE_SELECTED => Step::Selected,
            _ => Step::Pointing,
        },
        element: element(&state.element),
        change: match state.change as u32 {
            bc::BC_ARRANGE_SETTLES => Outcome::Settles,
            bc::BC_ARRANGE_TRADES => Outcome::Trades,
            bc::BC_ARRANGE_FLOATS => Outcome::Floats,
            bc::BC_ARRANGE_REFUSED => Outcome::Refused,
            _ => Outcome::None,
        },
        before: element(&state.before),
        after: element(&state.after),
        refused: match state.refused as u32 {
            bc::BC_ARRANGE_DOESNT_FIT => Refused::DoesntFit,
            bc::BC_ARRANGE_NOT_SHOWN => Refused::NotShown,
            bc::BC_ARRANGE_COVERED => Refused::Covered,
            _ => Refused::Fits,
        },
        on_screen: state.on_screen,
        can_undo: state.can_undo,
        can_reset: state.can_reset,
        selection: (r.width > 0.).then(|| [r.x, r.y, r.width, r.height].map(|v| v as f32)),
    };
    update_app_later(move |cx| {
        if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
            shell.update(cx, |shell, cx| shell.arrange_state(tab, state, cx));
        }
    });
}

pub(crate) unsafe extern "C" fn tab_arrange_saved(
    _: *mut c_void,
    tab: bc::bc_id,
    site: *const c_char,
    arrangement: *const c_char,
    size: usize,
) {
    if site.is_null() {
        return;
    }
    let site = unsafe { CStr::from_ptr(site) }
        .to_string_lossy()
        .into_owned();
    let bytes = match arrangement.is_null() || size == 0 {
        true => String::new(),
        false => {
            let bytes = unsafe { std::slice::from_raw_parts(arrangement.cast::<u8>(), size) };
            let Ok(bytes) = std::str::from_utf8(bytes) else {
                return;
            };
            bytes.to_owned()
        }
    };
    update_app_later(move |cx| {
        if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
            shell.update(cx, |shell, cx| shell.arrange_saved(tab, &site, &bytes, cx));
        }
    });
}

pub(crate) unsafe extern "C" fn tab_arrangement_fits(
    _: *mut c_void,
    tab: bc::bc_id,
    site: *const c_char,
    misfits: *const u32,
    count: usize,
) {
    if site.is_null() {
        return;
    }
    let site = unsafe { CStr::from_ptr(site) }
        .to_string_lossy()
        .into_owned();
    let misfits: Vec<usize> = match misfits.is_null() || count == 0 {
        true => Vec::new(),
        false => unsafe { std::slice::from_raw_parts(misfits, count) }
            .iter()
            .map(|&each| each as usize)
            .collect(),
    };
    update_app_later(move |cx| {
        if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
            shell.update(cx, |shell, cx| {
                shell.arrangement_fits(tab, &site, misfits, cx)
            });
        }
    });
}

pub(crate) fn load(profile: u64, cx: &mut App) {
    if boosts::with(|boosts| boosts.loaded(profile)) {
        return;
    }
    let Some(folder) = bar_picks_host::folder(profile) else {
        return;
    };
    if !READ_SWITCH.replace(true) {
        let off = all_off();
        boosts::with(|boosts| boosts.set_all_off(off));
    }
    let changes = boosts::with(|boosts| boosts.load(profile, folder));
    let count = boosts::with(|boosts| boosts.list(profile).len());
    log!("browser: boosts of profile {profile} read: {count}");
    show(changes);
    if let Some(watched) = boosts::with(|boosts| boosts.folder(profile)) {
        boosts::watch_in(watched, cx, move |cx| folder_changed(profile, cx));
    }
}

fn folder_changed(profile: u64, cx: &mut App) {
    let changes = boosts::with(|boosts| boosts.reload(profile));
    if changes.is_empty() {
        return;
    }
    show(changes);
    update_shells_in(cx, |shell, cx| shell.boosts_changed(cx));
}

pub(crate) fn profiles_changed(profiles: &[(u64, String)]) {
    let profiles: Vec<u64> = profiles.iter().map(|(id, _)| *id).collect();
    update_app_later(move |cx| {
        for profile in profiles {
            load(profile, cx);
        }
    });
}

pub(crate) fn edit_file(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    run("open", &["-t".as_ref(), path.as_os_str()]);
    #[cfg(target_os = "windows")]
    run("notepad.exe", &[path.as_os_str()]);
    #[cfg(target_os = "linux")]
    run("xdg-open", &[path.as_os_str()]);
}

pub(crate) fn show_file(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    run("open", &["-R".as_ref(), path.as_os_str()]);
    #[cfg(target_os = "windows")]
    {
        let mut select = std::ffi::OsString::from("/select,");
        select.push(path.as_os_str());
        run("explorer.exe", &[select.as_os_str()]);
    }
    #[cfg(target_os = "linux")]
    if let Some(folder) = path.parent() {
        run("xdg-open", &[folder.as_os_str()]);
    }
}

fn run(program: &str, args: &[&std::ffi::OsStr]) {
    match browser::child::command(program).args(args).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => log!("couldn't run {program}: {error}"),
    }
}

pub(crate) unsafe extern "C" fn tab_boost_zapped(
    _: *mut c_void,
    tab: bc::bc_id,
    selector: *const c_char,
) {
    let selector = (!selector.is_null()).then(|| {
        unsafe { CStr::from_ptr(selector) }
            .to_string_lossy()
            .into_owned()
    });
    update_app_later(move |cx| {
        if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
            shell.update(cx, |shell, cx| {
                shell.boost_zapped(tab, selector.as_deref(), cx)
            });
        }
    });
}

pub(crate) unsafe extern "C" fn tab_boost_zap_ended(_: *mut c_void, tab: bc::bc_id) {
    update_app_later(move |cx| {
        if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
            shell.update(cx, |shell, cx| shell.boost_zap_ended(tab, cx));
        }
    });
}
