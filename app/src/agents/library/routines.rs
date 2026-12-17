mod events;
mod policy;
pub use events::Automation;
pub(in crate::agents) use events::EventPlan;
mod running;
mod workers;
use super::{Book, CHANGED, Entry, Error, Kind, Pick};
use crate::agents::{
    Agents,
    profiles::THREADS,
    task::{Organization, Start, State, Task},
    tier::Tier,
};
use chrono::{DateTime, Datelike, Local, NaiveDateTime, NaiveTime, TimeZone, Utc};
use gpui::Context;
pub(in crate::agents) use policy::Delivery;
pub use policy::{Limits, Trigger};
pub(super) use running::Running;
use serde::{Deserialize, Serialize};
use std::time::Duration;
pub use workers::WorkerReview;

const BAD: Error = "Check the date or time and use the format shown.";
const MISSING: Error = "Reconnect the selected provider and enable tasks in this profile.";
const MAX_ACTIVE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    Once,
    #[default]
    Daily,
    Weekdays,
    Weekly,
    Interval,
    Custom,
    Event,
    Manual,
}
impl Repeat {
    pub const ALL: [Self; 7] = [
        Self::Once,
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Interval,
        Self::Custom,
        Self::Event,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Once => "Once",
            Self::Daily => "Daily",
            Self::Weekdays => "Weekdays",
            Self::Weekly => "Weekly",
            Self::Interval => "Interval",
            Self::Custom => "Custom",
            Self::Event => "Local event",
            Self::Manual => "Manual",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Event => {
                "Name the local source and account. This source can request a run but can’t send content."
            }
            Self::Once => "Date and time · YYYY-MM-DD HH:MM",
            Self::Interval => "Minutes between runs · 15 to 10080",
            Self::Weekly => "Day and time · Fri 09:00",
            Self::Custom => "Days and time · Mon,Wed,Fri 09:00",
            _ => "Time · HH:MM",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub repeat: Repeat,
    pub at: String,
    pub utc: bool,
}
fn instant<T: TimeZone>(zone: &T, at: NaiveDateTime) -> Option<i64> {
    (0..=180).find_map(|minutes| {
        let candidate = at.checked_add_signed(chrono::Duration::minutes(minutes))?;
        zone.from_local_datetime(&candidate)
            .earliest()
            .map(|d| d.timestamp())
    })
}
impl Rule {
    pub fn describe(&self) -> String {
        if self.repeat == Repeat::Manual {
            return "Manual runs only".into();
        }
        if self.repeat == Repeat::Event {
            return format!("Local event · {}", self.at);
        }
        if self.repeat == Repeat::Interval {
            return format!("Every {} minutes", self.at.trim());
        }
        format!(
            "{} · {} {}",
            self.repeat.label(),
            self.at,
            if self.utc { "UTC" } else { "local time" }
        )
    }
    pub fn next(&self, after: i64) -> Result<i64, Error> {
        if self.utc {
            self.next_in(&Utc, after)
        } else {
            self.next_in(&Local, after)
        }
    }
    fn next_in<T: TimeZone>(&self, zone: &T, after: i64) -> Result<i64, Error> {
        let text = self.at.trim();
        if text.len() > 80 {
            return Err(BAD);
        }
        let now = DateTime::<Utc>::from_timestamp(after, 0)
            .ok_or(BAD)?
            .with_timezone(zone);
        let mut days = [true; 7];
        let time = match self.repeat {
            Repeat::Manual | Repeat::Event => {
                return Err("Manual runs and events have no scheduled time.");
            }
            Repeat::Once => {
                let local =
                    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").map_err(|_| BAD)?;
                return instant(zone, local)
                    .filter(|s| *s > after)
                    .ok_or("Choose a future date and time.");
            }
            Repeat::Interval => {
                let n = text
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (15..=10080).contains(n))
                    .ok_or("Use an interval of 15 to 10080 minutes.")?;
                return after.checked_add(n * 60).ok_or(BAD);
            }
            Repeat::Weekdays => {
                days[5..].fill(false);
                text
            }
            Repeat::Daily => text,
            Repeat::Weekly | Repeat::Custom => {
                let (names, time) = text.rsplit_once(' ').ok_or(BAD)?;
                days.fill(false);
                if self.repeat == Repeat::Weekly && names.contains(',') {
                    return Err(BAD);
                }
                for name in names.split(',') {
                    let key = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
                        .iter()
                        .position(|k| k.eq_ignore_ascii_case(name.trim()))
                        .ok_or(BAD)?;
                    days[key] = true;
                }
                time
            }
        };
        let time = NaiveTime::parse_from_str(time, "%H:%M").map_err(|_| BAD)?;
        for offset in 0..=7 {
            let date = now
                .date_naive()
                .checked_add_days(chrono::Days::new(offset))
                .ok_or(BAD)?;
            if days[date.weekday().num_days_from_monday() as usize]
                && let Some(s) = instant(zone, date.and_time(time))
                && s > after
            {
                return Ok(s);
            }
        }
        Err(BAD)
    }
    fn following(&self, due: i64, now: i64) -> Option<i64> {
        if self.repeat != Repeat::Interval {
            return self.next(now).ok();
        }
        let step = self.next(due).ok()?.checked_sub(due)?;
        let behind = now.checked_sub(due)?.max(0);
        due.checked_add(step.checked_mul(behind / step + 1)?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub source: String,
    pub model: String,
    pub origin: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub id: String,
    pub time: i64,
    pub card: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub rule: Rule,
    pub model: Model,
    pub next: Option<i64>,
    pub runs: Vec<Run>,
    pub attention: bool,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    version: u64,
    project: Option<u64>,
    zone: i32,
}
fn run_context(entry: &Entry, project: Option<&Entry>) -> String {
    let mut items = Vec::new();
    if let Some(p) = project {
        items.push(
            serde_json::json!({"kind":"Project","name":p.current.name,"text":p.current.body}),
        );
    }
    if let Some((name, text)) = entry.routine_memory() {
        items.push(serde_json::json!({"kind":"Routine memory","name":name,"text":text}));
    }
    if items.is_empty() {
        return String::new();
    }
    serde_json::Value::Array(items).to_string()
}

fn offset() -> i32 {
    Local::now().offset().local_minus_utc()
}
impl Book {
    fn routine(&self, id: &str) -> Result<(&Entry, Option<&Entry>), Error> {
        let entry = self
            .items
            .iter()
            .find(|e| e.id == id && e.kind == Kind::Routine && !e.current.archived)
            .ok_or(CHANGED)?;
        let project = match entry.current.project.as_deref() {
            Some(project) => Some(
                self.items
                    .iter()
                    .find(|e| e.id == project && e.kind == Kind::Project && !e.current.archived)
                    .ok_or("This project is no longer active.")?,
            ),
            None => None,
        };
        Ok((entry, project))
    }
    pub(super) fn invalidate(&mut self, changed: &str) {
        for (id, s) in &mut self.schedules {
            if id == changed
                || self
                    .items
                    .iter()
                    .any(|e| &e.id == id && e.current.project.as_deref() == Some(changed))
            {
                if !s.paused() || s.trigger.is_some() {
                    s.pause(true);
                }
            }
        }
    }
    fn claim(&mut self, id: &str, now: i64) -> Result<Option<(Run, Schedule)>, Error> {
        let (entry, project) = self.routine(id)?;
        let expected = (entry.current.number, project.map(|p| p.current.number));
        let s = self.schedules.get_mut(id).ok_or(CHANGED)?;
        let Some(due) = s.next.filter(|d| *d <= now) else {
            return Ok(None);
        };
        if (s.version, s.project) != expected {
            return Err(CHANGED);
        }
        if s.interrupted() {
            return Err(CHANGED);
        }
        if let Some(until) = s.limited_until(now) {
            s.next = Some(s.rule.following(due, until - 1).unwrap_or(until));
            return Ok(None);
        }
        let run = s.push_run(now, None)?;
        s.next = s.rule.following(due, now);
        s.zone = offset();
        s.attention = false;
        Ok(Some((run, s.clone())))
    }
}

pub struct ResultRow {
    pub id: String,
    pub source: Option<String>,
    pub task: Option<String>,
    pub label: &'static str,
    pub text: String,
    pub clipped: bool,
    pub at: i64,
    pub can_stop: bool,
}

fn last_run_failed<'a>(mut prior: impl Iterator<Item = &'a State>) -> bool {
    prior
        .find_map(|state| match state {
            State::Failed { .. } | State::Limit { .. } => Some(true),
            State::Done { .. } => Some(false),
            State::Working | State::Asking { .. } | State::Stopped => None,
        })
        .unwrap_or(false)
}

impl Agents {
    pub fn routine_models(&self) -> Vec<Model> {
        self.connections()
            .sources
            .iter()
            .filter(|s| {
                s.wire.id() != crate::agents::model::codex::ID && self.model_connected(&s.id)
            })
            .flat_map(|source| {
                source.models.iter().map(move |m| Model {
                    source: source.id.clone(),
                    model: m.id.clone(),
                    origin: format!("{} {}", source.wire.id(), source.base),
                    label: format!("{} · {}", source.name, m.name),
                })
            })
            .collect()
    }
    pub fn schedule(&self, space: u64, id: &str) -> Option<&Schedule> {
        let owner = self.library_profile(space).ok()?;
        self.library
            .data()
            .ok()?
            .profiles
            .get(&owner)?
            .schedules
            .get(id)
    }
    pub fn show_routine_results(&mut self, space: u64, id: &str, cx: &mut Context<Self>) {
        for agent in self
            .routine_runs(space, id)
            .into_iter()
            .filter_map(|row| row.task)
            .filter(|agent| {
                self.task(agent)
                    .is_some_and(|t| matches!(t.state, State::Done { .. }))
            })
            .take(2)
            .collect::<Vec<_>>()
        {
            self.task_shown(&agent, cx);
        }
    }
    fn run_task(&self, space: u64, run: &Run) -> Option<&Task> {
        let card = run.card.as_deref()?;
        self.tasks().find(|t| {
            !t.deleted
                && self
                    .tasks
                    .kept
                    .of(&t.agent)
                    .is_some_and(|r| r.card.as_str() == card)
                && self.task_in_profile(&t.agent, space)
        })
    }

