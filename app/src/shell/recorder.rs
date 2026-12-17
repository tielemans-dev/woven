use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{
    App, Bounds, Entity, Pixels, Point, RenderImage, SharedString, Size, TestAppContext,
    VisualTestContext, WeakEntity,
};

use crate::theme::Appearance;

use super::live_folders::LiveSource;
use super::{
    Answer, BarSpace, BarTab, Browser, DownloadAction, MediaAction, MenuBar, MenuEntry, PageReply,
    ShownPageDialog, browser::WindowButton,
};

pub(crate) fn shell_main_while_active(
    browser: Rc<dyn Browser>,
    cx: &mut TestAppContext,
) -> (Entity<super::Shell>, &mut VisualTestContext) {
    cx.add_window_view(|window, cx| {
        let mut shell = super::Shell::new(browser, cx);
        shell.window_main = window.is_window_active();
        cx.observe_window_activation(window, |shell, window, cx| {
            shell.set_window_main(window.is_window_active(), cx)
        })
        .detach();
        shell
    })
}

#[derive(Default)]
pub(super) struct Core {
    ticket: Cell<u64>,
    pub(super) deleted: RefCell<Vec<u64>>,
    pub(super) removals: RefCell<Vec<(u64, usize)>>,
}

impl Core {
    const KEPT: usize = 25;

    fn ticket(&self) -> u64 {
        self.ticket.set(self.ticket.get() + 1);
        9000 + self.ticket.get()
    }

    fn removed(&self, tabs: usize) -> u64 {
        let id = self.ticket();
        let mut removals = self.removals.borrow_mut();
        removals.push((id, tabs));
        if removals.len() > Self::KEPT {
            removals.remove(0);
        }
        id
    }
}

#[derive(Default)]
pub(crate) struct Recorder {
    pub(super) woven: Cell<bool>,
    pub(super) core: Rc<Core>,
    pub(super) keeps: RefCell<HashSet<u64>>,
    pub(super) card_pictures: RefCell<Vec<(SharedString, u64, bool)>>,
    cleared: RefCell<Vec<u64>>,
    calls: RefCell<Vec<String>>,
    pub(super) files: Rc<std::cell::Cell<bool>>,
    pub(super) detents: Cell<usize>,
    pub(super) moves: Cell<usize>,
    pub(super) drags_tabs: Cell<bool>,
    pub(super) tab_windows: RefCell<HashMap<u64, u64>>,
    pub(super) moving_tabs: RefCell<HashSet<u64>>,
    pub(super) open_windows: RefCell<Vec<super::OpenWindow>>,
    pub(super) default_browser: Cell<bool>,
    pub(super) os: Cell<Option<crate::default_browser::Os>>,
    pub(super) search_engines: RefCell<(Vec<(SharedString, SharedString)>, SharedString)>,
    pub(super) pointer: Cell<Option<Point<Pixels>>>,
    pub(super) broom: Cell<Option<super::Broom>>,
    pub(super) today_folders_from: Cell<u64>,
    pub(super) over_page_opaque: Cell<bool>,
    pub(super) mixed_splits: Cell<bool>,
    pub(super) whole_archive_only: Cell<bool>,
    pub(super) safe_start: Cell<bool>,
    pub(super) ad_blocking: Cell<bool>,
    pub(super) picks_ad_filters: Cell<bool>,
    pub(super) recent_reached: Cell<bool>,
    pub(super) updates: Cell<bool>,
    pub(super) nothing_closed: Cell<bool>,
    pub(super) checked_for_updates: Cell<usize>,
    pub(super) no_browsers: Cell<bool>,
    pub(super) history_unloaded: Cell<bool>,
    pub(super) day_starts: Cell<[f64; 4]>,
    pub(super) field_focused: Cell<bool>,
    pub(super) import: RefCell<Option<std::rc::Rc<dyn crate::import::Host>>>,
    pub(super) full_screen: Cell<bool>,
    pub(super) translucent: Cell<bool>,
    pub(super) maximized: Cell<bool>,
    pub(super) tiled: Cell<bool>,
    pub(super) no_stay_on_top: Cell<bool>,
    pub(super) kept_text: RefCell<String>,
    pub(super) keyless: RefCell<HashSet<u64>>,
    pub(super) crash_reports: Cell<Option<bool>>,
    pub(super) threads: Cell<Option<bool>>,
    pub(super) agents_found: RefCell<Option<Vec<crate::agents::Client>>>,
    pub(super) daily_count: Cell<Option<bool>>,
    pub(super) settings: RefCell<HashMap<super::Setting, bool>>,
    pub(super) archive_after: Cell<Option<f64>>,
    pub(super) option_off: Cell<bool>,
    pub(super) previews_off: Cell<bool>,
    pub(super) link_cards_off: Cell<bool>,
    link_cards_asked: Cell<u64>,
    pub(super) window_buttons: Cell<Option<super::WindowButtonGeometry>>,
    pub(super) shown: RefCell<Vec<u64>>,
    pub(super) space_agents: RefCell<HashMap<u64, SharedString>>,
    pub(super) arranged: Cell<Option<crate::boosts::Arranged>>,
    pub(super) arrange_refused: Cell<bool>,
    pub(super) live_refused: Cell<bool>,
    #[allow(clippy::type_complexity)]
    pub(super) mini_bar: RefCell<Option<(u64, crate::mini_bar::OnPress)>>,
    pub(super) foot_bar: RefCell<Option<crate::foot_bar::Bar>>,
    pub(super) menus: RefCell<Vec<Vec<(SharedString, bool)>>>,
    pub(super) menu_at: Cell<Option<Point<Pixels>>>,
    pub(super) entries: RefCell<Vec<MenuEntry>>,
    pub(super) menu_looks: RefCell<Vec<crate::menu::Look>>,
    pub(super) menus_in_reveal: RefCell<Vec<bool>>,
    pub(super) menu_bar: RefCell<MenuBar>,
    pub(super) confirming: RefCell<Option<(String, String, Box<dyn FnOnce(&mut App)>)>>,
    pub(super) window_title: RefCell<String>,
    pub(super) window_light: Cell<Option<bool>>,
    pub(super) capture_look: Cell<Option<(u64, bool)>>,
    pub(super) appearance: Cell<Option<Appearance>>,
    pub(super) lone_header: Cell<Option<bool>>,
    pub(super) desktop_picture: Cell<bool>,
    pub(super) share_services: RefCell<Vec<SharedString>>,
    pub(super) share_sheet: Cell<bool>,
    answer: RefCell<Option<Box<dyn FnOnce(Option<usize>, &mut App)>>>,
    pub(super) told: RefCell<Vec<String>>,
    pub(super) told_fields: RefCell<Vec<(String, Option<usize>)>>,
    pub(super) muted: RefCell<Vec<(u64, bool)>>,
    pub(super) told_action: RefCell<Option<Box<dyn FnOnce(Vec<String>, &mut App)>>>,
    pub(super) told_choice: RefCell<Option<(String, crate::dialog::Choice)>>,
    pub(super) dialog_busy: Cell<bool>,
    pub(super) warn_profiles: Cell<bool>,
    pub(super) keeps_spaces: Cell<bool>,
    pub(super) secure_connections: Cell<Option<bool>>,
    pub(super) refuses_secure_connections: Cell<bool>,
    pub(super) favorites_scope: Cell<super::FavoritesScope>,
    pub(super) passkeys: Cell<bool>,
    pub(super) site_controls: RefCell<Vec<(u64, crate::site_controls::Place)>>,
    pub(super) site_controls_extensions: RefCell<Vec<Vec<SharedString>>>,
    pub(super) site_controls_profiles: RefCell<Option<crate::site_controls::Profiles>>,
    pub(super) command_bars: RefCell<Vec<Option<Bounds<Pixels>>>>,
    pub(super) bar_edits: RefCell<Vec<Option<u64>>>,
    pub(super) bars_in: RefCell<Vec<Bounds<Pixels>>>,
    pub(super) spaces_menus: RefCell<Vec<Bounds<Pixels>>>,
    pub(super) searched_tabs: RefCell<Vec<Vec<u64>>>,
    pub(super) bar_open: Cell<bool>,
    pub(super) bar_waits: Cell<bool>,
    pub(super) bar_drawn: RefCell<Option<Box<dyn FnOnce(&mut App)>>>,
    pub(super) shown_now: Cell<u64>,
    pub(super) find_typing: Cell<bool>,
    pub(super) page_keys: Cell<Option<bool>>,
    pub(super) app_active: Cell<bool>,
    pub(super) notes: RefCell<Vec<(u64, Option<u64>)>>,
    pub(super) boards: RefCell<Vec<u64>>,
    pub(super) site_search_settings: Cell<usize>,
    pub(super) app_asks: RefCell<Vec<&'static str>>,
    pub(super) clear_browsing_data: Cell<usize>,
    pub(super) profile_folders: RefCell<HashMap<u64, std::path::PathBuf>>,
    pub(super) agent_history: RefCell<HashMap<u64, String>>,
    pub(super) kept_removed: RefCell<Vec<u64>>,
    pub(super) agent_answers: RefCell<HashMap<String, Vec<(String, bool)>>>,
    pub(super) hand_asks: RefCell<Vec<(Option<String>, u64, usize)>>,
    pub(super) not_to_hand: RefCell<Vec<u64>>,
    pub(super) opened_pages: RefCell<Vec<String>>,
    pub(super) copied: RefCell<Vec<String>>,
    pub(super) followed_tabs: RefCell<Vec<Vec<u64>>>,
    pub(super) tabs_shown_to_bar: RefCell<Vec<u64>>,
    pub(super) page_events: RefCell<Vec<&'static str>>,
    pub(super) page_scales: RefCell<Vec<f32>>,
    pub(super) anchors: RefCell<Vec<crate::tooltip::Anchor>>,
    pub(super) tab_switcher: RefCell<Option<crate::tab_switcher::Show>>,
    pub(super) seen: RefCell<HashMap<u64, f64>>,
    pub(super) link_frame: Cell<Option<Bounds<Pixels>>>,
    edits: RefCell<Vec<String>>,
    pub(super) lost_removals: RefCell<Vec<u64>>,
    made: Cell<u64>,
    pub(super) pinned_urls: RefCell<HashMap<u64, String>>,
    pub(super) saved_markdown: RefCell<Vec<(String, String, usize)>>,
    pub(super) names: RefCell<HashMap<u64, String>>,
    pub(super) toasts: RefCell<Vec<String>>,
    pub(super) split_closes: RefCell<Vec<u64>>,
    pub(super) undo_toasts: RefCell<Vec<String>>,
    pub(super) undo_toast: RefCell<Option<Rc<dyn Fn(&mut App)>>>,
    pub(super) undo_toasts_hidden: Cell<usize>,
    pub(super) toast_run: RefCell<Option<(&'static str, Rc<dyn Fn(&mut App)>)>>,
    pub(super) toast_share: RefCell<Option<Rc<dyn Fn(Point<Pixels>, &mut App)>>>,
    pub(super) behind: Cell<bool>,
    pub(super) edit_titles: RefCell<(Option<String>, Option<String>)>,
    pub(super) system_engine: Cell<bool>,
    pub(super) widevine: Cell<crate::widevine::Widevine>,
    pub(super) playready: Cell<super::PlayReady>,
    pub(super) pictures: RefCell<Option<(WeakEntity<super::Shell>, super::PagePicture)>>,
    pub(super) replies: RefCell<Vec<PageReply>>,
    pub(super) account: Rc<Account>,
    pub(super) sync_server: Cell<bool>,
    videos_starting: RefCell<Vec<u64>>,
    reads: RefCell<Option<WeakEntity<super::Shell>>>,
}

impl Recorder {
    pub(super) fn reads_shell(&self, shell: WeakEntity<super::Shell>) {
        *self.reads.borrow_mut() = Some(shell);
    }

