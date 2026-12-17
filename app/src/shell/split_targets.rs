use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, FontWeight, Hsla, PathBuilder, Pixels, Point, Window, canvas, div,
    point, prelude::*, px, rgb, rgba, size,
};

use woven_ui::drag::Side;
use woven_ui::icon::{Icon, icon};
use woven_ui::tokens::Theme;

use super::{FAVICON_DRAWN, Place, Shell, TITLE_GAP};
use crate::palette::{Palette, TARGET_ACCENT, TARGET_PLATE};

const TARGET_REST: (f32, f32, f32) = (0.132, 0.383, 37.5);
const TARGET_GROWN: (f32, f32, f32) = (0.215, 0.611, 30.);
const TARGET_UNDER: (f32, f32) = (0.241, 0.69);
const TARGET_LEAN: f32 = 0.43;
const STACK_REST: (f32, f32, f32) = (0.132, 0.28, 37.5);
const STACK_GROWN: (f32, f32, f32) = (0.215, 0.45, 30.);
const STACK_UNDER: (f32, f32) = (0.241, 0.51);
const TARGET_SLIDE: f32 = 0.11;
const TARGET_GROW: f32 = 0.12;
use crate::tokens::shell::split_targets::TARGET_DASH_INSET;
use crate::tokens::shell::split_targets::TARGET_RADIUS;
const TARGET_DASH: (f32, f32) = (6., 1.75);
const TARGET_DASH_UNDER: (f32, f32) = (7., 2.);
use crate::tokens::shell::split_targets::TARGET_DASHES;
use crate::tokens::shell::split_targets::TARGET_EDGE;
use crate::tokens::shell::split_targets::TARGET_TEXT;
const ZONE_INSET: f32 = 14.;
const ZONE_SHARE: f32 = 0.48;
const ZONE_RADIUS: f32 = 20.;
const ZONE_STROKE: f32 = 1.5;
const ZONE_DASH: (f32, f32) = (6., 4.5);
const ZONE_GAP: f32 = 8.;
const ZONE_GLYPH: f32 = 13.;
const ZONE_TITLE: f32 = 13.5;
const ZONE_NOTE: f32 = 12.;
const ZONE_LINE: f32 = 0.30;
const ZONE_WASH: f32 = 0.04;
const CONTENT_SCALE: f32 = 0.92;
const CONTENT_SCALE_TIME: f32 = TARGET_SLIDE + TARGET_GROW;
const TARGET_TRIGGER: f32 = 26.;
const PICTURE: (f32, f32) = (209., 109.5);
use crate::elevation::Level;
use crate::tokens::shell::split_targets::HALF_GLYPH_RADIUS;
use crate::tokens::shell::split_targets::LINK_EDGE_ZONE;
use crate::tokens::shell::split_targets::PICTURE_INSET;
use crate::tokens::shell::split_targets::PICTURE_LIGHT;
use crate::tokens::shell::split_targets::PICTURE_LIGHTS;
use crate::tokens::shell::split_targets::PICTURE_RADIUS;
use crate::tokens::shell::split_targets::PICTURE_TOP;
use crate::tokens::shell::split_targets::{ZONE_WASH_DARK, ZONE_WASH_LIGHT};
use crate::tokens::text;

#[derive(Clone, Copy)]
pub(super) struct ContentScale {
    from: f32,
    to: f32,
    since: Instant,
}

impl Default for ContentScale {
    fn default() -> Self {
        Self {
            from: 1.,
            to: 1.,
            since: Instant::now(),
        }
    }
}

impl ContentScale {
    pub(super) fn now(&self) -> f32 {
        let progress = self.since.elapsed().as_secs_f32() / CONTENT_SCALE_TIME;
        if progress >= 1. {
            self.to
        } else {
            self.from + (self.to - self.from) * ease_out(progress)
        }
    }
}

pub(super) fn scaled_about(
    bounds: Bounds<Pixels>,
    centre: Point<Pixels>,
    scale: f32,
) -> Bounds<Pixels> {
    let at = |edge: Pixels, mid: Pixels| mid + (edge - mid) * scale;
    Bounds::new(
        point(at(bounds.left(), centre.x), at(bounds.top(), centre.y)),
        size(bounds.size.width * scale, bounds.size.height * scale),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    fn stacked(self) -> bool {
        matches!(self, Edge::Top | Edge::Bottom)
    }

    fn first(self) -> bool {
        matches!(self, Edge::Left | Edge::Top)
    }

    fn name(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        }
    }
}

