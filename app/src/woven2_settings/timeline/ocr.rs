use super::*;
use crate::{
    agents::timeline::OcrPermit,
    shell::{
        Shell,
        quick::{SelectionPage, ocr_current},
    },
    woven2_settings::{SettingsWindow, settings_room},
};
use gpui::{App, WeakEntity};
use std::rc::Rc;
use woven_ui::settings::SettingsRoom;
use zeroize::Zeroizing;

pub(super) struct Review {
    owner: WeakEntity<Shell>,
    page: SelectionPage,
    key: OcrPermit,
    text: Zeroizing<String>,
}

impl Review {
    fn current(&self, cx: &App) -> bool {
        ocr_current(&self.owner, self.page, &self.key, cx)
    }
}

pub(crate) fn review_ocr(
    owner: WeakEntity<Shell>,
    page: SelectionPage,
    key: OcrPermit,
    text: String,
    cx: &mut App,
) {
    let clip = Review {
        owner,
        page,
        key,
        text: Zeroizing::new(text),
    };
    cx.defer(move |cx| {
        if settings_room(cx) != Some(SettingsRoom::Context) || !clip.current(cx) {
            return;
        }
        let Some(view) = cx
            .try_global::<SettingsWindow>()
            .map(|w| w.timeline.clone())
        else {
            return;
        };
        _ = view.update(cx, |v, cx| {
            v.close(cx);
            v.clip = Some(Rc::new(clip));
            cx.notify();
        });
    });
}

impl Timeline {
    pub(super) fn ocr_panel(
        &mut self,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let clip = self.clip.as_ref()?;
        if !clip.current(cx) {
            self.clip = None;
            self.status = Some("The page or permissions changed. Select the text again.");
            return None;
        }
        let host = agents::global(cx)?.read(cx).check_ocr(&clip.key, cx).ok()?;
        let expected = Rc::downgrade(clip);
        Some(panel(t)
            .child(title("Save recognized text?"))
            .child(note(t, format!("{host} · Only this text will be kept in the local timeline. Check it for private information.")))
            .child(note(t, clip.text.to_string()))
            .child(line().justify_end()
                .child(button("history-ocr-dismiss", t, "Discard", Weight::Plain).on_press(cx.listener(|me, _, _, cx| {
                    me.clip = None;
                    cx.notify();
                })))
                .child(button("history-ocr-save", t, "Save text", Weight::Quiet).on_press(cx.listener(move |me, _, _, cx| {
                    let Some(clip) = expected.upgrade() else { return };
                    if !me.clip.as_ref().is_some_and(|v| Rc::ptr_eq(v, &clip)) { return; }
                    me.clip = None;
                    me.status = Some(if let Some(a) = agents::global(cx) && clip.current(cx) {
                        a.update(cx, |a, cx| a.save_ocr(&clip.key, clip.text.to_string(), cx))
                            .err().unwrap_or("Added to the local timeline.")
                    } else { "The page or permissions changed. Select the text again." });
                    cx.notify();
                }))))
            .into_any_element())
    }
}
