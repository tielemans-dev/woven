use serde_json::json;

use super::*;

const OLD_SPACES: &str = r#"{
  "spaces": [{"name": "Home", "pinned": [], "today": [], "shown": 0}],
  "windows": [{"space": 0}],
  "last_id": "41",
  "settings": {
    "ad_block_filters": "||ads.example^",
    "ad_block_lists": {"easylist": false, "annoyances": true, "broken": "yes"},
    "ad_blocking": false,
    "agent_tabs_close_after": 3600.0,
    "appearance": 2,
    "archive_after": 604800.0,
    "archive_noted": true,
    "ask_where_to_save": true,
    "auto_picture_in_picture": false,
    "cookie_notices_hidden": false,
    "block_third_party_cookies": true,
    "crash_report_offered": 1765000000000.0,
    "favorites_scope": "space",
    "haptics": false,
    "hover_kinds": 5,
    "languages": "nl,en-US",
    "link_previews": false,
    "little_archive_after": 3600.0,
    "little_windows": false,
    "notification_prompts": false,
    "option_reveals_sidebar": false,
    "page_zoom": 1.25,
    "relay_calls": true,
    "restore_windows": false,
    "send_crash_reports": true,
    "space_header": true,
    "spell_check": false,
    "system_engine": false,
    "unload_idle_tabs": false,
    "warn_before_quitting": false,
    "warn_moving_profiles": false,
    "widevine": true
  }
}"#;

fn changed() -> Settings {
    Settings {
        archive_after: 604800.,
        little_archive_after: 3600.,
        little_windows: false,
        haptics: false,
        warn_before_quitting: false,
        archive_noted: true,
        restore_windows: false,
        warn_moving_profiles: false,
        unload_idle_tabs: false,
        ad_blocking: false,
        cookie_notices_hidden: false,
        ad_block_lists: [("annoyances".into(), true), ("easylist".into(), false)].into(),
        ad_block_filters: Some("||ads.example^".into()),
        send_crash_reports: true,
        relay_calls: true,
        link_previews: false,
        system_engine: false,
        auto_picture_in_picture: false,
        option_reveals_sidebar: false,
        hover_kinds: 5,
        crash_report_offered: 1765000000000.,
        widevine: true,
        ask_where_to_save: true,
        page_zoom: 1.25,
        notification_prompts: false,
        appearance: 2,
        space_header: true,
        block_third_party_cookies: true,
        spell_check: false,
        languages: Some("nl,en-US".into()),
        agent_tabs_close_after: 3600.,
    }
}

#[test]
fn defaults_are_the_cores() {
    let settings = Settings::default();
    assert_eq!(settings.archive_after, 43200.);
    assert_eq!(settings.little_archive_after, 21600.);
    assert_eq!(settings.hover_kinds, 15);
    assert_eq!(settings.page_zoom, 1.);
    assert_eq!(settings.agent_tabs_close_after, 900.);
    assert!(settings.ad_blocking && settings.cookie_notices_hidden);
    assert!(settings.system_engine && settings.spell_check);
    assert!(!settings.send_crash_reports && !settings.relay_calls && !settings.widevine);
    assert_eq!(Settings::from_json(&json!({})), settings);
}

#[test]
fn a_profile_from_before_keeps_every_setting_its_spaces_file_had() {
    assert_eq!(Settings::from_spaces(OLD_SPACES), Some(changed()));
}

