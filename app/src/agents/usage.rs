use super::{
    Agents,
    model::meter::{Meter, Notice, Report},
    runner::{Event, Out},
};
use futures::channel::mpsc::UnboundedSender;
use gpui::Context;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

mod routines;

const LIMIT: usize = 1024;
const MAX_RULES: usize = 512;
const SCALE: u64 = 1_000_000;
pub type Target = (String, String);

fn label(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(200)
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rule {
    pub rates: Option<(u64, u64)>,
    pub dollars: Option<u64>,
    pub requests: Option<u64>,
}

pub fn decimal(n: u64) -> String {
    format!("{}.{:06}", n / SCALE, n % SCALE)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn amount(text: &str) -> Result<Option<u64>, &'static str> {
    let s = text.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let err = "Use a dollar amount from 0 to 1,000,000 with up to six decimal places.";
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    if s == "." || b.len() > 6 || !a.bytes().chain(b.bytes()).all(|n| n.is_ascii_digit()) {
        return Err(err);
    }
    let value = format!("{}{b:0<6}", a).parse::<u64>().map_err(|_| err)?;
    (value <= SCALE * SCALE).then_some(Some(value)).ok_or(err)
}

impl Rule {
    pub fn parse(
        input: &str,
        output: &str,
        dollars: &str,
        requests: &str,
    ) -> Result<Self, &'static str> {
        let rates = match (amount(input)?, amount(output)?) {
            (None, None) => None,
            (Some(i), Some(o)) => Some((i, o)),
            _ => return Err("Enter both token prices or leave both blank."),
        };
        let dollars = amount(dollars)?;
        if dollars.is_some() && rates.is_none() {
            return Err("Set both prices to use a spending stop.");
        }
        if dollars == Some(0) {
            return Err("Use a positive spending stop or leave it blank.");
        }
        let requests = if requests.trim().is_empty() {
            None
        } else {
            Some(
                requests
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=1_000_000).contains(n))
                    .ok_or("Use a whole number of requests from 1 to 1,000,000.")?,
            )
        };
        Ok(Self {
            rates,
            dollars,
            requests,
        })
    }
    fn capped(self) -> bool {
        self.requests.is_some() || self.dollars.is_some()
    }
    pub fn estimate(self, counts: Tokens) -> Option<u128> {
        let (i, o) = self.rates?;
        (counts.unknown == 0).then(|| {
            (counts.input as u128 * i as u128).saturating_add(counts.output as u128 * o as u128)
        })
    }
    fn admit(self, totals: Tokens, private: bool) -> Result<(), &'static str> {
        if self.capped() && private {
            return Err("Private tasks don’t track usage. Choose a model without a daily stop.");
        }
        if self.requests.is_some_and(|max| totals.calls >= max) {
            return Err("Daily request stop reached. Review this model in Settings → Usage.");
        }
        if let Some(max) = self.dollars {
            if totals.pending > 0 {
                return Err("A request is using this model’s daily budget. Wait for it to finish.");
            }
            let cost = self.estimate(totals).ok_or(
                "The provider omitted usage. Spending is paused. Review Settings → Usage.",
            )?;
            if cost >= max as u128 * SCALE as u128 {
                return Err("Daily spending stop reached. Review this model in Settings → Usage.");
            }
        }
        Ok(())
    }
}

pub fn cost(n: u128) -> String {
    let n = (n.saturating_add(500_000)) / 1_000_000;
    format!("{}.{:06}", n / SCALE as u128, n % SCALE as u128)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub calls: u64,
    pub input: u64,
    pub output: u64,
    pub unknown: u64,
    pub pending: u64,
    pub credit: u64,
    pub rate: u64,
}
pub(super) type TaskUsage = Arc<Mutex<Tokens>>;

