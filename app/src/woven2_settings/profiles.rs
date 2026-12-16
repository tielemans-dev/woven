use super::panels::*;
use super::{Effect, Services};
use crate::{
    agents, bc_safe,
    shell::{self, Command},
};
use gpui::{
    App, AppContext, Context, Entity, Focusable, Global, KeyDownEvent, Render, Window, div,
    prelude::*, px,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use woven_text_input::TextInput;
use woven_ui::{
    button::{Weight, icon_button},
    icon::{Icon, icon},
    settings::action as button,
    tokens::Theme,
};

const SYMBOLS: &[(Icon, &str)] = &[
    (Icon::Globe, "Globe"),
    (Icon::Folder, "Folder"),
    (Icon::Shield, "Shield"),
    (Icon::Compose, "Pen"),
    (Icon::Play, "Play"),
    (Icon::Puzzle, "Puzzle"),
];
const COLORS: &[&str] = &["Graphite", "Green", "Amber", "Red"];
const FILE: &str = "profile-appearance";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Badge {
    symbol: usize,
    color: usize,
}

impl Badge {
    fn parse(s: &str) -> Option<Self> {
        let (symbol, color) = s.trim().split_once(' ')?;
        Some(Self {
            symbol: SYMBOLS.iter().position(|&(_, name)| name == symbol)?,
            color: COLORS.iter().position(|&name| name == color)?,
        })
    }

    fn text(self) -> String {
        format!("{} {}\n", SYMBOLS[self.symbol].1, COLORS[self.color])
    }

    fn look(self, t: &Theme) -> (Icon, u32) {
        (
            SYMBOLS[self.symbol].0,
            [t.ink2, t.ok, t.signal, t.alert][self.color],
        )
    }
}

#[derive(Default)]
struct Badges(HashMap<u64, Option<Badge>>);
impl Global for Badges {}

fn file(profile: u64) -> Option<PathBuf> {
    let dir = bc_safe::profile_dir(profile);
    Path::new(&dir)
        .is_absolute()
        .then(|| Path::new(&dir).join(FILE))
}

fn read(path: &Path) -> Badge {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file() && m.len() < 100)
        .and_then(|_| std::fs::read_to_string(path).ok())
        .and_then(|s| Badge::parse(&s))
        .unwrap_or_default()
}

pub fn profiles_changed(profiles: Vec<u64>, cx: &mut App) {
    let mut missing = Vec::new();
    if !cx.has_global::<Badges>() {
        cx.set_global(Badges::default());
    }
    let current = cx.global::<Badges>();
    if current.0.len() == profiles.len() && profiles.iter().all(|id| current.0.contains_key(id)) {
        return;
    }
    let current = cx.global_mut::<Badges>();
    current.0.retain(|id, _| profiles.contains(id));
    for id in profiles {
        if let std::collections::hash_map::Entry::Vacant(slot) = current.0.entry(id)
            && let Some(path) = file(id)
        {
            slot.insert(None);
            missing.push((id, path));
        }
    }
    if missing.is_empty() {
        return;
    }
    let loaded = cx.background_spawn(async move {
        missing
            .into_iter()
            .map(|(id, path)| (id, read(&path)))
            .collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        let loaded = loaded.await;
        cx.update(|cx| {
            let current = cx.global_mut::<Badges>();
            for (id, badge) in loaded {
                if let Some(slot) = current.0.get_mut(&id) {
                    slot.get_or_insert(badge);
                }
            }
        });
    })
    .detach();
}

fn badge(profile: u64, cx: &App) -> Badge {
    cx.try_global::<Badges>()
        .and_then(|all| all.0.get(&profile).copied().flatten())
        .unwrap_or_default()
}

pub fn space_badge(space: u64, t: &Theme, cx: &App) -> (Icon, u32) {
    badge(bc_safe::space_profile(space), cx).look(t)
}

