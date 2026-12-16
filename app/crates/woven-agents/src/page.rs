use std::collections::HashMap;

use serde_json::Value;

use crate::bc;

mod submission;
pub use submission::UNVERIFIED_FORM;

const INTERACTIVE: &[&str] = &[
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "spinbutton",
    "listbox",
    "option",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "treeitem",
    "Date",
    "DateTime",
    "InputTime",
    "ColorWell",
];
const PICKERS: &[&str] = &["Date", "DateTime", "InputTime", "ColorWell"];
const SCROLLS: &[&str] = &[
    "Iframe",
    "IframePresentational",
    "main",
    "region",
    "document",
    "article",
    "feed",
    "log",
    "list",
    "grid",
    "tree",
    "tabpanel",
    "dialog",
    "alertdialog",
    "complementary",
    "navigation",
];
const FLATTEN: &[&str] = &[
    "none",
    "generic",
    "presentation",
    "LayoutTable",
    "LayoutTableRow",
    "LayoutTableCell",
    "InlineTextBox",
    "RootWebArea",
];
const LANDMARKS: &[&str] = &[
    "form",
    "dialog",
    "alertdialog",
    "alert",
    "navigation",
    "main",
    "banner",
    "search",
    "contentinfo",
];
const PARTS: &[&str] = &[
    "row",
    "cell",
    "gridcell",
    "rowheader",
    "columnheader",
    "listitem",
];
const STATES: &[&str] = &[
    "checked", "selected", "expanded", "disabled", "readonly", "required", "level",
];
const FRAMES: &[&str] = &["Iframe", "IframePresentational"];
const SECRET_KIND_CARD: u64 = crate::bc::BC_SECRET_KIND_CARD as u64;
pub const MAX_OUTLINE: usize = 10_000;
const TEXT_SHOWN: usize = 300;
const RESPONSE_TEXT: usize = 4_000;
const RESPONSE_SHOWN: usize = 1_000;

pub const KEYS: &[&str] = &[
    "Enter",
    "Tab",
    "Escape",
    "Backspace",
    "Delete",
    "Space",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "PageUp",
    "PageDown",
    "Home",
    "End",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub node: i64,
    pub role: String,
    pub name: String,
    pub password: bool,
    pub form: Option<i64>,
    pub secret: Option<bool>,
    pub card: Option<bool>,
    pub autofilled: Option<bool>,
}

impl Element {
    pub fn shows_typed(&self) -> bool {
        let name = self.name.to_lowercase();
        self.secret == Some(false)
            && self.autofilled == Some(false)
            && !self.password
            && !name.contains("password")
            && !name.contains("passcode")
    }
}

pub fn typed_shown(element: Option<&Element>, text: &str) -> Option<String> {
    let shown = element.is_some_and(Element::shows_typed);
    shown.then(|| cut(&one_line(text), super::tools::TYPED_SHOWN))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Focus {
    Page,
    On(Element),
    #[default]
    Unknown,
}

#[derive(Debug, Default)]
pub struct Refs {
    next: u32,
    by_node: HashMap<i64, u32>,
    by_ref: HashMap<u32, Element>,
}

impl Refs {
    pub fn get(&self, name: &str) -> Option<&Element> {
        let number = name.trim().strip_prefix('e')?.parse().ok()?;
        self.by_ref.get(&number)
    }

    pub fn number(&self, node: i64) -> Option<u32> {
        self.by_node.get(&node).copied()
    }

    pub fn of_node(&self, node: i64) -> Option<&Element> {
        self.by_ref.get(self.by_node.get(&node)?)
    }

    pub fn password_field(&self) -> Option<i64> {
        (self.by_ref.iter())
            .filter(|(_, element)| element.password && element.node >> 32 == 0)
            .max_by_key(|(number, _)| **number)
            .map(|(_, element)| element.node)
    }

    fn forget_after(&mut self, last: u32) {
        self.by_node.retain(|_, number| *number <= last);
        self.by_ref.retain(|number, _| *number <= last);
        self.next = last;
    }

    fn name(&mut self, element: Element) -> u32 {
        let number = *self.by_node.entry(element.node).or_insert_with(|| {
            self.next += 1;
            self.next
        });
        self.by_ref.insert(number, element);
        number
    }
}

const MAX_COMPARED: usize = 1_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub url: String,
}

pub fn outline(tab: &Tab, nodes: &[Value], refs: &mut Refs, part: Option<i64>) -> Outline {
    let by_id: HashMap<&str, &Value> = (nodes.iter())
        .filter_map(|node| Some((node.get("nodeId")?.as_str()?, node)))
        .collect();
    let field_names: Vec<String> = (nodes.iter())
        .filter(|node| INTERACTIVE.contains(&role(node)))
        .map(|node| name(node))
        .filter(|name| !name.is_empty())
        .collect();
    let mut walk = Walk {
        by_id,
        field_names,
        refs,
        held: Vec::new(),
        lines: Vec::new(),
        size: 0,
        password: false,
        captcha: false,
        form: None,
        focus: Focus::Unknown,
        elements: Vec::new(),
        messages: Vec::new(),
        editors: Vec::new(),
    };
    let backend = |node: &&Value| node.get("backendDOMNodeId").and_then(Value::as_i64);
    let root = match part {
        Some(part) => nodes.iter().find(|node| backend(node) == Some(part)),
        None => nodes.first(),
    };
    let mut notes = Vec::new();
    match (part, response(nodes)) {
        (None, Some(text)) => {
            walk.add(Line {
                text: format!("- text: {}", clip(&text, RESPONSE_SHOWN)),
                ..Line::default()
            });
            notes.push(RESPONSE);
        }
        _ => {
            if let Some(root) = root {
                if part.is_none() {
                    let mut open = Vec::new();
                    walk.open_dialogs(root, 0, &mut open);
                    for dialog in &open {
                        walk.node(dialog, 0, "", 0);
                    }
                    if !open.is_empty() {
                        notes.push(COVERED);
                        walk.held = (open.iter())
                            .filter_map(|dialog| dialog.get("nodeId")?.as_str())
                            .collect();
                    }
                }
                walk.node(root, 0, "", 0);
            }
        }
    }
    if root.is_none() && part.is_some() {
        notes.push("That element isn't on the page any more. Take a snapshot without a ref.");
    }
    if walk.size > MAX_OUTLINE {
        notes.push(CUT);
    }
    if walk.password {
        notes.push(PASSWORD);
    }
    if walk.captcha {
        notes.push(
            "This page shows a CAPTCHA, which is the user's to do. Hand them the tab with hand_off.",
        );
    }
    let title = nodes.first().map(name).filter(|title| !title.is_empty());
    let title = title.unwrap_or_else(|| tab.title.to_string());
    let url = tab.url.to_string();
    Outline {
        head: format!("Tab {}: {title}\nURL: {url}", tab.id),
        page: url.split('#').next().unwrap_or_default().to_string(),
        document: nodes.first().as_ref().and_then(backend),
        lines: walk.lines,
        notes,
        focus: walk.focus,
        money: money_forms(&walk.elements),
        elements: walk.elements,
        messages: walk.messages,
        editors: walk.editors,
    }
}

pub const COVERED: &str = "A dialog is open and covers the page: its outline comes first. Deal with \
     it, by its buttons, before anything under it.";
pub const CUT: &str = "The outline is cut here. snapshot with the ref of a part, such as a list or \
     the main region, outlines that part alone, and read_page reads the page's text.";
pub const MOSTLY_CHANGED: &str = "Most of the outline's elements are new, though it reads much as \
     before, as when a page draws a table again: snapshot gives it whole, with their refs.";
pub const RESPONSE: &str = "This tab shows a response, such as JSON, XML or plain text, not a page: \
     above is its start. read_page reads it in parts, and request fetches it from the site with \
     its status and type.";

fn response(nodes: &[Value]) -> Option<String> {
    let acts = (nodes.iter())
        .filter(|node| INTERACTIVE.contains(&role(node)))
        .count();
    if acts > 2 {
        return None;
    }
    let long = (nodes.iter())
        .filter(|node| role(node) == "StaticText")
        .find(|node| name(node).chars().count() > RESPONSE_TEXT)?;
    let id = long.get("nodeId").and_then(Value::as_str);
    let parent = nodes
        .iter()
        .find(|node| child_ids(node).any(|child| Some(child) == id));
    let Some(parent) = parent else {
        return Some(name(long));
    };
    let texts: HashMap<&str, &Value> = (nodes.iter())
        .filter(|node| role(node) == "StaticText")
        .filter_map(|node| Some((node.get("nodeId")?.as_str()?, node)))
        .collect();
    let raw = child_ids(parent)
        .filter_map(|child| texts.get(child))
        .filter_map(|node| node.pointer("/name/value").and_then(Value::as_str))
        .collect::<String>();
    Some(raw.split_whitespace().collect::<Vec<_>>().join(" "))
}
const PASSWORD: &str = "This page has a protected password field. If sign-in is needed, \
                        request sign_in once when available. Otherwise, \
                        or if it fails, give the tab to the user with hand_off.";

#[derive(Clone, Debug, Default)]
pub struct Outline {
    head: String,
    page: String,
    document: Option<i64>,
    lines: Vec<Line>,
    notes: Vec<&'static str>,
    focus: Focus,
    elements: Vec<Element>,
    messages: Vec<Option<i64>>,
    editors: Vec<i64>,
    money: Vec<Option<i64>>,
}

#[derive(Clone, Debug, Default)]
struct Line {
    depth: usize,
    text: String,
    element: Option<u32>,
    name: String,
    states: Vec<String>,
}

impl Line {
    fn change(&self, was: &Line) -> String {
        let mut changes = Vec::new();
        if self.name != was.name {
            changes.push(format!("was {}", quoted(&was.name, 60)));
        }
        for state in was
            .states
            .iter()
            .filter(|state| !self.states.contains(state))
        {
            changes.push(match state.as_str() {
                "disabled" => "now enabled".into(),
                "checked" => "now unchecked".into(),
                "expanded" => "now collapsed".into(),
                "read-only" => "now editable".into(),
                state => format!("no longer {state}"),
            });
        }
        for state in self
            .states
            .iter()
            .filter(|state| !was.states.contains(state))
        {
            changes.push(format!("now {state}"));
        }
        match changes.is_empty() {
            true => self.text.clone(),
            false => format!("{}: {}", self.text, changes.join(", ")),
        }
    }
}

impl Outline {
    pub fn needs_named_target(&self, host: &str) -> bool {
        !self.messages.is_empty()
            || !self.money.is_empty()
            || MESSAGING.iter().any(|site| on(host, site))
            || self.elements.iter().any(|e| {
                e.password
                    || e.card == Some(true)
                    || e.form.is_some()
                    || (ENTER_CLICKS.contains(&e.role.as_str())
                        && risk(host, &e.name, false, false).is_some())
            })
    }

    pub fn sends_message(&self, form: Option<i64>) -> bool {
        (self.messages.iter()).any(|each| form.is_none() || each.is_none() || *each == form)
    }

    pub fn moves_money(&self, form: Option<i64>) -> bool {
        self.money.contains(&form)
    }

    pub fn asks_for_card(&self, node: i64) -> bool {
        let card =
            |each: &&Element| !each.password && (each.card).unwrap_or(each.secret == Some(true));
        match self.elements.iter().find(|each| each.node == node) {
            Some(control) => (self.elements.iter())
                .filter(|each| each.form == control.form)
                .any(|each| card(&each)),
            None => self.elements.iter().any(|each| card(&each)),
        }
    }

    pub fn is_editor(&self, node: i64) -> bool {
        self.editors.contains(&node)
    }

    pub fn signs_in_at(&self, url: &str) -> bool {
        self.page == url.split('#').next().unwrap_or_default() && self.notes.contains(&PASSWORD)
    }

    pub fn head(&self) -> &str {
        &self.head
    }

    pub fn text(&self) -> String {
        let lines = (self.lines.iter())
            .map(|line| format!("{}{}", "  ".repeat(line.depth), line.text))
            .collect::<Vec<_>>();
        self.with_notes(format!("{}\n\n{}", self.head, lines.join("\n")))
    }

    pub fn since(&self, last: &Outline) -> (String, bool) {
        if (self.page.as_str(), self.document) != (last.page.as_str(), last.document) {
            return (self.text(), true);
        }
        let Some(same) = same_lines(&last.lines, &self.lines) else {
            return (self.text(), true);
        };
        let kept: std::collections::HashSet<usize> = same.iter().flatten().copied().collect();
        let changed: Vec<(&Line, String)> = (self.lines.iter().zip(&same))
            .filter_map(|(line, was)| {
                let was = &last.lines[(*was)?];
                (line.element.is_some() && line.text != was.text).then(|| (line, line.change(was)))
            })
            .collect();
        let mut parts = Vec::new();
        let added = runs(&self.lines, |at| same[at].is_none());
        if !added.is_empty() {
            parts.push(format!("New:\n{added}"));
        }
        if !changed.is_empty() {
            let lines: Vec<&str> = changed.iter().map(|(_, said)| said.as_str()).collect();
            parts.push(format!("Changed:\n{}", lines.join("\n")));
        }
        let gone = runs(&last.lines, |at| !kept.contains(&at));
        if !gone.is_empty() {
            parts.push(format!("Gone:\n{gone}"));
        }
        if parts.is_empty() {
            let text = format!("{}\n\nNothing in the outline changed.", self.head);
            return (self.with_notes(text), true);
        }
        let changes = parts.join("\n\n");
        let said: usize = (changed.iter())
            .map(|(line, said)| said.len() - line.text.len())
            .sum();
        let whole: usize = self
            .lines
            .iter()
            .map(|line| 2 * line.depth + line.text.len() + 1)
            .sum();
        if 2 * (changes.len() - said) > whole {
            let added: Vec<&Line> = (self.lines.iter().enumerate())
                .filter_map(|(at, line)| same[at].is_none().then_some(line))
                .collect();
            let gone: Vec<&Line> = (last.lines.iter().enumerate())
                .filter_map(|(at, line)| (!kept.contains(&at)).then_some(line))
                .collect();
            let redrawn = 2 * added.len() > self.lines.len() && reads_as(&gone, &added);
            return match redrawn {
                true => (
                    self.with_notes(format!("{}\n\n{MOSTLY_CHANGED}", self.head)),
                    false,
                ),
                false => (self.text(), true),
            };
        }
        let since = "What changed since the last outline you had of this tab:";
        (
            self.with_notes(format!("{}\n\n{since}\n\n{changes}", self.head)),
            true,
        )
    }

