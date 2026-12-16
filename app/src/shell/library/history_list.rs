use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use chrono::{Local, NaiveDate, TimeZone};
use gpui::{Context, SharedString};
use std::time::Instant;

use super::{Section, Shell};
use crate::agent_history::{self, Past};
use crate::dialog::{Choice, Question, Return, Tone};
use crate::shell::keystroke_label;

const PAGE: usize = 60;

static REQUESTS: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq)]
pub struct Visited {
    pub url: SharedString,
    pub title: SharedString,
    pub visited: f64,
}

pub(super) struct Visit {
    pub(super) page: Visited,
}

struct Asked {
    request: u64,
    older: bool,
    text: String,
}

#[derive(Default)]
pub(super) struct History {
    profile: Option<u64>,
    pub(super) pages: Vec<Visit>,
    listed: HashSet<(SharedString, Option<NaiveDate>)>,
    pub(super) opening: Option<Instant>,
    drawn: bool,
    asked: Option<Asked>,
    text: Option<String>,
    more: bool,
    stale: bool,
    pub(super) any: bool,
    pasts: Option<Vec<Past>>,
}

impl History {
    pub(super) fn new(profile: Option<u64>) -> Self {
        Self {
            profile,
            opening: Some(Instant::now()),
            ..Self::default()
        }
    }

    pub(super) fn found(&self, query: &str) -> bool {
        self.text.as_deref() == Some(query)
    }

    pub(super) fn horizon(&self) -> Option<f64> {
        match self.more && self.text.is_some() {
            true => self.pages.last().map(|visit| visit.page.visited),
            false => None,
        }
    }
}

pub(super) const CLEAR_SPANS: [&str; 4] =
    ["Last hour", "Today", "Today and yesterday", "All history"];

pub(super) fn clear_since(chosen: usize, now: chrono::DateTime<Local>) -> Option<i64> {
    let midnight = |days| {
        let day = now.date_naive().checked_sub_days(chrono::Days::new(days))?;
        day_span(day).map(|(begin, _)| begin)
    };
    match chosen {
        0 => Some((now - chrono::TimeDelta::hours(1)).timestamp_micros()),
        1 => midnight(0),
        2 => midnight(1),
        _ => Some(0),
    }
}

pub(super) fn day(at: f64) -> Option<NaiveDate> {
    Local
        .timestamp_millis_opt(at as i64)
        .single()
        .map(|time| time.date_naive())
}

pub(super) fn day_span(day: NaiveDate) -> Option<(i64, i64)> {
    let start = |day: NaiveDate| {
        (0..3)
            .find_map(|hour| {
                Local
                    .from_local_datetime(&day.and_hms_opt(hour, 0, 0)?)
                    .earliest()
            })
            .map(|time| time.timestamp_micros())
    };
    Some((start(day)?, start(day.succ_opt()?)?))
}

fn visited_by(pasts: &[Past], page: &Visited) -> Option<SharedString> {
    let at = page.visited;
    (pasts.iter())
        .find(|past| {
            let (started, ended) = (past.started as f64 * 1000., (past.ended + 1) as f64 * 1000.);
            started <= at && at < ended && past.pages.iter().any(|(_, url)| *url == *page.url)
        })
        .map(|past| past.agent.clone().into())
}

impl Shell {
    pub(super) fn library_drawn(&mut self, cx: &mut Context<Self>) {
        let Some(library) = &mut self.library else {
            return;
        };
        library.history.drawn = true;
        if self.section == Section::Archive {
            self.filter(true, cx);
        }
    }

