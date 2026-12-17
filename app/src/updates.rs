use std::rc::Rc;

use gpui::{App, Context, Global, SharedString, Subscription};

pub mod native;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Updater {
    #[default]
    None,
    Store,
    Own,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Track {
    #[default]
    Release,
    Nightly,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Checking,
    Current,
    Found(Option<SharedString>),
    Available(Option<SharedString>),
    Downloading(Option<SharedString>),
    Ready(Option<SharedString>),
    Failed {
        found: bool,
    },
}

impl Stage {
    pub fn kind(&self) -> &'static str {
        match self {
            Stage::Idle => "idle",
            Stage::Checking => "checking",
            Stage::Current => "up to date",
            Stage::Found(_) | Stage::Available(_) => "update found",
            Stage::Downloading(_) => "downloading",
            Stage::Ready(_) => "ready to restart",
            Stage::Failed { found: false } => "check failed",
            Stage::Failed { found: true } => "install failed",
        }
    }

    fn name(&self) -> String {
        let named = |word: &str, version: &Option<SharedString>| match version {
            Some(version) => format!("{word} {version}"),
            None => word.to_string(),
        };
        match self {
            Stage::Idle => "idle".into(),
            Stage::Checking => "checking".into(),
            Stage::Current => "current".into(),
            Stage::Found(version) => named("found", version),
            Stage::Available(version) => named("available", version),
            Stage::Downloading(version) => named("downloading", version),
            Stage::Ready(version) => named("ready", version),
            Stage::Failed { found: false } => "failed to check".into(),
            Stage::Failed { found: true } => "failed to update".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Check,
    Show,
    Restart,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Action::Check => "check",
            Action::Show => "show",
            Action::Restart => "restart",
        }
    }
}

pub trait Host {
    fn check(&self, cx: &mut App);
    fn show(&self, cx: &mut App);
    fn restart(&self, cx: &mut App);
    fn follow(&self, track: Track, cx: &mut App);
    fn check_automatically(&self, _on: bool, _cx: &mut App) {}
}

#[derive(Default)]
struct Updates {
    updater: Updater,
    stage: Stage,
    host: Option<Rc<dyn Host>>,
    built: Track,
    followed: Option<Track>,
    restarting: bool,
    automatic: Option<bool>,
    recent: std::collections::VecDeque<(std::time::SystemTime, &'static str)>,
}

impl Global for Updates {}

pub const RECENT: usize = 8;

pub fn recent(cx: &App) -> Vec<(std::time::SystemTime, &'static str)> {
    (cx.try_global::<Updates>())
        .map_or_else(Vec::new, |updates| updates.recent.iter().copied().collect())
}

pub fn start(updater: Updater, host: Rc<dyn Host>, cx: &mut App) {
    let updates = cx.default_global::<Updates>();
    if updates.host.is_none() {
        let kind = match updater {
            Updater::Own => "built-in updater available",
            Updater::Store => "updates through the store",
            Updater::None => "updates managed externally",
        };
        updates
            .recent
            .push_back((std::time::SystemTime::now(), kind));
    }
    updates.updater = updater;
    updates.host = Some(host);
}

pub fn tracks(built: Track, followed: Option<Track>, cx: &mut App) {
    let updates = cx.default_global::<Updates>();
    updates.built = built;
    updates.followed = followed;
}

pub fn checks(automatic: Option<bool>, cx: &mut App) {
    cx.default_global::<Updates>().automatic = automatic;
}

pub fn automatic(cx: &App) -> Option<bool> {
    cx.try_global::<Updates>()?.automatic
}

pub fn set_automatic(on: bool, cx: &mut App) {
    let updates = cx.default_global::<Updates>();
    if updates.automatic.is_none_or(|automatic| automatic == on) {
        return;
    }
    updates.automatic = Some(on);
    if let Some(host) = updates.host.clone() {
        host.check_automatically(on, cx);
    }
}

pub fn built(cx: &App) -> Track {
    cx.try_global::<Updates>()
        .map(|updates| updates.built)
        .unwrap_or_default()
}

pub fn own_updater(cx: &App) -> bool {
    cx.try_global::<Updates>()
        .is_some_and(|updates| updates.updater == Updater::Own)
}

pub fn followed(cx: &App) -> Option<Track> {
    let updates = cx.try_global::<Updates>()?;
    if updates.updater != Updater::Own {
        return None;
    }
    updates.followed
}

pub fn follow(track: Track, cx: &mut App) {
    if followed(cx).is_none_or(|followed| followed == track) {
        return;
    }
    let updates = cx.default_global::<Updates>();
    updates.followed = Some(track);
    let host = updates.host.clone();
    let on = if track == Track::Nightly { "on" } else { "off" };
    crate::log!("browser: {NIGHTLY} {on}");
    let Some(host) = host else {
        return;
    };
    host.follow(track, cx);
    if track == Track::Nightly {
        host.check(cx);
    }
}

const NIGHTLY: &str = "nightly builds";

const NIGHTLY_NAME: &str = "Get nightly builds";

pub fn nightly_words(built: Track, followed: Track) -> &'static str {
    if built == Track::Nightly && followed == Track::Release {
        concat!(
            env!("PRODUCT_NAME"),
            " keeps this build until a release is newer."
        )
    } else {
        concat!(
            "Each night’s build of ",
            env!("PRODUCT_NAME"),
            ", ahead of the next release."
        )
    }
}

