use std::path::PathBuf;

use super::*;
use crate::agents::file_calls::REACH_CHANGED;
use crate::agents::files::Row;
use crate::agents::files::read::{PDF_LOCKED, PDF_READ, Pdf};
use crate::agents::ready::{Found, Ready};
use crate::agents::task::State;
use crate::agents::wall::Granted;

struct Thread {
    agents: Entity<Agents>,
    browser: Rc<Made>,
    agent: String,
    base: PathBuf,
}

impl Thread {
    fn new(name: &str, cli: Cli, tier: Tier, cx: &mut TestAppContext) -> Thread {
        let root = match cfg!(target_os = "macos") {
            true => PathBuf::from(std::env::var_os("HOME").unwrap()).join("Library/Caches"),
            false => std::env::temp_dir(),
        };
        let base = root.join(format!("ilo-file-tools-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&base);
        for (path, bytes) in [
            ("home/Taxes/notes.txt", &b"first\nsecond\n"[..]),
            ("home/Taxes/statement.pdf", b"%PDF-1.7 the statement"),
            ("home/Elsewhere/receipt.txt", b"a receipt"),
        ] {
            let path = base.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let base = base.canonicalize().unwrap();
        let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
        let agents = agents(&browser, &configs, None, cx);
        agents.update(cx, |agents, cx| {
            agents.set_threads(true, cx);
            for cli in Cli::ALL {
                let found = Found {
                    ready: Ready::SignedIn,
                    ..Default::default()
                };
                agents.tasks.found.insert(cli, found);
            }
            agents.tasks.dir = Some(base.join("profile"));
        });
        let agent = agents
            .update(cx, |agents, cx| {
                agents.start_task(cli, "Send the statement", None, 1, tier, cx)
            })
            .expect("started");
        let folder = Granted::at_for_test(base.join("home/Taxes"));
        agents.update(cx, |agents, _| {
            let task = agents.task_mut(&agent).unwrap();
            task.state = State::Working;
            task.files.folder = Some(folder);
        });
        Thread {
            agents,
            browser,
            agent,
            base,
        }
    }

    fn at(&self, path: &str) -> String {
        self.base.join(path).to_string_lossy().into_owned()
    }

    fn call(
        &self,
        tool: &str,
        arguments: Value,
        cx: &mut TestAppContext,
    ) -> (u64, mpsc::Receiver<ToolResult>) {
        self.call_then(tool, arguments, |_, _| {}, cx)
    }

    fn call_then(
        &self,
        tool: &str,
        arguments: Value,
        change: impl FnOnce(&mut Agents, &mut gpui::Context<Agents>),
        cx: &mut TestAppContext,
    ) -> (u64, mpsc::Receiver<ToolResult>) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (reply, answer) = mpsc::channel();
        let call = Call {
            id,
            agent: self.agent.clone(),
            connection: 1,
            tool: tool.into(),
            arguments,
            reply,
            at: std::time::Instant::now(),
        };
        self.agents.update(cx, |agents, cx| {
            agents.handle(Event::Call(call), cx);
            change(agents, cx);
        });
        cx.run_until_parked();
        (id, answer)
    }

    fn answer(
        &self,
        id: u64,
        answer: mpsc::Receiver<ToolResult>,
        cx: &mut TestAppContext,
    ) -> ToolResult {
        let result = answer.try_recv().expect("answered");
        let answered = Event::Answered {
            agent: self.agent.clone(),
            id,
            at: std::time::Instant::now(),
            error: result.error.then(|| result.text.clone()),
            kind: result.kind,
            image: result.image.clone(),
            notes: None,
        };
        (self.agents).update(cx, |agents, cx| agents.handle(answered, cx));
        result
    }

    fn read(&self, path: &str, cx: &mut TestAppContext) -> ToolResult {
        let (id, answer) = self.call("read_file", json!({ "path": path }), cx);
        self.answer(id, answer, cx)
    }

    fn set(&self, tier: Tier, cx: &mut TestAppContext) {
        let agent = self.agent.clone();
        (self.agents).update(cx, |agents, cx| agents.set_tier(&agent, tier, cx));
    }

    fn steps(&self, cx: &mut TestAppContext) -> Vec<(String, String, bool)> {
        (self.agents).read_with(cx, |agents, _| {
            (agents.task(&self.agent).unwrap().trace.iter())
                .map(|step| {
                    let tense = match (step.ended, &step.error) {
                        (None, _) => tools::Tense::Now,
                        (Some(_), None) => tools::Tense::Done,
                        (Some(_), Some(_)) => tools::Tense::Failed,
                    };
                    (
                        step.did.tool.clone(),
                        tools::step_title(&step.did, tense),
                        step.picture.is_some(),
                    )
                })
                .collect()
        })
    }

    fn log(&self, cx: &mut TestAppContext) -> Vec<(String, String, String, String)> {
        (self.agents).read_with(cx, |agents, _| {
            (agents.activity(&self.agent))
                .map(|entry| {
                    let each = [&entry.action, &entry.site, &entry.target, &entry.refused];
                    let [action, site, target, refused] = each.map(|text| text.to_string());
                    (action, site, target, refused)
                })
                .collect()
        })
    }

    fn uploads(&self) -> PathBuf {
        self.base.join("profile/Tasks/Uploads").join(&self.agent)
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.base);
    }
}

#[gpui::test]
fn an_outside_agent_has_no_file_tools(cx: &mut TestAppContext) {
    let outside = tools::list("claude-code");
    let upload = (outside.as_array().unwrap().iter())
        .find(|tool| tool["name"] == "upload")
        .unwrap();
    assert!(upload.pointer("/inputSchema/properties/files").is_none());
    for tool in tools::FILE_TOOLS {
        assert!(
            !tools::names("claude-code").contains(&tool.to_string()),
            "{tool}"
        );
        assert!(tools::names("task-1").contains(&tool.to_string()), "{tool}");
    }
    let (agents, browser, _) = connected(cx);
    let read = call(
        &agents,
        "claude-code",
        "read_file",
        json!({ "path": "/etc/hosts" }),
        cx,
    );
    cx.run_until_parked();
    assert!(read.recv().unwrap().error);
    let upload = json!({ "tab": 20, "ref": "e1", "files": ["/etc/hosts"] });
    let put = call(&agents, "claude-code", "upload", upload, cx);
    cx.run_until_parked();
    assert!(put.recv().unwrap().error);
    assert!(browser.puts.borrow().is_empty() && browser.pdf_reads.borrow().is_empty());
}

#[gpui::test]
fn a_thread_reads_a_text_file_in_its_folder(cx: &mut TestAppContext) {
    let thread = Thread::new("text", Cli::Claude, Tier::Work, cx);
    let read = thread.read("notes.txt", cx);
    assert_eq!(read, ToolResult::text("1\tfirst\n2\tsecond\n"));
    let steps = thread.steps(cx);
    assert_eq!(
        steps.last().unwrap(),
        &(
            "read_file".into(),
            "Read \u{201c}notes.txt\u{201d}".into(),
            false
        )
    );
    let log = thread.log(cx);
    assert_eq!(
        log.first().unwrap(),
        &(
            "read_file".into(),
            String::new(),
            String::new(),
            String::new()
        )
    );
}

#[gpui::test]
fn revoking_the_folder_before_a_read_finishes_withholds_the_result(cx: &mut TestAppContext) {
    let thread = Thread::new("revoke-read", Cli::Claude, Tier::Work, cx);
    let (id, reply) = thread.call_then(
        "read_file",
        json!({ "path": "notes.txt" }),
        |agents, cx| agents.revoke_folder(&thread.agent, cx),
        cx,
    );
    assert_eq!(
        thread.answer(id, reply, cx),
        ToolResult::error(REACH_CHANGED)
    );
    assert!(
        thread
            .steps(cx)
            .last()
            .unwrap()
            .1
            .starts_with("Couldn't read")
    );
    assert!(thread.read(&thread.at("home/Taxes/notes.txt"), cx).error);
}

#[gpui::test]
fn revoking_while_the_engine_reads_a_pdf_withholds_text_and_pictures(cx: &mut TestAppContext) {
    let thread = Thread::new("revoke-pdf", Cli::Claude, Tier::Full, cx);
    let (id, reply) = thread.call("read_file", json!({ "path": "statement.pdf" }), cx);
    let read = thread.browser.pdf_reads.borrow()[0].0;
    thread.agents.update(cx, |agents, cx| {
        agents.revoke_folder(&thread.agent, cx);
        agents.pdf_read_done(
            read,
            Pdf {
                result: PDF_READ,
                page_count: 1,
                pages: vec![("Private marker".into(), Some(vec![1, 2, 3]))],
            },
            cx,
        );
    });
    assert_eq!(
        thread.answer(id, reply, cx),
        ToolResult::error(REACH_CHANGED)
    );
    assert!(thread.read(&thread.at("home/Taxes/notes.txt"), cx).error);
}

#[gpui::test]
fn revoking_before_the_upload_copy_arrives_drops_the_field_and_copy(cx: &mut TestAppContext) {
    let thread = Thread::new("revoke-upload", Cli::Claude, Tier::Work, cx);
    at_the_form(&thread, cx);
    let (id, reply) = thread.call(
        "upload",
        json!({ "tab": 30, "ref": "e1", "files": ["notes.txt"] }),
        cx,
    );
    let request = thread.browser.pages.borrow().last().unwrap().1;
    let field = json!({ "field": 7.0, "label": "Statement", "site": "jobs.example" });
    thread.agents.update(cx, |agents, cx| {
        agents.page_done(request, field.to_string(), None, cx);
        agents.revoke_folder(&thread.agent, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        thread.answer(id, reply, cx),
        ToolResult::error(REACH_CHANGED)
    );
    assert!(thread.browser.puts.borrow().is_empty());
    assert_eq!(*thread.browser.dropped.borrow(), [7]);
    let uploads = thread.uploads();
    assert!(!uploads.exists() || std::fs::read_dir(uploads).unwrap().next().is_none());
}

#[gpui::test]
fn replacing_a_folder_at_the_same_path_never_grants_its_files(cx: &mut TestAppContext) {
    let thread = Thread::new("replaced", Cli::Claude, Tier::Full, cx);
    let path = thread.base.join("home/Taxes");
    let picked = Granted::at_for_test(path.clone());
    std::fs::rename(&path, thread.base.join("home/Moved")).unwrap();
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("notes.txt"), "A different folder").unwrap();
    assert!(
        thread
            .agents
            .read_with(cx, |a, _| a.not_given(&picked).is_some())
    );
    let answer = thread.read("notes.txt", cx);
    assert!(answer.error && !answer.text.contains("different folder"));
}

#[gpui::test]
fn an_enclosing_folder_rule_limits_the_task_and_removal_revokes_it(cx: &mut TestAppContext) {
    let thread = Thread::new("narrow", Cli::Claude, Tier::Full, cx);
    let home = thread.base.join("home");
    let chosen = Granted::at_for_test(home.join("Taxes"));
    thread.agents.update(cx, |a, cx| {
        assert!(a.add_folder(Row::Change, &home, cx));
        assert_eq!(a.folder_row(&chosen), Row::Change);
    });
    let (id, reply) = thread.call_then(
        "read_file",
        json!({ "path": "notes.txt" }),
        |a, cx| {
            assert!(a.add_folder(Row::Read, &home, cx));
            assert_eq!(a.folder_row(&chosen), Row::Read);
        },
        cx,
    );
    assert_eq!(
        thread.answer(id, reply, cx),
        ToolResult::error(REACH_CHANGED)
    );
    assert!(!thread.read("notes.txt", cx).error);
    thread
        .agents
        .update(cx, |a, cx| a.remove_folder(Row::Read, 0, cx));
    assert!(thread.read(&thread.at("home/Taxes/notes.txt"), cx).error);
    assert_eq!(
        std::fs::read_to_string(home.join("Taxes/notes.txt")).unwrap(),
        "first
second
"
    );
}

#[gpui::test]
fn a_level_lowered_mid_turn_refuses_the_next_read(cx: &mut TestAppContext) {
    let thread = Thread::new("lowered", Cli::Claude, Tier::Full, cx);
    let receipt = thread.at("home/Elsewhere/receipt.txt");
    assert!(thread.read(&receipt, cx).error);
    thread.set(Tier::Work, cx);
    let refused = thread.read(&receipt, cx);
    assert!(
        refused.error && !refused.text.contains("receipt"),
        "{refused:?}"
    );
    assert_eq!(
        thread.steps(cx).last().unwrap().1,
        "Couldn't read \u{201c}receipt.txt\u{201d}: add its folder first"
    );
}

#[gpui::test]
fn a_pdf_is_read_by_the_engine_and_its_pictures_go_to_the_model_alone(cx: &mut TestAppContext) {
    let thread = Thread::new("pdf", Cli::Claude, Tier::Work, cx);
    let (id, answer) = thread.call(
        "read_file",
        json!({ "path": "statement.pdf", "pages": "2-3" }),
        cx,
    );
    let (read, bytes, first, count) = thread.browser.pdf_reads.borrow()[0].clone();
    assert_eq!(
        (bytes.as_slice(), first, count),
        (&b"%PDF-1.7 the statement"[..], 1, 2)
    );
    assert!(answer.try_recv().is_err(), "it answered before the engine");
    let pdf = Pdf {
        result: PDF_READ,
        page_count: 3,
        pages: vec![
            ("Totals".into(), None),
            (String::new(), Some(vec![0xff, 0xd8, 0xff])),
        ],
    };
    (thread.agents).update(cx, |agents, cx| agents.pdf_read_done(read, pdf, cx));
    let read = thread.answer(id, answer, cx);
    assert!(!read.error, "{read:?}");
    assert!(
        read.text.starts_with("Page 2 of 3\n\nTotals"),
        "{}",
        read.text
    );
    assert_eq!(
        (read.image.as_deref(), read.pictures.as_slice()),
        (None, &["/9j/".to_string()][..])
    );
    let parts = read.to_json()["content"].as_array().unwrap().clone();
    assert_eq!(parts.last().unwrap()["type"], "image");
    let step = thread.steps(cx).last().unwrap().clone();
    assert_eq!(
        step,
        (
            "read_file".into(),
            "Read \u{201c}statement.pdf\u{201d} \u{b7} pages 2\u{2013}3 of 3".into(),
            false
        )
    );
}

#[gpui::test]
fn a_pdf_not_read_says_so_and_a_never_listed_one_reaches_no_engine(cx: &mut TestAppContext) {
    let thread = Thread::new("locked", Cli::Claude, Tier::Full, cx);
    let (id, answer) = thread.call("read_file", json!({ "path": "statement.pdf" }), cx);
    let read = thread.browser.pdf_reads.borrow()[0].0;
    let locked = Pdf {
        result: PDF_LOCKED,
        ..Default::default()
    };
    (thread.agents).update(cx, |agents, cx| agents.pdf_read_done(read, locked, cx));
    let read = thread.answer(id, answer, cx);
    assert!(read.error && read.text.contains("password"), "{read:?}");
    assert_eq!(
        thread.steps(cx).last().unwrap().1,
        "Couldn't read \u{201c}statement.pdf\u{201d}: it's locked with a password"
    );
    let profile = thread.base.join("profile/Tasks/kept.pdf");
    std::fs::create_dir_all(profile.parent().unwrap()).unwrap();
    std::fs::write(&profile, "%PDF-1.7 the thread's own").unwrap();
    let never = thread.read(&profile.to_string_lossy(), cx);
    assert!(never.error, "{never:?}");
    assert_eq!(thread.browser.pdf_reads.borrow().len(), 1);
}

fn at_the_form(thread: &Thread, cx: &mut TestAppContext) {
    (thread.browser.tabs.borrow_mut()).push((30, 100, "Apply", "https://jobs.example/apply"));
    let tree = json!({ "nodes": [
        { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Apply" },
          "childIds": ["2"] },
        { "nodeId": "2", "role": { "value": "button" }, "name": { "value": "Statement" },
          "backendDOMNodeId": 61 },
    ]});
    let (id, answer) = thread.call("snapshot", json!({ "tab": 30 }), cx);
    let request = thread.browser.pages.borrow().last().unwrap().1;
    (thread.agents).update(cx, |agents, cx| {
        agents.page_done(request, tree.to_string(), None, cx)
    });
    assert!(!thread.answer(id, answer, cx).error);
}

fn upload(
    thread: &Thread,
    files: Value,
    cx: &mut TestAppContext,
) -> (u64, mpsc::Receiver<ToolResult>) {
    let (id, answer) = thread.call(
        "upload",
        json!({ "tab": 30, "ref": "e1", "files": files }),
        cx,
    );
    let request = thread.browser.pages.borrow().last().unwrap().1;
    let field = json!({ "field": 7.0, "label": "Statement", "site": "jobs.example" });
    (thread.agents).update(cx, |agents, cx| {
        agents.page_done(request, field.to_string(), None, cx)
    });
    cx.run_until_parked();
    (id, answer)
}

#[gpui::test]
fn a_threads_file_goes_into_the_field_as_its_copy(cx: &mut TestAppContext) {
    let thread = Thread::new("upload", Cli::Claude, Tier::Work, cx);
    at_the_form(&thread, cx);
    let (id, answer) = upload(&thread, json!(["statement.pdf"]), cx);
    let (field, copies) = thread.browser.puts.borrow()[0].clone();
    assert_eq!(field, 7);
    assert!(copies[0].starts_with(thread.uploads()), "{copies:?}");
    assert_eq!(
        std::fs::read(&copies[0]).unwrap(),
        b"%PDF-1.7 the statement"
    );
    assert!(answer.try_recv().is_err(), "it answered before the core");
    (thread.agents).update(cx, |agents, cx| agents.file_field_done(7, 0, 1, cx));
    let put = thread.answer(id, answer, cx);
    assert!(!put.error, "{put:?}");
    assert_eq!(
        thread.steps(cx).last().unwrap().1,
        "Uploaded \u{201c}statement.pdf\u{201d} to jobs.example"
    );
    let entry = thread.log(cx).first().unwrap().clone();
    assert_eq!(
        entry,
        (
            "upload".into(),
            "jobs.example".into(),
            "statement.pdf".into(),
            String::new()
        )
    );
    let agent = thread.agent.clone();
    (thread.agents).update(cx, |agents, cx| agents.dismiss_task(&agent, cx));
    cx.run_until_parked();
    assert!(!thread.uploads().exists(), "its copies outlived it");
}

#[gpui::test]
fn a_file_outside_its_folders_is_refused_and_nothing_goes_in(cx: &mut TestAppContext) {
    let thread = Thread::new("outside", Cli::Claude, Tier::Work, cx);
    at_the_form(&thread, cx);
    let receipt = thread.at("home/Elsewhere/receipt.txt");
    let (id, answer) = upload(&thread, json!([receipt]), cx);
    let refused = thread.answer(id, answer, cx);
    assert!(
        refused.error && refused.text.starts_with("Not done:"),
        "{refused:?}"
    );
    assert!(thread.browser.puts.borrow().is_empty());
    assert!(
        thread.browser.dropped.borrow().contains(&7),
        "the core kept the field"
    );
    let line = thread.steps(cx).last().unwrap().1.clone();
    assert!(
        line.starts_with("Couldn't upload to jobs.example: \u{201c}receipt.txt\u{201d}"),
        "{line}"
    );
    let entry = thread.log(cx).first().unwrap().clone();
    assert_eq!(
        (entry.0.as_str(), entry.1.as_str(), entry.2.as_str()),
        ("upload", "jobs.example", "receipt.txt")
    );
    assert!(
        !entry.3.contains("Elsewhere") && !entry.3.contains('/'),
        "{entry:?}"
    );
    assert!(!thread.uploads().join("1").exists());
}

fn scoped_thread(name: &str, row: Row, cx: &mut TestAppContext) -> Thread {
    let thread = Thread::new(name, Cli::Claude, Tier::Work, cx);
    let home = thread.base.join("home/Taxes");
    thread.agents.update(cx, |a, cx| {
        assert!(a.add_folder(row, &home, cx));
        let v = a.folder_version(&thread.agent);
        a.choose_task_folder(&thread.agent, 1, 0, v, cx).unwrap();
        let task = a.task(&thread.agent).unwrap();
        assert!(task.files.folder.is_none());
        assert!(
            a.folders_in_use()
                .iter()
                .any(|e| e.agent.as_ref() == thread.agent && e.folder.as_ref() == "Taxes")
        );
    });
    thread
}

fn decide_file(thread: &Thread, approve: bool, cx: &mut TestAppContext) {
    thread.agents.update(cx, |a, cx| {
        let reviews = a.tool_reviews(Some(&thread.agent));
        assert_eq!(reviews.len(), 1);
        assert!(reviews[0].detail.contains("notes.txt"));
        a.answer_tool(reviews[0].id, approve, cx);
        a.answer_tool(reviews[0].id, true, cx);
        assert!(a.tool_reviews(Some(&thread.agent)).is_empty());
    });
    cx.run_until_parked();
}

#[gpui::test]
fn cleared_task_activity_stays_out_of_the_log_but_keeps_task_history(cx: &mut TestAppContext) {
    let t = scoped_thread("share-activity", Row::Read, cx);
    t.agents.update(cx, |a, cx| {
        let seen = a.inspect_activity("Default");
        let entry = seen
            .iter()
            .find(|row| {
                row.task.as_deref() == Some(&t.agent)
                    && row.action == "Shared a folder with the task"
            })
            .unwrap();
        let id = entry.id;
        assert!(entry.held);
        assert_eq!(a.clear_activity("Work", &[id], cx), 0);
        assert_eq!(a.clear_activity("Default", &[id], cx), 1);
        assert_eq!(a.clear_activity("Default", &[id], cx), 0);
        assert!(a.log.iter().any(|e| e.id == id));
        assert!(a.inspect_activity("Default").iter().all(|row| row.id != id));
        assert!(a.folder_session(&t.agent, 1).is_some());
    });
}

#[gpui::test]
fn file_reviews_stay_with_their_profile_and_cannot_be_cancelled_from_another(
    cx: &mut TestAppContext,
) {
    let t = scoped_thread("share-profile", Row::Read, cx);
    let (id, answer) = t.call("read_file", json!({"path":"notes.txt"}), cx);
    t.agents.update(cx, |a, cx| {
        t.browser
            .profiles
            .borrow_mut()
            .extend([(7, "Work"), (8, "Default")]);
        let request = a.tool_reviews_in(1, None).pop().expect("a review");
        assert!(request.detail.contains("second"));
        assert_eq!(request.confirm, "Share with CLI");
        assert!(a.tool_reviews_in(7, None).is_empty());
        t.browser.front.set(Some(7));
        assert!(a.tool_reviews_in(1, None).is_empty());
        assert!(a.tool_reviews_in(7, None).is_empty());
        a.answer_tool_in(1, request.id, true, cx);
        a.answer_tool_in(7, request.id, false, cx);
        assert!(answer.try_recv().is_err());
        t.browser.private.borrow_mut().push(8);
        t.browser.front.set(Some(8));
        assert!(a.tool_reviews_in(8, None).is_empty());
        a.answer_tool_in(8, request.id, true, cx);
        assert!(answer.try_recv().is_err());
        t.browser.private.borrow_mut().clear();
        assert_eq!(a.tool_reviews_in(8, Some(&t.agent)).len(), 1);
        a.answer_tool_in(8, request.id, true, cx);
    });
    let outcome = t.answer(id, answer, cx);
    assert!(!outcome.error && outcome.text.contains("second"));
}

#[gpui::test]
fn a_tier_round_trip_never_reopens_writing_and_a_model_change_ends_the_session(
    cx: &mut TestAppContext,
) {
    use crate::agents::task::TaskAction;
    let t = scoped_thread("share-roundtrip", Row::Change, cx);
    t.agents.update(cx, |a, cx| {
        assert!(a.folder_session(&t.agent, 1).unwrap().writable);
        a.task_mut(&t.agent).unwrap().ended = Some(SystemTime::now());
        a.set_tier(&t.agent, Tier::Look, cx);
        a.set_tier(&t.agent, Tier::Work, cx);
        a.task_mut(&t.agent).unwrap().ended = None;
        assert!(!a.folder_session(&t.agent, 1).unwrap().writable);
    });
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    assert!(t.answer(id, answer, cx).error);
    t.agents.update(cx, |a, cx| {
        a.choose_task_folder(&t.agent, 1, 0, a.folder_version(&t.agent), cx)
            .unwrap();
        assert!(a.folder_session(&t.agent, 1).unwrap().writable);
        for cli in [Cli::Agy, Cli::Claude] {
            a.tasks.found.insert(
                cli,
                Found {
                    ready: Ready::SignedIn,
                    ..Default::default()
                },
            );
            a.task_action(
                &t.agent,
                TaskAction::PickModel(cli.id().into(), String::new()),
                cx,
            );
            assert_eq!(a.task(&t.agent).unwrap().cli(), Some(cli));
            assert!(a.task(&t.agent).unwrap().folder_session.is_none());
            assert!(a.folders_in_use().is_empty());
        }
    });
}

#[gpui::test]
fn disabling_a_profile_discards_pending_files_and_requires_a_new_folder_grant(
    cx: &mut TestAppContext,
) {
    let t = scoped_thread("end-profile", Row::Change, cx);
    let key = crate::agents::profiles::THREADS;
    t.browser
        .profile_list
        .borrow_mut()
        .extend([(1, "Default", "Default"), (2, "Work", "Work")]);
    let (id, answer) = t.call_then(
        "edit_file",
        edit_request(),
        |a, cx| {
            a.set_profile_allowed(key, "Work", false, cx);
            assert!(a.folder_session(&t.agent, 1).is_some());
            a.set_profile_allowed(key, "Work", true, cx);
            a.set_profile_allowed(key, "Default", false, cx);
            assert!(a.folders_in_use().is_empty());
            assert!(
                a.choose_task_folder(&t.agent, 1, 0, a.folder_version(&t.agent), cx)
                    .is_err()
            );
            a.set_profile_allowed(key, "Default", true, cx);
        },
        cx,
    );
    assert!(t.answer(id, answer, cx).error);
    t.agents.update(cx, |a, cx| {
        assert!(a.tool_reviews(None).is_empty());
        assert!(a.folder_session(&t.agent, 1).is_none());
        a.choose_task_folder(&t.agent, 1, 0, a.folder_version(&t.agent), cx)
            .unwrap();
    });
}

#[gpui::test]
fn a_directly_attached_folder_ends_on_stop_archive_or_change_of_model(cx: &mut TestAppContext) {
    use crate::agents::task::TaskAction;
    for action in ["stop", "archive", "model"] {
        let t = Thread::new(action, Cli::Claude, Tier::Work, cx);
        t.agents.update(cx, |a, cx| {
            assert!(a.task(&t.agent).unwrap().files.folder.is_some());
            match action {
                "stop" => a.stop_task(&t.agent, cx),
                "archive" => a.dismiss_task(&t.agent, cx),
                _ => {
                    a.tasks.found.insert(
                        Cli::Agy,
                        Found {
                            ready: Ready::SignedIn,
                            ..Default::default()
                        },
                    );
                    a.task_action(
                        &t.agent,
                        TaskAction::PickModel(Cli::Agy.id().into(), String::new()),
                        cx,
                    );
                    assert_eq!(a.task(&t.agent).unwrap().cli(), Some(Cli::Agy));
                }
            }
            assert!(a.task(&t.agent).unwrap().files.folder.is_none());
            assert!(a.folders_in_use().is_empty());
        });
    }
}

#[gpui::test]
fn an_outstanding_approval_prevents_idle_tab_cleanup(cx: &mut TestAppContext) {
    let t = scoped_thread("cleanup-review", Row::Read, cx);
    let (id, answer) = t.call("read_file", json!({"path":"notes.txt"}), cx);
    t.agents.update(cx, |a, cx| {
        a.task_mut(&t.agent).unwrap().state = State::Stopped;
        assert_eq!(a.tool_reviews(None).len(), 1);
        a.sync_tab_cleanup();
        assert_eq!(
            t.browser.working.borrow().as_slice(),
            [(t.agent.clone(), true)]
        );
        a.cancel_tool_reviews(cx);
        a.sync_tab_cleanup();
        assert_eq!(
            t.browser.working.borrow().last(),
            Some(&(t.agent.clone(), false))
        );
    });
    assert!(t.answer(id, answer, cx).error);
}

#[gpui::test]
fn cancelling_reviews_also_stops_a_file_still_being_prepared(cx: &mut TestAppContext) {
    let t = scoped_thread("share-cancel", Row::Change, cx);
    let (id, answer) = t.call_then(
        "edit_file",
        edit_request(),
        |a, cx| a.cancel_tool_reviews(cx),
        cx,
    );
    assert!(t.answer(id, answer, cx).error);
    t.agents.update(cx, |a, cx| {
        assert!(a.tool_reviews(None).is_empty());
        a.revoke_folder(&t.agent, cx);
        assert!(a.folders_in_use().is_empty());
    });
    assert!(t.read("notes.txt", cx).error);
}

#[gpui::test]
fn the_edit_review_starts_with_the_exact_change_and_blocks_sensitive_file_content(
    cx: &mut TestAppContext,
) {
    let t = scoped_thread("share-exact", Row::Change, cx);
    let path = t.base.join("home/Taxes/notes.txt");
    std::fs::write(
        &path,
        format!("{}abc second line\n", "a long ordinary line\n".repeat(149)),
    )
    .unwrap();
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    t.agents.update(cx, |a, cx| {
        let review = a.tool_reviews_in(1, Some(&t.agent)).pop().unwrap();
        assert!(
            review
                .detail
                .contains("Line 150, column 5\nBefore  \"second\"\nAfter     \"third\"")
        );
        assert!(!review.detail.contains("ordinary"));
        a.answer_tool_in(1, review.id, false, cx);
    });
    assert!(t.answer(id, answer, cx).error);
    for marker in [
        "token=abc123",
        "secret=xyz987",
        "passwd=letmein",
        "4242 4242 4242 4242",
    ] {
        std::fs::write(&path, format!("first\nsecond\n{marker}\n")).unwrap();
        for (tool, args) in [
            ("read_file", json!({"path":"notes.txt"})),
            ("edit_file", edit_request()),
        ] {
            let (id, answer) = t.call(tool, args, cx);
            assert!(
                t.agents
                    .read_with(cx, |a, _| a.tool_reviews(None).is_empty()),
                "{tool}: {marker}"
            );
            let result = t.answer(id, answer, cx);
            assert!(result.error && !result.text.contains(marker));
        }
    }
}

fn edit_request() -> Value {
    json!({"path":"notes.txt","original":"second","replacement":"third"})
}

#[gpui::test]
fn a_task_folder_requires_review_even_with_an_allow_rule_and_never_uses_an_absolute_path(
    cx: &mut TestAppContext,
) {
    let t = scoped_thread("share-text", Row::Read, cx);
    t.agents.update(cx, |a, cx| {
        let allow =
            crate::agents::tool_policy::Rule::new("*", crate::agents::tool_policy::Decision::Allow)
                .unwrap();
        a.save_rule(allow, false, cx).unwrap();
    });
    let args = json!({"path":"notes.txt","offset":2,"limit":1});
    let (id, answer) = t.call("read_file", args.clone(), cx);
    assert!(answer.try_recv().is_err());
    decide_file(&t, false, cx);
    assert!(t.answer(id, answer, cx).error);
    let (id, answer) = t.call("read_file", args, cx);
    decide_file(&t, true, cx);
    assert_eq!(t.answer(id, answer, cx), ToolResult::text("2\tsecond\n"));
    for path in [
        "../Elsewhere/receipt.txt",
        ".git/config",
        "../Taxes/notes.txt",
        "statement.pdf",
        "private_key.txt",
        "/etc/passwd",
    ] {
        assert!(t.read(path, cx).error, "{path}");
    }
    assert!(t.read(&t.at("home/Taxes/notes.txt"), cx).error);
    let (id, result) = t.call("edit_file", edit_request(), cx);
    assert!(t.answer(id, result, cx).error);
    assert!(!format!("{:?}", t.log(cx)).contains("second"));
}

#[gpui::test]
fn a_folder_edit_needs_the_same_file_decision_and_profile(cx: &mut TestAppContext) {
    let t = scoped_thread("share-edit", Row::Change, cx);
    let file = t.base.join("home/Taxes/notes.txt");
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    assert!(answer.try_recv().is_err());
    decide_file(&t, false, cx);
    assert!(t.answer(id, answer, cx).error);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first\nsecond\n");
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    std::fs::write(&file, "different\nsecond\n").unwrap();
    decide_file(&t, true, cx);
    assert!(t.answer(id, answer, cx).error);
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    t.browser.private.borrow_mut().push(1);
    decide_file(&t, true, cx);
    assert!(t.answer(id, answer, cx).error);
    t.browser.private.borrow_mut().clear();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "different\nsecond\n"
    );
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    decide_file(&t, true, cx);
    assert!(!t.answer(id, answer, cx).error);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "different\nthird\n"
    );
}

