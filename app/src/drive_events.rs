use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const MOST_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Driver,
    Host,
    Ui,
    Core,
}

impl Layer {
    pub const ALL: [Layer; 4] = [Layer::Driver, Layer::Host, Layer::Ui, Layer::Core];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Driver => "driver",
            Layer::Host => "host",
            Layer::Ui => "ui",
            Layer::Core => "core",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layer| layer.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveEvent {
    StepBegin,
    StepDone,
    StepRefused,
    ShellFullscreen,
    OverlayShown,
    OverlayHidden,
    PageLoaded,
}

impl DriveEvent {
    pub const ALL: [DriveEvent; 7] = [
        DriveEvent::StepBegin,
        DriveEvent::StepDone,
        DriveEvent::StepRefused,
        DriveEvent::ShellFullscreen,
        DriveEvent::OverlayShown,
        DriveEvent::OverlayHidden,
        DriveEvent::PageLoaded,
    ];

    pub fn name(self) -> &'static str {
        match self {
            DriveEvent::StepBegin => "step.begin",
            DriveEvent::StepDone => "step.done",
            DriveEvent::StepRefused => "step.refused",
            DriveEvent::ShellFullscreen => "shell.fullscreen",
            DriveEvent::OverlayShown => "overlay.shown",
            DriveEvent::OverlayHidden => "overlay.hidden",
            DriveEvent::PageLoaded => "page.loaded",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == name)
    }
}

pub struct Channel {
    out: Mutex<Out>,
}

struct Out {
    file: File,
    seq: u64,
    line: Vec<u8>,
}

impl Channel {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            out: Mutex::new(Out {
                file,
                seq: 0,
                line: Vec::with_capacity(MOST_BYTES),
            }),
        })
    }

    pub fn send(
        &self,
        step: u64,
        layer: Layer,
        event: DriveEvent,
        subject: &str,
        fields: &[(&str, &str)],
    ) {
        let mut out = self
            .out
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Out { file, seq, line } = &mut *out;
        *seq += 1;
        line.clear();
        write_line(line, *seq, step, layer, event, subject, fields);
        let _ = file.write(line);
    }
}

pub fn line(
    seq: u64,
    step: u64,
    layer: Layer,
    event: DriveEvent,
    subject: &str,
    fields: &[(&str, &str)],
) -> String {
    let mut line = Vec::new();
    write_line(&mut line, seq, step, layer, event, subject, fields);
    String::from_utf8(line).unwrap_or_default()
}

fn write_line(
    line: &mut Vec<u8>,
    seq: u64,
    step: u64,
    layer: Layer,
    event: DriveEvent,
    subject: &str,
    fields: &[(&str, &str)],
) {
    let _ = write!(line, "{seq} {step} {} {} ", layer.name(), event.name());
    encode(line, if subject.is_empty() { "-" } else { subject });
    for (key, value) in fields {
        line.push(b' ');
        encode(line, key);
        line.push(b'=');
        encode(line, value);
    }
    if line.len() >= MOST_BYTES {
        let mut end = MOST_BYTES - 1;
        if let Some(at) = line[end - 2..end].iter().position(|&byte| byte == b'%') {
            end = end - 2 + at;
        }
        line.truncate(end);
    }
    line.push(b'\n');
}

pub fn encode(line: &mut Vec<u8>, text: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &byte in text.as_bytes() {
        if byte.is_ascii_graphic() && !matches!(byte, b'=' | b'%' | b'\\') {
            line.push(byte);
        } else {
            line.extend_from_slice(&[
                b'%',
                HEX[usize::from(byte >> 4)],
                HEX[usize::from(byte & 15)],
            ]);
        }
    }
}

pub fn events_path(events: Option<OsString>, pid: u32) -> Option<PathBuf> {
    let mut path = events.filter(|events| !events.is_empty())?;
    path.push(format!(".{pid}"));
    Some(path.into())
}

static CHANNEL: OnceLock<Option<Channel>> = OnceLock::new();
static STEP: AtomicU64 = AtomicU64::new(0);

fn channel() -> Option<&'static Channel> {
    CHANNEL
        .get_or_init(|| {
            let path = events_path(std::env::var_os("BROWSER_DRIVE_EVENTS"), std::process::id())?;
            Channel::open(&path).ok()
        })
        .as_ref()
}

pub fn on() -> bool {
    channel().is_some()
}

