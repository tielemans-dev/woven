pub(crate) mod drive;
mod live;
mod modal;
mod peek;
mod pill;
mod step;

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

use browser::agents::task::{Card, Dot, TaskAction, Wait};
use browser::agents::{self, Agents, Step};
use browser::log;
use browser::shell::Shell;
use browser::woven2_settings::{self, Ui2Prefs};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, TitlebarOptions, WeakEntity, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, prelude::*, px, size,
};
use woven_ui::settings::{AddressPill, Sidebar, StartMode, TabLayout};

use step::{Front, Steps};
use woven_ui::{
    ActivityEntry as LogLine, AgentState, AgentSummary as Agent, Answer, Ask, Handover, Move,
    RailFrame, SheetAction, Snapshot, WovenShell,
};

use crate::engine::Engine;
use crate::{ns_view, platform};
use browser::bc_safe;

pub(crate) use modal::history::{history_listed, journal_changed, open_history, recent_visits};
pub(crate) use modal::reader;
pub(crate) use modal::search::{forget_search_history, search_history};
pub(crate) use modal::{
    close_composer, compose, has_overlay, home_address, home_ask, open_modal, search_tabs,
    split_field, suggested,
};
pub(crate) use peek::peeked_later;

pub(crate) fn peek_note(window: bc_safe::Id, note: Option<gpui::SharedString>, cx: &mut App) {
    if active(window) {
        pill::peek_note(window, note, cx);
    }
}
#[cfg(target_os = "macos")]
pub(crate) use pill::find_selection;
pub(crate) use pill::{dismiss_popover, find, find_next, found, open_site_controls};

struct Live {
    window: bc_safe::Id,
    ui_view: *mut c_void,
    shell: WeakEntity<Shell>,
    engine: Rc<Engine>,
    woven: WeakEntity<WovenShell>,
    sidebar: Option<Sidebar>,
    drafts: modal::Drafts,
    page_fullscreen: bool,
}

thread_local! {
    static LIVE: RefCell<Vec<Live>> = const { RefCell::new(Vec::new()) };
    static STEPS: RefCell<Steps> = RefCell::new(Steps::default());
}

fn live(window: bc_safe::Id) -> Option<(Entity<Shell>, Rc<Engine>, *mut c_void)> {
    LIVE.with_borrow(|all| {
        let live = all.iter().find(|live| live.window == window)?;
        Some((live.shell.upgrade()?, live.engine.clone(), live.ui_view))
    })
}

fn woven_of(window: bc_safe::Id) -> Option<Entity<WovenShell>> {
    LIVE.with_borrow(|all| {
        (all.iter().find(|live| live.window == window))?
            .woven
            .upgrade()
    })
}

fn snapshot_of(window: bc_safe::Id, cx: &App) -> Option<Snapshot> {
    let woven = woven_of(window)?;
    Some(woven.read(cx).snapshot().clone())
}

pub(crate) fn active(window: bc_safe::Id) -> bool {
    live(window).is_some()
}

pub(crate) fn sidebar_visible(window: bc_safe::Id, cx: &App) -> bool {
    woven_of(window).is_some_and(|woven| woven.read(cx).expanded())
}

pub(crate) fn open_downloads(window: bc_safe::Id, cx: &mut App) -> bool {
    let Some(woven) = woven_of(window) else {
        return false;
    };
    log!("browser: ui2 downloads");
    woven.update(cx, |woven, cx| {
        woven.open_tray(woven_ui::sheet::Tray::Downloads, cx);
    });
    true
}

pub(crate) fn field(
    window: bc_safe::Id,
    editing: Option<(u64, gpui::SharedString)>,
    cx: &mut App,
) -> bool {
    let ask = editing.is_none()
        && prefs(cx).start_mode == StartMode::Ask
        && live(window).is_some_and(|(shell, ..)| !shell.read(cx).private());
    let mode = if ask {
        woven_ui::field::FieldMode::Ask
    } else {
        woven_ui::field::FieldMode::Search
    };
    field_in(window, editing, mode, cx)
}

