use std::{collections::HashMap, rc::Rc};

use gpui::{AppContext, Entity, TestAppContext};

use crate::shell::{
    Command, Folders, Page, Shell, Split,
    recorder::Recorder,
    undo::{Prop, Value},
};

fn window(
    cx: &mut TestAppContext,
    pinned: Vec<u64>,
    today: Vec<u64>,
    folders: Folders,
    splits: Vec<Split>,
) -> (Entity<Shell>, Rc<Recorder>) {
    on(
        cx,
        Rc::new(Recorder::default()),
        pinned,
        today,
        folders,
        splits,
    )
}

fn on(
    cx: &mut TestAppContext,
    host: Rc<Recorder>,
    pinned: Vec<u64>,
    today: Vec<u64>,
    folders: Folders,
    splits: Vec<Split>,
) -> (Entity<Shell>, Rc<Recorder>) {
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![
                (1, "One".into(), None, 1, "".into(), "".into(), "".into()),
                (2, "Two".into(), None, 1, "".into(), "".into(), "".into()),
                (3, "Three".into(), None, 2, "".into(), "".into(), "".into()),
            ],
            cx,
        );
        shell.set_space(1, cx);
        shell.set_tabs(1, pinned, today, splits, folders, cx);
    });
    (shell, host)
}

fn plain(cx: &mut TestAppContext, today: Vec<u64>) -> (Entity<Shell>, Rc<Recorder>) {
    window(cx, Vec::new(), today, Folders::default(), Vec::new())
}

fn beside(
    cx: &mut TestAppContext,
    first: &Rc<Recorder>,
    today: Vec<u64>,
) -> (Entity<Shell>, Rc<Recorder>) {
    let host = Rc::new(Recorder::beside(first));
    on(cx, host, Vec::new(), today, Folders::default(), Vec::new())
}

fn report(shell: &Entity<Shell>, cx: &mut TestAppContext, pinned: Vec<u64>, today: Vec<u64>) {
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, pinned, today, Vec::new(), Folders::default(), cx)
    });
}

fn undo(shell: &Entity<Shell>, cx: &mut TestAppContext) -> bool {
    shell.update(cx, |shell, cx| shell.undo(cx))
}

fn redo(shell: &Entity<Shell>, cx: &mut TestAppContext) -> bool {
    shell.update(cx, |shell, cx| shell.redo(cx))
}

fn titles(
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
) -> (Option<&'static str>, Option<&'static str>) {
    shell.read_with(cx, |shell, _| shell.history.titles())
}

#[gpui::test]
fn a_closed_tab_reopens_and_closes_again_under_its_new_id(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11, 12]);
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    assert_eq!(host.take_edits(), ["close 11"]);
    report(&shell, cx, Vec::new(), vec![10, 12]);

    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["reopen 11 as 1001"]);
    report(&shell, cx, Vec::new(), vec![10, 1001, 12]);

    assert!(redo(&shell, cx));
    assert_eq!(host.take_edits(), ["close 1001"]);
    report(&shell, cx, Vec::new(), vec![10, 12]);
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["reopen 1001 as 1002"]);
}

#[gpui::test]
fn the_tab_shown_when_it_closed_is_shown_again_when_it_comes_back(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11, 12]);
    shell.update(cx, |shell, cx| shell.set_selected(11, cx));
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    report(&shell, cx, Vec::new(), vec![10, 12]);
    shell.update(cx, |shell, cx| shell.set_selected(12, cx));
    host.take();
    assert!(undo(&shell, cx));
    assert!(host.take().contains(&"select 1001".to_string()));
    report(&shell, cx, Vec::new(), vec![10, 1001, 12]);
    shell.update(cx, |shell, cx| shell.set_selected(1001, cx));
    assert!(redo(&shell, cx));
    report(&shell, cx, Vec::new(), vec![10, 12]);
    shell.update(cx, |shell, cx| shell.set_selected(12, cx));
    host.take();
    assert!(undo(&shell, cx));
    assert!(host.take().contains(&"select 1002".to_string()));
}

#[gpui::test]
fn the_edit_menu_names_what_it_would_undo_and_redo(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    assert_eq!(*host.edit_titles.borrow(), (None, None));
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    assert_eq!(*host.edit_titles.borrow(), (Some("Close Tab".into()), None));
    report(&shell, cx, Vec::new(), vec![10]);
    undo(&shell, cx);
    assert_eq!(*host.edit_titles.borrow(), (None, Some("Close Tab".into())));
    report(&shell, cx, Vec::new(), vec![10, 1001]);
    redo(&shell, cx);
    assert_eq!(*host.edit_titles.borrow(), (Some("Close Tab".into()), None));
}

#[gpui::test]
fn a_pinned_tab_keeps_its_row_so_closing_it_has_nothing_to_undo(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![5], vec![6], Folders::default(), Vec::new());
    shell.update(cx, |shell, cx| shell.close_tab(5, false, cx));
    host.take_edits();
    assert!(!undo(&shell, cx));
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn closing_a_split_brings_all_its_tabs_back(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11, 12],
        Folders::default(),
        vec![split],
    );
    shell.update(cx, |shell, cx| shell.close_tab(10, true, cx));
    assert_eq!(host.take_edits(), ["close 10"]);
    report(&shell, cx, Vec::new(), vec![12]);
    undo(&shell, cx);
    assert_eq!(
        host.take_edits(),
        ["reopen 11 as 1001", "reopen 10 as 1002"]
    );
    report(&shell, cx, Vec::new(), vec![1002, 1001, 12]);
    redo(&shell, cx);
    assert_eq!(host.take_edits(), ["close 1002", "close 1001"]);
    report(&shell, cx, Vec::new(), vec![12]);
    undo(&shell, cx);
    assert_eq!(
        host.take_edits(),
        ["reopen 1001 as 1003", "reopen 1002 as 1004"]
    );
}

