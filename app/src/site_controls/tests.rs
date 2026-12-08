use std::cell::{Cell, RefCell};

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;

#[derive(Default)]
struct Recorder {
    calls: RefCell<Vec<String>>,
    corners: RefCell<Vec<(f32, f32, f32)>>,
    tips: RefCell<Vec<String>>,
    answer: Cell<Option<usize>>,
    looks: RefCell<Vec<crate::menu::Look>>,
    no_share_sheet: bool,
}

impl Recorder {
    fn push(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}

impl Host for Recorder {
    fn show(&self, at: Point<Pixels>, size: Size<Pixels>, corners: &[(f32, f32, f32)]) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.push(format!(
            "show {x} {y} {} {}",
            f32::from(size.width),
            f32::from(size.height)
        ));
        self.corners.replace(corners.to_vec());
    }
    fn set_height(&self, height: f32, corners: &[(f32, f32, f32)]) {
        self.push(format!("height {height}"));
        self.corners.replace(corners.to_vec());
    }
    fn drew(&self, _: f32, _: f32, _: Point<Pixels>) {}
    fn release(&self) {
        self.push("release".into());
    }
    fn hide(&self) {
        self.push("hide".into());
    }
    fn read(&self, tab: u64) {
        self.push(format!("read {tab}"));
    }
    fn stop_reading(&self) {
        self.push("stop".into());
    }
    fn set_permission(&self, tab: u64, kind: i32, value: Value) {
        self.push(format!("set {tab} {kind} {value:?}"));
    }
    fn reset_permissions(&self, tab: u64) {
        self.push(format!("reset {tab}"));
    }
    fn remove_device(&self, tab: u64, index: usize) {
        self.push(format!("remove device {tab} {index}"));
    }
    fn set_system_engine(&self, tab: u64, on: bool) {
        self.push(format!("system engine {tab} {on}"));
    }
    fn allow_saving(&self, tab: u64, login: &Login) {
        self.push(format!("allow saving {tab} {}", login.site));
    }
    fn set_ad_blocking(&self, tab: u64, on: bool) {
        self.push(format!("ad blocking {tab} {on}"));
    }
    fn set_developer_mode(&self, tab: u64, on: bool) {
        self.push(format!("developer mode {tab} {on}"));
    }
    fn set_boost(&self, tab: u64, on: bool) {
        self.push(format!("boost {tab} {on}"));
    }
    fn turn_on_arrangement(&self, tab: u64) {
        self.push(format!("turn on arrangement {tab}"));
    }
    fn set_recent(&self, tab: u64, on: bool, _: &mut App) {
        self.push(format!("recent {tab} {on}"));
    }
    fn run(&self, run: Run, tab: u64, _: &mut App) {
        let run = match run {
            Run::Command(command) => format!("{command:?}"),
            Run::Share(frame) => {
                let (x, y) = (f32::from(frame.origin.x), f32::from(frame.origin.y));
                let (width, height) = (f32::from(frame.size.width), f32::from(frame.size.height));
                format!("share {x} {y} {width} {height}")
            }
            Run::SiteSettings => "site settings".into(),
            Run::Extension(id, tile) => {
                let (x, y) = (f32::from(tile.origin.x), f32::from(tile.origin.y));
                let (width, height) = (f32::from(tile.size.width), f32::from(tile.size.height));
                format!("extension {id} {x} {y} {width} {height}")
            }
            Run::Certificate => "certificate".into(),
            Run::RemoveLogin(login) => format!("remove login {} {}", login.site, login.username),
            Run::Passwords => "passwords".into(),
            Run::ExtensionItem(id, item) => format!("extension {id} {item:?}"),
            Run::OpenInProfile(profile) => format!("open in profile {profile}"),
            Run::NewSpaceInProfile(profile) => format!("new space in profile {profile}"),
            Run::Sensitive(on) => format!("sensitive {on}"),
        };
        self.push(format!("run {run} {tab}"));
    }
    fn menu(
        &self,
        items: Vec<MenuEntry>,
        _: Point<Pixels>,
        look: crate::menu::Look,
        chosen: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    ) {
        self.looks.borrow_mut().push(look);
        let items: Vec<String> = (items.iter())
            .map(|item| format!("{}{}", item.title, if item.checked { "*" } else { "" }))
            .collect();
        self.push(format!("menu {}", items.join(", ")));
        let answer = self.answer.get();
        cx.defer(move |cx| chosen(answer, cx));
    }
    fn tooltip(&self, tip: Option<(SharedString, tooltip::Anchor)>, _: &mut App) {
        self.tips.borrow_mut().push(match tip {
            Some((text, anchor)) => format!("{text} at {} {}", anchor.x, anchor.bottom),
            None => "none".into(),
        });
    }
    fn has_share_sheet(&self) -> bool {
        !self.no_share_sheet
    }
}

const TAB: u64 = 7;
const WINDOWS: i32 = 36;

fn permission(kind: i32, name: &'static str, value: Value, choices: &[Value]) -> Permission {
    let state = if value == Value::Allow {
        "Allowed"
    } else {
        "Ask"
    };
    Permission {
        kind,
        key: "".into(),
        name: name.into(),
        value,
        state: state.into(),
        choices: choices.to_vec(),
        embargoed: false,
    }
}

fn site() -> Site {
    Site {
        site: "example.com".into(),
        connection: Connection::Secure,
        connection_summary: "Connection is secure".into(),
        certificate: true,
        permissions: vec![
            permission(5, "Location", Value::Ask, &Value::ALL),
            permission(WINDOWS, "Window management", Value::Allow, &Value::ALL),
            permission(2, "JavaScript", Value::Allow, &[]),
        ],
        reset: Some("Reset permissions".into()),
        system_engine: None,
        ad_blocking: None,
        ad_blocked: SharedString::default(),
        developer_mode: None,
        logins: vec![],
        devices: Vec::new(),
        boostable: false,
        boost: None,
        arrangement_misfits: None,
        arrangement_off: None,
        recent: None,
        sensitive: None,
    }
}

fn login(username: &str, never: bool) -> Login {
    Login {
        site: "example.com".into(),
        username: username.to_string().into(),
        never,
        key: "https://example.com/".into(),
    }
}

