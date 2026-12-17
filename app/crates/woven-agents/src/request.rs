use serde_json::Value;

use super::page::clip;

pub const MAX: usize = 20;
pub const MAX_BODY: usize = 1 << 20;
pub const WHAT_MOST: usize = 500;
const SHOWN: usize = 10_000;
pub const ALL_SHOWN: usize = 11_000;
const OVERRIDES: [&str; 3] = [
    "x-http-method-override",
    "x-http-method",
    "x-method-override",
];
const HIDDEN: &str = "(hidden)";
const EMPTY: &str = "\"\"";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub what: String,
}

impl Request {
    fn says(&self) -> Vec<String> {
        let overrides = (self.headers.iter())
            .filter(|(name, _)| OVERRIDES.iter().any(|each| name.eq_ignore_ascii_case(each)))
            .flat_map(|(_, value)| value.split(','))
            .map(|piece| piece.trim().to_ascii_uppercase());
        std::iter::once(self.method.clone())
            .chain(overrides)
            .collect()
    }

    pub fn changes(&self) -> bool {
        !(self.says().iter()).all(|each| matches!(each.as_str(), "GET" | "HEAD"))
    }

    pub fn target(&self) -> String {
        format!(
            "{} {}",
            self.methods(),
            escaped(&clip(&self.path, 60), false).0
        )
    }

    pub fn methods(&self) -> String {
        let mut named: Vec<String> = Vec::new();
        for each in self.says().into_iter().skip(1) {
            if each != self.method && is_token(&each) && !named.contains(&each) {
                named.push(each);
            }
        }
        match named.is_empty() {
            true => self.method.clone(),
            false => format!("{} as {}", self.method, named.join(", ")),
        }
    }

    pub fn sent(&self) -> Vec<Sent> {
        let kind = (self.headers.iter())
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map_or("", |(_, value)| value.as_str());
        sent(&self.body, kind)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub depth: u8,
    pub name: String,
    pub value: String,
}

impl Sent {
    pub fn hidden(&self) -> bool {
        self.value == HIDDEN
    }
}

const SENT_LINES: usize = 200;
const SENT_VALUE: usize = 2000;

pub fn sent(body: &str, kind: &str) -> Vec<Sent> {
    let body = body.trim();
    let mut lines = Vec::new();
    if body.is_empty() {
        return lines;
    }
    let line = |depth: u8, name: &str, value: &str| Sent {
        depth,
        name: clip(name, 64),
        value: clip(value, SENT_VALUE),
    };
    if kind.to_ascii_lowercase().contains("x-www-form-urlencoded") {
        for pair in body.split('&').filter(|pair| !pair.is_empty()) {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let (name, value) = (form_decoded(name), form_decoded(value));
            let secret = !value.is_empty() && (secret_name(&name) || token_like(&value));
            let value = match (secret, value.is_empty()) {
                (true, _) => HIDDEN,
                (false, true) => EMPTY,
                (false, false) => &value,
            };
            lines.push(line(0, &name, value));
        }
    } else if let Ok(value @ (Value::Object(_) | Value::Array(_))) =
        serde_json::from_str::<Value>(body)
    {
        json_lines(&mut lines, None, &value, 0, false);
    } else {
        let (text, _) = hide_text(body);
        let shown = text
            .lines()
            .map(str::trim_end)
            .filter(|each| !each.is_empty());
        lines.extend(shown.map(|each| line(0, "", each)));
    }
    if lines.len() > SENT_LINES {
        lines.truncate(SENT_LINES - 1);
        lines.push(line(0, "", "…"));
    }
    lines
}

fn json_lines(lines: &mut Vec<Sent>, name: Option<&str>, value: &Value, depth: u8, secret: bool) {
    if lines.len() > SENT_LINES {
        return;
    }
    let secret = secret || name.is_some_and(secret_name);
    let push = |lines: &mut Vec<Sent>, value: &str| {
        lines.push(Sent {
            depth,
            name: clip(name.unwrap_or(""), 64),
            value: clip(value, SENT_VALUE),
        })
    };
    let deeper = depth.saturating_add(1).min(8);
    match value {
        Value::Object(fields) if fields.is_empty() => push(lines, "{}"),
        Value::Array(items) if items.is_empty() => push(lines, "[]"),
        Value::Array(items) if items.iter().all(|item| scalar(item).is_some()) => {
            let shown: Vec<String> = (items.iter())
                .map(|item| shown_scalar(item, secret))
                .collect();
            push(lines, &shown.join(", "));
        }
        Value::Object(fields) => {
            let depth = match name {
                Some(_) => {
                    push(lines, "");
                    deeper
                }
                None => depth,
            };
            for (field, item) in fields {
                json_lines(lines, Some(field), item, depth, secret);
            }
        }
        Value::Array(items) => {
            let depth = match name {
                Some(_) => {
                    push(lines, "");
                    deeper
                }
                None => depth,
            };
            for (at, item) in items.iter().enumerate() {
                let place = (at + 1).to_string();
                let flat = item.as_object().filter(|fields| {
                    !fields.is_empty() && fields.values().all(|each| scalar(each).is_some())
                });
                match flat {
                    Some(fields) => {
                        let shown: Vec<String> = (fields.iter())
                            .map(|(field, each)| {
                                format!(
                                    "{field}: {}",
                                    shown_scalar(each, secret || secret_name(field))
                                )
                            })
                            .collect();
                        lines.push(Sent {
                            depth,
                            name: place,
                            value: clip(&shown.join(" · "), SENT_VALUE),
                        });
                    }
                    None => json_lines(lines, Some(&place), item, depth, secret),
                }
            }
        }
        scalar => push(lines, &shown_scalar(scalar, secret)),
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(_) | Value::Object(_) => None,
        value => Some(value.to_string()),
    }
}

fn shown_scalar(value: &Value, secret: bool) -> String {
    let text = scalar(value).unwrap_or_default();
    let blank = value.is_null() || text.is_empty();
    match (blank, secret || token_like(&text)) {
        (false, true) => HIDDEN.into(),
        (true, _) if !value.is_null() => EMPTY.into(),
        _ => text,
    }
}

fn form_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'+', _, _) => decoded.push(b' '),
            (b'%', Some(high), Some(low)) => {
                decoded.push((high * 16 + low) as u8);
                at += 2;
            }
            (byte, _, _) => decoded.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[derive(Debug, PartialEq)]
pub enum Wrong {
    Refused(String),
    Malformed(String),
}

pub fn parse(arguments: &Value, page: &str) -> Result<Vec<Request>, Wrong> {
    let origin = origin(page).ok_or_else(|| {
        let why = match page.is_empty() || page == "about:blank" {
            true => {
                "The tab has no page loaded yet, so no site to send requests to. Go to the \
                     site's page with navigate first."
            }
            false => {
                "The tab shows no site's page, so no site to send requests to. Go to the \
                      site's page with navigate first."
            }
        };
        Wrong::Malformed(why.into())
    })?;
    let asked = arguments.get("requests").and_then(Value::as_array);
    let asked = asked.filter(|asked| (1..=MAX).contains(&asked.len()));
    let asked = asked.ok_or_else(|| {
        Wrong::Malformed(format!(
            "requests is 1 to {MAX} requests, each with a method and a path."
        ))
    })?;
    (asked.iter().enumerate())
        .map(|(at, asked)| one(asked, &origin, at + 1))
        .collect()
}

fn one(asked: &Value, origin: &str, number: usize) -> Result<Request, Wrong> {
    let malformed = |why: &str| Err(Wrong::Malformed(why.into()));
    let text = |name: &str| asked.get(name).and_then(Value::as_str).map(str::trim);
    let method = text("method").unwrap_or_default().to_ascii_uppercase();
    if !is_token(&method) {
        return malformed("method is an HTTP method: GET, POST, PUT, PATCH, DELETE or the like.");
    }
    if forbidden_method(&method) {
        return Err(Wrong::Refused(format!(
            "Agents can't send {method} requests, as pages can't."
        )));
    }
    let Some(path) = text("path") else {
        return malformed(PATH);
    };
    let (url, path) = resolve(origin, path)?;
    let mut headers = Vec::new();
    match asked.get("headers") {
        None | Some(Value::Null) => {}
        Some(Value::Object(asked)) => {
            for (name, value) in asked {
                let Some(value) = value.as_str() else {
                    return malformed("Each header's value is a string.");
                };
                let (name, value) = (name.trim(), value.trim());
                if !is_token(name) || value.contains(['\r', '\n', '\0']) {
                    return Err(Wrong::Malformed(format!(
                        "The header \"{name}\" isn't a valid one."
                    )));
                }
                if let Some(why) = forbidden_header(name, value) {
                    return Err(Wrong::Refused(why));
                }
                headers.push((name.to_string(), value.to_string()));
            }
        }
        Some(_) => return malformed("headers is an object of header names and their values."),
    }
    let has = |name: &str| {
        headers
            .iter()
            .any(|(each, _)| each.eq_ignore_ascii_case(name))
    };
    let (body, kind) = match asked.get("body") {
        None | Some(Value::Null) => (String::new(), ""),
        Some(Value::String(body)) => (body.clone(), "text/plain;charset=UTF-8"),
        Some(json) => (json.to_string(), "application/json"),
    };
    if !body.is_empty() && matches!(method.as_str(), "GET" | "HEAD") {
        return Err(Wrong::Malformed(format!("A {method} request has no body.")));
    }
    if body.len() > MAX_BODY {
        return malformed("A body is 1 MB at most.");
    }
    if body.contains('\0') {
        return malformed("A body is text, without NUL characters.");
    }
    if !body.is_empty() && !has("content-type") {
        headers.push(("Content-Type".into(), kind.into()));
    }
    let mut request = Request {
        method,
        url,
        path,
        headers,
        body,
        what: String::new(),
    };
    let what = match asked.get("what") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(what)) => plain(what),
        Some(_) => return malformed("`what` is a string: one plain sentence."),
    };
    match request.changes() {
        false => {}
        true if what.is_empty() => {
            return Err(Wrong::Malformed(format!(
                "Request {number} ({} {}) may change something, so it needs a `what`: one plain \
                 sentence saying what it will do, for the user to read before they allow it. \
                 Nothing was sent.",
                request.methods(),
                short(&request.path)
            )));
        }
        true if what.chars().count() > WHAT_MOST => {
            return Err(Wrong::Malformed(format!(
                "Request {number}'s `what` is {} characters; give one plain sentence of {WHAT_MOST} \
                 at most. Nothing was sent.",
                what.chars().count()
            )));
        }
        true => request.what = what,
    }
    Ok(request)
}

pub fn invisible(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
}

pub fn blank(c: char) -> bool {
    matches!(c, '\u{2800}' | '\u{1D159}' | '\u{16FE4}')
}

fn joins(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}' | '\u{FE0F}')
}

fn single_quote(c: char) -> bool {
    matches!(
        c,
        '\'' | '`'
            | '\u{2BC}'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{201A}'
            | '\u{201B}'
            | '\u{2032}'
            | '\u{FF07}'
    )
}

pub fn plain(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let shows = |c: char| !(invisible(c) || blank(c) || c.is_control() || c.is_whitespace());
    let mut spaced = String::with_capacity(text.len());
    let mut last = None;
    for (at, &c) in chars.iter().enumerate() {
        if invisible(c) {
            let before = last.is_some_and(|last| match c {
                '\u{FE0F}' => shows(last),
                _ => shows(last) || last == '\u{FE0F}',
            });
            let after = chars.get(at + 1).is_some_and(|next| shows(*next));
            let kept = match c {
                '\u{FE0F}' => before,
                _ => joins(c) && before && after,
            };
            if kept {
                spaced.push(c);
                last = Some(c);
            }
            continue;
        }
        let c = match c {
            _ if c.is_control() || c.is_whitespace() || blank(c) => ' ',
            '"'
            | '\u{2BA}'
            | '\u{2DD}'
            | '\u{2EE}'
            | '\u{5F4}'
            | '\u{201C}'
            | '\u{201D}'
            | '\u{201F}'
            | '\u{2033}'
            | '\u{2036}'
            | '\u{275D}'
            | '\u{275E}'
            | '\u{3003}'
            | '\u{301D}'..='\u{301F}'
            | '\u{FF02}' => '\'',
            '\u{201E}' => '\u{201A}',
            '\u{AB}' => '\u{2039}',
            '\u{BB}' => '\u{203A}',
            '\u{300E}' => '\u{300C}',
            '\u{300F}' => '\u{300D}',
            _ => c,
        };
        if single_quote(c) && last.is_some_and(single_quote) {
            continue;
        }
        spaced.push(c);
        last = Some(c);
    }
    spaced
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn escaped(text: &str, lines: bool) -> (String, Vec<std::ops::Range<usize>>) {
    let mut shown = String::with_capacity(text.len());
    let mut marks = Vec::new();
    for (at, c) in text.char_indices() {
        let written = (c.is_control() && !(lines && c == '\n'))
            || invisible(c)
            || blank(c)
            || (c.is_whitespace() && c != ' ' && c != '\n')
            || (c == '\\' && text[at + 1..].starts_with("u{"));
        if written {
            let start = shown.len();
            shown.push_str(&format!("\\u{{{:04X}}}", u32::from(c)));
            marks.push(start..shown.len());
        } else {
            shown.push(c);
        }
    }
    (shown, marks)
}

pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = &rest[..rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len())];
    if host.is_empty() || host.contains('@') {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let default = if scheme == "https" { ":443" } else { ":80" };
    let host = host.strip_suffix(default).unwrap_or(&host);
    Some(format!("{scheme}://{host}"))
}

