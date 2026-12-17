pub(crate) mod history;
mod home;
pub(crate) mod reader;
pub(super) use home::Drafts;
pub(crate) mod search;
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::time::Instant;

use browser::log;
use browser::navigator::Navigator;
use browser::suggestions::Suggestion as Row;
use browser::woven2_thread::WovenThreadHost;
use gpui::{
    App, Bounds, Context, Entity, Focusable, IntoElement, MouseButton, Render, SharedString,
    Subscription, TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px, rgba, size,
};
use woven_ui::field::{
    self, ADDRESS_TOP, CHIP, CHIP_GAP, CHIPS_GAP, COMPOSER_DOCK, Composer, ComposerState, Effort,
    FieldAction, FieldAnchor, FieldCommand, FieldHost, FieldMode, ModelChoice, OneField, PANEL_GAP,
    Placement, SUGGESTION_PAD, SUGGESTION_ROW, SUGGESTIONS, Submit, Suggestion, TREFOIL,
    TREFOIL_GAP,
};
use woven_ui::handoff::Move;
use woven_ui::layout::Rect;
use woven_ui::thread::{TileFocusState, docked_width};
use woven_ui::tokens::Theme;
use woven_ui::tokens::{size as sizes, space};
use woven_ui::{AgentState, AgentSummary, Snapshot};

use crate::{Bar, COMMAND_BAR, ns_view, platform, update_app};
use browser::bc_safe;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shown {
    Field {
        window: bc_safe::Id,
        placement: Placement,
        tab: u64,
        split_with: Option<u64>,
    },
    Thread {
        window: bc_safe::Id,
    },
    Compose {
        window: bc_safe::Id,
    },
    History {
        window: bc_safe::Id,
    },
    Reader {
        window: bc_safe::Id,
    },
}

const BAR_OVERLAY: &str = "command-bar";

impl Shown {
    fn is_home(self) -> bool {
        matches!(
            self,
            Self::Field {
                placement: Placement::NewTab | Placement::EmptySpace,
                split_with: None,
                ..
            }
        )
    }

    fn waiting_for_space(self, space: u64, profile: Option<u64>, private: bool) -> bool {
        space == 0
            && profile.is_none()
            && !private
            && matches!(
                self,
                Self::Field {
                    placement: Placement::EmptySpace,
                    tab: 0,
                    split_with: None,
                    ..
                }
            )
    }

    fn window(self) -> bc_safe::Id {
        match self {
            Shown::Field { window, .. }
            | Shown::Thread { window }
            | Shown::Compose { window }
            | Shown::History { window }
            | Shown::Reader { window } => window,
        }
    }
}

pub(super) fn knot_room(placement: Placement) -> f32 {
    match placement {
        Placement::EmptySpace => TREFOIL + TREFOIL_GAP,
        Placement::NewTab | Placement::Address | Placement::Tabs => 0.,
    }
}

pub(super) fn field_height(
    placement: Placement,
    mode: FieldMode,
    suggestions: usize,
    menu: Option<usize>,
    chips: usize,
) -> f32 {
    let list = |rows: usize, row: f32, pad: f32, gap: f32| {
        let rows = rows as f32;
        gap + 2. * pad + rows * row + (rows - 1.).max(0.) * space::LIST_GAP
    };
    let mut height = sizes::FIELD;
    if mode == FieldMode::Search && suggestions > 0 {
        let rows = suggestions.min(SUGGESTIONS);
        height += list(rows, SUGGESTION_ROW, SUGGESTION_PAD, PANEL_GAP);
    }
    if mode == FieldMode::Ask {
        height += PANEL_GAP + COMPOSER_DOCK;
        if let Some(rows) = menu {
            height += list(rows, sizes::CELL - 4., space::PILL_PAD, space::DETACHED);
        }
    }
    if placement == Placement::EmptySpace
        && mode == FieldMode::Search
        && suggestions == 0
        && chips > 0
    {
        let rows = chips.min(field::CHIPS).div_ceil(4) as f32;
        height += CHIPS_GAP + rows * CHIP + (rows - 1.) * CHIP_GAP;
    }
    height + knot_room(placement)
}

pub(super) fn field_rect(
    placement: Placement,
    viewport_width: f32,
    viewport_height: f32,
    height: f32,
) -> Rect {
    let bar = field::frame(
        placement.anchor(),
        viewport_width,
        viewport_height,
        0.,
        ADDRESS_TOP,
    );
    Rect {
        x: bar.x,
        y: bar.y - knot_room(placement),
        width: bar.width,
        height,
    }
}

pub(super) fn placement_of(editing: bool, empty: bool, private: bool) -> Placement {
    match (editing, empty, private) {
        (true, ..) => Placement::Address,
        (false, true, false) => Placement::EmptySpace,
        (false, true, true) | (false, false, _) => Placement::NewTab,
    }
}

pub(super) fn suggestions(rows: &[Row]) -> Vec<Suggestion> {
    (rows.iter())
        .filter(|row| !row.url.is_empty())
        .take(SUGGESTIONS)
        .map(|row| Suggestion {
            title: match row.text.is_empty() {
                true => row.url.as_str().into(),
                false => row.text.as_ref().into(),
            },
            url: row.url.as_str().into(),
            command: None,
        })
        .collect()
}

fn t3_gate(private: bool) -> browser::t3_code_handoff::Gate {
    browser::t3_code_handoff::Gate {
        t3_code_on: false,
        command_on: false,
        private,
        installed: false,
    }
}

pub(super) fn with_commands(
    mut rows: Vec<Suggestion>,
    typed: &str,
    gate: browser::t3_code_handoff::Gate,
) -> Vec<Suggestion> {
    use browser::t3_code_handoff::{COMMAND_DETAIL, COMMAND_TITLE, matches};
    if gate.shown() && matches(typed) {
        rows.insert(
            0,
            Suggestion {
                title: COMMAND_TITLE.into(),
                url: COMMAND_DETAIL.into(),
                command: Some(FieldCommand::SendToT3Code),
            },
        );
        rows.truncate(SUGGESTIONS);
    }
    rows
}

fn send_to_t3_code(window: bc_safe::Id, tab: u64, cx: &mut App) {
    use browser::t3_code_handoff::{CUT_NOTE, link};
    let private = super::live(window).is_some_and(|(shell, ..)| shell.read(cx).private());
    if !t3_gate(private).shown() {
        return;
    }
    let Some(snapshot) = super::snapshot_of(window, cx) else {
        return;
    };
    let Some(page) = snapshot.tabs.iter().find(|page| page.id == tab) else {
        return;
    };
    let Some(made) = link(&page.url, &page.title, None) else {
        return;
    };
    log!(
        "browser: ui2 sends a page to T3 Code{}",
        if made.cut {
            format!(" ({CUT_NOTE})")
        } else {
            String::new()
        }
    );
    cx.open_url(&made.href);
}

