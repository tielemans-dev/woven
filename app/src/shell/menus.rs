use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{App, Context, Hsla, Image, Pixels, Point, Rgba, SharedString, WeakEntity, rgb};

use super::{
    FavoritesScope, ProfileChoice, Shell,
    undo::{Edit, What},
};
use crate::{
    dialog::{Field, Question},
    menu::{Look, Swatch},
    palette::Tone,
    theme::Theme,
};
#[cfg(test)]
use woven_text_input::menu::sentence_case;

pub(super) type MenuAction = Box<dyn FnOnce(&mut Shell, &mut Context<Shell>)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MakerMark {
    pub path: &'static str,
    pub size: f32,
    pub light: u32,
    pub dark: u32,
}

impl MakerMark {
    pub fn ink(self, light: bool) -> gpui::Rgba {
        gpui::rgba(if light { self.light } else { self.dark })
    }
}

#[derive(Clone)]
pub struct MenuEntry {
    pub title: SharedString,
    pub enabled: bool,
    pub shortcut: Option<String>,
    pub parent: Option<usize>,
    pub checked: bool,
    pub destructive: bool,
    pub over: bool,
    pub swatch: Option<Swatch>,
    pub alternate: bool,
    pub page: bool,
    pub favicon: Option<Arc<Image>>,
    pub header: bool,
    pub detail: Option<SharedString>,
    pub field: bool,
    pub kept: bool,
    pub offer: bool,
    pub out: bool,
    pub stays: Option<crate::menu::Stays>,
    pub icon: Option<&'static str>,
    pub mark: Option<SharedString>,
    pub maker_mark: Option<MakerMark>,
    pub spoken: Option<SharedString>,
    pub scrolls: bool,
    pub reorders: bool,
    pub unmatched: bool,
}

impl MenuEntry {
    pub fn new(title: &'static str, enabled: bool) -> Self {
        MenuEntry::named(MenuEntry::label(title), enabled)
    }

    pub fn label(title: &'static str) -> SharedString {
        woven_text_input::menu::label_on(title, super::OFF_THE_MAC)
    }

    pub fn named(title: impl Into<SharedString>, enabled: bool) -> Self {
        MenuEntry {
            title: title.into(),
            enabled,
            shortcut: None,
            parent: None,
            checked: false,
            destructive: false,
            over: false,
            swatch: None,
            alternate: false,
            page: false,
            favicon: None,
            header: false,
            detail: None,
            field: false,
            kept: false,
            offer: false,
            out: false,
            stays: None,
            icon: None,
            mark: None,
            maker_mark: None,
            spoken: None,
            scrolls: false,
            reorders: false,
            unmatched: false,
        }
    }

    pub fn search(placeholder: impl Into<SharedString>) -> Self {
        MenuEntry {
            field: true,
            ..MenuEntry::named(placeholder, false)
        }
    }

    pub fn unmatched(words: &'static str) -> Self {
        MenuEntry {
            unmatched: true,
            ..MenuEntry::named(words, false)
        }
    }

    pub fn kept(self) -> Self {
        MenuEntry { kept: true, ..self }
    }

    pub fn offer(self) -> Self {
        MenuEntry {
            offer: true,
            ..self
        }
    }

    pub fn out(self) -> Self {
        MenuEntry { out: true, ..self }
    }

    pub fn stays(self, chosen: impl Fn(&mut App) -> bool + 'static) -> Self {
        MenuEntry {
            stays: Some(std::rc::Rc::new(chosen)),
            ..self
        }
    }

    pub fn icon(self, icon: &'static str) -> Self {
        MenuEntry {
            icon: Some(icon),
            ..self
        }
    }

    pub fn header(title: &'static str) -> Self {
        MenuEntry {
            header: true,
            ..MenuEntry::new(title, false)
        }
    }

    pub fn line() -> Self {
        MenuEntry::new("", false)
    }

    pub(super) fn checked(self, checked: bool) -> Self {
        MenuEntry { checked, ..self }
    }

