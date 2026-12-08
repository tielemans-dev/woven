use std::time::Instant;
use std::{rc::Rc, sync::Arc, time::Duration};

use gpui::{
    App, Bounds, ClickEvent, Context, FocusHandle, Global, Image, KeyBinding, MouseButton,
    MouseDownEvent, PathBuilder, Pixels, Point, Radians, SharedString, Size, Task, TitlebarOptions,
    Transformation, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions,
    accesskit::{HasPopup, Role, Toggled},
    actions, canvas, div, img, point,
    prelude::*,
    px, size, svg,
};
use std::f32::consts::FRAC_PI_2;

use crate::{
    card_outline,
    dismissal::{self, By, Why},
    motion::{self, SMALL},
    palette::{self, Float, Palette},
    passwords::{self, Login},
    shell::{Command, DeviceKind, MenuEntry, scaled::scaled},
    tokens::shell::{KEYED, KEYED_RING},
    tooltip,
};

actions!(
    site_controls,
    [Close, NextStop, PreviousStop, StopDown, StopUp, Press]
);

mod look;

pub const WIDTH: f32 = 4. * TILE_WIDTH + 3. * GAP + 2. * PADDING;
use crate::elevation::Level;
use crate::tokens::shell::extensions::ACTION_DIMMED;
use crate::tokens::site_controls::{
    BEAK, BEAK_FOOT_RADIUS, BEAK_TIP_RADIUS, BELOW_FIELD, CHEVRON, CHIP_GLYPH, CHIP_INSET,
    CONNECTION_GLYPH, CONNECTION_GLYPH_GAP, CONNECTION_LINE, CONNECTION_PAD, CONNECTION_SIZE,
    EXTENSION_ICON, FAVICON, FAVICON_GAP, FAVICON_GLYPH, FAVICON_PLATE, FAVICON_RADIUS, FOOT_ABOVE,
    FOOT_BELOW, FOOT_ROW, GAP, HEADER, HEADER_INSET, HEADER_TO_TILES, ITEM_GLYPH, ITEM_GLYPH_OFF,
    ITEM_INSET, ITEM_VALUE, LABEL_ABOVE, LABEL_BELOW, LABEL_LINE, MANAGED_OPACITY, MORE, MORE_FILL,
    MORE_GLYPH, NAME_LINE, NAME_SIZE, PADDING, PLATE, PLUS_GLYPH, PROFILE_CHEVRON,
    PROFILE_CHEVRON_GAP, PROFILE_NAME_MIN, RADIUS, ROW, SECONDARY, TEXT, TILE_HEIGHT, TILE_WIDTH,
    WINDOW_MARGIN,
};
use crate::tooltip::text_width;
const RESET: &str = "icons/rotate-ccw-clock.svg";
const ENGINE: &str = "icons/compass.svg";
const ENGINE_NAME: &str = "Safari's engine";
const SHIELD: &str = "icons/shield.svg";
const AD_BLOCKING_NAME: &str = "Block ads and trackers";
const PASSWORDS: &str = "icons/key-round.svg";
const DEVELOPER_MODE: &str = "icons/square-code.svg";
const DEVELOPER_MODE_NAME: &str = "Developer Mode";
const BOOST: &str = "icons/paintbrush.svg";
const BOOST_NAME: &str = "Boost";
const RECENT: &str = "icons/git-pull-request.svg";
const RECENT_NAME: &str = "Hover Card";
const ARRANGEMENT: &str = "icons/grid-2x2.svg";
const ARRANGEMENT_NAME: &str = "Arrangement";
const PASSWORDS_NAME: &str = "Passwords";
const SITE_LABEL: &str = "This site";
const RESET_NAME: &str = "Reset Permissions";
const EXTENSIONS_LABEL: &str = "Extensions";
const EXTENSIONS_PER_ROW: usize = 4;
const FROM_SCALE: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Value {
    Allow,
    Block,
    Ask,
}

impl Value {
    pub const ALL: [Value; 3] = [Value::Allow, Value::Block, Value::Ask];

