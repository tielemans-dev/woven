use std::{
    cell::{Cell, RefCell},
    io::Cursor,
};

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::review::{fit, room, scale_of};
use super::*;
use crate::tokens::menu::{OVERLAP, SUBMENU_REST};

const TAB: u64 = 7;

#[test]
fn lasso_uses_only_pixels_inside_the_selected_preview() {
    let mut image = RgbaImage::from_pixel(8, 4, image::Rgba([5, 12, 99, 255]));
    image.put_pixel(3, 0, image::Rgba([120, 30, 1, 255]));
    image.put_pixel(3, 1, image::Rgba([5, 45, 2, 255]));
    let frozen = RenderImage::new(vec![Frame::new(image)]);
    let frame = Bounds::new(point(px(246.), px(43.)), size(px(4.), px(2.)));
    let chosen = Bounds::new(point(px(1.25), px(0.)), size(px(1.), px(1.)));
    let png = crop_selection(&frozen, frame, chosen).unwrap();
    let result = image::load_from_memory(&png).unwrap().into_rgba8();
    assert_eq!(result.dimensions(), (1, 2));
    assert_eq!(result.into_raw(), [1, 30, 120, 255, 2, 45, 5, 255]);
    assert!(crop_selection(&frozen, frame, Bounds::default()).is_none());
}

#[derive(Default)]
struct Recorder(RefCell<Vec<String>>, RefCell<Option<Vec<u8>>>, Cell<bool>);

impl Recorder {
    fn record(&self, call: String) {
        self.0.borrow_mut().push(call);
    }
}

impl Host for Recorder {
    fn show(&self, frame: Bounds<Pixels>) {
        self.record(format!("show {}", describe(frame)));
    }

    fn hide(&self) {
        self.record("hide".into());
    }

    fn camera(&self, camera: bool) {
        self.record(format!("camera {camera}"));
    }

    fn element_at(&self, tab: u64, at: Point<Pixels>) {
        self.record(format!(
            "element at {tab} {} {}",
            f32::from(at.x),
            f32::from(at.y)
        ));
    }

    fn capture(&self, tab: u64, request: u64, full_page: bool, rect: Option<Bounds<Pixels>>) {
        let what = match (full_page, rect) {
            (true, _) => "full page".to_string(),
            (false, Some(rect)) => describe(rect),
            (false, None) => "view".to_string(),
        };
        self.record(format!("capture {tab} {request} {what}"));
    }

    fn end(&self, tab: u64) {
        self.record(format!("end {tab}"));
    }

    fn copy(&self, png: &[u8]) {
        self.1.replace(Some(png.to_vec()));
        self.record(format!("copy {}", png.len()));
    }

    fn save(&self, png: &[u8]) {
        self.record(format!("save {}", png.len()));
    }

    fn save_to_library(&self, png: &[u8]) {
        self.record(format!("save to library {}", png.len()));
    }

    fn share(&self, png: &[u8], share: Share) {
        self.record(format!("share {} {share:?}", png.len()));
    }

    fn desktop_picture(&self) -> Option<Vec<u8>> {
        None
    }

    fn read_boards(&self, tab: u64) {
        self.record(format!("read boards {tab}"));
    }

    fn new_board(&self, tab: u64, id: &str, png: &[u8]) {
        self.record(format!("new board {tab} {id} {}", png.len()));
    }

    fn add_to_board(&self, tab: u64, board: &Board, png: &[u8]) -> bool {
        self.record(format!("add to board {tab} {} {}", board.id, png.len()));
        !self.2.get()
    }

    fn open_board(&self, id: &str) {
        self.record(format!("open board {id}"));
    }
}

struct Toasts;

impl toast::Host for Toasts {
    fn show(&self) {}
    fn hide(&self) {}
    fn take_clicks(&self, _: bool) {}
    fn plate(&self, _: Bounds<Pixels>) {}
}

