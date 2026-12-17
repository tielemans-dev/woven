use gpui::App;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Agents, TabInfo, is_web, sensitive, site, tools};
use crate::broom;

pub(super) const STALE: &str = "Not done: that tab closed or navigated to another page since you looked. Call your_tabs again.";
pub(super) const NONE: &str = "The user has no open tabs you can see.";

impl Agents {
    fn your_tabs_now(&self, agent: &str, cx: &App) -> Vec<TabInfo> {
        let Some(task) = self.task(agent) else {
            return Vec::new();
        };
        let profile = self.browser.space_profile(task.space);
        (self.browser.user_spaces(&profile).into_iter())
            .flat_map(|space| self.browser.space_tabs(space, cx))
            .filter(|tab| {
                self.listable(&profile, &tab.url) && !self.said_never(agent, &site(&tab.url))
            })
            .take(broom::MOST)
            .collect()
    }

    pub(super) fn listable(&self, profile: &str, url: &str) -> bool {
        let host = site(url);
        is_web(url)
            && !host.is_empty()
            && !sensitive::identity(&host)
            && !self.is_sensitive(profile, &host)
            && self.fence_in(profile, &host).is_none()
    }

    pub(super) fn look_at_your_tabs(&mut self, agent: &str, cx: &App) -> (String, usize) {
        let tabs = self.your_tabs_now(agent, cx);
        let rows: Vec<Value> = (tabs.iter().enumerate())
            .map(|(at, tab)| {
                json!({ "n": at + 1, "title": broom::cut(&tab.title), "site": site(&tab.url) })
            })
            .collect();
        if let Some(task) = self.task_mut(agent) {
            task.seen_tabs = tabs
                .iter()
                .map(|tab| (tab.id, Sha256::digest(tab.url.as_bytes()).into()))
                .collect();
        }
        let listed = match rows.is_empty() {
            true => NONE.to_string(),
            false => json!({ "tabs": rows }).to_string(),
        };
        (listed, rows.len())
    }

    pub(super) fn mark_copy(&mut self, agent: &str, call: u64) {
        let Some(task) = self.task_mut(agent) else {
            return;
        };
        let opens = |step: &super::task::Traced| step.call == call && step.did.tool == "open_tab";
        if let Some(at) = task.trace.iter().rposition(opens) {
            task.trace[at].did.target = tools::FROM_YOUR_TABS.into();
        }
    }

    pub(super) fn is_copy(&self, agent: &str, call: u64) -> bool {
        self.task(agent).is_some_and(|task| {
            (task.trace.iter()).any(|step| {
                step.call == call
                    && step.did.tool == "open_tab"
                    && step.did.target == tools::FROM_YOUR_TABS
            })
        })
    }

    pub(super) fn copy_target(
        &self,
        agent: &str,
        arguments: &Value,
        cx: &App,
    ) -> Option<(u64, u64, String)> {
        if !self.your_tabs() {
            return None;
        }
        let n = arguments.get("n")?.as_u64()?;
        let at = usize::try_from(n).ok()?.checked_sub(1)?;
        let (tab, address) = *self.task(agent)?.seen_tabs.get(at)?;
        let now = self
            .your_tabs_now(agent, cx)
            .into_iter()
            .find(|seen| seen.id == tab)?;
        let space = self.browser.space_of(tab, cx);
        let fresh: [u8; 32] = Sha256::digest(now.url.as_bytes()).into();
        (space != 0
            && !self.browser.private_space(space)
            && address == fresh
            && !self.browser.posted(tab, cx))
        .then(|| (tab, space, now.url.to_string()))
    }
}
