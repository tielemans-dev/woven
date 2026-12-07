use std::collections::HashMap;
use std::fs;
use std::path::Path;

use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;

use super::TRUSTED;

pub fn scriptlets(folder: &Path) -> Vec<Resource> {
    let mut sources = Vec::new();
    if let Ok(entries) = fs::read_dir(folder.join("js").join("resources")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "js") {
                if let Ok(source) = fs::read_to_string(&path) {
                    sources.push(source);
                }
            }
        }
    }
    let mut imported: Vec<String> = sources.iter().flat_map(|source| imports(source)).collect();
    imported.sort();
    imported.dedup();
    for module in imported {
        if let Ok(source) = fs::read_to_string(folder.join("js").join(module)) {
            sources.push(source);
        }
    }
    resources(&sources)
}

fn imports(source: &str) -> Vec<String> {
    let tokens = lex(source, 0).0;
    (tokens.windows(2))
        .filter_map(|pair| match (&pair[0].0, &pair[1].0) {
            (Token::Word("from"), Token::Text(path)) => path.strip_prefix("../"),
            _ => None,
        })
        .filter(|name| !name.contains('/') && name.ends_with(".js"))
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Default)]
struct Registered {
    function: String,
    name: String,
    aliases: Vec<String>,
    dependencies: Vec<String>,
    trusted: bool,
}

fn resources(sources: &[String]) -> Vec<Resource> {
    let mut functions = HashMap::new();
    let mut registered = Vec::new();
    for source in sources {
        read(source, &mut functions, &mut registered);
    }
    let names: HashMap<&str, &str> = (registered.iter())
        .map(|each| (each.function.as_str(), each.name.as_str()))
        .collect();
    (registered.iter())
        .filter_map(|each| {
            let source = functions.get(&each.function)?;
            Some(Resource {
                name: each.name.clone(),
                aliases: each.aliases.clone(),
                kind: ResourceType::Mime(match each.name.ends_with(".fn") {
                    true => MimeType::FnJavascript,
                    false => MimeType::ApplicationJavascript,
                }),
                content: BASE64_STANDARD.encode(source),
                dependencies: (each.dependencies.iter())
                    .map(|dependency| {
                        names
                            .get(dependency.as_str())
                            .unwrap_or(&dependency.as_str())
                            .to_string()
                    })
                    .collect(),
                permission: PermissionMask::from_bits(if each.trusted { TRUSTED } else { 0 }),
            })
        })
        .collect()
}

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Word(&'a str),
    Text(String),
    Mark(u8),
    Other,
}

type Spanned<'a> = (Token<'a>, usize, usize);

fn read(source: &str, functions: &mut HashMap<String, String>, registered: &mut Vec<Registered>) {
    let tokens = lex(source, 0).0;
    let mut depth = 0usize;
    let mut at = 0;
    while at < tokens.len() {
        match &tokens[at].0 {
            Token::Mark(b'{') => depth += 1,
            Token::Mark(b'}') => depth = depth.saturating_sub(1),
            Token::Word(word @ ("function" | "class")) if depth == 0 => {
                let declared = match *word {
                    "function" => function(&tokens, at),
                    _ => class(&tokens, at),
                };
                if let Some((name, end)) = declared {
                    let start = match at.checked_sub(1).map(|before| &tokens[before].0) {
                        Some(Token::Word("async")) => tokens[at - 1].1,
                        _ => tokens[at].1,
                    };
                    functions.insert(name.to_string(), source[start..end].to_string());
                }
            }
            Token::Word("registerScriptlet") => {
                if let Some(each) = registration(&tokens, at) {
                    registered.push(each);
                }
            }
            Token::Word("builtinScriptlets") => {
                if let Some(each) = pushed(&tokens, at) {
                    registered.push(each);
                }
            }
            _ => {}
        }
        at += 1;
    }
}

fn function<'a>(tokens: &[Spanned<'a>], at: usize) -> Option<(&'a str, usize)> {
    let Some((Token::Word(name), ..)) = tokens.get(at + 1) else {
        return None;
    };
    let parameters = closing(tokens, at + 2, b'(', b')')?;
    let body = closing(tokens, parameters + 1, b'{', b'}')?;
    Some((name, tokens[body].2))
}

fn class<'a>(tokens: &[Spanned<'a>], at: usize) -> Option<(&'a str, usize)> {
    let Some((Token::Word(name), ..)) = tokens.get(at + 1) else {
        return None;
    };
    let body = closing(tokens, at + 2, b'{', b'}')?;
    Some((name, tokens[body].2))
}

