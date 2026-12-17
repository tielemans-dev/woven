use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext, Context, RenderImage, SharedString};

use super::ilo::{IloKind, IloLine};
use super::{Card, KEPT, Line, State, Task, Who, finding, last_tab, seconds};
use crate::agents::Agents;
use crate::agents::helpers::Helpers;
use crate::agents::kept::cards::{self, Picture};
use crate::agents::kept::{self, Keep, Nowhere};
use crate::agents::runner::Cli;
use crate::agents::tier::Tier;
use crate::tokens::shell::composer::CARDS;

const IN_FIELD: usize = usize::MAX;
const KEPT_HERE: usize = usize::MAX - 1;
const RESUMED: usize = usize::MAX - 2;

pub enum CameLog {
    Asked,
    Read(Vec<kept::log::Record>),
}

pub enum CardTile {
    Taken(u64, Option<Arc<RenderImage>>),
    Written(u64),
}

impl Agents {
    pub(in crate::agents) fn kept_root(&self) -> Option<PathBuf> {
        (self.tasks.dir.as_ref()).map(|dir| dir.join(kept::FOLDER))
    }

    pub(super) fn cards_root(&self) -> Option<PathBuf> {
        (self.tasks.dir.as_ref()).map(|dir| dir.join(cards::FOLDER))
    }

    pub fn card_pictured(
        &mut self,
        agent: &str,
        tab: u64,
        picture: Option<Arc<RenderImage>>,
        cx: &App,
    ) {
        let Some(task) = self.task(agent) else {
            return;
        };
        let kept = self.tasks.kept.of(agent).is_some();
        if !kept || last_tab(task, &self.pages(task, cx)) != Some(tab) {
            return;
        }
        let tile = CardTile::Taken(tab, picture);
        self.tasks.card_tiles.insert(agent.to_string(), tile);
    }

    fn keep_card(&mut self, agent: &str, cx: &mut Context<Self>) {
        let (Some(root), Some(task)) = (self.cards_root(), self.task(agent)) else {
            return;
        };
        if !self.tasks.kept.listed().any(|listed| listed == agent) {
            return;
        }
        let Some(card) = (self.tasks.kept.of(agent)).map(|record| record.card.clone()) else {
            return;
        };
        if task.private || task.temporary || task.deleted || task.session.is_some() {
            return;
        }
        if task.state == State::Stopped {
            let log = self.next_log(task, cx);
            if let cards::Log::Write(_) = &log {
                let job = cards::Job::Write {
                    root,
                    id: card,
                    line: None,
                    picture: Picture::Remove,
                    log,
                };
                self.tasks.card_jobs.ask(job, cx.background_executor());
            }
            return;
        }
        if !matches!(task.state, State::Done { .. }) {
            return;
        }
        let line = Some(finding(&task.messages).to_string()).filter(|line| !line.is_empty());
        let log = self.next_log(task, cx);
        let last = last_tab(task, &self.pages(task, cx));
        let last = last.filter(|tab| self.keeps_picture(*tab, cx));
        let (picture, written) = match self.tasks.card_tiles.remove(agent) {
            Some(CardTile::Taken(tab, Some(image))) if Some(tab) == last => {
                (Some(image), Some(tab))
            }
            Some(CardTile::Written(tab)) if Some(tab) == last => (None, Some(tab)),
            _ => (None, None),
        };
        let leave = picture.is_none() && written.is_some();
        if let Some(tab) = written {
            (self.tasks.card_tiles).insert(agent.to_string(), CardTile::Written(tab));
        }
        let picture = match (picture, leave) {
            (Some(image), _) => Picture::Taken(image),
            (None, true) => Picture::Leave,
            (None, false) => Picture::Remove,
        };
        let job = cards::Job::Write {
            root,
            id: card,
            line,
            picture,
            log,
        };
        self.tasks.card_jobs.ask(job, cx.background_executor());
    }

    pub fn kept_tasks(&self) -> (usize, usize) {
        (self.tasks.kept.count(), self.tasks.kept.stuck())
    }

    pub fn removable_kept(&self, profile: Option<&str>) -> usize {
        self.tasks.kept.removable(&self.working_tasks(), profile)
    }

    fn working_tasks(&self) -> Vec<String> {
        (self.tasks.tasks.iter())
            .filter(|task| !ended(task))
            .map(|task| task.agent.clone())
            .collect()
    }

