//! The microphone is never opened by an automated check. The native bridge
//! also verifies foreground state immediately before starting the audio tap.
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::{
    cell::RefCell,
    ffi::{CStr, c_char},
    sync::atomic::{AtomicU64, Ordering},
};

unsafe extern "C" {
    fn host_dictation_start(session: u64, callback: extern "C" fn(u64, u8, *const c_char)) -> bool;
    fn host_dictation_end(session: u64, commit: bool);
}

pub enum Event {
    Listening,
    Words(String),
    Review(String),
    Error(String),
    Cancelled,
}
pub struct Session(u64);
struct Ticket {
    session: u64,
    sender: UnboundedSender<Event>,
}
thread_local! {static ACTIVE:RefCell<Option<Ticket>>=const{RefCell::new(None)};}
static SERIAL: AtomicU64 = AtomicU64::new(1);

extern "C" fn delivered(id: u64, kind: u8, text: *const c_char) {
    let text = if text.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let event = match kind {
        0 => Event::Listening,
        1 => Event::Words(text),
        2 if !text.trim().is_empty() => Event::Review(text),
        2 => Event::Error("No speech detected. Your draft is unchanged.".into()),
        3 => Event::Error(text),
        _ => Event::Cancelled,
    };
    notify(id, event);
}
fn notify(id: u64, event: Event) {
    ACTIVE.with_borrow_mut(|current| {
        let Some(slot) = current.as_ref().filter(|s| s.session == id) else {
            return;
        };
        let done = matches!(event, Event::Review(_) | Event::Error(_) | Event::Cancelled);
        let _ = slot.sender.unbounded_send(event);
        if done {
            current.take();
        }
    });
}

pub fn begin() -> Result<(Session, UnboundedReceiver<Event>), &'static str> {
    if ACTIVE.with_borrow(Option::is_some) {
        return Err("Finish dictation in the other window first.");
    }
    let id = SERIAL.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = unbounded();
    ACTIVE.with_borrow_mut(|s| {
        *s = Some(Ticket {
            session: id,
            sender,
        })
    });
    if crate::agents::personal::private_test() {
        #[cfg(not(feature = "prod"))]
        if std::env::var_os("HEADLESS_STAGE_DISPLAY").is_some()
            && std::env::var_os("BROWSER_DRIVE").is_some()
            && let Ok(sample) = std::env::var("BROWSER_DICTATION_SAMPLE")
            && !sample.trim().is_empty()
            && sample.len() <= 1024
        {
            notify(id, Event::Listening);
            notify(id, Event::Words(sample.clone()));
            notify(id, Event::Review(sample));
            return Ok((Session(id), receiver));
        }
        notify(id, Event::Cancelled);
        return Err("Microphone access is disabled during automated checks.");
    }
    if !unsafe { host_dictation_start(id, delivered) } {
        notify(id, Event::Cancelled);
        return Err("Return to an active Woven window to start dictation.");
    }
    Ok((Session(id), receiver))
}
impl Session {
    pub fn finish(&self) {
        if ACTIVE.with_borrow(|slot| slot.as_ref().is_some_and(|s| s.session == self.0)) {
            unsafe {
                host_dictation_end(self.0, true);
            }
        }
    }
}
pub fn cancel() {
    let Some(id) = ACTIVE.with_borrow(|s| s.as_ref().map(|t| t.session)) else {
        return;
    };
    unsafe {
        host_dictation_end(id, false);
    }
    notify(id, Event::Cancelled);
}
impl Drop for Session {
    fn drop(&mut self) {
        if ACTIVE
            .try_with(|active| {
                active
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.session == self.0)
            })
            .unwrap_or(false)
        {
            cancel();
        }
    }
}
