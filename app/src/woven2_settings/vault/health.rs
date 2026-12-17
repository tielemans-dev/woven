use super::*;
use std::collections::HashMap;

struct Finding {
    index: usize,
    simple: bool,
    short: bool,
    used: usize,
}

pub(super) struct Review {
    checked: usize,
    warnings: Vec<Finding>,
}

fn simple(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() <= 4 {
        return true;
    }
    if [
        "password",
        "123456789",
        "qwerty",
        "letmein",
        "changeme",
        "welcome",
        "admin",
    ]
    .iter()
    .any(|base| {
        trimmed
            .get(..base.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(base))
            && trimmed[base.len()..]
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_punctuation())
    }) {
        return true;
    }
    let bytes = trimmed.as_bytes();
    (1..=4).any(|n| bytes[n..].iter().zip(bytes).all(|(a, b)| a == b))
}

impl Review {
    pub fn scan(data: &Contents) -> Self {
        let logins = || {
            data.items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.kind == Kind::Login)
        };
        let mut counts = HashMap::<&str, usize>::new();
        let mut checked = 0;
        for (_, item) in logins() {
            checked += 1;
            *counts.entry(&item.value).or_default() += 1;
        }
        let warnings = logins()
            .filter_map(|(index, item)| {
                let short = item.value.trim().chars().take(12).count() < 12;
                let simple = simple(&item.value);
                let used = counts[item.value.as_str()];
                (short || simple || used > 1).then_some(Finding {
                    index,
                    short,
                    simple,
                    used,
                })
            })
            .collect();
        Self { checked, warnings }
    }

    pub fn show(&self, s: &Session, t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
        let mut card=panel(t).child(line().child(heading("Password check"))
            .child(button("vault-health-close",t,"Done",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.change(cx,|s,_|{s.clear();Ok(())})))))
            .child(note(t,format!("{} logins checked across your vaults · {} to review",self.checked,self.warnings.len())))
            .child(note(t,concat!("This offline check looks for short, simple and repeated passwords. Breach reports are unavailable. ", env!("PRODUCT_TITLE"), " sends nothing to a service.")));
        if self.checked == 0 {
            card = card.child(note(t, "Save a login in this profile to check it here."));
        } else if self.warnings.is_empty() {
            card = card.child(note(t, "No issues found by these checks."));
        } else {
            card = card.child(note(
                t,
                "Change each password on the site, then update the saved login here.",
            ));
        }
        for (i, f) in self.warnings.iter().take(s.limit).enumerate() {
            let Some(item) = s.data.items.get(f.index) else {
                continue;
            };
            let id = item.id;
            let group = s
                .data
                .names
                .iter()
                .find(|(n, _)| *n == item.group)
                .map(|(_, n)| n.as_str())
                .unwrap_or_default();
            let mut labels = Vec::new();
            if f.used > 1 {
                labels.push(format!("Used in {} logins", f.used));
            }
            if f.short {
                labels.push("Under 12 characters".to_string());
            }
            if f.simple {
                labels.push("Simple pattern".to_string());
            }
            card = card.child(
                line()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(title(format!("{} · {group}", item.label)))
                            .child(note(t, labels.join("  ·  "))),
                    )
                    .child(
                        button(("vault-health-edit", i), t, "Edit login", Weight::Plain)
                            .on_press(cx.listener(move |v, _, window, cx| v.edit(id, window, cx))),
                    ),
            );
        }
        if self.warnings.len() > s.limit {
            card = card.child(
                button("vault-health-more", t, "Show more", Weight::Plain).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.change(cx, |s, _| {
                            s.limit += 20;
                            Ok(())
                        })
                    },
                )),
            );
        }
        card.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_login_reuse_across_groups_without_counting_non_password_items() {
        let mut d = Contents::default();
        let work = d.add_group("Work").unwrap();
        let mut save = |kind, group, text: &str| {
            d.save(Item {
                files: Vec::new(),
                fields: Vec::new(),
                id: 0,
                group,
                kind,
                value: text.to_owned(),
                label: "Example".into(),
                account: String::new(),
            })
            .unwrap()
        };
        for group in [1, work] {
            save(Kind::Login, group, "another example passphrase");
        }
        save(Kind::Api, work, "another example passphrase");
        save(Kind::Login, work, "密码密碼");
        save(Kind::Login, 1, "aaaaaaaabaaaaaa");
        save(Kind::Login, 1, "Password123456!");
        save(Kind::Note, 1, "pass");
        let review = Review::scan(&d);
        assert_eq!(review.checked, 5);
        assert_eq!(review.warnings.len(), 4);
        assert_eq!(review.warnings[0].used, 2);
        assert_eq!(review.warnings[1].used, 2);
        assert!(review.warnings[2].short);
        assert!(review.warnings[3].simple);
        assert!(simple("123412341234"));
        assert!(!simple("tangerine breeze on the lake"));
    }
}
