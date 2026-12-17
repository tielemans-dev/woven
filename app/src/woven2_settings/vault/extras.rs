use super::*;
use gpui::Focusable;

pub(super) const MAX: usize = 12;
const NAME: usize = 64;
const VALUE: usize = 4096;
const INVALID: Error = "Give each field a unique one-line name up to 64 bytes and a value up to 4 KB. Plain values stay on one line. Items hold up to 12 fields.";
const MASK: &str = "••••••••";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Field {
    name: String,
    value: String,
    private: bool,
}
impl Drop for Field {
    fn drop(&mut self) {
        self.name.zeroize();
        self.value.zeroize();
    }
}

pub(super) fn origin(fields: &[Field]) -> Option<&str> {
    let site = fields
        .iter()
        .find(|f| !f.private && f.name.eq_ignore_ascii_case("Website"))?;
    let origin = site.value.strip_suffix('/').unwrap_or(&site.value);
    let page = url::Url::parse(origin).ok()?;
    (page.scheme() == "https"
        && page.host().is_some()
        && page.origin().ascii_serialization() == origin)
        .then_some(origin)
}

pub(super) fn website(rows: &[Row], t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
    let present = rows.iter().any(|r| {
        r.name
            .read(cx)
            .text()
            .trim()
            .eq_ignore_ascii_case("Website")
    });
    line().flex_wrap().when(!present && rows.len()<MAX,|row|row.child(
        button("vault-login-website",t,"Add website",Weight::Plain).on_press(cx.listener(|me,_,window,cx|{
            me.change(cx,|s,cx|{
                let f=s.form.as_mut().filter(|f|f.kind==Kind::Login).ok_or("Reopen the login first.")?;
                if f.extras.len()>=MAX{return Err(INVALID);}
                let row=Row::new(false,cx);
                fill(&row.name,"Website",window,cx);
                window.focus(&row.value.focus_handle(cx), cx);
                f.extras.push(row);
                Ok(())
            });
        }))))
        .child(note(t,"Use the exact HTTPS site in the Website field, such as https://example.com. Include a custom port if needed. Leave out paths."))
        .into_any_element()
}

fn valid(f: &Field) -> bool {
    let name = !f.name.is_empty()
        && f.name.len() <= NAME
        && f.name.trim() == f.name
        && portable::acceptable(&f.name);
    let value = !f.value.trim().is_empty()
        && f.value.len() <= VALUE
        && if f.private {
            f.value.split('\n').all(portable::acceptable)
        } else {
            f.value.trim() == f.value && portable::acceptable(&f.value)
        };
    name && value
}

pub(super) fn validate(fields: &[Field]) -> Result<(), Error> {
    if fields.len() > MAX {
        return Err(INVALID);
    }
    for (i, f) in fields.iter().enumerate() {
        let lower = f.name.to_lowercase();
        if !valid(f) || fields[..i].iter().any(|o| o.name.to_lowercase() == lower) {
            return Err(INVALID);
        }
    }
    Ok(())
}

pub(super) struct Row {
    private: bool,
    name: Entity<TextInput>,
    value: Entity<TextInput>,
}
impl Row {
    fn new(private: bool, cx: &mut Context<VaultView>) -> Self {
        let name = input(cx, "Field name", "Field name");
        let value = if private {
            cx.new(|cx| {
                TextInput::new("Private value", cx)
                    .multi_line(3)
                    .spoken("Private field value")
                    .secure(true)
            })
        } else {
            input(cx, "Field value", "Value")
        };
        for f in [&name, &value] {
            cx.observe(f, |me, _, cx| me.touch(cx)).detach();
        }
        Self {
            private,
            name,
            value,
        }
    }
}

pub(super) fn rows(fields: &[Field], window: &Window, cx: &mut Context<VaultView>) -> Vec<Row> {
    fields
        .iter()
        .map(|f| {
            let row = Row::new(f.private, cx);
            fill(&row.name, &f.name, window, cx);
            fill(&row.value, &f.value, window, cx);
            row
        })
        .collect()
}

pub(super) fn collect(rows: &[Row], cx: &App) -> Result<Vec<Field>, Error> {
    let mut out = Vec::new();
    for row in rows {
        if row.name.read(cx).composing() || row.value.read(cx).composing() {
            return Err("Finish typing the field before saving.");
        }
        let name = row.name.read(cx).text().trim();
        let raw = row.value.read(cx).text();
        let value = if row.private { raw } else { raw.trim() };
        if name.is_empty() && value.trim().is_empty() {
            continue;
        }
        out.push(Field {
            name: name.to_owned(),
            value: value.to_owned(),
            private: row.private,
        });
    }
    validate(&out)?;
    Ok(out)
}

