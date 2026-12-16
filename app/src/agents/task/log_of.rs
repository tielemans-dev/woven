use gpui::{App, SharedString};

use super::ilo::{IloKind, IloLine};
use super::{Line, OnPage, Opens, Task, Trace, TraceItem, TraceStep};
use crate::agents::Agents;
use crate::agents::kept::log::Record;
use crate::agents::lines::STOPS;
use crate::agents::task::pages::{Page, Paged, paged};
use crate::agents::task::words;
use crate::agents::tools;

impl Agents {
    pub(super) fn log_of(&self, task: &Task, cx: &App) -> Vec<Record> {
        let Some(talk) = self.conversation_with(&task.agent, false, cx) else {
            return Vec::new();
        };
        let chip = (talk.page.as_ref()).map(|asked| {
            let site = super::super::site(&asked.url);
            let users = task.sends.had_users();
            match users || self.kept_from(task, None, &site, cx) || asked.title.is_empty() {
                true => site,
                false => asked.title.to_string(),
            }
        });
        let mut records = Vec::new();
        if !talk.asked.is_empty() {
            records.push(Record::You(talk.asked.to_string()));
            records.extend(chip.map(Record::Chip));
        }
        for (at, line) in talk.lines.iter().enumerate() {
            match line {
                Line::You(text, _) => records.push(Record::You(text.to_string())),
                Line::Said(text) => {
                    records.push(match talk.finished.iter().find(|(index, _)| *index == at) {
                        Some((_, when)) => Record::Answer {
                            text: text.to_string(),
                            at: when.to_string(),
                        },
                        None => Record::Said(text.to_string()),
                    })
                }
                Line::Trace(trace) => {
                    records.push(Record::Fold { took: trace.took });
                    for each in paged(&trace.items) {
                        match each {
                            Paged::Page(page) => {
                                let kept_from = self.kept_from(task, page.tab, &page.site, cx);
                                records.push(Record::Page(page_title(&page, kept_from)));
                                (records).extend(
                                    page.shown().map(|step| self.step_of(task, step, kept_from)),
                                );
                            }
                            Paged::Item(TraceItem::Said(text)) => {
                                records.push(Record::Aside(text.to_string()))
                            }
                            Paged::Item(TraceItem::Step(step)) => {
                                records.push(self.on_its_page(task, step, cx))
                            }
                            Paged::Item(TraceItem::Helper {
                                number,
                                status,
                                step,
                                steps,
                                ..
                            }) => {
                                let label = format!("Strand {number}");
                                if steps.is_empty() {
                                    records.push(Record::Step {
                                        glyph: step.glyph,
                                        words: format!("{label} · {}", status.label()),
                                        came: String::new(),
                                        failed: *status == super::HelperStatus::Failed,
                                    });
                                }
                                for action in steps {
                                    let mut record = self.on_its_page(task, action, cx);
                                    if let Record::Step { words, .. } = &mut record {
                                        *words = format!("{label} · {words}");
                                    }
                                    records.push(record);
                                }
                            }
                            Paged::Item(TraceItem::Thinking) => {}
                        }
                    }
                }
                Line::Step(step) => records.push(self.on_its_page(task, step, cx)),
                Line::Thinking { .. } => {}
                Line::Ilo(line) if logged(&line.kind) => {
                    records.push(Record::Ilo(ilo_stored(task, line)))
                }
                Line::Ilo(_) => {}
            }
        }
        records
    }

    fn on_its_page(&self, task: &Task, step: &TraceStep, cx: &App) -> Record {
        let users = |step: &TraceStep| {
            let tab = step.page.as_ref().and_then(|page| page.tab);
            tab.is_some_and(|tab| task.sends.was_users(tab))
        };
        let kept_from = (step.page.as_ref())
            .is_some_and(|page| self.kept_from(task, page.tab, &page.site, cx))
            || matches!(&step.opens, Opens::Steps(each) if each.iter().any(users));
        self.step_of(task, step, kept_from)
    }

    fn kept_from(&self, task: &Task, tab: Option<u64>, site: &str, cx: &App) -> bool {
        self.fence_in(&self.browser.space_profile(task.space), site)
            .is_some()
            || tab.is_some_and(|tab| {
                task.sends.was_users(tab)
                    || self.withheld(&task.agent, tab)
                    || self.off_limits(&task.agent, tab, cx).is_some()
            })
    }

    fn step_of(&self, task: &Task, step: &TraceStep, kept_from: bool) -> Record {
        let words = match kept_from {
            true => {
                let did = task.trace.get(step.key).map(|traced| &traced.did);
                tools::describe(did.map_or("", |did| did.tool.as_str())).to_string()
            }
            false => step.title.to_string(),
        };
        Record::Step {
            glyph: step.glyph,
            words,
            came: match kept_from {
                true => String::new(),
                false => step.description.to_string(),
            },
            failed: step.failed,
        }
    }
}

