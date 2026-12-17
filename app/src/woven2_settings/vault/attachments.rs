use super::*;
use crate::{local_files, local_store::Version};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

const LIMIT: usize = 512 * 1024;
const MAX_FILES: usize = 4;
const INVALID: Error = "Choose a PDF, PNG, JPEG or text file up to 512 KB.";
const CHANGED: Error = "This vault or item changed. Lock the vault and open the item again.";
const EXISTS: Error = "This item already has a file with that name.";
const FORMAT: Error = "Keep the original file extension when saving this copy.";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attachment {
    name: String,
    size: usize,
    content: String,
}

impl Drop for Attachment {
    fn drop(&mut self) {
        self.name.zeroize();
        self.content.zeroize();
    }
}

fn name(path: &Path) -> Result<String, Error> {
    let value = local_files::file_name(path)?;
    if value.len() > 180
        || value.contains(['/', '\\', ':'])
        || !portable::acceptable(&value)
        || !matches!(
            path.extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "txt" | "pdf" | "png" | "jpg" | "jpeg"
        )
    {
        return Err(INVALID);
    }
    Ok(value)
}
impl Attachment {
    fn new(path: &Path) -> Result<Self, Error> {
        let name = name(path)?;
        let bytes = Zeroizing::new(local_files::read_local_bytes(
            path,
            &agents::files::Never::here(None),
            LIMIT,
        )?);
        let file = Self {
            name,
            size: bytes.len(),
            content: STANDARD.encode(&*bytes),
        };
        if !file.valid_content(&bytes) {
            return Err(INVALID);
        }
        Ok(file)
    }
    fn valid_content(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() != self.size || self.size > LIMIT {
            return false;
        }
        match self
            .name
            .rsplit_once('.')
            .map(|(_, x)| x.to_ascii_lowercase())
            .as_deref()
        {
            Some("pdf") => bytes.starts_with(b"%PDF-"),
            Some("png") => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            Some("jpg" | "jpeg") => bytes.starts_with(&[0xff, 0xd8, 0xff]),
            Some("txt") => !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok(),
            _ => false,
        }
    }
    fn decode(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        if self.content.len() > LIMIT.div_ceil(3) * 4 || name(Path::new(&self.name))? != self.name {
            return Err(INVALID);
        }
        let bytes = Zeroizing::new(STANDARD.decode(&self.content).map_err(|_| INVALID)?);
        if !self.valid_content(&bytes) {
            return Err(INVALID);
        }
        Ok(bytes)
    }
    fn save(&self, path: &Path) -> Result<(), Error> {
        let target = name(path)?;
        if !Path::new(&target)
            .extension()
            .zip(Path::new(&self.name).extension())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err(FORMAT);
        }
        local_files::create_copy(path, &self.decode()?)
    }
}

pub(super) fn validate(files: &[Attachment]) -> Result<(), Error> {
    if files.len() > MAX_FILES {
        return Err("Each item can hold up to four files.");
    }
    for (i, file) in files.iter().enumerate() {
        if files[..i]
            .iter()
            .any(|f| f.name.to_lowercase() == file.name.to_lowercase())
        {
            return Err(EXISTS);
        }
        file.decode()?;
    }
    Ok(())
}

