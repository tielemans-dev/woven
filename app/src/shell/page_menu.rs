use gpui::{Context, Pixels, Point, SharedString};

use super::{Command, MenuEntry, Shell};
use crate::bc::BC_PAGE_MENU_PREVIEW_LINK;

#[derive(Clone, Debug, PartialEq)]
pub struct PageMenuItem {
    pub command: i32,
    pub title: SharedString,
    pub parent: Option<usize>,
    pub enabled: bool,
    pub checked: bool,
}

const NEW_TAB: i32 = 50100;
const COPY_LINK: i32 = 50104;
const SPLIT: i32 = 50111;
const INSPECT: i32 = 50162;

fn named(command: i32, mac: bool) -> Option<(&'static str, &'static str)> {
    let (on_mac, elsewhere, keys) = match command {
        BC_PAGE_MENU_PREVIEW_LINK => ("Peek Link", "Peek link", "shift-click"),
        SPLIT => ("Open in Split View", "Open in split view", "alt-click"),
        NEW_TAB => ("Open in New Tab", "Open in new tab", "cmd-click"),
        COPY_LINK => ("Copy Link Address", "Copy link address", "shift-cmd-c"),
        INSPECT => ("Inspect Element", "Inspect element", "alt-cmd-i"),
        _ => return None,
    };
    Some((if mac { on_mac } else { elsewhere }, keys))
}

fn entries(items: &[PageMenuItem]) -> Vec<MenuEntry> {
    let mac = !super::keys::OFF_THE_MAC;
    (items.iter().enumerate())
        .map(|(at, item)| {
            let parent = item.parent.filter(|&parent| parent < at);
            let named = named(item.command, mac).filter(|_| parent.is_none());
            let title = named.map_or(item.title.clone(), |(title, _)| title.into());
            MenuEntry {
                parent,
                checked: item.checked,
                shortcut: named.map(|(_, keys)| keys.to_string()),
                ..MenuEntry::named(title, item.enabled && !item.title.is_empty())
            }
        })
        .collect()
}

fn link_first(items: Vec<PageMenuItem>) -> Vec<PageMenuItem> {
    let top = |command: i32| {
        (items.iter()).position(|item| item.command == command && item.parent.is_none())
    };
    if top(NEW_TAB).is_none() {
        return items;
    }
    let ours = [
        BC_PAGE_MENU_PREVIEW_LINK,
        SPLIT,
        NEW_TAB,
        COPY_LINK,
        INSPECT,
    ];
    let opens = [BC_PAGE_MENU_PREVIEW_LINK, SPLIT, NEW_TAB];
    let mut groups = vec![
        opens.into_iter().filter_map(top).collect(),
        top(COPY_LINK).into_iter().collect(),
    ];
    let mut group = Vec::new();
    for (at, item) in (items.iter().enumerate()).filter(|(_, item)| item.parent.is_none()) {
        if item.title.is_empty() {
            groups.push(std::mem::take(&mut group));
        } else if !ours.contains(&item.command) {
            group.push(at);
        }
    }
    groups.push(group);
    groups.push(top(INSPECT).into_iter().collect());
    let mut order: Vec<Option<usize>> = Vec::new();
    for group in groups
        .into_iter()
        .filter(|group: &Vec<usize>| !group.is_empty())
    {
        if !order.is_empty() {
            order.push(None);
        }
        order.extend(group.into_iter().map(Some));
    }
    for (at, item) in items.iter().enumerate() {
        if item
            .parent
            .is_some_and(|parent| order.contains(&Some(parent)))
        {
            order.push(Some(at));
        }
    }
    let line = PageMenuItem {
        command: 0,
        title: SharedString::default(),
        parent: None,
        enabled: false,
        checked: false,
    };
    (order.iter())
        .map(|at| match *at {
            None => line.clone(),
            Some(at) => PageMenuItem {
                parent: (items[at].parent)
                    .and_then(|parent| order.iter().position(|&each| each == Some(parent))),
                ..items[at].clone()
            },
        })
        .collect()
}

