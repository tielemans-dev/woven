use super::{CHANGED, Error};
use std::{
    ffi::OsString,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

pub const MISSING: Error =
    "Git isn’t installed here. Install Git or the Command Line Tools, then check again.";
pub const REFUSED: Error = concat!(
    "This repository’s own Git settings can run programs or redirect connections. ",
    env!("PRODUCT_TITLE"),
    " keeps it read only."
);
const BROKEN: Error = concat!(
    "This folder isn’t a plain Git repository at its top level. ",
    env!("PRODUCT_TITLE"),
    " keeps it read only."
);
const FAILED: Error = "Git couldn’t finish. Nothing was forced. Check the repository in Terminal.";
const OFFLINE: Error =
    "Can’t reach the remote. Check your connection and try again. Nothing changed locally.";
const SIGN_IN: Error = concat!(
    "The remote needs you to sign in. ",
    env!("PRODUCT_TITLE"),
    " doesn’t handle Git passwords or keys. Connect once with Git in Terminal, then try again."
);
const BEHIND: Error = "The remote has newer commits. Check for updates and bring them in first.";
const IDENTITY: Error =
    "Set your Git name and email first (git config --global user.name and user.email).";
const OVERLAP: Error =
    "Start with a clean folder. Commit or set aside all local changes before updating.";
const LIMIT: Error = "The changes are too large to review here. Review and apply them in Git.";
const REVIEW_COMMITS: usize = 120;
const REVIEW_FILES: usize = 300;
const MIXED: Error =
    "This note has staged changes that differ from the file. Finish them in Git first.";
const NOTHING: Error = "This note has no changes to commit.";
const MESSAGE: Error =
    "Write a one-line commit message up to 200 characters, without keys or passwords.";
const INDEX: Error =
    "The commit was saved, but Git’s index couldn’t be refreshed. Run git status in Terminal.";
const LOCAL: Duration = Duration::from_secs(20);
const NETWORK: Duration = Duration::from_secs(90);
const MAX_OUT: usize = 4 * 1024 * 1024;
const MAX_BLOB: usize = 1024 * 1024;

const SAFE: &[&str] = &[
    "--no-pager",
    "--no-replace-objects",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.askPass=",
    "-c",
    "core.pager=cat",
    "-c",
    "credential.interactive=false",
    "-c",
    "commit.gpgSign=false",
    "-c",
    "tag.gpgSign=false",
    "-c",
    "log.showSignature=false",
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
    "-c",
    "merge.autoStash=false",
    "-c",
    "color.ui=false",
    "-c",
    "submodule.recurse=false",
    "-c",
    "fetch.recurseSubmodules=false",
    "-c",
    "push.recurseSubmodules=no",
    "-c",
    "protocol.allow=never",
    "-c",
    "protocol.https.allow=always",
    "-c",
    "protocol.ssh.allow=always",
    "-c",
    "protocol.file.allow=always",
    "-c",
    "http.lowSpeedLimit=1000",
    "-c",
    "http.lowSpeedTime=20",
    "-c",
    "http.followRedirects=false",
    "-c",
    "core.attributesFile=/dev/null",
    "-c",
    "user.useConfigOnly=true",
    "-c",
    "credential.helper=",
    "-c",
    "fetch.prune=false",
    "-c",
    "fetch.pruneTags=false",
    "-c",
    "push.gpgSign=false",
];

#[cfg(target_os = "macos")]
const PLACES: &[&str] = &[
    "/opt/homebrew/bin/git",
    "/usr/local/bin/git",
    "/Library/Developer/CommandLineTools/usr/bin/git",
    "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
];
#[cfg(not(target_os = "macos"))]
const PLACES: &[&str] = &["/usr/bin/git", "/usr/local/bin/git", "/bin/git"];

pub struct Git {
    program: PathBuf,
    home: Option<OsString>,
}

struct Out {
    ok: bool,
    stdout: Vec<u8>,
    stderr: String,
}
impl Out {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_owned()
    }
}

