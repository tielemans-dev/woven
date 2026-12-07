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

entries! {
    window_is_tiled: WindowIsTiled;
    profile_search_url: ProfileSearchUrl;
}
