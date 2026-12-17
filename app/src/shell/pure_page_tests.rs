use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, Bounds, Entity, Modifiers, MouseButton, Pixels, Size, TestAppContext,
    VisualTestContext, point, px, size,
};

use super::drag::detents::shell_with;
use super::panes::pane_frames;
use super::{
    CARD_INSET, CARD_RADIUS, Folders, REVEAL_WAIT, SIDEBAR_HIDE, SPLIT_GAP, Shell, SidePanel,
    Split, recorder::Recorder,
};

const VIEWPORT: Size<Pixels> = size(px(1000.), px(700.));

fn shell(cx: &mut TestAppContext) -> Entity<Shell> {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host, cx));
    shell.update(cx, |shell, cx| {
        let space = (1, "Space".into(), None, 1, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
        shell.set_space(1, cx);
        shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        shell.viewport = VIEWPORT;
    });
    shell
}

fn toggle(shell: &Entity<Shell>, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        shell.toggle_sidebar(cx);
        shell.sidebar_motion = None;
    });
}

fn frame(shell: &Entity<Shell>, cx: &mut TestAppContext) -> (Bounds<Pixels>, f32) {
    shell.read_with(cx, |shell, _| shell.page_frame(VIEWPORT))
}

fn whole_window() -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), VIEWPORT)
}

#[gpui::test]
fn hidden_the_page_is_the_whole_window_and_shown_it_has_its_rim_back(cx: &mut TestAppContext) {
    let shell = shell(cx);
    let docked = frame(&shell, cx);
    let width = shell.read_with(cx, |shell, _| shell.width());
    assert_eq!(
        docked,
        (
            Bounds::new(
                point(px(width), px(CARD_INSET)),
                size(
                    VIEWPORT.width - px(width + CARD_INSET),
                    VIEWPORT.height - px(2. * CARD_INSET)
                )
            ),
            CARD_RADIUS
        ),
        "beside the docked sidebar the card has its rim and its corners"
    );
    toggle(&shell, cx);
    assert_eq!(
        frame(&shell, cx),
        (whole_window(), 0.),
        "with the sidebar hidden the page isn't the whole window, square"
    );
    toggle(&shell, cx);
    assert_eq!(
        frame(&shell, cx),
        docked,
        "shown again, the card isn't where it was"
    );
}

#[gpui::test]
fn the_rim_and_the_corners_go_with_the_sidebar(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, cx| {
        shell.toggle_sidebar(cx);
        let (from, _) = shell.sidebar_motion.expect("⌘S started no motion");
        let halfway = Instant::now() - Duration::from_secs_f32(SIDEBAR_HIDE / 2.);
        shell.sidebar_motion = Some((from, halfway));
    });
    shell.read_with(cx, |shell, _| {
        let (frame, radius) = shell.page_frame(VIEWPORT);
        let rim = shell.card_rim();
        assert!(
            0. < rim && rim < CARD_INSET,
            "halfway, the rim is {rim}, not between none and {CARD_INSET}"
        );
        let near = |a: f32, b: f32| (a - b).abs() < 0.05;
        let top = f32::from(frame.top());
        assert!(near(top, rim), "the card's top {top} isn't its rim {rim}");
        let left = f32::from(frame.left());
        let edge = shell.card_left();
        assert!(
            (left - edge).abs() < 1.,
            "the card's left {left} isn't its edge {edge}"
        );
        assert!(
            near(radius / CARD_RADIUS, rim / CARD_INSET),
            "the corners ({radius}) didn't go with the rim ({rim})"
        );
    });
}

#[gpui::test]
fn a_little_window_keeps_its_rim(cx: &mut TestAppContext) {
    let main = shell(cx);
    let host = Rc::new(Recorder::default());
    let little = cx.new(|cx| Shell::little_window(host, 9, 1, 1, Some(&main), cx));
    little.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        shell.viewport = VIEWPORT;
    });
    let (frame, radius) = frame(&little, cx);
    assert_eq!(radius, CARD_RADIUS);
    assert_eq!(f32::from(frame.left()), CARD_INSET);
    assert_eq!(frame.right(), VIEWPORT.width - px(CARD_INSET));
    assert_eq!(frame.bottom(), VIEWPORT.height - px(CARD_INSET));
}

fn panel() -> SidePanel {
    SidePanel {
        extension: "notes".into(),
        name: "Notes".into(),
        icon: None,
        title: "Notes".into(),
        width: 0.,
    }
}

