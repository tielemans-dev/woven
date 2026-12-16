use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};

use crate::shell::{Command, Folders, Shell, Translation, bind_keys, recorder::Recorder};

fn window(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>, &mut VisualTestContext) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    cx.update(bind_keys);
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
    shell.update(cx, |shell, cx| {
        let space = (1, "Space".into(), None, 1, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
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
    cx.run_until_parked();
    host.take();
    (shell, host, cx)
}

fn offered(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> (bool, bool) {
    shell.read_with(cx, |shell, _| {
        (
            shell.offers(Command::TranslatePage),
            shell.offers(Command::UseOriginal),
        )
    })
}

#[gpui::test]
fn only_a_page_in_another_language_is_offered(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    assert_eq!(offered(&shell, cx), (false, false));
    for (language, offer) in [
        ("en-GB", false),
        ("und", false),
        ("es", true),
        ("EN", false),
        ("nl-BE", false),
    ] {
        shell.update(cx, |shell, cx| shell.set_page_language(10, language, cx));
        assert_eq!(offered(&shell, cx).0, offer, "{language}");
    }
    shell.update(cx, |shell, cx| shell.set_page_language(11, "es", cx));
    shell.update(cx, |shell, cx| shell.set_page_language(10, "en", cx));
    assert_eq!(offered(&shell, cx), (false, false));
}

#[gpui::test]
fn translate_page_and_use_original_go_both_ways(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
    });
    assert_eq!(host.take(), ["translate 10 es en"]);
    assert_eq!(offered(&shell, cx), (false, true));
    shell.update(cx, |shell, cx| shell.run(Command::UseOriginal, "ui", cx));
    assert_eq!(host.take(), ["use original 10"]);
    assert_eq!(offered(&shell, cx), (true, false));

    shell.update(cx, |shell, cx| {
        shell.run(Command::TranslatePage, "ui", cx);
        shell.set_translation(10, Translation::Translated, cx);
    });
    host.take();
    assert_eq!(offered(&shell, cx), (false, true));
    shell.update(cx, |shell, cx| shell.run(Command::UseOriginal, "ui", cx));
    assert_eq!(host.take(), ["use original 10"]);
}

#[gpui::test]
fn a_new_page_forgets_the_translation(cx: &mut TestAppContext) {
    let (shell, _, cx) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
        shell.set_page_language(10, "", cx);
        shell.set_translation(10, Translation::Translated, cx);
    });
    assert_eq!(offered(&shell, cx), (false, false));
    shell.update(cx, |shell, cx| shell.set_page_language(10, "es", cx));
    assert_eq!(offered(&shell, cx), (true, false));
}

#[gpui::test]
fn an_agents_space_offers_no_translation(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    host.space_agents.borrow_mut().insert(1, "claude".into());
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
    });
    assert_eq!(offered(&shell, cx), (false, false));
    assert_eq!(host.take(), Vec::<String>::new());
}

fn toast_button(host: &Recorder) -> (&'static str, Rc<dyn Fn(&mut gpui::App)>) {
    host.toast_run
        .borrow_mut()
        .take()
        .expect("a toast with a button")
}

#[gpui::test]
fn a_language_not_on_the_mac_says_so_and_opens_system_settings_only_on_a_click(
    cx: &mut TestAppContext,
) {
    let (shell, host, cx) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
    });
    host.take();
    shell.update(cx, |shell, cx| {
        shell.set_translation(10, Translation::Missing, cx)
    });
    assert_eq!(
        host.toasts.borrow().last().map(String::as_str),
        Some("Spanish to English isn’t on this Mac yet. The page is unchanged.")
    );
    assert_eq!(host.take(), Vec::<String>::new(), "nothing opens unasked");
    assert_eq!(
        offered(&shell, cx),
        (true, false),
        "the page can be translated again"
    );
    let (label, run) = toast_button(&host);
    assert_eq!(label, "Get Languages…");
    cx.update(|_, cx| run(cx));
    assert_eq!(host.take(), ["translation settings"]);
    let escape = shell.update(cx, |shell, cx| shell.close_translate_card(cx));
    assert!(!escape, "no hidden card holds on to Escape");
}

#[gpui::test]
fn a_failed_translation_leaves_the_page_and_tries_again_on_a_click(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
        shell.set_translation(10, Translation::Failed, cx);
    });
    assert_eq!(host.take(), ["translate 10 es en"]);
    assert_eq!(
        host.toasts.borrow().last().map(String::as_str),
        Some("Couldn’t translate Spanish to English. The page is unchanged.")
    );
    let (label, run) = toast_button(&host);
    assert_eq!(label, "Try Again");
    cx.update(|_, cx| run(cx));
    assert_eq!(host.take(), ["translate 10 es en"]);
    assert_eq!(offered(&shell, cx), (false, true));
}

#[gpui::test]
fn try_again_only_translates_the_page_that_failed(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
        shell.set_translation(10, Translation::Failed, cx);
        shell.set_selected(11, cx);
    });
    let (_, run) = toast_button(&host);
    host.take();
    cx.update(|_, cx| run(cx));
    assert!(host.take().is_empty());
    shell.update(cx, |shell, cx| {
        shell.set_selected(10, cx);
        shell.tabs.entry(10).or_default().revision += 1;
    });
    host.take();
    cx.update(|_, cx| run(cx));
    assert!(host.take().is_empty());
}

#[gpui::test]
fn a_tab_out_of_sight_fails_quietly_and_keeps_its_offer(cx: &mut TestAppContext) {
    let (shell, host, cx) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.set_page_language(10, "es", cx);
        shell.run(Command::TranslatePage, "ui", cx);
        shell.set_selected(11, cx);
        shell.set_translation(10, Translation::Failed, cx);
    });
    assert!(host.toasts.borrow().is_empty());
    shell.update(cx, |shell, cx| shell.set_selected(10, cx));
    assert_eq!(offered(&shell, cx), (true, false));
}
