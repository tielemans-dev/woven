use super::*;
use crate::agents::local_access::{WorkerChoice, safe};
use crate::agents::task::{TEXT_ONLY, with_reference};

const STALE: Error = "This worker, routine or project changed. Review the run again.";
const BUSY: Error = "Wait for the current run to finish or stop it first.";
const LIMITED: Error =
    "This routine has reached its limit. Check its recent runs before trying again.";
const PRIVATE: Error =
    "This request may contain private or hidden information. Remove it before sending to a worker.";

#[derive(Clone, PartialEq, Eq)]
pub struct WorkerReview {
    pub worker: WorkerChoice,
    pub prompt: String,
    pub limits: Limits,
    pub entry: Pick,
    owner: String,
    project: Option<Pick>,
    previous: Option<String>,
}
pub(super) struct Launch<'a> {
    pub device: &'a WorkerChoice,
    pub account: crate::agents::turns::run::Account,
    pub previous: Option<Schedule>,
}
impl WorkerReview {
    pub fn instructions(&self) -> &'static str {
        TEXT_ONLY
    }
}

pub(super) fn reference(item: &Entry, project: Option<&Entry>) -> String {
    let mut parts = Vec::new();
    if let Some(project) = project {
        parts.push(format!(
            "Project · {}\n{}",
            project.current.name, project.current.body
        ));
    }
    if let Some((name, text)) = item.routine_memory() {
        parts.push(format!("{name}\n{text}"));
    }
    parts.join("\n\n")
}

impl Agents {
    pub fn review_worker_run(
        &self,
        space: u64,
        entry: &Pick,
        id: &str,
    ) -> Result<WorkerReview, Error> {
        let worker = self.worker_choice(space, id)?;
        let owner = self.library_profile(space)?;
        let book = self.library.data()?.profiles.get(&owner).ok_or(CHANGED)?;
        let (item, project) = book.routine(&entry.id)?;
        if item.pick() != *entry {
            return Err(STALE);
        }
        if self.worker_busy(id) || self.busy_routine(space, &owner, &entry.id) {
            return Err(BUSY);
        }
        let schedule = book.schedules.get(&entry.id);
        let now = Utc::now().timestamp();
        if let Some(s) = schedule
            && (!s.limits.valid() || s.limited_until(now).is_some())
        {
            return Err(LIMITED);
        }
        let context = reference(item, project);
        let prompt = with_reference(item.current.body.trim().to_owned(), &context);
        if prompt.len() + TEXT_ONLY.len() > 32 * 1024 {
            return Err(
                "Shorten the prompt and saved reference text to fit this worker’s context.",
            );
        }
        if !woven_agents::peer::valid_prompt(&prompt) {
            return Err(PRIVATE);
        }
        if ![
            item.current.body.as_str(),
            item.current.memory.as_str(),
            &prompt,
        ]
        .into_iter()
        .all(safe)
            || project.is_some_and(|p| !safe(&p.current.body) || !safe(&p.current.name))
        {
            return Err(PRIVATE);
        }
        let context = worker.status.context.ok_or(STALE)?;
        if woven_agents::peer::worker_output_budget(context, TEXT_ONLY, &prompt).is_none() {
            return Err(
                "Shorten the prompt and saved reference text to fit this worker’s context.",
            );
        }
        Ok(WorkerReview {
            worker,
            prompt,
            limits: schedule.map(|s| s.limits).unwrap_or_default(),
            entry: entry.clone(),
            owner,
            project: project.map(|p| p.pick()),
            previous: schedule.and_then(|s| s.runs.first().map(|r| r.id.clone())),
        })
    }

    pub fn approve_worker_run(
        &mut self,
        space: u64,
        review: &WorkerReview,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let fresh = self.review_worker_run(space, &review.entry, &review.worker.id)?;
        if fresh != *review {
            return Err(STALE);
        }
        let owner = &review.owner;
        let id = &review.entry.id;
        let worker = &review.worker;
        let now = Utc::now().timestamp();
        let previous = self.schedule(space, id).cloned();
        let mut schedule = previous.clone().unwrap_or_else(|| Schedule {
            rule: Rule {
                repeat: Repeat::Manual,
                at: String::new(),
                utc: false,
            },
            model: Model {
                source: String::new(),
                model: String::new(),
                origin: String::new(),
                label: "On request".into(),
            },
            next: None,
            runs: Vec::new(),
            attention: false,
            limits: review.limits,
            trigger: None,
            version: review.entry.version,
            project: review.project.as_ref().map(|p| p.version),
            zone: offset(),
        });
        if schedule.limits != review.limits || schedule.limited_until(now).is_some() {
            return Err(LIMITED);
        }
        let mut run = schedule.push_run(now, Some(format!("Worker {}", worker.name)))?;
        run.pending = false;
        schedule.runs[0].pending = false;
        let duration = Duration::from_secs(u64::from(review.limits.minutes) * 60);
        let account =
            self.prepare_worker_account(space, worker, &run.id, &review.prompt, duration)?;
        self.library.apply(|data| {
            let book = data.profiles.get_mut(owner).ok_or(CHANGED)?;
            if book.schedules.get(id) != previous.as_ref() {
                return Err(STALE);
            }
            book.schedules.insert(id.clone(), schedule);
            Ok(())
        })?;
        let launch = Launch {
            device: worker,
            account,
            previous,
        };
        let result = self.run_claimed(space, owner, id, &run, Some(launch), cx);
        self.worker_audit(
            &worker.id,
            "worker_run",
            result.as_ref().err().copied().unwrap_or(""),
        );
        cx.notify();
        result
    }
}
