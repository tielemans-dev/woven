use crate::agents::files;
use std::{
    io::{Read, Write},
    path::Path,
};

pub(crate) fn file_name(path: &Path) -> Result<String, &'static str> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Unsupported filename.")?;
    let lower = name.to_lowercase();
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        || lower.starts_with('.')
        || lower.contains("credential")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("cookie")
        || lower.contains("token")
        || lower.contains("private_key")
        || lower.contains("login data")
        || lower.contains("keychain")
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
    {
        return Err("This file is protected.");
    }
    Ok(name.to_string())
}

pub(crate) fn read_local_bytes(
    path: &Path,
    never: &files::Never,
    max: usize,
) -> Result<Vec<u8>, &'static str> {
    file_name(path)?;
    let blocked = "Select a regular file outside protected folders.";
    let meta = path.symlink_metadata().map_err(|_| blocked)?;
    let real = path.canonicalize().map_err(|_| blocked)?;
    if !meta.file_type().is_file() || files::never_grantable(&real, never) {
        return Err(blocked);
    }
    if meta.len() > max as u64 {
        return Err("This file is too large to open here.");
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(&real).map_err(|_| blocked)?;
    let opened = file.metadata().map_err(|_| blocked)?;
    if !opened.is_file() {
        return Err(blocked);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.dev() != opened.dev() || meta.ino() != opened.ino() {
            return Err(blocked);
        }
    }
    read_bounded(file, max)
}

pub(crate) fn read_bounded(file: std::fs::File, max: usize) -> Result<Vec<u8>, &'static str> {
    let blocked = "Select a readable file.";
    let mut buffer = Vec::new();
    let mut file = file.take(max as u64 + 1);
    file.read_to_end(&mut buffer).map_err(|_| blocked)?;
    if buffer.len() > max || buffer.is_empty() {
        return Err("The attachment is empty or too large.");
    }
    Ok(buffer)
}

pub(crate) fn text_document(buffer: Vec<u8>) -> Result<String, &'static str> {
    let text = String::from_utf8(buffer).map_err(|_| "This document isn’t UTF-8 text.")?;
    if text.contains('\0')
        || text.contains("PRIVATE KEY-----")
        || text.contains("-----BEGIN OPENSSH")
    {
        return Err("Cannot attach binary data or private keys.");
    }
    Ok(text)
}

pub(crate) fn create_copy(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    const CREATE: &str = "Use a new name in a writable folder outside protected locations.";
    if !path.is_absolute() || bytes.is_empty() {
        return Err(CREATE);
    }
    let name = file_name(path)?;
    let dest = path
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .ok_or(CREATE)?
        .join(name);
    if files::never_grantable(&dest, &files::Never::here(None)) {
        return Err(CREATE);
    }
    write_fresh(&dest, bytes)
}

fn write_fresh(dest: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    const CREATE: &str = "Choose a new file in a writable folder.";
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(dest).map_err(|_| CREATE)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "This export may be incomplete. Check free disk space.")
}

#[cfg(test)]
mod tests {
    #[test]
    fn new_files_only_with_private_permissions() {
        let path =
            std::env::temp_dir().join(format!("sample-file-{}.txt", getrandom::u64().unwrap()));
        super::write_fresh(&path, b"abc").unwrap();
        assert!(super::write_fresh(&path, b"different").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
        std::fs::remove_file(path).unwrap();
    }
}
