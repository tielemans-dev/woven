use super::kept::Run;
use super::*;
use crate::agents::runner::Cli;
use crate::agents::tools::{self, YOUR_TABS};

fn users_tabs(run: &Run, cx: &mut TestAppContext) {
    run.browser.tabs.borrow_mut().extend([
        (11, 1, "Morning news", "https://news.example/today"),
        (12, 1, "Accounts", "https://mybank.example/accounts"),
        (13, 1, "Sign in", "https://www.mitid.dk/"),
        (14, 1, "Settings", "chrome://settings/"),
        (15, 1, "Payroll", "https://payroll.example/"),
        (16, 3, "Private", "https://private.example/"),
        (17, 4, "Work mail", "https://mail.example/inbox"),
    ]);
    run.browser.private.borrow_mut().push(3);
    run.browser.profiles.borrow_mut().push((4, "Profile 2"));
    run.agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "mybank.example", true, cx);
        agents.fence("Default", "payroll.example", cx);
    });
}

fn look(run: &Run, thread: &str, cx: &mut TestAppContext) -> Vec<Value> {
    let answer = call(&run.agents, thread, "your_tabs", json!({}), cx);
    cx.run_until_parked();
    let answer = answer.try_recv().expect("an answer");
    assert!(!answer.error, "{}", answer.text);
    let listed: Value = serde_json::from_str(&answer.text).expect("JSON");
    listed["tabs"].as_array().expect("its tabs").clone()
}

fn copy(run: &Run, thread: &str, n: u64, cx: &mut TestAppContext) -> Option<ToolResult> {
    let answer = call(&run.agents, thread, "open_your_tab", json!({ "n": n }), cx);
    cx.run_until_parked();
    answer.try_recv().ok()
}

fn its_tabs(run: &Run, thread: &str) -> Vec<(u64, &'static str)> {
    let space = run.browser.agent_space(thread);
    (run.browser.tabs.borrow().iter())
        .filter(|tab| tab.1 == space)
        .map(|tab| (tab.0, tab.3))
        .collect()
}

fn listed(agent: &str, on: bool) -> Vec<String> {
    let listed = tools::listed(agent, on);
    (listed.as_array().into_iter().flatten())
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| YOUR_TABS.contains(name))
        .map(String::from)
        .collect()
}

fn stale(answer: Option<ToolResult>) {
    let answer = answer.expect("an answer");
    assert!(answer.error);
    assert_eq!(answer.text, crate::agents::your_tabs::STALE);
}

#[gpui::test]
fn a_look_lists_the_users_tabs_by_title_and_site_and_nothing_else(cx: &mut TestAppContext) {
    let run = Run::new("your-tabs-look", cx);
    let thread = run.start(Cli::Claude, cx);
    users_tabs(&run, cx);
    let rows = look(&run, &thread, cx);
    assert_eq!(
        rows,
        [
            json!({ "n": 1, "title": "Arc (web browser)", "site": "en.wikipedia.org" }),
            json!({ "n": 2, "title": "Morning news", "site": "news.example" }),
        ]
    );
    assert!(!rows.iter().any(|row| row["site"] == "example.com"));
}

#[gpui::test]
fn each_look_is_in_the_log_by_its_count_alone(cx: &mut TestAppContext) {
    let run = Run::new("your-tabs-log", cx);
    let thread = run.start(Cli::Claude, cx);
    users_tabs(&run, cx);
    let looks = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| {
            (agents.activity(&thread))
                .filter(|entry| entry.action.as_ref() == "your_tabs")
                .map(|entry| {
                    let held = [&entry.site, &entry.url, &entry.said];
                    assert!(held.iter().all(|each| each.is_empty()));
                    let did = tools::Did {
                        tool: entry.action.to_string(),
                        target: entry.target.to_string(),
                        ..Default::default()
                    };
                    tools::step_title(&did, tools::Tense::Done)
                })
                .collect::<Vec<_>>()
        })
    };
    look(&run, &thread, cx);
    look(&run, &thread, cx);
    let once = "Looked at your open tabs · 2 tabs";
    assert_eq!(looks(cx), [once, once]);
    let steps = super::searches::titles(&run, &thread, cx);
    assert!(
        steps.iter().any(|step| step.ends_with("at your open tabs")),
        "{steps:?}"
    );
    run.browser.tabs.borrow_mut().retain(|tab| tab.0 != 11);
    look(&run, &thread, cx);
    assert_eq!(looks(cx)[0], "Looked at your open tabs · 1 tab");
    run.browser.tabs.borrow_mut().retain(|tab| tab.0 != 10);
    let answer = call(&run.agents, &thread, "your_tabs", json!({}), cx);
    cx.run_until_parked();
    let answer = answer.try_recv().expect("an answer");
    assert_eq!(answer.text, crate::agents::your_tabs::NONE);
    assert_eq!(looks(cx)[0], "Looked at your open tabs · none");
}

