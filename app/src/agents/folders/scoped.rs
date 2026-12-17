use crate::agents::{
    Agents, Call, ToolResult,
    files::{self, At, Decision, Never, Op, Row},
    library::knowledge,
    task::State,
    tier::Tier,
    tool_policy::{self, Resume},
    wall::Granted,
};
use gpui::Context;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};

type Error = &'static str;
const CHANGED: Error =
    "The folder, file or task permissions changed. Select the folder and review the request again.";
const BLOCKED: Error = "Choose a plain .md or .txt file up to 64 KB in this task’s folder. Links, configuration files and likely secrets are unavailable.";
const OFF: Error =
    "No folder is shared with this task. The user can choose a folder under access in Ask.";
const EDIT: Error =
    "Edits require an editable task folder, work access and approval for each change.";
const MAX: usize = 64 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    pub(super) folder: Granted,
    pub row: Row,
    pub writable: bool,
    pub cli: bool,
    pub(in crate::agents) owner: String,
    model: (String, String),
}

impl Session {
    pub fn path(&self) -> &Path {
        self.folder.root()
    }
}

pub(in crate::agents) struct Plan {
    session: Session,
    version: u64,
    path: PathBuf,
    #[cfg(unix)]
    identity: (u64, u64),
    before: String,
    after: Option<String>,
    share: String,
}

fn plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX
        && !knowledge::sensitive_note(text)
        && !text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
                || crate::agents::request::invisible(c)
                || crate::agents::request::blank(c)
        })
}

fn file_path(folder: &Granted, rel: &str) -> Result<PathBuf, Error> {
    let path = Path::new(rel);
    if rel.len() > 500
        || rel.is_empty()
        || rel.contains('\\')
        || path.components().count() > 16
        || !rel.split('/').all(|c| {
            !c.is_empty()
                && !c.starts_with('.')
                && c.trim() == c
                && crate::local_files::file_name(Path::new(c)).is_ok()
        })
        || !path.components().all(|c| matches!(c, Component::Normal(_)))
        || !plain(rel)
        || !path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "txt" | "md"))
        || path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            matches!(
                n.to_ascii_lowercase().as_str(),
                "agents.md"
                    | "claude.md"
                    | "gemini.md"
                    | "instructions.md"
                    | "skill.md"
                    | "user.md"
                    | "memory.md"
            )
        })
    {
        return Err(BLOCKED);
    }
    Ok(folder.root().join(rel))
}

#[cfg(unix)]
fn identity(path: &Path) -> Result<(u64, u64), Error> {
    use std::os::unix::fs::MetadataExt;
    let meta = path.symlink_metadata().map_err(|_| BLOCKED)?;
    if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o111 != 0 {
        return Err(BLOCKED);
    }
    Ok((meta.dev(), meta.ino()))
}

fn read(folder: &Granted, path: &Path, never: &Never) -> Result<String, Error> {
    if !folder.still_picked()
        || path.canonicalize().ok().as_deref() != Some(path)
        || !path.starts_with(folder.root())
    {
        return Err(BLOCKED);
    }
    let bytes = crate::local_files::read_local_bytes(path, never, MAX).map_err(|_| BLOCKED)?;
    let text = String::from_utf8(bytes).map_err(|_| BLOCKED)?;
    if !plain(&text) || !folder.still_picked() || path.canonicalize().ok().as_deref() != Some(path)
    {
        return Err(BLOCKED);
    }
    Ok(text)
}

