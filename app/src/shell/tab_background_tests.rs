use std::{cell::Cell, rc::Rc};

use gpui::{AppContext, Entity, Subscription, TestAppContext};

use crate::shell::{Folders, Shell, recorder::Recorder};

const PAGES: [u32; 4] = [0x1d1d21, 0xffffff, 0x000000, 0x336699];
const DARK: u32 = PAGES[0];
const WHITE: u32 = PAGES[1];
const BLACK: u32 = PAGES[2];
const BLUE: u32 = PAGES[3];

fn window(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Cell<usize>>, Subscription) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![(1, "One".into(), None, 1, "".into(), "".into(), "".into())],
            cx,
        );
        shell.set_space(1, cx);
        shell.set_tabs(
            1,
            Vec::new(),
            vec![10, 11],
            Vec::new(),
            Folders::default(),
            cx,
        );
        shell.set_selected(10, cx);
    });
    let drawn = Rc::new(Cell::new(0));
    let counted = drawn.clone();
    let watch = cx.update(|cx| cx.observe(&shell, move |_, _| counted.set(counted.get() + 1)));
    (shell, drawn, watch)
}

fn set(shell: &Entity<Shell>, cx: &mut TestAppContext, tab: u64, color: Option<u32>) {
    shell.update(cx, |shell, cx| shell.set_tab_background(tab, color, cx));
}

fn kept(shell: &Entity<Shell>, cx: &mut TestAppContext, tab: u64) -> Option<u32> {
    shell.read_with(cx, |shell, _| shell.tab_background(tab))
}

#[gpui::test]
fn a_tab_keeps_its_pages_colour_and_draws_once_for_a_change(cx: &mut TestAppContext) {
    let (shell, drawn, _watch) = window(cx);
    assert_eq!(kept(&shell, cx, 10), None);
    set(&shell, cx, 10, Some(DARK));
    assert_eq!(kept(&shell, cx, 10), Some(DARK));
    assert_eq!(drawn.get(), 1);
    set(&shell, cx, 10, Some(DARK));
    assert_eq!(drawn.get(), 1);
    set(&shell, cx, 10, None);
    assert_eq!(kept(&shell, cx, 10), None);
    assert_eq!(drawn.get(), 2);
}

#[gpui::test]
fn each_tab_has_its_own_colour(cx: &mut TestAppContext) {
    let (shell, _, _watch) = window(cx);
    set(&shell, cx, 10, Some(WHITE));
    set(&shell, cx, 11, Some(BLACK));
    assert_eq!(kept(&shell, cx, 10), Some(WHITE));
    assert_eq!(kept(&shell, cx, 11), Some(BLACK));
}

#[gpui::test]
fn a_tab_the_window_doesnt_draw_keeps_its_colour_and_draws_nothing(cx: &mut TestAppContext) {
    let (shell, drawn, _watch) = window(cx);
    set(&shell, cx, 30, Some(BLUE));
    assert_eq!(kept(&shell, cx, 30), Some(BLUE));
    assert_eq!(drawn.get(), 0);
    assert_eq!(kept(&shell, cx, 31), None);
}

#[gpui::test]
fn tint_follows_only_the_active_unprotected_web_page(cx: &mut TestAppContext) {
    let (shell, _, _watch) = window(cx);
    set(&shell, cx, 10, Some(BLUE));
    shell.update(cx, |shell, cx| {
        let clear = Some((false, false));
        let mut page = crate::shell::Page::default();
        for url in ["", "file:///example", "about:blank", "chrome://settings/"] {
            page.url = url.into();
            shell.set_page(10, page.clone(), cx);
            assert_eq!(shell.tab_bar_color(10, clear), None);
        }
        page.url = "https://example.test/".into();
        shell.set_page(10, page.clone(), cx);
        assert_eq!(shell.tab_bar_color(10, clear), Some(BLUE));
        for protections in [None, Some((true, false)), Some((false, true))] {
            assert_eq!(shell.tab_bar_color(10, protections), None);
        }
        shell.set_new_tab(true, cx);
        assert_eq!(shell.tab_bar_color(10, clear), None);
        shell.set_new_tab(false, cx);
        page.loading = true;
        shell.set_page(10, page, cx);
        assert_eq!(shell.tab_bar_color(10, clear), None);
        shell.set_selected(11, cx);
        assert_eq!(shell.tab_bar_color(10, clear), None);
    });
}