pub(crate) fn field_in(
    window: bc_safe::Id,
    editing: Option<(u64, gpui::SharedString)>,
    mode: woven_ui::field::FieldMode,
    cx: &mut App,
) -> bool {
    if live(window).is_none() {
        return false;
    }
    modal::field_in(window, editing, mode, cx);
    true
}

fn front_window_key() {
    let (_, ui_view) = crate::browser_windows::front();
    if !ui_view.is_null() {
        unsafe { platform::host_activate(ui_view) };
    }
}

pub(crate) fn reveal_tab(window: bc_safe::Id, tab: u64, cx: &mut App) {
    if let Some(woven) = woven_of(window) {
        woven.update(cx, |woven, cx| woven.reveal_tab(tab, cx));
    }
}

pub(crate) fn toggle_sidebar(window: bc_safe::Id, cx: &mut App) -> bool {
    let Some(woven) = woven_of(window) else {
        return false;
    };
    woven.update(cx, |woven, cx| woven.toggle_rail(cx));
    true
}

pub(crate) fn top_bar_changed(tab: u64, occupied: bool, header_height: f64, cx: &mut App) {
    pill::top_bar_changed(tab, pill::probe(occupied, header_height), cx);
}

pub(crate) fn tab_closed(tab: u64) {
    pill::forget_probe(tab);
    pill::forget_zoom(tab);
}

pub(crate) fn zoomed(window: bc_safe::Id, tab: u64, percent: i32, cx: &mut App) -> bool {
    pill::zoomed(window, tab, percent, cx)
}

pub(crate) fn rezoom(cx: &mut App) {
    pill::rezoom(cx)
}

pub(crate) fn site_read(
    tab: u64,
    site: &crate::site_controls::Site,
    floating: Option<bool>,
    cx: &mut App,
) {
    let mut read = pill::SiteRead::of(tab, &site.permissions);
    read.system_engine = site.system_engine;
    read.picture_in_picture = floating;
    read.blocking = site
        .ad_blocking
        .map(|on| (on, std::sync::Arc::from(site.ad_blocked.as_ref())));
    pill::site_read(tab, read, cx);
}

fn prefs(cx: &mut App) -> Ui2Prefs {
    if let Some(prefs) = cx.try_global::<Ui2Prefs>() {
        return prefs.clone();
    }
    let prefs = woven2_settings::ui2_prefs(cx);
    cx.set_global(prefs.clone());
    prefs
}

fn pin_to(sidebar: Sidebar, kept: Option<Sidebar>, pinned: bool) -> bool {
    kept != Some(sidebar) && pinned != (sidebar == Sidebar::Pinned)
}

fn follow_prefs(window: bc_safe::Id, woven: &mut WovenShell, cx: &mut gpui::Context<WovenShell>) {
    let prefs = prefs(cx);
    if let Some((shell, ..)) = live(window) {
        shell.update(cx, |shell, cx| {
            shell.desktop_layout(
                prefs.tab_layout == TabLayout::Horizontal,
                prefs.show_full_url,
                prefs.address_pill == AddressPill::Smart,
                prefs.show_capture_menu,
                cx,
            )
        });
    }
    let sidebar = prefs.sidebar;
    let kept = LIVE.with_borrow_mut(|all| {
        let live = all.iter_mut().find(|live| live.window == window)?;
        live.sidebar.replace(sidebar)
    });
    if pin_to(sidebar, kept, woven.expanded()) {
        woven.set_expanded(sidebar == Sidebar::Pinned, cx);
    }
    refresh(window, woven, cx);
}

fn find_space(window: bc_safe::Id, cx: &mut App) {
    if let Some(woven) = woven_of(window) {
        woven.update(cx, |woven, cx| woven.find_space(cx));
    }
}

pub(crate) fn closed(window: bc_safe::Id) {
    LIVE.with_borrow_mut(|all| all.retain(|live| live.window != window));
    STEPS.with_borrow_mut(|steps| steps.closed(window));
    pill::closed(window);
}

struct Glue {
    window: bc_safe::Id,
    shell: WeakEntity<Shell>,
    engine: Rc<Engine>,
    ui_view: *mut c_void,
}

