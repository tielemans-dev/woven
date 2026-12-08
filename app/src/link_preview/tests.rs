use std::cell::{Cell, RefCell};

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;

#[derive(Default)]
struct Recorder {
    calls: RefCell<Vec<String>>,
    under: Cell<bool>,
    opens_at_once: Cell<bool>,
    shown_at_once: Cell<bool>,
    says_drawn: Cell<bool>,
    plays: Cell<bool>,
    clipped: Cell<Option<(Bounds<Pixels>, f32)>>,
}

impl Recorder {
    fn push(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}

fn describe(frame: Bounds<Pixels>) -> String {
    let (x, y) = (f32::from(frame.origin.x), f32::from(frame.origin.y));
    format!(
        "{x} {y} {} {}",
        f32::from(frame.size.width),
        f32::from(frame.size.height)
    )
}

impl Host for Recorder {
    fn place(&self, tab: u64, page: Bounds<Pixels>, radius: f32) {
        self.push(format!("place {tab} {} r{radius}", describe(page)));
    }
    fn show(&self, window: u64) {
        self.push(format!("show {window}"));
    }
    fn drew(&self, page: Bounds<Pixels>, radius: f32, _: f32) {
        self.clipped.set(Some((page, radius)));
        if self.under.get() {
            self.push(format!("hole {}", describe(page)));
        }
    }
    fn page_under(&self) -> bool {
        self.under.get()
    }
    fn open_waits(&self) -> bool {
        !self.opens_at_once.get()
    }
    fn shown_at_once(&self) -> bool {
        self.shown_at_once.get()
    }
    fn when_drawn(&self, tab: u64) -> bool {
        if self.says_drawn.get() {
            self.push(format!("when drawn {tab}"));
        }
        self.says_drawn.get()
    }
    fn release(&self) {
        self.push("release".into());
    }
    fn hide(&self) {
        self.push("hide".into());
    }
    fn close(&self, tab: u64) {
        self.push(format!("close {tab}"));
    }
    fn keep(&self, window: u64, tab: u64, archived: Option<u64>) {
        let archived =
            archived.map_or(String::new(), |archived| format!(" of archived {archived}"));
        self.push(format!("keep {window} {tab}{archived}"));
    }
    fn step(&self, tab: u64, step: Step) {
        self.push(format!("{step:?} {tab}"));
    }
    fn kept(&self, window: u64, archived: Option<u64>, _: &mut App) {
        if let Some(archived) = archived {
            self.push(format!("kept archived {archived} in {window}"));
        }
    }
    fn closed(&self, window: u64, closed: Closed, undone: bool, _: &mut App) {
        let (x, y) = (f32::from(closed.link.x), f32::from(closed.link.y));
        let undone = if undone { " undone" } else { "" };
        self.push(format!(
            "closed {window} over {} {} {x} {y}{undone}",
            closed.over, closed.url
        ));
    }
    fn plays_in_tab(&self) -> bool {
        self.plays.get()
    }
    fn note(&self, window: u64, note: Option<SharedString>, _: &mut App) {
        self.push(format!("note {window} {note:?}"));
    }
    fn tooltip(&self, tip: Option<(Tip, Anchor)>, _: &mut App) {
        match tip {
            Some((tip, anchor)) => self.push(format!(
                "tooltip {} {} under {} {}",
                tip.text,
                tip.keys.concat(),
                anchor.x,
                anchor.bottom
            )),
            None => self.push("tooltip none".into()),
        }
    }
}

const WINDOW: u64 = 1;
const TAB: u64 = 7;
const OVER: u64 = 3;
const CLOSED: &str = "closed 1 over 3 https://www.example.org/a 400 200";

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

fn page() -> Bounds<Pixels> {
    bounds(240., 10., 550., 580.)
}

const PLACED: &str = "place 7 296 106 438 428 r16";
const DIM_SPOT: (f32, f32) = (100., 300.);
const SITE: (f32, f32) = (305., 81.);
const KEEP_BUTTON: (f32, f32) = (679., 81.);
const CLOSE_BUTTON: (f32, f32) = (719., 81.);

struct Shown {
    cx: VisualTestContext,
    host: Rc<Recorder>,
}

impl Shown {
    fn new(cx: &mut TestAppContext) -> Self {
        let mut shown = Self::on(Recorder::default(), cx);
        assert_eq!(shown.calls(), [PLACED, "show 1"]);
        shown
    }

    fn on(host: Recorder, cx: &mut TestAppContext) -> Self {
        let host = Rc::new(host);
        let window = cx.update(|cx| open(host.clone(), cx));
        let window = window.expect("no window for the link preview");
        let cx = VisualTestContext::from_window(window.into(), cx);
        cx.simulate_resize(size(px(800.), px(600.)));
        let mut shown = Shown { cx, host };
        shown.show(TAB);
        shown
    }

    fn show(&mut self, tab: u64) {
        self.show_of(tab, None);
    }

