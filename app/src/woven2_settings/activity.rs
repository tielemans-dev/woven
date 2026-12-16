use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext};
use woven_ui::settings::{ActivityClear, ActivityExport, ActivityLog, ActivityRow};

use super::{SettingsWindow, plain, refresh};
use crate::agents::{self, Agents, activity::Inspected};
use crate::{local_files, log};

pub const ACTIVITY_EXPORT: &str = "BROWSER_ACTIVITY_EXPORT";
const SUGGESTED: &str = concat!(env!("PRODUCT_NAME"), "-activity.txt");

pub(super) fn log_of(agents: &Agents, profile: u64, now: SystemTime) -> ActivityLog {
    let Some(known) = agents.activity_profile(profile) else {
        return ActivityLog::default();
    };
    let rows = (agents.inspect_activity(&known.folder).into_iter())
        .map(|seen| row(seen, now))
        .collect();
    ActivityLog {
        profile_id: profile,
        profile: plain(&known.name),
        rows,
    }
}

pub(super) fn row(seen: Inspected, now: SystemTime) -> ActivityRow {
    ActivityRow {
        id: seen.id,
        task: seen.task.map(Into::into),
        agent: seen.agent.into(),
        origin: seen.origin.into(),
        action: seen.action.into(),
        refused: seen.refused,
        failed: seen.failed,
        tier: seen.tier,
        grant: seen.grant.map(|(agent, may)| (agent.into(), may)),
        held: seen.held,
        when: agents::ago(seen.at, now).into(),
        time: stamp(seen.at).into(),
    }
}

fn stamp(at: SystemTime) -> String {
    let at: chrono::DateTime<chrono::Local> = at.into();
    at.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn inspect_task_activity(task: &str, cx: &mut App) {
    if !agents::is_task_id(task) {
        return;
    }
    let task = agents::strand_parent(task).unwrap_or(task).to_string();
    let Some(open) = cx.try_global::<SettingsWindow>() else {
        return;
    };
    let (window, services) = (open.window, open.services.clone());
    _ = window.update(cx, |view, window, cx| {
        window.activate_window();
        refresh(view, &services, cx);
        view.update_state(cx, |state| state.inspect_task(&task));
    });
}

fn current(profile: u64, cx: &App) -> bool {
    profile != 0
        && cx
            .try_global::<SettingsWindow>()
            .is_some_and(|open| open.services.app.personal_profile(cx) == Some(profile))
}

fn can_export(export: &ActivityExport, cx: &App) -> bool {
    if !current(export.profile_id, cx) || export.rows.is_empty() {
        return false;
    }
    let Some(agents) = agents::global(cx) else {
        return false;
    };
    let now = log_of(agents.read(cx), export.profile_id, SystemTime::now());
    let by_id: std::collections::HashMap<_, _> = now.rows.iter().map(|r| (r.id, r)).collect();
    now.profile == export.profile
        && export.rows.iter().all(|row| {
            by_id
                .get(&row.id)
                .is_some_and(|current| current.task == row.task && current.line() == row.line())
        })
}

pub(super) fn export(export: ActivityExport, cx: &mut App) {
    if !can_export(&export, cx) {
        crate::toast::show(
            "Activity changed. Review the export again.",
            None,
            Duration::from_secs(3),
            cx,
        );
        return;
    }
    let count = export.rows.len();
    let hidden = agents::personal::private_test();
    let test = (!cfg!(feature = "prod") && hidden)
        .then(|| std::env::var_os(ACTIVITY_EXPORT).map(PathBuf::from))
        .flatten();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let asked = (!hidden).then(|| cx.prompt_for_new_path(&home, Some(SUGGESTED)));
    cx.spawn(async move |cx| {
        let path = match asked {
            Some(asked) => asked.await.ok().and_then(Result::ok).flatten(),
            None => test,
        };
        let Some(path) = path else {
            return;
        };
        if !cx.update(|cx| can_export(&export, cx)) {
            _ = cx.update(|cx| {
                crate::toast::show(
                    "Activity changed. Review the export again.",
                    None,
                    Duration::from_secs(3),
                    cx,
                )
            });
            return;
        }
        let text = export.text(&stamp(SystemTime::now()));
        let written = cx
            .background_spawn(async move { write(&path, &text) })
            .await;
        let said = match written {
            Ok(()) => {
                log!("browser: ui2 settings activity exported {count}");
                format!(
                    "Exported {count} activity {}",
                    if count == 1 { "entry" } else { "entries" }
                )
            }
            Err(why) => {
                log!("browser: ui2 settings activity export refused");
                why.to_string()
            }
        };
        let _ = cx.update(|cx| crate::toast::show(&said, None, Duration::from_secs(4), cx));
    })
    .detach();
}

fn write(path: &Path, text: &str) -> Result<(), &'static str> {
    local_files::create_copy(&as_text(path), text.as_bytes())
}

