use super::panels::*;
use crate::account::{self, Choice, Device, Problem, State, Status, Synced};
use gpui::{
    AnyElement, App, Context, Entity, Focusable, Render, SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Duration;
use woven_text_input::TextInput;
use woven_ui::{
    button::Weight,
    icon::{Icon, icon},
    settings::action as button,
    settings::{primary_action, section, setting_row},
    tokens::Theme,
};
use zeroize::Zeroizing;

const INCOMPLETE: &str = "The server didn’t confirm the device list. Refresh to check again.";

fn server_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || url.host().is_none()
        || url.port() == Some(0)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
        || raw
            .split_once("://")?
            .1
            .trim_end_matches('/')
            .contains(['@', '/'])
    {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

pub(super) fn configured(state: &State) -> bool {
    server_address(&state.server).as_deref() == Some(state.server.as_ref())
}

fn product_server(state: &State) -> bool {
    !state.server.is_empty() && state.server.as_ref() == env!("SYNC_SERVER").trim_end_matches('/')
}

fn problem(problem: Problem) -> &'static str {
    match problem {
        Problem::WrongWords => "Those recovery words don’t match. Check the server and try again.",
        Problem::Declined => "The other device declined the request.",
        Problem::Expired => "Pairing expired. Start a new request.",
        Problem::Removed => "This device was removed. Its local data is still here.",
        Problem::Server => {
            "The server didn’t complete the request. Check the address and connection."
        }
    }
}

fn identity(state: &State) -> (Status, SharedString, SharedString) {
    (state.status, state.server.clone(), state.email.clone())
}

fn valid_roster(peers: &[Device]) -> bool {
    let mut ids = std::collections::HashSet::new();
    peers.len() <= 256
        && peers.iter().filter(|d| d.current).count() == 1
        && peers.iter().all(|d| {
            !d.id.trim().is_empty()
                && d.id.len() <= 256
                && !matches!(d.id.as_ref(), "." | "..")
                && !d
                    .id
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '/' | '\\'))
                && ids.insert(d.id.as_ref())
        })
}

fn label(d: &Device) -> String {
    let name = account::given(&d.name);
    let os = account::given(&d.os);
    let name = if name.is_empty() {
        "Unnamed device"
    } else {
        &name
    };
    if os.is_empty() {
        name.to_owned()
    } else {
        format!("{name} · {os}")
    }
}

#[derive(Default)]
struct Roster {
    peers: Vec<Device>,
    pending: Option<SharedString>,
    checking: Option<Rc<()>>,
    removing: Option<SharedString>,
    note: Option<&'static str>,
}

impl Roster {
    fn choose(&mut self, peer: &Device) {
        if self.checking.is_none() && !peer.current && self.peers.contains(peer) {
            self.pending = Some(peer.id.clone());
        }
    }

    fn begin(&mut self, remove: Option<&Device>) -> Option<Rc<()>> {
        if self.checking.is_some() {
            return None;
        }
        if let Some(peer) = remove
            && (peer.current
                || self.pending.as_ref() != Some(&peer.id)
                || !self.peers.contains(peer))
        {
            return None;
        }
        let token = Rc::new(());
        self.checking = Some(token.clone());
        self.removing = remove.map(|device| device.id.clone());
        self.pending = None;
        self.note = None;
        Some(token)
    }

    fn receive(&mut self, peers: Vec<Device>) {
        if self.checking.take().is_none() {
            return;
        }
        if !valid_roster(&peers) {
            *self = Self {
                note: Some(INCOMPLETE),
                ..Self::default()
            };
            return;
        }
        self.note = self.removing.take().map(|id| {
            if peers.iter().any(|peer| peer.id == id) {
                "The device is still connected. Check the server before retrying."
            } else {
                "The server no longer lists that device."
            }
        });
        self.peers = peers;
    }

    fn timeout(&mut self, token: &Rc<()>) -> bool {
        if !self
            .checking
            .as_ref()
            .is_some_and(|ticket| Rc::ptr_eq(ticket, token))
        {
            return false;
        }
        *self = Self {
            note: Some(INCOMPLETE),
            ..Self::default()
        };
        true
    }
}

