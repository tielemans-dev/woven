use super::*;
use crate::agents::fence;

fn at_the_shop(cx: &mut TestAppContext) -> (Entity<Agents>, Rc<Made>) {
    let (agents, browser, _) = connected(cx);
    let answer = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
    assert!(!page_done(&agents, &browser, answer, shop_tree(), cx).error);
    (agents, browser)
}

fn button(node: i64, name: &str) -> Value {
    json!({ "element": node as f64, "role": "button", "name": name, "password": false, "extension": false })
}

fn nothing() -> Value {
    json!({ "element": 0.0, "role": "", "name": "", "password": false, "extension": false })
}

fn last_page(browser: &Made) -> (u64, u64, PageAction, i64, String) {
    browser.pages.borrow().last().unwrap().clone()
}

fn hit(agents: &Entity<Agents>, browser: &Made, at: &[Value], cx: &mut TestAppContext) {
    let (tab, request, action, element, _) = last_page(browser);
    assert_eq!((tab, action, element), (20, PageAction::Hit, 0));
    let text = json!({ "at": at }).to_string();
    agents.update(cx, |agents, cx| agents.page_done(request, text, None, cx));
}

fn click_at(agents: &Entity<Agents>, cx: &mut TestAppContext) -> mpsc::Receiver<ToolResult> {
    let point = json!({ "tab": 20, "x": 120, "y": 340 });
    call(agents, "claude-code", "click_at", point, cx)
}

#[gpui::test]
fn a_click_at_a_point_is_hit_tested_then_checked_and_clicked_on_the_element_found(
    cx: &mut TestAppContext,
) {
    let (agents, browser) = at_the_shop(cx);
    let answer = click_at(&agents, cx);
    assert_eq!(last_page(&browser).4, "120 340", "the hit test's point");
    assert!(
        answer.try_recv().is_err(),
        "it answered before the hit test"
    );

    hit(&agents, &browser, &[button(31, "Coupon")], cx);
    let (tab, _, action, element, text) = last_page(&browser);
    assert_eq!(
        (tab, action, element, text.as_str()),
        (20, PageAction::ClickAt, 31, "120 340"),
        "it clicked at the point, checked on the element there"
    );
    let done = page_done(&agents, &browser, answer, shop_tree(), cx);
    assert!(!done.error, "{}", done.text);
    assert!(done.text.contains("“Coupon”"), "{}", done.text);
    assert!(
        log(&agents, "claude-code", cx).contains(&(
            "click".into(),
            "example.com".into(),
            String::new()
        )),
        "the click has no activity-log entry"
    );
}

#[gpui::test]
fn a_point_with_nothing_named_counts_as_an_act_and_is_refused_at_look_only(
    cx: &mut TestAppContext,
) {
    let (agents, browser) = at_the_shop(cx);
    give(&agents, Tier::Look, cx);
    let answer = click_at(&agents, cx);
    let pages = browser.pages.borrow().len();
    hit(&agents, &browser, &[nothing()], cx);
    refused(
        &agents,
        &browser,
        answer,
        "click at 120, 340 on example.com",
        Why::Act,
        "click at 120, 340",
        cx,
    );
    assert_eq!(
        browser.pages.borrow().len(),
        pages,
        "it clicked at Look only"
    );
    assert!(
        log(&agents, "claude-code", cx).contains(&(
            "click".into(),
            "example.com".into(),
            "Changing a page isn't part of Look only.".into()
        )),
        "the refusal has no activity-log entry"
    );
}

#[gpui::test]
fn a_point_with_nothing_named_goes_on_an_ordinary_page(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    let read = call(&agents, "claude-code", "snapshot", json!({"tab":20}), cx);
    let page = shop_tree_named("Open map").replace("\"password\":true", "\"password\":false");
    assert!(!page_done(&agents, &browser, read, page, cx).error);
    let answer = click_at(&agents, cx);
    hit(&agents, &browser, &[nothing()], cx);
    let (_, _, action, element, text) = last_page(&browser);
    assert_eq!(
        (action, element, text.as_str()),
        (PageAction::ClickAt, 0, "120 340")
    );
    let done = page_done(&agents, &browser, answer, shop_tree(), cx);
    assert!(
        done.text.contains("where nothing on the page is named"),
        "{}",
        done.text
    );
}