fn png() -> Vec<u8> {
    let mut png = Vec::new();
    RgbaImage::new(8, 6)
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

struct Mode {
    cx: VisualTestContext,
    window: WindowHandle<Capture>,
    host: Rc<Recorder>,
    library: bool,
}

impl Mode {
    fn new(cx: &mut TestAppContext) -> Self {
        let host = Rc::new(Recorder::default());
        cx.update(|cx| {
            let look = |_: &App| Default::default();
            toast::open(Rc::new(Toasts), look, cx)
        })
        .expect("no window for the toast");
        let window = cx
            .update(|cx| open(host.clone(), cx))
            .expect("no window for Capture");
        let cx = VisualTestContext::from_window(window.into(), cx);
        Mode {
            cx,
            window,
            host,
            library: true,
        }
    }

    fn start(&mut self) {
        self.start_from(None);
    }

    fn start_from(&mut self, press: Option<Point<Pixels>>) {
        let frame = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        let library = self.library;
        self.cx
            .cx
            .update(|cx| start(TAB, frame, 8., library, Look::dark(), press, cx));
        self.cx.run_until_parked();
    }

    fn captured(&mut self, request: u64) {
        self.captured_as(request, png());
    }

    fn captured_as(&mut self, request: u64, png: Vec<u8>) {
        self.cx
            .cx
            .update(|cx| captured(TAB, request, Some(png), cx));
        self.cx.run_until_parked();
    }

    fn click_at(&mut self, (x, y): (f32, f32)) {
        let at = point(px(x), px(y));
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.click(x, y);
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (none, left) = (Modifiers::none(), MouseButton::Left);
        let (from, to) = (point(px(from.0), px(from.1)), point(px(to.0), px(to.1)));
        self.cx.simulate_mouse_move(from, None, none);
        self.cx.simulate_mouse_down(from, left, none);
        self.cx.simulate_mouse_move(to, left, none);
        self.cx.simulate_mouse_up(to, left, none);
        self.cx.run_until_parked();
    }

    fn marks(&mut self) -> (usize, bool) {
        let window = self.window;
        let marks = |capture: &mut Capture| {
            let session = capture.session.as_ref().unwrap();
            (session.marks.len(), session.editing.is_some())
        };
        self.cx
            .cx
            .update(|cx| window.update(cx, |capture, _, _| marks(capture)))
            .unwrap()
    }

    fn shown(cx: &mut TestAppContext) -> Self {
        Mode::shown_with(true, cx)
    }

    fn shown_with(library: bool, cx: &mut TestAppContext) -> Self {
        let mut mode = Mode::new(cx);
        mode.library = library;
        mode.start();
        mode.captured(1);
        let asked = [
            format!("capture {TAB} 1 view"),
            format!("read boards {TAB}"),
        ];
        let shown = "show 0 0 800 600".to_string();
        let calls = match library {
            true => vec![asked[0].clone(), asked[1].clone(), shown],
            false => vec![asked[0].clone(), shown],
        };
        assert_eq!(mode.calls(), calls);
        mode
    }

    fn hover(&mut self, x: f32, y: f32, element: Bounds<Pixels>) {
        let at = point(px(x), px(y));
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.run_until_parked();
        assert_eq!(self.calls(), [format!("element at {TAB} {x} {y}")]);
        self.cx
            .cx
            .update(|cx| element_box(TAB, at, Some(element), cx));
        self.cx.run_until_parked();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.cx
            .simulate_click(point(px(x), px(y)), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn calls(&self) -> Vec<String> {
        self.host.0.take()
    }

    fn look(&mut self, tab: u64, light: bool) {
        let look = Look {
            light,
            ..Look::dark()
        };
        self.cx.cx.update(|cx| set_look(tab, look, cx));
        self.cx.run_until_parked();
    }

    fn drawn(&mut self) -> Option<(&'static str, bool)> {
        let window = self.window;
        let drawn =
            |capture: &mut Capture| capture.session.as_ref().and_then(|session| session.drawn);
        self.cx
            .cx
            .update(|cx| window.update(cx, |capture, _, _| drawn(capture)))
            .unwrap()
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

const ROWS_TOP: f32 = PADDING + ROW + LINE;

fn row(action: Action) -> f32 {
    let mut top = ROWS_TOP;
    for row in ROWS {
        match row {
            Some(row) if *row == action => return top + ROW / 2.,
            Some(_) => top += ROW,
            None => top += LINE,
        }
    }
    panic!("no row for {action:?}");
}

#[gpui::test]
fn escape_leaves_and_shift_cmd_2_comes_back(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.keys("escape");
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
    mode.keys("escape");
    assert!(mode.calls().is_empty());
    mode.start();
    let started = [
        format!("capture {TAB} 2 view"),
        format!("read boards {TAB}"),
    ];
    assert_eq!(mode.calls(), started);
}

#[gpui::test]
fn the_second_shift_cmd_2_leaves(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.start();
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
    mode.start();
    mode.start();
    mode.captured(2);
    let left = ["hide".to_string(), format!("end {TAB}")];
    assert_eq!(
        mode.calls(),
        [
            &[
                format!("capture {TAB} 2 view"),
                format!("read boards {TAB}")
            ],
            &left[..]
        ]
        .concat()
    );
}

#[gpui::test]
fn a_click_takes_the_element_under_the_pointer(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Copy));
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
    mode.captured(2);
    let len = png().len();
    assert_eq!(
        mode.calls(),
        [
            "hide".to_string(),
            format!("end {TAB}"),
            format!("copy {len}")
        ]
    );
}

#[gpui::test]
fn a_drag_takes_the_rectangle_dragged(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    let (left, button) = (Modifiers::none(), MouseButton::Left);
    mode.cx
        .simulate_mouse_down(point(px(100.), px(100.)), button, left);
    mode.cx
        .simulate_mouse_move(point(px(102.), px(101.)), button, left);
    mode.cx
        .simulate_mouse_move(point(px(300.), px(250.)), button, left);
    mode.cx
        .simulate_mouse_up(point(px(300.), px(250.)), button, left);
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(100. - RING + MENU_LEFT, 100. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Save));
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 100 100 200 150")]);
    mode.captured(2);
    let len = png().len();
    assert_eq!(
        mode.calls(),
        [
            "hide".to_string(),
            format!("end {TAB}"),
            format!("save {len}")
        ]
    );
}

#[gpui::test]
fn a_shift_cmd_drag_on_the_page_takes_the_rectangle_dragged(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    mode.start_from(Some(point(px(100.), px(100.))));
    mode.cx
        .cx
        .update(|cx| page_dragged(TAB, point(px(200.), px(150.)), cx));
    mode.captured(1);
    let shown = [
        format!("capture {TAB} 1 view"),
        format!("read boards {TAB}"),
        "show 0 0 800 600".into(),
    ];
    assert_eq!(mode.calls(), shown);
    mode.start_from(Some(point(px(10.), px(10.))));
    mode.cx
        .cx
        .update(|cx| page_dragged(TAB, point(px(300.), px(250.)), cx));
    mode.cx.cx.update(|cx| page_released(TAB, cx));
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(100. - RING + MENU_LEFT, 100. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Copy));
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 100 100 200 150")]);
}

#[gpui::test]
fn a_press_that_barely_moves_is_a_click(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    let (left, button) = (Modifiers::none(), MouseButton::Left);
    mode.cx
        .simulate_mouse_down(point(px(100.), px(100.)), button, left);
    mode.cx
        .simulate_mouse_move(point(px(102.), px(101.)), button, left);
    mode.cx
        .simulate_mouse_up(point(px(102.), px(101.)), button, left);
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Copy));
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
}

