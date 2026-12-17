use super::{BLOCKED, Error, MOVED, Path, Source, ask, files, fs, new_id};
use std::io::Read;

const ID: Error =
    "Enter the Letta Code agent ID, using only letters, numbers, dashes and underscores.";
const HOME: Error =
    "Couldn’t open this agent’s local Letta memory. Check the agent ID and try again.";
const MAX: usize = 64 * 1024;

pub(super) fn valid(agent: &str) -> bool {
    (1..=128).contains(&agent.len())
        && agent
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub(super) fn inside(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case(".letta"))
}

pub(super) fn permitted(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rel| {
        rel.components().all(|c| {
            matches!(c, std::path::Component::Normal(_))
                && ask::file_name(Path::new(c.as_os_str())).is_ok()
        })
    })
}

pub(super) fn inspect(agent: &str) -> Result<Source, Error> {
    if !valid(agent) {
        return Err(ID);
    }
    let home = files::home();
    if !home.is_absolute() {
        return Err(HOME);
    }
    let home = home.canonicalize().map_err(|_| HOME)?;
    let root = home.join(".letta/agents").join(agent).join("memory");
    let meta = root.symlink_metadata().map_err(|_| HOME)?;
    if !meta.is_dir() || root.canonicalize().ok().as_deref() != Some(&root) {
        return Err(BLOCKED);
    }
    #[cfg(unix)]
    let folder = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    };
    Ok(Source {
        id: new_id()?,
        root,
        file: false,
        enabled: true,
        git: false,
        letta: Some(agent.to_owned()),
        #[cfg(unix)]
        folder,
    })
}

pub(super) fn text(root: &Path, path: &Path) -> Result<String, Error> {
    if !permitted(root, path)
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("md"))
        || path
            .file_name()
            .is_none_or(|s| s.eq_ignore_ascii_case("MEMORY.md"))
    {
        return Err(BLOCKED);
    }
    #[cfg(unix)]
    let file = {
        use files::resolve::{self, For, Kind, NeverIds};
        let found = resolve::resolve(path, For::Read, &NeverIds::default()).map_err(|_| MOVED)?;
        if found.through_link || found.real != path || !found.still_named() {
            return Err(BLOCKED);
        }
        let held = found.target.ok_or(MOVED)?;
        if held.other_names || held.kind != Kind::File {
            return Err(BLOCKED);
        }
        fs::File::from(held.fd)
    };
    #[cfg(not(unix))]
    let file = {
        if path.canonicalize().ok().as_deref() != Some(path) {
            return Err(BLOCKED);
        }
        fs::File::open(path).map_err(|_| MOVED)?
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX as u64)
    {
        return Err(BLOCKED);
    }
    let mut body = String::new();
    file.take(MAX as u64 + 1)
        .read_to_string(&mut body)
        .map_err(|_| BLOCKED)?;
    if body.len() > MAX || body.contains('\0') {
        return Err(BLOCKED);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::super::{Change, access, apply, read, scan};
    use super::*;
    use std::path::PathBuf;
    struct Agent(PathBuf);
    impl Drop for Agent {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn one_agent_is_read_only_even_when_memory_is_a_repository() {
        let id = new_id().unwrap();
        let base = files::home().join(".letta/agents").join(&id);
        assert!(base.starts_with(std::env::temp_dir()));
        let _owned = Agent(base.clone());
        let root = base.join("memory");
        for name in [".git", "planning", ".tools"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        for (file, text) in [
            ("MEMORY.md", "Index"),
            ("human.md", "A reader"),
            ("planning/books.md", "Travel"),
            ("other.txt", "info"),
            ("passwords.md", "Secrets"),
            (".tools/edit.md", "Hidden"),
            ("unsafe.md", "password: withheld"),
            ("huge.md", &"x".repeat(MAX + 1)),
        ] {
            fs::write(root.join(file), text).unwrap();
        }
        let never = files::Never::here(None);
        assert!(super::super::inspect(&root, &never).is_err());
        let mut s = inspect(&id).unwrap();
        assert!(s.label().contains(&id));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::write(base.join("outside.md"), "outside").unwrap();
            fs::hard_link(base.join("outside.md"), root.join("other.md")).unwrap();
            symlink(base.join("outside.md"), root.join("alias.md")).unwrap();
            symlink(&base, root.join("up")).unwrap();
        }
        let r = scan(&s, &never);
        assert_eq!(r.error, None);
        assert_eq!(r.count(), 2);
        assert!(!r.repo && r.git.is_none());
        assert_eq!(
            read(&s, &s.root.join("planning/books.md"), &never)
                .unwrap()
                .text,
            "Travel"
        );
        assert!(read(&s, &s.root.join(".tools/edit.md"), &never).is_err());
        let mut links = vec![s.clone()];
        assert!(apply(&mut links, Change::Git(s.clone(), true)).is_err());
        s.git = true;
        assert!(access(&s, std::slice::from_ref(&s), true).is_err());
        assert!(s.check(&never).is_err());
        assert!(!super::super::valid(std::slice::from_ref(&s)));
        s.git = false;
        s.letta = Some("other".to_owned());
        assert!(s.check(&never).is_err());
        for invalid in ["", "..", "/abs", "a/b", "a%2fb", "a\\b", "agent.2", "a\nb"] {
            assert_eq!(inspect(invalid), Err(ID));
        }
    }
}