#[gpui::test]
fn pinning_and_unpinning_are_undone_to_the_same_row(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![9, 10, 11]);
    shell.update(cx, |shell, cx| shell.pin_tab(10, true, cx));
    assert_eq!(host.take_edits(), ["pinned 10 true"]);
    report(&shell, cx, vec![10], vec![9, 11]);
    undo(&shell, cx);
    assert_eq!(host.take_edits(), ["move 10 false 0 1"]);
    report(&shell, cx, Vec::new(), vec![9, 10, 11]);

    report(&shell, cx, vec![10], vec![9, 11]);
    host.pinned_urls
        .borrow_mut()
        .insert(10, "https://p.example/".into());
    shell.update(cx, |shell, cx| shell.pin_tab(10, false, cx));
    assert_eq!(host.take_edits(), ["pinned 10 false"]);
    report(&shell, cx, Vec::new(), vec![10, 9, 11]);
    host.pinned_urls.borrow_mut().clear();
    undo(&shell, cx);
    assert_eq!(
        host.take_edits(),
        ["move 10 true 0 0", "pinned url 10 https://p.example/"]
    );
}

#[gpui::test]
fn moving_a_tab_to_a_space_of_the_same_profile_is_undone_in_place(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| shell.send_to_space(11, 2, false, cx));
    assert_eq!(host.take_edits(), ["space 11 2"]);
    assert_eq!(host.undo_toasts.borrow().as_slice(), ["Tab Moved to Space"]);
    report(&shell, cx, Vec::new(), vec![10]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(2, Vec::new(), vec![11], Vec::new(), Folders::default(), cx)
    });
    undo(&shell, cx);
    assert_eq!(host.take_edits(), ["space 11 1", "move 11 false 0 1"]);

    let (shell, host) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| shell.send_to_space(11, 3, false, cx));
    host.take_edits();
    assert!(!undo(&shell, cx), "undone with nothing in the Space");
}

#[gpui::test]
fn pin_to_space_pins_the_tab_before_it_moves_and_one_undo_puts_it_back_in_today(
    cx: &mut TestAppContext,
) {
    let (shell, host) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| shell.send_to_space(11, 2, true, cx));
    assert_eq!(host.take_edits(), ["pinned 11 true", "space 11 2"]);
    report(&shell, cx, Vec::new(), vec![10]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(2, vec![11], Vec::new(), Vec::new(), Folders::default(), cx)
    });
    undo(&shell, cx);
    assert_eq!(host.take_edits(), ["space 11 1", "move 11 false 0 1"]);

    let (shell, host) = window(cx, vec![11], vec![10], Folders::default(), Vec::new());
    shell.update(cx, |shell, cx| shell.send_to_space(11, 2, true, cx));
    assert_eq!(host.take_edits(), ["space 11 2"]);
}

#[gpui::test]
fn a_split_moves_to_a_space_whole_and_comes_back_whole(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11],
        stacked: true,
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![12, 10, 11],
        Folders::default(),
        vec![split],
    );
    host.take();
    shell.update(cx, |shell, cx| shell.send_to_space(11, 2, false, cx));
    assert_eq!(
        host.take_edits(),
        ["space 10 2", "space 11 2", "split 11 10 false"]
    );
    assert!(host.take().contains(&"split stacked 10 true".to_string()));
    report(&shell, cx, Vec::new(), vec![12]);
    shell.update(cx, |shell, cx| {
        let split = Split {
            tabs: vec![10, 11],
            stacked: true,
            ..Default::default()
        };
        shell.set_tabs(
            2,
            Vec::new(),
            vec![10, 11],
            vec![split],
            Folders::default(),
            cx,
        )
    });
    assert!(undo(&shell, cx));
    let back = [
        "space 10 1",
        "space 11 1",
        "split 11 10 false",
        "move 10 false 0 1",
    ];
    assert_eq!(host.take_edits(), back);

    let split = Split {
        tabs: vec![10, 11],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11],
        Folders::default(),
        vec![split],
    );
    shell.update(cx, |shell, cx| shell.send_to_space(10, 3, false, cx));
    assert_eq!(host.take_edits(), ["space 10 3", "space 11 3"]);
    assert!(!undo(&shell, cx));
}

#[gpui::test]
fn a_new_space_goes_right_after_the_space_shown(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10]);
    shell.update(cx, |shell, cx| shell.set_space(2, cx));
    host.take();
    shell.update(cx, |shell, cx| shell.run(Command::NewSpace, "ui", cx));
    assert!(
        host.take()
            .contains(&"create space Space 4 after 2".to_string())
    );
}

#[gpui::test]
fn the_command_bar_finds_spaces_and_closed_folders_by_name(cx: &mut TestAppContext) {
    let folders = Folders {
        folders: HashMap::from([
            (5, ("Reading".into(), false)),
            (6, ("Recipes".into(), false)),
        ]),
        parents: HashMap::from([(6, 5), (7, 6)]),
        ..Default::default()
    };
    let (shell, host) = window(cx, vec![5, 6, 7], vec![10], folders, Vec::new());
    shell.update(cx, |shell, cx| shell.set_selected(10, cx));
    let found = |typed: &str, cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| {
            let found = Vec::new();
            let keys = crate::shell::UserKeys::default();
            let rows = crate::shell::with_named_rows(found, typed, &shell.named_bar_rows(), &keys);
            rows.into_iter()
                .map(|row| (row.name.to_string(), row.command))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        found("two", cx),
        [
            ("Focus Two".to_string(), Command::SelectSpace(1)),
            ("Pin to Two".to_string(), Command::PinToSpace(2)),
            ("Move to Two".to_string(), Command::MoveToSpace(2)),
        ]
    );
    assert!(found("", cx).is_empty());
    assert!(
        found("one", cx)
            .iter()
            .all(|(name, _)| !name.ends_with("One"))
    );
    let recipes = found("recipes", cx);
    assert_eq!(
        recipes,
        [
            ("Open Recipes".to_string(), Command::OpenFolder(6)),
            (
                "Move to Reading / Recipes".to_string(),
                Command::MoveToFolder(6)
            ),
        ]
    );
    host.take();
    shell.update(cx, |shell, cx| {
        shell.run(Command::OpenFolder(6), "command-bar", cx)
    });
    assert_eq!(host.take(), ["folder open 6 true", "folder open 5 true"]);
}