    pub(crate) fn follows_routine_failure(&self, space: u64, agent: &str) -> bool {
        let Some(record) = self.tasks.kept.of(agent) else {
            return false;
        };
        let Ok(owner) = self.library_profile(space) else {
            return false;
        };
        let Some(book) = self
            .library
            .data()
            .ok()
            .and_then(|d| d.profiles.get(&owner))
        else {
            return false;
        };
        let card = record.card.as_str();
        let Some(prior) = book.schedules.values().find_map(|s| {
            let i = s
                .runs
                .iter()
                .position(|run| run.card.as_deref() == Some(card))?;
            Some(&s.runs[i + 1..])
        }) else {
            return false;
        };
        last_run_failed(
            prior
                .iter()
                .filter_map(|run| self.run_task(space, run).map(|t| &t.state)),
        )
    }

    pub fn routine_runs(&self, space: u64, id: &str) -> Vec<ResultRow> {
        let Some(s) = self.schedule(space, id) else {
            return Vec::new();
        };
        s.runs
            .iter()
            .map(|run| {
                let task = self.run_task(space, run);
                let (label, result, can_stop) = match task.map(|t| &t.state) {
                    Some(State::Done { result, .. }) => {
                        let text = if result.is_empty() {
                            task.and_then(|t| self.kept_log(t))
                                .and_then(|log| {
                                    log.iter().rev().find_map(|line| match line {
                                        crate::agents::kept::log::Record::Said(text) => {
                                            Some(text.as_str())
                                        }
                                        _ => None,
                                    })
                                })
                                .unwrap_or("")
                        } else {
                            result.as_ref()
                        };
                        ("Completed", text, false)
                    }
                    Some(State::Working) => ("Running", "", true),
                    Some(State::Asking { .. }) => ("Needs attention", "", true),
                    Some(State::Stopped) => ("Stopped", "", false),
                    Some(State::Failed { .. } | State::Limit { .. }) => ("Failed", "", false),
                    None if run.card.is_none() => ("Interrupted", "", false),
                    None => ("Task unavailable", "", false),
                };
                let text: String = result.chars().take(1000).collect();
                let clipped = result.len() > text.len();
                ResultRow {
                    id: run.id.clone(),
                    source: run.source.clone(),
                    clipped,
                    task: task.filter(|t| !t.dismissed).map(|t| t.agent.clone()),
                    label,
                    text,
                    at: run.time,
                    can_stop,
                }
            })
            .collect()
    }
    fn available(&self, owner: &str, model: &Model) -> bool {
        self.threads()
            && self
                .allowed_profiles(THREADS)
                .iter()
                .any(|p| p.folder == owner)
            && self.routine_models().contains(model)
            && self.loop_road(&model.source, Some(&model.model)).is_some()
    }
    pub(super) fn rearm(&mut self, cx: &mut Context<Self>) {
        self.library.timer = None;
        let Ok(d) = self.library.data() else { return };
        let Some(next) = d
            .profiles
            .values()
            .flat_map(|b| b.schedules.values())
            .filter_map(|s| s.next)
            .chain(
                d.profiles
                    .values()
                    .filter_map(|b| b.consolidate.as_ref().map(|plan| plan.at)),
            )
            .min()
        else {
            return;
        };
        let delay = Duration::from_secs(
            next.saturating_sub(Utc::now().timestamp())
                .clamp(0, 366 * 86400) as u64,
        );
        self.library.timer = Some(cx.spawn(async move |agents, cx| {
            cx.background_executor().timer(delay).await;
            _ = agents.update(cx, |agents, cx| agents.check_routines(cx));
        }));
    }
    pub fn check_routines(&mut self, cx: &mut Context<Self>) {
        let now = Utc::now().timestamp();
        self.expire_triggers(cx);
        self.expire_peers(cx);
        self.enforce_routine_timeouts(now, cx);
        if self.run_scheduled_notes(now, cx).is_err() {
            self.library.timer = None;
            return;
        }
        let Ok(d) = self.library.data() else {
            return;
        };
        if d.profiles
            .values()
            .all(|b| b.schedules.values().all(|s| s.next.is_none()))
        {
            self.rearm(cx);
            return;
        }
        let zone = offset();
        let moved = d
            .profiles
            .values()
            .flat_map(|b| b.schedules.values())
            .any(|s| s.next.is_some() && s.zone != zone && !s.rule.utc);
        if moved
            && self
                .library
                .apply(|d| {
                    for s in d
                        .profiles
                        .values_mut()
                        .flat_map(|b| b.schedules.values_mut())
                        .filter(|s| s.next.is_some() && s.zone != zone && !s.rule.utc)
                    {
                        s.zone = zone;
                        if s.rule.repeat != Repeat::Interval && s.next.is_some_and(|n| n > now) {
                            s.next = s.rule.next(now).ok();
                            s.attention = s.next.is_none();
                        }
                    }
                    Ok(())
                })
                .is_err()
        {
            self.library.timer = None;
            return;
        }
        let Ok(d) = self.library.data() else { return };
        let due = d
            .profiles
            .iter()
            .flat_map(|(owner, b)| {
                b.schedules
                    .iter()
                    .filter(|(_, s)| s.next.is_some_and(|at| at <= now))
                    .map(move |(id, _)| (owner.clone(), id.clone()))
            })
            .collect::<Vec<_>>();
        let mut writes_ok = true;
        for (owner, id) in due {
            if let Err(why) = self.run_one(&owner, &id, now, cx) {
                self.note("Routines", 0, "Paused local schedule", "", why);
                if self
                    .library
                    .apply(|d| {
                        if let Some(s) = d
                            .profiles
                            .get_mut(&owner)
                            .and_then(|b| b.schedules.get_mut(&id))
                        {
                            s.pause(true);
                        }
                        Ok(())
                    })
                    .is_err()
                {
                    writes_ok = false;
                }
                cx.notify();
            }
        }
        if writes_ok {
            self.rearm(cx);
        } else {
            self.library.timer = None;
        }
    }
    fn run_one(
        &mut self,
        owner: &str,
        id: &str,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let space = self.unattended(owner, id)?;
        if self.busy_routine(space, owner, id) {
            return Err("The previous run is still in progress.");
        }
        let Some((run, _)) = self
            .library
            .apply(|d| d.profiles.get_mut(owner).ok_or(CHANGED)?.claim(id, now))?
        else {
            return Ok(());
        };
        self.run_claimed(space, owner, id, &run, None, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_successful_run_clears_the_error_streak() {
        let done = State::Done {
            result: "".into(),
            summary: None,
            tabs: Vec::new(),
        };
        let failed = State::Failed {
            why: "synthetic".into(),
            assistant: false,
        };
        let limited = State::Limit { resets: None };
        assert!(!last_run_failed([].iter()));
        assert!(last_run_failed([&failed, &done].into_iter()));
        assert!(last_run_failed(
            [&State::Stopped, &limited, &done].into_iter()
        ));
        assert!(!last_run_failed(
            [&State::Stopped, &done, &failed].into_iter()
        ));
    }
    fn at(s: &str) -> i64 {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
            .unwrap()
            .and_utc()
            .timestamp()
    }
    fn rule(repeat: Repeat, stamp: &str) -> Rule {
        Rule {
            repeat,
            at: stamp.into(),
            utc: true,
        }
    }
    #[test]
    fn wall_time_rules_advance_and_coalesce_missed_intervals() {
        let friday = at("2026-03-06 09:00");
        assert_eq!(
            rule(Repeat::Daily, "09:00").next(friday),
            Ok(at("2026-03-07 09:00"))
        );
        assert_eq!(
            rule(Repeat::Weekdays, "09:00").next(friday),
            Ok(at("2026-03-09 09:00"))
        );
        assert_eq!(
            rule(Repeat::Weekly, "Fri 09:00").next(friday),
            Ok(at("2026-03-13 09:00"))
        );
        assert_eq!(
            rule(Repeat::Custom, "Sun,Tue 08:15").next(friday),
            Ok(at("2026-03-08 08:15"))
        );
        assert_eq!(
            rule(Repeat::Interval, "20").following(friday, friday + 3712),
            Some(friday + 4800)
        );
        assert_eq!(
            rule(Repeat::Once, "2026-03-06 09:00").following(friday, friday),
            None
        );
        assert!(rule(Repeat::Weekly, "Fri,Mon 10:00").next(friday).is_err());
        assert!(rule(Repeat::Interval, "0").next(friday).is_err());
        assert!(rule(Repeat::Daily, "25:00").next(friday).is_err());
    }
    #[test]
    fn each_due_time_is_claimed_at_most_once_and_edits_pause_it() {
        use super::super::Edit;
        let mut b = Book::default();
        let pick = b
            .edit(Edit::Save {
                original: None,
                kind: Kind::Routine,
                name: "Daily".into(),
                body: "One".into(),
                project: None,
                memory: String::new(),
            })
            .unwrap()
            .unwrap();
        let model = Model {
            source: "a".into(),
            model: "m".into(),
            label: "A".into(),
            origin: "local".into(),
        };
        b.schedules.insert(
            pick.id.clone(),
            Schedule {
                rule: rule(Repeat::Daily, "09:00"),
                model,
                next: Some(1),
                runs: vec![],
                attention: false,
                version: pick.version,
                project: None,
                zone: 0,
                trigger: None,
                limits: Limits::default(),
            },
        );
        assert!(b.claim(&pick.id, 86400).unwrap().is_some());
        assert!(b.claim(&pick.id, 86400).unwrap().is_none());
        assert_eq!(b.schedules[&pick.id].runs.len(), 1);
        b.edit(Edit::Archive(pick.clone(), true)).unwrap();
        assert!(b.schedules[&pick.id].paused());
    }

    #[test]
    fn memory_is_versioned_per_routine_and_changes_pause_scheduled_sharing() {
        use super::super::Edit;
        let mut book = Book::default();
        let change = |original: Option<Pick>, name: &str, memory: &str| Edit::Save {
            original,
            kind: Kind::Routine,
            name: name.into(),
            body: "One".into(),
            project: None,
            memory: memory.into(),
        };
        let first = book
            .edit(change(None, "Daily", "Prefer mornings"))
            .unwrap()
            .unwrap();
        let second = book.edit(change(None, "Weekly", "")).unwrap().unwrap();
        let model = Model {
            source: "a".into(),
            model: "m".into(),
            label: "A".into(),
            origin: "local".into(),
        };
        book.schedules.insert(
            first.id.clone(),
            Schedule {
                rule: rule(Repeat::Daily, "09:00"),
                model,
                next: Some(1),
                runs: vec![],
                attention: false,
                version: first.version,
                project: None,
                zone: 0,
                trigger: None,
                limits: Limits::default(),
            },
        );
        assert!(run_context(book.check(&first).unwrap(), None).contains("Prefer mornings"));
        assert!(run_context(book.check(&second).unwrap(), None).is_empty());
        assert!(
            book.edit(change(Some(first.clone()), "Daily", &"z".repeat(8193)))
                .is_err()
        );
        let newer = book
            .edit(change(Some(first.clone()), "Daily", ""))
            .unwrap()
            .unwrap();
        assert!(book.schedules[&first.id].paused());
        assert!(book.schedules[&first.id].attention);
        assert!(book.claim(&first.id, 86400).unwrap().is_none());
        assert!(run_context(book.check(&newer).unwrap(), None).is_empty());
        assert!(
            book.edit(change(Some(first.clone()), "Daily", "outdated"))
                .is_err()
        );
        let restored = book
            .edit(Edit::Restore(newer, first.version))
            .unwrap()
            .unwrap();
        assert!(run_context(book.check(&restored).unwrap(), None).contains("Prefer mornings"));
        assert!(book.schedules[&first.id].paused());
    }
}
