use std::time::Instant;

use gpui::{
    Context, CursorStyle, Edges, Entity, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    NavigationDirection, SharedString, Stateful, WeakEntity, div, point, prelude::*, px, relative,
    rgba,
};
use woven_primitives as wp;
use wp::foundation::dismiss::{Close, DismissOn};
use wp::foundation::drag::DragSession;
use wp::foundation::overlay::{AnchorSource, FocusPolicy};
use wp::foundation::placement::{Collision, Placement};
use wp::foundation::popper::PopperOptions;
use wp::foundation::popup::Popup;

use crate::agents_row;
use crate::button::icon_button;
use crate::capsule::SpaceStep;
use crate::cell::{Cell, Glyph, Look, line, monogram, tab_icon};
use crate::glass;
use crate::icon::{Icon, icon};
use crate::layout::{self, Pt, Rect};
use crate::model::{self, Snapshot, SurfaceStyle, TabInfo};
use crate::rail::{self, OS, Os, Util, WindowButton, lerp};
use crate::tokens::{Theme, radius, size, space, text};
use crate::view::{Morph, SheetAction, TabMenu, WovenShell};

pub const NEIGHBOUR: f32 = 72.;
pub const SPLIT_MARK: f32 = 2.;
pub const SPLIT_MARK_INSET: f32 = 5.;
pub const SPLIT_MARK_END: f32 = 8.;
pub const SEP: f32 = 6.;
pub const HAIR: f32 = 0.5;
pub const JUMP_INSET: f32 = 10.;
pub const JUMP_ROW: f32 = 31.;
pub const JUMP_ROWS: usize = 8;
pub const MENU_WIDTH: f32 = 244.;
pub const MENU_ROW: f32 = 30.;
pub const MENU_PAD: f32 = 6.;
pub const MENU_OFFSET: f32 = 2.;
pub const TRAY_PAD: f32 = 8.;
pub const TRAY_HEAD: f32 = 21.;
pub const TRAY_ROW: f32 = 30.;
pub const TRAY_GAP: f32 = 3.;
pub const AGENTS: &str = "AGENTS";
pub const NEEDS_YOU: &str = "Needs you";
pub const JUMP_KEYS: &str = "⌘⇧S";
pub const JUMP_WIDTH: f32 = 236.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tray {
    Downloads,
    History,
}

impl Tray {
    pub fn title(self) -> &'static str {
        match self {
            Tray::Downloads => "Recent Downloads",
            Tray::History => "Recently Archived",
        }
    }
}

pub fn tray_card(rows: usize) -> f32 {
    let rows = rows.clamp(1, size::TRAY_ROWS) as f32;
    2. * TRAY_PAD + TRAY_HEAD + rows * (TRAY_ROW + TRAY_GAP)
}

pub fn tray_rect(rail: Rect, rows: usize, t: f32) -> Rect {
    let height = tray_card(rows);
    let foot = rail.bottom() - rail::FOOT_PAD - rail::utilities(t) - 8.;
    Rect {
        x: rail.x + rail::ROW_X,
        y: foot - height - TRAY_GAP,
        width: rail::row_width(rail.width),
        height,
    }
}

