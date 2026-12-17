use std::sync::{Arc, LazyLock};
use std::time::Instant;

use gpui::{
    Action, App, Bounds, Context, Global, Image, KeyBinding, MenuItem, Pixels, Point, SharedString,
    WeakEntity, actions, point,
};

use crate::build_info::{self, BuildInfo};
use crate::theme::Appearance;
use crate::usage::{self, Usage};

use super::command_names::{
    CONVERT_HORIZONTAL, CONVERT_VERTICAL, DEVELOPER_MODE_OFF, DEVELOPER_MODE_ON, DONT_STAY_ON_TOP,
    ENTER_FULL_SCREEN, EXIT_FULL_SCREEN, HIDE_SIDEBAR, PIN_TAB, SIDEBAR_TO_LEFT, SIDEBAR_TO_RIGHT,
    STAY_ON_TOP, TOGGLE_SIDEBAR, UNPIN_TAB,
};
use super::{
    COPIED_TIME, Edit, Section, Shell, Space, Swapped, UserKeys, What, boost,
    browser::WindowButton,
    clean_link,
    drag::dropped_urls,
    drm_note, extensions, keys,
    little::little_runs,
    sidebar_keys,
    swap::{CHECK, LINK},
    trace, translate, user_keys,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    NewTab,
    AdjacentTab,
    AskPage,
    NewTask,
    SearchTabs,
    NewWindow,
    NewPrivateWindow,
    TemporarySignIn,
    NewLittleWindow,
    NewBlankWindow,
    MoveTabToWindow(u64),
    MergeAllWindows,
    NameWindow,
    ShowWindow(u64),
    OpenInMainWindow,
    CloseWindow,
    EditUrl,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    RecentTab,
    RecentTabBack,
    SelectTab(usize),
    SelectLastTab,
    TogglePin,
    FavoriteTab,
    DuplicateTab,
    RenameTab,
    NewFolder,
    CollapseFolders,
    CollapsePinned,
    ExpandPinned,
    ExpandFolders,
    RevealTab,
    FocusSidebar,
    FocusMenu,
    BackToPinnedUrl,
    ResetSpaceTabs,
    ToggleMute,
    TurnOffBatterySaver,
    TranslatePage,
    UseOriginal,
    MuteAll(bool),
    ToggleFullScreen,
    Exit,
    Clear,
    SortBySite,
    SortIntoFolders,
    Undo,
    Redo,
    CopyUrl,
    CopyMarkdownLink,
    PasteUrlAsTab,
    Share,
    Find,
    SiteControls,
    Cast,
    CapturePortion,
    CaptureVisible,
    CaptureFullPage,
    CapturePortrait,
    CapturePortraitNow,
    FindNext,
    FindPrevious,
    JumpToSelection,
    Back,
    Forward,
    Reload,
    ForceReload,
    ClearCacheAndRefresh,
    ClearCookiesAndRefresh,
    Stop,
    ActualSize,
    ZoomIn,
    ZoomOut,
    ViewSource,
    SavePage,
    Print,
    DevTools,
    InspectElements,
    JavaScriptConsole,
    TaskManager,
    RecordTrace,
    StayOnTop,
    MoveSidebar,
    ToggleDeveloperMode,
    ManageExtensions,
    AddExtension,
    NewSpace,
    RenameSpace,
    ExportSpace,
    ChangeProfile(Option<u64>),
    DeleteProfile(Option<u64>),
    RestoreSidebar(u64),
    RestoreEarlierSidebar,
    SelectSpace(usize),
    MoveToSpace(u64),
    PinToSpace(u64),
    OpenFolder(u64),
    MoveToFolder(u64),
    RunExtension(u128),
    NextSpace,
    PreviousSpace,
    ToggleSidebar,
    ViewLibrary,
    ViewArchive,
    ClearArchive,
    ClearHistory,
    ViewDownloads,
    ViewMedia,
    ViewAgents,
    NewBoost,
    EditBoost,
    ViewBoosts,
    ViewBoards,
    AddSplit,
    AddBelow,
    NewNote,
    NewNoteSplit,
    NewBoard,
    DuplicateBoard,
    CloseSplitPane,
    SeparatePane,
    SeparateSplit,
    FlipSplit,
    ChangeOrientation,
    ExpandSplit,
    MovePaneLeft,
    MovePaneRight,
    NextPane,
    PreviousPane,
    FocusPane(usize),
    ViewHistory,
    SiteSearchSettings,
    ClearBrowsingData,
    Settings,
    KeyboardShortcuts,
    About,
    CheckForUpdates,
    Import,
    Passwords,
    AutoFill,
    AutoFillPasswords,
    Welcome,
    Appearance(Appearance),
    ReportProblem,
    Diagnostics,
    CopyBuildInfo,
    HelpCenter,
    WhatsNew,
    PrivacyPolicy,
    Quit,
}

pub(super) fn private_step_allows(command: Command) -> bool {
    use Command::*;
    matches!(
        command,
        CloseTab
            | AskPage
            | Stop
            | NewTab
            | NewTask
            | SearchTabs
            | EditUrl
            | NewWindow
            | NewPrivateWindow
            | NewLittleWindow
            | NewBlankWindow
            | ShowWindow(_)
            | CloseWindow
            | Quit
            | ToggleFullScreen
            | Exit
            | Settings
            | KeyboardShortcuts
            | About
            | Diagnostics
            | CheckForUpdates
            | Appearance(_)
            | StayOnTop
    )
}

pub(super) const SHORTCUTS: &[(&str, Command, bool)] = &[
    ("cmd-t", Command::NewTab, true),
    ("alt-cmd-t", Command::AdjacentTab, true),
    ("cmd-e", Command::AskPage, true),
    ("shift-cmd-e", Command::NewTask, true),
    ("cmd-w", Command::CloseTab, true),
    ("cmd-n", Command::NewWindow, true),
    ("shift-cmd-n", Command::NewPrivateWindow, true),
    ("alt-cmd-n", Command::NewLittleWindow, true),
    ("ctrl-cmd-n", Command::NewBlankWindow, true),
    ("ctrl-cmd-f", Command::ToggleFullScreen, true),
    ("cmd-o", Command::OpenInMainWindow, false),
    ("shift-cmd-w", Command::CloseWindow, true),
    ("shift-cmd-t", Command::ReopenClosedTab, true),
    ("cmd-q", Command::Quit, true),
    ("cmd-,", Command::Settings, false),
    ("alt-cmd-down", Command::NextTab, true),
    ("alt-cmd-up", Command::PreviousTab, true),
    ("shift-cmd-]", Command::NextTab, true),
    ("shift-cmd-}", Command::NextTab, true),
    ("shift-cmd-[", Command::PreviousTab, true),
    ("shift-cmd-{", Command::PreviousTab, true),
    ("ctrl-tab", Command::RecentTab, true),
    ("ctrl-shift-tab", Command::RecentTabBack, true),
    ("alt-cmd-right", Command::NextSpace, true),
    ("alt-cmd-left", Command::PreviousSpace, true),
    ("cmd-l", Command::EditUrl, false),
    ("shift-cmd-a", Command::SearchTabs, false),
    ("cmd-d", Command::TogglePin, false),
    ("cmd-enter", Command::BackToPinnedUrl, false),
    ("shift-cmd-k", Command::Clear, false),
    ("cmd-z", Command::Undo, false),
    ("shift-cmd-z", Command::Redo, false),
    ("shift-cmd-c", Command::CopyUrl, false),
    ("alt-shift-cmd-c", Command::CopyMarkdownLink, false),
    ("alt-cmd-v", Command::PasteUrlAsTab, false),
    ("cmd-f", Command::Find, false),
    ("cmd-g", Command::FindNext, false),
    ("shift-cmd-g", Command::FindPrevious, false),
    ("cmd-j", Command::JumpToSelection, false),
    ("shift-cmd-2", Command::CapturePortion, false),
    ("cmd-@", Command::CapturePortion, false),
    ("shift-cmd-@", Command::CapturePortion, false),
    ("cmd-1", Command::SelectTab(0), false),
    ("cmd-2", Command::SelectTab(1), false),
    ("cmd-3", Command::SelectTab(2), false),
    ("cmd-4", Command::SelectTab(3), false),
    ("cmd-5", Command::SelectTab(4), false),
    ("cmd-6", Command::SelectTab(5), false),
    ("cmd-7", Command::SelectTab(6), false),
    ("cmd-8", Command::SelectTab(7), false),
    ("cmd-9", Command::SelectLastTab, false),
    ("cmd-[", Command::Back, false),
    ("cmd-]", Command::Forward, false),
    ("cmd-left", Command::Back, false),
    ("cmd-right", Command::Forward, false),
    ("cmd-r", Command::Reload, false),
    ("shift-cmd-r", Command::ForceReload, false),
    ("cmd-.", Command::Stop, false),
    ("cmd-0", Command::ActualSize, false),
    ("cmd-+", Command::ZoomIn, false),
    ("cmd-=", Command::ZoomIn, false),
    ("shift-cmd-=", Command::ZoomIn, false),
    ("shift-cmd-+", Command::ZoomIn, false),
    ("cmd--", Command::ZoomOut, false),
    ("alt-cmd-u", Command::ViewSource, false),
    ("shift-cmd-s", Command::SavePage, false),
    ("cmd-p", Command::Print, false),
    ("alt-cmd-i", Command::DevTools, false),
    ("f12", Command::DevTools, false),
    ("alt-cmd-c", Command::InspectElements, false),
    ("alt-cmd-j", Command::JavaScriptConsole, false),
    ("shift-escape", Command::TaskManager, false),
    ("ctrl-d", Command::ToggleDeveloperMode, false),
    ("cmd-s", Command::ToggleSidebar, true),
    ("f6", Command::FocusSidebar, false),
    ("f10", Command::FocusMenu, false),
    ("shift-cmd-l", Command::ViewLibrary, false),
    ("shift-cmd-j", Command::ViewDownloads, false),
    ("cmd-y", Command::ViewHistory, false),
    ("shift-cmd-backspace", Command::ClearBrowsingData, false),
    ("ctrl-shift-h", Command::AddBelow, true),
    ("ctrl-+", Command::AddSplit, false),
    ("ctrl-shift-=", Command::AddSplit, false),
    ("ctrl-shift-+", Command::AddSplit, false),
    ("ctrl-shift-n", Command::NewNote, false),
    ("ctrl-shift-e", Command::NewBoard, false),
    ("ctrl-shift--", Command::CloseSplitPane, false),
    ("ctrl-shift-_", Command::CloseSplitPane, false),
    ("ctrl-shift-]", Command::NextPane, false),
    ("ctrl-shift-}", Command::NextPane, false),
    ("ctrl-shift-[", Command::PreviousPane, false),
    ("ctrl-shift-{", Command::PreviousPane, false),
    ("ctrl-shift-1", Command::FocusPane(0), false),
    ("ctrl-shift-!", Command::FocusPane(0), false),
    ("ctrl-shift-2", Command::FocusPane(1), false),
    ("ctrl-shift-@", Command::FocusPane(1), false),
    ("ctrl-shift-3", Command::FocusPane(2), false),
    ("ctrl-shift-#", Command::FocusPane(2), false),
    ("escape", Command::Stop, false),
    ("ctrl-1", Command::SelectSpace(0), false),
    ("ctrl-2", Command::SelectSpace(1), false),
    ("ctrl-3", Command::SelectSpace(2), false),
    ("ctrl-4", Command::SelectSpace(3), false),
    ("ctrl-5", Command::SelectSpace(4), false),
    ("ctrl-6", Command::SelectSpace(5), false),
    ("ctrl-7", Command::SelectSpace(6), false),
    ("ctrl-8", Command::SelectSpace(7), false),
    ("ctrl-9", Command::SelectSpace(8), false),
];

pub(super) fn developer_mode_title(on: bool) -> &'static str {
    if on {
        DEVELOPER_MODE_OFF
    } else {
        DEVELOPER_MODE_ON
    }
}

pub(super) fn orientation_title(stacked: bool) -> &'static str {
    if stacked {
        CONVERT_HORIZONTAL
    } else {
        CONVERT_VERTICAL
    }
}

