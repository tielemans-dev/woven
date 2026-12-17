use super::*;
use crate::tokens::{desktop as type_size, text};
use crate::{
    agents::task::Queued,
    woven2_settings::panels::{field, fill, line, note, title},
};
use gpui::{RenderImage, Window};
use std::sync::Arc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

#[derive(Default)]
pub(super) struct Review {
    pub(super) draft: Option<draft::Sheet>,
    pub(super) window_image: Option<window_image::Choice>,
    pub(super) snapshot: Option<Entity<TextInput>>,
    pub(super) origin: Option<agents::snapshots::Origin>,
    pub(super) sharing: Option<sharing::Sharing>,
    pub(super) saving: bool,
    pub(super) list_output: bool,
    pub(super) erase: Option<(String, std::time::SystemTime)>,
    pub(super) image: Option<Result<Arc<RenderImage>, ()>>,
    queued: Option<(usize, Queued)>,
    switch: Option<((String, String), Model)>,
}

pub(super) fn thumbnail(data: &[u8]) -> Option<Arc<RenderImage>> {
    let source = crate::agents::outputs::pixels::decode(data)?;
    let mut image = source
        .thumbnail(1200.min(source.width()), 340.min(source.height()))
        .into_rgba8();
    for px in image.pixels_mut() {
        px.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}

impl Composer {
    pub(super) fn pick_model(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        self.menu = None;
        self.notice = None;
        self.focus = true;
        if let Some(id) = &self.agent {
            if self.model.as_ref() != Some(&model) {
                let Some(a) = agents::global(cx) else {
                    return;
                };
                if let Some(before) = a.read(cx).thread_model(id) {
                    self.review.switch = Some((before, model));
                    self.menu = Some(Menu::Switch);
                } else {
                    self.notice = Some("This task no longer has a model.".into());
                }
            }
        } else {
            if !self.effort.is_some_and(|e| model.efforts.contains(&e)) {
                self.effort = None;
            }
            self.manual = true;
            if self.model.as_ref() != Some(&model) {
                self.speed = None;
            }
            self.model = Some(model);
            self.invalidate();
        }
        cx.notify();
    }
    pub(super) fn model_review(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let Some((_, target)) = &self.review.switch else {
            return note(t, "Reopen the model picker.").into_any_element();
        };
        div().flex().flex_none().flex_col().gap(px(7.)).p(px(5.))
            .child(title(format!("Continue with {}?",target.name)))
            .child(note(t,"Your next message may share this conversation, earlier attachments and tool results with the selected provider. Start a new task to keep them separate."))
            .child(line().justify_end()
                .child(button("ask-switch-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Switch,cx))))
                .child(button("ask-switch",t,"Switch model",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.switch_model(cx)))))
            .into_any_element()
    }
    fn switch_model(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(id), Some((before, model)), Some(space)) = (
            agents::global(cx),
            self.agent.as_deref(),
            self.review.switch.take(),
            self.space(cx),
        ) else {
            return;
        };
        let result = a.update(cx, |a, cx| {
            if !a.threads()
                || !a.task_in_profile(id, space)
                || a.thread_model(id) != Some(before)
                || !options(a).contains(&model)
            {
                return Err("The connection or task changed. Pick a model again.");
            }
            if !a.can_edit_model(id) {
                return Err("Wait for the task to finish before changing models.");
            }
            a.task_action(
                id,
                TaskAction::PickModel(model.provider.clone().into(), model.id.clone()),
                cx,
            );
            if a.thread_model(id) != Some((model.provider, model.id)) {
                return Err("The selected model is no longer available.");
            }
            Ok(())
        });
        self.sync_models(a.read(cx));
        self.notice = result.err().map(Into::into);
        self.menu = None;
        self.focus = true;
        self.invalidate();
        cx.notify();
    }
    pub(super) fn preview(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        self.review.image = None;
        self.toggle(Menu::Preview(at), cx);
        if self.menu != Some(Menu::Preview(at)) {
            return;
        }
        let Some(Attachment::Image(image)) = self.attached.get(at).map(|item| &item.source) else {
            return;
        };
        let data = image.bytes.clone();
        let decode = cx.background_spawn(async move { thumbnail(&data).ok_or(()) });
        let version = self.version;
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            _ = this.update(cx, |me, cx| {
                if me.version == version && me.menu == Some(Menu::Preview(at)) {
                    me.review.image = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn attachment_preview(
        &self,
        t: &'static Theme,
        at: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(item) = self.attached.get(at) else {
            return note(t, "The attachment was removed.").into_any_element();
        };
        let folder = item.folder.as_ref().map(|name| {
            let count = self.attached.iter().filter(|f| f.from_folder(name)).count();
            let folder = name.clone();
            let version = self.version;
            line()
                .flex_wrap()
                .child(
                    note(t, format!("Read-only copies from {name}"))
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    button(
                        "ask-remove-folder",
                        t,
                        if count == 1 {
                            "Remove copy".into()
                        } else {
                            format!("Remove {count} copies")
                        },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        if me.sending || me.version != version || me.menu != Some(Menu::Preview(at))
                        {
                            return;
                        }
                        me.attached.retain(|f| !f.from_folder(&folder));
                        me.review.image = None;
                        me.toggle(Menu::Preview(at), cx);
                        me.invalidate();
                    })),
                )
        });
        let view = match &item.source {
            Attachment::Document(_, text) => div()
                .id("ask-review-text")
                .max_h(px(164.))
                .overflow_y_scroll()
                .text_size(px(text::BODY))
                .line_height(px(type_size::BODY_LINE))
                .child(text.to_string())
                .into_any_element(),
            Attachment::Project(item) => div()
                .id("ask-review-text")
                .max_h(px(164.))
                .overflow_y_scroll()
                .text_size(px(text::BODY))
                .line_height(px(type_size::BODY_LINE))
                .child(item.text.to_string())
                .into_any_element(),
            Attachment::Image(_) => match &self.review.image {
                Some(Ok(image)) => gpui::img(image.clone())
                    .object_fit(gpui::ObjectFit::Contain)
                    .w_full()
                    .h(px(155.))
                    .into_any_element(),
                Some(Err(())) => {
                    note(t, "This image is too large or could not be previewed.").into_any_element()
                }
                None => note(t, "Loading preview…").into_any_element(),
            },
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .child(
                line().child(title(item.label())).child(
                    button("ask-review-done", t, "Done", Weight::Quiet).on_press(
                        cx.listener(move |me, _, _, cx| me.toggle(Menu::Preview(at), cx)),
                    ),
                ),
            )
            .children(folder)
            .child(view)
            .into_any_element()
    }

    pub(super) fn edit_queued(
        &mut self,
        index: usize,
        item: Queued,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.review.queued = Some((index, item.clone()));
        self.menu = Some(Menu::Queue);
        self.mention = None;
        self.notice = None;
        self.focus = false;
        fill(&self.organize, &item.text, window, cx);
        window.focus(&self.organize.focus_handle(cx), cx);
        cx.notify();
    }
    pub(super) fn save_queued(&mut self, cx: &mut Context<Self>) {
        if self.organize.read(cx).composing() {
            return;
        }
        let (Some(a), Some(id), Some((index, old)), Some(space)) = (
            agents::global(cx),
            self.agent.as_deref(),
            &self.review.queued,
            self.space(cx),
        ) else {
            return;
        };
        let text = self.organize.read(cx).text().trim().to_string();
        if text.is_empty() {
            self.notice = Some("Enter a message, or cancel and remove it from the queue.".into());
            cx.notify();
            return;
        }
        let result = a.update(cx, |a, cx| a.edit_queued(space, id, *index, old, text, cx));
        match result {
            Ok(()) => {
                self.notice = None;
                self.menu = None;
                self.review.queued = None;
                self.focus = true;
            }
            Err(why) => self.notice = Some(why.into()),
        }
        cx.notify();
    }
    pub(super) fn queued_editor(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        div().flex().flex_col().gap(px(6.)).child(title("Edit queued message"))
            .child(field(t,"ask-queued-text","Message",&self.organize))
            .child(note(t,"The message can still start while you edit. Save before the current turn finishes."))
            .child(line().justify_end()
                .child(button("ask-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Queue,cx))))
                .child(button("ask-queued-save",t,"Save",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.save_queued(cx)))))
            .into_any_element()
    }
}
