mod access;
mod answer;
mod conversation;
mod document;
mod draft;
mod draw;
mod gallery;
mod groups;
mod handoff;
mod message;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod voice;
pub(super) use message::screen as check_selection;
pub mod mini;
mod organize;
mod output;
mod preview;
mod private;
mod project;
mod question;
mod research;
mod review;
mod sharing;
mod side;
mod slash;
mod snapshot;
mod sources;
mod speed;
mod window_image;
use crate::agents::library::{Kind as Material, Pick};
use crate::agents::task::Organization;
pub(crate) use sources::{file_name, import_checked_text, import_text};
use woven_agents::model::codex::ServiceTier;

#[derive(Default)]
pub struct Launch {
    pub prompt: String,
    pub items: Vec<Pick>,
    pub document: Option<(String, String)>,
    pub task: Option<String>,
}

use super::Shell;
use crate::agents::{
    self, Agents,
    runner::Cli,
    task::{Start, TaskAction},
    tier::Tier,
};
use crate::model_menu;
use crate::woven2_settings::Ui2Prefs;
use gpui::{
    AnyElement, App, AppContext, Context, CursorStyle, DispatchPhase, Entity, Focusable,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString, Subscription,
    WeakEntity, canvas, div, prelude::*, px,
};
use sources::{Attached, Attachment, Reference};
use std::collections::HashMap;
use woven_text_input::TextInput;

pub(super) const KEY_CONTEXT: &str = "AskComposer";