#[gpui::test]
fn the_command_bar_moves_the_tab_into_a_folder_by_name(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![4, 5, 6, 7, 8], vec![9], reading(), Vec::new());
    shell.update(cx, |shell, cx| shell.set_selected(9, cx));
    let found = |typed: &str, cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| {
            let keys = crate::shell::UserKeys::default();
            let named = shell.named_bar_rows();
            let rows = crate::shell::with_named_rows(Vec::new(), typed, &named, &keys);
            rows.into_iter()
                .map(|row| (row.name.to_string(), row.command))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        found("old", cx),
        [
            ("Open Old".to_string(), Command::OpenFolder(7)),
            (
                "Move to Reading / Old".to_string(),
                Command::MoveToFolder(7)
            ),
        ]
    );
    let moves = found("move to", cx);
    let into_reading = ("Move to Reading".to_string(), Command::MoveToFolder(5));
    assert!(moves.contains(&into_reading), "{moves:?}");
    host.take_edits();
    shell.update(cx, |shell, cx| {
        shell.run(Command::MoveToFolder(5), "command-bar", cx)
    });
    assert_eq!(host.take_edits(), ["move 9 true 5 2"]);
    let mut folders = reading();
    folders.parents.insert(9, 5);
    let pinned = vec![4, 5, 6, 9, 7, 8];
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, pinned, Vec::new(), Vec::new(), folders, cx)
    });
    assert!(
        found("reading", cx)
            .iter()
            .all(|(_, command)| *command != Command::MoveToFolder(5))
    );
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["move 9 false 0 0"]);
}

#[gpui::test]
fn the_command_bar_finds_a_sidebar_item_by_its_number(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![4], vec![9, 10], Folders::default(), Vec::new());
    let found = |typed: &str, cx: &mut TestAppContext| {
        cx.update(|cx| {
            let shell = shell.read(cx);
            let keys = crate::shell::UserKeys::default();
            let rows: Vec<_> = shell.numbered_bar_row(typed, cx).into_iter().collect();
            let rows = crate::shell::with_named_rows(Vec::new(), typed, &rows, &keys);
            rows.into_iter()
                .map(|row| (row.name.to_string(), row.command))
                .collect::<Vec<_>>()
        })
    };
    let second = [("Go to Sidebar Item 2".to_string(), Command::SelectTab(1))];
    for typed in [
        "2",
        "2.",
        "2. tab",
        "2. Item",
        "item 2",
        "go to sidebar item 2",
    ] {
        assert_eq!(found(typed, cx), second, "{typed}");
    }
    for typed in ["tab", "item", "go to sidebar", "4. tab", "2 tab", "12*7"] {
        assert!(found(typed, cx).is_empty(), "{typed}");
    }
    host.take();
    shell.update(cx, |shell, cx| {
        shell.run(Command::SelectTab(1), "command-bar", cx)
    });
    assert!(
        host.take().contains(&"select 9".to_string()),
        "{:?}",
        host.take()
    );
}

#[gpui::test]
fn leaving_a_split_is_undone_by_joining_the_tab_beside_it(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11, 12],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11, 12],
        Folders::default(),
        vec![split],
    );
    shell.update(cx, |shell, cx| shell.separate_tab(12, cx));
    assert_eq!(host.take_edits(), ["separate 12"]);
    report(&shell, cx, Vec::new(), vec![10, 11, 12]);
    undo(&shell, cx);
    assert_eq!(host.take_edits(), ["split 12 11 false"]);

    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            Vec::new(),
            vec![10, 11, 12],
            vec![Split {
                tabs: vec![10, 11],
                ..Default::default()
            }],
            Folders::default(),
            cx,
        )
    });
    shell.update(cx, |shell, cx| shell.separate_tab(10, cx));
    host.take_edits();
    report(&shell, cx, Vec::new(), vec![10, 11, 12]);
    undo(&shell, cx);
    assert_eq!(host.take_edits(), ["split 10 11 true"]);
}

#[gpui::test]
fn undoing_detach_puts_the_middle_pane_back_with_its_original_dividers(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11, 12, 13],
        layout: "HV..V..".into(),
        shares: vec![0.3, 0.3, 0.25, 0.15],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11, 12, 13],
        Folders::default(),
        vec![split.clone()],
    );
    host.mixed_splits.set(true);
    shell.update(cx, |shell, cx| shell.separate_tab(12, cx));
    assert_eq!(host.take_edits(), ["separate 12"]);
    shell.update(cx, |me, cx| {
        me.set_tabs(
            1,
            Vec::new(),
            vec![10, 11, 13, 12],
            vec![Split {
                tabs: vec![10, 11, 13],
                layout: "HV...".into(),
                shares: vec![0.3, 0.3, 0.4],
                ..Default::default()
            }],
            Folders::default(),
            cx,
        )
    });
    host.take();
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["split 12 11 false"]);
    let got = host.take();
    for expected in [
        "split move 12 2",
        "split layout 11 HV..V..",
        "split shares 11 0.3 0.3 0.25 0.15",
    ] {
        assert!(got.iter().any(|e| e == expected), "{got:?}");
    }
    shell.update(cx, |me, cx| {
        me.set_tabs(
            1,
            Vec::new(),
            vec![10, 11, 12, 13],
            vec![split],
            Folders::default(),
            cx,
        )
    });
    assert!(redo(&shell, cx));
    assert!(host.take_edits().iter().any(|e| e == "separate 12"));
}

