// Adapted from Zed's crates/gpui/examples/input.rs (https://github.com/zed-industries/zed, commit
// b36b283021c48f1712714b8a0e2ad6ffb578920b). Copyright Zed Industries, Inc. Licensed under the
// Apache License, Version 2.0. Changes: a constructor, `text`, `composing`, `selection`, `pasted`,
// `reset`, `complete`, `set_text`, a placeholder colour, `set_placeholder`, key bindings scoped to
// the field, ⌘← and ⌘→ as Home and End, word moves and selection, double- and triple-click, a
// context menu, `Away`, scrolling to keep the caret in view with a fade where text runs past an
// edge, a mode of several lines, and no styling of its own.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    time::Duration,
};

use crate::menu::Closed;
use crate::tokens::palette::NO_THEME_SELECTION;
use crate::tokens::text_input::PLACEHOLDER;
use gpui::{
    Action, App, AvailableSpace, Bounds, ClipboardItem, ContentMask, Context, CursorStyle,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, Global, GlobalElementId, Hsla, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Role, ShapedLine, SharedString, Style,
    Subscription, Task, TextRun, UTF16Selection, UnderlineStyle, WeakEntity, WeakFocusHandle,
    Window, WindowId, accesskit, actions, div, fill, hsla, linear_color_stop, linear_gradient,
    point, prelude::*, px, relative, size,
};
use unicode_segmentation::*;

pub mod clipboard;
mod editing;
pub use editing::EditCommand;
mod history;
pub mod keys;
mod lines;
pub mod menu;
pub mod pastes;
pub mod words;

#[allow(dead_code)]
mod tokens {
    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));
}

use lines::Lines;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        DeleteToStart,
        DeleteWordBack,
        DeleteWordForward,
        DeleteToNextWordStart,
        Left,
        Right,
        WordLeft,
        WordRight,
        NextWordStart,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectToNextWordStart,
        SelectToStart,
        SelectToEnd,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        PasteAndMatchStyle,
        Cut,
        Copy,
        Undo,
        Redo,
        PasteAndGo,
        PasteAndSearch,
        OpenMenu,
        Newline,
        Up,
        Down,
        SelectUp,
        SelectDown,
    ]
);

pub struct FieldMenu(pub Rc<ShowMenu>);

pub type ShowMenu =
    dyn Fn(Vec<(SharedString, bool)>, Point<Pixels>, bool, &Window, Chosen, &mut App);
pub type Chosen = Box<dyn FnOnce(Closed, &mut Window, &mut App)>;

impl Global for FieldMenu {}

pub fn on_leave<T: 'static>(
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<T>,
    mut listener: impl FnMut(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    let field = focus.clone();
    cx.on_blur(focus, window, move |view, window, cx| {
        if !field.is_focused(window) {
            listener(view, window, cx)
        }
    })
}

pub struct Away;

impl EventEmitter<Away> for TextInput {}

pub enum Kept {
    Paths(Vec<std::path::PathBuf>),
    Long(String),
    Images(Vec<crate::pastes::Offered>),
}

impl EventEmitter<Kept> for TextInput {}

pub fn on_lose_keyboard<T: 'static>(
    field: &Entity<TextInput>,
    window: &mut Window,
    cx: &mut Context<T>,
    listener: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Vec<Subscription> {
    let listener = Rc::new(listener);
    let (left, away, deactivated) = (listener.clone(), listener.clone(), listener);
    let input = field.downgrade();
    let focus = field.focus_handle(cx);
    vec![
        on_leave(&focus, window, cx, move |view, window, cx| {
            woven_core_ffi::log!("browser: field lost the keyboard to another element");
            left(view, window, cx)
        }),
        cx.subscribe_in(field, window, move |view, _, _: &Away, window, cx| {
            woven_core_ffi::log!("browser: field lost the keyboard to a press away");
            away(view, window, cx)
        }),
        cx.observe_window_activation(window, move |_, window, cx| {
            if !left_window(&input, window, cx) {
                return;
            }
            let (input, deactivated) = (input.clone(), deactivated.clone());
            cx.spawn_in(window, async move |view, cx| {
                view.update_in(cx, |view, window, cx| {
                    if left_window(&input, window, cx) {
                        woven_core_ffi::log!("browser: field lost the keyboard with its window");
                        deactivated(view, window, cx)
                    }
                })
                .ok();
            })
            .detach();
        }),
    ]
}

thread_local! {
    static HAS_KEYBOARD: Cell<fn(&Window) -> bool> = const { Cell::new(Window::is_window_active) };
}

thread_local! {
    static TYPING: RefCell<HashMap<WindowId, (WeakFocusHandle, WeakEntity<TextInput>)>> = RefCell::default();
}

pub fn drawing(window: &Window) {
    TYPING.with_borrow_mut(|typing| typing.remove(&window.window_handle().window_id()));
}

pub fn typing_in(window: &Window, cx: &App) -> bool {
    let Some(focused) = window.focused(cx) else {
        return false;
    };
    TYPING.with_borrow(|typing| {
        typing
            .get(&window.window_handle().window_id())
            .is_some_and(|(focus, _)| *focus == focused)
    })
}

pub fn set_window_has_keyboard(has_keyboard: fn(&Window) -> bool) {
    HAS_KEYBOARD.set(has_keyboard);
}

impl TextInput {
    #[cfg(any(test, feature = "test-support"))]
    pub fn drawn_bounds(&self) -> Option<Bounds<Pixels>> {
        self.last_bounds
    }
}

thread_local! {
    static BLINK: Cell<(Duration, Duration)> = const { Cell::new((HALF_SECOND, HALF_SECOND)) };
}

const HALF_SECOND: Duration = Duration::from_millis(500);

pub fn set_caret_blink(on: Duration, off: Duration) {
    BLINK.set((on, off));
}

#[derive(Default)]
struct Blink {
    hidden: bool,
    turn: Option<Task<()>>,
    drawn: bool,
    seen: Option<(SharedString, Range<usize>, Option<Range<usize>>)>,
}

pub fn window_has_keyboard(window: &Window) -> bool {
    HAS_KEYBOARD.get()(window)
}

pub fn window_typed_in(window: &Window, cx: &App) -> bool {
    window_has_keyboard(window) && typing_in(window, cx)
}

fn left_window(input: &WeakEntity<TextInput>, window: &Window, cx: &App) -> bool {
    let menu = input
        .upgrade()
        .is_some_and(|input| input.read(cx).menu_shown);
    !HAS_KEYBOARD.get()(window) && !menu
}

