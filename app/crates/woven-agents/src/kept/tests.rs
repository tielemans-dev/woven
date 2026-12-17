use std::path::{Path, PathBuf};

use super::*;
use crate::runner::{self, Launch, Server};

const STARTED: u64 = 1_794_000_000;

fn profile(name: &str) -> PathBuf {
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ilo-kept-{}-{name}-{made}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[cfg(unix)]
fn stand_in(dir: &Path, status: i32) -> PathBuf {
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.ran\"\nexit {status}\n");
    let program = script_in(dir, &script);
    std::fs::remove_file(ran(&program)).unwrap();
    program
}

#[cfg(unix)]
fn script_in(dir: &Path, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = dir.join("claude");
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    for _ in 0..200 {
        match crate::child::command(&program).status() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(10))
            }
            ran => {
                ran.expect("the stand-in didn't run");
                break;
            }
        }
    }
    program
}

fn ran(program: &Path) -> PathBuf {
    PathBuf::from(format!("{}.ran", program.display()))
}

fn launch() -> Launch {
    Launch {
        cli: Cli::Claude,
        program: PathBuf::from("/made/up/bin/claude"),
        path: None,
        dir: PathBuf::from("/made/up/Kept tasks/one"),
        config: PathBuf::from("/made/up/Tasks/task-1.json"),
        server: Server {
            command: "/app/mcp-bridge".into(),
            args: vec!["/profile/agents.sock".into()],
            token: "secret".into(),
        },
        model: None,
        effort: None,
        instructions: "Work in the browser.".into(),
        tools: vec!["open_tab".into(), "finish".into()],
        wall: None,
        pictures: Vec::new(),
    }
}

