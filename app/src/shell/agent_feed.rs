use gpui::{App, Context, Entity, SharedString, WeakEntity};

use super::Shell;
use crate::agents::task::ArchivedTask;

pub fn send_agents(
    archived: Vec<ArchivedTask>,
    waiting: Vec<u64>,
    shells: &[WeakEntity<Shell>],
    cx: &mut App,
) {
    let shells: Vec<Entity<Shell>> = shells.iter().filter_map(WeakEntity::upgrade).collect();
    for shell in shells {
        let expired = shell.read(cx).expired_pointer(cx);
        shell.update(cx, |shell, cx| {
            if let Some(tab) = expired {
                shell.clear_agent_pointer(tab, cx);
            }
            shell.set_archived_tasks(archived.clone(), cx);
            shell.set_waiting_homes(waiting.clone(), cx);
        });
    }
}

pub fn send_past_stand_ins(
    titles: &[(String, SharedString)],
    shells: &[WeakEntity<Shell>],
    cx: &mut App,
) {
    for shell in shells.iter().filter_map(WeakEntity::upgrade) {
        shell.update(cx, |shell, cx| {
            shell.set_past_stand_ins(titles.to_vec(), cx)
        });
    }
}

impl Shell {
    pub(super) fn set_waiting_homes(&mut self, mut homes: Vec<u64>, cx: &mut Context<Self>) {
        if self.one_space() {
            homes.clear();
        }
        if homes == self.waiting_homes {
            return;
        }
        self.waiting_homes = homes;
        cx.notify();
    }
}
