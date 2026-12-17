use std::path::PathBuf;

use super::*;
use crate::agents::files::{self, Never, Picked, Row};
use crate::agents::task::TaskAction;
use crate::agents::task::added::{added_logged, added_told, removed_logged, removed_told};
use crate::agents::task::revoke::REVOKED_LOGGED;

const NEXT: &str = "Book the window seat";

fn picked_folder(run: &Run, name: &str) -> PathBuf {
    let at = run.profile.join("picked").join(name);
    std::fs::create_dir_all(&at).unwrap();
    at.canonicalize().unwrap()
}

fn picked_file(run: &Run, apart: &str, name: &str, text: &str) -> PathBuf {
    let dir = run.profile.join("picked").join(apart);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, text).unwrap();
    file.canonicalize().unwrap()
}

fn granting(folder: &Path) -> Picked {
    Picked {
        pages: Vec::new(),
        files: Vec::new(),
        folder: Some(files::grant(folder, &Never::here(None)).expect("a folder the panel gives")),
    }
}

fn add(run: &Run, agent: &str, picked: Picked, cx: &mut TestAppContext) {
    (run.agents).update(cx, |agents, cx| {
        agents.task_action(agent, TaskAction::AddFiles(picked), cx)
    });
    cx.run_until_parked();
}

fn going(name: &str, files: Given, tier: Tier, cx: &mut TestAppContext) -> (Run, String) {
    let (run, _, agent) = started(name, files, cx);
    (run.agents).update(cx, |agents, _| agents.tasks.files_available = true);
    run.ran(1);
    set(&run, &agent, tier, cx);
    run.finish(&agent, cx);
    (run, agent)
}

fn told(run: &Run, agent: &str, cx: &mut TestAppContext) -> Option<String> {
    (run.agents).read_with(cx, |agents, _| agents.task(agent)?.told.clone())
}