#[gpui::test]
fn a_copy_opens_in_a_tab_of_the_threads_and_leaves_the_users_alone(cx: &mut TestAppContext) {
    let run = Run::new("your-tabs-copy", cx);
    let thread = run.start(Cli::Claude, cx);
    users_tabs(&run, cx);
    look(&run, &thread, cx);
    let before = run.browser.tabs.borrow().clone();
    _ = copy(&run, &thread, 2, cx);
    assert_eq!(
        its_tabs(&run, &thread),
        [(30, "https://news.example/today")]
    );
    let users = |tabs: &[(u64, u64, &str, &str)]| -> Vec<(u64, u64, String, String)> {
        (tabs.iter())
            .filter(|tab| tab.1 != run.browser.agent_space(&thread))
            .map(|tab| (tab.0, tab.1, tab.2.into(), tab.3.into()))
            .collect()
    };
    assert_eq!(users(&run.browser.tabs.borrow()), users(&before));
    let steps = super::searches::titles(&run, &thread, cx);
    assert!(
        steps
            .iter()
            .any(|step| step.ends_with("news.example from your tabs")),
        "{steps:?}"
    );
    let opened = (run.agents).read_with(cx, |agents, _| {
        (agents.activity(&thread).next()).map(|entry| {
            let did = tools::Did {
                tool: entry.action.to_string(),
                site: entry.site.to_string(),
                target: entry.target.to_string(),
                ..Default::default()
            };
            tools::step_title(&did, tools::Tense::Done)
        })
    });
    assert_eq!(
        opened.as_deref(),
        Some("Opened news.example from your tabs")
    );
    let own = json!({ "url": "https://news.example/", "target": tools::FROM_YOUR_TABS });
    _ = call(&run.agents, &thread, "open_tab", own, cx);
    cx.run_until_parked();
    let steps = super::searches::titles(&run, &thread, cx);
    assert!(
        steps.last().is_some_and(|step| !step.contains("your tabs")),
        "{steps:?}"
    );
}

#[gpui::test]
fn a_copy_of_a_tab_gone_stale_opens_nothing(cx: &mut TestAppContext) {
    let run = Run::new("your-tabs-stale", cx);
    let thread = run.start(Cli::Claude, cx);
    users_tabs(&run, cx);
    stale(copy(&run, &thread, 1, cx));
    look(&run, &thread, cx);
    stale(copy(&run, &thread, 0, cx));
    stale(copy(&run, &thread, 3, cx));
    run.browser.posted.borrow_mut().insert(11);
    stale(copy(&run, &thread, 2, cx));
    for tab in run
        .browser
        .tabs
        .borrow_mut()
        .iter_mut()
        .filter(|tab| tab.0 == 10)
    {
        tab.3 = "https://mybank.example/transfer";
    }
    stale(copy(&run, &thread, 1, cx));
    run.browser.tabs.borrow_mut().retain(|tab| tab.0 != 10);
    stale(copy(&run, &thread, 1, cx));
    assert!(its_tabs(&run, &thread).is_empty());
}

#[gpui::test]
fn the_switch_off_takes_both_tools_away(cx: &mut TestAppContext) {
    let run = Run::new("your-tabs-off", cx);
    let thread = run.start(Cli::Claude, cx);
    users_tabs(&run, cx);
    assert_eq!(listed(&thread, true), YOUR_TABS);
    assert!(listed(&thread, false).is_empty());
    look(&run, &thread, cx);
    run.agents
        .update(cx, |agents, cx| agents.set_your_tabs(false, cx));
    for tool in YOUR_TABS {
        let answer = call(&run.agents, &thread, tool, json!({ "n": 1 }), cx);
        cx.run_until_parked();
        let answer = answer.try_recv().expect("an answer");
        assert_eq!(answer.text, format!("There's no tool {tool}."));
    }
    run.agents
        .update(cx, |agents, cx| agents.set_your_tabs(true, cx));
    stale(copy(&run, &thread, 1, cx));
    assert!(its_tabs(&run, &thread).is_empty());
    run.agents
        .update(cx, |agents, cx| agents.set_your_tabs(false, cx));
    let again = Run::again(run.profile.clone(), run.program.clone(), cx);
    assert!(!again.agents.read_with(cx, |agents, _| agents.your_tabs()));
}

#[gpui::test]
fn only_the_products_own_threads_have_them(cx: &mut TestAppContext) {
    for agent in ["claude-code", "task-3-1"] {
        assert!(listed(agent, true).is_empty(), "{agent}");
        for tool in YOUR_TABS {
            assert!(!tools::has(agent, tool, true), "{agent} {tool}");
        }
    }
    let (agents, _, _) = connected(cx);
    let answer = call(&agents, "claude-code", "your_tabs", json!({}), cx);
    cx.run_until_parked();
    let answer = answer.try_recv().expect("an answer");
    assert_eq!(answer.text, "There's no tool your_tabs.");
}

#[gpui::test]
fn a_threads_look_ends_with_it(cx: &mut TestAppContext) {
    let run = Run::new("your-tabs-end", cx);
    let thread = run.start(Cli::Claude, cx);
    users_tabs(&run, cx);
    look(&run, &thread, cx);
    let seen = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| {
            agents.task(&thread).unwrap().seen_tabs.len()
        })
    };
    assert_eq!(seen(cx), 2);
    run.finish(&thread, cx);
    assert_eq!(seen(cx), 0);
}
