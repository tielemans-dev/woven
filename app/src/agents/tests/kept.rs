#[cfg(unix)]
mod cards;
#[cfg(unix)]
pub(crate) mod past;
#[cfg(unix)]
mod projects;

use super::*;
use crate::agents::kept::{self, Id};
use crate::agents::ready::{Found, Ready};
use crate::agents::runner::{self, Cli, Out};
use crate::agents::task::ilo::{self, IloButton, IloKind, IloLine};
use crate::agents::task::{AskedOn, Conversation, Line, State, TaskAction, Word};
use crate::agents::tier::Tier;
use crate::product::PRODUCT;

#[cfg(unix)]
const STAND_IN: &str = r#"#!/bin/sh
if [ "$1" = purge ]; then
  printf '%s\n' "$@" >> "$0.purge"
  exit "$(cat "$0.code" 2>/dev/null || echo 0)"
fi
run=1
until mkdir "$0.run.$run" 2>/dev/null; do run=$((run + 1)); done
pwd > "$0.dir.$run"
printf '%s\n' "$@" > "$0.args.$run"
exec cat > "$0.in.$run"
"#;

#[cfg(unix)]
pub(super) struct Run {
    pub(super) agents: Entity<Agents>,
    pub(super) browser: Rc<Made>,
    pub(super) profile: PathBuf,
    pub(super) program: PathBuf,
    pub(super) configs: Arc<Configs>,
}

#[cfg(unix)]
impl Run {
    pub(super) fn new(name: &str, cx: &mut TestAppContext) -> Run {
        use std::os::unix::fs::PermissionsExt;
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let profile = std::env::temp_dir().join(format!(
            "ilo-kept-tasks-{}-{name}-{made}",
            std::process::id()
        ));
        _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(profile.join("bin")).unwrap();
        let profile = profile.canonicalize().unwrap();
        let program = profile.join("bin/claude");
        std::fs::write(&program, STAND_IN).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        for _ in 0..200 {
            match crate::child::command(&program)
                .stdin(std::process::Stdio::null())
                .status()
            {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                ran => {
                    ran.expect("the stand-in didn't run");
                    break;
                }
            }
        }
        for left in ["args", "dir", "in"] {
            std::fs::remove_file(beside(&program, &format!("{left}.1"))).unwrap();
        }
        std::fs::remove_dir(beside(&program, "run.1")).unwrap();
        Run::again(profile, program, cx)
    }

    pub(super) fn again(profile: PathBuf, program: PathBuf, cx: &mut TestAppContext) -> Run {
        cx.executor().allow_parking();
        let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
        let path = profile.join("agents.json");
        let agents = agents(&browser, &configs, Some(path.clone()), cx);
        let saved = std::fs::read_to_string(&path).unwrap_or_default();
        agents.update(cx, |agents, cx| {
            agents.load(&saved, cx);
            agents.set_threads(true, cx);
            for cli in Cli::ALL {
                let found = Found {
                    ready: Ready::SignedIn,
                    program: (cli == Cli::Claude).then(|| program.clone()),
                    ..Default::default()
                };
                agents.tasks.found.insert(cli, found);
            }
            agents.tasks.default = Some(Cli::Claude);
            agents.save();
        });
        Run {
            agents,
            browser,
            profile,
            program,
            configs,
        }
    }

    pub(super) fn start(&self, cli: Cli, cx: &mut TestAppContext) -> String {
        let page = Some(AskedOn {
            url: "https://www.example.com/trains".into(),
            title: "Trains to Lisbon".into(),
        });
        (self.agents)
            .update(cx, |agents, cx| {
                agents.start_task(
                    cli,
                    "Find two seats to Lisbon for Saturday",
                    page,
                    1,
                    Tier::default(),
                    cx,
                )
            })
            .expect("started")
    }

    pub(super) fn said(&self, agent: &str, out: Out, cx: &mut TestAppContext) {
        let event = runner::Event {
            agent: agent.into(),
            run: (self.agents).read_with(cx, |agents, _| agents.run_of(agent)),
            out,
        };
        (self.agents).update(cx, |agents, cx| agents.task_said(event, cx));
    }

