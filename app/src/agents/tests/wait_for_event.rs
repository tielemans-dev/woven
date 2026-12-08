use super::*;

fn wait(
    agents: &Entity<Agents>,
    arguments: Value,
    cx: &mut TestAppContext,
) -> mpsc::Receiver<ToolResult> {
    let answer = call(agents, "claude-code", tools::WAIT_FOR_EVENT, arguments, cx);
    assert!(answer.try_recv().is_err(), "the wait answered at once");
    answer
}

fn watching(agents: &Entity<Agents>, cx: &mut TestAppContext) -> usize {
    agents.read_with(cx, |agents, _| agents.in_flight.watching.len())
}

fn with_another_agent(browser: &Made) {
    browser.agent_spaces.borrow_mut().insert("codex".into(), 3);
    (browser.tabs.borrow_mut()).push((40, 3, "Codex's", "https://codex.example/"));
}

#[gpui::test]
fn each_event_on_its_own_tab_answers_the_wait_in_a_line(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    type Happen = fn(&mut Agents, &mut Context<Agents>);
    let happenings: [(&str, Happen, &str); 4] = [
        (
            "tab_loaded",
            |agents, cx| agents.tab_loaded(20, "https://www.example.com/", cx),
            "tab_loaded on tab 20.",
        ),
        (
            "tab_navigated",
            |agents, cx| agents.tab_at(20, "https://www.example.com/next", cx),
            "tab_navigated on tab 20.",
        ),
        (
            "tab_taken",
            |agents, cx| agents.session_ended("claude-code", 20, "taken back", cx),
            "tab_taken on tab 20.",
        ),
        (
            "tab_closed",
            |agents, cx| agents.tab_closed(20, cx),
            "tab_closed on tab 20.",
        ),
    ];
    for (event, happen, line) in happenings {
        let answer = wait(&agents, json!({ "events": [event] }), cx);
        agents.update(cx, happen);
        let answer = answer
            .try_recv()
            .unwrap_or_else(|_| panic!("{event} didn't wake"));
        assert_eq!(answer, ToolResult::text(line));
        assert_eq!(watching(&agents, cx), 0, "{event} left its wait");
    }
    assert!(browser.tabs.borrow().iter().any(|tab| tab.0 == 20));
    let log = log(&agents, "claude-code", cx);
    assert!(log.iter().any(|entry| entry.0 == tools::WAIT_FOR_EVENT));
}

#[gpui::test]
fn a_wait_keeps_to_the_events_it_names(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let answer = wait(&agents, json!({ "events": ["tab_closed"], "tab": 20 }), cx);
    agents.update(cx, |agents, cx| {
        agents.tab_loaded(20, "https://www.example.com/", cx);
        agents.tab_at(20, "https://www.example.com/next", cx);
    });
    assert!(answer.try_recv().is_err(), "another event woke it");
    agents.update(cx, |agents, cx| agents.tab_closed(20, cx));
    assert_eq!(
        answer.try_recv().unwrap(),
        ToolResult::text("tab_closed on tab 20.")
    );
}

#[gpui::test]
fn the_users_tabs_and_another_agents_never_wake_a_wait(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    with_another_agent(&browser);
    let events = json!({ "events": tools::EVENTS });
    let answer = wait(&agents, events, cx);
    agents.update(cx, |agents, cx| {
        for tab in [10, 40] {
            agents.tab_loaded(tab, "https://elsewhere.example/", cx);
            agents.tab_at(tab, "https://elsewhere.example/next", cx);
            agents.session_ended("codex", tab, "taken back", cx);
            agents.tab_closed(tab, cx);
        }
    });
    assert!(answer.try_recv().is_err(), "another's tab woke it");
    assert_eq!(watching(&agents, cx), 1);
    agents.update(cx, |agents, cx| {
        agents.tab_loaded(20, "https://www.example.com/", cx)
    });
    assert_eq!(
        answer.try_recv().unwrap(),
        ToolResult::text("tab_loaded on tab 20.")
    );
}

