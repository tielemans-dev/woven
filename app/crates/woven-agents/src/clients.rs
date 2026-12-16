use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Command;

use serde_json::{Value, json};

use super::bridge;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Client {
    ClaudeCode,
    Codex,
    Other,
    Command,
}

impl Client {
    pub const ALL: [Client; 4] = [
        Client::ClaudeCode,
        Client::Codex,
        Client::Other,
        Client::Command,
    ];

    pub const APPS: [Client; 3] = [Client::ClaudeCode, Client::Codex, Client::Other];

    pub fn cli(self) -> Option<super::runner::Cli> {
        match self {
            Client::ClaudeCode => Some(super::runner::Cli::Claude),
            Client::Codex | Client::Other | Client::Command => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeCode => "claude-code",
            Client::Codex => "codex",
            Client::Other => "mcp-client",
            Client::Command => "ilo-command",
        }
    }

    pub fn from_id(id: &str) -> Option<Client> {
        Client::ALL.into_iter().find(|client| client.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Claude Code",
            Client::Codex => "Codex",
            Client::Other => "Another app",
            Client::Command => concat!("The ", env!("PRODUCT_NAME"), " command"),
        }
    }

    pub fn config(self) -> &'static str {
        match self {
            Client::ClaudeCode => "~/.claude.json",
            Client::Codex => "~/.codex/config.toml",
            Client::Other | Client::Command => "",
        }
    }

    pub fn set_up_line(self) -> String {
        format!("Set up in {}", self.config())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub token: String,
}

impl Entry {
    pub fn json(&self) -> Value {
        json!({
            "type": "stdio",
            "command": self.command,
            "args": self.args,
            "env": { bridge::TOKEN: self.token },
        })
    }
}

pub trait Clients: Send + Sync {
    fn connect(&self, client: Client, entry: &Entry) -> Result<(), String>;
    fn disconnect(&self, client: Client, name: &str) -> Result<(), String>;
    fn found(&self, client: Client) -> bool;
    fn update_command(
        &self,
        address: &Path,
        prior: Option<&str>,
        entry: Option<&Entry>,
        name: &str,
    ) -> Result<(), String> {
        self.command_matches(address, prior)?;
        match entry {
            Some(entry) => self.connect(Client::Command, entry),
            None => self.disconnect(Client::Command, name),
        }
    }
    fn command_matches(&self, _address: &Path, prior: Option<&str>) -> Result<bool, String> {
        Ok(prior.is_some())
    }
    fn searches(&self, _folder: &Path) -> bool {
        true
    }
    fn add_skills(
        &self,
        programs: &[Client],
        kept: &[super::skill::Kept],
    ) -> Vec<super::skill::Kept>;
    fn remove_skills(&self, kept: &[super::skill::Kept]) -> Vec<(Client, super::skill::Removed)>;
    fn look_skills(&self, kept: &[super::skill::Kept]) -> Vec<super::skill::Place>;
    fn skill_at(&self, kept: &super::skill::Kept) -> Option<PathBuf>;
    fn look_for_task_cli(
        &self,
        cli: super::runner::Cli,
        trust: Option<&super::ready::Trust>,
    ) -> super::ready::Found {
        super::ready::look_with_consent(cli, trust)
    }
    fn signs_in_boxed(&self, cli: super::runner::Cli) -> bool {
        cli.signs_in_boxed()
    }
    fn start_sign_in(
        &self,
        cli: super::runner::Cli,
        found: &super::ready::Found,
        heard: futures::channel::mpsc::UnboundedSender<super::sign_in::Heard>,
    ) -> std::io::Result<Box<dyn super::sign_in::Session>>;
    fn start_install(
        &self,
        cli: super::runner::Cli,
        ended: futures::channel::mpsc::UnboundedSender<super::sign_in::Ended>,
    ) -> std::io::Result<Box<dyn super::sign_in::Session>>;
    fn sign_out(
        &self,
        cli: super::runner::Cli,
        found: &super::ready::Found,
    ) -> Result<(), Option<String>>;
}

pub struct System;

