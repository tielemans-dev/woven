mod evidence;
mod view;

use super::*;
use agents::{
    model::http::Cancel,
    outputs::{Action, Budget, ResultData, Reviewed, Route},
};
use evidence::{Evidence, Finding};
use gpui::Window;
use std::sync::Arc;

type Note = &'static str;
const CHANGED: Note = "The model, task or profile changed. Review sources again.";
const STALE: Note = "A source changed or closed. Review the current tabs before continuing.";
const BUDGET: Note = "Research budget reached. Add a request to continue.";
const MAX_QUESTION: usize = 2048;
const PAGE_BYTES: usize = 8192;

pub(super) struct Study {
    space: u64,
    route: Route,
    selected: Vec<Reference>,
    question: Entity<TextInput>,
    filter: Entity<TextInput>,
    prompt: Option<String>,
    budget: Budget,
    limit: usize,
    examined: usize,
    quotes: Vec<Evidence>,
    findings: Vec<Finding>,
    run: Option<Arc<()>>,
    current: Option<Arc<Cancel>>,
    notice: Option<Note>,
    export: Option<Entity<TextInput>>,
    saving: bool,
    reset: bool,
}

impl Drop for Study {
    fn drop(&mut self) {
        if let Some(pending) = self.current.take() {
            pending.cancel();
        }
    }
}

impl Study {
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.question.read(cx).composing()
            || self.filter.read(cx).composing()
            || self
                .export
                .as_ref()
                .is_some_and(|field| field.read(cx).composing())
    }
    fn running(&self, token: &Arc<()>) -> bool {
        self.run.as_ref().is_some_and(|run| Arc::ptr_eq(run, token))
    }
    fn done(&self) -> bool {
        !self.findings.is_empty()
    }
    fn report(&self) -> String {
        let mut lines = vec![
            self.prompt.clone().unwrap_or_default(),
            String::new(),
            format!(
                "Research · {} · {} requests",
                self.route.label(),
                self.budget.used()
            ),
            "Model interpretation. Check each excerpt and its source.".into(),
            String::new(),
        ];
        for finding in &self.findings {
            lines.push(finding.label(&self.quotes).into());
            lines.push(finding.numbered());
            lines.push(String::new());
        }
        lines.push("Sources and matching excerpts".into());
        for (i, page) in self.selected.iter().enumerate() {
            lines.push(format!("{}. {} · {}", i + 1, page.title, page.site));
            let mut used = false;
            for (at, q) in self
                .quotes
                .iter()
                .enumerate()
                .filter(|(_, q)| q.source == i)
            {
                lines.push(format!("[{}] “{}”", at + 1, q.text));
                used = true;
            }
            if !used {
                lines.push("No relevant excerpts returned.".into());
            }
        }
        lines.join("\n")
    }
}

