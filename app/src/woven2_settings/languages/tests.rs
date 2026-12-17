use super::*;

fn list(text: &str) -> Vec<String> {
    listed(text)
}

#[test]
fn a_typed_language_takes_its_usual_case_or_is_refused() {
    assert_eq!(tag(" NL ").as_deref(), Some("nl"));
    assert_eq!(tag("pt_br").as_deref(), Some("pt-BR"));
    assert_eq!(tag("zh-hant-tw").as_deref(), Some("zh-Hant-TW"));
    assert_eq!(tag("es-419").as_deref(), Some("es-419"));
    for nope in [
        "",
        "e",
        "dutch",
        "en-",
        "en--GB",
        "1a",
        "en GB",
        "en-abcdefghi",
        "nl,en",
    ] {
        assert_eq!(tag(nope), None, "{nope:?}");
    }
}

#[test]
fn the_core_list_reads_without_blanks_or_repeats_in_its_order() {
    assert_eq!(list("nl, en-US,,NL,en"), ["nl", "en-US", "en"]);
    assert!(list(" , ").is_empty());
}

#[test]
fn adding_moving_and_removing_keep_the_order_and_refuse_what_would_break_it() {
    let start = list("nl,en-US");
    let added = edited(&start, &Edit::Add("pt_br".into())).unwrap();
    assert_eq!(added, ["nl", "en-US", "pt-BR"]);
    assert_eq!(
        edited(&added, &Edit::Add("EN-us".into())),
        Err(Refusal::Already)
    );
    assert_eq!(
        edited(&added, &Edit::Add("Dutch".into())),
        Err(Refusal::NotATag)
    );

    assert_eq!(
        edited(&added, &Edit::Up(2)).unwrap(),
        ["nl", "pt-BR", "en-US"]
    );
    assert_eq!(
        edited(&added, &Edit::Down(0)).unwrap(),
        ["en-US", "nl", "pt-BR"]
    );
    assert_eq!(edited(&added, &Edit::Up(0)), Err(Refusal::Unchanged));
    assert_eq!(edited(&added, &Edit::Down(2)), Err(Refusal::Unchanged));
    assert_eq!(edited(&added, &Edit::Remove(9)), Err(Refusal::Unchanged));

    assert_eq!(edited(&added, &Edit::Remove(1)).unwrap(), ["nl", "pt-BR"]);
    assert_eq!(edited(&list("nl"), &Edit::Remove(0)), Err(Refusal::LastOne));
}

#[test]
fn the_list_stops_at_its_most() {
    let full: Vec<String> = (0..MOST).map(|at| format!("en-{at:03}")).collect();
    assert_eq!(edited(&full, &Edit::Add("nl".into())), Err(Refusal::Full));
    assert!(edited(&full, &Edit::Remove(0)).is_ok());
}

#[test]
fn matching_macos_takes_its_order_and_only_when_it_differs() {
    let start = list("en-US,en");
    assert_eq!(
        edited(&start, &Edit::MatchSystem("nl,en,nl".into())).unwrap(),
        ["nl", "en"]
    );
    assert_eq!(
        edited(&list("nl,en"), &Edit::MatchSystem("nl,en".into())),
        Err(Refusal::Unchanged)
    );
    assert_eq!(
        edited(&start, &Edit::MatchSystem("".into())),
        Err(Refusal::NotATag)
    );
}

#[test]
fn every_refusal_says_what_to_do() {
    for refusal in [
        Refusal::NotATag,
        Refusal::Already,
        Refusal::Full,
        Refusal::LastOne,
        Refusal::Unchanged,
        Refusal::Refused,
    ] {
        assert!(refusal.words().ends_with('.'), "{refusal:?}");
    }
}

#[test]
fn suggestions_find_codes_and_names_but_never_what_is_listed() {
    let known: Vec<(String, String)> = [("nl", "Dutch"), ("de", "German"), ("da", "Danish")]
        .into_iter()
        .map(|(code, name)| (code.into(), name.into()))
        .collect();
    let listed = list("en,de");
    let system = list("nl,en");
    assert_eq!(suggestions("", &listed, &known, &system), ["nl"]);
    assert_eq!(suggestions("da", &listed, &known, &system), ["da"]);
    assert_eq!(suggestions("d", &listed, &known, &system), ["nl", "da"]);
    assert_eq!(suggestions("dut", &listed, &known, &system), ["nl"]);
    assert_eq!(suggestions("fy", &listed, &known, &system), ["fy"]);
    assert_eq!(
        suggestions("DE", &listed, &known, &system),
        Vec::<String>::new()
    );
    assert!(suggestions("zzzzzzzzz", &listed, &known, &system).is_empty());
}

#[test]
fn translation_targets_are_the_listed_languages_once_and_keep_the_chosen_one() {
    let listed = list("nl-BE,nl,en-GB,en-US");
    assert_eq!(targets(&listed, None), ["nl", "en"]);
    assert_eq!(targets(&listed, Some("de")), ["nl", "en", "de"]);
    assert_eq!(targets(&listed, Some("en")), ["nl", "en"]);
}

#[test]
fn a_primary_code_is_two_or_three_letters() {
    assert_eq!(primary_code("pt-BR").as_deref(), Some("pt"));
    assert_eq!(primary_code(" ZH_Hant\n").as_deref(), Some("zh"));
    assert_eq!(primary_code("fil").as_deref(), Some("fil"));
    assert_eq!(primary_code(""), None);
    assert_eq!(primary_code("e1"), None);
    assert_eq!(primary_code("dutch"), None);
}

#[test]
fn languages_read_join_macos_the_websites_list_and_the_target_once() {
    assert_eq!(
        read_languages("nl,en", "en-US,de-CH,nl", Some("fr".into())),
        ["nl", "en", "de", "fr"]
    );
    assert_eq!(read_languages("", "", Some("en".into())), ["en"]);
    assert!(read_languages("", "", None).is_empty());
}

#[test]
fn picture_in_picture_reads_from_the_core_and_its_switch_reaches_the_core() {
    use crate::woven2_settings::{
        CoreSwitch, Effect, Live, SettingsAction, build_settings_snapshot, route,
    };
    use woven_ui::settings::{Control, Pref, SettingsRoom};

    let mut state = build_settings_snapshot(&Live::default());
    assert_eq!(Pref::AutoPictureInPicture.room(), SettingsRoom::General);
    assert!(
        state
            .prefs_in(SettingsRoom::General, "Browsing")
            .contains(&Pref::AutoPictureInPicture)
    );
    assert_eq!(state.get(Pref::AutoPictureInPicture), Control::Switch(true));
    let change = state.toggle(Pref::AutoPictureInPicture).unwrap();
    assert_eq!(
        route(SettingsAction::Change(&change, &state)),
        Effect::Core(CoreSwitch::AutoPictureInPicture, false)
    );
    let off = build_settings_snapshot(&Live {
        auto_picture_in_picture: false,
        ..Live::default()
    });
    assert_eq!(off.get(Pref::AutoPictureInPicture), Control::Switch(false));
}

#[test]
fn languages_is_its_own_room_under_general_and_search_finds_it() {
    use woven_ui::settings::SettingsRoom;
    assert_eq!(
        SettingsRoom::Languages.parent(),
        Some(SettingsRoom::General)
    );
    assert_eq!(
        SettingsRoom::from_slug("languages"),
        Some(SettingsRoom::Languages)
    );
    assert!(SettingsRoom::Languages.groups().is_empty());
}