fn filtered(items: Vec<PageMenuItem>, hide: impl Fn(i32) -> bool) -> Vec<PageMenuItem> {
    let mut placed = vec![None; items.len()];
    let mut groups = vec![(false, None); items.len() + 1];
    let mut rows = Vec::with_capacity(items.len());
    for (at, mut item) in items.into_iter().enumerate() {
        if hide(item.command) {
            continue;
        }
        let group = if let Some(parent) = item.parent {
            let Some(&Some(index)) = placed.get(parent) else {
                continue;
            };
            item.parent = Some(index);
            parent + 1
        } else {
            0
        };
        let (started, line) = &mut groups[group];
        if item.title.is_empty() {
            if *started {
                *line = Some(item);
            }
            continue;
        }
        if let Some(line) = line.take() {
            rows.push(line);
        }
        *started = true;
        placed[at] = Some(rows.len());
        rows.push(item);
    }
    rows
}

fn without(items: Vec<PageMenuItem>, command: i32) -> Vec<PageMenuItem> {
    filtered(items, |each| each == command)
}

fn uses_selection(command: i32) -> bool {
    matches!(command, 100..=102 | 49000..=50099 | 50158..=50159 | 50165 | 50179 | 50190..=50192)
}

fn action(command: i32, title: &'static str) -> PageMenuItem {
    PageMenuItem {
        command,
        title: title.into(),
        parent: None,
        checked: false,
        enabled: true,
    }
}

fn reading_actions(
    mut items: Vec<PageMenuItem>,
    capture: bool,
    vault: bool,
    target: Option<&str>,
) -> Vec<PageMenuItem> {
    let at = items
        .iter()
        .rposition(|i| i.parent.is_none() && matches!(i.command, PRINT | CAST))
        .map_or_else(
            || {
                items
                    .iter()
                    .position(|i| i.command == INSPECT)
                    .unwrap_or(items.len())
            },
            |i| i + 1,
        );
    let mut actions = vec![action(READER, "Open in Reading Mode")];
    if capture {
        actions.push(action(CAPTURE, "Capture…"));
    }
    if let Some(target) = target {
        actions.push(PageMenuItem {
            title: format!("Translate Selection to {target}").into(),
            ..action(TRANSLATE_SELECTION, "")
        });
        actions.push(action(TRANSLATE, "Translate This Page"));
    }
    if vault {
        actions.push(action(VAULT, "Open Vault…"));
    }
    for item in &mut items[at..] {
        if let Some(index) = item.parent.as_mut().filter(|index| **index >= at) {
            *index += actions.len();
        }
    }
    items.splice(at..at, actions);
    items
}

