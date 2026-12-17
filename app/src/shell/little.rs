use std::cell::{Cell, RefCell};

use super::WINDOW_BUTTONS;
use crate::tokens::shell::NAV;
use crate::tokens::shell::NAV_HOVERED;
use gpui::{
    App, Bounds, Context, Entity, FontWeight, MouseButton, Pixels, Point, SharedString, Window,
    div, point, prelude::*, px, relative, size, svg,
};

use super::{
    BarSpace, CARD_INSET, Command, DialogKind, MenuEntry, NAV_RADIUS, PageDialog, Shell, Space,
    SpaceEntry, Swapped, TITLE, URL_BUTTON_INSET, URL_BUTTON_SIZE,
    access::Accessible,
    browser::Browser,
    favicon,
    header::TipSide,
    host,
    swap::{CHECK, LINK},
};
use crate::theme::Theme;
use crate::tokens::command_bar::{LITTLE_DOWN, LITTLE_WIDTH, ROW_HEIGHT};
use crate::tokens::shell::header::URL_PLACEHOLDER;
use crate::tokens::shell::{
    FAVICON_DRAWN, LITTLE_BAR, LITTLE_CHEVRON, LITTLE_CHEVRON_GLYPH, LITTLE_COPY_GAP, LITTLE_GLYPH,
    LITTLE_OPEN, LITTLE_OPEN_GAP, LITTLE_OPEN_KEY, LITTLE_OPEN_MAX, LITTLE_OPEN_PAD,
    LITTLE_SPACES_BELOW, LITTLE_SPACES_EDGE, LITTLE_SPACES_WIDTH, LITTLE_SPLIT, LITTLE_SPLIT_LINE,
    NAV_SIZE, NAV_TOP, SIDEBAR_BUTTON_X,
};
use crate::tokens::text;
use crate::tooltip::text_width;

const GAP: f32 = 6.;

const BAR: &str = "little-bar";

const PITCH: f32 = super::NAV_PITCH;

pub(super) struct Little {
    pub(super) home: u64,
    spaces: Vec<Elsewhere>,
    drawn: bool,
    picker_at: Cell<Option<Point<Pixels>>>,
    pub(super) sent: Vec<u64>,
    pub(super) title: Cell<Option<Bounds<Pixels>>>,
    drew_actions: RefCell<Option<String>>,
    closing: bool,
    pub(super) sign_in: Option<super::sign_in_window::SignIn>,
}

struct Elsewhere {
    id: u64,
    name: SharedString,
    profile: u64,
    color: Option<u32>,
    theme: Option<Theme>,
}

pub(super) struct BarEnd {
    pub(super) chevron: Bounds<Pixels>,
    pub(super) line: Pixels,
    pub(super) words: Bounds<Pixels>,
    pub(super) copy: Point<Pixels>,
    pub(super) profile: Point<Pixels>,
}

impl Shell {
    pub fn little_window(
        browser: std::rc::Rc<dyn Browser>,
        space: u64,
        home: u64,
        profile: u64,
        from: Option<&Entity<Shell>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell = Self::new(browser, cx);
        shell.space = space;
        shell.sidebar_hidden = true;
        let mut spaces = Vec::new();
        let look = from.and_then(|from| {
            let from = from.read(cx);
            shell.profiles = from.profiles.clone();
            spaces = (from.spaces.iter())
                .filter(|each| each.agent.is_empty())
                .map(|each| Elsewhere {
                    id: each.id,
                    name: each.name.clone(),
                    profile: each.profile,
                    color: each.color,
                    theme: each.theme,
                })
                .collect();
            from.spaces.iter().find(|each| each.id == home).cloned()
        });
        shell.little = Some(Little {
            home,
            spaces,
            drawn: false,
            picker_at: Cell::new(None),
            sent: Vec::new(),
            title: Cell::new(None),
            drew_actions: RefCell::new(None),
            closing: false,
            sign_in: None,
        });
        shell.spaces = vec![Space {
            id: space,
            name: SharedString::default(),
            color: None,
            theme: None,
            icon: SharedString::default(),
            agent: SharedString::default(),
            profile,
            pinned: Vec::new(),
            today: Vec::new(),
            splits: Vec::new(),
            folders: Default::default(),
            shown: 0,
            peeked: Vec::new(),
            live_rooms: Default::default(),
        }];
        if let Some(look) = look {
            shell.take_look(look.name, look.color, look.theme, look.icon);
        }
        shell
    }

