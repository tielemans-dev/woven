use std::ffi::c_char;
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

pub type AdBlockChoicesChanged = unsafe extern "C" fn();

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
    ad_block_choices_changed: AdBlockChoicesChanged;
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

pub fn give_ad_block_choices() {
    if let Some(give) = ad_block_choices_changed() {
        unsafe { give() };
    }
}