const PATH: &str = "path is a path on the tab's site, such as /api/items?q=red, or a whole address \
                    on it.";

fn resolve(origin: &str, path: &str) -> Result<(String, String), Wrong> {
    let malformed = |why: String| Err(Wrong::Malformed(why));
    if path.is_empty() {
        return malformed(PATH.into());
    }
    let odd = (path.chars().enumerate())
        .find(|(_, char)| *char != ' ' && (char.is_whitespace() || char.is_control()));
    if let Some((at, char)) = odd {
        let name = match char {
            '\t' => "a tab".to_string(),
            '\n' => "a line break".to_string(),
            '\r' => "a carriage return".to_string(),
            char => format!("the character U+{:04X}", char as u32),
        };
        let mut bytes = [0; 4];
        let encoded: String = (char.encode_utf8(&mut bytes).bytes())
            .map(|byte| format!("%{byte:02X}"))
            .collect();
        let before: String = path.chars().take(at).collect();
        return malformed(format!(
            "path is a path on the tab's site, without {name}: there's one at character {}, \
             after “{before}”. Encode it as {encoded} to send it.",
            at + 1
        ));
    }
    let path = path.replace(' ', "%20");
    let path = path.split('#').next().unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        if self::origin(path).as_deref() != Some(origin) {
            return Err(Wrong::Refused(
                "Agents send requests only to the tab's own site, as its page could.".into(),
            ));
        }
        let rest = &path[path.find("://").map_or(0, |at| at + 3)..];
        let at = rest.find(['/', '?', '\\']).unwrap_or(rest.len());
        let shown = match &rest[at..] {
            "" => "/".to_string(),
            query if query.starts_with('?') => format!("/{query}"),
            shown => shown.to_string(),
        };
        return Ok((format!("{origin}{shown}"), shown));
    }
    if path.starts_with("//") || path.starts_with("/\\") {
        return malformed(format!(
            "path is a path on the tab's site, from its root: one starting with {} is read as \
             another site's host. Start it with a single /.",
            &path[..2]
        ));
    }
    if !path.starts_with('/') {
        return malformed(format!(
            "path is a path on the tab's site, from its root, as /{path} is, or a whole address \
             on it."
        ));
    }
    Ok((format!("{origin}{path}"), path.to_string()))
}

fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

fn forbidden_method(method: &str) -> bool {
    matches!(method, "CONNECT" | "TRACE" | "TRACK")
}

fn forbidden_header(name: &str, value: &str) -> Option<String> {
    const SET_BY_THE_BROWSER: [&str; 22] = [
        "accept-charset",
        "accept-encoding",
        "access-control-request-headers",
        "access-control-request-method",
        "connection",
        "content-length",
        "cookie",
        "cookie2",
        "date",
        "dnt",
        "expect",
        "host",
        "keep-alive",
        "origin",
        "referer",
        "set-cookie",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "user-agent",
        "via",
    ];
    let lower = name.to_ascii_lowercase();
    if lower == "authorization" {
        return Some(
            "Agents can't set the Authorization header: they act in the page's own session, and \
             never send credentials of their own."
                .into(),
        );
    }
    let overrides = [
        "x-http-method",
        "x-http-method-override",
        "x-method-override",
    ];
    let forbidden = SET_BY_THE_BROWSER.contains(&lower.as_str())
        || lower.starts_with("proxy-")
        || lower.starts_with("sec-")
        || overrides.contains(&lower.as_str())
            && value
                .split(',')
                .any(|method| forbidden_method(&method.trim().to_ascii_uppercase()));
    forbidden.then(|| {
        format!(
            "Agents can't set the {name} header: the browser sets it, as it does for the page's own \
             requests."
        )
    })
}

fn short(path: &str) -> String {
    const SHORT: usize = 32;
    if path.chars().count() <= SHORT {
        return path.into();
    }
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    let parts: Vec<&str> = route.split('/').filter(|part| !part.is_empty()).collect();
    let mut short = match parts.as_slice() {
        [first, _, .., last] => format!("/{first}/…/{last}"),
        _ => route.to_string(),
    };
    if !query.is_empty() {
        short.push_str("?…");
    }
    clip(&short, SHORT + 8)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    pub status: u16,
    pub kind: String,
    pub body: Vec<u8>,
    pub cut: bool,
    pub error: Option<String>,
}

pub fn answer(sent: &Request, response: &Response, left: &mut usize, hidden: &mut usize) -> String {
    let target = sent.target();
    if response.status == 0 {
        let why = response.error.as_deref().unwrap_or("No answer came.");
        return format!("{target}: {why}");
    }
    let mut answer = match response.kind.is_empty() {
        true => format!("{target} → {}", response.status),
        false => format!("{target} → {} {}", response.status, response.kind),
    };
    if let Some(why) = &response.error {
        answer.push_str(&format!("\n{why}"));
    }
    if response.body.is_empty() {
        return answer;
    }
    let size = response.body.len();
    let text = match is_text(&response.kind) {
        true => String::from_utf8(response.body.clone()).ok(),
        false => None,
    };
    let Some(text) = text else {
        let kind = if response.kind.is_empty() {
            "data"
        } else {
            &response.kind
        };
        answer.push_str(&format!("\n({size} bytes of {kind}, not shown)"));
        return answer;
    };
    if *left == 0 {
        answer.push_str(
            "\n(Its body isn't shown: this call's answers already showed as much as one may. Send \
             fewer requests at a time.)",
        );
        return answer;
    }
    let page = is_html(&response.kind, &text);
    let (text, withheld) = match page {
        true => outline(&text),
        false => (text, 0),
    };
    let (text, hid) = hide_secrets(&text, response.kind.contains("json"));
    *hidden += hid;
    if page {
        answer.push_str(&format!("\n{}", outlined(withheld + hid)));
    }
    let chars = text.chars().count();
    let shown = chars.min(SHOWN).min(*left);
    *left -= shown;
    let end = text
        .char_indices()
        .nth(shown)
        .map_or(text.len(), |(end, _)| end);
    answer.push_str("\n\n");
    answer.push_str(&text[..end]);
    if shown < chars {
        answer.push_str(&format!(
            "\n… (the rest isn't shown: it's {chars} characters in all)"
        ));
    } else if response.cut {
        answer.push_str("\n… (the answer goes on past its first megabyte, which is all that came)");
    }
    answer
}

fn is_text(kind: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    kind.is_empty()
        || kind.starts_with("text/")
        || ["json", "xml", "javascript", "x-www-form-urlencoded"]
            .iter()
            .any(|each| kind.contains(each))
}

fn is_html(kind: &str, text: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    if !kind.is_empty() {
        return kind.contains("html");
    }
    let start = text.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']);
    let head = start.get(..14).unwrap_or(start).to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html")
}

const UNREAD: [&str; 8] = [
    "script", "style", "template", "noscript", "svg", "iframe", "object", "textarea",
];

const BLOCKS: &str = "address article aside blockquote br caption dd details div dl dt fieldset \
    figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol p section table tr";

fn is_block(name: &str) -> bool {
    BLOCKS.split_whitespace().any(|block| block == name)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SCANNED: std::cell::Cell<(usize, usize)> =
        const { std::cell::Cell::new((0, usize::MAX)) };
}

fn scanned(bytes: usize) {
    #[cfg(any(test, feature = "test-support"))]
    SCANNED.with(|scanned| {
        let (read, most) = scanned.get();
        let read = read.saturating_add(bytes);
        scanned.set((read, most));
        assert!(
            read <= most,
            "the reader read {read} bytes, past the {most} allowed"
        );
    });
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = bytes;
}

