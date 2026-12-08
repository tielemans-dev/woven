use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate, TimeZone};

use crate::spaces::Session;

pub const FOLDER: &str = "Sidebar Backups";

pub const GAP_MS: i64 = 3600 * 1000;

const TODAY: usize = 10;
const DAILY_FOR: i64 = 10;
const WEEKLY_FOR: i64 = 31;
const MONTHLY_FOR: i64 = 365;

pub fn kept<Zone: TimeZone>(times: &[i64], now: i64, zone: &Zone) -> Vec<i64> {
    let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).expect("a date");
    let date = |time: i64| {
        zone.timestamp_millis_opt(time)
            .single()
            .map(|it| it.date_naive())
    };
    let day = |date: NaiveDate| date.signed_duration_since(epoch).num_days();
    let Some(today) = date(now).map(day) else {
        return Vec::new();
    };
    let mut from_today = 0;
    let mut spans: HashSet<(u8, i64)> = HashSet::new();
    let mut kept = Vec::new();
    for &time in times {
        let Some(date) = date(time) else {
            continue;
        };
        let ago = (today - day(date)).max(0);
        let keep = if ago == 0 {
            from_today += 1;
            from_today <= TODAY
        } else if ago <= DAILY_FOR {
            spans.insert((0, day(date)))
        } else if ago <= WEEKLY_FOR {
            spans.insert((1, (day(date) + 3) / 7))
        } else if ago <= MONTHLY_FOR {
            spans.insert((2, i64::from(date.year()) * 12 + i64::from(date.month())))
        } else {
            false
        };
        if keep {
            kept.push(time);
        }
    }
    kept
}

pub fn label(time: i64) -> String {
    match Local.timestamp_millis_opt(time).single() {
        Some(at) => at.format("%A, %B %-d, %Y, %-I:%M %p").to_string(),
        None => time.to_string(),
    }
}

pub fn folder(profile: &Path) -> PathBuf {
    profile.join(FOLDER)
}

fn path(folder: &Path, time: i64) -> PathBuf {
    folder.join(format!("{time}.json"))
}

pub fn list(folder: &Path) -> Vec<i64> {
    let mut times: Vec<i64> = (std::fs::read_dir(folder).into_iter().flatten().flatten())
        .filter(|entry| entry.file_type().is_ok_and(|it| it.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_suffix(".json")?.parse().ok()
        })
        .collect();
    times.sort_unstable_by(|a, b| b.cmp(a));
    times
}

pub fn back_up(folder: &Path, sidebar: Option<&Session>, now: i64, force: bool) -> Vec<i64> {
    let mut times = list(folder);
    let due = force
        || times
            .first()
            .is_none_or(|newest| (now - newest).abs() >= GAP_MS);
    if let Some(sidebar) = sidebar.filter(|_| due) {
        let written = std::fs::create_dir_all(folder)
            .and_then(|()| crate::write_file(&path(folder, now), &sidebar.to_text()));
        if written.is_ok() && !times.contains(&now) {
            times.insert(0, now);
        }
    }
    let kept = kept(&times, now, &Local);
    for time in times.iter().filter(|time| !kept.contains(time)) {
        _ = std::fs::remove_file(path(folder, *time));
    }
    kept
}

pub fn read(folder: &Path, time: i64) -> Option<Session> {
    Session::parse(&std::fs::read_to_string(path(folder, time)).ok()?)
}

#[cfg(test)]
mod tests;
