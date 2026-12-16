use super::*;

fn column(reference: &str) -> Option<usize> {
    let end = reference.find(|c: char| c.is_ascii_digit())?;
    if !(1..=3).contains(&end) || !reference[end..].bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    reference[..end].bytes().try_fold(0, |n, c| {
        c.is_ascii_uppercase()
            .then(|| n * 26 + usize::from(c - b'A') + 1)
    })
}

fn hidden_columns(root: Node<'_, '_>) -> Result<Vec<i32>, Error> {
    let mut hidden = vec![0; 16386];
    for entry in root
        .descendants()
        .filter(|n| named(*n, "col") && truth(n.attribute("hidden")))
    {
        let number = |k: &str| {
            entry
                .attribute(k)
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|n| (1..=16384).contains(n))
                .ok_or(INVALID)
        };
        let (first, last) = (number("min")?, number("max")?);
        if last < first {
            return Err(INVALID);
        }
        hidden[first] += 1;
        hidden[last + 1] -= 1;
    }
    for i in 1..hidden.len() {
        hidden[i] += hidden[i - 1];
    }
    Ok(hidden)
}

pub(super) fn index(parts: &Parts, out: &mut Index) -> Result<(), Error> {
    let book = member(parts, "xl/workbook.xml")?;
    if child(book.root_element(), "workbookProtection").is_some() {
        return Err(PROTECTED);
    }
    let strings = parts
        .get("xl/sharedStrings.xml")
        .map(|s| xml(s))
        .transpose()?;
    let shared: Vec<_> = strings
        .as_ref()
        .map(|list| {
            list.root_element()
                .children()
                .filter(|n| named(*n, "si"))
                .map(|si| child(si, "t").and_then(|t| t.text()))
                .collect()
        })
        .unwrap_or_default();
    let targets = related(parts, "xl", "workbook", "worksheets")?;
    let mut seen = HashSet::new();
    for sheet in book.descendants().filter(|n| named(*n, "sheet")) {
        if !matches!(sheet.attribute("state"), None | Some("visible")) {
            continue;
        }
        let Some(part) = sheet.attribute((R, "id")).and_then(|id| targets.get(id)) else {
            continue;
        };
        if !seen.insert(part) {
            return Err(INVALID);
        }
        let name = sheet.attribute("name").ok_or(INVALID)?;
        let doc = member(parts, part)?;
        let root = doc.root_element();
        if child(root, "sheetProtection").is_some() {
            return Err(PROTECTED);
        }
        let hidden = hidden_columns(root)?;
        let Some(data) = child(root, "sheetData") else {
            continue;
        };
        for row in data
            .children()
            .filter(|n| named(*n, "row") && !truth(n.attribute("hidden")))
        {
            for cell in row.children().filter(|n| named(*n, "c")) {
                let Some(reference) = cell.attribute("r") else {
                    continue;
                };
                if column(reference).and_then(|col| hidden.get(col)) != Some(&0) {
                    continue;
                }
                let label = format!("{name} · {reference}");
                if let Some(formula) = child(cell, "f") {
                    if let Some(text) = formula.text() {
                        out.push(label, &format!("={text}"), Target::Formula)?;
                    }
                    continue;
                }
                let location = |at, value| {
                    Target::Office(Location {
                        part: part.clone(),
                        at,
                        value,
                    })
                };
                match cell.attribute("t") {
                    Some("inlineStr") => {
                        if let Some(t) = child(cell, "is").and_then(|e| child(e, "t")) {
                            out.run(part, t, label)?;
                        }
                    }
                    Some("s") => {
                        let v = child(cell, "v").ok_or(INVALID)?;
                        let idx = v
                            .text()
                            .and_then(|s| s.parse::<usize>().ok())
                            .ok_or(INVALID)?;
                        let Some(value) = *shared.get(idx).ok_or(INVALID)? else {
                            continue;
                        };
                        let tag = cell.attribute_node("t").ok_or(INVALID)?.range_value();
                        let prefix = cell
                            .tag_name()
                            .namespace()
                            .and_then(|ns| cell.lookup_prefix(ns))
                            .map(|p| format!("{p}:"))
                            .unwrap_or_default();
                        out.push(
                            label,
                            value,
                            location(v.range(), Value::Shared { tag, prefix }),
                        )?;
                    }
                    Some("n") | None => {
                        let Some(v) = child(cell, "v")
                            .and_then(|v| v.first_child())
                            .filter(|n| n.is_text() && n.next_sibling().is_none())
                        else {
                            continue;
                        };
                        let Some(text) = v
                            .text()
                            .filter(|s| s.parse::<f64>().is_ok_and(f64::is_finite))
                        else {
                            continue;
                        };
                        out.push(label, text, location(v.range(), Value::Number))?;
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

pub(super) fn recalculate(data: &str, changes: &mut Vec<Change>) -> Result<(), Error> {
    let doc = xml(data)?;
    let root = doc.root_element();
    if named(root, "workbook") {
        if let Some(calc) = child(root, "calcPr") {
            if let Some(attr) = calc.attribute_node("fullCalcOnLoad") {
                changes.push((attr.range_value(), "1".into()));
            } else {
                let start = calc.range().start;
                let end = start
                    + data[start..]
                        .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                        .ok_or(INVALID)?;
                changes.push((end..end, " fullCalcOnLoad=\"1\"".into()));
            }
        }
    } else {
        for cell in root
            .descendants()
            .filter(|n| named(*n, "c") && child(*n, "f").is_some())
        {
            if let Some(cached) = child(cell, "v") {
                changes.push((cached.range(), String::new()));
            }
        }
    }
    Ok(())
}
