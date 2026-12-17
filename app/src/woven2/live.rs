use std::collections::HashMap;
use std::sync::Arc;

use browser::navigator::{Navigator, Security, Tabs};
use browser::shell::{
    Archived as Closed, Browser, Command, Download as Fetch, DownloadAction, DownloadState,
    Folders, Page, Shell, WindowButton,
};
use gpui::{App, Entity};
use woven_ui::drag::Side;
use woven_ui::model::{Archived, Call, Download, Folder, Media};
use woven_ui::tokens::size;
use woven_ui::{AgentSummary, PageState, SecurityVerdict, SheetAction, Snapshot, SpaceSummary};

use crate::engine::Engine;

pub(super) fn verdict(security: Security) -> SecurityVerdict {
    match security {
        Security::Secure => SecurityVerdict::Secure,
        Security::NotSecure => SecurityVerdict::NotSecure,
        Security::Internal => SecurityVerdict::Internal,
    }
}

pub(super) fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    host.strip_prefix("www.").unwrap_or(host)
}

pub(super) fn path_of(url: &str) -> &str {
    let Some((scheme, rest)) = url.split_once("://") else {
        return "";
    };
    if !matches!(scheme, "http" | "https") {
        return "";
    }
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let tail = rest[at..].split('#').next().unwrap_or("");
    if tail == "/" { "" } else { tail }
}

pub(super) fn page_state(
    url: &str,
    page: &Page,
    blocked: bool,
    sensitive: bool,
    extensions: Vec<Arc<str>>,
    pinned_extensions: Vec<Arc<str>>,
) -> PageState {
    let call = (page.camera || page.microphone).then_some(Call {
        microphone: page.microphone,
        camera: page.camera,
        muted: page.muted,
    });
    PageState {
        host: host_of(url).into(),
        path: path_of(url).into(),
        security: verdict(Security::of(url)),
        can_back: page.can_go_back,
        can_forward: page.can_go_forward,
        agents_blocked: blocked,
        agents_sensitive: sensitive,
        extensions,
        pinned_extensions,
        call,
        ..PageState::default()
    }
}

pub(super) fn downloads(fetches: &[Fetch]) -> Vec<Download> {
    (fetches.iter())
        .filter(|fetch| fetch.state != DownloadState::Cancelled)
        .take(size::TRAY_ROWS)
        .map(|fetch| Download {
            id: fetch.id,
            name: fetch.name.as_ref().into(),
            progress: match fetch.state {
                DownloadState::Running | DownloadState::Paused => Some(match fetch.total > 0 {
                    true => (fetch.received as f32 / fetch.total as f32).clamp(0., 1.),
                    false => 0.,
                }),
                _ => None,
            },
            received: fetch.received.max(0) as u64,
            total: fetch.total.max(0) as u64,
            removed: fetch.removed,
        })
        .collect()
}

pub(super) fn archive<'a>(closed: impl Iterator<Item = &'a Closed>) -> Vec<Archived> {
    closed
        .filter(|tab| !tab.little)
        .take(size::TRAY_ROWS)
        .enumerate()
        .map(|(at, tab)| Archived {
            tab: tab.id,
            space: tab.space,
            at,
            title: tab.title.to_string(),
            url: tab.url.to_string(),
            closed: tab.archived as i64,
        })
        .collect()
}

pub(super) fn folders(folders: &Folders, order: &[u64]) -> Vec<Folder> {
    let first = |folder: u64| {
        (order.iter())
            .position(|tab| folders.parents.get(tab) == Some(&folder))
            .unwrap_or(usize::MAX)
    };
    let mut listed: Vec<Folder> = (folders.folders.iter())
        .map(|(&id, (name, open))| Folder {
            id,
            name: name.as_ref().into(),
            tabs: (order.iter())
                .copied()
                .filter(|tab| folders.parents.get(tab) == Some(&id))
                .collect(),
            open: *open,
        })
        .collect();
    listed.sort_by_key(|folder| (first(folder.id), folder.id));
    listed
}