    pub(crate) fn destructive(self) -> Self {
        MenuEntry {
            destructive: true,
            ..self
        }
    }

    pub(super) fn page(self, favicon: Option<Arc<Image>>) -> Self {
        MenuEntry {
            page: true,
            favicon,
            ..self
        }
    }
}

pub fn profile_goes_with(scope: FavoritesScope, favorites: usize, passkeys: bool) -> String {
    let favorites = if scope == FavoritesScope::Every {
        0
    } else {
        favorites
    };
    let kept = if passkeys {
        "history, cookies, logins, passkeys"
    } else {
        "history, cookies, logins"
    };
    match favorites {
        0 if passkeys => "Its history, cookies, logins and passkeys go with it.".into(),
        0 => "Its history, cookies and logins go with it.".into(),
        1 => format!("Its {kept} and 1 favorite go with it."),
        count => format!("Its {kept} and {count} favorites go with it."),
    }
}

pub fn new_profile_name(names: &[SharedString]) -> String {
    (names.len() + 1..)
        .map(|number| format!("Profile {number}"))
        .find(|name| !names.iter().any(|each| each.eq_ignore_ascii_case(name)))
        .unwrap_or_default()
}

pub fn check_profile_name<'a>(
    name: &str,
    others: impl Iterator<Item = &'a str>,
) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err("Use a profile name with 1 to 64 characters on one line.");
    }
    let normal = name.to_lowercase();
    if others
        .into_iter()
        .any(|s| s.trim().to_lowercase() == normal)
    {
        return Err("Another profile already uses that name.");
    }
    Ok(())
}

pub fn profile_kept(first: bool, profiles: usize, spaces: usize, task: bool) -> Option<String> {
    let its = match spaces {
        0 => None,
        1 => Some("its Space"),
        _ => Some("its Spaces"),
    };
    let why = match its {
        _ if first && profiles < 2 => return None,
        _ if first => "The first profile can't be deleted.".into(),
        Some(its) => format!("Delete {its} to delete it."),
        None if task => "An agent's thread is working in it.".into(),
        None => return None,
    };
    Some(why)
}

