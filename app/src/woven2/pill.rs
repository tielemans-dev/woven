use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

use browser::find_status::Find;
use browser::log;
use browser::navigator::Navigator;
use browser::shell::{Browser, Command, Shell};
use browser::woven2_settings::Ui2Prefs;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, IntoElement, Render, TitlebarOptions,
    WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, point, prelude::*, px, size,
};
use woven_ui::capsule::{
    self, CapsuleAction, CapsuleHost, CapsuleView, FindStep, Popover, RestPreference, Shape,
    SitePermission, SpaceStep, TopBarProbe, ZoomStep,
};
use woven_ui::layout::Rect;
use woven_ui::model::{Matches, SiteValue, SurfaceStyle};
use woven_ui::peek::{Peek, PeekHost, PeekKind, PeekView};
use woven_ui::settings::AddressPill;
use woven_ui::tokens::{size as sizes, space};
use woven_ui::{PageState, Snapshot};

use crate::engine::Engine;
use crate::{ns_view, platform};
use browser::bc_safe;

pub(super) const SHADOW: f32 = 24.;
pub(super) const DEEP_SHADOW: f32 = woven_ui::glass::DEEP_DROP + woven_ui::glass::DEEP_BLUR;

pub(super) fn zoom_step(step: ZoomStep) -> i32 {
    match step {
        ZoomStep::Out => -1,
        ZoomStep::In => 1,
        ZoomStep::Reset => 0,
    }
}

pub(super) fn matches_of(find: &Find) -> Option<Matches> {
    find.open.then(|| Matches {
        at: find.selected.max(0) as usize,
        of: find.matches.max(0) as usize,
    })
}

pub(super) fn popover_height(popover: Option<Popover>, extensions: usize) -> f32 {
    popover.map_or(0., |popover| {
        space::DETACHED + capsule::popover_height(popover, extensions)
    })
}

pub(super) fn probe(top_center_occupied: bool, header_height: f64) -> TopBarProbe {
    let header_height_px = match header_height.is_finite() {
        true => header_height.max(0.) as f32,
        false => 0.,
    };
    TopBarProbe {
        top_center_occupied,
        header_height_px,
    }
}

pub(super) fn rest_of(address_pill: AddressPill) -> RestPreference {
    match address_pill {
        AddressPill::Smart => RestPreference::Smart,
        AddressPill::Minimal => RestPreference::Minimal,
    }
}

thread_local! {
    static PROBES: RefCell<HashMap<u64, TopBarProbe>> = RefCell::new(HashMap::new());
    static ZOOMS: RefCell<HashMap<u64, u16>> = RefCell::new(HashMap::new());
}

pub(super) fn zoom_of(tab: u64) -> u16 {
    ZOOMS.with_borrow(|zooms| zooms.get(&tab).copied().unwrap_or(100))
}

pub(super) fn keep_zoom(tab: u64, percent: i32) -> u16 {
    let percent = percent.clamp(0, i32::from(u16::MAX)) as u16;
    ZOOMS.with_borrow_mut(|zooms| match percent {
        100 => zooms.remove(&tab),
        _ => zooms.insert(tab, percent),
    });
    percent
}

fn read_zoom(tab: u64) {
    if tab != 0
        && let Some(percent) = crate::bc_api::tab_zoom(tab)
    {
        keep_zoom(tab, if percent == 0 { 100 } else { percent });
    }
}

