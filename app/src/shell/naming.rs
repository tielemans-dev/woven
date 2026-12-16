use gpui::{App, Context, Focusable, SharedString, Window, prelude::*};

use super::{
    NEW_FOLDER, Naming, Renaming, Shell, field_opens,
    undo::{Prop, Value},
};
use crate::dialog::{Field, Question, Return, Tone};
use crate::text_input::TextInput;

const BOARD: &str = "Board";

impl Shell {
    fn ask_name(
        &mut self,
        naming: Naming,
        message: &'static str,
        text: SharedString,
        cx: &mut Context<Self>,
    ) {
        let question = Question {
            choice: None,
            icon: None,
            message: message.into(),
            detail: if naming == Naming::Window {
                "This name lasts until you close the window. Clear it to use the current tab or Space name again."
            } else { "" }.into(),
            list: Vec::new(),
            action: if naming == Naming::Window { "Save" } else { "Rename" }.into(),
            cancel: "Cancel".into(),
            tone: Tone::Accent,
            also: None,
            fields: vec![Field {
                placeholder: "Name".into(),
                text,
                secure: false,
                rows: None,
            }],
            check: None,
            on_return: Return::Action,
        };
        let shell = cx.weak_entity();
        self.browser.tell(
            question,
            Box::new(move |fields, cx| {
                if let [name] = &fields[..] {
                    _ = shell.update(cx, |shell, cx| {
                        shell.commit_name(naming, name.trim().to_owned(), cx)
                    });
                }
            }),
            cx,
        );
    }

    pub(super) fn name_window(&mut self, cx: &mut Context<Self>) {
        if self.offers(super::Command::NameWindow) {
            self.ask_name(
                Naming::Window,
                "Name Window",
                self.window_name.clone().unwrap_or_default(),
                cx,
            );
        }
    }

    pub(super) fn rename_space(&mut self, space: u64, cx: &mut Context<Self>) {
        if self.one_space() {
            return;
        }
        let Some(name) = self
            .spaces
            .iter()
            .find(|each| each.id == space)
            .map(|each| &each.name)
        else {
            return;
        };
        let name = name.clone();
        self.show_space(space, cx);
        self.set_library(false, cx);
        log!("browser: rename space {space}");
        if self.browser.woven_active() {
            return self.ask_name(Naming::Space(space), "Rename Space", name, cx);
        }
        let colors = Self::form_colors(cx);
        let name = cx.new(|cx| {
            TextInput::new("Space name", cx)
                .follows(colors)
                .with_text(name)
        });
        self.renaming = Some(Renaming {
            opened: field_opens(),
            naming: Naming::Space(space),
            name,
            in_library: false,
            _watches: Vec::new(),
        });
        self.dock(cx);
        self.take_keyboard(cx);
        self.focus_renaming = true;
        cx.notify();
    }

