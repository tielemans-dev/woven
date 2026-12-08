use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Focusable, Size, Subscription,
    TitlebarOptions, WeakEntity, WindowBounds, WindowHandle, WindowOptions, px,
};
use serde_json::{Value, json};
use woven_ui::onboarding::{
    Account, Appearance, Brought, BroughtSpace, Browser, CliInstallState, Detected, FULL_HEIGHT,
    FULL_WIDTH, HEIGHT, HostOs, ImportPhase, Link, McpMode, OnboardingAction, OnboardingConfig,
    OnboardingHost, OnboardingState, OnboardingView, Provider, Step, SyncChoice, Vault, WIDTH,
    surface_label,
};
use woven_ui::onboarding::{AddressPill, SidebarMode};
use woven_ui::settings::{AddressPill as SettingsPill, Sidebar};

use crate::account::{self, Status, Synced};
use crate::agents::{self, clients::Client, ready::Ready, runner::Cli, sign_in::Row, tier::Tier};
use crate::import::{
    self,
    found::{Found, Node},
    read::{self, Tally},
    sources::{Roots, Source},
};
use crate::woven2_settings::Ui2Prefs;
use crate::{build_info, product::PRODUCT, shell, theme};

pub const WINDOW: Size<f32> = Size {
    width: FULL_WIDTH,
    height: FULL_HEIGHT,
};
pub const HELD: f32 = 0.85;
pub const HOLD_TICK: Duration = Duration::from_millis(50);
pub const CHOICES: &str = "first-run-choices.json";

pub trait Backend {
    fn set_appearance(&self, appearance: theme::Appearance, cx: &mut App);
    fn set_telemetry(&self, on: bool, cx: &mut App);
    fn is_default_browser(&self) -> bool;
    fn make_default_browser(&self, cx: &mut App);
    fn sync_sign_in(&self, cx: &mut App) -> bool;
    fn self_hosted_sync(&self, cx: &mut App);
    fn open_popup(&self, url: &str, cx: &mut App);
}

type Popup = Rc<dyn Fn(&str, &mut App)>;

pub struct Shelled {
    pub browser: Rc<dyn shell::Browser>,
    pub popup: Popup,
}

impl Backend for Shelled {
    fn set_appearance(&self, appearance: theme::Appearance, cx: &mut App) {
        self.browser.set_appearance(appearance, cx);
    }

    fn set_telemetry(&self, on: bool, cx: &mut App) {
        self.browser.set_crash_reports(on, cx);
        self.browser.set_daily_count(on, cx);
    }

    fn is_default_browser(&self) -> bool {
        self.browser.is_default_browser()
    }

    fn make_default_browser(&self, cx: &mut App) {
        self.browser.make_default_browser(cx);
    }

    fn sync_sign_in(&self, _: &mut App) -> bool {
        match self.browser.account_host() {
            Some(account) => {
                account.sign_in();
                true
            }
            None => {
                log!("browser: onboarding sync sign-in has no account here");
                false
            }
        }
    }

    fn self_hosted_sync(&self, cx: &mut App) {
        self.browser.settings(cx);
    }

    fn open_popup(&self, url: &str, cx: &mut App) {
        (self.popup)(url, cx);
    }
}

#[derive(Clone, Debug)]
pub struct Local {
    pub browser: Browser,
    pub source: Source,
}

impl Local {
    pub fn profiles(&self) -> usize {
        self.source.profiles.len()
    }
}

#[derive(Clone, Debug)]
pub struct Initial {
    pub config: OnboardingConfig,
    pub appearance: Appearance,
    pub local: Vec<Local>,
}

pub fn onboarding_config() -> OnboardingConfig {
    OnboardingConfig {
        os: HostOs::current(),
        version: build_info::VERSION.into(),
        mono: crate::face::MONO[0].into(),
    }
}

pub fn initial_onboarding_config(roots: &Roots) -> Initial {
    let config = onboarding_config();
    let local = local_browsers(roots, Path::new(&crate::profile_dir()));
    Initial {
        config,
        appearance: Appearance::Auto,
        local,
    }
}

pub fn local_browsers(roots: &Roots, own: &Path) -> Vec<Local> {
    let own = std::fs::canonicalize(own).unwrap_or_else(|_| own.to_path_buf());
    let ours = |source: &Source| std::fs::canonicalize(&source.dir).is_ok_and(|dir| dir == own);
    let mut local: Vec<Local> = Vec::new();
    for source in import::importable(roots) {
        let Some(browser) = Browser::named(source.browser.name) else {
            continue;
        };
        if ours(&source) || local.iter().any(|each| each.browser == browser) {
            continue;
        }
        local.push(Local { browser, source });
    }
    local
}

pub fn first_found(local: &[Local]) -> Option<Browser> {
    local.first().map(|each| each.browser)
}

pub fn detected(local: &[Local]) -> Vec<Detected> {
    (local.iter())
        .map(|each| Detected {
            browser: each.browser,
            profiles: (each.source.profiles.iter())
                .map(|profile| profile.name.clone())
                .collect(),
            kinds: (read::kinds(&each.source).iter())
                .map(|kind| kind.label().to_string())
                .collect(),
        })
        .collect()
}

pub fn link_of(found: Ready, row: &Row, asked: bool) -> Link {
    match (found, row) {
        (_, Row::SigningIn | Row::Installing) => Link::SigningIn,
        (Ready::SignedIn, Row::SigningOut) => Link::Out,
        (Ready::SignedIn, _) => Link::In,
        (_, Row::Failed(why)) => Link::Failed(
            why.clone()
                .unwrap_or_else(|| "Sign-in didn't finish. Try again.".into()),
        ),
        (_, Row::InstallFailed(why)) => Link::Failed(
            why.clone()
                .unwrap_or_else(|| "The CLI couldn't be installed. Try again.".into()),
        ),
        (_, Row::Closed) => Link::Out,
        (_, Row::Idle | Row::SigningOut) if asked => Link::SigningIn,
        _ => Link::Out,
    }
}

