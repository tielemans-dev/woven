mod access;
pub use woven_agents::bridge;
pub use woven_agents::cli;
pub use woven_agents::clients;
pub use woven_agents::codex;
pub use woven_agents::command;
pub use woven_agents::fence;
mod file_calls;
pub use woven_agents::files;
pub mod folders;
pub use held::HeldPage;
pub use woven_agents::held;
mod helpers;
pub use woven_agents::install;
pub mod keep;
pub mod kept;
mod lines;
pub use woven_agents::model;
pub use woven_agents::notes;
pub use woven_agents::page;
pub use woven_agents::picture;
#[cfg(windows)]
pub use woven_agents::pipe;
mod point;
pub mod profiles;
pub mod provider;
pub use woven_agents::ready;
pub use woven_agents::request;
pub use woven_agents::runner;
pub use woven_agents::saved_read;
pub mod scripts;
pub mod sensitive;
pub use woven_agents::server;
pub mod sign_in;
pub use woven_agents::skill;
pub mod task;
pub use woven_agents::tier;
pub use woven_agents::tools;
pub use woven_agents::turns;
pub use woven_agents::wall;
mod your_tabs;

pub use woven_agents::{
    Call, Event, STOPPED, TabInfo, ToolResult, address, is_task, is_task_id, old_server_name,
    server_name, strand_parent,
};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use std::time::{Instant, SystemTime};

use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, Global, SharedString, Task};
use serde_json::{Value, json};

use crate::product::PRODUCT;
use crate::shell::DialogKind;
use crate::sort_by_site;

pub use clients::{Client, Clients, Entry, System};

pub const SAVED: &str = "Agents";

pub fn asked_again(saved: &str) -> Option<String> {
    let mut saved: Value = serde_json::from_str(saved).ok()?;
    for agent in saved.get_mut("agents")?.as_array_mut()? {
        if let Some(agent) = agent.as_object_mut() {
            agent.remove("name");
        }
    }
    Some(saved.to_string())
}