pub(super) fn forget_zoom(tab: u64) {
    ZOOMS.with_borrow_mut(|zooms| zooms.remove(&tab));
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fed {
    selected: u64,
    page: PageState,
    window_width: f32,
    surface: SurfaceStyle,
    space: Arc<str>,
    title: Arc<str>,
}

impl Fed {
    pub(super) fn of(snapshot: &Snapshot) -> Fed {
        Fed {
            selected: snapshot.selected,
            page: snapshot.page.clone(),
            window_width: snapshot.window_width,
            surface: snapshot.surface,
            space: snapshot.space.clone(),
            title: (snapshot.selected_tab()).map_or_else(|| "".into(), |tab| tab.title.clone()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SiteRead {
    tab: u64,
    camera: Option<(i32, SiteValue)>,
    microphone: Option<(i32, SiteValue)>,
    notifications: Option<(i32, SiteValue)>,
    popups: Option<(i32, SiteValue)>,
    camera_embargoed: bool,
    notifications_embargoed: bool,
}

impl SiteRead {
    pub(super) fn of(tab: u64, permissions: &[crate::site_controls::Permission]) -> SiteRead {
        let find = |key: &str| {
            (permissions.iter())
                .find(|permission| permission.key.as_ref() == key)
                .map(|permission| (permission.kind, site_value(permission.value)))
        };
        let embargoed = |keys: &[&str]| {
            (permissions.iter())
                .any(|permission| permission.embargoed && keys.contains(&permission.key.as_ref()))
        };
        SiteRead {
            tab,
            camera: find("media-stream-camera"),
            microphone: find("media-stream-mic"),
            notifications: find("notifications"),
            popups: find("popups"),
            camera_embargoed: embargoed(&["media-stream-camera", "media-stream-mic"]),
            notifications_embargoed: embargoed(&["notifications"]),
        }
    }

    fn kinds(&self, permission: SitePermission) -> Vec<i32> {
        let kinds = match permission {
            SitePermission::Camera => [self.camera, self.microphone],
            SitePermission::Notifications => [self.notifications, None],
            SitePermission::Popups => [self.popups, None],
        };
        kinds.into_iter().flatten().map(|(kind, _)| kind).collect()
    }

    fn set(&mut self, permission: SitePermission, value: SiteValue) {
        let held = match permission {
            SitePermission::Camera => vec![&mut self.camera, &mut self.microphone],
            SitePermission::Notifications => vec![&mut self.notifications],
            SitePermission::Popups => vec![&mut self.popups],
        };
        for (_, each) in held.into_iter().flatten() {
            *each = value;
        }
        match permission {
            SitePermission::Camera => self.camera_embargoed = false,
            SitePermission::Notifications => self.notifications_embargoed = false,
            SitePermission::Popups => {}
        }
    }

    pub(super) fn onto(&self, page: PageState) -> PageState {
        let camera = self.camera.or(self.microphone).map(|(_, value)| value);
        let notifications = self.notifications.map(|(_, value)| value);
        PageState {
            camera: camera.unwrap_or(page.camera),
            notifications: notifications.unwrap_or(page.notifications),
            popups: self.popups.map_or(page.popups, |(_, value)| value),
            camera_embargoed: self.camera_embargoed,
            notifications_embargoed: self.notifications_embargoed,
            ..page
        }
    }
}

fn site_value(value: crate::site_controls::Value) -> SiteValue {
    match value {
        crate::site_controls::Value::Allow => SiteValue::Allowed,
        crate::site_controls::Value::Block => SiteValue::Blocked,
        crate::site_controls::Value::Ask => SiteValue::Ask,
    }
}

fn bc_site_value(value: SiteValue) -> i32 {
    match value {
        SiteValue::Allowed => bc_safe::SITE_ALLOW,
        SiteValue::Blocked => bc_safe::SITE_BLOCK,
        SiteValue::Ask => bc_safe::SITE_ASK,
    }
}

const UNPROBED: TopBarProbe = TopBarProbe {
    top_center_occupied: true,
    header_height_px: 0.,
};

pub(super) fn probe_of(tab: u64) -> TopBarProbe {
    PROBES.with_borrow(|probes| probes.get(&tab).copied().unwrap_or(UNPROBED))
}

pub(super) fn keep_probe(tab: u64, probe: TopBarProbe) -> bool {
    PROBES.with_borrow_mut(|probes| probes.insert(tab, probe) != Some(probe))
}

pub(super) fn forget_probe(tab: u64) {
    PROBES.with_borrow_mut(|probes| probes.remove(&tab));
}

pub(super) fn frame(
    page_width: f32,
    shape: Shape,
    width: f32,
    popover: Option<(Popover, f32)>,
) -> Rect {
    let rect = capsule::frame(page_width, 0., shape, width);
    let (width, height, room) = match popover {
        Some((popover, height)) => (
            rect.width.max(capsule::popover_width(popover)),
            height,
            DEEP_SHADOW,
        ),
        None => (rect.width, 0., SHADOW),
    };
    Rect {
        x: rect.x + (rect.width - width) / 2. - room,
        y: 0.,
        width: width + 2. * room,
        height: rect.y + rect.height + height + room,
    }
}

struct PillHost {
    window: bc_safe::Id,
    ui_view: *mut c_void,
    shell: WeakEntity<Shell>,
    engine: Rc<Engine>,
    query: Rc<RefCell<String>>,
}

impl PillHost {
    fn tab(&self, cx: &App) -> u64 {
        self.shell
            .upgrade()
            .map_or(0, |shell| shell.read(cx).selected())
    }

    fn run(&self, command: Command, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |shell, cx| shell.run(command, "ui2", cx));
        }
    }

    fn find(&self, tab: u64, forward: bool) {
        find_in(tab, &self.query.borrow(), forward);
    }
}

fn find_in(tab: u64, query: &str, forward: bool) {
    if tab != 0 {
        _ = bc_safe::tab_find(tab, query, forward);
    }
}

impl CapsuleHost for PillHost {
    fn capsule(&self, action: CapsuleAction, cx: &mut App) {
        let tab = self.tab(cx);
        match action {
            CapsuleAction::OpenField => {
                let window = self.window;
                let url = (self.shell.upgrade()).map(|shell| shell.read(cx).page(tab).url.clone());
                cx.defer(move |cx| super::modal::field(window, url.map(|url| (tab, url)), cx));
            }
            CapsuleAction::Back => Navigator::go_back(self.engine.as_ref(), tab, cx),
            CapsuleAction::Forward => Navigator::go_forward(self.engine.as_ref(), tab, cx),
            CapsuleAction::Spaces => {
                let window = self.window;
                cx.defer(move |cx| super::modal::stage(window, cx));
            }
            CapsuleAction::StepSpace(SpaceStep::Previous) => self.run(Command::PreviousSpace, cx),
            CapsuleAction::StepSpace(SpaceStep::Next) => self.run(Command::NextSpace, cx),
            CapsuleAction::Find(typed) => {
                self.query.replace(typed);
                self.find(tab, true);
            }
            CapsuleAction::FindStep(FindStep::Next) => self.find(tab, true),
            CapsuleAction::FindStep(FindStep::Previous) => self.find(tab, false),
            CapsuleAction::FindStep(FindStep::Close) => {
                self.query.borrow_mut().clear();
                let ui_view = self.ui_view;
                bc_safe::tab_find_close(tab);
                unsafe {
                    #[cfg(target_os = "macos")]
                    platform::host_release_find_bar_keyboard(ui_view);
                    platform::host_show_find_bar(ui_view, false);
                }
                if tab != 0 {
                    bc_safe::window_focus_page(self.window);
                    #[cfg(target_os = "macos")]
                    unsafe {
                        platform::host_focus_page_view(ui_view)
                    };
                }
                let window = self.window;
                if tab != 0 {
                    cx.defer(move |_| {
                        bc_safe::window_focus_page(window);
                        #[cfg(target_os = "macos")]
                        unsafe {
                            platform::host_focus_page_view(ui_view)
                        };
                    });
                }
            }
            CapsuleAction::Mute(muted) => self.engine.set_muted(tab, muted, cx),
            CapsuleAction::Zoom(step) if tab != 0 => {
                let percent = bc_safe::tab_zoom(tab, zoom_step(step));
                log!("browser: ui2 zoom {tab} {percent}%");
                let window = self.window;
                cx.defer(move |cx| _ = zoomed(window, tab, percent, cx));
            }
            CapsuleAction::Zoom(_) => {}
            CapsuleAction::ShowSecurity => {
                let url = self
                    .shell
                    .upgrade()
                    .map(|shell| shell.read(cx).page(tab).url.clone());
                let target = match url.as_deref() {
                    Some(url) if url.starts_with("http://") || url.starts_with("https://") => {
                        format!("chrome://settings/content/siteDetails?site={url}")
                    }
                    _ => "chrome://settings/content".to_string(),
                };
                self.engine.open_page(&target, cx);
            }
            CapsuleAction::BlockAgents(block) => {
                if let Some(agents) = browser::agents::global(cx) {
                    agents.update(cx, |agents, cx| agents.fence_tab(tab, block, cx));
                }
            }
            CapsuleAction::MarkSensitive(on) => {
                if let Some(agents) = browser::agents::global(cx) {
                    agents.update(cx, |agents, cx| agents.mark_tab_sensitive(tab, on, cx));
                }
            }
            CapsuleAction::Extension(name) => {
                let run = (browser::shell::bar_commands(&name, cx).into_iter())
                    .find(|row| {
                        row.name.as_ref() == name.as_ref()
                            && matches!(row.command, Command::RunExtension(_))
                    })
                    .map(|row| row.command);
                self.run(run.unwrap_or(Command::ManageExtensions), cx);
            }
            CapsuleAction::ManageExtensions => self.run(Command::ManageExtensions, cx),
            CapsuleAction::SitePermission(permission, value) if tab != 0 => {
                let window = self.window;
                let read = (pill_of(window).and_then(|pill| pill.read(cx).ok()))
                    .and_then(|pill| pill.site.clone())
                    .filter(|site| site.tab == tab);
                let kinds = read
                    .as_ref()
                    .map_or_else(Vec::new, |site| site.kinds(permission));
                if kinds.is_empty() {
                    return self.capsule(CapsuleAction::ShowSecurity, cx);
                }
                log!("browser: ui2 site {permission:?} {value:?} on {tab}");
                for kind in kinds {
                    bc_safe::tab_set_site_permission(tab, kind, bc_site_value(value));
                }
                cx.defer(move |cx| {
                    if let Some(pill) = pill_of(window) {
                        _ = pill.update(cx, |pill, _, cx| {
                            if let Some(site) = pill.site.as_mut().filter(|site| site.tab == tab) {
                                site.set(permission, value);
                            }
                            pill.refresh(cx);
                        });
                    }
                });
            }
            CapsuleAction::SitePermission(..) => {}
            CapsuleAction::ClearSiteData if tab != 0 => {
                log!("browser: ui2 clear site data {tab}");
                Browser::clear_site_data(self.engine.as_ref(), tab, cx);
            }
            CapsuleAction::ClearSiteData => {}
        }
    }
}

pub(crate) struct Pill {
    capsule: Entity<CapsuleView>,
    shell: WeakEntity<Shell>,
    ui_view: *mut c_void,
    page_width: f32,
    page: PageState,
    site: Option<SiteRead>,
    reading: Option<u64>,
    matches: HashMap<u64, Matches>,
    tab: u64,
    surface: SurfaceStyle,
    rest: RestPreference,
    full_url: bool,
    placed: Option<Rect>,
    peek: Option<Entity<PeekView>>,
    query: Rc<RefCell<String>>,
    hidden: bool,
    bare: bool,
}

pub(super) fn peek_frame(kind: PeekKind, page_width: f32, page_height: f32) -> Rect {
    let controls = woven_ui::peek::frame(kind, page_width, page_height).controls;
    Rect {
        x: 0.,
        y: 0.,
        width: page_width,
        height: controls.bottom() + SHADOW,
    }
}

impl Pill {
    fn place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let capsule = self.capsule.read(cx);
        let popover = (capsule.capsule().popover()).map(|popover| {
            let count = match popover {
                Popover::SiteControls => capsule::site_extra_rows(&self.page()),
                Popover::Extensions => self.page.extensions.len(),
            };
            let height = popover_height(Some(popover), count);
            (popover, height)
        });
        let shape = match capsule.animating() {
            true => Shape::Pill {
                top: capsule::pill_top(probe_of(self.tab).header_height_px),
            },
            false => capsule.shape(),
        };
        let width = match capsule.animating() {
            true => capsule
                .width(shape, window)
                .max(capsule.width(capsule.shape(), window)),
            false => capsule.width(shape, window),
        };
        let peeking = (self.peek.as_ref()).map(|peek| peek.read(cx).peek().kind);
        let shown = match peeking {
            Some(kind) => peek_frame(kind, self.page_width, self.window_height(cx)),
            None => frame(self.page_width, shape, width, popover),
        };
        let reading = capsule.capsule().popover() == Some(Popover::SiteControls);
        self.follow_site(reading);
        if self.placed == Some(shown) || self.page_width <= 0. {
            return;
        }
        self.placed = Some(shown);
        window.resize(size(px(shown.width), px(shown.height)));
        let right = (self.page_width - shown.x - shown.width).max(0.);
        let view = ns_view(window);
        unsafe {
            platform::host_add_find_bar(self.ui_view, view, right.into(), 0.);
            platform::host_show_find_bar(self.ui_view, false);
        }
    }

    fn follow_site(&mut self, open: bool) {
        let want = Some(self.tab).filter(|tab| open && *tab != 0);
        if self.reading == want {
            return;
        }
        match want {
            Some(tab) => bc_safe::tab_site_controls(tab),
            None => bc_safe::site_controls_close(),
        }
        self.reading = want;
    }

    fn page(&self) -> PageState {
        let page = PageState {
            full_url: self.full_url,
            zoom: zoom_of(self.tab),
            matches: self.matches.get(&self.tab).copied(),
            ..self.page.clone()
        };
        match self.site.as_ref().filter(|site| site.tab == self.tab) {
            Some(site) => site.onto(page),
            None => page,
        }
    }

    fn feed(&mut self, fed: &Fed, cx: &mut Context<Self>) {
        self.tab = fed.selected;
        read_zoom(self.tab);
        self.page = fed.page.clone();
        self.page_width = fed.window_width;
        self.surface = fed.surface;
        self.rest =
            (cx.try_global::<Ui2Prefs>()).map_or(self.rest, |prefs| rest_of(prefs.address_pill));
        self.full_url = (cx.try_global::<Ui2Prefs>()).is_some_and(|prefs| prefs.show_full_url);
        let title = fed.title.clone();
        let (space, page, surface) = (fed.space.clone(), self.page(), fed.surface);
        let (probe, rest) = (probe_of(self.tab), self.rest);
        let private = (self.shell.upgrade()).is_some_and(|shell| shell.read(cx).private());
        self.capsule.update(cx, |capsule, cx| {
            capsule.set_private(private, cx);
            capsule.set_page(space, page, surface, cx);
            capsule.set_title(title, cx);
            capsule.set_probe(probe, rest, cx);
        });
    }

    fn window_height(&self, cx: &App) -> f32 {
        (self.shell.upgrade()).map_or(0., |shell| {
            f32::from(shell.read(cx).at_page_corner(0., 0., 0.).1.height)
        })
    }

    fn probed(&mut self, cx: &mut Context<Self>) {
        let (probe, rest) = (probe_of(self.tab), self.rest);
        self.capsule
            .update(cx, |capsule, cx| capsule.set_probe(probe, rest, cx));
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let page = self.page();
        let space = self.capsule.read(cx).space().into();
        let surface = self.surface;
        self.capsule
            .update(cx, |capsule, cx| capsule.set_page(space, page, surface, cx));
    }
}

impl Render for Pill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bare = self.peek.is_some()
            || (!self.capsule.read(cx).animating()
                && self.capsule.read(cx).shape() == Shape::Notch);
        let bare = self.hidden || bare;
        if bare && !self.bare {
            woven_ui::glass::clear(window);
            #[cfg(target_os = "macos")]
            unsafe {
                platform::host_set_glass(ns_view(window), 0., 0., 0., 0., 0., 0., false);
            }
        }
        self.bare = bare;
        let root = div().size_full().children(woven_ui::probe::frame());
        if self.hidden {
            return root.into_any_element();
        }
        match &self.peek {
            Some(peek) => root.child(peek.clone()).into_any_element(),
            None => root
                .px(px(SHADOW))
                .child(self.capsule.clone())
                .into_any_element(),
        }
    }
}

