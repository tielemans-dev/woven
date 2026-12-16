use futures::channel::mpsc::UnboundedSender;
use serde_json::Value;

pub mod anthropic;
pub mod chatgpt;
pub mod codex;
pub mod compat;
pub mod gemini;
pub mod http;
pub mod meter;
pub mod openai;
mod sse;
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(unused))]
pub mod tests;

#[derive(Clone, Debug, PartialEq)]
pub struct Caps {
    pub tools: bool,
    pub parallel_tools: bool,
    pub images_in: bool,
    pub structured: bool,
    pub thinking: Thinking,
    pub efforts: Vec<String>,
    pub service_tiers: Vec<codex::ServiceTier>,
    pub effort: Option<String>,
    pub context: u32,
    pub steer: Steer,
}

impl Caps {
    pub fn plain(context: u32) -> Self {
        Self {
            tools: true,
            parallel_tools: true,
            images_in: false,
            structured: false,
            thinking: Thinking::None,
            efforts: Vec::new(),
            service_tiers: Vec::new(),
            effort: None,
            context,
            steer: Steer::BetweenCalls,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thinking {
    None,
    Summaries,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    BetweenCalls,
    QueueOnly,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Image { media: String, base64: String },
}

#[derive(Clone, PartialEq)]
pub struct Signed {
    pub maker: String,
    pub text: String,
    pub signature: String,
}

impl std::fmt::Debug for Signed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signed")
            .field("maker", &self.maker)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq)]
pub enum Item {
    User(Vec<Part>),
    Said(String),
    Thought(Signed),
    Call {
        id: String,
        name: String,
        args: Value,
    },
    Result {
        id: String,
        parts: Vec<Part>,
        error: bool,
    },
}

impl std::fmt::Debug for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts = |parts: &[Part]| -> Vec<usize> {
            (parts.iter())
                .map(|part| match part {
                    Part::Text(text) => text.len(),
                    Part::Image { base64, .. } => base64.len(),
                })
                .collect()
        };
        match self {
            Item::User(it) => write!(f, "User({:?})", parts(it)),
            Item::Said(text) => write!(f, "Said({})", text.len()),
            Item::Thought(signed) => write!(f, "Thought({})", signed.text.len()),
            Item::Call { args, .. } => write!(f, "Call({})", args.to_string().len()),
            Item::Result {
                parts: it, error, ..
            } => {
                write!(f, "Result({:?}, error: {error})", parts(it))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub instructions: String,
    pub items: Vec<Item>,
    pub tools: Vec<Tool>,
    pub effort: Option<String>,
    pub schema: Option<Value>,
    pub thinking: bool,
    pub max_out: u32,
    pub calls: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Delta {
    Text(String),
    Thinking(String),
    Signed(Signed),
    Call {
        id: String,
        name: String,
        args: Value,
    },
    Usage {
        input: u32,
        output: u32,
    },
    Ended(Stop),
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Done,
    Calls,
    Length,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Refused,
    Credit,
    Limit(Option<u64>),
    Busy,
    Unreachable,
    Withdrawn,
    Other(String),
}

impl Failure {
    pub fn of_status(status: u16, retry_after: Option<u64>, now: u64, message: String) -> Self {
        match status {
            401 | 403 => Self::Refused,
            402 => Self::Credit,
            404 => Self::Withdrawn,
            429 => Self::Limit(retry_after.map(|after| now + after)),
            500 | 502 | 503 | 529 => Self::Busy,
            _ => Self::Other(message),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub caps: Caps,
}

pub trait Wire: Sync {
    fn maker(&self) -> &'static str;
    fn id(&self) -> &'static str {
        self.maker()
    }
    fn name(&self) -> &'static str {
        self.maker()
    }
    fn home(&self) -> Option<&'static str> {
        None
    }
    fn sign_in(&self) -> Option<&'static crate::oauth::Oauth> {
        None
    }
    fn listing(&self) -> &'static str;
    fn auth(&self, key: &str) -> Vec<(&'static str, String)>;
    fn models(&self, listing: &Value) -> Vec<Listed>;
    fn call(&self, model: &str, request: &Request) -> (String, Value);
    fn reader(&self) -> Box<dyn Reader>;
}

pub trait Reader: Send {
    fn event(&mut self, event: Option<&str>, data: &str) -> Vec<Delta>;
    fn end(&mut self) -> Vec<Delta> {
        Vec::new()
    }
}

pub trait Model {
    fn caps(&self) -> &Caps;
    fn turn(&self, turn: u32, request: Request, out: UnboundedSender<(u32, Delta)>);
    fn cancel(&self, turn: u32);
}

pub static MAKERS: &[&dyn Wire] = &[&anthropic::Anthropic, &openai::OpenAi, &gemini::Gemini];

pub static SIGN_INS: &[&dyn Wire] = &[&chatgpt::ChatGpt];

fn efforts_by_prefix(table: &[(&str, &[&str])], model: &str) -> Vec<String> {
    table
        .iter()
        .filter(|(prefix, _)| model.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(_, levels)| levels.iter().map(|level| level.to_string()).collect())
        .unwrap_or_default()
}

fn text_of(parts: &[Part]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Text(text) => Some(text.as_str()),
            Part::Image { .. } => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn call_name<'a>(items: &'a [Item], id: &str) -> &'a str {
    items
        .iter()
        .find_map(|item| match item {
            Item::Call { id: call, name, .. } if call == id => Some(name.as_str()),
            _ => None,
        })
        .unwrap_or_default()
}

fn fresh_id() -> String {
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes).expect("the system has no random numbers");
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("call-{hex}")
}

fn args_of(json: &str) -> Value {
    match json.trim() {
        "" => Value::Object(Default::default()),
        json => serde_json::from_str(json).unwrap_or_else(|_| Value::Object(Default::default())),
    }
}
