//! A pair of small, host-driven Rune surfaces. AppKit owns both Metal layers and all input.
use rune::embed::{LayerHost, LayerHostOptions};
use rune::tok::{motion, type_};
use rune::{
    AppSpec, Color, Cx, El, Ime, Key, KeyEvent, TextEdit, TextStyle, col, el, row, text, text_input,
};
use std::ffi::{CStr, c_char, c_void};
use std::sync::Arc;

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub tabs: Vec<(u64, String)>,
    pub selected: u64,
    pub space: String,
    pub dark: bool,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Select(u64),
    Open(String),
    Find(String),
    Dismiss,
}

#[derive(Default)]
struct State {
    data: Snapshot,
    field: bool,
    find: bool,
    query: TextEdit,
    choice: Option<Action>,
    open: bool,
}

impl State {
    fn height(&self) -> f32 {
        let rows = if self.find {
            1
        } else {
            self.matches().take(3).count().max(1)
        };
        let chrome = if self.field { 76. } else { 128. };
        chrome + 34. * rows as f32
    }

    fn matches(&self) -> impl Iterator<Item = &(u64, String)> {
        let term = self.query.text.trim().to_lowercase();
        self.data
            .tabs
            .iter()
            .filter(move |(_, title)| title.to_lowercase().contains(&term))
    }

