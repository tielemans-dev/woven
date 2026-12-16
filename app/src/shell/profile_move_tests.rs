use std::{collections::HashMap, rc::Rc};

use gpui::{AppContext, Entity, TestAppContext};

use crate::shell::{Command, Folders, Page, Shell, Split, recorder::Recorder};

type Entry = (
    u64,
    gpui::SharedString,
    Option<u32>,
    u64,
    gpui::SharedString,
    gpui::SharedString,
    gpui::SharedString,
);

fn space(id: u64, name: &str, profile: u64) -> Entry {
    (
        id,
        name.to_string().into(),
        None,
        profile,
        "".into(),
        "".into(),
        "".into(),
    )
}

fn window(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_profiles(
            vec![
                (1, "Default".into()),
                (2, "Work".into()),
                (3, "Spare".into()),
            ],
            cx,
        );
        shell.set_spaces(
            vec![space(1, "One", 1), space(2, "Two", 1), space(3, "Three", 2)],
            cx,
        );
        shell.set_space(1, cx);
        let (folders, splits) = (Folders::default(), Vec::new());
        shell.set_tabs(1, vec![10, 11], vec![12, 13], splits, folders, cx);
        for tab in [10, 11, 12, 13] {
            let url = format!("https://{tab}.test/").into();
            let page = Page {
                url,
                ..Page::default()
            };
            shell.set_page(tab, page, cx);
        }
    });
    host.take_edits();
    (shell, host)
}

fn land(shell: &Entity<Shell>, cx: &mut TestAppContext, spaces: Vec<Entry>) {
    shell.update(cx, |shell, cx| shell.set_spaces(spaces, cx));
}

#[gpui::test]
fn profiles_menu_visits_a_space_without_moving_the_current_one(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    host.shown.take();
    shell.update(cx, |shell, cx| {
        shell.switch_profile(1, cx);
        shell.switch_profile(999, cx);
        assert!(host.shown.borrow().is_empty());
        shell.switch_profile(2, cx);
        assert_eq!(host.shown.take(), [3]);
        shell.switch_profile(3, cx);
        assert_eq!(host.shown.take(), [7]);
        shell.private = true;
        shell.switch_profile(2, cx);
        shell.add_profile(cx);
        assert!(host.shown.borrow().is_empty() && host.told.borrow().is_empty());
    });
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn adding_a_profile_opens_a_new_space_and_refuses_a_stale_dialog(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    host.shown.take();
    shell.update(cx, |shell, cx| shell.add_profile(cx));
    let accept = host.told_action.take().unwrap();
    cx.update(|cx| accept(vec!["Studio".into()], cx));
    assert_eq!(host.take_edits(), ["create profile Studio"]);
    assert_eq!(host.shown.take(), [7]);
    shell.update(cx, |shell, cx| {
        shell.add_profile(cx);
        shell.set_space(3, cx);
    });
    let stale = host.told_action.take().unwrap();
    cx.update(|cx| stale(vec!["Studio 2".into()], cx));
    assert!(host.take_edits().is_empty() && host.shown.borrow().is_empty());
}

#[gpui::test]
fn a_space_with_tabs_moves_to_another_profile_and_undo_moves_it_back(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.run(Command::ChangeProfile(Some(2)), "menu", cx)
    });
    assert_eq!(host.take_edits(), ["space 1 profile 2"]);
    assert_eq!(
        host.undo_toasts.borrow().as_slice(),
        ["Space Moved to Profile"]
    );
    land(
        &shell,
        cx,
        vec![space(1, "One", 2), space(2, "Two", 1), space(3, "Three", 2)],
    );
    shell.update(cx, |shell, cx| {
        assert_eq!(shell.spaces[0].pinned, [10, 11]);
        assert_eq!(shell.spaces[0].today, [12, 13]);
        assert!(shell.undo(cx));
    });
    assert_eq!(host.take_edits(), ["space 1 profile 1"]);
    land(
        &shell,
        cx,
        vec![space(1, "One", 1), space(2, "Two", 1), space(3, "Three", 2)],
    );
    shell.update(cx, |shell, cx| assert!(shell.redo(cx)));
    assert_eq!(host.take_edits(), ["space 1 profile 2"]);
}

