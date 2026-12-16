use std::collections::HashSet;
use std::ffi::CString;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use browser::account;
use browser::bc_safe;
use browser::default_browser;
use browser::dialog;
use browser::import::ImportView;
use browser::log;
use browser::settings_rows::Look as RowLook;
use browser::shell::{self, UserKeys};
use browser::theme::Appearance;
use browser::woven2_settings;
use gpui::{
    App, Bounds, Context, Entity, Global, PathPromptOptions, SharedString, Window, WindowHandle,
    div, prelude::*, px, size,
};
use woven_ui::settings::SettingsRoom;

use crate::{bc, platform};

pub mod woven2;

const ARCHIVE_AFTER: [(&str, f64); 5] = [
    ("12 hours (default)", 12. * 3600.),
    ("24 hours", 24. * 3600.),
    ("7 days", 7. * 24. * 3600.),
    ("30 days", 30. * 24. * 3600.),
    ("Never", ARCHIVE_NEVER),
];

const ARCHIVE_NEVER: f64 = -1.;

pub(crate) fn archive_note_text() -> String {
    if let [profile] = bc_safe::profiles().as_slice() {
        let after = bc_safe::profile_archive_after(*profile);
        if let Some((label, _)) = ARCHIVE_AFTER
            .iter()
            .find(|&&(_, seconds)| seconds > 0. && seconds == after)
        {
            return format!(
                "Tabs unseen for {} went to the archive.",
                label.trim_end_matches(" (default)")
            );
        }
    }
    "Inactive tabs went to the archive.".to_owned()
}

struct CoreAccount;

pub fn browser_account() -> Rc<dyn account::Host> {
    Rc::new(CoreAccount)
}

impl account::Host for CoreAccount {
    fn set_server(&self, server: &str) -> bool {
        bc_safe::sync_set_server(server)
    }

    fn sign_in(&self) {
        bc_safe::sync_sign_in();
    }

    fn sign_in_google(&self) {
        bc_safe::sync_sign_in_google();
    }

    fn read_google(&self) {
        bc_safe::sync_read_google();
    }

    fn remove_google(&self) {
        bc_safe::sync_remove_google();
    }

    fn cancel(&self) {
        bc_safe::sync_cancel();
    }

    fn sign_out(&self) {
        bc_safe::sync_sign_out();
    }

    fn recovery_words(&self) -> String {
        bc_safe::sync_recovery_words()
    }

    fn enter_recovery_words(&self, words: &str) -> bool {
        bc_safe::sync_enter_recovery_words(words)
    }

    fn start_over(&self) {
        bc_safe::sync_start_over()
    }

    fn request_pairing(&self) {
        bc_safe::sync_request_pairing();
    }

    fn read_devices(&self) {
        bc_safe::sync_read_devices();
    }

    fn remove_device(&self, id: &str) {
        bc_safe::sync_remove_device(id);
    }

    fn choose(&self, what: account::Choice, on: bool) {
        let what = match what {
            account::Choice::Settings => bc::BC_SYNC_SETTINGS,
            account::Choice::Extensions => bc::BC_SYNC_EXTENSIONS,
        };
        bc_safe::sync_choose(what, on);
    }

