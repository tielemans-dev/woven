use super::*;
use crate::agents::library::knowledge::{
    Done, Report, Step,
    git::{Commit, Incoming, Outgoing, Status, describe},
    write::Base,
};

enum Flow {
    Opening {
        source: Source,
        pick: Pick,
        before: String,
    },
    Edit {
        source: Source,
        pick: Pick,
        base: Base,
        before: String,
    },
    Save {
        source: Source,
        pick: Pick,
        base: Base,
        before: String,
        text: String,
    },
    Commit {
        source: Source,
        name: String,
        plan: Option<Commit>,
    },
    Update {
        source: Source,
        plan: Option<Incoming>,
    },
    Push {
        source: Source,
        plan: Option<Outgoing>,
    },
}
impl Flow {
    fn loading(&self) -> bool {
        matches!(
            self,
            Self::Opening { .. }
                | Self::Commit { plan: None, .. }
                | Self::Update { plan: None, .. }
                | Self::Push { plan: None, .. }
        )
    }
}

pub(super) struct Panel {
    body: Entity<TextInput>,
    message: Entity<TextInput>,
    flow: Option<Flow>,
    pub(super) working: bool,
    done: Option<(String, &'static str)>,
}
impl Panel {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        let body = cx.new(|cx| {
            TextInput::new("Write in Markdown", cx)
                .spoken("Note text")
                .multi_line(14)
                .with_history()
        });
        Self {
            body,
            message: input(cx, "Commit message", "Describe this change in one line"),
            flow: None,
            working: false,
            done: None,
        }
    }
    fn message_for(&self, source: &Source) -> Option<&'static str> {
        self.done
            .as_ref()
            .filter(|(id, _)| id == &source.id)
            .map(|(_, m)| *m)
    }
    pub(super) fn refreshing(&self, agents: &Agents, space: u64, pick: &Pick) -> bool {
        agents.memories_on(space)
            && agents.note_sources(space).iter().any(|s| {
                s.enabled
                    && s.git
                    && self.message_for(s).is_some()
                    && pick.id.starts_with(&format!("linked-{}-", s.id))
                    && agents.source_report(space, &s.id).is_none()
            })
    }
    pub fn reset(&mut self) {
        self.flow = None;
        self.working = false;
        self.done = None;
    }
}

fn counts(st: &Status) -> String {
    let changed = st.pending.iter().filter(|p| !p.untracked).count();
    let new = st.pending.iter().filter(|p| p.untracked).count();
    let mut parts = Vec::new();
    if changed > 0 {
        parts.push(format!("{changed} changed"));
    }
    if new > 0 {
        parts.push(format!("{new} new"));
    }
    if st.ahead > 0 {
        parts.push(format!("{} to push", st.ahead));
    }
    if st.behind > 0 {
        parts.push(format!("{} to bring in", st.behind));
    }
    if parts.is_empty() {
        "No pending changes".into()
    } else {
        parts.join(" · ")
    }
}
fn diff_box(t: &Theme, before: &str, after: &str) -> AnyElement {
    div()
        .id("linked-changes")
        .w_full()
        .min_w_0()
        .flex_none()
        .bg(rgba(t.page))
        .rounded(px(radius::CONTROL))
        .p(px(9.))
        .max_h(px(220.))
        .overflow_y_scroll()
        .child(note(t, patch(before, after)))
        .into_any_element()
}
fn list(t: &Theme, lines: &[String]) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .children(lines.iter().map(|l| note(t, l.clone())))
}

