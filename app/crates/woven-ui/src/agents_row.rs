use std::cmp::Reverse;

use gpui::{
    Context, ElementId, FontWeight, ParentElement, SharedString, Styled, div, prelude::*, px, rgba,
};

use crate::handoff::{NEEDS_YOU, needing};
use crate::icon::{Icon, icon};
use crate::model::{AgentState, AgentSummary as Agent, Ask, Tier};
use crate::settings::{TaskDensity, TaskOrder};
use crate::thread::short_time;
use crate::tokens::{Theme, space};
use crate::view::{Morph, WovenShell};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Deny,
    Task(Tier),
}

#[derive(Debug, PartialEq)]
pub struct Row<'a> {
    pub agents: Vec<&'a Agent>,
    pub needs_you: bool,
}

pub const DONE: &str = "Done";
pub const ROW: f32 = 33.;
pub(crate) const RECENT_TASKS: usize = 3;

fn abbreviated(shown: &mut Vec<&Agent>, open: Option<&str>) {
    let mut slot = 0;
    shown.retain(|agent| {
        slot += 1;
        slot <= RECENT_TASKS
            || agent.pinned
            || agent.state != AgentState::Idle
            || open == Some(agent.id.as_ref())
    });
}

pub fn row(agents: &[Agent]) -> Option<Row<'_>> {
    ordered(agents, TaskOrder::Recent)
}

pub fn ordered(agents: &[Agent], order: TaskOrder) -> Option<Row<'_>> {
    let mut shown: Vec<&Agent> = agents.iter().collect();
    shown.sort_by_key(|agent| {
        let rank = if agent.pinned || order != TaskOrder::Created {
            agent.updated
        } else {
            agent.created
        };
        let unread = !agent.pinned && order == TaskOrder::Unread && agent.unread;
        Reverse((
            attention(agent),
            agent.pinned,
            unread,
            if agent.pinned {
                AgentState::Idle
            } else {
                agent.state
            },
            rank,
        ))
    });
    let needs_you = attention(shown.first()?);
    Some(Row {
        agents: shown,
        needs_you,
    })
}

pub fn attention(agent: &Agent) -> bool {
    match agent.state {
        AgentState::Handoff => true,
        AgentState::Waiting => agent.awaiting_reply || agent.ask.is_some(),
        AgentState::Idle | AgentState::Working => false,
    }
}

pub fn cue(agent: &Agent) -> String {
    match agent.state {
        _ if attention(agent) => NEEDS_YOU.into(),
        AgentState::Idle => DONE.into(),
        AgentState::Working | AgentState::Waiting | AgentState::Handoff => {
            agent.running.map(short_time).unwrap_or_default()
        }
    }
}

pub fn title(agent: &Agent) -> &str {
    match agent.title.is_empty() {
        true => &agent.name,
        false => &agent.title,
    }
}

pub fn needs_you(agents: &[Agent]) -> Option<String> {
    needing(agents.iter().filter(|agent| attention(agent)).count())
}

fn id_of(kind: &str, agent: &Agent) -> ElementId {
    ElementId::Name(format!("woven-{kind}-{}", agent.id).into())
}

