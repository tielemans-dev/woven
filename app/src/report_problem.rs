use gpui::App;

use crate::build_info::{BuildInfo, escape};
use crate::updates::{self, Track, Updater};

const MAX_URL: usize = 7000;
const MAX_DIAGNOSTICS: usize = 2500;

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostics {
    pub version: String,
    pub track: Track,
    pub engine: Option<String>,
    pub system: String,
    pub install: String,
    pub display_server: Option<String>,
    pub sandbox: bool,
    pub crash_id: Option<String>,
}

impl Diagnostics {
    pub fn here(cx: &App) -> Self {
        let info = BuildInfo::here(cx);
        Diagnostics {
            version: info.version,
            track: updates::built(cx),
            engine: info.engine,
            system: info.system,
            install: install(std::env::consts::OS, in_flatpak(), updates::updater(cx)).to_owned(),
            display_server: display_server(),
            sandbox: !std::env::args().any(|arg| arg == "--no-sandbox"),
            crash_id: None,
        }
    }

    pub fn text(&self) -> String {
        let track = match self.track {
            Track::Release => "release",
            Track::Nightly => "nightly",
        };
        let mut lines = vec![format!("Version: {}, {track}", self.version)];
        lines.extend(
            self.engine
                .as_ref()
                .map(|engine| format!("Chromium: {engine}")),
        );
        lines.push(format!("OS: {}", self.system));
        lines.push(format!("Install: {}", self.install));
        lines.extend(
            (self.display_server.as_ref()).map(|server| format!("Display server: {server}")),
        );
        lines.push(format!(
            "Sandbox: {}",
            if self.sandbox { "on" } else { "off" }
        ));
        lines.extend((self.crash_id.as_ref()).map(|id| format!("Last crash report: {id}")));
        lines.join("\n")
    }
}

pub fn install(os: &str, flatpak: bool, updater: Updater) -> &'static str {
    match (os, flatpak, updater) {
        (_, true, _) => "Flatpak",
        (_, _, Updater::None) => "built from source",
        ("windows", _, Updater::Store) => "MSIX (Microsoft Store)",
        ("windows", _, Updater::Own) => "installer or winget",
        ("macos", _, _) => "DMG",
        ("linux", _, _) => "install script",
        _ => "unknown",
    }
}

#[cfg(target_os = "linux")]
fn in_flatpak() -> bool {
    crate::flatpak::in_flatpak()
}

#[cfg(not(target_os = "linux"))]
fn in_flatpak() -> bool {
    false
}

#[cfg(target_os = "linux")]
fn display_server() -> Option<String> {
    Some(gpui::guess_compositor().to_owned())
}

#[cfg(not(target_os = "linux"))]
fn display_server() -> Option<String> {
    None
}

pub fn issue_url(new_issue: &str, description: &str, diagnostics: &str) -> String {
    let diagnostics = fit(diagnostics.trim(), MAX_DIAGNOSTICS);
    let url = |description: &str| {
        let mut body = description.trim().to_owned();
        if !diagnostics.is_empty() {
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(&format!("```text\n{diagnostics}\n```"));
        }
        let mut fields = vec![("template", "bug_report.yml".to_owned())];
        fields.extend(
            line_value(&diagnostics, "Version").map(|version| ("version", version.to_owned())),
        );
        fields.extend(
            line_value(&diagnostics, "Chromium").map(|engine| ("chromium", engine.to_owned())),
        );
        fields.push(("actual", body));
        let query: Vec<String> = fields
            .iter()
            .map(|(name, value)| format!("{name}={}", escape(value)))
            .collect();
        format!("{new_issue}?{}", query.join("&"))
    };
    let room = MAX_URL.saturating_sub(url("").len() + SEPARATOR);
    url(&fit(description.trim(), room))
}

const SEPARATOR: usize = 6;

fn line_value<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let value = block
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?
        .trim();
    let value = match name {
        "Version" => value.rsplit_once(',').map_or(value, |(version, _)| version),
        _ => value,
    };
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

fn fit(text: &str, room: usize) -> String {
    let cost = |c: char| escape(c.encode_utf8(&mut [0; 4])).len();
    if text.chars().map(cost).sum::<usize>() <= room {
        return text.to_owned();
    }
    let room = room.saturating_sub(cost('…'));
    let mut used = 0;
    let mut kept: String = text
        .chars()
        .take_while(|&c| {
            used += cost(c);
            used <= room
        })
        .collect();
    kept.push('…');
    kept
}

#[cfg(test)]
mod tests;