const fn row(
    command: Command,
    words: &'static [&'static str],
) -> (&'static str, Command, &'static [&'static str]) {
    (command.title(), command, words)
}

pub(super) const BAR_COMMANDS: &[(&str, Command, &[&str])] = &[
    (PIN_TAB, Command::TogglePin, &["unpin"]),
    row(Command::NextTab, &[]),
    row(Command::AdjacentTab, &["new tab below", "next to", "right"]),
    row(Command::AskPage, &["chat", "ask about this page"]),
    row(Command::NewTask, &["chat", "task", "agent"]),
    row(Command::SearchTabs, &["switch tab", "open tabs"]),
    row(Command::CloseTab, &["close tab"]),
    row(Command::Clear, &["unpinned tabs"]),
    row(Command::SortBySite, &["group tabs by site", "tidy tabs"]),
    row(Command::SortIntoFolders, &[]),
    row(Command::ClearCacheAndRefresh, &[]),
    row(Command::ClearCookiesAndRefresh, &[]),
    row(Command::ClearArchive, &[]),
    row(
        Command::ClearHistory,
        &["delete history", "browsing history"],
    ),
    row(Command::FavoriteTab, &["add to favorites"]),
    row(Command::CollapseFolders, &[]),
    row(Command::CollapsePinned, &["hide pinned"]),
    row(Command::ExpandPinned, &["show pinned"]),
    row(Command::ExpandFolders, &[]),
    row(Command::RevealTab, &["locate"]),
    row(Command::FocusSidebar, &["keyboard", "arrow keys"]),
    row(Command::FocusMenu, &["keyboard", "open menu"]),
    row(Command::NewFolder, &[]),
    row(Command::BackToPinnedUrl, &["reset tab"]),
    row(Command::ResetSpaceTabs, &["reset tabs"]),
    row(Command::ToggleMute, &["sound", "audio"]),
    row(Command::TurnOffBatterySaver, &["energy saver", "power"]),
    row(Command::TranslatePage, &["translation", "language"]),
    row(
        Command::UseOriginal,
        &["translation", "untranslate", "show original"],
    ),
    row(Command::MuteAll(true), &["sound", "audio", "silence"]),
    row(Command::MuteAll(false), &["sound", "audio"]),
    row(Command::Exit, &["escape"]),
    (ENTER_FULL_SCREEN, Command::ToggleFullScreen, &["toggle"]),
    (EXIT_FULL_SCREEN, Command::ToggleFullScreen, &["toggle"]),
    row(Command::ChangeProfile(None), &["add profile"]),
    row(Command::DeleteProfile(None), &["remove profile"]),
    row(Command::CopyUrl, &["link"]),
    row(Command::CopyMarkdownLink, &["link"]),
    row(Command::PasteUrlAsTab, &["clipboard", "open"]),
    row(Command::Share, &["send"]),
    row(Command::NewWindow, &["duplicate", "copy"]),
    row(Command::DuplicateTab, &["copy"]),
    row(Command::NewPrivateWindow, &["private"]),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    row(
        Command::TemporarySignIn,
        &["second account", "temporary", "private"],
    ),
    row(Command::NewLittleWindow, &["little arc", "small window"]),
    row(Command::NewBlankWindow, &["empty window", "unsaved"]),
    row(Command::NameWindow, &["rename", "title"]),
    row(Command::MergeAllWindows, &["combine", "join", "windows"]),
    row(Command::OpenInMainWindow, &["little", "move"]),
    row(Command::CloseWindow, &[]),
    row(Command::ReopenClosedTab, &["reopen", "undo close"]),
    row(Command::Find, &[]),
    row(Command::SiteControls, &["permissions"]),
    row(Command::Cast, &["chromecast", "tv", "mirror"]),
    row(Command::Back, &[]),
    row(Command::Forward, &[]),
    row(Command::Reload, &["reload"]),
    row(Command::ForceReload, &["reload", "hard reload"]),
    row(Command::Stop, &[]),
    row(Command::ZoomIn, &[]),
    row(Command::ZoomOut, &[]),
    row(Command::ActualSize, &["reset zoom"]),
    row(Command::AddSplit, &["side by side", "split right"]),
    row(Command::AddBelow, &["top and bottom", "split below"]),
    row(Command::CloseSplitPane, &[]),
    row(Command::SeparatePane, &[]),
    row(Command::ExpandSplit, &[]),
    row(Command::FlipSplit, &[]),
    (
        CONVERT_VERTICAL,
        Command::ChangeOrientation,
        &["change orientation", "stack"],
    ),
    (
        CONVERT_HORIZONTAL,
        Command::ChangeOrientation,
        &["change orientation", "side by side"],
    ),
    row(Command::MovePaneLeft, &[]),
    row(Command::MovePaneRight, &[]),
    row(Command::SeparateSplit, &["separate all pages"]),
    row(
        Command::NewNote,
        &["document", "notion", "google docs", "word", "confluence"],
    ),
    row(Command::NewNoteSplit, &["document", "side by side"]),
    row(
        Command::NewBoard,
        &["canvas", "whiteboard", "moodboard", "easel", "sketch"],
    ),
    row(
        Command::DuplicateBoard,
        &["copy", "canvas", "whiteboard", "moodboard", "easel"],
    ),
    row(
        Command::ViewBoards,
        &["canvas", "whiteboard", "moodboard", "easel", "sketch"],
    ),
    (TOGGLE_SIDEBAR, Command::ToggleSidebar, &["hide", "show"]),
    row(
        Command::Appearance(Appearance::Automatic),
        &["system", "app theme"],
    ),
    row(
        Command::Appearance(Appearance::Light),
        &["light mode", "app theme"],
    ),
    row(
        Command::Appearance(Appearance::Dark),
        &["dark mode", "app theme"],
    ),
    (HIDE_SIDEBAR, Command::ToggleSidebar, &[]),
    row(Command::CapturePortion, &["screenshot"]),
    row(Command::CaptureVisible, &["screenshot", "viewport"]),
    row(Command::CaptureFullPage, &["screenshot"]),
    row(Command::CapturePortrait, &["screenshot", "share"]),
    row(Command::SavePage, &[]),
    row(Command::Print, &["pdf"]),
    row(Command::ViewSource, &[]),
    row(Command::DevTools, &["devtools"]),
    row(Command::InspectElements, &[]),
    row(Command::JavaScriptConsole, &[]),
    (
        DEVELOPER_MODE_ON,
        Command::ToggleDeveloperMode,
        &["dev mode", "localhost"],
    ),
    (
        DEVELOPER_MODE_OFF,
        Command::ToggleDeveloperMode,
        &["dev mode", "localhost"],
    ),
    row(Command::TaskManager, &[]),
    (
        STAY_ON_TOP,
        Command::StayOnTop,
        &["float", "always on top", "pin window"],
    ),
    (
        DONT_STAY_ON_TOP,
        Command::StayOnTop,
        &["float", "always on top", "pin window"],
    ),
    (
        SIDEBAR_TO_RIGHT,
        Command::MoveSidebar,
        &["side", "position", "left", "right"],
    ),
    (
        SIDEBAR_TO_LEFT,
        Command::MoveSidebar,
        &["side", "position", "left", "right"],
    ),
    (
        trace::RECORD,
        Command::RecordTrace,
        &["performance", "tracing"],
    ),
    (
        trace::STOP_RECORDING,
        Command::RecordTrace,
        &["performance", "tracing"],
    ),
    row(Command::ManageExtensions, &["plugins"]),
    row(Command::AddExtension, &[]),
    row(Command::NewSpace, &[]),
    row(Command::RenameSpace, &[]),
    row(Command::ExportSpace, &["save", "links", "backup"]),
    row(Command::RenameTab, &["title"]),
    row(Command::NextSpace, &[]),
    row(Command::PreviousSpace, &[]),
    row(Command::PreviousTab, &[]),
    row(Command::ViewLibrary, &["view library"]),
    row(Command::ViewArchive, &[]),
    row(Command::ViewDownloads, &[]),
    row(Command::ViewMedia, &["screenshots", "captures"]),
    row(Command::ViewAgents, &["agent history", "past tasks"]),
    row(Command::NewBoost, &["zap", "css", "style"]),
    row(Command::EditBoost, &["zap", "css", "style"]),
    row(Command::ViewBoosts, &["zap", "css", "style"]),
    row(Command::ViewHistory, &["view history"]),
    row(Command::SiteSearchSettings, &["search engines", "keywords"]),
    row(Command::ClearBrowsingData, &["history", "cookies", "cache"]),
    row(Command::Settings, &["preferences"]),
    row(Command::KeyboardShortcuts, &["keys"]),
    row(Command::About, &["version", "credits", "licence"]),
    (
        crate::updates::CHECK_FOR_UPDATES,
        Command::CheckForUpdates,
        &["update", "upgrade"],
    ),
    (
        crate::updates::RESTART,
        Command::CheckForUpdates,
        &["update", "upgrade", "relaunch"],
    ),
    row(Command::Import, &["bookmarks"]),
    row(Command::PrivacyPolicy, &["data", "tracking"]),
    row(Command::Passwords, &["logins", "keychain"]),
    row(Command::Welcome, &["onboarding", "intro"]),
    row(Command::HelpCenter, &["help", "support"]),
    row(Command::WhatsNew, &["release notes", "changelog"]),
    row(Command::ReportProblem, &["bug", "feedback", "issue"]),
    row(Command::RestoreEarlierSidebar, &["backup", "restore data"]),
    row(
        Command::Diagnostics,
        &["troubleshooting", "versions", "local report"],
    ),
    row(Command::CopyBuildInfo, &["version"]),
    row(Command::Quit, &[]),
];

static LOWERCASE_NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    BAR_COMMANDS
        .iter()
        .map(|(name, ..)| name.to_lowercase())
        .collect()
});

pub const BAR_ROWS: usize = 15;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Match {
    Letters,
    Word,
    Keyword,
    Name,
}

pub struct BarCommand {
    pub name: SharedString,
    pub command: Command,
    pub shortcut: Option<SharedString>,
    pub matched: Match,
}

pub const BAR_TABS_SHOWN: usize = 10;

#[derive(Clone)]
pub struct BarTab {
    pub tab: u64,
    pub title: SharedString,
    pub url: SharedString,
    pub favicon: Option<Arc<Image>>,
    pub renamed: bool,
    pub switched: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BarSpace {
    pub space: u64,
    pub name: SharedString,
    pub swatch: crate::menu::Swatch,
}

pub fn bar_commands(typed: &str, cx: &App) -> Vec<BarCommand> {
    let shell = key_shell(cx).and_then(|shell| shell.upgrade());
    let Some(shell) = shell else {
        return Vec::new();
    };
    let shell = shell.read(cx);
    let keys = user_keys(cx);
    let picks = shell.bar_picks(cx);
    let found = find_ranked(typed, keys, picks, |name, command| {
        shell.bar_name(name, command, cx)
    });
    let mut named = shell.named_bar_rows();
    named.extend(shell.numbered_bar_row(typed, cx));
    named.extend(shell.extension_bar_rows());
    with_named_ranked(found, typed, &named, keys, picks)
}

pub fn find_commands(
    typed: &str,
    keys: &UserKeys,
    named: impl FnMut(&'static str, Command) -> Option<&'static str>,
) -> Vec<BarCommand> {
    find_ranked(typed, keys, None, named)
}

fn find_ranked(
    typed: &str,
    keys: &UserKeys,
    picks: Option<&Usage<String>>,
    mut named: impl FnMut(&'static str, Command) -> Option<&'static str>,
) -> Vec<BarCommand> {
    let typed = typed.trim().to_lowercase();
    let found = (BAR_COMMANDS.iter())
        .zip(LOWERCASE_NAMES.iter())
        .filter_map(|(&(name, command, keywords), lowercase)| {
            let matched = match typed.is_empty() {
                true => Match::Letters,
                false => match_of(lowercase, keywords, &typed)?,
            };
            let first_word = matched == Match::Name && !typed.contains(' ');
            let matched = match command == Command::CloseWindow && first_word {
                true => Match::Letters,
                false => matched,
            };
            Some((matched, SharedString::from(named(name, command)?), command))
        })
        .collect();
    ranked(found, &typed, keys, picks)
}

pub type NamedRow = (SharedString, Vec<SharedString>, Command);

pub fn with_named_rows(
    found: Vec<BarCommand>,
    typed: &str,
    rows: &[NamedRow],
    keys: &UserKeys,
) -> Vec<BarCommand> {
    with_named_ranked(found, typed, rows, keys, None)
}

fn with_named_ranked(
    found: Vec<BarCommand>,
    typed: &str,
    rows: &[NamedRow],
    keys: &UserKeys,
    picks: Option<&Usage<String>>,
) -> Vec<BarCommand> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return found;
    }
    let found = found
        .into_iter()
        .map(|row| (row.matched, row.name, row.command));
    let named = rows.iter().filter_map(|(name, words, command)| {
        let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let matched = match_of(&name.to_lowercase(), &words, &typed)?;
        Some((matched, name.clone(), *command))
    });
    ranked(found.chain(named).collect(), &typed, keys, picks)
}

fn ranked(
    mut found: Vec<(Match, SharedString, Command)>,
    typed: &str,
    keys: &UserKeys,
    picks: Option<&Usage<String>>,
) -> Vec<BarCommand> {
    use std::cmp::Reverse;
    match picks.filter(|picks| !typed.is_empty() && !picks.is_empty()) {
        Some(picks) => {
            let now = usage::now();
            let picked = |name: &str| picks.score(name, now).to_bits();
            found.sort_by_cached_key(|(matched, name, _)| {
                (Reverse(*matched), Reverse(picked(name)))
            });
        }
        None => found.sort_by_key(|&(matched, ..)| Reverse(matched)),
    }
    if !typed.is_empty() {
        found.truncate(BAR_ROWS);
    }
    (found.into_iter())
        .map(|(matched, name, command)| BarCommand {
            name,
            command,
            shortcut: (keys.label(command))
                .or_else(|| (command == Command::Exit).then(|| keystroke_label("escape")))
                .map(Into::into),
            matched,
        })
        .collect()
}

fn match_of(name: &str, keywords: &[&str], typed: &str) -> Option<Match> {
    let later_word = |text: &str| words(text).skip(1).any(|word| word.starts_with(typed));
    if name.starts_with(typed) {
        return Some(Match::Name);
    }
    if keywords.iter().any(|keyword| keyword.starts_with(typed)) {
        return Some(Match::Keyword);
    }
    if later_word(name) || keywords.iter().any(|keyword| later_word(keyword)) {
        return Some(Match::Word);
    }
    let first = typed.chars().next()?;
    let in_order = |word: &str| {
        let mut letters = word.chars();
        typed
            .chars()
            .all(|letter| letters.any(|other| other == letter))
    };
    words(name)
        .any(|word| word.starts_with(first) && in_order(word))
        .then_some(Match::Letters)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    (text.char_indices())
        .filter(move |&(at, _)| at == 0 || text[..at].ends_with([' ', '/']))
        .map(move |(at, _)| &text[at..])
}

pub fn keystroke_label(keystroke: &str) -> String {
    keystroke_label_on(keystroke, super::keys::OFF_THE_MAC)
}

pub(super) fn keystroke_label_on(keystroke: &str, off_the_mac: bool) -> String {
    match off_the_mac {
        true => keystroke_keys_on(keystroke, true).join("+"),
        false => keystroke_keys_on(keystroke, false).concat(),
    }
}

pub fn pressed_label(pressed: &str) -> String {
    pressed_label_on(pressed, super::keys::OFF_THE_MAC)
}

pub(super) fn pressed_label_on(pressed: &str, off_the_mac: bool) -> String {
    match off_the_mac {
        true => keys_named(pressed, true).join("+"),
        false => keys_named(pressed, false).concat(),
    }
}

pub fn keystroke_keys(keystroke: &str) -> Vec<String> {
    keystroke_keys_on(keystroke, super::keys::OFF_THE_MAC)
}

fn keystroke_keys_on(keystroke: &str, off_the_mac: bool) -> Vec<String> {
    match off_the_mac {
        true => (super::keys::pressed_off_the_mac(keystroke).first())
            .map(|pressed| keys_named(pressed, true))
            .unwrap_or_default(),
        false => keys_named(keystroke, false),
    }
}

fn keys_named(keystroke: &str, off_the_mac: bool) -> Vec<String> {
    let names = match off_the_mac {
        true => ["Ctrl", "Alt", "Shift", "Super"],
        false => ["⌃", "⌥", "⇧", "⌘"],
    };
    let mut rest = keystroke;
    let mut keys = Vec::new();
    for (modifier, name) in ["ctrl-", "alt-", "shift-", "cmd-"].into_iter().zip(names) {
        if let Some(after) = rest.strip_prefix(modifier) {
            keys.push(name.to_string());
            rest = after;
        }
    }
    keys.push(key_name(rest, off_the_mac));
    keys
}

pub fn key_name(key: &str, off_the_mac: bool) -> String {
    let (mac, pc) = match key {
        "enter" => return "↩".into(),
        "tab" => return "⇥".into(),
        "backspace" => return "⌫".into(),
        "up" => return "↑".into(),
        "down" => return "↓".into(),
        "left" => return "←".into(),
        "right" => return "→".into(),
        "space" => return "Space".into(),
        "escape" => ("⎋", "Esc"),
        "delete" => ("⌦", "Del"),
        "pageup" => ("⇞", "Page Up"),
        "pagedown" => ("⇟", "Page Down"),
        "home" => ("↖", "Home"),
        "end" => ("↘", "End"),
        key => return key.to_uppercase(),
    };
    match off_the_mac {
        true => pc.into(),
        false => mac.into(),
    }
}

pub fn copy_from_bar(text: &str, cx: &mut App) {
    if let Some(shell) = key_shell(cx) {
        shell
            .update(cx, |shell, cx| {
                shell.command_bar_dismissed(cx);
                shell.copy(text, &format!("Copied {text}"), cx);
            })
            .ok();
    }
}

pub fn copy_url_of_preview(url: &str, tabs: &[u64], cx: &mut App) {
    let Some(shell) = key_shell(cx) else {
        return;
    };
    shell
        .update(cx, |shell, cx| {
            let url = shell.copied_link(url);
            if !url.is_empty() {
                shell.copy_from(tabs, &url, "Link copied", cx);
            }
        })
        .ok();
}

pub fn run_from_bar(command: Command, cx: &mut App) {
    if let Some(shell) = key_shell(cx) {
        shell
            .update(cx, |shell, cx| {
                shell.command_bar_dismissed(cx);
                shell.run(command, "command bar", cx);
            })
            .ok();
    }
}

impl Command {
    pub(super) fn needs_visible_page(self) -> bool {
        use Command::*;
        matches!(
            self,
            Share
                | CapturePortion
                | CaptureVisible
                | CaptureFullPage
                | CapturePortrait
                | CapturePortraitNow
                | SavePage
                | Print
                | CopyUrl
                | CopyMarkdownLink
                | Find
                | FindNext
                | FindPrevious
                | JumpToSelection
                | Reload
                | ForceReload
                | ClearCookiesAndRefresh
                | ClearCacheAndRefresh
                | AddSplit
                | AddBelow
                | ChangeOrientation
                | FlipSplit
                | SeparateSplit
                | CloseSplitPane
                | SeparatePane
                | ExpandSplit
                | ActualSize
                | ZoomIn
                | ZoomOut
                | Cast
                | ViewSource
                | DevTools
                | InspectElements
                | JavaScriptConsole
                | AdjacentTab
                | RevealTab
                | TogglePin
                | FavoriteTab
                | Back
                | Forward
                | TemporarySignIn
        )
    }