impl Git {
    pub fn find() -> Result<Git, Error> {
        if !cfg!(unix) {
            return Err("Git-connected notes are available on macOS and Linux for now.");
        }
        let program = PLACES
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
            .ok_or(MISSING)?;
        Ok(Git {
            program,
            home: std::env::var_os("HOME"),
        })
    }
    #[cfg(test)]
    pub fn isolated(home: &Path) -> Option<Git> {
        let program = PLACES.iter().map(PathBuf::from).find(|p| p.is_file())?;
        Some(Git {
            program,
            home: Some(home.into()),
        })
    }
    fn command(&self, root: &Path, index: Option<&Path>) -> std::process::Command {
        let mut command = crate::child::command(&self.program);
        let dir = self
            .program
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        command.env_clear().current_dir(root).args(SAFE)
            .env("PATH",format!("{dir}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"))
            .env("LC_ALL","C").env("LANG","C")
            .env("GIT_DIR",root.join(".git")).env("GIT_WORK_TREE",root)
            .env("GIT_TERMINAL_PROMPT","0").env("GIT_LITERAL_PATHSPECS","1").env("GIT_OPTIONAL_LOCKS","0")
            .env("GIT_CONFIG_NOSYSTEM","1").env("GIT_CONFIG_GLOBAL","/dev/null").env("GIT_ATTR_NOSYSTEM","1")
            .env("GIT_EDITOR","false").env("GIT_SSH_COMMAND","/usr/bin/ssh -F /dev/null -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=20");
        if let Some(home) = &self.home {
            command.env("HOME", home);
        }
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        command
    }
    fn run(
        &self,
        root: &Path,
        args: &[&str],
        input: Option<&[u8]>,
        index: Option<&Path>,
        wait: Duration,
    ) -> Result<Out, Error> {
        let mut command = self.command(root, index);
        if matches!(args.first(), Some(&"push" | &"fetch" | &"ls-remote")) {
            if let Some(sock) = std::env::var_os("SSH_AUTH_SOCK") {
                command.env("SSH_AUTH_SOCK", sock);
            }
        }
        if args.first() == Some(&"commit-tree") {
            self.commit_identity(root, &mut command)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|_| MISSING)?;
        let feeding =
            input
                .map(|bytes| (bytes.to_vec(), child.stdin.take()))
                .map(|(bytes, pipe)| {
                    std::thread::spawn(move || {
                        if let Some(mut pipe) = pipe {
                            _ = pipe.write_all(&bytes);
                        }
                    })
                });
        let reader = |pipe: Option<Box<dyn Read + Send>>, cap: usize| {
            std::thread::spawn(move || {
                let mut out = Vec::new();
                if let Some(pipe) = pipe {
                    _ = pipe.take(cap as u64 + 1).read_to_end(&mut out);
                }
                out
            })
        };
        let stdout = reader(
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            MAX_OUT,
        );
        let stderr = reader(
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            16 * 1024,
        );
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if start.elapsed() < wait => std::thread::sleep(Duration::from_millis(15)),
                _ => {
                    #[cfg(unix)]
                    unsafe {
                        libc::kill(-(child.id() as i32), libc::SIGKILL);
                    }
                    _ = child.kill();
                    _ = child.wait();
                    break None;
                }
            }
        };
        if let Some(feeding) = feeding {
            _ = feeding.join();
        }
        let stdout = stdout.join().unwrap_or_default();
        let stderr = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).to_lowercase();
        let Some(status) = status else {
            return Err(OFFLINE);
        };
        if stdout.len() > MAX_OUT {
            return Err(FAILED);
        }
        Ok(Out {
            ok: status.success(),
            stdout,
            stderr,
        })
    }
    fn commit_identity(
        &self,
        root: &Path,
        command: &mut std::process::Command,
    ) -> Result<(), Error> {
        let local = config(self, root)?;
        if local.refused() {
            return Err(REFUSED);
        }
        for (key, var) in [("user.name", "NAME"), ("user.email", "EMAIL")] {
            let value = if let Some(value) = local.get(key) {
                value.to_owned()
            } else {
                let home = self.home.as_deref().ok_or(IDENTITY)?;
                let global = Path::new(home).join(".gitconfig");
                let info = global.symlink_metadata().map_err(|_| IDENTITY)?;
                if !info.is_file() || info.len() > 1024 * 1024 {
                    return Err(IDENTITY);
                }
                let out = self.run(
                    root,
                    &[
                        "config",
                        "--no-includes",
                        "--file",
                        global.to_str().ok_or(IDENTITY)?,
                        "--get",
                        key,
                    ],
                    None,
                    None,
                    LOCAL,
                )?;
                if !out.ok {
                    return Err(IDENTITY);
                }
                out.text()
            };
            if value.trim().is_empty()
                || value.len() > 256
                || value.contains(['<', '>'])
                || value.chars().any(char::is_control)
            {
                return Err(IDENTITY);
            }
            command
                .env(format!("GIT_AUTHOR_{var}"), &value)
                .env(format!("GIT_COMMITTER_{var}"), &value);
        }
        Ok(())
    }
    fn ok(&self, root: &Path, args: &[&str]) -> Result<Out, Error> {
        let out = self.run(root, args, None, None, LOCAL)?;
        if out.ok {
            Ok(out)
        } else {
            Err(explain(&out.stderr))
        }
    }
}