pub(super) struct OverPage {
    with: u64,
    pointer: Point<Pixels>,
    targets: Vec<(Edge, bool, Instant, f32)>,
    shown: (Edge, Instant),
    back: Option<u64>,
}

impl OverPage {
    fn new(
        with: u64,
        edges: Vec<Edge>,
        card: Bounds<Pixels>,
        pointer: Point<Pixels>,
        back: Option<u64>,
    ) -> Self {
        log!("browser: drop targets for {with}");
        let since = Instant::now();
        let shown = (nearest(&edges, card, pointer), since);
        log!("browser: drop target shown {}", shown.0.name());
        let targets = edges
            .into_iter()
            .map(|edge| (edge, false, since, 0.))
            .collect();
        OverPage {
            with,
            pointer,
            targets,
            shown,
            back,
        }
    }

    pub(super) fn back(&self) -> Option<u64> {
        self.back
    }

    fn edge(&self) -> Option<Edge> {
        self.targets
            .iter()
            .find(|(_, under, ..)| *under)
            .map(|(edge, ..)| *edge)
    }

    fn point(&mut self, card: Bounds<Pixels>, position: Point<Pixels>, now: Instant) {
        let edge = self.edge();
        self.pointer = position;
        for target in &mut self.targets {
            let (at, under, since, from) = *target;
            if under && !under_bounds(card, at, position).contains(&position) {
                *target = (at, false, now, grown(true, since, from));
            }
        }
        let edges: Vec<Edge> = self.targets.iter().map(|(at, ..)| *at).collect();
        let shown = self
            .edge()
            .unwrap_or_else(|| nearest(&edges, card, position));
        if shown != self.shown.0 {
            self.shown = (shown, now);
            log!("browser: drop target shown {}", shown.name());
        }
        for target in &mut self.targets {
            let (at, under, since, from) = *target;
            if !under && at == shown && target_bounds(card, at, grown_at(at)).contains(&position) {
                *target = (at, true, now, grown(false, since, from));
            }
        }
        if self.edge() != edge {
            log!(
                "browser: drop target {}",
                self.edge().map_or("none", Edge::name)
            );
        }
    }
}

pub(super) struct LinkOver {
    url: String,
    over: OverPage,
}

impl Shell {
    pub(super) fn split_partner(&self, tab: u64) -> Option<u64> {
        if self.is_folder(tab) || self.panes(tab).len() > 1 {
            return None;
        }
        let shown = self.panes(self.selected);
        if self.selected == 0 || shown.len() >= self.pane_limit() {
            return None;
        }
        if *shown != [tab] {
            return (!shown.contains(&tab)).then_some(self.selected);
        }
        let space = self.shown_space()?;
        let in_space = |other: &u64| space.pinned.contains(other) || space.today.contains(other);
        self.recent
            .iter()
            .copied()
            .find(|&other| other != tab && in_space(&other))
    }

    pub(super) fn drag_over_page(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = &self.drag else {
            return false;
        };
        let card = self.page_frame(self.viewport).0;
        let into_page = match self.right() {
            true => position.x < card.right() - px(TARGET_TRIGGER),
            false => position.x > card.left() + px(TARGET_TRIGGER),
        };
        let listed = matches!(drag.from, Place::List(..)) && !self.sidebar_hidden;
        let tab = drag.tab;
        if let Some(path) = (into_page && listed)
            .then(|| self.file_of_row(tab))
            .flatten()
            && self.browser.drag_file(&path, cx)
        {
            log!("browser: tab {tab} file drag");
            if let Some(drag) = &mut self.drag {
                drag.moving = true;
            }
            self.cancel_drag(cx);
            return true;
        }
        let Some(drag) = &self.drag else {
            return false;
        };
        let with = match drag.from {
            Place::List(..) if !self.sidebar_hidden => self.split_partner(drag.tab),
            Place::List(..) | Place::Favorite(_) => None,
        };
        let Some(with) = with.filter(|_| into_page) else {
            if let Some(over) = self.drag.as_mut().and_then(|drag| drag.over_page.take()) {
                log!("browser: drop targets gone");
                self.show_back(over.back(), cx);
                cx.notify();
            }
            return false;
        };
        let edges = self.edges_for(with);
        let coming = drag.over_page.is_none();
        let back = (coming && !self.panes(self.tab_asked()).contains(&with)).then_some(tab);
        if back.is_some() {
            self.select(with, cx);
        }
        let card = self.scaled_card();
        let Some(drag) = &mut self.drag else {
            return false;
        };
        drag.moving = true;
        let over = drag
            .over_page
            .get_or_insert_with(|| OverPage::new(with, edges, card, position, back));
        over.point(card, position, crate::motion::start(cx));
        cx.notify();
        true
    }

