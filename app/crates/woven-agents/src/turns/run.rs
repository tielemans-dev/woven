use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};

use super::super::model::http::{Endpoint, Remote};
use super::super::model::{Delta, Failure, Item, Listed, Model, Part, Tool, Wire};
use super::super::picture::Picture;
use super::super::runner::{self, Event, Out};
use super::super::{Call, ToolResult};
use super::{Step, Turns};

const MAX_OUT: u32 = 16_384;

static NEXT_RUN: AtomicU32 = AtomicU32::new(1 << 31);

pub struct Account {
    pub id: String,
    pub maker: Arc<str>,
    pub wire: &'static dyn Wire,
    pub endpoint: Arc<Endpoint>,
    pub models: Vec<Listed>,
}

impl Account {
    pub fn model(&self, id: &str) -> Option<&Listed> {
        self.models.iter().find(|model| model.id == id)
    }
}

pub struct Start {
    pub meter: super::super::model::meter::Meter,
    pub agent: String,
    pub maker: Arc<str>,
    pub wire: &'static dyn Wire,
    pub endpoint: Arc<Endpoint>,
    pub model: Listed,
    pub instructions: String,
    pub tools: Vec<Tool>,
    pub effort: Option<String>,
    pub history: Vec<Item>,
    pub keeps: bool,
}

fn user_parts(text: String, pictures: Vec<Picture>) -> Vec<Part> {
    let mut parts = vec![Part::Text(text)];
    parts.extend(pictures.into_iter().map(|pic| Part::Image {
        media: pic.kind.mime().to_string(),
        base64: pic.data(),
    }));
    parts
}

#[test]
fn first_and_later_user_messages_keep_their_image_bytes() {
    let picture = Picture {
        kind: crate::picture::Kind::Png,
        bytes: Arc::from(&b"png"[..]),
        name: Some("local-only".into()),
    };
    let parts = user_parts("look".into(), vec![picture]);
    assert!(
        matches!(parts.as_slice(),[Part::Text(s),Part::Image{media,base64}] if s=="look" && media=="image/png" && base64=="cG5n")
    );
    assert!(matches!(
        user_parts("hi".into(), Vec::new()).as_slice(),
        [Part::Text(_)]
    ));
}

enum Cmd {
    Say(String, Vec<Picture>, bool),
    Compact(String, super::SummaryReply),
    Stop,
    Delta(u32, Delta),
    Answer(String, ToolResult, bool),
    End,
}

pub struct Answer {
    inbox: UnboundedSender<Cmd>,
    id: String,
}

impl Answer {
    pub fn give(self, result: ToolResult, withheld: bool) {
        _ = (self.inbox).unbounded_send(Cmd::Answer(self.id, result, withheld));
    }
}

pub struct Looped {
    inbox: UnboundedSender<Cmd>,
    run: u32,
    effort: Option<String>,
}

impl Looped {
    pub fn start(
        start: Start,
        first: &str,
        pictures: Vec<Picture>,
        events: UnboundedSender<Event>,
        calls: UnboundedSender<super::super::Event>,
    ) -> std::io::Result<Looped> {
        let run = NEXT_RUN.fetch_add(1, Ordering::Relaxed);
        let (inbox, commands) = unbounded();
        let (deltas, streamed) = unbounded::<(u32, Delta)>();
        let effort = start.effort.clone();
        let max_out = MAX_OUT.min(start.model.caps.context / 4);
        let mut turns = Turns::new(
            start.model.caps.clone(),
            start.instructions,
            start.tools,
            start.effort,
            max_out,
        );
        turns.resume(start.history);
        let name = start.model.name.clone();
        let mut model = Remote::new(start.wire, start.endpoint, start.model);
        model.meter = Some(start.meter);
        let answers = inbox.clone();
        let thread = Thread {
            agent: start.agent,
            maker: start.maker,
            name,
            run,
            keeps: start.keeps,
            turns,
            model,
            deltas,
            events,
            calls,
            answers,
        };
        let deltas = streamed.map(|(turn, delta)| Cmd::Delta(turn, delta));
        std::thread::Builder::new()
            .name("model loop".into())
            .spawn(move || {
                futures::executor::block_on(thread.go(futures::stream::select(commands, deltas)))
            })?;
        let looped = Looped { inbox, run, effort };
        looped.send(Cmd::Say(first.into(), pictures, false))?;
        Ok(looped)
    }

    fn send(&self, cmd: Cmd) -> std::io::Result<()> {
        (self.inbox.unbounded_send(cmd)).map_err(|_| std::io::ErrorKind::BrokenPipe.into())
    }

    pub fn say(&mut self, text: &str) -> std::io::Result<()> {
        self.say_with(text, &[])
    }

    pub fn say_with(&mut self, text: &str, pictures: &[Picture]) -> std::io::Result<()> {
        self.send(Cmd::Say(text.into(), pictures.to_vec(), false))
    }

    pub fn steer(&mut self, text: &str, pictures: &[Picture]) -> std::io::Result<bool> {
        self.send(Cmd::Say(text.into(), pictures.to_vec(), true))
            .map(|()| false)
    }

    pub fn compact(
        &self,
        focus: String,
    ) -> futures::channel::oneshot::Receiver<Result<(), &'static str>> {
        let (reply, result) = futures::channel::oneshot::channel();
        _ = self.send(Cmd::Compact(focus, reply));
        result
    }

    pub fn interrupt(&mut self) {
        _ = self.send(Cmd::Stop);
    }

    pub fn run(&self) -> u32 {
        self.run
    }

    pub fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }
}

