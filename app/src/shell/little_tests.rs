use std::rc::Rc;

use gpui::{AppContext, Entity, TestAppContext};

use crate::shell::{Command, Folders, Page, Shell, recorder::Recorder};

fn main_window(cx: &mut TestAppContext, host: &Rc<Recorder>) -> Entity<Shell> {
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![
                (1, "One".into(), Some(7), 1, "".into(), "".into(), "".into()),
                (2, "Two".into(), None, 1, "".into(), "".into(), "".into()),
            ],
            cx,
        );
        shell.set_space(1, cx);
    });
    shell
}

fn little(cx: &mut TestAppContext, url: &str) -> (Entity<Shell>, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let main = main_window(cx, &host);
    let shell = cx.new(|cx| Shell::little_window(host.clone(), 9, 1, 1, Some(&main), cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        shell.set_page(
            10,
            Page {
                url: url.to_string().into(),
                ..Page::default()
            },
            cx,
        );
    });
    host.take();
    (shell, host)
}

fn run(shell: &Entity<Shell>, cx: &mut TestAppContext, command: Command, from: &str) {
    shell.update(cx, |shell, cx| shell.run(command, from, cx));
}

#[gpui::test]
fn it_takes_its_spaces_look_and_has_no_sidebar(cx: &mut TestAppContext) {
    let (shell, _) = little(cx, "https://example.com/");
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.little(), Some(1));
        assert!(shell.sidebar_hidden);
        let own: Vec<_> = (shell.spaces.iter())
            .map(|space| (space.id, space.name.to_string(), space.color))
            .collect();
        assert_eq!(own, [(9, "One".to_string(), Some(7))]);
    });
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![
                (1, "Uno".into(), Some(3), 1, "".into(), "".into(), "".into()),
                (2, "Two".into(), None, 1, "".into(), "".into(), "".into()),
            ],
            cx,
        )
    });
    shell.read_with(cx, |shell, _| {
        let own = &shell.spaces[0];
        let look = (shell.spaces.len(), own.id, own.name.as_ref(), own.color);
        assert_eq!(look, (1, 9, "Uno", Some(3)));
    });
}

#[gpui::test]
fn command_w_closes_the_window_not_the_tab(cx: &mut TestAppContext) {
    let (shell, host) = little(cx, "https://example.com/");
    run(&shell, cx, Command::CloseTab, "ui");
    assert_eq!(host.take(), ["close window"]);
}

#[gpui::test]
fn an_unused_escape_closes_it_unless_the_page_is_loading(cx: &mut TestAppContext) {
    let (shell, host) = little(cx, "https://example.com/");
    shell.update(cx, |shell, cx| {
        let page = Page {
            url: "https://example.com/".into(),
            loading: true,
            ..Page::default()
        };
        shell.set_page(10, page, cx);
    });
    assert!(!shell.update(cx, |shell, cx| shell.escape_unused(cx)));
    shell.update(cx, |shell, cx| {
        shell.set_page(
            10,
            Page {
                url: "https://example.com/".into(),
                ..Page::default()
            },
            cx,
        )
    });
    run(&shell, cx, Command::Stop, "page");
    assert_eq!(host.take(), ["close window"]);
}

#[gpui::test]
fn an_escape_in_another_window_is_the_pages(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let main = main_window(cx, &host);
    host.take();
    assert!(!main.update(cx, |shell, cx| shell.escape_unused(cx)));
    assert!(host.take().is_empty());
}

#[gpui::test]
fn the_sidebar_spaces_and_split_view_are_left_out(cx: &mut TestAppContext) {
    let (shell, host) = little(cx, "https://example.com/");
    for command in [
        Command::ToggleSidebar,
        Command::NewSpace,
        Command::NextSpace,
        Command::AddSplit,
        Command::ViewLibrary,
        Command::NewTab,
        Command::ReopenClosedTab,
    ] {
        shell.read_with(cx, |shell, _| {
            assert!(!shell.offers(command), "{command:?}")
        });
        run(&shell, cx, command, "ui");
    }
    assert!(host.take().is_empty());
    shell.read_with(cx, |shell, _| assert!(shell.sidebar_hidden));
}