    fn show_of(&mut self, tab: u64, archived: Option<u64>) {
        let link = point(px(400.), px(200.));
        let url = "https://www.example.org/a".into();
        self.cx
            .cx
            .update(|cx| show(WINDOW, tab, OVER, url, (page(), 6.), link, archived, cx));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn hover(&mut self, (x, y): (f32, f32)) {
        self.cx
            .simulate_mouse_move(point(px(x), px(y)), None, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn click(&mut self, (x, y): (f32, f32)) {
        self.cx
            .simulate_click(point(px(x), px(y)), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn drawn(&mut self) -> Vec<String> {
        self.cx.run_until_parked();
        self.host.calls.take()
    }

    fn calls(&mut self) -> Vec<String> {
        self.cx
            .executor()
            .advance_clock(Duration::from_secs_f32(LARGE));
        self.cx.run_until_parked();
        self.host.calls.take()
    }
}

#[test]
fn the_card_sits_over_the_page_and_grows_into_it() {
    assert_eq!(card(page()), bounds(295., 105., 440., 430.));
    assert_eq!(
        card(bounds(0., 0., 200., 150.)),
        bounds(24., 64., 152., 62.)
    );
    assert_eq!(
        card(bounds(0., 0., 3000., 2000.)),
        bounds(120., 160., 2760., 1720.)
    );
    assert_eq!(page_in(card(page())), bounds(296., 106., 438., 428.));
    assert_eq!(controls_over(card(page())), bounds(295., 65., 440., 32.));
    assert_eq!(card_around(page_in(card(page()))), card(page()));
    let link = point(px(400.), px(200.));
    let rest = Pose {
        scale: 1.,
        kept: 0.,
        page: 1.,
        card: 1.,
        dim: 1.,
    };
    assert_eq!(frames(rest, page(), link).2, page_in(card(page())));
    let kept = rest.keeping(LARGE);
    assert_eq!(kept.card, 0.);
    let (card_frame, _, shown) = frames(kept, page(), link);
    assert_eq!(shown, page());
    assert_eq!(card_frame, card_around(page()));
}

#[test]
fn it_grows_from_the_link() {
    let start = Pose::arriving(0.);
    assert_eq!((start.scale, start.page, start.dim), (FROM_SCALE, 0., 0.));
    let (_, about, shown) = frames(start, page(), point(px(400.), px(200.)));
    assert_eq!(about, point(px(400.), px(200.)));
    assert_eq!(shown, bounds(348., 153., 219., 214.));
    let (_, about, _) = frames(start, page(), point(px(100.), px(20.)));
    assert_eq!(about, point(px(295.), px(105.)));
    let open = Pose::arriving(LARGE);
    assert_eq!((open.scale, open.page, open.dim), (1., 1., 1.));
    let closed = open.closing(LARGE);
    assert_eq!(
        (closed.scale, closed.page, closed.dim),
        (FROM_SCALE, 0., 0.)
    );
}

#[test]
fn it_closes_the_way_it_opens_as_a_large_surface() {
    let open = Pose::arriving(LARGE);
    assert!(
        Pose::arriving(LARGE * 0.9).scale < 1.,
        "open before its time"
    );
    for t in [0.03, 0.1, 0.1375, 0.2, 0.25] {
        let (closing, opening) = (open.closing(t).scale, Pose::arriving(LARGE - t).scale);
        assert!(
            (closing - opening).abs() < 0.005,
            "{t} s in, closing at {closing} where opening is at {opening}"
        );
    }
    assert!(
        open.closing(LARGE * 0.9).scale > FROM_SCALE,
        "gone before its time"
    );
}

#[gpui::test]
fn under_reduce_motion_it_fades_in_at_its_size(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    let drawn = |shown: &mut Shown| {
        shown.cx.cx.update(|cx| {
            update(cx, |preview, _, cx| {
                let preview = preview.preview.as_mut().expect("no preview");
                let seconds = crate::motion::LARGE_OPAQUE / 2.;
                preview.shown = Some(Instant::now() - Duration::from_secs_f32(seconds));
                let pose = preview.drawn(cx);
                (pose.scale, pose.page)
            })
            .expect("no window")
        })
    };
    let (scale, page) = drawn(&mut shown);
    assert!(scale < 1. && page > 0.3 && page < 0.7, "{scale} {page}");
    shown.cx.cx.update(|cx| cx.set_reduce_motion(true));
    let (scale, page) = drawn(&mut shown);
    assert!(scale == 1. && page > 0.3 && page < 0.7, "{scale} {page}");
}

#[test]
fn its_keys() {
    assert_eq!(key_action("escape", true), None);
    assert_eq!(key_action("escape", false), Some(KeyAction::Close));
    assert_eq!(key_action("cmd-enter", false), Some(KeyAction::Keep));
    assert_eq!(key_action("shift-cmd-c", false), Some(KeyAction::CopyUrl));
    assert_eq!(key_action("cmd-w", true), Some(KeyAction::Close));
    assert_eq!(key_action("cmd-l", false), None);
    assert_eq!(key_action("cmd-t", true), None);
}

#[test]
fn its_page_keys_follow_the_users_keys() {
    let mut keys = UserKeys::default();
    let step = |keys: &UserKeys, keystroke| page_key_action(keys, keystroke, false);
    assert_eq!(step(&keys, "cmd-["), Some(KeyAction::Step(Step::Back)));
    assert_eq!(step(&keys, "cmd-left"), Some(KeyAction::Step(Step::Back)));
    assert_eq!(step(&keys, "cmd-]"), Some(KeyAction::Step(Step::Forward)));
    assert_eq!(step(&keys, "cmd-r"), Some(KeyAction::Step(Step::Reload)));
    assert_eq!(step(&keys, "cmd-enter"), Some(KeyAction::Keep));
    assert_eq!(page_key_action(&keys, "cmd-[", true), None);
    assert_eq!(step(&keys, "cmd-t"), None);
    keys.set(Command::Back, vec!["ctrl-cmd-j".into()]).unwrap();
    assert_eq!(step(&keys, "cmd-["), None);
    assert_eq!(step(&keys, "ctrl-cmd-j"), Some(KeyAction::Step(Step::Back)));
}

#[gpui::test]
fn its_page_steps_back_forward_and_reloads(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    let route = |shown: &mut Shown, tab, keystroke: &str| {
        shown
            .cx
            .cx
            .update(|cx| key(WINDOW, tab, keystroke, false, cx))
    };
    assert_eq!(route(&mut shown, TAB, "cmd-["), Some(Key::Taken));
    assert_eq!(route(&mut shown, TAB, "cmd-]"), Some(Key::Taken));
    assert_eq!(route(&mut shown, OVER, "cmd-r"), Some(Key::Taken));
    assert_eq!(shown.calls(), ["Back 7", "Forward 7", "Reload 7"]);
    let cmd = if crate::shell::OFF_THE_MAC {
        "ctrl"
    } else {
        "cmd"
    };
    shown.keys(&format!("{cmd}-["));
    shown.keys(&format!("{cmd}-]"));
    shown.keys(&format!("{cmd}-r"));
    assert_eq!(shown.calls(), ["Back 7", "Forward 7", "Reload 7"]);
    shown.keys("escape");
    assert_eq!(route(&mut shown, TAB, "cmd-r"), Some(Key::Page));
    assert!(!shown.calls().iter().any(|call| call.starts_with("Reload")));
}

#[test]
fn it_shows_the_site() {
    assert_eq!(site_of("https://www.example.org/a?b#c"), "example.org");
    assert_eq!(
        site_of("http://user@news.example.com:8080/"),
        "news.example.com"
    );
    assert_eq!(site_of("https://example.org"), "example.org");
    assert_eq!(site_of("http://localhost:50821/b.html"), "localhost");
    assert_eq!(site_of("http://[::1]:8080/"), "[::1]");
}

#[gpui::test]
fn a_page_under_the_window_waits_for_the_card(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    let mut shown = Shown::on(host, cx);
    let calls = shown.calls();
    assert_eq!(calls[..2], [OUT_OF_SIGHT, "show 1"]);
    assert!(calls[2..].iter().all(|call| call == NO_HOLE), "{calls:?}");
    rest(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE]);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [PLACED, NO_HOLE]);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE]);
    there(&mut shown, AT_REST);
    assert_eq!(shown.drawn(), [HOLE]);
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(
        shown.drawn(),
        [HOLE, HOLE, NO_HOLE, NO_HOLE, OUT_OF_SIGHT, "release"]
    );
    advance(&mut shown, LARGE / 2.);
    assert_eq!(pose_of(&mut shown).scale, 1.);
    there(&mut shown, LEFT);
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn the_wait_for_a_page_under_the_window_runs_out(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE]);
    advance(&mut shown, 0.149);
    assert_eq!(shown.drawn(), Vec::<String>::new());
    advance(&mut shown, 0.001);
    assert_eq!(shown.drawn(), [HOLE]);
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    shown.drawn();
    advance(&mut shown, 0.149);
    assert_eq!(pose_of(&mut shown).scale, 1.);
    advance(&mut shown, 0.001);
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn the_wait_ends_as_the_core_says(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert!(waiting(&mut shown));
    there(&mut shown, OUT_OF_SIGHT_AT);
    assert!(waiting(&mut shown));
    there(&mut shown, AT_REST);
    assert!(!waiting(&mut shown));
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    assert!(waiting(&mut shown));
    shown.cx.cx.update(|cx| tab_closed(TAB, cx));
    assert!(shown.cx.cx.update(|cx| tab(cx)).is_none());
}

#[gpui::test]
fn where_the_open_never_showed_through_it_doesnt_wait(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    host.opens_at_once.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE, HOLE]);
    assert!(!waiting(&mut shown));
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(
        shown.drawn(),
        [HOLE, HOLE, NO_HOLE, NO_HOLE, OUT_OF_SIGHT, "release"]
    );
    advance(&mut shown, LARGE / 2.);
    assert_eq!(pose_of(&mut shown).scale, 1.);
    there(&mut shown, LEFT);
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn where_the_core_never_says_the_close_holds_without_waiting(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    host.opens_at_once.set(true);
    host.shown_at_once.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE, HOLE]);
    assert!(!waiting(&mut shown));
    shown.keys("escape");
    advance(&mut shown, LARGE * 0.7);
    assert_eq!(pose_of(&mut shown).scale, 1.);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(
        shown.drawn(),
        [HOLE, HOLE, NO_HOLE, NO_HOLE, OUT_OF_SIGHT, "release"]
    );
    assert!(!waiting(&mut shown));
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn the_page_leaves_once_the_frame_covering_it_is_on_screen(cx: &mut TestAppContext) {
    let mut shown = covered_at_rest(cx);
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    let drawn = shown.drawn();
    assert!(drawn.iter().all(|call| call != OUT_OF_SIGHT), "{drawn:?}");
    let asked = drawn.iter().filter(|call| *call == "when drawn 7").count();
    assert_eq!(
        asked, 1,
        "asked for a frame other than the one closing the hole: {drawn:?}"
    );
    shown.cx.cx.update(|cx| cover_shown(TAB, cx));
    let drawn = shown.drawn();
    assert_eq!(
        drawn[drawn.len() - 2..],
        [OUT_OF_SIGHT, "release"],
        "{drawn:?}"
    );
    there(&mut shown, LEFT);
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn the_wait_for_the_frame_covering_the_page_runs_out(cx: &mut TestAppContext) {
    let mut shown = covered_at_rest(cx);
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    shown.drawn();
    advance(&mut shown, 0.149);
    let drawn = shown.drawn();
    assert!(drawn.iter().all(|call| call != OUT_OF_SIGHT), "{drawn:?}");
    advance(&mut shown, 0.001);
    let drawn = shown.drawn();
    assert_eq!(
        drawn[drawn.len() - 2..],
        [OUT_OF_SIGHT, "release"],
        "{drawn:?}"
    );
}

fn covered_at_rest(cx: &mut TestAppContext) -> Shown {
    let host = Recorder::default();
    host.under.set(true);
    host.says_drawn.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    there(&mut shown, AT_REST);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE, HOLE]);
    shown
}

