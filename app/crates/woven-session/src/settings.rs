use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

pub mod sync;

pub const FILE: &str = "Settings.json";
pub const SPACES_FILE: &str = "Spaces.json";

pub const AGENT_TABS_CLOSE_CHOICES: [f64; 7] = [0., 300., 600., 900., 1800., 3600., 7200.];
pub const AGENT_TABS_CLOSE_DEFAULT: f64 = 900.;

pub const HOVER_KINDS_ALL: i32 = 15;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub archive_after: f64,
    pub little_archive_after: f64,
    pub little_windows: bool,
    pub haptics: bool,
    pub warn_before_quitting: bool,
    pub archive_noted: bool,
    pub restore_windows: bool,
    pub warn_moving_profiles: bool,
    pub unload_idle_tabs: bool,
    pub ad_blocking: bool,
    pub cookie_notices_hidden: bool,
    pub ad_block_lists: BTreeMap<String, bool>,
    pub ad_block_filters: Option<String>,
    pub send_crash_reports: bool,
    pub relay_calls: bool,
    pub link_previews: bool,
    pub system_engine: bool,
    pub auto_picture_in_picture: bool,
    pub option_reveals_sidebar: bool,
    pub hover_kinds: i32,
    pub crash_report_offered: f64,
    pub widevine: bool,
    pub ask_where_to_save: bool,
    pub page_zoom: f64,
    pub notification_prompts: bool,
    pub appearance: i32,
    pub space_header: bool,
    pub block_third_party_cookies: bool,
    pub spell_check: bool,
    pub languages: Option<String>,
    pub agent_tabs_close_after: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            archive_after: 12. * 3600.,
            little_archive_after: 6. * 3600.,
            little_windows: true,
            haptics: true,
            warn_before_quitting: true,
            archive_noted: false,
            restore_windows: true,
            warn_moving_profiles: true,
            unload_idle_tabs: true,
            ad_blocking: true,
            cookie_notices_hidden: true,
            ad_block_lists: BTreeMap::new(),
            ad_block_filters: None,
            send_crash_reports: false,
            relay_calls: false,
            link_previews: true,
            system_engine: true,
            auto_picture_in_picture: true,
            option_reveals_sidebar: true,
            hover_kinds: HOVER_KINDS_ALL,
            crash_report_offered: 0.,
            widevine: false,
            ask_where_to_save: false,
            page_zoom: 1.,
            notification_prompts: true,
            appearance: 0,
            space_header: false,
            block_third_party_cookies: false,
            spell_check: true,
            languages: None,
            agent_tabs_close_after: AGENT_TABS_CLOSE_DEFAULT,
        }
    }
}

impl Settings {
    pub fn from_json(value: &Value) -> Settings {
        let mut settings = Settings::default();
        let Some(object) = value.as_object() else {
            return settings;
        };
        let flag = |name: &str, or: bool| object.get(name).and_then(Value::as_bool).unwrap_or(or);
        let number = |name: &str| object.get(name).and_then(Value::as_f64);
        let whole = |name: &str| {
            (object.get(name).and_then(Value::as_i64)).and_then(|it| i32::try_from(it).ok())
        };
        let text = |name: &str| object.get(name).and_then(Value::as_str).map(str::to_owned);
        let d = Settings::default();
        if let Some(seconds) = number("archive_after").filter(|it| *it > 0.) {
            settings.archive_after = seconds;
        }
        if let Some(seconds) = number("little_archive_after").filter(|it| *it > 0.) {
            settings.little_archive_after = seconds;
        }
        settings.little_windows = flag("little_windows", d.little_windows);
        settings.haptics = flag("haptics", d.haptics);
        settings.warn_before_quitting = flag("warn_before_quitting", d.warn_before_quitting);
        settings.archive_noted = flag("archive_noted", d.archive_noted);
        settings.restore_windows = flag("restore_windows", d.restore_windows);
        settings.warn_moving_profiles = flag("warn_moving_profiles", d.warn_moving_profiles);
        settings.unload_idle_tabs = flag("unload_idle_tabs", d.unload_idle_tabs);
        settings.ad_blocking = flag("ad_blocking", d.ad_blocking);
        settings.cookie_notices_hidden = flag("cookie_notices_hidden", d.cookie_notices_hidden);
        if let Some(lists) = object.get("ad_block_lists").and_then(Value::as_object) {
            settings.ad_block_lists = (lists.iter())
                .filter_map(|(key, on)| Some((key.clone(), on.as_bool()?)))
                .collect();
        }
        settings.ad_block_filters = text("ad_block_filters");
        settings.send_crash_reports = flag("send_crash_reports", d.send_crash_reports);
        settings.relay_calls = flag("relay_calls", d.relay_calls);
        settings.link_previews = flag("link_previews", d.link_previews);
        settings.system_engine = flag("system_engine", d.system_engine);
        settings.auto_picture_in_picture =
            flag("auto_picture_in_picture", d.auto_picture_in_picture);
        settings.option_reveals_sidebar = flag("option_reveals_sidebar", d.option_reveals_sidebar);
        settings.hover_kinds = whole("hover_kinds").unwrap_or(d.hover_kinds);
        settings.crash_report_offered = number("crash_report_offered").unwrap_or(0.);
        settings.widevine = flag("widevine", d.widevine);
        settings.ask_where_to_save = flag("ask_where_to_save", d.ask_where_to_save);
        settings.page_zoom = number("page_zoom")
            .filter(|it| *it > 0.)
            .unwrap_or(d.page_zoom);
        settings.notification_prompts = flag("notification_prompts", d.notification_prompts);
        settings.appearance = whole("appearance")
            .filter(|it| (0..=2).contains(it))
            .unwrap_or(d.appearance);
        settings.space_header = flag("space_header", d.space_header);
        settings.block_third_party_cookies =
            flag("block_third_party_cookies", d.block_third_party_cookies);
        settings.spell_check = flag("spell_check", d.spell_check);
        settings.languages = text("languages").and_then(|it| languages(&it));
        if let Some(seconds) = number("agent_tabs_close_after") {
            settings.agent_tabs_close_after = agent_tabs_close_choice(seconds);
        }
        settings
    }

