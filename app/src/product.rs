use gpui::{Styled, Svg, px, svg};

use crate::palette::Palette;
use crate::tokens::mark::{GHOST, INK, LARGE_FROM, REVEAL, SMALL_BELOW};

pub const PRODUCT: &str = env!("PRODUCT_NAME");
pub const ASK: &str = concat!("Ask ", env!("PRODUCT_TITLE"));
pub const MINI: &str = concat!(env!("PRODUCT_TITLE"), " Mini");
pub const VAULT: &str = concat!(env!("PRODUCT_TITLE"), " Vault");

pub(crate) mod format_id {
    pub const LIBRARY: &str = "woven.library.transfer.v1";
    pub const MODELS: &str = "woven.models.transfer.v1";
    pub const VAULT: &str = "woven.vault.portable.v1";
    pub const JOB: &str = "woven-job-v1";
    pub const EVENT: &str = "woven-event-v1";
}

const SMALL: &str = "brand/knot-16.svg";
const MIDDLE: &str = "brand/knot-32.svg";
const LARGE: &str = "brand/knot.svg";

pub(crate) const MARKS: [(&str, &[u8]); 3] = [
    (SMALL, include_bytes!("../assets/brand/knot-16.svg")),
    (MIDDLE, include_bytes!("../assets/brand/knot-32.svg")),
    (LARGE, include_bytes!("../assets/brand/knot.svg")),
];

pub fn mark_path(size: f32) -> &'static str {
    if size < SMALL_BELOW {
        SMALL
    } else if size < LARGE_FROM {
        MIDDLE
    } else {
        LARGE
    }
}

pub fn mark(size: f32, palette: &Palette) -> Svg {
    svg()
        .path(mark_path(size))
        .size(px(size))
        .flex_none()
        .text_color(palette.text(INK))
}

const DRAWN: &str = "brand/drawn/";

pub fn drawn_mark_path(size: f32, fraction: f32) -> String {
    let drawing = mark_path(size.max(SMALL_BELOW));
    let name = drawing
        .trim_start_matches("brand/")
        .trim_end_matches(".svg");
    let thousandths = (fraction.clamp(0., 1.) * 1000.).round() as u32;
    format!("{DRAWN}{name}/{thousandths}.svg")
}

pub(crate) fn drawn_mark(path: &str) -> Option<String> {
    let (name, thousandths) = path
        .strip_prefix(DRAWN)?
        .strip_suffix(".svg")?
        .split_once('/')?;
    let fraction = thousandths.parse::<f32>().ok()? / 1000.;
    let (_, bytes) = MARKS.iter().find(|(drawing, _)| {
        drawing
            .trim_start_matches("brand/")
            .trim_end_matches(".svg")
            == name
    })?;
    drawn(std::str::from_utf8(bytes).ok()?, fraction)
}

fn drawn(svg: &str, fraction: f32) -> Option<String> {
    let open = &svg[..svg.find('>')? + 1];
    let (defs, rest) = svg.split_once("</defs>")?;
    let defs = defs.strip_prefix(open)?.strip_prefix("<defs>")?;
    let body = rest.strip_suffix("</svg>")?;
    let (cord, overs) = body.split_once("</g>")?;
    let d = |path: &str| -> Option<String> {
        let from = path.find(" d=\"")? + 4;
        Some(path[from..from + path[from..].find('"')?].to_owned())
    };
    let width: f32 = {
        let from = cord.find("stroke-width=\"")? + 14;
        cord[from..from + cord[from..].find('"')?].parse().ok()?
    };
    let cord_d = d(cord)?;
    let length = cord_length(&cord_d)?;
    let cut = width + REVEAL;
    let kept_out: String = (overs.split("/>").filter_map(d).enumerate())
        .filter(|(at, _)| fraction <= *at as f32 / 3. + 0.001)
        .map(|(_, over)| {
            format!(
                "<path d=\"{over}\" fill=\"none\" stroke=\"#000000\" stroke-width=\"{cut}\" \
                 stroke-linecap=\"round\"/>"
            )
        })
        .collect();
    let shown = length * fraction;
    Some(format!(
        "{open}<defs>{defs}<mask id=\"drawn\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" \
         width=\"120\" height=\"120\"><path d=\"{cord_d}\" fill=\"none\" stroke=\"#FFFFFF\" \
         stroke-width=\"{cut}\" stroke-dasharray=\"{shown:.3} {length:.3}\"/>{kept_out}</mask>\
         </defs><g opacity=\"{GHOST}\">{body}</g><g mask=\"url(#drawn)\">{body}</g></svg>"
    ))
}