#[gpui::test]
fn retake_chooses_again(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Retake));
    assert_eq!(mode.calls(), ["camera true"]);
    mode.hover(400., 300., rect(380., 280., 100., 50.));
    mode.click(400., 300.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(380. - RING + MENU_LEFT, 280. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Copy));
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 380 280 100 50")]);
}

#[gpui::test]
fn a_click_away_from_the_menu_leaves(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    mode.click(700., 500.);
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
}

#[gpui::test]
fn a_click_over_nothing_chooses_nothing(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.click(100., 100.);
    assert!(mode.calls().is_empty());
    mode.keys("escape");
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
}

#[gpui::test]
fn send_to_copies_where_the_system_has_no_share_menu(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + PADDING + ROW / 2.);
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
    mode.captured(2);
    let calls = mode.calls();
    assert_eq!(calls[..2], ["hide".to_string(), format!("end {TAB}")]);
    let len = png().len();
    match SHARES {
        true => assert!(calls[2].starts_with(&format!("share {len} Menu("))),
        false => assert_eq!(calls[2], format!("copy {len}")),
    }
}

#[gpui::test]
fn save_to_library_is_the_first_row_but_in_a_private_window(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    let first = ROWS_TOP + ROW / 2.;
    assert_eq!(row(Action::SaveToLibrary), first);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + first);
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
    mode.captured(2);
    let len = png().len();
    let saved = [
        "hide".to_string(),
        format!("end {TAB}"),
        format!("save to library {len}"),
    ];
    assert_eq!(mode.calls(), saved);

    let mut private = Mode::shown_with(false, cx);
    private.hover(100., 100., rect(50., 60., 200., 80.));
    private.click(100., 100.);
    assert_eq!(private.calls(), ["camera false"]);
    private.click(menu.x + MENU_WIDTH / 2., menu.y + first);
    private.captured(2);
    let copied = [
        "hide".to_string(),
        format!("end {TAB}"),
        format!("copy {len}"),
    ];
    assert_eq!(private.calls()[1..], copied);
}

#[gpui::test]
fn the_row_under_the_pointer_is_lit_and_none_off_the_menu(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    let window = mode.window;
    let mut lit_at = |y: f32| {
        let at = point(px(menu.x + MENU_WIDTH / 2.), px(y));
        mode.cx.simulate_mouse_move(at, None, Modifiers::none());
        mode.cx.run_until_parked();
        let lit = |capture: &mut Capture| capture.session.as_ref().and_then(|s| s.lit);
        mode.cx
            .cx
            .update(|cx| window.update(cx, |capture, _, _| lit(capture)))
            .unwrap()
    };
    assert_eq!(
        lit_at(menu.y + row(Action::SaveToLibrary)),
        Some(Action::SaveToLibrary)
    );
    assert_eq!(lit_at(menu.y + row(Action::Copy)), Some(Action::Copy));
    assert_eq!(lit_at(menu.y + PADDING + ROW / 2.), Some(Action::SendTo));
    assert_eq!(lit_at(menu.y + row(Action::Retake)), Some(Action::Retake));
    assert_eq!(lit_at(590.), None);
}

#[gpui::test]
fn it_takes_the_windows_look_as_it_changes(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    assert_eq!(mode.drawn(), Some(("pill", false)));
    mode.look(TAB + 1, true);
    assert_eq!(mode.drawn(), Some(("pill", false)));
    mode.look(TAB, true);
    assert_eq!(mode.drawn(), Some(("pill", true)));
    mode.hover(100., 100., rect(50., 60., 200., 80.));
    mode.click(100., 100.);
    assert_eq!(mode.drawn(), Some(("menu", true)));
    mode.look(TAB, false);
    assert_eq!(mode.drawn(), Some(("menu", false)));
}

#[gpui::test]
fn portrait_mode_copies_the_page_on_its_background(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    let frame = rect(0., 0., 4., 3.);
    let background = portrait::Background::White;
    mode.cx
        .cx
        .update(|cx| portrait(TAB, frame, 1., background, cx));
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), [format!("capture {TAB} 1 view")]);
    mode.captured(1);
    let calls = mode.calls();
    assert_eq!(calls[0], format!("end {TAB}"));
    let copied: usize = (calls[1].strip_prefix("copy "))
        .and_then(|size| size.parse().ok())
        .expect("Portrait Mode copied nothing");
    assert!(
        copied > png().len(),
        "the copy isn't the portrait: {calls:?}"
    );
}

