use super::{Edits, Error, INVALID, LARGE, MAX_OUTPUT, PROTECTED, Section, Target};

fn process(bytes: &[u8], notes: &[u8]) -> Result<Vec<u8>, Error> {
    unsafe extern "C" {
        fn host_pdf_copy(
            input: *const u8,
            size: usize,
            edits: *const u8,
            length: usize,
            out: *mut u8,
            capacity: usize,
        ) -> usize;
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(INVALID);
    }
    let mut out = Vec::<u8>::with_capacity(if notes.is_empty() {
        4 * 1024 * 1024
    } else {
        MAX_OUTPUT
    });
    // SAFETY: PDFKit borrows both slices synchronously and copies at most capacity bytes.
    let count = unsafe {
        host_pdf_copy(
            bytes.as_ptr(),
            bytes.len(),
            notes.as_ptr(),
            notes.len(),
            out.as_mut_ptr(),
            out.capacity(),
        )
    };
    match count {
        0 => Err(INVALID),
        1 => Err(PROTECTED),
        2 => Err(LARGE),
        n if n <= out.capacity() => {
            // SAFETY: The native bridge initialized exactly n bytes on success.
            unsafe {
                out.set_len(n);
            }
            Ok(out)
        }
        _ => Err(INVALID),
    }
}
pub(super) fn pages(bytes: &[u8]) -> Result<Vec<Section>, Error> {
    let strings: Vec<String> =
        serde_json::from_slice(&process(bytes, &[])?).map_err(|_| INVALID)?;
    Ok(strings
        .into_iter()
        .enumerate()
        .map(|(i, text)| Section {
            label: format!("Page {}", i + 1),
            text,
            target: Target::Page,
        })
        .collect())
}
pub(super) fn annotate(bytes: &[u8], edits: &Edits) -> Result<Vec<u8>, Error> {
    let copy = process(bytes, &serde_json::to_vec(edits).map_err(|_| INVALID)?)?;
    if !copy.starts_with(b"%PDF-") {
        return Err(INVALID);
    }
    Ok(copy)
}
