use super::super::Host;
use super::*;
use std::collections::BTreeSet;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::Instant;

pub(in crate::peer) struct Worker {
    model: LocalModel,
    slot: Arc<Semaphore>,
    seen: BTreeSet<String>,
}

struct Run {
    id: String,
    cancel: Arc<Cancel>,
    finish: JoinHandle<Outcome>,
    deadline: Instant,
}
impl Drop for Run {
    fn drop(&mut self) {
        if !self.finish.is_finished() {
            self.cancel.cancel();
        }
    }
}
impl Worker {
    pub(in crate::peer) fn new(model: LocalModel) -> Self {
        Self {
            model,
            slot: Arc::new(Semaphore::new(1)),
            seen: BTreeSet::new(),
        }
    }
    async fn availability(&self) -> Availability {
        let model = self.model.clone();
        let context = tokio::task::spawn_blocking(move || model.available())
            .await
            .ok()
            .flatten()
            .filter(|n| *n > 0);
        Availability {
            system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
            processors: std::thread::available_parallelism()
                .map_or(1, |n| u16::try_from(n.get()).unwrap_or(u16::MAX)),
            model: self.model.name().into(),
            context,
            busy: self.slot.available_permits() == 0,
        }
    }

    fn launch(&mut self, job: Job, context: u32) -> io::Result<Run> {
        if self.seen.len() >= 512
            || !job.valid()
            || self.model.name() != job.model
            || !self.seen.insert(job.id.clone())
        {
            return Err(invalid());
        }
        let guard = self
            .slot
            .clone()
            .try_acquire_owned()
            .map_err(|_| invalid())?;
        let model = self.model.clone();
        let duration = Duration::from_secs(job.seconds);
        let cancel = Arc::new(model.cancel(duration));
        let token = cancel.clone();
        let deadline = Instant::now() + duration;
        let finish = tokio::task::spawn_blocking(move || {
            let _guard = guard;
            match model.run(&job.instructions, &job.prompt, context, duration, &token) {
                Ok(text) if !token.cancelled() => Outcome::Answer(text),
                _ if token.cancelled() => Outcome::Stopped,
                _ => Outcome::Failed,
            }
        });
        Ok(Run {
            id: job.id,
            cancel,
            finish,
            deadline,
        })
    }

    pub(in crate::peer) async fn serve(
        &mut self,
        host: &Host,
        socket: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
        stop: &mut (impl Future<Output = ()> + Unpin),
    ) -> io::Result<bool> {
        let (input, mut output) = tokio::io::split(socket);
        let mut inbox = Inbox::listen(input);
        let expiry = sleep(Duration::from_secs(host.expires.saturating_sub(now())));
        tokio::pin!(expiry);
        let mut status = self.availability().await;
        let mut announce = true;
        let mut current: Option<Run> = None;
        loop {
            if !host.valid() {
                return Ok(true);
            }
            if announce {
                let report = Frame::Available {
                    status: status.clone(),
                };
                if write(&mut output, &report).await.is_err() {
                    return Ok(false);
                }
                announce = false;
            }
            let deadline = current
                .as_ref()
                .filter(|job| !job.cancel.cancelled())
                .map(|r| r.deadline);
            tokio::select! {
                biased;
                _=&mut *stop=>{
                    drop(current.take());
                    let _=write(&mut output,&Frame::Close{}).await;
                    return Ok(true);
                }
                _=&mut expiry=>return Ok(true),
                _=async {if let Some(d)=deadline {tokio::time::sleep_until(d).await;}}, if deadline.is_some()=>{
                    if let Some(run)=&current {run.cancel.cancel();}
                }
                slot=self.slot.clone().acquire_owned(), if current.is_none() && status.busy=>{
                    drop(slot.map_err(|_|invalid())?);
                    status.busy=false;
                    announce=true;
                }
                next=inbox.next()=>match next{
                    Ok(Frame::Close{})=>return Ok(true),
                    Ok(Frame::Probe{})=>{
                        if current.is_none(){status=self.availability().await;}
                        announce=true;
                    }
                    Ok(Frame::Work{job}) if current.is_none() && status.ready() && host.valid()=>{
                        let Ok(run)=self.launch(job, status.context.ok_or_else(invalid)?) else{return Ok(false);};
                        current=Some(run);
                        status.busy=true;
                        announce=true;
                    }
                    Ok(Frame::Halt{id})=>{
                        match &current{
                            Some(task) if task.id==id=>task.cancel.cancel(),
                            _ if self.seen.contains(&id)=>{},
                            _=>return Ok(false),
                        }
                    }
                    _=>return Ok(false),
                },
                result=async{
                    let Some(run)=&mut current else{return Outcome::Failed;};
                    (&mut run.finish).await.unwrap_or(Outcome::Failed)
                }, if current.is_some()=>{
                    let run=current.take().ok_or_else(invalid)?;
                    if !host.valid(){return Ok(true);}
                    let result=if run.cancel.cancelled() || Instant::now()>=run.deadline {Outcome::Stopped}else{result};
                    let frame=Frame::Worked{id:run.id.clone(),result};
                    if write(&mut output,&frame).await.is_err(){return Ok(false);}
                    status.busy=false;
                    announce=true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{Answer, stand};
    use crate::peer::{Role, wire::read};
    use tokio::time::timeout;

    #[tokio::test(flavor = "current_thread")]
    async fn reconnected_owner_hears_when_a_previous_request_releases_its_slot() {
        let listing = r#"{"data":[{"id":"local","context_length":4096}]}"#;
        let server = stand(vec![Answer::Send(format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{listing}",
            listing.len()
        ))]);
        let mut worker =
            Worker::new(LocalModel::new(&format!("{}/v1", server.base), "local").unwrap());
        let slot = worker.slot.clone().try_acquire_owned().unwrap();
        let host = Host {
            device: "Desktop".into(),
            profile: "Work".into(),
            expires: now() + 120,
            role: Role::Owner,
        };
        let (mut owner, remote) = tokio::io::duplex(8192);
        let serving = tokio::spawn(async move {
            worker
                .serve(&host, remote, &mut std::future::pending())
                .await
        });
        let bound = Duration::from_secs(4);
        assert!(
            matches!(timeout(bound,read(&mut owner)).await.unwrap().unwrap(),Frame::Available{status} if status.busy)
        );
        drop(slot);
        assert!(
            matches!(timeout(bound,read(&mut owner)).await.unwrap().unwrap(),Frame::Available{status} if status.ready())
        );
        write(&mut owner, &Frame::Close {}).await.unwrap();
        assert!(timeout(bound, serving).await.unwrap().unwrap().unwrap());
        assert_eq!(server.seen.lock().unwrap().len(), 1);
    }
}