fn models(cx: &App) -> Vec<ModelChoice> {
    let Some(agents) = browser::agents::global(cx) else {
        return Vec::new();
    };
    let offered = browser::model_menu::offered(agents.read(cx));
    let preferred = agents.read(cx).preferred_chat_model();
    let mut list: Vec<ModelChoice> = (offered.agents.into_iter())
        .flat_map(|agent| {
            let listed = agent.choices();
            (listed.into_iter()).map(move |(id, label)| ModelChoice {
                efforts: Effort::supported(agent.efforts(&id).iter().copied()),
                provider: agent.id.as_ref().into(),
                id: id.into(),
                label: format!("{} · {label}", agent.name).into(),
            })
        })
        .collect();
    if let Some((on, model)) = preferred {
        list.sort_by_key(|m| m.provider.as_ref() != on || m.id.as_ref() != model);
    }
    list
}

pub(crate) struct Modal {
    field: Entity<OneField>,
    composer: Option<Entity<browser::shell::ask::Composer>>,
    thread: Option<(Entity<WovenThreadHost>, Subscription)>,
    reader: Option<(Entity<reader::Reader>, Subscription)>,
    journal: Option<(Entity<browser::shell::journal::Journal>, Subscription)>,
    shown: Option<Shown>,
    typed: String,
    suggested: usize,
    search: search::Index,
    work: home::Home,
    space: u64,
    profile: Option<u64>,
    private: bool,
    chips: usize,
    viewport: (f32, f32),
    ui_view: *mut c_void,
    placed: Option<Rect>,
    opened_at: Option<Instant>,
    opened_drew: bool,
    drawn_hidden: bool,
}

impl Modal {
    fn log_drawn(&mut self) {
        if let Some(opened) = self.opened_at.filter(|_| !self.opened_drew) {
            self.opened_drew = true;
            let ms = opened.elapsed().as_secs_f64() * 1000.;
            log!("browser: command bar frame drawn in {ms:.1} ms");
        }
    }

    fn log_first_frame(&mut self) {
        if let Some(opened) = self.opened_at.take() {
            let ms = opened.elapsed().as_secs_f64() * 1000.;
            log!("browser: command bar first frame in {ms:.1} ms");
        }
    }
}

pub(super) fn thread_rect(viewport: (f32, f32), sidebar: f32, folded: bool, docked: bool) -> Rect {
    let (width, height) = viewport;
    match (docked, folded) {
        (true, _) => Rect {
            x: 0.,
            y: 0.,
            width: docked_width().min(width),
            height,
        },
        (false, true) => full(viewport),
        (false, false) => {
            let x = sidebar.clamp(0., width);
            Rect {
                x,
                y: 0.,
                width: width - x,
                height,
            }
        }
    }
}

fn sidebar_edge(window: bc_safe::Id, cx: &App) -> f32 {
    super::woven_of(window).map_or(0., |woven| woven.read(cx).panel_width())
}

impl Modal {
    fn place_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shown::Thread { window: browser }) = self.shown else {
            return;
        };
        let Some((thread, _)) = &self.thread else {
            return;
        };
        let thread = thread.clone();
        let host = thread.read(cx);
        let workspace = host.workspace().clone();
        let paused = matches!(
            host.focus_state(cx),
            TileFocusState::InteractingPaused { .. }
        );
        let folded = host.folded();
        let docked = workspace.read(cx).docked();
        if docked && !paused {
            workspace.update(cx, |workspace, cx| workspace.set_docked(false, cx));
            window.focus(&thread.focus_handle(cx), cx);
        }
        let docked = docked && paused;
        let sidebar = sidebar_edge(browser, cx);
        let rect = thread_rect(self.viewport, sidebar, folded, docked);
        if self.placed == Some(rect) {
            return;
        }
        log!("browser: ui2 thread placed docked {docked} folded {folded}");
        self.placed = Some(rect);
        window.resize(size(px(rect.width), px(rect.height)));
        place(self.ui_view, rect, !docked, false);
    }

    fn dock_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((thread, _)) = &self.thread else {
            return false;
        };
        let host = thread.read(cx);
        let paused = matches!(
            host.focus_state(cx),
            TileFocusState::InteractingPaused { .. }
        );
        if !paused {
            return false;
        }
        let workspace = host.workspace().clone();
        workspace.update(cx, |workspace, cx| workspace.set_docked(true, cx));
        let ui_view = self.ui_view;
        let rect = thread_rect(self.viewport, 0., true, true);
        self.placed = Some(rect);
        log!("browser: ui2 thread docked beside the page");
        window.resize(size(px(rect.width), px(rect.height)));
        place(ui_view, rect, false, false);
        cx.notify();
        true
    }

    fn fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work.has_draft()
            && self.field.read(cx).mode() == FieldMode::Ask
            && self.field.read(cx).input().read(cx).text().is_empty()
        {
            self.resume_draft(window, cx);
        }
        if matches!(self.shown, Some(Shown::Field { .. })) {
            self.update_suggestions(cx);
            cx.notify();
        }
    }

    fn field_rect(&self, placement: Placement, cx: &App) -> Rect {
        let field = self.field.read(cx);
        let menu = (field.composer().menu)
            .map(|pill| field.composer().options(pill).len())
            .filter(|rows| *rows > 0);
        let height = field_height(placement, field.mode(), self.suggested, menu, self.chips);
        let (width, viewport_height) = self.viewport;
        let mut rect = field_rect(placement, width, viewport_height, height);
        if placement.anchor() == FieldAnchor::Center {
            let percent = if self.work.empty() || self.private {
                0.45
            } else {
                0.31
            };
            let top = (viewport_height * percent - sizes::FIELD / 2.).max(82.);
            rect.y = top.min((viewport_height - height + knot_room(placement) - 12.).max(12.))
                - knot_room(placement);
            rect.width = (width - 72.).clamp(0., 720.);
            rect.x = (width - rect.width) / 2.;
        } else if placement == Placement::Address {
            rect.y = 2.;
            rect.x = if width > 620. { 96. } else { 8. };
            rect.width = (width - rect.x - 12.).max(0.);
        } else {
            rect.y = ((viewport_height - height) * 0.21).clamp(12., 148.);
        }
        rect
    }

    fn update_suggestions(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.shown, Some(Shown::Field { .. })) {
            return;
        }
        self.track_prompt(cx);
        let field = self.field.read(cx);
        let query = if field.mode() == FieldMode::Search && self.space != 0 {
            field.input().read(cx).text()
        } else {
            ""
        };
        if query == self.typed {
            return;
        }
        query.clone_into(&mut self.typed);
        if field.placement() == Placement::Tabs {
            let rows = self.search.find(&self.typed, cx);
            self.suggested = rows.len().max(1);
            self.field
                .update(cx, |field, cx| field.set_suggestions(rows, cx));
        } else if !self.typed.trim().is_empty() {
            Bar.suggest(None, &self.typed, false);
        } else {
            self.suggested = 0;
            self.field
                .update(cx, |field, cx| field.set_suggestions(Vec::new(), cx));
        }
    }

    fn leave_surface(&mut self, cx: &mut Context<Self>) {
        self.reader = None;
        self.journal = None;
        self.stash_draft(cx);
        if let Some(editor) = self.composer.take() {
            self.finish_submission(editor.read(cx), cx);
            editor.update(cx, |editor, cx| editor.deactivate(cx));
        }
        self.work = home::Home::default();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.hide_with(true, cx);
    }

    fn hide_with(&mut self, focus_page: bool, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        log!("browser: ui2 modal hidden");
        if let Shown::Field { .. } = shown {
            browser::drive_events::overlay_hidden(BAR_OVERLAY);
        }
        if let Shown::Compose { window } = shown {
            cx.defer(move |cx| super::thread_closed(window, cx));
        }
        self.leave_surface(cx);
        self.thread = None;
        self.search = Default::default();
        self.placed = None;
        self.suggested = 0;
        self.typed.clear();
        self.field
            .update(cx, |field, cx| field.set_suggestions(Vec::new(), cx));
        let window = shown.window();
        if let Shown::Field {
            split_with: Some(_),
            ..
        } = shown
            && let Some((shell, ..)) = super::live(window)
        {
            shell.update(cx, |shell, cx| shell.cancel_add_pane(cx));
        }
        let page = focus_page
            && !matches!(
                shown,
                Shown::Field {
                    placement: Placement::EmptySpace,
                    ..
                }
            );
        #[cfg(target_os = "macos")]
        let ui_view = self.ui_view;
        unsafe { platform::host_hide_overlay(COMMAND_BAR) };
        if page {
            bc_safe::window_focus_page(window);
            #[cfg(target_os = "macos")]
            unsafe {
                platform::host_focus_page_view(ui_view)
            };
        }
        cx.defer(move |cx| {
            super::pill::set_hidden(window, false, cx);
            set_empty_hidden(window, false, cx);
            if let Some((shell, ..)) = super::live(window) {
                shell.update(cx, |shell, cx| shell.command_bar_dismissed(cx));
            }
            if page {
                bc_safe::window_focus_page(window);
                #[cfg(target_os = "macos")]
                unsafe {
                    platform::host_focus_page_view(ui_view)
                };
            }
        });
        cx.notify();
    }
}