#[gpui::test]
fn a_full_screen_page_is_the_window_without_its_panel(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, cx| {
        shell.set_side_panel(Some(panel()), cx);
        shell.page_fullscreen = true;
    });
    assert_eq!(frame(&shell, cx), (whole_window(), 0.));
    let panel = shell.read_with(cx, |shell, _| shell.card_frames(VIEWPORT).1);
    assert_eq!(panel, None, "a full-screen page left its side panel");
}

#[gpui::test]
fn a_side_panel_shows_at_the_window_s_edge_with_the_sidebar_hidden(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, cx| shell.set_side_panel(Some(panel()), cx));
    toggle(&shell, cx);
    let (page, panel) = shell.read_with(cx, |shell, _| shell.card_frames(VIEWPORT));
    let panel = panel.expect("the side panel went with the sidebar");
    assert_eq!(page.origin, point(px(0.), px(0.)));
    assert_eq!(panel.right(), VIEWPORT.width);
    assert_eq!((panel.top(), panel.bottom()), (px(0.), VIEWPORT.height));
    assert_eq!(panel.left() - page.right(), px(CARD_INSET));
}

#[gpui::test]
fn a_split_reaches_the_window_s_edges_with_its_gaps(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, cx| {
        let split = Split {
            tabs: vec![10, 11],
            shares: vec![0.5, 0.5],
            expanded: 10,
            ..Split::default()
        };
        shell.set_tabs(
            1,
            Vec::new(),
            vec![10, 11],
            vec![split],
            Folders::default(),
            cx,
        );
        shell.set_selected(10, cx);
    });
    let handles = |shell: &Entity<Shell>, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| shell.pane_handles(cx).len())
    };
    assert_eq!(handles(&shell, cx), 2, "the docked split has no handles");
    toggle(&shell, cx);
    let (frame, _) = frame(&shell, cx);
    let shares = shell.read_with(cx, |shell, _| shell.shares(10));
    let panes = pane_frames(frame, 2, false, &shares);
    assert_eq!(panes[0].left(), px(0.));
    assert_eq!(panes[1].right(), VIEWPORT.width);
    assert_eq!(panes[1].left() - panes[0].right(), px(SPLIT_GAP));
    for pane in &panes {
        assert_eq!((pane.top(), pane.bottom()), (px(0.), VIEWPORT.height));
    }
    assert_eq!(handles(&shell, cx), 0, "the hidden split kept its handles");
}

#[gpui::test]
fn the_library_brings_the_rim_back_while_it_shows(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let shell = shell(cx);
    toggle(&shell, cx);
    shell.update(cx, |shell, cx| shell.set_library(true, cx));
    shell.read_with(cx, |shell, _| {
        assert_eq!(
            (shell.card_rim(), shell.card_radius()),
            (CARD_INSET, CARD_RADIUS),
            "the Library showed over a page with no rim"
        );
    });
    shell.update(cx, |shell, cx| shell.set_library(false, cx));
    assert_eq!(frame(&shell, cx), (whole_window(), 0.));
}

#[gpui::test]
fn the_reveal_strip_is_the_resize_edge(cx: &mut TestAppContext) {
    let (shell, _) = shell_with(cx, &[], &[1], Default::default());
    shell.update(cx, |shell, _| shell.sidebar_hidden = true);
    let to = |shell: &Entity<Shell>, x: f32, y: f32, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| shell.pointer_over(point(px(x), px(y)), cx));
        cx.executor().advance_clock(REVEAL_WAIT * 2);
        shell.read_with(cx, |shell, _| shell.revealed)
    };
    assert!(!to(&shell, 400., 300., cx));
    assert!(!to(&shell, 4., 300., cx));
    assert!(!to(&shell, 4., 304., cx), "4 points in brought it out");
    assert!(!to(&shell, 400., 300., cx));
    assert!(!to(&shell, 2., 300., cx));
    assert!(to(&shell, 2., 304., cx), "2 points in didn't bring it out");
}

#[gpui::test]
fn a_press_in_the_edge_strip_leaves_the_page_the_keyboard(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        let space = (1, "Space".into(), None, 1, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
        shell.set_space(1, cx);
        shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        shell.sidebar_hidden = true;
        cx.notify();
    });
    cx.run_until_parked();
    let press = |x: f32, cx: &mut VisualTestContext| {
        let at = point(px(x), px(300.));
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    };
    let has_keyboard = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.page_keyboard.is_some())
    };
    shell.update_in(cx, |shell, window, cx| shell.page_took_keyboard(window, cx));
    host.take();
    press(1., cx);
    assert!(
        has_keyboard(&shell, cx),
        "a press in the strip took the page's keyboard"
    );
    assert!(
        host.take()
            .iter()
            .any(|call| call.starts_with("focus page")),
        "the page wasn't given the keyboard back after the press in the strip"
    );
    press(400., cx);
    assert!(
        !has_keyboard(&shell, cx),
        "a press in the UI left the page the keyboard"
    );
}

