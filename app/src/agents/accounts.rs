use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::Context;

use super::Agents;
use super::model::http::{self, Endpoint, Key};
use super::model::{SIGN_INS, Wire};
use super::turns::run::Account;
use woven_agents::oauth::{self, Cancel, Ended, Session};

pub const FOLDER: &str = "accounts";
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Row {
    #[default]
    Idle,
    SigningIn,
    SignedIn,
    Failed(&'static str),
}

struct SigningIn {
    cancel: Cancel,
    page: Option<(u64, u64)>,
    _finishing: gpui::Task<()>,
}

#[derive(Default)]
pub struct SignIns {
    sessions: HashMap<&'static str, Arc<Session>>,
    signing_in: HashMap<&'static str, SigningIn>,
    rows: HashMap<&'static str, Row>,
}

pub fn wire(id: &str) -> Option<&'static dyn Wire> {
    SIGN_INS.iter().copied().find(|wire| wire.id() == id)
}

pub fn offered() -> impl Iterator<Item = &'static dyn Wire> {
    (SIGN_INS.iter().copied()).filter(|wire| wire.sign_in().is_some_and(|oauth| oauth.offered()))
}

impl Agents {
    fn account_path(&self, wire: &dyn Wire) -> Option<PathBuf> {
        let dir = self.tasks.dir.as_ref()?;
        Some(dir.join(FOLDER).join(format!("{}.json", wire.id())))
    }

    pub fn account_row(&self, id: &str) -> Row {
        let rows = &self.tasks.account_sign_ins.rows;
        rows.get(id).cloned().unwrap_or_default()
    }

    pub fn load_accounts(&mut self, cx: &mut Context<Self>) {
        for wire in offered() {
            let (Some(oauth), Some(path)) = (wire.sign_in(), self.account_path(wire)) else {
                continue;
            };
            if let Some(session) = Session::kept(oauth, path) {
                self.account_signed_in(wire, Arc::new(session), cx);
            }
        }
    }

    pub fn sign_in_account(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(wire) = wire(id) else {
            return;
        };
        let (Some(oauth), Some(path)) = (wire.sign_in(), self.account_path(wire)) else {
            return;
        };
        let sign_ins = &self.tasks.account_sign_ins;
        if sign_ins.signing_in.contains_key(wire.id()) || sign_ins.sessions.contains_key(wire.id())
        {
            return;
        }
        let started = match oauth::start(oauth) {
            Ok(started) => started,
            Err(_) => {
                log!("browser: account {} sign-in couldn't listen", wire.id());
                return self.account_ended(wire, Row::Failed(COULDNT), cx);
            }
        };
        let title = format!("Sign in to {}", wire.name());
        let browser = &self.browser;
        let page = started.page.clone();
        let page =
            super::sign_in::open_quietly(title.clone(), || browser.open_sign_in(&page, &title, cx));
        let cancel = Cancel::default();
        if page.is_none() {
            return self.account_ended(wire, Row::Idle, cx);
        }
        let finish = {
            let cancel = cancel.clone();
            on_a_thread(move || started.finish(oauth, &cancel))
        };
        let finishing = cx.spawn(async move |agents, cx| {
            let ended = finish.await.unwrap_or(Err(Ended::Failed));
            _ = agents.update(cx, |agents, cx| {
                let signing_in = agents.tasks.account_sign_ins.signing_in.remove(wire.id());
                if let Some((tab, window)) = signing_in.and_then(|signing_in| signing_in.page) {
                    super::sign_in::set_quiet(tab, None);
                    agents.browser.close_sign_in(tab, window, cx);
                }
                match ended {
                    Ok(tokens) => {
                        if tokens.write(&path).is_err() {
                            log!("browser: account {} sign-in couldn't be kept", wire.id());
                        }
                        let session = Arc::new(Session::new(oauth, path, tokens));
                        agents.account_signed_in(wire, session, cx);
                    }
                    Err(Ended::Cancelled) => agents.account_ended(wire, Row::Idle, cx),
                    Err(_) => agents.account_ended(wire, Row::Failed(COULDNT), cx),
                }
            });
        });
        let signing_in = SigningIn {
            cancel,
            page,
            _finishing: finishing,
        };
        let sign_ins = &mut self.tasks.account_sign_ins;
        sign_ins.signing_in.insert(wire.id(), signing_in);
        sign_ins.rows.insert(wire.id(), Row::SigningIn);
        log!("browser: account {} sign-in started", wire.id());
        cx.notify();
    }

