use super::*;
use crate::agents::{
    files,
    picture::{Kind, Picture},
};
pub(crate) use crate::local_files::file_name;
use crate::local_files::read_local_bytes;
use crate::pastes::{Offered, Pastes};
use gpui::{PathPromptOptions, Window};
use std::path::{Path, PathBuf};

pub(super) const MAX_PAGES: usize = 8;
pub(super) const MAX_FILES: usize = 12;
pub(super) const MAX_BYTES: usize = 10 * 1024 * 1024;
const TEXT_LIMIT: usize = 64 * 1024;
const TOTAL_TEXT: usize = 160 * 1024;
const STALE: &str = "A tab closed or changed. Review the attachment before sending.";
const DISABLED: &str = "Connect a model in Settings to send a message.";
const CHANGED: &str = "This draft belongs to another page or profile.";

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Reference {
    pub tab: u64,
    pub(super) revision: u64,
    pub site: String,
    pub title: SharedString,
}

fn allowed_address(url: &str) -> Option<String> {
    agents::timeline::site(url).ok()
}

impl Shell {
    pub(super) fn reference(&self, tab: u64) -> Option<Reference> {
        if self.private || !self.searchable_tab(tab) || agents::sign_in::quiet(tab) {
            return None;
        }
        let entry = self.tabs.get(&tab)?;
        let page = &entry.page;
        if page.unloaded
            || page.system_engine
            || page.loading
            || page.trouble != crate::shell::Trouble::Fine
            || agents::off_limits(&page.url, "").is_some()
        {
            return None;
        }
        Some(Reference {
            tab,
            revision: entry.revision,
            site: allowed_address(&page.url)?,
            title: self.title(tab),
        })
    }
}

#[derive(Clone)]
pub(super) enum Attachment {
    Document(String, std::sync::Arc<str>),
    Project(super::project::Selected),
    Image(Picture),
}
impl Attachment {
    pub fn size(&self) -> usize {
        match self {
            Self::Document(_, text) => text.len(),
            Self::Project(item) => item.text.len(),
            Self::Image(pic) => pic.bytes.len(),
        }
    }
    pub fn label(&self) -> String {
        let name = match self {
            Self::Document(name, _) => name.as_str(),
            Self::Project(item) => item.label(),
            Self::Image(pic) => pic.name.as_deref().unwrap_or("Image"),
        };
        format!("{} · {} KB", name, self.size().div_ceil(1024))
    }
}

pub(super) struct Attached {
    pub source: Attachment,
    pub folder: Option<std::rc::Rc<str>>,
}

impl From<Attachment> for Attached {
    fn from(source: Attachment) -> Self {
        Self {
            source,
            folder: None,
        }
    }
}

impl Attached {
    pub fn from_folder(&self, folder: &std::rc::Rc<str>) -> bool {
        self.folder
            .as_ref()
            .is_some_and(|own| std::rc::Rc::ptr_eq(own, folder))
    }

    pub fn label(&self) -> String {
        self.source.label()
    }
}

pub(super) fn limits(images: Option<bool>) -> String {
    let image = match images {
        Some(true) => format!("{} MB per image", crate::pastes::MOST_BYTES / (1024 * 1024)),
        Some(false) => "This model takes text only".into(),
        None => "Choose a model to check image support".into(),
    };
    format!(
        "Read-only copies of up to {MAX_FILES} files, {} MB total. {} KB per text file, {} KB of text total. {image}. Subfolders are skipped.",
        MAX_BYTES / (1024 * 1024),
        TEXT_LIMIT / 1024,
        TOTAL_TEXT / 1024
    )
}