struct Edit {
    profile: u64,
    original: String,
    badge: Badge,
}
pub(super) struct Editor {
    services: Services,
    editing: Option<Edit>,
    name: Entity<TextInput>,
    error: Option<&'static str>,
}

impl Editor {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Badges>(|_, cx| cx.notify()).detach();
        Self {
            services,
            editing: None,
            name: input(cx, "Profile name", "Name"),
            error: None,
        }
    }

    fn begin(&mut self, profile: u64, window: &mut Window, cx: &mut Context<Self>) {
        let original = bc_safe::profile_name(profile);
        if original.is_empty() {
            return;
        }
        fill(&self.name, &original, window, cx);
        window.focus(&self.name.focus_handle(cx), cx);
        self.editing = Some(Edit {
            profile,
            original,
            badge: badge(profile, cx),
        });
        self.error = None;
        cx.notify();
    }

    fn apply(&self, cx: &mut App) -> Result<(), &'static str> {
        let Some(edit) = self.editing.as_ref() else {
            return Ok(());
        };
        let profile = edit.profile;
        let profiles = super::profile_ids();
        if !profiles
            .iter()
            .any(|(id, name)| *id == profile && name == &edit.original)
        {
            return Err("This profile changed. Close the editor and try again.");
        }
        let field = self.name.read(cx).text();
        let name = field.trim();
        shell::check_profile_name(
            name,
            profiles
                .iter()
                .filter(|(id, _)| *id != profile)
                .map(|(_, n)| n.as_str()),
        )?;
        let path = file(profile).ok_or("This profile is unavailable.")?;
        let before = badge(profile, cx);
        if edit.badge != before {
            agents::clients::write_private(&path, edit.badge.text().as_bytes())
                .map_err(|_| "Couldn’t save this profile’s appearance.")?;
        }
        if name != edit.original && !bc_safe::profile_rename(profile, name) {
            if edit.badge != before {
                _ = agents::clients::write_private(&path, before.text().as_bytes());
            }
            return Err("Couldn’t rename this profile.");
        }
        cx.default_global::<Badges>()
            .0
            .insert(profile, Some(edit.badge));
        Ok(())
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.name.read(cx).composing() {
            return;
        }
        self.error = self.apply(cx).err();
        if self.error.is_none() {
            self.editing = None;
            super::refresh_window(&self.services, cx);
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_none() || self.name.read(cx).composing() {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.save(cx),
            "escape" => {
                self.editing = None;
                self.error = None;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn controls(
        &self,
        edit: &Edit,
        t: &'static Theme,
        first: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let id = edit.profile;
        let (symbol, color) = edit.badge.look(t);
        let mut shapes = line().child(note(t, "Icon"));
        for (index, &(shape, label)) in SYMBOLS.iter().enumerate() {
            shapes = shapes.child(
                div()
                    .rounded_full()
                    .when(index == edit.badge.symbol, |v| v.bg(gpui::rgba(t.fill2)))
                    .child(
                        icon_button(("profile-icon", index), t, shape, label).on_press(
                            cx.listener(move |me, _, _, cx| {
                                if let Some(edit) = me.editing.as_mut() {
                                    edit.badge.symbol = index;
                                    cx.notify();
                                }
                            }),
                        ),
                    ),
            );
        }
        let mut colors = line().child(note(t, "Color"));
        for (index, &label) in COLORS.iter().enumerate() {
            colors = colors.child(
                button(
                    ("profile-color", index),
                    t,
                    label,
                    if edit.badge.color == index {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    if let Some(edit) = me.editing.as_mut() {
                        edit.badge.color = index;
                        cx.notify();
                    }
                })),
            );
        }
        let mut footer = line();
        if !first {
            footer = footer.child(
                button("profile-delete", t, "Delete profile…", Weight::Plain).on_press(
                    cx.listener(move |me, _, _, cx| {
                        super::run(
                            Effect::Shell(Command::DeleteProfile(Some(id))),
                            &me.services,
                            cx,
                        )
                    }),
                ),
            );
        }
        let footer = footer
            .child(div().flex_1())
            .child(
                button("profile-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.editing = None;
                        me.error = None;
                        cx.notify();
                    },
                )),
            )
            .child(
                button("profile-save", t, "Save", Weight::Quiet)
                    .on_press(cx.listener(|me, _, _, cx| me.save(cx))),
            );
        panel(t)
            .on_key_down(cx.listener(Self::key))
            .child(heading("Edit profile"))
            .child(line().child(icon(symbol, 22., color)).child(
                div().flex_1().min_w_0().child(field(
                    t,
                    "profile-name",
                    "Profile name",
                    &self.name,
                )),
            ))
            .child(shapes)
            .child(colors)
            .children(self.error.map(|s| note(t, s)))
            .child(footer)
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let profiles = super::profile_ids();
        let front = self.services.app.front_space(cx);
        let current = self.services.app.personal_profile(cx);
        if let Some(edit) = &self.editing {
            return self.controls(
                edit,
                t,
                profiles.first().is_none_or(|(id, _)| *id == edit.profile),
                cx,
            );
        }
        let root = panel(t).gap_0().child(heading("Profiles")).child(
            note(
                t,
                "Spaces in a profile share logins, history and extensions.",
            )
            .pb(px(4.)),
        );
        let mut rows = Vec::new();
        let mut counts = HashMap::<u64, usize>::new();
        for space in bc_safe::spaces() {
            if bc_safe::space_agent(space).is_empty() {
                *counts.entry(bc_safe::space_profile(space)).or_default() += 1;
            }
        }
        for (id, name) in profiles {
            let (symbol, color) = badge(id, cx).look(t);
            let count = counts.get(&id).copied().unwrap_or_default();
            let cue = if count == 1 {
                "1 Space".into()
            } else {
                format!("{count} Spaces")
            };
            let caption = if current == Some(id) {
                format!("{cue} · Current")
            } else {
                cue
            };
            let mut row = ends();
            if current.is_some_and(|p| p != id) {
                row = row.child(
                    button(
                        ("profile-switch", id as usize),
                        t,
                        "Move this Space…",
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        if me.services.app.front_space(cx) == front
                            && me.services.app.personal_profile(cx) == current
                            && super::profile_ids()
                                .iter()
                                .any(|(profile, _)| *profile == id)
                        {
                            super::run(
                                Effect::Shell(Command::ChangeProfile(Some(id))),
                                &me.services,
                                cx,
                            );
                        } else {
                            cx.notify();
                        }
                    })),
                );
            }
            let ready = cx
                .try_global::<Badges>()
                .is_some_and(|b| b.0.get(&id).is_some_and(Option::is_some));
            let row = row.child(
                button(("profile-edit", id as usize), t, "Edit…", Weight::Quiet)
                    .disabled(!ready)
                    .on_press(cx.listener(move |me, _, w, cx| me.begin(id, w, cx))),
            );
            rows.push(
                setting_row(
                    t,
                    ("profile-row", id as usize),
                    name,
                    Some(caption),
                    Some(icon(symbol, 18., color).into_any_element()),
                    Some(row.into_any_element()),
                )
                .into_any_element(),
            );
        }
        root.children(divided(t, rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn badges_reopen_with_the_same_icon_and_color() {
        for symbol in 0..SYMBOLS.len() {
            for color in 0..COLORS.len() {
                let mark = Badge { symbol, color };
                assert_eq!(Badge::parse(&mark.text()), Some(mark));
            }
        }
        assert!(Badge::parse("Shield Orange").is_none());
        assert!(Badge::parse("Moon Green").is_none());
    }
    #[test]
    fn names_stay_unique() {
        assert!(shell::check_profile_name("Research", ["Team", "Home"].into_iter()).is_ok());
        for invalid in ["HOME ", "home", "  ", "Team\nHome", &"x".repeat(65)] {
            assert!(shell::check_profile_name(invalid, ["Team", "Home"].into_iter()).is_err());
        }
    }
}