pub fn made_up(kind: &str, mac: bool) -> Vec<PageMenuItem> {
    let row = |command: i32, title: &str| PageMenuItem {
        command,
        title: title.to_string().into(),
        parent: None,
        enabled: true,
        checked: false,
    };
    let os = |on_mac: &str, elsewhere: &str| if mac { on_mac } else { elsewhere }.to_string();
    let line = || row(0, "");
    let under = |parent: usize, item: PageMenuItem| PageMenuItem {
        parent: Some(parent),
        ..item
    };
    let off = |item: PageMenuItem| PageMenuItem {
        enabled: false,
        ..item
    };
    let mut items = match kind {
        "image" => vec![
            row(50120, &os("Open Image in New Tab", "Open image in new tab")),
            row(50121, &os("Save Image As…", "Save image as…")),
            row(50122, &os("Copy Image", "Copy image")),
            row(50123, &os("Copy Image Address", "Copy image address")),
        ],
        "text" => {
            let mut items = vec![
                row(50150, "Copy"),
                row(50151, "Search DuckDuckGo for “ilo”"),
                row(35003, "Print…"),
            ];
            if mac {
                items.splice(0..0, [row(50160, "Look Up “ilo”"), line()]);
                items.extend([
                    line(),
                    row(50170, "Speech"),
                    under(6, row(50171, "Start Speaking")),
                    under(6, off(row(50172, "Stop Speaking"))),
                ]);
            }
            items
        }
        "field" => {
            let mut items = vec![
                row(41000, "receive"),
                row(41001, "relieve"),
                row(41100, &os("Add to Dictionary", "Add to dictionary")),
            ];
            if mac {
                items.push(row(41101, "Language Settings"));
            }
            items.extend([
                line(),
                off(row(50151, "Cut")),
                off(row(50150, "Copy")),
                row(50152, "Paste"),
                row(50153, &os("Paste and Match Style", "Paste as plain text")),
                row(50154, &os("Select All", "Select all")),
            ]);
            if mac {
                items.extend([
                    row(50180, "Writing Direction"),
                    under(
                        10,
                        PageMenuItem {
                            checked: true,
                            ..row(50181, "Default")
                        },
                    ),
                    under(10, row(50182, "Left to Right")),
                    under(10, row(50183, "Right to Left")),
                    line(),
                    row(50170, "Speech"),
                    under(15, row(50171, "Start Speaking")),
                    under(15, off(row(50172, "Stop Speaking"))),
                ]);
            }
            items
        }
        _ => vec![
            row(50100, &os("Open Link in New Tab", "Open link in new tab")),
            row(
                BC_PAGE_MENU_PREVIEW_LINK,
                &os("Open Link in Peek", "Open link in Peek"),
            ),
            row(
                50101,
                &os("Open Link in New Window", "Open link in new window"),
            ),
            row(
                SPLIT,
                &os("Open Link in Split View", "Open link in split view"),
            ),
            row(
                50102,
                &os("Open Link in Private Window", "Open link in private window"),
            ),
            line(),
            row(50103, &os("Save Link As…", "Save link as…")),
            row(50104, &os("Copy Link Address", "Copy link address")),
        ],
    };
    items.extend([line(), row(INSPECT, "Inspect")]);
    items
}

impl Shell {
    fn menu_capture(&self) -> bool {
        !self.desktop.hide_capture_menu && self.offers(Command::CapturePortion)
    }