impl Shell {
    pub(super) fn context_menu_in(
        &mut self,
        entries: Vec<MenuEntry>,
        position: Point<Pixels>,
        in_reveal: bool,
        chosen: Box<dyn FnOnce(Option<usize>, &mut Shell, &mut Context<Shell>)>,
        cx: &mut Context<Self>,
    ) {
        let look = self.menu_look();
        self.menu_open = true;
        let shell = cx.weak_entity();
        self.browser.context_menu(
            entries,
            position,
            in_reveal,
            look,
            Box::new(move |index, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.menu_open = false;
                        chosen(index, shell, cx);
                    })
                    .ok();
            }),
            cx,
        );
    }

    pub fn menu_look(&self) -> Look {
        Look::of(&self.palette_of(self.space))
    }

    pub(super) fn show_menu(
        &mut self,
        items: Vec<(MenuEntry, MenuAction)>,
        position: Point<Pixels>,
        over: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.show_menu_in(items, position, over, self.sidebar_hidden, cx);
    }

    pub(super) fn show_menu_in(
        &mut self,
        items: Vec<(MenuEntry, MenuAction)>,
        position: Point<Pixels>,
        over: Option<usize>,
        in_reveal: bool,
        cx: &mut Context<Self>,
    ) {
        let entries = (items.iter().enumerate())
            .map(|(at, (entry, _))| MenuEntry {
                over: Some(at) == over,
                ..entry.clone()
            })
            .collect();
        self.context_menu_in(
            entries,
            position,
            in_reveal,
            Box::new(move |chosen, shell, cx| {
                if let Some((_, action)) = chosen.and_then(|at| items.into_iter().nth(at)) {
                    action(shell, cx)
                }
            }),
            cx,
        );
    }

    pub(super) fn profile_choices_iter(
        &self,
        space: u64,
    ) -> Option<(impl Iterator<Item = ProfileChoice> + '_, bool)> {
        let current = self.spaces.iter().find(|each| each.id == space)?.profile;
        let choices = (self.profiles.iter()).map(move |(profile, name)| ProfileChoice {
            profile: *profile,
            name: name.clone(),
            enabled: true,
            checked: *profile == current,
        });
        Some((choices, true))
    }

    pub(super) fn profile_choices(&self, space: u64) -> Option<(Vec<ProfileChoice>, bool)> {
        let (choices, new) = self.profile_choices_iter(space)?;
        Some((choices.collect(), new))
    }

    pub(super) fn change_profile(&mut self, profile: Option<u64>, cx: &mut Context<Self>) {
        let Some((choices, new)) = self.profile_choices(self.space) else {
            return;
        };
        match profile {
            Some(profile) if choices.iter().any(|each| each.profile == profile) => {
                self.move_space_to_profile(self.space, profile, cx)
            }
            None if new => self.new_profile(self.space, false, cx),
            _ => {}
        }
    }

    fn move_space_to_profile(&mut self, space: u64, profile: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.spaces.iter().find(|each| each.id == space) else {
            return;
        };
        let from = entry.profile;
        if from == profile || !entry.agent.is_empty() {
            return;
        }
        let tabs = !entry.pinned.is_empty() || !entry.today.is_empty();
        if !tabs || !self.browser.warn_moving_profiles(cx) {
            return self.send_space_to_profile(space, profile, cx);
        }
        let name = (self.profiles.iter())
            .find(|(each, _)| *each == profile)
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let shell = cx.weak_entity();
        self.browser.confirm(
            format!("Move this Space to the “{name}” profile?"),
            "Its pages load again there, without this profile's cookies and logins, so a site may \
             ask you to sign in."
                .into(),
            "Move",
            Box::new(move |cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.send_space_to_profile(space, profile, cx);
                    })
                    .ok();
            }),
            cx,
        );
    }

    fn send_space_to_profile(&mut self, space: u64, profile: u64, cx: &mut Context<Self>) {
        let Some(from) =
            (self.spaces.iter().find(|each| each.id == space)).map(|each| each.profile)
        else {
            return;
        };
        if !self.set_space_profile_or_tell(space, profile, cx) {
            return;
        }
        let undo = Edit::SpaceProfile {
            space,
            profile: from,
        };
        self.keep(What::MOVE_SPACE_TO_PROFILE, Some(undo), cx);
        if self.desktop.active && self.space == space {
            self.browser.focus_ui(cx);
        }
    }

    pub(super) fn set_space_profile_or_tell(
        &mut self,
        space: u64,
        profile: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.browser.set_space_profile(space, profile, cx) {
            return true;
        }
        log!("browser: space {space} kept from profile {profile}");
        let (message, detail) = self.space_kept(space, profile);
        self.browser
            .confirm(message, detail, "OK", Box::new(|_| {}), cx);
        false
    }

    fn space_kept(&self, space: u64, profile: u64) -> (String, String) {
        let profile_name = |id: u64| {
            (self.profiles.iter())
                .find(|(each, _)| *each == id)
                .map(|(_, name)| name.clone())
                .unwrap_or_default()
        };
        let entry = self.spaces.iter().find(|each| each.id == space);
        let name = entry.map(|each| each.name.clone()).unwrap_or_default();
        let from = profile_name(entry.map_or(0, |each| each.profile));
        (
            format!(
                "“{name}” couldn't move to the “{}” profile",
                profile_name(profile)
            ),
            format!("It stays in “{from}”, with its tabs."),
        )
    }

    fn link_warning(&self, profile: u64, cx: &App) -> String {
        let Some(agents) = crate::agents::global(cx) else {
            return String::new();
        };
        let Some(path) = self.browser.profile_folder(profile) else {
            return String::new();
        };
        let Some(owner) = path.file_name().and_then(|n| n.to_str()) else {
            return String::new();
        };
        match agents.read(cx).profile_links(owner) {
            Ok(0) => String::new(),
            Ok(count) => format!(
                " Shared task links ({count}) may remain public. Deleting the profile removes your local controls. To revoke links first, open Ask → + → Shared task links in this profile."
            ),
            Err(_) => " Couldn’t check for shared task links. Any links will stay on their hosts."
                .to_owned(),
        }
    }

    pub(super) fn delete_profile(&mut self, profile: Option<u64>, cx: &mut Context<Self>) {
        let Some(profile) = profile.or_else(|| self.shown_space().map(|space| space.profile))
        else {
            return;
        };
        let Some(name) = (self.profiles.iter())
            .find(|(each, _)| *each == profile)
            .map(|(_, name)| name.clone())
        else {
            return;
        };
        let first = self
            .profiles
            .first()
            .is_some_and(|(each, _)| *each == profile);
        let spaces: Vec<u64> = (self.spaces.iter())
            .filter(|space| space.profile == profile)
            .map(|space| space.id)
            .collect();
        let kept = match self.profiles.len() {
            0 | 1 => Some("The last profile can't be deleted.".to_owned()),
            profiles => profile_kept(first, profiles, 0, false),
        };
        if let Some(why) = kept {
            let message = format!("The “{name}” profile can't be deleted");
            return self
                .browser
                .confirm(message, why, "OK", Box::new(|_| {}), cx);
        }
        let others: Vec<(u64, SharedString)> = (self.profiles.iter())
            .filter(|(each, _)| *each != profile)
            .cloned()
            .collect();
        if others.is_empty() {
            return;
        }
        let shell = cx.weak_entity();
        let count = match spaces.len() {
            0 => String::new(),
            1 => "1 Space".to_owned(),
            n => format!("{n} Spaces"),
        };
        let warning = self.link_warning(profile, cx);
        let reviewed = warning.clone();
        let go = move |shell: WeakEntity<Self>, stay: Option<u64>| -> Box<dyn FnOnce(&mut App)> {
            let spaces = spaces.clone();
            Box::new(move |cx| {
                shell
                    .update(cx, |shell, cx| {
                        if shell.link_warning(profile, cx) != reviewed {
                            return shell.delete_profile(Some(profile), cx);
                        }
                        shell.clear_profile(profile, &spaces, stay, cx)
                    })
                    .ok();
            })
        };
        if count.is_empty() {
            let detail = format!(
                "Its logins, cookies, history and extensions are deleted for good, and \
                          that can't be undone.{warning}"
            );
            let message = format!("Delete the “{name}” profile?");
            return self.browser.confirm(
                message,
                detail.into(),
                "Delete Profile",
                go(shell, None),
                cx,
            );
        }
        let outside = (self.spaces.iter()).any(|space| space.profile != profile);
        let mut options: Vec<SharedString> = (others.iter())
            .map(|(_, other)| format!("Move to “{other}”").into())
            .collect();
        if outside {
            options.push("Delete them".into());
        }
        let chosen = Rc::new(Cell::new(0));
        let question = Question {
            choice: Some(crate::dialog::Choice {
                label: "Its Spaces".into(),
                options,
                chosen: chosen.clone(),
            }),
            icon: None,
            message: format!("Delete the “{name}” profile?").into(),
            detail: format!(
                "It holds {count}. Its logins, cookies, history and extensions are deleted for \
                 good, and that can't be undone.{warning}"
            )
            .into(),
            list: Vec::new(),
            action: "Delete Profile".into(),
            cancel: "Cancel".into(),
            tone: crate::dialog::Tone::Destructive,
            also: None,
            fields: Vec::new(),
            check: None,
            on_return: crate::dialog::Return::Cancel,
        };
        let others: Vec<u64> = others.into_iter().map(|(id, _)| id).collect();
        let answered = Box::new(move |_: Vec<String>, cx: &mut App| {
            let stay = others.get(chosen.get()).copied();
            go(shell, stay)(cx);
        });
        self.browser.tell(question, answered, cx);
    }

    fn clear_profile(
        &mut self,
        profile: u64,
        spaces: &[u64],
        stay: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        log!("browser: delete profile {profile}, spaces {spaces:?} to {stay:?}");
        for &space in spaces {
            let left = match stay {
                Some(to) => self.browser.set_space_profile(space, to, cx),
                None => self.browser.delete_space(space, cx),
            };
            if !left {
                log!("browser: profile {profile} kept, space {space} stayed");
                let name = (self.profiles.iter())
                    .find(|(each, _)| *each == profile)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_default();
                let detail = match stay {
                    Some(to) => self.space_kept(space, to).0,
                    None => "One of its Spaces couldn't be deleted".to_owned(),
                };
                let detail = format!("{detail}, so “{name}” stays with it.");
                let message = format!("The “{name}” profile wasn't deleted");
                return self
                    .browser
                    .confirm(message, detail, "OK", Box::new(|_| {}), cx);
            }
        }
        let hidden: Vec<u64> = (self.task_spaces.iter())
            .filter(|space| space.profile == profile)
            .map(|space| space.id)
            .collect();
        for space in hidden {
            self.browser.delete_space(space, cx);
        }
        self.deleting_profile = Some(profile);
        self.finish_profile_deletion(cx);
    }

    pub(super) fn finish_profile_deletion(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.deleting_profile else {
            return;
        };
        let held =
            (self.spaces.iter().chain(&self.task_spaces)).any(|space| space.profile == profile);
        if held {
            return;
        }
        self.deleting_profile = None;
        self.browser.delete_profile(profile, cx);
    }

    pub(super) fn move_to_space(
        &mut self,
        tab: u64,
        space: u64,
        pin: bool,
        cx: &mut Context<Self>,
    ) {
        let profile_of = |space| {
            self.spaces
                .iter()
                .find(|each| each.id == space)
                .map(|each| each.profile)
        };
        let to = profile_of(space);
        let from = (self.spaces.iter())
            .find(|each| each.pinned.contains(&tab) || each.today.contains(&tab))
            .map_or(self.space, |each| each.id);
        if profile_of(from) == to || !self.browser.warn_moving_profiles(cx) {
            return self.send_to_space(tab, space, pin, cx);
        }
        let name = (self.profiles.iter())
            .find(|(profile, _)| Some(*profile) == to)
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let shell = cx.weak_entity();
        let (title, body) = match self.is_folder_anywhere(tab) {
            true => ("folder", "Its pages load"),
            false => ("tab", "Its page loads"),
        };
        self.browser.confirm(
            format!("Move this {title} to the “{name}” profile?"),
            format!(
                "{body} again there, without this profile's cookies and logins, so a site may ask \
                 you to sign in."
            ),
            "Move",
            Box::new(move |cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.send_to_space(tab, space, pin, cx);
                    })
                    .ok();
            }),
            cx,
        );
    }

    pub fn add_profile(&mut self, cx: &mut Context<Self>) {
        if self.personal_profile().is_some() && !self.one_space() {
            self.new_profile(self.space, true, cx);
        }
    }

    fn new_profile(&mut self, space: u64, separate: bool, cx: &mut Context<Self>) {
        let origin = self.personal_profile();
        let names: Vec<SharedString> = self.profiles.iter().map(|(_, name)| name.clone()).collect();
        let numbered = new_profile_name(&names);
        let question = Question {
            choice: None,
            icon: None,
            message: "New Profile".into(),
            detail: if separate {
                "The profile opens in a new Space with its own logins, history and extensions. This Space and its tabs stay here."
            } else {
                "This Space will move to the new profile. Its pages will reload without your current logins or cookies. The old profile keeps its history and extensions."
            }.into(),
            list: Vec::new(),
            action: if separate { "Create Profile" } else { "Create & Move" }.into(),
            cancel: "Cancel".into(),
            tone: crate::dialog::Tone::Accent,
            also: None,
            fields: vec![Field {
                placeholder: numbered.clone().into(),
                text: numbered.clone().into(),
                secure: false,
                rows: None,
            }],
            check: None,
            on_return: crate::dialog::Return::Action,
        };
        let shell = cx.weak_entity();
        let made = Box::new(move |texts: Vec<String>, cx: &mut App| {
            let typed = texts.first().map_or("", |text| text.trim());
            let name = if typed.is_empty() {
                numbered
            } else {
                typed.to_string()
            };
            shell
                .update(cx, |shell, cx| {
                    if shell.space == space && shell.personal_profile() == origin {
                        shell.make_profile(space, &name, separate, cx);
                    }
                })
                .ok();
        });
        self.browser.tell(question, made, cx);
    }

    fn make_profile(
        &mut self,
        space: u64,
        name: &str,
        separate: bool,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if let Err(why) =
            check_profile_name(name, self.profiles.iter().map(|(_, name)| name.as_ref()))
        {
            self.browser
                .toast(why, None, std::time::Duration::from_secs(4), cx);
            return None;
        }
        if !self
            .spaces
            .iter()
            .any(|s| s.id == space && s.agent.is_empty())
            || self.private
        {
            return None;
        }
        let profile = self.browser.create_profile(name, cx);
        if profile == 0 {
            self.browser.toast(
                "Couldn’t create a new profile.",
                None,
                std::time::Duration::from_secs(4),
                cx,
            );
            return None;
        }
        log!("browser: create profile {profile} {name}");
        if separate {
            self.new_space_in_profile(profile, cx);
        } else {
            self.send_space_to_profile(space, profile, cx);
        }
        Some(profile)
    }

    pub(super) fn folder_tabs(&self, folder: u64) -> Vec<u64> {
        let Some(space) = self.spaces.iter().find(|space| space.is_folder(folder)) else {
            return Vec::new();
        };
        let within = |row: u64| {
            let mut parent = space.folder_of(row);
            while parent != 0 && parent != folder {
                parent = space.folder_of(parent);
            }
            parent == folder
        };
        let tabs = space
            .pinned
            .iter()
            .filter(|&&row| !space.is_folder(row) && within(row));
        tabs.copied().collect()
    }

    fn spaces_to_move_to(&self, with_shown: bool) -> Vec<(u64, SharedString, bool)> {
        (self.spaces.iter())
            .filter(|space| space.agent.is_empty() && (with_shown || space.id != self.space))
            .map(|space| (space.id, space.name.clone(), space.id == self.space))
            .collect()
    }

    pub(super) fn spaces_for_chosen(&self) -> Vec<(u64, SharedString, bool)> {
        let profile = self.shown_space().map(|space| space.profile);
        (self.spaces_to_move_to(false).into_iter())
            .filter(|&(space, ..)| {
                self.spaces
                    .iter()
                    .any(|each| each.id == space && Some(each.profile) == profile)
            })
            .collect()
    }

    pub(super) fn swatch_of(&self, theme: Option<Theme>, color: Option<u32>) -> Swatch {
        let tone = self.tone_with(theme.as_ref());
        let theme = theme.map(|theme| theme.shown(tone == Tone::Dark));
        if let Some(theme) = theme {
            let colors = theme.colors();
            if let [from, to, ..] = colors[..] {
                return Swatch { from, to };
            }
        }
        let untinted = || crate::theme::packed(crate::palette::Palette::of(None, tone).accent);
        let color = theme
            .map(|theme| theme.main_color())
            .or(color)
            .unwrap_or_else(untinted);
        let hsla = Hsla::from(rgb(color));
        let lighter = crate::theme::packed(Rgba::from(Hsla {
            l: (hsla.l + 0.25).min(1.),
            ..hsla
        }));
        Swatch {
            from: color,
            to: lighter,
        }
    }
}

