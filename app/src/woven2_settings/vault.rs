mod attachments;
mod extras;
mod health;
mod login;
mod portable;
mod recovery;
mod transfer;
use super::{
    Services,
    lock::{Lock, Locked},
    panels::*,
};
use crate::{
    agents,
    local_store::{Error, Store},
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Render, Task, Window, div, prelude::*, px,
};
use ring::hmac;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};
use zeroize::{Zeroize, Zeroizing};

const IDLE: [u16; 7] = [1, 2, 5, 10, 15, 30, 60];
const BAD_CODE: Error = "Enter the Base32 setup key from your authenticator.";
const TYPES: [Kind; 5] = [
    Kind::Login,
    Kind::Note,
    Kind::Identity,
    Kind::Api,
    Kind::Code,
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Login,
    Note,
    Identity,
    Api,
    Code,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Login => "Login",
            Self::Note => "Secure note",
            Self::Identity => "Identity",
            Self::Api => "API key",
            Self::Code => "Code",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Login => "Password",
            Self::Note => "Private text",
            Self::Identity => "Identifier",
            Self::Api => "Key",
            Self::Code => "Setup key · Base32, SHA-1, 30 seconds",
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: u64,
    group: u64,
    kind: Kind,
    label: String,
    account: String,
    value: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<attachments::Attachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fields: Vec<extras::Field>,
}
impl Item {
    fn validate(&self) -> Result<(), Error> {
        if self.label.trim().is_empty()
            || self.label.len() > 160
            || self.account.len() > 512
            || self.value.is_empty()
            || self.value.len() > 32768
        {
            return Err("Enter a name and a value. Keep the name short and the value below 32 KB.");
        }
        if !portable::acceptable(&self.label) || !portable::acceptable(&self.account) {
            return Err("Use a single line without hidden control characters.");
        }
        attachments::validate(&self.files)?;
        extras::validate(&self.fields)?;
        if self.kind == Kind::Code {
            _ = code(&self.value, 0)?;
        }
        Ok(())
    }
    fn found_by(&self, query: &str) -> bool {
        if query.starts_with("https://") {
            return self.matches_site(query.strip_suffix('/').unwrap_or(query));
        }
        query.is_empty()
            || format!("{} {} {}", self.kind.name(), self.label, self.account)
                .to_lowercase()
                .contains(query)
    }
}
impl Drop for Item {
    fn drop(&mut self) {
        self.value.zeroize();
        self.account.zeroize();
        self.label.zeroize();
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contents {
    idle: u16,
    next: u64,
    names: Vec<(u64, String)>,
    items: Vec<Item>,
}
impl Default for Contents {
    fn default() -> Self {
        Self {
            idle: 5,
            next: 2,
            names: vec![(1, "Personal".into())],
            items: Vec::new(),
        }
    }
}
impl Contents {
    fn add_group(&mut self, name: &str) -> Result<u64, Error> {
        let name = name.trim();
        if self.names.len() >= 32
            || name.is_empty()
            || name.len() > 96
            || !portable::acceptable(name)
        {
            return Err("Use a name of up to 96 bytes. You can have up to 32 vaults.");
        }
        if self
            .names
            .iter()
            .any(|(_, n)| n.to_lowercase() == name.to_lowercase())
        {
            return Err("A vault already has this name.");
        }
        let id = self.next;
        self.next = self
            .next
            .checked_add(1)
            .ok_or("No more items can be added.")?;
        self.names.push((id, name.to_string()));
        Ok(id)
    }
    fn save(&mut self, mut item: Item) -> Result<(), Error> {
        if !self.names.iter().any(|(id, _)| *id == item.group) {
            return Err("Choose a vault first.");
        }
        item.validate()?;
        if item.id != 0 {
            let target = self
                .items
                .iter_mut()
                .find(|i| i.id == item.id)
                .ok_or("This item was removed.")?;
            *target = item;
        } else {
            if self.items.len() >= 2000 {
                return Err("This vault is full.");
            }
            item.id = self.next;
            self.next = self
                .next
                .checked_add(1)
                .ok_or("No more items can be added.")?;
            self.items.push(item);
        }
        Ok(())
    }
}
fn code(text: &str, time: u64) -> Result<String, Error> {
    let mut key = Zeroizing::new(Vec::new());
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in text.trim().trim_end_matches('=').bytes() {
        let n = match c.to_ascii_uppercase() {
            b'A'..=b'Z' => c.to_ascii_uppercase() - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            b' ' | b'-' => continue,
            _ => return Err(BAD_CODE),
        };
        buffer = (buffer << 5) | u32::from(n);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            key.push((buffer >> bits) as u8);
        }
    }
    if key.len() < 10 || key.len() > 128 || bits >= 5 || buffer & ((1 << bits) - 1) != 0 {
        return Err(BAD_CODE);
    }
    let mac = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key),
        &(time / 30).to_be_bytes(),
    );
    let bytes = mac.as_ref();
    let i = (bytes[19] & 15) as usize;
    let value =
        u32::from_be_bytes(bytes[i..i + 4].try_into().map_err(|_| BAD_CODE)?) & i32::MAX as u32;
    Ok(format!("{:06}", value % 1_000_000))
}
fn generate() -> Result<Zeroizing<String>, Error> {
    const DIGITS: &[u8; 64] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%_-";
    let mut random = Zeroizing::new([0u8; 24]);
    getrandom::fill(&mut *random).map_err(|_| "Couldn’t generate a password.")?;
    Ok(Zeroizing::new(
        random
            .iter()
            .map(|b| DIGITS[(b & 63) as usize] as char)
            .collect(),
    ))
}

