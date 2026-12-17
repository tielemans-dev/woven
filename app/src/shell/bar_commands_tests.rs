use std::rc::Rc;

use gpui::{AppContext, Entity, TestAppContext};

use crate::shell::commands::{ShellHandle, bar_commands};
use crate::shell::{Command, Folders, Page, Shell, recorder::Recorder};

fn window(cx: &mut TestAppContext, today: &[u64]) -> (Entity<Shell>, Rc<Recorder>) {
    let host = Rc::new(Recorder::default());
    let shell = cx.new(|cx| Shell::new(host.clone(), cx));
    shell.update(cx, |shell, cx| {
        shell.set_profiles(vec![(0, "Default".into())], cx);
        let space = (1, "Work".into(), None, 0, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
        shell.set_space(1, cx);
        let (pinned, folders) = (Vec::new(), Folders::default());
        shell.set_tabs(1, pinned, today.to_vec(), Vec::new(), folders, cx);
        for &tab in today {
            let url = format!("https://{tab}.test/").into();
            shell.set_page(
                tab,
                Page {
                    url,
                    ..Page::default()
                },
                cx,
            );
        }
        if let Some(&tab) = today.first() {
            shell.set_selected(tab, cx);
        }
    });
    cx.update(|cx| cx.set_global(ShellHandle(shell.downgrade())));
    (shell, host)
}

fn listed(cx: &mut TestAppContext, typed: &str, commands: &[Command]) -> Vec<String> {
    let found = cx.update(|cx| bar_commands(typed, cx));
    (found.iter())
        .filter(|row| commands.contains(&row.command))
        .map(|row| match &row.shortcut {
            Some(key) => format!("{} {key}", row.name),
            None => row.name.to_string(),
        })
        .collect()
}

#[gpui::test]
fn mute_all_tabs_mutes_them_and_unmute_all_is_its_way_back(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, &[1, 2]);
    let all = [Command::MuteAll(true), Command::MuteAll(false)];
    assert_eq!(listed(cx, "all tabs", &all), ["Mute All Tabs"]);
    shell.update(cx, |shell, cx| {
        shell.run(Command::MuteAll(true), "command bar", cx)
    });
    let mut muted = host.muted.take();
    muted.sort();
    assert_eq!(muted, [(1, true), (2, true)]);
    shell.update(cx, |shell, cx| {
        let url = "https://1.test/".into();
        shell.set_page(
            1,
            Page {
                url,
                muted: true,
                ..Page::default()
            },
            cx,
        );
    });
    assert_eq!(
        listed(cx, "all tabs", &all),
        ["Mute All Tabs", "Unmute All Tabs"]
    );
    shell.update(cx, |shell, cx| {
        shell.run(Command::MuteAll(false), "command bar", cx)
    });
    assert_eq!(host.muted.take(), [(1, false)]);
}

#[gpui::test]
fn enter_full_screen_reads_exit_in_full_screen(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, &[1]);
    let full = [Command::ToggleFullScreen];
    let shortcut = if super::keys::OFF_THE_MAC {
        String::new()
    } else {
        format!(" {}", crate::shell::keystroke_label("ctrl-cmd-f"))
    };
    assert_eq!(
        listed(cx, "toggle", &full),
        [format!("Enter Full Screen{shortcut}")]
    );
    shell.update(cx, |shell, cx| {
        shell.run(Command::ToggleFullScreen, "command bar", cx)
    });
    assert!(host.take().contains(&"toggle full screen".to_owned()));
    shell.update(cx, |shell, _| shell.full_screen = true);
    assert_eq!(
        listed(cx, "full screen", &full),
        [format!("Exit Full Screen{shortcut}")]
    );
}

#[gpui::test]
fn exit_leaves_full_screen_and_shows_escape(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, &[1]);
    assert!(
        listed(cx, "exit", &[Command::Exit]).is_empty(),
        "Exit listed out of full screen"
    );
    shell.update(cx, |shell, _| shell.full_screen = true);
    let escape = crate::shell::keystroke_label("escape");
    assert_eq!(
        listed(cx, "exit", &[Command::Exit]),
        [format!("Exit {escape}")]
    );
    host.take();
    shell.update(cx, |shell, cx| shell.run(Command::Exit, "command bar", cx));
    assert!(host.take().contains(&"toggle full screen".to_owned()));
}

#[gpui::test]
fn new_profile_asks_its_name_in_any_space(cx: &mut TestAppContext) {
    let profile = [Command::ChangeProfile(None)];
    let (shell, host) = window(cx, &[1]);
    assert_eq!(
        listed(cx, "new profile", &profile),
        ["New Profile"],
        "not listed with a tab in the Space"
    );
    shell.update(cx, |shell, cx| {
        shell.run(Command::ChangeProfile(None), "command bar", cx)
    });
    assert_eq!(
        host.told.take().len(),
        1,
        "New Profile didn't ask for the name"
    );
}

fn reopen_dimmed(host: &Recorder) -> bool {
    let bar = host.menu_bar.borrow().clone();
    let file = crate::menu_bar_items::menus(&bar, None, None, false, true, true)
        .into_iter()
        .find(|menu| menu.name == "File")
        .expect("no File menu");
    (file.items.iter())
        .find_map(|item| match item {
            gpui::MenuItem::Action {
                action, disabled, ..
            } => (action
                .as_any()
                .downcast_ref::<crate::shell::commands::Run>())
            .filter(|run| run.0 == Command::ReopenClosedTab)
            .map(|_| *disabled),
            _ => None,
        })
        .expect("File has no Reopen Closed Tab")
}

const REOPEN: [Command; 1] = [Command::ReopenClosedTab];

#[gpui::test]
fn reopen_closed_tab_is_in_file_while_something_is_closed(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, &[1]);
    shell.update(cx, |shell, cx| shell.refresh_menus(cx));
    assert!(!reopen_dimmed(&host), "dimmed with a tab to reopen");
}

#[gpui::test]
fn reopen_closed_tab_is_dimmed_in_file_while_nothing_is(cx: &mut TestAppContext) {
    let (shell, host) = window(cx, &[1]);
    host.nothing_closed.set(true);
    shell.update(cx, |shell, cx| shell.refresh_menus(cx));
    assert!(reopen_dimmed(&host), "not dimmed with nothing to reopen");
}

#[gpui::test]
fn reopen_closed_tab_is_listed_while_something_is_closed(cx: &mut TestAppContext) {
    let (_shell, _) = window(cx, &[1]);
    assert_eq!(listed(cx, "reopen", &REOPEN).len(), 1);
}

#[gpui::test]
fn reopen_closed_tab_leaves_the_bar_while_nothing_is_closed(cx: &mut TestAppContext) {
    let (_shell, host) = window(cx, &[1]);
    host.nothing_closed.set(true);
    assert!(
        listed(cx, "reopen", &REOPEN).is_empty(),
        "listed with nothing to reopen"
    );
    host.nothing_closed.set(false);
    assert_eq!(listed(cx, "reopen", &REOPEN).len(), 1);
}
