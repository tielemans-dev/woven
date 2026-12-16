mod address;
use super::*;
use crate::{
    agents::{TabControl, task::Conversation},
    shell::Browser,
    tokens::radius,
    woven2_settings::panels::{line, note},
};
use gpui::{Bounds, Pixels, Point, Size, Window, point, rgba, size};
use std::{cell::Cell, rc::Rc};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) struct Preview {
    owner: u64,
    control: TabControl,
    hover: bool,
    edit: Option<address::Edit>,
    tile: Rc<Tile>,
    _visibility: Subscription,
}

struct Tile {
    browser: Rc<dyn Browser>,
    shown: Rc<Cell<Option<(u64, Bounds<Pixels>)>>>,
    tab: u64,
    active: Cell<bool>,
    refused: Cell<bool>,
    placed: Cell<Option<Bounds<Pixels>>>,
}

impl Tile {
    fn hide(&self) {
        if self.placed.take().is_some() {
            if self.shown.get().is_some_and(|(id, _)| id == self.tab) {
                self.shown.set(None);
            }
            self.browser.end_task_tile(self.tab);
            log!("browser: task preview {} paused", self.tab);
        }
    }

    fn place(&self, area: Bounds<Pixels>, offset: Point<Pixels>, window: &Window) -> bool {
        let mask = window.content_mask().bounds;
        let inside = area.left() >= mask.left()
            && area.right() <= mask.right()
            && area.top() >= mask.top()
            && area.bottom() <= mask.bottom();
        if !self.active.get()
            || !window.is_visible()
            || !inside
            || area.size.width < px(100.)
            || area.size.height < px(60.)
        {
            let was_live = self.placed.get().is_some();
            self.hide();
            return was_live;
        }
        let in_shell = Bounds::new(area.origin + offset, area.size);
        if self.placed.get() == Some(area) {
            self.shown.set(Some((self.tab, in_shell)));
            return false;
        }
        if self.refused.get() {
            return false;
        }
        if !self
            .browser
            .show_task_tile(self.tab, area, radius::CONTROL, window)
        {
            self.hide();
            self.refused.set(true);
            log!("browser: task preview {} unavailable", self.tab);
            return true;
        }
        self.shown.set(Some((self.tab, in_shell)));
        if self.placed.replace(Some(area)).is_none() {
            log!("browser: task preview {} live", self.tab);
            return true;
        }
        false
    }
}

fn preview_size(page: Size<Pixels>, width: f32, height: f32) -> Size<Pixels> {
    let width = width.clamp(1., 410.);
    let height = (height * 0.32).clamp(96., 240.);
    let ratio = f32::from(page.width).max(1.) / f32::from(page.height).max(1.);
    size(
        px(width.min(height * ratio).round()),
        px(height.min(width / ratio).round()),
    )
}

impl Composer {
    pub(super) fn end_preview(&mut self, cx: &mut App) {
        let Some(preview) = self.preview.take() else {
            return;
        };
        preview.tile.active.set(false);
        preview.tile.hide();
        let control = preview.control;
        let owner = self.owner.clone();
        let tab = control.tab;
        cx.defer(move |cx| _ = owner.update(cx, |shell, cx| shell.clear_agent_pointer(tab, cx)));
        if let Some(a) = agents::global(cx) {
            a.update(cx, |agents, _| {
                agents.end_preview(control.agent(), control.tab, preview.owner)
            });
        }
    }

