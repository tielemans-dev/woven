use super::*;
use gpui::rgba;

impl Composer {
    pub(in super::super) fn document_view(
        &self,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let root = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .p(px(16.));
        let Some(d) = &self.document else {
            return root.into_any_element();
        };
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w_full()
            .max_w(px(720.))
            .min_h_0()
            .flex_1();
        let back = button(
            "document-back",
            t,
            if d.confirm || d.doc.is_none() {
                "Cancel"
            } else if d.selected.is_some() {
                "Back"
            } else {
                "Close"
            },
            Weight::Plain,
        )
        .disabled(d.busy() && d.doc.is_some())
        .on_press(cx.listener(|me, _, window, cx| me.document_back(false, window, cx)));
        let Some(doc) = &d.doc else {
            return root
                .child(content.child(line().child(back).child(title("Opening document…"))))
                .into_any_element();
        };
        content = content.child(line().child(back).child(title(doc.name.clone())).when(
            d.selected.is_none() && !d.confirm,
            |bar| {
                bar.child(
                    button(
                        "document-save",
                        t,
                        if d.busy() {
                            "Saving…"
                        } else {
                            "Save a copy…"
                        },
                        Weight::Quiet,
                    )
                    .disabled(d.busy())
                    .on_press(cx.listener(|me, _, _, cx| me.save_document(cx))),
                )
            },
        ));
        if d.confirm {
            return root
                .child(
                    content.child(
                        panel(t)
                            .child(title(if d.selected.is_some() {
                                "Discard this edit?"
                            } else {
                                "Discard unsaved edits?"
                            }))
                            .child(note(t, "The original file will stay as it is."))
                            .child(
                                line()
                                    .flex_wrap()
                                    .child(
                                        button("document-keep", t, "Keep editing", Weight::Plain)
                                            .on_press(cx.listener(|me, _, w, cx| {
                                                me.document_back(false, w, cx)
                                            })),
                                    )
                                    .child(
                                        button("document-discard", t, "Discard", Weight::Quiet)
                                            .on_press(cx.listener(|me, _, w, cx| {
                                                me.document_back(true, w, cx)
                                            })),
                                    ),
                            ),
                    ),
                )
                .into_any_element();
        }
        if let Some(message) = d.status {
            content = content.child(note(t, message));
        }
        if let Some(i) = d.selected {
            let section = &doc.sections[i];
            let changed = d.changed(cx);
            let mut item = panel(t).child(title(section.label.clone()));
            if section.note() || section.locked() {
                item = item
                    .child(note(
                        t,
                        if section.note() {
                            "PDF text"
                        } else {
                            "Formula · Read only"
                        },
                    ))
                    .child(
                        div()
                            .id("document-original")
                            .max_h(px(180.))
                            .overflow_y_scroll()
                            .child(if section.text.trim().is_empty() {
                                "No selectable text on this page.".to_owned()
                            } else {
                                section.text.clone()
                            }),
                    );
            }
            if !section.locked() {
                item = item
                    .child(note(
                        t,
                        if section.note() {
                            "Add a sticky note to the top right of this page"
                        } else {
                            "Edit text or value"
                        },
                    ))
                    .child(field(t, "document-input", "Document edit", &d.editor))
                    .child(
                        line()
                            .flex_wrap()
                            .justify_end()
                            .child(
                                button("document-reset", t, "Reset", Weight::Plain)
                                    .disabled(!changed && !d.edits.contains_key(&i))
                                    .on_press(cx.listener(move |v, _, w, cx| {
                                        let Some(d) = v.document.as_mut() else {
                                            return;
                                        };
                                        if d.composing(cx) {
                                            return;
                                        }
                                        if let Some(doc) = &d.doc {
                                            fill(&d.editor, doc.sections[i].original(), w, cx);
                                            d.status = None;
                                            d.focus(w, cx);
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                button("document-apply", t, "Apply", Weight::Quiet)
                                    .disabled(!changed)
                                    .on_press(cx.listener(|v, _, w, cx| v.apply_section(w, cx))),
                            ),
                    );
            }
            let share = if section.note() {
                "Attach page text"
            } else if section.locked() {
                "Attach formula"
            } else {
                "Attach this excerpt"
            };
            let view = div()
                .id("document-section")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(px(12.))
                .child(item)
                .child(note(
                    t,
                    if changed {
                        "Apply this edit before attaching text."
                    } else {
                        "Only this text goes into your draft. You’ll review before sending."
                    },
                ))
                .child(
                    line().child(
                        button("document-attach", t, share, Weight::Quiet)
                            .disabled(changed || (section.note() && section.text.trim().is_empty()))
                            .on_press(cx.listener(|me, _, _, cx| me.attach_section(cx))),
                    ),
                );
            return root.child(content.child(view)).into_any_element();
        }
        let status = match doc.ext.as_str() {
            "xlsx" => {
                "Values and text from visible cells. Recalculate formulas in your spreadsheet app."
            }
            "pdf" => "Review page text and add sticky notes. Scanned pages may have no text.",
            "pptx" => {
                "Edit text on visible slides. Layout, speaker notes and images stay in the copy."
            }
            _ => "Edit individual text runs. Formatting and images stay in the copy.",
        };
        content = content.child(note(t, status)).child(field(
            t,
            "document-filter",
            "Find in document",
            &d.filter,
        ));
        let query = d.filter.read(cx).text().trim().to_lowercase();
        let mut list = div()
            .id("document-list")
            .track_scroll(&d.scroll)
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let mut found = 0;
        for (i, s) in doc.sections.iter().enumerate() {
            let value = d.edits.get(&i).unwrap_or(&s.text);
            if !query.is_empty()
                && !s.label.to_lowercase().contains(&query)
                && !value.to_lowercase().contains(&query)
                && !(s.note() && s.text.to_lowercase().contains(&query))
            {
                continue;
            }
            if found == d.limit {
                list = list.child(
                    button("document-more", t, "Show more", Weight::Plain).on_press(cx.listener(
                        |v, _, _, cx| {
                            if let Some(d) = &mut v.document {
                                d.limit += 32;
                                cx.notify();
                            }
                        },
                    )),
                );
                break;
            }
            found += 1;
            let subtitle = if value.trim().is_empty() {
                "No text".to_owned()
            } else {
                value
                    .chars()
                    .take(240)
                    .collect::<String>()
                    .replace(['\n', '\r'], " ")
            };
            let caption = if s.locked() {
                "Formula"
            } else if d.edits.contains_key(&i) {
                "Edited"
            } else {
                ""
            };
            list = list.child(
                line()
                    .px(px(6.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(rgba(t.hair))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(note(t, s.label.clone()).truncate())
                            .child(div().truncate().child(subtitle)),
                    )
                    .when(!caption.is_empty(), |el| el.child(note(t, caption)))
                    .child(
                        button(
                            ("document-open", i),
                            t,
                            if s.locked() {
                                "View"
                            } else if s.note() {
                                "Read"
                            } else {
                                "Edit"
                            },
                            Weight::Quiet,
                        )
                        .disabled(d.busy())
                        .on_press(cx.listener(move |me, _, w, cx| me.select_section(i, w, cx))),
                    ),
            );
        }
        if found == 0 {
            list = list.child(note(t, "No matching sections."));
        }
        let status = if d.saved != d.edits {
            "Unsaved changes · Save a copy to keep your edits."
        } else {
            "Local document · The original stays unchanged."
        };
        root.child(content.child(list).child(note(t, status)))
            .into_any_element()
    }
}