    pub(super) fn step_content_scale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.scale_content(cx) {
            window.request_animation_frame();
        }
    }

    fn scale_content(&mut self, cx: &mut Context<Self>) -> bool {
        let over = (self.drag.as_ref()).is_some_and(|drag| drag.over_page.is_some())
            || self.link_over.is_some();
        let to = if over {
            crate::motion::scale(CONTENT_SCALE, cx)
        } else {
            1.
        };
        if to != self.content_scale.to {
            self.content_scale = ContentScale {
                from: self.content_scale.now(),
                to,
                since: crate::motion::start(cx),
            };
        }
        let scale = self.content_scale.now();
        if scale != self.content_scale_told {
            self.content_scale_told = scale;
            self.browser.set_page_scale(scale, cx);
            if scale == to {
                log!("browser: page scale {scale}");
            }
        }
        scale != to
    }

    pub(super) fn scaled_card(&self) -> Bounds<Pixels> {
        let card = self.page_frame(self.viewport).0;
        scaled_about(card, card.center(), self.content_scale.now())
    }

    fn edges_for(&self, with: u64) -> Vec<Edge> {
        match (
            self.panes(with).len() > 1 && !self.browser.supports_mixed_splits(),
            self.stacked(with),
        ) {
            (false, _) => vec![Edge::Left, Edge::Right, Edge::Top, Edge::Bottom],
            (true, false) => vec![Edge::Left, Edge::Right],
            (true, true) => vec![Edge::Top, Edge::Bottom],
        }
    }

    fn shown_pane(&self, tab: u64) -> Option<Bounds<Pixels>> {
        let panes = self.panes(self.selected);
        let (frame, _) = self.page_frame(self.viewport);
        let frames = self.current_frames(frame);
        panes
            .iter()
            .position(|&pane| pane == tab)
            .map(|at| frames[at])
    }

    pub fn link_over_page(
        &mut self,
        tab: u64,
        point: Point<Pixels>,
        url: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let room = self.selected != 0 && self.panes(self.selected).len() < self.pane_limit();
        let busy = self.drag.is_some() || self.adding_pane.is_some() || self.page_fullscreen;
        let Some(page) = self.shown_pane(tab).filter(|_| room && !busy) else {
            self.link_left_page(cx);
            return false;
        };
        let position = page.origin + point;
        let card = self.scaled_card();
        let with = self.selected;
        if self
            .link_over
            .as_ref()
            .is_none_or(|link| link.over.with != with)
        {
            let edges = self.edges_for(with);
            if !in_edge_zone(&edges, card, position) {
                self.link_left_page(cx);
                return false;
            }
            let over = OverPage::new(with, edges, card, position, None);
            self.link_over = Some(LinkOver {
                url: url.to_string(),
                over,
            });
        }
        let Some(link) = &mut self.link_over else {
            return false;
        };
        link.url = url.to_string();
        link.over.point(card, position, crate::motion::start(cx));
        cx.notify();
        link.over.edge().is_some()
    }

    pub fn link_left_page(&mut self, cx: &mut Context<Self>) {
        if self.link_over.take().is_some() {
            log!("browser: drop targets gone");
            cx.notify();
        }
    }

    pub fn link_dropped(&mut self, tab: u64, point: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let url = self
            .link_over
            .as_ref()
            .map(|link| link.url.clone())
            .unwrap_or_default();
        let taken = self.link_over_page(tab, point, &url, cx);
        let Some(link) = self.link_over.take() else {
            return false;
        };
        cx.notify();
        let Some(edge) = link.over.edge().filter(|_| taken) else {
            log!("browser: drop targets gone");
            return false;
        };
        log!("browser: link dropped {}", edge.name());
        let alone = self.panes(link.over.with).len() == 1;
        let stacked = (alone || self.browser.supports_mixed_splits()) && edge.stacked();
        self.browser
            .open_split_at(&link.url, link.over.with, edge.first(), stacked, cx);
        true
    }

    pub(super) fn show_back(&mut self, back: Option<u64>, cx: &mut Context<Self>) {
        if let Some(tab) = back {
            self.select(tab, cx);
            self.browser.focus_page(cx);
        }
    }

    pub fn drop_zone(&self, side: Side, window: &Window, cx: &gpui::App) -> AnyElement {
        let dark = self.private || super::app_appearance(cx).is_dark(window.appearance());
        let theme = Theme::of(dark);
        let card = self.page_frame(self.viewport).0;
        let zone = zone_bounds(card, side);
        let line = Hsla::from(rgb(theme.ink >> 8)).opacity(ZONE_LINE);
        let wash = rgb(if dark {
            ZONE_WASH_DARK
        } else {
            ZONE_WASH_LIGHT
        });
        let dashes = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let inset = px(ZONE_STROKE / 2.);
                let inner = Bounds::new(
                    bounds.origin + point(inset, inset),
                    size(
                        bounds.size.width - inset * 2.,
                        bounds.size.height - inset * 2.,
                    ),
                );
                let mut path = PathBuilder::stroke(px(ZONE_STROKE))
                    .dash_array(&[px(ZONE_DASH.0), px(ZONE_DASH.1)]);
                rounded_rect(&mut path, inner, px(ZONE_RADIUS - ZONE_STROKE / 2.));
                if let Ok(path) = path.build() {
                    window.paint_path(path, line);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let zone = div()
            .absolute()
            .left(zone.left())
            .top(zone.top())
            .w(zone.size.width)
            .h(zone.size.height)
            .rounded(px(ZONE_RADIUS))
            .bg(Hsla::from(wash).opacity(ZONE_WASH))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(ZONE_GAP))
            .child(dashes)
            .child(icon(Icon::Split, ZONE_GLYPH, theme.ink2))
            .child(
                div()
                    .text_size(px(ZONE_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.ink))
                    .child(match side {
                        Side::Top => "Open above",
                        Side::Bottom => "Open below",
                        Side::Left => "Open on the left",
                        Side::Right => "Open on the right",
                    }),
            )
            .child(
                div()
                    .text_size(px(ZONE_NOTE))
                    .text_color(rgba(theme.ink3))
                    .child("Release to split the view"),
            );
        div()
            .size_full()
            .relative()
            .font_family(crate::face::UI)
            .child(zone)
            .into_any_element()
    }

    pub fn drop_targets(&self, window: &mut Window) -> AnyElement {
        let dragged =
            (self.drag.as_ref()).and_then(|drag| Some((drag.over_page.as_ref()?, drag.tab)));
        let link = self.link_over.as_ref().map(|link| (&link.over, 0));
        let Some((over, tab)) = dragged.or(link) else {
            return div().into_any_element();
        };
        let card = self.scaled_card();
        let palette = self.palette;
        let fill = self.window_fill().blend(palette.plate(TARGET_PLATE));
        let t = over.shown.1.elapsed().as_secs_f32();
        let growing = over
            .targets
            .iter()
            .any(|(_, _, since, _)| since.elapsed().as_secs_f32() < TARGET_GROW);
        if growing || t < TARGET_SLIDE + TARGET_GROW {
            window.request_animation_frame();
        }
        let targets = over
            .targets
            .iter()
            .filter(|(edge, ..)| *edge == over.shown.0);
        let targets = targets.map(|&(edge, under, since, from)| {
            let way = grown(under, since, from);
            let under = under_bounds(card, edge, over.pointer);
            let bounds = mix_bounds(arriving(card, edge, t), under, way);
            target(bounds, card, edge, way, fill, palette)
        });
        let page = div()
            .absolute()
            .left(card.left())
            .top(card.top())
            .w(card.size.width)
            .h(card.size.height)
            .rounded(px(self.card_radius()))
            .overflow_hidden()
            .children(targets);
        let picture = (tab != 0).then(|| {
            let title = self
                .tabs
                .get(&tab)
                .map(|tab| tab.title.clone())
                .unwrap_or_default();
            picture(
                over.pointer,
                self.window_fill(),
                self.palette,
                self.tab_icon(tab),
                title,
            )
        });
        div()
            .size_full()
            .relative()
            .font_family(crate::face::UI)
            .child(page)
            .children(picture)
            .into_any_element()
    }
}

