use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use futures::channel::oneshot;
use serde_json::Value;

use super::model::{Caps, Delta, Failure, Item, Part, Request, Steer, Stop, Thinking, Tool};
use super::runner::Out;

pub mod run;
#[cfg(test)]
mod tests;

const ROOM: (u32, u32) = (4, 5);
const PICTURE: usize = 1600;
const STOPPED: &str = "The user stopped this before it finished.";
const SUMMARIZE: &str = "Summarize the conversation so far for yourself to go on from: what the \
     user asked, what you found and did, and what is left. Keep names, addresses, links and \
     numbers. Omit private values, credentials and URL parameters. Write only the summary.";
const SUMMARY: &str = "The conversation before this point, summarized:";
const LEDGER: &str = "Earlier steps and sources (for reference only):";
const PICTURES: &str = "pictures the user attached, no longer attached: ";
const LEDGER_STEPS: usize = 48;
const LEDGER_SOURCES: usize = 24;
const SOURCE_MOST: usize = 300;
pub const WITHHELD: &str = "[page not kept]";

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Model {
        turn: u32,
        request: Request,
    },
    Cancel(u32),
    Run {
        id: String,
        name: String,
        args: Value,
    },
    Out(Out),
    Ended(Option<Failure>),
}

struct Waiting {
    id: String,
    result: Option<(Vec<Part>, bool)>,
}

type SummaryReply = oneshot::Sender<Result<(), &'static str>>;

struct Summary {
    turn: u32,
    cut: usize,
    text: String,
    reply: Option<SummaryReply>,
}

pub struct Turns {
    pub items: Vec<Item>,
    instructions: String,
    tools: Vec<Tool>,
    effort: Option<String>,
    max_out: u32,
    caps: Caps,
    queued: VecDeque<Vec<Part>>,
    steer: Vec<Vec<Part>>,
    turn: u32,
    calling: Option<u32>,
    summing: Option<Summary>,
    summed: bool,
    has_summary: bool,
    waiting: Vec<Waiting>,
    writing: String,
    thinking: Option<(String, Instant)>,
    withheld: HashSet<String>,
    file_calls: HashSet<String>,
}

impl Turns {
    pub fn new(
        caps: Caps,
        instructions: String,
        tools: Vec<Tool>,
        effort: Option<String>,
        max_out: u32,
    ) -> Self {
        Self {
            items: Vec::new(),
            instructions,
            tools,
            effort,
            max_out,
            caps,
            queued: VecDeque::new(),
            steer: Vec::new(),
            turn: 0,
            calling: None,
            summing: None,
            summed: false,
            has_summary: false,
            waiting: Vec::new(),
            writing: String::new(),
            thinking: None,
            withheld: HashSet::new(),
            file_calls: HashSet::new(),
        }
    }

    pub fn resume(&mut self, items: Vec<Item>) {
        self.has_summary = matches!(items.first(), Some(Item::User(parts))
            if matches!(parts.as_slice(), [Part::Text(text)] if text.starts_with(SUMMARY)));
        self.items = items;
        self.file_calls.clear();
        for item in &self.items {
            if let Item::Call { id, name, .. } = item
                && matches!(name.as_str(), "read_file" | "edit_file")
            {
                self.file_calls.insert(id.clone());
            }
        }
        self.forget_files();
    }

    fn forget_files(&mut self) {
        if self.file_calls.is_empty() {
            return;
        }
        for item in &mut self.items {
            match item {
                Item::Call { id, args, .. } if self.file_calls.contains(id) => {
                    *args = serde_json::json!({});
                }
                Item::Result { id, parts, .. } if self.file_calls.contains(id) => {
                    *parts = vec![Part::Text(WITHHELD.into())];
                }
                _ => {}
            }
        }
        self.file_calls.clear();
    }

    pub fn withhold(&mut self, id: &str) {
        self.withheld.insert(id.to_string());
    }

    pub fn kept(&self) -> Vec<Item> {
        (self.items.iter())
            .map(|item| match item {
                Item::Call { id, name, .. }
                    if matches!(name.as_str(), "read_file" | "edit_file") =>
                {
                    Item::Call {
                        id: id.clone(),
                        name: name.clone(),
                        args: serde_json::json!({}),
                    }
                }
                Item::Result { id, error, .. } if self.withheld.contains(id) => Item::Result {
                    id: id.clone(),
                    parts: vec![Part::Text(WITHHELD.into())],
                    error: *error,
                },
                item => item.clone(),
            })
            .collect()
    }