    pub(super) fn keep_for(&self, agent: &str, cli: Cli) -> (Keep, Option<PathBuf>) {
        let root = self.kept_root().filter(|_| !self.private_thread(agent));
        let Some(root) = root else {
            return (Keep::Nothing, None);
        };
        let keep = match self.tasks.kept.of(agent) {
            Some(record) if record.gone => Keep::Nothing,
            Some(record) if record.road != super::Road::Program(cli) => Keep::New(kept::Id::new()),
            Some(record) => Keep::Resume(record.id.clone()),
            None => kept::decide(),
        };
        let folder = match &keep {
            Keep::Nothing => None,
            Keep::New(id) | Keep::Resume(id) => Some(kept::folder(&root, id)),
        };
        (keep, folder)
    }

    pub(super) fn private_thread(&self, agent: &str) -> bool {
        self.task(agent).is_some_and(|task| task.private)
    }

    pub(super) fn kept_started(
        &mut self,
        agent: &str,
        road: super::Road,
        keep: &Keep,
        cx: &mut Context<Self>,
    ) {
        let (Keep::New(id), Some(root)) = (keep, self.kept_root()) else {
            return;
        };
        if self.tasks.kept.of(agent).is_some() {
            let switched = self.tasks.kept.switch(agent, road, id.clone());
            self.tasks.kept.write(&root);
            let Some((old, from, projects)) = switched else {
                return;
            };
            let session = (old, self.program_of(&from), projects);
            cx.background_spawn(async move { remove_session(&session, &root) })
                .detach();
            return;
        }
        let (home, started) =
            (self.task(agent)).map_or((0, SystemTime::now()), |task| (task.home, task.started));
        let profile = self.browser.space_profile(home);
        (self.tasks.kept).hold(agent, road, id.clone(), &profile, seconds(started));
        if let Some(labels) = self.task(agent).map(|task| task.labels.clone())
            && let Some(record) = self.tasks.kept.of_mut(agent)
        {
            record.labels = labels;
        }
        self.tasks.kept.write(&root);
    }

    pub(super) fn kept_made(&mut self, agent: &str, project: &Path) {
        let Some(root) = self.kept_root() else {
            return;
        };
        self.tasks.kept.made(agent, project);
        self.tasks.kept.write(&root);
    }

    pub(super) fn kept_named(&mut self, agent: &str) {
        let (Some(root), Some(task)) = (self.kept_root(), self.task(agent)) else {
            return;
        };
        let title = title_of(task);
        let past = (self.tasks.kept.of_mut(agent)).and_then(|record| record.past.as_mut());
        let Some(past) = past.filter(|past| past.title != title) else {
            return;
        };
        past.title = title;
        self.tasks.kept.write(&root);
    }

    pub(super) fn kept_under_way(&mut self, agent: &str) {
        let (Some(root), Some(task)) = (self.kept_root(), self.task(agent)) else {
            return;
        };
        let under_way = kept::Past::under_way(title_of(task), seconds(SystemTime::now()));
        let record = (self.tasks.kept.of_mut(agent)).filter(|record| !record.gone);
        let Some(past) = record.and_then(|record| record.past.as_mut()) else {
            return;
        };
        *past = under_way;
        self.tasks.kept.write(&root);
    }

    pub(super) fn resumes(&self, agent: &str) -> bool {
        let Some(task) = self.task(agent) else {
            return false;
        };
        let record = (self.tasks.kept.of(agent)).filter(|record| !record.gone);
        match &task.road {
            Some(super::Road::Loop { .. }) => {
                let looped =
                    |record: &kept::Record| matches!(record.road, super::Road::Loop { .. });
                task.transcript.is_some() || record.is_some_and(looped)
            }
            road => record.is_some_and(|record| Some(&record.road) == road.as_ref()),
        }
    }