#[gpui::test]
fn removing_or_downgrading_a_root_cancels_the_review_and_cannot_replay_it(cx: &mut TestAppContext) {
    let t = scoped_thread("share-remove", Row::Change, cx);
    let dir = t.base.join("home/Taxes");
    let (id, answer) = t.call("edit_file", edit_request(), cx);
    t.agents.update(cx, |a, cx| {
        let review = a.tool_reviews(None)[0].id;
        let version = a.folder_version(&t.agent);
        assert!(a.add_folder(Row::Read, &dir, cx));
        assert!(a.tool_reviews(None).is_empty());
        assert!(a.choose_task_folder(&t.agent, 1, 0, version, cx).is_err());
        a.choose_task_folder(&t.agent, 1, 0, a.folder_version(&t.agent), cx)
            .unwrap();
        let before = a.folder_version(&t.agent);
        a.close_folder_session(&t.agent, cx);
        assert!(a.choose_task_folder(&t.agent, 1, 0, before, cx).is_err());
        a.choose_task_folder(&t.agent, 1, 0, a.folder_version(&t.agent), cx)
            .unwrap();
        a.answer_tool(review, true, cx);
    });
    assert!(t.answer(id, answer, cx).error);
    let (id, answer) = t.call("read_file", json!({"path":"notes.txt"}), cx);
    t.agents.update(cx, |a, cx| {
        assert_eq!(a.tool_reviews(None).len(), 1);
        a.remove_folder(Row::Read, 0, cx);
        assert!(a.tool_reviews(None).is_empty());
        assert!(a.folder_session(&t.agent, 1).is_none());
    });
    assert!(t.answer(id, answer, cx).error);
    assert!(t.read("notes.txt", cx).error);
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
        "first\nsecond\n"
    );
}