#[test]
fn explicit_return_survives_reopening_a_cli_task() {
    let root = profile("explicit-return").join(FOLDER);
    let mut before = Kept::default();
    let id = Id::new();
    before.hold("task-1", Cli::Claude, id.clone(), "Default", STARTED);
    before.of_mut("task-1").unwrap().labels.explicit_return = true;
    before.write(&root);
    let mut after = Kept::default();
    assert!(after.read(&root));
    after.give(&id, "task-2");
    assert!(after.of("task-2").unwrap().labels.explicit_return);
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn every_run_keeps_its_conversation_under_an_id_of_its_own() {
    assert!(matches!(decide(), Keep::New(_)));
    assert_ne!(decide(), decide(), "each run's id is its own");
}

#[test]
fn a_kept_run_s_folder_of_conversations_is_named_as_claude_code_names_it() {
    let name = project_name(Path::new("/Users/a b/Kept tasks/1f.é🙂")).unwrap();
    assert_eq!(name, "-Users-a-b-Kept-tasks-1f----");
    let deep = format!("/{}", "a".repeat(PROJECT_NAME_MAX));
    assert_eq!(project_name(Path::new(&deep)), None);
    assert!(project_name(Path::new(&deep[..PROJECT_NAME_MAX])).is_some());
}

#[test]
fn a_kept_run_takes_its_id_where_a_run_that_keeps_nothing_says_so() {
    let nothing = runner::claude_args(&launch());
    assert!(nothing.iter().any(|arg| arg == KEEP_NOTHING));
    assert_eq!(claude_args(nothing.clone(), &Keep::Nothing), nothing);
    let id = Id::new();
    for (keep, flag, other) in [
        (Keep::New(id.clone()), "--session-id", "--resume"),
        (Keep::Resume(id.clone()), "--resume", "--session-id"),
    ] {
        let args = claude_args(nothing.clone(), &keep);
        let at = args.iter().position(|arg| arg == flag).expect(flag);
        assert_eq!(args[at + 1], id.as_str());
        assert!(!args.iter().any(|arg| arg == KEEP_NOTHING || arg == other));
        let mut rest = args.clone();
        rest.splice(at..=at + 1, [KEEP_NOTHING.to_string()]);
        assert_eq!(rest, nothing);
    }
}

#[test]
fn a_task_comes_back_at_the_level_it_ended_at() {
    assert_eq!(comes_back(Tier::Full), Tier::Full);
    assert_eq!(comes_back(Tier::Work), Tier::Work);
    assert_eq!(comes_back(Tier::Look), Tier::Look);
}

#[test]
fn an_id_is_a_uuid_that_nothing_prints() {
    let id = Id::new();
    assert_ne!(id, Id::new());
    assert_eq!(Id::parse(id.as_str()), Some(id.clone()));
    assert_eq!(id.as_str().as_bytes()[14], b'4', "not a version 4 UUID");
    let printed = format!("{id:?} {:?}", Keep::Resume(id.clone()));
    assert!(!printed.contains(id.as_str()), "{printed}");
    let said = format!("No conversation found with session ID: {}", id.as_str());
    assert!(gone(&said));
    assert!(!without(&said, &id).contains(id.as_str()));
    for other in [
        "",
        "..",
        "../../elsewhere",
        "/made/up",
        "0F3C1E9A-5B7D-4C2E-8A1F-6D4B2C9E7A10",
        "0f3c1e9a-5b7d-4c2e-8a1f-6d4b2c9e7a1",
        "0f3c1e9a/5b7d-4c2e-8a1f-6d4b2c9e7a10",
    ] {
        assert_eq!(Id::parse(other), None, "{other:?} read as an id");
    }
}

#[test]
fn the_file_of_ids_holds_each_id_and_its_assistant_and_nothing_else() {
    let root = profile("file").join(FOLDER);
    let (mut kept, id) = (Kept::default(), Id::new());
    kept.hold("task-1", Cli::Claude, id.clone(), "Default", STARTED);
    kept.of_mut("task-1").unwrap().past = None;
    kept.write(&root);
    let saved: Value = serde_json::from_slice(&std::fs::read(root.join(INDEX)).unwrap()).unwrap();
    assert_eq!(saved, json!([{ "id": id.as_str(), "cli": "claude" }]));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(root.join(INDEX))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let other = json!([
        { "id": id.as_str(), "cli": "claude" },
        { "id": "../../elsewhere", "cli": "claude" },
        { "id": Id::new().as_str(), "cli": "someone" },
    ]);
    std::fs::write(root.join(INDEX), other.to_string()).unwrap();
    let mut after = Kept::default();
    assert!(after.read(&root));
    assert_eq!(after.count(), 1);
    assert_eq!(after.of("task-1"), None);
    assert_eq!(
        after.removing(|record| record.task.is_none()),
        [(id.clone(), Road::Program(Cli::Claude))]
    );
    after.removed(&id, true);
    after.write(&root);
    assert!(!root.exists());
    assert!(!after.read(&root));
    assert_eq!(after.count(), 0);
}

#[cfg(unix)]
#[test]
fn removing_asks_the_assistant_for_the_tasks_folder_alone_then_removes_it() {
    let dir = profile("remove");
    let (root, id) = (dir.join(FOLDER), Id::new());
    let program = stand_in(&dir, 0);
    std::fs::create_dir_all(folder(&root, &id)).unwrap();
    assert!(remove(Cli::Claude, &program, None, &root, &id));
    let asked = std::fs::read_to_string(ran(&program)).unwrap();
    let folder = folder(&root, &id);
    assert_eq!(
        asked.lines().collect::<Vec<_>>(),
        ["purge", folder.to_str().unwrap(), "--yes"]
    );
    assert!(!folder.exists());
}

#[cfg(unix)]
#[test]
fn an_assistant_with_nothing_for_the_folder_counts_as_removed() {
    let dir = profile("nothing");
    let (root, id) = (dir.join(FOLDER), Id::new());
    let program = stand_in(&dir, 1);
    assert!(remove(Cli::Claude, &program, None, &root, &id));
    assert!(ran(&program).exists());
    assert!(!folder(&root, &id).exists());
}

#[cfg(unix)]
#[test]
fn a_removal_that_failed_removes_nothing_of_ilos_either() {
    let dir = profile("failed");
    let (root, id) = (dir.join(FOLDER), Id::new());
    std::fs::create_dir_all(folder(&root, &id)).unwrap();
    let program = stand_in(&dir, 2);
    assert!(!remove(Cli::Claude, &program, None, &root, &id));
    assert!(folder(&root, &id).exists());
    assert!(!remove(
        Cli::Claude,
        &dir.join("no-such-claude"),
        None,
        &root,
        &id
    ));
    assert!(folder(&root, &id).exists());
    let mut kept = Kept::default();
    kept.hold("task-1", Cli::Claude, id.clone(), "Default", STARTED);
    assert!(!kept.had("task-1"));
    assert_eq!(
        kept.removing(|_| true),
        [(id.clone(), Road::Program(Cli::Claude))]
    );
    assert_eq!(kept.removing(|_| true), [], "removed twice at once");
    assert_eq!(kept.of("task-1"), None);
    assert!(kept.had("task-1") && !kept.had("task-2"));
    kept.removed(&id, false);
    assert_eq!((kept.count(), kept.stuck()), (1, 1));
    assert_eq!(
        kept.removing(|_| true),
        [(id.clone(), Road::Program(Cli::Claude))]
    );
    kept.removed(&id, true);
    assert_eq!((kept.count(), kept.stuck()), (0, 0));
    kept.forget("task-1");
    assert!(!kept.had("task-1"));
}

#[cfg(unix)]
#[test]
fn a_folder_that_points_elsewhere_removes_nothing() {
    let dir = profile("elsewhere");
    let (root, id) = (dir.join(FOLDER), Id::new());
    let program = stand_in(&dir, 0);
    let elsewhere = dir.join("Projects");
    std::fs::create_dir_all(elsewhere.join("mine")).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder(&root, &id)).unwrap();
    assert!(!remove(Cli::Claude, &program, None, &root, &id));
    assert!(!ran(&program).exists(), "the assistant was asked");
    assert!(elsewhere.join("mine").exists());
    let linked = dir.join("Linked");
    std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
    assert!(remove(Cli::Claude, &program, None, &linked, &id));
    let asked = std::fs::read_to_string(ran(&program)).unwrap();
    let named = PathBuf::from(asked.lines().nth(1).unwrap());
    assert_eq!(named.parent(), Some(elsewhere.as_path()));
    assert!(elsewhere.join("mine").exists());
}

