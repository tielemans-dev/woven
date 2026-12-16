use std::time::Instant;

use gpui::{App, Context, SharedString};

use super::files::{Given, Names};
use super::held;
use super::task::ilo::{IloKind, IloLine, LeftOut, NotGiven};
use super::task::{Mark, Task};
use super::tier::{self, Tier};
use super::{Agents, site};

pub(super) const STOPS: usize = usize::MAX / 8;
const PLACED: usize = usize::MAX / 4;
#[derive(Default)]
struct Shown {
    folder: Option<SharedString>,
    attached: Vec<SharedString>,
}

fn shown(names: &Names, files: &Given) -> Shown {
    let Names { folder, files } = names.kept_for(files);
    Shown {
        folder: folder.map(Into::into),
        attached: files.into_iter().map(Into::into).collect(),
    }
}

fn left_out(names: &Names, files: &Given) -> impl Iterator<Item = LeftOut> {
    let Shown { folder, attached } = shown(names, files);
    let attached = match attached.as_slice() {
        [] => None,
        [file] => Some(LeftOut::File(file.clone())),
        files => Some(LeftOut::Files(files.len())),
    };
    folder.map(LeftOut::Folder).into_iter().chain(attached)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub kind: Happened,
    names: Names,
    after: usize,
    traced: usize,
    appeared: Instant,
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    Yours {
        tab: u64,
    },
    TabBack {
        tab: u64,
    },
    TierChanged {
        from: Tier,
        to: Tier,
    },
    Switched {
        model: SharedString,
    },
    Revoked {
        files: Given,
    },
    Added {
        added: Names,
    },
    Removed {
        files: Vec<String>,
    },
    NotCopiedHere {
        files: Vec<String>,
    },
    NotCopied {
        files: Given,
    },
    NotGiven {
        files: Given,
        why: NotGiven,
    },
    EndedLeft,
    YouStopped {
        pages: usize,
        client: Option<SharedString>,
    },
    NotOurTools,
    KeptTab {
        title: SharedString,
    },
}

impl Happened {
    fn tab(&self) -> Option<u64> {
        match self {
            Happened::Yours { tab } | Happened::TabBack { tab } => Some(*tab),
            Happened::TierChanged { .. }
            | Happened::Switched { .. }
            | Happened::YouStopped { .. }
            | Happened::NotOurTools
            | Happened::Revoked { .. }
            | Happened::Added { .. }
            | Happened::Removed { .. }
            | Happened::NotCopiedHere { .. }
            | Happened::NotCopied { .. }
            | Happened::NotGiven { .. }
            | Happened::KeptTab { .. }
            | Happened::EndedLeft => None,
        }
    }
}

impl Agents {
    pub(super) fn place(&mut self, agent: &str, connection: u64, call: u64, made: Happened) {
        let held_by = made.tab().and_then(|tab| self.page_task(agent, tab));
        let key = held_by
            .or_else(|| self.acting_task(agent, connection, call))
            .map(|task| task.agent.clone());
        if let Some(key) = key {
            self.place_in(&key, made);
        }
    }

    pub(super) fn place_removed(&mut self, key: &str, file: String) {
        let Some(task) = self.task_mut(key) else {
            return;
        };
        let (after, traced) = (task.messages.len(), task.trace.len());
        let last = (task.placed.last_mut())
            .filter(|placed| placed.after == after && placed.traced == traced);
        if let Some(Placed {
            kind: Happened::Removed { files },
            ..
        }) = last
        {
            return files.push(file);
        }
        self.place_in(key, Happened::Removed { files: vec![file] });
    }

    pub(super) fn place_in(&mut self, key: &str, made: Happened) {
        let Some(task) = self.task_mut(key) else {
            return;
        };
        let (after, traced) = (task.messages.len(), task.trace.len());
        let standing = |placed: &Placed| !placed.settled && placed.kind == made;
        if made.tab().is_some() && task.placed.iter().any(standing) {
            return;
        }
        let settled = matches!(
            made,
            Happened::TierChanged { .. }
                | Happened::Switched { .. }
                | Happened::YouStopped { .. }
                | Happened::NotOurTools
                | Happened::Revoked { .. }
                | Happened::Added { .. }
                | Happened::Removed { .. }
                | Happened::NotCopiedHere { .. }
                | Happened::NotCopied { .. }
                | Happened::NotGiven { .. }
                | Happened::KeptTab { .. }
                | Happened::EndedLeft
        );
        task.placed.push(Placed {
            kind: made,
            names: task.names.clone(),
            after,
            traced,
            appeared: Instant::now(),
            settled,
        });
    }

    pub(super) fn settle_placed(&mut self, tab: u64) {
        for task in &mut self.tasks.tasks {
            for placed in (task.placed.iter_mut()).filter(|placed| placed.kind.tab() == Some(tab)) {
                placed.settled = true;
            }
        }
    }

