use super::portable::{CHANGED, Mode, Prepared, Preview};
use super::*;
use crate::local_store::{Secret, Version};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

pub(super) struct Dialog {
    mode: Mode,
    current: Entity<TextInput>,
    other: Entity<TextInput>,
    repeat: Entity<TextInput>,
    attempt: Rc<()>,
    busy: bool,
    review: Option<(Instant, Preview, Version)>,
}

impl Dialog {
    pub fn new(mode: Mode, cx: &mut Context<VaultView>) -> Self {
        let field = |label| {
            move |cx: &mut Context<TextInput>| TextInput::new(label, cx).spoken(label).secure(true)
        };
        let current = cx.new(field("Current vault passphrase"));
        let other = cx.new(field(match mode {
            Mode::Rotate => "New vault passphrase",
            Mode::Backup(_) => "New backup passphrase",
            Mode::Restore(_) => "Backup passphrase",
        }));
        let repeat = cx.new(field("Repeat new passphrase"));
        for f in [&current, &other, &repeat] {
            cx.observe(f, |v, _, cx| v.touch(cx)).detach();
        }
        Self {
            mode,
            current,
            other,
            repeat,
            attempt: Rc::new(()),
            busy: false,
            review: None,
        }
    }
    pub fn show(&self, t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
        let (heading, explain, action) = match self.mode {
            Mode::Backup(_) => (
                "Back up all vaults",
                concat!(
                    "Choose a separate passphrase of at least 12 characters. Anyone with the file and that passphrase can read every item without this device. ",
                    env!("PRODUCT_TITLE"),
                    " can’t recover a lost passphrase."
                ),
                "Save encrypted backup",
            ),
            Mode::Restore(_) => (
                "Restore from backup",
                concat!(
                    "Check the contents first. ",
                    env!("PRODUCT_TITLE"),
                    " keeps your current items and lock settings. Conflicting and invalid items will be skipped."
                ),
                "Check backup",
            ),
            Mode::Rotate => (
                "Change vault passphrase",
                "Use at least 12 characters. This changes every vault in this profile. Existing backups keep their own passphrases. Your device protection stays the same.",
                "Change passphrase",
            ),
        };
        let mut card = panel(t)
            .child(line().child(woven_ui::settings::heading(heading)).child(
                button("vault-transfer-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.change(cx, |s, _| {
                            s.clear();
                            Ok(())
                        })
                    },
                )),
            ))
            .child(note(t, explain));
        if let Mode::Backup(path) | Mode::Restore(path) = &self.mode {
            card = card.child(note(t, path.to_string_lossy().to_string()).truncate());
        }
        if let Some((_, preview, _)) = &self.review {
            return card
                .child(title(format!(
                    "{} new items · {} new vaults",
                    preview.added, preview.groups
                )))
                .child(note(
                    t,
                    format!(
                        "Skipped {} duplicates, {} conflicts and {} unsupported items.",
                        preview.duplicates, preview.conflicts, preview.invalid
                    ),
                ))
                .child(
                    line().justify_end().child(
                        button("vault-transfer-add", t, "Add to vaults", Weight::Quiet)
                            .disabled(preview.added + preview.groups == 0)
                            .on_press(cx.listener(|me, _, _, cx| me.confirm_restore(cx))),
                    ),
                )
                .into_any_element();
        }
        if self.busy {
            return card
                .child(note(t, "Checking the passphrases and file…"))
                .into_any_element();
        }
        card.child(field(
            t,
            "vault-current",
            "Current vault passphrase",
            &self.current,
        ))
        .child(field(
            t,
            "vault-other",
            if matches!(self.mode, Mode::Rotate) {
                "New vault passphrase"
            } else {
                "Backup passphrase"
            },
            &self.other,
        ))
        .when(!matches!(self.mode, Mode::Restore(_)), |el| {
            el.child(field(
                t,
                "vault-repeat",
                "Repeat new passphrase",
                &self.repeat,
            ))
        })
        .child(
            line().justify_end().child(
                button("vault-transfer-go", t, action, Weight::Quiet)
                    .on_press(cx.listener(|me, _, window, cx| me.prepare_transfer(window, cx))),
            ),
        )
        .into_any_element()
    }
}