#[cfg(test)]
fn small() -> Option<&'static str> {
    let (_, bytes) = MARKS.iter().find(|(drawing, _)| *drawing == SMALL)?;
    std::str::from_utf8(bytes).ok()
}

#[cfg(test)]
fn cord_of(svg: &str) -> Option<&str> {
    let from = svg.find(" d=\"")? + 4;
    Some(&svg[from..from + svg[from..].find('"')?])
}

fn cord_length(d: &str) -> Option<f32> {
    cord(d)?.last().map(|(_, along)| *along)
}

fn cord(d: &str) -> Option<Vec<((f32, f32), f32)>> {
    let mut words = Vec::new();
    let mut number = String::new();
    for c in d.chars() {
        let starts =
            c.is_ascii_alphabetic() || c == ' ' || c == ',' || (c == '-' && !number.is_empty());
        if starts && !number.is_empty() {
            words.push(Word::Number(number.parse().ok()?));
            number.clear();
        }
        match c {
            c if c.is_ascii_alphabetic() => words.push(Word::Command(c)),
            ' ' | ',' => {}
            c => number.push(c),
        }
    }
    if !number.is_empty() {
        words.push(Word::Number(number.parse().ok()?));
    }
    let (mut at, mut start, mut control) = ((0f32, 0f32), (0f32, 0f32), None);
    let (mut points, mut command, mut index) = (Vec::new(), 'M', 0);
    let numbers = |index: &mut usize, n: usize| -> Option<Vec<f32>> {
        let mut taken = Vec::with_capacity(n);
        while taken.len() < n {
            match words.get(*index)? {
                Word::Number(value) => taken.push(*value),
                Word::Command(_) => return None,
            }
            *index += 1;
        }
        Some(taken)
    };
    let curve = |from: (f32, f32), a: (f32, f32), b: (f32, f32), to: (f32, f32)| {
        (1..=16).map(move |step| {
            let t = step as f32 / 16.;
            let u = 1. - t;
            let mix = |p: f32, q: f32, r: f32, s: f32| {
                u * u * u * p + 3. * u * u * t * q + 3. * u * t * t * r + t * t * t * s
            };
            (mix(from.0, a.0, b.0, to.0), mix(from.1, a.1, b.1, to.1))
        })
    };
    while index < words.len() {
        if let Word::Command(c) = words[index] {
            command = c;
            index += 1;
            if c == 'Z' || c == 'z' {
                walk(&mut points, start);
                at = start;
                control = None;
                continue;
            }
        }
        match command {
            'M' => {
                let p = numbers(&mut index, 2)?;
                at = (p[0], p[1]);
                start = at;
                control = None;
                let along = points.last().map_or(0., |(_, along)| *along);
                points.push((at, along));
                command = 'L';
            }
            'L' => {
                let p = numbers(&mut index, 2)?;
                at = (p[0], p[1]);
                walk(&mut points, at);
                control = None;
            }
            'C' => {
                let p = numbers(&mut index, 6)?;
                let (a, b, to) = ((p[0], p[1]), (p[2], p[3]), (p[4], p[5]));
                curve(at, a, b, to).for_each(|point| walk(&mut points, point));
                (at, control) = (to, Some(b));
            }
            'S' => {
                let p = numbers(&mut index, 4)?;
                let a = control.map_or(at, |(x, y)| (2. * at.0 - x, 2. * at.1 - y));
                let (b, to) = ((p[0], p[1]), (p[2], p[3]));
                curve(at, a, b, to).for_each(|point| walk(&mut points, point));
                (at, control) = (to, Some(b));
            }
            _ => return None,
        }
    }
    Some(points)
}