pub fn changed(stage: Stage, cx: &mut App) {
    let previous = cx
        .try_global::<Updates>()
        .map(|updates| updates.stage.clone())
        .unwrap_or_default();
    let stage = match stage {
        Stage::Failed { .. } => Stage::Failed {
            found: matches!(
                previous,
                Stage::Found(_) | Stage::Available(_) | Stage::Downloading(_) | Stage::Ready(_)
            ),
        },
        Stage::Idle | Stage::Checking | Stage::Current | Stage::Found(_) | Stage::Available(_)
            if matches!(previous, Stage::Ready(_)) =>
        {
            return;
        }
        stage => stage,
    };
    if stage != previous {
        set(stage, cx);
    }
}

fn set(stage: Stage, cx: &mut App) {
    crate::log!("browser: update stage {}", stage.name());
    let updates = cx.default_global::<Updates>();
    updates.restarting &= matches!(stage, Stage::Ready(_));
    updates
        .recent
        .push_back((std::time::SystemTime::now(), stage.kind()));
    if updates.recent.len() > RECENT {
        updates.recent.pop_front();
    }
    updates.stage = stage;
}

pub fn restarting(cx: &App) -> bool {
    cx.try_global::<Updates>()
        .is_some_and(|updates| updates.restarting)
}

pub fn restart_stopped(cx: &mut App) {
    if restarting(cx) {
        crate::log!("browser: update restart stopped");
        cx.default_global::<Updates>().restarting = false;
    }
}

pub fn went_in(build: u64, own: u64) -> bool {
    own >= build
}

pub fn first_launch_notes(file: &std::path::Path, own: &str) -> Option<String> {
    let last = std::fs::read_to_string(file).ok();
    let last = last.as_deref().map(str::trim);
    if last == Some(own) {
        return None;
    }
    _ = std::fs::write(file, own);
    newer(own, last?).then(|| format!("{}#{own}", crate::build_info::WHATS_NEW))
}

pub const NO_WHATS_NEW: &str = "no-whats-new";

pub fn notes_to_open(notes: Option<String>, dir: &std::path::Path) -> Option<String> {
    let off = dir.join(NO_WHATS_NEW).exists();
    if off && let Some(url) = &notes {
        crate::log!("browser: update notes off: {url}");
    }
    notes.filter(|_| !off)
}

fn newer(own: &str, last: &str) -> bool {
    let numbers = |version: &str| -> Option<Vec<u64>> {
        version
            .split('.')
            .map(|number| number.parse().ok())
            .collect()
    };
    matches!((numbers(own), numbers(last)), (Some(own), Some(last)) if own > last)
}