fn add(private: bool, cx: &mut Context<VaultView>, me: &mut VaultView) {
    me.change(cx, |s, cx| {
        let f = s.form.as_mut().ok_or("Reopen the item first.")?;
        if f.extras.len() >= MAX {
            return Err(INVALID);
        }
        f.extras.push(Row::new(private, cx));
        Ok(())
    });
}

pub(super) fn editor(rows: &[Row], t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
    let full = rows.len() >= MAX;
    let mut list = div().flex().flex_col().min_w_0().gap(px(8.)).child(
        line()
            .flex_wrap()
            .child(title(format!(
                "Additional fields · {} of {MAX}",
                rows.len()
            )))
            .child(
                button("vault-field-add", t, "Add field", Weight::Plain)
                    .disabled(full)
                    .on_press(cx.listener(|me, _, _, cx| add(false, cx, me))),
            )
            .child(
                button(
                    "vault-field-add-private",
                    t,
                    "Add private field",
                    Weight::Plain,
                )
                .disabled(full)
                .on_press(cx.listener(|me, _, _, cx| add(true, cx, me))),
            ),
    );
    for (i, row) in rows.iter().enumerate() {
        let label = if row.private {
            "Private field value"
        } else {
            "Field value"
        };
        list = list.child(
            line()
                .items_start()
                .child(div().w(px(160.)).flex_none().child(field(
                    t,
                    ("vault-field-name", i),
                    "Field name",
                    &row.name,
                )))
                .child(div().flex_1().min_w_0().child(field(
                    t,
                    ("vault-field-value", i),
                    label,
                    &row.value,
                )))
                .child(
                    button(("vault-field-remove", i), t, "Remove", Weight::Plain).on_press(
                        cx.listener(move |me, _, _, cx| {
                            me.change(cx, |s, _| {
                                let f = s.form.as_mut().ok_or("Reopen the item first.")?;
                                if i < f.extras.len() {
                                    f.extras.remove(i);
                                }
                                Ok(())
                            })
                        }),
                    ),
                ),
        );
    }
    list.child(note(t,"Plain fields are one line and show with the item. Private fields stay masked until you choose Show. Leave a row empty to skip it.")).into_any_element()
}