#[gpui::test]
fn command_o_moves_the_page_to_its_space_in_the_main_window(cx: &mut TestAppContext) {
    let (shell, host) = little(cx, "https://example.com/");
    shell.read_with(cx, |shell, _| {
        assert!(shell.offers(Command::OpenInMainWindow))
    });
    run(&shell, cx, Command::OpenInMainWindow, "ui");
    assert_eq!(host.take(), ["open in main window 10 1"]);
}

#[gpui::test]
fn it_turns_its_pages_developer_mode_off_and_on(cx: &mut TestAppContext) {
    let (shell, host) = little(cx, "https://example.com/");
    shell.read_with(cx, |shell, _| {
        assert!(shell.offers(Command::ToggleDeveloperMode))
    });
    run(&shell, cx, Command::ToggleDeveloperMode, "command bar");
    assert_eq!(host.take(), ["developer mode 10 true"]);
}

#[gpui::test]
fn open_in_main_window_is_little_ilos_alone(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let main = main_window(cx, &host);
    host.take();
    main.read_with(cx, |shell, _| {
        assert!(!shell.offers(Command::OpenInMainWindow))
    });
    run(&main, cx, Command::OpenInMainWindow, "ui");
    assert!(host.take().is_empty());
}

#[gpui::test]
fn a_new_little_window_is_for_the_space_it_came_from(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let main = main_window(cx, &host);
    main.update(cx, |shell, cx| shell.set_space(2, cx));
    host.take();
    run(&main, cx, Command::NewLittleWindow, "ui");
    assert_eq!(host.take(), ["new little window 2"]);
    let (shell, host) = little(cx, "https://example.com/");
    run(&shell, cx, Command::NewLittleWindow, "ui");
    assert_eq!(host.take(), ["new little window 1"]);
}

#[test]
fn its_keys_are_option_command_n_and_command_o() {
    let keys = crate::shell::UserKeys::default();
    assert_eq!(
        keys.command_for("alt-cmd-n", true),
        Some(Command::NewLittleWindow)
    );
    assert_eq!(keys.command_for("cmd-o", true), None);
    assert_eq!(
        keys.command_for("cmd-o", false),
        Some(Command::OpenInMainWindow)
    );
}

#[gpui::test]
fn its_bar_picks_the_pages_profile_once_there_are_two(cx: &mut TestAppContext) {
    use gpui::{Modifiers, point, px};

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::little_window(browser, 9, 1, 1, None, cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://example.com/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
        shell.set_profiles(vec![(1, "Default".into())], cx);
    });
    cx.run_until_parked();
    let picker = shell.read_with(cx, |shell, cx| shell.little_end(cx).profile);
    let click = |cx: &mut gpui::VisualTestContext| {
        cx.simulate_click(picker, Modifiers::none());
        cx.run_until_parked();
    };
    click(cx);
    assert!(
        host.menus.borrow().is_empty(),
        "a profile menu with one profile"
    );

    shell.update(cx, |shell, cx| {
        shell.set_profiles(vec![(1, "Default".into()), (5, "Work".into())], cx)
    });
    cx.run_until_parked();
    host.take();
    click(cx);
    let menu = host.menus.borrow().last().cloned().unwrap_or_default();
    assert_eq!(menu, [("Default".into(), true), ("Work".into(), true)]);
    assert_eq!(
        host.menu_at.get(),
        Some(point(picker.x - px(16.), px(7.5 + 32. + 4.)))
    );
    let checked: Vec<bool> = host
        .entries
        .borrow()
        .iter()
        .map(|entry| entry.checked)
        .collect();
    assert_eq!(checked, [true, false]);
    cx.update(|_, cx| host.choose("Work", cx));
    assert_eq!(
        host.take().last().map(String::as_str),
        Some("little profile 5 https://example.com/")
    );
}