impl woven_ui::Host for Glue {
    fn profile_badge(
        &self,
        space: u64,
        theme: &woven_ui::tokens::Theme,
        cx: &App,
    ) -> Option<(woven_ui::icon::Icon, u32)> {
        Some(browser::woven2_settings::profiles::space_badge(
            space, theme, cx,
        ))
    }
    fn preview_space(&self, id: u64, cx: &App) -> Option<Snapshot> {
        let shell = self.shell.upgrade()?;
        let shell = shell.read(cx);
        let mut page = live::preview_space(shell, id, cx)?;
        if !shell.private() {
            page.agents = live_agents(id, cx);
        }
        Some(with_layout(page, cx.try_global::<Ui2Prefs>()))
    }

    fn select(&self, tab: u64, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |shell, cx| shell.activate_sidebar_tab(tab, cx));
        }
    }

    fn preview_media(&self, tab: u64, frame: Option<Bounds<gpui::Pixels>>, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |shell, cx| shell.preview_media(tab, frame, cx));
        }
    }

    fn place(&self, frame: RailFrame, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            place_rail(self.ui_view, &shell, frame, cx);
        }
    }

    fn focus_agent(&self, agent: &str, tab: Option<u64>, cx: &mut App) {
        let window = self.window;
        let agent = agent.to_string();
        let engine = self.engine.clone();
        cx.defer(move |cx| {
            if !open_thread(window, &agent, cx)
                && !agents::global(cx).is_some_and(|a| a.read(cx).explicit_return(&agent))
                && let Some(tab) = tab
            {
                browser::navigator::Navigator::select_tab(engine.as_ref(), tab, cx);
            }
        });
    }

    fn workspace(&self, agent: Option<&str>, cx: &mut App) {
        let window = self.window;
        match agent {
            Some(agent) => {
                log!("browser: ui2 thread {agent}");
                let agent = agent.to_string();
                cx.defer(move |cx| _ = open_thread(window, &agent, cx));
            }
            None => {
                log!("browser: ui2 thread closed");
                cx.defer(move |cx| modal::close_thread(window, cx));
            }
        }
    }

    fn shortcut(&self, action: &SheetAction, cx: &App) -> Option<String> {
        use browser::shell::{Command, user_keys};
        let command = match action {
            SheetAction::NewTab => Command::NewTab,
            SheetAction::AdjacentTab(_) => Command::AdjacentTab,
            SheetAction::PinTab(_) => Command::TogglePin,
            SheetAction::CopyUrl(_) => Command::CopyUrl,
            SheetAction::CloseTab(_) => Command::CloseTab,
            _ => return None,
        };
        user_keys(cx).label(command)
    }

    fn sheet(&self, action: SheetAction, cx: &mut App) {
        log!("browser: ui2 sheet {action:?}");
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        live::act(&shell, self.engine.as_ref(), action, cx);
    }

    fn handoff(&self, agent: &str, tab: u64, step: Move, cx: &mut App) {
        log!("browser: ui2 handoff {agent} tab {tab} {step:?}");
        let window = self.window;
        if step != Move::Stop
            && agents::global(cx).is_some_and(|a| a.read(cx).explicit_return(agent))
        {
            let agent = agent.to_owned();
            cx.defer(move |cx| {
                open_thread(window, &agent, cx);
            });
            return;
        }
        match step {
            Move::StepIn => {
                show_task(agent, cx);
                cx.defer(move |cx| step_in(window, tab, cx));
            }
            Move::HandBack => {
                with_agents(cx, |agents, cx| agents.hand_back(tab, cx));
                cx.defer(move |cx| handed_back(window, tab, cx));
            }
            Move::Stop => {}
        }
    }

    fn answer(&self, agent: &str, answer: Answer, cx: &mut App) {
        log!("browser: ui2 access {agent} {answer:?}");
        let agent = agent.to_string();
        with_agents(cx, move |agents, cx| match answer {
            Answer::Task(tier) => _ = agents.task_action(&agent, TaskAction::SetTier(tier), cx),
            Answer::Deny => agents.keep_access(&agent, cx),
        });
    }

    fn stop(&self, agent: &str, cx: &mut App) {
        log!("browser: ui2 stop {agent}");
        let agent = agent.to_string();
        with_agents(cx, move |agents, cx| match agents::is_task(&agent) {
            true => agents.stop_task(&agent, cx),
            false => agents.stop_agent(&agent, cx),
        });
    }
}

