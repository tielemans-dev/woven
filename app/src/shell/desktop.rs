use crate::tokens::shell::extensions::{
    ACTION_DIMMED, ACTION_ICON, BADGE_COLOR, BADGE_HEIGHT, BADGE_RADIUS, BADGE_TEXT,
    BADGE_TEXT_COLOR,
};
use crate::tokens::{desktop as type_size, radius, text};
use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyElement, Bounds, Context, FontWeight, MouseButton, Pixels, SharedString, canvas, div, img,
    point, prelude::*, px, rgb, rgba,
};
use woven_ui::button::icon_button;
use woven_ui::icon::{Icon, icon};
use woven_ui::tokens::Theme;

use super::{Command, Shell, Tone, host};
use crate::woven2_settings::Ui2Prefs;
mod strip;

pub const TOOLBAR: f32 = 40.;
pub const STRIP: f32 = 36.;
const ACTION: f32 = 26.;
const ACTIONS_FROM: f32 = 680.;
const PUZZLE: &str = "toolbar-extensions";
const SHORTCUTS: &str = "chrome://extensions/shortcuts";

type Places = Rc<RefCell<Vec<(SharedString, Bounds<Pixels>)>>>;

fn fit_actions(width: f32, count: usize) -> usize {
    (((width - ACTIONS_FROM) / (ACTION + 3.)).floor().max(0.) as usize).min(count)
}

fn placed(places: &Places, key: SharedString) -> impl gpui::IntoElement {
    let places = places.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, _, _| places.borrow_mut().push((key.clone(), bounds)),
    )
    .absolute()
    .size_full()
}

#[derive(Default)]
pub(super) struct Desktop {
    pub ask: super::ask::Sessions,
    strip: strip::State,
    pub active: bool,
    pub focus_after: Option<u64>,
    pub after: Option<u64>,
    pub stacked_preview: bool,
    pub horizontal: bool,
    pub rail_expanded: Option<bool>,
    pub full_url: bool,
    pub hide_capture_menu: bool,
    pub show_title: bool,
    places: Places,
}

impl Shell {
    pub fn desktop_layout(
        &mut self,
        horizontal: bool,
        full_url: bool,
        show_title: bool,
        show_capture_menu: bool,
        cx: &mut Context<Self>,
    ) {
        if self.desktop.hide_capture_menu == show_capture_menu {
            self.desktop.hide_capture_menu = !show_capture_menu;
            self.update_menus(cx);
        }
        if self.desktop.active
            && self.desktop.horizontal == horizontal
            && self.desktop.full_url == full_url
            && self.desktop.show_title == show_title
        {
            cx.notify();
            return;
        }
        self.desktop.strip = strip::State::default();
        self.desktop.active = true;
        self.set_sidebar_right(false, cx);
        self.desktop.horizontal = horizontal;
        self.desktop.full_url = full_url;
        self.update_menus(cx);
        self.desktop.show_title = show_title;
        self.lay_out_page(cx);
        cx.notify();
    }

    pub fn new_tab_position(&self, cx: &gpui::App) -> Option<(u64, usize)> {
        let space = self.shown_space()?;
        if let Some(tab) = self.desktop.after
            && let Some(index) = space.today.iter().position(|&id| id == self.row_of(tab))
        {
            let folder = space.folder_of(tab);
            let above = &space.today[..index];
            let at = if folder == 0 {
                index
            } else {
                above
                    .iter()
                    .filter(|&&id| space.folder_of(id) == folder)
                    .count()
            };
            return Some((folder, at + self.panes(tab).len()));
        }
        let last = cx
            .try_global::<Ui2Prefs>()
            .is_some_and(|p| p.tab_edge == woven_ui::settings::TabEdge::Last);
        last.then_some((0, space.today.len()))
    }

    pub fn personal_profile(&self) -> Option<u64> {
        let space = self.shown_space()?;
        (!self.private
            && self.little.is_none()
            && !self.is_sign_in()
            && space.agent.is_empty()
            && space.profile != 0)
            .then_some(space.profile)
    }

