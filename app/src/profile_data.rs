use super::*;
use browser::bc_safe;

pub(crate) fn remove_login(profile: bc::bc_id, login: &passwords::Login) {
    log!(
        "browser: remove login {profile} {}",
        passwords::describe(std::slice::from_ref(login))
    );
    bc_safe::profile_remove_login(profile, &login.key, &login.username, login.never);
}

pub(crate) unsafe extern "C" fn history_added(_: *mut c_void, profile: bc::bc_id, added: usize) {
    log!("browser: history added {added} to profile {profile}");
    update_app_later(move |cx| import_host::history_added(added, cx));
}

pub(crate) unsafe extern "C" fn history_deleted(
    _: *mut c_void,
    profile: bc::bc_id,
    all: bool,
    begin: i64,
    end: i64,
    urls: *const *const c_char,
    count: usize,
) {
    let urls = match count {
        0 => &[][..],
        count => unsafe { std::slice::from_raw_parts(urls, count) },
    };
    let urls: Vec<String> = (urls.iter())
        .map(|&url| {
            unsafe { CStr::from_ptr(url) }
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    match all {
        true => log!("browser: history deleted all from profile {profile}"),
        false => log!(
            "browser: history deleted {} urls from profile {profile}",
            urls.len()
        ),
    }
    let deleted = match all {
        true => browser::shell::HistoryDeleted::All,
        false => browser::shell::HistoryDeleted::Some {
            begin: begin.max(0) as u64,
            end: end.max(0) as u64,
            urls,
        },
    };
    update_app_later(move |cx| {
        browser::shell::history_deleted(profile, deleted, cx);
        update_shells_in(cx, |shell, cx| shell.history_forgotten(profile, cx));
    });
}

pub(crate) unsafe extern "C" fn history_listed(
    _: *mut c_void,
    profile: bc::bc_id,
    request: u64,
    pages: *const bc::bc_history_page,
    count: usize,
    more: bool,
) {
    let pages = match count {
        0 => &[][..],
        count => unsafe { std::slice::from_raw_parts(pages, count) },
    };
    let text = |text: *const c_char| -> SharedString {
        match text.is_null() {
            true => SharedString::default(),
            false => unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
                .into(),
        }
    };
    let pages: Vec<browser::shell::Visited> = (pages.iter())
        .map(|page| browser::shell::Visited {
            url: text(page.url),
            title: text(page.title),
            visited: page.last_visit as f64 / 1000.,
        })
        .collect();
    log!(
        "browser: history listed {} for request {request} of profile {profile}, more {more}",
        pages.len()
    );
    update_app_later(move |cx| {
        update_shells_in(cx, |shell, cx| {
            shell.history_listed(profile, request, pages.clone(), more, cx)
        })
    });
}

pub(crate) unsafe extern "C" fn addresses_added(_: *mut c_void, profile: bc::bc_id, added: usize) {
    log!("browser: addresses added {added} to profile {profile}");
    update_app_later(move |cx| import_host::addresses_added(added, cx));
}

pub(crate) fn logins(logins: *const bc::bc_login, count: usize) -> Vec<passwords::Login> {
    let string = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let logins = match count {
        0 => &[][..],
        count => unsafe { std::slice::from_raw_parts(logins, count) },
    };
    (logins.iter())
        .map(|login| passwords::Login {
            site: string(login.site),
            username: string(login.username),
            never: login.never,
            key: string(login.key),
        })
        .collect()
}

pub(crate) unsafe extern "C" fn profile_autofill_changed(
    _: *mut c_void,
    profile: bc::bc_id,
    entries: *const bc::bc_autofill_entry,
    count: usize,
) {
    let entries = match count {
        0 => &[][..],
        count => unsafe { std::slice::from_raw_parts(entries, count) },
    };
    let cards = entries.iter().filter(|entry| entry.card).count();
    log!(
        "browser: autofill {profile}: {} addresses, {cards} cards",
        entries.len() - cards
    );
}

pub(crate) unsafe extern "C" fn profile_logins_changed(
    _: *mut c_void,
    profile: bc::bc_id,
    list: *const bc::bc_login,
    count: usize,
) {
    let list = logins(list, count);
    log!(
        "browser: passwords {profile}: {}",
        passwords::describe(&list)
    );
}

pub(crate) unsafe extern "C" fn sync_changed(_: *mut c_void, state: *const bc::bc_sync_state) {
    let Some(state) = (unsafe { state.as_ref() }) else {
        return;
    };
    let status = match state.status as u32 {
        bc::BC_SYNC_SIGNING_IN => account::Status::SigningIn,
        bc::BC_SYNC_FIRST_DEVICE => account::Status::FirstDevice,
        bc::BC_SYNC_NEEDS_SECRET => account::Status::NeedsSecret,
        bc::BC_SYNC_PAIRING => account::Status::Pairing,
        bc::BC_SYNC_ON => account::Status::On,
        _ => account::Status::SignedOut,
    };
    let problem = match state.problem as u32 {
        bc::BC_SYNC_PROBLEM_WRONG_WORDS => Some(account::Problem::WrongWords),
        bc::BC_SYNC_PROBLEM_DECLINED => Some(account::Problem::Declined),
        bc::BC_SYNC_PROBLEM_EXPIRED => Some(account::Problem::Expired),
        bc::BC_SYNC_PROBLEM_REMOVED => Some(account::Problem::Removed),
        bc::BC_SYNC_PROBLEM_SERVER => Some(account::Problem::Server),
        _ => None,
    };
    let state = account::State {
        status,
        problem,
        server: core_text(state.server),
        default_server: state.default_server,
        email: core_text(state.email),
        code: core_text(state.code),
        settings: state.settings,
        extensions: state.extensions,
        google: state.google,
        google_email: core_text(state.google_email),
        google_remove_failed: state.google_remove_failed,
    };
    if CX.with_borrow(Option::is_none) {
        SYNC_STATE.set(Some(state));
        return;
    }
    update_app_later(move |cx| settings::sync_changed(state, cx));
}

pub(crate) unsafe extern "C" fn settings_changed(_: *mut c_void, settings: *const bc::bc_settings) {
    let Some(settings) = (unsafe { settings.as_ref() }) else {
        return;
    };
    if !browser::user_settings::take_from_core(settings) {
        return;
    }
    update_app_later(|cx| {
        little_windows_followed(cx);
        settings::look_followed(cx);
    });
}

pub(crate) unsafe extern "C" fn sync_records_changed(
    _: *mut c_void,
    kind: i32,
    records: *const bc::bc_sync_record,
    count: usize,
) {
    if kind != bc_safe::SYNC_RECORDS_SETTINGS {
        return;
    }
    let records = match count {
        0 => &[][..],
        count => unsafe { std::slice::from_raw_parts(records, count) },
    };
    let came: Vec<_> = (records.iter())
        .filter(|record| !record.bytes.is_null())
        .filter_map(|record| {
            let bytes = unsafe { std::slice::from_raw_parts(record.bytes, record.size) };
            browser::user_settings::sync::Entity::decode(bytes)
        })
        .collect();
    if browser::user_settings::take_synced(&came) {
        update_app_later(|cx| {
            little_windows_followed(cx);
            settings::look_followed(cx);
        });
    }
}

pub(crate) unsafe extern "C" fn sync_pairing_asked(
    _: *mut c_void,
    pairing: *const bc::bc_sync_pairing,
) {
    let Some(pairing) = (unsafe { pairing.as_ref() }) else {
        log!("browser: pairing withdrawn");
        update_app_later(dialog::withdraw_account);
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |since| since.as_secs_f64() * 1e3);
    let mut day_starts = [0.; 4];
    unsafe { platform::host_day_starts(day_starts.as_mut_ptr()) };
    let asked_at = if pairing.asked_at > 0. {
        pairing.asked_at
    } else {
        now
    };
    let signed_in = match pairing.signed_in_at > 0. {
        true => account::since(now - pairing.signed_in_at),
        false => String::new(),
    };
    let pairing = account::Pairing {
        id: core_text(pairing.id),
        name: core_text(pairing.name),
        os: core_text(pairing.os),
        code: core_text(pairing.code),
        asked: account::clock(asked_at, day_starts[0]).into(),
        signed_in: signed_in.into(),
    };
    log!("browser: pairing asked");
    update_app_later(move |cx| {
        let id = pairing.id.to_string();
        let answered = Box::new(move |add, _: &mut App| bc_safe::sync_answer_pairing(&id, add));
        dialog::ask_account(account::pairing_question(&pairing), answered, cx);
    });
}

pub(crate) unsafe extern "C" fn sync_devices_changed(
    _: *mut c_void,
    devices: *const bc::bc_sync_device,
    count: usize,
) {
    let _ = devices;
    log!("browser: sync devices {count}");
}

pub(crate) unsafe extern "C" fn passwords_imported(
    _: *mut c_void,
    profile: bc::bc_id,
    result: i32,
    imported: usize,
    conflicted: usize,
    skipped: usize,
) {
    let passwords = match result as u32 {
        bc::BC_PASSWORDS_IMPORTED => browser::import::Passwords::Imported {
            imported,
            conflicted,
            skipped,
        },
        bc::BC_PASSWORDS_IMPORT_UNREADABLE => browser::import::Passwords::Unreadable,
        bc::BC_PASSWORDS_IMPORT_NOT_EXPORT => browser::import::Passwords::NotExport,
        bc::BC_PASSWORDS_IMPORT_TOO_LARGE => browser::import::Passwords::TooLarge,
        _ => browser::import::Passwords::Failed,
    };
    update_app_later(move |cx| import_host::passwords_imported(profile, passwords, cx));
}
