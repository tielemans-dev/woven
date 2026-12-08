use super::kept::Run;
use super::*;
use crate::agents::runner::Cli;
use crate::agents::task::{Line, Trace, TraceItem};
use crate::agents::tools::{self, SEARCHED};

fn stretches(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<Trace> {
    (run.talk(agent, cx).lines.into_iter())
        .filter_map(|line| match line {
            Line::Trace(trace) => Some(trace),
            _ => None,
        })
        .collect()
}

pub(super) fn titles(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
    (stretches(run, agent, cx).into_iter())
        .flat_map(|trace| trace.items)
        .filter_map(|item| match item {
            TraceItem::Step(step) => Some(step.title.to_string()),
            _ => None,
        })
        .collect()
}

fn entries(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<(String, String)> {
    (run.agents).read_with(cx, |agents, _| {
        (agents.activity(agent))
            .map(|entry| {
                let held = [
                    &entry.action,
                    &entry.site,
                    &entry.target,
                    &entry.refused,
                    &entry.by,
                    &entry.url,
                    &entry.said,
                    &entry.notes,
                ];
                let did = tools::Did {
                    tool: entry.action.to_string(),
                    site: entry.site.to_string(),
                    target: entry.target.to_string(),
                    ..Default::default()
                };
                let tense = match entry.refused.is_empty() {
                    true => tools::Tense::Done,
                    false => tools::Tense::Failed,
                };
                let held: Vec<&str> = held.iter().map(|each| each.as_ref()).collect();
                (tools::step_title(&did, tense), held.join(" "))
            })
            .collect()
    })
}

fn search(run: &Run, agent: &str, arguments: Value, cx: &mut TestAppContext) -> ToolResult {
    let answer = call(&run.agents, agent, SEARCHED, arguments, cx);
    let result = page_done(&run.agents, &run.browser, answer, shop_tree(), cx);
    answered(run, agent, &result, cx);
    result
}

fn answered(run: &Run, agent: &str, result: &ToolResult, cx: &mut TestAppContext) {
    let event = Event::Answered {
        agent: agent.into(),
        id: 0,
        at: std::time::Instant::now(),
        error: result.error.then(|| result.text.clone()),
        kind: result.kind,
        image: result.image.clone(),
        notes: result.notes.map(|note| note.name),
    };
    (run.agents).update(cx, |agents, cx| agents.handle(event, cx));
}

#[gpui::test]
fn a_search_under_way_reads_as_searching(cx: &mut TestAppContext) {
    let run = Run::new("search-under-way", cx);
    let agent = run.start(Cli::Claude, cx);
    let answer = call(
        &run.agents,
        &agent,
        SEARCHED,
        json!({ "words": "night trains" }),
        cx,
    );
    assert_eq!(
        titles(&run, &agent, cx),
        ["Searching the web for “night trains”"]
    );
    let result = page_done(&run.agents, &run.browser, answer, shop_tree(), cx);
    answered(&run, &agent, &result, cx);
    assert_eq!(
        titles(&run, &agent, cx),
        ["Searched the web for “night trains”"]
    );
}

#[gpui::test]
fn a_search_opens_the_engines_results_in_a_tab_of_the_threads(cx: &mut TestAppContext) {
    let run = Run::new("search-opens", cx);
    let agent = run.start(Cli::Claude, cx);
    let words = json!({ "words": "  sleeper carriages Madrid " });
    let answer = search(&run, &agent, words, cx);
    assert!(answer.text.starts_with("Opened tab 30."), "{}", answer.text);
    let space = (run.browser).agent_space(&agent);
    let opened = (run.browser.tabs.borrow().iter())
        .find(|tab| tab.0 == 30)
        .map(|tab| (tab.1, tab.3));
    let results = "https://search.example/default?q=sleeper carriages Madrid";
    assert_eq!(opened, Some((space, results)));
    let titles = titles(&run, &agent, cx);
    assert_eq!(titles, ["Searched the web for “sleeper carriages Madrid”"]);
    let made = entries(&run, &agent, cx);
    let searched: Vec<_> = made
        .iter()
        .filter(|(_, held)| held.contains(SEARCHED))
        .collect();
    assert_eq!(searched.len(), 1, "{made:?}");
    assert_eq!(searched[0].0, "Searched the web");
    for (title, held) in &made {
        for word in ["search.example", "sleeper", "Madrid"] {
            assert!(!held.contains(word), "{word} in {title}: {held}");
            assert!(!title.contains(word), "{word} in {title}");
        }
    }
    let card = (run.agents).read_with(cx, |agents, cx| agents.cards(1, cx).remove(0));
    assert!(card.steps.is_empty(), "{:?}", card.steps);
    for said in [&card.status, &card.line.clone().unwrap_or_default()] {
        for word in ["Searched", "Madrid"] {
            assert!(!said.contains(word), "{word} on the card: {said}");
        }
    }
}

#[gpui::test]
fn a_search_with_a_tab_goes_there(cx: &mut TestAppContext) {
    let run = Run::new("search-in-tab", cx);
    let agent = run.start(Cli::Claude, cx);
    search(&run, &agent, json!({ "words": "trains" }), cx);
    let answer = search(&run, &agent, json!({ "words": "buses", "tab": 30 }), cx);
    assert!(!answer.error, "{}", answer.text);
    let went = run.browser.navigated.borrow().last().cloned();
    assert_eq!(
        went,
        Some((30, "https://search.example/default?q=buses".into()))
    );
    let opened = (run.browser.tabs.borrow().iter())
        .filter(|tab| tab.0 == 30)
        .count();
    assert_eq!(opened, 1, "the search opened a second tab");
    let rows: Vec<String> = (entries(&run, &agent, cx).into_iter())
        .filter(|(_, held)| held.contains(SEARCHED))
        .map(|(title, _)| title)
        .collect();
    assert_eq!(rows, ["Searched the web 2 times"]);
}

#[gpui::test]
fn a_search_uses_the_threads_profiles_engine(cx: &mut TestAppContext) {
    let run = Run::new("search-profile", cx);
    run.browser.profiles.borrow_mut().push((100, "Work"));
    let agent = run.start(Cli::Claude, cx);
    assert_eq!(run.browser.agent_space(&agent), 100);
    search(&run, &agent, json!({ "words": "ferry to Tangier" }), cx);
    let opened = (run.browser.tabs.borrow().iter())
        .find(|tab| tab.0 == 30)
        .map(|tab| tab.3);
    assert_eq!(
        opened,
        Some("https://search.example/work?q=ferry to Tangier")
    );
}

#[gpui::test]
fn a_searchs_step_cuts_its_words_as_a_thoughts(cx: &mut TestAppContext) {
    let run = Run::new("search-cut", cx);
    let agent = run.start(Cli::Claude, cx);
    let long = "night trains from Lisbon to Madrid on Saturday";
    search(&run, &agent, json!({ "words": long }), cx);
    assert_eq!(
        titles(&run, &agent, cx),
        [format!("Searched the web for “{long}”")]
    );

    search(&run, &agent, json!({ "words": "a".repeat(5000) }), cx);
    let titles = titles(&run, &agent, cx);
    let words = titles[1]
        .trim_start_matches("Searched the web for “")
        .trim_end_matches("”");
    assert_eq!(words.chars().count(), 4000);
    assert!(words.ends_with('…'), "{words}");
}

#[gpui::test]
fn a_search_with_no_words_opens_nothing(cx: &mut TestAppContext) {
    let run = Run::new("search-empty", cx);
    let agent = run.start(Cli::Claude, cx);
    for arguments in [json!({ "words": "  " }), json!({ "query": "trains" })] {
        let answer = call(&run.agents, &agent, SEARCHED, arguments, cx);
        let answer = answer.try_recv().expect("the call wasn't answered at once");
        assert!(answer.error, "{}", answer.text);
    }
    assert!(run.browser.pages.borrow().is_empty());
    assert!(!run.browser.tabs.borrow().iter().any(|tab| tab.0 == 30));
}

#[gpui::test]
fn an_outside_agent_has_no_search(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    let answer = call(
        &agents,
        "claude-code",
        SEARCHED,
        json!({ "words": "trains" }),
        cx,
    );
    assert_eq!(
        answer.try_recv().expect("the call wasn't answered at once"),
        ToolResult::error(format!("There's no tool {SEARCHED}."))
    );
    assert!(browser.pages.borrow().is_empty());
    assert!(
        !tools::names("claude-code")
            .iter()
            .any(|name| name == SEARCHED)
    );
    assert!(tools::names("task-1").iter().any(|name| name == SEARCHED));
}

#[gpui::test]
fn the_past_row_holds_the_searches_count_alone(cx: &mut TestAppContext) {
    let run = Run::new("search-past", cx);
    let agent = run.start(Cli::Claude, cx);
    search(
        &run,
        &agent,
        json!({ "words": "sleeper carriages Madrid" }),
        cx,
    );
    search(&run, &agent, json!({ "words": "ferry to Tangier" }), cx);
    run.finish(&agent, cx);
    let ended = (run.agents).update(cx, |agents, cx| agents.take_ended(cx));
    let past: Vec<_> = ended.into_iter().map(|(_, past)| past).collect();
    assert_eq!(past.len(), 1, "{past:?}");
    let file = crate::agent_history::write(&past);
    let searched: Vec<_> = (crate::agent_history::read(&file).into_iter())
        .flat_map(|past| past.steps)
        .filter(|step| step.action == SEARCHED)
        .map(|step| (step.target, step.site))
        .collect();
    assert_eq!(searched, [("2".to_string(), String::new())], "{file}");
    let kept: Vec<String> = (file.lines())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|past| past["steps"].to_string())
        .collect();
    assert_eq!(kept.len(), 1, "{file}");
    let words = "sleeper carriages Madrid ferry Tangier search.example";
    for word in words.split(' ') {
        assert!(
            !kept[0].contains(word),
            "{word} in the file's entries: {file}"
        );
    }
}

fn searched_entry(run: &Run, agent: &str, cx: &mut TestAppContext) -> (String, String, String) {
    (run.agents).read_with(cx, |agents, _| {
        let entries: Vec<_> = agents.activity(agent).collect();
        let searched: Vec<_> = (entries.iter())
            .filter(|entry| matches!(entry.action.as_ref(), "open_tab" | "navigate" | SEARCHED))
            .collect();
        assert_eq!(searched.len(), 1, "{entries:?}");
        let entry = searched[0];
        assert_eq!(entry.action.as_ref(), SEARCHED, "{entry:?}");
        (
            entry.site.to_string(),
            entry.target.to_string(),
            entry.refused.to_string(),
        )
    })
}

#[gpui::test]
fn a_search_kept_from_its_engine_is_the_searchs_entry(cx: &mut TestAppContext) {
    let run = Run::new("search-fenced", cx);
    let agent = run.start(Cli::Claude, cx);
    (run.agents).update(cx, |agents, cx| {
        assert!(
            agents
                .fence("Default", "https://search.example/", cx)
                .is_some()
        );
    });
    let answer = call(
        &run.agents,
        &agent,
        SEARCHED,
        json!({ "words": "trains" }),
        cx,
    );
    assert!(answer.try_recv().expect("refused at once").error);
    let (site, target, refused) = searched_entry(&run, &agent, cx);
    assert_eq!((site.as_str(), target.as_str()), ("", ""));
    assert!(!refused.is_empty());
    assert!(
        run.browser.tabs.borrow().iter().all(|tab| tab.0 != 30),
        "it opened"
    );
}

#[gpui::test]
fn a_search_its_access_refuses_is_the_searchs_entry(cx: &mut TestAppContext) {
    let run = Run::new("search-tier", cx);
    run.browser.engine.set(Some("mybank.example"));
    run.agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "mybank.example", true, cx)
    });
    let agent = run.start(Cli::Claude, cx);
    let answer = call(
        &run.agents,
        &agent,
        SEARCHED,
        json!({ "words": "trains" }),
        cx,
    );
    assert!(answer.try_recv().expect("refused at once").error);
    let (site, target, refused) = searched_entry(&run, &agent, cx);
    assert_eq!((site.as_str(), target.as_str()), ("", ""));
    assert!(!refused.is_empty());
    let titles = entries(&run, &agent, cx);
    assert!(
        titles.iter().all(|(title, _)| !title.contains("mybank")),
        "{titles:?}"
    );
}

