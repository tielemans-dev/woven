use super::*;
use crate::agents::tool_policy::{Decision, Rule};

fn change(a: &Entity<Agents>, pattern: &str, d: Decision, remove: bool, cx: &mut TestAppContext) {
    let rule = Rule::new(pattern, d).unwrap();
    a.update(cx, |v, cx| v.save_rule(rule, remove, cx)).unwrap();
}
fn pending(a: &Entity<Agents>, cx: &mut TestAppContext) -> u64 {
    a.read_with(cx, |v, _| {
        let list = v.tool_reviews(None);
        assert_eq!(list.len(), 1);
        list[0].id
    })
}
#[gpui::test]
fn site_changes_cancel_affected_reviews_but_leave_other_sites_and_profiles_alone(
    cx: &mut TestAppContext,
) {
    let (a, _, _) = connected(cx);
    change(&a, "read_page", Decision::Ask, false, cx);
    let answer = call(&a, "claude-code", "read_page", json!({"tab":20}), cx);
    let id = pending(&a, cx);
    a.update(cx, |v, cx| {
        v.fence("Work", "example.com", cx).unwrap();
        v.fence("Default", "another.example", cx).unwrap();
        v.set_saved_logins("Default", true, cx);
        assert_eq!(v.tool_reviews(None).len(), 1);
        v.fence("Default", "example.com", cx).unwrap();
        v.unfence("Default", "example.com", cx);
        assert!(v.tool_reviews(None).is_empty());
        v.answer_tool(id, true, cx);
    });
    assert!(answer.try_recv().unwrap().error);
    let next = call(&a, "claude-code", "read_page", json!({"tab":20}), cx);
    let _ = pending(&a, cx);
    a.update(cx, |v, cx| {
        v.mark_sensitive("Default", "example.com", true, cx)
    });
    assert!(next.try_recv().unwrap().error);
}

#[gpui::test]
fn one_decision_cannot_approve_a_second_request(cx: &mut TestAppContext) {
    let (a, _, _) = connected(cx);
    change(&a, "list_*", Decision::Ask, false, cx);
    let answer = call(&a, "claude-code", "list_tabs", json!({}), cx);
    assert!(answer.try_recv().is_err());
    let first = pending(&a, cx);
    a.update(cx, |v, cx| v.answer_tool(first, true, cx));
    assert!(answer.try_recv().unwrap().text.contains("Example Domain"));
    let next = call(&a, "claude-code", "list_tabs", json!({}), cx);
    a.update(cx, |v, cx| v.answer_tool(first, true, cx));
    assert!(next.try_recv().is_err());
    let second = pending(&a, cx);
    assert_ne!(first, second);
    a.update(cx, |v, cx| v.answer_tool(second, false, cx));
    assert!(next.try_recv().unwrap().text.contains("declined"));
}
#[gpui::test]
fn navigation_rejection_expiry_and_rule_changes_invalidate_an_approval(cx: &mut TestAppContext) {
    let (a, b, _) = connected(cx);
    change(&a, "read_page", Decision::Ask, false, cx);
    for mode in 0..4 {
        let answer = call(&a, "claude-code", "read_page", json!({"tab":20}), cx);
        let id = pending(&a, cx);
        match mode {
            0 => a.update(cx, |v, cx| v.tab_at(20, "https://www.example.com/", cx)),
            1 => a.update(cx, |v, cx| {
                v.page_in_field(20, true, cx);
                v.page_in_field(20, false, cx);
                assert!(v.tool_reviews(None).is_empty());
            }),
            2 => {
                cx.run_until_parked();
                cx.executor().advance_clock(Duration::from_secs(92));
                cx.run_until_parked();
            }
            _ => change(&a, "*", Decision::Deny, false, cx),
        }
        a.update(cx, |v, cx| v.answer_tool(id, true, cx));
        assert!(answer.try_recv().unwrap().error);
    }
    assert!(b.reads.borrow().is_empty());
}
#[gpui::test]
fn review_and_allow_cannot_override_a_tab_boundary(cx: &mut TestAppContext) {
    let (a, b, _) = connected(cx);
    change(&a, "*", Decision::Allow, false, cx);
    change(&a, "read_page", Decision::Ask, false, cx);
    for asks in [true, false] {
        let answer = call(&a, "claude-code", "read_page", json!({"tab":10}), cx);
        if asks {
            let id = pending(&a, cx);
            a.update(cx, |v, cx| v.answer_tool(id, true, cx));
        }
        assert!(answer.try_recv().unwrap().error);
        if asks {
            change(&a, "read_page", Decision::Ask, true, cx);
        }
    }
    assert!(b.reads.borrow().is_empty());
}
#[gpui::test]
fn batches_and_client_tools_cannot_bypass_denial(cx: &mut TestAppContext) {
    let (a, b, _) = connected(cx);
    change(&a, "click*", Decision::Deny, false, cx);
    let batch = json!({"tab":20,"steps":[{"action":"snapshot"},{"action":"click","ref":"a1"}]});
    let result = call(&a, "claude-code", "run_steps", batch, cx)
        .try_recv()
        .unwrap();
    assert!(
        result.error && result.text.contains("rule"),
        "{}",
        result.text
    );
    assert!(b.pages.borrow().is_empty());
    change(&a, "mcp.lookup", Decision::Deny, false, cx);
    assert!(
        a.update(cx, |v, cx| v.connector_rule("LookUp", cx))
            .is_err()
    );
    assert!(
        a.update(cx, |v, cx| v.connector_rule("LookUpOther", cx))
            .is_ok()
    );
}