thread_local! {
    static IN_PAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn pressing_key() -> bool {
    IN_PAGE.get()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PageAction {
    Snapshot,
    Click,
    Type,
    TypeSubmit,
    Key,
    ScrollDown,
    ScrollUp,
    ScrollTo,
    Back,
    Forward,
    Screenshot,
    Quiet,
    Select,
    FileField,
    Hit,
    ClickAt,
    TypeAt,
    TypeAtSubmit,
    Drag,
}

#[derive(Clone, Debug, PartialEq)]
struct FileField {
    id: u64,
    label: String,
    many: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Closed {
    Closed,
    Refused,
    Pinned,
    Asks,
    Pending,
    Stays,
    Returned,
}

struct Closing {
    agent: String,
    connection: u64,
    call: u64,
    discard: bool,
    site: String,
    reply: mpsc::Sender<ToolResult>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Question {
    pub id: u64,
    pub agent: SharedString,
    pub from: SharedString,
    pub why: SharedString,
    pub tab: u64,
    pub back: bool,
    pub step: Step,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Step {
    #[default]
    HandOff,
    SignIn,
    Files {
        many: bool,
    },
    Back,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub agent: SharedString,
    pub name: SharedString,
    pub space: u64,
    pub doing: SharedString,
    pub held: Vec<(u64, SharedString)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskSpace {
    ProfileOf(u64),
    PrivateSessionOf(u64),
}

impl TaskSpace {
    pub fn of(home: u64, private: bool) -> TaskSpace {
        match private {
            true => TaskSpace::PrivateSessionOf(home),
            false => TaskSpace::ProfileOf(home),
        }
    }
}

pub trait Browser {
    fn agent_spaces(&self, agent: &str) -> Vec<u64>;
    fn agent_space(&self, agent: &str) -> u64 {
        self.agent_spaces(agent).first().copied().unwrap_or(0)
    }
    fn agent_space_in(&self, agent: &str, profile: &str) -> u64 {
        (self.agent_spaces(agent).into_iter())
            .find(|&space| self.space_profile(space) == profile)
            .unwrap_or(0)
    }
    fn make_agent_space(&self, agent: &str, name: &str, profile: u64, cx: &mut App) -> u64;
    fn profiles(&self) -> Vec<profiles::Profile>;
    fn pick_profile(&self, profiles: &[u64], url: &str, request: u64);
    fn front_space(&self) -> u64;
    fn is_default_browser(&self) -> bool;
    fn space_tabs(&self, space: u64, cx: &App) -> Vec<TabInfo>;
    fn space_tab_ids(&self, space: u64, cx: &App) -> Vec<u64> {
        self.space_tabs(space, cx)
            .into_iter()
            .map(|tab| tab.id)
            .collect()
    }
    fn agent_tabs(&self, agent: &str, cx: &App) -> Vec<TabInfo>;
    fn tab(&self, tab: u64, cx: &App) -> TabInfo;
    fn off_limits(&self, tab: u64, cx: &App) -> Option<&'static str> {
        off_limits(&self.tab(tab, cx).url, "")
    }
    fn space_of(&self, tab: u64, cx: &App) -> u64;
    fn may_act(
        &self,
        agent: &str,
        tab: u64,
        action: &str,
        cx: &mut App,
    ) -> Result<(), (Failure, String)>;
    fn read_text(&self, tab: u64, request: u64);
    fn page_log(&self, agent: &str, tab: u64) -> (String, bool);
    fn disconnected(&self, agent: &str, cx: &mut App);
    fn open_tab(&self, agent: &str, profile: u64, url: &str, cx: &mut App) -> u64;
    fn navigate(&self, agent: &str, tab: u64, url: &str, cx: &mut App) -> bool;
    fn page(
        &self,
        agent: &str,
        tab: u64,
        request: u64,
        action: PageAction,
        element: i64,
        text: &str,
    );
    fn url_for(&self, text: &str) -> Option<String>;
    fn search_url(&self, space: u64, words: &str) -> Option<String>;
    fn hand_off(&self, agent: &str, tab: u64) -> bool;
    fn hand_back(&self, tab: u64) -> bool;
    fn close_tab(&self, agent: &str, tab: u64, discard: bool, cx: &mut App) -> Closed;
    fn archive_handed(&self, agent: &str, tab: u64, discard: bool, cx: &mut App) -> Closed;
    fn close_user_tab(&self, tab: u64, cx: &mut App);
    fn answer_download(&self, download: u64, keep: bool);
    fn file_field_drop(&self, field: u64);
    fn file_field_put(&self, field: u64, paths: &[std::path::PathBuf]) -> bool;
    fn pdf_read(&self, bytes: &[u8], first: usize, count: usize) -> u64;
    fn set_pinned(&self, tab: u64, pinned: bool, cx: &mut App);
    fn remove_pinned(&self, tab: u64, cx: &mut App);
    fn split(&self, tab: u64, cx: &App) -> Vec<u64>;
    fn move_today(&self, tab: u64, index: usize, cx: &mut App);
    fn url_site(&self, url: &str) -> Option<String>;
    fn split_with(&self, tab: u64, with: u64, cx: &mut App) -> bool;
    fn separate(&self, tab: u64, cx: &mut App);
    fn set_muted(&self, tab: u64, muted: bool);
    fn pause_media(&self, agent: &str);
    fn make_task_space(&self, agent: &str, name: &str, from: TaskSpace, cx: &mut App) -> u64;
    fn delete_space(&self, space: u64, cx: &mut App);
    fn task_spaces(&self) -> Vec<u64>;
    fn move_tab(&self, tab: u64, space: u64, cx: &mut App);
    fn shows(&self, tab: u64, space: u64, cx: &App) -> bool;
    fn give_tab(&self, tab: u64, space: u64, cx: &mut App) -> bool;
    fn may_be_given(&self, tab: u64, cx: &App) -> bool;
    fn return_tab(&self, tab: u64, cx: &mut App) -> bool;
    fn put_in_today_folder(&self, tab: u64, with: &[u64], name: &str, cx: &mut App) -> bool;
    fn in_use(&self, tab: u64, cx: &App) -> bool;
    fn user_space(&self, like: u64) -> u64;
    fn space_profile(&self, space: u64) -> String;
    fn profile_space(&self, profile: &str) -> u64;
    fn has_profile(&self, profile: &str) -> bool;
    fn private_space(&self, space: u64) -> bool;
    fn user_spaces(&self, profile: &str) -> Vec<u64>;
    fn posted(&self, tab: u64, cx: &App) -> bool;
    fn request(&self, agent: &str, tab: u64, request: u64, sent: &request::Request);
    fn read(&self, profile: u64, read: u64, url: &str, max_bytes: usize, timeout_ms: i64);
    fn open_sign_in(&self, url: &str, title: &str, cx: &mut App) -> Option<(u64, u64)>;
    fn close_sign_in(&self, tab: u64, window: u64, cx: &mut App);
}

type ReadDone = Box<dyn FnOnce(saved_read::Answer, &mut Context<Agents>)>;

struct Act {
    agent: String,
    connection: u64,
    call: u64,
    action: &'static str,
    searched: bool,
    strand: String,
    tab: u64,
    url: String,
    page: PageAction,
    element: i64,
    text: String,
    note: String,
    show: Show,
    field: String,
    what: String,
    asks: String,
    download: u64,
    started_in: u64,
    file: Option<FileField>,
    give: Vec<String>,
    requests: Vec<request::Request>,
    wait: Option<WaitText>,
    did: Option<Did>,
    fenced: Fenced,
    reply: mpsc::Sender<ToolResult>,
}

impl Act {
    fn say(&mut self, host: &str, words: impl Fn(&str) -> String) {
        self.what = words(&format!(" on {host}"));
        self.asks = words("");
    }

    fn page(&self) -> u64 {
        self.tab.max(self.started_in)
    }
}

enum Fenced {
    No,
    Open(String),
    Came(String, Box<Call>),
}

struct Cleared {
    entry: String,
    from: String,
    arrived: bool,
}

pub struct Download {
    pub agent: String,
    pub tab: u64,
    pub request: u64,
    pub id: u64,
    pub name: String,
    pub url: String,
    pub tab_empty: bool,
}

pub enum DownloadEnd {
    Done {
        name: String,
        bytes: i64,
        path: String,
    },
    Failed,
    Cancelled,
}

struct Downloading {
    agent: String,
    connection: u64,
    name: String,
    reply: mpsc::Sender<ToolResult>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Did {
    Order,
    Message,
}

impl Did {
    fn of(why: &str) -> Option<Did> {
        match why {
            page::ORDER => Some(Did::Order),
            page::SENDS => Some(Did::Message),
            _ => None,
        }
    }
}

struct Reading {
    agent: String,
    connection: u64,
    entry: u64,
    tab: u64,
    reply: mpsc::Sender<ToolResult>,
    note: String,
    from: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Show {
    Changes,
    Full,
    Nothing,
    Element(i64),
    Text,
}

impl Show {
    fn argument(arguments: &Value) -> Result<Show, String> {
        match arguments.get("outline") {
            None | Some(Value::Null) => Ok(Show::Changes),
            Some(Value::String(show)) if show == "changes" => Ok(Show::Changes),
            Some(Value::String(show)) if show == "full" => Ok(Show::Full),
            Some(Value::String(show)) if show == "none" => Ok(Show::Nothing),
            Some(_) => Err("outline is changes, full or none.".into()),
        }
    }

    fn whole(self) -> Show {
        match self {
            Show::Nothing | Show::Text => self,
            _ => Show::Full,
        }
    }

    fn answer(arguments: &Value) -> Result<Show, String> {
        match arguments.get("answer") {
            None | Some(Value::Null) => Show::argument(arguments),
            Some(Value::String(show)) if show == "outline" => Ok(Show::Full),
            Some(Value::String(show)) if show == "text" => Ok(Show::Text),
            Some(Value::String(show)) if show == "none" => Ok(Show::Nothing),
            Some(_) => Err("answer is outline, text or none.".into()),
        }
    }
}

struct Acting {
    agent: String,
    connection: u64,
    call: u64,
    did: Option<Did>,
    tab: u64,
    element: i64,
    note: String,
    show: Show,
    opened: bool,
    field: String,
    reply: mpsc::Sender<ToolResult>,
    opened_tabs: Vec<u64>,
    wait: Option<WaitText>,
    entry: u64,
    clicked: bool,
    searched: bool,
    stale: bool,
}

struct WaitText {
    text: String,
    seconds: f64,
    until: Option<Instant>,
}

struct Sending {
    agent: String,
    connection: u64,
    call: u64,
    tab: u64,
    answered: bool,
    sent: Option<request::Request>,
    left: std::collections::VecDeque<request::Request>,
    answers: Vec<String>,
    shown: usize,
    hidden: usize,
    signs_in: bool,
    reply: mpsc::Sender<ToolResult>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub at: SystemTime,
    pub agent: SharedString,
    pub connection: u64,
    pub action: SharedString,
    pub site: SharedString,
    pub target: SharedString,
    pub refused: SharedString,
    pub steps: Vec<Activity>,
    pub by: SharedString,
    pub id: u64,
    pub url: SharedString,
    pub sent: Vec<request::Sent>,
    pub said: SharedString,
    pub tier: SharedString,
    pub notes: SharedString,
    pub strand: SharedString,
    pub opened_in: Option<profiles::OpenedIn>,
    pub call: u64,
    pub failed: Option<SharedString>,
}

static NEXT_ENTRY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn entry_id() -> u64 {
    NEXT_ENTRY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn stepping_key(agent: &str, call: u64) -> (String, u64) {
    (strand_parent(agent).unwrap_or(agent).to_string(), call)
}

pub fn next_entry_id() -> u64 {
    NEXT_ENTRY.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Debug)]
pub struct Agent {
    pub client: Client,
    token: String,
    stale: bool,
}

pub fn task_answers(cli: runner::Cli) -> String {
    format!("{}-tasks", cli.id())
}

fn session_connection(agent: &str, connection: u64) -> u64 {
    match Client::from_id(agent) {
        _ if in_conversation(connection) => connection,
        Some(Client::Command) | None => 0,
        Some(_) => connection,
    }
}

fn in_conversation(connection: u64) -> bool {
    connection >= server::CONVERSATIONS
}

const LOG_LENGTH: usize = 1000;

pub struct Agents {
    browser: Rc<dyn Browser>,
    clients: Arc<dyn Clients>,
    path: Option<PathBuf>,
    socket: PathBuf,
    bridge: Vec<String>,
    switches: server::Switches,
    agents: Vec<Agent>,
    tokens: server::Tokens,
    server: Option<(server::Server, Task<()>)>,
    trouble: Option<SharedString>,
    found: Vec<Client>,
    command_searched: bool,
    connecting: Option<Client>,
    queued: Vec<Client>,
    unwanted: Vec<Client>,
    outside_on_landing: Vec<Client>,
    failed: Vec<(Client, SharedString)>,
    skills: skill::Shared,
    skills_shown: (u64, Vec<(skill::Kept, skill::Place)>),
    live: HashSet<String>,
    log: Vec<Activity>,
    in_flight: InFlight,
    ctx: CallCtx,
    next_request: u64,
    current: HashMap<(String, u64), u64>,
    opened: HashSet<u64>,
    loading_late: HashMap<u64, (String, u64)>,
    gone: HashMap<u64, (String, Gone)>,
    saved_reading: HashMap<u64, ReadDone>,
    uploads: u64,
    refs: HashMap<u64, page::Refs>,
    outlines: HashMap<u64, page::Outline>,
    had: HashMap<u64, (String, page::Outline)>,
    noted: notes::Given,
    notes_off: bool,
    notify: crate::needs_you::Notify,
    goes_in_now: bool,
    sound: bool,
    folders: folders::Folders,
    logged: u64,
    grants: HashMap<String, HashMap<String, bool>>,
    fenced: BTreeMap<String, Vec<String>>,
    legacy_fenced: Option<Vec<String>>,
    sensitive: sensitive::Sensitive,
    cleared: HashMap<u64, Cleared>,
    doing: HashMap<String, SharedString>,
    stepping_from: HashMap<(String, u64), (u64, u64)>,
    held: HashMap<u64, Held>,
    in_field: HashSet<u64>,
    unkept: kept::unkept::Unkept,
    dialogs: HashMap<u64, (DialogKind, String)>,
    signed_in: HashSet<u64>,
    tasks: task::Tasks,
    pins: HashMap<u64, String>,
    scripts: bool,
    script_event: u64,
    profiles: profiles::Profiles,
}

#[derive(Default)]
struct InFlight {
    reading: HashMap<u64, Reading>,
    closing: HashMap<u64, Vec<Closing>>,
    acting: HashMap<u64, Acting>,
    describing: HashMap<u64, Act>,
    pointing: HashMap<u64, point::Pointing>,
    sending: HashMap<u64, Sending>,
    pdf_reading: HashMap<u64, file_calls::PdfReading>,
    putting: HashMap<u64, file_calls::Putting>,
    downloading: HashMap<u64, Downloading>,
    runs: Vec<Run>,
    typing: Vec<(Option<String>, Call)>,
}

#[derive(Clone, Copy)]
struct Of<'a> {
    agent: &'a str,
    connection: u64,
    tab: Option<u64>,
}

impl<'a> Of<'a> {
    fn on(agent: &'a str, connection: u64, tab: u64) -> Self {
        Of {
            agent,
            connection,
            tab: Some(tab),
        }
    }

    fn by(agent: &'a str, connection: u64) -> Self {
        Of {
            agent,
            connection,
            tab: None,
        }
    }
}

impl InFlight {
    fn cancel(&mut self, which: impl Fn(Of) -> bool) -> Cancelled {
        let InFlight {
            reading,
            closing,
            acting,
            describing,
            pointing,
            sending,
            pdf_reading,
            putting,
            downloading,
            runs,
            typing,
        } = self;
        let mut replies = Vec::new();
        let gone = reading.extract_if(|_, it| which(Of::on(&it.agent, it.connection, it.tab)));
        replies.extend(gone.map(|(_, it)| it.reply));
        for (&tab, each) in closing.iter_mut() {
            let gone = each.extract_if(.., |it| which(Of::on(&it.agent, it.connection, tab)));
            replies.extend(gone.map(|it| it.reply));
        }
        closing.retain(|_, each| !each.is_empty());
        let gone = acting.extract_if(|_, it| which(Of::on(&it.agent, it.connection, it.tab)));
        replies.extend(gone.map(|(_, it)| it.reply));
        let gone = describing.extract_if(|_, it| which(Of::on(&it.agent, it.connection, it.tab)));
        replies.extend(gone.map(|(_, it)| it.reply));
        let gone = pointing.extract_if(|_, it| which(Of::on(&it.agent, it.connection, it.tab)));
        replies.extend(gone.map(|(_, it)| it.reply));
        let gone = sending.extract_if(|_, it| which(Of::on(&it.agent, it.connection, it.tab)));
        replies.extend(gone.map(|(_, it)| it.reply));
        let gone = pdf_reading.extract_if(|_, it| which(Of::by(&it.agent, it.connection)));
        replies.extend(gone.map(|(_, it)| it.reply));
        let gone =
            putting.extract_if(|_, it| which(Of::on(&it.act.agent, it.act.connection, it.act.tab)));
        for (_, it) in gone {
            #[cfg(unix)]
            files::give::forget(&it.into);
            replies.push(it.act.reply);
        }
        let gone = downloading.extract_if(|_, it| which(Of::by(&it.agent, it.connection)));
        replies.extend(gone.map(|(_, it)| it.reply));
        let gone = runs.extract_if(.., |it| which(Of::on(&it.agent, it.connection, it.tab)));
        replies.extend(gone.map(|it| it.reply));
        let mut typed = Vec::new();
        for (_, it) in typing.extract_if(.., |(_, it)| which(Of::by(&it.agent, it.connection))) {
            typed.push((it.agent, it.id));
            replies.push(it.reply);
        }
        Cancelled { replies, typed }
    }
}

struct Cancelled {
    replies: Vec<mpsc::Sender<ToolResult>>,
    typed: Vec<(String, u64)>,
}

#[derive(Default)]
struct CallCtx {
    strand: Option<String>,
    call: u64,
    searched: bool,
    stepping: Option<(String, u64)>,
}

struct Run {
    agent: String,
    connection: u64,
    call: u64,
    tab: u64,
    steps: std::collections::VecDeque<Value>,
    done: Vec<String>,
    step: mpsc::Receiver<ToolResult>,
    reply: mpsc::Sender<ToolResult>,
    wait: Option<Wait>,
    show: Show,
}

impl Run {
    fn show_now(&self) -> Show {
        match self.steps.is_empty() {
            true => self.show,
            false => Show::Nothing,
        }
    }
}

struct Wait {
    id: u64,
    what: WaitFor,
    check: bool,
    seconds: f64,
    started: Instant,
    until: Instant,
    look: Option<mpsc::Sender<ToolResult>>,
    timer: Option<Task<()>>,
    entry: u64,
}

enum WaitFor {
    Time,
    Shows(String),
    Goes(String),
    Quiet,
}

const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOOK_MOST: Duration = Duration::from_secs(5);

const NO_TAB: &str = "You have no tab open yet. Open one with open_tab.";

const CORE_GONE: &str = "The element isn't on the page any more";
const GONE: &str = "Not done: that element isn't on the page any more. The outline below is the \
     page now: use its refs.";
const BUSY: &str = "The page was still busy after 5 s, so it may change yet.";
const REQUESTS: &str = "The page held still, with requests it made still open after 5 s.";

const COLOR_SHUT: &str = "This color field can't be set by a click or by typing. If it has to be \
     set, hand the tab to the user with hand_off.";

fn unsaved_words(edits: kept::unkept::Edits) -> String {
    let mut why = String::from("its page asks before it's left, as it may have unsaved changes");
    if let Some(entered) = edits.agent {
        why.push_str(&match entered {
            [] => "; you pressed a key in it".to_string(),
            fields => format!("; you typed or chose in {}", fields.join(", ")),
        });
    }
    if edits.user {
        why.push_str("; the user had this tab, so what's unsaved may be theirs");
    }
    why
}

fn shut_line(field: &str) -> Option<&'static str> {
    match field {
        "select" => Some("A click doesn't open this list. Use select with the option's text."),
        "date_time" => {
            Some("A click doesn't open a calendar here. Type the date or time into the field.")
        }
        "color" => Some(COLOR_SHUT),
        _ => None,
    }
}

enum Waiter {
    Call(mpsc::Sender<ToolResult>),
    Thread,
}

struct Held {
    agent: String,
    connection: u64,
    call: u64,
    why: String,
    question: u64,
    back: Option<String>,
    reply: Option<Waiter>,
    timer: Option<Task<()>>,
    step: Step,
}

impl Held {
    fn life(&self) -> held::Life {
        match (&self.reply, &self.back) {
            (None, _) => held::Life::Held,
            (Some(_), None) => held::Life::HandedOff,
            (Some(_), Some(_)) => held::Life::Asked,
        }
    }
}

pub struct GlobalAgents(pub Entity<Agents>);

impl Global for GlobalAgents {}

pub fn global(cx: &App) -> Option<Entity<Agents>> {
    cx.try_global::<GlobalAgents>()
        .map(|agents| agents.0.clone())
}

impl Agents {
    pub fn new(
        browser: Rc<dyn Browser>,
        clients: Arc<dyn Clients>,
        path: Option<PathBuf>,
        socket: PathBuf,
        bridge: Vec<String>,
    ) -> Self {
        let dir = path
            .as_ref()
            .and_then(|path| path.parent())
            .map(PathBuf::from);
        Agents {
            browser,
            clients,
            path,
            socket,
            bridge,
            switches: server::Switches::default(),
            agents: Vec::new(),
            tokens: Arc::default(),
            server: None,
            trouble: None,
            found: Vec::new(),
            command_searched: true,
            connecting: None,
            queued: Vec::new(),
            unwanted: Vec::new(),
            outside_on_landing: Vec::new(),
            failed: Vec::new(),
            skills: skill::Shared::default(),
            skills_shown: (0, Vec::new()),
            live: HashSet::new(),
            log: Vec::new(),
            in_flight: InFlight::default(),
            ctx: CallCtx::default(),
            next_request: 1,
            current: HashMap::new(),
            opened: HashSet::new(),
            loading_late: HashMap::new(),
            gone: HashMap::new(),
            saved_reading: HashMap::new(),
            uploads: 0,
            refs: HashMap::new(),
            outlines: HashMap::new(),
            had: HashMap::new(),
            noted: notes::Given::default(),
            notes_off: false,
            notify: Default::default(),
            goes_in_now: false,
            sound: false,
            folders: folders::Folders::default(),
            logged: 0,
            grants: HashMap::new(),
            fenced: BTreeMap::new(),
            legacy_fenced: None,
            sensitive: sensitive::Sensitive::default(),
            cleared: HashMap::new(),
            doing: HashMap::new(),
            stepping_from: HashMap::new(),
            pins: HashMap::new(),
            held: HashMap::new(),
            in_field: HashSet::new(),
            unkept: Default::default(),
            dialogs: HashMap::new(),
            signed_in: HashSet::new(),
            tasks: {
                let mut tasks = task::Tasks::default();
                tasks.dir = dir;
                tasks
            },
            scripts: false,
            script_event: 0,
            profiles: Default::default(),
        }
    }

    pub fn load(&mut self, saved: &str, cx: &mut Context<Self>) {
        #[cfg(unix)]
        if self.tasks.dir.is_some() {
            let uploads = self.tasks_dir().join("Uploads");
            (cx.background_executor())
                .spawn(async move { files::give::forget(&uploads) })
                .detach();
        }
        let saved: Value = serde_json::from_str(saved).unwrap_or_default();
        let agents = saved
            .get("agents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.agents = (agents.iter())
            .filter_map(|agent| {
                let client = Client::from_id(agent.get("client")?.as_str()?)?;
                let token = agent.get("token")?.as_str()?.to_string();
                let stale = agent.get("name").and_then(Value::as_str) != Some(PRODUCT);
                Some(Agent {
                    client,
                    token,
                    stale,
                })
            })
            .collect();
        self.tokens_changed();
        let grants = saved
            .get("grants")
            .and_then(Value::as_object)
            .into_iter()
            .flatten();
        self.grants = (grants.filter_map(|(agent, sites)| {
            let sites = (sites.as_object()?.iter())
                .filter_map(|(site, grant)| match grant.as_str()? {
                    "always" => Some((site.clone(), true)),
                    "never" => Some((site.clone(), false)),
                    _ => None,
                })
                .collect();
            Some((agent.clone(), sites))
        }))
        .filter(|(agent, _)| !is_task_id(agent))
        .collect();
        self.fenced = BTreeMap::new();
        let by_profile = saved.get("fenced_in").and_then(Value::as_object);
        for (profile, hosts) in by_profile.into_iter().flatten() {
            let list = fence_list(hosts);
            if !list.is_empty() {
                self.fenced.insert(profile.clone(), list);
            }
        }
        self.legacy_fenced = saved
            .get("fenced")
            .map(fence_list)
            .filter(|list| !list.is_empty());
        self.sensitive
            .load(saved.get("sensitive"), saved.get("sensitive_removed"));
        let tasks = saved.get("tasks").unwrap_or(&Value::Null);
        self.tasks.default = tasks
            .get("default")
            .and_then(Value::as_str)
            .and_then(runner::Cli::from_id);
        let models = tasks
            .get("models")
            .and_then(Value::as_object)
            .into_iter()
            .flatten();
        self.tasks.models = (models.filter_map(|(cli, model)| {
            Some((runner::Cli::from_id(cli)?, model.as_str()?.to_string()))
        }))
        .collect();
        let found = tasks
            .get("found")
            .and_then(Value::as_object)
            .into_iter()
            .flatten();
        self.tasks.found = (found.filter_map(|(cli, found)| {
            Some((runner::Cli::from_id(cli)?, ready::Found::from_saved(found)))
        }))
        .collect();
        let last = (tasks.get("last").and_then(Value::as_object))
            .into_iter()
            .flatten();
        self.tasks.last = (last.filter_map(|(profile, last)| {
            let tier = last.get("level").and_then(Value::as_str);
            let tier = tier.and_then(tier::Tier::from_id);
            let model = |key: &str| {
                let model = last.get(key).and_then(Value::as_array)?;
                let cli = runner::Cli::from_id(model.first()?.as_str()?)?;
                Some((cli, model.get(1)?.as_str()?.to_string()))
            };
            let effort = (last.get("effort").and_then(Value::as_str)).and_then(task::known_effort);
            let last = task::Last {
                tier: tier.unwrap_or_default(),
                pick: model("pick"),
                started: model("model"),
                effort,
            };
            Some((profile.clone(), last))
        }))
        .collect();
        self.tasks.others_start = (tasks.get("others_level").and_then(Value::as_str))
            .and_then(tier::Tier::from_id)
            .unwrap_or_default();
        let starts = (tasks.get("starts").and_then(Value::as_object))
            .into_iter()
            .flatten();
        self.tasks.starts = (starts.filter_map(|(client, tier)| {
            let tier = tier.as_str().and_then(tier::Tier::from_id)?;
            Some((Client::from_id(client)?, tier))
        }))
        .collect();
        let tasks_off = tasks.get("on").and_then(Value::as_bool) == Some(false);
        self.take_old_kept(cx);
        self.notes_off = saved.get("notes").and_then(Value::as_bool) == Some(false);
        self.profiles.load(saved.get("profiles_off"));
        let installed = (tasks.get("installed").and_then(Value::as_array))
            .into_iter()
            .flatten();
        self.tasks.sign_ins.installed = (installed.filter_map(Value::as_str))
            .filter_map(runner::Cli::from_id)
            .collect();
        self.notify = (tasks.get("notify").and_then(Value::as_str))
            .and_then(crate::needs_you::Notify::from_id)
            .unwrap_or_default();
        self.goes_in_now = tasks.get("mid_turn").and_then(Value::as_str) == Some("goes_in");
        self.sound = tasks.get("sound").and_then(Value::as_bool) == Some(true);
        let never = files::Never::here(Some(self.tasks_dir()));
        self.folders = folders::Folders::read(saved.get("folders"), &never);
        let agents_on = saved.get("on").and_then(Value::as_bool).unwrap_or(false);
        let threads = saved.get("threads").and_then(Value::as_bool);
        let others = saved.get("other_apps").and_then(Value::as_bool);
        let (threads_on, others_on) = match threads {
            Some(threads) => (threads, others.unwrap_or(false)),
            None => (agents_on && !tasks_off, agents_on && others.unwrap_or(true)),
        };
        self.switches.threads.store(threads_on, SeqCst);
        self.switches.others.store(others_on, SeqCst);
        let your_tabs = saved.get("your_tabs").and_then(Value::as_bool);
        self.switches
            .your_tabs
            .store(your_tabs != Some(false), SeqCst);
        self.scripts = saved
            .get("scripts")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.tokens_changed();
        if threads.is_none() && agents_on {
            self.save();
        }
        if self.listening() {
            self.start(cx);
        }
        self.fence_moved(cx);
        cx.notify();
    }

    pub fn threads(&self) -> bool {
        self.switches.threads.load(SeqCst)
    }

    pub fn listening(&self) -> bool {
        self.threads() || self.other_apps()
    }

    pub fn set_threads(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.threads() {
            return;
        }
        self.switches.threads.store(on, SeqCst);
        match on {
            true => self.start(cx),
            false => {
                self.end_threads(cx);
                if !self.other_apps() {
                    self.stop(cx);
                }
            }
        }
        self.tokens_changed();
        self.save();
        cx.notify();
    }

    fn end_threads(&mut self, cx: &mut Context<Self>) {
        let own: Vec<String> = (self.tasks.tasks.iter())
            .filter(|task| task.session.is_none())
            .map(|task| task.agent.clone())
            .collect();
        for agent in own {
            self.stop_task(&agent, cx);
            self.forget_waiting(&agent, None, cx);
            if let Some(task) = self.task_mut(&agent) {
                task.end_run();
            }
            if let Some((server, _)) = &self.server {
                server.disconnect(&agent);
            }
            if self.live.remove(&agent) {
                self.browser.disconnected(&agent, cx);
            }
        }
    }

    pub fn notes_on(&self) -> bool {
        !self.notes_off
    }

    pub fn notify(&self) -> crate::needs_you::Notify {
        self.notify
    }

    pub fn goes_in_now(&self) -> bool {
        self.goes_in_now
    }

    pub fn set_goes_in_now(&mut self, now: bool, cx: &mut Context<Self>) {
        self.goes_in_now = now;
        self.save();
        cx.notify();
    }

    pub fn set_notify(&mut self, notify: crate::needs_you::Notify, cx: &mut Context<Self>) {
        self.notify = notify;
        self.save();
        cx.notify();
    }

    pub fn sound(&self) -> bool {
        self.sound
    }

    pub fn set_sound(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.sound {
            self.sound = on;
            self.save();
            cx.notify();
        }
    }

    pub fn set_notes_on(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.notes_off {
            return;
        }
        self.notes_off = !on;
        self.save();
        cx.notify();
    }

    pub fn your_tabs(&self) -> bool {
        self.switches.your_tabs.load(SeqCst)
    }

    pub fn set_your_tabs(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.your_tabs() {
            return;
        }
        self.switches.your_tabs.store(on, SeqCst);
        if !on {
            for task in &mut self.tasks.tasks {
                task.seen_tabs.clear();
            }
        }
        self.save();
        cx.notify();
    }

    pub fn other_apps(&self) -> bool {
        self.switches.others.load(SeqCst)
    }

    pub fn set_other_apps(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.other_apps() {
            return;
        }
        self.switches.others.store(on, SeqCst);
        match on {
            true => self.start(cx),
            false => {
                self.end_other_apps(cx);
                if !self.threads() {
                    self.stop(cx);
                }
            }
        }
        self.save();
        cx.notify();
    }

    fn end_other_apps(&mut self, cx: &mut Context<Self>) {
        let apps: Vec<Client> = self.agents.iter().map(|agent| agent.client).collect();
        for client in apps {
            let agent = client.id();
            self.forget_waiting(agent, None, cx);
            if let Some((server, _)) = &self.server {
                server.disconnect(agent);
            }
            if self.live.remove(agent) {
                self.browser.disconnected(agent, cx);
                self.note(agent, 0, "disconnected", "", "");
            }
        }
    }

    fn entry(&self, token: &str) -> Entry {
        let mut args = self.bridge.clone();
        args.push(self.socket.to_string_lossy().into_owned());
        let command = args.remove(0);
        Entry {
            name: server_name(),
            command,
            args,
            token: token.into(),
        }
    }

    pub fn other_client_detail(&self, missing: &[&str]) -> String {
        if self.bridge.first().map(String::as_str) == Some("flatpak") {
            return format!(
                "Any MCP client. {PRODUCT}'s sandbox can't see Claude Code or Codex on this computer, so Copy Setup gives their setup to paste in."
            );
        }
        match missing {
            [] => "Any MCP client".into(),
            [one] => format!("Any MCP client. {one} isn't on this computer."),
            _ => format!(
                "Any MCP client. {} aren't on this computer.",
                missing.join(" and ")
            ),
        }
    }

    pub fn command(&self) -> String {
        let entry = self.entry("");
        std::iter::once(&entry.command)
            .chain(&entry.args)
            .map(|word| format!("\"{word}\""))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn trouble(&self) -> Option<SharedString> {
        self.trouble.clone()
    }

    pub fn look_for_clients(&mut self, cx: &mut Context<Self>) {
        self.look_for_command(cx);
        let found: Vec<Client> = (Client::APPS.into_iter())
            .filter(|client| self.clients.found(*client))
            .collect();
        if found != self.found {
            self.found = found;
            cx.notify();
        }
    }

    pub fn listed(&self) -> Vec<Client> {
        let ran = |client: Client| {
            client.cli().is_some_and(|cli| {
                !matches!(
                    self.found(cli),
                    ready::Ready::NotFound | ready::Ready::Unknown
                )
            })
        };
        (Client::APPS.into_iter())
            .filter(|client| {
                *client == Client::Other
                    || self.found.contains(client)
                    || self.is_connected(*client)
                    || ran(*client)
            })
            .collect()
    }

    pub fn command_offered(&self) -> bool {
        cfg!(any(unix, windows))
    }

    pub fn command_flatpak_line(&self) -> Option<String> {
        cli::flatpak_line(&self.bridge)
    }

    pub fn command_windows_folder(&self) -> Option<String> {
        if !cfg!(windows) {
            return None;
        }
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let bridge = std::path::Path::new(self.bridge.first()?);
        let install = cli::Install::windows(bridge, &local, Default::default());
        Some(cli::shown(&install.folder, &local))
    }

    pub fn command_state(&self) -> cli::State {
        if self.is_stale(Client::Command) {
            return cli::State::Stale;
        }
        let added = self.is_connected(Client::Command);
        let flatpak = self.command_flatpak_line().is_some();
        cli::state(added, self.command_searched || flatpak, cfg!(windows))
    }

    fn look_for_command(&mut self, cx: &mut Context<Self>) {
        if !self.is_connected(Client::Command) || self.command_flatpak_line().is_some() {
            return;
        }
        let clients = self.clients.clone();
        cx.spawn(async move |agents, cx| {
            let searched = cx
                .background_spawn(async move { clients.searches(&cli::folder(&clients::home())) })
                .await;
            agents
                .update(cx, |agents, cx| {
                    let found = if searched { "found" } else { "not found" };
                    log!("browser: agent ilo-command looked: {found}");
                    if agents.command_searched != searched {
                        agents.command_searched = searched;
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    fn skills_file(&self) -> Option<PathBuf> {
        Some(self.path.as_ref()?.with_file_name(skill::FILE_KEPT))
    }

    pub fn look_skills(&mut self, cx: &mut Context<Self>) {
        let (clients, file, skills) = (
            self.clients.clone(),
            self.skills_file(),
            self.skills.clone(),
        );
        cx.spawn(async move |agents, cx| {
            let shown = (cx.background_spawn(async move {
                let mut skills = skill::Skills::lock(&skills);
                skills.read_once(file.as_deref());
                let keep = |kept: &[skill::Kept]| _ = keep_skills(file.as_deref(), kept);
                skills.settle(|kept| clients.look_skills(kept), keep)
            }))
            .await;
            agents
                .update(cx, |agents, cx| agents.skills_shown(shown, cx))
                .ok();
        })
        .detach();
    }

    pub fn skill_programs(&self) -> Vec<Client> {
        (skill::PROGRAMS.into_iter())
            .filter(|program| self.found.contains(program))
            .collect()
    }

    fn skills_at(&self, place: skill::Place, added: bool) -> impl Iterator<Item = &skill::Kept> {
        let shown = (self.is_connected(Client::Command) == added).then_some(&self.skills_shown.1);
        (shown.into_iter().flatten())
            .filter(move |(_, at)| *at == place)
            .map(|(kept, _)| kept)
    }

    pub fn skills(&self) -> Vec<Client> {
        (self.skills_at(skill::Place::Ours, true))
            .map(|kept| kept.program)
            .collect()
    }

    pub fn skills_changed(&self) -> Vec<Client> {
        (self.skills_at(skill::Place::Changed, false))
            .map(|kept| kept.program)
            .collect()
    }

    pub fn skill_to_reveal(&self) -> Option<PathBuf> {
        let kept = self.skills_at(skill::Place::Changed, false).next()?;
        self.clients.skill_at(kept)
    }

    fn sync_skills(&mut self, cx: &mut Context<Self>) {
        self.skills.want(self.is_connected(Client::Command));
        let programs = self.skill_programs();
        let (clients, file, skills) = (
            self.clients.clone(),
            self.skills_file(),
            self.skills.clone(),
        );
        cx.spawn(async move |agents, cx| {
            let shown = cx
                .background_spawn(async move {
                    let mut skills = skill::Skills::lock(&skills);
                    skills.read_once(file.as_deref());
                    let file = file.as_deref();
                    if skills.wanted() {
                        let after = clients.add_skills(&programs, &skills.kept);
                        skills.kept = skill::kept_or_undone(
                            after,
                            |kept| keep_skills(file, kept),
                            |fresh| _ = clients.remove_skills(fresh),
                        );
                    } else if !skills.kept.is_empty() {
                        let removed = clients.remove_skills(&skills.kept);
                        let left = (skills.kept.iter().zip(removed))
                            .filter(|(_, (_, removed))| *removed == skill::Removed::Changed)
                            .map(|(kept, _)| kept.clone())
                            .collect::<Vec<_>>();
                        _ = keep_skills(file, &left);
                        skills.kept = left;
                    }
                    let keep = |kept: &[skill::Kept]| _ = keep_skills(file, kept);
                    skills.settle(|kept| clients.look_skills(kept), keep)
                })
                .await;
            agents
                .update(cx, |agents, cx| agents.skills_shown(shown, cx))
                .ok();
        })
        .detach();
    }

    fn skills_shown(
        &mut self,
        shown: (u64, Vec<(skill::Kept, skill::Place)>),
        cx: &mut Context<Self>,
    ) {
        if shown.0 >= self.skills_shown.0 {
            self.skills_shown = shown;
            cx.notify();
        }
    }

    pub fn is_connected(&self, client: Client) -> bool {
        (self.agents.iter()).any(|agent| agent.client == client && !agent.stale)
    }

    pub fn is_stale(&self, client: Client) -> bool {
        (self.agents.iter()).any(|agent| agent.client == client && agent.stale)
    }

    pub fn is_connecting(&self, client: Client) -> bool {
        self.connecting == Some(client)
    }

    pub fn is_pending(&self, client: Client) -> bool {
        self.is_connecting(client) || self.queued.contains(&client)
    }

    pub fn failure(&self, client: Client) -> Option<SharedString> {
        (self.failed.iter())
            .find(|(each, _)| *each == client)
            .map(|(_, why)| why.clone())
    }

    pub fn connect_each(&mut self, clients: &[Client], cx: &mut Context<Self>) {
        for &client in clients {
            self.unwanted.retain(|each| *each != client);
            if !self.is_connected(client) && !self.is_pending(client) {
                self.queued.push(client);
            }
        }
        self.connect_next(cx);
        cx.notify();
    }

    pub fn connect_for_outside(&mut self, clients: &[Client], cx: &mut Context<Self>) {
        match clients.iter().any(|&client| self.is_connected(client)) {
            true => self.set_other_apps(true, cx),
            false => {
                for &client in clients {
                    if !self.outside_on_landing.contains(&client) {
                        self.outside_on_landing.push(client);
                    }
                }
            }
        }
        self.connect_each(clients, cx);
    }

    fn connect_next(&mut self, cx: &mut Context<Self>) {
        if self.connecting.is_none() && !self.queued.is_empty() {
            let client = self.queued.remove(0);
            self.connect(client, cx);
        }
    }

    pub fn is_live(&self, client: Client) -> bool {
        self.live.contains(client.id())
    }

    pub fn connect(&mut self, client: Client, cx: &mut Context<Self>) {
        if self.connecting.is_some() {
            return;
        }
        let token = random_token();
        let entry = self.entry(&token);
        let old = (self.is_stale(client) && client != Client::Command)
            .then(old_server_name)
            .filter(|old| cli::renamed(old, &server_name()));
        self.connecting = Some(client);
        self.failed.retain(|(each, _)| *each != client);
        cx.notify();
        let clients = self.clients.clone();
        cx.spawn(async move |agents, cx| {
            let done = cx
                .background_spawn(async move {
                    if let Some(old) = old {
                        _ = clients.disconnect(client, &old);
                    }
                    clients.connect(client, &entry)
                })
                .await;
            agents
                .update(cx, |agents, cx| agents.connected(client, token, done, cx))
                .ok();
        })
        .detach();
    }

    fn connected(
        &mut self,
        client: Client,
        token: String,
        done: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        self.connecting = None;
        match done {
            Ok(()) => {
                log!("browser: agent {} connected", client.id());
                self.agents.retain(|agent| agent.client != client);
                self.agents.push(Agent {
                    client,
                    token,
                    stale: false,
                });
                self.tokens_changed();
                if self.outside_on_landing.contains(&client) && !self.unwanted.contains(&client) {
                    self.outside_on_landing.clear();
                    self.set_other_apps(true, cx);
                }
                self.save();
                self.note(client.id(), 0, "connected", "", "");
                if client == Client::Command {
                    self.look_for_command(cx);
                    self.sync_skills(cx);
                }
                if self.unwanted.contains(&client) {
                    self.disconnect(client, cx);
                }
            }
            Err(why) => {
                log!("browser: agent {} couldn't connect: {why}", client.id());
                self.failed.push((client, why.into()));
            }
        }
        self.outside_on_landing.retain(|each| *each != client);
        self.unwanted.retain(|each| *each != client);
        self.connect_next(cx);
        cx.notify();
    }

    pub fn disconnect(&mut self, client: Client, cx: &mut Context<Self>) {
        self.queued.retain(|each| *each != client);
        self.outside_on_landing.retain(|each| *each != client);
        if self.is_connecting(client) && !self.unwanted.contains(&client) {
            self.unwanted.push(client);
        }
        if !self.is_connected(client) {
            self.failed.retain(|(each, _)| *each != client);
            cx.notify();
            return;
        }
        log!("browser: agent {} disconnected", client.id());
        self.agents.retain(|agent| agent.client != client);
        self.tokens_changed();
        self.save();
        self.forget_waiting(client.id(), None, cx);
        if let Some((server, _)) = &self.server {
            server.disconnect(client.id());
        }
        if self.live.remove(client.id()) {
            self.browser.disconnected(client.id(), cx);
        }
        self.note(client.id(), 0, "disconnected", "", "");
        self.failed.retain(|(each, _)| *each != client);
        if client == Client::Command {
            self.sync_skills(cx);
        }
        let clients = self.clients.clone();
        let name = server_name();
        cx.spawn(async move |agents, cx| {
            let done = cx
                .background_spawn(async move { clients.disconnect(client, &name) })
                .await;
            if let Err(why) = done {
                log!("browser: agent {} config kept: {why}", client.id());
                agents
                    .update(cx, |agents, cx| {
                        agents.failed.push((client, why.into()));
                        cx.notify();
                    })
                    .ok();
            }
        })
        .detach();
        cx.notify();
    }

    pub fn setup(&self, client: Client) -> Option<String> {
        let agent = (self.agents.iter()).find(|agent| agent.client == client && !agent.stale)?;
        let config = json!({ "mcpServers": { server_name(): self.entry(&agent.token).json() } });
        serde_json::to_string_pretty(&config).ok()
    }

    pub fn recent(&self) -> impl Iterator<Item = &Activity> {
        self.log.iter().rev()
    }

    pub fn activity(&self, agent: &str) -> impl Iterator<Item = &Activity> {
        self.log
            .iter()
            .rev()
            .filter(move |entry| entry.agent == agent)
    }

    pub fn checked(
        &mut self,
        agent: &str,
        tab: u64,
        action: &str,
        refused: &str,
        named: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let named = named.map(named_site);
        if tools::not_secure(action, refused) {
            return self.not_secure(agent, tab, &named.unwrap_or_default(), cx);
        }
        let site = named.unwrap_or_else(|| site(&self.browser.tab(tab, cx).url));
        self.note_page(
            agent,
            (self.holder(agent, tab), tab),
            action,
            &site,
            refused,
        );
        cx.notify();
    }

    fn not_secure(&mut self, agent: &str, tab: u64, host: &str, cx: &mut Context<Self>) {
        let by = (self.holder(agent, tab), tab);
        self.note_page(agent, by, tools::NOT_SECURE_ACTION, host, "");
        cx.notify();
    }

    pub fn session_ended(&mut self, agent: &str, tab: u64, why: &str, cx: &mut Context<Self>) {
        let (life, actions) = self.held_step(tab, held::Event::Passkey);
        if why == "passkey" && !self.held.contains_key(&tab) && life == held::Life::Held {
            log!("browser: agent {agent} hands off {tab}: passkey");
            let question = self.next_request;
            self.next_request += 1;
            let why = PASSKEY.to_string();
            let held = Held {
                agent: agent.into(),
                connection: self.holder(agent, tab),
                call: 0,
                why,
                question,
                back: None,
                reply: None,
                timer: None,
                step: Step::HandOff,
            };
            self.hold(tab, held);
            self.carry(tab, held::Event::Passkey, life, actions, cx);
        }
        if why != "disconnected" {
            let site = site(&self.browser.tab(tab, cx).url);
            self.note_page(agent, (self.holder(agent, tab), tab), why, &site, "");
            cx.notify();
        }
    }

    pub fn text_read(&mut self, request: u64, text: Option<String>, cx: &mut Context<Self>) {
        let Some(Reading {
            agent,
            connection,
            entry,
            tab: id,
            reply,
            note,
            from,
        }) = self.in_flight.reading.remove(&request)
        else {
            return;
        };
        let refused = self.off_limits(&agent, id, cx);
        let came = self.came_to(id, cx).map(|site| fence::withheld(id, &site));
        if text.is_some() && refused.is_none() && came.is_none() {
            let mut act = act_of(&agent, connection, 0, id, reply.clone());
            act.action = "read_page";
            if self.read_or_stop(act, cx).is_none() {
                return self.advance(cx);
            }
        }
        let tab = self.browser.tab(id, cx);
        let refused = refused.or_else(|| (!is_web(&tab.url)).then_some(NOT_WEB_PAGE));
        let notes = match (&text, refused, &came, from) {
            (Some(_), None, None, 0) => self.notes_now(&agent, connection, entry, id, cx),
            _ => None,
        };
        _ = reply.send(match (text, refused, came) {
            (Some(_), Some(why), _) => ToolResult::error(why),
            (Some(_), None, Some(came)) => ToolResult::text(match note.is_empty() {
                true => came,
                false => format!("{note} {came}"),
            }),
            (Some(text), None, None) => {
                let text = tools::page_text(&tab, &text, from);
                let text = match note.is_empty() {
                    true => text,
                    false => format!("{note}\n\n{text}"),
                };
                ToolResult::noted(text, notes)
            }
            (None, _, _) => ToolResult::error(
                "The tab has no page loaded: it loads once the user shows it. Try another tab.",
            ),
        });
        self.advance(cx);
    }

    pub fn handle(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Hello { agent, .. } if !self.may_connect(&agent) => {}
            Event::Hello {
                agent,
                client,
                connection,
            } => {
                log!("browser: agent {agent} hello from {client}");
                self.hello(&agent, session_connection(&agent, connection), &client);
                if self.live.insert(agent.clone()) {
                    self.note(&agent, 0, "connected", "", "");
                    cx.notify();
                }
            }
            Event::Closed { agent, connection } => {
                let connection = session_connection(&agent, connection);
                if connection != 0 {
                    self.end_session(&agent, connection, cx);
                    self.forget_waiting(&agent, Some(connection), cx);
                    self.goodbye(&agent, connection);
                }
            }
            Event::Bye { agent } if agent == Client::Command.id() => {}
            Event::Bye { agent } => {
                if self.live.remove(&agent) {
                    self.forget_waiting(&agent, None, cx);
                    self.browser.disconnected(&agent, cx);
                    self.note(&agent, 0, "disconnected", "", "");
                    cx.notify();
                }
            }
            Event::Call(mut call) => {
                call.connection = session_connection(&call.agent, call.connection);
                self.call(call, cx)
            }
            Event::Answered {
                agent,
                id,
                at,
                error,
                kind,
                image,
                notes,
            } => {
                match error.is_some() {
                    true => self.note_failed(&agent, id, kind, cx),
                    false => _ = self.stepping_from.remove(&stepping_key(&agent, id)),
                }
                self.answered(&agent, id, at, error, kind, image, notes, cx)
            }
            Event::LoopAnswered {
                agent,
                id,
                at,
                result,
                answer,
            } => {
                let withheld = !self.thread_keeps(&agent, cx);
                let error = result.error.then(|| result.text.clone());
                let (kind, image) = (result.kind, result.image.clone());
                let notes = result.notes.map(|note| note.name);
                match error.is_some() {
                    true => self.note_failed(&agent, id, kind, cx),
                    false => _ = self.stepping_from.remove(&stepping_key(&agent, id)),
                }
                self.answered(&agent, id, at, error, kind, image, notes, cx);
                answer.give(result, withheld);
            }
        }
    }

    fn call(&mut self, mut call: Call, cx: &mut Context<Self>) {
        let noted = is_task(&call.agent) && tools::NOTED.contains(&call.tool.as_str());
        let says = tools::take_note(noted, &mut call.arguments);
        if !self.may_call(&call.agent) {
            _ = call
                .reply
                .send(ToolResult::error("This agent isn't connected."));
            return;
        }
        let your_tabs = self.your_tabs();
        if !tools::has(&call.agent, &call.tool, your_tabs) {
            let none = format!("There's no tool {}.", call.tool);
            _ = call.reply.send(ToolResult::error(none));
            if let Some(thread) = strand_parent(&call.agent).map(str::to_string) {
                self.strand_not_allowed(&thread, &call.tool, cx);
            }
            return;
        }
        if let Some(thread) = strand_parent(&call.agent).map(str::to_string) {
            self.strand_calls(&thread, &call.agent, &call, cx);
            let strand = std::mem::replace(&mut call.agent, thread.clone());
            self.as_strand(&strand, |agents| agents.called(call, says, cx));
            return self.watch_strands(&thread, cx);
        }
        let agent = call.agent.clone();
        self.called(call, says, cx);
        self.watch_strands(&agent, cx)
    }

    fn within<F, T>(
        &mut self,
        field: fn(&mut CallCtx) -> &mut F,
        value: F,
        then: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let was = std::mem::replace(field(&mut self.ctx), value);
        let done = then(self);
        *field(&mut self.ctx) = was;
        done
    }

    fn as_strand<T>(&mut self, strand: &str, then: impl FnOnce(&mut Self) -> T) -> T {
        let strand = match strand.is_empty() {
            true => self.ctx.strand.clone(),
            false => Some(strand.to_string()),
        };
        self.within(|ctx| &mut ctx.strand, strand, then)
    }

    fn searching<T>(&mut self, searched: bool, then: impl FnOnce(&mut Self) -> T) -> T {
        self.within(|ctx| &mut ctx.searched, searched, then)
    }

    fn stepping<T>(
        &mut self,
        (agent, connection): (&str, u64),
        then: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let stepping = Some((agent.to_string(), connection));
        self.within(|ctx| &mut ctx.stepping, stepping, then)
    }

    fn called(&mut self, mut call: Call, says: tools::Note, cx: &mut Context<Self>) {
        if (self.task(&call.agent)).is_some_and(|task| task.state == task::State::Stopped) {
            log!(
                "browser: agent {} call {} refused, as the user stopped it",
                call.agent,
                call.tool
            );
            let stopped = ToolResult::failed(tools::Kind::Stopped, STOPPED);
            _ = call.reply.send(stopped);
            return;
        }
        if let Some(tab) = self.stopped_call(&call) {
            log!(
                "browser: agent {} call {} refused, as the user stopped it",
                call.agent,
                call.tool
            );
            let site = tab.map_or(String::new(), |tab| site(&self.browser.tab(tab, cx).url));
            let action = match call.tool.as_str() {
                "select" => "select_option",
                tool => point::logged(tool),
            };
            self.note(&call.agent, call.connection, action, &site, STOPPED);
            cx.notify();
            let stopped = ToolResult::failed(tools::Kind::Stopped, STOPPED);
            _ = call.reply.send(stopped);
            return;
        }
        if self.names_returned(&call.agent, &call.arguments) {
            _ = (call.reply).send(Refused::new(task::handed::RETURNED).into());
            return;
        }
        let copy = call.tool == tools::YOUR_TABS[1];
        if copy {
            let Some(url) = self.your_tab_url(&call.agent, &call.arguments, cx) else {
                _ = call.reply.send(ToolResult::error(your_tabs::STALE));
                return;
            };
            call.tool = "open_tab".into();
            call.arguments = json!({ "url": url });
        }
        let from = (call.connection, next_entry_id());
        self.stepping_from
            .insert(stepping_key(&call.agent, call.id), from);
        self.trace_call(&call, says, cx);
        if copy {
            self.mark_copy(&call.agent, call.id);
        }
        log!("browser: agent {} calls {}", call.agent, call.tool);
        self.live.insert(call.agent.clone());
        self.as_call(call.id, |agents| {
            if let Some(call) = agents.wait_while_typing(call, cx) {
                agents.go_on(call, cx);
            }
        })
    }

    fn as_call<T>(&mut self, call: u64, then: impl FnOnce(&mut Self) -> T) -> T {
        self.within(|ctx| &mut ctx.call, call, then)
    }

    fn note_failed(&mut self, agent: &str, call: u64, kind: Option<tools::Kind>, cx: &App) {
        let thread = strand_parent(agent).unwrap_or(agent).to_string();
        let Some((connection, from)) = self.stepping_from.remove(&stepping_key(agent, call)) else {
            return;
        };
        if kind == Some(tools::Kind::Stopped) {
            return;
        }
        let reason: SharedString = tools::reason(kind).into();
        let of_call = |each: &Activity| each.agent == thread && each.call == call;
        let run = (self.log.iter()).rposition(|each| of_call(each) && each.action == "run_steps");
        let entries: Vec<&mut Activity> = match run {
            Some(run) => self.log[run].steps.iter_mut().collect(),
            None => self.log.iter_mut().collect(),
        };
        let mut entries: Vec<&mut Activity> = (entries.into_iter())
            .filter(|each| of_call(each) && each.id >= from)
            .collect();
        if entries.iter().any(|each| !each.refused.is_empty()) {
            return;
        }
        if let Some(last) = entries.last_mut() {
            last.failed = Some(reason);
            return;
        }
        let Some(did) = (self.failed_step(agent, call))
            .filter(|did| !matches!(did.tool.as_str(), "ask" | "thought"))
        else {
            return;
        };
        let site = match did.tab {
            _ if did.site == "page" => String::new(),
            None => did.site,
            Some(tab) if self.owns(&thread, tab, cx) => did.site,
            Some(_) => String::new(),
        };
        let action = match did.tool.as_str() {
            "select" => "select_option".to_string(),
            "back" | "forward" => "navigate".to_string(),
            tool => point::logged(tool).to_string(),
        };
        let tab = did.tab.unwrap_or(0);
        let entry = Activity {
            at: SystemTime::now(),
            agent: thread.clone().into(),
            connection,
            action: action.into(),
            site: site.into(),
            target: SharedString::default(),
            refused: SharedString::default(),
            steps: Vec::new(),
            by: SharedString::default(),
            id: entry_id(),
            url: SharedString::default(),
            sent: Vec::new(),
            said: SharedString::default(),
            tier: self.entry_tier(&thread, connection, tab).label().into(),
            notes: SharedString::default(),
            strand: (strand_parent(agent).map(|_| agent.to_string()))
                .unwrap_or_default()
                .into(),
            call,
            failed: Some(reason),
            opened_in: None,
        };
        match run {
            Some(run) => self.log[run].steps.push(entry),
            None => {
                if self.log.len() >= LOG_LENGTH {
                    self.log.remove(0);
                }
                self.log.push(entry)
            }
        }
    }

    fn go_on(&mut self, call: Call, cx: &mut Context<Self>) {
        self.as_call(call.id, |agents| {
            if let Some(call) = agents.fence_call(call, cx) {
                agents.dispatch(call, cx);
            }
        })
    }

    fn tabs_of(&self, call: &Call) -> Vec<u64> {
        let named = tools::tabs_named(&call.arguments);
        if !named.is_empty() || tools::NO_TAB_OF_ITS_OWN.contains(&call.tool.as_str()) {
            return named;
        }
        let last = self.current.get(&(call.agent.clone(), call.connection));
        last.copied().into_iter().collect()
    }

    fn wait_while_typing(&mut self, call: Call, cx: &mut Context<Self>) -> Option<Call> {
        let typed_in = |tab: &u64| self.in_field.contains(tab);
        if self.in_field.is_empty() || !self.tabs_of(&call).iter().any(typed_in) {
            return Some(call);
        }
        log!(
            "browser: agent {} call {} waits while the user types",
            call.agent,
            call.tool
        );
        self.mark_typing(&call.agent, call.id, true);
        self.in_flight.typing.push((self.ctx.strand.clone(), call));
        cx.notify();
        None
    }

    pub fn page_in_field(&mut self, tab: u64, in_field: bool, cx: &mut Context<Self>) {
        if in_field {
            self.in_field.insert(tab);
            return;
        }
        if !self.in_field.remove(&tab) {
            return;
        }
        let waiting = std::mem::take(&mut self.in_flight.typing);
        let (go, wait): (Vec<_>, Vec<_>) = (waiting.into_iter()).partition(|(_, call)| {
            !self
                .tabs_of(call)
                .iter()
                .any(|tab| self.in_field.contains(tab))
        });
        self.in_flight.typing = wait;
        for (strand, call) in go {
            self.mark_typing(&call.agent, call.id, false);
            let site = site(&self.browser.tab(tab, cx).url);
            let strand = strand.unwrap_or_default();
            self.as_strand(&strand, |agents| {
                agents.as_call(call.id, |agents| {
                    agents.note_page(&call.agent, (call.connection, tab), tools::TYPED, &site, "");
                    agents.go_on(call, cx)
                })
            });
        }
        cx.notify();
    }

    fn stopped_call(&self, call: &Call) -> Option<Option<u64>> {
        Client::from_id(&call.agent)?;
        let withheld = |tab: &u64| self.withheld(&call.agent, *tab);
        let named = tools::tabs_named(&call.arguments);
        if let Some(tab) = named.iter().copied().find(withheld) {
            return Some(Some(tab));
        }
        let own = !tools::NO_TAB_OF_ITS_OWN.contains(&call.tool.as_str());
        let last = (self
            .current
            .get(&(call.agent.clone(), call.connection))
            .copied())
        .filter(|_| own && tools::tab_argument(&call.arguments) == Ok(None));
        if let Some(tab) = last.filter(withheld) {
            return Some(Some(tab));
        }
        let own = |tab: &u64| self.session_page(&call.agent, *tab);
        (self.came_before_stop(&call.agent, call.at)).then(|| named.into_iter().find(own))
    }

    fn fence_call(&mut self, call: Call, cx: &mut Context<Self>) -> Option<Call> {
        if !FENCE_ASKS.contains(&call.tool.as_str()) {
            return Some(call);
        }
        let tab = match tools::tab_argument(&call.arguments) {
            Ok(Some(tab)) => tab,
            Ok(None) => match self.default_tab(&call.agent, call.connection, cx) {
                Ok(tab) => tab,
                Err(_) => return Some(call),
            },
            Err(_) => return Some(call),
        };
        if self.held.contains_key(&tab)
            || self.off_limits(&call.agent, tab, cx).is_some()
            || !(self.agent_tabs_seen(&call.agent, cx).iter()).any(|seen| seen.id == tab)
        {
            return Some(call);
        }
        let Some((site, entry)) = (self.came_to(tab, cx))
            .and_then(|site| Some((site.clone(), self.fence_of(tab, &site, cx)?)))
        else {
            return Some(call);
        };
        let reply = call.reply.clone();
        let mut act = act_of(&call.agent, call.connection, call.id, tab, reply);
        act.action = fence::CAME_ACTION;
        act.what = fence::arrival(&site);
        act.fenced = Fenced::Came(entry, Box::new(call));
        self.check(act, site, Some(FENCED), cx);
        None
    }

    fn dispatch(&mut self, call: Call, cx: &mut Context<Self>) {
        if call.tool == tools::SEARCHED {
            return self.search(call, cx);
        }
        if call.tool == tools::STRAND {
            return self.strand(call, cx);
        }
        let Call {
            id,
            agent,
            connection,
            tool,
            arguments,
            reply,
            at,
            ..
        } = call;
        if self.names_returned(&agent, &arguments) {
            _ = reply.send(Refused::new(task::handed::RETURNED).into());
            return;
        }
        if self.in_use_call((&agent, connection, id), &tool, &arguments, &reply, cx) {
            return;
        }
        match tool.as_str() {
            "list_tabs" => {
                self.space(&agent, cx);
                let tabs = self.tabs_listed(&agent, cx);
                self.note(&agent, connection, "list_tabs", "", "");
                cx.notify();
                let mine: Vec<u64> = (self.pins.iter())
                    .filter(|(tab, by)| **by == agent && !self.withheld(&agent, **tab))
                    .map(|(&tab, _)| tab)
                    .collect();
                let current = (self.current.get(&(agent.clone(), connection)).copied())
                    .filter(|tab| !self.withheld(&agent, *tab));
                let profiles = self.browser.profiles();
                let profile = |tab: u64| self.tab_profile(tab, &profiles, cx);
                let list = tools::tab_list_in(&tabs, current, &mine, profile);
                _ = reply.send(ToolResult::text(list));
            }
            "your_tabs" => {
                let (listed, count) = self.look_at_your_tabs(&agent, cx);
                self.note_on(&agent, connection, "your_tabs", "", &count.to_string(), "");
                cx.notify();
                _ = reply.send(ToolResult::text(listed));
            }
            "read_page" => {
                let Some(tab) = self.call_tab(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                let from = match arguments.get("from") {
                    None | Some(Value::Null) => 0,
                    Some(from) => match from.as_u64() {
                        Some(from) => from as usize,
                        None => {
                            _ = reply.send(ToolResult::error(
                                "from is a character of the page's text to start at, from 0.",
                            ));
                            return;
                        }
                    },
                };
                let mut reading = act_of(&agent, connection, id, tab, reply.clone());
                reading.action = "read_page";
                if self.read_or_stop(reading, cx).is_none() {
                    return;
                }
                let before = next_entry_id();
                if !self.act(&agent, connection, tab, "read_page", &reply, cx) {
                    return;
                }
                let note = String::new();
                self.read_page(Reading {
                    agent,
                    connection,
                    entry: Some(self.logged)
                        .filter(|entry| *entry >= before)
                        .unwrap_or(0),
                    tab,
                    reply,
                    note,
                    from,
                });
            }
            "page_log" => {
                if let Some(tab) = self.call_tab(&agent, connection, &arguments, &reply, cx) {
                    self.page_log(&agent, connection, tab, &reply, cx);
                }
            }
            "open_tab" => {
                let Some(url) = self.url_argument(&arguments, &reply) else {
                    return;
                };
                let Some(wait) = wait_text(&arguments, &reply) else {
                    return;
                };
                let show = match Show::answer(&arguments) {
                    Ok(show) => show.whole(),
                    Err(why) => {
                        _ = reply.send(ToolResult::error(why));
                        return;
                    }
                };
                let host = site(&url);
                let act = Act {
                    agent: agent.clone(),
                    connection,
                    call: id,
                    action: "open_tab",
                    searched: std::mem::take(&mut self.ctx.searched),
                    strand: self.ctx.strand.clone().unwrap_or_default(),
                    tab: 0,
                    what: format!("open {host}"),
                    asks: String::new(),
                    did: None,
                    fenced: Fenced::No,
                    url,
                    page: PageAction::Quiet,
                    element: 0,
                    text: String::new(),
                    note: String::new(),
                    show,
                    download: 0,
                    started_in: 0,
                    file: None,
                    give: Vec::new(),
                    field: String::new(),
                    requests: Vec::new(),
                    wait,
                    reply,
                };
                if !is_web(&act.url) {
                    let refused = Refused::of(tools::Kind::NotWebPage, WEB_ONLY);
                    return self.refuse(act, &host, refused, cx);
                }
                self.open_in_profile(act, host, &arguments, cx);
            }
            "list_profiles" => {
                let names = self.profile_names(&agent);
                self.note(&agent, connection, "list_profiles", "", "");
                cx.notify();
                _ = reply.send(ToolResult::text(names));
            }
            "navigate" | "snapshot" | "click" | "type" | "select" | "press_key" | "scroll"
            | "screenshot" | "click_at" | "type_at" | "drag" => {
                let tab = match tools::tab_argument(&arguments) {
                    Ok(Some(tab)) => tab,
                    Ok(None) => match self.default_tab(&agent, connection, cx) {
                        Ok(tab) => tab,
                        Err(refused) => {
                            _ = reply.send(refused.into());
                            return;
                        }
                    },
                    Err(why) => {
                        _ = reply.send(ToolResult::error(why));
                        return;
                    }
                };
                let show = match tool.as_str() {
                    "navigate" => Show::answer(&arguments),
                    _ => Show::argument(&arguments),
                };
                let show = match show {
                    Ok(show) => show,
                    Err(why) => {
                        _ = reply.send(ToolResult::error(why));
                        return;
                    }
                };
                self.page_tool(
                    &agent, connection, id, &tool, tab, &arguments, show, reply, cx,
                );
            }
            "run_steps" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                let steps = arguments.get("steps").and_then(Value::as_array).cloned();
                let steps = steps.unwrap_or_default();
                let action = |step: &Value| {
                    step.get("action")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                };
                let wrong = steps.iter().position(|step| {
                    !action(step).is_some_and(|action| tools::STEPS.contains(&action.as_str()))
                });
                if steps.is_empty() || steps.len() > tools::MAX_STEPS || wrong.is_some() {
                    _ = reply.send(ToolResult::error(format!(
                        "steps is 1 to {} steps, each with an action: {}.",
                        tools::MAX_STEPS,
                        tools::STEPS.join(", ")
                    )));
                    return;
                }
                let pictures = steps.iter().rev().skip(1);
                if pictures
                    .filter_map(action)
                    .any(|action| action == "screenshot")
                {
                    _ = reply.send(ToolResult::error(
                        "A screenshot is only the last step, as its picture is the run's answer.",
                    ));
                    return;
                }
                let show = match Show::argument(&arguments) {
                    Ok(show) => show,
                    Err(why) => {
                        _ = reply.send(ToolResult::error(why));
                        return;
                    }
                };
                let host = site(&self.browser.tab(tab, cx).url);
                self.note_page(&agent, (connection, tab), "run_steps", &host, "");
                let (_, step) = mpsc::channel();
                let (steps, done, wait) = (steps.into(), Vec::new(), None);
                let run = Run {
                    agent,
                    connection,
                    call: id,
                    tab,
                    steps,
                    done,
                    step,
                    reply,
                    wait,
                    show,
                };
                self.next_step(run, cx);
                self.advance(cx);
            }
            "upload" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                self.upload(&agent, connection, id, tab, &arguments, reply, cx);
            }
            #[cfg(unix)]
            "read_file" => self.read_file(&agent, connection, id, &arguments, reply, cx),
            "hand_off" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                let why = arguments
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if why.is_empty() {
                    _ = reply.send(ToolResult::error(
                        "reason is what the user is to do, in a short sentence.",
                    ));
                    return;
                }
                if !self.act(&agent, connection, tab, "hand_off", &reply, cx) {
                    return;
                }
                let (life, actions) = self.held_step(tab, held::Event::HandOff);
                if life != held::Life::HandedOff || !self.browser.hand_off(&agent, tab) {
                    _ = reply.send(ToolResult::failed(
                        tools::Kind::Yours,
                        "The tab is the user's already.",
                    ));
                    return;
                }
                log!("browser: agent {agent} hands off {tab}: {why}");
                let question = self.next_request;
                self.next_request += 1;
                let why = page::clip(why, 200);
                let wait = match is_task(&agent) {
                    true => {
                        _ = reply.send(ToolResult::text(handed_off_now(tab)));
                        Waiter::Thread
                    }
                    false => Waiter::Call(reply),
                };
                let held = Held {
                    agent,
                    connection,
                    call: id,
                    why,
                    question,
                    back: None,
                    reply: Some(wait),
                    timer: None,
                    step: Step::HandOff,
                };
                self.hold(tab, held);
                self.carry(tab, held::Event::HandOff, life, actions, cx);
            }
            "sort_tabs_by_site" if !is_task(&agent) => {
                self.sort_by_site(&agent, connection, reply, cx)
            }
            "done" if !is_task(&agent) => {
                let said = self.said_done(&agent, id, cx);
                match &said {
                    task::SaidDone::Ended | task::SaidDone::CarriesOn => {
                        self.note(&agent, connection, "done", "", "")
                    }
                    task::SaidDone::UnderWay(why) => self.note(&agent, connection, "done", "", why),
                    task::SaidDone::NoTask => {}
                }
                cx.notify();
                _ = reply.send(said.answer());
            }
            "pin_tab" | "unpin_tab" | "remove_tab" if !is_task(&agent) => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                self.pin(&agent, connection, &tool, tab, reply, cx);
            }
            "close_tab" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                let discard = arguments.get("discard").and_then(Value::as_bool) == Some(true);
                self.close_tab(&agent, connection, id, tab, discard, reply, cx);
            }
            "split_tabs" => {
                let tabs = arguments.get("tabs").and_then(Value::as_array);
                let tabs: Option<Vec<u64>> =
                    tabs.and_then(|tabs| tabs.iter().map(tools::tab_id).collect());
                let tabs = tabs.filter(|tabs| {
                    let distinct = tabs.iter().collect::<HashSet<_>>().len();
                    (2..=tools::SPLIT_TABS).contains(&tabs.len()) && distinct == tabs.len()
                });
                let Some(tabs) = tabs else {
                    _ = reply.send(ToolResult::error(
                        "tabs is two or three different tabs' ids, from list_tabs or open_tab.",
                    ));
                    return;
                };
                for &tab in &tabs {
                    if !self.act(&agent, connection, tab, "split_tabs", &reply, cx) {
                        return;
                    }
                }
                let first = tabs[0];
                if let Some(&full) =
                    (tabs[1..].iter()).find(|&&tab| !self.browser.split_with(tab, first, cx))
                {
                    _ = reply.send(ToolResult::error(format!(
                        "Tab {full} couldn't join tab {first}: a split view holds {} tabs at most.",
                        tools::SPLIT_TABS
                    )));
                    return;
                }
                let split = self.browser.split(first, cx);
                _ = reply.send(ToolResult::text(tools::split_list(first, &split)));
            }
            "add_to_split" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                let Some(split) = arguments.get("split").and_then(tools::tab_id) else {
                    _ = reply.send(ToolResult::error(
                        "split is a tab of the split view, a number from list_tabs.",
                    ));
                    return;
                };
                if !self.act(&agent, connection, split, "add_to_split", &reply, cx)
                    || !self.act(&agent, connection, tab, "add_to_split", &reply, cx)
                {
                    return;
                }
                if self.browser.split(split, cx).len() < 2 {
                    _ = reply.send(ToolResult::error(format!(
                        "Tab {split} is in no split view. Make one with split_tabs."
                    )));
                    return;
                }
                if !self.browser.split(split, cx).contains(&tab)
                    && !self.browser.split_with(tab, split, cx)
                {
                    _ = reply.send(ToolResult::error(format!(
                        "Tab {split}'s split view holds {} tabs already.",
                        tools::SPLIT_TABS
                    )));
                    return;
                }
                let split = self.browser.split(tab, cx);
                _ = reply.send(ToolResult::text(tools::split_list(tab, &split)));
            }
            "separate_tab" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                if !self.act(&agent, connection, tab, "separate_tab", &reply, cx) {
                    return;
                }
                if self.browser.split(tab, cx).len() < 2 {
                    _ = reply.send(ToolResult::error(format!("Tab {tab} is in no split view.")));
                    return;
                }
                self.browser.separate(tab, cx);
                _ = reply.send(ToolResult::text(format!(
                    "Tab {tab} is out of its split view."
                )));
            }
            "list_split" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                if !self.act(&agent, connection, tab, "list_split", &reply, cx) {
                    return;
                }
                let split = self.browser.split(tab, cx);
                _ = reply.send(ToolResult::text(tools::split_list(tab, &split)));
            }
            keep::GIVE_TO_USER => self.refuse_give(&agent, connection, &arguments, &reply),
            "ask_for_tab" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                if let Some(why) = self
                    .held
                    .contains_key(&tab)
                    .then(|| self.off_limits(&agent, tab, cx))
                    .flatten()
                {
                    let site = site(&self.browser.tab(tab, cx).url);
                    self.note_page(&agent, (connection, tab), "ask_for_tab", &site, why);
                    _ = reply.send(off_limits_refused(why).into());
                    return;
                }
                let why = arguments
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if why.is_empty() {
                    _ = reply.send(ToolResult::error(
                        "reason is why you need the tab, in a short sentence.",
                    ));
                    return;
                }
                let site = site(&self.browser.tab(tab, cx).url);
                let holder = self.held.get(&tab).is_some_and(|held| held.agent == agent);
                let (life, actions) = self.held_step(tab, held::Event::Ask { holder });
                let (refused, kind) = if actions.has(held::Actions::NOT_HELD) {
                    (NOT_HELD, Some(tools::Kind::Yours))
                } else if actions.has(held::Actions::WAITING) {
                    ("You're waiting on the user for this tab already.", None)
                } else {
                    ("", None)
                };
                self.note_page(&agent, (connection, tab), "ask_for_tab", &site, refused);
                if !refused.is_empty() {
                    _ = reply.send(ToolResult {
                        kind,
                        ..ToolResult::error(refused)
                    });
                    return;
                }
                log!("browser: agent {agent} asks for {tab} back: {why}");
                let question = self.next_request;
                self.next_request += 1;
                let held = self.held.get_mut(&tab).expect("held, as matched");
                (held.question, held.back) = (question, Some(page::clip(why, 200)));
                (held.connection, held.call, held.reply) =
                    (connection, id, Some(Waiter::Call(reply)));
                self.carry(tab, held::Event::Ask { holder }, life, actions, cx);
            }
            "request" => {
                let Some(tab) = self.tab_for(&agent, connection, &arguments, &reply, cx) else {
                    return;
                };
                let host = site(&self.browser.tab(tab, cx).url);
                if let Some(why) = self.off_limits(&agent, tab, cx) {
                    self.note_page(&agent, (connection, tab), "request", &host, why);
                    cx.notify();
                    _ = reply.send(off_limits_refused(why).into());
                    return;
                }
                if !self.owns(&agent, tab, cx) {
                    if let Err(refused) = self.may_act(&agent, tab, "request", cx) {
                        let logged = self.log_words(tab, &refused.why, cx);
                        self.note_page(&agent, (connection, tab), "request", &host, &logged);
                        cx.notify();
                        _ = reply.send(refused.into());
                        return;
                    }
                }
                let requests = match request::parse(&arguments, &self.browser.tab(tab, cx).url) {
                    Ok(requests) => requests,
                    Err(request::Wrong::Refused(why)) => {
                        self.note_page(&agent, (connection, tab), "request", &host, &why);
                        cx.notify();
                        _ = reply.send(ToolResult::error(why));
                        return;
                    }
                    Err(request::Wrong::Malformed(why)) => {
                        _ = reply.send(ToolResult::error(why));
                        return;
                    }
                };
                let fenced = self.fence_of(tab, &host, cx).is_some();
                let what = match requests.iter().filter(|each| each.changes()).count() {
                    0 if fenced => fence::requests(requests.len(), &host),
                    0 => String::new(),
                    1 => format!("make a change on {host}"),
                    changes => format!("make {changes} changes on {host}"),
                };
                let act = Act {
                    agent,
                    connection,
                    call: id,
                    action: "request",
                    searched: false,
                    strand: self.ctx.strand.clone().unwrap_or_default(),
                    tab,
                    url: String::new(),
                    page: PageAction::Snapshot,
                    element: 0,
                    text: String::new(),
                    note: String::new(),
                    show: Show::Nothing,
                    what,
                    asks: String::new(),
                    field: String::new(),
                    download: 0,
                    started_in: 0,
                    file: None,
                    give: Vec::new(),
                    requests,
                    wait: None,
                    did: None,
                    fenced: Fenced::No,
                    reply,
                };
                match (act.what.is_empty(), fenced) {
                    (true, _) => {
                        let mut act = act;
                        act.what = fence::requests(act.requests.len(), &host);
                        if let Some(mut act) = self.read_or_stop(act, cx) {
                            act.what.clear();
                            self.run(act, cx);
                        }
                    }
                    (false, true) => self.check(act, host, Some(FENCED), cx),
                    (false, false) => self.check(act, host, Some(CHANGES_ASK), cx),
                }
            }
            "title" => self.name_task(&agent, connection, id, &arguments, at, reply, cx),
            "put_in_folder" if is_task(&agent) => {
                self.put_in_folder((&agent, connection, id), &arguments, reply, cx);
            }
            "ask" | "finish" if is_task(&agent) => {
                self.task_tool(&agent, &tool, &arguments, reply, cx)
            }
            _ => _ = reply.send(ToolResult::error(format!("There's no tool {tool}."))),
        }
    }

    fn may_connect(&self, agent: &str) -> bool {
        match server::side(agent) {
            Some(server::Side::Inside) => self.threads(),
            Some(server::Side::Outside) => self.other_apps(),
            None => false,
        }
    }

    fn may_call(&self, agent: &str) -> bool {
        match (server::side(agent), Client::from_id(agent)) {
            (Some(server::Side::Outside), Some(client)) => {
                self.is_connected(client) && self.other_apps()
            }
            (Some(server::Side::Inside), _) => match strand_parent(agent) {
                Some(thread) => {
                    self.threads()
                        && (self.task(thread)).is_some_and(|task| task.helpers.runs(agent))
                }
                None => self.threads() && self.task(agent).is_some(),
            },
            _ => false,
        }
    }

    pub fn agent_name(&self, agent: &str) -> SharedString {
        if let Some(task) = self.task(agent) {
            return task.name.clone();
        }
        let session = (self.tasks.tasks.iter()).find(|task| {
            task.state == task::State::Working
                && (task.session.as_ref()).is_some_and(|session| session.has(agent))
        });
        match session {
            Some(task) => task.name.clone(),
            None => (self.given_name(agent)).unwrap_or_else(|| name(agent).to_string().into()),
        }
    }

    pub fn nameless(&self, agent: &str) -> bool {
        if self.task(agent).is_some() {
            return false;
        }
        let session = (self.tasks.tasks.iter()).find(|task| {
            task.state == task::State::Working
                && (task.session.as_ref()).is_some_and(|session| session.has(agent))
        });
        let connection = match session {
            Some(task) => task.session.as_ref().map(|session| session.connection),
            None => self.named_on(agent),
        };
        self.nameless_on(agent, connection)
    }

    fn next_step(&mut self, mut run: Run, cx: &mut Context<Self>) {
        let Some(mut step) = run.steps.pop_front() else {
            return;
        };
        let action = (step.get("action").and_then(Value::as_str)).unwrap_or_default();
        let noted = is_task(&run.agent) && tools::NOTED.contains(&action);
        let says = tools::take_note(noted, &mut step);
        if let Some(site) = self.came_to(run.tab, cx) {
            let stopped = fence::run_stopped(run.done.len() + 1, run.tab, &site);
            let answer = format!("{stopped}{}", run_so_far(&run.done));
            _ = run.reply.send(ToolResult::error(answer));
            return;
        }
        let tool = step
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (reply, answer) = mpsc::channel();
        run.step = answer;
        let from = (run.connection, next_entry_id());
        self.stepping_from
            .insert(stepping_key(&run.agent, run.call), from);
        self.trace_step(
            &run.agent,
            run.connection,
            run.call,
            run.tab,
            &step,
            says,
            cx,
        );
        let by = (run.agent.clone(), run.connection, run.call);
        if self.stopped_in_use((&by.0, by.1, by.2), &tool, run.tab, &reply, cx) {
            return self.in_flight.runs.push(run);
        }
        let call = run.call;
        if tool == "wait" || tool == "check" {
            return self.as_call(call, |agents| agents.wait(run, &step, reply, cx));
        }
        let show = run.show_now();
        self.stepping((&run.agent, run.connection), |agents| {
            agents.as_call(call, |agents| {
                agents.page_tool(
                    &run.agent,
                    run.connection,
                    run.call,
                    &tool,
                    run.tab,
                    &step,
                    show,
                    reply,
                    cx,
                )
            })
        });
        self.in_flight.runs.push(run);
    }

    fn wait(
        &mut self,
        mut run: Run,
        step: &Value,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let string = |name| {
            step.get(name)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let check = string("action") == "check";
        let given = step.get("seconds").and_then(Value::as_f64);
        let what = match (string("text"), string("gone"), string("until").as_str()) {
            (text, gone, "") if check => (!text.is_empty() && gone.is_empty() && given.is_none())
                .then_some(WaitFor::Shows(text)),
            (text, gone, "") if text.is_empty() && gone.is_empty() => Some(WaitFor::Time),
            (text, gone, "") if gone.is_empty() => Some(WaitFor::Shows(text)),
            (text, gone, "") if text.is_empty() => Some(WaitFor::Goes(gone)),
            (text, gone, "quiet") if text.is_empty() && gone.is_empty() => Some(WaitFor::Quiet),
            _ => None,
        };
        let most = match what {
            Some(WaitFor::Shows(_) | WaitFor::Goes(_)) => tools::MAX_TEXT_WAIT,
            _ => tools::MAX_WAIT,
        };
        let seconds = match given {
            _ if check => Some(0.0),
            None if !matches!(what, Some(WaitFor::Time)) => Some(tools::WAIT),
            seconds => seconds.filter(|seconds| *seconds > 0.0 && *seconds <= most),
        };
        let (Some(what), Some(seconds)) = (what, seconds) else {
            let why = match check {
                true => "check needs text to look for, once; to wait for it, use wait.".into(),
                false => format!(
                    "wait needs text to wait for, or gone with text to wait to go, up to seconds, \
                     at most {}; until \"quiet\" to wait for the page to settle, or seconds alone, \
                     at most {}.",
                    tools::MAX_TEXT_WAIT,
                    tools::MAX_WAIT
                ),
            };
            _ = reply.send(ToolResult::error(why));
            return self.in_flight.runs.push(run);
        };
        let logged = if check { "check" } else { "wait" };
        let before = next_entry_id();
        let may = self.stepping((&run.agent, run.connection), |agents| {
            agents.act_as(
                &run.agent,
                run.connection,
                run.tab,
                "snapshot",
                logged,
                &reply,
                cx,
            )
        });
        let entry = Some(self.logged).filter(|entry| *entry >= before);
        if may {
            let id = self.next_request;
            self.next_request += 1;
            let time = Duration::from_secs_f64(seconds);
            let started = cx.background_executor().now();
            let until = started + time;
            let mut wait = Wait {
                id,
                what,
                check,
                seconds,
                started,
                until,
                look: None,
                timer: None,
                entry: entry.unwrap_or(0),
            };
            match wait.what {
                WaitFor::Time => {
                    (wait.look, wait.timer) = (Some(reply), Some(self.look_after(id, time, cx)))
                }
                WaitFor::Quiet => self.look(
                    &run.agent,
                    run.connection,
                    run.tab,
                    PageAction::Quiet,
                    reply,
                ),
                _ => self.look(
                    &run.agent,
                    run.connection,
                    run.tab,
                    PageAction::Snapshot,
                    reply,
                ),
            }
            run.wait = Some(wait);
        }
        self.in_flight.runs.push(run);
    }

    fn waited(
        &mut self,
        run: &mut Run,
        mut wait: Wait,
        answer: ToolResult,
        cx: &mut Context<Self>,
    ) -> Option<ToolResult> {
        let (agent, connection) = (run.agent.clone(), run.connection);
        let (tab, seconds, entry) = (run.tab, wait.seconds, wait.entry);
        if let Some(site) = self.came_to(tab, cx) {
            return Some(ToolResult::text(fence::withheld(tab, &site)));
        }
        let show = run.show_now();
        let outline = self
            .outlines
            .get(&tab)
            .map(page::Outline::text)
            .unwrap_or_default();
        let now = cx.background_executor().now();
        let late = now >= wait.until;
        let every = (now.saturating_duration_since(wait.started) / 10).clamp(LOOK_EVERY, LOOK_MOST);
        let mut next = every.min(wait.until.saturating_duration_since(now));
        match &wait.what {
            WaitFor::Time => {
                let note = format!("Waited {seconds} s.");
                return Some(self.page_answer(&agent, connection, entry, tab, note, show, cx));
            }
            WaitFor::Quiet => match answer.text.starts_with(BUSY) {
                false if answer.text.starts_with(REQUESTS) => {
                    let note = REQUESTS.to_string();
                    return Some(self.page_answer(&agent, connection, entry, tab, note, show, cx));
                }
                false => {
                    let note = "The page settled.".to_string();
                    return Some(self.page_answer(&agent, connection, entry, tab, note, show, cx));
                }
                true if late => {
                    let note = format!("The page was still busy after {seconds} s.");
                    return Some(self.page_answer(&agent, connection, entry, tab, note, show, cx));
                }
                true => next = Duration::ZERO,
            },
            WaitFor::Shows(text) | WaitFor::Goes(text) => {
                let shows = outline.to_lowercase().contains(&text.to_lowercase());
                let goes = matches!(wait.what, WaitFor::Goes(_));
                let text = page::clip(text, 60);
                if wait.check {
                    return Some(match shows {
                        true => ToolResult::text(format!("“{text}” is on the page.")),
                        false => {
                            let why = format!("“{text}” isn't on the page.");
                            ToolResult::error(self.answer_with(&agent, tab, why, run.show, cx))
                        }
                    });
                }
                let said = match (goes, shows) {
                    (false, true) => Some((format!("“{text}” showed."), None)),
                    (true, false) => Some((format!("“{text}” went."), None)),
                    (false, false) if late => Some((
                        format!("“{text}” didn't show in {seconds} s."),
                        Some(Some(tools::Kind::DidntShow)),
                    )),
                    (true, true) if late => Some((
                        format!("“{text}” was still there after {seconds} s."),
                        Some(None),
                    )),
                    _ => None,
                };
                match said {
                    Some((why, Some(kind))) => {
                        let show = run.show;
                        let why = self.answer_with(&agent, tab, why, show, cx);
                        return Some(ToolResult {
                            kind,
                            ..ToolResult::error(why)
                        });
                    }
                    Some((note, None)) => {
                        return Some(
                            self.page_answer(&agent, connection, entry, tab, note, show, cx),
                        );
                    }
                    None => {}
                }
            }
        }
        let (look, answer) = mpsc::channel();
        run.step = answer;
        wait.look = Some(look);
        wait.timer = Some(self.look_after(wait.id, next, cx));
        run.wait = Some(wait);
        None
    }

    fn look_after(&self, id: u64, after: Duration, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |agents, cx| {
            cx.background_executor().timer(after).await;
            _ = agents.update(cx, |agents, cx| {
                let waiting = agents.in_flight.runs.iter_mut().find_map(|run| {
                    let wait = run.wait.as_mut().filter(|wait| wait.id == id)?;
                    let action = match wait.what {
                        WaitFor::Quiet => PageAction::Quiet,
                        _ => PageAction::Snapshot,
                    };
                    let (agent, connection) = (run.agent.clone(), run.connection);
                    Some((agent, connection, run.tab, action, wait.look.take()?))
                });
                let Some((agent, connection, tab, action, look)) = waiting else {
                    return;
                };
                if agents.came_to(tab, cx).is_some() {
                    _ = look.send(ToolResult::text(String::new()));
                    return agents.advance(cx);
                }
                let may = agents.stepping((&agent, connection), |agents| {
                    agents.may_look_again(&agent, connection, tab, "wait", &look, cx)
                });
                match may {
                    true => agents.look(&agent, connection, tab, action, look),
                    false => agents.advance(cx),
                }
            });
        })
    }

    fn look(
        &mut self,
        agent: &str,
        connection: u64,
        tab: u64,
        action: PageAction,
        reply: mpsc::Sender<ToolResult>,
    ) {
        let request = self.next_request;
        self.next_request += 1;
        let (note, show) = (String::new(), Show::Nothing);
        let acting = Acting {
            agent: agent.into(),
            connection,
            call: 0,
            did: None,
            tab,
            element: 0,
            note,
            show,
            opened: false,
            field: String::new(),
            reply,
            opened_tabs: vec![],
            wait: None,
            entry: 0,
            clicked: false,
            searched: false,
            stale: false,
        };
        self.in_flight.acting.insert(request, acting);
        self.act_in_page(agent, tab, request, action, 0, "");
    }

    fn act_in_page(
        &self,
        agent: &str,
        tab: u64,
        request: u64,
        action: PageAction,
        element: i64,
        text: &str,
    ) {
        IN_PAGE.set(true);
        self.browser
            .page(agent, tab, request, action, element, text);
        IN_PAGE.set(false);
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let mut at = 0;
        while at < self.in_flight.runs.len() {
            match self.in_flight.runs[at].step.try_recv() {
                Err(mpsc::TryRecvError::Empty) => at += 1,
                Err(mpsc::TryRecvError::Disconnected) => _ = self.in_flight.runs.remove(at),
                Ok(answer) => {
                    let mut run = self.in_flight.runs.remove(at);
                    let answer = match run.wait.take() {
                        Some(wait) if !answer.error => {
                            match self.waited(&mut run, wait, answer, cx) {
                                Some(answer) => answer,
                                None => {
                                    self.in_flight.runs.push(run);
                                    continue;
                                }
                            }
                        }
                        _ => answer,
                    };
                    let n = run.done.len() + 1;
                    if answer.error {
                        let so_far = run_so_far(&run.done);
                        let why = format!("Step {n} failed: {}{so_far}", answer.text);
                        _ = run.reply.send(ToolResult::error(why));
                    } else if run.steps.is_empty() || answer.closed {
                        let done = run.done.iter().map(|note| format!("{note}\n"));
                        let done: String = done.collect();
                        let last = match (&answer.image, answer.text.is_empty()) {
                            (Some(_), true) => "Took a screenshot of the page.",
                            _ => answer.text.as_str(),
                        };
                        let text = format!("Ran {n} steps.\n{done}{n}. {last}");
                        _ = run.reply.send(ToolResult { text, ..answer });
                    } else {
                        let note = answer.text.split("\n\n").next().unwrap_or_default();
                        run.done.push(format!("{n}. {note}"));
                        self.next_step(run, cx);
                    }
                    at = 0;
                }
            }
        }
    }

    fn tabs_listed(&self, agent: &str, cx: &App) -> Vec<TabInfo> {
        let mut tabs = self.browser.agent_tabs(agent, cx);
        tabs.retain(|tab| !self.withheld(agent, tab.id));
        let came: HashSet<u64> = (tabs.iter())
            .filter(|tab| self.came_to(tab.id, cx).is_some())
            .map(|tab| tab.id)
            .collect();
        (tabs.into_iter())
            .filter_map(|tab| match self.browser.off_limits(tab.id, cx) {
                None | Some(NOT_WEB_PAGE) if self.held.contains_key(&tab.id) => Some(TabInfo {
                    title: WITH_THE_USER.into(),
                    url: "".into(),
                    ..tab
                }),
                None if came.contains(&tab.id) => Some(TabInfo {
                    title: fence::LISTED.into(),
                    url: "".into(),
                    ..tab
                }),
                None => Some(tab),
                Some(NOT_WEB_PAGE) => Some(TabInfo {
                    title: OFF_THE_WEB.into(),
                    url: "".into(),
                    ..tab
                }),
                Some(_) => None,
            })
            .collect()
    }

    fn tab_for(
        &mut self,
        agent: &str,
        connection: u64,
        arguments: &Value,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let refused = match tools::tab_argument(arguments) {
            Ok(Some(tab)) => return Some(tab),
            Ok(None) => match self.default_tab(agent, connection, cx) {
                Ok(tab) => return Some(tab),
                Err(refused) => refused,
            },
            Err(why) => Refused::new(why),
        };
        _ = reply.send(refused.into());
        None
    }

    fn sign_in_hand_off(
        &mut self,
        agent: &str,
        connection: u64,
        call: u64,
        tab: u64,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> Result<(), mpsc::Sender<ToolResult>> {
        let Some((DialogKind::SignIn, from)) = self.dialogs.get(&tab) else {
            return Err(reply);
        };
        let why = sign_in_why(from, &self.agent_name(agent));
        let (life, actions) = self.held_step(tab, held::Event::HandOff);
        if life != held::Life::HandedOff || !self.browser.hand_off(agent, tab) {
            return Err(reply);
        }
        let site = site(&self.browser.tab(tab, cx).url);
        self.note_page(agent, (connection, tab), "hand_off", &site, "");
        log!("browser: agent {agent} hands off {tab}: {why}");
        let question = self.next_request;
        self.next_request += 1;
        let held = Held {
            agent: agent.into(),
            connection,
            call,
            why,
            question,
            back: None,
            reply: Some(Waiter::Call(reply)),
            timer: None,
            step: Step::SignIn,
        };
        self.hold(tab, held);
        self.carry(tab, held::Event::HandOff, life, actions, cx);
        Ok(())
    }

    fn hold(&mut self, tab: u64, held: Held) {
        self.unkept.mark(tab);
        self.unkept.user_had(tab);
        self.held.insert(tab, held);
    }

    fn unshown(&mut self, act: &mut Act, element: &page::Element, tab: u64) {
        if !element.shows_typed() {
            self.unkept.mark(tab);
            act.asks.clear();
        }
    }

    pub fn tab_state(
        &mut self,
        tab: u64,
        url: &str,
        loading: bool,
        fine: bool,
        cx: &mut Context<Self>,
    ) {
        let holding = self.held.contains_key(&tab);
        self.unkept.state(tab, url, loading, holding);
        if !loading
            && let Some((key, call)) = self.loading_late.remove(&tab)
            && fine
        {
            self.opened_late(&key, call, &site(url), cx);
        }
    }

    pub fn tab_loaded(&mut self, tab: u64, url: &str, cx: &mut Context<Self>) {
        let holding = self.held.contains_key(&tab);
        self.unkept.loaded(tab, holding);
        if url.starts_with("chrome-error:") {
            return;
        }
        if !self.dialogs.contains_key(&tab) && self.signed_in.remove(&tab) {
            self.moved_on(tab, cx);
        }
    }

    pub fn page_dialog_answered(&mut self, tab: u64, accept: bool) {
        let handed = (self.held.get(&tab)).is_some_and(|held| held.life() == held::Life::HandedOff);
        let sign_in = matches!(self.dialogs.get(&tab), Some((DialogKind::SignIn, _)));
        match accept && sign_in && handed {
            true => self.signed_in.insert(tab),
            false => self.signed_in.remove(&tab),
        };
    }

    pub fn keeps_picture(&self, tab: u64, cx: &App) -> bool {
        self.keeps_picture_at(tab, &self.browser.tab(tab, cx).url, cx)
    }

    pub fn keeps_picture_at(&self, tab: u64, url: &str, cx: &App) -> bool {
        let withheld = (self.tasks.tasks.iter())
            .filter_map(|task| task.session.as_ref())
            .any(|session| session.withheld && session.tabs.contains(&tab));
        let sign_in = matches!(self.dialogs.get(&tab), Some((DialogKind::SignIn, _)))
            || self
                .held
                .get(&tab)
                .is_some_and(|held| held.step == Step::SignIn)
            || sign_in::quiet(tab);
        !(self.held.contains_key(&tab)
            || self.unkept.marked(tab)
            || withheld
            || sign_in
            || self.came_to_at(tab, url, cx).is_some())
    }

    pub fn held_page(&mut self, tab: u64, page: HeldPage, cx: &mut Context<Self>) {
        if !page.users_step() {
            self.moved_on(tab, cx);
        }
    }

    fn moved_on(&mut self, tab: u64, cx: &mut Context<Self>) {
        let handed = (self.held.get(&tab)).is_some_and(|held| held.life() == held::Life::HandedOff);
        self.let_go(tab, held::Event::MovedOn, cx);
        if handed {
            let stops = (self.tasks.tasks.iter_mut()).flat_map(|task| task.stops.iter_mut());
            for stop in stops.filter(|stop| stop.tab == tab) {
                stop.settled = true;
            }
            cx.notify();
        }
    }

    pub fn hand_back(&mut self, tab: u64, cx: &mut Context<Self>) {
        if (self.held.get(&tab)).is_some_and(|held| held.life().waits()) {
            self.let_go(tab, held::Event::HandBack, cx);
        }
    }

    pub fn held_files_chosen(&mut self, tab: u64, cx: &mut Context<Self>) {
        let upload = self.held.get(&tab).is_some_and(|hold| {
            matches!(hold.step, Step::Files { .. }) && hold.life() == held::Life::HandedOff
        });
        if upload {
            self.let_go(tab, held::Event::HandBack, cx);
        }
    }

    fn went(&mut self, tab: u64, agent: &str, gone: Gone) {
        self.gone.insert(tab, (agent.into(), gone));
        while self.gone.len() > GONE_KEPT {
            let Some(&oldest) = self.gone.keys().min() else {
                break;
            };
            self.gone.remove(&oldest);
        }
    }

    pub fn tab_closed(&mut self, tab: u64, cx: &mut Context<Self>) {
        self.unkept.closed(tab);
        self.loading_late.remove(&tab);
        self.sign_in_tab_closed(tab, cx);
        self.dialogs.remove(&tab);
        self.signed_in.remove(&tab);
        self.cleared.remove(&tab);
        self.profile_tab_closed(tab);
        self.sensitive_closed(tab);
        self.left(tab, Gone::Closed);
        self.forget_handed(tab);
        self.let_go(tab, held::Event::Closed, cx);
    }

    pub fn page_dialog(
        &mut self,
        tab: u64,
        kind: Option<DialogKind>,
        message: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = kind else {
            self.dialogs.remove(&tab);
            return;
        };
        if kind == DialogKind::SignIn {
            self.signed_in.remove(&tab);
        }
        let from = match kind {
            DialogKind::SignIn => message.lines().next().unwrap_or_default().into(),
            _ => String::new(),
        };
        if self.dialogs.insert(tab, (kind, from)).is_some() {
            return;
        }
        let space = self.browser.space_of(tab, cx);
        let agent = (self.live.iter())
            .find(|agent| space != 0 && self.browser.agent_spaces(agent).contains(&space))
            .cloned();
        if let Some(agent) = agent {
            let site = site(&self.browser.tab(tab, cx).url);
            self.note_page(
                &agent,
                (self.holder(&agent, tab), tab),
                "page_dialog",
                &site,
                "",
            );
            cx.notify();
        }
    }

    pub fn space_changed(&mut self, space: u64, cx: &mut Context<Self>) {
        let tabs = self.browser.space_tab_ids(space, cx);
        let moved: Vec<u64> = (self.tasks.tasks.iter())
            .filter_map(|task| task.session.as_ref())
            .filter(|session| {
                (session.members()).any(|member| self.browser.agent_spaces(member).contains(&space))
            })
            .flat_map(|session| session.tabs.iter().copied())
            .filter(|tab| !tabs.contains(tab) && self.browser.space_of(*tab, cx) != 0)
            .collect();
        for tab in moved {
            self.left(tab, Gone::Moved);
        }
        self.handed_left(space, &tabs, cx);
        if self.held.is_empty() {
            return;
        }
        let left: Vec<u64> = (self.held.iter())
            .filter(|(tab, held)| {
                !tabs.contains(tab) && self.browser.agent_space(&held.agent) == space
            })
            .map(|(&tab, _)| tab)
            .collect();
        for tab in left {
            let event = match self.browser.space_of(tab, cx) {
                0 => held::Event::Closed,
                _ => held::Event::Moved,
            };
            self.let_go(tab, event, cx);
        }
    }

    fn held_step(&self, tab: u64, event: held::Event) -> (held::Life, held::Actions) {
        let life = self.held.get(&tab).map_or(held::Life::Free, Held::life);
        held::step(life, event)
    }

    fn let_go(&mut self, tab: u64, event: held::Event, cx: &mut Context<Self>) {
        let (life, actions) = self.held_step(tab, event);
        self.carry(tab, event, life, actions, cx);
    }

    fn carry(
        &mut self,
        tab: u64,
        event: held::Event,
        life: held::Life,
        actions: held::Actions,
        cx: &mut Context<Self>,
    ) {
        use held::Actions as A;
        let (agent, connection, call) = (self.held.get(&tab))
            .map_or((String::new(), 0, 0), |held| {
                (held.agent.clone(), held.connection, held.call)
            });
        self.held_lines(tab, event, life);
        let mut told = None;
        if actions.has(A::ANSWER) || actions.has(A::DROP) {
            let held = self
                .held
                .get_mut(&tab)
                .expect("a call waits on it, so it's held");
            let reply = held.reply.take();
            (held.back, held.timer) = (None, None);
            if let Some(reply) = reply
                && actions.has(A::ANSWER)
            {
                let mut answer = answer_of(tab, event);
                if held.step == Step::SignIn {
                    answer.text = format!("{SIGNED_IN} {}", answer.text);
                }
                match reply {
                    Waiter::Call(reply) => _ = reply.send(answer),
                    Waiter::Thread if !matches!(event, held::Event::Stop { .. }) => {
                        told = Some(answer.text)
                    }
                    Waiter::Thread => {}
                }
            }
        }
        if life == held::Life::Free {
            self.held.remove(&tab);
        }
        if life != held::Life::HandedOff {
            self.signed_in.remove(&tab);
        }
        if actions.has(A::TIMER) {
            let question = self.held.get(&tab).map_or(0, |held| held.question);
            let timer = self.handoff_timer(tab, question, cx);
            if let Some(held) = self.held.get_mut(&tab) {
                held.timer = Some(timer);
            }
        }
        if actions.has(A::HAND_BACK) {
            self.browser.hand_back(tab);
        }
        if event == held::Event::MovedOn && actions.has(A::ANSWER) {
            self.trace_moved_on(&agent, (connection, call), tab, cx);
        }
        if let Some(text) = told {
            self.tell_back(&agent, text, cx);
        }
        if actions.has(A::NOTE) {
            match event {
                held::Event::HandBack => log!("browser: agent {agent} handed back {tab}"),
                held::Event::Timer => {
                    log!("browser: agent {agent} handoff {tab} with no hand back")
                }
                _ => log!("browser: agent {agent} held {tab} {}", event.way()),
            }
            let site = site(&self.browser.tab(tab, cx).url);
            self.note_page(&agent, (connection, tab), event.way(), &site, "");
        }
        if actions.has(A::CARD) {
            cx.notify();
        }
    }

    pub fn stop_agent(&mut self, agent: &str, cx: &mut Context<Self>) {
        log!("browser: agent {agent} stopped");
        let stop = held::Event::Stop { holder: true };
        for reply in self.cancel_in_flight(|whose, _| whose == agent, stop, cx) {
            _ = reply.send(ToolResult::failed(tools::Kind::Stopped, STOPPED));
        }
        self.browser.disconnected(agent, cx);
        match Client::from_id(agent) {
            Some(_) => {
                log!("browser: agent {agent} stopped by the user");
                if let Some((server, _)) = &self.server {
                    server.stop(agent);
                }
                self.note(agent, 0, "stopped by the user", "", "");
                self.session_stopped(agent, cx);
                if agent == Client::Command.id() {
                    self.live.remove(agent);
                }
            }
            None => self.note(agent, 0, "stopped", "", ""),
        }
        self.advance(cx);
        cx.notify();
    }

    fn cancel_in_flight(
        &mut self,
        whose: impl Fn(&str, u64) -> bool,
        held: held::Event,
        cx: &mut Context<Self>,
    ) -> Vec<mpsc::Sender<ToolResult>> {
        let mut replies = self.cancel_calls(|of| whose(of.agent, of.connection));
        replies.extend(self.forget_opens(&whose));
        let tabs = (self.held.iter())
            .filter(|(_, each)| whose(&each.agent, each.connection))
            .map(|(&tab, _)| tab)
            .collect::<Vec<_>>();
        for tab in tabs {
            self.let_go(tab, held, cx);
        }
        replies
    }

    fn cancel_calls(&mut self, which: impl Fn(Of) -> bool) -> Vec<mpsc::Sender<ToolResult>> {
        let Cancelled { replies, typed } = self.in_flight.cancel(which);
        for (agent, call) in typed {
            self.mark_typing(&agent, call, false);
        }
        replies
    }

    fn held_from(&self, agent: &str) -> Vec<u64> {
        let held = self.held.iter().filter(|(_, held)| held.agent == agent);
        held.map(|(&tab, _)| tab).collect()
    }

    pub fn status(&self) -> Vec<Status> {
        let mut agents: Vec<&str> = (self.doing.keys().map(String::as_str))
            .filter(|agent| self.live.contains(*agent))
            .collect();
        agents.extend(self.held.values().map(|held| held.agent.as_str()));
        agents.sort();
        agents.dedup();
        (agents.into_iter())
            .map(|agent| {
                let mut held: Vec<(u64, SharedString)> = (self.held.iter())
                    .filter(|(_, held)| held.agent == agent)
                    .map(|(&tab, held)| (tab, held.why.clone().into()))
                    .collect();
                held.sort();
                Status {
                    agent: agent.to_string().into(),
                    name: self.agent_name(agent),
                    space: self.browser.agent_space(agent),
                    doing: self.doing.get(agent).cloned().unwrap_or_default(),
                    held,
                }
            })
            .collect()
    }

    fn page_tool(
        &mut self,
        agent: &str,
        connection: u64,
        call: u64,
        tool: &str,
        tab: u64,
        arguments: &Value,
        show: Show,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let by = (agent, connection, call, tool, tab);
        self.page_tool_at(by, arguments, show, reply, None, cx)
    }

    fn page_tool_at(
        &mut self,
        (agent, connection, call, tool, tab): (&str, u64, u64, &str, u64),
        arguments: &Value,
        show: Show,
        reply: mpsc::Sender<ToolResult>,
        at: Option<point::At>,
        cx: &mut Context<Self>,
    ) {
        let host = site(&self.browser.tab(tab, cx).url);
        if let Some(why) = self.off_limits(agent, tab, cx) {
            self.note_page(agent, (connection, tab), point::logged(tool), &host, why);
            _ = reply.send(off_limits_refused(why).into());
            return;
        }
        if at.is_none() && tools::POSITION.contains(&tool) {
            let by = (agent, connection, call, tool, tab);
            return self.point(by, arguments, show, reply);
        }
        let string = |name: &str| {
            arguments
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let element = match (&at, string("ref")) {
            (Some(at), _) => at.found.first().cloned().flatten(),
            (None, Some(name)) => match self.refs.get(&tab).and_then(|refs| refs.get(&name)) {
                Some(element) => Some(element.clone()),
                None => {
                    _ = reply.send(ToolResult::failed(
                        tools::Kind::NotFound,
                        format!(
                            "There's no element {name} in tab {tab}. Use a ref from its latest \
                             outline."
                        ),
                    ));
                    return;
                }
            },
            (None, None) => None,
        };
        let point = at.as_ref().map(|at| at.points[0]);
        let at_point = point.map_or(String::new(), |point| format!(" at {point}"));
        let label = |element: &page::Element| match element.name.is_empty() {
            true => element.role.clone(),
            false => page::curly(&element.name, 60),
        };
        let mut act = Act {
            agent: agent.into(),
            connection,
            call,
            action: "snapshot",
            searched: std::mem::take(&mut self.ctx.searched),
            strand: self.ctx.strand.clone().unwrap_or_default(),
            tab,
            url: String::new(),
            page: PageAction::Snapshot,
            element: element.as_ref().map_or(0, |element| element.node),
            text: String::new(),
            note: String::new(),
            show,
            field: String::new(),
            what: String::new(),
            asks: String::new(),
            download: 0,
            started_in: 0,
            file: None,
            give: Vec::new(),
            requests: Vec::new(),
            wait: None,
            did: None,
            fenced: Fenced::No,
            reply,
        };
        let mut risk = None;
        let mut sends = false;
        let sensitive = self.sensitive_why(&act, &host, cx).is_some();
        match tool {
            "navigate" => {
                act.show = show.whole();
                let Some(wait) = wait_text(arguments, &act.reply) else {
                    return;
                };
                act.wait = wait;
                let url = string("url").unwrap_or_default();
                match url.trim() {
                    "back" => {
                        (act.action, act.page, act.note) =
                            ("back", PageAction::Back, "Went back.".into())
                    }
                    "forward" => {
                        (act.action, act.page, act.note) =
                            ("forward", PageAction::Forward, "Went forward.".into())
                    }
                    _ => {
                        let Some(url) = self.url_argument(arguments, &act.reply) else {
                            return;
                        };
                        let to = site(&url);
                        act.action = "navigate";
                        act.page = PageAction::Quiet;
                        act.what = format!("open {to}");
                        act.url = url;
                        if !is_web(&act.url) {
                            let refused = Refused::of(tools::Kind::NotWebPage, WEB_ONLY);
                            return self.refuse(act, &to, refused, cx);
                        }
                        let risk = self.opening(&mut act, &to, cx);
                        return self.check(act, to, risk, cx);
                    }
                }
            }
            "snapshot" => {
                act.show = match (show, &element) {
                    (Show::Nothing, _) => Show::Nothing,
                    (_, Some(element)) => Show::Element(element.node),
                    (_, None) => Show::Full,
                };
                act.element = 0;
            }
            "screenshot" => (act.action, act.page) = ("screenshot", PageAction::Screenshot),
            "click" | "click_at" => {
                act.action = "click";
                act.page = PageAction::Click;
                sends = true;
                match (&element, point) {
                    (Some(element), _) => {
                        act.note =
                            format!("Clicked {} {}{at_point}.", element.role, label(element));
                        act.say(&host, |on| format!("click {}{on}", label(element)));
                        risk = self.click_risk(tab, &host, element, sensitive);
                    }
                    (None, Some(point)) => {
                        act.note =
                            format!("Clicked at {point}, where nothing on the page is named.");
                        act.say(&host, |on| format!("click at {point}{on}"));
                    }
                    (None, None) => {
                        _ = act.reply.send(ToolResult::error("click needs a ref."));
                        return;
                    }
                }
                if let Some(at) = &at {
                    act.page = PageAction::ClickAt;
                    act.text = tools::point_text(&at.points);
                }
            }
            "drag" => {
                let Some(at) = &at else {
                    _ = act.reply.send(ToolResult::error("drag needs two points."));
                    return;
                };
                act.action = "drag";
                act.page = PageAction::Drag;
                sends = true;
                let to = at.found.get(1).cloned().flatten();
                let end = |found: &Option<page::Element>, point: &tools::Point| match found {
                    Some(element) => label(element),
                    None => point.to_string(),
                };
                let (from, to_words) = (end(&element, &at.points[0]), end(&to, &at.points[1]));
                act.note = format!("Dragged {from} to {to_words}.");
                act.say(&host, |on| format!("drag {from} to {to_words}{on}"));
                risk = [&element, &to]
                    .into_iter()
                    .flatten()
                    .find_map(|element| self.click_risk(tab, &host, element, sensitive));
                let to = to.as_ref().map_or(0, |element| element.node);
                act.text = format!("{} {to}", tools::point_text(&at.points));
            }
            "type" | "type_at" => {
                let Some(text) = string("text").filter(|_| element.is_some() || at.is_some())
                else {
                    _ = act
                        .reply
                        .send(ToolResult::error("type needs a ref and text."));
                    return;
                };
                act.action = "type";
                if element.as_ref().is_some_and(|element| element.password) {
                    let refused = Refused::of(tools::Kind::Password, PASSWORDS);
                    return self.refuse(act, &host, refused, cx);
                }
                if element
                    .as_ref()
                    .is_some_and(|element| element.role == "ColorWell")
                {
                    _ = act.reply.send(ToolResult::error(COLOR_SHUT));
                    return;
                }
                let submit = arguments
                    .get("submit")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                act.page = match (at.is_some(), submit) {
                    (false, true) => PageAction::TypeSubmit,
                    (false, false) => PageAction::Type,
                    (true, true) => PageAction::TypeAtSubmit,
                    (true, false) => PageAction::TypeAt,
                };
                let entered = if submit { " and pressed Enter" } else { "" };
                act.note = match (&element, point) {
                    (Some(element), _) => {
                        format!("Typed into {}{at_point}{entered}.", label(element))
                    }
                    (None, point) => format!(
                        "Typed at {}{entered}, where nothing on the page is named.",
                        point.map_or(String::new(), |point| point.to_string())
                    ),
                };
                act.say(&host, |on| format!("send {}{on}", page::curly(&text, 60)));
                let outline = self.outlines.get(&tab);
                let broken = text.contains(['\n', '\r'])
                    && (element.as_ref()).is_some_and(|element| {
                        outline.is_some_and(|outline| outline.is_editor(element.node))
                    });
                let enter = submit || broken;
                sends = enter;
                let pressing = (enter.then(|| {
                    page::pressing_risk(&host, sensitive, outline, "Enter", element.as_ref())
                }))
                .flatten();
                let into = element.as_ref().map_or(at_point.trim().to_string(), label);
                self.unkept.entered(tab, &into);
                risk = match pressing {
                    Some(pressing) => {
                        let control = label(&pressing.control);
                        let typed = format!("{} into {into}", page::curly(&text, 60));
                        act.say(&host, |on| match pressing.surely {
                            true => {
                                format!("press Enter to click {control}{on} after typing {typed}")
                            }
                            false => format!(
                                "press Enter, which may click {control}{on}, after typing {typed}"
                            ),
                        });
                        Some(pressing.why)
                    }
                    None => (enter.then(|| page::risk(&host, "send", false, sensitive))).flatten(),
                };
                match &element {
                    Some(element) => self.unshown(&mut act, element, tab),
                    None => {
                        self.unkept.mark(tab);
                        act.asks.clear();
                    }
                }
                act.text = match &at {
                    Some(at) => format!("{}\n{text}", tools::point_text(&at.points)),
                    None => text,
                };
            }
            "select" => {
                let option = string("option").unwrap_or_default().trim().to_string();
                let Some(element) = element.as_ref().filter(|_| !option.is_empty()) else {
                    _ = act
                        .reply
                        .send(ToolResult::error("select needs a ref and an option."));
                    return;
                };
                act.action = "select_option";
                act.page = PageAction::Select;
                sends = true;
                act.field = match element.name.is_empty() {
                    true => element.role.clone(),
                    false => format!("{} {}", element.role, label(element)),
                };
                let chose = page::curly(&page::one_line(&option), 60);
                act.note = format!("Chose {chose} in the {}.", act.field);
                act.say(&host, |on| {
                    format!("choose {chose} in {}{on}", label(element))
                });
                let outline = self.outlines.get(&tab);
                let message = outline.is_some_and(|outline| outline.sends_message(element.form));
                risk = page::risk(&host, &element.name, message, sensitive)
                    .or_else(|| page::risk(&host, &option, message, sensitive));
                self.unkept.entered(tab, &act.field);
                self.unshown(&mut act, element, tab);
                act.text = option;
            }
            "press_key" => {
                let key = string("key").unwrap_or_default();
                if !page::KEYS.contains(&key.as_str()) {
                    let keys = page::KEYS.join(", ");
                    _ = act
                        .reply
                        .send(ToolResult::error(format!("key is one of {keys}.")));
                    return;
                }
                act.action = "press_key";
                act.page = PageAction::Key;
                self.unkept.entered(tab, "");
                sends = true;
                act.note = format!("Pressed {key}.");
                act.say(&host, |on| {
                    format!("press Enter, which may send a form{on}")
                });
                let outline = self.outlines.get(&tab);
                risk = match page::pressing_risk(&host, sensitive, outline, &key, None) {
                    Some(pressing) => {
                        let control = label(&pressing.control);
                        act.say(&host, |on| match pressing.surely {
                            true => format!("press {key} to click {control}{on}"),
                            false => format!("press {key}, which may click {control}{on}"),
                        });
                        Some(pressing.why)
                    }
                    None => (key == "Enter")
                        .then(|| page::risk(&host, "send", false, sensitive))
                        .flatten(),
                };
                act.text = key;
            }
            _ => {
                let direction = string("direction");
                let up = direction.as_deref() == Some("up");
                let way = if up { "up" } else { "down" };
                act.action = "scroll";
                act.page = if up {
                    PageAction::ScrollUp
                } else {
                    PageAction::ScrollDown
                };
                act.note = match (&element, direction) {
                    (Some(element), None) => {
                        act.page = PageAction::ScrollTo;
                        format!("Scrolled to {}.", label(element))
                    }
                    (Some(element), Some(_)) => format!("Scrolled {way} in {}.", label(element)),
                    (None, _) => format!("Scrolled {way}."),
                };
            }
        }
        if sends
            && risk != Some(page::ORDER)
            && self
                .fence_in(&self.fence_profile(&act, cx), &host)
                .is_some()
        {
            risk = Some(FENCED);
        }
        if matches!(act.action, "snapshot" | "screenshot" | "scroll") {
            let Some(looked) = self.read_or_stop(act, cx) else {
                return;
            };
            act = looked;
        }
        self.check(act, host, risk, cx);
    }

    fn opening(&self, act: &mut Act, site: &str, cx: &App) -> Option<&'static str> {
        match self.fence_in(&self.fence_profile(act, cx), site) {
            Some(entry) => {
                act.fenced = Fenced::Open(entry);
                Some(FENCED)
            }
            None => (self.sensitive_why(act, site, cx)).map(|_| page::SENSITIVE),
        }
    }

    fn search(&mut self, mut call: Call, cx: &mut Context<Self>) {
        let words = (call.arguments.get("words").and_then(Value::as_str))
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        if words.is_empty() {
            _ = call
                .reply
                .send(ToolResult::error("words are what to search for."));
            return;
        }
        let space = self.space(&call.agent, cx);
        let Some(url) = self.browser.search_url(space, &words) else {
            _ = call.reply.send(ToolResult::error(
                "There's no search engine to search with.",
            ));
            return;
        };
        let named = match tools::tab_argument(&call.arguments) {
            Ok(tab) => tab.is_some(),
            Err(not_a_tab) => {
                _ = call.reply.send(ToolResult::error(not_a_tab));
                return;
            }
        };
        if let Some(arguments) = call.arguments.as_object_mut() {
            arguments.remove("words");
            arguments.insert("url".into(), url.into());
        }
        call.tool = match named {
            true => "navigate",
            false => "open_tab",
        }
        .into();
        self.searching(true, |agents| agents.dispatch(call, cx));
    }

    fn url_argument(&self, arguments: &Value, reply: &mpsc::Sender<ToolResult>) -> Option<String> {
        let typed = arguments
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let url = (!typed.trim().is_empty())
            .then(|| self.browser.url_for(typed))
            .flatten();
        if url.is_none() {
            _ = reply.send(ToolResult::error("url is a URL, or words to search for."));
        }
        url
    }

    fn check(
        &mut self,
        mut act: Act,
        site: String,
        why: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        act.did = why.and_then(Did::of);
        let tier = (self.judged_task(&act)).map_or(tier::Tier::default(), |task| task.tier);
        let sensitive = self.sensitive_why(&act, &site, cx);
        let why = Self::why_of(&act, sensitive, why).map(|why| match why {
            tier::Why::Fenced => why,
            _ if self.said_never(&act.agent, &site) => tier::Why::Never,
            _ => why,
        });
        let why = why.filter(|why| !self.said_always(&act.agent, &site, *why));
        self.judged(&act.agent, act.connection, act.call, why);
        match why {
            Some(why) if !tier.allows(why) => self.stopped(act, site, why, tier, cx),
            _ if act.action == "request" => self.send(act, true, cx),
            _ => self.run(act, cx),
        }
    }

    fn upload(
        &mut self,
        agent: &str,
        connection: u64,
        call: u64,
        tab: u64,
        arguments: &Value,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let host = site(&self.browser.tab(tab, cx).url);
        if let Err(refused) = self.may_act(agent, tab, "upload", cx) {
            let logged = self.log_words(tab, &refused.why, cx);
            self.note_page(agent, (connection, tab), "upload", &host, &logged);
            cx.notify();
            _ = reply.send(refused.into());
            return;
        }
        let Some(name) = arguments.get("ref").and_then(Value::as_str) else {
            _ = reply.send(ToolResult::error("upload needs a ref."));
            return;
        };
        #[cfg(unix)]
        let give = match self.upload_files(agent, arguments) {
            None => Vec::new(),
            Some(Ok(files)) => files,
            Some(Err(told)) => {
                _ = reply.send(ToolResult::error(told));
                return;
            }
        };
        #[cfg(not(unix))]
        let give = Vec::new();
        let Some(element) = self.refs.get(&tab).and_then(|refs| refs.get(name)) else {
            _ = reply.send(ToolResult::error(format!(
                "There's no element {name} in tab {tab}. Use a ref from its latest outline."
            )));
            return;
        };
        let node = element.node;
        self.current.insert((agent.into(), connection), tab);
        let request = self.next_request;
        self.next_request += 1;
        let mut act = act_of(agent, connection, call, tab, reply);
        (act.action, act.page, act.element) = ("upload", PageAction::FileField, node);
        act.give = give;
        self.in_flight.describing.insert(request, act);
        self.act_in_page(agent, tab, request, PageAction::FileField, node, "");
    }

    fn file_field_described(
        &mut self,
        act: Act,
        text: String,
        error: Option<Failure>,
        cx: &mut Context<Self>,
    ) {
        let host = site(&self.browser.tab(act.tab, cx).url);
        if let Some(failure) = error {
            self.note_page(
                &act.agent,
                (act.connection, act.tab),
                "upload",
                &host,
                &text,
            );
            cx.notify();
            _ = act.reply.send(ToolResult {
                kind: failure.kind(),
                ..ToolResult::error(text)
            });
            return;
        }
        let field: Value = serde_json::from_str(&text).unwrap_or_default();
        let id = field.get("field").and_then(Value::as_f64).unwrap_or(0.0) as u64;
        #[cfg(unix)]
        if !act.give.is_empty() {
            let many = field.get("many").and_then(Value::as_bool) == Some(true);
            return self.put_files(act, id, many, cx);
        }
        self.browser.file_field_drop(id);
        let label = field.get("label").and_then(Value::as_str).unwrap_or("");
        let label = page::clip(&request::plain(label), 60);
        let many = field.get("many").and_then(Value::as_bool) == Some(true);
        let files = match many {
            true => "files",
            false => "a file",
        };
        let why = match label.is_empty() {
            true => format!("Choose {files}."),
            false => format!("Choose {files} for “{label}”."),
        };
        let Act {
            agent,
            connection,
            call,
            tab,
            reply,
            ..
        } = act;
        let (life, actions) = self.held_step(tab, held::Event::HandOff);
        if life != held::Life::HandedOff || !self.browser.hand_off(&agent, tab) {
            _ = reply.send(ToolResult::failed(
                tools::Kind::Yours,
                "The tab is the user's already.",
            ));
            return;
        }
        self.note_page(&agent, (connection, tab), "upload", &host, "");
        log!("browser: agent {agent} hands off {tab}: {why}");
        let question = self.next_request;
        self.next_request += 1;
        let held = Held {
            agent,
            connection,
            call,
            why,
            question,
            back: None,
            reply: Some(Waiter::Call(reply)),
            timer: None,
            step: Step::Files { many },
        };
        self.hold(tab, held);
        self.carry(tab, held::Event::HandOff, life, actions, cx);
        cx.notify();
    }

    fn handoff_timer(&self, tab: u64, question: u64, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |agents, cx| {
            cx.background_executor()
                .timer(Waits::launch().handoff)
                .await;
            _ = agents.update(cx, |agents, cx| {
                if agents
                    .held
                    .get(&tab)
                    .is_some_and(|held| held.question == question)
                {
                    agents.let_go(tab, held::Event::Timer, cx);
                }
            });
        })
    }

    pub fn grants(&self, agent: &str) -> Vec<(SharedString, bool)> {
        let mut grants: Vec<(SharedString, bool)> = (self.grants.get(agent).into_iter())
            .flatten()
            .map(|(site, &may)| (site.clone().into(), may))
            .collect();
        grants.sort();
        grants
    }

    pub fn granted(&self) -> Vec<(String, SharedString, bool)> {
        let mut granted: Vec<(String, SharedString, bool)> = (self.grants.iter())
            .flat_map(|(agent, sites)| {
                (sites.iter()).map(|(site, &may)| (agent.clone(), site.clone().into(), may))
            })
            .collect();
        granted.sort();
        granted
    }

    pub fn answers_name(&self, agent: &str) -> String {
        if let Some(client) = Client::from_id(agent) {
            return client.name().to_string();
        }
        match (runner::Cli::ALL.into_iter()).find(|&cli| task_answers(cli) == agent) {
            Some(cli) => format!("{} threads", cli.name()),
            None => agent.to_string(),
        }
    }

    pub fn fenced(&self, profile: &str) -> &[String] {
        self.fenced.get(profile).map_or(&[], Vec::as_slice)
    }

    pub fn fence(&mut self, profile: &str, typed: &str, cx: &mut Context<Self>) -> Option<String> {
        let host = fence::host_of(typed)?;
        let hosts = self.fenced.entry(profile.to_string()).or_default();
        if !hosts.contains(&host) {
            hosts.push(host.clone());
            self.save();
            log!("browser: agents fenced {host} in {profile}");
            cx.notify();
        }
        Some(host)
    }

    pub fn unfence(&mut self, profile: &str, host: &str, cx: &mut Context<Self>) {
        let Some(hosts) = self.fenced.get_mut(profile) else {
            return;
        };
        let before = hosts.len();
        hosts.retain(|each| each != host);
        if hosts.len() == before {
            return;
        }
        if hosts.is_empty() {
            self.fenced.remove(profile);
        }
        let in_profile: Vec<u64> = (self.cleared.keys().copied())
            .filter(|&tab| self.profile_of_tab(tab, cx) == profile)
            .collect();
        for tab in in_profile {
            if self
                .cleared
                .get(&tab)
                .is_some_and(|cleared| cleared.entry == host)
            {
                self.cleared.remove(&tab);
            }
        }
        self.save();
        log!("browser: agents unfenced {host} in {profile}");
        cx.notify();
    }

    pub fn fence_moved(&mut self, cx: &mut Context<Self>) {
        if self.legacy_fenced.is_none() {
            return;
        }
        let profiles = self.browser.profiles();
        if profiles.is_empty() {
            return;
        }
        for host in self.legacy_fenced.take().unwrap_or_default() {
            for profile in &profiles {
                let hosts = self.fenced.entry(profile.folder.clone()).or_default();
                if !hosts.contains(&host) {
                    hosts.push(host.clone());
                }
            }
        }
        self.save();
        log!(
            "browser: agents Off limits moved into {} profiles",
            profiles.len()
        );
        cx.notify();
    }

    pub fn folder_named(&self, name: &str) -> Option<String> {
        (self.browser.profiles().into_iter())
            .find(|profile| profile.name == name)
            .map(|profile| profile.folder)
    }

    fn profile_of_tab(&self, tab: u64, cx: &App) -> String {
        self.browser.space_profile(self.browser.space_of(tab, cx))
    }

    fn fence_in(&self, profile: &str, site: &str) -> Option<String> {
        fence::entry_for(self.fenced(profile), site).map(str::to_string)
    }

    fn fence_of(&self, tab: u64, site: &str, cx: &App) -> Option<String> {
        self.fence_in(&self.profile_of_tab(tab, cx), site)
    }

    fn came_to(&self, tab: u64, cx: &App) -> Option<String> {
        self.came_to_at(tab, &self.browser.tab(tab, cx).url, cx)
    }

    fn came_to_at(&self, tab: u64, url: &str, cx: &App) -> Option<String> {
        let site = site(url);
        let entry = self.fence_of(tab, &site, cx)?;
        (self.cleared.get(&tab).map(|cleared| &cleared.entry) != Some(&entry)).then_some(site)
    }

    fn log_words(&self, tab: u64, why: &str, cx: &App) -> String {
        let site = site(&self.browser.tab(tab, cx).url);
        match self.fence_of(tab, &site, cx) {
            Some(entry) if why == fence::refused(tab, &site) => fence::logged(&entry),
            _ => why.into(),
        }
    }

    fn clear(&mut self, tab: u64, entry: String, cx: &App) -> Option<Cleared> {
        let from = self.browser.tab(tab, cx).url.to_string();
        let arrived = self.fence_of(tab, &site(&from), cx).as_ref() == Some(&entry);
        let cleared = Cleared {
            entry,
            from,
            arrived,
        };
        self.cleared.insert(tab, cleared)
    }

    pub fn tab_at(&mut self, tab: u64, url: &str, cx: &App) {
        if !self.cleared.contains_key(&tab) {
            return;
        }
        let entry = self.fence_of(tab, &site(url), cx);
        let cleared = self.cleared.get_mut(&tab).unwrap();
        if entry.as_deref() == Some(cleared.entry.as_str()) {
            cleared.arrived = true;
        } else if cleared.arrived || (url != cleared.from && is_web(url)) {
            self.cleared.remove(&tab);
        }
    }

    fn settle(&mut self, tab: u64, cx: &App) {
        let Some(cleared) = self.cleared.get(&tab).filter(|cleared| !cleared.arrived) else {
            return;
        };
        let url = self.browser.tab(tab, cx).url;
        match self.fence_of(tab, &site(&url), cx).as_ref() == Some(&cleared.entry) {
            true => self.cleared.get_mut(&tab).unwrap().arrived = true,
            false => _ = self.cleared.remove(&tab),
        }
    }

    fn answers_of(&self, agent: &str) -> String {
        match self.task(agent).and_then(|task| task.cli()) {
            Some(cli) => task_answers(cli),
            None => agent.to_string(),
        }
    }

    pub fn revoke(&mut self, agent: &str, site: Option<&str>, cx: &mut Context<Self>) {
        let Some(sites) = self.grants.get_mut(agent) else {
            return;
        };
        let revoked = match site {
            Some(site) => sites.remove(site).is_some(),
            None => !std::mem::take(sites).is_empty(),
        };
        if sites.is_empty() {
            self.grants.remove(agent);
        }
        if !revoked {
            return;
        }
        log!("browser: agent {agent} revoked {}", site.unwrap_or("all"));
        self.save();
        match site {
            Some(site) => self.note(agent, 0, "revoked", site, ""),
            None => self.note(agent, 0, "revoked all", "", ""),
        }
        cx.notify();
    }

    pub fn question(&self) -> Option<Question> {
        let shown = |agent: &str, id: u64| self.first_prompt(agent) == Some(id);
        let handoff = (self.held.iter())
            .filter(|(_, held)| held.reply.is_some() && shown(&held.agent, held.question))
            .min_by_key(|(_, held)| held.question);
        handoff.map(|(&tab, held)| Question {
            id: held.question,
            agent: self.agent_name(&held.agent),
            from: held.agent.clone().into(),
            why: held.back.as_ref().unwrap_or(&held.why).clone().into(),
            tab,
            back: held.back.is_some(),
            step: match held.back {
                Some(_) => Step::Back,
                None => held.step,
            },
        })
    }

    fn forget_waiting(&mut self, agent: &str, connection: Option<u64>, cx: &mut Context<Self>) {
        let theirs =
            |whose: &str, on: u64| whose == agent && connection.is_none_or(|gone| gone == on);
        let gone = held::Event::Gone { holder: true };
        drop(self.cancel_in_flight(theirs, gone, cx));
        cx.notify();
    }

    fn refuse(&mut self, act: Act, site: &str, refused: Refused, cx: &mut Context<Self>) {
        let (strand, call, searched) = (act.strand.clone(), act.call, act.searched);
        self.as_strand(&strand, |agents| {
            agents.as_call(call, |agents| {
                agents.searching(searched, |agents| agents.refuse_as(act, site, refused, cx))
            })
        })
    }

    fn refuse_as(&mut self, act: Act, site: &str, refused: Refused, cx: &mut Context<Self>) {
        let Refused { why, kind, told } = refused;
        let why = why.as_str();
        if act.action == "open_tab" {
            self.unchoose(&act);
        }
        if act.download != 0 {
            self.browser.answer_download(act.download, false);
        }
        if let Some(file) = &act.file {
            self.browser.file_field_drop(file.id);
        }
        let by = (act.connection, act.page());
        match act.requests.as_slice() {
            [] => self.note_page(&act.agent, by, act.action, site, why),
            requests => {
                for each in requests {
                    self.note_request(&act.agent, by, site, each, why);
                }
            }
        }
        cx.notify();
        let answer = told.unwrap_or_else(|| why.to_string());
        _ = act.reply.send(ToolResult {
            kind,
            ..ToolResult::error(answer)
        });
    }

    fn run(&mut self, act: Act, cx: &mut Context<Self>) {
        let (strand, call) = (act.strand.clone(), act.call);
        self.as_strand(&strand, |agents| {
            agents.as_call(call, |agents| agents.run_as(act, cx))
        })
    }

    fn run_as(&mut self, mut act: Act, cx: &mut Context<Self>) {
        let open = match std::mem::replace(&mut act.fenced, Fenced::No) {
            Fenced::Came(entry, call) => {
                let site = site(&self.browser.tab(act.tab, cx).url);
                self.clear(act.tab, entry, cx);
                let by = (act.connection, act.tab);
                self.note_page(&act.agent, by, fence::CAME_ACTION, &site, "");
                return self.dispatch(*call, cx);
            }
            Fenced::Open(entry) => Some(entry),
            Fenced::No => None,
        };
        if act.download != 0 {
            return self.download(act, cx);
        }
        if act.action == "request" {
            return self.send(act, false, cx);
        }
        let mut opened_tab = 0;
        if act.action == "open_tab" {
            match self.open_chosen(&act, cx) {
                Some(tab) => opened_tab = tab,
                None => {
                    act.fenced = open.map_or(Fenced::No, Fenced::Open);
                    return self.park_open(act);
                }
            }
        }
        let Act {
            agent,
            connection,
            call,
            action,
            searched,
            mut tab,
            url,
            page,
            element,
            text,
            mut note,
            show,
            field,
            did,
            reply,
            wait,
            ..
        } = act;
        if action == "discard_tab" {
            let site = site(&self.browser.tab(tab, cx).url);
            if let Err(refused) = self.may_act(&agent, tab, "close_tab", cx) {
                let act = act_of(&agent, connection, call, tab, reply);
                return self.refuse(act, &site, refused, cx);
            }
            if self.archives_handed(&agent, tab) {
                let closing = Closing {
                    agent,
                    connection,
                    call,
                    discard: true,
                    site,
                    reply,
                };
                return self.archive_handed(tab, closing, true, cx);
            }
            let closed = self.browser.close_tab(&agent, tab, true, cx);
            return self.closed(
                &agent, connection, call, tab, true, closed, &site, reply, cx,
            );
        }
        let logged = next_entry_id();
        if action == "open_tab" {
            let site = site(&url);
            tab = opened_tab;
            if tab == 0 {
                self.searching(searched, |agents| {
                    agents.note(&agent, connection, action, &site, "The tab couldn't open.")
                });
                cx.notify();
                _ = reply.send(ToolResult::error("The tab couldn't open."));
                return;
            }
            let from = match self.is_copy(&agent, call) {
                true => tools::FROM_YOUR_TABS,
                false => "",
            };
            self.searching(searched, |agents| {
                agents.note_on(&agent, connection, action, &site, from, "")
            });
            cx.notify();
            self.current.insert((agent.clone(), connection), tab);
            self.opened(&agent, call, tab);
            self.opened.insert(tab);
            let profile = self.opened_in(tab).cloned();
            self.logged_in(profile.clone());
            if let Some(entry) = open {
                self.clear(tab, entry, cx);
            }
            self.browser.set_muted(tab, true);
            note = match profile {
                Some(opened) => format!("Opened tab {tab} (profile: \"{}\").", opened.profile),
                None => format!("Opened tab {tab}."),
            };
        } else {
            let may = self.searching(searched, |agents| {
                agents.act(&agent, connection, tab, action, &reply, cx)
            });
            if !may {
                return;
            }
            let before =
                (open.filter(|_| action == "navigate")).map(|entry| self.clear(tab, entry, cx));
            if action == "navigate" && !self.browser.navigate(&agent, tab, &url, cx) {
                match before {
                    Some(Some(cleared)) => _ = self.cleared.insert(tab, cleared),
                    Some(None) => _ = self.cleared.remove(&tab),
                    None => {}
                }
                _ = reply.send(ToolResult::error("The tab couldn't go there."));
                return;
            }
        }
        let request = self.next_request;
        self.next_request += 1;
        let opened = action == "open_tab";
        let entry = Some(self.logged)
            .filter(|entry| *entry >= logged)
            .unwrap_or(0);
        let acting = Acting {
            agent: agent.clone(),
            connection,
            call,
            did,
            tab,
            element,
            note,
            show,
            opened,
            field,
            reply,
            opened_tabs: vec![],
            wait,
            entry,
            clicked: matches!(page, PageAction::Click | PageAction::ClickAt),
            searched,
            stale: false,
        };
        self.in_flight.acting.insert(request, acting);
        self.act_in_page(&agent, tab, request, page, element, &text);
    }

    pub fn tab_opened(&mut self, tab: u64, opener: u64, cx: &App) {
        self.sensitive_opened(tab, opener);
        if let Some(acting) = self
            .in_flight
            .acting
            .values_mut()
            .find(|acting| acting.tab == opener)
        {
            acting.opened_tabs.push(tab);
        }
        let tasks = &self.tasks.tasks;
        if tasks
            .iter()
            .any(|task| self.browser.space_tab_ids(task.space, cx).contains(&tab))
        {
            self.browser.set_muted(tab, true);
        }
    }

    pub fn download_started(&mut self, download: Download, cx: &mut Context<Self>) {
        let Download {
            agent,
            tab,
            request,
            id,
            name,
            url,
            tab_empty,
        } = download;
        let (connection, mut reply) = match self.in_flight.acting.remove(&request) {
            Some(acting) => (acting.connection, acting.reply),
            None => (self.holder(&agent, tab), mpsc::channel().0),
        };
        let host = site(&url);
        let fenced = self.came_to(tab, cx).or_else(|| {
            let entry = self.fence_of(tab, &host, cx)?;
            let cleared = self.cleared.get(&tab).map(|cleared| &cleared.entry);
            (cleared != Some(&entry)).then(|| host.clone())
        });
        let why = match fenced {
            Some(site) => {
                _ = reply.send(ToolResult::text(fence::download(&site)));
                reply = mpsc::channel().0;
                FENCED
            }
            None => DOWNLOADS,
        };
        self.settle(tab, cx);
        if tab_empty {
            self.left(tab, Gone::Download);
            self.browser.close_user_tab(tab, cx);
        }
        let act = Act {
            agent,
            connection,
            call: 0,
            action: "download",
            searched: false,
            strand: String::new(),
            tab: 0,
            what: format!("download {name} from {host}"),
            asks: String::new(),
            url,
            page: PageAction::Snapshot,
            element: 0,
            text: name,
            note: String::new(),
            show: Show::Nothing,
            field: String::new(),
            download: id,
            started_in: tab,
            file: None,
            give: Vec::new(),
            requests: Vec::new(),
            wait: None,
            did: None,
            fenced: Fenced::No,
            reply,
        };
        self.check(act, host, Some(why), cx);
    }

    fn download(&mut self, act: Act, cx: &mut Context<Self>) {
        let page = act.page();
        let Act {
            agent,
            connection,
            url,
            text: name,
            download,
            reply,
            ..
        } = act;
        self.note_page(&agent, (connection, page), "download", &site(&url), "");
        cx.notify();
        self.browser.answer_download(download, true);
        let downloading = Downloading {
            agent,
            connection,
            name,
            reply,
        };
        self.in_flight.downloading.insert(download, downloading);
        cx.spawn(async move |agents, cx| {
            cx.background_executor().timer(DOWNLOAD_WAIT).await;
            _ = agents.update(cx, |agents, cx| {
                let Some(Downloading { name, reply, .. }) =
                    agents.in_flight.downloading.remove(&download)
                else {
                    return;
                };
                _ = reply.send(ToolResult::text(format!(
                    "{name} is still downloading, to the user's downloads. {NO_FILES}"
                )));
                agents.advance(cx);
            });
        })
        .detach();
    }

    pub fn download_ended(&mut self, download: u64, end: DownloadEnd, cx: &mut Context<Self>) {
        let Some(Downloading { name, reply, .. }) = self.in_flight.downloading.remove(&download)
        else {
            return;
        };
        _ = reply.send(download_answer(&name, end));
        self.advance(cx);
    }

    fn send(&mut self, act: Act, answered: bool, cx: &mut Context<Self>) {
        let page = self.browser.tab(act.tab, cx).url;
        let signs_in =
            (self.outlines.get(&act.tab)).is_some_and(|outline| outline.signs_in_at(&page));
        let sending = Sending {
            agent: act.agent,
            connection: act.connection,
            call: act.call,
            tab: act.tab,
            answered,
            sent: None,
            left: act.requests.into(),
            answers: Vec::new(),
            shown: request::ALL_SHOWN,
            hidden: 0,
            signs_in,
            reply: act.reply,
        };
        self.send_next(sending, cx)
    }

    fn send_next(&mut self, mut sending: Sending, cx: &mut Context<Self>) {
        let Some(next) = sending.left.pop_front() else {
            return finish(sending, false, None);
        };
        let (agent, connection, tab) = (sending.agent.clone(), sending.connection, sending.tab);
        let checked = match next.changes() && !sending.answered {
            true => Err(Refused::new(NOT_ITS_SPACE)),
            false => self.may_act(&agent, tab, "request", cx),
        };
        let site = site(&self.browser.tab(tab, cx).url);
        let refused = checked.as_ref().err().map_or(String::new(), |refused| {
            self.log_words(tab, &refused.why, cx)
        });
        self.as_call(sending.call, |agents| {
            agents.note_request(&agent, (connection, tab), &site, &next, &refused)
        });
        cx.notify();
        if let Err(refused) = checked {
            sending
                .answers
                .push(format!("{}: {}", next.target(), refused.why));
            return finish(sending, true, refused.kind);
        }
        self.current.insert((agent.clone(), connection), tab);
        let request = self.next_request;
        self.next_request += 1;
        log!(
            "browser: agent {agent} request {request}: {} {}",
            next.method,
            next.url
        );
        self.browser.request(&agent, tab, request, &next);
        sending.sent = Some(next);
        self.in_flight.sending.insert(request, sending);
    }

    pub fn read(
        &mut self,
        profile: u64,
        url: &str,
        max_bytes: usize,
        timeout_ms: i64,
        done: impl FnOnce(saved_read::Answer, &mut Context<Self>) + 'static,
    ) -> u64 {
        let read = self.next_request;
        self.next_request += 1;
        self.saved_reading.insert(read, Box::new(done));
        let (max_bytes, timeout_ms) = (
            max_bytes.min(saved_read::MAX_BYTES),
            timeout_ms.min(saved_read::MAX_MILLISECONDS),
        );
        self.browser.read(profile, read, url, max_bytes, timeout_ms);
        read
    }

    pub fn read_done(&mut self, read: u64, answer: saved_read::Answer, cx: &mut Context<Self>) {
        if let Some(done) = self.saved_reading.remove(&read) {
            done(answer, cx);
        }
    }

    pub fn request_done(
        &mut self,
        request: u64,
        response: request::Response,
        cx: &mut Context<Self>,
    ) {
        let Some(mut sending) = self.in_flight.sending.remove(&request) else {
            return;
        };
        let Some(sent) = sending.sent.take() else {
            return;
        };
        let (shown, hidden) = (&mut sending.shown, &mut sending.hidden);
        sending
            .answers
            .push(request::answer(&sent, &response, shown, hidden));
        match response.status {
            0 => finish(sending, true, None),
            _ => self.send_next(sending, cx),
        }
    }

    pub fn ref_of(&self, request: u64) -> Option<String> {
        let acting = self.in_flight.acting.get(&request)?;
        let number = self.refs.get(&acting.tab)?.number(acting.element)?;
        Some(format!("e{number}"))
    }

    pub fn page_done(
        &mut self,
        request: u64,
        text: String,
        error: Option<Failure>,
        cx: &mut Context<Self>,
    ) {
        if let Some(act) = self.in_flight.describing.remove(&request) {
            return self.file_field_described(act, text, error, cx);
        }
        if let Some(pointing) = self.in_flight.pointing.remove(&request) {
            return self.pointed(pointing, text, error, cx);
        }
        let Some(Acting {
            agent,
            connection,
            call,
            did,
            tab,
            mut note,
            show,
            opened,
            field,
            reply,
            opened_tabs,
            wait,
            entry,
            clicked,
            searched,
            stale,
            ..
        }) = self.in_flight.acting.remove(&request)
        else {
            return;
        };
        if error == Some(Failure::NotSecure) {
            self.cleared.remove(&tab);
            _ = reply.send(ToolResult::error(text));
            return self.advance(cx);
        }
        if error == Some(Failure::WentOnNotSecure) {
            self.cleared.remove(&tab);
            _ = reply.send(ToolResult::error(tools::WENT_ON_NOT_OPENED));
            return self.advance(cx);
        }
        self.went_to(entry, tab, cx);
        let did_note = note.clone();
        if !opened_tabs.is_empty() {
            let tabs = opened_tabs
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let s = if opened_tabs.len() > 1 { "s" } else { "" };
            note = format!("{note} It opened tab{s} {tabs} among your tabs.")
                .trim_start()
                .into();
        }
        self.settle(tab, cx);
        if let Some(site) = self.came_to(tab, cx) {
            if let Some(did) = did {
                self.counted(&agent, call, did);
            }
            let withheld = fence::withheld(tab, &site);
            let text = match note.is_empty() {
                true => withheld,
                false => format!("{note} {withheld}"),
            };
            _ = reply.send(ToolResult::text(text));
            return self.advance(cx);
        }
        let mut look = act_of(&agent, connection, call, tab, reply.clone());
        look.action = "snapshot";
        if self.read_or_stop(look, cx).is_none() {
            if let Some(did) = did {
                self.counted(&agent, call, did);
            }
            return self.advance(cx);
        }
        if let Some(failure) = error {
            let reply = match self.sign_in_hand_off(&agent, connection, call, tab, reply, cx) {
                Ok(()) => return self.advance(cx),
                Err(reply) => reply,
            };
            if failure == Failure::Loading
                && let Some(key) = self.tracer(&agent, call)
            {
                self.loading_late.insert(tab, (key, call));
            }
            if !stale
                && matches!(failure, Failure::Other | Failure::Action)
                && text.starts_with(CORE_GONE)
            {
                let show = if show == Show::Full {
                    Show::Full
                } else {
                    Show::Changes
                };
                let acting = Acting {
                    agent: agent.clone(),
                    connection,
                    call,
                    did: None,
                    tab,
                    element: 0,
                    note: GONE.into(),
                    show,
                    opened: false,
                    field: String::new(),
                    reply,
                    opened_tabs: vec![],
                    wait: None,
                    entry,
                    clicked: false,
                    searched,
                    stale: true,
                };
                let request = self.next_request;
                self.next_request += 1;
                self.in_flight.acting.insert(request, acting);
                self.act_in_page(&agent, tab, request, PageAction::Snapshot, 0, "");
                return;
            }
            let text = match opened || stale {
                true => format!("{note} {text}"),
                false => text,
            };
            _ = reply.send(ToolResult {
                kind: failure.kind(),
                ..ToolResult::error(text)
            });
            return self.advance(cx);
        }
        if let Some(did) = did {
            self.counted(&agent, call, did);
        }
        if !text.starts_with('{') {
            _ = reply.send(ToolResult::image(text));
            return self.advance(cx);
        }
        let tree: Value = serde_json::from_str(&text).unwrap_or_default();
        if tree["closed"] == tools::CLOSED_NOT_SECURE {
            self.cleared.remove(&tab);
            let went = match clicked {
                true => tools::WENT_ON_CLICKED,
                false => tools::WENT_ON_STEPPED,
            };
            _ = reply.send(ToolResult {
                closed: true,
                ..ToolResult::text(went)
            });
            return self.advance(cx);
        }
        let nodes = tree["nodes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let unsettled = match (tree["busy"].as_bool(), tree["requests"].as_bool()) {
            (Some(true), _) => Some(BUSY),
            (_, Some(true)) => Some(REQUESTS),
            _ => None,
        };
        if let Some(unsettled) = unsettled {
            note = match note.is_empty() {
                true => unsettled.into(),
                false => format!("{note} {unsettled}"),
            };
        }
        if let Some(shut) = tree["shut"].as_str().and_then(shut_line) {
            note = match note.is_empty() {
                true => shut.into(),
                false => format!("{note} {shut}"),
            };
        }
        if !field.is_empty() {
            note = match tree["chosen"].as_str() {
                Some(option) => format!("The {field} now holds {}.", page::curly(option, 60)),
                None => format!("{note} {UNSHOWN}"),
            };
        }
        let info = self.browser.tab(tab, cx);
        let info = page::Tab {
            id: info.id,
            title: info.title.to_string(),
            url: info.url.to_string(),
        };
        let refs = self.refs.entry(tab).or_default();
        let whole = page::outline(&info, &nodes, refs, None);
        let answer = match show {
            Show::Element(node) => {
                let part = page::outline(&info, &nodes, refs, Some(node)).text();
                self.outlines.insert(tab, whole);
                ToolResult::text(match note.is_empty() {
                    true => part,
                    false => format!("{note}\n\n{part}"),
                })
            }
            show => {
                if let Some(mut wait) = wait {
                    let now = cx.background_executor().now();
                    let until =
                        *(wait.until).get_or_insert(now + Duration::from_secs_f64(wait.seconds));
                    let shows = (whole.text().to_lowercase()).contains(&wait.text.to_lowercase());
                    if !shows && now < until {
                        let acting = Acting {
                            agent,
                            connection,
                            call,
                            did: None,
                            tab,
                            element: 0,
                            note: did_note,
                            show,
                            opened,
                            field,
                            reply,
                            opened_tabs,
                            wait: Some(wait),
                            entry,
                            clicked,
                            searched,
                            stale,
                        };
                        let after = LOOK_EVERY.min(until.saturating_duration_since(now));
                        return self.look_again(acting, after, cx);
                    }
                    let (text, seconds) = (page::clip(&wait.text, 60), wait.seconds);
                    let said = match shows {
                        true => format!("“{text}” showed."),
                        false => format!("“{text}” didn't show in {seconds} s."),
                    };
                    note = match note.is_empty() {
                        true => said,
                        false => format!("{note} {said}"),
                    };
                }
                self.outlines.insert(tab, whole);
                if show == Show::Text {
                    return self.read_page(Reading {
                        agent,
                        connection,
                        entry,
                        tab,
                        reply,
                        note,
                        from: 0,
                    });
                }
                self.page_answer(&agent, connection, entry, tab, note, show, cx)
            }
        };
        let answer = ToolResult {
            error: answer.error || stale,
            ..answer
        };
        _ = reply.send(answer);
        self.advance(cx);
    }

    fn look_again(&mut self, acting: Acting, after: Duration, cx: &mut Context<Self>) {
        let request = self.next_request;
        self.next_request += 1;
        self.in_flight.acting.insert(request, acting);
        cx.spawn(async move |agents, cx| {
            cx.background_executor().timer(after).await;
            _ = agents.update(cx, |agents, cx| {
                let Some(acting) = agents.in_flight.acting.get(&request) else {
                    return;
                };
                let (agent, connection, tab) =
                    (acting.agent.clone(), acting.connection, acting.tab);
                let action = if acting.opened {
                    "open_tab"
                } else {
                    "navigate"
                };
                let reply = acting.reply.clone();
                let (entry, call, searched) = (acting.entry, acting.call, acting.searched);
                let strand = (agents.log.iter())
                    .find(|each| each.id == entry)
                    .map_or_else(String::new, |each| each.strand.to_string());
                let looks = agents.as_strand(&strand, |agents| {
                    agents.as_call(call, |agents| {
                        agents.searching(searched, |agents| {
                            agents.may_look_again(&agent, connection, tab, action, &reply, cx)
                        })
                    })
                });
                if !looks {
                    agents.in_flight.acting.remove(&request);
                    return;
                }
                agents.act_in_page(&agent, tab, request, PageAction::Snapshot, 0, "");
            });
        })
        .detach();
    }

    fn may_look_again(
        &mut self,
        agent: &str,
        connection: u64,
        tab: u64,
        action: &str,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Err(refused) = self.may_act(agent, tab, "snapshot", cx) else {
            return true;
        };
        let site = site(&self.browser.tab(tab, cx).url);
        self.note_page(agent, (connection, tab), action, &site, &refused.why);
        cx.notify();
        _ = reply.send(refused.into());
        false
    }

    fn call_tab(
        &mut self,
        agent: &str,
        connection: u64,
        arguments: &Value,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        match tools::tab_argument(arguments) {
            Ok(Some(tab)) => Some(tab),
            Ok(None) => match self.default_tab(agent, connection, cx) {
                Ok(tab) => Some(tab),
                Err(refused) if refused.kind == Some(tools::Kind::NotFound) => {
                    _ = reply.send(ToolResult::text(tools::tab_list(&[], None, &[])));
                    None
                }
                Err(refused) => {
                    _ = reply.send(refused.into());
                    None
                }
            },
            Err(why) => {
                _ = reply.send(ToolResult::error(why));
                None
            }
        }
    }

    fn page_log(
        &mut self,
        agent: &str,
        connection: u64,
        tab: u64,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let checked = self.may_act(agent, tab, "read_page", cx);
        let (answer, action) = match checked {
            Ok(()) => {
                let (log, developer_mode) = self.browser.page_log(agent, tab);
                let action = match developer_mode {
                    true => tools::CONSOLE,
                    false => tools::PAGE_LOG_FAILED,
                };
                (Ok(tools::page_log_answer(log, developer_mode)), action)
            }
            Err(refused) => (Err(refused), tools::PAGE_LOG_FAILED),
        };
        let site = site(&self.browser.tab(tab, cx).url);
        let why = answer.as_ref().err().map_or(String::new(), |refused| {
            self.log_words(tab, &refused.why, cx)
        });
        self.note_page(agent, (connection, tab), action, &site, &why);
        cx.notify();
        match answer {
            Ok(text) => {
                self.current.insert((agent.into(), connection), tab);
                _ = reply.send(ToolResult::text(text));
            }
            Err(refused) => _ = reply.send(refused.into()),
        }
    }

    fn read_page(&mut self, reading: Reading) {
        let request = self.next_request;
        self.next_request += 1;
        let tab = reading.tab;
        self.in_flight.reading.insert(request, reading);
        self.browser.read_text(tab, request);
    }

    #[allow(clippy::too_many_arguments)]
    fn page_answer(
        &mut self,
        agent: &str,
        connection: u64,
        entry: u64,
        tab: u64,
        note: String,
        show: Show,
        cx: &App,
    ) -> ToolResult {
        let notes = match show {
            Show::Nothing | Show::Text => None,
            _ => self.notes_now(agent, connection, entry, tab, cx),
        };
        ToolResult::noted(self.answer_with(agent, tab, note, show, cx), notes)
    }

    fn notes_now(
        &mut self,
        agent: &str,
        connection: u64,
        entry: u64,
        tab: u64,
        cx: &App,
    ) -> Option<&'static notes::Note> {
        if self.notes_off || self.held.contains_key(&tab) || !self.owns(agent, tab, cx) {
            return None;
        }
        if self.off_limits(agent, tab, cx).is_some() || self.came_to(tab, cx).is_some() {
            return None;
        }
        let note = notes::note_for(&self.browser.tab(tab, cx).url)?;
        let task = (self.tasks.tasks.iter()).find(|task| match &task.session {
            None => task.agent == agent,
            Some(session) => task.state == task::State::Working && session.of(agent, connection),
        })?;
        let task = task.agent.clone();
        let tasks = &self.tasks.tasks;
        (self.noted).keep(|key| tasks.iter().any(|task| task.agent == key));
        if !self.noted.first(&task, note) {
            return None;
        }
        self.log_notes(entry, note);
        Some(note)
    }

    fn log_notes(&mut self, entry: u64, note: &notes::Note) {
        if let Some(found) = self.logged_mut(entry) {
            found.notes = note.name.into();
        }
    }

    fn logged_mut(&mut self, entry: u64) -> Option<&mut Activity> {
        (self.log.iter_mut().rev())
            .flat_map(|each| match each.id == entry {
                true => vec![each],
                false => each.steps.iter_mut().collect(),
            })
            .find(|each| entry != 0 && each.id == entry)
    }

    fn went_to(&mut self, entry: u64, tab: u64, cx: &mut Context<Self>) {
        let site = site(&self.browser.tab(tab, cx).url);
        let Some(found) = (self.logged_mut(entry)).filter(|found| {
            goes(&found.action) && found.site.is_empty() && found.refused.is_empty()
        }) else {
            return;
        };
        if site.is_empty() {
            return;
        }
        found.site = site.clone().into();
        let (agent, did) = (found.agent.to_string(), tools::describe(&found.action));
        if (self.doing.get(&agent)).is_some_and(|doing| doing.as_ref() == did) {
            self.doing.insert(agent, format!("{did} · {site}").into());
        }
        cx.notify();
    }

    fn answer_with(&mut self, agent: &str, tab: u64, note: String, show: Show, cx: &App) -> String {
        if let Some(site) = self.came_to(tab, cx) {
            let withheld = fence::withheld(tab, &site);
            return match note.is_empty() {
                true => withheld,
                false => format!("{note} {withheld}"),
            };
        }
        let Some(outline) = self.outlines.get(&tab) else {
            return note;
        };
        let had = (self.had.get(&tab))
            .filter(|(whose, _)| whose == agent)
            .map(|(_, had)| had);
        let (page, has) = match (show, had) {
            (Show::Nothing | Show::Text, _) => (outline.head().to_string(), false),
            (Show::Changes, Some(had)) => outline.since(had),
            _ => (outline.text(), true),
        };
        if has {
            self.had.insert(tab, (agent.to_string(), outline.clone()));
        }
        match note.is_empty() {
            true => page,
            false => format!("{note}\n\n{page}"),
        }
    }

    fn sort_by_site(
        &mut self,
        agent: &str,
        connection: u64,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let today = (self.browser.agent_tabs(agent, cx).into_iter()).filter(|tab| {
            !tab.pinned
                && self.browser.off_limits(tab.id, cx).is_none()
                && !self.held.contains_key(&tab.id)
                && !self.withheld(agent, tab.id)
        });
        let mut rows: Vec<(u64, usize, Option<String>)> = Vec::new();
        for tab in today {
            let split = self.browser.split(tab.id, cx);
            if split.first().is_some_and(|&first| first != tab.id) {
                continue;
            }
            let alone = split.len() <= 1 && self.came_to(tab.id, cx).is_none();
            let site = alone.then(|| self.browser.url_site(&tab.url)).flatten();
            rows.push((tab.id, split.len().max(1), site));
        }
        let sites: Vec<_> = (rows.iter())
            .map(|(row, _, site)| (*row, site.clone()))
            .collect();
        let order = sort_by_site::sorted(&sites);
        let counts: Vec<_> = (rows.iter()).map(|&(row, tabs, _)| (row, tabs)).collect();
        let moves = sort_by_site::moves(&counts, &order);
        self.note(agent, connection, "sort_tabs_by_site", "", "");
        cx.notify();
        for &(row, index) in &moves {
            self.browser.move_today(row, index, cx);
        }
        let answer = match moves.is_empty() {
            true => "Your Today tabs are together by site already.".to_string(),
            false => format!(
                "Sorted your Today tabs by site, each site's tabs together at its first tab's \
                 place: {}.",
                (order.iter().map(u64::to_string))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        _ = reply.send(ToolResult::text(answer));
    }

    fn pin(
        &mut self,
        agent: &str,
        connection: u64,
        action: &str,
        tab: u64,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let pinned = self.browser.tab(tab, cx).pinned;
        let theirs = pinned && self.pins.get(&tab).is_none_or(|by| by != agent);
        let checked =
            self.may_act(agent, tab, action, cx)
                .and_then(|()| match (action, pinned, theirs) {
                    ("pin_tab", _, _) => Ok(()),
                    (_, false, _) => Err(Refused::new(format!("Tab {tab} isn't pinned."))),
                    (_, true, true) => Err(Refused::new(format!(
                        "The user pinned tab {tab}, so only they {} it.",
                        action.trim_end_matches("_tab")
                    ))),
                    (_, true, false) => Ok(()),
                });
        let site = site(&self.browser.tab(tab, cx).url);
        let refused = checked.as_ref().err().map_or(String::new(), |refused| {
            self.log_words(tab, &refused.why, cx)
        });
        self.note_page(agent, (connection, tab), action, &site, &refused);
        cx.notify();
        if let Err(refused) = checked {
            _ = reply.send(refused.into());
            return;
        }
        if action == "remove_tab" && self.close_gives_back(agent, tab, &reply, cx) {
            return;
        }
        self.current.insert((agent.into(), connection), tab);
        let answer = match (action, pinned) {
            ("pin_tab", true) => format!("Tab {tab} is pinned already."),
            ("pin_tab", false) => {
                self.browser.set_pinned(tab, true, cx);
                self.pins.insert(tab, agent.into());
                format!(
                    "Pinned tab {tab} at the page it's at. It stays in your pinned tabs, even \
                     closed, until you unpin or remove it."
                )
            }
            ("unpin_tab", _) => {
                self.browser.set_pinned(tab, false, cx);
                self.pins.remove(&tab);
                format!("Unpinned tab {tab}. It's at the top of your Today tabs.")
            }
            _ => {
                let split = self.browser.split(tab, cx);
                for &each in split.iter().filter(|&&each| each != tab) {
                    self.return_tab(agent, each, task::handed::By::Thread, cx);
                }
                for &each in &split {
                    self.went(each, agent, Gone::Removed(tab));
                }
                self.browser.remove_pinned(tab, cx);
                self.pins.remove(&tab);
                let spaces = self.browser.agent_spaces(agent).into_iter();
                let still: Vec<u64> = spaces
                    .flat_map(|space| self.browser.space_tab_ids(space, cx))
                    .collect();
                for each in split.iter().filter(|each| still.contains(each)) {
                    self.gone.remove(each);
                }
                let open = still.contains(&tab);
                match open {
                    true => format!(
                        "Tab {tab} is unpinned but stays open: its page asks the user before it's \
                         left."
                    ),
                    false => {
                        format!("Removed tab {tab}. The user can still find it in the archive.")
                    }
                }
            }
        };
        _ = reply.send(ToolResult::text(answer));
    }

    pub fn users_pin(&mut self, tab: u64) {
        self.pins.remove(&tab);
    }

    fn act(
        &mut self,
        agent: &str,
        connection: u64,
        tab: u64,
        action: &str,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.act_as(agent, connection, tab, action, action, reply, cx)
    }

    fn may_act(&self, agent: &str, tab: u64, action: &str, cx: &mut App) -> Result<(), Refused> {
        if self.withheld(agent, tab) {
            return Err(Refused::of(tools::Kind::Stopped, STOPPED));
        }
        match self.off_limits(agent, tab, cx) {
            Some(NOT_WEB_PAGE) if action == "close_tab" => {}
            Some(why) => return Err(off_limits_refused(why)),
            None => {}
        }
        self.browser
            .may_act(agent, tab, action, cx)
            .map_err(|(failure, why)| match (failure, self.gone.get(&tab)) {
                (Failure::NotItsSpace, Some((whose, gone))) if whose == agent => {
                    Refused::new(gone.why(tab))
                }
                _ => Refused {
                    kind: failure.kind(),
                    ..Refused::new(why)
                },
            })?;
        match self.dialogs.get(&tab) {
            Some(&(kind, _)) if action != "close_tab" => match self.came_to(tab, cx) {
                Some(site) => Err(Refused::of(
                    tools::Kind::Outside,
                    fence::refused(tab, &site),
                )),
                None => Err(Refused {
                    kind: (kind == DialogKind::SignIn).then_some(tools::Kind::Password),
                    ..Refused::new(showing_dialog(tab, kind, self.opened.contains(&tab)))
                }),
            },
            _ => Ok(()),
        }
    }

    fn off_limits(&self, agent: &str, tab: u64, cx: &App) -> Option<&'static str> {
        let why = self.browser.off_limits(tab, cx)?;
        (why == NOT_ITS_SPACE || self.owns(agent, tab, cx)).then_some(why)
    }

    fn owns(&self, agent: &str, tab: u64, cx: &App) -> bool {
        let space = self.browser.space_of(tab, cx);
        space != 0 && self.browser.agent_spaces(agent).contains(&space)
    }

    fn tabs_seen(&self, space: u64, cx: &App) -> Vec<TabInfo> {
        (self.browser.space_tabs(space, cx).into_iter())
            .filter(|tab| self.browser.off_limits(tab.id, cx).is_none())
            .collect()
    }

    fn agent_tabs_seen(&self, agent: &str, cx: &App) -> Vec<TabInfo> {
        (self.browser.agent_spaces(agent).into_iter())
            .flat_map(|space| self.tabs_seen(space, cx))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn act_as(
        &mut self,
        agent: &str,
        connection: u64,
        tab: u64,
        action: &str,
        logged: &str,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        let checked = self.may_act(agent, tab, action, cx);
        let site = match checked.is_ok() && goes(logged) {
            true => String::new(),
            false => site(&self.browser.tab(tab, cx).url),
        };
        let refused = checked.as_ref().err().map_or(String::new(), |refused| {
            self.log_words(tab, &refused.why, cx)
        });
        self.note_page(agent, (connection, tab), logged, &site, &refused);
        cx.notify();
        match checked {
            Ok(()) => {
                self.current.insert((agent.into(), connection), tab);
                true
            }
            Err(refused) => {
                _ = reply.send(refused.into());
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn close_tab(
        &mut self,
        agent: &str,
        connection: u64,
        call: u64,
        tab: u64,
        discard: bool,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let site = site(&self.browser.tab(tab, cx).url);
        if let Err(refused) = self.may_act(agent, tab, "close_tab", cx) {
            let act = act_of(agent, connection, call, tab, reply);
            return self.refuse(act, &site, refused, cx);
        }
        if self.archives_handed(agent, tab) {
            let closing = Closing {
                agent: agent.into(),
                connection,
                call,
                discard,
                site,
                reply,
            };
            return self.archive_handed(tab, closing, false, cx);
        }
        if self.close_gives_back(agent, tab, &reply, cx) {
            return;
        }
        let asked = discard && self.in_flight.closing.contains_key(&tab);
        let stuck = self.dialogs.contains_key(&tab);
        let held = self.unkept.edits(tab).user;
        if self.opened.contains(&tab) && !held && (asked || stuck) {
            let closed = self.browser.close_tab(agent, tab, true, cx);
            return self.closed(
                agent, connection, call, tab, discard, closed, &site, reply, cx,
            );
        }
        let closing = Closing {
            agent: agent.into(),
            connection,
            call,
            discard,
            site,
            reply,
        };
        if stuck {
            self.close_came_to(tab, closing, Closed::Asks, cx);
            return;
        }
        match self.browser.close_tab(agent, tab, false, cx) {
            Closed::Pending => self.in_flight.closing.entry(tab).or_default().push(closing),
            closed => _ = self.close_came_to(tab, closing, closed, cx),
        }
    }

    pub fn close_answered(&mut self, tab: u64, closed: Closed, cx: &mut Context<Self>) {
        let mut closed = closed;
        for closing in self.in_flight.closing.remove(&tab).unwrap_or_default() {
            if self.close_came_to(tab, closing, closed, cx) == Closed::Closed {
                closed = Closed::Closed;
            }
        }
    }

    fn close_came_to(
        &mut self,
        tab: u64,
        closing: Closing,
        closed: Closed,
        cx: &mut Context<Self>,
    ) -> Closed {
        let Closing {
            agent,
            connection,
            call,
            discard,
            site,
            reply,
        } = closing;
        let discarded = closed == Closed::Asks && discard;
        let theirs = !self.opened.contains(&tab) || self.unkept.edits(tab).user;
        if discarded && theirs {
            let what = format!("close the tab on {site} without saving");
            let act = Act {
                action: "discard_tab",
                what,
                ..act_of(&agent, connection, call, tab, reply)
            };
            self.check(act, site, Some(UNSAVED), cx);
            return Closed::Pending;
        }
        let nothing_unsaved = closed == Closed::Asks
            && !discard
            && self.opened.contains(&tab)
            && !self.dialogs.contains_key(&tab)
            && self.came_to(tab, cx).is_none()
            && !self.unkept.edits(tab).any();
        let closed = match discarded || nothing_unsaved {
            true => self.browser.close_tab(&agent, tab, true, cx),
            false => closed,
        };
        self.closed(
            &agent, connection, call, tab, discarded, closed, &site, reply, cx,
        );
        closed
    }

    #[allow(clippy::too_many_arguments)]
    fn closed(
        &mut self,
        agent: &str,
        connection: u64,
        call: u64,
        tab: u64,
        discarded: bool,
        closed: Closed,
        site: &str,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        if closed == Closed::Closed {
            self.went(tab, agent, Gone::Itself);
        }
        let answer = match closed {
            Closed::Closed if discarded => Ok(format!("Closed tab {tab} without saving.")),
            Closed::Closed | Closed::Returned => Ok(format!("Closed tab {tab}.")),
            Closed::Pinned => Err(format!("Tab {tab} stays open: the user pinned it.")),
            Closed::Asks => Err(format!(
                "Tab {tab} stays open: {}. close_tab with discard: true closes it without \
                 saving{}.",
                match (
                    self.dialogs.contains_key(&tab),
                    self.came_to(tab, cx).is_some()
                ) {
                    (_, true) => fence::STAYS_OPEN.to_string(),
                    (true, false) =>
                        "its page shows its own dialog, so it can't be asked whether it has \
                             unsaved changes"
                            .to_string(),
                    (false, false) => unsaved_words(self.unkept.edits(tab)),
                },
                if self.opened.contains(&tab) {
                    ""
                } else {
                    ", if this task's access allows that for a tab you didn't open"
                }
            )),
            Closed::Refused => Err("The tab isn't in the agent's own Space.".into()),
            Closed::Stays | Closed::Pending => Err(format!(
                "Tab {tab} stays open: before its page answered, it went to another page, was \
                 unloaded, or the user took it over or pinned it."
            )),
        };
        let logged = if discarded {
            "discard_tab"
        } else {
            "close_tab"
        };
        self.note_page(
            agent,
            (connection, tab),
            logged,
            site,
            answer.as_ref().err().map_or("", String::as_str),
        );
        if closed == Closed::Closed {
            self.opened.remove(&tab);
        }
        match closed {
            Closed::Asks => self.close_ended(agent, call, tools::Close::Kept),
            Closed::Closed if discarded => self.close_ended(agent, call, tools::Close::Discarded),
            _ => {}
        }
        cx.notify();
        let yours = matches!(closed, Closed::Stays | Closed::Pending);
        _ = reply.send(match answer {
            Ok(text) => ToolResult::text(text),
            Err(why) => ToolResult {
                kind: yours.then_some(tools::Kind::Yours),
                ..ToolResult::error(why)
            },
        });
    }

    fn space(&mut self, agent: &str, cx: &mut Context<Self>) -> u64 {
        match self.browser.agent_space(agent) {
            0 => match self.task(agent) {
                Some(task) => {
                    let (named, from) = (task.name.clone(), TaskSpace::of(task.home, task.private));
                    let space = self.browser.make_task_space(agent, &named, from, cx);
                    self.task_space_made(agent, space);
                    space
                }
                None => {
                    let profile = self.allowed_profiles(agent).into_iter().next();
                    let (named, id) = match &profile {
                        Some(profile) => (self.space_name(agent, profile), profile.id),
                        None => (name(agent).to_string(), 0),
                    };
                    let space = self.browser.make_agent_space(agent, &named, id, cx);
                    self.client_space_made(agent, space);
                    space
                }
            },
            space => space,
        }
    }

    fn default_tab(
        &mut self,
        agent: &str,
        connection: u64,
        cx: &mut Context<Self>,
    ) -> Result<u64, Refused> {
        self.space(agent, cx);
        let mut tabs = self.agent_tabs_seen(agent, cx);
        tabs.retain(|tab| !self.withheld(agent, tab.id));
        let last = self.current.get(&(agent.into(), connection)).copied();
        match (
            last.filter(|last| tabs.iter().any(|tab| tab.id == *last)),
            &tabs[..],
        ) {
            (Some(last), _) => Ok(last),
            (None, [only]) => Ok(only.id),
            (None, []) => Err(Refused::of(tools::Kind::NotFound, NO_TAB)),
            (None, [first, ..]) if connection == 0 => Ok(first.id),
            (None, _) => Err(Refused::new(tools::NOT_A_TAB)),
        }
    }

    fn note(&mut self, agent: &str, connection: u64, action: &str, site: &str, refused: &str) {
        self.note_on(agent, connection, action, site, "", refused)
    }

    fn note_page(
        &mut self,
        agent: &str,
        (connection, tab): (u64, u64),
        action: &str,
        site: &str,
        refused: &str,
    ) {
        let entry = ("", Vec::new(), "");
        self.note_entry(agent, (connection, tab), action, site, "", refused, entry)
    }

    fn note_request(
        &mut self,
        agent: &str,
        by: (u64, u64),
        site: &str,
        sent: &request::Request,
        refused: &str,
    ) {
        let said = request::hide_said(&sent.what).0;
        let entry = (sent.url.as_str(), sent.sent(), said.as_str());
        let target = sent.target();
        self.note_entry(agent, by, "request", site, &target, refused, entry);
    }

    fn note_on(
        &mut self,
        agent: &str,
        connection: u64,
        action: &str,
        site: &str,
        target: &str,
        refused: &str,
    ) {
        let entry = ("", Vec::new(), "");
        self.note_entry(agent, (connection, 0), action, site, target, refused, entry)
    }

    #[allow(clippy::too_many_arguments)]
    fn note_entry(
        &mut self,
        agent: &str,
        (connection, tab): (u64, u64),
        action: &str,
        site: &str,
        target: &str,
        refused: &str,
        (url, sent, said): (&str, Vec<request::Sent>, &str),
    ) {
        let refused = tools::kept_reason(refused);
        let searched = std::mem::take(&mut self.ctx.searched);
        let (action, site, target) = match searched {
            true => (tools::SEARCHED, "", ""),
            false => (action, site, target),
        };
        match refused.is_empty() {
            true => log!("browser: agent logged {agent} {action} {site}"),
            false => log!("browser: agent logged {agent} {action} {site} refused: {refused}"),
        }
        if refused.is_empty() {
            let doing = match (task::handed::entry(action, site, target), site.is_empty()) {
                (Some(whole), _) => whole,
                (None, true) => tools::describe(action).to_string(),
                (None, false) => format!("{} · {site}", tools::describe(action)),
            };
            self.doing.insert(agent.into(), doing.into());
        }
        let strand = self.ctx.strand.clone().unwrap_or_default();
        if searched && refused.is_empty() && self.ctx.stepping.is_none() {
            let counted = (self.log.iter_mut().rev()).find(|each| {
                each.agent == agent
                    && each.action == tools::SEARCHED
                    && each.refused.is_empty()
                    && each.strand == strand
            });
            if let Some(counted) = counted {
                let count = counted.target.parse::<usize>().unwrap_or(1) + 1;
                counted.target = count.to_string().into();
                counted.id = entry_id();
                self.logged = counted.id;
                return;
            }
        }
        let target = match searched && refused.is_empty() {
            true => "1",
            false => target,
        };
        let entry = Activity {
            at: SystemTime::now(),
            agent: SharedString::from(agent.to_string()),
            connection,
            action: SharedString::from(action.to_string()),
            site: SharedString::from(site.to_string()),
            target: SharedString::from(target.to_string()),
            refused: SharedString::from(refused.to_string()),
            steps: Vec::new(),
            by: SharedString::default(),
            id: entry_id(),
            url: SharedString::from(url.to_string()),
            sent,
            said: SharedString::from(said.to_string()),
            tier: self.entry_tier(agent, connection, tab).label().into(),
            notes: SharedString::default(),
            strand: strand.into(),
            opened_in: None,
            call: self.ctx.call,
            failed: None,
        };
        self.logged = entry.id;
        if self.ctx.stepping == Some((agent.into(), connection)) {
            let run = (self.log.iter_mut().rev()).find(|each| {
                each.agent == agent && each.connection == connection && each.action == "run_steps"
            });
            if let Some(run) = run {
                return run.steps.push(entry);
            }
        }
        if self.log.len() >= LOG_LENGTH {
            self.log.remove(0);
        }
        self.log.push(entry);
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.server.is_some() {
            return;
        }
        let (events, mut handed) = futures::channel::mpsc::unbounded();
        let (tokens, switches) = (self.tokens.clone(), self.switches.clone());
        match server::Server::start(&self.socket, tokens, switches, events) {
            Ok(server) => {
                log!("browser: agents server on {}", server.path().display());
                let task = cx.spawn(async move |agents, cx| {
                    while let Some(event) = handed.next().await {
                        if agents
                            .update(cx, |agents, cx| agents.handle(event, cx))
                            .is_err()
                        {
                            return;
                        }
                    }
                });
                self.server = Some((server, task));
                self.trouble = None;
            }
            Err(error) => {
                log!("browser: agents server couldn't start: {error}");
                self.trouble = Some(format!("The server couldn't start: {error}.").into());
            }
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.server = None;
        self.trouble = None;
        let gone = held::Event::Gone { holder: true };
        drop(self.cancel_in_flight(|_, _| true, gone, cx));
        cx.notify();
        for agent in std::mem::take(&mut self.live) {
            self.browser.disconnected(&agent, cx);
            self.note(&agent, 0, "disconnected", "", "");
        }
    }

    fn tokens_changed(&self) {
        let tokens = (self.agents.iter())
            .filter(|agent| !agent.stale)
            .map(|agent| (agent.token.clone(), agent.client.id().into()));
        let threads = self.threads();
        let tasks = (self.tasks.tasks.iter())
            .filter(|task| threads && task.session.is_none())
            .flat_map(|task| {
                let own = (task.token().to_string(), task.agent.clone());
                std::iter::once(own).chain(task.helpers.tokens())
            });
        *self.tokens.lock().unwrap() = tokens.chain(tasks).collect();
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        let agents: Vec<Value> = (self.agents.iter())
            .map(|agent| match agent.stale {
                true => json!({ "client": agent.client.id(), "token": agent.token }),
                false => {
                    json!({ "client": agent.client.id(), "token": agent.token, "name": PRODUCT })
                }
            })
            .collect();
        let grants: serde_json::Map<String, Value> = (self.grants.iter())
            .map(|(agent, sites)| {
                let sites = (sites.iter()).map(|(site, &may)| {
                    (site.clone(), json!(if may { "always" } else { "never" }))
                });
                (agent.clone(), Value::Object(sites.collect()))
            })
            .collect();
        let models: serde_json::Map<String, Value> = (self.tasks.models.iter())
            .map(|(cli, model)| (cli.id().into(), json!(model)))
            .collect();
        let found: serde_json::Map<String, Value> = (self.tasks.found.iter())
            .map(|(cli, found)| (cli.id().into(), found.saved()))
            .collect();
        let last: serde_json::Map<String, Value> = (self.tasks.last.iter())
            .map(|(profile, last)| {
                let model = |model: &Option<(runner::Cli, String)>| {
                    (model.as_ref()).map(|(cli, id)| json!([cli.id(), id]))
                };
                let (pick, started) = (model(&last.pick), model(&last.started));
                let level = last.tier.id();
                let effort = last.effort;
                let last =
                    json!({ "level": level, "pick": pick, "model": started, "effort": effort });
                (profile.clone(), last)
            })
            .collect();
        let tasks = json!({
            "default": self.tasks.default.map(runner::Cli::id),
            "models": models,
            "found": found,
            "last": last,
            "others_level": self.tasks.others_start.id(),
            "starts": (self.tasks.starts.iter())
                .map(|(client, tier)| (client.id().to_string(), json!(tier.id())))
                .collect::<serde_json::Map<String, Value>>(),
            "notify": self.notify.id(),
            "mid_turn": if self.goes_in_now { "goes_in" } else { "waits" },
            "sound": self.sound,
            "installed": (self.tasks.sign_ins.installed.iter())
                .map(|cli| cli.id())
                .collect::<Vec<_>>(),
        });
        let saved = json!({
            "threads": self.threads(),
            "other_apps": self.other_apps(),
            "your_tabs": self.your_tabs(),
            "agents": agents,
            "grants": grants,
            "fenced": self.legacy_fenced,
            "fenced_in": self.fenced,
            "sensitive_removed": self.sensitive.saved_removed(),
            "sensitive": self.sensitive.saved(),
            "tasks": tasks,
            "scripts": self.scripts,
            "notes": !self.notes_off,
            "profiles_off": self.profiles.saved(),
            "folders": self.folders.saved(),
        });
        if let Err(error) = clients::write_private(path, saved.to_string().as_bytes()) {
            log!("couldn't save the agents' settings: {error}");
        }
    }
}

fn fence_list(saved: &Value) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for host in saved
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if let Some(host) = fence::host_of(host).filter(|host| !list.contains(host)) {
            list.push(host);
        }
    }
    list
}

fn run_so_far(done: &[String]) -> String {
    match done.is_empty() {
        true => String::new(),
        false => format!("\n\nThe steps before it:\n{}", done.join("\n")),
    }
}

fn name(agent: &str) -> &str {
    Client::from_id(agent).map_or(agent, |client| client.name())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Other,
    Action,
    Restarted,
    NotItsSpace,
    Held,
    Pointing,
    SystemEngine,
    NotWebPage,
    Loading,
    PasswordField,
    NoOption,
    NotSecure,
    WentOnNotSecure,
}

impl Failure {
    pub fn kind(self) -> Option<tools::Kind> {
        match self {
            Failure::Held => Some(tools::Kind::Yours),
            Failure::NotWebPage => Some(tools::Kind::NotWebPage),
            Failure::Loading => Some(tools::Kind::StillLoading),
            Failure::PasswordField => Some(tools::Kind::Password),
            Failure::NoOption => Some(tools::Kind::NotFound),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub why: String,
    pub kind: Option<tools::Kind>,
    pub told: Option<String>,
}

impl Refused {
    fn new(why: impl Into<String>) -> Self {
        Refused {
            why: why.into(),
            kind: None,
            told: None,
        }
    }

    fn of(kind: tools::Kind, why: impl Into<String>) -> Self {
        Refused {
            kind: Some(kind),
            ..Refused::new(why)
        }
    }
}

impl From<Refused> for ToolResult {
    fn from(refused: Refused) -> Self {
        ToolResult {
            kind: refused.kind,
            ..ToolResult::error(refused.why)
        }
    }
}

fn off_limits_refused(why: &'static str) -> Refused {
    Refused {
        kind: (why == NOT_WEB_PAGE).then_some(tools::Kind::NotWebPage),
        ..Refused::new(why)
    }
}

fn handed_off_now(tab: u64) -> String {
    format!(
        "Tab {tab} is the user's now, and calls on it are refused until they're done. You'll be \
         told when it's back. Go on with what doesn't need it, or end your turn."
    )
}

const NOT_HELD: &str = "The user doesn't have that tab from you, so there's nothing to ask for.";

fn answer_of(tab: u64, event: held::Event) -> ToolResult {
    match event {
        held::Event::HandBack | held::Event::MovedOn => ToolResult::text(format!(
            "The user handed tab {tab} back. Take a snapshot to see where it is now."
        )),
        held::Event::Keep => ToolResult::error(format!(
            "The user keeps tab {tab}. Don't ask for it again unless they say so."
        )),
        held::Event::NotNow => ToolResult::failed(
            tools::Kind::Yours,
            format!(
                "The user won't do the step on tab {tab} now. It stays theirs; ask them where you \
                 started the task before you go on there."
            ),
        ),
        held::Event::Timer => ToolResult::failed(
            tools::Kind::Yours,
            format!(
                "The user hasn't handed tab {tab} back in 15 minutes. It stays theirs; ask \
                 them where you started the task before you go on there."
            ),
        ),
        held::Event::Closed => {
            ToolResult::error(format!("Tab {tab} closed while the user had it."))
        }
        held::Event::Moved => ToolResult::error(format!(
            "The user moved tab {tab} to a Space of their own. It's theirs now."
        )),
        held::Event::Returned => ToolResult::error(task::handed::RETURNED),
        held::Event::GivenBack { stopped: false } => ToolResult::error(NOT_ITS_SPACE),
        _ => ToolResult::failed(tools::Kind::Stopped, STOPPED),
    }
}

pub fn page_dialog(tab: u64, kind: Option<DialogKind>, message: &str, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| agents.page_dialog(tab, kind, message, cx));
    }
}

pub fn page_dialog_answered(tab: u64, accept: bool, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, _| agents.page_dialog_answered(tab, accept));
    }
}

pub fn held_page(tab: u64, page: HeldPage, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| agents.held_page(tab, page, cx));
    }
}

pub fn held_files_chosen(tab: u64, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| agents.held_files_chosen(tab, cx));
    }
}

pub fn tab_closed(tab: u64, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| agents.tab_closed(tab, cx));
    }
}