#[gpui::test]
fn folder_links_keys_and_the_more_specific_read_only_rule_cannot_be_bypassed(
    cx: &mut TestAppContext,
) {
    let t = scoped_thread("share-links", Row::Change, cx);
    let dir = t.base.join("home/Taxes");
    std::os::unix::fs::symlink(
        t.base.join("home/Elsewhere/receipt.txt"),
        dir.join("link.txt"),
    )
    .unwrap();
    std::fs::hard_link(
        t.base.join("home/Elsewhere/receipt.txt"),
        dir.join("linked.txt"),
    )
    .unwrap();
    std::fs::write(dir.join("config.txt"), "api_key=TestValue").unwrap();
    for path in ["link.txt", "linked.txt", "config.txt"] {
        assert!(t.read(path, cx).error);
    }
    let sub = dir.join("Board");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("notes.txt"), "second").unwrap();
    t.agents.update(cx, |a, cx| {
        assert!(a.add_folder(Row::Read, &sub, cx));
        let at = a
            .listed_folders()
            .iter()
            .position(|listed| listed.root() == dir)
            .unwrap();
        a.choose_task_folder(&t.agent, 1, at, a.folder_version(&t.agent), cx)
            .unwrap();
    });
    let mut args = edit_request();
    args["path"] = json!("Board/notes.txt");
    let (id, reply) = t.call("edit_file", args, cx);
    assert!(t.answer(id, reply, cx).error);
    assert_eq!(
        std::fs::read_to_string(sub.join("notes.txt")).unwrap(),
        "second"
    );
}

