use std::sync::Arc;

use crate::tokens::shell::NAV;
use crate::tokens::shell::NAV_HOVERED;
use gpui::{
    Action, AnyElement, App, Bounds, Context, FontWeight, Image, Keystroke, MenuItem, MouseButton,
    MouseDownEvent, Pixels, Point, SharedString, div, img, point, prelude::*, px, rgb, rgba, size,
    svg,
};

use crate::site_controls;

use super::{
    Command, MenuAction, MenuEntry, NAV_RADIUS, NAV_SIZE, PLATE_INSET, PRESSED, Shell,
    URL_BUTTON_GLYPH, URL_BUTTON_INSET, URL_BUTTON_SIZE, URL_FIELD_TEXT_X, UserKeys, user_keys,
    written_as,
};

use crate::tokens::shell::extensions::ACTION_DIMMED;
use crate::tokens::shell::extensions::ACTION_ICON;
use crate::tokens::shell::extensions::BADGE_COLOR;
use crate::tokens::shell::extensions::BADGE_HEIGHT;
use crate::tokens::shell::extensions::BADGE_RADIUS;
use crate::tokens::shell::extensions::BADGE_TEXT;
use crate::tokens::shell::extensions::BADGE_TEXT_COLOR;
use crate::tokens::shell::extensions::HOST_ROOM;

#[derive(Clone, PartialEq, Debug)]
pub struct Extension {
    pub id: SharedString,
    pub name: SharedString,
    pub enabled: bool,
    pub pinned: bool,
    pub options: SharedString,
    pub commands: Vec<ExtensionCommand>,
    pub removable: bool,
    pub incognito: bool,
    pub crashed: bool,
}

impl Extension {
    pub fn runs(&self, private: bool) -> bool {
        self.enabled && (self.incognito || !private)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExtensionStatus {
    Missing,
    Disabled,
    Crashed,
    Enabled,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ExtensionCommand {
    pub name: SharedString,
    pub description: SharedString,
    pub keystroke: SharedString,
    pub suggested: bool,
}

#[derive(Clone)]
pub struct ExtensionAction {
    pub id: SharedString,
    pub title: SharedString,
    pub icon: Option<Arc<Image>>,
    pub badge: SharedString,
    pub badge_color: u32,
    pub enabled: bool,
    pub pinned: bool,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = browser, no_json)]
struct RunExtension(SharedString);

#[derive(Clone, PartialEq, Action)]
#[action(namespace = browser, no_json)]
struct PinExtension(SharedString);

pub(super) fn id_number(id: &str) -> Option<u128> {
    if id.len() != 32 {
        return None;
    }
    id.bytes().try_fold(0u128, |number, letter| {
        let nibble = letter.checked_sub(b'a').filter(|&nibble| nibble < 16)?;
        Some(number << 4 | nibble as u128)
    })
}

pub(super) fn id_text(number: u128) -> String {
    (0..32)
        .rev()
        .map(|place| (b'a' + (number >> (place * 4) & 0xf) as u8) as char)
        .collect()
}

pub fn menu_item(extension: &Extension) -> MenuItem {
    MenuItem::action(extension.name.clone(), RunExtension(extension.id.clone()))
}

pub fn pin_menu_item(extension: &Extension) -> MenuItem {
    MenuItem::action(extension.name.clone(), PinExtension(extension.id.clone()))
        .checked(extension.pinned)
}

pub(super) fn bind(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        if crate::dialog::awaits_answer(cx)
            || woven_ui::woven_primitives::foundation::window_ui::WindowUi::try_of(window, cx)
                .is_some_and(|ui| ui.read(cx).keys_captured())
        {
            return;
        }
        let Some(shell) = super::commands::key_shell(cx) else {
            return;
        };
        let keystroke = keystroke_text(&event.keystroke);
        let ran = shell.update(cx, |shell, cx| {
            shell.run_extension_key(&keystroke, "ui", cx)
        });
        if ran.unwrap_or(false) {
            cx.stop_propagation();
        }
    })
    .detach();
    cx.on_action(|run: &RunExtension, cx| {
        if crate::dialog::awaits_answer(cx) {
            return;
        }
        if let Some(shell) = super::commands::key_shell(cx) {
            shell
                .update(cx, |shell, cx| shell.run_extension(&run.0, cx))
                .ok();
        }
    });
    cx.on_action(|pin: &PinExtension, cx| {
        if crate::dialog::awaits_answer(cx) {
            return;
        }
        if let Some(shell) = super::commands::key_shell(cx) {
            shell
                .update(cx, |shell, cx| shell.toggle_pinned(&pin.0, cx))
                .ok();
        }
    });
}