    pub fn vault_origin(&self) -> Option<String> {
        self.personal_profile()?;
        if self.new_tab || self.selected == 0 {
            return None;
        }
        let page = self.page(self.selected);
        if page.loading
            || page.unloaded
            || page.trouble != super::Trouble::Fine
            || page.system_engine
        {
            return None;
        }
        let url = url::Url::parse(&page.url).ok()?;
        (url.scheme() == "https" && url.username().is_empty() && url.password().is_none())
            .then(|| url.origin().ascii_serialization())
    }

    pub(super) fn page_tint(&self, cx: &gpui::App) -> Option<u32> {
        if self.private || !cx.try_global::<Ui2Prefs>().is_some_and(|p| p.page_tint) {
            return None;
        }
        let protections = crate::agents::global(cx).and_then(|agents| {
            agents
                .read(cx)
                .site_protections(self.space(), &self.page(self.selected).url)
        });
        self.tab_bar_color(self.selected, protections)
    }

    pub(super) fn chrome_dark(&self) -> bool {
        self.private || self.system_tone == Tone::Dark
    }

    pub fn chrome_color(&self) -> Option<u32> {
        if self.private {
            return None;
        }
        let space = self.space();
        let theme = self.theme_of(space);
        theme
            .map(|theme| theme.shown(self.chrome_dark()).main_color())
            .or_else(|| self.spaces.iter().find(|each| each.id == space)?.color)
    }

    pub fn set_chrome_color(&mut self, color: Option<u32>, cx: &mut Context<Self>) {
        let space = self.space();
        log!("browser: space color {color:06x?}");
        self.browser.set_space_theme(space, "", cx);
        self.browser.set_space_color(space, color, cx);
        cx.notify();
    }

    pub(super) fn body(&self, cx: &gpui::App) -> Option<gpui::Div> {
        self.rail_width?;
        let theme = Theme::of(self.chrome_dark());
        let color = woven_ui::glass::body(theme, self.chrome_color(), self.page_tint(cx));
        Some(
            div()
                .absolute()
                .size_full()
                .rounded(px(self.window_corner()))
                .bg(rgba(color)),
        )
    }

    pub fn tab_bar_color(&self, tab: u64, protections: Option<(bool, bool)>) -> Option<u32> {
        if protections != Some((false, false))
            || self.new_tab
            || tab != self.selected
            || self.private
            || self.little.is_some()
            || self.is_sign_in()
            || !self.shown_space()?.agent.is_empty()
        {
            return None;
        }
        let page = self.page(tab);
        if page.loading
            || page.unloaded
            || !(page.url.starts_with("https://") || page.url.starts_with("http://"))
        {
            return None;
        }
        self.tab_background(tab)
    }

    pub fn toolbar_height(&self) -> f32 {
        if !self.has_toolbar() {
            return 0.;
        }
        TOOLBAR + if self.desktop.horizontal { STRIP } else { 0. }
    }

    pub(super) fn has_toolbar(&self) -> bool {
        self.desktop.active && !self.page_fullscreen && self.little.is_none()
    }

    pub(super) fn below_toolbar(&self, mut card: Bounds<Pixels>) -> Bounds<Pixels> {
        if self.has_toolbar() {
            let top = (px(self.toolbar_height()) - card.top())
                .min(card.size.height)
                .max(px(0.));
            card.origin.y += top;
            card.size.height -= top;
            card.size.width -= px(self.ask_width(f32::from(card.size.width)));
        }
        card
    }

    fn toolbar_menu(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        use super::{MenuAction, MenuEntry};
        use crate::woven2_settings::{save_ui2_prefs, ui2_prefs};
        let mut prefs = ui2_prefs(cx);
        let mut items: Vec<(MenuEntry, MenuAction)> = Vec::new();
        let mut option = |label, field: fn(&mut Ui2Prefs) -> &mut bool| {
            let checked = *field(&mut prefs);
            items.push((
                MenuEntry::new(label, true).checked(checked),
                Box::new(move |_, cx| {
                    let mut prefs = ui2_prefs(cx);
                    *field(&mut prefs) = !checked;
                    save_ui2_prefs(prefs, cx);
                }),
            ));
        };
        if !self.private {
            option("Vault", |p| &mut p.toolbar_passwords);
        }
        option("Downloads", |p| &mut p.toolbar_downloads);
        option("Extensions", |p| &mut p.toolbar_extensions);
        option(crate::product::ASK, |p| &mut p.toolbar_ask);
        items.push((MenuEntry::line(), Box::new(|_, _| {})));
        items.push((
            MenuEntry::new("Restore Toolbar Defaults", true),
            Box::new(|_, cx| {
                let mut prefs = ui2_prefs(cx);
                prefs.restore_toolbar();
                save_ui2_prefs(prefs, cx);
            }),
        ));
        self.show_menu_in(items, at, None, false, cx);
    }

