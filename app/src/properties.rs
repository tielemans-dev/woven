use proptest::prelude::*;

use crate::agents::fence::{entry_for, host_of};
use crate::agents::sensitive::Sensitive;
use crate::agents::site;
use crate::agents::tier::{Tier, Why};
use crate::boosts::site_of as boost_site_of;
use crate::link_rules::{Condition, FRONT, LITTLE, Rule, Rules};
use crate::sortable::{gap_at, shifts_for, slot_shift};

const ALL_WHY: [Why; 13] = [
    Why::Act,
    Why::Message,
    Why::Order,
    Why::Sensitive,
    Why::Download,
    Why::Discard,
    Why::Request,
    Why::Fenced,
    Why::Never,
    Why::SignIn,
    Why::SignInSensitive,
    Why::InUse,
    Why::Folder,
];

fn label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,8}".prop_filter("skip www label", |s| s != "www")
}

fn domain() -> impl Strategy<Value = String> {
    (label(), label()).prop_map(|(a, b)| format!("{a}.{b}"))
}

fn repeated_www() -> impl Strategy<Value = String> {
    (0usize..4, prop_oneof![Just("www."), Just("WWW.")]).prop_map(|(n, www)| www.repeat(n))
}

proptest! {
    #[test]
    fn fence_host_of_and_boost_site_of_keep_their_own_answers_past_repeated_www(
        www in repeated_www(),
        rest in prop_oneof![domain(), Just(String::new()), Just("www".to_string()), label()],
        dots in "\\.{0,2}",
    ) {
        let url = format!("https://{www}{rest}{dots}/");
        if let Some(host) = host_of(&url) {
            prop_assert_eq!(host_of(&host), Some(host.clone()));
            prop_assert!(!host.starts_with("www."));
        }
        if let Some(site) = boost_site_of(&url) {
            prop_assert_eq!(boost_site_of(&format!("https://{site}/")), Some(site.clone()));
        }
    }

    #[test]
    fn fence_host_of_is_idempotent_and_canonicalizes_variants(
        d in domain(),
        scheme in prop_oneof![Just("http"), Just("https"), Just("HTTP"), Just("HTTPS")],
        www in prop_oneof![Just(""), Just("www."), Just("WWW.")],
        dots in 0usize..=3,
        port in prop_oneof![Just(""), Just(":80"), Just(":443"), Just(":8443")],
        creds in prop_oneof![Just(""), Just("user@"), Just("user:pass@")],
        tail in prop_oneof![Just(""), Just("/"), Just("/a/b?x=1#top")],
    ) {
        let trailing = ".".repeat(dots);
        let url = format!("{scheme}://{creds}{www}{d}{trailing}{port}{tail}");
        let canonical = host_of(&url).expect("valid http(s) url has host");
        prop_assert_eq!(canonical.as_str(), d.as_str());
        prop_assert_eq!(host_of(&canonical), Some(canonical.clone()));
        prop_assert_eq!(site(&url), d);
    }

    #[test]
    fn site_and_fence_reject_backslash_authority_confusion(
        real in domain(),
        decoy in domain(),
    ) {
        let url = format!("https://{real}\\@{decoy}/login");
        prop_assert_eq!(host_of(&url), Some(real.clone()));
        prop_assert_eq!(site(&url), real);
    }

    #[test]
    fn fence_entry_for_matches_exact_and_subdomains_without_prefix_or_suffix_confusion(
        base in domain(),
        sub in label(),
        prefix in "[a-z]{1,4}",
        suffix in label(),
    ) {
        let fenced = vec![base.clone()];
        prop_assert_eq!(entry_for(&fenced, &base), Some(base.as_str()));
        prop_assert_eq!(entry_for(&fenced, &format!("{base}.")), Some(base.as_str()));
        prop_assert_eq!(entry_for(&fenced, &base.to_ascii_uppercase()), Some(base.as_str()));
        prop_assert_eq!(entry_for(&fenced, &format!("{sub}.{base}")), Some(base.as_str()));
        prop_assert_eq!(entry_for(&fenced, &format!("{sub}.{base}.")), Some(base.as_str()));
        prop_assert_eq!(entry_for(&fenced, &format!("{prefix}{base}")), None);
        prop_assert_eq!(entry_for(&fenced, &format!("{base}.{suffix}.example")), None);
    }

    #[test]
    fn fence_host_of_rejects_non_web_schemes(
        scheme in prop_oneof!["file", "javascript", "data", "chrome", "chrome-extension", "ftp", "blob"],
        rest in "[a-z0-9./_-]{1,20}",
    ) {
        let url = format!("{scheme}://{rest}");
        prop_assert_eq!(host_of(&url), None);
    }

    #[test]
    fn fence_canonicalizes_shorthand_ipv4_and_ipv6(a in 1u8..=223, d in 1u8..=254) {
        let canonical_v4 = format!("{a}.0.0.{d}");
        let shorthand_v4 = format!("{a}.{d}");
        let fenced = vec![canonical_v4.clone()];
        prop_assert_eq!(entry_for(&fenced, &shorthand_v4), Some(canonical_v4.as_str()));
        let fenced_v6 = vec!["[::1]".to_string()];
        prop_assert_eq!(entry_for(&fenced_v6, "[0:0::1]"), Some("[::1]"));
        prop_assert_eq!(site("http://[0:0::1]:8080/"), "[::1]");
    }

    #[test]
    fn sensitive_mark_keeps_sorted_unique_and_round_trips_through_saved(
        ops in proptest::collection::vec((prop_oneof!["default", "work"], domain(), any::<bool>()), 1..40),
    ) {
        let mut sensitive = Sensitive::default();
        for (profile, host, on) in &ops {
            sensitive.mark(profile, host, *on);
            let listed = sensitive.listed(profile);
            prop_assert!(listed.windows(2).all(|w| w[0] < w[1]));
        }
        let mut reloaded = Sensitive::default();
        reloaded.load(Some(&sensitive.saved()), None);
        prop_assert_eq!(reloaded.profiles(), sensitive.profiles());
        for profile in ["default", "work"] {
            prop_assert_eq!(reloaded.listed(profile), sensitive.listed(profile));
            for (_, host, _) in &ops {
                prop_assert_eq!(reloaded.of(profile, host), sensitive.of(profile, host));
                prop_assert_eq!(
                    reloaded.of(profile, &format!("sub.{host}.")),
                    sensitive.of(profile, host)
                );
            }
        }
    }

    #[test]
    fn link_rule_is_invariant_to_scheme_case_www_slash_query_and_fragment(
        d in domain(),
        path in "[a-z0-9-]{1,10}",
        scheme in prop_oneof![Just("http"), Just("https")],
        www in prop_oneof![Just(""), Just("www.")],
        query in prop_oneof![Just(""), Just("?a=1&b=2")],
        frag in prop_oneof![Just(""), Just("#sec")],
    ) {
        let rule = Rule {
            condition: Condition::Is,
            text: format!("https://{d}/{path}"),
            space: 7,
        };
        let variant = format!("{scheme}://{www}{}/{path}///{query}{frag}", d.to_ascii_uppercase());
        prop_assert!(rule.matches(&variant));
        let contains = Rule {
            condition: Condition::Contains,
            text: d.clone(),
            space: 7,
        };
        prop_assert!(contains.matches(&variant));
    }

    #[test]
    fn link_rules_route_with_only_returns_valid_destinations(
        spaces in proptest::collection::vec(1u64..10, 0..5),
        rule_spaces in proptest::collection::vec(prop_oneof![Just(FRONT), Just(LITTLE), 1u64..12], 0..6),
        otherwise in prop_oneof![Just(LITTLE), 1u64..12],
        little in any::<bool>(),
        target in domain(),
    ) {
        let rules = Rules {
            rules: rule_spaces
                .into_iter()
                .map(|space| Rule {
                    condition: Condition::Contains,
                    text: target.clone(),
                    space,
                })
                .collect(),
            otherwise,
        };
        let (dest, matched) = rules.route_with(&format!("https://{target}/"), &spaces, little);
        prop_assert!(dest == 0 || (dest == LITTLE && little) || spaces.contains(&dest));
        if let Some(index) = matched {
            prop_assert!(index < rules.rules.len());
        }
    }

    #[test]
    fn sortable_gap_and_shifts_form_a_valid_permutation(
        count in 1usize..20,
        from_raw in 0usize..20,
        at in -500.0f32..2000.0,
        pitch in 10.0f32..80.0,
    ) {
        let from = from_raw % count;
        let cells = vec![pitch; count];
        let gap = gap_at(&cells, 0.0, from, at);
        prop_assert!(gap < count);
        prop_assert!(shifts_for(count, from, from, pitch).is_empty());
        prop_assert_eq!(slot_shift(from, from, pitch), 0.0);

        let shifts = shifts_for(count, from, gap, pitch);
        let mut slots = vec![false; count];
        slots[gap] = true;
        for index in 0..count {
            if index == from {
                continue;
            }
            let delta = shifts
                .iter()
                .find(|(item, _)| *item == index)
                .map_or(0.0, |(_, delta)| *delta);
            let moved = (index as f32 + delta / pitch).round() as isize;
            prop_assert!(moved >= 0 && (moved as usize) < count);
            let moved = moved as usize;
            prop_assert!(!slots[moved], "duplicate visual slot {moved}");
            slots[moved] = true;
        }
        prop_assert!(slots.into_iter().all(|used| used));
    }
}

#[test]
fn tier_lattice_is_monotonic_and_never_allows_fenced_or_never() {
    for why in ALL_WHY {
        assert!(!Tier::Full.allows(Why::Fenced));
        assert!(!Tier::Full.allows(Why::Never));
        for (low, high) in [(Tier::Look, Tier::Work), (Tier::Work, Tier::Full)] {
            if low.allows(why) {
                assert!(
                    high.allows(why),
                    "{why:?} allowed at {low:?} but not {high:?}"
                );
            }
        }
        for tier in Tier::ALL {
            assert_eq!(Tier::from_id(tier.id()), Some(tier));
            match tier.lifting(why) {
                Some(lifted) => {
                    assert!(lifted > tier && lifted.allows(why));
                    for between in Tier::ALL {
                        if between > tier && between < lifted {
                            assert!(!between.allows(why));
                        }
                    }
                }
                None => {
                    for above in Tier::ALL {
                        if above > tier {
                            assert!(!above.allows(why));
                        }
                    }
                }
            }
        }
    }
}
