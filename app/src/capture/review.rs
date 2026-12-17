use gpui::Size;

use super::*;

pub(super) const PROGRESS: &str = "Capture in Progress";
const MAX_TEXTURE: u32 = 8192;
const INSET: f32 = 3. * MARGIN;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Whole {
    Visible,
    FullPage,
}

impl Whole {
    pub fn name(self) -> &'static str {
        match self {
            Whole::Visible => "visible",
            Whole::FullPage => "full-page",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub frame: Bounds<Pixels>,
    pub radius: f32,
    pub look: Look,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Copy,
    Save,
    Retake,
    Cancel,
}

impl Choice {
    pub(super) const ALL: [Choice; 4] =
        [Choice::Copy, Choice::Save, Choice::Retake, Choice::Cancel];

    fn label(self) -> &'static str {
        match self {
            Choice::Copy => "Copy",
            Choice::Save => "Save…",
            Choice::Retake => "Retake",
            Choice::Cancel => "Cancel",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Choice::Copy => "icons/copy.svg",
            Choice::Save => "icons/download.svg",
            Choice::Retake => "icons/rotate-ccw.svg",
            Choice::Cancel => "icons/x.svg",
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Choice::Copy => "copy",
            Choice::Save => "save",
            Choice::Retake => "retake",
            Choice::Cancel => "cancel",
        }
    }
}

pub(super) struct Review {
    pub(super) tab: u64,
    pub(super) whole: Whole,
    pub(super) place: Place,
    pub(super) request: u64,
    pub(super) taken: Option<Taken>,
    pub(super) lit: Option<Choice>,
}

impl Review {
    fn waiting(&self) -> bool {
        self.taken
            .as_ref()
            .is_none_or(|taken| taken.request != self.request)
    }
}

pub(super) struct Taken {
    request: u64,
    pub(super) png: Rc<Vec<u8>>,
    pub(super) pixels: (u32, u32),
    preview: Option<Arc<RenderImage>>,
}

pub(super) struct Prepared {
    pub(super) pixels: (u32, u32),
    pub(super) preview: Option<Arc<RenderImage>>,
}

pub(super) fn scale_of(pixels: (u32, u32), frame: Bounds<Pixels>) -> f32 {
    let width = f32::from(frame.size.width);
    match width > 0. && pixels.0 > 0 {
        true => (pixels.0 as f32 / width).clamp(1., 4.),
        false => 1.,
    }
}

pub(super) fn bar_height() -> f32 {
    PADDING + ROW + PADDING
}

pub(super) fn room(page: Size<Pixels>) -> Bounds<Pixels> {
    let (width, height) = (f32::from(page.width), f32::from(page.height));
    let below = INSET + bar_height() + MARGIN;
    Bounds::new(
        point(px(INSET), px(INSET)),
        size(
            px((width - 2. * INSET).max(0.)),
            px((height - INSET - below).max(0.)),
        ),
    )
}

pub(super) fn fit(
    pixels: (u32, u32),
    scale: f32,
    room: Bounds<Pixels>,
) -> Option<(Bounds<Pixels>, (u32, u32))> {
    let (room_width, room_height) = (f32::from(room.size.width), f32::from(room.size.height));
    if pixels.0 == 0 || pixels.1 == 0 || room_width < 1. || room_height < 1. {
        return None;
    }
    let natural = (pixels.0 as f32 / scale, pixels.1 as f32 / scale);
    let ratio = (room_width / natural.0)
        .min(room_height / natural.1)
        .min(1.);
    let shown = size(px(natural.0 * ratio), px(natural.1 * ratio));
    let origin = room.origin
        + point(
            (room.size.width - shown.width) / 2.,
            (room.size.height - shown.height) / 2.,
        );
    let texture = |points: Pixels, most: u32| {
        ((f32::from(points) * scale).round() as u32).clamp(1, most.min(MAX_TEXTURE))
    };
    Some((
        Bounds::new(origin, shown),
        (
            texture(shown.width, pixels.0),
            texture(shown.height, pixels.1),
        ),
    ))
}

pub(super) fn prepare(png: &[u8], frame: Bounds<Pixels>) -> Option<Prepared> {
    let reader =
        || image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let pixels = reader().into_dimensions().ok()?;
    let scale = scale_of(pixels, frame);
    let preview = fit(pixels, scale, room(frame.size)).and_then(|(_, (width, height))| {
        let decoded = reader().decode().ok()?.into_rgba8();
        let mut small = match (width, height) == pixels {
            true => decoded,
            false => image::imageops::thumbnail(&decoded, width, height),
        };
        for pixel in small.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Some(Arc::new(RenderImage::new(vec![Frame::new(small)])))
    });
    Some(Prepared { pixels, preview })
}

pub fn review(tab: u64, whole: Whole, place: Place, cx: &mut App) {
    cx.defer(move |cx| {
        crate::lazy_window::ready::<Capture>(cx);
        update(cx, |capture, window, cx| {
            capture.begin_review(tab, whole, place, window, cx)
        });
    });
}