fn media(tab: u64, title: &str, page: &Page) -> Media {
    let name = page.media_title.trim();
    let title = if name.is_empty() { title.trim() } else { name };
    Media {
        tab,
        title: if title.is_empty() {
            "Media".into()
        } else {
            title.into()
        },
        playing: page.media_playing,
        controllable: page.media,
        previous: page.media_previous,
        next: page.media_next,
        float: page.media_picture_in_picture && page.media_playing && !page.system_engine,
        muted: page.muted,
        volume: (page.media && !page.system_engine)
            .then(|| (page.volume.0.clamp(0., 1.) * 100.).round() as u8),
        video: false,
    }
}

pub(super) fn spaces(tabs: &Tabs, profile: impl Fn(u64) -> Arc<str>) -> Vec<SpaceSummary> {
    (tabs.spaces.iter())
        .map(|space| SpaceSummary {
            id: space.id,
            name: space.name.as_str().into(),
            profile: profile(space.id),
            tab_count: space.tabs.len(),
        })
        .collect()
}

pub(super) fn preview_space(shell: &Shell, id: u64, cx: &App) -> Option<Snapshot> {
    let layout = shell.space_layout(id)?;
    let favorites = shell.script_favorites(id);
    let order = shell.script_tabs(id);
    let dark =
        shell.private() || browser::shell::app_appearance(cx).is_dark(cx.window_appearance());
    let mut snapshot = Snapshot {
        private: shell.private(),
        space: shell.script_space_name(id)?.as_ref().into(),
        space_id: id,
        selected: layout.shown,
        mixed_splits: shell.browser().supports_mixed_splits(),
        pins_closed: layout.folders.pinned_shut && !layout.pinned.is_empty(),
        folders: folders(layout.folders, &order),
        tab_groups: layout
            .folders
            .folders
            .keys()
            .copied()
            .filter(|id| !layout.pinned.contains(id))
            .collect(),
        splits: layout
            .splits
            .iter()
            .map(|split| split.tabs.clone())
            .collect(),
        tabs: favorites
            .iter()
            .chain(order.iter().filter(|id| !favorites.contains(id)))
            .map(|&id| woven_ui::TabInfo {
                id,
                title: shell.title(id).as_ref().into(),
                url: Default::default(),
                pinned: favorites.contains(&id) || layout.pinned.contains(&id),
            })
            .collect(),
        favicons: order
            .iter()
            .filter_map(|&id| shell.woven_favicon(id, dark).map(|icon| (id, icon)))
            .collect(),
        favorites,
        ..Default::default()
    };
    keep_pinned_shut(&mut snapshot, layout.folders.pinned_shut, layout.pinned);
    Some(snapshot)
}

