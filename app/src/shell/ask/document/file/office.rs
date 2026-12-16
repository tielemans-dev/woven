use super::{Edits, Error, INVALID, LARGE, PROTECTED, Section, Target};
use roxmltree::{Document, Node, ParsingOptions};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{Cursor, Read, Write},
    ops::Range,
    sync::Arc,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
mod sheet;

const PART_LIMIT: usize = 6 * 1024 * 1024;
type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;
type Parts = HashMap<String, String>;
type Change = (Range<usize>, String);
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(super) struct Location {
    part: Arc<str>,
    at: Range<usize>,
    value: Value,
}
enum Value {
    Text(Option<usize>),
    Number,
    Shared { tag: Range<usize>, prefix: String },
}
impl Location {
    pub(super) fn check(&self, text: &str) -> Result<(), Error> {
        if matches!(self.value, Value::Number) && !text.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err("Enter a number. Use a period for the decimal point.");
        }
        Ok(())
    }
    fn edit(&self, value: &str, changes: &mut Vec<Change>) {
        let escaped = value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let replacement = match &self.value {
            Value::Text(insert) => {
                if let Some(at) = insert
                    && value.trim() != value
                {
                    changes.push((*at..*at, r#" xml:space="preserve""#.into()));
                }
                escaped
            }
            Value::Number => escaped,
            Value::Shared { tag, prefix: p } => {
                changes.push((tag.clone(), "inlineStr".into()));
                format!(r#"<{p}is><{p}t xml:space="preserve">{escaped}</{p}t></{p}is>"#)
            }
        };
        changes.push((self.at.clone(), replacement));
    }
}

fn xml(input: &str) -> Result<Document<'_>, Error> {
    Document::parse_with_options(
        input,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 150_000,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID)
}
fn named(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}
fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|n| named(*n, name))
}
fn truth(text: Option<&str>) -> bool {
    matches!(text, Some("true" | "1" | "on"))
}

fn checked_parts(bytes: &[u8]) -> Result<Parts, Error> {
    let mut archive = Archive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    if archive.len() > 1024 {
        return Err(LARGE);
    }
    if archive.has_overlapping_files().map_err(|_| INVALID)? {
        return Err(INVALID);
    }
    let mut names = HashSet::new();
    let mut parts = Parts::new();
    let mut left = 32 * 1024 * 1024;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| INVALID)?;
        let name = std::str::from_utf8(file.name_raw())
            .map_err(|_| INVALID)?
            .to_owned();
        if name.len() > 512
            || name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|s| matches!(s, "" | "." | ".."))
            || !names.insert(name.to_ascii_lowercase())
            || file.enclosed_name().is_none()
            || file.encrypted()
            || file.is_symlink()
        {
            return Err(INVALID);
        }
        let key = name.to_ascii_lowercase();
        if [
            "vbaproject",
            "/activex/",
            "/embeddings/",
            "_xmlsignatures/",
            "/externallinks/",
            "/macrosheets/",
            "/connections.xml",
        ]
        .iter()
        .any(|tag| key.contains(tag))
        {
            return Err(PROTECTED);
        }
        if file.size() > left {
            return Err(LARGE);
        }
        left -= file.size();
        if !key.ends_with(".xml") && !key.ends_with(".rels") {
            continue;
        }
        if file.size() > PART_LIMIT as u64 {
            return Err(LARGE);
        }
        let mut data = String::new();
        let declared = file.size();
        (&mut file)
            .take(declared + 1)
            .read_to_string(&mut data)
            .map_err(|_| INVALID)?;
        if data.len() as u64 != file.size() {
            return Err(INVALID);
        }
        if key.ends_with(".rels") || key == "[content_types].xml" {
            let doc = xml(&data)?;
            for node in doc.descendants().filter(Node::is_element) {
                if ["ContentType", "Type"]
                    .iter()
                    .filter_map(|attr| node.attribute(*attr))
                    .any(|attr| {
                        let kind = attr.to_ascii_lowercase();
                        [
                            "macroenabled",
                            "vbaproject",
                            "activex",
                            "oleobject",
                            "/attachedtemplate",
                            "/externallink",
                            "digital-signature",
                        ]
                        .iter()
                        .any(|s| kind.contains(s))
                            || kind.ends_with("/package")
                    })
                {
                    return Err(PROTECTED);
                }
            }
        }
        parts.insert(name, data);
    }
    if !parts.contains_key("[Content_Types].xml") {
        return Err(INVALID);
    }
    Ok(parts)
}