#[gpui::test]
fn a_close_before_the_hole_opens_holds_until_the_page_has_left(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE]);
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(
        shown.drawn(),
        [NO_HOLE, NO_HOLE, NO_HOLE, OUT_OF_SIGHT, "release", NO_HOLE]
    );
    advance(&mut shown, LARGE / 2.);
    assert_eq!(pose_of(&mut shown).scale, 1.);
    there(&mut shown, LEFT);
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn where_the_host_says_a_close_before_the_hole_opens_waits_for_the_plate(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    host.says_drawn.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE]);
    shown.keys("escape");
    frame(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    let drawn = shown.drawn();
    assert!(drawn.iter().all(|call| call != OUT_OF_SIGHT), "{drawn:?}");
    assert_eq!(
        drawn.iter().filter(|call| *call == "when drawn 7").count(),
        1,
        "{drawn:?}"
    );
    assert_eq!(pose_of(&mut shown).scale, 1.);
    shown.cx.cx.update(|cx| cover_shown(TAB, cx));
    let drawn = shown.drawn();
    assert_eq!(
        drawn[drawn.len() - 2..],
        [OUT_OF_SIGHT, "release"],
        "{drawn:?}"
    );
    there(&mut shown, LEFT);
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn where_the_core_never_says_a_close_before_the_hole_opens_holds(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    host.opens_at_once.set(true);
    host.shown_at_once.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE]);
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, cx| {
            preview.close(dismissal::Close::new(Why::Escape, By::Keyboard), cx)
        })
        .expect("no window")
    });
    advance(&mut shown, LARGE * 0.7);
    assert_eq!(pose_of(&mut shown).scale, 1.);
    frame(&mut shown);
    frame(&mut shown);
    assert_eq!(
        shown.drawn(),
        [NO_HOLE, NO_HOLE, OUT_OF_SIGHT, "release", NO_HOLE]
    );
    let calls = shown.calls();
    assert_eq!(calls[calls.len() - 3..], ["hide", "close 7", CLOSED]);
}