pub fn account_of(state: &account::State) -> Account {
    match state.status {
        Status::SignedOut => Account::Out,
        Status::SigningIn => Account::Waiting,
        Status::FirstDevice | Status::NeedsSecret | Status::Pairing | Status::On => {
            Account::In(state.email.to_string())
        }
    }
}

fn pins(nodes: &[Node]) -> usize {
    (nodes.iter())
        .map(|node| match node {
            Node::Folder { children, .. } => pins(children),
            _ => 1,
        })
        .sum()
}

fn titled(name: &str, url: &str) -> String {
    match name.trim() {
        "" => url.to_string(),
        name => name.to_string(),
    }
}

pub fn kept(mut found: Found, state: &OnboardingState) -> Found {
    let unticked: HashSet<&str> = (state.favorites.iter())
        .filter(|favorite| !favorite.kept)
        .map(|favorite| favorite.name.as_str())
        .collect();
    for (_, tabs) in &mut found.favorites {
        tabs.retain(|tab| !unticked.contains(titled(&tab.name, &tab.url).as_str()));
    }
    found.favorites.retain(|(_, tabs)| !tabs.is_empty());
    found
}

pub fn brought(found: &Found) -> Brought {
    Brought {
        spaces: (found.spaces.iter())
            .map(|space| BroughtSpace {
                name: space.name.clone(),
                pins: pins(&space.pinned),
                tabs: space.today.len(),
            })
            .collect(),
        favorites: (found.favorites.iter())
            .flat_map(|(_, tabs)| tabs)
            .map(|tab| titled(&tab.name, &tab.url))
            .collect(),
        tabs: (found.spaces.first().into_iter())
            .flat_map(|space| &space.today)
            .map(|tab| titled(&tab.name, &tab.url))
            .collect(),
    }
}

pub fn tier_of(mode: McpMode) -> Tier {
    match mode {
        McpMode::ReadOnly => Tier::Look,
        McpMode::Guard => Tier::Work,
        McpMode::Full => Tier::Full,
    }
}

pub fn window_size(visible: Option<Size<f32>>) -> Size<f32> {
    match visible {
        Some(room) => Size {
            width: WINDOW.width.min(room.width).max(WIDTH.min(room.width)),
            height: WINDOW.height.min(room.height).max(HEIGHT.min(room.height)),
        },
        None => WINDOW,
    }
}

pub fn theme_appearance(appearance: Appearance) -> theme::Appearance {
    match appearance {
        Appearance::Auto => theme::Appearance::Automatic,
        Appearance::Light => theme::Appearance::Light,
        Appearance::Dark => theme::Appearance::Dark,
    }
}

pub fn cli_of(provider: Provider) -> Option<Cli> {
    match provider {
        Provider::Anthropic => Some(Cli::Claude),
        Provider::OpenAi => Some(Cli::Codex),
        Provider::Antigravity => Cli::from_id("agy"),
    }
}

pub fn store_page(vault: Vault) -> &'static str {
    match vault {
        Vault::OnePassword => {
            "https://chromewebstore.google.com/detail/aeblfdkhhhdcdjpifhhbdiojplfjncoa"
        }
        Vault::Bitwarden => {
            "https://chromewebstore.google.com/detail/nngceckbapebfimnlniiiahkandclblb"
        }
        Vault::ICloud => {
            "https://chromewebstore.google.com/detail/pejdijmoenmkgeppbflobdenhhabjlaj"
        }
        Vault::KeePassXc => {
            "https://chromewebstore.google.com/detail/oboonakemofpalcgghocfoadofidjkkk"
        }
    }
}

pub fn held_import(phase: ImportPhase) -> ImportPhase {
    match phase {
        ImportPhase::Importing { progress } => ImportPhase::Importing {
            progress: progress.min(HELD),
        },
        ImportPhase::Done => ImportPhase::Importing { progress: HELD },
        ImportPhase::Idle => ImportPhase::Idle,
    }
}

pub fn choices(state: &OnboardingState, imported: Option<&str>, finished: bool) -> Value {
    json!({
        "sync": state.sync.map(|sync| match sync {
            SyncChoice::Email => "email",
            SyncChoice::NoAccount => "none",
            SyncChoice::SelfHosted => "self-hosted",
        }),
        "imported_from": imported,
        "appearance": state.appearance.label(),
        "surface": surface_label(state.surface),
        "sidebar": state.sidebar.label(),
        "address_pill": state.address.label(),
        "first_space": state.space_name(),
        "providers": state.connected.iter().map(|provider| provider.label()).collect::<Vec<_>>(),
        "default_model": state.model.map(|model| model.id),
        "effort": state.effort.label(),
        "favorites": state.kept_favorites(),
        "vaults_opened": state.opened_vaults.iter().map(|vault| vault.short()).collect::<Vec<_>>(),
        "vault": state.vault.short(),
        "cli": state.cli == CliInstallState::Installed,
        "local_mcp": state.mcp,
        "external_access": state.mcp_mode.label(),
        "telemetry": state.telemetry,
        "default_browser": state.made_default,
        "finished": finished,
    })
}

pub fn ui2_prefs_of(state: &OnboardingState, kept: Ui2Prefs) -> Ui2Prefs {
    Ui2Prefs {
        surface: state.surface,
        sidebar: match state.sidebar {
            SidebarMode::Compact => Sidebar::AutoHide,
            SidebarMode::Expanded => Sidebar::Pinned,
        },
        address_pill: match state.address {
            AddressPill::Smart => SettingsPill::Smart,
            AddressPill::Minimal => SettingsPill::Minimal,
        },
        ..kept
    }
}

pub fn choices_file() -> PathBuf {
    PathBuf::from(crate::profile_dir()).join(CHOICES)
}

fn finished(file: &Path) -> Option<bool> {
    (std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|saved| saved.get("finished")?.as_bool())
}

