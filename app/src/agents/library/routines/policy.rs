use super::*;
use crate::agents::local_access::client_name;
use std::collections::BTreeMap;
use woven_agents::local::{DISABLED, Scope};

pub const LIFETIME: i64 = 30 * 24 * 60 * 60;
const DAY: i64 = 24 * 60 * 60;
const GAP: i64 = 15 * 60;
const MAX_DELIVERIES: usize = 48 * 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub per_day: u8,
    pub minutes: u8,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            per_day: 12,
            minutes: 10,
        }
    }
}
impl Limits {
    pub const COUNTS: [u8; 5] = [1, 4, 12, 24, 48];
    pub const MINUTES: [u8; 4] = [1, 5, 10, 30];
    pub(super) fn valid(self) -> bool {
        Self::COUNTS.contains(&self.per_day) && Self::MINUTES.contains(&self.minutes)
    }
    pub fn describe(self) -> String {
        let runs = if self.per_day == 1 { "run" } else { "runs" };
        format!(
            "Up to {} {runs} in 24 hours · 15 min apart · {} min per run",
            self.per_day, self.minutes
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub id: String,
    pub approved: i64,
    pub suspended: bool,
    #[serde(default)]
    seen: BTreeMap<String, String>,
}

impl Trigger {
    pub(in crate::agents) fn new(id: String, now: i64) -> Self {
        Self {
            id,
            approved: now,
            suspended: false,
            seen: BTreeMap::new(),
        }
    }
    pub fn expires(&self) -> i64 {
        self.approved.saturating_add(LIFETIME)
    }
    pub fn current(&self, now: i64) -> bool {
        (self.approved..self.expires()).contains(&now)
    }
    fn valid(&self) -> bool {
        Scope::from_id(&self.id) == Some(Scope::Trigger)
            && self.approved > 0
            && self.seen.len() <= MAX_DELIVERIES
            && self.seen.iter().all(|(hash, run)| {
                hash.len() == 64
                    && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    && super::super::valid_id(run)
            })
    }
}

pub(in crate::agents) enum Delivery {
    Started(String),
    Duplicate(String),
    Busy,
    Capped(i64),
}

impl Delivery {
    pub(in crate::agents) fn reply(&self) -> String {
        use serde_json::json;
        match self {
            Self::Started(id) => json!({"outcome":"started","run":id}),
            Self::Duplicate(id) => json!({"outcome":"duplicate","run":id}),
            Self::Busy => json!({"outcome":"busy"}),
            Self::Capped(seconds) => json!({"outcome":"capped","retry_after":seconds}),
        }
        .to_string()
    }
}

impl Schedule {
    pub fn paused(&self) -> bool {
        self.next.is_none()
            && self
                .trigger
                .as_ref()
                .is_none_or(|t| t.suspended || self.attention)
    }
    pub(super) fn pause(&mut self, attention: bool) {
        self.next = None;
        self.attention = attention;
        if let Some(t) = &mut self.trigger {
            t.suspended = true;
        }
    }
    pub(in crate::agents::library) fn valid(&self) -> bool {
        self.limits.valid()
            && self.runs.len() <= 50
            && self.runs.iter().all(|r| {
                super::super::valid_id(&r.id)
                    && r.source
                        .as_deref()
                        .is_none_or(|s| client_name(s).as_deref() == Ok(s))
            })
            && match self.rule.repeat {
                Repeat::Manual => self.next.is_none() && self.trigger.is_none(),
                Repeat::Event => {
                    self.next.is_none()
                        && client_name(&self.rule.at).as_ref() == Ok(&self.rule.at)
                        && self.trigger.as_ref().is_none_or(Trigger::valid)
                }
                _ => self.trigger.is_none(),
            }
    }
    pub(super) fn limited_until(&self, now: i64) -> Option<i64> {
        let mut recent = self
            .runs
            .iter()
            .map(|r| r.time)
            .filter(|time| time.saturating_add(DAY) > now)
            .collect::<Vec<_>>();
        recent.sort_unstable_by(|a, b| b.cmp(a));
        let gap = recent.first()?.saturating_add(GAP);
        let daily = recent
            .get(usize::from(self.limits.per_day).saturating_sub(1))
            .map_or(0, |t| t.saturating_add(DAY));
        let until = gap.max(daily);
        (until > now).then_some(until)
    }
    pub(super) fn interrupted(&self) -> bool {
        self.runs.first().is_some_and(|r| r.pending)
    }
    pub(super) fn push_run(&mut self, now: i64, source: Option<String>) -> Result<Run, Error> {
        let run = Run {
            id: super::super::new_id()?,
            time: now,
            card: None,
            source,
            pending: true,
        };
        self.runs.insert(0, run.clone());
        self.runs.truncate(50);
        Ok(run)
    }
    pub(super) fn event(
        &self,
        grant: &str,
        hash: &str,
        now: i64,
        busy: bool,
    ) -> Result<Option<Delivery>, Error> {
        let t = self.trigger.as_ref().ok_or(DISABLED)?;
        if self.rule.repeat != Repeat::Event
            || t.id != grant
            || !t.current(now)
            || t.suspended
            || self.attention
        {
            return Err(DISABLED);
        }
        if let Some(run) = t.seen.get(hash) {
            return Ok(Some(Delivery::Duplicate(run.clone())));
        }
        if busy {
            return Ok(Some(Delivery::Busy));
        }
        if self.interrupted() {
            return Err(CHANGED);
        }
        if let Some(until) = self.limited_until(now) {
            return Ok(Some(Delivery::Capped(until.saturating_sub(now))));
        }
        if t.seen.len() >= MAX_DELIVERIES {
            return Err("Review the event source again before starting more runs.");
        }
        Ok(None)
    }
}

impl Book {
    pub(super) fn fire(
        &mut self,
        id: &str,
        grant: &str,
        hash: &str,
        now: i64,
    ) -> Result<Run, Error> {
        let (entry, project) = self.routine(id)?;
        let expected = (entry.current.number, project.map(|p| p.current.number));
        let s = self.schedules.get_mut(id).ok_or(CHANGED)?;
        if (s.version, s.project) != expected || s.event(grant, hash, now, false)?.is_some() {
            return Err(CHANGED);
        }
        let run = s.push_run(now, Some(s.rule.at.clone()))?;
        s.trigger
            .as_mut()
            .ok_or(DISABLED)?
            .seen
            .insert(hash.into(), run.id.clone());
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::library::Edit;

    fn approved(now: i64) -> (Book, String, String) {
        let mut book = Book::default();
        let entry = book
            .edit(Edit::Save {
                original: None,
                kind: Kind::Routine,
                name: "One".into(),
                body: "One prompt".into(),
                project: None,
                memory: String::new(),
            })
            .unwrap()
            .unwrap();
        let grant = Scope::Trigger.id("fake test token");
        let model = Model {
            source: "a".into(),
            model: "m".into(),
            origin: "local".into(),
            label: "Example".into(),
        };
        book.schedules.insert(
            entry.id.clone(),
            Schedule {
                rule: Rule {
                    repeat: Repeat::Event,
                    at: "Work".into(),
                    utc: false,
                },
                model,
                next: None,
                runs: Vec::new(),
                attention: false,
                version: entry.version,
                project: None,
                zone: 0,
                limits: Limits {
                    per_day: 1,
                    minutes: 1,
                },
                trigger: Some(Trigger::new(grant.clone(), now)),
            },
        );
        (book, entry.id, grant)
    }

    #[test]
    fn event_receipts_survive_serialization_and_busy_or_capped_events_have_no_receipt() {
        let now = 10000;
        let (mut book, id, grant) = approved(now);
        let first = "a".repeat(64);
        let second = "b".repeat(64);
        let run = book.fire(&id, &grant, &first, now).unwrap();
        assert!(book.valid());
        let serialized = serde_json::to_string(&book).unwrap();
        let mut book: Book = serde_json::from_str(&serialized).unwrap();
        let saved = book.schedules.get_mut(&id).unwrap();
        assert!(
            matches!(saved.event(&grant,&first,now,true),Ok(Some(Delivery::Duplicate(r))) if r==run.id)
        );
        assert!(matches!(
            saved.event(&grant, &second, now, true),
            Ok(Some(Delivery::Busy))
        ));
        assert!(saved.event(&grant, &second, now, false).is_err());
        saved.runs[0].pending = false;
        assert!(
            matches!(saved.event(&grant,&second,now+1,false),Ok(Some(Delivery::Capped(n)))if n==DAY-1)
        );
        assert!(saved.event(&grant, &first, now + LIFETIME, false).is_err());
        assert!(saved.event("foreign", &first, now, false).is_err());
        assert!(saved.event(&grant, &first, now - 1, false).is_err());
        assert_eq!(saved.trigger.as_ref().unwrap().seen.len(), 1);
        assert!(book.fire(&id, &grant, &second, now + DAY).is_ok());
        let saved = book.schedules.get_mut(&id).unwrap();
        saved.pause(false);
        assert!(saved.event(&grant, &first, now + DAY, false).is_err());
        assert_eq!(saved.runs.len(), 2);
    }

    #[test]
    fn gap_and_rolling_cap_also_apply_to_scheduled_runs_and_edits_do_not_reset_the_count() {
        let now = 200000;
        let (mut book, id, _) = approved(now);
        let s = book.schedules.get_mut(&id).unwrap();
        s.rule = Rule {
            repeat: Repeat::Interval,
            at: "15".into(),
            utc: true,
        };
        s.trigger = None;
        s.next = Some(now);
        s.limits.per_day = 4;
        for i in 0..4 {
            let time = now + i * GAP;
            assert!(book.claim(&id, time).unwrap().is_some());
            let s = book.schedules.get_mut(&id).unwrap();
            s.runs[0].pending = false;
            assert_eq!(
                s.limited_until(time + 1),
                Some(if i == 3 { now + DAY } else { time + GAP })
            );
        }
        assert!(book.claim(&id, now + 4 * GAP).unwrap().is_none());
        assert_eq!(book.schedules[&id].next, Some(now + DAY));
        assert_eq!(book.schedules[&id].runs.len(), 4);
        assert!(book.claim(&id, now + DAY).unwrap().is_some());
        book.invalidate(&id);
        assert_eq!(book.schedules[&id].runs.len(), 5);
        assert!(book.schedules[&id].paused());
    }

    #[test]
    fn old_time_schedules_load_and_invalid_or_broadened_trigger_settings_are_refused() {
        let (mut book, id, _) = approved(12000);
        let s = book.schedules.get_mut(&id).unwrap();
        s.limits.minutes = 0;
        assert!(!s.valid());
        s.limits = Limits::default();
        s.next = Some(120);
        assert!(!s.valid());
        s.rule = Rule {
            repeat: Repeat::Daily,
            at: "09:00".into(),
            utc: true,
        };
        assert!(!s.valid());
        let mut value = serde_json::to_value(s).unwrap();
        value.as_object_mut().unwrap().remove("trigger");
        value.as_object_mut().unwrap().remove("limits");
        let saved: Schedule = serde_json::from_value(value).unwrap();
        assert!(saved.valid() && saved.trigger.is_none());
        assert_eq!(saved.limits, Limits::default());
    }
}