    fn activity(&self) -> account::Activity {
        let activity = bc_safe::sync_activity();
        let mut day_starts = [0.; 4];
        unsafe { platform::host_day_starts(day_starts.as_mut_ptr()) };
        let kind = match activity.refused_kind as u32 {
            bc::BC_SYNC_KIND_SPACES => account::Kind::Spaces,
            bc::BC_SYNC_KIND_BOOKMARKS => account::Kind::Bookmarks,
            bc::BC_SYNC_KIND_PASSWORDS => account::Kind::Passwords,
            bc::BC_SYNC_KIND_OPEN_TABS => account::Kind::OpenTabs,
            bc::BC_SYNC_KIND_SETTINGS => account::Kind::Settings,
            bc::BC_SYNC_KIND_EXTENSIONS => account::Kind::Extensions,
            _ => account::Kind::Other,
        };
        let trouble = match activity.trouble as u32 {
            bc::BC_SYNC_TROUBLE_OFFLINE => Some(account::Trouble::Offline),
            bc::BC_SYNC_TROUBLE_SERVER => Some(account::Trouble::ServerError),
            bc::BC_SYNC_TROUBLE_REFUSED => Some(account::Trouble::Refused {
                kind,
                count: activity.refused.max(0) as u32,
            }),
            bc::BC_SYNC_TROUBLE_SIGN_IN => Some(account::Trouble::SignIn),
            bc::BC_SYNC_TROUBLE_THROTTLED => Some(account::Trouble::Throttled),
            bc::BC_SYNC_TROUBLE_STOPPED => Some(account::Trouble::Stopped),
            bc::BC_SYNC_TROUBLE_UPDATE => Some(account::Trouble::Update),
            _ => None,
        };
        log!(
            "browser: sync activity {} {trouble:?}",
            if activity.last_synced > 0. {
                "synced"
            } else {
                "never"
            }
        );
        account::Activity {
            synced: account::synced_when(activity.last_synced, day_starts).into(),
            trouble,
            since: account::since_when(activity.since, day_starts).into(),
        }
    }

    fn open_sync_details(&self, cx: &mut App) {
        let profile = bc_safe::profiles().first().copied().unwrap_or(0);
        crate::open_in_users_window(profile, "chrome://sync-internals");
        let _ = cx;
    }

    fn delete_account(&self) {
        bc_safe::sync_delete_account();
    }

    fn copy_secret(&self, text: &str, kept: Duration, cx: &mut App) {
        let secret = CString::new(text).unwrap_or_default();
        let seconds = u32::try_from(kept.as_secs()).unwrap_or(u32::MAX);
        if unsafe { platform::host_copy_secret(secret.as_ptr(), seconds) } {
            return;
        }
        account::copy_for(text, kept, cx);
    }

    fn confirm(
        &self,
        message: String,
        detail: String,
        action: &'static str,
        on_return: dialog::Return,
        confirmed: Box<dyn FnOnce(&mut App)>,
        window: &mut Window,
        cx: &mut App,
    ) {
        #[cfg(target_os = "linux")]
        {
            let _ = window;
            crate::with_overlays(
                move |cx| {
                    dialog::ask_returning(None, message, detail, action, on_return, confirmed, cx)
                },
                cx,
            );
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = window;
            let returns = on_return == dialog::Return::Action;
            cx.spawn(async move |cx| {
                if crate::ask(&message, &detail, &[action, "Cancel"], returns) == 0 {
                    cx.update(confirmed);
                }
            })
            .detach();
        }
    }
}

pub fn sync_changed(state: account::State, cx: &mut App) {
    cx.set_global(account::Synced(state));
}

struct System;

impl default_browser::System for System {
    fn is_default(&self) -> bool {
        unsafe { platform::host_is_default_browser() }
    }

    fn make_default(&self) {
        unsafe { platform::host_make_default_browser(default_browser_answered) };
    }
}

pub extern "C" fn default_browser_answered() {
    crate::update_app(check_default_browser);
}

pub fn check_default_browser(cx: &mut App) {
    let default = unsafe { platform::host_is_default_browser() };
    log!(
        "browser: default browser {}",
        if default { "yes" } else { "no" }
    );
    refresh(cx);
}

pub(crate) fn search_engines(
    profile: u64,
) -> Option<(Vec<(SharedString, SharedString)>, SharedString)> {
    let engines = bc_safe::profile_search_engines(profile);
    let engines: Vec<(SharedString, SharedString)> = (engines.lines())
        .filter_map(|line| line.split_once('\t'))
        .map(|(keyword, name)| (keyword.to_string().into(), name.to_string().into()))
        .collect();
    (!engines.is_empty()).then(|| (engines, bc_safe::profile_search_engine(profile).into()))
}

pub(crate) fn set_search_engine(profile: u64, keyword: &str, name: &str) {
    log!("browser: profile {profile} searches with {name}");
    bc_safe::profile_set_search_engine(profile, keyword);
}

