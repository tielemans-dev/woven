use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use adblock::Engine as Rules;
use adblock::lists::{FilterFormat, FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use std::time::Instant;
use woven_core_ffi::log;

mod responses;
mod scriptlets;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Setup {
    pub folder: PathBuf,
    pub lists: Vec<PathBuf>,
    pub filters: String,
}

pub struct Engine {
    rules: Rules,
    popups: Rules,
    responses: responses::Responses,
    stand_ins: std::collections::HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
    Redirect(String),
    Rewrite(String),
    AtResponse(Vec<String>),
}

const TRUSTED: u8 = 1;

fn trusted_keys(folder: &Path) -> HashSet<String> {
    let Ok(text) = fs::read_to_string(folder.join("assets").join("assets.json")) else {
        return HashSet::new();
    };
    let Ok(serde_json::Value::Object(assets)) = serde_json::from_str(&text) else {
        return HashSet::new();
    };
    assets
        .into_iter()
        .filter(|(key, entry)| {
            key.starts_with("ublock-") && entry["content"].as_str() == Some("filters")
        })
        .map(|(key, _)| key)
        .collect()
}

fn is_trusted_list(folder: &Path, list: &Path, trusted: &HashSet<String>) -> bool {
    if list.starts_with(folder.join("assets").join("ublock")) {
        return true;
    }
    list.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".txt"))
        .is_some_and(|key| trusted.contains(key))
}

fn options(folder: &Path, list: &Path, text: &str, trusted: &HashSet<String>) -> ParseOptions {
    let (mut hosts, mut all) = (0, 0);
    for line in text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with(['!', '#']))
    {
        all += 1;
        if line.starts_with("127.0.0.1 ") || line.starts_with("0.0.0.0 ") {
            hosts += 1;
        }
    }
    let own = is_trusted_list(folder, list, trusted);
    ParseOptions {
        format: match hosts * 2 > all {
            true => FilterFormat::Hosts,
            false => FilterFormat::Standard,
        },
        permissions: PermissionMask::from_bits(if own { TRUSTED } else { 0 }),
        ..Default::default()
    }
}