#[gpui::test]
fn its_bar_has_the_picker_from_the_start(cx: &mut TestAppContext) {
    use gpui::Modifiers;

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| {
        let from = cx.new(|cx| {
            let mut from = Shell::new(browser.clone(), cx);
            from.profiles = vec![(1, "Default".into()), (5, "Work".into())];
            from
        });
        Shell::little_window(browser, 9, 1, 1, Some(&from), cx)
    });
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://example.com/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
    });
    cx.run_until_parked();
    let picker = shell.read_with(cx, |shell, cx| shell.little_end(cx).profile);
    cx.simulate_click(picker, Modifiers::none());
    cx.run_until_parked();
    let menu = host.menus.borrow().last().cloned().unwrap_or_default();
    assert_eq!(menu, [("Default".into(), true), ("Work".into(), true)]);
}

#[gpui::test]
fn its_bar_is_the_headers_row(cx: &mut TestAppContext) {
    use gpui::{Modifiers, VisualTestContext, point, px};

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| {
        let main = cx.new(|cx| {
            let mut main = Shell::new(browser.clone(), cx);
            main.set_spaces(
                vec![
                    (1, "One".into(), Some(7), 1, "".into(), "".into(), "".into()),
                    (2, "Two".into(), None, 1, "".into(), "".into(), "".into()),
                ],
                cx,
            );
            main
        });
        Shell::little_window(browser, 9, 1, 1, Some(&main), cx)
    });
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://example.com/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
    });
    cx.run_until_parked();
    let width = cx.update(|window, _| f32::from(window.viewport_size().width));
    let (end, words) = shell.read_with(cx, |shell, cx| {
        (shell.little_end(cx), shell.little_open_words(cx))
    });
    assert_eq!(words, ("Open in One".into(), Some("⌘O".into())));
    let x = |at: gpui::Pixels| f32::from(at);
    assert_eq!(
        (x(end.chevron.left()), x(end.chevron.right())),
        (width - 32., width - 4.)
    );
    assert_eq!(
        (x(end.line), x(end.words.right())),
        (width - 33., width - 33.)
    );
    assert_eq!(x(end.copy.x), x(end.words.left()) - 2. - 16.);
    let row = 7.5 + 16.;
    let rest = |cx: &mut VisualTestContext, x: f32| {
        host.take();
        cx.simulate_mouse_move(point(px(x), px(row)), None, Modifiers::none());
        cx.run_until_parked();
        host.take()
            .into_iter()
            .filter(|call| call.starts_with("tooltip"))
            .collect::<Vec<_>>()
    };
    let click = |cx: &mut VisualTestContext, x: f32| {
        host.take();
        cx.simulate_click(point(px(x), px(row)), Modifiers::none());
        cx.run_until_parked();
        host.take()
    };
    let words_middle = x(end.words.center().x);
    assert_eq!(rest(cx, x(end.copy.x)), ["tooltip Copy URL ⇧⌘C"]);
    assert_eq!(rest(cx, words_middle), ["tooltip none"]);
    assert!(click(cx, x(end.copy.x)).contains(&"copy https://example.com/".to_string()));
    assert!(click(cx, words_middle).contains(&"open in main window 10 1".to_string()));
    click(cx, 77. + 16.);
    let field = host
        .command_bars
        .borrow()
        .last()
        .copied()
        .flatten()
        .expect("no field");
    assert_eq!(
        (f32::from(field.origin.x), f32::from(field.origin.y)),
        (77., 7.5)
    );
    assert!(f32::from(field.right()) < x(end.copy.x) - 16.);
}

