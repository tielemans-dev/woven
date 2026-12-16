use super::Purpose;
use super::pairing::{Pairing, Role, SESSION_SECONDS, now};
use super::tls;
use super::wire::{Frame, Host, Inbox, MAX_IN_FLIGHT, Notice, invalid, read, write};
use super::worker::{self, Availability, Operation, Permit};
use crate::{Call, ToolResult};
use futures::{SinkExt, channel::mpsc as channel};
use std::io;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

pub enum Event {
    Online,
    Available(Availability),
    Call(Call),
    Closed(u64),
    Received(String),
    Offline,
    Ended,
}

pub struct Link {
    stop: oneshot::Sender<()>,
    closed: std::sync::mpsc::Receiver<()>,
    outgoing: mpsc::Sender<Frame>,
    access: watch::Sender<Role>,
    worker: Option<(
        mpsc::Sender<Operation>,
        std::sync::Arc<tokio::sync::Semaphore>,
    )>,
}

impl Link {
    pub fn worker_idle(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|(tx, slot)| !tx.is_closed() && slot.available_permits() != 0)
    }
    pub fn probe(&self) -> bool {
        let Some((tx, slot)) = &self.worker else {
            return false;
        };
        let Ok(permit) = slot.clone().try_acquire_owned() else {
            return false;
        };
        tx.try_send(Operation::Probe(permit)).is_ok()
    }
    pub fn permit(
        &self,
        id: &str,
        model: &str,
        instructions: &str,
        prompt: &str,
        seconds: u64,
    ) -> Option<std::sync::Arc<Permit>> {
        let (tx, slot) = self.worker.as_ref()?;
        Permit::new(
            tx.clone(),
            slot.clone().try_acquire_owned().ok()?,
            id,
            model,
            instructions,
            prompt,
            seconds,
        )
    }
    pub fn close(self) -> std::sync::mpsc::Receiver<()> {
        let _ = self.stop.send(());
        self.closed
    }
    pub fn revoke(self) {
        drop(self.close());
    }
    pub fn role(&self, role: Role) -> bool {
        self.worker.is_none() && self.access.send(role).is_ok()
    }
    pub fn notify(&self, notice: Notice) -> bool {
        self.worker.is_none()
            && notice.valid()
            && self.outgoing.try_send(Frame::Notice { notice }).is_ok()
    }
}

