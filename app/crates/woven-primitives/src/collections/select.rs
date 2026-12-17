use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Div, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, RenderOnce, Role, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::collections::list_box::{
    ItemSnapshot, RenderItem, themed_group, themed_item, themed_separator,
};
use crate::collections::support::{Slice, first_open, keep_focus, last_open, part, typed};
use crate::collections::{ChooseClose, Space};
use crate::foundation::a11y::{in_set, node};
use crate::foundation::actions::{
    Activate, MoveDown, MoveFirst, MoveLast, MoveUp, PageDown, PageUp, WP_LIST,
};
use crate::foundation::bind::{Bound, Controlled, keyed};
use crate::foundation::collection::{Collection, CollectionNav, ItemKind, ItemMeta, Key, NavKey};
use crate::foundation::dismiss::{By, Close, DismissOn, Why};
use crate::foundation::highlight::Highlight;
use crate::foundation::modality::focus_ring;
use crate::foundation::motion;
use crate::foundation::overlay::{AnchorSource, Closer, FocusPolicy, OverlayCx};
use crate::foundation::popper::AnchorHandle;
use crate::foundation::popup::Popup;
use crate::foundation::styling::item_id;
use crate::foundation::styling::{Styling, part_id};
use crate::foundation::theme::Theme;
use crate::foundation::typeahead::TypeAhead;
use crate::impl_primitive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectPart {
    Value,
    Placeholder,
    Icon,
    Clear,
    Content,
    Item,
    Group,
    Separator,
    Check,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectSnapshot {
    pub open: bool,
    pub disabled: bool,
    pub focused: bool,
    pub value: Option<Key>,
    pub active: Option<Key>,
}

type RenderIcon = Rc<dyn Fn(&SelectSnapshot, &mut Window, &mut App) -> AnyElement>;
type RenderCheck = Rc<dyn Fn(&ItemSnapshot, &mut Window, &mut App) -> AnyElement>;

pub(crate) struct SelectState {
    open: bool,
    pressed_open: bool,
    focus: FocusHandle,
    list: FocusHandle,
    highlight: Highlight,
    typeahead: TypeAhead,
    scroll: ScrollHandle,
    anchor: AnchorHandle,
}

impl SelectState {
    fn new(cx: &mut App) -> Self {
        Self {
            open: false,
            pressed_open: false,
            focus: cx.focus_handle().tab_stop(true),
            list: cx.focus_handle(),
            highlight: Highlight::new(),
            typeahead: TypeAhead::default(),
            scroll: ScrollHandle::new(),
            anchor: AnchorHandle::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    Selected,
    First,
    Last,
}

#[derive(Clone)]
struct Ctl {
    state: Entity<SelectState>,
    items: Rc<[ItemMeta]>,
    value: Bound<Option<Key>>,
    nav: CollectionNav,
}

impl Ctl {
    fn open(&self, at: Opening, cx: &mut App) {
        let current = self.value.latest(cx);
        let items = &*self.items;
        let selected = (current.as_ref())
            .and_then(|key| items.index_of(key))
            .filter(|&ix| items[ix].navigable());
        let ix = match at {
            Opening::Selected => selected.or_else(|| first_open(&Slice(items))),
            Opening::First => first_open(&Slice(items)),
            Opening::Last => last_open(&Slice(items)),
        };
        let key = ix.map(|ix| items[ix].key.clone());
        self.state.update(cx, |s, cx| {
            s.open = true;
            s.typeahead.reset();
            match (key, ix) {
                (Some(key), Some(ix)) => {
                    s.highlight.keyboard(&key);
                    s.scroll.scroll_to_item(ix);
                }
                _ => s.highlight.clear(),
            }
            cx.notify();
        });
    }

    fn close(&self, cx: &mut App) {
        self.state.update(cx, |s, cx| {
            if s.open {
                s.open = false;
                cx.notify();
            }
        });
    }

    fn click(&self, cx: &mut App) {
        match self.state.read(cx).pressed_open {
            true => self.close(cx),
            false => self.open(Opening::Selected, cx),
        }
    }

    fn typing(&self, cx: &App) -> bool {
        let now = motion::now(cx);
        self.state.read(cx).typeahead.typing(now)
    }

    fn space(&self, open: bool, window: &mut Window, cx: &mut App) -> bool {
        if !self.typing(cx) {
            return false;
        }
        if self.type_ahead(" ", open, window, cx) {
            return true;
        }
        self.state.update(cx, |s, _| s.typeahead.reset());
        false
    }

    fn choose_active(&self, close: &Closer, window: &mut Window, cx: &mut App) {
        if let Some(ix) = self.active_ix(cx) {
            let key = self.items[ix].key.clone();
            self.choose(&key, close, By::Keyboard, window, cx);
        }
    }

    fn active_ix(&self, cx: &App) -> Option<usize> {
        let active = self.state.read(cx).highlight.active()?;
        self.items.index_of(active)
    }

    fn highlight(&self, ix: usize, cx: &mut App) {
        let key = self.items[ix].key.clone();
        self.state.update(cx, |s, cx| {
            s.highlight.keyboard(&key);
            s.scroll.scroll_to_item(ix);
            cx.notify();
        });
    }

    fn step(&self, to: NavKey, cx: &mut App) {
        let at = self.active_ix(cx);
        if let Some(ix) = self.nav.step(to, at, &Slice(&self.items)) {
            self.highlight(ix, cx);
        }
    }

    fn choose(&self, key: &Key, close: &Closer, by: By, window: &mut Window, cx: &mut App) {
        self.value.set(Some(key.clone()), window, cx);
        close.close(Close::new(Why::Chosen, by), window, cx);
    }

    fn type_ahead(&self, text: &str, open: bool, window: &mut Window, cx: &mut App) -> bool {
        let now = motion::now(cx);
        let at = match open {
            true => self.active_ix(cx),
            false => self
                .value
                .latest(cx)
                .and_then(|key| self.items.index_of(&key)),
        };
        let items = self.items.clone();
        let found = (self.state).update(cx, |s, _| s.typeahead.find(text, now, at, &Slice(&items)));
        let Some(ix) = found else {
            return false;
        };
        match open {
            true => self.highlight(ix, cx),
            false => self.value.set(Some(items[ix].key.clone()), window, cx),
        }
        true
    }
}

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    items: Rc<[ItemMeta]>,
    value: Controlled<Option<Key>>,
    placeholder: SharedString,
    clearable: bool,
    disabled: bool,
    label: Option<SharedString>,
    max_height: gpui::Pixels,
    render_item: Option<RenderItem>,
    icon: Option<RenderIcon>,
    check: Option<RenderCheck>,
    styling: Styling<SelectSnapshot, SelectPart>,
}

impl_primitive!(Select {
    snapshot: SelectSnapshot,
    part: SelectPart
});

impl Select {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Rc::from(Vec::new()),
            value: Controlled::new(None),
            placeholder: SharedString::default(),
            clearable: false,
            disabled: false,
            label: None,
            max_height: px(280.),
            render_item: None,
            icon: None,
            check: None,
            styling: Styling::new(),
        }
    }

    pub fn items(mut self, items: impl Into<Rc<[ItemMeta]>>) -> Self {
        self.items = items.into();
        self
    }

    pub fn value(mut self, value: Option<Key>) -> Self {
        self.value = self.value.value(value);
        self
    }

    pub fn default_value(mut self, value: Option<Key>) -> Self {
        self.value = self.value.default_value(value);
        self
    }

    pub fn on_change(mut self, f: impl Fn(&Option<Key>, &mut Window, &mut App) + 'static) -> Self {
        self.value = self.value.on_change(f);
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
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

    pub fn max_height(mut self, height: gpui::Pixels) -> Self {
        self.max_height = height;
        self
    }

    pub fn render_item(
        mut self,
        f: impl Fn(&ItemMeta, &ItemSnapshot, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.render_item = Some(Rc::new(f));
        self
    }

    pub fn icon<E: IntoElement>(
        mut self,
        f: impl Fn(&SelectSnapshot, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.icon = Some(Rc::new(move |snap, window, cx| {
            f(snap, window, cx).into_any_element()
        }));
        self
    }

    pub fn check<E: IntoElement>(
        mut self,
        f: impl Fn(&ItemSnapshot, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.check = Some(Rc::new(move |item, window, cx| {
            f(item, window, cx).into_any_element()
        }));
        self
    }
}

struct Panel {
    id: ElementId,
    ctl: Ctl,
    styling: Styling<SelectSnapshot, SelectPart>,
    snap: SelectSnapshot,
    render_item: Option<RenderItem>,
    check: Option<RenderCheck>,
    list: FocusHandle,
    scroll: ScrollHandle,
    anchor: AnchorHandle,
    max_height: gpui::Pixels,
}

fn option(
    panel: &Panel,
    ix: usize,
    size: usize,
    position: usize,
    close: &Closer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let item = &panel.ctl.items[ix];
    let id = item_id(&panel.id, &item.key);
    let snap = &panel.snap;
    match item.kind {
        ItemKind::Group => {
            return (panel.styling)
                .part(
                    SelectPart::Group,
                    node(id, Role::Label),
                    snap,
                    themed_group,
                    window,
                    cx,
                )
                .child(item.text.clone())
                .into_any_element();
        }
        ItemKind::Separator => {
            return (panel.styling)
                .part(
                    SelectPart::Separator,
                    div().id(id),
                    snap,
                    themed_separator,
                    window,
                    cx,
                )
                .into_any_element();
        }
        ItemKind::Item => {}
    }
    let shown = ItemSnapshot {
        key: item.key.clone(),
        index: ix,
        kind: item.kind,
        level: item.level,
        active: snap.active.as_ref() == Some(&item.key),
        selected: snap.value.as_ref() == Some(&item.key),
        disabled: item.disabled,
        focused: true,
    };
    let base = in_set(
        node(id.clone(), Role::ListBoxOption)
            .aria_label(item.text.clone())
            .aria_selected(shown.selected)
            .when(shown.active, |el| el.aria_active_descendant()),
        position,
        size,
    );
    let mut el = (panel.styling).part(
        SelectPart::Item,
        base,
        snap,
        |el, _, theme| themed_item(el, &shown, theme),
        window,
        cx,
    );
    if !item.disabled {
        let (moved, pressed, close) = (panel.ctl.clone(), panel.ctl.clone(), close.clone());
        let (hovered, chosen) = (item.key.clone(), item.key.clone());
        el = keep_focus(el)
            .on_mouse_move(move |event, _, cx| {
                let changed = (moved.state).update(cx, |s, _| {
                    s.highlight.pointer_moved(&hovered, event.position)
                });
                if changed {
                    moved.state.update(cx, |_, cx| cx.notify());
                }
            })
            .on_click(move |click, window, cx| {
                pressed.choose(&chosen, &close, By::of(click), window, cx)
            });
    }
    let content = match &panel.render_item {
        Some(render) => render(item, &shown, window, cx),
        None => div()
            .flex_1()
            .overflow_hidden()
            .child(item.text.clone())
            .into_any_element(),
    };
    let check = shown.selected.then(|| {
        let mark = match &panel.check {
            Some(render) => render(&shown, window, cx),
            None => "✓".into_any_element(),
        };
        (panel.styling)
            .part(
                SelectPart::Check,
                part(part_id(&id, "check"), "Check"),
                snap,
                themed_check,
                window,
                cx,
            )
            .child(mark)
    });
    el.child(content).children(check).into_any_element()
}

fn panel(panel: &Panel, ocx: &OverlayCx, window: &mut Window, cx: &mut App) -> AnyElement {
    let items = &panel.ctl.items;
    let size = items
        .iter()
        .filter(|item| item.kind == ItemKind::Item)
        .count();
    let mut position = 0;
    let rows: Vec<AnyElement> = (0..items.len())
        .map(|ix| {
            let at = position;
            if items[ix].kind == ItemKind::Item {
                position += 1;
            }
            option(panel, ix, size, at, &ocx.close, window, cx)
        })
        .collect();
    let width = panel.anchor.bounds().map(|bounds| bounds.size.width);
    let ctl = &panel.ctl;
    let on = |to: NavKey| {
        let ctl = ctl.clone();
        move |cx: &mut App| ctl.step(to, cx)
    };
    let (up, down, first, last, page_up, page_down) = (
        on(NavKey::Prev),
        on(NavKey::Next),
        on(NavKey::First),
        on(NavKey::Last),
        on(NavKey::PageUp),
        on(NavKey::PageDown),
    );
    let (activate, close, typing) = (ctl.clone(), ocx.close.clone(), ctl.clone());
    let (space, space_close) = (ctl.clone(), ocx.close.clone());
    let (commit, commit_close) = (ctl.clone(), ocx.close.clone());
    let list = div()
        .id(part_id(&panel.id, "content"))
        .track_focus(&panel.list)
        .key_context(WP_LIST)
        .when_some(width, |el, width| el.w(width))
        .max_h(panel.max_height)
        .overflow_y_scroll()
        .track_scroll(&panel.scroll)
        .on_action(move |_: &MoveUp, _, cx| up(cx))
        .on_action(move |_: &MoveDown, _, cx| down(cx))
        .on_action(move |_: &MoveFirst, _, cx| first(cx))
        .on_action(move |_: &MoveLast, _, cx| last(cx))
        .on_action(move |_: &PageUp, _, cx| page_up(cx))
        .on_action(move |_: &PageDown, _, cx| page_down(cx))
        .on_action(move |_: &Activate, window, cx| activate.choose_active(&close, window, cx))
        .on_action(move |_: &Space, window, cx| {
            if !space.space(true, window, cx) {
                space.choose_active(&space_close, window, cx);
            }
        })
        .on_action(move |_: &ChooseClose, window, cx| {
            commit.choose_active(&commit_close, window, cx)
        })
        .on_key_down(move |event, window, cx| {
            if let Some(text) = typed(event)
                && typing.type_ahead(text, true, window, cx)
            {
                cx.stop_propagation();
            }
        })
        .children(rows);
    (panel.styling)
        .part(
            SelectPart::Content,
            list,
            &panel.snap,
            themed_content,
            window,
            cx,
        )
        .into_any_element()
}

fn wire(el: Stateful<Div>, ctl: &Ctl, focus: &FocusHandle) -> Stateful<Div> {
    let on = |at: Opening| {
        let ctl = ctl.clone();
        move |cx: &mut App| ctl.open(at, cx)
    };
    let (down, up, first, last) = (
        on(Opening::Selected),
        on(Opening::Selected),
        on(Opening::First),
        on(Opening::Last),
    );
    let (activate, space, click, typing) = (ctl.clone(), ctl.clone(), ctl.clone(), ctl.clone());
    let pressed = ctl.clone();
    el.track_focus(focus)
        .key_context(WP_LIST)
        .on_action(move |_: &MoveDown, _, cx| down(cx))
        .on_action(move |_: &MoveUp, _, cx| up(cx))
        .on_action(move |_: &MoveFirst, _, cx| first(cx))
        .on_action(move |_: &MoveLast, _, cx| last(cx))
        .on_action(move |_: &Activate, _, cx| activate.open(Opening::Selected, cx))
        .on_action(move |_: &Space, window, cx| {
            if !space.space(false, window, cx) {
                space.open(Opening::Selected, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            pressed.state.update(cx, |s, _| s.pressed_open = s.open)
        })
        .on_click(move |_, _, cx| click.click(cx))
        .on_key_down(move |event, window, cx| {
            if let Some(text) = typed(event)
                && typing.type_ahead(text, false, window, cx)
            {
                cx.stop_propagation();
            }
        })
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = keyed(&self.id, "select", window, cx, |_, cx| SelectState::new(cx));
        let value = self.value.bind(&self.id, window, cx);
        let (open, focus, list, active, scroll, anchor) = {
            let s = state.read(cx);
            (
                s.open && !self.disabled,
                s.focus.clone(),
                s.list.clone(),
                s.highlight.active().cloned(),
                s.scroll.clone(),
                s.anchor.clone(),
            )
        };
        let current = value.get().clone();
        let snap = SelectSnapshot {
            open,
            disabled: self.disabled,
            focused: focus.is_focused(window),
            value: current.clone(),
            active,
        };
        let shown = (current.as_ref())
            .and_then(|key| self.items.index_of(key))
            .map(|ix| self.items[ix].text.clone());
        let ctl = Ctl {
            state,
            items: self.items.clone(),
            value: value.clone(),
            nav: CollectionNav::default(),
        };
        let text = match shown.clone() {
            Some(text) => self
                .styling
                .part(
                    SelectPart::Value,
                    part(part_id(&self.id, "value"), "Value"),
                    &snap,
                    themed_value,
                    window,
                    cx,
                )
                .child(text),
            None => self
                .styling
                .part(
                    SelectPart::Placeholder,
                    part(part_id(&self.id, "placeholder"), "Placeholder"),
                    &snap,
                    themed_placeholder,
                    window,
                    cx,
                )
                .child(self.placeholder.clone()),
        };
        let clear = (self.clearable && current.is_some() && !self.disabled).then(|| {
            let cleared = value.clone();
            self.styling
                .part(
                    SelectPart::Clear,
                    node(part_id(&self.id, "clear"), Role::Button).aria_label("Clear"),
                    &snap,
                    themed_clear,
                    window,
                    cx,
                )
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    cleared.set(None, window, cx);
                })
                .child("×")
        });
        let chevron = match &self.icon {
            Some(render) => render(&snap, window, cx),
            None => "▾".into_any_element(),
        };
        let icon = self
            .styling
            .part(
                SelectPart::Icon,
                part(part_id(&self.id, "icon"), "Icon"),
                &snap,
                themed_icon,
                window,
                cx,
            )
            .child(chevron);
        let close = ctl.clone();
        let shared = Rc::new(Panel {
            id: self.id.clone(),
            ctl: ctl.clone(),
            styling: self.styling.clone(),
            snap: snap.clone(),
            render_item: self.render_item.clone(),
            check: self.check.clone(),
            list: list.clone(),
            scroll,
            anchor: anchor.clone(),
            max_height: self.max_height,
        });
        let popup = Popup::new(part_id(&self.id, "popup"))
            .open(open)
            .anchor(AnchorSource::Element(anchor.clone()))
            .dismiss_on(DismissOn::MENU)
            .focus(FocusPolicy::Take)
            .initial_focus(&list)
            .fallback_focus(&focus)
            .role(Role::ListBox)
            .surface(|el, _, _| el.occlude())
            .on_close(move |_, _, cx| close.close(cx))
            .content(move |ocx, window, cx| panel(&shared, ocx, window, cx));
        let root = node(self.id.clone(), Role::ComboBox)
            .aria_expanded(open)
            .when_some(self.label.clone(), |el, label| el.aria_label(label))
            .when_some(shown, |el, text| el.aria_value(text))
            .when(!self.disabled, |el| wire(el, &ctl, &focus))
            .child(anchor.track())
            .child(text)
            .children(clear)
            .child(icon)
            .child(popup);
        self.styling.root(root, &snap, themed_root, window, cx)
    }
}

fn themed_root(el: Stateful<Div>, snap: &SelectSnapshot, theme: &Theme) -> Stateful<Div> {
    focus_ring(el, theme)
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .h(theme.size.control)
        .min_w(theme.size.popup_min_width)
        .px(theme.space.md)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.color.border)
        .bg(theme.color.surface_raised)
        .text_size(theme.text.ui)
        .text_color(theme.color.text)
        .when(!snap.disabled, |el| {
            el.cursor_pointer().hover(|el| el.bg(theme.color.hover))
        })
        .when(snap.open, |el| el.border_color(theme.color.border_strong))
        .when(snap.disabled, |el| el.opacity(0.6))
}

fn themed_value(el: Stateful<Div>, _: &SelectSnapshot, _: &Theme) -> Stateful<Div> {
    el.flex_1().overflow_hidden()
}

fn themed_placeholder(el: Stateful<Div>, _: &SelectSnapshot, theme: &Theme) -> Stateful<Div> {
    el.flex_1()
        .overflow_hidden()
        .text_color(theme.color.text_muted)
}

fn themed_icon(el: Stateful<Div>, _: &SelectSnapshot, theme: &Theme) -> Stateful<Div> {
    el.flex_none().text_color(theme.color.text_muted)
}

fn themed_clear(el: Stateful<Div>, _: &SelectSnapshot, theme: &Theme) -> Stateful<Div> {
    el.flex_none()
        .px(theme.space.xs)
        .rounded(theme.radius.sm)
        .text_color(theme.color.text_muted)
        .hover(|el| el.bg(theme.color.hover))
}

fn themed_content(el: Stateful<Div>, _: &SelectSnapshot, theme: &Theme) -> Stateful<Div> {
    el.flex()
        .flex_col()
        .min_w(theme.size.popup_min_width)
        .p(theme.space.xxs)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(theme.color.border)
        .bg(theme.color.overlay)
        .shadow(theme.shadow.popup.clone())
        .text_size(theme.text.ui)
        .text_color(theme.color.text)
}

fn themed_check(el: Stateful<Div>, _: &SelectSnapshot, theme: &Theme) -> Stateful<Div> {
    el.flex_none().text_color(theme.color.accent)
}