    pub(super) fn ask_visited(&mut self, cx: &mut Context<Self>) {
        let profile = self.learning_profile();
        let Some(library) = &mut self.library else {
            return;
        };
        let query = library.search.read(cx).text().trim().to_lowercase();
        let history = &mut library.history;
        if history.profile != profile {
            let drawn = history.drawn;
            *history = History {
                drawn,
                ..History::new(profile)
            };
            history.opening = None;
        }
        let Some(profile) = profile.filter(|_| history.drawn) else {
            return;
        };
        let asking = history.asked.as_ref().filter(|asked| !asked.older);
        let current = match asking {
            Some(asked) => asked.text == query,
            None => history.found(&query) && !history.stale,
        };
        if current {
            return;
        }
        let max = match history.stale {
            true => PAGE.max(history.pages.len()),
            false => PAGE,
        };
        let request = REQUESTS.fetch_add(1, Ordering::Relaxed);
        if self
            .browser
            .list_history(profile, request, 0, &query, max, cx)
        {
            history.stale = false;
            history.asked = Some(Asked {
                request,
                older: false,
                text: query,
            });
        }
    }

    pub fn history_listed(
        &mut self,
        profile: u64,
        request: u64,
        pages: Vec<Visited>,
        more: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(library) = &mut self.library else {
            return;
        };
        let history = &mut library.history;
        if history.profile != Some(profile)
            || history
                .asked
                .as_ref()
                .is_none_or(|asked| asked.request != request)
        {
            return;
        }
        let Some(asked) = history.asked.take() else {
            return;
        };
        let browser = self.browser.clone();
        let pasts = history.pasts.get_or_insert_with(|| {
            let pasts = agent_history::read(&browser.agent_history(profile));
            agent_history::living(pasts, crate::usage::now())
        });
        if !asked.older {
            history.pages.clear();
            history.listed.clear();
        }
        for page in pages {
            let day = day(page.visited);
            if !history.listed.insert((page.url.clone(), day)) {
                continue;
            }
            let _by = visited_by(pasts, &page);
            history.pages.push(Visit { page });
        }
        history.any |= !history.pages.is_empty();
        history.more = more;
        history.text = Some(asked.text);
        log!("browser: history listed {}", history.pages.len());
        library.drawn.borrow_mut().clear();
        self.filter(true, cx);
    }

    pub fn history_forgotten(&mut self, profile: u64, cx: &mut Context<Self>) {
        let Some(library) = &mut self.library else {
            return;
        };
        if library.history.profile != Some(profile) {
            return;
        }
        library.history.stale = true;
        if self.section == Section::Archive {
            self.filter(true, cx);
        }
    }

    pub(in crate::shell) fn history_space_shown(&mut self, cx: &mut Context<Self>) {
        let profile = self.learning_profile();
        if self.section == Section::Archive
            && (self.library.as_ref()).is_some_and(|library| library.history.profile != profile)
        {
            self.filter(true, cx);
        }
    }

    pub(in crate::shell) fn ask_clear_history(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.learning_profile() else {
            return;
        };
        let chosen = Rc::new(Cell::new(0));
        let undo = keystroke_label("cmd-z");
        let question = Question {
            icon: None,
            message: "Clear history?".into(),
            detail: format!(
                "Pages you visited in this profile are removed from History and address bar \
                 suggestions. Cookies, passwords, open tabs and the Archive stay. You can undo with \
                 {undo} until this window closes."
            )
            .into(),
            list: Vec::new(),
            action: "Clear History".into(),
            cancel: "Cancel".into(),
            tone: Tone::Destructive,
            also: None,
            fields: Vec::new(),
            check: None,
            choice: Some(Choice {
                label: "Clear:".into(),
                options: CLEAR_SPANS.map(Into::into).to_vec(),
                chosen: chosen.clone(),
            }),
            on_return: Return::Action,
        };
        let shell = cx.weak_entity();
        let cleared = Box::new(move |_: Vec<String>, cx: &mut gpui::App| {
            if let Some(begin) = clear_since(chosen.get(), Local::now()) {
                _ = shell.update(cx, |shell, cx| {
                    if shell.learning_profile() == Some(profile) {
                        shell.clear_history(profile, begin, cx);
                    }
                });
            }
        });
        self.browser.tell(question, cleared, cx);
    }
}