pub(super) fn escape_binding() -> gpui::KeyBinding {
    gpui::KeyBinding::new("escape", gpui::NoAction, Some(KEY_CONTEXT))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum Origin {
    Tab(u64),
    Shared,
    Task(u64),
    Mini,
    Private,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct Scope {
    profile: u64,
    origin: Origin,
}

#[derive(Default)]
pub(super) struct Sessions {
    drafts: HashMap<Scope, Entity<Composer>>,
    small: HashMap<u64, mini::Stack>,
    threads: HashMap<(u64, String), Entity<Composer>>,
    open: Option<Scope>,
    control: Option<Entity<handoff::Pane>>,
    width: Option<f32>,
    drag: Option<f32>,
}
impl Sessions {
    pub(super) fn controlling(&self) -> bool {
        self.control.is_some()
    }
    pub(super) fn private_step(&self, cx: &App) -> Option<u64> {
        self.control.as_ref().map(|pane| pane.read(cx).tab)
    }
    pub(super) fn showing(&self) -> bool {
        self.open.is_some() || self.control.is_some()
    }
    #[cfg(test)]
    pub(super) fn show_at(&mut self, width: f32) {
        self.open = Some(Scope {
            profile: 1,
            origin: Origin::Shared,
        });
        self.width = Some(width);
    }
    pub(super) fn forget(&mut self, tab: u64) {
        self.drafts.retain(|key, _| key.origin != Origin::Tab(tab));
    }
}

impl Shell {
    pub fn tab_has_draft(&self, tab: u64, cx: &App) -> bool {
        self.desktop.ask.drafts.iter().any(|(scope, composer)| {
            if scope.origin != Origin::Tab(tab) {
                return false;
            }
            let editor = composer.read(cx);
            !editor.input.read(cx).text().is_empty()
                || !editor.attached.is_empty()
                || !editor.materials.is_empty()
                || editor.message.is_some()
                || editor.offer.is_some()
                || editor.pages.iter().any(|page| page.tab != tab)
                || editor.pending.is_some()
                || editor.sending
                || editor.output.is_some()
                || editor.study.is_some()
                || editor.document.is_some()
        })
    }

    fn ask_profile(&self) -> Option<u64> {
        (!self.private)
            .then(|| self.shown_space().map(|space| space.profile))
            .flatten()
    }

    fn ask_scope(&self, page: bool, cx: &App) -> Option<Scope> {
        let profile = self.ask_profile()?;
        let shared = cx.try_global::<Ui2Prefs>().is_some_and(|p| p.shared_ask);
        let origin = if !page {
            Origin::Task(self.space)
        } else if self.selected == 0 {
            return None;
        } else if shared {
            Origin::Shared
        } else {
            Origin::Tab(self.selected)
        };
        Some(Scope { profile, origin })
    }

    fn draft(&mut self, scope: Scope, cx: &mut Context<Self>) -> Entity<Composer> {
        if let Some(e) = self.desktop.ask.drafts.get(&scope) {
            return e.clone();
        }
        let owner = cx.weak_entity();
        let initial = match scope.origin {
            Origin::Tab(tab) => self.reference(tab),
            _ => None,
        };
        let editor = cx.new(|cx| Composer::new(owner, scope, initial, cx));
        self.desktop.ask.drafts.insert(scope, editor.clone());
        editor
    }

    pub fn sidebar_task(
        &mut self,
        space: u64,
        id: &str,
        action: woven_ui::view::TaskOperation,
        cx: &mut Context<Self>,
    ) {
        use woven_ui::view::TaskOperation::*;
        let Some(agents) = agents::global(cx) else {
            return;
        };
        let a = agents.read(cx);
        if self.space != space
            || self.personal_profile().is_none()
            || !a.task_in_profile(id, space)
            || a.task(id)
                .is_none_or(|t| t.private() || t.session.is_some() || t.deleted || t.dismissed)
        {
            return;
        }
        let menu = match action {
            Pin(on) | Unread(on) => {
                let edit = if matches!(action, Pin(_)) {
                    Organization::Pin(on)
                } else {
                    Organization::Unread(on)
                };
                agents.update(cx, |a, cx| _ = a.organize(space, id, edit, cx));
                return;
            }
            Rename => Menu::Rename,
            Move => Menu::Move,
            Archive => Menu::Archive,
        };
        self.resume_at(id, Some(menu), cx);
    }

    pub fn resume_thread(&mut self, agent: &str, cx: &mut Context<Self>) -> bool {
        self.resume_at(agent, None, cx)
    }

    fn resume_at(&mut self, agent: &str, manager: Option<Menu>, cx: &mut Context<Self>) -> bool {
        let Some(scope) = self.ask_scope(false, cx) else {
            return false;
        };
        let Some(agents) = agents::global(cx) else {
            return false;
        };
        let a = agents.read(cx);
        if !a.task_in_profile(agent, self.space)
            || a.task(agent).is_none_or(|task| {
                task.private() || task.session.is_some() || task.deleted || task.dismissed
            })
        {
            return false;
        }
        if !a.composer_available(agent, self.space) {
            return false;
        }
        let unread = a.task(agent).is_some_and(|t| t.labels.unread);
        let past = a.task(agent).is_some_and(|t| t.asked.is_empty());
        if unread || past {
            agents.update(cx, |a, cx| {
                if unread {
                    _ = a.organize(self.space, agent, Organization::Unread(false), cx);
                }
                if past {
                    a.task_shown(agent, cx);
                }
            });
        }
        let key = (scope.profile, agent.to_string());
        self.put_away_ask(cx);
        let owner = cx.weak_entity();
        let editor = self
            .desktop
            .ask
            .threads
            .entry(key)
            .or_insert_with(|| {
                cx.new(|cx| {
                    let mut editor = Composer::new(owner, scope, None, cx);
                    editor.agent = Some(agent.to_owned());
                    editor
                })
            })
            .clone();
        editor.update(cx, |editor, _| editor.initial_manager = manager);
        self.browser.compose_task(editor, cx);
        self.lay_out_page(cx);
        cx.notify();
        true
    }

    pub(super) fn task_from_selection(
        &mut self,
        prompt: String,
        text: String,
        png: Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let mut attached = Vec::new();
        if !text.is_empty() {
            attached.push(Attachment::Document("Selected text".into(), text.into()));
        }
        if let Some(bytes) = png {
            use crate::{
                agents::picture::Kind,
                pastes::{Offered, Pastes},
            };
            let mut paste = Pastes::default();
            paste.add_images(
                vec![Offered {
                    size: bytes.len(),
                    bytes,
                    kind: Ok(Kind::Png),
                    name: Some("Selected image.png".into()),
                }],
                true,
            );
            let image = paste
                .pictures()
                .into_iter()
                .next()
                .ok_or("Select a smaller area to attach the image.")?;
            attached.push(Attachment::Image(image));
        }
        let launch = Launch {
            prompt,
            ..Default::default()
        };
        if !self.task_with_material(launch, attached, cx) {
            return Err("Resume your draft in New Tab and finish or discard it first.");
        }
        Ok(())
    }

    pub fn task_from_library(&mut self, launch: Launch, cx: &mut Context<Self>) -> bool {
        let mut launch = launch;
        let attached = launch
            .document
            .take()
            .map(|(name, body)| Attachment::Document(name.into(), body.into()))
            .into_iter()
            .collect();
        self.task_with_material(launch, attached, cx)
    }
    fn task_with_material(
        &mut self,
        launch: Launch,
        attached: Vec<Attachment>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(scope) = self.ask_scope(false, cx) else {
            return false;
        };
        if let Some(id) = launch.task {
            return self.resume_thread(&id, cx);
        }
        let Some(agents) = agents::global(cx) else {
            return false;
        };
        if launch
            .items
            .iter()
            .any(|pick| agents.read(cx).material(self.space, pick).is_err())
        {
            return false;
        }
        let editor = self.draft(scope, cx);
        let ok = editor.update(cx, |editor, cx| {
            if editor.agent.is_some()
                || !editor.input.read(cx).text().is_empty()
                || editor.pending.is_some()
                || editor.seed.is_some()
                || !editor.pages.is_empty()
                || !editor.attached.is_empty()
                || !editor.materials.is_empty()
                || editor.message.is_some()
            {
                return false;
            }
            editor.attached = attached.into_iter().map(Attached::from).collect();
            editor.materials = launch.items;
            editor.pending = Some((launch.prompt, None));
            editor.focus = true;
            cx.notify();
            true
        });
        if !ok {
            return false;
        }
        self.put_away_ask(cx);
        self.browser.compose_task(editor, cx);
        self.lay_out_page(cx);
        cx.notify();
        true
    }

    pub fn has_context_draft(&self, cx: &App) -> bool {
        self.ask_scope(false, cx)
            .and_then(|scope| self.desktop.ask.drafts.get(&scope))
            .is_some_and(|editor| editor.read(cx).has_context_draft(cx))
    }

    pub fn show_task_archive(&mut self, space: u64, cx: &mut Context<Self>) {
        let Some(scope) = self.ask_scope(false, cx).filter(|_| self.space == space) else {
            return;
        };
        let Some(agents) = agents::global(cx) else {
            return;
        };
        if !agents.read(cx).has_archived_tasks(space) {
            return;
        }
        let editor = self.draft(scope, cx);
        editor.update(cx, |v, _| {
            v.archived = true;
            v.initial_manager = Some(Menu::History);
        });
        self.put_away_ask(cx);
        self.browser.compose_task(editor, cx);
        self.lay_out_page(cx);
        cx.notify();
    }

    pub fn edit_home_ask(
        &mut self,
        prompt: String,
        state: &woven_ui::field::ComposerState,
        action: HomeAction,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(scope) = self.ask_scope(false, cx) else {
            return false;
        };
        let editor = self.draft(scope, cx);
        let fresh = !editor.read(cx).has_context_draft(cx);
        if !fresh && !matches!(action, HomeAction::Add) {
            return false;
        }
        if let HomeAction::Skill(skill) = &action
            && !agents::global(cx).is_some_and(|a| {
                a.read(cx)
                    .suggested_skill(self.space, &prompt, &[])
                    .as_ref()
                    == Some(skill)
            })
        {
            return false;
        }
        editor.update(cx, |v, cx| {
            if fresh {
                if let Some(a) = agents::global(cx) {
                    v.sync_models(a.read(cx));
                }
                v.tier = state.composer.tier;
                v.speed = None;
                v.manual = true;
                v.model = state
                    .model()
                    .and_then(|m| {
                        v.models.iter().find(|row| {
                            row.provider == m.provider.as_ref() && row.id == m.id.as_ref()
                        })
                    })
                    .cloned();
                let effort = state.composer.effort.code();
                v.effort = effort
                    .filter(|level| v.model.as_ref().is_some_and(|m| m.efforts.contains(level)));
                let trigger = if let HomeAction::Trigger(t) = action {
                    Some(t)
                } else {
                    None
                };
                v.pending = Some((prompt, trigger));
                v.mention = None;
                v.menu = match action {
                    HomeAction::Skill(skill) => {
                        v.materials.push(skill);
                        None
                    }
                    _ => Some(Menu::Add),
                };
                v.notice = (v.model.is_none() && state.model().is_some() || effort != v.effort)
                    .then(|| "Model options changed. Review them before sending.".into());
            } else if !prompt.is_empty() && v.input.read(cx).text() != prompt {
                v.notice =
                    Some("Resumed your draft with context. The new text stays in New Tab.".into());
            }
            v.focus = true;
            cx.notify();
        });
        self.put_away_ask(cx);
        self.browser.compose_task(editor, cx);
        self.lay_out_page(cx);
        cx.notify();
        fresh
    }

    pub fn ask_from_home(
        &mut self,
        prompt: String,
        model: woven_ui::field::ModelChoice,
        effort: Option<&'static str>,
        tier: Tier,
        cx: &mut Context<Self>,
    ) {
        let Some(scope) = self.ask_scope(false, cx) else {
            return;
        };
        self.put_away_ask(cx);
        let owner = cx.weak_entity();
        let editor = cx.new(|cx| {
            let mut editor = Composer::new(owner, scope, None, cx);
            editor.seed = Some((prompt, model, effort, tier));
            editor
        });
        self.browser.compose_task(editor, cx);
        self.lay_out_page(cx);
        cx.notify();
    }

    pub(super) fn put_away_ask(&mut self, cx: &mut Context<Self>) {
        let open = self.desktop.ask.open.is_some();
        self.deactivate_ask(cx);
        if open {
            self.update_menus(cx);
        }
    }

    pub(super) fn suspend_ask_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.desktop.ask.open
            && let Some(editor) = self.desktop.ask.drafts.get(&key)
            && editor.read(cx).preview.is_some()
        {
            editor.update(cx, |editor, cx| editor.end_preview(cx));
        }
    }

    fn deactivate_ask(&mut self, cx: &mut Context<Self>) {
        self.desktop.ask.drag = None;
        self.end_private_step(false, cx);
        if let Some(key) = self.desktop.ask.open.take()
            && let Some(editor) = self.desktop.ask.drafts.get(&key)
        {
            editor.update(cx, |editor, cx| editor.deactivate(cx));
        }
    }

    fn finish_ask(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if matches!(scope.origin, Origin::Task(_) | Origin::Private) {
            self.browser.close_composer(true, cx);
        } else if self.desktop.ask.open == Some(scope) {
            self.put_away_ask(cx);
            self.lay_out_page(cx);
            self.browser.focus_page(cx);
            cx.notify();
        }
    }

    pub(super) fn open_page_ask(&mut self, cx: &mut Context<Self>) {
        if self.private {
            let scope = Scope {
                profile: 0,
                origin: Origin::Private,
            };
            let owner = cx.weak_entity();
            let editor = cx.new(|cx| Composer::new(owner, scope, None, cx));
            self.browser.compose_task(editor, cx);
            return;
        }
        let Some(scope) = self.ask_scope(true, cx) else {
            return;
        };
        if self.desktop.ask.open == Some(scope) {
            self.finish_ask(scope, cx);
            return;
        }
        self.put_away_ask(cx);
        let editor = self.draft(scope, cx);
        if self.side_panel.is_some() {
            self.browser.close_side_panel(cx);
        }
        self.desktop.ask.open = Some(scope);
        editor.update(cx, |editor, cx| editor.activate(true, cx));
        self.update_menus(cx);
        self.browser.focus_ui(cx);
        self.lay_out_page(cx);
        cx.notify();
    }

    pub(super) fn follow_ask_tab(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.desktop.ask.open else {
            return;
        };
        let now = self.ask_scope(true, cx);
        if now == Some(old) {
            if let Some(editor) = self.desktop.ask.drafts.get(&old) {
                editor.update(cx, |e, cx| {
                    e.invalidate();
                    cx.notify()
                });
            }
            return;
        }
        self.deactivate_ask(cx);
        if let Some(scope) = now.filter(|k| k.profile == old.profile) {
            self.desktop.ask.open = Some(scope);
            self.draft(scope, cx)
                .update(cx, |editor, cx| editor.activate(false, cx));
        }
        self.update_menus(cx);
        cx.notify();
    }

    pub(super) fn ask_room(&self) -> f32 {
        f32::from(self.viewport.width) - self.card_left() - self.card_rim()
    }

    pub(super) fn ask_frame(&self) -> Option<gpui::Bounds<gpui::Pixels>> {
        let rim = self.card_rim();
        let width = self.ask_width(self.ask_room());
        (width > rim).then(|| {
            gpui::Bounds::from_corners(
                gpui::point(self.viewport.width - px(width), px(self.toolbar_height())),
                gpui::point(
                    self.viewport.width - px(rim),
                    self.viewport.height - px(rim),
                ),
            )
        })
    }

    pub(super) fn ask_width(&self, available: f32) -> f32 {
        if !self.desktop.ask.showing() || !self.has_toolbar() || self.side_panel.is_some() {
            return 0.;
        }
        let min = available.min(292.);
        let max = (available - 230.).clamp(min, 690.);
        self.desktop.ask.width.unwrap_or(390.).clamp(min, max)
    }

    pub(super) fn ask_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = if let Some(pane) = &self.desktop.ask.control {
            pane.clone().into_any_element()
        } else {
            let key = self.desktop.ask.open?;
            if self.ask_profile() != Some(key.profile) {
                return None;
            }
            self.desktop
                .ask
                .drafts
                .get(&key)?
                .clone()
                .into_any_element()
        };
        let frame = self.ask_frame()?;
        let left = f32::from(frame.left());
        let edge = div()
            .id("ask-resize")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(6.))
            .cursor(CursorStyle::ResizeLeftRight)
            .block_mouse_except_scroll()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, event: &MouseDownEvent, _, cx| {
                    shell.desktop.ask.drag = Some(f32::from(event.position.x) - left);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let owner = cx.weak_entity();
        let moving = self.desktop.ask.drag.is_some();
        let events = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if !moving {
                    return;
                }
                window.set_window_cursor_style(CursorStyle::ResizeLeftRight);
                let held = owner.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture
                        || event.pressed_button != Some(MouseButton::Left)
                    {
                        return;
                    }
                    _ = held.update(cx, |shell, cx| {
                        if let Some(grab) = shell.desktop.ask.drag {
                            shell.desktop.ask.width = Some(
                                (f32::from(shell.viewport.width - event.position.x) + grab).round(),
                            );
                            shell.lay_out_page(cx);
                            cx.notify();
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        _ = owner.update(cx, |shell, cx| {
                            shell.desktop.ask.drag = None;
                            cx.notify();
                        });
                    }
                });
            },
        );
        Some(
            div()
                .absolute()
                .left(frame.left())
                .top(frame.top())
                .w(frame.size.width)
                .h(frame.size.height)
                .rounded(px(self.card_radius()))
                .overflow_hidden()
                .occlude()
                .child(editor)
                .child(edge)
                .child(events.absolute().size_0())
                .into_any_element(),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Question,
    Document,
    Gallery,
    Research,
    Output,
    Export,
    Shared,
    Delete,
    WindowImage,
    Preview(usize),
    Inspect(usize),
    Switch,
    Queue,
    Tabs,
    Groups,
    Group(u64),
    Library(Material),
    Project,
    Add,
    More,
    Models,
    Speed,
    Access,
    Raise(Tier, Tier),
    Folders,
    Grant(usize, (u64, u64), Tier),
    Effort,
    Confirm,
    Compact,
    Offer,
    Message,
    Discard,
    Manage,
    Rename,
    Move,
    Archive,
    History,
    Link,
}