#[gpui::test]
fn a_space_moves_with_its_folders_splits_and_pins_in_one_step_and_undo_too(
    cx: &mut TestAppContext,
) {
    let (shell, host) = window(cx);
    let folders = |reading: u64, inside: u64| Folders {
        folders: HashMap::from([(reading, ("Reading".into(), true))]),
        parents: HashMap::from([(inside, reading)]),
        ..Default::default()
    };
    let split = |tabs: Vec<u64>| Split {
        tabs,
        ..Default::default()
    };
    shell.update(cx, |shell, cx| {
        shell.set_favorites(vec![(30, 1)], cx);
        shell.set_tabs(
            1,
            vec![10, 5, 11],
            vec![12, 13],
            vec![split(vec![12, 13])],
            folders(5, 11),
            cx,
        );
    });
    host.take_edits();
    shell.update(cx, |shell, cx| {
        shell.run(Command::ChangeProfile(Some(2)), "menu", cx)
    });
    assert_eq!(host.take_edits(), ["space 1 profile 2"]);

    land(
        &shell,
        cx,
        vec![space(1, "One", 2), space(2, "Two", 1), space(3, "Three", 2)],
    );
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            vec![40, 5, 41],
            vec![42, 43],
            vec![split(vec![42, 43])],
            folders(5, 41),
            cx,
        );
        let moved = &shell.spaces[0];
        assert_eq!(moved.profile, 2);
        assert_eq!(moved.pinned, [40, 5, 41]);
        assert_eq!(moved.today, [42, 43]);
        assert!(moved.is_folder(5));
        assert_eq!(moved.folder_of(41), 5);
        assert_eq!(moved.splits[0].tabs, [42, 43]);
        assert_eq!(shell.all_favorites, [30]);
        assert!(shell.undo(cx));
    });
    assert_eq!(
        host.take_edits(),
        ["space 1 profile 1"],
        "undo moves the Space back whole, not tab by tab"
    );
}

#[gpui::test]
fn a_space_the_core_keeps_says_so_and_leaves_nothing_to_undo(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    host.keeps_spaces.set(true);
    shell.update(cx, |shell, cx| {
        shell.run(Command::ChangeProfile(Some(2)), "menu", cx)
    });
    assert!(host.take_edits().is_empty());
    let (message, detail, _) = host.confirming.borrow_mut().take().expect("it says why");
    assert_eq!(message, "“One” couldn't move to the “Work” profile");
    assert_eq!(detail, "It stays in “Default”, with its tabs.");
    assert!(host.undo_toasts.borrow().is_empty());
    shell.update(cx, |shell, cx| assert!(!shell.undo(cx)));
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn an_undo_the_core_refuses_says_so_and_leaves_nothing_to_redo(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.run(Command::ChangeProfile(Some(2)), "menu", cx)
    });
    assert_eq!(host.take_edits(), ["space 1 profile 2"]);
    land(
        &shell,
        cx,
        vec![space(1, "One", 2), space(2, "Two", 1), space(3, "Three", 2)],
    );
    host.keeps_spaces.set(true);
    shell.update(cx, |shell, cx| shell.undo(cx));
    let (message, _, _) = host.confirming.borrow_mut().take().expect("it says why");
    assert_eq!(message, "“One” couldn't move to the “Default” profile");
    host.keeps_spaces.set(false);
    shell.update(cx, |shell, cx| assert!(!shell.redo(cx)));
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn moving_a_space_with_tabs_asks_first_when_the_owner_wants_asking(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    host.warn_profiles.set(true);
    shell.update(cx, |shell, cx| {
        shell.run(Command::ChangeProfile(Some(2)), "menu", cx)
    });
    assert!(host.take_edits().is_empty(), "moved before it was asked");
    let (message, _, confirmed) = host.confirming.borrow_mut().take().expect("it asks");
    assert_eq!(message, "Move this Space to the “Work” profile?");
    cx.update(|cx| confirmed(cx));
    assert_eq!(host.take_edits(), ["space 1 profile 2"]);
}

#[gpui::test]
fn an_agents_hidden_space_is_never_moved(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    let hidden: Entry = (
        9,
        "Claude".into(),
        None,
        1,
        "".into(),
        "claude-code".into(),
        "".into(),
    );
    land(
        &shell,
        cx,
        vec![
            space(1, "One", 1),
            space(2, "Two", 1),
            space(3, "Three", 2),
            hidden,
        ],
    );
    shell.update(cx, |shell, cx| {
        shell.space = 9;
        shell.run(Command::ChangeProfile(Some(2)), "menu", cx)
    });
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn a_tab_moved_to_another_profiles_space_is_undone(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| shell.send_to_space(12, 3, false, cx));
    assert_eq!(host.take_edits(), ["space 12 3"]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            1,
            vec![10, 11],
            vec![13],
            Vec::new(),
            Folders::default(),
            cx,
        );
        shell.set_tabs(3, Vec::new(), vec![20], Vec::new(), Folders::default(), cx);
        let page = Page {
            url: "https://12.test/".into(),
            ..Page::default()
        };
        shell.set_page(20, page, cx);
        assert!(shell.undo(cx));
    });
    assert_eq!(host.take_edits(), ["space 20 1"]);
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            3,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Folders::default(),
            cx,
        );
        shell.set_tabs(
            1,
            vec![10, 11],
            vec![21, 13],
            Vec::new(),
            Folders::default(),
            cx,
        );
        let page = Page {
            url: "https://12.test/".into(),
            ..Page::default()
        };
        shell.set_page(21, page, cx);
        assert!(shell.redo(cx));
    });
    assert_eq!(host.take_edits(), ["space 21 3"]);
}

fn answer(cx: &mut TestAppContext, host: &Recorder, option: usize) -> Vec<gpui::SharedString> {
    let (_, choice) = host.told_choice.borrow_mut().take().expect("it offers");
    choice.chosen.set(option);
    let options = choice.options.clone();
    let told = host.told_action.borrow_mut().take().expect("its action");
    cx.update(|cx| told(Vec::new(), cx));
    options
}

