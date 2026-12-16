use std::cell::RefCell;
use std::rc::Rc;

use browser::log;
use browser::navigator::{Navigator, Security, SpaceState, TabState, Tabs};
use gpui::{
    AnyView, App, AppContext, Bounds, Context, Entity, IntoElement, Render, TitlebarOptions,
    WeakEntity, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};
use woven_ui::capsule::{CapsuleAction, CapsuleHost, CapsuleView};
use woven_ui::field::{
    self, Composer, ComposerState, FieldAction, FieldAnchor, FieldHost, FieldMode, ModelChoice,
    OneField, Placement,
};
use woven_ui::layout::Rect;
use woven_ui::model::{Archived, Download, Folder, Media};
use woven_ui::onboarding::{
    HostOs, OnboardingAction, OnboardingConfig, OnboardingHost, OnboardingState, OnboardingView,
};
use woven_ui::peek::{Peek, PeekAction, PeekHost, PeekKind, PeekView};
use woven_ui::settings::{
    AboutInfo, Change, Profile, Request, SettingsHost, SettingsState, SettingsView,
};
use woven_ui::thread::{Message, Speaker, Thread, ThreadAction, ThreadHost, ThreadWorkspace, Tile};
use woven_ui::{
    ActivityEntry as LogLine, AgentState, AgentSummary as Agent, Answer, Handover, Move, PageState,
    SecurityVerdict, SheetAction, Snapshot, SpaceSummary, TabInfo, WovenShell,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scene {
    Shell,
    Sheet,
    Handoff,
    Pill,
    Field,
    Peek,
    Thread,
    TileFocus,
    Settings,
    Onboarding,
}

impl Scene {
    #[cfg(test)]
    pub(crate) const ALL: [Scene; 10] = [
        Scene::Shell,
        Scene::Sheet,
        Scene::Handoff,
        Scene::Pill,
        Scene::Field,
        Scene::Peek,
        Scene::Thread,
        Scene::TileFocus,
        Scene::Settings,
        Scene::Onboarding,
    ];

    pub(crate) fn named(name: &str) -> Option<Scene> {
        Some(match name {
            "" | "shell" | "rail" => Scene::Shell,
            "sheet" | "agents" => Scene::Sheet,
            "handoff" => Scene::Handoff,
            "pill" => Scene::Pill,
            "field" => Scene::Field,
            "peek" => Scene::Peek,
            "thread" => Scene::Thread,
            "tile-focus" => Scene::TileFocus,
            "settings" => Scene::Settings,
            "onboarding" => Scene::Onboarding,
            _ => return None,
        })
    }

    pub(crate) fn asked() -> Scene {
        let env = std::env::var("PREVIEW_SCENE").ok();
        Scene::chosen(std::env::args().skip(1), env.as_deref())
    }

    fn chosen(args: impl IntoIterator<Item = String>, env: Option<&str>) -> Scene {
        let arg = args.into_iter().find_map(|arg| match arg.as_str() {
            "--ui2" => Some(Scene::Shell),
            arg => {
                Scene::named((arg.strip_prefix("--ui2=")).or_else(|| arg.strip_prefix("--scene="))?)
            }
        });
        (arg.or_else(|| Scene::named(env?))).unwrap_or(Scene::Shell)
    }

    fn agents(self) -> Vec<Agent> {
        let working = Agent {
            doing: "Comparing three flights".into(),
            tab: Some(13),
            site: "flights.example".into(),
            log: vec![LogLine {
                action: "Read the page".into(),
                site: "flights.example".into(),
                refused: "".into(),
                ..Default::default()
            }],
            ..Agent::new("research", "Research", AgentState::Working)
        };
        let handing = Agent {
            doing: "Paying for the order".into(),
            tab: Some(14),
            handover: Some(Handover {
                tab: 14,
                line: "Sign in, then hand the tab back.".into(),
            }),
            ..Agent::new("checkout", "Checkout", AgentState::Handoff)
        };
        match self {
            Scene::Shell | Scene::Pill | Scene::Field | Scene::Peek | Scene::Onboarding => {
                Vec::new()
            }
            Scene::Sheet | Scene::Settings => vec![
                working,
                Agent {
                    doing: "Waiting for a reply".into(),
                    ..Agent::new("inbox", "Inbox", AgentState::Waiting)
                },
            ],
            Scene::Handoff | Scene::Thread | Scene::TileFocus => vec![working, handing],
        }
    }
}

fn tab(id: u64, title: &str, url: &str, pinned: bool) -> TabState {
    TabState {
        id,
        title: title.into(),
        url: url.into(),
        pinned,
    }
}

pub(crate) fn tabs() -> Tabs {
    Tabs {
        spaces: vec![
            SpaceState {
                id: 1,
                name: "Home".into(),
                tabs: vec![
                    tab(10, "Mail", "https://mail.example/", true),
                    tab(11, "Calendar", "https://calendar.example/", true),
                    tab(12, "Morning news", "https://news.example/today", false),
                    tab(
                        13,
                        "Flights to Lisbon",
                        "https://flights.example/lis",
                        false,
                    ),
                    tab(14, "Checkout", "http://shop.example/cart", false),
                ],
            },
            SpaceState {
                id: 2,
                name: "Work".into(),
                tabs: vec![tab(20, "Roadmap", "https://docs.example/roadmap", true)],
            },
        ],
        space: 1,
        selected: 12,
    }
}

#[derive(Default)]
pub(crate) struct Still {
    tabs: RefCell<Tabs>,
    done: RefCell<Vec<String>>,
}

impl Still {
    pub(crate) fn new(tabs: Tabs) -> Self {
        Still {
            tabs: RefCell::new(tabs),
            done: RefCell::default(),
        }
    }

    fn did(&self, what: String) {
        log!("preview: ui2 {what}");
        self.done.borrow_mut().push(what);
    }

    #[cfg(test)]
    pub(crate) fn take(&self) -> Vec<String> {
        self.done.take()
    }
}

impl Navigator for Still {
    fn open_url(&self, url: &str, _: &mut App) {
        let mut tabs = self.tabs.borrow_mut();
        let id = (tabs.spaces.iter())
            .flat_map(|space| &space.tabs)
            .map(|tab| tab.id)
            .max()
            .unwrap_or(0)
            + 1;
        let shown = tabs.space;
        if let Some(space) = tabs.spaces.iter_mut().find(|space| space.id == shown) {
            space.tabs.push(tab(id, url, url, false));
            tabs.selected = id;
        }
        drop(tabs);
        self.did(format!("open {url}"));
    }

    fn new_tab(&self, cx: &mut App) {
        self.open_url("about:blank", cx);
    }

    fn select_tab(&self, tab: u64, _: &mut App) {
        let mut tabs = self.tabs.borrow_mut();
        if let Some(space) = tabs.space_of(tab) {
            tabs.space = space;
            tabs.selected = tab;
        }
        drop(tabs);
        self.did(format!("select {tab}"));
    }

    fn close_tab(&self, tab: u64, _: &mut App) {
        let mut tabs = self.tabs.borrow_mut();
        for space in &mut tabs.spaces {
            space.tabs.retain(|each| each.id != tab);
        }
        if tabs.selected == tab {
            tabs.selected = tabs
                .shown()
                .and_then(|space| space.tabs.last())
                .map_or(0, |tab| tab.id);
        }
        drop(tabs);
        self.did(format!("close {tab}"));
    }

    fn select_space(&self, space: u64, _: &mut App) {
        let mut tabs = self.tabs.borrow_mut();
        if let Some(first) = (tabs.spaces.iter().find(|each| each.id == space))
            .map(|each| each.tabs.first().map_or(0, |tab| tab.id))
        {
            tabs.space = space;
            tabs.selected = first;
        }
        drop(tabs);
        self.did(format!("space {space}"));
    }

    fn reload(&self, tab: u64, _: &mut App) {
        self.did(format!("reload {tab}"));
    }

    fn stop_loading(&self, tab: u64, _: &mut App) {
        self.did(format!("stop {tab}"));
    }

    fn go_back(&self, tab: u64, _: &mut App) {
        self.did(format!("back {tab}"));
    }

    fn go_forward(&self, tab: u64, _: &mut App) {
        self.did(format!("forward {tab}"));
    }

    fn find_in_page(&self, tab: u64, _: &mut App) {
        self.did(format!("find {tab}"));
    }

    fn toggle_devtools(&self, tab: u64, _: &mut App) {
        self.did(format!("devtools {tab}"));
    }

    fn new_window(&self, _: &mut App) {
        self.did("new window".into());
    }

    fn security_state(&self, tab: u64, _: &App) -> Security {
        (self.tabs.borrow().tab(tab)).map_or_else(Security::default, |tab| Security::of(&tab.url))
    }

    fn snapshot_tabs_and_spaces(&self, _: &App) -> Tabs {
        self.tabs.borrow().clone()
    }
}

pub(crate) fn spaces(tabs: &Tabs) -> Vec<SpaceSummary> {
    (tabs.spaces.iter())
        .map(|space| SpaceSummary {
            id: space.id,
            name: space.name.as_str().into(),
            profile: "Personal".into(),
            tab_count: space.tabs.len(),
        })
        .collect()
}

fn page_of(url: &str) -> PageState {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    PageState {
        host: rest.split('/').next().unwrap_or(rest).into(),
        security: match Security::of(url) {
            Security::Secure => SecurityVerdict::Secure,
            Security::NotSecure => SecurityVerdict::NotSecure,
            Security::Internal => SecurityVerdict::Internal,
        },
        extensions: vec!["Reader".into()],
        ..PageState::default()
    }
}

pub(crate) struct Showroom {
    navigator: Rc<Still>,
    agents: Vec<Agent>,
    shell: RefCell<WeakEntity<WovenShell>>,
}

impl Showroom {
    pub(crate) fn new(scene: Scene) -> Rc<Showroom> {
        Rc::new(Showroom {
            navigator: Rc::new(Still::new(tabs())),
            agents: scene.agents(),
            shell: RefCell::new(WeakEntity::new_invalid()),
        })
    }

    pub(crate) fn snapshot(&self, cx: &App) -> Snapshot {
        let tabs = self.navigator.snapshot_tabs_and_spaces(cx);
        let url = (tabs.tab(tabs.selected)).map_or(String::new(), |tab| tab.url.clone());
        Snapshot {
            space_id: tabs.space,
            spaces: spaces(&tabs),
            folders: vec![Folder {
                id: 40,
                name: "Trip".into(),
                tabs: vec![13],
                open: true,
            }],
            page: page_of(&url),
            downloads: vec![
                Download {
                    id: 7,
                    name: "boarding-pass.pdf".into(),
                    progress: Some(0.62),
                    ..Default::default()
                },
                Download {
                    id: 8,
                    name: "itinerary.png".into(),
                    progress: None,
                    ..Default::default()
                },
            ],
            media: vec![Media {
                tab: 12,
                title: "Morning news".into(),
                playing: true,
                controllable: true,
                volume: Some(100),
                ..Default::default()
            }],
            archive: (1..=3)
                .map(|at| Archived {
                    tab: 100 + at,
                    space: tabs.space,
                    at: at as usize,
                    title: format!("Closed page {at}"),
                    url: format!("https://closed.example/{at}"),
                    closed: 0,
                })
                .collect(),
            window_width: WIDTH as f32,
            favorites: (tabs.shown().into_iter())
                .flat_map(|space| &space.tabs)
                .filter(|tab| tab.pinned)
                .map(|tab| tab.id)
                .collect(),
            ..tabs.woven(self.agents.clone())
        }
    }

    #[cfg(test)]
    pub(crate) fn navigator(&self) -> &Still {
        &self.navigator
    }

    fn refresh(&self, cx: &mut App) {
        let snapshot = self.snapshot(cx);
        if let Some(shell) = self.shell.borrow().upgrade() {
            shell.update(cx, |shell, cx| shell.set_snapshot(snapshot, cx));
        }
    }

    pub(crate) fn shell(self: &Rc<Self>, cx: &mut App) -> Entity<WovenShell> {
        let first = self.snapshot(cx);
        let host: Rc<dyn woven_ui::Host> = self.clone();
        let shell = cx.new(|_| WovenShell::new(host, first));
        self.shell.replace(shell.downgrade());
        shell
    }

    fn thread(&self, scene: Scene) -> Thread {
        let agent = (scene.agents().into_iter())
            .find(|agent| agent.state == AgentState::Handoff)
            .unwrap_or_default();
        Thread {
            agent,
            title: "Book a flight to Lisbon".into(),
            stamp: "Today 9:34 PM".into(),
            running: Some(14),
            space: "Nordic Bank".into(),
            messages: vec![
                Message {
                    from: Speaker::You,
                    text: "Book the cheapest flight to Lisbon on Friday on @flights.example."
                        .into(),
                },
                Message {
                    from: Speaker::Trace,
                    text: "Read 3 pages on flights.example".into(),
                },
                Message {
                    from: Speaker::Agent,
                    text: "Found three fares. The checkout asks you to sign in.".into(),
                },
                Message {
                    from: Speaker::Live,
                    text: "Opening the checkout on shop.example…".into(),
                },
            ],
            tiles: vec![
                Tile {
                    tab: 13,
                    title: "Flights to Lisbon".into(),
                    host: "flights.example".into(),
                },
                Tile {
                    tab: 14,
                    title: "Checkout".into(),
                    host: "shop.example".into(),
                },
            ],
            ..Default::default()
        }
    }
}

impl woven_ui::Host for Showroom {
    fn select(&self, tab: u64, cx: &mut App) {
        self.navigator.select_tab(tab, cx);
        self.refresh(cx);
    }

    fn place(&self, frame: woven_ui::RailFrame, _: &mut App) {
        log!("preview: ui2 panel {}", frame.width);
    }

    fn focus_agent(&self, agent: &str, _: Option<u64>, _: &mut App) {
        log!("preview: ui2 focus {agent}");
    }

    fn workspace(&self, agent: Option<&str>, _: &mut App) {
        log!("preview: ui2 workspace {agent:?}");
    }

    fn sheet(&self, action: SheetAction, cx: &mut App) {
        log!("preview: ui2 sheet {action:?}");
        match action {
            SheetAction::SwitchSpace(space) => self.navigator.select_space(space, cx),
            SheetAction::NewTab => self.navigator.new_tab(cx),
            _ => return,
        }
        self.refresh(cx);
    }

    fn handoff(&self, agent: &str, tab: u64, step: Move, _: &mut App) {
        log!("preview: ui2 handoff {agent} tab {tab} {step:?}");
    }

    fn answer(&self, agent: &str, answer: Answer, _: &mut App) {
        log!("preview: ui2 answer {agent} {answer:?}");
    }

    fn stop(&self, agent: &str, _: &mut App) {
        log!("preview: ui2 stop {agent}");
    }
}

struct Said;

impl CapsuleHost for Said {
    fn capsule(&self, action: CapsuleAction, _: &mut App) {
        log!("preview: ui2 pill {action:?}");
    }
}

impl FieldHost for Said {
    fn field(&self, action: FieldAction, _: &mut App) {
        log!("preview: ui2 field {action:?}");
    }
}

impl PeekHost for Said {
    fn peek(&self, action: PeekAction, _: &Peek, _: &mut App) {
        log!("preview: ui2 peek {action:?}");
    }
}

impl ThreadHost for Said {
    fn thread(&self, agent: &str, action: ThreadAction, _: &mut App) {
        log!("preview: ui2 thread {agent} {action:?}");
    }
}

impl SettingsHost for Said {
    fn changed(&self, change: &Change, _: &SettingsState, _: &mut App) {
        log!("preview: ui2 settings {change:?}");
    }

    fn request(&self, request: Request, _: &mut App) {
        log!("preview: ui2 settings asks {request:?}");
    }
}

impl OnboardingHost for Said {
    fn act(&self, action: &OnboardingAction, _: &OnboardingState, _: &mut App) {
        log!("preview: ui2 onboarding {action:?}");
    }
}

const WIDTH: f64 = 1280.;
const HEIGHT: f64 = 800.;

pub(crate) struct Showcase {
    surface: AnyView,
    frame: Option<Rect>,
}

impl Render for Showcase {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let surface = self.surface.clone();
        let root = div().id("ui2-showcase").size_full().relative();
        match self.frame {
            Some(frame) => root.child(
                div()
                    .absolute()
                    .left(px(frame.x))
                    .top(px(frame.y))
                    .w(px(frame.width))
                    .h(px(frame.height))
                    .child(surface),
            ),
            None => root.child(surface),
        }
    }
}