#[derive(Clone, Copy)]
pub struct PromptTrigger {
    at: usize,
    caret: usize,
    menu: Menu,
}

pub enum HomeAction {
    Add,
    Trigger(PromptTrigger),
    Skill(Pick),
}

impl PromptTrigger {
    pub fn typed(before: &str, text: &str, caret: usize) -> Option<Self> {
        let (at, menu) = if let Some(at) = crate::plus::at_typed(before, text, caret) {
            (at, Menu::Tabs)
        } else {
            (
                slash_typed(before, text, caret)?,
                Menu::Library(Material::Skill),
            )
        };
        Some(Self { at, caret, menu })
    }

    pub fn current(self, text: &str, caret: usize) -> bool {
        self.caret == caret
            && matches!(
                (self.menu, text.get(self.at..caret)),
                (Menu::Tabs, Some("@" | "＠")) | (Menu::Library(Material::Skill), Some("/" | "$"))
            )
    }

    fn open(self, composer: &mut Composer) {
        composer.mention = Some(self.at);
        composer.menu = Some(self.menu);
        composer.highlighted = 0;
    }
}

fn slash_typed(before: &str, text: &str, cursor: usize) -> Option<usize> {
    let at = cursor.checked_sub(1)?;
    if !matches!(text.get(at..cursor)?, "/" | "$")
        || text.len() != before.len() + 1
        || text.get(..at) != before.get(..at)
        || text.get(cursor..) != before.get(at..)
    {
        return None;
    }
    text[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace)
        .then_some(at)
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    provider: String,
    id: String,
    name: String,
    efforts: Vec<&'static str>,
    speeds: Vec<ServiceTier>,
    images: bool,
}

