use std::time::Duration;

use gpui::SharedString;

use super::*;

fn spaces() -> Vec<LiveSpace> {
    vec![
        LiveSpace {
            id: 1,
            name: "🏠 Home ✨".into(),
            profile: "Personal".into(),
        },
        LiveSpace {
            id: 2,
            name: "Work".into(),
            profile: "Work".into(),
        },
    ]
}

fn profiles() -> Vec<LiveProfile> {
    ["Personal", "Work"]
        .into_iter()
        .map(|name| LiveProfile {
            name: name.into(),
            save_passwords: true,
            save_addresses: false,
            save_payments: false,
            blocked: Vec::new(),
            sensitive: Vec::new(),
            lists: SiteLists::default(),
        })
        .collect()
}

fn live() -> Live {
    Live {
        spaces: spaces(),
        profiles: profiles(),
        front_space: 2,
        ..Live::default()
    }
}

fn signed_in() -> LiveAccount {
    LiveAccount {
        status: Status::On,
        email: "me@example.com".into(),
        server: "sync.example.com".into(),
    }
}

fn activity(agent: &str, action: &str, refused: &str) -> agents::Activity {
    agents::Activity {
        at: SystemTime::UNIX_EPOCH,
        agent: agent.to_owned().into(),
        connection: 0,
        action: action.to_owned().into(),
        site: "example.com".into(),
        target: SharedString::default(),
        refused: refused.to_owned().into(),
        steps: Vec::new(),
        by: SharedString::default(),
        id: 0,
        url: SharedString::default(),
        sent: Vec::new(),
        said: SharedString::default(),
        tier: SharedString::default(),
        notes: SharedString::default(),
        strand: SharedString::default(),
        opened_in: None,
        call: 0,
        failed: None,
    }
}

fn changed(state: &SettingsState, change: Change) -> Effect {
    route(SettingsAction::Change(&change, state))
}

fn requested(request: Request) -> Effect {
    route(SettingsAction::Request(&request))
}

#[test]
fn signed_out_shows_the_sync_server_and_signed_in_hides_it() {
    let out = build_settings_snapshot(&Live {
        account: LiveAccount {
            server: "sync.example.com".into(),
            ..LiveAccount::default()
        },
        ..live()
    });
    assert_eq!(out.account, None);
    assert!(out.shown(Pref::SyncServer));
    assert!(!out.shown(Pref::Devices));
    assert_eq!(&*out.prefs.sync_server, "sync.example.com");
    assert!(!out.prefs.sync);

    let state = build_settings_snapshot(&Live {
        account: signed_in(),
        ..live()
    });
    assert_eq!(state.account.as_deref(), Some("me@example.com"));
    assert!(!state.shown(Pref::SyncServer));
    assert!(state.shown(Pref::RecoveryWords) && state.shown(Pref::DeleteAccount));
    assert!(!state.shown(Pref::Devices));
    assert!(state.prefs.sync);
}

#[test]
fn signing_in_without_an_email_still_counts_as_signed_out() {
    let account = LiveAccount {
        status: Status::SigningIn,
        ..LiveAccount::default()
    };
    assert_eq!(account.signed_in(), None);
}

#[test]
fn about_carries_the_real_build_version() {
    let state = build_settings_snapshot(&live());
    assert_eq!(&*state.about.version, build_info::version());
    assert_eq!(
        state.version_line(),
        format!("Version {}", build_info::version())
    );
    let engined = build_settings_snapshot(&Live {
        engine: "136.0.1".into(),
        ..live()
    });
    assert!(engined.version_line().ends_with(" · Chromium 136.0.1"));
    assert_ne!(&*state.about.version, "2.0");
    assert!(!state.version_line().ends_with(" 2.0"));
}

#[test]
fn channel_follows_the_update_track() {
    assert!(!build_settings_snapshot(&live()).nightly());
    let nightly = Live {
        nightly: true,
        ..live()
    };
    assert!(build_settings_snapshot(&nightly).nightly());
}