pub fn stale(tab: u64, cx: &mut App) {
    update(cx, |capture, window, cx| {
        capture.went_stale(tab, "stale", window, cx)
    });
}

impl Capture {
    fn begin_review(
        &mut self,
        tab: u64,
        whole: Whole,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = (self.review.as_ref()).is_some_and(|r| (r.tab, r.whole) == (tab, whole));
        self.close_review("toggle", window, cx);
        if again {
            return;
        }
        self.leave(Close::new(Why::Toggled, By::Keyboard), window, cx);
        let request = self.request();
        self.review = Some(Review {
            tab,
            whole,
            place,
            request,
            taken: None,
            lit: None,
        });
        log!("browser: capture review asked {}", whole.name());
        self.ask(cx);
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(review) = &self.review else {
            return;
        };
        let full_page = review.whole == Whole::FullPage;
        self.host
            .capture(review.tab, review.request, full_page, None);
        if full_page {
            cx.defer(|cx| toast::show(PROGRESS, None, PROGRESS_TIME, cx));
        }
    }

    pub(super) fn review_captured(
        &mut self,
        tab: u64,
        request: u64,
        png: &mut Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(review) = (self.review.as_ref()).filter(|r| (r.tab, r.request) == (tab, request))
        else {
            return false;
        };
        let (full_page, frame) = (review.whole == Whole::FullPage, review.place.frame);
        if full_page {
            cx.defer(|cx| toast::hide(PROGRESS, cx));
        }
        let Some(png) = png.take() else {
            self.close_review("no picture of the page", window, cx);
            return true;
        };
        let prepared = cx.background_spawn(async move {
            let prepared = prepare(&png, frame);
            (png, prepared)
        });
        cx.spawn_in(window, async move |capture, cx| {
            let (png, prepared) = prepared.await;
            capture
                .update_in(cx, |capture, window, cx| {
                    capture.reviewed(request, png, prepared, window, cx)
                })
                .ok();
        })
        .detach();
        true
    }

    fn reviewed(
        &mut self,
        request: u64,
        png: Vec<u8>,
        prepared: Option<Prepared>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.review.as_mut().filter(|r| r.request == request) else {
            return;
        };
        let Some(Prepared { pixels, preview }) = prepared else {
            return self.close_review("no picture of the page", window, cx);
        };
        let shown = review.taken.is_some();
        let old = review.taken.replace(Taken {
            request,
            png: Rc::new(png),
            pixels,
            preview,
        });
        if let Some(image) = old.and_then(|old| old.preview) {
            window.drop_image(image).ok();
        }
        let frame = review.place.frame;
        log!(
            "browser: capture review shown {} {}x{}",
            review.whole.name(),
            pixels.0,
            pixels.1
        );
        if !shown {
            window.focus(&self.focus, cx);
            self.host.show(frame);
            self.host.camera(false);
        }
        cx.notify();
    }

    pub(super) fn close_review(&mut self, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.review.take() else {
            return;
        };
        if review.whole == Whole::FullPage {
            cx.defer(|cx| toast::hide(PROGRESS, cx));
        }
        if review.taken.is_some() {
            self.host.hide();
        }
        self.host.end(review.tab);
        if let Some(image) = review.taken.and_then(|taken| taken.preview) {
            window.drop_image(image).ok();
        }
        log!("browser: capture review left ({why})");
        cx.notify();
    }

    pub(super) fn choose_review(
        &mut self,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.review.as_mut() else {
            return;
        };
        if choice == Choice::Cancel {
            return self.close_review("cancel", window, cx);
        }
        if review.waiting() {
            return;
        }
        log!("browser: capture review run {}", choice.name());
        match choice {
            Choice::Copy | Choice::Save => {
                let png = (review.taken.as_ref()).map(|taken| taken.png.to_vec());
                self.close_review(choice.name(), window, cx);
                let action = match choice {
                    Choice::Copy => Action::Copy,
                    _ => Action::Save,
                };
                self.done(action, png, cx);
            }
            Choice::Retake => {
                self.requests += 1;
                review.request = self.requests;
                review.lit = None;
                self.ask(cx);
                cx.notify();
            }
            Choice::Cancel => {}
        }
    }

    pub(super) fn review_return(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(review) = &self.review else {
            return false;
        };
        let choice = review.lit.unwrap_or(Choice::Copy);
        self.choose_review(choice, window, cx);
        true
    }

    pub(super) fn step_review(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(review) = self.review.as_mut().filter(|r| r.taken.is_some()) else {
            return false;
        };
        let last = Choice::ALL.len() - 1;
        let at = (review.lit).and_then(|lit| Choice::ALL.iter().position(|&c| c == lit));
        let to = match (at, forward) {
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
            (None, true) => 0,
            (None, false) => last,
        };
        review.lit = Some(Choice::ALL[to]);
        log!("browser: capture review lit {}", Choice::ALL[to].name());
        cx.notify();
        true
    }