    pub(super) fn finish(&self, agent: &str, cx: &mut TestAppContext) {
        self.said(agent, Out::Said("Two seats at 9:05, car 4.".into()), cx);
        self.said(agent, Out::Ended(None), cx);
        assert!(matches!(self.state(agent, cx), State::Done { .. }));
    }

    pub(super) fn state(&self, agent: &str, cx: &mut TestAppContext) -> State {
        (self.agents).read_with(cx, |agents, _| agents.task(agent).unwrap().state.clone())
    }

    pub(super) fn talk(&self, agent: &str, cx: &mut TestAppContext) -> Conversation {
        (self.agents)
            .read_with(cx, |agents, cx| agents.conversation(agent, cx))
            .expect("its conversation")
    }

    pub(super) fn ilo_lines(&self, agent: &str, cx: &mut TestAppContext) -> Vec<IloKind> {
        (self.talk(agent, cx).lines.iter())
            .filter_map(|line| match line {
                Line::Ilo(line) => Some(line.kind.clone()),
                _ => None,
            })
            .collect()
    }

    fn id(&self, agent: &str, cx: &mut TestAppContext) -> Id {
        (self.agents).read_with(cx, |agents, _| {
            (agents.tasks.kept.of(agent).expect("nothing kept"))
                .id
                .clone()
        })
    }

    pub(super) fn kept(&self, cx: &mut TestAppContext) -> (usize, usize) {
        self.agents.read_with(cx, |agents, _| agents.kept_tasks())
    }

    pub(super) fn ran(&self, run: usize) -> (Vec<String>, String) {
        let sent = wait_for(&beside(&self.program, &format!("in.{run}")));
        let args = std::fs::read_to_string(beside(&self.program, &format!("args.{run}"))).unwrap();
        let first: Value = serde_json::from_str(sent.lines().next().unwrap()).unwrap();
        let text = first["message"]["content"].as_str().unwrap().to_string();
        (args.lines().map(String::from).collect(), text)
    }

    fn ran_in(&self, run: usize) -> PathBuf {
        let dir = std::fs::read_to_string(beside(&self.program, &format!("dir.{run}"))).unwrap();
        PathBuf::from(dir.trim_end())
    }

    fn purged(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.run_until_parked();
        let asked = std::fs::read_to_string(beside(&self.program, "purge")).unwrap_or_default();
        asked.lines().map(String::from).collect()
    }

    fn folder(&self, id: &Id) -> PathBuf {
        kept::folder(&self.profile.join(kept::FOLDER), id)
    }

    pub(super) fn files(&self) -> Vec<(PathBuf, String)> {
        let (mut folders, mut files) = (vec![self.profile.clone()], Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if !path.starts_with(self.profile.join("bin")) {
                    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
                    files.push((path, text));
                }
            }
        }
        files
    }
}

#[cfg(unix)]
pub(super) fn beside(program: &std::path::Path, what: &str) -> PathBuf {
    PathBuf::from(format!("{}.{what}", program.display()))
}

#[cfg(unix)]
fn wait_for(path: &std::path::Path) -> String {
    for _ in 0..500 {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        if !text.is_empty() {
            return text;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{} stayed empty", path.display());
}

#[cfg(unix)]
pub(super) fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).map(String::as_str)
}

#[cfg(unix)]
#[gpui::test]
fn a_kept_task_runs_under_an_id_of_ilos_in_a_folder_of_its_own(cx: &mut TestAppContext) {
    let run = Run::new("kept", cx);
    let agent = run.start(Cli::Claude, cx);
    let (args, first) = run.ran(1);
    let id = run.id(&agent, cx);
    assert_eq!(after(&args, "--session-id"), Some(id.as_str()));
    assert!(!args.iter().any(|arg| arg == "--no-session-persistence"));
    assert!(!args.iter().any(|arg| arg == "--resume"));
    assert!(first.starts_with("Find two seats to Lisbon for Saturday"));
    assert_eq!(run.ran_in(1), run.folder(&id));
    assert_eq!(std::fs::read_dir(run.folder(&id)).unwrap().count(), 0);
    assert_eq!(run.kept(cx), (1, 0));
    let second = run.start(Cli::Claude, cx);
    run.ran(2);
    run.finish(&second, cx);
    assert_eq!(run.kept(cx), (2, 0));
}

