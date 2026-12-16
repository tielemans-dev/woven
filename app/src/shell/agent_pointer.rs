use std::time::Duration;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Context, Pixels, Point, SharedString, Task, Window, div, point,
    prelude::*, px, rgb, size, svg,
};

use super::{Shell, panes::pane_frames};
use crate::tokens::shell::agent_pointer::{
    LABEL_HEIGHT, LABEL_INSET, LABEL_SIZE, LIGHT_ON_PRIMARY, LIGHT_PRIMARY, ON_PRIMARY, POINTER,
    PRIMARY, RING, RING_OUTSET, RING_RADIUS, TAG_HEIGHT, TAG_INSET, TAG_RADIUS, TAG_SIZE,
};

const GLIDE: f32 = 0.26;
const RING_IN: f32 = 0.12;
const HOLD: f32 = 1.6;
const FADE: f32 = 0.2;
const ARRIVAL: f32 = 36.;
const TIP: f32 = 4. / 24.;

pub(super) struct AgentPointer {
    tab: u64,
    tag: SharedString,
    from: Point<Pixels>,
    element: Bounds<Pixels>,
    since: Instant,
    tile: bool,
    _going: Task<()>,
}

impl AgentPointer {
    fn tip(&self, t: f32, still: bool) -> Point<Pixels> {
        let to = self.element.center();
        let way = if still { 1. } else { ease_out(t / GLIDE) };
        self.from + (to - self.from) * way
    }
}