pub fn show(cx: &mut App) {
    cx.defer(|cx| woven2::open(None, cx))
}

pub fn show_room(room: SettingsRoom, cx: &mut App) {
    cx.defer(move |cx| woven2::open(Some(room), cx))
}

pub fn show_passwords(profile: Option<u64>, cx: &App) {
    let front = || bc_safe::space_profile(crate::bar_host::front_space(cx));
    let profile = profile.unwrap_or_else(front);
    manage_passwords(profile);
}

pub fn refresh(cx: &mut App) {
    woven2_settings::refresh_settings_window(cx);
}

struct ImportWindow(WindowHandle<ImportPage>);

impl Global for ImportWindow {}

struct ImportPage {
    import: Entity<ImportView>,
}

impl Render for ImportPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = dark(window, cx);
        let theme = if dark {
            &woven_ui::tokens::DARK
        } else {
            &woven_ui::tokens::LIGHT
        };
        let look = RowLook::on(
            gpui::rgba(theme.page),
            gpui::rgba(theme.ink),
            gpui::rgba(theme.signal),
        );
        self.import
            .update(cx, |import, cx| import.set_look(look, cx));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(48.))
            .border_b_1()
            .border_color(gpui::rgba(theme.hair))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.start_window_move()
            })
            .text_size(px(browser::tokens::desktop::LABEL))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("Import from Other Browsers");
        let body = div()
            .id("import-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(26.))
            .py(px(20.))
            .child(
                div()
                    .mb(px(16.))
                    .text_size(px(browser::tokens::desktop::DETAIL))
                    .text_color(gpui::rgba(theme.ink2))
                    .child(concat!(
                        "Copy selected data into ",
                        env!("PRODUCT_TITLE"),
                        " once. Changes in the other browser stay there."
                    )),
            )
            .child(self.import.clone());
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(look.surface)
            .text_color(look.ink)
            .child(bar)
            .child(body)
    }
}

fn dark(window: &Window, cx: &App) -> bool {
    match shell::app_appearance(cx) {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::Automatic => matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        ),
    }
}

pub fn show_import(cx: &mut App) {
    cx.defer(|cx| {
        if let Some(window) = cx.try_global::<ImportWindow>().map(|open| open.0) {
            let shown = window.update(cx, |page, window, cx| {
                window.activate_window();
                page.import.update(cx, |import, cx| import.refresh(cx));
            });
            if shown.is_ok() {
                return;
            }
            cx.remove_global::<ImportWindow>();
        }
        let size = size(px(780.), px(570.));
        let bounds = Bounds::centered(None, size, cx);
        let options = woven2_settings::window_options(bounds, "Import".into());
        let window = cx.open_window(options, |window, cx| {
            woven_ui::probe::register(window, "import", cx);
            window.on_window_should_close(cx, |_, cx| {
                cx.remove_global::<ImportWindow>();
                true
            });
            let host = Rc::new(crate::import_host::CoreImport);
            let import = cx.new(|cx| {
                let mut import = ImportView::new(host, false).headed();
                import.take_keys(cx);
                import
            });
            if let Some(focus) = import.read(cx).focus() {
                window.focus(&focus, cx);
            }
            cx.new(|cx| {
                cx.observe(&import, |_, _, cx| cx.notify()).detach();
                cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                    .detach();
                ImportPage { import }
            })
        });
        match window {
            Ok(window) => {
                cx.set_global(ImportWindow(window));
                log!("browser: import opened");
            }
            Err(error) => log!("browser: import couldn't open: {error}"),
        }
    });
}

fn set_sign_in_close(on: bool, cx: &mut App) {
    crate::sign_in_close::set_sign_in_close(on, cx);
}

fn new_note_off_path() -> String {
    format!("{}/new-note-off", crate::profile_dir())
}

pub fn read_new_note(cx: &mut App) {
    let on = !std::path::Path::new(&new_note_off_path()).exists();
    cx.set_global(shell::NewNoteOn(on));
}

fn clean_links_off_path() -> String {
    format!("{}/copy-links-as-is", crate::profile_dir())
}

