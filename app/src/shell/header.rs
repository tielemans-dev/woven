use crate::site_controls::Place;

const PLACEHOLDER_TEXT: &str = "Search or enter address";

use gpui::{
    Bounds, Context, DispatchPhase, Div, Hsla, MouseButton, MouseDownEvent, NavigationDirection,
    Pixels, Point, SharedString, Stateful, canvas, point, prelude::*, px, size,
};

use super::{
    Command, PLATE_INSET, SECONDARY, Shell, Translation, URL_BUTTON_INSET, URL_BUTTON_SIZE,
    URL_FIELD_HEIGHT, URL_FIELD_TOP, commands::BAR_COMMANDS, host, user_keys,
};
use crate::tooltip::{Anchor, Tip};

#[derive(Clone, Copy)]
pub(super) enum TipSide {
    Under,
}

use crate::passwords::Key;
use crate::tokens::shell::header::SITE_CONTROLS_END;
use crate::tokens::shell::header::URL_PLACEHOLDER;

impl Shell {
    pub(super) fn field_tab(&self) -> u64 {
        self.selected
    }

    pub(super) fn with_tooltip(
        &self,
        button: Stateful<Div>,
        command: Command,
        side: TipSide,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = button.on_hover(cx.listener(move |shell, hovered: &bool, window, cx| {
            shell.hover_button(command, side, *hovered, window.mouse_position(), cx)
        }));
        self.with_tip_frame(button, command, cx)
    }