pub(super) struct Devices {
    host: Rc<dyn account::Host>,
    owner: (Status, SharedString, SharedString),
    server: Option<Entity<TextInput>>,
    words: Option<Entity<TextInput>>,
    activity: Option<account::Activity>,
    roster: Roster,
    message: Option<&'static str>,
}

impl Devices {
    pub fn new(host: Rc<dyn account::Host>, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Synced>(|me, cx| {
            let next = identity(&account::synced(cx));
            me.activity = None;
            if me.owner != next {
                me.reset(cx);
                me.owner = next;
            }
            cx.notify();
        })
        .detach();
        Self {
            host,
            owner: identity(&account::synced(cx)),
            server: None,
            words: None,
            activity: None,
            roster: Roster::default(),
            message: None,
        }
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.server = None;
        self.words = None;
        self.activity = None;
        self.roster = Roster::default();
        self.message = None;
        cx.notify();
    }

    fn connected(&self, cx: &App) -> bool {
        self.owner.0 == Status::On && self.owner == identity(&account::synced(cx))
    }

    pub fn receive(&mut self, devices: Vec<Device>, cx: &mut Context<Self>) {
        if self.connected(cx) {
            self.roster.receive(devices);
            cx.notify();
        }
    }

    fn request(&mut self, remove: Option<&Device>, cx: &mut Context<Self>) {
        if !self.connected(cx) {
            return;
        }
        let Some(token) = self.roster.begin(remove) else {
            return;
        };
        match remove {
            None => self.host.read_devices(),
            Some(peer) => self.host.remove_device(&peer.id),
        };
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(20))
                .await;
            _ = view.update(cx, |v, cx| {
                if v.roster.timeout(&token) {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn save(&mut self, forget: bool, cx: &mut Context<Self>) {
        let now = account::synced(cx);
        if now.status != Status::SignedOut || self.owner != identity(&now) {
            return;
        }
        let value = if forget {
            Some(String::new())
        } else {
            let Some(editor) = &self.server else { return };
            if editor.read(cx).composing() {
                return;
            }
            server_address(editor.read(cx).text())
        };
        self.message = Some(match value {
            None => {
                "Use just the HTTPS address, like https://sync.example.org. HTTP works only on this computer."
            }
            Some(address) if self.host.set_server(&address) => {
                self.server = None;
                if forget {
                    "Server address removed."
                } else {
                    "Server saved. Sign in when you’re ready."
                }
            }
            Some(_) => concat!(env!("PRODUCT_TITLE"), " couldn’t save that server."),
        });
        cx.notify();
    }

    fn signed_out(&self, t: &'static Theme, state: &State, cx: &mut Context<Self>) -> AnyElement {
        if let Some(editor) = &self.server {
            return panel(t)
                .child(title("Sync server address"))
                .child(note(t, "Only use a server you trust. Saving checks its sign-in options but doesn’t sign you in."))
                .child(field(t, "device-server", "Sync server", editor))
                .children(self.message.map(|message| note(t, message)))
                .child(line().justify_end()
                    .child(button("device-cancel-server", t, "Cancel", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| {
                            me.server = None;
                            me.message = None;
                            cx.notify();
                        })))
                    .child(primary_action("device-save", t, "Save server", None)
                        .on_press(cx.listener(|me, _, _, cx| me.save(false, cx)))))
                .into_any_element();
        }
        let available = configured(state);
        let hosted = available && product_server(state);
        let saved = !state.default_server && !state.server.is_empty();
        let heading = if hosted {
            concat!(env!("PRODUCT_TITLE"), " account")
        } else {
            "Browser sync"
        };
        let sign_in = if available {
            let expected = identity(state);
            let (id, label) = if hosted {
                (
                    "device-sign-in",
                    concat!("Sign in to ", env!("PRODUCT_TITLE")),
                )
            } else {
                ("device-connect", "Sign in to server")
            };
            Some(
                primary_action(id, t, label, None)
                    .on_press(cx.listener(move |me, _, _, cx| {
                        let now = account::synced(cx);
                        if me.server.is_none()
                            && now.status == Status::SignedOut
                            && identity(&now) == expected
                            && configured(&now)
                        {
                            me.host.sign_in();
                        }
                    }))
                    .into_any_element(),
            )
        } else {
            None
        };
        let edit = if saved {
            "Change server…"
        } else {
            "Use my own server…"
        };
        let mut actions = line().flex_wrap().child(
            button("device-edit-server", t, edit, Weight::Quiet).on_press(cx.listener(
                |me, _, window, cx| {
                    let current = account::synced(cx);
                    if current.status != Status::SignedOut || identity(&current) != me.owner {
                        return;
                    }
                    let editor = input(cx, "Sync server", "https://sync.example.org");
                    if !current.default_server && configured(&current) {
                        fill(&editor, &current.server, window, cx);
                    }
                    window.focus(&editor.focus_handle(cx), cx);
                    me.server = Some(editor);
                    me.message = None;
                    cx.notify();
                },
            )),
        );
        if saved {
            let reset = if env!("SYNC_SERVER").is_empty() {
                "Remove server"
            } else {
                "Use default server"
            };
            actions = actions.child(
                button("device-forget", t, reset, Weight::Plain)
                    .on_press(cx.listener(|me, _, _, cx| me.save(true, cx))),
            );
        }
        let server = if hosted && !saved {
            concat!(env!("PRODUCT_TITLE"), " (default)").to_owned()
        } else if available || saved {
            state.server.to_string()
        } else {
            "Choose a sync server to get started.".to_owned()
        };
        let summary = setting_row(
            t,
            "device-account",
            heading,
            Some("Sync off · End-to-end encrypted".into()),
            Some(icon(Icon::Sync, 21., t.ink2).into_any_element()),
            sign_in,
        );
        let server_row = setting_row(
            t,
            "device-server-row",
            "Sync server",
            Some(server),
            None,
            Some(actions.into_any_element()),
        );
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(note(
                t,
                "Sync your Spaces, open tabs and saved passwords across devices.",
            ))
            .child(section(
                t,
                None,
                vec![summary.into_any_element(), server_row.into_any_element()],
            ))
            .children(state.problem.map(|issue| note(t, problem(issue))))
            .children(self.message.map(|message| note(t, message)))
            .into_any_element()
    }

    fn link(&mut self, t: &'static Theme, state: &State, cx: &mut Context<Self>) -> AnyElement {
        let pairing = state.status == Status::Pairing;
        let mut section = panel(t).child(heading("Connect this device"));
        if pairing {
            let code = state.code.as_ref();
            if code.len() == 6 && code.bytes().all(|c| c.is_ascii_digit()) {
                section = section.child(title(account::grouped(code))).child(note(
                    t,
                    "Approve only if your other device shows the same six digits.",
                ));
            } else {
                section = section.child(note(t, "Waiting for a device you already trust…"));
            }
            section = section.child(line().justify_end().child(
                button("device-stop-pair", t, "Cancel pairing", Weight::Plain).on_press(
                    cx.listener(|me, _, _, cx| {
                        if account::synced(cx).status == Status::Pairing {
                            me.host.cancel();
                        }
                    }),
                ),
            ));
        } else if let Some(words) = self.words.clone() {
            section=section.child(note(t,"Enter the 24 recovery words for this server. Only this device uses them to unlock your synced data."))
                .child(field(t,"device-words","Recovery words",&words))
                .child(line().justify_end()
                    .child(button("device-no-words",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.words=None;me.message=None;cx.notify();})))
                    .child(button("device-unlock",t,"Unlock sync",Weight::Quiet).on_press(cx.listener(|me,_,window,cx|me.unlock(window,cx)))));
        } else {
            section = section
                .child(note(
                    t,
                    "Pair with a device that already has sync enabled or use your recovery words.",
                ))
                .child(
                    line()
                        .flex_wrap()
                        .child(
                            button("device-pair", t, "Request pairing", Weight::Quiet).on_press(
                                cx.listener(|me, _, _, cx| {
                                    if me.owner.0 == Status::NeedsSecret
                                        && me.owner == identity(&account::synced(cx))
                                    {
                                        me.host.request_pairing();
                                    }
                                }),
                            ),
                        )
                        .child(
                            button("device-enter-words", t, "Use recovery words", Weight::Plain)
                                .on_press(cx.listener(|me, _, _, cx| {
                                    me.words = Some(cx.new(|cx| {
                                        TextInput::new("24 words", cx)
                                            .spoken("Recovery words")
                                            .secure(true)
                                    }));
                                    cx.notify();
                                })),
                        ),
                );
        }
        section.into_any_element()
    }

