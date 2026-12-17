use std::{rc::Rc, time::Duration};

use gpui::{Context, SharedString};

use crate::link_preview::Closed;

use super::{Shell, Space, live_folders::LiveSource};

const OFFER_TIME: Duration = Duration::from_secs(5);
const ARCHIVE_NOT_CLEARED: &str =
    "This engine can’t clear one profile’s archive. Nothing was cleared.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct What {
    pub menu: &'static str,
    pub toast: Option<&'static str>,
}

impl What {
    const fn quiet(menu: &'static str) -> Self {
        What { menu, toast: None }
    }

    const fn said(menu: &'static str, toast: &'static str) -> Self {
        What {
            menu,
            toast: Some(toast),
        }
    }

    pub const CLOSE_TAB: What = What::said("Close Tab", "Tab closed");
    pub const CLOSE_TABS: What = What::said("Close Tabs", "Tabs closed");
    pub const CLOSE_PREVIEW: What = What::quiet("Close Link Preview");
    pub const PIN: What = What::quiet("Pin Tab");
    pub const UNPIN: What = What::quiet("Unpin Tab");
    pub const PIN_TABS: What = What::quiet("Pin Tabs");
    pub const UNPIN_TABS: What = What::quiet("Unpin Tabs");
    pub const MOVE_TABS_TO_SPACE: What = What::said("Move to Space", "Tabs Moved to Space");
    pub const UNGROUP: What = What::said("Ungroup", "Group removed");
    pub const NEW_FOLDER: What = What::quiet("New Folder");
    pub const ADD_FAVORITE: What = What::quiet("Add to Favorites");
    pub const REMOVE_FAVORITE: What = What::quiet("Remove from Favorites");
    pub const SAVE_ADDRESS: What = What::said("Change Saved Address", "Saved address updated");
    pub const MOVE_TAB: What = What::quiet("Move Tab");
    pub const MOVE_TO_WINDOW: What = What::quiet("Move Tab to Window");
    pub const MERGE_WINDOWS: What = What::quiet("Merge All Windows");
    pub const MOVE_FAVORITE: What = What::quiet("Move Favorite");
    pub const MOVE_TO_SPACE: What = What::said("Move to Space", "Tab Moved to Space");
    pub const MOVE_SPACE_TO_PROFILE: What =
        What::said("Move Space to Profile", "Space Moved to Profile");
    pub const MOVE_FOLDER_TO_SPACE: What = What::said("Move to Space", "Folder Moved to Space");
    pub const REMOVE_FROM_SPLIT: What = What::quiet("Remove from Split");
    pub const SPLIT: What = What::quiet("Split View");
    pub const CONVERT_VERTICAL: What = What::quiet("Convert to Vertical Split View");
    pub const CONVERT_HORIZONTAL: What = What::quiet("Convert to Horizontal Split View");
    pub const RENAME_TAB: What = What::quiet("Rename Tab");
    pub const RENAME_SPLIT: What = What::quiet("Rename Split View");
    pub const RENAME_FOLDER: What = What::quiet("Rename Folder");
    pub const RENAME_SPACE: What = What::quiet("Rename Space");
    pub const CLEAR: What = What::quiet("Clear");
    pub const SORT_BY_SITE: What = What::quiet("Sort by Site");
    pub const SORT_TABS: What = What::quiet("Sort Tabs");
    pub const REMOVE_ARCHIVED: What = What::quiet("Remove from Archive");
    pub const CLEAR_ARCHIVE: What = What::said("Clear Archive", "Archive Cleared");
    pub const DELETE_BOOST: What = What::said("Delete Boost", "Boost Deleted");
    pub const BACK_TO_PINNED_URL: What = What::quiet("Back to Pinned URL");
    pub const CLEAR_HISTORY: What = What::quiet("Clear History");
    pub const REMOVE_FROM_HISTORY: What = What::quiet("Remove from History");
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spot {
    pub(super) space: u64,
    at: At,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Favorite(usize),
    Pinned { folder: u64, index: usize },
    Today { folder: u64, index: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Folder {
    id: u64,
    space: u64,
    name: SharedString,
    open: bool,
    container: u64,
    index: usize,
    children: Vec<u64>,
    live: Option<LiveSource>,
    today: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Prop {
    TabName(u64),
    SavedAddress(u64),
    FolderName(u64),
    SplitName(u64),
    SpaceName(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Look {
    pub stacked: bool,
    pub layout: SharedString,
    pub shares: Vec<f64>,
    pub middle: Option<usize>,
    pub name: SharedString,
    pub icon: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ArchiveScope {
    Entry(u64),
    Profile(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Edit {
    Batch {
        space: u64,
        tabs: Vec<u64>,
        show: Option<u64>,
        rows: Vec<u64>,
        groups: Vec<Folder>,
        reopen: bool,
    },
    Reopen {
        tabs: Vec<u64>,
        show: Option<u64>,
    },
    Close(Vec<u64>),
    Repin {
        tabs: Vec<(u64, String)>,
        spot: Spot,
    },
    Remove(u64),
    Return {
        tab: u64,
        window: u64,
        close: bool,
    },
    Merge(Vec<u64>),
    Unmerge(Vec<u64>),
    Put {
        tab: u64,
        spot: Spot,
        url: String,
    },
    Restore(Folder),
    Delete(u64),
    Relive {
        folder: u64,
        source: LiveSource,
    },
    Unlive(u64),
    Join {
        tab: u64,
        with: u64,
        left: bool,
    },
    Separate(u64),
    Split {
        tab: u64,
        with: u64,
        left: bool,
        look: Look,
    },
    MoveSplit {
        tabs: Vec<u64>,
        look: Look,
        spot: Spot,
    },
    RejoinFavorite {
        tabs: Vec<u64>,
        look: Look,
        index: usize,
    },
    SeparateFavorite(u64),
    Unsplit {
        tab: u64,
        back: Box<Edit>,
    },
    Stack {
        tab: u64,
        stacked: bool,
    },
    Set(Prop, Value),
    UndoClear {
        space: u64,
        clear: u64,
    },
    Clear(u64),
    Order {
        space: u64,
        rows: Vec<u64>,
    },
    Unsort {
        space: u64,
        made: Vec<u64>,
        joined: Vec<u64>,
        rows: Vec<u64>,
    },
    UndoDeleteSpace(u64),
    DeleteSpace(u64),
    SpaceProfile {
        space: u64,
        profile: u64,
    },
    SendBack {
        in_space: u64,
        back_to: u64,
        url: SharedString,
        pinned: bool,
    },
    Export {
        space: u64,
        into: u64,
    },
    UndoExport {
        space: u64,
        into: u64,
        back: Box<Edit>,
    },
    UndoArchive {
        removal: u64,
        scope: ArchiveScope,
    },
    Archive(ArchiveScope),
    Many(Vec<Edit>),
    ReopenPreview(Closed),
    ClosePreview(Closed),
    UndeleteTask(SharedString),
    DeleteTask(SharedString),
    PutBackSuggestion(u64),
    RemoveSuggestion(u64),
    RestoreBoard {
        profile: u64,
        id: String,
        tabs: Vec<Edit>,
    },
    DeleteBoard {
        profile: u64,
        id: String,
    },
    RestoreBoost {
        profile: u64,
        gone: crate::boosts::Gone,
    },
    DeleteBoost {
        profile: u64,
        site: String,
    },
    Follow {
        tab: u64,
        url: String,
    },
    BackToPinnedUrl(u64),
    Wake {
        tab: u64,
        url: String,
        show: bool,
    },
    Sleep(u64),
    RestoreThread {
        profile: u64,
        past: Box<crate::agent_history::Past>,
    },
    DeleteThread {
        profile: u64,
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry {
    pub what: What,
    pub edit: Edit,
}

#[derive(Default)]
pub(super) struct History {
    stack: woven_state::undo::History<Entry>,
    todo: Vec<Edit>,
    done: Vec<Edit>,
}

impl History {
    pub(super) fn titles(&self) -> (Option<&'static str>, Option<&'static str>) {
        let title = |undoing| self.stack.last(undoing).map(|entry| entry.what.menu);
        (title(true), title(false))
    }

    fn holds(&self, edit: &Edit) -> bool {
        self.stack.undos().iter().any(|entry| entry.edit == *edit)
    }

    fn forget(&mut self, edit: &Edit) -> bool {
        let kept = self.stack.undos().len();
        self.stack.retain_undos(|entry| entry.edit != *edit);
        self.stack.undos().len() < kept
    }

    fn rekey(&mut self, from: u64, to: u64) {
        for entry in self.stack.iter_mut() {
            entry.edit.rekey(from, to);
        }
        for edit in self.todo.iter_mut().chain(&mut self.done) {
            edit.rekey(from, to);
        }
    }
}

impl Edit {
    fn rekey(&mut self, from: u64, to: u64) {
        let id = |id: &mut u64| {
            if *id == from {
                *id = to;
            }
        };
        let ids = |ids: &mut Vec<u64>| ids.iter_mut().for_each(|each| id_of(each, from, to));
        match self {
            Edit::Batch {
                tabs,
                show,
                rows,
                groups,
                ..
            } => {
                ids(tabs);
                ids(rows);
                if let Some(tab) = show {
                    id(tab);
                }
                for group in groups {
                    id(&mut group.id);
                    ids(&mut group.children);
                }
            }
            Edit::Reopen { tabs, show } => {
                ids(tabs);
                show.iter_mut().for_each(|each| id_of(each, from, to));
            }
            Edit::Close(tabs)
            | Edit::Merge(tabs)
            | Edit::Unmerge(tabs)
            | Edit::Order { rows: tabs, .. } => ids(tabs),
            Edit::Unsort {
                made, joined, rows, ..
            } => {
                ids(made);
                ids(joined);
                ids(rows);
            }
            Edit::Repin { tabs, spot } => {
                tabs.iter_mut().for_each(|(each, _)| id_of(each, from, to));
                if let At::Pinned { folder, .. } = &mut spot.at {
                    id(folder);
                }
            }
            Edit::Remove(tab) => id(tab),
            Edit::Return { tab, .. } => id(tab),
            Edit::Put { tab, spot, .. } => {
                id(tab);
                if let At::Pinned { folder, .. } | At::Today { folder, .. } = &mut spot.at {
                    id(folder);
                }
            }
            Edit::Restore(folder) => {
                id(&mut folder.id);
                id(&mut folder.container);
                ids(&mut folder.children);
            }
            Edit::Delete(folder) | Edit::Unlive(folder) | Edit::Relive { folder, .. } => id(folder),
            Edit::Join { tab, with, .. } => {
                id(tab);
                id(with);
            }
            Edit::Separate(tab) | Edit::Stack { tab, .. } | Edit::SeparateFavorite(tab) => id(tab),
            Edit::RejoinFavorite { tabs, .. } => ids(tabs),
            Edit::Split { tab, with, .. } => {
                id(tab);
                id(with);
            }
            Edit::Unsplit { tab, back } => {
                id(tab);
                back.rekey(from, to);
            }
            Edit::MoveSplit { tabs, spot, .. } => {
                ids(tabs);
                if let At::Pinned { folder, .. } | At::Today { folder, .. } = &mut spot.at {
                    id(folder);
                }
            }
            Edit::ReopenPreview(closed) | Edit::ClosePreview(closed) => id(&mut closed.over),
            Edit::UndeleteTask(_) | Edit::DeleteTask(_) => {}
            Edit::PutBackSuggestion(_) | Edit::RemoveSuggestion(_) => {}
            Edit::RestoreBoard { tabs, .. } => tabs.iter_mut().for_each(|tab| tab.rekey(from, to)),
            Edit::DeleteBoard { .. }
            | Edit::RestoreBoost { .. }
            | Edit::DeleteBoost { .. }
            | Edit::RestoreThread { .. }
            | Edit::DeleteThread { .. } => {}
            Edit::Follow { tab, .. }
            | Edit::BackToPinnedUrl(tab)
            | Edit::Wake { tab, .. }
            | Edit::Sleep(tab) => id(tab),
            Edit::Set(prop, _) => match prop {
                Prop::TabName(each)
                | Prop::SavedAddress(each)
                | Prop::FolderName(each)
                | Prop::SplitName(each) => id(each),
                Prop::SpaceName(_) => {}
            },
            Edit::UndoClear { .. }
            | Edit::Clear(_)
            | Edit::UndoDeleteSpace(_)
            | Edit::DeleteSpace(_)
            | Edit::SpaceProfile { .. }
            | Edit::SendBack { .. }
            | Edit::Export { .. }
            | Edit::UndoArchive { .. }
            | Edit::Archive(_) => {}
            Edit::Many(edits) => edits.iter_mut().for_each(|edit| edit.rekey(from, to)),
            Edit::UndoExport { back, .. } => back.rekey(from, to),
        }
    }

    fn order(&self) -> (u8, usize) {
        match self {
            Edit::Restore(_) | Edit::Unsplit { .. } => (0, 0),
            Edit::Put { spot, .. } => match spot.at {
                At::Favorite(index) | At::Pinned { index, .. } | At::Today { index, .. } => {
                    (1, index)
                }
            },
            Edit::Delete(_) | Edit::Split { .. } => (2, 0),
            _ => (1, 0),
        }
    }

    pub(super) fn apply(self, shell: &mut Shell, cx: &mut Context<Shell>) -> Option<Edit> {
        match self {
            Edit::RestoreBoost { profile, gone } => {
                let changes = crate::boosts::with(|boosts| boosts.restore(profile, &gone));
                shell.browser.show_boosts(changes, cx);
                shell.list_boosts(cx);
                let site = gone.site().to_owned();
                Some(Edit::DeleteBoost { profile, site })
            }
            Edit::DeleteBoost { profile, site } => shell
                .take_boost(profile, &site, cx)
                .map(|gone| Edit::RestoreBoost { profile, gone }),
            Edit::Follow { tab, url } => {
                if !shell.has_tab(tab) {
                    return None;
                }
                shell.browser.follow(tab, &url, cx);
                Some(Edit::BackToPinnedUrl(tab))
            }
            Edit::Wake { tab, url, show } => {
                if !shell.has_tab(tab) {
                    return None;
                }
                shell.browser.follow(tab, &url, cx);
                if show {
                    shell.select(tab, cx);
                }
                Some(Edit::Sleep(tab))
            }
            Edit::Sleep(tab) => {
                if !shell.has_tab(tab) {
                    return None;
                }
                let wake = shell.wake_at(tab);
                shell.show_the_tab_before(tab, false, cx);
                shell.browser.close(tab, false, &|tab| shell.url(tab), cx);
                wake
            }
            Edit::BackToPinnedUrl(tab) => {
                if !shell.has_tab(tab) {
                    return None;
                }
                shell.take_back_to_pinned_url(tab, cx)
            }
            Edit::RestoreThread { profile, past } => {
                let read = crate::agent_history::read(&shell.browser.agent_history(profile));
                let id = past.id.clone();
                let entries = crate::agent_history::restored(read, *past);
                shell
                    .browser
                    .set_agent_history(profile, &crate::agent_history::write(&entries));
                shell.filter(true, cx);
                Some(Edit::DeleteThread { profile, id })
            }
            Edit::DeleteThread { profile, id } => {
                let read = crate::agent_history::read(&shell.browser.agent_history(profile));
                let past = read.iter().find(|past| past.id == id)?.clone();
                let entries = crate::agent_history::deleted(read, &id);
                shell
                    .browser
                    .set_agent_history(profile, &crate::agent_history::write(&entries));
                shell.filter(true, cx);
                let past = Box::new(past);
                Some(Edit::RestoreThread { profile, past })
            }
            Edit::UndeleteTask(agent) => {
                shell
                    .browser
                    .task(agent.clone(), crate::agents::task::TaskAction::Undelete, cx);
                Some(Edit::DeleteTask(agent))
            }
            Edit::DeleteTask(agent) => {
                shell
                    .browser
                    .task(agent.clone(), crate::agents::task::TaskAction::Delete, cx);
                Some(Edit::UndeleteTask(agent))
            }
            Edit::RestoreBoard { profile, id, tabs } => {
                shell.restore_board(profile, id.clone(), tabs, cx);
                Some(Edit::DeleteBoard { profile, id })
            }
            Edit::DeleteBoard { profile, id } => shell.take_board(profile, id, cx),
            Edit::Batch {
                space,
                tabs,
                show,
                mut rows,
                mut groups,
                reopen,
            } => {
                if !reopen {
                    if shell.space != space
                        || tabs.iter().any(|&t| {
                            !shell.today().contains(&t) || !shell.safe_for_bulk_close(t, cx)
                        })
                    {
                        return None;
                    }
                    return shell.close_batch_now(tabs, cx);
                }
                let mut opened = Vec::new();
                let mut focus = None;
                for old in tabs {
                    let tab = shell.browser.reopen_tab(old, cx);
                    if tab == 0 {
                        continue;
                    }
                    shell.history.rekey(old, tab);
                    for row in &mut rows {
                        id_of(row, old, tab);
                    }
                    for group in &mut groups {
                        for child in &mut group.children {
                            id_of(child, old, tab);
                        }
                    }
                    if show == Some(old) {
                        focus = Some(tab);
                    }
                    opened.push(tab);
                }
                if opened.is_empty() {
                    return None;
                }
                for group in groups {
                    if shell.is_folder_anywhere(group.id) {
                        for (at, &tab) in group.children.iter().enumerate() {
                            if opened.contains(&tab) {
                                shell.browser.move_tab(tab, false, group.id, at, cx);
                            }
                        }
                    } else {
                        let children: Vec<_> = group
                            .children
                            .iter()
                            .copied()
                            .filter(|id| opened.contains(id))
                            .collect();
                        if children.len() < 2 {
                            continue;
                        }
                        let new = shell.browser.create_today_folder(
                            group.space,
                            &group.name,
                            &children,
                            cx,
                        );
                        if new != 0 {
                            shell.history.rekey(group.id, new);
                            for row in &mut rows {
                                id_of(row, group.id, new);
                            }
                            if !group.open {
                                shell.browser.set_folder_open(new, false, cx);
                            }
                        }
                    }
                }
                shell.browser.unsort_today(space, &[], &[], &rows, cx);
                if let Some(tab) = focus {
                    shell.select(tab, cx);
                }
                Some(Edit::Batch {
                    space,
                    tabs: opened,
                    show: None,
                    rows: Vec::new(),
                    groups: Vec::new(),
                    reopen: false,
                })
            }
            Edit::Reopen { tabs: closed, show } => {
                let mut tabs = Vec::new();
                let mut shown = None;
                for old in closed {
                    let new = shell.browser.reopen_tab(old, cx);
                    if new != 0 {
                        shell.history.rekey(old, new);
                        tabs.push(new);
                        if show == Some(old) {
                            shown = Some(new);
                        }
                    }
                }
                if let Some(tab) = shown {
                    shell.select(tab, cx);
                }
                (!tabs.is_empty()).then_some(Edit::Close(tabs))
            }
            Edit::Close(tabs) => {
                let tabs: Vec<u64> = tabs.into_iter().filter(|&tab| shell.has_tab(tab)).collect();
                let show = shell.shown_among(&tabs);
                for &tab in tabs.iter().rev() {
                    (shell.browser).close(tab, false, &|tab| shell.url(tab), cx);
                }
                (!tabs.is_empty()).then_some(Edit::Reopen { tabs, show })
            }
            Edit::Repin { tabs: closed, spot } => {
                let At::Pinned { folder, index } = spot.at else {
                    return None;
                };
                let mut tabs = Vec::new();
                for (old, url) in closed.into_iter().rev() {
                    let new = shell.browser.reopen_tab(old, cx);
                    if new != 0 {
                        shell.history.rekey(old, new);
                        tabs.push((new, url));
                    }
                }
                let &(first, _) = tabs.last()?;
                shell.browser.move_tab(first, true, folder, index, cx);
                for (tab, url) in tabs.iter().filter(|(_, url)| !url.is_empty()) {
                    shell.browser.set_pinned_url(*tab, url, cx);
                }
                Some(Edit::Remove(first))
            }
            Edit::Return { tab, window, close } => {
                let here = shell.browser.window();
                shell.browser.show_in_window(window, tab, cx);
                if close {
                    shell.browser.close_window(cx);
                }
                Some(Edit::Return {
                    tab,
                    window: here,
                    close: false,
                })
            }
            Edit::Merge(tabs) => shell.merge_tabs_here(tabs, cx).map(Edit::Unmerge),
            Edit::Unmerge(tabs) => {
                let tabs: Vec<u64> = tabs.into_iter().filter(|&tab| shell.has_tab(tab)).collect();
                for &tab in &tabs {
                    shell
                        .browser
                        .tab_to_new_window(tab, None, Default::default(), cx);
                }
                (!tabs.is_empty()).then_some(Edit::Merge(tabs))
            }
            Edit::Remove(tab) => {
                let back = shell.repin_of(tab)?;
                shell.unpin_and_close(tab, cx);
                Some(back)
            }
            Edit::Put { tab, spot, url } => {
                let now = shell.spot_of(tab)?;
                let was = shell.browser.pinned_url(tab);
                shell.put(tab, &now, &spot, cx);
                if !url.is_empty() && !matches!(spot.at, At::Today { .. }) {
                    shell.browser.set_pinned_url(tab, &url, cx);
                }
                Some(Edit::Put {
                    tab,
                    spot: now,
                    url: was,
                })
            }
            Edit::Restore(folder) => {
                let made = shell.restore_folder(&folder, true, cx)?;
                shell.history.rekey(folder.id, made);
                Some(Edit::Delete(made))
            }
            Edit::Delete(folder) => {
                let snapshot = shell.folder_snapshot(folder)?;
                shell.browser.delete_folder(folder, cx);
                Some(snapshot)
            }
            Edit::Relive { folder, source } => {
                let Some(Edit::Restore(mut snapshot)) = shell.folder_snapshot(folder) else {
                    return None;
                };
                snapshot.live = Some(source);
                let made = shell.restore_folder(&snapshot, false, cx)?;
                shell.browser.delete_folder(folder, cx);
                shell.history.rekey(folder, made);
                Some(Edit::Unlive(made))
            }
            Edit::Unlive(folder) => shell.convert_live_folder_now(folder, cx),
            Edit::Join { tab, with, left } => {
                if !shell.has_tab(tab) || !shell.has_tab(with) {
                    return None;
                }
                shell.browser.split_with(tab, with, left, cx);
                Some(Edit::Separate(tab))
            }
            Edit::MoveSplit { tabs, look, spot } => {
                let first = *tabs.first()?;
                let now = shell.spot_of(first)?;
                if now.space != spot.space {
                    shell.move_split(&tabs, &look, spot.space, cx);
                }
                match spot.at {
                    At::Pinned { folder, index } => {
                        shell.browser.move_tab(first, true, folder, index, cx)
                    }
                    At::Today { folder, index } => {
                        shell.browser.move_tab(first, false, folder, index, cx)
                    }
                    At::Favorite(_) => {}
                }
                Some(Edit::MoveSplit {
                    tabs,
                    look,
                    spot: now,
                })
            }
            Edit::Separate(tab) => {
                let join = shell.join_of(tab)?;
                shell.browser.separate(tab, cx);
                Some(join)
            }
            Edit::RejoinFavorite { tabs, look, index } => {
                if !tabs.iter().all(|&tab| shell.has_tab(tab)) {
                    return None;
                }
                let first = tabs[0];
                let shown = shell.selected;
                shell.browser.move_tab(first, false, 0, 0, cx);
                shell.join_again(&tabs, &look, cx);
                shell.browser.move_split_to_favorites(first, index, cx);
                if !tabs.contains(&shown) && shell.has_tab(shown) {
                    shell.browser.select(shown, cx);
                }
                Some(Edit::SeparateFavorite(first))
            }
            Edit::SeparateFavorite(tab) => shell.separate_favorite_now(tab, cx),
            Edit::Split {
                tab,
                with,
                left,
                look,
            } => {
                if !shell.has_tab(tab) || !shell.has_tab(with) {
                    return None;
                }
                let undo = shell.unsplit_of(tab, with)?;
                shell.browser.split_with(tab, with, left, cx);
                if let Some(index) = look.middle {
                    shell.browser.move_in_split(tab, index, cx);
                }
                shell.give_look(with, &look, cx);
                Some(undo)
            }
            Edit::Unsplit { tab, back } => {
                let Some(Edit::Join { with, left, .. }) = shell.join_of(tab) else {
                    return None;
                };
                let (panes, mut look) = shell.split_of(tab)?;
                look.middle = panes
                    .iter()
                    .position(|&id| id == tab)
                    .filter(|i| *i > 0 && *i + 1 < panes.len());
                let shown = shell.selected;
                match *back {
                    join @ Edit::Join { .. } => {
                        if join.apply(shell, cx).is_none() {
                            shell.browser.separate(tab, cx);
                        }
                    }
                    put => {
                        shell.browser.separate(tab, cx);
                        put.apply(shell, cx);
                    }
                }
                if shown != tab && panes.contains(&shown) {
                    shell.browser.select(shown, cx);
                }
                Some(Edit::Split {
                    tab,
                    with,
                    left,
                    look,
                })
            }
            Edit::Stack { tab, stacked } => {
                let now = shell.split_of(tab)?.1.stacked;
                shell.browser.set_split_stacked(tab, stacked, cx);
                Some(Edit::Stack { tab, stacked: now })
            }
            Edit::Set(prop, value) => {
                let now = shell.value_of(prop)?;
                shell.set_prop(prop, &value, cx);
                Some(Edit::Set(prop, now))
            }
            Edit::UndoClear { space, clear } => {
                (shell.browser.undo_clear(clear, cx) > 0).then_some(Edit::Clear(space))
            }
            Edit::Clear(space) => {
                if shell.space != space {
                    return None;
                }
                let clear = shell.clear_now(cx)?;
                Some(Edit::UndoClear { space, clear })
            }
            Edit::Order { space, rows } => {
                let rows = shell.order_today(space, &rows, cx)?;
                Some(Edit::Order { space, rows })
            }
            Edit::Unsort {
                space,
                made,
                joined,
                rows,
            } => {
                shell.browser.unsort_today(space, &made, &joined, &rows, cx);
                None
            }
            Edit::UndoDeleteSpace(space) => shell
                .browser
                .undo_delete_space(space, cx)
                .then_some(Edit::DeleteSpace(space)),
            Edit::DeleteSpace(space) => shell
                .browser
                .delete_space(space, cx)
                .then_some(Edit::UndoDeleteSpace(space)),
            Edit::SpaceProfile { space, profile } => {
                let was = shell.spaces.iter().find(|each| each.id == space)?.profile;
                let known = shell.profiles.iter().any(|(each, _)| *each == profile);
                if !known || was == profile {
                    return None;
                }
                if !shell.set_space_profile_or_tell(space, profile, cx) {
                    return None;
                }
                Some(Edit::SpaceProfile {
                    space,
                    profile: was,
                })
            }
            Edit::SendBack {
                in_space,
                back_to,
                url,
                pinned,
            } => {
                let tab = shell
                    .spaces
                    .iter()
                    .find(|each| each.id == in_space)
                    .and_then(|space| {
                        let rows = if pinned { &space.pinned } else { &space.today };
                        (rows.iter().copied())
                            .find(|&row| !space.is_folder(row) && shell.url(row) == url)
                    })?;
                shell
                    .browser
                    .move_to_space(tab, back_to, &|tab| shell.url(tab), cx);
                Some(Edit::SendBack {
                    in_space: back_to,
                    back_to: in_space,
                    url,
                    pinned,
                })
            }
            Edit::Export { space, into } => {
                let back = shell.export_now(space, into, cx)?;
                Some(Edit::UndoExport {
                    space,
                    into,
                    back: Box::new(back),
                })
            }
            Edit::UndoExport { space, into, back } => {
                back.apply(shell, cx)?;
                Some(Edit::Export { space, into })
            }
            Edit::UndoArchive { removal, scope } => {
                (shell.browser.undo_archive_remove(removal, cx) > 0).then_some(Edit::Archive(scope))
            }
            Edit::Archive(scope) => {
                let removal = match scope {
                    ArchiveScope::Entry(id) => shell.browser.remove_archived(id, cx),
                    ArchiveScope::Profile(profile) => {
                        (shell.browser.clear_profile_archive(profile, cx)).unwrap_or(0)
                    }
                };
                (removal != 0).then_some(Edit::UndoArchive { removal, scope })
            }
            Edit::Many(mut edits) => {
                edits.sort_by_key(Edit::order);
                edits.reverse();
                let todo = std::mem::replace(&mut shell.history.todo, edits);
                let done = std::mem::take(&mut shell.history.done);
                while let Some(edit) = shell.history.todo.pop() {
                    if let Some(back) = edit.apply(shell, cx) {
                        shell.history.done.push(back);
                    }
                }
                shell.history.todo = todo;
                let back = std::mem::replace(&mut shell.history.done, done);
                (!back.is_empty()).then_some(Edit::Many(back))
            }
            Edit::ReopenPreview(closed) => shell
                .reopen_preview(&closed, "undo", cx)
                .then_some(Edit::ClosePreview(closed)),
            Edit::ClosePreview(closed) => (shell.browser.close_preview(closed.over, cx))
                .then_some(Edit::ReopenPreview(closed)),
            Edit::PutBackSuggestion(removal) => {
                let back = shell.browser.undo_remove_suggestion(removal, cx);
                shell.history_put_back(back, cx);
                back.then_some(Edit::RemoveSuggestion(removal))
            }
            Edit::RemoveSuggestion(removal) => {
                let again = shell.browser.redo_remove_suggestion(removal, cx);
                shell.history_put_back(again, cx);
                again.then_some(Edit::PutBackSuggestion(removal))
            }
        }
    }
}

fn id_of(id: &mut u64, from: u64, to: u64) {
    if *id == from {
        *id = to;
    }
}

impl Shell {
    pub(super) fn keep(&mut self, what: What, edit: Option<Edit>, cx: &mut Context<Self>) {
        let Some(edit) = edit.filter(|_| !self.blank) else {
            return;
        };
        let reopens_nothing = |edit: &Edit| {
            matches!(
                edit,
                Edit::Batch { reopen: true, .. }
                    | Edit::Reopen { .. }
                    | Edit::Repin { .. }
                    | Edit::UndoClear { .. }
            )
        };
        if reopens_nothing(&edit)
            || matches!(&edit, Edit::Many(edits) if edits.iter().any(reopens_nothing))
        {
            self.closed_preview = None;
            self.closed_pinned = None;
        }
        self.history.stack.keep(Entry { what, edit });
        match what.toast {
            Some(words) => self.offer_undo(words, cx),
            None => self.withdraw_offer(cx),
        }
        self.send_edit_titles(false, cx);
    }

    pub fn undo_offer_visible(&self, cx: &gpui::App) -> bool {
        self.desktop.active && self.undo_offered && self.browser.undo_toast_showing(cx)
    }

    pub(super) fn undo(&mut self, cx: &mut Context<Self>) -> bool {
        self.step(true, false, cx)
    }

    pub(super) fn redo(&mut self, cx: &mut Context<Self>) -> bool {
        self.step(false, false, cx)
    }

    pub fn suggestion_removed(&mut self, removal: u64, cx: &mut Context<Self>) {
        let edit = (removal != 0).then_some(Edit::PutBackSuggestion(removal));
        self.keep(What::REMOVE_FROM_HISTORY, edit, cx);
    }

    pub(super) fn undo_journal(&mut self, removal: u64, cx: &mut Context<Self>) -> bool {
        let own = self.history.stack.last(true).is_some_and(|entry| {
            matches!(entry.edit,
            Edit::UndoArchive{removal:id,scope:ArchiveScope::Entry(_)}|Edit::PutBackSuggestion(id) if removal==id)
        });
        own && self.undo(cx)
    }

    pub fn step_suggestion_removal(&mut self, undoing: bool, cx: &mut Context<Self>) -> bool {
        self.step(undoing, true, cx)
    }

    fn step(&mut self, undoing: bool, removals: bool, cx: &mut Context<Self>) -> bool {
        if self.blank {
            return false;
        }
        let removal = |history: &History| {
            history.stack.last(undoing).is_some_and(|entry| {
                matches!(
                    entry.edit,
                    Edit::PutBackSuggestion(_) | Edit::RemoveSuggestion(_)
                )
            })
        };
        if removals && !removal(&self.history) {
            return false;
        }
        self.withdraw_offer(cx);
        let done = loop {
            if removals && !removal(&self.history) {
                break false;
            }
            let Some(Entry { what, edit }) = self.history.stack.pop(undoing) else {
                break false;
            };
            if matches!(edit, Edit::Unsort { .. }) {
                edit.apply(self, cx);
                break true;
            }
            if let Some(inverse) = edit.apply(self, cx) {
                let inverse = Entry {
                    what,
                    edit: inverse,
                };
                self.history.stack.push_inverse(undoing, inverse);
                break true;
            }
        };
        let (verb, result) = (
            if undoing { "undo" } else { "redo" },
            if done { "done" } else { "none" },
        );
        log!("browser: {verb} {result}");
        self.send_edit_titles(false, cx);
        done
    }

    fn offer_undo(&mut self, words: &str, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        let undo = Rc::new(move |cx: &mut gpui::App| {
            shell.update(cx, |shell, cx| shell.undo(cx)).ok();
        });
        self.browser.toast_undo(words, undo, OFFER_TIME, cx);
        self.undo_offered = true;
    }

    fn withdraw_offer(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.undo_offered) {
            self.browser.hide_undo_toast(cx);
        }
    }

    pub(super) fn send_edit_titles(&mut self, always: bool, cx: &mut Context<Self>) {
        let titles = self.history.titles();
        if always || titles != self.edit_titles {
            self.edit_titles = titles;
            self.browser.set_edit_titles(titles.0, titles.1, cx);
        }
    }

    pub fn preview_closed(&mut self, closed: Closed, undone: bool, cx: &mut Context<Self>) {
        if self.blank {
            return;
        }
        self.closed_preview = Some(closed.clone());
        self.closed_pinned = None;
        if !undone {
            self.keep(What::CLOSE_PREVIEW, Some(Edit::ReopenPreview(closed)), cx);
        }
        self.update_menus(cx);
    }

    fn reopen_preview(&mut self, closed: &Closed, via: &str, cx: &mut Context<Self>) -> bool {
        if !self.has_tab(closed.over) {
            return false;
        }
        let Some(page) = self.preview_page() else {
            return false;
        };
        if !self.shows(closed.over) {
            self.select(closed.over, cx);
        }
        self.closed_preview = None;
        log!(
            "browser: link preview reopened over {} via {via}",
            closed.over
        );
        self.browser
            .open_preview(closed.over, closed.url.clone(), closed.link, page, cx);
        true
    }

    pub(super) fn reopens_closed(&self) -> bool {
        let pinned = (self.closed_pinned.as_ref()).is_some_and(|back| self.history.holds(back));
        (self.closed_preview.as_ref()).is_some_and(|closed| self.has_tab(closed.over))
            || pinned
            || self.browser.reopens_closed()
    }

    pub(super) fn reopen_closed(&mut self, cx: &mut Context<Self>) {
        self.reopen_last_closed(cx);
        self.update_menus(cx);
    }

    fn reopen_last_closed(&mut self, cx: &mut Context<Self>) {
        if let Some(closed) = self.closed_preview.clone()
            && self.reopen_preview(&closed, "reopen-closed-tab", cx)
        {
            self.history.forget(&Edit::ReopenPreview(closed));
            self.send_edit_titles(false, cx);
            return;
        }
        self.closed_preview = None;
        if let Some(back) = self.closed_pinned.take() {
            if self.history.forget(&back) && back.apply(self, cx).is_some() {
                self.send_edit_titles(false, cx);
                return;
            }
        }
        self.browser.reopen_closed_tab(cx);
    }

    fn wake_of(&self, tab: u64) -> Option<Edit> {
        let page = self.page(tab);
        let pinned = self
            .spot_of(tab)
            .is_some_and(|spot| !matches!(spot.at, At::Today { .. }));
        (pinned && page.away_from_pinned_url && !page.unloaded)
            .then(|| self.wake_at(tab))
            .flatten()
    }

    fn wake_at(&self, tab: u64) -> Option<Edit> {
        let url = self.page(tab).url.to_string();
        let web = url.starts_with("https://") || url.starts_with("http://");
        web.then(|| Edit::Wake {
            tab,
            url,
            show: self.shown_among(&[tab]).is_some(),
        })
    }

    fn close_batch_now(&mut self, tabs: Vec<u64>, cx: &mut Context<Self>) -> Option<Edit> {
        let space = self.space;
        let here = self.shown_space()?;
        let rows: Vec<_> = self
            .today_rows(space)
            .into_iter()
            .map(|(row, _)| row)
            .collect();
        let touched: std::collections::HashSet<_> = tabs
            .iter()
            .map(|&id| here.folder_of(id))
            .filter(|&id| id != 0)
            .collect();
        let groups = touched
            .into_iter()
            .filter_map(|id| match self.folder_snapshot(id)? {
                Edit::Restore(f) => Some(f),
                _ => None,
            })
            .collect();
        let show = self.shown_among(&tabs);
        self.unchoose(cx);
        for &tab in tabs.iter().rev() {
            self.browser.close(tab, false, &|id| self.url(id), cx);
        }
        Some(Edit::Batch {
            space,
            tabs,
            show,
            rows,
            groups,
            reopen: true,
        })
    }

    pub(super) fn close_regular_batch(&mut self, tabs: Vec<u64>, cx: &mut Context<Self>) {
        if tabs.is_empty() {
            return;
        }
        let edit = self.close_batch_now(tabs, cx);
        self.keep(What::CLOSE_TABS, edit, cx);
    }

    pub(super) fn close_tab(&mut self, tab: u64, split: bool, cx: &mut Context<Self>) {
        let wake = (!split).then(|| self.wake_of(tab)).flatten();
        let closing = self
            .spot_of(tab)
            .filter(|spot| matches!(spot.at, At::Today { .. }));
        if closing.is_none()
            && !split
            && let Some(join) = self.join_of(tab)
        {
            self.browser.close(tab, false, &|tab| self.url(tab), cx);
            self.closed_preview = None;
            let edit = match wake {
                Some(wake) => Edit::Many(vec![join, wake]),
                None => join,
            };
            self.closed_pinned = (!self.blank).then(|| edit.clone());
            return self.keep(What::CLOSE_TAB, Some(edit), cx);
        }
        let tabs = match (closing, split) {
            (None, _) => Vec::new(),
            (Some(_), true) => self.panes(tab).into_iter().rev().collect(),
            (Some(_), false) => vec![tab],
        };
        let show = self.shown_among(&tabs);
        self.show_the_tab_before(tab, split, cx);
        self.browser.close(tab, split, &|tab| self.url(tab), cx);
        let what = if tabs.len() > 1 {
            What::CLOSE_TABS
        } else {
            What::CLOSE_TAB
        };
        self.keep(
            what,
            if tabs.is_empty() {
                wake
            } else {
                Some(Edit::Reopen { tabs, show })
            },
            cx,
        );
    }

    fn show_the_tab_before(&mut self, tab: u64, split: bool, cx: &mut Context<Self>) {
        let going = if split {
            self.panes(tab)
        } else {
            super::PaneList::one(tab)
        };
        let Some(space) = self
            .shown_space()
            .filter(|_| self.shown_among(&going).is_some())
        else {
            return;
        };
        let open = |other: &u64| {
            space.today.contains(other)
                || ((space.pinned.contains(other) || self.favorites.contains(other))
                    && !self.page(*other).unloaded)
        };
        let beside = self.panes(tab);
        let before = beside
            .iter()
            .find(|other| !going.contains(other) && open(other))
            .or_else(|| {
                self.recent
                    .iter()
                    .find(|other| !going.contains(other) && open(other))
            });
        self.select(before.copied().unwrap_or(0), cx);
    }

    pub(super) fn pick_pending(&self) -> bool {
        self.tab_asked() != self.selected
    }

    fn unpin_and_close(&mut self, tab: u64, cx: &mut Context<Self>) {
        self.browser.set_pinned(tab, false, cx);
        self.browser.close(tab, true, &|tab| self.url(tab), cx);
    }

    fn repin_of(&self, tab: u64) -> Option<Edit> {
        if self.is_folder_anywhere(tab) {
            return None;
        }
        let spot = self
            .spot_of(tab)
            .filter(|spot| matches!(spot.at, At::Pinned { .. }))?;
        let space = self.spaces.iter().find(|space| space.id == spot.space)?;
        let tabs = (space.panes(tab).into_iter())
            .map(|pane| (pane, self.browser.pinned_url(pane)))
            .collect();
        Some(Edit::Repin { tabs, spot })
    }

    pub(super) fn pin_tab(&mut self, tab: u64, pinned: bool, cx: &mut Context<Self>) {
        let before = self.put_back(tab);
        self.browser.set_pinned(tab, pinned, cx);
        self.keep(if pinned { What::PIN } else { What::UNPIN }, before, cx);
    }

    pub(super) fn favorite_tab(&mut self, tab: u64, index: usize, cx: &mut Context<Self>) {
        if !self.has_room_for(tab) {
            log!("browser: favorites full");
            return;
        }
        let before = self.put_back(tab);
        let moving = self.favorites.contains(&tab);
        self.make_favorite(tab, index, cx);
        self.keep(
            if moving {
                What::MOVE_FAVORITE
            } else {
                What::ADD_FAVORITE
            },
            before,
            cx,
        );
    }

    fn make_favorite(&self, tab: u64, index: usize, cx: &mut Context<Self>) {
        match self.panes(tab).len() > 1 && !self.favorites.contains(&tab) {
            true => self.browser.move_split_to_favorites(tab, index, cx),
            false => self.browser.move_to_favorites(tab, index, cx),
        }
    }

    pub(super) fn send_to_space(
        &mut self,
        tab: u64,
        space: u64,
        pin: bool,
        cx: &mut Context<Self>,
    ) {
        let same_profile = |this: &Self| {
            let profile = |id: u64| {
                this.spaces
                    .iter()
                    .find(|each| each.id == id)
                    .map(|each| each.profile)
            };
            let from = this.spot_of(tab).and_then(|spot| profile(spot.space));
            from.is_some() && from == profile(space)
        };
        let same_profile = same_profile(self);
        let before = same_profile.then(|| self.put_back(tab)).flatten();
        if self.is_folder_anywhere(tab) {
            self.browser.move_folder_to_space(tab, space, cx);
            return self.keep(What::MOVE_FOLDER_TO_SPACE, before, cx);
        }
        let pinned = matches!(
            self.spot_of(tab).map(|spot| spot.at),
            Some(At::Pinned { .. })
        );
        if pin && !pinned {
            self.browser.set_pinned(tab, true, cx);
        }
        if let Some((tabs, look)) = self.split_of(tab) {
            if !same_profile {
                for &each in &tabs {
                    (self.browser).move_to_space(each, space, &|tab| self.url(tab), cx);
                }
                return self.keep(What::MOVE_TO_SPACE, None, cx);
            }
            let spot = self.spot_of(tab);
            let before = spot.map(|spot| Edit::MoveSplit {
                tabs: tabs.clone(),
                look: look.clone(),
                spot,
            });
            self.move_split(&tabs, &look, space, cx);
            return self.keep(What::MOVE_TO_SPACE, before, cx);
        }
        let across = match (same_profile, self.spot_of(tab)) {
            (false, Some(spot)) => Some((spot.space, self.url(tab), pinned || pin)),
            _ => None,
        };
        (self.browser).move_to_space(tab, space, &|tab| self.url(tab), cx);
        let back = across.map(|(back_to, url, pinned)| Edit::SendBack {
            in_space: space,
            back_to,
            url,
            pinned,
        });
        self.keep(What::MOVE_TO_SPACE, before.or(back), cx);
    }

    pub(super) fn move_split(
        &mut self,
        tabs: &[u64],
        look: &Look,
        space: u64,
        cx: &mut Context<Self>,
    ) {
        for &tab in tabs {
            (self.browser).move_to_space(tab, space, &|tab| self.url(tab), cx);
        }
        self.join_again(tabs, look, cx);
    }

    pub(super) fn join_again(&mut self, tabs: &[u64], look: &Look, cx: &mut Context<Self>) {
        for pair in tabs.windows(2) {
            self.browser.split_with(pair[1], pair[0], false, cx);
        }
        self.give_look(tabs[0], look, cx);
    }

    fn give_look(&mut self, tab: u64, look: &Look, cx: &mut Context<Self>) {
        if !look.layout.is_empty() {
            self.browser.set_split_layout(tab, &look.layout, cx);
        } else if look.stacked {
            self.browser.set_split_stacked(tab, true, cx);
        }
        if !look.shares.is_empty() {
            self.browser.set_split_shares(tab, Some(&look.shares), cx);
        }
        if !look.name.is_empty() {
            self.browser.set_split_name(tab, &look.name, cx);
        }
        if !look.icon.is_empty() {
            self.browser.set_split_icon(tab, &look.icon, cx);
        }
    }

    pub(super) fn separate_tab(&mut self, tab: u64, cx: &mut Context<Self>) {
        let join = match (self.join_of(tab), self.split_of(tab)) {
            (Some(Edit::Join { tab, with, left }), Some((panes, mut look))) => {
                look.middle = panes
                    .iter()
                    .position(|&id| id == tab)
                    .filter(|i| *i > 0 && *i + 1 < panes.len());
                Some(Edit::Split {
                    tab,
                    with,
                    left,
                    look,
                })
            }
            (join, _) => join,
        };
        self.browser.separate(tab, cx);
        self.keep(What::REMOVE_FROM_SPLIT, join, cx);
    }

    fn separate_favorite_now(&mut self, tab: u64, cx: &mut Context<Self>) -> Option<Edit> {
        let split = self.favorite_split(tab)?;
        let tabs = split.tabs.clone();
        let look = Look {
            stacked: split.stacked,
            layout: split.layout.clone(),
            shares: split.shares.clone(),
            middle: None,
            name: split.name.clone(),
            icon: split.icon.clone(),
        };
        let Some(At::Favorite(index)) = self.spot_of(tabs[0]).map(|spot| spot.at) else {
            return None;
        };
        for &each in tabs[1..].iter().rev() {
            self.browser.separate(each, cx);
            self.browser.move_tab(each, false, 0, 0, cx);
        }
        Some(Edit::RejoinFavorite { tabs, look, index })
    }

    pub(super) fn separate_all(&mut self, tab: u64, cx: &mut Context<Self>) {
        for &each in self.panes(tab)[1..].iter().rev() {
            self.separate_tab(each, cx);
        }
    }

    pub(super) fn keep_split(&mut self, tab: u64, with: u64, cx: &mut Context<Self>) {
        let undo = self.unsplit_of(tab, with);
        let pinned = match undo {
            Some(_) => self.pin_beside(tab, with, cx),
            None => None,
        };
        let undo = match (undo, pinned) {
            (Some(undo), Some(unpin)) => Some(Edit::Many(vec![undo, unpin])),
            (undo, _) => undo,
        };
        self.keep(What::SPLIT, undo, cx);
    }

    fn pin_beside(&mut self, tab: u64, with: u64, cx: &mut Context<Self>) -> Option<Edit> {
        let (at, from) = (self.spot_of(tab)?, self.spot_of(with)?);
        let (At::Pinned { folder, index }, At::Today { .. }) = (at.at, from.at) else {
            return None;
        };
        if at.space != from.space {
            return None;
        }
        let back = self.put_back(with)?;
        self.browser.move_tab(with, true, folder, index, cx);
        Some(back)
    }

    pub fn split_opened(&mut self, tab: u64, cx: &mut Context<Self>) {
        self.keep(What::SPLIT, Some(Edit::Close(vec![tab])), cx);
    }

    pub(super) fn stack_split(&mut self, tab: u64, stacked: bool, cx: &mut Context<Self>) {
        let undo = self.split_of(tab).map(|(_, now)| Edit::Stack {
            tab,
            stacked: now.stacked,
        });
        self.browser.set_split_stacked(tab, stacked, cx);
        let what = if stacked {
            What::CONVERT_VERTICAL
        } else {
            What::CONVERT_HORIZONTAL
        };
        self.keep(what, undo, cx);
    }

    pub(super) fn change(&mut self, prop: Prop, value: Value, cx: &mut Context<Self>) {
        let before = self.value_of(prop);
        if before.as_ref() == Some(&value) {
            return;
        }
        self.set_prop(prop, &value, cx);
        let what = match prop {
            Prop::TabName(_) => What::RENAME_TAB,
            Prop::SavedAddress(_) => What::SAVE_ADDRESS,
            Prop::SplitName(_) => What::RENAME_SPLIT,
            Prop::FolderName(_) => What::RENAME_FOLDER,
            Prop::SpaceName(_) => What::RENAME_SPACE,
        };
        self.keep(what, before.map(|before| Edit::Set(prop, before)), cx);
    }

    pub(super) fn back_to_pinned_url(&mut self, tabs: Vec<u64>, cx: &mut Context<Self>) {
        let mut back: Vec<Edit> = (tabs.into_iter())
            .filter_map(|tab| self.take_back_to_pinned_url(tab, cx))
            .collect();
        let edit = match back.len() {
            0 | 1 => back.pop(),
            _ => Some(Edit::Many(back)),
        };
        self.keep(What::BACK_TO_PINNED_URL, edit, cx);
    }

    fn take_back_to_pinned_url(&mut self, tab: u64, cx: &mut Context<Self>) -> Option<Edit> {
        let url = self.page(tab).url.to_string();
        self.browser.back_to_pinned_url(tab, cx);
        let web = url.starts_with("https://") || url.starts_with("http://");
        web.then_some(Edit::Follow { tab, url })
    }

    pub(super) fn clear_history(&mut self, profile: u64, begin: i64, cx: &mut Context<Self>) {
        let removal = self.browser.clear_history(profile, begin, i64::MAX, cx);
        if removal == 0 {
            return;
        }
        log!("browser: history cleared");
        self.keep(
            What::CLEAR_HISTORY,
            Some(Edit::PutBackSuggestion(removal)),
            cx,
        );
        let undo = super::keystroke_label("cmd-z");
        (self.browser).toast(
            "History cleared ·",
            Some((&undo, "to undo")),
            OFFER_TIME,
            cx,
        );
        self.undo_offered = true;
    }

    fn history_put_back(&mut self, changed: bool, cx: &mut Context<Self>) {
        if let Some(profile) = self.learning_profile().filter(|_| changed) {
            self.history_forgotten(profile, cx);
        }
    }

    pub(super) fn empty_archive(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.personal_profile() else {
            return;
        };
        let Some(removal) = self.browser.clear_profile_archive(profile, cx) else {
            log!("browser: archive not cleared, this engine clears every profile's");
            return (self.browser).toast(ARCHIVE_NOT_CLEARED, None, OFFER_TIME, cx);
        };
        let scope = ArchiveScope::Profile(profile);
        let tabs = (removal != 0).then_some(Edit::UndoArchive { removal, scope });
        let tasks: Vec<SharedString> = (self.archived_tasks.iter())
            .filter(|task| {
                (self.spaces.iter()).any(|space| space.id == task.home && space.profile == profile)
            })
            .map(|task| task.agent.clone())
            .collect();
        for agent in &tasks {
            log!("browser: remove archived task {agent}");
            self.browser
                .task(agent.clone(), crate::agents::task::TaskAction::Delete, cx);
        }
        let mut edits: Vec<Edit> = tabs
            .into_iter()
            .chain(tasks.into_iter().map(Edit::UndeleteTask))
            .collect();
        let edit = match edits.len() {
            0 | 1 => edits.pop(),
            _ => Some(Edit::Many(edits)),
        };
        self.keep(What::CLEAR_ARCHIVE, edit, cx);
    }

    pub(super) fn spot_of(&self, tab: u64) -> Option<Spot> {
        if let Some(index) = self.favorites.iter().position(|&each| each == tab) {
            return Some(Spot {
                space: self.space,
                at: At::Favorite(index),
            });
        }
        self.spaces.iter().find_map(|space| space.spot_of(tab))
    }

    pub(super) fn shown_among(&self, tabs: &[u64]) -> Option<u64> {
        tabs.contains(&self.selected).then_some(self.selected)
    }

    pub(super) fn has_tab(&self, tab: u64) -> bool {
        self.spot_of(tab).is_some()
    }

    fn still_here(&self, row: u64) -> bool {
        self.has_tab(row) || self.is_folder_anywhere(row)
    }

    pub(super) fn put_back(&self, tab: u64) -> Option<Edit> {
        let spot = self.spot_of(tab)?;
        let url = self.browser.pinned_url(tab);
        Some(Edit::Put { tab, spot, url })
    }

    pub fn drop_on_row(&mut self, space: u64, from: u64, to: u64, cx: &mut Context<Self>) {
        if space == 0
            || self.space != space
            || from == to
            || self.is_folder(from)
            || self.in_agent_use(from, cx)
            || self.in_agent_use(to, cx)
        {
            return;
        }
        let Some(now) = self.spot_of(from).filter(|s| s.space == space) else {
            return;
        };
        let Some(mut target) = self.spot_of(to).filter(|s| s.space == space) else {
            return;
        };
        if self.is_folder(to) {
            target.at = match target.at {
                At::Pinned { .. } => At::Pinned {
                    folder: to,
                    index: 0,
                },
                At::Today { .. } => At::Today {
                    folder: to,
                    index: 0,
                },
                _ => return,
            };
        }
        if target == now {
            return;
        }
        if matches!(target.at, At::Favorite(_)) && (!self.has_room_for(from) || self.private) {
            return;
        }
        if self.private && !matches!(target.at, At::Today { .. }) {
            return;
        }
        if self.panes(from).len() > 1 && self.panes(from).contains(&to) {
            return;
        }
        let before = self.put_back(from);
        self.put(from, &now, &target, cx);
        self.keep(What::MOVE_TAB, before, cx);
        self.browser.focus_ui(cx);
    }

    fn put(&mut self, tab: u64, now: &Spot, spot: &Spot, cx: &mut Context<Self>) {
        let favorite = |at: At| matches!(at, At::Favorite(_));
        if now.space != spot.space && !favorite(now.at) && !favorite(spot.at) {
            match self.is_folder_anywhere(tab) {
                true => self.browser.move_folder_to_space(tab, spot.space, cx),
                false => (self.browser).move_to_space(tab, spot.space, &|tab| self.url(tab), cx),
            }
        }
        match spot.at {
            At::Favorite(index) => self.make_favorite(tab, index, cx),
            At::Pinned { folder, index } => match self.is_folder_anywhere(tab) {
                true => self.browser.move_folder(tab, folder, index, cx),
                false => self.browser.move_tab(tab, true, folder, index, cx),
            },
            At::Today { folder, index } => match self.is_folder_anywhere(tab) {
                true => self.browser.move_folder_to_today(tab, index, cx),
                false => self.browser.move_tab(tab, false, folder, index, cx),
            },
        }
    }

    pub(super) fn folder_snapshot(&self, folder: u64) -> Option<Edit> {
        let space = self.spaces.iter().find(|space| space.is_folder(folder))?;
        let (name, open) = space.folders.folders.get(&folder)?.clone();
        if space.today_folder(folder) {
            let later = |tab: &u64| space.later(*tab);
            let children = (space.today.iter().copied())
                .filter(|&tab| space.folder_of(tab) == folder && !later(&tab))
                .collect();
            return Some(Edit::Restore(Folder {
                id: folder,
                space: space.id,
                name,
                open,
                container: 0,
                index: 0,
                children,
                live: None,
                today: true,
            }));
        }
        let Spot {
            at: At::Pinned {
                folder: container,
                index,
            },
            ..
        } = space.spot_of(folder)?
        else {
            return None;
        };
        let children = space.children(folder);
        Some(Edit::Restore(Folder {
            id: folder,
            space: space.id,
            name,
            open,
            container,
            index,
            children,
            live: space.folders.live.get(&folder).copied(),
            today: false,
        }))
    }

    fn restore_folder(
        &mut self,
        folder: &Folder,
        plain: bool,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if folder.today {
            return self.restore_today_folder(folder, cx);
        }
        let live = (folder.live)
            .map(|source| (self.browser).create_live_folder(folder.space, source, &folder.name, cx))
            .filter(|&made| made != 0);
        if folder.live.is_some() && live.is_none() && !plain {
            return None;
        }
        let made = match live {
            Some(made) => {
                (self.browser).move_folder(made, folder.container, folder.index, cx);
                made
            }
            None => self.browser.create_folder(
                folder.space,
                &folder.name,
                folder.container,
                folder.index,
                cx,
            ),
        };
        let mut index = 0;
        for &child in folder.children.iter().filter(|&&row| self.still_here(row)) {
            let panes = self.panes_in(folder.space, child);
            match self.is_folder_anywhere(child) {
                true => self.browser.move_folder(child, made, index, cx),
                false => self.browser.move_tab(child, true, made, index, cx),
            }
            index += panes;
        }
        if !folder.open {
            self.browser.set_folder_open(made, false, cx);
        }
        Some(made)
    }

    fn restore_today_folder(&mut self, folder: &Folder, cx: &mut Context<Self>) -> Option<u64> {
        let single = |shell: &Self, tab: u64| shell.panes_in(folder.space, tab) == 1;
        let singles: Vec<u64> = (folder.children.iter().copied())
            .filter(|&tab| self.still_here(tab) && single(self, tab))
            .collect();
        let made = self
            .browser
            .create_today_folder(folder.space, &folder.name, &singles, cx);
        if made == 0 {
            return None;
        }
        let mut index = 0;
        for &tab in folder.children.iter().filter(|&&tab| self.still_here(tab)) {
            if !single(self, tab) {
                self.browser.move_tab(tab, false, made, index, cx);
            }
            index += self.panes_in(folder.space, tab);
        }
        if !folder.open {
            self.browser.set_folder_open(made, false, cx);
        }
        Some(made)
    }

    pub(super) fn is_folder_anywhere(&self, row: u64) -> bool {
        self.spaces.iter().any(|space| space.is_folder(row))
    }

    fn panes_in(&self, space: u64, row: u64) -> usize {
        let space = self.spaces.iter().find(|each| each.id == space);
        space.map_or(1, |space| space.panes(row).len())
    }

    fn join_of(&self, tab: u64) -> Option<Edit> {
        let panes = self
            .spaces
            .iter()
            .map(|space| space.panes(tab))
            .find(|panes| panes.len() > 1)?;
        let at = panes.iter().position(|&each| each == tab)?;
        Some(match at {
            0 => Edit::Join {
                tab,
                with: panes[1],
                left: true,
            },
            _ => Edit::Join {
                tab,
                with: panes[at - 1],
                left: false,
            },
        })
    }

    fn unsplit_of(&self, tab: u64, with: u64) -> Option<Edit> {
        let panes = self
            .split_of(with)
            .map_or_else(|| vec![with], |(panes, _)| panes);
        if panes.contains(&tab) || panes.len() >= self.pane_limit() {
            return None;
        }
        let back = self.join_of(tab).or_else(|| self.put_back(tab))?;
        Some(Edit::Unsplit {
            tab,
            back: Box::new(back),
        })
    }

    pub(super) fn split_of(&self, tab: u64) -> Option<(Vec<u64>, Look)> {
        self.spaces.iter().find_map(|space| {
            let split = space
                .splits
                .iter()
                .find(|split| split.tabs.contains(&tab))?;
            let look = Look {
                stacked: split.stacked,
                layout: split.layout.clone(),
                shares: split.shares.clone(),
                middle: None,
                name: split.name.clone(),
                icon: split.icon.clone(),
            };
            Some((split.tabs.clone(), look))
        })
    }

    fn value_of(&self, prop: Prop) -> Option<Value> {
        let space = |id: u64| self.spaces.iter().find(|space| space.id == id);
        Some(match prop {
            Prop::SavedAddress(tab) => {
                let url = self.browser.pinned_url(tab);
                return (!url.is_empty()).then_some(Value::Text(url));
            }
            Prop::TabName(tab) => {
                self.has_tab(tab).then_some(())?;
                Value::Text(self.browser.tab_name(tab))
            }
            Prop::FolderName(folder) => {
                let space = self.spaces.iter().find(|space| space.is_folder(folder))?;
                Value::Text(space.folders.folders.get(&folder)?.0.to_string())
            }
            Prop::SplitName(tab) => Value::Text(self.split_of(tab)?.1.name.to_string()),
            Prop::SpaceName(id) => Value::Text(space(id)?.name.to_string()),
        })
    }

    fn set_prop(&mut self, prop: Prop, value: &Value, cx: &mut Context<Self>) {
        let browser = self.browser.clone();
        match (prop, value) {
            (Prop::SavedAddress(tab), Value::Text(url)) => browser.set_pinned_url(tab, url, cx),
            (Prop::TabName(tab), Value::Text(name)) => {
                browser.rename_tab(tab, name, cx);
                self.keep_board_name(tab, name, cx);
            }
            (Prop::FolderName(folder), Value::Text(name)) => {
                browser.rename_folder(folder, name, cx)
            }
            (Prop::SplitName(tab), Value::Text(name)) => browser.set_split_name(tab, name, cx),
            (Prop::SpaceName(space), Value::Text(name)) => browser.rename_space(space, name, cx),
        }
    }
}

impl Space {
    fn spot_of(&self, tab: u64) -> Option<Spot> {
        let first = self.panes(tab)[0];
        let today = |folder, index| {
            Some(Spot {
                space: self.id,
                at: At::Today { folder, index },
            })
        };
        if self.today_folder(first) {
            let start = (self.today.iter()).position(|&each| self.folder_of(each) == first)?;
            return today(0, self.today_rows_in(&self.today[..start]));
        }
        if let Some(index) = self.today.iter().position(|&each| each == first) {
            let folder = self.folder_of(first);
            let above = self.today[..index].iter();
            let index = match folder {
                0 => index,
                _ => above
                    .filter(|&&each| self.folder_of(each) == folder)
                    .count(),
            };
            return today(folder, index);
        }
        if !self.pinned.contains(&first) {
            return None;
        }
        let folder = self.folder_of(first);
        let index = (self.pinned.iter().take_while(|&&each| each != first))
            .filter(|&&each| self.folder_of(each) == folder)
            .count();
        Some(Spot {
            space: self.id,
            at: At::Pinned { folder, index },
        })
    }

    pub(super) fn children(&self, folder: u64) -> Vec<u64> {
        let later = |tab: &u64| {
            self.splits
                .iter()
                .any(|split| split.tabs[1..].contains(tab))
        };
        (self.pinned.iter().copied())
            .filter(|&row| self.folder_of(row) == folder && !later(&row))
            .collect()
    }
}

#[cfg(test)]
mod rekey_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn rekey_rewrites_every_folder_and_tab_id_invertibly(
            from in 1u64..100,
            to in 101u64..200,
            other in 201u64..300,
            index in 0usize..20,
        ) {
            let mut unsort = Edit::Unsort {
                space: 1,
                made: vec![from, other],
                joined: vec![from, other],
                rows: vec![other, from],
            };
            let before = unsort.clone();
            unsort.rekey(from, to);
            prop_assert_eq!(
                &unsort,
                &Edit::Unsort {
                    space: 1,
                    made: vec![to, other],
                    joined: vec![to, other],
                    rows: vec![other, to],
                }
            );
            unsort.rekey(to, from);
            prop_assert_eq!(unsort, before);

            let mut move_split = Edit::MoveSplit {
                tabs: vec![from, other],
                look: Look::default(),
                spot: Spot {
                    space: 1,
                    at: At::Today {
                        folder: from,
                        index,
                    },
                },
            };
            let before = move_split.clone();
            move_split.rekey(from, to);
            prop_assert_eq!(
                &move_split,
                &Edit::MoveSplit {
                    tabs: vec![to, other],
                    look: Look::default(),
                    spot: Spot {
                        space: 1,
                        at: At::Today { folder: to, index },
                    },
                }
            );
            move_split.rekey(to, from);
            prop_assert_eq!(move_split, before);
        }
    }
}
