use super::*;
use browser::{
    agents,
    shell::{BarTab, Visited},
};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const SEARCH: u64 = 1 << 63;
fn id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed) | SEARCH
}

#[derive(Clone)]
enum Target {
    Tab(u64),
    Task(String),
    Web(String),
}
struct Hit {
    key: u64,
    target: Target,
    title: String,
    detail: String,
    words: String,
}
impl Hit {
    fn new(target: Target, title: String, detail: String, other: &str) -> Self {
        let words = format!("{title} {detail} {other}").to_lowercase();
        Self {
            key: id(),
            target,
            title,
            detail,
            words,
        }
    }
    fn row(&self) -> Suggestion {
        let command = match self.target {
            Target::Tab(tab) => FieldCommand::SwitchTab(tab),
            _ => FieldCommand::OpenMatch(self.key),
        };
        Suggestion {
            title: self.title.as_str().into(),
            url: self.detail.as_str().into(),
            command: Some(command),
        }
    }
}

#[derive(Default)]
pub(super) struct Index {
    space: u64,
    profile: u64,
    hits: Vec<Hit>,
    history: Vec<Hit>,
    open: HashSet<String>,
    request: Option<u64>,
    delay: Option<gpui::Task<()>>,
}
fn host(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.host_str().map(String::from)
}

impl Index {
    pub fn new(window: u64, space: u64, tabs: Vec<BarTab>, private: bool, cx: &App) -> Self {
        let Some((shell, ..)) = super::super::live(window) else {
            return Self::default();
        };
        let shell = shell.read(cx);
        if shell.space() != space || shell.private() != private {
            return Self::default();
        }
        let labels = shell.search_labels();
        let mut data = Self {
            space,
            ..Default::default()
        };
        for tab in tabs {
            let Some(label) = labels.get(&tab.tab) else {
                continue;
            };
            let detail = match host(&tab.url) {
                Some(h) => format!("{label} · {h}"),
                None => label.clone(),
            };
            data.open.insert(tab.url.to_string());
            data.hits.push(Hit::new(
                Target::Tab(tab.tab),
                tab.title.to_string(),
                detail,
                &tab.url,
            ));
        }
        if private || space == 0 || !bc_safe::space_agent(space).is_empty() {
            return data;
        }
        data.profile = bc_safe::space_profile(space);
        let Some(a) = agents::global(cx) else {
            return data;
        };
        let agents = a.read(cx);
        let entries = agents.library(space).unwrap_or_default();
        for task in agents.tasks().rev().filter(|task| {
            !task.dismissed
                && !task.deleted
                && task.session.is_none()
                && agents.task_in_profile(&task.agent, space)
        }) {
            let shown = task.shown_title();
            let title = if shown.is_empty() {
                if task.asked.is_empty() {
                    task.name.to_string()
                } else {
                    task.asked.chars().take(128).collect()
                }
            } else {
                shown.to_string()
            };
            let project = task
                .labels
                .project
                .as_ref()
                .and_then(|id| entries.iter().find(|e| e.id == *id))
                .map(|e| e.current.name.as_str());
            let detail = format!("Task · {}", project.unwrap_or(task.name.as_ref()));
            data.hits.push(Hit::new(
                Target::Task(task.agent.clone()),
                title,
                detail,
                &task.asked[..task.asked.floor_char_boundary(2048.min(task.asked.len()))],
            ));
        }
        data
    }

    pub fn rows(&self, typed: &str) -> Vec<Suggestion> {
        let query = typed.trim().to_lowercase();
        let mut rows: Vec<_> = self
            .hits
            .iter()
            .filter(|h| query.split_whitespace().all(|word| h.words.contains(word)))
            .take(SUGGESTIONS)
            .map(Hit::row)
            .collect();
        if !query.is_empty() {
            rows.extend(
                self.history
                    .iter()
                    .take(SUGGESTIONS - rows.len())
                    .map(Hit::row),
            );
        }
        rows
    }

