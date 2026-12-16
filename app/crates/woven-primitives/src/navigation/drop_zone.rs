use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Div, DragMoveEvent, ElementId, Entity, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window,
};

use crate::foundation::a11y::node;
use crate::foundation::bind::keyed;
use crate::foundation::press::OnPress;
use crate::foundation::styling::Styling;
use crate::foundation::theme::Theme;
use crate::impl_primitive;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropState {
    #[default]
    Idle,
    Over,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZonePart {
    Label,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropZoneSnapshot {
    pub state: DropState,
    pub disabled: bool,
}

type Accept = Rc<dyn Fn(&dyn Any, &App) -> bool>;

struct Wiring {
    state: Entity<DropState>,
    accepts: Rc<HashMap<TypeId, Accept>>,
}

impl Wiring {
    fn admits(&self, value: &dyn Any, cx: &App) -> bool {
        self.accepts
            .get(&value.type_id())
            .is_none_or(|accept| accept(value, cx))
    }

    fn mark(&self, next: DropState, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            if *state != next {
                *state = next;
                cx.notify();
            }
        });
    }
}

type Wire = Box<dyn FnOnce(Stateful<Div>, &Rc<Wiring>) -> Stateful<Div>>;

#[derive(IntoElement)]
pub struct DropZone {
    id: ElementId,
    accepts: HashMap<TypeId, Accept>,
    wires: Vec<Wire>,
    on_activate: Option<OnPress>,
    disabled: bool,
    label: Option<SharedString>,
    children: Vec<AnyElement>,
    styling: Styling<DropZoneSnapshot, DropZonePart>,
}

impl_primitive!(DropZone {
    snapshot: DropZoneSnapshot,
    part: DropZonePart
});