#[gpui::test]
fn under_reduce_motion_a_page_under_the_window_waits_for_the_card(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let host = Recorder::default();
    host.under.set(true);
    let mut shown = Shown::on(host, cx);
    assert_eq!(shown.calls()[..2], [OUT_OF_SIGHT, "show 1"]);
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    there(&mut shown, AT_REST);
    assert_eq!(shown.drawn(), [NO_HOLE, PLACED, NO_HOLE, HOLE]);
}

const AT_REST: (f32, f32) = (296., 106.);
const OUT_OF_SIGHT_AT: (f32, f32) = (-1438., 106.);
const LEFT: (f32, f32) = OUT_OF_SIGHT_AT;

fn there(shown: &mut Shown, (x, y): (f32, f32)) {
    shown
        .cx
        .cx
        .update(|cx| page_shown(TAB, bounds(x, y, 438., 428.), cx));
    shown.cx.run_until_parked();
}

fn advance(shown: &mut Shown, seconds: f32) {
    shown
        .cx
        .executor()
        .advance_clock(Duration::from_secs_f32(seconds));
    shown.cx.run_until_parked();
}

fn pose_of(shown: &mut Shown) -> Pose {
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, cx| {
            preview.preview.as_ref().expect("no preview").drawn(cx)
        })
        .expect("no window")
    })
}

fn waiting(shown: &mut Shown) -> bool {
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, _| {
            preview
                .preview
                .as_ref()
                .is_some_and(|shown| shown._wait.is_some())
        })
        .unwrap_or(false)
    })
}

