use super::{
    BLOCKED, Error, STALE, Source,
    git::{self, Git},
    read,
};
use crate::agents::files;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const EDITED: Error = "This note or its repository changed since you opened it. Your text is still here. Reopen the note to compare.";
const SIZE: Error = "Use plain text or Markdown up to 64 KB.";
const MAX_TEXT: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub rel: String,
    path: PathBuf,
    sha: [u8; 32],
    head: String,
    branch: String,
    #[cfg(unix)]
    id: (u64, u64),
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub fn open(
    source: &Source,
    path: &Path,
    never: &files::Never,
    git: &Git,
) -> Result<(Base, String), Error> {
    source.check(never)?;
    if source.file || !source.git {
        return Err(STALE);
    }
    let doc = read(source, path, never)?;
    let st = git::status(git, &source.root)?;
    if let Some(e) = st.blocker() {
        return Err(e);
    }
    let rel = path
        .strip_prefix(&source.root)
        .map_err(|_| BLOCKED)?
        .to_str()
        .ok_or(BLOCKED)?
        .to_owned();
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        let meta = path.symlink_metadata().map_err(|_| STALE)?;
        (meta.dev(), meta.ino())
    };
    Ok((
        Base {
            rel,
            path: path.to_path_buf(),
            sha: digest(doc.text.as_bytes()),
            head: st.head.unwrap_or_default(),
            branch: st.branch.unwrap_or_default(),
            #[cfg(unix)]
            id,
        },
        doc.text,
    ))
}

pub fn save(
    source: &Source,
    never: &files::Never,
    git: &Git,
    base: &Base,
    text: &str,
) -> Result<(), Error> {
    if text.len() > MAX_TEXT || text.contains('\0') || text.trim().is_empty() {
        return Err(SIZE);
    }
    if super::sensitive_note(text) {
        return Err(super::super::PRIVATE);
    }
    if open(source, &base.path, never, git).map_err(|_| EDITED)?.0 != *base {
        return Err(EDITED);
    }
    if digest(text.as_bytes()) == base.sha {
        return Err("Nothing changed.");
    }
    replace(base, text)
}

fn replace(base: &Base, text: &str) -> Result<(), Error> {
    replace_reviewed(
        &base.path,
        base.sha,
        #[cfg(unix)]
        base.id,
        text,
    )
}

pub(in crate::agents) fn replace_reviewed(
    path: &Path,
    sha: [u8; 32],
    #[cfg(unix)] id: (u64, u64),
    text: &str,
) -> Result<(), Error> {
    let dir = path.parent().ok_or(BLOCKED)?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(BLOCKED)?;
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|_| EDITED)?;
    if dir.canonicalize().ok().as_deref() != Some(dir) {
        return Err(EDITED);
    }
    let at = dir.join(format!(
        ".{name}.{}-{:016x}",
        crate::product::PRODUCT,
        u64::from_be_bytes(bytes)
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let meta = path.symlink_metadata().map_err(|_| EDITED)?;
        options
            .custom_flags(libc::O_NOFOLLOW)
            .mode(meta.permissions().mode() & 0o777);
    }
    let mut file = options
        .open(&at)
        .map_err(|_| "Couldn’t write next to this note. Check the folder’s permissions.")?;
    let mut temp = Temp(Some(at.clone()));
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "Couldn’t save this note. The original file is unchanged.")?;
    drop(file);
    if dir.canonicalize().ok().as_deref() != Some(dir)
        || !same(
            path,
            sha,
            #[cfg(unix)]
            id,
        )
    {
        return Err(EDITED);
    }
    fs::rename(at, path).map_err(|_| "Couldn’t save this note. The original file is unchanged.")?;
    temp.0 = None;
    Ok(())
}

fn same(path: &Path, sha: [u8; 32], #[cfg(unix)] id: (u64, u64)) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (meta.dev(), meta.ino()) != id || meta.nlink() != 1 {
            return false;
        }
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut bytes = Vec::new();
    options
        .open(path)
        .and_then(|f| f.take(MAX_TEXT as u64 * 4).read_to_end(&mut bytes))
        .is_ok()
        && digest(&bytes) == sha
}

struct Temp(Option<PathBuf>);
impl Drop for Temp {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            _ = fs::remove_file(p);
        }
    }
}