    pub(super) fn check_preview(
        &mut self,
        live: Option<&Conversation>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.preview.as_ref() else {
            return;
        };
        let tab = view.control.tab;
        let valid = self.active
            && !self.side_open()
            && !self.small()
            && self.menu.is_none()
            && self.review.draft.is_none()
            && window.is_visible()
            && self.space(cx) == Some(view.control.home())
            && self.agent.as_deref() == Some(view.control.agent())
            && agents::global(cx).is_some_and(|a| {
                let agents = a.read(cx);
                live.and_then(|conversation| agents.current_task_tab(conversation)) == Some(tab)
                    && agents.preview_current(&view.control, view.owner, cx)
            });
        if !valid {
            if view.edit.is_some() && self.active && self.menu.is_none() {
                self.notice = Some("The task page changed. The address edit was cancelled.".into());
                self.focus = true;
            }
            if self.menu.is_none() && window.is_visible() && self.active {
                self.changed_preview = Some(tab);
            }
            log!("browser: task preview {tab} suspended");
            self.end_preview(cx);
        }
    }

    fn start_preview(
        &mut self,
        control: &TabControl,
        hover: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview.is_some()
            || self.side_open()
            || !self.active
            || self.small()
            || self.menu.is_some()
            || !window.is_visible()
            || self.space(cx) != Some(control.home())
            || self.agent.as_deref() != Some(control.agent())
        {
            return;
        }
        let Some(shell) = self.owner.upgrade() else {
            return;
        };
        let Some(a) = agents::global(cx) else { return };
        if shell.read(cx).task_tile.get().is_some() {
            return;
        }
        let owner = cx.entity_id().as_u64();
        let shell = shell.read(cx);
        let tile = Rc::new(Tile {
            browser: shell.browser.clone(),
            shown: shell.task_tile.clone(),
            tab: control.tab,
            active: Cell::new(true),
            refused: Cell::new(false),
            placed: Cell::new(None),
        });
        let live = tile.clone();
        let stop = move || {
            live.active.set(false);
            live.hide();
        };
        if !a.update(cx, |agents, cx| {
            agents.show_preview(control, owner, stop, cx)
        }) {
            if !hover {
                self.notice = Some("The preview is unavailable or open in another window.".into());
                cx.notify();
            }
            return;
        }
        let visibility = cx.observe_window_visibility(window, |me, visible, _, cx| {
            if !visible.is_visible() {
                me.end_preview(cx);
                cx.notify();
            }
        });
        self.changed_preview = None;
        self.preview = Some(Preview {
            owner,
            control: control.clone(),
            hover,
            edit: None,
            tile,
            _visibility: visibility,
        });
        cx.notify();
    }