const OUT_OF_SIGHT: &str = "place 7 -1438 106 438 428 r16";
const NO_HOLE: &str = "hole 400 200 0 0";
const HOLE: &str = "hole 296 106 438 428";

fn rest(shown: &mut Shown) {
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, _| {
            let shown = preview.preview.as_mut().expect("no preview");
            shown.shown = Some(Instant::now() - Duration::from_secs_f32(LARGE));
        })
    });
}

fn frame(shown: &mut Shown) {
    shown.cx.update(|window, _| window.refresh());
    shown.cx.run_until_parked();
}

fn dim_hole(shown: &mut Shown) -> (Bounds<Pixels>, f32) {
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, _| {
            preview.preview.as_ref().expect("no preview").hole
        })
        .expect("no window")
    })
}

#[gpui::test]
fn the_dims_hole_is_the_pages_shape(cx: &mut TestAppContext) {
    let host = Recorder::default();
    host.under.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    rest(&mut shown);
    frame(&mut shown);
    frame(&mut shown);
    there(&mut shown, AT_REST);
    assert_eq!(shown.drawn().last().map(String::as_str), Some(HOLE));
    let at_rest = dim_hole(&mut shown);
    assert_eq!(at_rest, (bounds(296., 106., 438., 428.), RADIUS));
    assert_eq!(shown.host.clipped.get(), Some(at_rest));
    shown.keys("cmd-enter");
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, _| {
            let leaving = preview
                .preview
                .as_mut()
                .and_then(|shown| shown.leaving.as_mut());
            let (since, ..) = leaving.expect("⌘↩ didn't keep it");
            *since = Instant::now() - Duration::from_secs_f32(LARGE / 2.);
        })
    });
    frame(&mut shown);
    let growing = dim_hole(&mut shown);
    assert!(growing.1 < RADIUS && growing.1 > 6., "{growing:?}");
    assert_eq!(shown.host.clipped.get(), Some(growing));
}

#[gpui::test]
fn escape_closes_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.keys("escape");
    assert_eq!(shown.calls(), ["release", "hide", "close 7", CLOSED]);
}

#[gpui::test]
fn an_archived_tabs_preview_closes_leaving_it_and_keeps_restoring_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.show_of(8, Some(5));
    shown.calls();
    shown.keys("cmd-w");
    assert_eq!(shown.calls(), ["release", "hide", "close 8"]);
    shown.show_of(9, Some(5));
    shown.keys("escape");
    let calls = shown.calls();
    assert_eq!(&calls[calls.len() - 3..], ["release", "hide", "close 9"]);
    shown.show_of(10, Some(5));
    shown.keys("cmd-enter");
    let calls = shown.calls();
    assert_eq!(
        &calls[calls.len() - 4..],
        [
            "release",
            "keep 1 10 of archived 5",
            "hide",
            "kept archived 5 in 1"
        ]
    );
}

#[gpui::test]
fn cmd_enter_keeps_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.keys("cmd-enter");
    assert_eq!(shown.calls(), ["release", "keep 1 7", "hide"]);
}

#[gpui::test]
fn its_buttons_keep_and_close_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.click(KEEP_BUTTON);
    assert_eq!(shown.calls(), ["release", "keep 1 7", "hide"]);
    shown.show(TAB);
    shown.calls();
    shown.click(CLOSE_BUTTON);
    assert_eq!(
        shown.calls(),
        ["tooltip none", "release", "hide", "close 7", CLOSED]
    );
}

#[gpui::test]
fn its_buttons_name_themselves_and_their_keys(cx: &mut TestAppContext) {
    let keys = |keystroke| crate::shell::keystroke_keys(keystroke).concat();
    let keep = format!("tooltip Open as Tab {} under 679 97", keys("cmd-enter"));
    let close = format!("tooltip Close {} under 719 97", keys("escape"));
    if !crate::shell::OFF_THE_MAC {
        assert_eq!(keep, "tooltip Open as Tab ⌘↩ under 679 97");
        assert_eq!(close, "tooltip Close ⎋ under 719 97");
    }
    let mut shown = Shown::new(cx);
    shown.hover(KEEP_BUTTON);
    assert_eq!(shown.calls(), [keep.clone()]);
    shown.hover(CLOSE_BUTTON);
    assert_eq!(shown.calls(), [close.clone()]);
    shown.hover(SITE);
    assert_eq!(shown.calls(), ["tooltip none"]);
    shown.hover(DIM_SPOT);
    assert_eq!(shown.calls(), Vec::<String>::new());
    shown.hover(KEEP_BUTTON);
    shown.click(KEEP_BUTTON);
    assert_eq!(
        shown.calls(),
        [keep.as_str(), "tooltip none", "release", "keep 1 7", "hide"]
    );
    shown.show(TAB);
    shown.calls();
    shown.hover(CLOSE_BUTTON);
    shown.keys("escape");
    assert_eq!(
        shown.calls(),
        [
            close.as_str(),
            "tooltip none",
            "release",
            "hide",
            "close 7",
            CLOSED
        ]
    );
}

#[gpui::test]
fn a_click_outside_closes_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.click((400., 300.));
    shown.click(SITE);
    assert_eq!(shown.calls(), Vec::<String>::new());
    shown.click(DIM_SPOT);
    assert_eq!(shown.calls(), ["release", "hide", "close 7", CLOSED]);
}

