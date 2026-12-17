use std::sync::Mutex;

use super::*;
use crate::agents::saved_logins::{LOGGED_NOT, LOGGED_ONCE, NOT_SIGNED_IN, OFF, ONCE, SIGNED_IN};
use crate::agents::vaults::{Login, Vault};

const USERNAME: &str = "ada@example.com";
const PASSWORD: &str = "made-up-password-0001";

fn sign_in_tree(password: bool) -> String {
    json!({ "nodes": [
        { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Sign in" },
          "childIds": ["2"] },
        { "nodeId": "2", "role": { "value": "textbox" }, "name": { "value": "Password" },
          "backendDOMNodeId": 61, "password": password },
    ]})
    .to_string()
}

type Asked = Arc<Mutex<Vec<(Vec<Vault>, String, String)>>>;

fn at_sign_in(
    vaults: &[Vault],
    gives: bool,
    cx: &mut TestAppContext,
) -> (Entity<Agents>, Rc<Made>, Asked) {
    let (agents, browser, _) = connected(cx);
    let answer = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
    assert!(!page_done(&agents, &browser, answer, sign_in_tree(true), cx).error);
    let asked: Asked = Arc::default();
    let heard = asked.clone();
    agents.update(cx, |agents, cx| {
        agents.set_saved_logins("Default", true, cx);
        for vault in vaults {
            agents.set_sign_in_vault("Default", *vault, true, cx);
        }
        agents.set_vault_lookup(Arc::new(move |vaults, profile, page| {
            let asked = (vaults.to_vec(), profile.to_string(), page.to_string());
            heard.lock().unwrap().push(asked);
            gives.then(|| Login {
                username: USERNAME.to_string().into(),
                password: PASSWORD.to_string().into(),
            })
        }));
    });
    (agents, browser, asked)
}

fn sign_in(agents: &Entity<Agents>, cx: &mut TestAppContext) -> mpsc::Receiver<ToolResult> {
    call(agents, "claude-code", "sign_in", json!({ "tab": 20 }), cx)
}