thread_local! {
    static PILLS: RefCell<Vec<(bc_safe::Id, WindowHandle<Pill>)>> = const { RefCell::new(Vec::new()) };
}

fn pill_of(window: bc_safe::Id) -> Option<WindowHandle<Pill>> {
    PILLS.with_borrow(|all| {
        (all.iter())
            .find(|(id, _)| *id == window)
            .map(|(_, pill)| *pill)
    })
}

pub(crate) fn open_pill(
    window: bc_safe::Id,
    ui_view: *mut c_void,
    shell: Entity<Shell>,
    engine: Rc<Engine>,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let query = Rc::new(RefCell::default());
    let host: Rc<dyn CapsuleHost> = Rc::new(PillHost {
        window,
        ui_view,
        shell: shell.downgrade(),
        engine,
        query: query.clone(),
    });
    let width = capsule::WHISPER_MAX;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width + 2. * SHADOW), px(sizes::PILL + SHADOW)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        woven_ui::probe::register(window, "pill", cx);
        cx.new(|cx| {
            let space = shell.read(cx).script_space_name(shell.read(cx).space());
            let tab = shell.read(cx).selected();
            let rest = rest_of(browser::woven2_settings::ui2_prefs(cx).address_pill);
            let capsule = cx.new(|cx| {
                let mut view = CapsuleView::new(
                    host,
                    space.unwrap_or_default().as_ref().into(),
                    PageState::default(),
                    cx,
                );
                view.set_probe(probe_of(tab), rest, cx);
                view
            });
            cx.observe_in(&capsule, window, |pill: &mut Pill, _, window, cx| {
                pill.place(window, cx)
            })
            .detach();
            cx.observe_window_appearance(window, |pill: &mut Pill, _, cx| {
                pill.capsule.update(cx, |_, cx| cx.notify());
                if let Some(peek) = &pill.peek {
                    peek.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            })
            .detach();
            Pill {
                capsule,
                shell: shell.downgrade(),
                ui_view,
                page_width: 0.,
                page: PageState::default(),
                site: None,
                reading: None,
                matches: HashMap::new(),
                tab,
                surface: SurfaceStyle::default(),
                rest,
                full_url: false,
                placed: None,
                peek: None,
                query,
                hidden: false,
                bare: false,
            }
        })
    });
    let pill = match opened {
        Ok(pill) => pill,
        Err(error) => {
            log!("browser: ui2 top pill couldn't open: {error}");
            return None;
        }
    };
    PILLS.with_borrow_mut(|all| {
        all.retain(|(id, _)| *id != window);
        all.push((window, pill));
    });
    log!("browser: ui2 top pill opened");
    Some(pill.into())
}