pub fn without_javascript(text: &str) -> &str {
    const SCHEME: &str = "javascript:";
    let mut rest = text;
    let mut found = false;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
        match rest.get(..SCHEME.len()) {
            Some(scheme) if scheme.eq_ignore_ascii_case(SCHEME) => {
                found = true;
                rest = &rest[SCHEME.len()..];
            }
            _ => return if found { rest } else { text },
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Keys {
    Mac,
    Linux,
    Windows,
}

impl Keys {
    pub const HERE: Keys = match (keys::OFF_THE_MAC, cfg!(target_os = "windows")) {
        (false, _) => Keys::Mac,
        (true, false) => Keys::Linux,
        (true, true) => Keys::Windows,
    };
}

pub fn bind_keys(cx: &mut App) {
    bind_keys_for(Keys::HERE, cx)
}

pub fn bind_keys_for(keys: Keys, cx: &mut App) {
    let context = Some("TextInput");
    let key = |key, action| keys::view_binding_on(key, action, "TextInput", keys::OFF_THE_MAC, cx);
    let mac_keys = [
        key("cmd-a", Box::new(SelectAll)),
        key("cmd-v", Box::new(Paste)),
        key("cmd-c", Box::new(Copy)),
        key("cmd-x", Box::new(Cut)),
        key("cmd-z", Box::new(Undo)),
        key("shift-cmd-z", Box::new(Redo)),
        key("shift-cmd-v", Box::new(PasteAndMatchStyle)),
    ];
    cx.bind_keys(mac_keys);
    match keys {
        Keys::Mac => cx.bind_keys([
            KeyBinding::new("cmd-backspace", DeleteToStart, context),
            KeyBinding::new("alt-backspace", DeleteWordBack, context),
            KeyBinding::new("alt-delete", DeleteWordForward, context),
            KeyBinding::new("ctrl-d", Delete, context),
            KeyBinding::new("alt-left", WordLeft, context),
            KeyBinding::new("alt-right", WordRight, context),
            KeyBinding::new("shift-alt-left", SelectWordLeft, context),
            KeyBinding::new("shift-alt-right", SelectWordRight, context),
            KeyBinding::new("shift-cmd-left", SelectToStart, context),
            KeyBinding::new("shift-cmd-right", SelectToEnd, context),
            KeyBinding::new("ctrl-a", Home, context),
            KeyBinding::new("ctrl-e", End, context),
            KeyBinding::new("ctrl-shift-a", SelectToStart, context),
            KeyBinding::new("ctrl-shift-e", SelectToEnd, context),
        ]),
        Keys::Linux | Keys::Windows => cx.bind_keys([
            KeyBinding::new("ctrl-backspace", DeleteWordBack, context),
            KeyBinding::new("ctrl-left", WordLeft, context),
            KeyBinding::new("ctrl-shift-left", SelectWordLeft, context),
        ]),
    }
    match keys {
        Keys::Mac => {}
        Keys::Linux => cx.bind_keys([
            KeyBinding::new("ctrl-shift-backspace", DeleteToStart, context),
            KeyBinding::new("ctrl-delete", DeleteWordForward, context),
            KeyBinding::new("ctrl-right", WordRight, context),
            KeyBinding::new("ctrl-shift-right", SelectWordRight, context),
        ]),
        Keys::Windows => cx.bind_keys([
            KeyBinding::new("ctrl-delete", DeleteToNextWordStart, context),
            KeyBinding::new("ctrl-right", NextWordStart, context),
            KeyBinding::new("ctrl-shift-right", SelectToNextWordStart, context),
        ]),
    }
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectToStart, context),
        KeyBinding::new("shift-end", SelectToEnd, context),
        KeyBinding::new("cmd-left", Home, context),
        KeyBinding::new("cmd-right", End, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
        KeyBinding::new("shift-f10", OpenMenu, context),
        KeyBinding::new("menu", OpenMenu, context),
    ]);
    let lines = Some("TextInput && multi_line");
    cx.bind_keys([
        KeyBinding::new("shift-enter", Newline, lines),
        KeyBinding::new("up", Up, lines),
        KeyBinding::new("down", Down, lines),
        KeyBinding::new("shift-up", SelectUp, lines),
        KeyBinding::new("shift-down", SelectDown, lines),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub placeholder: Hsla,
    pub caret: Option<Hsla>,
    pub selection: Option<Hsla>,
}

impl Default for Colors {
    fn default() -> Self {
        Colors {
            placeholder: hsla(0., 0., 0., PLACEHOLDER),
            caret: None,
            selection: None,
        }
    }
}

fn own_or_texts(caret: Option<Hsla>, selection: Option<Hsla>, text: Hsla) -> (Hsla, Hsla) {
    (
        caret.unwrap_or(text),
        selection.unwrap_or_else(|| text.opacity(NO_THEME_SELECTION)),
    )
}

impl Colors {
    pub fn placeholder(placeholder: impl Into<Hsla>) -> Colors {
        Colors {
            placeholder: placeholder.into(),
            ..Colors::default()
        }
    }
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    placeholder_color: Hsla,
    caret_color: Option<Hsla>,
    selection_color: Option<Hsla>,
    follows: Option<Box<dyn Fn(&App) -> Colors>>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    pasted: bool,
    keeps_pastes: bool,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll: Pixels,
    multi_line: Option<usize>,
    lines: Option<Lines>,
    scroll_y: Pixels,
    fade: Option<(Pixels, Hsla)>,
    is_selecting: bool,
    word_drag: Option<Range<usize>>,
    undirected: bool,
    paste_and_go: bool,
    secure: bool,
    menu_shown: bool,
    spoken: Option<SharedString>,
    keyboard_drawn: bool,
    after_caret: bool,
    history: Option<Box<history::History>>,
    undo_passes: bool,
    edited: bool,
    blink: Blink,
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let colors = Colors::default();
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            placeholder_color: colors.placeholder,
            caret_color: colors.caret,
            selection_color: colors.selection,
            follows: None,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            pasted: false,
            keeps_pastes: false,
            last_layout: None,
            last_bounds: None,
            scroll: px(0.),
            multi_line: None,
            lines: None,
            scroll_y: px(0.),
            fade: None,
            is_selecting: false,
            word_drag: None,
            undirected: false,
            paste_and_go: false,
            secure: false,
            menu_shown: false,
            spoken: None,
            keyboard_drawn: false,
            after_caret: false,
            history: None,
            undo_passes: false,
            edited: false,
            blink: Blink::default(),
        }
    }

    pub fn multi_line(mut self, rows: usize) -> Self {
        self.multi_line = Some(rows.max(1));
        self
    }

    pub fn set_multi_line(&mut self, rows: Option<usize>, cx: &mut Context<Self>) {
        if self.multi_line == rows.map(|rows| rows.max(1)) {
            return;
        }
        self.clear_history();
        self.multi_line = rows.map(|rows| rows.max(1));
        if rows.is_none() && self.content.contains('\n') {
            self.content = self.content.replace('\n', " ").into();
        }
        self.lines = None;
        self.scroll_y = px(0.);
        cx.notify();
    }

    pub fn rows_drawn(&self) -> usize {
        match (self.multi_line, &self.lines) {
            (Some(most), Some(lines)) => lines.rows().min(most),
            _ => 1,
        }
    }

    pub fn grown(&self) -> f32 {
        match &self.lines {
            Some(lines) => f32::from(lines.line_height) * (self.rows_drawn() - 1) as f32,
            None => 0.,
        }
    }

    pub fn spoken(mut self, name: impl Into<SharedString>) -> Self {
        self.spoken = Some(name.into());
        self
    }

    fn name(&self) -> String {
        match &self.spoken {
            Some(name) => name.to_string(),
            None => self.placeholder.trim_end_matches('…').to_owned(),
        }
    }

    pub fn keyboard_drawn(&self) -> bool {
        self.keyboard_drawn
    }

    pub fn set_spoken(&mut self, name: Option<SharedString>, cx: &mut Context<Self>) {
        self.spoken = name;
        cx.notify();
    }

    pub fn secure(mut self, secure: bool) -> Self {
        self.secure = secure;
        if secure {
            self.history = None;
        }
        self
    }

    pub fn shown(&self) -> SharedString {
        match self.secure {
            true => "•".repeat(self.content.chars().count()).into(),
            false => self.content.clone(),
        }
    }

    fn shown_offset(&self, offset: usize) -> usize {
        match self.secure {
            true => self.content[..offset].chars().count() * '•'.len_utf8(),
            false => offset,
        }
    }

    fn text_offset(&self, offset: usize) -> usize {
        match self.secure {
            true => (self.content.char_indices())
                .nth(offset / '•'.len_utf8())
                .map_or(self.content.len(), |(index, _)| index),
            false => offset,
        }
    }

    pub fn paste_and_go(mut self) -> Self {
        self.paste_and_go = true;
        self
    }

    pub fn keeps_pastes(mut self) -> Self {
        self.keeps_pastes = true;
        self
    }

    pub fn set_keeps_pastes(&mut self, keeps: bool) {
        self.keeps_pastes = keeps;
    }

    pub fn passes_undo(mut self, passes: bool) -> Self {
        self.undo_passes = passes;
        self
    }

    fn undo_passes_now(&self) -> bool {
        self.undo_passes && self.content.is_empty() && !self.edited && self.marked_range.is_none()
    }

    pub fn follows(mut self, colors: impl Fn(&App) -> Colors + 'static) -> Self {
        self.follows = Some(Box::new(colors));
        self
    }

    pub fn placeholder_hsla(&self) -> Hsla {
        self.placeholder_color
    }

    pub fn colors(&self) -> Colors {
        Colors {
            placeholder: self.placeholder_color,
            caret: self.caret_color,
            selection: self.selection_color,
        }
    }

    pub fn set_colors(&mut self, placeholder: Hsla, caret: Hsla, selection: Hsla) {
        self.wear(Colors {
            placeholder,
            caret: Some(caret),
            selection: Some(selection),
        });
    }

    pub fn wear(&mut self, colors: Colors) {
        (
            self.placeholder_color,
            self.caret_color,
            self.selection_color,
        ) = (colors.placeholder, colors.caret, colors.selection);
    }

    pub fn set_fade(&mut self, width: Pixels, ground: Hsla) {
        self.fade = Some((width, ground));
    }

    pub fn placeholder_after_caret(mut self) -> Self {
        self.after_caret = true;
        self
    }

    pub fn placeholder_inset(&self) -> Pixels {
        match self.after_caret && self.content.is_empty() {
            true => CARET + CARET_GAP,
            false => px(0.),
        }
    }

    pub fn with_draft(mut self, text: SharedString) -> Self {
        self.selected_range = text.len()..text.len();
        self.content = text;
        self
    }

    pub fn with_text(mut self, text: SharedString) -> Self {
        self.selected_range = 0..text.len();
        self.undirected = true;
        self.content = text;
        self
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn composing(&self) -> bool {
        self.marked_range.is_some()
    }

    fn blink_drawn(&mut self, blinks: bool, window: &Window, cx: &mut Context<Self>) -> bool {
        if !blinks {
            self.blink = Blink::default();
            return true;
        }
        self.blink.drawn = true;
        let seen = (
            self.content.clone(),
            self.selected_range.clone(),
            self.marked_range.clone(),
        );
        if self.blink.seen.as_ref() != Some(&seen) {
            self.blink.seen = Some(seen);
            self.blink.hidden = false;
            self.blink_next(window, cx);
        } else if self.blink.turn.is_none() {
            self.blink_next(window, cx);
        }
        !self.blink.hidden
    }

    fn blink_next(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (on, off) = BLINK.get();
        let spell = if self.blink.hidden { off } else { on };
        self.blink.turn = Some(cx.spawn_in(window, async move |field, cx| {
            cx.background_executor().timer(spell).await;
            field
                .update_in(cx, |field, window, cx| field.blink_turn(window, cx))
                .ok();
        }));
    }

    fn blink_turn(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(turn) = self.blink.turn.take() {
            turn.detach()
        }
        let blinks = self.blink.drawn
            && self.focus_handle.is_focused(window)
            && window_has_keyboard(window)
            && !cx.reduce_motion();
        match blinks {
            true => {
                self.blink.hidden = !self.blink.hidden;
                self.blink.drawn = false;
                self.blink_next(window, cx);
            }
            false => self.blink = Blink::default(),
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn caret_hidden(&self) -> bool {
        self.blink.hidden
    }

    #[cfg(test)]
    pub(crate) fn blinking(&self) -> bool {
        self.blink.turn.is_some()
    }

    pub fn committed_change(&self, last: &str) -> Option<&str> {
        (!self.composing() && self.content != last).then_some(self.text())
    }

    pub fn committed(&self) -> String {
        match &self.marked_range {
            Some(marked) => format!(
                "{}{}",
                &self.content[..marked.start],
                &self.content[marked.end..]
            ),
            None => self.content.to_string(),
        }
    }

    pub fn menu_shown(&self) -> bool {
        self.menu_shown
    }

    pub fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    pub fn pasted(&self) -> bool {
        self.pasted
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.grow(false, Self::previous_boundary, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.grow(true, Self::next_boundary, window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by_word(false, words::start_before, window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by_word(true, words::end_after, window, cx);
    }

    fn next_word_start(&mut self, _: &NextWordStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by_word(true, words::next_start, window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grow(
            false,
            |field, at| field.word_from(at, false, words::start_before),
            window,
            cx,
        );
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grow(
            true,
            |field, at| field.word_from(at, true, words::end_after),
            window,
            cx,
        );
    }

    fn select_to_next_word_start(
        &mut self,
        _: &SelectToNextWordStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grow(
            true,
            |field, at| field.word_from(at, true, words::next_start),
            window,
            cx,
        );
    }

    fn select_to_start(&mut self, _: &SelectToStart, window: &mut Window, cx: &mut Context<Self>) {
        self.grow(false, |_, _| 0, window, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.grow(true, |field, _| field.content.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.select_whole(0..self.content.len(), window, cx)
    }

    fn move_by_word(
        &mut self,
        forward: bool,
        step: fn(&str, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing() {
            return;
        }
        let from = if forward {
            self.selected_range.end
        } else {
            self.selected_range.start
        };
        self.move_to(self.word_from(from, forward, step), window, cx)
    }

    fn grow(
        &mut self,
        forward: bool,
        to: impl FnOnce(&Self, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing() {
            return;
        }
        if self.undirected && Keys::HERE == Keys::Mac {
            self.selection_reversed = !forward;
        }
        self.select_to(to(self, self.cursor_offset()), window, cx)
    }

    fn word_from(&self, offset: usize, forward: bool, step: fn(&str, usize) -> usize) -> usize {
        match (self.secure, forward) {
            (true, true) => self.content.len(),
            (true, false) => 0,
            (false, _) => step(&self.content, offset),
        }
    }

    fn word_at(&self, offset: usize) -> Range<usize> {
        match self.secure {
            true => 0..self.content.len(),
            false => words::at(&self.content, offset, Keys::HERE == Keys::Windows),
        }
    }

    fn select_whole(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(range.start, window, cx);
        self.select_to(range.end, window, cx);
        self.undirected = true;
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        if !self.composing() {
            self.move_to(0, window, cx);
        }
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        if !self.composing() {
            self.move_to(self.content.len(), window, cx);
        }
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_to_start(&mut self, _: &DeleteToStart, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_to(0, window, cx);
    }

    fn delete_word_back(
        &mut self,
        _: &DeleteWordBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.word_from(self.cursor_offset(), false, words::start_before);
        self.delete_to(start, window, cx);
    }

    fn delete_word_forward(
        &mut self,
        _: &DeleteWordForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.word_from(self.cursor_offset(), true, words::end_after);
        self.delete_to(end, window, cx);
    }

    fn delete_to_next_word_start(
        &mut self,
        _: &DeleteToNextWordStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.word_from(self.cursor_offset(), true, words::next_start);
        self.delete_to(end, window, cx);
    }

    fn delete_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        if self.selected_range.is_empty() {
            if offset == self.cursor_offset() {
                window.play_system_bell();
                return;
            }
            self.select_to(offset, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();
        let at = self.index_for_mouse_position(event.position);
        self.word_drag = None;
        let clicks = if self.composing() {
            1
        } else {
            event.click_count
        };
        if event.modifiers.shift {
            self.grow(at >= self.selected_range.start, |_, _| at, window, cx);
        } else if clicks == 2 {
            let word = self.word_at(self.index_under_mouse(event.position));
            self.select_whole(word.clone(), window, cx);
            self.word_drag = Some(word);
        } else if clicks >= 3 {
            self.select_whole(0..self.content.len(), window, cx);
            self.is_selecting = false;
        } else {
            self.move_to(at, window, cx)
        }
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = cx.try_global::<FieldMenu>().map(|menu| menu.0.clone()) else {
            return;
        };
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        let at = self.index_for_mouse_position(event.position);
        if at < self.selected_range.start || at > self.selected_range.end {
            self.move_to(at, window, cx);
        }
        self.show_menu(menu, event.position, false, window, cx);
    }

    fn open_menu(&mut self, _: &OpenMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = cx.try_global::<FieldMenu>().map(|menu| menu.0.clone()) else {
            return;
        };
        let Some(bounds) = self.last_bounds else {
            return;
        };
        let at = match self
            .lines
            .as_ref()
            .filter(|lines| lines.text == self.content)
        {
            Some(lines) => {
                let caret = lines.position(self.cursor_offset());
                let top = bounds.top() - self.scroll_y;
                point(bounds.left() + caret.x, top + caret.y + lines.line_height)
            }
            None => {
                let x = (self.last_layout.as_ref())
                    .filter(|line| line.text == self.content)
                    .map_or(px(0.), |line| line.x_for_index(self.cursor_offset()));
                point(bounds.left() + x - self.scroll, bounds.bottom())
            }
        };
        self.show_menu(menu, at, true, window, cx);
    }

    fn show_menu(
        &mut self,
        menu: Rc<ShowMenu>,
        position: Point<Pixels>,
        from_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = !self.selected_range.is_empty();
        let copies = selected && !self.secure;
        let mut items: Vec<(&str, bool, Option<Box<dyn Action>>)> = vec![
            ("Cut", copies, Some(Box::new(Cut))),
            ("Copy", copies, Some(Box::new(Copy))),
            ("Paste", true, Some(Box::new(Paste))),
        ];
        if self.paste_and_go {
            items.push(("Paste and Go", true, Some(Box::new(PasteAndGo))));
            items.push(("Paste and Search", true, Some(Box::new(PasteAndSearch))));
        }
        items.push(("", false, None));
        items.push((
            "Select All",
            !self.content.is_empty(),
            Some(Box::new(SelectAll)),
        ));
        let titles = (items.iter())
            .map(|&(title, enabled, _)| (menu::label_on(title, keys::OFF_THE_MAC), enabled))
            .collect();
        let mut actions: Vec<Option<Box<dyn Action>>> =
            items.into_iter().map(|(_, _, action)| action).collect();
        let field = cx.weak_entity();
        let chosen: Chosen = Box::new(move |closed, window, cx| {
            let away = field.update(cx, |field, _| {
                field.menu_shown = false;
                closed == Closed::Left
            });
            if let Some(action) = closed
                .chosen()
                .and_then(|index| actions.get_mut(index)?.take())
            {
                window.dispatch_action(action, cx);
            }
            if away.unwrap_or(false) {
                field.update(cx, |_, cx| cx.emit(Away)).ok();
            }
        });
        self.menu_shown = true;
        menu(titles, position, from_keys, window, chosen, cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        let Some(word) = self.word_drag.clone() else {
            return self.select_to(self.index_for_mouse_position(event.position), window, cx);
        };
        let under = self.word_at(self.index_under_mouse(event.position));
        let reversed = under.start < word.start;
        self.selected_range = under.start.min(word.start)..under.end.max(word.end);
        self.selection_reversed = reversed;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_as(true, window, cx)
    }

    fn paste_as(&mut self, folds: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.keeps_pastes {
            return self.paste_kept(folds, window, cx);
        }
        let field = cx.entity().downgrade();
        let window = window.window_handle();
        crate::clipboard::read_text(cx, move |text, cx| {
            let Some(text) = text else { return };
            window
                .update(cx, |_, window, cx| {
                    field.update(cx, |field, cx| field.paste_text(&text, window, cx))
                })
                .ok();
        });
    }

    fn paste_kept(&mut self, folds: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.entity().downgrade();
        let window = window.window_handle();
        crate::clipboard::read(cx, move |item, cx| {
            let Some(item) = item else { return };
            let paths = item
                .entries()
                .iter()
                .filter_map(|entry| match entry {
                    gpui::ClipboardEntry::ExternalPaths(files) => Some(files.paths()),
                    _ => None,
                })
                .flatten()
                .take(501)
                .cloned()
                .collect::<Vec<_>>();
            if !paths.is_empty() {
                _ = field.update(cx, |_, cx| cx.emit(Kept::Paths(paths)));
                return;
            }
            let images = crate::pastes::offered(&item);
            let text = item.text().filter(|text| !text.is_empty());
            window
                .update(cx, |_, window, cx| {
                    field.update(cx, |field, cx| {
                        if !images.is_empty() {
                            cx.emit(Kept::Images(images));
                        }
                        match text {
                            Some(text) if folds && crate::pastes::is_long(&text) => {
                                cx.emit(Kept::Long(text))
                            }
                            Some(text) => field.paste_text(&text, window, cx),
                            None => {}
                        }
                    })
                })
                .ok();
        });
    }

    fn paste_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = match self.multi_line {
            Some(_) => text.replace("\r\n", "\n").replace('\r', "\n"),
            None => text.replace("\n", " "),
        };
        let text = if self.paste_and_go {
            without_javascript(&text)
        } else {
            &text
        };
        self.replace_text_in_range(None, text, window, cx);
        self.pasted = true;
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.secure {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.secure {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.undirected = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(bounds) = self.last_bounds.as_ref() else {
            return 0;
        };
        if let Some(lines) = self.lines.as_ref() {
            if lines.text != self.shown() {
                return self.cursor_offset();
            }
            let within = position - bounds.origin;
            let at = lines.index(point(within.x, within.y + self.scroll_y));
            return self.text_offset(at);
        }
        let Some(line) = self.last_layout.as_ref() else {
            return 0;
        };
        if line.text != self.shown() {
            return self.cursor_offset();
        }
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        self.text_offset(line.closest_index_for_x(position.x - bounds.left() + self.scroll))
    }

    fn index_under_mouse(&self, position: Point<Pixels>) -> usize {
        if self.lines.is_some() {
            return self.index_for_mouse_position(position);
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if self.content.is_empty() {
            return 0;
        }
        if line.text != self.shown() {
            return self.cursor_offset();
        }
        match line.index_for_x(position.x - bounds.left() + self.scroll) {
            Some(index) => self.text_offset(index),
            None => self.content.len(),
        }
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.undirected = false;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.multi_line.is_none() {
            return cx.propagate();
        }
        if self.marked_range.is_none() {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.by_row(false, false, window, cx)
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.by_row(true, false, window, cx)
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.by_row(false, true, window, cx)
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.by_row(true, true, window, cx)
    }

    fn by_row(&mut self, down: bool, select: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        let Some(lines) = (self.lines.as_ref()).filter(|lines| lines.text == self.shown()) else {
            return cx.propagate();
        };
        let at = lines.position(self.shown_offset(self.cursor_offset()));
        let tall = lines.line_height;
        let y = match down {
            true => at.y + tall,
            false => at.y - tall,
        };
        if y < px(0.) || y >= lines.height() {
            return cx.propagate();
        }
        let to = self.text_offset(lines.index(point(at.x, y + tall / 2.)));
        match select {
            true => self.select_to(to, window, cx),
            false => self.move_to(to, window, cx),
        }
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn fitted<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        match self.multi_line {
            None if text.contains(['\n', '\r']) => text.replace(['\n', '\r'], "").into(),
            _ => text.into(),
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    pub fn reset(&mut self, text: SharedString, window: &Window, cx: &mut Context<Self>) {
        self.clear_history();
        self.selected_range = 0..text.len();
        self.content = text;
        self.selection_reversed = false;
        self.undirected = true;
        self.marked_range = None;
        self.pasted = false;
        self.last_layout = None;
        self.last_bounds = None;
        self.lines = None;
        self.scroll_y = px(0.);
        self.keyboard_drawn = false;
        self.scroll = px(0.);
        self.is_selecting = false;
        self.word_drag = None;
        self.edited = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn set_text(
        &mut self,
        text: SharedString,
        caret: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_history();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.undirected = false;
        self.content = text;
        self.marked_range = None;
        self.edited = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: SharedString, cx: &mut Context<Self>) {
        self.placeholder = placeholder;
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }

    pub fn complete(
        &mut self,
        text: SharedString,
        typed: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_history();
        self.selected_range = typed..text.len();
        self.selection_reversed = true;
        self.undirected = false;
        self.content = text;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.undirected = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let typing = (range.is_empty()
            && range == self.selected_range
            && new_text.chars().count() == 1
            && !new_text.starts_with(char::is_whitespace))
        .then_some(range.start + new_text.len());
        self.checkpoint(typing);
        let new_text = self.fitted(new_text);
        let new_text = new_text.as_ref();

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        self.pasted = false;
        self.edited = true;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.checkpoint(None);
        let new_text = self.fitted(new_text);
        let new_text = new_text.as_ref();

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.pasted = false;
        self.edited = true;
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if let Some(lines) = &self.lines {
            if self.content.is_empty() {
                return Some(Bounds::new(bounds.origin, size(px(0.), lines.line_height)));
            }
            if lines.text != self.shown() {
                return None;
            }
            let range = self.range_from_utf16(&range_utf16);
            let (from, to) = (
                lines.position(self.shown_offset(range.start)),
                lines.position(self.shown_offset(range.end)),
            );
            let to_x = if to.y == from.y { to.x } else { from.x };
            let top = bounds.top() - self.scroll_y + from.y;
            return Some(Bounds::from_corners(
                point(bounds.left() + from.x, top),
                point(bounds.left() + to_x, top + lines.line_height),
            ));
        }
        let last_layout = self.last_layout.as_ref()?;
        if self.content.is_empty() {
            return Some(Bounds::new(bounds.origin, size(px(0.), bounds.size.height)));
        }
        if last_layout.text != self.shown() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let left = bounds.left() - self.scroll;
        Some(Bounds::from_corners(
            point(
                left + last_layout.x_for_index(self.shown_offset(range.start)),
                bounds.top(),
            ),
            point(
                left + last_layout.x_for_index(self.shown_offset(range.end)),
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        if let Some(lines) = &self.lines {
            if lines.text != self.shown() {
                return None;
            }
            let at = lines.index(gpui::point(line_point.x, line_point.y + self.scroll_y));
            return Some(self.offset_to_utf16(self.text_offset(at)));
        }
        let last_layout = self.last_layout.as_ref()?;

        if last_layout.text != self.shown() {
            return None;
        }
        let utf8_index =
            self.text_offset(last_layout.closest_index_for_x(line_point.x + self.scroll));
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    lines: Option<Lines>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll: Pixels,
    fades: Vec<PaintQuad>,
}

pub const CARET: Pixels = px(2.);
const CARET_GAP: Pixels = px(2.);

const SOLID: f32 = 2. / 3.;

fn scrolled(scroll: Pixels, caret: Pixels, text: Pixels, width: Pixels, margin: Pixels) -> Pixels {
    let end = (text + CARET - width).max(px(0.));
    let margin = margin.min(width / 4.);
    let mut scroll = scroll.min(end);
    if caret + CARET > scroll + width - margin {
        scroll = caret + CARET - width + margin;
    }
    if caret < scroll + margin {
        scroll = caret - margin;
    }
    scroll.clamp(px(0.), end)
}

fn runs(
    input: &TextInput,
    text: &SharedString,
    color: Hsla,
    style: &gpui::TextStyle,
) -> Vec<TextRun> {
    let display_text = text;
    let text_color = color;
    let run = TextRun {
        len: display_text.len(),
        font: style.font(),
        color: text_color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let marked_range = (input.marked_range.as_ref())
        .map(|marked| input.shown_offset(marked.start)..input.shown_offset(marked.end));
    if let Some(marked_range) = marked_range.as_ref() {
        vec![
            TextRun {
                len: marked_range.start,
                ..run.clone()
            },
            TextRun {
                len: marked_range.end - marked_range.start,
                underline: Some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.0),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: display_text.len() - marked_range.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect()
    } else {
        vec![run]
    }
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        let Some(most) = input.multi_line else {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        };
        let text_style = window.text_style();
        let text = match input.content.is_empty() {
            true => input.placeholder.clone(),
            false => input.shown(),
        };
        let runs = runs(input, &text, text_style.color, &text_style);
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let tall = window.line_height();
        let measure = move |known: gpui::Size<Option<Pixels>>,
                            space: gpui::Size<AvailableSpace>,
                            window: &mut Window,
                            _: &mut App| {
            let width = known.width.or(match space.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let shaped = width.and_then(|width| {
                let system = window.text_system();
                system
                    .shape_text(text.clone(), font_size, &runs, Some(width), None)
                    .ok()
            });
            let rows = shaped.map_or(1, |lines| {
                (lines.iter())
                    .map(|line| line.wrap_boundaries().len() + 1)
                    .sum::<usize>()
            });
            size(width.unwrap_or_default(), tall * rows.clamp(1, most))
        };
        (window.request_measured_layout(style, measure), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if self.input.read(cx).multi_line.is_some() {
            return self.prepaint_lines(bounds, window, cx);
        }
        let input = self.input.read(cx);
        let content = input.shown();
        let selected = &input.selected_range;
        let selected_range = input.shown_offset(selected.start)..input.shown_offset(selected.end);
        let cursor = input.shown_offset(input.cursor_offset());
        let style = window.text_style();
        let empty = content.is_empty();
        let all = !empty && selected_range == (0..content.len());

        let (display_text, text_color) = if content.is_empty() {
            (input.placeholder.clone(), input.placeholder_color)
        } else {
            (content, style.color)
        };

        let runs = runs(input, &display_text, text_color, &style);

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_pos = line.x_for_index(cursor);
        let width = bounds.size.width;
        let fade = input.fade.map_or(px(0.), |(width, _)| width);
        let scroll = if empty {
            px(0.)
        } else if all {
            input.scroll.min((line.width - width).max(px(0.)))
        } else {
            scrolled(input.scroll, cursor_pos, line.width, width, fade)
        };
        let left = bounds.left() - scroll;
        let (selection, cursor) = if selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(left + cursor_pos, bounds.top()),
                        size(CARET, bounds.bottom() - bounds.top()),
                    ),
                    own_or_texts(input.caret_color, None, style.color).0,
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(left + line.x_for_index(selected_range.start), bounds.top()),
                        point(left + line.x_for_index(selected_range.end), bounds.bottom()),
                    ),
                    own_or_texts(None, input.selection_color, style.color).1,
                )),
                None,
            )
        };
        let mut fades = Vec::new();
        if let Some((fade, ground)) = input.fade {
            let (clear, ground) = (
                linear_color_stop(ground.opacity(0.), 0.),
                linear_color_stop(ground, SOLID),
            );
            let band =
                |x: Pixels| Bounds::new(point(x, bounds.top()), size(fade, bounds.size.height));
            if scroll > px(0.) {
                fades.push(fill(
                    band(bounds.left()),
                    linear_gradient(270., clear, ground),
                ));
            }
            if line.width - scroll > width {
                fades.push(fill(
                    band(bounds.right() - fade),
                    linear_gradient(90., clear, ground),
                ));
            }
        }
        self.input.update(cx, |input, _| input.scroll = scroll);
        PrepaintState {
            line: Some(line),
            lines: None,
            selections: Vec::new(),
            cursor,
            selection,
            scroll,
            fades,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let Some(line) = prepaint.line.take() else {
            return self.paint_lines(bounds, prepaint, window, cx);
        };
        let caret = self.caret_shown(prepaint.cursor.is_some(), window, cx);
        let tall = window.line_height();
        let mask = Bounds::from_corners(
            point(bounds.left(), bounds.top() - tall),
            point(bounds.right(), bounds.bottom() + tall),
        );
        let clip = prepaint.scroll > px(0.) || line.width > bounds.size.width;
        window.with_content_mask(clip.then_some(ContentMask { bounds: mask }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection)
            }
            let inset = self.input.read(cx).placeholder_inset();
            let origin = point(bounds.left() - prepaint.scroll + inset, bounds.top());
            line.paint(origin, tall, gpui::TextAlign::Left, None, window, cx)
                .unwrap();
            for fade in prepaint.fades.drain(..) {
                window.paint_quad(fade);
            }
            if caret && let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, _| {
            input.last_layout = Some(line);
            input.lines = None;
        });
        self.drawn(bounds, window, cx);
    }
}

impl TextElement {
    fn prepaint_lines(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> PrepaintState {
        let input = self.input.read(cx);
        let content = input.shown();
        let empty = content.is_empty();
        let style = window.text_style();
        let (text, color) = match empty {
            true => (input.placeholder.clone(), input.placeholder_color),
            false => (content, style.color),
        };
        let runs = runs(input, &text, color, &style);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let tall = window.line_height();
        let wrapped = (window.text_system())
            .shape_text(
                text.clone(),
                font_size,
                &runs,
                Some(bounds.size.width),
                None,
            )
            .map(|lines| lines.into_vec())
            .unwrap_or_default();
        let lines = Lines::new(text, wrapped, tall);
        let selected = input.shown_offset(input.selected_range.start)
            ..input.shown_offset(input.selected_range.end);
        let caret = match empty {
            true => point(px(0.), px(0.)),
            false => lines.position(input.shown_offset(input.cursor_offset())),
        };
        let height = bounds.size.height;
        let mut scroll = (input.scroll_y).min((lines.height() - height).max(px(0.)));
        if caret.y + tall > scroll + height {
            scroll = caret.y + tall - height;
        }
        if caret.y < scroll {
            scroll = caret.y;
        }
        let origin = point(bounds.left(), bounds.top() - scroll);
        let at = |rect: Bounds<Pixels>| Bounds {
            origin: rect.origin + origin,
            size: rect.size,
        };
        let (selections, cursor) = match selected.is_empty() || empty {
            true => (
                Vec::new(),
                Some(fill(
                    at(Bounds::new(caret, size(CARET, tall))),
                    own_or_texts(input.caret_color, None, style.color).0,
                )),
            ),
            false => {
                let ink = own_or_texts(None, input.selection_color, style.color).1;
                let rects = lines.rects(selected, bounds.size.width);
                (
                    rects.into_iter().map(|rect| fill(at(rect), ink)).collect(),
                    None,
                )
            }
        };
        self.input.update(cx, |input, _| input.scroll_y = scroll);
        PrepaintState {
            line: None,
            lines: Some(lines),
            selections,
            cursor,
            selection: None,
            scroll,
            fades: Vec::new(),
        }
    }

    fn paint_lines(
        &mut self,
        bounds: Bounds<Pixels>,
        prepaint: &mut PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let Some(lines) = prepaint.lines.take() else {
            return;
        };
        let caret = self.caret_shown(prepaint.cursor.is_some(), window, cx);
        let inset = self.input.read(cx).placeholder_inset();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for selection in prepaint.selections.drain(..) {
                window.paint_quad(selection);
            }
            let mut top = bounds.top() - prepaint.scroll;
            for (_, line) in &lines.lines {
                let origin = point(bounds.left() + inset, top);
                (line.paint(
                    origin,
                    lines.line_height,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                ))
                .ok();
                top += line.size(lines.line_height).height;
            }
            if caret && let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        self.input.update(cx, |input, cx| {
            let rows = input.rows_drawn();
            input.last_layout = None;
            input.lines = Some(lines);
            if input.rows_drawn() != rows {
                let field = cx.entity();
                cx.defer(move |cx| field.update(cx, |_, cx| cx.notify()));
            }
        });
        self.drawn(bounds, window, cx);
    }

    fn caret_shown(&self, caret: bool, window: &mut Window, cx: &mut App) -> bool {
        let focused = self.input.read(cx).focus_handle.is_focused(window);
        let blinks = caret && focused && window_has_keyboard(window) && !cx.reduce_motion();
        let shown = self
            .input
            .update(cx, |input, cx| input.blink_drawn(blinks, window, cx));
        focused && shown
    }

    fn drawn(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        let focused = focus_handle.is_focused(window);
        self.input.update(cx, |input, _cx| {
            input.last_bounds = Some(bounds);
            if focused && !input.keyboard_drawn {
                woven_core_ffi::log!("browser: field {} has the keyboard", input.name());
            }
            input.keyboard_drawn = focused;
        });
        if focused {
            let window_id = window.window_handle().window_id();
            TYPING.with_borrow_mut(|typing| {
                typing.insert(
                    window_id,
                    (focus_handle.downgrade(), self.input.downgrade()),
                )
            });
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(colors) = self.follows.as_ref().map(|colors| colors(cx)) {
            self.wear(colors);
        }
        div()
            .id("text-input")
            .when(window.is_a11y_active(), |field| {
                let name = self.name();
                let role = if self.secure {
                    Role::PasswordInput
                } else {
                    Role::TextInput
                };
                let shown = self.shown();
                let characters =
                    |offset| shown[..self.shown_offset(offset)].graphemes(true).count();
                let anchor = match self.selection_reversed {
                    true => self.selected_range.end,
                    false => self.selected_range.start,
                };
                let (anchor, focus) = (characters(anchor), characters(self.cursor_offset()));
                field
                    .role(role)
                    .aria_label(name)
                    .aria_value(shown.clone())
                    .a11y_synthetic_children(move |builder| {
                        let mut run = accesskit::Node::new(Role::TextRun);
                        let lengths = shown.graphemes(true).map(|each| each.len().min(255) as u8);
                        run.set_character_lengths(lengths.collect::<Vec<_>>());
                        run.set_value(shown.to_string());
                        let node = builder.synthetic_node_id("text");
                        builder.push_child(node, run);
                        let at = |character_index| accesskit::TextPosition {
                            node,
                            character_index,
                        };
                        builder
                            .parent_node()
                            .set_text_selection(accesskit::TextSelection {
                                anchor: at(anchor),
                                focus: at(focus),
                            });
                    })
            })
            .flex()
            .key_context(match self.multi_line {
                Some(_) => "TextInput multi_line",
                None => "TextInput",
            })
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::delete_word_back))
            .on_action(cx.listener(Self::delete_word_forward))
            .on_action(cx.listener(Self::delete_to_next_word_start))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::next_word_start))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_to_next_word_start))
            .on_action(cx.listener(Self::select_to_start))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::open_menu))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(|field, _: &PasteAndMatchStyle, window, cx| {
                field.paste_as(false, window, cx)
            }))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(|field, _: &Undo, window, cx| {
                if field.undo_passes_now() {
                    cx.propagate()
                } else {
                    field.step_edit(false, window, cx);
                }
            }))
            .on_action(cx.listener(|field, _: &Redo, window, cx| {
                if field.undo_passes_now() {
                    cx.propagate()
                } else {
                    field.step_edit(true, window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_down_out(cx.listener(|field, _, window, cx| {
                if field.focus_handle.is_focused(window) {
                    cx.emit(Away)
                }
            }))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod blink_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod korean;
#[cfg(test)]
mod leave_tests;
#[cfg(test)]
mod lines_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typing_tests;
#[cfg(test)]
mod word_tests;
#[cfg(test)]
mod model_tests {
    use gpui::{TestAppContext, VisualTestContext};
    use proptest::prelude::*;

    use super::*;

    const PIECES: &[&str] = &[
        "a",
        "Z",
        " ",
        "-",
        ".",
        "日本",
        "語",
        "かな",
        "カ",
        "e\u{301}",
        "\u{308}",
        "👩\u{200d}💻",
        "🇯🇵",
        "😀",
        "\r\n",
        "\n",
        "\r",
        "\t",
    ];

    fn text() -> impl Strategy<Value = String> {
        prop::collection::vec(prop::sample::select(PIECES), 0..4).prop_map(|pieces| pieces.concat())
    }

    fn utf16_range() -> impl Strategy<Value = Range<usize>> {
        (0usize..24, 0usize..6).prop_map(|(start, length)| start..start + length)
    }

    #[derive(Clone, Debug)]
    enum Op {
        Type(String),
        Replace(Range<usize>, String),
        Mark(Option<Range<usize>>, String, Option<Range<usize>>),
        Unmark,
        Select(Range<usize>),
        Read(Range<usize>),
        Paste(String),
        Key(usize),
    }

    const KEYS: usize = 23;

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            3 => text().prop_map(Op::Type),
            1 => (utf16_range(), text()).prop_map(|(range, text)| Op::Replace(range, text)),
            3 => (
                prop::option::of(utf16_range()),
                text(),
                prop::option::of(utf16_range())
            )
                .prop_map(|(range, text, selected)| Op::Mark(range, text, selected)),
            1 => Just(Op::Unmark),
            1 => utf16_range().prop_map(Op::Select),
            1 => utf16_range().prop_map(Op::Read),
            1 => text().prop_map(Op::Paste),
            6 => (0..KEYS).prop_map(Op::Key),
        ]
    }

    struct Root {
        field: Entity<TextInput>,
    }

    impl Render for Root {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            drawing(window);
            div()
                .size_full()
                .child(div().h(px(60.)).w(px(200.)).child(self.field.clone()))
        }
    }

    fn press(key: usize, field: &mut TextInput, window: &mut Window, cx: &mut Context<TextInput>) {
        match key {
            0 => field.left(&Left, window, cx),
            1 => field.right(&Right, window, cx),
            2 => field.word_left(&WordLeft, window, cx),
            3 => field.word_right(&WordRight, window, cx),
            4 => field.next_word_start(&NextWordStart, window, cx),
            5 => field.select_left(&SelectLeft, window, cx),
            6 => field.select_right(&SelectRight, window, cx),
            7 => field.select_word_left(&SelectWordLeft, window, cx),
            8 => field.select_word_right(&SelectWordRight, window, cx),
            9 => field.select_to_next_word_start(&SelectToNextWordStart, window, cx),
            10 => field.select_to_start(&SelectToStart, window, cx),
            11 => field.select_to_end(&SelectToEnd, window, cx),
            12 => field.select_all(&SelectAll, window, cx),
            13 => field.home(&Home, window, cx),
            14 => field.end(&End, window, cx),
            15 => field.backspace(&Backspace, window, cx),
            16 => field.delete(&Delete, window, cx),
            17 => field.delete_word_back(&DeleteWordBack, window, cx),
            18 => field.delete_word_forward(&DeleteWordForward, window, cx),
            19 => field.delete_to_next_word_start(&DeleteToNextWordStart, window, cx),
            20 => field.delete_to_start(&DeleteToStart, window, cx),
            21 => field.newline(&Newline, window, cx),
            _ => field.cut(&Cut, window, cx),
        }
    }

    fn run(op: &Op, field: &mut TextInput, window: &mut Window, cx: &mut Context<TextInput>) {
        match op.clone() {
            Op::Type(text) => field.replace_text_in_range(None, &text, window, cx),
            Op::Replace(range, text) => field.replace_text_in_range(Some(range), &text, window, cx),
            Op::Mark(range, text, selected) => {
                field.replace_and_mark_text_in_range(range, &text, selected, window, cx)
            }
            Op::Unmark => field.unmark_text(window, cx),
            Op::Select(range) => field.set_selected_text_range(range, window, cx),
            Op::Read(range) => {
                let mut actual = None;
                let read = field.text_for_range(range, &mut actual, window, cx);
                let actual = actual.expect("the range read");
                assert_eq!(
                    read.map(|read| read.encode_utf16().count()),
                    Some(actual.len())
                );
                field.selected_text_range(false, window, cx);
                field.marked_text_range(window, cx);
                field.text_length_utf16(window, cx);
            }
            Op::Paste(text) => field.paste_text(&text, window, cx),
            Op::Key(key) => press(key, field, window, cx),
        }
    }

    fn broken(field: &TextInput, multi_line: bool) -> Option<String> {
        let text = field.content.as_ref();
        let on_boundary = |at: usize| at <= text.len() && text.is_char_boundary(at);
        let selection = &field.selected_range;
        if selection.start > selection.end
            || !on_boundary(selection.start)
            || !on_boundary(selection.end)
        {
            return Some(format!("selection {selection:?} in {text:?}"));
        }
        if let Some(marked) = &field.marked_range
            && (marked.start > marked.end || !on_boundary(marked.start) || !on_boundary(marked.end))
        {
            return Some(format!("marked {marked:?} in {text:?}"));
        }
        if !multi_line && text.contains(['\n', '\r']) {
            return Some(format!("a single-line field holds a line break: {text:?}"));
        }
        None
    }

    #[gpui::test]
    fn edit_menu_checks_focus_selection_history_and_marked_text(cx: &mut TestAppContext) {
        use EditCommand as Edit;
        let (root, cx) = cx.add_window_view(|_, cx| Root {
            field: cx.new(|cx| TextInput::new("Draft", cx).with_history()),
        });
        let field = root.read_with(cx, |root, _| root.field.clone());
        field.update_in(cx, |field, window, cx| {
            window.focus(&field.focus_handle, cx);
            field.reset("straße 日本, mOOn".into(), window, cx);
        });
        cx.run_until_parked();
        root.update_in(cx, |_, window, cx| {
            assert!(Edit::Uppercase.route(false, window, cx));
            assert!(!Edit::Undo.route(true, window, cx));
            assert!(Edit::Uppercase.route(true, window, cx));
            assert_eq!(field.read(cx).text(), "STRASSE 日本, MOON");
            assert!(Edit::Undo.route(true, window, cx));
            assert_eq!(field.read(cx).text(), "straße 日本, mOOn");
            assert!(Edit::Redo.route(true, window, cx));
            assert!(Edit::Lowercase.route(true, window, cx));
            assert_eq!(field.read(cx).text(), "strasse 日本, moon");
            assert!(Edit::Capitalize.route(true, window, cx));
            assert_eq!(field.read(cx).text(), "Strasse 日本, Moon");
            assert!(Edit::Delete.route(true, window, cx));
            assert_eq!(field.read(cx).text(), "");
            assert!(!Edit::Delete.route(true, window, cx));
            field.update(cx, |field, cx| {
                field.replace_and_mark_text_in_range(None, "にほん", None, window, cx);
            });
            for action in [
                Edit::Undo,
                Edit::SelectAll,
                Edit::Paste,
                Edit::Delete,
                Edit::Uppercase,
            ] {
                assert!(!action.route(true, window, cx));
            }
            assert!(field.read(cx).composing());
            assert_eq!(field.read(cx).text(), "にほん");
            window.blur(cx);
            assert!(!Edit::SelectAll.route(false, window, cx));
        });
    }

    #[gpui::test]
    fn secure_fields_never_offer_copy_or_transform(cx: &mut TestAppContext) {
        use EditCommand as Edit;
        let (root, cx) = cx.add_window_view(|_, cx| Root {
            field: cx.new(|cx| TextInput::new("Private", cx).secure(true).with_history()),
        });
        let field = root.read_with(cx, |root, _| root.field.clone());
        field.update_in(cx, |field, window, cx| {
            window.focus(&field.focus_handle, cx);
            field.reset("example".into(), window, cx);
        });
        cx.run_until_parked();
        root.update_in(cx, |_, window, cx| {
            for action in [
                Edit::Copy,
                Edit::Cut,
                Edit::Undo,
                Edit::Uppercase,
                Edit::Lowercase,
                Edit::Capitalize,
            ] {
                assert!(!action.route(false, window, cx));
            }
            assert_eq!(field.read(cx).text(), "example");
            assert!(Edit::Delete.route(true, window, cx));
            assert_eq!(field.read(cx).text(), "");
        });
    }

    #[test]
    fn history_groups_composition_and_forgets_sent_or_secure_text() {
        let mut cx = TestAppContext::single();
        let (root, cx): (Entity<Root>, &mut VisualTestContext) = cx.add_window_view(|_, cx| Root {
            field: cx.new(|cx| TextInput::new("Draft", cx).multi_line(3).with_history()),
        });
        let field = root.read_with(cx, |root, _| root.field.clone());
        field.update_in(cx, |field, window, cx| {
            field.replace_text_in_range(None, "😀", window, cx);
            field.replace_and_mark_text_in_range(None, "に", None, window, cx);
            field.replace_and_mark_text_in_range(None, "にほん", Some(3..3), window, cx);
            field.step_edit(false, window, cx);
            assert!(field.composing());
            field.replace_text_in_range(None, "日本", window, cx);
            assert_eq!(field.text(), "😀日本");
            field.step_edit(false, window, cx);
            assert_eq!(field.text(), "😀");
            assert_eq!(field.selection(), 4..4);
            field.step_edit(true, window, cx);
            assert_eq!(field.text(), "😀日本");
            field.reset("".into(), window, cx);
            field.step_edit(false, window, cx);
            assert_eq!(field.text(), "");
            field.replace_text_in_range(None, "a", window, cx);
            field.replace_text_in_range(None, "b", window, cx);
            field.step_edit(false, window, cx);
            assert_eq!(field.text(), "");
            field.replace_text_in_range(None, "c", window, cx);
            field.step_edit(true, window, cx);
            assert_eq!(field.text(), "c");
        });
        cx.new(|cx| {
            let field = TextInput::new("Password", cx).secure(true).with_history();
            assert!(field.history.is_none());
            field
        });
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn every_edit_keeps_the_selection_and_composition_on_characters(
            multi_line in any::<bool>(),
            secure in any::<bool>(),
            start in text(),
            ops in prop::collection::vec(op(), 20..40),
        ) {
            let mut cx = TestAppContext::single();
            let (root, cx): (Entity<Root>, &mut VisualTestContext) =
                cx.add_window_view(|_, cx| Root {
                    field: cx.new(|cx| {
                        let field = TextInput::new("Name", cx).secure(secure);
                        match multi_line {
                            true => field.multi_line(3),
                            false => field,
                        }
                    }),
                });
            let field = root.read_with(cx, |root, _| root.field.clone());
            field.update_in(cx, |field, window, cx| {
                window.focus(&field.focus_handle, cx);
                let start = match multi_line {
                    true => start.clone(),
                    false => start.replace(['\n', '\r'], ""),
                };
                field.set_text(start.into(), 0, window, cx);
            });
            for (step, op) in ops.iter().enumerate() {
                let broken = field.update_in(cx, |field, window, cx| {
                    run(op, field, window, cx);
                    broken(field, multi_line)
                });
                if let Some(broken) = broken {
                    prop_assert!(false, "step {step} {op:?}: {broken}");
                }
                if step % 8 == 7 {
                    cx.run_until_parked();
                }
            }
        }
    }
}
