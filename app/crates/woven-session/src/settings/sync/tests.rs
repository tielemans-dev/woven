use super::*;

fn named(name: &str) -> Entity {
    Entity {
        name: name.to_owned(),
        ..Entity::default()
    }
}

fn switch(name: &str, on: bool) -> Entity {
    Entity {
        on: Some(on),
        ..named(name)
    }
}

fn number(name: &str, number: f64) -> Entity {
    Entity {
        number: Some(number),
        ..named(name)
    }
}

fn text(name: &str, text: &str) -> Entity {
    Entity {
        text: Some(text.to_owned()),
        ..named(name)
    }
}

#[test]
fn the_records_are_the_bytes_the_core_wrote() {
    let mut little_windows = vec![0x0a, 14];
    little_windows.extend(b"little_windows");
    little_windows.extend([0x10, 0x00]);
    assert_eq!(switch("little_windows", false).encode(), little_windows);

    let mut appearance = vec![0x0a, 10];
    appearance.extend(b"appearance");
    appearance.push(0x19);
    appearance.extend(2f64.to_le_bytes());
    assert_eq!(number("appearance", 2.).encode(), appearance);

    let mut languages = vec![0x0a, 9];
    languages.extend(b"languages");
    languages.extend([0x22, 5]);
    languages.extend(b"nl,fr");
    assert_eq!(text("languages", "nl,fr").encode(), languages);
}

#[test]
fn each_record_is_keyed_by_its_name() {
    for (name, bytes) in records(&Settings::default()) {
        assert_eq!(Entity::decode(&bytes).unwrap().name, name);
        assert_eq!(bytes[0], 0x0a, "the name is field 1, written first: {name}");
    }
}

#[test]
fn sixteen_follow_the_account_and_languages_once_chosen() {
    let mut settings = Settings::default();
    let all = entities(&settings);
    assert_eq!(all.len(), 16);
    for name in [
        "little_windows",
        "warn_before_quitting",
        "restore_windows",
        "warn_moving_profiles",
        "ad_blocking",
        "relay_calls",
        "link_previews",
        "auto_picture_in_picture",
        "ask_where_to_save",
        "notification_prompts",
        "space_header",
        "block_third_party_cookies",
        "spell_check",
    ] {
        assert!(all[name].on.is_some(), "{name}");
    }
    assert_eq!(all["little_archive_after"].number, Some(6. * 3600.));
    assert_eq!(all["hover_kinds"].number, Some(15.));
    assert_eq!(all["appearance"].number, Some(0.));
    assert!(!all.contains_key("languages"));
    for kept_here in [
        "archive_after",
        "agent_tabs_close_after",
        "page_zoom",
        "haptics",
    ] {
        assert!(!all.contains_key(kept_here), "{kept_here}");
    }
    settings.languages = Some("nl".into());
    assert_eq!(entities(&settings)["languages"].text.as_deref(), Some("nl"));
}

#[test]
fn each_setting_round_trips_through_its_record() {
    let sent = Settings {
        little_windows: false,
        warn_before_quitting: false,
        restore_windows: false,
        warn_moving_profiles: false,
        ad_blocking: false,
        relay_calls: true,
        link_previews: false,
        auto_picture_in_picture: false,
        ask_where_to_save: true,
        notification_prompts: false,
        space_header: true,
        block_third_party_cookies: true,
        spell_check: false,
        little_archive_after: 3600.,
        hover_kinds: 5,
        appearance: 2,
        languages: Some("fr,de".into()),
        ..Settings::default()
    };
    let came: Vec<Entity> = (records(&sent).values())
        .map(|bytes| Entity::decode(bytes).unwrap())
        .collect();
    let mut other = Settings::default();
    take(&came, &mut other);
    assert_eq!(other, sent);
}