pub(super) fn snapshot(
    shell: &Entity<Shell>,
    engine: &Engine,
    agents: Vec<AgentSummary>,
    cx: &App,
) -> Snapshot {
    let tabs = engine.snapshot_tabs_and_spaces(cx);
    let shell = shell.read(cx);
    let shown = tabs.shown().map_or(&[][..], |space| space.tabs.as_slice());
    let order: Vec<u64> = shown.iter().map(|tab| tab.id).collect();
    let pages: Vec<(u64, &str, &Page)> = (shown.iter())
        .map(|tab| (tab.id, tab.title.as_str(), shell.page(tab.id)))
        .collect();
    let dark =
        shell.private() || browser::shell::app_appearance(cx).is_dark(cx.window_appearance());
    let favicons: HashMap<u64, woven_ui::model::Favicon> = (order.iter())
        .filter_map(|&tab| shell.woven_favicon(tab, dark).map(|icon| (tab, icon)))
        .collect();
    let selected = shell.page(tabs.selected);
    let mark = shell.quiet_mark(tabs.selected);
    let protections = browser::agents::global(cx)
        .and_then(|agents| agents.read(cx).site_protections(tabs.space, &selected.url));
    let (blocked, sensitive) = protections.filter(|_| !shell.private()).unwrap_or_default();
    let tab_bar_color = if cx
        .try_global::<browser::woven2_settings::Ui2Prefs>()
        .is_some_and(|p| p.page_tint)
    {
        shell.tab_bar_color(tabs.selected, protections)
    } else {
        None
    };
    let (extensions, pinned) = (shell.enabled_extensions(), shell.pinned_extensions());
    let viewport = shell.at_page_corner(0., 0., 0.).1;
    let profile = |space: u64| Arc::from(shell.script_space_profile(space).as_ref());
    let grouping = shell.folders();
    let personal_profile = shell.personal_profile().unwrap_or_default();
    let mut snapshot = Snapshot {
        private: shell.private(),
        chosen: shell.picked_tabs(),
        tab_bar_color,
        space_color: shell.chrome_color(),
        window_corner: shell.window_corner(),
        mixed_splits: engine.supports_mixed_splits(),
        home_visible: shell.new_tab_visible(),
        away_from_saved: pages
            .iter()
            .filter_map(|(id, _, page)| {
                (page.away_from_pinned_url
                    && !page.loading
                    && !page.unloaded
                    && (page.url.starts_with("https://") || page.url.starts_with("http://")))
                .then_some(*id)
            })
            .collect(),
        pins_closed: grouping.pinned_shut && !shell.pinned().is_empty(),
        tab_groups: grouping
            .folders
            .keys()
            .copied()
            .filter(|id| !shell.pinned().contains(id))
            .collect(),
        personal_profile,
        space_id: tabs.space,
        spaces: spaces(&tabs, profile),
        calling: (pages.iter())
            .filter(|(_, _, page)| page.camera || page.microphone)
            .map(|&(tab, ..)| tab)
            .collect(),
        windows: (shell.other_windows().into_iter())
            .map(|(id, space)| woven_ui::WindowSummary {
                id,
                space: space.as_ref().into(),
            })
            .collect(),
        favorites: shell.script_favorites(tabs.space),
        splits: (shell.splits().into_iter())
            .map(|split| split.tabs)
            .filter(|tabs| tabs.len() > 1)
            .collect(),
        favicons,
        folders: folders(&grouping, &order),
        page: PageState {
            asking_quietly: mark.notifications,
            blocked_popups: mark.popups,
            ..page_state(
                &selected.url,
                selected,
                blocked,
                sensitive,
                extensions,
                pinned,
            )
        },
        downloads: downloads(shell.downloads()),
        media_notice: shell.media_notice(),
        tab_sound: pages
            .iter()
            .filter_map(|(id, _, page)| (page.muted || page.audible).then_some((*id, page.muted)))
            .collect(),
        media: shell
            .media_sources()
            .map(|tab| {
                let mut source = media(tab, &shell.title(tab), shell.page(tab));
                source.video = shell.can_preview_media(tab, cx);
                source
            })
            .collect(),
        archive: archive(shell.profile_archive()),
        window_width: viewport.width.into(),
        window_buttons: shell.window_controls_wanted(),
        keyed: shell.keyed(),
        ..tabs.woven(agents)
    };
    keep_pinned_shut(&mut snapshot, grouping.pinned_shut, shell.pinned());
    snapshot
}

pub(super) fn keep_pinned_shut(snapshot: &mut Snapshot, shut: bool, pinned: &[u64]) {
    if shut {
        let selected = snapshot.selected;
        let favorites = &snapshot.favorites;
        snapshot
            .tabs
            .retain(|tab| !tab.pinned || tab.id == selected || favorites.contains(&tab.id));
        snapshot
            .folders
            .retain(|folder| !pinned.contains(&folder.id));
    }
}

