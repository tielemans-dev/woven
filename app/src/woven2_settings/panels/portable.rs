use super::*;
use crate::agents::personal::{
    portable::{self as model, Outcome, Outgoing, Plan, Undo},
    private_test,
};
use crate::local_store::Secret;
use gpui::{PathPromptOptions, Task};
use std::{path::PathBuf, rc::Rc};

const EXPIRED: &str = "The review expired. Check the file again to continue.";

enum Step {
    Idle,
    Save { path: PathBuf, out: Outgoing },
    Open(PathBuf),
    Busy,
    Review(Plan),
    Applied(Undo),
}

pub(super) struct Portable {
    step: Step,
    secret: Entity<TextInput>,
    repeat: Entity<TextInput>,
    attempt: Rc<()>,
    epoch: Option<u64>,
    status: Option<&'static str>,
    error: Option<&'static str>,
    expiry: Option<Task<()>>,
}

fn secure(cx: &mut App, label: &'static str) -> Entity<TextInput> {
    cx.new(|cx| TextInput::new(label, cx).spoken(label).secure(true))
}

impl Portable {
    pub fn new(cx: &mut App) -> Self {
        Self {
            step: Step::Idle,
            secret: secure(cx, "Transfer passphrase"),
            repeat: secure(cx, "Repeat passphrase"),
            attempt: Rc::new(()),
            epoch: None,
            status: None,
            error: None,
            expiry: None,
        }
    }
    fn open(&self) -> bool {
        !matches!(self.step, Step::Idle)
    }
}

fn epoch(cx: &App) -> Option<u64> {
    agents::global(cx).map(|a| a.read(cx).model_transfer_epoch())
}

