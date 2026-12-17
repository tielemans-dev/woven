use std::collections::{HashMap, HashSet};

use futures::StreamExt;
use gpui::{AppContext, Context};

pub use woven_agents::sign_in::*;

use super::Agents;
use super::runner::Cli;

struct Running {
    session: Box<dyn Session>,
    here: bool,
    page: Option<(u64, u64)>,
    closed: bool,
    _heard: gpui::Task<()>,
}

struct Installing {
    session: Box<dyn Session>,
    _ended: gpui::Task<()>,
}

#[derive(Default)]
pub struct SignIns {
    running: HashMap<Cli, Running>,
    rows: HashMap<Cli, Row>,
    installing: HashMap<Cli, Installing>,
    looking_after_install: HashSet<Cli>,
    pub installed: HashSet<Cli>,
    in_a_tab: HashSet<Cli>,
}

impl Agents {
    pub fn sign_in_row(&self, cli: Cli) -> Row {
        let rows = &self.tasks.sign_ins.rows;
        rows.get(&cli).cloned().unwrap_or_default()
    }

    pub fn sign_in(&mut self, cli: Cli, cx: &mut Context<Self>) {
        if !self.command_allowed(cli) {
            self.revoke_runner(cli, cx);
            self.tasks.sign_ins.rows.insert(
                cli,
                Row::Failed(Some(self.runner_access(cli).detail().into())),
            );
            cx.notify();
            return;
        }
        let sign_ins = &self.tasks.sign_ins;
        if sign_ins.running.contains_key(&cli)
            || sign_ins.installing.contains_key(&cli)
            || sign_ins.looking_after_install.contains(&cli)
        {
            return;
        }
        let found = self.tasks.found.get(&cli).cloned().unwrap_or_default();
        if found.ready == super::ready::Ready::NotFound && cli.installs() {
            return self.install(cli, cx);
        }
        let (heard, mut hearing) = futures::channel::mpsc::unbounded();
        let row = match self.clients.start_sign_in(cli, &found, heard) {
            Ok(session) => {
                let listen = cx.spawn(async move |agents, cx| {
                    while let Some(heard) = hearing.next().await {
                        let hear = |agents: &mut Agents, cx: &mut Context<Agents>| {
                            agents.sign_in_heard(cli, heard, cx)
                        };
                        if agents.update(cx, hear).is_err() {
                            break;
                        }
                    }
                });
                let here = session.opens_here();
                let running = Running {
                    session,
                    here,
                    page: None,
                    closed: false,
                    _heard: listen,
                };
                self.tasks.sign_ins.running.insert(cli, running);
                let in_a_tab = &mut self.tasks.sign_ins.in_a_tab;
                if cli == Cli::Claude && !here && self.browser.is_default_browser() {
                    in_a_tab.insert(cli);
                } else {
                    in_a_tab.remove(&cli);
                }
                log!("browser: task agent {} sign-in started", cli.id());
                Row::SigningIn
            }
            Err(_) => {
                log!("browser: task agent {} sign-in couldn't start", cli.id());
                Row::Failed(None)
            }
        };
        self.tasks.sign_ins.rows.insert(cli, row);
        cx.notify();
    }

    fn install(&mut self, cli: Cli, cx: &mut Context<Self>) {
        let (ended, mut ending) = futures::channel::mpsc::unbounded();
        let row = match self.clients.start_install(cli, ended) {
            Ok(session) => {
                let listen = cx.spawn(async move |agents, cx| {
                    if let Some(end) = ending.next().await {
                        _ = agents.update(cx, |agents, cx| agents.install_ended(cli, end, cx));
                    }
                });
                let installing = Installing {
                    session,
                    _ended: listen,
                };
                self.tasks.sign_ins.installing.insert(cli, installing);
                log!("browser: task agent {} install started", cli.id());
                Row::Installing
            }
            Err(_) => {
                log!("browser: task agent {} install couldn't start", cli.id());
                Row::InstallFailed(None)
            }
        };
        self.tasks.sign_ins.rows.insert(cli, row);
        cx.notify();
    }

