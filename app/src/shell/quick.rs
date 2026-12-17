use super::{MenuEntry, Shell};
use crate::agents;
use gpui::{App, AppContext, Context, Global, Pixels, Point, WeakEntity};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::{rc::Rc, time::Duration};
use url::Url;

type Error = &'static str;
const BAD: Error = "Add a short name and a template with a supported placeholder.";
const TARGET: Error = "Use a fixed HTTPS site with {text} or {code} in its path or query.";
const STALE: Error = "The page or shortcut changed. Select again.";
const BLOCKED: Error = "Select on a regular web page, outside protected sites and form fields.";
const EMPTY: Error = "No readable text in that selection.";
pub(crate) const MAX: usize = 8;
pub(crate) const MODIFIERS: [&str; 5] = ["Off", "Option", "Shift", "Control", "Command"];

pub(crate) fn recognition_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::recognition::available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        cfg!(target_os = "macos")
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Kind {
    Prompt,
    Url,
    Copy,
}
impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Prompt => "Prompt",
            Self::Url => "Open URL",
            Self::Copy => "Copy",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Shortcut {
    pub name: String,
    pub kind: Kind,
    pub template: String,
}

impl Shortcut {
    fn new(name: &str, kind: Kind, template: &str) -> Self {
        Self {
            name: name.into(),
            kind,
            template: template.into(),
        }
    }
    fn image(&self) -> bool {
        self.template.contains("{image}")
    }
    pub(crate) fn text(&self) -> bool {
        self.template.contains("{text}") || self.template.contains("{code}")
    }
    fn validate(&self, region: bool) -> Result<(), Error> {
        let s = &self.template;
        if self.name.trim().is_empty()
            || self.name.chars().count() > 30
            || self.name.chars().any(char::is_control)
            || s.len() > 4096
            || s.contains('\0')
            || (!self.image() && !self.text())
            || s.replace("{image}", "")
                .replace("{text}", "")
                .replace("{code}", "")
                .contains(['{', '}'])
            || s.matches('{').count() > 8
        {
            return Err(BAD);
        }
        if !region && (self.image() || s.contains("{code}")) {
            return Err("Use only {text} for a text shortcut.");
        }
        if self.image() && self.kind != Kind::Prompt {
            return Err("Images can only be attached to a prompt.");
        }
        if self.kind == Kind::Url {
            let tail = s.strip_prefix("https://").ok_or(TARGET)?;
            let front = tail.split(['/', '?']).next().ok_or(TARGET)?;
            if front.is_empty()
                || front.contains(['{', '}', '@', '#', '%'])
                || s.contains(['\\', '#'])
                || s.chars().any(char::is_whitespace)
            {
                return Err(TARGET);
            }
            self.destination("test")?;
        }
        Ok(())
    }
    fn apply(&self, text: &str, code: &str, image: &str) -> String {
        let mut rest = self.template.as_str();
        let mut value = String::new();
        while let Some((before, tail)) = rest.split_once('{') {
            value.push_str(before);
            let Some((token, tail)) = tail.split_once('}') else {
                break;
            };
            value.push_str(match token {
                "text" => text,
                "code" => code,
                "image" => image,
                _ => "",
            });
            rest = tail;
        }
        value.push_str(rest);
        value
    }
    fn destination(&self, text: &str) -> Result<Url, Error> {
        if text.len() > 8000 {
            return Err("The selected text is too long for a URL.");
        }
        let encoded: String = url::form_urlencoded::byte_serialize(text.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        let s = self.apply(&encoded, &encoded, "");
        if s.len() > 8192 {
            return Err("The selected text is too long for a URL.");
        }
        let u = Url::parse(&s).map_err(|_| TARGET)?;
        let base = Url::parse(&self.apply("x", "x", "")).map_err(|_| TARGET)?;
        if u.scheme() != "https"
            || u.host_str().is_none()
            || u.username() != ""
            || u.password().is_some()
            || u.origin() != base.origin()
        {
            return Err(TARGET);
        }
        Ok(u)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Choices {
    pub enabled: bool,
    pub shortcuts: Vec<Shortcut>,
}
impl Choices {
    pub fn defaults(region: bool) -> Self {
        use Kind::*;
        Self {
            enabled: false,
            shortcuts: if region {
                vec![
                    Shortcut::new("Copy code", Copy, "{code}"),
                    Shortcut::new(
                        "Search image",
                        Prompt,
                        "Identify what’s shown in {image} and suggest a search for it.",
                    ),
                ]
            } else {
                vec![
                    Shortcut::new("Summarize", Prompt, "Summarize {text}."),
                    Shortcut::new("Translate", Prompt, "Translate {text} into my language."),
                ]
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preferences {
    pub(crate) text: Choices,
    pub(crate) area: Choices,
    pub(crate) modifier: u8,
}
impl Global for Preferences {}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            text: Choices::defaults(false),
            area: Choices::defaults(true),
            modifier: 0,
        }
    }
}
impl Preferences {
    pub fn watcher(&self) -> (bool, u8) {
        (
            self.text.enabled,
            if self.area.enabled { self.modifier } else { 0 },
        )
    }
    pub(crate) fn list(&self, region: bool) -> &Choices {
        if region { &self.area } else { &self.text }
    }
    pub(crate) fn list_mut(&mut self, region: bool) -> &mut Choices {
        if region {
            &mut self.area
        } else {
            &mut self.text
        }
    }
    fn validate(&self) -> Result<(), Error> {
        if self.modifier as usize >= MODIFIERS.len() {
            return Err(BAD);
        }
        for region in [false, true] {
            let choices = self.list(region);
            if choices.shortcuts.len() > MAX {
                return Err("Up to eight actions fit in each menu.");
            }
            if choices.enabled && choices.shortcuts.is_empty() {
                return Err("Add an action before turning this on.");
            }
            for (i, s) in choices.shortcuts.iter().enumerate() {
                s.validate(region)?;
                if choices.shortcuts[..i]
                    .iter()
                    .any(|a| a.name.eq_ignore_ascii_case(&s.name))
                {
                    return Err("Use a different shortcut name.");
                }
            }
        }
        Ok(())
    }
    fn path() -> PathBuf {
        std::path::Path::new(&crate::profile_dir()).join("SelectionActions")
    }
    pub fn load() -> Self {
        let path = Self::path();
        if std::fs::metadata(&path).is_ok_and(|m| m.len() <= 1024 * 256)
            && let Ok(bytes) = std::fs::read(path)
            && let Ok(data) = serde_json::from_slice::<Self>(&bytes)
            && data.validate().is_ok()
        {
            return data;
        }
        Self::default()
    }
    pub(crate) fn save(&self, cx: &mut App) -> Result<(), Error> {
        self.validate()?;
        let data = serde_json::to_vec(self).map_err(|_| BAD)?;
        agents::clients::write_private(&Self::path(), &data)
            .map_err(|_| "Couldn’t save your selection actions.")?;
        cx.set_global(self.clone());
        Ok(())
    }
}

pub(super) fn report(error: Error, cx: &mut App) {
    cx.defer(move |cx| crate::toast::show(error, None, Duration::from_secs(4), cx));
}

pub struct SelectedTranslation {
    pub from: gpui::SharedString,
    pub to: gpui::SharedString,
    pub language: gpui::SharedString,
    pub text: String,
}

pub(super) fn can_share(text: &str) -> bool {
    super::ask::check_selection(text).is_ok()
}

fn find_query(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 4096 || !can_share(text) {
        return None;
    }
    Some(text.replace(['\r', '\n', '\t'], " "))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SelectionPage {
    space: u64,
    profile: u64,
    tab: u64,
    revision: u64,
}

impl SelectionPage {
    pub fn tab(self) -> u64 {
        self.tab
    }
}
impl Shell {
    pub fn selection_page(&self, cx: &App) -> Option<SelectionPage> {
        let tab = self.selected;
        let info = self.tabs.get(&tab)?;
        let page = &info.page;
        if self.private
            || self.new_tab
            || page.loading
            || page.unloaded
            || page.system_engine
            || !self.browser.space_agent(self.space).is_empty()
            || !agents::global(cx)?.read(cx).allows_selection(
                tab,
                self.space,
                &page.url,
                &self.browser.pinned_url(tab),
            )
        {
            return None;
        }
        Some(SelectionPage {
            space: self.space,
            profile: self.personal_profile()?,
            tab,
            revision: info.revision,
        })
    }
    pub fn can_find_selection(&self, cx: &App) -> bool {
        self.selection_page(cx).is_some()
    }

    pub fn find_selection_text(&self, cx: &App) -> Option<String> {
        self.selection_page(cx)?;
        find_query(&self.browser.selected_text()?)
    }

    pub(super) fn selected_text_actions(
        &self,
        page: SelectionPage,
        text: &str,
        cx: &App,
    ) -> Option<Selection> {
        let choices = &cx.try_global::<Preferences>()?.text;
        if !choices.enabled || text.trim().is_empty() || text.len() > 65536 {
            return None;
        }
        Some(Selection {
            page,
            text: text.to_owned(),
            choices: choices.clone(),
        })
    }

    pub fn selection_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.menu_open {
            return;
        }
        let Some(page) = self.selection_page(cx) else {
            return;
        };
        let Some(text) = self.browser.selected_text().filter(|s| can_share(s)) else {
            return;
        };
        let Some(selection) = self.selected_text_actions(page, &text, cx) else {
            return;
        };
        let items = selection
            .choices
            .shortcuts
            .iter()
            .map(|s| MenuEntry::named(s.name.clone(), true))
            .collect();
        self.context_menu_in(
            items,
            at,
            false,
            Box::new(move |chosen, me, cx| {
                if let Some(i) = chosen {
                    selection.run(i, me, cx);
                }
            }),
            cx,
        );
    }
    pub fn lasso(&self, cx: &mut Context<Self>) -> Result<(), Error> {
        let mut choices = cx
            .try_global::<Preferences>()
            .map(|p| &p.area)
            .filter(|m| m.enabled)
            .cloned()
            .ok_or("Turn on Lasso in Settings first.")?;
        if !recognition_available() {
            choices.shortcuts.retain(|action| !action.text());
            if choices.shortcuts.is_empty() {
                return Err(
                    "Add a prompt using {image}, or install Tesseract with English data and restart.",
                );
            }
        }
        let page = self.selection_page(cx).ok_or(BLOCKED)?;
        let (frame, radius) = self.pane_frame(page.tab).ok_or(BLOCKED)?;
        cancel(cx);
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(shell) = owner.upgrade() else { return };
            let shell = shell.read(cx);
            if shell.selection_page(cx) != Some(page)
                || shell.pane_frame(page.tab) != Some((frame, radius))
                || cx
                    .try_global::<Preferences>()
                    .is_none_or(|prefs| !prefs.area.enabled)
            {
                return report(STALE, cx);
            }
            let browser = shell.browser.clone();
            let look = shell.menu_look();
            let history = agents::global(cx).and_then(|a| a.read(cx).ocr_permit(page.tab, cx));
            let region = Region {
                page,
                owner,
                choices,
                recognize: browser.recognize_text(),
                history,
            };
            browser.lasso(page.tab, frame, radius, region, look, cx);
        });
        Ok(())
    }
    pub fn lasso_hotkey(&self, cx: &mut Context<Self>) {
        if let Err(why) = self.lasso(cx) {
            report(why, cx);
        }
    }
    fn execute_shortcut(
        &mut self,
        page: SelectionPage,
        action: Shortcut,
        text: String,
        png: Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let region = png.is_some();
        let valid = move |page: &SelectionPage, action: &Shortcut, me: &Shell, cx: &App| {
            me.selection_page(cx).as_ref() == Some(page)
                && cx.try_global::<Preferences>().is_some_and(|p| {
                    p.list(region).enabled && p.list(region).shortcuts.contains(action)
                })
        };
        if !valid(&page, &action, self, cx) {
            return Err(STALE);
        }
        if action.text() && (text.trim().is_empty() || text.len() > 65536) {
            return Err(EMPTY);
        }
        if action.kind != Kind::Copy && action.text() && !can_share(&text) {
            return Err(BLOCKED);
        }
        match action.kind {
            Kind::Copy => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    action.apply(&text, &text, ""),
                ));
                report("Copied selection.", cx);
            }
            Kind::Url => {
                let url = action.destination(&text)?;
                let dest = url.origin().ascii_serialization();
                let owner = cx.weak_entity();
                self.browser.confirm(format!("Share selected text with {dest}?"),
                    format!("{} will put the selection in a new tab’s address. The site and browser history can retain it.",action.name),
                    "Open",Box::new(move|cx|{
                        _=owner.update(cx,|me,cx|{
                            if valid(&page,&action,me,cx){me.browser.open_at(&[url.to_string()],false,0,0,cx);}
                            else{report(STALE,cx);}
                        });
                    }),cx);
            }
            Kind::Prompt => {
                let prompt = action.apply(
                    "the selected text",
                    "the selected code",
                    "the selected image",
                );
                let image = if action.image() { png } else { None };
                self.task_from_selection(prompt, text, image, cx)?;
            }
        }
        Ok(())
    }
}

