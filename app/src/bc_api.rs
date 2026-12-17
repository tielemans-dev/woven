use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::{offset_of, size_of};
use std::sync::OnceLock;

use crate::bc;

struct Table {
    api: *const bc::bc_api,
    size: usize,
}

unsafe impl Send for Table {}
unsafe impl Sync for Table {}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut size = 0;
        let api = unsafe { bc::bc_get_api(&mut size) };
        Table {
            api,
            size: if api.is_null() { 0 } else { size as usize },
        }
    })
}

macro_rules! entries {
    ($($name:ident: $kind:ty;)*) => {$(
        pub fn $name() -> Option<$kind> {
            let table = table();
            if offset_of!(bc::bc_api, $name) + size_of::<Option<$kind>>() > table.size {
                return None;
            }
            unsafe { std::ptr::addr_of!((*table.api).$name).read() }
        }
    )*};
}

pub type ProfileSearchUrl =
    unsafe extern "C" fn(bc::bc_id, *const c_char, *mut c_char, usize) -> usize;

pub type WindowIsTiled = unsafe extern "C" fn(bc::bc_id) -> bool;

pub type Kept = unsafe extern "C" fn(bc::bc_id, *mut c_char, usize) -> usize;

pub type Keep = unsafe extern "C" fn(bc::bc_id, *const c_char);

pub type NodeKey = unsafe extern "C" fn(bc::bc_id, *mut c_char, usize) -> usize;

pub type KeyNode = unsafe extern "C" fn(*const c_char) -> bc::bc_id;

pub type ProfileLines = unsafe extern "C" fn(bc::bc_id, *mut c_char, usize) -> usize;

pub type ForgetAppOpen = unsafe extern "C" fn(bc::bc_id, *const c_char, *const c_char);

pub type ResetZoom = unsafe extern "C" fn(bc::bc_id, *const c_char);

pub type TabZoomPercent = unsafe extern "C" fn(bc::bc_id) -> i32;

pub type CookieNoticesHidden = unsafe extern "C" fn() -> bool;

pub type SetCookieNoticesHidden = unsafe extern "C" fn(bool);
pub type AgentPageTools =
    unsafe extern "C" fn(*const c_char, bc::bc_id, *mut c_char, usize) -> usize;

pub type PageToolDone = unsafe extern "C" fn(*mut c_void, *const c_char);

pub type AgentUsePageTool = unsafe extern "C" fn(
    *const c_char,
    bc::bc_id,
    *const c_char,
    *const c_char,
    Option<PageToolDone>,
    *mut c_void,
) -> bool;

pub type RestorePinnedUrls = unsafe extern "C" fn() -> bool;

pub type SetRestorePinnedUrls = unsafe extern "C" fn(bool);

entries! {
    kept: Kept;
    keep: Keep;
    node_key: NodeKey;
    key_node: KeyNode;
    window_is_tiled: WindowIsTiled;
    profile_search_url: ProfileSearchUrl;
    profile_app_opens: ProfileLines;
    profile_forget_app_open: ForgetAppOpen;
    profile_zoomed_sites: ProfileLines;
    profile_reset_zoom: ResetZoom;
    tab_zoom_percent: TabZoomPercent;
    cookie_notices_hidden: CookieNoticesHidden;
    set_cookie_notices_hidden: SetCookieNoticesHidden;
    agent_page_tools: AgentPageTools;
    agent_use_page_tool: AgentUsePageTool;
    restore_pinned_urls: RestorePinnedUrls;
    set_restore_pinned_urls: SetRestorePinnedUrls;
    tab_split_layout: ProfileLines;
    tab_set_split_layout: unsafe extern "C" fn(bc::bc_id, *const c_char) -> bool;
    tab_split_beside: unsafe extern "C" fn(bc::bc_id, bc::bc_id, bool, bool) -> bool;
    tab_menu_selection: ProfileLines;
    page_protections: unsafe extern "C" fn() -> u32;
    agent_page_cancel: unsafe extern "C" fn(*const c_char, bc::bc_id, u64) -> bool;
    archive_clear_profile: unsafe extern "C" fn(bc::bc_id) -> bc::bc_id;
}

pub fn clear_profile_archive(profile: bc::bc_id) -> Option<bc::bc_id> {
    let clear = archive_clear_profile()?;
    Some(unsafe { clear(profile) })
}

pub fn cancel_agent_page(agent: &str, tab: bc::bc_id, request: u64) -> bool {
    let (Some(cancel), Ok(agent)) = (agent_page_cancel(), CString::new(agent)) else {
        return false;
    };
    unsafe { cancel(agent.as_ptr(), tab, request) }
}

pub fn has_page_protection(flag: u32) -> bool {
    page_protections().is_some_and(|read| unsafe { read() & flag == flag })
}

pub fn menu_selection(tab: u64) -> Option<String> {
    let read = tab_menu_selection()?;
    let mut buffer = vec![0u8; 65537];
    let count = unsafe { read(tab, buffer.as_mut_ptr().cast(), buffer.len()) };
    if count == 0 || count >= buffer.len() {
        return None;
    }
    buffer.truncate(count);
    String::from_utf8(buffer).ok().filter(|s| !s.contains('\0'))
}

pub fn split_layout(tab: u64) -> String {
    let Some(read) = tab_split_layout() else {
        return String::new();
    };
    let mut s = [0u8; 8];
    let n = unsafe { read(tab, s.as_mut_ptr().cast(), s.len()) };
    s.get(..n)
        .and_then(|s| std::str::from_utf8(s).ok())
        .unwrap_or_default()
        .into()
}

pub fn apply_split_layout(tab: u64, layout: &str) {
    if let Some(set) = tab_set_split_layout()
        && let Ok(s) = CString::new(layout)
    {
        unsafe {
            set(tab, s.as_ptr());
        }
    }
}