impl Tokens {
    fn finish(&mut self, report: &Report) {
        self.pending = self.pending.saturating_sub(1);
        if let Some((i, o)) = report.tokens
            && (i != 0 || o != 0)
        {
            self.input = self.input.saturating_add(i as u64);
            self.output = self.output.saturating_add(o as u64);
            self.unknown = self.unknown.saturating_sub(1);
        }
        match report.notice {
            Some(Notice::Credit) => self.credit = self.credit.saturating_add(1),
            Some(Notice::Rate) => self.rate = self.rate.saturating_add(1),
            None => {}
        }
    }
    pub fn add(&mut self, other: Self) {
        self.calls = self.calls.saturating_add(other.calls);
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.unknown = self.unknown.saturating_add(other.unknown);
        self.pending = self.pending.saturating_add(other.pending);
        self.credit = self.credit.saturating_add(other.credit);
        self.rate = self.rate.saturating_add(other.rate);
    }
}

#[derive(Clone, PartialEq, Eq, Ord, PartialOrd)]
pub struct Row {
    pub day: String,
    pub target: Target,
    pub provider: String,
    pub work: String,
    routine: Option<String>,
}

#[derive(Default, Clone)]
pub struct Book {
    rows: BTreeMap<Row, Tokens>,
    pub rules: BTreeMap<Target, Rule>,
}

#[derive(Clone, Default)]
pub struct Usage(Arc<Mutex<Book>>);

pub fn today() -> String {
    chrono::Local::now().date_naive().to_string()
}

impl Usage {
    pub(super) fn read(value: &Value) -> Self {
        let mut book = Book::default();
        for row in value
            .as_array()
            .or_else(|| value["rows"].as_array())
            .into_iter()
            .flatten()
            .take(LIMIT)
        {
            let Some(day) = row[0]
                .as_str()
                .filter(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
            else {
                continue;
            };
            let (Some(provider), Some(model)) = (row[1].as_str(), row[2].as_str()) else {
                continue;
            };
            let (Some(calls), Some(input), Some(output)) =
                (row[3].as_u64(), row[4].as_u64(), row[5].as_u64())
            else {
                continue;
            };
            let routine = row[11]
                .as_str()
                .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
                .map(str::to_owned);
            let key = Row {
                day: day.into(),
                provider: label(provider),
                target: (label(row[6].as_str().unwrap_or_default()), label(model)),
                work: label(row[7].as_str().unwrap_or("Earlier usage")),
                routine,
            };
            let quantity = |i: usize| row[i].as_u64().unwrap_or(0).min(calls);
            book.rows.insert(
                key,
                Tokens {
                    calls,
                    input,
                    output,
                    unknown: quantity(8),
                    credit: quantity(9),
                    rate: quantity(10),
                    pending: 0,
                },
            );
        }
        for item in value
            .get("rules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(MAX_RULES)
        {
            let (Some(source), Some(model)) = (item[0].as_str(), item[1].as_str()) else {
                continue;
            };
            if let Ok(rule) = serde_json::from_value::<Rule>(item[2].clone()) {
                book.rules.insert((label(source), label(model)), rule);
            }
        }
        Self(Arc::new(Mutex::new(book)))
    }

    pub(super) fn saved(&self) -> Value {
        let book = self.0.lock().unwrap();
        let rows: Vec<_> = book
            .rows
            .iter()
            .map(|(r, t)| {
                let mut row = json!([
                    r.day, r.provider, r.target.1, t.calls, t.input, t.output, r.target.0, r.work,
                    t.unknown, t.credit, t.rate
                ]);
                if let Some(tag) = &r.routine {
                    row.as_array_mut().unwrap().push(json!(tag));
                }
                row
            })
            .collect();
        let rules: Vec<_> = book
            .rules
            .iter()
            .map(|((source, model), rule)| json!([source, model, rule]))
            .collect();
        json!({"rows":rows,"rules":rules})
    }

    fn set(&self, target: Target, rule: Rule) -> Result<(), &'static str> {
        let mut book = self.0.lock().unwrap();
        if rule == Rule::default() {
            book.rules.remove(&target);
        } else {
            if book.rules.len() >= MAX_RULES && !book.rules.contains_key(&target) {
                return Err("Remove one of your saved rules first.");
            }
            book.rules.insert(target, rule);
        }
        Ok(())
    }

    fn begin(&self, mut row: Row, private: bool) -> Result<Option<Row>, &'static str> {
        let mut book = self.0.lock().unwrap();
        let rule = book.rule(&row.target);
        if rule.capped() {
            rule.admit(book.totals(&row.day, &row.target), private)?;
        }
        if private {
            return Ok(None);
        }
        if !book.rows.contains_key(&row) && book.rows.len() >= LIMIT {
            if let Some(key) = book
                .rows
                .iter()
                .find(|(k, t)| k.day < row.day && t.pending == 0)
                .map(|(k, _)| k.clone())
            {
                book.rows.remove(&key);
            } else {
                row.work = "Other tasks".into();
                row.routine = None;
                if !book.rows.contains_key(&row) {
                    let key = book
                        .rows
                        .iter()
                        .find(|(k, t)| k.day == row.day && k.target == row.target && t.pending == 0)
                        .map(|(k, _)| k.clone())
                        .ok_or("Local usage is full. Review Settings → Usage.")?;
                    let counts = book.rows.remove(&key).unwrap();
                    book.rows.insert(row.clone(), counts);
                }
            }
        }
        book.rows.entry(row.clone()).or_default().add(Tokens {
            calls: 1,
            unknown: 1,
            pending: 1,
            ..Default::default()
        });
        Ok(Some(row))
    }