    pub(super) fn pick_up(&mut self, agent: &str, cx: &mut Context<Self>) {
        let Some(task) = self.task(agent) else {
            return;
        };
        if !ended(task) || self.nowhere(agent) {
            return;
        }
        let was = task.state.clone();
        let said = replies(task);
        let back = match task.picked_from {
            Some(_) => task.tier,
            None => kept::comes_back(task.tier),
        };
        let shown = task.tier;
        let after_a_quit = task.from_before() && said == 0;
        let Some(record) = self.tasks.kept.of_mut(agent).filter(|record| !record.gone) else {
            return;
        };
        if back != shown || after_a_quit {
            record.resumed.push((said, back));
        }
        self.tasks.picked_up.insert(agent.to_string(), was);
        self.tasks.came_back.remove(agent);
        let asked = self.tasks.came_logs.contains_key(agent);
        if after_a_quit && !asked {
            self.ask_log(agent, cx);
        }
        self.kept_under_way(agent);
        if let Some(task) = self.task_mut(agent) {
            task.tier = back;
            task.picked_from = None;
        }
        log!("browser: task {agent} picked up");
        self.note(agent, 0, crate::agents::tools::REPLIED, "", "");
    }

    pub(super) fn kept_gone(&mut self, agent: &str, said: &str) -> (bool, String) {
        let reply = self.task(agent).and_then(|task| {
            let last = task.messages.last()?;
            (last.who == Who::User).then(|| replies(task) - 1)
        });
        let Some(record) = self.tasks.kept.of_mut(agent) else {
            return (false, said.to_string());
        };
        let said = kept::without(said, &record.id);
        if record.gone || !kept::gone(&said) {
            return (false, said);
        }
        record.gone = true;
        if reply.is_some() && record.resumed.last().map(|(at, _)| *at) == reply {
            record.resumed.pop();
        }
        let was = self.tasks.picked_up.remove(agent);
        if let Some(task) = self.task_mut(agent) {
            if task
                .messages
                .last()
                .is_some_and(|last| last.who == Who::User)
            {
                task.messages.pop();
            }
            let why = kept::gone_words(&task.name);
            task.state = was.unwrap_or(State::Failed {
                why: why.into(),
                assistant: false,
            });
            task.waiting = None;
            task.writing = None;
        }
        (true, said)
    }

    pub(super) fn kept_lines(&self, task: &Task, lines: &mut Vec<Line>, kept: usize) {
        if task.session.is_some() {
            return;
        }
        let line = |key, kind| {
            Line::Ilo(IloLine {
                key,
                kind,
                settled: false,
            })
        };
        let record = self.tasks.kept.of(&task.agent);
        if let Some(why) = record.and_then(|record| record.nowhere) {
            let kind = match why {
                Nowhere::Deleted => IloKind::NoProfile,
                Nowhere::NoSpace => IloKind::NoSpace,
            };
            return lines.push(line(IN_FIELD, kind));
        }
        if task.cli().is_none() {
            return;
        }
        let held = record.is_some_and(|record| !record.gone) && self.kept_root().is_some();
        if task.from_before() && lines.is_empty() && held {
            return lines.push(line(KEPT_HERE, IloKind::KeptHere));
        }
        let resumed = record.map_or(&[][..], |record| &record.resumed[..]);
        for (index, (said, tier)) in resumed.iter().enumerate().rev() {
            let at = (lines.iter().enumerate().skip(kept))
                .filter(|(_, line)| matches!(line, Line::You(..)))
                .nth(*said)
                .map(|(at, _)| at);
            if let Some(at) = at {
                let kind = IloKind::Resumed { tier: *tier };
                lines.insert(at, line(RESUMED - index, kind));
            }
        }
        let lost = task.from_before() && !record.is_some_and(|record| !record.gone);
        if !lost || self.kept_root().is_none() || self.kept_log(task).is_some() {
            return;
        }
        match record {
            Some(record) if !record.gone => {}
            Some(_) => lines.push(line(IN_FIELD, IloKind::Gone)),
            None => lines.push(line(
                IN_FIELD,
                match self.tasks.kept.had(&task.agent) {
                    true => IloKind::Gone,
                    false => IloKind::NotKept,
                },
            )),
        }
    }

    pub(super) fn keep_ended(&mut self, agent: &str, cx: &mut Context<Self>) {
        let (Some(root), Some(task)) = (self.kept_root(), self.task(agent)) else {
            return;
        };
        let past = past_of(task);
        let (Some(past), Some(record)) = (past, self.tasks.kept.of_mut(agent)) else {
            return;
        };
        if record.past == past {
            return;
        }
        record.past = past;
        self.tasks.kept.write(&root);
        self.keep_card(agent, cx);
    }