#[gpui::test]
fn its_chevron_lists_the_users_spaces_to_send_the_page_to(cx: &mut TestAppContext) {
    use gpui::{Modifiers, point, px};

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| {
        let main = cx.new(|cx| {
            let mut main = Shell::new(browser.clone(), cx);
            main.set_spaces(
                vec![
                    (1, "One".into(), Some(7), 1, "".into(), "".into(), "".into()),
                    (
                        3,
                        "Agent".into(),
                        None,
                        1,
                        "".into(),
                        "claude".into(),
                        "".into(),
                    ),
                    (2, "Two".into(), None, 1, "".into(), "".into(), "".into()),
                    (4, "Work".into(), None, 5, "".into(), "".into(), "".into()),
                ],
                cx,
            );
            main.profiles = vec![(1, "Default".into()), (5, "Job".into())];
            main
        });
        Shell::little_window(browser, 9, 1, 1, Some(&main), cx)
    });
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://example.com/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
    });
    cx.run_until_parked();
    let end = shell.read_with(cx, |shell, cx| shell.little_end(cx));
    host.take();
    cx.simulate_click(end.chevron.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        host.take()
            .contains(&"spaces menu 1 One, 2 Two, 4 Work".to_string())
    );
    let menu = host.spaces_menus.borrow().last().copied().expect("no menu");
    let at = (menu.origin, menu.size.width, end.chevron.right());
    let width = shell.read_with(cx, |shell, _| shell.viewport.width);
    let right = width - px(8.);
    assert_eq!(
        at,
        (
            point(right - px(240.), px(7.5 + 32. + 4.)),
            px(240.),
            width - px(4.)
        )
    );

    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![
                (1, "One".into(), Some(7), 1, "".into(), "".into(), "".into()),
                (2, "Deux".into(), None, 1, "".into(), "".into(), "".into()),
            ],
            cx,
        )
    });
    cx.simulate_click(end.chevron.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        host.take()
            .contains(&"spaces menu 1 One, 2 Deux".to_string())
    );

    run(&shell, cx, Command::MoveToSpace(2), "command bar");
    assert_eq!(
        host.take().last().map(String::as_str),
        Some("open in main window 10 2")
    );
    shell.update(cx, |shell, cx| {
        shell.set_spaces(
            vec![
                (1, "One".into(), Some(7), 1, "".into(), "".into(), "".into()),
                (4, "Work".into(), None, 5, "".into(), "".into(), "".into()),
            ],
            cx,
        )
    });
    host.warn_profiles.set(true);
    run(&shell, cx, Command::MoveToSpace(4), "command bar");
    assert!(
        !host
            .take()
            .iter()
            .any(|call| call.starts_with("open in main window"))
    );
    let (message, _, confirmed) = host.confirming.borrow_mut().take().expect("no warning");
    assert_eq!(message, "Move this tab to the “Job” profile?");
    cx.update(|_, cx| confirmed(cx));
    assert_eq!(
        host.take().last().map(String::as_str),
        Some("open in main window 10 4")
    );
}

#[gpui::test]
fn its_keys_open_the_command_bar_inside_it(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::little_window(browser, 9, 1, 1, None, cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://example.com/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
    });
    cx.run_until_parked();
    let size = cx.update(|window, _| window.viewport_size());
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    for command in [Command::EditUrl, Command::NewTab] {
        host.take();
        shell.update(cx, |shell, cx| shell.run(command, "ui", cx));
        let bar = host
            .bars_in
            .borrow_mut()
            .pop()
            .expect("no bar inside the window");
        let bar_width = 500f32.min(width);
        let at = (
            f32::from(bar.origin.x),
            f32::from(bar.origin.y),
            f32::from(bar.size.width),
        );
        assert_eq!(
            at,
            ((width - bar_width) / 2., height * 0.333_333, bar_width)
        );
        assert_eq!(host.bar_edits.borrow_mut().pop(), Some(Some(10)));
        assert!(
            host.command_bars.borrow().is_empty(),
            "{command:?} opened over the title"
        );
    }
    shell.update(cx, |shell, cx| {
        shell.run(Command::EditUrl, "little bar", cx)
    });
    assert!(host.bars_in.borrow().is_empty());
    assert!(
        host.command_bars
            .borrow()
            .last()
            .copied()
            .flatten()
            .is_some()
    );
}