    pub fn ignores_key_repeat(self) -> bool {
        matches!(
            self,
            Self::NewTab
                | Self::AdjacentTab
                | Self::NewTask
                | Self::AskPage
                | Self::NewWindow
                | Self::NewPrivateWindow
                | Self::TemporarySignIn
                | Self::NewLittleWindow
                | Self::NewBlankWindow
                | Self::CloseTab
                | Self::CloseWindow
                | Self::ReopenClosedTab
                | Self::Quit
                | Self::ToggleFullScreen
                | Self::ToggleSidebar
                | Self::TogglePin
                | Self::AddSplit
                | Self::AddBelow
                | Self::CloseSplitPane
                | Self::Clear
        )
    }

    pub fn opens_field(self) -> bool {
        matches!(
            self,
            Command::NewTab
                | Command::AdjacentTab
                | Command::AskPage
                | Command::NewTask
                | Command::SearchTabs
                | Command::EditUrl
                | Command::Find
                | Command::AddSplit
                | Command::AddBelow
        )
    }

    pub fn key_name(self) -> String {
        match self {
            Command::SelectTab(index) => format!("select-tab-{}", index + 1),
            Command::SelectSpace(index) => format!("select-space-{}", index + 1),
            Command::FocusPane(index) => format!("focus-pane-{}", index + 1),
            _ => self.name().to_string(),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Command::NewTab => "new-tab",
            Command::AdjacentTab => "new-adjacent-tab",
            Command::AskPage => "ask-page",
            Command::NewTask => "new-task",
            Command::SearchTabs => "search-tabs",
            Command::NewWindow => "new-window",
            Command::NewPrivateWindow => "new-private-window",
            Command::TemporarySignIn => "temporary-sign-in",
            Command::NewLittleWindow => "new-little-window",
            Command::NewBlankWindow => "new-blank-window",
            Command::MoveTabToWindow(_) => "move-tab-to-window",
            Command::NameWindow => "name-window",
            Command::MergeAllWindows => "merge-all-windows",
            Command::ShowWindow(_) => "show-window",
            Command::OpenInMainWindow => "open-in-main-window",
            Command::CloseWindow => "close-window",
            Command::EditUrl => "edit-url",
            Command::CloseTab => "close-tab",
            Command::ReopenClosedTab => "reopen-closed-tab",
            Command::NextTab => "next-tab",
            Command::PreviousTab => "previous-tab",
            Command::RecentTab => "recent-tab",
            Command::RecentTabBack => "recent-tab-back",
            Command::SelectTab(_) => "select-tab",
            Command::SelectLastTab => "select-last-tab",
            Command::TogglePin => "toggle-pin",
            Command::FavoriteTab => "add-to-favorites",
            Command::DuplicateTab => "duplicate-tab",
            Command::RenameTab => "rename-tab",
            Command::NewFolder => "new-folder",
            Command::CollapseFolders => "collapse-folders",
            Command::CollapsePinned => "collapse-pinned",
            Command::ExpandPinned => "expand-pinned",
            Command::ExpandFolders => "expand-folders",
            Command::RevealTab => "reveal-tab",
            Command::FocusSidebar => "focus-sidebar",
            Command::FocusMenu => "focus-menu",
            Command::BackToPinnedUrl => "back-to-pinned-url",
            Command::ResetSpaceTabs => "reset-space-tabs",
            Command::ToggleMute => "toggle-mute",
            Command::TurnOffBatterySaver => "turn-off-battery-saver",
            Command::TranslatePage => "translate-page",
            Command::UseOriginal => "use-original",
            Command::MuteAll(true) => "mute-all-tabs",
            Command::MuteAll(false) => "unmute-all-tabs",
            Command::ToggleFullScreen => "toggle-full-screen",
            Command::Exit => "exit",
            Command::Clear => "clear",
            Command::SortBySite => "sort-by-site",
            Command::SortIntoFolders => "sort-into-folders",
            Command::Undo => "undo",
            Command::Redo => "redo",
            Command::CopyUrl => "copy-url",
            Command::CopyMarkdownLink => "copy-markdown-link",
            Command::PasteUrlAsTab => "paste-url-as-tab",
            Command::Share => "share",
            Command::Find => "find",
            Command::SiteControls => "site-controls",
            Command::Cast => "cast",
            Command::CapturePortion => "capture",
            Command::CaptureVisible => "capture-visible",
            Command::CaptureFullPage => "capture-full-page",
            Command::CapturePortrait => "capture-portrait",
            Command::CapturePortraitNow => "capture-portrait-now",
            Command::FindNext => "find-next",
            Command::FindPrevious => "find-previous",
            Command::JumpToSelection => "jump-to-selection",
            Command::Back => "back",
            Command::Forward => "forward",
            Command::Reload => "reload",
            Command::ForceReload => "force-reload",
            Command::ClearCacheAndRefresh => "clear-cache-and-refresh",
            Command::ClearCookiesAndRefresh => "clear-cookies-and-refresh",
            Command::Stop => "stop",
            Command::ActualSize => "actual-size",
            Command::ZoomIn => "zoom-in",
            Command::ZoomOut => "zoom-out",
            Command::ViewSource => "view-source",
            Command::SavePage => "save-page",
            Command::Print => "print",
            Command::DevTools => "devtools",
            Command::InspectElements => "inspect-elements",
            Command::JavaScriptConsole => "javascript-console",
            Command::TaskManager => "task-manager",
            Command::RecordTrace => "record-trace",
            Command::StayOnTop => "stay-on-top",
            Command::MoveSidebar => "move-sidebar",
            Command::ToggleDeveloperMode => "toggle-developer-mode",
            Command::ManageExtensions => "manage-extensions",
            Command::AddExtension => "add-extension",
            Command::NewSpace => "new-space",
            Command::RenameSpace => "rename-space",
            Command::ExportSpace => "export-space",
            Command::ChangeProfile(_) => "change-profile",
            Command::DeleteProfile(_) => "delete-profile",
            Command::RestoreSidebar(_) => "restore-sidebar",
            Command::RestoreEarlierSidebar => "restore-earlier-sidebar",
            Command::SelectSpace(_) => "select-space",
            Command::MoveToSpace(_) => "move-to-space",
            Command::PinToSpace(_) => "pin-to-space",
            Command::OpenFolder(_) => "open-folder",
            Command::MoveToFolder(_) => "move-to-folder",
            Command::RunExtension(_) => "run-extension",
            Command::NextSpace => "next-space",
            Command::PreviousSpace => "previous-space",
            Command::ToggleSidebar => "toggle-sidebar",
            Command::ViewLibrary => "view-library",
            Command::ViewArchive => "view-archive",
            Command::ClearArchive => "clear-archive",
            Command::ClearHistory => "clear-history",
            Command::ViewDownloads => "view-downloads",
            Command::ViewMedia => "view-media",
            Command::ViewAgents => "view-agents",
            Command::NewBoost => "new-boost",
            Command::EditBoost => "edit-boost",
            Command::ViewBoosts => "view-boosts",
            Command::AddSplit => "add-split",
            Command::AddBelow => "split-below",
            Command::NewNote => "new-note",
            Command::NewNoteSplit => "new-note-split",
            Command::NewBoard => "new-board",
            Command::DuplicateBoard => "duplicate-board",
            Command::ViewBoards => "view-boards",
            Command::CloseSplitPane => "close-split-pane",
            Command::SeparatePane => "separate-pane",
            Command::SeparateSplit => "separate-split",
            Command::FlipSplit => "flip-split",
            Command::ChangeOrientation => "change-orientation",
            Command::ExpandSplit => "expand-split",
            Command::MovePaneLeft => "move-pane-left",
            Command::MovePaneRight => "move-pane-right",
            Command::NextPane => "next-pane",
            Command::PreviousPane => "previous-pane",
            Command::FocusPane(_) => "focus-pane",
            Command::ViewHistory => "view-history",
            Command::SiteSearchSettings => "site-search-settings",
            Command::ClearBrowsingData => "clear-browsing-data",
            Command::Appearance(Appearance::Automatic) => "appearance-automatic",
            Command::Appearance(Appearance::Light) => "appearance-light",
            Command::Appearance(Appearance::Dark) => "appearance-dark",
            Command::Settings => "settings",
            Command::KeyboardShortcuts => "keyboard-shortcuts",
            Command::About => "about",
            Command::CheckForUpdates => "check-for-updates",
            Command::Import => "import",
            Command::Passwords => "passwords",
            Command::AutoFill => "autofill",
            Command::AutoFillPasswords => "autofill-passwords",
            Command::Welcome => "welcome",
            Command::ReportProblem => "report-problem",
            Command::Diagnostics => "diagnostics",
            Command::CopyBuildInfo => "copy-build-info",
            Command::HelpCenter => "help-center",
            Command::WhatsNew => "whats-new",
            Command::PrivacyPolicy => "privacy-policy",
            Command::Quit => "quit",
        }
    }
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = browser, no_json)]
pub struct Run(pub Command);

actions!(space_name, [KeepName, CancelName]);

pub(super) struct ShellHandle(pub(super) WeakEntity<Shell>);

impl Global for ShellHandle {}

thread_local! {
    static MADE_KEY: std::cell::RefCell<Option<WeakEntity<Shell>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn key_shell(cx: &App) -> Option<WeakEntity<Shell>> {
    let made_key = MADE_KEY.with_borrow(Clone::clone);
    made_key
        .filter(|shell| shell.upgrade().is_some())
        .or_else(|| {
            cx.try_global::<ShellHandle>()
                .map(|handle| handle.0.clone())
        })
}

pub fn window_became_key(shell: WeakEntity<Shell>) -> impl FnOnce(&mut App) + 'static {
    MADE_KEY.set(Some(shell.clone()));
    move |cx| {
        if shell.update(cx, |shell, cx| shell.became_key(cx)).is_err() {
            heard_key(&shell);
        }
    }
}

pub(super) fn key_moved_on(shell: &WeakEntity<Shell>) -> bool {
    MADE_KEY.with_borrow(|made_key| {
        made_key
            .as_ref()
            .is_some_and(|made_key| made_key != shell && made_key.upgrade().is_some())
    })
}

pub(super) fn heard_key(shell: &WeakEntity<Shell>) {
    MADE_KEY.with_borrow_mut(|made_key| {
        if made_key.as_ref() == Some(shell) {
            *made_key = None;
        }
    });
}

pub(super) fn moves_pane(command: Command) -> bool {
    matches!(
        command,
        Command::NextPane | Command::PreviousPane | Command::FocusPane(_)
    )
}

pub const KEY_CONTEXT: &str = "Browser";

pub const OVERLAY_KEY_CONTEXT: &str = "BrowserOverlay";

pub(super) fn window_level(command: Command) -> bool {
    matches!(
        command,
        Command::CloseWindow
            | Command::Quit
            | Command::NewWindow
            | Command::NewPrivateWindow
            | Command::NewLittleWindow
            | Command::NewBlankWindow
    )
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(keys::key_bindings(cx));
    cx.bind_keys([
        KeyBinding::new("enter", KeepName, Some("Naming")),
        KeyBinding::new("escape", CancelName, Some("Naming")),
        super::ask::escape_binding(),
    ]);
    crate::selectable::bind_keys(cx);
    cx.on_action(|run: &Run, cx| {
        let leaves = moves_pane(run.0) && crate::dialog::asks_page(cx);
        if crate::dialog::awaits_answer(cx) && !leaves {
            return;
        }
        #[cfg(target_os = "linux")]
        if run.0.opens_field() {
            gpui_linux::hold_keys(None);
        }
        if let Some(shell) = key_shell(cx) {
            shell
                .update(cx, |shell, cx| shell.run(run.0, "ui", cx))
                .ok();
        }
    });
    extensions::bind(cx);
    drm_note::bind(cx);
    translate::bind(cx);
    boost::bind(cx);
    sidebar_keys::bind(cx);
    super::library::keys::bind(cx);
}

pub fn pane_added(tab: u64, with: u64, opened: bool, cx: &mut App) {
    if let Some(shell) = key_shell(cx) {
        shell
            .update(cx, |shell, cx| {
                if shell.adding_pane.take().is_some() {
                    shell.lay_out_page(cx);
                    cx.notify();
                }
                match opened {
                    true => shell.split_opened(tab, cx),
                    false => shell.keep_split(tab, with, cx),
                }
            })
            .ok();
    }
}

pub fn shown_tab(cx: &App) -> u64 {
    let shell = key_shell(cx).and_then(|shell| shell.upgrade());
    shell.map_or(0, |shell| shell.read(cx).selected)
}

pub fn agents_page_shown(cx: &App) -> bool {
    let shell = key_shell(cx).and_then(|shell| shell.upgrade());
    shell.is_some_and(|shell| {
        let shell = shell.read(cx);
        !shell.browser.space_agent(shell.space).is_empty()
    })
}

pub fn menu_item(name: impl Into<SharedString>, command: Command) -> MenuItem {
    MenuItem::action(name, Run(command))
}

impl Shell {
    pub fn search_web(&mut self, cx: &mut Context<Self>) {
        self.desktop.after = None;
        self.leave_keys("web search", cx);
        self.set_new_tab(true, cx);
        self.browser.home_address(cx);
    }

    pub(super) fn edit_url(&mut self, from: &str, cx: &mut Context<Self>) {
        if self.desktop.active && (self.new_tab || self.field_tab() == 0) {
            return self.browser.home_address(cx);
        }
        self.set_new_tab(false, cx);
        let tab = self.field_tab();
        let editing = (tab != 0).then(|| (tab, self.url(tab)));
        let field = match self.little_field_bounds(cx) {
            Some(title) if from == "little bar" => Some(title),
            Some(_) => {
                let (bar, shown) = (self.little_bar_bounds(), self.shown_urls());
                return self
                    .browser
                    .command_bar_in(editing, shown, self.bar_tabs(cx), bar, cx);
            }
            None if from == "sidebar" => self.url_field_bounds(),
            None => None,
        };
        let shown = self.shown_urls();
        self.browser
            .command_bar(editing, shown, self.bar_tabs(cx), field, cx);
    }

    pub(super) fn close_shown(&mut self, cx: &mut Context<Self>) {
        if self.browser.close_other_window(cx) {
            return;
        }
        if !self.chosen.is_empty() {
            self.close_chosen(cx);
        } else if self.selected != 0 && (!self.tab_open(self.selected) || self.pick_pending()) {
            let presses = match self.close_waits {
                Some((space, presses)) if space == self.space => presses,
                _ => 0,
            };
            self.close_waits = Some((self.space, presses + 1));
        } else if self.selected != 0 {
            let tab = self.selected;
            self.close_tab(tab, false, cx);
        } else {
            self.browser.close_window(cx);
        }
    }