pub(super) struct Selection {
    page: SelectionPage,
    text: String,
    pub(super) choices: Choices,
}
impl Selection {
    pub(super) fn run(self, i: usize, me: &mut Shell, cx: &mut Context<Shell>) {
        let Some(action) = self.choices.shortcuts.get(i) else {
            return;
        };
        if let Err(why) = me.execute_shortcut(self.page, action.clone(), self.text, None, cx) {
            report(why, cx);
        }
    }
}

const READING: &str = "Reading selected text…";
struct Reading(Rc<()>);
impl Global for Reading {}
fn current(token: &Rc<()>, cx: &App) -> bool {
    cx.try_global::<Reading>()
        .is_some_and(|job| Rc::ptr_eq(&job.0, token))
}
pub(crate) fn cancel(cx: &mut App) {
    if cx.has_global::<Reading>() {
        cx.remove_global::<Reading>();
        crate::toast::hide(READING, cx);
    }
}
pub type Recognize = fn(&[u8], bool) -> Option<String>;
pub struct Region {
    page: SelectionPage,
    owner: WeakEntity<Shell>,
    choices: Choices,
    recognize: Recognize,
    history: Option<agents::timeline::OcrPermit>,
}
impl Region {
    pub(crate) fn count(&self) -> usize {
        self.choices.shortcuts.len() + usize::from(self.history.is_some())
    }
    pub(crate) fn label(&self, i: usize) -> Option<&str> {
        if i == self.choices.shortcuts.len() && self.history.is_some() {
            return Some("Review text for timeline…");
        }
        self.choices.shortcuts.get(i).map(|s| s.name.as_str())
    }
    pub(crate) fn apply(self, i: usize, png: Vec<u8>, cx: &mut App) {
        if i >= self.count() {
            return;
        }
        let action = self.choices.shortcuts.get(i).cloned();
        let owner = self.owner;
        let recognize = self.recognize;
        let page = self.page;
        if action.is_none()
            && !self
                .history
                .as_ref()
                .is_some_and(|key| ocr_current(&owner, page, key, cx))
        {
            report(STALE, cx);
            return;
        }
        let token = Rc::new(());
        cx.set_global(Reading(token.clone()));
        let needs_text = action.as_ref().is_none_or(Shortcut::text);
        if needs_text {
            let delay = cx.background_executor().timer(Duration::from_millis(450));
            let handle = token.clone();
            cx.spawn(async move |cx| {
                delay.await;
                _ = cx.update(|cx| {
                    if !current(&handle, cx) {
                        return;
                    }
                    let button = crate::toast::Button {
                        label: crate::toast::Label::Text("Cancel".into()),
                        name: "cancel-selection",
                        run: Rc::new(move |_, cx| {
                            if current(&handle, cx) {
                                cancel(cx);
                            }
                        }),
                    };
                    crate::toast::show_with_buttons(
                        READING,
                        vec![button],
                        Duration::from_secs(60),
                        cx,
                    );
                });
            })
            .detach();
        }
        let read = cx.background_spawn(async move {
            let code = action
                .as_ref()
                .is_some_and(|a| a.template.contains("{code}"));
            let text = if needs_text {
                recognize(&png, code).unwrap_or_default()
            } else {
                String::new()
            };
            (action.map(|a| (a, png)), text)
        });
        cx.spawn(async move |cx| {
            let (shortcut, text) = read.await;
            if !cx.update(|cx| {
                if !current(&token, cx) {
                    return false;
                }
                cancel(cx);
                true
            }) {
                return;
            }
            if let Some((action, png)) = shortcut {
                _ = owner.update(cx, |me, cx| {
                    if let Err(why) = me.execute_shortcut(page, action, text, Some(png), cx) {
                        report(why, cx)
                    }
                });
            } else if let Some(key) = self.history {
                cx.update(|cx| {
                    let text = text.trim();
                    if !ocr_current(&owner, page, &key, cx) {
                        return report(STALE, cx);
                    }
                    if let Err(why) = agents::timeline::OcrPermit::check_text(text) {
                        return report(why, cx);
                    }
                    if let Some(shell) = owner.upgrade() {
                        shell.update(cx, |me, cx| me.browser.context_settings(cx));
                        crate::woven2_settings::review_ocr(owner, page, key, text.into(), cx);
                    }
                });
            }
        })
        .detach();
    }
}

