use futures::channel::oneshot;
use std::{
    cell::RefCell,
    sync::atomic::{AtomicU64, Ordering},
};
type Result = std::result::Result<Option<Vec<u8>>, &'static str>;
const FAILED: &str = "Couldn’t open that window image. Try again or choose a saved image.";
const BUSY: &str = "Return to Woven and finish any other window selection first.";
unsafe extern "C" {
    fn host_window_picker_start(
        request: u64,
        callback: extern "C" fn(u64, u8, *const u8, usize),
    ) -> bool;
    fn host_window_picker_cancel(request: u64);
}

static SERIAL: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static ACTIVE: RefCell<Option<(u64,oneshot::Sender<Result>)>>=const{RefCell::new(None)};
}

struct Request(u64);
impl Drop for Request {
    fn drop(&mut self) {
        cancel_request(self.0);
    }
}

fn cancel_request(request: u64) {
    if let Some(reply) = take(request) {
        unsafe {
            host_window_picker_cancel(request);
        }
        let _ = reply.send(Ok(None));
    }
}

pub(crate) fn cancel() {
    let active = ACTIVE.with_borrow(|slot| slot.as_ref().map(|(request, _)| *request));
    if let Some(request) = active {
        cancel_request(request);
    }
}

fn take(request: u64) -> Option<oneshot::Sender<Result>> {
    ACTIVE
        .try_with(|active| {
            let mut slot = active.borrow_mut();
            if slot.as_ref()?.0 != request {
                return None;
            }
            slot.take().map(|(_, reply)| reply)
        })
        .ok()
        .flatten()
}

extern "C" fn delivered(request: u64, status: u8, png: *const u8, length: usize) {
    let Some(reply) = take(request) else {
        return;
    };
    let result = match status {
        0 => Ok(None),
        1 if !png.is_null() && (1..=crate::pastes::MOST_BYTES).contains(&length) => {
            // SAFETY: The native main-queue callback retains the PNG data for the duration of this call.
            Ok(Some(
                unsafe { std::slice::from_raw_parts(png, length) }.to_vec(),
            ))
        }
        2 => Err("The image exceeds 5 MB. Choose a smaller window."),
        _ => Err(FAILED),
    };
    let _ = reply.send(result);
}

pub(crate) async fn pick() -> Result {
    if crate::agents::personal::private_test() {
        return Err("Use a saved test image during automated checks.");
    }
    if ACTIVE.with_borrow(Option::is_some) {
        return Err(BUSY);
    }
    let ticket = Request(SERIAL.fetch_add(1, Ordering::Relaxed));
    let (sender, receiver) = oneshot::channel();
    ACTIVE.with_borrow_mut(|active| *active = Some((ticket.0, sender)));
    if !unsafe { host_window_picker_start(ticket.0, delivered) } {
        return Err(BUSY);
    }
    receiver.await.unwrap_or(Err(FAILED))
}