fn part(chosen: Bounds<Pixels>, part: Part) -> (f32, f32) {
    let index = Part::all().position(|each| each == part).unwrap() as f32;
    let x = f32::from(chosen.left()) - RING + PADDING + index * (BUTTON + BAR_GAP) + BUTTON / 2.;
    let y = f32::from(chosen.bottom()) + RING + MARGIN + PADDING + BUTTON / 2.;
    (x, y)
}

fn white() -> Vec<u8> {
    let mut png = Vec::new();
    RgbaImage::from_pixel(200, 80, image::Rgba([255; 4]))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

#[gpui::test]
fn edit_draws_on_the_picture_copy_takes(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    let chosen = rect(50., 60., 200., 80.);
    mode.hover(100., 100., chosen);
    mode.click(100., 100.);
    assert_eq!(mode.calls(), ["camera false"]);
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Edit));
    assert!(mode.calls().is_empty());
    assert_eq!(mode.marks(), (0, true));
    assert_eq!(mode.drawn(), Some(("markup", false)));
    mode.drag((80., 100.), (180., 100.));
    assert_eq!(mode.marks(), (1, true));
    mode.keys("enter");
    assert_eq!(mode.marks(), (1, false));
    assert_eq!(mode.drawn(), Some(("menu", false)));
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Copy));
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
    mode.captured_as(2, white());
    let calls = mode.calls();
    assert_eq!(calls[..2], ["hide".to_string(), format!("end {TAB}")]);
    assert!(calls[2].starts_with("copy "), "{calls:?}");
    let copied = mode.host.1.take().unwrap();
    let copied = image::load_from_memory(&copied).unwrap().into_rgba8();
    assert_eq!(copied.dimensions(), (200, 80));
    let [r, g, b] = [16, 8, 0].map(|shift| (MARK_COLOURS[0] >> shift) as u8);
    assert_eq!(
        copied.get_pixel(80, 40).0,
        [r, g, b, 255],
        "no line across the box"
    );
    assert_eq!(
        copied.get_pixel(80, 10).0,
        [255; 4],
        "the line is elsewhere"
    );
}

#[gpui::test]
fn edit_undoes_and_escape_goes_back(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    let chosen = rect(50., 60., 200., 80.);
    mode.hover(100., 100., chosen);
    mode.click(100., 100.);
    mode.calls();
    let menu = point(50. - RING + MENU_LEFT, 60. - RING);
    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Edit));
    mode.drag((60., 70.), (240., 130.));
    let (x, y) = part(chosen, Part::Tool(Tool::Box));
    mode.click(x, y);
    mode.click_at((150., 100.));
    assert_eq!(mode.marks(), (1, true));
    mode.drag((60., 70.), (240., 130.));
    assert_eq!(mode.marks(), (2, true));
    mode.keys("cmd-z");
    assert_eq!(mode.marks(), (1, true));
    let (x, y) = part(chosen, Part::Done);
    mode.click(x, y);
    assert_eq!(mode.marks(), (1, false));

    mode.click(menu.x + MENU_WIDTH / 2., menu.y + row(Action::Edit));
    mode.drag((60., 70.), (240., 130.));
    mode.click_at((700., 500.));
    assert_eq!(mode.marks(), (2, true));
    assert!(
        mode.calls().is_empty(),
        "a press away from what's chosen did something"
    );
    mode.keys("escape");
    assert_eq!(mode.marks(), (1, false));
    mode.keys("escape");
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
}

const BOARDS: [&str; 3] = ["Kyoto trip", "Kitchen ideas", "Reading list"];

impl Mode {
    fn menu_with(&mut self, names: &[&str]) -> Point<f32> {
        self.hover(100., 100., rect(50., 60., 200., 80.));
        self.click(100., 100.);
        assert_eq!(self.calls(), ["camera false"]);
        self.boards(names);
        point(50. - RING + MENU_LEFT, 60. - RING)
    }

    fn boards(&mut self, names: &[&str]) {
        let boards = (names.iter().enumerate())
            .map(|(at, name)| Board {
                id: format!("b{at}"),
                name: name.to_string().into(),
            })
            .collect();
        self.cx.cx.update(|cx| boards_listed(TAB, boards, cx));
        self.cx.run_until_parked();
    }