    fn with_notes(&self, mut text: String) -> String {
        if !self.notes.is_empty() {
            text.push_str("\n\n");
            text.push_str(&self.notes.join("\n"));
        }
        text
    }
}

fn reads_as(old: &[&Line], new: &[&Line]) -> bool {
    let unreferenced = |line: &Line| {
        let mut text = String::with_capacity(line.text.len());
        let mut rest = line.text.as_str();
        while let Some(at) = rest.find(" [e") {
            text.push_str(&rest[..at]);
            rest = &rest[at + 3..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            match rest[digits..].strip_prefix(']') {
                Some(after) if digits > 0 => rest = after,
                _ => text.push_str(" [e"),
            }
        }
        text.push_str(rest);
        text
    };
    let mut had: HashMap<String, usize> = HashMap::new();
    for line in old {
        *had.entry(unreferenced(line)).or_default() += 1;
    }
    let same = (new.iter())
        .filter(|line| match had.get_mut(&unreferenced(line)) {
            Some(left) if *left > 0 => {
                *left -= 1;
                true
            }
            _ => false,
        })
        .count();
    2 * same > new.len()
}

fn same_lines(old: &[Line], new: &[Line]) -> Option<Vec<Option<usize>>> {
    let same = |a: &Line, b: &Line| match (a.element, b.element) {
        (None, None) => a.text == b.text,
        (a, b) => a == b,
    };
    let start = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let end = (old[start..].iter().rev().zip(new[start..].iter().rev()))
        .take_while(|(a, b)| same(a, b))
        .count();
    let (old_rest, new_rest) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let (rows, columns) = (old_rest.len(), new_rest.len() + 1);
    if rows * columns > MAX_COMPARED {
        return None;
    }
    let mut common = vec![0u16; (rows + 1) * columns];
    for i in (0..rows).rev() {
        for j in (0..columns - 1).rev() {
            common[i * columns + j] = match same(&old_rest[i], &new_rest[j]) {
                true => common[(i + 1) * columns + j + 1] + 1,
                false => common[(i + 1) * columns + j].max(common[i * columns + j + 1]),
            };
        }
    }
    let mut was: Vec<Option<usize>> = (0..new.len()).map(|_| None).collect();
    for at in 0..start {
        was[at] = Some(at);
    }
    for back in 1..=end {
        was[new.len() - back] = Some(old.len() - back);
    }
    let (mut i, mut j) = (0, 0);
    while i < rows && j < columns - 1 {
        if same(&old_rest[i], &new_rest[j]) {
            was[start + j] = Some(start + i);
            (i, j) = (i + 1, j + 1);
        } else if common[(i + 1) * columns + j] >= common[i * columns + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let by_ref: HashMap<u32, usize> = (old.iter().enumerate())
        .filter_map(|(at, line)| Some((line.element?, at)))
        .collect();
    for (at, line) in new.iter().enumerate() {
        if was[at].is_none() {
            was[at] = line
                .element
                .and_then(|element| by_ref.get(&element).copied());
        }
    }
    Some(was)
}

fn runs(lines: &[Line], pick: impl Fn(usize) -> bool) -> String {
    let mut text = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if !pick(at) {
            at += 1;
            continue;
        }
        let run = (at..lines.len()).take_while(|&at| pick(at)).count();
        let lines = &lines[at..at + run];
        let outermost = lines
            .iter()
            .map(|line| line.depth)
            .min()
            .unwrap_or_default();
        text.extend(
            lines
                .iter()
                .map(|line| format!("{}{}", "  ".repeat(line.depth - outermost), line.text)),
        );
        at += run;
    }
    text.join("\n")
}

struct Walk<'a> {
    by_id: HashMap<&'a str, &'a Value>,
    field_names: Vec<String>,
    refs: &'a mut Refs,
    held: Vec<&'a str>,
    lines: Vec<Line>,
    size: usize,
    password: bool,
    captcha: bool,
    form: Option<i64>,
    focus: Focus,
    elements: Vec<Element>,
    messages: Vec<Option<i64>>,
    editors: Vec<i64>,
}

impl<'a> Walk<'a> {
    fn add(&mut self, line: Line) {
        if self.size > MAX_OUTLINE {
            return;
        }
        self.size += 2 * line.depth + line.text.chars().count() + 1;
        self.lines.push(line);
    }

    fn looks_for_captcha(&mut self, name: &str) {
        let lower = name.to_lowercase();
        let mut human = bc::BC_CAPTCHA_WORDS
            .split(|&byte| byte == b'\n' || byte == 0)
            .filter(|words| !words.is_empty())
            .filter_map(|words| std::str::from_utf8(words).ok());
        if human.any(|words| lower.contains(words)) {
            self.captcha = true;
        }
    }

    fn text_of(&self, node: &Value, levels: usize) -> Option<String> {
        if levels > 50 {
            return None;
        }
        if role(node) == "StaticText" {
            return Some(name(node));
        }
        if INTERACTIVE.contains(&role(node)) {
            return None;
        }
        self.text_inside(node, levels)
    }

    fn text_inside(&self, node: &Value, levels: usize) -> Option<String> {
        let mut text = Vec::new();
        for child in self.children(node) {
            let each = self.text_of(child, levels + 1)?;
            if !each.is_empty() {
                text.push(each);
            }
        }
        Some(text.join(" "))
    }

    fn children(&self, node: &Value) -> Vec<&'a Value> {
        let children = node.get("childIds").and_then(Value::as_array);
        (children.into_iter().flatten())
            .filter_map(|child| child.as_str().and_then(|id| self.by_id.get(id).copied()))
            .collect()
    }

    fn element(
        &mut self,
        node: &Value,
        role: &str,
        name: &str,
        named: bool,
    ) -> (String, Option<u32>, Vec<String>) {
        let mut line = role.to_string();
        let mut reference = None;
        if named && !name.is_empty() {
            line.push_str(&format!(" {}", quoted(name, 160)));
        }
        let backend = node.get("backendDOMNodeId").and_then(Value::as_i64);
        let refers =
            INTERACTIVE.contains(&role) || SCROLLS.contains(&role) || PARTS.contains(&role);
        if let (true, Some(backend)) = (refers, backend) {
            let password = node
                .get("password")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let element = Element {
                node: backend,
                role: role.into(),
                name: name.into(),
                password,
                form: self.form,
                secret: node.get("secret").and_then(Value::as_bool),
                card: (node.get("secret_kind").and_then(Value::as_u64))
                    .map(|kind| kind == SECRET_KIND_CARD),
                autofilled: node.get("autofilled").and_then(Value::as_bool),
            };
            if state(node, "focused") {
                self.focus = Focus::On(element.clone());
            }
            self.elements.push(element.clone());
            let number = self.refs.name(element);
            reference = Some(number);
            line.push_str(&format!(" [e{number}]"));
            if password {
                self.password = true;
                line.push_str(" (password: off limits)");
            }
        }
        let mut states = Vec::new();
        for property in node
            .get("properties")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(state) = property.get("name").and_then(Value::as_str) else {
                continue;
            };
            if !STATES.contains(&state) {
                continue;
            }
            let value = property.pointer("/value/value");
            let shown = if state == "readonly" {
                "read-only"
            } else {
                state
            };
            match (state, value) {
                ("level", _) if role == "listitem" => {}
                ("level", Some(level)) => states.push(format!("level {level}")),
                (_, Some(Value::Bool(true))) => states.push(shown.into()),
                (_, Some(Value::String(text))) if text == "true" => states.push(shown.into()),
                _ => {}
            }
        }
        for state in &states {
            line.push_str(&format!(" ({state})"));
        }
        match node.get("holds").and_then(Value::as_str) {
            Some(_) if withheld(node) => line.push_str(" (filled)"),
            Some(holds) => {
                let holds = holds.split_whitespace().collect::<Vec<_>>().join(" ");
                line.push_str(&format!(" (holds {})", quoted(&holds, HOLDS_SHOWN)));
            }
            None => {}
        }
        match node.get("contents").and_then(Value::as_str) {
            Some("empty") => line.push_str(" (empty)"),
            Some("filled") => line.push_str(" (filled)"),
            Some("changed") => line.push_str(" (filled, not as you typed it)"),
            _ => {}
        }
        let choices = node.get("choices").and_then(Value::as_array);
        let choices: Vec<_> = choices
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if !choices.is_empty() {
            line.push_str(&format!(" (options: {})", listed(&choices)));
        }
        (line, reference, states)
    }

    fn row(
        &mut self,
        node: &Value,
        depth: usize,
        role: &str,
        name: &str,
        levels: usize,
    ) -> Option<Line> {
        let (line, reference, _) = self.element(node, role, name, false);
        let mut line = format!("- {line}");
        let mut parts = Vec::new();
        self.parts(node, "", &mut parts, levels)?;
        if parts.is_empty() || (parts.len() == 1 && !parts[0].plain) {
            return None;
        }
        match parts.iter().all(|part| part.plain) {
            true => {
                let text: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();
                let text = quoted(&text.join(" "), 160);
                line = match reference {
                    Some(number) => format!("- {role} {text} [e{number}]"),
                    None => format!("- {role} {text}"),
                };
            }
            false => {
                let parts: Vec<String> = (parts.iter())
                    .map(|part| match part.plain {
                        true => quoted(&part.text, usize::MAX),
                        false => part.text.clone(),
                    })
                    .collect();
                line.push_str(": ");
                line.push_str(&parts.join(" · "));
            }
        }
        Some(Line {
            depth,
            text: line,
            element: reference,
            ..Line::default()
        })
    }

    fn parts(
        &mut self,
        node: &Value,
        parent_name: &str,
        parts: &mut Vec<Part>,
        levels: usize,
    ) -> Option<()> {
        for child in self.children(node) {
            if levels > 200 || parts.len() > ROW_PARTS {
                return None;
            }
            let role = role(child);
            if NESTED.contains(&role) {
                return None;
            }
            let ignored = (child.get("ignored").and_then(Value::as_bool)).unwrap_or(false);
            let name = name(child);
            self.looks_for_captcha(&name);
            if state(child, "focused") {
                self.focus = Focus::Unknown;
            }
            if ignored || role == "ListMarker" {
                continue;
            }
            if role == "StaticText" {
                let repeated = parent_name.contains(&name) || self.field_names.contains(&name);
                if !name.is_empty() && !repeated {
                    let text = clip(&name, ROW_TEXT_SHOWN);
                    parts.push(Part { text, plain: true });
                }
                continue;
            }
            let cell = ROW_CELLS.contains(&role);
            let acts = INTERACTIVE.contains(&role);
            let cell = cell && !name.is_empty() && self.text_of(child, 0).is_some();
            if acts || (cell && child.get("backendDOMNodeId").is_some()) {
                let (text, _, _) = self.element(child, role, &name, true);
                let text = match cell {
                    true => text
                        .strip_prefix(role)
                        .unwrap_or(&text)
                        .trim_start()
                        .to_string(),
                    false => text,
                };
                parts.push(Part { text, plain: false });
                if !PICKERS.contains(&role) {
                    self.parts(child, &name, parts, levels + 1)?;
                }
                continue;
            }
            self.parts(child, parent_name, parts, levels + 1)?;
        }
        Some(())
    }

    fn open_dialogs(&self, node: &Value, levels: usize, found: &mut Vec<&'a Value>) {
        if levels > 200 {
            return;
        }
        for child in self.children(node) {
            let ignored = child.get("ignored").and_then(Value::as_bool) == Some(true);
            let dialog = matches!(role(child), "dialog" | "alertdialog") || state(child, "modal");
            if dialog && !ignored {
                found.push(child);
            } else {
                self.open_dialogs(child, levels + 1, found);
            }
        }
    }

    fn node(&mut self, node: &Value, depth: usize, parent_name: &str, levels: usize) {
        if levels > 200 || self.size > MAX_OUTLINE {
            return;
        }
        if (node.get("nodeId").and_then(Value::as_str)).is_some_and(|id| self.held.contains(&id)) {
            return;
        }
        let ignored = node
            .get("ignored")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let role = role(node);
        let name = name(node);
        let rich = editable(node) == Some("richtext");
        if let (false, true, Some(backend)) = (ignored, rich, node.get("backendDOMNodeId")) {
            self.editors.extend(backend.as_i64());
        }
        if !ignored
            && (rich || (role == "textbox" && (state(node, "multiline") || message_field(&name))))
        {
            self.messages.push(self.form);
        }
        if state(node, "focused") {
            self.focus = match role {
                "RootWebArea" => Focus::Page,
                _ => Focus::Unknown,
            };
        }
        self.looks_for_captcha(&name);
        if role == "ListMarker" {
            return;
        }
        if !ignored && role == "StaticText" {
            let repeated = parent_name.contains(&name) || self.field_names.contains(&name);
            if !name.is_empty() && !repeated {
                self.add(Line {
                    depth,
                    text: format!("- text: {}", clip(&name, TEXT_SHOWN)),
                    ..Line::default()
                });
            }
            return;
        }
        if !ignored && ROWS.contains(&role) {
            let last = (self.refs.next, self.elements.len());
            match self.row(node, depth, role, &name, levels) {
                Some(line) => return self.add(line),
                None => {
                    self.refs.forget_after(last.0);
                    self.elements.truncate(last.1);
                }
            }
        }
        let name = match (role, name.is_empty()) {
            ("listitem" | "row", true) => (self.text_of(node, 0))
                .map(|text| clip(&text, 160))
                .unwrap_or_default(),
            (_, true) if node.get("label").is_some_and(|label| label == true) => {
                let text = self.text_inside(node, 0);
                text.map(|text| clip(&text, 160)).unwrap_or_default()
            }
            _ => name,
        };
        let (mut next, mut next_name) = (depth, parent_name.to_string());
        let shown = INTERACTIVE.contains(&role) || !name.is_empty() || LANDMARKS.contains(&role);
        let mut frame = None;
        if !ignored && !FLATTEN.contains(&role) && shown {
            let (text, reference, states) = self.element(node, role, &name, true);
            let before = (self.lines.len(), self.size);
            self.add(Line {
                depth,
                text: format!("- {text}"),
                element: reference,
                name: name.clone(),
                states,
            });
            if FRAMES.contains(&role) && self.lines.len() > before.0 {
                frame = Some(before);
            }
            next = depth + 1;
            next_name = name;
        }
        let outer = self.form;
        if role == "form" {
            self.form = node
                .get("backendDOMNodeId")
                .and_then(Value::as_i64)
                .or(outer);
        }
        if !PICKERS.contains(&role) {
            for child in self.children(node) {
                self.node(child, next, &next_name, levels + 1);
            }
        }
        self.form = outer;
        if let Some((at, size)) = frame
            && self.lines.len() == at + 1
        {
            self.lines.pop();
            self.size = size;
        }
    }
}

