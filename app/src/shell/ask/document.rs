mod file;
mod view;

use super::*;
use crate::woven2_settings::panels::{field, fill, line, note, panel, title};
use file::{Document, Edits, Error};
use gpui::{KeyDownEvent, Window};
use std::{path::PathBuf, rc::Rc, sync::Arc};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) struct Desk {
    doc: Option<Arc<Document>>,
    filter: Entity<TextInput>,
    editor: Entity<TextInput>,
    selected: Option<usize>,
    edits: Edits,
    saved: Edits,
    status: Option<Error>,
    request: Option<Rc<()>>,
    focus_on_load: bool,
    confirm: bool,
    limit: usize,
    scroll: gpui::ScrollHandle,
}

impl Desk {
    fn changed(&self, cx: &App) -> bool {
        let Some((i, doc)) = self.selected.zip(self.doc.as_deref()) else {
            return false;
        };
        let item = &doc.sections[i];
        !item.locked()
            && self.editor.read(cx).text()
                != self
                    .edits
                    .get(&i)
                    .map_or_else(|| item.original(), String::as_str)
    }
    fn focus(&self, window: &mut Window, cx: &mut App) {
        let input = if self.selected.is_some() {
            &self.editor
        } else {
            &self.filter
        };
        window.focus(&input.focus_handle(cx), cx);
    }
    fn composing(&self, cx: &App) -> bool {
        self.editor.read(cx).composing() || self.filter.read(cx).composing()
    }
    fn apply(&mut self, cx: &App) -> Result<(), Error> {
        let Some((i, doc)) = self.selected.zip(self.doc.as_deref()) else {
            return Ok(());
        };
        let section = &doc.sections[i];
        if section.locked() {
            return Ok(());
        }
        let text = self.editor.read(cx).text();
        if text == section.original() {
            self.edits.remove(&i);
        } else {
            section.check(text)?;
            self.edits.insert(i, text.to_owned());
        }
        Ok(())
    }
    fn busy(&self) -> bool {
        self.request.is_some()
    }

    pub(super) fn focus_loaded(&mut self, window: &mut Window, cx: &mut App) {
        if std::mem::take(&mut self.focus_on_load) {
            self.focus(window, cx);
        }
    }

    fn pause(&mut self) {
        self.confirm = false;
        self.focus_on_load = false;
        self.request = None;
    }
}

impl Composer {
    pub(super) fn pause_document(&mut self) {
        if self.document.as_ref().is_some_and(|d| d.doc.is_none()) {
            self.document = None;
        } else if let Some(d) = &mut self.document {
            d.pause();
        }
    }

    fn pending_document(&self, request: &Rc<()>, cx: &App) -> bool {
        self.menu == Some(Menu::Document)
            && self.document_available(cx)
            && self
                .document
                .as_ref()
                .and_then(|desk| desk.request.as_ref())
                .is_some_and(|active| Rc::ptr_eq(active, request))
    }

    fn document_available(&self, cx: &App) -> bool {
        if self.private() || !self.active || self.sending {
            return false;
        }
        let Some(space) = self.space(cx) else {
            return false;
        };
        self.agent.as_deref().is_none_or(|id| {
            agents::global(cx).is_some_and(|a| a.read(cx).task_in_profile(id, space))
        })
    }