impl Shell {
    pub fn set_extensions(
        &mut self,
        profile: u64,
        extensions: Vec<Extension>,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<&str> = extensions
            .iter()
            .map(|extension| extension.id.as_ref())
            .collect();
        log!("browser: extensions {profile} {}", ids.join(" "));
        let pinned = extensions.iter().filter(|extension| extension.pinned);
        let pinned: Vec<&str> = pinned.map(|extension| extension.id.as_ref()).collect();
        log!("browser: pinned extensions {profile} {}", pinned.join(" "));
        for extension in extensions
            .iter()
            .filter(|extension| !extension.commands.is_empty())
        {
            let keys: Vec<String> = (extension.commands.iter())
                .map(|command| {
                    let suggested = if command.suggested { " suggested" } else { "" };
                    format!("{}={}{suggested}", command.name, command.keystroke)
                })
                .collect();
            log!(
                "browser: extension keys {} {}",
                extension.id,
                keys.join(", ")
            );
        }
        if let Some(had) = self.extensions.get(&profile) {
            let had: Vec<&str> = had.iter().map(|extension| extension.id.as_ref()).collect();
            let now = extensions
                .iter()
                .map(|each| (each.id.as_ref(), each.pinned));
            for id in crate::import::extensions::to_pin(&had, now) {
                log!("browser: extension {id} pinned as it was in the browser imported from");
                self.browser.set_extension_pinned(profile, &id, true, cx);
            }
        }
        self.extensions.insert(profile, extensions);
        self.update_menus(cx);
    }

    pub fn set_extension_actions(&mut self, actions: Vec<ExtensionAction>, cx: &mut Context<Self>) {
        let (pinned, unpinned) = actions.into_iter().partition(|action| action.pinned);
        self.extension_actions = pinned;
        self.unpinned_actions = unpinned;
        let shown: Vec<String> = (self.extension_actions.iter())
            .map(|action| match action.badge.is_empty() {
                true => action.id.to_string(),
                false => format!("{}:{}", action.id, action.badge),
            })
            .collect();
        log!("browser: extension actions {}", shown.join(" "));
        let actions = self.extension_actions.iter().chain(&self.unpinned_actions);
        let driven = std::env::var_os("BROWSER_DRIVE").is_some();
        if let Some(line) = titles_line(actions, driven) {
            log!("{line}");
        }
        let grid = self.site_controls_extensions();
        self.browser
            .site_controls_extensions(self.selected, grid, cx);
        cx.notify();
    }

    pub fn extension_status(&self, space: u64, id: &str) -> Option<ExtensionStatus> {
        if self.private || space == 0 || self.space != space {
            return None;
        }
        let profile = self.shown_space()?.profile;
        let extensions = self.extensions.get(&profile)?;
        Some(
            match extensions
                .iter()
                .find(|extension| extension.id.as_ref() == id)
            {
                None => ExtensionStatus::Missing,
                Some(extension) if extension.crashed => ExtensionStatus::Crashed,
                Some(extension) if !extension.enabled => ExtensionStatus::Disabled,
                Some(_) => ExtensionStatus::Enabled,
            },
        )
    }

    pub fn extension_shortcuts(&self) -> Vec<(String, String)> {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        self.extensions
            .get(&profile)
            .into_iter()
            .flatten()
            .filter(|e| e.runs(self.private))
            .flat_map(|ext| {
                ext.commands
                    .iter()
                    .filter(|cmd| !cmd.keystroke.is_empty())
                    .map(move |cmd| {
                        let title = if cmd.description.is_empty() {
                            ext.name.to_string()
                        } else {
                            format!("{} · {}", ext.name, cmd.description)
                        };
                        (title, cmd.keystroke.to_string())
                    })
            })
            .collect()
    }

    pub fn enabled_extensions(&self) -> Vec<Arc<str>> {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let extensions = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        extensions
            .iter()
            .filter(|extension| extension.runs(self.private))
            .map(|extension| extension.name.as_ref().into())
            .collect()
    }

    pub fn pinned_extensions(&self) -> Vec<Arc<str>> {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let extensions = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        (extensions.iter())
            .filter(|extension| extension.runs(self.private))
            .filter(|extension| {
                (self.extension_actions.iter())
                    .any(|action| action.id == extension.id && action.pinned)
            })
            .map(|extension| extension.name.as_ref().into())
            .collect()
    }

    pub(super) fn site_controls_extensions(&self) -> Vec<site_controls::Extension> {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let extensions = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        grid(&self.extension_actions, &self.unpinned_actions, extensions)
    }

    pub(super) fn extension_name(&self, url: &str) -> Option<SharedString> {
        let id = url.strip_prefix("chrome-extension://")?.split('/').next()?;
        let profile = self.shown_space()?.profile;
        let extensions = self.extensions.get(&profile)?;
        let extension = extensions.iter().find(|extension| extension.id == id)?;
        Some(extension.name.clone())
    }

    pub fn run_extension(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.selected == 0 {
            return;
        }
        if let Some(anchor) = self.toolbar_anchor(id) {
            return self.run_extension_from(id, anchor, cx);
        }
        let (shown, overflow) = self.shown_actions();
        let button = (self
            .extension_actions
            .iter()
            .position(|action| action.id == id))
        .map(|index| index.min(shown))
        .filter(|&place| place < shown || overflow)
        .filter(|_| self.url_field_bounds().is_some() || self.little_title().is_some())
        .map(|place| self.action_bounds(place));
        let anchor = button.or(self.url_field_bounds()).unwrap_or_else(|| {
            let corner = point(px(self.card_corner() + PLATE_INSET), px(PLATE_INSET));
            Bounds::new(corner, Default::default())
        });
        self.run_extension_from(id, anchor, cx);
    }