#[derive(Default)]
struct Index {
    items: Vec<Section>,
    size: usize,
}
impl Index {
    fn push(&mut self, label: String, text: &str, target: Target) -> Result<(), Error> {
        self.size += label.len() + text.len();
        if self.size > 2 * 1024 * 1024
            || self.items.len() >= 8192
            || text.len() > 16384
            || label.len() > 256
        {
            return Err(LARGE);
        }
        self.items.push(Section {
            label,
            text: text.into(),
            target,
        });
        Ok(())
    }
    fn run(&mut self, part: &Arc<str>, t: Node<'_, '_>, label: String) -> Result<(), Error> {
        let Some(node) = t
            .first_child()
            .filter(|n| n.is_text() && n.next_sibling().is_none())
        else {
            return Ok(());
        };
        let text = node.text().unwrap_or_default();
        if text.trim().is_empty() {
            return Ok(());
        }
        let span = node.range();
        let data = t.document().input_text();
        if data[span.clone()].contains('<') {
            return Ok(());
        }
        let insert = (t
            .tag_name()
            .namespace()
            .is_some_and(|s| s.contains("wordprocessingml"))
            && t.attribute(("http://www.w3.org/XML/1998/namespace", "space"))
                .is_none())
        .then_some(span.start - 1);
        self.push(
            label,
            text,
            Target::Office(Location {
                part: part.clone(),
                at: span,
                value: Value::Text(insert),
            }),
        )
    }
}

fn member<'a>(parts: &'a Parts, name: &str) -> Result<Document<'a>, Error> {
    xml(parts.get(name).ok_or(INVALID)?)
}
fn related(
    parts: &Parts,
    dir: &str,
    main: &str,
    sub: &str,
) -> Result<HashMap<String, Arc<str>>, Error> {
    let rels = member(parts, &format!("{dir}/_rels/{main}.xml.rels"))?;
    let mut result = HashMap::new();
    for node in rels
        .root_element()
        .children()
        .filter(|n| named(*n, "Relationship"))
    {
        let Some(path) = node.attribute("Target") else {
            continue;
        };
        let path = if let Some(abs) = path.strip_prefix('/') {
            abs.to_string()
        } else {
            format!("{dir}/{path}")
        };
        if path.starts_with(&format!("{dir}/{sub}/"))
            && path.ends_with(".xml")
            && node.attribute("TargetMode").is_none_or(|v| v == "Internal")
        {
            let id = node.attribute("Id").ok_or(INVALID)?;
            if result.insert(id.to_owned(), path.into()).is_some() {
                return Err(INVALID);
            }
        }
    }
    Ok(result)
}