pub(super) fn feed(window: bc_safe::Id, fed: &Fed, cx: &mut App) {
    if let Some(pill) = pill_of(window) {
        _ = pill.update(cx, |pill, window, cx| {
            pill.feed(fed, cx);
            pill.place(window, cx);
        });
    }
}

pub(crate) fn find(window: bc_safe::Id, tab: u64, cx: &mut App) {
    let Some(pill) = pill_of(window) else {
        return;
    };
    log!("browser: ui2 find {tab}");
    _ = pill.update(cx, |pill, window, cx| {
        pill.capsule
            .update(cx, |capsule, cx| capsule.start_find(window, cx));
        unsafe { platform::host_show_find_bar(pill.ui_view, true) };
    });
}

pub(crate) fn open_site_controls(window: bc_safe::Id, tab: u64, cx: &mut App) -> bool {
    let Some(pill) = pill_of(window) else {
        return false;
    };
    log!("browser: ui2 site controls {tab}");
    _ = pill.update(cx, |pill, window_of, cx| {
        pill.capsule
            .update(cx, |capsule, cx| capsule.toggle(Popover::SiteControls, cx));
        pill.place(window_of, cx);
        let open = pill.capsule.read(cx).capsule().popover() == Some(Popover::SiteControls);
        match open {
            true => unsafe { platform::host_show_find_bar(pill.ui_view, true) },
            false => {
                #[cfg(target_os = "macos")]
                unsafe {
                    platform::host_release_find_bar_keyboard(pill.ui_view)
                };
                bc_safe::window_focus_page(window);
                #[cfg(target_os = "macos")]
                unsafe {
                    platform::host_focus_page_view(pill.ui_view)
                };
            }
        }
    });
    true
}