pub fn tab_at(tab: u64, url: &str, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| {
            agents.tab_at(tab, url, cx);
            agents.sensitive_at(tab, url, cx);
        });
    }
}

pub fn tab_state(tab: u64, url: &str, loading: bool, fine: bool, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| {
            agents.tab_state(tab, url, loading, fine, cx)
        });
    }
}

pub fn tab_loaded(tab: u64, url: &str, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| agents.tab_loaded(tab, url, cx));
    }
}

pub fn space_changed(space: u64, cx: &mut App) {
    if let Some(agents) = global(cx) {
        agents.update(cx, |agents, cx| agents.space_changed(space, cx));
    }
}

fn showing_dialog(tab: u64, kind: DialogKind, opened: bool) -> String {
    let what = match kind {
        DialogKind::Alert => "an alert",
        DialogKind::Confirm => "a confirm dialog",
        DialogKind::Prompt => "a prompt dialog",
        DialogKind::Leave => "a dialog asking whether to leave it",
        DialogKind::SignIn => "a dialog asking for a user name and password",
        DialogKind::OpenApp => "a dialog asking to open another app",
    };
    if kind == DialogKind::SignIn {
        let close = match opened {
            true => "close_tab to close the tab and its dialog",
            false => {
                "close_tab with discard: true to close the tab and its dialog. You did not open \
                 this tab, so the user may be asked first"
            }
        };
        return format!(
            "Tab {tab} shows a browser sign-in dialog, which only the user can answer. No other \
             calls work on the tab while it is open: use hand_off to let the user sign in, or \
             {close}."
        );
    }
    let close = match opened {
        true => "close_tab closes the tab, and the dialog with it",
        false => {
            "close_tab with discard: true closes the tab, and the dialog with it, if this task's \
             access allows that for a tab you didn't open"
        }
    };
    format!(
        "Tab {tab}'s page shows {what}. Nothing more can be done on the tab while it's up, and no \
         tool answers it. {close}."
    )
}

