use std::rc::Rc;

use gpui::{
    AppContext, Bounds, Entity, Pixels, Size, TestAppContext, VisualTestContext, point, px, size,
};

use crate::shell::{Command, Folders, Shell, recorder::Recorder};
use crate::tokens::shell::library::LIBRARY_WIDTH;

fn two_spaces(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![
                (
                    1,
                    "Space 1".into(),
                    None,
                    0,
                    "".into(),
                    "".into(),
                    "".into(),
                ),
                (
                    2,
                    "Space 2".into(),
                    None,
                    0,
                    "".into(),
                    "".into(),
                    "".into(),
                ),
            ],
            cx,
        );
        shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_tabs(2, Vec::new(), vec![20], Vec::new(), Folders::default(), cx);
        shell.set_space(1, cx);
    });
    (shell, host)
}

fn notes(host: &Recorder) -> Vec<String> {
    host.take()
        .into_iter()
        .filter(|call| call.starts_with("full screen note"))
        .collect()
}

#[gpui::test]
fn the_note_shows_again_for_each_space_in_full_screen(cx: &mut TestAppContext) {
    let (shell, host) = two_spaces(cx);
    notes(&host);
    shell.update(cx, |shell, cx| shell.set_full_screen(true, cx));
    assert_eq!(notes(&host), ["full screen note shown"]);
    shell.update(cx, |shell, cx| shell.set_space(2, cx));
    assert_eq!(notes(&host), ["full screen note shown"]);
    shell.update(cx, |shell, cx| shell.set_space(2, cx));
    assert!(notes(&host).is_empty());
    shell.update(cx, |shell, cx| shell.set_full_screen(false, cx));
    assert_eq!(notes(&host), ["full screen note hidden"]);
    shell.update(cx, |shell, cx| shell.set_space(1, cx));
    assert!(notes(&host).is_empty());
}

#[gpui::test]
fn escape_leaves_full_screen_when_nothing_loads(cx: &mut TestAppContext) {
    let (shell, host) = two_spaces(cx);
    shell.update(cx, |shell, cx| shell.set_full_screen(true, cx));
    host.take();
    shell.update(cx, |shell, cx| shell.run(Command::Stop, "ui", cx));
    assert_eq!(host.take(), ["window button zoom"]);
    shell.update(cx, |shell, cx| {
        shell.set_full_screen(false, cx);
        shell.run(Command::Stop, "ui", cx);
    });
    assert!(!host.take().contains(&"window button zoom".to_string()));
}

#[gpui::test]
fn escape_twice_or_held_in_the_page_leaves_full_screen(cx: &mut TestAppContext) {
    let (shell, host) = two_spaces(cx);
    let start = std::time::Instant::now();
    let at = |ms| start + std::time::Duration::from_millis(ms);
    let press = |shell: &Entity<Shell>, repeat, when, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            shell.escape_in_full_screen(repeat, when, cx)
        })
    };
    assert!(
        !press(&shell, false, at(0), cx),
        "Esc out of full screen was taken"
    );
    assert!(
        !press(&shell, false, at(100), cx),
        "a second Esc out of full screen was taken"
    );
    shell.update(cx, |shell, cx| shell.set_full_screen(true, cx));
    host.take();
    assert!(
        !press(&shell, false, at(1000), cx),
        "a single Esc in full screen was taken"
    );
    assert!(
        press(&shell, false, at(1300), cx),
        "a second Esc 300 ms on didn't leave"
    );
    assert_eq!(host.take(), ["window button zoom"]);
    assert!(!press(&shell, false, at(3000), cx));
    assert!(
        press(&shell, true, at(3650), cx),
        "Esc held 650 ms didn't leave"
    );
    assert_eq!(host.take(), ["window button zoom"]);
}

const WINDOWED: Size<Pixels> = size(px(1000.), px(700.));
const SCREEN: Size<Pixels> = size(px(1440.), px(900.));

fn window(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>, &mut VisualTestContext) {
    let host = Rc::new(Recorder::default());
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![(
                1,
                "Space 1".into(),
                None,
                0,
                "".into(),
                "".into(),
                "".into(),
            )],
            cx,
        );
        shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_space(1, cx);
        shell.set_selected(10, cx);
    });
    cx.simulate_resize(WINDOWED);
    cx.run_until_parked();
    (shell, host, cx)
}

fn window_goes(full_screen: bool, cx: &mut VisualTestContext) {
    cx.update(|window, _| {
        if window.is_fullscreen() != full_screen {
            window.toggle_fullscreen();
        }
    });
    cx.simulate_resize(if full_screen { SCREEN } else { WINDOWED });
}

fn window_manager_takes(
    full_screen: bool,
    shell: &Entity<Shell>,
    host: &Recorder,
    cx: &mut VisualTestContext,
) {
    host.full_screen.set(full_screen);
    cx.simulate_resize(if full_screen { SCREEN } else { WINDOWED });
    shell.update(cx, |shell, cx| shell.bounds_changed(cx));
}

fn page_goes(full_screen: bool, shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| {
        shell.set_page_fullscreen(full_screen, window, cx)
    });
}

fn page(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<&'static str> {
    let viewport = cx.update(|window, _| window.viewport_size());
    shell.update(cx, |shell, _| {
        let (frame, _) = shell.window_page_frame(viewport)?;
        let edge = px(shell.width());
        Some(if frame == Bounds::new(point(px(0.), px(0.)), viewport) {
            "fills"
        } else if shell.card_left() == shell.width() && frame.origin.x == edge {
            "at the sidebar"
        } else {
            "elsewhere"
        })
    })
}