    pub fn little(&self) -> Option<u64> {
        self.little.as_ref().map(|little| little.home)
    }

    fn take_look(
        &mut self,
        name: SharedString,
        color: Option<u32>,
        theme: Option<Theme>,
        icon: SharedString,
    ) {
        if let Some(own) = self.spaces.first_mut() {
            own.name = name;
            own.color = color;
            own.theme = theme;
            own.icon = icon;
        }
    }

    pub(super) fn set_little_spaces(&mut self, spaces: Vec<SpaceEntry>, cx: &mut Context<Self>) {
        let Some(home) = self.little().filter(|_| !self.is_sign_in()) else {
            return;
        };
        let users = (spaces.iter())
            .filter(|(.., agent, _)| agent.is_empty())
            .map(|(id, name, color, profile, _, _, theme)| Elsewhere {
                id: *id,
                name: name.clone(),
                profile: *profile,
                color: *color,
                theme: Theme::parse(theme),
            });
        if let Some(little) = self.little.as_mut() {
            little.spaces = users.collect();
        }
        let Some((_, name, color, _, icon, _, theme)) =
            spaces.into_iter().find(|&(id, ..)| id == home)
        else {
            return;
        };
        let theme = Theme::parse(&theme);
        if self
            .spaces
            .first()
            .is_some_and(|own| (own.color, own.theme) != (color, theme))
        {
            let text = theme.map_or("none".to_string(), |theme| theme.to_text());
            log!("browser: little window for {home} looks {text}");
        }
        self.take_look(name, color, theme, icon);
        self.update_title(cx);
        cx.notify();
    }

    pub fn set_little_windows(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.little_windows == on {
            return;
        }
        self.little_windows = on;
        self.update_menus(cx);
        cx.notify();
    }

    pub fn escape_unused(&mut self, cx: &mut Context<Self>) -> bool {
        if self.little.is_none()
            || self.is_sign_in()
            || self.page(self.selected).loading
            || self.page_fullscreen
        {
            return false;
        }
        log!("browser: little window closed by escape");
        self.browser.close_window(cx);
        true
    }

    pub(super) fn open_in_main_window(&mut self, cx: &mut Context<Self>) {
        if let Some(home) = self.little() {
            self.open_in_space(home, cx);
        }
    }