#[test]
fn no_code_asks_an_assistant_to_remove_everything() {
    let flag = ["--", "all"].concat();
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![crate_root.join("src"), crate_root.join("../../src/agents")];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let named = source
                .match_indices(&flag)
                .any(|(at, _)| !source[at + flag.len()..].starts_with(char::is_alphanumeric));
            assert!(!named, "{} names {flag}", path.display());
            read += 1;
        }
    }
    assert!(read > 20, "read only {read} files");
}

#[test]
fn a_task_under_way_has_a_row_that_reads_as_one_that_broke_off() {
    let root = profile("under-way").join(FOLDER);
    let (mut kept, id) = (Kept::default(), Id::new());
    kept.hold("task-1", Cli::Claude, id.clone(), "Profile 2", STARTED);
    kept.write(&root);
    let saved: Value = serde_json::from_slice(&std::fs::read(root.join(INDEX)).unwrap()).unwrap();
    let card = kept.of("task-1").unwrap().card.clone();
    let row = json!({
        "id": id.as_str(), "cli": "claude", "title": "", "state": "failed",
        "ended": STARTED, "profile": "Profile 2", "card": card.as_str(),
    });
    assert_eq!(saved, json!([row]));
    kept.of_mut("task-1").unwrap().past.as_mut().unwrap().title = "Lisbon seats".into();
    kept.write(&root);
    let mut after = Kept::default();
    assert!(after.read(&root));
    let under_way = Past::under_way("Lisbon seats".into(), STARTED);
    assert_eq!(
        after.left(),
        [(id.clone(), Road::Program(Cli::Claude), under_way)]
    );
    assert_eq!(after.removing(|record| record.past.is_none()), []);
}

