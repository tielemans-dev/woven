use super::*;
use crate::agents::library::skills::DraftSource;
use crate::{
    tokens::desktop as type_size,
    woven2_settings::panels::{field, line, note, title},
};
use gpui::{FontWeight, KeyDownEvent, Window, rgba};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

const LIMIT: usize = 128 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Mail,
    Event,
    Post,
    Skill,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Part {
    To,
    Cc,
    Bcc,
    Subject,
    When,
    End,
    Location,
    Destination,
    Audience,
    Attachments,
    SkillName,
    Description,
    Body,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Mail => "Email",
            Self::Event => "Event",
            Self::Post => "Post",
            Self::Skill => "Skill",
        }
    }
    fn parts(self) -> &'static [Part] {
        use Part::*;
        match self {
            Self::Mail => &[To, Cc, Bcc, Subject, Attachments, Body],
            Self::Event => &[Subject, When, End, Location, To, Attachments, Body],
            Self::Post => &[Destination, Audience, Attachments, Body],
            Self::Skill => &[SkillName, Description, Body],
        }
    }
}

impl Part {
    fn input(self, kind: Kind) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::To if kind == Kind::Event => ("draft-to", "Guests", "Invited guests"),
            Self::To => ("draft-to", "To", "Recipients"),
            Self::Cc => ("draft-cc", "Cc", "Copy to"),
            Self::Bcc => ("draft-bcc", "Bcc", "Blind copy to"),
            Self::Subject if kind == Kind::Event => ("draft-subject", "Event", "Event title"),
            Self::Subject => ("draft-subject", "Subject", "Subject"),
            Self::When => ("draft-when", "Starts", "Date, time and time zone"),
            Self::End => ("draft-end", "Ends", "Date, time and time zone"),
            Self::Location => ("draft-location", "Location", "Place or meeting link"),
            Self::Destination => ("draft-destination", "Post to", "Site or publication"),
            Self::Audience => ("draft-audience", "Audience", "Who can see it"),
            Self::Attachments => (
                "draft-attachments",
                "Attachments",
                "Names only, no files will be read",
            ),
            Self::SkillName => ("draft-skill", "Skill", "A short name for these steps"),
            Self::Description => (
                "draft-description",
                "When to use",
                "What this skill helps with",
            ),
            Self::Body if kind == Kind::Skill => (
                "draft-body",
                "Instructions",
                "Describe the steps and when to stop for review",
            ),
            Self::Body => ("draft-body", "Body", "Write your draft…"),
        }
    }
}

fn header(line: &str) -> Option<(Part, &str, Option<Kind>)> {
    let (label, value) = line.trim().split_once(':')?;
    if label.len() > 28 {
        return None;
    }
    let label = label.trim_matches('*').trim().to_ascii_lowercase();
    use Part::*;
    let (part, kind) = match label.as_str() {
        "to" | "recipients" => (To, Some(Kind::Mail)),
        "cc" => (Cc, Some(Kind::Mail)),
        "bcc" => (Bcc, Some(Kind::Mail)),
        "subject" => (Subject, Some(Kind::Mail)),
        "event" | "event title" => (Subject, Some(Kind::Event)),
        "start" | "starts" | "when" | "date" => (When, Some(Kind::Event)),
        "end" | "ends" => (End, Some(Kind::Event)),
        "where" | "location" => (Location, Some(Kind::Event)),
        "guests" | "attendees" => (To, Some(Kind::Event)),
        "post to" | "destination" | "platform" => (Destination, Some(Kind::Post)),
        "audience" => (Audience, Some(Kind::Post)),
        "attachment" | "attachments" => (Attachments, None),
        "skill" | "skill name" => (SkillName, Some(Kind::Skill)),
        "when to use" => (Description, None),
        _ => return None,
    };
    Some((part, value.strip_prefix("**").unwrap_or(value).trim(), kind))
}
fn kind(text: &str) -> Option<Kind> {
    text.trim_start()
        .lines()
        .take(8)
        .map_while(header)
        .find_map(|(_, _, kind)| kind)
}
pub(super) fn looks_like_draft(text: &str) -> bool {
    text.len() <= LIMIT && kind(text).is_some()
}