    pub fn cancel_account_sign_in(&mut self, id: &str) {
        if let Some(signing_in) = self.tasks.account_sign_ins.signing_in.get(id) {
            signing_in.cancel.cancel();
        }
    }

    pub fn account_sign_in_tab_closed(&mut self, tab: u64) {
        if let Some((stop, page)) = &mut self.tasks.personal.codex_login
            && page.is_some_and(|(id, _)| id == tab)
        {
            *page = None;
            stop.cancel();
        }
        let signing_in = self.tasks.account_sign_ins.signing_in.values_mut();
        for signing_in in signing_in.filter(|each| each.page.is_some_and(|(at, _)| at == tab)) {
            signing_in.page = None;
            signing_in.cancel.cancel();
        }
    }

    pub fn sign_out_account(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(wire) = wire(id) else {
            return;
        };
        self.disconnect_account(wire.id(), cx);
        if let Some(session) = self.tasks.account_sign_ins.sessions.remove(wire.id()) {
            session.sign_out();
        }
        self.tasks
            .accounts
            .retain(|account| account.id != wire.id());
        log!("browser: account {} signed out", wire.id());
        self.account_ended(wire, Row::Idle, cx);
    }

    fn account_ended(&mut self, wire: &'static dyn Wire, row: Row, cx: &mut Context<Self>) {
        self.tasks.account_sign_ins.rows.insert(wire.id(), row);
        cx.notify();
    }

    fn account_signed_in(
        &mut self,
        wire: &'static dyn Wire,
        session: Arc<Session>,
        cx: &mut Context<Self>,
    ) {
        let sign_ins = &mut self.tasks.account_sign_ins;
        sign_ins.sessions.insert(wire.id(), session.clone());
        sign_ins.rows.insert(wire.id(), Row::SignedIn);
        log!("browser: account {} signed in", wire.id());
        let endpoint = Arc::new(Endpoint {
            base: wire.home().unwrap_or_default().into(),
            key: Some(Key::Fresh(session)),
            patience: PATIENCE,
        });
        self.list_account(wire, endpoint, cx);
        cx.notify();
    }

    pub(super) fn list_account(
        &mut self,
        wire: &'static dyn Wire,
        endpoint: Arc<Endpoint>,
        cx: &mut Context<Self>,
    ) {
        let listing = {
            let endpoint = endpoint.clone();
            on_a_thread(move || http::list(wire, &endpoint))
        };
        cx.spawn(async move |agents, cx| {
            let Ok(listed) = listing.await else {
                return;
            };
            _ = agents.update(cx, |agents, cx| {
                if agents.account_row(wire.id()) != Row::SignedIn
                    || matches!(&endpoint.key, Some(Key::Fresh(expected)) if !agents.tasks.account_sign_ins.sessions.get(wire.id()).is_some_and(|session|std::ptr::addr_eq(Arc::as_ptr(expected), Arc::as_ptr(session)))) {
                    return;
                }
                let models = match listed {
                    Ok(models) => models,
                    Err(woven_agents::model::Failure::Refused) => {
                        return agents.sign_out_account(wire.id(), cx);
                    }
                    Err(_) => {
                        log!("browser: account {} has no model list", wire.id());
                        return;
                    }
                };
                let account = Account {
                    id: wire.id().into(),
                    maker: wire.name().into(),
                    wire,
                    endpoint,
                    models,
                };
                let accounts = &mut agents.tasks.accounts;
                accounts.retain(|each| each.id != account.id);
                accounts.push(account);
                cx.notify();
            });
        })
        .detach();
    }
}

const COULDNT: &str = "Couldn't sign in";

pub(super) fn on_a_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> futures::channel::oneshot::Receiver<T> {
    let (done, heard) = futures::channel::oneshot::channel();
    let started = std::thread::Builder::new()
        .name("account".into())
        .spawn(move || _ = done.send(work()));
    if started.is_err() {
        log!("browser: an account's thread couldn't start");
    }
    heard
}