#[test]
fn the_file_says_of_an_ended_task_its_title_its_end_and_its_profile() {
    let root = profile("past").join(FOLDER);
    let (mut kept, id) = (Kept::default(), Id::new());
    kept.hold("task-1", Cli::Claude, id.clone(), "Profile 2", STARTED);
    kept.of_mut("task-1").unwrap().past = Some(Past {
        title: "Lisbon seats".into(),
        end: End::Limit,
        at: 1_795_000_000,
    });
    kept.write(&root);
    let saved: Value = serde_json::from_slice(&std::fs::read(root.join(INDEX)).unwrap()).unwrap();
    let card = kept.of("task-1").unwrap().card.clone();
    let row = json!({
        "id": id.as_str(), "cli": "claude", "title": "Lisbon seats", "state": "limit",
        "ended": 1_795_000_000u64, "profile": "Profile 2", "card": card.as_str(),
    });
    assert_eq!(saved, json!([row]));
    let mut after = Kept::default();
    assert!(after.read(&root));
    let left = after.left();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].2, kept.of("task-1").unwrap().past.clone().unwrap());
    after.give(&id, "task-9");
    assert_eq!(after.of("task-9").unwrap().profile, "Profile 2");
    assert_eq!(after.of("task-9").unwrap().card, card);
    assert_eq!(after.listed().collect::<Vec<_>>(), ["task-9"]);
    assert!(after.left().is_empty());

    for end in End::ALL {
        assert_eq!(
            End::ALL.into_iter().find(|each| each.id() == end.id()),
            Some(end)
        );
    }
    let (unknown, elsewhere, long) = (Id::new(), Id::new(), Id::new());
    let changed = json!([
        { "id": unknown.as_str(), "cli": "claude", "title": "A", "state": "paused", "ended": 5 },
        { "id": elsewhere.as_str(), "cli": "claude", "title": "B", "state": "done", "ended": 6,
          "profile": "../Default" },
        { "id": long.as_str(), "cli": "claude", "title": format!("C\n{}", "c".repeat(200)),
          "state": "done", "ended": 7, "profile": "Default" },
    ]);
    std::fs::write(root.join(INDEX), changed.to_string()).unwrap();
    let mut after = Kept::default();
    assert!(after.read(&root));
    let left = after.left();
    assert_eq!(
        left.iter().map(|(id, ..)| id.clone()).collect::<Vec<_>>(),
        [long.clone(), elsewhere.clone()]
    );
    assert_eq!(left[0].2.title.chars().count(), 80);
    assert!(!left[0].2.title.contains('\n'));
    after.give(&elsewhere, "task-1");
    assert_eq!(after.of("task-1").unwrap().profile, "");
}

#[test]
fn a_task_that_takes_no_reply_has_an_id_alone_in_the_file() {
    let root = profile("unlisted").join(FOLDER);
    let past = || {
        Some(Past {
            title: "Lisbon seats".into(),
            end: End::Done,
            at: 1_795_000_000,
        })
    };
    let rows = |kept: &Kept| -> Value {
        kept.write(&root);
        serde_json::from_slice(&std::fs::read(root.join(INDEX)).unwrap()).unwrap()
    };
    let (mut kept, id) = (Kept::default(), Id::new());
    kept.hold("task-1", Cli::Claude, id.clone(), "Default", STARTED);
    kept.of_mut("task-1").unwrap().past = past();
    assert_eq!(rows(&kept)[0]["title"], json!("Lisbon seats"));
    let alone = json!([{ "id": id.as_str(), "cli": "claude" }]);
    kept.of_mut("task-1").unwrap().past = None;
    assert_eq!(rows(&kept), alone);
    kept.of_mut("task-1").unwrap().past = past();
    kept.of_mut("task-1").unwrap().gone = true;
    assert_eq!(rows(&kept), alone);
    assert_eq!(kept.listed().count(), 0);
    kept.of_mut("task-1").unwrap().gone = false;
    assert_eq!(kept.removing(|_| true).len(), 1);
    assert_eq!(rows(&kept), alone);
    assert_eq!(kept.listed().count(), 0);
}