    pub fn run(&mut self, command: Command, from: &str, cx: &mut Context<Self>) {
        log!("browser: command {} via {from}", command.name());
        self.edit_url_waits = None;
        if self.desktop.active
            && self.new_tab
            && matches!(from, "ui" | "page")
            && command.needs_visible_page()
        {
            return;
        }
        if self.desktop.ask.private_step(cx).is_some() {
            match command {
                Command::CloseTab | Command::AskPage | Command::Stop
                    if self.keyed_menu.is_none() =>
                {
                    self.end_private_step(true, cx);
                    return;
                }
                Command::NewTab | Command::NewTask | Command::SearchTabs | Command::EditUrl => {
                    self.end_private_step(false, cx);
                }
                _ if !private_step_allows(command) => return,
                _ => {}
            }
        }
        if !matches!(command, Command::CloseTab) {
            self.close_waits = None;
        }
        if self.one_space() && !private_runs(command) {
            return;
        }
        let command = match command {
            Command::NewTab | Command::AdjacentTab if self.little.is_some() => Command::EditUrl,
            command => command,
        };
        if let (Command::MoveToSpace(space), Some(_)) = (command, &self.little) {
            return self.open_in_space(space, cx);
        }
        if self.little.is_some() && !little_runs(command) {
            return;
        }
        if self.is_sign_in() && !super::sign_in_window::sign_in_runs(command) {
            return;
        }
        let rows = self.sidebar_rows();
        let position = rows
            .iter()
            .position(|&row| row == self.row_of(self.selected));
        let count = rows.len();
        let space = self.spaces.iter().position(|space| space.id == self.space);
        let put_back = |shell: &mut Self, cx: &mut Context<Self>| {
            shell.cancel_drag(cx) || shell.cancel_space_drag(cx) || shell.unchoose(cx)
        };
        if command == Command::Stop && self.cancel_walk(cx) {
            return;
        }
        if matches!(command, Command::Stop) && put_back(self, cx) {
            return;
        }
        let key = matches!(from, "ui" | "page");
        if matches!(command, Command::Stop) && key && self.keyed_menu.is_some() {
            return self.give_back_menu_keys("escape", cx);
        }
        if self.desktop.active
            && self.new_tab
            && matches!(command, Command::Stop | Command::CloseTab)
        {
            self.set_new_tab(false, cx);
            return;
        }
        if matches!(command, Command::Stop) && key && self.escape_unused(cx) {
            return;
        }
        if matches!(
            command,
            Command::NewTab
                | Command::AdjacentTab
                | Command::SearchTabs
                | Command::EditUrl
                | Command::AddSplit
                | Command::AddBelow
        ) {
            self.set_revealed(false, cx);
            self.read_bar_picks(cx);
        }
        let target = match command {
            Command::NewTab | Command::AdjacentTab => {
                self.desktop.after = (command == Command::AdjacentTab).then_some(self.selected);
                self.leave_keys("new tab", cx);
                self.set_new_tab(true, cx);
                let shown = self.shown_urls();
                return self
                    .browser
                    .command_bar(None, shown, self.bar_tabs(cx), None, cx);
            }
            Command::AskPage | Command::NewTask => {
                self.leave_keys("task", cx);
                self.set_revealed(false, cx);
                if !self.private
                    && (command == Command::NewTask || self.new_tab || self.selected == 0)
                {
                    self.desktop.after = None;
                    self.put_away_ask(cx);
                    self.set_new_tab(true, cx);
                    return self.browser.ask_field(cx);
                }
                self.set_new_tab(false, cx);
                return self.open_page_ask(cx);
            }
            Command::SearchTabs => {
                self.set_new_tab(false, cx);
                let shown = self.shown_urls();
                let open = self.open_tabs(cx);
                if self.browser.woven_active() {
                    let searchable = self.searchable_tabs();
                    return self.browser.search_tabs(
                        open.into_iter()
                            .filter(|tab| searchable.contains(&tab.tab))
                            .collect(),
                        cx,
                    );
                }
                self.browser.search_tabs(open.clone(), cx);
                return self.browser.command_bar(None, shown, open, None, cx);
            }
            Command::EditUrl
                if !(self.desktop.active && self.new_tab)
                    && self.field_tab() != 0
                    && !self.tab_open(self.field_tab()) =>
            {
                self.edit_url_waits = Some(from.to_string());
                return;
            }
            Command::EditUrl => return self.edit_url(from, cx),
            Command::CloseTab if self.little.is_some() => {
                if !self.browser.close_other_window(cx) {
                    self.browser.close_window(cx);
                }
                return;
            }
            Command::CloseTab => return self.close_shown(cx),
            Command::NewWindow => return self.browser.new_window(cx),
            Command::NewPrivateWindow => return self.browser.new_private_window(cx),
            Command::TemporarySignIn => {
                if let Some(site) = self.temporary_site(self.selected) {
                    self.browser.temporary_sign_in(self.selected, site, cx);
                }
                return;
            }
            Command::NewLittleWindow if !self.little_windows => return,
            Command::NewNote | Command::NewNoteSplit if !self.new_note => return,
            Command::NewBlankWindow => return self.browser.new_blank_window(cx),
            Command::MoveTabToWindow(window) => {
                return self.move_tab_to_window(self.selected, window, cx);
            }
            Command::NameWindow => return self.name_window(cx),
            Command::MergeAllWindows => return self.merge_all_windows(cx),
            Command::ShowWindow(window) => return self.browser.show_window(window, cx),
            Command::NewLittleWindow => {
                let home = self.little().unwrap_or(self.space);
                return self.browser.new_little_window(home, cx);
            }
            Command::OpenInMainWindow => return self.open_in_main_window(cx),
            Command::CloseWindow => {
                if !self.browser.close_other_window(cx) {
                    self.browser.close_window(cx);
                }
                return;
            }
            Command::TogglePin if !self.chosen.is_empty() => return self.pin_chosen(cx),
            Command::TogglePin => {
                if self.selected != 0 {
                    let pinned = self.pinned().contains(&self.selected);
                    self.pin_tab(self.selected, !pinned, cx);
                }
                return;
            }
            Command::FavoriteTab => {
                return self.favorite_tab(self.selected, usize::MAX, cx);
            }
            Command::DuplicateTab => {
                self.browser.duplicate(self.selected, cx);
                return;
            }
            Command::RenameTab => return self.rename_tab(self.selected, cx),
            Command::NewFolder if !self.chosen.is_empty() => return self.folder_chosen(cx),
            Command::NewFolder => return self.new_folder(cx),
            Command::CollapseFolders => return self.fold_folders(false, cx),
            Command::ExpandFolders => return self.fold_folders(true, cx),
            Command::CollapsePinned => return self.set_pinned_open(false, cx),
            Command::ExpandPinned => return self.set_pinned_open(true, cx),
            Command::RevealTab => return self.reveal_tab(cx),
            Command::FocusSidebar => return self.focus_sidebar(cx),
            Command::FocusMenu => return self.focus_menu(from == "page", cx),
            Command::BackToPinnedUrl => return self.back_to_pinned_url(vec![self.selected], cx),
            Command::ResetSpaceTabs => return self.back_to_pinned_url(self.tabs_to_reset(), cx),
            Command::ToggleMute => return self.toggle_mute(self.selected, cx),
            Command::MuteAll(muted) => return self.mute_all(muted, cx),
            Command::ToggleFullScreen => return self.browser.toggle_full_screen(cx),
            Command::Exit => return self.browser.toggle_full_screen(cx),
            Command::Clear if self.desktop.active => {
                return self.confirm_cleanup(0, woven_ui::view::TabOperation::Clear, cx);
            }
            Command::Clear => return self.clear(cx),
            Command::SortBySite => return self.sort_by_site(cx),
            Command::SortIntoFolders if self.desktop.active => return self.tidy_tabs(cx),
            Command::SortIntoFolders => {
                if self.browser.broom().is_some_and(super::Broom::sorts) {
                    self.start_broom(cx);
                }
                return;
            }
            Command::Undo if self.undo_arrange(self.field_tab(), cx) => return,
            Command::Undo => {
                self.undo(cx);
                return;
            }
            Command::Redo => {
                self.redo(cx);
                return;
            }
            Command::CopyUrl if !self.chosen.is_empty() => return self.copy_chosen(cx),
            Command::CopyUrl => return self.copy_url(self.field_tab(), false, cx),
            Command::TurnOffBatterySaver => return self.turn_off_battery_saver(cx),
            Command::TranslatePage => return self.translate_page(cx),
            Command::UseOriginal => return self.use_original(cx),
            Command::CopyMarkdownLink => return self.copy_url(self.field_tab(), true, cx),
            Command::PasteUrlAsTab => return self.paste_url_as_tab(cx),
            Command::Share => return self.share_page(cx),
            Command::ReopenClosedTab => return self.reopen_closed(cx),
            Command::Back => return self.browser.go_back(self.selected, cx),
            Command::Forward => return self.browser.go_forward(self.selected, cx),
            Command::Reload => return self.browser.reload(self.selected, false, cx),
            Command::ForceReload => return self.browser.reload(self.selected, true, cx),
            Command::ClearCacheAndRefresh => {
                return self.review_refresh(false, cx);
            }
            Command::ClearCookiesAndRefresh => {
                return self.review_refresh(true, cx);
            }
            Command::Stop if self.library_open => return self.escape_library(cx),
            Command::Stop if self.full_screen && !self.page_fullscreen => {
                if !self.page(self.selected).loading {
                    return self.browser.press_window_button(WindowButton::Zoom, cx);
                }
                return self.browser.stop(self.selected, cx);
            }
            Command::Stop => return self.browser.stop(self.selected, cx),
            Command::ActualSize => return self.browser.zoom(self.selected, 0, cx),
            Command::ZoomIn => return self.browser.zoom(self.selected, 1, cx),
            Command::ZoomOut => return self.browser.zoom(self.selected, -1, cx),
            Command::ViewSource => return self.browser.view_source(self.selected, cx),
            Command::SavePage => return self.browser.save_page(self.selected, cx),
            Command::Print => return self.browser.print(self.selected, cx),
            Command::DevTools => return self.browser.devtools(self.selected, 0, cx),
            Command::JavaScriptConsole => return self.browser.devtools(self.selected, 1, cx),
            Command::InspectElements => return self.browser.devtools(self.selected, 2, cx),
            Command::TaskManager => return self.browser.task_manager(cx),
            Command::RecordTrace => {
                trace::toggle(self.browser.clone(), cx);
                return self.update_menus(cx);
            }
            Command::StayOnTop => return self.toggle_on_top(cx),
            Command::MoveSidebar => {
                if self.desktop.active {
                    return;
                }
                return self
                    .browser
                    .keep_sidebar_right(!super::sidebar_right(cx), cx);
            }
            Command::ToggleDeveloperMode => {
                let on = !self.page(self.selected).developer_mode;
                return self.browser.set_developer_mode(self.selected, on, cx);
            }
            Command::ManageExtensions => return self.browser.manage_extensions(None, cx),
            Command::AddExtension => return self.browser.add_extension(cx),
            Command::Settings => return self.browser.settings(cx),
            Command::SiteSearchSettings => return self.browser.site_search_settings(cx),
            Command::ClearBrowsingData => return self.browser.clear_browsing_data(cx),
            Command::KeyboardShortcuts => return self.browser.shortcuts(cx),
            Command::About => return self.browser.about(cx),
            Command::CheckForUpdates => return self.browser.check_for_updates(cx),
            Command::Import => return self.browser.import(cx),
            Command::Passwords => return self.browser.passwords(self.space, cx),
            Command::AutoFill | Command::AutoFillPasswords => {
                let logins = command == Command::AutoFillPasswords;
                let shown = self.selected != 0 && self.browser.show_autofill(self.selected, logins);
                if !shown {
                    self.browser.passwords(self.space, cx);
                }
                return;
            }
            Command::Welcome => return self.browser.welcome(cx),
            Command::ReportProblem => return self.report_problem(cx),
            Command::Diagnostics => return self.browser.diagnostics(cx),
            Command::CopyBuildInfo => {
                return self.copy(&BuildInfo::here(cx).text(), "Copied Build Info", cx);
            }
            Command::HelpCenter => return self.browser.open_page(build_info::HELP_CENTER, cx),
            Command::WhatsNew => return self.browser.open_page(build_info::WHATS_NEW, cx),
            Command::PrivacyPolicy => {
                return self.browser.open_page(build_info::PRIVACY_POLICY, cx);
            }
            Command::ViewHistory | Command::ViewArchive
                if self
                    .browser
                    .open_history_panel(command == Command::ViewArchive, cx) =>
            {
                return;
            }
            Command::ViewHistory => {
                if !self.url(self.selected).starts_with("chrome://history") {
                    self.browser.view_history(cx);
                }
                return;
            }
            Command::Quit => {
                return self.browser.quit(cx);
            }
            Command::AddSplit | Command::AddBelow => {
                return self.add_pane(command == Command::AddBelow, cx);
            }
            Command::NewNote => return self.browser.new_note(self.space, None, cx),
            Command::NewBoard => return self.new_board(cx),
            Command::DuplicateBoard => {
                if let Some(id) = crate::boards::id_in(&self.page(self.selected).url) {
                    self.duplicate_board(id.to_owned(), cx);
                }
                return;
            }
            Command::NewNoteSplit => {
                let with = self.selected;
                if with != 0 && !self.split_full(with, cx) {
                    self.browser.new_note(self.space, Some(with), cx);
                }
                return;
            }
            Command::CloseSplitPane | Command::SeparatePane => {
                if self.panes(self.selected).len() > 1 {
                    match command {
                        Command::CloseSplitPane => self.close_tab(self.selected, false, cx),
                        _ => self.separate_tab(self.selected, cx),
                    }
                }
                return;
            }
            Command::SeparateSplit => return self.separate_all(self.selected, cx),
            Command::FlipSplit => {
                for (index, &tab) in self.panes(self.selected).iter().rev().enumerate() {
                    self.browser.move_in_split(tab, index, cx);
                }
                return;
            }
            Command::ChangeOrientation => {
                let stacked = self.stacked(self.selected);
                return self.stack_split(self.selected, !stacked, cx);
            }
            Command::ExpandSplit => return self.expand_split(cx),
            Command::MovePaneLeft | Command::MovePaneRight => {
                let panes = self.panes(self.selected);
                let at = panes
                    .iter()
                    .position(|&tab| tab == self.selected)
                    .unwrap_or_default();
                let to = match command {
                    Command::MovePaneLeft => at.checked_sub(1),
                    _ => Some(at + 1).filter(|&to| to < panes.len()),
                };
                if let Some(to) = to {
                    self.browser.move_in_split(self.selected, to, cx);
                }
                return;
            }
            Command::NextPane => return self.focus_pane(true, cx),
            Command::PreviousPane => return self.focus_pane(false, cx),
            Command::FocusPane(index) => return self.focus_pane_at(index, cx),
            Command::ToggleSidebar => return self.toggle_sidebar(cx),
            Command::Appearance(appearance) => return self.set_app_appearance(appearance, cx),
            Command::ViewLibrary => {
                return self.library_command(from, cx, |shell, cx| {
                    shell.set_library(!shell.library_open, cx)
                });
            }
            Command::ViewDownloads if self.browser.open_downloads(cx) => return,
            Command::ViewArchive
            | Command::ViewDownloads
            | Command::ViewMedia
            | Command::ViewAgents
            | Command::ViewBoosts
            | Command::ViewBoards => {
                let section = match command {
                    Command::ViewArchive => Section::Archive,
                    Command::ViewDownloads => Section::Downloads,
                    Command::ViewMedia => Section::Media,
                    Command::ViewAgents => Section::Agents,
                    Command::ViewBoosts => Section::Boosts,
                    Command::ViewBoards => Section::Boards,
                    _ => unreachable!(),
                };
                return self
                    .library_command(from, cx, move |shell, cx| shell.view_section(section, cx));
            }
            Command::NewBoost | Command::EditBoost => return self.open_boost(cx),
            Command::ClearArchive => return self.clear_archive(cx),
            Command::ClearHistory => return self.ask_clear_history(cx),
            Command::NewSpace => return self.new_space(cx),
            Command::RenameSpace => return self.rename_space(self.space, cx),
            Command::ExportSpace => return self.export_space(self.space, cx),
            Command::ChangeProfile(profile) => return self.change_profile(profile, cx),
            Command::DeleteProfile(profile) => return self.delete_profile(profile, cx),
            Command::RestoreSidebar(time) => return self.restore_sidebar(time, cx),
            Command::RestoreEarlierSidebar => return self.list_sidebar_backups(cx),
            Command::SelectSpace(index) => return self.show_space_at(Some(index), cx),
            Command::MoveToSpace(space) if !self.chosen.is_empty() => {
                if self
                    .spaces_for_chosen()
                    .iter()
                    .any(|&(each, ..)| each == space)
                {
                    self.move_chosen_to_space(space, cx);
                }
                return;
            }
            Command::MoveToSpace(space) | Command::PinToSpace(space) => {
                let pin = matches!(command, Command::PinToSpace(_));
                if self.selected != 0 {
                    self.move_to_space(self.selected, space, pin, cx);
                }
                return;
            }
            Command::OpenFolder(folder) => return self.open_folder(folder, cx),
            Command::MoveToFolder(folder) => {
                let rows = match self.chosen.is_empty() {
                    true if self.selected == 0 => return,
                    true => vec![self.selected],
                    false => self.chosen_in_order(),
                };
                return self.add_to_folder(rows, folder, cx);
            }
            Command::RunExtension(id) => {
                return self.run_extension(&super::extensions::id_text(id), cx);
            }
            Command::NextSpace => return self.show_space_at(space.map(|index| index + 1), cx),
            Command::PreviousSpace => {
                return self.show_space_at(space.and_then(|index| index.checked_sub(1)), cx);
            }
            Command::Find => return self.browser.find(self.selected, cx),
            Command::SiteControls => return self.site_controls(cx),
            Command::Cast => return self.cast(cx),
            Command::CapturePortion => return self.capture(None, cx),
            Command::CaptureVisible => {
                return self.capture(Some(crate::capture::Whole::Visible), cx);
            }
            Command::CaptureFullPage => {
                return self.capture(Some(crate::capture::Whole::FullPage), cx);
            }
            Command::CapturePortrait => return self.capture_in_portrait_mode(cx),
            Command::CapturePortraitNow => return self.capture_portrait_now(cx),
            Command::FindNext => return self.browser.find_next(self.selected, true, cx),
            Command::FindPrevious => return self.browser.find_next(self.selected, false, cx),
            Command::JumpToSelection => return self.browser.jump_to_selection(self.selected, cx),
            Command::RecentTab => return self.walk(rows, true, from, cx),
            Command::RecentTabBack => return self.walk(rows, false, from, cx),
            Command::NextTab => position.map(|index| (index + 1) % count),
            Command::PreviousTab => position.map(|index| (index + count - 1) % count),
            Command::SelectTab(index) => self.numbered(index, count, cx),
            Command::SelectLastTab if user_keys(cx).last_tab_ninth() => self.numbered(8, count, cx),
            Command::SelectLastTab => count.checked_sub(1),
        };
        if let Some(index) = target {
            self.select(self.row_tab(rows[index]), cx);
        }
    }