#[gpui::test]
fn the_destination_of_an_open_or_a_navigation_is_part_of_the_review(cx: &mut TestAppContext) {
    for tool in ["open_tab", "navigate"] {
        let (a, _, _) = connected(cx);
        change(&a, tool, Decision::Ask, false, cx);
        let mut args = json!({"url":"https://shop.destination.example/items"});
        if tool == "navigate" {
            args["tab"] = json!(20);
        }
        let reply = call(&a, "claude-code", tool, args.clone(), cx);
        let id = pending(&a, cx);
        a.update(cx, |v, cx| {
            v.fence("Work", "destination.example", cx).unwrap();
            assert_eq!(v.tool_reviews(None).len(), 1);
            v.fence("Default", "destination.example", cx).unwrap();
            assert!(v.tool_reviews(None).is_empty(), "{tool}");
            v.unfence("Default", "destination.example", cx);
            v.answer_tool(id, true, cx);
            v.grants
                .entry("claude-code".into())
                .or_default()
                .insert("shop.destination.example".into(), true);
        });
        assert!(reply.try_recv().unwrap().error);
        let again = call(&a, "claude-code", tool, args, cx);
        let _id = pending(&a, cx);
        a.update(cx, |v, cx| {
            v.revoke("claude-code", Some("shop.destination.example"), cx)
        });
        assert!(again.try_recv().unwrap().error);
    }
}

#[gpui::test]
fn damaged_tool_policy_blocks_connector_discovery_before_any_io(cx: &mut TestAppContext) {
    use crate::agents::connectors::{Auth, Server, Transport};
    let (a, _, _) = connected(cx);
    let server = Server::new(
        "Calendar",
        Transport::Http,
        "http://127.0.0.1:34348/mcp",
        Auth::None,
    )
    .unwrap();
    a.update(cx, |v, _| {
        v.tool_policy = crate::agents::tool_policy::Policy::read(Some(&json!({"bad":"rule"})));
        assert_eq!(
            v.connector_allowed(1, "Default", &server),
            Err(crate::agents::tool_policy::BLOCK)
        );
    });
}

