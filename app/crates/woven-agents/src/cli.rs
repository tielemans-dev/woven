use crate::PRODUCT;
use std::io;
use std::path::{Path, PathBuf};

pub const PROGRAM: &str = if cfg!(windows) {
    "ilo-command.exe"
} else {
    "ilo-command"
};

pub const LINK: &str = if cfg!(feature = "prod") {
    env!("COMMAND_NAME")
} else {
    concat!(env!("COMMAND_NAME"), "-dev")
};

pub const FILE: &str = if cfg!(feature = "prod") {
    concat!(env!("COMMAND_NAME"), "-command")
} else {
    concat!(env!("COMMAND_NAME"), "-dev-command")
};

pub const OLD_LINK: &str = if cfg!(feature = "rework") {
    LINK
} else if cfg!(feature = "prod") {
    woven_core_ffi::CARRIED_FROM
} else {
    "ilo-dev"
};

pub fn renamed(old: &str, new: &str) -> bool {
    old != new
}

pub const FOLDER_SHOWN: &str = "~/.local/bin";

pub const EXPORT: &str = r#"export PATH="$HOME/.local/bin:$PATH""#;

pub fn folder(home: &Path) -> PathBuf {
    home.join(".local/bin")
}

pub fn agent_file(profile: &Path) -> PathBuf {
    profile.join(FILE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    Unsearched,
    Stale,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub line: String,
    pub mono: Option<std::ops::Range<usize>>,
    pub export: Option<String>,
}

pub fn button(state: State) -> &'static str {
    match state {
        State::Off => "Add",
        State::Stale => "Install Again",
        State::On | State::Unsearched => "Remove",
    }
}

pub fn detail(state: State, flatpak: Option<&str>, windows: Option<&str>) -> Detail {
    let what = "Lets an agent in a terminal use the browser.";
    match (state, flatpak) {
        (State::Off | State::Stale, Some(_)) => Detail {
            line: format!(
                "{what} {PRODUCT}'s sandbox can't write to {FOLDER_SHOWN}, so Add gives a line to run once in a terminal."
            ),
            mono: None,
            export: None,
        },
        (_, Some(line)) => Detail {
            line: format!(
                "Added in {PRODUCT}. Run this once in a terminal to put {LINK} in {FOLDER_SHOWN}:"
            ),
            mono: None,
            export: Some(line.into()),
        },
        (State::Off | State::Stale, None) => Detail {
            line: match windows {
                Some(_) => what.into(),
                None => format!("{what} Add links {LINK} in {FOLDER_SHOWN}."),
            },
            mono: None,
            export: None,
        },
        (State::On, None) => {
            let folder = windows.unwrap_or(FOLDER_SHOWN);
            let start = format!("Added in {folder}. Agents can run ");
            let command = format!("{LINK} help");
            Detail {
                line: format!("{start}{command} to list commands."),
                mono: Some(start.len()..start.len() + command.len()),
                export: None,
            }
        }
        (State::Unsearched, None) => Detail {
            line: format!(
                "Added in {FOLDER_SHOWN}, which isn't on PATH. Add this to your shell profile:"
            ),
            mono: None,
            export: Some(EXPORT.into()),
        },
    }
}

pub fn flatpak_line(bridge: &[String]) -> Option<String> {
    let [flatpak, run, command, id] = bridge else {
        return None;
    };
    let bridge = command.strip_prefix("--command=")?;
    if flatpak != "flatpak" || run != "run" {
        return None;
    }
    let program = Path::new(bridge).with_file_name(PROGRAM);
    let script = format!(
        r#"#!/bin/sh\nexec flatpak run --command={} {id} "$@"\n"#,
        program.display()
    );
    let link = format!("{FOLDER_SHOWN}/{LINK}");
    let old = format!("{FOLDER_SHOWN}/{OLD_LINK}");
    Some(format!(
        "if [ \"$(cat {old} 2>/dev/null)\" = \"$(printf '{script}')\" ]; then rm {old}; fi; \
         mkdir -p {FOLDER_SHOWN} && printf '{script}' > {link} && chmod +x {link}"
    ))
}

pub fn state(added: bool, searched: bool, windows: bool) -> State {
    match (added, searched) {
        (false, _) => State::Off,
        (true, true) => State::On,
        (true, false) if windows => State::Off,
        (true, false) => State::Unsearched,
    }
}

pub fn searched(path: &str, folder: &Path) -> bool {
    path.split(':')
        .any(|each| !each.is_empty() && Path::new(each) == folder)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub address: PathBuf,
    pub token: String,
    pub made: Vec<PathBuf>,
    pub path: Option<String>,
}

impl Agent {
    fn text(&self) -> String {
        let mut text = format!("{}\n{}\n", self.address.display(), self.token);
        for folder in &self.made {
            text.push_str(&format!("made {}\n", folder.display()));
        }
        if let Some(entry) = &self.path {
            text.push_str(&format!("path {entry}\n"));
        }
        text
    }

