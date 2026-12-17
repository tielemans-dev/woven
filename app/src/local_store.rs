use ring::{aead, digest, hmac, pbkdf2};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::Read,
    num::NonZeroU32,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub(crate) type Error = &'static str;
pub(crate) type Secret = Zeroizing<Vec<u8>>;
const MAGIC: &[u8; 8] = b"WVNSEAL1";
const CANNOT_OPEN: Error =
    "Couldn’t unlock. Check your passphrase. The existing file is unchanged.";
const CANNOT_SAVE: Error = "Couldn’t save changes on this device.";
const LIMIT: usize = 8 * 1024 * 1024;
const PROTECTED: &[u8; 8] = b"WVNSEALK";
const SALT: usize = 16;
pub type Device = ([u8; SALT], Secret);
const HEAD: usize = MAGIC.len() + SALT;
const NONCE: usize = aead::NONCE_LEN;
const FIRST: usize = HEAD + NONCE;
pub(crate) struct Store {
    path: PathBuf,
    binding: String,
    key: Zeroizing<[u8; 32]>,
    salt: [u8; SALT],
    last: Option<digest::Digest>,
    bytes: usize,
    protected: bool,
}

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut random = [0; N];
    getrandom::fill(&mut random).map_err(|_| "This device couldn’t generate a secure key.")?;
    Ok(random)
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    let meta = path.symlink_metadata().map_err(|_| CANNOT_OPEN)?;
    if !meta.is_file() || meta.len() as usize > LIMIT {
        return Err(CANNOT_OPEN);
    }
    let mut file = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut bytes = Vec::new();
    file.read(true)
        .open(path)
        .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| CANNOT_OPEN)?;
    if bytes.len() > LIMIT
        || (!bytes.starts_with(MAGIC) && !bytes.starts_with(PROTECTED))
        || bytes.len() < FIRST + 16
    {
        return Err(CANNOT_OPEN);
    }
    Ok(bytes)
}
fn hash(data: &[u8]) -> digest::Digest {
    digest::digest(&digest::SHA256, data)
}

fn derive(
    salt: [u8; SALT],
    password: Secret,
    device: Option<Device>,
) -> Result<Zeroizing<[u8; 32]>, Error> {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        &salt,
        &password,
        key.as_mut(),
    );
    if let Some((id, part)) = device {
        if salt != id || part.len() != 32 {
            return Err(CANNOT_OPEN);
        }
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &part), &key[..]);
        key.copy_from_slice(tag.as_ref());
    }
    Ok(key)
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Version {
    path: PathBuf,
    binding: String,
    digest: [u8; 32],
    device: Option<[u8; SALT]>,
}
impl Version {
    pub fn device(&self) -> Option<([u8; SALT], String, String)> {
        let id = self.device?;
        let slug: String = id.iter().map(|b| format!("{b:02x}")).collect();
        Some((
            id,
            format!("{}.local-unlock.{slug}", crate::product::PRODUCT),
            self.binding.clone(),
        ))
    }
    pub fn verify<T: DeserializeOwned + Default>(
        &self,
        pass: Secret,
        device: Option<Device>,
    ) -> Result<(Store, T), Error> {
        let (store, data) =
            Store::open::<T>(self.path.clone(), self.binding.clone(), pass, false, device)?;
        if store.version().as_ref() != Some(self) {
            return Err("The file changed on disk. Lock it and reopen the latest version.");
        }
        Ok((store, data))
    }
    pub fn current(&self) -> bool {
        read(&self.path).is_ok_and(|bytes| hash(&bytes).as_ref() == self.digest)
    }
}

