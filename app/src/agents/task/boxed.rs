use std::path::Path;
use std::sync::Arc;

use gpui::Context;

use crate::agents::Agents;
use crate::agents::access::ACCESS_ACTION;
use crate::agents::lines::Happened;
use crate::agents::runner::Cli;
#[cfg(test)]
use crate::agents::wall::WallRefused;
use crate::agents::wall::leftovers::{SweepFailed, Swept};
use crate::agents::wall::{self, Runs, Wall, WallFor};

#[cfg(test)]
pub type PutUp = std::rc::Rc<dyn Fn(&WallFor) -> Result<Wall, WallRefused>>;

pub const LEFT_RUNNING_LOGGED: &str = "Couldn't end everything it started";

pub fn ended_left_logged(count: usize) -> String {
    match count {
        1 => "Ended 1 process left running".into(),
        count => format!("Ended {count} processes left running"),
    }
}

impl Agents {
    pub(super) fn listed_runs(&self, cli: Cli) -> Runs {
        #[cfg(test)]
        return self.runs(cli);
        #[cfg(not(test))]
        wall::runs(cli, *self.tasks.box_available.get_or_init(wall::available))
    }

    pub(crate) fn refresh_runner_access(&mut self) {
        #[cfg(not(test))]
        self.tasks.box_available.take();
    }

    pub(in crate::agents) fn runs(&self, cli: Cli) -> Runs {
        #[cfg(test)]
        return wall::runs(
            cli,
            (self.tasks.box_available).unwrap_or(Err(wall::Unavailable::NoSandbox)),
        );
        #[cfg(not(test))]
        wall::runs(cli, wall::available())
    }

    pub(super) fn box_for(
        &self,
        agent: &str,
        run: &str,
        task_dir: &Path,
        keeps: bool,
    ) -> Result<Option<Arc<Wall>>, ()> {
        let cli = self.task(agent).and_then(|task| task.cli()).ok_or(())?;
        match self.runs(cli) {
            Runs::Unboxed => return self.command_allowed(cli).then_some(None).ok_or(()),
            Runs::Not => {
                log!(
                    "browser: {run} couldn't start {}: no box on this system",
                    cli.id()
                );
                return Err(());
            }
            Runs::Boxed => {}
        }
        let dir = self.tasks_dir();
        if (std::fs::create_dir_all(task_dir).and_then(|()| std::fs::create_dir_all(&dir))).is_err()
        {
            log!(
                "browser: {run} couldn't start {}: its folder couldn't be made",
                cli.id()
            );
            return Err(());
        }
        let config = dir.join(format!("{run}.json"));
        let places = dir.join(wall::leftovers::ROOT);
        let found = self.tasks.found.get(&cli);
        let program = (found.and_then(|found| found.program.clone())).unwrap_or_default();
        let (cli_home, claude_config) = wall::cli_home(cli);
        let bridge = wall::bridge().unwrap_or_default();
        let home = crate::agents::clients::home();
        let data = dir.parent().unwrap_or(&dir);
        let wall = WallFor {
            cli,
            task_dir,
            config: &config,
            program: &program,
            home: &home,
            data,
            socket: &self.socket,
            bridge: Some(&bridge),
            places: &places,
            cli_home: &cli_home,
            claude_config: claude_config.as_deref(),
            keeps,
            sign_in: false,
        };
        #[cfg(test)]
        let put = match &self.tasks.wall {
            Some(put_up) => put_up(&wall),
            None => wall::put_up(&wall),
        };
        #[cfg(not(test))]
        let put = wall::put_up(&wall);
        match put {
            Ok(wall) => Ok(Some(Arc::new(wall))),
            Err(why) => {
                log!("browser: {run} couldn't start {}: {why:?}", cli.id());
                Err(())
            }
        }
    }

    pub(in crate::agents) fn swept(
        &mut self,
        key: &str,
        run: u32,
        answer: Result<Swept, SweepFailed>,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.task_mut(key) else {
            return;
        };
        let Some(at) = (task.ran_boxed.iter()).position(|(boxed, _)| *boxed == run) else {
            return;
        };
        let (_, place) = task.ran_boxed.swap_remove(at);
        if answer.is_ok() {
            return;
        }
        self.note_on(key, 0, ACCESS_ACTION, "", LEFT_RUNNING_LOGGED, "");
        let (Some(place), Some(root)) = (place, self.kept_root()) else {
            return cx.notify();
        };
        if let Some(record) = self.tasks.kept.of_mut(key) {
            record.left.push(place);
            self.tasks.kept.write(&root);
        }
        cx.notify();
    }

    pub(in crate::agents) fn came_clean(
        &mut self,
        clean: Vec<(String, usize)>,
        cx: &mut Context<Self>,
    ) {
        self.tasks.came_clean.extend(clean);
        if !self.tasks.kept_taken {
            return;
        }
        let mut changed = false;
        for (place, ended) in std::mem::take(&mut self.tasks.came_clean) {
            let Some(task) = self.tasks.kept.came_clean(&place) else {
                continue;
            };
            changed = true;
            let Some(task) = task.filter(|_| ended > 0) else {
                continue;
            };
            self.place_in(&task, Happened::EndedLeft);
            self.note_on(&task, 0, ACCESS_ACTION, "", &ended_left_logged(ended), "");
        }
        if !changed {
            return;
        }
        if let Some(root) = self.kept_root() {
            self.tasks.kept.write(&root);
        }
        cx.notify();
    }
}