    fn read_shell(&self, cx: &App) {
        if let Some(shell) = self
            .reads
            .borrow()
            .as_ref()
            .and_then(|shell| shell.upgrade())
        {
            shell.read(cx);
        }
    }

    pub(super) fn beside(other: &Recorder) -> Self {
        Recorder {
            core: other.core.clone(),
            ..Default::default()
        }
    }

    fn record(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }

    fn menu(
        &self,
        entries: Vec<MenuEntry>,
        position: Point<Pixels>,
        _: Option<usize>,
        _: bool,
        answer: Box<dyn FnOnce(Option<usize>, &mut App)>,
        _: &mut App,
    ) {
        self.menu_at.set(Some(position));
        let items = entries
            .iter()
            .map(|entry| (entry.title.clone(), entry.enabled))
            .collect();
        self.menus.borrow_mut().push(items);
        *self.entries.borrow_mut() = entries;
        *self.answer.borrow_mut() = Some(answer);
    }

    pub(super) fn choose(&self, title: &str, cx: &mut App) {
        let at = self.menus.borrow().last().and_then(|items| {
            items
                .iter()
                .position(|(each, enabled)| each.as_ref() == title && *enabled)
        });
        let answer = self
            .answer
            .borrow_mut()
            .take()
            .expect("a menu to choose from");
        answer(
            Some(at.unwrap_or_else(|| panic!("no {title} in the menu"))),
            cx,
        );
    }

    pub(super) fn dismiss(&self, cx: &mut App) {
        let answer = self.answer.borrow_mut().take().expect("a menu to close");
        answer(None, cx);
    }

    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.borrow_mut())
    }

    fn edit(&self, edit: String) {
        self.edits.borrow_mut().push(edit);
    }

    pub(super) fn take_edits(&self) -> Vec<String> {
        std::mem::take(&mut self.edits.borrow_mut())
    }

    fn make(&self) -> u64 {
        self.made.set(self.made.get() + 1);
        1000 + self.made.get()
    }
}

impl Browser for Recorder {
    fn select(&self, tab: u64, _: &mut App) {
        self.record(format!("select {tab}"))
    }

    fn close(&self, tab: u64, split: bool, _: &dyn Fn(u64) -> SharedString, _: &mut App) {
        if split {
            self.split_closes.borrow_mut().push(tab);
        }
        self.edit(format!("close {tab}"));
        self.record(format!("close {tab}"))
    }

    fn close_below(&self, tab: u64, _: &mut App) {
        self.edit(format!("close below {tab}"));
    }

    fn duplicate(&self, tab: u64, _: &mut App) -> u64 {
        self.record(format!("duplicate {tab}"));
        self.make()
    }

    fn move_to_space(&self, tab: u64, space: u64, _: &dyn Fn(u64) -> SharedString, _: &mut App) {
        self.edit(format!("space {tab} {space}"));
    }

    fn move_folder_to_space(&self, folder: u64, space: u64, _: &mut App) {
        self.edit(format!("space folder {folder} {space}"));
    }

    fn warn_moving_profiles(&self, _: &mut App) -> bool {
        self.warn_profiles.get()
    }

    fn set_pinned(&self, tab: u64, pinned: bool, _: &mut App) {
        self.edit(format!("pinned {tab} {pinned}"));
    }

    fn move_to_favorites(&self, tab: u64, index: usize, _: &mut App) {
        self.edit(format!("favorite {tab} {index}"));
        self.moves.set(self.moves.get() + 1);
    }

    fn move_split_to_favorites(&self, tab: u64, index: usize, _: &mut App) {
        self.edit(format!("favorite split {tab} {index}"));
        self.moves.set(self.moves.get() + 1);
    }

    fn move_tab(&self, tab: u64, pinned: bool, folder: u64, index: usize, _: &mut App) {
        self.edit(format!("move {tab} {pinned} {folder} {index}"));
        self.moves.set(self.moves.get() + 1);
    }

    fn open_at(
        &self,
        urls: &[String],
        pinned: bool,
        folder: u64,
        index: usize,
        _: &mut App,
    ) -> u64 {
        self.record(format!("open {} {pinned} {folder} {index}", urls.join(" ")));
        Default::default()
    }

    fn open_behind(&self, urls: &[String], pinned: bool, folder: u64, index: usize, _: &mut App) {
        self.record(format!(
            "open behind {} {pinned} {folder} {index}",
            urls.join(" ")
        ));
    }

    fn create_folder(&self, space: u64, name: &str, folder: u64, index: usize, _: &mut App) -> u64 {
        let made = self.make();
        self.edit(format!("folder {made} {space} {name} {folder} {index}"));
        made
    }

    fn create_today_folder(&self, space: u64, name: &str, tabs: &[u64], _: &mut App) -> u64 {
        let made = self.make();
        self.edit(format!("today folder {made} {space} {name} {tabs:?}"));
        made
    }

    fn rename_folder(&self, folder: u64, name: &str, _: &mut App) {
        self.edit(format!("rename folder {folder} {name}"));
    }

    fn set_folder_icon(&self, folder: u64, icon: &str, _: &mut App) {
        self.edit(format!("folder icon {folder} {icon}"));
    }

    fn duplicate_folder(&self, folder: u64, _: &mut App) -> u64 {
        let made = self.make();
        self.edit(format!("duplicate folder {folder} {made}"));
        made
    }

    fn set_folder_open(&self, folder: u64, open: bool, _: &mut App) {
        self.record(format!("folder open {folder} {open}"))
    }

    fn toggle_full_screen(&self, _: &mut App) {
        self.record("toggle full screen".into())
    }

    fn set_pinned_open(&self, space: u64, open: bool, _: &mut App) {
        self.record(format!("pinned open {space} {open}"))
    }

    fn battery_saver_off_for_now(&self, _: &mut App) {
        self.record("battery saver off for now".into())
    }

    fn move_folder(&self, folder: u64, to: u64, index: usize, _: &mut App) {
        self.edit(format!("move folder {folder} {to} {index}"));
        self.moves.set(self.moves.get() + 1);
    }

    fn move_folder_to_today(&self, folder: u64, index: usize, _: &mut App) {
        self.edit(format!("today folder {folder} {index}"));
        self.moves.set(self.moves.get() + 1);
    }

    fn delete_folder(&self, folder: u64, _: &mut App) {
        self.edit(format!("delete folder {folder}"));
    }

    fn create_live_folder(&self, space: u64, source: LiveSource, name: &str, _: &mut App) -> u64 {
        if self.live_refused.get() {
            return 0;
        }
        let made = self.make();
        self.edit(format!("live folder {made} {space} {source:?} {name}"));
        made
    }

    fn end_live_folder(&self, folder: u64, _: &mut App) {
        self.edit(format!("end live folder {folder}"));
    }

    fn fetch_live_folder(&self, folder: u64, source: LiveSource, refresh: bool, _: &mut App) {
        self.record(format!(
            "fetch live folder {folder} {source:?} refresh {refresh}"
        ));
    }

    fn separate(&self, tab: u64, _: &mut App) {
        self.edit(format!("separate {tab}"));
    }

    fn move_in_split(&self, tab: u64, index: usize, _: &mut App) {
        self.record(format!("split move {tab} {index}"));
    }