    pub(super) fn open_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document_available(cx) {
            return;
        }
        self.menu = Some(Menu::Document);
        self.focus = false;
        self.notice = None;
        self.mention = None;
        if let Some(desk) = &self.document {
            desk.focus(window, cx);
            cx.notify();
            return;
        }
        let filter = cx
            .new(|cx| TextInput::new("Find text, a page or a cell", cx).spoken("Search document"));
        let editor = cx.new(|cx| {
            TextInput::new("Type here…", cx)
                .spoken("Document edit")
                .multi_line(6)
                .with_history()
        });
        cx.observe(&filter, |me, _, cx| {
            if let Some(d) = &mut me.document {
                d.limit = 32;
                d.scroll.set_offset(Default::default());
            }
            cx.notify();
        })
        .detach();
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        let request = Rc::new(());
        self.document = Some(Desk {
            filter,
            editor,
            doc: None,
            selected: None,
            edits: Edits::new(),
            saved: Edits::new(),
            status: None,
            request: Some(request.clone()),
            focus_on_load: false,
            confirm: false,
            limit: 32,
            scroll: gpui::ScrollHandle::new(),
        });
        let hidden = agents::personal::private_test();
        let test = (!cfg!(feature = "prod") && hidden)
            .then(|| std::env::var_os("BROWSER_LOCATE_FILE").map(PathBuf::from))
            .flatten();
        let choose = (!hidden).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Open document".into()),
            })
        });
        self.invalidate();
        cx.spawn(async move |me, cx| {
            let path = if let Some(choose) = choose {
                choose
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|v| v.into_iter().next())
            } else {
                test
            };
            if !me
                .update(cx, |v, cx| v.pending_document(&request, cx))
                .unwrap_or(false)
            {
                return;
            }
            let result = cx
                .background_spawn(async move { path.as_deref().map(Document::open).transpose() })
                .await;
            _ = me.update(cx, |v, cx| {
                if !v.pending_document(&request, cx) {
                    return;
                }
                match result {
                    Ok(Some(doc)) => {
                        if let Some(d) = v.document.as_mut() {
                            d.doc = Some(Arc::new(doc));
                            d.request = None;
                            d.focus_on_load = true;
                        }
                    }
                    other => {
                        v.document = None;
                        v.menu = None;
                        v.focus = true;
                        v.notice = other.err().map(Into::into);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select_section(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.document else {
            return;
        };
        if d.busy() || d.confirm || d.composing(cx) {
            return;
        }
        let Some(row) = d.doc.as_ref().and_then(|doc| doc.sections.get(index)) else {
            return;
        };
        let text = d
            .edits
            .get(&index)
            .map_or_else(|| row.original(), String::as_str);
        fill(&d.editor, text, window, cx);
        d.selected = Some(index);
        d.focus(window, cx);
        d.status = None;
        cx.notify();
    }

    fn document_back(&mut self, discard: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.document else {
            return;
        };
        if d.composing(cx) || (d.busy() && d.doc.is_some()) {
            return;
        }
        if !discard && d.confirm {
            d.confirm = false;
        } else if !discard && (d.changed(cx) || (d.selected.is_none() && d.edits != d.saved)) {
            d.confirm = true;
        } else if d.selected.take().is_some() {
            d.confirm = false;
            d.status = None;
            d.focus(window, cx);
        } else {
            self.invalidate();
            self.menu = None;
            self.document = None;
            self.focus = true;
        }
        cx.notify();
    }

    fn apply_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.document else {
            return;
        };
        if d.confirm || d.busy() || d.composing(cx) {
            return;
        }
        match d.apply(cx) {
            Err(e) => d.status = Some(e),
            Ok(()) => {
                d.selected = None;
                d.status = None;
                d.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn attach_section(&mut self, cx: &mut Context<Self>) {
        if !self.document_available(cx) {
            return;
        }
        let Some(d) = &mut self.document else {
            return;
        };
        let Some((i, doc)) = d.selected.zip(d.doc.clone()) else {
            return;
        };
        if d.confirm || d.busy() || d.composing(cx) || d.changed(cx) {
            return;
        }
        let section = &doc.sections[i];
        let text = if section.note() || section.locked() {
            &section.text
        } else {
            d.edits.get(&i).unwrap_or(&section.text)
        };
        if text.trim().is_empty()
            || text.len() > 64 * 1024
            || text.contains('\0')
            || text.contains("PRIVATE KEY-----")
            || text.contains("-----BEGIN OPENSSH")
        {
            d.status = Some("This section is empty, protected or longer than 64 KB.");
            cx.notify();
            return;
        }
        let item = Attachment::Document(section.label.clone(), text.as_str().into());
        self.add_files(vec![item], 0, cx);
    }

    pub(super) fn document_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &self.document else {
            return;
        };
        if d.composing(cx) {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.document_back(false, window, cx),
            "enter" if event.keystroke.modifiers.secondary(cx) && d.selected.is_some() => {
                self.apply_section(window, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn save_document(&mut self, cx: &mut Context<Self>) {
        if !self.document_available(cx) {
            return;
        }
        let Some(d) = &mut self.document else {
            return;
        };
        if d.confirm || d.busy() || d.selected.is_some() || d.composing(cx) {
            return;
        }
        let Some(doc) = d.doc.clone() else {
            return;
        };
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let hidden = agents::personal::private_test();
        let name = format!(
            "{} copy.{}",
            doc.name.rsplit_once('.').map_or("Document", |(s, _)| s),
            doc.ext
        );
        let test = (!cfg!(feature = "prod") && hidden)
            .then(|| std::env::var_os("BROWSER_EXPORT_FILE").map(PathBuf::from))
            .flatten();
        let dialog = (!hidden).then(|| cx.prompt_for_new_path(&home, Some(&name)));
        let request = Rc::new(());
        d.request = Some(request.clone());
        d.status = None;
        let edits = d.edits.clone();
        cx.spawn(async move |me, cx| {
            let path = match dialog {
                Some(chosen) => chosen.await.ok().and_then(Result::ok).flatten(),
                None => test,
            };
            if !me
                .update(cx, |v, cx| v.pending_document(&request, cx))
                .unwrap_or(false)
            {
                return;
            }
            let job = doc.clone();
            let result = cx
                .background_spawn(async move {
                    path.as_deref().map(|p| job.save(p, &edits)).transpose()
                })
                .await;
            _ = me.update(cx, |v, cx| {
                if !v.pending_document(&request, cx) {
                    return;
                }
                let Some(d) = &mut v.document else {
                    return;
                };
                d.request = None;
                match result {
                    Ok(Some(())) => {
                        d.saved = d.edits.clone();
                        d.status = Some("Copy saved. The original is unchanged.");
                    }
                    Ok(None) => {}
                    Err(e) => d.status = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