fn report_split(
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
    today: Vec<u64>,
    tabs: Vec<u64>,
    stacked: bool,
) {
    let split = Split {
        tabs,
        stacked,
        ..Default::default()
    };
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, Vec::new(), today, vec![split], Folders::default(), cx)
    });
}

#[gpui::test]
fn a_tab_opened_for_a_split_is_closed_by_undo(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10]);
    shell.update(cx, |shell, cx| shell.split_opened(20, cx));
    assert_eq!(titles(&shell, cx).0, Some("Split View"));
    report_split(&shell, cx, vec![10, 20], vec![10, 20], false);
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["close 20"]);
    report(&shell, cx, Vec::new(), vec![10]);
    assert!(redo(&shell, cx));
    assert_eq!(host.take_edits(), ["reopen 20 as 1001"]);
}

#[gpui::test]
fn a_change_of_orientation_is_its_own_step(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11],
        Folders::default(),
        vec![split],
    );
    shell.update(cx, |shell, cx| shell.stack_split(10, true, cx));
    assert!(host.take().contains(&"split stacked 10 true".to_string()));
    assert_eq!(titles(&shell, cx).0, Some("Convert to Vertical Split View"));
    report_split(&shell, cx, vec![10, 11], vec![10, 11], true);
    assert!(undo(&shell, cx));
    assert!(host.take().contains(&"split stacked 10 false".to_string()));
}

#[gpui::test]
fn a_pin_or_favorite_can_save_an_address_without_changing_the_active_tab(cx: &mut TestAppContext) {
    use woven_ui::view::TabOperation;

    let (shell, host) = window(cx, vec![10], vec![11], Folders::default(), Vec::new());
    shell.update(cx, |shell, cx| {
        shell.set_favorites(vec![(40, 1)], cx);
        shell.set_selected(11, cx);
    });
    for tab in [10, 40] {
        let original = "https://example.test/first";
        let changed = "https://example.test/second?query=1#where";
        host.pinned_urls.borrow_mut().insert(tab, original.into());
        shell.update(cx, |shell, cx| {
            shell.set_page(
                tab,
                Page {
                    url: changed.into(),
                    away_from_pinned_url: true,
                    ..Page::default()
                },
                cx,
            );
            shell.tab_operation(tab, TabOperation::SaveAddress, cx);
            assert_eq!(shell.selected(), 11);
        });
        assert_eq!(host.pinned_urls.borrow()[&tab], changed);
        assert!(undo(&shell, cx));
        assert_eq!(host.pinned_urls.borrow()[&tab], original);
        assert!(redo(&shell, cx));
        assert_eq!(host.pinned_urls.borrow()[&tab], changed);
        shell.update(cx, |shell, cx| {
            for url in ["file:///tmp/test", "https://name:private@example.test/"] {
                shell.set_page(
                    tab,
                    Page {
                        url: url.into(),
                        away_from_pinned_url: true,
                        ..Page::default()
                    },
                    cx,
                );
                shell.tab_operation(tab, TabOperation::SaveAddress, cx);
                assert_eq!(host.pinned_urls.borrow()[&tab], changed);
            }
        });
    }
}

#[gpui::test]
fn the_gap_between_favorite_and_tab_notifications_keeps_the_tab_until_it_closes(
    cx: &mut TestAppContext,
) {
    let (shell, host) = plain(cx, vec![11]);
    host.moving_tabs.borrow_mut().insert(10);
    shell.update(cx, |shell, cx| {
        shell.set_favorites(vec![(10, 1)], cx);
        shell.set_title(10, "Reading".into(), cx);
        shell.set_favorites(Vec::new(), cx);
        assert_eq!(shell.title(10), "Reading");
        shell.set_tabs(1, vec![], vec![11, 10], vec![], Folders::default(), cx);
        assert_eq!(shell.title(10), "Reading");
        shell.set_tabs(1, vec![], vec![11], vec![], Folders::default(), cx);
        host.moving_tabs.borrow_mut().remove(&10);
        shell.forget_closed_tab(10);
        assert!(!shell.tabs.contains_key(&10));
    });
}

#[gpui::test]
fn back_to_pinned_url_is_undone(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![10], vec![11], Folders::default(), Vec::new());
    shell.update(cx, |shell, cx| {
        let page = Page {
            url: "https://example.com/away".into(),
            ..Page::default()
        };
        shell.set_page(10, page, cx);
        shell.set_selected(10, cx);
        shell.run(Command::BackToPinnedUrl, "ui", cx);
    });
    assert!(host.confirming.take().is_none());
    assert!(host.take().contains(&"back to pinned url 10".to_string()));
    assert_eq!(titles(&shell, cx).0, Some("Back to Pinned URL"));
    assert!(undo(&shell, cx));
    assert!(
        host.take()
            .contains(&"follow 10 https://example.com/away".to_string()),
        "⌘Z didn't take the tab back to where it was"
    );
    assert!(redo(&shell, cx));
    assert!(host.take().contains(&"back to pinned url 10".to_string()));
}