#[gpui::test]
fn with_no_page_its_keys_open_its_own_bar_inside_it(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::little_window(browser, 9, 1, 1, None, cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(
            9,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Folders::default(),
            cx,
        )
    });
    cx.run_until_parked();
    let resting = |shell: &Entity<Shell>, cx: &mut gpui::VisualTestContext| {
        shell.read_with(cx, |shell, _| (shell.selected, false))
    };
    assert_eq!(resting(&shell, cx), (0, false), "its card rests on a bar");
    for command in [Command::EditUrl, Command::NewTab] {
        host.take();
        shell.update(cx, |shell, cx| shell.run(command, "ui", cx));
        assert!(
            host.bars_in.borrow_mut().pop().is_some(),
            "{command:?} opened no bar inside the window"
        );
        assert!(
            host.command_bars.borrow().is_empty(),
            "{command:?} opened the bar over the title"
        );
    }
    cx.run_until_parked();
    assert_eq!(
        resting(&shell, cx),
        (0, false),
        "its card came to rest on a bar"
    );
}

#[gpui::test]
fn it_grows_in_from_its_first_frame_on_screen_once(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| {
        let main = cx.new(|cx| Shell::new(browser.clone(), cx));
        Shell::little_window(browser, 9, 1, 1, Some(&main), cx)
    });
    cx.run_until_parked();
    let drawn = |host: &Recorder| {
        host.take()
            .iter()
            .filter(|call| *call == "little drawn")
            .count()
    };
    assert_eq!(
        drawn(&host),
        1,
        "its first frame on screen didn't start its opening"
    );
    shell.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(drawn(&host), 0, "a later frame started its opening again");

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (_, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
    cx.run_until_parked();
    assert_eq!(drawn(&host), 0, "a regular window asked to grow in");
}

fn drawn_little(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut gpui::VisualTestContext, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::little_window(browser, 9, 1, 1, None, cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://signin.example/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
    });
    cx.run_until_parked();
    (shell, cx, host)
}

#[gpui::test]
fn a_question_hangs_under_the_bar_and_the_page_makes_room(cx: &mut TestAppContext) {
    use crate::shell::Question;
    use crate::tokens::shell::LITTLE_BAR;
    use gpui::px;

    let (shell, cx, _) = drawn_little(cx);
    let page_top = |cx: &mut gpui::VisualTestContext| {
        shell.update(cx, |shell, _| {
            let viewport = shell.viewport;
            shell.card_frames(viewport).0.top()
        })
    };
    assert_eq!(page_top(cx), px(LITTLE_BAR));
    shell.update(cx, |shell, cx| {
        let permissions = vec!["Access other apps and services on this device".into()];
        let question = Question {
            site: "signin.example".into(),
            permissions,
        };
        shell.set_question(10, Some(question), cx);
    });
    cx.run_until_parked();
    let card = shell.read_with(cx, |shell, _| shell.question_drawn.get());
    let card = card.expect("the question wasn't drawn");
    assert_eq!(card.top(), px(LITTLE_BAR + 1.), "it hangs from the bar");
    assert_eq!(
        page_top(cx),
        card.bottom() + px(crate::shell::CARD_INSET),
        "the page goes under it"
    );
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let laid = shell.read_with(cx, |shell, _| shell.page_laid.map(|(frame, _)| frame.top()));
    assert_eq!(
        laid,
        Some(card.bottom() + px(crate::shell::CARD_INSET)),
        "the core wasn't told to lay the page out under the question"
    );
    shell.update(cx, |shell, cx| shell.set_question(10, None, cx));
    cx.run_until_parked();
    assert_eq!(page_top(cx), px(LITTLE_BAR), "the page takes its room back");
}