    pub(super) fn with_tip_frame(
        &self,
        button: Stateful<Div>,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        button
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, _, _, cx| {
                    shell.tip_pressed.set(Some(command.name()));
                    shell.browser.tooltip(None, cx)
                }),
            )
            .child(self.button_frame(command.name()))
    }

    pub(super) fn button_frame(&self, key: &'static str) -> impl IntoElement + use<> {
        let frames = self.button_frames.clone();
        canvas(
            move |bounds, _, _| {
                frames.borrow_mut().insert(key, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    pub(super) fn hover_button(
        &self,
        command: Command,
        side: TipSide,
        hovered: bool,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let busy = self.dragging().is_some();
        let frame = self.button_frames.borrow().get(command.name()).copied();
        if self.tip_pressed.get() == Some(command.name()) {
            if frame.is_some_and(|frame| frame.contains(&pointer)) {
                return;
            }
            self.tip_pressed.set(None);
        }
        let tip = (hovered && !busy)
            .then(|| self.button_name(command))
            .flatten()
            .zip(frame)
            .map(|(name, frame)| {
                let keys = user_keys(cx)
                    .chips(command)
                    .into_iter()
                    .map(Into::into)
                    .collect();
                let anchor = match side {
                    TipSide::Under => Anchor::under(frame, self.viewport),
                };
                (
                    Tip {
                        text: name.into(),
                        keys,
                        detail: SharedString::default(),
                    },
                    anchor,
                )
            });
        self.hover_tip(tip, cx);
    }

    pub(super) fn button_name(&self, command: Command) -> Option<&'static str> {
        match command {
            Command::ToggleSidebar if self.sidebar_hidden => Some("Lock Sidebar"),
            Command::ToggleSidebar => Some("Hide Sidebar"),
            Command::ViewLibrary => Some("View Library"),
            Command::ViewDownloads => Some("View Downloads"),
            Command::TranslatePage
                if self.translations.get(&self.field_tab()) == Some(&Translation::Translated) =>
            {
                Some("Translated")
            }
            _ => (BAR_COMMANDS.iter())
                .find(|&&(_, each, _)| each == command)
                .map(|&(name, ..)| name),
        }
    }

    pub fn set_window_main(&mut self, main: bool, cx: &mut Context<Self>) {
        if self.window_main != main {
            self.window_main = main;
            cx.notify();
        }
    }

    pub(super) fn navigate_listener(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let MouseButton::Navigate(direction) = event.button else {
                        return;
                    };
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let back = direction == NavigationDirection::Back;
                    shell
                        .update(cx, |shell, cx| shell.navigate(back, window, cx))
                        .ok();
                });
            },
        )
        .absolute()
        .size_0()
    }

    pub(super) fn url_field_bounds(&self) -> Option<Bounds<Pixels>> {
        let docked = !self.page_fullscreen && !self.sidebar_hidden && self.sidebar_motion.is_none();
        (docked && self.library.is_none()).then(|| self.field_frame())
    }

    pub(super) fn field_frame(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.column_x() + PLATE_INSET), px(URL_FIELD_TOP)),
            size(px(self.field_width()), px(URL_FIELD_HEIGHT)),
        )
    }

    pub(super) fn field_width(&self) -> f32 {
        self.width() - 2. * PLATE_INSET
    }

    fn site_controls_end(&self) -> f32 {
        let (shown, overflow) = self.shown_actions();
        match shown + overflow as usize {
            0 => SITE_CONTROLS_END,
            places => URL_BUTTON_INSET + places as f32 * URL_BUTTON_SIZE,
        }
    }

    pub(super) fn site_controls(&mut self, cx: &mut Context<Self>) {
        if self.field_tab() == 0 {
            return;
        }
        let place = match self.url_field_bounds() {
            Some(field) => {
                let left = field.right() - px(self.site_controls_end() + URL_BUTTON_SIZE);
                let button = Bounds::new(
                    point(left, field.top() + px(URL_BUTTON_INSET)),
                    size(px(URL_BUTTON_SIZE), px(URL_BUTTON_SIZE)),
                );
                Place::Button { field, button }
            }
            None => Place::Corner(point(px(self.card_corner() + PLATE_INSET), px(PLATE_INSET))),
        };
        let extensions = self.site_controls_extensions();
        let profiles = self.site_controls_profiles();
        let tab = self.field_tab();
        let favicon = self.tabs.get(&tab).and_then(|tab| tab.favicon.clone());
        self.browser
            .site_controls(tab, place, self.viewport, favicon, extensions, profiles, cx);
    }

    pub(super) fn site_controls_profiles(&self) -> Option<crate::site_controls::Profiles> {
        if self.private || self.blank || self.little.is_some() || self.profiles.len() < 2 {
            return None;
        }
        let current = self.shown_space()?.profile;
        let name = (self.profiles.iter())
            .find(|(id, _)| *id == current)?
            .1
            .clone();
        let others = (self.profiles.iter())
            .filter(|(id, _)| *id != current)
            .map(|(id, name)| (*id, name.clone(), self.users_space_in(*id).is_some()))
            .collect();
        Some(crate::site_controls::Profiles { name, others })
    }

    fn users_space_in(&self, profile: u64) -> Option<u64> {
        (self.spaces.iter())
            .find(|space| space.profile == profile && space.agent.is_empty())
            .map(|space| space.id)
    }

    pub fn open_in_profile(&mut self, tab: u64, profile: u64, cx: &mut Context<Self>) {
        let url = self.page(tab).url.clone();
        let Some(space) = self.users_space_in(profile) else {
            return;
        };
        self.show_space(space, cx);
        self.browser.open_page(&url, cx);
    }

    pub fn switch_profile(&mut self, profile: u64, cx: &mut Context<Self>) {
        let Some(current) = self.personal_profile() else {
            return;
        };
        if self.one_space()
            || current == profile
            || !self.profiles.iter().any(|(id, _)| *id == profile)
        {
            return;
        }
        if let Some(space) = self.users_space_in(profile) {
            self.show_space(space, cx);
        } else {
            self.new_space_in_profile(profile, cx);
        }
    }

    pub fn new_space_in_profile(&mut self, profile: u64, cx: &mut Context<Self>) {
        self.new_space_from(None, Some(profile), cx);
    }

    pub(super) fn new_space(&mut self, cx: &mut Context<Self>) {
        self.new_space_from(None, None, cx)
    }

    fn new_space_from(&mut self, tab: Option<u64>, profile: Option<u64>, cx: &mut Context<Self>) {
        if self.one_space() {
            return;
        }
        let name = format!("Space {}", self.spaces.len() + 1);
        let shown = self.shown_space();
        let profile = profile.unwrap_or_else(|| shown.map_or(0, |space| space.profile));
        let after = shown
            .filter(|space| space.agent.is_empty())
            .map_or(0, |space| space.id);
        let space = self.browser.create_space(&name, profile, after, cx);
        log!("browser: create space {space} {name}");
        if let Some(tab) = tab {
            self.send_to_space(tab, space, false, cx);
        }
        self.show_space(space, cx);
    }

    pub(super) fn url_words(&self, tab: u64, url: &str, shown: f32) -> (SharedString, Hsla) {
        if tab == 0 {
            let mut color = self.palette.gray(URL_PLACEHOLDER);
            color.a *= shown;
            return (PLACEHOLDER_TEXT.into(), color);
        }
        let words = match self.extension_name(url) {
            Some(name) => name,
            None if crate::boards::id_in(url).is_some() => "Board".into(),
            None if self.page(tab).developer_mode => url.to_string().into(),
            None => host(url).to_string().into(),
        };
        (words, self.palette.text(SECONDARY).into())
    }

    pub fn set_key(&mut self, tab: u64, key: Option<Key>, cx: &mut Context<Self>) {
        let changed = match key {
            Some(key) => self.keys.insert(tab, key) != Some(key),
            None => self.keys.remove(&tab).is_some(),
        };
        if changed && tab == self.field_tab() {
            cx.notify();
        }
    }
}

pub(super) fn reload_glyph(loading: bool) -> &'static str {
    if loading {
        "icons/x.svg"
    } else {
        "icons/rotate-cw.svg"
    }
}

#[cfg(test)]
mod tests;