#[test]
fn taking_says_only_what_changed() {
    let mut settings = Settings::default();
    let took = take(
        &[
            switch("little_windows", false),
            switch("restore_windows", true),
            number("appearance", 2.),
            number("little_archive_after", 1800.),
            text("languages", "nl, en-US"),
        ],
        &mut settings,
    );
    assert_eq!(
        took,
        [
            "appearance 2",
            "languages nl,en-US",
            "little_archive_after 1800",
            "little_windows off",
        ]
    );
    assert!(take(&[switch("little_windows", false)], &mut settings).is_empty());
}

#[test]
fn a_value_this_version_wouldnt_take_changes_nothing() {
    let was = Settings::default();
    let mut settings = was.clone();
    let took = take(
        &[
            named("little_windows"),
            number("little_windows", 0.),
            number("little_archive_after", 0.),
            number("little_archive_after", -5.),
            number("little_archive_after", f64::NAN),
            number("little_archive_after", f64::INFINITY),
            named("little_archive_after"),
            number("hover_kinds", 16.),
            number("hover_kinds", -1.),
            number("hover_kinds", 2.5),
            named("hover_kinds"),
            number("appearance", 3.),
            number("appearance", 1.5),
            named("appearance"),
            named("languages"),
            text("languages", "english"),
            text("languages", ""),
            switch("archive_after", false),
            number("archive_after", 60.),
            number("agent_tabs_close_after", 60.),
            switch("haptics", false),
            switch("from_a_newer_version", true),
        ],
        &mut settings,
    );
    assert!(took.is_empty(), "{took:?}");
    assert_eq!(settings, was);
}

#[test]
fn the_edges_of_each_range_are_taken() {
    let mut settings = Settings::default();
    take(
        &[number("hover_kinds", 0.), number("appearance", 1.)],
        &mut settings,
    );
    assert_eq!((settings.hover_kinds, settings.appearance), (0, 1));
    take(&[number("hover_kinds", 15.)], &mut settings);
    assert_eq!(settings.hover_kinds, 15);
}

#[test]
fn a_field_from_a_newer_version_is_skipped_and_the_rest_reads() {
    let mut bytes = switch("spell_check", false).encode();
    bytes.extend([0x4a, 0x03]);
    bytes.extend(b"abc");
    bytes.extend([0x50, 0x96, 0x01]);
    bytes.extend([0x5d, 1, 2, 3, 4]);
    bytes.extend([0x61, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(Entity::decode(&bytes), Some(switch("spell_check", false)));
}

#[test]
fn the_last_of_a_repeated_field_wins() {
    let mut bytes = switch("spell_check", true).encode();
    bytes.extend([0x10, 0x00]);
    assert_eq!(Entity::decode(&bytes), Some(switch("spell_check", false)));
}

#[test]
fn bytes_that_arent_a_named_setting_read_as_none() {
    assert_eq!(Entity::decode(&[]), None);
    assert_eq!(Entity::decode(&switch("", true).encode()), None);
    assert_eq!(Entity::decode(&[0x10, 0x01]), None);
    let whole = text("languages", "nl").encode();
    let name_only = 2 + "languages".len();
    for cut in (1..whole.len()).filter(|&cut| cut != name_only) {
        assert_eq!(Entity::decode(&whole[..cut]), None, "cut at {cut}");
    }
    assert_eq!(
        Entity::decode(&whole[..name_only]),
        Some(named("languages"))
    );
    assert_eq!(Entity::decode(&[0x0a, 0x01, 0xff]), None);
    assert_eq!(Entity::decode(&[0x0b]), None);
    assert_eq!(Entity::decode(&[0x02, 0x00]), None);
    assert_eq!(Entity::decode(&[0x80; 11]), None);
}

#[test]
fn a_big_varint_reads_whole() {
    let mut bytes = Vec::new();
    varint(u64::MAX, &mut bytes);
    assert_eq!(bytes.len(), 10);
    assert_eq!(read_varint(&mut bytes.as_slice()), Some(u64::MAX));
}