fn with_agents(cx: &mut App, change: impl FnOnce(&mut Agents, &mut gpui::Context<Agents>)) {
    if let Some(agents) = agents::global(cx) {
        agents.update(cx, change);
    }
}

struct InWindow(bc_safe::Id);

impl Front for InWindow {
    fn selected(&self, cx: &App) -> u64 {
        let _ = cx;
        bc_safe::window_selected(self.0)
    }

    fn close_overlay(&self, cx: &mut App) {
        modal::close_thread(self.0, cx);
    }

    fn select(&self, tab: u64, cx: &mut App) {
        if let Some((_, engine, _)) = live(self.0) {
            browser::navigator::Navigator::select_tab(engine.as_ref(), tab, cx);
        }
    }

    fn focus_page(&self, _: &mut App) {
        bc_safe::window_focus_page(self.0);
    }
}

fn step_in(window: bc_safe::Id, tab: u64, cx: &mut App) {
    log!("browser: ui2 step in tab {tab}");
    let mut steps = STEPS.take();
    steps.step_in(window, tab, &InWindow(window), cx);
    STEPS.set(steps);
}

fn press_page(window: bc_safe::Id, (x, y): (f32, f32)) {
    if x < woven_ui::thread::docked_width() {
        return;
    }
    if let Some((_, _, ui_view)) = live(window) {
        log!("browser: ui2 press handed to the page at {x:.0},{y:.0}");
        unsafe { platform::host_press_page(ui_view, x.into(), y.into()) };
    }
}

fn handed_back(window: bc_safe::Id, tab: u64, cx: &mut App) {
    let mut steps = STEPS.take();
    let back = steps.hand_back(window, tab, &InWindow(window), cx);
    STEPS.set(steps);
    log!("browser: ui2 handed back tab {tab} to {back:?}");
}

fn thread_moved(window: bc_safe::Id, agent: &str, moved: Vec<(u64, Move)>, cx: &mut App) -> bool {
    if let Some(a) = agents::global(cx)
        && a.read(cx).explicit_return(agent)
    {
        let Some((shell, ..)) = live(window) else {
            return false;
        };
        let home = shell.read(cx).space();
        for (tab, step) in moved {
            if step == Move::Stop {
                continue;
            }
            if let Some(control) = a.read(cx).private_tab(agent, home, Some(tab), cx)
                && (step == Move::StepIn || control.protected())
                && let Ok(held) = a.update(cx, |a, cx| a.take_tab(&control, home, cx))
            {
                modal::leave_for_private_step(window, agent, cx);
                shell.update(cx, |s, cx| s.show_private_tab(held, cx));
                return false;
            }
        }
        return false;
    }
    for (tab, step) in moved {
        match step {
            Move::StepIn => step_in(window, tab, cx),
            Move::HandBack => handed_back(window, tab, cx),
            Move::Stop => {}
        }
    }
    true
}

pub(crate) fn open_thread(window: bc_safe::Id, agent: &str, cx: &mut App) -> bool {
    if let Some((shell, ..)) = live(window)
        && let Some(a) = agents::global(cx)
        && a.read(cx).explicit_return(agent)
        && !a.read(cx).task_in_profile(agent, shell.read(cx).space())
    {
        return false;
    }
    show_task(agent, cx);
    if let Some((shell, ..)) = live(window)
        && shell.update(cx, |shell, cx| shell.resume_thread(agent, cx))
    {
        return true;
    }
    task_activity(window, agent, cx)
}

pub(crate) fn task_activity(window: bc_safe::Id, agent: &str, cx: &mut App) -> bool {
    modal::thread(window, agent, cx)
}

fn thread_closed(window: bc_safe::Id, cx: &mut App) {
    if let Some(woven) = woven_of(window) {
        woven.update(cx, |woven, cx| woven.close_workspace(cx));
    }
}

