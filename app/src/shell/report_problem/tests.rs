use std::rc::Rc;

use gpui::{AppContext, Entity, TestAppContext};

use crate::shell::{Command, Folders, Shell, recorder::Recorder};

fn window(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        let space = (1, "Work".into(), None, 0, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
        shell.set_space(1, cx);
        shell.set_tabs(
            1,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Folders::default(),
            cx,
        );
    });
    (shell, host)
}

fn open_sheet(shell: &Entity<Shell>, cx: &mut TestAppContext) {
    shell.update(cx, |shell, cx| {
        shell.run(Command::ReportProblem, "menu", cx)
    });
}

#[gpui::test]
fn the_sheet_opens_with_a_blank_description_and_the_details_to_edit(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    open_sheet(&shell, cx);
    assert_eq!(
        host.told.take(),
        ["Report a Problem: Continue / Cancel / "],
        "it names its two answers"
    );
    assert!(
        host.opened_pages.take().is_empty(),
        "nothing opens before Continue"
    );
    let fields = host.told_fields.take();
    let [(words, words_rows), (details, details_rows)] = &fields[..] else {
        panic!("two fields, read {fields:?}");
    };
    assert_eq!((words.as_str(), words_rows.is_some()), ("", true));
    assert!(details_rows.is_some());
    assert!(details.starts_with("Version: "));
    assert!(details.contains("\nOS: ") && details.contains("\nInstall: "));
    assert!(details.contains("\nSandbox: "));
}

#[gpui::test]
fn continue_opens_the_new_issue_with_the_words_and_the_edited_details(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    open_sheet(&shell, cx);
    let told = host.told_action.take().expect("its action");
    cx.update(|cx| {
        told(
            vec!["Tabs jump".into(), "Version: 9.9.9\nOS: mine".into()],
            cx,
        )
    });
    let pages = host.opened_pages.take();
    let [url] = &pages[..] else {
        panic!("one page, read {pages:?}");
    };
    assert!(url.starts_with(&format!("{}?", crate::build_info::NEW_ISSUE)));
    assert!(url.contains("Tabs%20jump"));
    assert!(url.contains("Version%3A%209.9.9%0AOS%3A%20mine"));
    assert!(url.contains("&version=9.9.9&"));
}

#[gpui::test]
fn a_report_filters_private_lines_in_both_editable_fields_before_opening_a_draft(
    cx: &mut TestAppContext,
) {
    let (shell, host) = window(cx);
    open_sheet(&shell, cx);
    let told = host.told_action.take().expect("its action");
    cx.update(|cx| {
        told(
            vec![
                "Tabs jump\nhttps://garden.example.test/letters".into(),
                "OS: Linux\n/home/synthetic/project\nuser@garden.example.test".into(),
            ],
            cx,
        )
    });
    let pages = host.opened_pages.take();
    assert_eq!(pages.len(), 1);
    let url = &pages[0];
    assert!(url.contains("Tabs%20jump") && url.contains("Linux"));
    for private in ["garden.example.test", "synthetic"] {
        assert!(!url.contains(private));
    }
}

#[gpui::test]
fn cancel_opens_nothing_and_keeps_no_draft(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    open_sheet(&shell, cx);
    drop(host.told_action.take());
    assert!(host.opened_pages.take().is_empty());
    host.told_fields.take();
    open_sheet(&shell, cx);
    let fields = host.told_fields.take();
    assert_eq!(
        fields[0].0, "",
        "the next sheet starts without the last words"
    );
}