    fn point_to(&mut self, x: f32, y: f32) {
        let at = point(px(x), px(y));
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn menu_state(&mut self) -> (Option<Action>, bool, [Option<Action>; 2]) {
        let window = self.window;
        let state = |capture: &mut Capture| {
            let session = capture.session.as_ref().unwrap();
            (session.lit, session.submenu, session.lit_rows())
        };
        self.cx
            .cx
            .update(|cx| window.update(cx, |capture, _, _| state(capture)))
            .unwrap()
    }

    fn submenu_at(&mut self) -> Option<Bounds<Pixels>> {
        let window = self.window;
        let at = |capture: &mut Capture| {
            let session = capture.session.as_ref().unwrap();
            session
                .submenu_bounds(session.chosen?)
                .filter(|_| session.submenu)
        };
        self.cx
            .cx
            .update(|cx| window.update(cx, |capture, _, _| at(capture)))
            .unwrap()
    }

    fn answer(&mut self, id: &str, arrived: bool) {
        self.cx
            .cx
            .update(|cx| board_answered(BoardAnswer { id, arrived }, cx));
        self.cx.run_until_parked();
    }

    fn toast_shows(&mut self, text: &str) -> bool {
        self.cx.cx.update(|cx| toast::showing(text, cx))
    }

    fn press_toast(&mut self, name: &str) {
        let pressed = self.cx.cx.update(|cx| toast::press(name, cx));
        assert!(pressed, "the toast showing has no {name} button");
        self.cx.run_until_parked();
    }
}

fn no_room(board: &str) -> String {
    let most = boards::MOST_WAITING;
    format!("{board} has {most} new captures you haven't seen. Open it, then add this again.")
}

#[gpui::test]
fn the_pointer_opens_add_to_board_and_a_click_adds_to_the_board(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    let menu = mode.menu_with(&BOARDS);
    let add = menu.y + row(Action::AddToBoard);
    mode.point_to(menu.x + MENU_WIDTH / 2., add);
    let parent = Some(Action::AddToBoard);
    assert_eq!(mode.menu_state(), (parent, true, [parent, parent]));
    let submenu = mode
        .submenu_at()
        .expect("Add to Board's submenu didn't show");
    assert_eq!(f32::from(submenu.left()), menu.x + MENU_WIDTH - OVERLAP);
    assert_eq!(f32::from(submenu.top()) + PADDING, add - ROW / 2.);
    let x = f32::from(submenu.left()) + 40.;
    mode.point_to(x, add);
    let first = Some(Action::Board(0));
    assert_eq!(mode.menu_state(), (first, true, [first, parent]));
    let second = Some(Action::Board(1));
    mode.point_to(x, add + ROW);
    assert_eq!(mode.menu_state(), (second, true, [second, parent]));
    mode.click(x, add + ROW);
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
    mode.captured(2);
    let len = png().len();
    let added = [
        "hide".to_string(),
        format!("end {TAB}"),
        format!("add to board {TAB} b1 {len}"),
    ];
    assert_eq!(mode.calls(), added);
    assert!(!mode.toast_shows("Added to Kitchen ideas"));
    mode.answer("b0", true);
    assert!(!mode.toast_shows("Added to Kitchen ideas"));
    mode.answer("b1", true);
    assert!(mode.toast_shows("Added to Kitchen ideas"));
}

#[gpui::test]
fn the_submenu_stays_on_the_pointers_way_to_it(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    let menu = mode.menu_with(&BOARDS);
    let (add, new) = (
        menu.y + row(Action::AddToBoard),
        menu.y + row(Action::NewBoard),
    );
    let parent = Some(Action::AddToBoard);
    mode.point_to(menu.x + 20., add);
    assert_eq!(mode.menu_state(), (parent, true, [parent, parent]));
    mode.point_to(menu.x + MENU_WIDTH - 12., new);
    assert_eq!(mode.menu_state(), (parent, true, [parent, parent]));
    let rest = Duration::from_secs_f32(SUBMENU_REST);
    mode.cx
        .executor()
        .advance_clock(rest - Duration::from_millis(1));
    mode.cx.run_until_parked();
    assert_eq!(
        mode.menu_state(),
        (parent, true, [parent, parent]),
        "not yet"
    );
    mode.cx.executor().advance_clock(Duration::from_millis(1));
    mode.cx.run_until_parked();
    let lit = Some(Action::NewBoard);
    assert_eq!(mode.menu_state(), (lit, false, [lit, None]));
    mode.point_to(menu.x + 20., add);
    assert_eq!(mode.menu_state(), (parent, true, [parent, parent]));
    mode.point_to(menu.x + 10., menu.y + row(Action::Retake));
    let lit = Some(Action::Retake);
    assert_eq!(mode.menu_state(), (lit, false, [lit, None]));
}

#[gpui::test]
fn the_keys_open_add_to_board_and_return_adds_to_the_board(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.menu_with(&BOARDS);
    let parent = Some(Action::AddToBoard);
    mode.keys("up");
    assert_eq!(mode.menu_state().0, Some(Action::NewBoard));
    mode.keys("down");
    assert_eq!(mode.menu_state().0, Some(Action::NewBoard));
    mode.keys("up");
    assert_eq!(mode.menu_state(), (parent, false, [parent, None]));
    mode.keys("right");
    let first = Some(Action::Board(0));
    assert_eq!(mode.menu_state(), (first, true, [first, parent]));
    mode.keys("up");
    assert_eq!(mode.menu_state().0, first);
    mode.keys("down down down down");
    assert_eq!(mode.menu_state().0, Some(Action::Board(2)));
    mode.keys("left");
    assert_eq!(mode.menu_state(), (parent, false, [parent, None]));
    mode.keys("enter");
    assert_eq!(mode.menu_state(), (first, true, [first, parent]));
    mode.keys("escape");
    assert_eq!(mode.menu_state(), (parent, false, [parent, None]));
    assert!(mode.calls().is_empty());
    mode.keys("left");
    assert_eq!(mode.menu_state(), (parent, false, [parent, None]));
    mode.keys("right down enter");
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 50 60 200 80")]);
    mode.captured(2);
    let len = png().len();
    assert_eq!(mode.calls()[2], format!("add to board {TAB} b1 {len}"));
}

#[gpui::test]
fn add_to_board_needs_a_board_and_a_library(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.menu_with(&[]);
    mode.keys("up");
    assert_eq!(mode.menu_state().0, Some(Action::NewBoard));
    mode.keys("up");
    assert_eq!(mode.menu_state().0, Some(Action::Retake));
    mode.cx.cx.update(|cx| {
        boards_listed(
            TAB + 1,
            vec![Board {
                id: "b0".into(),
                name: "Kyoto trip".into(),
            }],
            cx,
        )
    });
    mode.cx.run_until_parked();
    mode.keys("down");
    assert_eq!(mode.menu_state().0, Some(Action::NewBoard));
    let twelve: Vec<String> = (0..12).map(|at| format!("Board {at}")).collect();
    mode.boards(&twelve.iter().map(String::as_str).collect::<Vec<_>>());
    mode.keys("up right down down down down down down down down down down down");
    assert_eq!(mode.menu_state().0, Some(Action::Board(boards::LISTED - 1)));

    let mut private = Mode::shown_with(false, cx);
    private.menu_with(&BOARDS);
    private.keys("up");
    assert_eq!(private.menu_state().0, Some(Action::Retake));
    private.keys("right");
    assert_eq!(
        private.menu_state(),
        (Some(Action::Retake), false, [Some(Action::Retake), None])
    );
}

#[gpui::test]
fn a_board_with_no_room_says_so_and_offers_open_and_copy(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    let menu = mode.menu_with(&BOARDS);
    let add = menu.y + row(Action::AddToBoard);
    mode.point_to(menu.x + MENU_WIDTH / 2., add);
    let x = f32::from(mode.submenu_at().unwrap().left()) + 40.;
    mode.click_at((x, add));
    mode.captured(2);
    let len = png().len();
    assert_eq!(mode.calls()[3], format!("add to board {TAB} b0 {len}"));
    mode.answer("b0", false);
    assert!(mode.toast_shows(&no_room("Kyoto trip")));
    mode.press_toast("open");
    assert_eq!(mode.calls(), ["open board b0"]);

    mode.host.2.set(true);
    mode.start();
    mode.captured(3);
    mode.calls();
    let menu = mode.menu_with(&BOARDS);
    mode.point_to(menu.x + MENU_WIDTH / 2., add);
    mode.click_at((x, add + 2. * ROW));
    mode.captured(4);
    assert_eq!(mode.calls()[3], format!("add to board {TAB} b2 {len}"));
    assert!(mode.toast_shows(&no_room("Reading list")));
    mode.press_toast("copy");
    assert_eq!(mode.calls(), [format!("copy {len}")]);
    assert!(mode.toast_shows(COPIED));
}

#[gpui::test]
fn new_board_makes_a_board_of_the_capture(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    let menu = mode.menu_with(&BOARDS);
    mode.click_at((menu.x + 20., menu.y + row(Action::NewBoard)));
    mode.captured(2);
    let calls = mode.calls();
    let len = png().len();
    let id = (calls[3].strip_prefix(&format!("new board {TAB} ")))
        .and_then(|rest| rest.strip_suffix(&format!(" {len}")))
        .unwrap_or_else(|| panic!("New Board made no Board: {calls:?}"))
        .to_string();
    mode.answer(&id, true);
    assert!(!mode.toast_shows("Added to Board"));
    assert!(!mode.toast_shows(&no_room("Board")));
}

fn sized(width: u32, height: u32) -> Vec<u8> {
    let mut png = Vec::new();
    RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 200, 255]))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