pub(crate) fn show_task(agent: &str, cx: &mut App) {
    with_agents(cx, |agents, cx| {
        agents.task_shown(agent, cx);
        cx.notify();
    });
}

const LOG_LINES: usize = 12;

fn log_of(agents: &Agents, agent: &str) -> Vec<LogLine> {
    (agents.activity(agent).take(LOG_LINES))
        .map(|entry| LogLine {
            action: entry.action.as_ref().into(),
            site: entry.site.as_ref().into(),
            refused: entry.refused.as_ref().into(),
            ..Default::default()
        })
        .collect()
}

fn handover_line(step: Step) -> &'static str {
    match step {
        Step::SignIn => "Sign in, then hand the tab back.",
        Step::Files { .. } => "Choose the files, then hand the tab back.",
        Step::Back => "It asks for its tab back.",
        Step::HandOff => "Finish this step, then hand the tab back.",
    }
}

fn card_agent(card: &Card, agents: &Agents) -> Agent {
    let question = card.question.as_ref();
    let state = match (card.dot, card.wait) {
        (Dot::Done | Dot::Ended, _) => AgentState::Idle,
        (Dot::Working, _) => AgentState::Working,
        (Dot::Waiting, Wait::Step(_) | Wait::Paused(_)) if question.is_some() => {
            AgentState::Handoff
        }
        (Dot::Waiting, _) => AgentState::Waiting,
    };
    let ask = match card.wait {
        Wait::Refused(why, Some(lift)) if state == AgentState::Waiting => Some(Ask {
            line: agents::tier::why_line(why, card.tier, "").into(),
            lift,
        }),
        _ => None,
    };
    let handover = question
        .filter(|_| state == AgentState::Handoff)
        .map(|question| Handover {
            tab: question.tab,
            line: match question.why.is_empty() {
                true => handover_line(question.step).into(),
                false => question.why.as_ref().into(),
            },
        });
    let running = (agents.task(&card.agent))
        .filter(|_| state != AgentState::Idle)
        .and_then(|task| {
            std::time::SystemTime::now()
                .duration_since(task.started)
                .ok()
        })
        .map(|since| since.as_secs());
    let task = agents.task(&card.agent);
    Agent {
        id: card.agent.as_ref().into(),
        created: task.map(|t| t.started),
        updated: task.map(|t| t.ended.unwrap_or(t.started)),
        origin: task
            .and_then(|t| t.session.as_ref())
            .map_or_else(Default::default, |s| s.agent.as_str().into()),
        pinned: task.is_some_and(|t| t.labels.pinned),
        editable: task.is_some_and(|t| t.session.is_none() && !t.private()),
        unread: task.is_some_and(|t| t.labels.unread),
        name: card.name.as_ref().into(),
        title: card.title.as_ref().into(),
        running,
        state,
        doing: (card.line.as_ref()).unwrap_or(&card.status).as_ref().into(),
        tab: card.last_tab,
        awaiting_reply: matches!(card.wait, Wait::Asked),
        ask,
        handover,
        log: log_of(agents, logged_as(agents, &card.agent)),
        ..Default::default()
    }
}

fn logged_as<'a>(agents: &'a Agents, key: &'a str) -> &'a str {
    (agents.task(key))
        .and_then(|task| task.session.as_ref())
        .map_or(key, |session| session.agent.as_str())
}

