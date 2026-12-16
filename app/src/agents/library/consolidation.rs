use super::*;
use crate::agents::{
    model::http::Cancel,
    outputs::{ResultData, Route},
    profiles::THREADS,
};
use std::sync::Arc;

const LIMIT: Error = "Choose two to eight personal notes, up to 32 KB in total.";
const NOT_LOCAL: Error =
    "Choose a connected model at 127.0.0.1 or [::1]. No other model will be used.";
const LATE: Error = "This run was missed by more than a day. Choose the notes and time again.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub id: String,
    pub route: Route,
    pub notes: Vec<Pick>,
    pub at: i64,
}

pub enum Status<'a> {
    Scheduled,
    Running,
    Ready(&'a str),
    Stopped(Error),
}

pub(super) struct Draft {
    pub(super) plan: Plan,
    result: Result<String, Error>,
    running: Option<Arc<Cancel>>,
}
impl Drop for Draft {
    fn drop(&mut self) {
        if let Some(stop) = self.running.take() {
            stop.cancel();
        }
    }
}

impl Plan {
    pub(super) fn valid_in(&self, book: &Book) -> bool {
        valid_id(&self.id)
            && self.route.loopback()
            && !book.memories_off
            && (2..=8).contains(&self.notes.len())
            && self.notes.iter().enumerate().all(|(i, p)| {
                p.kind == Kind::Memory
                    && !self.notes[..i].contains(p)
                    && book.check(p).is_ok_and(|e| !e.current.archived)
            })
    }
    fn text(&self, book: &Book) -> Result<String, Error> {
        if !self.valid_in(book) {
            return Err(CHANGED);
        }
        let mut size = 0;
        let mut notes = Vec::new();
        for pick in &self.notes {
            let entry = book.check(pick)?;
            let body = &entry.current.body;
            safe_note(&pick.name, body)?;
            size += body.len();
            if size > 32 * 1024 {
                return Err(LIMIT);
            }
            notes.push(serde_json::json!({"note":pick.name,"text":body}));
        }
        let text = serde_json::Value::Array(notes).to_string();
        if text.len() > 64 * 1024 {
            return Err(LIMIT);
        }
        Ok(text)
    }
}
impl Agents {
    pub fn local_memory_models(&self) -> Vec<Route> {
        let mut choices = Vec::new();
        for source in &self.connections().sources {
            if source.wire.id() != "compat" || !self.model_connected(&source.id) {
                continue;
            }
            for model in &source.models {
                if let Some(route) = self
                    .connections()
                    .named(&(source.id.clone(), model.id.clone()))
                    && route.loopback()
                {
                    choices.push(route);
                }
            }
        }
        choices
    }
    pub fn planned_notes(&self, space: u64) -> Option<(&Plan, Status<'_>)> {
        let owner = self.library_profile(space).ok()?;
        if let Some(draft) = self.library.drafts.get(&owner) {
            let state = if draft.running.is_some() {
                Status::Running
            } else {
                match &draft.result {
                    Ok(text) => Status::Ready(text),
                    Err(error) => Status::Stopped(*error),
                }
            };
            return Some((&draft.plan, state));
        }
        let book = self.library.data().ok()?.profiles.get(&owner)?;
        Some((book.consolidate.as_ref()?, Status::Scheduled))
    }
    pub fn review_notes(
        &self,
        space: u64,
        owner: &str,
        route: Route,
        notes: Vec<Pick>,
        at: i64,
    ) -> Result<Plan, Error> {
        let plan = Plan {
            id: new_id()?,
            route,
            notes,
            at,
        };
        if !(2..=8).contains(&plan.notes.len()) {
            return Err(LIMIT);
        }
        self.reviewed_text(space, owner, &plan)?;
        Ok(plan)
    }
    fn reviewed_text(&self, space: u64, owner: &str, plan: &Plan) -> Result<String, Error> {
        if self.library_profile(space)? != owner
            || !self.threads()
            || !self
                .allowed_profiles(THREADS)
                .iter()
                .any(|p| p.folder == owner)
        {
            return Err("Allow tasks in the original profile before consolidating notes.");
        }
        if !self.local_memory_models().contains(&plan.route) {
            return Err(NOT_LOCAL);
        }
        plan.text(self.library.data()?.profiles.get(owner).ok_or(CHANGED)?)
    }