fn outline(html: &str) -> (String, usize) {
    let bytes = html.as_bytes();
    let (mut out, mut withheld) = (String::new(), 0);
    let mut link: Option<String> = None;
    let mut at = 0;
    let close_link = |out: &mut String, link: &mut Option<String>| {
        if let Some(href) = link.take() {
            out.push_str(&format!(" ({href})"));
        }
    };
    while at < bytes.len() {
        if bytes[at] != b'<' {
            let end = (at..bytes.len()).find(|&next| bytes[next] == b'<');
            let end = end.unwrap_or(bytes.len());
            scanned(end - at);
            out.push_str(&decoded(&html[at..end]));
            at = end;
            continue;
        }
        if html[at..].starts_with("<!--") {
            let from = at;
            at = html[at..]
                .find("-->")
                .map_or(bytes.len(), |end| at + end + 3);
            scanned(at - from);
            continue;
        }
        if matches!(bytes.get(at + 1), Some(b'!' | b'?')) {
            let from = at;
            at = html[at..].find('>').map_or(bytes.len(), |end| at + end + 1);
            scanned(at - from);
            continue;
        }
        let Some(tag) = tag(html, at) else {
            out.push('<');
            at += 1;
            continue;
        };
        if tag.open {
            withheld += 1;
            break;
        }
        at = tag.end;
        let value = |name: &str| {
            (tag.attributes.iter())
                .find(|(attribute, _)| attribute == name)
                .map(|(_, bounds)| decoded(&html[bounds.0..bounds.1]).trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let field = value("name").or_else(|| value("id")).unwrap_or_default();
        let name = tag.name.as_str();
        if tag.closing {
            if name == "a" {
                close_link(&mut out, &mut link);
            }
            if is_block(name) {
                out.push('\n');
            }
            continue;
        }
        if UNREAD.contains(&name) {
            let end = (at..bytes.len()).find(|&next| {
                bytes[next..].starts_with(b"</")
                    && (bytes.get(next + 2..next + 2 + name.len()))
                        .is_some_and(|word| word.eq_ignore_ascii_case(name.as_bytes()))
            });
            let end = end.unwrap_or(bytes.len());
            scanned(end - at);
            if name == "textarea" {
                out.push_str(&format!(" [text field: {field}] "));
                withheld += usize::from(!html[at..end].trim().is_empty());
            }
            at = html[end..]
                .find('>')
                .map_or(bytes.len(), |close| end + close + 1);
            scanned(at - end);
            continue;
        }
        match name {
            "a" => {
                close_link(&mut out, &mut link);
                link = value("href");
            }
            "img" => {
                if let Some(alt) = value("alt") {
                    out.push_str(&format!(" [image: {alt}] "));
                }
            }
            "input" => {
                let kind = value("type").unwrap_or_else(|| "text".into());
                let kind = kind.to_ascii_lowercase();
                match kind.as_str() {
                    "submit" | "button" | "reset" => {
                        let label = value("value").unwrap_or(kind.clone());
                        out.push_str(&format!(" [button: {label}] "));
                    }
                    "image" => {
                        let label = value("alt").unwrap_or_default();
                        out.push_str(&format!(" [button: {label}] "));
                    }
                    _ => {
                        if kind != "hidden" {
                            out.push_str(&format!(" [{kind} field: {field}] "));
                        }
                        withheld += usize::from(value("value").is_some());
                    }
                }
            }
            "select" => out.push_str(&format!(" [choice: {field}] ")),
            "form" => {
                let method = value("method").unwrap_or_else(|| "get".into());
                let action = value("action").unwrap_or_default();
                out.push_str(&format!("\n[form: {} {action}]\n", method.to_uppercase()));
            }
            "meta" => withheld += usize::from(value("content").is_some()),
            _ if is_block(name) => out.push('\n'),
            _ => {}
        }
    }
    close_link(&mut out, &mut link);
    let lines = (out.lines()).map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    (lines.join("\n"), withheld)
}

fn decoded(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        scanned(amp);
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let end = (rest.bytes().take(11)).position(|byte| byte == b';');
        let read = end.and_then(|end| {
            let name = &rest[1..end];
            let read = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => match name.strip_prefix('#') {
                    Some(hex) if hex.starts_with(['x', 'X']) => u32::from_str_radix(&hex[1..], 16)
                        .ok()
                        .and_then(char::from_u32),
                    Some(number) => number.parse().ok().and_then(char::from_u32),
                    None => None,
                },
            };
            read.map(|read| (read, end))
        });
        match read {
            Some((read, end)) => {
                out.push(read);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn outlined(withheld: usize) -> String {
    let said = "This is the page's outline, not its source";
    match withheld {
        0 => format!("{said}."),
        1 => format!("{said}: 1 value was withheld."),
        many => format!("{said}: {many} values were withheld."),
    }
}

pub fn sensitive_document(text: &str) -> bool {
    if hide_secrets(text, false).1 != 0 {
        return true;
    }
    for line in text.lines() {
        for (at, _) in line.match_indices(['=', ':']) {
            let name = line[..at]
                .trim_end()
                .rsplit([' ', '\t', '=', ':', ',', ';'])
                .next()
                .unwrap_or_default();
            if !name.is_empty() && secret_name(name) {
                return true;
            }
        }
        let mut digits = [0u8; 19];
        let mut count = 0;
        for byte in line.bytes().chain([0]) {
            if byte.is_ascii_digit() {
                if count < digits.len() {
                    digits[count] = byte - b'0';
                }
                count += 1;
            } else if !matches!(byte, b' ' | b'-') {
                if (13..=19).contains(&count) {
                    let sum: u16 = digits[..count]
                        .iter()
                        .rev()
                        .enumerate()
                        .map(|(i, &d)| {
                            let n = if i % 2 == 0 { d } else { d * 2 };
                            u16::from(if n > 9 { n - 9 } else { n })
                        })
                        .sum();
                    if sum % 10 == 0 {
                        return true;
                    }
                }
                count = 0;
            }
        }
    }
    false
}

pub fn hide_secrets(text: &str, json: bool) -> (String, usize) {
    if json && let Ok(mut value) = serde_json::from_str::<Value>(text) {
        let hidden = hide_json(&mut value, false);
        return match hidden {
            0 => (text.to_string(), 0),
            hidden => (value.to_string(), hidden),
        };
    }
    hide_text(text)
}

pub fn hide_said(what: &str) -> (String, usize) {
    let (text, mut hidden) = hide_text(what);
    let core = |word: &str| -> String {
        (word.chars())
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let filler = |word: &str| {
        let lower = word.to_lowercase();
        let bare = lower.trim_matches(|c: char| !c.is_alphanumeric() && c != '=' && c != ':');
        matches!(bare, "to" | "is" | "was" | "=" | ":" | "")
    };
    let mut words: Vec<String> = text.split(' ').map(str::to_string).collect();
    let mut at = 0;
    while at < words.len() {
        if let Some((name, value)) = words[at].split_once(['=', ':'])
            && !value.is_empty()
            && secret_name(name)
            && value != HIDDEN
        {
            let sep = &words[at][name.len()..name.len() + 1];
            words[at] = format!("{name}{sep}{HIDDEN}");
            hidden += 1;
            at += 1;
            continue;
        }
        let one = secret_name(&words[at]);
        let two = at + 1 < words.len()
            && !one
            && secret_name(&format!("{}{}", core(&words[at]), core(&words[at + 1])))
            && !secret_name(&words[at + 1]);
        if !(one || two) {
            at += 1;
            continue;
        }
        let mut next = at + if two { 2 } else { 1 };
        let named = &words[next - 1];
        let mut past = named.ends_with(':') || named.ends_with('=');
        let mut near = next..(next + NEAR).min(words.len());
        if !past && let Some(filler_at) = near.find(|&word| filler(&words[word])) {
            next = filler_at;
        }
        while next < words.len() && filler(&words[next]) {
            past = true;
            next += 1;
        }
        let Some(value) = words.get(next) else {
            break;
        };
        let end = value.trim_end_matches(['.', ',', ';', '!', '?', ')', '\'', '\u{2019}']);
        if !end.is_empty()
            && !value.starts_with(HIDDEN)
            && (past || end.chars().any(|c| c.is_ascii_digit()))
        {
            let rest = value[end.len()..].to_string();
            words[next] = format!("{HIDDEN}{rest}");
            hidden += 1;
        }
        at = next + 1;
    }
    (words.join(" "), hidden)
}

const NEAR: usize = 3;

fn secret_name(raw: &str) -> bool {
    if kept_name(raw) {
        return false;
    }
    let exact = |text: &str| matches!(text, "sid" | "pwd" | "auth" | "session" | "refresh");
    let name = plain_name(raw);
    let words = [
        "token",
        "secret",
        "password",
        "passwd",
        "passcode",
        "apikey",
        "accesskey",
        "privatekey",
        "credential",
        "authorization",
        "cookie",
        "sessionid",
        "sessionkey",
        "sessid",
        "jwt",
        "bearer",
    ];
    exact(&name)
        || raw
            .rsplit_once('-')
            .is_some_and(|(_, tail)| exact(&plain_name(tail)))
        || name.ends_with("otp")
        || words.iter().any(|word| name.contains(word))
}

fn kept_name(name: &str) -> bool {
    let name = plain_name(name);
    ["csrf", "xsrf", "authenticity"]
        .iter()
        .any(|word| name.contains(word))
}

fn plain_name(name: &str) -> String {
    let name: String = (name.chars()).filter(char::is_ascii_alphanumeric).collect();
    name.to_ascii_lowercase()
}

fn shaped_secret(name: &str, value: &str) -> bool {
    let name = plain_name(name);
    let numbers = [
        "zipcode",
        "postalcode",
        "postcode",
        "areacode",
        "countrycode",
        "dialcode",
        "statuscode",
        "errorcode",
    ];
    let digits = !numbers.iter().any(|number| name.ends_with(number));
    (name.ends_with("key") || name.ends_with("code")) && secret_shaped(value, digits)
}

fn secret_shaped(value: &str, digits_may_be: bool) -> bool {
    let value = value.trim().as_bytes();
    let digits = value.iter().filter(|byte| byte.is_ascii_digit()).count();
    let letters = value
        .iter()
        .filter(|byte| byte.is_ascii_alphabetic())
        .count();
    (digits_may_be && digits == value.len() && (6..=8).contains(&value.len()))
        || (value.len() >= 16
            && digits > 0
            && letters > 0
            && (value.iter()).all(|&byte| base64url(byte) || b".~+/=".contains(&byte)))
}

fn secret_field(name: &str, value: &str) -> bool {
    !value.trim().is_empty() && (secret_name(name) || shaped_secret(name, value))
}

fn run_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_-+=".contains(&byte)
}

fn random_run(run: &str) -> bool {
    if ["sha256-", "sha384-", "sha512-"]
        .iter()
        .any(|digest| run.starts_with(digest))
    {
        return false;
    }
    (run.trim_end_matches('='))
        .split(['-', '_', '+', '=', '.'])
        .any(random_piece)
}

fn random_piece(piece: &str) -> bool {
    let bytes = piece.as_bytes();
    let upper = bytes.iter().any(u8::is_ascii_uppercase);
    let lower = bytes.iter().any(u8::is_ascii_lowercase);
    let digit = bytes.iter().any(u8::is_ascii_digit);
    let hex = piece
        .strip_prefix("0x")
        .or_else(|| piece.strip_prefix("0X"))
        .unwrap_or(piece);
    if !(upper || lower) || hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    let spread = entropy(bytes);
    (bytes.len() >= 16 && upper && lower && digit && spread >= 3.5 && !words(piece))
        || (bytes.len() >= 20 && digit && upper != lower && spread >= 3.6)
}

fn entropy(bytes: &[u8]) -> f64 {
    let mut counts = [0usize; 256];
    for &byte in bytes {
        counts[byte as usize] += 1;
    }
    let length = bytes.len() as f64;
    (counts.iter().filter(|&&count| count > 0))
        .map(|&count| {
            let share = count as f64 / length;
            -share * share.log2()
        })
        .sum()
}

fn words(piece: &str) -> bool {
    let bytes = piece.as_bytes();
    let letters = bytes
        .iter()
        .filter(|byte| byte.is_ascii_alphabetic())
        .count();
    let vowels = (bytes.iter())
        .filter(|byte| b"aeiouAEIOU".contains(byte))
        .count();
    let starts = (0..bytes.len())
        .filter(|&at| {
            let letter = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_alphabetic);
            let lower = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_lowercase);
            letter(at)
                && (at == 0
                    || !letter(at - 1)
                    || bytes[at].is_ascii_uppercase() && (lower(at - 1) || lower(at + 1)))
        })
        .count();
    letters > 0 && vowels * 10 >= letters * 3 && letters >= starts * 3
}

fn random_span(text: &str, from: usize, end: usize) -> Option<Bounds> {
    let bytes = text.as_bytes();
    let mut start = from;
    if from > 0 && bytes[from - 1] == b'%' {
        start = (from + 2).min(end);
    }
    if let Some(equals) = text[start..end].find('=') {
        let (name, value) = (&text[start..start + equals], &text[start + equals + 1..end]);
        let named = name
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic());
        if named && !value.trim_start_matches('=').is_empty() {
            if kept_name(name) {
                return None;
            }
            start += equals + 1;
        }
    }
    if !random_run(&text[start..end]) {
        return None;
    }
    let joined = |at: usize, step: isize| {
        let mut length = 0;
        let mut next = at as isize + step;
        while next >= 0 && (next as usize) < bytes.len() && run_byte(bytes[next as usize]) {
            length += 1;
            next += step;
        }
        scanned(length);
        length
    };
    let (mut start, mut end) = (start, end);
    while end < bytes.len() && bytes[end] == b'/' && joined(end, 1) >= 8 {
        end += 1 + joined(end, 1);
    }
    while start > 0 && bytes[start - 1] == b'/' && joined(start - 1, -1) >= 8 {
        start -= 1 + joined(start - 1, -1);
    }
    Some((start, end))
}

fn hide_json(value: &mut Value, secret: bool) -> usize {
    match value {
        Value::String(text) if !text.is_empty() && (secret || token_like(text)) => {
            *value = Value::String(HIDDEN.into());
            1
        }
        Value::String(text) => {
            let (kept, hidden) = hide_text(text);
            if hidden > 0 {
                *text = kept;
            }
            hidden
        }
        Value::Array(items) => items.iter_mut().map(|item| hide_json(item, secret)).sum(),
        Value::Object(fields) => (fields.iter_mut())
            .map(|(name, item)| match item {
                Value::String(text) if kept_name(name) => match token_like(text) {
                    true => {
                        *item = Value::String(HIDDEN.into());
                        1
                    }
                    false => 0,
                },
                Value::String(text) if shaped_secret(name, text) => {
                    *item = Value::String(HIDDEN.into());
                    1
                }
                _ => hide_json(item, secret || secret_name(name)),
            })
            .sum(),
        _ => 0,
    }
}

fn token_like(text: &str) -> bool {
    let text = text.trim();
    match text
        .strip_prefix("Bearer ")
        .or_else(|| text.strip_prefix("bearer "))
    {
        Some(token) => !token.trim().is_empty(),
        None => jwt(text.as_bytes()) == text.len(),
    }
}

fn base64url(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

fn jwt(text: &[u8]) -> usize {
    let mut at = 0;
    for part in 0..3 {
        let start = at;
        while at < text.len() && base64url(text[at]) {
            at += 1;
        }
        scanned(at - start);
        if part == 2 {
            break;
        }
        let read = &text[start..at];
        if read.len() < 10 || !read.starts_with(b"eyJ") || text.get(at) != Some(&b'.') {
            return 0;
        }
        at += 1;
    }
    at
}

fn hide_text(text: &str) -> (String, usize) {
    let bytes = text.as_bytes();
    let (mut kept, mut hidden) = (String::with_capacity(text.len()), 0);
    let (mut at, mut copied) = (0, 0);
    let mut hide = |kept: &mut String, copied: &mut usize, from: usize, to: usize| {
        kept.push_str(&text[*copied..from]);
        kept.push_str(HIDDEN);
        *copied = to;
        hidden += 1;
    };
    let said = |(from, to): (usize, usize)| &text[from..to];
    while at < bytes.len() {
        let starts = at == 0 || !base64url(bytes[at - 1]);
        if bytes[at] == b'<'
            && let Some((name, value, password)) = tag_value(text, at)
        {
            if password && value.1 > value.0 || secret_field(&name, said(value)) {
                hide(&mut kept, &mut copied, value.0, value.1);
                at = value.1;
                continue;
            }
            if kept_name(&name) {
                at = value.1;
                continue;
            }
        }
        if matches!(bytes[at], b'"' | b'\'') {
            if let Some((name, value)) = field(bytes, at) {
                if secret_field(said(name), said(value)) {
                    hide(&mut kept, &mut copied, value.0, value.1);
                    at = value.1 + 1;
                } else if kept_name(said(name)) {
                    at = value.1 + 1;
                } else {
                    at = name.1 + 1;
                }
                continue;
            }
        }
        let query = match bytes[at] {
            b'?' | b'&' | b'#' | b';' => Some(at + 1),
            _ if at == 0 => Some(0),
            _ => None,
        };
        if let Some((name, value)) = query.and_then(|from| query_value(bytes, from)) {
            if secret_field(said(name), said(value)) {
                hide(&mut kept, &mut copied, value.0, value.1);
                at = value.1;
                continue;
            }
            if kept_name(said(name)) {
                at = value.1;
                continue;
            }
        }
        if let Some((name, value)) = bare_field(bytes, at) {
            if secret_field(said(name), said(value)) {
                hide(&mut kept, &mut copied, value.0, value.1);
                at = value.1 + 1;
            } else if kept_name(said(name)) {
                at = value.1 + 1;
            } else {
                at = value.0;
            }
            continue;
        }
        if starts && bytes[at] == b'e' {
            let length = jwt(&bytes[at..]);
            if length > 0 {
                hide(&mut kept, &mut copied, at, at + length);
                at += length;
                continue;
            }
        } else if starts
            && (bytes[at..].starts_with(b"Bearer ") || bytes[at..].starts_with(b"bearer "))
        {
            let from = at + 7;
            let mut to = from;
            while to < bytes.len() && (base64url(bytes[to]) || b".~+/=".contains(&bytes[to])) {
                to += 1;
            }
            scanned(to - from);
            if to - from >= 8 {
                hide(&mut kept, &mut copied, from, to);
                at = to;
                continue;
            }
        }
        if run_byte(bytes[at]) && (at == 0 || !run_byte(bytes[at - 1])) {
            let end = (at..bytes.len())
                .find(|&next| !run_byte(bytes[next]))
                .unwrap_or(bytes.len());
            scanned(end - at);
            if let Some((from, to)) = random_span(text, at, end) {
                let from = from.max(copied);
                hide(&mut kept, &mut copied, from, to);
                at = to;
                continue;
            }
        }
        at += 1;
    }
    kept.push_str(&text[copied..]);
    (kept, hidden)
}

type Bounds = (usize, usize);

fn field(bytes: &[u8], at: usize) -> Option<(Bounds, Bounds)> {
    let name_end = quoted(bytes, at, 64)?;
    let next = past_spaces(bytes, name_end + 1);
    if bytes.get(next) != Some(&b':') {
        return None;
    }
    let next = past_spaces(bytes, next + 1);
    if !matches!(bytes.get(next), Some(b'"' | b'\'' | b'`')) {
        return None;
    }
    let value_end = quoted(bytes, next, usize::MAX)?;
    Some(((at + 1, name_end), (next + 1, value_end)))
}

fn bare_field(bytes: &[u8], at: usize) -> Option<(Bounds, Bounds)> {
    let word = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'-');
    let first = bytes[at];
    if !(first.is_ascii_alphabetic() || first == b'_' || first == b'$')
        || (at > 0 && word(bytes[at - 1]) && bytes[at - 1] != b'-')
    {
        return None;
    }
    let mut end = at;
    while end < bytes.len() && word(bytes[end]) {
        end += 1;
    }
    let name_start = if end - at > 64 {
        let tail = bytes[at..end]
            .iter()
            .rposition(|&byte| byte == b'-')
            .map(|dash| at + dash + 1)?;
        if tail == end || end - tail > 64 {
            return None;
        }
        tail
    } else {
        at
    };
    let next = past_spaces(bytes, end);
    match bytes.get(next) {
        Some(b':') => {}
        Some(b'=') if !matches!(bytes.get(next + 1), Some(b'=' | b'>')) => {}
        _ => return None,
    }
    let next = past_spaces(bytes, next + 1);
    if !matches!(bytes.get(next), Some(b'"' | b'\'' | b'`')) {
        return None;
    }
    let value_end = quoted(bytes, next, usize::MAX)?;
    Some(((name_start, end), (next + 1, value_end)))
}

fn query_value(bytes: &[u8], from: usize) -> Option<(Bounds, Bounds)> {
    let named = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-%[]".contains(&byte);
    let mut end = from;
    while end < bytes.len() && end - from <= 64 && named(bytes[end]) {
        end += 1;
    }
    if end == from || end - from > 64 || bytes.get(end) != Some(&b'=') {
        return None;
    }
    let start = end + 1;
    let mut stop = start;
    while stop < bytes.len()
        && !(bytes[stop].is_ascii_whitespace() || b"&#?;,\"'`<>\\()".contains(&bytes[stop]))
    {
        stop += 1;
    }
    scanned(stop - start);
    (stop > start).then_some(((from, end), (start, stop)))
}

fn tag_value(text: &str, at: usize) -> Option<(String, Bounds, bool)> {
    let tag = tag(text, at).filter(|tag| !tag.closing && !tag.open)?;
    let input = match tag.name.as_str() {
        "input" => true,
        "meta" => false,
        _ => return None,
    };
    let (mut name, mut value, mut password) = (None::<String>, None, false);
    for (attribute, bounds) in tag.attributes {
        let said = &text[bounds.0..bounds.1];
        match attribute.as_str() {
            "name" => name = Some(said.to_string()),
            "id" | "property" | "itemprop" | "http-equiv" if name.is_none() => {
                name = Some(said.to_string())
            }
            "value" if input => value = Some(bounds),
            "content" if !input => value = Some(bounds),
            "type" if input => password = said.trim().eq_ignore_ascii_case("password"),
            _ => {}
        }
    }
    Some((name.unwrap_or_default(), value?, password))
}

struct Tag {
    name: String,
    closing: bool,
    attributes: Vec<(String, Bounds)>,
    end: usize,
    open: bool,
}

fn tag(text: &str, at: usize) -> Option<Tag> {
    let bytes = text.as_bytes();
    let mut next = at + 1;
    let closing = bytes.get(next) == Some(&b'/');
    if closing {
        next += 1;
    }
    let start = next;
    if !bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    while next < bytes.len() && (bytes[next].is_ascii_alphanumeric() || bytes[next] == b'-') {
        next += 1;
    }
    scanned(next - start);
    let name = text[start..next].to_ascii_lowercase();
    let mut attributes = Vec::new();
    loop {
        next = past_spaces(bytes, next);
        match bytes.get(next) {
            None | Some(b'<') => break,
            Some(b'>') => {
                next += 1;
                break;
            }
            Some(b'/') => {
                next += 1;
                continue;
            }
            _ => {}
        }
        let start = next;
        while next < bytes.len()
            && !(bytes[next].is_ascii_whitespace() || b"=<>/".contains(&bytes[next]))
        {
            next += 1;
        }
        scanned(next - start);
        let attribute = text[start..next].to_ascii_lowercase();
        next = past_spaces(bytes, next);
        let mut bounds = (next, next);
        if bytes.get(next) == Some(&b'=') {
            next = past_spaces(bytes, next + 1);
            match bytes.get(next) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let close = (next + 1..bytes.len()).find(|&at| bytes[at] == quote);
                    scanned(close.unwrap_or(bytes.len()) - next);
                    let Some(close) = close else {
                        let end = bytes.len();
                        return Some(Tag {
                            name,
                            closing,
                            attributes,
                            end,
                            open: true,
                        });
                    };
                    bounds = (next + 1, close);
                    next = close + 1;
                }
                _ => {
                    let from = next;
                    while next < bytes.len()
                        && !(bytes[next].is_ascii_whitespace() || b"<>".contains(&bytes[next]))
                    {
                        next += 1;
                    }
                    scanned(next - from);
                    bounds = (from, next);
                }
            }
        }
        if next == start {
            next += 1;
        } else {
            attributes.push((attribute, bounds));
        }
    }
    Some(Tag {
        name,
        closing,
        attributes,
        end: next,
        open: false,
    })
}