impl Shell {
    pub fn agent_pointing(
        &mut self,
        tab: u64,
        tag: SharedString,
        element: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some((frame, scale)) = self.pane_of(tab) else {
            return;
        };
        let center = element.center();
        if element.size.width <= px(0.)
            || element.size.height <= px(0.)
            || !Bounds::new(Point::default(), frame.size)
                .contains(&point(center.x * scale, center.y * scale))
        {
            return;
        }
        let tile = self.is_task_tile(tab);
        let still = crate::motion::still(cx);
        let from = (self.agent_pointer.as_ref())
            .filter(|pointer| pointer.tab == tab && pointer.tile == tile)
            .map(|pointer| pointer.tip(pointer.since.elapsed().as_secs_f32(), still))
            .unwrap_or_else(|| element.center() - point(px(ARRIVAL), px(ARRIVAL)));
        log!(
            "browser: agent pointer {tab} {tag} at {} {} {} {}",
            f32::from(element.origin.x),
            f32::from(element.origin.y),
            f32::from(element.size.width),
            f32::from(element.size.height)
        );
        let going = cx.spawn(async move |shell, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(GLIDE + HOLD))
                .await;
            if shell.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_secs_f32(FADE))
                .await;
            _ = shell.update(cx, |shell, cx| shell.clear_agent_pointer(tab, cx));
        });
        let since = Instant::now();
        self.agent_pointer = Some(AgentPointer {
            tab,
            tag,
            from,
            element,
            since,
            tile,
            _going: going,
        });
        cx.notify();
    }

    pub(super) fn clear_agent_pointer(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.agent_pointer.as_ref().is_some_and(|p| p.tab == tab) {
            self.agent_pointer = None;
            log!("browser: agent pointer gone");
            cx.notify();
        }
    }

    fn is_task_tile(&self, tab: u64) -> bool {
        self.task_tile.get().is_some_and(|(id, _)| id == tab)
    }

    pub(super) fn agent_pointer_shown(&self) -> bool {
        self.agent_pointer.as_ref().is_some_and(|p| {
            p.tile == self.is_task_tile(p.tab)
                && p.since.elapsed().as_secs_f32() < GLIDE + HOLD + FADE
                && self.pane_of(p.tab).is_some()
                && !crate::title_log::protected(p.tab)
                && !crate::agents::sign_in::quiet(p.tab)
        })
    }

    pub(super) fn expired_pointer(&self, cx: &App) -> Option<u64> {
        let tab = self.agent_pointer.as_ref()?.tab;
        (!self.agent_pointer_shown()
            || crate::agents::global(cx).is_none_or(|a| !a.read(cx).pointer_allowed(tab, cx)))
        .then_some(tab)
    }

    pub fn over_page(&self, window: &mut Window, cx: &App) -> AnyElement {
        div()
            .size_full()
            .relative()
            .child(self.drop_targets(window))
            .children(self.download_flight_drawn(window, cx))
            .children(self.agent_pointer_drawn(window, cx))
            .into_any_element()
    }

    fn pane_of(&self, tab: u64) -> Option<(Bounds<Pixels>, f32)> {
        if self.private() || self.new_tab || tab == 0 {
            return None;
        }
        if let Some((watched, place)) = self.task_tile.get()
            && watched == tab
        {
            let width = f32::from(self.agent_page_size().width).max(1.);
            return Some((place, f32::from(place.size.width) / width));
        }
        if self.selected == 0 || self.browser.shown_now() != self.selected {
            return None;
        }
        let (frame, _) = self.page_frame(self.viewport);
        let panes = self.panes(self.selected);
        let index = panes.iter().position(|&pane| pane == tab)?;
        let (stacked, shares) = (self.stacked(self.selected), self.shares(self.selected));
        pane_frames(frame, panes.len(), stacked, &shares)
            .get(index)
            .map(|&pane| (pane, 1.))
    }

    fn agent_pointer_drawn(&self, window: &mut Window, cx: &App) -> Option<AnyElement> {
        let pointer = self.agent_pointer.as_ref()?;
        if !self.agent_pointer_shown()
            || crate::agents::global(cx).is_none_or(|a| a.read(cx).hides_pointer(pointer.tab))
        {
            return None;
        }
        let (pane, scale) = self.pane_of(pointer.tab)?;
        let (primary, on_primary) = pointer_inks(&self.palette);
        let name = SharedString::from("Agent");
        let t = pointer.since.elapsed().as_secs_f32();
        let still = crate::motion::still(cx);
        if !still && (t < GLIDE + RING_IN || t > GLIDE + HOLD) {
            window.request_animation_frame();
        }
        let ring_in = if still {
            1.
        } else {
            ((t - GLIDE) / RING_IN).clamp(0., 1.)
        };
        let shown = if still {
            1.
        } else {
            1. - ((t - GLIDE - HOLD) / FADE).clamp(0., 1.)
        };
        let tip = pointer.tip(t, still);
        let tip = point(tip.x * scale, tip.y * scale);
        let element = pointer.element;
        let element = Bounds::new(
            point(element.origin.x * scale, element.origin.y * scale),
            size(element.size.width * scale, element.size.height * scale),
        );
        let ring = element.dilate(px(RING_OUTSET));
        let tag_top = match ring.top() - px(TAG_HEIGHT) < px(0.) {
            true => ring.bottom() + px(2.),
            false => ring.top() - px(TAG_HEIGHT) - px(2.),
        };
        let chip = |text: SharedString, size: f32, height: f32, inset: f32, radius: f32| {
            div()
                .absolute()
                .h(px(height))
                .px(px(inset))
                .flex()
                .items_center()
                .rounded(px(radius))
                .bg(rgb(primary))
                .text_size(px(size))
                .text_color(rgb(on_primary))
                .font_weight(gpui::FontWeight::MEDIUM)
                .whitespace_nowrap()
                .child(text)
        };
        let pointer_box = px(POINTER);
        let page = div()
            .absolute()
            .left(pane.left())
            .top(pane.top())
            .w(pane.size.width)
            .h(pane.size.height)
            .overflow_hidden()
            .opacity(shown)
            .child(
                div()
                    .absolute()
                    .left(ring.left())
                    .top(ring.top())
                    .w(ring.size.width)
                    .h(ring.size.height)
                    .rounded(px(RING_RADIUS))
                    .border(px(RING))
                    .border_color(rgb(primary))
                    .opacity(ring_in),
            )
            .child(
                chip(
                    if pointer.tile {
                        name.clone()
                    } else {
                        pointer.tag.clone()
                    },
                    TAG_SIZE,
                    TAG_HEIGHT,
                    TAG_INSET,
                    TAG_RADIUS,
                )
                .left(ring.left())
                .top(tag_top)
                .opacity(ring_in),
            )
            .children(
                [
                    ("icons/mouse-pointer-2-outline.svg", on_primary),
                    ("icons/mouse-pointer-2.svg", primary),
                ]
                .map(|(glyph, ink)| {
                    svg()
                        .absolute()
                        .left(tip.x - pointer_box * TIP)
                        .top(tip.y - pointer_box * TIP)
                        .size(pointer_box)
                        .path(glyph)
                        .text_color(rgb(ink))
                }),
            )
            .when(!pointer.tile, |page| {
                page.child(
                    chip(
                        name,
                        LABEL_SIZE,
                        LABEL_HEIGHT,
                        LABEL_INSET,
                        LABEL_HEIGHT / 2.,
                    )
                    .left(tip.x + pointer_box * 0.75)
                    .top(tip.y + pointer_box * 0.75),
                )
            });
        Some(page.into_any_element())
    }
}

pub(super) fn pointer_inks(palette: &super::Palette) -> (u32, u32) {
    (
        palette.toned(PRIMARY, LIGHT_PRIMARY),
        palette.toned(ON_PRIMARY, LIGHT_ON_PRIMARY),
    )
}

fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress.clamp(0., 1.)).powi(3)
}