fn walk(points: &mut Vec<((f32, f32), f32)>, to: (f32, f32)) {
    let along = points.last().map_or(0., |&((x, y), along)| {
        along + ((to.0 - x).powi(2) + (to.1 - y).powi(2)).sqrt()
    });
    points.push((to, along));
}

enum Word {
    Command(char),
    Number(f32),
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use gpui::{AssetSource, SvgRenderer};

    use super::{LARGE, MARKS, MIDDLE, PRODUCT, SMALL, drawn_mark_path, mark_path};
    use crate::shell::Assets;

    #[test]
    fn the_name_is_lowercase_and_one_word() {
        assert!(!PRODUCT.is_empty());
        assert_eq!(PRODUCT, PRODUCT.to_lowercase(), "the name is lowercase");
        assert!(
            !PRODUCT.contains(char::is_whitespace),
            "the name has no space: {PRODUCT:?}"
        );
    }

    #[test]
    fn the_mark_is_the_small_drawing_under_24_and_the_large_from_40() {
        for (size, drawing) in [
            (14., SMALL),
            (16., SMALL),
            (23.9, SMALL),
            (24., MIDDLE),
            (32., MIDDLE),
            (39.9, MIDDLE),
            (40., LARGE),
            (48., LARGE),
            (120., LARGE),
        ] {
            assert_eq!(mark_path(size), drawing, "the mark at {size}");
        }
        for (path, bytes) in MARKS {
            let served = Assets.load(path).unwrap();
            assert_eq!(served.as_deref(), Some(bytes), "the assets serve {path}");
        }
    }

    fn inked(bytes: &[u8]) -> usize {
        let renderer = SvgRenderer::new(Arc::new(Assets));
        let image = renderer.render_single_frame(bytes, 1.).unwrap();
        let pixels = image.as_bytes(0).unwrap();
        pixels.chunks_exact(4).filter(|pixel| pixel[3] > 0).count()
    }

    fn ink(bytes: &[u8]) -> u64 {
        let renderer = SvgRenderer::new(Arc::new(Assets));
        let image = renderer.render_single_frame(bytes, 1.).unwrap();
        let pixels = image.as_bytes(0).unwrap();
        pixels.chunks_exact(4).map(|pixel| pixel[3] as u64).sum()
    }

    #[test]
    fn the_drawn_mark_gains_ink_along_its_cord_and_ends_as_the_mark() {
        for size in [32., 72.] {
            let drawn = |fraction: f32| {
                let path = drawn_mark_path(size, fraction);
                let bytes = Assets
                    .load(&path)
                    .unwrap()
                    .unwrap_or_else(|| panic!("{path}"));
                ink(&bytes)
            };
            let (_, whole) = MARKS
                .iter()
                .find(|(each, _)| *each == mark_path(size))
                .unwrap();
            let whole = ink(whole);
            let steps: Vec<u64> = [0., 0.25, 0.5, 0.75, 1.].map(drawn).to_vec();
            assert!(
                steps[0] > 0 && steps[0] * 3 < whole,
                "{size}: {steps:?} of {whole}"
            );
            assert!(
                steps.windows(2).all(|pair| pair[0] < pair[1]),
                "{size}: {steps:?}"
            );
            assert!(steps[4] * 100 > whole * 98, "{size}: {steps:?} of {whole}");
        }
    }