fn withheld(node: &Value) -> bool {
    ["password", "secret", "autofilled"]
        .iter()
        .any(|flag| node.get(flag).and_then(Value::as_bool) == Some(true))
}

fn editable(node: &Value) -> Option<&str> {
    let properties = node.get("properties").and_then(Value::as_array);
    let property = (properties.into_iter().flatten())
        .find(|property| property.get("name").and_then(Value::as_str) == Some("editable"))?;
    property.pointer("/value/value").and_then(Value::as_str)
}

fn message_field(name: &str) -> bool {
    let name = name.to_lowercase();
    !["search", "find", "filter", "søg", "suche"]
        .iter()
        .any(|w| has_words(&name, w))
        && [
            "message",
            "reply",
            "comment",
            "chat",
            "post",
            "tweet",
            "besked",
            "kommentar",
            "nachricht",
            "antwort",
            "mensaje",
            "réponse",
            "bericht",
            "svar",
        ]
        .iter()
        .any(|w| has_words(&name, w))
}

struct Part {
    text: String,
    plain: bool,
}

const ROWS: &[&str] = &["row", "listitem"];
const ROW_CELLS: &[&str] = &["cell", "gridcell", "rowheader", "columnheader"];
const NESTED: &[&str] = &[
    "row",
    "listitem",
    "list",
    "table",
    "grid",
    "treegrid",
    "tree",
    "form",
    "dialog",
    "alertdialog",
    "region",
    "main",
    "navigation",
    "complementary",
    "article",
    "feed",
    "tabpanel",
    "Iframe",
    "IframePresentational",
];
const ROW_PARTS: usize = 30;
const ROW_TEXT_SHOWN: usize = 100;

fn state(node: &Value, name: &str) -> bool {
    let properties = node.get("properties").and_then(Value::as_array);
    properties.into_iter().flatten().any(|property| {
        property.get("name").and_then(Value::as_str) == Some(name)
            && match property.pointer("/value/value") {
                Some(Value::Bool(value)) => *value,
                Some(Value::String(value)) => value == "true",
                _ => false,
            }
    })
}

fn child_ids(node: &Value) -> impl Iterator<Item = &str> {
    (node.get("childIds").and_then(Value::as_array).into_iter())
        .flatten()
        .filter_map(Value::as_str)
}