struct Session {
    profile: String,
    store: Store,
    data: Contents,
    group: u64,
    filter: Entity<TextInput>,
    reveal: Option<(u64, Instant, Task<()>)>,
    peek: Option<usize>,
    idle: Option<Task<()>>,
    confirm: Option<u64>,
    form: Option<Form>,
    adding: Option<Entity<TextInput>>,
    transfer: Option<transfer::Dialog>,
    health: Option<health::Review>,
    files: Option<attachments::Drawer>,
    status: Option<&'static str>,
    limit: usize,
}
struct Form {
    id: u64,
    group: u64,
    kind: Kind,
    name: Entity<TextInput>,
    account: Entity<TextInput>,
    secret: Entity<TextInput>,
    extras: Vec<extras::Row>,
}
impl Session {
    fn revealed(&self, id: u64) -> bool {
        self.reveal
            .as_ref()
            .is_some_and(|(n, until, _)| *n == id && Instant::now() < *until)
    }
    fn apply<T>(
        &mut self,
        edit: impl FnOnce(&mut Contents) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut data = self.data.clone();
        let value = edit(&mut data)?;
        self.store.save(&data)?;
        self.data = data;
        Ok(value)
    }
    fn clear(&mut self) {
        self.transfer = None;
        self.health = None;
        self.files = None;
        self.status = None;
        self.reveal = None;
        self.peek = None;
        self.confirm = None;
        self.adding = None;
        self.form = None;
        self.limit = 20;
    }
}
pub(super) struct VaultView {
    services: Services,
    owner: String,
    lock: Lock,
    pending: Option<portable::Mode>,
    pending_file: Option<attachments::Pending>,
    verification: Option<recovery::Check>,
    login: Option<login::Choice>,
    session: Option<Session>,
    error: Option<Error>,
}
impl Locked for VaultView {
    type Data = Contents;
    fn lock(&mut self) -> &mut Lock {
        &mut self.lock
    }
    fn validate(data: &Contents) -> Result<(), Error> {
        const BAD: Error = "Unexpected vault format. No data has been changed.";
        if !IDLE.contains(&data.idle)
            || data.names.len() > 32
            || data.items.len() > 2000
            || data.names.first().map(|g| g.0) != Some(1)
        {
            return Err(BAD);
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for (id, name) in &data.names {
            if *id == 0
                || *id >= data.next
                || !ids.insert(*id)
                || name.trim().is_empty()
                || name.len() > 96
                || !portable::acceptable(name)
                || !names.insert(name.trim().to_lowercase())
            {
                return Err(BAD);
            }
        }
        for item in &data.items {
            if item.id == 0
                || item.id >= data.next
                || !ids.insert(item.id)
                || !data.names.iter().any(|g| g.0 == item.group)
            {
                return Err(BAD);
            }
            item.validate().map_err(|_| BAD)?;
        }
        Ok(())
    }
    fn ready(
        &mut self,
        profile: String,
        mut store: Store,
        data: Contents,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.profile(cx)? != profile || self.session.is_some() {
            return Err("Return to the original profile and try again.");
        }
        if store.size() == 0 {
            if self.resuming() {
                return Err(
                    "The original vault is missing. Cancel and check the file before continuing.",
                );
            }
            store.save(&data)?;
        }
        let group = data.names[0].0;
        let filter = input(cx, "Find items", "Name, account or HTTPS site");
        cx.observe(&filter, |me, _, cx| {
            if let Some(s) = me.session.as_mut() {
                s.reveal = None;
                s.peek = None;
                s.limit = 20;
            }
            me.touch(cx);
            cx.notify();
        })
        .detach();
        let mut session = Session {
            profile,
            store,
            data,
            group,
            filter,
            reveal: None,
            peek: None,
            idle: None,
            confirm: None,
            form: None,
            adding: None,
            health: None,
            files: None,
            transfer: self
                .pending
                .take()
                .map(|mode| transfer::Dialog::new(mode, cx)),
            status: None,
            limit: 20,
        };
        if let Some(request) = self.pending_file.take() {
            session.files = Some(attachments::Drawer::resume(request, &session)?);
        }
        if let Some(choice) = &self.login {
            choice.check(&session)?;
            self.check_login(&choice.request, cx)?;
        }
        self.session = Some(session);
        self.touch(cx);
        Ok(())
    }
}
impl VaultView {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |me, _, cx| {
                if let Some(choice) = &me.login
                    && me.check_login(&choice.request, cx).is_err()
                {
                    me.close(cx);
                } else if me.session.is_some() {
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            services,
            owner: String::new(),
            lock: Lock::new(cx),
            pending: None,
            pending_file: None,
            verification: None,
            login: None,
            session: None,
            error: None,
        }
    }
    fn profile(&self, cx: &App) -> Result<String, Error> {
        let space = self.services.app.front_space(cx);
        agents::global(cx)
            .ok_or("This window can’t open vaults.")?
            .read(cx)
            .library_profile(space)
    }
    fn resuming(&self) -> bool {
        self.login.is_some() || self.pending_file.is_some() || self.pending.is_some()
    }
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(choice) = self.login.take() {
            let request = choice.request;
            cx.defer(move |cx| {
                if let Some(a) = agents::global(cx) {
                    a.update(cx, |v, cx| v.decline_vault_login(&request, cx));
                }
            });
        }
        self.verification = None;
        self.pending = None;
        self.pending_file = None;
        self.session = None;
        self.error = None;
        self.lock = Lock::new(cx);
        cx.notify();
    }
    fn touch(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        let delay = Duration::from_secs(u64::from(s.data.idle) * 60);
        s.idle = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(delay).await;
            _ = me.update(cx, |v, cx| v.close(cx));
        }));
    }
    fn change(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Session, &mut Context<Self>) -> Result<(), Error>,
    ) {
        if self.profile(cx).as_ref().ok() != Some(&self.owner) {
            self.close(cx);
            return;
        }
        if let Some(s) = &mut self.session {
            self.error = edit(s, cx).err();
            self.touch(cx);
            cx.notify();
        }
    }
    fn edit(&mut self, id: u64, window: &Window, cx: &mut Context<Self>) {
        self.change(cx, |s, cx| {
            s.clear();
            let name = input(cx, "Item name", "Name");
            let account = input(cx, "Account", "Account or site, optional");
            let secret = cx.new(|cx| {
                TextInput::new("Protected value", cx)
                    .multi_line(4)
                    .spoken("Protected value")
                    .secure(true)
            });
            let (mut group, mut kind, mut rows) = (s.group, Kind::Login, Vec::new());
            if id != 0 {
                let item = s
                    .data
                    .items
                    .iter()
                    .find(|v| v.id == id)
                    .ok_or("Select an item.")?;
                group = item.group;
                kind = item.kind;
                fill(&name, &item.label, window, cx);
                fill(&account, &item.account, window, cx);
                fill(&secret, &item.value, window, cx);
                rows = extras::rows(&item.fields, window, cx);
            }
            for field in [&name, &account, &secret] {
                cx.observe(field, |me, _, cx| me.touch(cx)).detach();
            }
            s.form = Some(Form {
                id,
                group,
                kind,
                name,
                account,
                secret,
                extras: rows,
            });
            Ok(())
        });
    }
    fn reveal(&mut self, id: u64, cx: &mut Context<Self>) {
        self.change(cx, |s, cx| {
            s.peek = None;
            if s.reveal.take().is_some_and(|(open, _, _)| open == id) {
                return Ok(());
            }
            let item = s
                .data
                .items
                .iter()
                .find(|v| v.id == id)
                .ok_or("Select an item.")?;
            let mut duration = Duration::from_secs(10);
            if item.kind == Kind::Code {
                let elapsed = chrono::Utc::now().timestamp_millis().rem_euclid(30_000) as u64;
                duration = duration.min(Duration::from_millis(30_000 - elapsed));
            }
            let until = Instant::now() + duration;
            let timer = cx.spawn(async move |me, cx| {
                cx.background_executor()
                    .timer(until.saturating_duration_since(Instant::now()))
                    .await;
                _ = me.update(cx, |me, cx| {
                    if let Some(s) = &mut me.session
                        && s.reveal
                            .as_ref()
                            .is_some_and(|(n, expires, _)| *n == id && *expires == until)
                    {
                        s.reveal = None;
                        s.peek = None;
                        cx.notify();
                    }
                });
            });
            s.reveal = Some((id, until, timer));
            Ok(())
        });
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |s, cx| {
            let f = s.form.as_ref().ok_or("Reopen the item first.")?;
            if [&f.name, &f.account, &f.secret]
                .iter()
                .any(|v| v.read(cx).composing())
            {
                return Ok(());
            }
            let files = s
                .data
                .items
                .iter()
                .find(|it| it.id == f.id)
                .map(|it| it.files.clone())
                .unwrap_or_default();
            let fields = extras::collect(&f.extras, cx)?;
            let item = Item {
                files,
                fields,
                id: f.id,
                group: f.group,
                kind: f.kind,
                label: f.name.read(cx).text().trim().to_owned(),
                account: f.account.read(cx).text().trim().to_owned(),
                value: f.secret.read(cx).text().to_string(),
            };
            let group = item.group;
            s.apply(|d| d.save(item))?;
            s.group = group;
            s.clear();
            Ok(())
        });
    }
    fn editor(&self, t: &'static Theme, s: &Session, f: &Form, cx: &Context<Self>) -> AnyElement {
        let mut types = line().flex_wrap();
        for (i, kind) in TYPES.into_iter().enumerate() {
            types = types.child(
                button(
                    ("vault-type", i),
                    t,
                    kind.name(),
                    if f.kind == kind {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |v, _, _, cx| {
                    v.change(cx, |s, _| {
                        if let Some(f) = &mut s.form {
                            f.kind = kind;
                        }
                        Ok(())
                    })
                })),
            );
        }
        let mut names = line().flex_wrap();
        for (i, (id, name)) in s.data.names.iter().enumerate() {
            let id = *id;
            names = names.child(
                button(
                    ("vault-to", i),
                    t,
                    name.clone(),
                    if f.group == id {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |v, _, _, cx| {
                    v.change(cx, |s, _| {
                        if let Some(f) = &mut s.form {
                            f.group = id;
                        }
                        Ok(())
                    })
                })),
            );
        }
        let mut form = panel(t)
            .child(
                line()
                    .child(heading(if f.id == 0 { "New item" } else { "Edit item" }))
                    .child(button("vault-cancel", t, "Cancel", Weight::Plain).on_press(
                        cx.listener(|me, _, _, cx| {
                            me.change(cx, |s, _| {
                                s.clear();
                                Ok(())
                            })
                        }),
                    ))
                    .child(
                        button("vault-save", t, "Save", Weight::Quiet)
                            .on_press(cx.listener(|me, _, _, cx| me.save(cx))),
                    ),
            )
            .child(types)
            .child(field(t, "vault-name", "Item name", &f.name))
            .child(field(t, "vault-account", "Account", &f.account))
            .child(
                line()
                    .child(title(f.kind.label()))
                    .when(f.kind == Kind::Login, |el| {
                        el.child(
                            button("vault-generate", t, "Generate 24 characters", Weight::Plain)
                                .on_press(cx.listener(|me, _, window, cx| {
                                    me.change(cx, |s, cx| {
                                        if let Some(f) = &s.form {
                                            fill(&f.secret, &generate()?, window, cx);
                                        }
                                        Ok(())
                                    })
                                })),
                        )
                    }),
            )
            .child(field(t, "vault-value", "Protected value", &f.secret))
            .child(extras::editor(&f.extras, t, cx));
        if f.kind == Kind::Login {
            form = form.child(extras::website(&f.extras, t, cx)).child(note(
                t,
                "Saving updates only the vault. Set the same password on the site yourself.",
            ));
        }
        if s.data.names.len() > 1 {
            form = form.child(names);
        }
        form.into_any_element()
    }
    fn view(&self, t: &'static Theme, s: &Session, cx: &Context<Self>) -> AnyElement {
        let protection = if s.store.protected() {
            "Passphrase and Keychain"
        } else {
            "Passphrase"
        };
        let mut head = panel(t)
            .child(
                line()
                    .child(heading(format!("{}  ·  {protection}", self.owner)))
                    .child(
                        button("vault-lock", t, "Lock now", Weight::Quiet)
                            .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
                    ),
            )
            .children(self.error.map(|e| note(t, e)));
        if let Some(choice) = &self.login {
            return head.child(choice.review(t, s, cx)).into_any_element();
        }
        if let Some(files) = &s.files {
            return div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(14.))
                .child(head)
                .child(files.show(s, t, cx))
                .into_any_element();
        }
        if let Some(review) = &s.health {
            return div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(14.))
                .child(head)
                .child(review.show(s, t, cx))
                .into_any_element();
        }
        if let Some(dialog) = &s.transfer {
            return div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(14.))
                .child(head)
                .child(dialog.show(t, cx))
                .into_any_element();
        }
        if s.form.is_none() {
            if let Some(status) = s.status {
                head = head.child(note(t, status));
            }
            let mut times = line().flex_wrap().child(title("Lock after"));
            for minutes in IDLE {
                let count = format!("{minutes}m");
                times = times.child(
                    button(
                        ("vault-idle", minutes as usize),
                        t,
                        count,
                        if s.data.idle == minutes {
                            Weight::Quiet
                        } else {
                            Weight::Plain
                        },
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.change(cx, |s, _| {
                            s.apply(|d| {
                                d.idle = minutes;
                                Ok(())
                            })
                        })
                    })),
                );
            }
            head=head.children(self.login_requests(t,s,cx)).child(times).child(self.transfers(t,cx)).child(note(t,"Locks when you leave Vault or this window loses focus. Items stay separate from website autofill. A task can only use a vault login when you choose it and confirm once."));
        }
        let root = div().flex().flex_none().flex_col().gap(px(14.)).child(head);
        if let Some(form) = &s.form {
            return root.child(self.editor(t, s, form, cx)).into_any_element();
        }
        let mut bar = line().flex_wrap();
        for (i, (id, name)) in s.data.names.iter().enumerate() {
            let id = *id;
            bar = bar.child(
                button(
                    ("vault-select", i),
                    t,
                    name.clone(),
                    if s.group == id {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, window, cx| {
                    me.change(cx, |s, cx| {
                        s.clear();
                        s.group = id;
                        fill(&s.filter, "", window, cx);
                        Ok(())
                    })
                })),
            );
        }
        bar = bar.child(
            button("vault-create", t, "New vault", Weight::Plain).on_press(cx.listener(
                |me, _, _, cx| {
                    me.change(cx, |s, cx| {
                        s.clear();
                        s.adding = Some(input(cx, "Vault name", "Vault name"));
                        Ok(())
                    })
                },
            )),
        );
        let mut list = panel(t).child(bar);
        if let Some(field_name) = &s.adding {
            list = list
                .child(note(t, "Vaults in this profile share one lock."))
                .child(
                    line()
                        .child(div().flex_1().min_w_0().child(field(
                            t,
                            "vault-group-name",
                            "Vault name",
                            field_name,
                        )))
                        .child(
                            button("vault-stop-create", t, "Cancel", Weight::Plain).on_press(
                                cx.listener(|me, _, _, cx| {
                                    me.change(cx, |s, _| {
                                        s.clear();
                                        Ok(())
                                    })
                                }),
                            ),
                        )
                        .child(
                            button("vault-create-save", t, "Create", Weight::Quiet).on_press(
                                cx.listener(|me, _, window, cx| {
                                    me.change(cx, |s, cx| {
                                        let value = s
                                            .adding
                                            .as_ref()
                                            .ok_or("Enter a name.")?
                                            .read(cx)
                                            .text()
                                            .to_string();
                                        s.group = s.apply(|d| d.add_group(&value))?;
                                        s.clear();
                                        fill(&s.filter, "", window, cx);
                                        Ok(())
                                    })
                                }),
                            ),
                        ),
                );
        }
        list = list.child(
            line()
                .child(div().flex_1().min_w_0().child(search_field(
                    t,
                    "vault-filter",
                    "Find items",
                    &s.filter,
                )))
                .children(self.site_filter(t, s, cx))
                .child(
                    button("vault-new", t, "New item", Weight::Quiet)
                        .on_press(cx.listener(|me, _, window, cx| me.edit(0, window, cx))),
                ),
        );
        let query = s.filter.read(cx).text().trim().to_lowercase();
        let mut shown = 0;
        let mut total = 0;
        for item in &s.data.items {
            if item.group != s.group {
                continue;
            }
            total += 1;
            if !item.found_by(&query) {
                continue;
            }
            if shown >= s.limit {
                list = list.child(
                    button("vault-more", t, "Show more", Weight::Plain).on_press(cx.listener(
                        |me, _, _, cx| {
                            me.change(cx, |s, _| {
                                s.limit += 20;
                                Ok(())
                            })
                        },
                    )),
                );
                break;
            }
            let id = item.id;
            let visible = s.revealed(id);
            list = list.child(
                ruled(t)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(title(item.label.clone()))
                            .child(note(
                                t,
                                if item.account.is_empty() {
                                    item.kind.name().to_owned()
                                } else {
                                    format!("{} · {}", item.kind.name(), item.account)
                                },
                            )),
                    )
                    .child(
                        button(
                            ("vault-reveal", shown),
                            t,
                            if visible { "Hide" } else { "Show" },
                            Weight::Quiet,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| me.reveal(id, cx))),
                    )
                    .child(
                        button(
                            ("vault-files", shown),
                            t,
                            if item.files.is_empty() {
                                "Files".to_string()
                            } else {
                                format!("Files · {}", item.files.len())
                            },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| me.show_files(id, cx))),
                    )
                    .child(
                        button(("vault-edit", shown), t, "Edit", Weight::Plain).on_press(
                            cx.listener(move |me, _, window, cx| me.edit(id, window, cx)),
                        ),
                    )
                    .child(
                        button(("vault-delete", shown), t, "Delete", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.change(cx, |s, _| {
                                    s.clear();
                                    s.confirm = Some(id);
                                    Ok(())
                                })
                            }),
                        ),
                    ),
            );
            if visible {
                let value = if item.kind == Kind::Code {
                    code(&item.value, chrono::Utc::now().timestamp() as u64).unwrap_or_default()
                } else {
                    item.value.clone()
                };
                list = list
                    .child(div().min_w_0().child(value))
                    .children(extras::shown(item, s.peek, t, cx))
                    .child(note(t, "Hides automatically within 10 seconds."));
            }
            shown += 1;
        }
        if shown == 0 {
            list = list.child(note(
                t,
                if total == 0 {
                    "No items in this vault yet."
                } else {
                    "No results."
                },
            ));
        }
        if total == 0 && s.group != 1 {
            let id = s.group;
            list = list.child(
                button(
                    "vault-remove-empty",
                    t,
                    "Delete empty vault…",
                    Weight::Plain,
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.change(cx, |s, _| {
                        s.clear();
                        s.confirm = Some(id);
                        Ok(())
                    })
                })),
            );
        }
        if let Some(id) = s.confirm {
            let name = s
                .data
                .items
                .iter()
                .find(|v| v.id == id)
                .map(|v| v.label.clone())
                .or_else(|| {
                    s.data
                        .names
                        .iter()
                        .find(|(i, _)| *i == id)
                        .map(|(_, n)| n.clone())
                })
                .unwrap_or_default();
            list =
                list.child(
                    line()
                        .child(title(format!("Permanently delete {name}?")))
                        .child(button("vault-no", t, "Cancel", Weight::Plain).on_press(
                            cx.listener(|me, _, _, cx| {
                                me.change(cx, |s, _| {
                                    s.confirm = None;
                                    Ok(())
                                })
                            }),
                        ))
                        .child(button("vault-yes", t, "Delete", Weight::Quiet).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.change(cx, |s, _| {
                                    if s.confirm != Some(id) {
                                        return Err("Review the item again.");
                                    }
                                    s.apply(|d| {
                                        if id != 1 && !d.items.iter().any(|v| v.group == id) {
                                            d.names.retain(|(n, _)| *n != id);
                                        }
                                        d.items.retain(|v| v.id != id);
                                        Ok(())
                                    })?;
                                    if !s.data.names.iter().any(|(i, _)| *i == s.group) {
                                        s.group = 1;
                                    }
                                    s.clear();
                                    Ok(())
                                })
                            }),
                        )),
                );
        }
        root.child(list).into_any_element()
    }
}
impl Render for VaultView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let Ok(profile) = self.profile(cx) else {
            if !self.owner.is_empty() {
                self.owner.clear();
                self.close(cx);
            }
            return note(t, "Use a regular window to manage your vaults.").into_any_element();
        };
        if self.owner != profile {
            if !self.owner.is_empty() {
                self.close(cx);
            }
            self.owner = profile.clone();
        }
        if let Some(s) = self.session.as_ref().filter(|s| s.profile == profile) {
            return self.view(t, s, cx);
        }
        if let Some(check) = &self.verification {
            return check.view(t, cx);
        }
        let Some((path, sign_in)) = agents::global(cx).and_then(|a| {
            let a = a.read(cx);
            Some((
                a.local_path("Vault", &profile).ok()?,
                a.document_bound_sign_in(),
            ))
        }) else {
            return note(t, "Vault storage is unavailable.").into_any_element();
        };
        if self.resuming() && !matches!(path.try_exists(), Ok(true)) {
            self.close(cx);
            self.error =
                Some("The original vault is unavailable. Check the file before continuing.");
        }
        let description = if sign_in {
            "Agents can’t read these items. Browser autofill is separate. You can choose a login for a single approved sign-in."
        } else {
            "Agents can’t read these items. Browser autofill is separate. Sign in yourself when an agent needs help."
        };
        let lock = self
            .lock
            .show(t, &profile, path, "Local vaults", description, cx);
        if let Some(choice) = &self.login {
            return div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(10.))
                .child(choice.unlock(t, cx))
                .child(lock)
                .into_any_element();
        }
        if self.pending.is_some() || self.pending_file.is_some() {
            return div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(10.))
                .child(
                    line()
                        .child(title("Unlock again to continue with the chosen file."))
                        .child(
                            button("vault-pending-cancel", t, "Cancel", Weight::Plain)
                                .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
                        ),
                )
                .child(lock)
                .into_any_element();
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(10.))
            .children(self.error.map(|why| note(t, why)))
            .child(lock)
            .child(
                line()
                    .child(
                        button("vault-verify-backup", t, "Verify a backup…", Weight::Quiet)
                            .on_press(cx.listener(|me, _, _, cx| me.pick_backup_check(cx))),
                    )
                    .child(note(t, "Use just the file and its backup passphrase.")),
            )
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_totp_vector_and_invalid_material() {
        let key = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(code(key, 59).unwrap(), "287082");
        assert_eq!(code(key, 1111111109).unwrap(), "081804");
        assert!(code("short", 2).is_err());
        assert!(code("GEZDGNBVGY3TQOJQ?", 3).is_err());
        assert_eq!(generate().unwrap().len(), 24);
    }
    #[test]
    fn reopening_refuses_overlapping_identifiers_missing_groups_and_invalid_extras() {
        let mut d = Contents::default();
        d.save(Item {
            files: Vec::new(),
            fields: Vec::new(),
            id: 0,
            group: 1,
            kind: Kind::Login,
            label: "Camera".into(),
            account: String::new(),
            value: "Test".into(),
        })
        .unwrap();
        assert!(VaultView::validate(&d).is_ok());
        d.items[0].id = 1;
        assert!(VaultView::validate(&d).is_err());
        d.items[0].id = 2;
        d.items[0].group = 2;
        assert!(VaultView::validate(&d).is_err());
        d.items[0].group = 1;
        d.items[0].fields=serde_json::from_str(r#"[{"name":"First","private":false,"value":"one"},{"name":"FIRST","private":true,"value":"two"}]"#).unwrap();
        assert!(VaultView::validate(&d).is_err());
    }
    #[test]
    fn names_and_items_stay_local_to_their_group() {
        let mut d = Contents::default();
        let group = d.add_group("Research").unwrap();
        assert!(d.add_group("research").is_err());
        let item = |group| Item {
            files: Vec::new(),
            fields: Vec::new(),
            id: 0,
            group,
            kind: Kind::Note,
            label: "Sample".into(),
            account: String::new(),
            value: "Private".into(),
        };
        assert!(d.save(item(123)).is_err());
        d.save(item(group)).unwrap();
        assert_eq!(d.items.len(), 1);
        assert_eq!(d.items[0].group, group);
    }
}