#[gpui::test]
fn naming_something_what_it_is_already_called_is_not_a_step(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10]);
    shell.update(cx, |shell, cx| {
        shell.change(Prop::SpaceName(1), Value::Text("One".into()), cx)
    });
    assert!(host.take_edits().is_empty());
    assert!(!undo(&shell, cx));
}

#[gpui::test]
fn a_renamed_tab_that_closed_and_came_back_is_renamed_back_under_its_new_id(
    cx: &mut TestAppContext,
) {
    let (shell, host) = plain(cx, vec![10, 11]);
    host.names.borrow_mut().insert(10, "Old".into());
    shell.update(cx, |shell, cx| {
        shell.change(Prop::TabName(10), Value::Text("New".into()), cx);
        shell.close_tab(10, false, cx);
    });
    host.take_edits();
    report(&shell, cx, Vec::new(), vec![11]);
    undo(&shell, cx);
    report(&shell, cx, Vec::new(), vec![1001, 11]);
    host.names.borrow_mut().insert(1001, "New".into());
    undo(&shell, cx);
    assert_eq!(
        host.take_edits(),
        ["reopen 10 as 1001", "rename tab 1001 Old"]
    );
}

#[gpui::test]
fn a_step_that_cant_be_done_any_more_is_dropped_and_the_one_before_it_undone(
    cx: &mut TestAppContext,
) {
    let (shell, host) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| {
        shell.change(Prop::SpaceName(1), Value::Text("Work".into()), cx);
        shell.pin_tab(11, true, cx);
    });
    host.take_edits();
    report(&shell, cx, Vec::new(), vec![10]);
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["rename space 1 One"]);
}

#[gpui::test]
fn a_new_step_ends_what_could_be_done_again(cx: &mut TestAppContext) {
    let (shell, _) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| {
        shell.change(Prop::SpaceName(1), Value::Text("Work".into()), cx)
    });
    undo(&shell, cx);
    assert_eq!(titles(&shell, cx), (None, Some("Rename Space")));
    shell.update(cx, |shell, cx| {
        shell.change(Prop::SpaceName(1), Value::Text("Play".into()), cx)
    });
    assert!(!redo(&shell, cx));
}

#[gpui::test]
fn a_removal_from_history_is_undone_and_done_again(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    let in_bar = |shell: &Entity<Shell>, undoing: bool, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| shell.step_suggestion_removal(undoing, cx))
    };
    shell.update(cx, |shell, cx| shell.suggestion_removed(7, cx));
    assert_eq!(titles(&shell, cx), (Some("Remove from History"), None));
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["put back removal 7"]);
    assert_eq!(titles(&shell, cx), (None, Some("Remove from History")));
    assert!(redo(&shell, cx));
    assert_eq!(host.take_edits(), ["remove again removal 7"]);
    assert!(in_bar(&shell, true, cx));
    assert!(in_bar(&shell, false, cx));
    assert_eq!(
        host.take_edits(),
        ["put back removal 7", "remove again removal 7"]
    );

    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    report(&shell, cx, Vec::new(), vec![10]);
    host.take_edits();
    assert!(!in_bar(&shell, true, cx));
    assert_eq!(host.take_edits(), Vec::<String>::new());

    shell.update(cx, |shell, cx| shell.suggestion_removed(8, cx));
    host.lost_removals.borrow_mut().push(8);
    assert!(!in_bar(&shell, true, cx));
    assert_eq!(host.take_edits(), Vec::<String>::new());
    assert_eq!(titles(&shell, cx).0, Some("Close Tab"));
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["reopen 11 as 1001"]);

    shell.update(cx, |shell, cx| shell.suggestion_removed(0, cx));
    assert_eq!(
        titles(&shell, cx),
        (Some("Remove from History"), Some("Close Tab"))
    );
}

#[gpui::test]
fn two_windows_clear_and_undo_on_their_own(cx: &mut TestAppContext) {
    let (first, one) = plain(cx, vec![10, 11, 12]);
    let (second, two) = beside(cx, &one, vec![20, 21, 22]);
    first.update(cx, |shell, cx| {
        shell.set_selected(10, cx);
        shell.run(Command::Clear, "ui", cx);
    });
    second.update(cx, |shell, cx| {
        shell.set_selected(20, cx);
        shell.run(Command::Clear, "ui", cx);
    });
    one.take_edits();
    two.take_edits();
    assert!(undo(&first, cx));
    assert_eq!(one.take_edits(), ["undo clear 9001"]);
    assert!(two.take_edits().is_empty());
    assert!(undo(&second, cx));
    assert_eq!(two.take_edits(), ["undo clear 9002"]);
}

#[gpui::test]
fn the_tenth_clear_back_is_the_last_the_core_keeps(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11, 12]);
    shell.update(cx, |shell, cx| shell.set_selected(10, cx));
    for _ in 0..11 {
        shell.update(cx, |shell, cx| shell.run(Command::Clear, "ui", cx));
    }
    host.take_edits();
    for _ in 0..10 {
        assert!(undo(&shell, cx));
    }
    host.take_edits();
    assert!(!undo(&shell, cx));
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn a_page_without_text_focus_gets_command_z_only_while_there_is_something_to_undo(
    cx: &mut TestAppContext,
) {
    let (shell, host) = plain(cx, vec![10, 11]);
    assert!(!shell.update(cx, |shell, cx| shell.run_for_page(Command::Undo, cx)));
    assert!(!shell.update(cx, |shell, cx| shell.run_for_page(Command::Redo, cx)));
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    host.take_edits();
    assert!(shell.update(cx, |shell, cx| shell.run_for_page(Command::Undo, cx)));
    assert_eq!(host.take_edits(), ["reopen 11 as 1001"]);
    report(&shell, cx, Vec::new(), vec![10, 1001]);
    assert!(shell.update(cx, |shell, cx| shell.run_for_page(Command::Redo, cx)));
}