    pub fn to_json(&self) -> Value {
        let mut object = json!({
            "archive_after": self.archive_after,
            "little_archive_after": self.little_archive_after,
            "little_windows": self.little_windows,
            "haptics": self.haptics,
            "warn_before_quitting": self.warn_before_quitting,
            "archive_noted": self.archive_noted,
            "restore_windows": self.restore_windows,
            "warn_moving_profiles": self.warn_moving_profiles,
            "unload_idle_tabs": self.unload_idle_tabs,
            "ad_blocking": self.ad_blocking,
            "cookie_notices_hidden": self.cookie_notices_hidden,
            "ad_block_lists": self.ad_block_lists,
            "send_crash_reports": self.send_crash_reports,
            "relay_calls": self.relay_calls,
            "link_previews": self.link_previews,
            "system_engine": self.system_engine,
            "auto_picture_in_picture": self.auto_picture_in_picture,
            "option_reveals_sidebar": self.option_reveals_sidebar,
            "hover_kinds": self.hover_kinds,
            "crash_report_offered": self.crash_report_offered,
            "widevine": self.widevine,
            "ask_where_to_save": self.ask_where_to_save,
            "page_zoom": self.page_zoom,
            "notification_prompts": self.notification_prompts,
            "appearance": self.appearance,
            "space_header": self.space_header,
            "block_third_party_cookies": self.block_third_party_cookies,
            "spell_check": self.spell_check,
            "agent_tabs_close_after": self.agent_tabs_close_after,
        });
        let fields: &mut Map<String, Value> = object.as_object_mut().expect("an object");
        if let Some(filters) = &self.ad_block_filters {
            fields.insert("ad_block_filters".into(), filters.as_str().into());
        }
        if let Some(languages) = &self.languages {
            fields.insert("languages".into(), languages.as_str().into());
        }
        object
    }

    pub fn parse(text: &str) -> Option<Settings> {
        let value: Value = serde_json::from_str(text).ok()?;
        value.is_object().then(|| Settings::from_json(&value))
    }

    pub fn from_spaces(text: &str) -> Option<Settings> {
        let value: Value = serde_json::from_str(text).ok()?;
        let settings = value.get("settings")?;
        settings.is_object().then(|| Settings::from_json(settings))
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(&self.to_json()).unwrap_or_default()
    }

    pub fn keep_valid(&mut self, was: &Settings) {
        if !(self.archive_after > 0.) {
            self.archive_after = was.archive_after;
        }
        if !(self.little_archive_after > 0.) {
            self.little_archive_after = was.little_archive_after;
        }
        if !(self.page_zoom > 0.) || !self.page_zoom.is_finite() {
            self.page_zoom = was.page_zoom;
        }
        if !(0..=2).contains(&self.appearance) {
            self.appearance = was.appearance;
        }
        if !(0..=HOVER_KINDS_ALL).contains(&self.hover_kinds) {
            self.hover_kinds = was.hover_kinds;
        }
        if let Some(text) = &self.languages {
            self.languages = languages(text).or_else(|| was.languages.clone());
        }
        self.agent_tabs_close_after = agent_tabs_close_choice(self.agent_tabs_close_after);
    }
}

pub fn agent_tabs_close_choice(seconds: f64) -> f64 {
    if !seconds.is_finite() {
        return AGENT_TABS_CLOSE_DEFAULT;
    }
    let mut nearest = AGENT_TABS_CLOSE_CHOICES[0];
    for choice in AGENT_TABS_CLOSE_CHOICES {
        if (choice - seconds).abs() < (nearest - seconds).abs() {
            nearest = choice;
        }
    }
    nearest
}

pub fn languages(text: &str) -> Option<String> {
    let mut tags: Vec<&str> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for tag in text.split(',') {
        let tag = tag.trim_matches(|c: char| " \t\n\x0b\x0c\r".contains(c));
        if !is_tag(tag) {
            return None;
        }
        if seen.insert(tag.to_ascii_lowercase()) {
            tags.push(tag);
        }
    }
    (!tags.is_empty()).then(|| tags.join(","))
}

fn is_tag(tag: &str) -> bool {
    tag.split('-').enumerate().all(|(at, part)| {
        let (least, most) = if at == 0 { (2, 3) } else { (1, 8) };
        (least..=most).contains(&part.len())
            && part.chars().all(|c| match at {
                0 => c.is_ascii_alphabetic(),
                _ => c.is_ascii_alphanumeric(),
            })
    })
}

#[cfg(test)]
mod tests;
