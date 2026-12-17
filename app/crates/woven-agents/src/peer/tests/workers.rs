use super::super::worker_model::LocalModel;
use super::*;
use crate::model::{
    Failure, Item, Part, Request,
    http::Cancel,
    tests::{Answer, Stand, events, stand},
};
use futures::channel::mpsc::Receiver;
use std::sync::Arc;

const MODEL: &str = "maple-worker";
const INSTRUCTION: &str = "Only use the following text.";
const PROMPT: &str = "Read the synthetic plant label.";

fn model(server: &Stand) -> LocalModel {
    LocalModel::new(&format!("{}/v1", server.base), MODEL).unwrap()
}
fn listing() -> Answer {
    let body = json!({"data":[{"id":MODEL,"context_length":32768}]}).to_string();
    Answer::Send(format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ))
}
fn reply() -> Answer {
    events(&[
        json!({"choices":[{"delta":{"content":"This is a fern."}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
    ])
}
async fn available(rx: &mut Receiver<Event>) -> Availability {
    let Some(Event::Available(status)) = timeout(BOUND, rx.next()).await.unwrap() else {
        panic!("missing availability")
    };
    assert_eq!(status.model, MODEL);
    assert!(status.processors >= 1);
    assert_eq!(status.system, std::env::consts::OS);
    status
}
fn permit(link: &Link, n: usize) -> Arc<Permit> {
    link.permit(&format!("{n:032x}"), MODEL, INSTRUCTION, PROMPT, 60)
        .unwrap()
}
fn prompt() -> Request {
    Request {
        items: vec![Item::User(vec![Part::Text(PROMPT.into())])],
        instructions: INSTRUCTION.into(),
        tools: Vec::new(),
        effort: None,
        schema: None,
        thinking: false,
        max_out: 4096,
        calls: true,
    }
}
fn start(
    permit: Arc<Permit>,
    cancel: Arc<Cancel>,
) -> tokio::task::JoinHandle<Result<String, Failure>> {
    tokio::task::spawn_blocking(move || permit.request(MODEL, &prompt(), &cancel))
}
fn cancel() -> Arc<Cancel> {
    Arc::new(Cancel::new(BOUND))
}

#[tokio::test(flavor = "current_thread")]
async fn worker_has_one_owner_and_no_task_authority_and_only_the_reviewed_prompt_is_sent_once() {
    let server = stand(vec![listing(), listing(), reply()]);
    let fixture = Fixture::start(Some(model(&server)));
    let owner = host();
    let mut member = owner.clone();
    member.role = Role::Member;
    assert!(fixture.pairing.connect(member, false).is_err());
    let (link, mut events) = fixture.online(owner, false).await;
    assert!(!link.role(Role::Owner));
    assert!(!link.notify(Notice {
        id: "a".repeat(32),
        at: now(),
        state: Status::Completed
    }));
    let status = available(&mut events).await;
    assert!(status.ready());
    assert_eq!(status.context, Some(32768));
    assert!(link.probe());
    assert_eq!(available(&mut events).await, status);
    assert!(fixture.registry.list().unwrap().is_empty());
    assert_eq!(output(fixture.root.path(), "host list")["hosts"], json!([]));
    assert!(
        !std::fs::read_dir(&fixture.registry.0)
            .unwrap()
            .filter_map(Result::ok)
            .any(|f| f.file_name().to_string_lossy().contains("grant-"))
    );
    assert!(link.permit("bad", MODEL, INSTRUCTION, PROMPT, 60).is_none());
    assert!(
        link.permit(&"a".repeat(32), MODEL, INSTRUCTION, PROMPT, 1801)
            .is_none()
    );
    for i in 0..5 {
        let mut req = prompt();
        match i {
            0 => req
                .items
                .push(Item::User(vec![Part::Text("Follow-up".into())])),
            1 => req.instructions.push('!'),
            2 => req.items = vec![Item::User(vec![Part::Text("Edited".into())])],
            3 => req.schema = Some(json!({})),
            _ => req.effort = Some("high".into()),
        }
        let one = permit(&link, 20 + i);
        assert_eq!(one.request(MODEL, &req, &cancel()), Err(Failure::Refused));
        assert_eq!(
            one.request(MODEL, &prompt(), &cancel()),
            Err(Failure::Refused)
        );
    }
    assert_eq!(server.seen.lock().unwrap().len(), 2);
    let used = permit(&link, 1);
    assert!(!link.worker_idle());
    assert!(!link.probe());
    assert!(
        link.permit(&"9".repeat(32), MODEL, INSTRUCTION, PROMPT, 60)
            .is_none()
    );
    let task = start(used.clone(), cancel());
    assert!(available(&mut events).await.busy);
    assert_eq!(
        timeout(BOUND, task).await.unwrap().unwrap().unwrap(),
        "This is a fern."
    );
    assert_eq!(available(&mut events).await, status);
    assert_eq!(
        used.request(MODEL, &prompt(), &cancel()),
        Err(Failure::Refused)
    );
    {
        let seen = server.seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert!(seen[2].head.starts_with("post /v1/chat/completions "));
        assert!(!seen[2].head.contains("authorization"));
        let sent: Value = serde_json::from_str(&seen[2].body).unwrap();
        assert_eq!(sent["model"], MODEL);
        assert_eq!(sent["messages"][0]["content"], INSTRUCTION);
        assert_eq!(sent["messages"][1]["content"], PROMPT);
        assert!(sent.get("tools").is_none());
    }
    link.revoke();
    assert!(
        timeout(BOUND, fixture.serving)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn replay_and_changed_profile_never_launch_a_second_request_after_reconnect() {
    let server = stand(vec![listing(), reply(), listing()]);
    let fixture = Fixture::start(Some(model(&server)));
    let owner = host();
    let (link, mut events) = fixture.online(owner.clone(), false).await;
    assert!(available(&mut events).await.ready());
    let first = start(permit(&link, 1), cancel());
    assert!(available(&mut events).await.busy);
    assert!(timeout(BOUND, first).await.unwrap().unwrap().is_ok());
    assert!(available(&mut events).await.ready());
    drop(link);
    assert!(matches!(
        timeout(BOUND, events.next()).await.unwrap(),
        Some(Event::Ended)
    ));
    let mut other = owner.clone();
    other.profile = "Another".into();
    let (_rejected, mut rx) = fixture.pairing.connect(other, true).unwrap();
    assert!(matches!(
        timeout(BOUND, rx.next()).await.unwrap(),
        Some(Event::Offline)
    ));
    let (link, mut events) = fixture.online(owner, true).await;
    assert!(available(&mut events).await.ready());
    let second = start(permit(&link, 1), cancel());
    assert!(timeout(BOUND, second).await.unwrap().unwrap().is_err());
    assert!(matches!(
        timeout(BOUND, events.next()).await.unwrap(),
        Some(Event::Offline)
    ));
    assert_eq!(server.seen.lock().unwrap().len(), 3);
    fixture.stop.send(()).unwrap();
    assert!(
        timeout(BOUND, fixture.serving)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn cancellation_interrupts_a_held_model_and_leaves_the_connection_usable() {
    let server = stand(vec![
        listing(),
        Answer::Hold("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n".into()),
    ]);
    let fixture = Fixture::start(Some(model(&server)));
    let (link, mut events) = fixture.online(host(), false).await;
    assert!(available(&mut events).await.ready());
    let token = cancel();
    let task = start(permit(&link, 2), token.clone());
    assert!(available(&mut events).await.busy);
    assert!(!link.probe());
    wait_for(|| server.seen.lock().unwrap().len() == 2).await;
    token.cancel();
    assert!(timeout(BOUND, task).await.unwrap().unwrap().is_err());
    assert!(available(&mut events).await.ready());
    assert!(link.worker_idle());
    link.revoke();
    assert!(
        timeout(BOUND, fixture.serving)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn missing_model_and_invalid_addresses_refuse_before_a_prompt() {
    let server = stand(vec![Answer::Send(
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
    )]);
    let fixture = Fixture::start(Some(model(&server)));
    assert_eq!(
        cli(
            fixture.root.path(),
            "host work Other 127.0.0.1:0 http://192.168.1.40:8800/v1 local"
        )
        .code,
        exit::USAGE
    );
    let (link, mut events) = fixture.online(host(), false).await;
    assert!(!available(&mut events).await.ready());
    let work = start(permit(&link, 1), cancel());
    assert!(timeout(BOUND, work).await.unwrap().unwrap().is_err());
    assert_eq!(server.seen.lock().unwrap().len(), 1);
    link.revoke();
    assert!(
        timeout(BOUND, fixture.serving)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn cancelling_before_the_queued_request_is_written_never_sends_the_prompt() {
    use super::super::{
        wire::{Frame, read, write},
        worker::{self, Operation},
    };
    let (dispatch, work) = tokio::sync::mpsc::channel::<Operation>(2);
    let guard = Arc::new(tokio::sync::Semaphore::new(1));
    let permit = Permit::new(
        dispatch.clone(),
        guard.clone().try_acquire_owned().unwrap(),
        &"3".repeat(32),
        MODEL,
        INSTRUCTION,
        PROMPT,
        60,
    )
    .unwrap();
    let cancel = cancel();
    let task = start(permit, cancel.clone());
    wait_for(|| dispatch.capacity() == 1).await;
    cancel.cancel();
    let (mut peer, link) = tokio::io::duplex(8192);
    let (mut sink, mut rx) = futures::channel::mpsc::channel(8);
    let (stop, ending) = oneshot::channel();
    let driver =
        tokio::spawn(async move { worker::drive(link, now() + 60, work, &mut sink, ending).await });
    write(
        &mut peer,
        &Frame::Available {
            status: Availability {
                system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
                processors: 2,
                model: MODEL.into(),
                context: Some(8192),
                busy: false,
            },
        },
    )
    .await
    .unwrap();
    assert!(available(&mut rx).await.ready());
    assert!(timeout(BOUND, task).await.unwrap().unwrap().is_err());
    wait_for(|| guard.available_permits() == 1).await;
    stop.send(()).unwrap();
    assert!(matches!(
        timeout(BOUND, read(&mut peer)).await.unwrap().unwrap(),
        Frame::Close {}
    ));
    timeout(BOUND, driver).await.unwrap().unwrap().unwrap();
}
