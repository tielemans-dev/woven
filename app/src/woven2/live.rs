use std::collections::HashMap;
use std::sync::Arc;

use browser::navigator::{Navigator, Security, Tabs};
use browser::shell::{
    Archived as Closed, Browser, Command, Download as Fetch, DownloadAction, DownloadState,
    Folders, MediaAction, Page, Shell, WindowButton,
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

pub(super) fn archive(closed: &[Closed]) -> Vec<Archived> {
    (closed.iter())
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

pub(super) fn media(tabs: &[(u64, &str, &Page)]) -> Option<Media> {
    let (tab, title, page) = (tabs.iter())
        .find(|(_, _, page)| page.media && page.media_playing)
        .or_else(|| tabs.iter().find(|(_, _, page)| page.media))?;
    Some(Media {
        tab: *tab,
        title: match page.media_title.is_empty() {
            true => (*title).into(),
            false => page.media_title.as_ref().into(),
        },
        playing: page.media_playing,
    })
}

pub(super) fn spaces(tabs: &Tabs, profile: impl Fn(u64) -> Arc<str>) -> Vec<SpaceSummary> {
    (tabs.spaces.iter())
        .map(|space| SpaceSummary {
            id: space.id,
            name: space.name.as_str().into(),
            profile: profile(space.id),
            tabs: (space.tabs.iter())
                .map(|tab| woven_ui::TabInfo {
                    id: tab.id,
                    title: tab.title.as_str().into(),
                    url: tab.url.as_str().into(),
                    pinned: tab.pinned,
                })
                .collect(),
            selected: match space.id == tabs.space {
                true => tabs.selected,
                false => space.tabs.first().map_or(0, |tab| tab.id),
            },
        })
        .collect()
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
    let dark = matches!(
        cx.window_appearance(),
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    ) || shell.private();
    let favicons: HashMap<u64, woven_ui::model::Favicon> = (order.iter())
        .filter_map(|&tab| shell.woven_favicon(tab, dark).map(|icon| (tab, icon)))
        .collect();
    let selected = shell.page(tabs.selected);
    let mark = shell.quiet_mark(tabs.selected);
    let (blocked, sensitive) = browser::agents::global(cx)
        .map(|agents| {
            let agents = agents.read(cx);
            let tab = tabs.selected;
            let private = shell.private();
            let marked = |on: Option<bool>| !private && on.unwrap_or(false);
            (
                marked(agents.tab_fenced(tab, cx)),
                marked(agents.tab_sensitive(tab, cx)),
            )
        })
        .unwrap_or_default();
    let (extensions, pinned) = (shell.enabled_extensions(), shell.pinned_extensions());
    let viewport = shell.at_page_corner(0., 0., 0.).1;
    let profile = |space: u64| Arc::from(shell.script_space_profile(space).as_ref());
    let shut = shell.folders().pinned_shut;
    let mut snapshot = Snapshot {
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
        folders: folders(&shell.folders(), &order),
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
        media: media(&pages),
        archive: archive(shell.archive()),
        window_width: viewport.width.into(),
        window_buttons: shell.window_controls_wanted(),
        ..tabs.woven(agents)
    };
    keep_pinned_shut(&mut snapshot, shut);
    snapshot
}

pub(super) fn keep_pinned_shut(snapshot: &mut Snapshot, shut: bool) {
    if shut {
        let selected = snapshot.selected;
        (snapshot.tabs).retain(|tab| !tab.pinned || tab.id == selected);
    }
}

pub(super) fn act(shell: &Entity<Shell>, engine: &Engine, action: SheetAction, cx: &mut App) {
    match action {
        SheetAction::PinTab(tab) => {
            let (favorite, pinned) = {
                let shell = shell.read(cx);
                (
                    shell.favorites().contains(&tab),
                    shell.pinned().contains(&tab),
                )
            };
            match favorite {
                true => engine.move_tab(tab, true, 0, usize::MAX, cx),
                false => engine.set_pinned(tab, !pinned, cx),
            }
        }
        SheetAction::CloseTab(tab) => Navigator::close_tab(engine, tab, cx),
        SheetAction::DuplicateTab(tab) => run_on(shell, tab, Command::DuplicateTab, cx),
        SheetAction::CopyUrl(tab) => run_on(shell, tab, Command::CopyUrl, cx),
        SheetAction::RenameTab(tab) => run_on(shell, tab, Command::RenameTab, cx),
        SheetAction::FavoriteTab(tab) => {
            let favorite = shell.read(cx).favorites().contains(&tab);
            match favorite {
                true => engine.move_tab(tab, false, 0, usize::MAX, cx),
                false => run_on(shell, tab, Command::FavoriteTab, cx),
            }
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
        SheetAction::SplitTab(tab) => {
            let with = shell.read(cx).selected();
            if with != 0 && with != tab {
                engine.split_with(tab, with, false, cx);
            }
        }
        SheetAction::NewTab => Navigator::new_tab(engine, cx),
        SheetAction::NewSpace => {
            shell.update(cx, |shell, cx| shell.run(Command::NewSpace, "ui2", cx))
        }
        SheetAction::NewAgent => {
            let window = engine.window;
            cx.defer(move |cx| super::modal::field(window, None, cx));
        }
        SheetAction::SwitchSpace(space) => Navigator::select_space(engine, space, cx),
        SheetAction::StageOverview => {
            let window = engine.window;
            cx.defer(move |cx| super::modal::stage(window, cx));
        }
        SheetAction::FocusPage => unsafe { crate::bc::bc_window_focus_page(engine.window) },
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
        SheetAction::PlayPause(tab) => {
            let step = match shell.read(cx).page(tab).media_playing {
                true => MediaAction::Pause,
                false => MediaAction::Play,
            };
            engine.media(tab, step, cx);
        }
        SheetAction::Settings => crate::settings::show(cx),
        SheetAction::DropZone(side) => {
            engine.show_drop_targets(side.is_some(), cx);
            let ui_view = engine.ui_view;
            cx.defer(move |cx| crate::drop_targets::zone(side, ui_view, cx));
        }
        SheetAction::Split(tab, side) => {
            let with = shell.read(cx).selected();
            if with != 0 && with != tab {
                engine.split_with(tab, with, side == Side::Left, cx);
            }
        }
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
}

fn run_on(shell: &Entity<Shell>, tab: u64, command: Command, cx: &mut App) {
    shell.update(cx, |shell, cx| shell.run_on(tab, command, cx));
}

pub(super) fn open_downloads_folder(shell: &Entity<Shell>, cx: &mut App) {
    let space = shell.read(cx).space();
    let profile = unsafe { crate::bc::bc_space_profile(space) };
    let folder = crate::name(crate::bc::bc_profile_download_folder, profile);
    if !folder.is_empty() {
        cx.open_with_system(std::path::Path::new(folder.as_ref()));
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
            })
            .collect();
        let shown = archive(&closed);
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
            tabs: vec![tab(1, true), tab(2, true), tab(3, false)],
            selected: 2,
            ..Snapshot::default()
        };
        keep_pinned_shut(&mut snapshot, false);
        assert_eq!(snapshot.tabs.len(), 3);
        keep_pinned_shut(&mut snapshot, true);
        let ids: Vec<u64> = snapshot.tabs.iter().map(|tab| tab.id).collect();
        assert_eq!(ids, [2, 3]);
    }

    #[test]
    fn the_media_row_prefers_what_is_playing() {
        let paused = Page {
            media: true,
            media_title: "Podcast".into(),
            ..Page::default()
        };
        let playing = Page {
            media: true,
            media_playing: true,
            ..Page::default()
        };
        let quiet = Page::default();
        let tabs = [
            (1, "Quiet", &quiet),
            (2, "Paused", &paused),
            (3, "Song", &playing),
        ];
        assert_eq!(
            media(&tabs),
            Some(Media {
                tab: 3,
                title: "Song".into(),
                playing: true
            })
        );
        assert_eq!(media(&tabs[..2]).map(|m| m.title), Some("Podcast".into()));
        assert_eq!(media(&tabs[..1]), None);
    }

    #[test]
    fn every_space_names_its_shown_tab() {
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
        let shown: Vec<(u64, u64, Arc<str>)> = (spaces(&tabs, profile).into_iter())
            .map(|space| (space.id, space.selected, space.profile))
            .collect();
        assert_eq!(
            shown,
            [(1, 11, "Personal".into()), (2, 20, "Work".into())],
            "each Space names its shown tab and its profile"
        );
    }
}