#[gpui::test]
fn a_private_window_undoes_its_close_and_clear(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::private_window(host.clone(), 9, "Private".into(), 1, cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            9,
            Vec::new(),
            vec![10, 11, 12],
            Vec::new(),
            Folders::default(),
            cx,
        );
        shell.set_selected(10, cx);
    });
    shell.update(cx, |shell, cx| shell.run(Command::Clear, "ui", cx));
    assert_eq!(titles(&shell, cx).0, Some("Clear"));
    host.take_edits();
    assert!(
        undo(&shell, cx),
        "Clear in a private window couldn't be undone"
    );
    assert!(host.take_edits()[0].starts_with("undo clear"));
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    assert_eq!(titles(&shell, cx).0, Some("Close Tab"));
    host.take_edits();
    assert!(
        undo(&shell, cx),
        "⌘W in a private window couldn't be undone"
    );
    assert_eq!(host.take_edits(), ["reopen 11 as 1001"]);
}

#[gpui::test]
fn command_z_and_the_edit_menu_undo_and_redo_with_the_ui_focused(cx: &mut TestAppContext) {
    use gpui::VisualTestContext;

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    cx.update(crate::shell::bind_keys);
    let (shell, cx): (Entity<Shell>, &mut VisualTestContext) =
        cx.add_window_view(|_, cx| Shell::new(browser, cx));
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
    cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));

    cx.simulate_keystrokes("cmd-d");
    assert_eq!(host.take_edits(), ["pinned 10 true"]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, vec![10], vec![11], Vec::new(), Folders::default(), cx)
    });
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(host.take_edits(), ["move 10 false 0 0"]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            Vec::new(),
            vec![10, 11],
            Vec::new(),
            Folders::default(),
            cx,
        )
    });
    cx.simulate_keystrokes("shift-cmd-z");
    assert_eq!(host.take_edits(), ["move 10 true 0 0"]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, vec![10], vec![11], Vec::new(), Folders::default(), cx)
    });

    cx.dispatch_action(crate::text_input::Undo);
    assert_eq!(host.take_edits(), ["move 10 false 0 0"]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            Vec::new(),
            vec![10, 11],
            Vec::new(),
            Folders::default(),
            cx,
        )
    });
    cx.dispatch_action(crate::text_input::Redo);
    assert_eq!(host.take_edits(), ["move 10 true 0 0"]);
}

#[gpui::test]
fn a_folders_icon_taken_away_is_said_as_none(cx: &mut TestAppContext) {
    let folders = |icons: HashMap<u64, gpui::SharedString>| Folders {
        folders: HashMap::from([(5, ("Reading".into(), true))]),
        parents: HashMap::from([(6, 5)]),
        icons,
        ..Default::default()
    };
    let iconed = folders(HashMap::from([(5, "📚".into())]));
    let (shell, _) = window(cx, vec![4, 5, 6], Vec::new(), iconed, Vec::new());
    crate::heard::listen();
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            vec![4, 5, 6],
            Vec::new(),
            Vec::new(),
            folders(HashMap::new()),
            cx,
        )
    });
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            vec![4, 5, 6],
            Vec::new(),
            Vec::new(),
            folders(HashMap::new()),
            cx,
        )
    });
    let iconed: Vec<String> = (crate::heard::take().into_iter())
        .filter(|line| line.starts_with("browser: iconed folder"))
        .collect();
    assert_eq!(
        iconed,
        ["browser: iconed folder 5 none"],
        "said once, then not again"
    );
}

fn report_lists(
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
    pinned: Vec<u64>,
    today: Vec<u64>,
    split: Vec<u64>,
) {
    let splits = vec![Split {
        tabs: split,
        ..Default::default()
    }];
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, pinned, today, splits, Folders::default(), cx)
    });
}

#[gpui::test]
fn closing_a_pinned_tabs_pane_keeps_it_pinned_and_reopening_puts_it_back(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![20, 21],
        ..Default::default()
    };
    let (shell, host) = window(cx, vec![20, 21], vec![10], Folders::default(), vec![split]);
    shell.update(cx, |shell, cx| shell.set_selected(20, cx));
    host.take();
    shell.update(cx, |shell, cx| shell.run(Command::CloseSplitPane, "ui", cx));
    assert_eq!(host.take_edits(), ["close 20"]);
    assert_eq!(titles(&shell, cx).0, Some("Close Tab"));
    report(&shell, cx, vec![21, 20], vec![10]);
    shell.update(cx, |shell, cx| shell.set_selected(21, cx));
    host.take();

    shell.update(cx, |shell, cx| {
        shell.run(Command::ReopenClosedTab, "ui", cx)
    });
    assert_eq!(host.take_edits(), ["split 20 21 true"]);
    assert!(!host.take().contains(&"reopen closed tab".to_string()));
    assert_eq!(titles(&shell, cx).0, None);
    report_lists(&shell, cx, vec![20, 21], vec![10], vec![20, 21]);
    shell.update(cx, |shell, cx| {
        shell.run(Command::ReopenClosedTab, "ui", cx)
    });
    assert!(host.take_edits().is_empty());
    assert!(host.take().contains(&"reopen closed tab".to_string()));
}

#[gpui::test]
fn undoing_a_pinned_panes_close_rejoins_it_once(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![20, 21],
        ..Default::default()
    };
    let (shell, host) = window(cx, vec![20, 21], vec![10], Folders::default(), vec![split]);
    shell.update(cx, |shell, cx| shell.set_selected(21, cx));
    shell.update(cx, |shell, cx| shell.run(Command::CloseSplitPane, "ui", cx));
    assert_eq!(host.take_edits(), ["close 21"]);
    report(&shell, cx, vec![20, 21], vec![10]);
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits(), ["split 21 20 false"]);
    report_lists(&shell, cx, vec![20, 21], vec![10], vec![20, 21]);
    host.take();
    shell.update(cx, |shell, cx| {
        shell.run(Command::ReopenClosedTab, "ui", cx)
    });
    assert!(host.take_edits().is_empty());
    assert!(host.take().contains(&"reopen closed tab".to_string()));
}