    pub fn consolidate_notes(
        &mut self,
        space: u64,
        owner: &str,
        plan: Plan,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        self.reviewed_text(space, owner, &plan)?;
        if self.planned_notes(space).is_some() {
            return Err("Review or discard your existing proposal first.");
        }
        let now = chrono::Utc::now().timestamp();
        if plan.at > now {
            self.library.apply(|data| {
                data.profiles.get_mut(owner).ok_or(CHANGED)?.consolidate = Some(plan);
                Ok(())
            })?;
            self.note("Memories", 0, "Scheduled a local memory draft", "", "");
            self.rearm(cx);
        } else {
            self.start_draft(space, owner.to_string(), plan, now, cx);
        }
        cx.notify();
        Ok(())
    }
    pub(super) fn run_scheduled_notes(
        &mut self,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let due = self
            .library
            .data()?
            .profiles
            .iter()
            .filter_map(|(p, b)| {
                b.consolidate
                    .as_ref()
                    .filter(|plan| plan.at <= now)
                    .map(|_| p.clone())
            })
            .collect::<Vec<_>>();
        if due.is_empty() {
            return Ok(());
        }
        let claimed = self.library.apply(|data| {
            Ok(due
                .into_iter()
                .filter_map(|p| {
                    data.profiles
                        .get_mut(&p)?
                        .consolidate
                        .take()
                        .map(|plan| (p, plan))
                })
                .collect::<Vec<_>>())
        })?;
        for (profile, plan) in claimed {
            let space = self.browser.profile_space(&profile);
            if self.library_profile(space).as_deref() == Ok(profile.as_str()) {
                self.start_draft(space, profile, plan, now, cx);
            } else {
                self.note("Memories", 0, "Skipped a local memory draft", "", SCOPE);
            }
        }
        cx.notify();
        Ok(())
    }
    fn start_draft(
        &mut self,
        space: u64,
        owner: String,
        plan: Plan,
        now: i64,
        cx: &mut Context<Self>,
    ) {
        let response = if now.saturating_sub(plan.at) > 86400 {
            Err(LATE)
        } else {
            self.reviewed_text(space, &owner, &plan)
                .and_then(|text| self.local_memory_draft(space, plan.route.clone(), text, cx))
        };
        let job = match response {
            Ok(job) => job,
            Err(error) => {
                self.note("Memories", 0, "Skipped a local memory draft", "", error);
                self.library.drafts.insert(
                    owner,
                    Draft {
                        plan,
                        result: Err(error),
                        running: None,
                    },
                );
                return;
            }
        };
        let route = plan.route.clone();
        let stop = job.stop;
        self.library.drafts.insert(
            owner.clone(),
            Draft {
                plan,
                result: Err("Cancelled."),
                running: Some(stop.clone()),
            },
        );
        cx.spawn(async move |weak, cx| {
            let answer = job.answer.await.unwrap_or(Err("Connection closed."));
            _ = weak.update(cx, |agents, cx| {
                let allowed = !stop.cancelled()
                    && agents.local_memory_models().contains(&route)
                    && agents.threads()
                    && agents
                        .allowed_profiles(THREADS)
                        .iter()
                        .any(|p| p.folder == owner);
                let Some(draft) = agents.library.drafts.get_mut(&owner) else {
                    return;
                };
                if !draft
                    .running
                    .as_ref()
                    .is_some_and(|job| Arc::ptr_eq(job, &stop))
                {
                    return;
                }
                draft.running = None;
                draft.result = if !allowed {
                    Err("The model or access changed. The result was discarded.")
                } else {
                    answer.and_then(|result| {
                        let ResultData::Text(body) = result else {
                            return Err("Expected text from the model.");
                        };
                        validate(Kind::Memory, "Draft", &body)?;
                        safe_note("Draft", &body)?;
                        Ok(body)
                    })
                };
                let error = draft.result.as_ref().err().copied().unwrap_or_default();
                agents.note(
                    "Memories",
                    0,
                    if error.is_empty() {
                        "Prepared a draft for review"
                    } else {
                        "Could not prepare a draft"
                    },
                    "",
                    error,
                );
                cx.notify();
            });
        })
        .detach();
    }
    pub fn discard_draft(
        &mut self,
        space: u64,
        owner: &str,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner
            || !self.planned_notes(space).is_some_and(|(p, _)| p.id == id)
        {
            return Err(CHANGED);
        }
        if self.library.drafts.remove(owner).is_none() {
            self.library.apply(|data| {
                data.profiles.get_mut(owner).ok_or(CHANGED)?.consolidate = None;
                Ok(())
            })?;
            self.rearm(cx);
        }
        self.note(
            "Memories",
            0,
            "Cancelled or discarded a memory draft",
            "",
            "",
        );
        cx.notify();
        Ok(())
    }
    pub fn keep_draft(
        &mut self,
        space: u64,
        owner: &str,
        id: &str,
        name: String,
        body: String,
        cx: &mut Context<Self>,
    ) -> Result<Pick, Error> {
        if self.library_profile(space)? != owner
            || !self
                .planned_notes(space)
                .is_some_and(|(p, s)| p.id == id && matches!(s, Status::Ready(_)))
        {
            return Err(CHANGED);
        }
        let change = Edit::Save {
            original: None,
            kind: Kind::Memory,
            name,
            body,
            project: None,
            memory: String::new(),
        };
        let result = self
            .edit_library(space, owner, change, cx)?
            .ok_or(CHANGED)?;
        self.library.drafts.remove(owner);
        self.note(
            "Memories",
            0,
            "Saved a reviewed draft as a new note",
            "",
            "",
        );
        cx.notify();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route(base: &str) -> Route {
        Route {
            base: base.into(),
            provider: "Local".into(),
            target: ("studio".into(), "talk".into()),
        }
    }
    fn save(name: &str, text: &str) -> Edit {
        Edit::Save {
            original: None,
            kind: Kind::Memory,
            name: name.into(),
            body: text.into(),
            memory: String::new(),
            project: None,
        }
    }
    fn example() -> (Book, Plan) {
        let mut book = Book::default();
        let notes = ["One", "Two"]
            .into_iter()
            .map(|name| book.edit(save(name, name)).unwrap().unwrap())
            .collect();
        let plan = Plan {
            id: new_id().unwrap(),
            route: route("http://127.0.0.1:8080/v1"),
            notes,
            at: 1,
        };
        (book, plan)
    }
    #[test]
    fn only_a_loopback_address_is_labelled_local() {
        for base in [
            "http://127.0.0.1:8080/v1",
            "http://[::1]:8000",
            "https://127.0.0.2",
        ] {
            assert!(route(base).loopback());
        }
        for base in [
            "https://service.test",
            "https://127.0.0.1.example.org",
            "https://127.0.0.1@provider.test",
            "not a URL",
            "ftp://[::1]",
            "http://foo@127.0.0.1",
        ] {
            assert!(!route(base).loopback());
        }
    }
    #[test]
    fn only_selected_and_unchanged_sources_are_available() {
        let (mut book, plan) = example();
        book.edit(save("Another", "unselected")).unwrap();
        assert!(!plan.text(&book).unwrap().contains("unselected"));
        let mut other = plan.clone();
        other.notes[0] = other.notes[1].clone();
        assert!(other.text(&book).is_err());
        let mut other = plan.clone();
        other.route.base = "https://other.invalid".into();
        assert!(other.text(&book).is_err());
        book.memories_off = true;
        assert!(plan.text(&book).is_err());
        book.memories_off = false;
        book.edit(Edit::Archive(plan.notes[0].clone(), true))
            .unwrap();
        assert!(plan.text(&book).is_err());
    }
    #[test]
    fn safe_notes_are_bounded_on_write_and_again_before_use() {
        let (mut book, plan) = example();
        assert_eq!(
            book.edit(save("USER.md", &"x".repeat(4097))),
            Err("Keep each briefing note under 4 KB. Use a separate note for details.")
        );
        assert!(book.edit(save("Reference", &"x".repeat(4097))).is_ok());
        assert_eq!(book.edit(save("Keys", "api_key=synthetic")), Err(PRIVATE));
        let id = &plan.notes[0].id;
        let old = book.items.iter_mut().find(|row| &row.id == id).unwrap();
        old.current.body = "password: example".into();
        assert_eq!(plan.text(&book), Err(PRIVATE));
        assert!(book.valid());
        book.items
            .iter_mut()
            .find(|row| &row.id == id)
            .unwrap()
            .current
            .body = "x".repeat(32768);
        assert_eq!(plan.text(&book), Err(LIMIT));
    }
}