pub(super) fn act(shell: &Entity<Shell>, engine: &Engine, action: SheetAction, cx: &mut App) {
    use woven_ui::view::TabOperation;
    let editing_sidebar = matches!(
        action,
        SheetAction::PinTab(_)
            | SheetAction::FavoriteTab(_)
            | SheetAction::Operate(_, TabOperation::PinSelection | TabOperation::SaveAddress)
    );
    match action {
        SheetAction::DropOnRow { space, from, to } => {
            shell.update(cx, |me, cx| me.drop_on_row(space, from, to, cx))
        }
        SheetAction::Choose { tab, range, add } => {
            shell.update(cx, |me, cx| me.choose_tab(tab, range, add, cx))
        }
        SheetAction::Operate(tab, op) => shell.update(cx, |me, cx| me.tab_operation(tab, op, cx)),
        SheetAction::PinTab(tab) => run_on(shell, tab, Command::TogglePin, cx),
        SheetAction::CloseTab(tab) => {
            shell.update(cx, |shell, cx| shell.close_sidebar_tab(tab, cx))
        }
        SheetAction::CloseSplit(tab) => shell.update(cx, |shell, cx| shell.close_split_of(tab, cx)),
        SheetAction::DuplicateTab(tab) => run_on(shell, tab, Command::DuplicateTab, cx),
        SheetAction::CopyUrl(tab) => run_on(shell, tab, Command::CopyUrl, cx),
        SheetAction::RenameTab(tab) => run_on(shell, tab, Command::RenameTab, cx),
        SheetAction::FavoriteTab(tab) => {
            shell.update(cx, |shell, cx| shell.toggle_sidebar_favorite(tab, cx))
        }
        SheetAction::MoveTab(tab, space) => {
            let (favorite, current) = {
                let shell = shell.read(cx);
                (shell.favorites().contains(&tab), shell.space())
            };
            if favorite {
                engine.move_tab(tab, false, 0, usize::MAX, cx);
                if space != current {
                    run_on(shell, tab, Command::MoveToSpace(space), cx);
                }
            } else {
                run_on(shell, tab, Command::MoveToSpace(space), cx);
            }
        }
        SheetAction::MoveTabToWindow(tab, window) => {
            run_on(shell, tab, Command::MoveTabToWindow(window), cx)
        }
        SheetAction::SplitTab(tab) => shell.update(cx, |me, cx| me.join_pane(tab, Side::Right, cx)),
        SheetAction::NewTab => Navigator::new_tab(engine, cx),
        SheetAction::AdjacentTab(tab) => run_on(shell, tab, Command::AdjacentTab, cx),
        SheetAction::Task {
            space,
            agent,
            action,
        } => shell.update(cx, |shell, cx| {
            shell.sidebar_task(space, &agent, action, cx);
        }),
        SheetAction::SpaceColor(color) => shell.update(cx, |shell, cx| {
            if shell.personal_profile().is_some() {
                shell.set_chrome_color(color, cx)
            }
        }),
        SheetAction::RenameSpace => shell.update(cx, |shell, cx| {
            if shell.personal_profile().is_some() {
                shell.run(Command::RenameSpace, "ui2", cx)
            }
        }),
        SheetAction::Projects { space, project } => {
            if !shell.read(cx).private() && shell.read(cx).space() == space {
                cx.defer(move |cx| {
                    crate::settings::woven2::open(
                        Some(woven_ui::settings::SettingsRoom::Projects),
                        cx,
                    );
                    browser::woven2_settings::inspect_project(space, project.as_deref(), cx);
                });
            }
        }
        SheetAction::MarkTasksRead(space) => {
            if !shell.read(cx).private()
                && shell.read(cx).space() == space
                && let Some(a) = browser::agents::global(cx)
            {
                a.update(cx, |a, cx| a.mark_tasks_read(space, cx));
            }
        }
        SheetAction::SetPinsOpen(open) => shell.update(cx, |me, cx| {
            me.run(
                if open {
                    Command::ExpandPinned
                } else {
                    Command::CollapsePinned
                },
                "ui2",
                cx,
            )
        }),
        SheetAction::NewSpace => {
            shell.update(cx, |shell, cx| shell.run(Command::NewSpace, "ui2", cx))
        }
        SheetAction::NewAgent => {
            shell.update(cx, |shell, cx| shell.run(Command::NewTask, "ui2", cx))
        }
        SheetAction::SearchTabs => {
            shell.update(cx, |shell, cx| shell.run(Command::SearchTabs, "ui2", cx))
        }
        SheetAction::SwitchSpace(space) => Navigator::select_space(engine, space, cx),
        SheetAction::FocusPage => browser::bc_safe::window_focus_page(engine.window),
        SheetAction::ToggleFolder(folder) => {
            let open =
                (shell.read(cx).folders().folders.get(&folder)).is_some_and(|(_, open)| *open);
            engine.set_folder_open(folder, !open, cx);
        }
        SheetAction::OpenDownload(download) => {
            let there = (shell.read(cx).downloads().iter())
                .find(|each| each.id == download)
                .is_some_and(|each| !each.removed);
            if there {
                engine.act_on_download(download, DownloadAction::Open, cx)
            }
        }
        SheetAction::Downloads => open_downloads_folder(shell, cx),
        SheetAction::Reopen(tab) => {
            shell.update(cx, |shell, cx| _ = shell.reopen_archived(tab, cx))
        }
        SheetAction::History => {
            shell.update(cx, |shell, cx| shell.run(Command::ViewHistory, "ui2", cx))
        }
        SheetAction::MediaNotice(notice, accept) => {
            shell.update(cx, |shell, cx| {
                shell.act_on_media_notice(notice, accept, cx)
            });
        }
        SheetAction::Media(tab, op) => {
            shell.update(cx, |shell, cx| shell.control_media(tab, op, cx));
        }
        SheetAction::Settings => crate::settings::show(cx),
        SheetAction::DropZone(side) => {
            engine.show_drop_targets(side.is_some(), cx);
            let ui_view = engine.ui_view;
            cx.defer(move |cx| crate::drop_targets::zone(side, ui_view, cx));
        }
        SheetAction::Split(tab, side) => shell.update(cx, |me, cx| me.join_pane(tab, side, cx)),
        SheetAction::SaveSidebarWidth(width) => {
            shell.update(cx, |shell, cx| shell.save_rail_width(width, cx))
        }
        SheetAction::WindowButton(button) => {
            let button = match button {
                woven_ui::WindowButton::Close => WindowButton::Close,
                woven_ui::WindowButton::Minimize => WindowButton::Minimize,
                woven_ui::WindowButton::Zoom => WindowButton::Zoom,
            };
            shell.update(cx, |shell, cx| shell.press_window_button(button, cx));
        }
    }
    if editing_sidebar {
        engine.focus_ui(cx);
    }
}

