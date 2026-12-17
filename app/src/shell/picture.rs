use std::time::Instant;
use std::{
    cell::RefCell,
    collections::HashMap,
    mem::replace,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use gpui::{
    AnyElement, AsyncApp, Bounds, Context, Corners, MouseButton, Pixels, RenderImage, WeakEntity,
    Window, canvas, div, hsla, point, prelude::*, px, size,
};
use image::{Frame, RgbaImage};

use super::{Shell, new_space::ease_out};
use crate::elevation::Level;

use crate::tokens::shell::picture::REST;
const STEP_BACK: f32 = 0.2;
use crate::tokens::shell::picture::RIM;
use crate::tokens::shell::picture::VEIL;

static REQUESTS: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_request() -> u64 {
    REQUESTS.fetch_add(1, Ordering::Relaxed)
}

thread_local! {
    static SHOWN: RefCell<HashMap<u64, (Weak<RenderImage>, (f32, f32))>> =
        RefCell::new(HashMap::new());
}

pub fn picture_answered(
    shells: Vec<WeakEntity<Shell>>,
    request: u64,
    picture: Option<PagePicture>,
    cx: &AsyncApp,
) {
    cx.spawn(async move |cx| {
        for shell in shells {
            shell
                .update(cx, |shell, cx| {
                    shell.page_pictured(request, picture.clone(), cx)
                })
                .ok();
        }
    })
    .detach();
}

#[derive(Clone)]
pub struct PagePicture {
    image: Arc<RenderImage>,
    size: (f32, f32),
}

impl PagePicture {
    pub fn from_bgra(bgra: Vec<u8>, width: u32, height: u32) -> Option<Self> {
        let image = RgbaImage::from_raw(width, height, bgra)?;
        Some(Self {
            image: Arc::new(RenderImage::new(vec![Frame::new(image)])),
            size: (width as f32, height as f32),
        })
    }

    pub fn kept(plate: &crate::agents::kept::cards::Plate) -> Self {
        let (width, height) = plate.size;
        Self {
            image: plate.image.clone(),
            size: (width as f32, height as f32),
        }
    }

    fn shown(tab: u64) -> Option<Self> {
        SHOWN.with_borrow(|shown| {
            let (image, size) = shown.get(&tab)?;
            Some(Self {
                image: image.upgrade()?,
                size: *size,
            })
        })
    }

    fn share(&self, tab: u64) {
        SHOWN.with_borrow_mut(|shown| {
            shown.retain(|_, (image, _)| image.strong_count() > 0);
            shown.insert(tab, (Arc::downgrade(&self.image), self.size));
        });
    }
}

#[derive(Clone, Copy)]
struct Move {
    start: Instant,
    from: f32,
    to: f32,
    duration: f32,
}

impl Move {
    fn step_back(cx: &gpui::App) -> Self {
        Self {
            start: crate::motion::start_at(cx.background_executor().now(), cx),
            from: 1.,
            to: REST,
            duration: STEP_BACK,
        }
    }

    fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.duration;
        self.from + (self.to - self.from) * ease_out(t)
    }

    fn done(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start).as_secs_f32() >= self.duration
    }
}

pub(super) struct Picture {
    tab: u64,
    request: u64,
    pending: bool,
    again: bool,
    image: Option<PagePicture>,
    drawn: bool,
    motion: Option<Move>,
    taken: bool,
}

impl Picture {
    fn scale(&self, now: Instant) -> f32 {
        self.motion.map_or(REST, |motion| motion.at(now))
    }
}

impl Shell {
    pub fn page_elsewhere(&mut self, tab: u64, cx: &mut Context<Self>) {
        if tab == 0 {
            return self.drop_picture(cx);
        }
        if tab != self.selected
            || self
                .picture
                .as_ref()
                .is_some_and(|picture| picture.tab == tab)
        {
            return;
        }
        self.drop_picture(cx);
        let image = PagePicture::shown(tab);
        self.picture = Some(Picture {
            tab,
            request: 0,
            pending: false,
            again: false,
            motion: image.is_some().then(|| Move::step_back(cx)),
            image,
            drawn: false,
            taken: false,
        });
        self.ask_picture(cx);
        cx.notify();
    }

    pub(super) fn pictured(&self, tab: u64) -> bool {
        self.picture
            .as_ref()
            .is_some_and(|picture| picture.tab == tab)
    }

    pub(super) fn selected_for_picture(&mut self, tab: u64, cx: &mut Context<Self>) {
        if !self.pictured(tab) {
            self.drop_picture(cx);
        }
    }

    pub(super) fn refresh_picture(&mut self, cx: &mut Context<Self>) {
        let seen = self
            .picture
            .as_ref()
            .is_some_and(|picture| picture.image.is_some() && !picture.pending && !picture.taken);
        if seen {
            self.ask_picture(cx);
        }
    }

    pub(super) fn picture_page_changed(&mut self, tab: u64, cx: &mut Context<Self>) {
        let Some(picture) = self
            .picture
            .as_mut()
            .filter(|picture| picture.tab == tab && !picture.taken)
        else {
            return;
        };
        if picture.pending {
            picture.again = true;
            return;
        }
        self.ask_picture(cx);
    }