#[gpui::test]
fn a_woven_rail_floats_the_page_card_beside_it_and_owns_the_window_buttons(
    cx: &mut TestAppContext,
) {
    let shell = shell(cx);
    for width in [48., 260., 312.] {
        shell.update(cx, |shell, cx| shell.set_rail_width(width, false, cx));
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.card_left(), width);
            assert_eq!(
                shell.card_rim(),
                CARD_INSET,
                "the body shows around the page"
            );
            assert_eq!(shell.card_radius(), CARD_RADIUS);
            assert!(!shell.window_buttons_shown(), "the rail draws its own");
            let (frame, radius) = shell.page_frame(VIEWPORT);
            assert_eq!(radius, CARD_RADIUS);
            assert_eq!(
                frame,
                Bounds::new(
                    point(px(width), px(CARD_INSET)),
                    size(
                        VIEWPORT.width - px(width + CARD_INSET),
                        VIEWPORT.height - px(2. * CARD_INSET)
                    )
                )
            );
        });
    }
    shell.update(cx, |shell, _| shell.page_fullscreen = true);
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.card_left(), 0., "a full screen page covers the rail");
        assert_eq!(shell.page_frame(VIEWPORT), (whole_window(), 0.));
        assert_eq!(shell.card_radius(), 0., "its backing card is square too");
    });
    shell.update(cx, |shell, _| shell.page_fullscreen = false);
    assert_eq!(shell.read_with(cx, |shell, _| shell.card_left()), 312.);
}

#[gpui::test]
fn the_ask_panel_sits_one_rim_from_the_page_at_its_widest_and_follows_a_moving_rail(
    cx: &mut TestAppContext,
) {
    let shell = shell(cx);
    let told = Rc::new(std::cell::Cell::new(0));
    cx.update(|cx| {
        let told = told.clone();
        cx.observe(&shell, move |_, _| told.set(told.get() + 1))
            .detach();
    });
    shell.update(cx, |shell, cx| {
        shell.desktop_layout(false, false, false, true, cx);
        shell.set_rail_width(260., false, cx);
        shell.desktop.ask.show_at(690.);
    });
    for (width, moving) in [(260., false), (300., true), (360., true), (48., false)] {
        shell.update(cx, |shell, cx| shell.set_rail_width(width, moving, cx));
        shell.read_with(cx, |shell, _| {
            let (page, _) = shell.page_frame(VIEWPORT);
            let ask = shell.ask_frame().expect("the panel is showing");
            assert_eq!(ask.left() - page.right(), px(CARD_INSET), "at rail {width}");
            assert_eq!(VIEWPORT.width - ask.right(), px(CARD_INSET));
            assert_eq!(ask.top(), page.top());
            assert_eq!(ask.bottom(), page.bottom());
        });
    }
    shell.update(cx, |shell, _| shell.desktop.ask.show_at(300.));
    cx.run_until_parked();
    told.set(0);
    shell.update(cx, |shell, cx| shell.set_rail_width(200., true, cx));
    cx.run_until_parked();
    assert_eq!(
        told.get(),
        0,
        "a narrow panel keeps its place as the rail moves"
    );
    shell.update(cx, |shell, cx| {
        shell.desktop.ask.show_at(690.);
        shell.set_rail_width(240., true, cx)
    });
    cx.run_until_parked();
    assert!(told.get() > 0, "a panel the rail squeezes is drawn again");
}

#[gpui::test]
fn the_desktop_keeps_its_rail_on_the_left_whatever_was_saved(cx: &mut TestAppContext) {
    let shell = shell(cx);
    cx.update(|cx| cx.set_global(super::SidebarRight(true)));
    shell.update(cx, |shell, cx| {
        shell.set_sidebar_right(true, cx);
        assert!(shell.right, "the older layout still moves its sidebar");
        assert!(shell.offers(super::Command::MoveSidebar));
        shell.desktop_layout(false, false, false, true, cx);
        assert!(!shell.right);
        shell.set_sidebar_right(true, cx);
        assert!(!shell.right);
    });
    cx.update(|cx| cx.set_global(super::SidebarRight(false)));
    shell.update(cx, |shell, cx| {
        assert!(!shell.offers(super::Command::MoveSidebar));
        shell.run(super::Command::MoveSidebar, "test", cx);
        assert!(
            !super::sidebar_right(cx),
            "the command leaves the side alone"
        );
    });
}
