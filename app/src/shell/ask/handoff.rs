use super::*;
use crate::{
    agents::{Step, TabControl, task::Conversation},
    woven2_settings::panels::{line, note, panel, theme, title},
};
use gpui::{Window, rgba};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

const CHANGED: &str = "The page or task changed. Open the task again.";

pub(super) struct Pane {
    owner: WeakEntity<Shell>,
    agent: String,
    home: u64,
    profile: u64,
    pub(super) tab: u64,
    previous: u64,
    confirmation: Option<TabControl>,
    error: Option<&'static str>,
}

impl Shell {
    pub fn show_private_tab(&mut self, control: TabControl, cx: &mut Context<Self>) {
        let Some(profile) = self.ask_profile() else {
            return;
        };
        if self.space != control.home() || !control.protected() {
            return;
        }
        self.put_away_ask(cx);
        if self.side_panel.is_some() {
            self.browser.close_side_panel(cx);
        }
        let owner = cx.weak_entity();
        let tab = control.tab;
        let home = self.space;
        let previous = self.selected;
        let pane = cx.new(|cx| {
            if let Some(agents) = agents::global(cx) {
                cx.observe(&agents, |_, _, cx| cx.notify()).detach();
            }
            Pane {
                owner,
                agent: control.agent().to_owned(),
                home,
                profile,
                tab,
                previous,
                confirmation: None,
                error: None,
            }
        });
        self.desktop.ask.control = Some(pane);
        self.update_menus(cx);
        self.browser.select(tab, cx);
        self.lay_out_page(cx);
        self.browser.focus_page(cx);
        cx.notify();
    }

    pub(in crate::shell) fn leave_private_tab(&mut self, next: u64, cx: &mut Context<Self>) {
        let Some(pane) = &self.desktop.ask.control else {
            return;
        };
        let view = pane.read(cx);
        if view.tab == next {
            return;
        }
        if self.task_core != 0
            && next != 0
            && self.space == view.home
            && self.ask_profile() == Some(view.profile)
        {
            let owner = cx.weak_entity();
            let id = pane.entity_id();
            let agent = view.agent.clone();
            let home = view.home;
            cx.defer(move |cx| {
                let held = agents::global(cx)
                    .and_then(|a| a.read(cx).private_tab(&agent, home, Some(next), cx))
                    .filter(TabControl::protected);
                _ = owner.update(cx, |shell, cx| {
                    let Some(open) = shell
                        .desktop
                        .ask
                        .control
                        .as_ref()
                        .filter(|p| p.entity_id() == id)
                    else {
                        return;
                    };
                    if shell.browser.shown_now() != next {
                        return;
                    }
                    if held.is_some()
                        && shell.space == home
                        && shell.ask_profile() == Some(open.read(cx).profile)
                    {
                        open.update(cx, |pane, cx| {
                            pane.tab = next;
                            pane.confirmation = None;
                            pane.error = None;
                            cx.notify();
                        });
                        cx.notify();
                    } else {
                        shell.detach_private_controls(cx);
                    }
                });
            });
            return;
        }
        self.detach_private_controls(cx);
    }

    pub(in crate::shell) fn detach_private_controls(&mut self, cx: &mut Context<Self>) {
        if self.desktop.ask.control.take().is_none() {
            return;
        }
        self.desktop.ask.drag = None;
        self.lay_out_page(cx);
        self.update_menus(cx);
        cx.notify();
    }

    pub(in crate::shell) fn end_private_step(
        &mut self,
        resume: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane) = self.desktop.ask.control.as_ref() else {
            return false;
        };
        self.hide_controls(pane.entity_id(), resume, cx);
        true
    }

    fn hide_controls(&mut self, pane: gpui::EntityId, resume: bool, cx: &mut Context<Self>) {
        let Some(open) = self
            .desktop
            .ask
            .control
            .as_ref()
            .filter(|p| p.entity_id() == pane)
        else {
            return;
        };
        let view = open.read(cx);
        let (tab, previous, home, profile, agent) = (
            view.tab,
            view.previous,
            view.home,
            view.profile,
            view.agent.clone(),
        );
        self.desktop.ask.control = None;
        self.desktop.ask.drag = None;
        self.update_menus(cx);
        let same = self.space == home && self.ask_profile() == Some(profile);
        if same && self.browser.shown_now() == tab {
            if previous != 0
                && (self.pinned().contains(&previous)
                    || self.today().contains(&previous)
                    || self.favorites().contains(&previous))
            {
                self.browser.select(previous, cx);
            } else {
                self.browser.show_space(home, cx);
            }
        }
        self.lay_out_page(cx);
        self.browser.focus_page(cx);
        cx.notify();
        if same && resume {
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                _ = owner.update(cx, |shell, cx| {
                    if shell.space == home && shell.ask_profile() == Some(profile) {
                        shell.resume_thread(&agent, cx);
                    }
                })
            });
        }
    }
}