pub(super) fn shown(
    item: &Item,
    peek: Option<usize>,
    t: &'static Theme,
    cx: &Context<VaultView>,
) -> Option<AnyElement> {
    if item.fields.is_empty() {
        return None;
    }
    let id = item.id;
    let mut list = div().flex().flex_col().min_w_0().gap(px(4.));
    for (i, f) in item.fields.iter().enumerate() {
        let open = f.private && peek == Some(i);
        let value = if f.private && !open {
            MASK.to_owned()
        } else {
            f.value.clone()
        };
        let mut row = line()
            .items_start()
            .child(
                div()
                    .w(px(160.))
                    .flex_none()
                    .child(note(t, f.name.clone()).truncate()),
            )
            .child(div().flex_1().min_w_0().child(value));
        if f.private {
            row = row.child(
                button(
                    ("vault-field-show", i),
                    t,
                    if open { "Hide" } else { "Show" },
                    Weight::Plain,
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.change(cx, |s, _| {
                        if s.revealed(id) {
                            s.peek = if s.peek == Some(i) { None } else { Some(i) };
                        }
                        Ok(())
                    })
                })),
            );
        }
        list = list.child(row);
    }
    Some(list.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plain(name: &str, value: &str) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            private: false,
        }
    }
    fn hidden(name: &str, value: &str) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            private: true,
        }
    }

    #[test]
    fn bounded_unique_fields_with_distinct_plain_and_private_rules() {
        assert!(validate(&[]).is_ok());
        assert!(
            validate(&[
                plain("Member ID", "A-100"),
                hidden("Recovery", "line one\nline two")
            ])
            .is_ok()
        );
        assert!(validate(&[plain("Note", "line one\nline two")]).is_err());
        assert!(validate(&[plain("PIN", "1"), hidden("pin", "2")]).is_err());
        for bad in [
            plain("", "x"),
            plain("Name", ""),
            hidden("Name", "  \n "),
            plain(" Pad", "x"),
            plain("Name", " pad"),
            plain("Bidi\u{202e}", "x"),
            hidden("Tab", "a\tb"),
            hidden("Return", "a\r\nb"),
            plain(&"n".repeat(NAME + 1), "x"),
            hidden("Long", &"v".repeat(VALUE + 1)),
        ] {
            assert!(validate(std::slice::from_ref(&bad)).is_err());
        }
        assert!(
            validate(&[
                plain(&"n".repeat(NAME), "x"),
                hidden("Long", &"v".repeat(VALUE))
            ])
            .is_ok()
        );
        assert!(
            validate(
                &(0..MAX)
                    .map(|i| plain(&format!("F{i}"), "x"))
                    .collect::<Vec<_>>()
            )
            .is_ok()
        );
        assert!(
            validate(
                &(0..=MAX)
                    .map(|i| plain(&format!("F{i}"), "x"))
                    .collect::<Vec<_>>()
            )
            .is_err()
        );
    }

    fn item(fields: Vec<Field>) -> Item {
        Item {
            files: Vec::new(),
            fields,
            id: 0,
            group: 1,
            kind: Kind::Login,
            label: "Sample".into(),
            account: "user@example.invalid".into(),
            value: "synthetic".into(),
        }
    }

    #[test]
    fn older_records_round_trip_unchanged_and_new_fields_persist() {
        let old = r#"{"id":4,"group":1,"kind":"note","label":"Old","account":"","value":"kept"}"#;
        let record: Item = serde_json::from_str(old).unwrap();
        assert!(record.fields.is_empty());
        assert_eq!(serde_json::to_string(&record).unwrap(), old);
        let with = item(vec![
            plain("Member ID", "A-100"),
            hidden("Recovery", "synthetic secret"),
        ]);
        let text = serde_json::to_string(&with).unwrap();
        let back: Item = serde_json::from_str(&text).unwrap();
        assert!(back.fields == with.fields);
        assert!(
            serde_json::from_str::<Item>(
                &text.replace(r#""private":true"#, r#""private":true,"extra":1"#)
            )
            .is_err()
        );
        assert!(serde_json::from_str::<Item>(&text.replace(r#","private":false"#, "")).is_err());
    }

    #[test]
    fn edit_and_restore_both_reject_invalid_fields() {
        let mut d = Contents::default();
        assert!(d.save(item(vec![plain("Two", "a\nb")])).is_err());
        assert!(d.items.is_empty());
        d.save(item(vec![hidden("Recovery", "synthetic secret")]))
            .unwrap();
        let mut edit = item(vec![]);
        edit.id = d.items[0].id;
        d.save(edit).unwrap();
        assert!(d.items[0].fields.is_empty());
        let mut source = Contents::default();
        source
            .items
            .push(item(vec![plain("Dup", "1"), plain("dup", "2")]));
        let mut fine = item(vec![hidden("Recovery", "other")]);
        fine.label = "Other".into();
        source.items.push(fine);
        let preview = portable::merge(Contents::default(), source).unwrap();
        assert_eq!((preview.added, preview.invalid), (1, 1));
        assert!(preview.data.items[0].fields == vec![hidden("Recovery", "other")]);
    }

    #[test]
    fn restore_treats_changed_fields_as_a_conflict_not_a_duplicate() {
        let mut local = Contents::default();
        local.save(item(vec![hidden("Recovery", "one")])).unwrap();
        let mut same = Contents::default();
        same.save(item(vec![hidden("Recovery", "one")])).unwrap();
        let mut changed = Contents::default();
        changed.save(item(vec![hidden("Recovery", "two")])).unwrap();
        let a = portable::merge(local.clone(), same).unwrap();
        assert_eq!((a.duplicates, a.conflicts), (1, 0));
        let b = portable::merge(local, changed).unwrap();
        assert_eq!((b.duplicates, b.conflicts), (0, 1));
        assert_eq!(b.data.items[0].fields[0].value, "one");
    }

    #[test]
    fn private_values_stay_out_of_search_text_and_encrypted_backups() {
        let mut d = Contents::default();
        d.save(item(vec![
            plain("Member ID", "plainmarker"),
            hidden("Recovery", "secretmarker"),
        ]))
        .unwrap();
        assert!(!d.items[0].found_by("secretmarker"));
        let path = std::env::temp_dir().join(format!(
            "{}-extras-{:016x}.wovenvault",
            crate::product::PRODUCT,
            getrandom::u64().unwrap()
        ));
        let (store, _) = Store::open::<Contents>(
            path.clone(),
            "vault/extras".into(),
            crate::local_store::Secret::new(b"synthetic test passphrase".to_vec()),
            true,
            None,
        )
        .unwrap();
        let bytes = store.seal(&d).unwrap();
        for word in [b"secretmarker".as_slice(), b"plainmarker", b"Recovery"] {
            assert!(!bytes.windows(word.len()).any(|s| s == word));
        }
        _ = std::fs::remove_file(path);
    }
}