impl WovenShell {
    pub(crate) fn agents_foot(
        &self,
        snapshot: &crate::model::Snapshot,
        theme: &'static Theme,
        morph: Morph,
        cx: &mut Context<Self>,
    ) -> Option<(gpui::Div, usize)> {
        let agents = &snapshot.agents;
        let width = crate::rail::row_width(morph.width);
        let alpha = morph.alpha();
        let rest = morph.rest();
        let mut row = ordered(agents, snapshot.task_order)?;
        let total = row.agents.len();
        if alpha > 0. && !snapshot.horizontal && !self.all_tasks {
            abbreviated(&mut row.agents, self.workspace());
        }
        let hidden = total - row.agents.len();
        let density = snapshot.task_density;
        let colored = snapshot.space_color.is_some();
        let two_lines = density == TaskDensity::Preview && alpha > 0.;
        let height = if two_lines {
            48.
        } else if density == TaskDensity::Compact {
            27.
        } else {
            ROW
        };
        let open = self.workspace().map(str::to_string);
        let entries = row.agents.into_iter().map(|agent| {
            let id = agent.id.clone();
            let amber = attention(agent);
            let lifted = amber || open.as_deref() == Some(agent.id.as_ref());
            let words = title(agent).to_string();
            let cue = cue(agent);
            let timed = agent.state != AgentState::Idle && !cue.is_empty();
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| {
                built.push(words.clone());
                if timed {
                    built.push(cue.clone());
                }
            });
            let lead = match (amber, agent.state) {
                (true, _) => div()
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .bg(rgba(theme.signal)),
                (false, _) if agent.pinned => {
                    div().flex_none().child(icon(Icon::Pin, 13., theme.ink2))
                }
                (false, _) if agent.unread => div()
                    .flex_none()
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgba(theme.ink)),
                (false, AgentState::Idle) => {
                    div().flex_none().child(icon(Icon::Check, 12., theme.ink3))
                }
                (false, _) => div()
                    .flex_none()
                    .size(px(5.5))
                    .rounded_full()
                    .bg(rgba(theme.ink3)),
            };
            let badge = (amber && rest > 0.).then(|| {
                div()
                    .absolute()
                    .right(px(1.))
                    .top(px(1.))
                    .h(px(11.))
                    .px(px(2.5))
                    .rounded(px(3.))
                    .bg(rgba(theme.signal))
                    .opacity(rest)
                    .flex()
                    .items_center()
                    .text_size(px(7.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xFFFFFFFF))
                    .child(crate::view::amber_badge(agent))
            });
            let elem_id = id_of("agent", agent);
            let probed = crate::probe::track_id(&elem_id, "Task");
            div()
                .id(elem_id)
                .relative()
                .children(probed)
                .w(px(width))
                .h(px(height))
                .role(gpui::Role::Button)
                .aria_label(format!(
                    "{words}{}, {cue}",
                    if agent.unread { ", unread" } else { "" }
                ))
                .overflow_hidden()
                .px(px(space::CELL_PAD))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(10.))
                .cursor_pointer()
                .when(lifted, |cell| {
                    cell.bg(rgba(crate::glass::selected(theme, colored)))
                })
                .when(!lifted, |cell| cell.hover(|cell| cell.bg(rgba(theme.fill))))
                .text_size(px(12.5))
                .font_weight(if lifted || agent.unread {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgba(if lifted || agent.unread {
                    theme.ink
                } else {
                    theme.ink2
                }))
                .child(
                    div()
                        .flex_none()
                        .size(px(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(lead),
                )
                .children(badge)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .opacity(alpha)
                        .child(div().truncate().child(SharedString::from(words)))
                        .when(two_lines, |block| {
                            let detail = if agent.origin.is_empty() {
                                agent.doing.to_string()
                            } else {
                                format!("{} · {}", agent.origin, agent.doing)
                            };
                            block.child(
                                div()
                                    .truncate()
                                    .line_height(px(16.))
                                    .text_size(px(11.5))
                                    .text_color(rgba(theme.ink3))
                                    .child(detail),
                            )
                        }),
                )
                .when(timed, |cell| {
                    cell.child(
                        div()
                            .flex_none()
                            .opacity(alpha)
                            .text_size(px(11.))
                            .font_weight(if amber {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(if amber { theme.signal } else { theme.ink3 }))
                            .child(SharedString::from(cue)),
                    )
                })
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    self.menu_opener(crate::view::MenuTarget::Task(id.clone()), cx),
                )
                .on_click(cx.listener(move |shell, _, _, cx| shell.agent_pressed(&id, cx)))
        });
        Some((
            div()
                .flex_none()
                .mt(px(space::FOOT))
                .flex()
                .flex_col()
                .gap(px(space::LIST_GAP))
                .children(entries),
            hidden,
        ))
    }
}