fn wait_text(arguments: &Value, reply: &mpsc::Sender<ToolResult>) -> Option<Option<WaitText>> {
    let text = arguments["wait_for"].as_str().unwrap_or("").trim();
    if text.is_empty() {
        return Some(None);
    }
    let seconds = match arguments["seconds"].as_f64() {
        None => Some(tools::WAIT),
        seconds => seconds.filter(|seconds| *seconds > 0.0 && *seconds <= tools::MAX_WAIT),
    };
    let Some(seconds) = seconds else {
        _ = reply.send(ToolResult::error(format!(
            "seconds is how long wait_for waits, more than 0 and at most {}.",
            tools::MAX_WAIT
        )));
        return None;
    };
    let (text, until) = (text.to_string(), None);
    Some(Some(WaitText {
        text,
        seconds,
        until,
    }))
}

fn act_of(
    agent: &str,
    connection: u64,
    call: u64,
    tab: u64,
    reply: mpsc::Sender<ToolResult>,
) -> Act {
    Act {
        agent: agent.into(),
        connection,
        call,
        action: "close_tab",
        searched: false,
        strand: String::new(),
        tab,
        url: String::new(),
        page: PageAction::Snapshot,
        element: 0,
        text: String::new(),
        note: String::new(),
        show: Show::Nothing,
        what: String::new(),
        asks: String::new(),
        field: String::new(),
        download: 0,
        started_in: 0,
        file: None,
        give: Vec::new(),
        requests: Vec::new(),
        wait: None,
        did: None,
        fenced: Fenced::No,
        reply,
    }
}