#[gpui::test]
fn closing_a_today_tabs_pane_closes_the_tab(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11, 12],
        Folders::default(),
        vec![split],
    );
    shell.update(cx, |shell, cx| shell.set_selected(11, cx));
    host.take();
    shell.update(cx, |shell, cx| shell.run(Command::CloseSplitPane, "ui", cx));
    assert_eq!(host.take_edits(), ["close 11"]);
    report(&shell, cx, Vec::new(), vec![10, 12]);
    host.take();
    shell.update(cx, |shell, cx| {
        shell.run(Command::ReopenClosedTab, "ui", cx)
    });
    assert!(host.take().contains(&"reopen closed tab".to_string()));
    assert!(host.take_edits().is_empty());
}

fn reading() -> Folders {
    Folders {
        folders: HashMap::from([(5, ("Reading".into(), true)), (7, ("Old".into(), false))]),
        parents: HashMap::from([(6, 5), (7, 5), (8, 7)]),
        ..Default::default()
    }
}

fn picks(host: &Recorder) -> Vec<String> {
    host.take()
        .into_iter()
        .filter(|call| call.starts_with("select "))
        .collect()
}

fn show(shell: &Entity<Shell>, cx: &mut TestAppContext, tabs: &[u64]) {
    for &tab in tabs {
        shell.update(cx, |shell, cx| shell.set_selected(tab, cx));
    }
}

#[gpui::test]
fn closing_a_today_tab_shows_the_tab_used_before_not_its_neighbour(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11, 12, 13]);
    show(&shell, cx, &[10, 13, 11]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    assert_eq!(picks(&host), ["select 13"]);
    assert_eq!(host.take_edits(), ["close 11"]);
}

#[gpui::test]
fn closing_a_pinned_tab_shows_the_tab_used_before(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![5, 6], vec![10, 11], Folders::default(), Vec::new());
    show(&shell, cx, &[11, 10, 5]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(5, false, cx));
    assert_eq!(picks(&host), ["select 10"]);
}

fn wander(shell: &Entity<Shell>, cx: &mut TestAppContext, tab: u64, url: &str, away: bool) {
    shell.update(cx, |shell, cx| {
        let page = Page {
            url: url.to_owned().into(),
            away_from_pinned_url: away,
            can_go_back: away,
            ..Page::default()
        };
        shell.set_page(tab, page, cx);
    });
}

#[gpui::test]
fn closing_a_pinned_tab_away_from_its_address_is_one_undo_that_wakes_it_there(
    cx: &mut TestAppContext,
) {
    let (shell, host) = window(cx, vec![10], vec![11], Folders::default(), Vec::new());
    shell.update(cx, |shell, cx| shell.set_selected(10, cx));
    wander(&shell, cx, 10, "https://example.com/away", true);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(10, false, cx));
    assert_eq!(host.take_edits(), ["close 10"]);
    assert_eq!(titles(&shell, cx).0, Some("Close Tab"));
    wander(&shell, cx, 10, "https://example.com/", false);
    assert!(undo(&shell, cx));
    assert!(
        host.take()
            .contains(&"follow 10 https://example.com/away".to_string()),
        "⌘Z didn't bring the tab back on the page it was on"
    );
    assert!(redo(&shell, cx));
    assert_eq!(host.take_edits(), ["close 10"]);
    assert!(undo(&shell, cx));
}

#[gpui::test]
fn closing_a_pinned_tab_at_its_address_is_not_an_undo_step(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![10], vec![11], Folders::default(), Vec::new());
    wander(&shell, cx, 10, "https://example.com/", false);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(10, false, cx));
    assert_eq!(host.take_edits(), ["close 10"]);
    assert!(!undo(&shell, cx));
}

#[gpui::test]
fn closing_an_unloaded_pinned_tab_is_not_an_undo_step(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, vec![10], vec![11], Folders::default(), Vec::new());
    shell.update(cx, |shell, cx| {
        let page = Page {
            url: "https://example.com/away".into(),
            away_from_pinned_url: true,
            unloaded: true,
            ..Page::default()
        };
        shell.set_page(10, page, cx);
    });
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(10, false, cx));
    assert!(!undo(&shell, cx));
}

#[gpui::test]
fn closing_a_favorite_away_from_its_address_is_undone_on_the_away_page(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| shell.set_favorites(vec![(90, 1)], cx));
    wander(&shell, cx, 90, "https://example.com/away", true);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(90, false, cx));
    assert_eq!(host.take_edits(), ["close 90"]);
    wander(&shell, cx, 90, "https://example.com/", false);
    assert!(undo(&shell, cx));
    assert!(
        host.take()
            .contains(&"follow 90 https://example.com/away".to_string())
    );
}

#[gpui::test]
fn closing_a_favorite_shows_the_tab_used_before(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    shell.update(cx, |shell, cx| shell.set_favorites(vec![(90, 1)], cx));
    show(&shell, cx, &[10, 11, 90]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(90, false, cx));
    assert_eq!(picks(&host), ["select 11"]);
}

