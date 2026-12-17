use super::panels::*;
use crate::{bc_safe, log, shell};
use gpui::{
    AnyElement, App, Context, Entity, Global, Render, SharedString, Window, div, prelude::*, px,
};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

pub const MOST: usize = 20;

const COMMON: [&str; 32] = [
    "en", "en-US", "en-GB", "es", "es-419", "fr", "de", "it", "nl", "pt-BR", "pt-PT", "sv", "da",
    "nb", "fi", "pl", "cs", "tr", "el", "ru", "uk", "ar", "he", "hi", "ja", "ko", "zh-CN", "zh-TW",
    "id", "vi", "th", "ca",
];

const SUGGESTED: usize = 6;

#[derive(Clone, Copy)]
pub struct Translator {
    pub system: fn() -> Option<String>,
    pub system_languages: fn() -> String,
    pub name: fn(&str) -> String,
    pub chosen: fn() -> Option<String>,
    pub choose: fn(Option<&str>) -> bool,
    pub languages_changed: fn(),
    pub open_settings: fn(),
    pub save_always: fn(&[SharedString]),
}

impl Global for Translator {}

pub fn primary_code(language: &str) -> Option<String> {
    let primary = language.trim().split(['-', '_']).next()?;
    let letters =
        (2..=3).contains(&primary.len()) && primary.bytes().all(|b| b.is_ascii_alphabetic());
    letters.then(|| primary.to_ascii_lowercase())
}

pub fn read_languages(system: &str, websites: &str, target: Option<String>) -> Vec<String> {
    let mut read: Vec<String> = Vec::new();
    for code in (system.split(',').chain(websites.split(',')))
        .filter_map(primary_code)
        .chain(target)
    {
        if !read.contains(&code) {
            read.push(code);
        }
    }
    read
}

pub fn tag(typed: &str) -> Option<String> {
    let typed = typed.trim().replace('_', "-");
    let mut parts = Vec::new();
    for (at, part) in typed.split('-').enumerate() {
        let (least, most) = if at == 0 { (2, 3) } else { (1, 8) };
        let fits = (least..=most).contains(&part.len())
            && match at {
                0 => part.bytes().all(|b| b.is_ascii_alphabetic()),
                _ => part.bytes().all(|b| b.is_ascii_alphanumeric()),
            };
        if !fits {
            return None;
        }
        parts.push(match (at, part.len()) {
            (0, _) => part.to_ascii_lowercase(),
            (_, 4) if part.bytes().all(|b| b.is_ascii_alphabetic()) => {
                part[..1].to_ascii_uppercase() + &part[1..].to_ascii_lowercase()
            }
            (_, 2) | (_, 3) if part.bytes().all(|b| b.is_ascii_alphabetic()) => {
                part.to_ascii_uppercase()
            }
            _ => part.to_ascii_lowercase(),
        });
    }
    Some(parts.join("-"))
}

pub fn listed(text: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for language in text.split(',').map(str::trim).filter(|l| !l.is_empty()) {
        if !list.iter().any(|kept| kept.eq_ignore_ascii_case(language)) {
            list.push(language.to_owned());
        }
    }
    list
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Add(String),
    Up(usize),
    Down(usize),
    Remove(usize),
    MatchSystem(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotATag,
    Already,
    Full,
    LastOne,
    Unchanged,
    Refused,
}

impl Refusal {
    pub fn words(self) -> &'static str {
        match self {
            Refusal::NotATag => "Type a language code such as nl, en-GB or pt-BR.",
            Refusal::Already => "That language is already in the list.",
            Refusal::Full => "The list is full. Remove a language first.",
            Refusal::LastOne => "Keep at least one language so sites have one to choose.",
            Refusal::Unchanged => "The list already matches.",
            Refusal::Refused => concat!(
                env!("PRODUCT_TITLE"),
                " can’t send that language to sites. Try a nearby one."
            ),
        }
    }
}