#[cfg(unix)]
#[gpui::test]
fn a_reply_takes_an_ended_task_up_at_the_level_it_ended_at(cx: &mut TestAppContext) {
    let run = Run::new("resumed", cx);
    let agent = run.start(Cli::Claude, cx);
    let (new, _) = run.ran(1);
    let id = run.id(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.set_tier(&agent, Tier::Full, cx));
    run.finish(&agent, cx);
    run.said(&agent, Out::Gone(String::new()), cx);
    assert!(matches!(run.state(&agent, cx), State::Done { .. }));
    let reply = "Are there two together for Sunday too?";
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, reply, cx));

    let (resumed, first) = run.ran(2);
    assert_eq!(after(&resumed, "--resume"), Some(id.as_str()));
    assert_eq!(first, reply);
    assert_eq!(run.ran_in(2), run.folder(&id));
    let as_new: Vec<String> = (resumed.iter())
        .map(|arg| match arg.as_str() {
            "--resume" => "--session-id".to_string(),
            _ => arg.clone(),
        })
        .collect();
    assert_eq!(as_new, new);
    let tier = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| agents.task(&agent).unwrap().tier)
    };
    assert_eq!(tier(cx), Tier::Full);

    let talk = run.talk(&agent, cx);
    let at = (talk.lines.iter())
        .position(|line| matches!(line, Line::You(said, _) if said.as_ref() == reply))
        .expect("the reply");
    let answer = (talk.lines[..at].iter())
        .any(|line| matches!(line, Line::Said(said) if said.contains("9:05")));
    assert!(answer, "the first run's answer");
    let resumed = |kind: &IloKind| matches!(kind, IloKind::Resumed { .. });
    let lines = run.ilo_lines(&agent, cx);
    assert_eq!(lines.iter().filter(|kind| resumed(kind)).count(), 0);
    assert_eq!(run.state(&agent, cx), State::Working);
    assert_eq!(run.kept(cx), (1, 0), "a pick-up is the same conversation");
    let noted = log(&run.agents, &agent, cx);
    let resumes = (noted.iter()).filter(|(action, _, _)| action == "resumed");
    assert_eq!(resumes.count(), 1, "{noted:?}");
    run.finish(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And Monday?", cx));
    assert_eq!(run.state(&agent, cx), State::Working);
    assert_eq!(tier(cx), Tier::Full);
    let lines = run.ilo_lines(&agent, cx);
    assert_eq!(lines.iter().filter(|kind| resumed(kind)).count(), 0);
    assert_eq!(kept::comes_back(Tier::Look), Tier::Look);
}

#[cfg(unix)]
#[gpui::test]
fn a_level_picked_on_an_ended_task_is_the_one_its_reply_starts_at(cx: &mut TestAppContext) {
    let run = Run::new("picked", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&agent, cx);
    run.said(&agent, Out::Gone(String::new()), cx);
    assert!(matches!(run.state(&agent, cx), State::Done { .. }));
    let act = |action, cx: &mut TestAppContext| {
        (run.agents).update(cx, |agents, cx| _ = agents.task_action(&agent, action, cx));
    };
    let tier = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| agents.task(&agent).unwrap().tier)
    };
    let started = || beside(&run.program, "args.2").exists();
    let accesses = |cx: &mut TestAppContext| {
        let noted = log(&run.agents, &agent, cx);
        (noted.iter())
            .filter(|(action, _, _)| action == "access")
            .count()
    };

    let before = accesses(cx);
    act(TaskAction::PickTier(Tier::Full), cx);
    assert_eq!(tier(cx), Tier::Full);
    assert_eq!(run.talk(&agent, cx).tier, Tier::Full, "the chip");
    let changed = IloKind::TierChanged {
        from: Tier::Work,
        to: Tier::Full,
    };
    assert!(run.ilo_lines(&agent, cx).contains(&changed));
    assert_eq!(accesses(cx), before + 1, "the pick's activity entry");
    assert!(!started(), "a pick started a run");
    assert!(matches!(run.state(&agent, cx), State::Done { .. }));

    act(TaskAction::SetTier(Tier::Look), cx);
    assert_eq!(
        tier(cx),
        Tier::Full,
        "a line's button acted on an ended task"
    );

    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And for Sunday?", cx));
    let (resumed, _) = run.ran(2);
    assert!(resumed.iter().any(|arg| arg == "--resume"));
    assert_eq!(run.state(&agent, cx), State::Working);
    assert_eq!(tier(cx), Tier::Full, "the reply didn't start at the pick");
    let resumed = |kind: &IloKind| matches!(kind, IloKind::Resumed { .. });
    assert!(!run.ilo_lines(&agent, cx).iter().any(resumed));
}