const CHANGES_ASK: &str = "Changes ask every time.";

fn finish(sending: Sending, error: bool, kind: Option<tools::Kind>) {
    let Sending {
        tab,
        answers,
        left,
        hidden,
        signs_in,
        reply,
        ..
    } = sending;
    let many = answers.len() + left.len() > 1;
    let answers = answers.iter().enumerate().map(|(at, answer)| match many {
        true => format!("{}. {answer}", at + 1),
        false => answer.clone(),
    });
    let mut text = answers.collect::<Vec<_>>().join("\n\n");
    if signs_in {
        text = format!(
            "Tab {tab}'s page asks for a password, as a sign-in page does, so its site may have \
             answered as to someone signed out. Signing in is the user's to do: hand them the tab \
             with hand_off, and send the requests again once they hand it back.\n\n{text}"
        );
    }
    match left.len() {
        0 => {}
        1 => text.push_str("\n\nThe last request wasn't sent."),
        unsent => text.push_str(&format!("\n\nThe last {unsent} requests weren't sent.")),
    }
    if hidden > 0 {
        text.push_str(
            "\n\nValues that look like sign-in tokens or secrets are hidden: agents act in the \
             user's sessions, and never hold their credentials.",
        );
    }
    let kind = if signs_in {
        Some(tools::Kind::Password)
    } else {
        kind
    };
    _ = reply.send(ToolResult {
        text,
        error,
        image: None,
        pictures: Vec::new(),
        kind: kind.filter(|_| error),
        notes: None,
        closed: false,
    });
}

