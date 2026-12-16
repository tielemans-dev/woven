mod git;
mod stores;
use super::*;
use crate::agents::library::knowledge::{Change, Source};
use std::path::PathBuf;

pub(super) struct Linked {
    path: Entity<TextInput>,
    git: git::Panel,
    service: Option<stores::Form>,
    replacing: Option<Source>,
    adding: bool,
    letta: bool,
    pending: Option<Change>,
    busy: bool,
    generation: u64,
}

impl Linked {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            path: input(
                cx,
                "Notes path",
                "Full path to a file, folder or Obsidian vault",
            ),
            git: git::Panel::new(cx),
            service: None,
            replacing: None,
            adding: false,
            letta: false,
            pending: None,
            busy: false,
            generation: 0,
        }
    }
    pub fn reset(&mut self) {
        self.replacing = None;
        self.adding = false;
        self.letta = false;
        self.pending = None;
        self.busy = false;
        self.git.reset();
        self.service = None;
        self.generation += 1;
    }
}

impl LibraryView {
    fn link_editor(
        &mut self,
        old: Option<Source>,
        letta: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.linked.git.working {
            return;
        }
        self.linked.reset();
        self.linked.adding = true;
        self.error = None;
        self.linked.letta = letta;
        let path = old
            .as_ref()
            .and_then(|s| {
                if letta {
                    s.letta.as_deref()
                } else {
                    s.root.to_str()
                }
            })
            .unwrap_or_default();
        self.linked.path = if letta {
            input(cx, "Letta Code agent ID", "agent-…")
        } else {
            input(
                cx,
                "Notes path",
                "Full path to a file, folder or Obsidian vault",
            )
        };
        fill(&self.linked.path, path, window, cx);
        self.linked.replacing = old;
        window.focus(&self.linked.path.focus_handle(cx), cx);
        cx.notify();
    }
    fn choose_notes(&mut self, browse: bool, cx: &mut Context<Self>) {
        if self.linked.busy || self.linked.path.read(cx).composing() {
            return;
        }
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.space(cx);
        if a.read(cx).library_profile(space).ok() != self.owner {
            return;
        }
        self.linked.busy = true;
        self.error = None;
        let generation = self.linked.generation;
        let letta = self.linked.letta;
        let paths = (browse && !letta).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: true,
                multiple: false,
                prompt: None,
            })
        });
        let manual = PathBuf::from(self.linked.path.read(cx).text().trim());
        cx.spawn(async move |view, cx| {
            let path = if let Some(paths) = paths {
                paths
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|mut p| p.pop())
            } else {
                Some(manual)
            };
            let read = path.and_then(|path| {
                view.update(cx, |me, cx| {
                    if me.linked.generation != generation
                        || a.read(cx).library_profile(me.space(cx)).ok() != me.owner
                    {
                        return None;
                    }
                    Some(if letta {
                        a.read(cx)
                            .inspect_letta(path.to_string_lossy().into_owned(), cx)
                    } else {
                        a.read(cx).inspect_source(path, cx)
                    })
                })
                .ok()
                .flatten()
            });
            let result = if let Some(read) = read {
                Some(read.await)
            } else {
                None
            };
            _ = view.update(cx, |me, cx| {
                if me.linked.generation != generation {
                    return;
                }
                me.linked.busy = false;
                if a.read(cx).library_profile(me.space(cx)).ok() == me.owner {
                    match result {
                        Some(Ok(s)) => {
                            me.linked.pending = Some(Change::Link(me.linked.replacing.clone(), s))
                        }
                        Some(Err(e)) => me.error = Some(e),
                        None => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn manage_link(&mut self, change: Change, cx: &mut Context<Self>) {
        self.error = None;
        if self.linked.git.working {
            return;
        }
        self.linked.pending = Some(change);
        cx.notify();
    }
    fn confirm_link(&mut self, cx: &mut Context<Self>) {
        if self.linked.git.working {
            return;
        }
        let Some(change) = self.linked.pending.take() else {
            return;
        };
        let (Some(a), Some(owner)) = (agents::global(cx), self.owner.as_deref()) else {
            return;
        };
        let space = self.space(cx);
        match a.update(cx, |agents, cx| {
            agents.change_source(space, owner, change, cx)
        }) {
            Ok(()) => self.go(Page::Linked(None), cx),
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }
    fn reindex(&self, id: &str, cx: &mut Context<Self>) {
        if let Some(a) = agents::global(cx) {
            let space = self.space(cx);
            if a.read(cx).library_profile(space).ok() == self.owner {
                a.update(cx, |agents, cx| agents.index_notes(space, Some(id), cx));
            }
        }
    }
    fn linked_results(
        &self,
        t: &'static Theme,
        agents: &Agents,
        query: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut results = div().flex().flex_none().flex_col().min_w_0().gap(px(8.));
        let picks = agents.linked_notes(self.space(cx), query, 25);
        if picks.is_empty() {
            return results
                .child(note(t, "No matching linked notes."))
                .into_any_element();
        }
        let overflow = picks.len() > 24;
        for (i, pick) in picks.into_iter().take(24).enumerate() {
            results = results.child(ruled(t).child(title(pick.name.clone())).child(
                button(("linked-preview", i), t, "Preview", Weight::Plain).on_press(
                    cx.listener(move |me, _, _, cx| me.go(Page::Linked(Some(pick.clone())), cx)),
                ),
            ));
        }
        results
            .when(overflow, |el| {
                el.child(note(
                    t,
                    "Showing the first 24 matches. Narrow your search for more.",
                ))
            })
            .into_any_element()
    }
    pub(super) fn linked_section(
        &self,
        t: &'static Theme,
        agents: &Agents,
        query: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let space = self.space(cx);
        let all = agents.note_sources(space);
        let enabled = all.iter().filter(|s| s.enabled).count();
        let reports = all
            .iter()
            .filter_map(|s| agents.source_report(space, &s.id))
            .collect::<Vec<_>>();
        let stores = agents.note_stores(space);
        let empty = all.is_empty() && stores.is_empty();
        let sessions: Vec<_> = stores
            .iter()
            .map(|s| agents.store_status(space, s))
            .collect();
        let active = sessions
            .iter()
            .filter(|s| s.mode == crate::agents::library::knowledge::stores::Mode::Fresh)
            .count();
        let count = reports.iter().map(|r| r.count()).sum::<usize>()
            + sessions
                .iter()
                .filter(|s| s.mode == crate::agents::library::knowledge::stores::Mode::Fresh)
                .map(|s| s.count)
                .sum::<usize>();
        let label = if empty {
            "Search local files, vaults and memory services.".into()
        } else if enabled > reports.len() {
            "Indexing…".into()
        } else if active < stores.len() || reports.iter().any(|r| r.error.is_some()) {
            format!("{count} notes · Check sources")
        } else {
            format!("{count} notes · {} active", enabled + active)
        };
        let manage = button(
            "library-linked",
            t,
            if empty { "Link notes…" } else { "Manage" },
            Weight::Quiet,
        )
        .on_press(cx.listener(|me, _, _, cx| me.go(Page::Linked(None), cx)));
        list_block(t)
            .child(setting_row(
                t,
                "linked-notes",
                "Linked notes",
                Some(label),
                None,
                Some(manage.into_any_element()),
            ))
            .when(!query.is_empty() && enabled + active > 0, |el| {
                el.child(self.linked_results(t, agents, query, cx))
            })
            .into_any_element()
    }

    pub(super) fn linked_page(
        &self,
        t: &'static Theme,
        agents: &Agents,
        preview: Option<&Pick>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let head = panel(t).child(
            line()
                .child(
                    button("linked-back", t, "‹ Memories", Weight::Plain)
                        .disabled(self.linked.git.working)
                        .on_press(cx.listener(|me, _, _, cx| me.go(Page::List, cx))),
                )
                .child(title("Linked notes")),
        );
        let space = self.space(cx);
        if let Some(form) = self.linked.service.as_ref() {
            return self.service_flow(t, head, agents, form, cx);
        }
        let mut head = match self.git_flow(t, head, cx) {
            Ok(flow) => return flow,
            Err(head) => head,
        };
        if self.linked.git.working {
            return head
                .child(note(t, "Checking the repository…"))
                .into_any_element();
        }
        if let Some(pick) = preview {
            let target = pick.clone();
            head = head.child(
                line().child(title(pick.name.clone())).child(
                    button("linked-close", t, "Done", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.go(Page::Linked(None), cx))),
                ),
            );
            return match agents.material(space,pick){
                Ok(body)=>head.child(note(t,if pick.store_note(){"Review this local snapshot. Check the source again for newer text before sharing."}else{concat!("Review this note before sharing. ", env!("PRODUCT_TITLE"), " checks for changes before sending.")}))
                    .child(div().id("linked-reading").max_h(px(320.)).overflow_y_scroll().child(body.to_owned()))
                    .child(line().child(button("linked-use",t,"Use in Ask",Weight::Quiet)
                        .on_press(cx.listener(move|me,_,_,cx|me.open(Launch{items:vec![target.clone()],..Default::default()},cx)))))
                    .children(self.service_note(t,agents,pick,cx)).children(self.git_note(t,agents,pick,cx)).into_any_element(),
                Err(_) if self.linked.git.refreshing(agents,space,pick)=>head.child(note(t,"Refreshing the index…")).into_any_element(),
                Err(e)=>head.child(note(t,e)).into_any_element()
            };
        }
        let cancel = button("linked-cancel", t, "Cancel", Weight::Plain)
            .on_press(cx.listener(|me, _, _, cx| me.go(Page::Linked(None), cx)));
        if let Some(change) = &self.linked.pending {
            let (source, action, detail) = match change {
                Change::Link(_, s) if s.letta.is_some() => (
                    s,
                    "Link read only",
                    "Search this agent’s Markdown locally. Generated indexes, hidden files and links are skipped. Letta files stay read only, including when the folder uses Git.",
                ),
                Change::Link(None, s) => (
                    s,
                    "Link read only",
                    if s.file {
                        "Read and watch this file for local search."
                    } else {
                        "Read and watch Markdown and text notes inside this folder, including subfolders."
                    },
                ),
                Change::Link(Some(_), s) => (
                    s,
                    "Replace link",
                    "Forget the previous index and use this location instead. Files in both locations stay untouched.",
                ),
                Change::Access(s, true) => (
                    s,
                    "Allow read only",
                    "Resume local indexing. Sharing always requires confirmation.",
                ),
                Change::Access(s, false) => (
                    s,
                    "Set to Never",
                    concat!(
                        "Stop reading this location and clear its search results. ",
                        env!("PRODUCT_TITLE"),
                        " will remember the path."
                    ),
                ),
                Change::Git(s, true) => (
                    s,
                    "Use Git",
                    concat!(
                        env!("PRODUCT_TITLE"),
                        " checks local Git status. You review each edit, commit, update and push separately. Only Check for updates and Push contact the remote. ",
                        env!("PRODUCT_TITLE"),
                        " uses your installed Git without hooks, global filters or password prompts. Tasks have read-only access to the notes you share."
                    ),
                ),
                Change::Git(s, false) => (
                    s,
                    "Disconnect Git",
                    "Stop Git status, editing, commits and pushes for this folder. The repository, its history and your files stay exactly as they are. Local search keeps working.",
                ),
                Change::Detach(s) => (
                    s,
                    "Detach",
                    "Forget this path and clear its search results. The original files and text already shared in tasks will stay intact.",
                ),
            };
            return head.child(title(action)).child(note(t,source.root.display().to_string()))
                .child(note(t,detail)).child(note(t,"Only this profile can search the notes. Each time you share a note in Ask, you choose the file and approve the destination."))
                .child(line().child(cancel).child(button("linked-confirm",t,action,Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.confirm_link(cx))))).into_any_element();
        }
        if self.linked.adding && self.linked.letta {
            return head.child(title("Letta Code"))
                .child(note(t,concat!("Enter one local agent ID to read its Markdown in ~/.letta/agents/<id>/memory. Only that folder is indexed. ", env!("PRODUCT_TITLE"), " can’t write to Letta.")))
                .child(field(t,"linked-letta-id","Agent ID",&self.linked.path))
                .child(line().child(cancel)
                    .child(button("linked-review",t,"Review",Weight::Quiet).disabled(self.linked.busy).on_press(cx.listener(|me,_,_,cx|me.choose_notes(false,cx))))).into_any_element();
        }
        if self.linked.adding {
            return head.child(title(if self.linked.replacing.is_some(){"Locate notes"}else{"Add a source"}))
                .child(note(t,"Choose a folder, an Obsidian vault or a single .md, .markdown or .txt file. Hidden items and links are skipped."))
                .child(field(t,"linked-path","Notes path",&self.linked.path))
                .child(line().child(cancel)
                    .child(button("linked-browse",t,"Browse…",Weight::Plain).disabled(self.linked.busy).on_press(cx.listener(|me,_,_,cx|me.choose_notes(true,cx))))
                    .child(button("linked-review",t,"Review",Weight::Quiet).disabled(self.linked.busy).on_press(cx.listener(|me,_,_,cx|me.choose_notes(false,cx))))).into_any_element();
        }
        let all = agents.note_sources(space);
        head=head.child(note(t,"Search locally. The index lives in memory. Connected Git folders support reviewed edits and updates. You choose which notes to share in Ask."))
            .child(line().flex_wrap().child(button("linked-add",t,"Add source…",Weight::Quiet).on_press(cx.listener(|me,_,window,cx|me.link_editor(None,false,window,cx))))
                .child(button("linked-letta",t,"Letta Code…",Weight::Plain).on_press(cx.listener(|me,_,window,cx|me.link_editor(None,true,window,cx))))
                .when(!all.is_empty(),|el|el.child(button("linked-rebuild",t,"Rebuild",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.reindex("*",cx))))));
        let stores = agents.note_stores(space);
        let mut root = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(14.))
            .child(head.child(self.service_buttons(t, cx)));
        for (i, s) in stores.iter().enumerate() {
            root = root.child(self.service_card(t, agents, i, s, cx));
        }
        for (i, s) in all.iter().enumerate() {
            let report = agents.source_report(space, &s.id);
            let name = if s.letta.is_some() {
                "Letta Code"
            } else if s.file {
                "File"
            } else if report.is_some_and(|r| r.vault) {
                "Obsidian vault"
            } else {
                "Folder"
            };
            let summary = if !s.enabled {
                "Never · Index cleared".to_owned()
            } else if let Some(r) = report {
                if let Some(error) = r.error {
                    format!("{} · {error}", time(r.at))
                } else {
                    format!(
                        "{} indexed · {} skipped · {} · {}",
                        r.count(),
                        r.skipped,
                        time(r.at),
                        if r.watched {
                            "Watching for changes"
                        } else {
                            "Check manually"
                        }
                    )
                }
            } else {
                "Indexing…".into()
            };
            let (id, policy, moved, detach) = (s.id.clone(), s.clone(), s.clone(), s.clone());
            root=root.child(panel(t)
                .child(ruled(t).child(title(s.label())).child(note(t,name)).child(note(t,if !s.enabled{"Disabled"}else if s.git{"Git · Ask first"}else{"Read only · Ask first"})))
                .child(note(t,s.root.display().to_string())).child(note(t,summary))
                .children(self.git_source(t,i,s,report,cx))
                .when(report.is_some_and(|r|r.full),|el|el.child(note(t,"Limit reached. Link a smaller folder. Up to 512 notes, 2 MB, 4,096 entries and 12 levels per source.")))
                .child(line().flex_wrap()
                    .when(s.enabled,|el|el.child(button(("linked-check",i),t,"Check now",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|me.reindex(&id,cx)))))
                    .child(button(("linked-policy",i),t,if s.enabled{"Never…"}else{"Ask first…"},Weight::Plain)
                        .on_press(cx.listener(move|me,_,_,cx|me.manage_link(Change::Access(policy.clone(),!policy.enabled),cx))))
                    .child(button(("linked-repair",i),t,"Locate…",Weight::Plain).on_press(cx.listener(move|me,_,window,cx|me.link_editor(Some(moved.clone()),moved.letta.is_some(),window,cx))))
                    .child(button(("linked-detach",i),t,"Detach…",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|me.manage_link(Change::Detach(detach.clone()),cx))))));
        }
        if !stores.is_empty() || all.iter().any(|s| s.enabled) {
            root = root.child(
                list_block(t)
                    .child(search_field(t, "linked-filter", "Search", &self.filter))
                    .child(self.linked_results(t, agents, self.filter.read(cx).text(), cx)),
            );
        }
        root.into_any_element()
    }
}