fn zone_bounds(card: Bounds<Pixels>, side: Side) -> Bounds<Pixels> {
    let inset = px(ZONE_INSET);
    let stacked = matches!(side, Side::Top | Side::Bottom);
    let extent = if stacked {
        size(card.size.width - inset * 2., card.size.height * ZONE_SHARE)
    } else {
        size(card.size.width * ZONE_SHARE, card.size.height - inset * 2.)
    };
    let x = if side == Side::Right {
        card.right() - inset - extent.width
    } else {
        card.left() + inset
    };
    let y = if side == Side::Bottom {
        card.bottom() - inset - extent.height
    } else {
        card.top() + inset
    };
    Bounds::new(point(x, y), extent)
}

fn in_edge_zone(edges: &[Edge], card: Bounds<Pixels>, pointer: Point<Pixels>) -> bool {
    let (x, y) = (
        card.size.width * LINK_EDGE_ZONE,
        card.size.height * LINK_EDGE_ZONE,
    );
    edges.iter().any(|edge| match edge {
        Edge::Left => pointer.x < card.left() + x,
        Edge::Right => pointer.x > card.right() - x,
        Edge::Top => pointer.y < card.top() + y,
        Edge::Bottom => pointer.y > card.bottom() - y,
    })
}

fn nearest(edges: &[Edge], card: Bounds<Pixels>, pointer: Point<Pixels>) -> Edge {
    let away = |edge: &Edge| -> f32 {
        let (gap, across) = match edge {
            Edge::Left => (pointer.x - card.left(), card.size.width),
            Edge::Right => (card.right() - pointer.x, card.size.width),
            Edge::Top => (pointer.y - card.top(), card.size.height),
            Edge::Bottom => (card.bottom() - pointer.y, card.size.height),
        };
        gap / across
    };
    edges
        .iter()
        .min_by(|a, b| away(a).total_cmp(&away(b)))
        .copied()
        .unwrap_or(Edge::Right)
}