    fn label(self) -> &'static str {
        match self {
            Value::Allow => "Allow",
            Value::Block => "Block",
            Value::Ask => "Ask",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Permission {
    pub kind: i32,
    pub key: SharedString,
    pub name: SharedString,
    pub value: Value,
    pub state: SharedString,
    pub choices: Vec<Value>,
    pub embargoed: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    pub name: SharedString,
    pub kind: SharedString,
    pub glyph: DeviceKind,
    pub removable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Connection {
    Secure,
    NotSecure,
    Internal,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Site {
    pub site: SharedString,
    pub connection: Connection,
    pub connection_summary: SharedString,
    pub certificate: bool,
    pub permissions: Vec<Permission>,
    pub reset: Option<SharedString>,
    pub system_engine: Option<bool>,
    pub logins: Vec<Login>,
    pub devices: Vec<Device>,
    pub ad_blocking: Option<bool>,
    pub ad_blocked: SharedString,
    pub developer_mode: Option<bool>,
    pub boostable: bool,
    pub boost: Option<bool>,
    pub arrangement_misfits: Option<SharedString>,
    pub arrangement_off: Option<SharedString>,
    pub recent: Option<bool>,
    pub sensitive: Option<bool>,
}

#[derive(Clone)]
pub struct Extension {
    pub id: SharedString,
    pub title: SharedString,
    pub icon: Option<Arc<Image>>,
    pub enabled: bool,
    pub pinned: bool,
    pub options: bool,
    pub removable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExtensionItem {
    MoveToTop,
    Pin,
    Unpin,
    Options,
    Remove,
    Manage,
}

impl ExtensionItem {
    fn name(self) -> &'static str {
        match self {
            ExtensionItem::MoveToTop => "move-to-top",
            ExtensionItem::Pin => "pin",
            ExtensionItem::Unpin => "unpin",
            ExtensionItem::Options => "options",
            ExtensionItem::Remove => "remove",
            ExtensionItem::Manage => "manage",
        }
    }

    fn stays(self) -> bool {
        matches!(
            self,
            ExtensionItem::MoveToTop | ExtensionItem::Pin | ExtensionItem::Unpin
        )
    }
}

fn extension_items(extension: &Extension, index: usize) -> Vec<(MenuEntry, Option<ExtensionItem>)> {
    let item = |title: &'static str, run: ExtensionItem| (MenuEntry::new(title, true), Some(run));
    let mut items = vec![
        (
            MenuEntry::new("Move to Top", index > 0),
            Some(ExtensionItem::MoveToTop),
        ),
        (MenuEntry::line(), None),
        match extension.pinned {
            true => item("Unpin", ExtensionItem::Unpin),
            false => item("Pin", ExtensionItem::Pin),
        },
    ];
    if extension.options {
        items.push(item("Options", ExtensionItem::Options));
    }
    if extension.removable {
        items.push((
            MenuEntry::new("Remove", true).destructive(),
            Some(ExtensionItem::Remove),
        ));
    }
    items.push(item("Manage Extension", ExtensionItem::Manage));
    items
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Button {
        field: Bounds<Pixels>,
        button: Bounds<Pixels>,
    },
    Corner(Point<Pixels>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Run {
    Command(Command),
    Share(Bounds<Pixels>),
    SiteSettings,
    Extension(SharedString, Bounds<Pixels>),
    Certificate,
    RemoveLogin(Login),
    Passwords,
    ExtensionItem(SharedString, ExtensionItem),
    OpenInProfile(u64),
    NewSpaceInProfile(u64),
    Sensitive(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profiles {
    pub name: SharedString,
    pub others: Vec<(u64, SharedString, bool)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tile {
    pub name: &'static str,
    pub label: &'static str,
    pub glyph: &'static str,
    pub glyph_size: f32,
    pub run: TileRun,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TileRun {
    Share,
    Command(Command),
}

pub const TILES: &[Tile] = &[
    Tile {
        name: "share",
        label: "Share",
        glyph: "icons/share.svg",
        glyph_size: 19.5,
        run: TileRun::Share,
    },
    Tile {
        name: "boost",
        label: "Boost",
        glyph: "icons/paintbrush.svg",
        glyph_size: 19.5,
        run: TileRun::Command(Command::NewBoost),
    },
    Tile {
        name: "capture",
        label: "Capture a Portion of This Page",
        glyph: "icons/maximize.svg",
        glyph_size: 19.5,
        run: TileRun::Command(Command::CapturePortion),
    },
    Tile {
        name: "capture-full-page",
        label: "Capture Full Page",
        glyph: "icons/file.svg",
        glyph_size: 19.5,
        run: TileRun::Command(Command::CaptureFullPage),
    },
];

pub fn glyph_for(key: &str) -> &'static str {
    match key {
        "geolocation" => "icons/map-pin.svg",
        "notifications" => "icons/bell.svg",
        "media-stream-camera" | "camera-pan-tilt-zoom" => "icons/video.svg",
        "media-stream-mic" => "icons/mic.svg",
        "javascript" => "icons/code.svg",
        "javascript-jit" | "javascript-optimizer" => "icons/zap.svg",
        "popups" => "icons/external-link.svg",
        "images" => "icons/image.svg",
        "cookies" | "storage-access" => "icons/cookie.svg",
        "automatic-downloads" => "icons/download.svg",
        "sound" => "icons/volume-2.svg",
        "clipboard" => "icons/clipboard.svg",
        "sensors" => "icons/activity.svg",
        "midi-sysex" => "icons/piano.svg",
        "usb-guard" => "icons/usb.svg",
        "serial-guard" => "icons/cable.svg",
        "hid-guard" => "icons/gamepad-2.svg",
        "bluetooth-guard" | "bluetooth-scanning" => "icons/bluetooth.svg",
        "nfc-devices" => "icons/nfc.svg",
        "window-placement" => "icons/app-window.svg",
        "local-fonts" => "icons/type.svg",
        "hand-tracking" => "icons/hand.svg",
        "ar" | "vr" => "icons/glasses.svg",
        "auto-picture-in-picture" => "icons/picture-in-picture-2.svg",
        "automatic-fullscreen" => "icons/maximize.svg",
        "keyboard-lock" => "icons/keyboard.svg",
        "pointer-lock" => "icons/mouse-pointer-2.svg",
        "payment-handler" => "icons/credit-card.svg",
        "web-printing" => "icons/printer.svg",
        "speaker-selection" => "icons/speaker.svg",
        "local-network-access" | "local-network" | "loopback-network" | "direct-sockets" => {
            "icons/network.svg"
        }
        "subresource-filter" => "icons/megaphone.svg",
        "file-system-write-guard" => "icons/file.svg",
        "durable-storage" => "icons/database.svg",
        "idle-detection" => "icons/clock.svg",
        _ => "icons/settings.svg",
    }
}

pub fn site_settings_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host.is_empty() {
        return None;
    }
    let origin = format!("{}://{host}", scheme.to_ascii_lowercase());
    let site: String = (origin.bytes())
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect();
    Some(format!("chrome://settings/content/siteDetails?site={site}"))
}

pub trait Host {
    fn show(&self, at: Point<Pixels>, size: Size<Pixels>, corners: &[(f32, f32, f32)]);
    fn set_height(&self, height: f32, corners: &[(f32, f32, f32)]);
    fn drew(&self, scale: f32, opacity: f32, origin: Point<Pixels>);
    fn release(&self);
    fn hide(&self);
    fn read(&self, tab: u64);
    fn stop_reading(&self);
    fn set_permission(&self, tab: u64, kind: i32, value: Value);
    fn reset_permissions(&self, tab: u64);
    fn remove_device(&self, tab: u64, index: usize);
    fn set_system_engine(&self, tab: u64, on: bool);
    fn allow_saving(&self, tab: u64, login: &Login);
    fn set_ad_blocking(&self, tab: u64, on: bool);
    fn set_developer_mode(&self, tab: u64, on: bool);
    fn set_boost(&self, tab: u64, on: bool);
    fn turn_on_arrangement(&self, tab: u64);
    fn set_recent(&self, tab: u64, on: bool, cx: &mut App);
    fn run(&self, run: Run, tab: u64, cx: &mut App);
    fn menu(
        &self,
        items: Vec<MenuEntry>,
        position: Point<Pixels>,
        look: crate::menu::Look,
        chosen: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    );
    fn tooltip(&self, tip: Option<(SharedString, tooltip::Anchor)>, cx: &mut App);
    fn has_share_sheet(&self) -> bool;
}

struct Open {
    tab: u64,
    at: Point<Pixels>,
    beak: Option<f32>,
    window: Size<Pixels>,
    favicon: Option<Arc<Image>>,
    extensions: Vec<Extension>,
    profiles: Option<Profiles>,
    head: Head,
    drawn: Vec<SharedString>,
    placed: Vec<String>,
    site: Option<Site>,
    height: f32,
    tip: Option<SharedString>,
    shown: Option<Instant>,
    keyed: Option<Stop>,
    settled: bool,
    closing: Option<(Instant, f32)>,
    _leave: Option<Task<()>>,
}

fn opened(seconds: f32) -> f32 {
    motion::small(seconds)
}

fn closed(from: f32, seconds: f32) -> f32 {
    from * (1. - motion::small(seconds))
}

impl Open {
    fn progress(&self) -> f32 {
        match self.closing {
            Some((at, from)) => closed(from, at.elapsed().as_secs_f32()),
            None => opened(self.shown.map_or(0., |shown| shown.elapsed().as_secs_f32())),
        }
    }

    fn moving(&self) -> bool {
        self.closing.is_some()
            || self
                .shown
                .is_none_or(|shown| shown.elapsed().as_secs_f32() < SMALL)
    }

    fn origin(&self) -> Point<Pixels> {
        point(px(self.beak.unwrap_or(0.)), px(0.))
    }

    fn in_window(&self, frame: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(self.at + frame.origin, frame.size)
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Stop {
    Tile(&'static str),
    Extension(SharedString),
    AddExtension,
    Engine,
    AdBlocking,
    DeveloperMode,
    Boost,
    Recent,
    Arrangement,
    Passwords,
    Permission(i32),
    Device(usize),
    Reset,
    Lock,
    Profile,
    More,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Layout {
    body: f32,
    header: f32,
    tiles: f32,
    site_label: Option<f32>,
    rows: f32,
    extensions_label: f32,
    extensions: f32,
    foot: Option<f32>,
    height: f32,
}

fn layout(site: &Site, extensions: usize, beak: bool) -> Layout {
    let body = if beak { BEAK } else { 0. };
    let header = body + PADDING;
    let tiles = header + HEADER + HEADER_TO_TILES;
    let below_tiles = tiles + TILE_HEIGHT;
    let labelled = |above: f32| {
        (
            above + LABEL_ABOVE,
            above + LABEL_ABOVE + LABEL_LINE + LABEL_BELOW,
        )
    };
    let (site_label, rows, below_rows) = match rows(site).len() {
        0 => (None, below_tiles, below_tiles),
        count => {
            let (label, rows) = labelled(below_tiles);
            (Some(label), rows, rows + count as f32 * ROW)
        }
    };
    let (extensions_label, grid) = labelled(below_rows);
    let lines = (extensions + 1).div_ceil(EXTENSIONS_PER_ROW) as f32;
    let grid_bottom = grid + lines * TILE_HEIGHT + (lines - 1.) * GAP;
    let (foot, height) = match site.reset {
        Some(_) => {
            let line = grid_bottom + FOOT_ABOVE;
            (Some(line), line + FOOT_BELOW + FOOT_ROW + PADDING)
        }
        None => (None, grid_bottom + PADDING),
    };
    Layout {
        body,
        header,
        tiles,
        site_label,
        rows,
        extensions_label,
        extensions: grid,
        foot,
        height,
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Row {
    AdBlocking(bool),
    Switch(Switch),
    Arrangement(SharedString),
    Permission(usize),
    Device(usize),
    Passwords,
}

fn rows(site: &Site) -> Vec<Row> {
    let ad_blocking = site.ad_blocking.map(Row::AdBlocking);
    let switches = switches_of(site).into_iter().map(Row::Switch);
    let arrangement = site.arrangement_off.clone().map(Row::Arrangement);
    let permissions = (0..site.permissions.len()).map(Row::Permission);
    let devices = (0..site.devices.len()).map(Row::Device);
    let passwords = passwords::state(&site.logins).map(|_| Row::Passwords);
    (ad_blocking.into_iter())
        .chain(switches)
        .chain(arrangement)
        .chain(permissions)
        .chain(devices)
        .chain(passwords)
        .collect()
}

impl Row {
    fn stop(&self, site: &Site) -> Option<Stop> {
        match self {
            Row::AdBlocking(_) => Some(Stop::AdBlocking),
            Row::Switch(switch) => Some(switch.stop()),
            Row::Arrangement(_) => Some(Stop::Arrangement),
            Row::Permission(index) => (site.permissions.get(*index))
                .filter(|each| !each.choices.is_empty())
                .map(|each| Stop::Permission(each.kind)),
            Row::Device(index) => (site.devices.get(*index))
                .filter(|each| each.removable)
                .map(|_| Stop::Device(*index)),
            Row::Passwords => Some(Stop::Passwords),
        }
    }

    fn place(&self, site: &Site) -> String {
        match self {
            Row::AdBlocking(_) => "shield".into(),
            Row::Switch(switch) => format!("switch {}", switch.name()),
            Row::Arrangement(_) => format!("line {ARRANGEMENT_NAME}"),
            Row::Permission(index) => format!("line {}", site.permissions[*index].name),
            Row::Device(index) => format!("line {}", site.devices[*index].name),
            Row::Passwords => format!("line {PASSWORDS_NAME}"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Switch {
    DeveloperMode,
    Engine(bool),
    Boost(bool),
    Recent(bool),
}

impl Switch {
    fn stop(self) -> Stop {
        match self {
            Switch::DeveloperMode => Stop::DeveloperMode,
            Switch::Engine(_) => Stop::Engine,
            Switch::Boost(_) => Stop::Boost,
            Switch::Recent(_) => Stop::Recent,
        }
    }

    fn on(self) -> bool {
        match self {
            Switch::DeveloperMode => true,
            Switch::Engine(on) | Switch::Boost(on) | Switch::Recent(on) => on,
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Switch::DeveloperMode => DEVELOPER_MODE,
            Switch::Engine(_) => ENGINE,
            Switch::Boost(_) => BOOST,
            Switch::Recent(_) => RECENT,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Switch::DeveloperMode => DEVELOPER_MODE_NAME,
            Switch::Engine(_) => ENGINE_NAME,
            Switch::Boost(_) => BOOST_NAME,
            Switch::Recent(_) => RECENT_NAME,
        }
    }
}

fn switches_of(site: &Site) -> Vec<Switch> {
    let developer_mode = (site.developer_mode == Some(true)).then_some(Switch::DeveloperMode);
    let engine = site.system_engine.map(Switch::Engine);
    let boost = site.boost.map(Switch::Boost);
    let recent = site.recent.map(Switch::Recent);
    [developer_mode, engine, boost, recent]
        .into_iter()
        .flatten()
        .collect()
}

fn row_frame(top: f32, index: usize) -> Bounds<Pixels> {
    Bounds::new(
        point(px(PADDING), px(top + index as f32 * ROW)),
        size(px(WIDTH - 2. * PADDING), px(ROW)),
    )
}

fn corners(beak: Option<f32>, height: f32) -> Vec<(f32, f32, f32)> {
    let Some(tip) = beak else {
        let corner = |x: f32, y: f32| (x, y, RADIUS);
        return vec![
            corner(0., 0.),
            corner(WIDTH, 0.),
            corner(WIDTH, height),
            corner(0., height),
        ];
    };
    vec![
        (tip, 0., BEAK_TIP_RADIUS),
        (tip + BEAK, BEAK, BEAK_FOOT_RADIUS),
        (WIDTH, BEAK, RADIUS),
        (WIDTH, height, RADIUS),
        (0., height, RADIUS),
        (0., BEAK, RADIUS),
        (tip - BEAK, BEAK, BEAK_FOOT_RADIUS),
    ]
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Head {
    text: Point<Pixels>,
    room: f32,
    lock: Option<Bounds<Pixels>>,
    chip: Option<(Bounds<Pixels>, f32)>,
    chip_cut: bool,
    more: Bounds<Pixels>,
}

fn connection_words(site: &Site) -> Option<&'static str> {
    match site.connection {
        Connection::Secure => Some("Secure"),
        Connection::NotSecure => Some("Not secure"),
        Connection::Internal => None,
    }
}

const CHIP_BARE: f32 = 2. * CHIP_INSET + CHIP_GLYPH + PROFILE_CHEVRON_GAP + PROFILE_CHEVRON;

fn head(
    site: &Site,
    profiles: Option<&Profiles>,
    top: f32,
    system: &gpui::WindowTextSystem,
) -> Head {
    let more = Bounds::new(
        point(px(WIDTH - PADDING - MORE), px(top + (HEADER - MORE) / 2.)),
        size(px(MORE), px(MORE)),
    );
    let left = PADDING + HEADER_INSET + FAVICON_PLATE + FAVICON_GAP;
    let end = WIDTH - PADDING - MORE - GAP / 2.;
    let words = connection_words(site);
    let lines = match words {
        Some(_) => NAME_LINE + CONNECTION_LINE,
        None => NAME_LINE,
    };
    let text = point(px(left), px(top + (HEADER - lines) / 2.));
    let semibold = gpui::FontWeight::SEMIBOLD;
    let name = text_width(&site.site, NAME_SIZE, semibold, system).ceil();
    let connection = words.map(|words| {
        let words = text_width(
            &words.into(),
            CONNECTION_SIZE,
            gpui::FontWeight::NORMAL,
            system,
        );
        CONNECTION_GLYPH + CONNECTION_GLYPH_GAP + words.ceil()
    });
    let wanted = name.max(connection.unwrap_or(0.));
    let (room, chip, chip_cut) = match profiles {
        None => (end - left, None, false),
        Some(profiles) => {
            let full =
                text_width(&profiles.name, NAME_SIZE, gpui::FontWeight::MEDIUM, system).ceil();
            let room = wanted.min(end - left - GAP - CHIP_BARE);
            let spare = end - left - room - GAP - CHIP_BARE - PROFILE_CHEVRON_GAP;
            let shown = match spare >= full.min(PROFILE_NAME_MIN) {
                true => full.min(spare),
                false => 0.,
            };
            let width = CHIP_BARE
                + if shown > 0. {
                    PROFILE_CHEVRON_GAP + shown
                } else {
                    0.
                };
            let frame = Bounds::new(
                point(px(end - width), px(top + (HEADER - MORE) / 2.)),
                size(px(width), px(MORE)),
            );
            (end - width - GAP - left, Some((frame, shown)), shown < full)
        }
    };
    let lock = connection.map(|width| {
        let pad = CONNECTION_PAD;
        Bounds::new(
            point(px(left - pad), text.y + px(NAME_LINE - 1.)),
            size(px(width.min(room) + 2. * pad), px(CONNECTION_LINE + 2.)),
        )
    });
    Head {
        text,
        room,
        lock,
        chip,
        chip_cut,
        more,
    }
}

pub fn placed(place: Place, window: Size<Pixels>) -> (Point<Pixels>, Option<f32>) {
    match place {
        Place::Button { field, button } => {
            let middle = f32::from(button.center().x);
            let right = f32::from(window.width) - WINDOW_MARGIN - WIDTH;
            let left = (middle - WIDTH / 2.).min(right).max(WINDOW_MARGIN);
            let clear = RADIUS + BEAK + BEAK_FOOT_RADIUS;
            let tip = (middle - left).clamp(clear, WIDTH - clear);
            let top = f32::from(field.bottom()) + BELOW_FIELD - BEAK;
            (point(px(left), px(top)), Some(tip))
        }
        Place::Corner(corner) => (corner, None),
    }
}

pub struct SiteControls {
    host: Rc<dyn Host>,
    focus: FocusHandle,
    open: Option<Open>,
    a11y: bool,
}

struct SiteControlsWindow(WindowHandle<SiteControls>);

impl Global for SiteControlsWindow {}

pub fn open(host: Rc<dyn Host>, cx: &mut App) -> Option<WindowHandle<SiteControls>> {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(WIDTH), px(WIDTH)));
    open_at(host, bounds, false, cx)
}

pub fn open_at(
    host: Rc<dyn Host>,
    bounds: Bounds<Pixels>,
    show: bool,
    cx: &mut App,
) -> Option<WindowHandle<SiteControls>> {
    let context = Some("SiteControls");
    cx.bind_keys([
        KeyBinding::new("escape", Close, context),
        KeyBinding::new("tab", NextStop, context),
        KeyBinding::new("shift-tab", PreviousStop, context),
        KeyBinding::new("down", StopDown, context),
        KeyBinding::new("up", StopUp, context),
        KeyBinding::new("space", Press, context),
        KeyBinding::new("enter", Press, context),
    ]);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::Floating,
        show,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let window = cx.open_window(options, |_, cx| {
        cx.new(|cx| SiteControls {
            host,
            focus: cx.focus_handle(),
            open: None,
            a11y: false,
        })
    });
    match window {
        Ok(window) => {
            cx.set_global(SiteControlsWindow(window));
            Some(window)
        }
        Err(error) => {
            log!("couldn't open the Site Controls' window: {error}");
            None
        }
    }
}

fn update(
    cx: &mut App,
    change: impl FnOnce(&mut SiteControls, &mut Window, &mut Context<SiteControls>),
) {
    if let Some(window) = cx.try_global::<SiteControlsWindow>().map(|panel| panel.0) {
        window.update(cx, change).ok();
    }
}

pub fn show(
    tab: u64,
    place: Place,
    window: Size<Pixels>,
    favicon: Option<Arc<Image>>,
    extensions: Vec<Extension>,
    profiles: Option<Profiles>,
    cx: &mut App,
) {
    crate::lazy_window::ready::<SiteControls>(cx);
    update(cx, |panel, _, cx| {
        if panel
            .open
            .as_ref()
            .is_some_and(|open| open.closing.is_none())
        {
            return panel.close(dismissal::Close::new(Why::Toggled, By::Pointer), cx);
        }
        let (at, beak) = placed(place, window);
        log_extensions(&extensions);
        panel.open = Some(Open {
            tab,
            at,
            beak,
            window,
            favicon,
            extensions,
            profiles,
            head: Head::default(),
            drawn: Vec::new(),
            placed: Vec::new(),
            site: None,
            height: 0.,
            tip: None,
            shown: None,
            keyed: None,
            settled: false,
            closing: None,
            _leave: None,
        });
        panel.host.read(tab);
        cx.notify();
    });
}

pub fn changed(tab: u64, site: Site, cx: &mut App) {
    update(cx, |panel, window, cx| {
        let open = panel.open.as_mut();
        let Some(open) = open.filter(|open| open.tab == tab && open.closing.is_none()) else {
            return;
        };
        log!("browser: site controls {}", describe(&site));
        let height = layout(&site, open.extensions.len(), open.beak.is_some()).height;
        let first = open.site.is_none();
        open.site = Some(site);
        let shape = corners(open.beak, height);
        if first {
            open.height = height;
            window.focus(&panel.focus, cx);
            panel
                .host
                .show(open.at, size(px(WIDTH), px(height)), &shape);
        } else if height != open.height {
            open.height = height;
            panel.host.set_height(height, &shape);
        }
        cx.notify();
    });
}

pub fn set_extensions(tab: u64, extensions: Vec<Extension>, cx: &mut App) {
    update(cx, |panel, _, cx| {
        let open = panel.open.as_mut();
        let Some(open) = open.filter(|open| open.tab == tab && open.closing.is_none()) else {
            return;
        };
        let ids = |extensions: &[Extension]| -> Vec<SharedString> {
            extensions
                .iter()
                .map(|extension| extension.id.clone())
                .collect()
        };
        if ids(&extensions) != ids(&open.extensions) {
            log_extensions(&extensions);
        }
        open.extensions = extensions;
        if let Some(site) = &open.site {
            let height = layout(site, open.extensions.len(), open.beak.is_some()).height;
            if height != open.height {
                open.height = height;
                panel.host.set_height(height, &corners(open.beak, height));
            }
        }
        cx.notify();
    });
}

fn log_extensions(extensions: &[Extension]) {
    if !crate::logging() {
        return;
    }
    let ids: Vec<&str> = extensions
        .iter()
        .map(|extension| extension.id.as_ref())
        .collect();
    log!("browser: site controls extensions {}", ids.join(" "));
}

pub fn dismissed(cx: &mut App) {
    let close = dismissal::Close::left(cx.active_window().is_none());
    update(cx, |panel, _, cx| panel.close(close, cx));
}

pub fn tab_closed(tab: u64, cx: &mut App) {
    update(cx, |panel, _, cx| {
        if panel.open.as_ref().is_some_and(|open| open.tab == tab) {
            panel.close(dismissal::Close::new(Why::FocusLeft, By::Code), cx);
        }
    });
}

fn describe(site: &Site) -> String {
    let ad_blocking = (site.ad_blocking.iter()).map(|&on| match on {
        true if site.ad_blocked.is_empty() => "Ad blocking On".to_string(),
        true => format!("Ad blocking On ({} blocked)", site.ad_blocked),
        false => "Ad blocking Off".to_string(),
    });
    let developer_mode = (site.developer_mode.iter())
        .map(|&on| format!("{DEVELOPER_MODE_NAME} {}", if on { "On" } else { "Off" }));
    let permissions: Vec<String> = ad_blocking
        .chain(developer_mode)
        .chain(
            (site.permissions.iter())
                .map(|permission| format!("{} {}", permission.name, permission.value.label())),
        )
        .collect();
    format!(
        "{}: {}; {}{}{}{}",
        site.site,
        site.connection_summary,
        if permissions.is_empty() {
            "no permissions".into()
        } else {
            permissions.join(", ")
        },
        match site.system_engine {
            Some(on) => format!("; {ENGINE_NAME} {}", if on { "on" } else { "off" }),
            None => String::new(),
        },
        match site.logins.is_empty() {
            true => String::new(),
            false => format!("; passwords {}", passwords::describe(&site.logins)),
        },
        match site.devices.is_empty() {
            true => String::new(),
            false => {
                let devices: Vec<String> = (site.devices.iter())
                    .map(|device| format!("{} ({})", device.name, device.kind))
                    .collect();
                format!("; devices {}", devices.join(", "))
            }
        }
    )
}

fn more_items(site: &Site) -> Vec<(MenuEntry, Option<Run>)> {
    let item = |title: &'static str, run: Run| (MenuEntry::new(title, true), Some(run));
    let mut items = vec![
        item("Clear Cache", Run::Command(Command::ClearCacheAndRefresh)),
        item(
            "Clear Cookies",
            Run::Command(Command::ClearCookiesAndRefresh),
        ),
    ];
    if site.developer_mode == Some(false) {
        items.push(item(
            "Turn On Developer Mode",
            Run::Command(Command::ToggleDeveloperMode),
        ));
    }
    if let Some(on) = site.sensitive {
        let mark = MenuEntry {
            checked: on,
            ..MenuEntry::new("Sensitive Site", true)
        };
        items.push((mark, Some(Run::Sensitive(!on))));
    }
    if site.boostable {
        let boost = match site.boost {
            Some(_) => item("Edit Boost…", Run::Command(Command::EditBoost)),
            None => item("New Boost…", Run::Command(Command::NewBoost)),
        };
        items.extend([
            (MenuEntry::line(), None),
            boost,
            item("View Boosts…", Run::Command(Command::ViewBoosts)),
        ]);
    }
    items.extend([
        (MenuEntry::line(), None),
        item(
            "Manage Extensions…",
            Run::Command(Command::ManageExtensions),
        ),
        item("Add Extension…", Run::Command(Command::ManageExtensions)),
        (MenuEntry::line(), None),
        item("All Site Settings…", Run::SiteSettings),
    ]);
    items
}

fn button_named<E: StatefulInteractiveElement>(
    element: E,
    name: impl Into<SharedString>,
    (menu, enabled, context_menu): (bool, bool, bool),
) -> E {
    element
        .role(Role::Button)
        .aria_label(name)
        .a11y_synthetic_children(move |builder| {
            let node = builder.parent_node();
            if menu {
                node.set_has_popup(HasPopup::Menu);
            }
            if !enabled {
                node.set_disabled();
            }
            if context_menu {
                node.add_action(gpui::accesskit::Action::ShowContextMenu);
            }
        })
}

fn switch_named<E: StatefulInteractiveElement>(element: E, name: &'static str, on: bool) -> E {
    let toggled = if on { Toggled::True } else { Toggled::False };
    element
        .role(Role::Switch)
        .aria_label(name)
        .aria_toggled(toggled)
}

fn said(name: &str, state: &str) -> String {
    format!("{name}, {state}")
}

fn words(close: dismissal::Close) -> &'static str {
    match close.why {
        Why::Toggled => "toggle",
        Why::Escape => "escape",
        Why::PressOutside | Why::WindowLeft => "dismissed",
        Why::FocusLeft => "tab closed",
        Why::Chosen => "chosen",
        Why::CloseCommand | Why::PointerLeft => "left",
    }
}

impl SiteControls {
    fn close(&mut self, close: dismissal::Close, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| open.closing.is_none()) else {
            return;
        };
        open.closing = Some((Instant::now(), open.progress()));
        self.host.release();
        self.host.stop_reading();
        self.host.tooltip(None, cx);
        log!("browser: site controls closing ({})", words(close));
        open._leave = Some(cx.spawn(async move |panel, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(SMALL))
                .await;
            panel
                .update(cx, |panel, cx| {
                    if panel
                        .open
                        .as_ref()
                        .is_some_and(|open| open.closing.is_some())
                    {
                        panel.open = None;
                        panel.host.hide();
                        cx.notify();
                    }
                })
                .ok();
        }));
        cx.notify();
    }

    fn run(&mut self, name: &str, run: Run, by: By, cx: &mut Context<Self>) {
        let Some(tab) = self
            .open
            .as_ref()
            .filter(|open| open.closing.is_none())
            .map(|o| o.tab)
        else {
            return;
        };
        log!("browser: site controls run {name}");
        self.close(dismissal::Close::new(Why::Chosen, by), cx);
        self.host.run(run, tab, cx);
    }

    fn run_tile(
        &mut self,
        tile: Tile,
        frame: Bounds<Pixels>,
        alt: bool,
        by: By,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let boosted = open.site.as_ref().is_some_and(|site| site.boost.is_some());
        let run = match tile.run {
            TileRun::Share => Run::Share(open.in_window(frame)),
            TileRun::Command(Command::NewBoost) if boosted => Run::Command(Command::EditBoost),
            TileRun::Command(Command::CaptureFullPage) if alt => {
                Run::Command(Command::CapturePortraitNow)
            }
            TileRun::Command(command) => Run::Command(command),
        };
        self.run(tile.name, run, by, cx);
    }

    fn show_menu(
        &self,
        items: Vec<MenuEntry>,
        position: Point<Pixels>,
        chosen: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    ) {
        let look = crate::menu::Look::of(&palette::current(cx));
        self.host.menu(items, position, look, chosen, cx);
    }

    fn choose_value(
        &mut self,
        permission: Permission,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.open.as_ref().map(|open| open.tab) else {
            return;
        };
        let items: Vec<MenuEntry> = (permission.choices.iter())
            .map(|&value| MenuEntry {
                checked: value == permission.value,
                ..MenuEntry::new(value.label(), true)
            })
            .collect();
        let panel = cx.weak_entity();
        let chosen = Box::new(move |chosen: Option<usize>, cx: &mut App| {
            let Some(&value) = chosen.and_then(|index| permission.choices.get(index)) else {
                return;
            };
            panel
                .update(cx, |panel, _| {
                    let open = panel.open.as_ref();
                    let still = open.is_some_and(|open| open.tab == tab && open.closing.is_none());
                    if still && value != permission.value {
                        log!(
                            "browser: site controls set {} {}",
                            permission.name,
                            value.label()
                        );
                        panel.host.set_permission(tab, permission.kind, value);
                    }
                })
                .ok();
        });
        self.show_menu(items, position, chosen, cx);
    }

    fn choose_device(
        &mut self,
        index: usize,
        device: Device,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.open.as_ref().map(|open| open.tab) else {
            return;
        };
        let panel = cx.weak_entity();
        let chosen = Box::new(move |chosen: Option<usize>, cx: &mut App| {
            if chosen != Some(0) {
                return;
            }
            panel
                .update(cx, |panel, _| {
                    let open = panel.open.as_ref();
                    let still = open.is_some_and(|open| {
                        open.tab == tab
                            && open.closing.is_none()
                            && (open.site.as_ref())
                                .is_some_and(|site| site.devices.get(index) == Some(&device))
                    });
                    if still {
                        log!("browser: site controls remove device {}", device.name);
                        panel.host.remove_device(tab, index);
                    }
                })
                .ok();
        });
        self.show_menu(vec![MenuEntry::new("Remove", true)], position, chosen, cx);
    }

    fn profiles(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(profiles) = self.open.as_ref().and_then(|open| open.profiles.clone()) else {
            return;
        };
        let (items, runs): (Vec<MenuEntry>, Vec<Run>) = (profiles.others.iter())
            .map(|(id, name, has_space)| match has_space {
                true => (
                    MenuEntry::named(format!("Open in {name}"), true),
                    Run::OpenInProfile(*id),
                ),
                false => (
                    MenuEntry::named(format!("New Space in {name}…"), true),
                    Run::NewSpaceInProfile(*id),
                ),
            })
            .unzip();
        let titles: Vec<SharedString> = items.iter().map(|item| item.title.clone()).collect();
        let panel = cx.weak_entity();
        let chosen = Box::new(move |index: Option<usize>, cx: &mut App| {
            let Some((run, name)) =
                index.and_then(|index| Some((runs.get(index)?.clone(), titles[index].to_string())))
            else {
                return;
            };
            panel
                .update(cx, |panel, cx| panel.run(&name, run, By::Pointer, cx))
                .ok();
        });
        self.show_menu(items, position, chosen, cx);
    }

    fn more(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(site) = self.open.as_ref().and_then(|open| open.site.as_ref()) else {
            return;
        };
        let (items, runs): (Vec<MenuEntry>, Vec<Option<Run>>) =
            more_items(site).into_iter().unzip();
        let titles: Vec<SharedString> = items.iter().map(|item| item.title.clone()).collect();
        let panel = cx.weak_entity();
        let chosen = Box::new(move |index: Option<usize>, cx: &mut App| {
            let Some(index) = index else {
                return;
            };
            let Some(Some(run)) = runs.get(index).cloned() else {
                return;
            };
            let name = titles[index].to_string();
            panel
                .update(cx, |panel, cx| panel.run(&name, run, By::Pointer, cx))
                .ok();
        });
        self.show_menu(items, position, chosen, cx);
    }

    fn choose_engine(&mut self, on: bool, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(tab) = self.open.as_ref().map(|open| open.tab) else {
            return;
        };
        let items = [
            MenuEntry {
                checked: on,
                ..MenuEntry::new("On", true)
            },
            MenuEntry {
                checked: !on,
                ..MenuEntry::new("Off", true)
            },
        ];
        let panel = cx.weak_entity();
        let chosen = Box::new(move |chosen: Option<usize>, cx: &mut App| {
            let Some(chosen) = chosen else {
                return;
            };
            let turn_on = chosen == 0;
            if turn_on == on {
                return;
            }
            panel
                .update(cx, |panel, _| {
                    let open = panel.open.as_ref();
                    if open.is_some_and(|open| open.tab == tab && open.closing.is_none()) {
                        let title = if turn_on { "On" } else { "Off" };
                        log!("browser: site controls set {ENGINE_NAME} {title}");
                        panel.host.set_system_engine(tab, turn_on);
                    }
                })
                .ok();
        });
        self.show_menu(items.to_vec(), position, chosen, cx);
    }

    fn choose_login(
        &mut self,
        logins: Vec<Login>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.open.as_ref().map(|open| open.tab) else {
            return;
        };
        let (items, actions): (Vec<MenuEntry>, Vec<Option<passwords::Action>>) =
            passwords::menu(&logins).into_iter().unzip();
        let panel = cx.weak_entity();
        let chosen = Box::new(move |chosen: Option<usize>, cx: &mut App| {
            let Some(Some(action)) = chosen.and_then(|index| actions.get(index).cloned()) else {
                return;
            };
            panel
                .update(cx, |panel, cx| {
                    let open = panel.open.as_ref();
                    if !open.is_some_and(|open| open.tab == tab && open.closing.is_none()) {
                        return;
                    }
                    match action {
                        passwords::Action::Remove(login) => {
                            panel.run("remove-login", Run::RemoveLogin(login), By::Pointer, cx)
                        }
                        passwords::Action::Allow(login) => {
                            log!("browser: site controls allow saving {}", login.site);
                            panel.host.allow_saving(tab, &login);
                        }
                        passwords::Action::ShowAll => {
                            panel.run("passwords", Run::Passwords, By::Pointer, cx)
                        }
                    }
                })
                .ok();
        });
        self.show_menu(items, position, chosen, cx);
    }

    fn extension_menu(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref().filter(|open| open.closing.is_none()) else {
            return;
        };
        let Some(extension) = open.extensions.get(index) else {
            return;
        };
        let (tab, id) = (open.tab, extension.id.clone());
        let (items, runs): (Vec<MenuEntry>, Vec<Option<ExtensionItem>>) =
            extension_items(extension, index).into_iter().unzip();
        let panel = cx.weak_entity();
        let chosen = Box::new(move |chosen: Option<usize>, cx: &mut App| {
            let Some(Some(item)) = chosen.and_then(|index| runs.get(index).copied()) else {
                return;
            };
            panel
                .update(cx, |panel, cx| {
                    let open = panel.open.as_ref();
                    if !open.is_some_and(|open| open.tab == tab && open.closing.is_none()) {
                        return;
                    }
                    let run = Run::ExtensionItem(id.clone(), item);
                    match item.stays() {
                        true => {
                            log!("browser: site controls extension {} {id}", item.name());
                            panel.host.run(run, tab, cx);
                        }
                        false => {
                            let name = format!("extension {}", item.name());
                            panel.run(&name, run, By::Pointer, cx)
                        }
                    }
                })
                .ok();
        });
        self.show_menu(items, position, chosen, cx);
    }

    fn toggle_ad_blocking(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(open) = self.open.as_ref().filter(|open| open.closing.is_none()) {
            log!(
                "browser: site controls set ad blocking {}",
                if on { "on" } else { "off" }
            );
            self.host.set_ad_blocking(open.tab, on);
            cx.notify();
        }
    }

    fn toggle_developer_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(open) = self.open.as_ref().filter(|open| open.closing.is_none()) {
            log!(
                "browser: site controls set developer mode {}",
                if on { "on" } else { "off" }
            );
            self.host.set_developer_mode(open.tab, on);
            cx.notify();
        }
    }

    fn toggle_boost(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| open.closing.is_none()) else {
            return;
        };
        let Some(site) = open.site.as_mut().filter(|site| site.boost.is_some()) else {
            return;
        };
        log!(
            "browser: site controls set boost {}",
            if on { "on" } else { "off" }
        );
        site.boost = Some(on);
        self.host.set_boost(open.tab, on);
        cx.notify();
    }

    fn toggle_recent(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| open.closing.is_none()) else {
            return;
        };
        let Some(site) = open.site.as_mut().filter(|site| site.recent.is_some()) else {
            return;
        };
        log!(
            "browser: site controls set recent {}",
            if on { "on" } else { "off" }
        );
        site.recent = Some(on);
        self.host.set_recent(open.tab, on, cx);
        cx.notify();
    }

    fn turn_on_arrangement(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| open.closing.is_none()) else {
            return;
        };
        let Some(site) = open
            .site
            .as_mut()
            .filter(|site| site.arrangement_off.is_some())
        else {
            return;
        };
        log!("browser: site controls turned on the arrangement");
        site.arrangement_off = None;
        self.host.turn_on_arrangement(open.tab);
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.open.as_ref().filter(|open| open.closing.is_none()) {
            log!("browser: site controls reset");
            self.host.reset_permissions(open.tab);
            cx.notify();
        }
    }

    fn tooltip(&mut self, text: SharedString, frame: Bounds<Pixels>, hovered: bool, cx: &mut App) {
        let Some(open) = self.open.as_mut().filter(|open| open.closing.is_none()) else {
            return;
        };
        if hovered {
            let anchor = tooltip::Anchor::under(open.in_window(frame), open.window);
            open.tip = Some(text.clone());
            self.host.tooltip(Some((text, anchor)), cx);
        } else if open.tip.as_ref() == Some(&text) {
            open.tip = None;
            self.host.tooltip(None, cx);
        }
    }

    fn stops(&self) -> Vec<(Stop, Bounds<Pixels>)> {
        let Some(open) = self.open.as_ref().filter(|open| open.closing.is_none()) else {
            return Vec::new();
        };
        let Some(site) = open.site.as_ref() else {
            return Vec::new();
        };
        let at = layout(site, open.extensions.len(), open.beak.is_some());
        let mut stops = Vec::new();
        if let Some(lock) = open.head.lock.filter(|_| site.certificate) {
            stops.push((Stop::Lock, lock));
        }
        if let Some((chip, _)) = open.head.chip {
            stops.push((Stop::Profile, chip));
        }
        stops.push((Stop::More, open.head.more));
        for (index, tile) in self.tiles(site).iter().enumerate() {
            stops.push((Stop::Tile(tile.name), self.action_frame(index, at.tiles)));
        }
        for (index, row) in rows(site).iter().enumerate() {
            stops.extend(row.stop(site).map(|stop| (stop, row_frame(at.rows, index))));
        }
        for (index, each) in open.extensions.iter().enumerate() {
            stops.push((
                Stop::Extension(each.id.clone()),
                extension_frame(at.extensions, index),
            ));
        }
        let add = extension_frame(at.extensions, open.extensions.len());
        stops.push((Stop::AddExtension, add));
        if let Some(foot) = at.foot {
            stops.push((Stop::Reset, foot_frame(foot)));
        }
        stops
    }

    fn places(&self) -> Vec<String> {
        let Some(open) = self.open.as_ref() else {
            return Vec::new();
        };
        let Some(site) = open.site.as_ref() else {
            return Vec::new();
        };
        let at = layout(site, open.extensions.len(), open.beak.is_some());
        let middle = |frame: Bounds<Pixels>| {
            let middle = open.in_window(frame).center();
            format!("at {:.0} {:.0}", f32::from(middle.x), f32::from(middle.y))
        };
        let mut places = Vec::new();
        if let Some(lock) = open.head.lock {
            places.push(format!("lock {}", middle(lock)));
        }
        places.push(format!("more {}", middle(open.head.more)));
        for (index, tile) in self.tiles(site).iter().enumerate() {
            let frame = self.action_frame(index, at.tiles);
            places.push(format!("tile {} {}", tile.name, middle(frame)));
        }
        for (index, row) in rows(site).iter().enumerate() {
            places.push(format!(
                "{} {}",
                row.place(site),
                middle(row_frame(at.rows, index))
            ));
        }
        for (index, each) in open.extensions.iter().enumerate() {
            let frame = extension_frame(at.extensions, index);
            places.push(format!("extension {} {}", each.id, middle(frame)));
        }
        if let (Some(foot), Some(reset)) = (at.foot, &site.reset) {
            places.push(format!("line {reset} {}", middle(foot_frame(foot))));
        }
        places
    }

    fn key_step(&mut self, forward: bool, round: bool, cx: &mut Context<Self>) {
        let stops = self.stops();
        let Some(open) = self.open.as_ref().filter(|_| !stops.is_empty()) else {
            return;
        };
        let at = (open.keyed.as_ref())
            .and_then(|keyed| stops.iter().position(|(stop, _)| stop == keyed));
        let last = stops.len() - 1;
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) if at == last => {
                if round {
                    0
                } else {
                    last
                }
            }
            (Some(at), true) => at + 1,
            (Some(0), false) => {
                if round {
                    last
                } else {
                    0
                }
            }
            (Some(at), false) => at - 1,
        };
        let (stop, frame) = stops[next].clone();
        self.key_to(stop, frame, cx);
    }

    fn key_to(&mut self, stop: Stop, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        log!("browser: site controls keyed {stop:?}");
        let tip = match &stop {
            Stop::Tile(name) => TILES
                .iter()
                .find(|tile| tile.name == *name)
                .map(|tile| tile.label.into()),
            Stop::Extension(id) => open
                .extensions
                .iter()
                .find(|each| &each.id == id)
                .map(|each| each.title.clone()),
            Stop::AddExtension => Some("Add Extension".into()),
            Stop::Profile => (open.profiles.as_ref())
                .filter(|_| open.head.chip_cut)
                .map(|profiles| profiles.name.clone()),
            _ => None,
        };
        open.keyed = Some(stop);
        if open.tip.take().is_some() {
            self.host.tooltip(None, cx);
        }
        if let Some(tip) = tip {
            self.tooltip(tip, frame, true, cx);
        }
        cx.notify();
    }

    fn key_press(&mut self, cx: &mut Context<Self>) {
        let stops = self.stops();
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some((stop, frame)) = (open.keyed.as_ref())
            .and_then(|keyed| stops.into_iter().find(|(stop, _)| stop == keyed))
        else {
            return;
        };
        let Some(site) = open.site.clone() else {
            return;
        };
        let under = point(frame.left(), frame.bottom());
        let menu = matches!(
            stop,
            Stop::Engine
                | Stop::Passwords
                | Stop::Permission(_)
                | Stop::Device(_)
                | Stop::Profile
                | Stop::More
        );
        match stop {
            Stop::Tile(name) => {
                if let Some(&tile) = TILES.iter().find(|tile| tile.name == name) {
                    self.run_tile(tile, frame, false, By::Keyboard, cx);
                }
            }
            Stop::Extension(id) => {
                let tile = open.in_window(frame);
                self.run("extension", Run::Extension(id, tile), By::Keyboard, cx)
            }
            Stop::AddExtension => {
                let run = Run::Command(Command::ManageExtensions);
                self.run("add-extension", run, By::Keyboard, cx)
            }
            Stop::Engine => self.choose_engine(site.system_engine == Some(true), under, cx),
            Stop::AdBlocking => self.toggle_ad_blocking(site.ad_blocking != Some(true), cx),
            Stop::DeveloperMode => {
                self.toggle_developer_mode(site.developer_mode != Some(true), cx)
            }
            Stop::Boost => self.toggle_boost(site.boost != Some(true), cx),
            Stop::Recent => self.toggle_recent(site.recent != Some(true), cx),
            Stop::Arrangement => self.turn_on_arrangement(cx),
            Stop::Passwords => self.choose_login(site.logins.clone(), under, cx),
            Stop::Permission(kind) => {
                if let Some(permission) = site.permissions.iter().find(|each| each.kind == kind) {
                    self.choose_value(permission.clone(), under, cx);
                }
            }
            Stop::Device(index) => {
                if let Some(device) = site.devices.get(index) {
                    self.choose_device(index, device.clone(), under, cx);
                }
            }
            Stop::Reset => self.reset(cx),
            Stop::Lock => self.run("certificate", Run::Certificate, By::Keyboard, cx),
            Stop::Profile => self.profiles(under, cx),
            Stop::More => self.more(under, cx),
        }
        if menu {
            cx.defer(crate::menu::highlight_first);
        }
    }

    fn ring(&self, stop: &Stop, cx: &App) -> Option<gpui::Div> {
        let keyed = self.open.as_ref().and_then(|open| open.keyed.as_ref());
        if keyed != Some(stop) {
            return None;
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .rounded(px(look::RADIUS))
                .border(px(KEYED_RING))
                .border_color(palette::current(cx).plate(KEYED)),
        )
    }

    fn tiles(&self, site: &Site) -> Vec<Tile> {
        let share = self.host.has_share_sheet();
        (TILES.iter())
            .filter(|tile| share || tile.run != TileRun::Share)
            .filter(|tile| site.boostable || tile.run != TileRun::Command(Command::NewBoost))
            .copied()
            .collect()
    }

    fn action_frame(&self, index: usize, y: f32) -> Bounds<Pixels> {
        let share = self.host.has_share_sheet();
        let slots = (TILES.iter())
            .filter(|tile| share || tile.run != TileRun::Share)
            .count() as f32;
        let width = (WIDTH - 2. * PADDING - (slots - 1.) * GAP) / slots;
        let left = PADDING + index as f32 * (width + GAP);
        let (left, right) = (left.round(), (left + width).round());
        Bounds::new(
            point(px(left), px(y)),
            size(px(right - left), px(TILE_HEIGHT)),
        )
    }

    fn tile(&self, index: usize, tile: Tile, y: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let frame = self.action_frame(index, y);
        let palette = palette::current(cx);
        look::tile(&palette, tile.name, frame)
            .when(self.a11y, |plate| {
                button_named(plate, tile.label, (false, true, false))
            })
            .flex()
            .items_center()
            .justify_center()
            .on_hover(cx.listener(move |panel, hovered: &bool, _, cx| {
                panel.tooltip(tile.label.into(), frame, *hovered, cx)
            }))
            .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
                panel.run_tile(tile, frame, event.modifiers().alt, By::of(event), cx)
            }))
            .child(
                svg()
                    .path(tile.glyph)
                    .size(px(tile.glyph_size))
                    .text_color(palette.on_overlay_glyph(TEXT)),
            )
            .children(self.ring(&Stop::Tile(tile.name), cx))
            .into_any_element()
    }

    fn extensions(&self, open: &Open, y: f32, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let palette = palette::current(cx);
        let plate = |id: SharedString, index: usize| {
            let frame = extension_frame(y, index);
            let element = look::tile(&palette, id, frame)
                .flex()
                .items_center()
                .justify_center();
            (element, frame)
        };
        let mut tiles: Vec<gpui::AnyElement> = (open.extensions.iter().enumerate())
            .map(|(index, extension)| {
                let (element, frame) = plate(format!("extension-{}", extension.id).into(), index);
                let (id, title) = (extension.id.clone(), extension.title.clone());
                let tile = open.in_window(frame);
                element
                    .when(self.a11y, |plate| {
                        button_named(plate, title.clone(), (false, true, true))
                    })
                    .on_hover(cx.listener(move |panel, hovered: &bool, _, cx| {
                        panel.tooltip(title.clone(), frame, *hovered, cx)
                    }))
                    .on_click(cx.listener(move |panel, event, _, cx| {
                        let run = Run::Extension(id.clone(), tile);
                        panel.run("extension", run, By::of(event), cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |panel, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            panel.extension_menu(index, event.position, cx)
                        }),
                    )
                    .children((extension.icon.clone()).map(|icon| {
                        let icon = img(icon).size(px(EXTENSION_ICON));
                        icon.when(!extension.enabled, |icon| icon.opacity(ACTION_DIMMED))
                    }))
                    .children(self.ring(&Stop::Extension(extension.id.clone()), cx))
                    .into_any_element()
            })
            .collect();
        let (plus, frame) = plate("add-extension".into(), open.extensions.len());
        tiles.push(
            plus.when(self.a11y, |plus| {
                button_named(plus, "Add Extension", (false, true, false))
            })
            .on_hover(cx.listener(move |panel, hovered: &bool, _, cx| {
                panel.tooltip("Add Extension".into(), frame, *hovered, cx)
            }))
            .on_click(cx.listener(|panel, event, _, cx| {
                let run = Run::Command(Command::ManageExtensions);
                panel.run("add-extension", run, By::of(event), cx)
            }))
            .child(
                svg()
                    .path("icons/plus.svg")
                    .size(px(PLUS_GLYPH))
                    .text_color(palette.on_overlay_glyph(TEXT)),
            )
            .children(self.ring(&Stop::AddExtension, cx))
            .into_any_element(),
        );
        tiles
    }

    fn header(
        &self,
        open: &Open,
        site: &Site,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let palette = palette::current(cx);
        let head = open.head;
        let mut parts = Vec::new();
        let plate = div()
            .absolute()
            .left(px(PADDING + HEADER_INSET))
            .top(px(top + (HEADER - FAVICON_PLATE) / 2.))
            .size(px(FAVICON_PLATE))
            .rounded(px(FAVICON_RADIUS))
            .bg(palette.on_float(Float::SiteControls, palette.plate(PLATE)))
            .flex()
            .items_center()
            .justify_center()
            .child(match open.favicon.clone() {
                Some(icon) => img(icon).size(px(FAVICON)).into_any_element(),
                None => svg()
                    .path("icons/globe.svg")
                    .size(px(FAVICON_GLYPH))
                    .text_color(palette.on_overlay_glyph(ITEM_GLYPH_OFF))
                    .into_any_element(),
            });
        parts.push(plate.into_any_element());
        let name = div()
            .absolute()
            .left(head.text.x)
            .top(head.text.y)
            .w(px(head.room))
            .h(px(NAME_LINE))
            .line_height(px(NAME_LINE))
            .text_size(px(NAME_SIZE))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(palette.on_overlay(TEXT))
            .truncate()
            .child(site.site.clone());
        parts.push(name.into_any_element());
        if let (Some(frame), Some(words)) = (head.lock, connection_words(site)) {
            let glyph = match site.connection {
                Connection::Secure => "icons/lock.svg",
                _ => "icons/lock-open.svg",
            };
            let lock = look::pressable(&palette, "site-lock", frame, MORE_FILL)
                .when(self.a11y, |lock| {
                    button_named(lock, words, (false, site.certificate, false))
                })
                .when(!site.certificate, |lock| {
                    lock.hover(|style| style.bg(gpui::transparent_black()))
                        .active(|style| style.bg(gpui::transparent_black()))
                })
                .when(site.certificate, |lock| {
                    lock.on_click(cx.listener(|panel, event, _, cx| {
                        panel.run("certificate", Run::Certificate, By::of(event), cx)
                    }))
                })
                .flex()
                .items_center()
                .gap(px(CONNECTION_GLYPH_GAP))
                .px(px(CONNECTION_PAD))
                .child(
                    svg()
                        .path(glyph)
                        .flex_none()
                        .size(px(CONNECTION_GLYPH))
                        .text_color(palette.on_overlay_glyph(SECONDARY)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .line_height(px(CONNECTION_LINE))
                        .text_size(px(CONNECTION_SIZE))
                        .text_color(palette.on_overlay(SECONDARY))
                        .child(words),
                )
                .children(self.ring(&Stop::Lock, cx));
            parts.push(lock.into_any_element());
        }
        if let (Some((frame, shown)), Some(profiles)) = (head.chip, open.profiles.clone()) {
            let name = profiles.name.clone();
            let chip = look::pressable(&palette, "site-profile", frame, MORE_FILL)
                .when(self.a11y, |chip| {
                    button_named(chip, said("Profile", &name), (true, true, false))
                })
                .flex()
                .items_center()
                .px(px(CHIP_INSET))
                .gap(px(PROFILE_CHEVRON_GAP))
                .child(
                    svg()
                        .path("icons/users.svg")
                        .flex_none()
                        .size(px(CHIP_GLYPH))
                        .text_color(palette.on_overlay_glyph(TEXT)),
                )
                .when(shown > 0., |chip| {
                    chip.child(
                        div()
                            .flex_none()
                            .w(px(shown))
                            .truncate()
                            .text_size(px(NAME_SIZE))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(palette.on_overlay(TEXT))
                            .child(name.clone()),
                    )
                })
                .child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .flex_none()
                        .size(px(PROFILE_CHEVRON))
                        .text_color(palette.on_overlay(SECONDARY)),
                )
                .when(head.chip_cut, |chip| {
                    chip.on_hover(cx.listener(move |panel, hovered: &bool, _, cx| {
                        panel.tooltip(name.clone(), frame, *hovered, cx)
                    }))
                })
                .on_click(cx.listener(|panel, event: &ClickEvent, _, cx| {
                    panel.profiles(event.position(), cx)
                }))
                .children(self.ring(&Stop::Profile, cx));
            parts.push(chip.into_any_element());
        }
        let more = look::pressable(&palette, "site-more", head.more, MORE_FILL)
            .when(self.a11y, |more| {
                button_named(more, "More", (true, true, false))
            })
            .flex()
            .items_center()
            .justify_center()
            .on_click(
                cx.listener(|panel, event: &ClickEvent, _, cx| panel.more(event.position(), cx)),
            )
            .child(
                svg()
                    .path("icons/ellipsis.svg")
                    .size(px(MORE_GLYPH))
                    .text_color(palette.on_overlay_glyph(TEXT)),
            )
            .children(self.ring(&Stop::More, cx));
        parts.push(more.into_any_element());
        parts
    }

    #[allow(clippy::too_many_arguments)]
    fn line(
        palette: &Palette,
        id: SharedString,
        frame: Bounds<Pixels>,
        ends: (bool, bool),
        glyph: &'static str,
        name: SharedString,
        value: Option<SharedString>,
        end: End,
    ) -> gpui::Stateful<gpui::Div> {
        look::row(palette, id, frame, ends)
            .flex()
            .items_center()
            .gap(px(ITEM_INSET))
            .px(px(ITEM_INSET))
            .text_size(px(NAME_SIZE))
            .child(
                svg()
                    .path(glyph)
                    .flex_none()
                    .size(px(ITEM_GLYPH))
                    .text_color(palette.on_overlay_glyph(ITEM_GLYPH_OFF)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.on_overlay(TEXT))
                    .child(name),
            )
            .children(value.map(|value| {
                div()
                    .flex_none()
                    .max_w(px(ITEM_VALUE))
                    .truncate()
                    .text_right()
                    .text_color(palette.on_overlay(SECONDARY))
                    .child(value)
            }))
            .map(|row| match end {
                End::Nothing => row,
                End::Chevron => row.child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .flex_none()
                        .size(px(CHEVRON))
                        .with_transformation(Transformation::rotate(Radians(-FRAC_PI_2)))
                        .text_color(palette.on_overlay(SECONDARY)),
                ),
                End::Switch(on) => row.child(look::switch(palette, on)),
            })
    }

    fn rows(
        &self,
        site: &Site,
        top: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let palette = palette::current(cx);
        let a11y = self.a11y;
        let rows = rows(site);
        let count = rows.len();
        let plate = Bounds::new(
            point(px(PADDING), px(top)),
            size(px(WIDTH - 2. * PADDING), px(count as f32 * ROW)),
        );
        let mut elements = vec![look::group(&palette, plate).into_any_element()];
        for (index, row) in rows.into_iter().enumerate() {
            let frame = row_frame(top, index);
            let ends = (index == 0, index + 1 == count);
            let line = |id: String, glyph, name: SharedString, value, end| {
                Self::line(&palette, id.into(), frame, ends, glyph, name, value, end)
            };
            let element = match row {
                Row::AdBlocking(on) => line(
                    "site-ad-blocking".into(),
                    SHIELD,
                    AD_BLOCKING_NAME.into(),
                    None,
                    End::Switch(on),
                )
                .when(a11y, |row| switch_named(row, AD_BLOCKING_NAME, on))
                .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_ad_blocking(!on, cx)))
                .children(self.ring(&Stop::AdBlocking, cx)),
                Row::Switch(switch) => {
                    let id = format!(
                        "site-switch-{}",
                        switch.name().to_lowercase().replace(' ', "-")
                    );
                    let (value, end) = match switch {
                        Switch::Engine(on) => {
                            (Some(if on { "On" } else { "Off" }.into()), End::Chevron)
                        }
                        Switch::Boost(true) => {
                            (site.arrangement_misfits.clone(), End::Switch(true))
                        }
                        switch => (None, End::Switch(switch.on())),
                    };
                    line(id, switch.glyph(), switch.name().into(), value, end)
                        .when(a11y, |row| match switch {
                            Switch::Engine(on) => {
                                let state = if on { "On" } else { "Off" };
                                button_named(row, said(ENGINE_NAME, state), (true, true, false))
                            }
                            switch => switch_named(row, switch.name(), switch.on()),
                        })
                        .on_click(cx.listener(
                            move |panel, event: &ClickEvent, _, cx| match switch {
                                Switch::DeveloperMode => panel.toggle_developer_mode(false, cx),
                                Switch::Engine(on) => panel.choose_engine(on, event.position(), cx),
                                Switch::Boost(on) => panel.toggle_boost(!on, cx),
                                Switch::Recent(on) => panel.toggle_recent(!on, cx),
                            },
                        ))
                        .children(self.ring(&switch.stop(), cx))
                }
                Row::Arrangement(off) => line(
                    "site-arrangement".into(),
                    ARRANGEMENT,
                    ARRANGEMENT_NAME.into(),
                    Some(off),
                    End::Nothing,
                )
                .when(a11y, |row| switch_named(row, ARRANGEMENT_NAME, false))
                .on_click(cx.listener(|panel, _, _, cx| panel.turn_on_arrangement(cx)))
                .children(self.ring(&Stop::Arrangement, cx)),
                Row::Permission(index) => {
                    let permission = site.permissions[index].clone();
                    let managed = permission.choices.is_empty();
                    let end = if managed { End::Nothing } else { End::Chevron };
                    let said = said(&permission.name, &permission.state);
                    let row = line(
                        format!("site-permission-{index}"),
                        glyph_for(&permission.key),
                        permission.name.clone(),
                        Some(permission.state.clone()),
                        end,
                    )
                    .when(a11y, |row| {
                        button_named(row, said, (!managed, !managed, false))
                    });
                    match managed {
                        true => row.opacity(MANAGED_OPACITY),
                        false => row
                            .children(self.ring(&Stop::Permission(permission.kind), cx))
                            .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
                                panel.choose_value(permission.clone(), event.position(), cx)
                            })),
                    }
                }
                Row::Device(index) => {
                    let device = site.devices[index].clone();
                    let removable = device.removable;
                    let end = if removable {
                        End::Chevron
                    } else {
                        End::Nothing
                    };
                    let said = said(&device.name, &device.kind);
                    let row = line(
                        format!("site-device-{index}"),
                        device.glyph.glyph(),
                        device.name.clone(),
                        Some(device.kind.clone()),
                        end,
                    )
                    .when(a11y, |row| {
                        button_named(row, said, (removable, removable, false))
                    });
                    match removable {
                        false => row.opacity(MANAGED_OPACITY),
                        true => {
                            row.children(self.ring(&Stop::Device(index), cx))
                                .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
                                    panel.choose_device(index, device.clone(), event.position(), cx)
                                }))
                        }
                    }
                }
                Row::Passwords => {
                    let Some((state, _)) = passwords::state(&site.logins) else {
                        continue;
                    };
                    let said = said(PASSWORDS_NAME, &state);
                    let logins = site.logins.clone();
                    line(
                        "site-passwords".into(),
                        PASSWORDS,
                        PASSWORDS_NAME.into(),
                        Some(state),
                        End::Chevron,
                    )
                    .when(a11y, |row| button_named(row, said, (true, true, false)))
                    .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
                        panel.choose_login(logins.clone(), event.position(), cx)
                    }))
                    .children(self.ring(&Stop::Passwords, cx))
                }
            };
            if index > 0 {
                let from = ITEM_INSET + ITEM_GLYPH + ITEM_INSET;
                let line = Bounds::new(
                    point(frame.origin.x + px(from), frame.origin.y),
                    size(frame.size.width - px(from), px(0.)),
                );
                elements.push(look::hairline(&palette, line, scale).into_any_element());
            }
            elements.push(element.into_any_element());
        }
        elements
    }

    fn foot(
        &self,
        site: &Site,
        line: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        if site.reset.is_none() {
            return Vec::new();
        }
        let palette = palette::current(cx);
        let rule = Bounds::new(
            point(px(PADDING), px(line)),
            size(px(WIDTH - 2. * PADDING), px(0.)),
        );
        let row = look::pressable(
            &palette,
            "site-permissions-reset",
            foot_frame(line),
            MORE_FILL,
        )
        .when(self.a11y, |row| {
            button_named(row, RESET_NAME, (false, true, false))
        })
        .flex()
        .items_center()
        .gap(px(ITEM_INSET))
        .px(px(ITEM_INSET))
        .text_size(px(NAME_SIZE))
        .child(
            svg()
                .path(RESET)
                .flex_none()
                .size(px(ITEM_GLYPH))
                .text_color(palette.on_overlay_glyph(ITEM_GLYPH_OFF)),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(palette.on_overlay(TEXT))
                .child(RESET_NAME),
        )
        .on_click(cx.listener(|panel, _, _, cx| panel.reset(cx)))
        .children(self.ring(&Stop::Reset, cx));
        vec![
            look::hairline(&palette, rule, scale).into_any_element(),
            row.into_any_element(),
        ]
    }
}