const PAGE: (f32, f32) = (800., 600.);

fn place() -> Place {
    Place {
        frame: rect(0., 0., PAGE.0, PAGE.1),
        radius: 8.,
        look: Look::dark(),
    }
}

impl Mode {
    fn review(&mut self, whole: Whole) {
        self.cx.cx.update(|cx| review(TAB, whole, place(), cx));
        self.cx.run_until_parked();
    }

    fn reviewing(&mut self) -> Option<(Whole, bool, Option<review::Choice>)> {
        let window = self.window;
        let state = |capture: &mut Capture| {
            (capture.review.as_ref()).map(|r| (r.whole, r.taken.is_some(), r.lit))
        };
        self.cx
            .cx
            .update(|cx| window.update(cx, |capture, _, _| state(capture)))
            .unwrap()
    }

    fn mark(&mut self, id: &str) -> woven_ui::probe::Mark {
        self.cx.run_until_parked();
        let window = self.window;
        self.cx
            .cx
            .update(|cx| window.update(cx, |_, window, _| window.refresh()).ok());
        self.cx.run_until_parked();
        (woven_ui::probe::marks().into_iter())
            .find(|mark| mark.id == id && mark.role == "capture")
            .unwrap_or_else(|| panic!("no {id} probe"))
    }
}