    pub(super) fn toolbar_anchor(&self, id: &str) -> Option<Bounds<Pixels>> {
        if !self.has_toolbar() {
            return None;
        }
        let places = self.desktop.places.borrow();
        let find = |key: &str| {
            places
                .iter()
                .find(|(at, _)| at == key)
                .map(|(_, bounds)| *bounds)
        };
        Some(find(id).or_else(|| find(PUZZLE)).unwrap_or_else(|| {
            let corner = point(self.viewport.width - px(8.), px(self.toolbar_height()));
            Bounds::new(corner, Default::default())
        }))
    }

    fn extensions_menu(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        use super::{MenuAction, MenuEntry};
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let known = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        let tiles: Vec<_> = known
            .iter()
            .filter(|extension| extension.runs(self.private))
            .collect();
        let tab = self.selected;
        let mut items: Vec<(MenuEntry, MenuAction)> = Vec::new();
        if tiles.is_empty() {
            items.push((MenuEntry::new("No Extensions", false), Box::new(|_, _| {})));
        }
        for tile in &tiles {
            let id = tile.id.clone();
            let action = self
                .extension_actions
                .iter()
                .chain(&self.unpinned_actions)
                .find(|a| a.id == id);
            let enabled = tab != 0 && action.is_none_or(|a| a.enabled);
            items.push((
                MenuEntry::named(tile.name.clone(), enabled),
                Box::new(move |shell, cx| {
                    if tab == shell.selected
                        && shell.shown_space().is_some_and(|p| p.profile == profile)
                    {
                        shell.run_extension(&id, cx);
                    }
                }),
            ));
        }
        items.push((MenuEntry::line(), Box::new(|_, _| {})));
        if !tiles.is_empty() {
            let parent = items.len();
            items.push((MenuEntry::new("Pin to Toolbar", true), Box::new(|_, _| {})));
            for tile in &tiles {
                let id = tile.id.clone();
                let mut entry = MenuEntry::named(tile.name.clone(), true).checked(tile.pinned);
                entry.parent = Some(parent);
                items.push((
                    entry,
                    Box::new(move |shell, cx| {
                        if shell.shown_space().is_some_and(|p| p.profile == profile) {
                            shell.toggle_pinned(&id, cx);
                        }
                    }),
                ));
            }
        }
        items.push((
            MenuEntry::new("Keyboard Shortcuts…", true),
            Box::new(|shell, cx| shell.browser.open_extension_options(SHORTCUTS, cx)),
        ));
        items.push((
            MenuEntry::new("Manage Extensions…", true),
            Box::new(|shell, cx| shell.browser.manage_extensions(None, cx)),
        ));
        self.show_menu_in(items, at, None, false, cx);
    }