pub fn edited(list: &[String], edit: &Edit) -> Result<Vec<String>, Refusal> {
    let mut next = list.to_vec();
    match edit {
        Edit::Add(typed) => {
            let tag = tag(typed).ok_or(Refusal::NotATag)?;
            if list.iter().any(|kept| kept.eq_ignore_ascii_case(&tag)) {
                return Err(Refusal::Already);
            }
            if list.len() >= MOST {
                return Err(Refusal::Full);
            }
            next.push(tag);
        }
        Edit::Up(at) if (1..list.len()).contains(at) => next.swap(at - 1, *at),
        Edit::Down(at) if at + 1 < list.len() => next.swap(*at, at + 1),
        Edit::Remove(_) if list.len() <= 1 => return Err(Refusal::LastOne),
        Edit::Remove(at) if *at < list.len() => {
            next.remove(*at);
        }
        Edit::MatchSystem(system) => {
            next = listed(system)
                .iter()
                .filter_map(|l| tag(l))
                .take(MOST)
                .collect();
            next = listed(&next.join(","));
            if next.is_empty() {
                return Err(Refusal::NotATag);
            }
        }
        _ => return Err(Refusal::Unchanged),
    }
    match next.as_slice() == list {
        true => Err(Refusal::Unchanged),
        false => Ok(next),
    }
}

pub fn suggestions(
    typed: &str,
    list: &[String],
    known: &[(String, String)],
    system: &[String],
) -> Vec<String> {
    let typed = typed.trim().to_lowercase();
    let unlisted = |code: &str| !list.iter().any(|kept| kept.eq_ignore_ascii_case(code));
    let mut found: Vec<String> = match typed.is_empty() {
        true => system.iter().filter_map(|l| tag(l)).collect(),
        false => (known.iter())
            .filter(|(code, name)| {
                code.to_lowercase().starts_with(&typed) || name.to_lowercase().contains(&typed)
            })
            .map(|(code, _)| code.clone())
            .collect(),
    };
    if found.is_empty() {
        found.extend(tag(&typed));
    }
    let mut seen: Vec<String> = Vec::new();
    for code in found {
        if unlisted(&code) && !seen.iter().any(|kept| kept.eq_ignore_ascii_case(&code)) {
            seen.push(code);
        }
    }
    seen.truncate(SUGGESTED);
    seen
}

pub fn targets(list: &[String], chosen: Option<&str>) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for code in list
        .iter()
        .filter_map(|l| primary_code(l))
        .chain(chosen.map(str::to_owned))
    {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    codes
}

pub(super) struct Languages {
    list: Vec<String>,
    previous: Option<Vec<String>>,
    status: Option<&'static str>,
    add: Entity<TextInput>,
    names: Vec<(String, String)>,
}