impl VaultView {
    pub(super) fn transfers(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        line()
            .flex_wrap()
            .child(
                button("vault-health", t, "Check passwords", Weight::Plain).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.change(cx, |s, _| {
                            s.clear();
                            s.health = Some(health::Review::scan(&s.data));
                            Ok(())
                        })
                    },
                )),
            )
            .child(
                button("vault-backup", t, "Back up…", Weight::Plain)
                    .on_press(cx.listener(|v, _, _, cx| v.pick(true, cx))),
            )
            .child(
                button("vault-restore", t, "Restore…", Weight::Plain)
                    .on_press(cx.listener(|v, _, _, cx| v.pick(false, cx))),
            )
            .child(
                button("vault-rotate", t, "Change passphrase…", Weight::Plain)
                    .on_press(cx.listener(|v, _, _, cx| v.begin(Mode::Rotate, cx))),
            )
            .into_any_element()
    }
    fn begin(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.session.is_none() {
            self.pending = Some(mode);
            cx.notify();
            return;
        }
        self.change(cx, |s, cx| {
            s.clear();
            s.transfer = Some(Dialog::new(mode, cx));
            Ok(())
        });
    }
    fn pick(&mut self, save: bool, cx: &mut Context<Self>) {
        if self.session.is_none() || self.profile(cx).as_ref().ok() != Some(&self.owner) {
            return;
        }
        let mode = move |mut path: PathBuf| {
            if save {
                if path.extension().is_none() {
                    path.set_extension("wovenvault");
                }
                Mode::Backup(path)
            } else {
                Mode::Restore(path)
            }
        };
        if agents::personal::private_test() {
            if !cfg!(feature = "prod")
                && let Some(file) = std::env::var_os("BROWSER_VAULT_FILE")
            {
                self.begin(mode(file.into()), cx);
            }
            return;
        }
        let owner = self.owner.clone();
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let new = save.then(|| {
            cx.prompt_for_new_path(
                &home,
                Some(concat!(env!("PRODUCT_TITLE"), " backup.wovenvault")),
            )
        });
        let existing = (!save).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Check backup".into()),
            })
        });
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
                None
            };
            if let Some(path) = path {
                _ = view.update(cx, |me, cx| {
                    if me.owner == owner && me.profile(cx).as_ref().ok() == Some(&owner) {
                        me.begin(mode(path), cx);
                    }
                });
            }
        })
        .detach();
    }
    fn prepare_transfer(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.change(cx, |s, cx| {
            let version = s.store.version().ok_or(CHANGED)?;
            let d = s.transfer.as_mut().ok_or(CHANGED)?;
            if d.busy
                || d.review.is_some()
                || [&d.current, &d.other, &d.repeat]
                    .iter()
                    .any(|e| e.read(cx).composing())
            {
                return Ok(());
            }
            let current = Secret::new(d.current.read(cx).text().as_bytes().to_vec());
            let other = Secret::new(d.other.read(cx).text().as_bytes().to_vec());
            let matched = matches!(d.mode, Mode::Restore(_))
                || d.repeat.read(cx).text().as_bytes() == other.as_slice();
            for entry in [&d.current, &d.other, &d.repeat] {
                fill(entry, "", window, cx);
            }
            if !matched {
                return Err("The two new passphrases didn’t match.");
            }
            if current.is_empty() || other.is_empty() {
                return Err("Enter both passphrases.");
            }
            d.busy = true;
            let mode = d.mode.clone();
            let attempt = d.attempt.clone();
            let check = version.clone();
            cx.spawn(async move |view, cx| {
                let result = async {
                    let device = if let Some((id, item, binding)) = check.device() {
                        if !cfg!(target_os = "macos") || agents::personal::private_test() {
                            return Err("Unlock this item on the Mac that created it.");
                        }
                        let (user, key) = cx
                            .update(|cx| cx.read_credentials(&item))
                            .await
                            .ok()
                            .flatten()
                            .ok_or("Keychain didn’t unlock this file.")?;
                        let key = Secret::new(key);
                        if user != binding {
                            return Err("This key belongs to a different profile.");
                        }
                        Some((id, key))
                    } else {
                        None
                    };
                    cx.background_spawn(async move {
                        portable::prepare(check, mode, current, other, device)
                    })
                    .await
                }
                .await;
                _ = view.update(cx, |me, cx| {
                    if !me
                        .session
                        .as_ref()
                        .and_then(|s| s.transfer.as_ref())
                        .is_some_and(|d| Rc::ptr_eq(&attempt, &d.attempt))
                    {
                        return;
                    }
                    me.change(cx, |s, _| {
                        let d = s.transfer.as_mut().ok_or(CHANGED)?;
                        d.busy = false;
                        let ready = result?;
                        if s.store.version().as_ref() != Some(&version) || !version.current() {
                            return Err(CHANGED);
                        }
                        match ready {
                            Prepared::Backup { path, bytes } => {
                                portable::write(&path, &bytes)?;
                                s.clear();
                                s.status =
                                    Some("Encrypted backup saved. Keep its passphrase separately.");
                            }
                            Prepared::Restore(preview) => {
                                d.review = Some((Instant::now(), preview, version))
                            }
                            Prepared::Rotate(mut store) => {
                                store.save(&s.data)?;
                                s.store = store;
                                s.clear();
                                s.status = Some("Vault passphrase changed on this device.");
                            }
                        }
                        Ok(())
                    })
                });
            })
            .detach();
            Ok(())
        });
    }
    fn confirm_restore(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |s, _| {
            let (time, preview, version) = s
                .transfer
                .as_mut()
                .and_then(|d| d.review.take())
                .ok_or(CHANGED)?;
            if time.elapsed() >= Duration::from_secs(120) {
                return Err("Review expired. Check the backup again.");
            }
            if s.store.version() != Some(version) {
                return Err(CHANGED);
            }
            if preview.added + preview.groups == 0 {
                return Err("There’s nothing new to restore.");
            }
            s.store.save(&preview.data)?;
            s.data = preview.data;
            s.clear();
            s.status = Some("Restored new items and vaults. Existing items were kept.");
            Ok(())
        });
    }
}
