use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("user-settings-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn chosen() -> Settings {
    Settings {
        archive_after: 7. * 24. * 3600.,
        haptics: false,
        option_reveals_sidebar: false,
        restore_windows: false,
        ad_block_lists: [("easylist".into(), false), ("annoyances".into(), true)].into(),
        ad_block_filters: Some("||ads.example^\n##.banner".into()),
        languages: Some("nl,en-US".into()),
        appearance: 2,
        page_zoom: 1.25,
        widevine: true,
        cookie_notices_hidden: false,
        agent_tabs_close_after: 3600.,
        ..Settings::default()
    }
}

#[test]
fn a_profile_from_before_takes_its_settings_from_spaces_json_and_keeps_them() {
    let dir = scratch("from-spaces");
    let spaces = serde_json::json!({
        "spaces": [],
        "settings": {
            "restore_windows": false,
            "haptics": false,
            "favorites_scope": "space",
            "languages": "nl",
        },
    });
    std::fs::write(dir.join(SPACES_FILE), spaces.to_string()).unwrap();
    let (read, unsaved) = read(&dir);
    assert!(unsaved);
    assert!(!read.restore_windows && !read.haptics);
    assert_eq!(read.languages.as_deref(), Some("nl"));
    save(&dir, &read);
    std::fs::write(
        dir.join(SPACES_FILE),
        r#"{"settings": {"favorites_scope": "space"}}"#,
    )
    .unwrap();
    assert_eq!(super::read(&dir), (read, false));
    _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_profile_has_the_defaults() {
    let dir = scratch("new");
    assert_eq!(read(&dir), (Settings::default(), true));
    _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unreadable_file_leaves_the_defaults_without_writing_over_it() {
    let dir = scratch("unreadable");
    std::fs::write(dir.join(FILE), "{ not json").unwrap();
    assert_eq!(read(&dir), (Settings::default(), false));
    _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_core_gets_and_gives_back_every_setting_it_has() {
    let given = chosen();
    let core = ForCore::new(&given);
    let mut back = Settings {
        haptics: false,
        option_reveals_sidebar: false,
        ..Settings::default()
    };
    from_core(&core.settings, &mut back);
    assert_eq!(back, given);
}

#[test]
fn unset_filters_and_languages_reach_the_core_as_null() {
    let core = ForCore::new(&Settings::default());
    assert!(core.settings.ad_block_filters.is_null());
    assert!(core.settings.languages.is_null());
    let lists = unsafe { CStr::from_ptr(core.settings.ad_block_lists) };
    assert_eq!(lists.to_str(), Ok(""));
}

#[test]
fn the_cores_change_keeps_the_settings_only_the_app_has() {
    let mut mine = Settings {
        haptics: false,
        hover_kinds: 5,
        space_header: true,
        link_previews: false,
        warn_before_quitting: false,
        warn_moving_profiles: false,
        ..Settings::default()
    };
    let core = ForCore::new(&Settings {
        widevine: true,
        ..Settings::default()
    });
    from_core(&core.settings, &mut mine);
    assert!(mine.widevine);
    assert_eq!(
        mine,
        Settings {
            haptics: false,
            hover_kinds: 5,
            space_header: true,
            link_previews: false,
            warn_before_quitting: false,
            warn_moving_profiles: false,
            widevine: true,
            ..Settings::default()
        }
    );
}
