use std::time::Instant;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, Focusable, FontWeight, Global,
    Hsla, Image, KeyBinding, MouseButton, Pixels, Point, SharedString, Stateful, Subscription,
    Task, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions,
    accesskit::{Role, Toggled},
    actions, canvas, div, img, point,
    prelude::*,
    px, rgb, size, svg,
};

use crate::{
    dismissal::{By, Close, FocusReturn, Returned, Why},
    menu::{Closed, EntriesMenu},
    motion::{LARGE, large, large_opacity},
    palette::{self, Float, STATE_PRESSED, ink_states},
    settling::Settling,
    shell::MenuEntry,
    text_input::{Colors, TextInput},
};

actions!(dialog, [Confirm, Cancel, NextField]);

use crate::elevation::Level;
use crate::tokens::button::SECONDARY;
use crate::tokens::dialog::ACTION;
use crate::tokens::dialog::ACTION_HOVERED;
use crate::tokens::dialog::ALSO_GAP;
use crate::tokens::dialog::BUTTON_HEIGHT;
use crate::tokens::dialog::BUTTON_INSET;
use crate::tokens::dialog::BUTTON_RADIUS;
use crate::tokens::dialog::BUTTONS_TOP;
use crate::tokens::dialog::BUTTONS_UNDER_TITLE;
use crate::tokens::dialog::CANCEL_BORDER;
use crate::tokens::dialog::CANCEL_FILL;
use crate::tokens::dialog::CANCEL_HOVERED;
use crate::tokens::dialog::CANCEL_TEXT;
use crate::tokens::dialog::CHIP_END;
use crate::tokens::dialog::CHIP_GAP;
use crate::tokens::dialog::CHIP_HEIGHT;
use crate::tokens::dialog::CHIP_RADIUS;
use crate::tokens::dialog::DETAIL;
use crate::tokens::dialog::DETAIL_LINE;
use crate::tokens::dialog::DETAIL_TOP;
use crate::tokens::dialog::DIM;
use crate::tokens::dialog::DIM_OPACITY;
use crate::tokens::dialog::ESC_FILL;
use crate::tokens::dialog::ESC_TEXT;
use crate::tokens::dialog::ICON;
use crate::tokens::dialog::ICON_GAP;
use crate::tokens::dialog::LABEL_X;
use crate::tokens::dialog::LIST_GAP;
use crate::tokens::dialog::LIST_TOP;
use crate::tokens::dialog::PANE_MARGIN;
use crate::tokens::dialog::RADIUS;
use crate::tokens::dialog::REST_DIM_OPACITY;
use crate::tokens::dialog::RETURN_BORDER;
use crate::tokens::dialog::RETURN_FILL;
use crate::tokens::dialog::RETURN_GLYPH;
use crate::tokens::dialog::RETURN_WIDTH;
use crate::tokens::dialog::SUBLINE;
use crate::tokens::dialog::SUBLINE_INDENT;
use crate::tokens::dialog::SUBLINE_TEXT;
use crate::tokens::dialog::TEXT;
use crate::tokens::dialog::TEXT_INSET;
use crate::tokens::dialog::TITLE_LINE;
use crate::tokens::dialog::WIDTH;
use crate::tokens::dialog::{
    CHECK_BOX, CHECK_GAP, CHECK_GLYPH, CHECK_RADIUS, CHECK_TOP, FIELD_GAP, FIELD_PLACEHOLDER,
    FIELD_TEXT, FIELDS_TOP,
};
use crate::tokens::text;
const PAGE_ANSWERED_AS_IT_LEAVES: bool = cfg!(target_os = "linux");
const LETS_GO_AS_IT_LEAVES: bool = cfg!(target_os = "macos");
const DROP: f32 = 32.;

pub struct Question {
    pub icon: Option<Arc<Image>>,
    pub message: SharedString,
    pub detail: SharedString,
    pub list: Vec<(SharedString, Vec<SharedString>)>,
    pub action: SharedString,
    pub cancel: SharedString,
    pub tone: Tone,
    pub also: Option<(SharedString, Box<dyn FnOnce(&mut App)>)>,
    pub fields: Vec<Field>,
    pub check: Option<SharedString>,
    pub choice: Option<Choice>,
    pub on_return: Return,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Return {
    Action,
    Cancel,
    Nothing,
}

pub struct Field {
    pub placeholder: SharedString,
    pub text: SharedString,
    pub secure: bool,
    pub rows: Option<usize>,
}

pub struct Choice {
    pub label: SharedString,
    pub options: Vec<SharedString>,
    pub chosen: Rc<Cell<usize>>,
}

pub struct Reply {
    pub accept: bool,
    pub texts: Vec<String>,
    pub checked: bool,
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Reply {{ accept: {}, fields: {}, checked: {} }}",
            self.accept,
            self.texts.len(),
            self.checked
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Destructive,
    Accent,
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Action,
    Also,
    Cancel,
}

pub trait Host {
    fn show(&self, window: Option<u64>, over: Option<Bounds<Pixels>>, keyboard: bool);
    fn hide(&self);
    fn hold_keys(&self) {}
    fn let_go(&self) {}
    fn give_held_keys(&self) {}
}

#[derive(Clone, Copy)]
struct Pose {
    dim: f32,
    opacity: f32,
    raised: f32,
}

impl Pose {
    fn arriving(seconds: f32) -> Self {
        let t = (seconds / LARGE).min(1.);
        Pose {
            dim: t,
            opacity: large_opacity(seconds),
            raised: DROP * (1. - large(seconds)),
        }
    }