impl Clients for System {
    #[cfg(unix)]
    fn update_command(
        &self,
        address: &Path,
        prior: Option<&str>,
        entry: Option<&Entry>,
        _name: &str,
    ) -> Result<(), String> {
        match entry {
            Some(entry) => command_install(entry)?.add_owned(address, &entry.token, prior),
            None => command_install(&Entry::default())?.remove_owned(prior),
        }
    }
    fn command_matches(&self, address: &Path, prior: Option<&str>) -> Result<bool, String> {
        let install = command_install(&Entry::default())?;
        #[cfg(unix)]
        {
            install.check_owner(prior)?;
            Ok(prior.is_some_and(|token| install.command_matches(address, token)))
        }
        #[cfg(windows)]
        {
            let value = super::cli::Agent::read(&install.file);
            if value
                .as_ref()
                .is_some_and(|agent| Some(agent.token.as_str()) != prior)
            {
                return Err(
                    "The command configuration changed. Woven left the other file in place.".into(),
                );
            }
            Ok(value.is_some_and(|agent| agent.address == address) && install.program.is_file())
        }
    }
    fn connect(&self, client: Client, entry: &Entry) -> Result<(), String> {
        match client {
            Client::ClaudeCode => {
                let claude = claude()?;
                _ = claude(&["mcp", "remove", "--scope", "user", &entry.name]);
                claude(
                    &claude_add(entry)
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                )
            }
            Client::Codex => {
                let path = codex_config();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                write(&path, &codex_with(&text, entry))
            }
            Client::Other => Ok(()),
            Client::Command => {
                let socket = entry.args.last().map(PathBuf::from).unwrap_or_default();
                #[cfg(unix)]
                return command_install(entry)?.add_owned(&socket, &entry.token, None);
                #[cfg(windows)]
                command_install(entry)?.add(&socket, &entry.token)
            }
        }
    }

    fn disconnect(&self, client: Client, name: &str) -> Result<(), String> {
        match client {
            Client::ClaudeCode => claude()?(&["mcp", "remove", "--scope", "user", name]),
            Client::Codex => {
                let path = codex_config();
                match std::fs::read_to_string(&path) {
                    Ok(text) => write(&path, &codex_without(&text, name)),
                    Err(_) => Ok(()),
                }
            }
            Client::Other => Ok(()),
            Client::Command => {
                let install = command_install(&Entry::default())?;
                #[cfg(unix)]
                return install.remove_owned(None);
                #[cfg(windows)]
                install.remove()
            }
        }
    }

    fn found(&self, client: Client) -> bool {
        match client {
            Client::ClaudeCode => {
                home().join(".claude.json").exists() || home().join(".claude").is_dir()
            }
            Client::Codex => codex_config().parent().is_some_and(Path::is_dir),
            Client::Other | Client::Command => true,
        }
    }

    fn add_skills(
        &self,
        programs: &[Client],
        kept: &[super::skill::Kept],
    ) -> Vec<super::skill::Kept> {
        match (super::skill::real_home(), super::bridge::flatpak_id()) {
            (Some(home), None) => super::skill::add(&home, programs, kept),
            _ => kept.to_vec(),
        }
    }

    fn remove_skills(&self, kept: &[super::skill::Kept]) -> Vec<(Client, super::skill::Removed)> {
        match super::skill::real_home() {
            Some(home) => super::skill::remove_all(&home, kept),
            None => Vec::new(),
        }
    }

    fn look_skills(&self, kept: &[super::skill::Kept]) -> Vec<super::skill::Place> {
        match super::skill::real_home() {
            Some(home) => super::skill::look_all(&home, kept),
            None => vec![super::skill::Place::Missing; kept.len()],
        }
    }

    fn skill_at(&self, kept: &super::skill::Kept) -> Option<PathBuf> {
        super::skill::at(&super::skill::real_home()?, kept.program, &kept.name)
    }

    #[cfg(not(windows))]
    fn searches(&self, folder: &Path) -> bool {
        shell_path().is_some_and(|path| super::cli::searched(&path, folder))
    }

    #[cfg(windows)]
    fn searches(&self, _folder: &Path) -> bool {
        match command_install(&Entry::default()) {
            Ok(install) => install.on_path(&super::cli::Registry),
            Err(_) => true,
        }
    }

    fn start_sign_in(
        &self,
        cli: super::runner::Cli,
        found: &super::ready::Found,
        heard: futures::channel::mpsc::UnboundedSender<super::sign_in::Heard>,
    ) -> std::io::Result<Box<dyn super::sign_in::Session>> {
        let program = (found.program.as_deref()).ok_or(std::io::ErrorKind::NotFound)?;
        let runs = super::wall::runs(cli, super::wall::available());
        super::sign_in::start(cli, program, found.path.as_deref(), runs, heard)
    }

    fn start_install(
        &self,
        cli: super::runner::Cli,
        ended: futures::channel::mpsc::UnboundedSender<super::sign_in::Ended>,
    ) -> std::io::Result<Box<dyn super::sign_in::Session>> {
        super::install::start(cli, ended)
    }

