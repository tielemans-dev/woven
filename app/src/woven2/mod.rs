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
use browser::shell::{Command, Shell};
use browser::woven2_settings::{self, Ui2Prefs};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, TitlebarOptions, WeakEntity, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, prelude::*, px, size,
};
use woven_ui::settings::Sidebar;

use step::{Front, Steps};
use woven_ui::{
    ActivityEntry as LogLine, AgentState, AgentSummary as Agent, Answer, Ask, Handover, Move,
    SheetAction, Snapshot, WovenShell,
};

use crate::engine::Engine;
use crate::{ns_view, platform};
use browser::bc_safe;

pub(crate) use modal::{open_modal, split_field, suggested};
pub(crate) use peek::peeked_later;

pub(crate) fn peek_note(window: bc_safe::Id, note: Option<gpui::SharedString>, cx: &mut App) {
    if active(window) {
        pill::peek_note(window, note, cx);
    }
}
pub(crate) use pill::{find, find_next, found, open_site_controls};

struct Live {
    window: bc_safe::Id,
    ui_view: *mut c_void,
    shell: WeakEntity<Shell>,
    engine: Rc<Engine>,
    woven: WeakEntity<WovenShell>,
    sidebar: Option<Sidebar>,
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
    field_in(window, editing, woven_ui::field::FieldMode::Search, cx)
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

pub(crate) fn site_read(tab: u64, permissions: &[crate::site_controls::Permission], cx: &mut App) {
    pill::site_read(tab, pill::SiteRead::of(tab, permissions), cx);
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
    let sidebar = prefs(cx).sidebar;
    let kept = LIVE.with_borrow_mut(|all| {
        let live = all.iter_mut().find(|live| live.window == window)?;
        live.sidebar.replace(sidebar)
    });
    if pin_to(sidebar, kept, woven.expanded()) {
        woven.set_expanded(sidebar == Sidebar::Pinned, cx);
    }
    refresh(window, woven, cx);
}

pub(crate) fn stage(window: bc_safe::Id, cx: &mut App) {
    modal::stage(window, cx);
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
    fn select(&self, tab: u64, cx: &mut App) {
        browser::navigator::Navigator::select_tab(self.engine.as_ref(), tab, cx);
    }

    fn place(&self, panel_width: f32, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            place_rail(self.ui_view, &shell, panel_width, cx);
        }
    }

