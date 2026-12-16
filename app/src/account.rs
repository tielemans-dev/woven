use std::time::Duration;

use gpui::{App, ClipboardItem, Global, SharedString, Window};

use crate::dialog::{Question, Return, Tone};

pub const WORDS_KEPT: Duration = Duration::from_secs(90);
pub const SECRET_HINT: &str = "x-kde-passwordManagerHint";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    SignedOut,
    SigningIn,
    FirstDevice,
    NeedsSecret,
    Pairing,
    On,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    WrongWords,
    Declined,
    Expired,
    Removed,
    Server,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct State {
    pub status: Status,
    pub problem: Option<Problem>,
    pub server: SharedString,
    pub default_server: bool,
    pub email: SharedString,
    pub code: SharedString,
    pub settings: bool,
    pub extensions: bool,
    pub google: bool,
    pub google_email: SharedString,
    pub google_remove_failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Settings,
    Extensions,
}

#[derive(Default)]
pub struct Synced(pub State);

impl Global for Synced {}

pub fn synced(cx: &App) -> State {
    cx.try_global::<Synced>()
        .map(|synced| synced.0.clone())
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    Offline,
    ServerError,
    Refused { kind: Kind, count: u32 },
    SignIn,
    Throttled,
    Stopped,
    Update,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Spaces,
    Bookmarks,
    Passwords,
    OpenTabs,
    Settings,
    Extensions,
    Other,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Activity {
    pub synced: SharedString,
    pub trouble: Option<Trouble>,
    pub since: SharedString,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    pub id: SharedString,
    pub name: SharedString,
    pub os: SharedString,
    pub current: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pairing {
    pub id: SharedString,
    pub name: SharedString,
    pub os: SharedString,
    pub code: SharedString,
    pub asked: SharedString,
    pub signed_in: SharedString,
}

pub trait Host {
    fn set_server(&self, server: &str) -> bool;
    fn sign_in(&self);
    fn sign_in_google(&self);
    fn read_google(&self);
    fn remove_google(&self);
    fn cancel(&self);
    fn sign_out(&self);
    fn recovery_words(&self) -> String;
    fn enter_recovery_words(&self, words: &str) -> bool;
    fn start_over(&self);
    fn request_pairing(&self);
    fn read_devices(&self);
    fn remove_device(&self, id: &str);
    fn choose(&self, what: Choice, on: bool);
    fn activity(&self) -> Activity;
    fn open_sync_details(&self, cx: &mut App);
    fn delete_account(&self);
    fn copy_secret(&self, text: &str, kept: Duration, cx: &mut App);
    fn confirm(
        &self,
        message: String,
        detail: String,
        action: &'static str,
        on_return: Return,
        confirmed: Box<dyn FnOnce(&mut App)>,
        window: &mut Window,
        cx: &mut App,
    );
}

pub fn copy_for(text: &str, kept: Duration, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
        text.to_owned(),
        SECRET_HINT.to_owned(),
    ));
    let text = text.to_owned();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(kept).await;
        cx.update(|cx| {
            if crate::clipboard::holds_own(cx, &text) {
                cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
            }
        });
    })
    .detach();
}

pub fn grouped(code: &str) -> String {
    match code.len() == 6 && code.is_ascii() {
        true => format!("{}\u{a0}{}", &code[..3], &code[3..]),
        false => code.to_owned(),
    }
}

pub fn pairing_question(pairing: &Pairing) -> Question {
    let name = given(&pairing.name);
    let said = match (name.is_empty(), given(&pairing.os)) {
        (true, os) if os.is_empty() => String::new(),
        (true, os) => format!("It says it runs {os}, which nothing checks. "),
        (false, os) if os.is_empty() => format!("It calls itself “{name}”, which nothing checks. "),
        (false, os) => format!("It calls itself “{name}” on {os}, which nothing checks. "),
    };
    let code = grouped(&pairing.code);
    let signed_in = match pairing.signed_in.is_empty() {
        true => String::new(),
        false => format!("It signed in to your account {}. ", pairing.signed_in),
    };
    Question {
        choice: None,
        icon: None,
        message: format!("Add the device that asked at {}?", pairing.asked).into(),
        detail: format!("{signed_in}{said}Add it only if the device in front of you shows {code}.")
            .into(),
        list: Vec::new(),
        action: "Add".into(),
        cancel: "Not me".into(),
        tone: Tone::Accent,
        also: None,
        fields: Vec::new(),
        check: None,
        on_return: Return::Cancel,
    }
}

pub(crate) fn given(text: &str) -> String {
    const LONGEST: usize = 40;
    let line: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() > LONGEST {
        true => format!("{}…", line.chars().take(LONGEST - 1).collect::<String>()),
        false => line,
    }
}

pub fn since(past: f64) -> String {
    let minutes = (past / 60_000.).floor().max(0.) as u64;
    let (count, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..2880 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

pub fn synced_when(at: f64, day_starts: [f64; 4]) -> String {
    if at <= 0. {
        return String::new();
    }
    let [today, yesterday, ..] = day_starts;
    if at >= today {
        format!("at {}", clock(at, today))
    } else if at >= yesterday {
        format!("yesterday at {}", clock(at, yesterday))
    } else {
        let days = ((yesterday - at) / 86_400_000.).floor() as u64 + 2;
        format!("{days} days ago")
    }
}

pub fn since_when(at: f64, day_starts: [f64; 4]) -> String {
    let when = synced_when(at, day_starts);
    match when.strip_suffix(" ago") {
        Some(days) => format!("for {days}"),
        None if when.is_empty() => when,
        None => format!("since {}", when.strip_prefix("at ").unwrap_or(&when)),
    }
}

pub fn clock(at: f64, today: f64) -> String {
    let minutes = ((at - today) / 60_000.).floor().rem_euclid(24. * 60.) as u32;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