    fn leaving(self, seconds: f32) -> Self {
        let t = (seconds / LARGE).min(1.);
        Pose {
            dim: self.dim * (1. - t),
            opacity: self.opacity * (1. - t),
            raised: self.raised + (DROP - self.raised) * large(seconds),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    User,
    Chrome,
    Account,
    Page,
}

impl Source {
    fn grants(self) -> bool {
        matches!(self, Source::Chrome | Source::Account)
    }
}

struct Request {
    question: Question,
    source: Source,
    window: Option<u64>,
    over: Option<(Bounds<Pixels>, f32)>,
    page: Option<(u64, u64)>,
    rests: bool,
    focus_pane: Option<Rc<dyn Fn(&mut App)>>,
    answered: Box<dyn FnOnce(Reply, &mut App)>,
}

struct Asked {
    window: Option<u64>,
    question: Question,
    also: Option<SharedString>,
    also_chosen: Option<Box<dyn FnOnce(&mut App)>>,
    source: Source,
    over: Option<(Bounds<Pixels>, f32)>,
    page: Option<(u64, u64)>,
    rests: bool,
    focus_pane: Option<Rc<dyn Fn(&mut App)>>,
    fields: Vec<Entity<TextInput>>,
    checked: bool,
    answered: Option<Box<dyn FnOnce(Reply, &mut App)>>,
    asked: Instant,
    shown: Option<Instant>,
    settled: bool,
    settling: Settling,
    answered_at: Option<(Instant, Pose)>,
    cancelling_press: bool,
    _leave: Option<Task<()>>,
    hovered: Option<&'static str>,
    drawn_hover: Option<&'static str>,
    pressed: Option<&'static str>,
    drawn_press: Option<&'static str>,
    drawn_tone: Option<palette::Tone>,
    buttons_drawn: Rc<RefCell<HashMap<&'static str, Point<Pixels>>>>,
    check_drawn: Rc<Cell<CheckDrawn>>,
    choice_drawn: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(Clone, Copy, Default, Debug)]
struct CheckDrawn {
    card: Bounds<Pixels>,
    check: Bounds<Pixels>,
    label: Bounds<Pixels>,
}

fn drawn_into(
    drawn: &Rc<Cell<CheckDrawn>>,
    put: fn(&mut CheckDrawn, Bounds<Pixels>),
) -> impl IntoElement + use<> {
    let drawn = drawn.clone();
    canvas(
        move |bounds, _, _| {
            let mut now = drawn.get();
            put(&mut now, bounds);
            drawn.set(now);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Asked {
    fn arrived_for(&self) -> f32 {
        self.shown.map_or(0., |shown| shown.elapsed().as_secs_f32())
    }

    fn pose(&self) -> Pose {
        match self.answered_at {
            Some((at, from)) => from.leaving(at.elapsed().as_secs_f32()),
            None => Pose::arriving(self.arrived_for()),
        }
    }

    fn drawn(&self, cx: &App) -> Pose {
        let pose = self.pose();
        Pose {
            raised: crate::motion::offset(pose.raised, cx),
            ..pose
        }
    }
}

pub struct Dialog {
    host: Rc<dyn Host>,
    focus: FocusHandle,
    asked: Option<Asked>,
    returns: Option<(FocusReturn, Vec<FocusHandle>)>,
    next: Option<Request>,
    next_account: Option<Request>,
    next_page: Option<Request>,
    _palette: Subscription,
}

struct DialogWindow(WindowHandle<Dialog>);

impl Global for DialogWindow {}

pub fn open(host: Rc<dyn Host>, cx: &mut App) -> Option<WindowHandle<Dialog>> {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(WIDTH), px(WIDTH)));
    open_at(host, bounds, false, cx)
}

pub fn open_at(
    host: Rc<dyn Host>,
    bounds: Bounds<Pixels>,
    show: bool,
    cx: &mut App,
) -> Option<WindowHandle<Dialog>> {
    bind_keys(cx);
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
    let window = cx.open_window(options, |window, cx| {
        let dialog = cx.new(|cx| Dialog::new(host, cx));
        let asked = dialog.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            asked
                .update(cx, |dialog, cx| dialog.answer(Answer::Cancel, cx))
                .ok();
            false
        });
        dialog
    });
    match window {
        Ok(window) => {
            cx.set_global(DialogWindow(window));
            Some(window)
        }
        Err(error) => {
            log!("couldn't open the dialog's window: {error}");
            None
        }
    }
}

pub const KEY_CONTEXT: &str = "Dialog";

fn bind_keys(cx: &mut App) {
    struct DialogKeys;
    impl Global for DialogKeys {}
    if cx.has_global::<DialogKeys>() {
        return;
    }
    cx.set_global(DialogKeys);
    cx.bind_keys([
        KeyBinding::new("enter", Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("tab", NextField, Some(KEY_CONTEXT)),
    ]);
}

pub fn in_window<V: 'static>(host: Rc<dyn Host>, cx: &mut Context<V>) -> Entity<Dialog> {
    bind_keys(cx);
    let dialog = cx.new(|cx| Dialog::new(host, cx));
    cx.observe(&dialog, |_, _, cx| cx.notify()).detach();
    dialog
}

pub fn ask_in(
    dialog: &Entity<Dialog>,
    message: String,
    detail: String,
    action: &'static str,
    on_return: Return,
    confirmed: Box<dyn FnOnce(&mut App)>,
    window: &mut Window,
    cx: &mut App,
) {
    let question = Question {
        choice: None,
        on_return,
        ..destructive(message, detail, action)
    };
    let confirmed = Box::new(move |_, cx: &mut App| confirmed(cx));
    dialog.update(cx, |dialog, cx| {
        dialog.pose(None, question, confirmed, window, cx)
    });
}

pub fn give_back(
    dialog: &Entity<Dialog>,
    fallback: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Returned {
    let (returns, own) = (dialog.update(cx, |dialog, _| dialog.returns.take()))
        .unwrap_or_else(|| (FocusReturn::default(), vec![dialog.read(cx).focus.clone()]));
    let own: Vec<&FocusHandle> = own.iter().collect();
    returns.give_back(
        Close::new(Why::Chosen, By::Code),
        &own,
        fallback,
        window,
        cx,
    )
}

pub fn asks(dialog: &Entity<Dialog>, cx: &App) -> bool {
    dialog.read(cx).asked.is_some()
}

pub fn cover(dialog: &Entity<Dialog>, cx: &App) -> Option<AnyElement> {
    let inert = (dialog.read(cx).asked.as_ref())
        .is_some_and(|asked| asked.answered_at.is_some() && !asked.cancelling_press);
    asks(dialog, cx).then(|| {
        div()
            .id("dialog-cover")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .when(!inert, |cover| cover.occlude())
            .child(dialog.clone())
            .into_any_element()
    })
}

pub fn asking(cx: &App) -> bool {
    cx.try_global::<DialogWindow>()
        .and_then(|dialog| dialog.0.read(cx).ok())
        .and_then(|dialog| dialog.asked.as_ref())
        .is_some_and(|asked| !asked.rests)
}

pub fn asks_page(cx: &App) -> bool {
    cx.try_global::<DialogWindow>()
        .and_then(|dialog| dialog.0.read(cx).ok())
        .and_then(|dialog| dialog.asked.as_ref())
        .is_some_and(|asked| asked.page.is_some() && asked.answered_at.is_none())
}

pub fn awaits_answer(cx: &App) -> bool {
    cx.try_global::<DialogWindow>()
        .and_then(|dialog| dialog.0.read(cx).ok())
        .and_then(|dialog| dialog.asked.as_ref())
        .is_some_and(|asked| !asked.rests && asked.answered_at.is_none())
}

pub fn can_pose(cx: &App) -> bool {
    (cx.try_global::<DialogWindow>().is_some() || crate::lazy_window::pending::<Dialog>(cx))
        && !asking(cx)
}

pub fn ask(
    window: Option<u64>,
    message: String,
    detail: String,
    action: &'static str,
    confirmed: Box<dyn FnOnce(&mut App)>,
    cx: &mut App,
) {
    ask_returning(
        window,
        message,
        detail,
        action,
        Return::Action,
        confirmed,
        cx,
    );
}

pub fn ask_returning(
    window: Option<u64>,
    message: String,
    detail: String,
    action: &'static str,
    on_return: Return,
    confirmed: Box<dyn FnOnce(&mut App)>,
    cx: &mut App,
) {
    let question = Question {
        choice: None,
        on_return,
        ..destructive(message, detail, action)
    };
    pose(window, question, Box::new(move |_, cx| confirmed(cx)), cx);
}

fn destructive(message: String, detail: String, action: &'static str) -> Question {
    Question {
        choice: None,
        icon: None,
        message: message.into(),
        detail: detail.into(),
        list: Vec::new(),
        action: action.into(),
        cancel: "Cancel".into(),
        tone: Tone::Destructive,
        also: None,
        fields: Vec::new(),
        check: None,
        on_return: Return::Action,
    }
}

pub fn pose(
    over: Option<u64>,
    question: Question,
    confirmed: Box<dyn FnOnce(Vec<String>, &mut App)>,
    cx: &mut App,
) {
    crate::lazy_window::ready::<Dialog>(cx);
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    window
        .update(cx, |dialog, window, cx| {
            dialog.pose(over, question, confirmed, window, cx)
        })
        .ok();
}

pub fn ask_chrome(question: Question, answered: Box<dyn FnOnce(bool, &mut App)>, cx: &mut App) {
    ask_granting(Source::Chrome, question, answered, cx);
}

pub fn withdraw_chrome(cx: &mut App) {
    withdraw_granting(Source::Chrome, cx);
}

pub fn ask_account(question: Question, answered: Box<dyn FnOnce(bool, &mut App)>, cx: &mut App) {
    ask_granting(Source::Account, question, answered, cx);
}

pub fn withdraw_account(cx: &mut App) {
    withdraw_granting(Source::Account, cx);
}

fn ask_granting(
    source: Source,
    question: Question,
    answered: Box<dyn FnOnce(bool, &mut App)>,
    cx: &mut App,
) {
    crate::lazy_window::ready::<Dialog>(cx);
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        answered(false, cx);
        return;
    };
    let answered = Box::new(move |reply: Reply, cx: &mut App| answered(reply.accept, cx));
    let mut request = Some(Request {
        question,
        source,
        window: None,
        over: None,
        page: None,
        rests: false,
        focus_pane: None,
        answered,
    });
    window
        .update(cx, |dialog, window, cx| {
            dialog.withdraw(source, cx);
            let request = request.take().expect("asked once");
            match (dialog.asked.is_some() && !dialog.yield_resting(cx), source) {
                (false, _) => dialog.show(request, window, cx),
                (true, Source::Account) => dialog.next_account = Some(request),
                (true, _) => dialog.next = Some(request),
            }
        })
        .ok();
    if let Some(request) = request {
        (request.answered)(
            Reply {
                accept: false,
                texts: Vec::new(),
                checked: false,
            },
            cx,
        );
    }
}

fn withdraw_granting(source: Source, cx: &mut App) {
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    window
        .update(cx, |dialog, _, cx| dialog.withdraw(source, cx))
        .ok();
}

pub fn choose(label: &str, cx: &mut App) -> bool {
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return false;
    };
    window
        .update(cx, |dialog, _, cx| dialog.choose(label, cx))
        .unwrap_or(false)
}

pub fn ask_page(
    (tab, id): (u64, u64),
    question: Question,
    over: (Bounds<Pixels>, f32),
    rests: bool,
    focus_pane: Rc<dyn Fn(&mut App)>,
    answered: Box<dyn FnOnce(Reply, &mut App)>,
    cx: &mut App,
) {
    crate::lazy_window::ready::<Dialog>(cx);
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    let page = Some((tab, id));
    let source = Source::Page;
    let request = Request {
        question,
        source,
        window: None,
        over: Some(over),
        page,
        rests,
        focus_pane: Some(focus_pane),
        answered,
    };
    window
        .update(cx, |dialog, window, cx| {
            if let Some(asked) = &mut dialog.asked
                && asked.page == page
            {
                if asked.answered_at.is_none() {
                    asked.over = Some(over);
                    dialog.set_rests(rests, window, cx);
                    dialog.host.show(None, Some(over.0), !rests);
                    cx.notify();
                    return;
                }
                if asked.answered.is_none() {
                    return;
                }
            }
            if let Some(next) = &mut dialog.next_page
                && next.page == page
            {
                next.over = Some(over);
                next.rests = rests;
                return;
            }
            dialog.withdraw(Source::Page, cx);
            match dialog.asked.is_some() {
                true => dialog.next_page = Some(request),
                false => dialog.show(request, window, cx),
            }
        })
        .ok();
}

pub fn fill_page((tab, id): (u64, u64), texts: Vec<SharedString>, cx: &mut App) {
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    window
        .update(cx, |dialog, window, cx| {
            dialog.fill_page((tab, id), texts, window, cx)
        })
        .ok();
}

pub fn withdraw_page(cx: &mut App) {
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    window
        .update(cx, |dialog, _, cx| dialog.withdraw(Source::Page, cx))
        .ok();
}

impl Dialog {
    fn new(host: Rc<dyn Host>, cx: &mut Context<Self>) -> Self {
        Dialog {
            host,
            focus: cx.focus_handle(),
            asked: None,
            returns: None,
            next: None,
            next_account: None,
            next_page: None,
            _palette: cx.observe_global::<palette::Palette>(|dialog, cx| {
                if dialog.asked.is_some() {
                    cx.notify();
                }
            }),
        }
    }

