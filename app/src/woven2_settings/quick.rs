use super::{Services, close_settings_window, panels::*};
use crate::shell::quick::{Choices, Kind, MAX, MODIFIERS, Preferences, Shortcut};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, Render, Window, div, prelude::*, px,
};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

#[derive(Clone, Copy)]
enum Edit {
    Shortcut(Option<usize>, Kind),
    Remove(usize),
    Reset,
}

pub(super) struct Editor {
    services: Services,
    editing: Option<(bool, Edit)>,
    name: Entity<TextInput>,
    template: Entity<TextInput>,
    status: Option<(bool, &'static str)>,
}

impl Editor {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        Self {
            services,
            editing: None,
            status: None,
            name: input(cx, "Shortcut name", "Name"),
            template: cx.new(|cx| {
                TextInput::new("e.g. Explain {text} in simple language.", cx)
                    .spoken("Shortcut template")
                    .multi_line(4)
            }),
        }
    }

    fn change(
        &mut self,
        region: bool,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Preferences),
    ) {
        let mut next = cx.try_global::<Preferences>().cloned().unwrap_or_default();
        edit(&mut next);
        self.status = None;
        match next.save(cx) {
            Ok(()) => {
                self.editing = None;
                let (text, modifier) = next.watcher();
                self.services.app.selection_actions(text, modifier);
            }
            Err(why) => self.status = Some((region, why)),
        }
        cx.notify();
    }

    fn edit(&mut self, region: bool, action: Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.status = None;
        self.editing = Some((region, action));
        if let Edit::Shortcut(index, _) = action {
            let value = index
                .and_then(|i| {
                    cx.try_global::<Preferences>()?
                        .list(region)
                        .shortcuts
                        .get(i)
                })
                .cloned();
            fill(
                &self.name,
                value.as_ref().map_or("", |v| &v.name),
                window,
                cx,
            );
            fill(
                &self.template,
                value.as_ref().map_or("", |v| &v.template),
                window,
                cx,
            );
            window.focus(&self.name.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn edit_view(
        &self,
        t: &'static Theme,
        region: bool,
        edit: Edit,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut body = div().flex().flex_none().flex_col().gap(px(10.));
        let label = match edit {
            Edit::Reset => {
                body = body.child(note(
                    t,
                    "Replace this group’s shortcuts with the original two actions?",
                ));
                "Reset"
            }
            Edit::Remove(_) => {
                body = body.child(note(t, "Delete this shortcut from the menu?"));
                "Delete"
            }
            Edit::Shortcut(index, kind) => {
                let mut tabs =
                    line().child(title(index.map_or("New shortcut", |_| "Edit shortcut")));
                for (i, k) in [Kind::Prompt, Kind::Url, Kind::Copy]
                    .into_iter()
                    .enumerate()
                {
                    tabs = tabs.child(
                        button(
                            ("selection-kind", i),
                            t,
                            k.label(),
                            if kind == k {
                                Weight::Quiet
                            } else {
                                Weight::Plain
                            },
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.editing = Some((region, Edit::Shortcut(index, k)));
                            me.status = None;
                            cx.notify();
                        })),
                    );
                }
                let hint = match (kind, region) {
                    (Kind::Prompt, true) => {
                        "Use {text}, {code} or {image}. Review attachments in a new draft before sending."
                    }
                    (Kind::Prompt, false) => {
                        "Use {text}. Review the selected text in a new draft before sending."
                    }
                    (Kind::Url, true) => {
                        "Use {text} or {code} in a fixed HTTPS address. You’ll be asked before sharing."
                    }
                    (Kind::Url, false) => {
                        "Use a fixed HTTPS address like https://example.org/search?q={text}. Confirm before sharing."
                    }
                    (Kind::Copy, true) => {
                        "Use {text} or {code} for local text recognition. The result goes to your clipboard."
                    }
                    (Kind::Copy, false) => {
                        "Use {text} for the selection. The result goes to your clipboard."
                    }
                };
                body = body
                    .child(tabs)
                    .child(field(t, "selection-name", "Name", &self.name))
                    .child(field(t, "selection-template", "Template", &self.template))
                    .child(note(t, hint));
                "Save"
            }
        };
        body.child(
            line()
                .justify_end()
                .child(
                    button("selection-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
                        |me, _, _, cx| {
                            me.editing = None;
                            me.status = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button("selection-save", t, label, Weight::Quiet).on_press(cx.listener(
                        move |me, _, _, cx| {
                            if me.name.read(cx).composing() || me.template.read(cx).composing() {
                                return;
                            }
                            let name = me.name.read(cx).text().trim().to_string();
                            let template = me.template.read(cx).text().trim().to_string();
                            me.change(region, cx, |p| {
                                let group = p.list_mut(region);
                                match edit {
                                    Edit::Reset => {
                                        group.shortcuts = Choices::defaults(region).shortcuts
                                    }
                                    Edit::Remove(i) => {
                                        group.shortcuts.remove(i);
                                        if group.shortcuts.is_empty() {
                                            group.enabled = false;
                                        }
                                    }
                                    Edit::Shortcut(i, kind) => {
                                        let item = Shortcut {
                                            name,
                                            kind,
                                            template,
                                        };
                                        if let Some(i) = i {
                                            group.shortcuts[i] = item;
                                        } else {
                                            group.shortcuts.push(item);
                                        }
                                    }
                                }
                            });
                        },
                    )),
                ),
        )
        .into_any_element()
    }

    fn group(
        &self,
        t: &'static Theme,
        region: bool,
        prefs: &Preferences,
        cx: &Context<Self>,
    ) -> AnyElement {
        let group = prefs.list(region);
        let prefix = if region { "lasso" } else { "text" };
        let editing = self.editing.filter(|(r, _)| *r == region).map(|(_, e)| e);
        let enabled = group.enabled;
        let recognition = crate::shell::quick::recognition_available();
        let detail = match (region, cfg!(target_os = "macos"), recognition) {
            (true, _, false) => {
                "Choose part of a page to attach to a draft. Text shortcuts need Tesseract with English data. Restart after installing it."
            }
            (true, false, true) => {
                "Recognize English text locally with Tesseract. Images can only be attached to a draft."
            }
            (true, true, true) => {
                "Select part of a web page. Text recognition runs on this Mac. Images can only be attached to a draft."
            }
            (false, true, _) => {
                "Show actions when you select page text with the mouse. Also available in the selection’s context menu."
            }
            (false, false, _) => {
                "Right-click selected text on a regular web page to use these shortcuts."
            }
        };
        let mut panel = panel(t)
            .child(
                line()
                    .child(heading(if region {
                        "Lasso selection"
                    } else {
                        "Text selection"
                    }))
                    .child(
                        setting_switch(
                            t,
                            if region { "lasso-on" } else { "selection-on" },
                            if region {
                                "Lasso selection"
                            } else {
                                "Text selection"
                            },
                            enabled,
                        )
                        .on_change(cx.listener(
                            move |me, _: &bool, _, cx| {
                                me.change(region, cx, |p| p.list_mut(region).enabled = !enabled)
                            },
                        )),
                    ),
            )
            .child(note(t, detail));
        if region && cfg!(target_os = "macos") {
            let mut keys = choices(t);
            for (i, key) in MODIFIERS.iter().copied().enumerate() {
                keys = keys.child(
                    button(
                        ("lasso-key", i),
                        t,
                        key,
                        if prefs.modifier as usize == i {
                            Weight::Quiet
                        } else {
                            Weight::Plain
                        },
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.change(true, cx, |p| p.modifier = i as u8)
                    })),
                );
            }
            panel = panel.child(ruled(t).child(title("Double tap")).child(keys));
            if prefs.modifier == 1 && enabled {
                panel = panel.child(note(
                    t,
                    "Option is reserved for Lasso while this is on. Use ⌘S to toggle the sidebar.",
                ));
            }
        }
        if region {
            panel = panel.child(
                ruled(t).child(title("Try it")).child(
                    button("lasso-select", t, "Select on current page", Weight::Quiet)
                        .disabled(!enabled)
                        .on_press(cx.listener(|_, _, _, cx| {
                            let owner = cx.weak_entity();
                            cx.defer(move |cx| {
                                _ = owner.update(cx, |v, cx| match v.services.app.lasso(cx) {
                                    Ok(()) => close_settings_window(cx),
                                    Err(why) => {
                                        v.status = Some((true, why));
                                        cx.notify();
                                    }
                                })
                            });
                        })),
                ),
            );
        }
        for (i, item) in group.shortcuts.iter().enumerate() {
            let kind = item.kind;
            let index = i + if region { MAX } else { 0 };
            let label = if region && item.text() && !recognition {
                "Needs Tesseract"
            } else {
                kind.label()
            };
            let row = ruled(t)
                .child(title(item.name.clone()))
                .child(note(t, label))
                .child(
                    step(t, ("selection-up", index), true, "Move up", i == 0).on_press(
                        cx.listener(move |me, _, _, cx| {
                            me.change(region, cx, |p| p.list_mut(region).shortcuts.swap(i, i - 1))
                        }),
                    ),
                )
                .child(
                    step(
                        t,
                        ("selection-down", index),
                        false,
                        "Move down",
                        i + 1 == group.shortcuts.len(),
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.change(region, cx, |p| p.list_mut(region).shortcuts.swap(i, i + 1))
                    })),
                )
                .child(
                    button(("selection-edit", index), t, "Edit", Weight::Plain).on_press(
                        cx.listener(move |me, _, w, cx| {
                            me.edit(region, Edit::Shortcut(Some(i), kind), w, cx)
                        }),
                    ),
                )
                .child(
                    button(("selection-remove", index), t, "Delete", Weight::Plain).on_press(
                        cx.listener(move |me, _, w, cx| me.edit(region, Edit::Remove(i), w, cx)),
                    ),
                );
            panel = panel.child(row);
            if let Some(edit @ (Edit::Shortcut(Some(id), _) | Edit::Remove(id))) = editing
                && i == id
            {
                panel = panel.child(self.edit_view(t, region, edit, cx));
            }
        }
        if let Some(edit @ (Edit::Shortcut(None, _) | Edit::Reset)) = editing {
            panel = panel.child(self.edit_view(t, region, edit, cx));
        }
        if let Some((r, why)) = self.status
            && r == region
        {
            panel = panel.child(note(t, why));
        }
        panel
            .child(
                ruled(t)
                    .child(
                        button((prefix, 0usize), t, "Add shortcut", Weight::Quiet)
                            .disabled(group.shortcuts.len() >= MAX)
                            .on_press(cx.listener(move |me, _, w, cx| {
                                me.edit(region, Edit::Shortcut(None, Kind::Prompt), w, cx)
                            })),
                    )
                    .child(
                        button((prefix, 1usize), t, "Reset", Weight::Plain).on_press(
                            cx.listener(move |me, _, w, cx| me.edit(region, Edit::Reset, w, cx)),
                        ),
                    ),
            )
            .into_any_element()
    }
}
impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        if !cfg!(any(target_os = "macos", target_os = "linux")) {
            return note(t, "Lasso is available on macOS and Linux.").into_any_element();
        }
        let prefs = cx.try_global::<Preferences>().cloned().unwrap_or_default();
        let text = if self.services.app.page_selection_available() {
            self.group(t, false, &prefs, cx)
        } else {
            panel(t).child(heading("Text selection"))
                .child(note(t,"Text shortcuts need a newer engine. You can still right-click a selection and choose Ask about a copied message.")).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12.))
            .child(text)
            .child(self.group(t, true, &prefs, cx))
            .into_any_element()
    }
}