#[test]
fn telemetry_is_off_unless_the_user_said_yes() {
    let state = build_settings_snapshot(&Live::default());
    assert!(!state.prefs.crash_reports);
    assert!(!state.prefs.daily_counts);
    let yes = Live {
        crash_reports: true,
        daily_counts: true,
        ..Live::default()
    };
    let state = build_settings_snapshot(&yes);
    assert!(state.prefs.crash_reports && state.prefs.daily_counts);
}

#[test]
fn space_names_are_plain_text_and_scope_follows_the_front_space() {
    let state = build_settings_snapshot(&live());
    let names: Vec<&str> = state.spaces().iter().map(|s| &*s.name).collect();
    assert_eq!(names, ["Home", "Work"]);
    assert_eq!(&*state.scope().name, "Work");
}

#[test]
fn activity_entries_are_monochrome_text() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(120);
    let entry = activity_entry(
        &activity("claude-1", "🔎 Read ✅ page", "⛔ fenced"),
        "🤖 Claude",
        now,
    );
    assert_eq!(&*entry.agent, "Claude");
    assert_eq!(&*entry.action, "Read page");
    assert_eq!(&*entry.refused, "fenced");
    assert_eq!(&*entry.when, "2 min ago");
    assert!(entry.refused());
    for text in [&entry.agent, &entry.action, &entry.site, &entry.refused] {
        assert!(text.chars().all(|c| c.is_ascii() || c.is_alphanumeric()));
    }
}

#[test]
fn appearance_surface_and_rail_map_through() {
    let state = build_settings_snapshot(&Live {
        appearance: Look::Dark,
        ui2: Ui2Prefs {
            surface: SurfaceStyle::Solid,
            sidebar: Sidebar::Pinned,
            address_pill: AddressPill::Minimal,
            ..Ui2Prefs::default()
        },
        ..live()
    });
    assert_eq!(state.prefs.theme, woven_ui::settings::Appearance::Dark);
    assert_eq!(state.prefs.surface, SurfaceStyle::Solid);
    assert_eq!(state.prefs.sidebar, Sidebar::Pinned);
    assert_eq!(state.prefs.address_pill, AddressPill::Minimal);
}

#[test]
fn providers_models_and_private_opt_in_come_from_agents() {
    let state = build_settings_snapshot(&Live {
        agents: LiveAgents {
            providers: vec![Provider {
                name: "Claude".into(),
                connected: true,
                ..Provider::default()
            }],
            models: vec![
                ModelChoice {
                    provider: "Claude".into(),
                    id: "a".into(),
                    label: "A".into(),
                },
                ModelChoice {
                    provider: "Claude".into(),
                    id: "b".into(),
                    label: "B".into(),
                },
            ],
            chosen_model: Some("b".into()),
            ..LiveAgents::default()
        },
        ui2: Ui2Prefs {
            private_threads: true,
            thread_access: Tier::Full,
            ..Ui2Prefs::default()
        },
        ..live()
    });
    assert_eq!(state.prefs.default_model, 1);
    assert!(state.prefs.private_threads);
    assert_eq!(state.prefs.thread_access, Tier::Full);
    assert!(state.providers[0].connected);
}

#[test]
fn every_pref_routes_somewhere_real() {
    let mut state = build_settings_snapshot(&Live {
        account: signed_in(),
        ..live()
    });
    for pref in Pref::ALL.iter().copied() {
        let change = state.toggle(pref).or_else(|| state.cycle(pref));
        let effect = match change {
            Some(change) => changed(&state, change),
            None => requested(Request::Pref(pref)),
        };
        assert_ne!(effect, Effect::Close, "{pref:?}");
        let kept = [
            Pref::AgentAutofill,
            Pref::WebRtcPublicOnly,
            Pref::SyncServer,
            Pref::LinksFromApps,
            Pref::Sync,
            Pref::Blocked,
            Pref::AddBlocked,
            Pref::Grants,
            Pref::AddLinkRule,
            Pref::ZoomedSites,
            Pref::AppOpens,
            Pref::EngineSites,
            Pref::DeveloperSites,
        ];
        if state.shown(pref) && effect == Effect::Kept(pref) {
            assert!(kept.contains(&pref), "{pref:?} does nothing");
        }
    }
}

