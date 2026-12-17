use super::*;
use crate::agents::saved_logins::{
    LOGGED_NOT, LOGGED_OFF, LOGGED_ONCE, NOT_SIGNED_IN, OFF, ONCE, SIGNED_IN,
};

fn sign_in_tree(password: bool) -> String {
    json!({ "nodes": [
        { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Sign in" },
          "childIds": ["2"] },
        { "nodeId": "2", "role": { "value": "textbox" }, "name": { "value": "Password" },
          "backendDOMNodeId": 61, "password": password },
    ]})
    .to_string()
}

fn at_sign_in(password: bool, on: bool, cx: &mut TestAppContext) -> (Entity<Agents>, Rc<Made>) {
    let (agents, browser, _) = connected(cx);
    let answer = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
    assert!(!page_done(&agents, &browser, answer, sign_in_tree(password), cx).error);
    agents.update(cx, |agents, cx| agents.set_saved_logins("Default", on, cx));
    (agents, browser)
}

fn sign_in(agents: &Entity<Agents>, cx: &mut TestAppContext) -> mpsc::Receiver<ToolResult> {
    call(agents, "claude-code", "sign_in", json!({ "tab": 20 }), cx)
}

fn signs_in(browser: &Made) -> bool {
    (browser.pages.borrow().last()).is_some_and(|page| page.2 == PageAction::SignIn)
}

#[gpui::test]
fn saved_logins_are_off_until_the_user_turns_them_on(cx: &mut TestAppContext) {
    let (agents, browser) = at_sign_in(true, false, cx);
    assert!(!agents.read_with(cx, |agents, _| agents.saved_logins("Default")));
    let answer = sign_in(&agents, cx);
    assert_eq!(answer.recv().unwrap(), ToolResult::error(OFF));
    assert!(!signs_in(&browser), "the browser filled while off");
    let log = log(&agents, "claude-code", cx);
    assert_eq!(
        log[0],
        (
            tools::SIGN_IN.into(),
            "example.com".into(),
            LOGGED_OFF.into()
        )
    );
}

#[gpui::test]
fn a_sign_in_fills_the_main_frames_password_field_and_answers_with_the_page(
    cx: &mut TestAppContext,
) {
    let (agents, browser) = at_sign_in(true, true, cx);
    let answer = sign_in(&agents, cx);
    let (tab, request, action, element, text) = browser.pages.borrow().last().unwrap().clone();
    assert_eq!(
        (tab, action, element, text.as_str()),
        (20, PageAction::SignIn, 61, "")
    );
    agents.update(cx, |agents, cx| {
        agents.page_done(request, String::new(), None, cx)
    });
    assert!(answer.try_recv().is_err(), "it answered before the page");
    let (_, _, action, ..) = browser.pages.borrow().last().unwrap().clone();
    assert_eq!(action, PageAction::Snapshot);
    let page = page_done(&agents, &browser, answer, sign_in_tree(false), cx);
    assert!(!page.error, "{page:?}");
    assert!(page.text.starts_with(SIGNED_IN), "{}", page.text);
    let log = log(&agents, "claude-code", cx);
    assert_eq!(
        log[0],
        (tools::SIGN_IN.into(), "example.com".into(), String::new())
    );
    assert_eq!(tools::describe(tools::SIGN_IN), "Submitted a saved login");
}