pub fn didnt_install(cx: &mut App) {
    set(Stage::Failed { found: true }, cx);
}

pub fn stage(cx: &App) -> Stage {
    cx.try_global::<Updates>()
        .map(|updates| updates.stage.clone())
        .unwrap_or_default()
}

pub fn updater(cx: &App) -> Updater {
    cx.try_global::<Updates>()
        .map(|updates| updates.updater)
        .unwrap_or_default()
}

pub fn ready(cx: &App) -> bool {
    matches!(stage(cx), Stage::Ready(_))
}

pub fn command_title(cx: &App) -> &'static str {
    title(ready(cx))
}

pub fn title(ready: bool) -> &'static str {
    if ready { RESTART } else { CHECK_FOR_UPDATES }
}

pub const CHECK_FOR_UPDATES: &str = "Check for Updates…";

pub const RESTART: &str = "Restart to Update";

pub const SHOW: &str = "Show Update";

pub fn observe(cx: &mut App, mut changed: impl FnMut(&mut App) + 'static) -> Subscription {
    cx.observe_global::<Updates>(move |cx| changed(cx))
}

pub fn observe_view<V: 'static>(
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Updates>(changed)
}

pub fn act(action: Action, cx: &mut App) {
    let Some(updates) = cx.try_global::<Updates>() else {
        return;
    };
    if words(updates.updater, &updates.stage)
        .1
        .map(|(offered, _)| offered)
        != Some(action)
    {
        return;
    }
    let Some(host) = updates.host.clone() else {
        return;
    };
    crate::log!("browser: update {} asked", action.name());
    match action {
        Action::Check => host.check(cx),
        Action::Show => host.show(cx),
        Action::Restart => {
            cx.default_global::<Updates>().restarting = true;
            host.restart(cx)
        }
    }
}

pub fn words(
    updater: Updater,
    stage: &Stage,
) -> (Option<SharedString>, Option<(Action, &'static str)>) {
    const CHECK: Option<(Action, &str)> = Some((Action::Check, "Check for Updates"));
    fn named(version: &Option<SharedString>, words: String, unnamed: &str) -> Option<SharedString> {
        Some(if version.is_some() {
            words.into()
        } else {
            SharedString::from(unnamed.to_string())
        })
    }
    let app = env!("PRODUCT_NAME");
    match updater {
        Updater::None => return (None, None),
        Updater::Store => {
            return (
                Some(concat!("The Microsoft Store updates ", env!("PRODUCT_NAME")).into()),
                None,
            );
        }
        Updater::Own => {}
    }
    let v = |version: &Option<SharedString>| version.clone().unwrap_or_default();
    match stage {
        Stage::Idle => (None, CHECK),
        Stage::Checking => (Some("Checking…".into()), None),
        Stage::Current => (
            Some(concat!(env!("PRODUCT_NAME"), " is up to date").into()),
            CHECK,
        ),
        Stage::Found(found) => (
            named(
                found,
                format!("{app} {} is available", v(found)),
                "An update is available",
            ),
            None,
        ),
        Stage::Available(found) => (
            named(
                found,
                format!("{app} {} is available", v(found)),
                "An update is available",
            ),
            Some((Action::Show, SHOW)),
        ),
        Stage::Downloading(found) => (
            named(
                found,
                format!("Downloading {}…", v(found)),
                "Downloading the update…",
            ),
            None,
        ),
        Stage::Ready(found) => (
            named(
                found,
                format!("{app} {} is ready", v(found)),
                "The update is ready",
            ),
            Some((Action::Restart, RESTART)),
        ),
        Stage::Failed { found: false } => (
            Some("Couldn’t check for updates".into()),
            Some((Action::Check, "Try Again")),
        ),
        Stage::Failed { found: true } => (
            Some("The update didn’t install".into()),
            Some((Action::Check, "Try Again")),
        ),
    }
}

#[cfg(test)]
mod tests;