    fn ask_picture(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = &mut self.picture else {
            return;
        };
        picture.request = next_request();
        picture.pending = true;
        let (tab, request) = (picture.tab, picture.request);
        let window = self.browser.window();
        crate::log_handover("picture asked", &format!("window {window}, tab {tab}"));
        self.browser.page_picture(tab, request, cx);
    }

    fn drop_picture(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = self.picture.take() else {
            return;
        };
        if let Some(shown) = picture.image {
            self.stale_pictures.push(shown.image);
            let window = self.browser.window();
            crate::log_handover(
                "picture dropped",
                &format!("window {window}, tab {}", picture.tab),
            );
        }
        cx.notify();
    }

    pub fn page_pictured(
        &mut self,
        request: u64,
        image: Option<PagePicture>,
        cx: &mut Context<Self>,
    ) {
        let window = self.browser.window();
        let Some(picture) = self
            .picture
            .as_mut()
            .filter(|picture| picture.request == request)
        else {
            return;
        };
        picture.pending = false;
        if replace(&mut picture.again, false) {
            self.ask_picture(cx);
        }
        let Some(picture) = self.picture.as_mut() else {
            return;
        };
        let Some(image) = image else {
            return;
        };
        image.share(picture.tab);
        if picture.image.is_none() {
            picture.motion = Some(Move::step_back(cx));
        }
        if let Some(old) = picture.image.replace(image) {
            self.stale_pictures.push(old.image);
        }
        picture.drawn = false;
        crate::log_handover(
            "picture shown",
            &format!("window {window}, tab {}", picture.tab),
        );
        log!("browser: window {window} pictures tab {}", picture.tab);
        cx.notify();
    }

    fn press_picture(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = self.picture.as_mut() else {
            return;
        };
        if picture.taken || picture.image.is_none() {
            return;
        }
        picture.taken = true;
        let tab = picture.tab;
        log!("browser: command select via picture");
        self.select(tab, cx);
    }

    fn picture_card(&self) -> Bounds<Pixels> {
        let (frame, _) = self.page_frame(self.viewport);
        let panes = self.panes(self.selected);
        let focused = panes
            .iter()
            .position(|&pane| pane == self.selected)
            .unwrap_or(0);
        self.current_frames(frame)[focused]
    }

    pub(super) fn picture_bounds(&self, now: Instant) -> Option<Bounds<Pixels>> {
        let picture = self.picture.as_ref()?;
        let ready = picture.image.as_ref()?;
        Some(fit(self.picture_card(), ready.size, picture.scale(now)))
    }

    pub(super) fn step_picture(&mut self, window: &mut Window, cx: &gpui::App) {
        for image in self.stale_pictures.drain(..) {
            window.drop_image(image).ok();
        }
        let now = cx.background_executor().now();
        let id = self.browser.window();
        let Some(picture) = &mut self.picture else {
            return;
        };
        if picture.image.is_some() && !std::mem::replace(&mut picture.drawn, true) {
            crate::log_handover(
                "picture drawn",
                &format!("window {id}, tab {}", picture.tab),
            );
        }
        let Some(motion) = picture.motion else {
            return;
        };
        if !motion.done(now) {
            window.request_animation_frame();
        } else {
            picture.motion = None;
            log!("browser: window {id} picture rests");
        }
    }

    pub(super) fn picture_element(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picture = self.picture.as_ref()?;
        let ready = picture.image.as_ref()?;
        let now = cx.background_executor().now();
        let bounds = self.picture_bounds(now)?;
        let scale = picture.scale(now);
        let veil = VEIL * (1. - (scale - REST) / (1. - REST)).clamp(0., 1.);
        let image = ready.image.clone();
        let radius = px(self.card_radius());
        let picture = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let corners = Corners::all(radius);
                window
                    .paint_image(bounds, bounds, corners, image.clone(), 0, false)
                    .ok();
            },
        )
        .absolute()
        .size_full();
        Some(
            div()
                .id("page-picture")
                .group("page-picture")
                .absolute()
                .left(bounds.left())
                .top(bounds.top())
                .w(bounds.size.width)
                .h(bounds.size.height)
                .rounded(radius)
                .shadow(Level::Resting.shadow())
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|shell, _, _, cx| {
                        cx.stop_propagation();
                        shell.press_picture(cx);
                    }),
                )
                .child(picture)
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .rounded(radius)
                        .bg(hsla(0., 0., 0., veil))
                        .group_hover("page-picture", |veil| veil.bg(gpui::transparent_black())),
                )
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .rounded(radius)
                        .border(px(RIM))
                        .border_color(Level::Resting.rim()),
                )
                .into_any_element(),
        )
    }
}

fn fit(card: Bounds<Pixels>, picture: (f32, f32), scale: f32) -> Bounds<Pixels> {
    let (card_width, card_height) = (f32::from(card.size.width), f32::from(card.size.height));
    let (room_width, room_height) = (card_width * scale, card_height * scale);
    let zoom = (room_width / picture.0).min(room_height / picture.1);
    let (width, height) = (picture.0 * zoom, picture.1 * zoom);
    Bounds::new(
        point(
            card.left() + px((card_width - width) / 2.),
            card.top() + px((card_height - height) / 2.),
        ),
        size(px(width), px(height)),
    )
}

#[cfg(test)]
mod tests;
