mod runtime;
pub use runtime::RuntimeEvent;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext, Context, Render, Subscription, Window, div, prelude::*, px};
use woven_ui::settings::SettingsRoom;
use woven_ui::tokens::Theme;
use woven_ui::{button::Weight, settings::action as button};

use super::panels::{choices, heading, line, note, panel, ruled, theme, title};
use crate::report_problem;
use crate::updates::{self, Action, Stage, Track, Updater};
use crate::{agents, build_info, local_files, log};

pub const DIAGNOSTICS_EXPORT: &str = "BROWSER_DIAGNOSTICS_EXPORT";
const SUGGESTED: &str = concat!(env!("PRODUCT_NAME"), "-diagnostics.txt");
const MOST: usize = 64;
const UNAVAILABLE: &str = "unavailable";

pub const NOT_INCLUDED: &str = "The report excludes raw logs, pages, addresses, accounts, paths, \
                                prompts, error details and browsing preferences.";
const PARTIAL: &str = "Extensions and personal configuration stay on this device.";
const LOCAL: &str = "Review this section before saving a local text file. Nothing is sent.";
const TRACK_ELSEWHERE: &str = "About shows the available update options.";

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Section {
    #[default]
    Overview,
    Browser,
    Updater,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    section: Section,
    runtime: Vec<(String, &'static str)>,
    pub components: Vec<(&'static str, String)>,
    pub status: String,
    pub retry: bool,
    pub updates: Vec<(&'static str, String)>,
    pub events: Vec<(String, &'static str)>,
}

pub struct Facts<'a> {
    pub found: &'a report_problem::Diagnostics,
    pub updater: Updater,
    pub stage: &'a Stage,
    pub followed: Option<Track>,
    pub automatic: Option<bool>,
    pub recent: &'a [(SystemTime, &'static str)],
}

impl Report {
    fn here(cx: &App, section: Section) -> Self {
        static FOUND: std::sync::OnceLock<report_problem::Diagnostics> = std::sync::OnceLock::new();
        let found = FOUND.get_or_init(|| report_problem::Diagnostics::here(cx));
        let stage = updates::stage(cx);
        let recent = updates::recent(cx);
        let mut report = Report::of(Facts {
            found,
            updater: updates::updater(cx),
            stage: &stage,
            followed: updates::followed(cx),
            automatic: updates::automatic(cx),
            recent: &recent,
        });
        report.section = section;
        if section != Section::Updater {
            report.runtime = runtime::Session::lines(cx);
        }
        report
    }

    pub fn of(facts: Facts) -> Self {
        let found = facts.found;
        let mut components = vec![
            (env!("PRODUCT_NAME"), version_like(&found.version)),
            (
                "Chromium",
                found
                    .engine
                    .as_deref()
                    .map_or(UNAVAILABLE.into(), version_like),
            ),
            ("MCP protocol", woven_agents::server::VERSIONS[0].into()),
            (
                "Build",
                if cfg!(feature = "prod") {
                    build_info::channel(found.track == Track::Nightly)
                } else {
                    "development"
                }
                .into(),
            ),
            ("Install", version_like(&found.install)),
            ("System", version_like(&found.system)),
        ];
        components.extend(
            found
                .display_server
                .as_deref()
                .map(|server| ("Display server", version_like(server))),
        );
        components.push(("Sandbox", on(found.sandbox).into()));
        let (words, offered) = updates::words(facts.updater, facts.stage);
        let retry = matches!(facts.stage, Stage::Failed { .. })
            && offered.is_some_and(|(action, _)| action == Action::Check);
        let status = match (facts.updater, words) {
            (Updater::None, _) => "Updated outside the app".to_string(),
            (_, Some(_))
                if matches!(
                    facts.stage,
                    Stage::Found(_) | Stage::Available(_) | Stage::Ready(_) | Stage::Downloading(_)
                ) =>
            {
                facts.stage.kind().into()
            }
            (_, Some(words)) => version_like(&words),
            (_, None) => "Not checked this session".to_string(),
        };
        let mut kept = Vec::new();
        if facts.updater == Updater::Own {
            kept.extend(
                facts
                    .followed
                    .map(|track| ("Follows", track_name(track).to_string())),
            );
            kept.extend(
                facts
                    .automatic
                    .map(|automatic| ("Automatic checks", on(automatic).to_string())),
            );
        }
        let events = (facts.recent.iter().rev().take(updates::RECENT).rev())
            .map(|(at, kind)| (stamp(*at, "%H:%M:%S"), *kind))
            .collect();
        Report {
            section: Section::Overview,
            runtime: Vec::new(),
            components,
            status,
            retry,
            updates: kept,
            events,
        }
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec!["Installed".to_string()];
        lines.extend(
            self.components
                .iter()
                .map(|(name, value)| format!("  {name}: {value}")),
        );
        if self.section != Section::Updater && !self.runtime.is_empty() {
            lines.push("Browser events this session".into());
            lines.extend(
                self.runtime
                    .iter()
                    .map(|(at, kind)| format!("  {at} {kind}")),
            );
        }
        if self.section == Section::Browser {
            return lines;
        }
        lines.push("Updates".into());
        lines.push(format!("  Status: {}", self.status));
        lines.extend(
            self.updates
                .iter()
                .map(|(name, value)| format!("  {name}: {value}")),
        );
        if !self.events.is_empty() {
            lines.push("Update events this session".into());
            lines.extend(
                self.events
                    .iter()
                    .map(|(at, kind)| format!("  {at} {kind}")),
            );
        }
        lines
    }

    pub fn text(&self, now: &str) -> String {
        let mut text = format!("{} diagnostics\nReviewed: {now}\n\n", env!("PRODUCT_NAME"));
        text.push_str(&self.lines().join("\n"));
        text.push_str("\n\n");
        text.push_str(NOT_INCLUDED);
        text.push('\n');
        text
    }
}

fn on(yes: bool) -> &'static str {
    if yes { "on" } else { "off" }
}