pub fn split_beside(tab: u64, with: u64, before: bool, stacked: bool) -> bool {
    if let Some(join) = tab_split_beside() {
        return unsafe { join(tab, with, before, stacked) };
    }
    use browser::bc_safe;
    let joined = bc_safe::tab_split_with(tab, with, before);
    if joined && stacked {
        bc_safe::tab_set_split_stacked(tab, true);
    }
    joined
}

const KEPT_MOST: usize = 16 * 1024;

pub fn read_kept(window: bc::bc_id) -> String {
    let Some(kept) = kept() else {
        return String::new();
    };
    let mut text = vec![0u8; KEPT_MOST + 1];
    let length = unsafe { kept(window, text.as_mut_ptr().cast(), text.len()) };
    text.truncate(length.min(KEPT_MOST));
    String::from_utf8(text).unwrap_or_default()
}

pub fn write_kept(window: bc::bc_id, text: &str) {
    let (Some(keep), Ok(text)) = (keep(), std::ffi::CString::new(text)) else {
        return;
    };
    unsafe { keep(window, text.as_ptr()) };
}

pub fn key_of(id: bc::bc_id) -> Option<String> {
    let node_key = node_key()?;
    let mut key = [0u8; 64];
    let length = unsafe { node_key(id, key.as_mut_ptr().cast(), key.len()) };
    (length > 0 && length < key.len()).then(|| String::from_utf8_lossy(&key[..length]).into_owned())
}

pub fn node_of(key: &str) -> Option<bc::bc_id> {
    let key_node = key_node()?;
    let key = std::ffi::CString::new(key).ok()?;
    Some(unsafe { key_node(key.as_ptr()) }).filter(|&id| id != 0)
}

fn lines(copy: Option<ProfileLines>, profile: bc::bc_id) -> String {
    let Some(copy) = copy else {
        return String::new();
    };
    let length = unsafe { copy(profile, std::ptr::null_mut(), 0) };
    let mut text = vec![0u8; length + 1];
    unsafe { copy(profile, text.as_mut_ptr().cast(), text.len()) };
    text.truncate(length);
    String::from_utf8_lossy(&text).into_owned()
}

pub fn app_opens(profile: bc::bc_id) -> String {
    lines(profile_app_opens(), profile)
}

pub fn forget_app_open(profile: bc::bc_id, origin: &str, scheme: &str) {
    let (Some(forget), Ok(origin), Ok(scheme)) = (
        profile_forget_app_open(),
        std::ffi::CString::new(origin),
        std::ffi::CString::new(scheme),
    ) else {
        return;
    };
    unsafe { forget(profile, origin.as_ptr(), scheme.as_ptr()) };
}

pub fn zoomed_sites(profile: bc::bc_id) -> String {
    lines(profile_zoomed_sites(), profile)
}

pub fn reset_zoom(profile: bc::bc_id, host: &str) {
    let (Some(reset), Ok(host)) = (profile_reset_zoom(), std::ffi::CString::new(host)) else {
        return;
    };
    unsafe { reset(profile, host.as_ptr()) };
}

pub fn tab_zoom(tab: bc::bc_id) -> Option<i32> {
    let read = tab_zoom_percent()?;
    Some(unsafe { read(tab) })
}

pub fn hide_cookie_notices() -> Option<bool> {
    let read = cookie_notices_hidden()?;
    Some(unsafe { read() })
}

pub fn set_hide_cookie_notices(on: bool) {
    if let Some(set) = set_cookie_notices_hidden() {
        unsafe { set(on) };
    }
}

pub fn page_tools(agent: &str, tab: bc::bc_id) -> Option<String> {
    let copy = agent_page_tools()?;
    let agent = CString::new(agent).ok()?;
    let length = unsafe { copy(agent.as_ptr(), tab, std::ptr::null_mut(), 0) };
    let mut text = vec![0u8; length + 1];
    let written = unsafe { copy(agent.as_ptr(), tab, text.as_mut_ptr().cast(), text.len()) };
    text.truncate(written.min(length));
    Some(String::from_utf8_lossy(&text).into_owned())
}

pub fn use_page_tool(
    agent: &str,
    tab: bc::bc_id,
    name: &str,
    input: &str,
) -> Option<browser::agents::PageToolAnswer> {
    let run = agent_use_page_tool()?;
    let (agent, name, input) = (
        CString::new(agent).ok()?,
        CString::new(name).ok()?,
        CString::new(input).ok()?,
    );
    let (answer, answered) = browser::agents::page_tool_answer();
    let context = Box::into_raw(Box::new(answer)).cast::<c_void>();
    let started = unsafe {
        run(
            agent.as_ptr(),
            tab,
            name.as_ptr(),
            input.as_ptr(),
            Some(page_tool_done),
            context,
        )
    };
    if !started {
        drop(unsafe { Box::from_raw(context.cast::<browser::agents::PageToolAnswering>()) });
        return None;
    }
    Some(answered)
}

unsafe extern "C" fn page_tool_done(context: *mut c_void, answer: *const c_char) {
    let sender = unsafe { Box::from_raw(context.cast::<browser::agents::PageToolAnswering>()) };
    let answer = (!answer.is_null()).then(|| {
        unsafe { CStr::from_ptr(answer) }
            .to_string_lossy()
            .into_owned()
    });
    _ = sender.send(answer);
}

pub fn restore_pinned_urls_on() -> Option<bool> {
    let read = restore_pinned_urls()?;
    Some(unsafe { read() })
}

pub fn set_restore_pinned_urls_on(on: bool) {
    if let Some(set) = set_restore_pinned_urls() {
        unsafe { set(on) };
    }
}