#[gpui::test]
fn its_pages_keys_stay_in_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    let route = |window, tab, keystroke: &str, reserved| {
        shown
            .cx
            .cx
            .update(|cx| key(window, tab, keystroke, reserved, cx))
    };
    assert_eq!(route(WINDOW + 1, 4, "escape", false), None);
    assert_eq!(
        route(WINDOW, 3, "cmd-l", false),
        Some(Key::Run(Command::EditUrl))
    );
    assert_eq!(route(WINDOW, 3, "escape", true), Some(Key::Page));
    assert_eq!(route(WINDOW, 3, "escape", false), Some(Key::Taken));
    assert_eq!(route(WINDOW, 3, "escape", false), None);
    assert_eq!(route(0, TAB, "cmd-enter", false), Some(Key::Page));
    assert_eq!(shown.calls(), ["release", "hide", "close 7", CLOSED]);
    assert_eq!(shown.cx.cx.update(|cx| tab(cx)), None);
    shown.show(TAB);
    shown.calls();
    assert_eq!(
        shown.cx.cx.update(|cx| key(0, TAB, "cmd-w", true, cx)),
        Some(Key::Taken)
    );
    assert_eq!(shown.calls(), ["release", "hide", "close 7", CLOSED]);
}

fn keys_with_ilo_first(commands: &[Command]) -> UserKeys {
    let mut keys = UserKeys::default();
    for &command in commands {
        keys.set_prefers_ilo(command, true);
    }
    keys
}

#[test]
fn a_reserved_key_from_peek_is_the_menus_never_the_pages() {
    let keys = UserKeys::default();
    let route = |keystroke| route(&keys, keystroke, true);
    assert_eq!(route("cmd-t"), Some(Route::Run(Command::NewTab)));
    assert_eq!(route("cmd-q"), Some(Route::Run(Command::Quit)));
    assert_eq!(route("cmd-n"), Some(Route::Run(Command::NewWindow)));
    assert_eq!(route("shift-cmd-w"), Some(Route::Run(Command::CloseWindow)));
    assert_eq!(route("cmd-w"), Some(Route::Peek(KeyAction::Close)));
    assert_eq!(route("ctrl-tab"), Some(Route::Run(Command::RecentTab)));
    assert_eq!(route("cmd-l"), None);
    assert_eq!(route("cmd-f"), None);
    assert_eq!(route("a"), None);
}

#[test]
fn a_prefer_woven_key_from_peek_never_reaches_its_page() {
    let keys = keys_with_ilo_first(&[Command::EditUrl, Command::Find, Command::Reload]);
    let route = |keystroke| route(&keys, keystroke, true);
    assert_eq!(route("cmd-l"), Some(Route::Run(Command::EditUrl)));
    assert_eq!(route("cmd-f"), Some(Route::Nothing));
    assert_eq!(
        route("cmd-r"),
        Some(Route::Peek(KeyAction::Step(Step::Reload)))
    );
    assert_eq!(route("cmd-["), None);
}

#[test]
fn a_page_command_from_peek_is_peeks_or_nothing_never_the_tabs() {
    let keys = UserKeys::default();
    let route = |keystroke| route(&keys, keystroke, false).expect(keystroke);
    for (keystroke, step) in [
        ("cmd-[", Step::Back),
        ("cmd-left", Step::Back),
        ("cmd-]", Step::Forward),
        ("cmd-right", Step::Forward),
        ("cmd-r", Step::Reload),
    ] {
        assert_eq!(route(keystroke), Route::Peek(KeyAction::Step(step)));
    }
    assert_eq!(route("shift-cmd-c"), Route::Peek(KeyAction::CopyUrl));
    assert_eq!(route("cmd-enter"), Route::Peek(KeyAction::Keep));
    for keystroke in [
        "cmd-f",
        "cmd-g",
        "shift-cmd-g",
        "cmd-0",
        "cmd-+",
        "cmd--",
        "shift-cmd-r",
        "cmd-.",
        "cmd-d",
        "cmd-p",
        "cmd-z",
        "shift-cmd-z",
        "shift-cmd-s",
        "alt-cmd-u",
        "alt-cmd-i",
        "f12",
        "cmd-j",
        "alt-shift-cmd-c",
        "alt-cmd-v",
        "shift-cmd-k",
        "ctrl-+",
    ] {
        assert_eq!(route(keystroke), Route::Nothing, "{keystroke}");
    }
}

#[test]
fn peek_takes_only_the_commands_it_can_do_to_its_own_page() {
    let mut keys = UserKeys::default();
    keys.set(Command::CloseTab, vec!["ctrl-cmd-j".into()])
        .unwrap();
    assert_eq!(
        route(&keys, "ctrl-cmd-j", true),
        Some(Route::Peek(KeyAction::Close))
    );
    keys.set(Command::CopyUrl, vec!["ctrl-cmd-u".into()])
        .unwrap();
    assert_eq!(
        route(&keys, "ctrl-cmd-u", false),
        Some(Route::Peek(KeyAction::CopyUrl))
    );
}

