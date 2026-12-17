use super::*;
use ring::digest::{SHA256, digest};
use std::io::Read;

const LIMIT: usize = 256;
const UNAVAILABLE: Error = "File unavailable. Locate the original or remove it from this list.";
const DIFFERENT: Error = "This file changed. Choose the original file to preview it again.";
const EXISTS: Error = "This file is already listed in Outputs.";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Format {
    Summary,
    Image,
    Research,
    Text,
    Conversation,
}
impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Summary => "Summary",
            Self::Image => "Image",
            Self::Research => "Research",
            Self::Text => "Text",
            Self::Conversation => "Conversation",
        }
    }
    pub fn extension(self) -> &'static str {
        if self == Self::Image { "png" } else { "txt" }
    }
    pub fn limit(self) -> usize {
        if self == Self::Image {
            5 * 1024 * 1024
        } else {
            512 * 1024
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    pub id: String,
    pub path: PathBuf,
    pub kind: Format,
    pub pinned: bool,
    pub sites: Vec<String>,
    pub when: i64,
    pub size: usize,
    hash: [u8; 32],
}

fn fingerprint(bytes: &[u8]) -> [u8; 32] {
    digest(&SHA256, bytes).as_ref().try_into().unwrap()
}

fn valid_path(path: &Path, kind: Format) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(kind.extension()))
        && path.to_str().is_some_and(|s| {
            s.len() <= 4096
                && !s.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
        })
}

impl Record {
    pub fn new(
        path: PathBuf,
        kind: Format,
        sites: Vec<String>,
        bytes: &[u8],
    ) -> Result<Self, Error> {
        let row = Self {
            id: new_id()?,
            path,
            kind,
            pinned: false,
            sites,
            when: chrono::Utc::now().timestamp(),
            size: bytes.len(),
            hash: fingerprint(bytes),
        };
        if !row.valid() {
            return Err("Use a supported file name and a smaller output.");
        }
        Ok(row)
    }
    fn valid(&self) -> bool {
        valid_id(&self.id)
            && self.size > 0
            && self.size <= self.kind.limit()
            && valid_path(&self.path, self.kind)
            && self.sites.len() <= 8
            && self.sites.iter().all(|s| {
                s.len() <= 255
                    && !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b".-:[]_".contains(&c))
            })
    }
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    }
    pub fn read(&self, path: &Path) -> Result<Vec<u8>, Error> {
        if !self.valid() || !valid_path(path, self.kind) {
            return Err(UNAVAILABLE);
        }
        let meta = path.symlink_metadata().map_err(|_| UNAVAILABLE)?;
        if !meta.is_file() {
            return Err(UNAVAILABLE);
        }
        if meta.len() != self.size as u64 {
            return Err(DIFFERENT);
        }
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.read(true).open(path).map_err(|_| UNAVAILABLE)?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(UNAVAILABLE);
        }
        let mut bytes = Vec::with_capacity(self.size);
        file.take(self.size as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| UNAVAILABLE)?;
        if bytes.len() != self.size || fingerprint(&bytes) != self.hash {
            return Err(DIFFERENT);
        }
        Ok(bytes)
    }
}

pub(super) fn valid(rows: &[Record]) -> bool {
    let mut ids = std::collections::HashSet::new();
    let mut paths = std::collections::HashSet::new();
    rows.len() <= LIMIT
        && rows
            .iter()
            .all(|r| r.valid() && ids.insert(&r.id) && paths.insert(&r.path))
}

pub(crate) enum Change {
    Add,
    Pin,
    Remove,
    Locate(PathBuf),
}