fn grown(under: bool, since: Instant, from: f32) -> f32 {
    let to = if under { 1. } else { 0. };
    from + (to - from) * ease_out(since.elapsed().as_secs_f32() / TARGET_GROW)
}

fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress.clamp(0., 1.)).powi(3)
}

fn rest_at(edge: Edge) -> (f32, f32, f32) {
    if edge.stacked() {
        STACK_REST
    } else {
        TARGET_REST
    }
}

fn grown_at(edge: Edge) -> (f32, f32, f32) {
    if edge.stacked() {
        STACK_GROWN
    } else {
        TARGET_GROWN
    }
}

fn target_bounds(card: Bounds<Pixels>, edge: Edge, at: (f32, f32, f32)) -> Bounds<Pixels> {
    let (across, along, inset) = at;
    let (width, height) = if edge.stacked() {
        (along, across)
    } else {
        (across, along)
    };
    let size = size(card.size.width * width, card.size.height * height);
    let centred = card.center() - point(size.width / 2., size.height / 2.);
    let origin = match edge {
        Edge::Left => point(card.left() + px(inset), centred.y),
        Edge::Right => point(card.right() - px(inset) - size.width, centred.y),
        Edge::Top => point(centred.x, card.top() + px(inset)),
        Edge::Bottom => point(centred.x, card.bottom() - px(inset) - size.height),
    };
    Bounds::new(origin, size)
}