const HANDOFF_WAIT: Duration = Duration::from_secs(15 * 60);
const WAITS_SWITCH: &str = "--agent-waits";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Waits {
    handoff: Duration,
    quiet: Duration,
}

impl Waits {
    fn new(given: &[String], prod: bool) -> Waits {
        let spec = Waits {
            handoff: HANDOFF_WAIT,
            quiet: task::QUIET,
        };
        let prefix = format!("{WAITS_SWITCH}=");
        let Some(value) = (!prod)
            .then(|| (given.iter().rev()).find_map(|arg| arg.strip_prefix(prefix.as_str())))
            .flatten()
        else {
            return spec;
        };
        let seconds = |word: &str| word.parse::<u64>().ok().map(Duration::from_secs);
        match value.split(',').collect::<Vec<_>>()[..] {
            [_ask, handoff, ref quiet @ ..] if quiet.len() <= 1 => Waits {
                handoff: seconds(handoff).unwrap_or(spec.handoff),
                quiet: (quiet.first().and_then(|quiet| seconds(quiet))).unwrap_or(spec.quiet),
            },
            _ => spec,
        }
    }

    fn launch() -> Waits {
        static WAITS: std::sync::OnceLock<Waits> = std::sync::OnceLock::new();
        *WAITS.get_or_init(|| {
            let given: Vec<String> = std::env::args().collect();
            Waits::new(&given, cfg!(feature = "prod"))
        })
    }
}
const UNSAVED: &str = "Its page may have unsaved changes, which closing it loses.";
const FENCED: &str = "fenced";
const FENCE_ASKS: [&str; 15] = [
    "read_page",
    "page_log",
    "snapshot",
    "screenshot",
    "click",
    "click_at",
    "type_at",
    "drag",
    "upload",
    "type",
    "select",
    "press_key",
    "scroll",
    "run_steps",
    "request",
];
const DOWNLOADS: &str = "It saves a file to your computer.";
const NO_FILES: &str = "Agents can't open files; ask the user if you need it.";
const DOWNLOAD_WAIT: Duration = Duration::from_secs(30);
const WEB_ONLY: &str = "Agents may open only http and https pages.";
const NOT_WEB_PAGE: &str =
    "The tab's page isn't an http or https page, the only pages agents may use.";