#[gpui::test]
fn an_upload_stays_with_its_original_page_and_permission_through_copy(cx: &mut TestAppContext) {
    for case in [
        "edit",
        "never",
        "sensitive",
        "other profile",
        "other page",
        "before field",
    ] {
        let thread = Thread::new("upload-scope", Cli::Claude, Tier::Work, cx);
        at_the_form(&thread, cx);
        let (id, reply) = thread.call(
            "upload",
            json!({"tab":30,"ref":"e1","files":["notes.txt"]}),
            cx,
        );
        let request = thread.browser.pages.borrow().last().unwrap().1;
        let field = json!({"field":7.0,"label":"Statement","site":"jobs.example"});
        thread.agents.update(cx, |v, cx| {
            if case == "before field" {
                v.page_in_field(30, true, cx);
                v.page_in_field(30, false, cx);
            }
            v.page_done(request, field.to_string(), None, cx);
            match case {
                "edit" => {
                    v.page_in_field(30, true, cx);
                    v.page_in_field(30, false, cx);
                }
                "never" => {
                    v.grants
                        .entry(v.answers_of(&thread.agent))
                        .or_default()
                        .insert("jobs.example".into(), false);
                }
                "sensitive" => {
                    let profile = v.profile_of_tab(30, cx);
                    v.mark_sensitive(&profile, "jobs.example", true, cx);
                    v.mark_sensitive(&profile, "jobs.example", false, cx);
                }
                "other profile" => thread
                    .browser
                    .profiles
                    .borrow_mut()
                    .insert(0, (100, "Another")),
                "other page" => {
                    thread
                        .browser
                        .tabs
                        .borrow_mut()
                        .iter_mut()
                        .find(|t| t.0 == 30)
                        .unwrap()
                        .3 = "https://jobs.example/replaced"
                }
                _ => {}
            }
        });
        cx.run_until_parked();
        assert!(thread.answer(id, reply, cx).error, "{case}");
        assert!(thread.browser.puts.borrow().is_empty(), "{case}");
        assert_eq!(*thread.browser.dropped.borrow(), [7], "{case}");
        let uploads = thread.uploads();
        assert!(
            !uploads.exists() || std::fs::read_dir(uploads).unwrap().next().is_none(),
            "{case}"
        );
    }
}