#[test]
fn peek_hands_the_shell_no_command_for_a_page_or_the_tab() {
    for command in [
        Command::CloseTab,
        Command::Find,
        Command::FindNext,
        Command::FindPrevious,
        Command::JumpToSelection,
        Command::Back,
        Command::Forward,
        Command::Reload,
        Command::ForceReload,
        Command::Stop,
        Command::ActualSize,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::CopyUrl,
        Command::CopyMarkdownLink,
        Command::TogglePin,
        Command::BackToPinnedUrl,
        Command::Clear,
        Command::Undo,
        Command::Redo,
        Command::Print,
        Command::SavePage,
        Command::DevTools,
        Command::AddSplit,
        Command::Share,
    ] {
        assert!(!runs_from_peek(command), "{command:?}");
    }
    for command in [
        Command::NewTab,
        Command::EditUrl,
        Command::SearchTabs,
        Command::Quit,
        Command::NewWindow,
        Command::CloseWindow,
    ] {
        assert!(runs_from_peek(command), "{command:?}");
    }
}

#[gpui::test]
fn reserved_keys_from_its_page_or_card_never_reach_the_page_or_the_tab(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    for tab in [TAB, OVER] {
        for (keystroke, key) in [
            ("cmd-t", Key::Run(Command::NewTab)),
            ("cmd-q", Key::Run(Command::Quit)),
            ("shift-cmd-t", Key::Run(Command::ReopenClosedTab)),
            ("cmd-n", Key::Run(Command::NewWindow)),
        ] {
            let got = shown
                .cx
                .cx
                .update(|cx| super::key(WINDOW, tab, keystroke, true, cx));
            assert_eq!(got, Some(key), "{keystroke} on {tab}");
        }
        let got = shown
            .cx
            .cx
            .update(|cx| super::key(WINDOW, tab, "cmd-l", false, cx));
        assert_eq!(got, Some(Key::Run(Command::EditUrl)), "cmd-l on {tab}");
    }
    assert_eq!(
        shown.calls(),
        Vec::<String>::new(),
        "a command that isn't Peek's moved Peek's page or the tab under it"
    );
}

#[gpui::test]
fn cmd_w_from_peek_closes_peek_alone(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    let got = shown
        .cx
        .cx
        .update(|cx| super::key(WINDOW, OVER, "cmd-w", true, cx));
    assert_eq!(got, Some(Key::Taken));
    assert_eq!(shown.calls(), ["release", "hide", "close 7", CLOSED]);
}

#[gpui::test]
fn escape_closes_peek_only_when_its_page_didnt_keep_it(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    let key = |shown: &mut Shown, reserved| {
        shown
            .cx
            .cx
            .update(|cx| super::key(WINDOW, TAB, "escape", reserved, cx))
    };
    assert_eq!(key(&mut shown, true), Some(Key::Page));
    assert_eq!(shown.calls(), Vec::<String>::new());
    assert_eq!(key(&mut shown, false), Some(Key::Taken));
    assert_eq!(shown.calls(), ["release", "hide", "close 7", CLOSED]);
}

#[gpui::test]
fn a_page_command_from_peek_does_nothing_where_peek_cannot(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    for keystroke in ["cmd-f", "cmd-0", "cmd-+", "cmd--", "cmd-.", "cmd-z"] {
        let got = shown
            .cx
            .cx
            .update(|cx| super::key(WINDOW, OVER, keystroke, false, cx));
        assert_eq!(got, Some(Key::Taken), "{keystroke}");
    }
    assert_eq!(shown.calls(), Vec::<String>::new());
}

#[gpui::test]
fn it_is_kept_over_its_tab(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    assert!(!shown.cx.cx.update(|cx| keep_over(WINDOW, OVER + 1, cx)));
    assert!(!shown.cx.cx.update(|cx| keep_over(WINDOW + 1, OVER, cx)));
    assert!(shown.cx.cx.update(|cx| keep_over(WINDOW, OVER, cx)));
    assert_eq!(shown.calls(), ["release", "keep 1 7", "hide"]);
}

#[gpui::test]
fn redo_closes_it_over_its_tab(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    assert!(!shown.cx.cx.update(|cx| close_over(WINDOW, OVER + 1, cx)));
    assert!(!shown.cx.cx.update(|cx| close_over(WINDOW + 1, OVER, cx)));
    assert!(shown.cx.cx.update(|cx| close_over(WINDOW, OVER, cx)));
    assert_eq!(
        shown.calls(),
        ["release", "hide", "close 7", &format!("{CLOSED} undone")]
    );
}

#[test]
fn meeting_links_are_known_by_site_and_path() {
    for url in [
        "https://meet.google.com/abc-defg-hij",
        "http://meet.google.com:8080/abc-defg-hij?authuser=1",
        "https://us02web.zoom.us/j/123456789?pwd=x",
        "https://zoom.us/my/someone",
        "https://teams.microsoft.com/l/meetup-join/19%3ameeting/0",
        "https://teams.live.com/meet/9876",
        "https://acme.webex.com/meet/someone",
        "https://whereby.com/room",
        "https://meet.jit.si/SomeRoom",
    ] {
        assert!(is_meeting(url), "{url}");
    }
    for url in [
        "https://meet.google.com/",
        "https://zoom.us/pricing",
        "https://teams.microsoft.com/",
        "https://www.webex.com/pricing",
        "https://example.com/meet.google.com/abc",
        "https://notzoom.us/j/1",
        "https://www.google.com/search?q=meet.google.com",
    ] {
        assert!(!is_meeting(url), "{url}");
    }
}