#[gpui::test]
fn the_connected_session_and_only_its_profile_can_review_a_call(cx: &mut TestAppContext) {
    let (a, b, _) = connected(cx);
    let initial = call(&a, "claude-code", "snapshot", json!({"tab":20}), cx);
    assert!(!page_done(&a, &b, initial, shop_tree(), cx).error);
    let key = session_key(&a, "claude-code", cx);
    change(&a, "read_page", Decision::Ask, false, cx);
    let answer = call(&a, "claude-code", "read_page", json!({"tab":20}), cx);
    let id = pending(&a, cx);
    a.update(cx, |v, cx| {
        b.profiles
            .borrow_mut()
            .extend([(7, "Work"), (8, "Default")]);
        assert_eq!(
            v.tool_reviews_in(1, Some(&key))
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            [id]
        );
        assert!(v.tool_reviews_in(1, Some("session-unrelated")).is_empty());
        assert!(v.tool_reviews_in(7, Some(&key)).is_empty());
        b.front.set(Some(7));
        assert!(v.tool_reviews_in(1, Some(&key)).is_empty());
        v.answer_tool_in(1, id, true, cx);
        assert!(answer.try_recv().is_err());
        b.front.set(Some(8));
        v.answer_tool_in(8, id, false, cx);
        assert!(answer.try_recv().unwrap().error);
    });
    assert!(b.reads.borrow().is_empty());
}

#[gpui::test]
fn a_new_page_action_cancels_the_earlier_review(cx: &mut TestAppContext) {
    let (a, b, _) = connected(cx);
    let snapshot = call(&a, "claude-code", "snapshot", json!({"tab":20}), cx);
    assert!(!page_done(&a, &b, snapshot, shop_tree(), cx).error);
    give(&a, Tier::Full, cx);
    let order = call(&a, "claude-code", "click", json!({"tab":20,"ref":"e3"}), cx);
    let id = pending(&a, cx);
    let detail = a.read_with(cx, |v, _| v.tool_reviews(None).remove(0).detail);
    assert!(
        detail.contains("example.com") && detail.contains("click") && detail.contains("order"),
        "{detail}"
    );
    let coupon = call(&a, "claude-code", "click", json!({"tab":20,"ref":"e1"}), cx);
    assert!(order.try_recv().unwrap().error);
    a.update(cx, |v, cx| v.answer_tool(id, true, cx));
    assert!(a.read_with(cx, |v, _| v.held.is_empty()
        && v.tool_reviews(None).is_empty()));
    assert!(!page_done(&a, &b, coupon, shop_tree(), cx).error);
}

fn allowed_session(cx: &mut TestAppContext) -> (Entity<Agents>, Rc<Made>) {
    let (a, b, _) = connected(cx);
    let initial = call(&a, "claude-code", "snapshot", json!({"tab":20}), cx);
    assert!(!page_done(&a, &b, initial, shop_tree(), cx).error);
    b.pages.borrow_mut().clear();
    give(&a, Tier::Full, cx);
    change(&a, "*", Decision::Allow, false, cx);
    (a, b)
}

#[gpui::test]
fn an_unclassified_form_never_submits_under_an_allow_rule(cx: &mut TestAppContext) {
    let (a, b) = allowed_session(cx);
    let agent = "claude-code";
    let tree = focusing(
        vec![
            json!({"nodeId":"1","role":{"value":"RootWebArea"},"childIds":["2"]}),
            json!({"nodeId":"2","role":{"value":"form"},"backendDOMNodeId":31,"childIds":["3","4"]}),
            json!({"nodeId":"3","role":{"value":"textbox"},"name":{"value":"Subject"},"backendDOMNodeId":32,"secret":false,"autofilled":false}),
            json!({"nodeId":"4","role":{"value":"button"},"name":{"value":"次へ"},"backendDOMNodeId":33}),
        ],
        Some("4"),
    );
    let load = call(&a, agent, "snapshot", json!({"tab":20}), cx);
    assert!(!page_done(&a, &b, load, tree, cx).error);
    let (field, button) = a.read_with(cx, |v, _| {
        let refs = &v.refs[&20];
        let name = |node| format!("e{}", refs.number(node).unwrap());
        (name(32), name(33))
    });
    a.update(cx, |v, _| {
        v.grants
            .entry(agent.into())
            .or_default()
            .insert("example.com".into(), true);
    });
    let before = b.pages.borrow().len();
    for (tool, args) in [
        ("click", json!({"tab":20,"ref":button})),
        ("press_key", json!({"tab":20,"key":"Enter"})),
        ("press_key", json!({"tab":20,"key":"Space"})),
        (
            "type",
            json!({"tab":20,"ref":field,"text":"A sample","submit":true}),
        ),
    ] {
        let reply = call(&a, agent, tool, args, cx);
        let review = pending(&a, cx);
        a.update(cx, |v, cx| v.answer_tool(review, false, cx));
        assert!(reply.try_recv().unwrap().error);
        assert_eq!(b.pages.borrow().len(), before);
    }
}