fn under_bounds(card: Bounds<Pixels>, edge: Edge, pointer: Point<Pixels>) -> Bounds<Pixels> {
    let grown = target_bounds(card, edge, grown_at(edge));
    let (across, along) = if edge.stacked() {
        STACK_UNDER
    } else {
        TARGET_UNDER
    };
    let (width, height) = if edge.stacked() {
        (along, across)
    } else {
        (across, along)
    };
    let size = size(card.size.width * width, card.size.height * height);
    let lean = |from: Pixels, to: Pixels| from + (to - from) * TARGET_LEAN;
    let mut centre = card.center();
    if edge.stacked() {
        centre.y = lean(grown.center().y, pointer.y);
    } else {
        centre.x = lean(grown.center().x, pointer.x);
    }
    Bounds::new(centre - point(size.width / 2., size.height / 2.), size)
}

fn arriving(card: Bounds<Pixels>, edge: Edge, t: f32) -> Bounds<Pixels> {
    let rest = target_bounds(card, edge, rest_at(edge));
    if t < TARGET_SLIDE {
        let away = 1. - ease_out(t / TARGET_SLIDE);
        let inset = px(rest_at(edge).2);
        let origin = match edge {
            Edge::Left => rest.origin - point((rest.size.width + inset) * away, px(0.)),
            Edge::Right => rest.origin + point((rest.size.width + inset) * away, px(0.)),
            Edge::Top => rest.origin - point(px(0.), (rest.size.height + inset) * away),
            Edge::Bottom => rest.origin + point(px(0.), (rest.size.height + inset) * away),
        };
        return Bounds::new(origin, rest.size);
    }
    let grown = target_bounds(card, edge, grown_at(edge));
    mix_bounds(rest, grown, ease_out((t - TARGET_SLIDE) / TARGET_GROW))
}

fn mix_bounds(from: Bounds<Pixels>, to: Bounds<Pixels>, way: f32) -> Bounds<Pixels> {
    let mix = |from: Pixels, to: Pixels| from + (to - from) * way;
    Bounds::new(
        point(mix(from.left(), to.left()), mix(from.top(), to.top())),
        size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    )
}

fn target(
    bounds: Bounds<Pixels>,
    card: Bounds<Pixels>,
    edge: Edge,
    way: f32,
    fill: Hsla,
    palette: Palette,
) -> impl IntoElement {
    let accent = Hsla::from(palette.accent);
    let fill = fill.blend(accent.opacity(TARGET_ACCENT * way));
    let mix = |from: Hsla, to: Hsla| from.opacity(1. - way).blend(to.opacity(way));
    let text = mix(palette.text(TARGET_TEXT), palette.text(1.));
    let dashes = mix(palette.faint(TARGET_DASHES), accent);
    let dash = TARGET_DASH.0 + (TARGET_DASH_UNDER.0 - TARGET_DASH.0) * way;
    let width = TARGET_DASH.1 + (TARGET_DASH_UNDER.1 - TARGET_DASH.1) * way;
    let line = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let inset = px(TARGET_DASH_INSET);
            let inner = Bounds::new(
                bounds.origin + point(inset, inset),
                size(
                    bounds.size.width - inset * 2.,
                    bounds.size.height - inset * 2.,
                ),
            );
            let mut path = PathBuilder::stroke(px(width)).dash_array(&[px(dash), px(dash)]);
            rounded_rect(&mut path, inner, px(TARGET_RADIUS - TARGET_DASH_INSET));
            if let Ok(path) = path.build() {
                window.paint_path(path, dashes);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div()
        .absolute()
        .left(bounds.left() - card.left())
        .top(bounds.top() - card.top())
        .w(bounds.size.width)
        .h(bounds.size.height)
        .rounded(px(TARGET_RADIUS))
        .bg(fill)
        .border(px(0.5))
        .border_color(palette.faint(TARGET_EDGE))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(TITLE_GAP))
        .child(line)
        .child(half_glyph(edge, text))
        .child(
            div()
                .text_size(px(text::BODY))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text)
                .child(match edge {
                    Edge::Left => "Add left split",
                    Edge::Right => "Add right split",
                    Edge::Top => "Add top split",
                    Edge::Bottom => "Add bottom split",
                }),
        )
}