pub fn step() -> u64 {
    STEP.load(Ordering::Relaxed)
}

pub fn set_step(step: u64) {
    STEP.store(step, Ordering::Relaxed);
}

pub fn send(layer: Layer, event: DriveEvent, subject: &str, fields: &[(&str, &str)]) {
    if let Some(channel) = channel() {
        channel.send(step(), layer, event, subject, fields);
    }
}

pub fn send_in(step: u64, layer: Layer, event: DriveEvent, subject: &str, fields: &[(&str, &str)]) {
    if let Some(channel) = channel() {
        channel.send(step, layer, event, subject, fields);
    }
}

pub fn step_begin(step: u64, command: &str) {
    set_step(step);
    send_in(
        step,
        Layer::Driver,
        DriveEvent::StepBegin,
        "-",
        &[("cmd", command)],
    );
}

pub fn step_done(step: u64, key: &str, focus: &str, active: bool, marked: &str) {
    send_in(
        step,
        Layer::Driver,
        DriveEvent::StepDone,
        "-",
        &[
            ("key", key),
            ("focus", focus),
            ("active", if active { "1" } else { "0" }),
            ("marked", marked),
        ],
    );
}

pub fn step_refused(step: u64) {
    send_in(step, Layer::Driver, DriveEvent::StepRefused, "-", &[]);
}

pub fn shell_full_screen(window: u64, entered: bool) {
    if on() {
        let state = if entered { "in" } else { "out" };
        send(
            Layer::Ui,
            DriveEvent::ShellFullscreen,
            &window.to_string(),
            &[("state", state)],
        );
    }
}

pub fn overlay_shown(name: &str, fields: &[(&str, &str)]) {
    send(Layer::Ui, DriveEvent::OverlayShown, name, fields);
}

pub fn overlay_hidden(name: &str) {
    send(Layer::Ui, DriveEvent::OverlayHidden, name, &[]);
}