    pub fn busy(&self) -> bool {
        self.calling.is_some() || self.summing.is_some() || !self.waiting.is_empty()
    }

    pub fn queued(&self) -> impl Iterator<Item = &Vec<Part>> {
        self.queued.iter()
    }

    pub fn say(&mut self, parts: Vec<Part>, now: bool) -> Vec<Step> {
        if self.summing.as_ref().is_some_and(|s| s.reply.is_some()) {
            let mut steps = self.stop();
            steps.extend(self.say(parts, now));
            return steps;
        }
        if self.busy() {
            match now && self.caps.steer == Steer::BetweenCalls {
                true => self.steer.push(parts),
                false => self.queued.push_back(parts),
            }
            return Vec::new();
        }
        let queued: Vec<_> = self.queued.drain(..).collect();
        self.items.extend(queued.into_iter().map(Item::User));
        self.items.push(Item::User(parts));
        self.summed = false;
        self.ask()
    }

    pub fn delta(&mut self, turn: u32, delta: Delta, at: Instant) -> Vec<Step> {
        if let Some(summing) = &mut self.summing
            && summing.turn == turn
        {
            match delta {
                Delta::Text(text) => summing.text.push_str(&text),
                Delta::Ended(stop) => {
                    let Summary {
                        cut, text, reply, ..
                    } = self.summing.take().unwrap();
                    self.summed = true;
                    let summary = text.split(LEDGER).next().unwrap_or_default().trim();
                    let usable = stop == Stop::Done
                        && !summary.is_empty()
                        && summary.len() <= self.room().saturating_mul(3);
                    let requested = reply.is_some();
                    if usable {
                        let head = self.head(cut, summary);
                        if let Some(reply) = reply {
                            if Self::item_cost(std::slice::from_ref(&head))
                                >= Self::item_cost(&self.items[..cut])
                            {
                                _ = reply.send(Err("The summary wasn’t shorter. The previous context is unchanged."));
                                return Vec::new();
                            }
                            if reply.send(Ok(())).is_err() {
                                return Vec::new();
                            }
                        }
                        self.has_summary = true;
                        self.items.splice(..cut, [head]);
                    } else if let Some(reply) = reply {
                        _ = reply.send(Err(
                            "The summary was incomplete. The previous context is unchanged.",
                        ));
                        return Vec::new();
                    }
                    if requested {
                        return vec![Step::Out(Out::Kept(self.kept()))];
                    }
                    return self.ask();
                }
                Delta::Failed(failure) => {
                    if let Some(reply) = self.summing.take().and_then(|s| s.reply) {
                        _ = reply.send(Err(
                            "Couldn’t summarize. The previous context is unchanged.",
                        ));
                        return Vec::new();
                    }
                    if let Failure::Other(_) = failure {
                        self.summed = true;
                        return self.ask();
                    }
                    return self.fail(failure);
                }
                _ => {}
            }
            return Vec::new();
        }
        if self.calling != Some(turn) {
            return Vec::new();
        }
        match delta {
            Delta::Thinking(text) => {
                self.thinking
                    .get_or_insert_with(|| (String::new(), at))
                    .0
                    .push_str(&text);
                Vec::new()
            }
            Delta::Signed(signed) => {
                let steps = self.thought(at);
                self.items.push(Item::Thought(signed));
                steps
            }
            Delta::Text(text) => {
                let mut steps = self.thought(at);
                self.writing.push_str(&text);
                if !self.writing.trim().is_empty() {
                    steps.push(Step::Out(Out::Writing(self.writing.trim().to_string())));
                }
                steps
            }
            Delta::Call { id, name, args } => {
                let mut steps = self.thought(at);
                steps.extend(self.said(true));
                let file = matches!(name.as_str(), "read_file" | "edit_file");
                if file {
                    self.file_calls.insert(id.clone());
                    self.withhold(&id);
                }
                self.items.push(Item::Call {
                    id: id.clone(),
                    name: name.clone(),
                    args: if file {
                        serde_json::json!({})
                    } else {
                        args.clone()
                    },
                });
                self.waiting.push(Waiting {
                    id: id.clone(),
                    result: None,
                });
                steps.push(Step::Run { id, name, args });
                steps
            }
            Delta::Usage { .. } => Vec::new(),
            Delta::Ended(_) => {
                let mut steps = self.thought(at);
                steps.extend(self.said(false));
                self.calling = None;
                steps.extend(match self.waiting.is_empty() {
                    true => self.next(),
                    false => self.go_on(),
                });
                steps
            }
            Delta::Failed(failure) => {
                let mut steps = self.thought(at);
                steps.extend(self.said(false));
                self.calling = None;
                steps.extend(self.fail(failure));
                steps
            }
        }
    }