impl Pairing {
    pub fn connect(
        &self,
        host: Host,
        reconnect: bool,
    ) -> io::Result<(Link, channel::Receiver<Event>)> {
        if !host.valid()
            || self.offer.purpose == Purpose::Worker && host.role != Role::Owner
            || (!reconnect && self.offer.validate(now()).is_err())
            || host.expires > self.offer.until.saturating_add(SESSION_SECONDS)
        {
            return Err(invalid());
        }
        let (stop, cancel) = oneshot::channel();
        let (complete, closed) = std::sync::mpsc::sync_channel(1);
        let (dispatch, work) = mpsc::channel(2);
        let worker = (self.offer.purpose == Purpose::Worker).then(|| {
            (
                dispatch,
                std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
            )
        });
        let (outgoing, rx) = mpsc::channel(64);
        let (access, roles) = watch::channel(host.role);
        let (events, incoming) = channel::channel(64);
        let identity = self.clone();
        let until = if reconnect {
            host.expires
        } else {
            host.expires.min(self.offer.until)
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(MAX_IN_FLIGHT)
            .build()?;
        std::thread::Builder::new()
            .name("woven-peer".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let mut events = events;
                    let result = identity
                        .open(host, until, (rx, work), roles, &mut events, cancel)
                        .await;
                    let _ = complete.try_send(());
                    _ = futures::SinkExt::send(
                        &mut events,
                        if matches!(result, Ok(())) {
                            Event::Ended
                        } else {
                            Event::Offline
                        },
                    )
                    .await;
                });
                runtime.shutdown_background();
            })?;
        Ok((
            Link {
                stop,
                closed,
                outgoing,
                access,
                worker,
            },
            incoming,
        ))
    }

    async fn open(
        &self,
        host: Host,
        until: u64,
        (mut controls, work): (mpsc::Receiver<Frame>, mpsc::Receiver<Operation>),
        mut roles: watch::Receiver<Role>,
        events: &mut channel::Sender<Event>,
        mut cancel: oneshot::Receiver<()>,
    ) -> io::Result<()> {
        let opening = timeout(Duration::from_secs(12), async {
            let stream = TcpStream::connect(self.offer.address).await?;
            super::configure(&stream)?;
            let config = tls::client(&self.identity, &self.offer.pin)?;
            let name =
                rustls::pki_types::ServerName::try_from(tls::SERVER_NAME).map_err(|_| invalid())?;
            let mut socket = tokio_rustls::TlsConnector::from(config)
                .connect(name, stream)
                .await?;
            if socket.get_ref().1.alpn_protocol() != Some(tls::ALPN) || now() >= until {
                return Err(invalid());
            }
            let request = self.offer.id();
            write(
                &mut socket,
                &Frame::Hello {
                    request: request.clone(),
                    host: host.clone(),
                },
            )
            .await?;
            if !matches!(read(&mut socket).await?,Frame::Ready{request:id} if id==request)
                || now() >= until
            {
                return Err(invalid());
            }
            Ok(socket)
        });
        let tls = tokio::select! {
            biased;
            _=&mut cancel=>return Ok(()),
            result=opening=>result??,
        };
        events.try_send(Event::Online).map_err(|_| invalid())?;
        if self.offer.purpose == Purpose::Worker {
            return worker::drive(tls, host.expires, work, events, cancel).await;
        }
        let (input, mut output) = tokio::io::split(tls);
        let mut inbound = Inbox::listen(input);
        let mut waiting = tokio::task::JoinSet::new();
        let mut role = host.role;
        let mut pending = std::collections::BTreeSet::new();
        let expires = tokio::time::sleep(Duration::from_secs(host.expires.saturating_sub(now())));
        tokio::pin!(expires);
        loop {
            if now() >= host.expires {
                return Ok(());
            }
            let next = tokio::select! {
                biased;
                ending=&mut cancel=>{
                    if ending.is_ok(){let _=write(&mut output,&Frame::Close{}).await;}
                    return Ok(());
                }
                _=&mut expires=>return Ok(()),
                change=roles.changed()=>{
                    if change.is_err(){return Ok(());}
                    role=*roles.borrow_and_update();
                    Frame::Access{role}
                }
                item=controls.recv()=>match item{
                    Some(frame)=>frame,
                    None=>return Ok(()),
                },
                item=waiting.join_next(),if !waiting.is_empty()=>{
                    let (id,tool,reply):(u64,String,Option<ToolResult>)=item.ok_or_else(invalid)?.map_err(io::Error::other)?;
                    pending.remove(&id);
                    match reply{
                        Some(value) if role.allows(&tool)=>Frame::Reply{id,text:value.text,error:value.error},
                        _=>refused(id),
                    }
                },
                item=inbound.next()=>match item?{
                    Frame::Call{id,connection,tool,arguments}=>{
                        if id==0 || connection==0 || pending.contains(&id){return Err(invalid());}
                        if waiting.len()>=MAX_IN_FLIGHT || !role.allows(&tool) || !valid_request(&tool,&arguments){
                            refused(id)
                        }else{
                            pending.insert(id);
                            let (reply,rx)=std::sync::mpsc::channel();
                            let call=Call{id:crate::server::next_call(),agent:String::new(),connection,tool:tool.clone(),arguments,reply,at:Instant::now()};
                            events.send(Event::Call(call)).await.map_err(|_|invalid())?;
                            waiting.spawn_blocking(move||(id,tool,rx.recv().ok()));
                            continue;
                        }
                    }
                    Frame::Cancel{connection}=>{
                        events.send(Event::Closed(connection)).await.map_err(|_|invalid())?;
                        continue;
                    }
                    Frame::Received{id} if id.len()==32 && id.bytes().all(|c|c.is_ascii_hexdigit())=>{
                        events.send(Event::Received(id)).await.map_err(|_|invalid())?;
                        continue;
                    }
                    Frame::Close{}=>return Ok(()),
                    _=>return Err(invalid()),
                }
            };
            write(&mut output, &next).await?;
        }
    }
}

pub(super) fn valid_request(tool: &str, arguments: &serde_json::Value) -> bool {
    if tool == super::message::TOOL {
        return super::message::Message::parse(arguments).is_some();
    }
    if tool == "guide" {
        return arguments.as_object().is_some_and(|o| o.is_empty());
    }
    crate::local::jobs::parse(tool, arguments).is_some()
}
fn refused(id: u64) -> Frame {
    Frame::Reply {
        id,
        text: "This request is unavailable for the paired sender.".into(),
        error: true,
    }
}
