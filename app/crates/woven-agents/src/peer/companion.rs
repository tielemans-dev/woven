use super::link::valid_request;
use super::pairing::{Offer, Purpose, now, private_address, simple_name};
use super::registry::{Record, Registry};
use super::tls;
use super::wire::{Frame, Host, Inbox, MAX_IN_FLIGHT, invalid, read, write};
use super::worker::Worker;
use super::worker_model::LocalModel;
use crate::local::{Scope, Ticket};
use crate::server::{Server, Switches, Tokens};
use crate::{Event, ToolResult};
use futures::StreamExt;
use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, atomic::Ordering};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};

pub(super) struct Companion {
    pub offer: Offer,
    key: tls::Identity,
    listener: std::net::TcpListener,
    _lease: std::fs::File,
    worker: Option<Worker>,
}

impl Companion {
    pub fn bind(root: &Registry, name: &str, address: SocketAddr) -> io::Result<Self> {
        Self::start(root, name, address, None)
    }

    pub fn work(
        root: &Registry,
        name: &str,
        address: SocketAddr,
        model: LocalModel,
    ) -> io::Result<Self> {
        Self::start(root, name, address, Some(Worker::new(model)))
    }

    fn start(
        root: &Registry,
        name: &str,
        address: SocketAddr,
        worker: Option<Worker>,
    ) -> io::Result<Self> {
        if !simple_name(name)
            || !private_address(address.ip())
            || matches!(address,SocketAddr::V6(v) if v.scope_id()!=0 || v.flowinfo()!=0)
        {
            return Err(invalid());
        }
        let lease = root.reserve(name)?;
        let key = tls::Identity::generate()?;
        let listener = std::net::TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let offer = Offer::new(
            name.into(),
            listener.local_addr()?,
            if worker.is_some() {
                Purpose::Worker
            } else {
                Purpose::Assistant
            },
            &key,
        );
        Ok(Self {
            offer,
            key,
            listener,
            _lease: lease,
            worker,
        })
    }

