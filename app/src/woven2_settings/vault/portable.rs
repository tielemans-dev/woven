use super::*;
use crate::local_store::{Device, Secret, Version};
use std::io::Write;
use std::path::{Path, PathBuf};

const SNAPSHOT: &str = crate::product::format_id::VAULT;
const SAVE: Error =
    "Choose a new .wovenvault file in a writable folder. Existing files are never replaced.";
const FORMAT: Error = "Choose an encrypted .wovenvault backup. No changes were made.";
const OPEN: Error = "Check the backup passphrase and file. No items were imported.";
pub(super) const CHANGED: Error =
    "The vault changed. Lock it, unlock it and review the operation again.";

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Mode {
    Backup(PathBuf),
    Restore(PathBuf),
    Rotate,
}

pub(super) struct Preview {
    pub data: Contents,
    pub added: usize,
    pub groups: usize,
    pub duplicates: usize,
    pub conflicts: usize,
    pub invalid: usize,
}

pub(super) fn acceptable(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

pub(super) fn merge(current: Contents, incoming: Contents) -> Result<Preview, Error> {
    if incoming.items.len() > 2000 || incoming.names.is_empty() || incoming.names.len() > 32 {
        return Err(FORMAT);
    }
    let mut preview = Preview {
        data: current,
        added: 0,
        groups: 0,
        duplicates: 0,
        conflicts: 0,
        invalid: 0,
    };
    let mut groups = std::collections::BTreeMap::new();
    for (old, name) in incoming.names {
        if old == 0
            || groups.contains_key(&old)
            || name.trim().is_empty()
            || name.len() > 96
            || !acceptable(&name)
        {
            return Err(FORMAT);
        }
        let id = match preview
            .data
            .names
            .iter()
            .find(|(_, n)| n.to_lowercase() == name.trim().to_lowercase())
        {
            Some((id, _)) => *id,
            None => {
                preview.groups += 1;
                preview.data.add_group(&name)?
            }
        };
        groups.insert(old, id);
    }
    for mut item in incoming.items {
        let Some(&group) = groups.get(&item.group) else {
            preview.invalid += 1;
            continue;
        };
        if item.validate().is_err() {
            preview.invalid += 1;
            continue;
        }
        let matches = |i: &&Item| {
            i.group == group
                && i.kind == item.kind
                && i.label == item.label
                && i.account == item.account
        };
        let mut existing = preview.data.items.iter().filter(matches).peekable();
        if existing.peek().is_some() {
            if existing
                .any(|v| v.value == item.value && v.files == item.files && v.fields == item.fields)
            {
                preview.duplicates += 1;
            } else {
                preview.conflicts += 1;
            }
            continue;
        }
        item.id = 0;
        item.group = group;
        preview.data.save(item)?;
        preview.added += 1;
    }
    Ok(preview)
}

pub(super) enum Prepared {
    Backup { path: PathBuf, bytes: Vec<u8> },
    Restore(Preview),
    Rotate(Store),
}

fn valid_file(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("wovenvault"))
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Counts {
    pub vaults: usize,
    pub items: usize,
    pub attachments: usize,
}

fn open_backup(path: PathBuf, pass: Secret) -> Result<Contents, Error> {
    if !valid_file(&path) {
        return Err(FORMAT);
    }
    let (_, data) =
        Store::open::<Contents>(path, SNAPSHOT.into(), pass, false, None).map_err(|_| OPEN)?;
    Ok(data)
}

pub(super) fn verify_backup(path: PathBuf, pass: Secret) -> Result<Counts, Error> {
    let data = open_backup(path, pass)?;
    VaultView::validate(&data).map_err(|_| FORMAT)?;
    Ok(Counts {
        vaults: data.names.len(),
        items: data.items.len(),
        attachments: data.items.iter().map(|item| item.files.len()).sum(),
    })
}

pub(super) fn prepare(
    version: Version,
    mode: Mode,
    current: Secret,
    other: Secret,
    device: Option<Device>,
) -> Result<Prepared, Error> {
    let same = other.as_slice() == current.as_slice();
    let (store, data) = version.verify::<Contents>(current, device.clone())?;
    if same && !matches!(mode, Mode::Restore(_)) {
        return Err("Use a different passphrase from the one you use for this vault.");
    }
    match mode {
        Mode::Backup(path) => {
            if !valid_file(&path) || path.try_exists().unwrap_or(true) {
                return Err(SAVE);
            }
            let (archive, _) =
                Store::open::<Contents>(path.clone(), SNAPSHOT.into(), other, true, None)?;
            let bytes = archive.seal(&data)?;
            Ok(Prepared::Backup { path, bytes })
        }
        Mode::Restore(path) => {
            let incoming = open_backup(path, other)?;
            Ok(Prepared::Restore(merge(data, incoming)?))
        }
        Mode::Rotate => Ok(Prepared::Rotate(store.rotated(other, device)?)),
    }
}

pub(super) fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    if !valid_file(path) {
        return Err(SAVE);
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|_| SAVE)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "The backup may be incomplete. Choose a new file and check free space.")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pass() -> Secret {
        Secret::new(b"original test passphrase".to_vec())
    }
    fn new_pass() -> Secret {
        Secret::new(b"recovery test passphrase".to_vec())
    }
    fn value(name: &str, value: &str) -> Item {
        Item {
            files: Vec::new(),
            fields: Vec::new(),
            id: 0,
            group: 1,
            kind: Kind::Login,
            label: name.into(),
            account: "user@example.invalid".into(),
            value: value.into(),
        }
    }
    fn tmp() -> PathBuf {
        std::env::temp_dir().join(format!(
            "{}-vault-{:016x}.wovenvault",
            crate::product::PRODUCT,
            getrandom::u64().unwrap()
        ))
    }

    #[test]
    fn attachments_conflict_instead_of_silently_disappearing() {
        let plain = value("My login", "same");
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("files"));
        let mut record: Item = serde_json::from_str(&text).unwrap();
        let data = serde_json::json!({"name":"A.txt","size":3,"content":"YWJj"});
        record.files.push(serde_json::from_value(data).unwrap());
        let mut local = Contents::default();
        local.save(plain).unwrap();
        let mut source = Contents::default();
        source.save(record).unwrap();
        let check = merge(local, source.clone()).unwrap();
        assert_eq!((check.conflicts, check.duplicates), (1, 0));
        assert!(check.data.items[0].files.is_empty());
        let restored = merge(Contents::default(), source.clone()).unwrap();
        assert_eq!(restored.data.items[0].files.len(), 1);
        assert_eq!(merge(restored.data, source).unwrap().duplicates, 1);
    }
    #[test]
    fn preview_recovers_without_overwriting_names_or_preferences() {
        let mut local = Contents {
            idle: 2,
            ..Default::default()
        };
        local.save(value("same", "one")).unwrap();
        local.save(value("changed", "updated")).unwrap();
        let mut other = Contents::default();
        other.save(value("same", "one")).unwrap();
        other.save(value("changed", "old")).unwrap();
        other.save(value("new", "fresh")).unwrap();
        other.items.push(value("incomplete", ""));
        let group = other.add_group("Work").unwrap();
        let mut nested = value("same", "one");
        nested.group = group;
        other.save(nested).unwrap();
        let preview = merge(local.clone(), other).unwrap();
        assert_eq!(
            (
                preview.added,
                preview.groups,
                preview.duplicates,
                preview.conflicts,
                preview.invalid
            ),
            (2, 1, 1, 1, 1)
        );
        assert_eq!(local.items.len(), 2);
        assert_eq!(preview.data.items.len(), 4);
        assert_eq!(preview.data.items[1].value, "updated");
        assert_eq!(preview.data.idle, 2);
        assert_eq!(preview.data.items[3].group, preview.data.names[1].0);
    }
    #[test]
    fn restore_needs_both_passphrases_and_an_intact_encrypted_file() {
        let path = tmp();
        let destination = tmp();
        let (mut original, mut data) =
            Store::open::<Contents>(path.clone(), "vault/one".into(), pass(), true, None).unwrap();
        data.save(value("Example login", "private test text"))
            .unwrap();
        original.save(&data).unwrap();
        let version = original.version().unwrap();
        let export = Mode::Backup(destination.clone());
        assert!(prepare(version.clone(), export.clone(), new_pass(), pass(), None).is_err());
        assert!(!destination.exists());
        let Prepared::Backup {
            path: target,
            bytes,
        } = prepare(version.clone(), export, pass(), new_pass(), None).unwrap()
        else {
            panic!()
        };
        for word in [
            b"private test text".as_slice(),
            b"Example login",
            b"user@example.invalid",
            b"passphrase",
        ] {
            assert!(!bytes.windows(word.len()).any(|s| s == word));
        }
        write(&target, &bytes).unwrap();
        assert!(write(&target, &bytes).is_err());
        assert_eq!(verify_backup(target.clone(), pass()), Err(OPEN));
        assert_eq!(
            verify_backup(target.clone(), new_pass()),
            Ok(Counts {
                vaults: 1,
                items: 1,
                attachments: 0
            })
        );
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        let restore = Mode::Restore(destination.clone());
        assert!(prepare(version.clone(), restore.clone(), pass(), pass(), None).is_err());
        let Prepared::Restore(check) =
            prepare(version.clone(), restore.clone(), pass(), new_pass(), None).unwrap()
        else {
            panic!()
        };
        assert_eq!((check.added, check.duplicates), (0, 1));
        std::fs::write(&destination, &bytes[..bytes.len() - 1]).unwrap();
        assert_eq!(verify_backup(destination.clone(), new_pass()), Err(OPEN));
        assert!(prepare(version.clone(), restore, pass(), new_pass(), None).is_err());
        assert!(version.current());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(destination).unwrap();
    }
    #[test]
    fn rotation_verifies_the_current_key_and_preserves_device_protection() {
        for protected in [false, true] {
            let path = tmp();
            let device = || protected.then(|| ([8; 16], Secret::new(vec![2; 32])));
            let (mut store, mut data) =
                Store::open::<Contents>(path.clone(), "vault".into(), pass(), true, device())
                    .unwrap();
            data.save(value("Item", "local only")).unwrap();
            store.save(&data).unwrap();
            let version = store.version().unwrap();
            assert!(prepare(version.clone(), Mode::Rotate, pass(), pass(), device()).is_err());
            let Prepared::Rotate(mut rotated) =
                prepare(version.clone(), Mode::Rotate, pass(), new_pass(), device()).unwrap()
            else {
                panic!()
            };
            assert!(version.current());
            rotated.save(&data).unwrap();
            assert!(!version.current());
            assert!(store.save(&data).is_err());
            let open = |pass, device| {
                Store::open::<Contents>(path.clone(), "vault".into(), pass, false, device)
            };
            assert!(open(pass(), device()).is_err());
            if protected {
                assert!(open(new_pass(), None).is_err());
            }
            let unlocked = open(new_pass(), device()).unwrap();
            assert_eq!(unlocked.0.protected(), protected);
            assert_eq!(unlocked.1.items[0].value, "local only");
            std::fs::remove_file(path).unwrap();
        }
    }
}