fn closing(tokens: &[Spanned], at: usize, open: u8, close: u8) -> Option<usize> {
    if tokens.get(at).map(|token| &token.0) != Some(&Token::Mark(open)) {
        return None;
    }
    let mut depth = 0;
    for (index, token) in tokens.iter().enumerate().skip(at) {
        match token.0 {
            Token::Mark(mark) if mark == open => depth += 1,
            Token::Mark(mark) if mark == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn registration(tokens: &[Spanned], at: usize) -> Option<Registered> {
    let (Some(Token::Mark(b'(')), Some(Token::Word(function)), Some(Token::Mark(b','))) = (
        tokens.get(at + 1).map(|token| &token.0),
        tokens.get(at + 2).map(|token| &token.0),
        tokens.get(at + 3).map(|token| &token.0),
    ) else {
        return None;
    };
    let mut each = Registered {
        function: function.to_string(),
        ..Default::default()
    };
    registration_fields(tokens, at + 4, &mut each)?;
    (!each.name.is_empty()).then_some(each)
}

fn pushed(tokens: &[Spanned], at: usize) -> Option<Registered> {
    let (Some(Token::Mark(b'.')), Some(Token::Word("push")), Some(Token::Mark(b'('))) = (
        tokens.get(at + 1).map(|token| &token.0),
        tokens.get(at + 2).map(|token| &token.0),
        tokens.get(at + 3).map(|token| &token.0),
    ) else {
        return None;
    };
    let mut each = Registered::default();
    registration_fields(tokens, at + 4, &mut each)?;
    (!each.name.is_empty() && !each.function.is_empty()).then_some(each)
}

fn registration_fields(tokens: &[Spanned], open: usize, each: &mut Registered) -> Option<()> {
    let end = closing(tokens, open, b'{', b'}')?;
    let mut index = open + 1;
    while index + 2 < end {
        if let (Token::Word(key), Token::Mark(b':')) = (&tokens[index].0, &tokens[index + 1].0) {
            let value = &tokens[index + 2].0;
            match (*key, value) {
                ("fn", Token::Word(word)) => each.function = word.to_string(),
                ("name", Token::Text(text)) => each.name = text.clone(),
                ("requiresTrust", Token::Word(word)) => each.trusted = *word == "true",
                ("aliases" | "dependencies", Token::Mark(b'[')) => {
                    let close = closing(tokens, index + 2, b'[', b']')?;
                    let items =
                        (tokens[index + 3..close].iter()).filter_map(|token| match &token.0 {
                            Token::Word(word) => Some(word.to_string()),
                            Token::Text(text) => Some(text.clone()),
                            _ => None,
                        });
                    match *key {
                        "aliases" => each.aliases = items.collect(),
                        _ => each.dependencies = items.collect(),
                    }
                    index = close;
                }
                _ => {}
            }
        }
        index += 1;
    }
    Some(())
}

const BEFORE_EXPRESSION: &[&str] = &[
    "return",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "case",
    "do",
    "else",
    "yield",
    "await",
];

fn lex(source: &str, start: usize) -> (Vec<Spanned<'_>>, usize) {
    let bytes = source.as_bytes();
    let mut tokens: Vec<Spanned> = Vec::new();
    let mut depth = 0usize;
    let mut at = start;
    while at < bytes.len() {
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        let from = at;
        match byte {
            b' ' | b'\t' | b'\n' | b'\r' => at += 1,
            b'/' if next == Some(b'/') => {
                at = (source[at..].find('\n')).map_or(bytes.len(), |line| at + line);
            }
            b'/' if next == Some(b'*') => {
                at = (source[at + 2..].find("*/")).map_or(bytes.len(), |end| at + 2 + end + 2);
            }
            b'\'' | b'"' => {
                let (text, end) = quoted(source, at);
                tokens.push((Token::Text(text), from, end));
                at = end;
            }
            b'`' => {
                at = template(source, at);
                tokens.push((Token::Other, from, at));
            }
            b'/' if expression_starts(tokens.last().map(|token| &token.0)) => {
                at = expression(bytes, at);
                tokens.push((Token::Other, from, at));
            }
            b'{' => {
                depth += 1;
                tokens.push((Token::Mark(byte), from, at + 1));
                at += 1;
            }
            b'}' if depth == 0 && start > 0 => return (tokens, at + 1),
            b'}' => {
                depth = depth.saturating_sub(1);
                tokens.push((Token::Mark(byte), from, at + 1));
                at += 1;
            }
            _ if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' => {
                while at < bytes.len()
                    && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_' || bytes[at] == b'$')
                {
                    at += 1;
                }
                tokens.push((Token::Word(&source[from..at]), from, at));
            }
            _ if byte.is_ascii() => {
                tokens.push((Token::Mark(byte), from, at + 1));
                at += 1;
            }
            _ => {
                at += source[at..].chars().next().map_or(1, char::len_utf8);
                tokens.push((Token::Other, from, at));
            }
        }
    }
    (tokens, at)
}

fn expression_starts(last: Option<&Token>) -> bool {
    match last {
        None => true,
        Some(Token::Mark(mark)) => !matches!(mark, b')' | b']' | b'}'),
        Some(Token::Word(word)) => BEFORE_EXPRESSION.contains(word),
        Some(_) => false,
    }
}

fn quoted(source: &str, at: usize) -> (String, usize) {
    let bytes = source.as_bytes();
    let quote = bytes[at];
    let mut end = at + 1;
    while end < bytes.len() && bytes[end] != quote && bytes[end] != b'\n' {
        end += if bytes[end] == b'\\' { 2 } else { 1 };
    }
    let end = end.min(bytes.len());
    (
        source[at + 1..end].replace("\\'", "'"),
        (end + 1).min(bytes.len()),
    )
}

fn template(source: &str, at: usize) -> usize {
    let bytes = source.as_bytes();
    let mut end = at + 1;
    while end < bytes.len() {
        match bytes[end] {
            b'\\' => end += 2,
            b'`' => return end + 1,
            b'$' if bytes.get(end + 1) == Some(&b'{') => end = lex(source, end + 2).1,
            _ => end += 1,
        }
    }
    bytes.len()
}

fn expression(bytes: &[u8], at: usize) -> usize {
    let mut end = at + 1;
    let mut class = false;
    while end < bytes.len() {
        match bytes[end] {
            b'\\' => end += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => break,
            b'\n' => return at + 1,
            _ => {}
        }
        end += 1;
    }
    end += 1;
    while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
        end += 1;
    }
    end.min(bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(resource: &Resource) -> String {
        String::from_utf8(BASE64_STANDARD.decode(&resource.content).unwrap()).unwrap()
    }

    #[test]
    fn a_registered_function_comes_whole_with_its_dependencies_by_name() {
        let helpers = r#"
import { registerScriptlet } from './base.js';
export function safeSelf() {
    const re = /[{}]\}/g; // a } in a comment
    return { re, text: `${ `{` } }`, other: '}' };
}
registerScriptlet(safeSelf, {
    name: 'safe-self.fn',
});
"#;
        let main = r#"
import { safeSelf } from './safe-self.js';
function setConstant(chain = '', extra = {}) {
    const safe = safeSelf();
    if ( chain / 2 > 1 ) { return; }
    /* } */
}
registerScriptlet(setConstant, {
    name: 'set-constant.js',
    aliases: [
        'set.js',
    ],
    dependencies: [
        safeSelf,
    ],
    requiresTrust: true,
});
"#;
        let resources = resources(&[helpers.to_string(), main.to_string()]);
        assert_eq!(resources.len(), 2);
        let set = resources
            .iter()
            .find(|each| each.name == "set-constant.js")
            .unwrap();
        assert_eq!(set.aliases, ["set.js"]);
        assert_eq!(set.dependencies, ["safe-self.fn"]);
        assert!(
            set.permission
                .is_injectable_by(PermissionMask::from_bits(TRUSTED))
        );
        assert!(!set.permission.is_injectable_by(PermissionMask::default()));
        assert!(decoded(set).starts_with("function setConstant(chain = '', extra = {}) {"));
        assert!(decoded(set).ends_with("/* } */\n}"));
        let safe = resources
            .iter()
            .find(|each| each.name == "safe-self.fn")
            .unwrap();
        assert_eq!(safe.kind, ResourceType::Mime(MimeType::FnJavascript));
        assert!(decoded(safe).ends_with("other: '}' };\n}"));
    }

    #[test]
    fn a_class_its_own_code_exports_and_an_async_function_come_whole() {
        let shared = "import { Parser as __Parser__ } from '../parser.js';
export const Parser = __Parser__;
registerScriptlet(Parser, { name: 'parser.fn' });";
        let parser = "export class Parser {
    constructor(separator) { this.separator = separator; }
    split(text) { return text.split(this.separator).map(each => `${each}`); }
}";
        let edit = "async function editFn(text) {
    const parts = new Parser('/').split(await text);
    return parts;
}
registerScriptlet(editFn, { name: 'edit.fn', dependencies: [ Parser ] });";
        assert_eq!(imports(shared), ["parser.js"]);
        let resources = resources(&[shared.into(), edit.into(), parser.into()]);
        let class = resources
            .iter()
            .find(|each| each.name == "parser.fn")
            .unwrap();
        assert!(decoded(class).starts_with("class Parser {"));
        assert!(decoded(class).ends_with("`${each}`); }\n}"));
        let edit = resources
            .iter()
            .find(|each| each.name == "edit.fn")
            .unwrap();
        assert!(decoded(edit).starts_with("async function editFn(text) {"));
        assert_eq!(edit.dependencies, ["parser.fn"]);
    }

    #[test]
    fn a_pushed_builtin_scriptlet_comes_whole_with_its_aliases_trust_and_dependencies() {
        let helper = r#"
function replaceNodeTextFn(nodeName = '', pattern = '') {
    return nodeName + pattern;
}
builtinScriptlets.push({
    name: 'replace-node-text.fn',
    fn: replaceNodeTextFn,
    dependencies: [
        'safe-self.fn',
    ],
});
builtinScriptlets.push({
    name: 'remove-node-text.js',
    aliases: [
        'rmnt.js',
    ],
    fn: removeNodeText,
    world: 'ISOLATED',
    dependencies: [
        'replace-node-text.fn',
    ],
});
function removeNodeText(nodeName, includes, ...extraArgs) {
    replaceNodeTextFn(nodeName, '', '', 'includes', includes || '', ...extraArgs);
}
builtinScriptlets.push({
    name: 'trusted-replace-node-text.js',
    requiresTrust: true,
    aliases: [
        'rpnt.js',
    ],
    fn: replaceNodeText,
    world: 'ISOLATED',
    dependencies: [
        'replace-node-text.fn',
    ],
});
function replaceNodeText(...args) {
    replaceNodeTextFn(...args);
}
"#;
        let resources = resources(&[helper.to_string()]);
        assert_eq!(resources.len(), 3);
        let rmnt = resources
            .iter()
            .find(|each| each.name == "remove-node-text.js")
            .unwrap();
        assert_eq!(rmnt.aliases, ["rmnt.js"]);
        assert_eq!(rmnt.dependencies, ["replace-node-text.fn"]);
        assert!(rmnt.permission.is_injectable_by(PermissionMask::default()));
        assert!(decoded(rmnt).starts_with("function removeNodeText("));
        let rpnt = resources
            .iter()
            .find(|each| each.name == "trusted-replace-node-text.js")
            .unwrap();
        assert_eq!(rpnt.aliases, ["rpnt.js"]);
        assert!(
            rpnt.permission
                .is_injectable_by(PermissionMask::from_bits(TRUSTED))
        );
        assert!(!rpnt.permission.is_injectable_by(PermissionMask::default()));
    }
}
#[cfg(test)]
mod properties {
    use proptest::prelude::*;

    fn source() -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            Just("function ".to_string()),
            Just("class ".to_string()),
            Just("async ".to_string()),
            Just("registerScriptlet(".to_string()),
            Just("builtinScriptlets.push({".to_string()),
            Just("fn: ".to_string()),
            Just("name: ".to_string()),
            Just("aliases: [".to_string()),
            Just("import x from '../a.js';".to_string()),
            "[{}()\\[\\],:;/*`'\"\\\\$\n]",
            "[a-z]{1,6}",
            "\\PC{1,2}",
        ];
        proptest::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
    }

    proptest! {
        #[test]
        fn any_source_lexes_into_spans_on_its_characters(source in source()) {
            let (tokens, end) = super::lex(&source, 0);
            prop_assert!(end <= source.len());
            for (_, from, to) in &tokens {
                prop_assert!(from < to && *to <= source.len());
                prop_assert!(source.is_char_boundary(*from) && source.is_char_boundary(*to));
            }
            let _ = super::imports(&source);
            let _ = super::resources(&[source]);
        }
    }
}
