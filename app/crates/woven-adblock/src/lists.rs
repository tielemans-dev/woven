use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value, json};
use woven_core_ffi::log;

use crate::Setup;

pub const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
pub const FIRST_UPDATE: Duration = Duration::from_secs(37);
pub const FIRST_UPDATE_OF_STALE_LISTS: Duration = Duration::from_secs(2);
pub const LARGEST: u64 = 16 * 1024 * 1024;
pub const CHOICES: &str = "Choices.json";
pub const DOWNLOADED: &str = "Lists";
pub const FILTERS_SWITCH: &str = "--ad-block-filters=";
pub const COOKIE_NOTICE_LISTS: [&str; 2] = ["fanboy-cookiemonster", "ublock-cookies-easylist"];

const UPDATE_AFTER: Duration = Duration::from_secs(5 * 24 * 60 * 60);
const GROUPS: [&str; 7] = [
    "default",
    "ads",
    "privacy",
    "malware",
    "multipurpose",
    "annoyances",
    "regions",
];
const WHITESPACE: &[char] = &[' ', '\t', '\n', '\x0B', '\x0C', '\r'];

fn group_rank(group: &str) -> Option<usize> {
    GROUPS.iter().position(|known| *known == group)
}

fn is_comment(line: &str) -> bool {
    if line.starts_with(['!', '[']) {
        return true;
    }
    let mut chars = line.chars();
    if chars.next() != Some('#') {
        return false;
    }
    chars.next().is_none_or(|second| !"#@?$%".contains(second))
}

fn trimmed_lines(list: &str) -> impl Iterator<Item = &str> {
    list.split('\n').map(|line| line.trim_matches(WHITESPACE))
}

pub fn page_looks(last_look: Option<Instant>, now: Instant) -> bool {
    last_look.is_some_and(|last| now.saturating_duration_since(last) >= LOOK_EVERY)
}

pub fn rules(list: &str) -> usize {
    trimmed_lines(list)
        .filter(|line| !line.is_empty() && !is_comment(line))
        .count()
}

