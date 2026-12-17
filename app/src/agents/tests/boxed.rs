use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::kept::{Run, after, beside};
use super::*;
use crate::agents::access::ACCESS_ACTION;
use crate::agents::files::Given;
use crate::agents::runner::{self, Cli, Out};
use crate::agents::task::boxed::{LEFT_RUNNING_LOGGED, PutUp, ended_left_logged};
use crate::agents::task::ilo::{IloKind, IloLine, LeftOut, NotGiven};
use crate::agents::task::{Line, State};
use crate::agents::tier::{self, Tier};
use crate::agents::wall::leftovers::{SweepFailed, Swept};
use crate::agents::wall::{Granted, Unavailable, Wall, WallFor, WallRefused};

const ASKED: &str = "Find two seats to Lisbon for Saturday";

#[derive(Default)]
struct Boxes {
    asked: Rc<RefCell<Vec<(String, String, bool)>>>,
    homes: Rc<RefCell<Vec<(PathBuf, Option<PathBuf>)>>>,
    refuses: Rc<Cell<bool>>,
}

impl Boxes {
    fn maker(&self) -> PutUp {
        let (asked, refuses) = (self.asked.clone(), self.refuses.clone());
        let homes = self.homes.clone();
        Rc::new(move |wall: &WallFor| {
            assert!(
                wall.task_dir.is_dir(),
                "the run's folder is made before its box"
            );
            assert!(
                wall.config.parent().is_some_and(Path::is_dir),
                "and its config's"
            );
            let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
            let each = (name(wall.task_dir), name(wall.config), wall.keeps);
            asked.borrow_mut().push(each);
            let home = (
                wall.cli_home.to_path_buf(),
                wall.claude_config.map(Path::to_path_buf),
            );
            homes.borrow_mut().push(home);
            match refuses.get() {
                true => Err(WallRefused::Failed("refused in a test".into())),
                false => Ok(Wall::for_test(None)),
            }
        })
    }

    fn asked(&self) -> Vec<(String, String, bool)> {
        self.asked.borrow().clone()
    }
}

fn folder() -> Given {
    Given {
        folder: Some(Granted::for_test()),
        attached: None,
    }
}

const FOLDER: &str = "folder";

fn started(name: &str, files: Given, cx: &mut TestAppContext) -> (Run, Boxes, String) {
    let (run, boxes) = (Run::new(name, cx), Boxes::default());
    (run.agents).update(cx, |agents, _| {
        agents.tasks.files = files;
        agents.tasks.box_available = Some(Ok(()));
        agents.tasks.wall = Some(boxes.maker());
    });
    let agent = run.start(Cli::Claude, cx);
    (run, boxes, agent)
}

fn set(run: &Run, agent: &str, tier: Tier, cx: &mut TestAppContext) {
    (run.agents).update(cx, |agents, cx| agents.set_tier(agent, tier, cx));
}

fn run_of(run: &Run, agent: &str, cx: &mut TestAppContext) -> u32 {
    (run.agents).read_with(cx, |agents, _| agents.run_of(agent))
}