    fn unlock(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(input) = self.words.take() else {
            return;
        };
        let words = Zeroizing::new(input.read(cx).text().trim().to_owned());
        fill(&input, "", window, cx);
        self.message = if self.owner.0 != Status::NeedsSecret
            || self.owner != identity(&account::synced(cx))
        {
            Some("The connection changed. Review the current server.")
        } else if words.split_whitespace().count() != 24
            || words.chars().any(char::is_control)
            || !self.host.enter_recovery_words(&words)
        {
            self.words = Some(input);
            Some("Check the 24 words and their order, then enter them again.")
        } else {
            Some("Checking the recovery words…")
        };
        cx.notify();
    }

    fn peers(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let roster = &self.roster;
        let busy = roster.checking.is_some();
        let mut card=panel(t).child(line().child(heading("Trusted devices"))
            .child(button("device-refresh",t,if busy{"Checking…"}else if roster.peers.is_empty(){"Show devices"}else{"Refresh"},Weight::Quiet)
                .disabled(busy).on_press(cx.listener(|me,_,_,cx|me.request(None,cx)))))
            .child(note(t,"Device names come from your server. To add one, connect to the same server there and compare the pairing codes."));
        for (i, d) in roster.peers.iter().enumerate() {
            let name = label(d);
            let mut row = ruled(t).child(title(name.clone()));
            if d.current {
                row = row.child(note(t, "This device"));
            } else if roster.pending.as_ref() == Some(&d.id) {
                let device = d.clone();
                row =
                    row.child(button("device-keep", t, "Cancel", Weight::Quiet).on_press(
                        cx.listener(|me, _, _, cx| {
                            me.roster.pending = None;
                            cx.notify();
                        }),
                    ))
                    .child(
                        button("device-confirm", t, "Revoke access", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| me.request(Some(&device), cx)),
                        ),
                    );
                card=card.child(note(t,format!("Revoke {name}? This stops future sync. Copies saved on that device stay there.")));
            } else {
                let device = d.clone();
                row = row.child(
                    button(("device-revoke", i), t, "Revoke…", Weight::Plain)
                        .disabled(busy)
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.roster.choose(&device);
                            cx.notify();
                        })),
                );
            }
            card = card.child(row);
        }
        card.children(roster.note.map(|s| note(t, s)))
            .into_any_element()
    }
    fn options(&mut self, t: &'static Theme, state: &State, cx: &mut Context<Self>) -> AnyElement {
        let mut section=panel(t).child(heading("Encrypted browser data"))
            .child(note(t,"Sync includes Spaces, tabs and saved passwords. Your local task history, model keys and personal vaults stay separate."));
        for (id, kind, name, on) in [
            (
                "device-settings",
                Choice::Settings,
                "Browser settings",
                state.settings,
            ),
            (
                "device-extensions",
                Choice::Extensions,
                "Extensions",
                state.extensions,
            ),
        ] {
            section = section.child(ruled(t).child(title(name)).child(
                setting_switch(t, id, name, on).on_change(cx.listener(
                    move |me, _: &bool, _, cx| {
                        if me.connected(cx) {
                            me.host.choose(kind, !on);
                        }
                    },
                )),
            ));
        }
        let status = self.activity.get_or_insert_with(|| self.host.activity());
        if !status.synced.is_empty() {
            section = section.child(note(t, format!("Last synced {}", status.synced)));
        }
        if let Some(problem) = status.trouble {
            use account::Trouble::*;
            section = section.child(note(
                t,
                match problem {
                    Offline => "This computer is offline. Local changes are waiting.",
                    ServerError => "The sync server is unavailable.",
                    SignIn => "This connection needs to be renewed.",
                    Throttled => "The server asked this device to wait.",
                    Stopped => "Sync stopped. Inspect the details before reconnecting.",
                    Update => "Update the browser to resume sync.",
                    Refused { .. } => "The server refused some changes. Check sync details.",
                },
            ));
        }
        section
            .child(
                line()
                    .flex_wrap()
                    .child(
                        button("device-details", t, "Sync details", Weight::Plain)
                            .on_press(cx.listener(|me, _, _, cx| me.host.open_sync_details(cx))),
                    )
                    .child(
                        button("device-backup", t, "Copy recovery words…", Weight::Quiet).on_press(
                            cx.listener(|me, _, _, cx| super::copy_recovery_words(&me.host, cx)),
                        ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for Devices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let state = account::synced(cx);
        let status = state.status;
        let mut header = panel(t).child(
            line()
                .child(title(format!("This device · {}", super::utility::device())))
                .child(note(
                    t,
                    match status {
                        Status::SignedOut => "Sync off",
                        Status::On => "Sync on",
                        Status::NeedsSecret => "Locked",
                        Status::FirstDevice => "Setup",
                        Status::Pairing => "Pairing",
                        Status::SigningIn if !state.email.is_empty() => "Checking sync",
                        Status::SigningIn => "Signing in",
                    },
                )),
        );
        header = header.child(note(t, state.server.clone()));
        if !state.email.is_empty() {
            header = header.child(note(t, state.email.clone()));
        }
        let mut body = div().flex().flex_none().flex_col().gap(px(14.)).when(
            status != Status::SignedOut,
            |body| {
                body.child(header)
                    .children(state.problem.map(|issue| note(t, problem(issue))))
                    .children(self.message.map(|message| note(t, message)))
            },
        );
        body=match status{
            Status::SignedOut=>body.child(self.signed_out(t,&state,cx)),
            Status::SigningIn=>{
                let waiting = !state.email.is_empty();
                let (message,label) = if waiting {
                    ("Signed in. Waiting for the server to confirm your encrypted sync setup. You can disconnect and keep browsing locally.", "Disconnect…")
                } else {
                    ("Follow the prompts in the sign-in window.", "Cancel sign-in")
                };
                let shown=identity(&state);
                body.child(panel(t).child(note(t,message))
                    .child(line().justify_end().child(button("device-cancel",t,label,Weight::Quiet)
                        .on_press(cx.listener(move|me,_,_,cx|{
                            if identity(&account::synced(cx))!=shown{return;}
                            if waiting{super::sign_out(&me.host,cx);}else{me.host.cancel();}
                        })))))
            }
            Status::FirstDevice=>body.child(panel(t).child(heading("Set up encrypted sync"))
                .child(note(t,"Keep the server address and the 24 recovery words together in a safe place. Creating them starts sync for this browser. You’ll need them or a trusted device to reconnect."))
                .child(line().justify_end().child(button("device-create",t,"Create recovery words…",Weight::Quiet)
                    .on_press(cx.listener(|me,_,_,cx|super::copy_recovery_words(&me.host,cx)))))),
            Status::Pairing|Status::NeedsSecret=>body.child(self.link(t,&state,cx)),
            Status::On=>body.child(self.peers(t,cx)).child(self.options(t,&state,cx))
        };
        if !matches!(status, Status::SignedOut | Status::SigningIn) {
            body = body.child(
                panel(t)
                    .child(note(
                        t,
                        "Disconnecting stops sync on this device and keeps your local data.",
                    ))
                    .child(
                        line()
                            .flex_wrap()
                            .child(
                                button("device-disconnect", t, "Disconnect…", Weight::Quiet)
                                    .on_press(
                                        cx.listener(|me, _, _, cx| super::sign_out(&me.host, cx)),
                                    ),
                            )
                            .when(status == Status::On, |el| {
                                el.child(
                                    button(
                                        "device-delete",
                                        t,
                                        "Delete sync account…",
                                        Weight::Plain,
                                    )
                                    .on_press(cx.listener(
                                        |me, _, _, cx| super::delete_account(&me.host, cx),
                                    )),
                                )
                            }),
                    ),
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::recorder::Account;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

    fn member(id: &str, current: bool) -> Device {
        Device {
            id: id.to_owned().into(),
            name: "Work computer".into(),
            os: "Linux".into(),
            current,
        }
    }

    fn session(status: Status) -> State {
        State {
            server: "https://sync.example.org".into(),
            email: "local@example.org".into(),
            status,
            ..State::default()
        }
    }

    #[test]
    fn sign_in_accepts_safe_default_and_custom_origins() {
        for value in [
            "https://sync.test",
            "http://localhost:9000",
            "http://127.0.0.1:8800",
            "http://[::1]:8080",
        ] {
            assert_eq!(server_address(value).as_deref(), Some(value));
        }
        assert_eq!(
            server_address("https://Sync.test/").as_deref(),
            Some("https://sync.test")
        );
        for value in [
            "",
            "ws://sync.test",
            "http://sync.test",
            "http://127.0.0.1:0",
            "https://sync.test:0",
            "https://host/path",
            "https://host/a/..",
            "https://name@host",
            "https://@host",
            "https://host?key=x",
            "https://host/#x",
            "http://localhost.attacker.test",
            "https://exam\nple.org",
            "https://host\\other",
        ] {
            assert_eq!(server_address(value), None, "{value}");
        }
        let mut state = session(Status::SignedOut);
        assert!(configured(&state));
        state.default_server = true;
        assert!(configured(&state));
        assert!(!product_server(&state));
        state.server = "http://sync.test".into();
        assert!(!configured(&state));
        assert!(!configured(&State::default()));
    }

    #[test]
    fn a_stale_or_ambiguous_device_list_can_never_remove_a_peer() {
        let here = member("a", true);
        let remote = member("b", false);
        for rows in [
            vec![],
            vec![remote.clone()],
            vec![here.clone(), here.clone()],
            vec![here.clone(), member("a", false)],
            vec![here.clone(), member("..", false)],
        ] {
            assert!(!valid_roster(&rows));
        }
        let both = vec![here.clone(), remote.clone()];
        let mut roster = Roster::default();
        roster.receive(both.clone());
        assert!(roster.peers.is_empty());
        let stale = roster.begin(None).unwrap();
        assert!(roster.begin(None).is_none());
        assert!(roster.timeout(&stale));
        roster.begin(None).unwrap();
        assert!(!roster.timeout(&stale));
        roster.receive(both.clone());
        roster.choose(&here);
        assert!(roster.begin(Some(&here)).is_none());
        assert!(roster.begin(Some(&remote)).is_none());
        roster.choose(&remote);
        roster.begin(None).unwrap();
        roster.receive(both.clone());
        assert!(roster.begin(Some(&remote)).is_none());
        roster.choose(&remote);
        roster.begin(Some(&remote)).unwrap();
        roster.receive(both);
        assert!(roster.note.unwrap().contains("still connected"));
        roster.choose(&remote);
        roster.begin(Some(&remote)).unwrap();
        roster.receive(vec![here]);
        assert!(roster.note.unwrap().contains("no longer"));
    }

    fn click(id: &str, cx: &mut VisualTestContext) {
        let Some(mark) = woven_ui::probe::find(id) else {
            panic!("missing {id}");
        };
        let (x, y) = mark.center();
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    }

    fn open_panel(
        cx: &mut TestAppContext,
        state: State,
    ) -> (Entity<Devices>, Rc<Account>, &mut VisualTestContext) {
        struct Frame(Entity<Devices>);
        impl Render for Frame {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .children(woven_ui::probe::frame())
                    .child(self.0.clone())
            }
        }
        cx.update(woven_ui::skin::init);
        woven_ui::probe::enable();
        cx.update(|cx| cx.set_global(Synced(state)));
        let host = Rc::new(Account::default());
        let view = cx.new(|cx| Devices::new(host.clone(), cx));
        let (_frame, cx) = cx.add_window_view(|window, cx| {
            woven_ui::probe::register(window, "devices", cx);
            Frame(view.clone())
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (view, host, cx)
    }

    #[gpui::test]
    fn sign_in_uses_the_configured_origin_only_on_request(cx: &mut TestAppContext) {
        let mut state = State {
            server: env!("SYNC_SERVER").trim_end_matches('/').into(),
            default_server: true,
            ..State::default()
        };
        let (view, host, cx) = open_panel(cx, state.clone());
        assert!(host.calls.borrow().is_empty());
        assert!(woven_ui::probe::find("device-server").is_none());
        assert!(woven_ui::probe::find("direct-create").is_none());
        assert!(woven_ui::probe::find("direct-join").is_none());
        if !state.server.is_empty() {
            click("device-sign-in", cx);
            assert_eq!(host.calls.take(), ["sign in"]);
            state.status = Status::SigningIn;
            cx.update(|_, cx| cx.set_global(Synced(state)));
            cx.run_until_parked();
            assert!(woven_ui::probe::find("device-sign-in").is_none());
            click("device-cancel", cx);
            assert_eq!(host.calls.take(), ["cancel"]);
        }
        cx.update(|_, cx| cx.set_global(Synced(State::default())));
        cx.run_until_parked();
        assert!(woven_ui::probe::find("device-sign-in").is_none());
        assert!(woven_ui::probe::find("device-connect").is_none());
        click("device-edit-server", cx);
        view.update_in(cx, |view, window, cx| {
            fill(
                view.server.as_ref().unwrap(),
                "https://sync.test/path",
                window,
                cx,
            );
        });
        click("device-save", cx);
        assert!(host.calls.borrow().is_empty());
        view.update_in(cx, |view, window, cx| {
            fill(
                view.server.as_ref().unwrap(),
                "https://sync.test/",
                window,
                cx,
            );
        });
        click("device-save", cx);
        assert_eq!(host.calls.take(), ["server https://sync.test"]);
        cx.update(|_, cx| {
            cx.set_global(Synced(State {
                server: "https://sync.test".into(),
                default_server: false,
                ..State::default()
            }))
        });
        cx.run_until_parked();
        assert!(woven_ui::probe::find("device-sign-in").is_none());
        click("device-edit-server", cx);
        view.update(cx, |view, cx| {
            assert_eq!(
                view.server.as_ref().unwrap().read(cx).text(),
                "https://sync.test"
            );
        });
        click("device-cancel-server", cx);
        assert!(host.calls.borrow().is_empty());
        click("device-connect", cx);
        assert_eq!(host.calls.take(), ["sign in"]);
        click("device-forget", cx);
        assert_eq!(host.calls.take(), ["server "]);
    }

    #[gpui::test]
    fn the_panel_pairs_and_revokes_only_after_review(cx: &mut TestAppContext) {
        let (view, host, cx) = open_panel(cx, session(Status::NeedsSecret));
        click("device-pair", cx);
        assert_eq!(host.calls.take(), ["request pairing"]);
        let mut pairing = session(Status::Pairing);
        pairing.code = "007699".into();
        cx.update(|_, cx| cx.set_global(Synced(pairing)));
        cx.run_until_parked();
        click("device-stop-pair", cx);
        assert_eq!(host.calls.take(), ["cancel"]);
        cx.update(|_, cx| cx.set_global(Synced(session(Status::NeedsSecret))));
        cx.run_until_parked();
        click("device-enter-words", cx);
        view.update_in(cx, |v, window, cx| {
            let words = v.words.clone().unwrap();
            fill(&words, "an incomplete set", window, cx);
            v.unlock(window, cx);
            assert!(words.read(cx).text().is_empty());
            assert!(v.message.is_some());
            assert!(host.calls.borrow().is_empty());
            fill(&words, &["example"; 24].join(" "), window, cx);
            v.unlock(window, cx);
            assert_eq!(host.calls.take(), ["words"]);
            assert!(v.words.is_none());
        });
        cx.update(|_, cx| cx.set_global(Synced(session(Status::On))));
        cx.run_until_parked();
        click("device-refresh", cx);
        assert_eq!(host.calls.take(), ["read devices"]);
        let here = member("here", true);
        let there = member("there", false);
        view.update(cx, |v, cx| v.receive(vec![here.clone(), there.clone()], cx));
        cx.run_until_parked();
        assert!(woven_ui::probe::find("device-revoke-0").is_none());
        click("device-revoke-1", cx);
        click("device-keep", cx);
        assert!(host.calls.borrow().is_empty());
        click("device-revoke-1", cx);
        click("device-confirm", cx);
        assert_eq!(host.calls.take(), ["remove there"]);
        cx.update(|_, cx| cx.set_global(Synced(State::default())));
        cx.run_until_parked();
        view.update(cx, |v, cx| {
            v.receive(vec![here, there], cx);
            assert!(v.roster.peers.is_empty());
        });
        assert!(woven_ui::probe::find("device-revoke-1").is_none());
    }
}