fn extension() -> Extension {
    Extension {
        id: "abc".into(),
        title: "Notes".into(),
        icon: None,
        enabled: true,
        pinned: false,
        options: true,
        removable: true,
    }
}

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

fn under_button() -> Place {
    Place::Button {
        field: bounds(8., 46., 212., 36.),
        button: bounds(191., 49., 30., 30.),
    }
}

fn window() -> Size<Pixels> {
    size(px(1200.), px(800.))
}

struct Panel {
    cx: VisualTestContext,
    host: Rc<Recorder>,
    profiles: Option<Profiles>,
}

impl Panel {
    fn new(cx: &mut TestAppContext, site: Site) -> Self {
        Panel::at(cx, under_button(), window(), site)
    }

    fn at(cx: &mut TestAppContext, place: Place, window: Size<Pixels>, site: Site) -> Self {
        Panel::on(Recorder::default(), cx, place, window, site)
    }

    fn on(
        host: Recorder,
        cx: &mut TestAppContext,
        place: Place,
        window: Size<Pixels>,
        site: Site,
    ) -> Self {
        Panel::profiled(host, cx, place, window, site, None)
    }

    fn profiled(
        host: Recorder,
        cx: &mut TestAppContext,
        place: Place,
        window: Size<Pixels>,
        site: Site,
        profiles: Option<Profiles>,
    ) -> Self {
        let host = Rc::new(host);
        let panel = cx.update(|cx| open(host.clone(), cx));
        let panel = panel.expect("no window for the Site Controls");
        let cx = VisualTestContext::from_window(panel.into(), cx);
        cx.simulate_resize(size(px(WIDTH), px(500.)));
        let mut panel = Panel { cx, host, profiles };
        panel.show(place, window);
        assert_eq!(panel.calls(), [format!("read {TAB}")]);
        panel.changed(site);
        panel
    }

    fn show(&mut self, place: Place, window: Size<Pixels>) {
        let profiles = self.profiles.clone();
        self.cx
            .cx
            .update(|cx| show(TAB, place, window, None, vec![extension()], profiles, cx));
        self.cx.run_until_parked();
    }