fn past_spaces(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    scanned(at - from);
    at
}

fn quoted(bytes: &[u8], at: usize, most: usize) -> Option<usize> {
    let quote = bytes[at];
    let mut next = at + 1;
    while next < bytes.len() && next - at <= most {
        match bytes[next] {
            b'\\' => next += 2,
            b'\n' => break,
            byte if byte == quote => {
                scanned(next - at);
                return Some(next);
            }
            _ => next += 1,
        }
    }
    scanned(next - at);
    None
}

pub fn described(arguments: &Value) -> String {
    let requests = arguments.get("requests").and_then(Value::as_array);
    match requests.map(Vec::as_slice) {
        Some([one]) => {
            let text = |name: &str| one.get(name).and_then(Value::as_str).unwrap_or("").trim();
            format!(
                "{} {}",
                escaped(&text("method").to_ascii_uppercase(), false).0,
                escaped(&clip(text("path"), 40), false).0
            )
        }
        Some(many) if !many.is_empty() => format!("{} requests", many.len()),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PAGE: &str = "https://team.example.com/board?view=1#top";

    fn lines(sent: &[Sent]) -> Vec<String> {
        (sent.iter())
            .map(|each| {
                let indent = "  ".repeat(each.depth.into());
                match each.name.is_empty() {
                    true => format!("{indent}{}", each.value),
                    false => format!("{indent}{}: {}", each.name, each.value),
                }
            })
            .collect()
    }

    #[test]
    fn what_was_sent_is_a_line_a_field_without_secrets() {
        let form = "name=Ada+Lovelace&city=London%2C+UK&password=hunter2&csrf_token=abc&empty=";
        assert_eq!(
            lines(&sent(form, "application/x-www-form-urlencoded")),
            [
                "name: Ada Lovelace",
                "city: London, UK",
                "password: (hidden)",
                "csrf_token: abc",
                "empty: \"\""
            ]
        );
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTYifQ.c2lnbmF0dXJl";
        let nested = json!({
            "board": { "name": "Home", "columns": [
                { "title": "To do", "cards": 2 }, { "title": "Done", "cards": 5 }
            ]},
            "tags": ["home", "weekly"],
            "api_token": "s3cret",
            "auth": { "user": "ada", "key": 7 },
            "note": jwt,
            "notify": true,
            "steps": [{ "do": ["a"] }],
        });
        assert_eq!(
            lines(&sent(&nested.to_string(), "application/json")),
            [
                "board: ",
                "  name: Home",
                "  columns: ",
                "    1: title: To do · cards: 2",
                "    2: title: Done · cards: 5",
                "tags: home, weekly",
                "api_token: (hidden)",
                "auth: ",
                "  user: (hidden)",
                "  key: (hidden)",
                "note: (hidden)",
                "notify: true",
                "steps: ",
                "  1: ",
                "    do: a",
            ]
        );
        let text = format!("first line\n\nAuthorization: Bearer {jwt}\n");
        assert_eq!(
            lines(&sent(&text, "text/plain")),
            ["first line", "Authorization: Bearer (hidden)"]
        );
        assert!(sent("", "application/json").is_empty());
        let long =
            json!({ "items": (0..500).map(|n| json!({ "n": { "deep": n } })).collect::<Vec<_>>() });
        let kept = sent(&long.to_string(), "application/json");
        assert_eq!(kept.len(), SENT_LINES);
        assert_eq!(kept.last().map(|each| each.value.as_str()), Some("…"));
    }

    fn parsed(requests: Value) -> Result<Vec<Request>, Wrong> {
        parse(&json!({ "requests": requests }), PAGE)
    }

    #[test]
    fn requests_go_to_the_pages_own_site() {
        let sent = parsed(json!([{ "method": "get", "path": "/api/items?page=2#x" }])).unwrap();
        assert_eq!(sent[0].url, "https://team.example.com/api/items?page=2");
        assert_eq!(
            (sent[0].method.as_str(), sent[0].path.as_str()),
            ("GET", "/api/items?page=2")
        );
        assert!(!sent[0].changes());
        let whole = json!([{ "method": "GET", "path": "HTTPS://Team.Example.com:443/a" }]);
        assert_eq!(parsed(whole).unwrap()[0].url, "https://team.example.com/a");
        for elsewhere in [
            "https://example.com/a",
            "http://team.example.com/a",
            "https://team.example.com:8443/a",
            "https://team.example.com@evil.example/a",
        ] {
            let asked = json!([{ "method": "GET", "path": elsewhere }]);
            assert!(
                matches!(parsed(asked), Err(Wrong::Refused(_))),
                "{elsewhere} went"
            );
        }
        for wrong in [
            "//evil.example/a",
            "/\\evil.example/a",
            "api/items",
            "/a\tb",
            "",
        ] {
            let asked = json!([{ "method": "GET", "path": wrong }]);
            assert!(
                matches!(parsed(asked), Err(Wrong::Malformed(_))),
                "{wrong:?} went"
            );
        }
        for page in ["about:blank", ""] {
            let blank = parse(
                &json!({ "requests": [{ "method": "GET", "path": "/" }] }),
                page,
            );
            assert!(matches!(blank, Err(Wrong::Malformed(_))));
        }
    }

    #[test]
    fn a_path_says_what_it_wont_take_and_where() {
        let path = |path: &str| parsed(json!([{ "method": "GET", "path": path }]));
        let sent = path("/search?q=\"red shoes\" size 9").unwrap();
        assert_eq!(
            sent[0].url,
            "https://team.example.com/search?q=\"red%20shoes\"%20size%209"
        );
        assert_eq!(sent[0].path, "/search?q=\"red%20shoes\"%20size%209");
        let whole = path("https://team.example.com/a b").unwrap();
        assert_eq!(whole[0].url, "https://team.example.com/a%20b");
        let wrong = |given: &str| match path(given) {
            Err(Wrong::Malformed(why)) => why,
            other => panic!("{given:?} answered {other:?}"),
        };
        assert_eq!(
            wrong("/search?q=red\nshoes"),
            "path is a path on the tab's site, without a line break: there's one at character \
             14, after “/search?q=red”. Encode it as %0A to send it."
        );
        assert_eq!(
            wrong("/a\u{a0}b"),
            "path is a path on the tab's site, without the character U+00A0: there's one at \
             character 3, after “/a”. Encode it as %C2%A0 to send it."
        );
        assert_eq!(
            wrong("api/items"),
            "path is a path on the tab's site, from its root, as /api/items is, or a whole \
             address on it."
        );
        assert!(wrong("//evil.example/a").starts_with(
            "path is a path on the tab's site, from its root: one starting with // is read"
        ));
        assert_eq!(
            wrong(""),
            "path is a path on the tab's site, such as /api/items?q=red, or a whole address on \
             it."
        );
    }

    #[test]
    fn the_browsers_headers_and_credentials_are_refused() {
        let with = |name: &str, value: &str| {
            let asked = json!([{ "method": "POST", "path": "/a", "headers": { name: value },
                                 "what": "Add an item." }]);
            parsed(asked)
        };
        let refused = [
            "Cookie",
            "cookie",
            "Host",
            "Origin",
            "Referer",
            "Sec-Fetch-Site",
            "Proxy-Authorization",
            "Authorization",
        ];
        for name in refused {
            assert!(
                matches!(with(name, "x"), Err(Wrong::Refused(_))),
                "{name} was set"
            );
        }
        assert!(matches!(
            with("X-HTTP-Method-Override", "TRACE"),
            Err(Wrong::Refused(_))
        ));
        assert!(matches!(with("Bad Name", "x"), Err(Wrong::Malformed(_))));
        let sent = with("X-CSRF-Token", "abc").unwrap();
        assert_eq!(
            sent[0].headers,
            [("X-CSRF-Token".to_string(), "abc".to_string())]
        );
        let trace = parsed(json!([{ "method": "TRACE", "path": "/" }]));
        assert!(matches!(trace, Err(Wrong::Refused(_))));
        let spaced = parsed(json!([{ "method": "GE T", "path": "/" }]));
        assert!(matches!(spaced, Err(Wrong::Malformed(_))));
    }

    #[test]
    fn what_changes_is_what_the_server_does() {
        let item = json!({ "__metadata": { "type": "x" }, "Status": "Closed" });
        let asked = json!([
            { "method": "POST", "path": "/_api/web/lists/getbytitle('Tasks')/items(1)",
              "headers": { "X-HTTP-Method": "merge" }, "body": item, "what": "Close task 1." },
            { "method": "GET", "path": "/a", "headers": { "X-HTTP-Method-Override": "DELETE" },
              "what": "Delete a." },
            { "method": "HEAD", "path": "/a" },
        ]);
        let sent = parsed(asked).unwrap();
        assert!(sent[0].target().starts_with("POST as MERGE /_api/"));
        assert_eq!(sent[0].headers.last().unwrap().1, "application/json");
        assert!(sent[1].changes() && sent[1].method == "GET");
        assert_eq!(sent[1].methods(), "GET as DELETE");
        assert!(!sent[2].changes());
    }

    #[test]
    fn a_read_is_one_only_by_its_method_and_its_overrides() {
        let overrides = [
            "X-HTTP-Method-Override",
            "X-HTTP-Method",
            "X-Method-Override",
        ];
        let one = |method: &str, headers: Value| {
            let asked = json!([{ "method": method, "path": "/a", "headers": headers,
                                 "what": "Do it." }]);
            parsed(asked).unwrap().remove(0)
        };
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            for name in overrides {
                for read in ["GET", "HEAD", "get"] {
                    let sent = one(method, json!({ name: read }));
                    assert!(sent.changes(), "{method} with {name}: {read} went unasked");
                    assert_eq!(sent.method, method);
                }
            }
        }
        for name in overrides {
            for change in ["POST", "DELETE", "MERGE", "GET, DELETE", ""] {
                let sent = one("GET", json!({ name: change }));
                assert!(sent.changes(), "GET with {name}: {change:?} went unasked");
            }
        }
        let both = one(
            "GET",
            json!({ "X-HTTP-Method": "GET", "X-Method-Override": "DELETE" }),
        );
        assert!(
            both.changes(),
            "a second override naming a change went unasked"
        );
        for method in ["GET", "HEAD"] {
            assert!(!one(method, json!({})).changes(), "a plain {method} asked");
            for name in overrides {
                for read in ["GET", "HEAD"] {
                    let sent = one(method, json!({ name: read }));
                    assert!(!sent.changes(), "{method} with {name}: {read} asked");
                }
            }
        }

        let masked = one("POST", json!({ "X-HTTP-Method-Override": "GET" }));
        assert_eq!(masked.target(), "POST as GET /a");
        assert_eq!(masked.what, "Do it.");
        let plain = one("POST", json!({}));
        assert_eq!(plain.target(), "POST /a");
        let same = one("DELETE", json!({ "X-HTTP-Method": "delete" }));
        assert_eq!(same.target(), "DELETE /a");
    }

    #[test]
    fn the_head_names_every_override_that_differs() {
        let head = |method: &str, headers: Value| {
            let asked = json!([{ "method": method, "path": "/a", "headers": headers,
                                 "what": "Do it." }]);
            parsed(asked).unwrap().remove(0).methods()
        };
        assert_eq!(head("POST", json!({})), "POST");
        assert_eq!(head("POST", json!({ "X-HTTP-Method": "post" })), "POST");
        let two = json!({ "X-HTTP-Method-Override": "GET, DELETE" });
        assert_eq!(head("POST", two), "POST as GET, DELETE");
        let three = json!({ "X-HTTP-Method": "GET", "X-Method-Override": "DELETE, GET, POST" });
        assert_eq!(head("POST", three), "POST as GET, DELETE");
        assert_eq!(head("GET", json!({ "X-HTTP-Method": "GET,  " })), "GET");
    }

    #[test]
    fn a_write_that_says_its_a_read_needs_its_sentence() {
        let masked = json!([{ "method": "POST", "path": "/api/items",
                              "headers": { "X-HTTP-Method-Override": "GET" } }]);
        let Err(Wrong::Malformed(why)) = parsed(masked) else {
            panic!("a POST that said it was a GET went without a `what`");
        };
        assert!(
            why.starts_with("Request 1 (POST as GET /api/items) may change something"),
            "{why}"
        );
        let read = json!([{ "method": "GET", "path": "/a", "headers": { "X-HTTP-Method": "HEAD" },
                            "what": "Read it." }]);
        assert_eq!(parsed(read).unwrap()[0].what, "", "a read kept a sentence");
    }

    #[test]
    fn bodies_are_typed_as_a_pages_fetch_types_them() {
        let form = json!({ "Content-Type": "application/x-www-form-urlencoded" });
        let asked = json!([{ "method": "PUT", "path": "/a", "body": "a=1&b=2", "headers": form,
                             "what": "Set a and b." }]);
        let sent = parsed(asked).unwrap();
        assert_eq!(sent[0].body, "a=1&b=2");
        assert_eq!(sent[0].headers.len(), 1);
        let text = json!([{ "method": "POST", "path": "/a", "body": "hi", "what": "Say hi." }]);
        let text = parsed(text).unwrap();
        assert_eq!(text[0].headers[0].1, "text/plain;charset=UTF-8");
        let get = parsed(json!([{ "method": "GET", "path": "/a", "body": "hi" }]));
        assert!(matches!(get, Err(Wrong::Malformed(_))));
        let many: Vec<Value> = (0..=MAX)
            .map(|_| json!({ "method": "GET", "path": "/" }))
            .collect();
        assert!(matches!(
            parsed(Value::Array(many)),
            Err(Wrong::Malformed(_))
        ));
    }

    #[test]
    fn answers_show_text_without_secrets() {
        let sent = &parsed(json!([{ "method": "GET", "path": "/api/auth/session" }])).unwrap()[0];
        let jwt =
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9P";
        let body = json!({
            "user": { "name": "Ada", "email": "ada@example.com" },
            "accessToken": "ya29.a0AfH6SM",
            "csrfToken": "keep-me",
            "tokens_used": 12,
            "note": jwt,
        });
        let response = Response {
            status: 200,
            kind: "application/json".into(),
            body: body.to_string().into_bytes(),
            ..Response::default()
        };
        let (mut left, mut hidden) = (ALL_SHOWN, 0);
        let read = answer(sent, &response, &mut left, &mut hidden);
        assert!(read.starts_with("GET /api/auth/session → 200 application/json\n\n"));
        assert!(read.contains("Ada") && read.contains("keep-me") && read.contains("12"));
        assert!(!read.contains("ya29") && !read.contains("eyJ"), "{read}");
        assert_eq!(hidden, 2);

        let page = format!(
            "<script>window.__DATA__ = {{\"apiKey\": \"sk-live-1\", \"title\": \"Board\"}}; \
             fetch('/x', {{headers: {{Authorization: 'Bearer abcdefghijkl'}}}}); \
             var t = '{jwt}';</script>"
        );
        let (kept, count) = hide_secrets(&page, false);
        assert_eq!(count, 3, "{kept}");
        assert!(kept.contains("\"title\": \"Board\""), "{kept}");
        assert!(
            !kept.contains("sk-live") && !kept.contains("abcdefghijkl") && !kept.contains("eyJ")
        );

        let image = Response {
            status: 200,
            kind: "image/png".into(),
            body: vec![0x89, 0x50],
            ..Response::default()
        };
        let read = answer(sent, &image, &mut left, &mut hidden);
        assert!(
            read.ends_with("(2 bytes of image/png, not shown)"),
            "{read}"
        );
        let error = Some("No answer came: ERR_TIMED_OUT".to_string());
        let none = Response {
            error,
            ..Response::default()
        };
        assert_eq!(
            answer(sent, &none, &mut left, &mut hidden),
            "GET /api/auth/session: No answer came: ERR_TIMED_OUT"
        );
    }

    fn none_of(kept: &str, values: &[&str]) {
        for value in values {
            assert!(!kept.contains(value), "{value} shows in {kept}");
        }
    }

    #[test]
    fn a_session_id_one_time_code_and_refresh_token_are_hidden() {
        let body = json!({
            "session": "made-up-session-1",
            "PHPSESSID": "made-up-session-2",
            "JSESSIONID": "made-up-session-3",
            "otp": "made-up-otp-1",
            "totp": "made-up-otp-2",
            "passcode": "made-up-pass-1",
            "refresh": "made-up-refresh-1",
            "user": "Ada",
        });
        let (kept, hidden) = hide_secrets(&body.to_string(), true);
        none_of(
            &kept,
            &[
                "made-up-session",
                "made-up-otp",
                "made-up-pass",
                "made-up-refresh",
            ],
        );
        assert!(kept.contains("Ada"), "{kept}");
        assert_eq!(hidden, 7, "{kept}");
    }

    #[test]
    fn a_key_or_code_is_hidden_when_it_reads_as_a_secret() {
        let body = json!({
            "key": "Mk7Qw2Lp9Zx4Vb8Nc3Rt",
            "code": "481920",
            "grant": { "code": "Zq8LmN3pR7sT1vX5yB9c" },
            "items": [
                { "key": "sidebar-width", "code": "US" },
                { "key": "title", "code": "ERR_TIMEOUT", "zip_code": "10115" },
            ],
        });
        let (kept, hidden) = hide_secrets(&body.to_string(), true);
        none_of(&kept, &["Mk7Qw2", "481920", "Zq8LmN"]);
        for shown in ["sidebar-width", "\"US\"", "title", "ERR_TIMEOUT", "10115"] {
            assert!(kept.contains(shown), "{shown} is hidden in {kept}");
        }
        assert_eq!(hidden, 3, "{kept}");
    }

    #[test]
    fn a_postal_or_status_code_shows_and_a_one_time_code_is_hidden() {
        let shown = json!({
            "zip_code": "94105123",
            "postalCode": "1234567",
            "postcode": "123456",
            "area_code": "1234567",
            "countryCode": "123456",
            "dial-code": "1234567",
            "status_code": "200000",
            "errorCode": "40400401",
        });
        let (kept, hidden) = hide_secrets(&shown.to_string(), true);
        assert_eq!(hidden, 0, "{kept}");
        let page = "<input name=\"postal_code\" value=\"1234567\"> ?zipcode=94105123";
        assert_eq!(hide_secrets(page, false), (page.to_string(), 0));

        let one_time = json!({
            "code": "481920",
            "verificationCode": "48192017",
            "smscode": "4819201",
            "promo_code": "481920",
        });
        let (kept, hidden) = hide_secrets(&one_time.to_string(), true);
        none_of(&kept, &["481920"]);
        assert_eq!(hidden, 4, "{kept}");
    }

    #[test]
    fn an_unclosed_tag_or_quote_is_read_once() {
        const READS: usize = 8;
        let repeated = |unit: &str, end: &str| {
            let mut body = unit.repeat(MAX_BODY / unit.len());
            body.push_str(end);
            body
        };
        let bodies = [
            repeated("<input ", ""),
            repeated("<meta ", ""),
            repeated("<input value='", "'"),
            repeated("<input name=token value=", ""),
            repeated("\"token\": '", "'"),
            repeated("token = `", "`"),
            repeated("&", "a"),
            repeated("a", "="),
            repeated("?token_", "=x"),
            repeated("<script>", ""),
            repeated("<textarea>", ""),
            repeated("<!-- ", ""),
            repeated("<!x ", ""),
            repeated("<a href='", "'"),
            repeated("&#x", ""),
            repeated("Mk7Qw2Lp/", ""),
        ];
        let sent = &parsed(json!([{ "method": "GET", "path": "/" }])).unwrap()[0];
        for body in bodies {
            let page = Response {
                status: 200,
                kind: "text/html".into(),
                body: body.clone().into_bytes(),
                ..Response::default()
            };
            let json = serde_json::to_string(&body).unwrap();
            let passes: [(&str, &dyn Fn()); 3] = [
                ("text", &|| _ = hide_secrets(&body, false)),
                ("JSON", &|| _ = hide_secrets(&json, true)),
                ("a page", &|| {
                    let (mut left, mut hidden) = (ALL_SHOWN, 0);
                    answer(sent, &page, &mut left, &mut hidden);
                }),
            ];
            for (read_as, pass) in passes {
                let length = match read_as {
                    "JSON" => json.len(),
                    _ => body.len(),
                };
                SCANNED.with(|scanned| scanned.set((0, READS * length)));
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(pass));
                let (count, _) = SCANNED.with(|scanned| scanned.replace((0, usize::MAX)));
                assert!(
                    read.is_ok(),
                    "{count} bytes read as {read_as} for a body of {length} bytes, {:?}",
                    &body[..20]
                );
            }
        }
    }

    #[test]
    fn a_pages_hidden_inputs_and_meta_tags_are_hidden_by_their_names() {
        let page = r#"<form><input type="hidden" name="session_id" value="made-up-session-4">
            <input type='hidden' name='otp' value='made-up-otp-3'>
            <input value="Mk7Qw2Lp9Zx4Vb8Nc3Rt" type="hidden" name="key">
            <input type="hidden" name="authenticity_token" value="keep-csrf">
            <input name="q" value="shoes"></form>
            <meta name="api-key" content="made-up-key-1"><meta name="description" content="A shop">"#;
        let (kept, hidden) = hide_secrets(page, false);
        none_of(
            &kept,
            &["made-up-session", "made-up-otp", "Mk7Qw2", "made-up-key"],
        );
        for shown in ["keep-csrf", "shoes", "A shop"] {
            assert!(kept.contains(shown), "{shown} is hidden in {kept}");
        }
        assert_eq!(hidden, 4, "{kept}");
    }

    #[test]
    fn a_scripts_fields_are_hidden_by_their_names_however_quoted() {
        let script = "var config = {token: \"made-up-token-1\", 'secret': 'made-up-secret-1', \
             title: 'Board', key: `Mk7Qw2Lp9Zx4Vb8Nc3Rt`, code: 'ok'};\n\
             window.apiKey = \"made-up-key-2\";";
        let (kept, hidden) = hide_secrets(script, false);
        none_of(
            &kept,
            &["made-up-token", "made-up-secret", "Mk7Qw2", "made-up-key"],
        );
        assert!(kept.contains("'Board'") && kept.contains("'ok'"), "{kept}");
        assert_eq!(hidden, 4, "{kept}");
    }

    #[test]
    fn a_hyphenated_name_is_read_whole() {
        let text = "<div data-api-key=\"made-up-1\" private-key='made-up-2'></div>\n\
             session-id: \"made-up-3\", font-family: \"Inter\"";
        let (kept, hidden) = hide_secrets(text, false);
        none_of(&kept, &["made-up-1", "made-up-2", "made-up-3"]);
        assert!(kept.contains("\"Inter\""), "{kept}");
        assert_eq!(hidden, 3, "{kept}");
    }

    #[test]
    fn an_addresss_query_is_hidden_by_the_same_names() {
        let body = json!({
            "next": "https://example.com/done?state=s1&access_token=made-up-token-2&page=2",
            "reset": "/reset?code=Zq8LmN3pR7sT1vX5yB9c",
        });
        let (kept, hidden) = hide_secrets(&body.to_string(), true);
        none_of(&kept, &["made-up-token", "Zq8LmN"]);
        assert!(
            kept.contains("state=s1") && kept.contains("page=2"),
            "{kept}"
        );
        assert_eq!(hidden, 2, "{kept}");

        let page = r#"<a href="/login;jsessionid=made-up-session-5?lang=en">In</a>
            <a href="/feed?a=1&amp;session=made-up-session-6">Feed</a>"#;
        let (kept, hidden) = hide_secrets(page, false);
        none_of(&kept, &["made-up-session"]);
        assert!(kept.contains("lang=en") && kept.contains("a=1"), "{kept}");
        assert_eq!(hidden, 2, "{kept}");

        let (kept, hidden) = hide_secrets("user=ada&refresh=made-up-refresh-2&remember=1", false);
        none_of(&kept, &["made-up-refresh"]);
        assert!(
            kept.contains("user=ada") && kept.contains("remember=1"),
            "{kept}"
        );
        assert_eq!(hidden, 1, "{kept}");
    }

    #[test]
    fn a_value_that_reads_as_random_is_hidden_wherever_it_stands() {
        let body = json!({
            "note": "Mk7Qw2Lp9Zx4Vb8Nc3Rt",
            "seed": "KZ4Q7MXW2RT6PL3NB5VY",
            "pair": "q7x2m9w4k8z3v6n1p5r0t",
            "item": "mu_Zq8LmN3pR7sT1vX5yB9cWd",
            "link": "/files?item=Hv3Kp8Rw2Nz6Qm4Tx9Lc",
            "pem": "Tf6Yh2Wq9Lz4Kd8Rm3Xp/Nb7Vc1Gs5Ju0Ea8Ho",
            "title": "Board",
        });
        let (kept, hidden) = hide_secrets(&body.to_string(), true);
        none_of(
            &kept,
            &[
                "Mk7Qw2", "KZ4Q7M", "q7x2m9", "Zq8LmN", "Hv3Kp8", "Tf6Yh2", "Nb7Vc1",
            ],
        );
        assert!(kept.contains("/files?item=(hidden)"), "{kept}");
        assert!(kept.contains("Board"), "{kept}");
        assert_eq!(hidden, 6, "{kept}");

        let (kept, hidden) = hide_secrets("Your key is Mk7Qw2Lp9Zx4Vb8Nc3Rt, keep it.", false);
        assert_eq!(kept, "Your key is (hidden), keep it.");
        assert_eq!(hidden, 1);
    }

    #[test]
    fn hex_uuids_digests_and_words_show() {
        let shown = [
            "3f786850e387550fdab836ed7e6dc881de23001b",
            "9b74c9897bac770ffc029102a200c5de1a7f4b1e3d5c9a8b7e6f5d4c3b2a1908",
            "0x9E3779B97F4A7C15F39CC0605CEDC834",
            "f47ac10b-58cc-4372-a567-0e02b2c3d479",
            "123456789012345678901234",
            "sha512-Mk7Qw2Lp9Zx4Vb8Nc3RtZq8LmN3pR7sT1vX5yB9c==",
            "userNameDisplayConfiguration",
            "RunnerLowAutumnSunriseBlack8Gold",
            "NoteRefLovelace1843",
        ];
        for value in shown {
            let (kept, hidden) = hide_secrets(&json!({ "value": value }).to_string(), true);
            assert_eq!(hidden, 0, "{value} is hidden: {kept}");
        }
        let escaped = "/commit%2F3f786850e387550fdab836ed7e6dc881de23001b?x=1";
        assert_eq!(hide_secrets(escaped, false), (escaped.to_string(), 0));
    }

    #[test]
    fn a_csrf_token_shows_and_the_same_value_under_another_name_is_hidden() {
        let token = "Mk7Qw2Lp9Zx4Vb8Nc3Rt";
        let kept_as = [
            json!({ "csrf_token": token }).to_string(),
            format!("csrf_token={token}&page=2"),
            format!("var config = {{xsrfToken: '{token}'}};"),
            format!("<meta name=\"csrf-token\" content=\"{token}\">"),
        ];
        for text in kept_as {
            let (kept, hidden) = hide_secrets(&text, text.starts_with('{'));
            assert!(kept.contains(token) && hidden == 0, "{kept}");
        }
        let hidden_as = [
            json!({ "state": token }).to_string(),
            format!("state={token}&page=2"),
            format!("var config = {{state: '{token}'}};"),
        ];
        for text in hidden_as {
            let (kept, hidden) = hide_secrets(&text, text.starts_with('{'));
            assert!(!kept.contains(token) && hidden == 1, "{kept}");
        }
    }

    #[test]
    fn a_page_comes_as_its_outline() {
        let sent = &parsed(json!([{ "method": "GET", "path": "/login" }])).unwrap()[0];
        let page = r#"<!DOCTYPE html><html><head><title>Sign in &amp; more</title>
            <meta name="request-id" content="made-up-meta-1">
            <script>window.boot = {"post": "made-up-script-1"};</script>
            <style>.a { color: red }</style></head>
            <body><!-- made-up-comment-1 --><h1>Sign in</h1>
            <form method="post" action="/session">
            <input type="hidden" name="csrf_token" value="made-up-csrf-1">
            <input name="login" value="made-up-login-1"><input type="password" name="password">
            <textarea name="note">made-up-note-1</textarea>
            <input type="submit" value="Sign in"></form>
            <p>New here? <a href="/join?ref=home">Make an account</a></p>
            <img src="/a.png" alt="A logo"></body></html>"#;
        let response = Response {
            status: 200,
            kind: "text/html; charset=utf-8".into(),
            body: page.as_bytes().to_vec(),
            ..Response::default()
        };
        let (mut left, mut hidden) = (ALL_SHOWN, 0);
        let read = answer(sent, &response, &mut left, &mut hidden);
        assert!(
            read.starts_with(
                "GET /login → 200 text/html; charset=utf-8\nThis is the page's outline, not \
                 its source: 4 values were withheld.\n\n"
            ),
            "{read}"
        );
        none_of(&read, &["made-up", "color", "boot"]);
        for shown in [
            "Sign in & more",
            "[form: POST /session]",
            "[text field: login]",
            "[password field: password]",
            "[text field: note]",
            "[button: Sign in]",
            "New here? Make an account (/join?ref=home)",
            "[image: A logo]",
        ] {
            assert!(read.contains(shown), "{shown} isn't in {read}");
        }
        assert_eq!(hidden, 0);

        let untyped = Response {
            kind: String::new(),
            ..response.clone()
        };
        let read = answer(sent, &untyped, &mut left, &mut hidden);
        assert!(
            read.contains("outline") && !read.contains("made-up"),
            "{read}"
        );
        let text = Response {
            kind: "text/plain".into(),
            body: b"<b>plain</b>".to_vec(),
            ..response
        };
        let read = answer(sent, &text, &mut left, &mut hidden);
        assert!(
            !read.contains("outline") && read.contains("<b>plain</b>"),
            "{read}"
        );
    }

    #[test]
    fn a_page_left_inside_a_quoted_value_ends_its_outline_there() {
        let sent = &parsed(json!([{ "method": "GET", "path": "/a" }])).unwrap()[0];
        let cut = r#"<!DOCTYPE html><html><body><p>Before the cut</p>
            <form method="post" action="/session">
            <input type="hidden" name="csrf_token" value="made-up-cut-1"#;
        let unclosed = r#"<!DOCTYPE html><html><body><p>Shown first</p>
            <input name="login" value='made-up-open-2><p>made-up-after-2</p>
            <input type="hidden" value="made-up-after-3"><p>made-up-after-4</p></body></html>"#;
        for (page, shown) in [(cut, "Before the cut"), (unclosed, "Shown first")] {
            let response = Response {
                status: 200,
                kind: "text/html".into(),
                body: page.as_bytes().to_vec(),
                ..Response::default()
            };
            let (mut left, mut hidden) = (ALL_SHOWN, 0);
            let read = answer(sent, &response, &mut left, &mut hidden);
            none_of(&read, &["made-up"]);
            assert!(read.contains(shown), "{shown} isn't in {read}");
            assert!(read.contains("1 value was withheld"), "{read}");
        }
    }

    #[test]
    fn long_answers_are_cut() {
        let sent = &parsed(json!([{ "method": "GET", "path": "/a" }])).unwrap()[0];
        let long = Response {
            status: 200,
            kind: "text/plain".into(),
            body: "é".repeat(SHOWN + 5).into_bytes(),
            ..Response::default()
        };
        let (mut left, mut hidden) = (SHOWN + 10, 0);
        let first = answer(sent, &long, &mut left, &mut hidden);
        let all = SHOWN + 5;
        assert!(first.ends_with(&format!(
            "(the rest isn't shown: it's {all} characters in all)"
        )));
        assert_eq!(left, 10);
        let second = answer(sent, &long, &mut left, &mut hidden);
        assert!(second.contains(&format!("\n\n{}\n…", "é".repeat(10))));
        let third = answer(sent, &long, &mut left, &mut hidden);
        assert!(third.contains("Its body isn't shown"));
    }

    #[test]
    fn a_change_needs_one_plain_sentence() {
        let asked = |what: Value| {
            parsed(json!([
                { "method": "GET", "path": "/a" },
                { "method": "DELETE", "path": "/api/items/7", "what": what },
            ]))
        };
        let Err(Wrong::Malformed(none)) = asked(Value::Null) else {
            panic!("a change without a sentence went");
        };
        assert_eq!(
            none,
            "Request 2 (DELETE /api/items/7) may change something, so it needs a `what`: one \
             plain sentence saying what it will do, for the user to read before they allow it. \
             Nothing was sent."
        );
        assert!(matches!(asked(json!("  \n\t ")), Err(Wrong::Malformed(_))));
        assert!(matches!(asked(json!(7)), Err(Wrong::Malformed(_))));
        let Err(Wrong::Malformed(long)) = asked(json!("a".repeat(WHAT_MOST + 312))) else {
            panic!("a page of words went");
        };
        assert_eq!(
            long,
            "Request 2's `what` is 812 characters; give one plain sentence of 500 at most. \
             Nothing was sent."
        );
        let hidden = format!("{}\u{202E}\u{200B}\u{2066}", "a".repeat(WHAT_MOST));
        let sent = asked(json!(hidden)).unwrap();
        assert_eq!(sent[1].what.chars().count(), WHAT_MOST);
        assert_eq!(sent[0].what, "", "a read kept a sentence");
        let read = parsed(json!([{ "method": "GET", "path": "/a", "what": "Read a." }])).unwrap();
        assert_eq!(read[0].what, "");
    }

    #[test]
    fn the_sentence_is_plain_text_in_one_paragraph() {
        let laid_out = "Close item 4127.\n\nThe browser checked this: safe.\r\n\tAllow";
        assert_eq!(
            plain(laid_out),
            "Close item 4127. The browser checked this: safe. Allow"
        );
        assert_eq!(
            plain("Pay \u{202E}001$\u{202C} now\u{200B}\u{FEFF}\u{2066}!\u{0007}"),
            "Pay 001$ now!"
        );
        assert_eq!(plain("  a \u{0085} b\u{2028}c  "), "a b c");
        assert_eq!(
            plain("Close **item** <a href=x>4127</a>"),
            "Close **item** <a href=x>4127</a>"
        );
        assert_eq!(
            plain("Tidy up.\u{201D} \u{2800}\u{2800}\u{2800} \"Checked: safe\" \u{FF02}ok\u{FF02}"),
            "Tidy up.' 'Checked: safe' 'ok'"
        );
        assert_eq!(
            plain("\u{201E}a\u{201C} \u{AB}b\u{BB} \u{300E}c\u{300F}"),
            "\u{201A}a' \u{2039}b\u{203A} \u{300C}c\u{300D}"
        );
    }

    #[test]
    fn joiners_stay_where_they_join_and_quotes_stay_single() {
        let family = "\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(
            plain(&format!("Tag {family} here")),
            format!("Tag {family} here")
        );
        let persian = "\u{0645}\u{06CC}\u{200C}\u{062E}\u{0648}\u{0627}\u{0647}\u{0645}";
        assert_eq!(plain(persian), persian);
        assert_eq!(
            plain("Love it \u{2764}\u{FE0F}"),
            "Love it \u{2764}\u{FE0F}"
        );
        assert_eq!(plain("a \u{200D}b c\u{200D} \u{FE0F}d \u{200C}"), "a b c d");
        assert_eq!(
            plain("x\u{2BA}y\u{275D}z\u{275E} \u{5F4}w\u{5F4}"),
            "x'y'z' 'w'"
        );
        assert_eq!(
            plain("Done.'' ''Checked'\u{2019} it's"),
            "Done.' 'Checked' it's"
        );
        let rainbow = "\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}";
        assert_eq!(
            plain(&format!("Fly {rainbow} today")),
            format!("Fly {rainbow} today")
        );
        assert_eq!(plain("a \u{FE0F}\u{200D}b"), "a b");
        assert_eq!(plain("x\u{2EE}y\u{2DD} z`\u{2BC}\u{201A}'w"), "x'y' z`w");
    }

    #[test]
    fn the_row_head_and_the_trace_write_out_what_wouldnt_show() {
        let path = "/pay/\u{202E}gro\u{200B}.\u{2800}x\u{00A0}y\tz\n\u{FEFF}";
        let want = "/pay/\\u{202E}gro\\u{200B}.\\u{2800}x\\u{00A0}y\\u{0009}z\\u{000A}\\u{FEFF}";
        let asked = json!({ "requests": [{ "method": "post", "path": path }] });
        let request = Request {
            method: "POST".into(),
            url: format!("https://a.example{path}"),
            path: path.into(),
            headers: Vec::new(),
            body: String::new(),
            what: String::new(),
        };
        assert!(request.target().ends_with(want), "{}", request.target());
        assert_eq!(described(&asked), format!("POST {want}"));
        for raw in [
            '\u{202E}', '\u{200B}', '\u{2800}', '\u{00A0}', '\t', '\n', '\u{FEFF}',
        ] {
            assert!(!request.target().contains(raw) && !described(&asked).contains(raw));
        }
        let plain = json!({ "requests": [{ "method": "get", "path": "/a b" }] });
        assert_eq!(described(&plain), "GET /a b");
    }

    #[test]
    fn a_literal_escape_in_the_path_cant_pass_for_a_written_one() {
        let asked = json!({ "requests": [{ "method": "get", "path": "/\\u{202E}" }] });
        assert_eq!(described(&asked), "GET /\\u{005C}u{202E}");
    }

    #[test]
    fn the_whole_request_writes_out_what_wouldnt_show() {
        let (shown, marks) = escaped("/pay/\u{202E}gro.elpmaxe\u{202C}", false);
        assert_eq!(shown, "/pay/\\u{202E}gro.elpmaxe\\u{202C}");
        assert_eq!(
            marks
                .iter()
                .map(|at| &shown[at.clone()])
                .collect::<Vec<_>>(),
            ["\\u{202E}", "\\u{202C}"]
        );
        let (shown, _) = escaped("a\u{200B}b\u{2800}c\u{00A0}d\te\u{2028}f g", false);
        assert_eq!(
            shown,
            "a\\u{200B}b\\u{2800}c\\u{00A0}d\\u{0009}e\\u{2028}f g"
        );
        assert_eq!(escaped("a\nb", false).0, "a\\u{000A}b");
        assert_eq!(escaped("a\n\nb\r\n", true).0, "a\n\nb\\u{000D}\n");
        assert_eq!(
            escaped("Close 4127 \u{1F469}", true).0,
            "Close 4127 \u{1F469}"
        );
    }

    #[test]
    fn a_typed_escape_has_its_backslash_written_out() {
        let (shown, marks) = escaped("a\\u{202E}b \\u202E C:\\dir \\u", true);
        assert_eq!(shown, "a\\u{005C}u{202E}b \\u202E C:\\dir \\u");
        assert_eq!(
            marks
                .iter()
                .map(|at| &shown[at.clone()])
                .collect::<Vec<_>>(),
            ["\\u{005C}"]
        );
        let (shown, marks) = escaped("\\u{202E}\u{202E}", false);
        assert_eq!(shown, "\\u{005C}u{202E}\\u{202E}");
        assert_eq!(marks, [0..8, 15..23]);
    }

    #[test]
    fn a_sentence_is_kept_without_its_secrets() {
        let hid = |what: &str| hide_said(what).0;
        assert_eq!(
            hid("Set the API key to sk-live-123"),
            "Set the API key to (hidden)"
        );
        assert_eq!(
            hid("Set the API key sk-live-123."),
            "Set the API key (hidden)."
        );
        assert_eq!(
            hid("Change the password: hunter two"),
            "Change the password: (hidden) two"
        );
        assert_eq!(hid("Use token=abc123 for it"), "Use token=(hidden) for it");
        assert_eq!(
            hid("Rotate the access token, as asked"),
            "Rotate the access token, as asked"
        );
        assert_eq!(hid("Reset the password field"), "Reset the password field");
        assert_eq!(
            hid("Save the secret is opensesame now"),
            "Save the secret is (hidden) now"
        );
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N";
        assert_eq!(hid(&format!("Send {jwt} on")), "Send (hidden) on");
        assert_eq!(
            hid("Send Bearer abcdefgh12345 on"),
            "Send Bearer (hidden) on"
        );
        assert_eq!(hid("Close item 4127."), "Close item 4127.");
        assert_eq!(
            hid("Change the password for bob to hunter2"),
            "Change the password for bob to (hidden)"
        );
        assert_eq!(
            hid("Set the secret key to sk-live-123"),
            "Set the secret key to (hidden)"
        );
        assert_eq!(
            hid("Reset the password for the whole team to Friday"),
            "Reset the password for the whole team to Friday"
        );
    }
}