pub(super) fn sections(bytes: &[u8], ext: &str) -> Result<Vec<Section>, Error> {
    let parts = checked_parts(bytes)?;
    let mut index = Index::default();
    match ext {
        "docx" => {
            if let Some(settings) = parts.get("word/settings.xml")
                && xml(settings)?
                    .descendants()
                    .any(|n| named(n, "documentProtection") || named(n, "writeProtection"))
            {
                return Err(PROTECTED);
            }
            let part: Arc<str> = "word/document.xml".into();
            let document = member(&parts, &part)?;
            let body = child(document.root_element(), "body").ok_or(INVALID)?;
            for (p, para) in body.descendants().filter(|n| named(*n, "p")).enumerate() {
                if para.ancestors().any(|n| {
                    matches!(
                        n.tag_name().name(),
                        "del" | "moveFrom" | "txbxContent" | "sdt" | "fldSimple" | "Fallback"
                    )
                }) {
                    continue;
                }
                let mut run = 0;
                let mut field = false;
                for line in para.children().filter(|n| named(*n, "r")) {
                    if let Some(f) = child(line, "fldChar") {
                        field = !f
                            .attributes()
                            .any(|a| a.name() == "fldCharType" && a.value() == "end");
                        continue;
                    }
                    if field
                        || child(line, "rPr").is_some_and(|n| {
                            n.children()
                                .any(|e| matches!(e.tag_name().name(), "vanish" | "webHidden"))
                        })
                    {
                        continue;
                    }
                    for t in line.children().filter(|t| named(*t, "t")) {
                        run += 1;
                        index.run(&part, t, format!("Paragraph {} · {run}", p + 1))?;
                    }
                }
            }
        }
        "pptx" => {
            let document = member(&parts, "ppt/presentation.xml")?;
            if child(document.root_element(), "modifyVerifier").is_some() {
                return Err(PROTECTED);
            }
            let targets = related(&parts, "ppt", "presentation", "slides")?;
            let mut seen = HashSet::new();
            for (number, link) in document
                .descendants()
                .filter(|n| named(*n, "sldId"))
                .enumerate()
            {
                let part = targets
                    .get(link.attribute((R, "id")).ok_or(INVALID)?)
                    .ok_or(INVALID)?;
                if !seen.insert(part) {
                    return Err(INVALID);
                }
                let slide = member(&parts, part)?;
                if matches!(slide.root_element().attribute("show"), Some("false" | "0")) {
                    continue;
                }
                let mut line = 0;
                for t in slide
                    .descendants()
                    .filter(|n| named(*n, "t") && n.parent().is_some_and(|p| named(p, "r")))
                {
                    if t.ancestors()
                        .any(|n| named(n, "Fallback") || truth(n.attribute("hidden")))
                    {
                        continue;
                    }
                    line += 1;
                    index.run(part, t, format!("Slide {} · {line}", number + 1))?;
                }
            }
        }
        "xlsx" => sheet::index(&parts, &mut index)?,
        _ => return Err(INVALID),
    }
    Ok(index.items)
}

pub(super) fn replace(bytes: &[u8], sections: &[Section], edits: &Edits) -> Result<Vec<u8>, Error> {
    let mut pending = BTreeMap::<&str, Vec<Change>>::new();
    for (&i, value) in edits {
        let Target::Office(where_) = &sections.get(i).ok_or(INVALID)?.target else {
            return Err(INVALID);
        };
        where_.edit(value, pending.entry(&where_.part).or_default());
    }
    let mut archive = Archive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| INVALID)?;
        let name = std::str::from_utf8(file.name_raw())
            .map_err(|_| INVALID)?
            .to_owned();
        let mut changes = pending.remove(name.as_str()).unwrap_or_default();
        if changes.is_empty()
            && !(name.starts_with("xl/worksheets/") && name.ends_with(".xml"))
            && name != "xl/workbook.xml"
        {
            output.raw_copy_file(file).map_err(|_| INVALID)?;
            continue;
        }
        let mut data = String::new();
        file.read_to_string(&mut data).map_err(|_| INVALID)?;
        if name.starts_with("xl/") {
            sheet::recalculate(&data, &mut changes)?;
        }
        changes.sort_by_key(|(span, _)| span.start);
        let mut start = 0;
        let mut result = String::with_capacity(data.len());
        for (span, value) in changes {
            result.push_str(data.get(start..span.start).ok_or(INVALID)?);
            result.push_str(&value);
            start = span.end;
        }
        result.push_str(data.get(start..).ok_or(INVALID)?);
        if result.len() > PART_LIMIT {
            return Err(LARGE);
        }
        xml(&result)?;
        output
            .start_file(name, SimpleFileOptions::default())
            .map_err(|_| INVALID)?;
        output.write_all(result.as_bytes()).map_err(|_| INVALID)?;
    }
    if !pending.is_empty() {
        return Err(INVALID);
    }
    Ok(output.finish().map_err(|_| INVALID)?.into_inner())
}