impl Render for Modal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.log_drawn();
        if window.is_visible() {
            self.log_first_frame();
        } else {
            self.drawn_hidden = self.opened_at.is_some();
        }
        let root = (div().id("ui2-modal").size_full())
            .key_context(browser::shell::OVERLAY_KEY_CONTEXT)
            .children(woven_ui::probe::frame());
        match self.shown {
            Some(Shown::Compose { .. }) => root.children(self.composer.clone()),
            Some(Shown::Reader { .. }) => {
                root.children(self.reader.as_ref().map(|(view, _)| view.clone()))
            }
            Some(Shown::History { .. }) => {
                root.children(self.journal.as_ref().map(|(view, _)| view.clone()))
            }
            Some(Shown::Thread { .. }) => match &self.thread {
                Some((thread, _)) => root.child(thread.clone()),
                None => root,
            },
            Some(Shown::Field {
                window: owner,
                placement,
                ..
            }) => {
                let rect = self.field_rect(placement, cx);
                let home = placement.anchor() == FieldAnchor::Center;
                let dark =
                    self.private || browser::shell::app_appearance(cx).is_dark(window.appearance());
                let theme = Theme::of(dark);
                let work = (home
                    && !self.private
                    && !self.work.empty()
                    && self.field.read(cx).composer().menu.is_none()
                    && self.suggested == 0)
                    .then(|| self.recent_work(owner, theme, rect.bottom() + 56., cx));
                root.relative()
                    .rounded(px(browser::shell::CARD_RADIUS))
                    .when(home, |root| {
                        root.bg(rgba(if self.private {
                            theme.private_page
                        } else {
                            theme.page
                        }))
                    })
                    .when_some(field::scrim(placement), |root, scrim| root.bg(rgba(scrim)))
                    .child(
                        div()
                            .id("ui2-field-scrim")
                            .absolute()
                            .inset_0()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |modal, _, window, cx| {
                                    if home {
                                        window.focus(&modal.field.focus_handle(cx), cx)
                                    } else {
                                        modal.hide(cx)
                                    }
                                }),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(rect.x))
                            .top(px(rect.y))
                            .w(px(rect.width))
                            .h(px(rect.height))
                            .pt(px(knot_room(placement)))
                            .occlude()
                            .child(self.field.clone()),
                    )
                    .children(work)
                    .children(self.draft_actions(theme, rect.bottom() + 10., cx))
            }
            None => root,
        }
    }
}

#[derive(Clone)]
struct ModalSlot {
    window: WindowHandle<Modal>,
    entity: WeakEntity<Modal>,
}

thread_local! {
    static MODAL: RefCell<Option<ModalSlot>> = const { RefCell::new(None) };
}

pub(crate) fn has_overlay(cx: &App) -> bool {
    modal_entity().is_some_and(|entity| entity.read(cx).shown.is_some())
}

pub(super) fn shown_now(cx: &App) -> (&'static str, Option<&'static str>, Option<String>) {
    let Some(modal) = modal_entity() else {
        return ("none", None, None);
    };
    let modal = modal.read(cx);
    match modal.shown {
        None => ("none", None, None),
        Some(Shown::Compose { .. }) => ("compose", Some("ask"), None),
        Some(Shown::Reader { .. }) => ("reader", None, None),
        Some(Shown::History { .. }) => ("history", None, None),
        Some(Shown::Thread { .. }) => ("thread", None, None),
        Some(Shown::Field { placement, .. }) => {
            let mode = match modal.field.read(cx).mode() {
                FieldMode::Search => "search",
                FieldMode::Ask => "ask",
            };
            ("field", Some(mode), Some(format!("{placement:?}")))
        }
    }
}

fn modal() -> Option<WindowHandle<Modal>> {
    MODAL.with_borrow(|slot| slot.as_ref().map(|slot| slot.window))
}

fn modal_entity() -> Option<Entity<Modal>> {
    MODAL.with_borrow(|slot| slot.as_ref().and_then(|slot| slot.entity.upgrade()))
}

fn hide_later(cx: &mut App) {
    if let Some(modal) = modal() {
        cx.defer(move |cx| _ = modal.update(cx, |modal, _, cx| modal.hide(cx)));
    }
}