    pub(super) fn extension_bar_rows(&self) -> Vec<super::commands::NamedRow> {
        if self.selected == 0 {
            return Vec::new();
        }
        let profile = self.shown_space().map_or(0, |space| space.profile);
        (self.extensions.get(&profile).into_iter().flatten())
            .filter(|extension| extension.runs(self.private))
            .filter_map(|extension| {
                let id = id_number(&extension.id)?;
                Some((
                    extension.name.clone(),
                    Vec::new(),
                    Command::RunExtension(id),
                ))
            })
            .collect()
    }

    pub fn run_extension_from(&mut self, id: &str, anchor: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.selected == 0 {
            return;
        }
        let ran = self.browser.run_extension(id, anchor, cx);
        let (origin, size) = (anchor.origin, anchor.size);
        log!(
            "browser: run extension {id} from {} {} {} {}",
            f32::from(origin.x),
            f32::from(origin.y),
            f32::from(size.width),
            f32::from(size.height)
        );
        log!(
            "browser: run extension {id} {}",
            if ran { "ran" } else { "refused" }
        );
    }

    pub fn run_extension_key(
        &mut self,
        keystroke: &str,
        via: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let extensions = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        let keys = user_keys(cx);
        let Some((id, name)) = (command_for(keystroke, extensions, self.private, keys))
            .map(|(extension, command)| (extension.id.clone(), command.name.clone()))
        else {
            return false;
        };
        let ran = match name.as_ref() {
            "_execute_action" => {
                self.run_extension(&id, cx);
                true
            }
            name => self.browser.run_extension_command(&id, name, cx),
        };
        let result = if ran { "ran" } else { "refused" };
        log!("browser: extension command {id} {name} {result} via {via}");
        ran
    }

    pub(super) fn toggle_pinned(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.shown_space().map(|space| space.profile) else {
            return;
        };
        let extensions = self.extensions.get(&profile).into_iter().flatten();
        let pinned = extensions
            .filter(|extension| extension.id == id)
            .any(|each| each.pinned);
        log!(
            "browser: {} extension {id}",
            if pinned { "unpin" } else { "pin" }
        );
        self.browser.set_extension_pinned(profile, id, !pinned, cx);
    }

    fn move_to_top(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.shown_space().map(|space| space.profile) else {
            return;
        };
        let pinned: Vec<SharedString> = self
            .extension_actions
            .iter()
            .map(|action| action.id.clone())
            .collect();
        log!("browser: move extension {id} to top");
        if !pinned.iter().any(|each| each == id) {
            self.browser.set_extension_pinned(profile, id, true, cx);
        }
        for other in pinned.iter().filter(|each| *each != id) {
            self.browser.set_extension_pinned(profile, other, false, cx);
            self.browser.set_extension_pinned(profile, other, true, cx);
        }
    }

    pub fn extension_item(
        &mut self,
        id: &SharedString,
        item: site_controls::ExtensionItem,
        cx: &mut Context<Self>,
    ) {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let Some(extension) = (self.extensions.get(&profile).into_iter().flatten())
            .find(|extension| extension.id == *id)
            .cloned()
        else {
            return;
        };
        match item {
            site_controls::ExtensionItem::MoveToTop => self.move_to_top(id, cx),
            site_controls::ExtensionItem::Pin | site_controls::ExtensionItem::Unpin => {
                self.toggle_pinned(id, cx)
            }
            site_controls::ExtensionItem::Options => {
                self.browser.open_extension_options(&extension.options, cx)
            }
            site_controls::ExtensionItem::Remove => {
                self.remove_extension(profile, id.clone(), extension.name, cx)
            }
            site_controls::ExtensionItem::Manage => self.browser.manage_extensions(Some(id), cx),
        }
    }

    pub(super) fn shown_actions(&self) -> (usize, bool) {
        if let Some(title) = self.little_title() {
            let room = f32::from(title.size.width) - NAV_SIZE - HOST_ROOM;
            let places = (room / URL_BUTTON_SIZE).floor().max(0.) as usize;
            return fit_actions(places, self.extension_actions.len());
        }
        let field = self.width() - 2. * PLATE_INSET;
        let room = field - (URL_FIELD_TEXT_X - PLATE_INSET) - HOST_ROOM - URL_BUTTON_INSET;
        let places = ((room - URL_BUTTON_SIZE) / URL_BUTTON_SIZE).floor().max(0.) as usize;
        fit_actions(places, self.extension_actions.len())
    }

    fn little_title(&self) -> Option<Bounds<Pixels>> {
        self.little.as_ref().and_then(|little| little.title.get())
    }

    fn action_bounds(&self, index: usize) -> Bounds<Pixels> {
        let (shown, overflow) = self.shown_actions();
        if let Some(title) = self.little_title() {
            let left =
                title.right() - px((shown + overflow as usize - index) as f32 * URL_BUTTON_SIZE);
            let top = title.top() + (title.size.height - px(URL_BUTTON_SIZE)) / 2.;
            return Bounds::new(
                point(left, top),
                size(px(URL_BUTTON_SIZE), px(URL_BUTTON_SIZE)),
            );
        }
        let field = self.field_frame();
        let end = f32::from(field.right()) - URL_BUTTON_INSET;
        let left = end - (shown + overflow as usize - index) as f32 * URL_BUTTON_SIZE;
        Bounds::new(
            point(px(left), field.top() + px(URL_BUTTON_INSET)),
            size(px(URL_BUTTON_SIZE), px(URL_BUTTON_SIZE)),
        )
    }