fn explain(stderr: &str) -> Error {
    let has = |words: &[&str]| words.iter().any(|w| stderr.contains(w));
    if has(&[
        "please tell me who you are",
        "unable to auto-detect email",
        "empty ident",
    ]) {
        IDENTITY
    } else if has(&["dubious ownership"]) {
        BROKEN
    } else if has(&[
        "authentication failed",
        "permission denied",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "host key verification failed",
        "invalid username or password",
        "returned error: 403",
        "returned error: 401",
    ]) {
        SIGN_IN
    } else if has(&[
        "non-fast-forward",
        "[rejected]",
        "fetch first",
        "stale info",
        "updates were rejected",
    ]) {
        BEHIND
    } else if has(&[
        "would be overwritten",
        "not possible to fast-forward",
        "diverging branches",
    ]) {
        OVERLAP
    } else if has(&[
        "could not resolve host",
        "could not resolve hostname",
        "unable to access",
        "connection refused",
        "timed out",
        "network is unreachable",
        "no route to host",
        "could not read from remote repository",
        "failed to connect",
        "does not appear to be a git repository",
        "connection reset",
        "connection closed",
    ]) {
        OFFLINE
    } else if has(&["index.lock", "cannot lock ref", "unable to create"]) {
        CHANGED
    } else {
        FAILED
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Upstream {
    pub remote: String,
    merge: String,
    pub name: String,
    pub oid: Option<String>,
    pub shown: String,
    destination: Destination,
}
#[derive(Clone, Default, PartialEq, Eq)]
struct Destination(String);
impl std::fmt::Debug for Destination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[remote]")
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub path: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub removed: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub refused: bool,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub upstream: Option<Upstream>,
    pub ahead: usize,
    pub behind: usize,
    pub pending: Vec<Pending>,
    pub conflicts: usize,
    pub busy: Option<Error>,
}
impl Status {
    pub fn blocker(&self) -> Option<Error> {
        if self.refused {
            return Some(REFUSED);
        }
        if let Some(busy) = self.busy {
            return Some(busy);
        }
        if self.conflicts > 0 {
            return Some(concat!(
                "Resolve the conflicts in Git first. ",
                env!("PRODUCT_TITLE"),
                " won’t write while a conflict is open."
            ));
        }
        if self.branch.is_none() {
            return Some("HEAD is detached. Check out a branch in Git first.");
        }
        if self.head.is_none() {
            return Some("Make the first commit with Git in Terminal first.");
        }
        None
    }
    pub fn note(&self, rel: &str) -> Option<&Pending> {
        self.pending.iter().find(|p| p.path == rel)
    }
    fn ready(&self) -> Result<(&str, &str), Error> {
        if let Some(e) = self.blocker() {
            return Err(e);
        }
        Ok((
            self.branch.as_deref().unwrap_or_default(),
            self.head.as_deref().unwrap_or_default(),
        ))
    }
}

fn git_dir(root: &Path) -> Result<PathBuf, Error> {
    let dir = root.join(".git");
    let meta = dir.symlink_metadata().map_err(|_| BROKEN)?;
    if !meta.is_dir() || dir.join("commondir").symlink_metadata().is_ok() {
        return Err(BROKEN);
    }
    for name in [
        "HEAD",
        "objects",
        "refs",
        "index",
        "logs",
        "packed-refs",
        "info",
        "objects/info/alternates",
    ] {
        if dir
            .join(name)
            .symlink_metadata()
            .is_ok_and(|m| m.is_symlink() || name == "objects/info/alternates")
        {
            return Err(BROKEN);
        }
    }
    let config = dir.join("config").symlink_metadata().map_err(|_| BROKEN)?;
    if !config.is_file() || config.len() > 64 * 1024 {
        return Err(BROKEN);
    }
    Ok(dir)
}
pub fn is_repository(root: &Path) -> bool {
    git_dir(root).is_ok()
}

fn busy(dir: &Path) -> Option<Error> {
    let at = |name: &str| dir.join(name).symlink_metadata().is_ok();
    if at("rebase-merge") || at("rebase-apply") {
        Some("A rebase is in progress. Finish or abort it in Git first.")
    } else if at("MERGE_HEAD") {
        Some("A merge is in progress. Finish or abort it in Git first.")
    } else if at("CHERRY_PICK_HEAD") || at("REVERT_HEAD") || at("sequencer") {
        Some("A cherry-pick or revert is in progress. Finish it in Git first.")
    } else if at("BISECT_LOG") {
        Some("A bisect is in progress. Finish it in Git first.")
    } else if at("index.lock") {
        Some("Git is busy in another app. Try again when it finishes.")
    } else {
        None
    }
}

pub fn remote_ok(url: &str) -> bool {
    if url.is_empty()
        || url.len() > 2048
        || url.starts_with('-')
        || url.contains(['?', '#', '\\'])
        || !plain(url)
        || super::sensitive(url)
    {
        return false;
    }
    if url.starts_with('/') {
        return !url.starts_with("//");
    }
    if url.starts_with("file:///") {
        return url::Url::parse(url)
            .ok()
            .is_some_and(|u| u.to_file_path().is_ok());
    }
    if url.starts_with("https://") || url.starts_with("ssh://") {
        let Ok(parsed) = url::Url::parse(url) else {
            return false;
        };
        return parsed.host().is_some()
            && parsed.password().is_none()
            && parsed.path() != "/"
            && !url.contains(' ')
            && (parsed.scheme() == "ssh" || parsed.username().is_empty())
            && !parsed.username().starts_with('-');
    }
    if url.contains("::") || url.contains("://") {
        return false;
    }
    let Some((host, path)) = url.split_once(':') else {
        return false;
    };
    !host.is_empty()
        && !path.is_empty()
        && !path.starts_with('-')
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_@".contains(&c))
        && !url.contains(' ')
}
fn plain(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
pub fn shown(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    if url.starts_with('/') {
        return url.to_owned();
    }
    let rest = ["https://", "ssh://", "file://"]
        .iter()
        .find_map(|s| url.strip_prefix(s))
        .unwrap_or(url);
    let host_end = rest.find('/').unwrap_or(rest.len());
    match rest[..host_end].rfind('@') {
        Some(at) => rest[at + 1..].to_owned(),
        None => rest.to_owned(),
    }
}
fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && plain(name)
        && !name.starts_with('-')
        && name.len() <= 200
        && !name.contains("..")
        && !name.ends_with(".lock")
        && !name
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
}

struct Config(Vec<(String, Option<String>)>);
impl Config {
    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_deref())
    }
    fn refused(&self) -> bool {
        let mut routes = std::collections::HashSet::new();
        for (k, v) in &self.0 {
            if !inert(k, v.as_deref())
                || (k.starts_with("remote.") || k.starts_with("branch.")) && !routes.insert(k)
            {
                return true;
            }
        }
        false
    }
}
fn inert(key: &str, value: Option<&str>) -> bool {
    let (Some(dot), Some(last)) = (key.find('.'), key.rfind('.')) else {
        return false;
    };
    let section = key[..dot].to_ascii_lowercase();
    let name = key[last + 1..].to_ascii_lowercase();
    let sub = dot != last;
    let value = value.unwrap_or("true");
    match (section.as_str(), sub, name.as_str()) {
        ("core", false, "bare") => value.eq_ignore_ascii_case("false"),
        ("core", false, "repositoryformatversion") => matches!(value, "0" | "1"),
        (
            "core",
            false,
            "filemode" | "logallrefupdates" | "ignorecase" | "precomposeunicode" | "symlinks"
            | "autocrlf" | "eol" | "safecrlf" | "quotepath" | "checkstat" | "trustctime",
        ) => true,
        ("extensions", false, "objectformat" | "refstorage") => true,
        ("remote", true, "url") => name_ok(&key[dot + 1..last]) && remote_ok(value),
        ("remote", true, "fetch") => {
            let remote = &key[dot + 1..last];
            let spec = value.strip_prefix('+').unwrap_or(value);
            let Some((from, to)) = spec.split_once(':') else {
                return false;
            };
            from.strip_prefix("refs/heads/").is_some_and(|name| {
                (name == "*" || name_ok(name)) && to == format!("refs/remotes/{remote}/{name}")
            })
        }
        ("remote", true, "tagopt" | "skipdefaultupdate" | "skipfetchall") => true,
        ("branch", true, "remote" | "merge" | "rebase" | "pushremote" | "description") => true,
        ("user", false, "name" | "email" | "signingkey") => true,
        ("pull", false, "rebase" | "ff")
        | ("push", false, "default" | "autosetupremote" | "followtags")
        | ("fetch", false, "prune" | "prunetags") => true,
        ("init", false, "defaultbranch")
        | ("commit" | "tag", false, "gpgsign")
        | ("gpg", false, "format") => true,
        ("index", false, "version") => true,
        _ => false,
    }
}
fn config(git: &Git, root: &Path) -> Result<Config, Error> {
    let file = git_dir(root)?.join("config");
    let file = file.to_str().ok_or(BROKEN)?;
    let out = git.ok(
        root,
        &["config", "--file", file, "--no-includes", "--list", "-z"],
    )?;
    if std::str::from_utf8(&out.stdout).is_err() {
        return Err(BROKEN);
    }
    Ok(Config(
        out.stdout
            .split(|b| *b == 0)
            .filter(|r| !r.is_empty())
            .map(|r| {
                let r = String::from_utf8_lossy(r);
                match r.split_once('\n') {
                    Some((k, v)) => (k.to_owned(), Some(v.to_owned())),
                    None => (r.into_owned(), None),
                }
            })
            .collect(),
    ))
}