    fn pose(
        &mut self,
        over: Option<u64>,
        question: Question,
        confirmed: Box<dyn FnOnce(Vec<String>, &mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.asked.is_some() && !self.yield_resting(cx) {
            return;
        }
        let answered = Box::new(move |reply: Reply, cx: &mut App| {
            if reply.accept {
                confirmed(reply.texts, cx);
            }
        });
        let source = Source::User;
        let request = Request {
            question,
            source,
            window: over,
            over: None,
            page: None,
            rests: false,
            focus_pane: None,
            answered,
        };
        self.show(request, window, cx);
    }

    fn fill_page(
        &mut self,
        page: (u64, u64),
        texts: Vec<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = Some(page);
        if let Some(asked) = &mut self.asked
            && asked.page == page
            && asked.answered_at.is_none()
        {
            let fields = &asked.fields;
            let typed = fields.iter().any(|field| {
                let field = field.read(cx);
                field.composing() || !field.text().is_empty()
            });
            if typed || fields.len() != texts.len() {
                return;
            }
            for (field, text) in fields.iter().zip(texts) {
                let caret = text.len();
                field.update(cx, |field, cx| field.set_text(text, caret, window, cx));
            }
            log!("browser: page dialog filled");
            return;
        }
        if let Some(next) = &mut self.next_page
            && next.page == page
        {
            let fields = &mut next.question.fields;
            if fields.len() == texts.len() && fields.iter().all(|field| field.text.is_empty()) {
                for (field, text) in fields.iter_mut().zip(texts) {
                    field.text = text;
                }
            }
        }
    }

    fn yield_resting(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(asked) = self.asked.as_mut() else {
            return false;
        };
        if !asked.rests || asked.answered_at.is_some() {
            return false;
        }
        let Some(answered) = asked.answered.take() else {
            return false;
        };
        let mut asked = self.asked.take().expect("asked");
        for (field, typed) in asked.question.fields.iter_mut().zip(&asked.fields) {
            field.text = typed.read(cx).text().to_owned().into();
        }
        self.next_page.get_or_insert(Request {
            question: asked.question,
            source: asked.source,
            window: None,
            over: asked.over,
            page: asked.page,
            rests: asked.rests,
            focus_pane: asked.focus_pane,
            answered,
        });
        self.host.hide();
        log!("browser: dialog at rest waits for another");
        true
    }

    fn set_rests(&mut self, rests: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = &mut self.asked else {
            return;
        };
        if asked.rests == rests {
            return;
        }
        asked.rests = rests;
        if !rests {
            match asked.fields.first() {
                Some(field) => window.focus(&field.focus_handle(cx), cx),
                None => window.focus(&self.focus, cx),
            }
        }
        match rests {
            true => log!("browser: dialog at rest"),
            false => log!("browser: dialog live"),
        }
    }

    fn show(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        let Request {
            mut question,
            source,
            window: asker,
            over,
            page,
            rests,
            focus_pane,
            answered,
        } = request;
        log!("browser: dialog shown {}", question.message);
        if rests {
            log!("browser: dialog at rest");
        }
        let (also, also_chosen) = question.also.take().unzip();
        let fields: Vec<_> = question
            .fields
            .iter()
            .map(|field| {
                cx.new(|cx| {
                    let input = TextInput::new(field.placeholder.clone(), cx)
                        .with_text(field.text.clone())
                        .secure(field.secure)
                        .follows(field_colors);
                    match field.rows {
                        Some(rows) => input.multi_line(rows),
                        None => input,
                    }
                })
            })
            .collect();
        let own = (fields.iter().map(|field| field.focus_handle(cx)))
            .chain([self.focus.clone()])
            .collect();
        self.returns = Some((FocusReturn::remember(false, window, cx), own));
        match fields.first() {
            _ if rests => {}
            Some(field) => window.focus(&field.focus_handle(cx), cx),
            None => window.focus(&self.focus, cx),
        }
        self.asked = Some(Asked {
            window: asker,
            question,
            also,
            also_chosen,
            source,
            over,
            page,
            rests,
            focus_pane,
            fields,
            checked: false,
            answered: Some(answered),
            asked: Instant::now(),
            shown: None,
            settled: false,
            settling: Settling::default(),
            answered_at: None,
            cancelling_press: false,
            _leave: None,
            hovered: None,
            drawn_hover: None,
            pressed: None,
            drawn_press: None,
            drawn_tone: None,
            buttons_drawn: Rc::default(),
            check_drawn: Rc::default(),
            choice_drawn: Rc::default(),
        });
        self.host.show(asker, over.map(|(over, _)| over), !rests);
        cx.notify();
    }

    fn hover(&mut self, name: &'static str, hovered: bool, cx: &mut Context<Self>) {
        let Some(asked) = &mut self.asked else {
            return;
        };
        if hovered {
            asked.hovered = Some(name);
        } else if asked.hovered == Some(name) {
            asked.hovered = None;
        }
        cx.notify();
    }

    fn press(&mut self, name: &'static str, pressed: bool, cx: &mut Context<Self>) {
        let Some(asked) = &mut self.asked else {
            return;
        };
        asked.pressed = pressed.then_some(name);
        cx.notify();
    }

    fn withdraw(&mut self, source: Source, cx: &mut Context<Self>) {
        match source {
            Source::Page => self.next_page = None,
            Source::Account => self.next_account = None,
            _ => self.next = None,
        }
        let Some(asked) = &mut self.asked else {
            return;
        };
        if asked.source == source && asked.answered_at.is_none() {
            log!("browser: dialog withdrawn");
            self.leave(None, cx);
        }
    }

    fn next_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else {
            return;
        };
        let focused = asked
            .fields
            .iter()
            .position(|field| field.focus_handle(cx).is_focused(window));
        let next = focused.map_or(0, |focused| (focused + 1) % asked.fields.len().max(1));
        if let Some(field) = asked.fields.get(next) {
            window.focus(&field.focus_handle(cx), cx);
        }
    }