fn reads(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<PathBuf> {
    run.agents.read_with(cx, |agents, _| {
        let files = &agents.task(agent).unwrap().files;
        files
            .folder
            .iter()
            .map(|f| f.root().to_path_buf())
            .chain(files.attached.clone())
            .collect()
    })
}

fn shown_files(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
    (run.talk(agent, cx).files.into_iter())
        .map(|name| name.to_string())
        .collect()
}

#[gpui::test]
fn a_folder_added_mid_thread_is_said_logged_and_told_with_the_next_message(
    cx: &mut TestAppContext,
) {
    let (run, agent) = going("add-folder", Given::default(), Tier::Work, cx);
    let trip = picked_folder(&run, "Trip");
    add(&run, &agent, granting(&trip), cx);

    assert_eq!(in_use(&run, cx), [("Trip".to_string(), agent.clone())]);
    assert_eq!(run.talk(&agent, cx).folder.as_deref(), Some("Trip"));
    let added = IloKind::Added {
        what: LeftOut::Folder("Trip".into()),
    };
    assert_eq!(lines(&run, &agent, cx), [added]);
    let started = tier::started_logged(Tier::Work, Default::default());
    let logged_now = logged(&run, &agent, cx);
    assert_eq!(logged_now, [started.as_str(), "You added a folder"]);
    assert!(
        !format!("{logged_now:?}").contains("Trip"),
        "the log names it"
    );

    let path = trip.to_string_lossy().into_owned();
    let edit = format!(
        "The user added \"{path}\" to this thread. From this message on, you can read and edit it."
    );
    assert_eq!(told(&run, &agent, cx).as_deref(), Some(edit.as_str()));
    assert!(!ran(&run, 2), "the add started a run by itself");
    assert_eq!(reads(&run, &agent, cx), [trip.clone()]);

    (run.agents).update(cx, |agents, cx| agents.reply(&agent, NEXT, cx));
    let (_, first) = run.ran(2);
    assert_eq!(first, format!("{edit}\n\n{NEXT}"));
    assert_eq!(sent(&run, 1, 1).len(), 1, "the run before was told");
    assert_eq!(told(&run, &agent, cx), None);
}

#[gpui::test]
fn the_added_folder_is_told_as_the_right_its_row_and_level_give(cx: &mut TestAppContext) {
    let cases = [
        ("work", Tier::Work, None, true),
        ("look", Tier::Look, None, false),
        ("view-work", Tier::Work, Some(Row::Read), false),
        ("view-full", Tier::Full, Some(Row::Read), false),
        ("edit-look", Tier::Look, Some(Row::Change), false),
    ];
    for (name, tier, row, edits) in cases {
        let (run, agent) = going(name, Given::default(), tier, cx);
        let trip = picked_folder(&run, "Trip");
        if let Some(row) = row {
            (run.agents).update(cx, |agents, cx| agents.add_folder(row, &trip, cx));
        }
        add(&run, &agent, granting(&trip), cx);
        let path = trip.to_string_lossy().into_owned();
        assert_eq!(
            told(&run, &agent, cx),
            Some(added_told(&[trip], edits)),
            "{name}"
        );
        let right = match edits {
            true => "you can read and edit it.",
            false => "you can read it, not edit it.",
        };
        let said = told(&run, &agent, cx).unwrap();
        assert!(
            said.starts_with(&format!("The user added \"{path}\"")),
            "{name}"
        );
        assert!(said.ends_with(right), "{name}: {said}");
    }
}

#[gpui::test]
fn files_added_mid_thread_are_copied_said_and_told_by_their_copies(cx: &mut TestAppContext) {
    let (run, agent) = going("add-files", Given::default(), Tier::Work, cx);
    let notes = picked_file(&run, "a", "notes.txt", "Seat 41A");
    let more = picked_file(&run, "b", "notes.txt", "Seat 41B");
    let picked = Picked {
        pages: Vec::new(),
        files: vec![notes, more],
        folder: None,
    };
    add(&run, &agent, picked, cx);
    let into = (run.agents).read_with(cx, |agents, _| agents.attached_dir(&agent));
    let copies = [into.join("notes.txt"), into.join("notes 2.txt")];
    assert_eq!(std::fs::read_to_string(&copies[0]).unwrap(), "Seat 41A");
    assert_eq!(std::fs::read_to_string(&copies[1]).unwrap(), "Seat 41B");
    assert_eq!(told(&run, &agent, cx), Some(added_told(&copies, false)));
    assert_eq!(reads(&run, &agent, cx), [into.clone()]);

    let plan = picked_file(&run, "c", "plan.md", "Lisbon");
    let picked = Picked {
        pages: Vec::new(),
        files: vec![plan],
        folder: None,
    };
    add(&run, &agent, picked, cx);
    assert!(into.join("plan.md").is_file());
    let added = |what| IloKind::Added { what };
    let said = [
        added(LeftOut::Files(2)),
        added(LeftOut::File("plan.md".into())),
    ];
    assert_eq!(lines(&run, &agent, cx), said);
    assert_eq!(
        shown_files(&run, &agent, cx),
        ["notes.txt", "notes.txt", "plan.md"]
    );
    let started = tier::started_logged(Tier::Work, Default::default());
    let logs = [started.as_str(), "You added 2 files", "You added a file"];
    assert_eq!(logged(&run, &agent, cx), logs);
    let both = format!(
        "{}\n\n{}",
        added_told(&copies, false),
        added_told(&[into.join("plan.md")], false)
    );
    assert_eq!(told(&run, &agent, cx), Some(both));
}

#[gpui::test]
fn a_second_folder_takes_the_first_ones_place_and_both_are_said(cx: &mut TestAppContext) {
    let (run, agent) = going("add-swap", folder(), Tier::Work, cx);
    let trip = picked_folder(&run, "Trip");
    add(&run, &agent, granting(&trip), cx);
    assert_eq!(in_use(&run, cx), [("Trip".to_string(), agent.clone())]);
    let said = [
        IloKind::Revoked {
            folder: FOLDER.into(),
        },
        IloKind::Added {
            what: LeftOut::Folder("Trip".into()),
        },
    ];
    assert_eq!(lines(&run, &agent, cx), said);
    let started = tier::started_logged(Tier::Work, Default::default());
    let logs = [started.as_str(), REVOKED_LOGGED, "You added a folder"];
    assert_eq!(logged(&run, &agent, cx), logs);
    let both = format!(
        "{}\n\n{}",
        crate::agents::task::revoke::revoked_told(true, false),
        added_told(&[trip], true)
    );
    assert_eq!(told(&run, &agent, cx), Some(both));
}

#[gpui::test]
fn a_folder_ilo_doesnt_give_isnt_added_mid_thread(cx: &mut TestAppContext) {
    let (run, agent) = going("add-never", Given::default(), Tier::Work, cx);
    let tasks = (run.agents).read_with(cx, |agents, _| agents.tasks_dir());
    let own = tasks.join("Kept elsewhere");
    std::fs::create_dir_all(&own).unwrap();
    let refused = [
        Granted::at_for_test(own.canonicalize().unwrap()),
        Granted::named_for_test("Kept elsewhere"),
    ];
    for folder in refused {
        let picked = Picked {
            pages: Vec::new(),
            files: Vec::new(),
            folder: Some(folder),
        };
        add(&run, &agent, picked, cx);
    }
    assert_eq!(in_use(&run, cx), []);
    assert_eq!(lines(&run, &agent, cx), []);
    assert_eq!(told(&run, &agent, cx), None);
    let started = tier::started_logged(Tier::Work, Default::default());
    assert_eq!(logged(&run, &agent, cx), [started.as_str()]);
}

#[gpui::test]
fn a_file_removed_from_the_thread_goes_with_its_copy(cx: &mut TestAppContext) {
    let (run, agent) = going("remove-file", Given::default(), Tier::Work, cx);
    let notes = picked_file(&run, "a", "notes.txt", "Seat 41A");
    let plan = picked_file(&run, "b", "plan.md", "Lisbon");
    let picked = Picked {
        pages: Vec::new(),
        files: vec![notes, plan],
        folder: None,
    };
    add(&run, &agent, picked, cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, NEXT, cx));
    run.ran(2);
    run.finish(&agent, cx);
    let into = (run.agents).read_with(cx, |agents, _| agents.attached_dir(&agent));

    let remove = |at, cx: &mut TestAppContext| {
        (run.agents).update(cx, |agents, cx| {
            agents.task_action(&agent, TaskAction::RemoveFile(at), cx)
        })
    };
    remove(0, cx);
    assert!(!into.join("notes.txt").exists(), "its copy stayed");
    assert!(into.join("plan.md").is_file());
    assert_eq!(shown_files(&run, &agent, cx), ["plan.md"]);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, NEXT, cx));
    run.ran(3);
    run.finish(&agent, cx);

    remove(0, cx);
    assert!(shown_files(&run, &agent, cx).is_empty());
    assert!(reads(&run, &agent, cx).is_empty());
    assert!(!into.exists(), "the copies' folder stayed");
    remove(0, cx);
    assert_eq!(
        lines(&run, &agent, cx),
        [
            IloKind::Added {
                what: LeftOut::Files(2)
            },
            IloKind::Removed {
                what: LeftOut::File("notes.txt".into())
            },
            IloKind::Removed {
                what: LeftOut::File("plan.md".into())
            },
        ]
    );
    let started = tier::started_logged(Tier::Work, Default::default());
    let logs = [
        started.as_str(),
        "You added 2 files",
        "You removed a file",
        "You removed a file",
    ];
    assert_eq!(logged(&run, &agent, cx), logs);
    assert_eq!(
        told(&run, &agent, cx),
        Some(removed_told(&[into.join("plan.md")]))
    );
}