pub fn status(git: &Git, root: &Path) -> Result<Status, Error> {
    let dir = git_dir(root)?;
    let config = config(git, root)?;
    let mut st = Status {
        refused: config.refused(),
        ..Default::default()
    };
    if st.refused {
        return Ok(st);
    }
    st.busy = busy(&dir);
    let out = git.ok(
        root,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
            "--no-renames",
        ],
    )?;
    if std::str::from_utf8(&out.stdout).is_err() {
        return Err(BROKEN);
    }
    let mut upstream = None;
    let mut records = out
        .stdout
        .split(|b| *b == 0)
        .map(|r| String::from_utf8_lossy(r).into_owned());
    while let Some(r) = records.next() {
        if let Some(head) = r.strip_prefix("# branch.oid ") {
            st.head = (head != "(initial)").then(|| head.to_owned());
        } else if let Some(name) = r.strip_prefix("# branch.head ") {
            st.branch = (name != "(detached)" && name_ok(name)).then(|| name.to_owned());
        } else if let Some(name) = r.strip_prefix("# branch.upstream ") {
            upstream = Some(name.to_owned());
        } else if let Some(ab) = r.strip_prefix("# branch.ab ") {
            let mut n = ab
                .split(' ')
                .map(|v| v.trim_start_matches(['+', '-']).parse().unwrap_or(0));
            st.ahead = n.next().unwrap_or(0);
            st.behind = n.next().unwrap_or(0);
        } else if let Some(rest) = r.strip_prefix("1 ").or(r.strip_prefix("2 ")) {
            let xy = rest.as_bytes();
            let renamed = r.starts_with('2');
            let path = rest
                .splitn(if renamed { 9 } else { 8 }, ' ')
                .last()
                .unwrap_or_default()
                .to_owned();
            if renamed {
                records.next();
            }
            st.pending.push(Pending {
                path,
                staged: xy.first() != Some(&b'.'),
                unstaged: xy.get(1) != Some(&b'.'),
                untracked: false,
                removed: matches!(xy.first(), Some(b'D' | b'T' | b'R')),
            });
        } else if r.starts_with("u ") {
            st.conflicts += 1;
        } else if let Some(path) = r.strip_prefix("? ") {
            st.pending.push(Pending {
                path: path.to_owned(),
                untracked: true,
                ..Default::default()
            });
        }
    }
    if let (Some(branch), Some(name)) = (&st.branch, upstream) {
        let remote = config
            .get(&format!("branch.{branch}.remote"))
            .unwrap_or_default()
            .to_owned();
        let merge = config
            .get(&format!("branch.{branch}.merge"))
            .unwrap_or_default()
            .to_owned();
        let url = config
            .get(&format!("remote.{remote}.url"))
            .filter(|_| name_ok(&remote) && remote != ".");
        if let Some(url) = url
            && merge.strip_prefix("refs/heads/").is_some_and(name_ok)
        {
            let oid = git.run(
                root,
                &["rev-parse", "-q", "--verify", "@{upstream}^{commit}"],
                None,
                None,
                LOCAL,
            )?;
            if name != format!("{remote}/{}", &merge["refs/heads/".len()..]) {
                return Err(REFUSED);
            }
            let destination = Destination(url.to_owned());
            st.upstream = Some(Upstream {
                shown: shown(url),
                destination,
                oid: oid.ok.then(|| oid.text()),
                remote,
                merge,
                name,
            });
        }
    }
    Ok(st)
}

fn subjects(git: &Git, root: &Path, range: &str, count: usize) -> Result<Vec<String>, Error> {
    if count > REVIEW_COMMITS {
        return Err(LIMIT);
    }
    let out = git.ok(
        root,
        &[
            "log",
            "--no-show-signature",
            "--format=%h  %s",
            "-n",
            &(REVIEW_COMMITS + 1).to_string(),
            range,
            "--",
        ],
    )?;
    let lines = std::str::from_utf8(&out.stdout)
        .map_err(|_| LIMIT)?
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if lines.len() != count
        || lines
            .iter()
            .any(|l| !plain(l) || l.len() > 1024 || super::sensitive(l))
    {
        return Err(LIMIT);
    }
    Ok(lines)
}
fn short(oid: &str) -> &str {
    &oid[..oid.len().min(7)]
}

