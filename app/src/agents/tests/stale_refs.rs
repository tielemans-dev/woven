use super::*;

const CORE: &str = "The element isn't on the page any more. Take a new snapshot.";

fn redrawn() -> String {
    json!({ "nodes": [
        { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Shop" },
          "childIds": ["2", "3"] },
        { "nodeId": "2", "role": { "value": "heading" }, "name": { "value": "Basket" } },
        { "nodeId": "3", "role": { "value": "button" }, "name": { "value": "Pay now" },
          "backendDOMNodeId": 77 },
    ]})
    .to_string()
}

fn at_the_shop(cx: &mut TestAppContext) -> (Entity<Agents>, Rc<Made>) {
    let (agents, browser, _) = connected(cx);
    let answer = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
    let seen = page_done(&agents, &browser, answer, shop_tree(), cx);
    assert!(
        seen.text.contains("button \"Place order\" [e3]"),
        "{}",
        seen.text
    );
    (agents, browser)
}

fn gone(
    agents: &Entity<Agents>,
    browser: &Made,
    answer: &mpsc::Receiver<ToolResult>,
    told: &str,
    failure: Failure,
    cx: &mut TestAppContext,
) {
    let request = browser.pages.borrow().last().unwrap().1;
    agents.update(cx, |agents, cx| {
        agents.page_done(request, told.into(), Some(failure), cx)
    });
    assert!(answer.try_recv().is_err(), "it answered before it looked");
}

#[gpui::test]
fn a_click_on_a_dropped_ref_is_told_with_the_page_as_it_is(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let answer = call(&agents, "claude-code", "click", json!({ "ref": "e3" }), cx);
    gone(&agents, &browser, &answer, CORE, Failure::Other, cx);

    let (tab, _, action, element, _) = browser.pages.borrow().last().unwrap().clone();
    assert_eq!((tab, action, element), (20, PageAction::Snapshot, 0));
    let told = page_done(&agents, &browser, answer, redrawn(), cx);
    assert!(told.error, "{}", told.text);
    assert!(
        told.text.starts_with(
            "Not done: that element isn't on the page any more. The outline below is the page \
             now: use its refs.\n\nTab 20: Shop"
        ),
        "{}",
        told.text
    );
    assert!(!told.text.contains("Take a new snapshot"), "{}", told.text);
    assert!(told.text.contains("button \"Pay now\" [e"), "{}", told.text);
}

#[gpui::test]
fn the_refs_in_that_outline_are_current(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let answer = call(&agents, "claude-code", "click", json!({ "ref": "e3" }), cx);
    gone(&agents, &browser, &answer, CORE, Failure::Other, cx);
    let told = page_done(&agents, &browser, answer, redrawn(), cx);
    let at = told.text.find("button \"Pay now\" [e").unwrap();
    let number: String = told.text[at + 20..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    assert!(!number.is_empty(), "{}", told.text);

    let again = call(
        &agents,
        "claude-code",
        "click",
        json!({ "ref": format!("e{number}") }),
        cx,
    );
    let (_, _, action, element, _) = browser.pages.borrow().last().unwrap().clone();
    assert_eq!((action, element), (PageAction::Click, 77));
    let done = page_done(&agents, &browser, again, redrawn(), cx);
    assert!(!done.error, "{}", done.text);

    let old = call(&agents, "claude-code", "click", json!({ "ref": "e3" }), cx);
    let refused = old.recv().unwrap();
    assert!(refused.error, "{}", refused.text);
}

#[gpui::test]
fn the_outline_follows_the_calls_own_rules(cx: &mut TestAppContext) {
    for (outline, whole) in [("full", true), ("none", false), ("changes", false)] {
        let (agents, browser) = at_the_shop(cx);
        let click = json!({ "ref": "e3", "outline": outline });
        let answer = call(&agents, "claude-code", "click", click, cx);
        gone(&agents, &browser, &answer, CORE, Failure::Other, cx);
        let told = page_done(&agents, &browser, answer, redrawn(), cx);
        assert!(
            told.error && told.text.starts_with("Not done: "),
            "{}",
            told.text
        );
        assert!(told.text.contains("[e"), "{outline}: {}", told.text);
        assert_eq!(
            told.text.contains("heading \"Basket\""),
            whole,
            "{outline}: {}",
            told.text
        );
    }
}

#[gpui::test]
fn typing_into_a_dropped_ref_is_told_the_same_way(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let typing = json!({ "ref": "e1", "text": "SAVE5" });
    let answer = call(&agents, "claude-code", "type", typing, cx);
    gone(
        &agents,
        &browser,
        &answer,
        "The element isn't on the page any more, or is hidden. Take a new snapshot.",
        Failure::Action,
        cx,
    );
    let told = page_done(&agents, &browser, answer, redrawn(), cx);
    assert!(told.error);
    assert!(
        told.text.starts_with("Not done: that element isn't"),
        "{}",
        told.text
    );
    assert!(told.text.contains("Pay now"), "{}", told.text);
}

#[gpui::test]
fn other_failures_come_without_an_outline(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let answer = call(&agents, "claude-code", "click", json!({ "ref": "e3" }), cx);
    let pages = browser.pages.borrow().len();
    let request = browser.pages.borrow().last().unwrap().1;
    agents.update(cx, |agents, cx| {
        agents.page_done(
            request,
            "The page didn't take the click.".into(),
            Some(Failure::Other),
            cx,
        )
    });
    assert_eq!(
        answer.recv().unwrap(),
        ToolResult::error("The page didn't take the click.")
    );
    assert_eq!(browser.pages.borrow().len(), pages, "it looked at the page");
}

#[gpui::test]
fn a_look_that_fails_ends_the_call_once(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let answer = call(&agents, "claude-code", "click", json!({ "ref": "e3" }), cx);
    gone(&agents, &browser, &answer, CORE, Failure::Other, cx);
    let pages = browser.pages.borrow().len();
    let request = browser.pages.borrow().last().unwrap().1;
    agents.update(cx, |agents, cx| {
        agents.page_done(request, CORE.into(), Some(Failure::Other), cx)
    });
    let told = answer.recv().unwrap();
    assert!(
        told.error && told.text.starts_with("Not done: "),
        "{}",
        told.text
    );
    assert_eq!(browser.pages.borrow().len(), pages, "it looked again");
    assert!(answer.try_recv().is_err(), "it answered twice");
}