pub(crate) fn find_next(window: bc_safe::Id, tab: u64, forward: bool, cx: &mut App) {
    let query = pill_of(window)
        .and_then(|pill| pill.read(cx).ok())
        .map(|pill| pill.query.borrow().clone())
        .unwrap_or_default();
    match query.is_empty() {
        true => {
            bc_safe::tab_find_open(tab);
            find(window, tab, cx);
        }
        false => find_in(tab, &query, forward),
    }
}

pub(crate) fn found(tab: u64, find: &Find, cx: &mut App) {
    match find.open {
        true => log!(
            "browser: find {tab} open {} of {} {}",
            find.selected,
            find.matches,
            find.text
        ),
        false => log!("browser: find {tab} closed"),
    }
    let pills: Vec<_> = PILLS.with_borrow(|all| all.iter().map(|(_, pill)| *pill).collect());
    for pill in pills {
        _ = pill.update(cx, |pill, _, cx| {
            match matches_of(find) {
                Some(matches) => pill.matches.insert(tab, matches),
                None => pill.matches.remove(&tab),
            };
            if pill.tab == tab {
                pill.refresh(cx);
            }
        });
    }
}

pub(super) fn peek(window: bc_safe::Id, shown: Option<Peek>, host: Rc<dyn PeekHost>, cx: &mut App) {
    let Some(pill) = pill_of(window) else {
        return;
    };
    _ = pill.update(cx, |pill, window, cx| {
        let height = pill.window_height(cx);
        let surface = pill.surface;
        pill.peek = shown.map(|shown| {
            let view = cx.new(|cx| PeekView::new(host, shown.clone(), cx));
            view.update(cx, |view, cx| {
                view.set_peek(shown, surface, cx);
                view.set_page_height(height, cx);
            });
            view
        });
        pill.placed = None;
        pill.place(window, cx);
        cx.notify();
    });
}

