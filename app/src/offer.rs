use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, Global, Hsla, KeyBinding,
    Pixels, Point, SharedString, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, actions, div, point, prelude::*, px, size, svg,
};

use crate::{
    palette::{Ground, Palette, STATE_HOVERED, STATE_PRESSED},
    settling::Settling,
    shell,
    text_input::{FieldMenu, TextInput},
};

actions!(offer, [Accept, NotNow]);

pub use crate::tokens::offer::WIDTH;
pub const HEIGHT: f32 = INSET * 2.
    + TITLE_LINE
    + SITE_LINE
    + HEADER_GAP
    + ROW * 2.
    + ROW_GAP
    + BUTTONS_TOP
    + BUTTON_HEIGHT;
pub const RIGHT: f32 = shell::CARD_INSET + 8.;
pub const TOP: f32 = shell::CARD_INSET + 8.;
use crate::elevation::Level;
use crate::menu::Closed;
use crate::tokens::offer::BODY_LINE;
use crate::tokens::offer::BUTTON_GAP;
use crate::tokens::offer::BUTTON_HEIGHT;
use crate::tokens::offer::BUTTON_X;
use crate::tokens::offer::BUTTONS_TOP;
use crate::tokens::offer::CHEVRON;
use crate::tokens::offer::DETAIL;
use crate::tokens::offer::FIELD_X;
use crate::tokens::offer::GLYPH;
use crate::tokens::offer::HEADER_GAP;
use crate::tokens::offer::INSET;
use crate::tokens::offer::KEY;
use crate::tokens::offer::KEY_GAP;
use crate::tokens::offer::PLACEHOLDER;
use crate::tokens::offer::PLATE;
use crate::tokens::offer::PLATE_RADIUS;
use crate::tokens::offer::RADIUS;
use crate::tokens::offer::ROW;
use crate::tokens::offer::ROW_GAP;
use crate::tokens::offer::SITE_LINE;
use crate::tokens::offer::TITLE;
use crate::tokens::offer::TITLE_LINE;
use crate::tokens::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Save,
    Update,
    Address,
    Card,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub kind: Kind,
    pub title: SharedString,
    pub site: SharedString,
    pub username: SharedString,
    pub usernames: Vec<SharedString>,
    pub password_length: usize,
    pub accept: SharedString,
    pub decline: SharedString,
    pub never: Option<SharedString>,
    pub details: Vec<SharedString>,
}