pub(crate) fn ocr_current(
    owner: &WeakEntity<Shell>,
    page: SelectionPage,
    key: &agents::timeline::OcrPermit,
    cx: &App,
) -> bool {
    cx.try_global::<Preferences>()
        .is_some_and(|p| p.area.enabled)
        && owner
            .upgrade()
            .is_some_and(|s| s.read(cx).selection_page(cx) == Some(page))
        && agents::global(cx).is_some_and(|a| a.read(cx).check_ocr(key, cx).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn find_takes_only_bounded_visible_text() {
        assert_eq!(find_query("  花\n咲く "), Some("花 咲く".into()));
        assert_eq!(find_query("study  guide"), Some("study  guide".into()));
        for invalid in [
            "",
            "  ",
            "user\u{202e}name",
            "a\0b",
            "password=not-a-real-password",
            "Authorization: Bearer synthetic",
            &"x".repeat(4097),
        ] {
            assert_eq!(find_query(invalid), None);
        }
    }
    #[test]
    fn sharing_checks_the_whole_selection_before_offering_external_actions() {
        assert!(can_share("Mars et Jupiter\n火星と木星"));
        for text in [
            "Your verification code is 482913",
            "Notes\nPasscode: 824132",
            "https://example.test/?reset=not-real",
            "word\u{202e}next",
            "Card 4111 1111 1111 1111",
            "Authorization: Bearer synthetic",
            &"x".repeat(65537),
        ] {
            assert!(!can_share(text));
            assert_eq!(find_query(text), None);
        }
    }

    #[test]
    fn text_does_not_change_the_url_origin_or_query_shape() {
        let mut s = Shortcut::new("Lookup", Kind::Url, "https://search.example/?q={text}");
        assert_eq!(s.validate(false), Ok(()));
        let url = s.destination("a/ &x=2#y%{code}").unwrap();
        assert_eq!(
            url.query_pairs().collect::<Vec<_>>(),
            [("q".into(), "a/ &x=2#y%{code}".into())]
        );
        for bad in [
            "https://{text}/",
            "https://user@site.test/?q={text}",
            "http://site.test/{text}",
            "https://site.test/{image}",
            "https://site.test/#{text}",
            "https://foo\\bar.test/{code}",
            "javascript:{text}",
        ] {
            s.template = bad.into();
            assert!(s.validate(true).is_err(), "{bad}");
        }
    }
    #[test]
    fn text_and_image_actions_have_distinct_inputs() {
        let mut s = Shortcut::new("Copy code", Kind::Copy, "{code}");
        assert_eq!(s.validate(true), Ok(()));
        assert!(s.validate(false).is_err());
        s.template = "{image}".into();
        assert!(s.validate(true).is_err());
        s.kind = Kind::Prompt;
        assert_eq!(s.validate(true), Ok(()));
        assert!(s.validate(false).is_err());
        s.template = "{text} {code}".into();
        assert_eq!(s.apply("{code}", "ok", ""), "{code} ok");
        s.template = "{anything}".into();
        assert!(s.validate(true).is_err());
    }
    #[test]
    fn invalid_or_empty_actions_do_not_register_a_listener() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.watcher(), (false, 0));
        assert_eq!(prefs.validate(), Ok(()));
        prefs.area.enabled = true;
        prefs.modifier = 3;
        assert_eq!(prefs.watcher(), (false, 3));
        prefs.area.shortcuts.clear();
        assert!(prefs.validate().is_err());
        prefs.area.enabled = false;
        assert_eq!(prefs.watcher(), (false, 0));
    }
}
