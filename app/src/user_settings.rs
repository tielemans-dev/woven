use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub use woven_session::Settings;
pub use woven_session::settings::sync;
use woven_session::settings::{FILE, SPACES_FILE};

use crate::{bc, log, profile_dir};

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<Settings>> {
    SETTINGS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn load() {
    let dir = profile_dir();
    let (settings, unsaved) = read(Path::new(&dir));
    if unsaved && Path::new(&dir).is_dir() {
        save(Path::new(&dir), &settings);
    }
    *kept() = Some(settings.clone());
    give_core(&settings);
    give_sync(&settings);
}

pub fn read(dir: &Path) -> (Settings, bool) {
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(text) => {
            let settings = Settings::parse(&text);
            if settings.is_none() {
                log!("browser: {FILE} isn't readable, so the default settings stand");
            }
            (settings.unwrap_or_default(), false)
        }
        Err(_) => {
            let spaces = std::fs::read_to_string(dir.join(SPACES_FILE)).unwrap_or_default();
            (Settings::from_spaces(&spaces).unwrap_or_default(), true)
        }
    }
}

pub fn save(dir: &Path, settings: &Settings) {
    let new = dir.join(format!("{FILE}.new"));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&new, settings.to_text()))
        .and_then(|()| std::fs::rename(&new, dir.join(FILE)));
    if let Err(error) = written {
        log!("browser: couldn't keep the settings: {error}");
    }
}

pub fn get<R>(read: impl FnOnce(&Settings) -> R) -> R {
    match kept().as_ref() {
        Some(settings) => read(settings),
        None => read(&Settings::default()),
    }
}

pub fn change(edit: impl FnOnce(&mut Settings)) {
    changed(edit);
}

fn changed(edit: impl FnOnce(&mut Settings)) -> bool {
    let next = {
        let mut kept = kept();
        let was = kept.clone().unwrap_or_default();
        let mut next = was.clone();
        edit(&mut next);
        next.keep_valid(&was);
        if next == was {
            return false;
        }
        *kept = Some(next.clone());
        next
    };
    if cfg!(test) {
        return true;
    }
    save(Path::new(&profile_dir()), &next);
    give_core(&next);
    give_sync(&next);
    true
}

pub fn take_synced(came: &[sync::Entity]) -> bool {
    let mut took = Vec::new();
    let changed = changed(|settings| took = sync::take(came, settings));
    for line in took {
        log!("browser: sync settings took {line}");
    }
    changed
}

pub fn take_from_core(given: &bc::bc_settings) -> bool {
    let next = {
        let mut kept = kept();
        let mut next = kept.clone().unwrap_or_default();
        from_core(given, &mut next);
        if kept.as_ref() == Some(&next) {
            return false;
        }
        *kept = Some(next.clone());
        next
    };
    if !cfg!(test) {
        save(Path::new(&profile_dir()), &next);
    }
    true
}

fn give_core(settings: &Settings) {
    crate::bc_safe::set_settings(&ForCore::new(settings).settings);
}

fn give_sync(settings: &Settings) {
    let records = sync::records(settings);
    crate::bc_safe::sync_records_put(
        crate::bc_safe::SYNC_RECORDS_SETTINGS,
        (records.iter()).map(|(key, bytes)| (key, Some(bytes.as_slice()))),
    );
}

pub struct ForCore {
    pub settings: bc::bc_settings,
    _strings: [Option<CString>; 3],
}

impl ForCore {
    pub fn new(from: &Settings) -> ForCore {
        let lists: String = (from.ad_block_lists.iter())
            .map(|(key, on)| format!("{key}\t{}\n", u8::from(*on)))
            .collect();
        let text = |it: Option<&str>| it.and_then(|it| CString::new(it).ok());
        let strings = [
            text(Some(&lists)),
            text(from.ad_block_filters.as_deref()),
            text(from.languages.as_deref()),
        ];
        let pointer = |at: usize| {
            strings[at]
                .as_ref()
                .map_or(std::ptr::null(), |it| it.as_ptr())
        };
        let settings = bc::bc_settings {
            archive_after: from.archive_after,
            little_archive_after: from.little_archive_after,
            archive_noted: from.archive_noted,
            little_windows: from.little_windows,
            restore_windows: from.restore_windows,
            unload_idle_tabs: from.unload_idle_tabs,
            ad_blocking: from.ad_blocking,
            cookie_notices_hidden: from.cookie_notices_hidden,
            ad_block_lists: pointer(0),
            ad_block_filters: pointer(1),
            send_crash_reports: from.send_crash_reports,
            crash_report_offered: from.crash_report_offered,
            relay_calls: from.relay_calls,
            system_engine: from.system_engine,
            auto_picture_in_picture: from.auto_picture_in_picture,
            widevine: from.widevine,
            ask_where_to_save: from.ask_where_to_save,
            page_zoom: from.page_zoom,
            notification_prompts: from.notification_prompts,
            appearance: from.appearance,
            block_third_party_cookies: from.block_third_party_cookies,
            spell_check: from.spell_check,
            languages: pointer(2),
            agent_tabs_close_after: from.agent_tabs_close_after,
        };
        ForCore {
            settings,
            _strings: strings,
        }
    }
}

pub fn from_core(given: &bc::bc_settings, into: &mut Settings) {
    let text = |it: *const c_char| {
        (!it.is_null()).then(|| unsafe { CStr::from_ptr(it) }.to_string_lossy().into_owned())
    };
    into.archive_after = given.archive_after;
    into.little_archive_after = given.little_archive_after;
    into.archive_noted = given.archive_noted;
    into.little_windows = given.little_windows;
    into.restore_windows = given.restore_windows;
    into.unload_idle_tabs = given.unload_idle_tabs;
    into.ad_blocking = given.ad_blocking;
    into.cookie_notices_hidden = given.cookie_notices_hidden;
    into.ad_block_lists = (text(given.ad_block_lists).unwrap_or_default().lines())
        .filter_map(|line| match line.rsplit_once('\t')? {
            (key, "1") if !key.is_empty() => Some((key.to_owned(), true)),
            (key, "0") if !key.is_empty() => Some((key.to_owned(), false)),
            _ => None,
        })
        .collect();
    into.ad_block_filters = text(given.ad_block_filters);
    into.send_crash_reports = given.send_crash_reports;
    into.crash_report_offered = given.crash_report_offered;
    into.relay_calls = given.relay_calls;
    into.system_engine = given.system_engine;
    into.auto_picture_in_picture = given.auto_picture_in_picture;
    into.widevine = given.widevine;
    into.ask_where_to_save = given.ask_where_to_save;
    into.page_zoom = given.page_zoom;
    into.notification_prompts = given.notification_prompts;
    into.appearance = given.appearance;
    into.block_third_party_cookies = given.block_third_party_cookies;
    into.spell_check = given.spell_check;
    into.languages = text(given.languages);
    into.agent_tabs_close_after = given.agent_tabs_close_after;
}

#[cfg(test)]
mod tests;