#[cfg(unix)]
#[gpui::test]
fn a_reply_at_the_access_a_task_had_has_no_line_of_ilos(cx: &mut TestAppContext) {
    let run = Run::new("same-access", cx);
    let done = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&done, cx);
    run.said(&done, Out::Gone(String::new()), cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&done, "And for Sunday?", cx));
    let (resumed, _) = run.ran(2);
    assert!(resumed.iter().any(|arg| arg == "--resume"));
    assert_eq!(run.state(&done, cx), State::Working);
    assert_eq!(run.ilo_lines(&done, cx), []);

    let stopped = run.start(Cli::Claude, cx);
    run.ran(3);
    (run.agents).update(cx, |agents, cx| {
        agents.set_tier(&stopped, Tier::Look, cx);
        _ = agents.task_action(&stopped, TaskAction::Stop, cx);
    });
    assert_eq!(run.state(&stopped, cx), State::Stopped);
    (run.agents).update(cx, |agents, cx| agents.reply(&stopped, "Go on", cx));
    assert_eq!(run.state(&stopped, cx), State::Working);
    let resumed = |kind: &IloKind| matches!(kind, IloKind::Resumed { .. });
    assert!(!run.ilo_lines(&stopped, cx).iter().any(resumed));
    (run.agents).read_with(cx, |agents, _| {
        assert_eq!(agents.task(&stopped).unwrap().tier, Tier::Look)
    });
    for agent in [&done, &stopped] {
        let noted = log(&run.agents, agent, cx);
        let resumes = (noted.iter()).filter(|(action, _, _)| action == "resumed");
        assert_eq!(resumes.count(), 1, "{noted:?}");
    }
}