fn composer() -> ComposerState {
    let model = |provider: &str, id: &str, label: &str| ModelChoice {
        efforts: woven_ui::field::Effort::supported(["low", "medium", "high"]),
        provider: provider.into(),
        id: id.into(),
        label: label.into(),
    };
    ComposerState::new(
        vec![
            model("claude", "claude-opus-5-5", "Opus 5.5"),
            model("agy", "gemini-4-neon", "Gemini 4 Neon"),
        ],
        Composer::default(),
    )
}

pub(crate) fn showcase(scene: Scene, window: &mut Window, cx: &mut App) -> Showcase {
    let room = Showroom::new(scene);
    let snapshot = room.snapshot(cx);
    let said = Rc::new(Said);
    let (width, height) = (WIDTH as f32, HEIGHT as f32);
    let (surface, frame): (AnyView, Option<Rect>) = match scene {
        Scene::Shell | Scene::Sheet | Scene::Handoff => {
            let shell = room.shell(cx);
            if scene != Scene::Shell {
                shell.update(cx, |shell, cx| shell.set_expanded(true, cx));
            }
            (shell.into(), None)
        }
        Scene::Pill => {
            let page = snapshot.page.clone();
            let pill = cx.new(|cx| {
                let mut pill = CapsuleView::new(said, snapshot.space.clone(), page, cx);
                pill.hover(true, cx);
                pill
            });
            (pill.into(), None)
        }
        Scene::Field => {
            let pinned: Vec<TabInfo> = snapshot.pinned().cloned().collect();
            let field = cx.new(|cx| {
                let mut field = OneField::new(said, Placement::EmptySpace, composer(), cx);
                field.set_pinned(pinned, snapshot.surface, cx);
                field.show(Placement::EmptySpace, FieldMode::Search, window, cx);
                field
            });
            let bar = field::frame(FieldAnchor::Center, width, height, 0., 0.);
            let frame = Rect {
                height: height - bar.y,
                ..bar
            };
            (field.into(), Some(frame))
        }
        Scene::Peek => {
            let peek = Peek {
                kind: PeekKind::Link,
                host: "docs.example".into(),
                url: "https://docs.example/guide".into(),
            };
            (cx.new(|cx| PeekView::new(said, peek, cx)).into(), None)
        }
        Scene::Thread | Scene::TileFocus => {
            let thread = room.thread(scene);
            let view = cx.new(|cx| ThreadWorkspace::new(said, thread, composer(), cx));
            if scene == Scene::TileFocus {
                view.update(cx, |view, cx| view.focus_tile(13, cx));
            }
            (view.into(), None)
        }
        Scene::Settings => {
            let profiles = vec![Profile {
                name: "Personal".into(),
                prefs: Default::default(),
            }];
            let about = AboutInfo {
                version: browser::build_info::version().into(),
                engine: (browser::build_info::ENGINE_VERSION.clone())
                    .unwrap_or_default()
                    .into(),
            };
            let state =
                SettingsState::new(snapshot.spaces.clone(), profiles, snapshot.space_id, about);
            (cx.new(|cx| SettingsView::new(said, state, cx)).into(), None)
        }
        Scene::Onboarding => {
            let config = OnboardingConfig {
                os: match cfg!(target_os = "macos") {
                    true => HostOs::MacOs,
                    false => HostOs::Linux,
                },
                version: browser::build_info::version().into(),
                mono: browser::face::mono(&cx.text_system().all_font_names()).into(),
            };
            (
                cx.new(|cx| OnboardingView::new(said, config, window, cx))
                    .into(),
                None,
            )
        }
    };
    Showcase { surface, frame }
}