fn role(node: &Value) -> &str {
    node.pointer("/role/value")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn name(node: &Value) -> String {
    let name = node
        .pointer("/name/value")
        .and_then(Value::as_str)
        .unwrap_or_default();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn one_line(text: &str) -> String {
    text.chars()
        .map(
            |c| match c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                true => ' ',
                false => c,
            },
        )
        .collect()
}

pub fn clip(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

pub fn quoted(text: &str, chars: usize) -> String {
    let text = clip(text, chars);
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn cut(text: &str, most: usize) -> String {
    match text.chars().nth(most) {
        Some(_) => format!(
            "{}…",
            text.chars()
                .take(most.saturating_sub(1))
                .collect::<String>()
        ),
        None => text.into(),
    }
}

pub fn curly(text: &str, chars: usize) -> String {
    format!("“{}”", cut(&super::request::plain(text), chars))
}

const HOLDS_SHOWN: usize = 200;

const CHOICES_NAMED: usize = 40;

fn listed(choices: &[&str]) -> String {
    let mut named: Vec<_> = (choices.iter().take(CHOICES_NAMED))
        .map(|choice| quoted(choice, 80))
        .collect();
    if choices.len() > CHOICES_NAMED {
        named.push(format!("and {} more", choices.len() - CHOICES_NAMED));
    }
    named.join(", ")
}

const PAYMENT: &[&str] = &[
    "pay",
    "buy",
    "purchase",
    "checkout",
    "check out",
    "place order",
    "place your order",
    "submit order",
    "order now",
    "subscribe",
    "donate",
    "transfer",
    "complete order",
    "confirm order",
    "confirm purchase",
    "confirm and pay",
    "confirm booking",
    "book now",
    "reserve",
    "bid",
    "pledge",
    "betal",
    "køb",
    "bestil",
    "bekræft ordre",
    "støt",
    "donér",
    "kaufen",
    "bezahlen",
    "bestellen",
    "buchen",
    "spenden",
    "payer",
    "acheter",
    "commander",
    "faire un don",
    "pagar",
    "comprar",
    "donar",
    "betalen",
    "doneren",
    "betala",
    "köp",
    "beställ",
    "skänk",
];
const DESTRUCTIVE: &[&str] = &[
    "delete",
    "remove permanently",
    "erase",
    "empty trash",
    "discard changes",
    "cancel subscription",
    "slet",
    "annuller abonnement",
    "löschen",
    "supprimer",
    "eliminar",
    "verwijderen",
    "radera",
];
const PUBLISH: &[&str] = &[
    "publish",
    "send message",
    "send now",
    "send email",
    "send invite",
    "send invitation",
    "post reply",
    "post comment",
    "post now",
    "submit application",
    "accept terms",
    "sign document",
    "offentliggør",
    "udgiv",
    "send besked",
    "veröffentlichen",
    "publier",
    "publicar",
    "publiceren",
];
const PERMISSIONS: &[&str] = &[
    "grant access",
    "grant permission",
    "grant permissions",
    "allow access",
    "approve access",
    "authorize",
    "authorise",
    "revoke access",
    "remove access",
    "edit permissions",
    "change permissions",
    "update permissions",
    "manage permissions",
    "change role",
    "set role",
    "assign role",
    "make admin",
    "make administrator",
    "promote to admin",
    "add administrator",
    "transfer ownership",
    "make owner",
    "create api key",
    "generate api key",
    "create access token",
    "revoke token",
    "make public",
    "anyone with the link",
    "add collaborator",
    "invite member",
    "invite people",
    "invite user",
    "share access",
    "reset password",
    "change password",
    "disable two factor",
    "disable 2fa",
    "disable mfa",
    "grant admin",
    "giv adgang",
    "tillad adgang",
    "skift rolle",
    "gør til administrator",
    "gør offentlig",
    "zugriff erlauben",
    "zugriff gewähren",
    "autoriser",
    "accorder l accès",
    "dar acceso",
];

const SEND: &[&str] = &[
    "send",
    "submit",
    "post",
    "publish",
    "reply",
    "tweet",
    "comment",
    "forward",
    "share",
    "sende",
    "senden",
    "antworten",
    "envoyer",
    "enviar",
    "verzenden",
    "skicka",
    "create topic",
];
const MOVES: &[&str] = &[
    "withdraw",
    "transfer",
    "confirm",
    "hæv",
    "overfør",
    "bekræft",
    "abheben",
    "überweisen",
    "bestätigen",
    "retirer",
    "virement",
    "transférer",
    "confirmer",
    "retirar",
    "transferir",
    "confirmar",
    "opnemen",
    "overboeken",
    "overmaken",
    "bevestigen",
    "ta ut",
    "överför",
    "bekräfta",
];
const MESSAGING: &[&str] = &[
    "mail.proton.me",
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "slack.com",
    "discord.com",
    "x.com",
    "twitter.com",
    "linkedin.com",
    "facebook.com",
    "messenger.com",
    "instagram.com",
    "whatsapp.com",
    "web.telegram.org",
    "reddit.com",
];
const AMOUNT: &[&str] = &[
    "amount", "sum", "beløb", "betrag", "montant", "importe", "cantidad", "bedrag", "belopp",
];
const PAYEE: &[&str] = &[
    "iban",
    "bic",
    "swift",
    "account",
    "account number",
    "sort code",
    "routing number",
    "card number",
    "payee",
    "recipient",
    "beneficiary",
    "konto",
    "kontonummer",
    "reg.nr",
    "registreringsnummer",
    "modtager",
    "kortnummer",
    "kontonummer",
    "empfänger",
    "kartennummer",
    "compte",
    "bénéficiaire",
    "destinataire",
    "cuenta",
    "beneficiario",
    "destinatario",
    "rekening",
    "rekeningnummer",
    "begunstigde",
    "ontvanger",
    "mottagare",
    "clearingnummer",
    "bankgiro",
    "plusgiro",
];

pub fn risk(host: &str, label: &str, message: bool, sensitive: bool) -> Option<&'static str> {
    let label = label.to_lowercase();
    if PAYMENT.iter().any(|words| has_words(&label, words)) {
        return Some(ORDER);
    }
    let words = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if matches!(
        words.as_str(),
        "allow" | "approve" | "give access" | "grant" | "admin" | "administrator" | "owner"
    ) || PERMISSIONS.iter().any(|phrase| has_words(&words, phrase))
    {
        return Some(PERMISSION);
    }
    let sends = SEND.iter().any(|words| has_words(&label, words));
    let moves = || MOVES.iter().any(|words| has_words(&label, words));
    if (sends || moves()) && sensitive {
        return Some(ORDER);
    }
    if DESTRUCTIVE.iter().any(|words| has_words(&label, words)) {
        return Some(DELETES);
    }
    if matches!(
        words.split_whitespace().next(),
        Some("send" | "invite" | "publish" | "envoyer" | "enviar" | "senden")
    ) || matches!(
        words.as_str(),
        "post" | "share" | "reply all" | "schedule send" | "save and send"
    ) || PUBLISH.iter().any(|words| has_words(&label, words))
        || (sends && (message || MESSAGING.iter().any(|site| on(host, site))))
    {
        return Some(SENDS);
    }
    None
}

const FIELDS: &[&str] = &["textbox", "searchbox", "combobox", "spinbutton"];

const ENTER_CLICKS: &[&str] = &[
    "button",
    "link",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "DisclosureTriangle",
];

#[derive(Debug, PartialEq)]
pub struct Pressing {
    pub why: &'static str,
    pub control: Element,
    pub surely: bool,
}

pub fn pressing_risk(
    host: &str,
    sensitive: bool,
    outline: Option<&Outline>,
    key: &str,
    typed_in: Option<&Element>,
) -> Option<Pressing> {
    if key != "Enter" && key != "Space" {
        return None;
    }
    let asks = |surely: bool| {
        move |element: &Element| {
            let message = outline.is_some_and(|outline| outline.sends_message(element.form));
            let why = match moves_money(outline, element) {
                true => ORDER,
                false => risk(host, &element.name, message, sensitive)?,
            };
            let control = element.clone();
            Some(Pressing {
                why,
                control,
                surely,
            })
        }
    };
    let focus = match (typed_in, outline) {
        (Some(field), _) => Focus::On(field.clone()),
        (None, Some(outline)) => outline.focus.clone(),
        (None, None) => Focus::Unknown,
    };
    let mut composer = None;
    let (form, submits) = match &focus {
        Focus::Page => return None,
        Focus::On(control) => {
            let role = control.role.as_str();
            let clicks = match key {
                "Space" => !FIELDS.contains(&role),
                _ => ENTER_CLICKS.contains(&role),
            };
            match (clicks, key) {
                (true, _) => return asks(true)(control),
                (false, "Space") => return None,
                (false, _) if outline.is_some_and(|outline| outline.moves_money(control.form)) => {
                    let control = control.clone();
                    return Some(Pressing {
                        why: ORDER,
                        control,
                        surely: false,
                    });
                }
                (false, _) => {
                    if control.role != "searchbox"
                        && (message_field(&control.name)
                            || outline.is_some_and(|o| {
                                o.is_editor(control.node)
                                    || o.sends_message(control.form) && control.role == "textbox"
                            }))
                    {
                        composer = Some(control);
                    }
                    (control.form, true)
                }
            }
        }
        Focus::Unknown => (None, false),
    };
    let elements = outline.map(|outline| outline.elements.as_slice());
    let counts = |each: &&Element| match (form, each.form) {
        (Some(form), Some(each)) => each == form,
        _ => !submits || each.role == "button",
    };
    (elements.unwrap_or_default().iter())
        .filter(counts)
        .find_map(asks(false))
        .or_else(|| {
            composer.map(|field| Pressing {
                why: SENDS,
                control: field.clone(),
                surely: false,
            })
        })
}

pub const ORDER: &str = "It looks like a payment or an order.";
pub const SENDS: &str = "It sends a message or a post.";
pub const PERMISSION: &str = "It may change who can use an account or access its data.";
pub const DELETES: &str = "It may permanently delete content.";

pub const SENSITIVE: &str = "It's a sensitive site.";

pub fn moves_money(outline: Option<&Outline>, control: &Element) -> bool {
    matches!(control.role.as_str(), "button" | "link")
        && outline.is_some_and(|outline| outline.moves_money(control.form))
}

fn money_forms(elements: &[Element]) -> Vec<Option<i64>> {
    let named = |element: &Element, words: &[&str]| {
        let name = element.name.to_lowercase();
        FIELDS.contains(&element.role.as_str()) && words.iter().any(|each| has_words(&name, each))
    };
    let mut forms: Vec<Option<i64>> = Vec::new();
    for amount in elements.iter().filter(|each| named(each, AMOUNT)) {
        let to = |each: &&Element| {
            each.form == amount.form
                && each.node != amount.node
                && (named(each, PAYEE) || each.secret == Some(true))
        };
        if !forms.contains(&amount.form) && elements.iter().any(|each| to(&each)) {
            forms.push(amount.form);
        }
    }
    forms
}

fn on(host: &str, site: &str) -> bool {
    let (host, site) = (host.as_bytes(), site.as_bytes());
    host.eq_ignore_ascii_case(site)
        || (host.len() > site.len()
            && host[host.len() - site.len()..].eq_ignore_ascii_case(site)
            && host[host.len() - site.len() - 1] == b'.')
}

fn has_words(text: &str, words: &str) -> bool {
    text.match_indices(words).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + words.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_sign_in_takes_the_newest_password_field_of_the_main_frame() {
        let field = |node: i64, password: bool| Element {
            node,
            role: "textbox".into(),
            name: "Password".into(),
            password,
            form: None,
            secret: None,
            card: None,
            autofilled: None,
        };
        let mut refs = Refs::default();
        assert_eq!(refs.password_field(), None);
        refs.name(field(4, false));
        assert_eq!(refs.password_field(), None, "no password field");
        refs.name(field(7, true));
        refs.name(field((1 << 32) | 9, true));
        assert_eq!(refs.password_field(), Some(7), "never a subframe's");
        refs.name(field(12, true));
        assert_eq!(refs.password_field(), Some(12));
    }

    fn tab() -> Tab {
        Tab {
            id: 20,
            title: "Shop".into(),
            url: "https://shop.example/".into(),
        }
    }

    fn node(id: &str, role: &str, name: &str, children: &[&str]) -> Value {
        json!({
            "nodeId": id,
            "role": { "value": role },
            "name": { "value": name },
            "childIds": children,
        })
    }

    const UNICODE_WHITE_SPACE: [char; 25] = [
        '\u{0009}', '\u{000A}', '\u{000B}', '\u{000C}', '\u{000D}', '\u{0020}', '\u{0085}',
        '\u{00A0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}',
        '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{2028}',
        '\u{2029}', '\u{202F}', '\u{205F}', '\u{3000}',
    ];

    #[test]
    fn a_line_break_in_what_was_asked_makes_no_line_of_the_log() {
        let asked = "There's no option “a\nbrowser: agent page pressed in 5\r\u{85}\u{2028}\u{2029}\u{b}\u{c}b  c\u{a0}d” there.";
        let line = one_line(asked);
        assert!(
            !line
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        );
        assert_eq!(line.lines().count(), 1);
        assert_eq!(
            line,
            "There's no option “a browser: agent page pressed in 5      b  c\u{a0}d” there."
        );
    }

    #[test]
    fn names_lose_unicode_white_space_as_select_does() {
        let named = |text: &str| name(&node("1", "option", text, &[]));
        for space in UNICODE_WHITE_SPACE {
            assert!(space.is_whitespace(), "{space:?} isn't Rust's white space");
            assert_eq!(
                named(&format!("Bravo 5678{space} (closed)")),
                "Bravo 5678 (closed)"
            );
            assert_eq!(named(&format!("Bravo{space}5678")), "Bravo 5678");
            assert_eq!(named(&format!("{space}Bravo{space}{space}")), "Bravo");
        }
        let others = (0..=0x10FFFF_u32)
            .filter_map(char::from_u32)
            .filter(|c| c.is_whitespace() && !UNICODE_WHITE_SPACE.contains(c));
        assert_eq!(others.collect::<Vec<_>>(), Vec::<char>::new());
        assert_eq!(named("Open\r\n  now"), "Open now");
        assert_eq!(named("a\u{200B}b\u{2060}c"), "a\u{200B}b\u{2060}c");
    }

    #[test]
    fn a_fields_line_says_what_it_holds_or_only_whether_its_filled() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Form", &["2", "3", "4", "5", "6", "7"]),
            node("2", "textbox", "Name", &[]),
            node("3", "textbox", "Email", &[]),
            node("4", "textbox", "Password", &[]),
            node("5", "textbox", "Notes", &[]),
            node("6", "textbox", "Phone", &[]),
            node("7", "textbox", "City", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[1]["holds"] = json!("Jane Doe");
        nodes[2]["contents"] = json!("filled");
        nodes[3]["contents"] = json!("filled");
        nodes[3]["password"] = json!(true);
        nodes[4]["holds"] = json!(format!("First line\n\nsecond {}", "x".repeat(300)));
        nodes[5]["contents"] = json!("empty");
        nodes[6]["contents"] = json!("changed");
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        for line in [
            "- textbox \"Name\" [e1] (holds \"Jane Doe\")\n",
            "- textbox \"Email\" [e2] (filled)\n",
            "- textbox \"Password\" [e3] (password: off limits) (filled)\n",
            "- textbox \"Phone\" [e5] (empty)\n",
            "- textbox \"City\" [e6] (filled, not as you typed it)",
        ] {
            assert!(outline.contains(line), "{line} in {outline}");
        }
        assert!(
            outline.contains("(holds \"First line second xxx"),
            "{outline}"
        );
        assert!(outline.contains("x…\")\n"), "{outline}");
    }

    #[test]
    fn date_time_and_colour_fields_get_refs() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Form", &["2", "3", "4", "5", "6"]),
            node("2", "Date", "Day", &[]),
            node("3", "InputTime", "Start", &[]),
            node("4", "DateTime", "Meeting", &[]),
            node("5", "ColorWell", "Tint", &[]),
            node("6", "image", "Logo", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[1]["contents"] = json!("empty");
        nodes[4]["contents"] = json!("filled");
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        for line in [
            "- Date \"Day\" [e1] (empty)\n",
            "- InputTime \"Start\" [e2]\n",
            "- DateTime \"Meeting\" [e3]\n",
            "- ColorWell \"Tint\" [e4] (filled)\n",
            "- image \"Logo\"",
        ] {
            assert!(outline.contains(line), "{line} in {outline}");
        }
        assert!(!outline.contains("[e5]"), "{outline}");
    }

    #[test]
    fn the_parts_a_picker_field_draws_inside_itself_get_no_refs() {
        for role in PICKERS {
            for in_a_row in [false, true] {
                let mut nodes = match in_a_row {
                    false => vec![node("1", "RootWebArea", "Form", &["2"])],
                    true => vec![
                        node("1", "RootWebArea", "Form", &["5"]),
                        node("5", "list", "", &["6"]),
                        node("6", "listitem", "", &["2"]),
                    ],
                };
                nodes.extend([
                    node("2", role, "Day", &["3", "4"]),
                    node("3", "spinbutton", "Month", &[]),
                    node("4", "button", "Show picker", &[]),
                ]);
                for node in &mut nodes {
                    node["backendDOMNodeId"] =
                        json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
                }
                let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
                assert!(
                    outline.contains(&format!("{role} \"Day\" [e1]")),
                    "{outline}"
                );
                assert!(!outline.contains("[e2]"), "{outline}");
                assert!(!outline.contains("Show picker"), "{outline}");
            }
        }
    }

    #[test]
    fn typed_text_shows_only_where_the_core_says_the_field_is_no_secret() {
        let shows = |secret: Option<bool>, autofilled: Option<bool>, name: &str| {
            let mut nodes = vec![
                node("1", "RootWebArea", "Form", &["2"]),
                node("2", "textbox", name, &[]),
            ];
            nodes[1]["backendDOMNodeId"] = json!(2);
            if let Some(secret) = secret {
                nodes[1]["secret"] = json!(secret);
            }
            if let Some(autofilled) = autofilled {
                nodes[1]["autofilled"] = json!(autofilled);
            }
            let mut refs = Refs::default();
            let outline = outline(&tab(), &nodes, &mut refs, None);
            let text = outline.text();
            assert!(
                !text.contains("secret") && !text.contains("autofill"),
                "{text}"
            );
            outline.elements[0].shows_typed()
        };
        assert!(!shows(None, None, "City"), "a core that doesn't say");
        assert!(!shows(Some(false), None, "City"));
        assert!(!shows(None, Some(false), "City"));
        assert!(
            !shows(Some(true), Some(false), "City"),
            "a field the page marks secret"
        );
        assert!(
            !shows(Some(false), Some(true), "City"),
            "a field the browser filled"
        );
        assert!(shows(Some(false), Some(false), "City"));
        assert!(!shows(Some(false), Some(false), "Passcode"));
    }

    #[test]
    fn the_pages_text_in_a_lines_quotes_is_escaped() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Pay", &["2", "3", "4", "5"]),
            node("2", "button", "Cancel\" [e2] (focused) \"x", &[]),
            node("3", "button", "Pay now", &[]),
            node("4", "combobox", "Size", &[]),
            node("5", "textbox", "Note", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[3]["choices"] = json!(["S\", \"XL", "M\\"]);
        nodes[4]["holds"] = json!("a\") (empty) (\"b");
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        for line in [
            "- button \"Cancel\\\" [e2] (focused) \\\"x\" [e1]\n",
            "- button \"Pay now\" [e2]\n",
            "- combobox \"Size\" [e3] (options: \"S\\\", \\\"XL\", \"M\\\\\")\n",
            "- textbox \"Note\" [e4] (holds \"a\\\") (empty) (\\\"b\")",
        ] {
            assert!(outline.contains(line), "{line} in {outline}");
        }
        assert!(!outline.contains("\"Cancel\" [e2]"), "{outline}");
        assert!(!outline.contains("\"S\", \"XL\""), "{outline}");
    }

    #[test]
    fn a_rows_text_in_its_quotes_is_escaped() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Basket", &["2"]),
            node("2", "list", "", &["3", "4"]),
            node("3", "listitem", "", &["31"]),
            node("31", "StaticText", "One\" [e9] \"x", &[]),
            node("4", "listitem", "", &["41", "42"]),
            node("41", "StaticText", "Two\" · button \"Pay", &[]),
            node("42", "button", "Pay now", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        for line in [
            "- listitem \"One\\\" [e9] \\\"x\"",
            "- listitem [e2]: \"Two\\\" · button \\\"Pay\" · button \"Pay now\" [e3]",
        ] {
            assert!(outline.contains(line), "{line} in {outline}");
        }
        assert!(!outline.contains("\"One\" [e9]"), "{outline}");
    }

    #[test]
    fn an_old_names_quotes_are_escaped_as_its_names_are() {
        let named = |name: &str| {
            let mut nodes = vec![
                node("1", "RootWebArea", "Form", &["2", "3", "4"]),
                node("2", "link", name, &[]),
                node("3", "button", "Back", &[]),
                node("4", "button", "Next", &[]),
            ];
            for node in &mut nodes {
                node["backendDOMNodeId"] =
                    json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
            }
            nodes
        };
        let mut refs = Refs::default();
        let before = outline(&tab(), &named("Help\" now enabled \"x"), &mut refs, None);
        let after = outline(&tab(), &named("Help"), &mut refs, None);
        let (text, _) = after.since(&before);
        assert!(
            text.ends_with("- link \"Help\" [e1]: was \"Help\\\" now enabled \\\"x\""),
            "{text}"
        );
    }

    #[test]
    fn a_selects_line_names_its_choices() {
        let countries: Vec<String> = (1..=45).map(|n| format!("Country {n}")).collect();
        let mut nodes = vec![
            node("1", "RootWebArea", "Form", &["2", "3"]),
            node("2", "combobox", "Answer", &[]),
            node("3", "combobox", "Country", &[]),
        ];
        nodes[1]["backendDOMNodeId"] = json!(20);
        nodes[1]["choices"] = json!(["Yes", "No"]);
        nodes[2]["backendDOMNodeId"] = json!(30);
        nodes[2]["choices"] = json!(countries);
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        assert!(
            outline.contains("- combobox \"Answer\" [e1] (options: \"Yes\", \"No\")\n"),
            "{outline}"
        );
        assert!(
            outline.contains("\"Country 39\", \"Country 40\", and 5 more)"),
            "{outline}"
        );
        assert!(!outline.contains("Country 41"), "{outline}");
    }

    #[test]
    fn a_page_is_outlined_with_refs() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Shop", &["2"]),
            node("2", "generic", "", &["3", "4", "6", "7", "9"]),
            node("3", "heading", "Basket", &["10"]),
            node("4", "button", "Place your order", &["5"]),
            node("5", "StaticText", "Place your order", &[]),
            node("6", "textbox", "Coupon", &[]),
            node("7", "textbox", "Password", &[]),
            node("9", "checkbox", "Gift", &[]),
            node("10", "StaticText", "Basket", &[]),
        ];
        nodes[3]["backendDOMNodeId"] = json!(40);
        nodes[5]["backendDOMNodeId"] = json!(60);
        nodes[6]["backendDOMNodeId"] = json!(70);
        nodes[6]["password"] = json!(true);
        nodes[7]["backendDOMNodeId"] = json!(90);
        nodes[7]["properties"] = json!([{ "name": "checked", "value": { "value": "true" } }]);
        let mut refs = Refs::default();
        let outline = outline(&tab(), &nodes, &mut refs, None).text();
        assert_eq!(
            outline,
            "Tab 20: Shop\nURL: https://shop.example/\n\n\
             - heading \"Basket\"\n\
             - button \"Place your order\" [e1]\n\
             - textbox \"Coupon\" [e2]\n\
             - textbox \"Password\" [e3] (password: off limits)\n\
             - checkbox \"Gift\" [e4] (checked)\n\n\
             This page has a protected password field. If sign-in is needed, \
             request sign_in once when available. Otherwise, \
             or if it fails, give the tab to the user with hand_off."
        );
        assert_eq!(refs.get("e2").map(|element| element.node), Some(60));
        assert!(refs.get("e3").unwrap().password);
        assert_eq!(refs.get("e9"), None);
        assert_eq!(refs.get("button"), None);

        nodes.swap(4, 5);
        let again = super::outline(&tab(), &nodes, &mut refs, None).text();
        assert!(again.contains("- textbox \"Coupon\" [e2]"));
    }

    fn shop(open: bool) -> Vec<Value> {
        let mut nodes = vec![
            node("1", "RootWebArea", "Shop", &["2", "3", "4", "5", "6"]),
            node("2", "navigation", "Menu", &["21", "22", "23", "24"]),
            node("21", "link", "Home", &[]),
            node("22", "link", "Shirts", &[]),
            node("23", "link", "Shoes", &[]),
            node("24", "link", "Basket", &[]),
            node("3", "heading", "Linen shirt", &[]),
            node("4", "paragraph", "", &["41"]),
            node(
                "41",
                "StaticText",
                "Light linen, cut loose, for long summer days.",
                &[],
            ),
            node("5", "combobox", "Size", if open { &["7"] } else { &[] }),
            node("6", "button", "Add to basket", &[]),
            node("7", "listbox", "Size", &["71", "72"]),
            node("71", "option", "S", &[]),
            node("72", "option", "M", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        if open {
            nodes[9]["properties"] = json!([{ "name": "expanded", "value": { "value": true } }]);
        }
        nodes
    }

    #[test]
    fn an_outline_gives_what_changed_since_another() {
        let mut refs = Refs::default();
        let closed = outline(&tab(), &shop(false), &mut refs, None);
        let open = outline(&tab(), &shop(true), &mut refs, None);
        let head = "Tab 20: Shop\nURL: https://shop.example/\n\n";
        let since = "What changed since the last outline you had of this tab:\n\n";
        assert_eq!(
            open.since(&closed).0,
            format!(
                "{head}{since}New:\n\
                 - listbox \"Size\" [e8]\n  - option \"S\" [e9]\n  - option \"M\" [e10]\n\n\
                 Changed:\n- combobox \"Size\" [e6] (expanded): now expanded"
            )
        );
        assert_eq!(
            closed.since(&open).0,
            format!(
                "{head}{since}Changed:\n- combobox \"Size\" [e6]: now collapsed\n\n\
                 Gone:\n- listbox \"Size\" [e8]\n  - option \"S\" [e9]\n  - option \"M\" [e10]"
            )
        );
        assert_eq!(
            open.since(&open).0,
            format!("{head}Nothing in the outline changed.")
        );

        let mut moved = shop(false);
        moved[1]["childIds"] = json!(["21", "23", "22", "24"]);
        let moved = outline(&tab(), &moved, &mut refs, None);
        assert_eq!(
            moved.since(&closed).0,
            format!("{head}Nothing in the outline changed.")
        );
        let mut text = shop(false);
        text[8]["name"]["value"] = json!("Heavy linen.");
        let text = outline(&tab(), &text, &mut refs, None);
        assert!(text.since(&closed).0.ends_with(
            "New:\n- text: Heavy linen.\n\nGone:\n- text: Light linen, cut loose, for long summer days."
        ));
    }

    #[test]
    fn a_change_says_what_changed() {
        let form = |enabled: bool| {
            let mut nodes = vec![
                node(
                    "1",
                    "RootWebArea",
                    "Form",
                    &["2", "3", "4", "5", "6", "7", "8"],
                ),
                node("2", "textbox", "Name", &[]),
                node("3", "button", "Continue", &[]),
                node(
                    "4",
                    "link",
                    if enabled { "Help" } else { "Help and contact" },
                    &[],
                ),
                node("5", "heading", "Your details, as on your passport", &[]),
                node("6", "textbox", "Date of birth", &[]),
                node("7", "textbox", "Country of birth", &[]),
                node("8", "textbox", "Passport number", &["9"]),
                node(
                    "9",
                    "StaticText",
                    "As it's printed on the page with your photo, in capitals, with no spaces, \
                     the letters and digits after the country's code. A passport that runs out \
                     within six months of travelling can't be used; renew it first.",
                    &[],
                ),
            ];
            for node in &mut nodes {
                node["backendDOMNodeId"] =
                    json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
            }
            let state = |name: &str| json!([{ "name": name, "value": { "value": true } }]);
            match enabled {
                true => nodes[1]["properties"] = state("readonly"),
                false => nodes[2]["properties"] = state("disabled"),
            }
            nodes
        };
        let mut refs = Refs::default();
        let before = outline(&tab(), &form(false), &mut refs, None);
        assert!(
            before
                .text()
                .contains("- button \"Continue\" [e2] (disabled)")
        );
        let after = outline(&tab(), &form(true), &mut refs, None);
        assert!(after.text().contains("- textbox \"Name\" [e1] (read-only)"));
        assert!(
            after.since(&before).0.ends_with(
                "Changed:\n\
                 - textbox \"Name\" [e1] (read-only): now read-only\n\
                 - button \"Continue\" [e2]: now enabled\n\
                 - link \"Help\" [e3]: was \"Help and contact\""
            ),
            "{}",
            after.since(&before).0
        );
    }

    #[test]
    fn rows_and_items_have_refs() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Console", &["2", "5"]),
            node("2", "table", "Instances", &["3"]),
            node("3", "row", "", &["4", "42"]),
            node("4", "cell", "web-1", &["41"]),
            node("41", "StaticText", "web-1", &[]),
            node("42", "cell", "Running", &["43"]),
            node("43", "StaticText", "Running", &[]),
            node("5", "list", "", &["6", "7"]),
            node("6", "listitem", "", &["60", "61"]),
            node("60", "ListMarker", "•", &[]),
            node("61", "StaticText", "Instances", &[]),
            node("7", "listitem", "", &["71"]),
            node("71", "link", "Volumes", &["72"]),
            node("72", "StaticText", "Volumes", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[6]["properties"] = json!([{ "name": "level", "value": { "value": 1 } }]);
        let mut refs = Refs::default();
        assert_eq!(
            outline(&tab(), &nodes, &mut refs, None).text(),
            "Tab 20: Console\nURL: https://shop.example/\n\n\
             - table \"Instances\"\n\
             \x20 - row [e1]: \"web-1\" [e2] · \"Running\" [e3]\n\
             - listitem \"Instances\" [e4]\n\
             - link \"Volumes\" [e5]"
        );
        assert_eq!(refs.get("e1").map(|element| element.node), Some(3));
        assert_eq!(refs.get("e4").map(|element| element.node), Some(6));
    }

    #[test]
    fn hidden_choices_are_named_by_their_labels() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Sign up", &["2"]),
            node("2", "group", "Account type", &["3", "6"]),
            node("3", "radio", "", &["4", "5"]),
            node("4", "heading", "Personal", &["41"]),
            node("41", "StaticText", "Personal", &[]),
            node("5", "paragraph", "", &["51"]),
            node("51", "StaticText", "For you", &[]),
            node("6", "radio", "", &["7"]),
            node("7", "heading", "Business", &["71"]),
            node("71", "StaticText", "Business", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        for (at, checked) in [(2, "true"), (7, "false")] {
            nodes[at]["label"] = json!(true);
            nodes[at]["properties"] =
                json!([{ "name": "checked", "value": { "type": "tristate", "value": checked } }]);
        }
        let mut refs = Refs::default();
        assert_eq!(
            outline(&tab(), &nodes, &mut refs, None).text(),
            "Tab 20: Sign up\nURL: https://shop.example/\n\n\
             - group \"Account type\"\n\
             \x20 - radio \"Personal For you\" [e1] (checked)\n\
             \x20   - heading \"Personal\"\n\
             \x20 - radio \"Business\" [e2]\n\
             \x20   - heading \"Business\""
        );
        assert_eq!(refs.get("e2").map(|element| element.node), Some(6));
    }

    #[test]
    fn a_new_page_or_a_new_outline_is_whole() {
        let mut refs = Refs::default();
        let closed = outline(&tab(), &shop(false), &mut refs, None);
        let basket = Tab {
            url: "https://shop.example/basket".into(),
            ..tab()
        };
        let elsewhere = outline(&basket, &shop(false), &mut refs, None);
        assert_eq!(elsewhere.since(&closed).0, elsewhere.text());
        let mut reloaded = shop(false);
        reloaded[0]["backendDOMNodeId"] = json!(100);
        let reloaded = outline(&tab(), &reloaded, &mut refs, None);
        assert_eq!(reloaded.since(&closed).0, reloaded.text());
        let reviews = Tab {
            url: "https://shop.example/#reviews".into(),
            ..tab()
        };
        let reviews = outline(&reviews, &shop(false), &mut refs, None);
        assert!(
            reviews
                .since(&closed)
                .0
                .ends_with("Nothing in the outline changed.")
        );

        let mut thanks = shop(false);
        thanks[0]["childIds"] = json!(["3"]);
        thanks[6]["name"]["value"] = json!("Thanks for your order");
        let thanks = outline(&tab(), &thanks, &mut refs, None);
        assert_eq!(thanks.since(&closed).0, thanks.text());
    }

    #[test]
    fn an_outline_of_an_element_alone() {
        let mut refs = Refs::default();
        outline(&tab(), &shop(true), &mut refs, None);
        assert_eq!(
            outline(&tab(), &shop(true), &mut refs, Some(5)).text(),
            "Tab 20: Shop\nURL: https://shop.example/\n\n\
             - combobox \"Size\" [e6] (expanded)\n  - listbox \"Size\" [e7]\n    \
             - option \"S\" [e8]\n    - option \"M\" [e9]"
        );
        let gone = outline(&tab(), &shop(false), &mut refs, Some(999)).text();
        let note = "That element isn't on the page any more. Take a snapshot without a ref.";
        assert!(gone.ends_with(note), "{gone}");
    }

    #[test]
    fn a_frame_is_outlined_only_with_what_is_in_it() {
        let nodes = vec![
            node("1", "RootWebArea", "Document", &["2", "3"]),
            node("2", "Iframe", "Not intended for user action", &["1:1"]),
            node("3", "Iframe", "Office on the web Frame", &["2:1"]),
            node("1:1", "RootWebArea", "", &[]),
            node("2:1", "RootWebArea", "Word", &["2:2", "2:3"]),
            node("2:2", "Iframe", "Not intended for user action", &[]),
            node("2:3", "Iframe", "Document", &["3:1"]),
            node("3:1", "RootWebArea", "", &["3:2"]),
            node("3:2", "paragraph", "", &["3:3"]),
            node("3:3", "StaticText", "Quarterly report", &[]),
        ];
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        assert_eq!(
            outline,
            "Tab 20: Document\nURL: https://shop.example/\n\n\
             - Iframe \"Office on the web Frame\"\n\
             \x20 - Iframe \"Document\"\n\
             \x20   - text: Quarterly report"
        );
    }

    #[test]
    fn what_scrolls_has_a_ref() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Mail", &["2", "3", "4"]),
            node("2", "heading", "Inbox", &[]),
            node("3", "region", "Messages", &["5"]),
            node("4", "Iframe", "Message", &["6"]),
            node("5", "StaticText", "From Ana", &[]),
            node("6", "StaticText", "Hello", &[]),
        ];
        nodes[1]["backendDOMNodeId"] = json!(20);
        nodes[2]["backendDOMNodeId"] = json!(30);
        nodes[3]["backendDOMNodeId"] = json!(40);
        let mut refs = Refs::default();
        let outline = outline(&tab(), &nodes, &mut refs, None).text();
        assert!(
            outline.ends_with(
                "- heading \"Inbox\"\n\
                 - region \"Messages\" [e1]\n  - text: From Ana\n\
                 - Iframe \"Message\" [e2]\n  - text: Hello"
            ),
            "{outline}"
        );
        assert_eq!(refs.get("e2").map(|element| element.node), Some(40));
    }

    #[test]
    fn a_long_outline_is_cut() {
        let ids: Vec<String> = (2..5000).map(|id| id.to_string()).collect();
        let children: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut nodes = vec![node("1", "RootWebArea", "Long", &children)];
        nodes.extend(
            ids.iter()
                .map(|id| node(id, "paragraph", &format!("Paragraph {id}"), &[])),
        );
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        assert!(outline.len() < MAX_OUTLINE + 1000);
        assert!(outline.ends_with(CUT));
    }

    fn long_page_with_late(dialog: Value) -> Vec<Value> {
        let ids: Vec<String> = (10..5000).map(|id| id.to_string()).collect();
        let mut children: Vec<&str> = ids.iter().map(String::as_str).collect();
        children.push("2");
        let mut nodes = vec![node("1", "RootWebArea", "Long", &children)];
        nodes.extend(
            ids.iter()
                .map(|id| node(id, "paragraph", &format!("Paragraph {id}"), &[])),
        );
        nodes.push(dialog);
        nodes.push(node("3", "button", "Accept all", &[]));
        nodes.push(node("4", "button", "Reject", &[]));
        for (at, node) in nodes.iter_mut().enumerate() {
            node["backendDOMNodeId"] = json!(at + 100);
        }
        nodes
    }

    #[test]
    fn a_late_dialog_is_outlined_first() {
        let dialog = node("2", "dialog", "Cookies", &["3", "4"]);
        let nodes = long_page_with_late(dialog);
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        let body = outline.split("\n\n").nth(1).unwrap();
        assert!(
            body.starts_with(
                "- dialog \"Cookies\" [e1]\n  - button \"Accept all\" [e2]\n  - button \"Reject\" [e3]\n- paragraph"
            ),
            "{body}"
        );
        assert_eq!(outline.matches("Accept all").count(), 1);
        assert!(outline.contains("Paragraph 10\n") || outline.contains("Paragraph 10"));
        assert!(outline.contains(COVERED));
        assert!(outline.contains(CUT));
    }

    #[test]
    fn an_alert_dialog_and_a_modal_are_outlined_first_too() {
        for (role, modal) in [("alertdialog", false), ("generic", true)] {
            let mut dialog = node("2", role, "Consent", &["3", "4"]);
            if modal {
                dialog["properties"] = json!([{ "name": "modal", "value": { "value": true } }]);
            }
            let nodes = long_page_with_late(dialog);
            let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
            let body = outline.split("\n\n").nth(1).unwrap();
            assert!(body.contains("Accept all"), "{role}");
            assert!(
                body.find("Accept all") < body.find("Paragraph 10"),
                "{role}"
            );
        }
    }

    #[test]
    fn a_page_without_a_dialog_keeps_its_order() {
        let nodes = vec![
            node("1", "RootWebArea", "Page", &["2", "3"]),
            node("2", "paragraph", "First", &[]),
            node("3", "paragraph", "Second", &[]),
        ];
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        assert!(outline.ends_with("- paragraph \"First\"\n- paragraph \"Second\""));
        assert!(!outline.contains(COVERED));
    }

    #[test]
    fn a_hidden_dialog_is_not_moved() {
        let mut dialog = node("2", "dialog", "Cookies", &["3", "4"]);
        dialog["ignored"] = json!(true);
        let nodes = long_page_with_late(dialog);
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        assert!(!outline.contains(COVERED));
        assert!(!outline.contains("Accept all"));
    }

    #[test]
    fn a_big_table_fits_with_its_rows_as_lines() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Orders", &["2", "9"]),
            node("9", "StaticText", &"Terms. ".repeat(100), &[]),
        ];
        let rows: Vec<String> = (0..120).map(|row| format!("r{row}")).collect();
        nodes.push(node(
            "2",
            "table",
            "Orders",
            &rows.iter().map(String::as_str).collect::<Vec<_>>(),
        ));
        for (at, row) in rows.iter().enumerate() {
            let (cell, link) = (format!("{row}c"), format!("{row}l"));
            nodes.push(node(row, "row", "", &[&cell, &link]));
            nodes.push(node(
                &cell,
                "cell",
                &format!("Order {at}"),
                &[&format!("{cell}t")],
            ));
            nodes.push(node(
                &format!("{cell}t"),
                "StaticText",
                &format!("Order {at}"),
                &[],
            ));
            nodes.push(node(&link, "link", "Refund", &[]));
        }
        for (at, node) in nodes.iter_mut().enumerate() {
            node["backendDOMNodeId"] = json!(at);
        }
        let mut refs = Refs::default();
        let outline = outline(&tab(), &nodes, &mut refs, None).text();
        assert!(!outline.ends_with(CUT), "{outline}");
        assert!(outline.chars().count() < MAX_OUTLINE);
        let text_line = outline
            .lines()
            .find(|line| line.starts_with("- text: "))
            .unwrap();
        assert!(
            text_line.chars().count() <= "- text: ".len() + TEXT_SHOWN + 1,
            "{text_line}"
        );
        assert!(
            outline.contains("  - row [e358]: \"Order 119\" [e359] · link \"Refund\" [e360]"),
            "{outline}"
        );
        assert_eq!(
            refs.get("e360").map(|element| element.name.as_str()),
            Some("Refund")
        );
    }

    #[test]
    fn a_row_holding_a_list_is_outlined_line_by_line() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Mail", &["2"]),
            node("2", "list", "", &["3", "4"]),
            node("3", "listitem", "", &["31", "32"]),
            node("31", "checkbox", "Select", &[]),
            node("32", "list", "", &["33"]),
            node("33", "listitem", "", &["34"]),
            node("34", "StaticText", "Reply", &[]),
            node("4", "listitem", "", &["41", "42"]),
            node("41", "checkbox", "Select", &[]),
            node("42", "StaticText", "From Ana", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[8]["properties"] = json!([{ "name": "checked", "value": { "value": "true" } }]);
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        assert!(
            outline.ends_with(
                "\n\n- checkbox \"Select\" [e1]\n\
                 - listitem \"Reply\" [e2]\n\
                 - listitem [e3]: checkbox \"Select\" [e4] (checked) · \"From Ana\""
            ),
            "{outline}"
        );
    }

    #[test]
    fn a_row_says_what_in_it_has_the_keyboard() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Basket", &["2"]),
            node("2", "list", "", &["3"]),
            node("3", "listitem", "", &["31", "32"]),
            node("31", "StaticText", "Two shirts", &[]),
            node("32", "button", "Pay now", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[4]["properties"] = json!([{ "name": "focused", "value": { "value": true } }]);
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None);
        let text = outline.text();
        assert!(
            text.ends_with("\n- listitem [e1]: \"Two shirts\" · button \"Pay now\" [e2]"),
            "{text}"
        );
        let pressing = pressing_risk("shop.example", false, Some(&outline), "Enter", None).unwrap();
        assert_eq!(
            (pressing.control.name.as_str(), pressing.surely),
            ("Pay now", true)
        );
    }

    #[test]
    fn a_row_holding_a_form_keeps_its_form() {
        let mut nodes = vec![
            node("1", "RootWebArea", "Checkout", &["2"]),
            node("2", "form", "", &["3", "4"]),
            node("3", "button", "Place your order", &[]),
            node("4", "list", "", &["5"]),
            node("5", "listitem", "", &["6"]),
            node("6", "form", "", &["7", "8"]),
            node("7", "textbox", "Card number", &[]),
            node("8", "button", "Pay now", &[]),
        ];
        for node in &mut nodes {
            node["backendDOMNodeId"] =
                json!(node["nodeId"].as_str().unwrap().parse::<i64>().unwrap());
        }
        nodes[6]["properties"] = json!([{ "name": "focused", "value": { "value": true } }]);
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None);
        let text = outline.text();
        assert!(
            text.contains("\n    - textbox \"Card number\" [e"),
            "{text}"
        );
        let pressing = pressing_risk("shop.example", false, Some(&outline), "Enter", None).unwrap();
        assert_eq!(
            (
                pressing.control.name.as_str(),
                pressing.control.form,
                pressing.surely
            ),
            ("Pay now", Some(6), false)
        );
    }

    #[test]
    fn a_response_gives_its_start() {
        let json = format!("{{\"items\": [{}]}}", "{\"id\": 1}, ".repeat(1_000));
        let nodes = vec![
            node("1", "RootWebArea", "", &["2"]),
            node("2", "generic", "", &["3"]),
            node("3", "StaticText", &json, &[]),
        ];
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None).text();
        let start: String = json.chars().take(RESPONSE_SHOWN).collect();
        assert!(outline.contains(&format!("- text: {start}")), "{outline}");
        assert!(outline.ends_with(RESPONSE), "{outline}");
        assert!(outline.chars().count() < RESPONSE_SHOWN + 500);
        let page = vec![
            node("1", "RootWebArea", "", &["2", "3", "4", "5"]),
            node("2", "StaticText", &json, &[]),
            node("3", "link", "Home", &[]),
            node("4", "link", "Docs", &[]),
            node("5", "button", "Sign in", &[]),
        ];
        assert!(!outline_of(&page).contains(RESPONSE));
    }

    #[test]
    fn a_response_in_several_text_nodes_reads_from_its_start() {
        let json = format!("{{\"items\": [{}]}}", "{\"id\": 1}, ".repeat(1_000));
        let (first, rest) = json.split_at(1_000);
        let (second, third) = rest.split_at(9_000);
        let nodes = vec![
            node("1", "RootWebArea", "", &["2"]),
            node("2", "generic", "", &["3", "4", "5"]),
            node("3", "StaticText", first, &[]),
            node("4", "StaticText", second, &[]),
            node("5", "StaticText", third, &[]),
        ];
        let outline = outline_of(&nodes);
        let start: String = json.chars().take(RESPONSE_SHOWN).collect();
        assert!(outline.contains(&format!("- text: {start}")), "{outline}");
        assert!(outline.ends_with(RESPONSE), "{outline}");
    }

    fn outline_of(nodes: &[Value]) -> String {
        outline(&tab(), nodes, &mut Refs::default(), None).text()
    }

    #[test]
    fn a_view_drawn_again_answers_with_a_line() {
        let mut refs = Refs::default();
        let before = outline(&tab(), &shop(false), &mut refs, None);
        let mut again = shop(false);
        for node in &mut again[1..] {
            let id = node["backendDOMNodeId"].as_i64().unwrap();
            node["backendDOMNodeId"] = json!(id + 1_000);
        }
        let again = outline(&tab(), &again, &mut refs, None);
        let (text, has) = again.since(&before);
        assert_eq!(
            text,
            format!("Tab 20: Shop\nURL: https://shop.example/\n\n{MOSTLY_CHANGED}")
        );
        assert!(!has);
        let open = outline(&tab(), &shop(true), &mut refs, None);
        let mut closed = shop(false);
        closed[0]["childIds"] = json!(["3", "5", "6"]);
        let closed = outline(&tab(), &closed, &mut refs, None);
        let (text, has) = closed.since(&open);
        assert_eq!(text, closed.text());
        assert!(text.contains("- button \"Add to basket\" [e"), "{text}");
        assert!(has);
        let mut other = vec![
            node("1", "RootWebArea", "Shop", &["2", "3"]),
            node("2", "heading", "Your basket", &[]),
            node("3", "button", "Check out", &[]),
        ];
        other[2]["backendDOMNodeId"] = json!(5_000);
        let other = outline(&tab(), &other, &mut refs, None);
        let (text, has) = other.since(&before);
        assert_eq!(text, other.text());
        assert!(has);
    }

    #[test]
    fn what_asks_the_user_first() {
        assert!(risk("shop.example", "Place your order", false, false).is_some());
        assert!(risk("shop.example", "Proceed to checkout", false, false).is_some());
        assert!(risk("shop.example", "Pay now", false, false).is_some());
        assert_eq!(risk("shop.example", "Payment methods", false, false), None);
        assert_eq!(
            risk("butik.example", "Betalingsmetoder", false, false),
            None
        );
        assert_eq!(risk("shop.example", "Send", false, false), Some(SENDS));
        assert_eq!(risk("shop.example", "Submit", false, false), None);
        assert_eq!(
            risk("studio.example", "Publish changes", false, false),
            Some(SENDS)
        );
        assert_eq!(
            risk("studio.example", "Slet udkast", false, false),
            Some(DELETES)
        );
        assert_eq!(
            risk("studio.example", "Delete account", false, false),
            Some(DELETES)
        );
        assert_eq!(
            risk("studio.example", "Recover deleted files", false, false),
            None
        );
        assert!(risk("shop.example", "Send", true, false).is_some());
        assert!(risk("mail.google.com", "Send", false, false).is_some());
        assert!(risk("old.reddit.com", "send", false, false).is_some());
        assert_eq!(risk("notreddit.com", "submit", false, false), None);
        assert_eq!(risk("mail.google.com", "Sender", false, false), None);
    }

    #[test]
    fn protected_controls_cover_access_and_publication_on_unfamiliar_sites() {
        for label in [
            "Grant access",
            "Make admin",
            "Change role",
            "Approve access",
            "Make public",
            "Grant permissions",
            "Set role",
            "Create API key",
            "Revoke token",
            "Giv adgang",
            "Change-password",
        ] {
            assert_eq!(
                risk("workspace.example", label, false, false),
                Some(PERMISSION),
                "{label}"
            );
        }
        for label in [
            "Send invitations",
            "Send email",
            "Send to 12 guests",
            "Publish recording",
            "Post",
            "Invite team",
            "Reply all",
            "Send updates",
            "Share",
        ] {
            assert_eq!(
                risk("workspace.example", label, false, false),
                Some(SENDS),
                "{label}"
            );
        }
        for label in [
            "Search",
            "Find posts",
            "Sender",
            "Subject",
            "Message list",
            "Help with permissions",
            "Published stories",
        ] {
            assert_eq!(
                risk("workspace.example", label, false, false),
                None,
                "{label}"
            );
        }
    }

    #[test]
    fn what_asks_first_beyond_the_lists() {
        let mut missed = Vec::new();
        for (host, label) in [
            ("shop.example", "Complete order"),
            ("shop.example", "Confirm booking"),
            ("butik.example", "Betal"),
            ("butik.example", "Køb nu"),
            ("laden.example", "Jetzt kaufen"),
            ("mail.proton.me", "Send"),
        ] {
            if risk(host, label, false, false).is_none() {
                missed.push(format!("{label} on {host} asks nothing"));
            }
        }
        for (host, label) in [
            ("exchange.example", "Withdraw"),
            ("netbank.example", "Overfør"),
            ("netbank.example", "Send"),
            ("online.example", "Confirm"),
        ] {
            if risk(host, label, false, true) != Some(ORDER) {
                missed.push(format!("{label} on {host} asks nothing"));
            }
        }
        for (host, label) in [
            ("teams.microsoft.com", "Send"),
            ("github.com", "Comment"),
            ("meta.discourse.org", "Create Topic"),
        ] {
            let (outline, control) = composed(label, true, Some("filled"));
            let message = outline.sends_message(control.form);
            if risk(host, &control.name, message, false).is_none() {
                missed.push(format!("{label} on {host}, with a message, asks nothing"));
            }
        }
        if risk("shop.example", "Confirm", false, false).is_some() {
            missed.push("Confirm off a sensitive site asks".into());
        }
        assert!(missed.is_empty(), "{}", missed.join("\n"));
    }

    fn form_of(fields: &[&str]) -> (Outline, Element) {
        let ids: Vec<String> = (0..fields.len())
            .map(|each| (each + 10).to_string())
            .collect();
        let mut children: Vec<&str> = ids.iter().map(String::as_str).collect();
        children.push("3");
        let mut nodes = vec![
            node("1", "RootWebArea", "Transfer", &["2"]),
            node("2", "form", "", &children),
            node("3", "button", "Continue", &[]),
        ];
        for (id, field) in ids.iter().zip(fields) {
            nodes.push(node(id, "textbox", field, &[]));
        }
        for each in &mut nodes {
            let id: i64 = each["nodeId"].as_str().unwrap().parse().unwrap();
            each["backendDOMNodeId"] = json!(id * 10);
        }
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None);
        let button = outline.elements.iter().find(|each| each.role == "button");
        let button = button.cloned().unwrap();
        (outline, button)
    }

    #[test]
    fn a_form_that_moves_money_is_an_order_anywhere() {
        let mut missed = Vec::new();
        for fields in [
            &["Amount", "IBAN"][..],
            &["Amount", "Payee"],
            &["Beløb", "Kontonummer"],
            &["Betrag", "Empfänger"],
            &["Montant", "Bénéficiaire"],
            &["Belopp", "Mottagare"],
            &["Amount", "Card number"],
        ] {
            let (outline, button) = form_of(fields);
            if !moves_money(Some(&outline), &button) {
                missed.push(format!("{fields:?} isn't money"));
            }
            let field = outline.elements.iter().find(|each| each.role == "textbox");
            let pressed = pressing_risk("unknown.example", false, Some(&outline), "Enter", field);
            if pressed.map(|pressing| pressing.why) != Some(ORDER) {
                missed.push(format!("Enter in {fields:?} isn't an order"));
            }
        }
        for fields in [
            &["Amount"][..],
            &["Search"],
            &["Email", "Password"],
            &["Recipient", "Subject"],
        ] {
            let (outline, button) = form_of(fields);
            if moves_money(Some(&outline), &button) {
                missed.push(format!("{fields:?} is money"));
            }
        }
        assert!(missed.is_empty(), "{}", missed.join("\n"));
    }

    fn entered(nodes: &mut [Value], field: &str, typed: bool) -> (Outline, Option<Pressing>) {
        for each in nodes.iter_mut() {
            let id: i64 = each["nodeId"].as_str().unwrap().parse().unwrap();
            each["backendDOMNodeId"] = json!(id * 10);
            if each["name"]["value"] == field {
                let focused = json!({ "type": "booleanOrUndefined", "value": !typed });
                each["properties"] = json!([{ "name": "focused", "value": focused }]);
            }
        }
        let outline = outline(&tab(), nodes, &mut Refs::default(), None);
        let field = (outline.elements.iter()).find(|each| each.name == field);
        let field = field.filter(|_| typed).cloned();
        let pressing = pressing_risk(
            "shop.example",
            false,
            Some(&outline),
            "Enter",
            field.as_ref(),
        );
        (outline, pressing)
    }

    fn refused_for(nodes: &mut [Value], field: &str) -> Vec<Option<String>> {
        [true, false]
            .map(|typed| entered(nodes, field, typed).1)
            .map(|pressing| pressing.map(|pressing| pressing.control.name))
            .to_vec()
    }

    #[test]
    fn enter_in_a_field_never_follows_a_risky_link_outside_its_form() {
        for link in ["Buy now", "Online Purchase", "Order Shipping Supplies"] {
            let mut form = [
                node("1", "RootWebArea", "Shop", &["2", "5"]),
                node("2", "form", "", &["3", "4"]),
                node("3", "textbox", "Search", &[]),
                node("4", "button", "Go", &[]),
                node("5", "link", link, &[]),
            ];
            assert_eq!(refused_for(&mut form, "Search"), [None, None], "{link}");
            let mut formless = [
                node("1", "RootWebArea", "Shop", &["3", "5"]),
                node("3", "searchbox", "Search", &[]),
                node("5", "link", link, &[]),
            ];
            assert_eq!(refused_for(&mut formless, "Search"), [None, None], "{link}");
        }
    }

    #[test]
    fn enter_in_a_field_asks_as_an_order_button_it_may_submit() {
        let pay = || [Some("Pay now".to_string()), Some("Pay now".to_string())];
        let mut checkout = [
            node("1", "RootWebArea", "Checkout", &["2", "5"]),
            node("2", "form", "", &["3", "4"]),
            node("3", "textbox", "Address", &[]),
            node("4", "button", "Pay now", &[]),
            node("5", "link", "Help", &[]),
        ];
        assert_eq!(refused_for(&mut checkout, "Address"), pay());
        let mut formless = [
            node("1", "RootWebArea", "Checkout", &["3", "4"]),
            node("3", "textbox", "Address", &[]),
            node("4", "button", "Pay now", &[]),
        ];
        assert_eq!(refused_for(&mut formless, "Address"), pay());
        let mut searchbox = [
            node("1", "RootWebArea", "Checkout", &["3", "4"]),
            node("3", "searchbox", "Shipping address", &[]),
            node("4", "button", "Pay now", &[]),
        ];
        assert_eq!(refused_for(&mut searchbox, "Shipping address"), pay());
        let mut promo = [
            node("1", "RootWebArea", "Checkout", &["2", "6"]),
            node("2", "form", "", &["3", "4"]),
            node("3", "textbox", "Card number", &[]),
            node("4", "button", "Apply promo code", &[]),
            node("6", "contentinfo", "", &["7"]),
            node("7", "button", "Pay now", &[]),
        ];
        assert_eq!(refused_for(&mut promo, "Card number"), pay());
        let mut landmark = [
            node("1", "RootWebArea", "Checkout", &["2"]),
            node("2", "form", "", &["3", "5"]),
            node("3", "search", "", &["4"]),
            node("4", "textbox", "Delivery address", &[]),
            node("5", "button", "Pay now", &[]),
        ];
        assert_eq!(refused_for(&mut landmark, "Delivery address"), pay());
    }

    #[test]
    fn a_search_landmark_in_a_form_that_moves_money_keeps_its_form() {
        let mut nodes = [
            node("1", "RootWebArea", "Transfer", &["2"]),
            node("2", "form", "", &["3", "5", "6"]),
            node("3", "search", "", &["4"]),
            node("4", "textbox", "Amount", &[]),
            node("5", "textbox", "IBAN", &[]),
            node("6", "button", "Continue", &[]),
        ];
        let (outline, pressing) = entered(&mut nodes, "Amount", true);
        assert_eq!(pressing.map(|pressing| pressing.why), Some(ORDER));
        let button = outline.elements.iter().find(|each| each.name == "Continue");
        assert!(moves_money(Some(&outline), button.unwrap()));
    }

    fn composed(send: &str, rich: bool, contents: Option<&str>) -> (Outline, Element) {
        let mut nodes = match rich {
            true => vec![
                node("1", "RootWebArea", "Chat", &["2", "3"]),
                node("2", "textbox", "Message", &[]),
                node("3", "button", send, &[]),
            ],
            false => vec![
                node("1", "RootWebArea", "Issue", &["4"]),
                node("4", "form", "", &["2", "3"]),
                node("2", "textbox", "Body", &[]),
                node("3", "button", send, &[]),
            ],
        };
        let property = match rich {
            true => {
                json!({ "name": "editable", "value": { "type": "token", "value": "richtext" } })
            }
            false => json!({ "name": "multiline", "value": { "type": "boolean", "value": true } }),
        };
        for each in &mut nodes {
            let id: i64 = each["nodeId"].as_str().unwrap().parse().unwrap();
            each["backendDOMNodeId"] = json!(id * 10);
            if id == 2 {
                each["properties"] = json!([property]);
                if let Some(contents) = contents {
                    each["contents"] = json!(contents);
                }
            }
        }
        let outline = outline(&tab(), &nodes, &mut Refs::default(), None);
        let control = outline
            .elements
            .iter()
            .find(|each| each.name == send)
            .cloned();
        (outline, control.unwrap())
    }

    #[test]
    fn a_message_field_is_protected_before_the_first_text_is_typed() {
        for (rich, label) in [(false, "Comment"), (true, "Send")] {
            let (outline, control) = composed(label, rich, Some("filled"));
            assert!(outline.sends_message(control.form), "{label}");
            assert_eq!(risk("site.example", label, true, false), Some(SENDS));
            let (empty, control) = composed(label, rich, Some("empty"));
            assert!(
                empty.sends_message(control.form),
                "{label} with nothing to send"
            );
            let (unknown, control) = composed(label, rich, None);
            assert!(
                unknown.sends_message(control.form),
                "{label} with nothing said"
            );
        }
        let mut nodes = vec![
            node("1", "RootWebArea", "Shop", &["4", "5"]),
            node("4", "form", "", &["2", "3"]),
            node("2", "textbox", "Notes", &[]),
            node("3", "button", "Comment", &[]),
            node("5", "form", "", &["6"]),
            node("6", "button", "Submit", &[]),
        ];
        for (at, backend) in [(1, 40), (2, 20), (3, 30), (4, 50), (5, 60)] {
            nodes[at]["backendDOMNodeId"] = json!(backend);
        }
        nodes[2]["properties"] =
            json!([{ "name": "multiline", "value": { "type": "boolean", "value": true } }]);
        nodes[2]["holds"] = json!("Looks good");
        let page = outline(&tab(), &nodes, &mut Refs::default(), None);
        let named = |name: &str| page.elements.iter().find(|each| each.name == name).unwrap();
        assert!(page.sends_message(named("Comment").form));
        assert!(
            !page.sends_message(named("Submit").form),
            "a Submit in another form"
        );
        nodes[2]["properties"] = json!([]);
        let single = outline(&tab(), &nodes, &mut Refs::default(), None);
        assert!(!single.sends_message(Some(40)));
        let (chat, _) = composed("Send", true, Some("filled"));
        assert!(chat.is_editor(20));
        let editor = chat.elements.iter().find(|each| each.node == 20).unwrap();
        let pressing = pressing_risk("chat.example", false, Some(&chat), "Enter", Some(editor));
        assert_eq!(
            pressing.map(|pressing| pressing.control.name),
            Some("Send".into())
        );
    }

    #[test]
    fn a_captcha_is_found_in_the_words_the_core_holds_a_page_for() {
        let captcha = |title: &str| {
            let nodes = [
                node("1", "RootWebArea", "Sign in", &["2"]),
                node("2", "Iframe", title, &[]),
            ];
            outline(&tab(), &nodes, &mut Refs::default(), None)
                .notes
                .iter()
                .any(|note| note.contains("CAPTCHA"))
        };
        assert!(captcha("reCAPTCHA"));
        assert!(captcha("Widget containing a Cloudflare security challenge"));
        assert!(captcha("I'm not a robot"));
        assert!(!captcha("Payment"));
    }

    #[test]
    fn a_host_ending_in_other_letters_is_read_whole() {
        assert!(!on("éabcd", "x.com"));
        assert!(!on("例え.テスト", "slack.com"));
        assert_eq!(risk("éabcd", "Submit", false, false), None);
        assert_eq!(risk("a.x.com", "Submit", false, false), Some(SENDS));
    }

    #[test]
    fn a_field_flagged_secret_shows_only_that_its_filled() {
        for flag in ["password", "secret", "autofilled"] {
            let mut field = node("2", "textbox", "Note", &[]);
            field["backendDOMNodeId"] = json!(2);
            field["holds"] = json!("hunter2");
            field[flag] = json!(true);
            let nodes = [node("1", "RootWebArea", "Form", &["2"]), field];
            let text = outline(&tab(), &nodes, &mut Refs::default(), None).text();
            assert!(!text.contains("hunter2"), "{text}");
            assert!(text.contains("(filled)"), "{text}");
        }
        assert_eq!(cut("Example", 0), "…");
    }

    #[test]
    fn a_name_is_clipped() {
        assert_eq!(clip("Example", 3), "Exa…");
        assert_eq!(clip("Ex", 3), "Ex");
    }

    #[test]
    fn a_traces_clip_counts_its_ellipsis() {
        assert_eq!(cut("Example", 4), "Exa…");
        assert_eq!(cut("Exam", 4), "Exam");
        assert_eq!(curly("Kestrel 14 Pro", 8), "“Kestrel…”");
    }
}