#[test]
fn a_spaces_file_without_settings_or_unreadable_gives_none() {
    assert_eq!(Settings::from_spaces(r#"{"spaces": []}"#), None);
    assert_eq!(Settings::from_spaces(r#"{"settings": 3}"#), None);
    assert_eq!(Settings::from_spaces("{"), None);
    assert_eq!(Settings::from_spaces(""), None);
}

#[test]
fn the_file_round_trips_every_field() {
    let settings = changed();
    assert_eq!(Settings::parse(&settings.to_text()), Some(settings));
    let settings = Settings::default();
    assert_eq!(Settings::parse(&settings.to_text()), Some(settings));
}

#[test]
fn the_file_keeps_the_cores_names_so_an_older_core_could_read_it() {
    let written = changed().to_json();
    let old: Value = serde_json::from_str(OLD_SPACES).unwrap();
    let mut old = old["settings"].as_object().unwrap().clone();
    old.remove("favorites_scope");
    old.insert(
        "ad_block_lists".into(),
        json!({"easylist": false, "annoyances": true}),
    );
    assert_eq!(written, Value::Object(old));
}

#[test]
fn unset_filters_and_languages_stay_out_of_the_file() {
    let written = Settings::default().to_json();
    assert!(written.get("ad_block_filters").is_none());
    assert!(written.get("languages").is_none());
    let settings = Settings {
        ad_block_filters: Some(String::new()),
        ..Settings::default()
    };
    assert_eq!(
        Settings::parse(&settings.to_text())
            .unwrap()
            .ad_block_filters,
        Some(String::new())
    );
}

#[test]
fn a_value_out_of_range_reads_as_the_default() {
    let read = Settings::from_json(&json!({
        "archive_after": 0,
        "little_archive_after": -5,
        "page_zoom": 0,
        "appearance": 3,
        "hover_kinds": 15.5,
        "languages": "en_US",
        "little_windows": "no",
        "agent_tabs_close_after": 1000,
    }));
    let d = Settings::default();
    assert_eq!(read.archive_after, d.archive_after);
    assert_eq!(read.little_archive_after, d.little_archive_after);
    assert_eq!(read.page_zoom, d.page_zoom);
    assert_eq!(read.appearance, d.appearance);
    assert_eq!(read.hover_kinds, d.hover_kinds);
    assert_eq!(read.languages, None);
    assert!(read.little_windows);
    assert_eq!(read.agent_tabs_close_after, 900.);
}

#[test]
fn a_file_that_isnt_an_object_is_none() {
    assert_eq!(Settings::parse("[]"), None);
    assert_eq!(Settings::parse("not json"), None);
}

#[test]
fn a_change_out_of_range_keeps_what_was() {
    let was = changed();
    let mut next = Settings {
        archive_after: -1.,
        little_archive_after: 0.,
        page_zoom: f64::INFINITY,
        appearance: 7,
        hover_kinds: 16,
        languages: Some("english".into()),
        agent_tabs_close_after: 1e9,
        ..was.clone()
    };
    next.keep_valid(&was);
    assert_eq!(
        next,
        Settings {
            agent_tabs_close_after: 7200.,
            ..was
        }
    );
}

#[test]
fn a_change_tidies_languages() {
    let was = Settings::default();
    let mut next = Settings {
        languages: Some("en-US, nl ,fr".into()),
        ..was.clone()
    };
    next.keep_valid(&was);
    assert_eq!(next.languages.as_deref(), Some("en-US,nl,fr"));
}

#[test]
fn a_close_time_takes_the_pop_ups_nearest() {
    assert_eq!(agent_tabs_close_choice(1000.), 900.);
    assert_eq!(agent_tabs_close_choice(-5.), 0.);
    assert_eq!(agent_tabs_close_choice(1e9), 7200.);
    assert_eq!(agent_tabs_close_choice(f64::NAN), 900.);
}

#[test]
fn languages_keep_their_order_without_repeats_or_spaces() {
    assert_eq!(languages("en-US, nl ,fr").as_deref(), Some("en-US,nl,fr"));
    assert_eq!(languages("nl,en,NL,en").as_deref(), Some("nl,en"));
    assert_eq!(languages("zh-Hant-TW").as_deref(), Some("zh-Hant-TW"));
}

#[test]
fn languages_refuse_an_empty_list_or_a_tag_that_isnt_one() {
    for text in [
        "",
        " , ",
        "en,,nl",
        "english",
        "en_US",
        "e",
        "en-toolongsubtag",
        "en;q=0.9",
    ] {
        assert_eq!(languages(text), None, "{text:?}");
    }
}