fn parse(text: &str) -> (Kind, HashMap<Part, &str>) {
    let mut body = text.trim();
    let kind = kind(body).unwrap_or(Kind::Mail);
    let mut values = HashMap::new();
    while let Some((line, rest)) = body
        .split_once('\n')
        .or_else(|| (!body.is_empty()).then_some((body, "")))
    {
        let Some((part, value, _)) = header(line) else {
            break;
        };
        if !kind.parts().contains(&part) || values.contains_key(&part) {
            break;
        }
        values.insert(part, value);
        body = rest;
    }
    values.insert(Part::Body, body.trim());
    (kind, values)
}

#[derive(Clone, Debug, PartialEq)]
struct Paper {
    kind: Kind,
    headers: Vec<(&'static str, String)>,
    body: String,
}
impl Paper {
    fn make<'a>(kind: Kind, mut value: impl FnMut(Part) -> &'a str) -> Self {
        let mut headers = Vec::new();
        for &part in kind.parts() {
            if part == Part::Body {
                continue;
            }
            let cleaned = value(part).split_whitespace().collect::<Vec<_>>().join(" ");
            if !cleaned.is_empty() {
                headers.push((part.input(kind).1, cleaned));
            }
        }
        Self {
            kind,
            headers,
            body: value(Part::Body).trim().to_owned(),
        }
    }
    fn text(&self) -> String {
        let mut text = String::new();
        for (label, value) in &self.headers {
            text.push_str(label);
            text.push_str(": ");
            text.push_str(value);
            text.push('\n');
        }
        if !text.is_empty() && !self.body.is_empty() {
            text.push('\n');
        }
        text.push_str(&self.body);
        text
    }
    fn valid(&self) -> bool {
        if self.kind == Kind::Skill {
            return !self.body.is_empty()
                && self.body.len() <= 64 * 1024
                && !self.header(Part::SkillName).is_empty();
        }
        (!self.body.is_empty()
            || self.kind == Kind::Event && self.headers.iter().any(|(label, _)| *label == "Event"))
            && self.text().len() <= LIMIT
    }
    fn header(&self, part: Part) -> &str {
        let label = part.input(self.kind).1;
        self.headers
            .iter()
            .find(|(k, _)| *k == label)
            .map_or("", |(_, v)| v)
    }
}

pub(super) struct Sheet {
    kind: Kind,
    source: Option<DraftSource>,
    fields: HashMap<Part, Entity<TextInput>>,
    preview: Option<Paper>,
    message: Option<&'static str>,
    focus: gpui::FocusHandle,
}

impl Sheet {
    fn new(
        text: &str,
        preview: bool,
        source: Option<DraftSource>,
        cx: &mut Context<Composer>,
    ) -> Self {
        let (kind, values) = parse(text);
        let mut sheet = Self {
            kind,
            source,
            fields: HashMap::new(),
            preview: None,
            message: None,
            focus: cx.focus_handle(),
        };
        sheet.populate(&values, cx);
        let data = sheet.paper(cx);
        if preview && data.valid() {
            sheet.preview = Some(data);
        }
        sheet
    }
    fn populate(&mut self, values: &HashMap<Part, &str>, cx: &mut Context<Composer>) {
        for &part in self.kind.parts() {
            let (_, name, hint) = part.input(self.kind);
            self.fields.entry(part).or_insert_with(|| {
                cx.new(|cx| {
                    let mut field = TextInput::new(hint, cx)
                        .with_history()
                        .with_draft(values.get(&part).copied().unwrap_or("").to_owned().into())
                        .spoken(name);
                    if part == Part::Body {
                        field = field.multi_line(6);
                    }
                    field
                })
            });
        }
    }
    fn paper(&self, cx: &App) -> Paper {
        Paper::make(self.kind, |part| self.fields[&part].read(cx).text())
    }
    fn composing(&self, cx: &App) -> bool {
        self.kind
            .parts()
            .iter()
            .any(|part| self.fields[part].read(cx).composing())
    }
    fn focus(&self, window: &mut Window, cx: &mut App) {
        if self.preview.is_some() {
            window.focus(&self.focus, cx);
        } else {
            window.focus(&self.fields[&Part::Body].focus_handle(cx), cx);
        }
    }
}

