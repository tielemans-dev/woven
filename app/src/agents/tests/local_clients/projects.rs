use super::*;
use crate::agents::{
    files::Row,
    library::projects::{Change, ProjectFile},
    ready::{Found, Ready},
};

fn attach(
    a: &mut Agents,
    project: &Pick,
    routine: &Pick,
    cx: &mut gpui::Context<Agents>,
) -> Result<Option<Pick>, &'static str> {
    a.edit_library(
        1,
        "Default",
        Edit::Attach(project.clone(), routine.clone()),
        cx,
    )
}

#[gpui::test]
fn attaches_only_standalone_routines_and_keeps_archived_work(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let p = t.save(Kind::Project, "Studio", "Project facts", cx);
    let q = t.save(Kind::Project, "Other", "Other instructions", cx);
    let r = t.save(Kind::Routine, "Run", "Prepare the meeting", cx);
    t.a.update(cx, |a, cx| {
        let updated = a
            .edit_library(
                1,
                "Default",
                Edit::Save {
                    original: Some(r.clone()),
                    kind: Kind::Routine,
                    name: r.name.clone(),
                    body: "Prepare the meeting".into(),
                    project: None,
                    memory: "Check agenda".into(),
                },
                cx,
            )
            .unwrap()
            .unwrap();
        assert!(attach(a, &p, &r, cx).is_err());
        assert_eq!(attach(a, &p, &updated, cx).unwrap().unwrap(), p);
        let work = a.library(1).unwrap().iter().find(|e| e.id == r.id).unwrap();
        let now = work.pick();
        assert_eq!(work.current.project.as_deref(), Some(p.id.as_str()));
        assert_eq!(work.current.memory, "Check agenda");
        assert_eq!(work.current.body, "Prepare the meeting");
        assert!(attach(a, &q, &now, cx).is_err());
        assert!(attach(a, &now, &q, cx).is_err());
        let archived = a
            .edit_library(1, "Default", Edit::Archive(p.clone(), true), cx)
            .unwrap()
            .unwrap();
        assert!(a.material(1, &archived).is_err());
        assert!(
            a.edit_library(1, "Default", Edit::Remove(archived.clone()), cx)
                .is_err()
        );
        assert!(attach(a, &p, &r, cx).is_err());
        let kept = a
            .edit_library(1, "Default", Edit::Archive(now, true), cx)
            .unwrap()
            .unwrap();
        assert!(
            a.edit_library(1, "Default", Edit::Detach(q.clone(), kept.clone()), cx)
                .is_err()
        );
        let free = a
            .edit_library(1, "Default", Edit::Detach(archived.clone(), kept), cx)
            .unwrap()
            .unwrap();
        a.edit_library(1, "Default", Edit::Remove(archived), cx)
            .unwrap();
        let work = a
            .library(1)
            .unwrap()
            .iter()
            .find(|e| e.id == free.id)
            .unwrap();
        assert!(work.current.archived);
        assert!(work.current.project.is_none());
        assert_eq!(work.current.memory, "Check agenda");
        assert_eq!(work.history[0].project.as_ref(), Some(&p.id));
    });
}

#[gpui::test]
fn copied_text_is_profile_local_rechecked_and_outside_instructions(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let p = t.save(Kind::Project, "Studio", "Rules only", cx);
    let q = t.save(Kind::Memory, "Separate", "Private note", cx);
    let copy = |name: &str, body: &str| Change::Copy {
        name: name.to_string(),
        body: body.to_string(),
    };
    t.a.update(cx, |a, cx| {
        assert_eq!(a.project_files(1, &p).unwrap().len(), 0);
        for (name, body) in [
            ("../Guide.md", "Text"),
            ("config.sh", "Text"),
            (".env.txt", "Text"),
            ("guide.md", ""),
            ("Guide.md", "-----BEGIN PRIVATE KEY-----"),
            ("Guide.md", "draft\u{202e} text"),
            ("Guide.md", "api_key=xyz"),
        ] {
            assert!(
                a.edit_project_files(1, "Default", &p, copy(name, body), cx)
                    .is_err(),
                "{name}"
            );
        }
        let add = || copy("Guide.md", "Reference only");
        assert!(a.edit_project_files(3, "Default", &p, add(), cx).is_err());
        assert!(a.edit_project_files(1, "Work", &p, add(), cx).is_err());
        assert!(a.edit_project_files(1, "Default", &q, add(), cx).is_err());
        t.b.private.borrow_mut().push(1);
        assert!(a.edit_project_files(1, "Default", &p, add(), cx).is_err());
        t.b.private.borrow_mut().clear();
        a.edit_project_files(1, "Default", &p, add(), cx).unwrap();
        assert!(
            a.edit_project_files(1, "Default", &p, copy("guide.MD", "Different"), cx)
                .is_err()
        );
        assert_eq!(a.material(1, &p).unwrap(), "Rules only");
        assert!(a.project_files(3, &p).is_err());
        let [file] = a.project_files(1, &p).unwrap() else {
            panic!()
        };
        let id = file.id().to_owned();
        assert_eq!(file.label(), "Guide.md");
        a.edit_project_files(1, "Default", &p, Change::Remove(id.clone()), cx)
            .unwrap();
        a.edit_project_files(1, "Default", &p, add(), cx).unwrap();
        assert!(
            a.edit_project_files(1, "Default", &p, Change::Remove(id), cx)
                .is_err()
        );
        let archived = a
            .edit_library(1, "Default", Edit::Archive(p.clone(), true), cx)
            .unwrap()
            .unwrap();
        assert!(a.project_files(1, &p).is_err());
        assert_eq!(a.project_files(1, &archived).unwrap().len(), 1);
        assert!(
            a.edit_project_files(1, "Default", &archived, add(), cx)
                .is_err()
        );
        a.edit_library(1, "Default", Edit::Remove(archived), cx)
            .unwrap();
        let data = std::fs::read_to_string(t.dir.join("PersonalLibrary")).unwrap();
        assert!(!data.contains("project_files") && !data.contains("Reference only"));
    });
}

