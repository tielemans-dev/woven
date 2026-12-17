use std::cell::RefCell;
use std::collections::VecDeque;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use browser::bc_safe;
use browser::import::found::{Address, Page, Split, Tab};
use browser::import::plan::{Existing, ExistingSpace, Row};
use browser::import::sources::{Os, Roots};
use browser::import::{Exported, Passwords};
use browser::link_rules::{Host as _, Rule};
use browser::theme::Theme;
use gpui::{App, PathPromptOptions};

use crate::{WINDOWS, front, open_tab_behind, platform};

thread_local! {
    static WAITING: RefCell<Vec<Box<dyn FnOnce(&mut App)>>> = const { RefCell::new(Vec::new()) };
    static HISTORY: RefCell<VecDeque<Box<dyn FnOnce(usize, &mut App)>>> =
        const { RefCell::new(VecDeque::new()) };
    static ADDRESSES: RefCell<VecDeque<Box<dyn FnOnce(usize, &mut App)>>> =
        const { RefCell::new(VecDeque::new()) };
    static ACTIVE: RefCell<Vec<Box<dyn FnOnce(&mut App)>>> = const { RefCell::new(Vec::new()) };
    static PASSWORDS: RefCell<Vec<(u64, Box<dyn FnOnce(Passwords, &mut App)>)>> =
        const { RefCell::new(Vec::new()) };
}

pub fn became_active(cx: &mut App) {
    for then in ACTIVE.take() {
        then(cx);
    }
}

pub fn spaces_changed(cx: &mut App) {
    for then in WAITING.take() {
        then(cx);
    }
}

pub fn history_added(added: usize, cx: &mut App) {
    if let Some(then) = HISTORY.with_borrow_mut(VecDeque::pop_front) {
        then(added, cx);
    }
}

pub fn addresses_added(added: usize, cx: &mut App) {
    if let Some(then) = ADDRESSES.with_borrow_mut(VecDeque::pop_front) {
        then(added, cx);
    }
}

pub fn passwords_imported(profile: u64, passwords: Passwords, cx: &mut App) {
    let at = PASSWORDS.with_borrow(|waiting| waiting.iter().position(|(each, _)| *each == profile));
    if let Some(at) = at {
        let (_, then) = PASSWORDS.with_borrow_mut(|waiting| waiting.remove(at));
        then(passwords, cx);
    }
}

fn passwords_profile() -> u64 {
    let space = bc_safe::window_space(front().0);
    if space != 0 && bc_safe::space_agent(space).is_empty() {
        return bc_safe::space_profile(space);
    }
    bc_safe::profiles().first().copied().unwrap_or(0)
}

pub struct CoreImport;

fn rows(pinned: &[(u64, u64)], folder: u64) -> Vec<Row> {
    let inside = pinned.iter().filter(|&&(_, holder)| holder == folder);
    inside
        .map(|&(id, _)| {
            if bc_safe::folder(id).is_some() {
                let name = bc_safe::folder_name(id);
                Row::Folder {
                    id,
                    name,
                    rows: rows(pinned, id),
                }
            } else {
                Row::Tab(bc_safe::tab_pinned_url(id))
            }
        })
        .collect()
}

fn regular() -> Option<(u64, *mut std::ffi::c_void)> {
    WINDOWS.with_borrow(|windows| {
        (windows.iter())
            .find(|window| window.regular())
            .map(|window| (window.id, window.ui_view))
    })
}

fn open_in(space: u64, url: &str) -> u64 {
    let Some((window, _)) = regular() else {
        return 0;
    };
    let tab = open_tab_behind(window, url, true);
    let shown = bc_safe::window_space(window);
    if tab == 0 || shown == space {
        return tab;
    }
    let same_profile = bc_safe::space_profile(shown) == bc_safe::space_profile(space);
    bc_safe::tab_move_to_space(tab, space);
    if same_profile {
        return tab;
    }
    bc_safe::space_today(space).first().copied().unwrap_or(0)
}