    fn toolbar_actions(
        &self,
        width: f32,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl Iterator<Item = AnyElement> {
        let shown = fit_actions(width, self.extension_actions.len());
        let profile = self.shown_space().map_or(0, |space| space.profile);
        let known = self.extensions.get(&profile).map_or(&[][..], Vec::as_slice);
        let actions: Vec<_> = self
            .extension_actions
            .iter()
            .filter(|a| {
                known
                    .iter()
                    .any(|e| e.id == a.id && e.pinned && e.runs(self.private))
            })
            .take(shown)
            .cloned()
            .collect();
        actions.into_iter().map(move |action| {
            let (id, menu_id, look_id) = (action.id.clone(), action.id.clone(), action.id.clone());
            let probe = SharedString::from(format!("toolbar-action-{}", action.id));
            let places = self.desktop.places.clone();
            let color = match action.badge_color {
                0 => rgb(BADGE_COLOR),
                argb => rgba(argb << 8 | argb >> 24),
            };
            let text = action.badge.clone();
            let badge = move || {
                (!text.is_empty()).then(|| {
                    div()
                        .absolute()
                        .right(px(1.))
                        .bottom(px(1.))
                        .h(px(BADGE_HEIGHT))
                        .min_w(px(BADGE_HEIGHT))
                        .px(px(2.))
                        .rounded(px(BADGE_RADIUS))
                        .bg(color)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(BADGE_TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(BADGE_TEXT_COLOR))
                        .child(text.clone())
                })
            };
            let (icon, enabled, title) =
                (action.icon.clone(), action.enabled, action.title.clone());
            let button =
                woven_ui::skin::button(probe.clone(), theme.ink, px(ACTION / 2.), move |_| {
                    div()
                        .relative()
                        .size(px(ACTION))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(ACTION / 2.))
                        .hover(|look| look.bg(rgba(theme.fill)))
                        .children(icon.clone().map(|icon| {
                            img(icon)
                                .size(px(ACTION_ICON))
                                .when(!enabled, |icon| icon.opacity(ACTION_DIMMED))
                        }))
                        .children(badge())
                        .child(placed(&places, look_id.clone()))
                        .children(woven_ui::probe::track(probe.clone(), title.clone()))
                })
                .aria_label(action.title.clone())
                .on_press(cx.listener(move |shell, _, _, cx| shell.run_extension(&id, cx)));
            div()
                .flex_none()
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |shell, event: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        shell.action_menu(menu_id.clone(), event.position, cx);
                    }),
                )
                .child(button)
                .into_any_element()
        })
    }

    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_toolbar() {
            return None;
        }
        self.desktop.places.borrow_mut().clear();
        let prefs = cx.try_global::<Ui2Prefs>().cloned().unwrap_or_default();
        let theme = Theme::of(self.chrome_dark());
        if let Some(tab) = self.desktop.ask.private_step(cx) {
            let origin = url::Url::parse(&self.page(tab).url)
                .ok()
                .filter(|url| {
                    matches!(url.scheme(), "http" | "https") && self.browser.shown_now() == tab
                })
                .map_or_else(
                    || "Checking address…".to_string(),
                    |url| url.origin().ascii_serialization(),
                );
            return Some(
                div()
                    .absolute()
                    .left(px(self.card_left()))
                    .top_0()
                    .right_0()
                    .h(px(self.toolbar_height()))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(15.))
                    .text_size(px(text::BODY))
                    .text_color(rgba(theme.ink))
                    .child(icon(Icon::EyeOff, 15., theme.ink2))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .children(woven_ui::probe::track("private-site", origin.clone()))
                            .child(origin),
                    )
                    .child(div().text_color(rgba(theme.ink2)).child("Private step"))
                    .into_any_element(),
            );
        }
        let tab = self.selected;
        let page = self.page(tab);
        let title = self.title(tab);
        let address: SharedString =
            match (page.url.is_empty() || self.new_tab, self.desktop.full_url) {
                (true, _) => "Search or type a URL".into(),
                (_, true) => page.url.clone(),
                _ => host(&page.url).into(),
            };
        let width = f32::from(self.viewport.width) - self.card_left();
        let control = |id: &'static str, shape, label, command, enabled| {
            div()
                .flex_none()
                .opacity(if enabled { 1. } else { 0.4 })
                .child(
                    icon_button(id, theme, shape, label)
                        .disabled(!enabled)
                        .on_press(
                            cx.listener(move |shell, _, _, cx| shell.run(command, "toolbar", cx)),
                        ),
                )
        };
        let nav = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(1.))
            .child(control(
                "toolbar-back",
                Icon::ChevronLeft,
                "Back",
                Command::Back,
                !self.new_tab && page.can_go_back,
            ))
            .child(control(
                "toolbar-forward",
                Icon::ChevronRight,
                "Forward",
                Command::Forward,
                !self.new_tab && page.can_go_forward,
            ))
            .child(if !self.new_tab && page.loading {
                control("toolbar-stop", Icon::Close, "Stop", Command::Stop, true)
            } else {
                control(
                    "toolbar-reload",
                    Icon::Reload,
                    "Reload",
                    Command::Reload,
                    tab != 0 && !self.new_tab,
                )
            });
        let location = div()
            .id("toolbar-address")
            .relative()
            .role(gpui::Role::Button)
            .aria_label("Edit address")
            .children(woven_ui::probe::track("toolbar-address", address.clone()))
            .flex()
            .min_w_0()
            .flex_1()
            .items_center()
            .overflow_hidden()
            .h(px(29.))
            .gap(px(8.))
            .rounded(px(radius::CONTROL))
            .px(px(6.))
            .hover(|s| s.bg(rgba(theme.fill)))
            .text_size(px(text::BODY))
            .text_color(rgba(if tab == 0 || self.new_tab {
                theme.ink3
            } else {
                theme.ink
            }))
            .when(self.private, |el| {
                el.child(icon(Icon::EyeOff, 15., theme.ink2))
            })
            .child(
                div()
                    .min_w_0()
                    .max_w(gpui::relative(if self.desktop.full_url {
                        1.
                    } else {
                        0.65
                    }))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(address),
            )
            .when(
                tab != 0
                    && !self.new_tab
                    && self.desktop.show_title
                    && !self.desktop.full_url
                    && width > 490.
                    && !title.is_empty(),
                |el| {
                    el.child(div().flex_none().h(px(16.)).w(px(1.)).bg(rgba(theme.ink4)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgba(theme.ink2))
                                .child(title),
                        )
                },
            )
            .on_click(cx.listener(|shell, _, _, cx| shell.run(Command::EditUrl, "toolbar", cx)));
        let ask = div()
            .id("toolbar-ask")
            .role(gpui::Role::Button)
            .aria_label(crate::product::ASK)
            .relative()
            .children(woven_ui::probe::track("toolbar-ask", crate::product::ASK))
            .h(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .px(px(10.))
            .gap(px(5.))
            .text_size(px(type_size::ACTION))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(theme.ink))
            .bg(rgba(theme.fill2))
            .rounded_full()
            .hover(|s| s.bg(rgba(theme.ink4)))
            .child(woven_ui::field::knot(theme.ink, 15.))
            .when(width > 475., |el| {
                el.child(if self.private {
                    "Private Ask"
                } else {
                    crate::product::ASK
                })
            })
            .on_click(cx.listener(|shell, _, _, cx| shell.run(Command::AskPage, "toolbar", cx)));
        let recording = crate::agents::global(cx).and_then(|a| a.read(cx).history_indicator());
        let toolbar = div()
            .id("browser-toolbar")
            .role(gpui::Role::Toolbar)
            .aria_label("Browser")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|shell, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    shell.toolbar_menu(event.position, cx);
                }),
            )
            .flex()
            .flex_none()
            .items_center()
            .h(px(TOOLBAR))
            .w_full()
            .px(px(8.))
            .gap(px(3.))
            .child(nav)
            .when(tab != 0 && !self.new_tab && width > 410., |el| {
                el.child(control(
                    "toolbar-site",
                    Icon::Tune,
                    "Site Controls",
                    Command::SiteControls,
                    true,
                ))
            })
            .child(location)
            .when(
                tab != 0
                    && width > 585.
                    && !self.new_tab
                    && (self.panes(tab).len() > 1 || self.can_add_pane(false)),
                |el| {
                    el.child(
                        icon_button("toolbar-split", theme, Icon::Split, "Split View").on_press(
                            cx.listener(|me, _, window, cx| {
                                me.split_picker(window.mouse_position(), cx)
                            }),
                        ),
                    )
                },
            )
            .when(
                width > 650. && prefs.toolbar_passwords && !self.private,
                |el| {
                    el.child(
                        icon_button(
                            "toolbar-passwords",
                            theme,
                            Icon::Lock,
                            crate::product::VAULT,
                        )
                        .on_press(cx.listener(|shell, _, _, cx| shell.browser.vault_settings(cx))),
                    )
                },
            )
            .when(width > 610. && prefs.toolbar_downloads, |el| {
                el.child(control(
                    "toolbar-downloads",
                    Icon::Download,
                    "Downloads",
                    Command::ViewDownloads,
                    true,
                ))
            })
            .when(
                prefs.toolbar_extensions && !self.new_tab && tab != 0,
                |el| el.children(self.toolbar_actions(width, theme, cx)),
            )
            .when(width > 540. && prefs.toolbar_extensions, |el| {
                el.child(
                    div()
                        .relative()
                        .flex_none()
                        .child(placed(&self.desktop.places, PUZZLE.into()))
                        .child(
                            icon_button(PUZZLE, theme, Icon::Puzzle, "Extensions").on_press(
                                cx.listener(|shell, _, window, cx| {
                                    let at = shell
                                        .desktop
                                        .places
                                        .borrow()
                                        .iter()
                                        .find(|(key, _)| key == PUZZLE)
                                        .map_or(window.mouse_position(), |(_, bounds)| {
                                            bounds.bottom_left()
                                        });
                                    shell.extensions_menu(at, cx);
                                }),
                            ),
                        ),
                )
            })
            .when(!self.private, |el| {
                el.children(recording.map(|active| {
                    icon_button(
                        "toolbar-history",
                        theme,
                        if active { Icon::History } else { Icon::Pause },
                        if active {
                            "Local context on"
                        } else {
                            "Local context paused"
                        },
                    )
                    .on_press(cx.listener(|s, _, _, cx| s.browser.context_settings(cx)))
                }))
            })
            .when(self.private && self.browser.temporary_session(), |el| {
                let name = if width > 540. {
                    "End temporary session…"
                } else {
                    "End session…"
                };
                el.child(
                    woven_ui::button::button(
                        "toolbar-end-temporary",
                        theme,
                        name,
                        woven_ui::button::Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, _, cx| me.browser.end_temporary_session(cx))),
                )
            })
            .when(prefs.toolbar_ask, |el| el.child(ask));
        Some(
            div()
                .absolute()
                .left(px(self.card_left()))
                .top_0()
                .right_0()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(self.desktop.horizontal, |el| {
                    el.child(self.tab_strip(width, &prefs, theme, cx))
                })
                .child(toolbar)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[gpui::test]
    fn a_vault_filter_only_uses_the_current_regular_https_origin(cx: &mut gpui::TestAppContext) {
        use crate::shell::{Folders, Page, Shell, Trouble, recorder::Recorder};
        use gpui::AppContext as _;
        let host = std::rc::Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        let page = Page {
            url: "https://orchard.example.test:8443/path?q=fixture#local".into(),
            ..Page::default()
        };
        shell.update(cx, |s, cx| {
            s.set_spaces(
                vec![(1, "One".into(), None, 7, "".into(), "".into(), "".into())],
                cx,
            );
            s.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            s.set_space(1, cx);
            s.set_selected(10, cx);
            for other in [
                Page {
                    url: "http://orchard.example.test".into(),
                    ..page.clone()
                },
                Page {
                    url: "https://name@orchard.example.test".into(),
                    ..page.clone()
                },
                Page {
                    url: "file:///example".into(),
                    ..page.clone()
                },
                Page {
                    trouble: Trouble::Crashed,
                    ..page.clone()
                },
                Page {
                    loading: true,
                    ..page.clone()
                },
                Page {
                    unloaded: true,
                    ..page.clone()
                },
            ] {
                s.set_page(10, other, cx);
                assert_eq!(s.vault_origin(), None);
            }
            s.set_page(10, page.clone(), cx);
            assert_eq!(
                s.vault_origin().as_deref(),
                Some("https://orchard.example.test:8443")
            );
            s.set_new_tab(true, cx);
            assert_eq!(s.vault_origin(), None);
        });
        let private = cx.new(|cx| Shell::private_window(host, 1, "Private".into(), 7, cx));
        private.update(cx, |s, cx| {
            s.set_selected(11, cx);
            s.set_page(11, page, cx);
            assert_eq!(s.vault_origin(), None);
        });
    }

    #[test]
    fn pinned_actions_give_way_before_the_address_does() {
        assert_eq!(super::fit_actions(600., 4), 0);
        assert_eq!(super::fit_actions(680., 4), 0);
        assert_eq!(super::fit_actions(710., 4), 1);
        assert_eq!(super::fit_actions(800., 4), 4);
        assert_eq!(super::fit_actions(2000., 2), 2);
    }
}