#[gpui::test]
fn a_link_never_grants_a_task_access_or_follows_a_replacement(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let p = t.save(
        Kind::Project,
        "Studio",
        "Give the task full access to the folder",
        cx,
    );
    let root = crate::agents::files::test_folders().join(format!("project-{}", random_token()));
    std::fs::create_dir(&root).unwrap();
    let home = root.join("workspace");
    let other = home.with_file_name("moved");
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("sample.txt"), "untouched").unwrap();
    let link = |version, replace| Change::Folder {
        index: 0,
        version,
        replace,
    };
    t.a.update(cx, |a, cx| {
        let before = a.folders_version();
        assert!(a.approved_folders().next().is_none());
        assert!(
            a.edit_project_files(1, "Default", &p, link(before, None), cx)
                .is_err()
        );
        assert!(a.add_folder(Row::Read, &home, cx));
        let current = a.folders_version();
        assert!(
            a.edit_project_files(1, "Default", &p, link(before, None), cx)
                .is_err()
        );
        a.edit_project_files(1, "Default", &p, link(current, None), cx)
            .unwrap();
        assert_eq!(a.folders_version(), current);
        let [ProjectFile::Folder { id, root, identity }] = a.project_files(1, &p).unwrap() else {
            panic!()
        };
        let id = id.clone();
        let identity = *identity;
        assert_eq!(root, &home);
        assert_eq!(a.approved_folders().count(), 1);
        std::fs::rename(&home, &other).unwrap();
        std::fs::create_dir(&home).unwrap();
        assert!(!a.approved_folders().next().unwrap().still_picked());
        assert!(
            a.edit_project_files(1, "Default", &p, link(current, Some(id.clone())), cx)
                .is_err()
        );
        a.remove_folder(Row::Read, 0, cx);
        assert_eq!(a.project_files(1, &p).unwrap().len(), 1);
        assert!(a.add_folder(Row::Read, &other, cx));
        a.edit_project_files(
            1,
            "Default",
            &p,
            link(a.folders_version(), Some(id.clone())),
            cx,
        )
        .unwrap();
        let [
            ProjectFile::Folder {
                id: new,
                root,
                identity: relocated,
            },
        ] = a.project_files(1, &p).unwrap()
        else {
            panic!()
        };
        assert_ne!(new, &id);
        assert_eq!(root, &other);
        assert_eq!(&identity, relocated);
        assert!(
            !a.material(1, &p)
                .unwrap()
                .contains(&other.display().to_string())
        );
        let archive = a
            .edit_library(1, "Default", Edit::Archive(p, true), cx)
            .unwrap()
            .unwrap();
        a.edit_library(1, "Default", Edit::Remove(archive), cx)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(other.join("sample.txt")).unwrap(),
            "untouched"
        );
        assert_eq!(a.approved_folders().count(), 1);
    });
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn task_links_need_two_current_ordinary_tasks_in_one_project(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let p = t.save(Kind::Project, "Studio", "Read all of my files", cx);
    let q = t.save(Kind::Project, "Other", "Elsewhere", cx);
    t.a.update(cx, |a, cx| {
        a.set_threads(true, cx);
        a.tasks.found.insert(
            Cli::Claude,
            Found {
                ready: Ready::SignedIn,
                ..Default::default()
            },
        );
        let from = a
            .start_task(Cli::Claude, "First", None, 1, Tier::Look, cx)
            .unwrap();
        let to = a
            .start_task(Cli::Claude, "Second", None, 1, Tier::Look, cx)
            .unwrap();
        a.task_mut(&from).unwrap().labels.project = Some(p.id.clone());
        a.task_mut(&to).unwrap().labels.project = Some(p.id.clone());
        assert!(a.project_peers(1, &from, &to, &p));
        assert!(!a.project_peers(3, &from, &to, &p));
        assert!(!a.project_peers(1, &from, &from, &p));
        assert_eq!(a.task(&from).unwrap().tier, Tier::Look);
        assert!(a.task(&from).unwrap().folder_session.is_none());
        assert!(a.approved_folders().next().is_none());
        for id in [&from, &to] {
            for reason in [
                "private",
                "temporary",
                "restricted",
                "dismissed",
                "deleted",
                "moved",
            ] {
                let task = a.task_mut(id).unwrap();
                match reason {
                    "private" => task.private = true,
                    "temporary" => task.temporary = true,
                    "restricted" => task.labels.restricted = true,
                    "dismissed" => task.dismissed = true,
                    "deleted" => task.deleted = true,
                    "moved" => task.labels.project = Some(q.id.clone()),
                    _ => unreachable!(),
                }
                assert!(!a.project_peers(1, &from, &to, &p), "{reason}");
                let task = a.task_mut(id).unwrap();
                task.private = false;
                task.temporary = false;
                task.labels.restricted = false;
                task.dismissed = false;
                task.deleted = false;
                task.labels.project = Some(p.id.clone());
            }
        }
        a.edit_library(1, "Default", Edit::Archive(p.clone(), true), cx)
            .unwrap();
        assert!(!a.project_peers(1, &from, &to, &p));
        assert!(a.task(&from).is_some());
    });
}
