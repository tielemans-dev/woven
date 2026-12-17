use super::*;
use crate::agents::library::skills::Activation;
use std::{
    io::Write,
    path::{Path, PathBuf},
};

type Error = &'static str;
const BAD: Error = "Use SKILL.md with a name, optional single-line description, keywords, sites and resources. Put instructions after the closing --- line.";
const RESOURCE: Error = "Use only relative Markdown or text resources inside this folder. Links and hidden paths aren’t imported.";
const FIELD: Error = "SKILL.md can set name, description, keywords, sites, resources and disabled once each. Remove other fields such as tools or scripts.";
const LARGE: Error = "Combined skill contents exceed 64 KB.";
const MAX_BODY: usize = 64 * 1024;

#[derive(Default)]
pub(super) struct Draft {
    pub name: String,
    pub body: String,
    pub options: Activation,
}
pub(super) struct Fields {
    desc: Entity<TextInput>,
    words: Entity<TextInput>,
    sites: Entity<TextInput>,
    off: bool,
    pub(super) status: Option<Error>,
}
impl Fields {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            desc: input(cx, "Skill description", "Short description"),
            words: input(
                cx,
                "Trigger keywords",
                "Keywords or phrases separated by commas",
            ),
            sites: input(cx, "Website patterns", "example.org, *.example.org"),
            off: false,
            status: None,
        }
    }
    pub(super) fn set(&mut self, options: &Activation, w: &Window, cx: &mut App) {
        fill(&self.desc, &options.description, w, cx);
        fill(&self.words, &options.words.join(", "), w, cx);
        fill(&self.sites, &options.sites.join(", "), w, cx);
        self.off = options.disabled;
    }
    pub(super) fn options(&self, cx: &App) -> Result<Activation, Error> {
        Activation::parse(
            self.desc.read(cx).text(),
            self.words.read(cx).text(),
            self.sites.read(cx).text(),
            self.off,
        )
    }
    pub(super) fn ui(&self, t: &'static Theme) -> AnyElement {
        div().flex().flex_none().flex_col().gap(px(8.))
            .when(self.off, |el|el.child(note(t,"This skill is disabled. Save it, then choose Enable to use it in Ask.")))
            .child(field(t,"skill-description","Description",&self.desc))
            .child(line().child(title("Suggest in Ask")))
            .child(note(t,"Leave both fields empty for manual use. Suggestions stay local until you attach and send."))
            .child(field(t,"skill-words","Trigger keywords",&self.words))
            .child(field(t,"skill-sites","Website patterns",&self.sites)).into_any_element()
    }
}