impl Models {
    fn reset_portable(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.portable;
        p.step = Step::Idle;
        p.attempt = Rc::new(());
        p.epoch = None;
        p.status = None;
        p.error = None;
        p.expiry = None;
        p.secret = secure(cx, "Transfer passphrase");
        p.repeat = secure(cx, "Repeat passphrase");
        cx.notify();
    }
    fn current(&self, attempt: &Rc<()>, cx: &App) -> bool {
        Rc::ptr_eq(&self.portable.attempt, attempt)
            && self.portable.epoch.is_some()
            && self.portable.epoch == epoch(cx)
    }
    pub(in crate::woven2_settings) fn close_portable(
        &mut self,
        leaving: bool,
        cx: &mut Context<Self>,
    ) {
        if self.portable.open() || (leaving && self.portable.epoch.is_some()) {
            self.reset_portable(cx);
        }
    }
    fn pick_models_file(&mut self, save: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else { return };
        if save && let Err(e) = a.read(cx).model_outgoing() {
            self.portable.error = Some(e);
            self.portable.status = None;
            cx.notify();
            return;
        }
        self.reset_portable(cx);
        self.portable.epoch = epoch(cx);
        let attempt = self.portable.attempt.clone();
        let finish = move |me: &mut Self, mut path: PathBuf, cx: &mut Context<Self>| {
            if !me.current(&attempt, cx) || me.portable.open() {
                return;
            }
            if !save {
                me.portable.step = Step::Open(path);
                cx.notify();
                return;
            }
            if path.extension().is_none() {
                path.set_extension(model::EXTENSION);
            }
            match agents::global(cx)
                .ok_or(model::CHANGED)
                .and_then(|a| a.read(cx).model_outgoing())
            {
                Ok(out) => me.portable.step = Step::Save { path, out },
                Err(e) => me.portable.error = Some(e),
            }
            cx.notify();
        };
        if private_test() {
            match std::env::var_os("BROWSER_MODEL_TRANSFER_FILE")
                .filter(|_| !cfg!(feature = "prod"))
            {
                Some(file) => finish(self, file.into(), cx),
                None => {
                    self.portable.error =
                        Some("The system file dialog is disabled in this test session.");
                    cx.notify();
                }
            }
            return;
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let new = save.then(|| {
            cx.prompt_for_new_path(
                &home,
                Some(concat!(env!("PRODUCT_TITLE"), " models.wovenmodels")),
            )
        });
        let existing = (!save).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Check file".into()),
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
                _ = view.update(cx, |me, cx| finish(me, path, cx));
            }
        })
        .detach();
    }
    fn save_models_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.portable;
        p.error = None;
        if !matches!(p.step, Step::Save { .. }) {
            return;
        }
        if p.secret.read(cx).composing() || p.repeat.read(cx).composing() {
            return;
        }
        let pass = Secret::new(p.secret.read(cx).text().as_bytes().to_vec());
        let matched = p.repeat.read(cx).text().as_bytes() == pass.as_slice();
        let (secret, repeat) = (p.secret.clone(), p.repeat.clone());
        fill(&secret, "", window, cx);
        fill(&repeat, "", window, cx);
        let p = &mut self.portable;
        if !matched {
            p.error = Some("The two passphrases didn’t match.");
            cx.notify();
            return;
        }
        let Step::Save { path, out } = std::mem::replace(&mut p.step, Step::Busy) else {
            return;
        };
        let fresh = agents::global(cx).and_then(|a| a.read(cx).model_outgoing().ok());
        if fresh.as_ref() != Some(&out) || !self.current(&self.portable.attempt, cx) {
            self.reset_portable(cx);
            self.portable.error = Some("Your model choices changed. Review the export again.");
            return;
        }
        let attempt = self.portable.attempt.clone();
        cx.spawn(async move|view,cx|{
            let result=cx.background_spawn(async move{model::encrypt(path,out,pass)}).await;
            let valid=view.update(cx,|me,cx|{
                if !me.current(&attempt,cx) || !matches!(me.portable.step,Step::Busy){return false;}
                if agents::global(cx).and_then(|a|a.read(cx).model_outgoing().ok())!=fresh {
                    me.reset_portable(cx);
                    me.portable.error=Some("Your model choices changed. Review the export again.");
                    return false;
                }
                true
            }).unwrap_or(false);
            if !valid{return;}
            let result=cx.background_spawn(async move{result?.write()}).await;
            _=view.update(cx,|me,cx|{
                if !me.current(&attempt,cx){return;}
                let p=&mut me.portable;
                p.step=Step::Idle;
                p.status=None;
                p.error=None;
                match result{
                    Ok(())=>p.status=Some("Saved a new encrypted file. Import it on your other device. Nothing syncs automatically."),
                    Err(e)=>p.error=Some(e),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    fn check_models_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.portable;
        p.error = None;
        let Step::Open(path) = &p.step else { return };
        if p.secret.read(cx).composing() {
            return;
        }
        let pass = Secret::new(p.secret.read(cx).text().as_bytes().to_vec());
        let path = path.clone();
        let secret = p.secret.clone();
        p.step = Step::Busy;
        fill(&secret, "", window, cx);
        let attempt = self.portable.attempt.clone();
        cx.spawn(async move |view, cx| {
            let opened = cx
                .background_spawn(async move { model::open(path, pass) })
                .await;
            _ = view.update(cx, |me, cx| {
                if !me.current(&attempt, cx) || !matches!(me.portable.step, Step::Busy) {
                    return;
                }
                let plan = opened.and_then(|bundle| {
                    agents::global(cx)
                        .ok_or(model::CHANGED)?
                        .read(cx)
                        .model_incoming(&bundle)
                });
                match plan {
                    Ok(plan) => {
                        me.portable.step = Step::Review(plan);
                        let attempt = attempt.clone();
                        me.portable.expiry = Some(cx.spawn(async move |view, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_secs(120))
                                .await;
                            _ = view.update(cx, |me, cx| {
                                if me.current(&attempt, cx)
                                    && matches!(me.portable.step, Step::Review(_))
                                {
                                    me.reset_portable(cx);
                                    me.portable.error = Some(EXPIRED);
                                }
                            });
                        }));
                    }
                    Err(e) => {
                        me.portable.step = Step::Idle;
                        me.portable.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn apply_models_file(&mut self, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else { return };
        let attempt = self.portable.attempt.clone();
        let Step::Review(plan) = &self.portable.step else {
            return;
        };
        let result = if self.current(&attempt, cx) {
            a.update(cx, |a, cx| a.apply_model_plan(plan, cx))
        } else {
            Err(model::CHANGED)
        };
        match result {
            Ok(undo) => {
                let p = &mut self.portable;
                p.step = Step::Applied(undo);
                p.expiry = None;
                p.error = None;
                p.status = Some("Applied. Undo stays available until you leave Models.");
            }
            Err(e) => {
                self.reset_portable(cx);
                self.portable.error = Some(e);
            }
        }
        cx.notify();
    }
    fn undo_models_file(&mut self, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else { return };
        let attempt = self.portable.attempt.clone();
        let Step::Applied(undo) = &self.portable.step else {
            return;
        };
        let result = if self.current(&attempt, cx) {
            a.update(cx, |a, cx| a.undo_model_plan(undo, cx))
        } else {
            Err(model::CHANGED)
        };
        self.reset_portable(cx);
        match result {
            Ok(()) => self.portable.status = Some("Restored your previous model choices."),
            Err(e) => self.portable.error = Some(e),
        }
    }

    pub(super) fn portable_section(
        &mut self,
        t: &'static Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.portable.open() && self.portable.epoch != epoch(cx) {
            self.reset_portable(cx);
        }
        let p = &self.portable;
        let mut card = if p.open() { panel(t) } else { list_block(t) }
            .children(p.status.map(|s| note(t, s)))
            .children(p.error.map(|e| note(t, e)));
        let cancel = || {
            button("models-transfer-cancel", t, "Cancel", Weight::Plain)
                .on_press(cx.listener(|me, _, _, cx| me.reset_portable(cx)))
        };
        match &p.step {
            Step::Idle => {
                card=card.child(line().child(div().flex_1().min_w_0().child(title("Move model choices"))
                    .child(note(t,"An encrypted file with provider and model names only. Set up connections separately.")))
                    .child(button("models-transfer-import",t,"Check file…",Weight::Quiet).on_press(cx.listener(|me,_,window,cx|me.pick_models_file(false,window,cx))))
                    .child(button("models-transfer-export",t,"Export…",Weight::Quiet).on_press(cx.listener(|me,_,window,cx|me.pick_models_file(true,window,cx)))));
            }
            Step::Save { path, out } => {
                card = card.child(title("This file will include"));
                for (role, provider, id) in &out.included {
                    card = card.child(note(t, format!("{} · {provider} · {id}", role.name())));
                }
                for (role, why) in &out.skipped {
                    card = card.child(note(t, format!("{} · not included · {why}", role.name())));
                }
                card=card.child(note(t,path.to_string_lossy().to_string()).truncate())
                    .child(note(t,"Use at least 12 characters. Anyone with this file and passphrase can see these model names. There’s no recovery. Existing files are never replaced."))
                    .child(field(t,"models-transfer-secret","Transfer passphrase",&p.secret))
                    .child(field(t,"models-transfer-repeat","Repeat passphrase",&p.repeat))
                    .child(line().justify_end().child(cancel()).child(button("models-transfer-save",t,"Save encrypted file",Weight::Quiet)
                        .on_press(cx.listener(|me,_,window,cx|me.save_models_file(window,cx)))));
            }
            Step::Open(path) => {
                card = card
                    .child(note(t, path.to_string_lossy().to_string()).truncate())
                    .child(field(
                        t,
                        "models-transfer-secret",
                        "Transfer passphrase",
                        &p.secret,
                    ))
                    .child(line().justify_end().child(cancel()).child(
                        button("models-transfer-check", t, "Check file", Weight::Quiet).on_press(
                            cx.listener(|me, _, window, cx| me.check_models_file(window, cx)),
                        ),
                    ));
            }
            Step::Busy => {
                card = card.child(note(
                    t,
                    "Working on the encrypted file… This takes a few seconds.",
                ))
            }
            Step::Review(plan) => {
                card = card.child(title("Review changes"));
                for (i, row) in plan.rows.iter().enumerate() {
                    let change = matches!(row.outcome, Outcome::Change { .. });
                    card = card.child(
                        div()
                            .id(("models-transfer-row", i))
                            .relative()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .children(woven_ui::probe::track(
                                SharedString::from(format!(
                                    "models-transfer-row-{}",
                                    row.role.name().to_lowercase()
                                )),
                                row.outcome.note(),
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(change, |el| el.font_weight(FontWeight::SEMIBOLD))
                                    .child(format!(
                                        "{} · {} · {}",
                                        row.role.name(),
                                        row.provider,
                                        row.model
                                    )),
                            )
                            .child(note(t, row.outcome.note())),
                    );
                }
                let n = plan.changes();
                card=card.child(note(t,"Apply changes only for the models shown as available here. Connections and sign-ins stay the same. Review expires in two minutes."))
                    .child(line().justify_end().child(cancel()).child(button("models-transfer-apply",t,match n{0=>"Nothing to apply".into(),1=>"Apply 1 change".into(),n=>format!("Apply {n} changes")},Weight::Quiet)
                        .disabled(n==0).on_press(cx.listener(|me,_,_,cx|me.apply_models_file(cx)))));
            }
            Step::Applied(_) => {
                card = card.child(
                    line()
                        .justify_end()
                        .child(
                            button("models-transfer-undo", t, "Undo", Weight::Plain)
                                .on_press(cx.listener(|me, _, _, cx| me.undo_models_file(cx))),
                        )
                        .child(
                            button("models-transfer-done", t, "Done", Weight::Quiet).on_press(
                                cx.listener(|me, _, _, cx| {
                                    me.reset_portable(cx);
                                    me.portable.status = None;
                                }),
                            ),
                        ),
                );
            }
        }
        card.into_any_element()
    }
}