    fn sign_out(
        &self,
        cli: super::runner::Cli,
        found: &super::ready::Found,
    ) -> Result<(), Option<String>> {
        let program = found.program.as_deref().ok_or(None)?;
        let kept = match super::wall::runs(cli, super::wall::available()) {
            super::wall::Runs::Not => return Err(None),
            super::wall::Runs::Boxed => Some(super::sign_in::box_file(cli).ok_or(None)?),
            super::wall::Runs::Unboxed => None,
        };
        super::sign_in::sign_out(cli, program, found.path.as_deref(), kept.as_deref())
    }
}

fn command_install(entry: &Entry) -> Result<super::cli::Install, String> {
    let bridge = match entry.command.as_str() {
        "" => std::env::current_exe()
            .unwrap_or_default()
            .with_file_name(super::bridge::NAME),
        bridge => PathBuf::from(bridge),
    };
    let file = super::cli::agent_file(Path::new(&crate::profile_dir()));
    #[cfg(windows)]
    return Ok(super::cli::Install::windows(
        &bridge,
        &std::env::var("LOCALAPPDATA").unwrap_or_default(),
        file,
    ));
    #[cfg(not(windows))]
    Ok(super::cli::Install {
        folder: super::cli::folder(&home()),
        program: bridge.with_file_name(super::cli::PROGRAM),
        file,
        linked: super::bridge::flatpak_id().is_none(),
        store: false,
        old: super::cli::OLD_LINK.into(),
    })
}

pub fn home() -> PathBuf {
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    PathBuf::from(home.unwrap_or_default())
}

pub fn claude_add(entry: &Entry) -> Vec<String> {
    let server = entry.json().to_string();
    ["mcp", "add-json", "--scope", "user", &entry.name, &server]
        .map(String::from)
        .into()
}

const NO_CLAUDE: &str = "Claude Code's claude command isn't installed.";

fn claude() -> Result<impl Fn(&[&str]) -> Result<(), String>, String> {
    let (program, path) = find_claude().ok_or(NO_CLAUDE)?;
    Ok(move |arguments: &[&str]| {
        let mut command = crate::child::command(&program);
        command.env("PATH", &path).args(arguments);
        let output = command.output().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => NO_CLAUDE.into(),
            _ => error.to_string(),
        })?;
        match output.status.success() {
            true => Ok(()),
            false => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        }
    })
}

#[cfg(windows)]
fn find_claude() -> Option<(PathBuf, String)> {
    windows_find("claude")
}

#[cfg(windows)]
pub fn windows_find(name: &str) -> Option<(PathBuf, String)> {
    let var = |name: &str| std::env::var(name).ok();
    let path = windows_path(&var, registry_path(false), registry_path(true));
    let folders = windows_folders(&var, &path);
    Some((
        windows_program(name, &folders, var("PATHEXT"))?,
        path.join(";"),
    ))
}

#[cfg(not(windows))]
fn find_claude() -> Option<(PathBuf, String)> {
    let var = |name: &str| std::env::var(name).ok();
    let home = home();
    let npmrc = std::fs::read_to_string(home.join(".npmrc")).ok();
    let npm = npm_bin(&var, &home, npmrc.as_deref());
    let folders = unix_folders(&[var("PATH"), shell_path()], &home, npm, Path::new("/"));
    let path = folders
        .iter()
        .map(|folder| folder.to_string_lossy())
        .collect::<Vec<_>>();
    Some((unix_claude(&folders)?, path.join(":")))
}

#[cfg(not(windows))]
fn unix_folders(
    paths: &[Option<String>],
    home: &Path,
    npm: Option<PathBuf>,
    root: &Path,
) -> Vec<PathBuf> {
    let path = paths.iter().flatten().flat_map(|path| path.split(':'));
    let path = path
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute());
    let installed = [
        Some(home.join(".local/bin")),
        npm,
        Some(root.join("opt/homebrew/bin")),
        Some(root.join("usr/local/bin")),
        Some(home.join(".claude/local")),
    ];
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in path.chain(installed.into_iter().flatten()) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

#[cfg(unix)]
fn unix_claude(folders: &[PathBuf]) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runs = |program: &PathBuf| {
        (program.metadata())
            .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
    };
    folders
        .iter()
        .map(|folder| folder.join("claude"))
        .find(runs)
}

#[cfg(not(windows))]
fn npm_bin(
    var: &dyn Fn(&str) -> Option<String>,
    home: &Path,
    npmrc: Option<&str>,
) -> Option<PathBuf> {
    let set = npmrc.unwrap_or_default().lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "prefix").then(|| value.trim().trim_matches('"').to_string())
    });
    let prefix = (var("npm_config_prefix")
        .or_else(|| var("NPM_CONFIG_PREFIX"))
        .or(set))
    .filter(|prefix| !prefix.is_empty())?;
    let home = home.to_string_lossy();
    let prefix = prefix.replace("${HOME}", &home);
    let prefix = match prefix.strip_prefix("~/") {
        Some(rest) => format!("{home}/{rest}"),
        None => prefix,
    };
    Some(Path::new(&prefix).join("bin"))
}

