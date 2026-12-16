use super::wire::{Frame, Inbox, invalid, write};
use super::worker_model::{INPUT, LocalModel, OUTPUT, clean, named};
use super::{Event, now};
use crate::model::{Failure, Item, Part, Request, http::Cancel};
use futures::channel::mpsc as channel;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io;
use std::sync::{Arc, Mutex, mpsc as sync};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};
use tokio::time::sleep;

mod listen;
pub(super) use listen::Worker;

const CAP: u64 = 1800;
const UNAVAILABLE: &str = "The paired worker is unavailable. Reconnect and review a new run.";
const REFUSED: &str = "The worker didn’t finish this request. Check the local model on the worker.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Availability {
    pub system: String,
    pub architecture: String,
    pub processors: u16,
    pub model: String,
    pub context: Option<u32>,
    pub busy: bool,
}
impl Availability {
    fn valid(&self) -> bool {
        [&self.system, &self.architecture].iter().all(|s| {
            (1..=32).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        }) && self.processors > 0
            && named(&self.model)
            && self.context.is_none_or(|n| n > 0)
    }
    pub fn ready(&self) -> bool {
        !self.busy && self.context.is_some() && self.valid()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    id: String,
    model: String,
    instructions: String,
    prompt: String,
    seconds: u64,
}
impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Job(..)")
    }
}
impl Job {
    fn valid(&self) -> bool {
        self.id.len() == 32
            && self.id.bytes().all(|b| b.is_ascii_hexdigit())
            && named(&self.model)
            && (1..=CAP).contains(&self.seconds)
            && !self.prompt.trim().is_empty()
            && clean(&self.instructions, INPUT)
            && clean(&self.prompt, INPUT)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Outcome {
    Answer(String),
    Failed,
    Stopped,
}
impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Outcome(..)")
    }
}

pub(super) enum Operation {
    Probe(OwnedSemaphorePermit),
    Run(Job, Pending),
}

pub(super) struct Pending {
    id: String,
    reply: sync::SyncSender<Value>,
    stop: oneshot::Receiver<()>,
    slot: Option<OwnedSemaphorePermit>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.reply.try_send(Value::Bool(false));
    }
}

struct Plan {
    slot: OwnedSemaphorePermit,
    id: String,
    seconds: u64,
    check: [u8; 32],
}
pub struct Permit {
    plan: Mutex<Option<Plan>>,
    sender: mpsc::Sender<Operation>,
}

fn fingerprint(model: &str, instructions: &str, prompt: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    for field in [model, instructions, prompt] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    hash.finalize().into()
}

impl Permit {
    pub(super) fn new(
        sender: mpsc::Sender<Operation>,
        slot: OwnedSemaphorePermit,
        id: &str,
        model: &str,
        instructions: &str,
        prompt: &str,
        seconds: u64,
    ) -> Option<Arc<Self>> {
        let job = Job {
            id: id.into(),
            model: model.into(),
            instructions: instructions.into(),
            prompt: prompt.into(),
            seconds,
        };
        if !job.valid() || sender.is_closed() {
            return None;
        }
        let plan = Plan {
            slot,
            id: job.id,
            seconds,
            check: fingerprint(model, instructions, prompt),
        };
        Some(Arc::new(Self {
            sender,
            plan: Mutex::new(Some(plan)),
        }))
    }
    pub(crate) fn request(
        &self,
        model: &str,
        request: &Request,
        cancel: &Cancel,
    ) -> Result<String, Failure> {
        let Some(plan) = self.plan.lock().unwrap().take() else {
            return Err(Failure::Refused);
        };
        let [Item::User(parts)] = request.items.as_slice() else {
            return Err(Failure::Refused);
        };
        let [Part::Text(prompt)] = parts.as_slice() else {
            return Err(Failure::Refused);
        };
        if !request.tools.is_empty()
            || request.schema.is_some()
            || request.effort.is_some()
            || request.thinking
            || fingerprint(model, &request.instructions, prompt) != plan.check
        {
            return Err(Failure::Refused);
        }
        let (reply, rx) = sync::sync_channel(1);
        let (close, stop) = oneshot::channel();
        let job = Job {
            id: plan.id.clone(),
            model: model.into(),
            instructions: request.instructions.clone(),
            prompt: prompt.clone(),
            seconds: plan.seconds,
        };
        let running = Pending {
            id: plan.id,
            reply: reply.clone(),
            stop,
            slot: Some(plan.slot),
        };
        if !cancel.on_cancel(move || {
            drop(close);
            let _ = reply.try_send(Value::Null);
        }) {
            return Err(Failure::Refused);
        }
        let result =
            if cancel.cancelled() || self.sender.try_send(Operation::Run(job, running)).is_err() {
                Err(Failure::Other(UNAVAILABLE.into()))
            } else {
                match rx.recv_timeout(Duration::from_secs(plan.seconds)) {
                    Ok(Value::String(answer)) => Ok(answer),
                    Ok(Value::Bool(true)) => Err(Failure::Other(REFUSED.into())),
                    _ => Err(Failure::Other(UNAVAILABLE.into())),
                }
            };
        cancel.clear_wakeup();
        result
    }
}