pub fn page_loaded(tab: u64, url: Option<&str>) {
    if on() {
        let fields: &[(&str, &str)] = match &url {
            Some(url) => &[("url", url)],
            None => &[],
        };
        send(
            Layer::Core,
            DriveEvent::PageLoaded,
            &tab.to_string(),
            fields,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("drive-events-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn a_line_is_its_fields_in_order() {
        assert_eq!(
            line(
                212,
                31,
                Layer::Driver,
                DriveEvent::StepBegin,
                "-",
                &[("cmd", "key t cmd")]
            ),
            "212 31 driver step.begin - cmd=key%20t%20cmd\n"
        );
        assert_eq!(
            line(
                216,
                31,
                Layer::Driver,
                DriveEvent::StepDone,
                "-",
                &[
                    ("key", "GPUIPanel"),
                    ("focus", "GPUIView"),
                    ("active", "1"),
                    ("marked", "none")
                ]
            ),
            "216 31 driver step.done - key=GPUIPanel focus=GPUIView active=1 marked=none\n"
        );
    }

    #[test]
    fn an_empty_subject_is_a_dash_and_an_empty_value_stays_empty() {
        assert_eq!(
            line(1, 0, Layer::Ui, DriveEvent::StepDone, "", &[("query", "")]),
            "1 0 ui step.done - query=\n"
        );
    }

    #[test]
    fn values_keep_to_one_ascii_word() {
        let mut out = Vec::new();
        encode(&mut out, "a b=c%d\ne\rf\tg\u{7f}é\\h");
        assert_eq!(out, b"a%20b%3Dc%25d%0Ae%0Df%09g%7F%C3%A9%5Ch");
        assert_eq!(
            line(
                3,
                2,
                Layer::Host,
                DriveEvent::StepBegin,
                "command bar",
                &[("k", "x y")]
            ),
            "3 2 host step.begin command%20bar k=x%20y\n"
        );
    }

    #[test]
    fn a_long_line_is_cut_to_the_most_one_write_holds() {
        let long = "x".repeat(2000);
        let cut = line(
            1,
            1,
            Layer::Driver,
            DriveEvent::StepBegin,
            "-",
            &[("cmd", &long)],
        );
        assert_eq!(cut.len(), MOST_BYTES);
        assert!(cut.ends_with("x\n"));
        assert_eq!(cut.matches('\n').count(), 1);
    }

    #[test]
    fn a_cut_never_splits_an_escape() {
        for pad in 0..4 {
            let value = format!("{}{}", "x".repeat(pad), " ".repeat(400));
            let cut = line(
                1,
                1,
                Layer::Driver,
                DriveEvent::StepBegin,
                "-",
                &[("cmd", &value)],
            );
            assert!(cut.len() <= MOST_BYTES);
            let body = cut.trim_end_matches('\n');
            let last = body.rfind('%').unwrap();
            assert_eq!(&body[last..], "%20", "{body:?}");
        }
    }

    #[test]
    fn layers_and_events_name_themselves_both_ways() {
        for layer in Layer::ALL {
            assert_eq!(Layer::named(layer.name()), Some(layer));
        }
        for event in DriveEvent::ALL {
            assert_eq!(DriveEvent::named(event.name()), Some(event));
        }
        assert_eq!(DriveEvent::named("step.nope"), None);
        assert_eq!(Layer::named("page"), None);
    }

    #[test]
    fn nothing_opens_unless_the_file_is_named() {
        assert_eq!(events_path(None, 7), None);
        assert_eq!(events_path(Some(OsString::new()), 7), None);
        assert_eq!(
            events_path(Some(OsString::from("/tmp/events-run")), 7),
            Some(PathBuf::from("/tmp/events-run.7"))
        );
    }

    #[test]
    fn the_shell_the_overlays_and_the_core_name_their_events() {
        assert_eq!(
            line(
                5,
                4,
                Layer::Ui,
                DriveEvent::ShellFullscreen,
                "3",
                &[("state", "in")]
            ),
            "5 4 ui shell.fullscreen 3 state=in\n"
        );
        assert_eq!(
            line(
                6,
                4,
                Layer::Ui,
                DriveEvent::OverlayShown,
                "command-bar",
                &[("window", "3"), ("placement", "Address")]
            ),
            "6 4 ui overlay.shown command-bar window=3 placement=Address\n"
        );
        assert_eq!(
            line(
                7,
                5,
                Layer::Ui,
                DriveEvent::OverlayHidden,
                "command-bar",
                &[]
            ),
            "7 5 ui overlay.hidden command-bar\n"
        );
        assert_eq!(
            line(
                8,
                5,
                Layer::Core,
                DriveEvent::PageLoaded,
                "12",
                &[("url", "https://a.test/b c")]
            ),
            "8 5 core page.loaded 12 url=https://a.test/b%20c\n"
        );
    }

    #[test]
    fn seq_counts_up_in_the_files_order_and_step_is_the_senders() {
        let path = scratch("order");
        let channel = Channel::open(&path).unwrap();
        channel.send(
            0,
            Layer::Driver,
            DriveEvent::StepBegin,
            "-",
            &[("cmd", "state")],
        );
        channel.send(1, Layer::Driver, DriveEvent::StepDone, "-", &[]);
        channel.send(1, Layer::Driver, DriveEvent::StepRefused, "-", &[]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "1 0 driver step.begin - cmd=state\n2 1 driver step.done -\n3 1 driver step.refused -\n"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_reopened_file_keeps_what_it_had() {
        let path = scratch("append");
        Channel::open(&path)
            .unwrap()
            .send(1, Layer::Driver, DriveEvent::StepDone, "-", &[]);
        Channel::open(&path)
            .unwrap()
            .send(2, Layer::Driver, DriveEvent::StepDone, "-", &[]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "1 1 driver step.done -\n1 2 driver step.done -\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn threads_sending_at_once_leave_whole_lines_in_seq_order() {
        let path = scratch("threads");
        let channel = Arc::new(Channel::open(&path).unwrap());
        let long = "y ".repeat(300);
        let threads: Vec<_> = (0..8)
            .map(|thread| {
                let channel = channel.clone();
                let long = long.clone();
                std::thread::spawn(move || {
                    let subject = thread.to_string();
                    for _ in 0..200 {
                        channel.send(
                            1,
                            Layer::Ui,
                            DriveEvent::StepDone,
                            &subject,
                            &[("v", &long)],
                        );
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 8 * 200);
        for (at, each) in lines.iter().enumerate() {
            let fields: Vec<&str> = each.split(' ').collect();
            assert_eq!(fields[0], (at + 1).to_string());
            assert_eq!(&fields[1..4], ["1", "ui", "step.done"]);
            assert!(fields[5].starts_with("v=y%20y%20"));
            assert!(each.len() < MOST_BYTES);
        }
        let _ = std::fs::remove_file(&path);
    }
}