const OFF_THE_WEB: &str = "A page that isn't http or https";
const WITH_THE_USER: &str = "With the user until they hand it back";
const NOT_ITS_SPACE: &str = "The tab isn't in the agent's own Space.";

const GONE_KEPT: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gone {
    Closed,
    Moved,
    Opened,
    PutAway,
    Itself,
    Download,
    Removed(u64),
    Returned,
    Kept,
}

impl Gone {
    fn why(self, tab: u64) -> String {
        let went = match self {
            Gone::Kept => return keep::KEPT_THEIRS.into(),
            Gone::Closed => format!("Tab {tab} was closed, by the user or by its own page."),
            Gone::Moved => {
                format!("The user moved tab {tab} to one of their own Spaces: it's theirs now.")
            }
            Gone::Opened => format!(
                "The user opened tab {tab} from the card of the agent's earlier session: it's \
                 theirs now."
            ),
            Gone::PutAway => format!(
                "Tab {tab} closed with the agent's earlier session, as the user put its card away."
            ),
            Gone::Itself => format!("The agent closed tab {tab}."),
            Gone::Download => {
                format!("Tab {tab} closed as its download started, as it showed no page.")
            }
            Gone::Removed(removed) if removed == tab => {
                format!("The agent removed tab {tab} from its pinned tabs, which closed it.")
            }
            Gone::Removed(removed) => format!(
                "Tab {tab} closed with its split view, as the agent removed tab {removed} from its \
                 pinned tabs."
            ),
            Gone::Returned => return task::handed::RETURNED.into(),
        };
        format!("{went} To carry on, open the page again with open_tab.")
    }
}
const PASSWORDS: &str = "Password fields are off limits to agents: signing in is the user's to do. \
    Hand them the tab with hand_off.";