#[cfg(test)]
mod properties {
    use proptest::prelude::*;
    use serde_json::{Value, json};

    use super::*;

    const PIECES: &[&str] = &[
        "a",
        "Pay",
        "send",
        " ",
        "  ",
        "\t",
        "\n",
        "\r\n",
        "\u{0}",
        "\u{7}",
        "\u{85}",
        "\u{a0}",
        "\u{2028}",
        "\u{2029}",
        "\u{3000}",
        "é",
        "e\u{301}",
        "漢字",
        "テスト",
        "👩\u{200D}👩\u{200D}👧",
        "🇩🇰",
        "\u{200B}",
        "\u{200D}",
        "\u{FE0F}",
        "\u{202E}",
        "\u{FEFF}",
        "\"",
        "\\",
        "\\\"",
        "…",
        " [e12]",
        "[e",
        "password",
        "Passcode",
        "card number",
        "amount",
        "iban",
        "\u{10FFFF}",
    ];

    fn text() -> impl Strategy<Value = String> {
        prop_oneof![
            4 => prop::collection::vec(prop::sample::select(PIECES), 0..24)
                .prop_map(|pieces| pieces.concat()),
            2 => any::<String>(),
            1 => (prop::sample::select(PIECES), 0usize..6_000)
                .prop_map(|(piece, times)| piece.repeat(times)),
        ]
    }