    fn focus_agent(&self, agent: &str, tab: Option<u64>, cx: &mut App) {
        let window = self.window;
        let agent = agent.to_string();
        let engine = self.engine.clone();
        cx.defer(move |cx| {
            if !open_thread(window, &agent, cx)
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
        live(self.0).map_or(0, |(shell, _, _)| shell.read(cx).selected())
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

fn thread_moved(window: bc_safe::Id, moved: Vec<(u64, Move)>, cx: &mut App) {
    for (tab, step) in moved {
        match step {
            Move::StepIn => step_in(window, tab, cx),
            Move::HandBack => handed_back(window, tab, cx),
            Move::Stop => {}
        }
    }
}

pub(crate) fn open_thread(window: bc_safe::Id, agent: &str, cx: &mut App) -> bool {
    show_task(agent, cx);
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
    Agent {
        id: card.agent.as_ref().into(),
        name: card.name.as_ref().into(),
        title: card.title.as_ref().into(),
        running,
        state,
        doing: (card.line.as_ref()).unwrap_or(&card.status).as_ref().into(),
        tab: card.last_tab,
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

fn live_agents(cx: &App) -> Vec<Agent> {
    let Some(agents) = agents::global(cx) else {
        return Vec::new();
    };
    let agents = agents.read(cx);
    let cards = agents.shown_cards(cx);
    let mut live: Vec<Agent> = cards.iter().map(|card| card_agent(card, agents)).collect();
    let outside = (agents.status().into_iter())
        .filter(|status| !cards.iter().any(|card| card.space == status.space))
        .map(|status| {
            let held = status.held.first();
            Agent {
                id: status.agent.as_ref().into(),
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
    let snapshot = live::snapshot(shell, engine, live_agents(cx), cx);
    match prefs {
        Some(prefs) => Snapshot {
            surface: prefs.surface,
            slimming: prefs.sidebar.slimming(),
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

struct Fed {
    pill: Option<pill::Fed>,
    stage: Option<(Vec<woven_ui::SpaceSummary>, Vec<Agent>)>,
}

fn fed(before: &Snapshot, next: &Snapshot) -> Fed {
    let pill = Some(pill::Fed::of(next)).filter(|fed| *fed != pill::Fed::of(before));
    let stage = (before.spaces != next.spaces || before.agents != next.agents)
        .then(|| (next.spaces.clone(), next.agents.clone()));
    Fed { pill, stage }
}

fn place_rail(ui_view: *mut c_void, shell: &Entity<Shell>, width: f32, cx: &mut App) {
    let shown = match shell.read(cx).page_fullscreen() {
        true => 0.,
        false => width,
    };
    unsafe { platform::host_show_reveal(ui_view, shown.into()) };
    shell.update(cx, |shell, cx| shell.set_rail_width(width, cx));
}

fn follow_fullscreen(window: bc_safe::Id, shell: &Entity<Shell>, width: f32, cx: &mut App) {
    let now = shell.read(cx).page_fullscreen();
    let ui_view = LIVE.with_borrow_mut(|all| {
        let live = all.iter_mut().find(|live| live.window == window)?;
        (std::mem::replace(&mut live.page_fullscreen, now) != now).then_some(live.ui_view)
    });
    if let Some(ui_view) = ui_view {
        place_rail(ui_view, shell, width, cx);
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
    match shell.update(cx, |shell, cx| shell.take_library_section(cx)) {
        Some("downloads") => {
            let shell_for = shell.clone();
            cx.defer(move |cx| live::open_downloads_folder(&shell_for, cx));
        }
        Some("agents") => cx.defer(|cx| {
            crate::settings::woven2::open(Some(woven_ui::settings::SettingsRoom::Providers), cx)
        }),
        Some("archive") => {
            let shell_for = shell.clone();
            cx.defer(move |cx| {
                shell_for.update(cx, |shell, cx| shell.run(Command::ViewHistory, "ui2", cx))
            });
        }
        Some(_) => woven.find_space(cx),
        None => {}
    }
    let next = snapshot(&shell, engine.as_ref(), cx);
    if *woven.snapshot() == next {
        return;
    }
    let Fed { pill, stage } = fed(woven.snapshot(), &next);
    woven.set_snapshot(next, cx);
    if pill.is_none() && stage.is_none() {
        return;
    }
    cx.defer(move |cx| {
        if let Some(pill) = pill {
            pill::feed(window, &pill, cx);
        }
        if let Some((spaces, agents)) = stage {
            modal::feed(window, spaces, agents, cx);
        }
    });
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
            cx.observe(&shell, move |woven: &mut WovenShell, _, cx| {
                refresh(window, woven, cx)
            })
            .detach();
            if let Some(agents) = agents::global(cx) {
                cx.observe(&agents, move |woven: &mut WovenShell, _, cx| {
                    refresh(window, woven, cx)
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
                    kept_shell.update(cx, |shell, _| shell.rail_changed(now));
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
    let width = woven.read(cx).target_width();
    unsafe { platform::host_add_reveal(ui_view, view, pointer_moved) };
    place_rail(ui_view, &shell, width, cx);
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
    fn only_what_changed_is_fed_to_the_pill_and_the_stage() {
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
        let quiet = fed(&before, &folded);
        assert!(quiet.pill.is_none() && quiet.stage.is_none());
        let mut renamed = before.clone();
        renamed.tabs[0].title = "Spec".into();
        assert!(fed(&before, &renamed).pill.is_some(), "the title moved");
        let spaced = Snapshot {
            spaces: vec![woven_ui::SpaceSummary::named(1, "Home")],
            ..before.clone()
        };
        let stage = fed(&before, &spaced);
        assert!(stage.pill.is_none() && stage.stage.is_some());
    }
}
