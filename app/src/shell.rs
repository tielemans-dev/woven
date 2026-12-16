use crate::tokens::shell::NAV;
use crate::tokens::shell::NAV_HOVERED;
use std::time::Instant;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::{
    AnyElement, App, BackgroundExecutor, Bounds, BoxShadow, Context, CursorStyle, DispatchPhase,
    Entity, FocusHandle, Focusable, Global, Hsla, Image, MouseButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ResizeEdge, Rgba, Role,
    ScrollHandle, SharedString, Size, Subscription, Task, Window, WindowTextSystem, canvas, div,
    point, prelude::*, px, rgb, rgba, svg,
};

use crate::{
    palette::{Palette, Tone},
    passwords::Key,
    text_input::{self, TextInput},
    theme::{Appearance, Theme},
};

mod access;
mod agent_feed;
mod agent_pointer;
mod agent_spaces;
#[cfg(test)]
mod app_menu_tests;
mod arrange;
mod assets;
#[cfg(test)]
mod autofill_tests;
#[cfg(test)]
mod bar_commands_tests;
mod bar_usage;
#[cfg(test)]
mod bar_usage_tests;
mod battery;
#[cfg(test)]
mod blank_tests;
mod block_pick;
#[cfg(test)]
mod board_title_tests;
mod boost;
mod broom;
mod browser;
mod by_site;
#[cfg(test)]
mod by_site_tests;
mod card_strip;
mod cast;
mod chooser;
mod chosen;
mod site_data;
mod tab_groups;
pub(crate) use tab_groups::TidyRules;
mod chosen_drag;
#[cfg(test)]
mod chosen_folder_tests;
mod clean_link;
#[cfg(test)]
mod close_tab;
mod command_names;
mod commands;
#[cfg(test)]
mod copy_tests;
mod display_face;
mod drag;
mod drm_note;
#[cfg(test)]
mod edge_cursor_tests;
mod export;
mod extensions;
mod favorites;
#[cfg(test)]
mod favorites_scope;
mod files;
mod fly_in;
mod footer;
#[cfg(test)]
mod full_screen;
mod full_screen_escape;
mod header;
#[cfg(test)]
mod help_tests;
mod history;
mod hover_cards;
mod into_folder;
#[cfg(test)]
mod kept_tests;
mod keys;
mod launch_room;
mod library;
pub use library::journal;
#[cfg(test)]
mod library_leave_tests;
mod link;
#[cfg(test)]
mod link_previews;
#[cfg(test)]
mod link_target;
mod little;
#[cfg(test)]
mod little_tests;
mod live_folders;
mod media_player;
mod menu_bar;
mod menu_keys;
mod menus;
mod naming;
mod new_space;
mod new_window;
mod noted;
#[cfg(test)]
mod own_plane_tests;
mod page_dialog;
mod page_ends;
mod page_menu;
mod page_motion;
mod pair;
mod panes;
mod permission;
mod portrait;
#[cfg(test)]
mod profile_move_tests;
#[cfg(test)]
mod pure_page_tests;
mod secure_connections;
#[cfg(test)]
mod secure_connections_tests;
#[cfg(test)]
mod side_tests;
mod sort_folders;
#[cfg(test)]
mod space_order_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod window_corner_tests;
#[cfg(test)]
mod window_move_tests;
pub use agent_feed::{send_agents, send_past_stand_ins};
mod picture;
mod recent_tabs;
#[cfg(test)]
mod recent_tabs_tests;
#[cfg(test)]
pub(crate) mod recorder;
mod report_problem;
mod return_mark;
mod rows;
mod safe_start;
mod scripting;
mod scroller;
pub use scroller::{ScrollBarsShown, follow_scroll_bars};
pub mod ask;
mod desktop;
pub mod quick;
pub(crate) mod scaled;
mod side_panel;
mod sidebar;
mod sidebar_backups;
mod sidebar_keys;
mod sign_in_window;
#[cfg(test)]
mod sign_in_window_tests;
mod space_order;
mod split_targets;
pub(crate) mod swap;
mod swipe;
#[cfg(test)]
mod tab_background_tests;
mod themes;
mod tile_theme;
mod trace;
mod translate;
mod trouble;
mod undo;
mod update_banner;
mod windows;

pub use assets::Assets;
pub use bar_usage::{HistoryDeleted, PICKS_FILE, history_deleted, move_old_picks, picked_in_bar};
pub use battery::PAUSED;
pub use broom::Broom;
pub use browser::{
    Browser, Folders, MediaAction, OpenWindow, Page, Setting, Split, Trouble, Volume, WindowButton,
    WindowButtonGeometry,
};
pub use cast::{Cast, CastDevice, CastState};
pub use chooser::{Chooser, ChooserDevice, DeviceKind, Scan};
use clean_link::clean_link;
pub use command_names::{BLANK_WINDOW_ITEM, STAY_ON_TOP};
use commands::ShellHandle;
pub use commands::{
    BAR_ROWS, BAR_TABS_SHOWN, BarCommand, BarSpace, BarTab, CancelName, Command, KEY_CONTEXT,
    KeepName, Match, OVERLAY_KEY_CONTEXT, Run, agents_page_shown, bar_commands, bind_keys,
    copy_from_bar, copy_url_of_preview, find_commands, key_name, keystroke_keys, keystroke_label,
    menu_item, pane_added, pressed_label, run_from_bar, shown_tab, window_became_key,
    with_named_rows,
};
pub use display_face::{display_text, display_text_weighted};
pub use drag::{WindowDragEnd, dropped_urls};
pub use drm_note::{Elsewhere, PlayReady};
pub use extensions::{
    Extension, ExtensionAction, ExtensionCommand, ExtensionStatus,
    menu_item as extension_menu_item, pin_menu_item as extension_pin_menu_item,
};
pub use favorites::FavoritesScope;
use fly_in::Flight;
pub use history::HistoryPage;
pub(crate) use keys::binding_commands;
pub use keys::{
    Holder, OFF_THE_MAC, Refused, SecondPress, UserKeys, change_keys, chrome_twins, follow_layout,
    page_key_answer, page_keystroke, rebindable, recorded, reserved, shortcut_found, user_keys,
    view_binding, web_keystroke, written_as,
};
use library::Section;
pub(crate) use library::bytes;
pub use library::{
    Archived, Captured, Download, DownloadAction, DownloadState, FilePreview, Visited,
};
pub use live_folders::{LiveAnswer, LiveItem, LiveList, LiveSource, PullState};
pub use menu_bar::{MenuBar, ProfileChoice, SidebarBackup};
use menus::MenuAction;
pub use menus::profile_goes_with;
pub use menus::{MakerMark, MenuEntry, check_profile_name, new_profile_name, profile_kept};
pub use page_dialog::{DialogKind, PageDialog, PageReply, SavedSignIn, ShownPageDialog};
pub use page_menu::{PageMenuItem, made_up as made_up_page_menu};
pub use pair::{Pair, PairKind};
pub use panes::page_frame;
use panes::{PaneList, pane_frames};
pub use permission::{Answer, Question, QuietMark};
pub use picture::{PagePicture, picture_answered};
pub use portrait::PortraitBackground;
pub use rows::LoneSpaceHeader;
pub use side_panel::SidePanel;
pub use sidebar::{SidebarEdge, SidebarRight, edge_reveals, sidebar_right};
use swap::{Swapped, Swaps};
pub use themes::{AppAppearance, app_appearance};
pub use trace::{RECORDING, STOP, recorded as trace_recorded};
pub use translate::{AlwaysTranslated, Translation};
pub use trouble::{NOT_RESPONDING, RELOAD, WAIT};
use undo::{Edit, What};

pub use crate::tokens::shell::CARD_INSET;
pub use crate::tokens::shell::CARD_RADIUS;
pub use crate::tokens::shell::SIDEBAR_WIDTH;
use crate::tokens::shell::SPLIT_GAP;
use crate::tokens::shell::WINDOW_RADIUS;

use crate::tokens::shell::FOCUS_GLOW;
use crate::tokens::shell::FOCUS_GLOW_ALPHA;
use woven_state::panes::MAX_PANES;
const PANE_LEAST: (f32, f32) = (50., 200.);
const PANE_SNAP: f32 = 15.;
const EXPANDED_OTHER: f32 = 220.;

const SIDEBAR_HIDE: f32 = 0.11;
const SIDEBAR_SHOW: f32 = 0.1;
use crate::tokens::shell::SIDEBAR_MAX;
use crate::tokens::shell::SIDEBAR_MIN;

pub use crate::tokens::shell::REVEAL_INSET;
const REVEAL_HOLD: f32 = 24.;
const REVEAL_WAIT: Duration = Duration::from_millis(100);
const REVEAL_MOVE: f32 = 3.;
const REVEAL_BACK: Duration = Duration::from_secs(1);
const REVEAL_IN_RESPONSE: f32 = 0.175;
const REVEAL_IN_DAMPING: f32 = 0.8;
const REVEAL_OUT_RESPONSE: f32 = 0.175;
const REVEAL_OUT_DAMPING: f32 = 0.76;
const REVEAL_OVERSHOOT: f32 = 8.;

use crate::tokens::shell::EDGE_STRIP;

const ROW_RESPONSE: f32 = 0.13;
const ROW_DAMPING: f32 = 0.9;
const DRAG_START: f32 = 4.;

fn moves_window(press: Option<Point<Pixels>>, at: Point<Pixels>) -> bool {
    press.is_some_and(|press| {
        let moved = at - press;
        moved.x.abs().max(moved.y.abs()) >= px(DRAG_START)
    })
}
const ROOM_OMEGA: f32 = 25.;
const FOLD_OPEN: f32 = 0.2;
const PEEK_IN: f32 = 0.15;
const FOLD_CLOSE_OMEGA: f32 = 25.;
const SWIPE_TRACKING: f32 = 0.5;
const SWIPE_FLICK: f32 = 5.;
const SWIPE_HISTORY: Duration = Duration::from_millis(100);
const SPACE_SETTLE: f32 = 0.19;
const SPACE_COLOR_TAU: f32 = 0.03;
const WHEEL_LINE: f32 = 10.;
const WHEEL_BURST: Duration = Duration::from_millis(49);
const WHEEL_REST: Duration = Duration::from_millis(250);

use crate::tokens::shell::NAV_PITCH;
use crate::tokens::shell::NAV_RADIUS;
use crate::tokens::shell::NAV_SIZE;
use crate::tokens::shell::{PAGE_OUTLINE, PAGE_OUTLINE_LIGHT, PAGE_OUTLINE_WIDTH};

use crate::tokens::shell::URL_BUTTON_GLYPH;
use crate::tokens::shell::URL_BUTTON_INSET;
use crate::tokens::shell::URL_BUTTON_SIZE;
use crate::tokens::shell::URL_FIELD_HEIGHT;
use crate::tokens::shell::URL_FIELD_TEXT_X;
use crate::tokens::shell::URL_FIELD_TOP;
use crate::tokens::shell::{BLOCK_GAP, BLOCK_TOP};
const LIST_TOP: f32 = URL_FIELD_TOP + URL_FIELD_HEIGHT + BLOCK_TOP;
use crate::tokens::shell::FOLDER_INDENT;
use crate::tokens::shell::NAME_HEIGHT;
use crate::tokens::shell::PLATE_INSET;
use crate::tokens::shell::ROW_HEIGHT;
use crate::tokens::shell::ROW_PITCH;
use crate::tokens::shell::TALL_FAVORITES;
use crate::tokens::shell::TILE_COLUMNS;
use crate::tokens::shell::TILE_GAP;
use crate::tokens::shell::TILE_HEIGHT;
use crate::tokens::shell::TILE_MIN;
use crate::tokens::shell::TILE_RADIUS;
const NEW_FOLDER: &str = "New Folder";
use crate::tokens::shell::FAVICON_SIZE;
use crate::tokens::shell::FAVICON_X;
pub use crate::tokens::shell::PLATE_RADIUS;
const TITLE_END_INSET: f32 = FAVICON_X - PLATE_INSET + (FAVICON_SIZE - FAVICON_DRAWN) / 2.;
use crate::tokens::shell::EMOJI_SIZE;
use crate::tokens::shell::FAVICON_DRAWN;
use crate::tokens::shell::HAIRLINE;
use crate::tokens::shell::TITLE_GAP;
use crate::tokens::shell::TODAY_GAP;
const COPIED_TIME: Duration = Duration::from_secs(2);
use crate::tokens::shell::FOOTER_HEIGHT;

use crate::palette::FIELD_PLATE as URL_FIELD;
use crate::tokens::shell::HOVERED;
use crate::tokens::shell::PRESSED;
use crate::tokens::shell::PRIVATE_SHADE;
use crate::tokens::shell::SECONDARY;
use crate::tokens::shell::TITLE;
pub const WINDOW_BUTTONS: [(f32, u32); 3] = [
    (20., WINDOW_BUTTON_CLOSE),
    (43., WINDOW_BUTTON_MINIMIZE),
    (66., WINDOW_BUTTON_ZOOM),
];
const DRAWS_WINDOW_BUTTONS: bool = cfg!(any(target_os = "linux", target_os = "windows"));
const ZOOM_GLYPH: &str = match cfg!(any(target_os = "linux", target_os = "windows")) {
    true => "icons/window-maximize.svg",
    false => "icons/window-full-screen.svg",
};
use crate::tokens::shell::WINDOW_BUTTON_CLOSE;
use crate::tokens::shell::WINDOW_BUTTON_GLYPH;
use crate::tokens::shell::WINDOW_BUTTON_MINIMIZE;
use crate::tokens::shell::WINDOW_BUTTON_Y;
use crate::tokens::shell::WINDOW_BUTTON_ZOOM;
use crate::tokens::shell::WINDOWS_BUTTON_GLYPH;
use crate::tokens::shell::WINDOWS_BUTTON_PLATE;
use crate::tokens::shell::WINDOWS_CLOSE_GLYPH;
use crate::tokens::shell::WINDOWS_CLOSE_HOVERED;

#[derive(Clone, Copy)]
pub struct NewNoteOn(pub bool);

impl Global for NewNoteOn {}

#[derive(Clone, Copy)]
pub struct CleanLinksOn(pub bool);

impl Global for CleanLinksOn {}

#[derive(Clone, Default)]
struct Tab {
    revision: u64,
    title: SharedString,
    page: Page,
    favicon: Option<Arc<Image>>,
    colour: Option<[f32; 3]>,
    site_colour: Option<Option<[f32; 3]>>,
    site_pinned_url: String,
    left_pinned_host: bool,
    background: Option<u32>,
}

impl Tab {
    fn keep_title(&mut self, title: SharedString) -> bool {
        replace(&mut self.title, title)
    }

    fn keep_favicon(&mut self, favicon: Option<Arc<Image>>) -> bool {
        let changed = replace(&mut self.favicon, favicon);
        if changed {
            self.colour = self.favicon.as_deref().and_then(tile_theme::main_colour);
        }
        changed
    }

    fn take_site_colour(&mut self) {
        if self.favicon.is_some() && !self.page.away_from_pinned_url && !self.page.loading {
            self.site_colour = Some(self.colour);
        }
    }

    fn keep_page(&mut self, page: Page) -> bool {
        replace(&mut self.page, page)
    }

    fn keep_background(&mut self, color: Option<u32>) -> bool {
        replace(&mut self.background, color)
    }
}

fn replace<T: PartialEq>(kept: &mut T, value: T) -> bool {
    let changed = *kept != value;
    if changed {
        *kept = value;
    }
    changed
}

fn open_in(spaces: &[Space], task_spaces: &[Space], favorites: &[u64], tab: u64) -> bool {
    favorites.contains(&tab)
        || spaces
            .iter()
            .chain(task_spaces)
            .any(|space| space.pinned.contains(&tab) || space.today.contains(&tab))
}

pub type SpaceEntry = (
    u64,
    SharedString,
    Option<u32>,
    u64,
    SharedString,
    SharedString,
    SharedString,
);

#[derive(Clone)]
struct Space {
    id: u64,
    name: SharedString,
    color: Option<u32>,
    theme: Option<Theme>,
    icon: SharedString,
    profile: u64,
    agent: SharedString,
    pinned: Vec<u64>,
    today: Vec<u64>,
    splits: Vec<Split>,
    folders: Folders,
    shown: u64,
    peeked: Vec<u64>,
    live_rooms: HashMap<u64, live_folders::LiveLayout>,
}

impl Space {
    fn rows(&self) -> (Vec<u64>, Vec<u64>) {
        (
            self.pinned_rows(self.folders.pinned_shut).collect(),
            self.today_rows(),
        )
    }

    fn today_rows(&self) -> Vec<u64> {
        let shown = self.panes(self.shown)[0];
        let mut rows = Vec::new();
        let mut folders = HashSet::new();
        for &tab in self.today.iter().filter(|&&tab| !self.later(tab)) {
            let folder = self.folder_of(tab);
            if folder != 0 && folders.insert(folder) {
                rows.push(folder);
            }
            if folder == 0 || self.is_open(folder) || tab == shown || self.peeked.contains(&tab) {
                rows.push(tab);
            }
        }
        rows
    }