pub(super) fn peek_note(window: bc_safe::Id, note: Option<gpui::SharedString>, cx: &mut App) {
    let Some(pill) = pill_of(window) else {
        return;
    };
    _ = pill.update(cx, |pill, _, cx| {
        if let Some(peek) = &pill.peek {
            peek.update(cx, |view, cx| view.set_note(note, cx));
        }
    });
}

pub(super) fn top_bar_changed(tab: u64, probe: TopBarProbe, cx: &mut App) {
    if !keep_probe(tab, probe) {
        return;
    }
    let pills: Vec<_> = PILLS.with_borrow(|all| all.iter().map(|(_, pill)| *pill).collect());
    for pill in pills {
        _ = pill.update(cx, |pill, window, cx| {
            if pill.tab == tab {
                pill.probed(cx);
                pill.place(window, cx);
            }
        });
    }
}

pub(super) fn zoomed(window: bc_safe::Id, tab: u64, percent: i32, cx: &mut App) -> bool {
    keep_zoom(tab, percent);
    let Some(pill) = pill_of(window) else {
        return false;
    };
    pill.update(cx, |pill, _, cx| {
        if pill.tab == tab {
            pill.refresh(cx);
            pill.capsule.update(cx, |capsule, cx| capsule.zoomed(cx));
        }
    })
    .is_ok()
}

