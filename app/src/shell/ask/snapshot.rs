use super::*;
use crate::woven2_settings::panels::{field, line, note, title};
use gpui::Window;
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

const LIMIT: usize = 512 * 1024;
const TOO_LONG: &str = "The text is over 512 KB. Select a smaller excerpt first.";
const CHANGED: &str = "This task changed. Open the original conversation again.";

pub(super) use crate::agents::snapshots::{conversation_text as text, redact};

pub(crate) fn save(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.is_empty() || bytes.len() > LIMIT {
        return Err("Choose text up to 512 KB.");
    }
    if !path.is_absolute()
        || path
            .extension()
            .and_then(|v| v.to_str())
            .is_none_or(|v| !v.eq_ignore_ascii_case("txt"))
    {
        return Err("Choose a new .txt file.");
    }
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Couldn’t create the export. Choose a new name in a writable folder.")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "This export may be incomplete. Check free disk space.")
}

impl Composer {
    fn exportable(&self, cx: &App) -> bool {
        let (Some(a), Some(id), Some(space)) =
            (agents::global(cx), self.agent.as_deref(), self.space(cx))
        else {
            return false;
        };
        let a = a.read(cx);
        self.active
            && a.task_in_profile(id, space)
            && a.task(id)
                .is_some_and(|t| !t.dismissed && !t.deleted && t.session.is_none() && !t.private())
    }

    pub(super) fn preview_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.exportable(cx) {
            return;
        }
        let Some(conversation) = self
            .agent
            .as_ref()
            .and_then(|id| agents::global(cx)?.read(cx).conversation(id, cx))
        else {
            return;
        };
        let value = if let Some(part) = self.selection.copied() {
            Ok(redact(&part))
        } else {
            text(&conversation)
        };
        match value {
            Ok(data) if data.len() <= LIMIT => {
                let editor = cx.new(|cx| {
                    TextInput::new("Export text", cx)
                        .multi_line(6)
                        .with_history()
                        .with_draft(data.into())
                });
                window.focus(&editor.focus_handle(cx), cx);
                self.review.list_output = false;
                self.review.origin = self.agent.as_deref().and_then(|id| {
                    agents::global(cx)?
                        .read(cx)
                        .snapshot_origin(self.space(cx)?, id, cx)
                        .ok()
                });
                self.review.snapshot = Some(editor);
                self.menu = Some(Menu::Export);
                self.notice = None;
                self.focus = false;
            }
            result => self.notice = Some(result.err().unwrap_or(TOO_LONG).into()),
        }
        cx.notify();
    }

    fn save_export(&mut self, cx: &mut Context<Self>) {
        if self.review.saving || self.menu != Some(Menu::Export) || !self.exportable(cx) {
            return;
        }
        let Some(editor) = self.review.snapshot.clone() else {
            return;
        };
        let text = editor.read(cx).text().to_string();
        if text.trim().is_empty() || text.len() > LIMIT {
            self.notice = Some("Enter text up to 512 KB.".into());
            cx.notify();
            return;
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let private = agents::personal::private_test();
        let test_path = (!cfg!(feature = "prod") && private)
            .then(|| std::env::var_os("BROWSER_EXPORT_FILE").map(PathBuf::from))
            .flatten();
        let dialog = (!private).then(|| {
            cx.prompt_for_new_path(
                &home,
                Some(concat!(env!("PRODUCT_TITLE"), " conversation.txt")),
            )
        });
        let keep = self.review.list_output;
        self.review.saving = true;
        cx.spawn(async move |me, cx| {
            let path = match dialog {
                Some(chosen) => chosen.await.ok().and_then(Result::ok).flatten(),
                None => test_path,
            };
            let current = me
                .update(cx, |v, cx| {
                    v.review.snapshot.as_ref() == Some(&editor)
                        && v.menu == Some(Menu::Export)
                        && v.exportable(cx)
                        && editor.read(cx).text() == text
                })
                .unwrap_or(false);
            let result = if !current {
                Err(CHANGED)
            } else if let Some(path) = path {
                cx.background_spawn(async move {
                    gallery::save(
                        path,
                        gallery::Format::Conversation,
                        text.as_bytes(),
                        vec![],
                        keep,
                    )
                })
                .await
                .map(Some)
            } else {
                Ok(None)
            };
            _ = me.update(cx, |v, cx| {
                if v.review.snapshot.as_ref() != Some(&editor) {
                    return;
                }
                v.review.saving = false;
                if v.menu != Some(Menu::Export) {
                    return;
                }
                match result {
                    Ok(Some(row)) => {
                        v.review.snapshot = None;
                        v.menu = None;
                        v.focus = true;
                        v.notice = Some(
                            v.remember_output(row, "Saved a plain text copy.", cx)
                                .into(),
                        );
                    }
                    Ok(None) => {}
                    Err(e) => v.notice = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn export_controls(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let Some(editor) = &self.review.snapshot else {
            return note(t, CHANGED).into_any_element();
        };
        div().flex().flex_none().flex_col().gap(px(7.))
            .child(line().child(title("Review text copy")).child(button("ask-export-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{
                me.review.snapshot=None;me.toggle(Menu::Export,cx);
            }))).child(button("ask-export-save",t,"Save as…",Weight::Quiet).disabled(self.review.saving)
                .on_press(cx.listener(|me,_,_,cx|me.save_export(cx)))))
            .child(note(t,"Edit any private details the filter missed. Only the text below is saved. You can’t revoke exported copies."))
            .child(line().flex_wrap().child(self.keep_button(t,self.review.saving,cx))
                .when(self.review.origin.is_some(),|el|el.child(button("ask-share",t,"Create link…",Weight::Plain).disabled(self.review.saving)
                    .on_press(cx.listener(|me,_,w,cx|me.open_links(true,w,cx))))))
            .child(field(t,"ask-export-preview","Plain text copy",editor)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hide_common_private_material_in_plain_text() {
        let copy = super::redact(
            "開催 date\nentry https://news.org/a?value=yes\nhello@a.test foo\nPassword monkey\ncode 345678\n~/Notes/info\nsk-dummy\nGood",
        );
        assert_eq!(
            copy,
            "開催 date\nentry [hidden]\n[hidden] foo\n[line hidden]\ncode [hidden]\n[hidden]\n[hidden]\nGood\n"
        );
    }
    #[test]
    fn never_write_runnable_files_or_overwrite_existing_exports() {
        let root = std::env::temp_dir().join(format!(
            "{}-plain-{}",
            crate::product::PRODUCT,
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("snapshot.txt");
        assert!(super::save(&root.join("unsafe.command"), b"data").is_err());
        super::save(&path, b"first").unwrap();
        assert!(super::save(&path, b"changed").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