    pub async fn serve(
        self,
        root: &Registry,
        answer: &str,
        stop: oneshot::Receiver<()>,
    ) -> io::Result<()> {
        let pin = self.offer.client_pin(answer).map_err(|_| invalid())?;
        let acceptor = TlsAcceptor::from(tls::server(&self.key, &pin)?);
        let listener = TcpListener::from_std(self.listener)?;
        let offer = self.offer;
        let mut record: Option<Record> = None;
        let mut owner: Option<Host> = None;
        let mut worker = self.worker;
        let stop = async move {
            if stop.await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        tokio::pin!(stop);
        loop {
            let until = owner.as_ref().map_or(offer.until, |h| h.expires);
            if now() >= until {
                return if owner.is_some() {
                    Ok(())
                } else {
                    Err(io::ErrorKind::TimedOut.into())
                };
            }
            let accepted = tokio::select! {
                _=&mut stop=>return Ok(()),
                next=timeout(Duration::from_secs(until.saturating_sub(now())),listener.accept())=>next,
            };
            let Ok(socket) = accepted else {
                continue;
            };
            let (socket, _) = socket?;
            let hello = verify(&acceptor, socket, &offer, owner.as_ref(), until);
            let accepted = tokio::select! {
                _=&mut stop=>return Ok(()),
                hello=timeout(Duration::from_secs(10),hello)=>hello,
            };
            let Ok(Ok((mut socket, host))) = accepted else {
                continue;
            };
            let session = offer.id();
            let ready = Frame::Ready {
                request: session.clone(),
            };
            tokio::select! {
                _=&mut stop=>return Ok(()),
                sent=write(&mut socket,&ready)=>if sent.is_err(){continue;},
            }
            owner = Some(host.clone());
            if let Some(worker) = worker.as_mut() {
                if worker.serve(&host, socket, &mut stop).await? {
                    return Ok(());
                }
                continue;
            }
            let entry = record.get_or_insert_with(|| Record {
                name: offer.name.clone(),
                session: session.clone(),
                client: String::new(),
                host: host.clone(),
                online: false,
                notices: Vec::new(),
            });
            entry.host = host;
            let ended = serve_connection(root, entry, socket, &mut stop).await;
            entry.online = false;
            root.save(entry)?;
            if ended? {
                return Ok(());
            }
        }
    }
}

async fn verify(
    acceptor: &TlsAcceptor,
    socket: TcpStream,
    offer: &Offer,
    previous: Option<&Host>,
    until: u64,
) -> io::Result<(TlsStream<TcpStream>, Host)> {
    super::configure(&socket)?;
    let mut socket = acceptor.accept(socket).await?;
    if socket.get_ref().1.alpn_protocol() != Some(tls::ALPN) {
        return Err(invalid());
    }
    let Frame::Hello { request, host } = read(&mut socket).await? else {
        return Err(invalid());
    };
    if request != offer.id()
        || !host.valid()
        || now() >= until
        || offer.purpose == Purpose::Worker && host.role != super::Role::Owner
        || previous.is_some_and(|r| {
            r.device != host.device || r.profile != host.profile || r.expires != host.expires
        })
    {
        return Err(invalid());
    }
    Ok((socket, host))
}

struct Pending {
    connection: u64,
    tool: String,
    reply: std::sync::mpsc::Sender<ToolResult>,
}

const REFUSED: &str = "The paired sender doesn’t have access to this request.";

async fn serve_connection(
    root: &Registry,
    record: &mut Record,
    socket: TlsStream<TcpStream>,
    stop: &mut (impl Future<Output = ()> + Unpin),
) -> io::Result<bool> {
    let folder = tempfile::Builder::new().prefix("woven-peer-").tempdir()?;
    let path = crate::address(folder.path());
    let ticket = Ticket::create(&root.0, &path, Scope::Tasks).map_err(io::Error::other)?;
    let tokens = Tokens::default();
    let (token, agent) = ticket.pair();
    tokens.lock().unwrap().insert(token, agent);
    let role = Arc::new(Mutex::new(record.host.role));
    let switches = Switches {
        peer: Some(role.clone()),
        ..Switches::default()
    };
    switches.local.store(true, Ordering::SeqCst);
    let (events, mut receiver) = futures::channel::mpsc::unbounded();
    let _server = Server::start(&path, tokens, switches, events)?;
    record.client = ticket.id().into();
    record.online = true;
    root.save(record)?;
    let mut pending = HashMap::<u64, Pending>::new();
    let (input, mut output) = tokio::io::split(socket);
    let mut inbox = Inbox::listen(input);
    let expiry = tokio::time::sleep(Duration::from_secs(
        record.host.expires.saturating_sub(now()),
    ));
    tokio::pin!(expiry);
    loop {
        if !record.host.valid() {
            return Ok(true);
        }
        let frame = tokio::select! {
            _=&mut *stop=>{
                let _=write(&mut output,&Frame::Close{}).await;
                return Ok(true);
            }
            _=&mut expiry=>return Ok(true),
            event=receiver.next()=>match event{
                Some(Event::Call(call))=>{
                    if !record.host.valid() || call.agent!=ticket.id() || !record.host.role.allows(&call.tool) || !valid_request(&call.tool,&call.arguments){
                        let _=call.reply.send(ToolResult::error(REFUSED));
                        continue;
                    }
                    if pending.len()>=MAX_IN_FLIGHT{
                        let _=call.reply.send(ToolResult::error("Too many requests. Wait for one to finish."));
                        continue;
                    }
                    pending.insert(call.id,Pending{connection:call.connection,tool:call.tool.clone(),reply:call.reply});
                    Frame::Call{id:call.id,connection:call.connection,tool:call.tool,arguments:call.arguments}
                }
                Some(Event::Closed{agent,connection}) if agent==ticket.id()=>{
                    let before=pending.len();
                    pending.retain(|_,p|p.connection!=connection);
                    if before==pending.len(){continue;}
                    Frame::Cancel{connection}
                }
                Some(_)=>continue,
                None=>return Ok(true),
            },
            incoming=inbox.next()=>match incoming{
                Ok(Frame::Reply{id,text,error})=>{
                    if let Some(p)=pending.remove(&id){
                        let response=if !record.host.valid() || !record.host.role.allows(&p.tool){
                            ToolResult::error(REFUSED)
                        }else if error{ToolResult::error(text)}else{ToolResult::text(text)};
                        let _=p.reply.send(response);
                    }
                    continue;
                }
                Ok(Frame::Access{role:next})=>{
                    record.host.role=next;
                    *role.lock().unwrap()=next;
                    root.save(record)?;
                    continue;
                }
                Ok(Frame::Notice{notice}) if notice.valid() && record.host.valid()=>{
                    let id=notice.id.clone();
                    record.remember(notice);
                    root.save(record)?;
                    Frame::Received{id}
                }
                Ok(Frame::Close{})=>return Ok(true),
                _=>return Ok(false),
            },
        };
        if write(&mut output, &frame).await.is_err() {
            return Ok(false);
        }
    }
}