fn change(rows: &mut Vec<Record>, row: Record, edit: Change) -> Result<(), Error> {
    if matches!(edit, Change::Add) {
        if !row.valid() || rows.iter().any(|e| e.id == row.id || e.path == row.path) {
            return Err(EXISTS);
        }
        if rows.len() >= LIMIT {
            return Err("Outputs is full. Remove one of the 256 files from the list first.");
        }
        rows.insert(0, row);
        return Ok(());
    }
    let index = rows.iter().position(|v| *v == row).ok_or(CHANGED)?;
    match edit {
        Change::Add => unreachable!(),
        Change::Remove => {
            rows.remove(index);
        }
        Change::Pin => rows[index].pinned = !row.pinned,
        Change::Locate(path) => {
            if !valid_path(&path, row.kind) {
                return Err(UNAVAILABLE);
            }
            if rows.iter().any(|v| v.id != row.id && v.path == path) {
                return Err(EXISTS);
            }
            rows[index].path = path;
        }
    }
    Ok(())
}

impl Agents {
    pub(crate) fn saved_outputs(&self, space: u64) -> Result<&[Record], Error> {
        let owner = self.library_profile(space)?;
        Ok(self
            .library
            .data()?
            .profiles
            .get(&owner)
            .map_or(&[], |b| b.outputs.as_slice()))
    }
    pub(crate) fn change_output(
        &mut self,
        space: u64,
        owner: &str,
        row: Record,
        edit: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let profile = self.library_profile(space)?;
        if profile != owner {
            return Err(SCOPE);
        }
        self.library.apply(|d| {
            change(
                &mut d.profiles.entry(profile).or_default().outputs,
                row,
                edit,
            )
        })?;
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_an_output_preserves_older_note_data() {
        let value = serde_json::json!({"items":[{"kind":"memory","id":"1234567890abcdef1234567890abcdef",
            "current":{"number":1,"name":"Note","body":"One","time":123,"archived":false,"project":null},"history":[]}]});
        let mut book: Book = serde_json::from_value(value.clone()).unwrap();
        assert!(book.valid());
        let row = Record::new(
            std::env::temp_dir().join("Summary.txt"),
            Format::Summary,
            vec![],
            b"Sample",
        )
        .unwrap();
        change(&mut book.outputs, row, Change::Add).unwrap();
        let mut encoded = serde_json::to_value(book).unwrap();
        assert_eq!(
            encoded
                .as_object_mut()
                .unwrap()
                .remove("outputs")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(encoded, value);
    }
    #[test]
    fn keeps_only_references_and_relocates_by_file_contents() {
        let folder = std::env::temp_dir().join(new_id().unwrap());
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("minutes.txt");
        let text = b"Example meeting notes";
        std::fs::write(&path, text).unwrap();
        let row = Record::new(
            path.clone(),
            Format::Research,
            vec!["example.org".into()],
            text,
        )
        .unwrap();
        let mut list = Vec::new();
        change(&mut list, row.clone(), Change::Add).unwrap();
        assert_eq!(change(&mut list, row.clone(), Change::Add), Err(EXISTS));
        assert!(
            !serde_json::to_string(&list)
                .unwrap()
                .contains("Example meeting notes")
        );
        let moved = folder.join("moved.txt");
        std::fs::rename(&path, &moved).unwrap();
        assert_eq!(row.read(&path).unwrap_err(), UNAVAILABLE);
        std::fs::write(&path, b"Another meeting notes").unwrap();
        assert_eq!(row.read(&path).unwrap_err(), DIFFERENT);
        #[cfg(unix)]
        {
            let link = folder.join("linked.txt");
            std::os::unix::fs::symlink(&moved, &link).unwrap();
            assert_eq!(row.read(&link).unwrap_err(), UNAVAILABLE);
        }
        assert_eq!(row.read(&moved).unwrap(), text);
        change(&mut list, row.clone(), Change::Locate(moved.clone())).unwrap();
        assert!(change(&mut list, row, Change::Remove).is_err());
        let item = list[0].clone();
        change(&mut list, item, Change::Pin).unwrap();
        assert!(list[0].pinned && valid(&list));
        let item = list[0].clone();
        change(&mut list, item, Change::Remove).unwrap();
        assert!(list.is_empty() && moved.is_file());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