    pub(super) fn keep_at_quit(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.kept_root() else {
            return;
        };
        let now = SystemTime::now();
        let mut stopped = Vec::new();
        for task in &mut self.tasks.tasks {
            if ended(task)
                || task.deleted
                || task.private
                || task.temporary
                || task.session.is_some()
            {
                continue;
            }
            let Some(record) = self.tasks.kept.of_mut(&task.agent) else {
                continue;
            };
            task.end_run();
            task.state = State::Stopped;
            task.end(now);
            record.past = Some(kept::Past {
                title: title_of(task),
                end: kept::End::Stopped,
                at: seconds(now),
            });
            stopped.push(task.agent.clone());
        }
        if !stopped.is_empty() {
            self.tasks.kept.write(&root);
            for agent in stopped {
                self.keep_card(&agent, cx);
            }
        }
        self.tasks.card_jobs.finish();
    }

    pub(super) fn write_kept(&self) {
        if let Some(root) = self.kept_root() {
            self.tasks.kept.write(&root);
        }
    }

    pub(super) fn nowhere(&self, agent: &str) -> bool {
        (self.tasks.kept.of(agent)).is_some_and(|record| record.nowhere.is_some())
    }

    pub(super) fn goes_on(&mut self, agent: &str) -> bool {
        if self.task(agent).is_some_and(Task::worker_run) {
            return false;
        }
        self.place_past(agent);
        let Some(task) = self.task(agent) else {
            return false;
        };
        match &task.road {
            Some(super::Road::Loop { account, model })
                if self.loop_model(account, model).is_none() =>
            {
                return false;
            }
            Some(super::Road::Program(cli))
                if self.signed_out(*cli)
                    || self
                        .launch_model(agent, *cli)
                        .is_some_and(|id| !self.program_model_available(*cli, &id)) =>
            {
                return false;
            }
            _ => {}
        }
        let from_before = task.from_before();
        let drawn = self
            .task(agent)
            .and_then(|task| self.kept_log(task))
            .is_some();
        !self.nowhere(agent) && (!from_before || self.resumes(agent) || drawn)
    }

    pub(super) fn place_past(&mut self, agent: &str) {
        let placed = |task: &Task| !task.from_before() || task.home != 0;
        if self.task(agent).is_none_or(placed) && !self.nowhere(agent) {
            return;
        }
        let Some(record) = self.tasks.kept.of_mut(agent) else {
            return;
        };
        let mut home = match record.profile.is_empty() {
            true => 0,
            false => self.browser.profile_space(&record.profile),
        };
        record.nowhere = match home {
            0 if self.browser.has_profile(&record.profile) => Some(Nowhere::NoSpace),
            0 => Some(Nowhere::Deleted),
            _ => None,
        };
        if home == 0 {
            home = self.browser.user_space(0);
        }
        if let Some(task) = self.task_mut(agent) {
            task.home = home;
        }
    }

    pub fn profiles_are(&mut self, profiles: Vec<String>, cx: &mut Context<Self>) {
        self.profiles_loaded(cx);
        if profiles.is_empty() {
            return;
        }
        let gone: Vec<String> = (self.tasks.profiles.iter())
            .filter(|profile| !profiles.contains(profile))
            .cloned()
            .collect();
        self.tasks.profiles = profiles;
        let nowhere: Vec<String> = (self.tasks.tasks.iter())
            .filter(|task| self.nowhere(&task.agent))
            .map(|task| task.agent.to_string())
            .collect();
        for agent in &nowhere {
            self.place_past(agent);
        }
        if !nowhere.is_empty() {
            cx.notify();
        }
        if gone.is_empty() {
            return;
        }
        for task in &mut self.tasks.tasks {
            let theirs = (self.tasks.kept.of(&task.agent))
                .is_some_and(|record| gone.contains(&record.profile));
            if theirs {
                task.process = None;
            }
        }
        self.end_local_where(|p, _| gone.iter().any(|g| g == p), cx);
        self.local_access.forget(&gone);
        self.library.forget(&gone);
        self.connectors.forget(&gone);
        self.remove_local_history(&gone);
        log!("browser: kept tasks of {} profiles deleted go", gone.len());
        self.remove_kept(move |record| gone.contains(&record.profile), cx);
    }

    pub fn kept_list(&self, cx: &App) -> Vec<(SharedString, SharedString, SharedString)> {
        let mut listed: Vec<&Task> = (self.tasks.kept.listed())
            .filter_map(|agent| self.task(agent))
            .filter(|task| ended(task))
            .collect();
        listed.sort_by_key(|task| std::cmp::Reverse(task.ended));
        (listed.into_iter())
            .map(|task| {
                let agent = SharedString::from(task.agent.clone());
                (agent, task.shown_title(), self.about(task, cx).into())
            })
            .collect()
    }

