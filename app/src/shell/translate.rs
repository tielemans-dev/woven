use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, KeyBinding, SharedString, actions};

use super::{KEY_CONTEXT, Shell, commands::Command};

actions!(translate, [CloseCard]);

const NOTICE_TIME: Duration = Duration::from_millis(6000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Translation {
    Translating,
    Translated,
    Missing,
    Failed,
}

pub(super) fn escape_binding() -> KeyBinding {
    KeyBinding::new("escape", CloseCard, Some(KEY_CONTEXT))
}

pub(super) fn bind(cx: &mut gpui::App) {
    cx.bind_keys([escape_binding()]);
    cx.on_action(|_: &CloseCard, cx| {
        let shell = super::commands::key_shell(cx);
        let closed = shell.and_then(|shell| {
            shell
                .update(cx, |shell, cx| {
                    shell.close_translate_card(cx) || shell.close_portrait_card(cx)
                })
                .ok()
        });
        if !closed.unwrap_or(false) {
            cx.propagate();
        }
    });
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlwaysTranslated(pub Vec<SharedString>);

impl gpui::Global for AlwaysTranslated {}

fn primary(language: &str) -> String {
    let primary = language.split(['-', '_']).next().unwrap_or_default();
    primary.to_ascii_lowercase()
}

fn always(language: &str, cx: &gpui::App) -> bool {
    let primary = primary(language);
    (cx.try_global::<AlwaysTranslated>())
        .is_some_and(|always| always.0.iter().any(|each| each.as_ref() == primary))
}

impl Shell {
    pub fn set_page_language(&mut self, tab: u64, language: &str, cx: &mut Context<Self>) {
        let changed = match language.is_empty() {
            true => self.page_languages.remove(&tab).is_some(),
            false => {
                self.page_languages
                    .insert(tab, language.to_owned().into())
                    .as_deref()
                    != Some(language)
            }
        };
        let forgot = self.translations.remove(&tab).is_some();
        if self.translate_card == Some(tab) {
            self.translate_card = None;
        }
        if always(language, cx) {
            self.translate_tab(tab, cx);
        }
        if (changed || forgot) && tab == self.field_tab() {
            cx.notify();
        }
    }

    pub fn set_translation(&mut self, tab: u64, translation: Translation, cx: &mut Context<Self>) {
        if self.translations.get(&tab) != Some(&Translation::Translating) {
            return;
        }
        self.translations.insert(tab, translation);
        match translation {
            Translation::Translated => {
                if self.translate_card == Some(tab) {
                    self.translate_card = None;
                }
            }
            Translation::Missing | Translation::Failed => {
                self.translation_notice(tab, translation, cx)
            }
            Translation::Translating => {}
        }
        if tab == self.field_tab() {
            cx.notify();
        }
    }

    fn translation_notice(&mut self, tab: u64, translation: Translation, cx: &mut Context<Self>) {
        if tab != self.field_tab() {
            return;
        }
        let Some((from, to)) = self.translatable(tab) else {
            return;
        };
        let (from, to) = (
            self.browser.language_name(&from),
            self.browser.language_name(&to),
        );
        let shell = cx.entity().downgrade();
        let revision = self.tabs.get(&tab).map(|entry| entry.revision);
        let (text, button, run): (String, _, Rc<dyn Fn(&mut gpui::App)>) = match translation {
            Translation::Missing => {
                let browser = self.browser.clone();
                (
                    format!("{from} to {to} isn’t on this Mac yet. The page is unchanged."),
                    ("Get Languages…", "get translation languages"),
                    Rc::new(move |cx| browser.translation_settings(cx)),
                )
            }
            _ => (
                format!("Couldn’t translate {from} to {to}. The page is unchanged."),
                ("Try Again", "translate again"),
                Rc::new(move |cx| {
                    shell
                        .update(cx, |shell, cx| {
                            if shell.field_tab() == tab
                                && shell.tabs.get(&tab).map(|entry| entry.revision) == revision
                                && shell.translations.get(&tab) == Some(&Translation::Failed)
                            {
                                shell.translate_tab(tab, cx);
                            }
                        })
                        .ok();
                }),
            ),
        };
        self.browser
            .toast_button(&text, button, run, NOTICE_TIME, cx);
    }

    fn translatable(&self, tab: u64) -> Option<(SharedString, SharedString)> {
        let from = self.page_languages.get(&tab)?;
        let to = self.browser.translation_target()?;
        let space = self.spot_of(tab).map_or(self.space, |spot| spot.space);
        let agents = !self.browser.space_agent(space).is_empty();
        let known = !from.is_empty() && from.as_ref() != "und";
        let foreign = primary(from) != primary(&to) && !self.browser.reads_language(&primary(from));
        (tab != 0 && known && !agents && foreign).then(|| (from.clone(), to))
    }

    pub fn selection_languages(&self, tab: u64) -> Option<(SharedString, SharedString)> {
        if self.selected != tab
            || matches!(
                self.translations.get(&tab),
                Some(Translation::Translated | Translation::Translating)
            )
        {
            return None;
        }
        self.translatable(tab)
    }

    pub(super) fn translate_page(&mut self, cx: &mut Context<Self>) {
        self.translate_tab(self.field_tab(), cx);
    }

    fn translate_tab(&mut self, tab: u64, cx: &mut Context<Self>) {
        let Some((from, to)) = self.translatable(tab) else {
            return;
        };
        if let Some(Translation::Translating | Translation::Translated) =
            self.translations.get(&tab)
        {
            return;
        }
        self.translations.insert(tab, Translation::Translating);
        self.browser.translate(tab, &from, &to, cx);
        cx.notify();
    }

    pub(super) fn use_original(&mut self, cx: &mut Context<Self>) {
        self.use_original_of(self.field_tab(), cx);
    }

    pub(super) fn translate_row(&self, tab: u64) -> Option<SharedString> {
        match self.translations.get(&tab) {
            Some(Translation::Translated | Translation::Translating) => Some("Use Original".into()),
            _ => {
                let (_, to) = self.translatable(tab)?;
                Some(format!("Translate to {}", self.browser.language_name(&to)).into())
            }
        }
    }

    pub(super) fn run_translate_row(&mut self, tab: u64, cx: &mut Context<Self>) {
        match self.translations.get(&tab) {
            Some(Translation::Translated | Translation::Translating) => {
                self.use_original_of(tab, cx)
            }
            _ => self.translate_tab(tab, cx),
        }
    }

    fn use_original_of(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.translations.remove(&tab).is_none() {
            return;
        }
        if self.translate_card == Some(tab) {
            self.translate_card = None;
        }
        self.browser.use_original(tab, cx);
        cx.notify();
    }

    pub(super) fn offers_translation(&self, command: Command) -> bool {
        let tab = self.field_tab();
        let shown = self.translations.get(&tab);
        match command {
            Command::TranslatePage => {
                self.translatable(tab).is_some()
                    && !matches!(
                        shown,
                        Some(Translation::Translated | Translation::Translating)
                    )
            }
            Command::UseOriginal => {
                matches!(
                    shown,
                    Some(Translation::Translated | Translation::Translating)
                )
            }
            _ => false,
        }
    }

    pub(super) fn close_translate_card(&mut self, cx: &mut Context<Self>) -> bool {
        if self.translate_card.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests;