#[gpui::test]
fn a_sign_in_that_didnt_get_in_leaves_the_next_to_the_user(cx: &mut TestAppContext) {
    let (agents, browser) = at_sign_in(true, true, cx);
    let answer = sign_in(&agents, cx);
    let request = browser.pages.borrow().last().unwrap().1;
    let said = "The browser didn't sign in on this page.";
    agents.update(cx, |agents, cx| {
        agents.page_done(request, said.into(), Some(Failure::Other), cx)
    });
    assert_eq!(answer.recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
    let pages = browser.pages.borrow().len();
    assert_eq!(
        sign_in(&agents, cx).recv().unwrap(),
        ToolResult::error(ONCE)
    );
    assert_eq!(browser.pages.borrow().len(), pages, "it filled again");
    let log = log(&agents, "claude-code", cx);
    assert_eq!(log[1].2, LOGGED_NOT);
    assert_eq!(log[0].2, LOGGED_ONCE);
}

#[gpui::test]
fn a_redirect_with_an_uncertain_result_does_not_repeat_or_read_the_destination(
    cx: &mut TestAppContext,
) {
    use crate::agents::saved_logins::{LOGGED_UNCONFIRMED, UNCONFIRMED};

    for (url, message, reason) in [
        ("https://www.example.com/", NOT_SIGNED_IN, LOGGED_NOT),
        (
            "https://www.example.com/welcome",
            UNCONFIRMED,
            LOGGED_UNCONFIRMED,
        ),
        (
            "https://other.example.test/?private=hidden",
            UNCONFIRMED,
            LOGGED_UNCONFIRMED,
        ),
    ] {
        let (agents, browser) = at_sign_in(true, true, cx);
        let answer = sign_in(&agents, cx);
        let request = browser.pages.borrow().last().unwrap().1;
        let pages = browser.pages.borrow().len();
        browser
            .tabs
            .borrow_mut()
            .iter_mut()
            .find(|t| t.0 == 20)
            .unwrap()
            .3 = url;
        agents.update(cx, |a, cx| {
            a.page_done(request, "hidden".into(), Some(Failure::NotSignedIn), cx);
        });
        assert_eq!(answer.try_recv().unwrap(), ToolResult::error(message));
        assert_eq!(log(&agents, "claude-code", cx)[0].2, reason);
        browser
            .tabs
            .borrow_mut()
            .iter_mut()
            .find(|t| t.0 == 20)
            .unwrap()
            .3 = "https://www.example.com/";
        assert_eq!(
            sign_in(&agents, cx).try_recv().unwrap(),
            ToolResult::error(ONCE)
        );
        assert_eq!(browser.pages.borrow().len(), pages);
    }
}

#[gpui::test]
fn no_password_field_is_no_fill(cx: &mut TestAppContext) {
    let (agents, browser) = at_sign_in(false, true, cx);
    let answer = sign_in(&agents, cx);
    assert_eq!(answer.recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
    assert!(!signs_in(&browser));
}

#[gpui::test]
fn the_browser_refuses_protected_contexts_before_filling(cx: &mut TestAppContext) {
    for case in [
        "private",
        "private task",
        "http",
        "never",
        "sensitive",
        "fenced",
        "different profile",
    ] {
        let (agents, browser) = at_sign_in(true, true, cx);
        let key = session_key(&agents, "claude-code", cx);
        agents.update(cx, |a, cx| {
            let space = a.browser.space_of(20, cx);
            match case {
                "private" => browser.private.borrow_mut().push(space),
                "private task" => a.task_mut(&key).unwrap().private = true,
                "http" => {
                    browser
                        .tabs
                        .borrow_mut()
                        .iter_mut()
                        .find(|t| t.0 == 20)
                        .unwrap()
                        .3 = "http://www.example.com/"
                }
                "never" => {
                    a.grants
                        .entry("claude-code".into())
                        .or_default()
                        .insert("example.com".into(), false);
                }
                "sensitive" => a.mark_sensitive("Default", "example.com", true, cx),
                "fenced" => {
                    a.fence("Default", "example.com", cx).unwrap();
                }
                "different profile" => {
                    a.set_task_saved_logins(&key, true, cx);
                    a.task_mut(&key).unwrap().space = 999;
                    browser.profiles.borrow_mut().insert(0, (999, "Work"));
                }
                _ => unreachable!(),
            }
        });
        let result = sign_in(&agents, cx).try_recv().unwrap();
        assert!(result.error, "{case}");
        assert!(!signs_in(&browser), "{case}");
    }
}

#[gpui::test]
fn disabling_a_profile_withdraws_only_that_profiles_previous_task_allows(cx: &mut TestAppContext) {
    let (a, b) = at_sign_in(true, false, cx);
    let key = session_key(&a, "claude-code", cx);
    a.update(cx, |a, cx| {
        a.set_task_saved_logins(&key, true, cx);
        a.set_saved_logins("Work", false, cx);
        assert!(a.task_saved_logins(&key));
        a.set_saved_logins("Default", true, cx);
        a.set_saved_logins("Default", false, cx);
        assert!(!a.task_saved_logins(&key));
    });
    assert_eq!(sign_in(&a, cx).try_recv().unwrap(), ToolResult::error(OFF));
    assert!(!signs_in(&b));
    a.update(cx, |v, cx| v.set_task_saved_logins(&key, true, cx));
    let _answer = sign_in(&a, cx);
    assert!(signs_in(&b));
}

#[gpui::test]
fn an_ask_rule_never_offers_to_override_a_blocked_login(cx: &mut TestAppContext) {
    use crate::agents::tool_policy::{Decision, Rule};
    for (enabled, url) in [
        (false, "https://www.example.com/"),
        (true, "http://www.example.com/"),
        (true, "https://www.example.com:8443/path?key=private"),
    ] {
        let (a, b) = at_sign_in(true, enabled, cx);
        b.tabs
            .borrow_mut()
            .iter_mut()
            .find(|t| t.0 == 20)
            .unwrap()
            .3 = url;
        a.update(cx, |v, cx| {
            v.save_rule(Rule::new(tools::SIGN_IN, Decision::Ask).unwrap(), false, cx)
        })
        .unwrap();
        let reply = sign_in(&a, cx);
        let reviews = a.read_with(cx, |v, _| v.tool_reviews(None));
        if url.contains(":8443") {
            assert_eq!(reviews.len(), 1);
            assert!(
                reviews[0]
                    .detail
                    .starts_with("Tab 20 · https://www.example.com:8443\n")
            );
            assert!(!reviews[0].detail.contains("private"));
            assert!(reply.try_recv().is_err());
        } else {
            assert!(reviews.is_empty());
            assert!(reply.try_recv().unwrap().error);
        }
        assert!(!signs_in(&b));
    }
}

#[gpui::test]
fn each_approved_login_is_bound_to_one_request_and_page(cx: &mut TestAppContext) {
    use crate::agents::tool_policy::{Decision, Rule};
    for case in ["no", "expires", "navigation", "edit", "permission", "once"] {
        let (a, b) = at_sign_in(true, true, cx);
        a.update(cx, |v, cx| {
            v.save_rule(Rule::new(tools::SIGN_IN, Decision::Ask).unwrap(), false, cx)
        })
        .unwrap();
        let reply = sign_in(&a, cx);
        let reviews = a.read_with(cx, |v, _| v.tool_reviews(None));
        assert_eq!(reviews.len(), 1);
        let review = &reviews[0];
        assert!(
            review
                .detail
                .starts_with("Tab 20 · https://www.example.com\n")
        );
        assert!(!signs_in(&b));
        match case {
            "expires" => {
                cx.run_until_parked();
                cx.executor().advance_clock(Duration::from_secs(92));
                cx.run_until_parked();
            }
            "navigation" => a.update(cx, |v, cx| v.tab_at(20, "https://www.example.com/new", cx)),
            "edit" => a.update(cx, |v, cx| {
                v.page_in_field(20, true, cx);
                v.page_in_field(20, false, cx);
            }),
            "permission" => a.update(cx, |v, cx| {
                v.set_saved_logins("Default", false, cx);
                v.set_saved_logins("Default", true, cx);
            }),
            _ => {}
        }
        a.update(cx, |v, cx| {
            v.answer_tool(review.id, case != "no", cx);
            v.answer_tool(review.id, true, cx);
        });
        let fills = b
            .pages
            .borrow()
            .iter()
            .filter(|p| p.2 == PageAction::SignIn)
            .count();
        assert_eq!(fills, usize::from(case == "once"), "{case}");
        if case != "once" {
            assert!(reply.try_recv().unwrap().error);
        }
    }
}
