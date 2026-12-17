#![recursion_limit = "256"]

#[macro_use]
extern crate woven_core_ffi;

pub use woven_core_ffi::{
    bc, checked, heard, log, log_always, log_every_line, log_heard, profile_dir, profile_dir_named,
};
pub use woven_state::{daily_count, sort_by_site, sortable};

pub fn draws_logged() -> bool {
    checked() || cfg!(test)
}

pub fn logging() -> bool {
    checked() || (cfg!(test) && heard::on())
}

#[cfg(target_os = "macos")]
pub fn uptime_ms() -> f64 {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock_id: u32) -> u64;
    }
    const CLOCK_UPTIME_RAW: u32 = 8;
    unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) as f64 / 1e6 }
}

#[cfg(target_os = "windows")]
pub fn uptime_ms() -> f64 {
    unsafe extern "system" {
        fn QueryPerformanceCounter(count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
    }
    let (mut count, mut frequency) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&mut count);
        QueryPerformanceFrequency(&mut frequency);
    }
    count as f64 * 1e3 / frequency as f64
}

#[cfg(target_os = "linux")]
pub fn uptime_ms() -> f64 {
    use std::ffi::{c_int, c_long};
    #[repr(C)]
    struct Timespec {
        tv_sec: c_long,
        tv_nsec: c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock_id: c_int, tp: *mut Timespec) -> c_int;
    }
    const CLOCK_MONOTONIC: c_int = 1;
    let mut now = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut now) };
    now.tv_sec as f64 * 1e3 + now.tv_nsec as f64 / 1e6
}

thread_local! {
    static HANDOVER_CLICK: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

pub fn handover_clicked() {
    HANDOVER_CLICK.set(Some(uptime_ms()));
}

pub fn log_handover(stage: &str, detail: &str) {
    let Some(click) = HANDOVER_CLICK.get() else {
        return;
    };
    let since = uptime_ms() - click;
    if since <= 3000. {
        log!("browser: handover {stage} +{since:.1} ms ({detail})");
    }
}

pub mod account;
pub mod ad_block;
pub mod address_wrap;
pub mod agent_history;
pub mod agents;
pub mod awake;
pub mod bc_safe;
pub mod boards;
pub mod boost_editor;
pub mod boost_style;
pub mod boosts;
#[cfg(target_os = "macos")]
#[path = "../platform/mac/dictation.rs"]
mod dictation;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/dictation.rs"]
mod dictation;
mod local_files;
pub(crate) mod local_store;
#[cfg(target_os = "macos")]
#[path = "../platform/mac/window_picker.rs"]
mod window_picker;
pub use woven_agents::broom;
pub use woven_agents::permission;
pub mod build_info;
pub mod capture;
pub mod card_outline;
pub mod carry_over;
pub mod child;
pub use woven_text_input::clipboard;
pub mod clock;
pub mod default_browser;
pub mod dialog;
pub mod dismissal;
pub mod drive_events;
pub mod elevation;
pub mod face;
pub mod find_status;
#[cfg(target_os = "linux")]
pub mod flatpak;
pub mod foot_bar;
pub mod glass;
pub mod hold;
pub mod hover_intent;
pub mod import;
pub mod kept;
pub mod key_trace;
pub mod keyboard_ring;
pub mod launch;
pub mod launch_picture;
pub mod lazy_window;
pub mod link_card;
pub mod link_preview;
pub mod link_rules;
pub mod link_target;
pub mod list_keys;
pub mod little_launch;
pub mod little_sites;
pub mod logging;
pub mod menu;
pub mod menu_bar_items;
pub mod mini_bar;
pub mod model_menu;
pub mod motion;
pub mod navigator;
pub mod needs_you;
pub mod notes;
pub mod offer;
pub mod over_host;
pub mod page_input;
pub mod palette;
pub mod passwords;
pub mod pastes;
pub mod plus;
pub mod product;
#[cfg(test)]
mod properties;
pub mod recent;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/recognition.rs"]
pub mod recognition;
pub mod report_problem;
pub mod safe_start;
pub mod selectable;
pub mod settings_rows;
pub mod settling;
pub mod shell;
pub mod site_controls;
pub mod space_icon;
pub mod suggestions;
pub mod t3_code_handoff;
pub mod tab_switcher;
pub use woven_text_input as text_input;
pub mod theme;
pub mod title_log;
pub mod toast;
pub mod tokens;
pub mod tooltip;
pub mod transparency;
pub mod updates;
pub mod usage;
pub mod vault_unlock;
pub mod widevine;
pub mod window_frames;
pub mod woven2_onboarding;
pub mod woven2_settings;
pub mod woven2_thread;
pub mod zoom_hud;
