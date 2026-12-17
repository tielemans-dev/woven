#[cfg(test)]
pub(in crate::agents) mod tests;

pub(crate) use super::services::Adapter;
use super::services::{Document, Snapshot};
use super::{
    Agents, Arc, AtomicBool, CHANGED, Context, DISABLED, Digest, Duration, Error, Kind,
    MAX_DOCUMENTS, MAX_SOURCES, MAX_TOTAL, Ordering, Pick, SCOPE, Sha256, new_id, sensitive_note,
    services, valid_id,
};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use zeroize::Zeroizing;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const APPROVAL: Duration = Duration::from_secs(90);
const STALE: Error =
    "This snapshot is out of date or disconnected. Check the source and select the note again.";
const CLOSED: Error = "Check the source again with this session’s credential.";
const BUSY: Error = "Wait for this source to finish or disconnect it.";
const READ_ONLY: Error = "This source is read only.";
const BAD: Error = "Use a source ID or namespace of up to 64 letters, digits, dashes or underscores, starting with a letter or digit.";
const PRIVATE: Error = "Remove credentials and other sensitive text before continuing.";

impl Adapter {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::GBrain => "GBrain",
            Self::Supermemory => "Supermemory Local",
        }
    }
    pub(crate) fn scope(self) -> &'static str {
        match self {
            Self::GBrain => "Source ID",
            Self::Supermemory => "Namespace",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Store {
    id: String,
    pub kind: Adapter,
    pub address: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask: bool,
}
impl Store {
    pub(crate) fn new(kind: Adapter, address: &str, scope: &str) -> Result<Self, Error> {
        if !services::valid_scope(scope) {
            return Err(BAD);
        }
        if sensitive_note(scope) {
            return Err(PRIVATE);
        }
        Ok(Self {
            id: new_id()?,
            kind,
            address: services::address(kind, address)?,
            scope: scope.to_owned(),
            ask: false,
        })
    }
    fn validate(&self) -> bool {
        valid_id(&self.id)
            && services::address(self.kind, &self.address).as_ref() == Ok(&self.address)
            && services::valid_scope(&self.scope)
            && !sensitive_note(&self.scope)
            && (!self.ask || self.kind == Adapter::GBrain)
    }
    pub(crate) fn check_token(&self, token: &str) -> Result<(), Error> {
        services::inputs(self.kind, &self.address, &self.scope, token)?;
        if self.address.contains(token) || self.scope.contains(token) {
            return Err(PRIVATE);
        }
        Ok(())
    }
    pub(crate) fn label(&self) -> String {
        format!("{} · {}", self.kind.label(), self.scope)
    }
    fn same_source(&self, other: &Self) -> bool {
        self.kind == other.kind && self.address == other.address && self.scope == other.scope
    }
}
pub(in crate::agents::library) fn valid(stores: &[Store]) -> bool {
    stores.len() <= MAX_SOURCES
        && stores.iter().enumerate().all(|(i, s)| {
            s.validate() && !stores[..i].iter().any(|o| o.id == s.id || o.same_source(s))
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Checking,
    Writing,
    Fresh,
    Stale,
    Retry,
    Disconnected,
}
pub(crate) struct Status {
    pub mode: Mode,
    pub at: i64,
    pub count: usize,
    pub skipped: usize,
    pub truncated: bool,
    pub message: Option<Error>,
}
struct Note {
    pick: Pick,
    index: String,
    doc: Document,
}
struct Index {
    since: Instant,
    at: i64,
    notes: Vec<Note>,
    skipped: usize,
    truncated: bool,
}
impl Index {
    fn fresh(&self) -> bool {
        self.since.elapsed() < DAY
            && (0..DAY.as_secs() as i64)
                .contains(&chrono::Utc::now().timestamp().saturating_sub(self.at))
    }
    fn from_snapshot(source: &Store, snapshot: Snapshot) -> Result<Self, Error> {
        let mut skipped = snapshot.skipped;
        let mut truncated = snapshot.truncated;
        let mut notes = Vec::new();
        let mut total = 0;
        let mut ids = std::collections::BTreeSet::new();
        let version = new_id()?;
        for doc in snapshot.documents {
            if doc.text.len() > super::super::MAX_BODY
                || doc.text.trim().is_empty()
                || doc.text.contains('\0')
                || [&doc.id, &doc.title, &doc.text]
                    .iter()
                    .any(|s| sensitive_note(s))
                || !ids.insert(doc.id.clone())
            {
                skipped += 1;
                continue;
            }
            total += doc.text.len();
            if notes.len() >= MAX_DOCUMENTS || total > MAX_TOTAL {
                truncated = true;
                break;
            }
            let name = format!("{} / {}", source.label(), doc.title);
            let mut sha = Sha256::new();
            for s in [&version, &doc.id, &name, &doc.text] {
                sha.update(s.as_bytes());
                sha.update([0]);
            }
            let pick = Pick {
                id: format!("linked-store-{}-{:x}", source.id, sha.finalize()),
                kind: Kind::Memory,
                name,
                version: 1,
            };
            let index = format!("{}\n{}", pick.name, doc.text).to_lowercase();
            notes.push(Note { pick, index, doc });
        }
        Ok(Self {
            since: Instant::now(),
            at: chrono::Utc::now().timestamp(),
            notes,
            skipped,
            truncated,
        })
    }
}

pub(in crate::agents::library) struct Session {
    binding: Store,
    token: Option<Arc<Zeroizing<String>>>,
    cancel: Arc<AtomicBool>,
    mode: Mode,
    index: Option<Index>,
    message: Option<Error>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Session {
    fn new(store: &Store, token: Zeroizing<String>) -> Result<Self, Error> {
        store.check_token(&token)?;
        Ok(Self {
            binding: store.clone(),
            token: Some(Arc::new(token)),
            cancel: Arc::new(AtomicBool::new(false)),
            mode: Mode::Retry,
            index: None,
            message: None,
        })
    }
    fn busy(&self) -> bool {
        matches!(self.mode, Mode::Checking | Mode::Writing)
    }
    fn current(&self) -> Option<&Index> {
        self.index
            .as_ref()
            .filter(|index| index.fresh() && self.mode == Mode::Fresh)
    }
    fn finish(&mut self, result: Result<Option<Index>, Error>) {
        self.index = None;
        self.mode = Mode::Retry;
        self.message = match result {
            Ok(Some(index)) => {
                self.index = Some(index);
                self.mode = Mode::Fresh;
                None
            }
            Ok(None) => Some("GBrain saved the page. Check now for the latest version."),
            Err(e) => {
                if services::expired_credential(e) {
                    self.token = None;
                    self.mode = Mode::Disconnected;
                }
                Some(e)
            }
        };
    }
}

impl Pick {
    pub(crate) fn store_note(&self) -> bool {
        self.kind == Kind::Memory && self.id.starts_with("linked-store-")
    }
}

pub(crate) enum Change {
    Link(Store, Zeroizing<String>),
    Reconnect(Store, Zeroizing<String>),
    Check(Store),
    AllowEdit(Store, bool),
    Disconnect(Store),
    Save(Review),
}
pub(crate) struct Review {
    owner: String,
    store: Store,
    pick: Pick,
    slug: String,
    after: String,
    since: Instant,
}
impl Review {
    pub(crate) fn slug(&self) -> &str {
        &self.slug
    }
    pub(crate) fn after(&self) -> &str {
        &self.after
    }
    pub(crate) fn pick(&self) -> &Pick {
        &self.pick
    }
    pub(crate) fn store(&self) -> &Store {
        &self.store
    }
}
impl Agents {
    pub(crate) fn note_stores(&self, space: u64) -> &[Store] {
        let Ok(owner) = self.library_profile(space) else {
            return &[];
        };
        self.library
            .data()
            .ok()
            .and_then(|d| d.profiles.get(&owner))
            .map_or(&[], |b| b.stores.as_slice())
    }
    pub(crate) fn clear_store_sessions(&mut self, cx: &mut Context<Self>) {
        if self.library.sessions.is_empty() {
            return;
        }
        self.library.sessions.clear();
        cx.notify();
    }
    fn store_session(&self, space: u64, store: &Store) -> Option<&Session> {
        let owner = self.library_profile(space).ok()?;
        self.library
            .sessions
            .get(&(owner, store.id.clone()))
            .filter(|s| s.binding == *store && !s.cancel.load(Ordering::Acquire))
    }
    pub(crate) fn store_status(&self, space: u64, store: &Store) -> Status {
        let s = self.store_session(space, store);
        let index = s.and_then(|s| s.index.as_ref());
        let mode = if index.is_some_and(|i| !i.fresh()) {
            Mode::Stale
        } else {
            s.map_or(Mode::Disconnected, |s| s.mode)
        };
        Status {
            mode,
            at: index.map_or(0, |i| i.at),
            count: index.map_or(0, |i| i.notes.len()),
            skipped: index.map_or(0, |i| i.skipped),
            truncated: index.is_some_and(|i| i.truncated),
            message: s.and_then(|s| s.message),
        }
    }
    pub(super) fn store_matches(&self, space: u64, words: &[&str], limit: usize) -> Vec<Pick> {
        self.note_stores(space)
            .iter()
            .filter_map(|s| self.store_session(space, s)?.current())
            .flat_map(|i| &i.notes)
            .filter(|note| words.iter().all(|w| note.index.contains(w)))
            .take(limit)
            .map(|note| note.pick.clone())
            .collect()
    }
    fn stored_note(&self, space: u64, pick: &Pick) -> Result<(&Store, &Note), Error> {
        self.note_stores(space)
            .iter()
            .find_map(|s| {
                let index = self.store_session(space, s)?.current()?;
                index
                    .notes
                    .iter()
                    .find(|note| note.pick == *pick)
                    .map(|note| (s, note))
            })
            .ok_or(STALE)
    }
    pub(super) fn store_text(&self, space: u64, pick: &Pick) -> Result<&str, Error> {
        self.stored_note(space, pick)
            .map(|(_, note)| note.doc.text.as_str())
    }
    pub(crate) fn store_editable(&self, space: u64, pick: &Pick) -> bool {
        self.stored_note(space, pick).is_ok_and(|(s, note)| {
            s.kind == Adapter::GBrain && s.ask && note.doc.revision.is_some()
        })
    }
    pub(crate) fn review_store(
        &self,
        space: u64,
        owner: &str,
        pick: &Pick,
        after: String,
    ) -> Result<Review, Error> {
        if self.library_profile(space)? != owner {
            return Err(SCOPE);
        }
        if !self.memories_on(space) {
            return Err(DISABLED);
        }
        let (store, note) = self.stored_note(space, pick)?;
        if !self.store_editable(space, pick) {
            return Err(READ_ONLY);
        }
        let after = after.replace("\r\n", "\n");
        if after == note.doc.text {
            return Err("No changes to save.");
        }
        let session = self.store_session(space, store).ok_or(CLOSED)?;
        let token = session.token.as_ref().ok_or(CLOSED)?;
        services::validate_edit(&after, token)?;
        Ok(Review {
            owner: owner.into(),
            store: store.clone(),
            pick: pick.clone(),
            slug: note.doc.id.clone(),
            after,
            since: Instant::now(),
        })
    }
    pub(crate) fn change_store(
        &mut self,
        space: u64,
        owner: &str,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner {
            return Err(SCOPE);
        }
        let store = match &change {
            Change::Link(s, _)
            | Change::Reconnect(s, _)
            | Change::Check(s)
            | Change::Disconnect(s)
            | Change::AllowEdit(s, _) => s,
            Change::Save(r) => &r.store,
        };
        let existing = self.note_stores(space);
        if matches!(change, Change::Link(..)) {
            if !store.validate() || store.ask {
                return Err(CHANGED);
            }
            if existing.len() >= MAX_SOURCES {
                return Err("Disconnect a service before linking more than eight.");
            }
            if existing
                .iter()
                .any(|s| s.same_source(store) || s.id == store.id)
            {
                return Err(
                    "This source is already linked. Use its Check now or Reconnect button.",
                );
            }
        } else if !existing.contains(store) {
            return Err(CHANGED);
        }
        let key = (owner.to_owned(), store.id.clone());
        if let Change::Disconnect(store) = &change {
            self.library.sessions.remove(&key);
            cx.notify();
            let removed = self.library.apply(|d| {
                let book = d.profiles.get_mut(owner).ok_or(CHANGED)?;
                book.stores.retain(|s| s != store);
                Ok(())
            });
            self.note("Memories", 0, "Disconnected a local memory service", "", "");
            removed.map_err(|_|"Disconnected and cleared the session. Couldn’t remove the saved address. Check device storage and try again.")?;
            cx.notify();
            return Ok(());
        }
        if !self.memories_on(space) {
            return Err(DISABLED);
        }
        if self.store_session(space, store).is_some_and(Session::busy) {
            return Err(BUSY);
        }
        if let Change::AllowEdit(store, ask) = &change {
            if store.kind != Adapter::GBrain {
                return Err(READ_ONLY);
            }
            if *ask {
                self.connector_rule("put_page", cx)?;
            }
            self.library.apply(|d| {
                let book = d.profiles.get_mut(owner).ok_or(CHANGED)?;
                let saved = book
                    .stores
                    .iter_mut()
                    .find(|s| *s == store)
                    .ok_or(CHANGED)?;
                saved.ask = *ask;
                Ok(())
            })?;
            if let Some(session) = self.library.sessions.get_mut(&key) {
                session.binding.ask = *ask;
            }
            self.note(
                "Memories",
                0,
                if *ask {
                    "Enabled reviewed GBrain edits"
                } else {
                    "Set GBrain to read only"
                },
                "",
                "",
            );
            cx.notify();
            return Ok(());
        }
        let store = store.clone();
        let write = matches!(change, Change::Save(_));
        match store.kind {
            Adapter::GBrain => {
                self.connector_rule("get_page", cx)?;
                self.connector_rule(if write { "put_page" } else { "list_pages" }, cx)?;
            }
            Adapter::Supermemory if write => return Err(READ_ONLY),
            Adapter::Supermemory => self.connector_rule("list_documents", cx)?,
        }
        let edit = match change {
            Change::Link(_, token) => {
                let session = Session::new(&store, token)?;
                self.library.apply(|d| {
                    d.profiles
                        .entry(owner.to_owned())
                        .or_default()
                        .stores
                        .push(store.clone());
                    Ok(())
                })?;
                self.library.sessions.insert(key.clone(), session);
                None
            }
            Change::Reconnect(_, token) => {
                self.library
                    .sessions
                    .insert(key.clone(), Session::new(&store, token)?);
                None
            }
            Change::Check(_) => None,
            Change::Save(r) => {
                if r.owner != owner || r.since.elapsed() >= APPROVAL {
                    return Err("This edit review expired. Review it again.");
                }
                let (s, note) = self.stored_note(space, &r.pick)?;
                if s != &store || !self.store_editable(space, &r.pick) {
                    return Err(STALE);
                }
                Some((note.doc.clone(), r.after))
            }
            Change::Disconnect(_) | Change::AllowEdit(_, _) => return Err(CHANGED),
        };
        let session = self
            .library
            .sessions
            .get_mut(&key)
            .filter(|s| s.binding == store)
            .ok_or(CLOSED)?;
        let token = session.token.clone().ok_or(CLOSED)?;
        session.mode = if write { Mode::Writing } else { Mode::Checking };
        session.index = None;
        session.message = None;
        let stop = session.cancel.clone();
        self.note(
            "Memories",
            0,
            if write {
                "Approved one GBrain edit"
            } else {
                "Requested a local memory snapshot"
            },
            "",
            "",
        );
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let cancel = stop.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some((doc, updated)) = edit {
                        services::replace(
                            &store.address,
                            &store.scope,
                            &token,
                            &doc,
                            &updated,
                            &cancel,
                        )
                        .map(|_| None)
                    } else {
                        let snapshot = services::load(
                            store.kind,
                            &store.address,
                            &store.scope,
                            &token,
                            &cancel,
                        )?;
                        Index::from_snapshot(&store, snapshot).map(Some)
                    }
                })
                .await;
            _ = weak.update(cx, |agents, cx| {
                let Some(session) = agents.library.sessions.get_mut(&key) else {
                    return;
                };
                if stop.load(Ordering::Acquire) || !Arc::ptr_eq(&session.cancel, &stop) {
                    return;
                }
                let action = match (write, result.is_ok()) {
                    (true, true) => "Updated a reviewed GBrain page",
                    (true, false) => "Couldn’t confirm the GBrain edit",
                    (false, true) => "Checked a local memory service",
                    (false, false) => "Couldn’t check a local memory service",
                };
                session.finish(result);
                agents.note("Memories", 0, action, "", "");
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
}