#[test]
fn buttons_act_natively() {
    assert_eq!(
        requested(Request::Pref(Pref::ManagePasswords)),
        Effect::Tab(PASSWORDS)
    );
    assert_eq!(
        requested(Request::Pref(Pref::SitePermissions)),
        Effect::Tab(SITE_PERMISSIONS)
    );
    assert_eq!(
        requested(Request::Pref(Pref::Downloads)),
        Effect::ChooseDownloads
    );
    assert_eq!(
        requested(Request::Pref(Pref::Import)),
        Effect::Shell(Command::Import)
    );
    assert_eq!(
        requested(Request::Pref(Pref::NewProfile)),
        Effect::Shell(Command::ChangeProfile(None))
    );
    assert_eq!(
        requested(Request::Pref(Pref::RestoreBackup)),
        Effect::Shell(Command::RestoreEarlierSidebar)
    );
    assert_eq!(
        requested(Request::Pref(Pref::DefaultModel)),
        Effect::Connect(None)
    );
    assert_eq!(
        requested(Request::Pref(Pref::DeleteAccount)),
        Effect::DeleteAccount
    );
    assert_eq!(
        requested(Request::Pref(Pref::AddProvider)),
        Effect::Connect(None)
    );
}

#[test]
fn turning_sync_off_while_signed_in_signs_out() {
    let mut state = build_settings_snapshot(&Live {
        account: signed_in(),
        ..live()
    });
    state.prefs.sync = true;
    let change = state.toggle(Pref::Sync).unwrap();
    assert_eq!(changed(&state, change), Effect::SignOut);
}

#[test]
fn switches_reach_their_real_setters() {
    let mut state = build_settings_snapshot(&live());
    let toggled = |state: &mut SettingsState, pref| {
        let change = state.toggle(pref).expect("a switch");
        changed(state, change)
    };
    assert_eq!(
        toggled(&mut state, Pref::Shield),
        Effect::Core(CoreSwitch::AdBlocking, false)
    );
    assert_eq!(
        toggled(&mut state, Pref::CrashReports),
        Effect::Telemetry(Telemetry::CrashReports, true)
    );
    assert_eq!(
        toggled(&mut state, Pref::DailyCounts),
        Effect::Telemetry(Telemetry::DailyCount, true)
    );
    assert_eq!(
        toggled(&mut state, Pref::Threads),
        Effect::Agents(AgentEdit::Threads(false))
    );
    assert_eq!(
        toggled(&mut state, Pref::CleanLinks),
        Effect::App(AppSwitch::CleanLinks, false)
    );
    assert_eq!(
        toggled(&mut state, Pref::AutoUpdate),
        Effect::AutomaticUpdates(false)
    );
    assert_eq!(
        toggled(&mut state, Pref::SavePasswords),
        Effect::Saving("Work".into(), Saving::Passwords, false)
    );
}

#[test]
fn invariants_keep_agent_autofill_and_strict_webrtc() {
    let mut state = build_settings_snapshot(&live());
    for pref in [Pref::AgentAutofill, Pref::WebRtcPublicOnly] {
        let change = state.toggle(pref).expect("a switch");
        assert_eq!(changed(&state, change), Effect::Kept(pref));
    }
    let fresh = build_settings_snapshot(&live());
    assert!(!fresh.scope().prefs.agent_autofill);
    assert!(fresh.prefs.webrtc_public_interface_only);
}

#[test]
fn choices_reach_appearance_updates_and_ui2_prefs() {
    let mut state = build_settings_snapshot(&live());
    let change = state.choose(Pref::Theme, 2).unwrap();
    assert_eq!(changed(&state, change), Effect::Appearance(2));
    let change = state.choose(Pref::ReleaseTrack, 1).unwrap();
    assert_eq!(changed(&state, change), Effect::Follow(Track::Nightly));
    let change = state.choose(Pref::Sidebar, 1).unwrap();
    let Effect::Ui2(prefs) = changed(&state, change) else {
        panic!("sidebar goes to the ui2 prefs");
    };
    assert_eq!(prefs.sidebar, Sidebar::Pinned);
    let change = state.choose(Pref::PageZoom, 7).unwrap();
    assert_eq!(changed(&state, change), Effect::PageZoom(1.25));
    let change = state.choose(Pref::ArchiveAfter, 4).unwrap();
    assert_eq!(changed(&state, change), Effect::ArchiveAfter(-1.));
}