    fn toggle_check(&mut self, cx: &mut Context<Self>) {
        if let Some(asked) = &mut self.asked {
            asked.checked = !asked.checked;
            cx.notify();
        }
    }

    fn open_choice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(asked), Some(menu)) = (&self.asked, cx.try_global::<EntriesMenu>()) else {
            return;
        };
        let Some(choice) = &asked.question.choice else {
            return;
        };
        let menu = menu.0.clone();
        let now = choice.chosen.get();
        let entries = (choice.options.iter().enumerate())
            .map(|(at, option)| MenuEntry {
                checked: at == now,
                over: at == now,
                ..MenuEntry::named(option.clone(), true)
            })
            .collect();
        let (chosen, dialog) = (choice.chosen.clone(), cx.weak_entity());
        let picked = Box::new(move |closed: Closed, _: &mut Window, cx: &mut App| {
            if let Some(at) = closed.chosen() {
                chosen.set(at);
            }
            dialog.update(cx, |_, cx| cx.notify()).ok();
        });
        menu(
            entries,
            asked.choice_drawn.get().origin,
            false,
            window,
            picked,
            cx,
        );
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else {
            return;
        };
        if !crate::dismissal::submits(&asked.fields, cx) {
            return;
        }
        match asked.question.on_return {
            Return::Action => self.answer(Answer::Action, cx),
            Return::Cancel => self.answer(Answer::Cancel, cx),
            Return::Nothing => {}
        }
    }

    fn escape(&mut self, cx: &mut Context<Self>) {
        let fields = (self.asked.as_ref()).map_or(&[][..], |asked| &asked.fields[..]);
        if crate::dismissal::Close::escape_from(fields, cx).is_some() {
            self.answer(Answer::Cancel, cx);
        }
    }

    fn choose(&mut self, label: &str, cx: &mut Context<Self>) -> bool {
        let Some(asked) = &self.asked else {
            return false;
        };
        let answer = match label {
            _ if asked.question.action == label => Answer::Action,
            _ if asked.question.cancel == label => Answer::Cancel,
            _ if asked.also.as_ref().is_some_and(|also| also == label) => Answer::Also,
            _ => return false,
        };
        self.answer(answer, cx);
        true
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let Some(asked) = &mut self.asked else {
            return;
        };
        let unsettled = asked.source.grants() && !asked.settling.settled(cx);
        if asked.answered_at.is_some()
            || (answer == Answer::Action && (asked.question.action.is_empty() || unsettled))
        {
            return;
        }
        match answer {
            Answer::Action => log!("browser: dialog confirmed"),
            Answer::Also => {
                log!(
                    "browser: dialog chose {}",
                    asked.also.clone().unwrap_or_default()
                )
            }
            Answer::Cancel => log!("browser: dialog cancelled"),
        }
        self.leave(Some(answer), cx);
    }

    fn leave(&mut self, answer: Option<Answer>, cx: &mut Context<Self>) {
        let Some(asked) = &mut self.asked else {
            return;
        };
        asked.answered_at = Some((Instant::now(), asked.pose()));
        if !asked.rests {
            self.host.hold_keys();
        }
        if LETS_GO_AS_IT_LEAVES {
            self.host.let_go();
        }
        let (answered, also_chosen) = match answer {
            Some(Answer::Also) => (None, asked.also_chosen.take()),
            Some(answer) => {
                let reply = Reply {
                    accept: answer == Answer::Action,
                    texts: (asked.fields.iter())
                        .map(|field| field.read(cx).text().to_owned())
                        .collect(),
                    checked: asked.checked,
                };
                (
                    asked.answered.take().map(|answered| (answered, reply)),
                    None,
                )
            }
            None => (None, None),
        };
        let answered = match answered {
            Some((answered, reply))
                if PAGE_ANSWERED_AS_IT_LEAVES && asked.source == Source::Page =>
            {
                cx.defer(move |cx| answered(reply, cx));
                None
            }
            answered => answered,
        };
        asked._leave = Some(cx.spawn(async move |dialog, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(LARGE))
                .await;
            let hidden = dialog.update(cx, |dialog, cx| {
                dialog.asked = None;
                dialog.host.hide();
                dialog.host.give_held_keys();
                log!("browser: dialog hidden");
                cx.notify();
            });
            if hidden.is_err() {
                return;
            }
            if let Some((answered, reply)) = answered {
                cx.update(|cx| answered(reply, cx));
            }
            if let Some(also_chosen) = also_chosen {
                cx.update(also_chosen);
            }
            cx.update(show_next);
        }));
        cx.notify();
    }
}