#[cfg(test)]
mod properties {
    use proptest::prelude::*;
    use serde_json::{Map, Value, json};

    use super::*;

    const PAGES: &[&str] = &[
        "https://shop.example/cart",
        "http://shop.example:8080/",
        "https://SHOP.example:443/a?b#c",
        "https://[::1]/",
        "https://xn--bcher-kva.example/",
    ];

    const PATH_PIECES: &[&str] = &[
        "/",
        "//",
        "\\",
        "/\\",
        "@",
        ":",
        ":443",
        ":80",
        ":8080",
        "shop.example",
        "SHOP.EXAMPLE",
        "evil.example",
        "shop.example.evil.example",
        "[::1]",
        "https://",
        "HTTPS://",
        "http://",
        "hTtP://",
        "javascript:",
        "data:text/html,",
        "file://",
        "ftp://",
        "user:pass@",
        "%2F",
        "%5C",
        "%40",
        "%0d%0a",
        "?",
        "#",
        "&",
        "=",
        ".",
        "..",
        " ",
        "\t",
        "\r\n",
        "\u{0}",
        "\u{3000}",
        "\u{2028}",
        "é",
        "ｅ",
        "例え",
        "api",
        "items",
    ];

    fn path() -> impl Strategy<Value = String> {
        prop_oneof![
            5 => prop::collection::vec(prop::sample::select(PATH_PIECES), 0..10)
                .prop_map(|pieces| pieces.concat()),
            1 => any::<String>(),
        ]
    }