#[test]
fn turning_sync_on_while_signed_out_signs_in() {
    let mut state = build_settings_snapshot(&live());
    let change = state.toggle(Pref::Sync).unwrap();
    assert_eq!(changed(&state, change), Effect::SignIn);
}

#[test]
fn every_request_routes() {
    let grant = SiteGrant {
        site: "example.com".into(),
        agent: "claude-1".into(),
        name: "Claude Code".into(),
        never: true,
    };
    let state = build_settings_snapshot(&live());
    assert_eq!(requested(Request::Close), Effect::Close);
    assert_eq!(
        requested(Request::Pref(Pref::DefaultBrowser)),
        Effect::MakeDefault
    );
    assert_eq!(
        requested(Request::Pref(Pref::CheckNow)),
        Effect::CheckForUpdates
    );
    assert_eq!(
        requested(Request::Pref(Pref::Source)),
        Effect::Open(woven_ui::settings::SOURCE)
    );
    assert_eq!(
        requested(Request::Provider("Claude".into())),
        Effect::Connect(Some("Claude".into()))
    );
    assert_eq!(requested(Request::Stage), Effect::Stage);
    assert_eq!(
        requested(Request::Pref(Pref::ResetShortcuts)),
        Effect::ResetShortcuts
    );
    assert_eq!(
        changed(&state, Change::Revoke(grant)),
        Effect::Agents(AgentEdit::Revoke {
            agent: "claude-1".into(),
            site: "example.com".into(),
        })
    );
    assert_eq!(
        changed(
            &state,
            Change::Unblock {
                profile: "Work".into(),
                site: "bank.example".into(),
            }
        ),
        Effect::Agents(AgentEdit::Unfence {
            profile: "Work".into(),
            site: "bank.example".into(),
        })
    );
    assert_eq!(
        changed(
            &state,
            Change::Block {
                profile: "Work".into(),
                site: "bank.example".into(),
            }
        ),
        Effect::Agents(AgentEdit::Fence {
            profile: "Work".into(),
            site: "bank.example".into(),
        })
    );
}

#[test]
fn link_rules_round_trip_and_keep_rules_the_window_cannot_show() {
    let mut state = build_settings_snapshot(&live());
    let change = state.add_rule("Docs.Example.com", 2).unwrap();
    let Effect::LinkRules(shown) = changed(&state, change) else {
        panic!("rules go to the link rules host");
    };
    let merged = merged_rules(link_rules::Rules::default(), &shown);
    assert_eq!(merged.rules.len(), 2);
    assert_eq!(merged.rules[0].space, link_rules::FRONT);
    assert_eq!(shown_rules(&merged), shown);
    assert_eq!(&*shown[0].site, "docs.example.com");
}

#[test]
fn ui2_prefs_round_trip_through_text() {
    let prefs = Ui2Prefs {
        surface: SurfaceStyle::Solid,
        sidebar: Sidebar::Pinned,
        address_pill: AddressPill::Minimal,
        drag_to_split: false,
        show_full_url: true,
        hide_window_buttons: true,
        hover_video_preview: false,
        thread_access: Tier::Look,
        effort: Effort::High,
        private_threads: true,
    };
    assert_eq!(Ui2Prefs::parse(&prefs.to_text()), prefs);
    assert_eq!(
        Ui2Prefs::parse("nonsense\nsurface=Chrome"),
        Ui2Prefs::default()
    );
}