#[derive(Clone, PartialEq, Eq)]
enum Action {
    Add(PathBuf),
    Export(usize, PathBuf),
    Remove(usize),
}
#[derive(Clone)]
pub(super) struct Pending {
    item: u64,
    version: Version,
    action: Action,
}
pub(super) struct Drawer {
    item: u64,
    choice: Option<Action>,
    ticket: Option<Rc<()>>,
    status: Option<Error>,
}
impl Drawer {
    pub fn resume(request: Pending, s: &Session) -> Result<Self, Error> {
        if s.store.version().as_ref() != Some(&request.version)
            || !s.data.items.iter().any(|v| v.id == request.item)
        {
            return Err(CHANGED);
        }
        Ok(Self {
            item: request.item,
            choice: Some(request.action),
            ticket: None,
            status: None,
        })
    }
    fn current(&self, id: u64, ticket: &Rc<()>) -> bool {
        self.item == id && self.ticket.as_ref().is_some_and(|t| Rc::ptr_eq(t, ticket))
    }
    pub fn show(&self, s: &Session, t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
        let Some(item) = s.data.items.iter().find(|it| it.id == self.item) else {
            return note(t, CHANGED).into_any_element();
        };
        let busy = self.ticket.is_some();
        let mut card = panel(t).child(
            line().child(heading(item.label.clone())).child(
                button("vault-files-done", t, "Done", Weight::Plain)
                    .disabled(busy)
                    .on_press(cx.listener(|me, _, _, cx| {
                        me.change(cx, |s, _| {
                            s.clear();
                            Ok(())
                        })
                    })),
            ),
        );
        if let Some(action) = &self.choice {
            let (prompt, description, label) = match action {
                Action::Add(path) => (
                    "Add an encrypted copy?",
                    format!("The original stays on disk.\n{}", path.display()),
                    "Add file",
                ),
                Action::Export(_, path) => (
                    "Save an unencrypted copy?",
                    format!(
                        "Anyone with access to this file can read it.\n{}",
                        path.display()
                    ),
                    "Save copy",
                ),
                Action::Remove(i) => (
                    "Remove this file from the vault?",
                    item.files
                        .get(*i)
                        .map(|a| a.name.clone())
                        .unwrap_or_default(),
                    "Remove",
                ),
            };
            return card
                .child(title(prompt))
                .child(note(t, description))
                .child(
                    line()
                        .flex_wrap()
                        .child(
                            button("vault-files-cancel", t, "Cancel", Weight::Plain)
                                .disabled(busy)
                                .on_press(cx.listener(|v, _, _, cx| {
                                    v.change(cx, |s, _| {
                                        if let Some(d) = &mut s.files {
                                            d.choice = None;
                                            d.status = None;
                                        }
                                        Ok(())
                                    })
                                })),
                        )
                        .child(
                            button("vault-files-confirm", t, label, Weight::Quiet)
                                .disabled(busy)
                                .on_press(cx.listener(|v, _, _, cx| v.confirm_file(cx))),
                        ),
                )
                .into_any_element();
        }
        card=card.child(line().flex_wrap().child(title(format!("Attachments · {} of {MAX_FILES}",item.files.len())))
            .child(button("vault-files-add",t,"Add file…",Weight::Quiet).disabled(busy || item.files.len()>=MAX_FILES)
                .on_press(cx.listener(|me,_,_,cx|me.select_vault_file(None,cx)))))
            .child(note(t,"PDF, PNG, JPEG or plain text · 512 KB each. Files stay encrypted with the item and travel with encrypted backups."))
            .children(self.status.map(|msg|note(t,msg)));
        for (i, file) in item.files.iter().enumerate() {
            card = card.child(
                line()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(title(file.name.clone()))
                            .child(note(t, format!("{} KB", file.size.div_ceil(1024)))),
                    )
                    .child(
                        button(("vault-files-save", i), t, "Save copy…", Weight::Plain)
                            .disabled(busy)
                            .on_press(
                                cx.listener(move |v, _, _, cx| v.select_vault_file(Some(i), cx)),
                            ),
                    )
                    .child(
                        button(("vault-files-remove", i), t, "Remove…", Weight::Plain)
                            .disabled(busy)
                            .on_press(cx.listener(move |v, _, _, cx| {
                                v.change(cx, |s, _| {
                                    if let Some(d) = &mut s.files {
                                        d.choice = Some(Action::Remove(i));
                                    }
                                    Ok(())
                                })
                            })),
                    ),
            );
        }
        card.into_any_element()
    }
}

impl VaultView {
    pub(super) fn show_files(&mut self, item: u64, cx: &mut Context<Self>) {
        self.change(cx, |s, _| {
            if !s
                .data
                .items
                .iter()
                .any(|i| i.group == s.group && i.id == item)
            {
                return Err(CHANGED);
            }
            s.clear();
            s.files = Some(Drawer {
                item,
                choice: None,
                ticket: None,
                status: None,
            });
            Ok(())
        });
    }

