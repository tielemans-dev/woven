use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Render, WeakEntity,
    Window, div, prelude::*, rgba,
};
use woven_ui::field::{Composer, ComposerState, Effort, ModelChoice};
use woven_ui::model::SurfaceStyle;
use woven_ui::thread::{
    Message, OpenTab, Speaker, Thread, ThreadAction, ThreadHost, ThreadWorkspace, Tile,
    TileFocusState, Verdict,
};
use woven_ui::{AgentState, AgentSummary, Ask, Handover, Move};

use crate::agents::task::{Card, Conversation, Dot, Line, TaskAction, Wait};
use crate::agents::tier::{self, Stop, Tier, Why};
use crate::agents::{self, Step};
use crate::model_menu::ModelPick;
use crate::shell::{MenuEntry, Shell};

#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub thread: Thread,
    pub pending_review: Option<u64>,
    pub composer: ComposerState,
    pub efforts: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Task(TaskAction),
    KeepAccess,
    Stop,
    HandBack(u64),
    AlwaysOn(String),
    Hold(u64),
    Show,
    Front(u64),
    Fold(bool),
    Close,
}

pub fn elapsed(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{} min", seconds / 60),
        _ => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
    }
}

fn handover_line(step: Step) -> &'static str {
    match step {
        Step::SignIn => "Sign in, then hand the tab back.",
        Step::Files { .. } => "Choose the files, then hand the tab back.",
        Step::Back => "It asks for its tab back.",
        Step::HandOff => "Finish this step, then hand the tab back.",
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    (chars.next())
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub fn ask_line(stop: Option<&Stop>, why: Why, tier: Tier) -> String {
    let site = stop.map_or("", |stop| stop.site.as_str());
    let why = tier::why_line(why, tier, site);
    match stop.map(|stop| stop.doing.as_str()) {
        Some(doing) if !doing.is_empty() => format!("{}. {why}", capitalized(doing)),
        _ => why,
    }
}

fn said(from: Speaker, text: &str) -> Message {
    Message {
        from,
        text: text.into(),
    }
}

fn messages_of(conversation: &Conversation) -> Vec<Message> {
    let asked = conversation.asked.as_ref();
    let repeats =
        matches!(conversation.lines.first(), Some(Line::You(text, _)) if text.as_ref() == asked);
    let head = (!asked.is_empty() && !repeats).then(|| said(Speaker::You, asked));
    let lines = conversation.lines.iter().filter_map(|line| match line {
        Line::You(text, _) => Some(said(Speaker::You, text)),
        Line::Said(text) => Some(said(Speaker::Agent, text)),
        Line::Trace(trace) if trace.running => Some(said(Speaker::Live, &trace.line())),
        Line::Trace(trace) => Some(said(Speaker::Trace, &trace.line())),
        Line::Step(step) => Some(said(Speaker::Trace, &step.title)),
        Line::Thinking {
            failed: Some(why), ..
        } => Some(said(Speaker::Agent, why)),
        Line::Thinking { .. } | Line::Ilo(_) => None,
    });
    head.into_iter().chain(lines).collect()
}

fn state_of(card: &Card) -> AgentState {
    match (card.dot, card.wait) {
        (Dot::Done | Dot::Ended, _) => AgentState::Idle,
        (Dot::Working, _) => AgentState::Working,
        (Dot::Waiting, Wait::Step(_) | Wait::Paused(_)) if card.question.is_some() => {
            AgentState::Handoff
        }
        (Dot::Waiting, _) => AgentState::Waiting,
    }
}

pub fn tiles_of(
    conversation: &Conversation,
    card: &Card,
    title: impl Fn(u64) -> Option<String>,
) -> Vec<Tile> {
    let tile = |tab: u64, site: &str| Tile {
        tab,
        title: title(tab).unwrap_or_else(|| site.into()).into(),
        host: site.into(),
    };
    let mut tiles: Vec<Tile> = (conversation.tabs.iter())
        .map(|(tab, site)| tile(*tab, site))
        .collect();
    let handing = card.question.as_ref().map(|question| question.tab);
    if let Some(tab) = handing.filter(|tab| !tiles.iter().any(|tile| tile.tab == *tab)) {
        tiles.push(tile(tab, ""));
    }
    tiles
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clock {
    pub stamp: String,
    pub running: Option<u64>,
    pub took: Option<u64>,
}

pub fn stamp(started: SystemTime, now: SystemTime) -> String {
    let at: chrono::DateTime<chrono::Local> = started.into();
    let today: chrono::DateTime<chrono::Local> = now.into();
    let time = at.format("%-I:%M %p");
    match at.date_naive() == today.date_naive() {
        true => format!("Today {time}"),
        false => format!("{} {time}", at.format("%b %-d")),
    }
}

pub fn build_thread_snapshot(
    card: &Card,
    conversation: &Conversation,
    stop: Option<&Stop>,
    tiles: Vec<Tile>,
    clock: Clock,
) -> Thread {
    let state = state_of(card);
    let ask = match card.wait {
        Wait::Refused(why, Some(lift)) if state == AgentState::Waiting => Some(Ask {
            line: ask_line(stop, why, card.tier).into(),
            lift,
        }),
        _ => None,
    };
    let handover = (card.question.as_ref())
        .filter(|_| state == AgentState::Handoff)
        .map(|question| Handover {
            tab: question.tab,
            line: match question.why.is_empty() {
                true => handover_line(question.step).into(),
                false => question.why.as_ref().into(),
            },
        });
    let line = card.line.as_ref().unwrap_or(&card.status);
    let running_for = clock.running.filter(|_| state == AgentState::Working);
    let doing = match running_for {
        Some(seconds) if !line.is_empty() => format!("{line} · {}", elapsed(seconds)),
        Some(seconds) => elapsed(seconds),
        None => line.to_string(),
    };
    Thread {
        title: card.title.as_ref().into(),
        stamp: clock.stamp.into(),
        running: running_for,
        took: clock.took.filter(|_| state == AgentState::Idle),
        guard_at: stop.filter(|_| ask.is_some()).map(|s| s.appeared),
        allow_site: stop
            .is_some_and(|s| s.why.allows_site_grant() && !s.site.is_empty() && !s.settled)
            && matches!(card.wait, Wait::Refused(why, Some(_)) if why.allows_site_grant()),
        site: (stop.map(|stop| stop.site.as_str()))
            .filter(|_| ask.is_some())
            .unwrap_or_default()
            .into(),
        agent: AgentSummary {
            id: card.agent.as_ref().into(),
            name: card.name.as_ref().into(),
            title: card.title.as_ref().into(),
            running: running_for,
            state,
            doing: doing.into(),
            tab: card.last_tab.or(conversation.on),
            ask,
            handover,
            ..Default::default()
        },
        messages: messages_of(conversation),
        tiles,
        ..Default::default()
    }
}

pub fn model_choices(picks: Vec<ModelPick>, entries: Vec<MenuEntry>) -> (Vec<ModelChoice>, usize) {
    let mut chosen = None;
    let mut models = Vec::new();
    for (pick, entry) in picks.into_iter().zip(entries) {
        let ModelPick::Model(on, id) = pick else {
            continue;
        };
        if !entry.enabled {
            continue;
        }
        if entry.checked {
            chosen = Some(models.len());
        }
        models.push(ModelChoice {
            efforts: Effort::supported(crate::model_menu::efforts_of(&on).iter().copied()),
            provider: on.as_ref().into(),
            id: id.into(),
            label: entry.title.as_ref().into(),
        });
    }
    let chosen = chosen.unwrap_or(models.len());
    (models, chosen)
}

pub fn composer_of(
    conversation: &Conversation,
    mut models: Vec<ModelChoice>,
    model: usize,
) -> (ComposerState, Vec<&'static str>) {
    let (efforts, current) = match &conversation.effort {
        Some((levels, default, picked)) => (levels.clone(), picked.or(*default)),
        None => (Vec::new(), None),
    };
    if let Some(selected) = models.get_mut(model) {
        selected.efforts = Effort::supported(efforts.iter().copied());
    }
    let composer = Composer {
        model,
        effort: current.and_then(Effort::from_code).unwrap_or(Effort::Auto),
        tier: conversation.tier,
    };
    (ComposerState::new(models, composer), efforts)
}

fn matches_task(agents: &agents::Agents, agent: &str, choice: &ModelChoice) -> bool {
    let Some((provider, id)) = agents.thread_model(agent) else {
        return false;
    };
    choice.provider.as_ref() == provider
        && (choice.id.as_ref() == id
            || (id.is_empty()
                && agents::runner::Cli::from_id(&provider)
                    .and_then(|cli| agents.task_default_id(cli))
                    == Some(choice.id.as_ref())))
}

pub fn live_thread(agent: &str, shell: &Shell, cx: &App) -> Option<Live> {
    let agents = agents::global(cx)?;
    let agents = agents.read(cx);
    let task = agents.task(agent)?;
    if agents.explicit_return(agent) && !agents.task_in_profile(agent, shell.space()) {
        return None;
    }
    let card = agents.card(task, cx);
    let conversation = agents.conversation(agent, cx)?;
    let stops = agents.stops(agent);
    let (mut models, _) = (agents.thread_model_menu(agent))
        .map(|(picks, entries)| model_choices(picks, entries))
        .unwrap_or_default();
    for choice in &mut models {
        if let Some(account) = agents
            .loop_accounts()
            .iter()
            .find(|a| a.id == choice.provider.as_ref())
        {
            let listed = if choice.id.is_empty() {
                account.models.first()
            } else {
                account.model(&choice.id)
            };
            if let Some(listed) = listed {
                choice.id = listed.id.clone().into();
                choice.efforts = Effort::supported(listed.caps.efforts.iter().map(String::as_str));
                choice.label = format!("{} · {}", account.maker, listed.name).into();
            }
        } else if let Some(cli) = agents::runner::Cli::from_id(&choice.provider)
            && choice.id.is_empty()
            && let Some(id) = agents.task_default_id(cli)
        {
            choice.id = id.into();
        }
    }
    let model = models
        .iter()
        .position(|choice| matches_task(agents, agent, choice))
        .unwrap_or(models.len());
    let tiles = tiles_of(&conversation, &card, |tab| {
        let known = !shell.page(tab).url.is_empty();
        known.then(|| shell.title(tab).to_string())
    });
    let now = SystemTime::now();
    let clock = Clock {
        stamp: stamp(task.started, now),
        running: (now.duration_since(task.started).ok()).map(|since| since.as_secs()),
        took: (task.ended)
            .and_then(|ended| ended.duration_since(task.started).ok())
            .map(|took| took.as_secs()),
    };
    let mut thread = build_thread_snapshot(&card, &conversation, stops.last(), tiles, clock);
    thread.space = shell.space_name().as_ref().into();
    thread.open_tabs = open_tabs(shell);
    thread.saved_logins = agents.task_saved_logins(agent);
    thread.document_bound_sign_in = agents.document_bound_sign_in();
    thread.speed = agents.task_speed(agent).map(|s| s.name().into());
    let (composer, efforts) = composer_of(&conversation, models, model);
    Some(Live {
        pending_review: agents
            .tool_reviews_in(shell.space(), Some(agent))
            .first()
            .map(|r| r.id),
        thread,
        composer,
        efforts,
    })
}

fn open_tabs(shell: &Shell) -> Vec<OpenTab> {
    let selected = shell.selected();
    let pinned = shell.pinned();
    (pinned.iter().chain(shell.today()))
        .filter(|tab| !shell.page(**tab).url.is_empty())
        .map(|&tab| OpenTab {
            tab,
            title: shell.title(tab).to_string().into(),
            cue: match (tab == selected, pinned.contains(&tab)) {
                (true, _) => "Active tab",
                (false, true) => "Pinned",
                (false, false) => "Tab",
            }
            .into(),
        })
        .collect()
}

pub fn thread_orders(action: ThreadAction, live: &Live) -> Vec<Order> {
    let agent = &live.thread.agent;
    match action {
        ThreadAction::Send {
            prompt,
            model,
            effort,
            tier,
        } => {
            let was = live.composer.composer;
            let mut orders = Vec::new();
            let other_model = live.composer.model() != Some(&model);
            if !live.composer.models.contains(&model)
                || (effort != Effort::Auto && !model.efforts.contains(&effort))
            {
                return Vec::new();
            }
            if other_model {
                orders.push(Order::Task(TaskAction::PickModel(
                    model.provider.to_string().into(),
                    model.id.to_string(),
                )));
            }
            if effort != was.effort || other_model {
                orders.push(Order::Task(TaskAction::PickEffort(
                    effort.code().map(String::from),
                )));
            }
            if tier != was.tier {
                orders.push(Order::Task(TaskAction::PickTier(tier)));
            }
            orders.push(Order::Task(TaskAction::Reply(prompt.into())));
            orders
        }
        ThreadAction::Tile(tab, Move::StepIn) => {
            let handing = agent.handover.as_ref().map(|handover| handover.tab);
            match handing == Some(tab) {
                true => vec![Order::Hold(tab), Order::Show, Order::Front(tab)],
                false => vec![Order::Hold(tab), Order::Front(tab)],
            }
        }
        ThreadAction::Tile(tab, Move::HandBack) => vec![Order::HandBack(tab)],
        ThreadAction::Tile(_, Move::Stop) | ThreadAction::Stop => vec![Order::Stop],
        ThreadAction::Verdict(_, at) if at.is_none() || at != live.thread.guard_at => Vec::new(),
        ThreadAction::Verdict(verdict, _) => match (&agent.ask, verdict) {
            (None, _) => Vec::new(),
            (Some(_), Verdict::Deny) => vec![Order::KeepAccess],
            (Some(_), Verdict::AlwaysOnSite)
                if live.thread.allow_site && !live.thread.site.is_empty() =>
            {
                vec![Order::AlwaysOn(live.thread.site.to_string())]
            }
            (Some(_), Verdict::AlwaysOnSite) => Vec::new(),
            (Some(ask), Verdict::Approve) => vec![Order::Task(TaskAction::SetTier(ask.lift))],
        },
        ThreadAction::SavedLogins(on) => vec![Order::Task(TaskAction::SavedLogins(on))],
        ThreadAction::CollapseSidebar(folded) => vec![Order::Fold(folded)],
        ThreadAction::Close => vec![Order::Close],
    }
}

fn logged(order: &Order) -> String {
    match order {
        Order::Task(TaskAction::Reply(_)) => "Reply".into(),
        order => format!("{order:?}"),
    }
}

fn apply(agent: &str, order: &Order, cx: &mut App) {
    crate::log!("browser: ui2 thread {agent} {}", logged(order));
    let Some(entity) = agents::global(cx) else {
        return;
    };
    let task = agents::is_task(agent);
    entity.update(cx, |agents, cx| match order {
        Order::Task(action) => _ = agents.task_action(agent, action.clone(), cx),
        Order::KeepAccess => agents.keep_access(agent, cx),
        Order::Stop if task => agents.stop_task(agent, cx),
        Order::Stop => agents.stop_agent(agent, cx),
        Order::HandBack(tab) => agents.hand_back(*tab, cx),
        Order::AlwaysOn(site) => agents.allow_site(agent, site, cx),
        Order::Show => agents.task_shown(agent, cx),
        Order::Hold(_) | Order::Front(_) | Order::Fold(_) | Order::Close => {}
    });
}

pub fn handle_thread_action(
    agent: &str,
    action: ThreadAction,
    live: &Live,
    cx: &mut App,
) -> Vec<Order> {
    if matches!(action, ThreadAction::Send { .. }) {
        return Vec::new();
    }
    if let ThreadAction::Verdict(_, at) = &action {
        let current = agents::global(cx)
            .and_then(|a| a.read(cx).stops(agent).last().map(|stop| stop.appeared));
        if current.is_none() || current != *at {
            return Vec::new();
        }
    }
    let orders = thread_orders(action, live);
    for order in &orders {
        apply(agent, order, cx);
    }
    orders
}

struct Glue(WeakEntity<WovenThreadHost>);

impl ThreadHost for Glue {
    fn submit(&self, agent: &str, send: ThreadAction, cx: &mut App) -> Result<(), &'static str> {
        const CHANGED: &str = "The task or its model changed. Review the draft again.";
        let host = self.0.upgrade().ok_or(CHANGED)?.read(cx);
        let shell = host
            .shell
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .ok_or(CHANGED)?
            .read(cx);
        if host.closed || host.agent.as_ref() != agent {
            return Err(CHANGED);
        }
        let live = live_thread(agent, shell, cx).ok_or(CHANGED)?;
        if live.composer != host.live.composer
            || live.thread.speed != host.live.thread.speed
            || live.thread.guard_at != host.live.thread.guard_at
        {
            return Err(CHANGED);
        }
        let space = shell.space();
        let shell_profile = shell.personal_profile().ok_or(CHANGED)?;
        let ThreadAction::Send {
            ref prompt,
            ref model,
            tier,
            ..
        } = send
        else {
            return Err(CHANGED);
        };
        let orders = thread_orders(send.clone(), &live);
        let Some((Order::Task(TaskAction::Reply(_)), changes)) = orders.split_last() else {
            return Err(CHANGED);
        };
        let entity = agents::global(cx).ok_or(CHANGED)?;
        entity.update(cx, |a, cx| {
            if !a.threads()
                || !a.task_access(agent, space)
                || !a
                    .allowed_profiles(agents::profiles::THREADS)
                    .iter()
                    .any(|profile| profile.id == shell_profile)
            {
                return Err("This task is unavailable in this profile. Your draft is still here.");
            }
            if !changes.is_empty() && !a.can_edit_model(agent) {
                return Err("Wait for the task to finish before changing its settings.");
            }
            for change in changes {
                if let Order::Task(action) = change {
                    a.task_action(agent, action.clone(), cx);
                }
            }
            if !matches_task(a, agent, model) || a.task(agent).is_none_or(|task| task.tier != tier)
            {
                return Err(CHANGED);
            }
            a.require_explicit_return(agent);
            a.send_from_composer(agent, prompt, "", Vec::new(), a.goes_in_now(), cx)
        })
    }

    fn thread(&self, _: &str, action: ThreadAction, cx: &mut App) {
        let host = self.0.clone();
        cx.defer(move |cx| {
            host.update(cx, |host, cx| host.route(action, cx)).ok();
        });
    }
}

pub struct WovenThreadHost {
    agent: Arc<str>,
    shell: Option<WeakEntity<Shell>>,
    live: Live,
    workspace: Entity<ThreadWorkspace>,
    folded: bool,
    held: Vec<u64>,
    moved: Vec<(u64, Move)>,
    closed: bool,
}

impl WovenThreadHost {
    pub fn new(live: Live, cx: &mut Context<Self>) -> Self {
        let glue: Rc<dyn ThreadHost> = Rc::new(Glue(cx.entity().downgrade()));
        let (thread, composer) = (live.thread.clone(), live.composer.clone());
        let workspace = cx.new(|cx| ThreadWorkspace::new(glue, thread, composer, cx));
        Self {
            agent: live.thread.agent.id.clone(),
            shell: None,
            live,
            workspace,
            folded: false,
            held: Vec::new(),
            moved: Vec::new(),
            closed: false,
        }
    }

    pub fn open(agent: &str, shell: Entity<Shell>, cx: &mut App) -> Option<Entity<Self>> {
        let live = live_thread(agent, shell.read(cx), cx)?;
        let agents = agents::global(cx)?;
        Some(cx.new(|cx| {
            cx.observe(&agents, |host: &mut Self, _, cx| host.reload(cx))
                .detach();
            cx.observe(&shell, |host: &mut Self, _, cx| host.reload(cx))
                .detach();
            Self {
                shell: Some(shell.downgrade()),
                ..Self::new(live, cx)
            }
        }))
    }

    pub fn workspace(&self) -> &Entity<ThreadWorkspace> {
        &self.workspace
    }

    pub fn live(&self) -> &Live {
        &self.live
    }

    pub fn focus_state(&self, cx: &App) -> TileFocusState {
        self.workspace.read(cx).focus_state()
    }

    pub fn folded(&self) -> bool {
        self.folded
    }

    pub fn held(&self) -> &[u64] {
        &self.held
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn take_moved(&mut self) -> Vec<(u64, Move)> {
        std::mem::take(&mut self.moved)
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        if let Some(live) = live_thread(&self.agent, shell.read(cx), cx) {
            self.set_live(live, cx);
        } else if !self.closed {
            self.closed = true;
            cx.notify();
        }
    }

    pub fn set_live(&mut self, live: Live, cx: &mut Context<Self>) {
        if live == self.live {
            return;
        }
        let thread = live.thread.clone();
        let tabs: Vec<u64> = thread.tiles.iter().map(|tile| tile.tab).collect();
        self.held.retain(|tab| tabs.contains(tab));
        let settings_changed = self.live.composer != live.composer;
        self.live = live;
        (self.workspace).update(cx, |workspace, cx| {
            if settings_changed {
                workspace.set_composer(self.live.composer.clone(), cx);
            }
            workspace.set_thread(thread, SurfaceStyle::default(), cx)
        });
        cx.notify();
    }

    fn route(&mut self, action: ThreadAction, cx: &mut Context<Self>) {
        let orders = handle_thread_action(&self.agent, action, &self.live, cx);
        for order in &orders {
            match order {
                Order::Hold(tab) if !self.held.contains(tab) => self.held.push(*tab),
                Order::HandBack(tab) => {
                    self.held.retain(|held| held != tab);
                    self.moved.push((*tab, Move::HandBack));
                }
                Order::Front(tab) => self.moved.push((*tab, Move::StepIn)),
                Order::Stop => self.held.clear(),
                Order::Fold(folded) => self.folded = *folded,
                Order::Close => self.closed = true,
                _ => {}
            }
        }
        cx.notify();
    }
}

impl Focusable for WovenThreadHost {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.workspace.focus_handle(cx)
    }
}

impl Render for WovenThreadHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pending = self.shell.as_ref().and_then(|shell| {
            let space = shell.upgrade()?.read(cx).space();
            let review = agents::global(cx)?
                .read(cx)
                .tool_reviews_in(space, Some(&self.agent))
                .into_iter()
                .next()?;
            Some((space, review))
        });
        let Some((space, review)) = pending else {
            return self.workspace.clone().into_any_element();
        };
        let t = woven_ui::view::theme_of(window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .rounded(gpui::px(crate::shell::CARD_RADIUS))
            .bg(rgba(t.page))
            .text_color(rgba(t.ink))
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(self.workspace.clone()),
            )
            .child(crate::woven2_settings::rules::approval(t, space, review))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{SharedString, TestAppContext, VisualTestContext};

    use super::*;
    use crate::agents::Question;
    use crate::agents::task::{Live as Shown, Trace, Word};

    fn card(dot: Dot, wait: Wait) -> Card {
        Card {
            agent: "task-1".into(),
            home: 1,
            space: 2,
            name: "Claude".into(),
            replies: true,
            title: "Trains to Oslo".into(),
            unnamed: false,
            status: "Working".into(),
            steps: Vec::new(),
            last_tab: Some(4),
            line: Some("Comparing fares".into()),
            ended_at: None,
            asks: false,
            dot,
            wait,
            word: Word::for_dot(dot),
            pages: vec![4, 6],
            kept_picture: None,
            tier: Tier::Work,
            question: None,
            open: Vec::new(),
            page_steps: Vec::new(),
            retry: false,
            fix: None,
            kept: Vec::new(),
        }
    }

    fn conversation() -> Conversation {
        Conversation {
            worker_run: false,
            agent: "task-1".into(),
            name: "Claude".into(),
            title: "Trains to Oslo".into(),
            about: "Claude · Working".into(),
            asked: "Find the cheapest train to Oslo".into(),
            asked_images: Vec::new(),
            page: None,
            lines: vec![
                Line::Trace(Trace {
                    key: 0,
                    running: false,
                    took: Some(65),
                    started: None,
                    items: Vec::new(),
                }),
                Line::Said("Two options on the screen.".into()),
                Line::you("take the earlier one"),
                Line::Thinking {
                    key: 1,
                    failed: None,
                },
            ],
            chips: Vec::new(),
            tabs: vec![(4, "rail.example".into()), (6, "rail.example".into())],
            on: Some(4),
            handed: Vec::new(),
            stoppable: true,
            live: Shown::Working,
            open: None,
            answers: Vec::new(),
            writing: false,
            tier: Tier::Work,
            finished: Vec::new(),
            folder: None,
            files: Vec::new(),
            adds_files: false,
            images_in: false,
            model: None,
            effort: Some((vec!["low", "medium", "high"], Some("medium"), None)),
            queued: Vec::new(),
        }
    }

    fn stop() -> Stop {
        Stop {
            agent: "claude-code".into(),
            tab: 4,
            at: "github.com".into(),
            site: "github.com".into(),
            doing: "posting a comment on github.com".into(),
            kind: "posting a comment".into(),
            why: Why::Message,
            tier: Tier::Work,
            count: 1,
            appeared: std::time::Instant::now(),
            after: 0,
            traced: 0,
            settled: false,
            pays: false,
        }
    }

    fn titled(tab: u64) -> Option<String> {
        match tab {
            4 => Some("Fares".into()),
            5 => Some("Checkout".into()),
            _ => None,
        }
    }

    fn opus() -> ModelChoice {
        ModelChoice {
            provider: "claude".into(),
            efforts: Effort::supported(crate::model_menu::efforts_of("claude").iter().copied()),
            id: "claude-opus-5-5".into(),
            label: "Opus 5.5".into(),
        }
    }

    fn sonnet() -> ModelChoice {
        ModelChoice {
            provider: "claude".into(),
            efforts: Effort::supported(crate::model_menu::efforts_of("claude").iter().copied()),
            id: "claude-sonnet-5-5".into(),
            label: "Sonnet 5.5".into(),
        }
    }

    fn live(card: &Card, stop: Option<&Stop>) -> Live {
        let conversation = conversation();
        let tiles = tiles_of(&conversation, card, titled);
        let clock = Clock {
            stamp: "Today 9:34 PM".into(),
            running: Some(185),
            took: Some(28),
        };
        let thread = build_thread_snapshot(card, &conversation, stop, tiles, clock);
        let (composer, efforts) = composer_of(&conversation, vec![opus(), sonnet()], 0);
        Live {
            pending_review: None,
            thread,
            composer,
            efforts,
        }
    }

    fn texts(thread: &Thread) -> Vec<(Speaker, &str)> {
        (thread.messages.iter())
            .map(|message| (message.from, message.text.as_ref()))
            .collect()
    }

    #[test]
    fn a_working_task_maps_its_words_tiles_and_running_time() {
        let thread = live(&card(Dot::Working, Wait::Other), None).thread;
        assert_eq!(thread.agent.state, AgentState::Working);
        assert_eq!(thread.agent.id.as_ref(), "task-1");
        assert_eq!(thread.agent.doing.as_ref(), "Comparing fares · 3 min");
        assert_eq!(thread.agent.tab, Some(4));
        assert_eq!(
            (thread.title.as_ref(), thread.agent.title.as_ref()),
            ("Trains to Oslo", "Trains to Oslo"),
            "the thread and its sidebar row read the task title"
        );
        assert_eq!(
            (thread.stamp.as_ref(), thread.running, thread.took),
            ("Today 9:34 PM", Some(185), None)
        );
        assert_eq!(
            (thread.agent.ask.as_ref(), thread.agent.handover.as_ref()),
            (None, None)
        );
        let texts = texts(&thread);
        assert_eq!(texts[0], (Speaker::You, "Find the cheapest train to Oslo"));
        assert_eq!(
            texts[1].0,
            Speaker::Trace,
            "a finished trace is a quiet step row"
        );
        assert!(texts[1].1.starts_with("Worked for"), "{}", texts[1].1);
        assert_eq!(
            texts[2..],
            [
                (Speaker::Agent, "Two options on the screen."),
                (Speaker::You, "take the earlier one"),
            ],
            "a bare thinking line draws nothing"
        );
        let tiles: Vec<(u64, &str, &str)> = (thread.tiles.iter())
            .map(|tile| (tile.tab, tile.title.as_ref(), tile.host.as_ref()))
            .collect();
        assert_eq!(
            tiles,
            [
                (4, "Fares", "rail.example"),
                (6, "rail.example", "rail.example")
            ],
            "a tab the shell doesn't know keeps its site as its title"
        );
    }

    #[test]
    fn the_asked_prompt_is_not_said_twice() {
        let mut conversation = conversation();
        conversation
            .lines
            .insert(0, Line::you("Find the cheapest train to Oslo"));
        let texts: Vec<Message> = messages_of(&conversation);
        let asked = (texts.iter())
            .filter(|message| message.text.as_ref() == "Find the cheapest train to Oslo")
            .count();
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_guard_stop_drafts_the_action_and_answers_through_access() {
        let waiting = card(Dot::Waiting, Wait::Refused(Why::Message, Some(Tier::Full)));
        let live = live(&waiting, Some(&stop()));
        let ask = live.thread.agent.ask.clone().expect("the guard asks");
        assert_eq!(live.thread.agent.state, AgentState::Waiting);
        assert_eq!(ask.lift, Tier::Full);
        assert!(
            ask.line.starts_with("Posting a comment on github.com. "),
            "{}",
            ask.line
        );
        assert!(ask.line.len() > "Posting a comment on github.com. ".len());
        assert_eq!(live.thread.agent.doing.as_ref(), "Comparing fares");
        assert_eq!(live.thread.site.as_ref(), "github.com");
        let lifted = vec![Order::Task(TaskAction::SetTier(Tier::Full))];
        assert_eq!(
            thread_orders(
                ThreadAction::Verdict(Verdict::Approve, live.thread.guard_at),
                &live
            ),
            lifted
        );
        let at = live.thread.guard_at;
        assert!(thread_orders(ThreadAction::Verdict(Verdict::AlwaysOnSite, at), &live).is_empty());
        assert!(thread_orders(ThreadAction::Verdict(Verdict::Approve, None), &live).is_empty());
        assert_eq!(
            thread_orders(ThreadAction::Verdict(Verdict::Deny, at), &live),
            [Order::KeepAccess]
        );
        let mut ordinary = stop();
        ordinary.why = Why::Act;
        ordinary.tier = Tier::Look;
        let mut allowed = self::live(
            &card(Dot::Waiting, Wait::Refused(Why::Act, Some(Tier::Work))),
            Some(&ordinary),
        );
        let at = allowed.thread.guard_at;
        assert_eq!(
            thread_orders(ThreadAction::Verdict(Verdict::AlwaysOnSite, at), &allowed),
            [Order::AlwaysOn("github.com".into())]
        );
        allowed.thread.site = "".into();
        assert!(
            thread_orders(ThreadAction::Verdict(Verdict::AlwaysOnSite, at), &allowed).is_empty()
        );
        let no_stop = ask_line(None, Why::Message, Tier::Work);
        assert_eq!(no_stop, tier::why_line(Why::Message, Tier::Work, ""));
    }

    #[test]
    fn a_verdict_without_an_ask_does_nothing() {
        let live = live(&card(Dot::Working, Wait::Other), None);
        for verdict in [Verdict::Approve, Verdict::AlwaysOnSite, Verdict::Deny] {
            assert_eq!(
                thread_orders(ThreadAction::Verdict(verdict, live.thread.guard_at), &live),
                Vec::<Order>::new()
            );
        }
    }

    #[test]
    fn a_two_factor_handoff_brings_its_tab_and_steps_in_on_it() {
        let mut handing = card(Dot::Waiting, Wait::Step(Step::HandOff));
        handing.question = Some(Question {
            id: 1,
            agent: "task-1".into(),
            from: "task-1".into(),
            why: "Enter the code from your phone, then hand the tab back.".into(),
            tab: 5,
            back: false,
            step: Step::HandOff,
        });
        let live = live(&handing, None);
        assert_eq!(live.thread.agent.state, AgentState::Handoff);
        let handover = live.thread.agent.handover.clone().expect("a handover");
        assert_eq!(handover.tab, 5);
        assert_eq!(
            handover.line.as_ref(),
            "Enter the code from your phone, then hand the tab back."
        );
        assert!(
            (live.thread.tiles.iter())
                .any(|tile| tile.tab == 5 && tile.title.as_ref() == "Checkout"),
            "the asked tab is a tile even outside the task's pages"
        );
        assert_eq!(
            thread_orders(ThreadAction::Tile(5, Move::StepIn), &live),
            [Order::Hold(5), Order::Show, Order::Front(5)]
        );
        assert_eq!(
            thread_orders(ThreadAction::Tile(4, Move::StepIn), &live),
            [Order::Hold(4), Order::Front(4)],
            "taking over any tile brings its page in front"
        );
        assert_eq!(
            thread_orders(ThreadAction::Tile(5, Move::HandBack), &live),
            [Order::HandBack(5)]
        );
        let mut sign_in = handing.clone();
        sign_in.question.as_mut().unwrap().why = SharedString::default();
        sign_in.question.as_mut().unwrap().step = Step::SignIn;
        let thread = build_thread_snapshot(
            &sign_in,
            &conversation(),
            None,
            Vec::new(),
            Clock::default(),
        );
        assert_eq!(
            thread.agent.handover.unwrap().line.as_ref(),
            "Sign in, then hand the tab back."
        );
    }

    #[test]
    fn a_finished_task_rests_without_asks_or_a_clock() {
        let mut done = card(Dot::Done, Wait::Other);
        done.line = None;
        done.status = "Done".into();
        let thread = live(&done, None).thread;
        assert_eq!(thread.agent.state, AgentState::Idle);
        assert_eq!(thread.agent.doing.as_ref(), "Done");
        assert_eq!((thread.running, thread.took), (None, Some(28)));
        assert_eq!((thread.agent.ask, thread.agent.handover), (None, None));
        assert_eq!(
            live(&card(Dot::Ended, Wait::Other), None)
                .thread
                .agent
                .state,
            AgentState::Idle
        );
    }

    #[test]
    fn running_time_reads_in_words() {
        assert_eq!(elapsed(12), "12s");
        assert_eq!(elapsed(185), "3 min");
        assert_eq!(elapsed(3 * 3600 + 5 * 60), "3 h 5 min");
    }

    #[test]
    fn the_composer_starts_from_the_tasks_model_effort_and_access() {
        let picks = vec![
            ModelPick::Nothing,
            ModelPick::Model("claude".into(), "claude-opus-5-5".into()),
            ModelPick::Model("claude".into(), "claude-sonnet-5-5".into()),
            ModelPick::Settings,
        ];
        let entries = vec![
            MenuEntry::named("Claude", false),
            MenuEntry::named("Opus 5.5", true),
            MenuEntry {
                checked: true,
                ..MenuEntry::named("Sonnet 5.5", true)
            },
            MenuEntry::named("Settings", true),
        ];
        let (models, chosen) = model_choices(picks, entries);
        assert_eq!(models, [opus(), sonnet()]);
        assert_eq!(chosen, 1);
        let mut conversation = conversation();
        conversation.tier = Tier::Full;
        conversation.effort = Some((vec!["low", "high"], Some("low"), Some("high")));
        let (composer, efforts) = composer_of(&conversation, models, chosen);
        assert_eq!(composer.model().unwrap().id, sonnet().id);
        assert_eq!(
            composer.efforts(),
            [Effort::Low, Effort::High, Effort::Auto]
        );
        assert_eq!(composer.composer.effort, Effort::High);
        assert_eq!(composer.composer.tier, Tier::Full);
        assert_eq!(efforts, ["low", "high"]);
    }

    #[test]
    fn a_reply_changes_only_the_settings_you_moved_then_sends() {
        let live = live(&card(Dot::Working, Wait::Other), None);
        let send = |model, effort, tier| ThreadAction::Send {
            prompt: "take the earlier one".into(),
            model,
            effort,
            tier,
        };
        let reply = Order::Task(TaskAction::Reply("take the earlier one".into()));
        assert_eq!(
            thread_orders(
                send(
                    live.composer.model().unwrap().clone(),
                    Effort::Medium,
                    Tier::Work
                ),
                &live
            ),
            [reply.clone()]
        );
        let moved = thread_orders(send(sonnet(), Effort::High, Tier::Full), &live);
        assert_eq!(
            format!("{:?}", moved[0]),
            r#"Task(PickModel("claude", "claude-sonnet-5-5"))"#,
            "the model you picked reaches the task"
        );
        assert_eq!(
            moved[1..],
            [
                Order::Task(TaskAction::PickEffort(Some("high".into()))),
                Order::Task(TaskAction::PickTier(Tier::Full)),
                reply.clone(),
            ]
        );
        let mut plain = live.clone();
        plain.efforts.clear();
        let stranger = ModelChoice {
            id: "elsewhere".into(),
            ..opus()
        };
        assert!(thread_orders(send(stranger, Effort::Low, Tier::Work), &plain).is_empty());
    }

    #[test]
    fn stop_and_close_and_the_sidebar_route_as_orders() {
        let live = live(&card(Dot::Working, Wait::Other), None);
        assert_eq!(thread_orders(ThreadAction::Stop, &live), [Order::Stop]);
        assert_eq!(
            thread_orders(ThreadAction::SavedLogins(true), &live),
            [Order::Task(TaskAction::SavedLogins(true))],
            "the thread's own saved logins, never the setting"
        );
        assert_eq!(
            thread_orders(ThreadAction::Tile(4, Move::Stop), &live),
            [Order::Stop]
        );
        assert_eq!(thread_orders(ThreadAction::Close, &live), [Order::Close]);
        assert_eq!(
            thread_orders(ThreadAction::CollapseSidebar(true), &live),
            [Order::Fold(true)]
        );
        let logged_reply = logged(&Order::Task(TaskAction::Reply("secret words".into())));
        assert_eq!(logged_reply, "Reply", "the log never holds what you typed");
    }

    fn host(
        live: Live,
        cx: &mut TestAppContext,
    ) -> (Entity<WovenThreadHost>, &mut VisualTestContext) {
        let (host, cx) = cx.add_window_view(|_, cx| WovenThreadHost::new(live, cx));
        cx.run_until_parked();
        (host, cx)
    }

    fn at(
        host: &Entity<WovenThreadHost>,
        cx: &mut VisualTestContext,
    ) -> (TileFocusState, bool, Vec<u64>) {
        host.read_with(cx, |host, cx| {
            (host.focus_state(cx), host.folded(), host.held().to_vec())
        })
    }

    #[gpui::test]
    fn a_clicked_tile_watches_pauses_hands_back_and_returns(cx: &mut TestAppContext) {
        let (host, cx) = host(live(&card(Dot::Working, Wait::Other), None), cx);
        let workspace = host.read_with(cx, |host, _| host.workspace().clone());
        assert_eq!(at(&host, cx), (TileFocusState::Overview, false, vec![]));

        workspace.update(cx, |workspace, cx| workspace.focus_tile(4, cx));
        assert_eq!(
            at(&host, cx),
            (TileFocusState::WatchingLive { tab_id: 4 }, true, vec![]),
            "the sidebar folds and the agent keeps working"
        );

        workspace.update(cx, |workspace, cx| workspace.page_input(cx));
        assert_eq!(
            at(&host, cx),
            (
                TileFocusState::InteractingPaused { tab_id: 4 },
                true,
                vec![4]
            ),
            "touching the page holds the tab for you"
        );

        workspace.update(cx, |workspace, cx| workspace.hand_back(cx));
        assert_eq!(
            at(&host, cx),
            (TileFocusState::WatchingLive { tab_id: 4 }, true, vec![]),
            "handing back resumes live watching"
        );

        workspace.update(cx, |workspace, cx| workspace.leave_focus(cx));
        assert_eq!(at(&host, cx), (TileFocusState::Overview, false, vec![]));
        assert!(!host.read_with(cx, |host, _| host.closed()));
        workspace.update(cx, |workspace, cx| workspace.close(cx));
        assert!(host.read_with(cx, |host, _| host.closed()));
    }

    #[test]
    fn the_stamp_reads_today_or_the_date() {
        let now = SystemTime::now();
        assert!(stamp(now, now).starts_with("Today "));
        let week = now - std::time::Duration::from_secs(7 * 24 * 3600);
        assert!(!stamp(week, now).starts_with("Today"));
    }

    #[gpui::test]
    fn taking_over_the_handed_tab_keeps_the_thread_open_beside_the_page(cx: &mut TestAppContext) {
        let mut handing = card(Dot::Waiting, Wait::Step(Step::SignIn));
        handing.question = Some(Question {
            id: 1,
            agent: "task-1".into(),
            from: "task-1".into(),
            why: SharedString::default(),
            tab: 4,
            back: false,
            step: Step::SignIn,
        });
        let (host, cx) = host(live(&handing, None), cx);
        let workspace = host.read_with(cx, |host, _| host.workspace().clone());
        let moved = |cx: &mut VisualTestContext| host.update(cx, |host, _| host.take_moved());

        workspace.update(cx, |workspace, cx| workspace.tile(6, Move::StepIn, cx));
        assert_eq!(moved(cx), [(6, Move::StepIn)], "its page comes in front");
        assert!(!host.read_with(cx, |host, _| host.closed()));

        workspace.update(cx, |workspace, cx| workspace.handoff_move(Move::StepIn, cx));
        assert_eq!(moved(cx), [(4, Move::StepIn)]);
        assert!(
            !host.read_with(cx, |host, _| host.closed()),
            "the thread stays open in focus beside the handed page"
        );
        assert_eq!(
            at(&host, cx),
            (
                TileFocusState::InteractingPaused { tab_id: 4 },
                true,
                vec![6, 4]
            )
        );

        workspace.update(cx, |workspace, cx| workspace.tile(4, Move::HandBack, cx));
        assert_eq!(moved(cx), [(4, Move::HandBack)]);
        assert_eq!(at(&host, cx).2, [6]);
    }

    #[gpui::test]
    fn stopping_returns_every_held_tab_and_a_vanished_tile_is_let_go(cx: &mut TestAppContext) {
        let first = live(&card(Dot::Working, Wait::Other), None);
        let (host, cx) = host(first.clone(), cx);
        let workspace = host.read_with(cx, |host, _| host.workspace().clone());
        workspace.update(cx, |workspace, cx| {
            workspace.focus_tile(6, cx);
            workspace.page_input(cx);
        });
        assert_eq!(host.read_with(cx, |host, _| host.held().to_vec()), [6]);
        let mut fewer = first.clone();
        fewer.thread.tiles.retain(|tile| tile.tab != 6);
        host.update(cx, |host, cx| host.set_live(fewer, cx));
        assert_eq!(
            at(&host, cx),
            (TileFocusState::Overview, false, vec![]),
            "a closed tab ends focus and unfolds the sidebar"
        );
        host.update(cx, |host, cx| host.set_live(first, cx));
        workspace.update(cx, |workspace, cx| {
            workspace.focus_tile(4, cx);
            workspace.page_input(cx);
            workspace.stop(cx);
        });
        assert_eq!(
            host.read_with(cx, |host, _| host.held().to_vec()),
            Vec::<u64>::new()
        );
    }
}