impl Composer {
    pub(super) fn prepare_draft(
        &mut self,
        reply: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active
            || self.sending
            || self.private()
            || self.input.read(cx).composing()
            || self.space(cx).is_none()
        {
            return;
        }
        let text = reply
            .map(str::to_owned)
            .or_else(|| self.selection.copied())
            .or_else(|| {
                let text = self.input.read(cx).text();
                (!text.trim().is_empty()).then(|| text.to_owned())
            })
            .or_else(|| {
                let a = agents::global(cx)?.read(cx);
                let agent = self.agent.as_ref()?;
                if !a.task_in_profile(agent, self.space(cx)?) {
                    return None;
                }
                let conversation = a.conversation(agent, cx)?;
                conversation.lines.iter().rev().find_map(|line| match line {
                    agents::task::Line::Said(s) => Some(s.to_string()),
                    _ => None,
                })
            })
            .unwrap_or_default();
        self.menu = None;
        self.mention = None;
        self.focus = false;
        if text.len() > LIMIT {
            self.notice = Some("Select up to 128 KB for a draft.".into());
            cx.notify();
            return;
        }
        let source = self.space(cx).and_then(|space| {
            agents::global(cx)?
                .read(cx)
                .skill_draft_source(space, self.agent.as_deref(), cx)
                .ok()
        });
        let sheet = Sheet::new(&text, reply.is_some(), source, cx);
        sheet.focus(window, cx);
        self.review = Default::default();
        self.review.draft = Some(sheet);
        cx.notify();
    }

    fn end_draft(&mut self, copied: bool, cx: &mut Context<Self>) {
        self.review.draft = None;
        self.focus = true;
        self.notice = copied.then(|| "Draft copied. Nothing was sent.".into());
        cx.notify();
    }