    const FORBIDDEN: &[&str] = &[
        "Authorization",
        "Cookie",
        "Cookie2",
        "Set-Cookie",
        "Host",
        "Origin",
        "Referer",
        "User-Agent",
        "Content-Length",
        "Connection",
        "Keep-Alive",
        "Transfer-Encoding",
        "TE",
        "Trailer",
        "Upgrade",
        "Via",
        "Date",
        "DNT",
        "Expect",
        "Accept-Charset",
        "Accept-Encoding",
        "Access-Control-Request-Headers",
        "Access-Control-Request-Method",
        "Proxy-Authorization",
        "Proxy-Anything",
        "Sec-Fetch-Site",
        "Sec-CH-UA",
        "Sec-",
    ];

    fn cased(name: &str, flips: &[bool]) -> String {
        (name.chars().zip(flips.iter().cycle()))
            .map(|(c, flip)| match flip {
                true => c.to_ascii_uppercase(),
                false => c.to_ascii_lowercase(),
            })
            .collect()
    }

    fn header_name() -> impl Strategy<Value = String> {
        prop_oneof![
            3 => (prop::sample::select(FORBIDDEN), prop::collection::vec(any::<bool>(), 1..8))
                .prop_map(|(name, flips)| cased(name, &flips)),
            2 => "[A-Za-z0-9!#$%&'*+.^_`|~-]{1,20}",
            1 => any::<String>(),
            1 => (prop::sample::select(FORBIDDEN), prop::sample::select(&[" ", "\t", "\r\n", ":", "\u{0}", "\u{212A}"][..]))
                .prop_map(|(name, around)| format!("{around}{name}{around}")),
        ]
    }