#[test]
fn show_full_url_defaults_off_toggles_and_saves() {
    let mut state = build_settings_snapshot(&live());
    assert!(state.shown(Pref::ShowFullUrl));
    assert!(!state.prefs.show_full_url);
    let change = state.toggle(Pref::ShowFullUrl).unwrap();
    let Effect::Ui2(saved) = changed(&state, change) else {
        panic!("the preference is saved with the other UI preferences");
    };
    assert!(saved.show_full_url);
    assert!(Ui2Prefs::parse(&saved.to_text()).show_full_url);
    assert!(!Ui2Prefs::default().show_full_url);
}

#[test]
fn hover_video_preview_defaults_on_toggles_off_and_saves() {
    let mut state = build_settings_snapshot(&live());
    assert!(state.shown(Pref::HoverVideoPreview));
    assert!(state.prefs.hover_video_preview);
    assert!(Ui2Prefs::default().hover_video_preview);
    let change = state.toggle(Pref::HoverVideoPreview).unwrap();
    let Effect::Ui2(saved) = changed(&state, change) else {
        panic!("the preference is saved with the other UI preferences");
    };
    assert!(!saved.hover_video_preview);
    assert!(!Ui2Prefs::parse(&saved.to_text()).hover_video_preview);
    assert!(Ui2Prefs::parse("").hover_video_preview);
}

#[test]
fn hide_window_buttons_toggles_and_saves_on_linux() {
    let mut state = build_settings_snapshot(&live());
    state.window_buttons_optional = true;
    assert!(state.shown(Pref::HideWindowButtons));
    assert!(!state.prefs.hide_window_buttons);
    let change = state.toggle(Pref::HideWindowButtons).unwrap();
    let Effect::Ui2(saved) = changed(&state, change) else {
        panic!("the preference is saved with the other UI preferences");
    };
    assert!(saved.hide_window_buttons);
    assert!(Ui2Prefs::parse(&saved.to_text()).hide_window_buttons);
    assert!(!Ui2Prefs::default().hide_window_buttons);
}

#[test]
fn hide_window_buttons_is_not_offered_off_linux() {
    let mut state = build_settings_snapshot(&live());
    state.window_buttons_optional = false;
    assert!(!state.shown(Pref::HideWindowButtons));
    assert!(
        !state
            .prefs_in(SettingsRoom::BrowsingDev, "Chrome & Navigation")
            .contains(&Pref::HideWindowButtons)
    );
    state.search("window buttons");
    assert!(state.results().unwrap().is_empty());
}

#[test]
fn search_engines_match_by_name() {
    let engines = vec![
        ("ddg".to_owned(), "DuckDuckGo".to_owned()),
        ("brave".to_owned(), "Brave".to_owned()),
    ];
    assert_eq!(search_choice("Brave"), Some(SearchEngine::Brave));
    assert_eq!(
        engine_keyword(&engines, SearchEngine::Brave).as_deref(),
        Some("brave")
    );
    assert_eq!(engine_keyword(&engines, SearchEngine::Kagi), None);
}

#[test]
fn carrying_fresh_state_keeps_the_room_and_query() {
    let mut state = build_settings_snapshot(&live());
    state.open(SettingsRoom::About);
    state.search("zoom");
    let fresh = build_settings_snapshot(&Live {
        crash_reports: true,
        ..live()
    });
    carry(&mut state, fresh);
    assert_eq!(state.room, SettingsRoom::About);
    assert_eq!(state.query(), "zoom");
    assert!(state.prefs.crash_reports);

    let moved = build_settings_snapshot(&Live {
        spaces: spaces()[..1].to_vec(),
        ..live()
    });
    carry(&mut state, moved);
    assert_eq!(state.room, SettingsRoom::About);
    assert_eq!(state.spaces().len(), 1);
}

#[test]
fn closing_settings_hands_the_keyboard_back_to_the_browser() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static HANDED: AtomicBool = AtomicBool::new(false);
    fn hand_back() {
        HANDED.store(true, Ordering::SeqCst);
    }
    super::after_close(hand_back);
    super::back_to_browser();
    assert!(HANDED.load(Ordering::SeqCst));
}