#[gpui::test]
fn a_question_s_next_frame_asked_mid_update_still_makes_room(cx: &mut TestAppContext) {
    use crate::shell::Question;
    use gpui::{RequestFrameOptions, VisualContext as _, px};

    let (shell, cx, _) = drawn_little(cx);
    cx.set_app_active(Some(true));
    shell.update(cx, |shell, cx| {
        let question = Question {
            site: "signin.example".into(),
            permissions: vec!["Access other apps and services on this device".into()],
        };
        shell.set_question(10, Some(question), cx);
    });
    cx.run_until_parked();
    let card = shell.read_with(cx, |shell, _| shell.question_drawn.get());
    let card = card.expect("the question wasn't drawn");
    let platform = cx.test_window(cx.window_handle());
    shell.update(cx, |_, _| {
        platform.simulate_frame_request(RequestFrameOptions::default())
    });
    platform.simulate_frame_request(RequestFrameOptions::default());
    cx.run_until_parked();
    let laid = shell.read_with(cx, |shell, _| shell.page_laid.map(|(frame, _)| frame.top()));
    assert_eq!(
        laid,
        Some(card.bottom() + px(crate::shell::CARD_INSET)),
        "the page wasn't laid out under the question"
    );
}

#[gpui::test]
fn a_tab_sent_behind_asks_to_open_an_app_here(cx: &mut TestAppContext) {
    use crate::shell::{DialogKind, PageDialog};

    let (shell, cx, host) = drawn_little(cx);
    let dialog = |id: u64, kind: DialogKind| PageDialog {
        id,
        kind,
        title: "Open Handback?".into(),
        message: "".into(),
        text: "".into(),
        accept: "Open Handback".into(),
        cancel: "Cancel".into(),
        check: "".into(),
        username: "".into(),
        password: "".into(),
        filled: None,
    };
    let shown = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        host.take()
            .into_iter()
            .filter(|call| call.starts_with("page dialog"))
            .collect::<Vec<_>>()
    };
    shell.update(cx, |shell, cx| {
        shell.little_sent(11, cx);
        shell.set_page_dialog(11, Some(dialog(1, DialogKind::Alert)), cx);
    });
    assert_eq!(
        shown(cx),
        Vec::<String>::new(),
        "a sent tab's alert waits for it"
    );
    shell.update(cx, |shell, cx| {
        shell.set_page_dialog(11, Some(dialog(2, DialogKind::OpenApp)), cx)
    });
    assert_eq!(shown(cx), ["page dialog 11 2"]);
    shell.update(cx, |shell, cx| {
        shell.set_page_dialog(10, Some(dialog(3, DialogKind::Alert)), cx)
    });
    assert_eq!(
        shown(cx),
        ["page dialog 10 3"],
        "its own page's comes first"
    );
    shell.update(cx, |shell, cx| {
        shell.answer_page_dialog(10, 3, accept(), cx);
    });
    let after: Vec<String> = shown(cx);
    assert!(
        after.iter().any(|call| call == "page dialog 11 2"),
        "the sent tab's asks again once its page's is answered: {after:?}"
    );
    shell.update(cx, |shell, cx| {
        shell.answer_page_dialog(11, 2, accept(), cx)
    });
    let answered = host.take();
    assert!(
        answered
            .iter()
            .any(|call| call == "answer dialog 11 2 accept"),
        "Open answered the sent tab's page: {answered:?}"
    );
}

fn accept() -> crate::shell::PageReply {
    crate::shell::PageReply {
        accept: true,
        text: String::new(),
        password: String::new(),
        checked: false,
    }
}