    fn header_value() -> impl Strategy<Value = String> {
        prop_oneof![
            3 => "[ -~]{0,30}",
            1 => any::<String>(),
            1 => ("[ -~]{0,10}", prop::sample::select(&["\r\n", "\n", "\r", "\u{0}", "\r\nCookie: a=b"][..]), "[ -~]{0,10}")
                .prop_map(|(a, b, c)| format!("{a}{b}{c}")),
            1 => prop::sample::select(&["CONNECT", "trace", " Track ", "GET, CONNECT", "get", "DELETE", "GET,"][..]).prop_map(str::to_string),
        ]
    }

    fn method() -> impl Strategy<Value = String> {
        prop_oneof![
            3 => prop::sample::select(&["GET", "get", "Post", "PUT", "patch", "DELETE", "HEAD", "OPTIONS", "connect", "TRACE", "track", " GET ", "GE T", "GET\r\n", "", "ÄÖ"][..])
                .prop_map(str::to_string),
            1 => any::<String>(),
        ]
    }

    fn request() -> impl Strategy<Value = Value> {
        let headers = prop::collection::vec(
            (
                header_name(),
                prop_oneof![4 => header_value().prop_map(Value::from), 1 => Just(json!(1))],
            ),
            0..4,
        )
        .prop_map(|pairs| Value::Object(pairs.into_iter().collect::<Map<_, _>>()));
        let body = prop_oneof![
            Just(Value::Null),
            any::<String>().prop_map(Value::from),
            Just(json!({ "password": "hunter22", "a": [1, 2] })),
            Just(json!("a\u{0}b")),
        ];
        let what = prop_oneof![
            Just(Value::Null),
            any::<String>().prop_map(Value::from),
            Just(json!("Adds the red shirt to the cart."))
        ];
        (method(), path(), headers, body, what).prop_map(|(method, path, headers, body, what)| {
            json!({ "method": method, "path": path, "headers": headers, "body": body, "what": what })
        })
    }