    pub fn show_page_menu(
        &mut self,
        tab: u64,
        items: Vec<PageMenuItem>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let items = match self.peeks_links_of(tab) {
            true => items,
            false => without(items, BC_PAGE_MENU_PREVIEW_LINK),
        };
        let field = items
            .iter()
            .any(|i| matches!(i.command, 50151 | 50152 | 50157));
        let page = (!field && tab == self.selected)
            .then(|| self.selection_page(cx))
            .flatten();
        let can_select = page.is_some() && items.iter().any(|i| i.command == 50150 && i.enabled);
        let text = can_select
            .then(|| self.browser.menu_selection(tab))
            .flatten();
        let share = !can_select
            || text
                .as_deref()
                .map_or(super::keys::OFF_THE_MAC, super::quick::can_share);
        let items = if page.is_some() && share {
            items
        } else {
            filtered(items, uses_selection)
        };
        let items = link_first(items);
        if items.is_empty() {
            self.browser.close_page_menu(tab, None, cx);
            return;
        }
        let items = match self.translate_row(tab) {
            Some(title) => with_translate(items, title),
            None => items,
        };
        let items = match self.block_pick_site(tab) {
            Some(_) => with_block_element(items, !super::keys::OFF_THE_MAC),
            None => items,
        };
        let manual = super::keys::OFF_THE_MAC && text.is_none();
        let message = can_select.then(|| self.message_capture(text.as_deref(), cx));
        let text = text.filter(|_| share);
        let selection = page
            .zip(text.as_deref())
            .and_then(|(page, text)| self.selected_text_actions(page, text, cx));
        let translation = text.and_then(|text| {
            let (from, to) = self.selection_languages(tab)?;
            let language = self.browser.language_name(&to);
            Some(super::quick::SelectedTranslation {
                from,
                to,
                language,
                text,
            })
        });
        let document = items
            .iter()
            .any(|i| i.command == VIEW_SOURCE && i.parent.is_none());
        let mut items = if page.is_some() && self.browser.woven_active() && (document || can_select)
        {
            reading_actions(
                items,
                self.menu_capture(),
                can_select,
                translation.as_ref().map(|t| t.language.as_ref()),
            )
        } else {
            items
        };
        if message.is_some() {
            items.push(action(
                MESSAGE,
                if manual {
                    "Ask about a copied message…"
                } else {
                    "Ask about message…"
                },
            ));
        }
        if let Some(text) = &selection {
            for (i, shortcut) in text.choices.shortcuts.iter().enumerate() {
                items.push(PageMenuItem {
                    title: shortcut.name.clone().into(),
                    ..action(SHORTCUT + i as i32, "")
                });
            }
        }
        let mut menu = entries(&items);
        if let Some(index) = items.iter().position(|item| item.command == CAPTURE) {
            menu[index].shortcut = super::keys::user_keys(cx)
                .keys(Command::CapturePortion)
                .first()
                .map(|s| s.to_string());
        }
        let commands: Vec<i32> = items.iter().map(|item| item.command).collect();
        self.context_menu_in(
            menu,
            at,
            false,
            Box::new(move |chosen, shell, cx| {
                let command = chosen.and_then(|at| commands.get(at).copied());
                if let Some(choice @ (READER | CAPTURE | VAULT | TRANSLATE_SELECTION)) = command {
                    shell.browser.close_page_menu(tab, None, cx);
                    let Some(page) = page else {
                        return;
                    };
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        _ = owner.update(cx, |shell, cx| {
                            if shell.selection_page(cx) != Some(page) {
                                return;
                            }
                            match choice {
                                READER => shell.browser.open_reader(page, None, cx),
                                TRANSLATE_SELECTION => {
                                    if let Some(translation) = translation {
                                        shell.browser.open_reader(page, Some(translation), cx);
                                    }
                                }
                                CAPTURE if shell.menu_capture() => {
                                    shell.run(Command::CapturePortion, "page menu", cx)
                                }
                                VAULT => shell.browser.vault_settings(cx),
                                _ => {}
                            }
                        })
                    });
                    return;
                }
                if command.is_some_and(uses_selection)
                    && (page.is_none() || page != shell.selection_page(cx))
                {
                    shell.browser.close_page_menu(tab, None, cx);
                    return;
                }
                if command == Some(MESSAGE)
                    && let Some(capture) = message
                {
                    shell.browser.close_page_menu(tab, None, cx);
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        _ = owner.update(cx, |shell, cx| {
                            if let Err(why) = capture.and_then(|m| shell.ask_about_message(m, cx)) {
                                super::quick::report(why, cx);
                            }
                        })
                    });
                    return;
                }
                if let Some(id) = command
                    .filter(|id| (SHORTCUT..SHORTCUT + super::quick::MAX as i32).contains(id))
                    && let Some(text) = selection
                {
                    shell.browser.close_page_menu(tab, None, cx);
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        _ = owner.update(cx, |shell, cx| {
                            text.run((id - SHORTCUT) as usize, shell, cx)
                        })
                    });
                    return;
                }
                if command == Some(TRANSLATE) {
                    shell.browser.close_page_menu(tab, None, cx);
                    if !can_select || (page.is_some() && page == shell.selection_page(cx)) {
                        shell.run_translate_row(tab, cx);
                    }
                    return;
                }
                if command == Some(BLOCK_ELEMENT) {
                    shell.browser.close_page_menu(tab, None, cx);
                    shell.start_block_pick(tab, cx);
                    return;
                }
                shell.browser.close_page_menu(tab, command, cx);
            }),
            cx,
        );
    }
}

const TRANSLATE: i32 = i32::MIN;
const BLOCK_ELEMENT: i32 = i32::MIN + 1;
const SHORTCUT: i32 = i32::MIN + 2;
const MESSAGE: i32 = SHORTCUT + super::quick::MAX as i32;
const READER: i32 = MESSAGE + 1;
const CAPTURE: i32 = MESSAGE + 2;
const VAULT: i32 = MESSAGE + 3;
const TRANSLATE_SELECTION: i32 = MESSAGE + 4;