fn options(agents: &Agents) -> Vec<Model> {
    let offered = model_menu::offered(agents);
    let mut list = Vec::new();
    for agent in &offered.agents {
        let cli = Cli::from_id(&agent.id);
        for (id, label) in agent.choices() {
            let listed = cli
                .is_none()
                .then(|| {
                    agents
                        .loop_accounts()
                        .iter()
                        .find(|a| a.id == agent.id.as_ref())
                        .and_then(|a| a.model(&id))
                })
                .flatten();
            let images = cli.map_or_else(
                || listed.is_some_and(|m| m.caps.images_in),
                |cli| cli.caps().images_in,
            );
            let speeds = listed
                .map(|m| m.caps.service_tiers.clone())
                .unwrap_or_default();
            let name = if agent.name.as_ref() == label {
                label
            } else {
                format!("{} · {label}", agent.name)
            };
            list.push(Model {
                provider: agent.id.to_string(),
                efforts: agent.efforts(&id).to_vec(),
                id,
                name,
                images,
                speeds,
            });
        }
    }
    list
}

pub struct Composer {
    side: Option<side::Side>,
    preview: Option<preview::Preview>,
    changed_preview: Option<u64>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    voice: voice::Voice,
    owner: WeakEntity<Shell>,
    scope: Scope,
    input: Entity<TextInput>,
    organize: Entity<TextInput>,
    archived: bool,
    temporary: Option<private::Temporary>,
    output: Option<output::Workspace>,
    study: Option<research::Study>,
    gallery: Option<gallery::Gallery>,
    document: Option<document::Desk>,
    response: Option<question::Response>,
    review: review::Review,
    link: Option<String>,
    documents: std::cell::RefCell<answer::Documents>,
    selection: crate::selectable::Selection,
    active: bool,
    focus: bool,
    observing: Option<Subscription>,
    menu: Option<Menu>,
    initial_manager: Option<Menu>,
    notice: Option<SharedString>,
    sending: bool,
    compacting: Option<gpui::Task<()>>,
    version: u64,
    clear: Option<String>,
    previous: String,
    mention: Option<usize>,
    highlighted: usize,
    pages: Vec<Reference>,
    pending: Option<(String, Option<PromptTrigger>)>,
    materials: Vec<Pick>,
    attached: Vec<Attached>,
    offer: Option<message::Offer>,
    message: Option<message::Message>,
    catalog: u64,
    models: Vec<Model>,
    model: Option<Model>,
    effort: Option<&'static str>,
    speed: Option<ServiceTier>,
    manual: bool,
    seed: Option<(
        String,
        woven_ui::field::ModelChoice,
        Option<&'static str>,
        Tier,
    )>,
    tier: Tier,
    agent: Option<String>,
    now: bool,
    confirm_now: bool,
    expanded: std::collections::HashSet<usize>,
    scroll: gpui::ScrollHandle,
}