pub fn onboarded(file: &Path) -> bool {
    finished(file).unwrap_or(false)
}

pub fn due(restored: bool, file: &Path) -> bool {
    match finished(file) {
        Some(finished) => !finished,
        None => !restored,
    }
}

thread_local! {
    static OPEN: Cell<usize> = const { Cell::new(0) };
}

pub fn is_open() -> bool {
    OPEN.get() > 0
}

pub struct Imported {
    pub source: Source,
    pub found: Found,
    pub tally: Tally,
}

pub struct Finished {
    pub space: String,
    pub state: OnboardingState,
    pub imported: Option<Imported>,
}

type Done = Rc<dyn Fn(Finished, &mut App)>;

pub struct LiveHost {
    backend: Rc<dyn Backend>,
    file: PathBuf,
    done: Done,
    view: RefCell<WeakEntity<OnboardingView>>,
    window: Cell<Option<AnyWindowHandle>>,
    local: RefCell<Vec<Local>>,
    imported: Rc<RefCell<Option<Imported>>>,
    installing: RefCell<Option<Subscription>>,
    watching: RefCell<Vec<Subscription>>,
    agents_watched: Cell<bool>,
    asked: Rc<RefCell<HashSet<Cli>>>,
}

fn links(agents: &agents::Agents, asked: &mut HashSet<Cli>) -> Vec<(Provider, Link)> {
    let looking = agents.looking();
    (Provider::ALL.into_iter())
        .filter_map(|provider| {
            let cli = cli_of(provider)?;
            let bridging = asked.contains(&cli) && looking;
            let link = link_of(agents.found(cli), &agents.sign_in_row(cli), bridging);
            if link != Link::SigningIn {
                asked.remove(&cli);
            }
            Some((provider, link))
        })
        .collect()
}

fn follow(state: &mut OnboardingState, links: Vec<(Provider, Link)>) {
    for (provider, link) in links {
        if state.link(provider) != link {
            state.linked(provider, link);
        }
    }
}

impl LiveHost {
    pub fn new(
        backend: Rc<dyn Backend>,
        file: PathBuf,
        done: impl Fn(Finished, &mut App) + 'static,
    ) -> Self {
        Self {
            backend,
            file,
            done: Rc::new(done),
            view: RefCell::new(WeakEntity::new_invalid()),
            window: Cell::new(None),
            local: RefCell::new(Vec::new()),
            imported: Rc::new(RefCell::new(None)),
            installing: RefCell::new(None),
            watching: RefCell::new(Vec::new()),
            agents_watched: Cell::new(false),
            asked: Rc::new(RefCell::new(HashSet::new())),
        }
    }

    pub fn watch(&self, cx: &mut App) {
        let start = account_of(&account::synced(cx));
        self.later(cx, move |state| state.account = start);
        let view = self.view.borrow().clone();
        let watched = cx.observe_global::<Synced>(move |cx| {
            let now = account_of(&account::synced(cx));
            log!("browser: onboarding account {now:?}");
            _ = view.update(cx, |view, cx| {
                view.update_state(cx, |state| {
                    if state.account != now {
                        state.account_changed(now)
                    }
                })
            });
        });
        self.watching.borrow_mut().push(watched);
        self.watch_agents(cx);
    }

    fn watch_agents(&self, cx: &mut App) {
        if self.agents_watched.get() {
            return;
        }
        let Some(agents) = agents::global(cx) else {
            return;
        };
        self.agents_watched.set(true);
        agents.update(cx, |agents, cx| {
            for cli in Provider::ALL.into_iter().filter_map(cli_of) {
                agents.look_up_assistant(cli, cx);
            }
        });
        let now = links(agents.read(cx), &mut self.asked.borrow_mut());
        self.later(cx, move |state| follow(state, now));
        let (view, asked) = (self.view.borrow().clone(), self.asked.clone());
        let watched = cx.observe(&agents, move |agents, cx| {
            let now = links(agents.read(cx), &mut asked.borrow_mut());
            _ = view.update(cx, |view, cx| {
                view.update_state(cx, |state| follow(state, now))
            });
        });
        self.watching.borrow_mut().push(watched);
        log!("browser: onboarding follows the agents' sign-ins");
    }

    fn connect(&self, provider: Provider, cx: &mut App) {
        let Some(cli) = cli_of(provider) else {
            log!(
                "browser: onboarding has no {} CLI to sign in with",
                provider.cli()
            );
            let why = format!("The {} CLI isn't supported here yet.", provider.cli());
            self.later(cx, move |state| state.linked(provider, Link::Failed(why)));
            return;
        };
        self.watch_agents(cx);
        if agents::global(cx).is_none() {
            log!("browser: onboarding sign-in needs agents, which aren't running");
            let why = "Agents aren't running, so sign-in can't start.".to_string();
            self.later(cx, move |state| state.linked(provider, Link::Failed(why)));
            return;
        }
        self.asked.borrow_mut().insert(cli);
        self.with_agents(cx, "sign-in", |agents, cx| agents.sign_in(cli, cx));
    }

    fn cancel_sign_in(&self, provider: Provider, cx: &mut App) {
        let Some(cli) = cli_of(provider) else {
            return;
        };
        self.asked.borrow_mut().remove(&cli);
        self.with_agents(cx, "sign-in cancel", |agents, _| agents.cancel_sign_in(cli));
    }

    fn sync_sign_in(&self, cx: &mut App) {
        let state = account_of(&account::synced(cx));
        if let Account::In(_) = state {
            return;
        }
        if !self.backend.sync_sign_in(cx) {
            self.later(cx, |state| state.account = Account::Out);
        }
    }

    pub fn attach(&self, view: WeakEntity<OnboardingView>, window: Option<AnyWindowHandle>) {
        *self.view.borrow_mut() = view;
        self.window.set(window);
    }

    pub fn imported_tally(&self) -> Option<Tally> {
        self.imported
            .borrow()
            .as_ref()
            .map(|imported| imported.tally)
    }

