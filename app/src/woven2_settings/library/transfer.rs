use super::*;
use crate::agents::library::transfer::{
    self as model, Category, Choice, Conflict, Outgoing, Preview, Selection,
};
use crate::local_store::Secret;
use std::{path::PathBuf, rc::Rc};

const MOVED: Error = "The profile changed. Nothing was imported or applied.";
type Error = &'static str;

enum Step {
    Setup,
    Save {
        path: PathBuf,
        label: String,
        out: Outgoing,
    },
    Open(PathBuf),
    Busy,
    Review(Preview),
}

pub(super) struct Transfer {
    selection: Selection,
    label: Entity<TextInput>,
    secret: Entity<TextInput>,
    repeat: Entity<TextInput>,
    step: Step,
    attempt: Rc<()>,
    status: Option<&'static str>,
    chunk: usize,
    conflict: usize,
    peek: Option<usize>,
    expiry: Option<gpui::Task<()>>,
}

impl Transfer {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        let secure = |label| {
            move |cx: &mut Context<TextInput>| TextInput::new(label, cx).spoken(label).secure(true)
        };
        Self {
            selection: Selection::default(),
            label: input(cx, "Device name", "Name this device, like Studio Mac"),
            secret: cx.new(secure("Transfer passphrase")),
            repeat: cx.new(secure("Repeat passphrase")),
            step: Step::Setup,
            attempt: Rc::new(()),
            status: None,
            chunk: 0,
            conflict: 0,
            peek: None,
            expiry: None,
        }
    }
}