impl Composer {
    fn new(
        owner: WeakEntity<Shell>,
        scope: Scope,
        initial: Option<Reference>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|me, cx| me.end_preview(cx)).detach();
        let temporary = (scope.origin == Origin::Private).then(|| private::Temporary::new(cx));
        let input = cx.new(|cx| {
            let placeholder = if matches!(scope.origin, Origin::Task(_)) {
                woven_ui::field::FieldMode::Ask.placeholder()
            } else {
                "Ask anything…"
            };
            let input = TextInput::new(placeholder, cx).multi_line(5).with_history();
            if temporary.is_some() {
                input
            } else {
                input.keeps_pastes()
            }
        });
        cx.subscribe(
            &input,
            |me: &mut Self, _, paste: &woven_text_input::Kept, cx| me.pasted(paste, cx),
        )
        .detach();
        cx.observe(&input, |composer: &mut Self, input, cx| {
            let editor = input.read(cx);
            if composer.temporary.is_some() {
                cx.notify();
                return;
            }
            if editor.composing() || editor.text() == composer.previous {
                return;
            }
            let text = editor.text();
            if !composer.show_access(cx) {
                composer.mention = None;
            } else if let Some(trigger) =
                PromptTrigger::typed(&composer.previous, text, editor.selection().end)
            {
                trigger.open(composer);
            } else if let Some(at) = composer.mention
                && (!text
                    .get(at..editor.selection().end)
                    .is_some_and(|s| s.starts_with(['@', '＠', '/', '$']) && !s.contains('\n'))
                    || at == 0
                        && text.contains(char::is_whitespace)
                        && slash::Shortcut::read(text).is_some())
            {
                composer.mention = None;
                composer.menu = None;
            }
            if matches!(
                composer.menu,
                Some(Menu::Confirm | Menu::Compact | Menu::Discard)
            ) {
                composer.menu = None;
            }
            if composer.mention.is_some() {
                composer.highlighted = 0;
            }
            composer.previous = text.to_string();
            composer.invalidate();
            cx.notify();
        })
        .detach();
        let prefs = cx.try_global::<Ui2Prefs>().cloned().unwrap_or_default();
        let note = (matches!(scope.origin, Origin::Tab(_)) && initial.is_none())
            .then(|| "This page can’t be attached. You can still ask a question.".into());
        let organize = cx.new(|cx| TextInput::new("Type a name", cx).spoken("Task name or search"));
        cx.observe(&organize, |_, _, cx| cx.notify()).detach();
        Self {
            side: None,
            preview: None,
            changed_preview: None,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            voice: voice::Voice::Off,
            owner,
            scope,
            input,
            organize,
            temporary,
            archived: false,
            output: None,
            study: None,
            gallery: None,
            document: None,
            response: None,
            review: Default::default(),
            link: None,
            documents: Default::default(),
            selection: crate::selectable::Selection::new(cx),
            active: false,
            focus: false,
            observing: None,
            menu: None,
            initial_manager: None,
            notice: note,
            sending: false,
            version: 0,
            compacting: None,
            clear: None,
            previous: String::new(),
            pending: None,
            materials: Vec::new(),
            mention: None,
            highlighted: 0,
            pages: initial.into_iter().collect(),
            attached: Vec::new(),
            offer: None,
            message: None,
            catalog: 0,
            models: Vec::new(),
            model: None,
            speed: None,
            manual: false,
            seed: None,
            effort: prefs.effort.code(),
            tier: prefs.thread_access,
            agent: None,
            now: false,
            confirm_now: false,
            expanded: Default::default(),
            scroll: gpui::ScrollHandle::new(),
        }
    }

    fn invalidate(&mut self) {
        self.review.window_image = None;
        if self.menu == Some(Menu::WindowImage) {
            self.menu = None;
        }
        self.version = self.version.wrapping_add(1);
        self.sending = false;
    }

    pub fn private(&self) -> bool {
        self.scope.origin == Origin::Private
    }

    fn has_context_draft(&self, cx: &App) -> bool {
        self.agent.is_none()
            && (self.pending.is_some()
                || self.seed.is_some()
                || self.document.is_some()
                || self.study.is_some()
                || !self.input.read(cx).text().is_empty()
                || !self.attached.is_empty()
                || !self.pages.is_empty()
                || !self.materials.is_empty()
                || self.message.is_some()
                || self.sending)
    }

    pub fn context_bar(&self) -> bool {
        matches!(self.scope.origin, Origin::Task(_)) && self.agent.is_none()
    }

    pub fn starts_from_home(&self) -> bool {
        self.seed.is_some()
    }

    pub fn unsent_prompt(&self, cx: &App) -> Option<(String, usize)> {
        if self.agent.is_some() {
            return None;
        }
        if let Some((text, ..)) = &self.seed {
            return Some((text.clone(), text.len()));
        }
        let input = self.input.read(cx);
        let text = input.committed();
        let caret = if input.composing() {
            text.len()
        } else {
            input.selection().end
        };
        Some((text.to_string(), caret))
    }
    fn small(&self) -> bool {
        self.scope.origin == Origin::Mini
    }
    fn full(&self) -> bool {
        matches!(self.scope.origin, Origin::Task(_) | Origin::Mini)
    }

    pub fn activate(&mut self, focus: bool, cx: &mut Context<Self>) {
        self.active = true;
        self.focus = focus;
        if self.private() {
            cx.notify();
            return;
        }
        if let Some(agents) = agents::global(cx) {
            self.sync_models(agents.read(cx));
            self.now = agents.read(cx).goes_in_now();
            self.observing = Some(cx.observe(&agents, |editor, agents, cx| {
                if editor.active {
                    if editor
                        .review
                        .sharing
                        .as_ref()
                        .is_some_and(|s| s.expired(agents.read(cx)))
                    {
                        editor.close_links(cx);
                    }
                    let a = agents.read(cx);
                    let stale = editor.model.as_ref().is_none_or(|m| {
                        if let Some(id) = &editor.agent {
                            return a
                                .thread_model(id)
                                .is_none_or(|v| v.0 != m.provider || v.1 != m.id)
                                || a.task_speed(id) != editor.speed.as_ref()
                                || a.task_effort(id) != editor.effort;
                        }
                        !editor.manual
                            && a.connections()
                                .preferred
                                .as_ref()
                                .is_some_and(|v| v.0 != m.provider || v.1 != m.id)
                    });
                    if stale
                        || editor.catalog != a.connections().catalog
                        || editor.menu == Some(Menu::Models)
                    {
                        editor.sync_models(a);
                    }
                    if let Some(side) = &editor.side {
                        side.follow();
                    }
                    if editor.agent.is_some()
                        && editor.menu.is_none()
                        && editor.at_end()
                        && editor.selection.selected().is_none()
                    {
                        editor.scroll.scroll_to_bottom();
                    }
                    cx.notify();
                }
            }));
            cx.defer(move |cx| agents.update(cx, |agents, cx| agents.task_ask_shown(cx)));
        }
        cx.notify();
    }

    fn sync_models(&mut self, agents: &Agents) {
        let choices = options(agents);
        self.catalog = agents.connections().catalog;
        let was = self.model.clone();
        let before = self.speed.clone();
        if self.agent.is_none()
            && was.is_some()
            && (self.sending
                || !self.previous.is_empty()
                || !self.pages.is_empty()
                || !self.attached.is_empty()
                || !self.materials.is_empty()
                || self.message.is_some()
                || self.pending.is_some())
        {
            self.manual = true;
        }
        if let Some(id) = &self.agent {
            let current = agents.thread_model(id);
            self.model = choices
                .iter()
                .find(|m| {
                    current
                        .as_ref()
                        .is_some_and(|(on, name)| m.provider == *on && m.id == *name)
                })
                .cloned();
            if let Some(task) = agents.task(id) {
                self.tier = task.tier;
            }
            self.speed = agents.task_speed(id).cloned();
            self.effort = self.model.as_ref().and_then(|m| {
                m.efforts
                    .iter()
                    .copied()
                    .find(|level| Some(*level) == agents.task_effort(id))
            });
        } else if self.manual {
            if self.model.as_ref().is_some_and(|m| !choices.contains(m)) {
                self.model = None;
                self.notice=Some("The model or its options changed. Your draft is here. Choose a model before sending.".into());
            }
        } else {
            self.model = if let Some((id, model)) = agents.preferred_chat_model() {
                choices
                    .iter()
                    .find(|m| m.provider == id && m.id == model)
                    .cloned()
            } else {
                choices.first().cloned()
            };
        }
        if was != self.model && self.agent.is_none() {
            self.speed = None;
        }
        if was != self.model || before != self.speed {
            self.pause_research("The model changed. Review sources again.");
            if matches!(self.menu, Some(Menu::Confirm | Menu::Effort | Menu::Speed)) {
                self.menu = None;
            }
            self.invalidate();
        }
        self.models = choices;
        if !self
            .model
            .as_ref()
            .is_some_and(|m| self.effort.is_some_and(|e| m.efforts.contains(&e)))
        {
            self.effort = None;
        }
    }

    pub fn deactivate(&mut self, cx: &mut Context<Self>) {
        if self.compacting.take().is_some() {
            self.notice = None;
        }
        self.end_preview(cx);
        if let Some(side) = &mut self.side {
            side.hide();
        }
        self.pause_research("Paused while the research view was closed.");
        self.active = false;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            self.voice = voice::Voice::Off;
        }
        self.temporary = None;
        self.link = None;
        self.output = None;
        self.gallery = None;
        self.pause_document();
        self.review = Default::default();
        self.selection.clear();
        self.documents.borrow_mut().clear();
        self.focus = false;
        self.observing = None;
        self.menu = None;
        self.offer = None;
        self.mention = None;
        self.invalidate();
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.small() {
            cx.defer(mini::close);
            return;
        }
        let owner = self.owner.clone();
        let scope = self.scope;
        self.deactivate(cx);
        cx.defer(move |cx| _ = owner.update(cx, |shell, cx| shell.finish_ask(scope, cx)));
    }

    fn show_settings(&mut self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        let private = self.private();
        let modal = private || matches!(self.scope.origin, Origin::Task(_));
        self.menu = None;
        if self.small() {
            self.close(cx);
        } else if modal {
            self.deactivate(cx);
        }
        cx.notify();
        cx.defer(move |cx| {
            _ = owner.update(cx, |shell, cx| {
                if modal {
                    shell.browser.close_composer(false, cx);
                }
                if private {
                    shell.browser.task_defaults(cx);
                } else {
                    shell.browser.agents_settings(cx);
                }
            });
        });
    }

    fn details(&mut self, cx: &mut Context<Self>) {
        let Some(agent) = self.agent.clone() else {
            return;
        };
        let owner = self.owner.clone();
        self.close(cx);
        cx.defer(move |cx| _ = owner.update(cx, |shell, cx| shell.browser.task_details(agent, cx)));
    }
}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.focus_handle(cx)
    }
}
