use super::{Agent, FOLDER_SHOWN, Install, LINK, PROGRAM, taken};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, symlink};
use std::path::Path;

const CHANGED: &str = "The command configuration changed. Woven left the other file in place.";
const NO_PATH: &str = "The command path is unavailable. Check the app location and try again.";

fn receipt(file: &Path) -> Result<Option<Agent>, String> {
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(file);
    let mut input = match opened {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(file) => file,
        Err(_) => return Err(CHANGED.into()),
    };
    let meta = input.metadata().map_err(|_| CHANGED)?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > 16 * 1024 {
        return Err(CHANGED.into());
    }
    let mut text = String::new();
    (&mut input)
        .take(16 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| CHANGED)?;
    let agent = Agent::parse(&text)
        .filter(|a| a.address.is_absolute() && a.text() == text)
        .ok_or(CHANGED)?;
    Ok(Some(agent))
}

fn link_matches(link: &Path, receipt: &Agent, current: &Path) -> bool {
    let program = receipt.path.as_deref().map_or(current, Path::new);
    program.is_absolute()
        && program.file_name() == Some(PROGRAM.as_ref())
        && fs::read_link(link).is_ok_and(|to| to == program)
}

impl Install {
    pub(crate) fn check_owner(&self, prior: Option<&str>) -> Result<(), String> {
        if let Some(agent) = receipt(&self.file)?
            && prior != Some(&agent.token)
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub(crate) fn command_matches(&self, address: &Path, token: &str) -> bool {
        receipt(&self.file).ok().flatten().is_some_and(|agent| {
            agent.address == address
                && agent.token == token
                && (!self.linked || fs::read_link(self.link()).is_ok_and(|to| to == self.program))
        })
    }

    fn keep_folder(&self, folder: &Path) -> bool {
        folder == self.folder || Some(folder) == self.folder.parent()
    }

    #[cfg(test)]
    pub fn add(&self, address: &Path, token: &str) -> Result<(), String> {
        let prior = self.written();
        self.add_owned(address, token, prior.as_ref().map(|a| a.token.as_str()))
    }

    pub(crate) fn add_owned(
        &self,
        address: &Path,
        token: &str,
        prior: Option<&str>,
    ) -> Result<(), String> {
        let current = receipt(&self.file)?;
        if current
            .as_ref()
            .is_some_and(|a| prior != Some(a.token.as_str()))
        {
            return Err(CHANGED.into());
        }
        let legacy = if self.renamed() {
            receipt(&self.old_file())
                .ok()
                .flatten()
                .filter(|a| a.address == address && prior == Some(a.token.as_str()))
        } else {
            None
        };
        let checked = |path: &Path| {
            path.is_absolute()
                && path
                    .to_str()
                    .is_some_and(|s| !s.chars().any(|c| c.is_control()))
        };
        if !checked(address)
            || token.is_empty()
            || token.chars().any(|c| c.is_control())
            || self.linked
                && (!checked(&self.program)
                    || !checked(&self.folder)
                    || self.program.file_name() != Some(PROGRAM.as_ref()))
        {
            return Err(NO_PATH.into());
        }
        let mut next = Agent {
            address: address.to_path_buf(),
            token: token.to_string(),
            ..Default::default()
        };
        if self.linked {
            let link = self.link();
            let from = match fs::symlink_metadata(&link) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Ok(_)
                    if current
                        .as_ref()
                        .is_some_and(|a| link_matches(&link, a, &self.program)) =>
                {
                    Some(fs::read_link(&link).map_err(|_| CHANGED)?)
                }
                _ => return Err(taken(FOLDER_SHOWN)),
            };
            let made_now: Vec<_> = self
                .folder
                .ancestors()
                .take_while(|d| !d.exists())
                .filter(|d| self.keep_folder(d))
                .map(Path::to_path_buf)
                .collect();
            next.made = made_now.clone();
            if let Some(old) = current.as_ref().or(legacy.as_ref()) {
                for dir in &old.made {
                    if self.keep_folder(dir) && !next.made.contains(dir) {
                        next.made.push(dir.clone());
                    }
                }
            }
            next.made
                .sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
            next.path = self.program.to_str().map(str::to_string);
            fs::create_dir_all(&self.folder).map_err(|e| e.to_string())?;
            let changed = from.as_ref() != Some(&self.program);
            let result = (|| -> Result<(), String> {
                if changed {
                    if receipt(&self.file)?.as_ref() != current.as_ref() {
                        return Err(CHANGED.into());
                    }
                    if from.is_some() {
                        fs::remove_file(&link).map_err(|e| e.to_string())?;
                    }
                    symlink(&self.program, &link).map_err(|e| e.to_string())?;
                }
                self.write_agent(&next, current.as_ref())
            })();
            if let Err(why) = result {
                if changed {
                    if link_matches(&link, &next, &self.program) {
                        _ = fs::remove_file(&link);
                    }
                    if let Some(old) = from {
                        _ = symlink(old, &link);
                    }
                }
                for folder in made_now {
                    _ = fs::remove_dir(folder);
                }
                return Err(why);
            }
        } else {
            self.write_agent(&next, current.as_ref())?;
        }
        if let Some(old) = legacy
            && receipt(&self.old_file()).ok().flatten().as_ref() == Some(&old)
        {
            let link = self.folder.join(&self.old);
            if self.linked && link_matches(&link, &old, &self.program) {
                _ = fs::remove_file(link);
            }
            _ = fs::remove_file(self.old_file());
        }
        Ok(())
    }

    fn write_agent(&self, next: &Agent, prior: Option<&Agent>) -> Result<(), String> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| NO_PATH)?;
        let temp = self
            .file
            .with_file_name(format!(".{LINK}-{:032x}.part", u128::from_le_bytes(random)));
        let mut out = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        let result = out
            .write_all(next.text().as_bytes())
            .map_err(|e| e.to_string())
            .and_then(|_| {
                if receipt(&self.file)?.as_ref() != prior {
                    return Err(CHANGED.into());
                }
                if prior.is_some() {
                    fs::rename(&temp, &self.file)
                } else {
                    fs::hard_link(&temp, &self.file)
                }
                .map_err(|e| e.to_string())
            });
        _ = fs::remove_file(&temp);
        result
    }

    #[cfg(test)]
    pub fn remove(&self) -> Result<(), String> {
        let prior = receipt(&self.file)?;
        self.remove_owned(prior.as_ref().map(|a| a.token.as_str()))
    }
    pub(crate) fn remove_owned(&self, prior: Option<&str>) -> Result<(), String> {
        let Some(old) = receipt(&self.file)? else {
            return Ok(());
        };
        if prior != Some(old.token.as_str()) || receipt(&self.file)?.as_ref() != Some(&old) {
            return Err(CHANGED.into());
        }
        fs::remove_file(&self.file).map_err(|e| e.to_string())?;
        let link = self.link();
        if self.linked && link_matches(&link, &old, &self.program) {
            fs::remove_file(link).map_err(|e| e.to_string())?;
        }
        if self.linked {
            for dir in old.made.iter().filter(|dir| self.keep_folder(dir)) {
                _ = fs::remove_dir(dir);
            }
        }
        Ok(())
    }
}