impl Pane {
    fn current(&self, cx: &Context<Self>) -> Option<TabControl> {
        let shell = self.owner.upgrade()?;
        let owner = shell.read(cx);
        if owner.desktop.ask.control.as_ref().map(Entity::entity_id) != Some(cx.entity_id())
            || owner.ask_profile() != Some(self.profile)
            || owner.space != self.home
            || owner.browser.shown_now() != self.tab
        {
            return None;
        }
        agents::global(cx)?
            .read(cx)
            .private_tab(&self.agent, self.home, Some(self.tab), cx)
            .filter(TabControl::protected)
    }

    fn back(&self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        let owner = self.owner.clone();
        cx.defer(move |cx| _ = owner.update(cx, |shell, cx| shell.hide_controls(id, true, cx)));
    }

    fn popup(&mut self, control: &TabControl, cx: &mut Context<Self>) {
        if self.current(cx).as_ref() != Some(control) {
            self.error = Some(CHANGED);
            cx.notify();
            return;
        }
        let Some(a) = agents::global(cx) else {
            return;
        };
        if let Some(child) = control.child {
            let Some(other) = a
                .read(cx)
                .private_tab(&self.agent, self.home, Some(child), cx)
            else {
                return;
            };
            if !other.popup || !other.protected() {
                return;
            }
            _ = self
                .owner
                .update(cx, |shell, cx| shell.browser.select(child, cx));
        } else if let Err(e) = a.update(cx, |a, cx| a.close_popup(control, self.home, cx)) {
            self.error = Some(e);
            cx.notify();
        }
    }

    fn answer(&mut self, control: &TabControl, give_back: bool, cx: &mut Context<Self>) {
        let ready = self.current(cx);
        let result = if ready.as_ref() == Some(control)
            && let Some(a) = agents::global(cx)
        {
            if give_back && control.inactive {
                if self.confirmation.as_ref() != Some(control) {
                    self.confirmation = Some(control.clone());
                    self.error = None;
                    cx.notify();
                    return;
                }
                self.confirmation = None;
                a.update(cx, |a, cx| a.allow_when_resumed(control, self.home, cx))
            } else {
                a.update(cx, |a, cx| a.resolve_tab(control, self.home, give_back, cx))
            }
        } else {
            Err(CHANGED)
        };
        match result {
            Ok(()) => self.back(cx),
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }
}

fn label(control: &TabControl) -> String {
    control
        .origin
        .clone()
        .unwrap_or_else(|| "Private browser step".into())
}

fn purpose(control: &TabControl) -> &'static str {
    if !control.waiting {
        return "This tab stays under your control.";
    }
    match control.step {
        Step::SignIn => "Sign in directly on the site.",
        Step::Files { .. } => "Choose the requested files on the site.",
        Step::Back => "Your task is asking for this tab back.",
        Step::HandOff => "Complete the private step directly on the site.",
    }
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let root = div()
            .id("handoff-pane")
            .relative()
            .children(woven_ui::probe::track("handoff-pane", "Private step"))
            .flex()
            .flex_col()
            .size_full()
            .p(px(15.))
            .gap(px(14.))
            .bg(rgba(t.page))
            .border_l_1()
            .border_color(rgba(t.hair))
            .text_color(rgba(t.ink))
            .overflow_y_scroll()
            .child(
                line().child(title("You have control")).child(
                    button("handoff-back", t, "Back to task", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.back(cx))),
                ),
            );
        let Some(control) = self.current(cx) else {
            return root.child(note(t, CHANGED)).into_any_element();
        };
        if self.confirmation.as_ref() != Some(&control) {
            self.confirmation = None;
        }
        let confirming = self.confirmation.is_some();
        let action = if confirming {
            "Allow on resume"
        } else if control.inactive {
            "Give back…"
        } else {
            "Give back"
        };
        let decline = control.clone();
        let returned = control.clone();
        let popup = control.clone();
        let address = label(&control);
        let changed = control
            .started
            .as_ref()
            .filter(|url| Some(*url) != control.origin.as_ref())
            .cloned();
        root.child(panel(t)
            .child(note(t,purpose(&control)))
            .when_some(changed,|el,old|el.child(note(t,format!("The site changed from {old}. Check the new address before you continue."))))
            .child(div().relative().children(woven_ui::probe::track("handoff-address",address.clone())).child(address))
            .child(note(t,if control.popup {"The task can’t read or use this tab."}else if control.inactive {"This task is no longer running. Keep the tab private or decide what happens if the task resumes."}else{"The task cannot use this tab while you have control. Giving it back lets the task read and use the current page."}))
            .when(confirming,|el|el.child(div().child("Allow this task to read and use the page when it resumes?")))
            .when_some(control.blocked,|el,reason|el.child(note(t,reason)))
            .when_some(self.error,|el,err|el.child(note(t,err)))
            .child(line().flex_wrap()
                .when(control.popup || control.child.is_some(),|el|el.child(button("handoff-popup",t,if popup.child.is_some(){"Open private tab"}else{"Close this tab"},Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|me.popup(&popup,cx)))))
                .when(confirming,|el|el.child(button("handoff-cancel",t,"Keep private",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.confirmation=None;cx.notify();}))))
                .when(!control.popup,|el|el.child(button(if confirming{"handoff-confirm"}else{"handoff-return"},t,action,Weight::Quiet).disabled(control.blocked.is_some()).on_press(cx.listener(move|me,_,_,cx|me.answer(&returned,true,cx)))))
                .when(control.waiting,|el|el.child(button("handoff-decline",t,"Decline",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|me.answer(&decline,false,cx)))))))
            .child(note(t,"Back to task keeps the page private."))
            .into_any_element()
    }
}