fn is_hostname(pattern: &str) -> bool {
    let edge = |byte: &u8| byte.is_ascii_alphanumeric();
    let mut labels = pattern.split('.').map(str::as_bytes).rev();
    let Some(last) = labels.next() else {
        return false;
    };
    last.len() >= 2
        && edge(&last[0])
        && edge(&last[last.len() - 1])
        && last
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        && labels.all(|label| {
            label.first().is_some_and(edge)
                && label
                    .iter()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

fn hostnames_anchored(text: String) -> String {
    let anchored = |line: &str| {
        let (exception, pattern) = match line.strip_prefix("@@") {
            Some(pattern) => ("@@", pattern),
            None => ("", line),
        };
        is_hostname(pattern).then(|| format!("{exception}||{}^", pattern.to_ascii_lowercase()))
    };
    if !text.lines().any(|line| anchored(line).is_some()) {
        return text;
    }
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for line in text.lines() {
        match anchored(line) {
            Some(line) => out.push_str(&line),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

const IF_TOKENS: &[(&str, &str)] = &[
    ("ext_ublock", "ublock"),
    ("ext_ubol", "ubol"),
    ("ext_devbuild", "devbuild"),
    ("env_brave", "brave"),
    ("env_chromium", "chromium"),
    ("env_edge", "edge"),
    ("env_firefox", "firefox"),
    ("env_legacy", "legacy"),
    ("env_mobile", "mobile"),
    ("env_mv3", "mv3"),
    ("env_safari", "safari"),
    ("cap_html_filtering", "html_filtering"),
    ("cap_ipaddress", "ipaddress"),
    ("false", "false"),
    ("ext_abp", "false"),
    ("adguard", "adguard"),
    ("adguard_app_android", "false"),
    ("adguard_app_cli", "false"),
    ("adguard_app_ios", "false"),
    ("adguard_app_mac", "false"),
    ("adguard_app_windows", "false"),
    ("adguard_ext_android_cb", "false"),
    ("adguard_ext_chromium", "chromium"),
    ("adguard_ext_chromium_mv3", "mv3"),
    ("adguard_ext_edge", "edge"),
    ("adguard_ext_firefox", "firefox"),
    ("adguard_ext_opera", "chromium"),
    ("adguard_ext_safari", "false"),
];

const IF_HOLDS: &[&str] = &["ublock", "webext", "ipaddress", "chromium"];

fn if_token(token: &str) -> Option<bool> {
    let (not, token) = match token.strip_prefix('!') {
        Some(token) => (true, token),
        None => (false, token),
    };
    let state = match IF_TOKENS.iter().find(|(name, _)| *name == token) {
        Some((_, state)) => *state,
        None if token.starts_with("cap_") => "false",
        None => return None,
    };
    Some(state == "false" && not || IF_HOLDS.contains(&state) != not)
}

fn if_holds(expression: &str) -> Option<bool> {
    let expression = expression
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(expression);
    let tokens: Vec<&str> = expression.split_whitespace().collect();
    let first = tokens.first()?;
    if first.starts_with(['|', '&']) {
        return None;
    }
    let mut result = if_token(first);
    for pair in tokens[1..].chunks(2) {
        let [operator, operand] = pair else {
            return None;
        };
        let state = if_token(operand)?;
        result = match *operator {
            "||" if result == Some(true) => result,
            "||" => Some(state),
            "&&" if result == Some(true) => Some(state),
            "&&" => result,
            _ => return None,
        };
    }
    result
}

fn if_directive(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("!#")?;
    ["if", "else", "endif"].into_iter().find_map(|word| {
        let after = rest.strip_prefix(word)?;
        let ends = !after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        ends.then_some((word, after))
    })
}

fn if_evaluated(text: String) -> String {
    if !text.contains("!#if") {
        return text;
    }
    let mut open: Vec<(bool, bool)> = Vec::new();
    let mut discard = false;
    let goes = |open: &[(bool, bool)]| open.iter().any(|&(known, goes)| known && goes);
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        match if_directive(line) {
            None if !discard => {
                out.push_str(line);
                out.push('\n');
            }
            None => {}
            Some(("if", condition)) => {
                let holds = if_holds(condition.trim());
                open.push((holds.is_some(), holds == Some(false)));
                discard = goes(&open);
            }
            Some(("else", _)) => {
                if let Some((_, branch_goes)) = open.last_mut() {
                    *branch_goes = !*branch_goes;
                    discard = goes(&open);
                }
            }
            Some(_) => {
                open.pop();
                discard = goes(&open);
            }
        }
    }
    out
}

const TYPES: &[&str] = &[
    "doc",
    "document",
    "frame",
    "subdocument",
    "script",
    "image",
    "xhr",
    "xmlhttprequest",
    "css",
    "stylesheet",
    "media",
    "font",
    "object",
    "ping",
    "websocket",
    "other",
];

fn popup_filter(line: &str) -> Option<(&str, Vec<&str>)> {
    let cosmetic = ["##", "#@#", "#?#", "#$#", "#@?#", "#@$#"]
        .iter()
        .any(|at| line.contains(at));
    let at = line
        .rfind('$')
        .filter(|_| !line.starts_with('!') && !cosmetic)?;
    let options: Vec<&str> = line[at + 1..].split(',').collect();
    options.contains(&"popup").then(|| (&line[..at], options))
}

fn popups_apart(text: String) -> (String, String) {
    if !text.lines().any(|line| popup_filter(line).is_some()) {
        return (text, String::new());
    }
    let (mut rest, mut popups) = (String::with_capacity(text.len()), String::new());
    for line in text.lines() {
        let Some((pattern, options)) = popup_filter(line) else {
            rest.push_str(line);
            rest.push('\n');
            continue;
        };
        let is_type = |option: &&str| TYPES.contains(&option.trim_start_matches('~'));
        let (types, others): (Vec<&str>, Vec<&str>) = options
            .iter()
            .copied()
            .filter(|option| *option != "popup")
            .partition(is_type);
        let pattern = match pattern.trim_start_matches("@@") {
            "" => format!("{pattern}*"),
            _ => pattern.to_string(),
        };
        popups.push_str(&pattern);
        if !others.is_empty() {
            popups.push('$');
            popups.push_str(&others.join(","));
        }
        popups.push('\n');
        if types.iter().any(|option| !option.starts_with('~')) {
            let kept: Vec<&str> = options
                .into_iter()
                .filter(|option| *option != "popup")
                .collect();
            rest.push_str(&format!("{pattern}${}\n", kept.join(",")));
        }
    }
    (rest, popups)
}

pub fn compile(setup: &Setup) -> Engine {
    let (mut set, mut popups) = (FilterSet::new(false), FilterSet::new(false));
    let mut response_lines = String::new();
    let mut add = |text: String, options: ParseOptions| {
        let (text, popup_text) = match options.format {
            FilterFormat::Standard => {
                let (text, lines) = responses::apart(text);
                response_lines.push_str(&lines);
                popups_apart(text)
            }
            FilterFormat::Hosts => (text, String::new()),
        };
        set.add_filter_list(hostnames_anchored(text), options.clone());
        if !popup_text.is_empty() {
            popups.add_filter_list(hostnames_anchored(popup_text), options);
        }
    };
    let trusted = trusted_keys(&setup.folder);
    for list in &setup.lists {
        match fs::read_to_string(list) {
            Ok(text) => {
                let text = if_evaluated(text);
                let options = options(&setup.folder, list, &text, &trusted);
                add(text, options);
            }
            Err(error) => log!("browser: ad block list {}: {error}", list.display()),
        }
    }
    add(if_evaluated(setup.filters.clone()), ParseOptions::default());
    let mut rules = Rules::new_with_filter_set(set);
    rules.use_resources(resources(&setup.folder));
    Engine {
        rules,
        popups: Rules::new_with_filter_set(popups),
        responses: responses_of(&response_lines),
        stand_ins: responses::stand_in_urls(&stand_ins(&setup.folder)),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    pub line: usize,
    pub text: String,
    pub why: String,
}

pub fn unsupported(filters: &str) -> Vec<Unsupported> {
    let comment = |line: &str| {
        line.starts_with('!')
            || line.starts_with("[Adblock")
            || (line.starts_with('#') && line[1..].starts_with(char::is_whitespace))
    };
    (filters.lines().enumerate())
        .map(|(at, line)| (at + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty() && !comment(line))
        .filter_map(|(at, line)| {
            Some(Unsupported {
                line: at,
                text: line.to_owned(),
                why: unsupported_why(line)?,
            })
        })
        .collect()
}

fn unsupported_why(line: &str) -> Option<String> {
    let (rest, response) = responses::apart(format!("{line}\n"));
    if !response.is_empty() {
        let (read, not_honoured) = responses::Responses::of(&response);
        return match not_honoured.into_iter().next() {
            Some((_, why)) => Some(why),
            None if read.is_empty() => Some("its response-time option has no value".into()),
            None => None,
        };
    }
    let (rest, popups) = popups_apart(rest);
    let (rest, popups) = (hostnames_anchored(rest), hostnames_anchored(popups));
    (rest.lines().chain(popups.lines()))
        .filter(|each| !each.trim().is_empty())
        .find_map(|each| adblock::lists::parse_filter(each, false, ParseOptions::default()).err())
        .map(|error| error.to_string())
}

fn responses_of(lines: &str) -> responses::Responses {
    let (responses, not_honoured) = responses::Responses::of(lines);
    if !not_honoured.is_empty() {
        log!(
            "browser: ad block: {} response-time filters not honoured",
            not_honoured.len()
        );
    }
    responses
}

fn resources(folder: &Path) -> Vec<Resource> {
    let mut resources = stand_ins(folder);
    resources.extend(scriptlets::scriptlets(folder));
    resources
}

pub fn stand_ins(folder: &Path) -> Vec<Resource> {
    let table = fs::read_to_string(folder.join("js").join("redirect-resources.js"));
    let files = folder.join("web_accessible_resources");
    (table.as_deref().map(redirect_table).unwrap_or_default())
        .into_iter()
        .filter_map(|(name, aliases)| {
            let content = fs::read(files.join(&name)).ok()?;
            Some(Resource {
                kind: ResourceType::Mime(MimeType::from_extension(&name)),
                name,
                aliases,
                content: BASE64_STANDARD.encode(content),
                dependencies: Vec::new(),
                permission: PermissionMask::default(),
            })
        })
        .collect()
}

fn redirect_table(source: &str) -> Vec<(String, Vec<String>)> {
    let quoted = |text: &str| -> Vec<String> {
        text.split('\'')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    };
    let mut table = Vec::new();
    for entry in source.split("\n    [ ").skip(1) {
        let Some(name) = quoted(entry).into_iter().next() else {
            continue;
        };
        let body = &entry[..entry.find("} ]").unwrap_or(entry.len())];
        let aliases = match body.find("alias:") {
            Some(at) => {
                let rest = body[at + "alias:".len()..].trim_start();
                let end = match rest.starts_with('[') {
                    true => rest.find(']').map_or(rest.len(), |end| end + 1),
                    false => rest.find(',').unwrap_or(rest.len()),
                };
                quoted(&rest[..end])
            }
            None => Vec::new(),
        };
        table.push((name, aliases));
    }
    table
}

pub fn check(engine: &Engine, url: &str, source: &str, kind: &str) -> Verdict {
    if kind == "popup" {
        let Ok(request) = Request::new(url, source, "other", "GET") else {
            return Verdict::Allow;
        };
        return match engine.popups.check_network_request(&request).should_block() {
            true => Verdict::Block,
            false => Verdict::Allow,
        };
    }
    let Ok(request) = Request::new(url, source, kind, "GET") else {
        return Verdict::Allow;
    };
    let result = engine.rules.check_network_request(&request);
    if result.should_block() {
        return match result.redirect {
            Some(redirect) => Verdict::Redirect(redirect),
            None => Verdict::Block,
        };
    }
    if let Some(url) = result.rewritten_url {
        return Verdict::Rewrite(url);
    }
    if engine.responses.is_empty() {
        return Verdict::Allow;
    }
    let excepted = || {
        (engine.rules)
            .check_network_request_subset(&request, true, false)
            .exception
            .is_some()
    };
    match engine
        .responses
        .at_request(&asked(&request, url, source, kind), excepted)
    {
        None => Verdict::Allow,
        Some(responses::AtRequest::Ask(names)) => Verdict::AtResponse(names),
        Some(responses::AtRequest::Block(stand_in)) => {
            match stand_in.and_then(|name| engine.stand_ins.get(&name)) {
                Some(data) => Verdict::Redirect(data.clone()),
                None => Verdict::Block,
            }
        }
    }
}

fn asked<'a>(request: &Request, url: &'a str, source: &str, kind: &'a str) -> responses::Asked<'a> {
    let host = responses::host_of(url);
    responses::Asked {
        address: responses::address_of(url, &host),
        url,
        kind,
        host,
        source_host: responses::host_of(source),
        third_party: request.is_third_party,
    }
}

pub fn at_response(
    engine: &Engine,
    url: &str,
    source: &str,
    kind: &str,
    method: &str,
    headers: &str,
) -> bool {
    let Ok(request) = Request::new(url, source, kind, method) else {
        return false;
    };
    let excepted = || {
        (engine.rules)
            .check_network_request_subset(&request, true, false)
            .exception
            .is_some()
    };
    (engine.responses).at_response(
        &asked(&request, url, source, kind),
        method,
        headers,
        excepted,
    )
}

pub fn page(engine: &Engine, url: &str) -> String {
    let resources = engine.rules.url_cosmetic_resources(url);
    let sorted = |set: std::collections::HashSet<String>| {
        let mut all: Vec<String> = set.into_iter().collect();
        all.sort();
        all
    };
    let mut hide = sorted(resources.hide_selectors);
    let procedural = Procedural::of(&sorted(resources.procedural_actions));
    hide.extend(procedural.hide);
    serde_json::json!({
        "hide": hide,
        "styles": procedural.styles,
        "exceptions": sorted(resources.exceptions),
        "script": wrapped(&resources.injected_script),
        "isolated": procedural.script,
        "generic": !resources.generichide,
    })
    .to_string()
}

const PROCEDURAL: &str = concat!(
    include_str!("procedural.js"),
    "\n",
    include_str!("procedural_run.js")
);

#[derive(Default)]
struct Procedural {
    hide: Vec<String>,
    styles: Vec<(String, String)>,
    script: String,
}

impl Procedural {
    fn of(filters: &[String]) -> Self {
        let mut procedural = Self::default();
        let mut scripted = Vec::new();
        let names = std::hash::BuildHasher::hash_one(
            &std::collections::hash_map::RandomState::new(),
            filters,
        );
        let name = |n: usize| format!("{}{n}", letters(names));
        let mut styled = serde_json::Map::new();
        for filter in filters {
            let Ok(filter) = serde_json::from_str::<serde_json::Value>(filter) else {
                continue;
            };
            let style = (filter["action"]["type"] == "style")
                .then(|| filter["action"]["arg"].as_str())
                .flatten();
            let plain = match filter["selector"].as_array().map(Vec::as_slice) {
                Some([only]) if only["type"] == "css-selector" => only["arg"].as_str(),
                _ => None,
            };
            if let (Some(style), Some(plain)) = (style, plain) {
                procedural
                    .styles
                    .push((plain.to_string(), style.to_string()));
                continue;
            }
            if let Some(style) = style.filter(|style| !styled.contains_key(*style)) {
                let attribute = name(styled.len() + 1);
                procedural
                    .styles
                    .push((format!("[{attribute}]"), style.to_string()));
                styled.insert(style.to_string(), attribute.into());
            }
            scripted.push(filter);
        }
        if !scripted.is_empty() {
            let hidden = name(0);
            procedural.hide.push(format!("[{hidden}]"));
            procedural.script = format!(
                "(() => {{\n'use strict';\n{PROCEDURAL}\nrun({}, {}, {});\n}})();\n",
                serde_json::Value::from(scripted),
                serde_json::Value::from(hidden),
                serde_json::Value::from(styled),
            );
        }
        procedural
    }
}

fn letters(mut seed: u64) -> String {
    let mut out = String::from("x");
    for _ in 0..8 {
        out.push(char::from(b'a' + (seed % 26) as u8));
        seed /= 26;
    }
    out
}

fn wrapped(script: &str) -> String {
    match script.trim().is_empty() {
        true => String::new(),
        false => format!(
            "(function() {{\n'use strict';\nconst scriptletGlobals = {{}};\n{script}\n}})();\n"
        ),
    }
}

pub fn hide(engine: &Engine, classes: &[String], ids: &[String], exceptions: &[String]) -> String {
    let exceptions = exceptions.iter().cloned().collect();
    let mut selectors = engine
        .rules
        .hidden_class_id_selectors(classes, ids, &exceptions);
    selectors.sort();
    serde_json::Value::from(selectors).to_string()
}

const COMPILED: u32 = 7;

fn kind(setup: &Setup, compiled: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    setup.hash(&mut hasher);
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    env!("ADBLOCK_VERSION").hash(&mut hasher);
    compiled.hash(&mut hasher);
    hasher.finish()
}

fn cache_name(setup: &Setup) -> String {
    let mut hasher = DefaultHasher::new();
    for list in &setup.lists {
        let meta = fs::metadata(list).ok();
        meta.as_ref().map(|meta| meta.len()).hash(&mut hasher);
        (meta.and_then(|meta| meta.modified().ok()))
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .hash(&mut hasher);
    }
    format!(
        "engine-{:016x}-{:016x}.dat",
        kind(setup, COMPILED),
        hasher.finish()
    )
}

pub fn is_engine_cache_file(name: &str) -> bool {
    let name = name.strip_suffix(".part").unwrap_or(name);
    let Some((kind, contents)) = name
        .strip_prefix("engine-")
        .and_then(|name| name.strip_suffix(".dat"))
        .and_then(|key| key.split_once('-'))
    else {
        return false;
    };
    [kind, contents]
        .iter()
        .all(|part| part.len() == 16 && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

enum Cached {
    Current(Engine),
    Last(Engine),
    None,
}

fn read_file(file: &Path, setup: &Setup) -> Option<Engine> {
    let mut engine = read(&fs::read(file).ok()?)?;
    engine.rules.use_resources(resources(&setup.folder));
    engine.stand_ins = responses::stand_in_urls(&stand_ins(&setup.folder));
    Some(engine)
}

fn cached(setup: &Setup, cache: Option<&Path>) -> Cached {
    let Some(cache) = cache else {
        return Cached::None;
    };
    let start = Instant::now();
    let name = cache_name(setup);
    if let Some(engine) = read_file(&cache.join(&name), setup) {
        log!(
            "browser: ad block engine loaded in {} ms",
            start.elapsed().as_millis()
        );
        return Cached::Current(engine);
    }
    let same = format!("engine-{:016x}-", kind(setup, COMPILED));
    let last = (fs::read_dir(cache).into_iter().flatten().flatten()).find_map(|entry| {
        let file = entry.file_name();
        let file = file.to_string_lossy();
        (file.starts_with(&same) && file.ends_with(".dat"))
            .then(|| read_file(&entry.path(), setup))
            .flatten()
    });
    match last {
        Some(engine) => {
            log!(
                "browser: ad block engine loaded in {} ms, the last for these lists",
                start.elapsed().as_millis()
            );
            Cached::Last(engine)
        }
        None => Cached::None,
    }
}

fn compile_and_keep(setup: &Setup, cache: Option<&Path>) -> Engine {
    let start = Instant::now();
    let engine = compile(setup);
    log!(
        "browser: ad block engine compiled in {} ms",
        start.elapsed().as_millis()
    );
    let Some(cache) = cache else {
        return engine;
    };
    let name = cache_name(setup);
    let part = cache.join(format!("{name}.part"));
    let (rules, popups) = (engine.rules.serialize(), engine.popups.serialize());
    let lines = engine.responses.lines().as_bytes();
    let mut bytes = Vec::with_capacity(16 + rules.len() + popups.len() + lines.len());
    bytes.extend_from_slice(&(rules.len() as u64).to_le_bytes());
    bytes.extend(rules);
    bytes.extend_from_slice(&(popups.len() as u64).to_le_bytes());
    bytes.extend(popups);
    bytes.extend_from_slice(lines);
    let kept = fs::create_dir_all(cache).is_ok()
        && fs::write(&part, bytes).is_ok()
        && fs::rename(&part, cache.join(&name)).is_ok();
    if kept {
        for entry in fs::read_dir(cache).into_iter().flatten().flatten() {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            if file != name
                && file.ends_with(".dat")
                && is_engine_cache_file(&file)
                && entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                _ = fs::remove_file(entry.path());
            }
        }
    } else {
        _ = fs::remove_file(&part);
    }
    engine
}

pub fn load(setup: &Setup, cache: Option<&Path>) -> Engine {
    match cached(setup, cache) {
        Cached::Current(engine) => engine,
        _ => compile_and_keep(setup, cache),
    }
}

fn read(bytes: &[u8]) -> Option<Engine> {
    fn part(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
        let (length, rest) = bytes.split_first_chunk::<8>()?;
        rest.split_at_checked(usize::try_from(u64::from_le_bytes(*length)).ok()?)
    }
    let (rules_bytes, rest) = part(bytes)?;
    let (popups_bytes, lines) = part(rest)?;
    let (mut rules, mut popups) = (Rules::default(), Rules::default());
    rules.deserialize(rules_bytes).ok()?;
    popups.deserialize(popups_bytes).ok()?;
    Some(Engine {
        rules,
        popups,
        responses: responses_of(std::str::from_utf8(lines).ok()?),
        stand_ins: Default::default(),
    })
}

#[derive(Default)]
pub struct Blocker {
    engine: std::sync::RwLock<Option<Arc<Engine>>>,
    state: Mutex<State>,
    ready: Condvar,
    #[cfg(test)]
    swap: Mutex<()>,
    #[cfg(test)]
    current: Mutex<()>,
}

#[derive(Default)]
struct State {
    wanted: Option<Setup>,
    waits: bool,
}

const FIRST_WAIT: Duration = Duration::from_secs(5);

impl Blocker {
    pub fn new() -> Self {
        Self {
            engine: std::sync::RwLock::new(None),
            state: Mutex::new(State {
                waits: true,
                ..Default::default()
            }),
            ready: Condvar::new(),
            #[cfg(test)]
            swap: Mutex::new(()),
            #[cfg(test)]
            current: Mutex::new(()),
        }
    }

    pub fn use_setup(self: &Arc<Self>, setup: Setup, cache: Option<PathBuf>) {
        {
            let mut state = self.state.lock().unwrap();
            if state.wanted.as_ref() == Some(&setup) {
                return;
            }
            state.wanted = Some(setup.clone());
        }
        let blocker = self.clone();
        std::thread::spawn(move || {
            let cache = cache.as_deref();
            let engine = match cached(&setup, cache) {
                Cached::Current(engine) => engine,
                Cached::Last(last) => {
                    if !blocker.swap_in(&setup, last) {
                        return;
                    }
                    #[cfg(test)]
                    let _current = blocker.current.lock().unwrap();
                    compile_and_keep(&setup, cache)
                }
                Cached::None => compile_and_keep(&setup, cache),
            };
            blocker.swap_in(&setup, engine);
        });
    }

    fn swap_in(&self, setup: &Setup, engine: Engine) -> bool {
        #[cfg(test)]
        let _swap = self.swap.lock().unwrap();
        let mut state = self.state.lock().unwrap();
        let wanted = state.wanted.as_ref() == Some(setup);
        if wanted {
            *self.engine.write().unwrap() = Some(Arc::new(engine));
            state.waits = true;
            self.ready.notify_all();
        }
        wanted
    }

    pub fn loaded(&self) -> Option<Arc<Engine>> {
        self.engine.read().unwrap().clone()
    }

    pub fn engine(&self) -> Option<Arc<Engine>> {
        if let Some(engine) = self.engine.read().unwrap().clone() {
            return Some(engine);
        }
        let mut state = self.state.lock().unwrap();
        let deadline = Instant::now() + FIRST_WAIT;
        loop {
            if let Some(engine) = self.engine.read().unwrap().clone() {
                return Some(engine);
            }
            if !state.waits {
                return None;
            }
            let now = Instant::now();
            if now >= deadline {
                log!("browser: ad block engine not ready after {FIRST_WAIT:?}");
                state.waits = false;
                return None;
            }
            state = self.ready.wait_timeout(state, deadline - now).unwrap().0;
        }
    }
}

#[cfg(test)]
mod tests;