pub fn asked(name: &str, ask: &Ask) -> String {
    format!("{name} needs {}", ask.lift.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, state: AgentState) -> Agent {
        Agent::new(id, id, state)
    }

    #[test]
    fn finished_threads_stay_listed_and_the_row_needs_an_agent() {
        assert_eq!(row(&[]), None);
        let agents = vec![
            agent("claude", AgentState::Idle),
            agent("codex", AgentState::Working),
        ];
        let shown = row(&agents).expect("finished and working threads both list");
        let ids: Vec<&str> = shown.agents.iter().map(|agent| agent.id.as_ref()).collect();
        assert_eq!(ids, ["codex", "claude"], "work comes before what's done");
        assert!(!shown.needs_you);
    }

    #[test]
    fn whatever_needs_you_leads_then_work_then_done() {
        let asking = Agent {
            ask: Some(Ask {
                line: "Post the comment".into(),
                lift: Tier::Full,
            }),
            ..agent("b", AgentState::Waiting)
        };
        let agents = [
            agent("a", AgentState::Working),
            asking,
            agent("c", AgentState::Handoff),
            agent("e", AgentState::Idle),
            agent("f", AgentState::Waiting),
        ];
        let shown = row(&agents).unwrap();
        let ids: Vec<&str> = shown.agents.iter().map(|agent| agent.id.as_ref()).collect();
        assert_eq!(ids, ["c", "b", "f", "a", "e"]);
        assert!(shown.needs_you);
    }

    #[test]
    fn pinned_tasks_stay_in_activity_order_and_others_can_sort_by_creation_or_unread() {
        let base = std::time::UNIX_EPOCH;
        let tasks = [
            ("a", false, false, 10, 20),
            ("b", false, true, 5, 50),
            ("c", true, false, 3, 80),
            ("d", true, true, 4, 60),
        ]
        .map(|(id, pinned, unread, c, u)| Agent {
            pinned,
            unread,
            created: Some(base + std::time::Duration::from_secs(c)),
            updated: Some(base + std::time::Duration::from_secs(u)),
            ..agent(id, AgentState::Idle)
        });
        let show = |order| {
            ordered(&tasks, order)
                .unwrap()
                .agents
                .into_iter()
                .map(|t| t.id.as_ref())
                .collect::<Vec<_>>()
        };
        assert_eq!(show(TaskOrder::Recent), ["c", "d", "b", "a"]);
        assert_eq!(show(TaskOrder::Created), ["c", "d", "a", "b"]);
        assert_eq!(show(TaskOrder::Unread), ["c", "d", "b", "a"]);
    }

    #[test]
    fn abbreviated_list_protects_active_and_selected_work() {
        let mut tasks = ["a", "b", "c", "old", "open", "pin", "ask", "busy"]
            .map(|id| agent(id, AgentState::Idle));
        tasks[5].pinned = true;
        tasks[6].state = AgentState::Waiting;
        tasks[6].awaiting_reply = true;
        tasks[7].state = AgentState::Working;
        let mut shown = tasks.iter().collect();
        abbreviated(&mut shown, Some("open"));
        assert_eq!(
            shown.iter().map(|a| a.id.as_ref()).collect::<Vec<_>>(),
            ["a", "b", "c", "open", "pin", "ask", "busy"]
        );
        assert_eq!(cue(&tasks[6]), "Needs you");
    }

    #[test]
    fn each_row_says_its_time_done_or_needs_you() {
        let asking = Agent {
            ask: Some(Ask {
                line: "Sending a message as you isn't part of Guard.".into(),
                lift: Tier::Full,
            }),
            ..agent("a", AgentState::Waiting)
        };
        assert_eq!(cue(&asking), "Needs you");
        assert_eq!(cue(&agent("a", AgentState::Handoff)), "Needs you");
        assert_eq!(cue(&agent("a", AgentState::Idle)), "Done");
        let running = Agent {
            running: Some(14),
            ..agent("a", AgentState::Working)
        };
        assert_eq!(cue(&running), "14s");
        assert_eq!(cue(&agent("a", AgentState::Working)), "");
        let titled = Agent {
            title: "Verify Depot CI".into(),
            ..agent("a", AgentState::Working)
        };
        assert_eq!(title(&titled), "Verify Depot CI");
        assert_eq!(title(&agent("Claude", AgentState::Working)), "Claude");
        assert_eq!(
            asked("Claude", asking.ask.as_ref().unwrap()),
            "Claude needs Full access"
        );
    }

    #[test]
    fn only_a_guard_ask_or_a_handover_needs_you_in_amber() {
        let asking = Agent {
            ask: Some(Ask {
                line: "Post the comment “Ship it” on pull request 4792.".into(),
                lift: Tier::Full,
            }),
            ..agent("a", AgentState::Waiting)
        };
        assert!(attention(&asking));
        assert!(attention(&agent("b", AgentState::Handoff)));
        assert!(!attention(&agent("c", AgentState::Waiting)));
        assert!(!attention(&agent("d", AgentState::Working)));
        let agents = [asking, agent("d", AgentState::Working)];
        assert_eq!(needs_you(&agents).as_deref(), Some("1 needs you"));
        assert_eq!(needs_you(&agents[1..]), None);
    }
}