    #[test]
    fn the_small_knots_ink_is_centred_in_its_box() {
        let svg = super::small().expect("no small drawing");
        let number = |key: &str| -> Vec<f32> {
            let from = svg.find(key).expect(key) + key.len();
            let to = from + svg[from..].find('"').expect("unclosed");
            (svg[from..to].split_whitespace())
                .map(|n| n.parse().expect("a number"))
                .collect()
        };
        let view = number("viewBox=\"");
        let half = number("stroke-width=\"")[0] / 2.;
        let points = super::cord(super::cord_of(svg).expect("no cord")).expect("no points");
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for ((x, y), _) in points {
            (left, top) = (left.min(x - half), top.min(y - half));
            (right, bottom) = (right.max(x + half), bottom.max(y + half));
        }
        let scale = 16. / view[2];
        let across = ((left + right) / 2. - (view[0] + view[2] / 2.)) * scale;
        let down = ((top + bottom) / 2. - (view[1] + view[3] / 2.)) * scale;
        assert!(
            across.abs() < 0.25,
            "the ink is {across} pt off its box's middle across"
        );
        assert!(
            down.abs() < 0.25,
            "the ink is {down} pt off its box's middle down"
        );
    }

    #[test]
    fn the_drawn_mark_is_never_the_small_drawing() {
        assert!(!drawn_mark_path(12., 0.5).contains("knot-16"));
    }

    #[test]
    fn the_under_passes_are_cut_where_gpui_draws_the_mark() {
        for path in [MIDDLE, LARGE] {
            let (_, bytes) = MARKS.iter().find(|(each, _)| *each == path).unwrap();
            let text = std::str::from_utf8(bytes).unwrap();
            let unmasked = text.replace(" mask=\"url(#under)\"", "");
            assert_ne!(unmasked, text, "{path} has a mask");
            let (cut, whole) = (inked(bytes), inked(unmasked.as_bytes()));
            assert!(
                cut > 0 && cut * 100 < whole * 97,
                "{path}: the mask should cut the cord where it passes under, but drawn with it \
                 {cut} pixels have ink and without it {whole}"
            );
        }
    }

    fn spelled_out(text: &str) -> Vec<usize> {
        let chars: Vec<char> = text.chars().collect();
        let (mut at, mut line, mut found) = (0, 1, Vec::new());
        let get = |at: usize| chars.get(at).copied();
        let lines = |from: usize, to: usize| chars[from..to].iter().filter(|c| **c == '\n').count();
        while at < chars.len() {
            match chars[at] {
                '/' if get(at + 1) == Some('/') => {
                    while at < chars.len() && chars[at] != '\n' {
                        at += 1;
                    }
                }
                '/' if get(at + 1) == Some('*') => {
                    let (from, mut depth) = (at, 0);
                    while at < chars.len() {
                        if chars[at] == '/' && get(at + 1) == Some('*') {
                            depth += 1;
                            at += 2;
                        } else if chars[at] == '*' && get(at + 1) == Some('/') {
                            depth -= 1;
                            at += 2;
                            if depth == 0 {
                                break;
                            }
                        } else {
                            at += 1;
                        }
                    }
                    line += lines(from, at);
                }
                '\'' => {
                    if get(at + 1) == Some('\\') {
                        at += 3;
                        while at < chars.len() && chars[at] != '\'' {
                            at += 1;
                        }
                        at += 1;
                    } else if get(at + 2) == Some('\'') {
                        at += 3;
                    } else {
                        at += 1;
                    }
                }
                'r' if starts_word(&chars[..at]) && matches!(get(at + 1), Some('#' | '"')) => {
                    let mut hashes = 0;
                    while get(at + 1 + hashes) == Some('#') {
                        hashes += 1;
                    }
                    if get(at + 1 + hashes) != Some('"') {
                        at += 1;
                        continue;
                    }
                    let from = at + 2 + hashes;
                    let mut end = from;
                    while end < chars.len()
                        && !(chars[end] == '"'
                            && (1..=hashes).all(|n| chars.get(end + n) == Some(&'#')))
                    {
                        end += 1;
                    }
                    if names(&chars[from..end.min(chars.len())]) {
                        found.push(line);
                    }
                    line += lines(at, end.min(chars.len()));
                    at = end + 1 + hashes;
                }
                '"' => {
                    let from = at + 1;
                    let mut end = from;
                    while end < chars.len() && chars[end] != '"' {
                        end += if chars[end] == '\\' { 2 } else { 1 };
                    }
                    let end = end.min(chars.len());
                    if names(&chars[from..end]) {
                        found.push(line);
                    }
                    line += lines(at, end);
                    at = end + 1;
                }
                '\n' => {
                    line += 1;
                    at += 1;
                }
                _ => at += 1,
            }
        }
        found
    }