    fn select_vault_file(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.profile(cx).as_ref().ok() != Some(&self.owner) {
            return;
        }
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let Some(version) = s.store.version() else {
            return;
        };
        let Some(d) = &mut s.files else {
            return;
        };
        if d.ticket.is_some() || d.choice.is_some() {
            return;
        }
        let item = d.item;
        let Some(record) = s.data.items.iter().find(|it| it.id == item) else {
            return;
        };
        let suggestion = index
            .and_then(|i| record.files.get(i))
            .map(|a| a.name.clone());
        if index.is_some() != suggestion.is_some() {
            return;
        }
        let token = Rc::new(());
        d.ticket = Some(token.clone());
        d.status = None;
        let hidden = agents::personal::private_test();
        let test = (!cfg!(feature = "prod") && hidden)
            .then(|| {
                std::env::var_os(if index.is_some() {
                    "BROWSER_EXPORT_FILE"
                } else {
                    "BROWSER_LOCATE_FILE"
                })
                .map(PathBuf::from)
            })
            .flatten();
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let new = (!hidden && index.is_some())
            .then(|| cx.prompt_for_new_path(&home, suggestion.as_deref()));
        let existing = (!hidden && index.is_none()).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Choose file".into()),
            })
        });
        let owner = self.owner.clone();
        cx.spawn(async move |view, cx| {
            let path = if let Some(new) = new {
                new.await.ok().and_then(Result::ok).flatten()
            } else if let Some(existing) = existing {
                existing
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|v| v.into_iter().next())
            } else {
                test
            };
            let choice = path.map(|p| match index {
                None => Action::Add(p),
                Some(i) => Action::Export(i, p),
            });
            _ = view.update(cx, |v, cx| {
                if v.owner != owner || v.profile(cx).as_ref().ok() != Some(&owner) {
                    return;
                }
                if v.session.is_none() {
                    v.pending_file = choice.map(|action| Pending {
                        item,
                        version,
                        action,
                    });
                    cx.notify();
                    return;
                }
                v.change(cx, |s, _| {
                    let Some(d) = s.files.as_mut().filter(|d| d.current(item, &token)) else {
                        return Ok(());
                    };
                    d.ticket = None;
                    if s.store.version() != Some(version) {
                        return Err(CHANGED);
                    }
                    d.choice = choice;
                    Ok(())
                });
            });
        })
        .detach();
        cx.notify();
    }
    fn confirm_file(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |s, cx| {
            let Some(d) = s.files.as_mut() else {
                return Err(CHANGED);
            };
            if d.ticket.is_some() {
                return Ok(());
            }
            let action = d.choice.clone().ok_or(CHANGED)?;
            let id = d.item;
            let file = match &action {
                Action::Remove(i) => {
                    let i = *i;
                    s.apply(|data| {
                        let item = data.items.iter_mut().find(|v| v.id == id).ok_or(CHANGED)?;
                        if i >= item.files.len() {
                            return Err(CHANGED);
                        }
                        item.files.remove(i);
                        Ok(())
                    })?;
                    if let Some(d) = &mut s.files {
                        d.choice = None;
                        d.status = Some("File removed from this item.");
                    }
                    return Ok(());
                }
                Action::Add(_) => None,
                Action::Export(i, _) => Some(
                    s.data
                        .items
                        .iter()
                        .find(|v| v.id == id)
                        .and_then(|v| v.files.get(*i))
                        .ok_or(CHANGED)?
                        .clone(),
                ),
            };
            let token = Rc::new(());
            let version = s.store.version().ok_or(CHANGED)?;
            d.ticket = Some(token.clone());
            cx.spawn(async move |view, cx| {
                let live = |v: &VaultView, cx: &App| {
                    v.profile(cx).as_ref().ok() == Some(&v.owner)
                        && v.session.as_ref().is_some_and(|s| {
                            s.store.version().as_ref() == Some(&version)
                                && s.files.as_ref().is_some_and(|d| d.current(id, &token))
                        })
                };
                if !view.update(cx, |v, cx| live(v, cx)).unwrap_or(false) {
                    return;
                }
                let check = version.clone();
                let result = cx
                    .background_spawn(async move {
                        if !check.current() {
                            return Err(CHANGED);
                        }
                        match action {
                            Action::Add(path) => Attachment::new(&path).map(Some),
                            Action::Export(_, path) => {
                                file.ok_or(CHANGED)?.save(&path).map(|()| None)
                            }
                            Action::Remove(_) => Err(CHANGED),
                        }
                    })
                    .await;
                _ = view.update(cx, |v, cx| {
                    if !live(v, cx) {
                        return;
                    }
                    v.change(cx, |s, _| {
                        let d = s.files.as_mut().ok_or(CHANGED)?;
                        d.ticket = None;
                        d.choice = None;
                        d.status = None;
                        let status = if let Some(file) = result? {
                            s.apply(|data| {
                                let item =
                                    data.items.iter_mut().find(|v| v.id == id).ok_or(CHANGED)?;
                                item.files.push(file);
                                validate(&item.files)
                            })?;
                            "Encrypted copy added."
                        } else {
                            "Unencrypted copy saved."
                        };
                        s.files.as_mut().ok_or(CHANGED)?.status = Some(status);
                        Ok(())
                    });
                });
            })
            .detach();
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str) -> Attachment {
        Attachment {
            name: name.to_string(),
            size: 3,
            content: STANDARD.encode("abc"),
        }
    }
    #[test]
    fn accept_only_bounded_items_and_canonical_safe_filenames() {
        assert!(validate(&[file("Work.txt")]).is_ok());
        assert!(validate(&[file("Work.txt"), file("work.TXT")]).is_err());
        for text in [
            "../outside.txt",
            "bad\\name.txt",
            "run.command",
            "pass\u{202e}.txt",
            "bad.png",
            ".key.txt",
            "bad.txt/",
        ] {
            assert!(validate(&[file(text)]).is_err(), "{text}");
        }
        let mut bad = file("bad.txt");
        bad.content = "?".into();
        assert!(validate(&[bad]).is_err());
        let mut wrong = file("short.txt");
        wrong.size = 7;
        assert!(validate(&[wrong]).is_err());
        assert!(
            validate(
                &(0..=MAX_FILES)
                    .map(|i| file(&format!("{i}.txt")))
                    .collect::<Vec<_>>()
            )
            .is_err()
        );
    }
    #[test]
    fn unencrypted_copies_keep_their_type_and_respect_protected_locations() {
        let f = file("Work.txt");
        assert_eq!(f.save(Path::new("other.pdf")), Err(FORMAT));
        assert!(f.save(Path::new("relative.txt")).is_err());
        let target = PathBuf::from(crate::profile_dir()).join("blocked.txt");
        assert!(f.save(&target).is_err());
    }
}