pub(super) fn rezoom(cx: &mut App) {
    let pills: Vec<_> = PILLS.with_borrow(|all| all.iter().map(|(_, pill)| *pill).collect());
    for pill in pills {
        _ = pill.update(cx, |pill, _, cx| {
            read_zoom(pill.tab);
            pill.refresh(cx);
        });
    }
}

pub(super) fn site_read(tab: u64, read: SiteRead, cx: &mut App) {
    let pills: Vec<_> = PILLS.with_borrow(|all| all.iter().map(|(_, pill)| *pill).collect());
    for pill in pills {
        _ = pill.update(cx, |pill, _, cx| {
            if pill.reading == Some(tab) && pill.site.as_ref() != Some(&read) {
                pill.site = Some(read.clone());
                pill.refresh(cx);
            }
        });
    }
}

pub(super) fn set_hidden(window: bc_safe::Id, hidden: bool, cx: &mut App) {
    if let Some(pill) = pill_of(window) {
        _ = pill.update(cx, |pill, window, cx| {
            if pill.hidden != hidden {
                pill.hidden = hidden;
                if hidden {
                    woven_ui::glass::clear(window);
                    #[cfg(target_os = "macos")]
                    unsafe {
                        platform::host_set_glass(ns_view(window), 0., 0., 0., 0., 0., 0., false);
                    }
                }
                cx.notify();
            }
        });
    }
}

