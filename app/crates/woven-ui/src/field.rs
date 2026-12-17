use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent, PathBuilder,
    Render, SharedString, Window, canvas, div, point, prelude::*, px, rgba,
};
use woven_primitives as wp;
use woven_primitives::prelude::{Key, Primitive};
use woven_text_input::{Colors, TextInput};

use crate::cell::tab_icon;
use crate::glass;
use crate::icon::{Icon, icon};
use crate::layout::Rect;
use crate::model::{self, Favicon, SurfaceStyle, TabInfo, Tier};
use crate::tokens::{Theme, radius, size, space, text};
use crate::view::theme_of;

pub const CHIPS: usize = 6;
pub const MENU_WIDTH: f32 = 240.;
pub const SUGGESTIONS: usize = 6;
pub const TREFOIL: f32 = 38.;
pub const TREFOIL_GAP: f32 = 29.;
pub const SEND: f32 = 34.;
pub const SEND_DIM: f32 = 0.28;
pub const BAR_LEFT: f32 = 18.;
pub const BAR_RIGHT: f32 = 8.;
pub const BAR_GAP: f32 = 10.;
pub const BAR_GLYPH: f32 = 13.;
pub const SEGMENTS: f32 = 32.;
pub const SEGMENT: f32 = 26.;
pub const SEGMENT_TEXT: f32 = 12.;
pub const KEY_TEXT: f32 = 10.5;
pub const CHIP: f32 = 28.;
pub const COMPOSER_DOCK: f32 = CHIP + 6.;
pub const CHIP_GAP: f32 = 8.;
pub const CHIPS_GAP: f32 = 30.;
pub const COMPOSER_GAP: f32 = 7.;
pub const PANEL_GAP: f32 = 10.;
pub const SUGGESTION_ROW: f32 = 33.;
pub const SUGGESTION_PAD: f32 = 7.;
pub const SUGGESTION_RADIUS: f32 = 18.;
pub const ADDRESS_TOP: f32 = 12.;
pub const SCRIM_ADDRESS: u32 = 0x00000038;
pub const SCRIM_NEW_TAB: u32 = 0x00000061;
pub const PLACEHOLDER: &str = "Search or enter address…";
pub const PRIVATE_TITLE: &str = "Private Window";
pub const PRIVATE_COPY: &str = "Pages opened here leave no history or cookies when closed. Agents are off by default in Private windows and never see Private tabs.";
pub const PRIVATE_TILE: f32 = 46.;
pub const PRIVATE_GAP: f32 = 16.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldMode {
    #[default]
    Search,
    Ask,
}

impl FieldMode {
    pub const ALL: [FieldMode; 2] = [FieldMode::Search, FieldMode::Ask];

