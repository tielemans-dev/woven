use super::*;
use browser::bc_safe;

pub(crate) fn has_share_sheet() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

pub(crate) fn share_page(window: &BrowserWindow, url: &str, title: &str, frame: Bounds<Pixels>) {
    let (Ok(url), Ok(title)) = (CString::new(url), CString::new(title)) else {
        return;
    };
    let frame = rect(frame);
    let (x, y, width, height) = (frame.x, frame.y, frame.width, frame.height);
    let (url, title) = (url.as_ptr(), title.as_ptr());
    unsafe { platform::host_share(window.ui_view, x, y, width, height, url, title) };
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn ask(message: &str, detail: &str, buttons: &[&str], returns: bool) -> usize {
    let text = |text: &str| CString::new(text).unwrap_or_default();
    let (message, detail) = (text(message), text(detail));
    let buttons: Vec<CString> = buttons.iter().map(|button| text(button)).collect();
    let pointers: Vec<*const c_char> = buttons.iter().map(|button| button.as_ptr()).collect();
    let chosen = unsafe {
        platform::host_ask(
            message.as_ptr(),
            detail.as_ptr(),
            pointers.as_ptr(),
            pointers.len(),
            returns,
        )
    };
    usize::try_from(chosen).unwrap_or(usize::MAX)
}

pub(crate) fn use_system_engine(tab: u64) {
    let used = bc_safe::tab_set_system_engine(tab, true);
    log!(
        "browser: system engine {tab} {}",
        if used { "on" } else { "refused" }
    );
}

pub(crate) fn leave_system_engine(tab: u64) {
    bc_safe::tab_set_system_engine(tab, false);
}

pub(crate) unsafe extern "C" fn tab_site_controls(
    _: *mut c_void,
    tab: bc::bc_id,
    controls: *const bc::bc_site_controls,
) {
    let controls = unsafe { &*controls };
    let string = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let value = |value: u32| match value {
        bc::BC_SITE_ALLOW => site_controls::Value::Allow,
        bc::BC_SITE_BLOCK => site_controls::Value::Block,
        _ => site_controls::Value::Ask,
    };
    let bit = |each: site_controls::Value| match each {
        site_controls::Value::Allow => bc::BC_SITE_ALLOW,
        site_controls::Value::Block => bc::BC_SITE_BLOCK,
        site_controls::Value::Ask => bc::BC_SITE_ASK,
    };
    let permissions = match controls.count {
        0 => &[][..],
        count => unsafe { std::slice::from_raw_parts(controls.permissions, count) },
    };
    let site = site_controls::Site {
        site: string(controls.site),
        connection: match controls.connection as u32 {
            bc::BC_CONNECTION_SECURE => site_controls::Connection::Secure,
            bc::BC_CONNECTION_INTERNAL => site_controls::Connection::Internal,
            _ => site_controls::Connection::NotSecure,
        },
        connection_summary: string(controls.connection_summary),
        certificate: controls.certificate,
        permissions: permissions
            .iter()
            .map(|permission| site_controls::Permission {
                kind: permission.type_,
                key: string(permission.key),
                name: string(permission.name),
                value: value(permission.value as u32),
                state: string(permission.state),
                choices: (site_controls::Value::ALL.into_iter())
                    .filter(|&each| permission.choices & (1 << bit(each)) != 0)
                    .collect(),
                embargoed: permission.choices & bc::BC_SITE_EMBARGOED != 0,
            })
            .collect(),
        reset: Some(string(controls.reset)).filter(|reset| !reset.is_empty()),
        system_engine: match (controls.system_engine, controls.system_engine_offered) {
            (true, _) => Some(true),
            (false, true) => Some(false),
            (false, false) => None,
        },
        ad_blocking: match controls.ad_blocking as u32 {
            bc::BC_AD_BLOCKING_ON => Some(true),
            bc::BC_AD_BLOCKING_OFF => Some(false),
            _ => None,
        },
        ad_blocked: string(controls.ad_blocked),
        developer_mode: match controls.developer_mode as u32 {
            bc::BC_DEVELOPER_MODE_ON => Some(true),
            bc::BC_DEVELOPER_MODE_OFF => Some(false),
            _ => None,
        },
        logins: logins(controls.logins, controls.login_count),
        devices: (match controls.device_count {
            0 => &[][..],
            count => unsafe { std::slice::from_raw_parts(controls.devices, count) },
        })
        .iter()
        .map(|device| site_controls::Device {
            name: string(device.name),
            kind: string(device.kind),
            glyph: match device.type_ as u32 {
                bc::BC_DEVICE_SERIAL => shell::DeviceKind::Serial,
                bc::BC_DEVICE_HID => shell::DeviceKind::Hid,
                bc::BC_DEVICE_BLUETOOTH => shell::DeviceKind::Bluetooth,
                _ => shell::DeviceKind::Usb,
            },
            removable: device.removable,
        })
        .collect(),
        boostable: false,
        boost: None,
        arrangement_misfits: None,
        arrangement_off: None,
        recent: None,
        sensitive: None,
    };
    update_app(|cx| {
        let shell = tab_window(tab, cx).and_then(|window| window.shell.upgrade());
        let ((boostable, boost), (misfits, off), recent, private) =
            shell.map_or(((false, None), (None, None), None, true), |shell| {
                let shell = shell.read(cx);
                let recent = shell.recent_switch(tab, cx);
                let private = shell.private();
                (
                    shell.boost_state(tab),
                    shell.arrangement_note(tab),
                    recent,
                    private,
                )
            });
        let agents = browser::agents::global(cx).filter(|_| !private);
        let sensitive = agents.and_then(|agents| agents.read(cx).tab_sensitive(tab, cx));
        let floating = match controls.picture_in_picture as u32 {
            bc::BC_PICTURE_IN_PICTURE_ENTER => Some(false),
            bc::BC_PICTURE_IN_PICTURE_EXIT => Some(true),
            _ => None,
        };
        crate::woven2::site_read(tab, &site, floating, cx);
        let site = site_controls::Site {
            boostable,
            boost,
            arrangement_misfits: misfits.map(Into::into),
            arrangement_off: off.map(Into::into),
            recent,
            sensitive,
            ..site
        };
        site_controls::changed(tab, site, cx)
    });
}

pub(crate) unsafe extern "C" fn tab_offer_changed(
    _: *mut c_void,
    tab: bc::bc_id,
    offer: *const bc::bc_offer,
) {
    let offer = (!offer.is_null()).then(|| {
        let offer = unsafe { &*offer };
        let string = |text: *const c_char| -> SharedString {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
                .into()
        };
        let usernames = match offer.username_count {
            0 => Vec::new(),
            count => unsafe { std::slice::from_raw_parts(offer.usernames, count) }
                .iter()
                .map(|username| string(*username))
                .collect(),
        };
        let never = string(offer.never);
        let details = string(offer.details);
        offer::Offer {
            kind: match offer.kind as u32 {
                bc::BC_OFFER_KIND_PASSWORD_UPDATE => offer::Kind::Update,
                bc::BC_OFFER_KIND_ADDRESS => offer::Kind::Address,
                bc::BC_OFFER_KIND_CARD => offer::Kind::Card,
                _ => offer::Kind::Save,
            },
            title: string(offer.title),
            site: string(offer.site),
            username: string(offer.username),
            usernames,
            password_length: offer.password_length,
            accept: string(offer.accept),
            decline: string(offer.decline),
            never: (!never.is_empty()).then_some(never),
            details: details
                .lines()
                .map(|line| line.to_string().into())
                .collect(),
        }
    });
    update_app(|cx| offer::changed(tab, offer, cx));
}

pub(crate) unsafe extern "C" fn tab_passwords_changed(
    _: *mut c_void,
    tab: bc::bc_id,
    passwords: c_int,
) {
    let key = match passwords as u32 {
        bc::BC_PASSWORDS_SAVED => Some(passwords::Key::Saved),
        bc::BC_PASSWORDS_OFFER => Some(passwords::Key::Offer),
        _ => None,
    };
    let words = key.map_or("none".into(), |key| format!("{key:?}").to_lowercase());
    log!("browser: key {tab} {words}");
    update_shells(|shell, cx| shell.set_key(tab, key, cx));
}

pub(crate) fn answer_page_dialog(tab: u64, id: u64, reply: shell::PageReply) {
    bc_safe::tab_answer_dialog(
        tab,
        id,
        reply.accept,
        &reply.text,
        &reply.password,
        reply.checked,
    );
}

pub(crate) unsafe extern "C" fn tab_dialog(
    _: *mut c_void,
    tab: bc::bc_id,
    asked: *const bc::bc_page_dialog,
) {
    let text = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let dialog = unsafe { asked.as_ref() }.map(|asked| shell::PageDialog {
        id: asked.id,
        kind: match asked.kind as u32 {
            bc::BC_DIALOG_CONFIRM => shell::DialogKind::Confirm,
            bc::BC_DIALOG_PROMPT => shell::DialogKind::Prompt,
            bc::BC_DIALOG_LEAVE => shell::DialogKind::Leave,
            bc::BC_DIALOG_SIGN_IN => shell::DialogKind::SignIn,
            bc::BC_DIALOG_OPEN_APP => shell::DialogKind::OpenApp,
            _ => shell::DialogKind::Alert,
        },
        title: text(asked.title),
        message: text(asked.message),
        text: text(asked.text),
        accept: text(asked.accept),
        cancel: text(asked.cancel),
        check: text(asked.check),
        username: text(asked.username),
        password: text(asked.password),
        filled: None,
    });
    match &dialog {
        Some(_) if browser::title_log::protected(tab) => {
            log!("browser: page {tab} dialog (private step)")
        }
        Some(dialog) => log!(
            "browser: page {tab} dialog {:?} {}",
            dialog.kind,
            dialog.title
        ),
        None => log!("browser: page {tab} dialog none"),
    }
    let kind = dialog.as_ref().map(|dialog| dialog.kind);
    let message = dialog.as_ref().map(|dialog| dialog.message.clone());
    update_shells(|shell, cx| shell.set_page_dialog(tab, dialog.clone(), cx));
    update_app(|cx| browser::agents::page_dialog(tab, kind, &message.unwrap_or_default(), cx));
}

pub(crate) unsafe extern "C" fn tab_dialog_filled(
    _: *mut c_void,
    tab: bc::bc_id,
    dialog: bc::bc_id,
    username: *const c_char,
    password: *const c_char,
) {
    if username.is_null() || password.is_null() {
        return;
    }
    let text = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let (username, password) = (text(username), text(password));
    log!("browser: page {tab} dialog {dialog} has a saved sign-in");
    update_shells(|shell, _| {
        shell.fill_page_dialog(tab, dialog, username.clone(), password.clone())
    });
    update_app(|cx| dialog::fill_page((tab, dialog), vec![username, password], cx));
}

pub(crate) unsafe extern "C" fn tab_permission_asked(
    _: *mut c_void,
    tab: bc::bc_id,
    site: *const c_char,
    permissions: *const *const c_char,
    count: usize,
) {
    let string = |text: *const c_char| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let permissions: Vec<String> = match count {
        0 => Vec::new(),
        _ => unsafe { std::slice::from_raw_parts(permissions, count) }
            .iter()
            .map(|permission| string(*permission))
            .collect(),
    };
    let question = match count {
        0 => {
            log!("browser: page {tab} asks nothing");
            None
        }
        _ => {
            let site = string(site);
            log!(
                "browser: page {tab} asks {site} to {}",
                permissions.join("; ")
            );
            Some(shell::Question {
                site: site.into(),
                permissions: permissions.into_iter().map(Into::into).collect(),
            })
        }
    };
    let quiet = count > 0 && bc_safe::tab_permission_quiet(tab);
    update_shells(|shell, cx| shell.set_question_quiet(tab, question.clone(), quiet, cx));
}

pub(crate) unsafe extern "C" fn tab_popups_blocked(_: *mut c_void, tab: bc::bc_id, blocked: usize) {
    log!("browser: page {tab} has {blocked} pop-ups blocked");
    update_shells(|shell, cx| shell.set_blocked_popups(tab, blocked, cx));
}

pub(crate) unsafe extern "C" fn tab_cast(
    _: *mut c_void,
    tab: bc::bc_id,
    header: *const c_char,
    devices: *const bc::bc_cast_device,
    count: usize,
) {
    let string = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let cast = (!header.is_null()).then(|| {
        let devices = match count {
            0 => &[][..],
            _ => unsafe { std::slice::from_raw_parts(devices, count) },
        };
        shell::Cast {
            header: string(header),
            devices: (devices.iter())
                .map(|device| shell::CastDevice {
                    id: string(device.id),
                    name: string(device.name),
                    state: match device.state as u32 {
                        bc::BC_CAST_AVAILABLE => shell::CastState::Available,
                        bc::BC_CAST_CONNECTING => shell::CastState::Connecting,
                        bc::BC_CAST_CONNECTED => shell::CastState::Connected,
                        bc::BC_CAST_DISCONNECTING => shell::CastState::Disconnecting,
                        _ => shell::CastState::Unavailable,
                    },
                    status: string(device.status),
                })
                .collect(),
        }
    });
    match &cast {
        Some(cast) => {
            let devices: Vec<String> = (cast.devices.iter())
                .map(|device| format!("{} {:?}", device.name, device.state))
                .collect();
            log!(
                "browser: cast {tab} {} devices {}",
                cast.header,
                devices.len()
            );
            for device in devices {
                log!("browser: cast {tab} device {device}");
            }
        }
        None => log!("browser: cast {tab} closed"),
    }
    update_shells(|shell, cx| shell.set_cast(tab, cast.clone(), cx));
}

pub(crate) unsafe extern "C" fn tab_chooser(
    _: *mut c_void,
    tab: bc::bc_id,
    site: *const c_char,
    kind: i32,
    devices: *const bc::bc_chooser_device,
    count: usize,
    scan: i32,
) {
    let string = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let chooser = (!site.is_null()).then(|| {
        let devices = match count {
            0 => &[][..],
            _ => unsafe { std::slice::from_raw_parts(devices, count) },
        };
        shell::Chooser {
            site: string(site),
            kind: match kind as u32 {
                bc::BC_DEVICE_SERIAL => shell::DeviceKind::Serial,
                bc::BC_DEVICE_HID => shell::DeviceKind::Hid,
                bc::BC_DEVICE_BLUETOOTH => shell::DeviceKind::Bluetooth,
                _ => shell::DeviceKind::Usb,
            },
            devices: (devices.iter())
                .map(|device| shell::ChooserDevice {
                    id: string(device.id),
                    name: string(device.name),
                    detail: string(device.detail),
                })
                .collect(),
            scan: match scan as u32 {
                bc::BC_SCAN_SCANNING => shell::Scan::Scanning,
                bc::BC_SCAN_STOPPED => shell::Scan::Stopped,
                bc::BC_SCAN_OFF => shell::Scan::Off,
                bc::BC_SCAN_DENIED => shell::Scan::Denied,
                _ => shell::Scan::Live,
            },
        }
    });
    match &chooser {
        Some(chooser) => {
            log!(
                "browser: chooser {tab} {} {:?} {:?} devices {}",
                chooser.site,
                chooser.kind,
                chooser.scan,
                chooser.devices.len()
            );
            for device in &chooser.devices {
                log!(
                    "browser: chooser {tab} device {} ({})",
                    device.name,
                    device.detail
                );
            }
        }
        None => log!("browser: chooser {tab} ended"),
    }
    update_shells(|shell, cx| shell.set_chooser(tab, chooser.clone(), cx));
}

pub(crate) unsafe extern "C" fn tab_pair(
    _: *mut c_void,
    tab: bc::bc_id,
    device: *const c_char,
    kind: i32,
    passkey: *const c_char,
) {
    let string = |text: *const c_char| -> SharedString {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
            .into()
    };
    let pair = (!device.is_null()).then(|| shell::Pair {
        device: string(device),
        kind: match kind as u32 {
            bc::BC_PAIR_PIN => shell::PairKind::Pin,
            bc::BC_PAIR_PASSKEY if !passkey.is_null() => shell::PairKind::Passkey(string(passkey)),
            _ => shell::PairKind::Confirm,
        },
    });
    match &pair {
        Some(pair) => log!("browser: pair {tab} {} {:?}", pair.device, pair.kind),
        None => log!("browser: pair {tab} ended"),
    }
    update_shells(|shell, cx| shell.set_pair(tab, pair.clone(), cx));
}

pub(crate) unsafe extern "C" fn tab_page_menu(
    _: *mut c_void,
    window: bc::bc_id,
    tab: bc::bc_id,
    x: f64,
    y: f64,
    items: *const bc::bc_page_menu_item,
    count: usize,
) {
    if window == 0 {
        log!("browser: page menu {tab} gone");
        update_app(menu::dismissed);
        return;
    }
    let items = match count {
        0 => &[][..],
        _ => unsafe { std::slice::from_raw_parts(items, count) },
    };
    let items: Vec<shell::PageMenuItem> = (items.iter())
        .map(|item| shell::PageMenuItem {
            command: item.command,
            title: unsafe { CStr::from_ptr(item.title) }
                .to_string_lossy()
                .into_owned()
                .into(),
            parent: usize::try_from(item.parent).ok(),
            enabled: item.enabled,
            checked: item.checked,
        })
        .collect();
    log!("browser: page menu {tab} at {x:.0},{y:.0}");
    let at = point(px(x as f32), px(y as f32));
    if update_window(window, |shell, cx| shell.show_page_menu(tab, items, at, cx)).is_none() {
        bc_safe::tab_close_page_menu(tab, 0);
    }
}

pub(crate) unsafe extern "C" fn tab_media_unsupported(
    _: *mut c_void,
    tab: bc::bc_id,
    key_system: *const c_char,
) {
    let key_system = unsafe { CStr::from_ptr(key_system) }
        .to_string_lossy()
        .into_owned();
    match key_system.is_empty() {
        true => log!("browser: page {tab} needs nothing"),
        false => log!("browser: page {tab} needs {key_system}"),
    }
    update_shells(|shell, cx| shell.set_media_unsupported(tab, &key_system, cx));
    update_app(|cx| link_preview::media_unsupported(tab, &key_system, cx));
}

pub(crate) unsafe extern "C" fn widevine_changed(_: *mut c_void, state: c_int) {
    log!(
        "browser: widevine state {}",
        Widevine::from_core(state).name()
    );
    update_app_later(|cx| {
        let shells: Vec<_> = WINDOWS
            .with_borrow(|windows| windows.iter().map(|window| window.shell.clone()).collect());
        for shell in shells {
            shell.update(cx, |_, cx| cx.notify()).ok();
        }
    });
}

pub(crate) unsafe extern "C" fn window_suggestions(
    _: *mut c_void,
    window: bc::bc_id,
    text: *const c_char,
    suggestions: *const bc::bc_suggestion,
    count: usize,
) {
    if window != front().0 {
        return;
    }
    let string = |text: *const c_char| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let suggestions = match count {
        0 => &[][..],
        _ => unsafe { std::slice::from_raw_parts(suggestions, count) },
    };
    let rows = suggestions
        .iter()
        .map(|suggestion| browser::suggestions::Suggestion {
            url: string(suggestion.url),
            text: string(suggestion.text).into(),
        })
        .collect();
    let text = string(text);
    update_app(|cx| crate::woven2::suggested(text, rows, cx));
}