    pub(super) fn preview_row(
        &self,
        control: TabControl,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tab = control.tab;
        let shell = self.owner.upgrade();
        let muted = shell
            .as_ref()
            .and_then(|shell| shell.read(cx).tabs.get(&tab).map(|tab| tab.page.muted));
        let allowed = self.menu.is_none()
            && !self.side_open()
            && agents::global(cx).is_some_and(|a| a.read(cx).preview_allowed(&control, cx));
        let can_preview = allowed
            && shell
                .as_ref()
                .is_some_and(|s| s.read(cx).browser.supports_task_tiles());
        let preview = self.preview.as_ref().filter(|view| view.control.tab == tab);
        let live = preview.is_some_and(|view| view.tile.placed.get().is_some());
        let state = if self.menu.is_some() || self.side_open() {
            "Preview paused"
        } else if !allowed {
            "Preview blocked"
        } else if live {
            "Live"
        } else if preview.is_some_and(|view| view.tile.refused.get()) {
            "Preview unavailable"
        } else if preview.is_some() {
            "Preview paused"
        } else if self.changed_preview == Some(tab) {
            "Page changed · Preview paused"
        } else {
            "Current tab"
        };
        let site = control.origin.clone().unwrap_or_default();
        let label = format!("{state} · {site}");
        let mut container = div()
            .id("ask-task-page")
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .w_full()
            .max_w(px(768.))
            .gap(px(5.))
            .pb(px(8.))
            .children(woven_ui::probe::track("ask-task-page", label.clone()));
        if allowed && let Some(edit) = preview.and_then(|view| view.edit.as_ref()) {
            return container
                .child(self.address_row(edit, t, cx))
                .into_any_element();
        }
        if can_preview {
            let shown = control.clone();
            container = container.on_hover(cx.listener(move |me, over: &bool, window, cx| {
                if !*over
                    && me
                        .preview
                        .as_ref()
                        .is_some_and(|v| v.hover && v.control.tab == shown.tab)
                {
                    me.end_preview(cx);
                    cx.notify();
                } else if *over && me.preview.is_none() {
                    me.start_preview(&shown, true, window, cx);
                }
            }));
            if let Some(view) = preview.filter(|view| !view.tile.refused.get()) {
                let tile = view.tile.clone();
                let editor = cx.weak_entity();
                let Some(shell) = shell.as_ref() else {
                    return container.into_any_element();
                };
                let shell = shell.read(cx);
                let mut offset = Point::default();
                let available = if self.full() {
                    offset = point(px(shell.card_left()), px(shell.toolbar_height()));
                    f32::from(shell.viewport.width - offset.x) - 48.
                } else {
                    shell.ask_width(f32::from(shell.viewport.width) - shell.card_left()) - 32.
                };
                let frame = preview_size(
                    shell.agent_page_size(),
                    available,
                    f32::from(shell.viewport.height),
                );
                let picture = div()
                    .id("ask-task-preview")
                    .relative()
                    .w_full()
                    .max_w(frame.width)
                    .h(frame.height)
                    .flex_none()
                    .rounded(px(radius::CONTROL))
                    .overflow_hidden()
                    .bg(rgba(t.lift))
                    .children(woven_ui::probe::track("ask-task-preview", state))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, cx| {
                                if tile.place(bounds, offset, window) {
                                    cx.defer(move |cx| _ = editor.update(cx, |_, cx| cx.notify()));
                                }
                            },
                        )
                        .size_full(),
                    );
                container = container.child(picture);
            }
        }
        let mut actions = line().w_full().flex_wrap();
        if can_preview {
            let shown = control.clone();
            let caption = match preview {
                Some(view) if view.hover => "Keep open",
                Some(_) => "Hide preview",
                None => "Preview",
            };
            actions = actions.child(button("ask-preview", t, caption, Weight::Quiet).on_press(
                cx.listener(move |me, _, window, cx| {
                    if let Some(view) = me.preview.as_mut() {
                        if view.control.tab != shown.tab {
                            return;
                        }
                        if view.hover {
                            view.hover = false;
                        } else {
                            me.end_preview(cx);
                        }
                        cx.notify();
                    } else {
                        me.start_preview(&shown, false, window, cx);
                    }
                }),
            ));
        }
        if allowed {
            actions = self.address_actions(actions, &control, t, cx);
        }
        if let Some(muted) = muted {
            let target = control.clone();
            actions = actions.child(
                button(
                    "ask-page-mute",
                    t,
                    if muted { "Unmute" } else { "Mute" },
                    Weight::Plain,
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    if !me.active
                        || me.agent.as_deref() != Some(target.agent())
                        || me.space(cx) != Some(target.home())
                    {
                        return;
                    }
                    if let Some(a) = agents::global(cx)
                        && a.update(cx, |a, cx| a.mute_task_tab(&target, !muted, cx))
                    {
                        cx.notify();
                    }
                })),
            );
        }
        actions = actions.child(
            button("ask-take-tab", t, "Take over", Weight::Plain)
                .on_press(cx.listener(move |me, _, _, cx| me.control(&control, true, cx))),
        );
        container
            .child(note(t, label).w_full().truncate())
            .child(actions)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_axes_fit_even_on_a_narrow_task_panel() {
        for (w, h) in [(712., 760.), (1580., 690.), (520., 930.)] {
            for available in [230., 380., 668.] {
                let frame = preview_size(size(px(w), px(h)), available, 760.);
                let (x, y) = (f32::from(frame.width), f32::from(frame.height));
                assert!(x <= available.min(410.) && y <= 240.);
                assert!((x * h / w - y).abs() <= 1.);
            }
        }
    }
}