pub(crate) fn open(scene: Scene, cx: &mut App) {
    let (mut x, mut y) = (0., 0.);
    unsafe { super::host_centered(WIDTH, HEIGHT, &mut x, &mut y) };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(x as f32), px(y as f32)),
            size(px(WIDTH as f32), px(HEIGHT as f32)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.), px(16.))),
        }),
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        let shown = showcase(scene, window, cx);
        cx.new(|_| shown)
    }) {
        Ok(_) => log!("preview: ui2 {scene:?} shown"),
        Err(error) => log!("preview: ui2 {scene:?} couldn't open: {error}"),
    }
    cx.activate(false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn still_navigator_moves_between_tabs_and_spaces(cx: &mut TestAppContext) {
        let still = Still::new(tabs());
        cx.update(|cx| {
            still.select_tab(20, cx);
            assert_eq!(still.snapshot_tabs_and_spaces(cx).space, 2);
            still.select_space(1, cx);
            assert_eq!(still.snapshot_tabs_and_spaces(cx).selected, 10);
            still.new_tab(cx);
            let tabs = still.snapshot_tabs_and_spaces(cx);
            assert_eq!(tabs.selected, 21);
            assert_eq!(
                tabs.tab(21).map(|tab| tab.url.as_str()),
                Some("about:blank")
            );
            still.close_tab(21, cx);
            assert_eq!(still.snapshot_tabs_and_spaces(cx).selected, 14);
            assert_eq!(still.security_state(14, cx), Security::NotSecure);
            assert_eq!(still.security_state(10, cx), Security::Secure);
            still.reload(14, cx);
        });
        assert_eq!(
            still.take(),
            [
                "select 20",
                "space 1",
                "open about:blank",
                "close 21",
                "reload 14"
            ]
        );
    }

    #[test]
    fn every_scene_has_a_flag_and_old_flags_still_work() {
        for scene in Scene::ALL {
            let flag = match scene {
                Scene::TileFocus => "tile-focus".to_string(),
                scene => format!("{scene:?}").to_lowercase(),
            };
            assert_eq!(Scene::named(&flag), Some(scene), "{flag}");
        }
        assert_eq!(Scene::named("rail"), Some(Scene::Shell));
        assert_eq!(Scene::named("agents"), Some(Scene::Sheet));
        assert_eq!(Scene::named("nope"), None);
    }

    #[test]
    fn the_preview_opens_the_shell_unless_a_scene_is_asked_for() {
        let args = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        assert_eq!(Scene::chosen(args(&[]), None), Scene::Shell);
        assert_eq!(
            Scene::chosen(args(&["--ui2"]), Some("settings")),
            Scene::Shell
        );
        assert_eq!(Scene::chosen(args(&["--ui2=peek"]), None), Scene::Peek);
        assert_eq!(
            Scene::chosen(args(&["--scene=tile-focus"]), None),
            Scene::TileFocus
        );
        assert_eq!(
            Scene::chosen(args(&["--other"]), Some("settings")),
            Scene::Settings
        );
        assert_eq!(
            Scene::chosen(args(&["--scene=nope"]), Some("nope")),
            Scene::Shell
        );
    }

    #[gpui::test]
    fn the_sheet_scenes_draw_their_shell_from_the_navigator(cx: &mut TestAppContext) {
        for scene in [Scene::Shell, Scene::Sheet, Scene::Handoff] {
            let room = Showroom::new(scene);
            let shell = cx.update(|cx| room.shell(cx));
            shell.read_with(cx, |shell, _| {
                let snapshot = shell.snapshot();
                assert_eq!(snapshot.space.as_ref(), "Home");
                assert_eq!(snapshot.tabs.len(), 5);
                assert_eq!(snapshot.selected, 12);
                assert_eq!(snapshot.spaces.len(), 2);
                assert_eq!(snapshot.page.security, SecurityVerdict::Secure);
                assert!(snapshot.active_download().is_some());
                assert_eq!(snapshot.agents.len(), scene.agents().len());
            });
            cx.update(|cx| woven_ui::Host::select(room.as_ref(), 13, cx));
            shell.read_with(cx, |shell, _| assert_eq!(shell.snapshot().selected, 13));
            cx.update(|cx| woven_ui::Host::sheet(room.as_ref(), SheetAction::SwitchSpace(2), cx));
            shell.read_with(cx, |shell, _| assert_eq!(shell.snapshot().space_id, 2));
            assert_eq!(room.navigator().take(), ["select 13", "space 2"]);
        }
    }

    #[gpui::test]
    fn every_scene_builds_its_real_surface(cx: &mut TestAppContext) {
        for scene in Scene::ALL {
            let (view, cx) = cx.add_window_view(|window, cx| showcase(scene, window, cx));
            cx.run_until_parked();
            let framed = view.read_with(cx, |shown, _| shown.frame.is_some());
            assert_eq!(framed, scene == Scene::Field, "{scene:?}");
        }
    }
}