impl Plan {
    fn open(
        session: Session,
        version: u64,
        path: PathBuf,
        args: &Value,
        edit: bool,
        never: &Never,
    ) -> Result<Self, Error> {
        #[cfg(unix)]
        let file_id = identity(&path)?;
        let before = read(&session.folder, &path, never)?;
        #[cfg(unix)]
        if identity(&path)? != file_id {
            return Err(CHANGED);
        }
        let mut share = String::new();
        let after = if edit {
            let original = args["original"].as_str().ok_or(BLOCKED)?;
            let replacement = args["replacement"].as_str().ok_or(BLOCKED)?;
            if original.trim().is_empty()
                || original == replacement
                || original.len() + replacement.len() > 8 * 1024
                || !plain(original)
                || (!replacement.is_empty() && !plain(replacement))
                || before.matches(original).count() != 1
            {
                return Err(BLOCKED);
            }
            let (left, right) = before.split_once(original).ok_or(BLOCKED)?;
            let next = format!("{left}{replacement}{right}");
            if !plain(&next) || next.trim().is_empty() {
                return Err(BLOCKED);
            }
            let line = left.bytes().filter(|&b| b == b'\n').count() + 1;
            let col = left.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
            share = format!(
                "Line {line}, column {col}\nBefore  {original:?}\nAfter     {replacement:?}"
            );
            Some(next)
        } else {
            let number = |key: &str, default: usize| match args.get(key) {
                None => Ok(default),
                Some(n) => n
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or(BLOCKED),
            };
            let start = number("offset", 1)?;
            let limit = number("limit", 2000)?.min(2000);
            for (n, line) in before.lines().enumerate().skip(start - 1).take(limit) {
                let row = format!("{}\t{line}\n", n + 1);
                if share.len() + row.len() > MAX {
                    break;
                }
                share.push_str(&row);
            }
            if share.is_empty() {
                return Err(BLOCKED);
            }
            None
        };
        Ok(Self {
            session,
            version,
            path,
            #[cfg(unix)]
            identity: file_id,
            before,
            after,
            share,
        })
    }

    pub(in crate::agents) fn preview(&self) -> String {
        let path = self.path.display();
        format!("{path}\n\n{}", &self.share)
    }

    pub(in crate::agents) fn confirm(&self) -> &'static str {
        if self.after.is_some() {
            "Save change"
        } else if self.session.cli {
            "Share with CLI"
        } else {
            "Share once"
        }
    }

    fn finish(self, never: &Never) -> Result<String, Error> {
        #[cfg(unix)]
        if identity(&self.path)? != self.identity {
            return Err(CHANGED);
        }
        if read(&self.session.folder, &self.path, never)? != self.before {
            return Err(CHANGED);
        }
        if let Some(after) = self.after {
            let sha = Sha256::digest(self.before.as_bytes()).into();
            knowledge::write::replace_reviewed(
                &self.path,
                sha,
                #[cfg(unix)]
                self.identity,
                &after,
            )
            .map_err(|_| CHANGED)?;
            Ok("Saved the change the user approved.".into())
        } else {
            Ok(self.share)
        }
    }
}

impl Agents {
    pub(crate) fn task_access(&self, agent: &str, space: u64) -> bool {
        self.task_in_profile(agent, space)
            && self.task(agent).is_some_and(|task| {
                !task.labels.restricted
                    && !task.deleted
                    && !task.dismissed
                    && task.session.is_none()
                    && task.road.is_some()
            })
    }

    pub(crate) fn folder_session(&self, agent: &str, space: u64) -> Option<&Session> {
        let task = self.task(agent)?;
        let scope = task.folder_session.as_ref()?;
        (self.task_access(agent, space)
            && !self.threads_exclude(&scope.owner)
            && self.library_profile(space).ok()? == scope.owner
            && self.thread_model(agent).as_ref() == Some(&scope.model)
            && self.folders.row(scope.row).contains(&scope.folder))
        .then_some(scope)
    }

    pub(crate) fn folder_version(&self, agent: &str) -> (u64, u64) {
        (
            self.folders_version(),
            self.task(agent).map_or(0, |t| t.file_version),
        )
    }

    pub(crate) fn choose_task_folder(
        &mut self,
        agent: &str,
        space: u64,
        which: usize,
        version: (u64, u64),
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if !cfg!(unix)
            || !self.task_access(agent, space)
            || version != self.folder_version(agent)
            || self.held.values().any(|h| h.agent == agent)
        {
            return Err(CHANGED);
        }
        let chosen = self.listed_folders().get(which).cloned().ok_or(CHANGED)?;
        let row = chosen.row;
        let folder = self
            .inspect_folder(chosen.root())
            .filter(|dir| self.folders.row(row).contains(dir))
            .ok_or(CHANGED)?;
        let writable = row == Row::Change && self.task(agent).is_some_and(|t| t.tier != Tier::Look);
        let cli = self.task(agent).is_some_and(|t| t.cli().is_some());
        let owner = self.library_profile(space)?;
        if self.threads_exclude(&owner) {
            return Err(CHANGED);
        }
        let session = Session {
            folder,
            row,
            writable,
            cli,
            owner,
            model: self.thread_model(agent).ok_or(CHANGED)?,
        };
        self.revoke_folder(agent, cx);
        self.require_explicit_return(agent);
        let task = self.task_mut(agent).ok_or(CHANGED)?;
        task.folder_session = Some(session);
        task.file_version += 1;
        self.note_on(agent, 0, "Folder selected", "", super::row_name(row), "");
        cx.notify();
        Ok(())
    }