    pub(super) fn open_in_space(&mut self, space: u64, cx: &mut Context<Self>) {
        let (Some(little), tab) = (self.little.as_ref(), self.selected) else {
            return;
        };
        let Some(to) = little.spaces.iter().find(|each| each.id == space) else {
            return;
        };
        let own = self.spaces.first().map(|own| own.profile);
        if tab == 0 || own == Some(to.profile) || !self.browser.warn_moving_profiles(cx) {
            if tab != 0 {
                self.browser.open_in_main_window(tab, space, cx);
            }
            return;
        }
        let name = (self.profiles.iter())
            .find(|(profile, _)| *profile == to.profile)
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let shell = cx.weak_entity();
        self.browser.confirm(
            format!("Move this tab to the “{name}” profile?"),
            "Its page loads again there, without this profile's cookies and logins, so a site may \
             ask you to sign in."
                .into(),
            "Move",
            Box::new(move |cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.browser.open_in_main_window(tab, space, cx);
                    })
                    .ok();
            }),
            cx,
        );
    }

    pub(super) fn step_little(&mut self, window: &Window, cx: &mut App) {
        let Some(little) = self.little.as_mut().filter(|little| !little.drawn) else {
            return;
        };
        if window.is_visible() {
            little.drawn = true;
            if little.sign_in.is_none() {
                self.browser.little_drawn(cx);
            }
        }
    }

    fn little_spaces_menu(&mut self, cx: &mut Context<Self>) {
        let Some(little) = self.little.as_ref() else {
            return;
        };
        let spaces = (little.spaces.iter())
            .map(|each| BarSpace {
                space: each.id,
                name: each.name.clone(),
                swatch: self.swatch_of(each.theme, each.color),
            })
            .collect();
        let end = self.little_end(cx);
        let right = end
            .chevron
            .right()
            .min(self.viewport.width - px(LITTLE_SPACES_EDGE));
        let width = px(LITTLE_SPACES_WIDTH).min(right);
        let top = end.chevron.bottom() + px(LITTLE_SPACES_BELOW);
        let at = Bounds::new(point(right - width, top), size(width, px(ROW_HEIGHT)));
        self.browser.spaces_menu(spaces, at, cx);
    }

    pub(super) fn little_open_words(&self, cx: &App) -> (SharedString, Option<SharedString>) {
        let name = self
            .spaces
            .first()
            .map(|own| own.name.clone())
            .unwrap_or_default();
        let key = super::user_keys(cx)
            .label(Command::OpenInMainWindow)
            .map(Into::into);
        (format!("Open in {name}").into(), key)
    }

    pub(super) fn little_end(&self, cx: &App) -> BarEnd {
        let right = self.viewport.width - px(WINDOW_BUTTONS[0].0 - NAV_SIZE / 2.);
        let top = px(NAV_TOP);
        let plate =
            |left: Pixels, width: f32| Bounds::new(point(left, top), size(px(width), px(NAV_SIZE)));
        let chevron = plate(right - px(LITTLE_CHEVRON), LITTLE_CHEVRON);
        let line = chevron.left() - px(1.);
        let (words, key) = self.little_open_words(cx);
        let system = gpui::WindowTextSystem::new(cx.text_system().clone());
        let measured = text_width(&words, text::BODY, FontWeight::MEDIUM, &system)
            + key.map_or(0., |key| {
                LITTLE_OPEN_GAP + text_width(&key, text::BODY, FontWeight::NORMAL, &system)
            });
        let width = (2. * LITTLE_OPEN_PAD + measured).min(LITTLE_OPEN_MAX);
        let words = plate(line - px(width), width);
        let middle = px(NAV_TOP + NAV_SIZE / 2.);
        let copy = point(words.left() - px(LITTLE_COPY_GAP + NAV_SIZE / 2.), middle);
        let profile = point(copy.x - px(PITCH), middle);
        BarEnd {
            chevron,
            line,
            words,
            copy,
            profile,
        }
    }

    fn little_profiles(&self) -> Option<Vec<(u64, SharedString, bool)>> {
        let own = self.spaces.first()?.profile;
        let profiles = self
            .profiles
            .iter()
            .map(|(id, name)| (*id, name.clone(), *id == own));
        Some(profiles.collect()).filter(|profiles: &Vec<_>| profiles.len() > 1)
    }

    fn little_profile_menu(&mut self, cx: &mut Context<Self>) {
        let Some(profiles) = self.little_profiles() else {
            return;
        };
        let entries = (profiles.iter())
            .map(|(_, name, own)| MenuEntry::named(name.clone(), true).checked(*own))
            .collect();
        let plate = self.little_end(cx).profile;
        let at = point(
            plate.x - px(NAV_SIZE / 2.),
            plate.y + px(NAV_SIZE / 2. + 4.),
        );
        let shell = cx.weak_entity();
        self.browser.context_menu(
            entries,
            at,
            false,
            self.menu_look(),
            Box::new(move |chosen, cx| {
                let Some(&(profile, ..)) = chosen.and_then(|index| profiles.get(index)) else {
                    return;
                };
                log!("browser: little profile {profile} via bar");
                shell
                    .update(cx, |shell, cx| {
                        let url = shell.url(shell.selected);
                        shell.browser.little_profile(profile, &url, cx)
                    })
                    .ok();
            }),
            cx,
        );
    }

    pub fn set_little_closing(&mut self, closing: bool, cx: &mut Context<Self>) {
        if let Some(little) = &mut self.little
            && little.closing != closing
        {
            little.closing = closing;
            log!("browser: little bar closing {closing}");
            cx.notify();
        }
    }

    pub(super) fn little_bar_title(&self, tab: u64, site: &str, url: &str) -> SharedString {
        if self.little.as_ref().is_some_and(|little| little.closing) {
            return "Signed in, closing".into();
        }
        match tab {
            0 => SharedString::default(),
            _ => Some(self.title(tab))
                .filter(|title| title.as_ref() != site && title.as_ref() != host(url))
                .unwrap_or_default(),
        }
    }

    pub fn little_sent(&mut self, tab: u64, cx: &mut Context<Self>) {
        if let Some(little) = &mut self.little {
            little.sent.push(tab);
            cx.notify();
        }
    }

    pub(super) fn little_sent_asks(&self) -> Option<(u64, &PageDialog)> {
        let little = self.little.as_ref()?;
        (little.sent.iter()).find_map(|tab| {
            let dialog = self.page_dialogs.get(tab)?;
            (dialog.kind == DialogKind::OpenApp).then_some((*tab, dialog))
        })
    }

    pub(super) fn little_card(&self, card: Bounds<Pixels>) -> Bounds<Pixels> {
        if self.little.is_none() || self.page_fullscreen {
            return card;
        }
        let asked = (self.question().is_some())
            .then(|| self.question_drawn.get())
            .flatten();
        let top = match asked {
            Some(question) => question.bottom() + px(CARD_INSET),
            None if self.is_sign_in() => px(crate::tokens::shell::SIGN_IN_BAR),
            None => px(LITTLE_BAR),
        };
        Bounds::new(
            point(card.origin.x, top),
            size(card.size.width, card.bottom() - top),
        )
    }

    fn little_title_bounds(&self, cx: &App) -> Bounds<Pixels> {
        let end = self.little_end(cx);
        let first = if self.little_profiles().is_some() {
            end.profile
        } else {
            end.copy
        };
        let right = first.x - px(NAV_SIZE / 2. + GAP);
        Bounds::new(
            point(px(SIDEBAR_BUTTON_X), px(NAV_TOP)),
            size(right - px(SIDEBAR_BUTTON_X), px(NAV_SIZE)),
        )
    }

    pub(super) fn little_field_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        (self.little.as_ref())
            .filter(|little| little.sign_in.is_none())
            .map(|_| self.little_title_bounds(cx))
    }

    pub(super) fn little_bar_bounds(&self) -> Bounds<Pixels> {
        let width = px(LITTLE_WIDTH).min(self.viewport.width);
        let left = (self.viewport.width - width) / 2.;
        let top = self.viewport.height * LITTLE_DOWN;
        Bounds::new(
            point(left, top),
            size(width, px(crate::tokens::command_bar::HEIGHT)),
        )
    }

    pub(super) fn little_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.little.is_none() || self.is_sign_in() || self.page_fullscreen {
            return None;
        }
        let tab = self.selected;
        let url = self.url(tab);
        let row = self.little_title_bounds(cx);
        if let Some(little) = &self.little
            && little.title.replace(Some(row)) != Some(row)
        {
            log!(
                "browser: little bar title ends at {:.0} {:.0}",
                f32::from(row.right()),
                f32::from(row.center().y)
            );
        }
        let (shown, overflow) = self.shown_actions();
        if let Some(little) = &self.little {
            let ids = (self.extension_actions.iter().take(shown))
                .map(|action| action.id.as_ref())
                .chain(overflow.then_some("more"))
                .collect::<Vec<_>>()
                .join(" ");
            if little.drew_actions.borrow().as_deref() != Some(ids.as_str()) {
                log!("browser: little bar drew actions {ids}");
                little.drew_actions.replace(Some(ids));
            }
        }
        let actions = px((shown + overflow as usize) as f32 * URL_BUTTON_SIZE);
        let bounds = Bounds::new(row.origin, size(row.size.width - actions, row.size.height));
        let end = self.little_end(cx);
        let (site, site_color) = self.url_words(tab, &url, 1.);
        let on_plate = (tab == 0).then(|| self.palette.gray_on_plate(URL_PLACEHOLDER));
        let icon = (tab != 0).then(|| self.tabs.get(&tab).and_then(|tab| tab.favicon.clone()));
        let title = self.little_bar_title(tab, &site, &url);
        let closing = self.little.as_ref().is_some_and(|little| little.closing);
        let title = div()
            .id("little-title")
            .when(self.a11y, |title| title.button_named(site.clone()))
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .pl(px((NAV_SIZE - FAVICON_DRAWN) / 2.))
            .pr(px(GAP))
            .flex()
            .items_center()
            .gap(px(GAP))
            .rounded(px(NAV_RADIUS))
            .block_mouse_except_scroll()
            .group(BAR)
            .hover(|style| style.bg(self.palette.hovered_plate()))
            .text_size(px(text::BODY))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| shell.pressed_bar_target(cx)),
            )
            .on_click(cx.listener(|shell, _, _, cx| {
                shell.clicked_bar_target(Command::EditUrl, "little bar", cx)
            }))
            .children(icon.map(|icon| div().flex_none().child(favicon(&self.palette, icon))))
            .child(
                div()
                    .when(!closing, |site| site.flex_shrink_0())
                    .when(closing, |site| site.min_w(px(0.)))
                    .max_w(relative(0.5))
                    .truncate()
                    .text_color(site_color)
                    .when_some(on_plate, |site, ink| {
                        site.group_hover(BAR, move |style| style.text_color(ink))
                    })
                    .child(site),
            )
            .child(
                div()
                    .when(!closing, |title| title.flex_1().min_w(px(0.)))
                    .when(closing, |title| title.flex_none().max_w(relative(1.)))
                    .truncate()
                    .text_color(self.palette.text(TITLE))
                    .child(title),
            );
        let glyph = self.palette.glyph(NAV);
        let button = |id: &'static str,
                      middle: Point<Pixels>,
                      command: Option<Command>,
                      name: &'static str,
                      cx: &mut Context<Self>| {
            let button = div()
                .id(id)
                .when(self.a11y, |button| button.button_named(name))
                .absolute()
                .left(middle.x - px(NAV_SIZE / 2.))
                .top(middle.y - px(NAV_SIZE / 2.))
                .size(px(NAV_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(NAV_RADIUS))
                .block_mouse_except_scroll()
                .hover(|style| style.bg(self.palette.plate(NAV_HOVERED)));
            match command {
                Some(command) => self.with_tooltip(button, command, TipSide::Under, cx),
                None => button,
            }
        };
        let copy = button(
            "little-copy",
            end.copy,
            Some(Command::CopyUrl),
            "Copy URL",
            cx,
        )
        .on_click(cx.listener(|shell, _, _, cx| shell.copy_url_from_button(cx)))
        .child(self.swaps.glyph(
            Swapped::CopyUrl,
            if self.url_copied.is_some() {
                CHECK
            } else {
                LINK
            },
            LITTLE_GLYPH,
            glyph,
            cx,
        ));
        let half = |id: &'static str, bounds: Bounds<Pixels>| {
            div()
                .id(id)
                .absolute()
                .left(bounds.left())
                .top(bounds.top())
                .w(bounds.size.width)
                .h(bounds.size.height)
                .flex()
                .items_center()
                .justify_center()
                .block_mouse_except_scroll()
                .hover(|style| style.bg(self.palette.plate(NAV_HOVERED)))
        };
        let (words, key) = self.little_open_words(cx);
        let open =
            half("little-open", end.words)
                .when(self.a11y, |button| button.button_named(words.clone()))
                .px(px(LITTLE_OPEN_PAD))
                .gap(px(LITTLE_OPEN_GAP))
                .rounded_l(px(NAV_RADIUS))
                .text_size(px(text::BODY))
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.run(Command::OpenInMainWindow, "little bar", cx)
                }))
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(self.palette.text(LITTLE_OPEN))
                        .child(words),
                )
                .children(key.map(|key| {
                    div()
                        .flex_none()
                        .text_color(self.palette.text(LITTLE_OPEN_KEY))
                        .child(key)
                }));
        let line = div()
            .absolute()
            .left(end.line)
            .top(px(NAV_TOP + (NAV_SIZE - LITTLE_SPLIT) / 2.))
            .w(px(1.))
            .h(px(LITTLE_SPLIT))
            .bg(self.palette.plate(LITTLE_SPLIT_LINE));
        let spaces = half("little-spaces", end.chevron)
            .when(self.a11y, |button| {
                button.button_named("Open in Another Space")
            })
            .rounded_r(px(NAV_RADIUS))
            .on_click(cx.listener(|shell, _, _, cx| shell.little_spaces_menu(cx)))
            .child(
                svg()
                    .path("icons/chevron-down.svg")
                    .size(px(LITTLE_CHEVRON_GLYPH))
                    .text_color(glyph),
            );
        let profile = self.little_profiles().map(|_| {
            let at = Some(end.profile);
            if let Some(little) = self
                .little
                .as_ref()
                .filter(|little| little.picker_at.get() != at)
            {
                little.picker_at.set(at);
                let (x, y) = (f32::from(end.profile.x), f32::from(end.profile.y));
                log!("browser: little profile picker at {x:.0} {y:.0}");
            }
            button("little-profile", end.profile, None, "Profile", cx)
                .on_click(cx.listener(|shell, _, _, cx| shell.little_profile_menu(cx)))
                .child(
                    svg()
                        .path("icons/user.svg")
                        .size(px(LITTLE_GLYPH))
                        .text_color(glyph),
                )
        });
        let bar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(LITTLE_BAR));
        let extensions = (actions > px(0.)).then(|| {
            let top = row.top() + (row.size.height - px(URL_BUTTON_SIZE)) / 2.;
            div()
                .absolute()
                .left(row.right() - actions - px(URL_BUTTON_INSET))
                .top(top - px(URL_BUTTON_INSET))
                .w(actions + px(2. * URL_BUTTON_INSET))
                .h(px(URL_BUTTON_SIZE + 2. * URL_BUTTON_INSET))
                .children(self.action_buttons(cx))
        });
        Some(
            bar.child(title)
                .children(extensions)
                .children(profile)
                .child(copy)
                .child(open)
                .child(line)
                .child(spaces),
        )
    }
}

pub(super) fn little_runs(command: Command) -> bool {
    matches!(
        command,
        Command::NewLittleWindow | Command::ToggleDeveloperMode
    ) || (super::commands::private_runs(command)
        && !matches!(
            command,
            Command::NewTab
                | Command::SearchTabs
                | Command::NextTab
                | Command::PreviousTab
                | Command::SelectTab(_)
                | Command::SelectLastTab
                | Command::DuplicateTab
                | Command::RenameTab
                | Command::RevealTab
                | Command::Clear
                | Command::SortBySite
                | Command::SortIntoFolders
                | Command::ToggleSidebar
                | Command::MoveSidebar
                | Command::AddSplit
                | Command::ViewLibrary
                | Command::ViewDownloads
                | Command::ViewMedia
        ))
}