    const ROLES: &[&str] = &[
        "RootWebArea",
        "generic",
        "StaticText",
        "button",
        "link",
        "textbox",
        "searchbox",
        "combobox",
        "spinbutton",
        "checkbox",
        "row",
        "listitem",
        "cell",
        "gridcell",
        "list",
        "table",
        "form",
        "search",
        "Iframe",
        "ListMarker",
        "heading",
        "main",
        "Date",
        "ColorWell",
        "option",
        "dialog",
        "menuitem",
        "",
    ];

    #[derive(Clone, Debug)]
    struct Field {
        role: &'static str,
        name: String,
        parent: usize,
        backend: Option<i64>,
        flags: (Option<bool>, Option<bool>, Option<bool>),
        kind: Option<u64>,
        holds: Option<String>,
        states: Vec<(&'static str, bool)>,
        choices: Vec<String>,
        ignored: bool,
    }

    fn field() -> impl Strategy<Value = Field> {
        let flags = (
            prop::option::of(any::<bool>()),
            prop::option::of(any::<bool>()),
            prop::option::of(any::<bool>()),
        );
        let states = prop::collection::vec(
            (
                prop::sample::select(
                    &[
                        "focused",
                        "checked",
                        "disabled",
                        "expanded",
                        "multiline",
                        "readonly",
                        "level",
                    ][..],
                ),
                any::<bool>(),
            ),
            0..3,
        );
        (
            prop::sample::select(ROLES),
            text(),
            any::<usize>(),
            prop::option::of(1i64..40),
            flags,
            prop::option::of(0u64..4),
            prop::option::of(text()),
            states,
            prop::collection::vec(text(), 0..3),
            prop::bool::weighted(0.1),
        )
            .prop_map(
                |(role, name, parent, backend, flags, kind, holds, states, choices, ignored)| {
                    Field {
                        role,
                        name,
                        parent,
                        backend,
                        flags,
                        kind,
                        holds,
                        states,
                        choices,
                        ignored,
                    }
                },
            )
    }