pub fn tray_rows(snapshot: &Snapshot, tray: Tray) -> usize {
    let rows = match tray {
        Tray::Downloads => snapshot.downloads.len(),
        Tray::History => snapshot.archive.len(),
    };
    rows.min(size::TRAY_ROWS)
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderPart {
    pub id: u64,
    pub name: String,
    pub current: bool,
}

pub fn header(snapshot: &Snapshot) -> Vec<HeaderPart> {
    let (before, after) = snapshot.neighbours();
    let part = |space: &model::SpaceSummary| HeaderPart {
        id: space.id,
        name: space.name.to_string(),
        current: false,
    };
    let mut parts: Vec<HeaderPart> = before.map(part).into_iter().collect();
    parts.push(HeaderPart {
        id: snapshot.space_id,
        name: snapshot.space.to_string(),
        current: true,
    });
    parts.extend(after.map(part));
    parts
}

pub const CALL_MARK: &str = "●";

pub fn listed(snapshot: &Snapshot) -> impl Iterator<Item = &TabInfo> {
    snapshot.space_pinned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitMark {
    pub first: bool,
    pub last: bool,
}

pub fn split_mark(snapshot: &Snapshot, tab: u64) -> Option<SplitMark> {
    let split = snapshot.split_of(tab)?;
    Some(SplitMark {
        first: split.first() == Some(&tab),
        last: split.last() == Some(&tab),
    })
}

pub fn agents_label(snapshot: &Snapshot) -> Option<(&'static str, Option<&'static str>)> {
    let row = agents_row::row(&snapshot.agents)?;
    Some((AGENTS, row.needs_you.then_some(NEEDS_YOU)))
}

pub fn scrubber(count: usize, current: Option<usize>) -> Option<(f32, f32)> {
    let at = current?;
    (count > 1 && at < count).then(|| {
        let width = 1. / count as f32;
        (at as f32 * width, width)
    })
}

pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

pub fn bytes(count: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if count < 1000 {
        return format!("{count} B");
    }
    let mut value = count as f64 / 1000.;
    let mut unit = 0;
    while value >= 999.5 && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    match unit > 0 && value < 9.95 {
        true => format!("{value:.1} {}", UNITS[unit]),
        false => format!("{} {}", value.round() as u64, UNITS[unit]),
    }
}

pub fn extension(name: &str) -> String {
    let found = (name.rsplit_once('.'))
        .map(|(_, extension)| extension)
        .filter(|extension| {
            (1..=4).contains(&extension.len())
                && extension.chars().all(|c| c.is_ascii_alphanumeric())
        });
    found.map_or_else(|| "FILE".to_string(), str::to_ascii_uppercase)
}

pub fn download_cue(download: &model::Download) -> String {
    if download.removed {
        return "Deleted".to_string();
    }
    match (download.progress, download.total) {
        (Some(progress), _) => format!("{}%", (progress * 100.).round() as u32),
        (None, 0) => "Finder".to_string(),
        (None, total) => bytes(total),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Pin,
    Favorite,
    MoveTo,
    MoveToWindow,
    Split,
    Duplicate,
    CopyUrl,
    Rename,
    Close,
}

pub fn menu_items(snapshot: &Snapshot, tab: u64) -> Vec<Option<MenuItem>> {
    let elsewhere = (snapshot.spaces.iter()).any(|space| space.id != snapshot.space_id);
    let beside = snapshot.selected != 0 && snapshot.selected != tab;
    let favorite = snapshot.is_favorite(tab);
    [
        (!favorite).then_some(Some(MenuItem::Pin)),
        Some(Some(MenuItem::Favorite)),
        elsewhere.then_some(Some(MenuItem::MoveTo)),
        (!snapshot.windows.is_empty()).then_some(Some(MenuItem::MoveToWindow)),
        Some(None),
        beside.then_some(Some(MenuItem::Split)),
        Some(Some(MenuItem::Duplicate)),
        Some(Some(MenuItem::CopyUrl)),
        Some(Some(MenuItem::Rename)),
        Some(None),
        Some(Some(MenuItem::Close)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn menu_label(
    item: MenuItem,
    pinned: bool,
    favorite: bool,
) -> (&'static str, Option<&'static str>) {
    match item {
        MenuItem::Pin if pinned => ("Unpin Tab", Some("⌘D")),
        MenuItem::Pin => ("Pin Tab", Some("⌘D")),
        MenuItem::Favorite if favorite => ("Remove from Favorites", None),
        MenuItem::Favorite => ("Add to Favorites", None),
        MenuItem::MoveTo => ("Move to Space ›", None),
        MenuItem::MoveToWindow => ("Move to Window ›", None),
        MenuItem::Split => ("Open in Split View", None),
        MenuItem::Duplicate => ("Duplicate Tab", None),
        MenuItem::CopyUrl => ("Copy URL", Some("⇧⌘C")),
        MenuItem::Rename => ("Rename…", None),
        MenuItem::Close => ("Close Tab", Some("⌘W")),
    }
}

pub fn menu_action(item: MenuItem, tab: u64) -> Option<SheetAction> {
    match item {
        MenuItem::Pin => Some(SheetAction::PinTab(tab)),
        MenuItem::Favorite => Some(SheetAction::FavoriteTab(tab)),
        MenuItem::MoveTo | MenuItem::MoveToWindow => None,
        MenuItem::Split => Some(SheetAction::SplitTab(tab)),
        MenuItem::Duplicate => Some(SheetAction::DuplicateTab(tab)),
        MenuItem::CopyUrl => Some(SheetAction::CopyUrl(tab)),
        MenuItem::Rename => Some(SheetAction::RenameTab(tab)),
        MenuItem::Close => Some(SheetAction::CloseTab(tab)),
    }
}

pub fn menu_height(rows: usize, seps: usize) -> f32 {
    let rows = rows as f32;
    2. * MENU_PAD + rows * MENU_ROW + (rows - 1.).max(0.) * 2. + seps as f32 * (HAIR + 8.)
}

pub fn menu_origin(viewport_height: f32, at: Pt, height: f32) -> Pt {
    let y = at.y.min(viewport_height - height - SEP).max(SEP);
    Pt::new(at.x, y)
}

#[derive(Clone)]
enum Pick {
    Act(SheetAction),
    Spaces(bool),
    Windows(bool),
}

struct MenuRow {
    id: gpui::ElementId,
    label: SharedString,
    keys: Option<&'static str>,
    pick: Pick,
}

const BACK: MouseButton = MouseButton::Navigate(NavigationDirection::Back);
const FORWARD: MouseButton = MouseButton::Navigate(NavigationDirection::Forward);
pub(crate) const WHEEL_STEP: f32 = 40.;

fn lifted(theme: &'static Theme) -> Vec<gpui::BoxShadow> {
    vec![line(theme.lift_line)]
}

fn pinned_at(placement: Placement) -> PopperOptions {
    PopperOptions {
        placement,
        side_offset: px(0.),
        collision: Collision {
            flip: false,
            shift: false,
            clamp_size: false,
            padding: Edges::all(px(0.)),
        },
        ..PopperOptions::default()
    }
}

fn glass_pop(el: Stateful<gpui::Div>, theme: &'static Theme, corner: f32) -> Stateful<gpui::Div> {
    el.occlude()
        .rounded(px(corner))
        .bg(glass::fill(theme, SurfaceStyle::Solid))
        .shadow(glass::shadows(theme))
}

fn acting(
    shell: &WeakEntity<WovenShell>,
    action: SheetAction,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let shell = shell.clone();
    move |_, _, cx| {
        let action = action.clone();
        shell.update(cx, |shell, cx| shell.act(action, cx)).ok();
    }
}

pub fn initials(name: &str) -> String {
    let letters: String = (name.split_whitespace())
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    match letters.is_empty() {
        true => "·".into(),
        false => letters,
    }
}

fn light_glyph(button: WindowButton, side: f32) -> gpui::AnyElement {
    let ink = match button {
        WindowButton::Close => 0x7A0D08FF,
        WindowButton::Minimize => 0x8F5A0CFF,
        WindowButton::Zoom => 0x0B5F1AFF,
    };
    match button {
        WindowButton::Close => icon(Icon::Close, side * 0.62, ink).into_any_element(),
        WindowButton::Minimize => div()
            .w(px(side * 0.52))
            .h(px(1.2))
            .rounded_full()
            .bg(rgba(ink))
            .into_any_element(),
        WindowButton::Zoom => icon(Icon::Expand, side * 0.62, ink).into_any_element(),
    }
}

fn system_glyph(button: WindowButton, ink: u32) -> gpui::AnyElement {
    match button {
        WindowButton::Close => icon(Icon::Close, 10., ink).into_any_element(),
        WindowButton::Minimize => div().w(px(10.)).h(px(1.)).bg(rgba(ink)).into_any_element(),
        WindowButton::Zoom => div()
            .size(px(9.))
            .border(px(1.))
            .border_color(rgba(ink))
            .rounded(px(1.5))
            .into_any_element(),
    }
}

fn light_color(button: WindowButton) -> u32 {
    match button {
        WindowButton::Close => rail::LIGHT_RED,
        WindowButton::Minimize => rail::LIGHT_YELLOW,
        WindowButton::Zoom => rail::LIGHT_GREEN,
    }
}

fn seed_beads(theme: &'static Theme, seed: Rect, radius: f32) -> gpui::Div {
    div()
        .absolute()
        .left(px(seed.x))
        .top(px(seed.y))
        .w(px(seed.width))
        .h(px(seed.height))
        .rounded(px(radius))
        .bg(rgba(theme.fill))
        .shadow(vec![line(theme.well_line)])
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .children((0..3).map(|_| div().size(px(5.)).rounded_full().bg(rgba(theme.ink3))))
}

impl WovenShell {
    pub fn step_space(&mut self, step: SpaceStep, cx: &mut Context<Self>) {
        let (before, after) = self.snapshot().neighbours();
        let to = match step {
            SpaceStep::Previous => before,
            SpaceStep::Next => after,
        };
        if let Some(id) = to.map(|space| space.id) {
            self.act(SheetAction::SwitchSpace(id), cx);
        }
    }

    fn controls_shown(&self) -> bool {
        self.snapshot().window_buttons
    }

    fn press_light(
        &self,
        button: WindowButton,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(move |shell, _, _, cx| {
            let now = wp::foundation::motion::now(cx);
            shell.press_window_button(button, now, cx)
        })
    }

    fn window_controls(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        if !self.controls_shown() {
            return None;
        }
        let wide = morph.wide();
        let seed = rail::seed(OS);
        let mark = match wide {
            true => rail::bloom(OS),
            false => seed,
        };
        noted("Window Controls");
        let probed = div()
            .absolute()
            .left(px(mark.x))
            .top(px(mark.y))
            .w(px(mark.width))
            .h(px(mark.height))
            .children(crate::probe::track(
                "woven-window-controls",
                "Window Controls",
            ));
        let layer = div()
            .id("woven-window-controls")
            .absolute()
            .left_0()
            .top_0()
            .w(px(morph.width))
            .h(px(rail::head(OS, true)))
            .group("woven-lights")
            .child(probed);
        let layer = match OS {
            Os::Mac => layer.children(
                (WindowButton::order(Os::Mac).into_iter())
                    .zip(rail::lights(morph.t))
                    .map(|(button, light)| {
                        div()
                            .id(("woven-light", button as usize))
                            .absolute()
                            .left(px(light.x))
                            .top(px(light.y))
                            .size(px(light.size))
                            .rounded_full()
                            .bg(rgba(light_color(button)))
                            .shadow(vec![line(0x00000033)])
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(wide, |light_el| {
                                light_el
                                    .child(
                                        div()
                                            .flex()
                                            .opacity(0.)
                                            .group_hover("woven-lights", |glyph| glyph.opacity(1.))
                                            .child(light_glyph(button, light.size)),
                                    )
                                    .on_click(self.press_light(button, cx))
                            })
                    }),
            ),
            Os::Windows | Os::Linux => {
                let plate = rail::bloom(OS);
                let circles = OS == Os::Linux;
                let cells =
                    (WindowButton::order(OS).into_iter())
                        .enumerate()
                        .map(|(at, button)| {
                            let at = at as f32;
                            let (x, y, w, h, corner) = match circles {
                                true => (10. + at * 28., 15., 22., 22., 11.),
                                false => (at * 38., 0., 38., 32., 0.),
                            };
                            let hot = button == WindowButton::Close && !circles;
                            div()
                                .id(("woven-light", button as usize))
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(w))
                                .h(px(h))
                                .rounded(px(corner))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(circles, |cell| cell.bg(rgba(theme.fill)))
                                .map(|cell| match hot {
                                    true => cell.hover(|cell| cell.bg(rgba(rail::WINDOWS_RED))),
                                    false => cell.hover(|cell| cell.bg(rgba(theme.fill2))),
                                })
                                .child(system_glyph(button, theme.ink2))
                                .on_click(self.press_light(button, cx))
                        });
                let permanent = div()
                    .absolute()
                    .left(px(if circles { 0. } else { plate.x }))
                    .top_0()
                    .size_full()
                    .opacity(morph.alpha())
                    .children(cells);
                let seed_radius = if circles { 8. } else { 4. };
                layer
                    .when(morph.rest() > 0., |layer| {
                        layer.child(seed_beads(theme, seed, seed_radius).opacity(morph.rest()))
                    })
                    .when(wide, |layer| layer.child(permanent))
            }
        };
        let layer = match wide {
            true => layer,
            false => layer.child(
                div()
                    .id("woven-window-seed")
                    .absolute()
                    .left(px(seed.x))
                    .top(px(seed.y))
                    .w(px(seed.width))
                    .h(px(seed.height))
                    .on_hover(cx.listener(|shell, hovered: &bool, _, cx| match *hovered {
                        true => shell.open_bloom(wp::foundation::motion::now(cx), cx),
                        false => shell.seed_left(cx),
                    }))
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.open_bloom(wp::foundation::motion::now(cx), cx)
                    })),
            ),
        };
        Some(layer)
    }

    fn corner_bloom(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Popup {
        let open = self.bloom().is_some() && self.controls_shown();
        let rect = rail::bloom(OS);
        let shell = cx.entity().downgrade();
        let (hover, closer, content) = (shell.clone(), shell.clone(), shell);
        Popup::new("woven-corner-bloom")
            .open(open)
            .anchor(AnchorSource::Point(point(px(rect.x), px(rect.y))))
            .options(pinned_at(Placement::BOTTOM_START))
            .role(gpui::Role::Group)
            .focus(FocusPolicy::Stay)
            .dismiss_on(DismissOn {
                focus_outside: false,
                ..DismissOn::POPOVER
            })
            .on_close(move |_, _, cx| {
                closer.update(cx, |shell, cx| shell.close_bloom(cx)).ok();
            })
            .surface(move |el, _, _| {
                let hover = hover.clone();
                glass_pop(el, theme, if OS == Os::Windows { 8. } else { 15. })
                    .w(px(rect.width))
                    .h(px(rect.height))
                    .on_hover(move |hovered, _, cx| {
                        let hovered = *hovered;
                        (hover.update(cx, |shell, cx| shell.bloom_hovered(hovered, cx))).ok();
                    })
            })
            .content(move |_, _, _| {
                let press = |button: WindowButton| {
                    let shell = content.clone();
                    move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                        let now = wp::foundation::motion::now(cx);
                        (shell.update(cx, |shell, cx| shell.press_window_button(button, now, cx)))
                            .ok();
                    }
                };
                let marked = crate::probe::track("woven-corner-bloom", "Window Controls");
                let row = div()
                    .id("woven-corner-bloom-row")
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .children(marked);
                let row = match OS {
                    Os::Mac => row.px(px(12.)).gap(px(8.)).children(
                        WindowButton::order(Os::Mac).into_iter().map(|button| {
                            div()
                                .id(("woven-bloom", button as usize))
                                .size(px(rail::LIGHT))
                                .rounded_full()
                                .bg(rgba(light_color(button)))
                                .shadow(vec![line(0x00000033)])
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(light_glyph(button, rail::LIGHT))
                                .on_click(press(button))
                        }),
                    ),
                    Os::Windows => {
                        row.children(WindowButton::order(Os::Windows).into_iter().map(|button| {
                            let hot = button == WindowButton::Close;
                            div()
                                .id(("woven-bloom", button as usize))
                                .w(px(38.))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .map(|cell| match hot {
                                    true => cell.hover(|cell| cell.bg(rgba(rail::WINDOWS_RED))),
                                    false => cell.hover(|cell| cell.bg(rgba(theme.fill2))),
                                })
                                .child(system_glyph(button, theme.ink))
                                .on_click(press(button))
                        }))
                    }
                    Os::Linux => row.px(px(9.)).gap(px(6.)).children(
                        WindowButton::order(Os::Linux).into_iter().map(|button| {
                            div()
                                .id(("woven-bloom", button as usize))
                                .size(px(22.))
                                .rounded_full()
                                .bg(rgba(theme.fill))
                                .hover(|cell| cell.bg(rgba(theme.fill2)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(system_glyph(button, theme.ink))
                                .on_click(press(button))
                        }),
                    ),
                };
                row.into_any_element()
            })
    }

    fn toggle(
        &self,
        theme: &'static Theme,
        top: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = match self.expanded() {
            true => "Collapse Sidebar",
            false => "Expand Sidebar",
        };
        noted(label);
        let button = div()
            .id("woven-sheet-pin")
            .relative()
            .children(crate::probe::track("woven-sheet-pin", label))
            .size(px(rail::TOGGLE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .hover(|button| button.bg(rgba(theme.fill)))
            .child(icon(Icon::Sidebar, 15., theme.ink2))
            .on_click(cx.listener(|shell, _, _, cx| shell.toggle_rail(cx)));
        div()
            .absolute()
            .left(px(rail::TOGGLE_X))
            .top(px(top))
            .child(button)
    }

    fn space_steps(&self, el: Stateful<gpui::Div>, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        el.on_mouse_down(
            BACK,
            cx.listener(|shell, _, _, cx| shell.step_space(SpaceStep::Previous, cx)),
        )
        .on_mouse_down(
            FORWARD,
            cx.listener(|shell, _, _, cx| shell.step_space(SpaceStep::Next, cx)),
        )
    }

    fn space_header(
        &self,
        theme: &'static Theme,
        morph: Morph,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let alpha = morph.alpha();
        if alpha <= 0. {
            return None;
        }
        let parts = header(self.snapshot());
        let last = parts.len().saturating_sub(1);
        let open = self.jump().is_some();
        let wide = morph.wide();
        let chip = &self.chip;
        let row = div()
            .id("woven-space-row")
            .absolute()
            .left(px(rail::HEADER_X))
            .top(px(top))
            .w(px((morph.width - rail::HEADER_X - 10.).max(0.)))
            .h(px(rail::TOGGLE))
            .opacity(alpha)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(rgba(theme.ink3))
            .whitespace_nowrap()
            .children(parts.into_iter().enumerate().map(|(at, part)| {
                let id = part.id;
                let entry = div().id(("woven-space-header", at)).min_w_0();
                let entry = match part.current {
                    true => entry
                        .relative()
                        .when(wide, |entry| {
                            entry
                                .children(crate::probe::track(
                                    "woven-space-chip",
                                    part.name.clone(),
                                ))
                                .child(chip.track())
                        })
                        .flex_none()
                        .h(px(26.))
                        .px(px(9.))
                        .rounded(px(8.))
                        .bg(rgba(match open {
                            true => theme.fill2,
                            false => theme.fill,
                        }))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(theme.ink))
                        .child(part.name)
                        .child(icon(Icon::ChevronDown, 10., theme.ink3))
                        .on_click(cx.listener(|shell, _, _, cx| shell.find_space(cx))),
                    false => entry
                        .flex_shrink(1.)
                        .max_w(px(NEIGHBOUR))
                        .truncate()
                        .hover(|entry| entry.text_color(rgba(theme.ink2)))
                        .child(part.name)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.act(SheetAction::SwitchSpace(id), cx)
                        })),
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(entry)
                    .when(at < last, |entry| entry.child("·"))
            }));
        Some(self.space_steps(row, cx))
    }

    fn space_mark(
        &self,
        theme: &'static Theme,
        morph: Morph,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let rest = morph.rest();
        if rest <= 0. {
            return None;
        }
        let snapshot = self.snapshot();
        let name = snapshot.space.to_string();
        let letters = initials(&name);
        let wide = morph.wide();
        let mark = div()
            .id("woven-space-chip")
            .relative()
            .when(!wide, |mark| {
                mark.children(crate::probe::track("woven-space-chip", name.clone()))
                    .child(self.chip.track())
            })
            .size(px(rail::TOGGLE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .when(self.jump().is_some(), |mark| mark.bg(rgba(theme.fill)))
            .hover(|mark| mark.bg(rgba(theme.fill)))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(theme.ink))
            .child(letters)
            .on_click(cx.listener(|shell, _, _, cx| shell.find_space(cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|shell, _, _, cx| {
                    cx.stop_propagation();
                    shell.step_space(SpaceStep::Next, cx)
                }),
            )
            .on_scroll(cx.listener(|shell, event: &gpui::ScrollEvent, _, cx| {
                let delta = f32::from(event.delta.pixel_delta(px(16.)).y);
                if let Some(step) = shell.wheel_space(delta) {
                    shell.step_space(step, cx)
                }
            }));
        let mark = self.space_steps(mark, cx);
        let spaces: Vec<u64> = snapshot.spaces.iter().map(|space| space.id).collect();
        let current = spaces.iter().position(|id| *id == snapshot.space_id);
        let shown = pager(spaces.len(), current);
        let dots = shown.map(|(from, to)| {
            div()
                .absolute()
                .left(px(rail::TOGGLE_X))
                .top(px(top + 37.))
                .w(px(rail::TOGGLE))
                .h(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .children((from..to).map(|at| {
                    let id = spaces[at];
                    let on = Some(at) == current;
                    div()
                        .id(("woven-pager", at))
                        .h(px(4.))
                        .w(px(if on { 12. } else { 4. }))
                        .rounded_full()
                        .bg(rgba(if on { theme.ink2 } else { theme.ink4 }))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.act(SheetAction::SwitchSpace(id), cx)
                        }))
                }))
        });
        Some(
            div()
                .absolute()
                .left_0()
                .top_0()
                .size_full()
                .opacity(rest)
                .child(
                    div()
                        .absolute()
                        .left(px(rail::TOGGLE_X))
                        .top(px(top + 4.))
                        .child(mark),
                )
                .children(dots),
        )
    }

    fn head(&self, theme: &'static Theme, morph: Morph, cx: &mut Context<Self>) -> gpui::Div {
        let top = rail::head(OS, self.controls_shown());
        let height = top + rail::TOGGLE + rail::space_block(morph.t);
        let below = top + rail::TOGGLE;
        div()
            .flex_none()
            .relative()
            .w_full()
            .h(px(height))
            .children(self.window_controls(theme, morph, cx))
            .child(self.toggle(theme, top, cx))
            .children(self.space_header(theme, morph, top, cx))
            .children(self.space_mark(theme, morph, below, cx))
            .when(morph.alpha() > 0., |head| {
                head.child(
                    rule(theme, morph.width)
                        .absolute()
                        .top(px(below + 7.))
                        .opacity(morph.alpha()),
                )
            })
    }

    fn menu_opener(
        &self,
        tab: u64,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(move |shell, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            let at = Pt::new(event.position.x.into(), event.position.y.into());
            shell.open_menu(tab, at, cx)
        })
    }

    fn tab_cell(
        &self,
        theme: &'static Theme,
        tab: &TabInfo,
        width: f32,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let id = tab.id;
        let look = match tab.id == self.snapshot().selected {
            true => Look::Lifted,
            false => Look::Plain,
        };
        let icon = match self.snapshot().favicon(tab.id) {
            Some(favicon) => Glyph::Image(favicon),
            None => model::monogram(&tab.title).into(),
        };
        let cell = Cell::new(
            ("woven-sheet-tab", tab.id),
            theme,
            width,
            icon,
            SharedString::from(tab.title.to_string()),
        )
        .look(look)
        .keyed(self.snapshot().keyed == Some(id))
        .reveal(morph.alpha());
        let cell = match self.snapshot().on_call(id) {
            true => cell.cue(CALL_MARK, theme.signal),
            false => cell,
        };
        let cell = cell
            .on_press(
                cx.listener(move |shell, event: &gpui::MouseDownEvent, _, _| {
                    shell.press(
                        id,
                        Pt::new(event.position.x.into(), event.position.y.into()),
                    )
                }),
            )
            .on_close(cx.listener(move |shell, _, _, cx| shell.act(SheetAction::CloseTab(id), cx)))
            .on_click(self.select(tab.id));
        let mark = split_mark(self.snapshot(), id).map(|mark| {
            div()
                .absolute()
                .left(px(-SPLIT_MARK_INSET))
                .w(px(SPLIT_MARK))
                .top(px(if mark.first { SPLIT_MARK_END } else { 0. }))
                .bottom(px(if mark.last {
                    SPLIT_MARK_END
                } else {
                    -rail::ROW_GAP
                }))
                .rounded(px(SPLIT_MARK))
                .bg(rgba(theme.ink4))
        });
        div()
            .id(("woven-sheet-row", tab.id))
            .flex_none()
            .relative()
            .child(cell)
            .children(mark)
            .on_mouse_down(MouseButton::Right, self.menu_opener(id, cx))
    }

    fn favorites(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let anchors: Vec<TabInfo> = self.snapshot().anchors().cloned().collect();
        if anchors.is_empty() {
            return None;
        }
        let grid = rail::grid(morph.width, morph.t);
        let count = anchors.len();
        let alpha = morph.alpha();
        let cells = anchors.iter().enumerate().map(|(at, tab)| {
            let id = tab.id;
            let rect = grid.cell_rect_in(at, count);
            let selected = tab.id == self.snapshot().selected;
            let keyed = self.snapshot().keyed == Some(tab.id);
            let favorite: gpui::ElementId = ("woven-favorite", tab.id).into();
            let probed = crate::probe::track_id(&favorite, tab.title.clone());
            noted(&tab.title);
            let cell = div()
                .id(favorite)
                .relative()
                .children(probed)
                .w(px(rect.width))
                .h(px(rect.height))
                .pl(px(grid.inset))
                .flex()
                .items_center()
                .gap(px(8.))
                .overflow_hidden()
                .rounded(px(lerp(6., 9., morph.t)))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(theme.ink))
                .map(|cell| match selected {
                    true => cell.bg(rgba(theme.lift)),
                    false => cell.hover(|cell| cell.bg(rgba(theme.fill))),
                })
                .map(|cell| {
                    let mut shadows = match selected {
                        true => lifted(theme),
                        false => Vec::new(),
                    };
                    if keyed {
                        shadows.push(crate::skin::ring_shadow(theme.ink));
                    }
                    cell.when(!shadows.is_empty(), |cell| cell.shadow(shadows))
                })
                .child(tab_icon(
                    theme,
                    grid.icon,
                    self.snapshot().favicon(tab.id),
                    model::monogram(&tab.title),
                ))
                .when(alpha > 0., |cell| {
                    cell.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .opacity(alpha)
                            .child(tab.title.to_string()),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |shell, event: &MouseDownEvent, _, _| {
                        shell.press(
                            id,
                            Pt::new(event.position.x.into(), event.position.y.into()),
                        )
                    }),
                )
                .on_mouse_down(MouseButton::Right, self.menu_opener(id, cx))
                .on_click(self.select(tab.id));
            div()
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .child(cell)
        });
        Some(
            div()
                .flex_none()
                .relative()
                .w_full()
                .h(px(grid.total(anchors.len())))
                .children(cells),
        )
    }

    fn label(theme: &'static Theme, words: &'static str) -> gpui::Div {
        noted(words);
        div()
            .flex_none()
            .pt(px(4.))
            .pb(px(3.))
            .px(px(8.))
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgba(theme.ink3))
            .child(words)
    }

    fn agents(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let (words, needs) = agents_label(self.snapshot())?;
        let rows = self.agents_foot(theme, morph, cx)?;
        let alpha = morph.alpha();
        let label = (alpha > 0.).then(|| {
            let needs = needs.filter(|_| self.handoff().is_none());
            noted("New Agent");
            let add = div()
                .id("woven-new-agent")
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .hover(|button| button.bg(rgba(theme.fill)))
                .child(icon(Icon::Plus, 12., theme.ink2))
                .on_click(cx.listener(|shell, _, _, cx| shell.act(SheetAction::NewAgent, cx)));
            Self::label(theme, words)
                .px(px(rail::ROW_X + 8.))
                .opacity(alpha)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when_some(needs, |label, needs| {
                            noted(needs);
                            label.child(
                                div()
                                    .text_size(px(text::CUE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(theme.signal))
                                    .child(needs),
                            )
                        })
                        .child(add),
                )
        });
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .children(label)
                .child(rows),
        )
    }

    fn tabs(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let snapshot = self.snapshot().clone();
        let width = rail::row_width(morph.width);
        let alpha = morph.alpha();
        let indent = space::CELL_PAD * alpha;
        let folders = snapshot
            .folders
            .iter()
            .map(|folder| {
                let id = folder.id;
                let children: Vec<Stateful<gpui::Div>> = match folder.open {
                    true => (snapshot.in_folder(folder))
                        .map(|tab| self.tab_cell(theme, tab, width - indent, morph, cx))
                        .collect(),
                    false => Vec::new(),
                };
                let cell = div().id(("woven-folder-row", id)).flex_none().child(
                    Cell::new(
                        ("woven-folder", id),
                        theme,
                        width,
                        Icon::Folder,
                        folder.name.to_string(),
                    )
                    .keyed(snapshot.keyed == Some(id))
                    .reveal(alpha)
                    .cue(folder.tabs.len().to_string(), theme.ink3)
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.act(SheetAction::ToggleFolder(id), cx)
                    })),
                );
                div()
                    .flex()
                    .flex_col()
                    .gap(px(rail::ROW_GAP))
                    .child(cell)
                    .child(
                        div()
                            .pl(px(indent))
                            .flex()
                            .flex_col()
                            .gap(px(rail::ROW_GAP))
                            .children(children),
                    )
            })
            .collect::<Vec<_>>();
        let open: Vec<Stateful<gpui::Div>> = (snapshot.today())
            .map(|tab| self.tab_cell(theme, tab, width, morph, cx))
            .collect();
        let pinned: Vec<Stateful<gpui::Div>> = listed(&snapshot)
            .map(|tab| self.tab_cell(theme, tab, width, morph, cx))
            .collect();
        noted("New Tab");
        let new_tab = div().id("woven-new-tab-row").flex_none().child(
            Cell::new("woven-new-tab", theme, width, Icon::Plus, "New Tab")
                .look(Look::Quiet)
                .keyed(snapshot.keyed == Some(model::NEW_TAB))
                .reveal(alpha)
                .cue("⌘T", theme.ink3)
                .on_click(cx.listener(|shell, _, _, cx| shell.act(SheetAction::NewTab, cx))),
        );
        let favorites = snapshot.anchors().next().is_some();
        let shelf = !pinned.is_empty() || !folders.is_empty();
        let empty_space = !shelf && open.is_empty() && !favorites;
        div()
            .id("woven-open-tabs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(rail::ROW_X))
            .flex()
            .flex_col()
            .gap(px(rail::ROW_GAP))
            .when(favorites && shelf, |list| {
                list.child(hairline(theme).my(px(3.)))
            })
            .children(pinned)
            .children(folders)
            .when(favorites || shelf, |list| {
                list.child(hairline(theme).my(px(3.)))
            })
            .child(new_tab)
            .children(open)
            .when(empty_space && alpha > 0., |list| {
                list.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .px(px(space::CARD_PAD))
                        .pb(px(32.))
                        .opacity(alpha)
                        .whitespace_nowrap()
                        .child(
                            div()
                                .text_size(px(text::LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(theme.ink3))
                                .child("No open tabs"),
                        )
                        .child(
                            div()
                                .text_size(px(text::CUE))
                                .text_color(rgba(theme.ink4))
                                .child("Press ⌘T to search or open a page"),
                        ),
                )
            })
    }

    fn now_card(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let alpha = morph.alpha();
        if alpha <= 0. {
            return None;
        }
        let download = self.snapshot().active_download().cloned();
        let media = self.snapshot().media.clone();
        if download.is_none() && media.is_none() {
            return None;
        }
        let line_row = |id: &'static str| {
            div()
                .id(id)
                .h(px(size::CELL - 4.))
                .px(px(space::PILL_PAD))
                .flex()
                .items_center()
                .gap(px(space::CELL_GAP))
                .rounded(px(radius::CELL))
                .text_size(px(text::LABEL))
                .text_color(rgba(theme.ink))
        };
        let download =
            download.map(|download| {
                let id = download.id;
                line_row("woven-now-download")
                    .hover(|row| row.bg(rgba(theme.fill)))
                    .child(file_badge(theme, &download.name, 24., 18., 8.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(download.name.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(text::CUE))
                            .text_color(rgba(theme.ink3))
                            .child(download_cue(&download)),
                    )
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.act(SheetAction::OpenDownload(id), cx)
                    }))
            });
        let media = media.map(|media| {
            let tab = media.tab;
            let (shape, label) = match media.playing {
                true => (Icon::Pause, "Pause"),
                false => (Icon::Play, "Play"),
            };
            line_row("woven-now-media")
                .child(icon_button("woven-now-play", theme, shape, label).on_press(
                    cx.listener(move |shell, _, _, cx| shell.act(SheetAction::PlayPause(tab), cx)),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(media.title.to_string()),
                )
        });
        Some(
            div()
                .flex_none()
                .mt(px(space::FOOT))
                .mx(px(rail::ROW_X))
                .p(px(4.))
                .opacity(alpha)
                .flex()
                .flex_col()
                .gap(px(space::LIST_GAP))
                .rounded(px(radius::CARD))
                .bg(rgba(theme.well))
                .shadow(vec![line(theme.well_line)])
                .children(download)
                .children(media),
        )
    }

    fn utility(
        &self,
        theme: &'static Theme,
        util: Util,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let at = rail::utility(util, morph.width, morph.t);
        let tray = match util {
            Util::Downloads => Some(Tray::Downloads),
            Util::History => Some(Tray::History),
            Util::Stage | Util::Settings => None,
        };
        let (shape, label) = match util {
            Util::Downloads => (Icon::Download, "Downloads"),
            Util::History => (Icon::History, "History"),
            Util::Stage => (Icon::Spaces, "Stage Overview"),
            Util::Settings => (Icon::Settings, "Settings"),
        };
        let button = foot_button(
            util.id(),
            theme,
            shape,
            label,
            tray.is_some() && self.tray() == tray,
        );
        let place = div().absolute().left(px(at.x)).top(px(at.y));
        match tray {
            Some(tray) => place.child(
                button
                    .on_mouse_move(cx.listener(move |shell, event: &MouseMoveEvent, _, cx| {
                        let at = Pt::new(event.position.x.into(), event.position.y.into());
                        shell.foot_hovered(tray, at, Instant::now(), cx)
                    }))
                    .on_click(cx.listener(move |shell, event: &gpui::ClickEvent, _, cx| {
                        let at = Pt::new(event.position().x.into(), event.position().y.into());
                        shell.toggle_tray(tray, at, Instant::now(), cx)
                    }))
                    .into_any_element(),
            ),
            None => {
                let action = match util {
                    Util::Stage => SheetAction::StageOverview,
                    _ => SheetAction::Settings,
                };
                let button = button
                    .on_click(cx.listener(move |shell, _, _, cx| shell.act(action.clone(), cx)));
                place.child(button.into_any_element())
            }
        }
    }

    fn utilities(&self, theme: &'static Theme, morph: Morph, cx: &mut Context<Self>) -> gpui::Div {
        let alpha = morph.alpha();
        let scrubber = (alpha > 0.).then(|| {
            div()
                .absolute()
                .left(px((morph.width - rail::SCRUB_W) / 2.))
                .bottom_0()
                .opacity(alpha)
                .child(self.scrubber_bar(theme, cx))
        });
        div()
            .flex_none()
            .relative()
            .w_full()
            .h(px(rail::utilities(morph.t)))
            .mb(px(rail::FOOT_PAD))
            .children(Util::ALL.map(|util| self.utility(theme, util, morph, cx)))
            .children(scrubber)
    }

    fn scrubber_bar(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let snapshot = self.snapshot();
        let current = (snapshot.spaces.iter()).position(|space| space.id == snapshot.space_id);
        let spaces: Vec<u64> = snapshot.spaces.iter().map(|space| space.id).collect();
        let thumb = scrubber(spaces.len(), current);
        div()
            .id("woven-scrubber")
            .flex_none()
            .relative()
            .w(px(rail::SCRUB_W))
            .h(px(size::FOOT_ICON))
            .flex()
            .items_center()
            .when_some(thumb, |bar, (start, width)| {
                bar.child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(size::SCRUBBER))
                        .rounded_full()
                        .bg(rgba(theme.fill2))
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(relative(start))
                                .w(relative(width))
                                .rounded_full()
                                .bg(rgba(theme.ink)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .children(spaces.into_iter().enumerate().map(|(at, id)| {
                            div()
                                .id(("woven-scrub", at))
                                .flex_1()
                                .h_full()
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    shell.act(SheetAction::SwitchSpace(id), cx)
                                }))
                        })),
                )
            })
    }

    fn tray_rows_of(
        &self,
        theme: &'static Theme,
        tray: Tray,
        shell: &WeakEntity<WovenShell>,
    ) -> gpui::Div {
        let snapshot = self.snapshot();
        let rows: Vec<gpui::AnyElement> = match tray {
            Tray::Downloads => (snapshot.downloads.iter().take(size::TRAY_ROWS))
                .map(|download| {
                    tray_row(
                        theme,
                        ("woven-tray-download", download.id),
                        download.name.to_string(),
                    )
                    .child(file_badge(theme, &download.name, 24., 18., 8.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(download.name.to_string()),
                    )
                    .child(cue(theme, download_cue(download)))
                    .on_click(acting(shell, SheetAction::OpenDownload(download.id)))
                    .into_any_element()
                })
                .collect(),
            Tray::History => (snapshot.archive.iter().take(size::TRAY_ROWS))
                .map(|entry| {
                    tray_row(theme, ("woven-tray-closed", entry.tab), entry.title.clone())
                        .child(monogram(theme, size::ICON, model::monogram(&entry.title)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(entry.title.clone()),
                        )
                        .child(cue(theme, host_of(&entry.url).to_string()))
                        .on_click(acting(shell, SheetAction::Reopen(entry.tab)))
                        .into_any_element()
                })
                .collect(),
        };
        let empty = rows.is_empty();
        let (empty_icon, empty_text, all_action) = match tray {
            Tray::Downloads => (Icon::Download, "No downloads yet", SheetAction::Downloads),
            Tray::History => (
                Icon::History,
                "No recently closed tabs",
                SheetAction::History,
            ),
        };
        noted(tray.title());
        div()
            .flex()
            .flex_col()
            .gap(px(TRAY_GAP))
            .child(
                div()
                    .id("woven-tray-all")
                    .h(px(TRAY_HEAD))
                    .px(px(6.))
                    .pb(px(2.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(theme.ink))
                            .child(tray.title()),
                    )
                    .child(
                        div()
                            .text_color(rgba(theme.ink3))
                            .hover(|all| all.text_color(rgba(theme.ink2)))
                            .child("Click for all ›"),
                    )
                    .on_click(acting(shell, all_action)),
            )
            .when(empty, |panel| {
                panel.child(
                    div()
                        .h(px(TRAY_ROW))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(rgba(theme.ink3))
                        .child(icon(empty_icon, 14., theme.ink4))
                        .child(empty_text),
                )
            })
            .children(rows)
    }

    fn tray_inline(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let tray = self.tray().filter(|_| morph.wide())?;
        let rect = self.tray_rect(tray);
        let shell = cx.entity().downgrade();
        Some(
            div()
                .id("woven-tray")
                .occlude()
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.width))
                .p(px(TRAY_PAD))
                .opacity(morph.alpha())
                .rounded(px(15.))
                .bg(rgba(theme.lift))
                .shadow(glass::pill_shadows(theme))
                .child(self.tray_rows_of(theme, tray, &shell)),
        )
    }

    fn tray_popover(&self, theme: &'static Theme, morph: Morph, cx: &mut Context<Self>) -> Popup {
        let tray = self.tray().filter(|_| !morph.wide());
        let shell = cx.entity().downgrade();
        let anchor = tray.map_or(Pt::new(rail::POP_X, 0.), |tray| {
            let icon = self.foot_rect(tray);
            Pt::new(rail::POP_X, icon.bottom())
        });
        let (hover, closer, content) = (shell.clone(), shell.clone(), shell);
        Popup::new("woven-tray-pop")
            .open(tray.is_some())
            .anchor(AnchorSource::Point(point(px(anchor.x), px(anchor.y))))
            .options(pinned_at(Placement::TOP_START))
            .role(gpui::Role::Group)
            .focus(FocusPolicy::Stay)
            .dismiss_on(DismissOn {
                focus_outside: false,
                ..DismissOn::POPOVER
            })
            .on_close(move |_, _, cx| {
                (closer.update(cx, |shell, cx| {
                    shell.tray_hovered(false, cx);
                    shell.close_tray(cx)
                }))
                .ok();
            })
            .surface(move |el, _, _| {
                let hover = hover.clone();
                glass_pop(el, theme, 15.)
                    .w(px(rail::POP_W))
                    .p(px(TRAY_PAD))
                    .on_hover(move |hovered, _, cx| {
                        let hovered = *hovered;
                        (hover.update(cx, |shell, cx| shell.tray_hovered(hovered, cx))).ok();
                    })
            })
            .content(move |_, _, cx| {
                let marked = crate::probe::track("woven-tray", "Tray");
                let rows = (content.upgrade()).and_then(|shell| {
                    let shell = shell.read(cx);
                    (shell.tray()).map(|tray| shell.tray_rows_of(theme, tray, &content))
                });
                div()
                    .relative()
                    .children(marked)
                    .children(rows)
                    .into_any_element()
            })
    }

    fn jump_rows(
        &self,
        theme: &'static Theme,
        shell: &WeakEntity<WovenShell>,
    ) -> Option<gpui::Div> {
        let jump = self.jump()?;
        let total = self.snapshot().spaces.len();
        let current = self.snapshot().space_id;
        let (words, ink): (SharedString, u32) = match jump.query.is_empty() {
            true => (format!("Jump to Space ({total})…").into(), theme.ink3),
            false => (format!("{}|", jump.query).into(), theme.ink),
        };
        let at = jump.at;
        let rows: Vec<Stateful<gpui::Div>> = (jump.matches(self.snapshot()).into_iter())
            .enumerate()
            .skip((at + 1).saturating_sub(JUMP_ROWS))
            .take(JUMP_ROWS)
            .map(|(row, space)| {
                let id = space.id;
                noted(&space.name);
                let tabs = match space.tabs.len() {
                    1 => "1 tab".to_string(),
                    tabs => format!("{tabs} tabs"),
                };
                let on = row == at;
                let pick = shell.clone();
                div()
                    .id(("woven-jump", row))
                    .flex_none()
                    .h(px(JUMP_ROW))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(radius::CELL))
                    .text_size(px(12.5))
                    .map(|cell| match on {
                        true => cell
                            .bg(rgba(theme.lift))
                            .shadow(lifted(theme))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(theme.ink)),
                        false => cell
                            .text_color(rgba(theme.ink2))
                            .hover(|cell| cell.bg(rgba(theme.fill))),
                    })
                    .when(id == current, |cell| cell.font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(space.name.to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(rgba(theme.ink3))
                            .child(tabs),
                    )
                    .on_click(move |_, _, cx| {
                        (pick.update(cx, |shell, cx| {
                            shell.close_jump(true, cx);
                            shell.act(SheetAction::SwitchSpace(id), cx);
                        }))
                        .ok();
                    })
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .h(px(JUMP_ROW))
                .px(px(9.))
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(rgba(theme.ink3))
                .child("No Spaces match")
        });
        noted("Jump to Space");
        noted("+ New Space");
        let new_space = shell.clone();
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(3.))
                .children(crate::probe::track("woven-jump", "Jump to Space"))
                .child(
                    div()
                        .flex_none()
                        .h(px(32.))
                        .px(px(10.))
                        .rounded(px(9.))
                        .bg(rgba(theme.fill))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(12.))
                        .text_color(rgba(ink))
                        .child(icon(Icon::Search, 12., theme.ink3))
                        .child(div().flex_1().min_w_0().truncate().child(words))
                        .child(
                            div()
                                .flex_none()
                                .font_family("Menlo")
                                .text_size(px(10.5))
                                .text_color(rgba(theme.ink3))
                                .child(JUMP_KEYS),
                        ),
                )
                .child(
                    div()
                        .id("woven-jump-list")
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .children(rows)
                        .children(empty),
                )
                .child(
                    div()
                        .id("woven-jump-new")
                        .flex_none()
                        .mt(px(3.))
                        .pt(px(4.))
                        .pb(px(2.))
                        .px(px(8.))
                        .border_t(px(HAIR))
                        .border_color(rgba(theme.hair))
                        .text_size(px(11.))
                        .text_color(rgba(theme.ink3))
                        .hover(|new| new.text_color(rgba(theme.ink2)))
                        .child("+ New Space")
                        .on_click(move |_, _, cx| {
                            (new_space.update(cx, |shell, cx| {
                                shell.close_jump(true, cx);
                                shell.act(SheetAction::NewSpace, cx);
                            }))
                            .ok();
                        }),
                ),
        )
    }

    fn jump_popover(&self, theme: &'static Theme, morph: Morph, cx: &mut Context<Self>) -> Popup {
        let shell = cx.entity().downgrade();
        let top = rail::head(OS, self.controls_shown()) + rail::TOGGLE;
        let at = match morph.wide() {
            true => Pt::new(JUMP_INSET, top + 4.),
            false => Pt::new(rail::POP_X, top + 4.),
        };
        let width = match morph.wide() {
            true => (morph.width - 2. * JUMP_INSET).max(JUMP_WIDTH),
            false => JUMP_WIDTH,
        };
        let (closer, keys, content) = (shell.clone(), shell.clone(), shell);
        Popup::new("woven-jump-pop")
            .open(self.jump().is_some())
            .anchor(AnchorSource::Point(point(px(at.x), px(at.y))))
            .options(pinned_at(Placement::BOTTOM_START))
            .role(gpui::Role::Dialog)
            .focus(FocusPolicy::Take)
            .also_inside(self.chip.clone())
            .dismiss_on(DismissOn {
                focus_outside: false,
                ..DismissOn::POPOVER
            })
            .on_close(move |_, _, cx| {
                closer
                    .update(cx, |shell, cx| shell.close_jump(true, cx))
                    .ok();
            })
            .surface(move |el, _, _| {
                let keys = keys.clone();
                glass_pop(el, theme, 16.)
                    .w(px(width))
                    .p(px(8.))
                    .on_key_down(move |event: &gpui::KeyDownEvent, _, cx| {
                        (keys.update(cx, |shell, cx| {
                            shell.handle_jump_key(event, cx);
                        }))
                        .ok();
                    })
            })
            .content(move |_, _, cx| {
                let rows =
                    (content.upgrade()).and_then(|shell| shell.read(cx).jump_rows(theme, &content));
                div().children(rows).into_any_element()
            })
    }

    fn menu_rows(&self, menu: TabMenu) -> Vec<Option<MenuRow>> {
        let snapshot = self.snapshot();
        let tab = menu.tab;
        let favorite = snapshot.is_favorite(tab);
        let pinned = !favorite && (snapshot.tabs.iter()).any(|each| each.id == tab && each.pinned);
        let row = |id: gpui::ElementId, label: String, keys, pick| {
            Some(MenuRow {
                id,
                label: label.into(),
                keys,
                pick,
            })
        };
        if menu.spaces {
            let back = Pick::Spaces(false);
            let spaces = (snapshot.spaces.iter())
                .filter(|space| space.id != snapshot.space_id)
                .map(|space| {
                    let pick = Pick::Act(SheetAction::MoveTab(tab, space.id));
                    let id = ("woven-menu-space", space.id).into();
                    row(id, space.name.to_string(), None, pick)
                });
            return [
                row(
                    "woven-menu-back".into(),
                    "‹ Move to Space".into(),
                    None,
                    back,
                ),
                None,
            ]
            .into_iter()
            .chain(spaces)
            .collect();
        }
        if menu.windows {
            let windows = (snapshot.windows.iter()).map(|window| {
                let pick = Pick::Act(SheetAction::MoveTabToWindow(tab, window.id));
                let id = ("woven-menu-window", window.id).into();
                row(id, window.space.to_string(), None, pick)
            });
            return [
                row(
                    "woven-menu-back".into(),
                    "‹ Move to Window".into(),
                    None,
                    Pick::Windows(false),
                ),
                None,
            ]
            .into_iter()
            .chain(windows)
            .collect();
        }
        (menu_items(snapshot, tab).into_iter().enumerate())
            .map(|(at, item)| {
                let item = item?;
                let (label, keys) = menu_label(item, pinned, favorite);
                let opens = match item {
                    MenuItem::MoveToWindow => Pick::Windows(true),
                    _ => Pick::Spaces(true),
                };
                let pick = menu_action(item, tab).map_or(opens, Pick::Act);
                row(("woven-menu", at).into(), label.into(), keys, pick)
            })
            .collect()
    }

    fn tab_menu(
        &self,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> wp::overlays::context_menu::ContextMenu {
        let rows = self
            .menu()
            .map_or_else(Vec::new, |menu| self.menu_rows(menu));
        let seps = rows.iter().filter(|row| row.is_none()).count();
        let at = self.menu().map(|menu| {
            let origin = menu_origin(morph.height, menu.at, menu_height(rows.len() - seps, seps));
            gpui::point(px(origin.x), px(origin.y - MENU_OFFSET))
        });
        let marks = (rows.iter().flatten())
            .map(|row| {
                noted(&row.label);
                (row.id.clone(), row.label.clone())
            })
            .collect();
        let shell = cx.entity().downgrade();
        crate::skin::context_menu("woven-tab-menu", theme, marks, move |menu, _, _| {
            (rows.iter()).fold(menu, |menu, row| {
                let Some(row) = row else {
                    return menu.separator();
                };
                let (shell, pick) = (shell.clone(), row.pick.clone());
                let item = wp::overlays::menu::MenuItem::new(row.id.to_string(), row.label.clone())
                    .close_on_select(matches!(pick, Pick::Act(_)))
                    .on_select(move |_, _, cx| {
                        let pick = pick.clone();
                        (shell.update(cx, |shell, cx| match pick {
                            Pick::Act(action) => shell.act(action, cx),
                            Pick::Spaces(spaces) => shell.menu_spaces(spaces, cx),
                            Pick::Windows(windows) => shell.menu_windows(windows, cx),
                        }))
                        .ok();
                    });
                menu.item(match row.keys {
                    Some(keys) => item.shortcut(keys),
                    None => item,
                })
            })
        })
        .open_at(at)
        .on_close(cx.listener(|shell, _: &Close, _, cx| shell.close_menu(cx)))
    }

    fn resize_handle(
        &self,
        theme: &'static Theme,
        morph: Morph,
        session: Entity<DragSession>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let dragging = session.read(cx).active();
        let shell = cx.entity().downgrade();
        let (moved, ended) = (shell.clone(), shell);
        let strip = div()
            .id("woven-rail-resize")
            .absolute()
            .top_0()
            .right_0()
            .w(px(rail::GRIP))
            .h(px(morph.height))
            .cursor(CursorStyle::ResizeLeftRight)
            .group("woven-rail-grip")
            .children(crate::probe::track("woven-rail-resize", "Resize Sidebar"))
            .child(
                div()
                    .absolute()
                    .right(px(1.5))
                    .top(px((morph.height - 28.) / 2.))
                    .w(px(3.))
                    .h(px(28.))
                    .rounded_full()
                    .bg(rgba(theme.ink4))
                    .opacity(if dragging { 1. } else { 0. })
                    .group_hover("woven-rail-grip", |pill| pill.opacity(1.)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, _, _| shell.resize_started()),
            )
            .on_click(cx.listener(|shell, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    shell.toggle_rail(cx)
                }
            }));
        wp::foundation::drag::scrub_with_end(
            strip,
            session,
            std::rc::Rc::new(move |delta, _, cx| {
                let dx = f32::from(delta.x);
                moved.update(cx, |shell, cx| shell.resize_by(dx, cx)).ok();
            }),
            Some(std::rc::Rc::new(move |_, _, cx| {
                ended.update(cx, |shell, cx| shell.release_rail(cx)).ok();
            })),
        )
    }

    pub(crate) fn rail(
        &self,
        theme: &'static Theme,
        morph: Morph,
        session: Entity<DragSession>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let surface = layout::rail(morph.width, morph.height);
        let style = self.snapshot().surface;
        let head = self.head(theme, morph, cx);
        let favorites = self.favorites(theme, morph, cx);
        let tabs = self.tabs(theme, morph, cx);
        let now = self.now_card(theme, morph, cx);
        let agents = self.agents(theme, morph, cx);
        let utilities = self.utilities(theme, morph, cx);
        let tray = self.tray_inline(theme, morph, cx);
        let resize = self.resize_handle(theme, morph, session, cx);
        let grid_gap = rail::lerp(5., 7., morph.t);
        div()
            .id("woven-sheet")
            .absolute()
            .left_0()
            .top_0()
            .w(px(surface.rect.width))
            .h(px(surface.rect.height))
            .overflow_hidden()
            .when(glass::translucent(style), |rail| {
                rail.child(glass::plate(0., glass::dark(theme)))
            })
            .bg(glass::fill(theme, style))
            .flex()
            .flex_col()
            .child(head)
            .when_some(favorites, |rail, favorites| {
                rail.child(favorites)
                    .child(div().flex_none().h(px(grid_gap)))
            })
            .child(tabs)
            .children(now)
            .when_some(agents, |rail, agents| {
                rail.child(div().flex_none().h(px(rail::ROW_GAP)))
                    .child(div().px(px(rail::ROW_X)).child(agents))
            })
            .child(rule(theme, morph.width).my(px(rail::lerp(7., 8., morph.t))))
            .child(utilities)
            .children(tray)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .w(px(HAIR))
                    .h(px(morph.height))
                    .bg(rgba(theme.hair)),
            )
            .child(resize)
            .child(self.corner_bloom(theme, cx))
            .child(self.tray_popover(theme, morph, cx))
            .child(self.jump_popover(theme, morph, cx))
            .child(self.tab_menu(theme, morph, cx))
    }
}

