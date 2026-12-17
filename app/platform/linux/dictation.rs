use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use futures::channel::oneshot;
use futures::{FutureExt, select_biased};
use std::cell::{Cell, RefCell};
use std::env;
use std::rc::{Rc, Weak};
use std::time::Duration;

#[path = "dictation/input.rs"]
mod input;

pub enum Event {
    Listening,
    Transcribing,
    Review(String),
    Error(String),
    Cancelled,
}

struct Control {
    finish: Cell<Option<oneshot::Sender<()>>>,
    cancel: Cell<Option<oneshot::Sender<()>>>,
}

pub struct Session(Rc<Control>);

thread_local! {
    static ACTIVE: RefCell<Weak<Control>> = const { RefCell::new(Weak::new()) };
}

impl Session {
    pub fn finish(&self) {
        if let Some(done) = self.0.finish.take() {
            let _ = done.send(());
        }
    }
}

pub fn cancel() {
    if let Some(control) = ACTIVE.with_borrow(Weak::upgrade) {
        control.cancel.take();
    }
}

enum Source {
    Local(input::Tools),
    #[cfg(not(feature = "prod"))]
    Sample(String),
}

impl Source {
    fn choose() -> Result<Self, &'static str> {
        if crate::agents::personal::private_test() || env::var_os("BROWSER_HEADLESS").is_some() {
            #[cfg(not(feature = "prod"))]
            if env::var_os("BROWSER_HEADLESS").is_some()
                && env::var_os("BROWSER_DRIVE").is_some()
                && let Ok(text) = env::var("BROWSER_DICTATION_SAMPLE")
                && !text.trim().is_empty()
                && text.len() <= 1024
            {
                return Ok(Self::Sample(text));
            }
            return Err("Microphone access is disabled during automated checks.");
        }
        input::Tools::installed().map(Self::Local)
    }

    async fn run(
        self,
        finish: oneshot::Receiver<()>,
        events: &UnboundedSender<Event>,
    ) -> Result<String, &'static str> {
        match self {
            Self::Local(tools) => tools.run(finish, events).await,
            #[cfg(not(feature = "prod"))]
            Self::Sample(text) => {
                let _ = events.unbounded_send(Event::Listening);
                finish.await.map_err(|_| "Cancelled")?;
                Ok(text)
            }
        }
    }
}

async fn listen(
    source: Source,
    finish: oneshot::Receiver<()>,
    cancelled: oneshot::Receiver<()>,
    events: UnboundedSender<Event>,
) {
    let end = select_biased! {
        _ = cancelled.fuse() => Event::Cancelled,
        result = source.run(finish, &events).fuse() => match result {
            Ok(words) => Event::Review(words),
            Err(message) => Event::Error(message.into()),
        }
    };
    let _ = events.unbounded_send(end);
}

pub fn begin() -> Result<(Session, UnboundedReceiver<Event>), &'static str> {
    if ACTIVE.with_borrow(Weak::upgrade).is_some() {
        return Err("Finish dictation in the other window first.");
    }
    let source = Source::choose()?;
    let (events, incoming) = mpsc::unbounded();
    let (finish, done) = oneshot::channel();
    let (cancel, cancelled) = oneshot::channel();
    let control = Rc::new(Control {
        finish: Cell::new(Some(finish)),
        cancel: Cell::new(Some(cancel)),
    });
    let worker = listen(source, done, cancelled, events);
    std::thread::Builder::new()
        .name("woven-dictation".into())
        .spawn(move || async_io::block_on(worker))
        .map_err(|_| "Dictation could not start.")?;
    ACTIVE.with_borrow_mut(|current| *current = Rc::downgrade(&control));
    Ok((Session(control), incoming))
}

const LIMIT: Duration = Duration::from_secs(55);

#[cfg(test)]
#[path = "dictation/tests.rs"]
mod tests;