    pub fn result(&mut self, id: &str, parts: Vec<Part>, error: bool) -> Vec<Step> {
        let Some(waiting) = self
            .waiting
            .iter_mut()
            .find(|waiting| waiting.id == id && waiting.result.is_none())
        else {
            return Vec::new();
        };
        waiting.result = Some((parts, error));
        self.go_on()
    }

    pub fn stop(&mut self) -> Vec<Step> {
        if !self.busy() {
            return Vec::new();
        }
        if self.summing.as_ref().is_some_and(|s| s.reply.is_some()) {
            return vec![Step::Cancel(self.summing.take().unwrap().turn)];
        }
        let mut steps: Vec<Step> = [self.calling.take(), self.summing.take().map(|it| it.turn)]
            .into_iter()
            .flatten()
            .map(Step::Cancel)
            .collect();
        steps.extend(self.thought(Instant::now()));
        steps.extend(self.said(false));
        self.answer_waiting();
        steps.push(Step::Ended(None));
        steps
    }

    fn go_on(&mut self) -> Vec<Step> {
        if self.calling.is_some() || self.waiting.iter().any(|it| it.result.is_none()) {
            return Vec::new();
        }
        for Waiting { id, result } in self.waiting.drain(..) {
            let (parts, error) = result.unwrap_or_default();
            self.items.push(Item::Result { id, parts, error });
        }
        let steer: Vec<_> = self.steer.drain(..).collect();
        self.items.extend(steer.into_iter().map(Item::User));
        self.ask()
    }

    fn next(&mut self) -> Vec<Step> {
        self.requeue();
        match self.queued.pop_front() {
            Some(parts) => {
                self.items.push(Item::User(parts));
                self.summed = false;
                self.ask()
            }
            None => vec![Step::Ended(None)],
        }
    }

    fn fail(&mut self, failure: Failure) -> Vec<Step> {
        self.answer_waiting();
        vec![Step::Ended(Some(failure))]
    }

    fn answer_waiting(&mut self) {
        for Waiting { id, result } in self.waiting.drain(..) {
            let (parts, error) = result.unwrap_or_else(|| (vec![Part::Text(STOPPED.into())], true));
            self.items.push(Item::Result { id, parts, error });
        }
        self.forget_files();
        self.requeue();
    }

    fn requeue(&mut self) {
        for parts in self.steer.drain(..).rev() {
            self.queued.push_front(parts);
        }
    }

    fn compact(&mut self, focus: String, reply: SummaryReply) -> Vec<Step> {
        if self.busy() || !self.queued.is_empty() || !self.steer.is_empty() {
            _ = reply.send(Err("Wait until this task has finished before summarizing."));
            return Vec::new();
        }
        if focus.len() > 512 || focus.chars().any(char::is_control) {
            _ = reply.send(Err("Use a short, single line to describe the focus."));
            return Vec::new();
        }
        let Some(cut) = self.cut().filter(|&cut| cut > 1) else {
            _ = reply.send(Err("There are no earlier exchanges to summarize yet."));
            return Vec::new();
        };
        if reply.is_canceled() {
            return Vec::new();
        }
        self.turn += 1;
        vec![self.summarize(cut, &focus, Some(reply))]
    }

    fn summarize(&mut self, cut: usize, focus: &str, reply: Option<SummaryReply>) -> Step {
        let mut items = self.kept();
        items.truncate(cut);
        if reply.is_some() {
            for item in &mut items {
                if let Item::User(parts) | Item::Result { parts, .. } = item {
                    for part in parts {
                        if matches!(part, Part::Image { .. }) {
                            *part = Part::Text("[image omitted]".into());
                        }
                    }
                }
            }
        }
        let mut prompt = SUMMARIZE.to_owned();
        if !focus.is_empty() {
            prompt.push_str("\nFocus on: ");
            prompt.push_str(focus);
        }
        items.push(Item::User(vec![Part::Text(prompt)]));
        self.summing = Some(Summary {
            turn: self.turn,
            cut,
            text: String::new(),
            reply,
        });
        let request = Request {
            items,
            effort: None,
            schema: None,
            calls: false,
            ..self.request()
        };
        Step::Model {
            turn: self.turn,
            request,
        }
    }