    fn supports_mixed_splits(&self) -> bool {
        self.mixed_splits.get()
    }

    fn set_split_layout(&self, tab: u64, layout: &str, _: &mut App) {
        self.record(format!("split layout {tab} {layout}"));
    }

    fn set_split_stacked(&self, tab: u64, stacked: bool, _: &mut App) {
        self.record(format!("split stacked {tab} {stacked}"))
    }

    fn set_split_name(&self, tab: u64, name: &str, _: &mut App) {
        self.edit(format!("split name {tab} {name}"))
    }

    fn set_split_icon(&self, tab: u64, icon: &str, _: &mut App) {
        self.edit(format!("split icon {tab} {icon}"))
    }

    fn set_split_shares(&self, tab: u64, shares: Option<&[f64]>, _: &mut App) {
        self.page_events.borrow_mut().push("shares");
        let shares = shares.map_or_else(
            || "even".to_string(),
            |shares| {
                shares
                    .iter()
                    .map(f64::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            },
        );
        self.record(format!("split shares {tab} {shares}"))
    }

    fn set_split_expanded(&self, tab: u64, expanded: bool, _: &mut App) {
        self.record(format!("split expanded {tab} {expanded}"))
    }

    fn split_with(&self, tab: u64, with: u64, left: bool, _: &mut App) {
        self.edit(format!("split {tab} {with} {left}"));
    }

    fn open_split_at(&self, url: &str, with: u64, left: bool, stacked: bool, _: &mut App) {
        self.record(format!("open split {url} {with} {left} {stacked}"))
    }

    fn show_drop_targets(&self, _: bool, _: &mut App) {}

    fn pointer(&self, _: &mut App) -> Option<Point<Pixels>> {
        self.pointer.get()
    }

    fn over_page_blends(&self) -> bool {
        !self.over_page_opaque.get()
    }

    fn back_to_pinned_url(&self, tab: u64, _: &mut App) {
        self.record(format!("back to pinned url {tab}"))
    }

    fn follow(&self, tab: u64, url: &str, _: &mut App) {
        self.record(format!("follow {tab} {url}"))
    }

    fn recent_reached(&self) -> bool {
        self.recent_reached.get()
    }

    fn fetch_recent(&self, tab: u64, _: &mut App) {
        self.record(format!("fetch recent {tab}"))
    }

    fn set_muted(&self, tab: u64, muted: bool, _: &mut App) {
        self.muted.borrow_mut().push((tab, muted));
    }

    fn share_instead(&self, tab: u64, _: &mut App) {
        self.record(format!("share instead {tab}"));
    }

    fn media(&self, tab: u64, action: MediaAction, _: &mut App) {
        self.record(format!("media {tab} {action:?}"));
    }

    fn show_video(&self, tab: u64, frame: Option<Bounds<Pixels>>, radius: f32, _: &mut App) {
        match frame {
            Some(at) => self.record(format!(
                "show video {tab} at {} {} {} {} round {radius}",
                f32::from(at.origin.x),
                f32::from(at.origin.y),
                f32::from(at.size.width),
                f32::from(at.size.height)
            )),
            None => self.record(format!("show video {tab} none")),
        }
    }

    fn set_volume(&self, tab: u64, volume: f32, _: &mut App) {
        self.record(format!("volume {tab} {volume:.2}"));
    }

    fn cast(&self, tab: u64, _: &mut App) {
        self.record(format!("cast {tab}"));
    }

    fn cast_close(&self, _: &mut App) {
        self.record("cast close".to_owned());
    }

    fn cast_to(&self, tab: u64, id: SharedString, _: &mut App) {
        self.record(format!("cast to {tab} {id}"));
    }

    fn choose_device(&self, tab: u64, id: SharedString, _: &mut App) {
        self.record(format!("choose device {tab} {id}"));
    }

    fn cancel_chooser(&self, tab: u64, _: &mut App) {
        self.record(format!("cancel chooser {tab}"));
    }

    fn scan_devices(&self, tab: u64, _: &mut App) {
        self.record(format!("scan devices {tab}"));
    }

    fn device_settings(&self, tab: u64, _: &mut App) {
        self.record(format!("device settings {tab}"));
    }

    fn pair(&self, tab: u64, pin: Option<SharedString>, _: &mut App) {
        match pin {
            Some(pin) => self.record(format!("pair {tab} {pin}")),
            None => self.record(format!("pair {tab}")),
        }
    }

    fn cancel_pair(&self, tab: u64, _: &mut App) {
        self.record(format!("cancel pair {tab}"));
    }

    fn clear(&self, _: &mut App) -> u64 {
        let id = self.core.ticket();
        self.edit(format!("clear as {id}"));
        self.record("clear".into());
        let mut cleared = self.cleared.borrow_mut();
        cleared.push(id);
        if cleared.len() > 10 {
            cleared.remove(0);
        }
        id
    }

    fn undo_clear(&self, clear: u64, _: &mut App) -> usize {
        let mut cleared = self.cleared.borrow_mut();
        let Some(at) = cleared.iter().position(|&each| each == clear) else {
            return 0;
        };
        cleared.remove(at);
        self.edit(format!("undo clear {clear}"));
        self.record("undo clear".into());
        1
    }

    fn undo_delete_space(&self, space: u64, _: &mut App) -> bool {
        let mut deleted = self.core.deleted.borrow_mut();
        let Some(at) = deleted.iter().position(|&each| each == space) else {
            return false;
        };
        deleted.remove(at);
        self.edit(format!("undo delete space {space}"));
        true
    }

    fn reopen_closed_tab(&self, _: &mut App) {
        self.record("reopen closed tab".into());
    }

    fn reopens_closed(&self) -> bool {
        !self.nothing_closed.get()
    }

    fn open_preview(
        &self,
        over: u64,
        url: SharedString,
        link: Point<Pixels>,
        _: (Bounds<Pixels>, f32),
        _: &mut App,
    ) {
        let (x, y) = (f32::from(link.x), f32::from(link.y));
        self.record(format!("open preview over {over} {url} from {x},{y}"));
    }

    fn open_archived_preview(
        &self,
        over: u64,
        archived: u64,
        url: SharedString,
        _: Point<Pixels>,
        _: (Bounds<Pixels>, f32),
        _: &mut App,
    ) {
        self.record(format!(
            "open archived {archived} in preview over {over} {url}"
        ));
    }

    fn link_previews(&self) -> bool {
        !self.previews_off.get()
    }

    fn broom(&self) -> Option<super::Broom> {
        self.broom.get()
    }

    fn start_broom(&self, cx: &mut App) {
        self.read_shell(cx);
        self.record("start broom".into())
    }

    fn make_today_folders(
        &self,
        space: u64,
        new: &[(String, Vec<u64>)],
        joins: &[(u64, Vec<u64>)],
        _: &mut App,
    ) -> Option<Vec<u64>> {
        let from = self.today_folders_from.get();
        for (name, tabs) in new {
            self.edit(format!("today folder {name} in {space} of {tabs:?}"));
        }
        for (folder, tabs) in joins {
            self.edit(format!("join {tabs:?} to today folder {folder}"));
        }
        (from != 0).then(|| (from..).take(new.len()).collect())
    }

    fn unsort_today(&self, space: u64, made: &[u64], joined: &[u64], rows: &[u64], _: &mut App) {
        self.edit(format!(
            "unsort {space} made {made:?} joined {joined:?} rows {rows:?}"
        ));
    }

    fn link_cards(&self) -> bool {
        !self.link_cards_off.get()
    }

    fn link_card(&self, tab: u64) -> u64 {
        self.record(format!("link card {tab}"));
        self.link_cards_asked.set(self.link_cards_asked.get() + 1);
        self.link_cards_asked.get()
    }

    fn close_preview(&self, over: u64, _: &mut App) -> bool {
        self.record(format!("close preview over {over}"));
        true
    }

    fn reopen_tab(&self, closed: u64, _: &mut App) -> u64 {
        let made = self.make();
        self.edit(format!("reopen {closed} as {made}"));
        made
    }

    fn pinned_url(&self, tab: u64) -> String {
        self.pinned_urls
            .borrow()
            .get(&tab)
            .cloned()
            .unwrap_or_default()
    }

    fn set_pinned_url(&self, tab: u64, url: &str, _: &mut App) {
        self.edit(format!("pinned url {tab} {url}"));
        self.pinned_urls.borrow_mut().insert(tab, url.to_string());
    }

    fn typed_url(&self, text: &str) -> Option<String> {
        Some(match text.contains('.') {
            true if text.contains("://") => text.to_string(),
            true => format!("https://{text}/"),
            false => format!("https://search.test/?q={text}"),
        })
    }

    fn tab_name(&self, tab: u64) -> String {
        self.names.borrow().get(&tab).cloned().unwrap_or_default()
    }

    fn undo_archive_remove(&self, removal: u64, _: &mut App) -> usize {
        let mut removals = self.core.removals.borrow_mut();
        let Some(at) = removals.iter().position(|&(id, _)| id == removal) else {
            return 0;
        };
        self.edit(format!("undo archive remove {removal}"));
        removals.remove(at).1
    }

    fn undo_remove_suggestion(&self, removal: u64, _: &mut App) -> bool {
        let kept = !self.lost_removals.borrow().contains(&removal);
        if kept {
            self.edit(format!("put back removal {removal}"));
        }
        kept
    }

    fn redo_remove_suggestion(&self, removal: u64, _: &mut App) -> bool {
        let kept = !self.lost_removals.borrow().contains(&removal);
        if kept {
            self.edit(format!("remove again removal {removal}"));
        }
        kept
    }

    fn restore_archived(&self, archived: u64, _: &mut App) {
        self.record(format!("restore archived {archived}"))
    }

    fn remove_archived(&self, archived: u64, _: &mut App) -> u64 {
        let id = self.core.removed(1);
        self.edit(format!("archive remove {archived} as {id}"));
        id
    }

    fn clear_profile_archive(&self, profile: u64, _: &mut App) -> Option<u64> {
        if self.whole_archive_only.get() {
            return None;
        }
        let id = self.core.removed(2);
        self.edit(format!("archive clear {profile} as {id}"));
        Some(id)
    }

    fn list_history(
        &self,
        profile: u64,
        request: u64,
        before: i64,
        text: &str,
        max: usize,
        _: &mut App,
    ) -> bool {
        self.record(format!(
            "list history {profile} {request} {before} {text:?} {max}"
        ));
        !self.history_unloaded.get()
    }

    fn remove_history(&self, profile: u64, url: &str, begin: i64, end: i64, _: &mut App) -> u64 {
        if self.history_unloaded.get() {
            return 0;
        }
        let id = self.core.ticket();
        self.edit(format!(
            "remove history {profile} {url} {begin} {end} as {id}"
        ));
        id
    }

    fn clear_history(&self, profile: u64, begin: i64, end: i64, _: &mut App) -> u64 {
        if self.history_unloaded.get() {
            return 0;
        }
        let id = self.core.ticket();
        self.edit(format!("clear history {profile} {begin} {end} as {id}"));
        id
    }

    fn act_on_download(&self, id: u64, action: DownloadAction, _: &mut App) {
        self.record(format!("act on download {id} {action:?}"));
    }

    fn clear_downloads(&self, private: Option<u64>, _: &mut App) {
        self.record(format!("clear downloads {private:?}"));
    }

    fn download_icon(&self, _: u64, _: &mut App) {}

    fn file_preview(&self, download: u64, _: &str, _: &mut App) {
        self.record(format!("file preview {download}"))
    }

    fn open_video(&self, id: u64, _: &str, side: u32, _: &mut App) -> bool {
        self.record(format!("open video {id} {side}"));
        self.videos_starting.borrow_mut().push(id);
        true
    }

    fn video_frame(&self, id: u64, _: &mut App) -> Option<Arc<RenderImage>> {
        let mut starting = self.videos_starting.borrow_mut();
        let at = starting.iter().position(|&each| each == id)?;
        starting.remove(at);
        let pixel = image::RgbaImage::from_raw(1, 1, vec![0; 4])?;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixel)])))
    }

    fn close_video(&self, id: u64, _: &mut App) {
        self.record(format!("close video {id}"))
    }

    fn list_captures(&self, _: &mut App) {
        self.record("list captures".into())
    }

    fn trash(&self, path: &str, _: &mut App) -> bool {
        self.record(format!("trash {path}"));
        true
    }

    fn drag_file(&self, path: &str, _: &mut App) -> bool {
        self.record(format!("drag file {path}"));
        true
    }

    fn page_favicon(&self, _: &str, _: &mut App) {}

    fn url_site(&self, url: &str) -> Option<String> {
        crate::sort_by_site::made_up_site(url)
    }

    fn day_starts(&self) -> [f64; 4] {
        self.day_starts.get()
    }

    fn last_seen(&self, tab: u64) -> f64 {
        self.seen.borrow().get(&tab).copied().unwrap_or_default()
    }

    fn go_back(&self, tab: u64, _: &mut App) {
        self.record(format!("back {tab}"))
    }

    fn go_forward(&self, tab: u64, _: &mut App) {
        self.record(format!("forward {tab}"))
    }

    fn tab_history(&self, tab: u64, forward: bool, _: &mut App) {
        self.record(format!(
            "history {tab} {}",
            if forward { "forward" } else { "back" }
        ))
    }

    fn go_to_history(&self, tab: u64, offset: i32, _: &mut App) {
        self.record(format!("go to {offset} in {tab}"))
    }

    fn open_history(&self, tab: u64, offset: i32, _: &mut App) {
        self.record(format!("open {offset} of {tab} in the background"))
    }

    fn reload(&self, tab: u64, bypass_cache: bool, _: &mut App) {
        self.record(format!(
            "reload {tab}{}",
            if bypass_cache { " bypassing cache" } else { "" }
        ))
    }

    fn clear_site(&self, tab: u64, cookies: bool, _: &mut App) {
        let kind = if cookies { "cookies" } else { "cache" };
        self.record(format!("clear site {kind} {tab}"))
    }

    fn clear_site_data(&self, tab: u64, _: &mut App) {
        self.record(format!("clear site data {tab}"))
    }

    fn set_developer_mode(&self, tab: u64, on: bool, _: &mut App) {
        self.record(format!("developer mode {tab} {on}"))
    }

    fn answer_permission(&self, tab: u64, answer: Answer, _: &mut App) {
        self.record(format!("answer {tab} {answer:?}"))
    }

    fn open_elsewhere(&self, url: &str, _: &mut App) {
        self.record(format!("open elsewhere {url}"))
    }

    fn can_use_system_engine(&self) -> bool {
        self.system_engine.get()
    }

    fn playready_needs(&self) -> super::PlayReady {
        self.playready.get()
    }

    fn close_media_note(&self, tab: u64, _: &mut App) {
        self.record(format!("close media note {tab}"));
    }

    fn use_system_engine(&self, tab: u64, _: &mut App) {
        self.record(format!("system engine {tab}"))
    }

    fn leave_system_engine(&self, tab: u64, _: &mut App) {
        self.record(format!("system engine {tab} off"))
    }

    fn widevine(&self) -> crate::widevine::Widevine {
        self.widevine.get()
    }

    fn download_widevine(&self, _: &mut App) {
        self.record("download widevine".into())
    }

    fn restart(&self, _: &mut App) {
        self.record("restart".into())
    }

    fn safe_start(&self) -> bool {
        self.safe_start.get()
    }

    fn ad_blocking(&self) -> bool {
        self.ad_blocking.get()
    }

    fn picks_ad_filters(&self) -> bool {
        self.picks_ad_filters.get()
    }

    fn add_ad_filter(&self, profile: u64, site: &str, selector: &str, _: &mut App) {
        self.record(format!("ad filter {profile} {site}##{selector}"))
    }

    fn show_page_dialog(&self, shown: Option<ShownPageDialog>, _: &mut App) {
        match shown {
            Some((tab, dialog, _, rests)) => {
                let rests = if rests { " at rest" } else { "" };
                self.record(format!("page dialog {tab} {}{rests}", dialog.id))
            }
            None => self.record("page dialog none".into()),
        }
    }

    fn show_offer(&self, tab: u64) {
        self.record(format!("show offer {tab}"))
    }

    fn translation_target(&self) -> Option<SharedString> {
        Some("en".into())
    }

    fn reads_language(&self, language: &str) -> bool {
        matches!(language, "en" | "nl")
    }

    fn language_name(&self, language: &str) -> SharedString {
        match language {
            "es" => "Spanish".into(),
            "en" => "English".into(),
            "nl" => "Dutch".into(),
            other => SharedString::from(other.to_owned()),
        }
    }

    fn keep_always_translated(&self, languages: &[SharedString], _: &mut App) {
        let languages: Vec<&str> = languages.iter().map(AsRef::as_ref).collect();
        self.record(format!("always translated {}", languages.join(",")))
    }

    fn translate(&self, tab: u64, from: &str, to: &str, _: &mut App) {
        self.record(format!("translate {tab} {from} {to}"))
    }

    fn use_original(&self, tab: u64, _: &mut App) {
        self.record(format!("use original {tab}"))
    }

    fn translation_settings(&self, _: &mut App) {
        self.record("translation settings".into())
    }

    fn answer_page_dialog(&self, tab: u64, id: u64, reply: PageReply, _: &mut App) {
        self.record(format!("answer dialog {tab} {id} {reply:?}"));
        self.replies.borrow_mut().push(reply);
    }

    fn stop(&self, _: u64, _: &mut App) {}

    fn zoom(&self, _: u64, _: i32, _: &mut App) {}

    fn view_source(&self, _: u64, _: &mut App) {}

    fn save_page(&self, _: u64, _: &mut App) {}

    fn save_markdown(&self, name: &str, markdown: String, links: usize, _: &mut App) {
        self.saved_markdown
            .borrow_mut()
            .push((name.to_string(), markdown, links));
    }

    fn close_page_menu(&self, tab: u64, command: Option<i32>, _: &mut App) {
        match command {
            Some(command) => self.record(format!("page menu {tab} runs {command}")),
            None => self.record(format!("page menu {tab} closes")),
        }
    }

    fn print(&self, _: u64, _: &mut App) {}

    fn devtools(&self, tab: u64, what: i32, _: &mut App) {
        self.record(format!("devtools {tab} {what}"));
    }

    fn task_manager(&self, _: &mut App) {}

    fn start_trace(&self) -> bool {
        self.record("start trace".into());
        true
    }

    fn stop_trace(&self) {
        self.record("stop trace".into());
    }

    fn trace_note(&self, stop: Option<Rc<dyn Fn(&mut App)>>, _: &mut App) {
        self.record(format!(
            "trace note {}",
            if stop.is_some() { "shown" } else { "hidden" }
        ));
    }

    fn set_menus(&self, bar: &MenuBar, _: &mut App) {
        *self.menu_bar.borrow_mut() = bar.clone();
    }

    fn set_window_title(&self, title: &str, _: &mut App) {
        *self.window_title.borrow_mut() = title.to_string();
    }

    fn set_edit_titles(&self, undo: Option<&str>, redo: Option<&str>, _: &mut App) {
        *self.edit_titles.borrow_mut() = (undo.map(Into::into), redo.map(Into::into));
    }

    fn run_extension(&self, id: &str, from: Bounds<Pixels>, _: &mut App) -> bool {
        let (origin, size) = (from.origin, from.size);
        self.record(format!(
            "run extension {id} from {} {} {} {}",
            f32::from(origin.x),
            f32::from(origin.y),
            f32::from(size.width),
            f32::from(size.height)
        ));
        Default::default()
    }

    fn run_extension_command(&self, _: &str, _: &str, _: &mut App) -> bool {
        Default::default()
    }

    fn set_extension_pinned(&self, profile: u64, id: &str, pinned: bool, _: &mut App) {
        self.record(format!("pin {profile} {id} {pinned}"));
    }

    fn remove_extension(&self, _: u64, _: &str, _: &mut App) -> bool {
        Default::default()
    }

    fn turn_on_extension(&self, profile: u64, id: &str, _: &mut App) -> bool {
        self.record(format!("turn on {profile} {id}"));
        true
    }

    fn extension_crash_told(&self, profile: u64, id: &str, _: &mut App) {
        self.record(format!("crash told {profile} {id}"));
    }

    fn open_extension_options(&self, _: &str, _: &mut App) {}

    fn manage_extensions(&self, _: Option<&str>, _: &mut App) {}

    fn add_extension(&self, _: &mut App) {}

    fn lay_out_side_panel(&self, _: Bounds<Pixels>, _: &mut App) {}

    fn close_side_panel(&self, _: &mut App) {}

    fn has_side_panel(&self, _: &str) -> bool {
        false
    }

    fn toggle_side_panel(&self, _: &str, _: &mut App) {}

    fn set_side_panel_width(&self, _: f32, _: &mut App) {}

    fn view_history(&self, _: &mut App) {}
    fn new_note(&self, space: u64, beside: Option<u64>, _: &mut App) {
        self.notes.borrow_mut().push((space, beside));
    }

    fn new_board(
        &self,
        space: u64,
        _: String,
        capture: Option<Vec<u8>>,
        opened: Box<dyn FnOnce(u64, &mut App)>,
        cx: &mut App,
    ) {
        let tab = 900 + self.boards.borrow().len() as u64;
        self.boards.borrow_mut().push(space);
        if capture.is_some() {
            self.calls
                .borrow_mut()
                .push(format!("new board {space} with a capture"));
        }
        cx.defer(move |cx| opened(tab, cx));
    }

    fn open_page(&self, url: &str, _: &mut App) {
        self.opened_pages.borrow_mut().push(url.to_owned());
    }

    fn site_search_settings(&self, _: &mut App) {
        self.site_search_settings
            .set(self.site_search_settings.get() + 1);
    }

    fn clear_browsing_data(&self, _: &mut App) {
        self.clear_browsing_data
            .set(self.clear_browsing_data.get() + 1);
    }

    fn profile_folder(&self, profile: u64) -> Option<std::path::PathBuf> {
        self.profile_folders.borrow().get(&profile).cloned()
    }

    fn show_boosts(&self, changes: Vec<crate::boosts::Change>, _: &mut App) {
        use crate::boosts::Shows;
        for change in changes {
            let (profile, site) = (change.profile, change.site);
            match change.shows {
                Shows::Css(css) => {
                    self.record(format!("boost {profile} {site}: {}", css.trim_end()))
                }
                Shows::Arrangement(bytes) => {
                    let state = self.set_arrangement(profile, &site, &bytes);
                    if !bytes.is_empty() {
                        crate::boosts::with(|boosts| boosts.set_arranged(profile, &site, state));
                    }
                }
            }
        }
    }

    fn zap(&self, tab: u64, on: bool, _: &mut App) {
        self.record(format!("zap {tab} {on}"))
    }

    fn arrange(&self, tab: u64, look: Option<&crate::boosts::arrange::Look>, _: &mut App) -> bool {
        self.record(format!("arrange {tab} {}", look.is_some()));
        look.is_some() && !self.arrange_refused.get()
    }

    fn arrange_do(&self, tab: u64, ask: crate::boosts::arrange::Ask, _: &mut App) {
        self.record(format!("arrange {tab} {ask:?}"))
    }

    fn show_mini_bar(
        &self,
        shown: Option<(crate::mini_bar::Shown, crate::mini_bar::OnPress)>,
        _: &mut App,
    ) {
        let Some((shown, on_press)) = shown else {
            self.mini_bar.replace(None);
            return self.record("mini bar none".into());
        };
        let labels = crate::mini_bar::buttons(&shown).into_iter();
        let labels: Vec<_> = labels.map(|(_, _, label)| label).collect();
        let at = shown.selection.origin;
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.record(format!(
            "mini bar {} at {x},{y}: {}",
            shown.tab,
            labels.join(", ")
        ));
        self.mini_bar.replace(Some((shown.tab, on_press)));
    }

    fn show_foot_bar(
        &self,
        bar: Option<(Bounds<Pixels>, Size<Pixels>, crate::foot_bar::Bar)>,
        _: &mut App,
    ) {
        let Some((_, _, bar)) = bar else {
            self.foot_bar.replace(None);
            return self.record("foot bar none".into());
        };
        let buttons: Vec<_> = bar.buttons.iter().map(|button| &*button.label).collect();
        self.record(format!("foot bar {}: {}", bar.words, buttons.join(", ")));
        self.foot_bar.replace(Some(bar));
    }

    fn set_arrangement(&self, profile: u64, site: &str, bytes: &str) -> crate::boosts::Arranged {
        let changes = crate::boosts::arrange::read(bytes).map_or(0, |changes| changes.len());
        self.record(format!("arrangement {profile} {site}: {changes} changes"));
        self.arranged.get().unwrap_or(crate::boosts::Arranged::On)
    }

    fn keep_arrangement(&self, profile: u64, site: &str, bytes: &str) -> bool {
        let changes = crate::boosts::arrange::read(bytes).map_or(0, |changes| changes.len());
        self.record(format!(
            "keep arrangement {profile} {site}: {changes} changes"
        ));
        true
    }

    fn edit_file(&self, path: &std::path::Path, _: &mut App) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.record(format!("edit {name}"))
    }

    fn show_file(&self, path: &std::path::Path, _: &mut App) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.record(format!("show {name}"))
    }

    fn agent_history(&self, profile: u64) -> String {
        self.agent_history
            .borrow()
            .get(&profile)
            .cloned()
            .unwrap_or_default()
    }

    fn set_agent_history(&self, profile: u64, text: &str) {
        self.agent_history
            .borrow_mut()
            .insert(profile, text.to_string());
    }

    fn remove_kept_threads(&self, profile: u64, _: &mut App) {
        self.kept_removed.borrow_mut().push(profile);
    }

    fn agent_answers(&self, key: &str, _: &App) -> Vec<(String, bool)> {
        self.agent_answers
            .borrow()
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    fn tabs_to_hand(&self, agent: Option<&str>, space: u64, tabs: &[u64], _: &App) -> Vec<u64> {
        let asked = (agent.map(str::to_string), space, tabs.len());
        self.hand_asks.borrow_mut().push(asked);
        let refused = self.not_to_hand.borrow();
        (tabs.iter().copied())
            .filter(|tab| !refused.contains(tab))
            .collect()
    }

    fn revoke_agent_answer(&self, key: &str, site: &str, _: &mut App) {
        if let Some(answers) = self.agent_answers.borrow_mut().get_mut(key) {
            answers.retain(|(each, _)| each != site);
        }
    }

    fn close_other_window(&self, _: &mut App) -> bool {
        Default::default()
    }

    fn show_space(&self, space: u64, _: &mut App) {
        self.shown.borrow_mut().push(space);
    }

    fn space_tab(&self, _: u64) -> u64 {
        Default::default()
    }

    fn space_agent(&self, space: u64) -> SharedString {
        self.space_agents
            .borrow()
            .get(&space)
            .cloned()
            .unwrap_or_default()
    }

    fn create_space(&self, name: &str, _: u64, after: u64, _: &mut App) -> u64 {
        self.record(format!("create space {name} after {after}"));
        7
    }

    fn rename_space(&self, space: u64, name: &str, _: &mut App) {
        self.edit(format!("rename space {space} {name}"));
    }

    fn rename_tab(&self, tab: u64, name: &str, _: &mut App) {
        self.edit(format!("rename tab {tab} {name}"));
        self.names.borrow_mut().insert(tab, name.into());
    }

    fn set_icon(&self, tab: u64, icon: &str, _: &mut App) {
        self.edit(format!("icon {tab} {icon}"));
    }

    fn restore_sidebar(&self, time: u64, _: &mut App) {
        self.record(format!("restore sidebar {time}"));
    }

    fn delete_space(&self, space: u64, _: &mut App) -> bool {
        self.edit(format!("delete space {space}"));
        let mut deleted = self.core.deleted.borrow_mut();
        deleted.push(space);
        if deleted.len() > Core::KEPT {
            deleted.remove(0);
        }
        true
    }

    fn move_space(&self, space: u64, after: u64, _: &mut App) {
        self.edit(format!("move space {space} after {after}"));
    }

    fn set_space_color(&self, space: u64, color: Option<u32>, _: &mut App) {
        self.edit(format!("color {space} {color:?}"));
        let color = color.map_or("none".to_string(), |color| format!("{color:06x}"));
        self.record(format!("space color {space} {color}"))
    }

    fn set_space_icon(&self, space: u64, icon: &str, _: &mut App) {
        self.edit(format!("space icon {space} {icon}"));
    }

    fn set_space_theme(&self, space: u64, theme: &str, _: &mut App) {
        let theme = if theme.is_empty() { "none" } else { theme };
        self.edit(format!("theme {space} {theme}"));
        self.record(format!("space theme {space} {theme}"))
    }

    fn set_space_profile(&self, space: u64, profile: u64, _: &mut App) -> bool {
        if self.keeps_spaces.get() {
            return false;
        }
        self.edit(format!("space {space} profile {profile}"));
        true
    }

    fn create_profile(&self, name: &str, _: &mut App) -> u64 {
        self.edit(format!("create profile {name}"));
        9
    }

    fn rename_profile(&self, profile: u64, name: &str, _: &mut App) {
        self.edit(format!("rename profile {profile} {name}"));
    }

    fn account_host(&self) -> Option<Rc<dyn crate::account::Host>> {
        let account: Rc<dyn crate::account::Host> = self.account.clone();
        self.sync_server.get().then_some(account)
    }

    fn import_host(&self) -> std::rc::Rc<dyn crate::import::Host> {
        if let Some(host) = self.import.borrow().clone() {
            return host;
        }
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/src/import/fixture");
        let home = if self.no_browsers.get() {
            "/nonexistent"
        } else {
            fixture
        };
        let os = crate::import::sources::Os::Mac;
        let roots = crate::import::sources::Roots::under(std::path::Path::new(home), os);
        std::rc::Rc::new(crate::import::Detached(roots))
    }

    fn delete_profile(&self, profile: u64, _: &mut App) {
        self.edit(format!("delete profile {profile}"));
    }

    fn secure_connections(&self, _: u64) -> Option<bool> {
        self.secure_connections.get()
    }

    fn set_secure_connections(&self, _: u64, on: bool, _: &mut App) -> bool {
        self.record(format!("secure connections {on}"));
        let refused =
            self.refuses_secure_connections.get() || self.secure_connections.get().is_none();
        if !refused {
            self.secure_connections.set(Some(on));
        }
        !refused
    }

    fn favorites_scope(&self, _: &mut App) -> super::FavoritesScope {
        self.favorites_scope.get()
    }

    fn keeps_passkeys(&self) -> bool {
        self.passkeys.get()
    }

    fn context_menu(
        &self,
        entries: Vec<MenuEntry>,
        position: Point<Pixels>,
        in_reveal: bool,
        look: crate::menu::Look,
        answer: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    ) {
        self.menu_looks.borrow_mut().push(look);
        self.menus_in_reveal.borrow_mut().push(in_reveal);
        self.menu(entries, position, None, in_reveal, answer, cx);
    }

    fn confirm(
        &self,
        message: String,
        detail: String,
        _: &'static str,
        confirmed: Box<dyn FnOnce(&mut App)>,
        _: &mut App,
    ) {
        *self.confirming.borrow_mut() = Some((message, detail, confirmed));
    }

    fn tell(
        &self,
        question: crate::dialog::Question,
        confirmed: Box<dyn FnOnce(Vec<String>, &mut App)>,
        _: &mut App,
    ) -> bool {
        if self.dialog_busy.get() {
            return false;
        }
        let also = question
            .also
            .as_ref()
            .map_or("", |(title, _)| title.as_ref());
        *self.told_choice.borrow_mut() = question
            .choice
            .map(|choice| (question.detail.to_string(), choice));
        *self.told_fields.borrow_mut() = (question.fields.iter())
            .map(|field| (field.text.to_string(), field.rows))
            .collect();
        let (message, action, cancel) = (question.message, question.action, question.cancel);
        self.told
            .borrow_mut()
            .push(format!("{message}: {action} / {cancel} / {also}"));
        *self.told_action.borrow_mut() = Some(confirmed);
        true
    }

    fn focus_ui(&self, _: &mut App) {
        if self.page_keys.get().is_some() {
            self.page_keys.set(Some(false));
        }
        self.record("focus ui".into())
    }

    fn hold_keyboard_for_page(&self, _: &mut App) {
        self.record("hold keyboard for page".into())
    }

    fn focus_page(&self, _: &mut App) {
        if self.page_keys.get().is_some() {
            self.page_keys.set(Some(true));
        }
        self.record("focus page".into())
    }

    fn focus_page_end(&self, last: bool, _: &mut App) {
        self.record(format!(
            "focus page {}",
            if last { "last" } else { "first" }
        ))
    }

    fn lay_out_page(&self, _: Bounds<Pixels>, _: f32, _: &mut App) {
        self.page_events.borrow_mut().push("layout");
    }

    fn set_agent_page_size(&self, size: Size<Pixels>, _: &mut App) {
        self.record(format!(
            "agent page size {}x{}",
            f32::from(size.width),
            f32::from(size.height)
        ))
    }

    fn set_focus_color(&self, _: u32, _: &mut App) {}

    fn set_page_color(&self, _: u32, _: &mut App) {}

    fn set_window_light(&self, light: bool, _: &mut App) {
        self.window_light.set(Some(light));
    }

    fn capture_look(&self, tab: u64, look: crate::menu::Look, _: &mut App) {
        self.capture_look.set(Some((tab, look.light)));
    }

    fn set_appearance(&self, appearance: Appearance, _: &mut App) {
        self.appearance.set(Some(appearance));
    }

    fn keep_lone_header(&self, kept: bool, _: &mut App) {
        self.lone_header.set(Some(kept));
    }

    fn page_moving(&self, moving: bool, _: &mut App) {
        self.page_events
            .borrow_mut()
            .push(if moving { "moving" } else { "still" });
    }

    fn set_page_scale(&self, scale: f32, _: &mut App) {
        self.page_scales.borrow_mut().push(scale);
    }

    fn set_pane_corner(&self, _: f32, _: f32, _: f32, _: &mut App) {}

    fn show_window_buttons(&self, _: bool, _: &mut App) {}

    fn set_sidebar_right(&self, right: bool, _: &mut App) {
        self.record(format!("sidebar right {right}"))
    }

    fn little_drawn(&self, _: &mut App) {
        self.record("little drawn".into());
    }

    fn window_button_geometry(&self, _: &mut App) -> Option<super::WindowButtonGeometry> {
        self.window_buttons.get()
    }

    fn set_on_top(&self, on: bool, _: &mut App) {
        self.record(format!("on top {on}"))
    }

    fn can_stay_on_top(&self) -> bool {
        !self.no_stay_on_top.get()
    }

    fn press_window_button(&self, button: WindowButton, _: &mut App) {
        if let WindowButton::Zoom = button {
            self.record("window button zoom".into())
        }
    }

    fn start_window_move(&self, _: &mut App) {
        self.record("window move".into())
    }

    fn start_window_resize(&self, right: bool, _: &mut App) {
        self.record(format!(
            "window resize {}",
            if right { "right" } else { "left" }
        ))
    }

    fn window_maximized(&self) -> bool {
        self.maximized.get()
    }

    fn window_tiled(&self) -> bool {
        self.tiled.get()
    }

    fn window_translucent(&self) -> bool {
        self.translucent.get()
    }

    fn window_full_screen(&self) -> bool {
        self.full_screen.get()
    }

    fn show_reveal(&self, _: f32, _: &mut App) {}

    fn saved_sidebar_width(&self) -> Option<f32> {
        Default::default()
    }

    fn set_sidebar_width(&self, _: f32, _: &mut App) {}

    fn kept(&self) -> String {
        self.kept_text.borrow().clone()
    }

    fn keep(&self, text: &str) {
        *self.kept_text.borrow_mut() = text.to_owned();
    }

    fn node_key(&self, id: u64) -> Option<String> {
        Some(format!("tab-{id}")).filter(|_| !self.keyless.borrow().contains(&id))
    }

    fn key_node(&self, key: &str) -> Option<u64> {
        key.strip_prefix("tab-")?.parse().ok()
    }

    fn hide_reveal(&self, _: &mut App) {}

    fn option_reveals_sidebar(&self) -> bool {
        !self.option_off.get()
    }

    fn detent(&self, _: &mut App) {
        self.detents.set(self.detents.get() + 1);
    }

    fn watch_control(&self, _: &mut App) {
        self.record("watch control".into());
    }

    fn copy(&self, text: &str, _: &mut App) {
        self.copied.borrow_mut().push(text.to_owned());
        self.record(format!("copy {text}"))
    }

    fn pasted(&self, cx: &mut App, done: crate::clipboard::Done) {
        let text = self.copied.borrow().last().cloned();
        cx.defer(move |cx| done(text, cx));
    }

    fn share_services(&self, _: &str) -> Vec<SharedString> {
        self.share_services.borrow().clone()
    }

    fn share(&self, url: &str, _: &str, service: usize, _: &mut App) {
        self.record(format!("share {url} with {service}"))
    }

    fn woven_active(&self) -> bool {
        self.woven.get()
    }

    fn has_share_sheet(&self) -> bool {
        self.share_sheet.get()
    }

    fn show_share_sheet(&self, tab: u64, url: &str, title: &str, _: Point<Pixels>, cx: &mut App) {
        self.read_shell(cx);
        self.record(format!("share sheet {tab} {url} {title}"))
    }

    fn toast(&self, text: &str, _: Option<(&str, &str)>, _: Duration, _: &mut App) {
        self.toasts.borrow_mut().push(text.into());
    }

    fn toast_share(
        &self,
        text: &str,
        share: Rc<dyn Fn(Point<Pixels>, &mut App)>,
        _: Duration,
        _: &mut App,
    ) {
        self.toasts.borrow_mut().push(format!("{text} [share]"));
        *self.toast_share.borrow_mut() = Some(share);
    }

    fn share_from_toast(&self, url: &str, title: &str, at: Point<Pixels>, _: &mut App) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.record(format!("share from toast {url} {title} at {x} {y}"))
    }

    fn toast_undo(&self, text: &str, undo: Rc<dyn Fn(&mut App)>, _: Duration, _: &mut App) {
        self.undo_toasts.borrow_mut().push(text.into());
        *self.undo_toast.borrow_mut() = Some(undo);
    }

    fn hide_undo_toast(&self, _: &mut App) {
        self.undo_toast.borrow_mut().take();
        self.undo_toasts_hidden
            .set(self.undo_toasts_hidden.get() + 1);
    }

    fn undo_toast_showing(&self, _: &App) -> bool {
        self.undo_toast.borrow().is_some()
    }

    fn in_front(&self) -> bool {
        !self.behind.get()
    }

    fn toast_button(
        &self,
        text: &str,
        (label, _): (&'static str, &'static str),
        run: Rc<dyn Fn(&mut App)>,
        _: Duration,
        _: &mut App,
    ) {
        self.toasts.borrow_mut().push(text.into());
        *self.toast_run.borrow_mut() = Some((label, run));
    }

    fn enter_full_screen(&self, _: &mut App) -> bool {
        self.record("enter full screen".into());
        self.full_screen.get()
    }

    fn full_screen_note(&self, shown: bool, _: &mut App) {
        self.record(format!(
            "full screen note {}",
            if shown { "shown" } else { "hidden" }
        ))
    }

    fn hang_note(&self, tab: u64, shown: bool, _: &mut App) {
        self.record(format!(
            "hang note {tab} {}",
            if shown { "shown" } else { "hidden" }
        ))
    }

    fn tooltip(&self, tip: Option<(crate::tooltip::Tip, crate::tooltip::Anchor)>, _: &mut App) {
        match tip {
            Some((tip, anchor)) => {
                self.anchors.borrow_mut().push(anchor);
                self.record(format!("tooltip {} {}", tip.text, tip.keys.concat()))
            }
            None => self.record("tooltip none".into()),
        }
    }

    fn tab_switcher(&self, ask: crate::tab_switcher::Ask, _: &mut App) {
        self.record(ask.label());
        if let crate::tab_switcher::Ask::Show(show) = ask {
            *self.tab_switcher.borrow_mut() = Some(show);
        }
    }

    fn link_target(
        &self,
        plate: Option<(
            crate::link_target::Plate,
            Bounds<Pixels>,
            crate::link_target::Side,
        )>,
        _: &mut App,
    ) {
        match plate {
            Some((plate, frame, side)) => {
                self.link_frame.set(Some(frame));
                let side = match side {
                    crate::link_target::Side::Left => "left",
                    crate::link_target::Side::Right => "right",
                };
                self.record(format!("link target {} {side}", plate.text()))
            }
            None => self.record("link target none".into()),
        }
    }

    fn ask_field(&self, _: &mut App) {
        self.record("home ask".into());
    }

    fn compose_task(&self, _: gpui::Entity<super::ask::Composer>, _: &mut App) {
        self.record("task editor".into());
    }

    fn command_bar(
        &self,
        editing: Option<(u64, SharedString)>,
        _: Vec<SharedString>,
        _: Vec<BarTab>,
        field: Option<Bounds<Pixels>>,
        _: &mut App,
    ) {
        self.command_bars.borrow_mut().push(field);
        self.bar_edits
            .borrow_mut()
            .push(editing.map(|(tab, _)| tab));
        self.bar_open.set(true);
    }

    fn command_bar_in(
        &self,
        editing: Option<(u64, SharedString)>,
        _: Vec<SharedString>,
        _: Vec<BarTab>,
        bar: Bounds<Pixels>,
        _: &mut App,
    ) {
        self.bars_in.borrow_mut().push(bar);
        self.bar_edits
            .borrow_mut()
            .push(editing.map(|(tab, _)| tab));
        self.bar_open.set(true);
    }

    fn spaces_menu(&self, spaces: Vec<BarSpace>, bar: Bounds<Pixels>, _: &mut App) {
        let names: Vec<_> = spaces
            .iter()
            .map(|space| format!("{} {}", space.space, space.name))
            .collect();
        self.record(format!("spaces menu {}", names.join(", ")));
        self.spaces_menus.borrow_mut().push(bar);
        self.bar_open.set(true);
    }

    fn search_tabs(&self, tabs: Vec<BarTab>, _: &mut App) {
        self.searched_tabs
            .borrow_mut()
            .push(tabs.iter().map(|tab| tab.tab).collect());
        self.bar_open.set(true);
    }

    fn command_bar_open(&self, _: &App) -> bool {
        self.bar_open.get()
    }

    fn when_bar_drawn(&self, then: Box<dyn FnOnce(&mut App)>, _: &mut App) -> bool {
        let waits = self.bar_open.get() && self.bar_waits.get();
        if waits {
            self.bar_drawn.replace(Some(then));
        }
        waits
    }

    fn shown_now(&self) -> u64 {
        self.shown_now.get()
    }

    fn files_available(&self, _: &App) -> bool {
        self.files.get()
    }

    fn field_window_typing(&self, _: &mut App) -> bool {
        self.find_typing.get()
    }

    fn page_has_keyboard(&self, _: &App) -> Option<bool> {
        self.page_keys.get()
    }

    fn app_active(&self) -> bool {
        self.app_active.get()
    }

    fn command_bar_follows(&self, tabs: Vec<BarTab>, _: Vec<BarTab>, _: &mut App) -> bool {
        let open = self.bar_open.get();
        if open {
            self.followed_tabs
                .borrow_mut()
                .push(tabs.iter().map(|tab| tab.tab).collect());
        }
        open
    }

    fn command_bar_tab_shown(&self, tab: u64, _: &mut App) -> bool {
        let open = self.bar_open.get();
        if open {
            self.tabs_shown_to_bar.borrow_mut().push(tab);
        }
        open
    }

    fn split_bar(&self, _: u64, _: Bounds<Pixels>, _: Bounds<Pixels>, _: &mut App) {
        Default::default()
    }

    fn find(&self, _: u64, _: &mut App) {}

    fn site_controls(
        &self,
        tab: u64,
        place: crate::site_controls::Place,
        _: Size<Pixels>,
        _: Option<std::sync::Arc<gpui::Image>>,
        extensions: Vec<crate::site_controls::Extension>,
        profiles: Option<crate::site_controls::Profiles>,
        cx: &mut App,
    ) {
        self.site_controls.borrow_mut().push((tab, place));
        *self.site_controls_profiles.borrow_mut() = profiles;
        self.site_controls_extensions(tab, extensions, cx);
    }

    fn site_controls_extensions(
        &self,
        _: u64,
        extensions: Vec<crate::site_controls::Extension>,
        _: &mut App,
    ) {
        let ids = extensions
            .into_iter()
            .map(|extension| extension.id)
            .collect();
        self.site_controls_extensions.borrow_mut().push(ids);
    }

    fn capture(
        &self,
        tab: u64,
        frame: Bounds<Pixels>,
        _: f32,
        whole: Option<crate::capture::Whole>,
        press: Option<Point<Pixels>>,
        _: bool,
        look: crate::menu::Look,
        _: &mut App,
    ) {
        let (x, y) = (f32::from(frame.origin.x), f32::from(frame.origin.y));
        let (width, height) = (f32::from(frame.size.width), f32::from(frame.size.height));
        let what = match whole {
            None => "portion",
            Some(crate::capture::Whole::Visible) => "visible",
            Some(crate::capture::Whole::FullPage) => "full page",
        };
        let tone = if look.light { "light" } else { "dark" };
        let from = press.map(|at| format!(" from {} {}", f32::from(at.x), f32::from(at.y)));
        let from = from.unwrap_or_default();
        self.record(format!(
            "capture {what} {tab} at {x} {y} {width} {height} {tone}{from}"
        ));
    }

    fn capture_portrait(
        &self,
        tab: u64,
        frame: Bounds<Pixels>,
        radius: f32,
        background: crate::capture::portrait::Background,
        _: &mut App,
    ) {
        let (x, y) = (f32::from(frame.origin.x), f32::from(frame.origin.y));
        let (width, height) = (f32::from(frame.size.width), f32::from(frame.size.height));
        let background = background.name();
        self.record(format!(
            "capture portrait {tab} at {x} {y} {width} {height} {radius} on {background}"
        ));
    }

    fn desktop_picture_offered(&self) -> bool {
        self.desktop_picture.get()
    }

    fn page_picture(&self, tab: u64, request: u64, cx: &mut App) {
        self.record(format!("picture {tab}"));
        if let Some((shell, picture)) = self.pictures.borrow().clone() {
            super::picture_answered(vec![shell], request, Some(picture), &cx.to_async());
        }
    }

    fn settings(&self, _: &mut App) {
        self.app_asks.borrow_mut().push("settings");
    }

    fn off_limits(&self, _: &mut App) {
        self.record("off limits".into());
    }

    fn agents_settings(&self, _: &mut App) {
        self.record("agents settings".into());
    }

    fn shortcuts(&self, _: &mut App) {}

    fn diagnostics(&self, _: &mut App) {
        self.app_asks.borrow_mut().push("diagnostics");
    }

    fn about(&self, _: &mut App) {
        self.app_asks.borrow_mut().push("about");
    }

    fn updates(&self) -> bool {
        self.updates.get()
    }

    fn check_for_updates(&self, _: &mut App) {
        self.checked_for_updates
            .set(self.checked_for_updates.get() + 1);
    }

    fn import(&self, _: &mut App) {
        self.app_asks.borrow_mut().push("import");
    }

    fn passwords(&self, space: u64, _: &mut App) {
        self.record(format!("passwords {space}"));
    }

    fn show_autofill(&self, tab: u64, logins: bool) -> bool {
        self.record(format!(
            "autofill {tab} {}",
            if logins { "logins" } else { "field" }
        ));
        self.field_focused.get()
    }

    fn stop_agent(&self, agent: SharedString, _: &mut App) {
        self.record(format!("stop agent {agent}"));
    }

    fn task(&self, agent: SharedString, action: crate::agents::task::TaskAction, _: &mut App) {
        self.record(format!("task {agent} {action:?}"));
    }

    fn keeps_picture(&self, tab: u64, _: &str, _: &App) -> bool {
        self.keeps.borrow().contains(&tab)
    }

    fn card_pictured(
        &self,
        agent: SharedString,
        tab: u64,
        picture: Option<Arc<RenderImage>>,
        _: &mut App,
    ) {
        (self.card_pictures.borrow_mut()).push((agent, tab, picture.is_some()));
    }

    fn find_next(&self, _: u64, _: bool, _: &mut App) {}

    fn jump_to_selection(&self, _: u64, _: &mut App) {}

    fn quit(&self, _: &mut App) {
        self.app_asks.borrow_mut().push("quit");
    }

    fn new_window(&self, _: &mut App) {
        self.record("new window".into())
    }

    fn welcome(&self, _: &mut App) {
        self.record("welcome".into())
    }

    fn is_default_browser(&self) -> bool {
        self.default_browser.get()
    }

    fn make_default_browser(&self, _: &mut App) {
        self.record("make default browser".into())
    }

    fn os(&self) -> crate::default_browser::Os {
        self.os.get().unwrap_or(crate::default_browser::Os::Mac)
    }

    fn search_engines(&self, _: u64) -> (Vec<(SharedString, SharedString)>, SharedString) {
        self.search_engines.borrow().clone()
    }

    fn set_search_engine(&self, space: u64, keyword: &str, _: &str, _: &mut App) {
        self.record(format!("search engine {space} {keyword}"))
    }

    fn crash_reports(&self, _: &App) -> Option<bool> {
        self.crash_reports.get()
    }

    fn set_crash_reports(&self, on: bool, _: &mut App) {
        self.crash_reports.set(Some(on));
        self.record(format!("crash reports {on}"))
    }

    fn threads(&self, _: &App) -> Option<bool> {
        self.threads.get()
    }

    fn set_threads(&self, on: bool, cx: &mut App) {
        self.read_shell(cx);
        self.threads.set(Some(on));
        self.record(format!("threads {on}"));
        if let Some(agents) = crate::agents::global(cx) {
            agents.update(cx, |agents, cx| agents.set_threads(on, cx));
        }
    }

    fn start_agents(&self, cx: &mut App) {
        if crate::agents::global(cx).is_none()
            && let Some(found) = self.agents_found.take()
        {
            _ = crate::agents::tests::stand_in_with(Vec::new(), found, cx);
        }
    }

    fn daily_count(&self, _: &App) -> Option<bool> {
        self.daily_count.get()
    }

    fn set_daily_count(&self, on: bool, _: &mut App) {
        self.daily_count.set(Some(on));
        self.record(format!("daily count {on}"))
    }

    fn setting(&self, _: u64, setting: super::Setting, _: &App) -> Option<bool> {
        self.settings.borrow().get(&setting).copied()
    }

    fn set_setting(&self, space: u64, setting: super::Setting, on: bool, _: &mut App) {
        self.settings.borrow_mut().insert(setting, on);
        self.record(format!("setting {space} {setting:?} {on}"))
    }

    fn set_archive_after(&self, space: u64, seconds: f64, _: &mut App) {
        self.archive_after.set(Some(seconds));
        self.record(format!("archive after {space} {seconds}"))
    }

    fn close_window(&self, _: &mut App) {
        self.record("close window".into())
    }

    fn drag_tab(&self, tab: u64, row: Bounds<Pixels>, grab: Point<f32>, _: &mut App) -> bool {
        if !self.drags_tabs.get() {
            return false;
        }
        let (x, y) = (f32::from(row.origin.x), f32::from(row.origin.y));
        let (width, height) = (f32::from(row.size.width), f32::from(row.size.height));
        self.record(format!(
            "drag tab {tab} {x} {y} {width}x{height} at {} {}",
            grab.x, grab.y
        ));
        true
    }

    fn show_in_window(&self, window: u64, tab: u64, _: &mut App) {
        self.record(format!("show {tab} in window {window}"))
    }

    fn tab_to_new_window(&self, tab: u64, at: Option<Point<f32>>, grab: Point<f32>, _: &mut App) {
        let at = at.map_or("where the system puts it".into(), |at| {
            format!("at {} {}", at.x, at.y)
        });
        self.record(format!(
            "new window for {tab} {at}, held at {} {}",
            grab.x, grab.y
        ))
    }

    fn screen_point(&self, at: Point<f32>) -> Option<Point<f32>> {
        Some(gpui::point(at.x + 100., at.y + 50.))
    }

    fn windows(&self) -> Vec<super::OpenWindow> {
        self.open_windows.borrow().clone()
    }

    fn move_tab_to_window(&self, tab: u64, window: u64, _: &mut App) {
        self.record(format!("move {tab} to window {window}"))
    }

    fn close_window_by_id(&self, window: u64, _: &mut App) {
        self.record(format!("close window {window}"))
    }

    fn show_window(&self, window: u64, _: &mut App) {
        self.record(format!("show window {window}"))
    }

    fn tab_window(&self, tab: u64) -> u64 {
        self.tab_windows.borrow().get(&tab).copied().unwrap_or(0)
    }

    fn tab_exists(&self, tab: u64) -> bool {
        self.moving_tabs.borrow().contains(&tab)
    }

    fn new_private_window(&self, _: &mut App) {}

    fn new_blank_window(&self, _: &mut App) {
        self.record("new blank window".into())
    }

    fn move_out_of_blank(&self, tab: u64, space: u64, _: &mut App) {
        self.record(format!("move {tab} out of blank to {space}"))
    }

    fn new_little_window(&self, home: u64, _: &mut App) {
        self.record(format!("new little window {home}"))
    }

    fn open_in_main_window(&self, tab: u64, home: u64, _: &mut App) {
        self.record(format!("open in main window {tab} {home}"))
    }

    fn open_tab_in_little(&self, tab: u64, _: &mut App) {
        self.record(format!("open tab in little {tab}"))
    }

    fn little_profile(&self, profile: u64, url: &str, _: &mut App) {
        self.record(format!("little profile {profile} {url}"))
    }
}

