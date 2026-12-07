use std::rc::Rc;

use gpui::{AppContext as _, TestAppContext};

use super::Section;
use crate::boards;
use crate::shell::recorder::Recorder;
use crate::shell::{Browser, Command, Page, Shell};

#[gpui::test]
fn a_private_window_has_no_boards(cx: &mut TestAppContext) {
    let browser: Rc<dyn Browser> = Rc::new(Recorder::default());
    let private = cx.new(|cx| Shell::private_window(browser, 1, "Private Window".into(), 1, cx));
    private.update(cx, |shell, cx| {
        assert!(!shell.has_section(Section::Boards));
        assert!(!shell.offers(Command::ViewBoards));
        shell.run(Command::ViewBoards, "ui", cx);
        assert!(!shell.library_open);
    });
}

#[gpui::test]
fn the_bar_duplicates_the_board_shown(cx: &mut TestAppContext) {
    let profile = std::env::temp_dir().join(format!("ilo-board-copy-{}", boards::new_id()));
    let id = "e".repeat(32);
    boards::make(&profile, &id).unwrap();
    boards::write_name(&profile, &id, "Trip").unwrap();
    let host = Rc::new(Recorder::default());
    (host.profile_folders.borrow_mut()).insert(1, profile.clone());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
    cx.update(|window, _| window.activate_window());
    let over = |url: &str, cx: &mut gpui::VisualTestContext| {
        shell.update(cx, |shell, cx| {
            let space = (1, "Space".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Default::default(), cx);
            shell.set_space(1, cx);
            let page = Page {
                url: url.into(),
                ..Page::default()
            };
            shell.set_page(10, page, cx);
            shell.set_selected(10, cx);
        });
        let found = cx.update(|_, cx| crate::shell::bar_commands("dup", cx));
        (found.iter().map(|row| row.command))
            .filter(|each| matches!(each, Command::DuplicateBoard | Command::DuplicateTab))
            .collect::<Vec<_>>()
    };
    assert_eq!(over("https://example.com/", cx), [Command::DuplicateTab]);
    assert_eq!(over(&boards::url(&id), cx), [Command::DuplicateBoard]);
    let first = cx.update(|_, cx| crate::shell::bar_commands("dup", cx));
    assert_eq!(
        first.first().map(|row| row.command),
        Some(Command::DuplicateBoard)
    );
    shell.update(cx, |shell, cx| {
        shell.run(Command::DuplicateBoard, "keys", cx)
    });
    cx.run_until_parked();
    let mut names: Vec<String> = (boards::list(&profile).into_iter())
        .map(|board| board.name)
        .collect();
    names.sort();
    assert_eq!(names, ["Trip", "Trip copy"]);

    let browser: Rc<dyn Browser> = Rc::new(Recorder::default());
    let private = cx.new(|cx| Shell::private_window(browser, 1, "Private Window".into(), 1, cx));
    private.update(cx, |shell, cx| {
        let page = Page {
            url: boards::url(&id).into(),
            ..Page::default()
        };
        shell.set_page(10, page, cx);
        assert!(!shell.offers(Command::DuplicateBoard));
    });
    std::fs::remove_dir_all(&profile).unwrap();
}