fn field_colors(cx: &App) -> Colors {
    let palette = palette::current(cx);
    Colors {
        placeholder: palette.on_overlay(FIELD_PLACEHOLDER),
        caret: Some(palette.accent.into()),
        selection: Some(palette.selection()),
    }
}

pub fn window_closed(id: u64, cx: &mut App) {
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    let dismissed = window.update(cx, |dialog, _, cx| {
        for pending in [
            &mut dialog.next,
            &mut dialog.next_account,
            &mut dialog.next_page,
        ] {
            if pending
                .as_ref()
                .is_some_and(|request| request.window == Some(id))
            {
                *pending = None;
            }
        }
        if dialog
            .asked
            .as_ref()
            .is_some_and(|asked| asked.window == Some(id) && asked.answered_at.is_none())
        {
            dialog.asked = None;
            dialog.returns = None;
            dialog.host.hide();
            log!("browser: dialog owner closed");
            cx.notify();
            return true;
        }
        false
    });
    if dismissed.unwrap_or(false) {
        cx.defer(show_next);
    }
}

fn show_next(cx: &mut App) {
    let Some(window) = cx.try_global::<DialogWindow>().map(|dialog| dialog.0) else {
        return;
    };
    window
        .update(cx, |dialog, window, cx| {
            if dialog.asked.is_none()
                && let Some(request) = (dialog.next.take())
                    .or_else(|| dialog.next_account.take())
                    .or_else(|| dialog.next_page.take())
            {
                dialog.show(request, window, cx);
            }
        })
        .ok();
}