#[derive(Clone, Copy)]
enum End {
    Nothing,
    Chevron,
    Switch(bool),
}

fn extension_frame(top: f32, index: usize) -> Bounds<Pixels> {
    let (column, line) = (index % EXTENSIONS_PER_ROW, index / EXTENSIONS_PER_ROW);
    let x = PADDING + column as f32 * (TILE_WIDTH + GAP);
    Bounds::new(
        point(px(x), px(top + line as f32 * (TILE_HEIGHT + GAP))),
        size(px(TILE_WIDTH), px(TILE_HEIGHT)),
    )
}

fn foot_frame(line: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(px(PADDING), px(line + FOOT_BELOW)),
        size(px(WIDTH - 2. * PADDING), px(FOOT_ROW)),
    )
}

impl Render for SiteControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.a11y = window.is_a11y_active();
        let root = div()
            .key_context("SiteControls")
            .track_focus(&self.focus)
            .on_action(cx.listener(|panel, _: &Close, _, cx| {
                panel.close(dismissal::Close::new(Why::Escape, By::Keyboard), cx)
            }))
            .on_action(cx.listener(|panel, _: &NextStop, _, cx| panel.key_step(true, true, cx)))
            .on_action(
                cx.listener(|panel, _: &PreviousStop, _, cx| panel.key_step(false, true, cx)),
            )
            .on_action(cx.listener(|panel, _: &StopDown, _, cx| panel.key_step(true, false, cx)))
            .on_action(cx.listener(|panel, _: &StopUp, _, cx| panel.key_step(false, false, cx)))
            .on_action(cx.listener(|panel, _: &Press, _, cx| panel.key_press(cx)))
            .on_any_mouse_down(cx.listener(|panel, _, _, cx| {
                if let Some(open) = panel.open.as_mut().filter(|open| open.keyed.is_some()) {
                    open.keyed = None;
                    cx.notify();
                }
            }))
            .on_mouse_move(|_, _, cx| crate::tooltip::moved(cx))
            .size_full()
            .font_family(crate::face::UI);
        let system = window.text_system().clone();
        if let Some(open) = self.open.as_mut() {
            if let Some(site) = open.site.as_ref() {
                let top = layout(site, open.extensions.len(), open.beak.is_some()).header;
                open.head = head(site, open.profiles.as_ref(), top, &system);
            }
        }
        let places = if crate::logging() {
            self.places()
        } else {
            Vec::new()
        };
        let Some(open) = self.open.as_mut() else {
            return root;
        };
        let Some(site) = open.site.clone() else {
            return root;
        };
        if open.shown.is_none() && window.is_visible() {
            open.shown = Some(Instant::now());
        }
        let progress = open.progress();
        let scale = crate::motion::scale(FROM_SCALE + (1. - FROM_SCALE) * progress, cx);
        let origin = open.origin();
        let moving = open.moving();
        let settling = !moving && !open.settled;
        open.settled |= settling;
        if moving {
            window.request_animation_frame();
        }
        if moving || settling {
            self.host.drew(scale, progress, origin);
        }
        if open.settled && places != open.placed {
            for place in &places {
                log!("browser: site controls {place}");
            }
            open.placed = places;
        }
        if settling {
            log!("browser: site controls settled");
        }
        if crate::logging() {
            let ids: Vec<SharedString> = (open.extensions.iter())
                .map(|each| each.id.clone())
                .collect();
            if ids != open.drawn {
                log!("browser: site controls drew extensions {}", ids.join(" "));
                open.drawn = ids;
            }
        }
        let Some(open) = self.open.as_ref() else {
            return root;
        };
        let at = layout(&site, open.extensions.len(), open.beak.is_some());
        let shape = corners(open.beak, at.height);
        let palette = palette::current(cx);
        let (overlay, rim) = (
            Float::SiteControls.fill(palette.tone),
            Level::Popover.rim_in(&palette),
        );
        let card = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut fill = PathBuilder::fill();
                card_outline::outline(&mut fill, bounds.origin, &shape, 0.);
                if let Ok(path) = fill.build() {
                    window.paint_path(path, overlay);
                }
                let mut edge = PathBuilder::stroke(px(1.));
                card_outline::outline(&mut edge, bounds.origin, &shape, 0.5);
                if let Ok(path) = edge.build() {
                    window.paint_path(path, rim);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let pixels = window.scale_factor();
        let header = self.header(open, &site, at.header, cx);
        let tiles: Vec<_> = (self.tiles(&site).into_iter().enumerate())
            .map(|(index, tile)| self.tile(index, tile, at.tiles, cx))
            .collect();
        let label_x = PADDING + HEADER_INSET;
        let site_plate = at.site_label.map(|label| {
            let mut parts = vec![
                look::label(&palette, SITE_LABEL, (label_x, label), self.a11y).into_any_element(),
            ];
            parts.extend(self.rows(&site, at.rows, pixels, cx));
            parts
        });
        let extensions_label = look::label(
            &palette,
            EXTENSIONS_LABEL,
            (label_x, at.extensions_label),
            self.a11y,
        );
        let extensions = self.extensions(open, at.extensions, cx);
        let foot = at.foot.map(|line| self.foot(&site, line, pixels, cx));
        let card = div()
            .id("site-controls")
            .relative()
            .size_full()
            .opacity(progress)
            .child(card)
            .children(header)
            .children(tiles)
            .children(site_plate.into_iter().flatten())
            .child(extensions_label)
            .children(extensions)
            .children(foot.into_iter().flatten());
        root.child(scaled(card, scale, origin))
    }
}

#[cfg(test)]
mod tests;
