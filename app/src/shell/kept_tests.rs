use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};

use super::{Folders, Page, Shell, recorder::Recorder};

fn open<'a>(
    host: &Rc<Recorder>,
    tabs: &[u64],
    cx: &'a mut TestAppContext,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
    cx.simulate_resize(size(px(1000.), px(700.)));
    let tabs = tabs.to_vec();
    shell.update(cx, |shell, cx| {
        shell.set_profiles(vec![(0, "Default".into())], cx);
        let space = (1, "Work".into(), None, 0, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
        shell.set_space(1, cx);
        shell.set_tabs(
            1,
            Vec::new(),
            tabs.clone(),
            Vec::new(),
            Folders::default(),
            cx,
        );
        for tab in tabs {
            let page = Page {
                url: format!("https://{tab}.test/").into(),
                ..Page::default()
            };
            shell.set_page(tab, page, cx);
        }
    });
    cx.run_until_parked();
    (shell, cx)
}

#[gpui::test]
fn the_most_recent_order_for_ctrl_tab_comes_back_after_a_relaunch(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (first, window) = open(&host, &[10, 11, 12], cx);
    for tab in [10, 12, 11] {
        first.update(window, |shell, cx| shell.set_selected(tab, cx));
    }
    let before = first.read_with(window, |shell, _| shell.recent.clone());
    assert_eq!(before, [11, 12, 10]);
    assert!(
        host.kept_text.borrow().clone().contains("tab-11"),
        "{}",
        host.kept_text.borrow().clone()
    );

    let (second, window) = open(&host, &[10, 11, 12], cx);
    assert_eq!(
        second.read_with(window, |shell, _| shell.recent.clone()),
        before
    );
}

#[gpui::test]
fn a_tab_that_is_gone_or_has_no_key_does_not_come_back_in_the_order(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (first, window) = open(&host, &[10, 11, 12], cx);
    host.keyless.borrow_mut().insert(11);
    for tab in [10, 11, 12] {
        first.update(window, |shell, cx| shell.set_selected(tab, cx));
    }
    host.keyless.borrow_mut().clear();
    let (second, window) = open(&host, &[10, 12], cx);
    let recent = second.read_with(window, |shell, _| shell.recent.clone());
    assert_eq!(
        recent,
        [12, 10],
        "the tab without a key or the closed one came back"
    );
}

#[gpui::test]
fn a_new_window_has_no_order_to_restore(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (shell, window) = open(&host, &[10, 11], cx);
    assert!(shell.read_with(window, |shell, _| shell.recent.is_empty()));
    assert_eq!(*host.kept_text.borrow(), "");
}

#[gpui::test]
fn stay_on_top_comes_back_with_its_window(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (first, window) = open(&host, &[10], cx);
    first.update(window, |shell, cx| shell.toggle_on_top(cx));
    assert!(first.read_with(window, |shell, _| shell.on_top));

    host.take();
    let (second, window) = open(&host, &[10], cx);
    assert!(second.read_with(window, |shell, _| shell.on_top));
    assert!(
        host.take().contains(&"on top true".to_owned()),
        "the window wasn't put on top"
    );

    second.update(window, |shell, cx| shell.toggle_on_top(cx));
    let (third, window) = open(&host, &[10], cx);
    assert!(!third.read_with(window, |shell, _| shell.on_top));
}

#[gpui::test]
fn stay_on_top_is_left_off_where_the_window_cannot_stay_on_top(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (first, window) = open(&host, &[10], cx);
    first.update(window, |shell, cx| shell.toggle_on_top(cx));
    host.no_stay_on_top.set(true);
    host.take();
    let (second, window) = open(&host, &[10], cx);
    assert!(!second.read_with(window, |shell, _| shell.on_top));
    assert!(!host.take().contains(&"on top true".to_owned()));
}

#[gpui::test]
fn a_hidden_rail_comes_back_hidden_and_an_unmoved_one_stays_unknown(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (first, window) = open(&host, &[10], cx);
    assert_eq!(first.read_with(window, |shell, _| shell.kept_rail()), None);
    first.update(window, |shell, cx| shell.rail_changed(false, cx));
    let (second, window) = open(&host, &[10], cx);
    assert_eq!(
        second.read_with(window, |shell, _| shell.kept_rail()),
        Some(false)
    );
    second.update(window, |shell, cx| shell.rail_changed(true, cx));
    let (third, window) = open(&host, &[10], cx);
    assert_eq!(
        third.read_with(window, |shell, _| shell.kept_rail()),
        Some(true)
    );
}

#[gpui::test]
fn the_rail_stay_on_top_and_order_are_kept_together(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let (first, window) = open(&host, &[10, 11], cx);
    first.update(window, |shell, cx| {
        shell.set_selected(11, cx);
        shell.toggle_on_top(cx);
        shell.rail_changed(false, cx);
    });
    let (second, window) = open(&host, &[10, 11], cx);
    second.read_with(window, |shell, _| {
        assert!(shell.on_top);
        assert_eq!(shell.kept_rail(), Some(false));
        assert_eq!(shell.recent, [11]);
    });
}