fn number(text: &str, at: usize, digits: usize) -> Option<i64> {
    let part = text.get(at..at + digits)?;
    (part.bytes().all(|byte| byte.is_ascii_digit())).then(|| part.parse().ok())?
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn utc(date: [i64; 6]) -> Option<i64> {
    let [year, month, day, hour, minute, second] = date;
    let fits = (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..=60).contains(&second);
    fits.then(|| days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

fn iso_time(text: &str) -> Option<i64> {
    let year = number(text, 0, 4)?;
    let (month, day) = (number(text, 5, 2)?, number(text, 8, 2)?);
    let mut rest = &text[10..];
    let (mut hour, mut minute, mut second) = (0, 0, 0);
    if rest.starts_with(['T', ' ']) {
        hour = number(rest, 1, 2)?;
        minute = (rest.len() >= 6 && rest.as_bytes()[3] == b':')
            .then(|| number(rest, 4, 2))
            .flatten()?;
        rest = rest.get(6..).unwrap_or("");
        if rest.starts_with(':') {
            second = number(rest, 1, 2)?;
            rest = rest.get(3..).unwrap_or("");
        }
    }
    (rest.is_empty() || rest == "Z")
        .then(|| utc([year, month, day, hour, minute, second]))
        .flatten()
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn offset(token: &str) -> Option<i64> {
    let sign = match token.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits = token.get(1..)?.replace(':', "");
    let (hours, minutes) = (number(&digits, 0, 2)?, number(&digits, 2, 2)?);
    (digits.len() == 4).then_some(sign * (hours * 3600 + minutes * 60))
}

fn written_time(text: &str) -> Option<i64> {
    let (mut year, mut month, mut day, mut clock, mut zone) = (None, None, None, None, None);
    for token in text.split([' ', ',']).filter(|token| !token.is_empty()) {
        let lower = token.to_ascii_lowercase();
        if let Some(at) = MONTHS.iter().position(|name| lower.starts_with(name)) {
            month = Some(at as i64 + 1);
        } else if DAYS.iter().any(|name| lower.starts_with(name)) {
        } else if matches!(lower.as_str(), "gmt" | "utc" | "ut" | "z") {
            zone = Some(0);
        } else if let Some(shift) = offset(token) {
            zone = Some(shift);
        } else if token.contains(':') {
            let mut parts = token.split(':').map(|part| number(part, 0, part.len()));
            let (hour, minute, second) = (parts.next()??, parts.next()??, parts.next());
            clock = Some((hour, minute, second.unwrap_or(Some(0))?));
        } else if token.len() == 4 {
            year = Some(number(token, 0, 4)?);
        } else if token.len() <= 2 {
            day = Some(number(token, 0, token.len())?);
        } else {
            return None;
        }
    }
    let (hour, minute, second) = clock.unwrap_or((0, 0, 0));
    let at = utc([year?, month?, day?, hour, minute, second])?;
    Some(at - zone.unwrap_or(0))
}

fn read_time(text: &str) -> Option<i64> {
    let iso = number(text, 0, 4).is_some()
        && text.len() >= 10
        && text.as_bytes()[4] == b'-'
        && text.as_bytes()[7] == b'-';
    match iso {
        true => iso_time(text),
        false => written_time(text),
    }
}

pub fn updated(list: &str) -> Option<i64> {
    const NAMES: [&str; 3] = ["updated:", "last modified:", "last updated:"];
    for line in trimmed_lines(list).filter(|line| !line.is_empty()) {
        if !is_comment(line) {
            return None;
        }
        let text = line[1..].trim_start_matches(WHITESPACE);
        for name in NAMES {
            let named = text
                .get(..name.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(name));
            if named {
                return read_time(text[name.len()..].trim_matches(WHITESPACE));
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Download {
    Taken,
    Refused,
    NothingNew,
}

pub fn judge(downloaded: &[u8], last_good: Option<&str>) -> Download {
    let Ok(text) = std::str::from_utf8(downloaded) else {
        return Download::Refused;
    };
    if text.trim_start_matches(WHITESPACE).starts_with('<') || text.contains('\0') {
        return Download::Refused;
    }
    let count = rules(text);
    if count == 0 {
        return Download::Refused;
    }
    let Some(last_good) = last_good else {
        return Download::Taken;
    };
    if count * 2 < rules(last_good) {
        return Download::Refused;
    }
    match (updated(text), updated(last_good)) {
        (Some(new), Some(held)) if new == held => Download::NothingNew,
        (Some(new), Some(held)) if new < held => Download::Refused,
        _ => Download::Taken,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub key: String,
    pub group: String,
    pub title: String,
    pub shipped_on: bool,
    pub file: Option<PathBuf>,
    pub addresses: Vec<String>,
    pub update_after: Duration,
}

fn strings(entry: &Value, field: &str) -> Vec<String> {
    match &entry[field] {
        Value::String(one) => vec![one.clone()],
        Value::Array(several) => (several.iter())
            .filter_map(|address| address.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn is_https(address: &str) -> bool {
    address
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        && address.len() > 8
}

pub fn downloaded_file(downloaded: &Path, key: &str) -> PathBuf {
    downloaded.join(format!("{key}.txt"))
}

pub fn catalog(assets_json: &str, folder: &Path, downloaded: &Path) -> Vec<Listed> {
    let Ok(Value::Object(assets)) = serde_json::from_str::<Value>(assets_json) else {
        return Vec::new();
    };
    let mut lists: Vec<Listed> = (assets.into_iter())
        .filter_map(|(key, entry)| {
            let group = entry["group"].as_str()?;
            group_rank(group)?;
            (entry["content"].as_str() == Some("filters")).then_some(())?;
            let title = entry["title"].as_str()?;
            let file = Some(downloaded_file(downloaded, &key))
                .filter(|file| file.exists())
                .or_else(|| {
                    (strings(&entry, "contentURL").into_iter())
                        .filter(|address| !address.contains("://"))
                        .map(|address| folder.join(address))
                        .find(|file| file.exists())
                });
            let days = entry["updateAfter"].as_f64().filter(|days| *days > 0.0);
            Some(Listed {
                group: group.to_owned(),
                title: title.to_owned(),
                shipped_on: !entry["off"].as_bool().unwrap_or(false),
                file,
                addresses: (["cdnURLs", "contentURL"].iter())
                    .flat_map(|field| strings(&entry, field))
                    .filter(|address| is_https(address))
                    .collect(),
                update_after: days.map_or(UPDATE_AFTER, |days| {
                    Duration::from_secs_f64(days * 24.0 * 60.0 * 60.0)
                }),
                key,
            })
        })
        .collect();
    lists.sort_by_cached_key(|list| (group_rank(&list.group), list.title.to_lowercase()));
    lists
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub lists: BTreeMap<String, bool>,
    pub filters: Option<String>,
    pub cookie_notices_hidden: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            lists: BTreeMap::new(),
            filters: None,
            cookie_notices_hidden: true,
        }
    }
}

impl Choices {
    fn from_value(value: &Value) -> Choices {
        Choices {
            lists: (value["ad_block_lists"].as_object().into_iter().flatten())
                .filter_map(|(key, on)| Some((key.clone(), on.as_bool()?)))
                .collect(),
            filters: value["ad_block_filters"].as_str().map(str::to_owned),
            cookie_notices_hidden: value["cookie_notices_hidden"].as_bool().unwrap_or(true),
        }
    }

    pub fn to_json(&self) -> String {
        let mut value = json!({
            "ad_block_lists": self.lists,
            "cookie_notices_hidden": self.cookie_notices_hidden,
        });
        if let Some(filters) = &self.filters {
            value["ad_block_filters"] = filters.as_str().into();
        }
        value.to_string()
    }

    pub fn read(choices: &Path, spaces: &Path) -> (Choices, bool) {
        if let Ok(text) = fs::read_to_string(choices) {
            let value = serde_json::from_str(&text).unwrap_or(Value::Null);
            return (Choices::from_value(&value), false);
        }
        let carried = (fs::read_to_string(spaces).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|spaces| Choices::from_value(&spaces["settings"]));
        (carried.unwrap_or_default(), true)
    }

    pub fn keep(&self, choices: &Path) -> io::Result<()> {
        write_atomically(choices, self.to_json().as_bytes())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admin {
    pub lists: Option<Vec<String>>,
    pub filters: Option<Vec<String>>,
}

impl Admin {
    pub fn read(overwrite: &str) -> Admin {
        let value = serde_json::from_str::<Value>(overwrite).unwrap_or(Value::Null);
        let field = |name: &str| {
            value[name].as_array().map(|items| {
                (items.iter())
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
        };
        Admin {
            lists: value["filterLists"]
                .as_array()
                .filter(|lists| !lists.is_empty())
                .and_then(|_| field("filterLists")),
            filters: field("filters"),
        }
    }
}

pub fn switch_filters<'a>(args: impl DoubleEndedIterator<Item = &'a str>) -> Option<String> {
    let given = args
        .rev()
        .find_map(|arg| arg.strip_prefix(FILTERS_SWITCH))?;
    let lines: Vec<&str> = trimmed_lines(given)
        .filter(|line| !line.is_empty())
        .collect();
    Some(lines.join("\n"))
}

pub fn on_by_default(key: &str, shipped_on: bool, cookie_notices_hidden: bool) -> bool {
    match COOKIE_NOTICE_LISTS.contains(&key) {
        true => cookie_notices_hidden,
        false => shipped_on,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    pub group: String,
    pub title: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    pub key: String,
    pub addresses: Vec<String>,
    pub update_after: Duration,
    pub last_good: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub folder: PathBuf,
    pub downloaded: PathBuf,
    pub listed: Vec<Listed>,
    pub choices: Choices,
    pub admin: Admin,
    pub switch_filters: Option<String>,
}

impl Lists {
    fn user_on(&self, list: &Listed) -> bool {
        (self.choices.lists.get(&list.key).copied()).unwrap_or_else(|| {
            on_by_default(
                &list.key,
                list.shipped_on,
                self.choices.cookie_notices_hidden,
            )
        })
    }

    pub fn rows(&self) -> Vec<Row> {
        (self.listed.iter())
            .map(|list| Row {
                key: list.key.clone(),
                group: list.group.clone(),
                title: list.title.clone(),
                on: match &self.admin.lists {
                    Some(admin) => admin.contains(&list.key),
                    None => self.user_on(list),
                },
            })
            .collect()
    }

    pub fn locked(&self) -> bool {
        self.admin.lists.is_some()
    }

    pub fn set(&mut self, key: &str, on: bool) -> bool {
        let Some(list) = self.listed.iter().find(|list| list.key == key) else {
            return false;
        };
        if self.locked() {
            return false;
        }
        let default = on_by_default(key, list.shipped_on, self.choices.cookie_notices_hidden);
        match on == default {
            true => self.choices.lists.remove(key),
            false => self.choices.lists.insert(key.to_owned(), on),
        };
        true
    }

    pub fn cookie_notices_hidden(&self) -> bool {
        self.choices.cookie_notices_hidden
    }

    pub fn set_cookie_notices_hidden(&mut self, hidden: bool) {
        self.choices.cookie_notices_hidden = hidden;
        for key in COOKIE_NOTICE_LISTS {
            self.choices.lists.remove(key);
        }
    }

    pub fn user_filters(&self) -> Option<String> {
        (self.choices.filters.clone()).or_else(|| self.switch_filters.clone())
    }

    pub fn filters(&self) -> String {
        match &self.admin.filters {
            Some(admin) => admin.join("\n"),
            None => self.user_filters().unwrap_or_default(),
        }
    }

    pub fn filters_locked(&self) -> bool {
        self.admin.filters.is_some()
    }

    pub fn set_filters(&mut self, filters: &str) -> bool {
        if self.filters_locked() {
            return false;
        }
        self.choices.filters = Some(filters.trim_matches(WHITESPACE).to_owned());
        true
    }

    pub fn wants_carry(&self) -> bool {
        self.user_filters().is_none() && !self.filters_locked()
    }

    pub fn carry(&mut self, filters: &str) -> bool {
        if !self.wants_carry() {
            return false;
        }
        match filters.is_empty() {
            true => self.choices.filters = Some(String::new()),
            false => _ = self.set_filters(filters),
        }
        true
    }

    pub fn setup(&self) -> Option<Setup> {
        if self.listed.is_empty() {
            return None;
        }
        let on: Vec<String> = (self.rows().into_iter())
            .filter(|row| row.on)
            .map(|row| row.key)
            .collect();
        Some(Setup {
            folder: self.folder.clone(),
            lists: (self.listed.iter())
                .filter(|list| on.contains(&list.key))
                .filter_map(|list| list.file.clone())
                .collect(),
            filters: self.filters(),
        })
    }

    pub fn to_keep_current(&self) -> Vec<Current> {
        let rows = self.rows();
        (self.listed.iter().zip(rows))
            .filter(|(list, row)| row.on && !list.addresses.is_empty())
            .map(|(list, _)| Current {
                key: list.key.clone(),
                addresses: list.addresses.clone(),
                update_after: list.update_after,
                last_good: list.file.clone(),
            })
            .collect()
    }

    pub fn took(&mut self, keys: &[String]) {
        for list in &mut self.listed {
            if keys.contains(&list.key) {
                list.file = Some(downloaded_file(&self.downloaded, &list.key));
            }
        }
    }

    pub fn extension(&self) -> String {
        let mut choices = Map::new();
        if !self.listed.is_empty() {
            let (on, off): (Vec<&Listed>, Vec<&Listed>) =
                self.listed.iter().partition(|list| self.user_on(list));
            let keys = |lists: Vec<&Listed>| -> Vec<String> {
                lists.into_iter().map(|list| list.key.clone()).collect()
            };
            let on = std::iter::once("user-filters".to_owned()).chain(keys(on));
            choices.insert("on".into(), on.collect::<Vec<_>>().into());
            choices.insert("off".into(), keys(off).into());
        }
        if let Some(filters) = self.user_filters() {
            choices.insert("filters".into(), filters.into());
        }
        Value::Object(choices).to_string()
    }
}

fn age(file: &Path, now: SystemTime) -> Option<Duration> {
    let modified = fs::metadata(file).and_then(|meta| meta.modified()).ok()?;
    Some(now.duration_since(modified).unwrap_or_default())
}

pub fn long_out_of_date(lists: &[Current], downloaded: &Path, now: SystemTime) -> bool {
    lists.iter().any(|list| {
        age(&downloaded_file(downloaded, &list.key), now)
            .is_none_or(|age| age >= 2 * list.update_after)
    })
}

pub fn due(lists: Vec<Current>, downloaded: &Path, now: SystemTime) -> Vec<Current> {
    (lists.into_iter())
        .filter(|list| {
            age(&downloaded_file(downloaded, &list.key), now)
                .is_none_or(|age| age >= list.update_after)
        })
        .collect()
}

pub trait Fetch {
    fn fetch(&mut self, address: &str) -> Option<Vec<u8>>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub updated: Vec<String>,
    pub refused: usize,
}

fn write_atomically(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let written = fs::write(&part, bytes).and_then(|()| fs::rename(&part, file));
    if written.is_err() {
        _ = fs::remove_file(&part);
    }
    written
}

enum Kept {
    Yes,
    Refused,
    NothingNew,
    Other,
}

fn keep(list: &Current, downloaded: &Path, text: &[u8]) -> Kept {
    let last_good = (list.last_good.as_ref()).and_then(|file| fs::read(file).ok());
    let last_good = last_good.as_deref().map(String::from_utf8_lossy);
    match judge(text, last_good.as_deref()) {
        Download::NothingNew => Kept::NothingNew,
        Download::Refused => {
            let held = last_good.as_deref().unwrap_or("");
            let text = String::from_utf8_lossy(text);
            log!(
                "browser: ad block list {}: refused a download of {} rules, updated {:?}, as it \
                 isn't a list, lost more than half the last good copy's {} rules or is older \
                 than its {:?}",
                list.key,
                rules(&text),
                updated(&text),
                rules(held),
                updated(held)
            );
            Kept::Refused
        }
        Download::Taken => match write_atomically(&downloaded_file(downloaded, &list.key), text) {
            Ok(()) => Kept::Yes,
            Err(_) => Kept::Other,
        },
    }
}

fn keep_held(list: &Current, downloaded: &Path) {
    if let Some(held) = (list.last_good.as_ref()).and_then(|file| fs::read(file).ok()) {
        _ = write_atomically(&downloaded_file(downloaded, &list.key), &held);
    }
}

pub fn update(due: Vec<Current>, downloaded: &Path, fetch: &mut dyn Fetch) -> Outcome {
    let mut outcome = Outcome::default();
    'lists: for list in due {
        let mut nothing_new = false;
        for address in &list.addresses {
            let Some(text) = fetch.fetch(address) else {
                continue;
            };
            match keep(&list, downloaded, &text) {
                Kept::NothingNew => nothing_new = true,
                Kept::Refused => outcome.refused += 1,
                Kept::Yes => {
                    outcome.updated.push(list.key.clone());
                    continue 'lists;
                }
                Kept::Other => continue 'lists,
            }
        }
        if nothing_new {
            keep_held(&list, downloaded);
        }
    }
    outcome
}

#[cfg(test)]
mod tests;