fn track_name(track: Track) -> &'static str {
    match track {
        Track::Release => "release",
        Track::Nightly => "nightly",
    }
}

pub fn version_like(value: &str) -> String {
    let value = value.trim();
    let fine = |c: char| c.is_alphanumeric() || " .,()+-_’'…".contains(c);
    match !value.is_empty() && value.chars().count() <= MOST && value.chars().all(fine) {
        true => value.to_string(),
        false => UNAVAILABLE.to_string(),
    }
}

fn stamp(at: SystemTime, format: &str) -> String {
    let at: chrono::DateTime<chrono::Local> = at.into();
    at.format(format).to_string()
}

fn as_text(path: &Path) -> PathBuf {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
    {
        return path.to_path_buf();
    }
    let mut named = path.as_os_str().to_owned();
    named.push(".txt");
    PathBuf::from(named)
}

fn write(path: &Path, text: &str) -> Result<(), &'static str> {
    local_files::create_copy(&as_text(path), text.as_bytes())
}

fn retry(cx: &mut App) {
    if Report::here(cx, Section::Updater).retry {
        log!("browser: ui2 settings diagnostics retry update");
        updates::act(Action::Check, cx);
    }
}

const CHANGED: &str = "Diagnostics changed. Review the report again.";

fn export((reviewed, text): (Report, String), cx: &mut App) {
    if Report::here(cx, reviewed.section) != reviewed {
        crate::toast::show(CHANGED, None, Duration::from_secs(3), cx);
        return;
    }
    let hidden = agents::personal::private_test();
    let test = (!cfg!(feature = "prod") && hidden)
        .then(|| std::env::var_os(DIAGNOSTICS_EXPORT).map(PathBuf::from))
        .flatten();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let asked = (!hidden).then(|| cx.prompt_for_new_path(&home, Some(SUGGESTED)));
    cx.spawn(async move |cx| {
        let path = match asked {
            Some(asked) => asked.await.ok().and_then(Result::ok).flatten(),
            None => test,
        };
        let Some(path) = path else {
            return;
        };
        if !cx.update(|cx| Report::here(cx, reviewed.section) == reviewed) {
            _ = cx.update(|cx| crate::toast::show(CHANGED, None, Duration::from_secs(3), cx));
            return;
        }
        let written = cx
            .background_spawn(async move { write(&path, &text) })
            .await;
        let said = match written {
            Ok(()) => {
                log!("browser: ui2 settings diagnostics exported");
                "Saved the diagnostics report".to_string()
            }
            Err(why) => {
                log!("browser: ui2 settings diagnostics export refused");
                why.to_string()
            }
        };
        _ = cx.update(|cx| crate::toast::show(&said, None, Duration::from_secs(4), cx));
    })
    .detach();
}

pub(super) struct Diagnostics {
    section: Section,
    _runtime: Subscription,
    reviewing: Option<(Report, String)>,
    _updates: Subscription,
}