struct FieldGlue;

impl FieldHost for FieldGlue {
    fn field(&self, action: FieldAction, cx: &mut App) {
        let Some(entity) = modal_entity() else {
            return;
        };
        let shown = entity.read(cx).shown;
        let Some(Shown::Field {
            window,
            placement,
            tab,
            split_with,
        }) = shown
        else {
            return;
        };
        let owner = (entity.read(cx).space, entity.read(cx).profile);
        if !super::live(window).is_some_and(|(shell, ..)| {
            (shell.read(cx).space(), shell.read(cx).personal_profile()) == owner
        }) {
            hide_later(cx);
            return;
        }
        match action {
            FieldAction::Submit(Submit::Search(typed)) => {
                let url = (Bar.typed_url(&typed)).or_else(|| Bar.search_url(None, &typed));
                let Some(url) = url else {
                    return;
                };
                log!("browser: ui2 field opens {placement:?}");
                let opened = match (placement, split_with) {
                    (_, Some(with)) => {
                        let Some((shell, ..)) = super::live(window) else {
                            return;
                        };
                        if shell.read(cx).selected() != with {
                            return;
                        }
                        let Some((_, stacked)) = shell.read(cx).new_pane_bounds() else {
                            return;
                        };
                        let new_tab = crate::open_typed(window, &url, &typed, false);
                        if new_tab != 0 {
                            if crate::bc_api::split_beside(new_tab, with, false, stacked) {
                                browser::shell::pane_added(new_tab, with, true, cx);
                            }
                            bc_safe::window_select(window, new_tab);
                        }
                        new_tab
                    }
                    (Placement::Address, None) if tab != 0 => {
                        if Bar.navigate(tab, &url, &typed) {
                            tab
                        } else {
                            0
                        }
                    }
                    _ => {
                        let position = super::live(window)
                            .and_then(|(shell, ..)| shell.read(cx).new_tab_position(cx));
                        let tab = crate::open_typed(window, &url, &typed, false);
                        if tab != 0 {
                            if let Some((folder, at)) = position {
                                bc_safe::tab_move(tab, false, folder, at);
                            }
                            bc_safe::window_select(window, tab);
                        }
                        tab
                    }
                };
                if opened != 0
                    && owner.1.is_some()
                    && let Some(a) = browser::agents::global(cx)
                    && a.read(cx).recording_searches()
                    && typed.len() <= 512
                    && !typed.contains("://")
                    && Bar.search_url(None, &typed).as_ref() == Some(&url)
                {
                    a.update(cx, |a, _| a.submitted_search(owner.0, opened, &url, &typed));
                }
            }
            FieldAction::Submit(Submit::Ask {
                prompt,
                model,
                effort,
                tier,
            }) => {
                log!("browser: ui2 field asks {}", model.provider);
                cx.defer(move |cx| {
                    if let Some((shell, ..)) = super::live(window)
                        && (shell.read(cx).space(), shell.read(cx).personal_profile()) == owner
                        && entity.read(cx).shown == shown
                    {
                        shell.update(cx, |shell, cx| {
                            shell.ask_from_home(prompt, model, effort.code(), tier, cx)
                        });
                    }
                });
                return;
            }
            FieldAction::OpenPinned(pinned) => {
                if let Some((shell, ..)) = super::live(window) {
                    shell.update(cx, |shell, cx| shell.activate_sidebar_tab(pinned, cx));
                }
            }
            FieldAction::Command(FieldCommand::OpenMatch(key)) => {
                if placement == Placement::Tabs
                    && let Some(result) = entity.read(cx).search.get(key)
                {
                    hide_later(cx);
                    cx.defer(move |cx| result.open(window, cx));
                }
                return;
            }
            FieldAction::Command(FieldCommand::SwitchTab(id)) => {
                if placement == Placement::Tabs
                    && let Some((shell, engine, _)) = super::live(window)
                    && shell.read(cx).searchable_tab(id)
                {
                    Navigator::select_tab(engine.as_ref(), id, cx);
                }
            }
            FieldAction::Command(FieldCommand::SendToT3Code) => {
                send_to_t3_code(window, tab, cx);
            }
            FieldAction::AddContext => {
                entity.update(cx, |modal, cx| {
                    modal.open_context(browser::shell::ask::HomeAction::Add, cx)
                });
                return;
            }
            FieldAction::ConnectProvider => {
                let handle = modal();
                cx.defer(move |cx| {
                    if let Some(modal) = handle {
                        _ = modal.update(cx, |modal, _, cx| modal.hide_with(false, cx));
                    }
                    crate::settings::woven2::open(
                        Some(woven_ui::settings::SettingsRoom::Providers),
                        cx,
                    );
                });
                return;
            }
            FieldAction::Dismiss => {}
        }
        hide_later(cx);
    }
}

pub(crate) fn open_modal(cx: &mut App) -> Option<*mut c_void> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(sizes::FIELD_WIDTH), px(sizes::FIELD)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::Floating,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        woven_ui::probe::register(window, "modal", cx);
        cx.new(|cx| {
            let composer = ComposerState::new(Vec::new(), Composer::default());
            let field =
                cx.new(|cx| OneField::new(Rc::new(FieldGlue), Placement::NewTab, composer, cx));
            cx.observe_in(&field, window, |modal: &mut Modal, _, window, cx| {
                modal.fit(window, cx)
            })
            .detach();
            let input = field.read(cx).input().clone();
            cx.observe_in(&input, window, |modal: &mut Modal, _, _, cx| {
                modal.update_suggestions(cx)
            })
            .detach();
            cx.observe_window_visibility(window, |modal: &mut Modal, visible, window, _| {
                if visible.is_visible() && modal.reader.is_some() {
                    window.refresh();
                }
                if visible.is_visible() && std::mem::take(&mut modal.drawn_hidden) {
                    modal.log_first_frame();
                }
            })
            .detach();
            cx.observe_window_appearance(window, |modal: &mut Modal, _, cx| {
                modal.field.update(cx, |_, cx| cx.notify());
                if let Some((reader, _)) = &modal.reader {
                    reader.update(cx, |_, cx| cx.notify());
                }
                if let Some((journal, _)) = &modal.journal {
                    journal.update(cx, |_, cx| cx.notify());
                }
                if let Some((thread, _)) = &modal.thread {
                    thread.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            })
            .detach();
            Modal {
                field,
                composer: None,
                reader: None,
                journal: None,
                thread: None,
                shown: None,
                typed: String::new(),
                suggested: 0,
                search: Default::default(),
                work: home::Home::default(),
                space: 0,
                profile: None,
                private: false,
                chips: 0,
                viewport: (0., 0.),
                ui_view: std::ptr::null_mut(),
                placed: None,
                opened_at: None,
                opened_drew: false,
                drawn_hidden: false,
            }
        })
    });
    let modal = match opened {
        Ok(modal) => modal,
        Err(error) => {
            log!("browser: ui2 field couldn't open: {error}");
            return None;
        }
    };
    let view = modal.update(cx, |_, window, _| ns_view(window)).ok()?;
    let entity = modal.entity(cx).ok()?.downgrade();
    MODAL.set(Some(ModalSlot {
        window: modal,
        entity,
    }));
    unsafe {
        platform::host_add_overlay(COMMAND_BAR, view, 0., modal_dismissed);
        platform::host_set_overlay_elevation(COMMAND_BAR, 0., 0., 0., 0., 0.);
    }
    log!("browser: ui2 field opened");
    Some(view)
}