    fn install_ended(&mut self, cli: Cli, end: Ended, cx: &mut Context<Self>) {
        if self.tasks.sign_ins.installing.remove(&cli).is_none() {
            return;
        }
        let (row, ended) = match end {
            Ended::Done => {
                self.tasks.sign_ins.installed.insert(cli);
                self.tasks.sign_ins.looking_after_install.insert(cli);
                self.look_up_assistant(cli, cx);
                (Row::Installing, "ended")
            }
            Ended::Cancelled => (Row::Idle, "cancelled"),
            Ended::Failed(reason) => (Row::InstallFailed(reason), "failed"),
        };
        log!("browser: task agent {} install {ended}", cli.id());
        self.tasks.sign_ins.rows.insert(cli, row);
        self.save();
        cx.notify();
    }

    pub fn looked_after_install(&mut self, cli: Cli, cx: &mut Context<Self>) {
        let queued = (self.tasks.look_again.iter()).any(|(each, _)| *each == cli);
        if queued || !self.tasks.sign_ins.looking_after_install.remove(&cli) {
            return;
        }
        use super::ready::Ready;
        let row = match self.found(cli) {
            Ready::SignedOut => {
                self.tasks.sign_ins.rows.insert(cli, Row::Idle);
                return self.sign_in(cli, cx);
            }
            Ready::SignedIn | Ready::NeedsUpdate => Row::Idle,
            Ready::NotFound | Ready::Unknown => {
                log!(
                    "browser: task agent {} not found after its install",
                    cli.id()
                );
                Row::InstallFailed(None)
            }
        };
        self.tasks.sign_ins.rows.insert(cli, row);
        cx.notify();
    }

    pub fn installed_here(&self, cli: Cli) -> bool {
        use super::ready::Ready;
        self.tasks.sign_ins.installed.contains(&cli)
            && matches!(
                self.found(cli),
                Ready::SignedIn | Ready::SignedOut | Ready::NeedsUpdate
            )
    }

    pub fn cancel_sign_in(&mut self, cli: Cli) {
        if let Some(installing) = self.tasks.sign_ins.installing.get_mut(&cli) {
            installing.session.cancel();
        }
        if let Some(running) = self.tasks.sign_ins.running.get_mut(&cli) {
            running.session.cancel();
        }
    }

    pub(super) fn drop_command_sign_in(&mut self, cli: Cli) {
        self.cancel_sign_in(cli);
        self.tasks.sign_ins.running.remove(&cli);
        self.tasks.sign_ins.rows.remove(&cli);
        self.tasks.sign_ins.looking_after_install.remove(&cli);
        self.tasks.sign_ins.in_a_tab.remove(&cli);
    }

