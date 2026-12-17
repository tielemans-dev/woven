mod equation;
use super::*;
use crate::selectable::Selection;
use crate::tokens::{desktop as type_size, radius, text};
use gpui::{FontWeight, HighlightStyle, rgba};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use std::rc::Rc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

#[derive(Default, Debug)]
struct Rich {
    text: String,
    marks: Vec<(Range<usize>, Mark)>,
    links: Vec<(Range<usize>, String)>,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    strong: bool,
    em: bool,
    code: bool,
    link: bool,
}
impl Rich {
    fn push(&mut self, s: &str, mark: Mark) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        if mark != Mark::default() {
            self.marks.push((start..self.text.len(), mark));
        }
    }
}
#[derive(Default, Debug)]
struct Block {
    cells: Vec<Rich>,
    header: bool,
    quote: bool,
    code: bool,
    heading: bool,
    table: bool,
    rule: bool,
    math: Option<String>,
    inset: usize,
}
#[derive(Default, Debug)]
struct Document {
    blocks: Vec<Block>,
}

fn safe_link(text: &str) -> Option<String> {
    if text.len() > 4096
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url.to_string())
}

impl Document {
    fn parse(source: &str) -> Self {
        let mut doc = Self::default();
        let mut block = Block::default();
        let mut piece = Rich::default();
        let mut mark = Mark::default();
        let mut lists = Vec::<Option<u64>>::new();
        let mut link = None;
        let mut quotes = 0usize;
        let flush = |d: &mut Self, b: &mut Block, p: &mut Rich| {
            if !p.text.is_empty() {
                b.cells.push(std::mem::take(p));
            }
            if !b.cells.is_empty() || b.rule {
                d.blocks.push(std::mem::take(b));
            }
        };
        let stop = source.floor_char_boundary(source.len().min(256 * 1024));
        let mut clipped = stop < source.len();
        let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_MATH;
        for event in Parser::new_ext(&source[..stop], options) {
            if doc.blocks.len() >= 1024 || block.cells.len() > 64 || piece.marks.len() > 4096 {
                clipped = true;
                break;
            }
            match event {
                Event::Start(Tag::Paragraph) => {
                    block.quote = quotes > 0;
                }
                Event::Start(Tag::Heading { .. }) => {
                    block.heading = true;
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    quotes += 1;
                    block.quote = true;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    quotes = quotes.saturating_sub(1);
                }
                Event::Start(Tag::CodeBlock(_)) => {
                    block.code = true;
                }
                Event::Start(Tag::List(start)) => {
                    flush(&mut doc, &mut block, &mut piece);
                    lists.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    lists.pop();
                }
                Event::Start(Tag::Item) => {
                    block.inset = lists.len().saturating_sub(1).min(5);
                    let prefix = match lists.last_mut() {
                        Some(Some(n)) => {
                            let prefix = format!("{n}.  ");
                            *n = n.saturating_add(1);
                            prefix
                        }
                        _ => "•  ".to_string(),
                    };
                    piece.text.push_str(&prefix);
                }
                Event::Start(Tag::Strong) => mark.strong = true,
                Event::End(TagEnd::Strong) => mark.strong = false,
                Event::Start(Tag::Emphasis) => mark.em = true,
                Event::End(TagEnd::Emphasis) => mark.em = false,
                Event::Start(Tag::Link { dest_url, .. })
                | Event::Start(Tag::Image { dest_url, .. }) => {
                    link = safe_link(&dest_url).map(|target| (piece.text.len(), target));
                    mark.link = link.is_some();
                }
                Event::End(TagEnd::Link) | Event::End(TagEnd::Image) => {
                    mark.link = false;
                    if let Some((start, target)) = link.take() {
                        let domain = url::Url::parse(&target)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned))
                            .unwrap_or_default();
                        let label = &piece.text[start..];
                        if !label.contains(&domain) || label.is_empty() {
                            let show = if label.is_empty() {
                                domain
                            } else {
                                format!(" ({domain})")
                            };
                            piece.push(
                                &show,
                                Mark {
                                    link: true,
                                    ..Default::default()
                                },
                            );
                        }
                        piece.links.push((start..piece.text.len(), target));
                    }
                }
                Event::Start(Tag::TableHead) => {
                    block.header = true;
                    block.table = true;
                }
                Event::Start(Tag::TableRow) => {
                    block.table = true;
                }
                Event::End(TagEnd::TableCell) => block.cells.push(std::mem::take(&mut piece)),
                Event::End(
                    TagEnd::TableHead
                    | TagEnd::TableRow
                    | TagEnd::Paragraph
                    | TagEnd::Item
                    | TagEnd::Heading(_)
                    | TagEnd::CodeBlock
                    | TagEnd::HtmlBlock,
                ) => flush(&mut doc, &mut block, &mut piece),
                Event::DisplayMath(s) if !block.table && link.is_none() => {
                    flush(&mut doc, &mut block, &mut piece);
                    let formula = equation::plain(&s).unwrap_or_else(|| s.to_string());
                    piece.push(&formula, Mark::default());
                    block.math = Some(s.to_string());
                    flush(&mut doc, &mut block, &mut piece);
                }
                Event::InlineMath(s) | Event::DisplayMath(s) => {
                    if let Some(formula) = equation::plain(&s) {
                        piece.push(&formula, Mark { em: true, ..mark });
                    } else {
                        piece.push(&format!("${s}$"), Mark { code: true, ..mark });
                    }
                }
                Event::Code(s) => piece.push(&s, Mark { code: true, ..mark }),
                Event::Html(s) | Event::InlineHtml(s) | Event::Text(s) => piece.push(&s, mark),
                Event::SoftBreak => piece.push(" ", mark),
                Event::HardBreak => piece.push("\n", mark),
                Event::Rule => {
                    block.rule = true;
                    flush(&mut doc, &mut block, &mut piece);
                }
                Event::TaskListMarker(done) => piece.push(if done { "☑  " } else { "☐  " }, mark),
                _ => {}
            }
        }
        flush(&mut doc, &mut block, &mut piece);
        if clipped {
            doc.blocks.push(Block {
                cells: vec![Rich {
                    text: "Long response preview. Use Copy for the complete text.".into(),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        doc
    }
}

#[derive(Default)]
pub(super) struct Documents(Vec<(SharedString, Rc<Document>)>);
impl Documents {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
    fn read(&mut self, text: &SharedString) -> Rc<Document> {
        if let Some((_, doc)) = self.0.iter().find(|(t, _)| t == text) {
            return doc.clone();
        }
        if self.0.len() >= 32 {
            self.0.remove(0);
        }
        let doc = Rc::new(Document::parse(text));
        self.0.push((text.clone(), doc.clone()));
        doc
    }
}

fn cell(
    sel: &Selection,
    group: u64,
    index: usize,
    part: &Rich,
    t: &Theme,
    owner: &WeakEntity<Composer>,
) -> impl IntoElement + use<> {
    let editor = owner.clone();
    let marks = part
        .marks
        .iter()
        .map(|(range, mark)| {
            let style = HighlightStyle {
                font_weight: (mark.strong || mark.link).then_some(FontWeight::SEMIBOLD),
                font_style: mark.em.then_some(gpui::FontStyle::Italic),
                background_color: (mark.code || mark.link).then(|| rgba(t.fill2).into()),
                ..Default::default()
            };
            (range.clone(), style)
        })
        .collect();
    let (ranges, targets): (Vec<_>, Vec<_>) = part.links.iter().cloned().unzip();
    sel.text(group, index, part.text.clone())
        .highlights(marks)
        .links(ranges, move |i, _, cx| {
            let Some(url) = targets.get(i) else { return };
            _ = editor.update(cx, |editor, cx| {
                editor.link = Some(url.clone());
                editor.menu = Some(Menu::Link);
                editor.focus = true;
                cx.notify();
            });
        })
}

impl Composer {
    pub(super) fn answer(
        &self,
        text: &SharedString,
        key: usize,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let doc = self.documents.borrow_mut().read(text);
        let mut piece = 0;
        let mut root = div().flex().flex_none().flex_col().min_w_0().gap(px(8.));
        let group = key as u64 + 1;
        let mut blocks = doc.blocks.iter().peekable();
        while let Some(block) = blocks.next() {
            if block.table {
                let columns = block.cells.len().max(1);
                let mut table = div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w_full()
                    .min_w(px(95. * columns as f32));
                let id = gpui::ElementId::from(("answer-table", key * 2048 + piece));
                let mut row = block;
                loop {
                    let mut line = div()
                        .flex()
                        .flex_none()
                        .items_start()
                        .min_w_0()
                        .border_b_1()
                        .border_color(rgba(t.hair))
                        .when(row.header, |el| el.font_weight(FontWeight::SEMIBOLD))
                        .py(px(8.))
                        .text_size(px(text::BODY))
                        .line_height(px(type_size::BODY_LINE));
                    for part in &row.cells {
                        line = line.child(div().flex_1().min_w_0().pr(px(10.)).child(cell(
                            &self.selection,
                            group,
                            piece,
                            part,
                            t,
                            &cx.weak_entity(),
                        )));
                        piece += 1;
                    }
                    table = table.child(line);
                    if !blocks.peek().is_some_and(|b| b.table && !b.header) {
                        break;
                    }
                    row = blocks.next().unwrap();
                }
                root = root.child(div().id(id).w_full().overflow_x_scroll().child(table));
                continue;
            }
            if block.rule {
                root = root.child(div().h(px(1.)).bg(rgba(t.hair)));
                continue;
            }
            for part in &block.cells {
                let text = cell(&self.selection, group, piece, part, t, &cx.weak_entity());
                let mut line = div()
                    .min_w_0()
                    .flex_none()
                    .ml(px(14. * block.inset as f32))
                    .when(block.quote, |el| {
                        el.pl(px(10.))
                            .border_l_2()
                            .border_color(rgba(t.hair))
                            .text_color(rgba(t.ink2))
                    })
                    .when(block.heading, |el| {
                        el.mt(px(6.))
                            .text_size(px(type_size::SUBHEADING))
                            .line_height(px(type_size::HEADING_LINE))
                            .font_weight(FontWeight::SEMIBOLD)
                    });
                if block.code || block.math.is_some() {
                    let code = block.math.clone().unwrap_or_else(|| part.text.clone());
                    let label = if block.math.is_some() {
                        "Copy formula"
                    } else {
                        "Copy code"
                    };
                    let index = key * 2048 + piece;
                    line = line
                        .flex()
                        .flex_col()
                        .p(px(12.))
                        .rounded(px(radius::ROW))
                        .bg(rgba(t.fill))
                        .child(div().flex().justify_end().child(
                            button(("ask-copy-code", index), t, label, Weight::Plain).on_press(
                                move |_, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        code.clone(),
                                    ))
                                },
                            ),
                        ))
                        .child(
                            div()
                                .id(("ask-code", index))
                                .overflow_x_scroll()
                                .when(block.math.is_none(), |e| e.font_family("Menlo"))
                                .text_size(px(if block.math.is_some() {
                                    type_size::PROSE
                                } else {
                                    type_size::ACTION
                                }))
                                .line_height(px(type_size::LABEL_LINE))
                                .child(text),
                        );
                } else {
                    line = line.child(text);
                }
                root = root.child(line);
                piece += 1;
            }
        }
        root.into_any_element()
    }
    pub(super) fn visit_link(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.link.take().and_then(|s| safe_link(&s)) else {
            return;
        };
        let Some(space) = self.space(cx) else { return };
        let owner = self.owner.clone();
        self.close(cx);
        cx.defer(move |cx| {
            _ = owner.update(cx, |shell, cx| {
                if !shell.private && shell.space == space {
                    shell.browser.open_page(&url, cx);
                }
            })
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_and_mixed_inline_ranges() {
        let d = Document::parse(
            "# Visits\n\n|Heading | 訪問 |\n|--|--|\n| **Bold** | *Italic* |\n\n- Open [the guide](https://example.org/help)\n\n```sh\nline\n```",
        );
        assert!(d.blocks[0].heading && d.blocks[1].header && d.blocks[2].table);
        assert!(d.blocks[2].cells[0].marks[0].1.strong);
        assert!(d.blocks[2].cells[1].marks[0].1.em);
        assert_eq!(d.blocks[3].cells[0].links[0].1, "https://example.org/help");
        assert!(d.blocks[3].cells[0].text.contains("example.org"));
        assert!(d.blocks[4].code);
    }
    #[test]
    fn inline_and_display_equations_do_not_rewrite_prices_or_code() {
        let d = Document::parse(
            "Costs $5 or $10. The area is $A = \\pi r^2$.\n\n$$\\sqrt{4}$$\n\n`$x_1$`",
        );
        assert_eq!(
            d.blocks[0].cells[0].text,
            "Costs $5 or $10. The area is A = π r²."
        );
        assert_eq!(d.blocks[1].cells[0].text, "√(4)");
        assert_eq!(d.blocks[1].math.as_deref(), Some(r"\sqrt{4}"));
        assert_eq!(d.blocks[2].cells[0].text, "$x_1$");
    }
    #[test]
    fn active_content_is_inert() {
        for s in [
            "javascript:x",
            "data:text/html,test",
            "https://example.com@evil.org",
            "file:///Users/example",
            "chrome://internal",
            "http://x/\nsecret",
        ] {
            assert!(safe_link(s).is_none());
        }
        let doc = Document::parse(
            "<img src=\"https://foo.tld/x\">\n\n[bad](javascript:alert)\n\n[other](file:///a)",
        );
        assert!(
            doc.blocks
                .iter()
                .flat_map(|b| &b.cells)
                .all(|c| c.links.is_empty())
        );
    }
}