pub(super) fn folder_paths(space: &super::Space) -> Vec<(u64, String)> {
    let name = |folder: u64| {
        space
            .folders
            .folders
            .get(&folder)
            .map(|(name, _)| name.clone())
    };
    let path = |folder: u64| {
        let mut path = vec![name(folder).unwrap_or_default()];
        path.extend(
            space
                .holders(folder)
                .map(|parent| name(parent).unwrap_or_default()),
        );
        path.reverse();
        path.join(" / ")
    };
    let folders = space.pinned.iter().filter(|&&row| space.is_folder(row));
    folders.map(|&folder| (folder, path(folder))).collect()
}

pub(super) fn space_menu_label(_icon: &str, name: &str) -> SharedString {
    name.to_string().into()
}

#[cfg(test)]
mod empty_space_tests;
#[cfg(test)]
mod lone_header_tests;

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::{profile_kept, sentence_case, space_menu_label};
    use crate::shell::{Command, Folders, Page, drag::detents::shell_with};

    #[test]
    fn a_profile_kept_from_deleting_says_why() {
        let says = |first, profiles, spaces, task| {
            profile_kept(first, profiles, spaces, task).unwrap_or_default()
        };
        assert_eq!(says(true, 1, 3, false), "", "the only profile");
        assert_eq!(
            says(true, 2, 1, false),
            "The first profile can't be deleted."
        );
        assert_eq!(says(false, 2, 1, false), "Delete its Space to delete it.");
        assert_eq!(says(false, 3, 2, true), "Delete its Spaces to delete it.");
        assert_eq!(
            says(false, 2, 0, true),
            "An agent's thread is working in it."
        );
        assert_eq!(
            says(false, 2, 0, false),
            "",
            "nothing keeps it, so it has Delete"
        );
    }

    #[test]
    fn items_off_the_mac_are_in_sentence_case() {
        let cases = [
            ("Add Split View", "Add split view"),
            ("Archive Tabs Below", "Archive tabs below"),
            ("Copy Link", "Copy link"),
            ("Change Icon…", "Change icon…"),
            ("New Space…", "New Space…"),
            ("Move to Space", "Move to Space"),
            ("Open Library…", "Open Library…"),
            ("Back to Pinned URL", "Back to pinned URL"),
            ("In Each Profile's Spaces", "In each profile's Spaces"),
            ("Duplicate", "Duplicate"),
            ("Show in Folder", "Show in folder"),
            ("Copy URLs", "Copy URLs"),
            ("Close Tabs", "Close tabs"),
        ];
        for (title, sentence) in cases {
            assert_eq!(sentence_case(title), sentence);
        }
    }

    #[test]
    fn share_favorites_captions_are_its_titles_in_sentence_case() {
        for scope in crate::shell::FavoritesScope::ALL {
            assert_eq!(sentence_case(scope.title()), scope.caption());
        }
    }

    #[test]
    fn the_menu_bar_names_a_space_by_its_name_alone() {
        assert_eq!(space_menu_label("", "Work"), "Work");
        assert_eq!(space_menu_label("🙂", "Work"), "Work");
        assert_eq!(space_menu_label("glyph:star", "Work"), "Work");
    }

    fn page(url: &str, audible: bool, muted: bool) -> Page {
        Page {
            url: url.into(),
            audible,
            muted,
            ..Page::default()
        }
    }

    #[gpui::test]
    fn the_share_command_opens_the_sheet_for_the_page_shown(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[1], &[10, 11], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.set_page(
                10,
                page("https://example.com/?utm_source=x", false, false),
                cx,
            );
            shell.set_selected(10, cx);
        });
        let offered =
            |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.offers(Command::Share));
        assert!(!offered(cx), "offered with no share sheet");
        host.share_sheet.set(true);
        assert!(offered(cx));
        let title = shell.read_with(cx, |shell, _| shell.title(10));
        host.take();
        host.reads_shell(shell.downgrade());
        shell.update(cx, |shell, cx| shell.run(Command::Share, "ui", cx));
        assert_eq!(
            host.take(),
            [format!("share sheet 10 https://example.com/ {title}")]
        );
        shell.update(cx, |shell, cx| {
            shell.set_page(10, page("", false, false), cx)
        });
        assert!(!offered(cx), "offered for a page with no link");
    }
}