    fn finish(&self, row: Row, report: Report) {
        let mut book = self.0.lock().unwrap();
        let Some(t) = book.rows.get_mut(&row) else {
            return;
        };
        t.finish(&report);
    }

    fn clear(&self) -> Result<(), &'static str> {
        let mut book = self.0.lock().unwrap();
        if book.rows.values().any(|t| t.pending != 0) {
            return Err("Wait for active requests before clearing usage.");
        }
        book.rows.clear();
        Ok(())
    }
}

impl Book {
    pub fn rows(&self) -> impl Iterator<Item = (&Row, &Tokens)> {
        self.rows.iter().rev()
    }
    pub fn rule(&self, target: &Target) -> Rule {
        self.rules.get(target).copied().unwrap_or_default()
    }
    pub fn totals(&self, day: &str, target: &Target) -> Tokens {
        self.rows()
            .filter(|(r, _)| r.day == day && &r.target == target)
            .fold(Tokens::default(), |mut total, (_, counts)| {
                total.add(*counts);
                total
            })
    }
    pub fn csv(&self) -> String {
        let quote = |text: &str| {
            let prefix = if text.trim_start().starts_with(['=', '+', '-', '@']) {
                "'"
            } else {
                ""
            };
            format!("\"{prefix}{}\"", text.replace('"', "\"\""))
        };
        let mut csv = String::from(
            "Date,Connection,Model,Requests,Input tokens,Output tokens,Task or action,Missing usage,Pending,Provider rate limits,Provider credit limits,Estimated USD at current prices\r\n",
        );
        for (r, t) in self.rows() {
            let estimate = self
                .rule(&r.target)
                .estimate(*t)
                .map(cost)
                .unwrap_or_else(|| "Unknown".into());
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{}\r\n",
                r.day,
                quote(&r.provider),
                quote(&r.target.1),
                t.calls,
                t.input,
                t.output,
                quote(&r.work),
                t.unknown,
                t.pending,
                t.rate,
                t.credit,
                estimate
            ));
        }
        csv
    }
}