impl LibraryView {
    fn git_step(&mut self, step: Step, cx: &mut Context<Self>) {
        let (Some(a), Some(owner)) = (agents::global(cx), self.owner.clone()) else {
            return;
        };
        if self.linked.git.working {
            return;
        }
        self.linked.git.working = true;
        self.linked.git.done = None;
        self.error = None;
        let space = self.space(cx);
        let generation = self.linked.generation;
        let id = step.source().id.clone();
        let task = a.update(cx, |agents, cx| agents.linked_git(space, &owner, step, cx));
        cx.spawn(async move |view, cx| {
            let result = task.await;
            _ = view.update(cx, |me, cx| {
                if me.linked.generation != generation {
                    return;
                }
                me.linked.git.working = false;
                if me.owner.as_ref() != Some(&owner)
                    || a.read(cx).library_profile(me.space(cx)).as_ref() != Ok(&owner)
                {
                    me.linked.git.reset();
                    me.error = Some(
                        "The active profile changed. Open the source in its original profile.",
                    );
                    cx.notify();
                    return;
                }
                match result {
                    Ok(done) => me.git_done(id, done, cx),
                    Err(e) => {
                        if me.linked.git.flow.as_ref().is_some_and(Flow::loading) {
                            me.linked.git.flow = None;
                        }
                        me.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn git_done(&mut self, id: String, done: Done, cx: &mut Context<Self>) {
        let flow = self.linked.git.flow.take();
        self.linked.git.flow = match (done, flow) {
            (
                Done::Opened(base, text),
                Some(Flow::Opening {
                    source,
                    pick,
                    before,
                }),
            ) if text == before => Some(Flow::Edit {
                source,
                pick,
                base,
                before,
            }),
            (Done::Opened(..), _) => {
                self.error =
                    Some("This note changed while it was opening. Check it again before editing.");
                None
            }
            (Done::Saved(pick), _) => {
                self.go(Page::Linked(Some(pick)), cx);
                self.linked.git.done =
                    Some((id, "Saved to the file. Review a commit when you’re ready."));
                None
            }
            (Done::Commit(plan), Some(Flow::Commit { source, name, .. })) => Some(Flow::Commit {
                source,
                name,
                plan: Some(plan),
            }),
            (Done::Committed, _) => {
                self.linked.git.done = Some((
                    id,
                    "Committed this note. Push from Linked notes when you’re ready.",
                ));
                None
            }
            (Done::Fetched, _) => {
                self.linked.git.done = Some((id, "Checked the remote."));
                None
            }
            (Done::Incoming(plan), Some(Flow::Update { source, .. })) => Some(Flow::Update {
                source,
                plan: Some(plan),
            }),
            (Done::Updated, _) => {
                self.linked.git.done = Some((id, "Brought in the remote changes."));
                None
            }
            (Done::Outgoing(plan), Some(Flow::Push { source, .. })) => Some(Flow::Push {
                source,
                plan: Some(plan),
            }),
            (Done::Pushed, _) => {
                self.linked.git.done = Some((id, "Pushed to the remote."));
                None
            }
            _ => None,
        };
    }
    fn edit_note(
        &mut self,
        source: Source,
        pick: Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.linked.git.working {
            return;
        }
        let Some(a) = agents::global(cx) else {
            return;
        };
        let Ok(before) = a
            .read(cx)
            .material(self.space(cx), &pick)
            .map(str::to_owned)
        else {
            return;
        };
        fill(&self.linked.git.body, &before, window, cx);
        window.focus(&self.linked.git.body.focus_handle(cx), cx);
        self.linked.git.flow = Some(Flow::Opening {
            source: source.clone(),
            pick: pick.clone(),
            before,
        });
        self.git_step(Step::Open(source, pick), cx);
    }
    fn review_save(&mut self, cx: &mut Context<Self>) {
        if self.linked.git.body.read(cx).composing() {
            return;
        }
        let text = self.linked.git.body.read(cx).text().to_owned();
        if let Some(Flow::Edit {
            source,
            pick,
            base,
            before,
        }) = self.linked.git.flow.take()
        {
            self.linked.git.flow = Some(Flow::Save {
                source,
                pick,
                base,
                before,
                text,
            });
        }
        self.error = None;
        cx.notify();
    }
    fn keep_editing(&mut self, cx: &mut Context<Self>) {
        if let Some(Flow::Save {
            source,
            pick,
            base,
            before,
            ..
        }) = self.linked.git.flow.take()
        {
            self.linked.git.flow = Some(Flow::Edit {
                source,
                pick,
                base,
                before,
            });
        }
        cx.notify();
    }
    fn review_commit(
        &mut self,
        source: Source,
        pick: Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.linked.git.working {
            return;
        }
        let name = pick.name.rsplit('/').next().unwrap_or_default().to_owned();
        fill(
            &self.linked.git.message,
            &format!("Update {name}"),
            window,
            cx,
        );
        self.linked.git.flow = Some(Flow::Commit {
            source: source.clone(),
            name,
            plan: None,
        });
        self.git_step(Step::PlanCommit(source, pick), cx);
    }
    fn plan(&mut self, flow: Flow, step: Step, cx: &mut Context<Self>) {
        if self.linked.git.working {
            return;
        }
        self.linked.git.flow = Some(flow);
        self.git_step(step, cx);
    }
    fn cancel_git(&mut self, cx: &mut Context<Self>) {
        if self.linked.git.working {
            return;
        }
        self.linked.git.flow = None;
        self.error = None;
        cx.notify();
    }
    fn confirm_git(&mut self, cx: &mut Context<Self>) {
        if self.linked.git.message.read(cx).composing() {
            return;
        }
        let message = self.linked.git.message.read(cx).text().to_owned();
        let step = match &self.linked.git.flow {
            Some(Flow::Save {
                source, base, text, ..
            }) => Step::Save(source.clone(), base.clone(), text.clone()),
            Some(Flow::Commit {
                source,
                plan: Some(plan),
                ..
            }) => Step::Commit(source.clone(), plan.clone(), message),
            Some(Flow::Update {
                source,
                plan: Some(plan),
            }) => Step::Update(source.clone(), plan.clone()),
            Some(Flow::Push {
                source,
                plan: Some(plan),
            }) => Step::Push(source.clone(), plan.clone()),
            _ => return,
        };
        self.git_step(step, cx);
    }

    pub(super) fn git_flow(
        &self,
        t: &'static Theme,
        head: gpui::Div,
        cx: &Context<Self>,
    ) -> Result<AnyElement, gpui::Div> {
        let Some(flow) = self.linked.git.flow.as_ref() else {
            return Err(head);
        };
        let working = self.linked.git.working;
        let cancel = button("linked-git-cancel", t, "Cancel", Weight::Plain)
            .disabled(working)
            .on_press(cx.listener(|me, _, _, cx| me.cancel_git(cx)));
        let confirm = |id: &'static str, label: &'static str| {
            button(id, t, label, Weight::Quiet)
                .disabled(working)
                .on_press(cx.listener(|me, _, _, cx| me.confirm_git(cx)))
        };
        Ok(match flow{
            Flow::Opening{pick,..}=>head.child(title(format!("Edit {}",pick.name))).child(note(t,"Checking the file and repository…")).child(line().child(cancel)),
            Flow::Edit{pick,..}=>head.child(title(format!("Edit {}",pick.name)))
                .child(field(t,"linked-edit-body","Note text",&self.linked.git.body))
                .child(note(t,"Only this file changes, and only after you review it. Agents can’t edit linked notes."))
                .child(line().child(cancel).child(button("linked-edit-review",t,"Review changes",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.review_save(cx))))),
            Flow::Save{pick,before,text,..}=>head.child(title(format!("Save to {}",pick.name))).child(diff_box(t,before,text))
                .child(note(t,concat!(env!("PRODUCT_TITLE"), " checks that the file and the current commit haven’t changed, then replaces only this file. Nothing is committed yet.")))
                .child(line().child(button("linked-edit-back",t,"Keep editing",Weight::Plain).disabled(working).on_press(cx.listener(|me,_,_,cx|me.keep_editing(cx))))
                    .child(confirm("linked-edit-save","Save to file"))),
            Flow::Commit{name,plan:None,..}=>head.child(title(format!("Commit {name}"))).child(note(t,"Comparing with the last commit…")).child(line().child(cancel)),
            Flow::Commit{name,plan:Some(plan),..}=>head.child(title(format!("Commit {name}"))).child(note(t,describe(plan)))
                .child(diff_box(t,&plan.before,&plan.after))
                .child(field(t,"linked-git-message","Commit message",&self.linked.git.message))
                .child(note(t,"Only this note is committed, exactly as shown. Other staged and unstaged work stays as it is. Hooks don’t run and the commit isn’t signed. Nothing is pushed."))
                .child(line().child(cancel).child(confirm("linked-git-commit-confirm","Commit"))),
            Flow::Update{plan:None,..}|Flow::Push{plan:None,..}=>head.child(title("Checking the repository…")).child(line().child(cancel)),
            Flow::Update{plan:Some(plan),..}=>head.child(title(format!("Bring in {} commit{}",plan.count,if plan.count==1{""}else{"s"}))).child(note(t,plan.target.clone()))
                .child(list(t,&plan.commits)).child(title("Files")).child(list(t,&plan.files))
                .child(note(t,concat!("Fast-forward only. ", env!("PRODUCT_TITLE"), " checks the branch, the last fetched commit and the entire folder again before updating.")))
                .child(line().child(cancel).child(confirm("linked-git-update-confirm","Fast-forward"))),
            Flow::Push{plan:Some(plan),..}=>head.child(title(format!("Push {} commit{}",plan.count,if plan.count==1{""}else{"s"}))).child(note(t,plan.target.clone()))
                .child(list(t,&plan.commits))
                .child(note(t,"This sends the reviewed commits to the branch above. Git must be able to connect without a password prompt. Tags stay local."))
                .child(line().child(cancel).child(confirm("linked-git-push-confirm","Push"))),
        }.into_any_element())
    }

    pub(super) fn git_note(
        &self,
        t: &'static Theme,
        agents: &Agents,
        pick: &Pick,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let space = self.space(cx);
        let (source, report) = agents
            .note_sources(space)
            .iter()
            .filter(|s| s.enabled && s.git)
            .find_map(|s| {
                let r = agents.source_report(space, &s.id)?;
                r.relative(s, pick).map(|_| (s, r))
            })?;
        let rel = report.relative(source, pick)?;
        let status = match &report.git {
            Some(Ok(st)) => st,
            Some(Err(e)) => return Some(note(t, *e).into_any_element()),
            None => return None,
        };
        let state = match status.note(&rel) {
            Some(p) if p.removed => "Staged for removal",
            Some(p) if p.untracked => "Not committed yet",
            Some(p) if p.staged && p.unstaged => "Staged and changed again",
            Some(_) => "Changed since the last commit",
            None => "No changes reported. Git may ignore this file.",
        };
        let blocked = status.blocker();
        let (edit, commit, s) = (
            (source.clone(), pick.clone()),
            (source.clone(), pick.clone()),
            status
                .note(&rel)
                .is_some_and(|p| !p.removed && !(p.staged && p.unstaged)),
        );
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    line()
                        .child(note(t, format!("Git · {state}")))
                        .child(
                            button("linked-edit", t, "Edit", Weight::Plain)
                                .disabled(blocked.is_some() || self.linked.git.working)
                                .on_press(cx.listener(move |me, _, window, cx| {
                                    me.edit_note(edit.0.clone(), edit.1.clone(), window, cx)
                                })),
                        )
                        .when(s, |el| {
                            el.child(
                                button("linked-git-commit", t, "Review commit…", Weight::Plain)
                                    .disabled(blocked.is_some() || self.linked.git.working)
                                    .on_press(cx.listener(move |me, _, window, cx| {
                                        me.review_commit(
                                            commit.0.clone(),
                                            commit.1.clone(),
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                        }),
                )
                .children(blocked.map(|e| note(t, e)))
                .children(self.linked.git.message_for(source).map(|d| note(t, d)))
                .into_any_element(),
        )
    }

    pub(super) fn git_source(
        &self,
        t: &'static Theme,
        i: usize,
        s: &Source,
        report: Option<&Report>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !s.enabled || s.file || s.letta.is_some() {
            return None;
        }
        let report = report?;
        if !s.git {
            if !report.repo {
                return None;
            }
            let connect = s.clone();
            return Some(
                line()
                    .child(note(t, "This folder is a Git repository."))
                    .child(
                        button(("linked-git-connect", i), t, "Use Git…", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.manage_link(Change::Git(connect.clone(), true), cx)
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        let disconnect = s.clone();
        let mut block = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(4.))
            .border_t_1()
            .border_color(rgba(t.hair));
        let working = self.linked.git.working;
        match &report.git {
            None => block = block.child(note(t, "Git · Checking…")),
            Some(Err(e)) => block = block.child(note(t, format!("Git · {e}"))),
            Some(Ok(st)) => {
                let branch = st.branch.as_deref().unwrap_or("detached");
                let target = st.upstream.as_ref().map_or("no upstream".to_owned(), |u| {
                    format!("{} · {}", u.name, u.shown)
                });
                block = block
                    .child(
                        line()
                            .child(title(format!("Git · {branch}")))
                            .child(note(t, target)),
                    )
                    .child(note(t, counts(st)));
                let shown = st
                    .pending
                    .iter()
                    .take(6)
                    .map(|p| {
                        format!(
                            "{}  {}",
                            if p.untracked {
                                "New"
                            } else if p.staged && !p.unstaged {
                                "Staged"
                            } else {
                                "Changed"
                            },
                            p.path
                        )
                    })
                    .collect::<Vec<_>>();
                block = block
                    .child(list(t, &shown))
                    .when(st.pending.len() > 6, |el| {
                        el.child(note(
                            t,
                            format!(
                                "And {} more. Open a note to edit or commit it.",
                                st.pending.len() - 6
                            ),
                        ))
                    })
                    .children(st.blocker().map(|e| note(t, e)));
                let ready = st.blocker().is_none() && st.upstream.is_some();
                let (fetch, update, push) = (s.clone(), s.clone(), s.clone());
                let expected = st.upstream.clone();
                block=block.child(line().flex_wrap()
                    .when(ready,|el|el.child(button(("linked-git-fetch",i),t,"Check for updates",Weight::Plain).disabled(working)
                        .on_press(cx.listener(move|me,_,_,cx|if let Some(up)=expected.clone(){me.git_step(Step::Fetch(fetch.clone(),up),cx)}))))
                    .when(ready && st.behind>0 && st.ahead==0,|el|el.child(button(("linked-git-update",i),t,"Review update…",Weight::Quiet).disabled(working)
                        .on_press(cx.listener(move|me,_,_,cx|{let s=update.clone();me.plan(Flow::Update{source:s.clone(),plan:None},Step::PlanUpdate(s),cx)}))))
                    .when(ready && st.ahead>0 && st.behind==0,|el|el.child(button(("linked-git-push",i),t,"Review push…",Weight::Quiet).disabled(working)
                        .on_press(cx.listener(move|me,_,_,cx|{let s=push.clone();me.plan(Flow::Push{source:s.clone(),plan:None},Step::PlanPush(s),cx)}))))
                    .when(ready && st.ahead>0 && st.behind>0,|el|el.child(note(t,"Local and remote commits differ. Merge or rebase with Git in Terminal."))));
            }
        }
        Some(
            block
                .child(
                    line().child(
                        button(
                            ("linked-git-disconnect", i),
                            t,
                            "Disconnect Git…",
                            Weight::Plain,
                        )
                        .disabled(working)
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.manage_link(Change::Git(disconnect.clone(), false), cx)
                        })),
                    ),
                )
                .children(
                    self.linked
                        .git
                        .message_for(s)
                        .filter(|_| self.linked.git.flow.is_none())
                        .map(|d| note(t, d)),
                )
                .into_any_element(),
        )
    }
}
