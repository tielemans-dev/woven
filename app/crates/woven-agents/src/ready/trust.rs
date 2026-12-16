use super::Cli;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::SystemTime;

#[derive(Clone, PartialEq, Eq)]
pub struct Candidate {
    cli: Cli,
    file: PathBuf,
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    created: u64,
}

impl Candidate {
    pub fn inspect(cli: Cli, command: &Path) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        if !command.is_absolute() {
            return None;
        }
        let file = command.canonicalize().ok()?;
        if file.to_str()?.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }) {
            return None;
        }
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        #[cfg(unix)]
        if meta.mode() & 0o111 == 0 {
            return None;
        }
        Some(Self {
            cli,
            file,
            size: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            created: meta.creation_time(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    pub fn approve(&self, cli: Cli, command: &Path) -> Option<Trust> {
        (Self::inspect(cli, command)?.eq(self)).then(|| Trust {
            candidate: self.clone(),
            active: Arc::new(AtomicBool::new(true)),
        })
    }
}

#[derive(Clone)]
pub struct Trust {
    candidate: Candidate,
    active: Arc<AtomicBool>,
}

impl Trust {
    pub fn allows(&self, cli: Cli, program: &Path) -> bool {
        Candidate::inspect(cli, program).as_ref() == Some(&self.candidate) && self.active()
    }

    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub fn revoke(&self) {
        self.active.store(false, Ordering::Release);
    }

    pub fn path(&self) -> &Path {
        self.candidate.path()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn trust_names_one_program_and_stops_at_replacement_or_revocation() {
        let dir = std::env::temp_dir().join(format!("woven-check-program-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let executable = |name| {
            let path = dir.join(name);
            fs::write(&path, "fixture").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        let cli = Cli::Agy;
        let path = executable("tool");
        let alias = dir.join("alias");
        symlink(&path, &alias).unwrap();
        let review = Candidate::inspect(cli, &alias).unwrap();
        let trust = review.approve(cli, &alias).unwrap();
        assert!(trust.allows(cli, &path));
        assert!(!trust.allows(Cli::Claude, &alias));
        assert!(review.approve(Cli::Claude, &path).is_none());
        let other = executable("another");
        fs::remove_file(&alias).unwrap();
        symlink(&other, &alias).unwrap();
        assert!(!trust.allows(cli, &alias));
        assert!(review.approve(cli, &alias).is_none());
        fs::rename(&other, &path).unwrap();
        assert!(!trust.allows(cli, &path));
        assert!(review.approve(cli, &path).is_none());
        let now = Candidate::inspect(cli, &path)
            .unwrap()
            .approve(cli, &path)
            .unwrap();
        let queued = now.clone();
        now.revoke();
        assert!(!queued.allows(cli, &path));
        assert!(Candidate::inspect(cli, &dir).is_none());
        assert!(Candidate::inspect(cli, Path::new("tool")).is_none());
        assert!(Candidate::inspect(cli, &executable("fake\nname")).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(all(test, unix))]
#[test]
fn discovery_never_invokes_an_unapproved_or_unavailable_command() {
    use super::{Ready, Runs, probe};
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = std::env::temp_dir().join(format!("woven-check-probe-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let script = dir.join("fixture");
    fs::write(&script, "#!/bin/sh\nprintf '%s' \"$1\" > \"$0.tmp\"\n").unwrap();
    let mark = dir.join("fixture.tmp");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let ask = |cli, runs, trust| probe(cli, script.clone(), None, runs, trust);
    assert_eq!(ask(Cli::Agy, Runs::Unboxed, None).ready, Ready::Unknown);
    assert_eq!(ask(Cli::Claude, Runs::Not, None).ready, Ready::Unknown);
    assert!(!mark.exists());
    let trust = Candidate::inspect(Cli::Agy, &script)
        .unwrap()
        .approve(Cli::Agy, &script)
        .unwrap();
    assert_eq!(
        ask(Cli::Claude, Runs::Unboxed, Some(&trust)).ready,
        Ready::Unknown
    );
    assert!(!mark.exists());
    assert_eq!(
        ask(Cli::Agy, Runs::Unboxed, Some(&trust)).ready,
        Ready::SignedIn
    );
    assert_eq!(fs::read_to_string(&mark).unwrap(), "models");
    fs::remove_file(&mark).unwrap();
    trust.revoke();
    assert_eq!(
        ask(Cli::Agy, Runs::Unboxed, Some(&trust)).ready,
        Ready::Unknown
    );
    assert!(!mark.exists());
    fs::remove_dir_all(&dir).unwrap();
}
