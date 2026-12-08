use super::*;
use crate::agents::access::IN_USE_ANSWERS;
use crate::agents::tier::IN_USE_TOLD;

const REFUSED: [&str; 9] = [
    "navigate",
    "click",
    "type",
    "select",
    "press_key",
    "upload",
    "click_at",
    "type_at",
    "drag",
];

const THREADS_REFUSED: [&str; 2] = [tools::SEARCHED, tools::STRAND];

fn said(tool: &str) -> Value {
    match tool {
        "navigate" => json!({ "tab": 20, "url": "https://www.example.com/next" }),
        "press_key" => json!({ "tab": 20, "key": "Enter" }),
        "type" => json!({ "tab": 20, "ref": "e1", "text": "SAVE10" }),
        "select" => json!({ "tab": 20, "ref": "e1", "option": "One" }),
        "click_at" => json!({ "tab": 20, "x": 10, "y": 20 }),
        "type_at" => json!({ "tab": 20, "x": 10, "y": 20, "text": "SAVE10" }),
        "drag" => json!({ "tab": 20, "from_x": 1, "from_y": 2, "to_x": 3, "to_y": 4 }),
        _ => json!({ "tab": 20, "ref": "e1" }),
    }
}

fn on_a_page_in_use(cx: &mut TestAppContext) -> (Entity<Agents>, Rc<Made>) {
    let (agents, browser, _) = connected(cx);
    let answer = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
    page_done(&agents, &browser, answer, shop_tree(), cx);
    browser.in_use.borrow_mut().insert(20);
    (agents, browser)
}

fn asked(browser: &Made) -> (usize, usize) {
    let (pages, navigated) = (browser.pages.borrow(), browser.navigated.borrow());
    (pages.len(), navigated.len())
}

#[test]
fn every_tool_and_step_is_answered_or_refused_on_a_page_in_use() {
    let mut every: Vec<String> = ["claude-code", "task-1"]
        .into_iter()
        .flat_map(tools::names)
        .collect();
    every.extend(tools::STEPS.map(String::from));
    for name in &every {
        let on = [&IN_USE_ANSWERS[..], &REFUSED[..], &THREADS_REFUSED[..]]
            .iter()
            .filter(|list| list.contains(&name.as_str()))
            .count();
        assert_eq!(on, 1, "{name} is on {on} of the lists");
    }
    let here = |name: &&&str| cfg!(unix) || !tools::FILE_TOOLS.contains(*name);
    let lists = (IN_USE_ANSWERS.iter().chain(&REFUSED)).chain(&THREADS_REFUSED);
    for name in lists.filter(here) {
        assert!(every.iter().any(|each| each == name), "{name} is no tool");
    }
}

#[gpui::test]
fn a_page_in_use_refuses_all_but_reads_below_full_access(cx: &mut TestAppContext) {
    let (agents, browser) = on_a_page_in_use(cx);
    for tier in [Tier::Look, Tier::Work] {
        give(&agents, tier, cx);
        let line = tier::why_line(Why::InUse, tier, "example.com");
        for tool in REFUSED {
            for named in [true, false] {
                let before = asked(&browser);
                let mut said = said(tool);
                if !named {
                    said.as_object_mut().unwrap().remove("tab");
                }
                let answer = call(&agents, "claude-code", tool, said, cx);
                let refused = (answer.try_recv())
                    .unwrap_or_else(|_| panic!("{tool} wasn't refused at once at {tier:?}"));
                assert!(refused.error, "{tool}");
                assert_eq!(refused.text, IN_USE_TOLD, "{tool}");
                assert_eq!(asked(&browser), before, "the core was asked for {tool}");
                let (_, site, why) = log(&agents, "claude-code", cx).remove(0);
                assert_eq!(
                    (site.as_str(), why.as_str()),
                    ("example.com", line.as_str())
                );
                let stop = stops(&agents, cx).pop().expect("the refusal shows");
                assert_eq!((stop.why, stop.tier, stop.tab), (Why::InUse, tier, 20));
                assert_eq!(stop.tier.lifting(stop.why), Some(Tier::Full));
            }
        }
    }
}

