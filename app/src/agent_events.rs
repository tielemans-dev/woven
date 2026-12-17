use super::*;

pub(crate) unsafe extern "C" fn agent_activity(
    _: *mut c_void,
    entry: *const bc::bc_agent_activity,
) {
    let entry = unsafe { &*entry };
    let text = |text| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let (agent, action, refused) = (text(entry.agent), text(entry.action), text(entry.refused));
    let named = (!entry.site.is_null()).then(|| text(entry.site));
    let about = match named.as_deref().map(browser::agents::named_site) {
        Some(host) if !host.is_empty() => format!(" site={host}"),
        _ => String::new(),
    };
    let tab = entry.tab;
    browser::agents::tools::log_activity(&agent, tab, &action, &about, &refused);
    if !agents_core::calling() {
        agents_core::update(move |agents, cx| {
            agents.checked(&agent, tab, &action, &refused, named.as_deref(), cx)
        });
    }
}

pub(crate) unsafe extern "C" fn agent_session_ended(
    _: *mut c_void,
    agent: *const c_char,
    tab: bc::bc_id,
    why: c_int,
) {
    let agent = unsafe { CStr::from_ptr(agent) }
        .to_string_lossy()
        .into_owned();
    let why = match why as u32 {
        bc::BC_AGENT_SESSION_DISCONNECTED => "disconnected",
        bc::BC_AGENT_SESSION_RELEASED => "released",
        bc::BC_AGENT_SESSION_TAKEN_BACK => "taken back",
        bc::BC_AGENT_SESSION_PASSKEY => "passkey",
        _ => "ended",
    };
    log!("browser: agent session ended {agent} {tab} {why}");
    update_app_later(move |cx| {
        if let Some(agents) = browser::agents::global(cx) {
            agents.update(cx, |agents, cx| agents.session_ended(&agent, tab, why, cx));
        }
    });
}

pub(crate) unsafe extern "C" fn agent_page_done(
    _: *mut c_void,
    tab: bc::bc_id,
    request: u64,
    text: *const c_char,
    error: bool,
    failure: c_int,
) {
    let text = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    match error {
        true => log!(
            "browser: agent page {tab} {request} error: {}",
            browser::agents::page::clip(&browser::agents::page::one_line(&text), 10_000)
        ),
        false => log!("browser: agent page {tab} {request} {}", text.len()),
    }
    let error = error.then(|| agents_core::failure_of(failure));
    agents_core::update(move |agents, cx| agents.page_done(request, text, error, cx));
}

pub(crate) unsafe extern "C" fn agent_page_element(
    _: *mut c_void,
    tab: bc::bc_id,
    request: u64,
    b: bc::bc_rect,
) {
    log!(
        "browser: agent element {tab} {request} at {} {} {} {}",
        b.x,
        b.y,
        b.width,
        b.height
    );
    let element = Bounds::new(
        point(px(b.x as f32), px(b.y as f32)),
        size(px(b.width as f32), px(b.height as f32)),
    );
    agents_core::update(move |agents, cx| {
        let Some(tag) = agents.ref_of(tab, request, cx) else {
            return;
        };
        crate::browser_windows::update_shells_in(cx, |shell, cx| {
            shell.agent_pointing(tab, tag.clone().into(), element, cx);
        });
    });
}

pub(crate) unsafe extern "C" fn tab_text(
    _: *mut c_void,
    tab: bc::bc_id,
    request: u64,
    text: *const c_char,
) {
    if woven2::reader::owns(request) {
        let text = (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_bytes());
        let snapshot = woven2::reader::Snapshot::new(text);
        update_app_later(move |cx| woven2::reader::ready(tab, request, snapshot, cx));
        return;
    }
    let text = (!text.is_null()).then(|| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    });
    log!(
        "browser: tab text {tab} {request} {}",
        text.as_ref().map_or(0, String::len)
    );
    agents_core::update(move |agents, cx| agents.text_read(request, text, cx));
}

pub(crate) unsafe extern "C" fn held_page(
    _: *mut c_void,
    tab: bc::bc_id,
    page: *const bc::bc_held_page,
) {
    let page = unsafe { &*page };
    let page = browser::agents::HeldPage {
        document: page.document,
        password: page.password,
        one_time_code: page.one_time_code,
        captcha: page.captcha,
    };
    update_app_later(move |cx| browser::agents::held_page(tab, page, cx));
}

pub(crate) unsafe extern "C" fn held_files_chosen(_: *mut c_void, tab: bc::bc_id) {
    update_app_later(move |cx| browser::agents::held_files_chosen(tab, cx));
}