#[gpui::test]
fn files_removed_together_are_one_line_and_each_is_told(cx: &mut TestAppContext) {
    let (run, agent) = going("remove-files", Given::default(), Tier::Work, cx);
    let notes = picked_file(&run, "a", "notes.txt", "Seat 41A");
    let plan = picked_file(&run, "b", "plan.md", "Lisbon");
    let picked = Picked {
        pages: Vec::new(),
        files: vec![notes, plan],
        folder: None,
    };
    add(&run, &agent, picked, cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, NEXT, cx));
    run.ran(2);
    run.finish(&agent, cx);
    let into = (run.agents).read_with(cx, |agents, _| agents.attached_dir(&agent));
    for _ in 0..2 {
        (run.agents).update(cx, |agents, cx| {
            agents.task_action(&agent, TaskAction::RemoveFile(0), cx)
        });
    }
    assert_eq!(
        lines(&run, &agent, cx),
        [
            IloKind::Added {
                what: LeftOut::Files(2)
            },
            IloKind::Removed {
                what: LeftOut::Files(2)
            },
        ]
    );
    let told_now = format!(
        "{}\n\n{}",
        removed_told(&[into.join("notes.txt")]),
        removed_told(&[into.join("plan.md")])
    );
    assert_eq!(told(&run, &agent, cx), Some(told_now));
    let removed = logged(&run, &agent, cx);
    assert_eq!(removed[removed.len() - 2..], ["You removed a file"; 2]);
}