#[gpui::test]
fn full_access_and_allow_rules_do_not_expose_wovens_controls(cx: &mut TestAppContext) {
    let (a, b) = allowed_session(cx);
    let agent = "claude-code";
    change(&a, "read_page", Decision::Ask, false, cx);
    let read = call(&a, agent, "read_page", json!({"tab":20}), cx);
    let review = pending(&a, cx);
    for name in [
        "answer_tool",
        "hand_back",
        "set_tier",
        "grant",
        "set_rule",
        "enable_desktop",
        "settings",
        "execute_script",
        "evaluate",
        "list_cookies",
        "read_passwords",
        "export_vault",
    ] {
        let args = json!({"id":review, "tab":20, "approved":true});
        let denied = call(&a, agent, name, args, cx).try_recv().unwrap();
        assert!(denied.error, "{name}");
        let batch = json!({"tab":20,"steps":[{"action":"snapshot"},{"action":name,"id":review}]});
        let denied = call(&a, agent, "run_steps", batch, cx).try_recv().unwrap();
        assert!(denied.error, "{name}");
        assert_eq!(pending(&a, cx), review);
    }
    assert!(read.try_recv().is_err());
    assert!(b.pages.borrow().is_empty() && b.reads.borrow().is_empty());
    a.update(cx, |v, cx| v.answer_tool(review, false, cx));
    assert!(read.try_recv().unwrap().error);
    assert!(b.reads.borrow().is_empty());
}

#[gpui::test]
fn privileged_destinations_remain_off_limits_with_full_access(cx: &mut TestAppContext) {
    let (a, b) = allowed_session(cx);
    for url in [
        "chrome://settings/passwords",
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html",
        "browser-test://settings/",
        "file:///synthetic/example.txt",
        "  BrOwSeR-TeSt://permissions/private  ",
        "about:blank",
        "mailto:fixture@example.test",
        "javascript:void(0)",
        "data:text/plain,private",
        "other-app:private",
        "view-source:https://example.test",
        "chrome:\n//settings/",
        "other-app:\\settings",
    ] {
        for name in ["open_tab", "navigate"] {
            let args = json!({"tab":20, "url":url});
            let result = call(&a, "claude-code", name, args, cx).try_recv().unwrap();
            assert!(result.error, "{name} {url}");
            assert_eq!(result.kind, Some(tools::Kind::NotWebPage), "{name} {url}");
        }
    }
    assert!(b.made.borrow().is_empty() && b.navigated.borrow().is_empty());
    assert!(b.pages.borrow().is_empty());
}

#[test]
fn web_addresses_ports_and_search_operators_still_use_the_page_resolver() {
    for text in [
        "https://example.test/guide?q=file:demo",
        "HTTP://example.test",
        "localhost:8080/guide",
        "work.example.test:443?part=2",
        "127.0.0.1:8080",
        "[::1]:8080/",
        "paper kite",
        "a history of about:blank",
        "site:example.test paper kite",
        "filetype:pdf field notes",
    ] {
        assert!(!non_web_address(text), "{text}");
    }
}