fn live_agents(space: u64, cx: &App) -> Vec<Agent> {
    let Some(agents) = agents::global(cx) else {
        return Vec::new();
    };
    let agents = agents.read(cx);
    let cards: Vec<_> = agents
        .tasks()
        .rev()
        .filter(|t| !t.dismissed && !t.deleted && agents.task_in_profile(&t.agent, space))
        .map(|t| (agents.card(t, cx), t.temporary_session()))
        .collect();
    let mut live: Vec<Agent> = cards
        .iter()
        .filter(|(card, temporary)| !temporary || card.dot == Dot::Waiting)
        .map(|(card, _)| card_agent(card, agents))
        .collect();
    let outside = (agents.status().into_iter())
        .filter(|status| {
            agents
                .library_profile(status.space)
                .is_ok_and(|folder| agents.library_profile(space).as_ref() == Ok(&folder))
                && !cards.iter().any(|(card, _)| card.space == status.space)
        })
        .map(|status| {
            let held = status.held.first();
            Agent {
                id: status.agent.as_ref().into(),
                origin: status.name.as_ref().into(),
                name: status.name.as_ref().into(),
                state: match held {
                    Some(_) => AgentState::Handoff,
                    None => AgentState::Working,
                },
                doing: status.doing.as_ref().into(),
                tab: held.map(|(tab, _)| *tab),
                ask: None,
                handover: held.map(|(tab, why)| Handover {
                    tab: *tab,
                    line: why.as_ref().into(),
                }),
                log: log_of(agents, &status.agent),
                ..Default::default()
            }
        });
    live.extend(outside);
    live
}

fn controls_shown(wanted: bool, hidden: bool, linux: bool) -> bool {
    wanted && !(hidden && linux)
}

fn snapshot(shell: &Entity<Shell>, engine: &Engine, cx: &App) -> Snapshot {
    let prefs = cx.try_global::<Ui2Prefs>();
    let agents = if shell.read(cx).private() {
        Vec::new()
    } else {
        live_agents(shell.read(cx).space(), cx)
    };
    with_layout(live::snapshot(shell, engine, agents, cx), prefs)
}

fn with_layout(snapshot: Snapshot, prefs: Option<&Ui2Prefs>) -> Snapshot {
    match prefs {
        Some(prefs) => Snapshot {
            surface: prefs.surface,
            slimming: prefs.sidebar.slimming(),
            horizontal: prefs.tab_layout == TabLayout::Horizontal,
            sections: prefs.sections,
            hide_favorites: !prefs.show_favorites,
            hide_pins: !prefs.show_pins,
            new_tab_last: prefs.tab_edge == woven_ui::settings::TabEdge::Last,
            hide_tasks: !prefs.show_tasks,
            task_order: prefs.task_order,
            task_density: prefs.task_density,
            window_buttons: controls_shown(
                snapshot.window_buttons,
                prefs.hide_window_buttons,
                cfg!(target_os = "linux"),
            ),
            ..snapshot
        },
        None => snapshot,
    }
}

fn changed_pill(before: &Snapshot, next: &Snapshot) -> Option<pill::Fed> {
    Some(pill::Fed::of(next)).filter(|fed| *fed != pill::Fed::of(before))
}

fn place_rail(ui_view: *mut c_void, shell: &Entity<Shell>, frame: RailFrame, cx: &mut App) {
    if shell.read(cx).page_fullscreen() {
        unsafe { platform::host_hide_reveal(ui_view) };
    } else {
        unsafe { platform::host_show_reveal(ui_view, frame.window_width().into()) };
    }
    shell.update(cx, |shell, cx| {
        shell.set_rail_width(frame.width, frame.animation_width.is_some(), cx)
    });
}

fn follow_fullscreen(window: bc_safe::Id, shell: &Entity<Shell>, width: f32, cx: &mut App) {
    let now = shell.read(cx).page_fullscreen();
    let ui_view = LIVE.with_borrow_mut(|all| {
        let live = all.iter_mut().find(|live| live.window == window)?;
        (std::mem::replace(&mut live.page_fullscreen, now) != now).then_some(live.ui_view)
    });
    if let Some(ui_view) = ui_view {
        place_rail(ui_view, shell, RailFrame::at_rest(width), cx);
    }
}

