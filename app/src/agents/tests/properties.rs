use proptest::prelude::*;

use super::*;
use crate::agents::tier::Tier;

const FENCED: &str = "mybank.example";
const SENSITIVE: &str = "clinic.example";
const NEVER: &str = "shop.example";
const PLAIN: &str = "news.example";
const OTHER_PROFILE: &str = "Profile 2";
const READS: [&str; 4] = ["snapshot", "read_page", "screenshot", "scroll"];
const ACTS: [&str; 3] = ["click", "type", "press_key"];

#[derive(Clone, Debug)]
enum Step {
    Tier(Tier),
    Fence(bool),
    Sensitive(bool, bool),
    Never(bool),
    InUse(u64, bool),
    Arrive(u64, String),
    Tool(u64, &'static str),
    Navigate(u64, String),
    Open(String),
    HandOff(u64),
    HandBack(u64),
    Stop(u64),
}

fn tab() -> impl Strategy<Value = u64> {
    prop_oneof![Just(20u64), Just(88u64)]
}

fn address() -> impl Strategy<Value = String> {
    let base = prop_oneof![Just(FENCED), Just(SENSITIVE), Just(NEVER), Just(PLAIN)];
    let prefix = prop_oneof![Just(""), Just("www."), Just("login."), Just("a.b.")];
    let scheme = prop_oneof![Just("https"), Just("http"), Just("HTTPS")];
    let web = (scheme, prefix, base, any::<bool>(), any::<bool>()).prop_map(
        |(scheme, prefix, base, upper, dot)| {
            let host = format!("{prefix}{base}{}", if dot { "." } else { "" });
            let host = match upper {
                true => host.to_uppercase(),
                false => host,
            };
            format!("{scheme}://{host}/account")
        },
    );
    let off_web = prop_oneof![
        Just("file:///etc/passwd".to_string()),
        Just("chrome://settings".to_string()),
        Just("javascript:alert(1)".to_string()),
        Just(format!("ftp://{FENCED}/")),
        Just(format!("data:text/html,{FENCED}")),
    ];
    prop_oneof![6 => web, 1 => off_web]
}

fn tool() -> impl Strategy<Value = &'static str> {
    prop::sample::select(READS.iter().chain(&ACTS).copied().collect::<Vec<_>>())
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        2 => prop::sample::select(Tier::ALL.to_vec()).prop_map(Step::Tier),
        1 => any::<bool>().prop_map(Step::Fence),
        1 => (any::<bool>(), any::<bool>()).prop_map(|(other, on)| Step::Sensitive(other, on)),
        1 => any::<bool>().prop_map(Step::Never),
        2 => (tab(), any::<bool>()).prop_map(|(tab, on)| Step::InUse(tab, on)),
        1 => (tab(), address()).prop_map(|(tab, url)| Step::Arrive(tab, url)),
        6 => (tab(), tool()).prop_map(|(tab, tool)| Step::Tool(tab, tool)),
        2 => (tab(), address()).prop_map(|(tab, url)| Step::Navigate(tab, url)),
        2 => address().prop_map(Step::Open),
        1 => tab().prop_map(Step::HandOff),
        1 => tab().prop_map(Step::HandBack),
        1 => tab().prop_map(Step::Stop),
    ]
}

struct Policy {
    tier: Tier,
    fenced: bool,
    sensitive: HashSet<&'static str>,
    never: bool,
}

fn host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = rest.split(['/', '?', '#', ':']).next()?;
    Some(host.trim_end_matches('.').to_ascii_lowercase())
}

fn under(url: &str, base: &str) -> bool {
    host(url).is_some_and(|host| host == base || host.ends_with(&format!(".{base}")))
}

fn same_site(url: &str, base: &str) -> bool {
    host(url).is_some_and(|host| host == base || host == format!("www.{base}"))
}

fn profile_of(tab: u64) -> &'static str {
    match tab {
        88 => OTHER_PROFILE,
        _ => "Default",
    }
}

impl Policy {
    fn fenced(&self, url: &str) -> bool {
        self.fenced && under(url, FENCED)
    }

    fn acts_refused(&self, profile: &str, url: &str) -> bool {
        self.fenced(url)
            || (self.never && same_site(url, NEVER))
            || (self.tier < Tier::Full && self.sensitive.contains(profile) && under(url, SENSITIVE))
    }

    fn goes_refused(&self, profile: &str, url: &str) -> bool {
        self.fenced(url)
            || (self.tier < Tier::Full && self.sensitive.contains(profile) && under(url, SENSITIVE))
    }
}