    fn ask(&mut self) -> Vec<Step> {
        self.make_room();
        self.turn += 1;
        if self.estimate() > self.room()
            && !self.summed
            && let Some(cut) = self.cut()
        {
            return vec![self.summarize(cut, "", None)];
        }
        self.calling = Some(self.turn);
        self.writing.clear();
        let request = self.request();
        self.forget_files();
        vec![
            Step::Out(Out::Writing(String::new())),
            Step::Model {
                turn: self.turn,
                request,
            },
        ]
    }

    fn request(&self) -> Request {
        Request {
            instructions: self.instructions.clone(),
            items: self.items.clone(),
            tools: self.tools.clone(),
            effort: self.effort.clone(),
            schema: None,
            thinking: self.caps.thinking != Thinking::None,
            max_out: self.max_out,
            calls: true,
        }
    }

    fn said(&mut self, calling: bool) -> Vec<Step> {
        let text = std::mem::take(&mut self.writing);
        let text = text.trim();
        let mut steps = Vec::new();
        if !text.is_empty() {
            self.items.push(Item::Said(text.to_string()));
            steps.push(Step::Out(Out::Said(text.to_string())));
        }
        if calling {
            steps.push(Step::Out(Out::Calling));
        }
        steps
    }

    fn thought(&mut self, at: Instant) -> Vec<Step> {
        match self.thinking.take() {
            Some((text, since)) if !text.trim().is_empty() => vec![Step::Out(Out::Thought {
                text: text.trim().to_string(),
                took: at.saturating_duration_since(since),
            })],
            _ => Vec::new(),
        }
    }

    fn room(&self) -> usize {
        (self.caps.context as usize * ROOM.0 as usize / ROOM.1 as usize)
            .saturating_sub(self.max_out as usize)
    }

    fn item_cost(items: &[Item]) -> usize {
        let parts = |parts: &[Part]| -> usize {
            parts
                .iter()
                .map(|part| match part {
                    Part::Text(text) => text.len() / 4,
                    Part::Image { .. } => PICTURE,
                })
                .sum()
        };
        items
            .iter()
            .map(|item| match item {
                Item::User(it) | Item::Result { parts: it, .. } => parts(it),
                Item::Said(text) => text.len() / 4,
                Item::Thought(signed) => (signed.text.len() + signed.signature.len()) / 4,
                Item::Call { name, args, .. } => (name.len() + args.to_string().len()) / 4,
            })
            .sum()
    }

    fn estimate(&self) -> usize {
        let items = Self::item_cost(&self.items);
        let tools: usize = self
            .tools
            .iter()
            .map(|tool| {
                (tool.name.len() + tool.description.len() + tool.schema.to_string().len()) / 4
            })
            .sum();
        self.instructions.len() / 4 + items + tools
    }