pub(super) fn rounded_rect(path: &mut PathBuilder, bounds: Bounds<Pixels>, radius: Pixels) {
    let (left, top, right, bottom) = (bounds.left(), bounds.top(), bounds.right(), bounds.bottom());
    let radii = point(radius, radius);
    path.move_to(point(left + radius, top));
    path.line_to(point(right - radius, top));
    path.arc_to(radii, px(0.), false, true, point(right, top + radius));
    path.line_to(point(right, bottom - radius));
    path.arc_to(radii, px(0.), false, true, point(right - radius, bottom));
    path.line_to(point(left + radius, bottom));
    path.arc_to(radii, px(0.), false, true, point(left, bottom - radius));
    path.line_to(point(left, top + radius));
    path.arc_to(radii, px(0.), false, true, point(left + radius, top));
    path.close();
}

fn half_glyph(edge: Edge, color: Hsla) -> impl IntoElement {
    let half = div().absolute().bg(color);
    let half = match edge {
        Edge::Left => half.top_0().bottom_0().w(px(8.)).left_0(),
        Edge::Right => half.top_0().bottom_0().w(px(8.)).right_0(),
        Edge::Top => half.left_0().right_0().h(px(6.)).top_0(),
        Edge::Bottom => half.left_0().right_0().h(px(6.)).bottom_0(),
    };
    div()
        .relative()
        .w(px(19.))
        .h(px(15.))
        .rounded(px(HALF_GLYPH_RADIUS))
        .border(px(1.5))
        .border_color(color)
        .overflow_hidden()
        .child(half)
}