fn selected_file(path: &Path, never: &files::Never) -> Result<Attachment, &'static str> {
    let name = file_name(path)?;
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let kind = match ext.as_str() {
        "png" => Some(Kind::Png),
        "jpeg" | "jpg" => Some(Kind::Jpeg),
        "gif" => Some(Kind::Gif),
        "webp" => Some(Kind::Webp),
        "md" | "markdown" | "txt" | "csv" | "tsv" | "json" | "xml" | "html" | "css" | "js"
        | "ts" | "rs" | "py" | "go" | "cpp" | "h" | "swift" | "yaml" | "yml" | "toml" => None,
        _ => return Err("Use a text document, PNG, JPEG, GIF or WebP."),
    };
    let max = if kind.is_some() {
        crate::pastes::MOST_BYTES
    } else {
        TEXT_LIMIT
    };
    let buffer = read_local_bytes(path, never, max)?;
    if let Some(kind) = kind {
        let mut paste = Pastes::default();
        paste.add_images(
            vec![Offered {
                size: buffer.len(),
                bytes: buffer,
                kind: Ok(kind),
                name: Some(name),
            }],
            true,
        );
        return paste
            .pictures()
            .into_iter()
            .next()
            .map(Attachment::Image)
            .ok_or("The image could not be decoded.");
    }
    let text = crate::local_files::text_document(buffer)?;
    Ok(Attachment::Document(name, text.into()))
}

pub(crate) fn import_text(path: &Path) -> Result<(String, String), &'static str> {
    import_checked_text(path, &files::Never::here(None))
}

pub(crate) fn import_checked_text(
    path: &Path,
    never: &files::Never,
) -> Result<(String, String), &'static str> {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_lowercase().as_str(), "md" | "markdown" | "txt"))
    {
        return Err("Choose a Markdown or plain text document.");
    }
    let Attachment::Document(_, text) = selected_file(path, never)? else {
        return Err("Choose a text file.");
    };
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    Ok((name.to_owned(), text.to_string()))
}

fn files_in(paths: Vec<PathBuf>, folder: bool) -> (Vec<Attachment>, usize) {
    let never = files::Never::here(None);
    let mut items = Vec::new();
    let mut skipped = 0;
    let paths = if folder {
        let Some(path) = paths
            .first()
            .filter(|p| p.symlink_metadata().is_ok_and(|m| m.file_type().is_dir()))
        else {
            return (items, 1);
        };
        let Some(grant) = files::grant(path, &never) else {
            return (items, 1);
        };
        let Ok(entries) = std::fs::read_dir(grant.root()) else {
            return (items, 1);
        };
        let mut files = entries
            .take(501)
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect::<Vec<_>>();
        if files.len() > 500 {
            return (items, files.len());
        }
        files.sort();
        files
    } else {
        paths
    };
    let mut bytes = 0;
    for path in paths {
        if items.len() >= MAX_FILES {
            skipped += 1;
            continue;
        }
        match selected_file(&path, &never) {
            Ok(item) if item.size() + bytes <= MAX_BYTES => {
                bytes += item.size();
                items.push(item);
            }
            _ => skipped += 1,
        }
    }
    (items, skipped)
}

impl Composer {
    pub(super) fn pasted(&mut self, paste: &woven_text_input::Kept, cx: &mut Context<Self>) {
        use woven_text_input::Kept;
        if !self.active || self.sending || self.input.read(cx).composing() {
            return;
        }
        if !self.show_access(cx) {
            self.notice = Some(
                "This task accepts text only. Paste a shorter message without attachments.".into(),
            );
            cx.notify();
            return;
        }
        match paste {
            Kept::Paths(paths) => self.attach_paths(paths.clone(), false, cx),
            Kept::Long(text) if text.len() <= TEXT_LIMIT => self.add_files(
                vec![Attachment::Document(
                    "Pasted text".into(),
                    text.as_str().into(),
                )],
                0,
                cx,
            ),
            Kept::Long(_) => {
                self.notice = Some("The paste exceeds 64 KB. Split it into smaller parts.".into());
                cx.notify();
            }
            Kept::Images(images) => {
                let mut pastes = Pastes::default();
                let mut bytes = 0;
                let usable = images
                    .iter()
                    .take(MAX_FILES)
                    .take_while(|item| {
                        bytes += item.bytes.len();
                        bytes <= MAX_BYTES
                    })
                    .cloned()
                    .collect();
                pastes.add_images(usable, true);
                let items: Vec<_> = pastes
                    .pictures()
                    .into_iter()
                    .map(Attachment::Image)
                    .collect();
                let skipped = images.len().saturating_sub(items.len());
                self.add_files(items, skipped, cx);
            }
        }
    }