#[gpui::test]
fn its_pinned_extensions_end_its_bars_title(cx: &mut TestAppContext) {
    use crate::shell::ExtensionAction;
    use crate::tokens::shell::URL_BUTTON_SIZE;

    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::little_window(browser, 9, 1, 1, None, cx));
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(640.)));
    let action = |id: &str| ExtensionAction {
        id: id.to_string().into(),
        title: id.to_string().into(),
        icon: None,
        badge: "".into(),
        badge_color: 0,
        enabled: true,
        pinned: true,
    };
    shell.update(cx, |shell, cx| {
        shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let url = "https://example.com/".into();
        shell.set_page(
            10,
            Page {
                url,
                ..Page::default()
            },
            cx,
        );
        shell.set_extension_actions(vec![action("guard"), action("notes")], cx);
    });
    cx.run_until_parked();
    let title = shell
        .read_with(cx, |shell, _| {
            shell.little.as_ref().and_then(|l| l.title.get())
        })
        .expect("the bar's title wasn't drawn");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.shown_actions()),
        (2, false)
    );
    host.take();
    shell.update(cx, |shell, cx| shell.run_extension("notes", cx));
    let size = URL_BUTTON_SIZE;
    let top = f32::from(title.top()) + (f32::from(title.size.height) - size) / 2.;
    let left = f32::from(title.right()) - size;
    assert_eq!(
        host.take(),
        [format!(
            "run extension notes from {left} {top} {size} {size}"
        )],
        "the last one's popup hangs from the title's end"
    );

    let many: Vec<_> = (0..40).map(|n| action(&format!("e{n}"))).collect();
    shell.update(cx, |shell, cx| shell.set_extension_actions(many, cx));
    cx.run_until_parked();
    let (shown, overflow) = shell.read_with(cx, |shell, _| shell.shown_actions());
    assert!(overflow && shown < 40, "{shown} shown, overflow {overflow}");
}

#[gpui::test]
fn its_bar_says_a_sign_in_page_is_closing(cx: &mut TestAppContext) {
    let url = "http://127.0.0.1:8976/callback?code=x";
    let (shell, host) = little(cx, url);
    let title = |shell: &Entity<Shell>, cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| {
            shell.little_bar_title(10, "127.0.0.1", url).to_string()
        })
    };
    let before = title(&shell, cx);
    shell.update(cx, |shell, cx| shell.set_little_closing(true, cx));
    let closing = title(&shell, cx);
    assert_eq!(closing, "Signed in, closing");
    shell.update(cx, |shell, cx| shell.set_little_closing(false, cx));
    assert_eq!(title(&shell, cx), before);
    assert!(host.take().is_empty());
}

#[gpui::test]
fn the_bar_opens_a_third_of_the_way_down_across_the_window(cx: &mut TestAppContext) {
    use crate::tokens::command_bar::{LITTLE_DOWN, LITTLE_WIDTH};
    use gpui::{px, size};

    let (shell, cx, _) = drawn_little(cx);
    let bar = shell.update(cx, |shell, _| {
        shell.viewport = size(px(900.), px(640.));
        shell.little_bar_bounds()
    });
    assert_eq!(bar.size.width, px(LITTLE_WIDTH));
    assert_eq!(bar.left(), px((900. - LITTLE_WIDTH) / 2.));
    assert!(
        (f32::from(bar.top()) - 640. * LITTLE_DOWN).abs() < 0.01,
        "its top is {:?}, not a third of 640",
        bar.top()
    );
    assert!(
        (640. * LITTLE_DOWN - 640. / 3.).abs() < 0.01,
        "the token isn't a third"
    );
}

fn asked(cx: &mut TestAppContext) -> (Entity<Shell>, &mut gpui::VisualTestContext, Rc<Recorder>) {
    use crate::shell::Question;
    let (shell, cx, host) = drawn_little(cx);
    cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));
    shell.update(cx, |shell, cx| {
        let question = Question {
            site: "signin.example".into(),
            permissions: vec!["Use your camera".into()],
        };
        shell.set_question(10, Some(question), cx);
    });
    cx.run_until_parked();
    host.take();
    (shell, cx, host)
}

fn answers(host: &Recorder) -> Vec<String> {
    (host.take().into_iter())
        .filter(|call| call.starts_with("answer "))
        .collect()
}

