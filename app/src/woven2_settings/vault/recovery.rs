use super::*;
use crate::local_store::Secret;
use std::path::PathBuf;

pub(super) struct Check {
    path: PathBuf,
    pass: Entity<TextInput>,
    result: Option<Result<portable::Counts, Error>>,
    job: Option<Task<()>>,
    _expiry: Task<()>,
}

impl Check {
    pub(super) fn view(&self, t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
        let done = matches!(self.result, Some(Ok(_)));
        let mut card = panel(t)
            .child(
                line().child(title("Verify a backup offline")).child(
                    button(
                        "vault-check-cancel",
                        t,
                        if done { "Done" } else { "Cancel" },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
                ),
            )
            .child(
                note(
                    t,
                    self.path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                )
                .truncate(),
            );
        if let Some(Ok(counts)) = &self.result {
            return card.child(title("Backup verified"))
                .child(note(t,format!("Vaults · {}    Items · {}    Attachments · {}",
                    counts.vaults,counts.items,counts.attachments)))
                .child(note(t,"Nothing was imported. To restore, create or unlock your local vault and choose Restore. Keep the original file until you’ve checked the restored items."))
                .into_any_element();
        }
        if self.job.is_some() {
            return card
                .child(note(t, "Checking the file and passphrase…"))
                .into_any_element();
        }
        if let Some(Err(error)) = self.result {
            card = card.child(note(t, error));
        }
        card.child(note(t,"Check the encrypted file without opening a local vault. Only item counts are shown. A lost passphrase can’t be recovered."))
            .child(field(t,"vault-check-pass","Backup passphrase",&self.pass))
            .child(line().justify_end().child(
                button("vault-check-file",t,"Verify backup",Weight::Quiet)
                    .on_press(cx.listener(|me,_,window,cx|me.check_backup(window,cx)))))
            .into_any_element()
    }
}

impl VaultView {
    pub(super) fn pick_backup_check(&mut self, cx: &mut Context<Self>) {
        if self.session.is_some() || self.profile(cx).as_ref().ok() != Some(&self.owner) {
            return;
        }
        self.close(cx);
        if agents::personal::private_test() {
            if !cfg!(feature = "prod")
                && let Some(file) = std::env::var_os("BROWSER_VAULT_FILE")
            {
                self.start_backup_check(file.into(), cx);
            }
            return;
        }
        let owner = self.owner.clone();
        let attempt = self.lock.attempt();
        let file = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Verify backup".into()),
        });
        cx.spawn(async move |view, cx| {
            let Some(path) = file
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|v| v.into_iter().next())
            else {
                return;
            };
            _ = view.update(cx, |v, cx| {
                if v.session.is_none()
                    && v.verification.is_none()
                    && attempt.ptr_eq(&v.lock.attempt())
                    && v.owner == owner
                    && v.profile(cx).as_ref() == Ok(&owner)
                {
                    v.start_backup_check(path, cx);
                }
            });
        })
        .detach();
    }

    fn start_backup_check(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let pass = cx.new(|cx| {
            TextInput::new("Backup passphrase", cx)
                .spoken("Backup passphrase")
                .secure(true)
        });
        let expiry = cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(120))
                .await;
            _ = view.update(cx, |v, cx| v.close(cx));
        });
        self.verification = Some(Check {
            path,
            pass,
            job: None,
            result: None,
            _expiry: expiry,
        });
        cx.notify();
    }

    fn check_backup(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.profile(cx).as_ref().ok() != Some(&self.owner) {
            self.close(cx);
            return;
        }
        let Some(check) = self.verification.as_mut() else {
            return;
        };
        if check.job.is_some()
            || matches!(check.result, Some(Ok(_)))
            || check.pass.read(cx).composing()
        {
            return;
        }
        let pass = Secret::new(check.pass.read(cx).text().as_bytes().to_vec());
        fill(&check.pass, "", window, cx);
        if pass.is_empty() {
            check.result = Some(Err("Enter the backup passphrase."));
            cx.notify();
            return;
        }
        let path = check.path.clone();
        let request = check.pass.entity_id();
        check.job = Some(cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { portable::verify_backup(path, pass) })
                .await;
            _ = view.update(cx, |v, cx| {
                if v.profile(cx).as_ref().ok() != Some(&v.owner) {
                    v.close(cx);
                    return;
                }
                if let Some(check) = v
                    .verification
                    .as_mut()
                    .filter(|c| c.pass.entity_id() == request)
                {
                    check.job = None;
                    check.result = Some(result);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
}