#[derive(Default)]
pub(crate) struct Account {
    pub(crate) calls: RefCell<Vec<String>>,
}

impl crate::account::Host for Account {
    fn set_server(&self, server: &str) -> bool {
        self.calls.borrow_mut().push(format!("server {server}"));
        true
    }

    fn sign_in(&self) {
        self.calls.borrow_mut().push("sign in".into());
    }

    fn sign_in_google(&self) {
        self.calls.borrow_mut().push("sign in google".into());
    }

    fn read_google(&self) {
        self.calls.borrow_mut().push("read google".into());
    }

    fn remove_google(&self) {
        self.calls.borrow_mut().push("remove google".into());
    }

    fn cancel(&self) {
        self.calls.borrow_mut().push("cancel".into());
    }

    fn sign_out(&self) {
        self.calls.borrow_mut().push("sign out".into());
    }

    fn recovery_words(&self) -> String {
        self.calls.borrow_mut().push("recovery words".into());
        "abandon ability able about above absent absorb abstract absurd abuse access accident \
         account accuse achieve acid acoustic acquire across act action actor actress actual"
            .into()
    }

    fn enter_recovery_words(&self, _: &str) -> bool {
        self.calls.borrow_mut().push("words".into());
        true
    }

    fn start_over(&self) {
        self.calls.borrow_mut().push("start over".into());
    }

    fn activity(&self) -> crate::account::Activity {
        crate::account::Activity::default()
    }

    fn open_sync_details(&self, _: &mut App) {
        self.calls.borrow_mut().push("open sync details".into());
    }

    fn delete_account(&self) {
        self.calls.borrow_mut().push("delete account".into());
    }

    fn request_pairing(&self) {
        self.calls.borrow_mut().push("request pairing".into());
    }

    fn read_devices(&self) {
        self.calls.borrow_mut().push("read devices".into());
    }

    fn remove_device(&self, id: &str) {
        self.calls.borrow_mut().push(format!("remove {id}"));
    }

    fn choose(&self, what: crate::account::Choice, on: bool) {
        self.calls
            .borrow_mut()
            .push(format!("choose {what:?} {on}"));
    }

    fn copy_secret(&self, _: &str, _: Duration, _: &mut App) {
        self.calls.borrow_mut().push("copy secret".into());
    }

    fn confirm(
        &self,
        message: String,
        _: String,
        _: &'static str,
        _: crate::dialog::Return,
        _: Box<dyn FnOnce(&mut App)>,
        _: &mut gpui::Window,
        _: &mut App,
    ) {
        self.calls.borrow_mut().push(format!("ask {message}"));
    }
}