    pub fn toggled(self) -> FieldMode {
        match self {
            FieldMode::Search => FieldMode::Ask,
            FieldMode::Ask => FieldMode::Search,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FieldMode::Search => "Search",
            FieldMode::Ask => "Ask",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            FieldMode::Search => Icon::Search,
            FieldMode::Ask => Icon::Ask,
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            FieldMode::Search => PLACEHOLDER,
            FieldMode::Ask => "Ask an agent to do something",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    NewTab,
    EmptySpace,
    Address,
    Tabs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldAnchor {
    Center,
    Top,
}

impl Placement {
    pub fn anchor(self) -> FieldAnchor {
        match self {
            Placement::NewTab | Placement::EmptySpace => FieldAnchor::Center,
            Placement::Address | Placement::Tabs => FieldAnchor::Top,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldCommand {
    SendToT3Code,
    SwitchTab(u64),
    OpenMatch(u64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pub title: Arc<str>,
    pub url: Arc<str>,
    pub command: Option<FieldCommand>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelChoice {
    pub provider: Arc<str>,
    pub id: Arc<str>,
    pub label: Arc<str>,
    pub efforts: Vec<Effort>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Effort {
    Auto,
    Off,
    Minimal,
    Low,
    #[default]
    Medium,
    High,
    ExtraHigh,
    Max,
}

impl Effort {
    pub const PREFERENCES: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Auto];

    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "none" => Self::Off,
            "minimal" => Self::Minimal,
            "low" => Self::Low,
            "medium" => Self::Medium,
            "high" => Self::High,
            "xhigh" => Self::ExtraHigh,
            "max" => Self::Max,
            _ => return None,
        })
    }

    pub fn code(self) -> Option<&'static str> {
        Some(match self {
            Self::Auto => return None,
            Self::Off => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::ExtraHigh => "xhigh",
            Self::Max => "max",
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Default",
            Self::Off => "None",
            Self::Minimal => "Minimal",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::ExtraHigh => "Extra high",
            Self::Max => "Max",
        }
    }

    pub fn supported<'a>(levels: impl IntoIterator<Item = &'a str>) -> Vec<Self> {
        let mut supported = Vec::new();
        for effort in levels.into_iter().filter_map(Self::from_code) {
            if !supported.contains(&effort) {
                supported.push(effort);
            }
        }
        if !supported.is_empty() {
            supported.push(Self::Auto);
        }
        supported
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pill {
    Model,
    Effort,
    Tier,
}

pub const PILLS: [Pill; 3] = [Pill::Model, Pill::Effort, Pill::Tier];

pub fn tier_label(tier: Tier) -> &'static str {
    match tier {
        Tier::Look => "Read only",
        Tier::Work => "Guard",
        Tier::Full => "Full access",
    }
}

pub fn provider_color(provider: &str) -> Option<u32> {
    let provider = provider.to_lowercase();
    match () {
        _ if provider.contains("claude") || provider.contains("anthropic") => Some(0xD97757FF),
        _ if provider.contains("codex") || provider.contains("openai") => Some(0x10A37FFF),
        _ => None,
    }
}

pub fn scrim(placement: Placement) -> Option<u32> {
    match placement {
        Placement::Tabs => Some(SCRIM_ADDRESS),
        Placement::NewTab | Placement::EmptySpace | Placement::Address => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Composer {
    pub model: usize,
    pub effort: Effort,
    pub tier: Tier,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Submit {
    Search(String),
    Ask {
        prompt: String,
        model: ModelChoice,
        effort: Effort,
        tier: Tier,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComposerState {
    pub models: Vec<ModelChoice>,
    pub composer: Composer,
    pub menu: Option<Pill>,
}

impl ComposerState {
    pub fn new(models: Vec<ModelChoice>, composer: Composer) -> Self {
        let mut state = Self {
            models,
            composer,
            menu: None,
        };
        state.reconcile_effort();
        state
    }

    pub fn efforts(&self) -> &[Effort] {
        self.model().map_or(&[], |m| m.efforts.as_slice())
    }

    pub fn reconcile_effort(&mut self) {
        if !self.efforts().contains(&self.composer.effort) {
            self.composer.effort = Effort::Auto;
        }
    }

    pub fn model(&self) -> Option<&ModelChoice> {
        self.models.get(self.composer.model)
    }

    pub fn label(&self, pill: Pill) -> String {
        match pill {
            Pill::Model => (self.model()).map_or_else(
                || {
                    if self.models.is_empty() {
                        "Connect a provider".into()
                    } else {
                        "Choose a model".into()
                    }
                },
                |model| model.label.to_string(),
            ),
            Pill::Effort => self.composer.effort.label().into(),
            Pill::Tier => tier_label(self.composer.tier).into(),
        }
    }

    pub fn options(&self, pill: Pill) -> Vec<(String, String)> {
        match pill {
            Pill::Model => (self.models.iter())
                .map(|model| (model.label.to_string(), model.provider.to_string()))
                .collect(),
            Pill::Effort => (self.efforts().iter())
                .map(|effort| (effort.label().into(), String::new()))
                .collect(),
            Pill::Tier => (Tier::ALL.iter())
                .map(|tier| (tier_label(*tier).into(), tier.label().into()))
                .collect(),
        }
    }

    pub fn chosen(&self, pill: Pill) -> usize {
        let effort = self.composer.effort;
        let tier = self.composer.tier;
        match pill {
            Pill::Model => self.composer.model,
            Pill::Effort => self
                .efforts()
                .iter()
                .position(|e| *e == effort)
                .unwrap_or(0),
            Pill::Tier => Tier::ALL.iter().position(|t| *t == tier).unwrap_or(0),
        }
    }

    pub fn toggle(&mut self, pill: Pill) {
        if self.options(pill).is_empty() {
            self.menu = None;
            return;
        }
        self.menu = match self.menu == Some(pill) {
            true => None,
            false => Some(pill),
        };
    }

    pub fn choose(&mut self, pill: Pill, at: usize) -> bool {
        let chosen = match pill {
            Pill::Model => (at < self.models.len()).then(|| {
                self.composer.model = at;
                self.reconcile_effort();
            }),
            Pill::Effort => self
                .efforts()
                .get(at)
                .copied()
                .map(|effort| self.composer.effort = effort),
            Pill::Tier => Tier::ALL.get(at).map(|tier| self.composer.tier = *tier),
        };
        self.menu = None;
        chosen.is_some()
    }
}

pub fn submit(mode: FieldMode, typed: &str, composer: &ComposerState) -> Option<Submit> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    match mode {
        FieldMode::Search => Some(Submit::Search(typed.into())),
        FieldMode::Ask => Some(Submit::Ask {
            prompt: typed.into(),
            model: composer.model()?.clone(),
            effort: composer.composer.effort,
            tier: composer.composer.tier,
        }),
    }
}

pub fn can_send(mode: FieldMode, typed: &str, composer: &ComposerState) -> bool {
    submit(mode, typed, composer).is_some()
}

pub fn frame(
    anchor: FieldAnchor,
    viewport_width: f32,
    viewport_height: f32,
    page_left: f32,
    pill_top: f32,
) -> Rect {
    let page = (viewport_width - page_left).max(0.);
    let width = (page - 2. * space::FIELD_PAD).clamp(0., size::FIELD_WIDTH);
    let y = match anchor {
        FieldAnchor::Top => pill_top,
        FieldAnchor::Center => ((viewport_height - size::FIELD) / 2.).max(space::TOP),
    };
    Rect {
        x: page_left + (page - width) / 2.,
        y,
        width,
        height: size::FIELD,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldAction {
    Submit(Submit),
    Dismiss,
    OpenPinned(u64),
    ConnectProvider,
    AddContext,
    Command(FieldCommand),
}

pub trait FieldHost {
    fn field(&self, action: FieldAction, cx: &mut App);
}

pub struct OneField {
    host: Rc<dyn FieldHost>,
    input: Entity<TextInput>,
    mode: FieldMode,
    placement: Placement,
    composer: ComposerState,
    pinned: Vec<TabInfo>,
    favicons: HashMap<u64, Favicon>,
    suggestions: Vec<Suggestion>,
    picked: Option<usize>,
    surface: SurfaceStyle,
    private: bool,
    focus_handle: FocusHandle,
}

pub const KNOT_STROKE: f32 = 12. / 85.;
pub const KNOT_GAP: f32 = 10.5 / 85.;
const KNOT_SPAN: f32 = 6.4;
const KNOT_STEPS: usize = 180;

fn knot_point(t: f32) -> [f32; 2] {
    let x = t.sin() + 2. * (2. * t).sin();
    let y = t.cos() - 2. * (2. * t).cos();
    [x / KNOT_SPAN, -y / KNOT_SPAN]
}

fn crossing(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Option<[f32; 2]> {
    let cross = |u: [f32; 2], v: [f32; 2]| u[0] * v[1] - u[1] * v[0];
    let r = [b[0] - a[0], b[1] - a[1]];
    let q = [d[0] - c[0], d[1] - c[1]];
    let denominator = cross(r, q);
    if denominator.abs() < 1e-9 {
        return None;
    }
    let ac = [c[0] - a[0], c[1] - a[1]];
    let t = cross(ac, q) / denominator;
    let u = cross(ac, r) / denominator;
    ((0. ..1.).contains(&t) && (0. ..1.).contains(&u)).then(|| [a[0] + t * r[0], a[1] + t * r[1]])
}

pub fn knot_strands() -> Vec<Vec<[f32; 2]>> {
    let n = KNOT_STEPS;
    let points: Vec<[f32; 2]> = (0..n)
        .map(|step| knot_point(step as f32 * std::f32::consts::TAU / n as f32))
        .collect();
    let segment = |i: usize| (points[i], points[(i + 1) % n]);
    let mut crossings: Vec<(usize, usize, [f32; 2])> = Vec::new();
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let ((a, b), (c, d)) = (segment(i), segment(j));
            let Some(at) = crossing(a, b, c, d) else {
                continue;
            };
            let seen = (crossings.iter())
                .any(|(.., p)| (p[0] - at[0]).abs() + (p[1] - at[1]).abs() < 1e-3);
            if !seen {
                crossings.push((i, j, at));
            }
        }
    }
    let mut passes: Vec<(usize, [f32; 2])> = (crossings.iter())
        .flat_map(|&(i, j, at)| [(i, at), (j, at)])
        .collect();
    passes.sort_by_key(|(index, _)| *index);
    let unders: Vec<(usize, [f32; 2])> = passes.iter().skip(1).step_by(2).copied().collect();
    let reach = n / 12;
    let near = |index: usize| {
        let p = points[index];
        (unders.iter()).any(|&(at, u)| {
            let apart = index.abs_diff(at).min(n - index.abs_diff(at));
            apart <= reach && ((p[0] - u[0]).powi(2) + (p[1] - u[1]).powi(2)).sqrt() < KNOT_GAP
        })
    };
    let Some(start) = (0..n).find(|&i| near(i)) else {
        return vec![points];
    };
    let mut strands = Vec::new();
    let mut strand = Vec::new();
    for step in 0..=n {
        let index = (start + step) % n;
        let point = points[index];
        match near(index) {
            true if !strand.is_empty() => strands.push(std::mem::take(&mut strand)),
            true => {}
            false => strand.push(point),
        }
    }
    if !strand.is_empty() {
        strands.push(strand);
    }
    strands
}

static STRANDS: std::sync::LazyLock<Vec<Vec<[f32; 2]>>> = std::sync::LazyLock::new(knot_strands);

pub fn knot(color: u32, side: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let side = f32::from(bounds.size.width);
            let centre = (side / 2., side / 2. + side * 0.05);
            for strand in STRANDS.iter() {
                let points: Vec<_> = (strand.iter())
                    .map(|[x, y]| {
                        point(
                            bounds.origin.x + px(centre.0 + x * side),
                            bounds.origin.y + px(centre.1 + y * side),
                        )
                    })
                    .collect();
                let mut builder = PathBuilder::stroke(px(KNOT_STROKE * side));
                builder.add_polygon(&points, false);
                if let Ok(path) = builder.build() {
                    window.paint_path(path, rgba(color));
                }
            }
        },
    )
    .flex_none()
    .size(px(side))
}

fn keycap(theme: &Theme, keys: &'static str) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(3.))
        .rounded(px(6.))
        .bg(rgba(theme.fill2))
        .font_family(text::MONO)
        .text_size(px(KEY_TEXT))
        .text_color(rgba(theme.ink3))
        .child(keys)
}

type Pick = Rc<dyn Fn(FieldMode, &mut Window, &mut App)>;

fn segments(
    theme: &Theme,
    picked: FieldMode,
    pick: Option<Pick>,
    probe: &'static str,
) -> gpui::Div {
    modes(div(), theme).children(FieldMode::ALL.into_iter().map(|mode| {
        mode_face(theme, mode, mode == picked, probe)
            .id(("woven-field-mode", mode as usize))
            .when_some(pick.clone(), |segment, pick| {
                segment
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        pick(mode, window, cx);
                    })
            })
    }))
}

fn modes<E: Styled>(el: E, theme: &Theme) -> E {
    el.flex_none()
        .h(px(SEGMENTS))
        .p(px((SEGMENTS - SEGMENT) / 2.))
        .flex()
        .items_center()
        .gap(px(2.))
        .rounded(px(SEGMENTS / 2.))
        .bg(rgba(theme.fill))
        .text_size(px(SEGMENT_TEXT))
}

fn mode_face(theme: &Theme, mode: FieldMode, on: bool, probe: &'static str) -> gpui::Div {
    div()
        .relative()
        .children(crate::probe::track_with(|| {
            let id = format!("{probe}-mode-{}", mode.label().to_lowercase());
            (id, mode.label())
        }))
        .h(px(SEGMENT))
        .px(px(11.))
        .flex()
        .items_center()
        .rounded(px(SEGMENT / 2.))
        .font_weight(match on {
            true => FontWeight::SEMIBOLD,
            false => FontWeight::MEDIUM,
        })
        .text_color(rgba(match on {
            true => theme.ink,
            false => theme.ink3,
        }))
        .when(on, |segment| {
            segment.bg(rgba(theme.lift)).shadow(glass::lifted(theme))
        })
        .child(mode.label())
}

fn send_button(theme: &Theme, ready: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id("woven-field-send")
        .relative()
        .children(crate::probe::track("field-send", "Send"))
        .flex_none()
        .size(px(SEND))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(SEND / 2.))
        .bg(rgba(theme.button))
        .text_color(rgba(theme.button_ink))
        .text_size(px(text::LABEL))
        .font_weight(FontWeight::BOLD)
        .when(!ready, |send| send.opacity(SEND_DIM))
        .child("↩")
}

fn bar(theme: &'static Theme) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(size::FIELD))
        .pl(px(BAR_LEFT))
        .pr(px(BAR_RIGHT))
        .flex()
        .items_center()
        .gap(px(BAR_GAP))
        .rounded(px(17.))
        .bg(rgba(theme.lift))
        .shadow(glass::lifted(theme))
}

fn mode_toggle(
    theme: &'static Theme,
    picked: FieldMode,
    input: FocusHandle,
    change: impl Fn(FieldMode, &mut App) + 'static,
) -> impl IntoElement {
    let control = FieldMode::ALL.into_iter().fold(
        wp::controls::SegmentedControl::new("woven-field-modes")
            .unstyled()
            .label("Mode"),
        |control, mode| control.item(mode.label(), mode.label()),
    );
    control
        .value(Some(Key::from(picked.label())))
        .style_root(move |el, _, _, _| {
            let input = input.clone();
            modes(el, theme)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    window.focus(&input, cx);
                })
        })
        .style_part(
            wp::controls::SegmentedControlPart::Item,
            move |el, _, _, _| {
                crate::skin::ring(el.flex_none().rounded(px(SEGMENT / 2.)), theme.ink)
                    .focus_from_keys_only()
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
            },
        )
        .render_item(move |snap, _, _| {
            let mode = (snap.item.as_ref())
                .and_then(|item| FieldMode::ALL.into_iter().find(|m| *item.key == *m.label()));
            match (mode, &snap.item) {
                (Some(mode), Some(item)) => {
                    mode_face(theme, mode, item.selected, "field").into_any_element()
                }
                _ => gpui::Empty.into_any_element(),
            }
        })
        .on_change(move |key, _, cx| {
            let mode = FieldMode::ALL.into_iter().find(|m| **key == *m.label());
            if let Some(mode) = mode {
                change(mode, cx);
            }
        })
}

pub fn send_control(theme: &'static Theme, ready: bool) -> wp::controls::Button {
    let control = crate::skin::button("woven-field-send", theme.ink, px(SEND / 2.), move |_| {
        send_button(theme, ready)
    });
    crate::button::keys_only(control.aria_label("Send"))
        .press_scale(1.)
        .disabled(!ready)
}

pub fn ask_draft(
    theme: &'static Theme,
    input: impl IntoElement,
    focus: FocusHandle,
    pick: impl Fn(FieldMode, &mut App) + 'static,
) -> gpui::Div {
    bar(theme)
        .h_auto()
        .min_h(px(size::FIELD))
        .py(px(8.))
        .children(crate::probe::track("field-bar", FieldMode::Ask.label()))
        .child(icon(Icon::Ask, BAR_GLYPH, theme.ink3))
        .child(div().min_w_0().flex_1().child(input))
        .child(keycap(theme, "Tab"))
        .child(mode_toggle(theme, FieldMode::Ask, focus, pick))
}

fn chip(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    favicon: Option<Favicon>,
    title: &str,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .flex_none()
        .h(px(CHIP))
        .max_w(px(180.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(CHIP / 2.))
        .bg(glass::tint(theme))
        .shadow(glass::pill_shadows(theme))
        .hover(|chip| chip.bg(rgba(theme.lift)))
        .text_size(px(SEGMENT_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(theme.ink2))
        .child(tab_icon(theme, size::ICON, favicon, model::monogram(title)))
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(title.to_string())),
        )
}

pub fn empty_canvas(
    dark: bool,
    private: bool,
    pinned: Vec<TabInfo>,
    favicons: HashMap<u64, Favicon>,
    on_open: impl Fn(FieldMode, &mut Window, &mut App) + 'static,
    on_open_pinned: impl Fn(u64, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let theme = Theme::of(dark || private);
    let open = Rc::new(on_open);
    let open_bar = open.clone();
    let pick: Pick = Rc::new(move |mode, window, cx| open(mode, window, cx));
    let open_pinned = Rc::new(on_open_pinned);
    let chips = (!private && !pinned.is_empty()).then(|| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(size::FIELD + CHIPS_GAP))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(CHIP_GAP))
            .children(pinned.into_iter().take(CHIPS).map(|tab| {
                let (id, open_pinned) = (tab.id, open_pinned.clone());
                let favicon = favicons.get(&id).cloned();
                chip(theme, ("woven-empty-chip", tab.id), favicon, &tab.title)
                    .on_click(move |_, window, cx| open_pinned(id, window, cx))
            }))
    });
    let field = bar(theme)
        .id("woven-empty-field")
        .children(crate::probe::track("empty-field", PLACEHOLDER))
        .cursor_text()
        .child(icon(Icon::Search, BAR_GLYPH, theme.ink3))
        .child(
            div()
                .flex_1()
                .text_size(px(text::FIELD))
                .text_color(rgba(theme.ink3))
                .child(PLACEHOLDER),
        )
        .when(!private, |bar| {
            bar.child(keycap(theme, "Tab")).child(segments(
                theme,
                FieldMode::Search,
                Some(pick),
                "empty",
            ))
        })
        .child(send_button(theme, false))
        .on_click(move |_, window, cx| open_bar(FieldMode::Search, window, cx));
    let above = match private {
        true => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(PRIVATE_GAP))
            .child(
                div()
                    .size(px(PRIVATE_TILE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(14.))
                    .bg(rgba(theme.fill))
                    .border(px(0.5))
                    .border_color(rgba(theme.hair))
                    .child(icon(Icon::EyeOff, size::ICON, theme.ink2)),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.ink))
                    .child(PRIVATE_TITLE),
            )
            .child(
                div()
                    .max_w(px(440.))
                    .text_center()
                    .text_size(px(text::LABEL))
                    .line_height(px(20.))
                    .text_color(rgba(theme.ink3))
                    .child(PRIVATE_COPY),
            )
            .into_any_element(),
        false => knot(theme.knot, TREFOIL).into_any_element(),
    };
    let gap = match private {
        true => PRIVATE_GAP + 8.,
        false => TREFOIL_GAP,
    };
    let backdrop = match private {
        true => theme.private_page,
        false => theme.page,
    };
    div()
        .relative()
        .size_full()
        .bg(rgba(backdrop))
        .px(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .relative()
                .w(px(720.))
                .max_w_full()
                .when(!private, |el| el.top(gpui::relative(-0.05)))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(size::FIELD + gap))
                        .flex()
                        .justify_center()
                        .child(above),
                )
                .child(field)
                .children(chips),
        )
}

