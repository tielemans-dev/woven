use std::time::SystemTime;

use gpui::{Context, SharedString};

use super::{Activity, Agents, LOG_LENGTH};

pub const AGENT: &str = "scripting";

pub const READ: &str = "read";
pub const SHOW_SPACE: &str = "show_space";
pub const SHOW_TAB: &str = "show_tab";
pub const NEW_WINDOW: &str = "new_window";
pub const NEW_TAB: &str = "new_tab";

pub const OFF: &str = "scripts are off";

pub fn page_allowed(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

pub fn title(entry: &Activity) -> String {
    let site = entry.site.as_ref();
    match entry.action.as_ref() {
        SHOW_SPACE => format!("Showed the Space {site}"),
        SHOW_TAB => format!("Showed the tab {site}"),
        NEW_WINDOW => "Opened a new window".into(),
        NEW_TAB if site.is_empty() => "Opened a page in a new tab".into(),
        NEW_TAB => format!("Opened {site} in a new tab"),
        _ => "Read the windows, Spaces and tabs".into(),
    }
}

pub fn detail(entry: &Activity) -> String {
    match entry.refused.is_empty() {
        true => entry.by.to_string(),
        false => format!("Refused: {} · {}", entry.refused, entry.by),
    }
}

impl Agents {
    pub fn scripts_on(&self) -> bool {
        self.scripts
    }

    pub fn set_scripts_on(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.scripts {
            return;
        }
        self.scripts = on;
        self.save();
        cx.notify();
    }

    pub fn script(
        &mut self,
        event: u64,
        by: &str,
        action: &str,
        site: &str,
        refused: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let refused = match self.scripts {
            false => OFF,
            true => refused,
        };
        let entry = Activity {
            notes: SharedString::default(),
            at: SystemTime::now(),
            agent: AGENT.into(),
            connection: 0,
            action: SharedString::from(action.to_string()),
            site: SharedString::from(site.to_string()),
            target: SharedString::default(),
            refused: SharedString::from(refused.to_string()),
            steps: Vec::new(),
            by: SharedString::from(by.to_string()),
            id: super::entry_id(),
            url: SharedString::default(),
            sent: Vec::new(),
            said: SharedString::default(),
            tier: SharedString::default(),
            strand: SharedString::default(),
            opened_in: None,
            command_profile: None,
            call: 0,
            failed: None,
        };
        let same = event != 0 && self.script_event == event;
        match self.log.iter().rposition(|each| each.agent == AGENT) {
            Some(_) if same && action == READ => return refused.is_empty(),
            Some(at) if same => self.log[at] = entry,
            _ => {
                if self.log.len() >= LOG_LENGTH {
                    self.log.remove(0);
                }
                self.log.push(entry);
            }
        }
        self.script_event = event;
        let why = match refused.is_empty() {
            true => String::new(),
            false => format!(" refused: {refused}"),
        };
        log!("browser: script {action} {site} by {by}{why}");
        cx.notify();
        refused.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_opens_only_web_pages() {
        assert!(page_allowed("https://example.com/"));
        assert!(page_allowed("HTTP://example.com"));
        for url in [
            "javascript:alert(document.cookie)",
            "file:///etc/passwd",
            "chrome://settings",
            "data:text/html,hi",
            "about:blank",
            "example.com",
        ] {
            assert!(!page_allowed(url), "{url} was allowed");
        }
    }
}