    pub(super) fn add_files(
        &mut self,
        docs: Vec<Attachment>,
        skipped: usize,
        cx: &mut Context<Self>,
    ) {
        self.include_files(docs, skipped, None, cx);
    }

    fn include_files(
        &mut self,
        docs: Vec<Attachment>,
        mut skipped: usize,
        folder: Option<std::rc::Rc<str>>,
        cx: &mut Context<Self>,
    ) {
        let before = self.attached.len();
        let mut bytes = self.attached.iter().map(|f| f.source.size()).sum::<usize>();
        for item in docs {
            if self.attached.len() >= MAX_FILES || bytes + item.size() > MAX_BYTES {
                skipped += 1;
                continue;
            }
            bytes += item.size();
            self.attached.push(Attached {
                source: item,
                folder: folder.clone(),
            });
        }
        self.menu = None;
        self.notice = match skipped {
            0 if self.attached.len() == before && folder.is_some() => {
                Some("This folder has no files to attach.".into())
            }
            0 => None,
            1 => {
                Some("Skipped one item. It may be protected, unsupported or over the limit.".into())
            }
            n => Some(format!("Skipped {n} protected, unsupported or oversized items.").into()),
        };
        self.invalidate();
        self.focus = true;
        cx.notify();
    }
    pub(super) fn attach_paths(
        &mut self,
        paths: Vec<PathBuf>,
        folder: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.active || self.sending || paths.is_empty() {
            return;
        }
        if !self.show_access(cx) {
            self.notice =
                Some("This task accepts text only. Start a new task to share files.".into());
            cx.notify();
            return;
        }
        if paths.len() > 500 {
            self.notice = Some("Select fewer than 501 files.".into());
            cx.notify();
            return;
        }
        let version = self.version;
        let batch = folder.then(|| {
            std::rc::Rc::<str>::from(
                file_name(&paths[0]).unwrap_or_else(|_| "Selected folder".into()),
            )
        });
        cx.spawn(async move |editor, cx| {
            let (docs, skipped) = cx
                .background_executor()
                .spawn(async move { files_in(paths, folder) })
                .await;
            _ = editor.update(cx, |editor, cx| {
                if !editor.active || editor.sending {
                    return;
                }
                if editor.version != version {
                    editor.notice = Some("The draft changed. Add those files again.".into());
                    cx.notify();
                    return;
                }
                editor.include_files(docs, skipped, batch, cx);
            });
        })
        .detach();
    }