pub fn pager(count: usize, current: Option<usize>) -> Option<(usize, usize)> {
    const SHOWN: usize = 5;
    if count < 2 {
        return None;
    }
    let at = current.unwrap_or(0).min(count - 1);
    let from = at
        .saturating_sub(SHOWN / 2)
        .min(count.saturating_sub(SHOWN));
    Some((from, (from + SHOWN).min(count)))
}

fn rule(theme: &'static Theme, width: f32) -> gpui::Div {
    let inset = rail::lerp(
        12.,
        11.,
        crate::chrome::progress(width, width.max(crate::chrome::EXPANDED)),
    );
    div()
        .flex_none()
        .ml(px(inset))
        .w(px((width - 2. * inset).max(0.)))
        .h(px(HAIR))
        .bg(rgba(theme.hair))
}

fn hairline(theme: &'static Theme) -> gpui::Div {
    div()
        .flex_none()
        .h(px(HAIR))
        .mx(px(5.))
        .bg(rgba(theme.hair))
}

fn cue(theme: &'static Theme, words: String) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(11.))
        .text_color(rgba(theme.ink3))
        .child(words)
}

fn foot_button(
    id: impl Into<gpui::ElementId>,
    theme: &'static Theme,
    shape: Icon,
    label: &'static str,
    on: bool,
) -> Stateful<gpui::Div> {
    noted(label);
    let id = id.into();
    let probed = crate::probe::track_id(&id, label);
    div()
        .id(id)
        .relative()
        .children(probed)
        .flex_none()
        .size(px(size::FOOT_ICON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .map(|button| match on {
            true => button
                .bg(rgba(theme.lift))
                .shadow(lifted(theme))
                .child(icon(shape, 14., theme.ink)),
            false => button
                .hover(|button| button.bg(rgba(theme.fill)))
                .child(icon(shape, 14., theme.ink3)),
        })
}

pub(crate) fn noted(label: &str) {
    #[cfg(test)]
    crate::button::BUILT.with_borrow_mut(|built| built.push(label.to_string()));
    #[cfg(not(test))]
    let _ = label;
}

fn tray_row(
    theme: &'static Theme,
    id: impl Into<gpui::ElementId>,
    label: String,
) -> Stateful<gpui::Div> {
    noted(&label);
    div()
        .id(id)
        .h(px(TRAY_ROW))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(radius::CELL))
        .hover(|row| row.bg(rgba(theme.fill)))
        .text_size(px(12.))
        .text_color(rgba(theme.ink2))
}

pub fn progress(theme: &'static Theme, progress: Option<f32>, top: f32) -> gpui::Div {
    let done = progress.unwrap_or(1.).clamp(0., 1.);
    div()
        .mt(px(top))
        .h(px(3.))
        .rounded_full()
        .overflow_hidden()
        .bg(rgba(theme.fill2))
        .child(div().h_full().w(relative(done)).bg(rgba(theme.ink)))
}

pub fn file_badge(
    theme: &'static Theme,
    name: &str,
    width: f32,
    height: f32,
    words: f32,
) -> gpui::Div {
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(rgba(theme.fill2))
        .text_size(px(words))
        .font_weight(FontWeight::BOLD)
        .text_color(rgba(theme.ink2))
        .child(extension(name))
}

pub fn badge(theme: &'static Theme, words: &'static str) -> impl IntoElement {
    div()
        .flex_none()
        .h(px(size::BADGE - 4.))
        .min_w(px(size::ICON + 8.))
        .px(px(3.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::KEYCAP))
        .bg(rgba(theme.fill2))
        .text_size(px(text::BADGE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(theme.ink2))
        .child(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SpaceSummary;

    fn rail(width: f32) -> Rect {
        crate::layout::rail(width, 900.).rect
    }

    fn tab(id: u64, url: &str, pinned: bool) -> TabInfo {
        TabInfo {
            id,
            title: "Tab".into(),
            url: url.into(),
            pinned,
        }
    }

    #[test]
    fn the_open_tray_sits_inside_the_column_just_above_the_footer() {
        for width in [220., 260., 360.] {
            let rail = rail(width);
            let foot = rail::utility_rect(Util::Downloads, width, rail.height, 1.);
            for rows in [0, 1, 3, 40] {
                let tray = tray_rect(rail, rows, 1.);
                assert!(tray.bottom() < foot.y, "{width} {rows}");
                assert!(foot.y - tray.bottom() <= 16., "no wide gap to cross");
                assert!(tray.x >= rail.x && tray.right() <= rail.right());
                assert_eq!(tray.height, tray_card(rows));
            }
            assert_eq!(
                tray_rect(rail, 40, 1.),
                tray_rect(rail, size::TRAY_ROWS, 1.)
            );
        }
    }

    #[test]
    fn the_collapsed_popover_floats_past_the_hairline_beside_its_icon() {
        let rail = rail(crate::chrome::COLLAPSED);
        let icon = rail::utility_rect(Util::History, rail.width, rail.height, 0.);
        let pop = rail::popover(icon, tray_card(3));
        assert_eq!((pop.x, pop.width), (rail::POP_X, rail::POP_W));
        assert!(pop.x > rail.right(), "it sits over the page, not the rail");
        assert!(
            pop.bottom() >= icon.y && pop.y <= icon.bottom(),
            "it stands beside the icon"
        );
    }

    #[test]
    fn the_space_monogram_takes_two_initials() {
        assert_eq!(initials("Nordic Bank"), "NB");
        assert_eq!(initials("acme"), "A");
        assert_eq!(initials("Meridian Health Group"), "MH");
        assert_eq!(initials("  "), "·");
    }

    #[test]
    fn the_pager_keeps_five_dots_around_the_current_space() {
        assert_eq!(pager(1, Some(0)), None);
        assert_eq!(pager(3, Some(1)), Some((0, 3)));
        assert_eq!(pager(9, Some(0)), Some((0, 5)));
        assert_eq!(pager(9, Some(4)), Some((2, 7)));
        assert_eq!(pager(9, Some(8)), Some((4, 9)));
    }

    #[test]
    fn the_agents_section_says_needs_you_only_when_one_does() {
        use crate::model::{AgentState, AgentSummary};
        let mut snapshot = Snapshot::default();
        assert_eq!(agents_label(&snapshot), None);
        snapshot.agents = vec![AgentSummary::new("a", "Claude", AgentState::Working)];
        assert_eq!(agents_label(&snapshot), Some(("AGENTS", None)));
        snapshot.agents[0].state = AgentState::Handoff;
        assert_eq!(agents_label(&snapshot), Some(("AGENTS", Some("Needs you"))));
    }

    #[test]
    fn every_favorite_sits_in_the_grid_and_only_space_pins_are_listed() {
        let snapshot = Snapshot {
            tabs: (1..=7)
                .map(|id| tab(id, "https://p.example", true))
                .collect(),
            favorites: vec![1, 2, 3, 4, 5],
            ..Default::default()
        };
        let grid: Vec<u64> = snapshot.anchors().map(|tab| tab.id).collect();
        assert_eq!(grid, [1, 2, 3, 4, 5]);
        let ids: Vec<u64> = listed(&snapshot).map(|tab| tab.id).collect();
        assert_eq!(ids, [6, 7], "the fifth Favorite is not listed as a pin");
    }

    #[test]
    fn the_tab_menu_lists_move_to_window_only_with_another_window_open() {
        use crate::model::WindowSummary;
        let mut snapshot = Snapshot {
            tabs: vec![tab(1, "https://a.example", false)],
            selected: 1,
            space_id: 1,
            spaces: vec![SpaceSummary::named(1, "Home")],
            ..Default::default()
        };
        let has = |snapshot: &Snapshot| {
            (menu_items(snapshot, 1).into_iter()).any(|item| item == Some(MenuItem::MoveToWindow))
        };
        assert!(!has(&snapshot), "one window has nowhere to move to");
        snapshot.windows.push(WindowSummary {
            id: 7,
            space: "Work".into(),
        });
        assert!(has(&snapshot));
        assert_eq!(
            menu_label(MenuItem::MoveToWindow, false, false).0,
            "Move to Window ›"
        );
        assert_eq!(
            menu_action(MenuItem::MoveToWindow, 1),
            None,
            "it opens the list"
        );
    }

    #[test]
    fn a_folded_split_segment_carries_the_calls_mark_like_any_row() {
        let snapshot = Snapshot {
            splits: vec![vec![2, 3]],
            calling: vec![3],
            ..Default::default()
        };
        assert!(split_mark(&snapshot, 3).is_some(), "it is a split segment");
        assert!(snapshot.on_call(3));
        assert!(!snapshot.on_call(2));
    }

    #[test]
    fn split_rows_are_marked_from_their_first_pane_to_their_last() {
        let snapshot = Snapshot {
            splits: vec![vec![2, 3, 4], vec![9]],
            ..Default::default()
        };
        let mark = |tab| split_mark(&snapshot, tab).map(|mark| (mark.first, mark.last));
        assert_eq!(mark(2), Some((true, false)));
        assert_eq!(mark(3), Some((false, false)));
        assert_eq!(mark(4), Some((false, true)));
        assert_eq!(mark(9), None, "a lone pane is no split");
        assert_eq!(mark(1), None);
    }

    #[test]
    fn the_header_names_the_neighbours_around_the_current_space() {
        let snapshot = Snapshot {
            space: "Nordic Bank".into(),
            space_id: 2,
            spaces: vec![
                SpaceSummary::named(1, "Acme"),
                SpaceSummary::named(2, "Nordic Bank"),
                SpaceSummary::named(3, "Meridian"),
            ],
            ..Default::default()
        };
        let parts = header(&snapshot);
        let words: Vec<&str> = parts.iter().map(|part| part.name.as_str()).collect();
        assert_eq!(words.join(" · "), "Acme · Nordic Bank · Meridian");
        assert_eq!(parts.iter().filter(|part| part.current).count(), 1);
        assert!(parts[1].current);
        let alone = Snapshot {
            space: "Solo".into(),
            ..Default::default()
        };
        assert_eq!(header(&alone).len(), 1, "one Space shows just its name");
    }

    #[test]
    fn the_scrubber_places_its_thumb_by_position_and_hides_for_one_space() {
        assert_eq!(scrubber(1, Some(0)), None);
        assert_eq!(scrubber(4, None), None);
        assert_eq!(scrubber(4, Some(2)), Some((0.5, 0.25)));
        let (start, width) = scrubber(25, Some(24)).unwrap();
        assert!(
            (start + width - 1.).abs() < 1e-5,
            "the last Space ends the bar"
        );
    }

    #[test]
    fn sizes_read_like_finder_and_badges_name_the_extension() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(142_000), "142 KB");
        assert_eq!(bytes(1_100_000), "1.1 MB");
        assert_eq!(bytes(12_000_000), "12 MB");
        assert_eq!(bytes(48_400_000), "48 MB");
        assert_eq!(bytes(2_300_000_000), "2.3 GB");
        assert_eq!(extension("Woven-2.0.0-arm64.dmg"), "DMG");
        assert_eq!(extension("benchmark-4789.csv"), "CSV");
        assert_eq!(extension("README"), "FILE");
        assert_eq!(extension("archive.backup-old"), "FILE");
        let done = model::Download {
            total: 142_000,
            ..Default::default()
        };
        assert_eq!(download_cue(&done), "142 KB");
        assert_eq!(download_cue(&model::Download::default()), "Finder");
        let running = model::Download {
            progress: Some(0.68),
            ..Default::default()
        };
        assert_eq!(download_cue(&running), "68%");
        let gone = model::Download {
            total: 142_000,
            removed: true,
            ..Default::default()
        };
        assert_eq!(download_cue(&gone), "Deleted");
    }

    #[test]
    fn the_tab_menu_offers_split_and_move_only_where_they_mean_something() {
        let mut snapshot = Snapshot {
            tabs: vec![
                tab(1, "https://a.example", false),
                tab(2, "https://b.example", true),
            ],
            selected: 1,
            space_id: 1,
            spaces: vec![SpaceSummary::named(1, "Home")],
            ..Default::default()
        };
        let labels = |snapshot: &Snapshot, tab: u64, pinned: bool| -> Vec<&'static str> {
            let favorite = snapshot.is_favorite(tab);
            (menu_items(snapshot, tab).into_iter())
                .map(|item| item.map_or("-", |item| menu_label(item, pinned, favorite).0))
                .collect()
        };
        assert_eq!(
            labels(&snapshot, 1, false),
            [
                "Pin Tab",
                "Add to Favorites",
                "-",
                "Duplicate Tab",
                "Copy URL",
                "Rename…",
                "-",
                "Close Tab"
            ]
        );
        snapshot.spaces.push(SpaceSummary::named(2, "Work"));
        assert_eq!(
            labels(&snapshot, 2, true),
            [
                "Unpin Tab",
                "Add to Favorites",
                "Move to Space ›",
                "-",
                "Open in Split View",
                "Duplicate Tab",
                "Copy URL",
                "Rename…",
                "-",
                "Close Tab"
            ]
        );
        assert_eq!(
            menu_action(MenuItem::Close, 2),
            Some(SheetAction::CloseTab(2))
        );
        assert_eq!(
            menu_action(MenuItem::CopyUrl, 2),
            Some(SheetAction::CopyUrl(2))
        );
        assert_eq!(
            menu_action(MenuItem::Rename, 2),
            Some(SheetAction::RenameTab(2))
        );
        assert_eq!(menu_action(MenuItem::MoveTo, 2), None);
        snapshot.favorites = vec![2];
        assert_eq!(
            labels(&snapshot, 2, true),
            [
                "Remove from Favorites",
                "Move to Space ›",
                "-",
                "Open in Split View",
                "Duplicate Tab",
                "Copy URL",
                "Rename…",
                "-",
                "Close Tab"
            ],
            "a Favorite is not a Space pin"
        );
    }

    #[test]
    fn the_tab_menu_opens_at_the_pointer_and_stays_on_screen() {
        let height = menu_height(6, 2);
        let at = menu_origin(900., Pt::new(30., 880.), height);
        assert_eq!(at.x, 30., "it may run past the rail over the page");
        assert!(at.y + height <= 900. - SEP);
        let near = menu_origin(900., Pt::new(40., 200.), height);
        assert_eq!((near.x, near.y), (40., 200.));
    }

    #[test]
    fn the_tray_card_holds_its_rows() {
        assert_eq!(tray_card(0), tray_card(1));
        assert_eq!(tray_card(3), 16. + 21. + 3. * 33.);
    }
}