fn page_title(page: &Page, kept_from: bool) -> String {
    match kept_from || page.title.is_empty() {
        true => page.site.to_string(),
        false => page.title.to_string(),
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Drawn {
    pub lines: Vec<Line>,
    pub chip: Option<SharedString>,
    pub finished: Vec<(usize, SharedString)>,
}

const KEPT_LINES: usize = usize::MAX / 2;

pub(crate) fn drawn(records: &[Record]) -> Drawn {
    let mut drawn = Drawn::default();
    let mut trace: Option<Trace> = None;
    let mut page: Option<SharedString> = None;
    let mut key = 0;
    let close = |trace: &mut Option<Trace>, lines: &mut Vec<Line>| {
        lines.extend(trace.take().map(Line::Trace));
    };
    for record in records {
        let step =
            |key: usize, glyph, words: &str, came: &str, failed, on: Option<OnPage>| TraceStep {
                kind: Default::default(),
                key,
                glyph,
                title: words.to_string().into(),
                description: came.to_string().into(),
                running: false,
                failed,
                opens: Opens::Nothing,
                skill: None,
                under: "".into(),
                page: on,
                says: tools::Note::default(),
            };
        match record {
            Record::You(text) => {
                close(&mut trace, &mut drawn.lines);
                drawn.lines.push(Line::you(text.clone()));
            }
            Record::Chip(title) => {
                drawn.chip.get_or_insert_with(|| title.clone().into());
            }
            Record::Said(text) => {
                close(&mut trace, &mut drawn.lines);
                drawn.lines.push(Line::Said(text.clone().into()));
            }
            Record::Answer { text, at } => {
                close(&mut trace, &mut drawn.lines);
                drawn.finished.push((drawn.lines.len(), at.clone().into()));
                drawn.lines.push(Line::Said(text.clone().into()));
            }
            Record::Ilo(words) => {
                close(&mut trace, &mut drawn.lines);
                let at = drawn.lines.len();
                drawn.lines.push(Line::Ilo(IloLine {
                    key: KEPT_LINES + at,
                    kind: IloKind::Kept {
                        words: words.clone().into(),
                    },
                    settled: true,
                }));
            }
            Record::Fold { took } => {
                close(&mut trace, &mut drawn.lines);
                page = None;
                trace = Some(Trace {
                    key,
                    running: false,
                    took: *took,
                    started: None,
                    items: Vec::new(),
                });
            }
            Record::Page(title) => {
                if let Some(trace) = trace.as_mut() {
                    let title: SharedString = title.clone().into();
                    let on = OnPage {
                        tab: None,
                        site: title.clone(),
                        title: SharedString::default(),
                        went: true,
                    };
                    let went = step(key, log_glyph(), "", "", false, Some(on));
                    trace.items.push(TraceItem::Step(went));
                    key += 1;
                    page = Some(title);
                }
            }
            Record::Step {
                glyph,
                words,
                came,
                failed,
            } => {
                let on = page.clone().map(|site| OnPage {
                    tab: None,
                    site,
                    title: SharedString::default(),
                    went: false,
                });
                let line = step(key, *glyph, words, came, *failed, on);
                key += 1;
                match trace.as_mut() {
                    Some(trace) => trace.items.push(TraceItem::Step(line)),
                    None => drawn.lines.push(Line::Step(line)),
                }
            }
            Record::Aside(text) => match trace.as_mut() {
                Some(trace) => {
                    page = None;
                    trace.items.push(TraceItem::Said(text.clone().into()))
                }
                None => drawn.lines.push(Line::Said(text.clone().into())),
            },
        }
    }
    close(&mut trace, &mut drawn.lines);
    drawn
}

fn ilo_stored(task: &Task, line: &IloLine) -> String {
    let users = match &line.kind {
        IloKind::Stopped {
            tab,
            why,
            tier,
            count,
            ..
        } if task.sends.was_users(*tab) => {
            let stop = (line.key.checked_sub(STOPS)).and_then(|at| task.stops.get(at));
            let (site, kind) = stop.map_or_else(Default::default, |stop| {
                (stop.site.clone(), stop.kind.clone())
            });
            Some(IloKind::Stopped {
                tab: *tab,
                at: site.into(),
                doing: kind.into(),
                why: *why,
                tier: *tier,
                count: *count,
            })
        }
        _ => None,
    };
    words::stored(users.as_ref().unwrap_or(&line.kind), &task.name)
}

fn log_glyph() -> &'static str {
    crate::agents::kept::log::GLYPHS[0]
}

#[cfg(test)]
mod tests;

fn logged(kind: &IloKind) -> bool {
    match kind {
        IloKind::Stopped { .. }
        | IloKind::Yours { .. }
        | IloKind::TabBack { .. }
        | IloKind::SignedIn { .. }
        | IloKind::TierChanged { .. }
        | IloKind::Switched { .. }
        | IloKind::YouStopped { .. }
        | IloKind::Helpers { .. }
        | IloKind::NotOurTools
        | IloKind::StartedWithout { .. }
        | IloKind::EndedLeft { .. }
        | IloKind::Revoked { .. }
        | IloKind::Added { .. }
        | IloKind::Removed { .. }
        | IloKind::NotCopiedHere { .. }
        | IloKind::FolderGone { .. }
        | IloKind::NotCopied { .. }
        | IloKind::Resumed { .. }
        | IloKind::KeptHere { .. }
        | IloKind::Gone { .. }
        | IloKind::NotKept { .. }
        | IloKind::NoProfile { .. }
        | IloKind::NoSpace { .. }
        | IloKind::KeptTab { .. }
        | IloKind::Kept { .. } => true,
    }
}