#[gpui::test]
fn a_wait_on_a_tab_not_its_own_is_refused_and_logged(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    with_another_agent(&browser);
    for tab in [10, 40] {
        let named = json!({ "events": ["tab_loaded"], "tab": tab });
        let answer = call(&agents, "claude-code", tools::WAIT_FOR_EVENT, named, cx);
        let answer = answer.try_recv().expect("the wait wasn't refused at once");
        assert!(answer.error, "tab {tab}");
        assert!(!answer.text.contains("elsewhere"), "{}", answer.text);
        let (action, _, refused) = log(&agents, "claude-code", cx).remove(0);
        assert_eq!(action, tools::WAIT_FOR_EVENT);
        assert!(!refused.is_empty(), "tab {tab}'s refusal wasn't logged");
    }
    assert_eq!(watching(&agents, cx), 0);
    let wrong = json!({ "events": ["page_text"] });
    let answer = call(&agents, "claude-code", tools::WAIT_FOR_EVENT, wrong, cx);
    assert!(answer.try_recv().unwrap().error);
}

#[gpui::test]
fn a_wait_with_nothing_happening_ends_at_its_time(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let short = json!({ "events": ["tab_loaded"], "timeout_seconds": 5 });
    let answer = wait(&agents, short, cx);
    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    assert!(answer.try_recv().is_err(), "it ended early");
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(
        answer.try_recv().unwrap(),
        ToolResult::text("No event in 5 s: none of tab_loaded happened.")
    );
    assert_eq!(watching(&agents, cx), 0);
    agents.update(cx, |agents, cx| {
        agents.tab_loaded(20, "https://www.example.com/", cx)
    });
}

#[gpui::test]
fn a_wait_woken_early_lets_its_timer_go(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let answer = wait(&agents, json!({ "events": ["tab_loaded"] }), cx);
    agents.update(cx, |agents, cx| {
        agents.tab_loaded(20, "https://www.example.com/", cx)
    });
    assert!(!answer.try_recv().unwrap().error);
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert!(answer.try_recv().is_err(), "it answered twice");
}