    fn preview_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.review.draft.as_mut() else {
            return;
        };
        if sheet.composing(cx) {
            return;
        }
        sheet.message = None;
        if sheet.preview.is_some() {
            sheet.preview = None;
        } else {
            let paper = sheet.paper(cx);
            if paper.valid() {
                sheet.preview = Some(paper);
            } else if sheet.kind == Kind::Skill {
                sheet.message = Some("Give the skill a name and instructions up to 64 KB.");
            } else {
                sheet.message =
                    Some("Include a message or event title and keep the draft under 128 KB.");
            }
        }
        sheet.focus(window, cx);
        cx.notify();
    }

    fn save_skill(&mut self, cx: &mut Context<Self>) {
        if !self.active || self.sending || self.private() || self.space(cx).is_none() {
            return;
        }
        let Some(sheet) = self.review.draft.as_mut() else {
            return;
        };
        if sheet.composing(cx) {
            return;
        }
        let (Some(source), Some(paper), Some(a)) =
            (&sheet.source, &sheet.preview, agents::global(cx))
        else {
            return;
        };
        if paper.kind != Kind::Skill || !paper.valid() || *paper != sheet.paper(cx) {
            sheet.preview = None;
            sheet.message = Some("The skill changed. Review it again before saving.");
            cx.notify();
            return;
        }
        let result = a.update(cx, |v, cx| {
            v.save_skill_draft(
                source,
                self.agent.as_deref(),
                paper.header(Part::SkillName),
                paper.header(Part::Description),
                &paper.body,
                cx,
            )
        });
        match result {
            Err(error) => sheet.message = Some(error),
            Ok(()) => {
                self.end_draft(false, cx);
                self.notice = Some(
                    "Skill saved. Review and enable it in Settings → Capabilities → Skills.".into(),
                );
            }
        }
        cx.notify();
    }

    fn copy_draft(&mut self, body: bool, cx: &mut Context<Self>) {
        if !self.active || self.space(cx).is_none() {
            return;
        }
        let Some(sheet) = self.review.draft.as_mut() else {
            return;
        };
        if sheet.composing(cx) {
            return;
        }
        let Some(preview) = &sheet.preview else {
            return;
        };
        if *preview != sheet.paper(cx) {
            sheet.preview = None;
            sheet.message = Some("The draft changed. Review it again before copying.");
            cx.notify();
            return;
        }
        let text = if body {
            preview.body.clone()
        } else {
            preview.text()
        };
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.end_draft(true, cx);
    }

    fn draft_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.review.draft.as_ref() else {
            return;
        };
        if sheet.composing(cx) {
            return;
        }
        let key = &event.keystroke;
        match key.key.as_str() {
            "escape" if sheet.preview.is_some() => self.preview_draft(window, cx),
            "escape" => self.end_draft(false, cx),
            "enter" if key.modifiers.secondary(cx) && sheet.preview.is_none() => {
                self.preview_draft(window, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn draft_view(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(sheet) = self.review.draft.as_ref() else {
            return div().into_any_element();
        };
        let preview = sheet.preview.is_some();
        let hint = if sheet.kind == Kind::Skill {
            if sheet.source.is_some() {
                "Check every instruction. Saved skills start disabled, with no triggers or permissions."
            } else {
                "This draft can’t be saved to Skills from here. You can still copy the text."
            }
        } else if sheet
            .preview
            .as_ref()
            .is_some_and(|paper| paper.headers.iter().any(|(label, _)| *label == "Bcc"))
        {
            "Copy draft includes Bcc. Copy the body to omit all headers."
        } else {
            "Text only. Files stay on your device. Nothing is sent."
        };
        let body = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12.))
            .max_w(px(650.))
            .w_full()
            .p(px(16.));
        let body = if let Some(paper) = &sheet.preview {
            body.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(type_size::PROSE))
                    .child(format!("{} draft", paper.kind.label())),
            )
            .children(paper.headers.iter().map(|(label, value)| {
                line()
                    .items_start()
                    .child(note(t, *label).w(px(90.)).flex_none())
                    .child(div().min_w_0().flex_1().child(value.clone()))
            }))
            .child(
                div()
                    .border_t_1()
                    .border_color(rgba(t.hair))
                    .pt(px(14.))
                    .text_size(px(type_size::PROSE))
                    .line_height(px(type_size::PROSE_LINE))
                    .child(paper.body.clone()),
            )
        } else {
            body.child(
                line().flex_wrap().children(
                    [Kind::Mail, Kind::Event, Kind::Post, Kind::Skill]
                        .into_iter()
                        .enumerate()
                        .map(|(i, kind)| {
                            button(
                                ("draft-kind", i),
                                t,
                                kind.label(),
                                if kind == sheet.kind {
                                    Weight::Quiet
                                } else {
                                    Weight::Plain
                                },
                            )
                            .on_press(cx.listener(
                                move |me, _, window, cx| {
                                    let Some(sheet) = me.review.draft.as_mut() else {
                                        return;
                                    };
                                    if sheet.composing(cx) {
                                        return;
                                    }
                                    sheet.kind = kind;
                                    sheet.message = None;
                                    sheet.preview = None;
                                    sheet.populate(&HashMap::new(), cx);
                                    sheet.focus(window, cx);
                                    cx.notify();
                                },
                            ))
                        }),
                ),
            )
            .children(sheet.kind.parts().iter().map(|part| {
                let (id, label, _) = part.input(sheet.kind);
                let input = &sheet.fields[part];
                input.update(cx, |field, _| {
                    field.set_colors(
                        rgba(t.ink2).into(),
                        rgba(t.ink).into(),
                        rgba(type_size::SELECTION).into(),
                    )
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(5.))
                    .child(note(t, label))
                    .child(field(t, id, label, input))
            }))
        };
        div()
            .id("draft-panel")
            .track_focus(&sheet.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(rgba(t.ink))
            .text_size(px(type_size::LABEL))
            .bg(rgba(t.page))
            .capture_key_down(cx.listener(Self::draft_key))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                line()
                    .px(px(16.))
                    .py(px(9.))
                    .border_b_1()
                    .border_color(rgba(t.hair))
                    .child(title(if preview {
                        "Review draft"
                    } else {
                        "Edit draft"
                    }))
                    .child(
                        button("draft-reject", t, "Discard", Weight::Plain)
                            .on_press(cx.listener(|me, _, _, cx| me.end_draft(false, cx))),
                    ),
            )
            .child(
                div()
                    .id("draft-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .p(px(12.))
                    .gap(px(6.))
                    .border_t_1()
                    .border_color(rgba(t.hair))
                    .child(note(t, sheet.message.unwrap_or(hint)))
                    .child(
                        line()
                            .flex_wrap()
                            .justify_end()
                            .child(
                                button(
                                    "draft-review",
                                    t,
                                    if preview { "Edit" } else { "Preview" },
                                    if preview {
                                        Weight::Plain
                                    } else {
                                        Weight::Quiet
                                    },
                                )
                                .on_press(
                                    cx.listener(|me, _, window, cx| me.preview_draft(window, cx)),
                                ),
                            )
                            .when(
                                sheet.preview.as_ref().is_some_and(|draft| {
                                    !draft.body.is_empty() && !draft.headers.is_empty()
                                }),
                                |bar| {
                                    bar.child(
                                        button("draft-body-copy", t, "Copy body", Weight::Plain)
                                            .on_press(
                                                cx.listener(|me, _, _, cx| me.copy_draft(true, cx)),
                                            ),
                                    )
                                },
                            )
                            .when(preview, |bar| {
                                bar.child(
                                    button("draft-copy", t, "Copy draft", Weight::Quiet).on_press(
                                        cx.listener(|me, _, _, cx| me.copy_draft(false, cx)),
                                    ),
                                )
                            })
                            .when(
                                preview && sheet.kind == Kind::Skill && sheet.source.is_some(),
                                |bar| {
                                    bar.child(
                                        button(
                                            "draft-save-skill",
                                            t,
                                            "Save disabled skill",
                                            Weight::Quiet,
                                        )
                                        .on_press(cx.listener(|me, _, _, cx| me.save_skill(cx))),
                                    )
                                },
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paper(text: &str) -> Paper {
        let (kind, values) = parse(text);
        Paper::make(kind, |part| values.get(&part).copied().unwrap_or_default())
    }
    #[test]
    fn a_skill_draft_keeps_the_reviewed_steps_and_needs_a_name() {
        let input = "Skill: Plan a walk\nWhen to use: A day outside\n\n1. Ask for the destination.\n2. Suggest two routes.";
        let skill = paper(input);
        assert!(skill.valid());
        assert_eq!(skill.kind, Kind::Skill);
        assert_eq!(skill.text(), input);
        assert!(!paper("Skill:  \n\nSteps here").valid());
        assert!(!paper("Skill: Plan a walk").valid());
        assert!(!paper(&format!("Skill: Notes\n\n{}", "x".repeat(65537))).valid());
        assert_eq!(
            paper("Subject: Email\n\nSkill: Plan a walk").kind,
            Kind::Mail
        );
    }
    #[test]
    fn email_preserves_recipients_names_and_the_body_verbatim() {
        let text = "To: Signe <test@example.test>\nCc: Bjørn\nBcc: Taylor\nSubject: Thursday\nAttachments: plan.pdf, photo.jpg\n\nMeet at 09:00\nTo: a quotation, not a header";
        let value = paper(text);
        assert!(value.valid());
        assert_eq!(value.kind, Kind::Mail);
        assert_eq!(value.text(), text);
        assert_eq!(
            paper("**Subject:** Hello!\nBody").text(),
            "Subject: Hello!\n\nBody"
        );
        assert_eq!(paper("To: A\nTo: B\nHello").body, "To: B\nHello");
        assert!(!looks_like_draft("Hi there\nLocation: Sydney"));
    }
    #[test]
    fn events_and_posts_have_distinct_destinations_and_never_resolve_files() {
        let event = paper(
            "Event: Garden walk\nStart: 14 May at 09:15 CET\nEnd: 10:00 CET\nLocation: Lobby\nGuests: Jan\nAttachments: /no/such/file\n\nMeet early",
        );
        assert_eq!(event.kind, Kind::Event);
        assert!(event.text().contains("Starts: 14 May at 09:15 CET\nEnds: 10:00 CET\nLocation: Lobby\nGuests: Jan\nAttachments: /no/such/file"));
        let post = paper("Post to: Example\nAudience: Team\n\nこんにちは\n\nMeet later");
        assert_eq!(post.kind, Kind::Post);
        assert_eq!(post.body, "こんにちは\n\nMeet later");
        assert_ne!(
            post,
            paper("Post to: Example\nAudience: All\n\nこんにちは\n\nMeet later")
        );
        let data = Paper::make(Kind::Post, |part| match part {
            Part::Body => "Hi",
            Part::Destination => "Site\nLink",
            _ => " ",
        });
        assert_eq!(data.text(), "Post to: Site Link\n\nHi");
    }
    #[test]
    fn malformed_partial_or_excessive_text_cannot_be_copied_as_a_complete_draft() {
        assert!(!paper(" ").valid());
        assert!(!paper("To: Smith").valid());
        assert!(paper("Event: Studio tour").valid());
        assert!(!paper(&"ø".repeat(LIMIT)).valid());
        assert!(!looks_like_draft(&format!(
            "Subject: Hi\n{}",
            "a".repeat(LIMIT)
        )));
        assert_eq!(paper("Known: value\n\nbody").text(), "Known: value\n\nbody");
    }
}