fn lines(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<IloKind> {
    (run.talk(agent, cx).lines.into_iter())
        .filter_map(|line| match line {
            Line::Ilo(IloLine { kind, settled, .. }) => {
                assert!(settled, "{kind:?}");
                Some(kind)
            }
            _ => None,
        })
        .collect()
}

fn logged(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
    (run.agents).read_with(cx, |agents, _| {
        let mut changes: Vec<String> = (agents.activity(agent))
            .filter(|entry| entry.action.as_ref() == ACCESS_ACTION)
            .map(|entry| entry.target.to_string())
            .collect();
        changes.reverse();
        changes
    })
}

pub(super) fn sent(run: &Run, to: usize, count: usize) -> Vec<String> {
    let path = beside(&run.program, &format!("in.{to}"));
    for _ in 0..500 {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.lines().count() >= count && text.ends_with('\n') {
            let message = |line: &str| {
                let message: Value = serde_json::from_str(line).unwrap();
                message["message"]["content"].as_str().unwrap().to_string()
            };
            return text.lines().map(message).collect();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("run {to} wasn't sent {count} messages");
}

fn why_failed(run: &Run, agent: &str, cx: &mut TestAppContext) -> String {
    match run.state(agent, cx) {
        State::Failed { why, .. } => why.to_string(),
        state => panic!("{state:?}"),
    }
}

fn boxed(args: &[String]) -> bool {
    after(args, "--settings").is_some()
}

fn ran(run: &Run, at: usize) -> bool {
    beside(&run.program, &format!("args.{at}")).exists()
}

#[gpui::test]
fn every_claude_code_run_starts_in_its_box_and_keeps_its_conversation(cx: &mut TestAppContext) {
    for (name, files) in [("plain", Given::default()), ("files", folder())] {
        let (run, boxes, agent) = started(name, files, cx);
        let (args, first) = run.ran(1);
        assert!(boxed(&args), "{args:?}");
        assert!(first.contains(ASKED), "{first}");
        let id = (run.agents).read_with(cx, |agents, _| {
            agents.tasks.kept.of(&agent).expect("kept").id.clone()
        });
        assert_eq!(after(&args, "--session-id"), Some(id.as_str()));
        let config = format!("{agent}.json");
        assert_eq!(boxes.asked(), [(id.as_str().into(), config, true)]);
    }
}

#[gpui::test]
fn a_boxed_runs_home_is_wovens_and_its_conversation_is_kept_there(cx: &mut TestAppContext) {
    let (run, boxes, _) = started("home", Given::default(), cx);
    let (args, _) = run.ran(1);
    assert!(boxed(&args), "{args:?}");
    let ours = crate::agents::wall::claude_home();
    let user = crate::agents::clients::home().join(".claude");
    let homes = boxes.homes.borrow().clone();
    assert_eq!(homes, [(ours.clone(), Some(ours.join(".claude.json")))]);
    assert!(!ours.starts_with(&user));
}

#[gpui::test]
fn a_box_that_rose_says_so_in_the_dev_log(cx: &mut TestAppContext) {
    let (run, _, agent) = started("risen", Given::default(), cx);
    run.ran(1);
    crate::heard::listen();
    run.said(&agent, Out::Walled(Ok(())), cx);
    let heard = crate::heard::take();
    assert_eq!(heard, [format!("browser: task {agent} is boxed in")]);
    assert_eq!(run.state(&agent, cx), State::Working);
}

#[gpui::test]
fn a_change_of_level_ends_nothing(cx: &mut TestAppContext) {
    let (run, boxes, agent) = started("level", folder(), cx);
    run.ran(1);
    let before = run_of(&run, &agent, cx);
    set(&run, &agent, Tier::Full, cx);
    set(&run, &agent, Tier::Look, cx);
    assert_eq!(boxes.asked().len(), 1);
    assert_eq!(run_of(&run, &agent, cx), before);
    assert!(!ran(&run, 2), "a second run started");
    let told = sent(&run, 1, 3);
    assert_eq!(told[1], tier::changed_turn(Tier::Work, Tier::Full));
    assert_eq!(told[2], tier::changed_turn(Tier::Full, Tier::Look));
    assert_eq!(run.state(&agent, cx), State::Working);
}

#[gpui::test]
fn a_box_that_isnt_put_up_fails_the_run_and_starts_nothing(cx: &mut TestAppContext) {
    let (run, boxes) = (Run::new("refused", cx), Boxes::default());
    boxes.refuses.set(true);
    (run.agents).update(cx, |agents, _| {
        agents.tasks.box_available = Some(Ok(()));
        agents.tasks.wall = Some(boxes.maker());
    });
    let agent = run.start(Cli::Claude, cx);
    assert_eq!(boxes.asked().len(), 1);
    assert!(!ran(&run, 1), "it started outside its box");
    assert_eq!(why_failed(&run, &agent, cx), "Claude couldn't start.");
}

#[gpui::test]
fn a_box_past_the_launchers_room_fails_the_run_with_the_cards_line(cx: &mut TestAppContext) {
    use crate::agents::wall::rules::{ABOVE_MAX, above_of};
    let run = Run::new("past-room", cx);
    let deep = PathBuf::from(format!("/{}", "a".repeat(ABOVE_MAX)));
    let why = above_of(&[deep]).unwrap_err().to_string();
    let put_up: PutUp = Rc::new(move |_: &WallFor| Err(WallRefused::Failed(why.clone())));
    (run.agents).update(cx, |agents, _| {
        agents.tasks.box_available = Some(Ok(()));
        agents.tasks.wall = Some(put_up);
    });
    let agent = run.start(Cli::Claude, cx);
    assert!(!ran(&run, 1), "it started outside its box");
    assert_eq!(why_failed(&run, &agent, cx), "Claude couldn't start.");
}

#[gpui::test]
fn a_box_the_system_refuses_fails_the_run(cx: &mut TestAppContext) {
    let (run, boxes, agent) = started("system-no", Given::default(), cx);
    run.ran(1);
    let refused = WallRefused::Failed("refused in a test".into());
    run.said(&agent, Out::Walled(Err(refused)), cx);
    assert_eq!(why_failed(&run, &agent, cx), "Claude couldn't start.");
    assert_eq!(boxes.asked().len(), 1);
    assert!(!ran(&run, 2), "it started again");
}

#[gpui::test]
fn where_there_is_no_box_claude_code_never_starts(cx: &mut TestAppContext) {
    let (run, boxes) = (Run::new("no-box", cx), Boxes::default());
    use crate::agents::task::local::RunnerAccess;
    run.agents.update(cx, |agents, cx| {
        agents.tasks.trust_fixture = false;
        agents.tasks.box_available = Some(Err(Unavailable::NotBuilt));
        agents.tasks.wall = Some(boxes.maker());
        assert_eq!(agents.runner_access(Cli::Claude), RunnerAccess::Unavailable);
        assert!(agents.runner_candidate(Cli::Claude).is_none());
        assert!(agents.ask_agents().is_empty());
        assert!(
            agents
                .start_task(Cli::Claude, ASKED, None, 1, Tier::Full, cx)
                .is_none()
        );
        assert!(agents.tasks.tasks.is_empty());
        assert_eq!(agents.runner_access(Cli::Agy), RunnerAccess::NeedsTrust);
    });
    assert!(!ran(&run, 1));
    assert!(boxes.asked().is_empty());
}

#[gpui::test]
fn an_unboxed_command_requires_separate_revocable_trust_even_at_full_access(
    cx: &mut TestAppContext,
) {
    use crate::agents::task::local::RunnerAccess;
    let (run, boxes) = (Run::new("no-sandbox", cx), Boxes::default());
    let cli = Cli::Claude;
    run.agents.update(cx, |agents, cx| {
        agents.tasks.trust_fixture = false;
        agents.tasks.box_available = Some(Err(Unavailable::NoSandbox));
        agents.tasks.wall = Some(boxes.maker());
        assert_eq!(agents.runner_access(cli), RunnerAccess::NeedsTrust);
        assert!(agents.ask_agents().is_empty());
        assert!(
            agents
                .start_task(cli, ASKED, None, 1, Tier::Full, cx)
                .is_none()
        );
        assert!(agents.tasks.tasks.is_empty());
        assert!(!ran(&run, 1));
        let candidate = agents.runner_candidate(cli).unwrap();
        assert_eq!(candidate.path(), run.program);
        assert!(!agents.trust_runner(Cli::Agy, &candidate, cx));
        run.configs
            .looked
            .lock()
            .unwrap()
            .push((cli, agents.tasks.found[&cli].clone()));
        assert!(agents.trust_runner(cli, &candidate, cx));
    });
    cx.run_until_parked();
    let agent = run.start(cli, cx);
    let (args, _) = run.ran(1);
    assert!(!boxed(&args), "{args:?}");
    assert!(boxes.asked().is_empty());
    run.agents.update(cx, |agents, cx| {
        assert_eq!(agents.runner_access(cli), RunnerAccess::Trusted);
        let token = agents.task(&agent).unwrap().token().to_owned();
        let pending = agents.tasks.trust[&cli].clone();
        agents.look_up_assistant(cli, cx);
        agents.revoke_runner(cli, cx);
        assert!(!pending.active());
        assert_ne!(token, agents.task(&agent).unwrap().token());
        agents.set_tier(&agent, Tier::Full, cx);
        assert!(!agents.command_allowed(cli));
        assert!(
            agents
                .start_task(cli, ASKED, None, 1, Tier::Full, cx)
                .is_none()
        );
    });
    cx.run_until_parked();
    run.agents.read_with(cx, |agents, _| {
        assert!(agents.ask_agents().is_empty());
        assert_eq!(agents.runner_access(cli), RunnerAccess::NeedsTrust);
        assert_ne!(agents.task(&agent).unwrap().state, State::Working);
    });
    assert!(!ran(&run, 2));
}

fn in_use(run: &Run, cx: &mut TestAppContext) -> Vec<(String, String)> {
    (run.agents).read_with(cx, |agents, _| {
        (agents.folders_in_use().into_iter())
            .map(|held| (held.folder.to_string(), held.agent.to_string()))
            .collect()
    })
}

#[gpui::test]
fn idle_tabs_wait_for_questions_messages_and_downloads_and_skip_private_tasks(
    cx: &mut TestAppContext,
) {
    use crate::agents::task::Queued;
    let (run, _, id) = started("idle-tabs", Given::default(), cx);
    let history = || {
        run.browser
            .working
            .borrow()
            .iter()
            .map(|(_, working)| *working)
            .collect::<Vec<_>>()
    };
    run.agents.update(cx, |a, _| {
        let task = a.task_mut(&id).unwrap();
        task.private = true;
        a.sync_tab_cleanup();
        assert!(history().is_empty());
        a.task_mut(&id).unwrap().private = false;
        a.sync_tab_cleanup();
        a.sync_tab_cleanup();
        assert_eq!(history(), [true]);
        a.task_mut(&id).unwrap().state = State::Asking {
            question: "Which page?".into(),
            answers: Vec::new(),
        };
        a.sync_tab_cleanup();
        let task = a.task_mut(&id).unwrap();
        task.state = State::Stopped;
        task.queued.push(Queued {
            text: "Resume".into(),
            pictures: Vec::new(),
            pages: Vec::new(),
        });
        a.sync_tab_cleanup();
        a.task_mut(&id).unwrap().queued.clear();
        a.own_downloads.insert(99, (format!("{id}-1"), 10));
        a.sync_tab_cleanup();
        assert_eq!(history(), [true]);
        a.own_downloads.clear();
        a.sync_tab_cleanup();
        a.sync_tab_cleanup();
        assert_eq!(history(), [true, false]);
        a.task_mut(&id).unwrap().state = State::Working;
        a.sync_tab_cleanup();
        assert_eq!(history(), [true, false, true]);
    });
}

#[gpui::test]
fn a_revoked_folder_goes_at_once_and_only_the_conversation_names_it(cx: &mut TestAppContext) {
    use crate::agents::task::revoke::REVOKED_LOGGED;
    let (run, boxes, agent) = started("revoke", folder(), cx);
    run.ran(1);
    let before = run_of(&run, &agent, cx);
    assert_eq!(in_use(&run, cx), [(FOLDER.to_string(), agent.clone())]);
    (run.agents).update(cx, |agents, cx| agents.revoke_folder(&agent, cx));
    assert_eq!(in_use(&run, cx), []);
    let told = crate::agents::task::revoke::revoked_told(true, false);
    assert_eq!(sent(&run, 1, 2)[1], told);
    assert_eq!(run_of(&run, &agent, cx), before);
    assert_eq!(boxes.asked().len(), 1);
    let revoked = IloKind::Revoked {
        folder: FOLDER.into(),
    };
    assert_eq!(lines(&run, &agent, cx), [revoked]);
    let started = tier::started_logged(Tier::default(), Default::default());
    assert_eq!(logged(&run, &agent, cx), [started.as_str(), REVOKED_LOGGED]);
    (run.agents).update(cx, |agents, cx| agents.revoke_folder(&agent, cx));
    assert_eq!(lines(&run, &agent, cx).len(), 1);
}

#[gpui::test]
fn the_reply_fields_revoke_takes_the_folder_and_its_chip(cx: &mut TestAppContext) {
    use crate::agents::task::TaskAction;
    let (run, _, agent) = started("reply-revoke", folder(), cx);
    run.ran(1);
    let shown = |run: &Run, cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, cx| {
            agents.conversation(&agent, cx).and_then(|talk| talk.folder)
        })
    };
    assert_eq!(shown(&run, cx).as_deref(), Some(FOLDER));
    (run.agents).update(cx, |agents, cx| {
        agents.task_action(&agent, TaskAction::RevokeFolder, cx)
    });
    assert_eq!(in_use(&run, cx), []);
    assert_eq!(shown(&run, cx), None, "the chip outlived the folder");
}

#[gpui::test]
fn a_folders_name_is_in_ilos_line_and_nowhere_else(cx: &mut TestAppContext) {
    use crate::agents::files::Picked;
    use crate::agents::task::Start;
    use crate::needs_you::{self, Host, Notify};
    #[derive(Default)]
    struct Posted(RefCell<Vec<String>>);
    impl Host for Posted {
        fn badge(&self, _: usize) {}
        fn active(&self) -> bool {
            false
        }
        fn key_space(&self, _: &gpui::App) -> Option<u64> {
            None
        }
        fn notify(&self, _: u64, title: &str, body: &str) {
            self.0.borrow_mut().push(format!("{title}\n{body}"));
        }
    }
    const NAME: &str = "Saffron ledger";
    let named = || Some(Granted::named_for_test(NAME));
    let names = |text: &str| text.contains(NAME) || text.contains("nonexistent");
    let posted = Rc::new(Posted::default());

    type Makes = fn(&Run, &Boxes, &mut TestAppContext) -> (String, Option<IloKind>);
    let cases: [(&str, Makes); 3] = [
        ("named-not-given", |run, _, cx| {
            (run.agents).update(cx, |agents, _| agents.tasks.files_available = true);
            let start = Start {
                pictures: Vec::new(),
                tier: Tier::default(),
                model: None,
                effort: None,
                speed: None,
                pages: Vec::new(),
                files: Picked {
                    pages: Vec::new(),
                    files: Vec::new(),
                    folder: Some(Granted::named_for_test(NAME)),
                },
                tabs: Default::default(),
            };
            let agent = (run.agents)
                .update(cx, |agents, cx| {
                    agents.start_task(Cli::Claude, ASKED, None, 1, start, cx)
                })
                .expect("started");
            run.ran(1);
            let line = IloKind::StartedWithout {
                folder: NAME.into(),
                why: NotGiven::Gone,
            };
            (agent, Some(line))
        }),
        ("named-revoked", |run, _, cx| {
            let agent = run.start(Cli::Claude, cx);
            run.ran(1);
            (run.agents).update(cx, |agents, cx| agents.revoke_folder(&agent, cx));
            let line = IloKind::Revoked {
                folder: NAME.into(),
            };
            (agent, Some(line))
        }),
        ("named-refused", |run, boxes, cx| {
            boxes.refuses.set(true);
            (run.start(Cli::Claude, cx), None)
        }),
    ];
    let mut notified = 0;
    for (name, makes) in cases {
        cx.update(|cx| needs_you::open(posted.clone(), cx));
        crate::heard::listen();
        let (run, boxes) = (Run::new(name, cx), Boxes::default());
        (run.agents).update(cx, |agents, _| {
            agents.tasks.files.folder = named();
            agents.tasks.box_available = Some(Ok(()));
            agents.tasks.wall = Some(boxes.maker());
        });
        let (agent, line) = makes(&run, &boxes, cx);
        assert_eq!(boxes.asked().len(), 1, "{name}");

        let said = run.talk(&agent, cx).lines;
        let held: Vec<&Line> = (said.iter())
            .filter(|line| names(&format!("{line:?}")))
            .collect();
        match &line {
            Some(line) => assert!(
                matches!(held[..], [Line::Ilo(IloLine { kind, .. })] if kind == line),
                "{name}: {held:?}"
            ),
            None => assert!(held.is_empty(), "{name}: {held:?}"),
        }

        let mut words: Vec<String> = Vec::new();
        let mut follow = |cx: &mut TestAppContext| {
            let cards = (run.agents).read_with(cx, |agents, cx| agents.shown_cards(cx));
            cx.update(|cx| needs_you::follow(&cards, Notify::Away, cx));
            format!("{cards:?}")
        };
        words.push(follow(cx));
        let works = run.state(&agent, cx) == State::Working;
        assert_eq!(works, line.is_some(), "{name}");
        if works {
            run.finish(&agent, cx);
            words.push(follow(cx));
        }
        (run.agents).update(cx, |agents, cx| {
            words.push(format!("{:?}", agents.status()));
            words.push(format!("{:?}", agents.question()));
            agents.connect(Client::ClaudeCode, cx);
        });
        cx.run_until_parked();
        let before = words.len();
        for client in [agent.as_str(), "claude-code"] {
            for tool in tools::names(client) {
                if let Ok(answer) = call(&run.agents, client, &tool, json!({}), cx).try_recv() {
                    words.push(answer.text);
                }
            }
        }
        assert!(words.len() > before + 10, "{name}: few tools answered");
        cx.run_until_parked();
        let browser = &run.browser;
        words.push(format!("{:?}", browser.made.borrow()));
        words.push(format!("{:?}", browser.navigated.borrow()));
        words.push(format!("{:?}", browser.checked.borrow()));
        words.push(format!("{:?}", browser.sign_in_pages.borrow()));
        (run.agents).update(cx, |agents, cx| {
            words.extend(agents.activity(&agent).map(|entry| format!("{entry:?}")));
            words.push(format!("{:?}", agents.take_ended(cx)));
            agents.save();
        });
        words.extend(run.files().into_iter().map(|(_, text)| text));
        let heard = crate::heard::take();
        assert!(!heard.is_empty(), "{name}: the dev log was never heard");
        words.extend(heard);
        let posted = posted.0.borrow();
        assert_eq!(posted.len() > notified, works, "{name}: {posted:?}");
        words.extend(posted[notified..].iter().cloned());
        notified = posted.len();
        for word in &words {
            assert!(!names(word), "{name}: {word}");
        }
    }
    assert_eq!(notified, 2);
}

#[test]
fn a_revoked_folders_assistant_is_told_the_leads_words_alone() {
    use crate::agents::task::revoke::revoked_told;
    const REST: &str = "You can no longer read or change anything in it. Don't try to reach it \
                        another way: carry on with the rest, and say what you couldn't finish. \
                        Only the user can give a task a folder.";
    const STILL: &str = " The files attached to this task are still there.";
    let user = format!("The user revoked this task's folder. {REST}");
    let ilo = format!(
        "{} revoked this task's folder. {REST}",
        env!("PRODUCT_NAME")
    );
    let forms = [
        (revoked_told(true, false), user.clone()),
        (revoked_told(true, true), format!("{user}{STILL}")),
        (revoked_told(false, false), ilo.clone()),
        (revoked_told(false, true), format!("{ilo}{STILL}")),
    ];
    for (told, text) in &forms {
        assert_eq!(told, text);
        assert!(
            !told.contains('/') && !told.contains('\\'),
            "a path in {told:?}"
        );
        assert!(
            !told.contains('\u{201c}') && !told.contains('"'),
            "a name in {told:?}"
        );
        for why in ["moved", "renamed", "deleted", "ejected", "because"] {
            assert!(!told.contains(why), "a reason in {told:?}");
        }
    }
}

#[gpui::test]
fn files_ilo_couldnt_copy_are_said_and_the_start_counts_them(cx: &mut TestAppContext) {
    use crate::agents::files::Picked;
    use crate::agents::task::{AskedOn, Start};
    let run = Run::new("not-copied", cx);
    (run.agents).update(cx, |agents, _| agents.tasks.files_available = true);
    let missing = std::env::temp_dir().join("ilo-test-no-such-dir/seats.pdf");
    let start = Start {
        pictures: Vec::new(),
        tier: Tier::default(),
        model: None,
        effort: None,
        speed: None,
        pages: Vec::new(),
        files: Picked {
            pages: Vec::new(),
            files: vec![missing],
            folder: None,
        },
        tabs: Default::default(),
    };
    let page = Some(AskedOn {
        url: "https://www.example.com/trains".into(),
        title: "Trains to Lisbon".into(),
    });
    let agent = (run.agents)
        .update(cx, |agents, cx| {
            agents.start_task(Cli::Claude, ASKED, page, 1, start, cx)
        })
        .expect("started");
    cx.run_until_parked();
    run.ran(1);
    let left = LeftOut::File("seats.pdf".into());
    assert_eq!(lines(&run, &agent, cx), [IloKind::NotCopied { left }]);
    let with = tier::StartedWith {
        files: 1,
        left_out: true,
        ..Default::default()
    };
    let started = tier::started_logged(Tier::default(), with);
    assert_eq!(
        started,
        "Started at Work on pages · 1 file · files left out"
    );
    assert_eq!(logged(&run, &agent, cx), [started]);
}

#[gpui::test]
fn a_folder_ilo_doesnt_give_starts_the_task_without_it_and_says_why(cx: &mut TestAppContext) {
    use crate::agents::files::Picked;
    use crate::agents::task::Start;
    type Folder = fn(&Run, &mut TestAppContext) -> Granted;
    let cases: [(&str, Folder, NotGiven); 2] = [
        (
            "gone",
            |_, _| Granted::named_for_test("Kept elsewhere"),
            NotGiven::Gone,
        ),
        (
            "never",
            |run, cx| {
                let tasks = (run.agents).read_with(cx, |agents, _| agents.tasks_dir());
                let folder = tasks.join("Kept elsewhere");
                std::fs::create_dir_all(&folder).unwrap();
                Granted::at_for_test(folder.canonicalize().unwrap())
            },
            NotGiven::Never,
        ),
    ];
    for (name, folder, why) in cases {
        let (run, boxes) = (Run::new(name, cx), Boxes::default());
        (run.agents).update(cx, |agents, _| {
            agents.tasks.files_available = true;
            agents.tasks.box_available = Some(Ok(()));
            agents.tasks.wall = Some(boxes.maker());
        });
        let start = Start {
            pictures: Vec::new(),
            tier: Tier::default(),
            model: None,
            effort: None,
            speed: None,
            pages: Vec::new(),
            files: Picked {
                pages: Vec::new(),
                files: Vec::new(),
                folder: Some(folder(&run, cx)),
            },
            tabs: Default::default(),
        };
        let agent = (run.agents)
            .update(cx, |agents, cx| {
                agents.start_task(Cli::Claude, ASKED, None, 1, start, cx)
            })
            .expect("started");
        let (args, _) = run.ran(1);
        assert!(boxed(&args), "{name}: {args:?}");
        let given = (run.agents).read_with(cx, |agents, _| {
            agents.task(&agent).map(|task| task.files.folder.is_some())
        });
        assert_eq!(given, Some(false), "{name}");
        let line = IloKind::StartedWithout {
            folder: "Kept elsewhere".into(),
            why,
        };
        assert_eq!(lines(&run, &agent, cx), [line], "{name}");
    }
}

fn swept(
    run: &Run,
    agent: &str,
    at: u32,
    answer: Result<Swept, SweepFailed>,
    cx: &mut TestAppContext,
) {
    let event = runner::Event {
        agent: agent.to_string(),
        run: at,
        out: Out::Swept(answer),
    };
    (run.agents).update(cx, |agents, cx| agents.task_said(event, cx));
}

#[gpui::test]
fn a_sweep_that_couldnt_end_everything_is_in_the_log(cx: &mut TestAppContext) {
    let (run, _, agent) = started("swept", Given::default(), cx);
    run.ran(1);
    let now = run_of(&run, &agent, cx);
    let before = logged(&run, &agent, cx);
    (run.agents).update(cx, |agents, _| {
        agents.task_mut(&agent).unwrap().ran_boxed = vec![(now - 1, None), (now, None)];
    });
    swept(&run, &agent, now - 1, Err(SweepFailed::Cap), cx);
    swept(&run, &agent, now - 1, Err(SweepFailed::Cap), cx);
    swept(&run, &agent, now, Ok(Swept::default()), cx);
    swept(&run, &agent, now + 1, Err(SweepFailed::Unlisted), cx);
    let mut after = before;
    after.push(LEFT_RUNNING_LOGGED.into());
    assert_eq!(logged(&run, &agent, cx), after);
    let left = (run.agents).read_with(cx, |agents, _| agents.task(&agent).unwrap().ran_boxed.len());
    assert_eq!(left, 0);
    assert_eq!(run_of(&run, &agent, cx), now);
    assert_eq!(run.state(&agent, cx), State::Working);
}

#[gpui::test]
fn a_later_launch_that_ends_what_a_kept_task_left_says_so_on_it(cx: &mut TestAppContext) {
    const PLACE: &str = "0123456789abcdef";
    let run = Run::new("ended-left", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let at = run_of(&run, &agent, cx);
    (run.agents).update(cx, |agents, _| {
        agents.task_mut(&agent).unwrap().ran_boxed = vec![(at, Some(PLACE.into()))];
    });
    swept(&run, &agent, at, Err(SweepFailed::Cap), cx);
    let left = (run.agents).read_with(cx, |agents, _| {
        agents.tasks.kept.of(&agent).unwrap().left.clone()
    });
    assert_eq!(left, [PLACE]);
    run.finish(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.end_tasks(false, cx));

    let next = Run::again(run.profile.clone(), run.program.clone(), cx);
    let past = (next.agents).read_with(cx, |agents, _| {
        agents.tasks.kept.listed().next().unwrap().to_string()
    });
    assert!(!next.ilo_lines(&past, cx).contains(&IloKind::EndedLeft));
    (next.agents).update(cx, |agents, cx| {
        agents.tasks.kept_taken = false;
        let clean = vec![(PLACE.to_string(), 2), ("fedcba9876543210".to_string(), 3)];
        agents.came_clean(clean, cx);
    });
    assert!(!next.ilo_lines(&past, cx).contains(&IloKind::EndedLeft));
    (next.agents).update(cx, |agents, cx| agents.take_old_kept(cx));
    let ended: Vec<_> = (next.ilo_lines(&past, cx).into_iter())
        .filter(|line| *line == IloKind::EndedLeft)
        .collect();
    assert_eq!(ended, [IloKind::EndedLeft]);
    assert_eq!(logged(&next, &past, cx), [ended_left_logged(2)]);
    let left = (next.agents).read_with(cx, |agents, _| {
        agents.tasks.kept.of(&past).unwrap().left.clone()
    });
    assert!(left.is_empty(), "{left:?}");

    (next.agents).update(cx, |agents, cx| {
        let record = agents.tasks.kept.of_mut(&past).unwrap();
        record.left.push(PLACE.into());
        agents.came_clean(vec![(PLACE.to_string(), 0), (PLACE.to_string(), 4)], cx);
    });
    assert_eq!(logged(&next, &past, cx), [ended_left_logged(2)]);
    let left = (next.agents).read_with(cx, |agents, _| {
        agents.tasks.kept.of(&past).unwrap().left.clone()
    });
    assert!(left.is_empty(), "{left:?}");
}

#[cfg(not(any(windows, target_os = "macos")))]
mod added;
