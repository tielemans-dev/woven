use super::*;
use crate::agents::tier::{Tier, Why};

fn goes(agents: &Entity<Agents>, browser: &Made, tab: u64, url: &str, cx: &mut TestAppContext) {
    let url: &'static str = Box::leak(url.to_string().into_boxed_str());
    for each in (browser.tabs.borrow_mut().iter_mut()).filter(|each| each.0 == tab) {
        each.3 = url;
    }
    agents.update(cx, |agents, cx| agents.sensitive_at(tab, url, cx));
}

fn marked(agents: &Entity<Agents>, cx: &mut TestAppContext) -> Vec<String> {
    agents.read_with(cx, |agents, _| agents.sensitive_sites("Default"))
}

fn open(agents: &Entity<Agents>, url: &str, cx: &mut TestAppContext) -> mpsc::Receiver<ToolResult> {
    call(agents, "claude-code", "open_tab", json!({ "url": url }), cx)
}

#[gpui::test]
fn a_site_signed_in_to_with_a_bank_id_is_sensitive_from_then_on(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    goes(&agents, &browser, 10, "https://www.faster.example/", cx);
    assert!(marked(&agents, cx).is_empty());
    goes(
        &agents,
        &browser,
        10,
        "https://nemlog-in.mitid.dk/login",
        cx,
    );
    goes(
        &agents,
        &browser,
        10,
        "https://netbank.faster.example/overview",
        cx,
    );
    goes(&agents, &browser, 10, "https://news.example/", cx);
    assert_eq!(marked(&agents, cx), ["netbank.faster.example"]);
    refused(
        &agents,
        &browser,
        open(&agents, "netbank.faster.example", cx),
        "open netbank.faster.example",
        Why::Sensitive,
        "netbank.faster.example",
        cx,
    );
    give(&agents, Tier::Full, cx);
    let _answer = open(&agents, "netbank.faster.example", cx);
    assert!(
        browser
            .tabs
            .borrow()
            .iter()
            .any(|tab| tab.3.contains("faster") && tab.0 != 10),
        "it didn't open at Full access"
    );
}

#[gpui::test]
fn a_sign_in_window_marks_the_site_that_opened_it(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    goes(&agents, &browser, 10, "https://skat.example/", cx);
    (browser.tabs.borrow_mut()).push((31, 1, "MitID", "about:blank"));
    agents.update(cx, |agents, cx| agents.tab_opened(31, 10, cx));
    goes(&agents, &browser, 31, "https://www.mitid.dk/", cx);
    assert_eq!(marked(&agents, cx), ["skat.example"]);
}

#[gpui::test]
fn an_agent_cant_sign_in_with_a_bank_id_below_full_access(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    refused(
        &agents,
        &browser,
        open(&agents, "www.mitid.dk", cx),
        "open mitid.dk",
        Why::SignInSensitive,
        "mitid.dk",
        cx,
    );
    assert!(marked(&agents, cx).is_empty());
}

#[gpui::test]
fn the_users_mark_and_its_remove(cx: &mut TestAppContext) {
    let (agents, browser, _) = connected(cx);
    agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "clinic.example", true, cx)
    });
    assert_eq!(marked(&agents, cx), ["clinic.example"]);
    refused(
        &agents,
        &browser,
        open(&agents, "www.clinic.example", cx),
        "open clinic.example",
        Why::Sensitive,
        "clinic.example",
        cx,
    );
    agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "clinic.example", false, cx)
    });
    assert!(marked(&agents, cx).is_empty());
    goes(&agents, &browser, 10, "https://account.gov.uk/sign-in", cx);
    goes(&agents, &browser, 10, "https://clinic.example/records", cx);
    assert!(
        marked(&agents, cx).is_empty(),
        "the next sign-in marked a site the user took off"
    );
    assert!(
        agents
            .read_with(cx, |agents, _| agents.sensitive_sites("Profile 2"))
            .is_empty()
    );
    assert!(browser.reads.borrow().is_empty());
    assert!(browser.requests.borrow().is_empty());
    assert!(browser.saved_reads.borrow().is_empty());
}

#[gpui::test]
fn diagnostics_uploads_reads_and_history_obey_never_and_sensitive_sites(cx: &mut TestAppContext) {
    for (tool, args) in [
        ("page_log", json!({"tab":20})),
        ("read_page", json!({"tab":20})),
        ("snapshot", json!({"tab":20})),
        ("upload", json!({"tab":20,"ref":"e1"})),
        ("navigate", json!({"tab":20,"url":"back"})),
        ("navigate", json!({"tab":20,"url":"forward"})),
        (
            "request",
            json!({"tab":20,"requests":[{"method":"GET","path":"/"}]}),
        ),
    ] {
        for never in [false, true] {
            let (a, b, _) = connected(cx);
            if never {
                a.update(cx, |v, cx| {
                    v.set_starts_at(Client::ClaudeCode, Tier::Full, cx)
                });
            }
            a.update(cx, |v, cx| {
                if !never {
                    v.mark_sensitive("Default", "example.com", true, cx);
                }
                v.grants
                    .entry("claude-code".into())
                    .or_default()
                    .insert("example.com".into(), !never);
            });
            let result = call(&a, "claude-code", tool, args.clone(), cx)
                .try_recv()
                .unwrap();
            assert!(result.error, "{tool}, never={never}");
            assert!(
                b.pages.borrow().is_empty()
                    && b.requests.borrow().is_empty()
                    && b.reads.borrow().is_empty(),
                "{tool}"
            );
        }
    }
}