pub fn read_clean_links(cx: &mut App) {
    let on = !std::path::Path::new(&clean_links_off_path()).exists();
    cx.set_global(shell::CleanLinksOn(on));
}

fn clean_links_on(cx: &App) -> bool {
    cx.try_global::<shell::CleanLinksOn>().is_none_or(|on| on.0)
}

fn set_clean_links(on: bool, cx: &mut App) {
    let path = clean_links_off_path();
    _ = match on {
        true => std::fs::remove_file(path),
        false => std::fs::write(path, ""),
    };
    cx.set_global(shell::CleanLinksOn(on));
    crate::browser_windows::update_shells_in(cx, |shell, cx| shell.set_clean_links(on, cx));
}

pub(crate) fn set_send_crash_reports(send: bool, _: &mut App) {
    bc_safe::set_send_crash_reports(send);
}

pub(crate) fn crash_reports_collector() -> String {
    bc_safe::crash_reports_collector()
}

const NO_EDGE_REVEAL: &str = "no-edge-reveal";
const NO_RECENT: &str = "no-recent-in-cards";
const RECENT_SITES_OFF: &str = "recent-off-sites";
const SIDEBAR_RIGHT: &str = "sidebar-right";

fn off(name: &str) -> bool {
    std::path::Path::new(&format!("{}/{name}", crate::profile_dir())).exists()
}

fn set_off(name: &str, is_off: bool) {
    let path = format!("{}/{name}", crate::profile_dir());
    _ = match is_off {
        true => std::fs::write(path, ""),
        false => std::fs::remove_file(path),
    };
}

pub fn read_switches(cx: &mut App) {
    cx.set_global(shell::SidebarEdge(!off(NO_EDGE_REVEAL)));
    cx.set_global(shell::SidebarRight(off(SIDEBAR_RIGHT)));
    browser::recent::set_switches(!off(NO_RECENT), recent_sites_off(), cx);
}

fn recent_sites_off() -> HashSet<SharedString> {
    std::fs::read_to_string(format!("{}/{RECENT_SITES_OFF}", crate::profile_dir()))
        .unwrap_or_default()
        .lines()
        .filter(|site| !site.is_empty())
        .map(|site| SharedString::from(site.to_string()))
        .collect()
}

pub fn set_recent_site(site: &str, on: bool, cx: &mut App) {
    browser::recent::set_site_on(site, on, cx);
    let mut sites: Vec<_> = cx
        .global::<browser::recent::Recents>()
        .sites_off
        .iter()
        .cloned()
        .collect();
    sites.sort();
    let path = format!("{}/{RECENT_SITES_OFF}", crate::profile_dir());
    _ = match sites.is_empty() {
        true => std::fs::remove_file(path),
        false => std::fs::write(path, sites.join("\n") + "\n"),
    };
}

pub fn sidebar_right_kept() -> bool {
    off(SIDEBAR_RIGHT)
}

pub fn set_sidebar_right(right: bool, cx: &mut App) {
    set_off(SIDEBAR_RIGHT, right);
    cx.set_global(shell::SidebarRight(right));
    cx.refresh_windows();
}

fn front_shell() -> Option<Entity<shell::Shell>> {
    let (_, view) = crate::browser_windows::front();
    crate::browser_windows::shell_with_view(view).upgrade()
}

fn choose_download_folder(profile: u64, cx: &mut App) {
    let chosen = move |folder: Option<PathBuf>, cx: &mut App| {
        let Some(folder) = folder else {
            return;
        };
        let path = folder.to_string_lossy();
        let Some(set) = bc_safe::profile_set_download_folder(profile, &path) else {
            return;
        };
        let done = if set { "set" } else { "refused" };
        log!(
            "browser: download folder of profile {profile} {} {done}",
            folder.display()
        );
        refresh(cx);
    };
    if let Some(folder) = std::env::var_os("BROWSER_DOWNLOAD_FOLDER") {
        return chosen(Some(folder.into()), cx);
    }
    let asked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Choose".into()),
    });
    cx.spawn(async move |cx| {
        let folder = asked.await.ok().and_then(Result::ok).flatten();
        let folder = folder.and_then(|folders| folders.into_iter().next());
        cx.update(|cx| chosen(folder, cx));
    })
    .detach();
}