    pub fn detect(self: &Rc<Self>, roots: Roots, cx: &mut App) {
        let host = self.clone();
        let default = self.backend.is_default_browser();
        let own = PathBuf::from(crate::profile_dir());
        cx.spawn(async move |cx| {
            let local = cx
                .background_spawn(async move { local_browsers(&roots, &own) })
                .await;
            for each in &local {
                log!(
                    "browser: onboarding found {} with {} profiles",
                    each.browser.name(),
                    each.profiles()
                );
            }
            let first = first_found(&local);
            let found = detected(&local);
            *host.local.borrow_mut() = local;
            host.change(cx, move |state| {
                state.made_default |= default;
                state.detected = found;
                if let Some(first) = first
                    && state.step == Step::Welcome
                {
                    state.browser = first;
                }
            });
        })
        .detach();
    }

    fn change(&self, cx: &mut gpui::AsyncApp, change: impl FnOnce(&mut OnboardingState)) {
        let view = self.view.borrow().clone();
        _ = view.update(cx, |view, cx| view.update_state(cx, change));
    }

    fn later(&self, cx: &mut App, change: impl FnOnce(&mut OnboardingState) + 'static) {
        let view = self.view.borrow().clone();
        cx.defer(move |cx| {
            _ = view.update(cx, |view, cx| view.update_state(cx, change));
        });
    }

    fn save(&self, state: &OnboardingState, finished: bool, cx: &mut App) {
        let imported = self.imported.borrow();
        let from = imported
            .as_ref()
            .map(|imported| imported.source.browser.name);
        let text = choices(state, from, finished).to_string();
        let file = self.file.clone();
        cx.background_spawn(async move {
            if let Some(folder) = file.parent() {
                _ = std::fs::create_dir_all(folder);
            }
            if let Err(error) = std::fs::write(&file, text) {
                log!("browser: onboarding choices not saved: {error}");
            }
        })
        .detach();
    }

    fn import(&self, browser: Browser, cx: &mut App) {
        let source = (self.local.borrow().iter())
            .find(|each| each.browser == browser)
            .map(|each| each.source.clone());
        let Some(source) = source else {
            log!(
                "browser: onboarding import found no {} here",
                browser.name()
            );
            self.later(cx, |state| state.import = ImportPhase::Idle);
            return;
        };
        let view = self.view.borrow().clone();
        let settled = Rc::new(Cell::new(false));
        let holding = (view.clone(), settled.clone());
        cx.spawn(async move |cx| {
            let (view, settled) = holding;
            while !settled.get() {
                let hold = |view: &mut OnboardingView, cx: &mut gpui::Context<OnboardingView>| {
                    view.update_state(cx, |state| state.import = held_import(state.import))
                };
                if view.update(cx, hold).is_err() {
                    break;
                }
                cx.background_executor().timer(HOLD_TICK).await;
            }
        })
        .detach();
        let imported = self.imported.clone();
        cx.spawn(async move |cx| {
            let read = cx
                .background_spawn(async move {
                    let found = read::read(&source, read::kinds(&source), SystemTime::now());
                    (source, found)
                })
                .await;
            settled.set(true);
            let phase = match read {
                (source, Ok(found)) => {
                    let tally = read::tally(&found, &source);
                    log!(
                        "browser: onboarding read {}: {tally:?}",
                        source.browser.name
                    );
                    let came = brought(&found);
                    *imported.borrow_mut() = Some(Imported {
                        source,
                        found,
                        tally,
                    });
                    _ = view.update(cx, |view, cx| {
                        view.update_state(cx, |state| state.bring(came))
                    });
                    ImportPhase::Done
                }
                (source, Err(error)) => {
                    log!(
                        "browser: onboarding couldn't read {}: {error}",
                        source.browser.name
                    );
                    ImportPhase::Idle
                }
            };
            _ = view.update(cx, |view, cx| {
                view.update_state(cx, |state| state.import = phase)
            });
        })
        .detach();
    }

    fn install_cli(&self, mcp: bool, cx: &mut App) {
        let Some(agents) = agents::global(cx) else {
            log!("browser: onboarding command line needs agents, which aren't running");
            self.later(cx, |state| state.cli = CliInstallState::Ready);
            return;
        };
        agents.update(cx, |agents, cx| {
            agents.set_other_apps(mcp, cx);
            if !agents.is_connected(Client::Command) {
                agents.connect(Client::Command, cx);
            }
        });
        let view = self.view.borrow().clone();
        let watched = cx.observe(&agents, move |agents, cx| {
            let Some(why) = agents.read(cx).failure(Client::Command) else {
                return;
            };
            log!("browser: onboarding command line not added: {why}");
            _ = view.update(cx, |view, cx| {
                view.update_state(cx, |state| state.cli = CliInstallState::Ready)
            });
        });
        *self.installing.borrow_mut() = Some(watched);
    }

    fn with_agents(
        &self,
        cx: &mut App,
        what: &str,
        change: impl FnOnce(&mut agents::Agents, &mut gpui::Context<agents::Agents>),
    ) {
        match agents::global(cx) {
            Some(agents) => agents.update(cx, change),
            None => log!("browser: onboarding {what} needs agents, which aren't running"),
        }
    }

    fn copy_mcp_config(&self, cx: &mut App) {
        let Some(agents) = agents::global(cx) else {
            log!("browser: onboarding MCP config needs agents, which aren't running");
            return;
        };
        match agents.read(cx).setup(Client::Other) {
            Some(setup) => {
                cx.write_to_clipboard(ClipboardItem::new_string(setup));
                log!("browser: onboarding MCP config copied");
                self.later(cx, |state| state.copied = true);
            }
            None => agents.update(cx, |agents, cx| agents.connect(Client::Other, cx)),
        }
    }

    fn external_access(&self, mode: McpMode, cx: &mut App) {
        let tier = tier_of(mode);
        self.with_agents(cx, "external access", |agents, cx| {
            agents.set_others_start(tier, cx)
        });
    }