#[test]
fn settings_open_on_the_room_last_kept_unless_one_is_asked_for() {
    use crate::woven2_settings::room_to_open;
    assert_eq!(room_to_open(None, None), SettingsRoom::General);
    assert_eq!(
        room_to_open(None, Some(SettingsRoom::Threads)),
        SettingsRoom::Threads
    );
    assert_eq!(
        room_to_open(Some(SettingsRoom::About), Some(SettingsRoom::Threads)),
        SettingsRoom::About
    );
}

fn granted() -> Live {
    let mut live = live();
    live.profiles[0].lists.app_opens =
        app_open_sites("https://app.slack.com\tslack\nhttps://zoom.us\tzoommtg");
    live.profiles[1].lists = SiteLists {
        app_opens: app_open_sites("https://zoom.us\tzoommtg"),
        developer_mode: plain_sites("localhost\n127.0.0.1\nstaging.example\n"),
        system_engine: plain_sites("tv.example"),
        zoom: zoomed_sites("docs.example\t90\nnews.example\t125"),
    };
    live
}

#[test]
fn the_core_lists_read_as_sites_with_what_they_were_given() {
    let opens = app_open_sites("https://zoom.us\tzoommtg\nhttp://localhost:8080\tvscode\nbroken");
    assert_eq!(
        (opens.iter())
            .map(|it| (&*it.site, &*it.cue, &*it.key))
            .collect::<Vec<_>>(),
        [
            (
                "zoom.us",
                "Opens zoommtg: links without asking",
                "https://zoom.us\tzoommtg"
            ),
            (
                "localhost:8080",
                "Opens vscode: links without asking",
                "http://localhost:8080\tvscode"
            ),
        ]
    );
    let zoomed = zoomed_sites("news.example\t125\nodd.example\tlots\n\t90");
    assert_eq!(
        (zoomed.iter())
            .map(|it| (&*it.site, &*it.cue, &*it.key))
            .collect::<Vec<_>>(),
        [("news.example", "125%", "news.example")]
    );
    assert_eq!(
        (plain_sites("localhost\n\n tv.example \n").iter())
            .map(|it| &*it.key)
            .collect::<Vec<_>>(),
        ["localhost", "tv.example"]
    );
    assert!(plain_sites("").is_empty() && zoomed_sites("").is_empty());
}

#[test]
fn each_profile_shows_its_own_lists_in_the_rooms_that_own_them() {
    let mut state = build_settings_snapshot(&granted());
    assert_eq!(&*state.scope().name, "Work", "the front Space's profile");
    for (list, room, sites) in [
        (SiteList::Zoom, SettingsRoom::General, 2),
        (SiteList::AppOpens, SettingsRoom::PrivacyPasswords, 1),
        (SiteList::SystemEngine, SettingsRoom::BrowsingDev, 1),
        (SiteList::DeveloperMode, SettingsRoom::BrowsingDev, 3),
    ] {
        let pref = list.pref();
        assert_eq!(pref.room(), room, "{list:?}");
        assert!(state.shown(pref), "{list:?}");
        assert!(state.prefs_in(room, pref.group()).contains(&pref));
        assert_eq!(state.listed_sites(list).len(), sites, "{list:?}");
    }
    assert_eq!(
        state.cue(Pref::ZoomedSites).as_deref(),
        Some("Work: docs.example 90%, news.example 125%")
    );
    state.choose(Pref::ProfileScope, 0);
    assert_eq!(
        state.cue(Pref::AppOpens).as_deref(),
        Some("Personal: app.slack.com, zoom.us")
    );
    assert!(
        !state.shown(Pref::ZoomedSites),
        "a profile that zoomed nothing has no list"
    );
}