pub(super) fn closed(window: bc_safe::Id) {
    PILLS.with_borrow_mut(|all| all.retain(|(id, _)| *id != window));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_window_hugs_its_shape_so_the_page_keeps_its_clicks() {
        let whisper = frame(1200., Shape::Whisper { top: 10. }, 80., None);
        assert_eq!(whisper.width, 80. + 2. * SHADOW);
        assert_eq!(whisper.x + whisper.width / 2., 600.);
        assert_eq!(whisper.height, 10. + capsule::WHISPER + SHADOW);
        let notch = frame(1200., Shape::Notch, 80., None);
        assert_eq!(notch.width, capsule::NOTCH_WIDTH + 2. * SHADOW);
        let open = frame(1200., Shape::Pill { top: 8. }, 410., None);
        assert_eq!(open.width, 410. + 2. * SHADOW, "the open pill hugs its row");
        let long = frame(1200., Shape::Pill { top: 8. }, 900., None);
        assert_eq!(long.width, capsule::MAX_WIDTH + 2. * SHADOW);
        let controls = popover_height(Some(Popover::SiteControls), 0);
        let site = Some((Popover::SiteControls, controls));
        let popped = frame(500., Shape::Pill { top: 8. }, 200., site);
        assert_eq!(popped.width, capsule::POPOVER_WIDTH + 2. * DEEP_SHADOW);
        assert_eq!(popped.height, 8. + sizes::PILL + controls + DEEP_SHADOW);
        assert_eq!(popover_height(None, 3), 0.);
        let peeking = peek_frame(PeekKind::Link, 1440., 900.);
        assert_eq!((peeking.x, peeking.width), (0., 1440.));
        let row = woven_ui::peek::frame(PeekKind::Link, 1440., 900.).controls;
        assert_eq!(peeking.height, row.bottom() + SHADOW);
    }

    #[test]
    fn the_resting_pill_centres_on_the_page_header_it_was_told_about() {
        let header = probe(false, 52.);
        let shape = capsule::rest(header, RestPreference::Smart);
        let whisper = frame(1200., shape, 80., None);
        assert_eq!(whisper.y, 0.);
        let Shape::Whisper { top } = shape else {
            panic!("a free header rests as a whisper, not {shape:?}");
        };
        assert_eq!(top + capsule::WHISPER / 2., 26.);
        assert_eq!(whisper.height, top + capsule::WHISPER + SHADOW);
        let bare = capsule::rest(probe(false, 0.), RestPreference::Smart);
        assert_eq!(
            bare,
            Shape::Whisper {
                top: capsule::REST_TOP
            }
        );
        let busy = capsule::rest(probe(true, 52.), RestPreference::Smart);
        assert_eq!(
            frame(1200., busy, 80., None).width,
            capsule::NOTCH_WIDTH + 2. * SHADOW
        );
        let minimal = capsule::rest(header, rest_of(AddressPill::Minimal));
        assert_eq!(minimal, Shape::Notch);
        assert_eq!(probe(false, f64::NAN).header_height_px, 0.);
        assert_eq!(probe(false, -4.).header_height_px, 0.);
    }

    #[test]
    fn each_tab_keeps_its_own_top_bar_until_it_closes() {
        let (tab, other) = (90_001, 90_002);
        assert!(keep_probe(tab, probe(true, 48.)));
        assert!(!keep_probe(tab, probe(true, 48.)));
        assert!(keep_probe(other, probe(false, 40.)));
        assert!(probe_of(tab).top_center_occupied);
        assert_eq!(probe_of(other).header_height_px, 40.);
        forget_probe(tab);
        assert_eq!(probe_of(tab), UNPROBED);
        assert_eq!(probe_of(other).header_height_px, 40.);
        forget_probe(other);
    }

    #[test]
    fn a_tab_reads_back_its_zoom_from_any_path_until_it_closes() {
        let (tab, other) = (91_001, 91_002);
        assert_eq!(zoom_of(tab), 100, "an untouched tab is at 100%");
        assert_eq!(keep_zoom(tab, 125), 125);
        assert_eq!(keep_zoom(other, 90), 90);
        assert_eq!((zoom_of(tab), zoom_of(other)), (125, 90));
        keep_zoom(tab, 100);
        assert_eq!(zoom_of(tab), 100, "a reset leaves nothing behind");
        assert_eq!(keep_zoom(tab, -5), 0);
        forget_zoom(tab);
        forget_zoom(other);
        assert_eq!((zoom_of(tab), zoom_of(other)), (100, 100));
    }

    #[test]
    fn site_controls_read_camera_microphone_and_notifications_for_their_tab() {
        use crate::site_controls::{Permission, Value};
        let permission = |kind: i32, key: &str, value: Value| Permission {
            kind,
            key: key.to_string().into(),
            name: key.to_string().into(),
            value,
            state: "".into(),
            choices: Value::ALL.to_vec(),
            embargoed: false,
        };
        let mut read = SiteRead::of(
            7,
            &[
                permission(4, "media-stream-mic", Value::Allow),
                permission(5, "media-stream-camera", Value::Block),
                permission(6, "notifications", Value::Ask),
                permission(9, "geolocation", Value::Allow),
            ],
        );
        assert_eq!(read.kinds(SitePermission::Camera), [5, 4]);
        assert_eq!(read.kinds(SitePermission::Notifications), [6]);
        let page = read.onto(PageState::default());
        assert_eq!(
            (page.camera, page.notifications),
            (SiteValue::Blocked, SiteValue::Ask)
        );
        read.set(SitePermission::Camera, SiteValue::Allowed);
        read.set(SitePermission::Notifications, SiteValue::Blocked);
        let page = read.onto(PageState::default());
        assert_eq!(
            (page.camera, page.notifications),
            (SiteValue::Allowed, SiteValue::Blocked)
        );
        let quiet = SiteRead::of(8, &[]);
        assert!(quiet.kinds(SitePermission::Camera).is_empty());
        assert_eq!(quiet.onto(PageState::default()), PageState::default());
        assert_eq!(bc_site_value(SiteValue::Blocked), bc_safe::SITE_BLOCK);
    }

    #[test]
    fn find_counts_and_zoom_steps_read_like_the_engine() {
        let open = Find {
            open: true,
            text: "fare".into(),
            matches: 4,
            selected: 2,
        };
        assert_eq!(matches_of(&open), Some(Matches { at: 2, of: 4 }));
        let closed = Find {
            open: false,
            ..open
        };
        assert_eq!(matches_of(&closed), None);
        let steps = [ZoomStep::Out, ZoomStep::In, ZoomStep::Reset].map(zoom_step);
        assert_eq!(steps, [-1, 1, 0]);
    }
}