#[gpui::test]
fn a_payment_word_on_the_element_found_stops_the_click_as_on_its_ref(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let pages = |browser: &Made| browser.pages.borrow().len();
    let answer = click_at(&agents, cx);
    let asked = pages(&browser);
    hit(&agents, &browser, &[button(51, "Place order")], cx);
    refused(
        &agents,
        &browser,
        answer,
        "click “Place order” on example.com",
        Why::Order,
        "click “Place order”",
        cx,
    );
    assert_eq!(pages(&browser), asked, "it clicked");

    let answer = click_at(&agents, cx);
    let asked = pages(&browser);
    hit(&agents, &browser, &[button(99, "Pay now")], cx);
    refused(
        &agents,
        &browser,
        answer,
        "click “Pay now” on example.com",
        Why::Order,
        "click “Pay now”",
        cx,
    );
    assert_eq!(pages(&browser), asked, "it clicked");
}

#[gpui::test]
fn a_sensitive_site_stops_an_act_at_a_point_with_nothing_named(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "example.com", true, cx)
    });
    let answer = click_at(&agents, cx);
    let pages = browser.pages.borrow().len();
    hit(&agents, &browser, &[nothing()], cx);
    let refused = answer.try_recv().expect("it wasn't refused at once");
    assert!(refused.error, "{}", refused.text);
    assert_eq!(
        browser.pages.borrow().len(),
        pages,
        "it clicked on a sensitive site"
    );
    let stop = stops(&agents, cx).pop().expect("no refusal shows");
    assert_eq!(stop.why, Why::Sensitive);
}

#[gpui::test]
fn an_off_limits_site_refuses_an_act_at_a_point_before_the_hit_test(cx: &mut TestAppContext) {
    let (agents, browser) = super::fenced::fenced(cx);
    super::fenced::arrives(&agents, &browser, 20, "https://www.mybank.example/", cx);
    let site = "mybank.example";
    for (tool, arguments) in [
        ("click_at", json!({ "tab": 20, "x": 1, "y": 2 })),
        (
            "type_at",
            json!({ "tab": 20, "x": 1, "y": 2, "text": "hi" }),
        ),
        (
            "drag",
            json!({ "tab": 20, "from_x": 1, "from_y": 2, "to_x": 3, "to_y": 4 }),
        ),
    ] {
        let pages = browser.pages.borrow().len();
        let answer = call(&agents, "claude-code", tool, arguments, cx);
        refused(
            &agents,
            &browser,
            answer,
            &fence::arrival(site),
            Why::Fenced,
            site,
            cx,
        );
        assert_eq!(browser.pages.borrow().len(), pages, "{tool} asked the core");
    }
}

#[gpui::test]
fn typing_at_a_password_field_is_refused_as_typing_by_its_ref(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let typed = |cx: &mut TestAppContext| {
        let arguments = json!({ "tab": 20, "x": 50, "y": 60, "text": "hunter2" });
        call(&agents, "claude-code", "type_at", arguments, cx)
    };
    let answer = typed(cx);
    let pages = browser.pages.borrow().len();
    hit(
        &agents,
        &browser,
        &[json!({ "element": 41.0, "role": "textbox", "name": "Password" })],
        cx,
    );
    let told = answer.recv().unwrap();
    assert_eq!(told.kind, Some(tools::Kind::Password), "{}", told.text);
    assert_eq!(
        browser.pages.borrow().len(),
        pages,
        "it typed into a password field"
    );

    let answer = typed(cx);
    let pages = browser.pages.borrow().len();
    let field = json!({ "element": 77.0, "role": "textbox", "name": "PIN", "password": true });
    hit(&agents, &browser, &[field], cx);
    assert_eq!(answer.recv().unwrap().kind, Some(tools::Kind::Password));
    assert_eq!(browser.pages.borrow().len(), pages);
}

#[gpui::test]
fn typing_at_a_field_sends_the_point_and_the_text(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let arguments = json!({ "tab": 20, "x": 50, "y": 60, "text": "SPRING" });
    let answer = call(&agents, "claude-code", "type_at", arguments, cx);
    hit(
        &agents,
        &browser,
        &[json!({ "element": 31.0, "role": "textbox", "name": "Coupon" })],
        cx,
    );
    let (_, _, action, element, text) = last_page(&browser);
    assert_eq!(
        (action, element, text.as_str()),
        (PageAction::TypeAt, 31, "50 60\nSPRING")
    );
    assert!(!page_done(&agents, &browser, answer, shop_tree(), cx).error);
}