    fn numbered(&self, index: usize, count: usize, cx: &App) -> Option<usize> {
        let index = match user_keys(cx).favorites_numbered() {
            true => index,
            false => index + self.favorites.len(),
        };
        (index < count).then_some(index)
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let space = self.space;
        let clear = self.clear_now(cx);
        let back = clear.map(|clear| Edit::UndoClear { space, clear });
        self.keep(What::CLEAR, back, cx);
    }

    pub(super) fn clear_now(&mut self, cx: &mut Context<Self>) -> Option<u64> {
        let shown = self.panes(self.selected);
        let last = self.clears_last();
        let today = self.today().iter().copied();
        self.clearing = today.filter(|tab| last || !shown.contains(tab)).collect();
        if self.clearing.is_empty() {
            return None;
        }
        let clear = self.browser.clear(cx);
        log!("browser: cleared {}", self.clearing.len());
        (clear != 0).then_some(clear)
    }

    pub fn run_for_page(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let done = match command {
            Command::Undo => self.undo(cx),
            Command::Redo => self.redo(cx),
            _ => {
                self.run(command, "page", cx);
                return true;
            }
        };
        if done {
            log!("browser: command {} via page", command.name());
        }
        done
    }

    pub(super) fn copy_url(&mut self, tab: u64, markdown: bool, cx: &mut Context<Self>) {
        let Some((text, toast)) = self.link_to_copy(tab, markdown) else {
            return;
        };
        match markdown {
            true => self.copy_from(&[tab], &text, toast, cx),
            false => self.copy_page_url(tab, text, toast, cx),
        }
    }

    fn copy_page_url(&mut self, tab: u64, url: String, toast: &str, cx: &mut Context<Self>) {
        if !self.browser.has_share_sheet() {
            return self.copy_from(&[tab], &url, toast, cx);
        }
        self.browser.copy(&url, cx);
        log!(
            "browser: copied {}",
            crate::agents::sign_in::logged(tab, &url)
        );
        let (browser, title) = (self.browser.clone(), self.title(tab));
        let share = std::rc::Rc::new(move |at, cx: &mut App| {
            browser.share_from_toast(&url, &title, at, cx)
        });
        self.browser.toast_share(toast, share, COPIED_TIME, cx);
    }

    fn paste_url_as_tab(&mut self, cx: &mut Context<Self>) {
        self.pasted_urls(cx, |shell, urls, cx| {
            shell.browser.open_at(&urls, false, 0, 0, cx);
        });
    }

    pub(super) fn pasted_urls(
        &self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<String>, &mut Context<Self>) + 'static,
    ) {
        let shell = cx.entity().downgrade();
        self.browser.pasted(
            cx,
            Box::new(move |text, cx| {
                let text = text.unwrap_or_default();
                let urls = dropped_urls([(text.trim(), false)], |_| None);
                if urls.is_empty() {
                    log!("browser: pasted no URL");
                    return;
                }
                shell.update(cx, |shell, cx| then(shell, urls, cx)).ok();
            }),
        );
    }

    fn share_page(&mut self, cx: &mut Context<Self>) {
        let link = self.copied_link(&self.url(self.selected));
        if link.is_empty() || !self.browser.has_share_sheet() {
            return;
        }
        let at = match self.url_field_bounds() {
            Some(field) => point(field.center().x, field.bottom()),
            None => {
                let page = self.page_frame(self.viewport).0;
                point(page.center().x, page.top())
            }
        };
        let (tab, title) = (self.selected, self.title(self.selected));
        let browser = self.browser.clone();
        cx.defer(move |cx| browser.show_share_sheet(tab, &link, &title, at, cx));
    }

    pub(super) fn link_to_copy(&self, tab: u64, markdown: bool) -> Option<(String, &'static str)> {
        let url = self.copied_link(&self.url(tab));
        if url.is_empty() {
            return None;
        }
        let (text, toast) = match markdown {
            false => (url.clone(), "Link copied"),
            true => {
                let title = markdown_text(&self.title(tab));
                (format!("[{title}]({url})"), "Copied URL as Markdown")
            }
        };
        Some((text, toast))
    }

    pub(super) fn copy_url_from_button(&mut self, cx: &mut Context<Self>) {
        log!("browser: command copy-url via sidebar");
        let tab = self.field_tab();
        let Some((text, toast)) = self.link_to_copy(tab, false) else {
            return;
        };
        self.copy_page_url(tab, text, toast, cx);
        if self.url_copied.is_none() {
            self.swaps
                .start(Swapped::CopyUrl, LINK, CHECK, Instant::now());
        }
        self.url_copied = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(COPIED_TIME).await;
            shell
                .update(cx, |shell, cx| {
                    shell.url_copied = None;
                    shell
                        .swaps
                        .start(Swapped::CopyUrl, CHECK, LINK, Instant::now());
                    cx.notify();
                })
                .ok();
        }));
        cx.notify();
    }

    pub(super) fn copy(&mut self, text: &str, toast: &str, cx: &mut Context<Self>) {
        self.copy_from(&[], text, toast, cx);
    }

    pub(super) fn copy_from(
        &mut self,
        tabs: &[u64],
        text: &str,
        toast: &str,
        cx: &mut Context<Self>,
    ) {
        self.browser.copy(text, cx);
        let logged =
            (tabs.iter()).fold(text, |text, &tab| crate::agents::sign_in::logged(tab, text));
        log!("browser: copied {logged}");
        self.browser.toast(toast, None, COPIED_TIME, cx);
    }

    pub(super) fn bar_tabs(&self, cx: &App) -> Vec<BarTab> {
        let mut tabs = self.favorites.clone();
        if let Some(space) = self.shown_space() {
            tabs.extend(space_tabs(space));
        }
        self.as_bar_tabs(self.recent_first(tabs), cx)
    }

    pub fn searchable_tab(&self, tab: u64) -> bool {
        let Some(current) = self.spaces.iter().find(|space| space.id == self.space) else {
            return false;
        };
        (!self.private && self.favorites.contains(&tab))
            || self.spaces.iter().any(|space| {
                space.profile == current.profile
                    && space.agent.is_empty()
                    && space_tabs(space).any(|id| id == tab)
            })
    }

    fn searchable_tabs(&self) -> std::collections::HashSet<u64> {
        let Some(current) = self.spaces.iter().find(|space| space.id == self.space) else {
            return Default::default();
        };
        let favorites = self.favorites.iter().copied().filter(|_| !self.private);
        let spaces = self
            .spaces
            .iter()
            .filter(|space| space.profile == current.profile && space.agent.is_empty());
        favorites.chain(spaces.flat_map(space_tabs)).collect()
    }

    pub fn search_labels(&self) -> std::collections::HashMap<u64, String> {
        self.tab_labels(false)
    }

    pub(super) fn tab_labels(&self, numbered: bool) -> std::collections::HashMap<u64, String> {
        let mut labels = std::collections::HashMap::new();
        let Some(current) = self.shown_space() else {
            return labels;
        };
        let section = |kind: &str, i: usize| {
            if numbered {
                format!("{kind} {}", i + 1)
            } else {
                kind.to_string()
            }
        };
        if !self.private {
            for (i, &id) in self.favorites.iter().enumerate() {
                labels.insert(id, section("Favorite", i));
            }
        }
        for space in self
            .spaces
            .iter()
            .filter(|s| s.profile == current.profile && s.agent.is_empty())
        {
            for (items, kind) in [(&space.today, "Tab"), (&space.pinned, "Pinned")] {
                for (i, &id) in items.iter().filter(|id| !space.is_folder(**id)).enumerate() {
                    let mut label = format!("{} · {}", section(kind, i), space.name);
                    if let Some((folder, _)) = space.folders.folders.get(&space.folder_of(id)) {
                        label.push_str(" / ");
                        label.push_str(folder);
                    }
                    labels.insert(id, label);
                }
            }
        }
        labels
    }

    pub(super) fn open_tabs(&self, cx: &App) -> Vec<BarTab> {
        let others = self.spaces.iter().filter(|space| space.id != self.space);
        let others = self.recent_first(others.flat_map(space_tabs).collect());
        let mut tabs = self.bar_tabs(cx);
        tabs.extend(self.as_bar_tabs(others, cx));
        tabs
    }

    pub(super) fn recent_first(&self, tabs: Vec<u64>) -> Vec<u64> {
        let recent = self.recent.iter().copied().filter(|tab| tabs.contains(tab));
        let mut order: Vec<u64> = recent.collect();
        for tab in tabs {
            if !order.contains(&tab) {
                order.push(tab);
            }
        }
        order
    }

    fn as_bar_tabs(&self, tabs: Vec<u64>, cx: &App) -> Vec<BarTab> {
        let shown = self.panes(self.selected);
        tabs.into_iter()
            .filter(|tab| !shown.contains(tab) && !self.url(*tab).is_empty())
            .map(|tab| BarTab {
                tab,
                title: self.title(tab),
                url: self.url(tab),
                favicon: self.tabs.get(&tab).and_then(|tab| tab.favicon.clone()),
                renamed: !self.browser.tab_name(tab).is_empty(),
                switched: self.switch_score(tab, cx),
            })
            .collect()
    }

    fn shown_urls(&self) -> Vec<SharedString> {
        let pages = self
            .panes(self.selected)
            .into_iter()
            .map(|tab| self.url(tab));
        pages.filter(|url| !url.is_empty()).collect()
    }

    fn capture(&mut self, whole: Option<crate::capture::Whole>, cx: &mut Context<Self>) {
        self.capture_pane(self.selected, whole, None, cx);
    }

    pub fn capture_pane(
        &mut self,
        tab: u64,
        whole: Option<crate::capture::Whole>,
        press: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.offers(Command::CapturePortion) || (whole.is_some() && self.selected != tab) {
            return false;
        }
        let Some((pane, radius)) = self.pane_frame(tab) else {
            return false;
        };
        let (look, library) = (self.menu_look(), !self.private);
        self.browser
            .capture(tab, pane, radius, whole, press, library, look, cx);
        true
    }

    pub(super) fn pane_frame(&self, tab: u64) -> Option<(Bounds<Pixels>, f32)> {
        if self.selected == 0 {
            return None;
        }
        let (frame, radius) = self.page_frame(self.viewport);
        let panes = self.panes(self.selected);
        let index = panes.iter().position(|&pane| pane == tab);
        let index = index.or((tab == self.selected).then_some(0))?;
        Some((self.current_frames(frame)[index], radius))
    }

    fn temporary_url(&self, tab: u64) -> Option<url::Url> {
        if !cfg!(any(target_os = "macos", target_os = "linux"))
            || self.selected != tab
            || self.new_tab
            || self.personal_profile().is_none()
            || self.developer_mode(tab).is_none()
            || crate::title_log::protected(tab)
            || crate::agents::sign_in::quiet(tab)
        {
            return None;
        }
        let url = url::Url::parse(&self.page(tab).url).ok()?;
        (url.host().is_some() && url.username().is_empty() && url.password().is_none())
            .then_some(url)
    }

    pub fn temporary_site(&self, tab: u64) -> Option<String> {
        self.temporary_url(tab)
            .map(|url| url.origin().ascii_serialization())
    }

    pub(super) fn developer_mode(&self, tab: u64) -> Option<bool> {
        let page = self.page(tab);
        let web = page.url.starts_with("http://") || page.url.starts_with("https://");
        (tab != 0 && web && !self.private).then_some(page.developer_mode)
    }

    pub fn set_new_note(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.new_note == on {
            return;
        }
        self.new_note = on;
        self.update_menus(cx);
        cx.notify();
    }

    pub fn set_clean_links(&mut self, on: bool, cx: &mut Context<Self>) {
        self.clean_links = on;
        cx.notify();
    }

    pub(super) fn copied_link(&self, url: &str) -> String {
        match self.clean_links {
            true => clean_link(url),
            false => url.to_string(),
        }
    }

    pub(super) fn offers(&self, command: Command) -> bool {
        if self.desktop.ask.controlling() {
            return private_step_allows(command);
        }
        if self.one_space() && !private_runs(command) {
            return false;
        }
        if self.little.is_some() && !little_runs(command) {
            return false;
        }
        if self.is_sign_in() && !super::sign_in_window::sign_in_runs(command) {
            return false;
        }
        let page = self.page(self.selected);
        let space = || self.spaces.iter().position(|space| space.id == self.space);
        match command {
            Command::CapturePortion
            | Command::CaptureVisible
            | Command::CaptureFullPage
            | Command::CapturePortrait
            | Command::CapturePortraitNow => {
                self.selected != 0 && !self.new_tab && !page.unloaded && !page.url.is_empty()
            }
            Command::Back => page.can_go_back,
            Command::Forward => page.can_go_forward,
            Command::Stop => page.loading,
            Command::ClearCacheAndRefresh | Command::ClearCookiesAndRefresh => {
                page.url.starts_with("http://") || page.url.starts_with("https://")
            }
            Command::ToggleDeveloperMode => self.developer_mode(self.selected).is_some(),
            Command::BackToPinnedUrl => page.away_from_pinned_url,
            Command::AddBelow | Command::AddSplit => {
                self.can_add_pane(command == Command::AddBelow)
            }
            Command::CloseSplitPane
            | Command::SeparatePane
            | Command::SeparateSplit
            | Command::FlipSplit
            | Command::ChangeOrientation
            | Command::ExpandSplit => self.panes(self.selected).len() > 1,
            Command::MovePaneLeft => self.panes(self.selected).first() != Some(&self.selected),
            Command::MovePaneRight => self.panes(self.selected).last() != Some(&self.selected),
            Command::CollapseFolders | Command::ExpandFolders => {
                let opens = command == Command::ExpandFolders;
                self.shown_space().is_some_and(|space| {
                    (space.folders.folders.keys()).any(|&folder| space.is_open(folder) != opens)
                })
            }
            Command::CollapsePinned | Command::ExpandPinned => {
                let shut = command == Command::ExpandPinned;
                self.shown_space().is_some_and(|space| {
                    space.folders.pinned_shut == shut && space.collapsing_hides()
                })
            }
            Command::FocusSidebar => {
                self.library.is_none()
                    && !self.page_fullscreen
                    && self.sidebar_targets().next().is_some()
            }
            Command::FocusMenu => self.menu_reaches(),
            Command::Clear => !self.today().is_empty(),
            Command::SortBySite => self.sorted_by_site(self.space).is_some(),
            Command::SortIntoFolders if self.desktop.active => {
                self.personal_profile().is_some() && self.today().len() > 1
            }
            Command::SortIntoFolders => self.browser.broom().is_some_and(super::Broom::sorts),
            Command::FavoriteTab => {
                let tab = self.selected;
                tab != 0 && !self.favorites.contains(&tab) && self.has_room_for(tab)
            }
            Command::Share => self.browser.has_share_sheet() && !self.url(self.selected).is_empty(),
            Command::RenameTab => {
                let favorite = self.favorites.contains(&self.selected);
                self.selected != 0 && !favorite && !self.menu_sidebar_hidden()
            }
            Command::NextSpace => space().is_some_and(|index| index + 1 < self.spaces.len()),
            Command::TurnOffBatterySaver => self.battery_saver.is_some(),
            Command::TranslatePage | Command::UseOriginal => self.offers_translation(command),
            Command::NewBoost | Command::EditBoost | Command::ViewBoosts => {
                self.offers_boost(command)
            }
            Command::MuteAll(muted) => self.tabs.values().any(|tab| tab.page.muted != muted),
            Command::ChangeProfile(None) => {
                self.profile_choices(self.space).is_some_and(|(_, new)| new)
            }
            Command::ToggleFullScreen => true,
            Command::DuplicateTab => crate::boards::id_in(&page.url).is_none(),
            Command::DuplicateBoard => crate::boards::id_in(&page.url).is_some(),
            Command::Exit => self.full_screen,
            Command::CheckForUpdates => self.browser.updates(),
            Command::ClearHistory => self.learning_profile().is_some(),
            Command::RestoreEarlierSidebar => !self.shown_backups().is_empty(),
            Command::ReopenClosedTab => self.reopens_closed(),
            Command::PreviousSpace => space().is_some_and(|index| index > 0),
            Command::NextTab | Command::PreviousTab => self.sidebar_targets().nth(1).is_some(),
            Command::OpenInMainWindow => self.little.is_some() && self.selected != 0,
            Command::MoveTabToWindow(window) => self.offers_move_to_window(Some(window)),
            Command::NameWindow => !self.is_sign_in() && self.little.is_none(),
            Command::MergeAllWindows => self.offers_merge_windows(),
            Command::ShowWindow(window) => self.other_windows().iter().any(|(id, _)| *id == window),
            Command::NewLittleWindow => self.little_windows,
            Command::NewNote => self.new_note,
            Command::NewNoteSplit => self.new_note && self.selected != 0,
            Command::AdjacentTab => self.little.is_none() && self.selected != 0,
            Command::TemporarySignIn => self.temporary_url(self.selected).is_some(),
            Command::AskPage | Command::NewTask => self.little.is_none() && !self.blank,
            Command::MoveSidebar => !self.desktop.active,
            Command::NewFolder
            | Command::PasteUrlAsTab
            | Command::SearchTabs
            | Command::NewWindow
            | Command::NewPrivateWindow
            | Command::NewBlankWindow
            | Command::CloseWindow
            | Command::ToggleSidebar
            | Command::NewSpace
            | Command::RenameSpace
            | Command::ExportSpace
            | Command::NewBoard
            | Command::ViewBoards
            | Command::ViewLibrary
            | Command::ViewArchive
            | Command::ClearArchive
            | Command::ViewDownloads
            | Command::ViewMedia
            | Command::ViewAgents
            | Command::ManageExtensions
            | Command::AddExtension
            | Command::ViewHistory
            | Command::SiteSearchSettings
            | Command::ClearBrowsingData
            | Command::KeyboardShortcuts
            | Command::About
            | Command::Import
            | Command::Passwords
            | Command::AutoFill
            | Command::AutoFillPasswords
            | Command::Welcome
            | Command::Appearance(_)
            | Command::RecordTrace
            | Command::StayOnTop
            | Command::ReportProblem
            | Command::Diagnostics
            | Command::CopyBuildInfo
            | Command::HelpCenter
            | Command::WhatsNew
            | Command::PrivacyPolicy
            | Command::Settings => true,
            _ => self.selected != 0,
        }
    }

    fn tabs_to_reset(&self) -> Vec<u64> {
        let Some(space) = self.shown_space() else {
            return Vec::new();
        };
        let away = |tab: &u64| {
            let page = self.page(*tab);
            page.away_from_pinned_url && !page.unloaded
        };
        space
            .pinned
            .iter()
            .copied()
            .filter(|&row| !space.is_folder(row))
            .filter(away)
            .collect()
    }

    pub(super) fn bar_name(
        &self,
        name: &'static str,
        command: Command,
        cx: &App,
    ) -> Option<&'static str> {
        if !self.offers(command) {
            return None;
        }
        match command {
            Command::TogglePin if self.pinned().contains(&self.selected) => Some(UNPIN_TAB),
            Command::Appearance(appearance) => (appearance != self.app_appearance).then_some(name),
            Command::ToggleSidebar if name == HIDE_SIDEBAR => {
                (!self.sidebar_hidden).then_some(name)
            }
            Command::ToggleDeveloperMode => {
                let on = self.page(self.selected).developer_mode;
                (name == developer_mode_title(on)).then_some(name)
            }
            Command::ChangeOrientation => {
                (name == orientation_title(self.stacked(self.selected))).then_some(name)
            }
            Command::RecordTrace => (name == trace::title(trace::recording(cx))).then_some(name),
            Command::ToggleFullScreen => {
                let title = match self.full_screen {
                    true => EXIT_FULL_SCREEN,
                    false => ENTER_FULL_SCREEN,
                };
                (name == title).then_some(name)
            }
            Command::StayOnTop => (self.browser.can_stay_on_top()
                && name
                    == if self.on_top {
                        DONT_STAY_ON_TOP
                    } else {
                        STAY_ON_TOP
                    })
            .then_some(name),
            Command::CheckForUpdates => (name == crate::updates::command_title(cx)).then_some(name),
            Command::MoveSidebar => {
                let to = match super::sidebar_right(cx) {
                    true => SIDEBAR_TO_LEFT,
                    false => SIDEBAR_TO_RIGHT,
                };
                (name == to && !self.desktop.active).then_some(name)
            }
            _ => Some(name),
        }
    }
}