    fn starts_word(before: &[char]) -> bool {
        let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
        match before {
            [.., first, 'b'] => !word(Some(first)),
            ['b'] => true,
            _ => !word(before.last()),
        }
    }

    fn names(text: &[char]) -> bool {
        let lower: Vec<char> = text.iter().flat_map(|c| c.to_lowercase()).collect();
        let name: Vec<char> = PRODUCT.chars().collect();
        let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
        (0..lower.len()).any(|at| {
            if !lower[at..].starts_with(&name) || word(at.checked_sub(1).and_then(|b| lower.get(b)))
            {
                return false;
            }
            let rest = &lower[at + name.len()..];
            let then = |next: &str| {
                let next: Vec<char> = next.chars().collect();
                rest.starts_with(&next) && !word(rest.get(next.len()))
            };
            let weaving = then(" in") || then(" at") || rest.starts_with(&[' ', '{']);
            !word(rest.first()) && !weaving
        })
    }

    #[test]
    fn the_spelling_out_rule_tells_strings_from_the_rest() {
        let n = PRODUCT;
        let cap = format!("{}{}", n[..1].to_uppercase(), &n[1..]);
        let red = [
            format!("let _ = \"{n} stopped the thread\";"),
            format!("let _ = \"{n}'s settings\";"),
            format!("let _ = \"Ask {n}\";"),
            format!("let _ = \"{cap} stopped here\";"),
            format!("let _ = r#\"{n} is reading\"#;"),
            format!("let _ = '\"'; let _ = \"{n}\";"),
            format!("let _ = \"a \\\" {n}\";"),
            format!("let _ = '\\''; let _ = \"{n}\";"),
            format!("let _ = br\"\\\"; let _ = \"{n}\";"),
        ];
        for source in &red {
            assert_eq!(spelled_out(source), [1], "should be found: {source}");
        }
        let green = [
            format!("// {n} stopped the thread"),
            format!("/* {n} */ let _ = 1;"),
            format!("let {n}_thread = 1;"),
            format!("let _ = \"{cap} in {{duration}}\";"),
            format!("let _ = \"{cap} at {{time}}\";"),
            format!("let _ = \"{cap} {{time}} · {{duration}}\";"),
            format!("let _ = \"You're {n} in.\";"),
            format!("let _ = \"{n}browser.com\";"),
            format!("fn f<'a>(x: &'a str) {{}} // \"{n}\""),
            "let _ = \"{PRODUCT} stopped the thread\";".to_owned(),
        ];
        for source in &green {
            assert_eq!(spelled_out(source), [0; 0], "shouldn't be found: {source}");
        }
        assert_eq!(spelled_out(&format!("\n\n/*\n*/\nlet _ = \"{n}\";")), [5]);
    }

    #[test]
    fn no_string_in_the_app_spells_the_name_out() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let here = src.join("product.rs");
        let mut files = vec![src];
        let mut found = Vec::new();
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            } else if path.extension().is_some_and(|e| e == "rs") && path != here {
                let text = std::fs::read_to_string(&path).unwrap();
                for line in spelled_out(&text) {
                    found.push(format!("{}:{line}", path.display()));
                }
            }
        }
        found.sort();
        assert!(
            found.is_empty(),
            "these strings spell the product's name out; take it from product::PRODUCT instead:\n{}",
            found.join("\n")
        );
    }
}