#[gpui::test]
fn legacy_engines_refuse_sign_in_before_review_or_lookup_and_allow_revocation(
    cx: &mut TestAppContext,
) {
    use crate::agents::tool_policy::{Decision, Rule};
    for ask in [false, true] {
        let (a, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
        browser.legacy_sign_in.set(true);
        if ask {
            a.update(cx, |v, cx| {
                v.save_rule(Rule::new(tools::SIGN_IN, Decision::Ask).unwrap(), false, cx)
            })
            .unwrap();
        }
        let answer = sign_in(&a, cx);
        cx.run_until_parked();
        let reply = answer.try_recv().unwrap();
        assert!(reply.error && reply.text.contains("hand_off"));
        says_no_secret(&reply.text);
        a.update(cx, |v, cx| {
            assert!(v.vault_requests(browser.front_space(), cx).is_empty());
            assert!(v.tool_reviews(None).is_empty());
            assert!(v.saved_logins("Default") && v.sign_in_vault("Default", Vault::Bitwarden));
            v.set_saved_logins("Default", false, cx);
            v.set_sign_in_vault("Default", Vault::Bitwarden, false, cx);
            v.set_saved_logins("Default", true, cx);
            v.set_sign_in_vault("Default", Vault::Bitwarden, true, cx);
            assert!(!v.saved_logins("Default") && !v.sign_in_vault("Default", Vault::Bitwarden));
        });
        assert!(
            !browser
                .pages
                .borrow()
                .iter()
                .any(|page| page.2 == PageAction::SignIn)
        );
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[gpui::test]
fn a_rule_can_block_a_sign_in_without_recording_the_form_or_using_a_manager(
    cx: &mut TestAppContext,
) {
    use crate::agents::tool_policy::{Decision, Rule};
    let (a, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
    a.update(cx, |v, cx| {
        v.save_rule(Rule::new("*", Decision::Deny).unwrap(), false, cx)
    })
    .unwrap();
    let answer = sign_in(&a, cx);
    cx.run_until_parked();
    let reply = answer.try_recv().unwrap();
    assert!(reply.error);
    says_no_secret(&reply.text);
    let activity = a.read_with(cx, |v, _| v.inspect_activity("Default"));
    let refused = activity
        .iter()
        .find(|row| row.action == "Sign-in request")
        .unwrap();
    assert!(refused.refused && refused.origin.is_empty());
    assert!(!format!("{refused:?}").contains("www.example.com"));
    assert!(
        !browser
            .pages
            .borrow()
            .iter()
            .any(|p| p.2 == PageAction::SignIn)
    );
    assert!(asked.lock().unwrap().is_empty());
}

#[gpui::test]
fn selected_login_binds_to_one_live_review_and_never_tries_another_account(
    cx: &mut TestAppContext,
) {
    use crate::agents::tool_policy::{Decision, Rule};
    let chosen = || Login {
        username: USERNAME.to_string().into(),
        password: PASSWORD.to_string().into(),
    };
    for case in [
        "once",
        "wrong site",
        "expired",
        "declined",
        "lock",
        "edit",
        "permission",
        "private",
        "profile",
        "space",
        "missing field",
        "left vault",
    ] {
        let (a, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
        a.update(cx, |v, cx| {
            v.save_rule(Rule::new(tools::SIGN_IN, Decision::Ask).unwrap(), false, cx)
        })
        .unwrap();
        let answer = sign_in(&a, cx);
        let request = a.read_with(cx, |v, cx| {
            let requests = v.vault_requests(browser.front_space(), cx);
            assert_eq!(requests.len(), 1, "{case}");
            assert_eq!(requests[0].origin, "https://www.example.com");
            assert_eq!(requests[0].tab, 20);
            assert!(
                !v.tool_reviews(None)
                    .iter()
                    .any(|r| r.detail.contains(USERNAME) || r.detail.contains(PASSWORD))
            );
            requests.into_iter().next().unwrap()
        });
        a.update(cx, |v, cx| {
            assert!(v.use_vault_login(&request, chosen(), cx).is_err());
            v.reserve_vault_login(&request, cx).unwrap();
            assert!(v.reserve_vault_login(&request, cx).is_err());
            assert!(v.tool_reviews_in(request.space, None).is_empty());
            assert!(v.vault_requests(request.space, cx).is_empty());
            v.answer_tool_in(request.space, request.id, true, cx);
            assert!(v.vault_login_current(&request, cx));
        });
        if case == "expired" {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_secs(92));
            cx.run_until_parked();
        }
        a.update(cx, |v, cx| {
            let target = browser.space_of(20, cx);
            match case {
                "wrong site" => {
                    browser
                        .tabs
                        .borrow_mut()
                        .iter_mut()
                        .find(|t| t.0 == 20)
                        .unwrap()
                        .3 = "https://other.example.com/"
                }
                "declined" => v.answer_tool(request.id, false, cx),
                "lock" => v.cancel_tool_reviews(cx),
                "edit" => {
                    v.page_in_field(20, true, cx);
                    v.page_in_field(20, false, cx);
                }
                "permission" => v.set_saved_logins("Default", false, cx),
                "private" => browser.private.borrow_mut().push(target),
                "profile" => browser.profiles.borrow_mut().insert(0, (target, "Work")),
                "space" => browser.front.set(Some(request.space + 1)),
                "left vault" => {
                    browser.front.set(Some(request.space + 1));
                    v.decline_vault_login(&request, cx);
                    browser.front.set(Some(request.space));
                    assert!(!v.vault_login_current(&request, cx));
                    assert!(v.tool_reviews(None).is_empty());
                }
                "missing field" => {
                    v.refs.remove(&20);
                }
                _ => {}
            }
            assert_eq!(
                v.use_vault_login(&request, chosen(), cx).is_ok(),
                case == "once",
                "{case}"
            );
            assert!(v.use_vault_login(&request, chosen(), cx).is_err());
        });
        assert_eq!(
            browser
                .pages
                .borrow()
                .iter()
                .filter(|p| p.2 == PageAction::SignIn)
                .count(),
            usize::from(case == "once"),
            "{case}"
        );
        if case == "once" {
            let (tab, attempt, _, element, text) = last_page(&browser);
            assert_eq!((tab, element), (20, 61));
            assert!(text == format!("{USERNAME}\n{PASSWORD}"));
            a.update(cx, |v, cx| {
                v.page_done(attempt, String::new(), Some(Failure::NoSavedLogin), cx)
            });
            cx.run_until_parked();
            let reply = answer.try_recv().unwrap();
            assert!(reply.error);
            says_no_secret(&reply.text);
            assert_eq!(
                browser
                    .pages
                    .borrow()
                    .iter()
                    .filter(|p| p.2 == PageAction::SignIn)
                    .count(),
                1
            );
        }
        assert!(asked.lock().unwrap().is_empty());
    }
}

fn last_page(browser: &Made) -> (u64, u64, PageAction, i64, String) {
    browser.pages.borrow().last().unwrap().clone()
}

fn no_saved_login(agents: &Entity<Agents>, browser: &Made, cx: &mut TestAppContext) {
    let (_, request, action, _, text) = last_page(browser);
    assert_eq!((action, text.as_str()), (PageAction::SignIn, ""));
    let said = "The profile has no saved login for this page.";
    agents.update(cx, |agents, cx| {
        agents.page_done(request, said.into(), Some(Failure::NoSavedLogin), cx)
    });
    cx.run_until_parked();
}

fn says_no_secret(text: &str) {
    assert!(
        !text.contains(PASSWORD),
        "the password reached the agent: {text}"
    );
    assert!(
        !text.contains(USERNAME),
        "the account reached the agent: {text}"
    );
}

#[gpui::test]
fn a_pending_manager_lookup_must_still_belong_to_the_same_page_and_permission(
    cx: &mut TestAppContext,
) {
    for case in [
        "manager",
        "profile",
        "fence",
        "navigation",
        "moved",
        "private",
        "private task",
        "editing",
        "changed profile",
        "lock",
        "stop",
    ] {
        let (agents, browser, _) = at_sign_in(&[Vault::Bitwarden], true, cx);
        let answer = sign_in(&agents, cx);
        let (tab, request, action, _, text) = last_page(&browser);
        assert_eq!((action, text.as_str()), (PageAction::SignIn, ""));
        agents.update(cx, |a, cx| {
            a.page_done(request, String::new(), Some(Failure::NoSavedLogin), cx);
            assert_eq!(a.in_flight.signing.len(), 1);
            let space = a.browser.space_of(tab, cx);
            match case {
                "manager" => {
                    a.set_sign_in_vault("Default", Vault::Bitwarden, false, cx);
                    a.set_sign_in_vault("Default", Vault::Bitwarden, true, cx);
                }
                "profile" => {
                    a.set_saved_logins("Default", false, cx);
                    a.set_saved_logins("Default", true, cx);
                }
                "fence" => {
                    a.fence("Default", "example.com", cx).unwrap();
                    a.unfence("Default", "example.com", cx);
                }
                "navigation" => a.tab_state(tab, "https://www.example.com/", true, true, cx),
                "moved" => {
                    browser
                        .tabs
                        .borrow_mut()
                        .iter_mut()
                        .find(|t| t.0 == tab)
                        .unwrap()
                        .3 = "https://www.example.com/moved"
                }
                "private" => browser.private.borrow_mut().push(space),
                "private task" => {
                    a.tasks
                        .tasks
                        .iter_mut()
                        .find(|t| t.session.is_some())
                        .unwrap()
                        .private = true
                }
                "editing" => {
                    a.page_in_field(tab, true, cx);
                    a.page_in_field(tab, false, cx);
                }
                "changed profile" => browser.profiles.borrow_mut().insert(0, (space, "Work")),
                "lock" => a.cancel_tool_reviews(cx),
                "stop" => a.stop_agent("claude-code", cx),
                _ => unreachable!(),
            }
        });
        cx.run_until_parked();
        assert_eq!(
            browser
                .pages
                .borrow()
                .iter()
                .filter(|p| p.2 == PageAction::SignIn)
                .count(),
            1,
            "{case}"
        );
        let result = answer.try_recv().unwrap();
        assert!(result.error, "{case}");
        says_no_secret(&result.text);
        assert!(agents.read_with(cx, |a, _| a.in_flight.signing.is_empty()));
    }
}

#[gpui::test]
fn a_revoked_manager_cannot_be_used_when_the_core_answers_late(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
    let answer = sign_in(&agents, cx);
    agents.update(cx, |a, cx| {
        a.set_sign_in_vault("Default", Vault::Bitwarden, false, cx);
        a.set_sign_in_vault("Default", Vault::Bitwarden, true, cx);
    });
    no_saved_login(&agents, &browser, cx);
    assert!(answer.try_recv().unwrap().error);
    assert!(asked.lock().unwrap().is_empty());
}

#[gpui::test]
fn with_no_saved_login_the_browser_signs_in_from_the_password_manager(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
    let answer = sign_in(&agents, cx);
    no_saved_login(&agents, &browser, cx);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, [Vault::Bitwarden]);
    assert_eq!(asked[0].1, "Default");
    let (tab, request, action, element, text) = last_page(&browser);
    assert_eq!((tab, action, element), (20, PageAction::SignIn, 61));
    assert_eq!(
        text,
        format!("{USERNAME}\n{PASSWORD}"),
        "the core fills what it gave"
    );
    agents.update(cx, |agents, cx| {
        agents.page_done(request, String::new(), None, cx)
    });
    assert!(answer.try_recv().is_err(), "it answered before the page");
    let page = page_done(&agents, &browser, answer, sign_in_tree(false), cx);
    assert!(!page.error, "{page:?}");
    assert!(page.text.starts_with(SIGNED_IN), "{}", page.text);
    says_no_secret(&page.text);
    let log = log(&agents, "claude-code", cx);
    assert_eq!(
        log[0],
        (tools::SIGN_IN.into(), "example.com".into(), String::new())
    );
    for (what, site, why) in &log {
        says_no_secret(&format!("{what} {site} {why}"));
    }
}

#[gpui::test]
fn password_managers_are_off_until_the_user_turns_one_on(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[], true, cx);
    let answer = sign_in(&agents, cx);
    no_saved_login(&agents, &browser, cx);
    assert_eq!(answer.recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
    assert!(
        asked.lock().unwrap().is_empty(),
        "it asked a password manager"
    );
    assert_eq!(
        browser
            .pages
            .borrow()
            .iter()
            .filter(|page| page.2 == PageAction::SignIn)
            .count(),
        1
    );
}

#[gpui::test]
fn a_password_manager_needs_sign_in_itself_turned_on(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[Vault::OnePassword], true, cx);
    agents.update(cx, |agents, cx| {
        agents.set_saved_logins("Default", false, cx)
    });
    let pages = browser.pages.borrow().len();
    assert_eq!(sign_in(&agents, cx).recv().unwrap(), ToolResult::error(OFF));
    assert_eq!(browser.pages.borrow().len(), pages, "it filled while off");
    assert!(asked.lock().unwrap().is_empty());
}

#[gpui::test]
fn two_enabled_managers_require_the_user_to_choose_before_any_lookup(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&Vault::ALL, true, cx);
    let answer = sign_in(&agents, cx);
    no_saved_login(&agents, &browser, cx);
    assert_eq!(answer.recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(last_page(&browser).4, "");
    assert_eq!(log(&agents, "claude-code", cx)[0].2, LOGGED_NOT);
}

#[gpui::test]
fn a_locked_vault_or_several_logins_is_the_users_step(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[Vault::OnePassword], false, cx);
    let answer = sign_in(&agents, cx);
    no_saved_login(&agents, &browser, cx);
    assert_eq!(answer.recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, [Vault::OnePassword]);
    let fills = browser
        .pages
        .borrow()
        .iter()
        .filter(|page| page.2 == PageAction::SignIn)
        .count();
    assert_eq!(fills, 1, "it filled without a login");
    assert_eq!(
        sign_in(&agents, cx).recv().unwrap(),
        ToolResult::error(ONCE)
    );
    let log = log(&agents, "claude-code", cx);
    assert_eq!(log[1].2, LOGGED_NOT);
    assert_eq!(log[0].2, LOGGED_ONCE);
}

#[gpui::test]
fn a_password_managers_login_that_didnt_get_in_is_emptied_and_handed_off(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
    let answer = sign_in(&agents, cx);
    no_saved_login(&agents, &browser, cx);
    let (_, request, ..) = last_page(&browser);
    let said = "The browser didn't sign in on this page.";
    agents.update(cx, |agents, cx| {
        agents.page_done(request, said.into(), Some(Failure::Other), cx)
    });
    cx.run_until_parked();
    let answered = answer.recv().unwrap();
    assert_eq!(answered, ToolResult::error(NOT_SIGNED_IN));
    says_no_secret(&answered.text);
    assert_eq!(asked.lock().unwrap().len(), 1, "it asked again");
    let fills = browser
        .pages
        .borrow()
        .iter()
        .filter(|page| page.2 == PageAction::SignIn)
        .count();
    assert_eq!(fills, 2);
}

#[gpui::test]
fn a_saved_login_that_didnt_get_in_asks_no_password_manager(cx: &mut TestAppContext) {
    let (agents, browser, asked) = at_sign_in(&[Vault::Bitwarden], true, cx);
    let answer = sign_in(&agents, cx);
    let (_, request, ..) = last_page(&browser);
    agents.update(cx, |agents, cx| {
        agents.page_done(request, String::new(), Some(Failure::Other), cx)
    });
    cx.run_until_parked();
    assert_eq!(answer.recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
    assert!(asked.lock().unwrap().is_empty());
}

#[gpui::test]
fn turning_sign_in_off_stops_the_cores_sign_in_or_waits_for_its_real_answer(
    cx: &mut TestAppContext,
) {
    for stops in [true, false] {
        let (agents, browser, _) = at_sign_in(&[Vault::Bitwarden], true, cx);
        browser.uncancellable.set(!stops);
        let answer = sign_in(&agents, cx);
        let (tab, request, action, ..) = last_page(&browser);
        assert_eq!(action, PageAction::SignIn);
        agents.update(cx, |a, cx| a.set_saved_logins("Default", false, cx));
        assert_eq!(*browser.page_cancels.borrow(), [(tab, request)]);
        if stops {
            assert_eq!(answer.try_recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
            let logged = log(&agents, "claude-code", cx);
            assert_eq!(logged[0].2, LOGGED_NOT);
            let pages = browser.pages.borrow().len();
            agents.update(cx, |a, cx| a.page_done(request, String::new(), None, cx));
            cx.run_until_parked();
            assert!(answer.try_recv().is_err(), "a late answer replied twice");
            assert_eq!(log(&agents, "claude-code", cx), logged);
            assert_eq!(browser.pages.borrow().len(), pages, "a late answer went on");
            continue;
        }
        assert!(
            answer.try_recv().is_err(),
            "it said not signed in too early"
        );
        agents.update(cx, |a, cx| {
            a.page_done(request, String::new(), Some(Failure::NoSavedLogin), cx)
        });
        cx.run_until_parked();
        assert_eq!(answer.try_recv().unwrap(), ToolResult::error(NOT_SIGNED_IN));
        assert_eq!(log(&agents, "claude-code", cx)[0].2, LOGGED_NOT);
        let fills = (browser.pages.borrow().iter())
            .filter(|p| p.2 == PageAction::SignIn)
            .count();
        assert_eq!(
            fills, 1,
            "it asked the password manager after access was off"
        );
    }
}

#[gpui::test]
fn a_sign_in_the_core_already_submitted_reports_what_happened(cx: &mut TestAppContext) {
    let (agents, browser, _) = at_sign_in(&[], true, cx);
    browser.uncancellable.set(true);
    let answer = sign_in(&agents, cx);
    let (_, request, ..) = last_page(&browser);
    agents.update(cx, |a, cx| a.set_saved_logins("Default", false, cx));
    agents.update(cx, |a, cx| a.page_done(request, String::new(), None, cx));
    let page = page_done(&agents, &browser, answer, sign_in_tree(false), cx);
    assert!(page.text.starts_with(SIGNED_IN), "{}", page.text);
    assert_eq!(log(&agents, "claude-code", cx)[0].2, "");
}