impl Store {
    pub fn path(dir: &Path, kind: &str, profile: &str) -> PathBuf {
        let fingerprint = hash(profile.as_bytes());
        let slug: String = fingerprint.as_ref()[..16]
            .iter()
            .map(|n| format!("{n:02x}"))
            .collect();
        dir.join(format!("{kind}-{slug}.local"))
    }
    pub fn device(path: &Path, create: bool, protect: bool) -> Result<Option<[u8; SALT]>, Error> {
        if create {
            return if protect {
                Ok(Some(random()?))
            } else {
                Ok(None)
            };
        }
        let bytes = read(path)?;
        if bytes.starts_with(PROTECTED) {
            Ok(Some(
                bytes[MAGIC.len()..HEAD]
                    .try_into()
                    .map_err(|_| CANNOT_OPEN)?,
            ))
        } else {
            Ok(None)
        }
    }
    pub fn open<T: DeserializeOwned + Default>(
        path: PathBuf,
        binding: String,
        password: Secret,
        create: bool,
        device: Option<Device>,
    ) -> Result<(Self, T), Error> {
        if password.is_empty()
            || password.len() > 4096
            || (create
                && std::str::from_utf8(&password).map_or(true, |s| s.trim().chars().count() < 12))
        {
            return Err("Use at least 12 characters for a new passphrase.");
        }
        let mut bytes = if create {
            if path.try_exists().map_err(|_| CANNOT_OPEN)? {
                return Err("This file already exists. Unlock it instead.");
            }
            Vec::new()
        } else {
            read(&path)?
        };
        let protected = device.is_some();
        if !create && protected != bytes.starts_with(PROTECTED) {
            return Err(CANNOT_OPEN);
        }
        let salt = if create {
            match &device {
                Some((id, _)) => *id,
                None => random()?,
            }
        } else {
            bytes[MAGIC.len()..HEAD]
                .try_into()
                .map_err(|_| CANNOT_OPEN)?
        };
        let key = derive(salt, password, device)?;
        let store = Self {
            path,
            binding,
            key,
            salt,
            protected,
            last: (!create).then(|| hash(&bytes)),
            bytes: bytes.len(),
        };
        if create {
            return Ok((store, T::default()));
        }
        let nonce =
            aead::Nonce::try_assume_unique_for_key(&bytes[HEAD..FIRST]).map_err(|_| CANNOT_OPEN)?;
        let mut bytes = Zeroizing::new(std::mem::take(&mut bytes));
        let plain = store
            .key()?
            .open_in_place(nonce, store.aad(), &mut bytes[FIRST..])
            .map_err(|_| CANNOT_OPEN)?;
        let value = serde_json::from_slice(plain).map_err(|_| CANNOT_OPEN)?;
        Ok((store, value))
    }
    fn key(&self) -> Result<aead::LessSafeKey, Error> {
        aead::UnboundKey::new(&aead::AES_256_GCM, &self.key[..])
            .map(aead::LessSafeKey::new)
            .map_err(|_| CANNOT_OPEN)
    }
    fn aad(&self) -> aead::Aad<&[u8]> {
        aead::Aad::from(self.binding.as_bytes())
    }
    pub fn size(&self) -> usize {
        self.bytes
    }
    pub fn protected(&self) -> bool {
        self.protected
    }
    pub fn version(&self) -> Option<Version> {
        Some(Version {
            path: self.path.clone(),
            binding: self.binding.clone(),
            digest: self.last?.as_ref().try_into().ok()?,
            device: self.protected.then_some(self.salt),
        })
    }
    pub fn rotated(mut self, pass: Secret, device: Option<Device>) -> Result<Self, Error> {
        if self.protected != device.is_some()
            || pass.len() > 4096
            || std::str::from_utf8(&pass).map_or(true, |s| s.trim().chars().count() < 12)
        {
            return Err("Use at least 12 characters for the new passphrase.");
        }
        let salt = if self.protected { self.salt } else { random()? };
        self.key = derive(salt, pass, device)?;
        self.salt = salt;
        Ok(self)
    }
    pub fn seal<T: Serialize>(&self, value: &T) -> Result<Vec<u8>, Error> {
        let mut message = Zeroizing::new(serde_json::to_vec(value).map_err(|_| CANNOT_SAVE)?);
        if message.len() + FIRST + 16 > LIMIT {
            return Err("This local store is full. Remove some items first.");
        }
        let nonce = random()?;
        self.key()?
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                self.aad(),
                &mut *message,
            )
            .map_err(|_| CANNOT_SAVE)?;
        let mut output = Vec::with_capacity(FIRST + message.len());
        output.extend_from_slice(if self.protected { PROTECTED } else { MAGIC });
        output.extend_from_slice(&self.salt);
        output.extend_from_slice(&nonce);
        output.extend_from_slice(&message);
        Ok(output)
    }
    pub fn save<T: Serialize>(&mut self, value: &T) -> Result<(), Error> {
        let output = self.seal(value)?;
        if match &self.last {
            None => self.path.try_exists().map_err(|_| CANNOT_SAVE)?,
            Some(last) => hash(&read(&self.path)?).as_ref() != last.as_ref(),
        } {
            return Err("The file changed on disk. Lock it and reopen the latest version.");
        }
        woven_agents::clients::write_private(&self.path, &output).map_err(|_| CANNOT_SAVE)?;
        self.last = Some(hash(&output));
        self.bytes = output.len();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_container_needs_both_parts() {
        let path = Store::path(
            &std::env::temp_dir(),
            "Test",
            &format!("{:?}", random::<16>().unwrap()),
        );
        let id = Store::device(&path, true, true).unwrap().unwrap();
        let open = |device, create| {
            Store::open::<String>(
                path.clone(),
                "vault".into(),
                Secret::new(b"private test secret".to_vec()),
                create,
                device,
            )
        };
        let mut store = open(Some((id, Secret::new(vec![7; 32]))), true).unwrap().0;
        store.save(&"example").unwrap();
        assert_eq!(Store::device(&path, false, false).unwrap(), Some(id));
        assert!(open(None, false).is_err());
        assert!(open(Some((id, Secret::new(vec![0; 32]))), false).is_err());
        assert_eq!(
            open(Some((id, Secret::new(vec![7; 32]))), false).unwrap().1,
            "example"
        );
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn encrypted_bound_and_fail_closed() {
        let dir = std::env::temp_dir();
        let file = Store::path(&dir, "Test", &format!("{:?}", random::<16>().unwrap()));
        let pass = || Secret::new(b"private test secret".to_vec());
        let open = |binding: &str, key, create| {
            Store::open::<String>(file.clone(), binding.into(), key, create, None)
        };
        let (mut store, _) = open("local notes", pass(), true).unwrap();
        store.save(&"example.net").unwrap();
        let a = read(&file).unwrap();
        assert!(!a.windows(11).any(|s| s == b"example.net"));
        store.save(&"example.net").unwrap();
        let mut b = read(&file).unwrap();
        assert_ne!(a, b);
        assert!(open("local notes", pass(), true).is_err());
        assert_eq!(open("local notes", pass(), false).unwrap().1, "example.net");
        assert!(open("local notes", Secret::new(b"wrong".to_vec()), false).is_err());
        assert!(open("activity", pass(), false).is_err());
        b[FIRST] ^= 1;
        std::fs::write(&file, b).unwrap();
        assert!(store.save(&"another item").is_err());
        assert!(open("local notes", pass(), false).is_err());
        std::fs::remove_file(file).unwrap();
    }
}