    pub(super) fn choose_files(&mut self, folder: bool, cx: &mut Context<Self>) {
        self.menu = None;
        self.focus = true;
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: !folder,
            prompt: None,
        });
        let version = self.version;
        cx.spawn(async move |editor, cx| {
            let Some(paths) = selection
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .filter(|p| !p.is_empty())
            else {
                return;
            };
            _ = editor.update(cx, |editor, cx| {
                if editor.active && editor.version == version {
                    editor.attach_paths(paths, folder, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn mention_query(&self, cx: &App) -> Option<&str> {
        let at = self.mention?;
        let cursor = self.input.read(cx).selection().end;
        let query = self
            .previous
            .get(at..cursor)?
            .trim_start_matches(['@', '＠', '/', '$']);
        (!query.contains('\n')).then_some(query)
    }

    pub(super) fn candidates(&self, cx: &App) -> Vec<Reference> {
        let Some(owner) = self.owner.upgrade() else {
            return vec![];
        };
        let shell = owner.read(cx);
        if shell.ask_profile() != Some(self.scope.profile) {
            return vec![];
        }
        let query = self.mention_query(cx).unwrap_or_default().to_lowercase();
        let mut tabs = vec![shell.selected];
        tabs.extend(shell.open_tabs(cx).into_iter().map(|t| t.tab));
        let mut seen = std::collections::HashSet::new();
        tabs.into_iter()
            .filter(|tab| {
                seen.insert(*tab)
                    && !self.pages.iter().any(|r| r.tab == *tab)
                    && self.message.as_ref().is_none_or(|m| m.page.tab != *tab)
            })
            .filter_map(|tab| shell.reference(tab))
            .filter(|r| {
                query.is_empty()
                    || r.title.to_lowercase().contains(&query)
                    || r.site.contains(&query)
            })
            .collect()
    }

    pub(super) fn pick(&mut self, page: Reference, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .message
            .as_ref()
            .is_some_and(|m| m.page.tab == page.tab)
        {
            return;
        }
        if self.pages.len() >= MAX_PAGES {
            self.notice = Some("You can attach up to eight tabs.".into());
            cx.notify();
            return;
        }
        self.pages.retain(|p| p.tab != page.tab);
        self.pages.push(page);
        self.finish_pick(window, cx);
    }

    pub(super) fn replacement(&self, cx: &App) -> Option<(usize, Reference)> {
        if self.notice.as_deref() != Some(STALE) || self.sending || !self.active || self.private() {
            return None;
        }
        let owner = self.owner.upgrade()?;
        let shell = owner.read(cx);
        if shell.ask_profile() != Some(self.scope.profile) {
            return None;
        }
        let agents = agents::global(cx)?;
        self.pages.iter().enumerate().find_map(|(i, page)| {
            let current = shell.reference(page.tab)?;
            if current.site != page.site || current.revision == page.revision {
                return None;
            }
            agents.read(cx).reference_allowed(page.tab, cx).ok()?;
            Some((i, current))
        })
    }

    pub(super) fn reattach(&mut self, index: usize, current: &Reference, cx: &mut Context<Self>) {
        if !self
            .replacement(cx)
            .is_some_and(|(i, page)| index == i && &page == current)
        {
            cx.notify();
            return;
        }
        self.pages[index] = current.clone();
        self.invalidate();
        self.notice = None;
        self.send_direction(false, self.confirm_now, cx);
        cx.notify();
    }

    pub(super) fn choices(&self, kind: Material, cx: &App) -> Vec<Pick> {
        let Some(owner) = self.owner.upgrade() else {
            return vec![];
        };
        let shell = owner.read(cx);
        if shell.ask_profile() != Some(self.scope.profile) {
            return vec![];
        }
        let Some(a) = agents::global(cx) else {
            return vec![];
        };
        let query = self.mention_query(cx).unwrap_or_default();
        a.read(cx)
            .material_options(shell.space, kind, query)
            .into_iter()
            .filter(|pick| !self.materials.iter().any(|e| e.id == pick.id))
            .collect()
    }
    pub(super) fn suggestion(&self, cx: &App) -> Option<Pick> {
        if self.private()
            || self.menu.is_some()
            || self.sending
            || self.materials.len() >= 8
            || self.materials.iter().any(|p| p.kind == Material::Skill)
            || self.input.read(cx).composing()
        {
            return None;
        }
        let text = self.input.read(cx).text();
        if self.pages.is_empty() && text.trim().is_empty() || !self.show_access(cx) {
            return None;
        }
        let space = self.space(cx)?;
        let a = agents::global(cx)?;
        let hosts = self
            .pages
            .iter()
            .map(|p| p.site.as_str())
            .collect::<Vec<_>>();
        a.read(cx).suggested_skill(space, text, &hosts)
    }
    pub(super) fn pick_material(
        &mut self,
        choice: Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if choice.kind == Material::Project {
            self.materials.retain(|p| p.kind != Material::Project);
        }
        if self.materials.len() >= 8 {
            self.notice = Some("Remove an item before adding more.".into());
            cx.notify();
            return;
        }
        if !self.materials.contains(&choice) {
            self.materials.push(choice);
        }
        self.finish_pick(window, cx);
    }
    pub(super) fn finish_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(start) = self.mention.take() {
            self.input.update(cx, |input, cx| {
                let mut text = input.text().to_string();
                let end = input.selection().end;
                if text
                    .get(start..end)
                    .is_some_and(|s| s.starts_with(['@', '＠', '/', '$']))
                {
                    text.replace_range(start..end, "");
                    input.set_text(text.into(), start, window, cx);
                }
            });
        }
        self.menu = None;
        self.notice = None;
        self.invalidate();
        self.focus = true;
        cx.notify();
    }

    pub(super) fn draft_owner(&self, cx: &App) -> Result<Entity<Shell>, &'static str> {
        let shell = self.owner.upgrade().ok_or(CHANGED)?;
        let owner = shell.read(cx);
        if !self.active
            || owner.ask_profile() != Some(self.scope.profile)
            || matches!(self.scope.origin,Origin::Task(space) if self.agent.is_none() && owner.space!=space)
            || matches!(self.scope.origin,Origin::Tab(tab) if owner.selected!=tab)
        {
            return Err(CHANGED);
        }
        Ok(shell)
    }

    pub(super) fn validate(&self, cx: &App) -> Result<u64, &'static str> {
        let shell = self.draft_owner(cx)?;
        let owner = shell.read(cx);
        let agents = agents::global(cx).ok_or(DISABLED)?;
        let agents = agents.read(cx);
        if !agents.threads() {
            return Err("Enable tasks in Settings before sending.");
        }
        if !agents
            .allowed_profiles(agents::profiles::THREADS)
            .iter()
            .any(|p| p.id == self.scope.profile)
        {
            return Err("Allow tasks in this profile before sharing.");
        }
        let model = self.model.as_ref().ok_or(if self.models.is_empty() {
            DISABLED
        } else {
            "Choose an available model below. Your draft is still here."
        })?;
        if let Some(id) = &self.agent
            && (!agents.task_in_profile(id, owner.space)
                || agents.task(id).is_none_or(|t| t.dismissed || t.deleted)
                || agents
                    .thread_model(id)
                    .is_none_or(|current| current.0 != model.provider || current.1 != model.id))
        {
            return Err("The task’s model or profile changed. Reopen it before sharing.");
        }
        if !options(agents).contains(model) {
            return Err("This model changed. Pick an available model.");
        }
        if self.speed.as_ref().is_some_and(|speed| {
            !model.speeds.contains(speed) || speed.is_default() || !speed.has_usage_terms()
        }) || self.agent.as_ref().is_some_and(|id| {
            agents.task_speed(id) != self.speed.as_ref() || agents.task_effort(id) != self.effort
        }) {
            return Err(
                "The task’s speed or reasoning level changed. Check the model before sending.",
            );
        }
        if self
            .attached
            .iter()
            .any(|f| matches!(f.source, Attachment::Image(_)))
            && !model.images
        {
            return Err("This model cannot take images. Pick another or remove the image.");
        }
        let mut bytes = 0;
        for attachment in self.attached.iter().map(|f| &f.source) {
            if let Attachment::Project(item) = attachment {
                item.validate(self, cx)?;
            }
            if !matches!(attachment, Attachment::Image(_)) {
                bytes += attachment.size();
            }
        }
        for pick in &self.materials {
            bytes += agents.material(owner.space, pick)?.len();
        }
        bytes += self.message.as_ref().map_or(0, |m| m.text.len());
        if bytes > TOTAL_TEXT {
            return Err("Attached text exceeds 160 KB. Remove a document.");
        }
        self.message_ready(owner, cx)?;
        if let Some(message) = &self.message {
            agents.reference_allowed(message.page.tab, cx)?;
        }
        for r in &self.pages {
            if owner
                .reference(r.tab)
                .is_none_or(|now| now.site != r.site || now.revision != r.revision)
            {
                return Err(STALE);
            }
            agents::check_shared_text(&r.title)?;
            agents.reference_allowed(r.tab, cx)?;
        }
        Ok(owner.space)
    }

    pub(super) fn ready_to_send(&self, cx: &App) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if !matches!(self.voice, voice::Voice::Off) {
            return false;
        }
        !self.sending
            && self.menu != Some(Menu::WindowImage)
            && !self.input.read(cx).text().trim().is_empty()
    }

    pub(super) fn send(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        self.send_direction(
            confirmed,
            if confirmed {
                self.confirm_now
            } else {
                self.now
            },
            cx,
        );
    }

    pub(super) fn send_direction(&mut self, confirmed: bool, now: bool, cx: &mut Context<Self>) {
        if !self.ready_to_send(cx) || self.input.read(cx).composing() {
            return;
        }
        if self.run_shortcut(cx) {
            return;
        }
        self.confirm_now = now;
        let space = match self.validate(cx) {
            Ok(space) => space,
            Err(why) => {
                self.notice = Some(why.into());
                self.menu = None;
                cx.notify();
                return;
            }
        };
        if (!self.pages.is_empty()
            || !self.attached.is_empty()
            || !self.materials.is_empty()
            || self.message.is_some())
            && !confirmed
        {
            self.menu = Some(Menu::Confirm);
            self.notice = None;
            cx.notify();
            return;
        }
        self.menu = None;
        self.notice = None;
        self.sending = true;
        let version = self.version;
        let prompt = self.input.read(cx).text().to_string();
        let Some(agents) = agents::global(cx) else {
            self.sending = false;
            return;
        };
        let linked = agents.read(cx).check_linked(space, &self.materials, cx);
        let reads = self
            .pages
            .iter()
            .map(|page| agents.update(cx, |agents, cx| agents.read_attachment(page.tab, cx)))
            .collect::<Result<Vec<_>, _>>();
        let Ok(reads) = reads else {
            self.sending = false;
            self.notice = Some(STALE.into());
            cx.notify();
            return;
        };
        cx.spawn(async move |editor, cx| {
            let texts = futures::future::join_all(reads)
                .await
                .into_iter()
                .map(|value| value.unwrap_or(Err(STALE)))
                .collect::<Result<Vec<_>, _>>();
            let texts = if let Some(check) = linked {
                check.await.and(texts)
            } else {
                texts
            };
            _ = editor.update(cx, |editor, cx| {
                if !editor.sending
                    || !editor.active
                    || editor.version != version
                    || editor.input.read(cx).text() != prompt
                {
                    return;
                }
                editor.sending = false;
                let send = texts.and_then(|texts| editor.submit(&prompt, texts, now, cx));
                match send {
                    Ok(id) => {
                        if editor.context_bar() {
                            let owner = editor.owner.clone();
                            let me = cx.entity();
                            let scope = editor.scope;
                            let key = (scope.profile, id.clone());
                            cx.defer(move |cx| {
                                _ = owner.update(cx, |shell, cx| {
                                    if me.read(cx).active {
                                        shell.set_new_tab(false, cx);
                                    }
                                    let sessions = &mut shell.desktop.ask;
                                    if sessions.drafts.get(&scope) == Some(&me) {
                                        sessions.drafts.remove(&scope);
                                    }
                                    sessions.threads.insert(key, me);
                                    cx.notify();
                                })
                            });
                        }
                        editor.agent = Some(id);
                        editor.pages.clear();
                        editor.attached.clear();
                        editor.message = None;
                        editor.materials.clear();
                        editor.clear = Some(prompt);
                        editor.menu = None;
                        editor.notice = None;
                        editor.scroll.scroll_to_bottom();
                    }
                    Err(why) => editor.notice = Some(why.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn submit(
        &mut self,
        prompt: &str,
        texts: Vec<String>,
        now: bool,
        cx: &mut Context<Self>,
    ) -> Result<String, &'static str> {
        let space = self.validate(cx)?;
        let model = self.model.as_ref().ok_or(DISABLED)?;
        let mut materials = Vec::new();
        let mut pictures = Vec::new();
        let mut remaining = TOTAL_TEXT;
        for added in self.attached.iter().map(|f| &f.source) {
            match added {
                Attachment::Document(name, body) => {
                    remaining = remaining.saturating_sub(body.len());
                    materials.push(serde_json::json!({"document":name,"text":body.as_ref()}));
                }
                Attachment::Project(item) => {
                    remaining = remaining.saturating_sub(item.text.len());
                    let source = if item.task() {
                        "Selected project task excerpt"
                    } else {
                        item.label()
                    };
                    materials
                        .push(serde_json::json!({"document":source,"text":item.text.as_ref()}));
                }
                Attachment::Image(pic) => pictures.push(pic.clone()),
            }
        }
        if let Some(message) = self.message_material() {
            remaining = remaining.saturating_sub(self.message.as_ref().map_or(0, |m| m.text.len()));
            materials.push(message);
        }
        let entity = agents::global(cx).ok_or(DISABLED)?;
        for pick in &self.materials {
            let body = entity.read(cx).material(space, pick)?;
            remaining = remaining.saturating_sub(body.len());
            materials
                .push(serde_json::json!({"kind":pick.kind.name(),"name":pick.name,"text":body}));
        }
        for (page, text) in self.pages.iter().zip(texts) {
            let max = TEXT_LIMIT.min(remaining);
            if max == 0 {
                return Err("There is too much context. Remove an attachment.");
            }
            let clip = &text[..text.floor_char_boundary(max.min(text.len()))];
            remaining -= clip.len();
            materials.push(serde_json::json!({"site":page.site,"title":page.title.as_ref(),"text":clip,"truncated":clip.len()<text.len()}));
        }
        let reference = if materials.is_empty() {
            String::new()
        } else {
            serde_json::Value::Array(materials).to_string()
        };
        entity.update(cx, |agents, cx| {
            let agent = if let Some(id) = &self.agent {
                agents.require_explicit_return(id);
                agents.send_from_composer(id, prompt, &reference, pictures, now, cx)?;
                id.clone()
            } else {
                let cli = Cli::from_id(&model.provider);
                let road = match cli {
                    Some(cli) => cli.into(),
                    None => agents
                        .loop_road(&model.provider, Some(&model.id))
                        .ok_or(DISABLED)?,
                };
                let start = Start {
                    tier: self.tier,
                    model: Some(model.id.clone()),
                    effort: self.effort.map(String::from),
                    speed: self.speed.clone(),
                    pictures,
                    ..Default::default()
                };
                let id = agents
                    .start_with_context(road, prompt, None, space, start, &reference, cx)
                    .ok_or("Couldn’t start a task. Your draft is still here.")?;
                agents.require_explicit_return(&id);
                if let Some(cli) = cli {
                    agents.remember_start(
                        space,
                        cli,
                        self.tier,
                        Some(model.id.clone()),
                        self.effort,
                    );
                }
                id
            };
            for page in &self.pages {
                agents.record_reference(&agent, page.tab, cx);
            }
            if let Some(message) = &self.message {
                agents.record_reference(&agent, message.page.tab, cx);
            }
            for item in &self.materials {
                agents.record_material(&agent, item, cx);
            }
            for item in &self.attached {
                if let Attachment::Project(source) = &item.source {
                    agents.record_project_reference(&agent, source.task(), cx);
                }
            }
            if self.agent.is_none() {
                let project = self
                    .materials
                    .iter()
                    .find(|p| p.kind == Material::Project)
                    .map(|p| p.id.clone());
                _ = agents.organize(space, &agent, Organization::Move(project), cx);
            }
            Ok(agent)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_shortcuts_follow_only_the_new_character_and_keep_the_caret() {
        for (insert, menu) in [
            ("@", Menu::Tabs),
            ("＠", Menu::Tabs),
            ("/", Menu::Library(Material::Skill)),
            ("$", Menu::Library(Material::Skill)),
        ] {
            let prefix = "要約する ";
            let before = format!("{prefix} tomorrow");
            let text = format!("{prefix}{insert} tomorrow");
            let cursor = prefix.len() + insert.len();
            let trigger = PromptTrigger::typed(&before, &text, cursor).unwrap();
            assert!(trigger.menu == menu);
            assert_eq!(trigger.at, prefix.len());
            assert!(trigger.current(&text, cursor));
            assert!(!trigger.current(&text, text.len()));
            assert!(!trigger.current(&before, cursor));
            assert!(PromptTrigger::typed("", &text, cursor).is_none());
            assert!(PromptTrigger::typed(&text, &text, cursor).is_none());
        }
        assert!(PromptTrigger::typed("hello", "hello@", 6).is_none());
        assert!(PromptTrigger::typed("notes", "notes/", 6).is_none());
        assert!(PromptTrigger::typed("", "@", 1).is_some());
        assert!(PromptTrigger::typed("", "/", 1).is_some());
    }

    #[test]
    fn references_never_export_url_credentials_parameters_or_local_paths() {
        assert_eq!(
            allowed_address("https://docs.test/private?chapter=abc#page").as_deref(),
            Some("docs.test")
        );
        for url in [
            "https://name:password@docs.test",
            "chrome://password-manager",
            "file:///Users/private",
            "about:blank",
            "javascript:42",
            "https://docs.test/private?key=abc#token",
            "https://docs.test/oauth/callback?code=abc",
            "https://docs.test/%6cogin",
        ] {
            assert!(allowed_address(url).is_none(), "{url}");
        }
    }

    #[test]
    fn credentials_and_hidden_entries_are_excluded_from_documents() {
        for file in [
            "secrets.txt",
            "token.json",
            "Cookies",
            "id_ed25519",
            "passwords.csv",
            ".env",
        ] {
            assert!(file_name(Path::new(file)).is_err());
        }
        assert!(file_name(Path::new("draft.md")).is_ok());
    }

    #[test]
    fn folder_copies_are_flat_bounded_and_independent_of_the_originals() {
        let dir = files::test_folders().join(format!("copies-{}", getrandom::u64().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let write = |name: &str, body: &str| std::fs::write(dir.join(name), body).unwrap();
        std::fs::create_dir(dir.join("nested")).unwrap();
        write("nested/child.md", "stay here");
        write("agenda.md", "first draft");
        write("too-large.txt", &"x".repeat(TEXT_LIMIT + 1));
        write("secret-token.txt", "stay here");
        write("notes.md", "second note");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("notes.md"), dir.join("alias.md")).unwrap();

        let (copies, skipped) = files_in(vec![dir.clone()], true);
        assert_eq!(skipped, 3 + usize::from(cfg!(unix)));
        assert_eq!(copies.len(), 2);
        write("agenda.md", "changed");
        assert!(matches!(&copies[0], Attachment::Document(name, body)
            if name == "agenda.md" && body.as_ref() == "first draft"));
        assert_eq!(copies[1].label(), "notes.md · 1 KB");

        for i in 0..MAX_FILES {
            write(&format!("extra-{i}.txt"), "one line");
        }
        let (limited, omitted) = files_in(vec![dir.clone()], true);
        assert_eq!(limited.len(), MAX_FILES);
        assert_eq!(omitted, skipped + 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn removing_one_folder_pick_leaves_same_name_and_individual_files_alone() {
        let first = std::rc::Rc::<str>::from("Notes");
        let other = std::rc::Rc::<str>::from("Notes");
        let mut files = [
            Some(first.clone()),
            None,
            Some(other.clone()),
            Some(first.clone()),
        ]
        .into_iter()
        .map(|folder| Attached {
            source: Attachment::Document("note.txt".into(), "same".into()),
            folder,
        })
        .collect::<Vec<_>>();
        files.retain(|file| !file.from_folder(&first));
        assert_eq!(files.len(), 2);
        assert!(files[0].folder.is_none());
        assert!(files[1].from_folder(&other));
    }
}