impl Agents {
    pub fn usage(&self) -> Book {
        self.tasks.usage.0.lock().unwrap().clone()
    }
    pub fn clear_usage(&mut self, cx: &mut Context<Self>) -> Result<(), &'static str> {
        self.tasks.usage.clear()?;
        self.save();
        cx.notify();
        Ok(())
    }
    pub fn price_model(
        &mut self,
        target: Target,
        rule: Rule,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.tasks.usage.set(target, rule)?;
        self.save();
        cx.notify();
        Ok(())
    }
    pub(crate) fn usage_source<'a>(&self, id: &'a str) -> &'a str {
        if self
            .tasks
            .accounts
            .iter()
            .any(|a| a.id == id && a.wire.id() == super::model::codex::ID)
        {
            super::model::codex::ID
        } else {
            id
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn meter(
        &self,
        source: &str,
        provider: &str,
        model: &str,
        agent: Option<&str>,
        action: &str,
        private: bool,
        events: UnboundedSender<Event>,
    ) -> Meter {
        let parent = agent.map(|a| super::strand_parent(a).unwrap_or(a));
        let task = parent.and_then(|id| self.task(id));
        let private = private || (agent.is_some() && task.is_none_or(|t| t.private));
        let work = match (parent, task) {
            (Some(id), Some(t)) => {
                let kind = if t.client_usage.is_some() {
                    "Client task"
                } else if t.labels.restricted {
                    "Routine"
                } else if agent != parent {
                    "Helper"
                } else {
                    "Task"
                };
                let when: chrono::DateTime<chrono::Local> = t.started.into();
                format!(
                    "{kind} {} · {} {action}",
                    id.trim_start_matches("task-"),
                    when.format("%H:%M:%S")
                )
                .trim()
                .to_owned()
            }
            _ => action.to_owned(),
        };
        let source = if task.is_some_and(|t| t.worker_run()) {
            "paired-worker"
        } else {
            self.usage_source(source)
        };
        let routine = task
            .filter(|t| !private && t.labels.restricted)
            .and_then(|t| self.routine_usage_key(&t.agent));
        let row = Row {
            day: String::new(),
            target: (label(source), label(model)),
            provider: label(provider),
            work: label(&work),
            routine,
        };
        let scoped = task.and_then(|t| t.client_usage.clone());
        let usage = self.tasks.usage.clone();
        let changed = move || {
            _ = events.unbounded_send(Event {
                agent: String::new(),
                run: 0,
                out: Out::UsageChanged,
            });
        };
        Arc::new(move || {
            let Some(key) = usage.begin(
                Row {
                    day: today(),
                    ..row.clone()
                },
                private,
            )?
            else {
                return Ok(None);
            };
            changed();
            let usage = usage.clone();
            let changed = changed.clone();
            let scoped = scoped.clone();
            if let Some(t) = &scoped {
                t.lock().unwrap().add(Tokens {
                    calls: 1,
                    pending: 1,
                    unknown: 1,
                    ..Default::default()
                });
            }
            Ok(Some(Box::new(move |report| {
                if let Some(t) = &scoped {
                    t.lock().unwrap().finish(&report);
                }
                usage.finish(key, report);
                changed();
            })))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(day: &str, work: &str) -> Row {
        Row {
            day: day.into(),
            target: ("account".into(), "=2+2".into()),
            provider: "Studio".into(),
            work: work.into(),
            routine: None,
        }
    }
    fn tokens(input: u32, output: u32) -> Report {
        Report {
            tokens: Some((input, output)),
            notice: None,
        }
    }

    #[test]
    fn costs_are_exact_and_invalid_stops_never_become_unlimited() {
        let r = Rule::parse(" 2.3", "8.50", ".000685", "").unwrap();
        let counts = Tokens {
            input: 246,
            output: 14,
            ..Default::default()
        };
        assert_eq!(r.estimate(counts), Some(684_800_000));
        assert_eq!(cost(r.estimate(counts).unwrap()), "0.000685");
        assert_eq!(decimal(r.dollars.unwrap()), "0.000685");
        assert!(r.admit(counts, false).is_ok());
        assert!(
            r.admit(
                Tokens {
                    input: 247,
                    ..counts
                },
                false
            )
            .is_err()
        );
        for v in [
            "nan",
            "inf",
            "0.0000001",
            "1e-3",
            "-1",
            "1.2.3",
            "1,5",
            "1000001",
            ".",
        ] {
            assert!(amount(v).is_err(), "{v}");
        }
        assert!(Rule::parse("0", "", "", "").is_err());
        assert!(Rule::parse("", "", "1", "").is_err());
        assert!(Rule::parse("0", "0", "0", "").is_err());
        assert!(Rule::parse("", "", "", "0").is_err());
        assert!(Rule::parse("", "", "", "1.5").is_err());
    }
    #[test]
    fn unknown_and_overlapping_requests_pause_dollar_stop_but_never_leak_private_rows() {
        let u = Usage::default();
        let key = row("2026-10-12", "Title");
        assert!(u.begin(key.clone(), true).unwrap().is_none());
        assert!(u.0.lock().unwrap().rows.is_empty());
        u.set(
            key.target.clone(),
            Rule::parse("1", "1", ".0005", "").unwrap(),
        )
        .unwrap();
        assert!(u.begin(key.clone(), true).is_err());
        u.begin(key.clone(), false).unwrap();
        assert!(u.clear().is_err());
        assert!(u.begin(row(&key.day, "Task 2"), false).is_err());
        assert!(Usage::read(&u.saved()).begin(key.clone(), false).is_err());
        u.finish(key.clone(), tokens(333, 111));
        let next = row(&key.day, "Summary");
        u.begin(next.clone(), false).unwrap();
        u.finish(next, Report::default());
        let again = Usage::read(&u.saved());
        assert!(again.begin(key.clone(), false).is_err());
        assert!(again.begin(row("2026-10-13", "Summary"), false).is_ok());
        u.clear().unwrap();
        assert!(u.0.lock().unwrap().rule(&key.target).capped());
    }
    #[test]
    fn daily_stop_combines_tasks_and_background_work_but_not_connections() {
        let u = Usage::default();
        let key = row("2026-10-12", "Task 1");
        u.set(
            key.target.clone(),
            Rule::parse("1", "1", ".0005", "2").unwrap(),
        )
        .unwrap();
        let second = row(&key.day, "Memory draft");
        for r in [&key, &second] {
            let k = u.begin(r.clone(), false).unwrap().unwrap();
            u.finish(k, tokens(246, 14));
        }
        let again = Usage::read(&u.saved());
        assert!(again.begin(row(&key.day, "Image"), false).is_err());
        let mut other = key.clone();
        other.target.0 = "other".into();
        assert!(again.begin(other, false).is_ok());
        let book = u.0.lock().unwrap();
        assert_eq!(book.rows().count(), 2);
        let csv = book.csv();
        assert!(csv.contains("\"'=2+2\",1,246,14,\"Memory draft\""));
        assert!(csv.contains("0.000260"));
    }
    #[test]
    fn request_stops_are_atomic_at_admission() {
        let u = Usage::default();
        let key = row("2026-10-12", "Task 2");
        u.set(key.target.clone(), Rule::parse("", "", "", "1").unwrap())
            .unwrap();
        let mut ids = Vec::new();
        for _ in 0..2 {
            let shared = u.clone();
            let key = key.clone();
            ids.push(std::thread::spawn(move || shared.begin(key, false).is_ok()));
        }
        assert_eq!(
            ids.into_iter()
                .map(|t| t.join().unwrap())
                .filter(|b| *b)
                .count(),
            1
        );
        u.finish(
            key.clone(),
            Report {
                notice: Some(Notice::Credit),
                tokens: None,
            },
        );
        let again = Usage::read(&u.saved());
        let totals = again.0.lock().unwrap().totals(&key.day, &key.target);
        assert_eq!(
            (totals.credit, totals.unknown, totals.calls, totals.pending),
            (1, 1, 1, 0)
        );
        assert!(again.begin(key, false).is_err());
    }
    #[test]
    fn handles_legacy_entries_and_folds_excess_rows_without_dropping_daily_spend() {
        let u = Usage::read(&json!([["2026-10-11", "Old", "m", 3, 6, 9]]));
        assert!(
            u.0.lock()
                .unwrap()
                .csv()
                .contains("3,6,9,\"Earlier usage\"")
        );
        for n in 0..(LIMIT + 4) {
            let entry = row("2026-10-13", &n.to_string());
            let k = u.begin(entry, false).unwrap().unwrap();
            u.finish(k, tokens(1, 1));
        }
        let book = u.0.lock().unwrap();
        assert_eq!(book.rows().count(), LIMIT);
        assert_eq!(
            book.totals("2026-10-13", &row("", "").target).calls,
            LIMIT as u64 + 4
        );
    }
}