const UNSHOWN: &str = "It doesn't show it as chosen, so the page may have changed it back.";
const PASSKEY: &str = "The page asks for your passkey. Sign in, then hand the tab back.";

fn sign_in_why(from: &str, agent: &str) -> String {
    let asks = match site(from) {
        host if web_site(&host) => host,
        _ => "A proxy".into(),
    };
    format!("{asks} asks you to sign in. {agent} goes on once you’re signed in.")
}

const SIGNED_IN: &str = "A browser sign-in dialog opened on the tab, so the browser handed the \
    tab to the user and this call waited. Nothing they typed is shown.";

pub fn off_limits(url: &str, pinned: &str) -> Option<&'static str> {
    if crate::boards::id_in(url).is_some() || crate::boards::id_in(pinned).is_some() {
        return Some(NOT_ITS_SPACE);
    }
    let url = if url.is_empty() { pinned } else { url };
    if url.is_empty() || is_start_page(url) {
        return None;
    }
    (!is_web(url)).then_some(NOT_WEB_PAGE)
}

fn is_start_page(url: &str) -> bool {
    url.split(['#', '?']).next() == Some("about:blank")
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has no random numbers");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn goes(action: &str) -> bool {
    matches!(action, "navigate" | "back" | "forward")
}

pub fn site(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return match scheme.to_ascii_lowercase().as_str() {
            "chrome" if matches!(host, "board" | "settings") => host,
            "chrome" => "browser",
            "file" => "file",
            "chrome-extension" => "extension",
            _ => "page",
        }
        .to_string();
    }
    if let Some(host) = fence::host_of(url) {
        return host;
    }
    let host = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = match host.split_once(']') {
        Some((address, _)) => &host[..address.len() + 1],
        None => host.split(':').next().unwrap_or_default(),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

pub fn named_site(named: &str) -> String {
    let name = |host: &str| {
        (host.chars()).all(|each| each.is_ascii_alphanumeric() || matches!(each, '.' | '-' | '_'))
    };
    let address = |host: &str| {
        (host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']')))
        .is_some_and(|inner| {
            inner
                .chars()
                .all(|each| each.is_ascii_hexdigit() || each == ':')
        })
    };
    match !named.is_empty() && (name(named) || address(named)) {
        true => named.strip_prefix("www.").unwrap_or(named).to_string(),
        false => String::new(),
    }
}

const NOT_WEB: [&str; 6] = ["board", "settings", "browser", "file", "extension", "page"];

pub fn web_site(site: &str) -> bool {
    !site.is_empty() && !NOT_WEB.contains(&site)
}

pub fn local_time(at: u64) -> String {
    use chrono::{Local, TimeZone};
    let Some(time) = Local.timestamp_opt(at as i64, 0).single() else {
        return String::new();
    };
    let soon = time.signed_duration_since(Local::now()) < chrono::Duration::hours(20);
    let hour = crate::clock::hour_minute(crate::clock::twelve_hour());
    match soon {
        true => time.format(hour).to_string(),
        false => time.format(&format!("%a {hour}")).to_string(),
    }
}

pub fn time_or_day(at: u64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(at as i64, 0).single() {
        Some(time) => time_or_day_on(time, Local::now(), crate::clock::twelve_hour()),
        None => String::new(),
    }
}

fn time_or_day_on<Zone: chrono::TimeZone>(
    time: chrono::DateTime<Zone>,
    now: chrono::DateTime<Zone>,
    twelve: bool,
) -> String
where
    Zone::Offset: std::fmt::Display,
{
    let today = time.date_naive() == now.date_naive();
    let form = match today {
        true => crate::clock::hour_minute(twelve),
        false => "%-d %b",
    };
    time.format(form).to_string()
}

pub fn said(agent: &str, words: &str) -> String {
    format!(
        "{} said: “{}”",
        request::plain(agent),
        request::plain(words)
    )
}

pub fn ago(at: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(at).map_or(0, |since| since.as_secs());
    match seconds {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

pub fn named(clients: &[Client]) -> String {
    let names: Vec<&str> = clients.iter().map(|client| client.name()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn keep_skills(file: Option<&std::path::Path>, kept: &[skill::Kept]) -> std::io::Result<()> {
    let kept = file.map_or(Ok(()), |file| skill::write_kept(file, kept));
    if let Err(why) = &kept {
        log!("browser: skills not kept: {why}");
    }
    kept
}

#[cfg(test)]
pub(crate) mod tests;

fn download_answer(name: &str, end: DownloadEnd) -> ToolResult {
    match end {
        DownloadEnd::Done { name, bytes, path } => {
            let folder = std::path::Path::new(&path)
                .parent()
                .and_then(|dir| dir.file_name());
            let folder = folder.map(|dir| dir.to_string_lossy());
            let folder = folder.unwrap_or("the user's downloads".into());
            let size = crate::shell::bytes(bytes);
            ToolResult::text(format!(
                "Downloaded {name} ({size}) to {folder}. {NO_FILES}"
            ))
        }
        DownloadEnd::Failed => ToolResult::error(format!("The download of {name} failed.")),
        DownloadEnd::Cancelled => {
            ToolResult::error(format!("The download of {name} was cancelled."))
        }
    }
}