fn picture(
    pointer: Point<Pixels>,
    fill: Hsla,
    palette: Palette,
    icon: AnyElement,
    title: gpui::SharedString,
) -> impl IntoElement {
    let (width, height) = PICTURE;
    let lights = PICTURE_LIGHTS.map(|color| {
        div()
            .size(px(PICTURE_LIGHT))
            .rounded(px(PICTURE_LIGHT / 2.))
            .bg(rgb(color))
    });
    let page = div()
        .absolute()
        .left(px(PICTURE_INSET))
        .right(px(PICTURE_INSET))
        .top(px(PICTURE_TOP))
        .bottom(px(PICTURE_INSET))
        .rounded(px(PICTURE_RADIUS - PICTURE_INSET))
        .bg(fill.blend(palette.plate(TARGET_PLATE)))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(TITLE_GAP))
        .px(px(FAVICON_DRAWN))
        .child(div().flex_none().child(icon))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(text::SMALL))
                .text_color(palette.text(TARGET_TEXT))
                .child(title),
        );
    div()
        .absolute()
        .left(pointer.x - px(width / 2.))
        .top(pointer.y - px(height / 2.))
        .w(px(width))
        .h(px(height))
        .rounded(px(PICTURE_RADIUS))
        .bg(fill)
        .border(px(0.5))
        .border_color(Level::Popover.rim_in(&palette))
        .shadow(Level::Popover.shadow())
        .child(
            div()
                .absolute()
                .left(px(8.))
                .top(px(6.))
                .flex()
                .gap(px(4.))
                .children(lights),
        )
        .child(page)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{Bounds, Entity, Pixels, Point, TestAppContext, point, px, size};

    use super::{Edge, Side, grown_at, target_bounds};
    use crate::shell::drag::detents::shell_with;
    use crate::shell::{Folders, Shell, Split, recorder::Recorder};

    fn shown_alone(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>, Bounds<Pixels>) {
        let (shell, host) = shell_with(cx, &[], &[10, 11, 12], Folders::default());
        let card = shell.update(cx, |shell, cx| {
            shell.set_selected(10, cx);
            shell.viewport = size(px(1200.), px(800.));
            shell.page_frame(shell.viewport).0
        });
        host.take();
        (shell, host, card)
    }

    fn in_page(card: Bounds<Pixels>, at: Point<Pixels>) -> Point<Pixels> {
        at - card.origin
    }

    #[test]
    fn the_drop_zone_fills_the_nearer_half_inset_from_the_page() {
        let card = Bounds::new(point(px(100.), px(20.)), size(px(1000.), px(700.)));
        let right = super::zone_bounds(card, Side::Right);
        assert_eq!(right.right(), card.right() - px(14.));
        assert_eq!(right.size.width, px(480.));
        assert_eq!(right.top(), card.top() + px(14.));
        assert_eq!(right.bottom(), card.bottom() - px(14.));
        let left = super::zone_bounds(card, Side::Left);
        assert_eq!(left.left(), card.left() + px(14.));
        assert_eq!(left.size, right.size);
    }

    #[gpui::test]
    fn a_link_let_go_on_a_target_opens_in_a_pane_there(cx: &mut TestAppContext) {
        let url = "https://example.org/";
        for (edge, left, stacked) in [
            (Edge::Left, true, false),
            (Edge::Top, true, true),
            (Edge::Bottom, false, true),
        ] {
            let (shell, host, card) = shown_alone(cx);
            let point = in_page(card, target_bounds(card, edge, grown_at(edge)).center());
            let edge = edge.name();
            let taken = shell.update(cx, |shell, cx| shell.link_over_page(10, point, url, cx));
            assert!(taken, "the {edge} target didn't take the link");
            assert!(
                shell.update(cx, |shell, cx| shell.link_dropped(10, point, cx)),
                "{edge}"
            );
            assert_eq!(
                host.take(),
                [format!("open split {url} 10 {left} {stacked}")],
                "{edge}"
            );
            assert!(shell.read_with(cx, |shell, _| shell.link_over.is_none()));
        }
    }

    #[gpui::test]
    fn a_link_off_the_targets_is_the_pages(cx: &mut TestAppContext) {
        let (shell, host, card) = shown_alone(cx);
        let middle = in_page(card, card.center());
        let near_left = point(card.size.width * 0.05, card.size.height * 0.1);
        let url = "https://example.org/";
        assert!(!shell.update(cx, |shell, cx| shell.link_over_page(10, near_left, url, cx)));
        assert!(!shell.update(cx, |shell, cx| shell.link_over_page(10, middle, url, cx)));
        assert!(
            shell.read_with(cx, |shell, _| shell.link_over.is_some()),
            "no targets shown"
        );
        assert!(!shell.update(cx, |shell, cx| shell.link_dropped(10, middle, cx)));
        assert!(host.take().is_empty());
        shell.update(cx, |shell, cx| {
            shell.link_over_page(10, near_left, url, cx);
            shell.link_left_page(cx);
        });
        assert!(shell.read_with(cx, |shell, _| shell.link_over.is_none()));

        shell.update(cx, |shell, cx| {
            let split = Split {
                tabs: vec![10, 11, 12],
                ..Default::default()
            };
            shell.set_tabs(
                1,
                Vec::new(),
                vec![10, 11, 12],
                vec![split],
                Folders::default(),
                cx,
            );
        });
        let left = point(px(30.), middle.y);
        assert!(!shell.update(cx, |shell, cx| shell.link_over_page(10, left, url, cx)));
        assert!(
            shell.read_with(cx, |shell, _| shell.link_over.is_none()),
            "a full split has none"
        );
    }

    #[gpui::test]
    fn one_target_shows_at_the_edge_nearest_the_pointer(cx: &mut TestAppContext) {
        let (shell, _host, card) = shown_alone(cx);
        let url = "https://example.org/";
        let at = |x: f32, y: f32| {
            let point = point(
                card.left() + card.size.width * x,
                card.top() + card.size.height * y,
            );
            in_page(card, point)
        };
        let mut shown = |x: f32, y: f32| {
            shell.update(cx, |shell, cx| {
                shell.link_over_page(10, at(x, y), url, cx);
                let over = &shell.link_over.as_ref().unwrap().over;
                (over.shown.0.name(), over.edge().map(Edge::name))
            })
        };
        shown(0.05, 0.1);
        assert_eq!(shown(0.3, 0.5), ("left", None));
        assert_eq!(shown(0.5, 0.3), ("top", None));
        assert_eq!(shown(0.6, 0.7), ("bottom", None));
        assert_eq!(shown(0.7, 0.5), ("right", None));
        let left = target_bounds(card, Edge::Left, grown_at(Edge::Left)).center();
        let left = ((left.x - card.left()) / card.size.width, 0.5);
        assert_eq!(shown(left.0, left.1), ("left", Some("left")));
        assert_eq!(
            shown(0.2, 0.17),
            ("left", Some("left")),
            "nearer the top, but under the left target"
        );
        assert_eq!(
            shown(0.5, 0.17),
            ("top", Some("top")),
            "out of the left target, into the top one"
        );
    }
}