impl Composer {
    pub(super) fn research_model(&self, cx: &App) -> Option<Route> {
        if self.private() || self.small() {
            return None;
        }
        let model = self.model.as_ref()?;
        agents::global(cx)?
            .read(cx)
            .research_route(&model.provider, &model.id)
    }
    pub(super) fn open_research(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending || !self.active || self.input.read(cx).composing() {
            return;
        }
        let Some(space) = self.space(cx) else {
            return;
        };
        if self.study.is_none() {
            let Some(route) = self.research_model(cx) else {
                return;
            };
            let text = self.input.read(cx).text().to_string();
            let question = cx.new(|cx| {
                TextInput::new("What should the sources settle?", cx)
                    .multi_line(3)
                    .with_history()
                    .with_draft(text.into())
                    .spoken("Research question")
            });
            let filter =
                cx.new(|cx| TextInput::new("Find an open tab", cx).spoken("Find a source"));
            for field in [&question, &filter] {
                cx.observe(field, |_, _, cx| cx.notify()).detach();
            }
            let selected = self.pages.clone();
            let limit = match selected.len() {
                0..=2 => 3,
                3..=4 => 5,
                _ => 9,
            };
            self.study = Some(Study {
                space,
                route,
                selected,
                question,
                filter,
                prompt: None,
                budget: Budget::default(),
                limit,
                examined: 0,
                quotes: vec![],
                findings: vec![],
                run: None,
                current: None,
                notice: None,
                export: None,
                saving: false,
                reset: false,
            });
        }
        let study = self.study.as_ref().unwrap();
        if study.prompt.is_none() {
            window.focus(&study.question.focus_handle(cx), cx);
        }
        self.menu = Some(Menu::Research);
        self.focus = false;
        self.mention = None;
        self.notice = None;
        cx.notify();
    }
    pub(super) fn pause_research(&mut self, reason: Note) {
        let Some(study) = &mut self.study else { return };
        if let Some(pending) = study.current.take() {
            pending.cancel();
        }
        if study.run.take().is_some() {
            study.notice = Some(reason);
        }
    }
    pub(super) fn leave_research(&mut self, cx: &mut Context<Self>) {
        if let Some(study) = &mut self.study {
            if study.export.take().is_some() {
                study.saving = false;
                cx.notify();
                return;
            }
            if study.reset {
                study.reset = false;
                cx.notify();
                return;
            }
        }
        self.pause_research("Paused. Review the remaining sources to continue.");
        self.menu = None;
        self.focus = true;
        cx.notify();
    }

    fn check_research(&self, cx: &App) -> Result<(), Note> {
        let study = self.study.as_ref().ok_or(CHANGED)?;
        if !self.active
            || self.menu != Some(Menu::Research)
            || self.space(cx) != Some(study.space)
            || self.research_model(cx).as_ref() != Some(&study.route)
        {
            return Err(CHANGED);
        }
        let owner = self.owner.upgrade().ok_or(CHANGED)?;
        let shell = owner.read(cx);
        if matches!(self.scope.origin,Origin::Tab(tab) if tab!=shell.selected) {
            return Err(CHANGED);
        }
        let a = agents::global(cx).ok_or(CHANGED)?.read(cx);
        if !a
            .allowed_profiles(agents::profiles::THREADS)
            .iter()
            .any(|p| p.id == self.scope.profile)
        {
            return Err(CHANGED);
        }
        if let Some(id) = &self.agent
            && (!a.task_in_profile(id, study.space)
                || a.thread_model(id).as_ref() != Some(&study.route.target)
                || a.task(id).is_none_or(|t| {
                    t.deleted
                        || t.dismissed
                        || t.private()
                        || t.labels.restricted
                        || t.session.is_some()
                }))
        {
            return Err(CHANGED);
        }
        for r in &study.selected {
            if shell.reference(r.tab).as_ref() != Some(r) {
                return Err(STALE);
            }
            agents::check_shared_text(&r.title)?;
            a.reference_allowed(r.tab, cx)?;
        }
        Ok(())
    }

    fn start_research(&mut self, cx: &mut Context<Self>) {
        let checked = self.check_research(cx);
        let Some(study) = self
            .study
            .as_mut()
            .filter(|s| s.run.is_none() && !s.done() && !s.reset)
        else {
            return;
        };
        let text = study.question.read(cx);
        if text.composing() {
            return;
        }
        let prompt = text.text().trim();
        if let Err(why) = checked {
            study.notice = Some(why);
            cx.notify();
            return;
        }
        if !(2..=sources::MAX_PAGES).contains(&study.selected.len())
            || prompt.is_empty()
            || prompt.len() > MAX_QUESTION
        {
            study.notice =
                Some("Enter a question up to 2 KB and choose two to eight readable tabs.");
            cx.notify();
            return;
        }
        if study.limit <= study.budget.used() {
            study.notice = Some(BUDGET);
            cx.notify();
            return;
        }
        let token = Arc::new(());
        study.prompt = Some(prompt.to_string());
        study.run = Some(token.clone());
        study.notice = None;
        self.next_research(token, cx);
    }