#[cfg(unix)]
const SHELL_PATH: &str = "ilo-shell-path=";

#[cfg(not(windows))]
const PRINT_PATH: &str = r#"printf '\nilo-shell-path=%s\n' "$PATH""#;

#[cfg(not(windows))]
const SHELL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(not(windows))]
fn shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let mut command = crate::child::command(shell);
    command.args(["-i", "-l", "-c", PRINT_PATH]);
    printed_path(command, SHELL_WAIT)
}

#[cfg(unix)]
fn printed_path(mut command: Command, wait: std::time::Duration) -> Option<String> {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut shell = command.spawn().ok()?;
    let output = shell.stdout.take()?;
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output).lines().map_while(Result::ok);
        _ = send.send(lines.find_map(|line| line.strip_prefix(SHELL_PATH).map(String::from)));
    });
    let path = receive.recv_timeout(wait);
    if path.is_err() {
        unsafe { libc::kill(-(shell.id() as libc::pid_t), libc::SIGKILL) };
    }
    std::thread::spawn(move || shell.wait());
    path.ok().flatten()
}

#[cfg(any(windows, test))]
fn windows_path(
    var: &dyn Fn(&str) -> Option<String>,
    system: Option<String>,
    user: Option<String>,
) -> Vec<String> {
    [var("PATH"), system, user]
        .into_iter()
        .flatten()
        .flat_map(|path| {
            path.split(';')
                .map(|folder| expand(folder.trim().trim_matches('"'), var))
                .filter(|folder| !folder.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(any(windows, test))]
fn windows_folders(var: &dyn Fn(&str) -> Option<String>, path: &[String]) -> Vec<PathBuf> {
    let installed: [(&str, &[&str]); 3] = [
        ("USERPROFILE", &[".local", "bin"]),
        ("LOCALAPPDATA", &["Microsoft", "WinGet", "Links"]),
        ("APPDATA", &["npm"]),
    ];
    let installed = installed.into_iter().filter_map(|(root, folder)| {
        let root = PathBuf::from(var(root).filter(|root| !root.is_empty())?);
        Some(folder.iter().fold(root, |path, part| path.join(part)))
    });
    path.iter().map(PathBuf::from).chain(installed).collect()
}

#[cfg(any(windows, test))]
fn windows_program(name: &str, folders: &[PathBuf], pathext: Option<String>) -> Option<PathBuf> {
    let pathext = pathext.unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
    let extensions: Vec<String> = (pathext.split(';'))
        .map(|extension| extension.trim().to_ascii_lowercase())
        .filter(|extension| [".com", ".exe", ".bat", ".cmd"].contains(&extension.as_str()))
        .collect();
    (folders.iter())
        .flat_map(|folder| {
            (extensions.iter()).map(move |extension| folder.join(format!("{name}{extension}")))
        })
        .find(|program| program.is_file())
}

#[cfg(any(windows, test))]
fn expand(text: &str, var: &dyn Fn(&str) -> Option<String>) -> String {
    let mut expanded = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let Some(length) = rest[start + 1..].find('%') else {
            break;
        };
        let end = start + 1 + length;
        expanded += &rest[..start];
        match var(&rest[start + 1..end]) {
            Some(value) => expanded += &value,
            None => expanded += &rest[start..=end],
        }
        rest = &rest[end + 1..];
    }
    expanded + rest
}

#[cfg(windows)]
fn registry_path(user: bool) -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
        RegGetValueW,
    };
    let (key, folder) = match user {
        true => (HKEY_CURRENT_USER, "Environment"),
        false => (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    };
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (folder, name) = (wide(folder), wide("Path"));
    let read = |data: *mut core::ffi::c_void, size: &mut u32| unsafe {
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
        RegGetValueW(
            key,
            folder.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            data,
            size,
        )
    };
    let mut size = 0;
    (read(std::ptr::null_mut(), &mut size) == 0).then_some(())?;
    let mut text = vec![0u16; (size as usize).div_ceil(2)];
    (read(text.as_mut_ptr().cast(), &mut size) == 0).then_some(())?;
    text.truncate(size as usize / 2);
    let text = String::from_utf16_lossy(&text);
    Some(text.trim_end_matches('\0').to_string())
}

pub fn codex_config() -> PathBuf {
    let home = std::env::var("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home().join(".codex"));
    home.join("config.toml")
}

fn codex_table(name: &str) -> String {
    format!("[mcp_servers.{}]", toml_key(name))
}

fn toml_key(name: &str) -> String {
    match name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        true => name.into(),
        false => toml_string(name),
    }
}

fn toml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn codex_with(text: &str, entry: &Entry) -> String {
    let mut text = codex_without(text, &entry.name);
    if !text.is_empty() && !text.ends_with("\n\n") {
        text += if text.ends_with('\n') { "\n" } else { "\n\n" };
    }
    text += &format!(
        "{}\ncommand = {}\nargs = [{}]\nenv = {{ {} = {} }}\n",
        codex_table(&entry.name),
        toml_string(&entry.command),
        entry
            .args
            .iter()
            .map(|arg| toml_string(arg))
            .collect::<Vec<_>>()
            .join(", "),
        toml_string(bridge::TOKEN),
        toml_string(&entry.token),
    );
    text
}

pub fn codex_without(text: &str, name: &str) -> String {
    let table = codex_table(name);
    let subtable = format!("{}.", &table[..table.len() - 1]);
    let mut kept: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == table || trimmed.starts_with(&subtable);
        }
        if !inside {
            kept.push(line);
        }
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    match kept.is_empty() {
        true => String::new(),
        false => kept.join("\n") + "\n",
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let error = |error: std::io::Error| format!("{}: {error}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(error)?;
    }
    write_private(path, text.as_bytes()).map_err(error)
}

pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_private_by(path, bytes, |from, to| std::fs::rename(from, to))
}