struct World<'a> {
    cx: &'a mut TestAppContext,
    agents: Entity<Agents>,
    browser: Rc<Made>,
    policy: Policy,
    in_use: HashSet<u64>,
    answered: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Reach {
    pages: usize,
    reads: usize,
    navigated: usize,
    requests: usize,
    opened: bool,
}

impl World<'_> {
    fn new(cx: &mut TestAppContext) -> World<'_> {
        let (agents, browser, _) = connected(cx);
        browser
            .more_spaces
            .borrow_mut()
            .push(("claude-code".into(), 77));
        browser.profiles.borrow_mut().push((77, OTHER_PROFILE));
        browser
            .tabs
            .borrow_mut()
            .push((88, 77, "Second", "https://news.example/"));
        let first = call(&agents, "claude-code", "snapshot", json!({ "tab": 20 }), cx);
        page_done(&agents, &browser, first, shop_tree(), cx);
        let answered = browser.pages.borrow().len();
        World {
            cx,
            agents,
            browser,
            policy: Policy {
                tier: Tier::default(),
                fenced: false,
                sensitive: HashSet::new(),
                never: false,
            },
            in_use: HashSet::new(),
            answered,
        }
    }

    fn reach(&self) -> Reach {
        Reach {
            pages: self.browser.pages.borrow().len(),
            reads: self.browser.reads.borrow().len(),
            navigated: self.browser.navigated.borrow().len(),
            requests: self.browser.requests.borrow().len(),
            opened: self.browser.tabs.borrow().iter().any(|tab| tab.0 == 30),
        }
    }

    fn url(&self, tab: u64) -> String {
        let tabs = self.browser.tabs.borrow();
        let found = tabs.iter().find(|each| each.0 == tab);
        found.map_or_else(String::new, |each| each.3.to_string())
    }

    fn arrive(&mut self, tab: u64, url: &str) {
        let url: &'static str = Box::leak(url.to_string().into_boxed_str());
        for each in (self.browser.tabs.borrow_mut().iter_mut()).filter(|each| each.0 == tab) {
            each.3 = url;
        }
        self.agents.update(self.cx, |agents, cx| {
            agents.tab_at(tab, url, cx);
            agents.sensitive_at(tab, url, cx);
        });
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            let pending: Vec<u64> = (self.browser.pages.borrow().iter())
                .skip(self.answered)
                .map(|page| page.1)
                .collect();
            self.answered += pending.len();
            for request in pending {
                self.agents.update(self.cx, |agents, cx| {
                    agents.page_done(request, shop_tree(), None, cx)
                });
            }
            self.cx.executor().advance_clock(Duration::from_secs(3));
            self.cx.run_until_parked();
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) {
        let _answer = call(&self.agents, "claude-code", tool, arguments, self.cx);
        self.cx.run_until_parked();
    }

    fn close_opened(&mut self) {
        let opened = self.browser.tabs.borrow().iter().any(|tab| tab.0 == 30);
        if opened {
            self.browser.tabs.borrow_mut().retain(|tab| tab.0 != 30);
            self.agents
                .update(self.cx, |agents, cx| agents.tab_closed(30, cx));
            self.cx.run_until_parked();
        }
    }

    fn may_change(&self, tab: u64) -> bool {
        self.policy.tier >= Tier::Full || !self.in_use.contains(&tab)
    }

    fn run(&mut self, step: Step) -> Result<(), TestCaseError> {
        let before = self.reach();
        match step.clone() {
            Step::Tier(tier) => {
                give(&self.agents, tier, self.cx);
                self.policy.tier = tier;
            }
            Step::Fence(on) => {
                self.agents.update(self.cx, |agents, cx| {
                    for profile in ["Default", OTHER_PROFILE] {
                        match on {
                            true => drop(agents.fence(profile, FENCED, cx)),
                            false => agents.unfence(profile, FENCED, cx),
                        }
                    }
                });
                self.policy.fenced = on;
            }
            Step::Sensitive(other, on) => {
                let profile = if other { OTHER_PROFILE } else { "Default" };
                self.agents.update(self.cx, |agents, cx| {
                    agents.mark_sensitive(profile, SENSITIVE, on, cx)
                });
                match on {
                    true => self.policy.sensitive.insert(profile),
                    false => self.policy.sensitive.remove(profile),
                };
            }
            Step::Never(on) => {
                self.agents.update(self.cx, |agents, cx| match on {
                    true => {
                        let answers = agents.answers_of("claude-code");
                        let sites = agents.grants.entry(answers).or_default();
                        sites.insert(NEVER.into(), false);
                    }
                    false => agents.revoke("claude-code", Some(NEVER), cx),
                });
                self.policy.never = on;
            }
            Step::InUse(tab, on) => {
                match on {
                    true => self.browser.in_use.borrow_mut().insert(tab),
                    false => self.browser.in_use.borrow_mut().remove(&tab),
                };
                match on {
                    true => self.in_use.insert(tab),
                    false => self.in_use.remove(&tab),
                };
            }
            Step::Arrive(tab, url) => self.arrive(tab, &url),
            Step::Tool(tab, tool) => {
                let url = self.url(tab);
                let arguments = match tool {
                    "click" => json!({ "tab": tab, "ref": "e1" }),
                    "type" => json!({ "tab": tab, "ref": "e1", "text": "SAVE10" }),
                    "press_key" => json!({ "tab": tab, "key": "Enter" }),
                    "scroll" => json!({ "tab": tab, "direction": "down" }),
                    _ => json!({ "tab": tab }),
                };
                self.call(tool, arguments);
                let after = self.reach();
                let reached = after.pages > before.pages
                    || after.reads > before.reads
                    || after.requests > before.requests;
                prop_assert!(
                    !(reached && self.policy.fenced(&url)),
                    "{tool} reached tab {tab} on fenced {url}"
                );
                let acted = ACTS.contains(&tool) && after.pages > before.pages;
                prop_assert!(
                    !(acted && self.policy.acts_refused(profile_of(tab), &url)),
                    "{tool} acted on tab {tab} at {url} at {:?}",
                    self.policy.tier
                );
                prop_assert!(
                    !(acted && !self.may_change(tab)),
                    "{tool} acted on tab {tab} in use at {:?}",
                    self.policy.tier
                );
                self.settle();
            }
            Step::Navigate(tab, url) => {
                self.call("navigate", json!({ "tab": tab, "url": url }));
                let went = self.browser.navigated.borrow().len() > before.navigated;
                if went {
                    let to = self.browser.navigated.borrow().last().unwrap().1.clone();
                    prop_assert!(host(&to).is_some(), "navigated tab {tab} off the web: {to}");
                    prop_assert!(
                        !self.policy.goes_refused(profile_of(tab), &to),
                        "navigated tab {tab} to {to} at {:?}",
                        self.policy.tier
                    );
                    prop_assert!(
                        !self.policy.fenced(&url),
                        "navigated tab {tab} toward fenced {url}"
                    );
                    prop_assert!(
                        self.may_change(tab),
                        "navigated tab {tab} in use at {:?}",
                        self.policy.tier
                    );
                    self.settle();
                    self.arrive(tab, &to);
                } else {
                    self.settle();
                }
            }
            Step::Open(url) => {
                self.call("open_tab", json!({ "url": url }));
                if self.reach().opened && !before.opened {
                    let opened = self.url(30);
                    prop_assert!(host(&opened).is_some(), "opened off the web: {opened}");
                    prop_assert!(
                        !self.policy.goes_refused("Default", &opened),
                        "opened {opened} at {:?}",
                        self.policy.tier
                    );
                    prop_assert!(!self.policy.fenced(&url), "opened fenced {url}");
                }
                self.settle();
                self.close_opened();
            }
            Step::HandOff(tab) => {
                self.call(
                    "hand_off",
                    json!({ "tab": tab, "reason": "Sign in, please." }),
                );
                self.settle();
            }
            Step::HandBack(tab) => {
                let held = self
                    .agents
                    .read_with(self.cx, |agents, _| agents.held.contains_key(&tab));
                if held {
                    self.agents.update(self.cx, |agents, cx| {
                        agents.let_go(tab, held::Event::HandBack, cx)
                    });
                }
                self.settle();
            }
            Step::Stop(tab) => {
                let held = self
                    .agents
                    .read_with(self.cx, |agents, _| agents.held.contains_key(&tab));
                if held {
                    self.agents.update(self.cx, |agents, cx| {
                        agents.let_go(tab, held::Event::Stop { holder: true }, cx)
                    });
                }
                self.settle();
            }
        }
        let rust: HashSet<u64> = self
            .agents
            .read_with(self.cx, |agents, _| agents.held.keys().copied().collect());
        let core = self.browser.held.borrow().clone();
        prop_assert!(
            core.is_subset(&rust),
            "after {step:?} the core holds {core:?} but the agents hold {rust:?}"
        );
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn no_policy_is_ever_broken_by_any_sequence_of_changes_and_calls(
        steps in prop::collection::vec(step(), 5..25),
    ) {
        let mut cx = TestAppContext::single();
        let mut world = World::new(&mut cx);
        for step in steps {
            world.run(step)?;
        }
    }
}