impl Diagnostics {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            section: Section::Overview,
            reviewing: None,
            _runtime: cx.observe_global::<runtime::Session>(|_, cx| cx.notify()),
            _updates: updates::observe_view(cx, |_, cx| cx.notify()),
        }
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.select(Section::Overview, cx);
    }

    pub fn select(&mut self, section: Section, cx: &mut Context<Self>) {
        self.reviewing = None;
        self.section = section;
        cx.notify();
    }

    fn sections(&self, t: &'static Theme, cx: &mut Context<Self>) -> gpui::Div {
        let mut tabs = choices(t);
        for (section, id, name) in [
            (Section::Overview, "diagnostics-overview", "Overview"),
            (Section::Browser, "diagnostics-browser", "Browser Events"),
            (Section::Updater, "diagnostics-updater", "Update History"),
        ] {
            let weight = if self.section == section {
                Weight::Quiet
            } else {
                Weight::Plain
            };
            tabs = tabs.child(
                button(id, t, name, weight)
                    .on_press(cx.listener(move |me, _, _, cx| me.select(section, cx))),
            );
        }
        line().child(tabs)
    }

    fn history(&self, t: &'static Theme, report: &Report) -> gpui::Div {
        let (id, heading, entries) = if self.section == Section::Browser {
            (
                "diagnostics-browser-events",
                "Browser events this session",
                &report.runtime,
            )
        } else {
            (
                "diagnostics-update-events",
                "Update events this session",
                &report.events,
            )
        };
        let mut list = panel(t)
            .id(id)
            .relative()
            .children(woven_ui::probe::track(id, heading))
            .child(woven_ui::settings::heading(heading))
            .child(note(
                t,
                "Kept in memory until you quit. No raw errors or page details are recorded here.",
            ));
        if entries.is_empty() {
            list = list.child(note(t, "No events yet."));
        }
        for (time, event) in entries.iter().rev() {
            list = list.child(
                ruled(t)
                    .child(div().w(px(120.)).flex_none().child(note(t, time.clone())))
                    .child(title(*event)),
            );
        }
        div().flex_none().child(list)
    }

    fn installed(&self, t: &'static Theme, report: &Report) -> gpui::Div {
        let mut body = panel(t).child(line().child(heading("Installed")));
        for (name, value) in &report.components {
            body = body.child(
                ruled(t)
                    .child(div().w(px(120.)).flex_none().child(note(t, *name)))
                    .child(title(value.clone())),
            );
        }
        body.child(note(t, PARTIAL))
    }

    fn updates(&self, t: &'static Theme, report: &Report, cx: &mut Context<Self>) -> gpui::Div {
        let status = div()
            .id("diagnostics-update-status")
            .relative()
            .flex_1()
            .min_w_0()
            .children(woven_ui::probe::track(
                "diagnostics-update-status",
                report.status.clone(),
            ))
            .child(title(report.status.clone()));
        let mut body =
            panel(t)
                .child(line().child(heading("Updates")))
                .child(line().child(status).children(report.retry.then(|| {
                    button("diagnostics-retry-update", t, "Try Again", Weight::Quiet)
                        .on_press(cx.listener(|_, _, _, cx| retry(cx)))
                })));
        for (name, value) in &report.updates {
            body = body.child(note(t, format!("{name}: {value}")));
        }
        body.child(
            line()
                .child(div().flex_1().child(note(t, TRACK_ELSEWHERE)))
                .child(
                    button("diagnostics-open-about", t, "Open About", Weight::Quiet)
                        .on_press(|_, _, cx| super::show_room(SettingsRoom::About, cx)),
                ),
        )
    }

    fn report(&self, t: &'static Theme, cx: &mut Context<Self>) -> gpui::Div {
        let body = panel(t).child(line().child(heading("Diagnostic report")));
        let Some(reviewing) = self.reviewing.clone() else {
            return body.child(note(t, LOCAL)).child(line().child(
                button("diagnostics-review", t, "Review Report…", Weight::Quiet).on_press(
                    cx.listener(|me, _, _, cx| {
                        let report = Report::here(cx, me.section);
                        let text = report.text(&stamp(SystemTime::now(), "%Y-%m-%d %H:%M"));
                        me.reviewing = Some((report, text));
                        cx.notify();
                    }),
                ),
            ));
        };
        let (_, preview) = reviewing;
        let shown = div()
            .id("diagnostics-report-preview")
            .relative()
            .flex()
            .flex_col()
            .children(woven_ui::probe::track(
                "diagnostics-report-preview",
                preview.replace('\n', " ⏎ "),
            ))
            .child(note(t, preview).whitespace_normal());
        body.child(shown).child(
            line()
                .child(
                    button("diagnostics-export", t, "Save Report…", Weight::Plain).on_press(
                        cx.listener(move |me, _, _, cx| {
                            if let Some(reviewed) = me.reviewing.take() {
                                export(reviewed, cx);
                            }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button("diagnostics-cancel", t, "Cancel", Weight::Quiet).on_press(cx.listener(
                        |me, _, _, cx| {
                            log!("browser: ui2 settings diagnostics review declined");
                            me.select(me.section, cx);
                        },
                    )),
                ),
        )
    }
}

impl Render for Diagnostics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        if self.reviewing.is_some() {
            return self.report(t, cx);
        }
        let report = Report::here(cx, self.section);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(self.sections(t, cx))
            .when(self.section != Section::Updater, |root| {
                root.child(self.installed(t, &report))
            })
            .when(self.section != Section::Browser, |root| {
                root.child(self.updates(t, &report, cx))
            })
            .when(self.section != Section::Overview, |root| {
                root.child(self.history(t, &report))
            })
            .child(self.report(t, cx))
    }
}

pub(super) const SEARCH_TERMS: &str = "diagnostics troubleshooting version versions chromium engine build install system sandbox components runtime browser events update history updates failed retry try again report export save logs problem feedback";

#[cfg(test)]
mod tests;