    pub fn kept_cards(&self, cx: &App) -> Vec<Card> {
        let mut left: Vec<&Task> = (self.tasks.kept.listed())
            .filter_map(|agent| self.task(agent))
            .filter(|task| task.from_before() && task.home == 0)
            .filter(|task| task.dismissed && !task.deleted)
            .collect();
        left.sort_by_key(|task| std::cmp::Reverse(task.ended));
        let most = CARDS as usize;
        let mut profiles: Vec<(&str, u64, usize)> = Vec::new();
        (left.into_iter())
            .filter_map(|task| {
                let profile = self.tasks.kept.of(&task.agent)?.profile.as_str();
                let known = profiles.iter().position(|(each, ..)| *each == profile);
                let at = known.unwrap_or_else(|| {
                    let home = match profile.is_empty() {
                        true => 0,
                        false => self.browser.profile_space(profile),
                    };
                    profiles.push((profile, home, 0));
                    profiles.len() - 1
                });
                let (_, home, listed) = &mut profiles[at];
                if *home == 0 || *listed == most {
                    return None;
                }
                *listed += 1;
                Some(Card {
                    home: *home,
                    ended_at: task
                        .ended
                        .map(|at| crate::agents::time_or_day(seconds(at)).into()),
                    ..self.card(task, cx)
                })
            })
            .collect()
    }

    pub fn remove_kept_task(&mut self, agent: &str, cx: &mut Context<Self>) {
        let Some(task) = self.task_mut(agent).filter(|task| ended(task)) else {
            return;
        };
        task.process = None;
        self.tasks.came_back.remove(agent);
        self.tasks.came_logs.remove(agent);
        self.remove_copies(agent, cx);
        let task = agent.to_string();
        self.remove_kept(
            move |record| record.task.as_deref() == Some(task.as_str()),
            cx,
        );
    }

    pub(in crate::agents) fn forget_kept(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.tasks.picked_up.remove(agent);
        self.tasks.card_tiles.remove(agent);
        self.tasks.came_back.remove(agent);
        self.tasks.came_logs.remove(agent);
        let task = agent.to_string();
        self.remove_kept(
            move |record| record.task.as_deref() == Some(task.as_str()),
            cx,
        );
        self.tasks.kept.forget(agent);
    }

    fn remove_copies(&mut self, agent: &str, cx: &mut Context<Self>) {
        if let Some(task) = self.task_mut(agent) {
            task.files.attached = None;
        }
        let copies = self.attached_dir(agent);
        cx.background_spawn(async move { _ = std::fs::remove_dir_all(copies) })
            .detach();
    }

    pub fn remove_kept_tasks(&mut self, cx: &mut Context<Self>) {
        let mut working = Vec::new();
        let mut over = Vec::new();
        for task in &mut self.tasks.tasks {
            match ended(task) {
                true => {
                    task.process = None;
                    over.push(task.agent.clone());
                }
                false => working.push(task.agent.clone()),
            }
        }
        for agent in &over {
            self.remove_copies(agent, cx);
        }
        self.remove_kept(move |record| kept::Kept::goes(record, &working, None), cx);
        self.tasks.came_back.clear();
        self.tasks.came_logs.clear();
        if let Some(root) = self.cards_root() {
            (self.tasks.card_jobs).ask(cards::Job::RemoveAll(root), cx.background_executor());
        }
    }

    pub fn remove_kept_threads_of(&mut self, profile: &str, cx: &mut Context<Self>) {
        if profile.is_empty() {
            return;
        }
        let mut working = Vec::new();
        let mut over = Vec::new();
        for task in &mut self.tasks.tasks {
            let theirs =
                (self.tasks.kept.of(&task.agent)).is_some_and(|record| record.profile == profile);
            match (theirs, ended(task)) {
                (false, _) => {}
                (true, true) => {
                    task.process = None;
                    over.push(task.agent.clone());
                }
                (true, false) => working.push(task.agent.clone()),
            }
        }
        for agent in &over {
            self.tasks.came_back.remove(agent);
            self.tasks.came_logs.remove(agent);
            self.remove_copies(agent, cx);
        }
        log!("browser: kept tasks of a profile cleared");
        let profile = profile.to_string();
        self.remove_kept(
            move |record| kept::Kept::goes(record, &working, Some(&profile)),
            cx,
        );
    }