    pub fn find(&mut self, typed: &str, cx: &mut Context<Modal>) -> Vec<Suggestion> {
        self.request = None;
        self.delay = None;
        self.history.clear();
        let rows = self.rows(typed);
        let typed = typed.trim();
        if self.profile != 0 && !typed.is_empty() && typed.len() <= 1024 && rows.len() < SUGGESTIONS
        {
            let request = id();
            let profile = self.profile;
            let query = typed.to_string();
            self.request = Some(request);
            self.delay = Some(cx.spawn(async move |owner, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                _ = owner.update(cx, |me, _| {
                    if !me.private
                        && me.search.request == Some(request)
                        && me.search.profile == profile
                        && bc_safe::space_profile(me.space) == profile
                    {
                        _ = bc_safe::profile_list_history(profile, request, 0, &query, 24);
                    }
                });
            }));
        }
        rows
    }
    pub fn get(&self, key: u64) -> Option<ResultItem> {
        let hit = self
            .hits
            .iter()
            .chain(&self.history)
            .find(|h| h.key == key)?;
        Some(ResultItem {
            space: self.space,
            profile: self.profile,
            target: hit.target.clone(),
        })
    }
}

pub(super) struct ResultItem {
    space: u64,
    profile: u64,
    target: Target,
}
impl ResultItem {
    pub fn open(self, window: u64, cx: &mut App) {
        let Some((shell, ..)) = super::super::live(window) else {
            return;
        };
        if self.profile == 0
            || shell.read(cx).private()
            || shell.read(cx).space() != self.space
            || bc_safe::space_profile(self.space) != self.profile
        {
            return;
        }
        match self.target {
            Target::Task(task) => {
                if !shell.update(cx, |me, cx| me.resume_thread(&task, cx)) {
                    let allowed = agents::global(cx).is_some_and(|a| {
                        let a = a.read(cx);
                        a.task_in_profile(&task, self.space)
                            && a.task(&task)
                                .is_some_and(|t| !t.dismissed && !t.deleted && !t.private())
                    });
                    if allowed {
                        super::super::task_activity(window, &task, cx);
                    }
                }
            }
            Target::Web(url) if host(&url).is_some() => crate::open_tab(window, &url),
            _ => {}
        }
    }
}

pub(crate) fn search_history(profile: u64, request: u64, pages: &[Visited], cx: &mut App) -> bool {
    if request & SEARCH == 0 {
        return false;
    }
    if let Some(modal) = modal_entity() {
        modal.update(cx, |me, cx| {
            if me.private
                || me.search.profile != profile
                || me.search.request != Some(request)
                || bc_safe::space_profile(me.space) != profile
                || !matches!(
                    me.shown,
                    Some(Shown::Field {
                        placement: Placement::Tabs,
                        ..
                    })
                )
            {
                return;
            }
            me.search.request = None;
            let mut seen = HashSet::new();
            for page in pages {
                if me.search.open.contains(page.url.as_ref()) || !seen.insert(page.url.clone()) {
                    continue;
                }
                let Some(host) = host(&page.url) else {
                    continue;
                };
                let title = if page.title.is_empty() {
                    host.clone()
                } else {
                    page.title.to_string()
                };
                me.search.history.push(Hit::new(
                    Target::Web(page.url.to_string()),
                    title,
                    format!("History · {host}"),
                    "",
                ));
            }
            refresh(me, cx);
        });
    }
    true
}

pub(crate) fn forget_search_history(profile: u64, cx: &mut App) {
    if let Some(modal) = modal_entity() {
        modal.update(cx, |me, cx| {
            if me.search.profile == 0 || me.search.profile != profile {
                return;
            }
            me.search.request = None;
            me.search.delay = None;
            me.search.history.clear();
            refresh(me, cx);
        });
    }
}
fn refresh(me: &mut Modal, cx: &mut Context<Modal>) {
    let rows = me.search.rows(&me.typed);
    me.suggested = rows.len().max(1);
    me.field
        .update(cx, |field, cx| field.supplement_matches(rows, cx));
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_routes_titles_by_identity_and_keeps_history_addresses_private() {
        for value in [
            "file:///tmp/page",
            "chrome://passwords/",
            "https://user:pass@company.com/path",
        ] {
            assert!(host(value).is_none());
        }
        assert_eq!(
            host("https://www.test/news?a=private").as_deref(),
            Some("www.test")
        );
        let mut index = Index::default();
        for id in [5, 7] {
            index.hits.push(Hit::new(
                Target::Tab(id),
                "Story".into(),
                format!("Tab · Space {id}"),
                "",
            ));
        }
        index.hits.push(Hit::new(
            Target::Task("t".into()),
            "Story".into(),
            "Task · Agency".into(),
            "",
        ));
        assert_eq!(index.rows("story").len(), 3);
        assert!(matches!(
            index.rows("story 7")[0].command,
            Some(FieldCommand::SwitchTab(7))
        ));
        assert!(matches!(
            index.rows("AGENCY story")[0].command,
            Some(FieldCommand::OpenMatch(_))
        ));
    }
}
