use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;

const OCR: &str = "/usr/bin/tesseract";
const TIMEOUT: &str = "/usr/bin/timeout";
const MAX_TEXT: usize = 65536;

fn english() -> Option<&'static str> {
    static DATA: OnceLock<Option<&'static str>> = OnceLock::new();
    *DATA.get_or_init(|| {
        for program in [TIMEOUT, OCR] {
            let metadata = std::fs::metadata(program).ok()?;
            if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        [
            "/usr/share/tessdata",
            "/usr/share/tesseract-ocr/5/tessdata",
            "/usr/share/tesseract-ocr/4.00/tessdata",
            "/usr/share/tesseract/tessdata",
        ]
        .into_iter()
        .find(|path| Path::new(path).join("eng.traineddata").is_file())
    })
}

pub fn available() -> bool {
    english().is_some()
}

pub fn recognize(png: &[u8], code: bool) -> Option<String> {
    let data = english()?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || png.len() > 64 * 1024 * 1024 {
        return None;
    }
    let mut child = crate::child::command(TIMEOUT)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .env("TESSDATA_PREFIX", data)
        .env("OMP_THREAD_LIMIT", "1")
        .current_dir("/")
        .args([
            "--signal=KILL",
            "20s",
            OCR,
            "stdin",
            "stdout",
            "-l",
            "eng",
            "--psm",
            if code { "6" } else { "3" },
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(png).is_ok());
    let text = child.stdout.take().and_then(read_text);
    let status = child.wait().ok()?;
    if sent && status.success() { text } else { None }
}

fn read_text(stream: impl Read) -> Option<String> {
    let mut text = String::new();
    stream
        .take((MAX_TEXT + 1) as u64)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > MAX_TEXT || text.contains('\0') || text.trim().is_empty() {
        return None;
    }
    Some(text.trim_end_matches(['\n', '\r', '\x0c']).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_keeps_indentation_and_drops_the_engine_page_break() {
        assert_eq!(
            read_text(b"  if x:\n    print(x)\r\n\x0c".as_slice()).as_deref(),
            Some("  if x:\n    print(x)")
        );
    }

    #[test]
    fn a_partial_invalid_or_empty_response_is_never_an_action() {
        assert!(read_text([b'a'; MAX_TEXT + 1].as_slice()).is_none());
        assert!(read_text(b"broken\x80".as_slice()).is_none());
        assert!(read_text(b"text\0item".as_slice()).is_none());
        assert!(read_text(b"   \r\n\x0c".as_slice()).is_none());
    }
}