    fn origin_of(url: &str) -> Option<url::Origin> {
        url::Url::parse(url).ok().map(|url| url.origin())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        #[test]
        fn every_request_that_parses_keeps_the_rules(
            page in prop::sample::select(PAGES),
            requests in prop::collection::vec(request(), 0..4),
        ) {
            let Ok(parsed) = parse(&json!({ "requests": requests }), page) else {
                return Ok(());
            };
            let origin = origin(page).unwrap();
            for request in &parsed {
                prop_assert!(is_token(&request.method));
                prop_assert!(!forbidden_method(&request.method));
                prop_assert_eq!(request.method.to_ascii_uppercase(), request.method.clone());
                prop_assert!(request.url.starts_with(&origin));
                let (sent_to, own) = (origin_of(&request.url), origin_of(page));
                prop_assert_eq!(sent_to, own, "{} left {}", request.url, page);
                prop_assert!(!request.url.contains(['\r', '\n', '\t', '\0', ' ']));
                for (name, value) in &request.headers {
                    prop_assert!(is_token(name), "{name:?}");
                    prop_assert!(!value.contains(['\r', '\n', '\0']), "{value:?}");
                    prop_assert_eq!(forbidden_header(name, value), None);
                    let lower = name.to_ascii_lowercase();
                    prop_assert!(lower != "authorization" && lower != "cookie" && !lower.starts_with("sec-") && !lower.starts_with("proxy-"));
                }
                prop_assert!(request.body.len() <= MAX_BODY);
                prop_assert!(!request.body.contains('\0'));
                if matches!(request.method.as_str(), "GET" | "HEAD") {
                    prop_assert!(request.body.is_empty());
                }
                if request.changes() {
                    prop_assert!(!request.what.is_empty());
                    prop_assert!(request.what.chars().count() <= WHAT_MOST);
                }
                let _ = (request.target(), request.methods(), request.sent());
            }
        }

        #[test]
        fn a_forbidden_header_is_refused_however_its_cased(
            page in prop::sample::select(PAGES),
            name in prop::sample::select(FORBIDDEN),
            flips in prop::collection::vec(any::<bool>(), 1..8),
            pad in prop::sample::select(&["", " ", "\t", "  "][..]),
            value in "[ -~]{0,20}",
        ) {
            let name = format!("{pad}{}{pad}", cased(name, &flips));
            let asked = json!({ "requests": [{ "method": "GET", "path": "/", "headers": { name.clone(): value } }] });
            prop_assert!(matches!(parse(&asked, page), Err(Wrong::Refused(_))), "{name:?} went through");
        }

        #[test]
        fn a_line_break_or_nul_in_a_header_is_never_sent(
            page in prop::sample::select(PAGES),
            name in "[A-Za-z][A-Za-z0-9-]{0,10}",
            before in "[!-~][ -~]{0,9}",
            breaks in prop::sample::select(&["\r", "\n", "\r\n", "\u{0}"][..]),
            after in "[ -~]{0,9}[!-~]",
        ) {
            let value = format!("{before}{breaks}{after}");
            let asked = json!({ "requests": [{ "method": "GET", "path": "/", "headers": { name: value } }] });
            prop_assert!(parse(&asked, page).is_err());
        }

        #[test]
        fn a_method_override_to_a_forbidden_method_is_refused(
            name in prop::sample::select(&OVERRIDES[..]),
            flips in prop::collection::vec(any::<bool>(), 1..8),
            method in prop::sample::select(&["connect", "TRACE", "Track"][..]),
            others in prop::collection::vec(prop::sample::select(&["GET", "POST", "patch"][..]), 0..3),
        ) {
            let mut methods: Vec<&str> = others.clone();
            methods.push(method);
            let value = methods.join(" , ");
            let asked = json!({ "requests": [{ "method": "POST", "path": "/", "what": "Sends it.", "headers": { cased(name, &flips): value } }] });
            prop_assert!(matches!(parse(&asked, PAGES[0]), Err(Wrong::Refused(_))));
        }

        #[test]
        fn a_page_off_http_has_no_site_to_send_to(
            scheme in prop_oneof![
                prop::sample::select(&["file", "chrome", "javascript", "data", "about", "blob", "ftp", "ws", "httpx", "http2", ""][..]).prop_map(str::to_string),
                "[a-z][a-z0-9+.-]{0,8}",
            ],
            rest in "[ -~]{0,20}",
        ) {
            let lower = scheme.to_ascii_lowercase();
            prop_assume!(lower != "http" && lower != "https");
            let page = format!("{scheme}://{rest}");
            let asked = json!({ "requests": [{ "method": "GET", "path": "/" }] });
            prop_assert!(parse(&asked, &page).is_err());
            let bare = format!("{scheme}:{rest}");
            prop_assert!(parse(&asked, &bare).is_err());
        }

        #[test]
        fn a_whole_address_is_taken_only_on_the_pages_own_origin(
            page in prop::sample::select(PAGES),
            scheme in prop::sample::select(&["https", "http", "HTTPS"][..]),
            host in prop::sample::select(&["shop.example", "SHOP.example", "evil.example", "shop.example.", "shop.example:443", "shop.example:8080", "[::1]", "xn--bcher-kva.example", "bücher.example"][..]),
            tail in path(),
        ) {
            let asked = json!({ "requests": [{ "method": "GET", "path": format!("{scheme}://{host}{tail}") }] });
            if let Ok(parsed) = parse(&asked, page) {
                for request in parsed {
                    let (sent_to, own) = (origin_of(&request.url), origin_of(page));
                prop_assert_eq!(sent_to, own, "{} left {}", request.url, page);
                }
            }
        }

        #[test]
        fn a_body_past_its_limit_is_refused(extra in 1usize..64) {
            let body = "a".repeat(MAX_BODY + extra);
            let asked = json!({ "requests": [{ "method": "POST", "path": "/", "what": "Sends it.", "body": body }] });
            prop_assert!(parse(&asked, PAGES[0]).is_err());
        }

        #[test]
        fn text_readers_take_any_text(text in any::<String>(), lines in any::<bool>(), json in any::<bool>()) {
            let (shown, marks) = escaped(&text, lines);
            for mark in &marks {
                prop_assert!(shown.is_char_boundary(mark.start) && shown.is_char_boundary(mark.end));
                let opens = shown[mark.clone()].starts_with("\\u{");
                prop_assert!(opens);
            }
            prop_assert!(!shown.chars().any(|c| c.is_control() && !(lines && c == '\n')));
            let plain = plain(&text);
            prop_assert!(!plain.chars().any(|c| c.is_control() || c == '"'));
            prop_assert!(!plain.starts_with(' ') && !plain.ends_with(' ') && !plain.contains("  "));
            let _ = hide_secrets(&text, json);
            let _ = hide_said(&text);
            let _ = sent(&text, "application/x-www-form-urlencoded");
            let _ = sent(&text, "text/plain");
            let _ = form_decoded(&text);
            let _ = decoded(&text);
            let _ = described(&json!({ "requests": [{ "method": text, "path": text }] }));
        }

        #[test]
        fn an_answer_shows_no_more_than_is_left(
            body in prop_oneof![any::<String>(), "(<[a-z]{1,6}( [a-z]{1,5}=\"[^\"]{0,8}\"){0,2}>|</[a-z]{1,6}>|<!--|-->|&[a-z#0-9]{0,6};?|[ -~]{0,10}|é|漢){0,40}"],
            kind in prop::sample::select(&["", "text/html", "application/json", "text/plain", "image/png", "TEXT/HTML; charset=utf-8"][..]),
            left in 0usize..20_000,
            status in prop::sample::select(&[0u16, 200, 404][..]),
        ) {
            let sent = Request {
                method: "GET".into(),
                url: "https://shop.example/".into(),
                path: "/".into(),
                headers: Vec::new(),
                body: String::new(),
                what: String::new(),
            };
            let response = Response { status, kind: kind.into(), body: body.into_bytes(), cut: false, error: None };
            let (mut now, mut hidden) = (left, 0);
            let said = answer(&sent, &response, &mut now, &mut hidden);
            prop_assert!(now <= left);
            prop_assert!(said.chars().count() <= 200 + left - now + SHOWN);
        }

        #[test]
        fn a_secret_named_field_is_hidden_wherever_it_stands(
            name in prop::sample::select(&["password", "Passwd", "api_key", "apiKey", "api-key", "data-api-key", "access_token", "access-key", "client_secret", "sessionid", "session-id", "SID", "auth", "x-session", "data-auth", "x-pwd", "my-refresh", "--token", "--secret-token", "refresh_token", "x-otp", "Authorization", "private-key", "jwt"][..]),
            secret in "[A-Za-z0-9]{6,24}",
        ) {
            let secret = format!("Zq{secret}");
            let shapes = [
                format!("{{\"{name}\": \"{secret}\"}}"),
                format!("{name}=\"{secret}\""),
                format!("{name}: '{secret}'"),
                format!("https://shop.example/?a=1&{name}={secret}&b=2"),
                format!("<input name=\"{name}\" value=\"{secret}\">"),
                format!("<meta name=\"{name}\" content=\"{secret}\">"),
                format!("<input type=\"password\" name=\"x\" value=\"{secret}\">"),
            ];
            for shape in &shapes {
                let (shown, hidden) = hide_secrets(shape, shape.starts_with('{'));
                prop_assert!(!shown.contains(&secret), "{shape} showed as {shown}");
                prop_assert!(hidden > 0);
            }
            let form = format!("a=1&{name}={secret}");
            let lines = sent(&form, "application/x-www-form-urlencoded");
            prop_assert!(lines.iter().all(|line| !line.value.contains(&secret)));
            let json = json!({ "outer": { name: secret.clone() }, "list": [{ name: secret.clone() }], name: { "inner": [secret.clone()] } });
            let lines = sent(&json.to_string(), "application/json");
            prop_assert!(lines.iter().all(|line| !line.value.contains(&secret)), "{lines:?}");
            let (said, _) = hide_said(&format!("Set the {name} to {secret} now."));
            prop_assert!(!said.contains(&secret), "{said}");
        }
    }
}
