use super::{Agents, State};
use crate::agents::{InFlight, strand_parent};
use std::collections::HashSet;

impl InFlight {
    fn holds_tabs(&self) -> HashSet<&str> {
        let mut active = HashSet::new();
        let mut add = |who| {
            active.insert(strand_parent(who).unwrap_or(who));
        };
        for pending in &self.approvals {
            add(&pending.call.agent);
        }
        for each in self.signing.values() {
            add(&each.agent);
        }
        for each in self.reading.values() {
            add(&each.agent);
        }
        for each in self.closing.values().flatten() {
            add(&each.agent);
        }
        for each in self.acting.values() {
            add(&each.agent);
        }
        for each in self.describing.values() {
            add(&each.agent);
        }
        for each in self.pointing.values() {
            add(&each.agent);
        }
        for each in self.sending.values() {
            add(&each.agent);
        }
        for each in self.pdf_reading.values() {
            add(&each.agent);
        }
        for each in self.putting.values() {
            add(&each.act.agent);
        }
        for each in self.downloading.values() {
            add(&each.agent);
        }
        for each in &self.runs {
            add(&each.agent);
        }
        for (_, call) in &self.typing {
            add(&call.agent);
        }
        for each in self.watching.values() {
            add(&each.agent);
        }
        active
    }
}

impl Agents {
    pub fn sync_tab_cleanup(&mut self) {
        if self.tasks.tasks.is_empty() {
            return;
        }
        let mut blocked = self.in_flight.holds_tabs();
        blocked.extend(self.task_previews.values().map(|view| view.agent.as_str()));
        for held in self.held.values() {
            blocked.insert(strand_parent(&held.agent).unwrap_or(&held.agent));
        }
        for (agent, _) in self.own_downloads.values() {
            blocked.insert(strand_parent(agent).unwrap_or(agent));
        }
        for task in &mut self.tasks.tasks {
            if task.private || task.session.is_some() || task.road.is_none() || task.space == 0 {
                continue;
            }
            let working = matches!(task.state, State::Working | State::Asking { .. })
                || task.asking.is_some()
                || task.copying
                || !task.queued.is_empty()
                || task.helpers.has_strands()
                || blocked.contains(task.agent.as_str());
            if task.tab_working != Some(working) {
                task.tab_working = Some(working);
                self.browser.set_working(&task.agent, working);
            }
        }
    }
}
