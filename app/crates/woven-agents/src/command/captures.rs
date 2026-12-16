use super::{LINK, save_new};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const FOLDER: &str = "Command captures";
const IDLE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[cfg(unix)]
fn ours(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid takes no arguments and returns the effective user ID.
    let uid = unsafe { libc::geteuid() };
    meta.uid() == uid && meta.mode() & 0o077 == 0
}

fn private(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    if !path.is_absolute() || !meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    if !ours(&meta) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

pub(super) fn save(root: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let folder = root.join(FOLDER);
    if !folder.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(&folder) {
        Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
        _ => {}
    }
    if !private(&folder) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    sweep(root, SystemTime::now());
    save_new(&folder, bytes)
}

fn expired(path: &Path, now: SystemTime) -> Option<bool> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_prefix(&format!("{LINK}-shot-"))?;
    let nonce = stem
        .strip_suffix(".png")
        .or_else(|| stem.strip_suffix(".jpg"))?;
    if nonce.len() != 24
        || !nonce
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 || !ours(&meta) {
            return None;
        }
    }
    let modified = meta.modified().ok()?;
    let used = meta
        .accessed()
        .map_or(modified, |accessed| accessed.max(modified));
    Some(now.duration_since(used).ok()? >= IDLE)
}

pub fn sweep(root: &Path, now: SystemTime) {
    let folder = root.join(FOLDER);
    if !private(&folder) {
        return;
    }
    let Ok(entries) = folder.read_dir() else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if expired(&path, now) == Some(true) {
            _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{File, FileTimes};

    fn usage(path: &Path, modified: SystemTime, accessed: SystemTime) {
        let times = FileTimes::new()
            .set_modified(modified)
            .set_accessed(accessed);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(times)
            .unwrap();
    }

    #[test]
    fn only_a_generated_capture_idle_for_a_week_is_removed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let file = save(root, b"example").unwrap();
        let second = save(root, b"example two").unwrap();
        let chosen = file.with_file_name("chosen.png");
        fs::write(&chosen, b"chosen").unwrap();
        let elsewhere = save_new(root, b"user copy").unwrap();
        let now = SystemTime::now();
        let old = now - IDLE;
        usage(&file, old, old);
        usage(&second, old, now);
        usage(&chosen, old, old);
        usage(&elsewhere, old, old);
        sweep(root, now - Duration::from_secs(1));
        assert!(file.exists());
        sweep(root, now + Duration::from_secs(1));
        assert!(!file.exists());
        assert!(second.exists() && chosen.exists() && elsewhere.exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_and_shared_folders_are_never_swept_or_used_as_storage() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let file = save(root, b"example").unwrap();
        let link = file.with_file_name(format!("{LINK}-shot-{}.png", "d".repeat(24)));
        symlink(&file, &link).unwrap();
        fs::hard_link(&file, root.join("copy")).unwrap();
        let later = SystemTime::now() + IDLE + Duration::from_secs(3);
        sweep(root, later);
        assert!(file.exists() && link.is_symlink());
        let folder = root.join(FOLDER);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(save(root, b"no").is_err());
        let nested = tempfile::tempdir().unwrap();
        symlink(&folder, nested.path().join(FOLDER)).unwrap();
        assert!(save(nested.path(), b"no").is_err());
    }
}
