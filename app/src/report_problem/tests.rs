use super::*;

const ISSUES: &str = crate::build_info::NEW_ISSUE;

fn made_up() -> Diagnostics {
    Diagnostics {
        version: "0.1.0 (4321)".into(),
        track: Track::Release,
        engine: Some("156.0.7600.12".into()),
        system: "Arch Linux".into(),
        install: "Flatpak".into(),
        display_server: Some("Wayland".into()),
        sandbox: true,
        crash_id: Some("0a1b2c3d".into()),
    }
}

#[test]
fn the_details_name_the_build_system_install_session_and_sandbox() {
    assert_eq!(
        made_up().text(),
        "Version: 0.1.0 (4321), release\n\
         Chromium: 156.0.7600.12\n\
         OS: Arch Linux\n\
         Install: Flatpak\n\
         Display server: Wayland\n\
         Sandbox: on\n\
         Last crash report: 0a1b2c3d"
    );
}

#[test]
fn the_details_leave_out_what_is_not_known() {
    let text = Diagnostics {
        engine: None,
        display_server: None,
        sandbox: false,
        crash_id: None,
        track: Track::Nightly,
        ..made_up()
    }
    .text();
    assert_eq!(
        text,
        "Version: 0.1.0 (4321), nightly\nOS: Arch Linux\nInstall: Flatpak\nSandbox: off"
    );
}

#[test]
fn the_details_hold_nothing_of_pages_spaces_or_accounts() {
    let text = made_up().text().to_lowercase();
    for private in [
        "http",
        "url",
        "title",
        "history",
        "tab",
        "space",
        "extension",
        "account",
        "email",
        "recording",
    ] {
        assert!(!text.contains(private), "the details mention {private}");
    }
}

#[test]
fn names_how_each_system_installed_it() {
    use Updater::*;
    assert_eq!(install("macos", false, Own), "DMG");
    assert_eq!(install("macos", false, None), "built from source");
    assert_eq!(install("linux", true, None), "Flatpak");
    assert_eq!(install("linux", false, Own), "install script");
    assert_eq!(install("linux", false, None), "built from source");
    assert_eq!(install("windows", false, Store), "MSIX (Microsoft Store)");
    assert_eq!(install("windows", false, Own), "installer or winget");
}

#[test]
fn the_issue_targets_the_projects_issues_and_carries_the_words_and_the_details() {
    let url = issue_url(
        ISSUES,
        "Tabs jump",
        "Version: 0.1.0 (4321), release\nOS: Arch Linux",
    );
    assert!(url.starts_with(&format!(
        "{ISSUES}?template=bug_report.yml&version=0.1.0%20%284321%29&"
    )));
    assert!(url.contains("actual=Tabs%20jump%0A%0A%60%60%60text%0AVersion%3A%200.1.0"));
    assert!(url.ends_with("%0AOS%3A%20Arch%20Linux%0A%60%60%60"));
}

#[test]
fn the_issue_carries_the_details_as_edited() {
    let edited = "Version: 0.2.0, release\nChromium: 157.0.1.2\nOS: my own words & more";
    let url = issue_url(ISSUES, "", edited);
    assert!(url.contains("&version=0.2.0&chromium=157.0.1.2&"));
    assert!(url.contains("my%20own%20words%20%26%20more"));
    assert!(!url.contains("4321"), "the unedited details leaked in");
    assert!(!url.contains(' '));
}

#[test]
fn a_report_with_only_words_or_without_the_version_line_still_opens() {
    let url = issue_url(ISSUES, "It crashed", "");
    assert_eq!(
        url,
        format!("{ISSUES}?template=bug_report.yml&actual=It%20crashed")
    );
    let url = issue_url(ISSUES, "x", "OS: Arch");
    assert!(!url.contains("version="));
}

#[test]
fn a_long_report_is_cut_to_fit_a_web_address_with_its_details_kept() {
    let words = "é𝄞 and more ".repeat(5000);
    let details = made_up().text();
    let url = issue_url(ISSUES, &words, &details);
    assert!(url.len() <= MAX_URL, "{} bytes", url.len());
    assert!(
        url.contains("Last%20crash%20report"),
        "the details were cut"
    );
    assert!(url.contains("%E2%80%A6"), "the cut isn't marked");
    assert!(url.is_ascii());
}

#[test]
fn oversized_details_are_cut_too() {
    let details = format!("Version: 1.0, release\n{}", "x".repeat(20_000));
    let url = issue_url(ISSUES, "hi", &details);
    assert!(url.len() <= MAX_URL);
    assert!(url.contains("hi"));
}

#[gpui::test]
fn reads_this_computer(cx: &mut gpui::TestAppContext) {
    let here = cx.update(|cx| Diagnostics::here(cx));
    assert!(here.version.starts_with(env!("CARGO_PKG_VERSION")));
    assert!(!here.system.is_empty());
    assert!(!here.install.is_empty());
    assert_eq!(here.display_server.is_some(), cfg!(target_os = "linux"));
    assert!(here.text().starts_with("Version: "));
}