fn manage_passwords(profile: u64) {
    log!("browser: manage passwords {profile}");
    crate::open_in_profile(profile, woven2_settings::PASSWORDS);
}

pub(crate) fn reset_shortcuts(cx: &mut App) {
    shell::change_keys(cx, UserKeys::reset_all);
    save_shortcuts(cx);
    log!("browser: shortcuts reset");
}

fn shortcuts_path() -> String {
    format!("{}/Shortcuts", crate::profile_dir())
}

pub fn read_shortcuts(cx: &mut App) {
    let text = std::fs::read_to_string(shortcuts_path()).unwrap_or_default();
    cx.set_global(UserKeys::parse(&text));
}

fn appearance_path() -> String {
    format!("{}/Appearance", crate::profile_dir())
}

fn lone_header_path() -> String {
    format!("{}/Space Header", crate::profile_dir())
}

fn take_old(path: String) -> Option<String> {
    let text = std::fs::read_to_string(&path).ok()?;
    if let Err(error) = std::fs::remove_file(&path) {
        log!("couldn't remove {path}: {error}");
    }
    Some(text)
}

fn core_appearance() -> Appearance {
    match bc_safe::appearance() {
        1 => Appearance::Light,
        2 => Appearance::Dark,
        _ => Appearance::Automatic,
    }
}

fn portrait_background_path() -> String {
    format!("{}/Portrait Background", crate::profile_dir())
}

pub fn read_portrait_background(cx: &mut App) {
    let text = std::fs::read_to_string(portrait_background_path()).unwrap_or_default();
    if let Some(background) = crate::capture::portrait::Background::parse(&text) {
        cx.set_global(shell::PortraitBackground(background));
    }
}

pub fn save_portrait_background(background: crate::capture::portrait::Background) {
    if let Err(error) = std::fs::write(portrait_background_path(), background.name()) {
        log!("couldn't save portrait mode's background: {error}");
    }
}

fn lone_header_kept() -> bool {
    let kept = bc_safe::space_header();
    kept || std::env::var("BROWSER_SPACE_HEADER").is_ok_and(|env| env.trim() == "shown")
}

pub fn read_look(cx: &mut App) {
    let old = take_old(appearance_path()).and_then(|text| Appearance::named(text.trim()));
    if let Some(appearance) = old {
        bc_safe::set_appearance(crate::menu_bar::appearance_code(appearance));
    }
    if let Some(text) = take_old(lone_header_path()) {
        bc_safe::set_space_header(text.trim() == "shown");
    }
    cx.set_global(shell::AppAppearance(core_appearance()));
    cx.set_global(shell::LoneSpaceHeader(lone_header_kept()));
}

pub fn look_followed(cx: &mut App) {
    let appearance = core_appearance();
    if appearance != shell::app_appearance(cx) {
        log!("browser: appearance followed {}", appearance.name());
        crate::menu_bar::give_host_appearance(appearance);
        cx.refresh_windows();
    }
    let header = lone_header_kept();
    cx.set_global(shell::AppAppearance(appearance));
    cx.set_global(shell::LoneSpaceHeader(header));
    crate::browser_windows::update_shells_in(cx, |shell, cx| {
        shell.look_followed(appearance, header, cx)
    });
    refresh(cx);
}

fn set_favorites_numbered(numbered: bool, cx: &mut App) {
    shell::change_keys(cx, |keys| keys.set_favorites_numbered(numbered));
    save_shortcuts(cx);
}

fn set_last_tab_ninth(ninth: bool, cx: &mut App) {
    shell::change_keys(cx, |keys| keys.set_last_tab_ninth(ninth));
    save_shortcuts(cx);
}

fn save_shortcuts(cx: &App) {
    if let Err(error) = std::fs::write(shortcuts_path(), shell::user_keys(cx).to_text()) {
        log!("couldn't save the shortcuts: {error}");
    }
}