    fn submit(&self) -> Option<Action> {
        let query = self.query.text.trim();
        if self.find {
            return (!query.is_empty()).then(|| Action::Find(query.into()));
        }
        if query.is_empty() {
            return None;
        }
        if let Some((id, _)) = self.matches().next() {
            return Some(Action::Select(*id));
        }
        Some(Action::Open(query.into()))
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let (ink, plate) = if s.data.dark {
        (Color::WHITE, Color::srgb(0x19191b))
    } else {
        (Color::srgb(0x19191b), Color::WHITE)
    };
    let dim = ink.alpha(0.58);
    let muted = ink.alpha(0.07);
    let mut body = col()
        .w_full()
        .h_full()
        .padding(10.)
        .radius(18.)
        .fill(plate.alpha(if s.data.dark { 0.78 } else { 0.60 }))
        .border(1., ink.alpha(0.13));
    if s.field {
        let input = text_input(&s.query, TextStyle::new(17., 450.))
            .key("query")
            .role("textbox")
            .label("One Field")
            .placeholder(
                if s.find {
                    "Find on this page"
                } else {
                    "Search tabs or enter an address"
                },
                dim,
            )
            .h(44.)
            .grow(1.)
            .padding(10.)
            .color(ink)
            .on_edit(|s: &mut State| &mut s.query);
        body = body
            .child(
                row().h(48.).center_y().px(6.).child(input).child(
                    row()
                        .key("submit")
                        .px(10.)
                        .h(30.)
                        .center_y()
                        .radius(8.)
                        .fill(muted)
                        .on_press(|s: &mut State| s.choice = s.submit())
                        .child(
                            text(if s.find { "Find" } else { "Go" })
                                .font(type_::TITLE)
                                .color(ink),
                        ),
                ),
            )
            .child(el().h(1.).fill(ink.alpha(0.1)));
        if s.find {
            return body.child(
                row()
                    .h(36.)
                    .px(10.)
                    .center_y()
                    .child(text("Return for next match").font(type_::LABEL).color(dim)),
            );
        }
        if s.matches().next().is_none() {
            return body.child(
                row().h(36.).px(10.).center_y().child(
                    text("Open address or search the web")
                        .font(type_::BODY)
                        .color(ink),
                ),
            );
        }
    } else {
        body = body
            .child(
                row()
                    .h(34.)
                    .center_y()
                    .px(10.)
                    .gap(8.)
                    .child(el().size(9., 9.).radius(5.).fill(Color::srgb(0x7183d8)))
                    .child(text(s.data.space.clone()).font(type_::TITLE).color(ink)),
            )
            .child(
                row()
                    .key("open")
                    .h(34.)
                    .center_y()
                    .px(10.)
                    .radius(9.)
                    .fill(muted)
                    .on_press(|s: &mut State| s.open = true)
                    .child(text("+   New Tab").font(type_::BODY).grow(1.).color(ink))
                    .child(text("⌘T").font(type_::LABEL).color(dim)),
            )
            .child(
                row()
                    .h(32.)
                    .px(10.)
                    .center_y()
                    .child(text("Tabs").font(type_::LABEL).color(dim)),
            );
    }
    let mut list = col().w_full().pt(4.);
    let active = s
        .matches()
        .take(3)
        .position(|(id, _)| s.field || *id == s.data.selected);
    if let Some(i) = active {
        list = list.child(
            el().key("selection")
                .absolute(0., 4. + i as f32 * 34.)
                .w_full()
                .h(34.)
                .radius(9.)
                .fill(ink.alpha(0.11))
                .motion(motion::SNAPPY),
        );
    }
    for &(id, ref title) in s.matches().take(3) {
        let icon = el()
            .size(15., 15.)
            .radius(5.)
            .fill(ink.alpha(0.16))
            .center()
            .child(
                text(title.chars().next().unwrap_or('·').to_string())
                    .font(type_::LABEL)
                    .color(ink),
            );
        list = list.child(
            row()
                .key(format!("tab-{id}"))
                .role("button")
                .label(title.clone())
                .h(34.)
                .px(10.)
                .gap(10.)
                .center_y()
                .radius(9.)
                .hover(muted)
                .on_press(move |s: &mut State| s.choice = Some(Action::Select(id)))
                .child(icon)
                .child(
                    text(title.clone())
                        .font(type_::BODY)
                        .grow(1.)
                        .truncate_fade()
                        .color(ink),
                ),
        );
    }
    body.child(list)
}

struct Surface {
    host: LayerHost<State>,
    dispatch: fn(Action),
    log: fn(&str),
}

unsafe extern "C" {
    fn rune_panels(
        view: *mut c_void,
        command: *const c_char,
        init: *const c_void,
        dark: bool,
    ) -> bool;
    fn rune_wake(field: bool);
    fn rune_sync(snapshot: *const c_void);
    fn rune_close_field();
}

pub fn update(snapshot: Snapshot) {
    unsafe { rune_sync((&raw const snapshot).cast()) }
}

pub fn close_field() {
    unsafe { rune_close_field() }
}

#[unsafe(no_mangle)]
extern "C" fn rune_update(surface: &mut Surface, snapshot: &Snapshot) -> bool {
    let rt = surface.host.runtime_mut();
    if &rt.state.data == snapshot {
        return false;
    }
    rt.update(|state, tx| {
        state.data = snapshot.clone();
        tx.animated();
    });
    true
}

struct Init {
    data: Snapshot,
    dispatch: fn(Action),
    log: fn(&str),
}

/// # Safety
/// Caller passes the driven browser's live NSView on the main thread. The panels copy the
/// snapshot synchronously and never retain the pointer to Init.
pub unsafe fn drive(
    view: *mut c_void,
    command: &CStr,
    data: Snapshot,
    dispatch: fn(Action),
    log: fn(&str),
) -> bool {
    let init = Init {
        data,
        dispatch,
        log,
    };
    unsafe {
        rune_panels(
            view,
            command.as_ptr(),
            (&raw const init).cast(),
            init.data.dark,
        )
    }
}

// All FFI calls below come from RuneView on the main thread, with one owned Surface per view.
// The view drops it before releasing the layer. Wake notifications carry no borrowed pointers.
#[unsafe(no_mangle)]
unsafe extern "C" fn rune_create(
    layer: *mut c_void,
    init: &Init,
    field: bool,
    width: f32,
    height: f32,
    scale: f32,
) -> *mut Surface {
    let size = (width, height);
    let state = State {
        field,
        data: init.data.clone(),
        ..Default::default()
    };
    let spec = AppSpec::new("woven", size, State::default, view);
    let wake = Arc::new(move || unsafe { rune_wake(field) });
    let result = unsafe {
        LayerHost::from_core_animation_layer_with_options(
            layer,
            &spec,
            state,
            size,
            scale,
            init.data.dark,
            wake,
            LayerHostOptions::default().transparent(true),
        )
    };
    match result {
        Ok(mut host) => {
            // Build the field tree through the Metal host. Calling Runtime::frame on its own
            // would consume the initial damage before LayerHost could present the drawable.
            if field {
                host.frame();
            }
            Box::into_raw(Box::new(Surface {
                host,
                dispatch: init.dispatch,
                log: init.log,
            }))
        }
        Err(err) => {
            (init.log)(&format!("rune: layer failed {err:?}"));
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rune_drop(surface: *mut Surface) {
    drop(unsafe { Box::from_raw(surface) });
}

#[unsafe(no_mangle)]
extern "C" fn rune_frame(
    surface: &mut Surface,
    cpu: &mut u64,
    y: &mut f32,
    drew: &mut bool,
) -> f64 {
    let frame = surface.host.frame();
    *drew = frame.drew;
    *cpu = frame.cpu_us;
    *y = surface
        .host
        .runtime()
        .presented("selection")
        .map_or(-1., |(r, _)| r[1]);
    if frame.animating {
        0.
    } else {
        frame.wake_after_secs.unwrap_or(-1.)
    }
}

#[unsafe(no_mangle)]
extern "C" fn rune_height(surface: &Surface) -> f32 {
    surface.host.runtime().state.height()
}

#[unsafe(no_mangle)]
extern "C" fn rune_resize(surface: &mut Surface, w: f32, h: f32, scale: f32) {
    surface.host.resize((w, h), scale);
}

#[unsafe(no_mangle)]
extern "C" fn rune_prepare(surface: &mut Surface, find: bool, selected: u64) {
    let rt = surface.host.runtime_mut();
    if rt.state.field {
        rt.ime(Ime::Preedit(String::new(), None, vec![]));
    }
    rt.state.find = find;
    rt.state.query = TextEdit::default();
    rt.state.data.selected = selected;
    rt.invalidate();
    if rt.state.field {
        rt.window_focus(true);
        rt.focus_by_role("textbox", "One Field");
    }
}

#[unsafe(no_mangle)]
extern "C" fn rune_pointer(surface: &mut Surface, down: bool, x: f32, y: f32) {
    let rt = surface.host.runtime_mut();
    if down {
        rt.pointer_down(x, y);
    } else {
        rt.pointer_up(x, y);
    }
}

#[unsafe(no_mangle)]
extern "C" fn rune_pressed(surface: &mut Surface) -> bool {
    let rt = surface.host.runtime_mut();
    if let Some(action) = rt.state.choice.take() {
        (surface.dispatch)(action);
    }
    std::mem::take(&mut rt.state.open)
}

#[unsafe(no_mangle)]
extern "C" fn rune_submit(surface: &Surface) {
    if let Some(action) = surface.host.runtime().state.submit() {
        (surface.dispatch)(action);
    }
}

#[unsafe(no_mangle)]
extern "C" fn rune_key(surface: &mut Surface, code: u16) {
    let key = match code {
        51 => Key::Backspace,
        123 => Key::Left,
        124 => Key::Right,
        _ => return,
    };
    surface.host.runtime_mut().key(KeyEvent {
        key,
        mods: Default::default(),
    });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rune_text(
    surface: &mut Surface,
    value: *const c_char,
    marked: bool,
    start: usize,
    end: usize,
) {
    let text = unsafe { CStr::from_ptr(value) }
        .to_string_lossy()
        .into_owned();
    let ev = if marked {
        Ime::Preedit(text, Some((start, end)), vec![])
    } else {
        Ime::Commit(text)
    };
    surface.host.runtime_mut().ime(ev);
}

#[unsafe(no_mangle)]
extern "C" fn rune_state(surface: &Surface) {
    let rt = surface.host.runtime();
    if !rt.state.field {
        (surface.log)(&format!(
            "rune: highlight {} y {:?}",
            rt.state.data.selected,
            rt.presented("selection").map(|(r, _)| r[1])
        ));
        return;
    }
    (surface.log)(&format!(
        "rune: text {:?} marked {:?}",
        rt.state.query.text,
        rt.focused_preedit().map(|(s, _)| s)
    ));
}

#[unsafe(no_mangle)]
extern "C" fn rune_dismiss(surface: &Surface) {
    (surface.dispatch)(Action::Dismiss);
}

#[unsafe(no_mangle)]
extern "C" fn rune_caret(surface: &Surface, rect: &mut [f32; 4]) {
    *rect = surface
        .host
        .runtime()
        .window_ime_area()
        .unwrap_or([26., 22., 1., 21.]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime(field: bool) -> Runtime<State> {
        let data = Snapshot {
            tabs: vec![(1, "First".into()), (2, "Second".into())],
            selected: 1,
            ..Default::default()
        };
        let state = State {
            field,
            data,
            ..Default::default()
        };
        let size = if field { (458., 178.) } else { (216., 230.) };
        let mut rt = Runtime::new(
            state,
            view,
            size,
            Env {
                system_dark: false,
                scale: 2.,
            },
        );
        rt.frame(0.);
        rt
    }

    #[test]
    fn click_and_external_selection_move_one_row_and_settle() {
        let mut rt = runtime(false);
        let y = |rt: &Runtime<State>| rt.presented("selection").unwrap().0[1];
        let start = y(&rt);
        rt.click("open");
        assert!(rt.state.open);
        rt.click("tab-2");
        assert_eq!(rt.state.choice, Some(Action::Select(2)));
        rt.update(|s, tx| {
            s.data.selected = 2;
            tx.animated();
        });
        for _ in 0..4 {
            rt.frame(1. / 60.);
        }
        let mid = y(&rt);
        for _ in 0..90 {
            rt.frame(1. / 60.);
        }
        assert!(
            start < mid && mid < y(&rt),
            "motion {start} {mid} {}",
            y(&rt)
        );
        assert_eq!(y(&rt) - start, 34.);
        assert!(!rt.frame(1. / 60.));
    }

    #[test]
    fn one_field_selects_opens_and_finds() {
        let mut rt = runtime(true);
        assert_eq!(rt.state.submit(), None);
        rt.focus_by_role("textbox", "One Field");
        rt.ime(Ime::Commit("eco".into()));
        rt.frame(0.);
        assert_eq!(rt.state.submit(), Some(Action::Select(2)));
        rt.click("submit");
        assert_eq!(rt.state.choice, Some(Action::Select(2)));
        rt.state.query = TextEdit::new("example.org");
        assert_eq!(rt.state.submit(), Some(Action::Open("example.org".into())));
        rt.state.find = true;
        assert_eq!(rt.state.submit(), Some(Action::Find("example.org".into())));
    }
}
