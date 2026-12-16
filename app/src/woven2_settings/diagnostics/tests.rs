use super::*;

fn found() -> report_problem::Diagnostics {
    report_problem::Diagnostics {
        version: "1.4.0 (812)".into(),
        track: Track::Release,
        engine: Some("140.0.7339.80".into()),
        system: "macOS 26.1".into(),
        install: "DMG".into(),
        display_server: None,
        sandbox: true,
        crash_id: Some("secret-crash-id".into()),
    }
}

fn report(stage: &Stage, recent: &[(SystemTime, &'static str)]) -> Report {
    Report::of(Facts {
        found: &found(),
        updater: Updater::Own,
        stage,
        followed: Some(Track::Release),
        automatic: Some(false),
        recent,
    })
}

#[test]
fn diagnostics_lists_installed_versions_from_build_facts() {
    let report = report(&Stage::Current, &[]);
    let lines = report.lines().join("\n");
    assert!(lines.contains("1.4.0 (812)"));
    assert!(lines.contains("Chromium: 140.0.7339.80"));
    assert!(lines.contains("System: macOS 26.1"));
    assert!(lines.contains("Install: DMG"));
    assert!(lines.contains("Sandbox: on"));
    assert!(lines.contains("Follows: release"));
    assert!(lines.contains("Automatic checks: off"));
    assert!(!lines.contains("secret-crash-id"), "crash ids stay out");
    assert!(!report.retry);
}

#[test]
fn diagnostics_offers_retry_only_after_a_failed_update() {
    assert!(report(&Stage::Failed { found: false }, &[]).retry);
    let status = report(&Stage::Available(Some("Untrusted string".into())), &[]);
    assert!(!status.text("now").contains("Untrusted string"));
    assert!(report(&Stage::Failed { found: true }, &[]).retry);
    for stage in [
        Stage::Idle,
        Stage::Checking,
        Stage::Current,
        Stage::Ready(None),
    ] {
        assert!(!report(&stage, &[]).retry, "{stage:?}");
    }
    let unmanaged = Report::of(Facts {
        found: &found(),
        updater: Updater::None,
        stage: &Stage::Failed { found: true },
        followed: None,
        automatic: None,
        recent: &[],
    });
    assert!(!unmanaged.retry);
    assert_eq!(unmanaged.status, "Updated outside the app");
    assert!(
        unmanaged.updates.is_empty(),
        "no track shown without our updater"
    );
}

#[test]
fn separate_browser_and_update_reports_keep_only_the_selected_events() {
    let mut report = report(
        &Stage::Current,
        &[(SystemTime::UNIX_EPOCH, "Fetched an update")],
    );
    report.runtime.push(("10:30:00".into(), "Browser started"));
    assert!(report.text("now").contains("Fetched an update"));
    assert!(report.text("now").contains("Browser started"));
    report.section = Section::Browser;
    let text = report.text("now");
    assert!(text.contains("Browser started") && text.contains("Chromium"));
    assert!(!text.contains("Fetched an update") && !text.contains("Automatic checks"));
    report.section = Section::Updater;
    let text = report.text("now");
    assert!(text.contains("Fetched an update") && text.contains("Status"));
    assert!(!text.contains("Browser started"));
}

#[test]
fn diagnostics_status_uses_the_update_words() {
    assert_eq!(
        report(&Stage::Failed { found: true }, &[]).status,
        "The update didn’t install"
    );
    assert_eq!(
        report(&Stage::Failed { found: false }, &[]).status,
        "Couldn’t check for updates"
    );
    assert_eq!(report(&Stage::Checking, &[]).status, "Checking…");
    assert_eq!(report(&Stage::Idle, &[]).status, "Not checked this session");
}

#[test]
fn diagnostics_values_never_carry_paths_addresses_or_errors() {
    assert_eq!(version_like("140.0.7339.80"), "140.0.7339.80");
    assert_eq!(version_like("Ubuntu 24.04 LTS"), "Ubuntu 24.04 LTS");
    for bad in [
        "/Users/someone/Library",
        "C:\\Users\\x",
        "https://example.com",
        "me@example.com",
        "error: failed\nat line",
        "",
        &"9".repeat(MOST + 1),
    ] {
        assert_eq!(version_like(bad), UNAVAILABLE, "{bad:?}");
    }
    let mut odd = found();
    odd.engine = Some("../../etc/passwd".into());
    let text = Report::of(Facts {
        found: &odd,
        updater: Updater::Own,
        stage: &Stage::Idle,
        followed: None,
        automatic: None,
        recent: &[],
    })
    .text("now");
    assert!(!text.contains('/'), "{text}");
}

#[test]
fn diagnostics_events_are_coarse_and_bounded() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(60);
    let many: Vec<_> = (0..updates::RECENT + 4)
        .map(|_| (at, "check failed"))
        .collect();
    let report = report(&Stage::Idle, &many);
    assert_eq!(report.events.len(), updates::RECENT);
    assert!(
        report
            .events
            .iter()
            .all(|(when, kind)| when.len() == "00:00:00".len() && *kind == "check failed")
    );
}

#[test]
fn diagnostics_report_says_what_it_leaves_out() {
    let text = report(&Stage::Current, &[]).text("2026-12-15 10:00");
    assert!(text.starts_with(concat!(
        env!("PRODUCT_NAME"),
        " diagnostics\nReviewed: 2026-12-15 10:00\n"
    )));
    assert!(text.trim_end().ends_with(NOT_INCLUDED));
}

#[test]
fn diagnostics_export_writes_a_new_private_text_file_once() {
    let dir =
        agents::files::test_folders().join(format!("diagnostics-{}", getrandom::u64().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.canonicalize().unwrap().join("report");
    let text = report(&Stage::Current, &[]).text("now");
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
    assert!(write(Path::new("relative.txt"), &text).is_err());
    assert_eq!(
        as_text(Path::new("/tmp/a.csv")),
        Path::new("/tmp/a.csv.txt")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn diagnostics_room_sits_under_general_and_is_searchable() {
    assert_eq!(
        SettingsRoom::Diagnostics.parent(),
        Some(SettingsRoom::General)
    );
    assert_eq!(
        SettingsRoom::from_slug("diagnostics"),
        Some(SettingsRoom::Diagnostics)
    );
    for word in ["version", "update", "retry", "export", "logs"] {
        assert!(
            SEARCH_TERMS.split_whitespace().any(|each| each == word),
            "{word}"
        );
    }
}

#[gpui::test]
fn retry_rechecks_the_current_stage_and_never_switches_tracks(cx: &mut gpui::TestAppContext) {
    use std::{cell::Cell, rc::Rc};

    #[derive(Default)]
    struct Checks(Cell<usize>);

    impl updates::Host for Checks {
        fn check(&self, cx: &mut App) {
            self.0.set(self.0.get() + 1);
            updates::changed(Stage::Checking, cx);
        }

        fn show(&self, _: &mut App) {
            panic!("retry opened the store");
        }

        fn restart(&self, _: &mut App) {
            panic!("retry restarted the browser");
        }

        fn follow(&self, _: Track, _: &mut App) {
            panic!("retry changed the update track");
        }
    }

    cx.update(|cx| {
        let host = Rc::new(Checks::default());
        updates::start(Updater::Own, host.clone(), cx);
        updates::tracks(Track::Release, Some(Track::Release), cx);
        updates::checks(Some(false), cx);
        retry(cx);
        assert_eq!(host.0.get(), 0);
        updates::changed(Stage::Failed { found: false }, cx);
        assert!(Report::here(cx, Section::Updater).retry);
        retry(cx);
        retry(cx);
        assert_eq!(host.0.get(), 1);
        assert!(!Report::here(cx, Section::Updater).retry);
        updates::changed(Stage::Current, cx);
        retry(cx);
        assert_eq!(host.0.get(), 1);
        assert_eq!(updates::followed(cx), Some(Track::Release));
        assert_eq!(updates::automatic(cx), Some(false));
        updates::changed(Stage::Failed { found: false }, cx);
        updates::start(Updater::None, host.clone(), cx);
        retry(cx);
        assert_eq!(host.0.get(), 1);
    });
}