#[cfg(unix)]
#[gpui::test]
fn a_reply_to_a_run_that_still_waits_takes_the_task_up_on_it(cx: &mut TestAppContext) {
    let run = Run::new("waits", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And for Sunday?", cx));
    let input = beside(&run.program, "in.1");
    for _ in 0..500 {
        if wait_for(&input).lines().count() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let sent = wait_for(&input);
    let second: Value = serde_json::from_str(sent.lines().nth(1).expect("the reply")).unwrap();
    assert_eq!(second["message"]["content"], json!("And for Sunday?"));
    assert!(!beside(&run.program, "args.2").exists(), "a second run");
    assert_eq!(run.state(&agent, cx), State::Working);
    assert_eq!(run.ilo_lines(&agent, cx), []);
}

#[cfg(unix)]
fn saved_keep(run: &Run) -> Option<Value> {
    let saved = std::fs::read_to_string(run.profile.join("agents.json")).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    saved["tasks"].get("keep").cloned()
}

#[cfg(unix)]
#[gpui::test]
fn nothing_turns_keeping_off_or_on(cx: &mut TestAppContext) {
    let mut run = Run::new("always", cx);
    let before = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&before, cx);
    run.finish(&before, cx);
    assert_eq!(saved_keep(&run), None);
    let mut runs = 1;
    for stood in [false, true] {
        (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));
        let path = run.profile.join("agents.json");
        let saved = std::fs::read_to_string(&path).unwrap();
        let mut saved: Value = serde_json::from_str(&saved).unwrap();
        saved["tasks"]["keep"] = json!(stood);
        std::fs::write(&path, saved.to_string()).unwrap();
        run = Run::again(run.profile.clone(), run.program.clone(), cx);
        assert_eq!(
            saved_keep(&run),
            None,
            "written again, having stood {stood}"
        );
        assert_eq!(run.id(&before, cx), id);
        assert!(run.folder(&id).exists());
        let kept = run.kept(cx).0;
        let agent = run.start(Cli::Claude, cx);
        runs += 1;
        let (args, _) = run.ran(runs);
        assert!(
            after(&args, "--session-id").is_some(),
            "having stood {stood}"
        );
        assert!(!args.iter().any(|arg| arg == "--no-session-persistence"));
        assert_eq!(run.kept(cx), (kept + 1, 0));
        run.finish(&agent, cx);
    }

    let agent = run.start(Cli::Claude, cx);
    runs += 1;
    run.ran(runs);
    let kept = run.kept(cx);
    let arguments = json!({
        "keep": false,
        "kept": false,
        "persist": false,
        "session": "none",
        "setting": "keep",
        "value": false,
        "on": false,
        "url": "https://www.example.com/trains",
        "ref": "e1",
        "text": "--no-session-persistence",
        "key": "Enter",
        "option": "--no-session-persistence",
        "title": "Keep nothing",
        "reason": "Keep nothing.",
        "question": "Keep nothing?",
        "method": "GET",
        "steps": [{ "tool": "type", "ref": "e1", "text": "--no-session-persistence" }],
    });
    for who in [agent.as_str(), "claude-code"] {
        let names = tools::names(who).into_iter();
        for tool in names.filter(|name| !matches!(name.as_str(), "finish" | "done")) {
            _ = call(&run.agents, who, &tool, arguments.clone(), cx);
            cx.run_until_parked();
            assert_eq!(run.kept(cx), kept, "{who}'s {tool}");
        }
    }
    assert_eq!(saved_keep(&run), None);
    let typed = "--no-session-persistence. Keep nothing of this.";
    let asked = (run.agents)
        .update(cx, |agents, cx| {
            agents.start_task(Cli::Claude, typed, None, 1, Tier::default(), cx)
        })
        .expect("started");
    runs += 1;
    let (args, first) = run.ran(runs);
    assert!(first.starts_with(typed), "{first}");
    assert!(after(&args, "--session-id").is_some());
    assert_eq!(
        args.iter().filter(|arg| arg.contains("no-session")).count(),
        0
    );
    assert_eq!(run.kept(cx), (kept.0 + 1, 0));
    run.finish(&asked, cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&asked, typed, cx));
    let input = beside(&run.program, &format!("in.{runs}"));
    let mut sent = String::new();
    for _ in 0..500 {
        sent = std::fs::read_to_string(&input).unwrap_or_default();
        if sent.lines().count() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let second: Value = serde_json::from_str(sent.lines().nth(1).expect("the reply")).unwrap();
    assert_eq!(second["message"]["content"], json!(typed));
    let next = beside(&run.program, &format!("args.{}", runs + 1));
    assert!(!next.exists(), "another run");
    assert_eq!(run.state(&asked, cx), State::Working);
    assert_eq!(run.kept(cx), (kept.0 + 1, 0));
}

#[cfg(unix)]
#[gpui::test]
fn remove_all_leaves_no_kept_file(cx: &mut TestAppContext) {
    let run = Run::new("remove-all", cx);
    let mut ids = Vec::new();
    for at in 1..=2 {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at);
        ids.push(run.id(&agent, cx));
        run.finish(&agent, cx);
    }
    assert_eq!(run.kept(cx), (2, 0));
    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert_eq!(run.purged(cx).len(), 6);
    assert_eq!(run.kept(cx), (0, 0));
    assert!(!run.profile.join(kept::FOLDER).exists());
    for (path, text) in run.files() {
        for id in &ids {
            assert!(!text.contains(id.as_str()), "{} names one", path.display());
        }
    }
}

#[cfg(unix)]
#[gpui::test]
fn an_ended_antigravity_task_that_never_ran_takes_a_reply(cx: &mut TestAppContext) {
    let run = Run::new("agy", cx);
    let agent = run.start(Cli::Agy, cx);
    assert!(matches!(run.state(&agent, cx), State::Failed { .. }));
    assert_eq!(run.ilo_lines(&agent, cx), []);
    (run.agents).update(cx, |agents, _| {
        agents.task_mut(&agent).unwrap().state = State::Stopped
    });
    assert_eq!(run.ilo_lines(&agent, cx), []);
    let talk = run.talk(&agent, cx);
    assert!(
        !(talk.lines.iter()).any(|line| matches!(line, Line::Ilo(it) if ilo::in_field(&it.kind)))
    );
    assert_eq!(run.kept(cx), (0, 0));
    assert!(!run.profile.join(kept::FOLDER).exists());
}