fn refresh(window: bc_safe::Id, woven: &mut WovenShell, cx: &mut gpui::Context<WovenShell>) {
    let Some((shell, engine, _)) = live(window) else {
        return;
    };
    if !shell.read(cx).script_sidebar_hidden() {
        shell.update(cx, |shell, cx| shell.hide_sidebar_now(cx));
        woven.toggle_rail(cx);
    }
    follow_fullscreen(window, &shell, woven.panel_width(), cx);
    modal::reflow(window, cx);
    match shell.update(cx, |shell, cx| shell.take_library_section(cx)) {
        Some("downloads") => {
            let shell_for = shell.clone();
            cx.defer(move |cx| live::open_downloads_folder(&shell_for, cx));
        }
        Some("agents") => cx.defer(|cx| {
            crate::settings::woven2::open(Some(woven_ui::settings::SettingsRoom::Providers), cx)
        }),
        Some("archive") => cx.defer(move |cx| open_history(window, true, cx)),
        Some(_) => woven.find_space(cx),
        None => {}
    }
    let next = snapshot(&shell, engine.as_ref(), cx);
    if *woven.snapshot() == next {
        return;
    }
    let pill = changed_pill(woven.snapshot(), &next);
    woven.set_snapshot(next, cx);
    if let Some(pill) = pill {
        cx.defer(move |cx| pill::feed(window, &pill, cx));
    }
}

#[cfg(target_os = "macos")]
fn tell_glass(window: &gpui::Window, plate: woven_ui::glass::Plate) -> bool {
    let (at, size) = (plate.bounds.origin, plate.bounds.size);
    unsafe {
        platform::host_set_glass(
            ns_view(window),
            f64::from(at.x),
            f64::from(at.y),
            f64::from(size.width),
            f64::from(size.height),
            f64::from(plate.radius),
            1.,
            !plate.dark,
        )
    }
}

pub fn open(
    window: bc_safe::Id,
    shell: Entity<Shell>,
    engine: Rc<Engine>,
    ui_view: *mut c_void,
    cx: &mut App,
) -> Vec<AnyWindowHandle> {
    #[cfg(target_os = "macos")]
    woven_ui::glass::set_host(tell_glass);
    if !shell.read(cx).script_sidebar_hidden() {
        shell.update(cx, |shell, cx| shell.hide_sidebar_now(cx));
    }
    prefs(cx);
    woven2_settings::after_close(front_window_key);
    let glue: Rc<dyn woven_ui::Host> = Rc::new(Glue {
        window,
        shell: shell.downgrade(),
        engine: engine.clone(),
        ui_view,
    });
    let first = snapshot(&shell, engine.as_ref(), cx);
    let width = woven_ui::chrome::EXPANDED;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width), px(width)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::PopUp,
        inactive_frame_interval: None,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let by_hand = Rc::new(std::cell::Cell::new(false));
    let sheet = cx.open_window(options, |opened, cx| {
        woven_ui::probe::register(opened, "rail", cx);
        browser::over_host::install(opened, ns_view(opened), cx);
        cx.new(|cx| {
            cx.subscribe(
                &shell,
                move |_: &mut WovenShell, _, _: &browser::shell::ViewportChanged, cx| {
                    modal::reflow(window, cx);
                },
            )
            .detach();
            cx.observe(&shell, move |woven: &mut WovenShell, _, cx| {
                refresh(window, woven, cx)
            })
            .detach();
            let watch = move |cx: &mut gpui::Context<WovenShell>| {
                if let Some(agents) = agents::global(cx) {
                    cx.observe(&agents, move |woven: &mut WovenShell, _, cx| {
                        refresh(window, woven, cx)
                    })
                    .detach();
                }
            };
            if agents::global(cx).is_some() {
                watch(cx);
            } else {
                cx.observe_global::<agents::GlobalAgents>(move |woven: &mut WovenShell, cx| {
                    watch(cx);
                    refresh(window, woven, cx);
                })
                .detach();
            }
            cx.observe_global::<Ui2Prefs>(move |woven: &mut WovenShell, cx| {
                follow_prefs(window, woven, cx)
            })
            .detach();
            cx.observe_window_appearance(opened, move |woven: &mut WovenShell, _, cx| {
                refresh(window, woven, cx);
                cx.notify();
            })
            .detach();
            let rail = opened.window_handle();
            let mut was = false;
            let by_hand = by_hand.clone();
            let kept_shell = shell.clone();
            cx.observe(&cx.entity(), move |woven: &mut WovenShell, _, cx| {
                let now = woven.expanded();
                if by_hand.replace(now) != now {
                    kept_shell.update(cx, |shell, cx| shell.rail_changed(now, cx));
                }
                let left = was && !now;
                was = now;
                if left && cx.active_window() == Some(rail) {
                    cx.defer(|_| front_window_key());
                }
            })
            .detach();
            WovenShell::new(glue, first.clone())
        })
    });
    let sheet = match sheet {
        Ok(sheet) => sheet,
        Err(error) => {
            log!("browser: ui2 shell couldn't open: {error}");
            return Vec::new();
        }
    };
    let (Ok(view), Ok(woven)) = (
        sheet.update(cx, |_, window, _| ns_view(window)),
        sheet.entity(cx),
    ) else {
        return Vec::new();
    };
    let saved = shell.read(cx).saved_rail_width();
    let page_fullscreen = shell.read(cx).page_fullscreen();
    shell.update(cx, |shell, cx| shell.mark_quiet_at_address(cx));
    LIVE.with_borrow_mut(|all| {
        all.retain(|live| live.window != window && live.woven.upgrade().is_some());
        all.push(Live {
            window,
            ui_view,
            shell: shell.downgrade(),
            engine: engine.clone(),
            woven: woven.downgrade(),
            sidebar: None,
            drafts: Default::default(),
            page_fullscreen,
        });
    });
    woven.update(cx, |woven, cx| {
        if let Some(saved) = saved {
            woven.set_saved_width(saved, cx);
        }
        follow_prefs(window, woven, cx);
        if let Some(expanded) = shell.read(cx).kept_rail() {
            woven.set_expanded(expanded, cx);
        }
        by_hand.set(woven.expanded());
    });
    let expanded = woven.read(cx).expanded();
    shell.update(cx, |shell, cx| shell.rail_ready(expanded, cx));
    let width = woven.read(cx).target_width();
    unsafe { platform::host_add_reveal(ui_view, view, pointer_moved) };
    place_rail(ui_view, &shell, RailFrame::at_rest(width), cx);
    let pill = pill::open_pill(window, ui_view, shell.clone(), engine, cx);
    pill::feed(window, &pill::Fed::of(&first), cx);
    if let Some(title) = shell.read(cx).sign_in_title() {
        peek::oauth(window, &first.page.host, title, cx);
    }
    log!("browser: ui2 shell opened");
    [Some(sheet.into()), pill].into_iter().flatten().collect()
}