fn place(ui_view: *mut c_void, shown: Rect, keyboard: bool, home: bool) {
    unsafe {
        #[cfg(target_os = "macos")]
        platform::host_set_overlay_page(COMMAND_BAR, home);
        platform::host_set_overlay_radius(COMMAND_BAR, 0.);
        platform::host_set_overlay_height(COMMAND_BAR, shown.height.into());
        platform::host_show_overlay(
            COMMAND_BAR,
            ui_view,
            false,
            shown.x.into(),
            shown.y.into(),
            shown.width.into(),
        );
        #[cfg(target_os = "macos")]
        if keyboard {
            platform::host_take_overlay_keyboard(COMMAND_BAR);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (keyboard, home);
    }
}

fn field_area(window: bc_safe::Id, placement: Placement, viewport: (f32, f32), cx: &App) -> Rect {
    let Some((shell, ..)) = super::live(window) else {
        return full(viewport);
    };
    let shell = shell.read(cx);
    if placement == Placement::NewTab
        && let Some((frame, _)) = shell.new_pane_bounds()
    {
        return Rect {
            x: frame.origin.x.into(),
            y: frame.origin.y.into(),
            width: frame.size.width.into(),
            height: frame.size.height.into(),
        };
    }
    let x = shell.card_left().clamp(0., viewport.0);
    let (toolbar, rim) = (shell.toolbar_height(), shell.card_rim());
    let y = if placement == Placement::Address {
        (toolbar - 40.).max(0.)
    } else {
        toolbar
    };
    Rect {
        x,
        y,
        width: (viewport.0 - x - rim).max(1.),
        height: (viewport.1 - y - rim).max(1.),
    }
}

pub(super) fn reflow(window: bc_safe::Id, cx: &mut App) {
    let Some(entity) = modal_entity() else { return };
    let (owner, placement) = match entity.read(cx).shown {
        Some(Shown::Field {
            window, placement, ..
        }) => (window, placement),
        Some(Shown::Compose { window } | Shown::History { window } | Shown::Reader { window }) => {
            (window, Placement::NewTab)
        }
        _ => return,
    };
    if owner != window {
        return;
    }
    let Some((shell, ..)) = super::live(window) else {
        return;
    };
    let current = entity.read(cx);
    let home = current.shown.is_some_and(Shown::is_home);
    let space = shell.read(cx).space();
    let profile = shell.read(cx).personal_profile();
    if home && !shell.read(cx).new_tab_visible() {
        entity.update(cx, |modal, cx| modal.hide_with(false, cx));
        return;
    }
    if current.space != space || current.profile != profile {
        if space != 0
            && let Some(profile) = profile
            && current.shown.is_some_and(|s| {
                s.waiting_for_space(current.space, current.profile, current.private)
            })
        {
            entity.update(cx, |modal, cx| {
                modal.space = space;
                modal.profile = Some(profile);
                modal.load_home(space, super::live_agents(space, cx), cx);
                modal.load_draft(window, profile);
                modal.update_suggestions(cx);
                cx.notify();
            });
        } else {
            entity.update(cx, |modal, cx| modal.hide_with(false, cx));
            return;
        }
    }
    let size_now = shell.read(cx).at_page_corner(0., 0., 0.).1;
    let rect = field_area(
        window,
        placement,
        (size_now.width.into(), size_now.height.into()),
        cx,
    );
    if entity.read(cx).placed == Some(rect) {
        return;
    }
    if let Some(handle) = modal() {
        _ = handle.update(cx, |modal, win, cx| {
            modal.placed = Some(rect);
            modal.viewport = (rect.width, rect.height);
            win.resize(size(px(rect.width), px(rect.height)));
            place(modal.ui_view, rect, true, home);
            cx.notify();
        });
    }
}

fn viewport(snapshot: &Snapshot, cx: &App, window: bc_safe::Id) -> (f32, f32) {
    match super::live(window) {
        Some((shell, ..)) => {
            let size = shell.read(cx).at_page_corner(0., 0., 0.).1;
            let width: f32 = size.width.into();
            let height: f32 = size.height.into();
            (
                match width > 0. {
                    true => width,
                    false => snapshot.window_width,
                },
                height,
            )
        }
        None => (snapshot.window_width, 0.),
    }
}

pub(crate) fn compose(
    window: bc_safe::Id,
    composer: Entity<browser::shell::ask::Composer>,
    cx: &mut App,
) {
    let (Some(handle), Some((shell, _, view))) = (modal(), super::live(window)) else {
        return;
    };
    if shell.read(cx).private() != composer.read(cx).private() {
        return;
    }
    let current = shell.read(cx).at_page_corner(0., 0., 0.).1;
    let rect = field_area(
        window,
        Placement::NewTab,
        (current.width.into(), current.height.into()),
        cx,
    );
    _ = handle.update(cx, |modal, win, cx| {
        let from_home = composer.read(cx).starts_from_home();
        let scope = modal.pending_submission(window);
        if from_home
            && (modal.shown.is_none_or(|s| s.window() != window)
                || modal.space != shell.read(cx).space()
                || modal.profile != shell.read(cx).personal_profile())
        {
            return;
        }
        let editing = composer.read(cx).context_bar();
        shell.update(cx, |s, cx| s.set_new_tab(editing, cx));
        modal.leave_surface(cx);
        if from_home {
            modal.begin_submission(scope);
        }
        modal.shown = Some(Shown::Compose { window });
        modal.private = shell.read(cx).private();
        modal.space = shell.read(cx).space();
        modal.profile = shell.read(cx).personal_profile();
        modal.thread = None;
        modal.search = Default::default();
        modal.viewport = (rect.width, rect.height);
        modal.ui_view = view;
        modal.placed = Some(rect);
        win.resize(size(px(rect.width), px(rect.height)));
        composer.update(cx, |editor, cx| editor.activate(true, cx));
        win.focus(&composer.focus_handle(cx), cx);
        modal.composer = Some(composer);
        place(view, rect, true, false);
        cx.notify();
    });
}

pub(crate) fn close_composer(window: bc_safe::Id, focus_page: bool, cx: &mut App) {
    if let Some(handle) = modal() {
        _ = handle.update(cx, |modal, _, cx| {
            if modal.shown == Some(Shown::Compose { window }) {
                modal.hide_with(focus_page, cx);
            }
        });
    }
}

pub(crate) fn field(window: bc_safe::Id, editing: Option<(u64, SharedString)>, cx: &mut App) {
    field_in(window, editing, FieldMode::Search, cx);
}

enum FieldIntent {
    Open(FieldMode),
    Ask,
    Address,
    Split(u64),
    Tabs(Vec<browser::shell::BarTab>),
}

pub(crate) fn home_ask(window: bc_safe::Id, cx: &mut App) {
    field_with(window, None, FieldIntent::Ask, cx);
}

pub(crate) fn home_address(window: bc_safe::Id, cx: &mut App) {
    field_with(window, None, FieldIntent::Address, cx);
}

pub(crate) fn split_field(window: bc_safe::Id, with: u64, cx: &mut App) {
    cx.defer(move |cx| field_with(window, None, FieldIntent::Split(with), cx));
}

pub(crate) fn field_in(
    window: bc_safe::Id,
    editing: Option<(u64, SharedString)>,
    mode: FieldMode,
    cx: &mut App,
) {
    field_with(window, editing, FieldIntent::Open(mode), cx);
}

pub(crate) fn search_tabs(window: bc_safe::Id, tabs: Vec<browser::shell::BarTab>, cx: &mut App) {
    field_with(window, None, FieldIntent::Tabs(tabs), cx);
}

fn field_with(
    window: bc_safe::Id,
    editing: Option<(u64, SharedString)>,
    intent: FieldIntent,
    cx: &mut App,
) {
    let (Some(modal), Some((shell, _, ui_view)), Some(snapshot)) =
        (modal(), super::live(window), super::snapshot_of(window, cx))
    else {
        return;
    };
    if editing.is_none()
        && matches!(
            intent,
            FieldIntent::Open(_) | FieldIntent::Address | FieldIntent::Ask
        )
        && shell.read(cx).new_tab_visible()
        && modal.read(cx).is_ok_and(|m| {
            m.shown.is_some_and(|s| s.window() == window && s.is_home())
                && m.space == snapshot.space_id
                && m.profile == shell.read(cx).personal_profile()
        })
    {
        _ = modal.update(cx, |modal, win, cx| {
            let input = modal.field.read(cx).input().clone();
            if input.read(cx).composing() {
                return;
            }
            if matches!(intent, FieldIntent::Address) {
                modal.switch_to_address(win, cx);
            } else if matches!(intent, FieldIntent::Ask) {
                modal
                    .field
                    .update(cx, |field, cx| field.set_mode(FieldMode::Ask, cx));
            }
            win.focus(&input.focus_handle(cx), cx);
            if !matches!(intent, FieldIntent::Ask) {
                win.dispatch_action(Box::new(woven_text_input::SelectAll), cx);
            }
            if let Some(rect) = modal.placed {
                place(ui_view, rect, true, true);
            }
        });
        return;
    }
    let (mode, split_with, search) = match intent {
        FieldIntent::Open(mode) => (mode, None, None),
        FieldIntent::Address => (FieldMode::Search, None, None),
        FieldIntent::Ask => (FieldMode::Ask, None, None),
        FieldIntent::Split(tab) => (FieldMode::Search, Some(tab), None),
        FieldIntent::Tabs(tabs) => (FieldMode::Search, None, Some(tabs)),
    };
    let private = (super::live(window)).is_some_and(|(shell, ..)| shell.read(cx).private());
    let placement = if search.is_some() {
        Placement::Tabs
    } else {
        placement_of(editing.is_some(), snapshot.tabs.is_empty(), private)
    };
    log!("browser: ui2 field shown {placement:?}");
    let pinned: Vec<_> = snapshot.pinned().cloned().collect();
    let viewport = viewport(&snapshot, cx, window);
    let models = models(cx);
    let mut defaults = Composer::default();
    if let Some((source, id)) =
        browser::agents::global(cx).and_then(|agents| agents.read(cx).preferred_chat_model())
        && !models
            .first()
            .is_some_and(|m| m.provider.as_ref() == source && m.id.as_ref() == id)
    {
        defaults.model = models.len();
    }
    if let Some(prefs) = cx.try_global::<browser::woven2_settings::Ui2Prefs>() {
        defaults.tier = prefs.thread_access;
        defaults.effort = prefs.effort;
    }
    _ = modal.update(cx, |modal, window_of, cx| {
        modal.leave_surface(cx);
        modal.opened_at = Some(Instant::now());
        modal.opened_drew = false;
        modal.shown = Some(Shown::Field {
            window,
            placement,
            tab: editing.as_ref().map_or(0, |(tab, _)| *tab),
            split_with,
        });
        modal.thread = None;
        let rect = field_area(window, placement, viewport, cx);
        modal.placed = Some(rect);
        modal.viewport = (rect.width, rect.height);
        modal.private = private;
        modal.space = snapshot.space_id;
        modal.profile = shell.read(cx).personal_profile();
        if placement.anchor() == FieldAnchor::Center && !private && split_with.is_none() {
            modal.load_home(snapshot.space_id, snapshot.agents, cx);
            if let Some(profile) = shell.read(cx).personal_profile() {
                modal.load_draft(window, profile);
            }
        }
        modal.ui_view = ui_view;
        modal.chips = pinned.len();
        modal.search = search.map_or_else(Default::default, |tabs| {
            search::Index::new(window, modal.space, tabs, private, cx)
        });
        let rows = modal.search.rows("");
        modal.suggested = rows.len().max(usize::from(placement == Placement::Tabs));
        modal.typed.clear();
        modal.field.update(cx, |field, cx| {
            field.set_private(private, cx);
            field.set_pinned(pinned, snapshot.surface, cx);
            field.set_favicons(snapshot.favicons.clone(), cx);
            field.set_composer(ComposerState::new(models, defaults), cx);
            field.show(placement, mode, window_of, cx);
            field.set_suggestions(rows, cx);
        });
        if let Some((_, url)) = editing {
            let input = modal.field.read(cx).input().clone();
            input.update(cx, |input, cx| input.reset(url, window_of, cx));
        }
        window_of.resize(size(px(rect.width), px(rect.height)));
        let home = modal.shown.is_some_and(Shown::is_home);
        shell.update(cx, |shell, cx| shell.set_new_tab(home, cx));
        place(ui_view, rect, true, home);
        if browser::drive_events::on() {
            browser::drive_events::overlay_shown(
                BAR_OVERLAY,
                &[
                    ("window", &window.to_string()),
                    ("placement", &format!("{placement:?}")),
                ],
            );
        }
        cx.notify();
    });
    super::pill::set_hidden(window, placement == Placement::Address, cx);
    set_empty_hidden(window, placement == Placement::EmptySpace, cx);
}

fn set_empty_hidden(window: bc_safe::Id, hidden: bool, cx: &mut App) {
    if let Some((shell, _, _)) = super::live(window) {
        shell.update(cx, |shell, cx| shell.set_empty_field_hidden(hidden, cx));
    }
}

pub(crate) fn suggested(text: String, rows: Vec<Row>, cx: &mut App) {
    let Some(modal) = modal() else {
        return;
    };
    _ = modal.update(cx, |modal, window, cx| {
        if !matches!(modal.shown, Some(Shown::Field { placement, .. }) if placement != Placement::Tabs)
            || modal.field.read(cx).mode() != FieldMode::Search
            || text.is_empty() || text != modal.typed
        {
            return;
        }
        let private = super::live(modal.shown.map_or(0, |shown| shown.window()))
            .is_some_and(|(shell, ..)| shell.read(cx).private());
        let rows = with_commands(suggestions(&rows), &text, t3_gate(private));
        modal.suggested = rows.len();
        modal
            .field
            .update(cx, |field, cx| field.set_suggestions(rows, cx));
        modal.fit(window, cx);
    });
}

fn full(viewport: (f32, f32)) -> Rect {
    let (width, height) = viewport;
    Rect {
        x: 0.,
        y: 0.,
        width,
        height,
    }
}

fn showing(modal: &Modal, window: bc_safe::Id, agent: &str, cx: &App) -> bool {
    modal.shown == Some(Shown::Thread { window })
        && (modal.thread.as_ref())
            .is_some_and(|(thread, _)| thread.read(cx).live().thread.agent.id.as_ref() == agent)
}

pub(super) fn thread(window: bc_safe::Id, agent: &str, cx: &mut App) -> bool {
    let (Some(modal), Some((shell, _, ui_view)), Some(snapshot)) =
        (modal(), super::live(window), super::snapshot_of(window, cx))
    else {
        return false;
    };
    let viewport = viewport(&snapshot, cx, window);
    let shown = modal.update(cx, |modal, window_of, cx| {
        if !showing(modal, window, agent, cx) {
            let Some(thread) = WovenThreadHost::open(agent, shell, cx) else {
                return false;
            };
            let closes = cx.observe_in(
                &thread,
                window_of,
                move |modal: &mut Modal, thread, window_of, cx| {
                    let (moved, press) = thread.update(cx, |thread, cx| {
                        let workspace = thread.workspace().clone();
                        let press = workspace.update(cx, |workspace, _| workspace.take_press());
                        (thread.take_moved(), press)
                    });
                    let stepped = moved.iter().any(|(_, step)| *step == Move::StepIn);
                    let press = (press.zip(modal.placed))
                        .filter(|_| stepped)
                        .map(|((x, y), rect)| (rect.x + x, rect.y + y));
                    if thread.read(cx).closed() {
                        modal.hide(cx);
                        cx.defer(move |cx| super::thread_closed(window, cx));
                        return;
                    }
                    modal.place_thread(window_of, cx);
                    if !moved.is_empty() {
                        let agent = thread.read(cx).live().thread.agent.id.clone();
                        cx.defer(move |cx| {
                            if super::thread_moved(window, &agent, moved, cx)
                                && let Some(at) = press
                            {
                                super::press_page(window, at);
                            }
                        });
                    }
                },
            );
            modal.thread = Some((thread, closes));
        }
        let Some((thread, _)) = &modal.thread else {
            return false;
        };
        let thread = thread.clone();
        window_of.focus(&thread.focus_handle(cx), cx);
        thread
            .read(cx)
            .workspace()
            .clone()
            .update(cx, |workspace, cx| workspace.set_docked(false, cx));
        modal.leave_surface(cx);
        modal.shown = Some(Shown::Thread { window });
        modal.viewport = viewport;
        modal.ui_view = ui_view;
        modal.placed = None;
        modal.place_thread(window_of, cx);
        cx.notify();
        true
    });
    let shown = shown.unwrap_or(false);
    if shown {
        if let Some((shell, ..)) = super::live(window) {
            shell.update(cx, |s, cx| s.set_new_tab(false, cx));
        }
        set_empty_hidden(window, false, cx);
    }
    log!("browser: ui2 thread {agent} shown {shown}");
    shown
}

pub(super) fn leave_for_private_step(window: bc_safe::Id, agent: &str, cx: &mut App) {
    if let Some(modal) = modal() {
        _ = modal.update(cx, |modal, _, cx| {
            if showing(modal, window, agent, cx) {
                modal.hide_with(false, cx);
            }
        });
    }
}

pub(super) fn close_thread(window: bc_safe::Id, cx: &mut App) {
    if let Some(modal) = modal() {
        _ = modal.update(cx, |modal, window_of, cx| {
            if modal.shown == Some(Shown::Thread { window }) && !modal.dock_thread(window_of, cx) {
                modal.hide(cx);
            }
        });
    }
}

pub(crate) extern "C" fn modal_dismissed() {
    update_app(|cx| {
        if let Some(modal) = modal() {
            _ = modal.update(cx, |modal, _, cx| {
                let shown = modal.shown.take();
                if let Some(Shown::Thread { window } | Shown::Compose { window }) = shown {
                    cx.defer(move |cx| super::thread_closed(window, cx));
                }
                if let Some(shown) = shown {
                    let window = shown.window();
                    cx.defer(move |cx| {
                        super::pill::set_hidden(window, false, cx);
                        set_empty_hidden(window, false, cx);
                        if let Some((shell, ..)) = super::live(window) {
                            shell.update(cx, |shell, cx| shell.command_bar_dismissed(cx));
                        }
                    });
                    modal.leave_surface(cx);
                    modal.search = Default::default();
                    modal.thread = None;
                    modal.placed = None;
                    modal.typed.clear();
                    cx.notify();
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_blank_startup_window_can_adopt_its_first_personal_space() {
        let field = |placement, tab, split_with| Shown::Field {
            window: 2,
            placement,
            tab,
            split_with,
        };
        let empty = field(Placement::EmptySpace, 0, None);
        assert!(empty.waiting_for_space(0, None, false));
        assert!(!empty.waiting_for_space(3, None, false));
        assert!(!empty.waiting_for_space(0, Some(1), false));
        assert!(!empty.waiting_for_space(0, None, true));
        for other in [
            field(Placement::NewTab, 0, None),
            field(Placement::Address, 7, None),
            field(Placement::EmptySpace, 0, Some(7)),
            Shown::Compose { window: 2 },
        ] {
            assert!(!other.waiting_for_space(0, None, false));
        }
    }

    #[test]
    fn new_tab_opens_dead_centre_and_the_address_opens_twelve_points_down() {
        let height = field_height(Placement::NewTab, FieldMode::Search, 0, None, 0);
        assert_eq!(height, sizes::FIELD);
        let centre = field_rect(Placement::NewTab, 1200., 800., height);
        assert_eq!(centre.y + sizes::FIELD / 2., 400.);
        assert_eq!(centre.x + centre.width / 2., 600.);
        assert_eq!(centre.width, sizes::FIELD_WIDTH);
        let empty = field_rect(
            Placement::EmptySpace,
            1200.,
            800.,
            field_height(Placement::EmptySpace, FieldMode::Search, 0, None, 0),
        );
        assert_eq!(
            empty.y + TREFOIL + TREFOIL_GAP,
            centre.y,
            "the bar sits at the Empty Space height, the knot above it"
        );
        let top = field_rect(Placement::Address, 1200., 800., height);
        assert_eq!(top.y, ADDRESS_TOP);
    }

    #[test]
    fn only_tab_search_dims_the_page_and_private_windows_skip_empty_space_shortcuts() {
        assert_eq!(field::scrim(Placement::Address), None);
        assert_eq!(field::scrim(Placement::NewTab), None);
        assert_eq!(field::scrim(Placement::Tabs), Some(field::SCRIM_ADDRESS));
        assert_eq!(field::scrim(Placement::EmptySpace), None);
        assert_eq!(placement_of(true, true, true), Placement::Address);
        assert_eq!(placement_of(false, true, false), Placement::EmptySpace);
        assert_eq!(placement_of(false, true, true), Placement::NewTab);
        assert_eq!(placement_of(false, false, false), Placement::NewTab);
    }

    #[test]
    fn the_field_grows_with_suggestions_composer_menu_and_chips() {
        let bare = field_height(Placement::Address, FieldMode::Search, 0, None, 0);
        let listed = field_height(Placement::Address, FieldMode::Search, 3, None, 0);
        assert_eq!(
            listed - bare,
            PANEL_GAP + 2. * SUGGESTION_PAD + 3. * SUGGESTION_ROW + 2. * space::LIST_GAP
        );
        let centred = field_height(Placement::NewTab, FieldMode::Search, 3, None, 0);
        assert_eq!(
            centred, listed,
            "the new tab also accepts local suggestions"
        );
        let asking = field_height(Placement::NewTab, FieldMode::Ask, 0, None, 0);
        assert_eq!(asking - bare, PANEL_GAP + COMPOSER_DOCK);
        let menu = field_height(Placement::NewTab, FieldMode::Ask, 0, Some(3), 0);
        assert!(menu > asking);
        let chips = field_height(Placement::EmptySpace, FieldMode::Search, 0, None, 4);
        let none = field_height(Placement::EmptySpace, FieldMode::Search, 0, None, 0);
        assert_eq!(chips - none, CHIPS_GAP + CHIP);
        let asked = field_height(Placement::EmptySpace, FieldMode::Ask, 0, None, 4);
        let asked_bare = field_height(Placement::EmptySpace, FieldMode::Ask, 0, None, 0);
        assert_eq!(asked, asked_bare, "chips step aside while asking");
    }

    #[test]
    fn engine_suggestions_become_field_rows() {
        let row = |url: &str, text: &str| Row {
            url: url.into(),
            text: SharedString::from(text.to_string()),
            ..Row::default()
        };
        let rows = suggestions(&[
            row("https://a.example/", "A"),
            row("", "search for a"),
            row("https://b.example/", ""),
        ]);
        let shown: Vec<(&str, &str)> = rows.iter().map(|r| (&*r.title, &*r.url)).collect();
        assert_eq!(
            shown,
            [
                ("A", "https://a.example/"),
                ("https://b.example/", "https://b.example/")
            ]
        );
        assert_eq!(
            Effort::PREFERENCES.map(Effort::code),
            [Some("low"), Some("medium"), Some("high"), None],
            "efforts use the CLI's names"
        );
    }

    #[test]
    fn the_thread_sits_beside_the_sidebar_folds_over_it_and_docks_to_its_chat() {
        let viewport = (1440., 900.);
        let beside = thread_rect(viewport, 292., false, false);
        assert_eq!((beside.x, beside.width, beside.height), (292., 1148., 900.));
        assert_eq!(thread_rect(viewport, 0., false, false), full(viewport));
        assert_eq!(
            thread_rect(viewport, 292., true, false),
            full(viewport),
            "a focused tile folds the sidebar away"
        );
        let docked = thread_rect(viewport, 292., true, true);
        assert_eq!((docked.x, docked.width), (0., docked_width()));
        assert_eq!(thread_rect((300., 900.), 292., false, true).width, 300.);
    }

    fn open_gate() -> browser::t3_code_handoff::Gate {
        browser::t3_code_handoff::Gate {
            t3_code_on: true,
            command_on: true,
            private: false,
            installed: true,
        }
    }

    fn page(at: usize) -> Suggestion {
        Suggestion {
            title: format!("page {at}").into(),
            url: format!("https://example.com/{at}").into(),
            command: None,
        }
    }

    #[test]
    fn the_t3_code_command_leads_the_rows_when_typed_and_allowed() {
        let rows = with_commands(vec![page(1), page(2)], "send to t3", open_gate());
        assert_eq!(rows[0].command, Some(FieldCommand::SendToT3Code));
        assert_eq!(&*rows[0].title, "Send to T3 Code");
        assert_eq!(&*rows[0].url, "This page and your selection");
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn the_command_never_pushes_the_rows_past_the_limit() {
        let full: Vec<_> = (0..SUGGESTIONS).map(page).collect();
        let rows = with_commands(full, "t3 code", open_gate());
        assert_eq!(rows.len(), SUGGESTIONS);
        assert!(rows[0].command.is_some());
    }

    #[test]
    fn the_command_is_absent_unless_found_and_allowed() {
        let gate = open_gate();
        let none = with_commands(vec![page(1)], "weather", gate);
        assert!(none.iter().all(|row| row.command.is_none()));
        for closed in [
            browser::t3_code_handoff::Gate {
                t3_code_on: false,
                ..gate
            },
            browser::t3_code_handoff::Gate {
                command_on: false,
                ..gate
            },
            browser::t3_code_handoff::Gate {
                installed: false,
                ..gate
            },
            browser::t3_code_handoff::Gate {
                private: true,
                ..gate
            },
        ] {
            let rows = with_commands(vec![page(1)], "send to t3 code", closed);
            assert!(rows.iter().all(|row| row.command.is_none()), "{closed:?}");
        }
    }

    #[test]
    fn the_gate_is_closed_until_the_switches_land() {
        assert!(!t3_gate(false).shown());
    }
}
