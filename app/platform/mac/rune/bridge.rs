use super::super::{live, snapshot_of, woven_of};
use super::{appearance, driven, try_update_app, update_app_later};
use browser::{bc_safe, navigator::Navigator};
use gpui::{App, Subscription};
use std::cell::RefCell;
use std::ffi::CString;
use woven_rune::{Action, Snapshot};

thread_local! {
    static WATCH: RefCell<Option<Subscription>> = const { RefCell::new(None) };
}

fn data(snapshot: &woven_ui::Snapshot, cx: &App) -> Snapshot {
    Snapshot {
        tabs: snapshot
            .tabs
            .iter()
            .map(|tab| (tab.id, tab.title.to_string()))
            .collect(),
        selected: snapshot.selected,
        space: snapshot.space.to_string(),
        dark: appearance(cx) == "dark",
    }
}

pub(super) fn command(name: &str) -> bool {
    if std::env::var_os("HEADLESS_STAGE_DISPLAY").is_none() {
        return false;
    }
    let Ok(command) = CString::new(name) else {
        return false;
    };
    try_update_app(|cx| {
        let Some(window) = driven() else { return false };
        let Some(snapshot) = snapshot_of(window.id, cx) else {
            return false;
        };
        let Some(woven) = woven_of(window.id) else {
            return false;
        };
        // The driver runs on the main thread. The live window owns this view.
        let ok = unsafe {
            woven_rune::drive(
                window.ui_view,
                &command,
                data(&snapshot, cx),
                dispatch,
                |line| browser::log!("{line}"),
            )
        };
        if ok && name == "on" {
            let watch = cx.observe(&woven, move |woven, cx| {
                woven_rune::update(data(woven.read(cx).snapshot(), cx));
            });
            WATCH.set(Some(watch));
        } else if name == "off" {
            WATCH.set(None);
        }
        ok
    })
    .unwrap_or(false)
}

fn dispatch(action: Action) {
    // Let Rune finish dispatching before a navigation can update its snapshot.
    update_app_later(move |cx| {
        let Some(window) = driven() else { return };
        let Some((shell, engine, _)) = live(window.id) else {
            return;
        };
        let tab = shell.read(cx).selected();
        match action {
            Action::Select(id) => engine.select_tab(id, cx),
            Action::Open(text) => {
                if let Some(url) = bc_safe::typed_url(window.id, &text) {
                    engine.open_url(&url, cx);
                }
            }
            Action::Find(text) => {
                _ = bc_safe::tab_find(tab, &text, true);
                return;
            }
            Action::Dismiss => bc_safe::tab_find_close(tab),
        }
        woven_rune::close_field();
        bc_safe::window_focus_page(window.id);
        // As in the GPUI modal, the staged Chromium widget may be inactive.
        unsafe { crate::platform::host_focus_page_view(window.ui_view) };
    });
}