fn write_private_by(
    path: &Path,
    bytes: &[u8],
    rename: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io::Write;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = path.with_file_name(name);
    _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = (options.open(&new))
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|_| rename(&new, path));
    if written.is_err() {
        _ = std::fs::remove_file(&new);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_up_apps_line_says_where_not_connected() {
        for client in [Client::ClaudeCode, Client::Codex] {
            let line = client.set_up_line();
            assert!(line.contains(client.config()), "{line}");
            assert!(!line.to_lowercase().contains("connected"), "{line}");
        }
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("ilo-private-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_write_cut_off_leaves_the_old_file_whole() {
        let path = folder("cut").join("index.json");
        write_private(&path, b"[{\"id\":\"old\"}]").unwrap();
        let cut = write_private_by(&path, b"[{\"id\":\"new\"}]", |_, _| {
            Err(std::io::Error::other("the browser went"))
        });
        assert!(cut.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[{\"id\":\"old\"}]");
        write_private(&path, b"[]").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
    }

    #[cfg(unix)]
    #[test]
    fn a_private_write_is_its_owners_alone() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder("mode");
        let path = folder.join("agents.json");
        std::fs::write(&path, b"{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"{\"a\":1}").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let elsewhere = folder.join("elsewhere");
        std::fs::write(&elsewhere, b"theirs").unwrap();
        let link = folder.join("linked.json");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        write_private(&link, b"mine").unwrap();
        assert_eq!(std::fs::read(&elsewhere).unwrap(), b"theirs");
        assert_eq!(std::fs::read(&link).unwrap(), b"mine");
        assert_eq!(
            std::fs::read_dir(&folder).unwrap().count(),
            3,
            "a file was left beside"
        );
    }

    fn entry() -> Entry {
        Entry {
            name: "ilo".into(),
            command: "/Applications/ilo.app/Contents/MacOS/mcp-bridge".into(),
            args: vec!["/Users/me/Library/Application Support/ilo/Agents.sock".into()],
            token: "t0k".into(),
        }
    }

    #[test]
    fn codex_gets_one_table_for_the_browser() {
        let mine = "model = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let once = codex_with(mine, &entry());
        assert_eq!(
            once,
            "model = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\"\n\n[mcp_servers.ilo]\n\
             command = \"/Applications/ilo.app/Contents/MacOS/mcp-bridge\"\n\
             args = [\"/Users/me/Library/Application Support/ilo/Agents.sock\"]\n\
             env = { \"BROWSER_AGENT_TOKEN\" = \"t0k\" }\n"
        );
        let new_token = Entry {
            token: "n3w".into(),
            ..entry()
        };
        let twice = codex_with(&once, &new_token);
        assert_eq!(twice.matches("[mcp_servers.ilo]").count(), 1);
        assert!(twice.contains("\"n3w\"") && !twice.contains("\"t0k\""));
        assert_eq!(
            codex_with("", &entry()).lines().next(),
            Some("[mcp_servers.ilo]")
        );
    }

    #[test]
    fn codex_loses_only_the_browsers_table() {
        let mine = "model = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let connected = codex_with(mine, &entry()) + "[mcp_servers.ilo.env]\nA = \"b\"\n";
        assert_eq!(codex_without(&connected, "ilo"), mine);
        assert_eq!(codex_without(mine, "ilo"), mine);
        assert_eq!(codex_without(&codex_with("", &entry()), "ilo"), "");
        let dev = codex_with(
            mine,
            &Entry {
                name: "ilo-dev".into(),
                ..entry()
            },
        );
        assert!(codex_without(&dev, "ilo").contains("[mcp_servers.ilo-dev]"));
    }

    #[test]
    fn claude_code_adds_the_bridge_with_the_token() {
        let arguments = claude_add(&entry());
        assert_eq!(
            arguments[..5],
            ["mcp", "add-json", "--scope", "user", "ilo"]
        );
        let server: serde_json::Value = serde_json::from_str(&arguments[5]).unwrap();
        assert_eq!(server["type"], "stdio");
        assert_eq!(
            server["command"],
            "/Applications/ilo.app/Contents/MacOS/mcp-bridge"
        );
        assert_eq!(
            server["args"][0],
            "/Users/me/Library/Application Support/ilo/Agents.sock"
        );
        assert_eq!(server["env"]["BROWSER_AGENT_TOKEN"], "t0k");
    }

    fn home_with(programs: &[&[&str]]) -> PathBuf {
        static HOMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = HOMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home =
            std::env::temp_dir().join(format!("claude-home-{}-{number}", std::process::id()));
        _ = std::fs::remove_dir_all(&home);
        for program in programs {
            let program = program
                .iter()
                .fold(home.clone(), |path, part| path.join(part));
            std::fs::create_dir_all(program.parent().unwrap()).unwrap();
            std::fs::write(&program, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let runs = std::fs::Permissions::from_mode(0o755);
                std::fs::set_permissions(&program, runs).unwrap();
            }
        }
        home
    }

    const NATIVE: &[&str] = &[".local", "bin", "claude.exe"];
    const WINGET: &[&str] = &[
        "AppData",
        "Local",
        "Microsoft",
        "WinGet",
        "Links",
        "claude.exe",
    ];
    const NPM: &[&str] = &["AppData", "Roaming", "npm", "claude.cmd"];

    fn found_in(home: &Path, path: &str, user: Option<&str>) -> Option<PathBuf> {
        cli_in("claude", home, path, user)
    }

    fn cli_in(name: &str, home: &Path, path: &str, user: Option<&str>) -> Option<PathBuf> {
        let var = |name: &str| match name {
            "USERPROFILE" => Some(home.to_string_lossy().into_owned()),
            "LOCALAPPDATA" => Some(
                home.join("AppData")
                    .join("Local")
                    .to_string_lossy()
                    .into_owned(),
            ),
            "APPDATA" => Some(
                home.join("AppData")
                    .join("Roaming")
                    .to_string_lossy()
                    .into_owned(),
            ),
            "PATH" => Some(path.into()),
            _ => None,
        };
        let path = windows_path(&var, None, user.map(String::from));
        let pathext = Some(".COM;.EXE;.BAT;.CMD;.VBS;.JS".into());
        let found = windows_program(name, &windows_folders(&var, &path), pathext);
        found.map(|program| program.strip_prefix(home).unwrap().to_path_buf())
    }

    fn at(parts: &[&str]) -> Option<PathBuf> {
        Some(parts.iter().collect())
    }

    #[test]
    fn windows_finds_claude_however_it_was_installed() {
        assert_eq!(found_in(&home_with(&[]), "", None), None);
        assert_eq!(found_in(&home_with(&[NATIVE]), "", None), at(NATIVE));
        assert_eq!(found_in(&home_with(&[WINGET]), "", None), at(WINGET));
        assert_eq!(found_in(&home_with(&[NPM]), "", None), at(NPM));
        assert_eq!(found_in(&home_with(&[NATIVE, NPM]), "", None), at(NATIVE));

        let both = home_with(&[NATIVE, WINGET]);
        assert_eq!(found_in(&both, "", None), at(NATIVE));
        let folder = |parts: &[&str]| {
            let parts = &parts[..parts.len() - 1];
            parts
                .iter()
                .fold(both.clone(), |path, part| path.join(part))
                .to_string_lossy()
                .into_owned()
        };
        let (native, winget) = (folder(NATIVE), folder(WINGET));
        assert_eq!(
            found_in(&both, &format!("{winget};{native}"), None),
            at(WINGET)
        );
        assert_eq!(
            found_in(&both, &format!("\"{native}\";{winget}"), None),
            at(NATIVE)
        );
        let separator = std::path::MAIN_SEPARATOR;
        let user = format!(
            "%NOT_SET%;%LOCALAPPDATA%{separator}Microsoft{separator}WinGet{separator}Links"
        );
        assert_eq!(found_in(&both, "", Some(&user)), at(WINGET));
    }

    #[test]
    fn windows_takes_pathexts_order_in_a_folder() {
        let home = home_with(&[
            &["bin", "claude.js"],
            &["bin", "claude.cmd"],
            &["bin", "claude.exe"],
        ]);
        let path = home.join("bin").to_string_lossy().into_owned();
        assert_eq!(found_in(&home, &path, None), at(&["bin", "claude.exe"]));
        std::fs::remove_file(home.join("bin").join("claude.exe")).unwrap();
        assert_eq!(found_in(&home, &path, None), at(&["bin", "claude.cmd"]));
        std::fs::remove_file(home.join("bin").join("claude.cmd")).unwrap();
        assert_eq!(found_in(&home, &path, None), None);
    }

    #[test]
    fn windows_finds_codex_however_it_was_installed() {
        const NPM_CODEX: &[&str] = &["AppData", "Roaming", "npm", "codex.cmd"];
        const NPM_PS1: &[&str] = &["AppData", "Roaming", "npm", "codex.ps1"];
        const WINGET_CODEX: &[&str] = &[
            "AppData",
            "Local",
            "Microsoft",
            "WinGet",
            "Links",
            "codex.exe",
        ];
        const TOOLS_CODEX: &[&str] = &["tools", "codex.exe"];
        assert_eq!(cli_in("codex", &home_with(&[NPM_PS1]), "", None), None);
        assert_eq!(
            cli_in("codex", &home_with(&[NPM_CODEX, NPM_PS1]), "", None),
            at(NPM_CODEX)
        );
        assert_eq!(
            cli_in("codex", &home_with(&[WINGET_CODEX]), "", None),
            at(WINGET_CODEX)
        );
        assert_eq!(cli_in("codex", &home_with(&[NATIVE, NPM]), "", None), None);

        let home = home_with(&[TOOLS_CODEX, NPM_CODEX]);
        let tools = home.join("tools").to_string_lossy().into_owned();
        let gone = home.join("gone").to_string_lossy().into_owned();
        assert_eq!(cli_in("codex", &home, &gone, None), at(NPM_CODEX));
        assert_eq!(
            cli_in("codex", &home, &format!("{gone};{tools}"), None),
            at(TOOLS_CODEX)
        );
        assert_eq!(cli_in("codex", &home, &gone, Some(&tools)), at(TOOLS_CODEX));
    }

    #[test]
    fn windows_expands_the_registrys_path() {
        let var = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\Me Too".to_string());
        assert_eq!(
            expand(r"%USERPROFILE%\.local\bin", &var),
            r"C:\Users\Me Too\.local\bin"
        );
        assert_eq!(expand(r"%NOPE%\x;100%", &var), r"%NOPE%\x;100%");
        assert_eq!(
            windows_path(
                &var,
                Some(r"C:\Windows;;".into()),
                Some(r#""%USERPROFILE%\bin""#.into())
            ),
            [r"C:\Windows", r"C:\Users\Me Too\bin"]
        );
    }

    #[cfg(not(windows))]
    const LOCAL: &[&str] = &[".local", "bin", "claude"];
    #[cfg(not(windows))]
    const NPM_PREFIX: &[&str] = &[".npm-global", "bin", "claude"];
    #[cfg(not(windows))]
    const HOMEBREW: &[&str] = &["opt", "homebrew", "bin", "claude"];
    #[cfg(not(windows))]
    const USR_LOCAL: &[&str] = &["usr", "local", "bin", "claude"];
    #[cfg(not(windows))]
    const CLAUDE_LOCAL: &[&str] = &[".claude", "local", "claude"];
    #[cfg(not(windows))]
    const TOOLS: &[&str] = &["tools", "bin", "claude"];

    #[cfg(not(windows))]
    fn unix_found_in(home: &Path, path: &str, shell: Option<&str>) -> Option<PathBuf> {
        let npmrc = std::fs::read_to_string(home.join(".npmrc")).ok();
        let npm = npm_bin(&|_| None, home, npmrc.as_deref());
        let folders = unix_folders(
            &[Some(path.into()), shell.map(String::from)],
            home,
            npm,
            home,
        );
        let found = unix_claude(&folders);
        found.map(|program| program.strip_prefix(home).unwrap().to_path_buf())
    }

    #[cfg(not(windows))]
    #[test]
    fn finds_claude_however_it_was_installed() {
        assert_eq!(unix_found_in(&home_with(&[]), "/usr/bin:/bin", None), None);
        assert_eq!(
            unix_found_in(&home_with(&[LOCAL]), "/usr/bin:/bin", None),
            at(LOCAL)
        );
        assert_eq!(
            unix_found_in(&home_with(&[HOMEBREW]), "", None),
            at(HOMEBREW)
        );
        assert_eq!(
            unix_found_in(&home_with(&[USR_LOCAL]), "", None),
            at(USR_LOCAL)
        );
        assert_eq!(
            unix_found_in(&home_with(&[CLAUDE_LOCAL]), "", None),
            at(CLAUDE_LOCAL)
        );
        let npm = home_with(&[NPM_PREFIX]);
        assert_eq!(unix_found_in(&npm, "", None), None);
        std::fs::write(npm.join(".npmrc"), "; mine\nprefix = ~/.npm-global\n").unwrap();
        assert_eq!(unix_found_in(&npm, "", None), at(NPM_PREFIX));
        let tools = home_with(&[TOOLS]);
        let folder = tools.join("tools/bin");
        assert_eq!(unix_found_in(&tools, "/usr/bin", None), None);
        assert_eq!(
            unix_found_in(&tools, "/usr/bin", folder.to_str()),
            at(TOOLS)
        );

        let two = home_with(&[TOOLS, LOCAL, HOMEBREW]);
        let (tools, local) = (two.join("tools/bin"), two.join(".local/bin"));
        let (tools, local) = (tools.to_str().unwrap(), local.to_str().unwrap());
        assert_eq!(unix_found_in(&two, "", None), at(LOCAL));
        assert_eq!(unix_found_in(&two, "", Some(tools)), at(TOOLS));
        assert_eq!(
            unix_found_in(&two, "", Some(&format!("{local}:{tools}"))),
            at(LOCAL)
        );
        assert_eq!(unix_found_in(&two, local, Some(tools)), at(LOCAL));
    }

    #[cfg(not(windows))]
    #[test]
    fn passes_over_a_claude_that_doesnt_run() {
        use std::os::unix::fs::PermissionsExt;
        let home = home_with(&[TOOLS, HOMEBREW]);
        let tools = home.join("tools/bin");
        std::fs::set_permissions(tools.join("claude"), std::fs::Permissions::from_mode(0o644))
            .unwrap();
        std::fs::create_dir_all(home.join(".local/bin/claude")).unwrap();
        assert_eq!(
            unix_found_in(&home, tools.to_str().unwrap(), None),
            at(HOMEBREW)
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn claude_gets_each_folder_once() {
        let paths = [
            Some("/usr/bin:/bin".into()),
            Some("/Users/me/.local/bin:bin:/usr/bin::/opt/homebrew/bin".into()),
        ];
        let folders = unix_folders(&paths, Path::new("/Users/me"), None, Path::new("/"));
        let path = [
            "/usr/bin",
            "/bin",
            "/Users/me/.local/bin",
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Users/me/.claude/local",
        ];
        assert_eq!(folders, path.map(PathBuf::from));
    }

    #[cfg(not(windows))]
    #[test]
    fn finds_npms_folder_where_the_user_moved_it() {
        let home = Path::new("/Users/me");
        let unset = |_: &str| None;
        let bin = |path: &str| Some(PathBuf::from(path));
        assert_eq!(npm_bin(&unset, home, None), None);
        assert_eq!(
            npm_bin(&unset, home, Some("registry=https://registry.npmjs.org/\n")),
            None
        );
        let packages = Some("prefix=${HOME}/.npm-packages");
        assert_eq!(
            npm_bin(&unset, home, packages),
            bin("/Users/me/.npm-packages/bin")
        );
        assert_eq!(
            npm_bin(&unset, home, Some("prefix = \"/opt/npm\"")),
            bin("/opt/npm/bin")
        );
        let set = |name: &str| (name == "npm_config_prefix").then(|| "~/npm".to_string());
        assert_eq!(
            npm_bin(&set, home, Some("prefix=/opt/npm")),
            bin("/Users/me/npm/bin")
        );
    }

    #[cfg(not(windows))]
    fn sh(script: &str) -> Command {
        let mut command = crate::child::command("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[cfg(not(windows))]
    #[test]
    fn reads_the_path_the_shell_prints() {
        let wait = std::time::Duration::from_secs(10);
        let rc = format!("echo Welcome; read answer; PATH=/tools/bin:/usr/bin; {PRINT_PATH}");
        assert_eq!(
            printed_path(sh(&rc), wait).as_deref(),
            Some("/tools/bin:/usr/bin")
        );
        assert_eq!(printed_path(sh("echo Welcome"), wait), None);
        assert_eq!(
            printed_path(crate::child::command("/no/such/shell"), wait),
            None
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn gives_up_on_a_shell_that_hangs() {
        let start = std::time::Instant::now();
        let hangs = sh(&format!("sleep 30; {PRINT_PATH}"));
        assert_eq!(
            printed_path(hangs, std::time::Duration::from_millis(200)),
            None
        );
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }
}