    pub(super) fn action_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (shown, overflow) = self.shown_actions();
        let places = shown + overflow as usize;
        let actions = self.extension_actions.iter().take(shown).enumerate();
        let mut buttons: Vec<AnyElement> = actions
            .map(|(index, action)| {
                let id = action.id.clone();
                let menu_id = action.id.clone();
                let badge = (!action.badge.is_empty()).then(|| {
                    let color = match action.badge_color {
                        0 => rgb(BADGE_COLOR),
                        argb => rgba(argb << 8 | argb >> 24),
                    };
                    div()
                        .absolute()
                        .right(px(2.))
                        .bottom(px(3.))
                        .h(px(BADGE_HEIGHT))
                        .min_w(px(BADGE_HEIGHT))
                        .px(px(2.))
                        .rounded(px(BADGE_RADIUS))
                        .bg(color)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(BADGE_TEXT))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(BADGE_TEXT_COLOR))
                        .child(action.badge.clone())
                });
                div()
                    .id(SharedString::from(format!("action-{}", action.id)))
                    .absolute()
                    .top(px(URL_BUTTON_INSET))
                    .right(px(
                        URL_BUTTON_INSET + (places - 1 - index) as f32 * URL_BUTTON_SIZE
                    ))
                    .size(px(URL_BUTTON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(NAV_RADIUS))
                    .block_mouse_except_scroll()
                    .hover(|style| style.bg(self.palette.plate(NAV_HOVERED)))
                    .active(|style| style.bg(self.palette.plate(PRESSED)))
                    .on_click(cx.listener(move |shell, _, _, cx| shell.run_extension(&id, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |shell, event: &MouseDownEvent, _, cx| {
                            shell.action_menu(menu_id.clone(), event.position, cx)
                        }),
                    )
                    .children(action.icon.clone().map(|icon| {
                        let icon = img(icon).size(px(ACTION_ICON));
                        icon.when(!action.enabled, |icon| icon.opacity(ACTION_DIMMED))
                    }))
                    .children(badge)
                    .into_any_element()
            })
            .collect();
        if overflow {
            buttons.push(
                div()
                    .id("actions-overflow")
                    .absolute()
                    .top(px(URL_BUTTON_INSET))
                    .right(px(URL_BUTTON_INSET))
                    .size(px(URL_BUTTON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(NAV_RADIUS))
                    .block_mouse_except_scroll()
                    .hover(|style| style.bg(self.palette.plate(NAV_HOVERED)))
                    .active(|style| style.bg(self.palette.plate(PRESSED)))
                    .on_click(cx.listener(|shell, _, _, cx| shell.overflow_menu(cx)))
                    .child(
                        svg()
                            .path("icons/ellipsis.svg")
                            .size(px(URL_BUTTON_GLYPH))
                            .text_color(self.palette.glyph(NAV)),
                    )
                    .into_any_element(),
            );
        }
        buttons
    }

    fn overflow_menu(&mut self, cx: &mut Context<Self>) {
        let (shown, _) = self.shown_actions();
        let items: Vec<(MenuEntry, MenuAction)> = (self.extension_actions.iter().skip(shown))
            .map(|action| {
                let id = action.id.clone();
                let run: MenuAction = Box::new(move |shell, cx| shell.run_extension(&id, cx));
                (MenuEntry::named(action.title.clone(), true), run)
            })
            .collect();
        let button = self.action_bounds(shown);
        self.show_menu(items, button.bottom_left(), None, cx);
    }

    pub(super) fn action_menu(
        &mut self,
        id: SharedString,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let Some(extension) = (self.extensions.get(&profile).into_iter().flatten())
            .find(|extension| extension.id == id)
            .cloned()
        else {
            return;
        };
        let (unpin, remove, manage) = (id.clone(), id.clone(), id.clone());
        let mut items: Vec<(MenuEntry, MenuAction)> = vec![(
            MenuEntry::new("Unpin", true),
            Box::new(move |shell, cx| shell.toggle_pinned(&unpin, cx)),
        )];
        if !extension.options.is_empty() {
            let options = extension.options.clone();
            items.push((
                MenuEntry::new("Options", true),
                Box::new(move |shell, cx| shell.browser.open_extension_options(&options, cx)),
            ));
        }
        if self.browser.has_side_panel(&id) {
            let label = match self.side_panel_shown(&id) {
                true => "Close Side Panel",
                false => "Open Side Panel",
            };
            items.push((
                MenuEntry::new(label, true),
                Box::new(move |shell, cx| shell.browser.toggle_side_panel(&id, cx)),
            ));
        }
        if extension.removable {
            items.push((
                MenuEntry::new("Remove", true).destructive(),
                Box::new(move |shell, cx| {
                    shell.remove_extension(profile, remove, extension.name, cx)
                }),
            ));
        }
        items.push((
            MenuEntry::new("Manage Extension", true),
            Box::new(move |shell, cx| shell.browser.manage_extensions(Some(&manage), cx)),
        ));
        self.show_menu(items, position, None, cx);
    }