extern "C" fn pointer_moved(_: *mut c_void, _: f64) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_window_buttons_empties_the_corner_on_linux_only() {
        assert!(controls_shown(true, false, true));
        assert!(!controls_shown(true, true, true));
        assert!(controls_shown(true, true, false));
        assert!(!controls_shown(false, false, true));
    }

    #[test]
    fn the_sidebar_setting_pins_once_and_leaves_later_toggles_alone() {
        assert!(pin_to(Sidebar::Pinned, None, false));
        assert!(!pin_to(Sidebar::Pinned, None, true));
        assert!(pin_to(Sidebar::AutoHide, Some(Sidebar::Pinned), true));
        assert!(!pin_to(Sidebar::Pinned, Some(Sidebar::Pinned), false));
        assert!(!pin_to(Sidebar::AutoHide, None, false));
    }

    #[test]
    fn the_pill_only_updates_when_its_contents_change() {
        let before = Snapshot {
            selected: 1,
            tabs: vec![woven_ui::TabInfo {
                id: 1,
                title: "Docs".into(),
                url: "https://docs.example".into(),
                pinned: false,
            }],
            ..Snapshot::default()
        };
        let folded = Snapshot {
            folders: vec![woven_ui::model::Folder {
                id: 9,
                name: "Later".into(),
                tabs: Vec::new(),
                open: false,
            }],
            ..before.clone()
        };
        assert!(changed_pill(&before, &folded).is_none());
        let mut renamed = before.clone();
        renamed.tabs[0].title = "Spec".into();
        assert!(changed_pill(&before, &renamed).is_some(), "the title moved");
        let spaced = Snapshot {
            spaces: vec![woven_ui::SpaceSummary::named(1, "Home")],
            ..before.clone()
        };
        assert!(changed_pill(&before, &spaced).is_none());
    }
}