    pub(crate) fn take_old_kept(&mut self, cx: &mut Context<Self>) {
        self.take_kept_file(cx);
        self.tasks.kept_taken = true;
        self.came_clean(Vec::new(), cx);
    }

    fn take_kept_file(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(cards_root)) = (self.kept_root(), self.cards_root()) else {
            return;
        };
        if !self.tasks.kept.read(&root) {
            if cards_root.exists() && self.tasks.kept.sweeps(&root) {
                let sweep = cards::Job::Sweep(cards_root, Vec::new());
                self.tasks.card_jobs.ask(sweep, cx.background_executor());
            }
            return;
        }
        let mut left = self.tasks.kept.left();
        let transient = self
            .tasks
            .dismissed
            .iter()
            .filter(|id| self.task(id).is_none_or(|t| !t.labels.saved))
            .count();
        let mut available = KEPT.saturating_sub(transient);
        left.retain(|(id, _, _)| {
            if self.tasks.kept.saved(id) {
                return true;
            }
            if available == 0 {
                return false;
            }
            available -= 1;
            true
        });
        let mut reading = Vec::new();
        for (id, road, past) in left.iter().rev() {
            let name = match road {
                super::Road::Program(cli) => cli.name().to_string(),
                super::Road::Loop { account, model } => (self.loop_model(account, model))
                    .map_or(model.clone(), |listed| listed.name.clone()),
            };
            self.tasks.next += 1;
            let agent = format!("task-{}", self.tasks.next);
            self.tasks.kept.give(id, &agent);
            if let Some(card) = self.tasks.kept.card_of(id) {
                reading.push((agent.clone(), card));
            }
            let mut task = Task::past(agent.clone(), road.clone(), name, past);
            if let Some(record) = self.tasks.kept.of(&agent) {
                task.labels = record.labels.clone();
                task.dismissed = !task.labels.listed || record.profile.is_empty();
            }
            if task.dismissed {
                self.tasks.dismissed.push_back(agent.clone());
            }
            let listed = !task.dismissed;
            self.tasks.tasks.push(task);
            if listed {
                self.place_past(&agent);
            }
        }
        if !left.is_empty() {
            log!("browser: {} tasks of a run before are kept", left.len());
            self.tokens_changed();
            cx.notify();
        }
        self.remove_kept(|record| record.task.is_none(), cx);
        if self.tasks.kept.sweeps(&root) {
            let sweep = cards::Job::Sweep(cards_root.clone(), self.tasks.kept.cards());
            self.tasks.card_jobs.ask(sweep, cx.background_executor());
        }
        if reading.is_empty() {
            return;
        }
        let (answer, read) = futures::channel::oneshot::channel();
        let ids = reading.iter().map(|(_, card)| card.clone()).collect();
        let job = cards::Job::Read(cards_root, ids, answer);
        self.tasks.card_jobs.ask(job, cx.background_executor());
        cx.spawn(async move |agents, cx| {
            let Ok(read) = read.await else { return };
            _ = agents.update(cx, |agents, cx| agents.cards_read(reading, read, cx));
        })
        .detach();
    }

    pub fn task_shown(&mut self, agent: &str, cx: &mut Context<Self>) {
        let left = (self.task(agent)).is_some_and(|task| task.from_before() && ended(task));
        let asked = self.tasks.came_logs.contains_key(agent);
        if !left || asked || self.tasks.picked_up.contains_key(agent) {
            return;
        }
        self.ask_log(agent, cx);
    }

    fn ask_log(&mut self, agent: &str, cx: &mut Context<Self>) {
        let (Some(record), Some(root)) = (self.tasks.kept.of(agent), self.cards_root()) else {
            return;
        };
        let card = record.card.clone();
        (self.tasks.came_logs).insert(agent.to_string(), CameLog::Asked);
        let (answer, read) = futures::channel::oneshot::channel();
        let job = cards::Job::ReadLog(root, card.clone(), answer);
        self.tasks.card_jobs.ask(job, cx.background_executor());
        let agent = agent.to_string();
        cx.spawn(async move |agents, cx| {
            let Ok(log) = read.await else { return };
            _ = agents.update(cx, |agents, cx| agents.log_read(agent, card, log, cx));
        })
        .detach();
    }

    fn log_read(
        &mut self,
        agent: String,
        card: cards::CardId,
        log: Option<Vec<kept::log::Record>>,
        cx: &mut Context<Self>,
    ) {
        let holds = (self.tasks.kept.of(&agent)).is_some_and(|record| record.card == card);
        let left = (self.task(&agent)).is_some_and(Task::from_before);
        let asked = matches!(self.tasks.came_logs.get(&agent), Some(CameLog::Asked));
        if !holds || !left || !asked {
            return;
        }
        let log = log.unwrap_or_default();
        (self.tasks.came_logs).insert(agent, CameLog::Read(log));
        cx.notify();
    }

    pub(in crate::agents) fn kept_log(&self, task: &Task) -> Option<&[kept::log::Record]> {
        if !task.from_before() {
            return None;
        }
        match self.tasks.came_logs.get(&task.agent)? {
            CameLog::Read(log) if !log.is_empty() => Some(log),
            _ => None,
        }
    }

    fn next_log(&self, task: &Task, cx: &App) -> cards::Log {
        let new = self.log_of(task, cx);
        let earlier = match (task.from_before(), self.tasks.came_logs.get(&task.agent)) {
            (true, Some(CameLog::Asked)) => return cards::Log::Leave,
            (true, Some(CameLog::Read(earlier))) if !earlier.is_empty() => earlier,
            _ => {
                return kept::log::write(&new).map_or(cards::Log::Remove, cards::Log::Write);
            }
        };
        let records: Vec<_> = earlier.iter().cloned().chain(new).collect();
        kept::log::write(&records).map_or(cards::Log::Leave, cards::Log::Write)
    }

    fn cards_read(
        &mut self,
        reading: Vec<(String, cards::CardId)>,
        read: Vec<(cards::CardId, cards::Back)>,
        cx: &mut Context<Self>,
    ) {
        let mut came = false;
        for ((agent, card), (id, back)) in reading.into_iter().zip(read) {
            let holds = (self.tasks.kept.of(&agent)).is_some_and(|record| record.card == card);
            let left = (self.task(&agent)).is_some_and(|task| task.from_before() && ended(task));
            if card != id || !holds || !left || self.tasks.picked_up.contains_key(&agent) {
                continue;
            }
            if back.line.is_some() || back.plate.is_some() {
                self.tasks.came_back.insert(agent, back);
                came = true;
            }
        }
        if came {
            cx.notify();
        }
    }

    fn remove_kept(&mut self, which: impl Fn(&kept::Record) -> bool, cx: &mut Context<Self>) {
        let (Some(root), Some(cards_root)) = (self.kept_root(), self.cards_root()) else {
            return;
        };
        let removing: Vec<_> = (self.tasks.kept.removing(which).into_iter())
            .map(|(id, road)| {
                let projects = self.tasks.kept.projects_of(&id);
                (id, self.program_of(&road), projects)
            })
            .collect();
        if removing.is_empty() {
            return;
        }
        let gone: Vec<_> = (removing.iter())
            .filter_map(|(id, ..)| self.tasks.kept.card_of(id))
            .collect();
        (self.tasks.card_jobs).ask(
            cards::Job::Remove(cards_root, gone),
            cx.background_executor(),
        );
        self.tasks.kept.write(&root);
        cx.notify();
        let folder = root.clone();
        let removed = cx.background_spawn(async move {
            let removed = kept::remove_each(removing, kept::AT_ONCE, |session| {
                remove_session(session, &folder)
            });
            (removed.into_iter())
                .map(|((id, ..), removed)| (id, removed))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |agents, cx| {
            let removed = removed.await;
            _ = agents.update(cx, |agents, cx| {
                let stuck = removed.iter().filter(|(_, removed)| !removed).count();
                for (id, removed) in &removed {
                    agents.tasks.kept.removed(id, *removed);
                }
                log!(
                    "browser: kept tasks: {} removed, {stuck} couldn't be",
                    removed.len() - stuck
                );
                agents.tasks.kept.write(&root);
                cx.notify();
            });
        })
        .detach();
    }
}