pub fn fetch(git: &Git, root: &Path, expected: &Upstream) -> Result<(), Error> {
    let st = status(git, root)?;
    st.ready()?;
    let up = st
        .upstream
        .ok_or("Set an upstream branch with Git first.")?;
    if &up != expected {
        return Err(CHANGED);
    }
    let spec = format!("{}:refs/remotes/{}", up.merge, up.name);
    let out = git.run(
        root,
        &[
            "fetch",
            "--no-tags",
            "--no-prune",
            "--recurse-submodules=no",
            "--no-write-fetch-head",
            "--refmap=",
            "--quiet",
            "--",
            &up.destination.0,
            &spec,
        ],
        None,
        None,
        NETWORK,
    )?;
    if out.ok {
        Ok(())
    } else {
        Err(explain(&out.stderr))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    head: String,
    branch: String,
    remote: Upstream,
    upstream: String,
    pub target: String,
    pub commits: Vec<String>,
    pub files: Vec<String>,
    pub count: usize,
}
pub fn incoming(git: &Git, root: &Path) -> Result<Incoming, Error> {
    let st = status(git, root)?;
    let (branch, head) = st.ready()?;
    let up = st
        .upstream
        .as_ref()
        .ok_or("Set an upstream branch with Git first.")?;
    let oid = up
        .oid
        .clone()
        .ok_or("The upstream branch is missing. Check for updates first.")?;
    if st.ahead > 0 {
        return Err(
            "This branch has its own commits, so it can’t fast-forward. Merge or rebase in Git first.",
        );
    }
    if st.behind == 0 {
        return Err("Already up to date.");
    }
    if !st.pending.is_empty() {
        return Err(OVERLAP);
    }
    let out = git.ok(
        root,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            head,
            &oid,
            "--",
        ],
    )?;
    let files = std::str::from_utf8(&out.stdout)
        .map_err(|_| LIMIT)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if files.len() > REVIEW_FILES || files.iter().any(|f| !plain(f) || f.len() > 1024) {
        return Err(LIMIT);
    }
    let commits = subjects(git, root, &format!("{head}..{oid}"), st.behind)?;
    Ok(Incoming {
        branch: branch.to_owned(),
        remote: up.clone(),
        commits,
        head: head.to_owned(),
        target: format!("{} · {}", up.name, up.shown),
        upstream: oid,
        files,
        count: st.behind,
    })
}
pub fn update(git: &Git, root: &Path, plan: &Incoming) -> Result<(), Error> {
    if incoming(git, root)? != *plan {
        return Err(CHANGED);
    }
    let out = git.run(
        root,
        &[
            "merge",
            "--ff-only",
            "--no-edit",
            "--no-overwrite-ignore",
            "--quiet",
            &plan.upstream,
        ],
        None,
        None,
        LOCAL,
    )?;
    if !out.ok {
        return Err(explain(&out.stderr));
    }
    if git
        .ok(root, &["rev-parse", "--verify", "HEAD^{commit}"])?
        .text()
        != plan.upstream
    {
        return Err(FAILED);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    head: String,
    branch: String,
    upstream: String,
    remote: Upstream,
    pub target: String,
    pub commits: Vec<String>,
    pub count: usize,
}
pub fn outgoing(git: &Git, root: &Path) -> Result<Outgoing, Error> {
    let st = status(git, root)?;
    let (branch, head) = st.ready()?;
    let up = st
        .upstream
        .as_ref()
        .ok_or("Set an upstream branch with Git first.")?;
    let oid = up
        .oid
        .clone()
        .ok_or("The upstream branch is missing. Check for updates first.")?;
    if st.behind > 0 {
        return Err(BEHIND);
    }
    if st.ahead == 0 {
        return Err("Nothing to push.");
    }
    let commits = subjects(git, root, &format!("{oid}..{head}"), st.ahead)?;
    Ok(Outgoing {
        branch: branch.to_owned(),
        commits,
        head: head.to_owned(),
        upstream: oid,
        remote: up.clone(),
        target: format!("{} · {}", up.name, up.shown),
        count: st.ahead,
    })
}
pub fn push(git: &Git, root: &Path, plan: &Outgoing) -> Result<(), Error> {
    if outgoing(git, root)? != *plan {
        return Err(CHANGED);
    }
    let url = &plan.remote.destination.0;
    let branch = &plan.remote.merge;
    let check = git.run(
        root,
        &["ls-remote", "--heads", "--", url, branch],
        None,
        None,
        NETWORK,
    )?;
    if !check.ok {
        return Err(explain(&check.stderr));
    }
    if check.text() != format!("{}\t{branch}", plan.upstream) {
        return Err(BEHIND);
    }
    let spec = format!("{}:{branch}", plan.head);
    let out = git.run(
        root,
        &[
            "push",
            "--no-verify",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "--porcelain",
            "--",
            url,
            &spec,
        ],
        None,
        None,
        NETWORK,
    )?;
    if !out.ok {
        return Err(explain(&out.stderr));
    }
    let tracked = format!("refs/remotes/{}", plan.remote.name);
    let moved = git
        .ok(
            root,
            &[
                "update-ref",
                "--no-deref",
                &tracked,
                &plan.head,
                &plan.upstream,
            ],
        )
        .is_ok();
    let already = || {
        git.ok(root, &["rev-parse", "-q", "--verify", &tracked])
            .is_ok_and(|at| at.text() == plan.head)
    };
    if moved || already() {
        Ok(())
    } else {
        Err("Pushed. Check for updates to refresh the local copy of the remote branch.")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    head: String,
    branch: String,
    pub rel: String,
    mode: String,
    pub before: String,
    pub after: String,
    pub new: bool,
}
pub fn plan_commit(git: &Git, root: &Path, rel: &str, after: &str) -> Result<Commit, Error> {
    if rel.is_empty()
        || Path::new(rel)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        || rel.starts_with(".git/")
    {
        return Err(CHANGED);
    }
    let st = status(git, root)?;
    let (branch, head) = st.ready()?;
    let pending = st.note(rel).ok_or(NOTHING)?;
    if pending.removed || pending.staged && pending.unstaged {
        return Err(MIXED);
    }
    if !plain(rel)
        || super::sensitive_note(after)
        || after.len() > 64 * 1024
        || after.contains('\0')
    {
        return Err(CHANGED);
    }
    let path = root.join(rel);
    if path.canonicalize().ok().as_ref() != Some(&path) || !path.is_file() {
        return Err(CHANGED);
    }
    let mut actual = Vec::new();
    std::fs::File::open(&path)
        .and_then(|f| f.take(64 * 1024 + 1).read_to_end(&mut actual))
        .map_err(|_| CHANGED)?;
    if actual != after.as_bytes() {
        return Err(CHANGED);
    }
    let tree = git.ok(root, &["ls-tree", "-z", head, "--", rel])?;
    let entry = String::from_utf8_lossy(tree.stdout.split(|b| *b == 0).next().unwrap_or_default())
        .into_owned();
    let (mode, before, new) = match entry.split_once('\t') {
        Some((meta, _)) => {
            let mut parts = meta.split(' ');
            let (mode, kind, oid) = (
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
            );
            if kind != "blob" || !matches!(mode, "100644" | "100755") {
                return Err(concat!(
                    env!("PRODUCT_TITLE"),
                    " only commits plain note files."
                ));
            }
            let blob = git.ok(root, &["cat-file", "blob", oid])?;
            if blob.stdout.len() > MAX_BLOB {
                return Err("This note is too large to review here.");
            }
            let before = String::from_utf8(blob.stdout).map_err(|_| LIMIT)?;
            if before.len() > 64 * 1024 || before.contains('\0') || super::sensitive_note(&before) {
                return Err(LIMIT);
            }
            (mode.to_owned(), before, false)
        }
        None => ("100644".to_owned(), String::new(), true),
    };
    if before == after {
        return Err(NOTHING);
    }
    Ok(Commit {
        head: head.to_owned(),
        branch: branch.to_owned(),
        rel: rel.to_owned(),
        mode,
        before,
        after: after.to_owned(),
        new,
    })
}
pub fn valid_message(message: &str) -> bool {
    let m = message.trim();
    !m.is_empty()
        && m.chars().count() <= 200
        && !m.chars().any(char::is_control)
        && !super::sensitive(m)
}
pub fn commit(git: &Git, root: &Path, plan: &Commit, message: &str) -> Result<(), Error> {
    let message = message.trim();
    if !valid_message(message) {
        return Err(MESSAGE);
    }
    if plan_commit(git, root, &plan.rel, &plan.after)? != *plan {
        return Err(CHANGED);
    }
    let blob = git.run(
        root,
        &["hash-object", "-w", "--no-filters", "--stdin"],
        Some(plan.after.as_bytes()),
        None,
        LOCAL,
    )?;
    if !blob.ok {
        return Err(explain(&blob.stderr));
    }
    let blob = blob.text();
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|_| FAILED)?;
    let scratch = Scratch(git_dir(root)?.join(format!(
        concat!(env!("PRODUCT_NAME"), "-index-{:016x}"),
        u64::from_be_bytes(bytes)
    )));
    let temp = |args: &[&str]| -> Result<Out, Error> {
        let out = git.run(root, args, None, Some(&scratch.0), LOCAL)?;
        if out.ok {
            Ok(out)
        } else {
            Err(explain(&out.stderr))
        }
    };
    temp(&["read-tree", &plan.head])?;
    temp(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &plan.mode,
        &blob,
        &plan.rel,
    ])?;
    let tree = temp(&["write-tree"])?.text();
    drop(scratch);
    let made = git.run(
        root,
        &[
            "commit-tree",
            "--no-gpg-sign",
            &tree,
            "-p",
            &plan.head,
            "-m",
            message,
        ],
        None,
        None,
        LOCAL,
    )?;
    if !made.ok {
        return Err(explain(&made.stderr));
    }
    let made = made.text();
    if plan_commit(git, root, &plan.rel, &plan.after)? != *plan {
        return Err(CHANGED);
    }
    let branch = format!("refs/heads/{}", plan.branch);
    let current = git.ok(root, &["symbolic-ref", "-q", "HEAD"])?.text();
    if current != branch {
        return Err(CHANGED);
    }
    let reflog = format!("commit: {message}");
    git.run(
        root,
        &["update-ref", "-m", &reflog, &branch, &made, &plan.head],
        None,
        None,
        LOCAL,
    )
    .and_then(|o| if o.ok { Ok(()) } else { Err(CHANGED) })?;
    let index = git.run(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &plan.mode,
            &blob,
            &plan.rel,
        ],
        None,
        None,
        LOCAL,
    )?;
    if !index.ok {
        return Err(INDEX);
    }
    Ok(())
}
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.0);
        _ = std::fs::remove_file(self.0.with_extension("lock"));
    }
}

