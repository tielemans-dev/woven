use chrono::{Datelike, TimeZone, Utc};

use super::*;

const HOUR: i64 = 3600 * 1000;
const DAY: i64 = 24 * HOUR;

fn noon(year: i32, month: u32, day: u32) -> i64 {
    (Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).single())
        .expect("a time")
        .timestamp_millis()
}

fn now() -> i64 {
    noon(2026, 6, 15)
}

fn daily(from: i64, to: i64) -> Vec<i64> {
    (from..=to).map(|ago| now() - ago * DAY).collect()
}

fn kept_now(times: &[i64]) -> Vec<i64> {
    kept(times, now(), &Utc)
}

#[test]
fn ten_are_kept_from_today() {
    let times: Vec<i64> = (0..12).map(|hour| now() - hour * HOUR).collect();
    assert_eq!(kept_now(&times), times[..10]);
}

#[test]
fn the_newest_of_each_of_the_ten_days_before_is_kept() {
    let times: Vec<i64> = (1..=10)
        .flat_map(|ago| [now() - ago * DAY + 3 * HOUR, now() - ago * DAY])
        .collect();
    let newest: Vec<i64> = times.iter().step_by(2).copied().collect();
    assert_eq!(kept_now(&times), newest);
}

#[test]
fn the_newest_of_each_week_is_kept_to_a_month_back() {
    let expected = [
        noon(2026, 6, 4),
        noon(2026, 5, 31),
        noon(2026, 5, 24),
        noon(2026, 5, 17),
    ];
    assert_eq!(kept_now(&daily(11, 31)), expected);
}

#[test]
fn the_newest_of_each_month_is_kept_to_a_year_back() {
    let kept = kept_now(&daily(32, 400));
    assert_eq!(kept.len(), 12);
    assert_eq!(kept[0], noon(2026, 5, 14));
    assert_eq!(kept[11], noon(2025, 6, 30));
    for time in &kept[1..] {
        let day = Utc.timestamp_millis_opt(*time).unwrap();
        let next = Utc.timestamp_millis_opt(time + DAY).unwrap();
        assert_ne!(
            day.month(),
            next.month(),
            "not the last of its month: {day}"
        );
    }
}

#[test]
fn the_schedule_keeps_each_kind_together() {
    let mut times = vec![now(), now() - 2 * HOUR];
    times.extend(daily(1, 400));
    assert_eq!(kept_now(&times).len(), 28);
}

#[test]
fn one_from_the_future_counts_as_today() {
    let times = [now() + 3 * DAY, now()];
    assert_eq!(kept_now(&times), times);
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("woven-backups-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    dir
}

fn sidebar(name: &str) -> Session {
    Session::parse(&format!(
        r#"{{"spaces": [{{"name": "{name}", "pinned": [], "today": []}}]}}"#
    ))
    .expect("a session")
}

#[test]
fn a_backup_waits_an_hour_after_the_last_unless_asked_for() {
    let folder = scratch("gap");
    let now = Local::now().timestamp_millis();
    assert_eq!(back_up(&folder, Some(&sidebar("A")), now, false), [now]);
    assert_eq!(
        back_up(&folder, Some(&sidebar("B")), now + 60_000, false),
        [now]
    );
    let forced = back_up(&folder, Some(&sidebar("C")), now + 120_000, true);
    assert_eq!(forced, [now + 120_000, now]);
    assert_eq!(read(&folder, now).unwrap().spaces[0].name, "A");
    assert_eq!(read(&folder, now + 120_000).unwrap().spaces[0].name, "C");
    assert_eq!(list(&folder), forced);
    _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn listing_alone_takes_none_and_drops_those_not_kept() {
    let folder = scratch("list");
    std::fs::create_dir_all(&folder).unwrap();
    let now = Local::now().timestamp_millis();
    let old = now - 800 * DAY;
    std::fs::write(folder.join(format!("{old}.json")), "{}").unwrap();
    std::fs::write(folder.join("notes.txt"), "").unwrap();
    assert!(back_up(&folder, None, now, false).is_empty());
    assert!(!folder.join(format!("{old}.json")).exists());
    assert!(folder.join("notes.txt").exists());
    _ = std::fs::remove_dir_all(&folder);
}