fn scalar(value: &str) -> Result<String, Error> {
    let value = value.trim();
    if value.starts_with('"') {
        serde_json::from_str::<String>(value).map_err(|_| BAD)
    } else if value.starts_with('\'') {
        let inner = value
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .ok_or(BAD)?;
        if inner.replace("''", "").contains('\'') {
            return Err(BAD);
        }
        Ok(inner.replace("''", "'"))
    } else if (value.starts_with(['[', '{', '|', '>', '&', '*', '!', '@', '`', '%'])
        && !value.starts_with("*."))
        || value.contains(" #")
    {
        Err(BAD)
    } else {
        Ok(value.into())
    }
}
fn parse(input: &str) -> Result<(Draft, Vec<String>), Error> {
    let source = input.replace("\r\n", "\n");
    let (meta, body) = source
        .trim_start_matches('\u{feff}')
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .ok_or(BAD)?;
    if meta.len() > 4096 || body.trim().is_empty() {
        return Err(BAD);
    }
    let mut list = std::collections::BTreeMap::new();
    for line in meta.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(':').ok_or(BAD)?;
        if !matches!(
            key,
            "name" | "description" | "keywords" | "sites" | "resources" | "disabled"
        ) {
            return Err(FIELD);
        }
        if list.insert(key, scalar(value)?).is_some() {
            return Err(FIELD);
        }
    }
    let take = |key: &str| list.get(key).map_or("", String::as_str);
    let name = take("name").trim();
    if name.chars().count() > 96
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|part| matches!(part.trim(), "" | "." | ".."))
    {
        return Err(BAD);
    }
    let disabled = match take("disabled") {
        "" | "false" => false,
        "true" => true,
        _ => return Err(BAD),
    };
    let options = Activation::parse(
        take("description"),
        take("keywords"),
        take("sites"),
        disabled,
    )?;
    let fields = take("resources")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    if fields.len() > 16 {
        return Err("Choose up to 16 supporting text documents.");
    }
    if fields
        .iter()
        .enumerate()
        .any(|(i, a)| fields[..i].iter().any(|b| a.eq_ignore_ascii_case(b)))
    {
        return Err(RESOURCE);
    }
    Ok((
        Draft {
            name: name.into(),
            body: body.into(),
            options,
        },
        fields,
    ))
}
fn portable(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.as_bytes()[3].is_ascii_digit());
    !part.is_empty() && part.len()<=255 && !part.starts_with('.') && !part.ends_with(['.',' ']) && !reserved
        && !part.chars().any(|c|c.is_control() || matches!(c,'\\'|':'|'<'|'>'|'"'|'|'|'?'|'*'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn relative(raw: &str) -> Result<&Path, Error> {
    if raw.split('/').any(|part| !portable(part)) {
        return Err(RESOURCE);
    }
    let path = Path::new(raw);
    if !path
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown" | "txt"))
    {
        return Err(RESOURCE);
    }
    Ok(path)
}

struct Package {
    root: PathBuf,
    #[cfg(unix)]
    folder: agents::files::resolve::Held,
}

impl Package {
    fn open(path: &Path, never: &agents::files::Never) -> Result<Self, Error> {
        let root = path
            .parent()
            .ok_or(RESOURCE)?
            .canonicalize()
            .map_err(|_| RESOURCE)?
            .join(path.file_name().ok_or(RESOURCE)?);
        if agents::files::never_grantable(&root, never) {
            return Err(RESOURCE);
        }
        #[cfg(unix)]
        let folder = {
            use agents::files::resolve::{self, For, Kind};
            let found =
                resolve::resolve(&root, For::Read, &Default::default()).map_err(|_| RESOURCE)?;
            if found.through_link || !found.still_named() {
                return Err(RESOURCE);
            }
            found
                .target
                .filter(|h| h.kind == Kind::Folder)
                .ok_or(RESOURCE)?
        };
        #[cfg(not(unix))]
        let root = root.canonicalize().map_err(|_| RESOURCE)?;
        Ok(Self {
            root,
            #[cfg(unix)]
            folder,
        })
    }

    fn read(
        &self,
        member: &Path,
        never: &agents::files::Never,
        max: usize,
    ) -> Result<String, Error> {
        let path = self.root.join(member);
        crate::local_files::file_name(&path)?;
        if agents::files::never_grantable(&path, never) {
            return Err(RESOURCE);
        }
        #[cfg(unix)]
        let bytes = {
            let file = self
                .folder
                .open_relative_file(member)
                .map_err(|_| RESOURCE)?;
            crate::local_files::read_bounded(file, max)?
        };
        #[cfg(not(unix))]
        let bytes = {
            let check = || {
                let mut here = self.root.clone();
                for part in member.components() {
                    here.push(part);
                    if here.symlink_metadata().map_err(|_| RESOURCE)?.is_symlink() {
                        return Err(RESOURCE);
                    }
                }
                let real = here.canonicalize().map_err(|_| RESOURCE)?;
                if real != path || !real.starts_with(&self.root) {
                    return Err(RESOURCE);
                }
                Ok(())
            };
            check()?;
            let result = crate::local_files::read_local_bytes(&path, never, max)?;
            check()?;
            result
        };
        crate::local_files::text_document(bytes)
    }
}

pub(super) fn import(path: &Path, skill: bool) -> Result<Draft, Error> {
    if !skill {
        let (name, body) = ask::import_text(path)?;
        return Ok(Draft {
            name,
            body,
            ..Default::default()
        });
    }
    let meta = path.symlink_metadata().map_err(|_| BAD)?;
    if meta.is_symlink() {
        return Err(RESOURCE);
    }
    let never = agents::files::Never::here(None);
    let package = meta
        .is_dir()
        .then(|| Package::open(path, &never))
        .transpose()?;
    let file_limit = MAX_BODY + 4096 + 16;
    let body = if let Some(folder) = &package {
        folder.read(Path::new("SKILL.md"), &never, file_limit)?
    } else {
        let filename = crate::local_files::file_name(path)?;
        relative(&filename)?;
        let bytes = crate::local_files::read_local_bytes(path, &never, file_limit)?;
        crate::local_files::text_document(bytes)?
    };
    if package.is_none() && !body.trim_start_matches('\u{feff}').starts_with("---") {
        if body.len() > MAX_BODY {
            return Err(LARGE);
        }
        let name = path
            .file_stem()
            .and_then(|v| v.to_str())
            .ok_or(BAD)?
            .to_owned();
        return Ok(Draft {
            name,
            body,
            ..Default::default()
        });
    }
    let (mut draft, resources) = parse(&body)?;
    if draft.body.len() > MAX_BODY {
        return Err(LARGE);
    }
    for name in resources {
        let folder = package
            .as_ref()
            .ok_or("Select the skill folder to review its supporting files.")?;
        let resource = relative(&name)?;
        if resource
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.eq_ignore_ascii_case("SKILL.md"))
        {
            return Err(RESOURCE);
        }
        let body = folder.read(resource, &never, MAX_BODY)?;
        draft.body.push_str(&format!("\n\n### {name}\n\n{body}"));
        if draft.body.len() > MAX_BODY {
            return Err(LARGE);
        }
    }
    Ok(draft)
}
fn markdown(name: &str, body: &str, options: &Activation) -> String {
    let quote = |text: &str| serde_json::to_string(text).unwrap_or_default();
    let off = if options.disabled {
        "disabled: true\n"
    } else {
        ""
    };
    format!(
        "---\nname: {}\ndescription: {}\nkeywords: {}\nsites: {}\n{off}---\n{}",
        quote(name),
        quote(&options.description),
        quote(&options.words.join(", ")),
        quote(&options.sites.join(", ")),
        body
    )
}
fn export(path: &Path, text: &str) -> Result<(), Error> {
    if !path.is_absolute()
        || path
            .extension()
            .and_then(|v| v.to_str())
            .is_none_or(|v| !v.eq_ignore_ascii_case("md"))
    {
        return Err("Choose a new Markdown file ending in .md.");
    }
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Couldn’t create a file. Choose a new name in a writable folder.")?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "The export may be incomplete.")
}

impl LibraryView {
    pub(super) fn set_builtin(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let Some(owner) = self.owner.as_deref() else {
            return;
        };
        let space = self.space(cx);
        self.error = a
            .update(cx, |a, cx| a.set_builtin(space, owner, name, on, cx))
            .err();
        cx.notify();
    }
    pub(super) fn skill_actions(
        &self,
        t: &'static Theme,
        name: &str,
        body: &str,
        options: &Activation,
        cx: &Context<Self>,
    ) -> AnyElement {
        let text = markdown(name, body, options);
        let copy = text.clone();
        let data = name.to_string();
        line()
            .child(
                button("skill-copy", t, "Copy Markdown", Weight::Plain).on_press(cx.listener(
                    move |me, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        me.skill.status = Some("Copied the skill to the clipboard.");
                        cx.notify();
                    },
                )),
            )
            .child(
                button("skill-export", t, "Save file…", Weight::Plain).on_press(cx.listener(
                    move |me, _, _, cx| {
                        let suggested = format!("{}.md", data.replace(['/', ':', '\\'], "-"));
                        let home = std::env::var_os("HOME")
                            .map(PathBuf::from)
                            .unwrap_or_default();
                        if agents::personal::private_test() {
                            me.error =
                                Some("The system save dialog is disabled in this test session.");
                            cx.notify();
                            return;
                        }
                        let pick = cx.prompt_for_new_path(&home, Some(&suggested));
                        let payload = text.clone();
                        let owner = me.owner.clone();
                        cx.spawn(async move |view, cx| {
                            let Some(path) = pick.await.ok().and_then(Result::ok).flatten() else {
                                return;
                            };
                            let active = view
                                .update(cx, |me, cx| {
                                    me.owner == owner
                                        && agents::global(cx).is_some_and(|a| {
                                            a.read(cx).library_profile(me.space(cx)).ok() == owner
                                        })
                                })
                                .unwrap_or(false);
                            if !active {
                                return;
                            }
                            let result = cx
                                .background_executor()
                                .spawn(async move { export(&path, &payload) })
                                .await;
                            _ = view.update(cx, |me, cx| {
                                match result {
                                    Ok(()) => {
                                        me.skill.status =
                                            Some("Saved the skill as a local Markdown file.")
                                    }
                                    Err(e) => me.error = Some(e),
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    },
                )),
            )
            .children(self.skill.status.map(|msg| note(t, msg)))
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn folder() -> PathBuf {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).unwrap();
        let root = crate::agents::files::test_folders().join(format!(
            "{}-skill-{:x}",
            crate::product::PRODUCT,
            u64::from_ne_bytes(bytes)
        ));
        std::fs::create_dir(&root).unwrap();
        root
    }
    #[test]
    fn package_preserves_quoted_metadata_rejects_programs_and_relative_escape() {
        let a = Activation::parse("Notes \"v1\"", "price, output", "*.example.org", false).unwrap();
        let text = markdown("A:B", "Use the page.", &a);
        let (d, refs) = parse(&text).unwrap();
        assert_eq!(
            (d.name.as_str(), d.options, d.body.as_str()),
            ("A:B", a, "Use the page.")
        );
        assert!(refs.is_empty());
        assert!(parse("---\nname: bad\nrun: file\n---\nbody").is_err());
        assert!(parse("---\nname: first\nname: second\n---\nbody").is_err());
        for path in [
            "../bad.txt",
            "/a.md",
            "file://test.md",
            ".env",
            "foo\\bad.md",
        ] {
            assert!(relative(path).is_err());
        }
    }
    #[test]
    fn export_round_trips_disabled_folder_names_and_existing_manifests() {
        let off = Activation::parse(
            "Weekly review",
            "review, recap",
            "*.example.org, example.net",
            true,
        )
        .unwrap();
        let text = markdown("Work/Review", "Line one\n---\n\nLine two\n", &off);
        assert!(text.contains("\ndisabled: true\n"));
        let (d, _) = parse(&text).unwrap();
        assert_eq!(
            (d.name.as_str(), &d.options, d.body.as_str()),
            ("Work/Review", &off, "Line one\n---\n\nLine two\n")
        );
        let on = Activation {
            disabled: false,
            ..off
        };
        assert!(!markdown("Plain", "Body", &on).contains("disabled"));
        assert!(
            !parse(&markdown("Plain", "Body", &on))
                .unwrap()
                .0
                .options
                .disabled
        );
        let (d,refs)=parse("\u{feff}---\r\n# notes\r\nname: Outline\r\ndescription: It's 'fine'\r\nsites: *.example.org\r\nkeywords: 'it''s, agenda'\r\nresources: a.md, docs/b.txt\r\n---\r\nBody\r\n").unwrap();
        assert_eq!(
            (
                d.name.as_str(),
                d.options.description.as_str(),
                d.options.words.clone(),
                d.body.as_str()
            ),
            (
                "Outline",
                "It's 'fine'",
                vec!["it's".to_string(), "agenda".into()],
                "Body\n"
            )
        );
        assert_eq!(refs, ["a.md", "docs/b.txt"]);
    }
    #[test]
    fn unsupported_manifest_shapes_fail_clearly() {
        assert_eq!(
            parse("---\nname: x\nallowed-tools: Bash\n---\nbody").err(),
            Some(FIELD)
        );
        assert_eq!(
            parse("---\nname: x\ndisabled: true\ndisabled: false\n---\nbody").err(),
            Some(FIELD)
        );
        for bad in [
            "---\nname: x\nresources:\n  - a.md\n---\nbody",
            "---\nname: x\ndescription: |\n  long\n---\nbody",
            "---\nname: x\ndescription: [a, b]\n---\nbody",
            "---\nname: x # trailing comment\n---\nbody",
            "---\nname: 'x'y'\n---\nbody",
            "---\nname: \"x\" extra\n---\nbody",
            "---\nname: x\ndisabled: yes\n---\nbody",
            "---\nname: a/../b\n---\nbody",
            "---\nname: \n---\nbody",
            "---\nname: x\n---\n   \n",
            "---\nname: x\nbody without closing line",
            "---\nname: x\nresources: a.md, A.md\n---\nbody",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn resource_paths_must_be_portable() {
        for ok in ["a.md", "notes 1.txt", "docs", "Ünïcode.md"] {
            assert!(portable(ok), "{ok}");
        }
        for bad in [
            "",
            "..",
            ".hidden",
            "a<b.md",
            "a>b.md",
            "a|b.md",
            "a?b.md",
            "a*b.md",
            "a\"b.md",
            "C:",
            "CON",
            "con.md",
            "Com1.txt",
            "LPT9",
            "nul.txt",
            "dir ",
            "name.",
            "a\u{202e}dm.txt",
            "tab\tname.md",
            &"x".repeat(256),
        ] {
            assert!(!portable(bad), "{bad:?}");
        }
        for path in ["a//b.md", "docs/", "/docs/a.md", "docs/../a.md", "C:/a.md"] {
            assert!(relative(path).is_err(), "{path}");
        }
    }
    #[test]
    fn imported_folders_flatten_only_declared_text_and_never_follow_links() {
        let root = folder();
        std::fs::write(
            root.join("SKILL.md"),
            "---\nname: Outline\ndescription: Agenda\nresources: sample.md\n---\nUse sample",
        )
        .unwrap();
        std::fs::write(root.join("sample.md"), "Meet at nine").unwrap();
        std::fs::write(root.join("private.md"), "private entry").unwrap();
        let draft = import(&root, true).unwrap();
        assert!(draft.body.contains("Meet at nine") && !draft.body.contains("private entry"));
        let dest = root.join("out.md");
        export(&dest, "test").unwrap();
        assert!(export(&dest, "overwrite").is_err());
        #[cfg(unix)]
        {
            std::fs::remove_file(root.join("sample.md")).unwrap();
            std::os::unix::fs::symlink(&dest, root.join("sample.md")).unwrap();
            assert!(import(&root, true).is_err());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn nested_text_resources_round_trip_and_any_bad_resource_fails_the_whole_import() {
        let root = folder();
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/guide.md"), "# Guide\n\nStep one").unwrap();
        std::fs::write(root.join("terms.txt"), "Plain words").unwrap();
        std::fs::write(root.join("run.sh"), "echo hi").unwrap();
        std::fs::write(root.join(".env"), "KEY=1").unwrap();
        let manifest = |resources: &str| {
            std::fs::write(root.join("SKILL.md"),format!("---\nname: \"Docs/Guide\"\ndisabled: true\nresources: {resources}\n---\nFollow the guide.")).unwrap()
        };
        manifest("docs/guide.md, terms.txt");
        let draft = import(&root, true).unwrap();
        assert_eq!(
            draft.body,
            "Follow the guide.\n\n### docs/guide.md\n\n# Guide\n\nStep one\n\n### terms.txt\n\nPlain words"
        );
        assert!(draft.options.disabled);
        let dest = root.join("Docs-Guide.md");
        export(&dest, &markdown(&draft.name, &draft.body, &draft.options)).unwrap();
        let again = import(&dest, true).unwrap();
        assert_eq!(
            (again.name, again.body, again.options),
            (
                draft.name.clone(),
                draft.body.clone(),
                draft.options.clone()
            )
        );
        let first = std::fs::read(&dest).unwrap();
        assert!(export(&dest, "replaced").is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), first);
        for path in [root.join("x.txt"), PathBuf::from("relative.md")] {
            assert!(export(&path, "t").is_err());
        }
        for bad in [
            "terms.txt, missing.md",
            "terms.txt, run.sh",
            "terms.txt, .env",
            "terms.txt, docs",
            "terms.txt, SKILL.md",
            "terms.txt, skill.md",
            "terms.txt, ../SKILL.md",
            "terms.txt, terms.txt",
        ] {
            manifest(bad);
            assert!(import(&root, true).is_err(), "{bad}");
        }
        manifest("terms.txt");
        assert!(import(&root.join("SKILL.md"), true).is_err());
        #[cfg(unix)]
        {
            let outside = folder();
            std::fs::write(outside.join("guide.md"), "outside").unwrap();
            std::fs::remove_dir_all(root.join("docs")).unwrap();
            std::os::unix::fs::symlink(&outside, root.join("docs")).unwrap();
            manifest("docs/guide.md");
            assert_eq!(import(&root, true).err(), Some(RESOURCE));
            let linked = outside.join("linked");
            std::os::unix::fs::symlink(&root, &linked).unwrap();
            assert!(import(&linked, true).is_err());
            let _ = std::fs::remove_dir_all(&outside);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn a_full_sized_skill_round_trips_with_its_metadata() {
        let root = folder();
        let body = "h".repeat(MAX_BODY);
        let options = Activation::parse(
            "A full length weekly review",
            "reports",
            "example.org",
            true,
        )
        .unwrap();
        let file = root.join("weekly.md");
        export(&file, &markdown("Reports/Weekly", &body, &options)).unwrap();
        let draft = import(&file, true).unwrap();
        assert_eq!((draft.body, draft.options), (body, options));
        std::fs::write(&file, "x".repeat(MAX_BODY + 1)).unwrap();
        assert_eq!(import(&file, true).err(), Some(LARGE));
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn plain_markdown_imports_as_instructions_and_oversized_bodies_are_refused() {
        let root = folder();
        std::fs::write(root.join("Checklist.md"), "Just steps").unwrap();
        let d = import(&root.join("Checklist.md"), true).unwrap();
        assert_eq!(
            (d.name.as_str(), d.body.as_str(), d.options.disabled),
            ("Checklist", "Just steps", false)
        );
        std::fs::write(
            root.join("SKILL.md"),
            format!(
                "---\nname: Big\nresources: big.md\n---\n{}",
                "a".repeat(40 * 1024)
            ),
        )
        .unwrap();
        std::fs::write(root.join("big.md"), "b".repeat(30 * 1024)).unwrap();
        assert_eq!(import(&root, true).err(), Some(LARGE));
        let _ = std::fs::remove_dir_all(&root);
    }
}