pub fn describe(plan: &Commit) -> String {
    format!(
        "{} on {} · from {}",
        if plan.new { "New note" } else { "Changes" },
        plan.branch,
        short(&plan.head)
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::fs;

    pub struct Repo {
        pub dir: PathBuf,
        pub git: Git,
    }
    impl Repo {
        pub fn new() -> Option<Repo> {
            let base = std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".cache"))
                .unwrap_or_else(std::env::temp_dir);
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).unwrap();
            let dir = base
                .join(concat!(env!("PRODUCT_NAME"), "-linked-tests"))
                .join(format!("git-{:016x}", u64::from_be_bytes(bytes)));
            fs::create_dir_all(dir.join("home")).unwrap();
            let dir = dir.canonicalize().unwrap();
            fs::write(dir.join("home/.gitconfig"),"[user]\n\tname = Test Person\n\temail = test@example.invalid\n[init]\n\tdefaultBranch = main\n[advice]\n\tdetachedHead = false\n").unwrap();
            let git = Git::isolated(&dir.join("home"))?;
            Some(Repo { dir, git })
        }
        pub fn sh(&self, cwd: &Path, args: &[&str]) {
            let out = crate::child::command(&self.git.program)
                .env_clear()
                .env("HOME", self.dir.join("home"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("PATH", "/usr/bin:/bin")
                .current_dir(cwd)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        pub fn out(&self, cwd: &Path, args: &[&str]) -> String {
            let out = crate::child::command(&self.git.program)
                .env_clear()
                .env("HOME", self.dir.join("home"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("PATH", "/usr/bin:/bin")
                .current_dir(cwd)
                .args(args)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        }
        pub fn notes(&self, name: &str) -> PathBuf {
            let remote = self.dir.join("remote.git");
            if !remote.exists() {
                self.sh(&self.dir, &["init", "-q", "--bare", "remote.git"]);
                let seed = self.dir.join("seed");
                self.sh(
                    &self.dir,
                    &["clone", "-q", remote.to_str().unwrap(), "seed"],
                );
                fs::write(seed.join("week.md"), "Monday\n").unwrap();
                fs::write(seed.join("other.md"), "Other\n").unwrap();
                self.sh(&seed, &["add", "."]);
                self.sh(&seed, &["commit", "-qm", "Start"]);
                self.sh(&seed, &["push", "-q", "origin", "main"]);
            }
            self.sh(&self.dir, &["clone", "-q", remote.to_str().unwrap(), name]);
            self.dir.join(name)
        }
    }
    impl Drop for Repo {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn remotes_need_plain_transports_and_never_show_credentials() {
        for good in [
            "https://example.invalid/me/notes.git",
            "git@example.invalid:me/notes.git",
            "ssh://git@example.invalid/notes",
            "/srv/notes.git",
            "file:///srv/notes.git",
        ] {
            assert!(remote_ok(good), "{good}");
        }
        for bad in [
            "ext::sh -c touch% /tmp/x",
            "fd::17",
            "-oProxyCommand=x:y",
            "http://example.invalid/n",
            "git://example.invalid/n",
            "notes",
            "../up.git",
            "persistent::https://x",
        ] {
            assert!(!remote_ok(bad), "{bad}");
        }
        assert_eq!(
            shown("https://me:made-up-token@example.invalid/me/notes.git"),
            "example.invalid/me/notes.git"
        );
        assert_eq!(
            shown("git@example.invalid:me/notes.git"),
            "example.invalid:me/notes.git"
        );
    }

    #[test]
    fn unsafe_repository_settings_are_refused_before_git_reads_files() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        let st = status(&repo.git, &notes).unwrap();
        assert!(st.blocker().is_none() && !st.refused, "{st:?}");
        let up = st.upstream.unwrap();
        assert_eq!(
            (up.remote.as_str(), up.name.as_str()),
            ("origin", "origin/main")
        );
        for (key, value) in [
            ("core.sshCommand", "touch pwned"),
            ("core.fsmonitor", "touch pwned"),
            ("filter.x.clean", "touch pwned"),
            ("include.path", "/elsewhere"),
            ("remote.evil.url", "ext::sh -c touch% pwned"),
            ("credential.helper", "!touch pwned"),
            ("http.extraHeader", "Authorization: made-up"),
        ] {
            repo.sh(&notes, &["config", key, value]);
            let st = status(&repo.git, &notes).unwrap();
            assert_eq!(st.blocker(), Some(REFUSED), "{key}");
            assert!(st.head.is_none() && st.pending.is_empty());
            assert_eq!(fetch(&repo.git, &notes, &up), Err(REFUSED));
            repo.sh(&notes, &["config", "--unset-all", key]);
        }
        assert!(!notes.join("pwned").exists());
        fs::remove_file(notes.join(".git/config")).unwrap();
        assert_eq!(status(&repo.git, &notes), Err(BROKEN));
    }

    #[test]
    fn commits_only_the_reviewed_note_without_hooks_and_keep_staged_work() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        let ran = repo.dir.join("ran");
        fs::write(notes.join("other.md"), "Other staged\n").unwrap();
        repo.sh(&notes, &["add", "other.md"]);
        for hook in [
            "pre-commit",
            "post-commit",
            "reference-transaction",
            "post-index-change",
        ] {
            let file = notes.join(".git/hooks").join(hook);
            fs::write(&file, format!("#!/bin/sh\ntouch \"{}\"\n", ran.display())).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        fs::write(notes.join("week.md"), "Monday\nTuesday\n").unwrap();
        let plan = plan_commit(&repo.git, &notes, "week.md", "Monday\nTuesday\n").unwrap();
        assert!(!plan.new && plan.before == "Monday\n");
        assert_eq!(
            commit(&repo.git, &notes, &plan, "line\nbreak"),
            Err(MESSAGE)
        );
        assert_eq!(
            commit(&repo.git, &notes, &plan, "password: made-up"),
            Err(MESSAGE)
        );
        commit(&repo.git, &notes, &plan, "Add Tuesday").unwrap();
        assert!(!ran.exists(), "no hook ran");
        assert_eq!(
            repo.out(&notes, &["show", "HEAD:week.md"]),
            "Monday\nTuesday"
        );
        assert_eq!(repo.out(&notes, &["show", "HEAD:other.md"]), "Other");
        assert_eq!(
            repo.out(&notes, &["log", "-1", "--format=%s"]),
            "Add Tuesday"
        );
        assert_eq!(
            repo.out(&notes, &["--no-optional-locks", "status", "--porcelain"]),
            "M  other.md"
        );
        let st = status(&repo.git, &notes).unwrap();
        assert_eq!(st.ahead, 1);
        assert_eq!(
            plan_commit(&repo.git, &notes, "week.md", "Monday\nTuesday\n"),
            Err(NOTHING)
        );
        assert_eq!(commit(&repo.git, &notes, &plan, "Again"), Err(NOTHING));
        assert!(!ran.exists(), "no hook ran");
    }

    #[test]
    fn commit_stops_when_head_moves_or_the_note_has_mixed_staging() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        fs::write(notes.join("week.md"), "Monday\nWednesday\n").unwrap();
        let plan = plan_commit(&repo.git, &notes, "week.md", "Monday\nWednesday\n").unwrap();
        fs::write(notes.join("other.md"), "Elsewhere\n").unwrap();
        repo.sh(
            &notes,
            &[
                "commit",
                "-qm",
                "Elsewhere",
                "--no-verify",
                "--",
                "other.md",
            ],
        );
        assert_eq!(commit(&repo.git, &notes, &plan, "Late"), Err(CHANGED));
        fs::write(notes.join("week.md"), "Staged\n").unwrap();
        repo.sh(&notes, &["add", "week.md"]);
        fs::write(notes.join("week.md"), "Staged then edited\n").unwrap();
        assert_eq!(
            plan_commit(&repo.git, &notes, "week.md", "Staged then edited\n"),
            Err(MIXED)
        );
        fs::write(notes.join("new.md"), "Fresh\n").unwrap();
        let fresh = plan_commit(&repo.git, &notes, "new.md", "Fresh\n").unwrap();
        assert!(fresh.new);
        repo.sh(&notes, &["commit", "-qm", "Move on", "--no-verify"]);
        assert_eq!(commit(&repo.git, &notes, &fresh, "New"), Err(CHANGED));
    }

    #[test]
    fn detached_conflicted_and_in_progress_repositories_block_every_change() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        fs::write(
            notes.join(".git/MERGE_HEAD"),
            "0000000000000000000000000000000000000000\n",
        )
        .unwrap();
        assert!(
            status(&repo.git, &notes)
                .unwrap()
                .blocker()
                .is_some_and(|e| e.contains("merge"))
        );
        assert!(plan_commit(&repo.git, &notes, "week.md", "x").is_err());
        fs::remove_file(notes.join(".git/MERGE_HEAD")).unwrap();
        fs::create_dir(notes.join(".git/rebase-merge")).unwrap();
        assert!(
            status(&repo.git, &notes)
                .unwrap()
                .blocker()
                .is_some_and(|e| e.contains("rebase"))
        );
        fs::remove_dir(notes.join(".git/rebase-merge")).unwrap();
        repo.sh(&notes, &["checkout", "-q", "--detach"]);
        let st = status(&repo.git, &notes).unwrap();
        assert!(st.branch.is_none() && st.blocker().is_some_and(|e| e.contains("detached")));
        assert!(outgoing(&repo.git, &notes).is_err() && incoming(&repo.git, &notes).is_err());
    }

    #[test]
    fn updates_and_pushes_are_fast_forward_only_and_recheck_the_review() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let mine = repo.notes("mine");
        let theirs = repo.notes("theirs");
        fs::write(theirs.join("other.md"), "From elsewhere\n").unwrap();
        repo.sh(&theirs, &["commit", "-qam", "Elsewhere", "--no-verify"]);
        repo.sh(&theirs, &["push", "-q", "--no-verify", "origin", "main"]);
        assert_eq!(incoming(&repo.git, &mine), Err("Already up to date."));
        fetch(
            &repo.git,
            &mine,
            &status(&repo.git, &mine).unwrap().upstream.unwrap(),
        )
        .unwrap();
        fs::write(mine.join("other.md"), "Local edit\n").unwrap();
        assert_eq!(incoming(&repo.git, &mine), Err(OVERLAP));
        fs::write(mine.join("other.md"), "Other\n").unwrap();
        fs::write(mine.join("week.md"), "Unrelated local work\n").unwrap();
        assert_eq!(incoming(&repo.git, &mine), Err(OVERLAP));
        fs::write(mine.join("week.md"), "Monday\n").unwrap();
        let plan = incoming(&repo.git, &mine).unwrap();
        assert_eq!(
            (plan.count, plan.files.as_slice()),
            (1, &["other.md".to_owned()][..])
        );
        fs::write(mine.join("extra.md"), "Do not overwrite").unwrap();
        assert_eq!(update(&repo.git, &mine, &plan), Err(OVERLAP));
        fs::remove_file(mine.join("extra.md")).unwrap();
        update(&repo.git, &mine, &plan).unwrap();
        assert_eq!(
            fs::read_to_string(mine.join("week.md")).unwrap(),
            "Monday\n"
        );
        fs::write(mine.join("week.md"), "Unrelated local work\n").unwrap();
        assert_eq!(
            fs::read_to_string(mine.join("other.md")).unwrap(),
            "From elsewhere\n"
        );
        assert_eq!(
            fs::read_to_string(mine.join("week.md")).unwrap(),
            "Unrelated local work\n"
        );
        let edit = plan_commit(&repo.git, &mine, "week.md", "Unrelated local work\n").unwrap();
        commit(&repo.git, &mine, &edit, "Mine").unwrap();
        let out = outgoing(&repo.git, &mine).unwrap();
        assert_eq!(out.count, 1);
        assert!(out.commits[0].ends_with("Mine"));
        fs::write(theirs.join("other.md"), "Racing\n").unwrap();
        repo.sh(&theirs, &["commit", "-qam", "Race", "--no-verify"]);
        repo.sh(&theirs, &["push", "-q", "--no-verify", "origin", "main"]);
        assert_eq!(push(&repo.git, &mine, &out), Err(BEHIND));
        fetch(
            &repo.git,
            &mine,
            &status(&repo.git, &mine).unwrap().upstream.unwrap(),
        )
        .unwrap();
        assert_eq!(outgoing(&repo.git, &mine), Err(BEHIND));
        assert!(
            incoming(&repo.git, &mine).is_err(),
            "diverged branches never merge"
        );
        repo.sh(&mine, &["reset", "-q", "--hard", "origin/main"]);
        fs::write(mine.join("week.md"), "Mine again\n").unwrap();
        let edit = plan_commit(&repo.git, &mine, "week.md", "Mine again\n").unwrap();
        commit(&repo.git, &mine, &edit, "Mine again").unwrap();
        let out = outgoing(&repo.git, &mine).unwrap();
        push(&repo.git, &mine, &out).unwrap();
        assert_eq!(
            repo.out(
                &repo.dir.join("remote.git"),
                &["log", "-1", "--format=%s", "main"]
            ),
            "Mine again"
        );
        assert_eq!(push(&repo.git, &mine, &out), Err("Nothing to push."));
    }

    #[test]
    fn git_transport_never_redirects_or_uses_more_than_the_reviewed_upstream() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        let remote = repo.dir.join("elsewhere.git");
        repo.sh(&repo.dir, &["init", "--bare", "--quiet", "elsewhere.git"]);
        fs::write(notes.join("week.md"), "For this week\n").unwrap();
        let change = plan_commit(&repo.git, &notes, "week.md", "For this week\n").unwrap();
        commit(&repo.git, &notes, &change, "Update notes").unwrap();
        let plan = outgoing(&repo.git, &notes).unwrap();
        for key in ["remote.origin.pushurl", "remote.origin.url"] {
            repo.sh(&notes, &["config", "--add", key, remote.to_str().unwrap()]);
            assert_eq!(push(&repo.git, &notes, &plan), Err(REFUSED));
            assert_eq!(fetch(&repo.git, &notes, &plan.remote), Err(REFUSED));
            repo.sh(
                &notes,
                &["config", "--unset-all", key, remote.to_str().unwrap()],
            );
        }
        repo.sh(
            &notes,
            &[
                "config",
                "remote.origin.fetch",
                "+refs/heads/*:refs/heads/*",
            ],
        );
        assert_eq!(status(&repo.git, &notes).unwrap().blocker(), Some(REFUSED));
        repo.sh(
            &notes,
            &[
                "config",
                "remote.origin.fetch",
                "+refs/heads/*:refs/remotes/origin/*",
            ],
        );
        repo.sh(
            &notes,
            &["remote", "set-url", "origin", remote.to_str().unwrap()],
        );
        assert_eq!(push(&repo.git, &notes, &plan), Err(CHANGED));
        assert_eq!(fetch(&repo.git, &notes, &plan.remote), Err(CHANGED));
        assert!(repo.out(&remote, &["show-ref"]).is_empty());
        for url in [
            "https://z@example.invalid/notes",
            "https://example.invalid/notes?secret=x",
            "ssh://a:b@example.invalid/notes",
            "https://example.invalid/notes#x",
        ] {
            assert!(!remote_ok(url));
        }
    }

    #[test]
    fn ignored_notes_and_staged_deletions_are_not_commit_candidates() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        fs::create_dir(notes.join("topics")).unwrap();
        fs::write(notes.join(".gitignore"), "topics/secret.md\n").unwrap();
        fs::write(notes.join("topics/secret.md"), "Do not commit").unwrap();
        fs::write(notes.join("topics/sample.md"), "Draft").unwrap();
        assert_eq!(
            plan_commit(&repo.git, &notes, "topics/secret.md", "Do not commit"),
            Err(NOTHING)
        );
        assert!(
            plan_commit(&repo.git, &notes, "topics/sample.md", "Draft")
                .unwrap()
                .new
        );
        repo.sh(&notes, &["rm", "--cached", "week.md"]);
        fs::write(notes.join("week.md"), "New").unwrap();
        assert_eq!(plan_commit(&repo.git, &notes, "week.md", "New"), Err(MIXED));
        assert!(
            repo.out(&notes, &["diff", "--cached", "--name-only"])
                .contains("week.md")
        );
    }

    #[test]
    fn git_status_and_contacts_ignore_global_filters_and_rewrites() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        let elsewhere = repo.dir.join("missing");
        let remote = repo.dir.join("remote.git");
        let cfg = repo.dir.join("home/.gitconfig");
        fs::write(&cfg,format!("[filter \"example\"]\n clean = touch ran\n required = true\n[url \"{}\"]\n insteadOf = {}\n",elsewhere.display(),remote.display())).unwrap();
        fs::write(notes.join(".gitattributes"), "*.md filter=example\n").unwrap();
        fs::write(notes.join("week.md"), "Draft").unwrap();
        let st = status(&repo.git, &notes).unwrap();
        assert!(!notes.join("ran").exists());
        fetch(&repo.git, &notes, &st.upstream.unwrap()).unwrap();
        assert!(!notes.join("ran").exists());
    }

    #[test]
    fn unreachable_remotes_report_offline_without_changing_anything() {
        let Some(repo) = Repo::new() else {
            return;
        };
        let notes = repo.notes("notes");
        let gone = repo.dir.join("missing.git");
        repo.sh(
            &notes,
            &["remote", "set-url", "origin", gone.to_str().unwrap()],
        );
        let before = repo.out(&notes, &["rev-parse", "HEAD"]);
        assert_eq!(
            fetch(
                &repo.git,
                &notes,
                &status(&repo.git, &notes).unwrap().upstream.unwrap()
            ),
            Err(OFFLINE)
        );
        assert_eq!(repo.out(&notes, &["rev-parse", "HEAD"]), before);
    }
}