impl Shell {
    pub(super) fn named_bar_rows(&self) -> Vec<NamedRow> {
        if self.one_space() {
            return Vec::new();
        }
        let chosen = !self.chosen.is_empty();
        let windows = self.window_rows();
        let tab = !chosen && self.selected != 0 && !self.favorites.contains(&self.selected);
        let for_chosen: Vec<u64> = match chosen {
            true => self
                .spaces_for_chosen()
                .into_iter()
                .map(|(space, ..)| space)
                .collect(),
            false => Vec::new(),
        };
        let mut rows = windows;
        for (index, space) in self.spaces.iter().enumerate() {
            if space.id == self.space {
                continue;
            }
            let name = &space.name;
            let mut row = |verb: &str, command| {
                rows.push((format!("{verb} {name}").into(), vec![name.clone()], command));
            };
            row("Focus", Command::SelectSpace(index));
            if tab && space.agent.is_empty() {
                row("Pin to", Command::PinToSpace(space.id));
                row("Move to", Command::MoveToSpace(space.id));
            } else if for_chosen.contains(&space.id) {
                row("Move to", Command::MoveToSpace(space.id));
            }
        }
        if let Some(space) = self.shown_space() {
            let shut = |row: &&u64| space.is_folder(**row) && !space.is_open(**row);
            for &folder in space.pinned.iter().filter(shut) {
                let name = space.folders.folders[&folder].0.clone();
                let command = Command::OpenFolder(folder);
                rows.push((format!("Open {name}").into(), vec![name], command));
            }
            let held = |folder: u64| tab && space.folder_of(self.selected) == folder;
            if (tab || chosen) && space.agent.is_empty() {
                for (folder, path) in super::menus::folder_paths(space) {
                    if held(folder) {
                        continue;
                    }
                    let name = space.folders.folders[&folder].0.clone();
                    let command = Command::MoveToFolder(folder);
                    rows.push((format!("Move to {path}").into(), vec![name], command));
                }
            }
        }
        rows
    }

    pub(super) fn numbered_bar_row(&self, typed: &str, cx: &App) -> Option<NamedRow> {
        let number = typed.chars().find(|c| ('1'..='9').contains(c))?;
        let index = number as usize - '1' as usize;
        self.numbered(index, self.sidebar_rows().len(), cx)?;
        let words = vec![
            format!("{number}. tab").into(),
            format!("{number}. item").into(),
        ];
        Some((
            format!("Go to Sidebar Item {number}").into(),
            words,
            Command::SelectTab(index),
        ))
    }
}

pub(super) fn space_tabs(space: &Space) -> impl Iterator<Item = u64> + '_ {
    let pinned = space.pinned.iter().filter(|&&row| !space.is_folder(row));
    pinned.chain(&space.today).copied()
}

pub(super) fn private_runs(command: Command) -> bool {
    !matches!(
        command,
        Command::ReopenClosedTab
            | Command::NewLittleWindow
            | Command::TogglePin
            | Command::FavoriteTab
            | Command::NewFolder
            | Command::CollapseFolders
            | Command::CollapsePinned
            | Command::ExpandPinned
            | Command::ExpandFolders
            | Command::BackToPinnedUrl
            | Command::ResetSpaceTabs
            | Command::NewSpace
            | Command::RenameSpace
            | Command::ExportSpace
            | Command::ChangeProfile(_)
            | Command::DeleteProfile(_)
            | Command::RestoreSidebar(_)
            | Command::RestoreEarlierSidebar
            | Command::SelectSpace(_)
            | Command::MoveToSpace(_)
            | Command::PinToSpace(_)
            | Command::OpenFolder(_)
            | Command::MoveToFolder(_)
            | Command::NextSpace
            | Command::PreviousSpace
            | Command::ViewArchive
            | Command::ClearArchive
            | Command::ClearHistory
            | Command::SortIntoFolders
            | Command::ViewAgents
            | Command::NewBoost
            | Command::EditBoost
            | Command::ViewBoosts
            | Command::ViewHistory
            | Command::SiteSearchSettings
            | Command::ClearBrowsingData
            | Command::ManageExtensions
            | Command::AddExtension
            | Command::ToggleDeveloperMode
            | Command::NewNote
            | Command::NewNoteSplit
            | Command::NewBoard
            | Command::DuplicateBoard
            | Command::ViewBoards
            | Command::MoveTabToWindow(_)
            | Command::MergeAllWindows
    )
}