impl Languages {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let add = input(
            cx,
            "Add a language",
            "Language or code, e.g. Dutch or pt-BR",
        );
        cx.observe(&add, |_, _, cx| cx.notify()).detach();
        Self {
            list: listed(&bc_safe::languages()),
            previous: None,
            status: None,
            add,
            names: Vec::new(),
        }
    }

    fn name_common(&mut self, cx: &App) {
        if !self.names.is_empty() {
            return;
        }
        self.names = (COMMON.iter())
            .map(|code| (code.to_string(), self.name(code, cx)))
            .collect();
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.list = listed(&bc_safe::languages());
        self.previous = None;
        self.status = None;
        cx.notify();
    }

    fn name(&self, code: &str, cx: &App) -> String {
        match cx.try_global::<Translator>() {
            Some(translator) => (translator.name)(code),
            None => code.to_owned(),
        }
    }

    fn keep(&mut self, next: Vec<String>, done: &'static str, cx: &mut Context<Self>) -> bool {
        if !bc_safe::set_languages(&next.join(",")) {
            self.status = Some(Refusal::Refused.words());
            cx.notify();
            return false;
        }
        log!("browser: website languages {}", next.join(","));
        self.previous = Some(std::mem::replace(&mut self.list, next));
        self.list = listed(&bc_safe::languages());
        self.status = Some(done);
        if let Some(translator) = cx.try_global::<Translator>() {
            (translator.languages_changed)();
        }
        cx.refresh_windows();
        cx.notify();
        true
    }

    fn apply(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let done = match edit {
            Edit::Add(_) => "Added. Sites see it on the next page you load.",
            Edit::Remove(_) => "Removed. Sites see the change on the next page you load.",
            Edit::MatchSystem(_) => "Now in macOS’s order.",
            Edit::Up(_) | Edit::Down(_) => {
                "Moved. Sites see the new order on the next page you load."
            }
        };
        match edited(&self.list, &edit) {
            Ok(next) => {
                if self.keep(next, done, cx) && matches!(edit, Edit::Add(_)) {
                    fill(&self.add, "", window, cx);
                }
            }
            Err(refusal) => {
                self.status = Some(refusal.words());
                cx.notify();
            }
        }
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(previous) = self.previous.take() else {
            return;
        };
        if self.keep(previous, "Put back.", cx) {
            self.previous = None;
        }
    }

    fn websites(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let system = cx
            .try_global::<Translator>()
            .map(|t| (t.system_languages)())
            .unwrap_or_default();
        let count = self.list.len();
        let mut body = panel(t).child(line().child(heading("Website languages")).children(
            (!system.is_empty()).then(|| {
                let system = system.clone();
                button("languages-match-system", t, "Match macOS", Weight::Quiet).on_press(
                    cx.listener(move |me, _, window, cx| {
                        me.apply(Edit::MatchSystem(system.clone()), window, cx)
                    }),
                )
            }),
        ));
        body = body.child(note(
            t,
            concat!("Sites pick a page’s language from the top of this list. Pages in these languages aren’t offered for translation. ", env!("PRODUCT_TITLE"), "’s own menus don’t change."),
        ));
        for (at, code) in self.list.iter().enumerate() {
            let name = self.name(code, cx);
            let row = ruled(t)
                .child(
                    div()
                        .w(px(18.))
                        .flex_none()
                        .child(note(t, format!("{}", at + 1))),
                )
                .child(title(name))
                .child(note(t, code.clone()))
                .child(
                    step(t, ("language-up", at), true, "Move Up", at == 0)
                        .on_press(cx.listener(move |me, _, w, cx| me.apply(Edit::Up(at), w, cx))),
                )
                .child(
                    step(
                        t,
                        ("language-down", at),
                        false,
                        "Move Down",
                        at + 1 >= count,
                    )
                    .on_press(cx.listener(move |me, _, w, cx| me.apply(Edit::Down(at), w, cx))),
                )
                .child(
                    button(("language-remove", at), t, "Remove", Weight::Plain)
                        .disabled(count <= 1)
                        .on_press(
                            cx.listener(move |me, _, w, cx| me.apply(Edit::Remove(at), w, cx)),
                        ),
                );
            body = body.child(row);
        }
        let typed = self.add.read(cx).text().to_owned();
        let system_list = listed(&system);
        let offered = suggestions(&typed, &self.list, &self.names, &system_list);
        let full = count >= MOST;
        let mut chips = line().flex_wrap().gap(px(5.));
        for (at, code) in offered.into_iter().enumerate() {
            let label = format!("Add {}", self.name(&code, cx));
            chips = chips.child(
                button(("language-add", at), t, label, Weight::Plain)
                    .disabled(full)
                    .on_press(
                        cx.listener(move |me, _, w, cx| me.apply(Edit::Add(code.clone()), w, cx)),
                    ),
            );
        }
        body = body
            .child(field(t, "languages-add-field", "Add a language", &self.add))
            .child(chips);
        if self.status.is_some() || self.previous.is_some() {
            body = body.child(
                line()
                    .children(
                        self.status
                            .map(|status| div().flex_1().child(note(t, status))),
                    )
                    .children(self.previous.is_some().then(|| {
                        button("languages-undo", t, "Undo", Weight::Quiet)
                            .on_press(cx.listener(|me, _, _, cx| me.undo(cx)))
                    })),
            );
        }
        body.into_any_element()
    }

    fn translation(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let body = panel(t).child(line().child(heading("Translation")));
        let Some(translator) = cx.try_global::<Translator>().copied() else {
            return body.child(note(t, UNAVAILABLE)).into_any_element();
        };
        let Some(system) = (translator.system)() else {
            return body.child(note(t, UNAVAILABLE)).into_any_element();
        };
        let chosen = (translator.chosen)();
        let mut choices = line().flex_wrap().gap(px(5.));
        let automatic = format!("Automatic ({})", (translator.name)(&system));
        choices = choices.child(
            button(
                "translate-into-system",
                t,
                automatic,
                weight(chosen.is_none()),
            )
            .on_press(cx.listener(move |me, _, _, cx| me.translate_into(None, cx))),
        );
        for code in targets(&self.list, chosen.as_deref()) {
            let id = SharedString::from(format!("translate-into-{code}"));
            let on = chosen.as_deref() == Some(code.as_str());
            choices = choices.child(
                button(id, t, (translator.name)(&code), weight(on)).on_press(
                    cx.listener(move |me, _, _, cx| me.translate_into(Some(code.clone()), cx)),
                ),
            );
        }
        let mut body = body
            .child(note(t, "Translate pages into"))
            .child(choices)
            .child(note(t, ON_DEVICE))
            .child(
                line().child(
                    button(
                        "translation-system-settings",
                        t,
                        "Translation Languages in System Settings…",
                        Weight::Quiet,
                    )
                    .on_press(move |_, _, _| (translator.open_settings)()),
                ),
            );
        let always = cx
            .try_global::<shell::AlwaysTranslated>()
            .map(|always| always.0.clone())
            .unwrap_or_default();
        if !always.is_empty() {
            body = body.child(note(t, "Always translated"));
            for (at, language) in always.iter().enumerate() {
                let gone = language.clone();
                body = body.child(
                    ruled(t).child(title((translator.name)(language))).child(
                        button(("always-translated-stop", at), t, "Stop", Weight::Plain)
                            .on_press(cx.listener(move |_, _, _, cx| stop_always(&gone, cx))),
                    ),
                );
            }
        }
        body.into_any_element()
    }

    fn translate_into(&mut self, code: Option<String>, cx: &mut Context<Self>) {
        let Some(translator) = cx.try_global::<Translator>().copied() else {
            return;
        };
        self.status = match (translator.choose)(code.as_deref()) {
            true => None,
            false => Some(concat!(
                env!("PRODUCT_TITLE"),
                " couldn’t keep that choice. Try again."
            )),
        };
        cx.refresh_windows();
        cx.notify();
    }
}

fn weight(on: bool) -> Weight {
    match on {
        true => Weight::Quiet,
        false => Weight::Plain,
    }
}

fn stop_always(language: &SharedString, cx: &mut App) {
    let mut always = (cx.try_global::<shell::AlwaysTranslated>())
        .map(|always| always.0.clone())
        .unwrap_or_default();
    always.retain(|each| each != language);
    if let Some(translator) = cx.try_global::<Translator>() {
        (translator.save_always)(&always);
    }
    log!("browser: always translate {language} off");
    cx.set_global(shell::AlwaysTranslated(always));
    cx.refresh_windows();
}

const UNAVAILABLE: &str = concat!(
    "On-device translation needs macOS 26 or later. ",
    env!("PRODUCT_TITLE"),
    " never sends a page to a server to translate it."
);
const ON_DEVICE: &str = concat!(
    "Pages translate on this Mac with Apple’s Translation and aren’t sent anywhere. If a language isn’t downloaded yet, ",
    env!("PRODUCT_TITLE"),
    " tells you and opens System Settings only when you ask. Use Original puts a page back."
);

impl Render for Languages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        self.name_common(cx);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(self.websites(t, cx))
            .child(self.translation(t, cx))
    }
}

#[cfg(test)]
mod tests;