impl LibraryView {
    pub(super) fn transfer_button(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        button("memory-transfer", t, "Transfer…", Weight::Plain)
            .on_press(cx.listener(|me, _, _, cx| me.go(Page::Transfer, cx)))
            .into_any_element()
    }
    fn guard(&self, cx: &App) -> Option<(Entity<Agents>, u64, String)> {
        let a = agents::global(cx)?;
        let space = self.space(cx);
        let owner = self.owner.clone()?;
        (a.read(cx).library_profile(space).ok()? == owner).then_some((a, space, owner))
    }
    fn finished(&mut self, attempt: &Rc<()>) -> Option<&mut Transfer> {
        self.transfer
            .as_mut()
            .filter(|t| Rc::ptr_eq(&t.attempt, attempt) && matches!(t.step, Step::Busy))
    }
    fn reset_transfer(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(t) = self.transfer.as_mut() {
            let mut fresh = Transfer::new(cx);
            fresh.label = t.label.clone();
            fresh.selection = t.selection;
            *t = fresh;
        }
        cx.notify();
    }
    fn pick_file(&mut self, save: bool, cx: &mut Context<Self>) {
        self.error = None;
        let (Some((a, space, owner)), Some(tr)) = (self.guard(cx), self.transfer.as_mut()) else {
            return;
        };
        tr.status = None;
        if tr.selection == Selection::default() {
            self.error = Some("Choose at least one kind of item to continue.");
            cx.notify();
            return;
        }
        if save {
            if tr.label.read(cx).composing() {
                return;
            }
            let label = tr.label.read(cx).text().to_owned();
            if let Err(e) = a
                .read(cx)
                .library_outgoing(space, &owner, tr.selection, &label)
            {
                self.error = Some(e);
                cx.notify();
                return;
            }
        }
        let attempt = tr.attempt.clone();
        let finish = move |me: &mut Self, mut path: PathBuf, cx: &mut Context<Self>| {
            if me.owner.as_deref() != Some(owner.as_str())
                || me.guard(cx).is_none()
                || !me.transfer.as_ref().is_some_and(|t| {
                    Rc::ptr_eq(&t.attempt, &attempt) && matches!(t.step, Step::Setup)
                })
            {
                return;
            }
            if save {
                if path.extension().is_none() {
                    path.set_extension(model::EXTENSION);
                }
                me.review_export(path, cx);
            } else if let Some(t) = me.transfer.as_mut() {
                t.step = Step::Open(path);
                cx.notify();
            }
        };
        if agents::personal::private_test() {
            match std::env::var_os("BROWSER_LIBRARY_TRANSFER_FILE")
                .filter(|_| !cfg!(feature = "prod"))
            {
                Some(file) => finish(self, file.into(), cx),
                None => {
                    self.error = Some("The system file dialog is disabled in this test session.");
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
                Some(concat!(env!("PRODUCT_TITLE"), " library.wovenlibrary")),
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
    fn review_export(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let (Some((a, space, owner)), Some(tr)) = (self.guard(cx), self.transfer.as_mut()) else {
            return;
        };
        let label = tr.label.read(cx).text().to_owned();
        match a
            .read(cx)
            .library_outgoing(space, &owner, tr.selection, &label)
        {
            Ok(out) => tr.step = Step::Save { path, label, out },
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
    fn save_export(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.error = None;
        let (Some((a, space, owner)), Some(tr)) = (self.guard(cx), self.transfer.as_mut()) else {
            return;
        };
        let Step::Save { path, label, out } = &tr.step else {
            return;
        };
        if tr.secret.read(cx).composing() || tr.repeat.read(cx).composing() {
            return;
        }
        let pass = Secret::new(tr.secret.read(cx).text().as_bytes().to_vec());
        let matched = tr.repeat.read(cx).text().as_bytes() == pass.as_slice();
        fill(&tr.secret, "", window, cx);
        fill(&tr.repeat, "", window, cx);
        if !matched {
            self.error = Some("The two passphrases didn’t match.");
            cx.notify();
            return;
        }
        if a.read(cx)
            .library_outgoing(space, &owner, tr.selection, label)
            .as_ref()
            != Ok(out)
        {
            tr.step = Step::Setup;
            self.error = Some("Your library changed. Review the export again.");
            cx.notify();
            return;
        }
        let (path, out) = (path.clone(), out.clone());
        tr.step = Step::Busy;
        let attempt = tr.attempt.clone();
        cx.spawn(async move|view,cx|{
            let result=cx.background_spawn(async move{model::encrypt(path,out,pass)}).await;
            let valid=view.update(cx,|me,cx|{
                me.guard(cx).is_some_and(|(_,_,p)|p==owner) && me.finished(&attempt).is_some()
            }).unwrap_or(false);
            if !valid{return;}
            let result=cx.background_spawn(async move{result?.write()}).await;
            _=view.update(cx,|me,cx|{
                if !me.guard(cx).is_some_and(|(_,_,p)|p==owner){return;}
                let Some(tr)=me.finished(&attempt)else{return};
                tr.step=Step::Setup;
                match result{
                    Ok(())=>tr.status=Some("Saved a new encrypted file. Copy it to your other device and import it there. Nothing syncs automatically."),
                    Err(e)=>me.error=Some(e),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    fn check_import(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.error = None;
        let (Some(_), Some(tr)) = (self.guard(cx), self.transfer.as_mut()) else {
            return;
        };
        let Step::Open(path) = &tr.step else { return };
        if tr.secret.read(cx).composing() {
            return;
        }
        let pass = Secret::new(tr.secret.read(cx).text().as_bytes().to_vec());
        fill(&tr.secret, "", window, cx);
        let path = path.clone();
        let selection = tr.selection;
        tr.step = Step::Busy;
        let attempt = tr.attempt.clone();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { model::open(path, pass) })
                .await;
            _ = view.update(cx, |me, cx| {
                if me.finished(&attempt).is_none() {
                    return;
                }
                let checked = me.guard(cx).ok_or(MOVED).and_then(|(a, space, owner)| {
                    a.read(cx)
                        .library_incoming(space, &owner, result?, selection)
                });
                let Some(tr) = me.finished(&attempt) else {
                    return;
                };
                match checked {
                    Ok(preview) => {
                        tr.step = Step::Review(preview);
                        tr.expiry = Some(expire(attempt, cx));
                    }
                    Err(e) => {
                        tr.step = Step::Setup;
                        me.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn keep_reviewing(&mut self, cx: &mut Context<Self>) {
        let Some(tr) = self.transfer.as_mut() else {
            return;
        };
        if matches!(tr.step, Step::Review(_)) {
            tr.expiry = Some(expire(tr.attempt.clone(), cx));
        }
    }
    fn add_import(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let (Some((a, space, owner)), Some(tr)) = (self.guard(cx), self.transfer.as_mut()) else {
            return;
        };
        let Step::Review(preview) = &mut tr.step else {
            return;
        };
        let total = preview.added.len();
        match a.update(cx, |a, cx| a.add_incoming(space, &owner, preview, cx)) {
            Ok(n) if n == total => {
                tr.status =
                    Some("Added the new items. Imported skills stay off until you turn them on.")
            }
            Ok(_) => {
                tr.status = Some(
                    "Added some items. Others changed here meanwhile, so check the file again to review them.",
                )
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
    fn settle_import(&mut self, id: &str, choice: Choice, cx: &mut Context<Self>) {
        self.error = None;
        let (Some((a, space, owner)), Some(tr)) = (self.guard(cx), self.transfer.as_mut()) else {
            return;
        };
        let Step::Review(preview) = &mut tr.step else {
            return;
        };
        tr.status = None;
        let fresh = preview
            .conflicts
            .iter()
            .find(|c| c.incoming.id == id)
            .is_some_and(Conflict::is_new);
        self.error = a
            .update(cx, |a, cx| {
                a.settle_incoming(space, &owner, preview, id, choice, cx)
            })
            .err();
        tr.conflict = tr.conflict.min(preview.conflicts.len().saturating_sub(1));
        if self.error.is_none() {
            tr.status = Some(match (choice, fresh) {
                (Choice::Keep, true) => "Not added. This exact item won’t be offered again.",
                (Choice::Incoming, true) => "Added after your review.",
                (Choice::Keep, false) => {
                    "Kept the current version. This exact difference won’t be offered again."
                }
                (Choice::Incoming, false) => "Saved as a new version. Imported skills stay off.",
                (Choice::Copy, _) => "Saved a separate copy. The original is unchanged.",
            });
        }
        self.keep_reviewing(cx);
        cx.notify();
    }

    pub(super) fn transfer_page(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let Some(tr) = &self.transfer else {
            return note(t, "Transfer is closed.").into_any_element();
        };
        let mut card=panel(t).child(line().child(heading("Transfer library"))
                .child(button("transfer-back",t,"‹ Memories",Weight::Plain).disabled(matches!(tr.step,Step::Busy)).on_press(cx.listener(|me,_,_,cx|me.go(Page::List,cx)))))
            .child(note(t,"Move the latest names and text in an encrypted file. Skill triggers, history, routines, linked folders and notes, sign-ins, tools, permissions and chats stay here. Nothing syncs automatically."))
            .children(tr.status.map(|s|note(t,s)));
        let cancel = || {
            button("transfer-cancel", t, "Cancel", Weight::Plain)
                .on_press(cx.listener(|me, _, _, cx| me.reset_transfer(cx)))
        };
        match &tr.step {
            Step::Setup => {
                let sel = tr.selection;
                let toggle = |id: &'static str,
                              name: &'static str,
                              on: bool,
                              flip: fn(&mut Selection)| {
                    line().child(title(name)).child(
                        button(
                            id,
                            t,
                            if on { "Included" } else { "Off" },
                            if on { Weight::Quiet } else { Weight::Plain },
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            if let Some(t) = me.transfer.as_mut() {
                                flip(&mut t.selection);
                                t.status = None;
                            }
                            cx.notify();
                        })),
                    )
                };
                card=card.child(title("Choose what to transfer"))
                    .child(toggle("transfer-memories","Memories",sel.memories,|s|s.memories=!s.memories))
                    .child(toggle("transfer-skills","Personal skills",sel.skills,|s|s.skills=!s.skills))
                    .child(toggle("transfer-projects","Project instructions",sel.projects,|s|s.projects=!s.projects))
                    .child(note(t,"Only each project’s name and instructions. Tasks, routines and anything a project links to stay here."))
                    .child(toggle("transfer-briefing","Private briefing notes",sel.briefing,|s|s.briefing=!s.briefing))
                    .child(note(t,"Include MEMORY.md and USER.md in this file. You review each note before importing it and choose when to share it in Ask."))
                    .child(title("Export"))
                    .child(field(t,"transfer-device","Device name",&tr.label))
                    .child(note(t,"The other device shows this name next to its own version so you can tell them apart."))
                    .child(line().justify_end().child(button("transfer-export",t,"Choose new file…",Weight::Quiet).disabled(sel==Selection::default())
                        .on_press(cx.listener(|me,_,_,cx|me.pick_file(true,cx)))))
                    .child(title("Import"))
                    .child(note(t,"Check a .wovenlibrary file. You review new and different items before anything changes here."))
                    .child(line().justify_end().child(button("transfer-import",t,"Check file…",Weight::Plain).disabled(sel==Selection::default())
                        .on_press(cx.listener(|me,_,_,cx|me.pick_file(false,cx)))));
            }
            Step::Save { path, out, label } => {
                card=card.child(title(format!("{} memories · {} skills · {} projects · {} briefing notes from {label}",out.memories,out.skills,out.projects,out.briefing)))
                    .child(note(t,path.to_string_lossy().to_string()).truncate())
                    .when(out.withheld>0,|el|el.child(note(t,format!("{} items were held back because they’re private briefing notes or may contain keys or passwords.",out.withheld))))
                    .child(note(t,"Use at least 12 characters. Anyone with this file and passphrase can read these items. There’s no recovery. Existing files are never replaced."))
                    .child(field(t,"transfer-secret","Transfer passphrase",&tr.secret))
                    .child(field(t,"transfer-repeat","Repeat passphrase",&tr.repeat))
                    .child(line().justify_end().child(cancel()).child(button("transfer-save",t,"Save encrypted file",Weight::Quiet)
                        .on_press(cx.listener(|me,_,window,cx|me.save_export(window,cx)))));
            }
            Step::Open(path) => {
                card =
                    card.child(note(t, path.to_string_lossy().to_string()).truncate())
                        .child(field(
                            t,
                            "transfer-secret",
                            "Transfer passphrase",
                            &tr.secret,
                        ))
                        .child(line().justify_end().child(cancel()).child(
                            button("transfer-check", t, "Check file", Weight::Quiet).on_press(
                                cx.listener(|me, _, window, cx| me.check_import(window, cx)),
                            ),
                        ));
            }
            Step::Busy => {
                card = card.child(note(
                    t,
                    "Working on the encrypted file… This takes a few seconds.",
                ))
            }
            Step::Review(p) => card = self.review(t, card, p, cx),
        }
        card.into_any_element()
    }
    fn browse_transfer(&mut self, conflict: bool, offset: isize, cx: &mut Context<Self>) {
        let Some(tr) = &mut self.transfer else {
            return;
        };
        let Step::Review(p) = &tr.step else {
            return;
        };
        tr.peek = None;
        if conflict {
            tr.conflict = tr
                .conflict
                .saturating_add_signed(offset)
                .min(p.conflicts.len().saturating_sub(1));
        } else {
            tr.chunk = tr
                .chunk
                .saturating_add_signed(offset)
                .min(p.added.len().saturating_sub(1) / NEW_ITEMS);
        }
        cx.notify();
    }
    fn review(
        &self,
        t: &'static Theme,
        mut card: gpui::Div,
        p: &Preview,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let Some(tr) = self.transfer.as_ref() else {
            return card;
        };
        let device = p.device.clone();
        card=card.child(title(format!("From {device}")))
            .child(note(t,format!("{} new · {} to review · {} already here · {} decided earlier",p.added.len(),p.conflicts.len(),p.same,p.decided)))
            .when(p.excluded+p.refused+p.sensitive>0,|el|el.child(note(t,format!("Skipped · {} not chosen · {} unsupported or changed kind · {} look like keys or passwords",p.excluded,p.refused,p.sensitive))));
        if !p.added.is_empty() {
            let first = tr.chunk * NEW_ITEMS;
            let last = (first + NEW_ITEMS).min(p.added.len());
            card = card.child(
                line()
                    .child(title(format!(
                        "New items · {}–{} of {}",
                        first + 1,
                        last,
                        p.added.len()
                    )))
                    .when(p.added.len() > NEW_ITEMS, |el| {
                        el.child(
                            button("transfer-previous", t, "Previous", Weight::Plain)
                                .disabled(first == 0)
                                .on_press(
                                    cx.listener(|me, _, _, cx| me.browse_transfer(false, -1, cx)),
                                ),
                        )
                        .child(
                            button("transfer-next", t, "Next", Weight::Plain)
                                .disabled(last == p.added.len())
                                .on_press(
                                    cx.listener(|me, _, _, cx| me.browse_transfer(false, 1, cx)),
                                ),
                        )
                    }),
            );
            for (i, r) in p.added.iter().enumerate().skip(first).take(NEW_ITEMS) {
                let open = tr.peek == Some(i);
                card = card.child(
                    line()
                        .child(div().min_w_0().flex_1().child(format!(
                            "{} · {}",
                            r.kind.name(),
                            r.name
                        )))
                        .child(
                            button(
                                ("transfer-inspect", i),
                                t,
                                if open { "Hide" } else { "Preview" },
                                Weight::Plain,
                            )
                            .on_press(cx.listener(
                                move |me, _, _, cx| {
                                    if let Some(tr) = &mut me.transfer {
                                        tr.peek = if tr.peek == Some(i) { None } else { Some(i) };
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                );
                if open {
                    card = card.child(
                        div()
                            .id(("transfer-text", i))
                            .w_full()
                            .min_w_0()
                            .flex_none()
                            .max_h(px(180.))
                            .overflow_y_scroll()
                            .child(note(t, r.body.clone())),
                    );
                }
            }
            card=card.child(line().flex_wrap().child(note(t,"Memories and skills only. Imported skills stay off until you turn them on."))
                .child(button("transfer-add",t,format!("Add all {} new",p.added.len()),Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.add_import(cx)))));
        }
        if let Some(c) = p.conflicts.get(tr.conflict) {
            let i = tr.conflict;
            let here = model::device_label(tr.label.read(cx).text())
                .map_or("This device".to_owned(), |l| format!("This device · {l}"));
            let kind = c.incoming.category().map_or("Item", Category::label);
            let mut diff = if c.is_new() {
                patch("", &c.incoming.body)
            } else {
                patch(&c.local_body, &c.incoming.body)
            };
            if let Some(local) = c.local.as_ref().filter(|l| l.name != c.incoming.name) {
                diff = format!("Name · {} → {}\n{diff}", local.name, c.incoming.name);
            }
            let (name, versions) = match &c.local {
                Some(local) => (
                    local.name.clone(),
                    format!("−  {here}, version {}    +  {device}", local.version),
                ),
                None => (
                    c.incoming.name.clone(),
                    format!("Not on {here} yet    +  {device}"),
                ),
            };
            let decide = |id: &'static str, label: &'static str, choice: Choice| {
                let key = c.incoming.id.clone();
                button(
                    (id, i),
                    t,
                    label,
                    if choice == Choice::Keep {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| me.settle_import(&key, choice, cx)))
            };
            card=card.child(line().child(title(format!("Review {} of {}",i+1,p.conflicts.len())))
                .when(p.conflicts.len()>1,|el|el
                    .child(button("transfer-earlier",t,"Previous",Weight::Plain).disabled(i==0)
                        .on_press(cx.listener(|me,_,_,cx|me.browse_transfer(true,-1,cx))))
                    .child(button("transfer-later",t,"Next",Weight::Plain).disabled(i+1==p.conflicts.len())
                        .on_press(cx.listener(|me,_,_,cx|me.browse_transfer(true,1,cx))))))
                .child(div().min_w_0().child(format!("{kind} · {name}")))
                .child(note(t,versions))
                .child(div().id(gpui::SharedString::from(format!("transfer-diff-{}",c.incoming.id))).w_full().min_w_0().flex_none().bg(rgba(t.page)).rounded(px(radius::CONTROL)).p(px(9.)).max_h(px(190.)).overflow_y_scroll().child(note(t,diff)))
                .when(!c.replace,|el|el.child(note(t,if c.can_copy(){"An archived item or a name conflict prevents replacement. You can save a separate copy."}else{"Resolve the archived note or name conflict before replacing this briefing."})))
                .when(c.incoming.kind==Kind::Skill,|el|el.child(note(t,"Choosing the incoming skill turns it off until you enable it.")))
                .children(match c.incoming.category(){
                    Some(Category::Briefing)=>Some(note(t,"This stays in the profile’s briefing. Choose Use briefing in Ask to share it. A renamed copy would lose its private status.")),
                    Some(Category::Projects)=>Some(note(t,"These instructions are attached when you start a task in this project. No tasks, routines or access come with them.")),
                    _=>None,
                })
                .child(if c.is_new(){
                    line().flex_wrap().child(decide("transfer-skip","Don’t add",Choice::Keep)).child(decide("transfer-incoming","Add this",Choice::Incoming))
                }else{
                    line().flex_wrap().child(decide("transfer-keep","Keep local",Choice::Keep))
                        .when(c.replace,|el|el.child(decide("transfer-incoming","Use incoming",Choice::Incoming)))
                        .when(c.can_copy(),|el|el.child(decide("transfer-copy","Save separate copy",Choice::Copy)))
                });
        }
        let open = !p.added.is_empty() || !p.conflicts.is_empty();
        card.when(open,|el|el.child(note(t,"Closing leaves undecided items unchanged. The preview expires after two minutes without a choice.")))
            .child(line().justify_end().child(button("transfer-done",t,if open{"Close"}else{"Done"},Weight::Plain)
            .on_press(cx.listener(|me,_,_,cx|me.reset_transfer(cx)))))
    }
}

const NEW_ITEMS: usize = 4;
const PREVIEW_LIFE: std::time::Duration = std::time::Duration::from_secs(120);

fn expire(attempt: Rc<()>, cx: &mut Context<LibraryView>) -> gpui::Task<()> {
    cx.spawn(async move |view, cx| {
        cx.background_executor().timer(PREVIEW_LIFE).await;
        _ = view.update(cx, |me, cx| {
            if me.transfer.as_ref().is_some_and(|t| {
                Rc::ptr_eq(&t.attempt, &attempt) && matches!(t.step, Step::Review(_))
            }) {
                me.reset_transfer(cx);
                me.error = Some("The preview expired. Check the file again to keep reviewing.");
            }
        });
    })
}