#[gpui::test]
fn deleting_a_profile_with_spaces_offers_to_move_them_and_waits_for_them_to_leave(
    cx: &mut TestAppContext,
) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(Some(2)), "menu", cx)
    });
    assert_eq!(
        host.told.take(),
        ["Delete the “Work” profile?: Delete Profile / Cancel / "]
    );
    let options = answer(cx, &host, 0);
    assert_eq!(
        options,
        ["Move to “Default”", "Move to “Spare”", "Delete them"]
    );
    assert_eq!(host.take_edits(), ["space 3 profile 1"]);
    land(
        &shell,
        cx,
        vec![space(1, "One", 1), space(2, "Two", 1), space(3, "Three", 1)],
    );
    assert_eq!(host.take_edits(), ["delete profile 2"]);
}

#[gpui::test]
fn deleting_a_profile_can_delete_its_spaces_instead(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(Some(1)), "menu", cx)
    });
    let (message, _, _) = host.confirming.borrow_mut().take().expect("it says why");
    assert_eq!(message, "The “Default” profile can't be deleted");
    host.take_edits();

    land(
        &shell,
        cx,
        vec![space(1, "One", 2), space(2, "Two", 2), space(3, "Three", 2)],
    );
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(Some(2)), "menu", cx)
    });
    let options = answer(cx, &host, 1);
    assert_eq!(options, ["Move to “Default”", "Move to “Spare”"]);
    assert_eq!(
        host.take_edits(),
        [
            "space 1 profile 3",
            "space 2 profile 3",
            "space 3 profile 3"
        ]
    );

    land(
        &shell,
        cx,
        vec![space(1, "One", 1), space(2, "Two", 2), space(3, "Three", 2)],
    );
    host.take_edits();
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(Some(2)), "menu", cx)
    });
    let options = answer(cx, &host, 2);
    assert_eq!(options.last().map(|each| &**each), Some("Delete them"));
    assert_eq!(host.take_edits(), ["delete space 2", "delete space 3"]);
    land(&shell, cx, vec![space(1, "One", 1)]);
    assert_eq!(host.take_edits(), ["delete profile 2"]);
}

#[gpui::test]
fn an_empty_profile_is_deleted_after_asking_and_the_last_one_never(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(Some(3)), "menu", cx)
    });
    let (message, _, confirmed) = host.confirming.borrow_mut().take().expect("it asks");
    assert_eq!(message, "Delete the “Spare” profile?");
    assert!(host.take_edits().is_empty(), "deleted before it was asked");
    cx.update(|cx| confirmed(cx));
    assert_eq!(host.take_edits(), ["delete profile 3"]);

    shell.update(cx, |shell, cx| {
        shell.set_profiles(vec![(2, "Work".into())], cx);
        shell.run(Command::DeleteProfile(Some(2)), "menu", cx)
    });
    let (message, why, _) = host.confirming.borrow_mut().take().expect("it says why");
    assert_eq!(message, "The “Work” profile can't be deleted");
    assert_eq!(why, "The last profile can't be deleted.");
    assert!(host.take_edits().is_empty());
}

#[gpui::test]
fn delete_profile_is_in_the_space_menu_for_the_spaces_profile(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    shell.update(cx, |shell, cx| shell.set_space(3, cx));
    let item = crate::menu_bar_items::change_profile(
        host.menu_bar.borrow().profiles.as_ref().expect("profiles"),
    );
    let gpui::MenuItem::Submenu(menu) = item else {
        panic!("Change Profile isn't a submenu");
    };
    let names: Vec<String> = (menu.items.iter())
        .filter_map(|item| match item {
            gpui::MenuItem::Action { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect();
    assert!(
        names.iter().any(|name| name == "Delete Profile…"),
        "{names:?}"
    );
    host.take_edits();
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(None), "menu", cx)
    });
    let told = host.told.take();
    assert_eq!(
        told,
        ["Delete the “Work” profile?: Delete Profile / Cancel / "]
    );
}

#[gpui::test]
fn a_profile_whose_space_the_core_keeps_is_not_deleted(cx: &mut TestAppContext) {
    let (shell, host) = window(cx);
    host.keeps_spaces.set(true);
    shell.update(cx, |shell, cx| {
        shell.run(Command::DeleteProfile(Some(2)), "menu", cx)
    });
    answer(cx, &host, 0);
    let (message, detail, _) = host.confirming.borrow_mut().take().expect("it says why");
    assert_eq!(message, "The “Work” profile wasn't deleted");
    assert_eq!(
        detail,
        "“Three” couldn't move to the “Default” profile, so “Work” stays with it."
    );
    land(
        &shell,
        cx,
        vec![space(1, "One", 1), space(2, "Two", 1), space(3, "Three", 1)],
    );
    assert!(
        !host
            .take_edits()
            .iter()
            .any(|edit| edit.starts_with("delete profile")),
        "the profile was deleted with its Space still in it"
    );
}