fn with_block_element(mut items: Vec<PageMenuItem>, mac: bool) -> Vec<PageMenuItem> {
    let row = PageMenuItem {
        command: BLOCK_ELEMENT,
        title: if mac {
            "Block Element…"
        } else {
            "Block element…"
        }
        .into(),
        parent: None,
        enabled: true,
        checked: false,
    };
    let Some(at) = (items.iter()).position(|item| item.command == INSPECT && item.parent.is_none())
    else {
        let line = PageMenuItem {
            command: 0,
            title: SharedString::default(),
            ..row.clone()
        };
        items.extend([line, row]);
        return items;
    };
    for item in &mut items[at..] {
        if let Some(parent) = item.parent.as_mut().filter(|parent| **parent >= at) {
            *parent += 1;
        }
    }
    items.insert(at, row);
    items
}

const VIEW_SOURCE: i32 = 35002;
const PRINT: i32 = 35003;
const CAST: i32 = 35011;

fn with_translate(mut items: Vec<PageMenuItem>, title: SharedString) -> Vec<PageMenuItem> {
    let top = |command: i32| {
        (items.iter()).rposition(|item| item.command == command && item.parent.is_none())
    };
    if top(VIEW_SOURCE).is_none() {
        return items;
    }
    let Some(after) = top(CAST).or_else(|| top(PRINT)) else {
        return items;
    };
    for item in &mut items[after + 1..] {
        if let Some(parent) = item.parent.as_mut().filter(|parent| **parent > after) {
            *parent += 1;
        }
    }
    items.insert(
        after + 1,
        PageMenuItem {
            command: TRANSLATE,
            title,
            parent: None,
            enabled: true,
            checked: false,
        },
    );
    items
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{AppContext, TestAppContext, point, px};

    use super::*;
    use crate::shell::{Folders, recorder::Recorder};

    fn row(command: i32, title: &str) -> PageMenuItem {
        PageMenuItem {
            command,
            title: title.into(),
            parent: None,
            enabled: true,
            checked: false,
        }
    }

    fn line() -> PageMenuItem {
        row(0, "")
    }

    fn field_menu() -> Vec<PageMenuItem> {
        vec![
            row(1, "receive"),
            row(2, "Add to Dictionary"),
            line(),
            PageMenuItem {
                enabled: false,
                ..row(3, "Cut")
            },
            row(4, "Copy"),
            row(5, "Paste"),
            line(),
            row(6, "Writing Direction"),
            PageMenuItem {
                parent: Some(7),
                checked: true,
                ..row(7, "Default")
            },
            PageMenuItem {
                parent: Some(7),
                ..row(8, "Left to Right")
            },
            line(),
            row(9, "Inspect"),
        ]
    }

    fn window_showing_tab(cx: &mut TestAppContext) -> (gpui::Entity<Shell>, Rc<Recorder>) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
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
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_space(1, cx);
            shell.set_selected(10, cx);
        });
        host.take();
        (shell, host)
    }

    #[test]
    fn rows_become_the_menus_entries_with_their_lines_checks_and_submenus() {
        let entries = entries(&field_menu());
        let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_ref()).collect();
        assert_eq!(
            titles,
            [
                "receive",
                "Add to Dictionary",
                "",
                "Cut",
                "Copy",
                "Paste",
                "",
                "Writing Direction",
                "Default",
                "Left to Right",
                "",
                "Inspect",
            ]
        );
        assert_eq!(entries[8].parent, Some(7));
        assert_eq!(entries[9].parent, Some(7));
        assert!(entries[8].checked && !entries[9].checked);
        assert!(!entries[3].enabled, "Cut is off with nothing selected");
        assert!(!entries[2].enabled, "a line isn't chosen");
        assert!(
            entries
                .iter()
                .all(|entry| entry.shortcut.is_none() && !entry.destructive)
        );
    }

    fn titles(items: &[PageMenuItem]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_ref()).collect()
    }

    #[test]
    fn the_made_up_link_menu_is_in_each_systems_case() {
        assert_eq!(
            titles(&made_up("link", true)),
            [
                "Open Link in New Tab",
                "Open Link in Peek",
                "Open Link in New Window",
                "Open Link in Split View",
                "Open Link in Private Window",
                "",
                "Save Link As…",
                "Copy Link Address",
                "",
                "Inspect",
            ]
        );
        assert_eq!(
            titles(&made_up("link", false)),
            [
                "Open link in new tab",
                "Open link in Peek",
                "Open link in new window",
                "Open link in split view",
                "Open link in private window",
                "",
                "Save link as…",
                "Copy link address",
                "",
                "Inspect",
            ]
        );
    }

    #[test]
    fn a_links_menu_opens_copies_and_inspects_in_that_order() {
        let entries = entries(&link_first(made_up("link", true)));
        let rows: Vec<(&str, Option<&str>)> = (entries.iter())
            .map(|entry| (entry.title.as_ref(), entry.shortcut.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Peek Link", Some("shift-click")),
                ("Open in Split View", Some("alt-click")),
                ("Open in New Tab", Some("cmd-click")),
                ("", None),
                ("Copy Link Address", Some("shift-cmd-c")),
                ("", None),
                ("Open Link in New Window", None),
                ("Open Link in Private Window", None),
                ("", None),
                ("Save Link As…", None),
                ("", None),
                ("Inspect Element", Some("alt-cmd-i")),
            ]
        );
    }

    #[test]
    fn a_link_on_an_image_keeps_the_images_rows_and_their_submenus() {
        let items = vec![
            row(NEW_TAB, "Open Link in New Tab"),
            row(50101, "Open Link in New Window"),
            line(),
            row(COPY_LINK, "Copy Link Address"),
            line(),
            row(50120, "Open Image in New Tab"),
            row(50170, "Speech"),
            PageMenuItem {
                parent: Some(6),
                ..row(50171, "Start Speaking")
            },
            line(),
            row(INSPECT, "Inspect"),
        ];
        let kept = link_first(items);
        assert_eq!(
            titles(&kept),
            [
                "Open Link in New Tab",
                "",
                "Copy Link Address",
                "",
                "Open Link in New Window",
                "",
                "Open Image in New Tab",
                "Speech",
                "",
                "Inspect",
                "Start Speaking",
            ]
        );
        assert_eq!(kept[10].parent, Some(7));
        assert_eq!(link_first(field_menu()), field_menu());
    }

    #[gpui::test]
    fn the_links_menu_runs_the_row_chosen(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, made_up("link", true), point(px(400.), px(300.)), cx)
        });
        cx.update(|cx| host.choose("Open in Split View", cx));
        assert_eq!(host.take(), [format!("page menu 10 runs {SPLIT}")]);
    }

    #[test]
    fn the_macs_own_items_are_only_on_the_mac() {
        let macs = [
            "Look Up “ilo”",
            "Speech",
            "Writing Direction",
            "Language Settings",
        ];
        for kind in ["link", "image", "text", "field"] {
            for mac in [true, false] {
                let items = made_up(kind, mac);
                for item in &items {
                    let parent = item.parent.map(|parent| items[parent].title.as_ref());
                    assert!(matches!(
                        parent,
                        None | Some("Speech" | "Writing Direction")
                    ));
                }
                if !mac {
                    assert!(
                        titles(&items).iter().all(|title| !macs.contains(title)),
                        "{kind}"
                    );
                }
            }
        }
        let field = made_up("field", false);
        assert!(titles(&field).contains(&"Paste as plain text"));
        assert!(titles(&made_up("field", true)).contains(&"Paste and Match Style"));
    }

    #[test]
    fn block_element_sits_just_above_inspect_and_keeps_each_submenu_under_its_own() {
        let mut menu = field_menu();
        menu[11].command = INSPECT;
        let items = with_block_element(menu, true);
        assert_eq!(
            titles(&items)[10..],
            ["", "Block Element…", "Inspect"],
            "{:?}",
            titles(&items)
        );
        assert_eq!(items[11].command, BLOCK_ELEMENT);
        assert_eq!((items[8].parent, items[9].parent), (Some(7), Some(7)));
        let elsewhere = with_block_element(vec![row(1, "Copy")], false);
        assert_eq!(titles(&elsewhere), ["Copy", "", "Block element…"]);
        assert!(!entries(&elsewhere)[1].enabled, "the line isn't a row");
    }

    #[test]
    fn a_row_left_out_leaves_each_submenu_under_its_own() {
        let mut items = field_menu();
        items.insert(1, row(BC_PAGE_MENU_PREVIEW_LINK, "Open Link in Peek"));
        for item in &mut items[2..] {
            item.parent = item.parent.map(|parent| parent + 1);
        }
        assert_eq!(without(items, BC_PAGE_MENU_PREVIEW_LINK), field_menu());
    }

    #[test]
    fn a_row_in_the_submenu_of_one_after_it_goes_at_the_top() {
        let items = vec![
            PageMenuItem {
                parent: Some(1),
                ..row(1, "Early")
            },
            row(2, "Later"),
        ];
        assert_eq!(entries(&items)[0].parent, None);
    }

    #[gpui::test]
    fn the_row_chosen_runs_its_command(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, field_menu(), point(px(400.), px(300.)), cx)
        });
        assert_eq!(host.entries.borrow().len(), 12);
        cx.update(|cx| host.choose("receive", cx));
        assert_eq!(host.take(), ["page menu 10 runs 1"]);
    }

    #[gpui::test]
    fn a_row_in_a_submenu_runs_its_own_command(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, field_menu(), point(px(400.), px(300.)), cx)
        });
        cx.update(|cx| host.choose("Left to Right", cx));
        assert_eq!(host.take(), ["page menu 10 runs 8"]);
    }

    #[gpui::test]
    fn the_menu_shows_over_the_page_while_the_sidebar_is_hidden(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.sidebar_hidden = true;
            shell.show_page_menu(10, field_menu(), point(px(400.), px(300.)), cx)
        });
        assert_eq!(*host.menus_in_reveal.borrow(), [false]);
    }

    #[gpui::test]
    #[should_panic(expected = "no Cut in the menu")]
    fn a_disabled_row_cant_be_chosen(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, field_menu(), point(px(400.), px(300.)), cx)
        });
        cx.update(|cx| host.choose("Cut", cx));
    }

    #[gpui::test]
    fn closing_the_menu_without_a_choice_runs_nothing(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, field_menu(), point(px(400.), px(300.)), cx)
        });
        cx.update(|cx| host.dismiss(cx));
        assert_eq!(host.take(), ["page menu 10 closes"]);
    }

    #[gpui::test]
    fn an_empty_menu_closes_at_once(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, Vec::new(), point(px(0.), px(0.)), cx)
        });
        assert!(host.menus.borrow().is_empty());
        assert_eq!(host.take(), ["page menu 10 closes"]);
    }

    #[test]
    fn private_and_field_menus_remove_selection_services_and_their_children() {
        let under = |parent, command, title| PageMenuItem {
            parent: Some(parent),
            ..row(command, title)
        };
        let items = vec![
            row(50165, "Look Up private text"),
            line(),
            row(50150, "Copy"),
            line(),
            row(50191, "Search for private text"),
            row(49000, "Extension"),
            under(5, 49001, "Extension action"),
            line(),
            row(100, "Speech"),
            under(8, 101, "Start Speaking"),
            under(8, 102, "Stop Speaking"),
            line(),
            row(103, "Writing Direction"),
            under(12, 104, "Default"),
            under(12, 106, "Right to Left"),
            line(),
            row(50190, "Go to private address"),
        ];
        let visible = filtered(items, uses_selection);
        assert_eq!(
            titles(&visible),
            ["Copy", "", "Writing Direction", "Default", "Right to Left"]
        );
        assert_eq!(visible[3].parent, Some(2));
        assert_eq!(visible[4].parent, Some(2));
        assert!(uses_selection(50158) && uses_selection(50179) && uses_selection(50192));
        assert!(!uses_selection(50152));
    }

    #[test]
    fn reading_and_capture_keep_the_extension_and_speech_menus_in_place() {
        let selection = vec![
            row(50150, "Copy"),
            row(PRINT, "Print…"),
            row(49000, "Mark fixture"),
            row(100, "Speech"),
            PageMenuItem {
                parent: Some(3),
                ..row(101, "Start Speaking")
            },
        ];
        let visible = reading_actions(selection, true, true, None);
        assert_eq!(
            titles(&visible),
            [
                "Copy",
                "Print…",
                "Open in Reading Mode",
                "Capture…",
                "Open Vault…",
                "Mark fixture",
                "Speech",
                "Start Speaking"
            ]
        );
        assert_eq!(visible[7].parent, Some(6));
        let hidden = reading_actions(page_menu(), false, false, None);
        assert_eq!(titles(&hidden)[6..9], ["Cast…", "Open in Reading Mode", ""]);
        assert!(!hidden.iter().any(|i| matches!(i.command, CAPTURE | VAULT)));
    }

    fn page_menu() -> Vec<PageMenuItem> {
        vec![
            row(33000, "Back"),
            row(33001, "Forward"),
            row(33002, "Reload"),
            line(),
            row(35004, "Save As…"),
            row(PRINT, "Print…"),
            row(CAST, "Cast…"),
            line(),
            row(VIEW_SOURCE, "View Page Source"),
            row(50162, "Inspect"),
        ]
    }

    #[test]
    fn the_translation_row_goes_where_arcs_translate_is() {
        let with = with_translate(page_menu(), "Translate to English".into());
        assert_eq!(
            titles(&with),
            [
                "Back",
                "Forward",
                "Reload",
                "",
                "Save As…",
                "Print…",
                "Cast…",
                "Translate to English",
                "",
                "View Page Source",
                "Inspect",
            ]
        );
        let uncast = without(page_menu(), CAST);
        let with = with_translate(uncast, "Use Original".into());
        assert_eq!(titles(&with)[5..7], ["Print…", "Use Original"]);
        let link = made_up("link", true);
        assert_eq!(with_translate(link.clone(), "Use Original".into()), link);
    }

    #[test]
    fn a_submenu_after_the_translation_row_keeps_its_row() {
        let mut items = page_menu();
        items.push(row(6, "Writing Direction"));
        items.push(PageMenuItem {
            parent: Some(10),
            ..row(7, "Default")
        });
        let with = with_translate(items, "Use Original".into());
        assert_eq!(with[11].title.as_ref(), "Writing Direction");
        assert_eq!(with[12].parent, Some(11));
    }

    #[gpui::test]
    fn the_page_menu_translates_and_takes_it_back(cx: &mut TestAppContext) {
        let (shell, host) = window_showing_tab(cx);
        let at = point(px(400.), px(300.));
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, page_menu(), at, cx)
        });
        assert!(
            !host
                .entries
                .borrow()
                .iter()
                .any(|entry| entry.title.starts_with("Translate"))
        );
        host.take();
        shell.update(cx, |shell, cx| {
            shell.set_page_language(10, "es", cx);
            shell.show_page_menu(10, page_menu(), at, cx)
        });
        cx.update(|cx| host.choose("Translate to English", cx));
        assert_eq!(host.take(), ["page menu 10 closes", "translate 10 es en"]);
        shell.update(cx, |shell, cx| {
            shell.show_page_menu(10, page_menu(), at, cx)
        });
        cx.update(|cx| host.choose("Use Original", cx));
        assert_eq!(host.take(), ["page menu 10 closes", "use original 10"]);
    }
}