fn run_on(shell: &Entity<Shell>, tab: u64, command: Command, cx: &mut App) {
    shell.update(cx, |shell, cx| shell.run_on(tab, command, cx));
}

pub(super) fn open_downloads_folder(shell: &Entity<Shell>, cx: &mut App) {
    let space = shell.read(cx).space();
    let profile = browser::bc_safe::space_profile(space);
    let folder = browser::bc_safe::profile_download_folder(profile);
    if !folder.is_empty() {
        cx.open_with_system(std::path::Path::new(&folder));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn path_of_keeps_path_and_query_but_not_fragment_or_scheme_oddities() {
        assert_eq!(super::path_of("https://www.a.com/x/y?q=1#top"), "/x/y?q=1");
        assert_eq!(super::path_of("https://a.com/"), "");
        assert_eq!(super::path_of("https://a.com"), "");
        assert_eq!(super::path_of("https://a.com?q=1"), "?q=1");
        assert_eq!(super::path_of("chrome://settings/privacy"), "");
        assert_eq!(super::path_of("not a url"), "");
    }

    #[test]
    fn address_is_host_alone_until_full_url_is_on() {
        let page = |full_url| {
            let mut page = super::page_state(
                "https://www.a.com/docs/intro?x=1#h",
                &Default::default(),
                false,
                false,
                vec![],
                vec![],
            );
            page.full_url = full_url;
            page
        };
        assert_eq!(&*page(false).address(), "a.com");
        assert_eq!(&*page(true).address(), "a.com/docs/intro?x=1");
    }

    use std::collections::HashMap;

    use browser::navigator::{SpaceState, TabState};

    use super::*;

    fn fetch(id: u64, state: DownloadState, received: i64, total: i64) -> Fetch {
        Fetch {
            id,
            name: format!("file-{id}.pdf").into(),
            url: "https://files.example/".into(),
            path: "".into(),
            received,
            total,
            state,
            open_when_done: false,
            held: false,
            started: 0.,
            profile: 1,
            private: false,
            removed: false,
        }
    }

    #[test]
    fn only_running_downloads_carry_progress_and_cancelled_ones_drop() {
        let shown = downloads(&[
            fetch(1, DownloadState::Running, 25, 100),
            fetch(2, DownloadState::Done, 100, 100),
            fetch(3, DownloadState::Cancelled, 0, 100),
            fetch(4, DownloadState::Paused, 5, 0),
        ]);
        let progress: Vec<(u64, Option<f32>)> = shown.iter().map(|d| (d.id, d.progress)).collect();
        assert_eq!(progress, [(1, Some(0.25)), (2, None), (4, Some(0.))]);
        assert!(shown[0].active() && !shown[1].active());
        assert_eq!((shown[0].received, shown[0].total), (25, 100));
        assert_eq!((shown[2].received, shown[2].total), (5, 0));
    }

    #[test]
    fn a_download_whose_file_went_is_listed_as_removed() {
        let gone = Fetch {
            removed: true,
            path: "/tmp/file-2.pdf".into(),
            ..fetch(2, DownloadState::Done, 100, 100)
        };
        assert!(!gone.has_file());
        let shown = downloads(&[fetch(1, DownloadState::Done, 1, 1), gone]);
        assert_eq!(
            shown.iter().map(|d| d.removed).collect::<Vec<_>>(),
            [false, true]
        );
    }

    #[test]
    fn the_archive_keeps_order_skips_little_windows_and_caps_at_the_tray() {
        let closed: Vec<Closed> = (0..20)
            .map(|id| Closed {
                id,
                url: format!("https://site.example/{id}").into(),
                title: format!("Closed {id}").into(),
                archived: 1000. + id as f64,
                little: id == 1,
                space: 7,
                profile: 1,
            })
            .collect();
        let shown = archive(closed.iter());
        assert_eq!(shown.len(), size::TRAY_ROWS.min(19));
        assert_eq!((shown[0].tab, shown[1].tab), (0, 2));
        assert_eq!((shown[1].at, shown[1].space, shown[1].closed), (1, 7, 1002));
    }

    #[test]
    fn folders_list_their_tabs_in_sidebar_order() {
        let folders_in = Folders {
            folders: HashMap::from([
                (50, ("Later".into(), false)),
                (40, ("Reading".into(), true)),
            ]),
            parents: HashMap::from([(12, 40), (11, 40), (13, 50)]),
            ..Folders::default()
        };
        let shown = folders(&folders_in, &[10, 11, 12, 13]);
        assert_eq!(
            shown,
            [
                Folder {
                    id: 40,
                    name: "Reading".into(),
                    tabs: vec![11, 12],
                    open: true
                },
                Folder {
                    id: 50,
                    name: "Later".into(),
                    tabs: vec![13],
                    open: false
                },
            ]
        );
    }

    #[test]
    fn the_page_reads_its_host_verdict_and_call_from_the_shell() {
        assert_eq!(host_of("https://www.example.com/a?b#c"), "example.com");
        assert_eq!(
            host_of("https://me@mail.example:8443/x"),
            "mail.example:8443"
        );
        assert_eq!(host_of("about:blank"), "about:blank");
        let quiet = page_state(
            "http://shop.example/cart",
            &Page::default(),
            false,
            false,
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(quiet.security, SecurityVerdict::NotSecure);
        assert_eq!(quiet.call, None);
        assert!(!quiet.agents_blocked);
        let blocked = page_state(
            "https://bank.example/account",
            &Page::default(),
            true,
            true,
            vec!["1Password".into(), "Reader".into()],
            vec!["Reader".into()],
        );
        assert!(blocked.agents_blocked && blocked.agents_sensitive);
        assert_eq!(
            blocked.extensions,
            [Arc::from("1Password"), Arc::from("Reader")]
        );
        assert_eq!(blocked.pinned_extensions, [Arc::from("Reader")]);
        let calling = Page {
            microphone: true,
            muted: true,
            ..Page::default()
        };
        let call = page_state(
            "https://meet.example/",
            &calling,
            false,
            false,
            Vec::new(),
            Vec::new(),
        )
        .call;
        assert_eq!(
            call,
            Some(Call {
                microphone: true,
                camera: false,
                muted: true
            })
        );
    }

    #[test]
    fn collapsed_pinned_tabs_leave_the_rail_but_the_selected_one_stays() {
        let tab = |id: u64, pinned: bool| woven_ui::TabInfo {
            id,
            title: "".into(),
            url: "".into(),
            pinned,
        };
        let mut snapshot = Snapshot {
            tabs: vec![tab(1, true), tab(2, true), tab(3, false), tab(4, true)],
            favorites: vec![4],
            folders: vec![
                Folder {
                    id: 8,
                    name: "Pinned".into(),
                    tabs: vec![2],
                    open: false,
                },
                Folder {
                    id: 9,
                    name: "Today".into(),
                    tabs: vec![3],
                    open: true,
                },
            ],
            selected: 2,
            ..Snapshot::default()
        };
        let pins = [1, 8, 2];
        keep_pinned_shut(&mut snapshot, false, &pins);
        assert_eq!(snapshot.tabs.len(), 4);
        keep_pinned_shut(&mut snapshot, true, &pins);
        let ids: Vec<u64> = snapshot.tabs.iter().map(|tab| tab.id).collect();
        assert_eq!(ids, [2, 3, 4]);
        assert_eq!(snapshot.anchors().next().unwrap().id, 4);
        assert_eq!(snapshot.space_pinned().next().unwrap().id, 2);
        assert_eq!(snapshot.folders.len(), 1);
        assert_eq!(snapshot.folders[0].id, 9);
    }

    #[test]
    fn media_buttons_follow_each_source_and_the_playback_engine() {
        let mut page = Page {
            media: true,
            media_title: "Podcast".into(),
            media_previous: true,
            media_picture_in_picture: true,
            volume: browser::shell::Volume(0.584),
            ..Page::default()
        };
        let paused = media(2, "Fallback", &page);
        assert_eq!(paused.title.as_ref(), "Podcast");
        assert_eq!(paused.volume, Some(58));
        assert!(paused.previous && !paused.next && !paused.float);
        page.media_playing = true;
        page.media_title = "  ".into();
        let playing = media(2, "Tab name", &page);
        assert_eq!(playing.title.as_ref(), "Tab name");
        assert!(playing.float);
        page.system_engine = true;
        let system = media(2, "", &page);
        assert_eq!(system.volume, None);
        assert!(!system.float);
        assert_eq!(system.title.as_ref(), "Media");
    }

    #[test]
    fn the_picker_keeps_tab_counts_and_profiles_for_all_spaces() {
        let tab = |id: u64| TabState {
            id,
            title: format!("Tab {id}"),
            url: "https://a.example/".into(),
            pinned: false,
        };
        let tabs = Tabs {
            spaces: vec![
                SpaceState {
                    id: 1,
                    name: "Home".into(),
                    tabs: vec![tab(10), tab(11)],
                },
                SpaceState {
                    id: 2,
                    name: "Work".into(),
                    tabs: vec![tab(20)],
                },
            ],
            space: 1,
            selected: 11,
        };
        let profile = |space: u64| Arc::from(if space == 1 { "Personal" } else { "Work" });
        let shown: Vec<(u64, usize, Arc<str>)> = (spaces(&tabs, profile).into_iter())
            .map(|space| (space.id, space.tab_count, space.profile))
            .collect();
        assert_eq!(shown, [(1, 2, "Personal".into()), (2, 1, "Work".into())]);
    }
}