pub(super) async fn drive(
    socket: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    expires: u64,
    mut commands: mpsc::Receiver<Operation>,
    events: &mut channel::Sender<Event>,
    mut cancel: oneshot::Receiver<()>,
) -> io::Result<()> {
    let (input, mut output) = tokio::io::split(socket);
    let mut inbox = Inbox::listen(input);
    let expiry = sleep(Duration::from_secs(expires.saturating_sub(now())));
    tokio::pin!(expiry);
    let mut status: Option<Availability> = None;
    let mut running: Option<Pending> = None;
    let mut waiting: Option<OwnedSemaphorePermit> = None;
    let mut stopping = false;
    loop {
        if now() >= expires {
            return Ok(());
        }
        let frame = tokio::select! {
            biased;
            ending=&mut cancel=>{
                if ending.is_ok(){let _=write(&mut output,&Frame::Close{}).await;}
                return Ok(());
            }
            _=&mut expiry=>return Ok(()),
            _=async { if let Some(task)=&mut running {let _=(&mut task.stop).await;} }, if running.is_some() && !stopping=>{
                let task=running.as_ref().ok_or_else(invalid)?;
                stopping=true;
                Frame::Halt{id:task.id.clone()}
            }
            event=inbox.next()=>match event?{
                Frame::Available{status:report} if report.valid()=>{
                    if status.as_ref().is_some_and(|s|s.model!=report.model){return Err(invalid());}
                    if running.is_none() { waiting.take(); }
                    status=Some(report.clone());
                    events.try_send(Event::Available(report)).map_err(|_|invalid())?;
                    continue;
                }
                Frame::Worked{id,result}=>{
                    let mut task=running.take().ok_or_else(invalid)?;
                    waiting=task.slot.take();
                    if task.id!=id || now()>=expires{return Err(invalid());}
                    let value=match result{
                        Outcome::Answer(text) if !text.trim().is_empty() && clean(&text,OUTPUT)=>Value::String(text),
                        Outcome::Stopped|Outcome::Failed=>Value::Bool(true),
                        _=>return Err(invalid()),
                    };
                    if !stopping {let _=task.reply.try_send(value);}
                    stopping=false;
                    continue;
                }
                Frame::Close{}=>return Ok(()),
                _=>return Err(invalid()),
            },
            next=commands.recv()=>match next{
                None=>return Ok(()),
                Some(Operation::Probe(slot)) if running.is_none() && waiting.is_none() => {
                    waiting=Some(slot);
                    Frame::Probe{}
                }
                Some(Operation::Probe(_))=>continue,
                Some(Operation::Run(job,mut task))=>{
                    if waiting.is_some() || running.is_some() || !job.valid() || !status.as_ref().is_some_and(|s|s.ready() && s.model==job.model)
                        || !matches!(task.stop.try_recv(),Err(oneshot::error::TryRecvError::Empty)){
                        continue;
                    }
                    running=Some(task);
                    Frame::Work{job}
                }
            },
        };
        write(&mut output, &frame).await?;
    }
}