pub(super) fn markdown_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '[' | ']') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::UserKeys;

    #[test]
    fn no_key_is_bound_twice() {
        for (at, &(key, ..)) in SHORTCUTS.iter().enumerate() {
            assert!(
                SHORTCUTS[..at].iter().all(|&(each, ..)| each != key),
                "{key} is bound twice"
            );
        }
    }

    #[test]
    fn ctrl_and_a_digit_show_the_spaces_in_order() {
        let keys = UserKeys::default();
        for number in 1..=9 {
            let key = format!("ctrl-{number}");
            let command = keys.command_for(&key, false);
            assert_eq!(command, Some(Command::SelectSpace(number - 1)));
        }
        assert_eq!(keys.label(Command::SelectSpace(0)).as_deref(), Some("⌃1"));
        assert_eq!(keys.label(Command::SelectSpace(9)), None);
    }

    #[test]
    fn key_chips_spell_their_chords_as_the_menus_do() {
        let stop = "cmd-.";
        let run = "cmd-enter";
        assert!(SHORTCUTS.contains(&(run, Command::BackToPinnedUrl, false)));
        assert_eq!(keystroke_label_on(stop, true), "Ctrl+.");
        assert_eq!(keystroke_label_on(run, true), "Ctrl+↩");
        assert_eq!(keystroke_label_on(stop, false), "⌘.");
        assert_eq!(keystroke_label_on(run, false), "⌘↩");
        for (key, symbol) in [("enter", "↩"), ("tab", "⇥")] {
            assert_eq!(key_name(key, false), symbol);
            assert_eq!(key_name(key, true), symbol);
        }
    }

    #[test]
    fn keys_off_the_mac_use_pc_modifiers_and_printed_symbols() {
        assert_eq!(keys_named("shift-cmd-k", false), ["⇧", "⌘", "K"]);
        assert_eq!(keys_named("ctrl-shift-k", true), ["Ctrl", "Shift", "K"]);
        assert_eq!(keys_named("escape", false), ["⎋"]);
        assert_eq!(keys_named("escape", true), ["Esc"]);
        assert_eq!(keys_named("alt-left", true), ["Alt", "←"]);
        assert_eq!(keys_named("ctrl-alt-backspace", true), ["Ctrl", "Alt", "⌫"]);
        assert_eq!(keys_named("ctrl-pagedown", true), ["Ctrl", "Page Down"]);
        assert_eq!(key_name("enter", false), "↩");
        assert_eq!(key_name("enter", true), "↩");
        assert_eq!(key_name("tab", true), "⇥");
        assert_eq!(key_name("backspace", true), "⌫");
        for (key, arrow) in [("up", "↑"), ("down", "↓"), ("left", "←"), ("right", "→")] {
            assert_eq!(key_name(key, false), arrow);
            assert_eq!(key_name(key, true), arrow);
        }
        for (key, mac, pc) in [
            ("escape", "⎋", "Esc"),
            ("delete", "⌦", "Del"),
            ("home", "↖", "Home"),
            ("end", "↘", "End"),
            ("pageup", "⇞", "Page Up"),
            ("pagedown", "⇟", "Page Down"),
        ] {
            assert_eq!(key_name(key, false), mac);
            assert_eq!(key_name(key, true), pc);
        }
    }

    #[test]
    fn off_the_mac_no_mac_modifier_or_mac_only_symbol_appears() {
        let forbidden = ['⌘', '⌥', '⌃', '⇧', '⎋', '⌦', '⇞', '⇟', '↖', '↘'];
        for &(keystroke, ..) in SHORTCUTS {
            let label = keystroke_label_on(keystroke, true);
            assert!(
                !label.chars().any(|c| forbidden.contains(&c)),
                "{keystroke} off the Mac produced {label:?}"
            );
            for chip in keystroke_keys_on(keystroke, true) {
                assert!(
                    !chip.chars().any(|c| forbidden.contains(&c)),
                    "{keystroke} chip off the Mac produced {chip:?}"
                );
            }
        }
        for key in [
            "enter",
            "escape",
            "up",
            "down",
            "left",
            "right",
            "tab",
            "backspace",
            "delete",
            "space",
            "pageup",
            "pagedown",
            "home",
            "end",
            "a",
        ] {
            let chord = format!("ctrl-alt-shift-cmd-{key}");
            for part in keys_named(&chord, true) {
                assert!(
                    !part.chars().any(|c| forbidden.contains(&c)),
                    "{chord} off the Mac produced {part:?}"
                );
            }
        }
    }

    #[test]
    fn history_is_not_a_reserved_key() {
        let keys = UserKeys::default();
        assert_eq!(keys.command_for("cmd-y", false), Some(Command::ViewHistory));
        assert_eq!(keys.command_for("cmd-y", true), None);
    }

    #[test]
    fn window_keys_are_reserved() {
        let keys = UserKeys::default();
        assert_eq!(keys.command_for("cmd-n", true), Some(Command::NewWindow));
        assert_eq!(
            keys.command_for("shift-cmd-n", true),
            Some(Command::NewPrivateWindow)
        );
        assert_eq!(
            keys.command_for("shift-cmd-w", true),
            Some(Command::CloseWindow)
        );
    }

    #[test]
    fn reset_all_tabs_is_found_by_name() {
        assert_eq!(
            Command::named("Reset all tabs in this Space"),
            Some(Command::ResetSpaceTabs)
        );
    }

    #[test]
    fn search_tabs_is_not_a_reserved_key() {
        let keys = UserKeys::default();
        assert_eq!(
            keys.command_for("shift-cmd-a", false),
            Some(Command::SearchTabs)
        );
        assert_eq!(keys.command_for("shift-cmd-a", true), None);
        assert!(keys.holds_keys("shift-cmd-a"));
        assert_eq!(keys.label(Command::SearchTabs).as_deref(), Some("⇧⌘A"));
    }

    #[gpui::test]
    fn search_tabs_lists_the_open_tabs_the_space_shown_first(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use gpui::VisualTestContext;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        cx.update(bind_keys);
        let (shell, cx): (gpui::Entity<Shell>, &mut VisualTestContext) =
            cx.add_window_view(|_, cx| Shell::new(browser, cx));
        shell.update(cx, |shell, cx| {
            let space =
                |id, name: &str| (id, name.into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space(1, "One"), space(2, "Two")], cx);
            shell.set_tabs(
                1,
                vec![10],
                vec![11, 12],
                Vec::new(),
                Folders::default(),
                cx,
            );
            shell.set_tabs(
                2,
                Vec::new(),
                vec![20, 21],
                Vec::new(),
                Folders::default(),
                cx,
            );
            for tab in [10, 11, 12, 20, 21] {
                let page = Page {
                    url: format!("https://{tab}.test/").into(),
                    ..Page::default()
                };
                shell.set_page(tab, page, cx);
            }
            shell.set_space(2, cx);
            shell.set_selected(21, cx);
            shell.set_space(1, cx);
            shell.set_selected(12, cx);
            shell.set_selected(11, cx);
        });
        cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));
        cx.simulate_keystrokes("shift-cmd-a");
        assert_eq!(host.searched_tabs.take(), [vec![12, 10, 21, 20]]);
        assert_eq!(
            host.command_bars.take().len(),
            1,
            "Search Tabs opens the one field"
        );
        assert!(
            !shell.read_with(cx, |shell, _| shell.new_tab),
            "it was a new tab"
        );
    }

    #[gpui::test]
    fn reset_all_tabs_takes_back_the_loaded_pinned_tabs(cx: &mut gpui::TestAppContext) {
        use std::{collections::HashMap, rc::Rc};

        use gpui::VisualTestContext;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx): (gpui::Entity<Shell>, &mut VisualTestContext) =
            crate::shell::recorder::shell_main_while_active(browser, cx);
        shell.update(cx, |shell, cx| {
            let space = (1, "One".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            let folders = Folders {
                folders: HashMap::from([(5, ("Folder".into(), false))]),
                parents: HashMap::from([(4, 5)]),
                ..Default::default()
            };
            shell.set_tabs(1, vec![2, 3, 5, 4, 6], vec![7], Vec::new(), folders, cx);
            for tab in [2, 3, 4, 7] {
                let unloaded = tab == 3;
                let page = Page {
                    away_from_pinned_url: true,
                    unloaded,
                    ..Page::default()
                };
                shell.set_page(tab, page, cx);
            }
            shell.set_space(1, cx);
            shell.set_selected(6, cx);
            host.take();
            shell.run(Command::ResetSpaceTabs, "ui", cx);
        });
        assert_eq!(
            host.take(),
            ["back to pinned url 2", "back to pinned url 4"]
        );
    }

    #[gpui::test]
    fn the_open_command_bar_follows_another_space(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        shell.update(cx, |shell, cx| {
            let space =
                |id, name: &str| (id, name.into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space(1, "One"), space(2, "Two")], cx);
            shell.set_tabs(
                1,
                Vec::new(),
                vec![11, 12],
                Vec::new(),
                Folders::default(),
                cx,
            );
            shell.set_tabs(
                2,
                Vec::new(),
                vec![21, 22],
                Vec::new(),
                Folders::default(),
                cx,
            );
            for tab in [11, 12, 21, 22] {
                let page = Page {
                    url: format!("https://{tab}.test/").into(),
                    ..Page::default()
                };
                shell.set_page(tab, page, cx);
            }
            shell.set_space(1, cx);
            shell.set_selected(11, cx);
            shell.run(Command::NewTab, "ui", cx);
            shell.set_space(2, cx);
            shell.set_selected(21, cx);
        });
        assert_eq!(host.followed_tabs.take(), [vec![22]]);
        assert!(
            shell.read_with(cx, |shell, _| shell.new_tab),
            "New Tab keeps its plate"
        );
        shell.update(cx, |shell, cx| shell.set_selected(22, cx));
        assert!(host.followed_tabs.take().is_empty());

        host.bar_open.set(false);
        shell.update(cx, |shell, cx| {
            shell.set_space(1, cx);
            shell.set_selected(11, cx);
        });
        assert!(host.followed_tabs.take().is_empty());
        assert!(!shell.read_with(cx, |shell, _| shell.new_tab));
    }

    #[gpui::test]
    fn the_open_url_bar_follows_another_tab_a_shortcut_shows(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use crate::shell::{Folders, Page, recorder::Recorder};

        for from in ["page", "ui"] {
            let host = Rc::new(Recorder::default());
            let browser = host.clone();
            let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
            shell.update(cx, |shell, cx| {
                let space = (1, "One".into(), None, 1, "".into(), "".into(), "".into());
                shell.set_spaces(vec![space], cx);
                shell.set_tabs(
                    1,
                    Vec::new(),
                    vec![11, 12],
                    Vec::new(),
                    Folders::default(),
                    cx,
                );
                for tab in [11, 12] {
                    let page = Page {
                        url: format!("https://{tab}.test/").into(),
                        ..Page::default()
                    };
                    shell.set_page(tab, page, cx);
                }
                shell.set_space(1, cx);
                shell.set_selected(11, cx);
                shell.run(Command::EditUrl, from, cx);
            });
            assert_eq!(host.bar_edits.take(), [Some(11)], "⌘L from the {from}");
            host.take();
            shell.update(cx, |shell, cx| shell.run(Command::NextTab, "ui", cx));
            assert_eq!(host.take(), ["select 12"], "⌘L from the {from}");
            shell.update(cx, |shell, cx| shell.set_selected(12, cx));
            assert_eq!(host.tabs_shown_to_bar.take(), [12], "⌘L from the {from}");
            assert!(
                shell.read_with(cx, |shell, _| shell.new_tab),
                "New Tab takes the plate, ⌘L from the {from}"
            );

            shell.update(cx, |shell, cx| shell.set_selected(12, cx));
            assert!(host.tabs_shown_to_bar.take().is_empty());
            host.bar_open.set(false);
            shell.update(cx, |shell, cx| shell.set_selected(11, cx));
            assert!(host.tabs_shown_to_bar.take().is_empty());
        }
    }

    #[gpui::test]
    fn edit_url_as_the_tab_shown_closes_edits_the_one_shown_next(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        let today = |shell: &mut Shell, tabs: Vec<u64>, cx: &mut Context<Shell>| {
            shell.set_tabs(1, Vec::new(), tabs, Vec::new(), Folders::default(), cx);
        };
        shell.update(cx, |shell, cx| {
            let space = (1, "One".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            today(shell, vec![4, 6, 7, 8], cx);
            for tab in [4, 6, 7, 8] {
                let page = Page {
                    url: format!("https://{tab}.test/").into(),
                    ..Page::default()
                };
                shell.set_page(tab, page, cx);
            }
            shell.set_space(1, cx);
            shell.set_selected(8, cx);
            today(shell, vec![4, 6, 7], cx);
            shell.run(Command::EditUrl, "ui", cx);
        });
        assert!(
            host.bar_edits.take().is_empty(),
            "the bar waits for the tab shown next"
        );
        shell.update(cx, |shell, cx| shell.set_selected(7, cx));
        assert_eq!(host.bar_edits.take(), [Some(7)]);

        shell.update(cx, |shell, cx| shell.run(Command::EditUrl, "ui", cx));
        assert_eq!(host.bar_edits.take(), [Some(7)]);

        shell.update(cx, |shell, cx| {
            today(shell, vec![4, 6], cx);
            shell.run(Command::EditUrl, "ui", cx);
            shell.run(Command::NewTab, "ui", cx);
            shell.set_selected(6, cx);
        });
        assert_eq!(host.bar_edits.take(), [None], "only ⌘T's bar opened");

        shell.update(cx, |shell, cx| {
            today(shell, Vec::new(), cx);
            shell.run(Command::EditUrl, "ui", cx);
            shell.set_selected(0, cx);
        });
        assert_eq!(host.bar_edits.take(), [None]);
    }

    #[gpui::test]
    fn close_tab_as_the_tab_shown_closes_closes_the_one_shown_next(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        let today = |shell: &mut Shell, tabs: Vec<u64>, cx: &mut Context<Shell>| {
            shell.set_tabs(1, Vec::new(), tabs, Vec::new(), Folders::default(), cx);
        };
        let closes = |host: &Recorder| {
            host.take()
                .into_iter()
                .filter(|call| call.starts_with("close"))
                .collect::<Vec<_>>()
        };
        shell.update(cx, |shell, cx| {
            let space = (1, "One".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            today(shell, vec![4, 6, 7, 8], cx);
            for tab in [4, 6, 7, 8] {
                let page = Page {
                    url: format!("https://{tab}.test/").into(),
                    ..Page::default()
                };
                shell.set_page(tab, page, cx);
            }
            shell.set_space(1, cx);
            shell.set_selected(8, cx);
            shell.run(Command::CloseTab, "page", cx);
        });
        assert_eq!(closes(&host), ["close 8"]);

        shell.update(cx, |shell, cx| {
            today(shell, vec![4, 6, 7], cx);
            shell.run(Command::CloseTab, "ui", cx);
        });
        assert_eq!(
            closes(&host),
            Vec::<String>::new(),
            "⌘W waits for the tab shown next"
        );
        shell.update(cx, |shell, cx| shell.set_selected(7, cx));
        assert_eq!(closes(&host), ["close 7"], "⌘W closes the tab shown next");

        shell.update(cx, |shell, cx| {
            today(shell, vec![4, 6], cx);
            shell.run(Command::CloseTab, "ui", cx);
            shell.run(Command::CloseTab, "ui", cx);
            shell.set_selected(6, cx);
        });
        assert_eq!(closes(&host), ["close 6"]);
        shell.update(cx, |shell, cx| {
            today(shell, vec![4], cx);
            shell.set_selected(4, cx);
        });
        assert_eq!(
            closes(&host),
            ["close 4"],
            "the second press closes the next"
        );

        shell.update(cx, |shell, cx| {
            today(shell, Vec::new(), cx);
            shell.run(Command::CloseTab, "ui", cx);
            shell.set_selected(0, cx);
        });
        assert!(
            closes(&host).is_empty(),
            "nothing closes for the press in the gap"
        );
        shell.update(cx, |shell, cx| shell.run(Command::CloseTab, "ui", cx));
        assert_eq!(closes(&host), ["close window"]);

        shell.update(cx, |shell, cx| {
            let space =
                |id, name: &str| (id, name.into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space(1, "One"), space(2, "Two")], cx);
            today(shell, vec![5], cx);
            shell.set_tabs(2, Vec::new(), vec![9], Vec::new(), Folders::default(), cx);
            shell.set_selected(5, cx);
            today(shell, Vec::new(), cx);
            shell.run(Command::CloseTab, "ui", cx);
            shell.set_selected(9, cx);
            shell.set_space(2, cx);
        });
        assert!(closes(&host).is_empty(), "another Space's tab stays");
    }

    #[gpui::test]
    fn close_tab_waiting_ends_with_the_next_selection_or_action(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        let closes = |host: &Recorder| {
            host.take()
                .into_iter()
                .filter(|call| call.starts_with("close"))
                .collect::<Vec<_>>()
        };
        shell.update(cx, |shell, cx| {
            let space =
                |id, name: &str| (id, name.into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space(1, "One"), space(2, "Two")], cx);
            shell.set_tabs(2, Vec::new(), vec![9], Vec::new(), Folders::default(), cx);
            for tab in [3, 4, 6, 7, 8, 9] {
                let page = Page {
                    url: format!("https://{tab}.test/").into(),
                    ..Page::default()
                };
                shell.set_page(tab, page, cx);
            }
            shell.set_space(1, cx);
        });
        let press_in_the_gap = |shell: &gpui::Entity<Shell>,
                                shown: u64,
                                rest: Vec<u64>,
                                cx: &mut gpui::VisualTestContext| {
            shell.update(cx, |shell: &mut Shell, cx| {
                let mut tabs = rest.clone();
                tabs.insert(0, shown);
                shell.set_tabs(1, Vec::new(), tabs, Vec::new(), Folders::default(), cx);
                shell.set_selected(shown, cx);
                shell.run(Command::CloseTab, "page", cx);
                shell.set_tabs(1, Vec::new(), rest, Vec::new(), Folders::default(), cx);
                shell.run(Command::CloseTab, "ui", cx);
            });
        };

        press_in_the_gap(&shell, 8, vec![7, 6, 4, 3], cx);
        shell.update(cx, |shell, cx| {
            shell.select(4, cx);
            shell.set_selected(7, cx);
            shell.set_selected(4, cx);
        });
        assert_eq!(closes(&host), ["close 8"], "the tab the user picked stays");

        press_in_the_gap(&shell, 4, vec![7, 6, 3], cx);
        shell.update(cx, |shell, cx| {
            shell.run(Command::NewTab, "ui", cx);
            shell.set_selected(7, cx);
        });
        assert_eq!(closes(&host), ["close 4"], "⌘T after the press keeps 7");

        press_in_the_gap(&shell, 7, vec![6, 3], cx);
        shell.update(cx, |shell, cx| {
            shell.task_core = 2;
            shell.set_selected(6, cx);
            shell.task_core = 0;
            shell.set_selected(6, cx);
        });
        assert_eq!(
            closes(&host),
            ["close 7"],
            "6 stays after a task's page took the selection"
        );

        press_in_the_gap(&shell, 6, vec![3], cx);
        shell.update(cx, |shell, cx| {
            shell.set_space(2, cx);
            shell.set_selected(9, cx);
            shell.set_space(1, cx);
            shell.set_selected(3, cx);
        });
        assert_eq!(closes(&host), ["close 6"], "9 and 3 stay");
    }

    #[gpui::test]
    fn site_search_settings_open_from_the_bar_but_not_in_a_private_window(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::rc::Rc;

        use gpui::AppContext as _;

        use crate::shell::{Browser, recorder::Recorder};

        let host = Rc::new(Recorder::default());
        let browser: Rc<dyn Browser> = host.clone();
        let regular = cx.new(|cx| Shell::new(browser.clone(), cx));
        let private =
            cx.new(|cx| Shell::private_window(browser, 1, "Private Window".into(), 1, cx));
        let found = |shell: &gpui::Entity<Shell>, typed: &str, cx: &mut gpui::TestAppContext| {
            shell.read_with(cx, |shell, cx| {
                find_commands(typed, &UserKeys::default(), |name, command| {
                    shell.bar_name(name, command, cx)
                })
                .into_iter()
                .map(|row| row.name.to_string())
                .collect::<Vec<_>>()
            })
        };
        for typed in ["site search", "search engines", "keywords"] {
            let name = "Site Search Settings".to_string();
            assert_eq!(found(&regular, typed, cx).first(), Some(&name), "{typed}");
            assert!(!found(&private, typed, cx).contains(&name), "{typed}");
        }

        regular.update(cx, |shell, cx| {
            shell.run(Command::SiteSearchSettings, "bar", cx)
        });
        assert_eq!(host.site_search_settings.get(), 1);
        private.update(cx, |shell, cx| {
            shell.run(Command::SiteSearchSettings, "bar", cx)
        });
        assert_eq!(
            host.site_search_settings.get(),
            1,
            "a private window opened it"
        );
    }

    #[gpui::test]
    fn clear_browsing_data_opens_from_its_key_and_the_bar_but_not_in_a_private_window(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::rc::Rc;

        use gpui::AppContext as _;

        use crate::shell::{Browser, recorder::Recorder};

        let keys = UserKeys::default();
        let key = "shift-cmd-backspace";
        assert_eq!(
            keys.command_for(key, false),
            Some(Command::ClearBrowsingData)
        );
        assert_eq!(keys.command_for(key, true), None);
        assert_eq!(
            keys.label(Command::ClearBrowsingData).as_deref(),
            Some("⇧⌘⌫")
        );

        let host = Rc::new(Recorder::default());
        let browser: Rc<dyn Browser> = host.clone();
        let regular = cx.new(|cx| Shell::new(browser.clone(), cx));
        let private =
            cx.new(|cx| Shell::private_window(browser, 1, "Private Window".into(), 1, cx));
        let found = |shell: &gpui::Entity<Shell>, typed: &str, cx: &mut gpui::TestAppContext| {
            shell.read_with(cx, |shell, cx| {
                find_commands(typed, &UserKeys::default(), |name, command| {
                    shell.bar_name(name, command, cx)
                })
                .into_iter()
                .map(|row| row.name.to_string())
                .collect::<Vec<_>>()
            })
        };
        let name = "Clear Browsing Data…".to_string();
        for typed in ["clear browsing", "cookies"] {
            assert!(found(&regular, typed, cx).contains(&name), "{typed}");
            assert!(!found(&private, typed, cx).contains(&name), "{typed}");
        }

        regular.update(cx, |shell, cx| {
            shell.run(Command::ClearBrowsingData, "key", cx)
        });
        assert_eq!(host.clear_browsing_data.get(), 1);
        private.update(cx, |shell, cx| {
            shell.run(Command::ClearBrowsingData, "key", cx)
        });
        assert_eq!(
            host.clear_browsing_data.get(),
            1,
            "a private window opened it"
        );
    }

    #[gpui::test]
    fn paste_url_as_new_tab_opens_only_a_web_link(cx: &mut gpui::TestAppContext) {
        let shell_with = crate::shell::drag::detents::shell_with;
        let (shell, host) = shell_with(cx, &[], &[2], Default::default());
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
            "https://example.org/gpui".into(),
        ));
        let paste = |text: &str, cx: &mut gpui::TestAppContext| {
            host.copied.borrow_mut().push(text.into());
            host.take();
            shell.update(cx, |shell, cx| {
                shell.run(Command::PasteUrlAsTab, "page", cx)
            });
            host.take()
                .into_iter()
                .filter(|call| call.starts_with("open "))
                .collect::<Vec<_>>()
        };
        let opened = paste(" https://example.com/a?b \n", cx);
        assert_eq!(opened, ["open https://example.com/a?b false 0 0"]);
        for text in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "some words",
            "",
        ] {
            assert!(paste(text, cx).is_empty(), "{text:?} opened a tab");
        }
        let keys = UserKeys::default();
        assert_eq!(
            keys.command_for("alt-cmd-v", false),
            Some(Command::PasteUrlAsTab)
        );
    }

    #[gpui::test]
    fn developer_mode_s_row_says_what_it_would_do(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use gpui::AppContext;

        use crate::shell::{Folders, Page, recorder::Recorder};

        let listed = |shell: &Shell, cx: &App| -> Vec<&str> {
            let named = |name, command| shell.bar_name(name, command, cx);
            (find_commands("developer mode", &UserKeys::default(), named).into_iter())
                .filter(|found| found.command == Command::ToggleDeveloperMode)
                .map(|found| {
                    if found.name == DEVELOPER_MODE_ON {
                        "on"
                    } else {
                        "off"
                    }
                })
                .collect()
        };
        let page = |url: &str, developer_mode| Page {
            url: url.to_string().into(),
            developer_mode,
            ..Page::default()
        };
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let shell = cx.new(|cx| {
            let mut shell = Shell::new(browser, cx);
            let space = (1, "One".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_page(10, page("https://example.com/", false), cx);
            shell.set_selected(10, cx);
            shell
        });
        shell.update(cx, |shell, cx| {
            assert_eq!(listed(shell, cx), ["on"]);
            shell.run(Command::ToggleDeveloperMode, "bar", cx);
            shell.set_page(10, page("http://localhost:3000/", true), cx);
            assert_eq!(listed(shell, cx), ["off"]);
            shell.run(Command::ToggleDeveloperMode, "bar", cx);
            shell.set_page(10, page("chrome://settings/", false), cx);
            assert!(listed(shell, cx).is_empty());
        });
        let calls = host.take();
        let changes: Vec<&String> = calls
            .iter()
            .filter(|call| call.contains("developer"))
            .collect();
        assert_eq!(
            changes,
            ["developer mode 10 true", "developer mode 10 false"]
        );

        let browser = host.clone();
        let private = cx.new(|cx| {
            let mut shell = Shell::private_window(browser, 1, "Private".into(), 0, cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_page(10, page("http://localhost:3000/", true), cx);
            shell.set_selected(10, cx);
            shell
        });
        private.update(cx, |shell, cx| assert!(listed(shell, cx).is_empty()));
    }

    #[gpui::test]
    fn record_a_trace_s_row_says_what_it_would_do(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use gpui::AppContext;

        use crate::shell::recorder::Recorder;

        let listed = |shell: &Shell, cx: &App| -> Vec<&str> {
            let named = |name, command| shell.bar_name(name, command, cx);
            (find_commands("trace", &UserKeys::default(), named).into_iter())
                .filter(|found| found.command == Command::RecordTrace)
                .map(|found| {
                    if found.name == trace::RECORD {
                        "record"
                    } else {
                        "stop"
                    }
                })
                .collect()
        };
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let shell = cx.new(|cx| Shell::new(browser, cx));
        shell.update(cx, |shell, cx| {
            assert_eq!(listed(shell, cx), ["record"]);
            shell.run(Command::RecordTrace, "bar", cx);
            assert_eq!(listed(shell, cx), ["stop"]);
        });
        assert_eq!(host.menu_bar.borrow().trace_title(), trace::STOP_RECORDING);
        shell.update(cx, |shell, cx| {
            shell.run(Command::RecordTrace, "ui", cx);
            assert_eq!(listed(shell, cx), ["record"]);
        });
        assert_eq!(host.menu_bar.borrow().trace_title(), trace::RECORD);
        let calls = host.take();
        let traced: Vec<&String> = calls.iter().filter(|call| call.contains("trace")).collect();
        assert_eq!(
            traced,
            [
                "start trace",
                "trace note shown",
                "trace note hidden",
                "stop trace"
            ]
        );
    }

    #[gpui::test]
    fn new_note_opens_in_the_spaces_service_and_new_note_split_beside_the_tab(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::rc::Rc;

        use gpui::AppContext as _;

        use crate::shell::{Browser, Folders, recorder::Recorder};

        assert_eq!(
            UserKeys::default().command_for("ctrl-shift-n", false),
            Some(Command::NewNote)
        );
        let host = Rc::new(Recorder::default());
        let browser: Rc<dyn Browser> = host.clone();
        let regular = cx.new(|cx| Shell::new(browser.clone(), cx));
        regular.update(cx, |shell, cx| {
            let space = (2, "Work".into(), None, 0, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(2, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_space(2, cx);
            shell.set_selected(10, cx);
            shell.run(Command::NewNote, "keys", cx);
            shell.run(Command::NewNoteSplit, "command bar", cx);
        });
        assert_eq!(*host.notes.borrow(), [(2, None), (2, Some(10))]);

        let private =
            cx.new(|cx| Shell::private_window(browser, 1, "Private Window".into(), 1, cx));
        private.update(cx, |shell, cx| shell.run(Command::NewNote, "keys", cx));
        assert_eq!(
            host.notes.borrow().len(),
            2,
            "a private window opened a note"
        );
    }

    fn shell_with_today(
        cx: &mut gpui::TestAppContext,
        tabs: Vec<u64>,
    ) -> (
        gpui::Entity<Shell>,
        std::rc::Rc<super::super::recorder::Recorder>,
    ) {
        use gpui::AppContext;
        let host = std::rc::Rc::new(super::super::recorder::Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            let space = (1, "Space".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), tabs, Vec::new(), Default::default(), cx);
            shell.set_space(1, cx);
        });
        (shell, host)
    }

    #[gpui::test]
    fn a_shortcut_acts_on_the_window_just_made_key(cx: &mut gpui::TestAppContext) {
        cx.update(bind_keys);
        let (first, first_host) = shell_with_today(cx, vec![11, 12]);
        let (_second, second_host) = shell_with_today(cx, vec![21, 22]);
        cx.run_until_parked();
        first_host.take();
        second_host.take();

        let later = window_became_key(first.downgrade());
        cx.update(|cx| cx.dispatch_action(&Run(Command::SelectTab(1))));
        let asked = |host: &super::super::recorder::Recorder| -> Vec<String> {
            let calls = host.take();
            calls
                .into_iter()
                .filter(|call| call.starts_with("select "))
                .collect()
        };
        assert_eq!(
            asked(&first_host),
            ["select 12"],
            "the window made key showed its tab"
        );
        assert!(
            asked(&second_host).is_empty(),
            "the window behind showed nothing"
        );

        cx.update(later);
        cx.update(|cx| cx.dispatch_action(&Run(Command::SelectTab(0))));
        assert_eq!(
            asked(&first_host),
            ["select 11"],
            "and still does once the shell has heard"
        );
    }

    #[gpui::test]
    fn a_window_opened_in_front_keeps_the_shortcuts_from_one_made_key_before(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(bind_keys);
        let (behind, behind_host) = shell_with_today(cx, vec![11]);
        cx.run_until_parked();

        let behind_heard = window_became_key(behind.downgrade());
        let (opened, opened_host) = shell_with_today(cx, vec![21]);
        let opened_heard = window_became_key(opened.downgrade());
        cx.update(behind_heard);
        behind_host.take();
        opened_host.take();
        let closed = |host: &super::super::recorder::Recorder| {
            host.take().iter().any(|call| call == "close window")
        };

        cx.update(|cx| cx.dispatch_action(&Run(Command::CloseWindow)));
        assert!(closed(&opened_host), "⇧⌘W closed the window opened");
        assert!(!closed(&behind_host), "and not the one behind");

        cx.update(opened_heard);
        cx.update(|cx| cx.dispatch_action(&Run(Command::CloseWindow)));
        assert!(
            closed(&opened_host),
            "and still does once the window opened has heard"
        );
        assert!(!closed(&behind_host), "the one behind still isn't closed");
    }

    #[gpui::test]
    fn new_board_names_its_row_and_a_private_window_makes_none(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;

        use gpui::AppContext as _;

        use crate::shell::{Browser, Naming};

        assert_eq!(
            UserKeys::default().command_for("ctrl-shift-e", false),
            Some(Command::NewBoard)
        );
        let (shell, host) = shell_with_today(cx, vec![10]);
        shell.update(cx, |shell, cx| {
            assert!(shell.offers(Command::NewBoard));
            shell.run(Command::NewBoard, "keys", cx);
        });
        cx.run_until_parked();
        shell.update(cx, |shell, cx| {
            let renaming = shell
                .renaming
                .as_ref()
                .expect("no field for the Board's name");
            assert!(matches!(renaming.naming, Naming::Tab(900)));
            let field = renaming.name.read(cx);
            assert_eq!((field.text(), field.selection()), ("Board", 0..5));
        });
        assert_eq!(host.boards.borrow().len(), 1);

        let browser: Rc<dyn Browser> = host.clone();
        let private =
            cx.new(|cx| Shell::private_window(browser, 1, "Private Window".into(), 1, cx));
        private.update(cx, |shell, cx| {
            assert!(!shell.offers(Command::NewBoard));
            assert_eq!(shell.bar_name("New Board", Command::NewBoard, cx), None);
            shell.run(Command::NewBoard, "keys", cx);
        });
        assert_eq!(
            host.boards.borrow().len(),
            1,
            "a private window made a Board"
        );
    }

    #[gpui::test]
    fn new_note_off_is_in_no_menu_bar_or_key(cx: &mut gpui::TestAppContext) {
        let (shell, host) = shell_with_today(cx, vec![10]);
        shell.update(cx, |shell, cx| {
            shell.set_selected(10, cx);
            shell.set_new_note(false, cx);
        });
        shell.read_with(cx, |shell, cx| {
            assert!(!shell.offers(Command::NewNote));
            assert!(!shell.offers(Command::NewNoteSplit));
            assert_eq!(shell.bar_name("New Note", Command::NewNote, cx), None);
        });
        shell.update(cx, |shell, cx| {
            shell.run(Command::NewNote, "keys", cx);
            shell.run(Command::NewNoteSplit, "command bar", cx);
        });
        assert!(
            host.notes.borrow().is_empty(),
            "New Note ran while it's off"
        );
        shell.update(cx, |shell, cx| {
            shell.set_new_note(true, cx);
            shell.run(Command::NewNote, "keys", cx);
        });
        assert_eq!(
            host.notes.borrow().len(),
            1,
            "New Note didn't run once on again"
        );
    }
}