    pub fn parse(text: &str) -> Option<Agent> {
        let mut lines = text.lines();
        let address = PathBuf::from(lines.next().filter(|line| !line.is_empty())?);
        let token = lines.next().filter(|line| !line.is_empty())?.to_string();
        let rest: Vec<&str> = lines.collect();
        let made = (rest.iter().filter_map(|line| line.strip_prefix("made ")))
            .map(PathBuf::from)
            .collect();
        let path = (rest.iter().find_map(|line| line.strip_prefix("path "))).map(String::from);
        Some(Agent {
            address,
            token,
            made,
            path,
        })
    }

    pub fn read(file: &Path) -> Option<Agent> {
        Agent::parse(&std::fs::read_to_string(file).ok()?)
    }
}

#[derive(Clone, Debug)]
pub struct Install {
    pub folder: PathBuf,
    pub program: PathBuf,
    pub file: PathBuf,
    pub linked: bool,
    pub store: bool,
    pub old: String,
}

pub fn taken(folder: &str) -> String {
    format!(
        "{folder}/{LINK} isn't {0}'s, so it wasn't replaced. Move or remove it, then Add again.",
        env!("PRODUCT_NAME")
    )
}

impl Install {
    pub fn windows(bridge: &Path, local_app_data: &str, file: PathBuf) -> Install {
        let store = bridge == super::bridge::store_alias(local_app_data);
        let (folder, program) = match store {
            true => {
                let folder = super::bridge::store_aliases(local_app_data);
                let program = format!(r"{folder}\{LINK}.exe");
                (folder.into(), program.into())
            }
            false => {
                let folder = bridge.with_file_name("bin");
                let program = folder.join(format!("{LINK}.exe"));
                (folder, program)
            }
        };
        Install {
            folder,
            program,
            file,
            linked: false,
            store,
            old: OLD_LINK.into(),
        }
    }

    fn link(&self) -> PathBuf {
        self.folder.join(LINK)
    }

    fn ours(&self) -> bool {
        std::fs::read_link(self.link()).is_ok_and(|to| to == self.program)
    }

    fn old_file(&self) -> PathBuf {
        self.file.with_file_name(format!("{}-command", self.old))
    }

    fn renamed(&self) -> bool {
        renamed(&self.old, LINK)
    }

    fn written(&self) -> Option<Agent> {
        Agent::read(&self.file)
            .or_else(|| (self.renamed()).then(|| Agent::read(&self.old_file()))?)
    }

    fn take_old(&self) {
        if !self.renamed() {
            return;
        }
        let old = self.folder.join(&self.old);
        if self.linked && std::fs::read_link(&old).is_ok_and(|to| to == self.program) {
            _ = std::fs::remove_file(old);
        }
        _ = std::fs::remove_file(self.old_file());
    }

    pub fn added(&self) -> bool {
        (!self.linked || self.ours()) && Agent::read(&self.file).is_some()
    }

    #[cfg(windows)]
    pub fn add(&self, address: &Path, token: &str) -> Result<(), String> {
        self.add_on_windows(&Registry, address, token)
    }

    pub fn add_on_windows(
        &self,
        path: &dyn PathStore,
        address: &Path,
        token: &str,
    ) -> Result<(), String> {
        let failed = |error: io::Error| error.to_string();
        let mut entry = None;
        let mut put = false;
        if !self.store {
            std::fs::metadata(&self.program).map_err(failed)?;
            let folder = self.folder.to_string_lossy().into_owned();
            match path_with(path.read().map_err(failed)?.as_ref(), &folder) {
                Some(with) => {
                    path.write(&with).map_err(failed)?;
                    put = true;
                    entry = Some(folder);
                }
                None => {
                    entry =
                        (self.written().and_then(|agent| agent.path)).filter(|was| *was == folder)
                }
            }
        }
        let agent = Agent {
            address: address.into(),
            token: token.into(),
            made: Vec::new(),
            path: entry.clone(),
        };
        if let Err(error) = std::fs::write(&self.file, agent.text()) {
            if let Some(entry) = entry.filter(|_| put) {
                _ = take_off(path, &entry);
            }
            return Err(failed(error));
        }
        self.take_old();
        Ok(())
    }

    pub fn remove_on_windows(&self, path: &dyn PathStore) -> Result<(), String> {
        let failed = |error: io::Error| error.to_string();
        if let Some(entry) = Agent::read(&self.file).and_then(|agent| agent.path) {
            take_off(path, &entry).map_err(failed)?;
        }
        match std::fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        }
    }

    #[cfg(windows)]
    pub fn remove(&self) -> Result<(), String> {
        self.remove_on_windows(&Registry)
    }

    pub fn on_path(&self, path: &dyn PathStore) -> bool {
        let Some(entry) = Agent::read(&self.file).and_then(|agent| agent.path) else {
            return true;
        };
        match path.read() {
            Ok(value) => value
                .is_some_and(|value| (entries(&value.text).iter()).any(|each| names(each, &entry))),
            Err(_) => true,
        }
    }
}

#[cfg(unix)]
mod unix;