#[gpui::test]
fn closing_a_tab_in_a_closed_folder_shows_the_tab_used_before(cx: &mut TestAppContext) {
    let folders = Folders {
        folders: HashMap::from([(5, ("Reading".into(), false))]),
        parents: HashMap::from([(11, 5), (12, 5)]),
        ..Default::default()
    };
    let (shell, host) = window(cx, Vec::new(), vec![5, 10, 11, 12], folders, Vec::new());
    show(&shell, cx, &[12, 10, 11]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    assert_eq!(picks(&host), ["select 10"]);
}

#[gpui::test]
fn closing_a_split_shows_the_tab_used_before_either_pane(cx: &mut TestAppContext) {
    let split = Split {
        tabs: vec![10, 11],
        ..Default::default()
    };
    let (shell, host) = window(
        cx,
        Vec::new(),
        vec![10, 11, 12, 13],
        Folders::default(),
        vec![split],
    );
    show(&shell, cx, &[13, 12, 11, 10]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(10, true, cx));
    assert_eq!(picks(&host), ["select 12"]);
}

#[gpui::test]
fn a_tab_opened_from_a_link_and_closed_straight_away_goes_back_to_its_opener(
    cx: &mut TestAppContext,
) {
    let (shell, host) = plain(cx, vec![10, 11, 12]);
    show(&shell, cx, &[11, 12]);
    report(&shell, cx, Vec::new(), vec![10, 11, 12, 13]);
    show(&shell, cx, &[13]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(13, false, cx));
    assert_eq!(picks(&host), ["select 12"]);
}

#[gpui::test]
fn a_peek_kept_as_a_tab_and_closed_goes_back_to_the_page_it_was_over(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11, 12]);
    shell.update(cx, |shell, cx| shell.set_favorites(vec![(90, 1)], cx));
    for over in [11, 90] {
        show(&shell, cx, &[12, over]);
        shell.update(cx, |shell, cx| shell.kept_from_preview(cx));
        report(&shell, cx, Vec::new(), vec![13, 10, 11, 12]);
        show(&shell, cx, &[13]);
        host.take();
        shell.update(cx, |shell, cx| shell.close_tab(13, false, cx));
        assert_eq!(picks(&host), [format!("select {over}")], "over {over}");
        report(&shell, cx, Vec::new(), vec![10, 11, 12]);
        show(&shell, cx, &[over]);
    }
}

#[gpui::test]
fn a_space_with_no_tab_used_before_rests_on_its_empty_page(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    show(&shell, cx, &[10]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(10, false, cx));
    assert_eq!(picks(&host), ["select 0"]);
}

#[gpui::test]
fn a_tab_used_in_another_space_is_not_the_tab_used_before(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11]);
    show(&shell, cx, &[10, 11]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(2, Vec::new(), vec![20], Vec::new(), Folders::default(), cx)
    });
    show(&shell, cx, &[20, 11]);
    host.take();
    shell.update(cx, |shell, cx| shell.close_tab(11, false, cx));
    assert_eq!(picks(&host), ["select 10"]);
}

#[gpui::test]
fn fast_repeated_close_waits_for_each_pick_and_skips_no_tab(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10, 11, 12]);
    show(&shell, cx, &[10, 11, 12]);
    host.take();
    shell.update(cx, |shell, cx| {
        shell.close_shown(cx);
        shell.close_shown(cx);
    });
    assert_eq!(host.take_edits(), ["close 12"]);
    assert_eq!(picks(&host), ["select 11"]);
    report(&shell, cx, Vec::new(), vec![10, 11]);
    show(&shell, cx, &[11]);
    assert_eq!(host.take_edits(), ["close 11"]);
    assert_eq!(picks(&host), ["select 10"]);
}

fn task_calls(host: &Recorder) -> Vec<String> {
    (host.take().into_iter())
        .filter(|call| call.starts_with("task "))
        .collect()
}

fn archived_task(agent: &str, home: u64) -> crate::agents::task::ArchivedTask {
    crate::agents::task::ArchivedTask {
        agent: agent.to_string().into(),
        home,
        title: "Museum hours".into(),
        asked: "Which museums open on Monday?".into(),
        dot: crate::agents::task::Dot::Done,
        about: "".into(),
        ended: 2000.,
        pages: "1 page".into(),
    }
}

#[gpui::test]
fn clear_archive_clears_and_redoes_only_this_profiles_archive(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10]);
    shell.update(cx, |shell, cx| {
        let tasks = vec![
            archived_task("here", 2),
            archived_task("there", 3),
            archived_task("nowhere", 0),
        ];
        shell.set_archived_tasks(tasks, cx);
        shell.clear_archive(cx);
    });
    let cleared = host.take_edits();
    assert_eq!(cleared.len(), 1);
    assert!(cleared[0].starts_with("archive clear 1 as "), "{cleared:?}");
    assert_eq!(task_calls(&host), ["task here Delete"]);
    assert!(undo(&shell, cx));
    assert_eq!(host.take_edits().len(), 1);
    assert_eq!(task_calls(&host), ["task here Undelete"]);
    assert!(redo(&shell, cx));
    let again = host.take_edits();
    assert!(again[0].starts_with("archive clear 1 as "), "{again:?}");
    assert_eq!(task_calls(&host), ["task here Delete"]);
}

#[gpui::test]
fn an_engine_that_clears_every_profiles_archive_clears_nothing(cx: &mut TestAppContext) {
    let (shell, host) = plain(cx, vec![10]);
    host.whole_archive_only.set(true);
    shell.update(cx, |shell, cx| {
        shell.set_archived_tasks(vec![archived_task("here", 2)], cx);
        shell.clear_archive(cx);
    });
    assert!(host.take_edits().is_empty());
    assert!(task_calls(&host).is_empty());
    assert_eq!(
        host.toasts.borrow().as_slice(),
        ["This engine can’t clear one profile’s archive. Nothing was cleared."]
    );
    assert!(!undo(&shell, cx));
}