    fn remove_extension(
        &mut self,
        profile: u64,
        id: SharedString,
        name: SharedString,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.weak_entity();
        self.browser.confirm(
            format!("Remove “{name}”?"),
            "Its settings and the data it keeps go with it.".into(),
            "Remove",
            Box::new(move |cx| {
                shell
                    .update(cx, |shell, cx| {
                        let removed = shell.browser.remove_extension(profile, &id, cx);
                        let result = if removed { "removed" } else { "refused" };
                        log!("browser: remove extension {id} {result}");
                    })
                    .ok();
            }),
            cx,
        );
    }

    pub fn tell_crashed_extension(&mut self, profile: u64, cx: &mut Context<Self>) {
        let extensions = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        let Some(extension) = extensions
            .iter()
            .find(|extension| extension.crashed)
            .cloned()
        else {
            return;
        };
        let Extension {
            id,
            name,
            removable,
            ..
        } = extension;
        let shell = cx.weak_entity();
        let also = removable.then(|| {
            let (id, name) = (id.clone(), name.clone());
            let remove: Box<dyn FnOnce(&mut App)> = Box::new(move |cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.remove_extension(profile, id, name, cx)
                    })
                    .ok();
            });
            (SharedString::from("Remove…"), remove)
        });
        let question = crate::dialog::Question {
            choice: None,
            icon: None,
            message: format!("“{name}” was turned off").into(),
            detail: "It crashed twice, so the browser turned it off. It stays off until you turn \
                     it on again."
                .into(),
            list: Vec::new(),
            action: "Turn On Again".into(),
            cancel: "Keep Off".into(),
            tone: crate::dialog::Tone::Accent,
            also,
            fields: Vec::new(),
            check: None,
            on_return: crate::dialog::Return::Action,
        };
        let browser = self.browser.clone();
        let turn_on = id.clone();
        let asked = self.browser.tell(
            question,
            Box::new(move |_, cx| {
                let on = browser.turn_on_extension(profile, &turn_on, cx);
                log!(
                    "browser: turn on extension {turn_on} {}",
                    if on { "on" } else { "refused" }
                );
            }),
            cx,
        );
        if asked {
            self.browser.extension_crash_told(profile, &id, cx);
            log!("browser: told extension {id} crashed");
        }
    }
}

fn command_for<'a>(
    keystroke: &str,
    extensions: &'a [Extension],
    private: bool,
    keys: &UserKeys,
) -> Option<(&'a Extension, &'a ExtensionCommand)> {
    if keys.command_for(keystroke, true).is_some() {
        return None;
    }
    let ours = keys.command_for(keystroke, false).is_some();
    extensions
        .iter()
        .filter(|extension| extension.runs(private))
        .find_map(|extension| {
            (extension.commands.iter())
                .find(|command| command.keystroke == keystroke && !(ours && command.suggested))
                .map(|command| (extension, command))
        })
}

pub(super) fn keystroke_text(keystroke: &Keystroke) -> String {
    let modifiers = &keystroke.modifiers;
    let mut text = String::new();
    for (held, name) in [
        (modifiers.control, "ctrl-"),
        (modifiers.alt, "alt-"),
        (modifiers.shift, "shift-"),
        (modifiers.platform, "cmd-"),
    ] {
        if held {
            text.push_str(name);
        }
    }
    written_as(&(text + &keystroke.key))
}

fn grid(
    pinned: &[ExtensionAction],
    unpinned: &[ExtensionAction],
    extensions: &[Extension],
) -> Vec<site_controls::Extension> {
    let turned_on = |id: &SharedString| {
        extensions
            .iter()
            .find(|extension| extension.id == *id)
            .is_none_or(|each| each.enabled)
    };
    let tile = |action: &ExtensionAction| {
        let extension = extensions
            .iter()
            .find(|extension| extension.id == action.id);
        site_controls::Extension {
            id: action.id.clone(),
            title: action.title.clone(),
            icon: action.icon.clone(),
            enabled: action.enabled,
            pinned: action.pinned,
            options: extension.is_some_and(|extension| !extension.options.is_empty()),
            removable: extension.is_some_and(|extension| extension.removable),
        }
    };
    let others = (extensions.iter())
        .filter(|extension| extension.enabled)
        .filter_map(|extension| unpinned.iter().find(|action| action.id == extension.id));
    let pinned = pinned.iter().filter(|action| turned_on(&action.id));
    pinned.chain(others).map(tile).collect()
}

fn fit_actions(places: usize, count: usize) -> (usize, bool) {
    match count <= places {
        true => (count, false),
        false => (places.saturating_sub(1), places > 0),
    }
}