impl Composer {
    pub(super) fn control(&mut self, control: &TabControl, take: bool, cx: &mut Context<Self>) {
        if !self.active || self.agent.as_deref() != Some(control.agent()) {
            return;
        }
        let Some(home) = self.space(cx) else {
            return;
        };
        let Some(a) = agents::global(cx) else {
            return;
        };
        self.end_preview(cx);
        if !take {
            self.notice = a
                .update(cx, |a, cx| a.resolve_tab(control, home, false, cx))
                .err()
                .map(Into::into);
            cx.notify();
            return;
        }
        match a.update(cx, |a, cx| a.take_tab(control, home, cx)) {
            Err(e) => {
                self.notice = Some(e.into());
                cx.notify();
            }
            Ok(held) => self.open_controlled_tab(held, None, cx),
        }
    }

    pub(super) fn open_controlled_tab(
        &mut self,
        held: TabControl,
        destination: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let owner = self.owner.clone();
        let home = held.home();
        self.notice = None;
        self.close(cx);
        cx.defer(move |cx| {
            let current = agents::global(cx)
                .and_then(|a| {
                    a.read(cx)
                        .private_tab(held.agent(), home, Some(held.tab), cx)
                })
                .filter(|current| current.same_hold(&held));
            let Some(current) = current else {
                return;
            };
            _ = owner.update(cx, |shell, cx| {
                let ready = current == held && shell.space == home && shell.ask_profile().is_some();
                shell.show_private_tab(current, cx);
                if ready
                    && let Some(url) = destination
                    && shell.desktop.ask.private_step(cx) == Some(held.tab)
                {
                    shell.browser.follow(held.tab, &url, cx);
                }
            });
        });
    }

    pub(super) fn tab_control(
        &self,
        convo: &Conversation,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if self.private() || !self.active {
            return None;
        }
        let home = self.space(cx)?;
        let a = agents::global(cx)?;
        let agents = a.read(cx);
        let held = agents.private_tab(&convo.agent, home, None, cx);
        if let Some(control) = held {
            let decline = control.clone();
            return Some(
                div()
                    .w_full()
                    .max_w(px(768.))
                    .flex_none()
                    .pb(px(10.))
                    .child(
                        panel(t)
                            .child(
                                line()
                                    .child(title(if control.waiting {
                                        "Your turn"
                                    } else {
                                        "Private tab"
                                    }))
                                    .child(
                                        button(
                                            "ask-handoff",
                                            t,
                                            if self.small() {
                                                "Open in browser"
                                            } else {
                                                "Open tab"
                                            },
                                            Weight::Quiet,
                                        )
                                        .on_press(
                                            cx.listener(move |me, _, _, cx| {
                                                me.control(&control, true, cx)
                                            }),
                                        ),
                                    )
                                    .when(decline.waiting, |el| {
                                        let decision = decline.clone();
                                        el.child(
                                            button("ask-decline", t, "Decline", Weight::Plain)
                                                .on_press(cx.listener(move |me, _, _, cx| {
                                                    me.control(&decision, false, cx)
                                                })),
                                        )
                                    }),
                            )
                            .child(note(
                                t,
                                format!(
                                    "{} · {} · Preview hidden for privacy",
                                    label(&decline),
                                    purpose(&decline)
                                ),
                            )),
                    )
                    .into_any_element(),
            );
        }
        if self.small() {
            return None;
        }
        let tab = agents.current_task_tab(convo)?;
        let control = agents.private_tab(&convo.agent, home, Some(tab), cx)?;
        Some(self.preview_row(control, t, cx))
    }
}