fn button(id: &'static str, label: SharedString, chip: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .children(woven_ui::probe::track(id, label.clone()))
        .h(px(BUTTON_HEIGHT))
        .pl(px(LABEL_X))
        .pr(px(CHIP_END))
        .flex()
        .items_center()
        .gap(px(CHIP_GAP))
        .rounded(px(BUTTON_RADIUS))
        .text_size(px(text::BODY))
        .child(label)
        .child(chip)
}

fn button_frame(name: &'static str, asked: &Asked) -> impl IntoElement + use<> {
    let (drawn, settled) = (asked.buttons_drawn.clone(), asked.settled);
    let origin = asked.over.map_or(Point::default(), |(over, _)| over.origin);
    canvas(
        move |bounds, _, _| {
            let at = origin + bounds.center();
            if settled && drawn.borrow_mut().insert(name, at) != Some(at) {
                log!(
                    "browser: dialog {name} at {:.0} {:.0}",
                    f32::from(at.x),
                    f32::from(at.y)
                );
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

fn focus_on_press<E: InteractiveElement>(
    element: E,
    focus_pane: Option<Rc<dyn Fn(&mut App)>>,
) -> E {
    match focus_pane {
        Some(focus_pane) => element.capture_any_mouse_down(move |_, _, cx| {
            let focus_pane = focus_pane.clone();
            log!("browser: dialog at rest pressed");
            cx.defer(move |cx| focus_pane(cx));
        }),
        None => element,
    }
}

fn card_width(over: Pixels) -> f32 {
    WIDTH.min(f32::from(over) - 2. * PANE_MARGIN).max(0.)
}

fn chip() -> Div {
    div()
        .h(px(CHIP_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CHIP_RADIUS))
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let a11y = window.is_a11y_active();
        let root = div()
            .id("dialog-window")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .font_family(crate::face::UI);
        let Some(asked) = &mut self.asked else {
            return root;
        };
        if asked.shown.is_none() && window.is_visible() {
            asked.shown = Some(Instant::now());
            log!(
                "browser: dialog first frame in {:.1} ms",
                asked.asked.elapsed().as_secs_f64() * 1000.
            );
            if asked.source.grants() {
                asked.settling.start("dialog".into(), cx);
            }
        }
        let pose = asked.drawn(cx);
        let moving = asked.answered_at.is_some() || asked.arrived_for() < LARGE;
        if moving {
            window.request_animation_frame();
        } else if !asked.settled {
            asked.settled = true;
            log!("browser: dialog settled");
        }
        if asked.hovered != asked.drawn_hover {
            asked.drawn_hover = asked.hovered;
            log!("browser: dialog hover {}", asked.hovered.unwrap_or("none"));
        }
        if asked.pressed != asked.drawn_press {
            asked.drawn_press = asked.pressed;
            log!(
                "browser: dialog pressed {}",
                asked.pressed.unwrap_or("none")
            );
        }
        let palette = palette::current(cx);
        if asked.drawn_tone != Some(palette.tone) {
            asked.drawn_tone = Some(palette.tone);
            log!(
                "browser: dialog drawn light {}",
                palette.tone == palette::Tone::Light
            );
        }
        let question = &asked.question;
        let page = asked.source == Source::Page;
        let rests = asked.rests;
        let cancel = (!question.cancel.is_empty()).then(|| {
            let esc = (!rests).then(|| {
                chip()
                    .px(px(6.5))
                    .bg(palette.plate(ESC_FILL))
                    .text_size(px(text::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.on_overlay(ESC_TEXT))
                    .child("ESC")
            });
            button(
                "dialog-cancel",
                question.cancel.clone(),
                div().children(esc),
            )
            .pl(px(LABEL_X))
            .pr(px(CHIP_END))
            .when(rests, |button| button.gap_0().pr(px(LABEL_X)))
            .bg(palette.plate(SECONDARY))
            .hover(move |style| style.bg(palette.plate(CANCEL_HOVERED)))
            .active(move |style| style.bg(palette.state(SECONDARY, STATE_PRESSED)))
            .text_color(palette.on_overlay(CANCEL_TEXT))
            .relative()
            .child(button_frame("cancel", asked))
            .when(a11y, |button| {
                button
                    .role(Role::Button)
                    .aria_label(question.cancel.clone())
            })
            .on_hover(cx.listener(|dialog, hovered, _, cx| dialog.hover("cancel", *hovered, cx)))
            .on_click(cx.listener(|dialog, _, _, cx| dialog.answer(Answer::Cancel, cx)))
        });
        let also = asked.also.clone().map(|label| {
            div()
                .id("dialog-also")
                .h(px(BUTTON_HEIGHT))
                .px(px(LABEL_X))
                .flex()
                .items_center()
                .rounded(px(BUTTON_RADIUS))
                .text_size(px(text::BODY))
                .bg(palette.plate(SECONDARY))
                .hover(move |style| style.bg(palette.plate(CANCEL_HOVERED)))
                .active(move |style| style.bg(palette.state(SECONDARY, STATE_PRESSED)))
                .text_color(palette.on_overlay(CANCEL_TEXT))
                .when(a11y, |button| {
                    button.role(Role::Button).aria_label(label.clone())
                })
                .child(label)
                .relative()
                .child(button_frame("also", asked))
                .on_hover(cx.listener(|dialog, hovered, _, cx| dialog.hover("also", *hovered, cx)))
                .on_click(cx.listener(|dialog, _, _, cx| dialog.answer(Answer::Also, cx)))
        });
        let (fill, hovered, pressed, label): (Hsla, Hsla, Hsla, Hsla) = match question.tone {
            Tone::Destructive => {
                let hovered = rgb(ACTION_HOVERED).into();
                (rgb(ACTION).into(), hovered, hovered, rgb(TEXT).into())
            }
            Tone::Accent => {
                let label = palette.other_ink();
                let (hovered, pressed) = ink_states(palette.ink, label);
                (
                    palette.ink.into(),
                    hovered.into(),
                    pressed.into(),
                    label.into(),
                )
            }
        };
        let return_chip = (question.on_return == Return::Action && !rests).then(|| {
            chip()
                .w(px(RETURN_WIDTH))
                .border_1()
                .border_color(label.opacity(RETURN_BORDER))
                .bg(label.opacity(RETURN_FILL))
                .child(
                    svg()
                        .path("icons/corner-down-left.svg")
                        .size(px(RETURN_GLYPH))
                        .text_color(label),
                )
        });
        let action = (!question.action.is_empty()).then(|| {
            button(
                "dialog-confirm",
                question.action.clone(),
                div().children(return_chip),
            )
            .when(question.on_return != Return::Action || rests, |button| {
                button.gap_0().pr(px(LABEL_X))
            })
            .when(!rests, |button| {
                button
                    .bg(fill)
                    .hover(move |style| style.bg(hovered))
                    .active(move |style| style.bg(pressed))
                    .text_color(label)
            })
            .when(rests, |button| {
                button
                    .bg(palette.plate(SECONDARY))
                    .hover(move |style| style.bg(palette.plate(CANCEL_HOVERED)))
                    .active(move |style| style.bg(palette.state(SECONDARY, STATE_PRESSED)))
                    .text_color(palette.on_overlay(CANCEL_TEXT))
            })
            .relative()
            .child(button_frame("confirm", asked))
            .when(a11y, |button| {
                button
                    .role(Role::Button)
                    .aria_label(question.action.clone())
            })
            .on_hover(cx.listener(|dialog, hovered, _, cx| dialog.hover("confirm", *hovered, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|dialog, _, _, cx| dialog.press("confirm", true, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|dialog, _, _, cx| dialog.press("confirm", false, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|dialog, _, _, cx| dialog.press("confirm", false, cx)),
            )
            .on_click(cx.listener(|dialog, _, _, cx| dialog.answer(Answer::Action, cx)))
        });
        let list = question.list.iter().map(|(line, sublines)| {
            div()
                .flex()
                .flex_col()
                .child(line.clone())
                .children(sublines.iter().map(|subline| {
                    div()
                        .pl(px(SUBLINE_INDENT))
                        .line_height(px(SUBLINE))
                        .text_size(px(text::SMALL))
                        .text_color(palette.on_overlay(SUBLINE_TEXT))
                        .child(subline.clone())
                }))
        });
        let detail = (!question.detail.is_empty() || !question.list.is_empty()).then(|| {
            div()
                .mt(px(DETAIL_TOP))
                .pr(px(TEXT_INSET - BUTTON_INSET))
                .flex()
                .flex_col()
                .line_height(px(DETAIL_LINE))
                .text_size(px(text::BODY))
                .text_color(palette.on_overlay(DETAIL))
                .when(!question.detail.is_empty(), |text| {
                    text.child(crate::address_wrap::text(&question.detail))
                })
                .when(!question.list.is_empty(), |text| {
                    text.child(
                        div()
                            .when(!question.detail.is_empty(), |list| list.mt(px(LIST_TOP)))
                            .flex()
                            .flex_col()
                            .gap(px(LIST_GAP))
                            .children(list),
                    )
                })
        });
        let fields = (!asked.fields.is_empty()).then(|| {
            div()
                .mt(px(FIELDS_TOP))
                .flex()
                .flex_col()
                .gap(px(FIELD_GAP))
                .children(asked.fields.iter().map(|field| {
                    let grown = field.read(cx).grown();
                    div()
                        .h(px(BUTTON_HEIGHT + grown))
                        .px(px(LABEL_X - 1.))
                        .flex()
                        .items_center()
                        .rounded(px(BUTTON_RADIUS))
                        .border_1()
                        .border_color(palette.plate(CANCEL_BORDER))
                        .bg(palette.plate(CANCEL_FILL))
                        .text_size(px(text::BODY))
                        .text_color(palette.on_overlay(FIELD_TEXT))
                        .child(field.clone())
                }))
        });
        let check = question.check.clone().map(|check| {
            let checked = asked.checked;
            div()
                .id("dialog-check")
                .mt(px(CHECK_TOP))
                .pr(px(TEXT_INSET - BUTTON_INSET))
                .flex()
                .items_start()
                .gap(px(CHECK_GAP))
                .text_size(px(text::BODY))
                .line_height(px(DETAIL_LINE))
                .text_color(palette.on_overlay(DETAIL))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .mt(px((DETAIL_LINE - CHECK_BOX) / 2.))
                        .child(drawn_into(&asked.check_drawn, |drawn, at| drawn.check = at))
                        .size(px(CHECK_BOX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(CHECK_RADIUS))
                        .border_1()
                        .border_color(palette.plate(CANCEL_BORDER))
                        .bg(if checked {
                            fill
                        } else {
                            palette.plate(CANCEL_FILL)
                        })
                        .when(checked, |tick| {
                            tick.child(
                                svg()
                                    .path("icons/check.svg")
                                    .size(px(CHECK_GLYPH))
                                    .text_color(label),
                            )
                        }),
                )
                .when(a11y, |row| {
                    let toggled = if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    };
                    row.role(Role::CheckBox)
                        .aria_label(check.clone())
                        .aria_toggled(toggled)
                })
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .child(drawn_into(&asked.check_drawn, |drawn, at| drawn.label = at))
                        .child(crate::address_wrap::text(&check)),
                )
                .on_click(cx.listener(|dialog, _, _, cx| dialog.toggle_check(cx)))
        });
        let choice = question.choice.as_ref().map(|choice| {
            let shown = choice.options.get(choice.chosen.get()).cloned();
            let drawn = asked.choice_drawn.clone();
            div()
                .mt(px(CHECK_TOP))
                .flex()
                .items_center()
                .gap(px(CHECK_GAP))
                .text_size(px(text::BODY))
                .text_color(palette.on_overlay(DETAIL))
                .child(choice.label.clone())
                .child(
                    div()
                        .id("dialog-choice")
                        .relative()
                        .child(
                            canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {})
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                        )
                        .h(px(BUTTON_HEIGHT))
                        .px(px(LABEL_X - 1.))
                        .flex()
                        .items_center()
                        .gap(px(CHECK_GAP))
                        .rounded(px(BUTTON_RADIUS))
                        .border_1()
                        .border_color(palette.plate(CANCEL_BORDER))
                        .bg(palette.plate(CANCEL_FILL))
                        .text_color(palette.on_overlay(CANCEL_TEXT))
                        .when(a11y, |button| {
                            let label =
                                format!("{} {}", choice.label, shown.clone().unwrap_or_default());
                            button.role(Role::Button).aria_label(label)
                        })
                        .children(shown)
                        .child(
                            svg()
                                .path("icons/chevrons-up-down.svg")
                                .size(px(CHECK_GLYPH))
                                .text_color(palette.on_overlay(DETAIL)),
                        )
                        .on_click(
                            cx.listener(|dialog, _, window, cx| dialog.open_choice(window, cx)),
                        ),
                )
        });
        let buttons_top =
            match detail.is_some() || fields.is_some() || check.is_some() || choice.is_some() {
                true => BUTTONS_TOP,
                false => BUTTONS_UNDER_TITLE,
            };
        let width = asked
            .over
            .map_or(WIDTH, |(over, _)| card_width(over.size.width));
        let card = focus_on_press(div(), asked.focus_pane.clone().filter(|_| rests))
            .id("dialog")
            .when(asked.answered_at.is_none(), |card| card.occlude())
            .relative()
            .child(drawn_into(&asked.check_drawn, |drawn, at| drawn.card = at))
            .top(px(-pose.raised))
            .w(px(width))
            .pt(px(TEXT_INSET))
            .pl(px(TEXT_INSET))
            .pr(px(BUTTON_INSET))
            .pb(px(BUTTON_INSET))
            .flex()
            .flex_col()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(Level::Modal.rim_in(&palette))
            .bg(Float::Dialog.fill(palette.tone))
            .shadow(Level::Modal.shadow())
            .opacity(pose.opacity)
            .children(
                question
                    .icon
                    .clone()
                    .map(|icon| img(icon).size(px(ICON)).mb(px(ICON_GAP))),
            )
            .child(
                div()
                    .pr(px(TEXT_INSET - BUTTON_INSET))
                    .line_height(px(TITLE_LINE))
                    .text_size(px(text::HEADING))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.on_overlay(1.))
                    .child(question.message.clone()),
            )
            .children(detail)
            .children(fields)
            .children(choice)
            .children(check)
            .child(
                div()
                    .mt(px(buttons_top))
                    .flex()
                    .gap(px(ALSO_GAP))
                    .children(also)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_end()
                            .gap(px(CHIP_GAP))
                            .children(cancel)
                            .children(action),
                    ),
            );
        let radius = asked.over.map_or(0., |(_, radius)| radius);
        let root = root.when(a11y, |root| {
            let root = root
                .role(if rests {
                    Role::Group
                } else {
                    Role::AlertDialog
                })
                .aria_label(question.message.clone());
            root.when(!question.detail.is_empty(), |root| {
                root.aria_description(question.detail.clone())
            })
        });
        let root = focus_on_press(root, asked.focus_pane.clone().filter(|_| rests));
        let dim = if rests { REST_DIM_OPACITY } else { DIM_OPACITY };
        root.on_action(cx.listener(|dialog, _: &Confirm, _, cx| dialog.confirm(cx)))
            .on_action(cx.listener(|dialog, _: &Cancel, _, cx| dialog.escape(cx)))
            .on_action(
                cx.listener(|dialog, _: &NextField, window, cx| dialog.next_field(window, cx)),
            )
            .when(!page, |root| {
                let let_go = |dialog: &mut Self,
                              _: &gpui::MouseUpEvent,
                              _: &mut Window,
                              cx: &mut Context<Self>| {
                    if let Some(asked) =
                        dialog.asked.as_mut().filter(|asked| asked.cancelling_press)
                    {
                        asked.cancelling_press = false;
                        cx.notify();
                    }
                };
                root.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|dialog, _, _, cx| {
                        let asking = |dialog: &Self| {
                            (dialog.asked.as_ref()).is_some_and(|asked| asked.answered_at.is_none())
                        };
                        let was_asking = asking(dialog);
                        dialog.answer(Answer::Cancel, cx);
                        if let Some(asked) = dialog.asked.as_mut() {
                            asked.cancelling_press = was_asking && asked.answered_at.is_some();
                        }
                    }),
                )
                .on_mouse_up(MouseButton::Left, cx.listener(let_go))
                .on_mouse_up_out(MouseButton::Left, cx.listener(let_go))
            })
            .rounded(px(radius))
            .flex()
            .items_center()
            .justify_center()
            .bg(Hsla::from(rgb(DIM)).opacity(dim * pose.dim))
            .child(card)
    }
}

#[cfg(test)]
mod tests;