#[test]
fn a_row_carries_the_places_its_runs_left_by_name_alone() {
    const PLACE: &str = "0123456789abcdef";
    let root = profile("left").join(FOLDER);
    let mut kept = Kept::default();
    kept.hold("task-1", Cli::Claude, Id::new(), "Default", 7);
    kept.of_mut("task-1").unwrap().left.push(PLACE.into());
    kept.write(&root);
    let saved = std::fs::read(root.join(INDEX)).unwrap();
    let mut saved: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(saved[0]["left"], json!([PLACE]));
    let other = ["../../tmp", "0123", "ABCDEF0123456789"];
    saved[0]["left"] = json!([PLACE, other[0], other[1], other[2], 5]);
    std::fs::write(root.join(INDEX), saved.to_string()).unwrap();
    let mut again = Kept::default();
    assert!(again.read(&root));
    for name in other {
        assert_eq!(again.came_clean(name), None, "{name}");
    }
    assert_eq!(again.came_clean("fedcba9876543210"), None);
    assert_eq!(again.came_clean(PLACE), Some(None));
    assert_eq!(again.came_clean(PLACE), None);
}

#[test]
fn many_are_removed_a_few_at_a_time_and_a_failure_stays_stuck() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const MANY: usize = 60;
    let mut kept = Kept::default();
    let ids: Vec<Id> = (0..MANY).map(|_| Id::new()).collect();
    for (at, id) in ids.iter().enumerate() {
        kept.hold(
            &format!("task-{at}"),
            Cli::Claude,
            id.clone(),
            "Default",
            STARTED,
        );
    }
    let fails = |id: &Id| ids.iter().position(|each| each == id).unwrap() % 7 == 0;
    let failing = ids.iter().filter(|id| fails(id)).count();
    let removing = kept.removing(|_| true);
    assert_eq!(removing.len(), MANY);
    let (now, most, asked) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    let removed = remove_each(removing, AT_ONCE, |(id, _)| {
        let running = now.fetch_add(1, Ordering::SeqCst) + 1;
        most.fetch_max(running, Ordering::SeqCst);
        asked.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(5));
        now.fetch_sub(1, Ordering::SeqCst);
        !fails(id)
    });
    let most = most.load(Ordering::SeqCst);
    assert!(most <= AT_ONCE, "{most} at once");
    assert!(most > 1, "one at a time");
    assert_eq!(asked.load(Ordering::SeqCst), MANY, "each is asked once");
    let mut back: Vec<&Id> = removed.iter().map(|((id, _), _)| id).collect();
    back.sort_by_key(|id| id.as_str().to_string());
    back.dedup();
    assert_eq!(back.len(), MANY);
    for ((id, _), removed) in &removed {
        assert_eq!(*removed, !fails(id));
        kept.removed(id, *removed);
    }
    let succeeded = removed.iter().filter(|(_, removed)| *removed).count();
    assert_eq!(succeeded, MANY - failing);
    assert_eq!((kept.count(), kept.stuck()), (failing, failing));
    let again: Vec<Id> = kept
        .removing(|_| true)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(again.len(), failing);
    assert!(again.iter().all(fails));
}

#[test]
fn a_few_or_none_to_remove_run_as_they_are() {
    assert_eq!(remove_each(Vec::<u8>::new(), AT_ONCE, |_| true), []);
    let mut removed = remove_each(vec![1, 2], AT_ONCE, |each| *each == 1);
    removed.sort();
    assert_eq!(removed, [(1, true), (2, false)]);
}

#[cfg(unix)]
#[test]
fn many_removals_each_ask_the_assistant() {
    let dir = profile("many");
    let root = dir.join(FOLDER);
    let program = script_in(&dir, "#!/bin/sh\n[ -z \"$2\" ] || : > \"$2.purged\"\n");
    let ids: Vec<Id> = (0..12).map(|_| Id::new()).collect();
    for id in &ids {
        std::fs::create_dir_all(folder(&root, id)).unwrap();
    }
    let removed = remove_each(ids.clone(), AT_ONCE, |id| {
        remove(Cli::Claude, &program, None, &root, id)
    });
    assert!(removed.iter().all(|(_, removed)| *removed));
    for id in &ids {
        assert!(!folder(&root, id).exists());
        assert!(PathBuf::from(format!("{}.purged", folder(&root, id).display())).exists());
    }
}