    pub fn preview_rename_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.spaces.first().map(|space| space.id) {
            self.rename_space_in_card(space, window, cx);
        }
    }

    pub(super) fn rename_space_in_card(
        &mut self,
        space: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self
            .spaces
            .iter()
            .find(|each| each.id == space)
            .map(|each| &each.name)
        else {
            return;
        };
        let name = name.clone();
        self.keep_name(window, cx);
        log!("browser: rename space {space} in library");
        let colors = Self::form_colors(cx);
        let name = cx.new(|cx| {
            TextInput::new("Space name", cx)
                .follows(colors)
                .with_text(name)
        });
        self.renaming = Some(Renaming {
            opened: field_opens(),
            naming: Naming::Space(space),
            name,
            in_library: true,
            _watches: Vec::new(),
        });
        self.take_keyboard(cx);
        self.focus_renaming = true;
        cx.notify();
    }

    pub(super) fn rename_tab(&mut self, tab: u64, cx: &mut Context<Self>) {
        let (naming, placeholder, text) = match self.split_of(tab) {
            Some((tabs, look)) => (Naming::Split(tabs[0]), "Split View", look.name),
            None => (Naming::Tab(tab), "Tab name", self.title(tab)),
        };
        match naming {
            Naming::Split(first) => log!("browser: rename split {first}"),
            _ => log!("browser: rename tab {tab}"),
        }
        if self.browser.woven_active() {
            let title = match naming {
                Naming::Split(_) => "Rename Split View",
                _ => "Rename Tab",
            };
            return self.ask_name(naming, title, text, cx);
        }
        let colors = Self::form_colors(cx);
        let name = cx.new(|cx| {
            TextInput::new(placeholder, cx)
                .follows(colors)
                .with_text(text)
        });
        self.renaming = Some(Renaming {
            opened: field_opens(),
            naming,
            name,
            in_library: false,
            _watches: Vec::new(),
        });
        self.dock(cx);
        self.take_keyboard(cx);
        self.focus_renaming = true;
        cx.notify();
    }

    pub(super) fn name_folder(&mut self, folder: u64, name: SharedString, cx: &mut Context<Self>) {
        if self.browser.woven_active() {
            return self.ask_name(Naming::Folder(folder), "Rename Folder", name, cx);
        }
        let colors = Self::form_colors(cx);
        let name = cx.new(|cx| {
            TextInput::new("Folder name", cx)
                .follows(colors)
                .with_text(name)
        });
        self.renaming = Some(Renaming {
            opened: field_opens(),
            naming: Naming::Folder(folder),
            name,
            in_library: false,
            _watches: Vec::new(),
        });
        self.dock(cx);
        self.take_keyboard(cx);
        self.focus_renaming = true;
        cx.notify();
    }

    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {
        let name = SharedString::from(NEW_FOLDER);
        let folder = self
            .browser
            .create_folder(self.space, &name, 0, usize::MAX, cx);
        if folder != 0 {
            self.name_folder(folder, name, cx);
        }
    }

    pub(super) fn new_board(&mut self, cx: &mut Context<Self>) {
        self.new_board_with(crate::boards::new_id(), None, cx);
    }

    pub fn new_board_with(&mut self, id: String, capture: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let opened = Box::new(move |tab, cx: &mut App| {
            shell.update(cx, |shell, cx| shell.name_board(tab, cx)).ok();
        });
        self.browser.new_board(self.space, id, capture, opened, cx);
    }

    pub(super) fn name_board(&mut self, tab: u64, cx: &mut Context<Self>) {
        log!("browser: name board {tab}");
        if self.browser.woven_active() {
            return self.ask_name(Naming::Tab(tab), "Rename Board", BOARD.into(), cx);
        }
        let colors = Self::form_colors(cx);
        let name = cx.new(|cx| {
            TextInput::new("Board name", cx)
                .follows(colors)
                .with_text(BOARD.into())
        });
        self.renaming = Some(Renaming {
            opened: field_opens(),
            naming: Naming::Tab(tab),
            name,
            in_library: false,
            _watches: Vec::new(),
        });
        self.board_named = Some(tab);
        self.set_library(false, cx);
        self.dock(cx);
        self.take_keyboard(cx);
        self.focus_renaming = true;
        cx.notify();
    }

    pub(super) fn keep_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else {
            return;
        };
        let name = renaming.name.read(cx).text().trim().to_string();
        self.commit_name(renaming.naming, name, cx);
        self.leave_name(&renaming, window, cx);
    }

    fn commit_name(&mut self, naming: Naming, name: String, cx: &mut Context<Self>) {
        match naming {
            Naming::Window => {
                if !self.offers(super::Command::NameWindow) {
                    return;
                }
                let name: String = name
                    .chars()
                    .filter(|c| !c.is_control() && !crate::agents::snapshots::hidden(*c))
                    .take(96)
                    .collect();
                let name = name.trim();
                self.window_name = (!name.is_empty()).then(|| name.to_owned().into());
                self.update_title(cx);
            }
            Naming::Space(space) if !name.is_empty() => {
                self.change(Prop::SpaceName(space), Value::Text(name), cx)
            }
            Naming::Space(_) => {}
            Naming::Tab(tab) if *name == *self.title(tab) => {}
            Naming::Tab(tab) => self.change(Prop::TabName(tab), Value::Text(name), cx),
            Naming::Split(tab) => self.change(Prop::SplitName(tab), Value::Text(name), cx),
            Naming::Folder(folder) if !name.is_empty() => {
                self.change(Prop::FolderName(folder), Value::Text(name), cx)
            }
            Naming::Folder(_) => {}
        }
    }

    pub(super) fn name_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = &self.renaming else {
            return;
        };
        let empty = renaming.name.read(cx).text().trim().is_empty();
        log!("browser: name field left");
        match renaming.naming {
            _ if empty => self.cancel_name(window, cx),
            _ => self.keep_name(window, cx),
        }
    }

    pub fn keyboard_left(
        &mut self,
        opened: u64,
        to_page: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let renaming = self.renaming.as_ref();
        if renaming.is_some_and(|renaming| renaming.opened > opened) {
            log!("browser: field opened after the page's press stays");
            return;
        }
        if !renaming.is_some_and(|renaming| renaming.name.read(cx).menu_shown()) {
            if renaming.is_some() {
                log!("browser: field lost the keyboard to the page");
            }
            self.name_left(window, cx)
        }
        if to_page {
            self.page_took_keyboard(window, cx);
        }
    }

    pub(super) fn cancel_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(renaming) = self.renaming.take() {
            log!("browser: rename cancelled");
            self.leave_name(&renaming, window, cx);
        }
    }

    fn leave_name(&mut self, renaming: &Renaming, window: &mut Window, cx: &mut Context<Self>) {
        let keys = renaming.name.focus_handle(cx).is_focused(window);
        let taken = !keys && window.focused(cx).is_some();
        match renaming.naming {
            _ if taken => log!("browser: field left the keyboard where it went"),
            Naming::Tab(tab) if self.board_named.take() == Some(tab) => {
                window.focus(&self.focus_handle, cx);
                if keys && tab == self.selected {
                    log!("browser: board {tab} has the keyboard");
                    self.browser.focus_page(cx);
                }
            }
            _ => window.focus(&self.focus_handle, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod folder_tests;

#[cfg(test)]
mod leave_tests;

#[cfg(test)]
mod split_tests;