pub(crate) fn placeholder_ink(input: &Entity<TextInput>, theme: &Theme, cx: &mut App) {
    let ink: Hsla = rgba(theme.ink3).into();
    if input.read(cx).placeholder_hsla() != ink {
        input.update(cx, |input, cx| {
            input.wear(Colors {
                placeholder: ink,
                ..input.colors()
            });
            cx.notify();
        });
    }
}

impl OneField {
    pub fn new(
        host: Rc<dyn FieldHost>,
        placement: Placement,
        composer: ComposerState,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(FieldMode::Search.placeholder(), cx));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self {
            host,
            input,
            mode: FieldMode::Search,
            placement,
            composer,
            pinned: Vec::new(),
            favicons: HashMap::new(),
            suggestions: Vec::new(),
            picked: None,
            surface: SurfaceStyle::default(),
            private: false,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn mode(&self) -> FieldMode {
        self.mode
    }

    pub fn placement(&self) -> Placement {
        self.placement
    }

    pub fn anchor(&self) -> FieldAnchor {
        self.placement.anchor()
    }

    pub fn supplement_matches(&mut self, suggestions: Vec<Suggestion>, cx: &mut Context<Self>) {
        let command = self.picked.and_then(|i| self.suggestions.get(i)?.command);
        self.set_suggestions(suggestions, cx);
        if let Some(command) = command
            && let Some(i) = self
                .suggestions
                .iter()
                .position(|s| s.command == Some(command))
        {
            self.picked = Some(i);
        }
    }

    pub fn set_suggestions(&mut self, suggestions: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.picked = (self.placement == Placement::Tabs && !suggestions.is_empty()).then_some(0);
        self.suggestions = suggestions;
        cx.notify();
    }

    pub fn can_send(&self, cx: &App) -> bool {
        can_send(self.mode, self.input.read(cx).text(), &self.composer)
    }

    pub fn composer(&self) -> &ComposerState {
        &self.composer
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub fn set_pinned(
        &mut self,
        pinned: Vec<TabInfo>,
        surface: SurfaceStyle,
        cx: &mut Context<Self>,
    ) {
        self.pinned = pinned;
        self.surface = surface;
        cx.notify();
    }

    pub fn set_favicons(&mut self, favicons: HashMap<u64, Favicon>, cx: &mut Context<Self>) {
        self.favicons = favicons;
        cx.notify();
    }

    pub fn set_composer(&mut self, composer: ComposerState, cx: &mut Context<Self>) {
        self.composer = composer;
        cx.notify();
    }

    pub fn show(
        &mut self,
        placement: Placement,
        mode: FieldMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.placement = placement;
        self.suggestions.clear();
        self.set_mode(mode, cx);
        self.input
            .update(cx, |input, cx| input.reset("".into(), window, cx));
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
    }

    pub fn set_private(&mut self, private: bool, cx: &mut Context<Self>) {
        if self.private == private {
            return;
        }
        self.private = private;
        if private {
            self.set_mode(FieldMode::Search, cx);
        } else {
            cx.notify();
        }
    }

    pub fn set_mode(&mut self, mode: FieldMode, cx: &mut Context<Self>) {
        let mode = match self.private {
            true => FieldMode::Search,
            false => mode,
        };
        let mode = if self.placement == Placement::Tabs {
            FieldMode::Search
        } else {
            mode
        };
        self.mode = mode;
        let placeholder = if self.placement == Placement::Tabs {
            if self.private {
                "Search private tabs"
            } else {
                "Search tabs, tasks and history"
            }
        } else {
            mode.placeholder()
        };
        self.picked = None;
        self.composer.menu = None;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder.into(), cx)
        });
        cx.notify();
    }

    pub fn choose(&mut self, pill: Pill, at: usize, cx: &mut Context<Self>) {
        self.composer.choose(pill, at);
        cx.notify();
    }

    pub fn toggle_menu(&mut self, pill: Pill, cx: &mut Context<Self>) {
        if pill == Pill::Model && self.composer.models.is_empty() {
            self.composer.menu = None;
            cx.notify();
            self.host.field(FieldAction::ConnectProvider, cx);
            return;
        }
        self.composer.toggle(pill);
        cx.notify();
    }

    pub fn enter(&mut self, cx: &mut Context<Self>) {
        if self.mode == FieldMode::Search
            && let Some(suggestion) = self.picked.and_then(|at| self.suggestions.get(at))
        {
            if let Some(command) = suggestion.command {
                self.host.field(FieldAction::Command(command), cx);
                return;
            }
            let url = suggestion.url.to_string();
            self.host
                .field(FieldAction::Submit(Submit::Search(url)), cx);
            return;
        }
        if self.placement == Placement::Tabs {
            return;
        }
        let typed = self.input.read(cx).text().to_string();
        if let Some(submitted) = submit(self.mode, &typed, &self.composer) {
            self.host.field(FieldAction::Submit(submitted), cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if self.input.read(cx).composing() {
            return;
        }
        let count = match self.mode == FieldMode::Search {
            true => self.suggestions.len().min(SUGGESTIONS),
            false => 0,
        };
        match keys.key.as_str() {
            "tab" if !self.private && !keys.modifiers.platform && !keys.modifiers.control => {
                self.set_mode(self.mode.toggled(), cx)
            }
            "down" if count > 0 => {
                self.picked = Some(self.picked.map_or(0, |at| (at + 1) % count));
                cx.notify();
            }
            "up" if count > 0 => {
                self.picked = Some(self.picked.map_or(count - 1, |at| (at + count - 1) % count));
                cx.notify();
            }
            "enter" => self.enter(cx),
            "escape" if self.composer.menu.is_some() => {
                self.composer.menu = None;
                cx.notify();
            }
            "escape" => self.host.field(FieldAction::Dismiss, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn toggle(&self, theme: &'static Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entity = cx.entity().downgrade();
        mode_toggle(
            theme,
            self.mode,
            self.input.focus_handle(cx),
            move |mode, cx| {
                _ = entity.update(cx, |field, cx| field.set_mode(mode, cx));
            },
        )
    }

    fn composer_pills(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let provider = self.composer.model().map(|model| model.provider.clone());
        let opened = self.composer.menu;
        div().mt(px(PANEL_GAP)).flex().justify_center().child(
            div()
                .h(px(COMPOSER_DOCK))
                .p(px(3.))
                .flex()
                .items_center()
                .gap(px(2.))
                .rounded(px(COMPOSER_DOCK / 2.))
                .bg(glass::fill(theme, self.surface))
                .shadow(glass::pill_shadows(theme))
                .when(
                    self.anchor() == FieldAnchor::Center && !self.private,
                    |row| {
                        row.child(
                            crate::button::icon_button(
                                "composer-add",
                                theme,
                                Icon::Plus,
                                "Attachments and tools",
                            )
                            .on_press(cx.listener(|me, _, _, cx| {
                                if !me.input.read(cx).composing() {
                                    me.host.field(FieldAction::AddContext, cx);
                                }
                            })),
                        )
                    },
                )
                .children(
                    PILLS
                        .into_iter()
                        .enumerate()
                        .filter(|(_, pill)| {
                            *pill != Pill::Effort || !self.composer.efforts().is_empty()
                        })
                        .map(|(at, pill)| {
                            let label = self.composer.label(pill);
                            let connect = pill == Pill::Model && self.composer.models.is_empty();
                            let active = opened == Some(pill);
                            #[cfg(test)]
                            crate::button::BUILT.with_borrow_mut(|built| built.push(label.clone()));
                            let badge = (provider.as_deref())
                                .and_then(provider_color)
                                .unwrap_or(theme.ink3);
                            let probe_id = match (pill, connect) {
                                (Pill::Model, true) => "composer-connect",
                                (Pill::Model, false) => "composer-model",
                                (Pill::Effort, _) => "composer-effort",
                                (Pill::Tier, _) => "composer-tier",
                            };
                            let name = SharedString::from(label);
                            let look_name = name.clone();
                            let control = crate::skin::button(
                                ("woven-composer", at),
                                theme.ink,
                                px(CHIP / 2.),
                                move |_| {
                                    div()
                                        .relative()
                                        .children(crate::probe::track(probe_id, look_name.clone()))
                                        .h(px(CHIP))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .rounded(px(CHIP / 2.))
                                        .when(active, |row| {
                                            row.bg(rgba(theme.lift)).shadow(glass::lifted(theme))
                                        })
                                        .when(!active, |row| {
                                            row.hover(|row| row.bg(rgba(theme.fill)))
                                        })
                                        .text_size(px(SEGMENT_TEXT))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgba(match connect || active {
                                            true => theme.ink,
                                            false => theme.ink2,
                                        }))
                                        .child(pill_lead(theme, pill, connect, badge))
                                        .child(look_name.clone())
                                        .when(!connect, |row| {
                                            row.child(icon(Icon::ChevronDown, 10., theme.ink3))
                                        })
                                },
                            );
                            crate::button::keys_only(control.aria_label(name))
                                .press_scale(1.)
                                .on_press(
                                    cx.listener(move |field, _, _, cx| field.toggle_menu(pill, cx)),
                                )
                        }),
                ),
        )
    }

    fn menu(
        &self,
        theme: &'static Theme,
        pill: Pill,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = self.composer.chosen(pill);
        div()
            .mt(px(space::DETACHED))
            .mx_auto()
            .w(px(MENU_WIDTH))
            .p(px(space::PILL_PAD))
            .flex()
            .flex_col()
            .gap(px(space::LIST_GAP))
            .rounded(px(radius::CARD))
            .bg(glass::fill(theme, self.surface))
            .shadow(glass::shadows(theme))
            .children(self.composer.options(pill).into_iter().enumerate().map(
                |(at, (label, detail))| {
                    let id = gpui::ElementId::from(("woven-composer-option", at));
                    div()
                        .id(id.clone())
                        .relative()
                        .children(crate::probe::track_id(&id, label.clone()))
                        .h(px(size::CELL - 4.))
                        .px(px(space::CELL_PAD))
                        .flex()
                        .items_center()
                        .gap(px(space::CELL_GAP))
                        .rounded(px(radius::CELL))
                        .when(at == chosen, |row| row.bg(rgba(theme.fill)))
                        .hover(|row| row.bg(rgba(theme.fill)))
                        .text_size(px(text::LABEL))
                        .text_color(rgba(theme.ink))
                        .child(div().flex_1().child(label))
                        .child(
                            div()
                                .text_size(px(text::CUE))
                                .text_color(rgba(theme.ink3))
                                .child(detail),
                        )
                        .on_click(cx.listener(move |field, _, window, cx| {
                            field.choose(pill, at, cx);
                            window.focus(&field.input.focus_handle(cx), cx);
                        }))
                },
            ))
    }

    fn send(&self, theme: &'static Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ready = self.can_send(cx);
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| {
            built.push(format!("Send {}", if ready { "ready" } else { "dim" }))
        });
        send_control(theme, ready).on_press(cx.listener(|field, _, _, cx| field.enter(cx)))
    }

    fn suggestions(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let picked = self.picked.unwrap_or(0);
        div()
            .id("woven-field-suggestions")
            .role(gpui::Role::ListBox)
            .aria_label("Suggestions")
            .mt(px(PANEL_GAP))
            .p(px(SUGGESTION_PAD))
            .flex()
            .flex_col()
            .gap(px(space::LIST_GAP))
            .rounded(px(SUGGESTION_RADIUS))
            .bg(rgba(theme.glass_solid))
            .shadow(glass::shadows(theme))
            .children(self.suggestions.iter().take(SUGGESTIONS).enumerate().map(
                |(at, suggestion)| {
                    let url = suggestion.url.to_string();
                    let command = suggestion.command;
                    let on = at == picked;
                    #[cfg(test)]
                    crate::button::BUILT
                        .with_borrow_mut(|built| built.push(suggestion.title.to_string()));
                    div()
                        .id(("woven-field-suggestion", at))
                        .relative()
                        .children(crate::probe::track_id(
                            &("woven-field-suggestion", at).into(),
                            suggestion.title.to_string(),
                        ))
                        .role(gpui::Role::ListBoxOption)
                        .aria_label(SharedString::from(suggestion.title.to_string()))
                        .aria_selected(on)
                        .h(px(SUGGESTION_ROW))
                        .px(px(space::CELL_PAD))
                        .flex()
                        .items_center()
                        .gap(px(space::PILL_GAP))
                        .rounded(px(radius::CELL))
                        .when(on, |row| {
                            row.bg(rgba(theme.lift)).shadow(glass::lifted(theme))
                        })
                        .when(!on, |row| row.hover(|row| row.bg(rgba(theme.fill))))
                        .text_size(px(12.5))
                        .text_color(rgba(match on {
                            true => theme.ink,
                            false => theme.ink2,
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .gap(px(4.))
                                .whitespace_nowrap()
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(px(260.))
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(SharedString::from(suggestion.title.to_string())),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(rgba(theme.ink3))
                                        .child(SharedString::from(match suggestion.command {
                                            Some(_) => suggestion.url.to_string(),
                                            None => format!("· {}", suggestion.url),
                                        })),
                                ),
                        )
                        .when(on, |row| {
                            row.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(rgba(theme.ink3))
                                    .child("↩"),
                            )
                        })
                        .on_click(cx.listener(move |field, _, _, cx| {
                            let go = command.map(FieldAction::Command).unwrap_or_else(|| {
                                FieldAction::Submit(Submit::Search(url.clone()))
                            });
                            field.host.field(go, cx)
                        }))
                },
            ))
    }

    fn chips(&self, theme: &'static Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .mt(px(CHIPS_GAP))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(CHIP_GAP))
            .children(self.pinned.iter().take(CHIPS).map(|tab| {
                let id = tab.id;
                let favicon = self.favicons.get(&id).cloned();
                let title = SharedString::from(tab.title.to_string());
                let (look_title, mark) = (title.clone(), title.clone());
                let control = crate::skin::button(
                    ("woven-field-chip", id),
                    theme.ink,
                    px(CHIP / 2.),
                    move |_| {
                        chip(
                            theme,
                            ("woven-field-chip", id),
                            favicon.clone(),
                            &look_title,
                        )
                    },
                );
                let control = control.style_root(move |el, _, _, _| {
                    crate::skin::marked(el, format!("field-chip-{id}"), mark.clone())
                });
                crate::button::keys_only(control.aria_label(title))
                    .press_scale(1.)
                    .on_press(cx.listener(move |field, _, _, cx| {
                        field.host.field(FieldAction::OpenPinned(id), cx)
                    }))
            }))
    }
}

fn pill_lead(theme: &Theme, pill: Pill, connect: bool, badge: u32) -> gpui::AnyElement {
    match (pill, connect) {
        (_, true) => icon(Icon::Agent, 13., theme.ink2).into_any_element(),
        (Pill::Model, false) => div()
            .flex_none()
            .size(px(15.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .bg(rgba(badge))
            .child(icon(Icon::Ask, 9., 0xFFFFFFFF))
            .into_any_element(),
        (Pill::Effort, false) => icon(Icon::Tune, 12., theme.ink3).into_any_element(),
        (Pill::Tier, false) => icon(Icon::Shield, 12., theme.ink3).into_any_element(),
    }
}

impl Focusable for OneField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for OneField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = if self.private {
            Theme::of(true)
        } else {
            theme_of(window, cx)
        };
        placeholder_ink(&self.input, theme, cx);
        let home = self.anchor() == FieldAnchor::Center;
        let field = bar(theme)
            .when(!home, |bar| {
                bar.rounded(px(12.))
                    .bg(rgba(theme.page))
                    .border_1()
                    .border_color(rgba(theme.hair))
            })
            .children(crate::probe::track("field-bar", self.mode.label()))
            .child(icon(self.mode.icon(), BAR_GLYPH, theme.ink3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(text::FIELD))
                    .text_color(rgba(theme.ink))
                    .child(self.input.clone()),
            )
            .when(!self.private && self.placement != Placement::Tabs, |bar| {
                bar.child(keycap(theme, "Tab"))
                    .child(self.toggle(theme, cx))
            })
            .when(self.placement != Placement::Tabs, |bar| {
                bar.child(self.send(theme, cx))
            });
        let asking = self.mode == FieldMode::Ask;
        let menu = (self
            .composer
            .menu
            .filter(|pill| asking && !self.composer.options(*pill).is_empty()))
        .map(|pill| self.menu(theme, pill, cx));
        let empty_space = self.placement == Placement::EmptySpace;
        let chips =
            (empty_space && !asking && self.suggestions.is_empty() && !self.pinned.is_empty())
                .then(|| self.chips(theme, cx));
        let suggestions =
            (!asking && !self.suggestions.is_empty()).then(|| self.suggestions(theme, cx));
        let knot = (home && !self.private).then(|| {
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| built.push("trefoil".into()));
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(-(TREFOIL + TREFOIL_GAP)))
                .flex()
                .justify_center()
                .child(knot(theme.knot, TREFOIL))
        });
        div()
            .id("woven-field")
            .track_focus(&self.focus_handle)
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(Self::key_down))
            .children(knot)
            .child(field)
            .children(suggestions)
            .when(
                self.placement == Placement::Tabs && self.suggestions.is_empty(),
                |field| {
                    field.child(
                        div()
                            .mt(px(8.))
                            .rounded(px(12.))
                            .p(px(15.))
                            .bg(rgba(theme.glass_solid))
                            .text_size(px(13.))
                            .text_color(rgba(theme.ink2))
                            .child("No matches"),
                    )
                },
            )
            .when(asking, |field| field.child(self.composer_pills(theme, cx)))
            .children(menu)
            .children(chips)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn models() -> Vec<ModelChoice> {
        vec![
            ModelChoice {
                provider: "Anthropic".into(),
                efforts: Effort::supported(["low", "medium", "high"]),
                id: "claude-opus-5-5".into(),
                label: "Opus 5.5".into(),
            },
            ModelChoice {
                provider: "OpenAI".into(),
                efforts: Effort::supported(["low", "medium", "high"]),
                id: "gpt-6".into(),
                label: "GPT-6".into(),
            },
        ]
    }

    #[test]
    fn tab_flips_between_search_and_ask_and_back() {
        assert_eq!(FieldMode::default(), FieldMode::Search);
        assert_eq!(FieldMode::Search.toggled(), FieldMode::Ask);
        assert_eq!(FieldMode::Ask.toggled().toggled(), FieldMode::Ask);
    }

    #[test]
    fn the_composer_picks_a_model_across_providers_never_a_provider() {
        let mut state = ComposerState::new(models(), Composer::default());
        let labels: Vec<String> = PILLS.iter().map(|pill| state.label(*pill)).collect();
        assert_eq!(labels[0], "Opus 5.5");
        assert_eq!(labels[1], "Medium");
        assert_eq!(labels[2], tier_label(Tier::default()));
        assert_eq!(
            Tier::ALL.map(tier_label),
            ["Read only", "Guard", "Full access"]
        );
        for label in &labels {
            assert!(!label.contains('|'), "{label} reads as a provider toggle");
        }
        let providers: Vec<String> = (state.options(Pill::Model).into_iter())
            .map(|(_, provider)| provider)
            .collect();
        assert_eq!(
            providers,
            ["Anthropic", "OpenAI"],
            "one list across providers"
        );
        state.toggle(Pill::Model);
        assert_eq!(state.menu, Some(Pill::Model));
        assert!(state.choose(Pill::Model, 1));
        assert_eq!(state.menu, None);
        assert_eq!(state.label(Pill::Model), "GPT-6");
        assert!(!state.choose(Pill::Model, 9));
        assert!(state.choose(Pill::Effort, 2));
        assert_eq!(state.composer.effort, Effort::High);
        assert!(state.choose(Pill::Tier, 0));
        assert_eq!(state.composer.tier, Tier::Look);
    }

    #[test]
    fn effort_comes_from_the_selected_model_and_missing_models_cannot_send() {
        let mut choices = models();
        choices[0].efforts = Effort::supported(["low", "xhigh", "xhigh", "unknown"]);
        choices[1].efforts.clear();
        let mut state = ComposerState::new(choices, Composer::default());
        assert_eq!(state.label(Pill::Effort), "Default");
        assert_eq!(
            state.efforts(),
            [Effort::Low, Effort::ExtraHigh, Effort::Auto]
        );
        assert!(!state.choose(Pill::Effort, 3));
        assert!(state.choose(Pill::Effort, 1));
        assert_eq!(state.label(Pill::Effort), "Extra high");
        assert_eq!(state.composer.effort.code(), Some("xhigh"));
        assert!(state.choose(Pill::Model, 1));
        assert_eq!(state.composer.effort.code(), None);
        assert!(state.options(Pill::Effort).is_empty());
        assert!(!state.choose(Pill::Effort, 0));
        let stale = ComposerState::new(
            state.models,
            Composer {
                model: 4,
                ..Default::default()
            },
        );
        assert_eq!(stale.label(Pill::Model), "Choose a model");
        assert_eq!(submit(FieldMode::Ask, "hold this", &stale), None);
        assert_eq!(
            submit(FieldMode::Search, "hold this", &stale),
            Some(Submit::Search("hold this".into()))
        );
    }

    #[test]
    fn submitting_needs_words_and_asking_needs_a_model() {
        let state = ComposerState::new(models(), Composer::default());
        assert_eq!(submit(FieldMode::Search, "  ", &state), None);
        assert_eq!(
            submit(FieldMode::Search, " woven ", &state),
            Some(Submit::Search("woven".into()))
        );
        let Some(Submit::Ask { prompt, model, .. }) = submit(FieldMode::Ask, "book it", &state)
        else {
            panic!("asking with a model connected submits");
        };
        assert_eq!(
            (prompt.as_str(), model.label.as_ref()),
            ("book it", "Opus 5.5")
        );
        let none = ComposerState::new(Vec::new(), Composer::default());
        assert_eq!(none.label(Pill::Model), "Connect a provider");
        assert_eq!(submit(FieldMode::Ask, "book it", &none), None);
    }

    #[test]
    fn new_tab_and_empty_space_share_dead_centre_and_the_address_grows_out_of_the_pill() {
        assert_eq!(Placement::NewTab.anchor(), FieldAnchor::Center);
        assert_eq!(Placement::EmptySpace.anchor(), FieldAnchor::Center);
        assert_eq!(Placement::Address.anchor(), FieldAnchor::Top);
        let pill_top = crate::capsule::pill_top(48.);
        let centre = frame(FieldAnchor::Center, 1400., 900., 56., pill_top);
        let top = frame(FieldAnchor::Top, 1400., 900., 56., pill_top);
        assert_eq!(
            centre.y + centre.height / 2.,
            450.,
            "dead centre of the window"
        );
        assert_eq!(top.y, pill_top, "it opens where the pill was");
        assert_eq!((top.width, top.height), (centre.width, centre.height));
        assert_eq!(top.x, centre.x);
        assert!(((top.x - 56.) - (1400. - top.right())).abs() < 0.01);
        let new_tab = frame(Placement::NewTab.anchor(), 1400., 900., 56., pill_top);
        let empty = frame(Placement::EmptySpace.anchor(), 1400., 900., 56., pill_top);
        assert_eq!(
            new_tab, empty,
            "never jumps between New Tab and Empty Space"
        );
        let narrow = frame(FieldAnchor::Top, 500., 900., 56., pill_top);
        assert!(narrow.right() <= 500. - space::FIELD_PAD + 0.01);
    }

    #[test]
    fn send_stays_dim_until_there_is_something_to_send() {
        let state = ComposerState::new(models(), Composer::default());
        assert!(!can_send(FieldMode::Search, "", &state));
        assert!(!can_send(FieldMode::Search, "   ", &state));
        assert!(can_send(FieldMode::Search, "woven", &state));
        let none = ComposerState::new(Vec::new(), Composer::default());
        assert!(!can_send(FieldMode::Ask, "book it", &none));
    }

    #[derive(Default)]
    struct Recorder {
        actions: RefCell<Vec<FieldAction>>,
    }

    impl FieldHost for Recorder {
        fn field(&self, action: FieldAction, _: &mut App) {
            self.actions.borrow_mut().push(action);
        }
    }

    fn open(
        placement: Placement,
        cx: &mut TestAppContext,
    ) -> (Entity<OneField>, Rc<Recorder>, &mut VisualTestContext) {
        cx.update(woven_text_input::bind_keys);
        let host = Rc::new(Recorder::default());
        let field_host: Rc<dyn FieldHost> = host.clone();
        let (field, cx) = cx.add_window_view(|_, cx| {
            OneField::new(
                field_host,
                placement,
                ComposerState::new(models(), Composer::default()),
                cx,
            )
        });
        field.update_in(cx, |field, window, cx| {
            field.show(placement, FieldMode::Search, window, cx)
        });
        cx.run_until_parked();
        (field, host, cx)
    }

    fn drawn(label: &str, view: &Entity<OneField>, cx: &mut VisualTestContext) -> bool {
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        crate::button::BUILT
            .take()
            .iter()
            .any(|built| built == label)
    }

    #[gpui::test]
    fn typing_then_enter_searches_and_escape_dismisses(cx: &mut TestAppContext) {
        let (field, host, cx) = open(Placement::Address, cx);
        cx.simulate_input("rust gpui");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("escape");
        assert_eq!(
            *host.actions.borrow(),
            [
                FieldAction::Submit(Submit::Search("rust gpui".into())),
                FieldAction::Dismiss
            ]
        );
        assert!(!drawn("Opus 5.5", &field, cx), "search shows no composer");
    }

    #[gpui::test]
    fn tab_turns_the_field_to_ask_with_detached_composer_pills(cx: &mut TestAppContext) {
        let (field, host, cx) = open(Placement::EmptySpace, cx);
        cx.simulate_input("find me a train");
        cx.simulate_keystrokes("tab");
        assert_eq!(field.read_with(cx, |field, _| field.mode()), FieldMode::Ask);
        assert!(drawn("Opus 5.5", &field, cx) && drawn("Medium", &field, cx));
        assert_eq!(
            field.read_with(cx, |field, cx| field.input().read(cx).text().to_string()),
            "find me a train",
            "switching mode keeps what you typed"
        );
        field.update(cx, |field, cx| field.choose(Pill::Effort, 2, cx));
        cx.simulate_keystrokes("enter");
        let actions = host.actions.borrow();
        let Some(FieldAction::Submit(Submit::Ask { prompt, effort, .. })) = actions.first() else {
            panic!("no ask went out: {actions:?}");
        };
        assert_eq!(
            (prompt.as_str(), *effort),
            ("find me a train", Effort::High)
        );
    }

    #[test]
    fn the_knot_breaks_into_three_strands_at_its_under_crossings() {
        let strands = knot_strands();
        assert_eq!(
            strands.len(),
            3,
            "a trefoil passes under itself three times"
        );
        for strand in &strands {
            assert!(strand.len() > 20);
            for [x, y] in strand {
                assert!(x.abs() < 0.5 && y.abs() < 0.5, "{x},{y} leaves the tile");
            }
        }
        assert_eq!((TREFOIL, TREFOIL_GAP), (38., 29.));
    }

    #[test]
    fn providers_wear_their_badge_colours_and_scrims_follow_the_placement() {
        assert_eq!(provider_color("claude"), Some(0xD97757FF));
        assert_eq!(provider_color("Codex"), Some(0x10A37FFF));
        assert_eq!(provider_color("local"), None);
        assert_eq!(scrim(Placement::EmptySpace), None);
    }

    #[gpui::test]
    fn japanese_ime_composition_is_never_cut_short_by_enter(cx: &mut TestAppContext) {
        let (field, host, cx) = open(Placement::Address, cx);
        field.update_in(cx, |field, window, cx| {
            field.input().update(cx, |input, cx| {
                use gpui::EntityInputHandler;
                input.replace_and_mark_text_in_range(None, "にほんご", None, window, cx);
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert!(
            host.actions.borrow().is_empty(),
            "enter committed the IME, not the field"
        );
    }

    #[gpui::test]
    fn empty_space_hangs_the_knot_and_send_lights_up_when_typed(cx: &mut TestAppContext) {
        let (field, _, cx) = open(Placement::EmptySpace, cx);
        assert!(drawn("trefoil", &field, cx));
        assert!(drawn("Send dim", &field, cx));
        cx.simulate_input("woven");
        assert!(drawn("Send ready", &field, cx));
        field.update_in(cx, |field, window, cx| {
            field.show(Placement::NewTab, FieldMode::Search, window, cx)
        });
        assert!(
            drawn("trefoil", &field, cx),
            "New Tab and empty Spaces share their mark"
        );
        assert!(
            drawn("Send dim", &field, cx),
            "showing again clears the input"
        );
    }

    #[gpui::test]
    fn switching_placement_clears_previous_suggestions(cx: &mut TestAppContext) {
        let (field, _, cx) = open(Placement::Address, cx);
        let suggestions = vec![Suggestion {
            title: "woven".into(),
            url: "https://github.com/tielemans-dev/woven".into(),
            ..Default::default()
        }];
        field.update(cx, |field, cx| field.set_suggestions(suggestions, cx));
        assert!(drawn("woven", &field, cx));
        field.update_in(cx, |field, window, cx| {
            field.show(Placement::NewTab, FieldMode::Search, window, cx)
        });
        assert!(!drawn("woven", &field, cx));
    }

    #[gpui::test]
    fn clicking_connect_provider_with_no_models_asks_host_instead_of_opening_empty_menu(
        cx: &mut TestAppContext,
    ) {
        let (field, host, cx) = open(Placement::EmptySpace, cx);
        field.update(cx, |field, cx| {
            field.set_composer(ComposerState::new(Vec::new(), Composer::default()), cx);
            field.set_mode(FieldMode::Ask, cx);
            field.toggle_menu(Pill::Model, cx);
        });
        assert_eq!(field.read_with(cx, |field, _| field.composer().menu), None);
        assert_eq!(*host.actions.borrow(), [FieldAction::ConnectProvider]);
    }

    #[gpui::test]
    fn down_and_up_arrows_pick_suggestions_before_enter(cx: &mut TestAppContext) {
        let (field, host, cx) = open(Placement::Address, cx);
        field.update(cx, |field, cx| {
            field.set_suggestions(
                vec![
                    Suggestion {
                        title: "First".into(),
                        url: "https://first.example".into(),
                        ..Default::default()
                    },
                    Suggestion {
                        title: "Second".into(),
                        url: "https://second.example".into(),
                        ..Default::default()
                    },
                ],
                cx,
            );
        });
        cx.simulate_keystrokes("down down enter");
        assert_eq!(
            *host.actions.borrow(),
            [FieldAction::Submit(Submit::Search(
                "https://second.example".into()
            ))]
        );
    }

    #[gpui::test]
    fn enter_on_a_picked_command_runs_it_instead_of_searching(cx: &mut TestAppContext) {
        let (field, host, cx) = open(Placement::Address, cx);
        field.update(cx, |field, cx| {
            field.set_suggestions(
                vec![
                    Suggestion {
                        title: "Send to T3 Code".into(),
                        url: "This page and your selection".into(),
                        command: Some(FieldCommand::SendToT3Code),
                    },
                    Suggestion {
                        title: "Other".into(),
                        url: "https://other.example".into(),
                        ..Default::default()
                    },
                ],
                cx,
            );
        });
        cx.simulate_keystrokes("down enter");
        assert_eq!(
            *host.actions.borrow(),
            [FieldAction::Command(FieldCommand::SendToT3Code)]
        );
    }

    fn input_focused(field: &Entity<OneField>, cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| {
            let focus = field.read(cx).input().focus_handle(cx);
            focus.is_focused(window)
        })
    }

    fn click(id: &str, cx: &mut VisualTestContext) {
        let Some(mark) = crate::probe::find(id) else {
            panic!("no probe mark {id:?}");
        };
        let (x, y) = mark.center();
        cx.simulate_click(gpui::point(px(x), px(y)), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn only_a_regular_new_tab_in_ask_mode_offers_context_without_submitting(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        cx.update(crate::skin::init);
        let (field, host, cx) = open(Placement::NewTab, cx);
        assert!(!drawn("Attachments and tools", &field, cx));
        cx.simulate_input("Review my notes");
        cx.simulate_keystrokes("tab");
        click("composer-add", cx);
        assert_eq!(*host.actions.borrow(), [FieldAction::AddContext]);
        field.read_with(cx, |field, cx| {
            assert_eq!(field.input().read(cx).text(), "Review my notes");
            assert_eq!(field.mode(), FieldMode::Ask);
        });
        field.update(cx, |field, cx| field.set_private(true, cx));
        cx.run_until_parked();
        assert!(!drawn("Attachments and tools", &field, cx));
        assert_eq!(
            field.read_with(cx, |field, _| field.mode()),
            FieldMode::Search
        );
    }

    #[gpui::test]
    fn the_field_opens_in_one_frame_idles_without_timers_and_keeps_the_keyboard_in_its_input(
        cx: &mut TestAppContext,
    ) {
        use gpui::accesskit::Role;
        crate::probe::enable();
        cx.update(crate::skin::init);
        let start = cx.executor().now();
        let (field, host, cx) = open(Placement::Address, cx);
        assert_eq!(
            cx.executor().now(),
            start,
            "opening the field advanced the clock"
        );
        assert!(
            [
                "field-bar",
                "field-send",
                "field-mode-search",
                "field-mode-ask"
            ]
            .iter()
            .all(|id| crate::probe::find(id).is_some()),
            "the field was not painted in its opening frame"
        );
        assert!(input_focused(&field, cx), "opening focused the input");
        crate::button::BUILT.take();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(60 * 60));
        cx.run_until_parked();
        assert!(
            crate::button::BUILT.take().is_empty(),
            "the open field drew again while idle"
        );
        field.update(cx, |field, cx| {
            field.set_suggestions(
                vec![
                    Suggestion {
                        title: "First".into(),
                        url: "https://first.example".into(),
                        ..Default::default()
                    },
                    Suggestion {
                        title: "Second".into(),
                        url: "https://second.example".into(),
                        ..Default::default()
                    },
                ],
                cx,
            )
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("down down");
        cx.simulate_a11y_activation();
        cx.run_until_parked();
        let tree = cx.a11y_tree().expect("GPUI built a tree");
        let node = |role: Role, label: &str| {
            let found = (tree.nodes.iter())
                .find(|(_, node)| node.role() == role && node.label() == Some(label));
            found
                .unwrap_or_else(|| panic!("no {role:?} called {label}"))
                .1
                .clone()
        };
        node(Role::ListBox, "Suggestions");
        assert_eq!(
            node(Role::ListBoxOption, "First").is_selected(),
            Some(false)
        );
        assert_eq!(
            node(Role::ListBoxOption, "Second").is_selected(),
            Some(true)
        );
        assert_eq!(node(Role::Button, "Send").role(), Role::Button);
        node(Role::RadioGroup, "Mode");
        assert_eq!(
            node(Role::RadioButton, "Search").toggled(),
            Some(gpui::accesskit::Toggled::True)
        );
        assert_eq!(
            node(Role::RadioButton, "Ask").toggled(),
            Some(gpui::accesskit::Toggled::False)
        );
        assert!(
            input_focused(&field, cx),
            "arrows kept the keyboard in the input"
        );
        let before = cx.executor().now();
        click("field-mode-ask", cx);
        assert_eq!(
            field.read_with(cx, |field, _| field.mode()),
            FieldMode::Ask,
            "a click on Ask switches the mode"
        );
        assert_eq!(
            cx.executor().now(),
            before,
            "switching modes waited on a timer"
        );
        assert!(
            input_focused(&field, cx),
            "the mode switcher took the keyboard from the input"
        );
        crate::button::BUILT.take();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(60 * 60));
        cx.run_until_parked();
        assert!(
            crate::button::BUILT.take().is_empty(),
            "the field drew again while idle after switching modes"
        );
        click("field-mode-ask", cx);
        assert!(
            input_focused(&field, cx),
            "a click on the picked mode took the keyboard from the input"
        );
        click("field-mode-search", cx);
        assert_eq!(
            field.read_with(cx, |field, _| field.mode()),
            FieldMode::Search
        );
        assert!(input_focused(&field, cx));
        click("field-mode-ask", cx);
        click("composer-effort", cx);
        assert_eq!(
            field.read_with(cx, |field, _| field.composer().menu),
            Some(Pill::Effort),
            "a click on the pill opens its menu"
        );
        assert!(
            input_focused(&field, cx),
            "the pill took the keyboard from the input"
        );
        click("woven-composer-option-2", cx);
        assert_eq!(
            field.read_with(cx, |f, _| f.composer().composer.effort),
            Effort::High
        );
        assert!(input_focused(&field, cx));
        cx.simulate_input("book it");
        click("field-send", cx);
        assert!(
            input_focused(&field, cx),
            "Send took the keyboard from the input"
        );
        assert!(
            matches!(
                host.actions.borrow().last(),
                Some(FieldAction::Submit(Submit::Ask { prompt, .. })) if prompt == "book it"
            ),
            "Send sent what was typed: {:?}",
            host.actions.borrow()
        );
    }

    #[gpui::test]
    fn a_pinned_chip_opens_its_tab_without_taking_the_keyboard(cx: &mut TestAppContext) {
        crate::probe::enable();
        cx.update(crate::skin::init);
        let (field, host, cx) = open(Placement::EmptySpace, cx);
        let tab = TabInfo {
            id: 7,
            title: "Docs".into(),
            url: "https://docs.example".into(),
            pinned: true,
        };
        field.update(cx, |field, cx| {
            field.set_pinned(vec![tab], SurfaceStyle::default(), cx)
        });
        cx.run_until_parked();
        cx.simulate_a11y_activation();
        cx.run_until_parked();
        let tree = cx.a11y_tree().expect("GPUI built a tree");
        assert!(
            (tree.nodes.iter()).any(|(_, node)| node.role() == gpui::accesskit::Role::Button
                && node.label() == Some("Docs")),
            "the chip is a button called by its tab"
        );
        click("field-chip-7", cx);
        assert_eq!(*host.actions.borrow(), [FieldAction::OpenPinned(7)]);
        assert!(
            input_focused(&field, cx),
            "the chip took the keyboard from the input"
        );
    }

    #[gpui::test]
    fn private_one_field_stays_in_search_and_hides_ask(cx: &mut TestAppContext) {
        let (field, _, cx) = open(Placement::NewTab, cx);
        field.update(cx, |field, cx| {
            field.set_mode(FieldMode::Ask, cx);
            field.set_private(true, cx);
        });
        assert_eq!(field.read_with(cx, |f, _| f.mode()), FieldMode::Search);
        cx.simulate_keystrokes("tab");
        assert_eq!(
            field.read_with(cx, |f, _| f.mode()),
            FieldMode::Search,
            "Tab must not enter Ask mode in Private windows"
        );
    }
}
