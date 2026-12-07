use std::rc::Rc;

use gpui::{AppContext, Entity, TestAppContext};

use crate::shell::{Shell, recorder::Recorder};
use crate::tokens::shell::WINDOW_RADIUS;

fn corner(shell: &Entity<Shell>, cx: &mut TestAppContext) -> f32 {
    shell.update(cx, |shell, cx| shell.bounds_changed(cx));
    shell.read_with(cx, |shell, _| shell.window_corner())
}

#[gpui::test]
fn a_floating_translucent_window_is_rounded(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    assert_eq!(corner(&shell, cx), WINDOW_RADIUS);
}

#[gpui::test]
fn maximized_or_full_screen_windows_stay_square(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    host.maximized.set(true);
    assert_eq!(corner(&shell, cx), 0.);
    host.maximized.set(false);
    assert_eq!(corner(&shell, cx), WINDOW_RADIUS);
    host.full_screen.set(true);
    assert_eq!(corner(&shell, cx), 0.);
}

#[gpui::test]
fn a_tiled_window_is_square_until_it_floats_again(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    host.tiled.set(true);
    assert_eq!(corner(&shell, cx), 0.);
    host.tiled.set(false);
    assert_eq!(corner(&shell, cx), WINDOW_RADIUS);
}

#[gpui::test]
fn a_window_opened_tiled_is_square_before_any_resize(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    host.tiled.set(true);
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    assert_eq!(shell.read_with(cx, |shell, _| shell.window_corner()), 0.);
}

#[gpui::test]
fn a_window_that_cannot_show_through_stays_square(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    assert_eq!(corner(&shell, cx), 0.);
}

#[gpui::test]
fn a_window_opened_maximized_is_square_before_any_resize(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    host.maximized.set(true);
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    assert_eq!(shell.read_with(cx, |shell, _| shell.window_corner()), 0.);
}

#[gpui::test]
fn a_page_that_fills_a_floating_window_takes_its_corner(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.toggle_sidebar(cx);
        shell.sidebar_motion = None;
    });
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.card_radius()),
        WINDOW_RADIUS
    );
}

#[gpui::test]
fn the_window_manager_filling_the_window_squares_it_and_leaving_rounds_it_again(
    cx: &mut TestAppContext,
) {
    let host = Rc::new(Recorder::default());
    host.translucent.set(true);
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(host.clone(), cx));
    let corner = |shell: &Entity<Shell>, cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        shell.read_with(cx, |shell, _| shell.window_corner())
    };
    assert_eq!(corner(&shell, cx), WINDOW_RADIUS);
    cx.update(|window, _| {
        window.toggle_fullscreen();
        window.refresh();
    });
    assert_eq!(corner(&shell, cx), 0.);
    cx.update(|window, _| {
        window.toggle_fullscreen();
        window.refresh();
    });
    assert_eq!(corner(&shell, cx), WINDOW_RADIUS);
}