#[gpui::test]
fn a_page_in_use_answers_its_reads_at_every_level(cx: &mut TestAppContext) {
    let (agents, browser) = on_a_page_in_use(cx);
    for tier in Tier::ALL {
        give(&agents, tier, cx);
        for tool in ["snapshot", "scroll", "screenshot"] {
            let before = asked(&browser).0;
            let answer = call(&agents, "claude-code", tool, json!({ "tab": 20 }), cx);
            assert_eq!(asked(&browser).0, before + 1, "{tool} at {tier:?}");
            assert!(!page_done(&agents, &browser, answer, shop_tree(), cx).error);
        }
        for tool in ["list_tabs", "list_split", "read_page", "title", "pin_tab"] {
            let said = json!({ "tab": 20, "title": "Basket" });
            if let Ok(answer) = call(&agents, "claude-code", tool, said, cx).try_recv() {
                assert_ne!(answer.text, IN_USE_TOLD, "{tool} at {tier:?}");
            }
        }
        let stops = stops(&agents, cx);
        assert_eq!(stops.iter().find(|stop| stop.why == Why::InUse), None);
    }
}

#[gpui::test]
fn full_access_and_a_page_not_in_use_are_as_ever(cx: &mut TestAppContext) {
    let (agents, browser) = on_a_page_in_use(cx);
    let goes = |cx: &mut TestAppContext| {
        let before = asked(&browser);
        for tool in REFUSED {
            if let Ok(answer) = call(&agents, "claude-code", tool, said(tool), cx).try_recv() {
                assert_ne!(answer.text, IN_USE_TOLD, "{tool}");
            }
        }
        assert_ne!(asked(&browser), before);
        let stops = stops(&agents, cx);
        assert_eq!(stops.iter().find(|stop| stop.why == Why::InUse), None);
    };
    give(&agents, Tier::Full, cx);
    goes(cx);
    browser.in_use.borrow_mut().clear();
    give(&agents, Tier::Work, cx);
    goes(cx);
}

#[gpui::test]
fn a_run_on_a_page_in_use_stops_at_its_first_step_that_isnt_a_read(cx: &mut TestAppContext) {
    let (agents, browser) = on_a_page_in_use(cx);
    let steps = json!({ "tab": 20, "steps": [
        { "action": "scroll" },
        { "action": "type", "ref": "e1", "text": "SAVE10" },
        { "action": "scroll" },
    ] });
    let run = call(&agents, "claude-code", "run_steps", steps, cx);
    assert_eq!(
        browser.pages.borrow().last().unwrap().2,
        PageAction::ScrollDown
    );
    let before = asked(&browser);
    shop_done(&agents, &browser, cx);
    let stopped = run.recv().unwrap();
    assert!(stopped.error);
    let told = format!("Step 2 failed: {IN_USE_TOLD}");
    assert!(stopped.text.starts_with(&told), "{}", stopped.text);
    assert!(
        stopped.text.ends_with("1. Scrolled down."),
        "{}",
        stopped.text
    );
    assert_eq!(
        asked(&browser),
        before,
        "the run took a step past its reads"
    );
}

#[gpui::test]
fn a_never_keeps_its_line_on_a_page_in_use(cx: &mut TestAppContext) {
    let (agents, browser) = on_a_page_in_use(cx);
    agents.update(cx, |agents, _| {
        let answers = agents.answers_of("claude-code");
        (agents.grants.entry(answers).or_default()).insert("example.com".into(), false);
    });
    let before = asked(&browser);
    let answer = call(&agents, "claude-code", "navigate", said("navigate"), cx);
    let refused = answer.try_recv().expect("refused at once");
    assert!(
        refused.error && refused.text.contains("Never"),
        "{}",
        refused.text
    );
    assert_eq!(asked(&browser), before);
    let stop = stops(&agents, cx).pop().expect("the refusal shows");
    assert_eq!(stop.why, Why::Never);
    assert_eq!(stop.tier.lifting(stop.why), None);
}

#[gpui::test]
fn a_tab_not_the_agents_or_held_by_the_user_says_nothing_of_its_page(cx: &mut TestAppContext) {
    let (agents, browser) = on_a_page_in_use(cx);
    browser.in_use.borrow_mut().insert(10);
    let theirs = json!({ "tab": 10, "key": "Enter" });
    let answer = call(&agents, "claude-code", "press_key", theirs, cx);
    assert_ne!(answer.try_recv().expect("refused").text, IN_USE_TOLD);
    let _handed = call(
        &agents,
        "claude-code",
        "hand_off",
        json!({ "tab": 20, "reason": "Sign in." }),
        cx,
    );
    cx.run_until_parked();
    for tool in REFUSED {
        if let Ok(answer) = call(&agents, "claude-code", tool, said(tool), cx).try_recv() {
            assert_ne!(answer.text, IN_USE_TOLD, "{tool}");
        }
    }
    let stops = stops(&agents, cx);
    assert_eq!(stops.iter().find(|stop| stop.why == Why::InUse), None);
}
