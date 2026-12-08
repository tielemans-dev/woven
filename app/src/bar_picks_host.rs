use std::cell::Cell;
use std::path::PathBuf;

use browser::log;

use browser::bc_safe;

thread_local! {
    static MOVED: Cell<bool> = const { Cell::new(false) };
}

pub fn folder(profile: u64) -> Option<PathBuf> {
    let folder = bc_safe::profile_dir(profile);
    (!folder.is_empty()).then(|| PathBuf::from(folder))
}

pub fn profiles_changed(profiles: &[(u64, String)]) {
    if MOVED.get() || profiles.is_empty() || profiles.iter().any(|(_, name)| name.is_empty()) {
        return;
    }
    MOVED.set(true);
    let old = PathBuf::from(crate::profile_dir()).join(browser::shell::PICKS_FILE);
    if !old.exists() {
        return;
    }
    let named: Vec<_> = (profiles.iter())
        .filter_map(|(id, name)| Some((name.clone(), folder(*id)?)))
        .collect();
    browser::shell::move_old_picks(&old, &named);
    log!(
        "browser: command bar picks moved into {} profiles' folders",
        named.len()
    );
}

pub fn sessions(profile: u64) -> String {
    let path = folder(profile).map(|folder| folder.join(browser::agent_history::FILE));
    path.and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

pub fn set_sessions(profile: u64, text: &str) {
    let Some(path) = folder(profile).map(|folder| folder.join(browser::agent_history::FILE)) else {
        return;
    };
    let saved = match text.is_empty() {
        true => std::fs::remove_file(&path).or_else(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        }),
        false => std::fs::write(&path, text),
    };
    if let Err(error) = saved {
        log!("couldn't save Library › Agents' past tasks: {error}");
    }
}