    pub(super) fn held_lines(&mut self, tab: u64, event: held::Event, life: held::Life) {
        use held::{Event as E, Life as L};
        let made = match (event, life) {
            (E::HandOff, L::HandedOff) | (E::Passkey | E::Take, L::Held) => Happened::Yours { tab },
            (E::Ask { holder: true }, L::Asked) => Happened::TabBack { tab },
            (_, L::Free)
            | (E::Keep | E::Timer | E::NotNow | E::Stop { .. } | E::Gone { .. }, L::Held) => {
                return self.settle_placed(tab);
            }
            _ => return,
        };
        let Some((agent, connection, call)) =
            (self.held.get(&tab)).map(|held| (held.agent.clone(), held.connection, held.call))
        else {
            return;
        };
        self.settle_placed(tab);
        self.place(&agent, connection, call, made);
    }

    pub(super) fn not_now(&mut self, agent: &str, key: usize, cx: &mut Context<Self>) {
        let Some(at) = key.checked_sub(PLACED) else {
            return;
        };
        let placed = (self.task(agent))
            .and_then(|task| task.placed.get(at))
            .cloned();
        let Some(Placed {
            kind: Happened::Yours { tab } | Happened::TabBack { tab },
            settled: false,
            ..
        }) = placed
        else {
            return;
        };
        let event = match self.held.get(&tab).map(|held| held.life()) {
            Some(held::Life::Asked) => held::Event::Keep,
            _ => held::Event::NotNow,
        };
        self.let_go(tab, event, cx);
        if let Some(placed) = (self.task_mut(agent)).and_then(|task| task.placed.get_mut(at)) {
            placed.settled = true;
        }
        cx.notify();
    }

    pub(super) fn ilo_lines(&self, task: &Task, cx: &App) -> Vec<Mark> {
        let ended = task.ended.is_some();
        let pages = self.pages(task, cx);
        let mut made: Vec<(Instant, Mark)> = Vec::new();
        for (index, stop) in task.stops.iter().enumerate() {
            let line = IloLine {
                key: STOPS + index,
                kind: IloKind::Stopped {
                    tab: stop.tab,
                    at: stop.at.clone().into(),
                    doing: stop.doing.clone().into(),
                    why: stop.why,
                    tier: stop.tier,
                    count: stop.count,
                },
                settled: stop.settled || ended,
            };
            made.push((
                stop.appeared,
                Mark {
                    after: stop.after,
                    traced: stop.traced,
                    line,
                },
            ));
        }
        for (index, placed) in task.placed.iter().enumerate() {
            let kind = match &placed.kind {
                Happened::Yours { tab } => IloKind::Yours {
                    tab: *tab,
                    site: (pages.len() > 1)
                        .then(|| tier::plain(&site(&self.browser.tab(*tab, cx).url)).into()),
                },
                Happened::TabBack { tab } => IloKind::TabBack { tab: *tab },
                Happened::TierChanged { from, to } => IloKind::TierChanged {
                    from: *from,
                    to: *to,
                },
                Happened::Revoked { files } => match shown(&placed.names, files).folder {
                    Some(folder) => IloKind::Revoked { folder },
                    None => continue,
                },
                Happened::Added { added } => IloKind::Added {
                    what: match (&added.folder, added.files.as_slice()) {
                        (Some(folder), _) => LeftOut::Folder(folder.clone().into()),
                        (None, []) => continue,
                        (None, [file]) => LeftOut::File(file.clone().into()),
                        (None, files) => LeftOut::Files(files.len()),
                    },
                },
                Happened::Removed { files } => IloKind::Removed {
                    what: match files.as_slice() {
                        [] => continue,
                        [file] => LeftOut::File(file.clone().into()),
                        files => LeftOut::Files(files.len()),
                    },
                },
                Happened::NotCopiedHere { files } => IloKind::NotCopiedHere {
                    what: match files.as_slice() {
                        [] => continue,
                        [file] => LeftOut::File(file.clone().into()),
                        files => LeftOut::Files(files.len()),
                    },
                },
                Happened::NotCopied { files } => match left_out(&placed.names, files).next() {
                    Some(left) => IloKind::NotCopied { left },
                    None => continue,
                },
                Happened::NotGiven { files, why } => match shown(&placed.names, files).folder {
                    Some(folder) => IloKind::StartedWithout { folder, why: *why },
                    None => continue,
                },
                Happened::Switched { model } => IloKind::Switched {
                    model: model.clone(),
                },
                Happened::EndedLeft => IloKind::EndedLeft,
                Happened::YouStopped { pages, client } => IloKind::YouStopped {
                    pages: *pages,
                    client: client.clone(),
                },
                Happened::NotOurTools => IloKind::NotOurTools,
                Happened::KeptTab { title } => IloKind::KeptTab {
                    title: title.clone(),
                },
            };
            let settled = match &placed.kind {
                Happened::YouStopped { .. } => !Self::offers_pages_back(task),
                _ => placed.settled || ended,
            };
            let line = IloLine {
                key: PLACED + index,
                kind,
                settled,
            };
            let mark = Mark {
                after: placed.after,
                traced: placed.traced,
                line,
            };
            made.push((placed.appeared, mark));
        }
        made.sort_by_key(|(appeared, mark)| (mark.after, mark.traced, *appeared));
        made.into_iter().map(|(_, mark)| mark).collect()
    }
}