enum Program {
    Local,
    Claude(crate::agents::ready::Trust, Option<String>),
}

impl Agents {
    fn program_of(&self, road: &super::Road) -> Option<Program> {
        let cli = road.cli()?;
        if cli == Cli::Claude
            && self.runs(cli) == crate::agents::wall::Runs::Unboxed
            && let Some(found) = self.tasks.found.get(&cli)
        {
            let trust = self.tasks.trust.get(&cli).cloned();
            #[cfg(test)]
            let trust = trust.or_else(|| {
                if !self.tasks.trust_fixture {
                    return None;
                }
                let program = found.program.as_deref()?;
                crate::agents::ready::Candidate::inspect(cli, program)?.approve(cli, program)
            });
            if let Some(trust) = trust {
                return Some(Program::Claude(trust, found.path.clone()));
            }
        }
        Some(Program::Local)
    }
}

fn remove_session(
    (id, program, projects): &(kept::Id, Option<Program>, Vec<PathBuf>),
    root: &Path,
) -> bool {
    if projects.is_empty() {
        match program {
            None => return true,
            Some(Program::Claude(trust, path)) if trust.allows(Cli::Claude, trust.path()) => {
                return kept::remove(Cli::Claude, trust.path(), path.as_deref(), root, id);
            }
            _ => {}
        }
    }
    kept::remove_projects(projects, root, id)
}