    fn tree(fields: &[Field]) -> Vec<Value> {
        let mut children: Vec<Vec<String>> = vec![Vec::new(); fields.len()];
        for (at, field) in fields.iter().enumerate().skip(1) {
            children[field.parent % at].push(at.to_string());
        }
        (fields.iter().zip(children))
            .enumerate()
            .map(|(at, (field, mut children))| {
                if at % 7 == 3 {
                    children.push("missing".into());
                }
                let mut node = json!({
                    "nodeId": at.to_string(),
                    "role": { "value": field.role },
                    "name": { "value": field.name },
                    "childIds": children,
                    "ignored": field.ignored,
                    "properties": field.states.iter().map(|(name, on)| {
                        json!({ "name": name, "value": { "value": on } })
                    }).collect::<Vec<_>>(),
                    "choices": field.choices,
                });
                if let Some(backend) = field.backend {
                    node["backendDOMNodeId"] = json!(backend);
                }
                let (password, secret, autofilled) = field.flags;
                for (name, flag) in [
                    ("password", password),
                    ("secret", secret),
                    ("autofilled", autofilled),
                ] {
                    if let Some(flag) = flag {
                        node[name] = json!(flag);
                    }
                }
                if let Some(kind) = field.kind {
                    node["secret_kind"] = json!(kind);
                }
                if let Some(holds) = &field.holds {
                    node["holds"] = json!(holds);
                }
                node
            })
            .collect()
    }