#[test]
fn a_review_fits_the_same_page_alike_at_either_scale() {
    let page = room(size(px(PAGE.0), px(PAGE.1)));
    let frame = rect(0., 0., PAGE.0, PAGE.1);
    let one = fit((800, 600), scale_of((800, 600), frame), page).unwrap();
    let two = fit((1600, 1200), scale_of((1600, 1200), frame), page).unwrap();
    assert_eq!(one.0, two.0, "the scales show the page in different places");
    let shown = one.0.size;
    let (width, height) = (f32::from(shown.width), f32::from(shown.height));
    assert!(
        (width / height - 800. / 600.).abs() < 0.01,
        "{width}x{height}"
    );
    assert!(page.contains(&one.0.origin) && one.0.right() <= page.right());
    assert!(one.0.bottom() <= page.bottom());
    assert_eq!(one.1, (width.round() as u32, height.round() as u32));
    assert_eq!(
        two.1,
        ((width * 2.).round() as u32, (height * 2.).round() as u32)
    );
}

#[test]
fn a_review_never_blows_up_a_small_picture_and_keeps_a_tall_one_whole() {
    let page = room(size(px(PAGE.0), px(PAGE.1)));
    let frame = rect(0., 0., PAGE.0, PAGE.1);
    let (shown, texture) = fit((100, 50), 2., page).unwrap();
    assert_eq!(shown.size, size(px(50.), px(25.)));
    assert_eq!(texture, (100, 50));
    let tall = (1600, 24_000);
    let (shown, texture) = fit(tall, scale_of(tall, frame), page).unwrap();
    assert_eq!(shown.size.height, page.size.height);
    let ratio = f32::from(shown.size.width) / f32::from(shown.size.height);
    assert!((ratio - 1600. / 24_000.).abs() < 0.001);
    assert!(texture.1 <= 2 * f32::from(page.size.height).ceil() as u32);
    assert!(fit((0, 10), 1., page).is_none());
    assert!(fit((10, 10), 1., room(size(px(40.), px(40.)))).is_none());
}

#[test]
fn a_reviews_preview_is_the_picture_scaled_and_the_picture_is_untouched() {
    let png = sized(1600, 1200);
    let frame = rect(0., 0., PAGE.0, PAGE.1);
    let prepared = review::prepare(&png, frame).unwrap();
    let (_, texture) = fit((1600, 1200), 2., room(frame.size)).unwrap();
    assert_eq!(prepared.pixels, (1600, 1200));
    let preview = prepared.preview.expect("no preview");
    let at = preview.size(0);
    assert_eq!((at.width.0 as u32, at.height.0 as u32), texture);
    assert_eq!(
        preview.as_bytes(0).unwrap()[..4],
        [200, 20, 10, 255],
        "not BGRA"
    );
    assert!(review::prepare(b"not a png", frame).is_none());
}

#[gpui::test]
fn the_visible_page_is_reviewed_before_copy(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    mode.review(Whole::Visible);
    assert_eq!(mode.calls(), [format!("capture {TAB} 1 view")]);
    assert_eq!(mode.reviewing(), Some((Whole::Visible, false, None)));
    let png = sized(1600, 1200);
    mode.captured_as(1, png.clone());
    assert_eq!(mode.calls(), ["show 0 0 800 600", "camera false"]);
    assert_eq!(mode.reviewing(), Some((Whole::Visible, true, None)));
    assert!(mode.host.1.take().is_none(), "the review copied by itself");
    mode.keys("cmd-c");
    assert_eq!(
        mode.calls(),
        [
            "hide".to_string(),
            format!("end {TAB}"),
            format!("copy {}", png.len())
        ]
    );
    assert_eq!(
        mode.host.1.take(),
        Some(png),
        "the copy isn't the picture taken"
    );
    assert!(mode.toast_shows(COPIED));
    assert_eq!(mode.reviewing(), None);
}

#[gpui::test]
fn the_full_page_is_reviewed_and_saved_not_copied(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    mode.review(Whole::FullPage);
    assert_eq!(mode.calls(), [format!("capture {TAB} 1 full page")]);
    assert!(mode.toast_shows("Capture in Progress"));
    let png = sized(1600, 9000);
    mode.captured_as(1, png.clone());
    assert!(!mode.toast_shows("Capture in Progress"));
    assert_eq!(mode.calls(), ["show 0 0 800 600", "camera false"]);
    mode.keys("right right");
    assert_eq!(
        mode.reviewing(),
        Some((Whole::FullPage, true, Some(review::Choice::Save)))
    );
    mode.keys("enter");
    assert_eq!(
        mode.calls(),
        [
            "hide".to_string(),
            format!("end {TAB}"),
            format!("save {}", png.len())
        ]
    );
    assert!(mode.host.1.take().is_none(), "Save copied");
}

#[gpui::test]
fn cancel_and_escape_leave_a_review_with_nothing_copied(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    mode.review(Whole::Visible);
    mode.captured_as(1, sized(800, 600));
    mode.calls();
    mode.keys("escape");
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
    assert_eq!(mode.reviewing(), None);

    mode.review(Whole::Visible);
    mode.captured_as(2, sized(800, 600));
    mode.calls();
    mode.keys("left enter");
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);

    mode.review(Whole::Visible);
    mode.review(Whole::Visible);
    assert_eq!(
        mode.calls(),
        [format!("capture {TAB} 3 view"), format!("end {TAB}")]
    );
    mode.captured_as(3, sized(800, 600));
    assert!(mode.calls().is_empty(), "a review toggled off came back");
    assert!(mode.host.1.take().is_none());
}

