use std::rc::Rc;

use gpui::{Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px};

use crate::shell::{
    FOOTER_HEIGHT, Shell,
    commands::{Command, bind_keys},
    recorder::Recorder,
};
use crate::tokens::shell::{LIBRARY_BUTTON, NAV_SIZE};

fn window(
    cx: &mut TestAppContext,
    control: bool,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    cx.update(bind_keys);
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
    cx.update(|window, _| window.activate_window());
    shell.update(cx, |shell, cx| {
        shell.menu_control = control;
        let spaces = [1, 2]
            .map(|id| {
                (
                    id,
                    format!("Space {id}").into(),
                    None,
                    1,
                    "".into(),
                    "".into(),
                    "".into(),
                )
            })
            .to_vec();
        shell.set_spaces(spaces, cx);
        shell.set_space(1, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (shell, cx, host)
}

fn plate(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Point<Pixels> {
    shell.read_with(cx, |shell, _| {
        let x = crate::shell::library::LIBRARY_BACK_INSET + LIBRARY_BUTTON;
        let y = f32::from(shell.viewport.height) - (FOOTER_HEIGHT + NAV_SIZE) / 2.;
        point(px(x), px(y))
    })
}

fn click_control(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let middle = plate(shell, cx) + point(px(NAV_SIZE / 2.), px(NAV_SIZE / 2.));
    cx.simulate_click(middle, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn the_mac_has_no_menu_control(cx: &mut TestAppContext) {
    let (shell, cx, host) = window(cx, false);
    click_control(&shell, cx);
    assert!(host.menus.borrow().is_empty());
}

fn focus_menu(shell: &Entity<Shell>, from: &str, cx: &mut VisualTestContext) {
    shell.update(cx, |shell, cx| shell.run(Command::FocusMenu, from, cx));
    cx.run_until_parked();
}

fn keyed(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |shell, _| shell.keyed_menu.is_some())
}

#[gpui::test]
fn the_mac_has_no_control_to_ring(cx: &mut TestAppContext) {
    let (shell, cx, host) = window(cx, false);
    focus_menu(&shell, "page", cx);
    assert!(!keyed(&shell, cx));
    assert!(!host.take().contains(&"focus ui".to_owned()));
}

#[test]
fn the_bar_finds_focus_ilo_menu() {
    let name = concat!("Focus ", env!("APP_NAME"), " Menu");
    assert_eq!(Command::FocusMenu.title(), name);
    for typed in ["focus", "keyboard", "open", "open menu"] {
        let found = crate::shell::find_commands(typed, &Default::default(), |name, _| Some(name));
        assert!(
            found.iter().any(|row| row.command == Command::FocusMenu),
            "{typed} didn't find {name}"
        );
    }
}

#[test]
fn about_and_quit_are_found_by_the_products_name() {
    let product = crate::product::PRODUCT;
    let find =
        |typed: &str| crate::shell::find_commands(typed, &Default::default(), |name, _| Some(name));
    for (word, command) in [("About", Command::About), ("Quit", Command::Quit)] {
        let name = format!("{word} {product}");
        assert_eq!(command.title(), name);
        for typed in [name.as_str(), product] {
            assert!(
                find(typed).iter().any(|row| row.command == command),
                "{typed} didn't find {name}"
            );
        }
    }
    let files = env!("APP_NAME");
    if files.eq_ignore_ascii_case(product) {
        return;
    }
    let found = find(files);
    for command in [Command::About, Command::Quit] {
        assert!(
            !found.iter().any(|row| row.command == command),
            "{files} found {}",
            command.title()
        );
    }
}

fn tap_alt(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update(cx, |shell, cx| shell.option_tapped(cx));
    cx.run_until_parked();
}

fn on_windows(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update(cx, |shell, _| shell.alt_keys_menu = true);
}

#[gpui::test]
fn lone_alt_on_windows_keys_the_menu_from_the_page_and_gives_it_back(cx: &mut TestAppContext) {
    let (shell, cx, host) = window(cx, true);
    on_windows(&shell, cx);
    host.page_keys.set(Some(true));
    host.take();
    tap_alt(&shell, cx);
    assert_eq!(shell.read_with(cx, |shell, _| shell.keyed_menu), Some(true));
    assert!(host.take().contains(&"focus ui".to_owned()));
    tap_alt(&shell, cx);
    assert!(!keyed(&shell, cx), "a second Alt kept the menu's stop");
    assert!(host.take().contains(&"focus page".to_owned()));
}

#[gpui::test]
fn lone_alt_on_windows_from_the_sidebar_leaves_the_keyboard_there(cx: &mut TestAppContext) {
    let (shell, cx, host) = window(cx, true);
    on_windows(&shell, cx);
    host.page_keys.set(Some(false));
    tap_alt(&shell, cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.keyed_menu),
        Some(false)
    );
    host.take();
    tap_alt(&shell, cx);
    assert!(!keyed(&shell, cx));
    assert!(!host.take().contains(&"focus page".to_owned()));
}

#[gpui::test]
fn lone_alt_on_windows_brings_a_hidden_sidebar_out_to_its_menu(cx: &mut TestAppContext) {
    let (shell, cx, _) = window(cx, true);
    on_windows(&shell, cx);
    shell.update(cx, |shell, _| shell.sidebar_hidden = true);
    tap_alt(&shell, cx);
    assert!(keyed(&shell, cx));
    shell.read_with(cx, |shell, _| {
        assert!(!shell.sidebar_hidden, "the menu's stop stayed hidden");
        assert!(!shell.revealed, "Alt revealed the sidebar instead");
    });
}

#[gpui::test]
fn option_off_windows_still_reveals_and_keys_no_menu(cx: &mut TestAppContext) {
    let (shell, cx, _) = window(cx, true);
    shell.update(cx, |shell, _| {
        shell.alt_keys_menu = false;
        shell.sidebar_hidden = true;
    });
    tap_alt(&shell, cx);
    assert!(!keyed(&shell, cx));
    assert!(shell.read_with(cx, |shell, _| shell.revealed));
}

#[gpui::test]
fn alt_keys_the_menu_only_on_windows(cx: &mut TestAppContext) {
    let (shell, cx, _) = window(cx, false);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.alt_keys_menu),
        cfg!(windows)
    );
}