#[gpui::test]
fn the_question_takes_the_keyboard_only_after_its_guard(cx: &mut TestAppContext) {
    use crate::settling::SETTLING;
    let (shell, cx, host) = asked(cx);
    cx.simulate_keystrokes("tab enter");
    assert_eq!(shell.read_with(cx, |shell, _| shell.question_focus), None);
    assert_eq!(answers(&host), Vec::<String>::new());
    cx.executor().advance_clock(SETTLING);
    cx.simulate_keystrokes("tab");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.question_focus),
        Some(crate::shell::Answer::Block)
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(answers(&host), ["answer 10 Block"]);
}

#[gpui::test]
fn enter_with_nothing_focused_answers_nothing(cx: &mut TestAppContext) {
    use crate::settling::SETTLING;
    let (shell, cx, host) = asked(cx);
    cx.executor().advance_clock(SETTLING);
    cx.simulate_keystrokes("enter");
    assert_eq!(answers(&host), Vec::<String>::new());
    assert!(shell.read_with(cx, |shell, _| shell.question().is_some()));
}

#[gpui::test]
fn tab_walks_block_then_allow_then_back_out_and_enter_presses_the_focused_one(
    cx: &mut TestAppContext,
) {
    use crate::settling::SETTLING;
    use crate::shell::Answer;
    let (shell, cx, host) = asked(cx);
    cx.executor().advance_clock(SETTLING);
    let focus = |cx: &mut gpui::VisualTestContext| shell.read_with(cx, |s, _| s.question_focus);
    cx.simulate_keystrokes("tab");
    assert_eq!(focus(cx), Some(Answer::Block));
    cx.simulate_keystrokes("tab");
    assert_eq!(focus(cx), Some(Answer::Allow));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focus(cx), Some(Answer::Block));
    cx.simulate_keystrokes("tab tab");
    assert_eq!(focus(cx), None, "the ring leaves the card for the page");
    cx.simulate_keystrokes("enter");
    assert_eq!(answers(&host), Vec::<String>::new());
    cx.simulate_keystrokes("tab tab enter");
    assert_eq!(answers(&host), ["answer 10 Allow"]);
}

#[gpui::test]
fn escape_dismisses_even_inside_the_guard(cx: &mut TestAppContext) {
    let (shell, cx, host) = asked(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(answers(&host), ["answer 10 Dismiss"]);
    assert!(shell.read_with(cx, |shell, _| shell.question().is_none()));
}

#[gpui::test]
fn tabbing_out_of_a_focused_page_reaches_the_card_after_its_guard(cx: &mut TestAppContext) {
    use crate::settling::SETTLING;
    use crate::shell::Answer;
    let (shell, cx, host) = asked(cx);
    let leave = |cx: &mut gpui::VisualTestContext, reverse| {
        shell.update(cx, |shell, cx| shell.tab_focus_leaving(10, reverse, cx))
    };
    assert!(!leave(cx, false), "inside the guard the page keeps its tab");
    cx.executor().advance_clock(SETTLING);
    assert!(leave(cx, true));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.question_focus),
        Some(Answer::Allow)
    );
    assert!(host.take().iter().any(|call| call == "focus ui"));
    let escaped = shell.update(cx, |shell, cx| shell.question_key("escape", cx));
    assert!(escaped);
    assert_eq!(answers(&host), ["answer 10 Dismiss"]);
}

#[gpui::test]
fn a_regular_window_has_no_card_so_it_takes_no_keys(cx: &mut TestAppContext) {
    use crate::shell::Question;
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
    shell.update(cx, |shell, cx| {
        shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        shell.set_selected(10, cx);
        let permissions = vec!["Use your camera".into()];
        let question = Question {
            site: "a.example".into(),
            permissions,
        };
        shell.set_question(10, Some(question), cx);
        assert!(!shell.question_key("escape", cx));
    });
}
