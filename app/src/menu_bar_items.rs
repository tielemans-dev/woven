use gpui::{Menu, MenuItem, OsAction, actions};

use crate::shell::{self, Command};
use crate::text_input::{Copy, Cut, Paste, PasteAndMatchStyle, Redo, SelectAll, Undo};
use crate::theme::Appearance;
use crate::updates;

actions!(
    browser,
    [Hide, HideOthers, ShowAll, Minimize, Zoom, BringAllToFront]
);

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = browser, no_json)]
pub struct SwitchProfile(pub Option<u64>);

actions!(
    browser,
    [
        ShowHome,
        RecentVisits,
        EditProfiles,
        BrowserEvents,
        UpdateHistory
    ]
);
actions!(
    browser,
    [
        CheckForUpdates,
        SearchTheWeb,
        VerticalTabs,
        HorizontalTabs,
        ShowFullAddress,
        WarnBeforeQuitting
    ]
);

pub fn edit_title(verb: &str, what: Option<&str>) -> String {
    match what {
        Some(what) => format!("{verb} {what}"),
        None => verb.to_string(),
    }
}

pub fn menus(
    bar: &shell::MenuBar,
    undo: Option<&str>,
    redo: Option<&str>,
    update_ready: bool,
    updates: bool,
    warn_on_quit: bool,
) -> Vec<Menu> {
    let menu = |name: &str, items| Menu {
        name: name.to_string().into(),
        items,
        disabled: false,
    };
    let item = shell::menu_item;
    let named = |command: Command| item(command.title(), command);
    let offered = |command: Command| named(command).disabled(!bar.offers(command));
    let titled = |title, command| item(title, command).disabled(!bar.offers(command));
    let (spaces, extensions, profiles) = (&bar.spaces, &bar.extensions, &bar.profiles);
    let about = named(Command::About);
    let mut app = vec![about, MenuItem::separator()];
    if updates {
        let title = updates::title(update_ready);
        app.extend([
            MenuItem::action(title, CheckForUpdates),
            MenuItem::separator(),
        ]);
    }
    app.extend([
        named(Command::Settings),
        named(Command::Import),
        named(Command::PrivacyPolicy),
        MenuItem::separator(),
        #[cfg(target_os = "macos")]
        MenuItem::submenu(menu("Services", Vec::new())),
        #[cfg(not(target_os = "macos"))]
        MenuItem::os_submenu("Services", gpui::SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action(concat!("Hide ", env!("PRODUCT_NAME")), Hide),
        MenuItem::action("Hide Others", HideOthers),
        MenuItem::action("Show All", ShowAll),
        MenuItem::separator(),
        MenuItem::action("Warn Before Quitting", WarnBeforeQuitting).checked(warn_on_quit),
        named(Command::Quit),
    ]);
    vec![
        menu(env!("PRODUCT_NAME"), app),
        menu(
            "File",
            [
                Some(named(Command::NewTab)),
                Some(offered(Command::NewTask)),
                Some(named(Command::NewWindow)),
                (!bar.little_off).then(|| named(Command::NewLittleWindow)),
            ]
            .into_iter()
            .flatten()
            .chain([
                named(Command::NewPrivateWindow),
                #[cfg(target_os = "macos")]
                offered(Command::TemporarySignIn),
                item(shell::BLANK_WINDOW_ITEM, Command::NewBlankWindow),
                offered(Command::NewBoard),
                named(Command::ReopenClosedTab).disabled(!bar.reopen_offered),
                MenuItem::separator(),
                named(Command::EditUrl),
            ])
            .chain(bar.profiles.as_ref().map(|(_, new)| {
                MenuItem::action("New Profile…", SwitchProfile(None)).disabled(!new)
            }))
            .chain([
                MenuItem::separator(),
                named(Command::CloseWindow).disabled(!bar.has_window),
                named(Command::CloseTab).disabled(!bar.has_window),
                MenuItem::separator(),
                offered(Command::Share),
            ])
            .chain(
                (!bar.hide_capture_menu)
                    .then(|| {
                        [
                            offered(Command::CapturePortion),
                            offered(Command::CaptureVisible),
                            offered(Command::CaptureFullPage),
                            offered(Command::CapturePortrait),
                        ]
                    })
                    .into_iter()
                    .flatten(),
            )
            .chain([offered(Command::SavePage), offered(Command::Print)])
            .collect(),
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action(edit_title("Undo", undo), Undo, OsAction::Undo),
                MenuItem::os_action(edit_title("Redo", redo), Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                offered(Command::CopyUrl),
                offered(Command::CopyMarkdownLink),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action(
                    "Paste and Match Style",
                    PasteAndMatchStyle,
                    OsAction::PasteAndMatchStyle,
                ),
                named(Command::PasteUrlAsTab),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::submenu(menu(
                    "Find",
                    vec![
                        MenuItem::action("Search the Web…", SearchTheWeb).disabled(!bar.has_window),
                        offered(Command::Find),
                        offered(Command::FindNext),
                        offered(Command::FindPrevious),
                        offered(Command::JumpToSelection),
                    ],
                )),
                MenuItem::separator(),
                MenuItem::submenu(menu(
                    "AutoFill",
                    vec![
                        item("Addresses and Cards…", Command::AutoFill),
                        named(Command::AutoFillPasswords),
                    ],
                )),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::submenu(menu(
                    "Appearance",
                    (Appearance::ALL.into_iter())
                        .map(|each| {
                            item(appearance_title(each), Command::Appearance(each))
                                .checked(bar.appearance == each)
                        })
                        .collect(),
                )),
                MenuItem::separator(),
                offered(Command::AskPage).checked(bar.ask_shown),
                MenuItem::submenu(menu(
                    "Tab Layout",
                    vec![
                        MenuItem::action("Vertical Tabs", VerticalTabs)
                            .checked(!bar.horizontal)
                            .disabled(!bar.layout_enabled),
                        MenuItem::action("Horizontal Tabs", HorizontalTabs)
                            .checked(bar.horizontal)
                            .disabled(!bar.layout_enabled),
                    ],
                )),
                MenuItem::action("Show Full URL", ShowFullAddress)
                    .checked(bar.full_url)
                    .disabled(!bar.layout_enabled),
                MenuItem::separator(),
                titled(bar.sidebar_title(), Command::ToggleSidebar),
                item(bar.pinned_item().0, bar.pinned_item().1).disabled(!bar.pinned_offered),
                MenuItem::separator(),
                offered(Command::Stop),
                offered(Command::Reload),
                offered(Command::ForceReload),
                offered(Command::ClearCookiesAndRefresh),
                offered(Command::ClearCacheAndRefresh),
                MenuItem::separator(),
                offered(Command::AddSplit),
                offered(Command::AddBelow),
                titled(bar.orientation_title(), Command::ChangeOrientation),
                offered(Command::FlipSplit),
                offered(Command::SeparateSplit),
                offered(Command::CloseSplitPane),
                offered(Command::SeparatePane),
                MenuItem::separator(),
                offered(Command::ActualSize),
                offered(Command::ZoomIn),
                offered(Command::ZoomOut),
                MenuItem::separator(),
                offered(Command::Cast),
                MenuItem::separator(),
                MenuItem::submenu(menu(
                    "Developer",
                    vec![
                        offered(Command::ViewSource),
                        offered(Command::DevTools),
                        offered(Command::InspectElements),
                        offered(Command::JavaScriptConsole),
                    ]
                    .into_iter()
                    .chain(bar.developer_mode_title().into_iter().flat_map(|title| {
                        [
                            MenuItem::separator(),
                            item(title, Command::ToggleDeveloperMode),
                        ]
                    }))
                    .collect(),
                )),
                MenuItem::separator(),
                offered(Command::ExpandSplit),
                MenuItem::separator(),
                titled(bar.full_screen_title(), Command::ToggleFullScreen),
            ],
        ),
        menu(
            "Spaces",
            [offered(Command::NewSpace), offered(Command::RenameSpace)]
                .into_iter()
                .chain(bar.profiles.as_ref().map(change_profile))
                .chain([
                    MenuItem::separator(),
                    offered(Command::NextSpace),
                    offered(Command::PreviousSpace),
                ])
                .chain((!spaces.is_empty()).then(MenuItem::separator))
                .chain(spaces.iter().enumerate().map(|(index, name)| {
                    shell::menu_item(name.clone(), Command::SelectSpace(index))
                }))
                .collect(),
        ),
        menu(
            "Tabs",
            vec![
                named(Command::NewTab),
                titled(
                    if bar.horizontal {
                        "New Tab to the Right"
                    } else {
                        "New Tab Below"
                    },
                    Command::AdjacentTab,
                ),
                offered(Command::SearchTabs),
                titled(bar.pin_title(), Command::TogglePin),
                offered(Command::NewFolder),
                MenuItem::separator(),
                offered(Command::NextTab),
                offered(Command::PreviousTab),
                offered(Command::RevealTab),
                offered(Command::FocusSidebar),
                MenuItem::separator(),
                offered(Command::Clear),
                named(Command::SortBySite).disabled(!bar.sort_offered),
                named(Command::SortIntoFolders).disabled(!bar.broom_offered),
                offered(Command::ResetSpaceTabs),
            ],
        ),
        menu(
            "History",
            vec![
                MenuItem::action("Home", ShowHome).disabled(!bar.has_window),
                offered(Command::Back),
                offered(Command::Forward),
                MenuItem::separator(),
                MenuItem::submenu(menu(
                    "Recently Closed",
                    vec![
                        named(Command::ReopenClosedTab).disabled(!bar.reopen_offered),
                        offered(Command::ViewArchive),
                        offered(Command::ClearArchive),
                    ],
                )),
                MenuItem::action("Recently Visited", RecentVisits)
                    .disabled(!bar.offers(Command::ViewHistory)),
                offered(Command::ViewHistory),
                MenuItem::separator(),
                offered(Command::ClearHistory),
                offered(Command::ClearBrowsingData),
            ],
        ),
        menu(
            "Profiles",
            profiles
                .iter()
                .flat_map(|(choices, _)| choices)
                .map(|choice| {
                    MenuItem::action(choice.name.clone(), SwitchProfile(Some(choice.profile)))
                        .checked(choice.checked)
                        .disabled(!choice.enabled)
                })
                .chain(profiles.is_some().then(MenuItem::separator))
                .chain([
                    MenuItem::action("Edit Profiles…", EditProfiles).disabled(profiles.is_none()),
                    MenuItem::action("Add Profile…", SwitchProfile(None))
                        .disabled(!profiles.as_ref().is_some_and(|(_, new)| *new)),
                ])
                .collect(),
        ),
        menu(
            "Extensions",
            (extensions.iter().map(shell::extension_menu_item))
                .chain((!extensions.is_empty()).then(MenuItem::separator))
                .chain((!extensions.is_empty()).then(|| {
                    let pins = extensions
                        .iter()
                        .map(shell::extension_pin_menu_item)
                        .collect();
                    MenuItem::submenu(menu("Pin to Toolbar", pins))
                }))
                .chain([
                    offered(Command::AddExtension),
                    offered(Command::ManageExtensions),
                ])
                .collect(),
        ),
        menu(
            "Window",
            [
                Some(MenuItem::action("Minimize Window", Minimize).disabled(!bar.has_window)),
                cfg!(target_os = "macos")
                    .then(|| MenuItem::action("Zoom", Zoom).disabled(!bar.has_window)),
                Some(offered(Command::NameWindow)),
                Some(offered(Command::MergeAllWindows)),
                Some(stay_on_top(bar.on_top)),
                Some(MenuItem::separator()),
                Some(offered(Command::ViewDownloads)),
                Some(offered(Command::ManageExtensions)),
                Some(offered(Command::TaskManager)),
                Some(offered(Command::ViewMedia)),
                Some(offered(Command::ViewBoards)),
                bar.boosts.then(|| named(Command::ViewBoosts)),
                Some(offered(Command::ViewAgents)),
                cfg!(target_os = "macos").then(MenuItem::separator),
                cfg!(target_os = "macos")
                    .then(|| MenuItem::action("Bring All to Front", BringAllToFront)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        menu(
            "Help",
            vec![
                named(Command::Welcome),
                named(Command::HelpCenter),
                named(Command::WhatsNew),
                named(Command::KeyboardShortcuts),
                MenuItem::separator(),
                named(Command::ReportProblem),
                restore_sidebar(&bar.sidebar_backups),
                MenuItem::submenu(menu(
                    "Troubleshooting",
                    vec![
                        named(Command::Diagnostics),
                        MenuItem::action("Browser Events…", BrowserEvents),
                        MenuItem::action("Update History…", UpdateHistory),
                        named(Command::CopyBuildInfo),
                        offered(Command::TaskManager),
                        item(bar.trace_title(), Command::RecordTrace),
                    ],
                )),
            ],
        ),
    ]
}

fn stay_on_top(on: Option<bool>) -> MenuItem {
    match on {
        Some(on) => shell::menu_item(shell::STAY_ON_TOP, Command::StayOnTop).checked(on),
        None => shell::menu_item(shell::STAY_ON_TOP, Command::StayOnTop).disabled(true),
    }
}

pub fn appearance_title(appearance: Appearance) -> &'static str {
    Command::Appearance(appearance).names()[1]
}

pub fn restore_sidebar(backups: &[shell::SidebarBackup]) -> MenuItem {
    let items = (backups.iter())
        .map(|backup| shell::menu_item(backup.label.clone(), Command::RestoreSidebar(backup.time)))
        .collect();
    let disabled = backups.is_empty();
    MenuItem::submenu(Menu {
        name: "Restore Earlier Sidebar".into(),
        items,
        disabled,
    })
}

pub fn change_profile((choices, new): &(Vec<shell::ProfileChoice>, bool)) -> MenuItem {
    let items = (choices.iter())
        .map(|choice| {
            shell::menu_item(
                choice.name.clone(),
                Command::ChangeProfile(Some(choice.profile)),
            )
            .checked(choice.checked)
            .disabled(!choice.enabled)
        })
        .chain([
            MenuItem::separator(),
            shell::menu_item(
                Command::ChangeProfile(None).title(),
                Command::ChangeProfile(None),
            )
            .disabled(!new),
            shell::menu_item(
                Command::DeleteProfile(None).title(),
                Command::DeleteProfile(None),
            ),
        ])
        .collect();
    MenuItem::submenu(Menu {
        name: "Change Profile".into(),
        items,
        disabled: false,
    })
}