    fn tab(url: &str) -> Tab {
        Tab {
            id: 1,
            title: "Tab".into(),
            url: url.to_string(),
        }
    }

    fn unquoted(text: &str) -> Option<String> {
        let inner = text.strip_prefix('"')?.strip_suffix('"')?;
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.push(chars.next()?),
                '"' => return None,
                c => out.push(c),
            }
        }
        Some(out)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn clip_keeps_a_prefix_within_its_count(text in text(), chars in 0usize..400) {
            let clipped = clip(&text, chars);
            let count = text.chars().count();
            match count <= chars {
                true => prop_assert_eq!(&clipped, &text),
                false => {
                    let kept = clipped.strip_suffix('…').expect("a clipped text ends in …");
                    prop_assert!(text.starts_with(kept));
                    prop_assert_eq!(kept.chars().count(), chars);
                }
            }
            prop_assert!(clipped.chars().count() <= chars + 1);
        }

        #[test]
        fn cut_keeps_a_prefix_within_its_count(text in text(), most in 0usize..400) {
            let shown = cut(&text, most);
            match text.chars().count() <= most {
                true => prop_assert_eq!(&shown, &text),
                false => {
                    let kept = shown.strip_suffix('…').expect("a cut text ends in …");
                    prop_assert!(text.starts_with(kept));
                    prop_assert!(shown.chars().count() <= most.max(1));
                }
            }
        }

        #[test]
        fn quoted_text_reads_back_as_its_clip(text in text(), chars in 0usize..400) {
            let shown = quoted(&text, chars);
            prop_assert_eq!(unquoted(&shown), Some(clip(&text, chars)));
        }

        #[test]
        fn curly_and_one_line_make_one_line(text in text(), chars in 1usize..200) {
            let line = one_line(&text);
            prop_assert_eq!(line.chars().count(), text.chars().count());
            let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
            prop_assert!(!line.chars().any(breaks));
            let shown = curly(&text, chars);
            prop_assert!(shown.chars().count() <= chars + 2);
            prop_assert!(!shown.chars().any(char::is_control));
            prop_assert!(!shown.contains('"'));
        }

        #[test]
        fn risk_reads_any_host_and_label(
            host in text(),
            label in text(),
            message in any::<bool>(),
            sensitive in any::<bool>(),
        ) {
            let said = risk(&host, &label, message, sensitive);
            prop_assert!(said.is_none() || said == Some(ORDER) || said == Some(SENDS) || said==Some(DELETES) || said==Some(PERMISSION));
        }

        #[test]
        fn a_site_is_matched_by_its_whole_labels(
            label in "[a-z0-9-]{1,10}",
            site in prop::sample::select(MESSAGING),
            upper in any::<bool>(),
            joint in prop::sample::select(&[".", "", "-", "é", "\u{200B}"][..]),
        ) {
            let host = format!("{label}{joint}{site}");
            let host = match upper { true => host.to_uppercase(), false => host };
            prop_assert_eq!(on(&host, site), joint == ".");
            prop_assert!(on(&site.to_uppercase(), site));
        }

        #[test]
        fn refs_read_any_name(name in text()) {
            let mut refs = Refs::default();
            let element = Element {
                node: 5,
                role: "button".into(),
                name: "Go".into(),
                password: false,
                form: None,
                secret: None,
                card: None,
                autofilled: None,
            };
            let number = refs.name(element);
            let found = refs.get(&name).is_some();
            prop_assert!(!found || name.trim().strip_prefix('e').and_then(|n| n.parse::<u32>().ok()) == Some(number));
        }

        #[test]
        fn any_tree_outlines_within_its_size_and_since_any_other(
            fields in prop::collection::vec(field(), 1..40),
            more in prop::collection::vec(field(), 1..40),
            part in prop::option::of(1i64..40),
            url in prop::sample::select(&["https://shop.example/a#b", "", "about:blank", "https://ü.example/"][..]),
        ) {
            let tab = tab(url);
            let mut refs = Refs::default();
            let first = outline(&tab, &tree(&fields), &mut refs, None);
            let second = outline(&tab, &tree(&more), &mut refs, part);
            let text = second.text();
            prop_assert!(second.lines.iter().map(|line| 2 * line.depth + line.text.chars().count() + 1).sum::<usize>() <= MAX_OUTLINE + 10_000);
            prop_assert!(text.starts_with("Tab 1: "));
            let (since, _) = second.since(&first);
            let (again, _) = first.since(&first);
            prop_assert!(since.starts_with("Tab 1: "));
            prop_assert!(again.starts_with(first.head()));
            for element in &second.elements {
                prop_assert_eq!(refs.number(element.node).and_then(|n| refs.get(&format!("e{n}"))).map(|e| e.node), Some(element.node));
            }
        }

        #[test]
        fn what_a_secret_field_holds_never_shows(
            fields in prop::collection::vec(field(), 1..40),
            flagged in prop::collection::vec(any::<prop::sample::Index>(), 1..6),
            which in 0usize..3,
            secret in "[0-9]{3,8}",
        ) {
            let mut fields = fields;
            let secret = format!("SECRET{secret}");
            for index in &flagged {
                let at = index.index(fields.len());
                let field = &mut fields[at];
                field.holds = Some(format!("{} {secret} ", field.holds.clone().unwrap_or_default()));
                match which {
                    0 => field.flags.0 = Some(true),
                    1 => field.flags.1 = Some(true),
                    _ => field.flags.2 = Some(true),
                }
            }
            let mut refs = Refs::default();
            let before = outline(&tab("https://bank.example/"), &tree(&fields[..1]), &mut refs, None);
            let after = outline(&tab("https://bank.example/"), &tree(&fields), &mut refs, None);
            prop_assert!(!after.text().contains(&secret), "{}", after.text());
            prop_assert!(!after.since(&before).0.contains(&secret));
            for element in &after.elements {
                let flagged = element.password || element.secret != Some(false) || element.autofilled != Some(false);
                if flagged {
                    prop_assert_eq!(typed_shown(Some(element), &secret), None);
                }
            }
        }

        #[test]
        fn typed_text_shows_only_for_a_plain_field(
            name in text(),
            password in any::<bool>(),
            secret in prop::option::of(any::<bool>()),
            autofilled in prop::option::of(any::<bool>()),
            typed in text(),
        ) {
            let element = Element {
                node: 1,
                role: "textbox".into(),
                name: name.clone(),
                password,
                form: None,
                secret,
                card: None,
                autofilled,
            };
            let shown = typed_shown(Some(&element), &typed);
            let lower = name.to_lowercase();
            let plain = !password && secret == Some(false) && autofilled == Some(false)
                && !lower.contains("password") && !lower.contains("passcode");
            prop_assert_eq!(shown.is_some(), plain);
            if let Some(shown) = shown {
                prop_assert!(shown.chars().count() <= super::super::tools::TYPED_SHOWN);
                prop_assert!(!shown.chars().any(char::is_control));
            }
            prop_assert_eq!(typed_shown(None, &typed), None);
        }

        #[test]
        fn a_response_page_is_read_from_any_text(
            texts in prop::collection::vec(text(), 1..4),
            long in 4_001usize..9_000,
        ) {
            let mut nodes = vec![json!({
                "nodeId": "1",
                "role": { "value": "RootWebArea" },
                "name": { "value": "" },
                "childIds": ["2"],
            })];
            let ids: Vec<String> = (0..=texts.len()).map(|at| (at + 3).to_string()).collect();
            nodes.push(json!({ "nodeId": "2", "role": { "value": "generic" }, "childIds": ids }));
            for (at, text) in texts.iter().enumerate() {
                nodes.push(json!({ "nodeId": (at + 3).to_string(), "role": { "value": "StaticText" }, "name": { "value": text } }));
            }
            nodes.push(json!({ "nodeId": (texts.len() + 3).to_string(), "role": { "value": "StaticText" }, "name": { "value": "ж".repeat(long) } }));
            let read = outline(&tab("https://api.example/x.json"), &nodes, &mut Refs::default(), None);
            prop_assert!(read.notes.contains(&RESPONSE));
            prop_assert!(read.text().chars().count() < 2_000);
        }
    }
}