pub fn shown(folder: &Path, local_app_data: &str) -> String {
    let folder = folder.to_string_lossy();
    match folder.get(..local_app_data.len()) {
        Some(start) if !local_app_data.is_empty() && start.eq_ignore_ascii_case(local_app_data) => {
            format!("%LOCALAPPDATA%{}", &folder[local_app_data.len()..])
        }
        _ => folder.into_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPath {
    pub text: String,
    pub expand: bool,
}

pub trait PathStore {
    fn read(&self) -> io::Result<Option<UserPath>>;
    fn write(&self, value: &UserPath) -> io::Result<()>;
}

fn entries(text: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (at, char) in text.char_indices() {
        match char {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                entries.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    entries.push(&text[start..]);
    entries
}

fn names(entry: &str, folder: &str) -> bool {
    let bare = |text: &str| {
        let text = text.replace('"', "");
        text.trim().trim_end_matches('\\').to_lowercase()
    };
    bare(entry) == bare(folder)
}

pub fn path_with(value: Option<&UserPath>, folder: &str) -> Option<UserPath> {
    let Some(value) = value.filter(|value| !value.text.is_empty()) else {
        return Some(UserPath {
            text: folder.into(),
            expand: value.is_none_or(|value| value.expand),
        });
    };
    let mut entries = entries(&value.text);
    if entries.iter().any(|entry| names(entry, folder)) {
        return None;
    }
    let last = entries.len() - usize::from(entries.last() == Some(&""));
    entries.insert(last, folder);
    Some(UserPath {
        text: entries.join(";"),
        expand: value.expand,
    })
}

pub fn path_without(value: &UserPath, folder: &str) -> Option<UserPath> {
    let mut entries = entries(&value.text);
    let at = entries.iter().rposition(|entry| *entry == folder)?;
    entries.remove(at);
    Some(UserPath {
        text: entries.join(";"),
        expand: value.expand,
    })
}

fn take_off(path: &dyn PathStore, entry: &str) -> io::Result<()> {
    match path.read()?.and_then(|value| path_without(&value, entry)) {
        Some(without) => path.write(&without),
        None => Ok(()),
    }
}

#[cfg(windows)]
pub struct Registry;

#[cfg(windows)]
impl PathStore for Registry {
    fn read(&self) -> io::Result<Option<UserPath>> {
        use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
        use windows_sys::Win32::System::Registry::{
            HKEY_CURRENT_USER, REG_EXPAND_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
            RegGetValueW,
        };
        let (key, name) = (wide("Environment"), wide("Path"));
        let mut kind = 0;
        let mut read = |data: *mut core::ffi::c_void, size: &mut u32| unsafe {
            let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
            let kind = &mut kind as *mut u32;
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                flags,
                kind,
                data,
                size,
            )
        };
        let mut size = 0;
        match read(std::ptr::null_mut(), &mut size) {
            0 => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
        let mut text = vec![0u16; (size as usize).div_ceil(2)];
        match read(text.as_mut_ptr().cast(), &mut size) {
            0 => {}
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
        text.truncate(size as usize / 2);
        while text.last() == Some(&0) {
            text.pop();
        }
        let text = String::from_utf16(&text).map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(Some(UserPath {
            text,
            expand: kind == REG_EXPAND_SZ,
        }))
    }

    fn write(&self, value: &UserPath) -> io::Result<()> {
        use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
        use windows_sys::Win32::System::Registry::{
            HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
        };
        let (key, name) = (wide("Environment"), wide("Path"));
        let error = match value.text.is_empty() {
            true => {
                match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
                {
                    ERROR_FILE_NOT_FOUND => 0,
                    error => error,
                }
            }
            false => {
                let data = wide(&value.text);
                let kind = if value.expand { REG_EXPAND_SZ } else { REG_SZ };
                unsafe {
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        key.as_ptr(),
                        name.as_ptr(),
                        kind,
                        data.as_ptr().cast(),
                        (data.len() * 2) as u32,
                    )
                }
            }
        };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        let environment = wide("Environment");
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                environment.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                5000,
                std::ptr::null_mut(),
            )
        };
        Ok(())
    }
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
#[test]
fn the_command_and_skill_keep_the_servers_name() {
    assert_eq!(LINK, super::server_name());
    assert_eq!(OLD_LINK, super::old_server_name());
    assert_eq!(super::skill::name(), LINK);
    assert_eq!(FILE, format!("{LINK}-command"));
    if cfg!(feature = "prod") {
        assert_eq!(LINK, env!("COMMAND_NAME"));
    } else {
        assert_eq!(LINK, format!("{}-dev", env!("COMMAND_NAME")));
        assert_ne!(OLD_LINK, woven_core_ffi::CARRIED_FROM);
    }
}

#[cfg(test)]
mod windows_tests {
    use super::*;
    use std::cell::RefCell;

    struct Store {
        value: RefCell<Option<UserPath>>,
        unreadable: bool,
        writes: RefCell<usize>,
    }

    impl Store {
        fn new(value: Option<UserPath>) -> Store {
            Store {
                value: RefCell::new(value),
                unreadable: false,
                writes: RefCell::new(0),
            }
        }
    }

    impl PathStore for Store {
        fn read(&self) -> io::Result<Option<UserPath>> {
            match self.unreadable {
                true => Err(io::ErrorKind::PermissionDenied.into()),
                false => Ok(self.value.borrow().clone()),
            }
        }

        fn write(&self, value: &UserPath) -> io::Result<()> {
            *self.writes.borrow_mut() += 1;
            *self.value.borrow_mut() = (!value.text.is_empty()).then(|| value.clone());
            Ok(())
        }
    }

    const BIN: &str = r"C:\Users\someone\AppData\Local\Programs\ilo\bin";

    fn value(text: &str, expand: bool) -> Option<UserPath> {
        Some(UserPath {
            text: text.into(),
            expand,
        })
    }

    #[test]
    fn add_then_remove_leaves_the_users_path_as_it_was() {
        let cases = [
            (r"C:\Tools;%USERPROFILE%\go\bin", true),
            (r"C:\Tools;%USERPROFILE%\go\bin", false),
            (r"C:\Tools;", true),
            (";", false),
            (r#""C:\Odd; Folder\bin";C:\Tools"#, true),
            (r"C:\Tools;;D:\bin", true),
        ];
        for (text, expand) in cases {
            let before = value(text, expand).unwrap();
            let with = path_with(Some(&before), BIN).unwrap();
            assert_eq!(with.expand, expand, "{text}");
            assert!(entries(&with.text).contains(&BIN), "{text}: {}", with.text);
            assert!(
                with.text.ends_with(BIN) || with.text.ends_with(&format!("{BIN};")),
                "{text}: {}",
                with.text
            );
            assert_eq!(path_without(&with, BIN), Some(before), "{text}");
        }
        let quoted = path_with(value(r#""C:\Odd; Folder\bin""#, true).as_ref(), BIN).unwrap();
        assert_eq!(quoted.text, format!(r#""C:\Odd; Folder\bin";{BIN}"#));
    }

    #[test]
    fn add_makes_the_path_it_finds_none_of() {
        let made = path_with(None, BIN).unwrap();
        assert_eq!(made, value(BIN, true).unwrap());
        assert_eq!(path_without(&made, BIN).unwrap().text, "");
        assert_eq!(path_with(value("", false).as_ref(), BIN), value(BIN, false));
    }

    #[test]
    fn the_users_own_entry_stays_theirs() {
        for theirs in [
            BIN.to_uppercase(),
            format!("\"{BIN}\""),
            format!(r"{BIN}\"),
            format!(" {}", BIN.to_lowercase()),
        ] {
            let text = format!(r"C:\Tools;{theirs}");
            assert_eq!(path_with(value(&text, true).as_ref(), BIN), None, "{text}");
        }
        assert_eq!(
            path_without(&value(&BIN.to_uppercase(), true).unwrap(), BIN),
            None
        );
    }

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!(
                "ilo-cli-windows-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("app/bin")).unwrap();
            std::fs::write(dir.join(format!("app/bin/{LINK}.exe")), "").unwrap();
            Temp(dir)
        }

        fn install(&self) -> Install {
            Install::windows(
                &self.0.join("app").join(super::super::bridge::NAME),
                r"C:\Users\someone\AppData\Local",
                agent_file(&self.0),
            )
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn add_and_remove_put_bin_on_the_path_and_take_it_back() {
        let temp = Temp::new("bin");
        let install = temp.install();
        assert!(!install.store);
        assert_eq!(install.program, install.folder.join(format!("{LINK}.exe")));
        let folder = install.folder.to_string_lossy().into_owned();
        let before = value(r"C:\Tools", true);
        let path = Store::new(before.clone());
        install
            .add_on_windows(&path, Path::new(r"\\.\pipe\ilo"), "t")
            .unwrap();
        assert_eq!(
            path.value.borrow().as_ref().unwrap().text,
            format!(r"C:\Tools;{folder}")
        );
        assert_eq!(
            Agent::read(&install.file).unwrap().path,
            Some(folder.clone())
        );
        install
            .add_on_windows(&path, Path::new(r"\\.\pipe\ilo"), "u")
            .unwrap();
        assert_eq!(*path.writes.borrow(), 1);
        assert_eq!(Agent::read(&install.file).unwrap().path, Some(folder));
        install.remove_on_windows(&path).unwrap();
        assert_eq!(*path.value.borrow(), before);
        assert!(!install.file.exists());

        let theirs = value(&install.folder.to_string_lossy().to_uppercase(), false);
        let path = Store::new(theirs.clone());
        install.add_on_windows(&path, Path::new("/s"), "t").unwrap();
        assert_eq!(Agent::read(&install.file).unwrap().path, None);
        install.remove_on_windows(&path).unwrap();
        assert_eq!(*path.value.borrow(), theirs);
        assert_eq!(*path.writes.borrow(), 0);
    }

    #[test]
    fn an_unreadable_path_is_never_written() {
        let temp = Temp::new("unreadable");
        let install = temp.install();
        let mut path = Store::new(value(r"C:\Tools", true));
        path.unreadable = true;
        assert!(install.add_on_windows(&path, Path::new("/s"), "t").is_err());
        assert!(!install.file.exists());
        path.unreadable = false;
        install.add_on_windows(&path, Path::new("/s"), "t").unwrap();
        path.unreadable = true;
        assert!(install.remove_on_windows(&path).is_err());
        assert!(Agent::read(&install.file).unwrap().path.is_some());
        assert_eq!(*path.writes.borrow(), 1);
    }

    #[test]
    fn the_stores_copy_adds_the_agent_file_alone() {
        let temp = Temp::new("store");
        let local = r"C:\Users\someone\AppData\Local";
        let alias = super::super::bridge::store_alias(local);
        let install = Install::windows(&alias, local, agent_file(&temp.0));
        assert!(install.store);
        assert_eq!(
            install.program,
            PathBuf::from(format!(r"{local}\Microsoft\WindowsApps\{LINK}.exe"))
        );
        let mut path = Store::new(value(r"C:\Tools", true));
        path.unreadable = true;
        install.add_on_windows(&path, Path::new("/s"), "t").unwrap();
        assert_eq!(Agent::read(&install.file).unwrap().path, None);
        install.remove_on_windows(&path).unwrap();
        assert!(!install.file.exists());
        assert_eq!(*path.writes.borrow(), 0);
    }

    #[test]
    fn a_store_copy_declares_the_command_its_build_put_in_bin() {
        let temp = Temp::new("manifest");
        let bin = std::fs::read_dir(temp.0.join("app/bin"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        let [command] = bin.as_slice() else {
            panic!("bin holds one command: {bin:?}")
        };
        let manifest = include_str!("../../../platform/windows/package/AppxManifest.xml")
            .replace("@PRODUCT@", env!("PRODUCT_NAME"))
            .replace("@COMMAND@", command.trim_end_matches(".exe"));
        let application = manifest
            .split("<Application ")
            .find(|application| application.contains("Id=\"IloCommand\""))
            .expect("the manifest declares the command");
        assert!(application.contains(&format!(r#"Executable="bin\{command}""#)));
        let local = r"C:\Users\someone\AppData\Local";
        let install = Install::windows(
            &super::super::bridge::store_alias(local),
            local,
            agent_file(&temp.0),
        );
        let program = install
            .program
            .to_str()
            .unwrap()
            .rsplit('\\')
            .next()
            .unwrap();
        assert!(application.contains(&format!(r#"<uap5:ExecutionAlias Alias="{program}" />"#)));
    }

    #[test]
    fn an_entry_taken_off_the_path_is_added_again() {
        let temp = Temp::new("taken-off");
        let install = temp.install();
        let path = Store::new(value(r"C:\Tools", true));
        assert!(install.on_path(&path), "nothing added, nothing to find");
        install.add_on_windows(&path, Path::new("/s"), "t").unwrap();
        assert!(install.on_path(&path));
        let folder = install.folder.to_string_lossy().into_owned();
        let uninstalled = path_without(path.value.borrow().as_ref().unwrap(), &folder).unwrap();
        *path.value.borrow_mut() = Some(uninstalled);
        assert!(Agent::read(&install.file).unwrap().path.is_some());
        assert!(!install.on_path(&path));
        assert_eq!(state(true, install.on_path(&path), true), State::Off);
        install.add_on_windows(&path, Path::new("/s"), "u").unwrap();
        assert!(install.on_path(&path));
        assert_eq!(
            path.value.borrow().as_ref().unwrap().text,
            format!(r"C:\Tools;{folder}")
        );
        assert_eq!(
            Agent::read(&install.file).unwrap().path,
            Some(folder.clone())
        );
        *path.value.borrow_mut() = value(&folder.to_uppercase(), true);
        assert!(install.on_path(&path));
        *path.value.borrow_mut() = None;
        assert!(!install.on_path(&path));
        let mut unreadable = Store::new(None);
        unreadable.unreadable = true;
        assert!(install.on_path(&unreadable));
        install.remove_on_windows(&Store::new(None)).unwrap();
        let theirs = Store::new(value(&folder, true));
        install
            .add_on_windows(&theirs, Path::new("/s"), "t")
            .unwrap();
        *theirs.value.borrow_mut() = None;
        assert!(install.on_path(&theirs));
    }

    #[test]
    fn a_command_not_found_is_add_on_windows() {
        assert_eq!(state(false, true, true), State::Off);
        assert_eq!(state(true, true, true), State::On);
        assert_eq!(state(true, false, true), State::Off);
        assert_eq!(state(true, false, false), State::Unsearched);
        assert_eq!(state(false, false, false), State::Off);
    }

    #[test]
    fn the_row_on_windows_names_the_folder() {
        let local = r"C:\Users\someone\AppData\Local";
        let shown = super::shown(Path::new(&format!(r"{local}\Programs\ilo\bin")), local);
        assert_eq!(shown, r"%LOCALAPPDATA%\Programs\ilo\bin");
        let on = detail(State::On, None, Some(&shown));
        assert!(on.line.starts_with(&format!("Added in {shown}.")));
        assert_eq!(&on.line[on.mono.clone().unwrap()], format!("{LINK} help"));
        let off = detail(State::Off, None, Some(&shown));
        assert!(!off.line.contains("~/.local/bin"));
        assert_eq!(super::shown(Path::new(r"D:\ilo\bin"), local), r"D:\ilo\bin");
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!(
                "ilo-cli-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn contents(dir: &Path) -> BTreeMap<PathBuf, String> {
        use std::os::unix::fs::PermissionsExt;
        let mut found = BTreeMap::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return found;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let what = if meta.file_type().is_symlink() {
                format!("-> {}", std::fs::read_link(&path).unwrap().display())
            } else if meta.is_dir() {
                found.extend(contents(&path));
                "folder".into()
            } else {
                std::fs::read_to_string(&path).unwrap_or_default()
            };
            found.insert(
                path,
                format!("{what} {:o}", meta.permissions().mode() & 0o777),
            );
        }
        found
    }

    fn install(temp: &Temp) -> Install {
        Install {
            folder: folder(&temp.0.join("home")),
            program: temp.0.join("app").join(PROGRAM),
            file: agent_file(&temp.0.join("profile")),
            linked: true,
            store: false,
            old: OLD_LINK.into(),
        }
    }

    #[test]
    fn add_then_remove_leaves_the_folders_as_they_were() {
        let temp = Temp::new("leaves");
        let install = install(&temp);
        std::fs::create_dir_all(&install.folder).unwrap();
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        std::fs::write(install.folder.join("tool"), "the user's").unwrap();
        std::fs::write(install.file.with_file_name("Agents"), "the browser's").unwrap();
        let before = contents(&temp.0);
        assert!(!install.added());
        install
            .add(Path::new("/profile/Agents.sock"), "a-token")
            .unwrap();
        assert!(install.added());
        assert_eq!(
            std::fs::read_link(install.folder.join(LINK)).unwrap(),
            install.program
        );
        assert_eq!(
            Agent::read(&install.file),
            Some(Agent {
                address: "/profile/Agents.sock".into(),
                token: "a-token".into(),
                made: Vec::new(),
                path: Some(install.program.to_str().unwrap().into()),
            })
        );
        install.remove().unwrap();
        assert!(!install.added());
        assert_eq!(contents(&temp.0), before);

        let temp = Temp::new("bare-home");
        let install = self::install(&temp);
        let local = install.folder.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        let before = contents(&temp.0);
        install.add(Path::new("/s"), "t").unwrap();
        assert!(install.added());
        let made = Agent::read(&install.file).unwrap().made;
        assert_eq!(made, [install.folder.clone(), local.clone()]);
        install.remove().unwrap();
        assert_eq!(contents(&temp.0), before, "~/.local is left behind");

        install.add(Path::new("/s"), "t").unwrap();
        std::fs::write(local.join("share"), "the user's").unwrap();
        install.remove().unwrap();
        assert!(!install.folder.exists());
        assert_eq!(
            std::fs::read_to_string(local.join("share")).unwrap(),
            "the user's"
        );
    }

    #[test]
    fn a_command_from_before_the_products_name_is_installed_again() {
        assert_eq!(button(State::Stale), "Install Again");
        assert_eq!(button(State::Off), "Add");
        assert_eq!(button(State::On), "Remove");
    }

    #[test]
    fn add_again_takes_away_only_what_the_first_add_made() {
        let temp = Temp::new("add-again");
        let install = Install {
            old: "ilo".into(),
            ..install(&temp)
        };
        let local = install.folder.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        let before = contents(&temp.0);
        std::fs::create_dir_all(&install.folder).unwrap();
        let old_link = install.folder.join(&install.old);
        std::os::unix::fs::symlink(&install.program, &old_link).unwrap();
        let first = Agent {
            address: "/s".into(),
            token: "before".into(),
            made: vec![install.folder.clone(), local.clone()],
            path: None,
        };
        std::fs::write(install.old_file(), first.text()).unwrap();
        assert!(!install.added());

        install.add(Path::new("/s"), "t").unwrap();
        assert!(install.added());
        assert!(
            std::fs::symlink_metadata(&old_link).is_err(),
            "the old link stayed"
        );
        assert!(!install.old_file().exists(), "the old agent file stayed");
        let made = Agent::read(&install.file).unwrap().made;
        assert_eq!(made, [install.folder.clone(), local.clone()]);
        install.remove().unwrap();
        assert_eq!(contents(&temp.0), before);

        for theirs in [None, Some(temp.0.join("their-tool"))] {
            std::fs::create_dir_all(&install.folder).unwrap();
            match &theirs {
                None => std::fs::write(&old_link, "the user's").unwrap(),
                Some(to) => std::os::unix::fs::symlink(to, &old_link).unwrap(),
            }
            std::fs::write(install.old_file(), first.text()).unwrap();
            let kept = contents(&install.folder);
            install.add(Path::new("/s"), "t").unwrap();
            assert!(!install.old_file().exists());
            assert_eq!(
                contents(&install.folder).get(&old_link),
                kept.get(&old_link)
            );
            install.remove().unwrap();
            std::fs::remove_file(&old_link).unwrap();
        }
    }

    #[test]
    fn with_one_name_add_takes_nothing_old() {
        assert!(renamed(OLD_LINK, "another"));
        assert!(!renamed(LINK, LINK));
        let temp = Temp::new("one-name");
        let install = Install {
            old: LINK.into(),
            ..install(&temp)
        };
        std::fs::create_dir_all(temp.0.join("home")).unwrap();
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        let before = contents(&temp.0);
        install.add(Path::new("/s"), "t").unwrap();
        assert!(install.added(), "the link and the agent file stayed");
        assert_eq!(install.old_file(), install.file);
        let made = contents(&temp.0);
        install.add(Path::new("/s"), "t").unwrap();
        assert!(install.added(), "and stay as Add runs again");
        assert_eq!(contents(&temp.0), made);
        install.remove().unwrap();
        assert_eq!(contents(&temp.0), before);
    }

    #[test]
    fn only_the_user_reads_the_agent_file() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Temp::new("mode");
        let install = install(&temp);
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        std::fs::write(&install.file, "/s\nold\n").unwrap();
        std::fs::set_permissions(&install.file, std::fs::Permissions::from_mode(0o644)).unwrap();
        install.add(Path::new("/s"), "t").unwrap();
        let mode = std::fs::metadata(&install.file)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_folder_add_made_goes_with_remove_once_empty() {
        let temp = Temp::new("made");
        let install = install(&temp);
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        install.add(Path::new("/s"), "t").unwrap();
        install.add(Path::new("/s"), "u").unwrap();
        install.remove().unwrap();
        assert!(!install.folder.exists());
        install.add(Path::new("/s"), "t").unwrap();
        std::fs::write(install.folder.join("tool"), "the user's").unwrap();
        install.remove().unwrap();
        assert_eq!(
            std::fs::read_to_string(install.folder.join("tool")).unwrap(),
            "the user's"
        );
        assert!(!install.folder.join(LINK).exists());
    }

    #[test]
    fn add_leaves_another_programs_ilo() {
        let temp = Temp::new("taken");
        let install = install(&temp);
        std::fs::create_dir_all(&install.folder).unwrap();
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        let link = install.folder.join(LINK);
        std::fs::write(&link, "#!/bin/sh\n").unwrap();
        assert_eq!(install.add(Path::new("/s"), "t"), Err(taken(FOLDER_SHOWN)));
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "#!/bin/sh\n");
        assert!(!install.file.exists());
        install.remove().unwrap();
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "#!/bin/sh\n");
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("/elsewhere/vi", &link).unwrap();
        assert!(install.add(Path::new("/s"), "t").is_err());
        std::fs::remove_file(&link).unwrap();
        let other = Path::new("/other/copy").join(PROGRAM);
        std::os::unix::fs::symlink(&other, &link).unwrap();
        assert!(install.add(Path::new("/s"), "t").is_err());
        install.remove().unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), other);
    }

    #[test]
    fn repair_follows_a_recorded_app_move_and_remove_preserves_a_replaced_link() {
        let temp = Temp::new("repair-owner");
        let before = install(&temp);
        std::fs::create_dir_all(before.file.parent().unwrap()).unwrap();
        before.add(Path::new("/s"), "first").unwrap();
        assert!(before.check_owner(Some("first")).is_ok());
        assert!(before.check_owner(None).is_err());
        assert!(before.check_owner(Some("second")).is_err());
        assert!(
            before
                .add_owned(Path::new("/s"), "third", Some("second"))
                .is_err()
        );
        assert!(before.remove_owned(Some("second")).is_err());
        assert!(before.command_matches(Path::new("/s"), "first"));
        let next = Install {
            program: temp.0.join("Reinstalled").join(PROGRAM),
            ..before.clone()
        };
        assert!(!next.command_matches(Path::new("/s"), "first"));
        next.add(Path::new("/s"), "second").unwrap();
        assert!(next.command_matches(Path::new("/s"), "second"));
        assert!(!next.command_matches(Path::new("/s"), "first"));
        std::fs::remove_file(next.link()).unwrap();
        std::os::unix::fs::symlink(&before.program, next.link()).unwrap();
        assert!(next.add(Path::new("/s"), "third").is_err());
        next.remove().unwrap();
        assert_eq!(std::fs::read_link(next.link()).unwrap(), before.program);
        assert!(!next.file.exists());
    }

    #[test]
    fn repair_rejects_malformed_and_linked_receipts_and_never_removes_an_unrelated_folder() {
        let temp = Temp::new("repair-safety");
        let install = install(&temp);
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        let other = temp.0.join("other");
        std::fs::write(&other, "/s\nsomeone-else\n").unwrap();
        std::os::unix::fs::symlink(&other, &install.file).unwrap();
        assert!(install.add(Path::new("/s"), "new").is_err());
        assert!(install.remove().is_err());
        assert_eq!(
            std::fs::read_to_string(&other).unwrap(),
            "/s\nsomeone-else\n"
        );
        std::fs::remove_file(&install.file).unwrap();
        std::fs::hard_link(&other, &install.file).unwrap();
        assert!(install.add(Path::new("/s"), "new").is_err());
        assert!(install.remove().is_err());
        std::fs::remove_file(&install.file).unwrap();
        std::fs::write(&install.file, "someone else's config").unwrap();
        assert!(install.add(Path::new("/s"), "new").is_err());
        assert!(install.remove().is_err());
        assert_eq!(
            std::fs::read_to_string(&install.file).unwrap(),
            "someone else's config"
        );
        std::fs::remove_file(&install.file).unwrap();
        install.add(Path::new("/s"), "new").unwrap();
        let elsewhere = temp.0.join("Empty");
        std::fs::create_dir(&elsewhere).unwrap();
        let mut saved = Agent::read(&install.file).unwrap();
        saved.made.push(elsewhere.clone());
        std::fs::write(&install.file, saved.text()).unwrap();
        install.remove().unwrap();
        assert!(elsewhere.is_dir());
    }

    #[test]
    fn failed_install_removes_only_the_files_just_created() {
        let temp = Temp::new("unwritable-record");
        let install = install(&temp);
        std::fs::create_dir_all(install.folder.parent().unwrap()).unwrap();
        let before = contents(&temp.0);
        assert!(install.add(Path::new("/s"), "first").is_err());
        assert_eq!(contents(&temp.0), before);
    }

    #[test]
    fn the_row_says_where_and_what_to_run() {
        let on = detail(State::On, None, None);
        assert_eq!(&on.line[on.mono.clone().unwrap()], format!("{LINK} help"));
        assert_eq!(on.export, None);
        assert_eq!(
            detail(State::Unsearched, None, None).export.as_deref(),
            Some(EXPORT)
        );
        assert!(EXPORT.contains("$HOME/.local/bin"));
        let home = Path::new("/home/someone");
        assert!(searched("/usr/bin:/home/someone/.local/bin", &folder(home)));
        assert!(searched(
            "/home/someone/.local/bin/:/usr/bin",
            &folder(home)
        ));
        assert!(!searched("/usr/bin:/home/other/.local/bin", &folder(home)));
        assert!(!searched("", &folder(home)));
    }

    #[test]
    fn a_flatpaks_add_writes_the_agent_file_alone() {
        let temp = Temp::new("flatpak");
        let install = Install {
            linked: false,
            ..install(&temp)
        };
        std::fs::create_dir_all(install.file.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&install.folder).unwrap();
        std::os::unix::fs::symlink(Path::new("/opt/ilo").join(PROGRAM), install.link()).unwrap();
        let before = contents(&temp.0);
        assert!(!install.added());
        install.add(Path::new("/s"), "t").unwrap();
        assert!(install.added());
        let mut after = before.clone();
        after.insert(install.file.clone(), "/s\nt\n 600".into());
        assert_eq!(contents(&temp.0), after);
        install.remove().unwrap();
        assert!(!install.added());
        assert_eq!(contents(&temp.0), before);
    }

    #[test]
    fn a_flatpaks_line_makes_ilo_run_the_command_in_the_sandbox() {
        let bridge =
            super::super::bridge::launch(Path::new("/app/ilo/mcp-bridge"), Some("app.ilo.browser"));
        let line = flatpak_line(&bridge).unwrap();
        assert_eq!(flatpak_line(&["/opt/ilo/mcp-bridge".into()]), None);
        assert_eq!(detail(State::Off, Some(&line), None).export, None);
        assert_eq!(
            detail(State::On, Some(&line), None).export,
            Some(line.clone())
        );

        let temp = Temp::new("flatpak-line");
        let ran = crate::child::command("/bin/sh")
            .args(["-c", &line])
            .env("HOME", &temp.0)
            .status()
            .unwrap();
        assert!(ran.success());
        let script = folder(&temp.0).join(LINK);
        assert_eq!(
            std::fs::read_to_string(&script).unwrap(),
            "#!/bin/sh\nexec flatpak run --command=/app/ilo/ilo-command app.ilo.browser \"$@\"\n"
        );
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&script).unwrap().permissions().mode();
        assert_eq!(mode & 0o100, 0o100, "the script isn't executable");

        let ran = crate::child::command("/bin/sh")
            .args(["-c", &line])
            .env("HOME", &temp.0)
            .status()
            .unwrap();
        assert!(ran.success());
        assert!(
            std::fs::read_to_string(&script)
                .unwrap()
                .contains("app.ilo.browser")
        );
    }
}