    fn changed(&mut self, site: Site) {
        self.cx.cx.update(|cx| changed(TAB, site, cx));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, (x, y): (f32, f32)) {
        self.cx
            .simulate_click(point(px(x), px(y)), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn right_click(&mut self, (x, y): (f32, f32)) {
        let position = point(px(x), px(y));
        self.cx
            .simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn hover(&mut self, (x, y): (f32, f32)) {
        self.cx
            .simulate_mouse_move(point(px(x), px(y)), None, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn placed(&mut self, part: &str) -> (f32, f32) {
        let places = self.cx.cx.update(|cx| {
            let window = cx.global::<SiteControlsWindow>().0;
            window.update(cx, |panel, _, _| panel.places()).unwrap()
        });
        let place = (places.iter())
            .find_map(|each| each.strip_prefix(&format!("{part} at ")))
            .unwrap_or_else(|| panic!("no place for {part} in {places:?}"));
        let (x, y) = place.split_once(' ').unwrap();
        (
            x.parse::<f32>().unwrap() - 88.,
            y.parse::<f32>().unwrap() - 78.5,
        )
    }

    fn calls(&mut self) -> Vec<String> {
        self.cx
            .executor()
            .advance_clock(Duration::from_secs_f32(SMALL));
        self.cx.run_until_parked();
        self.host.calls.take()
    }

    fn ran(&mut self, run: &str) -> Vec<String> {
        let calls = self.calls();
        assert_eq!(
            calls,
            ["release", "stop", &format!("run {run} {TAB}"), "hide"]
        );
        calls
    }
}

const SHARE: (f32, f32) = (34., 84.5);
const CAPTURE: (f32, f32) = (90., 84.5);
const CAPTURE_FULL_PAGE: (f32, f32) = (146., 84.5);
const MORE: (f32, f32) = (212., 40.5);
const EXTENSION: (f32, f32) = (34., 274.5);
const ADD: (f32, f32) = (90., 274.5);
const RESET_ROW: (f32, f32) = (118., 322.5);
const SITE_LABEL: (f32, f32) = (40., 121.5);
fn line(index: usize) -> (f32, f32) {
    (118., 134.5 + index as f32 * ROW + ROW / 2.)
}

#[gpui::test]
fn it_hangs_from_its_button_once_the_site_is_read(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    assert_eq!(panel.calls(), ["show 88 78.5 236 346.5"]);
    let corners = panel.host.corners.take();
    assert_eq!(corners.first(), Some(&(118., 0., BEAK_TIP_RADIUS)));
    assert_eq!(corners.len(), 7);
}

#[gpui::test]
fn it_keeps_inside_the_window(cx: &mut TestAppContext) {
    let field = bounds(8., 46., 284., 36.);
    let place = Place::Button {
        field,
        button: bounds(265., 49., 30., 30.),
    };
    let mut panel = Panel::at(cx, place, size(px(300.), px(800.)), site());
    assert_eq!(panel.calls(), ["show 56 78.5 236 346.5"]);
    assert_eq!(
        panel.host.corners.take()[0].0,
        WIDTH - (RADIUS + BEAK + BEAK_FOOT_RADIUS)
    );
}

#[gpui::test]
fn in_the_corner_it_has_no_beak(cx: &mut TestAppContext) {
    let place = Place::Corner(point(px(18.), px(8.)));
    let mut panel = Panel::at(cx, place, window(), site());
    assert_eq!(panel.calls(), ["show 18 8 236 334"]);
    assert_eq!(panel.host.corners.take().len(), 4);
}

#[gpui::test]
fn the_header_the_tiles_the_site_then_the_extensions(_: &mut TestAppContext) {
    let two = Site {
        permissions: site().permissions[..2].to_vec(),
        reset: None,
        ..site()
    };
    let at = layout(&two, 0, false);
    let found = (at.header, at.tiles, at.site_label, at.rows);
    assert_eq!(found, (10., 56., Some(102.), 122.));
    let found = (at.extensions_label, at.extensions, at.foot, at.height);
    assert_eq!(found, (196., 216., None, 258.));
    let at = layout(&site(), 0, false);
    assert_eq!((at.foot, at.height), (Some(290.), 334.));
}

#[gpui::test]
fn escape_closes_it(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.keys("escape");
    assert_eq!(panel.host.calls.borrow().as_slice(), ["release", "stop"]);
    assert_eq!(panel.calls(), ["release", "stop", "hide"]);
}

#[gpui::test]
fn a_click_outside_closes_it(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.cx.cx.update(|cx| dismissed(cx));
    assert_eq!(panel.calls(), ["release", "stop", "hide"]);
}

#[gpui::test]
fn its_button_toggles_it(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.show(under_button(), window());
    assert_eq!(panel.calls(), ["release", "stop", "hide"]);
    panel.show(under_button(), window());
    panel.changed(site());
    assert_eq!(
        panel.calls(),
        [format!("read {TAB}"), "show 88 78.5 236 346.5".into()]
    );
}

#[gpui::test]
fn share_hangs_its_menu_from_its_tile(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.click(SHARE);
    panel.ran("share 98 147 48 32");
}

#[gpui::test]
fn share_is_left_out_where_the_system_cant_share(cx: &mut TestAppContext) {
    let host = Recorder {
        no_share_sheet: true,
        ..Recorder::default()
    };
    let mut panel = Panel::on(host, cx, under_button(), window(), site());
    panel.calls();
    for x in [43., 118., 192.] {
        panel.hover((x, 84.5));
    }
    assert_eq!(
        panel.host.tips.take(),
        [
            "Capture a Portion of This Page at 131.5 179",
            "Capture Full Page at 206 179",
            "none"
        ]
    );
    panel.click((118., 84.5));
    panel.ran("CaptureFullPage");
}

#[gpui::test]
fn the_capture_tile_closes_the_panel_and_starts_a_capture(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.click(CAPTURE);
    panel.ran("CapturePortion");
}

#[gpui::test]
fn the_full_page_tile_closes_the_panel_and_captures_the_page(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.click(CAPTURE_FULL_PAGE);
    panel.ran("CaptureFullPage");
}

#[gpui::test]
fn a_tile_names_itself_in_a_tooltip(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.hover(SHARE);
    panel.hover(EXTENSION);
    panel.hover((120., 60.));
    let tips = panel.host.tips.take();
    assert_eq!(tips, ["Share at 122 179", "Notes at 122 369", "none"]);
}

#[gpui::test]
fn an_extension_runs_as_its_toolbar_button(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.click(EXTENSION);
    panel.ran("extension abc 98 337 48 32");
}

#[gpui::test]
fn a_right_click_on_a_tile_gives_its_menu(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    let each = |id: &str, pinned: bool| Extension {
        id: id.to_string().into(),
        pinned,
        ..extension()
    };
    let blocker = Extension {
        options: false,
        removable: false,
        ..each("def", false)
    };
    panel
        .cx
        .cx
        .update(|cx| set_extensions(TAB, vec![each("abc", true), blocker], cx));
    panel.cx.run_until_parked();
    panel.calls();
    panel.host.answer.set(Some(2));
    panel.right_click(EXTENSION);
    assert_eq!(
        panel.calls(),
        [
            "menu Move to Top, , Unpin, Options, Remove, Manage Extension",
            "run extension abc Unpin 7"
        ]
    );
    panel.host.answer.set(Some(0));
    panel.right_click(ADD);
    assert_eq!(
        panel.calls(),
        [
            "menu Move to Top, , Pin, Manage Extension",
            "run extension def MoveToTop 7"
        ]
    );
}

#[gpui::test]
fn a_tiles_remove_closes_the_panel_to_ask(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.host.answer.set(Some(4));
    panel.right_click(EXTENSION);
    let calls = panel.calls();
    assert_eq!(
        calls[0],
        "menu Move to Top, , Pin, Options, Remove, Manage Extension"
    );
    assert_eq!(
        calls[1..],
        ["release", "stop", "run extension abc Remove 7", "hide"]
    );
}

#[gpui::test]
fn the_grid_takes_the_extensions_the_core_reports_once_open(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    let shown = panel
        .calls()
        .into_iter()
        .find(|call| call.starts_with("show "))
        .unwrap();
    let height: f32 = shown.rsplit(' ').next().unwrap().parse().unwrap();
    let each = |id: &str| Extension {
        id: id.to_string().into(),
        ..extension()
    };
    let four = vec![each("abc"), each("def"), each("ghi"), each("jkl")];
    panel.cx.cx.update(|cx| set_extensions(TAB, four, cx));
    panel.cx.run_until_parked();
    assert_eq!(
        panel.calls(),
        [format!("height {}", height + TILE_HEIGHT + GAP)]
    );
    panel.click(ADD);
    panel.ran("extension def 154 337 48 32");
}

#[gpui::test]
fn each_extensions_tile_is_where_its_place_says(cx: &mut TestAppContext) {
    let ids = ["abc", "def", "ghi", "jkl", "mno"];
    let five = || {
        (ids.iter())
            .map(|id| Extension {
                id: id.to_string().into(),
                ..extension()
            })
            .collect()
    };
    let mut panel = Panel::new(cx, site());
    panel.cx.cx.update(|cx| set_extensions(TAB, five(), cx));
    panel.cx.run_until_parked();
    panel.calls();
    let share = panel.placed("tile share");
    let at: Vec<_> = (ids.iter())
        .map(|id| panel.placed(&format!("extension {id}")))
        .collect();
    assert!(
        at.iter().all(|&(_, y)| y > share.1),
        "{at:?} under {share:?}"
    );
    assert!(
        at[0].0 < at[1].0 && at[1].0 < at[2].0 && at[2].0 < at[3].0,
        "{at:?}"
    );
    assert!(at[4].0 == at[0].0 && at[4].1 > at[3].1, "{at:?}");
    for (id, place) in ids.into_iter().zip(at) {
        panel.click(place);
        let calls = panel.calls();
        let prefix = format!("run extension {id} ");
        assert!(
            calls.iter().any(|call| call.starts_with(&prefix)),
            "a click at {place:?} ran {calls:?}, not {id}"
        );
        panel.show(under_button(), window());
        panel.changed(site());
        panel.cx.cx.update(|cx| set_extensions(TAB, five(), cx));
        panel.cx.run_until_parked();
        panel.calls();
    }
}

#[gpui::test]
fn the_grid_takes_only_its_tabs_extensions(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    let other = Extension {
        id: "def".into(),
        ..extension()
    };
    panel
        .cx
        .cx
        .update(|cx| set_extensions(TAB + 1, vec![other.clone(), other], cx));
    panel.cx.run_until_parked();
    assert_eq!(panel.calls(), Vec::<String>::new());
    panel.click(ADD);
    panel.ran("ManageExtensions");
}

#[gpui::test]
fn the_add_tile_opens_the_extensions_page(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.click(ADD);
    panel.ran("ManageExtensions");
}

#[gpui::test]
fn a_value_chosen_sets_the_permission(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.host.answer.set(Some(1));
    panel.click(line(1));
    let set = format!("set {TAB} {WINDOWS} Block");
    assert_eq!(panel.calls(), ["menu Allow*, Block, Ask", &set]);
    panel.host.answer.set(Some(0));
    panel.click(line(1));
    panel.host.answer.set(None);
    panel.click(line(1));
    assert_eq!(
        panel.calls(),
        ["menu Allow*, Block, Ask", "menu Allow*, Block, Ask"]
    );
}

#[gpui::test]
fn a_values_menu_takes_the_panels_tone(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.host.answer.set(None);
    for tone in [palette::Tone::Light, palette::Tone::Dark] {
        let shown = Palette::of(None, tone);
        panel.cx.cx.update(|cx| palette::set_current(shown, cx));
        panel.click(line(1));
        let look = panel.host.looks.borrow_mut().pop();
        assert_eq!(look, Some(crate::menu::Look::of(&shown)), "{tone:?}");
    }
}

#[gpui::test]
fn escape_in_a_values_menu_closes_the_menu_and_the_next_the_panel(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.host.answer.set(None);
    panel.click(line(1));
    assert_eq!(
        panel.calls(),
        ["menu Allow*, Block, Ask"],
        "the panel closed with its menu"
    );
    panel.keys("escape");
    assert_eq!(panel.calls(), ["release", "stop", "hide"]);
}

fn device(name: &str, removable: bool) -> Device {
    Device {
        name: name.to_owned().into(),
        kind: "Serial port".into(),
        glyph: DeviceKind::Serial,
        removable,
    }
}

#[gpui::test]
fn a_devices_remove_takes_it_away(cx: &mut TestAppContext) {
    let mut site = site();
    site.devices = vec![device("Arduino Uno", true)];
    let mut panel = Panel::new(cx, site);
    panel.calls();
    panel.host.answer.set(None);
    panel.click(line(3));
    assert_eq!(panel.calls(), ["menu Remove"]);
    panel.host.answer.set(Some(0));
    panel.click(line(3));
    assert_eq!(
        panel.calls(),
        ["menu Remove", &format!("remove device {TAB} 0")]
    );
}

#[gpui::test]
fn a_policys_device_stays(cx: &mut TestAppContext) {
    let mut site = site();
    site.devices = vec![device("Arduino Uno", false), device("Pico", true)];
    let mut panel = Panel::new(cx, site);
    panel.calls();
    panel.host.answer.set(Some(0));
    panel.click(line(3));
    assert_eq!(panel.calls(), Vec::<String>::new());
    panel.click(line(4));
    assert_eq!(
        panel.calls(),
        ["menu Remove", &format!("remove device {TAB} 1")]
    );
}

#[gpui::test]
fn the_engine_switch_turns_safaris_engine_off(cx: &mut TestAppContext) {
    let mut panel = Panel::new(
        cx,
        Site {
            system_engine: Some(true),
            ..site()
        },
    );
    panel.calls();
    panel.host.answer.set(Some(0));
    panel.click(line(0));
    assert_eq!(panel.calls(), ["menu On*, Off"]);
    panel.host.answer.set(Some(1));
    panel.click(line(0));
    assert_eq!(
        panel.calls(),
        ["menu On*, Off", &format!("system engine {TAB} false")]
    );
    panel.host.answer.set(Some(1));
    panel.click(line(2));
    assert_eq!(
        panel.calls(),
        [
            "menu Allow*, Block, Ask",
            &format!("set {TAB} {WINDOWS} Block")
        ]
    );
}

#[gpui::test]
fn the_engine_switch_offers_safaris_engine(cx: &mut TestAppContext) {
    let mut panel = Panel::new(
        cx,
        Site {
            system_engine: Some(false),
            ..site()
        },
    );
    panel.calls();
    panel.host.answer.set(Some(1));
    panel.click(line(0));
    assert_eq!(panel.calls(), ["menu On, Off*"]);
    panel.host.answer.set(Some(0));
    panel.click(line(0));
    assert_eq!(
        panel.calls(),
        ["menu On, Off*", &format!("system engine {TAB} true")]
    );
    panel.changed(Site {
        system_engine: Some(true),
        ..site()
    });
    panel.calls();
    panel.host.answer.set(None);
    panel.click(line(0));
    assert_eq!(panel.calls(), ["menu On*, Off"]);
}

#[gpui::test]
fn after_off_the_engine_switch_offers_on(cx: &mut TestAppContext) {
    let mut panel = Panel::new(
        cx,
        Site {
            system_engine: Some(true),
            ..site()
        },
    );
    panel.calls();
    panel.host.answer.set(Some(1));
    panel.click(line(0));
    assert_eq!(
        panel.calls(),
        ["menu On*, Off", &format!("system engine {TAB} false")]
    );
    panel.changed(Site {
        system_engine: Some(false),
        ..site()
    });
    panel.calls();
    panel.host.answer.set(Some(0));
    panel.click(line(0));
    assert_eq!(
        panel.calls(),
        ["menu On, Off*", &format!("system engine {TAB} true")]
    );
}

#[gpui::test]
fn without_the_offer_there_is_no_engine_switch(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.host.answer.set(None);
    panel.click(line(0));
    assert_eq!(panel.calls(), ["menu Allow, Block, Ask*"]);
}

#[gpui::test]
fn the_passwords_line_removes_a_login_or_takes_back_never(cx: &mut TestAppContext) {
    let logins = vec![login("me", false), login("", true)];
    let mut panel = Panel::new(
        cx,
        Site {
            system_engine: Some(true),
            logins,
            ..site()
        },
    );
    panel.calls();
    let menu = "menu Remove “me”…, Offer to Save Passwords, , All Passwords…";
    panel.host.answer.set(Some(1));
    panel.click(line(4));
    assert_eq!(
        panel.calls(),
        [menu, &format!("allow saving {TAB} example.com")]
    );
    panel.host.answer.set(Some(0));
    panel.click(line(4));
    let remove = format!("run remove login example.com me {TAB}");
    assert_eq!(panel.calls(), [menu, "release", "stop", &remove, "hide"]);
    panel.show(under_button(), window());
    panel.changed(Site {
        logins: vec![login("me", false)],
        devices: Vec::new(),
        ..site()
    });
    panel.calls();
    panel.host.answer.set(Some(2));
    panel.click(line(3));
    let menu = "menu Remove “me”…, , All Passwords…";
    assert_eq!(
        panel.calls(),
        [
            menu,
            "release",
            "stop",
            &format!("run passwords {TAB}"),
            "hide"
        ]
    );
}

#[gpui::test]
fn the_passwords_line_shows_only_for_a_site_with_logins(cx: &mut TestAppContext) {
    let plain = Panel::new(cx, site()).calls();
    let mut panel = Panel::new(
        cx,
        Site {
            logins: vec![login("me", false)],
            devices: Vec::new(),
            ..site()
        },
    );
    let with = panel.calls();
    let height =
        |calls: &[String]| -> f32 { calls[0].rsplit(' ').next().unwrap().parse().unwrap() };
    assert_eq!(height(&with) - height(&plain), ROW);
    panel.host.answer.set(Some(1));
    panel.click(line(1));
    assert_eq!(
        panel.calls(),
        [
            "menu Allow*, Block, Ask",
            &format!("set {TAB} {WINDOWS} Block")
        ]
    );
}

#[gpui::test]
fn ad_blocking_the_switches_the_permissions_then_passwords(cx: &mut TestAppContext) {
    let logins = vec![login("me", false)];
    let site = Site {
        system_engine: Some(true),
        ad_blocking: Some(true),
        logins,
        ..site()
    };
    let mut panel = Panel::new(cx, site);
    assert_eq!(panel.calls(), ["show 88 78.5 236 436.5"]);
    panel.host.answer.set(None);
    panel.click(line(0));
    assert_eq!(panel.calls(), [format!("ad blocking {TAB} false")]);
    panel.click(line(1));
    assert_eq!(panel.calls(), ["menu On*, Off"]);
    panel.click(line(2));
    assert_eq!(panel.calls(), ["menu Allow, Block, Ask*"]);
    panel.click(line(3));
    assert_eq!(panel.calls(), ["menu Allow*, Block, Ask"]);
    panel.click(line(5));
    assert_eq!(panel.calls(), ["menu Remove “me”…, , All Passwords…"]);
}

#[gpui::test]
fn each_switch_is_a_row_of_the_sites_plate(cx: &mut TestAppContext) {
    let site = Site {
        developer_mode: Some(true),
        system_engine: Some(false),
        boostable: true,
        boost: Some(false),
        ..site()
    };
    let mut panel = Panel::new(cx, site);
    panel.calls();
    panel.click(line(0));
    assert_eq!(panel.calls(), [format!("developer mode {TAB} false")]);
    panel.host.answer.set(None);
    panel.click(line(1));
    assert_eq!(panel.calls(), ["menu On, Off*"]);
    panel.click((40., line(2).1));
    assert_eq!(panel.calls(), [format!("boost {TAB} true")]);
}

#[gpui::test]
fn the_recent_switch_turns_the_sites_cards_rows_off_and_on(cx: &mut TestAppContext) {
    let mut panel = Panel::new(
        cx,
        Site {
            recent: Some(true),
            ..site()
        },
    );
    panel.calls();
    panel.click(line(0));
    assert_eq!(panel.calls(), [format!("recent {TAB} false")]);
    panel.click(line(0));
    assert_eq!(panel.calls(), [format!("recent {TAB} true")]);
}

#[gpui::test]
fn a_managed_value_has_no_menu(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.host.answer.set(Some(1));
    panel.click(line(2));
    assert!(panel.calls().is_empty());
}

#[gpui::test]
fn reset_sets_the_permissions_back(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.click(RESET_ROW);
    assert_eq!(panel.calls(), [format!("reset {TAB}")]);
}

#[gpui::test]
fn the_more_menu_runs_what_it_lists(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    let menu = "menu Clear Cache, Clear Cookies, , Manage Extensions…, Add Extension…, , \
                All Site Settings…";
    for (index, run) in [
        (0, "ClearCacheAndRefresh"),
        (1, "ClearCookiesAndRefresh"),
        (3, "ManageExtensions"),
        (4, "ManageExtensions"),
        (6, "site settings"),
    ] {
        panel.host.answer.set(Some(index));
        panel.click(MORE);
        assert_eq!(
            panel.calls(),
            [menu, "release", "stop", &format!("run {run} {TAB}"), "hide"]
        );
        panel.show(under_button(), window());
        panel.changed(site());
        panel.calls();
    }
    panel.host.answer.set(None);
    panel.click(MORE);
    assert_eq!(panel.calls(), [menu]);
}

fn profiles() -> Profiles {
    Profiles {
        name: "Personal".into(),
        others: vec![(2, "Work".into(), true), (3, "Side".into(), false)],
    }
}

fn profiled(cx: &mut TestAppContext, site: Site) -> Panel {
    let host = Recorder::default();
    let mut panel = Panel::profiled(host, cx, under_button(), window(), site, Some(profiles()));
    panel.calls();
    panel
}

#[gpui::test]
fn the_profile_chip_opens_the_page_in_another_profile(cx: &mut TestAppContext) {
    let mut panel = profiled(cx, site());
    panel.host.answer.set(Some(0));
    let chip = panel.chip();
    panel.click(chip);
    let calls = panel.calls();
    assert_eq!(calls[0], "menu Open in Work, New Space in Side…");
    assert_eq!(
        calls[1..],
        [
            "release",
            "stop",
            &format!("run open in profile 2 {TAB}"),
            "hide"
        ]
    );
    let mut panel = profiled(cx, site());
    panel.host.answer.set(Some(1));
    let chip = panel.chip();
    panel.click(chip);
    let calls = panel.calls();
    assert_eq!(
        calls[1..],
        [
            "release",
            "stop",
            &format!("run new space in profile 3 {TAB}"),
            "hide"
        ]
    );
}

#[gpui::test]
fn the_chips_name_gives_way_to_the_sites(cx: &mut TestAppContext) {
    let tip = |panel: &mut Panel| {
        let chip = panel.chip();
        panel.hover(chip);
        let tips = panel.host.tips.take();
        tips.into_iter().find(|tip| !tip.starts_with("none"))
    };
    let short = Site {
        site: "a.io".into(),
        ..site()
    };
    let mut panel = profiled(cx, short);
    let (chip, shown) = panel.head().chip.expect("a chip with two profiles");
    assert!(shown > 0., "the name shows beside a short site");
    assert!(chip.right() <= panel.head().more.left());
    let cut = panel.head().chip_cut;
    assert_eq!(
        tip(&mut panel).is_some(),
        cut,
        "a tooltip only for a cut name"
    );
    let mut panel = profiled(cx, site());
    assert_eq!(panel.head().chip.map(|(_, shown)| shown), Some(0.));
    assert!(tip(&mut panel).is_some_and(|tip| tip.starts_with("Personal at ")));
    let head = panel.head();
    let (chip, _) = head.chip.unwrap();
    assert!(f32::from(head.text.x) + head.room <= f32::from(chip.left()));
}

#[gpui::test]
fn the_keyboard_reaches_the_profile_chip_before_more(cx: &mut TestAppContext) {
    let mut panel = profiled(cx, site());
    panel.keys("tab tab");
    assert_eq!(panel.keyed().0, Some(Stop::Profile));
    panel.host.tips.take();
    panel.keys("space");
    assert_eq!(panel.calls()[0], "menu Open in Work, New Space in Side…");
}

#[gpui::test]
fn with_one_profile_there_is_no_chip(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    assert_eq!(panel.head().chip, None);
}

#[gpui::test]
fn the_lock_shows_the_certificate(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    assert_eq!(connection_words(&site()), Some("Secure"));
    let lock = panel.placed("lock");
    panel.click(lock);
    panel.ran("certificate");
}

#[gpui::test]
fn without_a_certificate_the_lock_does_nothing(cx: &mut TestAppContext) {
    let plain = Site {
        connection: Connection::NotSecure,
        certificate: false,
        ..site()
    };
    let mut panel = Panel::new(cx, plain.clone());
    panel.calls();
    let head = panel.head().lock.expect("the connection's words");
    panel.click((f32::from(head.center().x), f32::from(head.center().y)));
    assert!(panel.calls().is_empty());
    assert_eq!(connection_words(&plain), Some("Not secure"));
    let own = Site {
        site: "ilo".into(),
        connection: Connection::Internal,
        certificate: false,
        ..site()
    };
    panel.changed(own);
    panel.calls();
    assert_eq!(panel.head().lock, None);
    assert!(
        !panel
            .places()
            .iter()
            .any(|place| place.starts_with("lock "))
    );
}

#[gpui::test]
fn a_change_resizes_it(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.changed(Site {
        reset: None,
        ..site()
    });
    assert_eq!(panel.calls(), ["height 300.5"]);
    assert_eq!(panel.host.corners.take()[3], (WIDTH, 300.5, RADIUS));
    assert!(!panel.places().iter().any(|place| place.contains("Reset")));
    panel.cx.cx.update(|cx| changed(TAB + 1, site(), cx));
    assert!(panel.calls().is_empty());
}

#[gpui::test]
fn without_lines_there_is_no_site_heading(cx: &mut TestAppContext) {
    let bare = Site {
        permissions: Vec::new(),
        reset: None,
        ..site()
    };
    let mut panel = Panel::new(cx, bare);
    assert_eq!(panel.calls(), ["show 88 78.5 236 176.5"]);
}

#[gpui::test]
fn the_shield_turns_ad_blocking_off_and_on_for_the_site(cx: &mut TestAppContext) {
    let mut panel = Panel::new(
        cx,
        Site {
            ad_blocking: Some(true),
            ..site()
        },
    );
    assert_eq!(panel.calls(), ["show 88 78.5 236 376.5"]);
    panel.click(line(0));
    assert_eq!(panel.calls(), [format!("ad blocking {TAB} false")]);
    panel.changed(Site {
        ad_blocking: Some(false),
        ..site()
    });
    panel.click(line(0));
    assert_eq!(panel.calls(), [format!("ad blocking {TAB} true")]);
    panel.host.answer.set(Some(1));
    panel.click(line(2));
    assert_eq!(
        panel.calls(),
        [
            "menu Allow*, Block, Ask",
            &format!("set {TAB} {WINDOWS} Block")
        ]
    );
}

#[gpui::test]
fn a_click_at_each_logged_place_lands_on_its_part(cx: &mut TestAppContext) {
    let busy = Site {
        ad_blocking: Some(true),
        developer_mode: Some(true),
        ..site()
    };
    let mut panel = Panel::new(cx, busy.clone());
    panel.calls();
    let shield = panel.placed("shield");
    panel.click(shield);
    assert_eq!(panel.calls(), [format!("ad blocking {TAB} false")]);
    let switch = panel.placed("switch Developer Mode");
    panel.click(switch);
    assert_eq!(panel.calls(), [format!("developer mode {TAB} false")]);
    panel.host.answer.set(Some(1));
    let line = panel.placed("line Window management");
    panel.click(line);
    assert_eq!(
        panel.calls(),
        [
            "menu Allow*, Block, Ask",
            &format!("set {TAB} {WINDOWS} Block")
        ]
    );
    let reset = panel.placed("line Reset permissions");
    panel.click(reset);
    assert_eq!(panel.calls(), [format!("reset {TAB}")]);
    panel.host.answer.set(None);
    let more = panel.placed("more");
    panel.click(more);
    assert!(panel.calls()[0].starts_with("menu Clear Cache, "));
    let lock = panel.placed("lock");
    panel.click(lock);
    panel.ran("certificate");
    panel.show(under_button(), window());
    assert_eq!(panel.calls(), [format!("read {TAB}")]);
    panel.changed(busy);
    panel.calls();
    let share = panel.placed("tile share");
    panel.click(share);
    assert_eq!(panel.calls()[..2], ["release", "stop"]);
}

#[gpui::test]
fn developer_mode_s_switch_shows_while_it_s_on(cx: &mut TestAppContext) {
    let site = Site {
        ad_blocking: Some(true),
        developer_mode: Some(true),
        ..site()
    };
    let mut panel = Panel::new(cx, site.clone());
    assert_eq!(panel.calls(), ["show 88 78.5 236 406.5"]);
    panel.click(line(1));
    assert_eq!(panel.calls(), [format!("developer mode {TAB} false")]);
    let off = Site {
        developer_mode: Some(false),
        ..site
    };
    panel.changed(off.clone());
    assert_eq!(panel.calls(), ["height 376.5"]);
    let menu = "menu Clear Cache, Clear Cookies, Turn On Developer Mode, , Manage Extensions…, \
                Add Extension…, , All Site Settings…";
    panel.host.answer.set(Some(2));
    panel.click(MORE);
    assert_eq!(
        panel.calls(),
        [
            menu,
            "release",
            "stop",
            &format!("run ToggleDeveloperMode {TAB}"),
            "hide"
        ]
    );
}

#[gpui::test]
fn the_sensitive_mark_is_a_checkmark_in_more(cx: &mut TestAppContext) {
    let marked = Site {
        sensitive: Some(true),
        ..site()
    };
    let mut panel = Panel::new(cx, marked);
    panel.calls();
    panel.host.answer.set(Some(2));
    panel.click(MORE);
    let menu = "menu Clear Cache, Clear Cookies, Sensitive Site*, , Manage Extensions…, \
                Add Extension…, , All Site Settings…";
    assert_eq!(
        panel.calls(),
        [
            menu,
            "release",
            "stop",
            &format!("run sensitive false {TAB}"),
            "hide"
        ]
    );
    let private = more_items(&site());
    assert!(!(private.iter()).any(|(item, _)| item.title.contains("Sensitive")));
}

#[gpui::test]
fn without_a_say_there_is_no_shield(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    assert!(
        !panel
            .places()
            .iter()
            .any(|place| place.starts_with("shield "))
    );
    panel.host.answer.set(None);
    panel.click(line(0));
    assert_eq!(panel.calls(), ["menu Allow, Block, Ask*"]);
}

#[gpui::test]
fn the_log_names_each_permission_and_its_value(_: &mut TestAppContext) {
    let described = describe(&site());
    let permissions = "Location Ask, Window management Allow, JavaScript Allow";
    assert_eq!(
        described,
        format!("example.com: Connection is secure; {permissions}")
    );
    let bare = Site {
        permissions: Vec::new(),
        reset: None,
        ..site()
    };
    assert_eq!(
        describe(&bare),
        "example.com: Connection is secure; no permissions"
    );
    let blocking = Site {
        ad_blocking: Some(false),
        ..bare.clone()
    };
    assert_eq!(
        describe(&blocking),
        "example.com: Connection is secure; Ad blocking Off"
    );
    let developer = Site {
        developer_mode: Some(true),
        ..blocking
    };
    let described = "example.com: Connection is secure; Ad blocking Off, Developer Mode On";
    assert_eq!(describe(&developer), described);
}

#[gpui::test]
fn site_settings_are_for_the_pages_origin(_: &mut TestAppContext) {
    let settings = "chrome://settings/content/siteDetails?site=";
    let url = site_settings_url("https://me:secret@example.com:8443/path?q=1#top");
    assert_eq!(
        url,
        Some(format!("{settings}https%3A%2F%2Fexample.com%3A8443"))
    );
    let url = site_settings_url("http://localhost/");
    assert_eq!(url, Some(format!("{settings}http%3A%2F%2Flocalhost")));
    assert_eq!(site_settings_url("chrome://settings"), None);
    assert_eq!(site_settings_url("file:///Users/me/a.html"), None);
}

#[gpui::test]
fn each_permission_has_its_glyph(_: &mut TestAppContext) {
    assert_eq!(glyph_for("geolocation"), "icons/map-pin.svg");
    assert_eq!(glyph_for("media-stream-camera"), "icons/video.svg");
    assert_eq!(glyph_for("window-placement"), "icons/app-window.svg");
    assert_eq!(glyph_for("something-new"), "icons/settings.svg");
}

impl Panel {
    fn places(&mut self) -> Vec<String> {
        self.cx.cx.update(|cx| {
            let window = cx.global::<SiteControlsWindow>().0;
            window.update(cx, |panel, _, _| panel.places()).unwrap()
        })
    }

    fn head(&mut self) -> Head {
        self.cx.cx.update(|cx| {
            let window = cx.global::<SiteControlsWindow>().0;
            window
                .update(cx, |panel, _, _| panel.open.as_ref().map(|open| open.head))
                .unwrap()
                .expect("an open panel")
        })
    }

    fn chip(&mut self) -> (f32, f32) {
        let (chip, _) = self.head().chip.expect("a chip");
        (f32::from(chip.center().x), f32::from(chip.center().y))
    }

    fn keyed(&mut self) -> (Option<Stop>, Option<String>) {
        let keyed = self.cx.cx.update(|cx| {
            let window = cx.global::<SiteControlsWindow>().0;
            window
                .update(cx, |panel, _, _| panel.open.as_ref()?.keyed.clone())
                .ok()
                .flatten()
        });
        (keyed, self.host.tips.borrow().last().cloned())
    }
}

#[gpui::test]
fn tab_and_the_arrows_go_down_the_panel(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    assert_eq!(panel.keyed().0, None, "a ring before a key");
    panel.keys("tab");
    assert_eq!(panel.keyed().0, Some(Stop::Lock));
    panel.keys("tab");
    assert_eq!(panel.keyed().0, Some(Stop::More));
    panel.keys("tab");
    let (keyed, tip) = panel.keyed();
    assert_eq!(keyed, Some(Stop::Tile("share")));
    assert!(tip.is_some_and(|tip| tip.starts_with("Share at ")));
    panel.keys("tab tab tab");
    assert_eq!(
        panel.keyed(),
        (Some(Stop::Permission(5)), Some("none".into()))
    );
    panel.keys("tab");
    assert_eq!(panel.keyed().0, Some(Stop::Permission(WINDOWS)));
    panel.keys("tab");
    assert_eq!(
        panel.keyed(),
        (
            Some(Stop::Extension("abc".into())),
            Some("Notes at 122 369".into())
        ),
        "the ring stopped on a row a policy sets"
    );
    panel.keys("tab");
    assert_eq!(panel.keyed().0, Some(Stop::AddExtension));
    panel.keys("tab");
    assert_eq!(panel.keyed().0, Some(Stop::Reset));
    panel.keys("down");
    assert_eq!(panel.keyed().0, Some(Stop::Reset), "↓ went past the last");
    panel.keys("tab");
    assert_eq!(panel.keyed().0, Some(Stop::Lock), "Tab didn't go round");
    panel.keys("up");
    assert_eq!(panel.keyed().0, Some(Stop::Lock), "↑ went past the first");
    panel.keys("shift-tab");
    assert_eq!(panel.keyed().0, Some(Stop::Reset), "⇧Tab didn't go round");
    panel.keys("up");
    assert_eq!(panel.keyed().0, Some(Stop::AddExtension));
    assert!(panel.calls().is_empty(), "moving the ring did something");
}

#[gpui::test]
fn space_and_return_act_on_the_ringed_stop(cx: &mut TestAppContext) {
    let site = Site {
        ad_blocking: Some(true),
        developer_mode: Some(true),
        ..site()
    };
    let mut panel = Panel::new(cx, site);
    panel.calls();
    panel.host.answer.set(Some(1));
    panel.keys("tab tab tab tab tab tab");
    assert_eq!(panel.keyed().0, Some(Stop::AdBlocking));
    panel.keys("space");
    assert_eq!(panel.calls(), [format!("ad blocking {TAB} false")]);
    panel.keys("down");
    assert_eq!(panel.keyed().0, Some(Stop::DeveloperMode));
    panel.keys("enter");
    assert_eq!(panel.calls(), [format!("developer mode {TAB} false")]);
    panel.keys("down enter");
    assert_eq!(
        panel.calls(),
        [
            "menu Allow, Block, Ask*".to_owned(),
            format!("set {TAB} 5 Block")
        ]
    );
    panel.keys("down down down down space");
    assert_eq!(panel.calls(), [format!("reset {TAB}")]);
    panel.keys("tab enter");
    panel.ran("certificate");
}

#[gpui::test]
fn a_tile_runs_from_the_keyboard_and_a_click_takes_the_ring_away(cx: &mut TestAppContext) {
    let mut panel = Panel::new(cx, site());
    panel.calls();
    panel.keys("tab");
    panel.click(SITE_LABEL);
    assert_eq!(panel.keyed().0, None, "a click left the ring");
    panel.keys("tab tab tab tab space");
    panel.ran("CapturePortion");
}

#[gpui::test]
fn voiceover_reads_the_panel(cx: &mut TestAppContext) {
    use gpui::accesskit::{Action, HasPopup, Node, NodeId, Role, Toggled};
    let site = Site {
        ad_blocking: Some(true),
        boostable: true,
        boost: Some(false),
        ..site()
    };
    let mut panel = Panel::new(cx, site);
    panel.cx.simulate_a11y_activation();
    panel.cx.run_until_parked();
    let tree = panel.cx.a11y_tree().expect("GPUI built a tree");
    let find = |role: Role, label: &str| -> (NodeId, Node) {
        let found = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role && node.label() == Some(label));
        found
            .unwrap_or_else(|| panic!("no {role:?} called {label}"))
            .clone()
    };
    for tile in [
        "Share",
        "Capture a Portion of This Page",
        "Capture Full Page",
        "Add Extension",
    ] {
        find(Role::Button, tile);
    }
    let (notes, _) = find(Role::Button, "Notes");
    find(Role::Heading, "Extensions");
    find(Role::Heading, "This site");
    let (blocking, node) = find(Role::Switch, "Block ads and trackers");
    assert_eq!(node.toggled(), Some(Toggled::True));
    let (_, boost) = find(Role::Switch, "Boost");
    assert_eq!(boost.toggled(), Some(Toggled::False));
    let (location, node) = find(Role::Button, "Location, Ask");
    assert_eq!(node.has_popup(), Some(HasPopup::Menu));
    assert!(!node.is_disabled());
    let (_, javascript) = find(Role::Button, "JavaScript, Allowed");
    assert!(javascript.is_disabled());
    find(Role::Button, "Reset Permissions");
    let (_, lock) = find(Role::Button, "Secure");
    assert!(!lock.is_disabled());
    let (_, more) = find(Role::Button, "More");
    assert_eq!(more.has_popup(), Some(HasPopup::Menu));

    panel.cx.simulate_a11y_action(blocking, Action::Click);
    panel.cx.run_until_parked();
    assert!(panel.calls().contains(&format!("ad blocking {TAB} false")));
    let menu = |panel: &mut Panel| {
        let calls = panel.host.calls.take();
        calls
            .into_iter()
            .find(|call| call.starts_with("menu "))
            .unwrap_or_default()
    };
    panel.cx.simulate_a11y_action(location, Action::Click);
    panel.cx.run_until_parked();
    assert!(menu(&mut panel).contains("Allow"), "Location's menu");
    panel
        .cx
        .simulate_a11y_action(notes, Action::ShowContextMenu);
    panel.cx.run_until_parked();
    assert!(!menu(&mut panel).is_empty(), "the extension's menu");
}

#[test]
fn they_open_and_close_on_ease_out_cubic_over_110_ms() {
    use crate::motion::tests::ease_out_cubic;
    for step in 0..=12 {
        let t = step as f32 * 0.01;
        let (opening, closing) = (opened(t), closed(1., t));
        let way = ease_out_cubic(t / 0.11);
        assert!(
            (opening - way).abs() < 0.01,
            "{t} s in, opened {opening}, not {way}"
        );
        assert!(
            (closing - (1. - way)).abs() < 0.01,
            "{t} s in, still open {closing}, not {}",
            1. - way
        );
    }
    assert!((closed(0.5, 0.) - 0.5).abs() < 1e-6);
    assert!((closed(0.5, 0.055) - 0.5 * (1. - ease_out_cubic(0.5))).abs() < 0.005);
}