#[gpui::test]
fn a_drag_is_checked_on_what_is_at_both_ends(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let drag = |cx: &mut TestAppContext| {
        let ends = json!({ "tab": 20, "from_x": 10, "from_y": 20, "to_x": 300, "to_y": 400 });
        call(&agents, "claude-code", "drag", ends, cx)
    };
    let answer = drag(cx);
    assert_eq!(last_page(&browser).4, "10 20 300 400");
    hit(
        &agents,
        &browser,
        &[button(31, "Coupon"), button(90, "Basket")],
        cx,
    );
    let (_, _, action, element, text) = last_page(&browser);
    assert_eq!(
        (action, element, text.as_str()),
        (PageAction::Drag, 31, "10 20 300 400 90")
    );
    let done = page_done(&agents, &browser, answer, shop_tree(), cx);
    assert!(
        done.text.contains("Dragged “Coupon” to “Basket”."),
        "{}",
        done.text
    );

    let answer = drag(cx);
    let pages = browser.pages.borrow().len();
    hit(
        &agents,
        &browser,
        &[nothing(), button(51, "Place order")],
        cx,
    );
    let told = answer.try_recv().expect("it wasn't refused at once");
    assert!(told.error, "{}", told.text);
    assert_eq!(
        browser.pages.borrow().len(),
        pages,
        "it dropped on “Place order”"
    );
    assert_eq!(
        stops(&agents, cx).pop().map(|stop| stop.why),
        Some(Why::Order)
    );
}

#[gpui::test]
fn a_point_that_isnt_a_pixel_is_refused_before_the_core_is_asked(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let pages = browser.pages.borrow().len();
    for arguments in [
        json!({ "tab": 20, "x": -1, "y": 3 }),
        json!({ "tab": 20, "x": "left", "y": 3 }),
        json!({ "tab": 20, "y": 3 }),
    ] {
        let told = call(&agents, "claude-code", "click_at", arguments, cx)
            .recv()
            .unwrap();
        assert!(told.error);
        assert!(told.text.contains("click_at needs x"), "{}", told.text);
    }
    let told = call(
        &agents,
        "claude-code",
        "type_at",
        json!({ "tab": 20, "x": 1, "y": 3 }),
        cx,
    );
    assert!(told.recv().unwrap().error, "type_at without text went");
    assert_eq!(browser.pages.borrow().len(), pages);
}

#[gpui::test]
fn a_hit_test_the_core_refuses_is_answered_and_logged(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let answer = click_at(&agents, cx);
    let why = "That point is outside the page, whose screenshot is 800 × 600 pixels.";
    let told = page_failed(&agents, &browser, answer, Failure::Other, why, cx);
    assert!(told.error);
    assert_eq!(told.text, why);
    assert!(log(&agents, "claude-code", cx).contains(&(
        "click".into(),
        "example.com".into(),
        why.into()
    )));
}

#[gpui::test]
fn the_step_names_the_element_the_hit_test_found(cx: &mut TestAppContext) {
    let (agents, browser) = at_the_shop(cx);
    let (reply, answer) = mpsc::channel();
    let clicked = Call {
        id: 7,
        agent: "claude-code".into(),
        connection: 1,
        tool: "click_at".into(),
        arguments: json!({ "tab": 20, "x": 120, "y": 340 }),
        reply,
        at: std::time::Instant::now(),
    };
    agents.update(cx, |agents, cx| agents.handle(Event::Call(clicked), cx));
    let key = session_key(&agents, "claude-code", cx);
    let target = |cx: &mut TestAppContext| {
        agents.read_with(cx, |agents, _| {
            let trace = &agents.task(&key).unwrap().trace;
            let step = trace.iter().rfind(|step| step.call == 7).expect("its step");
            (step.did.tool.clone(), step.did.target.clone())
        })
    };
    assert_eq!(
        target(cx),
        ("click_at".into(), "the page at 120, 340".into())
    );
    hit(&agents, &browser, &[button(31, "Coupon")], cx);
    assert_eq!(target(cx), ("click_at".into(), "“Coupon”".into()));
    assert!(!page_done(&agents, &browser, answer, shop_tree(), cx).error);
}

#[gpui::test]
fn a_point_must_remain_on_the_original_page_and_identify_protected_controls(
    cx: &mut TestAppContext,
) {
    for case in [
        "navigation",
        "private edit",
        "fence",
        "ambiguous",
        "same node",
    ] {
        let (a, b) = at_the_shop(cx);
        give(&a, Tier::Full, cx);
        let answer = click_at(&a, cx);
        let hits = b.pages.borrow().len();
        a.update(cx, |v, cx| match case {
            "navigation" => v.tab_at(20, "https://www.example.com/", cx),
            "private edit" => {
                v.page_in_field(20, true, cx);
                v.page_in_field(20, false, cx);
            }
            "fence" => {
                v.fence("Default", "example.com", cx).unwrap();
                v.unfence("Default", "example.com", cx);
            }
            _ => {}
        });
        let result = match case {
            "ambiguous" => nothing(),
            "same node" => button(31, "Make admin"),
            _ => button(31, "Coupon"),
        };
        hit(&a, &b, &[result], cx);
        if case == "same node" {
            review(&a, "Review on page", false, cx);
        }
        assert!(answer.try_recv().unwrap().error, "{case}");
        assert_eq!(hits, b.pages.borrow().len(), "{case}");
    }
}