impl DropZone {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            accepts: HashMap::new(),
            wires: Vec::new(),
            on_activate: None,
            disabled: false,
            label: None,
            children: Vec::new(),
            styling: Styling::new(),
        }
    }

    pub fn accept<T: 'static>(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        let accept: Accept = Rc::new(move |value, _| value.downcast_ref::<T>().is_some_and(&f));
        self.accepts.insert(TypeId::of::<T>(), accept);
        self
    }

    pub fn on_drop<T: 'static>(mut self, f: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        let f = Rc::new(f);
        self.wires.push(Box::new(move |el, wiring| {
            let (moving, dropping) = (wiring.clone(), wiring.clone());
            el.on_drag_move::<T>(move |event: &DragMoveEvent<T>, _, cx| {
                let inside = event.bounds.contains(&event.event.position);
                let next = match (inside, moving.admits(event.drag(cx), cx)) {
                    (false, _) => DropState::Idle,
                    (true, true) => DropState::Over,
                    (true, false) => DropState::Rejected,
                };
                moving.mark(next, cx);
            })
            .on_drop::<T>(move |value, window, cx| {
                dropping.mark(DropState::Idle, cx);
                if dropping.admits(value, cx) {
                    f(value, window, cx);
                }
            })
        }));
        self
    }

    pub fn on_activate(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl ParentElement for DropZone {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

fn themed_root(el: Stateful<Div>, snap: &DropZoneSnapshot, theme: &Theme) -> Stateful<Div> {
    let (border, fill) = match (snap.disabled, snap.state) {
        (true, _) => (theme.color.border, theme.color.surface),
        (false, DropState::Idle) => (theme.color.border_strong, theme.color.surface),
        (false, DropState::Over) => (theme.color.accent, theme.color.accent_soft),
        (false, DropState::Rejected) => (theme.color.danger, theme.color.hover),
    };
    el.flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme.space.sm)
        .p(theme.space.xl)
        .rounded(theme.radius.lg)
        .border_2()
        .border_dashed()
        .border_color(border)
        .bg(fill)
        .text_size(theme.text.ui)
        .text_color(match snap.disabled {
            true => theme.color.text_disabled,
            false => theme.color.text_muted,
        })
        .when(!snap.disabled, |el| el.cursor_pointer())
        .focus_visible(theme.focus_ring())
}

fn themed_label(el: Stateful<Div>, _: &DropZoneSnapshot, theme: &Theme) -> Stateful<Div> {
    el.font_weight(theme.text.medium)
}

impl RenderOnce for DropZone {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let state = keyed(&id, "drop", window, cx, |_, _| DropState::Idle);
        if !cx.has_active_drag() && *state.read(cx) != DropState::Idle {
            state.update(cx, |state, _| *state = DropState::Idle);
        }
        let focus = keyed(&id, "focus", window, cx, |_, cx| {
            cx.focus_handle().tab_stop(true)
        })
        .read(cx)
        .clone();
        let snap = DropZoneSnapshot {
            state: match self.disabled {
                true => DropState::Idle,
                false => *state.read(cx),
            },
            disabled: self.disabled,
        };
        let label = self.label.clone().map(|label| {
            let el = gpui::div()
                .id(crate::foundation::styling::part_id(&id, "label"))
                .child(label);
            self.styling
                .part(DropZonePart::Label, el, &snap, themed_label, window, cx)
        });
        let mut root = node(id, Role::Group)
            .when_some(self.label.clone(), |el, label| el.aria_label(label))
            .children(label)
            .children(self.children);
        if !self.disabled {
            let wiring = Rc::new(Wiring {
                state,
                accepts: Rc::new(self.accepts),
            });
            let gate = wiring.clone();
            root = root
                .track_focus(&focus)
                .can_drop(move |value, _, cx| gate.admits(value, cx));
            for wire in self.wires {
                root = wire(root, &wiring);
            }
            if let Some(activate) = self.on_activate {
                root = root.on_click(move |click, window, cx| activate(click, window, cx));
            }
        }
        self.styling.root(root, &snap, themed_root, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{
        AppContext, Context, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext,
        div, point, px,
    };

    use super::*;
    use crate::foundation::styling::Primitive;
    use crate::navigation::support::testing::tab;
    use crate::test_support::{harness, mark, press, tap};

    #[derive(Clone, Debug, PartialEq)]
    struct File(&'static str);

    struct Ghost;

    impl Render for Ghost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size(px(10.))
        }
    }

    type Log = Rc<RefCell<Vec<String>>>;

    fn scene(
        log: &Log,
        seen: &Rc<Cell<DropState>>,
        disabled: bool,
    ) -> impl Fn(&mut Window, &mut App) -> Div + 'static {
        let (log, seen) = (log.clone(), seen.clone());
        move |_, _| {
            let (dropped, activated, seen) = (log.clone(), log.clone(), seen.clone());
            let source = |name: &'static str| {
                node(name, Role::Button)
                    .size(px(30.))
                    .on_drag(File(name), |_, _, _, cx| cx.new(|_| Ghost))
            };
            div()
                .flex()
                .gap(px(40.))
                .p(px(20.))
                .child(source("notes.txt"))
                .child(source("virus.exe"))
                .child(
                    DropZone::new("zone")
                        .w(px(120.))
                        .h(px(80.))
                        .disabled(disabled)
                        .aria_label("Upload")
                        .accept(|file: &File| !file.0.ends_with(".exe"))
                        .on_drop(move |file: &File, _, _| {
                            dropped.borrow_mut().push(format!("drop {}", file.0))
                        })
                        .on_activate(move |_, _, _| activated.borrow_mut().push("browse".into()))
                        .style_root(move |el, snap, _, _| {
                            seen.set(snap.state);
                            el
                        }),
                )
        }
    }

    fn drag_to_zone(cx: &mut VisualTestContext, from: &str, release: bool) {
        let start = mark(from).center();
        let zone = mark("zone").center();
        let none = Modifiers::none();
        cx.simulate_mouse_down(start, MouseButton::Left, none);
        cx.simulate_mouse_move(start + point(px(8.), px(0.)), MouseButton::Left, none);
        cx.run_until_parked();
        cx.simulate_mouse_move(zone, MouseButton::Left, none);
        cx.run_until_parked();
        if release {
            cx.simulate_mouse_up(zone, MouseButton::Left, none);
            cx.run_until_parked();
        }
    }

    fn with(
        cx: &mut TestAppContext,
        disabled: bool,
    ) -> (Log, Rc<Cell<DropState>>, &mut VisualTestContext) {
        let log: Log = Rc::default();
        let seen = Rc::new(Cell::new(DropState::Idle));
        let cx = harness(cx, scene(&log, &seen, disabled));
        (log, seen, cx)
    }

    #[gpui::test]
    fn an_accepted_drag_lights_the_zone_and_drops_its_payload(cx: &mut TestAppContext) {
        let (log, seen, cx) = with(cx, false);
        drag_to_zone(cx, "notes.txt", false);
        assert_eq!(seen.get(), DropState::Over);
        cx.simulate_mouse_up(mark("zone").center(), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(*log.borrow(), ["drop notes.txt"]);
        assert_eq!(seen.get(), DropState::Idle);
    }

    #[gpui::test]
    fn a_rejected_drag_shows_the_rejected_state_and_never_drops(cx: &mut TestAppContext) {
        let (log, seen, cx) = with(cx, false);
        drag_to_zone(cx, "virus.exe", false);
        assert_eq!(seen.get(), DropState::Rejected);
        cx.simulate_mouse_up(mark("zone").center(), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn an_external_file_can_be_dropped_immediately_after_typing(cx: &mut TestAppContext) {
        use gpui::{ExternalPaths, FileDropEvent};

        let received = Rc::new(RefCell::new(Vec::new()));
        let sink = received.clone();
        let cx =
            harness(cx, move |_, _| {
                let sink = sink.clone();
                div().child(DropZone::new("files").w(px(160.)).h(px(100.)).on_drop(
                    move |files: &ExternalPaths, _, _| sink.borrow_mut().push(files.clone()),
                ))
            });
        tap(cx, "a");
        let position = mark("files").center();
        let paths = ExternalPaths([std::path::PathBuf::from("notes.md")].into_iter().collect());
        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: paths.clone(),
        });
        cx.simulate_event(FileDropEvent::Submit { position });
        assert_eq!(*received.borrow(), [paths]);
    }

    #[gpui::test]
    fn the_keyboard_fallback_activates_the_focused_zone(cx: &mut TestAppContext) {
        let (log, _, cx) = with(cx, false);
        tab(cx);
        tap(cx, "enter");
        press(cx, "zone");
        assert_eq!(*log.borrow(), ["browse", "browse"]);
        assert_eq!(mark("zone").label, "Group");
    }

    #[gpui::test]
    fn a_disabled_zone_ignores_drops_presses_and_keys(cx: &mut TestAppContext) {
        let (log, seen, cx) = with(cx, true);
        drag_to_zone(cx, "notes.txt", true);
        press(cx, "zone");
        tab(cx);
        tap(cx, "enter");
        assert!(log.borrow().is_empty());
        assert_eq!(seen.get(), DropState::Idle);
    }
}