#[gpui::test]
fn a_stale_or_closed_tab_drops_its_review_quietly(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    mode.review(Whole::FullPage);
    mode.calls();
    mode.cx.cx.update(|cx| stale(TAB + 1, cx));
    assert_eq!(mode.reviewing().map(|r| r.0), Some(Whole::FullPage));
    mode.cx.cx.update(|cx| stale(TAB, cx));
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), [format!("end {TAB}")]);
    assert!(!mode.toast_shows("Capture in Progress"));
    mode.captured_as(1, sized(800, 600));
    assert!(mode.calls().is_empty(), "a stale picture was shown");

    mode.review(Whole::Visible);
    mode.captured_as(2, sized(800, 600));
    mode.calls();
    mode.cx.cx.update(|cx| tab_closed(TAB, cx));
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
    mode.keys("cmd-c");
    assert!(mode.calls().is_empty());
    assert!(mode.host.1.take().is_none());

    mode.start();
    mode.captured(3);
    mode.calls();
    mode.cx.cx.update(|cx| stale(TAB, cx));
    mode.cx.run_until_parked();
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
}

#[gpui::test]
fn retake_takes_the_page_again_and_waits_for_it(cx: &mut TestAppContext) {
    let mut mode = Mode::new(cx);
    mode.review(Whole::Visible);
    mode.captured_as(1, sized(800, 600));
    mode.calls();
    mode.keys("right right right enter");
    assert_eq!(mode.calls(), [format!("capture {TAB} 2 view")]);
    mode.keys("cmd-c");
    assert!(
        mode.calls().is_empty(),
        "the old picture was copied while retaking"
    );
    mode.captured_as(1, sized(800, 600));
    assert!(mode.calls().is_empty());
    let again = sized(1600, 1200);
    mode.captured_as(2, again.clone());
    assert!(
        mode.calls().is_empty(),
        "the retake showed the window again"
    );
    mode.keys("cmd-c");
    assert_eq!(mode.calls()[2], format!("copy {}", again.len()));
    assert_eq!(mode.host.1.take(), Some(again));
}

#[gpui::test]
fn a_review_starts_and_ends_capture_mode_by_turns(cx: &mut TestAppContext) {
    let mut mode = Mode::shown(cx);
    mode.review(Whole::Visible);
    assert_eq!(
        mode.calls(),
        [
            "hide".to_string(),
            format!("end {TAB}"),
            format!("capture {TAB} 2 view")
        ]
    );
    mode.captured_as(2, sized(800, 600));
    mode.calls();
    mode.start();
    assert_eq!(
        mode.calls(),
        [
            "hide".to_string(),
            format!("end {TAB}"),
            format!("capture {TAB} 3 view"),
            format!("read boards {TAB}"),
        ]
    );
    assert_eq!(mode.reviewing(), None);
}

#[gpui::test]
fn an_unavailable_thumbnail_explains_the_choices_without_copying(cx: &mut TestAppContext) {
    woven_ui::probe::enable();
    let mut mode = Mode::new(cx);
    mode.review(Whole::FullPage);
    let mut png = sized(150, 1000);
    png.truncate(png.len() / 2);
    mode.captured_as(1, png);
    assert!(
        mode.mark("capture-review-unavailable")
            .label
            .contains("Retake")
    );
    assert!(mode.host.1.take().is_none());
    mode.keys("escape");
    assert_eq!(mode.reviewing(), None);
    assert!(mode.host.1.take().is_none());
}

#[gpui::test]
fn the_reviews_probes_show_where_it_is_at_either_scale(cx: &mut TestAppContext) {
    woven_ui::probe::enable();
    let mut mode = Mode::new(cx);
    mode.review(Whole::Visible);
    mode.captured_as(1, sized(800, 600));
    let one = mode.mark("capture-review-picture");
    assert_eq!(one.label, "visible 800x600");
    mode.keys("escape");
    mode.review(Whole::Visible);
    mode.captured_as(2, sized(1600, 1200));
    let two = mode.mark("capture-review-picture");
    assert_eq!(two.label, "visible 1600x1200");
    assert_eq!(one.bounds, two.bounds);
    assert_eq!(mode.mark("capture-review").label, "visible");
    for choice in review::Choice::ALL {
        let id = format!("capture-review-{}", choice.name());
        assert!(mode.mark(&id).bounds.size.width > px(0.), "{id}");
    }
    mode.calls();
    let (x, y) = mode.mark("capture-review-copy").center();
    mode.click_at((x, y));
    assert_eq!(mode.calls()[2], format!("copy {}", sized(1600, 1200).len()));

    mode.review(Whole::Visible);
    mode.captured_as(3, sized(800, 600));
    mode.calls();
    let (x, y) = mode.mark("capture-review-picture").center();
    mode.click_at((x, y));
    assert!(mode.calls().is_empty(), "a press on the picture left");
    mode.click_at((2., 2.));
    assert_eq!(mode.calls(), ["hide".to_string(), format!("end {TAB}")]);
    assert!(
        mode.host
            .1
            .take()
            .is_some_and(|png| png == sized(1600, 1200))
    );
}