#[test]
fn taking_a_grant_back_reaches_the_core_for_its_profile() {
    let mut state = build_settings_snapshot(&granted());
    let cases = [
        (SiteList::AppOpens, 0, "https://zoom.us\tzoommtg"),
        (SiteList::DeveloperMode, 2, "staging.example"),
        (SiteList::SystemEngine, 0, "tv.example"),
        (SiteList::Zoom, 1, "news.example"),
    ];
    for (list, at, key) in cases {
        let before = state.listed_sites(list).len();
        let change = state.ungrant(list, at).expect("a listed site");
        assert_eq!(state.listed_sites(list).len(), before - 1, "{list:?}");
        assert!(state.listed_sites(list).iter().all(|it| &*it.key != key));
        assert_eq!(
            changed(&state, change),
            Effect::Ungrant("Work".into(), list, key.into())
        );
    }
    assert_eq!(state.ungrant(SiteList::SystemEngine, 0), None);
    assert!(
        !state.shown(Pref::EngineSites),
        "the last one taken back takes its row with it"
    );
    assert_eq!(
        state
            .profile("Personal")
            .unwrap()
            .prefs
            .lists
            .app_opens
            .len(),
        2,
        "the other profile keeps its own"
    );
}

fn with_outside_apps(starts: AppStarts) -> Live {
    Live {
        agents: LiveAgents {
            other_apps: true,
            others_start: Tier::Work,
            starts,
            ..LiveAgents::default()
        },
        ..live()
    }
}

#[test]
fn each_connected_outside_app_has_a_starting_level_of_its_own() {
    let starts = AppStarts {
        claude_code: Some(Tier::Work),
        command: Some(Tier::Look),
        ..AppStarts::default()
    };
    let mut state = build_settings_snapshot(&with_outside_apps(starts));
    let rows = state.prefs_in(SettingsRoom::Providers, "New tasks start at");
    assert_eq!(
        rows,
        [Pref::ClaudeCodeStarts, Pref::CommandStarts],
        "only connected apps"
    );
    let change = state.choose(Pref::ClaudeCodeStarts, 2).unwrap();
    assert_eq!(
        changed(&state, change),
        Effect::Agents(AgentEdit::StartsAt(Client::ClaudeCode, Tier::Full))
    );
    let change = state.choose(Pref::CommandStarts, 1).unwrap();
    assert_eq!(
        changed(&state, change),
        Effect::Agents(AgentEdit::StartsAt(Client::Command, Tier::Work))
    );
    assert!(
        state.choose(Pref::CodexStarts, 2).is_none(),
        "Codex isn't connected"
    );
    assert_eq!(state.prefs.starts.claude_code, Some(Tier::Full));
    assert_eq!(state.prefs.starts.command, Some(Tier::Work));

    let off = Live {
        agents: LiveAgents {
            other_apps: false,
            ..with_outside_apps(starts).agents
        },
        ..live()
    };
    let state = build_settings_snapshot(&off);
    assert!(
        (state.prefs_in(SettingsRoom::Providers, "New tasks start at")).is_empty(),
        "no outside app connects while MCP is off"
    );
}

#[test]
fn the_default_for_apps_is_the_agents_own_and_goes_back_to_them() {
    let mut state = build_settings_snapshot(&with_outside_apps(AppStarts::default()));
    assert_eq!(state.prefs.mcp_access, Tier::Work, "read from agents");
    let change = state.choose(Pref::McpAccess, 0).unwrap();
    assert_eq!(
        changed(&state, change),
        Effect::Agents(AgentEdit::OthersStart(Tier::Look))
    );
}

#[test]
fn a_never_answer_is_removed_and_an_always_one_revoked() {
    let never = SiteGrant {
        site: "bank.example".into(),
        agent: "codex".into(),
        name: "Codex".into(),
        never: true,
    };
    let always = SiteGrant {
        never: false,
        ..never.clone()
    };
    assert_eq!(
        (never.cue().as_str(), never.action()),
        ("Codex · Never", "Remove")
    );
    assert_eq!(
        (always.cue().as_str(), always.action()),
        ("Codex · Always allowed", "Revoke")
    );
    let live = Live {
        agents: LiveAgents {
            grants: vec![never.clone()],
            ..LiveAgents::default()
        },
        ..live()
    };
    let mut state = build_settings_snapshot(&live);
    let change = state.revoke(0).unwrap();
    assert_eq!(
        changed(&state, change),
        Effect::Agents(AgentEdit::Revoke {
            agent: "codex".into(),
            site: "bank.example".into(),
        })
    );
    assert!(state.grants.is_empty(), "the row goes with it");
}
