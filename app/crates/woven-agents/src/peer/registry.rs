use super::pairing::{now, simple_name};
use super::wire::{Host, Notice, invalid};
use crate::clients::write_private;
use crate::local::Scope;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const LIMIT: u64 = 48 * 1024;
const MAX_HOSTS: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub name: String,
    pub session: String,
    pub client: String,
    pub host: Host,
    pub online: bool,
    pub notices: Vec<Notice>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    name: String,
    session: String,
}

pub(super) struct Registry(pub PathBuf);

#[cfg(unix)]
fn owned(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid reads the calling process's effective user ID.
    meta.uid() == unsafe { libc::geteuid() }
}

fn read<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let mut file = OpenOptions::new();
    file.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = file.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 || meta.nlink() != 1 || !owned(&meta) {
            return Err(invalid());
        }
    }
    serde_json::from_reader(file.take(LIMIT + 1)).map_err(|_| invalid())
}

impl Registry {
    pub fn open(root: &Path) -> io::Result<Self> {
        let dir = root.join("PairedHosts");
        let mut create = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            create.mode(0o700);
        }
        if let Err(why) = create.create(&dir)
            && why.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(why);
        }
        let meta = dir.symlink_metadata()?;
        if !meta.is_dir() {
            return Err(invalid());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.mode() & 0o077 != 0 || !owned(&meta) {
                return Err(invalid());
            }
        }
        Ok(Self(dir))
    }

    fn path(&self, name: &str, suffix: &str) -> io::Result<PathBuf> {
        if !simple_name(name) {
            return Err(invalid());
        }
        Ok(self.0.join(format!("peer-{name}.{suffix}")))
    }

    fn lock(&self, name: &str, create: bool) -> io::Result<File> {
        let mut opts = OpenOptions::new();
        opts.create(create).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = opts.open(self.path(name, "lock")?)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(invalid());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.mode() & 0o077 != 0 || meta.nlink() != 1 || !owned(&meta) {
                return Err(invalid());
            }
        }
        Ok(file)
    }

    pub fn reserve(&self, name: &str) -> io::Result<File> {
        let file = self.lock(name, true)?;
        file.try_lock()?;
        if self.path(name, "json")?.try_exists()? || self.list()?.len() >= MAX_HOSTS {
            return Err(invalid());
        }
        Ok(file)
    }

    pub fn save(&self, item: &Record) -> io::Result<()> {
        let data = serde_json::to_vec(item).map_err(|_| invalid())?;
        if data.len() as u64 > LIMIT {
            return Err(invalid());
        }
        write_private(&self.path(&item.name, "json")?, &data)
    }

    pub fn get(&self, alias: &str) -> io::Result<Record> {
        let active = if alias == "@" {
            Some(read::<Selection>(&self.0.join("Selected"))?)
        } else {
            None
        };
        let name = active.as_ref().map_or(alias, |s| s.name.as_str());
        let mut item = read::<Record>(&self.path(name, "json")?)?;
        if item.name != name
            || item.session.len() != 64
            || !item.session.bytes().all(|c| c.is_ascii_hexdigit())
            || active.as_ref().is_some_and(|s| s.session != item.session)
            || !matches!(Scope::from_id(&item.client), Some(Scope::Tasks))
            || item.notices.len() > 100
            || item.notices.iter().any(|n| !n.valid())
        {
            return Err(invalid());
        }
        let held = self
            .lock(name, false)
            .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        item.online &= held && item.host.valid();
        Ok(item)
    }

    pub fn select(&self, item: &Record) -> io::Result<()> {
        if !item.online {
            return Err(invalid());
        }
        let selected = Selection {
            name: item.name.clone(),
            session: item.session.clone(),
        };
        write_private(
            &self.0.join("Selected"),
            &serde_json::to_vec(&selected).map_err(|_| invalid())?,
        )
    }

    pub fn forget(&self, name: &str) -> io::Result<()> {
        let lock = self.lock(name, false)?;
        lock.try_lock()?;
        std::fs::remove_file(self.path(name, "json")?)
    }

    pub fn list(&self) -> io::Result<Vec<Record>> {
        let mut result = Vec::new();
        for entry in self.0.read_dir()?.flatten() {
            let name = entry.file_name();
            if let Some(alias) = name
                .to_str()
                .and_then(|v| v.strip_prefix("peer-")?.strip_suffix(".json"))
                && let Ok(item) = self.get(alias)
            {
                result.push(item);
            }
        }
        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }
}

impl Record {
    pub fn status(&self) -> Value {
        let status = if self.host.expires <= now() {
            "expired"
        } else if self.online {
            "connected"
        } else {
            "offline"
        };
        json!({"name":self.name,"device":self.host.device,"profile":self.host.profile,"role":self.host.role,
            "status":status,"expires_at":self.host.expires})
    }
    pub fn remember(&mut self, notice: Notice) {
        self.notices.retain(|n| n.id != notice.id);
        self.notices.insert(0, notice);
        self.notices.truncate(100);
    }
}