    pub(super) fn went_stale(
        &mut self,
        tab: u64,
        why: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.review.as_ref().is_some_and(|r| r.tab == tab) {
            self.close_review(why, window, cx);
        }
        if self.session.as_ref().is_some_and(|s| s.tab == tab) {
            self.left(Close::new(Why::FocusLeft, By::Code), Some(why), window, cx);
        }
    }

    pub(super) fn render_review(&self, cx: &mut Context<Self>) -> Option<Vec<AnyElement>> {
        let review = self.review.as_ref()?;
        let taken = review.taken.as_ref()?;
        let Place {
            frame,
            radius,
            look,
        } = review.place;
        let (palette, plate) = (look.palette(), look.plate());
        let scrim = div()
            .id("capture-review-scrim")
            .absolute()
            .size_full()
            .rounded(px(radius))
            .bg(gpui::black().opacity(1. - DIM))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|capture, _: &MouseDownEvent, window, cx| {
                    capture.close_review("click", window, cx)
                }),
            );
        let (width, height) = taken.pixels;
        let pixels: SharedString = format!("{width} × {height}").into();
        let scale = scale_of(taken.pixels, frame);
        let picture = fit(taken.pixels, scale, room(frame.size)).map(|(shown, _)| {
            let Some(preview) = taken.preview.clone() else {
                let text = "Preview unavailable. Retake the capture or save the original PNG.";
                let area = room(frame.size);
                return div()
                    .absolute()
                    .left(area.left())
                    .top(area.top())
                    .w(area.size.width)
                    .h(area.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("capture-review-unavailable")
                            .relative()
                            .occlude()
                            .max_w(px(360.))
                            .p(px(ROW_X))
                            .rounded(px(RADIUS))
                            .bg(rgba(palette.fill))
                            .text_size(px(TEXT))
                            .text_color(rgba(palette.label))
                            .children(woven_ui::probe::track("capture-review-unavailable", text))
                            .child(text),
                    )
                    .into_any_element();
            };
            div()
                .id("capture-review-picture")
                .absolute()
                .left(shown.left())
                .top(shown.top())
                .w(shown.size.width)
                .h(shown.size.height)
                .shadow(Level::Popover.shadow())
                .bg(rgba(palette.fill))
                .occlude()
                .children(woven_ui::probe::track(
                    "capture-review-picture",
                    format!("{} {width}x{height}", review.whole.name()),
                ))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let square = Corners::default();
                            window
                                .paint_image(bounds, bounds, square, preview.clone(), 0, false)
                                .ok();
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .border_1()
                        .border_color(rgba(palette.rim)),
                )
                .into_any_element()
        });
        let waiting = review.waiting();
        let button = |choice: Choice| {
            let lit = review.lit == Some(choice);
            let off = waiting && choice != Choice::Cancel;
            let id = format!("capture-review-{}", choice.name());
            div()
                .id(SharedString::from(id.clone()))
                .relative()
                .children(woven_ui::probe::track(id, choice.label()))
                .h(px(ROW))
                .px(px(ROW_X))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(GAP))
                .rounded(px(ROW_RADIUS))
                .when(off, |button| button.opacity(0.5))
                .when(choice == Choice::Copy && !lit, |button| {
                    button.bg(rgba(palette.line))
                })
                .when(lit, |button| button.bg(plate.fill).text_color(plate.label))
                .when(!lit && !off, |button| {
                    button.hover(|style| style.bg(rgba(palette.line)))
                })
                .when(!off, |button| {
                    button.active(|style| style.bg(plate.pressed))
                })
                .on_click(cx.listener(move |capture, _, window, cx| {
                    capture.choose_review(choice, window, cx)
                }))
                .child(
                    svg()
                        .path(choice.glyph())
                        .size(px(GLYPH))
                        .flex_none()
                        .text_color(match lit {
                            true => plate.label,
                            false => rgba(palette.secondary),
                        }),
                )
                .child(choice.label())
        };
        let bar = div()
            .absolute()
            .left_0()
            .w_full()
            .top(frame.size.height - px(INSET + bar_height()))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("capture-review")
                    .relative()
                    .children(woven_ui::probe::track(
                        "capture-review",
                        review.whole.name(),
                    ))
                    .p(px(PADDING))
                    .flex()
                    .items_center()
                    .gap(px(PADDING))
                    .rounded(px(RADIUS))
                    .bg(rgba(palette.fill))
                    .shadow(Level::Popover.shadow())
                    .text_size(px(TEXT))
                    .text_color(rgba(palette.label))
                    .occlude()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .rounded(px(RADIUS))
                            .border_1()
                            .border_color(rgba(palette.rim)),
                    )
                    .child(
                        div()
                            .px(px(ROW_X))
                            .flex_none()
                            .text_color(rgba(palette.secondary))
                            .child(pixels),
                    )
                    .children(Choice::ALL.map(button)),
            );
        Some(
            [
                Some(scrim.into_any_element()),
                picture,
                Some(bar.into_any_element()),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    }
}
