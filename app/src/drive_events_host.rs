use std::borrow::Cow;
use std::ffi::{CStr, c_char};

use browser::drive_events::{self, DriveEvent, Layer};

fn text<'a>(text: *const c_char) -> Cow<'a, str> {
    if text.is_null() {
        return Cow::Borrowed("");
    }
    // SAFETY: the host passes a NUL-terminated string that outlives the call.
    unsafe { CStr::from_ptr(text) }.to_string_lossy()
}

#[unsafe(no_mangle)]
pub extern "C" fn ui_drive_step(step: u64) {
    drive_events::set_step(step);
}

#[unsafe(no_mangle)]
pub extern "C" fn ui_drive_event(
    step: u64,
    layer: *const c_char,
    name: *const c_char,
    subject: *const c_char,
    fields: *const *const c_char,
    count: usize,
) {
    if !drive_events::on() {
        return;
    }
    let (Some(layer), Some(event)) = (Layer::named(&text(layer)), DriveEvent::named(&text(name)))
    else {
        return;
    };
    let words: Vec<Cow<str>> = if fields.is_null() {
        Vec::new()
    } else {
        // SAFETY: the host passes `count` string pointers, its keys and values in turn.
        unsafe { std::slice::from_raw_parts(fields, count) }
            .iter()
            .map(|&word| text(word))
            .collect()
    };
    let pairs: Vec<(&str, &str)> = words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[key, value]| (key.as_ref(), value.as_ref()))
        .collect();
    drive_events::send_in(step, layer, event, &text(subject), &pairs);
}
