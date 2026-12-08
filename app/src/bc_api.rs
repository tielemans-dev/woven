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

entries! {
    kept: Kept;
    keep: Keep;
    node_key: NodeKey;
    key_node: KeyNode;
    window_is_tiled: WindowIsTiled;
    profile_search_url: ProfileSearchUrl;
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