#[gpui::test]
fn a_search_refused_while_it_waits_is_the_searchs_entry(cx: &mut TestAppContext) {
    let run = Run::new("search-waits", cx);
    let agent = run.start(Cli::Claude, cx);
    search(&run, &agent, json!({ "words": "trains" }), cx);
    let waits = json!({ "words": "buses", "tab": 30, "wait_for": "Thanks" });
    let answer = call(&run.agents, &agent, SEARCHED, waits, cx);
    let request = run.browser.pages.borrow().last().unwrap().1;
    (run.agents).update(cx, |agents, cx| {
        agents.page_done(request, shop_tree(), None, cx)
    });
    cx.run_until_parked();
    passkey(&run.agents, &run.browser, &agent, 30, cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    assert!(answer.try_recv().expect("the wait didn't answer").error);
    let last = (run.agents).read_with(cx, |agents, _| agents.recent().next().unwrap().clone());
    assert_eq!(last.action.as_ref(), SEARCHED, "{last:?}");
    assert_eq!((last.site.as_ref(), last.target.as_ref()), ("", ""));
    assert!(!last.refused.is_empty());
}

#[gpui::test]
fn a_search_with_a_tab_that_isnt_one_opens_nothing(cx: &mut TestAppContext) {
    let run = Run::new("search-bad-tab", cx);
    let agent = run.start(Cli::Claude, cx);
    let bad = json!({ "words": "trains", "tab": "the first" });
    let answer = call(&run.agents, &agent, SEARCHED, bad.clone(), cx);
    let refused = answer.try_recv().expect("answered at once");
    assert!(refused.error);
    assert_eq!(Err(refused.text), tools::tab_argument(&bad).map(|_| ()));
    assert!(
        run.browser.tabs.borrow().iter().all(|tab| tab.0 != 30),
        "it opened"
    );
    assert!(run.browser.navigated.borrow().is_empty(), "it went");
}

#[test]
fn an_outside_agent_has_neither_search_nor_strand() {
    let names = tools::names("claude-code");
    assert!(
        !names
            .iter()
            .any(|name| name == SEARCHED || name == "strand"),
        "{names:?}"
    );
}