    fn today_folder(&self, row: u64) -> bool {
        self.is_folder(row) && !self.pinned.contains(&row)
    }

    fn today_rows_in(&self, tabs: &[u64]) -> usize {
        let starts = |at: usize| {
            let folder = self.folder_of(tabs[at]);
            !self.later(tabs[at])
                && (folder == 0 || at == 0 || self.folder_of(tabs[at - 1]) != folder)
        };
        (0..tabs.len()).filter(|&at| starts(at)).count()
    }

    fn pinned_rows(&self, collapsed: bool) -> impl Iterator<Item = u64> + '_ {
        let shown = self.panes(self.shown)[0];
        let folded = move |row| collapsed || self.holders(row).any(|folder| !self.is_open(folder));
        let listed = move |row| row == shown || (!collapsed && self.peeked.contains(&row));
        let drawn = self.drawn_pinned();
        (0..drawn.len())
            .map(move |at| drawn[at])
            .filter(move |&row| !self.later(row) && (listed(row) || !folded(row)))
    }

    fn drawn_pinned(&self) -> std::borrow::Cow<'_, [u64]> {
        if self
            .live_rooms
            .values()
            .all(|layout| layout.tabs.is_empty())
        {
            return std::borrow::Cow::Borrowed(&self.pinned);
        }
        let mut pinned = self.pinned.clone();
        for (&folder, layout) in &self.live_rooms {
            if layout.tabs.is_empty() {
                continue;
            }
            pinned.retain(|row| !layout.tabs.contains(row));
            let own = |row: u64| row == folder || self.holders(row).any(|each| each == folder);
            let Some(at) = pinned.iter().rposition(|&row| own(row)) else {
                continue;
            };
            pinned.splice(at + 1..at + 1, layout.tabs.iter().copied());
        }
        std::borrow::Cow::Owned(pinned)
    }

    fn listed(&self, tab: u64) -> bool {
        (self.live_rooms.values()).any(|layout| layout.tabs.contains(&tab))
    }

    fn later(&self, tab: u64) -> bool {
        self.splits
            .iter()
            .any(|split| split.tabs[1..].contains(&tab))
    }

    fn collapsing_hides(&self) -> bool {
        self.pinned_rows(true).count() < self.pinned_rows(false).count()
    }

    fn shut(&self, row: u64) -> bool {
        self.folders.pinned_shut || self.holders(row).any(|folder| !self.is_open(folder))
    }

    fn is_folder(&self, row: u64) -> bool {
        self.folders.folders.contains_key(&row)
    }

    fn is_open(&self, folder: u64) -> bool {
        self.folders
            .folders
            .get(&folder)
            .is_some_and(|&(_, open)| open)
    }

    fn folder_of(&self, row: u64) -> u64 {
        self.folders.parents.get(&row).copied().unwrap_or(0)
    }

    fn holders(&self, row: u64) -> impl Iterator<Item = u64> + '_ {
        std::iter::successors(Some(self.folder_of(row)), |&folder| {
            Some(self.folder_of(folder))
        })
        .take_while(|&folder| folder != 0)
    }

    fn depth(&self, row: u64) -> usize {
        self.holders(row).count()
    }

    fn listed_depth(&self, row: u64) -> usize {
        match self
            .holders(row)
            .filter(|&folder| !self.is_open(folder))
            .last()
        {
            Some(outer) => self.depth(outer) + 1,
            None => self.depth(row),
        }
    }

    fn dotted(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        let shown = self.panes(self.shown)[0];
        std::iter::once(shown)
            .chain(self.peeked.iter().copied())
            .filter_map(|tab| {
                let outer = self.outer_closed(tab)?;
                (self.depth(tab) > self.depth(outer) + 1).then_some((outer, tab))
            })
    }

    fn outer_closed(&self, row: u64) -> Option<u64> {
        self.holders(row)
            .filter(|&folder| !self.is_open(folder))
            .last()
    }

    fn keep_peek(&mut self, next: u64) {
        let (shown, next) = (self.panes(self.shown)[0], self.panes(next)[0]);
        let mut peeked: Vec<u64> = (self.peeked.iter().copied())
            .filter(|&tab| tab != shown && tab != next && self.outer_closed(tab).is_some())
            .collect();
        if let Some(outer) = self.outer_closed(shown).filter(|_| shown != next) {
            log!("browser: folder {outer} keeps {shown}");
            peeked.push(shown);
        }
        self.peeked = peeked;
    }

    fn drop_peeks(&mut self, folder: u64) -> bool {
        let before = self.peeked.len();
        let peeked = std::mem::take(&mut self.peeked);
        self.peeked = (peeked.into_iter())
            .filter(|&tab| !self.holders(tab).any(|holder| holder == folder))
            .collect();
        self.peeked.len() != before
    }

    fn clears_last(&self, shown: u64) -> bool {
        let shown = self.panes(shown);
        !self.today.is_empty() && self.today.iter().all(|tab| shown.contains(tab))
    }

    fn panes(&self, tab: u64) -> PaneList<u64> {
        let split = self.splits.iter().find(|split| split.tabs.contains(&tab));
        split.map_or_else(|| PaneList::one(tab), |split| PaneList::of(&split.tabs))
    }

    fn stacked(&self, tab: u64) -> bool {
        self.splits
            .iter()
            .any(|split| split.stacked && split.tabs.contains(&tab))
    }

    fn shares(&self, tab: u64) -> PaneList<f64> {
        let split = self.splits.iter().find(|split| split.tabs.contains(&tab));
        split.map_or_else(PaneList::default, |split| PaneList::of(&split.shares))
    }

    fn expanded(&self, tab: u64) -> u64 {
        let split = self.splits.iter().find(|split| split.tabs.contains(&tab));
        split.map_or(0, |split| split.expanded)
    }

    fn slots(&self, head: f32) -> HashMap<Slot, f32> {
        let (pinned, today) = self.rows();
        slots(head, &pinned, &self.live_blocks(&pinned), &today)
    }

    fn live_blocks(&self, pinned: &[u64]) -> Vec<(usize, u64, usize, f32)> {
        let mut blocks = Vec::new();
        for (&folder, layout) in &self.live_rooms {
            if !self.is_open(folder) || self.shut(folder) {
                continue;
            }
            let own = |row: u64| row == folder || self.holders(row).any(|each| each == folder);
            let other = |row: u64| own(row) && !layout.tabs.contains(&row);
            let Some(first) = pinned.iter().rposition(|&row| other(row)) else {
                continue;
            };
            for (run, &room) in layout.runs.iter().enumerate() {
                let above = match run {
                    0 => Some(first),
                    _ => pinned.iter().position(|&row| row == layout.tabs[run - 1]),
                };
                if let Some(at) = above.filter(|_| room > 0.) {
                    blocks.push((at, folder, run, room));
                }
            }
        }
        blocks.sort_by_key(|&(at, folder, run, _)| (at, folder, run));
        blocks
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Naming {
    Window,
    Space(u64),
    Tab(u64),
    Split(u64),
    Folder(u64),
}

impl Naming {
    fn tab(self) -> Option<u64> {
        match self {
            Naming::Tab(tab) | Naming::Split(tab) => Some(tab),
            Naming::Window | Naming::Space(_) | Naming::Folder(_) => None,
        }
    }
}

static FIELDS_OPENED: AtomicU64 = AtomicU64::new(0);

pub fn fields_opened() -> u64 {
    FIELDS_OPENED.load(Ordering::Relaxed)
}

fn field_opens() -> u64 {
    FIELDS_OPENED.fetch_add(1, Ordering::Relaxed) + 1
}

struct Renaming {
    naming: Naming,
    name: Entity<TextInput>,
    opened: u64,
    in_library: bool,
    _watches: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Tab(u64),
    Divider,
    NewTab,
    Live(u64, usize),
}

#[derive(Clone, Copy)]
struct ListGlide {
    to: f32,
}

struct Opened {}

struct Closing {}

#[derive(Clone, Copy)]
enum Curve {
    Slide,
    Room,
    Fold { open: bool },
    Peek,
}

impl Curve {
    fn at(self, t: f32) -> Option<f32> {
        match self {
            Curve::Slide => row_spring(t),
            Curve::Room => critically_damped(t, ROOM_OMEGA),
            Curve::Fold { open: true } => {
                (t < FOLD_OPEN).then(|| cubic_bezier(0., 0., 0.58, 1., t / FOLD_OPEN))
            }
            Curve::Fold { open: false } => critically_damped(t, FOLD_CLOSE_OMEGA),
            Curve::Peek => (t < PEEK_IN).then(|| cubic_bezier(0., 0., 0.58, 1., t / PEEK_IN)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Favorite(usize),
    List(bool, usize),
}

struct Drag {
    tab: u64,
    incoming: bool,
    press: Point<Pixels>,
    origin: Point<Pixels>,
    pointer: Point<f32>,
    grab: (f32, Point<f32>),
    top: f32,
    moving: bool,
    span: (f32, f32),
    from: Place,
    to: Place,
    from_depth: usize,
    depth: usize,
    line: Option<f32>,
    resting: Option<(u64, Task<()>)>,
    onto: Option<(u64, bool)>,
    dropped: bool,
    over_page: Option<split_targets::OverPage>,
    shape: Shape,
    held: bool,
    space: u64,
    edge: Option<(bool, Instant)>,
    paged: Option<u64>,
    space_menu: bool,
}

#[derive(Clone, Copy)]
struct Shape {
    from: f32,
    tile: bool,
    start: Option<Instant>,
}

impl Shape {
    fn new(tile: bool) -> Self {
        Shape {
            from: if tile { 1. } else { 0. },
            tile,
            start: None,
        }
    }

    fn at(&self, now: Instant) -> f32 {
        let to = if self.tile { 1. } else { 0. };
        let done = self
            .start
            .and_then(|start| Curve::Room.at(now.duration_since(start).as_secs_f32()));
        done.map_or(to, |done| self.from + (to - self.from) * done)
    }

    fn turn(&mut self, tile: bool, now: Instant) {
        if tile != self.tile {
            *self = Shape {
                from: self.at(now),
                tile,
                start: Some(now),
            };
        }
    }
}

struct Swipe {
    from: u64,
    library: bool,
    across: Option<bool>,
    way: f32,
    samples: VecDeque<(Instant, f32)>,
    landing: Option<swipe::Landing>,
    ready: bool,
    turned: Option<Instant>,
    cards: Option<f32>,
}

struct Settle {
    space: u64,
    beside: Option<u64>,
    from: f32,
    velocity: f32,
    start: Instant,
    clock: BackgroundExecutor,
    next_door: bool,
}

struct FullScreenTiming {
    entering: bool,
    before: Size<Pixels>,
    laid: bool,
    drawn: bool,
}

impl Settle {
    fn color_left(&self) -> Option<f32> {
        let t = self.elapsed();
        self.next_door.then(|| (-t / SPACE_COLOR_TAU).exp())
    }

    fn offset(&self) -> Option<f32> {
        let omega = std::f32::consts::TAU / SPACE_SETTLE;
        let t = self.elapsed();
        let decay = (-omega * t).exp();
        let rise = self.velocity + omega * self.from;
        let offset = (self.from + rise * t) * decay;
        let speed = (self.velocity - omega * rise * t) * decay;
        (offset.abs() > 0.25 || speed.abs() > 10.).then_some(offset)
    }

    fn elapsed(&self) -> f32 {
        self.clock
            .now()
            .saturating_duration_since(self.start)
            .as_secs_f32()
    }
}

#[derive(Clone, Copy)]
enum Switch {
    Space(u64),
    Tab(u64),
}

pub struct ViewportChanged;

impl gpui::EventEmitter<ViewportChanged> for Shell {}

pub struct Shell {
    browser: Rc<dyn Browser>,
    focus_handle: FocusHandle,
    spaces: Vec<Space>,
    space: u64,
    renaming: Option<Renaming>,
    focus_renaming: bool,
    favorites: Vec<u64>,
    all_favorites: Vec<u64>,
    favorite_holders: HashMap<u64, u64>,
    favorite_splits: Vec<Split>,
    favorite_focus: HashMap<u64, u64>,
    profiles: Vec<(u64, SharedString)>,
    tabs: HashMap<u64, Tab>,
    selected: u64,
    recent: Vec<u64>,
    awaiting: HashSet<u64>,
    kept: crate::kept::Kept,
    kept_keys: HashMap<u64, String>,
    walked: Option<u64>,
    held: Option<recent_tabs::Held>,
    chosen: Vec<u64>,
    menu_open: bool,
    clock: BackgroundExecutor,
    slides: HashMap<Slot, (f32, Instant, Curve)>,
    folding: Option<bool>,
    tile_slides: HashMap<u64, ([f32; 3], Instant, Curve)>,
    list_slide: Option<(f32, Instant, Curve)>,
    list_scroll: ScrollHandle,
    button_frames: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    tip_pressed: Cell<Option<&'static str>>,
    list_glide: Cell<Option<ListGlide>>,
    menu_control: bool,
    alt_keys_menu: bool,
    keyed: Option<u64>,
    keyed_rows: Vec<u64>,
    sidebar_keys: FocusHandle,
    focus_keys: bool,
    keyed_menu: Option<bool>,
    page_ends: page_ends::PageEnds,
    opened: Option<Opened>,
    closing: Vec<Closing>,
    clearing: Vec<u64>,
    new_tab: bool,
    press_closed_bar: bool,
    bar_follows: bool,
    edit_url_waits: Option<String>,
    close_waits: Option<(u64, usize)>,
    drag: Option<Drag>,
    window_drag: Option<drag::WindowDrag>,
    dragged: bool,
    space_drag: Option<space_order::SpaceDrag>,
    space_sent: crate::sortable::Sent<u64>,
    swipe: Option<Swipe>,
    settle: Option<Settle>,
    live: HashMap<u64, live_folders::LiveFolder>,
    live_reask: HashSet<u64>,
    live_after_switch: bool,
    swiped: bool,
    wheel: Option<(f32, Instant)>,
    wheel_paged: Option<Instant>,
    a11y: bool,
    history: undo::History,
    undo_offered: bool,
    closed_preview: Option<crate::link_preview::Closed>,
    closed_pinned: Option<undo::Edit>,
    edit_titles: (Option<&'static str>, Option<&'static str>),
    sidebar_hovered: bool,
    page_fullscreen: bool,
    link: Option<link::Link>,
    text_system: Option<WindowTextSystem>,
    full_screen: bool,
    opening: Option<new_window::Opening>,
    on_top: bool,
    escapes: full_screen_escape::EscapeToLeave,
    maximized: bool,
    tiled: bool,
    translucent: bool,
    window_fills: bool,
    window_for_page: bool,
    page_held: Option<Size<Pixels>>,
    full_screen_timing: Option<FullScreenTiming>,
    sidebar_hidden: bool,
    window_buttons: bool,
    window_button_geometry: Option<WindowButtonGeometry>,
    sidebar_width: f32,
    desktop: desktop::Desktop,
    rail_width: Option<f32>,
    rail_moving: bool,
    resize: Option<(f32, f32)>,
    pane_resize: Option<(usize, f32)>,
    width_motion: Option<(f32, Instant)>,
    sidebar_motion: Option<(f32, Instant)>,
    logged_once_laid: Vec<String>,
    revealed: bool,
    revealed_by_option: bool,
    reveal_motion: Option<(f32, Instant)>,
    reveal_wait: Option<Task<()>>,
    reveal_window: f32,
    reveal_strip: Option<(f32, bool)>,
    reveal_left: Option<Instant>,
    reveal_heard: Option<(f32, bool)>,
    url_copied: Option<Task<()>>,
    history_asked: Option<(u64, bool, Point<Pixels>)>,
    drawn_copied: &'static str,
    swaps: Swaps,
    viewport: Size<Pixels>,
    scale: f32,
    page_laid: Option<(Bounds<Pixels>, f32)>,
    page_input_laid: Option<(Size<Pixels>, Vec<Bounds<Pixels>>)>,
    agent_page_sized: Option<Size<Pixels>>,
    task_tile: Rc<Cell<Option<(u64, Bounds<Pixels>)>>>,
    agent_pointer: Option<agent_pointer::AgentPointer>,
    page_moving_told: bool,
    adding_pane: Option<u64>,
    revealing: Option<u64>,
    focus_color: Option<u32>,
    page_color: Option<u32>,
    drop_targets_shown: bool,
    content_scale: split_targets::ContentScale,
    content_scale_told: f32,
    link_over: Option<split_targets::LinkOver>,
    pane_corner: (f32, f32, f32),
    archive: Vec<Archived>,
    archive_by_url: HashMap<SharedString, (u64, f64)>,
    page_favicons: HashMap<SharedString, Option<Arc<Image>>>,
    downloads: Vec<Download>,
    download_icons: HashMap<u64, Option<Arc<Image>>>,
    captures: Vec<Captured>,
    downloads_seen: HashSet<u64>,
    listed: HashSet<u64>,
    spaces_filled: HashSet<u64>,
    spaces_listed: HashSet<u64>,
    deleting_profile: Option<u64>,
    spaces_toasted: (Vec<u64>, Option<Instant>),
    downloads_read: bool,
    flight: Option<Flight>,
    picture: Option<picture::Picture>,
    stale_pictures: Vec<Arc<gpui::RenderImage>>,
    extensions: HashMap<u64, Vec<Extension>>,
    sidebar_backups: HashMap<u64, Vec<SidebarBackup>>,
    menus: MenuBar,
    menus_pending: Option<gpui::Task<()>>,
    window_title: SharedString,
    window_name: Option<SharedString>,
    root_name: SharedString,
    root_name_due: bool,
    extension_actions: Vec<ExtensionAction>,
    unpinned_actions: Vec<ExtensionAction>,
    side_panel: Option<SidePanel>,
    side_panel_width: f32,
    side_panel_laid: Option<Option<Bounds<Pixels>>>,
    side_panel_resize: Option<f32>,
    section: Section,
    library: Option<library::Library>,
    library_open: bool,
    library_resize: Option<(f32, Instant)>,
    library_keys: library::keys::LibraryKeys,
    library_motion: Option<(f32, f32, Instant)>,
    sidebar_fade: Option<(f32, Instant)>,
    card_strip: card_strip::CardStrip,
    circle_exit: Option<new_space::CircleExit>,
    questions: HashMap<u64, Question>,
    quiet_marks: permission::QuietMarks,
    question_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    question_focus: Option<Answer>,
    question_settling: RefCell<Option<(u64, crate::settling::Settling)>>,
    choosers: HashMap<u64, chooser::Asked>,
    pairs: HashMap<u64, pair::Pairing>,
    pair_wants_keyboard: bool,
    cast: Option<(u64, Cast)>,
    waiting_homes: Vec<u64>,
    archived_tasks: Vec<crate::agents::task::ArchivedTask>,
    agent_history: Vec<crate::agent_history::Past>,
    past_stand_ins: Vec<(String, SharedString)>,
    task_spaces: Vec<Space>,
    task_core: u64,
    own_plane_at: Cell<Option<Bounds<Pixels>>>,
    media_stack: media_player::MediaStack,
    update_banner: Option<update_banner::Waiting>,
    update_open: bool,
    update_restarting: bool,
    update_offer: bool,
    update_motion: Option<(f32, Instant)>,
    update_said: Option<&'static str>,
    update_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    update_offer_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    _update_watch: Subscription,
    _transparency_watch: Subscription,
    safe_start: Option<safe_start::Shape>,
    drm_notes: HashMap<u64, SharedString>,
    keys: HashMap<u64, Key>,
    page_languages: HashMap<u64, SharedString>,
    translations: HashMap<u64, Translation>,
    translate_card: Option<u64>,
    boost_card: Option<u64>,
    zapping: Option<u64>,
    block_pick: Option<block_pick::Pick>,
    block_card_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    arranging: Option<u64>,
    arrange_mode: arrange::Mode,
    mini_bar_shown: Option<crate::mini_bar::Shown>,
    foot_bar_shown: Option<arrange::FootShown>,
    boost_card_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    boost_list: Vec<crate::boosts::Boost>,
    board_list: Vec<crate::boards::Listed>,
    boards_asked: u64,
    board_named: Option<u64>,
    portrait_card: Option<(u64, crate::capture::portrait::Background)>,
    battery_saver: Option<i32>,
    battery_leaf_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    drm_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    crash_cards: HashMap<u64, trouble::CrashCard>,
    crash_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    crash_reload_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    hang_noted: Option<u64>,
    page_dialogs: HashMap<u64, PageDialog>,
    page_dialog_shown: Option<Option<(u64, u64, (Bounds<Pixels>, f32), bool)>>,
    page_dialog_up: Option<(u64, u64)>,
    page_dialog_waits: Option<(u64, u64)>,
    page_keyboard: Option<Option<gpui::WeakFocusHandle>>,
    switching: Option<(Switch, Instant)>,
    background_pressed: Option<Point<Pixels>>,
    palette: Palette,
    palettes: RefCell<Vec<(themes::PaletteKey, Palette)>>,
    system_tone: Tone,
    app_appearance: Appearance,
    little_windows: bool,
    new_note: bool,
    clean_links: bool,
    lone_header: bool,
    right: bool,
    forced_tone: Option<Tone>,
    blurred: bool,
    window_active: bool,
    window_watches: Vec<Subscription>,
    window_main: bool,
    window_light: Option<bool>,
    capture_look: Option<crate::menu::Look>,
    private: bool,
    blank: bool,
    little: Option<little::Little>,
    empty_field_hidden: bool,
}

impl Shell {
    pub fn browser(&self) -> Rc<dyn Browser> {
        self.browser.clone()
    }

    pub fn page_color(&self) -> Option<u32> {
        self.page_color
    }

    pub fn new(browser: Rc<dyn Browser>, cx: &mut Context<Self>) -> Self {
        cx.set_global(ShellHandle(cx.weak_entity()));
        let sidebar_width = browser
            .saved_sidebar_width()
            .map_or(SIDEBAR_WIDTH, |width| width.clamp(SIDEBAR_MIN, SIDEBAR_MAX));
        let translucent = browser.window_translucent();
        let maximized = browser.window_maximized();
        let browser_tiled = browser.window_tiled();
        let kept = crate::kept::Kept::read(&browser.kept());
        let mut kept_keys = HashMap::new();
        let recent: Vec<u64> = kept
            .recent
            .iter()
            .filter_map(|key| {
                let tab = browser.key_node(key)?;
                (kept_keys.insert(tab, key.clone()).is_none()).then_some(tab)
            })
            .collect();
        let on_top = kept.on_top && browser.can_stay_on_top();
        if on_top {
            let shell = cx.weak_entity();
            cx.defer(move |cx| {
                shell
                    .update(cx, |shell, cx| shell.browser.set_on_top(true, cx))
                    .ok();
            });
        }
        Self {
            awaiting: recent.iter().copied().collect(),
            recent,
            kept,
            kept_keys,
            browser,
            focus_handle: cx.focus_handle(),
            spaces: Vec::new(),
            space: 0,
            renaming: None,
            focus_renaming: false,
            favorites: Vec::new(),
            all_favorites: Vec::new(),
            favorite_splits: Vec::new(),
            favorite_focus: HashMap::new(),
            favorite_holders: HashMap::new(),
            profiles: Vec::new(),
            tabs: HashMap::new(),
            walked: None,
            held: None,
            selected: 0,
            chosen: Vec::new(),
            menu_open: false,
            clock: cx.background_executor().clone(),
            slides: HashMap::new(),
            folding: None,
            tile_slides: HashMap::new(),
            list_slide: None,
            list_scroll: ScrollHandle::new(),
            button_frames: Rc::default(),
            tip_pressed: Cell::default(),
            list_glide: Cell::new(None),
            menu_control: OFF_THE_MAC,
            alt_keys_menu: cfg!(windows),
            keyed: None,
            keyed_rows: Vec::new(),
            sidebar_keys: cx.focus_handle(),
            focus_keys: false,
            keyed_menu: None,
            page_ends: Default::default(),
            opened: None,
            closing: Vec::new(),
            clearing: Vec::new(),
            new_tab: false,
            press_closed_bar: false,
            bar_follows: false,
            edit_url_waits: None,
            close_waits: None,
            drag: None,
            window_drag: None,
            dragged: false,
            space_drag: None,
            space_sent: Default::default(),
            swipe: None,
            settle: None,
            live: HashMap::new(),
            live_reask: HashSet::new(),
            live_after_switch: false,
            swiped: false,
            wheel: None,
            wheel_paged: None,
            a11y: false,
            history: undo::History::default(),
            undo_offered: false,
            closed_preview: None,
            closed_pinned: None,
            edit_titles: (None, None),
            sidebar_hovered: false,
            page_fullscreen: false,
            link: None,
            text_system: None,
            full_screen: false,
            opening: None,
            on_top,
            escapes: Default::default(),
            maximized,
            tiled: browser_tiled,
            translucent,
            window_fills: false,
            window_for_page: false,
            page_held: None,
            full_screen_timing: None,
            sidebar_hidden: false,
            window_buttons: true,
            window_button_geometry: None,
            sidebar_width,
            desktop: desktop::Desktop::default(),
            rail_width: None,
            rail_moving: false,
            resize: None,
            pane_resize: None,
            width_motion: None,
            sidebar_motion: None,
            logged_once_laid: Vec::new(),
            revealed: false,
            revealed_by_option: false,
            reveal_motion: None,
            reveal_wait: None,
            reveal_window: 0.,
            reveal_strip: None,
            reveal_left: None,
            reveal_heard: None,
            url_copied: None,
            history_asked: None,
            drawn_copied: "shows link",
            swaps: Swaps::default(),
            viewport: Size::default(),
            scale: 1.,
            page_laid: None,
            page_input_laid: None,
            agent_page_sized: None,
            task_tile: Rc::default(),
            agent_pointer: None,
            page_moving_told: false,
            adding_pane: None,
            revealing: None,
            focus_color: None,
            page_color: None,
            drop_targets_shown: false,
            content_scale: Default::default(),
            content_scale_told: 1.,
            link_over: None,
            pane_corner: (0., 0., 0.),
            archive: Vec::new(),
            archive_by_url: HashMap::new(),
            page_favicons: HashMap::new(),
            downloads: Vec::new(),
            download_icons: HashMap::new(),
            captures: Vec::new(),
            downloads_seen: HashSet::new(),
            listed: HashSet::new(),
            spaces_filled: HashSet::new(),
            spaces_listed: HashSet::new(),
            deleting_profile: None,
            spaces_toasted: (Vec::new(), None),
            downloads_read: false,
            flight: None,
            picture: None,
            stale_pictures: Vec::new(),
            extensions: HashMap::new(),
            sidebar_backups: HashMap::new(),
            menus: MenuBar::default(),
            menus_pending: None,
            window_title: SharedString::default(),
            window_name: None,
            root_name: SharedString::default(),
            root_name_due: false,
            extension_actions: Vec::new(),
            unpinned_actions: Vec::new(),
            side_panel: None,
            side_panel_width: 0.,
            side_panel_laid: None,
            side_panel_resize: None,
            section: Section::Archive,
            library: None,
            library_open: false,
            library_resize: None,
            library_keys: Default::default(),
            library_motion: None,
            sidebar_fade: None,
            card_strip: Default::default(),
            circle_exit: None,
            questions: HashMap::new(),
            quiet_marks: Default::default(),
            question_drawn: Rc::default(),
            question_focus: None,
            choosers: HashMap::new(),
            pairs: HashMap::new(),
            pair_wants_keyboard: false,
            cast: None,
            question_settling: RefCell::default(),
            waiting_homes: Vec::new(),
            archived_tasks: Vec::new(),
            agent_history: Vec::new(),
            past_stand_ins: Vec::new(),
            task_spaces: Vec::new(),
            task_core: 0,
            own_plane_at: Cell::default(),
            media_stack: Default::default(),
            update_banner: update_banner::Waiting::of(crate::updates::stage(cx)),
            update_open: false,
            update_restarting: false,
            update_offer: crate::updates::automatic(cx) == Some(false),
            update_motion: None,
            update_said: None,
            update_drawn: Rc::default(),
            update_offer_drawn: Rc::default(),
            _update_watch: crate::updates::observe_view(cx, Self::update_changed),
            _transparency_watch: crate::transparency::observe_picked(cx, Self::transparency_picked),
            safe_start: None,
            drm_notes: HashMap::new(),
            keys: HashMap::new(),
            page_languages: HashMap::new(),
            translations: HashMap::new(),
            translate_card: None,
            portrait_card: None,
            boost_card: None,
            zapping: None,
            block_pick: None,
            block_card_drawn: Rc::default(),
            arranging: None,
            arrange_mode: arrange::Mode::default(),
            mini_bar_shown: None,
            foot_bar_shown: None,
            boost_card_drawn: Rc::default(),
            boost_list: Vec::new(),
            board_list: Vec::new(),
            boards_asked: 0,
            board_named: None,
            battery_saver: None,
            battery_leaf_drawn: Rc::default(),
            drm_drawn: Rc::default(),
            crash_cards: HashMap::new(),
            crash_drawn: Rc::default(),
            crash_reload_drawn: Rc::default(),
            hang_noted: None,
            page_dialogs: HashMap::new(),
            page_dialog_shown: Some(None),
            page_dialog_up: None,
            page_dialog_waits: None,
            page_keyboard: None,
            switching: None,
            background_pressed: None,
            palette: Palette::default(),
            palettes: RefCell::default(),
            system_tone: Tone::Dark,
            app_appearance: Appearance::Automatic,
            little_windows: true,
            new_note: cx.try_global::<NewNoteOn>().is_none_or(|on| on.0),
            clean_links: cx.try_global::<CleanLinksOn>().is_none_or(|on| on.0),
            lone_header: false,
            right: false,
            forced_tone: None,
            blurred: crate::palette::window_material(),
            window_active: true,
            window_main: true,
            window_watches: Vec::new(),
            window_light: None,
            capture_look: None,
            private: false,
            blank: false,
            little: None,
            empty_field_hidden: false,
        }
    }

    pub fn private_window(
        browser: Rc<dyn Browser>,
        space: u64,
        name: SharedString,
        profile: u64,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell = Self::new(browser, cx);
        shell.private = true;
        shell.space = space;
        shell.spaces = vec![Space {
            id: space,
            name,
            color: None,
            theme: None,
            icon: SharedString::default(),
            agent: SharedString::default(),
            profile,
            pinned: Vec::new(),
            today: Vec::new(),
            splits: Vec::new(),
            folders: Folders::default(),
            shown: 0,
            peeked: Vec::new(),
            live_rooms: Default::default(),
        }];
        shell
    }

    pub fn hear_extensions_from(&mut self, from: &Entity<Shell>, cx: &App) {
        self.extensions = from.read(cx).extensions.clone();
    }

    pub fn private(&self) -> bool {
        self.private
    }

    pub fn blank_window(
        browser: Rc<dyn Browser>,
        space: u64,
        profile: u64,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell = Self::new(browser, cx);
        shell.blank = true;
        shell.space = space;
        shell.spaces = vec![Space {
            id: space,
            name: BLANK_WINDOW.into(),
            color: None,
            theme: None,
            icon: BLANK_ICON.into(),
            agent: SharedString::default(),
            profile,
            pinned: Vec::new(),
            today: Vec::new(),
            splits: Vec::new(),
            folders: Folders::default(),
            shown: 0,
            peeked: Vec::new(),
            live_rooms: Default::default(),
        }];
        shell
    }

    pub fn one_space(&self) -> bool {
        self.private || self.blank
    }

    pub fn seeded_from(
        from: &Entity<Shell>,
        browser: Rc<dyn Browser>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell = Self::new(browser, cx);
        let from = from.read(cx);
        shell.spaces = from.spaces.clone();
        shell.tabs = from.tabs.clone();
        shell.favorites = from.favorites.clone();
        shell.all_favorites = from.all_favorites.clone();
        shell.favorite_holders = from.favorite_holders.clone();
        shell.profiles = from.profiles.clone();
        shell.archive = from.archive.clone();
        shell.archive_by_url = from.archive_by_url.clone();
        shell.page_favicons = from.page_favicons.clone();
        shell.downloads = (from.downloads.iter())
            .filter(|download| from.private == shell.private && shell.lists_download(download))
            .cloned()
            .collect();
        shell.download_icons = from.download_icons.clone();
        shell.captures = from.captures.clone();
        shell.downloads_seen = from.downloads_seen.clone();
        shell.downloads_read = from.downloads_read;
        shell.extensions = from.extensions.clone();
        shell.questions = from.questions.clone();
        shell.quiet_marks = from.quiet_marks.clone();
        shell.drm_notes = from.drm_notes.clone();
        shell.keys = from.keys.clone();
        shell.page_languages = from.page_languages.clone();
        shell.translations = from.translations.clone();
        shell.crash_cards = from
            .crash_cards
            .keys()
            .map(|&tab| (tab, Default::default()))
            .collect();
        shell.page_dialogs = from.page_dialogs.clone();
        shell
    }

    pub fn seeded_behind(
        from: &Entity<Shell>,
        browser: Rc<dyn Browser>,
        cx: &mut Context<Self>,
    ) -> Self {
        let key = commands::key_shell(cx);
        let shell = Self::seeded_from(from, browser, cx);
        if let Some(key) = key {
            cx.set_global(ShellHandle(key));
        }
        shell
    }

    pub fn pinned(&self) -> &[u64] {
        self.shown_space().map_or(&[], |space| &space.pinned)
    }

    pub fn space_name(&self) -> SharedString {
        self.shown_space()
            .map(|space| space.name.clone())
            .unwrap_or_default()
    }

    pub fn today(&self) -> &[u64] {
        self.shown_space().map_or(&[], |space| &space.today)
    }

    pub fn splits(&self) -> Vec<Split> {
        self.shown_space()
            .map_or_else(Vec::new, |space| space.splits.clone())
    }

    pub fn favorites(&self) -> &[u64] {
        &self.favorites
    }

    fn rows(&self) -> (Vec<u64>, Vec<u64>) {
        self.shown_space()
            .map_or_else(Default::default, Space::rows)
    }

    fn layout(&self) -> HashMap<Slot, f32> {
        let head = self.list_head();
        self.shown_space()
            .map_or_else(|| slots(head, &[], &[], &[]), |space| space.slots(head))
    }

    pub(super) fn favorite_split(&self, tab: u64) -> Option<&Split> {
        (self.favorite_splits.iter()).find(|split| split.tabs.contains(&tab))
    }

    fn panes(&self, tab: u64) -> PaneList<u64> {
        if let Some(split) = self.favorite_split(tab) {
            return PaneList::of(&split.tabs);
        }
        self.shown_space()
            .map_or_else(|| PaneList::one(tab), |space| space.panes(tab))
    }

    fn stacked(&self, tab: u64) -> bool {
        if let Some(split) = self.favorite_split(tab) {
            return split.stacked;
        }
        self.shown_space().is_some_and(|space| space.stacked(tab))
    }

    fn split(&self, tab: u64) -> Option<&Split> {
        let space = self.shown_space()?;
        space.splits.iter().find(|split| split.tabs.contains(&tab))
    }

    fn expanded(&self, tab: u64) -> u64 {
        if let Some(split) = self.favorite_split(tab) {
            return split.expanded;
        }
        self.shown_space().map_or(0, |space| space.expanded(tab))
    }

    pub(super) fn favorite_focused(&self, tab: u64) -> u64 {
        let Some(split) = self.favorite_split(tab) else {
            return tab;
        };
        let lead = split.tabs[0];
        let focused = self.favorite_focus.get(&lead).copied().unwrap_or(lead);
        match split.tabs.contains(&focused) {
            true => focused,
            false => lead,
        }
    }

    fn shares(&self, tab: u64) -> PaneList<f64> {
        let expanded = self.expanded(tab);
        let panes = self.panes(tab);
        match panes.iter().position(|&pane| pane == expanded) {
            Some(focused) => {
                let (frame, _) = self.page_frame(self.viewport);
                let length = match self.stacked(tab) {
                    true => frame.size.height,
                    false => frame.size.width,
                };
                panes::expanded_shares(panes.len(), focused, f32::from(length))
            }
            None => match self.favorite_split(tab) {
                Some(split) => PaneList::of(&split.shares),
                None => self
                    .shown_space()
                    .map_or_else(PaneList::default, |space| space.shares(tab)),
            },
        }
    }

    pub(super) fn row_of(&self, tab: u64) -> u64 {
        self.panes(tab)[0]
    }

    fn is_folder(&self, row: u64) -> bool {
        self.shown_space().is_some_and(|space| space.is_folder(row))
    }

    fn depth(&self, row: u64) -> usize {
        self.shown_space().map_or(0, |space| space.depth(row))
    }

    fn listed_depth(&self, row: u64) -> usize {
        self.shown_space()
            .map_or(0, |space| space.listed_depth(row))
    }

    pub fn folders(&self) -> Folders {
        self.shown_space()
            .map(|space| space.folders.clone())
            .unwrap_or_default()
    }

    fn row_tab(&self, row: u64) -> u64 {
        if self.favorite_split(row).is_some() {
            return self.favorite_focused(row);
        }
        let panes = self.panes(row);
        self.recent
            .iter()
            .copied()
            .find(|tab| panes.contains(tab))
            .unwrap_or(row)
    }

    pub fn space(&self) -> u64 {
        self.space
    }

    pub fn page_frame(&self, viewport: Size<Pixels>) -> (Bounds<Pixels>, f32) {
        let (frame, _) = self.card_frames(viewport);
        let radius = match self.page_fullscreen {
            true => 0.,
            false => self.card_radius(),
        };
        match self.adding_pane {
            Some(with) => {
                let count = self.panes(with).len();
                let last =
                    pane_frames(frame, count + 1, self.desktop.stacked_preview, &[])[count - 1];
                (
                    Bounds::from_corners(frame.origin, last.bottom_right()),
                    radius,
                )
            }
            None => (frame, radius),
        }
    }

    pub fn card_radius(&self) -> f32 {
        if self.rail_width.is_some() {
            return self.window_corner();
        }
        let rim = self.rim_shown();
        CARD_RADIUS * rim + self.window_corner() * (1. - rim)
    }

    pub fn page_flush_left(&self) -> bool {
        self.rail_width.is_some() && !self.page_fullscreen
    }

    fn flush_with_rail(&self, bounds: Bounds<Pixels>) -> bool {
        self.page_flush_left() && f32::from(bounds.left()) <= self.card_left() + 0.5
    }

    pub fn card_rim(&self) -> f32 {
        match self.page_fullscreen || self.rail_width.is_some() {
            true => 0.,
            false => CARD_INSET * self.rim_shown(),
        }
    }

    pub(super) fn rim_shown(&self) -> f32 {
        if self.little.is_some() {
            return 1.;
        }
        let width = self.width();
        let sidebar = match width > 0. {
            true => (self.card_edge() / width).clamp(0., 1.),
            false => 0.,
        };
        sidebar.max(self.library_edge().clamp(0., 1.))
    }

    pub fn window_page_frame(&mut self, viewport: Size<Pixels>) -> Option<(Bounds<Pixels>, f32)> {
        if self.page_held == Some(viewport) {
            return None;
        }
        self.page_held = None;
        let (frame, radius) = self.page_frame(viewport);
        Some((frame, radius))
    }

    fn lay_out_page(&mut self, cx: &mut Context<Self>) {
        let watch = self.agent_page_size();
        if self.agent_page_sized != Some(watch) {
            self.agent_page_sized = Some(watch);
            self.browser.set_agent_page_size(watch, cx);
        }
        let Some(frame) = self.window_page_frame(self.viewport) else {
            return;
        };
        if self.page_laid != Some(frame) {
            self.page_laid = Some(frame);
            self.browser.lay_out_page(frame.0, frame.1, cx);
            if let Some(page) = self.preview_page() {
                self.browser.preview_page_moved(page, cx);
            }
            self.show_link(cx);
        }
        self.lay_out_side_panel(cx);
        self.lay_out_page_input(cx);
    }

    fn lay_out_page_input(&mut self, cx: &mut Context<Self>) {
        let mut pages: Vec<_> = (self.shown_pages().into_iter())
            .map(|(_, frame)| frame)
            .collect();
        pages.extend(self.side_panel_page(self.viewport));
        if self.page_input_laid.as_ref() != Some(&(self.viewport, pages.clone())) {
            self.browser.lay_out_page_input(&pages, self.viewport, cx);
            self.page_input_laid = Some((self.viewport, pages));
        }
    }

    pub fn selected(&self) -> u64 {
        self.selected
    }

    pub fn at_page_corner(
        &self,
        right: f32,
        top: f32,
        width: f32,
    ) -> (Point<Pixels>, Size<Pixels>) {
        let (_, page_right, page_top) = self.focused_pane_corner();
        let left = f32::from(self.viewport.width) - page_right - right - width;
        (point(px(left), px(page_top + top)), self.viewport)
    }

    pub(super) fn focused_pane_corner(&self) -> (f32, f32, f32) {
        let (frame, _) = self.page_frame(self.viewport);
        let panes = self.panes(self.selected);
        let focused = panes
            .iter()
            .position(|&pane| pane == self.selected)
            .unwrap_or(0);
        let pane = self.current_frames(frame)[focused];
        (
            f32::from(pane.left()),
            f32::from(frame.right() - pane.right()),
            f32::from(pane.top() - frame.top()),
        )
    }

    pub fn shows(&self, tab: u64) -> bool {
        self.selected != 0 && self.panes(self.selected).contains(&tab)
    }

    pub fn previews_links_of(&self, tab: u64) -> bool {
        self.favorites.contains(&tab) || self.pinned().contains(&tab)
    }

    pub fn peeks_links_of(&self, tab: u64) -> bool {
        self.browser.link_previews() && self.shows(tab)
    }

    pub fn preview_link(
        &mut self,
        tab: u64,
        url: SharedString,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((page, radius)) = self.preview_page().filter(|_| self.peeks_links_of(tab)) else {
            return false;
        };
        log!("browser: link preview asked from {tab}");
        self.browser
            .open_preview(tab, url, page.origin + at, (page, radius), cx);
        true
    }

    pub fn page_laid(&self) -> Option<(Bounds<Pixels>, f32)> {
        self.page_laid
    }

    pub fn preview_page(&self) -> Option<(Bounds<Pixels>, f32)> {
        let window = Bounds::new(point(px(0.), px(0.)), self.viewport);
        self.page_laid.map(|(page, radius)| {
            let shown = page.intersect(&window);
            match shown.size.width > px(0.) && shown.size.height > px(0.) {
                true => (shown, radius),
                false => (page, radius),
            }
        })
    }

    pub fn card_left(&self) -> f32 {
        match (self.page_fullscreen, self.rail_width) {
            (true, _) => 0.,
            (false, Some(width)) => width,
            (false, None) => self.card_edge(),
        }
    }

    pub fn set_rail_width(&mut self, width: f32, moving: bool, cx: &mut Context<Self>) {
        if self.rail_width == Some(width) && self.rail_moving == moving {
            return;
        }
        self.rail_width = Some(width);
        let was_moving = std::mem::replace(&mut self.rail_moving, moving);
        if moving || was_moving {
            self.lay_out_moving_page(cx);
        }
        if !moving
            || self.selected == 0
            || self.adding_pane.is_some()
            || self.split(self.selected).is_some()
            || self.side_panel.is_some()
            || self.crash_cards.contains_key(&self.selected)
        {
            cx.notify();
        }
    }

    pub fn rail_width(&self) -> Option<f32> {
        self.rail_width
    }

    pub fn page_fullscreen(&self) -> bool {
        self.page_fullscreen
    }

    pub fn window_controls_wanted(&self) -> bool {
        !self.full_screen
    }

    pub fn press_window_button(&self, button: WindowButton, cx: &mut App) {
        self.browser.press_window_button(button, cx);
    }

    pub fn saved_rail_width(&self) -> Option<f32> {
        self.browser.saved_sidebar_width()
    }

    pub fn save_rail_width(&self, width: f32, cx: &mut App) {
        self.browser.set_sidebar_width(width, cx);
    }

    fn card_edge(&self) -> f32 {
        let to = match (self.sidebar_hidden, self.little.is_some()) {
            (false, _) => self.width(),
            (true, true) => CARD_INSET,
            (true, false) => 0.,
        };
        let Some((from, start)) = self.sidebar_motion else {
            return to;
        };
        match self.sidebar_progress(start) {
            Some(progress) => from + (to - from) * progress,
            None => to,
        }
    }

    pub(super) fn card_corner(&self) -> f32 {
        let card = page_frame(self.viewport, self.card_left(), self.card_rim(), 0.);
        f32::from(sidebar::mirrored(self.right, self.viewport.width, card).left())
    }

    pub fn set_spaces(&mut self, spaces: Vec<SpaceEntry>, cx: &mut Context<Self>) {
        if self.blank {
            return;
        }
        if self.one_space() {
            return;
        }
        if self.little.is_some() {
            return self.set_little_spaces(spaces, cx);
        }
        let spaces = self.take_task_spaces(spaces);
        if crate::logging() {
            let ids: Vec<String> = spaces.iter().map(|(id, ..)| id.to_string()).collect();
            log!("browser: spaces {}", ids.join(" "));
        }
        let width = self.library_width();
        let filled = !self.spaces.is_empty();
        let places = self.space_places();
        let order: Vec<u64> = self.spaces.iter().map(|space| space.id).collect();
        let listed = &mut self.spaces_listed;
        let made: Vec<u64> = spaces
            .iter()
            .map(|&(id, ..)| id)
            .filter(|&id| listed.insert(id))
            .collect();
        if filled {
            self.spaces_filled.extend(made.iter().copied());
        }
        let mut old = std::mem::take(&mut self.spaces);
        let mut reprofiled = Vec::new();
        self.spaces = spaces
            .into_iter()
            .map(|(id, name, color, profile, icon, agent, theme)| {
                let Some(space) = old.iter_mut().find(|space| space.id == id) else {
                    log!("browser: added space {id} {name}");
                    if !agent.is_empty() {
                        log!("browser: agent space {id} {agent}");
                    }
                    if let Some(color) = color {
                        log!("browser: colored space {id} {color:06x}");
                    }
                    if !icon.is_empty() {
                        log!("browser: iconed space {id} {icon}");
                    }
                    if !theme.is_empty() {
                        log!("browser: themed space {id} {theme}");
                    }
                    log!("browser: profiled space {id} {profile}");
                    return Space {
                        id,
                        name,
                        color,
                        theme: Theme::parse(&theme),
                        icon,
                        profile,
                        agent,
                        pinned: Vec::new(),
                        today: Vec::new(),
                        splits: Vec::new(),
                        folders: Folders::default(),
                        shown: 0,
                        peeked: Vec::new(),
                        live_rooms: Default::default(),
                    };
                };
                if space.name != name {
                    log!("browser: renamed space {id} {name}");
                }
                if space.color != color {
                    let color = color.map_or("none".to_string(), |color| format!("{color:06x}"));
                    log!("browser: colored space {id} {color}");
                }
                if space.icon != icon {
                    let shown = if icon.is_empty() {
                        "none"
                    } else {
                        icon.as_ref()
                    };
                    log!("browser: iconed space {id} {shown}");
                }
                if space.profile != profile {
                    log!("browser: profiled space {id} {profile}");
                    reprofiled.push(id);
                }
                let theme = Theme::parse(&theme);
                if space.theme != theme {
                    let text = theme.map_or("none".to_string(), |theme| theme.to_text());
                    log!("browser: themed space {id} {text}");
                }
                Space {
                    id,
                    name,
                    color,
                    theme,
                    icon,
                    profile,
                    agent,
                    pinned: std::mem::take(&mut space.pinned),
                    today: std::mem::take(&mut space.today),
                    splits: std::mem::take(&mut space.splits),
                    folders: std::mem::take(&mut space.folders),
                    shown: space.shown,
                    peeked: std::mem::take(&mut space.peeked),
                    live_rooms: std::mem::take(&mut space.live_rooms),
                }
            })
            .collect();
        let now: Vec<u64> = self.spaces.iter().map(|space| space.id).collect();
        let kept = |of: &[u64], with: &[u64]| -> Vec<u64> {
            of.iter().copied().filter(|id| with.contains(id)).collect()
        };
        self.glide_spaces(places, kept(&order, &now) != kept(&now, &order), cx);
        self.live_profiles_changed(&reprofiled, cx);
        if let Some(Naming::Space(space)) = self.renaming.as_ref().map(|renaming| renaming.naming)
            && !self.spaces.iter().any(|each| each.id == space)
        {
            self.renaming = None;
        }
        if self.library.is_some() && self.library_width() != width {
            self.library_resize = Some((width, crate::motion::start_at(self.clock.now(), cx)));
        }
        if self.show_favorites() {
            self.log_favorites();
        }
        if filled {
            self.toast_spaces(made, cx);
        }
        self.finish_profile_deletion(cx);
        self.update_menus(cx);
        self.update_title(cx);
        cx.notify();
    }

    pub fn set_profiles(&mut self, profiles: Vec<(u64, SharedString)>, cx: &mut Context<Self>) {
        for (id, name) in &profiles {
            match self.profiles.iter().find(|(each, _)| each == id) {
                None => log!("browser: added profile {id} {name}"),
                Some((_, was)) if was != name => log!("browser: renamed profile {id} {name}"),
                Some(_) => {}
            }
        }
        for (id, name) in &self.profiles {
            if !profiles.iter().any(|(each, _)| each == id) {
                log!("browser: removed profile {id} {name}");
            }
        }
        self.profiles = profiles;
        self.update_menus(cx);
        cx.notify();
    }

    pub fn set_space(&mut self, space: u64, cx: &mut Context<Self>) {
        if self.close_waits.is_some_and(|(waits, _)| waits != space) {
            self.close_waits = None;
        }
        if self.task_space_shown(space, cx) {
            if self.task_core == 0 {
                self.detach_private_controls(cx);
            }
            return;
        }
        if self.space != space {
            self.suspend_ask_preview(cx);
            self.detach_private_controls(cx);
        }
        match self.switching {
            Some((Switch::Space(asked), start)) if asked == space => {
                self.switching = None;
                log!(
                    "browser: space {space} in {:.1} ms",
                    start.elapsed().as_secs_f64() * 1000.
                );
            }
            _ => log!("browser: space {space}"),
        }
        self.end_hovers(cx);
        let before = std::mem::replace(&mut self.space, space);
        self.bar_follows |= before != space;
        self.live_after_switch |= before != space;
        if before != space {
            self.unchoose(cx);
        }
        if before != space && self.full_screen && !self.page_fullscreen {
            self.browser.full_screen_note(true, cx);
        }
        if self.swipe.as_ref().is_some_and(|swipe| swipe.from != space) {
            self.swipe = None;
            self.swiped = true;
        }
        let in_place = self.pulled_space_shown(space) || self.library_moving();
        let index = |id| self.spaces.iter().position(|other| other.id == id);
        let width = self.width();
        let settling = (self.settle.as_ref()).is_some_and(|settle| settle.space == space);
        if !in_place
            && !settling
            && let (Some(from), Some(to)) = (index(before), index(space))
            && from != to
        {
            self.settle = Some(Settle {
                space,
                beside: Some(before),
                from: if to > from { width } else { -width },
                velocity: 0.,
                start: crate::motion::start_at(cx.background_executor().now(), cx),
                clock: cx.background_executor().clone(),
                next_door: from.abs_diff(to) == 1,
            });
        }
        self.slides.clear();
        self.opened = None;
        self.closing.clear();
        self.clearing.clear();
        match self.drag.as_mut().filter(|drag| {
            let paged = drag.edge.is_some() || drag.paged == Some(space);
            paged && !drag.dropped
        }) {
            Some(drag) => {
                drag.to = Place::List(false, usize::MAX);
                drag.line = None;
                drag.resting = None;
                drag.onto = None;
            }
            None => {
                if let Some(drag) = self.drag.take().filter(|drag| !drag.dropped) {
                    self.dragged |= drag.moving;
                }
            }
        }
        if self.show_favorites() {
            self.log_favorites();
        }
        self.log_tabs();
        self.update_menus(cx);
        self.update_title(cx);
        self.history_space_shown(cx);
        cx.notify();
    }

    pub fn set_tabs(
        &mut self,
        space: u64,
        pinned: Vec<u64>,
        today: Vec<u64>,
        splits: Vec<Split>,
        folders: Folders,
        cx: &mut Context<Self>,
    ) {
        let head = self.list_head();
        let Some(entry) = self.spaces.iter_mut().find(|entry| entry.id == space) else {
            return self.set_task_tabs(space, pinned, today, splits, cx);
        };
        let had_tabs = !entry.pinned.is_empty() || !entry.today.is_empty();
        let before = (space == self.space && had_tabs).then(|| entry.slots(head));
        let listed = &mut self.listed;
        let opened: Vec<u64> = pinned
            .iter()
            .chain(&today)
            .copied()
            .filter(|tab| !folders.folders.contains_key(tab))
            .filter(|&tab| listed.insert(tab))
            .collect();
        entry.pinned = pinned;
        entry.today = today;
        for split in &splits {
            let was = entry
                .splits
                .iter()
                .find(|was| was.tabs.first() == split.tabs.first());
            if was.map_or(!split.name.is_empty(), |was| was.name != split.name) {
                log!("browser: renamed split {} {}", split.tabs[0], split.name);
            }
        }
        entry.splits = splits;
        for (folder, (name, _)) in &folders.folders {
            if entry
                .folders
                .folders
                .get(folder)
                .is_some_and(|(was, _)| was != name)
            {
                log!("browser: renamed folder {folder} {name}");
            }
        }
        for (folder, icon) in &folders.icons {
            if entry.folders.icons.get(folder) != Some(icon) {
                log!("browser: iconed folder {folder} {icon}");
            }
        }
        for folder in entry.folders.icons.keys() {
            if folders.folders.contains_key(folder) && !folders.icons.contains_key(folder) {
                log!("browser: iconed folder {folder} none");
            }
        }
        let dotted = |space: &Space| space.dotted().map(|(folder, _)| folder).collect();
        let eliding: Vec<u64> = dotted(entry);
        let before_folders = std::mem::replace(&mut entry.folders, folders);
        let toggled: Vec<u64> = (entry.folders.folders.iter())
            .filter(|(id, (_, open))| {
                (before_folders.folders.get(id)).is_some_and(|(_, was)| was != open)
            })
            .map(|(&id, _)| id)
            .collect();
        for folder in toggled {
            entry.drop_peeks(folder);
        }
        if !entry.folders.live.is_empty() || !entry.live_rooms.is_empty() {
            entry.live_rooms =
                live_folders::rooms(entry, &self.live, |tab| self.browser.pinned_url(tab));
        }
        if space == self.space {
            let eliding = (eliding, dotted(entry));
            let now = self.clock.now();
            (self.swaps).folders_changed(&before_folders, &entry.folders, eliding, now);
        }
        let cleared = space == self.space && {
            let clearing = self.clearing.len();
            self.clearing.retain(|tab| entry.today.contains(tab));
            self.clearing.len() < clearing
        };
        if space == self.space {
            self.log_tabs();
        }
        if cleared {
            self.slides.clear();
        } else if let Some(mut before) = before {
            let here = |drag: &&Drag| drag.moving && drag.space == space;
            if let Some(drag) = self.drag.as_ref().filter(here) {
                before.entry(Slot::Tab(drag.tab)).or_insert(drag.top);
            }
            let curve = self
                .folding
                .take()
                .map_or(Curve::Slide, |open| Curve::Fold { open });
            self.move_rows(before, curve, cx);
        }
        if space == self.space {
            let tiles = self.drawn();
            if self.end_drag(false) {
                self.move_tiles(tiles, Curve::Slide, cx);
            } else if let Some(position) = self.drag_position() {
                self.drag_to(position, cx);
            }
        }
        self.forget_closed(cx);
        self.refresh_walk(cx);
        if space == self.space
            && let Some(tab) = self.revealing.take()
        {
            self.scroll_to_row(tab);
        }
        if space == self.space && had_tabs {
            self.toast_opened(&opened, cx);
        }
        if space == self.space {
            self.keep_chosen(cx);
        }
        let filled = !self.spaces_filled.insert(space);
        self.live_folders_changed(space, &before_folders, filled, cx);
        self.forget_live();
        self.update_menus(cx);
        cx.notify();
    }

    pub fn set_split_favorites(
        &mut self,
        favorites: Vec<(u64, u64)>,
        splits: Vec<Split>,
        focus: HashMap<u64, u64>,
        cx: &mut Context<Self>,
    ) {
        if self.private || self.little.is_some() {
            return;
        }
        self.favorite_splits = splits;
        self.favorite_focus = focus;
        self.set_favorites(favorites, cx);
    }

    pub fn set_favorites(&mut self, favorites: Vec<(u64, u64)>, cx: &mut Context<Self>) {
        if self.one_space() || self.little.is_some() {
            return;
        }
        self.favorite_splits.retain(|split| {
            split
                .tabs
                .iter()
                .all(|tab| favorites.iter().any(|f| f.0 == *tab))
        });
        let tiles = self.drawn();
        self.all_favorites = favorites.iter().map(|&(tab, _)| tab).collect();
        self.favorite_holders = favorites.into_iter().collect();
        for tab in self.all_favorites.clone() {
            self.sync_site(tab);
        }
        self.show_favorites();
        self.log_favorites();
        self.end_drag(true);
        let (pinned, today) = self.rows();
        if pinned.is_empty() && today.is_empty() {
            self.tile_slides.clear();
            self.list_slide = None;
        } else {
            self.move_tiles(tiles, Curve::Slide, cx);
        }
        self.forget_closed(cx);
        self.refresh_walk(cx);
        cx.notify();
    }

    fn show_favorites(&mut self) -> bool {
        let shown = match self.shown_space() {
            Some(space) => self.favorites_of(space),
            None => self.all_favorites.clone(),
        };
        let changed = shown != self.favorites;
        self.favorites = shown;
        changed
    }

    fn log_favorites(&self) {
        if !crate::logging() {
            return;
        }
        let ids: Vec<String> = self.favorites.iter().map(u64::to_string).collect();
        log!("browser: favorites {}", ids.join(" "));
        let splits: Vec<String> = (self.favorites.iter())
            .filter_map(|&tab| self.favorite_split(tab))
            .map(|split| {
                let tabs: Vec<String> = split.tabs.iter().map(u64::to_string).collect();
                tabs.join("+")
            })
            .collect();
        log!("browser: favorite splits {}", splits.join(" "));
    }

    fn tab_open(&self, tab: u64) -> bool {
        open_in(&self.spaces, &self.task_spaces, &self.all_favorites, tab)
    }

    pub fn forget_closed_tab(&mut self, tab: u64) {
        if !self.tab_open(tab) {
            self.desktop.ask.forget(tab);
            self.tabs.remove(&tab);
            self.media_stack.forget(tab);
            self.recent.retain(|id| *id != tab);
        }
    }

    fn forget_closed(&mut self, cx: &mut App) {
        let (spaces, favorites) = (&self.spaces, &self.all_favorites);
        let task_spaces = &self.task_spaces;
        let listed = |tab: &u64| open_in(spaces, task_spaces, favorites, *tab);
        let mut moving = Vec::new();
        self.tabs.retain(|tab, _| {
            if listed(tab) {
                return true;
            }
            if self.browser.tab_exists(*tab) {
                moving.push(*tab);
                return true;
            }
            self.desktop.ask.forget(*tab);
            false
        });
        let open = |tab: &u64| listed(tab) || moving.contains(tab);
        self.media_stack.retain(open);
        self.crash_cards.retain(|tab, _| open(tab));
        self.forget_switches(open, cx);
        self.recent
            .retain(|tab| open(tab) || self.awaiting.contains(tab));
        self.awaiting.retain(|tab| !open(tab));
        if let Some(tab) = self
            .renaming
            .as_ref()
            .and_then(|renaming| renaming.naming.tab())
            && !open(&tab)
        {
            self.renaming = None;
        }
    }

    fn log_tabs(&mut self) {
        if !crate::logging() {
            return;
        }
        let ids = |tabs: &[u64]| {
            tabs.iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        log!("browser: pinned {}", ids(self.pinned()));
        log!("browser: today {}", ids(self.today()));
        let splits = self.shown_space().map_or_else(Vec::new, |space| {
            let join = |split: &Split| if split.stacked { "/" } else { "+" };
            space
                .splits
                .iter()
                .map(|split| ids(&split.tabs).replace(' ', join(split)))
                .collect()
        });
        log!("browser: splits {}", splits.join(" "));
    }

    fn sidebar_targets(&self) -> impl Iterator<Item = u64> + '_ {
        let pages = self.shown_space().into_iter().flat_map(|space| {
            let pinned = space
                .pinned_rows(space.folders.pinned_shut)
                .filter(move |&row| !space.is_folder(row) && !space.shut(row));
            let today = space.today.iter().copied().filter(move |&row| {
                !space.later(row)
                    && !space.is_folder(row)
                    && space.holders(row).all(|folder| space.is_open(folder))
            });
            pinned.chain(today)
        });
        self.favorites.iter().copied().chain(pages)
    }

    fn sidebar_rows(&self) -> Vec<u64> {
        self.sidebar_targets().collect()
    }

    pub fn set_selected(&mut self, tab: u64, cx: &mut Context<Self>) {
        let focus_after = self.desktop.focus_after.take();
        let close_waits = self.close_waits.take();
        self.leave_private_tab(tab, cx);
        if self.task_tab_shown(tab, cx) {
            return;
        }
        if let Some(lead) = self.favorite_split(tab).map(|split| split.tabs[0]) {
            self.favorite_focus.insert(lead, tab);
        }
        match self.switching {
            Some((Switch::Tab(asked), start)) => {
                self.switching = None;
                if asked == tab {
                    log!(
                        "browser: selected {tab} in {:.1} ms",
                        start.elapsed().as_secs_f64() * 1000.
                    );
                } else {
                    log!("browser: selected {tab}");
                }
            }
            _ => log!("browser: selected {tab}"),
        }
        let before = self.selected;
        if before != 0 && before != tab {
            crate::capture::stale(before, cx);
        }
        self.selected = tab;
        if before != tab && self.desktop.ask.showing() {
            self.follow_ask_tab(cx);
        }
        self.show_in_space(tab, cx);
        self.scroll_to_row(tab);
        if self.walked.is_none() {
            self.shown(tab, cx);
        }
        self.selected_for_picture(tab, cx);
        self.cast_for_shown(cx);
        if crate::logging() {
            let panes = self
                .panes(tab)
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            log!("browser: panes {panes}");
        }
        if tab == 0 && cfg!(any(target_os = "linux", target_os = "windows")) {
            self.hold_keyboard_for_page(cx);
        }
        let follows = std::mem::take(&mut self.bar_follows) && self.browser.command_bar_open(cx);
        let new_tab = if self.desktop.active && self.new_tab && before == tab {
            true
        } else if follows {
            self.browser
                .command_bar_follows(self.bar_tabs(cx), self.open_tabs(cx), cx)
        } else {
            tab != before
                && self.browser.command_bar_open(cx)
                && self.browser.command_bar_tab_shown(tab, cx)
        };
        self.set_new_tab(new_tab, cx);
        self.adding_pane = None;
        self.link_tab_changed(cx);
        self.note_hang(cx);
        if let Some(from) = self.edit_url_waits.take() {
            self.edit_url(&from, cx);
        }
        if let Some((space, presses)) = close_waits
            && tab != 0
            && self.spot_of(tab).is_some_and(|spot| spot.space == space)
        {
            self.close_shown(cx);
            self.close_waits = (presses > 1).then_some((space, presses - 1));
        }
        if focus_after == Some(tab) && before != tab {
            let shell = cx.weak_entity();
            cx.defer(move |cx| {
                let Some(shell) = shell.upgrade() else {
                    return;
                };
                let s = shell.read(cx);
                if s.selected != tab
                    || s.new_tab
                    || s.desktop.ask.showing()
                    || s.side_panel.is_some()
                    || s.panes(tab).len() != 1
                    || s.page_dialog_waits.is_some()
                    || s.adding_pane.is_some()
                {
                    return;
                }
                let browser = s.browser.clone();
                browser.focus_selected_page(tab, cx);
            });
        }
        self.update_title(cx);
        self.update_menus(cx);
        cx.notify();
    }

    pub fn became_key(&mut self, cx: &mut Context<Self>) {
        if commands::key_moved_on(&cx.weak_entity()) {
            return;
        }
        cx.set_global(ShellHandle(cx.weak_entity()));
        commands::heard_key(&cx.weak_entity());
        self.page_dialog_shown = None;
        self.note_hang(cx);
        cx.notify();
        self.refresh_menus(cx);
        self.refresh_picture(cx);
    }

    pub fn command_bar_dismissed(&mut self, cx: &mut Context<Self>) {
        self.field_let_go(cx);
        self.set_new_tab(false, cx);
        if self.adding_pane.take().is_some() {
            self.lay_out_page(cx);
            cx.notify();
        }
    }

    pub(super) fn pressed_bar_target(&mut self, cx: &mut Context<Self>) {
        self.press_closed_bar = self.browser.command_bar_open(cx);
    }

    pub(super) fn clicked_bar_target(
        &mut self,
        command: Command,
        from: &str,
        cx: &mut Context<Self>,
    ) {
        if !std::mem::take(&mut self.press_closed_bar) {
            self.run(command, from, cx);
        }
    }

    pub fn new_tab_visible(&self) -> bool {
        self.new_tab
    }

    pub fn set_new_tab(&mut self, new_tab: bool, cx: &mut Context<Self>) {
        if !new_tab {
            self.desktop.after = None;
        }
        if self.new_tab != new_tab {
            self.new_tab = new_tab;
            log!("browser: new tab plate {}", new_tab as u8);
            if self.desktop.active {
                self.update_menus(cx);
            }
            if new_tab {
                self.scroll_to_slot(Slot::NewTab, "new tab");
            }
            cx.notify();
        }
    }

    fn show_in_space(&mut self, tab: u64, cx: &App) {
        let head = self.list_head();
        let space = self.spaces.iter_mut().find(|space| space.id == self.space);
        let Some(space) = space.filter(|space| space.shown != tab) else {
            return;
        };
        if !space.folders.folders.values().any(|&(_, open)| !open) {
            space.shown = tab;
            space.peeked.clear();
            return;
        }
        let before = space.slots(head);
        space.keep_peek(tab);
        space.shown = tab;
        if space.slots(head) != before {
            self.move_rows(before, Curve::Peek, cx);
        }
    }

    fn shown(&mut self, tab: u64, cx: &mut App) {
        if tab != 0 {
            if self.recent.first() != Some(&tab) {
                self.switched_to(tab, cx);
            }
            self.recent.retain(|&other| other != tab);
            self.recent.insert(0, tab);
            self.keep_recent();
        }
    }

    fn keep_recent(&mut self) {
        let keys: Vec<String> = self
            .recent
            .iter()
            .filter_map(|&tab| {
                if !self.kept_keys.contains_key(&tab) {
                    self.kept_keys.insert(tab, self.browser.node_key(tab)?);
                }
                self.kept_keys.get(&tab).cloned()
            })
            .take(crate::kept::MOST_RECENT)
            .collect();
        if self.kept.recent != keys {
            self.kept.recent = keys;
            self.save_kept();
        }
    }

    fn save_kept(&self) {
        self.browser.keep(&self.kept.write());
    }

    pub fn kept_rail(&self) -> Option<bool> {
        self.kept.rail
    }

    pub fn rail_ready(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.desktop.rail_expanded.replace(expanded) != Some(expanded) {
            self.update_menus(cx);
        }
    }

    pub fn rail_changed(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.rail_ready(expanded, cx);
        if self.kept.rail != Some(expanded) {
            self.kept.rail = Some(expanded);
            self.save_kept();
        }
    }

    pub fn set_title(&mut self, tab: u64, title: SharedString, cx: &mut Context<Self>) {
        let changed = self.tabs.entry(tab).or_default().keep_title(title);
        if changed && tab == self.selected {
            self.update_title(cx);
        }
        self.tab_changed(tab, changed, cx);
    }

    pub fn woven_favicon(&self, tab: u64, dark: bool) -> Option<woven_ui::model::Favicon> {
        let image = self
            .tabs
            .get(&tab)
            .and_then(|entry| entry.favicon.clone())?;
        let tone = match dark {
            true => Tone::Dark,
            false => Tone::Light,
        };
        Some(match tile_theme::ink_copy(&image, tone) {
            Some(copy) => woven_ui::model::Favicon::Decoded(copy),
            None => woven_ui::model::Favicon::Encoded(image),
        })
    }

    pub fn set_favicon(&mut self, tab: u64, favicon: Option<Arc<Image>>, cx: &mut Context<Self>) {
        let changed = self.tabs.entry(tab).or_default().keep_favicon(favicon);
        let site = self.sync_site(tab);
        self.tab_changed(tab, changed || site, cx);
    }

    pub fn set_tab_background(&mut self, tab: u64, color: Option<u32>, cx: &mut Context<Self>) {
        let changed = self.tabs.entry(tab).or_default().keep_background(color);
        self.tab_changed(tab, changed, cx);
    }

    fn sync_site(&mut self, tab: u64) -> bool {
        if !self.all_favorites.contains(&tab) {
            return false;
        }
        let pinned = self.browser.pinned_url(tab);
        let Some(entry) = self.tabs.get_mut(&tab) else {
            return false;
        };
        let before = entry.site_colour;
        if entry.site_pinned_url != pinned {
            entry.site_pinned_url = pinned;
            entry.site_colour = None;
        }
        if entry.site_colour.is_none() {
            entry.take_site_colour();
        }
        before != entry.site_colour
    }

    pub fn tab_background(&self, tab: u64) -> Option<u32> {
        self.tabs.get(&tab)?.background
    }

    fn tab_changed(&self, tab: u64, changed: bool, cx: &mut Context<Self>) {
        let (selected, space) = (self.selected, self.shown_space());
        if changed
            && tab_drawn(
                tab,
                selected,
                &self.favorites,
                space,
                self.library.is_some(),
            )
        {
            cx.notify();
        }
    }

    pub fn set_page(&mut self, tab: u64, page: Page, cx: &mut Context<Self>) {
        if self.agent_pointer.is_some()
            && self.tabs.get(&tab).is_none_or(|old| {
                old.page.url != page.url || page.unloaded || page.loading && !old.page.loading
            })
        {
            self.clear_agent_pointer(tab, cx);
        }
        let developer_mode = self.developer_mode(tab);
        let flag = |on| if on { 1 } else { 0 };
        let url = match crate::agents::sign_in::quiet(tab) {
            true => "(a sign-in's page)",
            false if crate::title_log::protected(tab) => "(private step)",
            false => &*page.url,
        };
        log!(
            "browser: page {tab} back {} forward {} loading {} {url}",
            flag(page.can_go_back),
            flag(page.can_go_forward),
            flag(page.loading),
        );
        let left_pinned_host =
            page.away_from_pinned_url && host(&page.url) != host(&self.browser.pinned_url(tab));
        if page.system_engine && self.arranging == Some(tab) {
            self.stop_arrange(cx);
        }
        if page.system_engine && self.boost_card == Some(tab) {
            self.close_boost_card(cx);
        }
        let entry = self.tabs.entry(tab).or_default();
        if page.unloaded != entry.page.unloaded {
            log!("browser: page {tab} unloaded {}", flag(page.unloaded));
        }
        if page.away_from_pinned_url != entry.page.away_from_pinned_url {
            log!(
                "browser: page {tab} away {}",
                flag(page.away_from_pinned_url)
            );
        }
        if left_pinned_host != entry.left_pinned_host {
            log!(
                "browser: page {tab} left pinned host {}",
                flag(left_pinned_host)
            );
        }
        let sounded = (page.audible, page.muted) != (entry.page.audible, entry.page.muted);
        if sounded {
            let (audible, muted) = (flag(page.audible), flag(page.muted));
            log!("browser: page {tab} audible {audible} muted {muted}");
        }
        if page.volume != entry.page.volume {
            log!("browser: page {tab} volume {:.2}", page.volume.0);
        }
        let capture = |page: &Page| [page.camera, page.microphone, page.sharing, page.shared];
        if capture(&page) != capture(&entry.page) {
            let [camera, microphone, sharing, shared] = capture(&page).map(flag);
            log!(
                "browser: page {tab} camera {camera} microphone {microphone} sharing {sharing} \
                 shared {shared}"
            );
        }
        if page.share_instead != entry.page.share_instead {
            log!(
                "browser: page {tab} share instead {}",
                flag(page.share_instead)
            );
        }
        let media = |page: &Page| {
            let pip = page.media_picture_in_picture;
            (
                page.media,
                page.media_playing,
                page.media_previous,
                page.media_next,
                pip,
                page.media_title.clone(),
            )
        };
        let media_changed = media(&page) != media(&entry.page);
        let player_changed = media_changed
            || ((page.media || entry.page.muted)
                && (page.url != entry.page.url
                    || page.muted != entry.page.muted
                    || page.volume != entry.page.volume
                    || page.unloaded != entry.page.unloaded
                    || page.media_video != entry.page.media_video));
        if player_changed {
            self.media_stack.update(tab, &entry.page, &page);
        }
        if media_changed && !crate::title_log::protected(tab) {
            log!(
                "browser: page {tab} media {} playing {} previous {} next {} pip {} {}",
                flag(page.media),
                flag(page.media_playing),
                flag(page.media_previous),
                flag(page.media_next),
                flag(page.media_picture_in_picture),
                page.media_title
            );
        }
        if page.icon != entry.page.icon && !crate::title_log::protected(tab) {
            let icon = if page.icon.is_empty() {
                "none"
            } else {
                &page.icon
            };
            log!("browser: page {tab} icon {icon}");
        }
        if page.developer_mode != entry.page.developer_mode {
            log!(
                "browser: page {tab} developer mode {}",
                flag(page.developer_mode)
            );
        }
        let now = self.clock.now();
        (self.swaps).page_changed(tab, self.selected, &entry.page, &page, now);
        let trouble = (page.trouble != entry.page.trouble).then_some(page.trouble);
        let page_changed = !page.loading && (entry.page.loading || page.url != entry.page.url);
        let url_changed = page.url != entry.page.url;
        let navigation_changed = tab == self.selected
            && (page.can_go_back != entry.page.can_go_back
                || page.can_go_forward != entry.page.can_go_forward
                || page.loading != entry.page.loading);
        if url_changed
            || (page.loading && !entry.page.loading)
            || page.unloaded != entry.page.unloaded
        {
            crate::capture::stale(tab, cx);
            entry.revision = entry.revision.wrapping_add(1);
        }
        let committed = url_changed.then(|| page.url.clone());
        let changed =
            entry.keep_page(page) | replace(&mut entry.left_pinned_host, left_pinned_host);
        let site = self.sync_site(tab);
        if page_changed {
            self.picture_page_changed(tab, cx);
        }
        if changed && tab == self.selected {
            self.update_title(cx);
        }
        self.tab_changed(tab, changed || site, cx);
        if player_changed && self.lists(tab) {
            cx.notify();
        }
        if let Some(trouble) = trouble {
            self.trouble_changed(tab, trouble, cx);
        }
        let developer_changed = tab == self.selected && self.developer_mode(tab) != developer_mode;
        if developer_changed
            || (url_changed && (tab == self.selected || self.today().contains(&tab)))
        {
            self.update_menus(cx);
        } else if navigation_changed {
            self.update_navigation_menus(cx);
        }
        if let Some(url) = committed {
            self.live_page_committed(tab, &url, cx);
        }
    }

    pub fn set_page_fullscreen(
        &mut self,
        fullscreen: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !fullscreen && !self.page_fullscreen {
            return;
        }
        if fullscreen {
            self.suspend_ask_preview(cx);
        }
        let full_screen = match cfg!(any(target_os = "linux", target_os = "windows")) {
            true => self.full_screen,
            false => window.is_fullscreen(),
        };
        let window_resizes = match fullscreen {
            true => !full_screen,
            false => self.window_for_page && full_screen,
        };
        self.window_for_page = fullscreen && window_resizes;
        self.page_held = window_resizes.then(|| window.viewport_size());
        self.full_screen_timing = window_resizes.then(|| FullScreenTiming {
            entering: fullscreen,
            before: window.viewport_size(),
            laid: false,
            drawn: false,
        });
        self.page_fullscreen = fullscreen;
        if fullscreen {
            self.conceal_now(cx);
            self.close_library_now();
            self.hide_link(cx);
        }
        cx.notify();
    }

    pub fn full_screen_step(&mut self, step: &str, viewport: Size<Pixels>) {
        let Some(timing) = &mut self.full_screen_timing else {
            return;
        };
        let done = match step {
            "laid" => &mut timing.laid,
            _ => &mut timing.drawn,
        };
        if viewport == timing.before || std::mem::replace(done, true) {
            return;
        }
        let way = if timing.entering { "enter" } else { "exit" };
        log!(
            "browser: full screen {way} {step} {}x{} at {:.1} ms",
            f32::from(viewport.width),
            f32::from(viewport.height),
            crate::uptime_ms()
        );
        if timing.laid && timing.drawn {
            self.full_screen_timing = None;
        }
    }

    fn take_full_screen(&mut self, entered: bool) {
        if std::mem::replace(&mut self.full_screen, entered) != entered {
            crate::drive_events::shell_full_screen(self.browser.window(), entered);
        }
    }

    pub fn set_full_screen(&mut self, entered: bool, cx: &mut Context<Self>) {
        self.take_full_screen(entered);
        if self.menus.full_screen != entered {
            self.update_menus(cx);
        }
        self.opening_heard(entered, cx);
        if entered == self.page_fullscreen && self.page_held.take().is_some() {
            let line = format!("browser: page laid in place, full screen {}", entered as u8);
            self.logged_once_laid.push(line);
            cx.notify();
        }
        if !entered || !self.page_fullscreen {
            self.browser.full_screen_note(entered, cx);
        }
    }

    pub(crate) fn window_corner(&self) -> f32 {
        match self.translucent
            && !self.maximized
            && !self.tiled
            && !self.full_screen
            && !self.window_fills
        {
            true => WINDOW_RADIUS,
            false => 0.,
        }
    }

    pub fn bounds_changed(&mut self, cx: &mut Context<Self>) {
        let translucent = self.browser.window_translucent();
        if translucent != std::mem::replace(&mut self.translucent, translucent) {
            cx.notify();
        }
        let maximized = self.browser.window_maximized();
        if maximized != std::mem::replace(&mut self.maximized, maximized) {
            log!("browser: window maximized {maximized}");
            cx.notify();
        }
        let tiled = self.browser.window_tiled();
        if tiled != std::mem::replace(&mut self.tiled, tiled) {
            log!("browser: window tiled {tiled}");
            cx.notify();
        }
        let full_screen = self.browser.window_full_screen();
        if full_screen != self.full_screen {
            let way = if full_screen { "entered" } else { "left" };
            log!("browser: window {way} full screen");
            if !full_screen && self.window_for_page {
                self.page_fullscreen = false;
                self.window_for_page = false;
                self.page_held = None;
                self.full_screen_timing = Some(FullScreenTiming {
                    entering: false,
                    before: self.viewport,
                    laid: false,
                    drawn: false,
                });
            }
            match full_screen {
                true => {
                    self.take_full_screen(true);
                    cx.spawn(async move |shell, cx| {
                        shell
                            .update(cx, |shell, cx| {
                                if shell.full_screen {
                                    shell.set_full_screen(true, cx);
                                }
                            })
                            .ok();
                    })
                    .detach();
                }
                false => self.set_full_screen(false, cx),
            }
            cx.notify();
        }
    }

    fn shown_space(&self) -> Option<&Space> {
        self.spaces.iter().find(|space| space.id == self.space)
    }

    fn show_space_at(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if let Some(space) = index.and_then(|index| self.spaces.get(index)) {
            self.show_space(space.id, cx);
        }
    }

    fn show_space(&mut self, space: u64, cx: &mut Context<Self>) {
        if space == self.space {
            return;
        }
        self.set_library(false, cx);
        self.switching = Some((Switch::Space(space), Instant::now()));
        self.browser.show_space(space, cx);
    }

    fn select(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.desktop.active {
            self.unchoose(cx);
        }
        self.close_waits = None;
        let core_away = self.task_core != 0;
        if self.tab_asked() == tab && !self.pictured(tab) && !core_away {
            return;
        }
        self.switching = Some((Switch::Tab(tab), Instant::now()));
        self.browser.select(tab, cx);
    }

    fn tab_asked(&self) -> u64 {
        match self.switching {
            Some((Switch::Tab(tab), _)) => tab,
            _ => self.selected,
        }
    }

    fn double_click_background(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let in_sidebar = self.from_side(f32::from(at.x)) < self.card_left();
        let below_rows = in_sidebar && at.y >= px(self.under_tiles());
        let sidebar = !self.page_fullscreen && self.library.is_none();
        if sidebar && below_rows {
            self.run(Command::NewTab, "sidebar", cx);
        } else if cfg!(any(target_os = "linux", target_os = "windows")) {
            self.browser.press_window_button(WindowButton::Zoom, cx);
        } else {
            window.titlebar_double_click();
        }
    }

    pub fn page(&self, tab: u64) -> &Page {
        static NO_PAGE: LazyLock<Page> = LazyLock::new(Page::default);
        self.tabs.get(&tab).map_or(&NO_PAGE, |tab| &tab.page)
    }

    fn url(&self, tab: u64) -> SharedString {
        self.page(tab).url.clone()
    }

    pub fn title(&self, tab: u64) -> SharedString {
        match self.tabs.get(&tab) {
            Some(tab) if !tab.title.is_empty() => tab.title.clone(),
            Some(tab) if !tab.page.url.is_empty() => match file_name(&tab.page.url) {
                Some(name) => name.into(),
                None => host(&tab.page.url).into(),
            },
            _ => "Untitled".into(),
        }
    }

    fn ui_press_listener(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let shell = shell.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let x = f32::from(event.position.x);
                        shell.update(cx, |shell, cx| shell.ui_pressed(x, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    pub(super) fn ui_pressed(&mut self, x: f32, cx: &mut Context<Self>) {
        if self.private {
            self.browser.temporary_input();
        }
        if self.page_keyboard.is_some() && self.in_edge_strip(x) {
            self.browser.focus_page(cx);
            return;
        }
        self.page_keyboard = None;
    }

    fn in_edge_strip(&self, x: f32) -> bool {
        let width = f32::from(self.viewport.width);
        let reveal = self.sidebar_hidden
            && !self.page_fullscreen
            && self.little.is_none()
            && self.at_edge(x);
        let band = cfg!(target_os = "linux")
            && !self.maximized
            && !self.full_screen
            && (x < EDGE_STRIP || x >= width - EDGE_STRIP);
        reveal || band
    }

    fn leave_listener(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let shell = shell.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        shell
                            .update(cx, |shell, cx| {
                                shell.pointer_left(cx);
                                shell.sidebar_hover(false, cx)
                            })
                            .ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn resize_bands(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !cfg!(target_os = "linux") || self.maximized || self.full_screen {
            return Vec::new();
        }
        [false, true]
            .into_iter()
            .map(|right| {
                let band = div()
                    .id(if right { "resize-right" } else { "resize-left" })
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(EDGE_STRIP))
                    .cursor(match right {
                        true => CursorStyle::ResizeRight,
                        false => CursorStyle::ResizeLeft,
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |shell, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            shell.reveal_strip = None;
                            shell.reveal_heard = None;
                            window.start_window_resize(match right {
                                true => ResizeEdge::Right,
                                false => ResizeEdge::Left,
                            });
                            shell.browser.start_window_resize(right, cx);
                        }),
                    );
                match right {
                    true => band.right_0(),
                    false => band.left_0(),
                }
                .into_any_element()
            })
            .collect()
    }

    pub(super) fn since(&self, start: Instant) -> f32 {
        Self::since_on(&self.clock, start)
    }

    fn since_on(clock: &BackgroundExecutor, start: Instant) -> f32 {
        clock.now().saturating_duration_since(start).as_secs_f32()
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::text_input::drawing(window);
        let fills = self.translucent && (window.is_fullscreen() || window.is_maximized());
        if fills != std::mem::replace(&mut self.window_fills, fills) {
            log!("browser: window fills {fills}");
            cx.notify();
        }
        self.a11y = window.is_a11y_active();
        self.watch_appearance(window, cx);
        if std::mem::take(&mut self.root_name_due) {
            cx.defer_in(window, |shell, window, _| {
                window.set_accessible_window_title(&shell.root_name);
                window.refresh();
            });
        }
        if self.live_after_switch && self.settle.is_none() {
            self.live_after_switch = false;
            if self.shows_live() {
                cx.defer_in(window, |shell, _, cx| shell.live_space_shown(cx));
            }
        }
        self.lone_header = cx
            .try_global::<LoneSpaceHeader>()
            .is_some_and(|kept| kept.0);
        let right = sidebar::sidebar_right(cx) && self.little.is_none();
        if right != self.right {
            self.set_sidebar_right(right, cx);
        }
        self.full_screen_step("drawn", window.viewport_size());
        self.shape_safe_start(cx);
        self.step_opening(window, cx);
        let now = self.clock.now();
        self.swaps.step(window, now);
        let copied = match (
            self.url_copied.is_some(),
            self.swaps.changing(Swapped::CopyUrl),
        ) {
            (true, true) => "draws check",
            (true, false) => "shows check",
            (false, true) => "brings back link",
            (false, false) => "shows link",
        };
        if copied != self.drawn_copied {
            self.drawn_copied = copied;
            log!("browser: copy url {copied}");
        }
        self.step_keys(window, cx);
        self.focus_pair(window, cx);
        let drawn = self
            .renaming
            .as_ref()
            .is_some_and(|renaming| match renaming.naming {
                Naming::Folder(folder) => self.is_folder(folder),
                _ => true,
            });
        if !self.library_open
            && self
                .renaming
                .as_ref()
                .is_some_and(|renaming| renaming.in_library)
        {
            self.keep_name(window, cx);
        }
        if drawn
            && std::mem::take(&mut self.focus_renaming)
            && let Some(renaming) = &mut self.renaming
        {
            let field = renaming.name.focus_handle(cx);
            window.focus(&field, cx);
            match renaming.naming {
                Naming::Folder(folder) => {
                    log!("browser: rename folder {folder}");
                    log!(
                        "browser: folder name field {}",
                        renaming.name.read(cx).text()
                    );
                }
                _ => {}
            }
            let name = renaming.name.clone();
            renaming._watches = text_input::on_lose_keyboard(&name, window, cx, Self::name_left);
        }
        if let Some((_, start)) = self.width_motion {
            if settle_progress(start).is_some() {
                window.request_animation_frame();
            } else {
                self.width_motion = None;
                log!("browser: sidebar width {}", self.sidebar_width);
            }
        }
        if let Some((_, start)) = self.sidebar_motion {
            if self.sidebar_progress(start).is_some() {
                window.request_animation_frame();
            } else {
                self.sidebar_motion = None;
                let state = if self.sidebar_hidden {
                    "hidden"
                } else {
                    "shown"
                };
                log!("browser: sidebar {state}");
            }
        }
        self.step_library(window, cx);
        self.step_picture(window, cx);
        self.step_media_stack(window, cx);
        self.step_update_banner(window);
        self.step_crash_cards(window);
        self.step_little(window, cx);
        self.step_content_scale(window, cx);
        let drop_targets = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.over_page.is_some())
            || self.link_over.is_some()
            || self.download_flying(cx)
            || (self.agent_pointer.is_some() && window.is_visible() && self.agent_pointer_shown());
        if drop_targets || self.drop_targets_shown {
            self.drop_targets_shown = drop_targets;
            self.browser.show_drop_targets(drop_targets, cx);
        }
        let viewport = window.viewport_size();
        if viewport != self.viewport {
            let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
            log!("browser: drawn at {width}x{height}");
            if self.viewport.width > px(0.) {
                cx.emit(ViewportChanged);
            }
        }
        self.viewport = viewport;
        self.scale = window.scale_factor();
        self.lay_out_moving_page(cx);
        for line in self.logged_once_laid.drain(..) {
            log!("{line}");
        }
        if !self.page_dialog_settled() {
            cx.defer_in(window, |shell, window, cx| {
                shell.show_page_dialog(window, cx)
            });
        }
        self.show_mini_bar(cx);
        self.show_foot_bar(cx);
        let _card_left = self.card_left();
        self.update_palette(cx);
        let focus_color = packed(self.palette.accent.into());
        if self.focus_color != Some(focus_color) {
            self.focus_color = Some(focus_color);
            self.browser.set_focus_color(focus_color, cx);
        }
        let page_color = packed(self.system_tone.unpainted().into());
        if self.page_color != Some(page_color) {
            log!("browser: page color {page_color:06x}");
            self.page_color = Some(page_color);
            self.browser.set_page_color(page_color, cx);
        }
        let pane_corner = self.focused_pane_corner();
        if self.pane_corner != pane_corner {
            self.pane_corner = pane_corner;
            let (left, right, top) = pane_corner;
            self.browser.set_pane_corner(left, right, top, cx);
        }
        let window_buttons = self.window_buttons_shown();
        if window_buttons != self.window_buttons {
            self.window_buttons = window_buttons;
            self.browser.show_window_buttons(window_buttons, cx);
        }
        if self.window_button_geometry.is_none() && window_buttons {
            self.window_button_geometry = self.browser.window_button_geometry(cx);
        }
        let own_buttons = self
            .draws_own_window_buttons()
            .then(|| self.window_buttons(self.viewport.width, cx));
        div()
            .id("shell")
            .children(woven_ui::probe::frame())
            .when(self.a11y, |shell| {
                shell.role(Role::Pane).aria_label(self.window_title.clone())
            })
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(
                cx.listener(|shell, _: &sidebar_keys::TabIn, window, cx| shell.tab_in(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &sidebar_keys::BackTabIn, window, cx| {
                    shell.tab_in(window, cx)
                }),
            )
            .on_action(cx.listener(|shell, _: &crate::text_input::Undo, _, cx| {
                shell.undo(cx);
            }))
            .on_action(cx.listener(|shell, _: &crate::text_input::Redo, _, cx| {
                shell.redo(cx);
            }))
            .on_key_down(cx.listener(|shell, event: &gpui::KeyDownEvent, _, cx| {
                let pressed = &event.keystroke;
                let modifiers = pressed.modifiers;
                let plain = !(modifiers.control
                    || modifiers.alt
                    || modifiers.platform
                    || modifiers.function);
                let keystroke = match (plain, modifiers.shift) {
                    (false, _) => return,
                    (true, false) => pressed.key.clone(),
                    (true, true) => format!("shift-{}", pressed.key),
                };
                if shell.question_key(&keystroke, cx) {
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .relative()
            .font_family(crate::face::UI)
            .when(self.window_corner() > 0., |root| {
                root.rounded(px(self.window_corner())).overflow_hidden()
            })
            .bg(self.window_tint())
            .capture_any_mouse_down(cx.listener(|shell, _, _, cx| shell.leave_keys("press", cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, event: &MouseDownEvent, _, _| {
                    shell.background_pressed = Some(event.position)
                }),
            )
            .on_mouse_move(cx.listener(|shell, event: &MouseMoveEvent, window, cx| {
                if moves_window(shell.background_pressed, event.position) && event.dragging() {
                    shell.background_pressed = None;
                    log!("browser: window move");
                    window.start_window_move();
                    #[cfg(any(target_os = "linux", target_os = "windows"))]
                    shell.browser.start_window_move(cx);
                }
                shell.pointer_over(event.position, cx);
                crate::tooltip::moved(cx);
            }))
            .on_scroll(cx.listener(|shell, _, _, cx| shell.end_hovers(cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|shell, event: &MouseUpEvent, window, cx| {
                    if shell.background_pressed.take().is_some() && event.click_count == 2 {
                        shell.double_click_background(event.position, window, cx);
                    }
                }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(self.window_background())
                    .child(self.leave_listener(cx))
                    .child(self.ui_press_listener(cx))
                    .children(self.cards())
                    .children(self.empty_space_canvas(cx))
                    .children(self.little_bar(cx))
                    .children(self.sign_in_bar(cx))
                    .children(
                        self.little
                            .is_some()
                            .then(|| self.question_card(cx))
                            .flatten(),
                    )
                    .children(self.picture_element(cx))
                    .children(self.crash_cards(self.page_frame(self.viewport).0, cx))
                    .children(self.pane_gaps(cx))
                    .children(self.pane_handles(cx))
                    .children(self.side_panel(cx))
                    .children(self.toolbar(cx))
                    .children(self.ask_panel(cx))
                    .children(self.kept_cards(cx))
                    .children(own_buttons)
                    .child(self.navigate_listener(cx))
                    .children(self.resize_bands(cx)),
            )
            .child(self.rail_keys(cx))
    }
}

impl Shell {
    fn cards(&self) -> Vec<gpui::Div> {
        let (frame, _) = self.page_frame(self.viewport);
        let (scale, radius) = (self.content_scale.now(), self.card_radius());
        let scaled = |bounds| split_targets::scaled_about(bounds, frame.center(), scale);
        if self.selected == 0 && self.adding_pane.is_none() {
            return vec![self.own_plane(scaled(frame))];
        }
        let card = |bounds, fill| {
            let flush = self.flush_with_rail(bounds);
            square_left(card(scaled(bounds), radius, fill), flush)
        };
        let outlined = self.card_left() > 0. && self.rail_width.is_none();
        let meets_sidebar = self.card_left() == self.width();
        let outline = |bounds| {
            card_outline(
                scaled(bounds),
                radius,
                meets_sidebar.then_some(self.right),
                self.page_outline_ink(),
            )
        };
        let panes = self.panes(self.selected);
        let glow = BoxShadow {
            color: Hsla::from(self.palette.accent).opacity(FOCUS_GLOW_ALPHA),
            offset: point(px(0.), px(0.)),
            blur_radius: px(FOCUS_GLOW),
            spread_radius: px(0.),
            inset: false,
        };
        let split = panes.len() > 1;
        let mut frames = self.current_frames(frame);
        let focused = (panes.iter()).position(|&tab| split && tab == self.selected);
        if let Some(with) = self.adding_pane {
            let count = self.panes(with).len() + 1;
            let (full, _) = self.card_frames(self.viewport);
            frames.push(pane_frames(full, count, self.desktop.stacked_preview, &[])[count - 1]);
        }
        let outlines = frames
            .iter()
            .filter(|_| outlined)
            .map(|&bounds| outline(bounds));
        let cards = frames.iter().enumerate().map(|(index, &bounds)| {
            card(bounds, self.palette.page).when(focused == Some(index), |card| {
                card.shadow(vec![glow.clone()])
            })
        });
        outlines.chain(cards).collect()
    }

    pub fn empty_field_hidden(&self) -> bool {
        self.empty_field_hidden
    }

    pub fn set_empty_field_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.empty_field_hidden != hidden {
            self.empty_field_hidden = hidden;
            cx.notify();
        }
    }

    fn empty_space_canvas(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.selected != 0 || self.adding_pane.is_some() || self.little.is_some() {
            return None;
        }
        let (frame, _) = self.page_frame(self.viewport);
        let radius = self.card_radius();
        let dark = self.palette.tone == Tone::Dark;
        let private = self.private;
        let theme = woven_ui::tokens::Theme::of(dark || private);
        let backdrop = match private {
            true => theme.private_page,
            false => theme.page,
        };
        let content = (!self.empty_field_hidden).then(|| {
            let current = self.spaces.iter().find(|space| space.id == self.space);
            let pinned: Vec<woven_ui::TabInfo> = (self.favorites.iter().copied())
                .chain(
                    current
                        .into_iter()
                        .flat_map(|space| space.pinned.iter().copied())
                        .filter(|id| !self.favorites.contains(id)),
                )
                .map(|id| {
                    let tab = self.tabs.get(&id);
                    let url = tab.map_or("", |tab| tab.page.url.as_str());
                    let title = tab
                        .filter(|tab| !tab.title.is_empty())
                        .map_or(url, |tab| tab.title.as_ref());
                    woven_ui::TabInfo {
                        id,
                        title: title.into(),
                        url: url.into(),
                        pinned: true,
                    }
                })
                .collect();
            let favicons: HashMap<u64, woven_ui::model::Favicon> = pinned
                .iter()
                .filter_map(|tab| {
                    self.woven_favicon(tab.id, dark || private)
                        .map(|icon| (tab.id, icon))
                })
                .collect();
            let entity = cx.entity().downgrade();
            let open_pinned = entity.clone();
            woven_ui::field::empty_canvas(
                dark,
                private,
                pinned,
                favicons,
                move |mode, _, cx| {
                    _ = entity.update(cx, |shell, cx| match mode {
                        woven_ui::field::FieldMode::Ask => shell.browser.ask_field(cx),
                        woven_ui::field::FieldMode::Search => {
                            shell.run(Command::NewTab, "empty", cx)
                        }
                    });
                },
                move |tab, _, cx| {
                    _ = open_pinned.update(cx, |shell, cx| shell.activate_sidebar_tab(tab, cx));
                },
            )
        });
        Some(
            div()
                .absolute()
                .left(frame.origin.x)
                .top(frame.origin.y)
                .w(frame.size.width)
                .h(frame.size.height)
                .rounded(px(radius))
                .when(self.page_flush_left(), |page| {
                    page.rounded_tl(Pixels::ZERO).rounded_bl(Pixels::ZERO)
                })
                .overflow_hidden()
                .bg(rgba(backdrop))
                .children(content),
        )
    }

    pub(super) fn own_plane(&self, bounds: Bounds<Pixels>) -> gpui::Div {
        let (radius, fill) = (self.card_radius(), self.palette.own_page);
        #[cfg(test)]
        OWN_PLANES.with_borrow_mut(|planes| planes.push((bounds, radius, fill)));
        if self.own_plane_at.replace(Some(bounds)) != Some(bounds) {
            log!(
                "browser: own page plane at {:.0} {:.0} {:.0} {:.0}",
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height)
            );
        }
        square_left(card(bounds, radius, fill), self.flush_with_rail(bounds))
    }

    pub(super) fn page_outline_ink(&self) -> Hsla {
        rgba(match self.palette.tone {
            Tone::Dark => PAGE_OUTLINE,
            Tone::Light => PAGE_OUTLINE_LIGHT,
        })
        .into()
    }

    fn kept_cards(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let shown =
            !self.page_fullscreen && (!self.sidebar_hidden || self.sidebar_motion.is_some());
        shown.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(px(self.width()))
                .children(self.boost_card(cx))
                .children(self.block_card(cx))
                .children(self.update_banner(cx))
                .children(self.drm_note_card(cx))
        })
    }

    pub fn draws_own_window_buttons(&self) -> bool {
        DRAWS_WINDOW_BUTTONS && self.window_buttons && !self.full_screen
    }

    pub(super) fn window_button_frames(&self) -> [Bounds<Pixels>; 3] {
        self.window_button_geometry.unwrap_or_default().frames()
    }

    fn window_buttons(&self, across: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let right = self.right;
        if cfg!(target_os = "windows") {
            return self.windows_buttons(right, cx);
        }
        let zoom = if self.maximized {
            "icons/window-restore.svg"
        } else {
            ZOOM_GLYPH
        };
        let buttons = [
            (WindowButton::Close, "icons/window-close.svg"),
            (WindowButton::Minimize, "icons/window-minimize.svg"),
            (WindowButton::Zoom, zoom),
        ];
        let frames = self.window_button_frames();
        let frames = frames.map(|frame| sidebar::mirrored(right, across, frame));
        let row = Bounds::from_corners(
            point(frames[0].left().min(frames[2].left()), frames[0].top()),
            point(frames[0].right().max(frames[2].right()), frames[2].bottom()),
        );
        div()
            .absolute()
            .left(row.left())
            .top(row.top())
            .w(row.size.width)
            .h(row.size.height)
            .group("window-buttons")
            .block_mouse_except_scroll()
            .children(buttons.into_iter().zip(WINDOW_BUTTONS).zip(frames).map(
                |(((button, glyph), (_, colour)), frame)| {
                    div()
                        .id(glyph)
                        .absolute()
                        .left(frame.left() - row.left())
                        .top(frame.top() - row.top())
                        .size(frame.size.width)
                        .rounded_full()
                        .bg(rgb(colour))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            log!("browser: window button {button:?}");
                            shell.browser.press_window_button(button, cx);
                        }))
                        .child(
                            svg()
                                .path(glyph)
                                .size(frame.size.width)
                                .text_color(gpui::transparent_black())
                                .group_hover("window-buttons", |style| {
                                    style.text_color(rgba(WINDOW_BUTTON_GLYPH))
                                }),
                        )
                },
            ))
            .into_any_element()
    }

    fn windows_buttons(&self, right: bool, cx: &mut Context<Self>) -> AnyElement {
        let maximize = match self.maximized {
            true => "icons/window-windows-restore.svg",
            false => "icons/window-windows-maximize.svg",
        };
        let buttons = [
            (WindowButton::Minimize, "icons/window-windows-minimize.svg"),
            (WindowButton::Zoom, maximize),
            (WindowButton::Close, "icons/window-windows-close.svg"),
        ];
        let (first, _) = WINDOW_BUTTONS[0];
        let (second, _) = WINDOW_BUTTONS[1];
        let ink = Hsla::from(self.palette.glyph(NAV));
        let plate = self.palette.plate(NAV_HOVERED);
        let inset = px(first - WINDOWS_BUTTON_PLATE / 2.);
        div()
            .absolute()
            .map(|row| match right {
                true => row.right(inset),
                false => row.left(inset),
            })
            .top(px(WINDOW_BUTTON_Y - WINDOWS_BUTTON_PLATE / 2.))
            .flex()
            .gap(px(second - first - WINDOWS_BUTTON_PLATE))
            .block_mouse_except_scroll()
            .children(buttons.into_iter().map(|(button, glyph)| {
                let close = matches!(button, WindowButton::Close);
                div()
                    .id(glyph)
                    .size(px(WINDOWS_BUTTON_PLATE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(NAV_RADIUS))
                    .group(glyph)
                    .map(|button| match close {
                        true => button.hover(|style| style.bg(rgb(WINDOWS_CLOSE_HOVERED))),
                        false => button.hover(move |style| style.bg(plate)),
                    })
                    .on_hover(move |hovered, _, _| {
                        if *hovered {
                            log!("browser: window button {button:?} hovered");
                        }
                    })
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        log!("browser: window button {button:?}");
                        shell.browser.press_window_button(button, cx);
                    }))
                    .child(
                        svg()
                            .path(glyph)
                            .size(px(WINDOWS_BUTTON_GLYPH))
                            .text_color(ink)
                            .when(close, |svg| {
                                svg.group_hover(glyph, |style| {
                                    style.text_color(rgb(WINDOWS_CLOSE_GLYPH))
                                })
                            }),
                    )
            }))
            .into_any_element()
    }
}

fn packed(color: Hsla) -> u32 {
    let color = Rgba::from(color);
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b)
}

fn card(bounds: Bounds<Pixels>, radius: f32, fill: Rgba) -> gpui::Div {
    div()
        .absolute()
        .left(bounds.left())
        .top(bounds.top())
        .w(bounds.size.width)
        .h(bounds.size.height)
        .rounded(px(radius))
        .bg(fill)
}

fn square_left(card: gpui::Div, flush: bool) -> gpui::Div {
    match flush {
        true => card.rounded_tl(Pixels::ZERO).rounded_bl(Pixels::ZERO),
        false => card,
    }
}

fn card_outline(bounds: Bounds<Pixels>, radius: f32, open: Option<bool>, color: Hsla) -> gpui::Div {
    #[cfg(test)]
    PAGE_OUTLINES.with_borrow_mut(|lines| lines.push((bounds, radius, open, color)));
    let width = px(PAGE_OUTLINE_WIDTH);
    let [left, right] = [Some(false), Some(true)].map(|side| match open == side {
        true => px(0.),
        false => width,
    });
    div()
        .absolute()
        .left(bounds.left() - left)
        .top(bounds.top() - width)
        .w(bounds.size.width + left + right)
        .h(bounds.size.height + 2. * width)
        .rounded(px(radius + PAGE_OUTLINE_WIDTH))
        .border_color(color)
        .border_t(width)
        .border_b(width)
        .border_l(left)
        .border_r(right)
}

#[cfg(test)]
thread_local! {
    static PAGE_OUTLINES: std::cell::RefCell<Vec<(Bounds<Pixels>, f32, Option<bool>, Hsla)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static OWN_PLANES: std::cell::RefCell<Vec<(Bounds<Pixels>, f32, Rgba)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn rubber_band(way: f32, low: f32, high: f32) -> f32 {
    match way {
        way if way > high => high + band(way - high, 255., 0.15),
        way if way < low => low - band(low - way, 255., 0.15),
        way => way,
    }
}

fn band(past: f32, limit: f32, stiffness: f32) -> f32 {
    limit * (1. - 1. / (stiffness * past / limit + 1.))
}

fn settle_progress(start: Instant) -> Option<f32> {
    critically_damped(
        start.elapsed().as_secs_f32(),
        std::f32::consts::TAU / SPACE_SETTLE,
    )
}

pub(crate) fn row_spring(t: f32) -> Option<f32> {
    spring(t, ROW_RESPONSE, ROW_DAMPING)
}

fn spring_to(
    t: f32,
    from: f32,
    to: f32,
    speed: f32,
    response: f32,
    damping: f32,
) -> Option<(f32, f32)> {
    let omega = std::f32::consts::TAU / response;
    let decay = (-damping * omega * t).exp();
    if decay < 0.001 {
        return None;
    }
    let damped = omega * (1. - damping * damping).sqrt();
    let (away, pull) = (from - to, damping * omega);
    let swing = (speed + pull * away) / damped;
    let (sin, cos) = (damped * t).sin_cos();
    let at = to + decay * (away * cos + swing * sin);
    let going =
        decay * ((swing * damped - pull * away) * cos - (away * damped + pull * swing) * sin);
    Some((at, going))
}

fn critically_damped(t: f32, omega: f32) -> Option<f32> {
    let left = (1. + omega * t) * (-omega * t).exp();
    (left > 0.001).then_some(1. - left)
}

pub(crate) fn spring(t: f32, response: f32, damping: f32) -> Option<f32> {
    let omega = std::f32::consts::TAU / response;
    let decay = (-damping * omega * t).exp();
    if decay < 0.001 {
        return None;
    }
    let damped = omega * (1. - damping * damping).sqrt();
    Some(1. - decay * ((damped * t).cos() + damping * omega / damped * (damped * t).sin()))
}

fn slots(
    head: f32,
    pinned: &[u64],
    blocks: &[(usize, u64, usize, f32)],
    today: &[u64],
) -> HashMap<Slot, f32> {
    let rows = (pinned.iter().enumerate())
        .flat_map(|(at, &tab)| {
            let live = (blocks.iter())
                .filter(move |block| block.0 == at)
                .map(|&(_, folder, run, room)| (Slot::Live(folder, run), room));
            std::iter::once((Slot::Tab(tab), ROW_PITCH)).chain(live)
        })
        .chain((!today.is_empty()).then_some((Slot::Divider, TODAY_GAP)))
        .chain([(Slot::NewTab, ROW_PITCH)])
        .chain(today.iter().map(|&tab| (Slot::Tab(tab), ROW_PITCH)));
    let mut top = head;
    rows.map(|(slot, height)| {
        top += height;
        (slot, top - height)
    })
    .collect()
}

#[cfg(test)]
thread_local! {
    static TODAY_HAIRLINE: std::cell::Cell<Option<(Pixels, bool)>> =
        const { std::cell::Cell::new(None) };
}

fn plate(icon: impl IntoElement, label: impl IntoElement) -> gpui::Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .rounded(px(PLATE_RADIUS))
        .child(
            div()
                .flex_none()
                .ml(px(FAVICON_X - PLATE_INSET))
                .mr(px(TITLE_GAP))
                .size(px(FAVICON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .child(icon),
        )
        .child(label)
}

fn favicon_source(palette: &Palette, favicon: Option<Arc<Image>>) -> Option<return_mark::Source> {
    let favicon = favicon?;
    Some(match tile_theme::ink_copy(&favicon, palette.tone) {
        Some(copy) => return_mark::Source::Decoded(copy),
        None => return_mark::Source::Encoded(favicon),
    })
}

fn favicon(palette: &Palette, favicon: Option<Arc<Image>>) -> AnyElement {
    match favicon_source(palette, favicon) {
        Some(source) => source.img().size(px(FAVICON_DRAWN)).into_any_element(),
        None => svg()
            .path("icons/globe.svg")
            .size(px(FAVICON_DRAWN))
            .text_color(palette.text(SECONDARY))
            .into_any_element(),
    }
}

#[cfg(test)]
thread_local! {
    static SHOWN_FILL: Cell<Option<Hsla>> = const { Cell::new(None) };
}

pub(crate) fn fade_at(from: f32, to: f32, elapsed: f32, duration: f32) -> f32 {
    from + (to - from) * cubic_bezier(0.25, 0.46, 0.45, 0.94, (elapsed / duration).min(1.))
}

pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let at = |t: f32, p1: f32, p2: f32| {
        let u = 1. - t;
        3. * u * u * t * p1 + 3. * u * t * t * p2 + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..20 {
        let t = (low + high) / 2.;
        if at(t, x1, x2) < x {
            low = t;
        } else {
            high = t;
        }
    }
    at((low + high) / 2., y1, y2)
}

fn tab_drawn(
    tab: u64,
    selected: u64,
    favorites: &[u64],
    space: Option<&Space>,
    library: bool,
) -> bool {
    library
        || tab == selected
        || favorites.contains(&tab)
        || space.is_some_and(|space| space.pinned.contains(&tab) || space.today.contains(&tab))
}

fn host(url: &str) -> &str {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url;
    };
    if !scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        return url;
    }
    let end = rest.find(['/', '?', '#', ':']).unwrap_or(rest.len());
    let host = &rest[..end];
    if host.is_empty() {
        return url;
    }
    host.strip_prefix("www.").unwrap_or(host)
}

fn file_name(url: &str) -> Option<String> {
    let path = url.strip_prefix("file://")?.split(['?', '#']).next()?;
    let name = path.rsplit('/').next().filter(|name| !name.is_empty())?;
    let mut bytes = Vec::new();
    let mut rest = name.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let escaped = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        match escaped.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(decoded) if byte == b'%' => {
                bytes.push(decoded);
                rest = &after[2..];
            }
            _ => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

thread_local! {
    static QUIT_GONE_AHEAD: Cell<bool> = const { Cell::new(false) };
}

pub fn quit_goes_ahead() {
    QUIT_GONE_AHEAD.set(true);
}

pub fn quit_gone_ahead() -> bool {
    QUIT_GONE_AHEAD.get()
}

pub fn file_url(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut url = String::from(if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'.' | b'_' | b'~' => {
                url.push(char::from(byte))
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use std::sync::Arc;

    use gpui::{Image, ImageFormat};

    use super::{Curve, Folders, Page, Shape, Space, Tab, fade_at, file_name, file_url, tab_drawn};

    #[test]
    fn a_reversed_fade_starts_where_it_was() {
        let halfway = fade_at(0., 1., 0.05, 0.15);
        assert!(halfway > 0. && halfway < 1.);
        assert!((fade_at(halfway, 0., 0., 0.15) - halfway).abs() < 1e-3);
        assert!(fade_at(halfway, 0., 0.05, 0.15) < halfway);
        assert!(fade_at(halfway, 0., 0.15, 0.15).abs() < 1e-3);
        assert_eq!(
            fade_at(halfway, 0., 9., 0.15),
            fade_at(halfway, 0., 0.15, 0.15)
        );
    }

    #[test]
    fn a_file_is_titled_by_its_name() {
        let report = "file:///Users/someone/Report%20final.pdf";
        assert_eq!(file_name(report).unwrap(), "Report final.pdf");
        assert_eq!(
            file_name("file:///tmp/%E6%97%A5%E8%A8%98.txt#top").unwrap(),
            "日記.txt"
        );
        assert_eq!(file_name("file:///tmp/100%.txt").unwrap(), "100%.txt");
        assert_eq!(file_name("file:///Users/someone/"), None);
        assert_eq!(file_name("https://example.com/notes.txt"), None);
    }

    #[test]
    fn a_path_becomes_a_file_url() {
        let licence = "/Applications/My Apps/ilo.app/Contents/Resources/LICENSE";
        let url = file_url(licence);
        assert_eq!(
            url,
            "file:///Applications/My%20Apps/ilo.app/Contents/Resources/LICENSE"
        );
        assert_eq!(file_name(&url).unwrap(), "LICENSE");
        assert_eq!(
            file_name(&file_url("/tmp/日記#1.txt")).unwrap(),
            "日記#1.txt"
        );
        let windows = r"C:\Program Files\ilo\THIRD-PARTY.txt";
        assert_eq!(
            file_url(windows),
            "file:///C:/Program%20Files/ilo/THIRD-PARTY.txt"
        );
    }

    fn png(bytes: &[u8]) -> Option<Arc<Image>> {
        Some(Arc::new(Image::from_bytes(
            ImageFormat::Png,
            bytes.to_vec(),
        )))
    }

    #[test]
    fn a_repeated_report_changes_nothing() {
        let mut tab = Tab::default();
        assert!(tab.keep_title("Inbox".into()));
        assert!(!tab.keep_title("Inbox".into()));
        assert!(tab.keep_title("Inbox (1)".into()));

        assert!(tab.keep_favicon(png(b"one")));
        assert!(!tab.keep_favicon(png(b"one")));
        assert!(tab.keep_favicon(png(b"two")));
        assert!(tab.keep_favicon(None));
        assert!(!tab.keep_favicon(None));

        let page = Page {
            url: "https://example.com/".into(),
            ..Page::default()
        };
        assert!(tab.keep_page(page.clone()));
        assert!(!tab.keep_page(page.clone()));
        assert!(tab.keep_page(Page {
            loading: true,
            ..page.clone()
        }));
        assert!(tab.keep_page(Page {
            audible: true,
            loading: true,
            ..page.clone()
        }));
        assert!(tab.keep_page(Page {
            icon: "🔥".into(),
            ..page
        }));
    }

    fn space(pinned: &[u64], today: &[u64]) -> Space {
        Space {
            id: 1,
            name: "Space 1".into(),
            color: None,
            theme: None,
            icon: Default::default(),
            profile: 0,
            agent: Default::default(),
            pinned: pinned.to_vec(),
            today: today.to_vec(),
            splits: Vec::new(),
            folders: Folders::default(),
            shown: 0,
            peeked: Vec::new(),
            live_rooms: Default::default(),
        }
    }

    #[test]
    fn only_a_tab_that_shows_is_drawn() {
        let shown = space(&[1, 2], &[3]);
        let drawn = |tab, library| tab_drawn(tab, 3, &[9], Some(&shown), library);
        for tab in [1, 2, 3, 9] {
            assert!(drawn(tab, false), "tab {tab} shows");
        }
        assert!(!drawn(4, false), "a tab of another Space shows nowhere");
        assert!(drawn(4, true), "the Library lists the tabs of every Space");
        assert!(tab_drawn(5, 5, &[], Some(&shown), false));
        assert!(!tab_drawn(5, 3, &[], None, false));
    }

    #[test]
    fn crossing_back_reverses_from_where_it_is() {
        let start = Instant::now();
        let mut shape = Shape::new(false);
        shape.turn(true, start);
        let back = start + Duration::from_millis(15);
        let there = shape.at(back);
        shape.turn(false, back);
        assert_eq!(shape.at(back), there);
        let later = shape.at(back + Duration::from_millis(5));
        assert!(
            later < there && later > 0.,
            "5 ms after turning back it's at {later}"
        );
        assert_eq!(shape.at(back + Duration::from_millis(400)), 0.);
        let at = back + Duration::from_millis(20);
        let going = shape.at(at);
        shape.turn(false, back + Duration::from_millis(10));
        assert_eq!(shape.at(at), going);
    }

    fn along(curve: Curve, ms: f32) -> f32 {
        curve.at(ms / 1000.).unwrap_or(1.)
    }

    #[test]
    fn folders_and_favorites_move_as_arcs_do() {
        let open = [(50., 0.38), (100., 0.69), (150., 0.91), (192., 0.996)];
        let close = [(69., 0.5), (128., 0.835), (187., 0.968), (228., 0.998)];
        let room = [
            (17., 0.095),
            (50., 0.38),
            (75., 0.57),
            (100., 0.73),
            (142., 0.88),
        ];
        let curves = [
            (Curve::Fold { open: true }, &open[..]),
            (Curve::Fold { open: false }, &close[..]),
            (Curve::Room, &room[..]),
        ];
        for (curve, arcs) in curves {
            for &(ms, arc) in arcs {
                let ours = along(curve, ms);
                assert!(
                    (ours - arc).abs() < 0.05,
                    "{ms} ms in it's {ours}, Arc's {arc}"
                );
            }
            let steps: Vec<f32> = (0..=500).map(|ms| along(curve, ms as f32)).collect();
            assert!(
                steps
                    .windows(2)
                    .all(|pair| pair[0] <= pair[1] && pair[1] <= 1.)
            );
        }
        assert_eq!(along(Curve::Fold { open: true }, 200.), 1.);
        let peek: Vec<f32> = (0..=200).map(|ms| along(Curve::Peek, ms as f32)).collect();
        assert!(
            peek.windows(2)
                .all(|pair| pair[0] <= pair[1] && pair[1] <= 1.)
        );
        assert!(peek[149] < 1. && peek[150] == 1.);
        assert!(1. - along(Curve::Fold { open: false }, 280.) < 0.01);
        assert!(1. - along(Curve::Room, 280.) < 0.01);
    }
}

pub(super) const BLANK_WINDOW: &str = "Blank Window";
pub(super) const BLANK_ICON: &str = "glyph:square";
