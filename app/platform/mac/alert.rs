use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

type Error = &'static str;
const MAX: usize = 512 * 1024;
const INVALID: Error = "Choose a PCM WAV file up to 512 KB and under 30 seconds.";
const SAVE: Error = "Couldn’t save the sound in your Library/Sounds folder.";

pub const TONES: [(&str, &str); 4] = [
    ("default", "Default"),
    ("Glass", "Glass"),
    ("Ping", "Ping"),
    ("Pop", "Pop"),
];

fn name(bytes: &[u8]) -> String {
    format!(
        "{}-alert-{:x}.wav",
        crate::product::PRODUCT,
        Sha256::digest(bytes)
    )
}

pub fn custom(filename: &str) -> bool {
    filename
        .strip_prefix(crate::product::PRODUCT)
        .and_then(|s| s.strip_prefix("-alert-"))
        .and_then(|s| s.strip_suffix(".wav"))
        .is_some_and(|id| id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()))
}

pub fn valid_name(s: &str) -> bool {
    TONES.iter().any(|(n, _)| *n == s) || custom(s)
}

fn pcm(bytes: &[u8]) -> bool {
    let u32at = |n: usize| u32::from_le_bytes(bytes[n..n + 4].try_into().unwrap()) as usize;
    let u16at = |n: usize| u16::from_le_bytes(bytes[n..n + 2].try_into().unwrap()) as usize;
    if !(44..=MAX).contains(&bytes.len())
        || &bytes[..4] != b"RIFF"
        || &bytes[8..12] != b"WAVE"
        || u32at(4) != bytes.len() - 8
    {
        return false;
    }
    let mut at = 12;
    let mut stream = None;
    let mut data = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32at(at + 4);
        at += 8;
        if size > bytes.len() - at {
            return false;
        }
        if id == b"fmt " {
            if stream.is_some() || size < 16 || u16at(at) != 1 {
                return false;
            }
            let channels = u16at(at + 2);
            let rate = u32at(at + 4);
            let depth = u16at(at + 14);
            if !(1..=2).contains(&channels)
                || !(8000..=96000).contains(&rate)
                || !matches!(depth, 8 | 16 | 24 | 32)
            {
                return false;
            }
            let frame = channels * (depth / 8);
            if u16at(at + 12) != frame || u32at(at + 8) != rate * frame {
                return false;
            }
            stream = Some((frame, rate));
        } else if id == b"data" {
            if data.is_some() || size == 0 || stream.is_none() {
                return false;
            }
            data = Some(size);
        }
        at += size + size % 2;
    }
    at == bytes.len()
        && stream
            .zip(data)
            .is_some_and(|((frame, rate), size)| size % frame == 0 && size < 30 * rate * frame)
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| INVALID)?;
    if !file
        .metadata()
        .is_ok_and(|f| f.is_file() && f.len() <= MAX as u64)
    {
        return Err(INVALID);
    }
    let mut buf = Vec::new();
    file.take((MAX + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| INVALID)?;
    if !pcm(&buf) {
        return Err(INVALID);
    }
    Ok(buf)
}

fn save(home: &Path, bytes: &[u8]) -> Result<String, Error> {
    if !home.is_absolute() {
        return Err(SAVE);
    }
    let library = home.join("Library");
    let sounds = library.join("Sounds");
    if library.is_symlink() || sounds.is_symlink() {
        return Err(SAVE);
    }
    std::fs::create_dir_all(&sounds).map_err(|_| SAVE)?;
    let id = name(bytes);
    let path = sounds.join(&id);
    match OpenOptions::new()
        .write(true)
        .mode(0o600)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| SAVE)?,
        Err(e)
            if e.kind() == std::io::ErrorKind::AlreadyExists
                && read(&path).as_deref() == Ok(bytes) => {}
        Err(_) => return Err(SAVE),
    }
    Ok(id)
}

pub fn import(path: &Path) -> Result<String, Error> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
    {
        return Err(INVALID);
    }
    let home = std::env::var_os("HOME").ok_or(SAVE)?;
    let bytes = read(path)?;
    save(Path::new(&home), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wav(n: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend(((n + 36) as u32).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(b"\x01\0\x08\0data");
        bytes.extend((n as u32).to_le_bytes());
        bytes.resize(44 + n, 128);
        bytes
    }
    #[test]
    fn short_pcm_waves_only() {
        let mut sample = wav(1600);
        assert!(pcm(&sample));
        for n in 0..sample.len() {
            assert!(!pcm(&sample[..n]));
        }
        assert!(!pcm(&wav(MAX)));
        assert!(!pcm(&wav(30 * 8000)));
        assert!(!pcm(&wav(0)));
        sample[20] = 3;
        assert!(!pcm(&sample));
    }
    #[test]
    fn no_follow_or_overwrite_and_opaque_names_only() {
        let dir = std::env::temp_dir().join(format!(
            "{}-sound-{}",
            crate::product::PRODUCT,
            getrandom::u64().unwrap()
        ));
        let bytes = wav(1024);
        let id = save(&dir, &bytes).unwrap();
        assert!(custom(&id));
        assert!(valid_name(&id));
        assert!(!valid_name("../file.wav"));
        assert!(!valid_name("/tmp/Glass"));
        assert_eq!(save(&dir, &bytes), Ok(id.clone()));
        let path = dir.join("Library/Sounds").join(&id);
        let link = dir.join("sample.wav");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(read(&link), Err(INVALID));
        std::fs::write(&path, "my file").unwrap();
        assert_eq!(save(&dir, &bytes), Err(SAVE));
        assert_eq!(std::fs::read(path).unwrap(), b"my file");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