fn as_text(path: &Path) -> PathBuf {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
    {
        return path.to_path_buf();
    }
    let mut named = path.as_os_str().to_owned();
    named.push(".txt");
    PathBuf::from(named)
}

pub(super) fn clear(clear: ActivityClear, cx: &mut App) {
    if !current(clear.profile_id, cx) {
        return;
    }
    let Some(agents) = agents::global(cx) else {
        return;
    };
    let cleared = agents.update(cx, |agents, cx| {
        let Some(profile) = agents.activity_profile(clear.profile_id) else {
            return 0;
        };
        if plain(&profile.name) != clear.profile {
            return 0;
        }
        agents.clear_activity(&profile.folder, &clear.ids, cx)
    });
    log!(
        "browser: ui2 settings activity cleared {cleared} of {}",
        clear.ids.len()
    );
    let said = match cleared {
        0 => "Nothing was cleared".to_string(),
        1 => "Cleared 1 activity entry".to_string(),
        cleared => format!("Cleared {cleared} activity entries"),
    };
    crate::toast::show(&said, None, Duration::from_secs(3), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use woven_agents::tier::Tier;

    fn seen(id: u64) -> Inspected {
        Inspected {
            id,
            task: Some("task-3".into()),
            agent: "Claude Code".into(),
            origin: "shop.example".into(),
            action: "Clicked",
            refused: false,
            failed: false,
            tier: Some(Tier::Look),
            grant: Some(("claude-code".into(), false)),
            held: true,
            at: SystemTime::UNIX_EPOCH + Duration::from_secs(60),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            (agents::files::test_folders()).join(format!("activity-{}", getrandom::u64().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        dir.canonicalize().unwrap().join(name)
    }

    #[test]
    fn activity_rows_carry_inspection_facts_and_both_times() {
        let row = row(seen(9), SystemTime::UNIX_EPOCH + Duration::from_secs(240));
        assert_eq!(row.id, 9);
        assert_eq!(row.task.as_deref(), Some("task-3"));
        assert_eq!(&*row.when, "3 min ago");
        assert_eq!(row.time.len(), "2026-12-14 10:00:00".len());
        assert_eq!(row.site_rule(), "Never on this site");
        assert_eq!(row.access(), Tier::Look.label());
        assert!(row.held);
    }

    #[test]
    fn activity_export_writes_a_new_private_text_file_once() {
        let path = scratch("activity");
        let text = ActivityExport {
            profile_id: 1,
            profile: "Work".into(),
            scope: "Work profile · All events".into(),
            rows: vec![row(seen(1), SystemTime::now())],
        }
        .text("now");
        write(&path, &text).unwrap();
        let written = path.with_extension("txt");
        assert_eq!(std::fs::read_to_string(&written).unwrap(), text);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                written.metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(write(&written, "other").is_err(), "never overwrites");
        assert_eq!(std::fs::read_to_string(&written).unwrap(), text);
        assert!(
            write(&scratch("passwords.txt"), &text).is_err(),
            "protected names refused"
        );
        assert!(write(Path::new("relative.txt"), &text).is_err());
        std::fs::remove_dir_all(written.parent().unwrap()).unwrap();
    }

    #[test]
    fn activity_export_always_names_a_text_file() {
        assert_eq!(as_text(Path::new("/tmp/a.TXT")), Path::new("/tmp/a.TXT"));
        assert_eq!(
            as_text(Path::new("/tmp/a.csv")),
            Path::new("/tmp/a.csv.txt")
        );
        assert_eq!(as_text(Path::new("/tmp/a")), Path::new("/tmp/a.txt"));
    }

    #[test]
    fn activity_requests_route_to_their_own_effects() {
        let export = ActivityExport {
            profile_id: 1,
            profile: "Work".into(),
            scope: "s".into(),
            rows: Vec::new(),
        };
        let clear = ActivityClear {
            profile_id: 1,
            profile: "Work".into(),
            scope: "s".into(),
            ids: vec![4],
            kept: 0,
        };
        let routed = |request: woven_ui::settings::Request| {
            super::super::route(super::super::SettingsAction::Request(&request))
        };
        assert_eq!(
            routed(woven_ui::settings::Request::ExportActivity(export.clone())),
            super::super::Effect::ExportActivity(export)
        );
        assert_eq!(
            routed(woven_ui::settings::Request::ClearActivity(clear.clone())),
            super::super::Effect::ClearActivity(clear)
        );
    }
}