    fn finish(&self, space: &str, state: &OnboardingState, cx: &mut App) {
        let finished = Finished {
            space: space.to_string(),
            state: state.clone(),
            imported: self.imported.borrow_mut().take(),
        };
        let window = self.window.get();
        let done = self.done.clone();
        cx.defer(move |cx| {
            done(finished, cx);
            if let Some(window) = window {
                _ = window.update(cx, |_, window, _| window.remove_window());
            }
        });
    }
}

impl OnboardingHost for LiveHost {
    fn act(&self, action: &OnboardingAction, state: &OnboardingState, cx: &mut App) {
        self.save(state, matches!(action, OnboardingAction::Finish { .. }), cx);
        match action {
            OnboardingAction::Step(_) => self.watch_agents(cx),
            OnboardingAction::StartWithoutAccount
            | OnboardingAction::ChooseBrowser(_)
            | OnboardingAction::SkipImport
            | OnboardingAction::Surface(_)
            | OnboardingAction::Sidebar(_)
            | OnboardingAction::AddressPill(_)
            | OnboardingAction::NameSpace(_)
            | OnboardingAction::AddProvider
            | OnboardingAction::DefaultModel(_)
            | OnboardingAction::Vault(_)
            | OnboardingAction::KeepFavorite(..)
            | OnboardingAction::Effort(_) => {}
            OnboardingAction::InstallVault(vault) => {
                log!("browser: onboarding opens the {} extension", vault.short());
                self.backend.open_popup(store_page(*vault), cx);
            }
            OnboardingAction::CopyMcpConfig => self.copy_mcp_config(cx),
            OnboardingAction::McpMode(mode) => self.external_access(*mode, cx),
            OnboardingAction::SyncSignIn => self.sync_sign_in(cx),
            OnboardingAction::SelfHostedSync => self.backend.self_hosted_sync(cx),
            OnboardingAction::Import(browser) => self.import(*browser, cx),
            OnboardingAction::Appearance(appearance) => self
                .backend
                .set_appearance(theme_appearance(*appearance), cx),
            OnboardingAction::Connect(provider) => self.connect(*provider, cx),
            OnboardingAction::CancelSignIn(provider) => self.cancel_sign_in(*provider, cx),
            OnboardingAction::InstallCli { mcp, mode, .. } => {
                self.install_cli(*mcp, cx);
                self.external_access(*mode, cx);
            }
            OnboardingAction::Mcp(on) => {
                let on = *on;
                self.with_agents(cx, "local MCP", |agents, cx| agents.set_other_apps(on, cx));
            }
            OnboardingAction::Telemetry(on) => self.backend.set_telemetry(*on, cx),
            OnboardingAction::MakeDefault => self.backend.make_default_browser(cx),
            OnboardingAction::Finish { space } => {
                self.external_access(state.mcp_mode, cx);
                self.finish(space, state, cx);
            }
        }
    }
}

pub fn open_onboarding_window(
    backend: Rc<dyn Backend>,
    done: impl Fn(Finished, &mut App) + 'static,
    closed: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) -> Option<WindowHandle<OnboardingView>> {
    let host = Rc::new(LiveHost::new(backend, choices_file(), done));
    let config = OnboardingConfig {
        mono: crate::face::mono(&cx.text_system().all_font_names()).into(),
        ..onboarding_config()
    };
    _ = shell::display_text(PRODUCT, 0., 0., cx);
    let visible = (cx.primary_display()).map(|display| {
        let room = display.visible_bounds().size;
        Size {
            width: f32::from(room.width),
            height: f32::from(room.height),
        }
    });
    let fitted = window_size(visible);
    let shown = gpui::size(px(fitted.width), px(fitted.height));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, shown, cx))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(gpui::size(
            px(WIDTH.min(fitted.width)),
            px(HEIGHT.min(fitted.height)),
        )),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        woven_ui::probe::register(window, "onboarding", cx);
        let onboarding_host: Rc<dyn OnboardingHost> = host.clone();
        cx.new(|cx| OnboardingView::new(onboarding_host, config, window, cx))
    });
    let window = match opened {
        Ok(window) => window,
        Err(error) => {
            log!("browser: onboarding window couldn't open: {error}");
            return None;
        }
    };
    let view = window.entity(cx).ok()?;
    OPEN.set(OPEN.get() + 1);
    cx.observe_release(&view, move |_, cx| {
        OPEN.set(OPEN.get().saturating_sub(1));
        log!("browser: onboarding window closed");
        closed(cx);
    })
    .detach();
    host.attach(view.downgrade(), Some(window.into()));
    host.watch(cx);
    _ = window.update(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    let roots = match std::env::var_os("BROWSER_IMPORT_HOME") {
        Some(home) => Roots::under(Path::new(&home), import::sources::Os::current()),
        None => Roots::system(),
    };
    host.detect(roots, cx);
    log!("browser: onboarding window opened");
    Some(window)
}