#[gpui::test]
fn stopping_or_dropping_the_agent_ends_its_waits(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let answer = wait(&agents, json!({ "events": ["tab_loaded"] }), cx);
    agents.update(cx, |agents, cx| agents.stop_agent("claude-code", cx));
    let stopped = answer.try_recv().expect("the stop didn't answer the wait");
    assert_eq!(stopped.kind, Some(tools::Kind::Stopped));
    assert_eq!(watching(&agents, cx), 0);

    let (agents, _, _) = connected(cx);
    let answer = wait(&agents, json!({ "events": ["tab_loaded"], "tab": 20 }), cx);
    agents.update(cx, |agents, cx| agents.disconnect(Client::ClaudeCode, cx));
    assert!(matches!(
        answer.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    assert_eq!(watching(&agents, cx), 0);
}

#[gpui::test]
fn a_tab_the_user_hands_back_wakes_its_wait(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let reason = json!({ "tab": 20, "reason": "Sign in to example.com" });
    let handed = call(&agents, "claude-code", "hand_off", reason, cx);
    let answer = wait(
        &agents,
        json!({ "events": ["tab_returned"], "tab": 20 }),
        cx,
    );
    agents.update(cx, |agents, cx| agents.hand_back(20, cx));
    assert!(!handed.try_recv().unwrap().error);
    assert_eq!(
        answer.try_recv().unwrap(),
        ToolResult::text("tab_returned on tab 20.")
    );
}

#[gpui::test]
fn its_downloads_end_wakes_its_wait(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    let answer = wait(&agents, json!({ "events": ["download_finished"] }), cx);
    let url = json!({ "url": "https://files.example.com/report.docx" });
    let opened = call(&agents, "claude-code", "open_tab", url, cx);
    let request = browser.pages.borrow().last().unwrap().1;
    download_started(&agents, 30, request, 900, cx);
    agents.update(cx, |agents, cx| {
        agents.download_ended(901, DownloadEnd::Failed, cx)
    });
    assert!(answer.try_recv().is_err(), "another download woke it");
    agents.update(cx, |agents, cx| {
        agents.download_ended(900, DownloadEnd::Failed, cx)
    });
    assert!(opened.recv().unwrap().error);
    assert_eq!(
        answer.try_recv().unwrap(),
        ToolResult::text("download_finished on tab 30: it failed.")
    );
}

#[gpui::test]
fn the_users_answer_to_its_stop_wakes_its_wait(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    let answer = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
    page_done(&agents, &browser, answer, shop_tree(), cx);
    browser.in_use.borrow_mut().insert(20);
    for (tier, event) in [
        (Tier::Full, "question_answered"),
        (Tier::Work, "question_refused"),
    ] {
        give(&agents, Tier::Look, cx);
        let events = json!({ "events": ["question_answered", "question_refused"], "tab": 20 });
        let answer = wait(&agents, events, cx);
        let typed = json!({ "tab": 20, "ref": "e1", "text": "SAVE10" });
        assert!(
            call(&agents, "claude-code", "type", typed, cx)
                .recv()
                .unwrap()
                .error
        );
        assert!(!stops(&agents, cx).is_empty(), "nothing asked the user");
        match tier {
            Tier::Full => give(&agents, tier, cx),
            _ => {
                let key = session_key(&agents, "claude-code", cx);
                agents.update(cx, |agents, cx| agents.keep_access(&key, cx));
            }
        }
        let line = format!("{event} on tab 20.");
        assert_eq!(answer.try_recv().unwrap(), ToolResult::text(line));
    }
}

fn page_moves(agents: &Entity<Agents>, url: &str, cx: &mut TestAppContext) {
    agents.update(cx, |agents, cx| {
        agents.tab_at(20, url, cx);
        agents.tab_loaded(20, url, cx);
    });
}

fn tab_20_at(browser: &Made, url: &'static str) {
    for tab in browser
        .tabs
        .borrow_mut()
        .iter_mut()
        .filter(|tab| tab.0 == 20)
    {
        tab.3 = url;
    }
}

#[gpui::test]
fn a_tab_with_the_user_wakes_no_wait_on_its_pages(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let events = json!(["tab_loaded", "tab_navigated"]);
    let named = wait(&agents, json!({ "events": events, "tab": 20 }), cx);
    let any = wait(&agents, json!({ "events": events }), cx);
    let reason = json!({ "tab": 20, "reason": "Sign in to example.com" });
    let handed = call(&agents, "claude-code", "hand_off", reason, cx);
    page_moves(&agents, "https://accounts.example.com/2fa", cx);
    assert!(named.try_recv().is_err(), "the user's sign-in woke a wait");
    assert!(any.try_recv().is_err(), "the user's sign-in woke a wait");
    agents.update(cx, |agents, cx| agents.hand_back(20, cx));
    assert!(!handed.try_recv().unwrap().error);
    page_moves(&agents, "https://www.example.com/account", cx);
    for answer in [named, any] {
        assert_eq!(
            answer.try_recv().unwrap(),
            ToolResult::text("tab_navigated on tab 20.")
        );
    }
}

#[gpui::test]
fn a_tab_off_the_web_wakes_no_wait_on_its_pages(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    let events = json!(["tab_loaded", "tab_navigated"]);
    let named = wait(&agents, json!({ "events": events, "tab": 20 }), cx);
    let any = wait(&agents, json!({ "events": events }), cx);
    tab_20_at(&browser, "chrome://settings/passwords");
    page_moves(&agents, "chrome://settings/passwords", cx);
    assert!(named.try_recv().is_err(), "a page off the web woke a wait");
    assert!(any.try_recv().is_err(), "a page off the web woke a wait");
    tab_20_at(&browser, "https://www.example.com/");
    page_moves(&agents, "https://www.example.com/", cx);
    assert!(!named.try_recv().unwrap().error);
    assert!(!any.try_recv().unwrap().error);
}

#[gpui::test]
fn a_tab_the_user_took_wakes_no_wait_after(cx: &mut TestAppContext) {
    let (agents, _, _) = connected(cx);
    let events = json!(["tab_loaded", "tab_navigated", "tab_closed"]);
    let named = wait(&agents, json!({ "events": events, "tab": 20 }), cx);
    let any = wait(&agents, json!({ "events": events }), cx);
    let taken = wait(&agents, json!({ "events": ["tab_taken"] }), cx);
    agents.update(cx, |agents, cx| {
        agents.session_ended("claude-code", 20, "taken back", cx)
    });
    assert_eq!(
        taken.try_recv().unwrap(),
        ToolResult::text("tab_taken on tab 20.")
    );
    page_moves(&agents, "https://www.example.com/mine", cx);
    agents.update(cx, |agents, cx| agents.tab_closed(20, cx));
    assert!(named.try_recv().is_err(), "the user's tab woke a wait");
    assert!(any.try_recv().is_err(), "the user's tab woke a wait");
    assert_eq!(watching(&agents, cx), 2);
}