#[gpui::test]
fn a_second_preview_takes_the_firsts_place(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.show(8);
    assert_eq!(
        shown.calls(),
        ["hide", "close 7", "place 8 296 106 438 428 r16", "show 1"]
    );
    assert_eq!(shown.cx.cx.update(|cx| tab(cx)), Some(8));
}

#[gpui::test]
fn its_tab_closing_takes_it_away(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.cx.cx.update(|cx| tab_closed(3, cx));
    shown.cx.cx.update(|cx| tab_closed(TAB, cx));
    assert_eq!(shown.calls(), ["hide"]);
}

#[gpui::test]
fn it_follows_the_window(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown
        .cx
        .cx
        .update(|cx| page_moved(2, (bounds(0., 0., 100., 100.), 6.), cx));
    shown
        .cx
        .cx
        .update(|cx| page_moved(WINDOW, (page(), 6.), cx));
    shown
        .cx
        .cx
        .update(|cx| page_moved(WINDOW, (bounds(240., 10., 750., 580.), 6.), cx));
    assert_eq!(shown.calls(), ["place 7 299 109 632 422 r16"]);
}

#[test]
fn each_close_logs_its_reason_in_the_checks_words() {
    let close = dismissal::Close::new;
    let closes = [
        (close(Why::Escape, By::Keyboard), "escape"),
        (close(Why::CloseCommand, By::Keyboard), "cmd-w"),
        (close(Why::CloseCommand, By::Pointer), "button"),
        (close(Why::CloseCommand, By::Code), "redo"),
        (close(Why::PressOutside, By::Pointer), "click outside"),
        (close(Why::WindowLeft, By::Pointer), "dismissed"),
    ];
    for (close, said) in closes {
        assert_eq!(words(close), said, "{close:?}");
    }
}

fn note_of(shown: &mut Shown) -> Option<SharedString> {
    shown.cx.cx.update(|cx| {
        update(cx, |preview, _, _| {
            preview
                .preview
                .as_ref()
                .and_then(|shown| shown.note.clone())
        })
        .flatten()
    })
}

fn unsupported(shown: &mut Shown, tab: u64, key_system: &str) {
    shown
        .cx
        .cx
        .update(|cx| media_unsupported(tab, key_system, cx));
    shown.cx.run_until_parked();
}

const NOTE: &str =
    "note 1 Some(\"This site's video needs Safari's engine. Open as Tab to play it.\")";

fn on_safari(cx: &mut TestAppContext) -> Shown {
    let host = Recorder::default();
    host.plays.set(true);
    let mut shown = Shown::on(host, cx);
    shown.calls();
    shown
}

#[gpui::test]
fn its_page_needing_safaris_engine_says_so_and_other_tabs_are_ignored(cx: &mut TestAppContext) {
    let mut shown = on_safari(cx);
    unsupported(&mut shown, 99, "com.widevine.alpha");
    assert_eq!(note_of(&mut shown), None);
    assert!(shown.drawn().is_empty());
    unsupported(&mut shown, TAB, "com.widevine.alpha");
    assert_eq!(note_of(&mut shown).as_deref(), Some(VIDEO_NOTE));
    assert_eq!(shown.drawn(), [NOTE]);
    unsupported(&mut shown, TAB, "com.widevine.alpha");
    assert!(shown.drawn().is_empty(), "said again");
}

#[gpui::test]
fn where_a_kept_page_cant_play_it_the_note_isnt_promised(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    unsupported(&mut shown, TAB, "com.widevine.alpha");
    assert_eq!(note_of(&mut shown), None);
}

#[gpui::test]
fn the_note_clears_as_the_page_needs_nothing_or_moves_on(cx: &mut TestAppContext) {
    let mut shown = on_safari(cx);
    unsupported(&mut shown, TAB, "com.widevine.alpha");
    shown.drawn();
    unsupported(&mut shown, TAB, "");
    assert_eq!(note_of(&mut shown), None);
    assert_eq!(shown.drawn(), ["note 1 None"]);
    unsupported(&mut shown, TAB, "com.widevine.alpha");
    shown.drawn();
    shown
        .cx
        .cx
        .update(|cx| set_url(TAB, "https://www.example.org/a#top".into(), cx));
    assert_eq!(
        note_of(&mut shown).as_deref(),
        Some(VIDEO_NOTE),
        "same page"
    );
    shown
        .cx
        .cx
        .update(|cx| set_url(TAB, "https://www.example.org/b".into(), cx));
    assert_eq!(note_of(&mut shown), None);
    assert_eq!(shown.drawn(), ["note 1 None"]);
}

#[gpui::test]
fn the_note_doesnt_outlive_its_preview(cx: &mut TestAppContext) {
    let mut shown = on_safari(cx);
    unsupported(&mut shown, TAB, "com.widevine.alpha");
    shown.keys("escape");
    shown.calls();
    shown.show(TAB);
    assert_eq!(note_of(&mut shown), None);
}