    fn make_room(&mut self) {
        let fresh = self.items.len()
            - self
                .items
                .iter()
                .rev()
                .take_while(|item| matches!(item, Item::Result { .. } | Item::User(_)))
                .count();
        let steps: Vec<(String, String)> = self
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Call { id, name, .. } => Some((id.clone(), name.clone())),
                _ => None,
            })
            .collect();
        let earlier = self.ledger().filter_map(step_number).max().unwrap_or(0);
        for index in 0..fresh {
            if self.estimate() <= self.room() {
                return;
            }
            let Item::Result { id, parts, .. } = &self.items[index] else {
                continue;
            };
            let Some(step) = steps.iter().position(|(call, _)| call == id) else {
                continue;
            };
            let stub = format!(
                "[{} result from step {} dropped to save room]",
                steps[step].1,
                earlier.saturating_add(step + 1)
            );
            if matches!(parts.as_slice(), [Part::Text(text)] if *text == stub) {
                continue;
            }
            if let Item::Result { parts, .. } = &mut self.items[index] {
                *parts = vec![Part::Text(stub)];
            }
        }
    }

    fn cut(&self) -> Option<usize> {
        (1..self.items.len()).rev().find(|&index| {
            matches!(self.items[index], Item::User(_))
                && !matches!(self.items[index - 1], Item::Result { .. })
        })
    }

    fn ledger(&self) -> impl Iterator<Item = &str> {
        let head = match self.items.first() {
            Some(Item::User(parts)) if self.has_summary => match parts.as_slice() {
                [Part::Text(text)] => text.as_str(),
                _ => "",
            },
            _ => "",
        };
        head.rsplit_once(LEDGER)
            .map_or("", |(_, body)| body)
            .lines()
            .take(LEDGER_STEPS + LEDGER_SOURCES + 2)
    }

    fn head(&self, cut: usize, summary: &str) -> Item {
        let earlier = &self.items[..cut];
        let mut steps = VecDeque::new();
        let mut sources = VecDeque::new();
        let mut pictures = 0u32;
        let mut number = 0usize;
        for line in self.ledger() {
            if let Some(n) = step_number(line)
                && n > number
            {
                number = n;
                steps.push_back(line.to_string());
            } else if let Some(count) = line.strip_prefix(PICTURES) {
                pictures = count.parse::<u32>().unwrap_or_default();
            } else if let Some(url) = line.strip_prefix("source: ") {
                add_source(&mut sources, url);
            }
        }
        let failed: HashSet<_> = earlier
            .iter()
            .filter_map(|item| match item {
                Item::Result {
                    id, error: true, ..
                } => Some(id),
                _ => None,
            })
            .collect();
        for item in earlier {
            match item {
                Item::User(parts) => {
                    let count = parts
                        .iter()
                        .filter(|part| matches!(part, Part::Image { .. }))
                        .count();
                    pictures = pictures.saturating_add(count as u32);
                }
                Item::Said(text) => {
                    for word in text.split_whitespace() {
                        if let Some(at) = word.find("http") {
                            add_source(
                                &mut sources,
                                word[at..].trim_end_matches([
                                    '.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'',
                                    '`',
                                ]),
                            );
                        }
                    }
                }
                Item::Call { id, name, args } => {
                    number = number.saturating_add(1);
                    let mut line = format!(
                        "step {number}: {}, call {}",
                        identifier(name),
                        identifier(id)
                    );
                    if failed.contains(id) {
                        line.push_str(", ended in an error");
                    }
                    if self.withheld.contains(id) {
                        line.push_str(", result not kept");
                    }
                    if steps.len() >= LEDGER_STEPS {
                        steps.pop_front();
                    }
                    steps.push_back(line);
                    if !matches!(name.as_str(), "read_file" | "edit_file")
                        && let Some(url) = args.get("url").and_then(Value::as_str)
                    {
                        add_source(&mut sources, url);
                    }
                }
                Item::Thought(_) | Item::Result { .. } => {}
            }
        }
        let mut left = self.room().min(16384);
        let mut lines = Vec::new();
        if pictures > 0 {
            let line = format!("{PICTURES}{pictures}");
            left = left.saturating_sub(line.len() + 1);
            lines.push(line);
        }
        for line in steps.into_iter().rev().chain(sources.into_iter().rev()) {
            if line.len() + 1 <= left {
                left -= line.len() + 1;
                lines.push(line);
            }
        }
        let mut text = format!("{SUMMARY}\n\n{summary}");
        if !lines.is_empty() {
            lines.reverse();
            text.push_str(&format!("\n\n{LEDGER}\n{}", lines.join("\n")));
        }
        Item::User(vec![Part::Text(text)])
    }
}

fn identifier(text: &str) -> &str {
    if !text.is_empty()
        && text.len() <= 128
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c))
    {
        text
    } else {
        "unknown"
    }
}

fn step_number(line: &str) -> Option<usize> {
    let (n, detail) = line.strip_prefix("step ")?.split_once(": ")?;
    let (tool, rest) = detail.split_once(", call ")?;
    let id = rest.strip_suffix(", result not kept").unwrap_or(rest);
    let id = id.strip_suffix(", ended in an error").unwrap_or(id);
    if identifier(tool) != tool || identifier(id) != id {
        return None;
    }
    n.parse::<u32>().ok().map(|n| n as usize)
}

fn add_source(sources: &mut VecDeque<String>, raw: &str) {
    if raw.len() > 4096
        || raw.contains(['\\', '<', '>', '"'])
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return;
    }
    let Ok(mut url) = url::Url::parse(raw) else {
        return;
    };
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return;
    }
    url.set_query(None);
    url.set_fragment(None);
    if url.as_str().len() > SOURCE_MOST {
        return;
    }
    let line = format!("source: {url}");
    sources.retain(|source| *source != line);
    if sources.len() >= LEDGER_SOURCES {
        sources.pop_front();
    }
    sources.push_back(line);
}
