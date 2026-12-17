use super::*;
use browser::shell::{
    Command, Visited,
    journal::{self, Finish, Journal, List},
};

pub(crate) fn open_history(window: u64, archive: bool, cx: &mut App) {
    open(
        window,
        if archive {
            List::Archive
        } else {
            List::History
        },
        cx,
    )
}

pub(crate) fn recent_visits(window: u64, cx: &mut App) {
    open(window, List::Today, cx)
}

fn open(window: u64, list: List, cx: &mut App) {
    let (Some(handle), Some((shell, _, view))) = (modal(), super::super::live(window)) else {
        return;
    };
    let Some(profile) = shell.read(cx).personal_profile() else {
        return;
    };
    let space = shell.read(cx).space();
    shell.update(cx, |me, cx| me.set_new_tab(false, cx));
    let current = shell.read(cx).at_page_corner(0., 0., 0.).1;
    let rect = field_area(
        window,
        Placement::NewTab,
        (current.width.into(), current.height.into()),
        cx,
    );
    _ = handle.update(cx, |modal, win, cx| {
        modal.leave_surface(cx);
        modal.shown = Some(Shown::History { window });
        modal.private = false;
        modal.space = space;
        modal.profile = Some(profile);
        modal.thread = None;
        modal.search = Default::default();
        modal.viewport = (rect.width, rect.height);
        modal.ui_view = view;
        modal.placed = Some(rect);
        win.resize(size(px(rect.width), px(rect.height)));
        let journal = cx.new(|cx| Journal::new(&shell, profile, list, cx));
        let done = cx.subscribe(&journal, move |modal, entry, finish: &Finish, cx| {
            if modal.shown != Some(Shown::History { window })
                || modal
                    .journal
                    .as_ref()
                    .is_none_or(|(shown, _)| *shown != entry)
            {
                return;
            }
            modal.hide_with(matches!(finish, Finish::Dismiss), cx);
            let finish = finish.clone();
            cx.defer(move |cx| {
                let Some((shell, ..)) = super::super::live(window) else {
                    return;
                };
                if shell.read(cx).personal_profile() != Some(profile)
                    || shell.read(cx).space() != space
                {
                    return;
                }
                match finish {
                    Finish::Restore(id) => shell.update(cx, |me, cx| {
                        me.reopen_archived(id, cx);
                    }),
                    Finish::Visit(url) => crate::open_tab(window, &url),
                    Finish::Clear => {
                        shell.update(cx, |me, cx| me.run(Command::ClearHistory, "history", cx))
                    }
                    Finish::Dismiss => {}
                }
            });
        });
        win.focus(&journal.focus_handle(cx), cx);
        modal.journal = Some((journal, done));
        place(view, rect, true, false);
        cx.notify();
    });
}

fn current(cx: &App) -> Option<Entity<Journal>> {
    let modal = modal_entity()?;
    let modal = modal.read(cx);
    matches!(modal.shown, Some(Shown::History { .. }))
        .then(|| modal.journal.as_ref().map(|(view, _)| view.clone()))?
}

pub(crate) fn history_listed(
    profile: u64,
    request: u64,
    items: &[Visited],
    more: bool,
    cx: &mut App,
) -> bool {
    if !journal::owns(request) {
        return false;
    }
    if let Some(view) = current(cx) {
        view.update(cx, |me, cx| me.listed(profile, request, items, more, cx));
    }
    true
}

pub(crate) fn journal_changed(profile: Option<u64>, cx: &mut App) {
    if let Some(view) = current(cx) {
        view.update(cx, |me, cx| me.changed(profile, cx));
    }
}