impl Drop for Looped {
    fn drop(&mut self) {
        _ = self.send(Cmd::Stop);
        _ = self.send(Cmd::End);
    }
}

struct Thread {
    agent: String,
    maker: Arc<str>,
    name: String,
    run: u32,
    keeps: bool,
    turns: Turns,
    model: Remote,
    deltas: UnboundedSender<(u32, Delta)>,
    events: UnboundedSender<Event>,
    calls: UnboundedSender<super::super::Event>,
    answers: UnboundedSender<Cmd>,
}

impl Thread {
    async fn go(mut self, mut commands: impl futures::Stream<Item = Cmd> + Unpin) {
        while let Some(cmd) = commands.next().await {
            let steps = match cmd {
                Cmd::Say(text, pictures, now) => self.turns.say(user_parts(text, pictures), now),
                Cmd::Compact(focus, reply) => {
                    if !self.keeps {
                        _ = reply.send(Err("Only saved tasks can be summarized."));
                        continue;
                    }
                    self.turns.compact(focus, reply)
                }
                Cmd::Stop => self.turns.stop(),
                Cmd::Delta(turn, delta) => self.turns.delta(turn, delta, Instant::now()),
                Cmd::Answer(id, result, withheld) => {
                    if withheld {
                        self.turns.withhold(&id);
                    }
                    let parts = parts(&result);
                    self.turns.result(&id, parts, result.error)
                }
                Cmd::End => return,
            };
            for step in steps {
                self.take(step);
            }
        }
    }

    fn take(&mut self, step: Step) {
        match step {
            Step::Model { turn, request } => self.model.turn(turn, request, self.deltas.clone()),
            Step::Cancel(turn) => self.model.cancel(turn),
            Step::Run { id, name, args } => self.call(id, name, args),
            Step::Out(out) => self.say(out),
            Step::Ended(failure) => {
                if self.keeps {
                    self.say(Out::Kept(self.turns.kept()));
                }
                let failure = (failure).map(|failure| failure_of(&self.maker, &self.name, failure));
                self.say(Out::Ended(failure))
            }
        }
    }

    fn say(&self, out: Out) {
        _ = self.events.unbounded_send(Event {
            agent: self.agent.clone(),
            run: self.run,
            out,
        });
    }

    fn call(&self, id: String, tool: String, arguments: serde_json::Value) {
        let (reply, answer) = mpsc::channel();
        let number = super::super::server::next_call();
        let call = Call {
            id: number,
            agent: self.agent.clone(),
            connection: 0,
            tool,
            arguments,
            reply,
            at: Instant::now(),
        };
        let (calls, answers, agent) =
            (self.calls.clone(), self.answers.clone(), self.agent.clone());
        if calls
            .unbounded_send(super::super::Event::Call(call))
            .is_err()
        {
            _ = answers.unbounded_send(Cmd::Answer(id, stopped(), false));
            return;
        }
        let unwaited = id.clone();
        let waited = std::thread::Builder::new()
            .name("model call".into())
            .spawn(move || {
                let result = answer.recv().unwrap_or_else(|_| stopped());
                let answer = Answer {
                    inbox: answers.clone(),
                    id: id.clone(),
                };
                let event = super::super::Event::LoopAnswered {
                    agent,
                    id: number,
                    at: Instant::now(),
                    result,
                    answer,
                };
                if let Err(unsent) = calls.unbounded_send(event)
                    && let super::super::Event::LoopAnswered { result, .. } = unsent.into_inner()
                {
                    _ = answers.unbounded_send(Cmd::Answer(id, result, true));
                }
            });
        if waited.is_err() {
            _ = (self.answers).unbounded_send(Cmd::Answer(unwaited, stopped(), false));
        }
    }
}

fn stopped() -> ToolResult {
    ToolResult::failed(super::super::tools::Kind::Stopped, super::super::STOPPED)
}

pub fn parts(result: &ToolResult) -> Vec<Part> {
    let mut parts: Vec<Part> = (result.notes.iter())
        .map(|note| Part::Text(note.framed()))
        .collect();
    if !result.text.is_empty() || parts.is_empty() && result.image.is_none() {
        parts.push(Part::Text(result.text.clone()));
    }
    if let Some(jpeg) = &result.image {
        parts.push(Part::Image {
            media: "image/jpeg".into(),
            base64: jpeg.clone(),
        });
    }
    parts
}

pub fn tools(listed: &serde_json::Value) -> Vec<Tool> {
    (listed.as_array().into_iter().flatten())
        .filter_map(|tool| {
            Some(Tool {
                name: tool.get("name")?.as_str()?.to_string(),
                description: (tool.get("description").and_then(|each| each.as_str()))
                    .unwrap_or_default()
                    .to_string(),
                schema: tool.get("inputSchema").cloned().unwrap_or_default(),
            })
        })
        .collect()
}

fn failure_of(maker: &str, model: &str, failure: Failure) -> runner::Failure {
    match failure {
        Failure::Limit(resets) => runner::Failure::Limit(resets),
        Failure::Refused => runner::Failure::Other(format!("Your {maker} key stopped working.")),
        Failure::Credit => runner::Failure::Other(format!("Your {maker} key is out of credit.")),
        Failure::Unreachable => runner::Failure::Other(format!("Couldn't reach {maker}.")),
        Failure::Busy => runner::Failure::Other(format!("{maker} is busy. Try again in a moment.")),
        Failure::Withdrawn => runner::Failure::Other(format!(
            "{model} is no longer available. Pick another to go on."
        )),
        Failure::Other(text) => runner::Failure::Other(text),
    }
}