pub(super) fn replies(task: &Task) -> usize {
    (task.messages.iter())
        .filter(|message| message.who == Who::User)
        .count()
}

fn ended(task: &Task) -> bool {
    !matches!(task.state, State::Working | State::Asking { .. })
}

fn title_of(task: &Task) -> String {
    let named = task.named.is_some() || task.from_before();
    match named {
        true => task.title.to_string(),
        false if task.labels.saved && !task.private => task
            .asked
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(72)
            .collect(),
        false => String::new(),
    }
}

fn past_of(task: &Task) -> Option<Option<kept::Past>> {
    let end = match task.state {
        _ if task.deleted => return Some(None),
        State::Working | State::Asking { .. } => return None,
        State::Done { .. } => kept::End::Done,
        State::Stopped => kept::End::Stopped,
        State::Failed { .. } => kept::End::Failed,
        State::Limit { .. } => kept::End::Limit,
    };
    Some(Some(kept::Past {
        title: title_of(task),
        end,
        at: seconds(task.ended?),
    }))
}

impl Task {
    pub(super) fn from_before(&self) -> bool {
        self.session.is_none() && self.asked.is_empty()
    }

    pub(super) fn past(agent: String, road: super::Road, name: String, past: &kept::Past) -> Task {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(past.at);
        let state = match past.end {
            kept::End::Done => State::Done {
                result: SharedString::default(),
                summary: None,
                tabs: Vec::new(),
            },
            kept::End::Stopped => State::Stopped,
            kept::End::Failed => State::Failed {
                why: SharedString::default(),
                assistant: false,
            },
            kept::End::Limit => State::Limit { resets: None },
        };
        let title: SharedString = past.title.clone().into();
        Task {
            agent,
            road: Some(road),
            name: name.into(),
            session: None,
            home: 0,
            space: 0,
            private: false,
            tab_working: None,
            asked: SharedString::default(),
            page: None,
            title,
            model: SharedString::default(),
            model_id: None,
            effort: None,
            speed: None,
            added: Vec::new(),
            state,
            ended: Some(at),
            end_entry: 0,
            ended_at: None,
            started: at,
            kept: Some(at),
            orders: 0,
            sent: 0,
            messages: Vec::new(),
            trace: Vec::new(),
            labels: Default::default(),
            dismissed: true,
            left: Some(at),
            deleted: false,
            token: crate::agents::random_token(),
            process: None,
            asking: None,
            waiting: None,
            writing: None,
            named: None,
            tier: Tier::default(),
            saved_logins: None,
            stops: Vec::new(),
            stopped_turns: Vec::new(),
            picked_from: None,
            placed: Vec::new(),
            told: None,
            copies: Vec::new(),
            pictures: Vec::new(),
            pages_picked: Vec::new(),
            asked_images: Vec::new(),
            reach_changed: false,
            file_version: 0,
            folder_session: None,
            temporary: false,
            client_usage: None,
            helpers: Helpers::default(),
            files: crate::agents::files::Given::default(),
            seen_tabs: Vec::new(),
            asked_at: std::time::Instant::now(),
            kept_tabs: Vec::new(),
            ran_boxed: Vec::new(),
            copying: false,
            sends: Default::default(),
            queued: Vec::new(),
            steered: 0,
            transcript: None,
            switched: None,
            loop_left: None,
            names: crate::agents::files::Names::default(),
        }
    }
}