fn titles_line<'a>(
    actions: impl Iterator<Item = &'a ExtensionAction>,
    driven: bool,
) -> Option<String> {
    let titles: Vec<String> = (actions.filter(|_| driven))
        .map(|action| format!("{}={}", action.id, action.title))
        .collect();
    driven.then(|| format!("browser: extension titles {}", titles.join(" | ")))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{AppContext, TestAppContext, point, px};

    use super::{
        Extension, ExtensionAction, ExtensionCommand, UserKeys, command_for, fit_actions,
        titles_line,
    };
    use crate::shell::{Command, Folders, Shell, recorder::Recorder};
    use crate::site_controls;

    fn extension(id: &str, enabled: bool, commands: &[(&str, &str, bool)]) -> Extension {
        Extension {
            id: id.to_string().into(),
            name: id.to_string().into(),
            enabled,
            pinned: false,
            options: Default::default(),
            commands: (commands.iter())
                .map(|&(name, keystroke, suggested)| ExtensionCommand {
                    name: name.to_string().into(),
                    description: Default::default(),
                    keystroke: keystroke.to_string().into(),
                    suggested,
                })
                .collect(),
            removable: true,
            incognito: false,
            crashed: false,
        }
    }

    #[gpui::test]
    fn a_crashed_extension_is_told_of_once_and_turns_on_again(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        let crashed = Extension {
            crashed: true,
            ..extension("wallet", false, &[])
        };
        host.dialog_busy.set(true);
        shell.update(cx, |shell, cx| {
            shell.set_extensions(3, vec![extension("notes", true, &[]), crashed.clone()], cx);
            shell.tell_crashed_extension(3, cx);
        });
        assert!(host.told.borrow().is_empty());
        assert!(
            !host
                .take()
                .iter()
                .any(|call| call.starts_with("crash told"))
        );

        host.dialog_busy.set(false);
        shell.update(cx, |shell, cx| shell.tell_crashed_extension(3, cx));
        assert_eq!(
            *host.told.borrow(),
            ["“wallet” was turned off: Turn On Again / Keep Off / Remove…"]
        );
        assert!(host.take().contains(&"crash told 3 wallet".to_string()));
        let turn_on = host.told_action.borrow_mut().take().expect("its action");
        cx.update(|cx| turn_on(Vec::new(), cx));
        assert!(host.take().contains(&"turn on 3 wallet".to_string()));

        shell.update(cx, |shell, cx| {
            let told = Extension {
                crashed: false,
                ..crashed
            };
            shell.set_extensions(3, vec![told], cx);
            shell.tell_crashed_extension(3, cx);
        });
        assert_eq!(host.told.borrow().len(), 1);
    }

    struct NoDialogHost;

    impl crate::dialog::Host for NoDialogHost {
        fn show(&self, _: Option<u64>, _: Option<gpui::Bounds<gpui::Pixels>>, _: bool) {}
        fn hide(&self) {}
    }

    #[gpui::test]
    fn an_extensions_item_runs_beside_a_resting_dialog_and_waits_for_a_live_one(
        cx: &mut TestAppContext,
    ) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        cx.update(|cx| {
            crate::shell::bind_keys(cx);
            cx.set_global(crate::shell::commands::ShellHandle(shell.downgrade()));
        });
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                0,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_extensions(0, vec![extension("notes", true, &[])], cx);
            shell.set_space(1, cx);
        });
        cx.update(|cx| crate::dialog::open(Rc::new(NoDialogHost), cx));
        let ask = |rests: bool, cx: &mut TestAppContext| {
            cx.update(|cx| {
                let question = crate::dialog::Question {
                    choice: None,
                    icon: None,
                    message: "example.org says".into(),
                    detail: "Go on?".into(),
                    list: Vec::new(),
                    action: "OK".into(),
                    cancel: "".into(),
                    tone: crate::dialog::Tone::Accent,
                    also: None,
                    fields: Vec::new(),
                    check: None,
                    on_return: crate::dialog::Return::Action,
                };
                let over = (
                    gpui::Bounds::new(point(px(0.), px(0.)), gpui::size(px(400.), px(300.))),
                    10.,
                );
                crate::dialog::ask_page(
                    (20, 1),
                    question,
                    over,
                    rests,
                    Rc::new(|_| {}),
                    Box::new(|_, _| {}),
                    cx,
                );
            });
            cx.run_until_parked();
        };
        let pinned = |cx: &mut TestAppContext| {
            cx.update(|cx| cx.dispatch_action(&super::PinExtension("notes".into())));
            host.take().iter().any(|call| call == "pin 0 notes true")
        };
        ask(true, cx);
        assert!(pinned(cx), "the item waited for a dialog at rest beside");
        ask(false, cx);
        assert!(!pinned(cx), "the item ran over a live dialog");
    }

    #[gpui::test]
    fn the_ad_blockers_menu_has_no_remove(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        let menu = |id: &'static str, cx: &mut TestAppContext| {
            shell.update(cx, |shell, cx| {
                shell.action_menu(id.into(), point(px(0.), px(0.)), cx)
            });
            let items = host.menus.borrow().last().cloned().unwrap_or_default();
            items
                .into_iter()
                .map(|(title, _)| title.to_string())
                .collect::<Vec<_>>()
        };
        shell.update(cx, |shell, cx| {
            shell.set_spaces(
                vec![(
                    1,
                    "Space 1".into(),
                    None,
                    0,
                    "".into(),
                    "".into(),
                    "".into(),
                )],
                cx,
            );
            let blocker = Extension {
                removable: false,
                ..extension("ublock", true, &[])
            };
            shell.set_extensions(0, vec![extension("notes", true, &[]), blocker], cx);
            shell.set_space(1, cx);
        });
        assert_eq!(menu("notes", cx), ["Unpin", "Remove", "Manage Extension"]);
        assert_eq!(menu("ublock", cx), ["Unpin", "Manage Extension"]);
    }

    #[test]
    fn extension_keys_give_way_to_the_browsers_as_in_chrome() {
        let extensions = [
            extension("off", false, &[("hello", "shift-cmd-y", false)]),
            extension(
                "a",
                true,
                &[("hello", "shift-cmd-y", true), ("tab", "cmd-t", false)],
            ),
            extension(
                "b",
                true,
                &[
                    ("library", "shift-cmd-l", true),
                    ("side", "cmd-s", false),
                    ("pin", "cmd-d", false),
                ],
            ),
        ];
        let run = |keystroke| {
            command_for(keystroke, &extensions, false, &UserKeys::default())
                .map(|(extension, command)| format!("{} {}", extension.id, command.name))
        };
        assert_eq!(run("shift-cmd-y").as_deref(), Some("a hello"));
        assert_eq!(run("cmd-t"), None);
        assert_eq!(run("shift-cmd-l"), None);
        assert_eq!(run("cmd-s"), None);
        assert_eq!(run("cmd-d").as_deref(), Some("b pin"));
        assert_eq!(run("alt-shift-p"), None);
    }

    #[gpui::test]
    fn extension_status_requires_the_current_regular_space_and_the_exact_id(
        cx: &mut TestAppContext,
    ) {
        use super::ExtensionStatus::*;
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            shell.set_spaces(
                vec![(1, "One".into(), None, 7, "".into(), "".into(), "".into())],
                cx,
            );
            shell.set_space(1, cx);
            shell.set_extensions(8, vec![extension("vault", true, &[])], cx);
            assert_eq!(shell.extension_status(1, "vault"), None);
            let lookalike = Extension {
                name: "vault".into(),
                ..extension("other", true, &[])
            };
            shell.set_extensions(7, vec![lookalike], cx);
            assert_eq!(shell.extension_status(1, "vault"), Some(Missing));
            for (enabled, crashed, expected) in [
                (true, false, Enabled),
                (false, false, Disabled),
                (false, true, Crashed),
            ] {
                let entry = Extension {
                    crashed,
                    ..extension("vault", enabled, &[])
                };
                shell.set_extensions(7, vec![entry], cx);
                assert_eq!(shell.extension_status(1, "vault"), Some(expected));
                assert_eq!(shell.extension_status(2, "vault"), None);
            }
        });
        let private = cx.new(|cx| Shell::private_window(host, 1, "Private".into(), 7, cx));
        private.update(cx, |shell, cx| {
            shell.set_extensions(7, vec![extension("vault", true, &[])], cx);
            assert_eq!(shell.extension_status(1, "vault"), None);
        });
    }

    #[gpui::test]
    fn a_private_window_runs_only_extensions_allowed_in_incognito(cx: &mut TestAppContext) {
        let allowed = extension("allowed", true, &[("go", "shift-cmd-y", true)]);
        let allowed = Extension {
            incognito: true,
            ..allowed
        };
        let other = extension("other", true, &[("side", "shift-cmd-u", true)]);
        let extensions = vec![other, allowed];
        let run = |keystroke, private| {
            command_for(keystroke, &extensions, private, &UserKeys::default())
                .map(|(extension, _)| extension.id.to_string())
        };
        assert_eq!(run("shift-cmd-u", false).as_deref(), Some("other"));
        assert_eq!(run("shift-cmd-u", true), None);
        assert_eq!(run("shift-cmd-y", true).as_deref(), Some("allowed"));

        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::private_window(host.clone(), 1, "Private".into(), 7, cx));
        let listed = shell.update(cx, |shell, cx| {
            shell.set_extensions(7, extensions.clone(), cx);
            let bar = shell.menu_bar(cx);
            bar.extensions
                .iter()
                .map(|extension| extension.id.to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(listed, ["allowed"]);
    }

    #[gpui::test]
    fn a_private_window_lists_the_allowed_extensions_its_opener_heard(cx: &mut TestAppContext) {
        let allowed = Extension {
            incognito: true,
            ..extension("allowed", true, &[])
        };
        let extensions = vec![extension("other", true, &[]), allowed];
        let host = Rc::new(Recorder::default());
        let from = cx.new(|cx| Shell::new(host.clone(), cx));
        from.update(cx, |shell, cx| shell.set_extensions(7, extensions, cx));
        let private = cx.new(|cx| {
            let mut shell = Shell::private_window(host.clone(), 1, "Private".into(), 7, cx);
            shell.hear_extensions_from(&from, cx);
            shell
        });
        let listed = private.update(cx, |shell, cx| {
            (shell.menu_bar(cx).extensions.iter())
                .map(|extension| extension.id.to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(listed, ["allowed"]);
    }

    fn action(id: &str, pinned: bool) -> ExtensionAction {
        ExtensionAction {
            id: id.to_string().into(),
            title: id.to_string().into(),
            icon: None,
            badge: Default::default(),
            badge_color: 0,
            enabled: true,
            pinned,
        }
    }

    #[gpui::test]
    fn site_controls_list_every_turned_on_extension_pinned_first(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                7,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_space(1, cx);
            shell.set_selected(10, cx);
            let pinned = |mut extension: Extension| {
                extension.pinned = true;
                extension
            };
            let extensions = vec![
                extension("alpha", true, &[]),
                pinned(extension("beta", true, &[])),
                extension("delta", true, &[]),
                extension("gamma", false, &[]),
                pinned(extension("zeta", true, &[])),
            ];
            shell.set_extensions(7, extensions, cx);
            shell.set_extension_actions(vec![action("zeta", true), action("beta", true)], cx);
            shell.run(Command::SiteControls, "ui", cx);
        });
        let last = || {
            host.site_controls_extensions
                .borrow()
                .last()
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(host.site_controls.borrow().len(), 1);
        assert_eq!(last(), ["zeta", "beta"]);
        shell.update(cx, |shell, cx| {
            let others = [
                action("delta", false),
                action("gamma", false),
                action("alpha", false),
            ];
            let actions = [action("zeta", true), action("beta", true)]
                .into_iter()
                .chain(others);
            shell.set_extension_actions(actions.collect(), cx);
        });
        assert_eq!(last(), ["zeta", "beta", "alpha", "delta"]);
        let toolbar: Vec<String> = (shell
            .read_with(cx, |shell, _| shell.extension_actions.clone()))
        .iter()
        .map(|action| action.id.to_string())
        .collect();
        assert_eq!(toolbar, ["zeta", "beta"]);
    }

    #[gpui::test]
    fn move_to_top_pins_it_first(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                7,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_space(1, cx);
            let extensions = ["alpha", "beta", "zeta"].map(|id| extension(id, true, &[]));
            shell.set_extensions(7, extensions.to_vec(), cx);
            shell.set_extension_actions(vec![action("zeta", true), action("beta", true)], cx);
        });
        host.take();
        let move_to_top = |id: &'static str, cx: &mut TestAppContext| {
            shell.update(cx, |shell, cx| {
                shell.extension_item(&id.into(), site_controls::ExtensionItem::MoveToTop, cx)
            });
            host.take()
        };
        assert_eq!(
            move_to_top("beta", cx),
            ["pin 7 zeta false", "pin 7 zeta true"]
        );
        assert_eq!(
            move_to_top("alpha", cx),
            [
                "pin 7 alpha true",
                "pin 7 zeta false",
                "pin 7 zeta true",
                "pin 7 beta false",
                "pin 7 beta true"
            ]
        );
    }

    #[gpui::test]
    fn the_command_bar_runs_an_extension_by_its_name(cx: &mut TestAppContext) {
        const DARK: &str = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        const OFF: &str = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            shell.set_spaces(
                vec![(1, "One".into(), None, 4, "".into(), "".into(), "".into())],
                cx,
            );
            shell.set_space(1, cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            let named = |id: &str, name: &str, enabled| Extension {
                name: name.to_string().into(),
                ..extension(id, enabled, &[])
            };
            let extensions = vec![
                named(DARK, "Dark Reader", true),
                named(OFF, "Dark Mode Off", false),
                named("notes", "Dark Notes", true),
            ];
            shell.set_extensions(4, extensions, cx);
        });
        let found = |typed: &str, cx: &mut TestAppContext| {
            shell.read_with(cx, |shell, _| {
                let keys = UserKeys::default();
                let rows = shell.extension_bar_rows();
                crate::shell::with_named_rows(Vec::new(), typed, &rows, &keys)
                    .into_iter()
                    .map(|row| (row.name.to_string(), row.command))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(found("dark", cx), [], "no tab is shown yet");

        shell.update(cx, |shell, cx| shell.set_selected(10, cx));
        let run = Command::RunExtension(super::id_number(DARK).unwrap());
        assert_eq!(found("dark", cx), [("Dark Reader".to_string(), run)]);
        assert_eq!(found("reader", cx), [("Dark Reader".to_string(), run)]);
        assert_eq!(found("ext", cx), [], "only its name finds it");

        host.take();
        shell.update(cx, |shell, cx| shell.run(run, "command-bar", cx));
        let ran = host.take();
        let prefix = format!("run extension {DARK} from ");
        assert!(ran.iter().any(|call| call.starts_with(&prefix)), "{ran:?}");
    }

    #[test]
    fn an_extension_id_fits_in_a_command() {
        for id in [
            "eimadpbcbfnmbkopoojfekhnkhdbieeh",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert_eq!(super::id_text(super::id_number(id).unwrap()), id);
        }
        assert_eq!(
            super::id_number("pppppppppppppppppppppppppppppppp"),
            Some(u128::MAX)
        );
        assert_eq!(super::id_number("notes"), None);
        assert_eq!(super::id_number("qimadpbcbfnmbkopoojfekhnkhdbieeh"), None);
        assert_eq!(super::id_number("Eimadpbcbfnmbkopoojfekhnkhdbieeh"), None);
    }

    #[test]
    fn actions_that_dont_fit_are_behind_the_overflow_button() {
        assert_eq!(fit_actions(2, 0), (0, false));
        assert_eq!(fit_actions(2, 2), (2, false));
        assert_eq!(fit_actions(2, 3), (1, true));
        assert_eq!(fit_actions(1, 5), (0, true));
        assert_eq!(fit_actions(0, 1), (0, false));
    }

    #[test]
    fn action_titles_are_logged_only_for_the_driver() {
        let action = ExtensionAction {
            title: "3 unread".into(),
            ..action("check", true)
        };
        let line = titles_line(std::iter::once(&action), true);
        assert_eq!(
            line.as_deref(),
            Some("browser: extension titles check=3 unread")
        );
        assert_eq!(titles_line(std::iter::once(&action), false), None);
    }
}