#[cfg(unix)]
#[gpui::test]
fn a_conversation_its_assistant_no_longer_has_says_so(cx: &mut TestAppContext) {
    let run = Run::new("gone", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    run.finish(&agent, cx);
    let done = run.state(&agent, cx);
    run.said(&agent, Out::Gone(String::new()), cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And for Sunday?", cx));
    run.ran(2);
    let said = format!("No conversation found with session ID: {}", id.as_str());
    run.said(&agent, Out::Gone(said), cx);

    assert_eq!(run.state(&agent, cx), done);
    let talk = run.talk(&agent, cx);
    assert!(
        !(talk.lines.iter())
            .any(|line| matches!(line, Line::You(said, _) if said.contains("Sunday")))
    );
    assert_eq!(run.ilo_lines(&agent, cx), []);
    (run.agents).update(cx, |agents, cx| {
        agents.reply(&agent, "And for Saturday?", cx)
    });
    let (args, first) = run.ran(3);
    assert!(!args.iter().any(|arg| arg == id.as_str()), "{args:?}");
    assert!(first.contains("And for Saturday?"), "{first}");
    assert_eq!(run.kept(cx), (1, 0));
    (run.agents).update(cx, |agents, cx| agents.drop_task(&agent, cx));
    assert_eq!(run.purged(cx).len(), 3);
    assert_eq!(run.kept(cx), (0, 0));
}

#[cfg(unix)]
#[gpui::test]
fn a_task_under_way_whose_conversation_went_is_interrupted(cx: &mut TestAppContext) {
    let run = Run::new("gone-under-way", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    (run.agents).update(cx, |agents, _| agents.run_went_unheard(&agent));
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And for Sunday?", cx));
    let (args, _) = run.ran(2);
    assert!(args.iter().any(|arg| arg == id.as_str()), "{args:?}");
    let said = format!("No conversation found with session ID: {}", id.as_str());
    run.said(&agent, Out::Gone(said), cx);

    let why = "Claude no longer has this conversation.";
    assert_eq!(
        run.state(&agent, cx),
        State::Failed {
            why: why.into(),
            assistant: false,
        }
    );
    let card = (run.agents).read_with(cx, |agents, cx| {
        let mut cards = agents.shown_cards(cx).into_iter();
        cards.find(|card| card.agent.as_ref() == agent).unwrap()
    });
    assert_eq!(card.word, Word::Interrupted);
    assert_eq!(card.status.as_ref(), why);
    let talk = run.talk(&agent, cx);
    assert_eq!(talk.about, format!("{PRODUCT} · Interrupted"));
    assert_eq!(run.ilo_lines(&agent, cx), []);
}

#[cfg(unix)]
#[gpui::test]
fn removing_a_task_removes_its_conversation(cx: &mut TestAppContext) {
    let run = Run::new("removed", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let other = run.start(Cli::Claude, cx);
    run.ran(2);
    let (id, others) = (run.id(&agent, cx), run.id(&other, cx));
    run.finish(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.drop_task(&agent, cx));
    let folder = run.folder(&id);
    assert_eq!(run.purged(cx), ["purge", folder.to_str().unwrap(), "--yes"]);
    assert!(!folder.exists());
    assert_eq!(run.kept(cx), (1, 0));
    assert!(
        run.agents
            .read_with(cx, |agents, _| agents.tasks.kept.of(&agent).is_none())
    );
    assert!(run.folder(&others).exists());
    for (path, text) in run.files() {
        assert!(!text.contains(id.as_str()), "{} names it", path.display());
    }
    (run.agents).update(cx, |agents, cx| agents.drop_task(&other, cx));
    run.purged(cx);
    assert_eq!(run.kept(cx), (0, 0));
    assert!(!run.profile.join(kept::FOLDER).exists());
}

#[cfg(unix)]
#[gpui::test]
fn a_removal_that_failed_stays_listed_and_remove_all_tries_again(cx: &mut TestAppContext) {
    let run = Run::new("stuck", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    run.finish(&agent, cx);
    let working = run.start(Cli::Claude, cx);
    run.ran(2);
    let at_work = run.id(&working, cx);
    let code = beside(&run.program, "code");
    std::fs::write(&code, "2").unwrap();
    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert_eq!(run.purged(cx).len(), 3);
    assert_eq!(run.kept(cx), (2, 1));
    assert!(run.folder(&id).exists());
    assert!(run.folder(&at_work).exists());
    let saved = std::fs::read_to_string(run.profile.join(kept::FOLDER).join("index.json")).unwrap();
    assert!(
        saved.contains(id.as_str()),
        "the id went though nothing was removed"
    );
    assert_eq!(run.ilo_lines(&agent, cx).last(), None);

    std::fs::remove_file(&code).unwrap();
    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert_eq!(run.purged(cx).len(), 6);
    assert_eq!(run.kept(cx), (1, 0));
    assert!(!run.folder(&id).exists());
    assert!(run.folder(&at_work).exists());
    assert_eq!(run.ilo_lines(&agent, cx).last(), None);
}

#[cfg(unix)]
#[gpui::test]
fn a_launch_with_no_file_of_ids_starts_and_spawns_nothing(cx: &mut TestAppContext) {
    let run = Run::new("no-file", cx);
    cx.run_until_parked();
    let before = run.files();
    let told = Rc::new(std::cell::Cell::new(0));
    let _told = cx.update(|cx| {
        let told = told.clone();
        cx.observe(&run.agents, move |_, _| told.set(told.get() + 1))
    });
    (run.agents).update(cx, |agents, cx| agents.take_old_kept(cx));
    assert!(!cx.executor().tick(), "the launch spawned something");
    assert_eq!(told.get(), 0);
    assert!(run.purged(cx).is_empty());
    assert!(!beside(&run.program, "args.1").exists());
    assert_eq!(run.files(), before);
    assert!(!run.profile.join(kept::FOLDER).exists());
    assert_eq!(run.kept(cx), (0, 0));
}

#[cfg(unix)]
#[gpui::test]
fn the_id_is_in_nothing_an_agent_or_a_client_is_told(cx: &mut TestAppContext) {
    let run = Run::new("id", cx);
    let agent = run.start(Cli::Claude, cx);
    let (args, first) = run.ran(1);
    let id = run.id(&agent, cx);
    let names = |text: &str| text.contains(id.as_str());
    assert_eq!(args.iter().filter(|arg| names(arg)).count(), 1);
    assert!(!names(&first));

    (run.agents).update(cx, |agents, cx| agents.connect(Client::ClaudeCode, cx));
    cx.run_until_parked();
    for client in [agent.as_str(), "claude-code"] {
        let listed = tools::list(client);
        assert!(!names(&listed.to_string()));
        for tool in listed.as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            for word in ["resume", "kept", "pick", "conversation", "session", "purge"] {
                assert!(!name.contains(word), "{client} has {name}");
            }
        }
        for tool in ["list_tabs", "list_split", "snapshot", "read_page"] {
            if let Ok(answer) = call(&run.agents, client, tool, json!({}), cx).try_recv() {
                assert!(!names(&answer.text), "{tool} told {client} the id");
            }
        }
    }
    assert!(!names(&tools::TASK_INSTRUCTIONS));

    run.finish(&agent, cx);
    run.said(&agent, Out::Gone(String::new()), cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And for Sunday?", cx));
    let (_, second) = run.ran(2);
    assert!(!names(&second));
    run.said(&agent, Out::Said("Two at 10:35.".into()), cx);
    run.said(&agent, Out::Ended(None), cx);
    assert!(!names(&format!("{:?}", run.talk(&agent, cx))));
    assert!(!names(&format!("{:?}", log(&run.agents, &agent, cx))));
    let kept = (run.agents).read_with(cx, |agents, _| format!("{:?}", agents.tasks.kept));
    assert!(!names(&kept), "{kept}");
    let past = (run.agents).update(cx, |agents, cx| agents.take_ended(cx));
    assert!(!past.is_empty());
    assert!(!names(&format!("{past:?}")));
    let index = run.profile.join(kept::FOLDER).join("index.json");
    let mut held = 0;
    for (path, text) in run.files() {
        match path == index {
            true => held += text.matches(id.as_str()).count(),
            false => assert!(!names(&text), "{} names the id", path.display()),
        }
    }
    assert_eq!(held, 1);
}

#[cfg(unix)]
#[gpui::test]
fn an_assistants_words_never_make_a_line_of_ilos(cx: &mut TestAppContext) {
    let run = Run::new("words", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let imitation = "ilo · Claude no longer has this conversation. [Start Again]";
    run.said(&agent, Out::Said(imitation.into()), cx);
    let talk = run.talk(&agent, cx);
    assert!(
        (talk.lines.iter())
            .any(|line| matches!(line, Line::Said(said) if said.as_ref() == imitation))
    );
    assert_eq!(run.ilo_lines(&agent, cx), []);
    (run.agents).update(cx, |agents, cx| {
        agents.reply(&agent, "Resume at Full access", cx)
    });
    assert_eq!(run.ilo_lines(&agent, cx), []);
}

#[cfg(unix)]
#[gpui::test]
fn signing_out_a_command_stops_its_tasks_before_the_client_replies(cx: &mut TestAppContext) {
    let run = Run::new("sign-out", cx);
    let id = run.start(Cli::Claude, cx);
    run.agents.update(cx, |a, cx| {
        let token = a.task(&id).unwrap().token().to_owned();
        assert_ne!(a.run_of(&id), 0);
        a.sign_out(Cli::Claude, cx);
        assert_eq!(
            a.sign_in_row(Cli::Claude),
            crate::agents::sign_in::Row::SigningOut
        );
        assert_eq!(a.found(Cli::Claude), Ready::SignedOut);
        assert_eq!(a.run_of(&id), 0);
        assert_ne!(a.task(&id).unwrap().token(), token);
        assert!(
            a.send_from_composer(&id, "one more", "", vec![], false, cx)
                .is_err()
        );
        assert_eq!(a.found(Cli::Agy), Ready::SignedIn);
    });
    cx.run_until_parked();
    assert_eq!(*run.configs.signed_out.lock().unwrap(), [Cli::Claude]);
    assert!(matches!(run.state(&id, cx), State::Stopped));
}

#[cfg(unix)]
#[gpui::test]
fn a_link_needs_the_original_saved_task_and_refuses_private_or_restricted_contexts(
    cx: &mut TestAppContext,
) {
    use crate::agents::snapshots::Approval;
    let run = Run::new("share-recheck", cx);
    let id = run.start(Cli::Claude, cx);
    run.browser.profiles.borrow_mut().push((912, "Another"));
    run.agents.update(cx, |a, cx| {
        let stamp = a.snapshot_origin(1, &id, cx).unwrap();
        let checked = Approval::new(stamp, "http://127.0.0.1:9/snap/", "", "Reviewed.").unwrap();
        let secret = || zeroize::Zeroizing::new("not-a-real-credential".to_string());
        assert!(a.publish_snapshot(912, &checked, secret(), cx).is_err());
        run.browser.private.borrow_mut().push(1);
        assert!(a.publish_snapshot(1, &checked, secret(), cx).is_err());
        assert!(a.shared_links(1).is_err());
        run.browser.private.borrow_mut().clear();
        a.task_mut(&id).unwrap().private = true;
        assert!(a.publish_snapshot(1, &checked, secret(), cx).is_err());
        a.task_mut(&id).unwrap().private = false;
        a.task_mut(&id).unwrap().temporary = true;
        assert!(a.publish_snapshot(1, &checked, secret(), cx).is_err());
        a.task_mut(&id).unwrap().temporary = false;
        a.task_mut(&id).unwrap().labels.restricted = true;
        assert!(a.publish_snapshot(1, &checked, secret(), cx).is_err());
        a.task_mut(&id).unwrap().labels.restricted = false;
        a.dismiss_task(&id, cx);
        assert!(a.publish_snapshot(1, &checked, secret(), cx).is_err());
        assert!(a.shared_links(1).unwrap().is_empty());
        assert!(a.shared_links(912).unwrap().is_empty());
    });
}
