use std::cell::{Cell, RefCell};

use browser::little_sites::Sites;
use browser::log;
use browser::product::PRODUCT;

use browser::bc_safe;

thread_local! {
    static SITES: RefCell<Sites> = RefCell::new(Sites::default());
    static READ: Cell<bool> = const { Cell::new(false) };
    static NAMES: RefCell<Vec<(u64, String)>> = const { RefCell::new(Vec::new()) };
}

fn path() -> String {
    format!("{}/Little {PRODUCT} profiles", crate::profile_dir())
}

fn read() {
    if !READ.replace(true) {
        SITES.set(Sites::parse(
            &std::fs::read_to_string(path()).unwrap_or_default(),
        ));
    }
}

fn save() {
    let text = SITES.with_borrow(Sites::to_text);
    if let Err(error) = std::fs::write(path(), text) {
        log!("couldn't save Little {PRODUCT}'s profiles: {error}");
    }
}

pub fn remember(url: &str, profile: u64) {
    read();
    let profile_name = bc_safe::profile_name(profile);
    if !profile_name.is_empty() && SITES.with_borrow_mut(|sites| sites.remember(url, &profile_name))
    {
        save();
    }
}

pub fn profile(url: &str) -> Option<u64> {
    read();
    let kept = SITES.with_borrow(|sites| sites.profile(url).map(str::to_string))?;
    bc_safe::profiles()
        .into_iter()
        .find(|&profile| bc_safe::profile_name(profile) == kept)
}

pub fn profiles_changed(profiles: &[(u64, String)]) {
    read();
    let before = NAMES.replace(profiles.to_vec());
    let mut changed = false;
    SITES.with_borrow_mut(|sites| {
        for (id, now) in profiles.iter().filter(|(_, now)| !now.is_empty()) {
            if let Some((_, was)) = before.iter().find(|(each, was)| each == id && was != now) {
                changed |= sites.rename(was, now);
            }
        }
        if !before.is_empty() && profiles.iter().all(|(_, name)| !name.is_empty()) {
            let names: Vec<&str> = profiles.iter().map(|(_, name)| name.as_str()).collect();
            changed |= sites.keep_profiles(&names);
        }
    });
    if changed {
        save();
    }
}