    pub fn sign_out(&mut self, cli: Cli, cx: &mut Context<Self>) {
        if !self.command_allowed(cli) {
            self.revoke_runner(cli, cx);
            return;
        }
        if self.sign_in_row(cli) == Row::SigningOut
            || self.tasks.sign_ins.running.contains_key(&cli)
        {
            return;
        }
        let found = self.tasks.found.get(&cli).cloned().unwrap_or_default();
        self.disconnect_program(cli, cx);
        if let Some(current) = self.tasks.found.get_mut(&cli) {
            current.ready = super::ready::Ready::SignedOut;
            current.models = None;
        }
        let clients = self.clients.clone();
        let trust = self.tasks.trust.get(&cli).cloned();
        let check = trust.clone();
        let out = cx.background_spawn(async move {
            if let Some(check) = check
                && !found
                    .program
                    .as_deref()
                    .is_some_and(|path| check.allows(cli, path))
            {
                return Err(None);
            }
            clients.sign_out(cli, &found)
        });
        self.tasks.sign_ins.rows.insert(cli, Row::SigningOut);
        cx.notify();
        cx.spawn(async move |agents, cx| {
            let out = out.await;
            _ = agents.update(cx, |agents, cx| {
                if trust.is_some_and(|trust| !trust.active()) {
                    return;
                }
                let row = match out {
                    Ok(()) => Row::Idle,
                    Err(said) => Row::Failed(said),
                };
                log!(
                    "browser: task agent {} sign-out {}",
                    cli.id(),
                    if row == Row::Idle { "ended" } else { "failed" },
                );
                agents.tasks.sign_ins.rows.insert(cli, row);
                agents.look_after_click(cli, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn sign_in_heard(&mut self, cli: Cli, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Page(url) => {
                let running = self.tasks.sign_ins.running.get(&cli);
                if !running.is_some_and(|running| running.page.is_none()) {
                    return;
                }
                let browser = &self.browser;
                let title = sign_in_title(cli);
                let page = open_quietly(title.clone(), || browser.open_sign_in(&url, &title, cx));
                let Some(running) = self.tasks.sign_ins.running.get_mut(&cli) else {
                    return;
                };
                running.page = page;
                if page.is_none() {
                    running.session.cancel();
                }
            }
            Heard::Ended(end) => {
                let Some(running) = self.tasks.sign_ins.running.remove(&cli) else {
                    return;
                };
                if let Some((tab, window)) = running.page {
                    set_quiet(tab, None);
                    self.browser.close_sign_in(tab, window, cx);
                }
                let (row, ended) = match end {
                    Ended::Done => (Row::Idle, "ended"),
                    Ended::Cancelled if running.closed => (Row::Closed, "closed"),
                    Ended::Cancelled => (Row::Idle, "cancelled"),
                    Ended::Failed(said) => (Row::Failed(said), "failed"),
                };
                log!("browser: task agent {} sign-in {ended}", cli.id());
                self.tasks.sign_ins.rows.insert(cli, row);
                if ended == "failed" {
                    let says = self.assistant_row(cli).line;
                    log!("browser: task agent {} sign-in row says {says}", cli.id());
                }
                self.look_after_click(cli, cx);
                cx.notify();
            }
        }
    }

    pub fn sign_in_tab_closed(&mut self, tab: u64, _: &mut Context<Self>) {
        let running = self.tasks.sign_ins.running.values_mut();
        for running in running.filter(|running| running.page.is_some_and(|(at, _)| at == tab)) {
            running.page = None;
            running.closed = true;
            set_quiet(tab, None);
            running.session.cancel();
        }
    }
}

impl Agents {
    pub fn assistant_row(&self, cli: Cli) -> Shown {
        let row = self.sign_in_row(cli);
        let mut shown = shown(cli, self.found(cli), &row);
        let sign_ins = &self.tasks.sign_ins;
        if row == Row::SigningIn && sign_ins.running.get(&cli).is_some_and(|run| run.here) {
            shown.line = CHATGPT_WAITING.into();
        } else if row == Row::SigningIn && sign_ins.in_a_tab.contains(&cli) {
            shown.line = CLAUDE_WAITING_IN_A_TAB.into();
        } else if row == Row::Idle && shown.offer == Offer::SignedIn && self.signs_in_boxed(cli) {
            shown.line = for_woven_only();
        }
        shown
    }

    pub fn signs_in_boxed(&self, cli: Cli) -> bool {
        self.clients.signs_in_boxed(cli)
    }

    pub fn providers(&self) -> Vec<(Cli, Shown, bool)> {
        Cli::ALL
            .into_iter()
            .map(|cli| {
                let row = self.assistant_row(cli);
                let signed_in = row.offer == Offer::SignedIn;
                (cli, row, signed_in)
            })
            .collect()
    }

    pub fn card_offer(&self, cli: Cli) -> Option<Offer> {
        match self.assistant_row(cli).offer {
            Offer::TryAgain => Some(Offer::SignIn),
            Offer::TryInstall => Some(Offer::Install),
            offer @ (Offer::Get
            | Offer::Install
            | Offer::Update
            | Offer::SignIn
            | Offer::Cancel) => Some(offer),
            Offer::Nothing | Offer::SignedIn => None,
        }
    }

    pub fn sign_in_for_task(&mut self, agent: &str, cx: &mut Context<Self>) {
        if let Some(cli) = self.task(agent).and_then(|task| task.cli()) {
            log!("browser: assistant sign-in from task {agent}");
            self.sign_in(cli, cx);
        }
    }

    pub fn cancel_sign_in_for_task(&mut self, agent: &str) {
        if let Some(cli) = self.task(agent).and_then(|task| task.cli()) {
            self.cancel_sign_in(cli);
        }
    }
}
