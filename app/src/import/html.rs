use super::found::{Node, Tab, opens_here};
use super::read::{folder_name, pinned};

const DOCTYPE: &str = "<!doctype netscape-bookmark-file-1>";
const DEEPEST: usize = 64;

pub fn bookmarks(html: &str) -> Result<Vec<Node>, String> {
    let start = html.trim_start_matches('\u{feff}').trim_start();
    if !start
        .get(..DOCTYPE.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(DOCTYPE))
    {
        return Err("it isn't a bookmarks file a browser exported".into());
    }
    let mut heading = String::new();
    let mut open: Vec<Folder> = Vec::new();
    let mut folded = 0usize;
    let mut named: Option<(String, bool)> = None;
    let mut bar: Option<(String, Vec<Node>)> = None;
    let mut top: Option<Vec<Node>> = None;
    let mut rest = start;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some((name, attributes, after)) = tag(rest) else {
            break;
        };
        rest = after;
        match name.as_str() {
            "h1" => heading = text(&mut rest, "h1"),
            "h3" => {
                let bar = attribute(attributes, "personal_toolbar_folder")
                    .is_some_and(|value| value.eq_ignore_ascii_case("true"));
                named = Some((text(&mut rest, "h3"), bar));
            }
            "a" => {
                let url = attribute(attributes, "href").unwrap_or_default();
                let name = text(&mut rest, "a");
                if let Some(folder) = open.last_mut() {
                    folder.seen = true;
                    if opens_here(&url) {
                        folder.children.push(Node::Tab(Tab { url, name }));
                    }
                }
            }
            "dl" => {
                let (name, bar) = named.take().unwrap_or_default();
                if let Some(parent) = open.last_mut() {
                    parent.seen = true;
                }
                if open.len() >= DEEPEST {
                    folded += 1;
                    continue;
                }
                open.push(Folder {
                    name,
                    bar,
                    seen: false,
                    children: Vec::new(),
                });
            }
            "/dl" if folded > 0 => folded -= 1,
            "/dl" => close(&mut open, &mut bar, &mut top, true),
            _ => {}
        }
    }
    while top.is_none() && !open.is_empty() {
        close(&mut open, &mut bar, &mut top, false);
    }
    let top = top.unwrap_or_default();
    let heading = match heading.trim() {
        "" => "Bookmarks".to_string(),
        heading => heading.to_string(),
    };
    let (loose, folders): (Vec<Node>, Vec<Node>) = top
        .into_iter()
        .partition(|node| matches!(node, Node::Tab(_)));
    let mut folders: Vec<(String, Vec<Node>)> = (folders.into_iter())
        .filter_map(|node| match node {
            Node::Folder { name, children } => Some((name, children)),
            Node::Tab(_) | Node::Split(_) => None,
        })
        .collect();
    let bar = match bar {
        Some(bar) => {
            folders.insert(0, (heading, loose));
            Some(bar)
        }
        None => Some((heading, loose)),
    };
    Ok(pinned(bar, folders))
}

struct Folder {
    name: String,
    bar: bool,
    seen: bool,
    children: Vec<Node>,
}

fn close(
    open: &mut Vec<Folder>,
    bar: &mut Option<(String, Vec<Node>)>,
    top: &mut Option<Vec<Node>>,
    ended: bool,
) {
    let Some(folder) = open.pop() else {
        return;
    };
    let name = folder_name(&folder.name);
    let in_top = open.len() == 1;
    match open.last_mut() {
        None => *top = Some(folder.children),
        Some(_) if folder.bar && in_top && bar.is_none() => *bar = Some((name, folder.children)),
        Some(_) if folder.children.is_empty() && (folder.seen || !ended) => {}
        Some(parent) => parent.children.push(Node::Folder {
            name,
            children: folder.children,
        }),
    }
}

fn tag(rest: &str) -> Option<(String, &str, &str)> {
    let inner = &rest[1..];
    let mut quote = None;
    let end = inner.find(|c: char| {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            (None, '>') => return true,
            _ => {}
        }
        false
    })?;
    let body = &inner[..end];
    let split = body
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(body.len());
    Some((
        body[..split].to_ascii_lowercase(),
        &body[split..],
        &inner[end + 1..],
    ))
}

fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }
        let end = rest
            .find(|c: char| c == '=' || c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        let key = &rest[..end];
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inner = &value[1..];
                let end = inner.find(quote).unwrap_or(inner.len());
                (&inner[..end], inner.get(end + 1..).unwrap_or(""))
            }
            _ => {
                let end = value
                    .find(|c: char| c.is_ascii_whitespace())
                    .unwrap_or(value.len());
                (&value[..end], &value[end..])
            }
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(unescape(value).trim().to_string());
        }
        rest = after;
    }
}

fn text(rest: &mut &str, name: &str) -> String {
    let closing = format!("</{name}");
    let end = (rest.match_indices("</"))
        .map(|(at, _)| at)
        .find(|&at| {
            (rest.as_bytes().get(at..at + closing.len()))
                .is_some_and(|tag| tag.eq_ignore_ascii_case(closing.as_bytes()))
        })
        .unwrap_or(rest.len());
    let said = unescape(&rest[..end]);
    *rest = &rest[end..];
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let reference = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .map(|end| &rest[1..end + 1]);
        let read = reference.and_then(|reference| match reference {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                let number = reference.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (read, reference) {
            (Some(read), Some(reference)) => {
                out.push(read);
                rest = &rest[reference.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deepest(nodes: &[Node]) -> usize {
        let mut deepest = 0;
        let mut nodes = nodes;
        while let Some(children) = nodes.iter().find_map(|node| match node {
            Node::Folder { children, .. } => Some(children),
            _ => None,
        }) {
            deepest += 1;
            nodes = children;
        }
        deepest
    }

    #[test]
    fn a_file_folded_deeper_than_any_browser_keeps_reading() {
        let levels = 100_000;
        let html = format!(
            "{DOCTYPE}<DL><p>{}<DT><A HREF=\"https://example.com/\">Deep</A>",
            "<DT><H3>Deep</H3><DL><p>".repeat(levels)
        );
        let pinned = bookmarks(&html).unwrap();
        assert!((1..100).contains(&deepest(&pinned)), "{}", deepest(&pinned));
    }

    fn markup() -> impl proptest::strategy::Strategy<Value = String> {
        use proptest::prelude::*;
        let piece = prop_oneof![
            Just("<DL><p>".to_string()),
            Just("</DL>".to_string()),
            Just("<DT><H3 PERSONAL_TOOLBAR_FOLDER=\"true\">".to_string()),
            Just("<H3>".to_string()),
            Just("</H3>".to_string()),
            Just("<A HREF=\"https://example.com/\">".to_string()),
            Just("<a href='http://x.example'>".to_string()),
            Just("</A>".to_string()),
            Just("<!--".to_string()),
            Just("-->".to_string()),
            Just("&amp;".to_string()),
            Just("&#x1F600;".to_string()),
            Just("&#99999999999;".to_string()),
            "[<>&;#\"'= ]",
            "\\PC{1,4}",
        ];
        proptest::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
    }

    proptest::proptest! {
        #[test]
        fn any_file_reads_into_pages_that_open_here(
            body in markup(),
            head in proptest::prop_oneof![
                proptest::strategy::Just(DOCTYPE.to_string()),
                proptest::strategy::Just("\u{feff} <!DOCTYPE NETSCAPE-Bookmark-file-1>".to_string()),
                "\\PC{0,40}",
            ],
        ) {
            fn tabs(nodes: &[Node]) -> Vec<&Tab> {
                nodes.iter().flat_map(|node| match node {
                    Node::Tab(tab) => vec![tab],
                    Node::Folder { children, .. } => tabs(children),
                    Node::Split(split) => split.tabs.iter().collect(),
                }).collect()
            }
            if let Ok(pinned) = bookmarks(&format!("{head}{body}")) {
                for tab in tabs(&pinned) {
                    proptest::prop_assert!(opens_here(&tab.url), "{}", tab.url);
                }
            }
        }

        #[test]
        fn text_without_references_unescapes_to_itself(text in "[^&]{0,40}", any in "\\PC{0,40}") {
            proptest::prop_assert_eq!(unescape(&text), text);
            let _ = unescape(&any);
        }
    }
}