    fn next_research(&mut self, token: Arc<()>, cx: &mut Context<Self>) {
        cx.notify();
        let Some(study) = self.study.as_ref().filter(|s| s.running(&token)) else {
            return;
        };
        if let Err(why) = self.check_research(cx) {
            self.pause_research(why);
            return;
        }
        if study.budget.used() >= study.limit {
            self.pause_research(BUDGET);
            return;
        }
        let Some(source) = study.selected.get(study.examined) else {
            self.submit_research(token, Ok(None), cx);
            return;
        };
        let request = agents::global(cx)
            .ok_or(CHANGED)
            .and_then(|a| a.update(cx, |a, cx| a.read_attachment(source.tab, cx)));
        let read = match request {
            Ok(read) => read,
            Err(e) => {
                self.pause_research(e);
                return;
            }
        };
        cx.spawn(async move |me, cx| {
            let text = read.await.unwrap_or(Err(STALE)).map(|mut body| {
                body.truncate(body.floor_char_boundary(PAGE_BYTES.min(body.len())));
                Some(body)
            });
            _ = me.update(cx, |me, cx| me.submit_research(token, text, cx));
        })
        .detach();
    }

    fn submit_research(
        &mut self,
        token: Arc<()>,
        body: Result<Option<String>, Note>,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some(study) = self.study.as_ref().filter(|s| s.running(&token)) else {
            return;
        };
        let article = match body.and_then(|article| self.check_research(cx).map(|_| article)) {
            Ok(data) => data,
            Err(e) => {
                self.pause_research(e);
                return;
            }
        };
        let Some(question) = study.prompt.as_deref() else {
            self.pause_research(CHANGED);
            return;
        };
        let (action, text) = if let Some(source) = article.as_deref() {
            (
                Action::Evidence,
                serde_json::json!({"question":question,"source":source}).to_string(),
            )
        } else {
            match evidence::compare(question, &study.quotes) {
                Ok(text) => (Action::Compare, text),
                Err(why) => {
                    self.pause_research(why);
                    return;
                }
            }
        };
        let request = Reviewed {
            space: study.space,
            action,
            agent: self.agent.clone(),
            route: study.route.clone(),
            text,
            picture: None,
            history: vec![],
        };
        let job = agents::global(cx).ok_or(CHANGED).and_then(|a| {
            a.update(cx, |a, cx| {
                a.research_output(request, study.budget.clone(), study.limit, cx)
            })
        });
        let job = match job {
            Ok(job) => job,
            Err(why) => {
                self.pause_research(why);
                return;
            }
        };
        self.study.as_mut().unwrap().current = Some(job.stop);
        cx.spawn(async move |me, cx| {
            let answer = job
                .answer
                .await
                .unwrap_or(Err("Connection closed."))
                .and_then(|result| match result {
                    ResultData::Text(body) => Ok(body),
                    _ => Err("This model did not return text."),
                });
            _ = me.update(cx, |me, cx| {
                cx.notify();
                if !me.study.as_ref().is_some_and(|s| s.running(&token)) {
                    return;
                }
                let accepted = me.check_research(cx).and(answer).and_then(|output| {
                    let study = me.study.as_mut().ok_or(CHANGED)?;
                    if study.current.take().is_none_or(|job| job.cancelled()) {
                        return Err(CHANGED);
                    }
                    if let Some(article) = article {
                        let quotes = evidence::excerpts(study.examined, &article, &output)?;
                        study.quotes.extend(quotes);
                        study.examined += 1;
                    } else {
                        study.findings = evidence::findings(&study.quotes, &output)?;
                        study.run = None;
                    }
                    Ok(())
                });
                match accepted {
                    Ok(()) if me.study.as_ref().is_some_and(|s| !s.done()) => {
                        me.next_research(token, cx)
                    }
                    Ok(()) => {}
                    Err(e) => me.pause_research(e),
                }
            });
        })
        .detach();
    }
}