pub fn bring_to_front(cx: &mut App) -> bool {
    let mut raised = false;
    for window in cx.windows() {
        if let Some(window) = window.downcast::<OnboardingView>() {
            raised |= window
                .update(cx, |view, window, cx| {
                    window.activate_window();
                    let root = view.focus_handle(cx);
                    if !root.contains_focused(window, cx) {
                        window.focus(&root, cx);
                    }
                })
                .is_ok();
        }
    }
    if raised {
        log!("browser: onboarding window in front");
    }
    raised
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use woven_ui::onboarding::McpMode;
    use woven_ui::tokens::SurfaceStyle;

    use super::*;
    use crate::import::sources::Os;

    #[derive(Default)]
    struct Recorded {
        calls: RefCell<Vec<String>>,
    }

    impl Backend for Recorded {
        fn set_appearance(&self, appearance: theme::Appearance, _: &mut App) {
            self.calls
                .borrow_mut()
                .push(format!("appearance {appearance:?}"));
        }
        fn set_telemetry(&self, on: bool, _: &mut App) {
            self.calls.borrow_mut().push(format!("telemetry {on}"));
        }
        fn is_default_browser(&self) -> bool {
            false
        }
        fn make_default_browser(&self, _: &mut App) {
            self.calls.borrow_mut().push("make default".into());
        }
        fn sync_sign_in(&self, _: &mut App) -> bool {
            self.calls.borrow_mut().push("sync sign-in".into());
            false
        }
        fn self_hosted_sync(&self, _: &mut App) {
            self.calls.borrow_mut().push("self-hosted sync".into());
        }
        fn open_popup(&self, url: &str, _: &mut App) {
            self.calls.borrow_mut().push(format!("popup {url}"));
        }
    }

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/import/fixture")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "onboarding-host-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state() -> OnboardingState {
        OnboardingState::new(onboarding_config(), false)
    }

    fn nowhere() -> PathBuf {
        scratch("own-profile")
    }

    #[test]
    fn onboarding_is_due_until_it_finishes() {
        let file = scratch("due").join(CHOICES);
        assert!(due(false, &file), "a fresh profile");
        assert!(!due(true, &file), "a profile from before onboarding");
        std::fs::write(&file, choices(&state(), None, false).to_string()).unwrap();
        assert!(due(true, &file), "started, then restarted before Finish");
        std::fs::write(&file, choices(&state(), None, true).to_string()).unwrap();
        assert!(!due(false, &file) && !due(true, &file));
        assert!(onboarded(&file));
    }

    #[test]
    fn providers_follow_what_the_agents_report() {
        use Link::*;
        assert_eq!(link_of(Ready::SignedIn, &Row::Idle, false), In);
        assert_eq!(link_of(Ready::SignedOut, &Row::Idle, false), Out);
        assert_eq!(link_of(Ready::Unknown, &Row::SigningIn, false), SigningIn);
        assert_eq!(link_of(Ready::NotFound, &Row::Installing, false), SigningIn);
        assert_eq!(
            link_of(Ready::SignedOut, &Row::Idle, true),
            SigningIn,
            "between the sign-in ending and the look that confirms it"
        );
        assert!(matches!(
            link_of(Ready::SignedOut, &Row::Failed(None), true),
            Failed(_)
        ));
        assert_eq!(
            link_of(
                Ready::SignedOut,
                &Row::Failed(Some("Login timed out".into())),
                true
            ),
            Failed("Login timed out".into())
        );
        assert_eq!(
            link_of(
                Ready::NotFound,
                &Row::InstallFailed(Some("npm failed".into())),
                true
            ),
            Failed("npm failed".into())
        );
        assert_eq!(link_of(Ready::SignedOut, &Row::Closed, true), Out);
        assert_eq!(link_of(Ready::SignedIn, &Row::SigningOut, false), Out);
    }

    #[test]
    fn the_account_maps_to_waiting_and_signed_in() {
        let mut state = account::State::default();
        assert_eq!(account_of(&state), Account::Out);
        state.status = Status::SigningIn;
        assert_eq!(account_of(&state), Account::Waiting);
        state.email = "mara@studio.example".into();
        for status in [Status::On, Status::FirstDevice, Status::NeedsSecret] {
            state.status = status;
            assert_eq!(
                account_of(&state),
                Account::In("mara@studio.example".into())
            );
        }
    }

    #[test]
    fn finds_ilo_and_reads_its_spaces() {
        let home = scratch("ilo");
        let dir = home.join("Library/Application Support/ilo");
        std::fs::create_dir_all(dir.join("Default")).unwrap();
        std::fs::write(dir.join("Default/Preferences"), "{}").unwrap();
        std::fs::write(dir.join("Default/History"), "").unwrap();
        let tab = json!({
            "history": [import::ilo::pickled("https://ilo.example/", "Home")],
            "current": 0,
            "pinned_url": "https://ilo.example/",
        });
        let session = json!({"spaces": [{"name": "Lab", "pinned": [tab], "today": []}]});
        std::fs::write(dir.join(import::ilo::SESSION), session.to_string()).unwrap();
        let local = local_browsers(&Roots::under(&home, Os::Mac), &nowhere());
        let ilo = local.iter().find(|each| each.browser == Browser::Ilo);
        let ilo = ilo.expect("ilo is offered when it's on this machine");
        assert!(read::kinds(&ilo.source).contains(&read::Kind::Spaces));
        let found = read::read(&ilo.source, &[read::Kind::Spaces], SystemTime::now()).unwrap();
        let came = brought(&found);
        assert_eq!(came.spaces[0].name, "Lab");
        assert_eq!(came.spaces[0].pins, 1);
        assert!(local_browsers(&Roots::under(&home, Os::Mac), &dir).is_empty());
    }

    #[test]
    fn finish_places_only_the_favorites_left_ticked() {
        let tab = |url: &str, name: &str| import::found::Tab {
            url: url.into(),
            name: name.into(),
        };
        let mut found = Found::default();
        found.favorites.push((
            import::found::FromProfile::Default,
            vec![
                tab("https://mail.example/", "Mail"),
                tab("https://cal.example/", ""),
            ],
        ));
        let mut state = state();
        state.bring(brought(&found));
        let kept_all = kept(found.clone(), &state);
        assert_eq!(kept_all.favorites[0].1.len(), 2);
        state.favorites[1].kept = false;
        let urls: Vec<String> = (kept(found.clone(), &state).favorites[0].1.iter())
            .map(|tab| tab.url.clone())
            .collect();
        assert_eq!(urls, ["https://mail.example/"]);
        state.favorites[0].kept = false;
        assert!(kept(found, &state).favorites.is_empty());
    }

    type Opened<'a> = (
        Entity<OnboardingView>,
        Rc<LiveHost>,
        Rc<Recorded>,
        Rc<RefCell<Vec<String>>>,
        &'a mut VisualTestContext,
    );

    fn open<'a>(cx: &'a mut TestAppContext, file: PathBuf) -> Opened<'a> {
        let backend = Rc::new(Recorded::default());
        let finished = Rc::new(RefCell::new(Vec::new()));
        let heard = finished.clone();
        let host = Rc::new(LiveHost::new(backend.clone(), file, move |done, _| {
            heard.borrow_mut().push(done.space)
        }));
        let onboarding_host: Rc<dyn OnboardingHost> = host.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            OnboardingView::new(onboarding_host, onboarding_config(), window, cx)
        });
        host.attach(view.downgrade(), None);
        cx.run_until_parked();
        (view, host, backend, finished, cx)
    }

    fn act(view: &Entity<OnboardingView>, action: OnboardingAction, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| view.act(action, cx));
        cx.run_until_parked();
    }

    fn saved(file: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    #[test]
    fn config_carries_the_real_version_and_this_os() {
        let initial = initial_onboarding_config(&Roots::under(&scratch("empty"), Os::Linux));
        assert_eq!(initial.config.version.as_ref(), build_info::VERSION);
        assert_ne!(initial.config.version.as_ref(), "2.0");
        let os = match () {
            _ if cfg!(target_os = "macos") => HostOs::MacOs,
            _ if cfg!(target_os = "windows") => HostOs::Windows,
            _ => HostOs::Linux,
        };
        assert_eq!(initial.config.os, os);
        assert_eq!(initial.appearance, Appearance::Auto);
        assert!(initial.local.is_empty());
    }

    #[test]
    fn the_window_fills_to_the_blueprint_size_and_shrinks_to_the_screen() {
        assert_eq!(window_size(None), WINDOW);
        let big = Size {
            width: 2560.,
            height: 1415.,
        };
        assert_eq!(window_size(Some(big)), WINDOW);
        let air = Size {
            width: 1440.,
            height: 875.,
        };
        assert_eq!(
            window_size(Some(air)),
            Size {
                width: 1440.,
                height: 875.
            }
        );
        let tiny = Size {
            width: 1024.,
            height: 700.,
        };
        assert_eq!(window_size(Some(tiny)), tiny);
    }

    #[test]
    fn external_access_maps_to_the_agents_tiers() {
        assert_eq!(tier_of(McpMode::ReadOnly), Tier::Look);
        assert_eq!(tier_of(McpMode::Guard), Tier::Work);
        assert_eq!(tier_of(McpMode::Full), Tier::Full);
        assert_eq!(tier_of(state().mcp_mode), Tier::Look);
    }

    #[test]
    fn detection_names_each_browsers_profiles() {
        let local = local_browsers(&Roots::under(&fixture(), Os::Mac), &nowhere());
        let found = detected(&local);
        let arc = found.iter().find(|each| each.browser == Browser::Arc);
        assert_eq!(arc.map(|arc| arc.profiles.len()), Some(2));
        let kinds = arc.map(|arc| arc.kinds.clone()).unwrap_or_default();
        assert!(kinds.iter().any(|kind| kind == "Spaces"), "{kinds:?}");
        let mut state = state();
        state.detected = found;
        assert_eq!(state.browser_cue(Browser::Arc), "2 profiles");
    }

    #[test]
    fn telemetry_starts_off_and_saves_off() {
        let state = state();
        assert!(!state.telemetry);
        let saved = choices(&state, None, false);
        assert_eq!(saved["telemetry"], false);
        assert!(
            saved.get("private_window_agents").is_none(),
            "no placebo toggle"
        );
        assert!(saved.get("agent_autofill").is_none(), "no placebo toggle");
        assert_eq!(saved["finished"], false);
        assert_eq!(saved["first_space"], "Studio");
    }

    #[test]
    fn finds_this_machines_browsers_with_their_profiles() {
        let local = local_browsers(&Roots::under(&fixture(), Os::Mac), &nowhere());
        let arc = local.iter().find(|each| each.browser == Browser::Arc);
        assert_eq!(arc.map(Local::profiles), Some(2));
        assert_eq!(first_found(&local), local.first().map(|each| each.browser));
        assert_eq!(first_found(&[]), None);
        let names: Vec<&str> = local.iter().map(|each| each.browser.name()).collect();
        let mut seen = names.clone();
        seen.dedup();
        assert_eq!(seen.len(), names.len(), "one card per browser");
        let own = local
            .iter()
            .find(|each| each.browser == Browser::Arc)
            .unwrap();
        let without = local_browsers(&Roots::under(&fixture(), Os::Mac), &own.source.dir);
        assert!(
            without.iter().all(|each| each.browser != Browser::Arc),
            "never offers our own profile"
        );
    }

    #[test]
    fn import_holds_short_of_done_until_the_read_ends() {
        assert_eq!(held_import(ImportPhase::Idle), ImportPhase::Idle);
        assert_eq!(
            held_import(ImportPhase::Importing { progress: 0.3 }),
            ImportPhase::Importing { progress: 0.3 }
        );
        assert_eq!(
            held_import(ImportPhase::Importing { progress: 0.97 }),
            ImportPhase::Importing { progress: HELD }
        );
        assert_eq!(
            held_import(ImportPhase::Done),
            ImportPhase::Importing { progress: HELD }
        );
    }

    #[test]
    fn choices_follow_each_pick() {
        let mut state = state();
        for action in [
            OnboardingAction::StartWithoutAccount,
            OnboardingAction::Appearance(Appearance::Dark),
            OnboardingAction::Surface(SurfaceStyle::Solid),
            OnboardingAction::Sidebar(SidebarMode::Expanded),
            OnboardingAction::AddressPill(AddressPill::Minimal),
            OnboardingAction::NameSpace("Lab".into()),
            OnboardingAction::McpMode(McpMode::ReadOnly),
            OnboardingAction::Telemetry(true),
        ] {
            state.act(&action);
        }
        state.linked(Provider::Anthropic, Link::In);
        let saved = choices(&state, Some("Chrome"), true);
        assert_eq!(saved["sync"], "none");
        assert_eq!(saved["appearance"], Appearance::Dark.label());
        assert_eq!(saved["surface"], surface_label(SurfaceStyle::Solid));
        assert_eq!(saved["sidebar"], SidebarMode::Expanded.label());
        assert_eq!(saved["address_pill"], AddressPill::Minimal.label());
        assert_eq!(saved["first_space"], "Lab");
        let kept = Ui2Prefs {
            drag_to_split: false,
            ..Ui2Prefs::default()
        };
        let prefs = ui2_prefs_of(&state, kept.clone());
        assert_eq!(prefs.surface, SurfaceStyle::Solid);
        assert_eq!(prefs.sidebar, Sidebar::Pinned);
        assert_eq!(prefs.address_pill, SettingsPill::Minimal);
        assert_eq!(prefs.drag_to_split, kept.drag_to_split);
        assert_eq!(saved["providers"][0], Provider::Anthropic.label());
        assert!(saved["default_model"].is_string());
        assert_eq!(saved["external_access"], McpMode::ReadOnly.label());
        assert_eq!(saved["telemetry"], true);
        assert_eq!(saved["imported_from"], "Chrome");
        assert_eq!(saved["finished"], true);
    }

    #[test]
    fn maps_picks_to_the_apps_own_settings() {
        assert_eq!(
            theme_appearance(Appearance::Auto),
            theme::Appearance::Automatic
        );
        assert_eq!(theme_appearance(Appearance::Dark), theme::Appearance::Dark);
        assert_eq!(cli_of(Provider::Anthropic), Some(Cli::Claude));
        assert_eq!(cli_of(Provider::OpenAi), Some(Cli::Codex));
        assert_eq!(cli_of(Provider::Antigravity), Cli::from_id("agy"));
        for os in HostOs::ALL {
            for vault in os.vaults() {
                assert!(store_page(*vault).starts_with("https://chromewebstore.google.com/"));
            }
        }
    }

    #[gpui::test]
    fn each_step_reaches_the_app_and_is_saved(cx: &mut TestAppContext) {
        let file = scratch("steps").join(CHOICES);
        let (view, _, backend, finished, cx) = open(cx, file.clone());
        act(&view, OnboardingAction::StartWithoutAccount, cx);
        assert!(backend.calls.borrow().is_empty(), "no account, no call");
        assert_eq!(saved(&file)["sync"], "none");
        act(&view, OnboardingAction::Appearance(Appearance::Dark), cx);
        assert!(view.read_with(cx, |view, _| view.state().dark()));
        act(&view, OnboardingAction::Step(Step::Passwords), cx);
        act(&view, OnboardingAction::Vault(Vault::Bitwarden), cx);
        act(&view, OnboardingAction::Step(Step::Cli), cx);
        act(&view, OnboardingAction::InstallVault(Vault::Bitwarden), cx);
        act(&view, OnboardingAction::CopyMcpConfig, cx);
        act(&view, OnboardingAction::McpMode(McpMode::Full), cx);
        act(
            &view,
            OnboardingAction::InstallCli {
                path: HostOs::current().cli_path(),
                mcp: true,
                mode: McpMode::Guard,
            },
            cx,
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.state().cli),
            CliInstallState::Ready,
            "no agents running, so the install goes back to its button"
        );
        act(&view, OnboardingAction::Telemetry(true), cx);
        act(&view, OnboardingAction::MakeDefault, cx);
        act(&view, OnboardingAction::Step(Step::Welcome), cx);
        act(&view, OnboardingAction::SyncSignIn, cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.state().account.clone()),
            Account::Out,
            "no account here, so it doesn't pretend to wait"
        );
        act(&view, OnboardingAction::SelfHostedSync, cx);
        assert_eq!(
            *backend.calls.borrow(),
            [
                "appearance Dark".to_string(),
                format!("popup {}", store_page(Vault::Bitwarden)),
                "telemetry true".into(),
                "make default".into(),
                "sync sign-in".into(),
                "self-hosted sync".into(),
            ]
        );
        assert_eq!(saved(&file)["telemetry"], true);
        assert_eq!(saved(&file)["vaults_opened"][0], "Bitwarden");
        assert_eq!(saved(&file)["external_access"], McpMode::Full.label());
        assert!(!onboarded(&file));
        act(&view, OnboardingAction::NameSpace("Lab".into()), cx);
        act(
            &view,
            OnboardingAction::Finish {
                space: "Lab".into(),
            },
            cx,
        );
        assert_eq!(*finished.borrow(), ["Lab"]);
        assert!(onboarded(&file));
        assert_eq!(saved(&file)["first_space"], "Lab");
    }

    #[gpui::test]
    fn import_reads_the_real_profile_then_finishes(cx: &mut TestAppContext) {
        let file = scratch("import").join(CHOICES);
        let (view, host, _, _, cx) = open(cx, file.clone());
        *host.local.borrow_mut() = local_browsers(&Roots::under(&fixture(), Os::Mac), &nowhere());
        act(&view, OnboardingAction::Import(Browser::Arc), cx);
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |view, _| view.state().import),
            ImportPhase::Done
        );
        let tally = host.imported_tally().expect("read");
        assert!(tally.spaces > 0, "{tally:?}");
        let brought = view.read_with(cx, |view, _| view.state().brought.clone());
        let brought = brought.expect("the view shows what came over");
        assert_eq!(brought.spaces.len(), tally.spaces);
        act(
            &view,
            OnboardingAction::Finish {
                space: "Studio".into(),
            },
            cx,
        );
        assert_eq!(saved(&file)["imported_from"], "Arc");
    }

    #[gpui::test]
    fn import_without_that_browser_goes_back_to_idle(cx: &mut TestAppContext) {
        let (view, _, _, _, cx) = open(cx, scratch("missing").join(CHOICES));
        act(&view, OnboardingAction::Import(Browser::Firefox), cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.state().import),
            ImportPhase::Idle
        );
    }
}