    pub(crate) fn close_folder_session(&mut self, agent: &str, cx: &mut Context<Self>) {
        let Some(task) = self.task_mut(agent) else {
            return;
        };
        if task.folder_session.take().is_none() {
            return;
        }
        task.file_version += 1;
        self.cancel_folder_reviews(agent, cx);
        self.note_on(agent, 0, "Folder revoked", "", "", "");
        cx.notify();
    }

    fn file_allowed(
        &self,
        agent: &str,
        session: &Session,
        version: u64,
        path: &Path,
        edit: bool,
    ) -> bool {
        let Some(task) = self.task(agent) else {
            return false;
        };
        if !self.may_call(agent)
            || task.file_version != version
            || task.state != State::Working
            || self.folder_session(agent, self.browser.front_space()) != Some(session)
            || self.held.values().any(|h| h.agent == agent)
            || !session.folder.still_picked()
            || (edit && (!session.writable || task.tier == Tier::Look))
        {
            return false;
        }
        let never = Never::here(Some(self.tasks_dir()));
        let at = never.at(path, &self.listed_folders(), None);
        matches!(at, At::Folder(_))
            && files::decide(
                task.tier,
                at,
                if edit { Op::Change } else { Op::Read },
                false,
            ) == Decision::Allow
    }

    pub(in crate::agents) fn file_review(&mut self, call: Call, cx: &mut Context<Self>) {
        if self.ctx.strand.is_some() {
            return self.block_call(call, OFF, cx);
        }
        let Some(session) = self
            .folder_session(&call.agent, self.browser.front_space())
            .cloned()
        else {
            return self.block_call(call, OFF, cx);
        };
        let edit = call.tool == "edit_file";
        let rel = call
            .arguments
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Ok(path) = file_path(&session.folder, rel) else {
            return self.block_call(call, BLOCKED, cx);
        };
        let version = self.task(&call.agent).unwrap().file_version;
        if !self.file_allowed(&call.agent, &session, version, &path, edit) {
            return self.block_call(call, if edit { EDIT } else { CHANGED }, cx);
        }
        let args = call.arguments.clone();
        let never = Never::here(Some(self.tasks_dir()));
        let checking = cx
            .background_executor()
            .spawn(async move { Plan::open(session, version, path, &args, edit, &never) });
        cx.spawn(async move |this, cx| {
            let checked = checking.await;
            _ = this.update(cx, |agents, cx| {
                let Ok(plan) = checked else {
                    return agents.block_call(call, BLOCKED, cx);
                };
                if !agents.file_still_allowed(&call, &plan) {
                    return agents.block_call(call, CHANGED, cx);
                }
                let reason = if edit {
                    "Edit on this device"
                } else if plan.session.cli {
                    "The CLI may keep these lines in its history."
                } else {
                    "Share with this model"
                };
                agents.enqueue_review(call, Resume::File(Box::new(plan)), reason.into(), cx);
            });
        })
        .detach();
    }

    pub(in crate::agents) fn file_still_allowed(&self, call: &Call, plan: &Plan) -> bool {
        !self
            .matched_rule(&call.tool)
            .is_some_and(|r| r.decision == tool_policy::Decision::Deny)
            && self.file_allowed(
                &call.agent,
                &plan.session,
                plan.version,
                &plan.path,
                plan.after.is_some(),
            )
    }

    pub(in crate::agents) fn finish_file(
        &mut self,
        call: Call,
        plan: Plan,
        cx: &mut Context<Self>,
    ) {
        if !self.file_still_allowed(&call, &plan) {
            return self.block_call(call, CHANGED, cx);
        }
        let result = plan.finish(&Never::here(Some(self.tasks_dir())));
        let why = result.as_ref().err().copied().unwrap_or_default();
        self.note(&call.agent, call.connection, &call.tool, "", why);
        _ = call.reply.send(match result {
            Ok(text) => ToolResult::text(text),
            Err(e) => ToolResult::error(e),
        });
        cx.notify();
    }
}