fn page_takes_the_window(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    page_goes(true, shell, cx);
    assert_eq!(
        page(shell, cx),
        None,
        "the page moved before the window went full screen"
    );
    window_goes(true, cx);
    shell.update(cx, |shell, cx| shell.set_full_screen(true, cx));
    assert_eq!(page(shell, cx), Some("fills"));
}

#[gpui::test]
fn a_page_leaving_after_its_window_left_full_screen_brings_the_card_back(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    page_takes_the_window(&shell, cx);
    window_goes(false, cx);
    shell.update(cx, |shell, cx| shell.set_full_screen(false, cx));
    page_goes(false, &shell, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));

    page_takes_the_window(&shell, cx);
    page_goes(false, &shell, cx);
    assert_eq!(
        page(&shell, cx),
        None,
        "the page moved before the window's resize"
    );
    window_goes(false, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));
}

#[gpui::test]
fn a_page_leaving_as_its_window_starts_out_waits_for_the_resize(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    page_takes_the_window(&shell, cx);
    page_goes(false, &shell, cx);
    assert_eq!(
        page(&shell, cx),
        None,
        "the page moved before the window's resize"
    );
    window_goes(false, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));
    shell.update(cx, |shell, cx| shell.set_full_screen(false, cx));

    page_takes_the_window(&shell, cx);
}

fn window_goes_in_place(full_screen: bool, shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    cx.update(|window, _| {
        if window.is_fullscreen() != full_screen {
            window.toggle_fullscreen();
        }
    });
    shell.update(cx, |shell, cx| shell.set_full_screen(full_screen, cx));
}

#[gpui::test]
fn a_window_that_keeps_its_size_lays_the_page_out_once_there(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    page_goes(true, &shell, cx);
    assert_eq!(
        page(&shell, cx),
        None,
        "the page moved before the window went full screen"
    );
    window_goes_in_place(true, &shell, cx);
    assert_eq!(page(&shell, cx), Some("fills"));
    page_goes(false, &shell, cx);
    assert_eq!(
        page(&shell, cx),
        None,
        "the page moved before the window left full screen"
    );
    window_goes_in_place(false, &shell, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));

    let viewport = cx.update(|window, _| window.viewport_size());
    let left = shell.update(cx, |shell, cx| {
        shell.set_library(true, cx);
        shell.library_motion = None;
        shell
            .window_page_frame(viewport)
            .map(|(frame, _)| frame.origin.x)
    });
    assert_eq!(left, Some(px(LIBRARY_WIDTH)));
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn a_page_leaving_before_its_window_is_there_waits_for_the_resize(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    page_goes(true, &shell, cx);
    window_goes(true, cx);
    assert_eq!(page(&shell, cx), Some("fills"));
    page_goes(false, &shell, cx);
    shell.update(cx, |shell, cx| shell.set_full_screen(true, cx));
    assert_eq!(
        page(&shell, cx),
        None,
        "the page moved before the window's resize"
    );
    window_goes(false, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));
}

#[gpui::test]
fn the_note_waits_to_hear_whether_a_page_took_the_window(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    notes(&host);
    window_manager_takes(true, &shell, &host, cx);
    cx.run_until_parked();
    assert_eq!(notes(&host), ["full screen note shown"]);
    window_manager_takes(false, &shell, &host, cx);
    notes(&host);
    window_manager_takes(true, &shell, &host, cx);
    page_goes(true, &shell, cx);
    cx.run_until_parked();
    assert!(
        notes(&host).is_empty(),
        "a page's full screen showed the window's note"
    );
}

#[gpui::test]
fn a_page_whose_window_comes_back_first_goes_to_the_card_with_the_resize(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    page_goes(true, &shell, cx);
    window_manager_takes(true, &shell, &host, cx);
    assert_eq!(page(&shell, cx), Some("fills"));
    window_manager_takes(false, &shell, &host, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));
    page_goes(false, &shell, cx);
    assert_eq!(page(&shell, cx), Some("at the sidebar"));

    page_goes(true, &shell, cx);
    assert_eq!(
        page(&shell, cx),
        None,
        "the page moved before the window went full screen"
    );
}

#[gpui::test]
fn desktop_fullscreen_restores_the_rail_strip_and_extension_panel(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    for (rail, horizontal) in [(48., false), (260., false), (48., true), (304., true)] {
        let before = shell.update(cx, |shell, cx| {
            shell.desktop_layout(horizontal, false, false, true, cx);
            shell.set_rail_width(rail, false, cx);
            shell.set_side_panel(
                Some(crate::shell::SidePanel {
                    extension: "example".into(),
                    name: "Side panel".into(),
                    icon: None,
                    title: "Reference".into(),
                    width: 320.,
                }),
                cx,
            );
            let area = shell.card_frames(WINDOWED);
            assert_eq!(area.0.left(), px(rail));
            assert_eq!(area.0.top(), px(shell.toolbar_height()));
            assert!(area.1.is_some());
            area
        });
        page_goes(true, &shell, cx);
        window_goes_in_place(true, &shell, cx);
        shell.update(cx, |shell, _| {
            assert_eq!(shell.toolbar_height(), 0.);
            assert_eq!(
                shell.card_frames(WINDOWED),
                (Bounds::new(point(px(0.), px(0.)), WINDOWED), None)
            );
            assert!(shell.side_panel_page(WINDOWED).is_none());
        });
        page_goes(false, &shell, cx);
        window_goes_in_place(false, &shell, cx);
        shell.update(cx, |shell, _| {
            assert_eq!(shell.card_frames(WINDOWED), before);
            assert!(shell.side_panel_page(WINDOWED).is_some());
        });
    }
}