#[gpui::test]
fn a_copy_that_fails_mid_thread_is_said_in_the_conversation(cx: &mut TestAppContext) {
    let (run, agent) = going("copy-fails", Given::default(), Tier::Work, cx);
    let gone = |name: &str| {
        let file = picked_file(&run, name, name, "gone");
        std::fs::remove_file(&file).unwrap();
        file
    };
    let picked = Picked {
        pages: Vec::new(),
        files: vec![gone("notes.txt")],
        folder: None,
    };
    add(&run, &agent, picked, cx);
    let picked = Picked {
        pages: Vec::new(),
        files: vec![gone("a.txt"), gone("b.txt")],
        folder: None,
    };
    add(&run, &agent, picked, cx);
    assert_eq!(
        lines(&run, &agent, cx),
        [
            IloKind::NotCopiedHere {
                what: LeftOut::File("notes.txt".into())
            },
            IloKind::NotCopiedHere {
                what: LeftOut::Files(2)
            },
        ]
    );
    assert!(shown_files(&run, &agent, cx).is_empty());
    assert_eq!(told(&run, &agent, cx), None);
    let started = tier::started_logged(Tier::Work, Default::default());
    assert_eq!(logged(&run, &agent, cx), [started.as_str()]);
}

#[test]
fn a_removal_is_logged_with_no_name_and_told_by_its_path() {
    assert_eq!(removed_logged(1), "You removed a file");
    assert_eq!(removed_logged(3), "You removed 3 files");
    assert_eq!(
        removed_told(&[PathBuf::from("/t/notes.txt")]),
        "The user removed \"/t/notes.txt\" from this thread. You can no longer read it."
    );
}

#[test]
fn an_add_is_logged_by_what_with_no_name() {
    let folder = files::Names {
        folder: Some("Trip".into()),
        files: Vec::new(),
    };
    let file = files::Names {
        folder: None,
        files: vec!["plan.md".into()],
    };
    let three = files::Names {
        folder: None,
        files: vec!["a".into(), "b".into(), "c".into()],
    };
    assert_eq!(added_logged(&folder), "You added a folder");
    assert_eq!(added_logged(&file), "You added a file");
    assert_eq!(added_logged(&three), "You added 3 files");
}

fn sent_raw(run: &Run, to: usize, count: usize) -> Vec<Value> {
    let path = beside(&run.program, &format!("in.{to}"));
    for _ in 0..500 {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.lines().count() >= count && text.ends_with('\n') {
            return (text.lines())
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("run {to} wasn't sent {count} messages");
}

#[gpui::test]
fn images_pasted_with_a_reply_go_with_it(cx: &mut TestAppContext) {
    use crate::agents::picture::{Kind, Picture};
    let picture = Picture {
        kind: Kind::Png,
        bytes: std::sync::Arc::from(&b"png"[..]),
        name: None,
    };
    let image = serde_json::json!({
        "type": "image",
        "source": { "type": "base64", "media_type": "image/png", "data": "cG5n" },
    });
    let (run, agent) = going("pictures", Given::default(), Tier::Work, cx);
    (run.agents).update(cx, |agents, cx| {
        agents.task_action(&agent, TaskAction::Pictures(vec![picture.clone()]), cx);
        agents.reply(&agent, NEXT, cx)
    });
    let lines = sent_raw(&run, 1, 2);
    let content = &lines[1]["message"]["content"];
    assert_eq!(content[0]["text"], NEXT);
    assert_eq!(content[1], image);
    let you = (run.talk(&agent, cx).lines.into_iter())
        .filter_map(|line| match line {
            Line::You(text, images) if text == NEXT => Some(images),
            _ => None,
        })
        .next_back()
        .expect("the message's line");
    let titles: Vec<String> = you.iter().map(|chip| chip.title.to_string()).collect();
    assert_eq!(titles, ["Image"]);
    assert!(!ran(&run, 2), "it went to the run under way");
    run.finish(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.reply(&agent, "And the aisle", cx));
    assert_eq!(
        sent_raw(&run, 1, 3)[2]["message"]["content"],
        "And the aisle"
    );
    run.finish(&agent, cx);
    let trip = picked_folder(&run, "Trip");
    add(&run, &agent, granting(&trip), cx);
    (run.agents).update(cx, |agents, cx| {
        agents.task_action(&agent, TaskAction::Pictures(vec![picture]), cx);
        agents.reply(&agent, NEXT, cx)
    });
    let first = &sent_raw(&run, 2, 1)[0]["message"]["content"];
    assert_eq!(first[1], image, "{first}");
}
