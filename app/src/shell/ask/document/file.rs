use crate::agents::files;
use crate::local_files::{create_copy, file_name, read_local_bytes};
use std::{collections::BTreeMap, path::Path};

mod office;
#[cfg(target_os = "macos")]
mod pdf;
pub(super) type Edits = BTreeMap<usize, String>;
pub(super) type Error = &'static str;
const MAX_INPUT: usize = 16 * 1024 * 1024;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;
const INVALID: Error = "This document is incomplete, encrypted or in an unsupported format.";
const LARGE: Error = "Choose a smaller document with fewer or shorter sections.";
const TYPE: Error = "Choose a .docx, .pptx, .xlsx or .pdf file.";
const PROTECTED: Error =
    "This document has protected or active content. Use a plain, unlocked copy.";
const EDIT: Error = "Choose shorter text without control characters.";

pub(super) struct Document {
    pub name: String,
    pub ext: String,
    bytes: Vec<u8>,
    pub sections: Vec<Section>,
}

pub(super) struct Section {
    pub label: String,
    pub text: String,
    target: Target,
}
enum Target {
    Office(office::Location),
    #[cfg(target_os = "macos")]
    Page,
    Formula,
}

impl Section {
    pub fn note(&self) -> bool {
        #[cfg(target_os = "macos")]
        if matches!(self.target, Target::Page) {
            return true;
        }
        false
    }
    pub fn locked(&self) -> bool {
        matches!(self.target, Target::Formula)
    }
    pub fn original(&self) -> &str {
        if self.note() { "" } else { &self.text }
    }
    pub fn check(&self, value: &str) -> Result<(), Error> {
        if self.locked() {
            return Err("Formulas are read-only.");
        }
        if value.contains(['\u{fffe}', '\u{ffff}'])
            || value
                .chars()
                .any(|c| c.is_control() && !(self.note() && matches!(c, '\n' | '\t')))
        {
            return Err(EDIT);
        }
        if value.len() > if self.note() { 4096 } else { 16384 } {
            return Err(EDIT);
        }
        if let Target::Office(where_) = &self.target {
            where_.check(value)?;
        }
        Ok(())
    }
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let name = file_name(path)?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .ok_or(TYPE)?
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "docx" | "pptx" | "xlsx" | "pdf") {
            return Err(TYPE);
        }
        let bytes = read_local_bytes(path, &files::Never::here(None), MAX_INPUT)?;
        let sections = match ext.as_str() {
            #[cfg(target_os = "macos")]
            "pdf" => pdf::pages(&bytes)?,
            #[cfg(not(target_os = "macos"))]
            "pdf" => {
                return Err(
                    "PDF page notes need PDFKit on a Mac. You can still open PDF files in a browser tab.",
                );
            }
            _ => office::sections(&bytes, &ext)?,
        };
        if sections.is_empty() {
            return Err("This document has no supported text to edit.");
        }
        Ok(Self {
            name,
            ext,
            bytes,
            sections,
        })
    }
    fn edited(&self, changes: &Edits) -> Result<Vec<u8>, Error> {
        if changes.is_empty() {
            return Ok(self.bytes.clone());
        }
        if changes.len() > 4096 || changes.values().map(String::len).sum::<usize>() > 1024 * 1024 {
            return Err(LARGE);
        }
        for (&idx, text) in changes {
            self.sections.get(idx).ok_or(INVALID)?.check(text)?;
        }
        #[cfg(target_os = "macos")]
        if self.ext == "pdf" {
            return pdf::annotate(&self.bytes, changes);
        }
        office::replace(&self.bytes, &self.sections, changes)
    }
    pub fn save(&self, path: &Path, changes: &Edits) -> Result<(), Error> {
        if !path.is_absolute()
            || !path
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(&self.ext))
        {
            return Err("Keep the original file extension for this copy.");
        }
        let bytes = self.edited(changes)?;
        if bytes.is_empty() || bytes.len() > MAX_OUTPUT {
            return Err(LARGE);
        }
        create_copy(path, &bytes)
    }
}

#[cfg(test)]
mod tests;