#[test]
fn the_file_keeps_each_threads_projects_folders_and_no_other() {
    let dir = profile("projects-file");
    let root = dir.join(FOLDER);
    let claude = dir.join(".claude");
    let projects = claude.join("projects");
    let own = |id: &Id| projects.join(format!("-p-Kept-tasks-{}", id.as_str()));
    let mut kept = Kept::default();
    let id = Id::new();
    kept.hold("task-1", Cli::Claude, id.clone(), "Default", STARTED);
    kept.made("task-1", &own(&id));
    kept.made("task-1", &own(&id));
    kept.made("task-1", &projects.join("-Users-someone-Code-app"));
    assert_eq!(kept.projects_of(&id), [own(&id)]);
    kept.write(&root);

    let mut after = Kept::default();
    assert!(after.read(&root));
    assert_eq!(after.projects_of(&id), [own(&id)]);

    let other = Id::new();
    let shaped = format!("-p-Kept-tasks-{}", other.as_str());
    let path = |path: PathBuf| path.to_str().unwrap().to_string();
    let sep = std::path::MAIN_SEPARATOR;
    let changed = json!([{ "id": other.as_str(), "cli": "claude", "projects": [
        path(projects.join("-Users-someone-Code-app")),
        path(claude.join("elsewhere").join(&shaped)),
        path(Path::new("relative/projects").join(&shaped)),
        format!("{}{sep}..{sep}projects{sep}{shaped}", path(projects.clone())),
        path(projects.join(&shaped)),
    ]}]);
    std::fs::write(root.join(INDEX), changed.to_string()).unwrap();
    let mut after = Kept::default();
    assert!(after.read(&root));
    assert_eq!(after.projects_of(&other), [projects.join(&shaped)]);
}

#[cfg(unix)]
#[test]
fn removing_a_boxed_threads_folders_asks_the_assistant_nothing() {
    let dir = profile("projects-remove");
    let root = dir.join(FOLDER);
    let projects = dir.join("home/projects");
    let id = Id::new();
    let own = projects.join(project_name(&folder(&root, &id)).unwrap());
    let theirs = projects.join("-Users-someone-Code-app");
    for each in [&own, &theirs] {
        std::fs::create_dir_all(each.join("memory")).unwrap();
        std::fs::write(each.join("conversation.jsonl"), "{}\n").unwrap();
    }
    std::fs::create_dir_all(folder(&root, &id)).unwrap();
    assert!(remove_projects(std::slice::from_ref(&own), &root, &id));
    assert!(own.symlink_metadata().is_err());
    assert!(!folder(&root, &id).exists());
    assert!(theirs.join("conversation.jsonl").exists());
    assert!(remove_projects(&[own], &root, &id));
}

#[test]
fn a_switch_hands_back_the_old_session_and_keeps_the_card() {
    let (mut kept, old, new) = (Kept::default(), Id::new(), Id::new());
    kept.hold("task-1", Cli::Claude, old.clone(), "Default", STARTED);
    let card = kept.of("task-1").unwrap().card.clone();
    let project = PathBuf::from("/made/up/projects/one");
    kept.of_mut("task-1")
        .unwrap()
        .projects
        .push(project.clone());
    assert_eq!(
        kept.switch("task-1", Road::Program(Cli::Agy), new.clone()),
        Some((old.clone(), Road::Program(Cli::Claude), vec![project]))
    );
    let record = kept.of("task-1").unwrap();
    assert_eq!(
        (&record.id, &record.road, &record.card),
        (&new, &Road::Program(Cli::Agy), &card)
    );
    assert!(kept.projects_of(&new).is_empty());
    assert_eq!(kept.projects_of(&old), Vec::<PathBuf>::new());
    assert_eq!(
        kept.switch("task-2", Road::Program(Cli::Agy), Id::new()),
        None
    );
}