fn keep(id: u64, tab: &Tab) {
    bc_safe::tab_set_pinned_url(id, &tab.url);
    if !tab.name.is_empty() {
        bc_safe::tab_rename(id, &tab.name);
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn host_icon(app: &str, pixels: u32) -> Option<image::RgbaImage> {
    let app = CString::new(app).ok()?;
    let size = pixels as usize;
    let mut rgba = vec![0u8; size * size * 4];
    if !unsafe { platform::host_app_icon(app.as_ptr(), size, rgba.as_mut_ptr()) } {
        return None;
    }
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha > 0 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(pixels, pixels, rgba)
}

#[cfg(target_os = "macos")]
fn app_icon_pixels(
    source: &browser::import::sources::Source,
    pixels: u32,
) -> Option<image::RgbaImage> {
    let id = source.app_ids(Os::Mac).into_iter().next()?;
    host_icon(&id, pixels)
}

#[cfg(target_os = "linux")]
fn app_icon_pixels(
    source: &browser::import::sources::Source,
    pixels: u32,
) -> Option<image::RgbaImage> {
    use browser::import::app_icons;
    let made_up = std::env::var_os("BROWSER_IMPORT_HOME");
    let home = made_up.clone().or_else(|| std::env::var_os("HOME"))?;
    let dirs = app_icons::data_dirs(Path::new(&home), made_up.is_some());
    app_icons::find(&dirs, &source.app_ids(Os::Linux), pixels)
}

#[cfg(target_os = "windows")]
fn app_icon_pixels(
    source: &browser::import::sources::Source,
    pixels: u32,
) -> Option<image::RgbaImage> {
    let made_up = std::env::var_os("BROWSER_IMPORT_HOME").is_some();
    (source.app_ids(Os::Windows).iter())
        .filter(|app| !made_up || app.contains(['/', '\\']))
        .find_map(|app| host_icon(app, pixels))
}

impl browser::import::Host for CoreImport {
    fn app_icon(
        &self,
        source: &browser::import::sources::Source,
        pixels: u32,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let mut icon = app_icon_pixels(source, pixels)?;
        for pixel in icon.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        let frame = image::Frame::new(icon);
        Some(std::sync::Arc::new(gpui::RenderImage::new(vec![frame])))
    }

    fn roots(&self) -> Roots {
        match std::env::var_os("BROWSER_IMPORT_HOME") {
            Some(home) => Roots::under(Path::new(&home), Os::current()),
            None => Roots::system(),
        }
    }

    fn existing(&self, cx: &App) -> Existing {
        let view = regular().map_or(front().1, |(_, view)| view);
        let shell = crate::shell_with_view(view).upgrade();
        let url = |tab: u64| {
            shell
                .as_ref()
                .map(|shell| shell.read(cx).page(tab).url.to_string())
        };
        let profiles = bc_safe::profiles()
            .into_iter()
            .map(|profile| (profile, bc_safe::profile_name(profile)))
            .collect();
        let spaces = bc_safe::spaces()
            .into_iter()
            .filter(|&space| bc_safe::space_agent(space).is_empty())
            .map(|space| {
                let pinned: Vec<(u64, u64)> = bc_safe::space_pinned(space)
                    .into_iter()
                    .map(|id| (id, bc_safe::folder_of(id)))
                    .collect();
                ExistingSpace {
                    id: space,
                    name: bc_safe::space_name(space),
                    profile: bc_safe::space_profile(space),
                    pinned: rows(&pinned, 0),
                    today: bc_safe::space_today(space)
                        .into_iter()
                        .filter_map(&url)
                        .collect(),
                }
            })
            .collect();
        let favorites = bc_safe::favorites()
            .into_iter()
            .map(|tab| (bc_safe::tab_profile(tab), bc_safe::tab_pinned_url(tab)))
            .collect();
        let rules = crate::link_rules_host::CoreLinkRules.rules();
        Existing {
            profiles,
            spaces,
            favorites,
            link_rules: rules.rules,
            link_otherwise: rules.otherwise,
        }
    }

    fn create_profile(&self, name: &str) -> u64 {
        bc_safe::profile_create(name)
    }

    fn create_space(&self, name: &str, icon: &str, theme: Option<&Theme>) -> u64 {
        let space = crate::create_space(name, 0);
        bc_safe::space_set_icon(space, icon);
        if let Some(theme) = theme {
            bc_safe::space_set_theme(space, &theme.to_text());
            bc_safe::space_set_color(space, true, theme.main_color());
        }
        space
    }

    fn set_space_profile(&self, space: u64, profile: u64) {
        bc_safe::space_set_profile(space, profile);
    }

    fn space_profile(&self, space: u64) -> u64 {
        bc_safe::space_profile(space)
    }

    fn create_folder(&self, space: u64, folder: u64, name: &str) -> u64 {
        bc_safe::folder_create(space, name, folder, usize::MAX)
    }

    fn can_place(&self) -> bool {
        regular().is_some()
    }

    fn add_pinned(&self, space: u64, folder: u64, tab: &Tab) -> bool {
        let id = open_in(space, &tab.url);
        if id != 0 {
            bc_safe::tab_move(id, true, folder, usize::MAX);
            keep(id, tab);
        }
        id != 0
    }

    fn add_split(&self, space: u64, folder: u64, split: &Split) -> usize {
        let (mut first, mut placed) = (0, 0);
        for tab in &split.tabs {
            let id = open_in(space, &tab.url);
            if id == 0 {
                continue;
            }
            if first == 0 {
                bc_safe::tab_move(id, true, folder, usize::MAX);
                first = id;
            } else {
                bc_safe::tab_split_with(id, first, false);
            }
            keep(id, tab);
            placed += 1;
        }
        if first == 0 {
            return 0;
        }
        if !split.name.is_empty() {
            bc_safe::tab_set_split_name(first, &split.name);
        }
        if !split.icon.is_empty() {
            bc_safe::tab_set_split_icon(first, &split.icon);
        }
        if split.stacked {
            bc_safe::tab_set_split_stacked(first, true);
        }
        placed
    }

    fn add_favorite(&self, space: u64, tab: &Tab) -> bool {
        let id = open_in(space, &tab.url);
        if id != 0 {
            bc_safe::tab_move_to_favorites(id, usize::MAX);
            keep(id, tab);
        }
        id != 0
    }

    fn add_today(&self, space: u64, tab: &Tab) -> bool {
        open_in(space, &tab.url) != 0
    }

    fn add_link_rules(&self, rules: &[Rule], otherwise: Option<u64>) {
        let host = crate::link_rules_host::CoreLinkRules;
        let mut all = host.rules();
        all.rules.extend_from_slice(rules);
        if let Some(otherwise) = otherwise {
            all.otherwise = otherwise;
        }
        host.set_rules(&all);
    }

    fn profile_loaded(&self, profile: u64) -> bool {
        bc_safe::profiles().contains(&profile)
    }

    fn add_history(
        &self,
        profile: u64,
        pages: &[Page],
        then: Box<dyn FnOnce(usize, &mut App)>,
    ) -> bool {
        let started = bc_safe::profile_add_history(profile, pages);
        if started {
            HISTORY.with_borrow_mut(|waiting| waiting.push_back(then));
        }
        started
    }

    fn add_addresses(
        &self,
        profile: u64,
        addresses: &[Address],
        then: Box<dyn FnOnce(usize, &mut App)>,
    ) -> bool {
        let started = bc_safe::profile_add_addresses(profile, addresses);
        if started {
            ADDRESSES.with_borrow_mut(|waiting| waiting.push_back(then));
        }
        started
    }

    fn when_spaces_change(&self, then: Box<dyn FnOnce(&mut App)>) {
        WAITING.with_borrow_mut(|waiting| waiting.push(then));
    }

    fn open_full_disk_access(&self) {
        unsafe { platform::host_open_full_disk_access() };
    }

    fn when_active(&self, then: Box<dyn FnOnce(&mut App)>) {
        ACTIVE.with_borrow_mut(|waiting| waiting.push(then));
    }

    fn choose_file(
        &self,
        exported: Exported,
        then: Box<dyn FnOnce(Option<PathBuf>, &mut App)>,
        cx: &mut App,
    ) {
        let named = match exported {
            Exported::Passwords => "BROWSER_IMPORT_PASSWORDS",
            Exported::Bookmarks => "BROWSER_IMPORT_BOOKMARKS",
        };
        if let Some(file) = std::env::var_os(named) {
            return cx.defer(move |cx| then(Some(file.into()), cx));
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |cx| {
            let chosen = chosen.await.ok().and_then(Result::ok).flatten();
            let file = chosen.and_then(|files| files.into_iter().next());
            cx.update(|cx| then(file, cx));
        })
        .detach();
    }

    fn import_passwords(&self, file: &Path, then: Box<dyn FnOnce(Passwords, &mut App)>) -> bool {
        let profile = passwords_profile();
        let Some(started) = bc_safe::profile_import_passwords(profile, &file.to_string_lossy())
        else {
            return false;
        };
        if started {
            PASSWORDS.with_borrow_mut(|waiting| waiting.push((profile, then)));
        }
        started
    }

    fn passwords_profile(&self) -> Option<String> {
        let profiles = bc_safe::profiles();
        (profiles.len() > 1).then(|| bc_safe::profile_name(passwords_profile()))
    }

    fn open_store_page(&self, url: &str) {
        if let Some((window, _)) = regular() {
            open_tab_behind(window, url, false);
        }
    }

    fn last_import(&self, browser: &str) -> Option<SystemTime> {
        IMPORTS.with_borrow(|imports| {
            (imports.iter())
                .find(|(each, _)| each == browser)
                .map(|(_, at)| *at)
        })
    }

    fn imported(&self, browser: &str, at: SystemTime) {
        IMPORTS.with_borrow_mut(|imports| {
            imports.retain(|(each, _)| each != browser);
            imports.push((browser.into(), at));
        });
    }
}

thread_local! {
    static IMPORTS: RefCell<Vec<(String, SystemTime)>> = const { RefCell::new(Vec::new()) };
}