impl Offer {
    fn of_login(&self) -> bool {
        matches!(self.kind, Kind::Save | Kind::Update)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Never,
    NotNow,
}

pub trait Host {
    fn show(&self);
    fn hide(&self);
    fn answer(&self, tab: u64, answer: Answer, username: &str);
}

thread_local! {
    static OFFERS: RefCell<HashMap<u64, Offer>> = RefCell::new(HashMap::new());
}

pub struct OfferPrompt {
    host: Rc<dyn Host>,
    look: Box<dyn Fn(&App) -> (Hsla, Palette)>,
    input: Entity<TextInput>,
    focus: FocusHandle,
    tab: u64,
    elsewhere: bool,
    settling: Settling,
}

#[derive(Default)]
struct OfferWindows(HashMap<u64, WindowHandle<OfferPrompt>>);

impl Global for OfferWindows {}

pub fn open(
    browser: u64,
    host: Rc<dyn Host>,
    look: impl Fn(&App) -> (Hsla, Palette) + 'static,
    cx: &mut App,
) -> Option<WindowHandle<OfferPrompt>> {
    if !cx.has_global::<OfferWindows>() {
        cx.bind_keys([
            KeyBinding::new("enter", Accept, Some("Offer")),
            KeyBinding::new("escape", NotNow, Some("Offer")),
        ]);
        cx.set_global(OfferWindows::default());
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            Level::Popover
                .panel_margin()
                .around(size(px(WIDTH), px(HEIGHT))),
        ))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::Floating,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let window = cx.open_window(options, |window, cx| {
        let input = cx.new(|cx| TextInput::new("Username", cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.new(|cx| OfferPrompt {
            host,
            look: Box::new(look),
            input,
            focus: cx.focus_handle(),
            tab: 0,
            elsewhere: false,
            settling: Settling::default(),
        })
    });
    match window {
        Ok(window) => {
            cx.global_mut::<OfferWindows>().0.insert(browser, window);
            Some(window)
        }
        Err(error) => {
            log!("couldn't open the password offer's window: {error}");
            None
        }
    }
}

pub fn window_closed(browser: u64, cx: &mut App) {
    if cx.has_global::<OfferWindows>() {
        cx.global_mut::<OfferWindows>().0.remove(&browser);
    }
}

fn windows(cx: &App) -> Vec<WindowHandle<OfferPrompt>> {
    let windows = cx.try_global::<OfferWindows>();
    windows.map_or(Vec::new(), |windows| windows.0.values().copied().collect())
}

pub fn changed(tab: u64, offer: Option<Offer>, cx: &mut App) {
    match &offer {
        Some(offer) => match offer.kind {
            Kind::Save | Kind::Update => log!(
                "browser: offer {tab} {} {}",
                if offer.kind == Kind::Save {
                    "save"
                } else {
                    "update"
                },
                offer.usernames.len()
            ),
            Kind::Address | Kind::Card => log!(
                "browser: offer {tab} {} {}",
                if offer.kind == Kind::Address {
                    "address"
                } else {
                    "card"
                },
                offer.details.len()
            ),
        },
        None => log!("browser: offer {tab} gone"),
    }
    OFFERS.with_borrow_mut(|offers| match offer {
        Some(offer) => offers.insert(tab, offer),
        None => offers.remove(&tab),
    });
    for window in windows(cx) {
        if window.read(cx).is_ok_and(|prompt| prompt.tab == tab) {
            show_offer(window, cx);
        }
    }
}

pub fn tab_shown(browser: u64, tab: u64, cx: &mut App) {
    let Some(window) = window_of(browser, cx) else {
        return;
    };
    let left = window
        .update(cx, |prompt, _, _| {
            prompt.elsewhere = false;
            (prompt.tab != tab).then(|| std::mem::replace(&mut prompt.tab, tab))
        })
        .ok()
        .flatten();
    if let Some(left) = left {
        let still_shown = windows(cx)
            .into_iter()
            .any(|window| window.read(cx).is_ok_and(|prompt| prompt.tab == left));
        if !still_shown {
            OFFERS.with_borrow_mut(|offers| offers.remove(&left));
        }
        show_offer(window, cx);
    }
}

pub fn page_elsewhere(browser: u64, elsewhere: bool, cx: &mut App) {
    let Some(window) = window_of(browser, cx) else {
        return;
    };
    window
        .update(cx, |prompt, _, _| prompt.elsewhere = elsewhere)
        .ok();
    show_offer(window, cx);
}

fn window_of(browser: u64, cx: &App) -> Option<WindowHandle<OfferPrompt>> {
    cx.try_global::<OfferWindows>()
        .and_then(|windows| windows.0.get(&browser))
        .copied()
}

pub fn typing(browser: u64, cx: &mut App) -> bool {
    let Some(offer) = window_of(browser, cx) else {
        return false;
    };
    (offer.update(cx, |prompt, window, cx| {
        prompt.offer().is_some()
            && !prompt.elsewhere
            && crate::text_input::window_typed_in(window, cx)
    }))
    .unwrap_or(false)
}

pub fn forget(tab: u64) {
    OFFERS.with_borrow_mut(|offers| offers.remove(&tab));
}

fn show_offer(window: WindowHandle<OfferPrompt>, cx: &mut App) {
    window
        .update(cx, |prompt, window, cx| {
            match prompt.offer().filter(|_| !prompt.elsewhere) {
                Some(offer) => {
                    match offer.of_login() {
                        true => window.focus(&prompt.input.focus_handle(cx), cx),
                        false => window.focus(&prompt.focus, cx),
                    }
                    prompt
                        .input
                        .update(cx, |input, cx| input.reset(offer.username, window, cx));
                    prompt.host.show();
                    prompt.settling.start(format!("offer {}", prompt.tab), cx);
                }
                None => prompt.host.hide(),
            }
            cx.notify();
        })
        .ok();
}

impl OfferPrompt {
    fn offer(&self) -> Option<Offer> {
        OFFERS.with_borrow(|offers| offers.get(&self.tab).cloned())
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let tab = self.tab;
        if answer != Answer::NotNow && !self.settling.settled(cx) {
            return;
        }
        if OFFERS
            .with_borrow_mut(|offers| offers.remove(&tab))
            .is_none()
        {
            return;
        }
        let username = self.input.read(cx).text().to_string();
        log!("browser: offer {tab} answered {answer:?}");
        self.host.answer(tab, answer, &username);
        self.host.hide();
        cx.notify();
    }

    fn accept(&mut self, _: &Accept, _: &mut Window, cx: &mut Context<Self>) {
        if crate::dismissal::submits([&self.input.clone()], cx) {
            self.answer(Answer::Accept, cx);
        }
    }

    fn not_now(&mut self, _: &NotNow, _: &mut Window, cx: &mut Context<Self>) {
        if crate::dismissal::Close::escape_from([&self.input.clone()], cx).is_some() {
            self.answer(Answer::NotNow, cx);
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(offer), Some(menu)) = (
            self.offer(),
            cx.try_global::<FieldMenu>().map(|menu| menu.0.clone()),
        ) else {
            return;
        };
        let items = offer
            .usernames
            .iter()
            .map(|username| (username.clone(), true))
            .collect();
        let input = self.input.clone();
        let usernames = offer.usernames;
        let chosen = Box::new(move |closed: Closed, window: &mut Window, cx: &mut App| {
            if let Some(username) = closed.chosen().and_then(|index| usernames.get(index)) {
                input.update(cx, |input, cx| input.reset(username.clone(), window, cx));
            }
        });
        menu(items, field_bottom_left(), false, window, chosen, cx);
    }
}

fn key(answer: Answer) -> Option<&'static str> {
    match answer {
        Answer::Accept => Some("enter"),
        Answer::NotNow => Some("escape"),
        Answer::Never => None,
    }
}

fn key_mark(key: &str, color: Hsla) -> gpui::AnyElement {
    match key {
        "enter" => svg()
            .path("icons/corner-down-left.svg")
            .size(px(GLYPH))
            .text_color(color)
            .into_any_element(),
        _ => div().text_color(color).child("esc").into_any_element(),
    }
}

fn field_bottom_left() -> Point<Pixels> {
    point(
        px(INSET),
        px(INSET + TITLE_LINE + SITE_LINE + HEADER_GAP + ROW),
    )
}

impl Render for OfferPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::text_input::drawing(window);
        let root = div()
            .key_context(shell::KEY_CONTEXT)
            .size_full()
            .font_family(crate::face::UI);
        let Some(offer) = self.offer() else {
            return root;
        };
        let (fill, palette) = (self.look)(cx);
        self.input.update(cx, |input, _| {
            input.set_colors(
                palette.gray(PLACEHOLDER),
                palette.accent.into(),
                palette.selection(),
            )
        });
        let button = |id: &'static str, label: SharedString, answer: Answer, default: bool| {
            let (rest, hovered, pressed, text) = if default {
                let label = Hsla::from(palette.accent_label);
                (
                    palette.accent.into(),
                    palette.accent_hovered(),
                    palette.accent_pressed(),
                    label,
                )
            } else {
                let hovered = palette.ground_state(Ground::Offer, PLATE, STATE_HOVERED);
                let pressed = palette.ground_state(Ground::Offer, PLATE, STATE_PRESSED);
                (
                    palette.ground_plate(Ground::Offer, PLATE),
                    hovered,
                    pressed,
                    palette.text(TITLE),
                )
            };
            div()
                .id(id)
                .flex_none()
                .h(px(BUTTON_HEIGHT))
                .px(px(BUTTON_X))
                .flex()
                .items_center()
                .gap(px(KEY_GAP))
                .rounded(px(PLATE_RADIUS))
                .bg(rest)
                .text_color(text)
                .hover(move |style| style.bg(hovered))
                .active(move |style| style.bg(pressed))
                .font_weight(FontWeight::MEDIUM)
                .child(label)
                .children(key(answer).map(|key| key_mark(key, text.opacity(KEY))))
                .on_click(cx.listener(move |prompt, _, _, cx| prompt.answer(answer, cx)))
        };
        let row = || {
            div()
                .flex_none()
                .h(px(ROW))
                .flex()
                .items_center()
                .pl(px(FIELD_X))
                .rounded(px(PLATE_RADIUS))
                .bg(palette.ground_plate(Ground::Offer, PLATE))
        };
        let chevron = div()
            .id("usernames")
            .flex_none()
            .mx(px((ROW - CHEVRON) / 2.))
            .size(px(CHEVRON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(PLATE_RADIUS))
            .hover(move |style| style.bg(palette.plate(STATE_HOVERED)))
            .active(move |style| style.bg(palette.plate(STATE_PRESSED)))
            .on_click(cx.listener(|prompt, _, window, cx| prompt.pick(window, cx)))
            .child(
                svg()
                    .path("icons/chevron-down.svg")
                    .size(px(GLYPH))
                    .text_color(palette.glyph(DETAIL)),
            );
        let username = row()
            .pr(px(FIELD_X))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.input.clone()),
            )
            .when(offer.usernames.len() > 1, |row| row.pr_0().child(chevron));
        let password = row()
            .overflow_hidden()
            .text_color(palette.gray(DETAIL))
            .child("•".repeat(offer.password_length));
        let first = offer.details.first().cloned().unwrap_or_default();
        let rest: Vec<&str> = offer
            .details
            .iter()
            .skip(1)
            .map(|line| line.as_ref())
            .collect();
        let line = |text: SharedString| {
            row()
                .pr(px(FIELD_X))
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let (first, second) = match offer.of_login() {
            true => (username, password),
            false => (
                line(first),
                line(rest.join(", ").into()).text_color(palette.gray(DETAIL)),
            ),
        };
        let buttons = div()
            .mt(px(BUTTONS_TOP))
            .flex()
            .gap(px(BUTTON_GAP))
            .children(
                offer
                    .never
                    .map(|never| button("never", never, Answer::Never, false)),
            )
            .child(div().flex_1())
            .child(button("decline", offer.decline, Answer::NotNow, false))
            .child(button("accept", offer.accept, Answer::Accept, true));
        root.child(
            Level::Popover.in_window(
                div()
                    .key_context("Offer")
                    .track_focus(&self.focus)
                    .on_action(cx.listener(Self::accept))
                    .on_action(cx.listener(Self::not_now))
                    .size_full()
                    .p(px(INSET))
                    .flex()
                    .flex_col()
                    .rounded(px(RADIUS))
                    .bg(fill)
                    .border_1()
                    .border_color(Level::Popover.rim_in(&palette))
                    .text_color(palette.text(TITLE))
                    .text_size(px(text::BODY))
                    .line_height(px(BODY_LINE))
                    .child(
                        div()
                            .line_height(px(TITLE_LINE))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(offer.title),
                    )
                    .child(
                        div()
                            .text_size(px(text::SMALL))
                            .line_height(px(SITE_LINE))
                            .text_color(palette.gray(DETAIL))
                            .truncate()
                            .child(offer.site),
                    )
                    .child(first.mt(px(HEADER_GAP)))
                    .child(second.mt(px(ROW_GAP)))
                    .child(buttons),
            ),
        )
    }
}

#[cfg(test)]
mod tests;
