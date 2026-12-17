use std::time::Duration;
use std::time::Instant;

use gpui::{
    Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, Modifiers, NoAction,
    OperatingSystem,
};

use woven_text_input::keys::{held, written};

use super::Command;
use super::commands::{
    BAR_COMMANDS, KEY_CONTEXT, Run, SHORTCUTS, keystroke_keys, keystroke_label_on,
};

const SYSTEM_KEYS: &[(&str, &str)] = &[
    ("cmd-h", concat!("Hide ", env!("PRODUCT_NAME"))),
    ("alt-cmd-h", "Hide Others"),
    ("cmd-m", "Minimize"),
    ("cmd-x", "Cut"),
    ("cmd-c", "Copy"),
    ("cmd-v", "Paste"),
    ("cmd-a", "Select All"),
];

const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Holder {
    Command(Command),
    System(&'static str),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Refused {
    Plain,
    Taken(Holder),
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct UserKeys {
    set: Vec<(Command, Vec<String>)>,
    favorites_unnumbered: bool,
    last_tab_ninth: bool,
    ilo_first: Vec<Command>,
    renamed: Vec<(String, String)>,
}

const FAVORITES_UNNUMBERED: &str = "favorites-unnumbered";
const LAST_TAB_NINTH: &str = "last-tab-ninth";
const PREFER_ILO: &str = "prefer-ilo";

impl Global for UserKeys {}

static DEFAULTS: UserKeys = UserKeys {
    set: Vec::new(),
    favorites_unnumbered: false,
    last_tab_ninth: false,
    ilo_first: Vec::new(),
    renamed: Vec::new(),
};

const SECOND_PRESS: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct SecondPress(Option<(u64, String, Instant)>);

impl SecondPress {
    pub fn press(
        &mut self,
        tab: u64,
        keystroke: &str,
        shortcut: bool,
        repeat: bool,
        now: Instant,
    ) -> bool {
        if repeat {
            return false;
        }
        let second = shortcut
            && (self.0.as_ref()).is_some_and(|(pressed, first, at)| {
                *pressed == tab && first == keystroke && now.duration_since(*at) <= SECOND_PRESS
            });
        self.0 = (shortcut && !second).then(|| (tab, keystroke.to_string(), now));
        second
    }

    pub fn declined(&mut self, keystroke: &str) {
        if (self.0.as_ref()).is_some_and(|(_, first, _)| first == keystroke) {
            self.0 = None;
        }
    }
}

pub fn user_keys(cx: &App) -> &UserKeys {
    cx.try_global::<UserKeys>().unwrap_or(&DEFAULTS)
}

pub fn rebindable(command: Command) -> bool {
    !matches!(
        command,
        Command::Quit
            | Command::Undo
            | Command::Redo
            | Command::MoveSidebar
            | Command::RecentTab
            | Command::RecentTabBack
            | Command::MoveToSpace(_)
            | Command::MoveTabToWindow(_)
            | Command::ShowWindow(_)
            | Command::PinToSpace(_)
            | Command::OpenFolder(_)
            | Command::MoveToFolder(_)
            | Command::RunExtension(_)
    )
}

pub fn reserved(command: Command) -> bool {
    SHORTCUTS
        .iter()
        .any(|&(_, each, reserved)| each == command && reserved)
}

const OFF_THE_MAC_ONLY: &[&str] = &["shift-escape", "ctrl-shift-a", "f10"];
const MAC_ONLY: &[&str] = &["ctrl-cmd-n", "ctrl-cmd-f", "alt-shift-cmd-a"];

fn applies(key: &str, off_the_mac: bool) -> bool {
    match off_the_mac {
        true => !MAC_ONLY.contains(&key),
        false => !OFF_THE_MAC_ONLY.contains(&key),
    }
}

fn defaults(command: Command) -> Vec<String> {
    (SHORTCUTS.iter())
        .filter(|&&(key, each, _)| each == command && applies(key, OFF_THE_MAC))
        .map(|&(key, ..)| key.to_string())
        .collect()
}

pub(crate) fn binding_commands() -> Vec<Command> {
    let mut list = Vec::new();
    for cmd in SHORTCUTS
        .iter()
        .map(|&(_, c, _)| c)
        .chain(BAR_COMMANDS.iter().map(|&(_, c, _)| c))
    {
        if !list.contains(&cmd) {
            list.push(cmd);
        }
    }
    list
}

fn named(name: &str) -> Option<Command> {
    let commands = SHORTCUTS.iter().map(|&(_, command, _)| command);
    (commands.chain(BAR_COMMANDS.iter().map(|&(_, command, _)| command)))
        .find(|&command| command.key_name() == name && rebindable(command))
}

fn valid(key: &str) -> bool {
    let parsed = Keystroke::parse_with_os(key, OperatingSystem::Mac);
    !key.contains(char::is_whitespace) && parsed.is_ok()
}

fn bindings_of(key: &str, command: Command, action: Box<dyn Action>, cx: &App) -> Vec<KeyBinding> {
    let contexts: &[&str] = match (
        super::commands::moves_pane(command),
        super::commands::window_level(command)
            || matches!(
                command,
                Command::NewTab | Command::NewTask | Command::Settings
            ),
    ) {
        (true, _) => &[KEY_CONTEXT, crate::dialog::KEY_CONTEXT],
        (_, true) => &[KEY_CONTEXT, super::commands::OVERLAY_KEY_CONTEXT],
        _ => &[KEY_CONTEXT],
    };
    let mut bindings = Vec::new();
    for &context_name in contexts {
        let Ok(context) = KeyBindingContextPredicate::parse(context_name) else {
            continue;
        };
        let context = std::rc::Rc::new(context);
        let load = |key: String| {
            let action = action.boxed_clone();
            KeyBinding::load(&key, action, Some(context.clone()), false, None, cx).ok()
        };
        let pressed = pressed_as(key);
        let unshifted: Vec<String> = pressed
            .iter()
            .filter_map(|key| without_shift(key))
            .collect();
        bindings.extend(pressed.into_iter().chain(unshifted).filter_map(load));
    }
    bindings
}

fn without_shift(key: &str) -> Option<String> {
    let (held, character) = key.rsplit_once('-')?;
    let shifted = character.chars().count() == 1 && "~!@#$%^&*()_+{}|:\"<>?".contains(character);
    let held: Vec<&str> = held.split('-').collect();
    (shifted && held.contains(&"shift")).then(|| {
        let held = held.into_iter().filter(|&each| each != "shift");
        held.chain([character]).collect::<Vec<_>>().join("-")
    })
}

fn one_press(a: &str, b: &str) -> bool {
    const SHIFTED: [(&str, &str); 21] = [
        ("1", "!"),
        ("2", "@"),
        ("3", "#"),
        ("4", "$"),
        ("5", "%"),
        ("6", "^"),
        ("7", "&"),
        ("8", "*"),
        ("9", "("),
        ("0", ")"),
        ("-", "_"),
        ("=", "+"),
        ("[", "{"),
        ("]", "}"),
        ("\\", "|"),
        (";", ":"),
        ("'", "\""),
        ("`", "~"),
        (",", "<"),
        (".", ">"),
        ("/", "?"),
    ];
    let ((held_a, key_a), (held_b, key_b)) = (held(a), held(b));
    let shifted = (SHIFTED.iter()).any(|&pair| pair == (key_a, key_b) || pair == (key_b, key_a));
    without_shift(a).as_deref() == Some(b)
        || without_shift(b).as_deref() == Some(a)
        || (held_a == held_b && held_a[2] && shifted)
}

pub const OFF_THE_MAC: bool = cfg!(not(any(target_os = "macos", test)));

const CHROME_KEYS: &[(&str, Option<&str>)] = &[
    ("ctrl-f4", Some("cmd-w")),
    ("alt-left", Some("cmd-left")),
    ("alt-right", Some("cmd-right")),
    ("alt-d", Some("cmd-l")),
    ("alt-f4", Some("shift-cmd-w")),
    ("alt-home", None),
    ("alt-e", None),
    ("alt-f", None),
];

pub fn chrome_twins(key: &str) -> Vec<&'static str> {
    chrome_twins_on(key, OFF_THE_MAC)
}

fn chrome_twins_on(key: &str, off_the_mac: bool) -> Vec<&'static str> {
    (CHROME_KEYS.iter())
        .filter(|&&(_, ours)| off_the_mac && ours == Some(key))
        .map(|&(chrome, _)| chrome)
        .collect()
}

pub(super) fn pressed_as(key: &str) -> Vec<String> {
    match OFF_THE_MAC {
        true => pressed_off_the_mac(key),
        false => vec![key.to_string()],
    }
}

pub(super) fn pressed_off_the_mac(key: &str) -> Vec<String> {
    let ([ctrl, alt, shift, cmd], rest) = held(key);
    let pressed = match (ctrl, alt) {
        _ if ctrl && !cmd && rest == "tab" => key.to_string(),
        (true, true) => return Vec::new(),
        _ => written([cmd, ctrl || alt, shift, false], rest),
    };
    if CHROME_KEYS.iter().any(|&(chrome, _)| chrome == pressed) {
        return Vec::new();
    }
    let chrome = CHROME_KEYS.iter().filter(|&&(_, ours)| ours == Some(key));
    std::iter::once(pressed)
        .chain(chrome.map(|&(chrome, _)| chrome.to_string()))
        .collect()
}

pub fn view_binding(key: &str, action: Box<dyn Action>, context: &str, cx: &App) -> KeyBinding {
    woven_text_input::keys::view_binding_on(key, action, context, OFF_THE_MAC, cx)
}

pub fn page_key_answer(cx: Option<&gpui::AsyncApp>, ask: impl FnOnce() -> bool) -> bool {
    !cx.is_some_and(gpui::AsyncApp::is_updating) && ask()
}

pub fn page_keystroke(key: &str, latin_key: &str, modifiers: u32) -> String {
    written_as(&pressed_in_page(key, latin_key, modifiers, OFF_THE_MAC))
}

fn pressed_in_page(key: &str, latin_key: &str, modifiers: u32, off_the_mac: bool) -> String {
    use crate::bc;
    let mut keystroke = String::new();
    for (flag, modifier) in [
        (bc::BC_MODIFIER_CONTROL, "ctrl-"),
        (bc::BC_MODIFIER_ALT, "alt-"),
        (bc::BC_MODIFIER_SHIFT, "shift-"),
        (bc::BC_MODIFIER_META, "cmd-"),
    ] {
        if modifiers & flag != 0 {
            keystroke.push_str(modifier);
        }
    }
    let command = match off_the_mac {
        true => bc::BC_MODIFIER_CONTROL,
        false => bc::BC_MODIFIER_META,
    };
    let name = if modifiers & command != 0 && !latin_key.is_empty() {
        latin_key
    } else {
        key
    };
    keystroke + &gpui_key(name)
}

fn gpui_key(key: &str) -> String {
    match key {
        "ArrowDown" => "down".to_string(),
        "ArrowUp" => "up".to_string(),
        "ArrowLeft" => "left".to_string(),
        "ArrowRight" => "right".to_string(),
        " " => "space".to_string(),
        name => name.to_lowercase(),
    }
}

pub fn web_keystroke(key: &str, modifiers: Modifiers) -> Keystroke {
    let shortcut = modifiers.control || modifiers.alt || modifiers.platform;
    let types = key.chars().count() == 1 && !shortcut;
    Keystroke {
        modifiers,
        key: gpui_key(key),
        key_char: types.then(|| key.to_string()),
    }
}

pub fn written_as(keystroke: &str) -> String {
    match OFF_THE_MAC {
        true => written_off_the_mac(keystroke),
        false => keystroke.to_string(),
    }
}

fn written_off_the_mac(keystroke: &str) -> String {
    if let Some(&(_, Some(ours))) = CHROME_KEYS.iter().find(|&&(chrome, _)| chrome == keystroke) {
        return ours.to_string();
    }
    let ([ctrl, alt, shift, superkey], rest) = held(keystroke);
    if superkey {
        return keystroke.replace("cmd-", "super-");
    }
    if ctrl && !alt && rest == "tab" {
        return keystroke.to_string();
    }
    let as_control = written([alt, false, shift, ctrl], rest);
    let known = |key: &str| {
        let keys = (SHORTCUTS.iter().map(|&(key, ..)| key)).filter(|key| !MAC_ONLY.contains(key));
        keys.chain(SYSTEM_KEYS.iter().map(|&(key, _)| key))
            .any(|each| each == key)
    };
    match alt && (!ctrl || known(&as_control)) {
        true => as_control,
        false => written([false, alt, shift, ctrl], rest),
    }
}

pub fn recorded(keystroke: &Keystroke) -> Result<Vec<String>, Refused> {
    let modifiers = &keystroke.modifiers;
    let key = keystroke.key.as_str();
    let function = key
        .strip_prefix('f')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    let text = |shift: bool| {
        let mut text = String::new();
        for (held, name) in [
            (modifiers.control, "ctrl-"),
            (modifiers.alt, "alt-"),
            (shift, "shift-"),
            (modifiers.platform, "cmd-"),
        ] {
            if held {
                text.push_str(name);
            }
        }
        written_as(&(text + key))
    };
    let mut keys = vec![text(modifiers.shift)];
    if !modifiers.shift && key.chars().count() == 1 && SHIFTED.contains(key) {
        keys.push(text(true));
    }
    keys.retain(|key| valid(key) && (function || key.contains("ctrl-") || key.contains("cmd-")));
    match keys.is_empty() {
        true => Err(Refused::Plain),
        false => Ok(keys),
    }
}

impl UserKeys {
    pub fn keys(&self, command: Command) -> Vec<&str> {
        match self.set.iter().find(|(each, _)| *each == command) {
            Some((_, keys)) => keys.iter().map(String::as_str).collect(),
            None => (SHORTCUTS.iter())
                .filter(|&&(_, each, _)| each == command)
                .map(|&(key, ..)| key)
                .collect(),
        }
    }

    pub fn is_set(&self, command: Command) -> bool {
        self.set.iter().any(|(each, _)| *each == command)
    }

    pub fn command_for(&self, keystroke: &str, reserved: bool) -> Option<Command> {
        self.command_with(keystroke)
            .filter(|&command| self.before_page(command) == reserved)
    }

    pub fn before_page(&self, command: Command) -> bool {
        reserved(command) || self.ilo_first.contains(&command)
    }

    pub fn can_prefer(command: Command) -> bool {
        rebindable(command) && !reserved(command)
    }

    pub fn set_prefers_ilo(&mut self, command: Command, ilo: bool) {
        self.ilo_first.retain(|&each| each != command);
        if ilo && Self::can_prefer(command) {
            self.ilo_first.push(command);
        }
    }

    pub fn prefers_ilo(&self, command: Command) -> bool {
        self.ilo_first.contains(&command)
    }

    pub fn changed(&self, command: Command) -> bool {
        self.is_set(command) || self.ilo_first.contains(&command)
    }

    pub fn holds_keys(&self, keystroke: &str) -> bool {
        self.command_for(keystroke, false)
            .is_some_and(Command::opens_field)
    }

    fn command_with(&self, keystroke: &str) -> Option<Command> {
        self.holders(keystroke).into_iter().next()
    }

    fn holders(&self, keystroke: &str) -> Vec<Command> {
        let given = |key: &str| {
            let key = key.to_string();
            (self.set.iter())
                .filter(move |(_, keys)| keys.contains(&key))
                .map(|&(command, _)| command)
        };
        let renamed = (self.renamed.iter())
            .filter(|(_, now)| now == keystroke)
            .flat_map(|(before, _)| given(before));
        let defaults = (SHORTCUTS.iter())
            .filter(|&&(key, command, _)| {
                key == keystroke && applies(key, OFF_THE_MAC) && !self.is_set(command)
            })
            .map(|&(_, command, _)| command);
        let mut holders = Vec::new();
        for command in renamed.chain(given(keystroke)).chain(defaults) {
            if !holders.contains(&command) {
                holders.push(command);
            }
        }
        holders
    }

    fn heard_keys(&self, command: Command) -> Vec<&str> {
        let mut keys = self.keys(command);
        if self.is_set(command) {
            for key in keys.clone() {
                if let Some(now) = self.now_named(key)
                    && !keys.contains(&now)
                {
                    keys.push(now);
                }
            }
        }
        keys
    }

    fn now_named(&self, key: &str) -> Option<&str> {
        (self.renamed.iter())
            .find(|(before, _)| before == key)
            .map(|(_, now)| now.as_str())
    }

    pub fn set_renamed(&mut self, renamed: Vec<(String, String)>) {
        self.renamed = renamed;
    }

    pub fn shown_keys(&self, command: Command) -> Vec<Vec<&str>> {
        let keys = self.keys_on(command, OFF_THE_MAC);
        let mut chip: Vec<usize> = (0..keys.len()).collect();
        for key in 0..keys.len() {
            for before in 0..key {
                if one_press(keys[before], keys[key]) {
                    let (from, to) = (chip[key].max(chip[before]), chip[key].min(chip[before]));
                    chip.iter_mut()
                        .filter(|each| **each == from)
                        .for_each(|each| *each = to);
                }
            }
        }
        let mut shown: Vec<Vec<&str>> = Vec::new();
        let mut firsts: Vec<usize> = Vec::new();
        for (key, first) in keys.into_iter().zip(chip) {
            match firsts.iter().position(|&each| each == first) {
                Some(at) => shown[at].push(key),
                None => {
                    firsts.push(first);
                    shown.push(vec![key]);
                }
            }
        }
        shown
    }

    pub fn set_key(
        &mut self,
        command: Command,
        chip: usize,
        keys: Vec<String>,
    ) -> Result<Vec<Command>, Refused> {
        let replaced: Vec<String> = (self.shown_keys(command).get(chip).into_iter().flatten())
            .map(|key| key.to_string())
            .collect();
        let mut all: Vec<String> = Vec::new();
        let mut keys = Some(keys);
        for key in self.keys_on(command, OFF_THE_MAC) {
            match replaced.iter().any(|each| each == key) {
                true => all.extend(keys.take().unwrap_or_default()),
                false => all.push(key.to_string()),
            }
        }
        all.extend(keys.unwrap_or_default());
        let mut given = Vec::new();
        all.retain(|key| {
            !given.contains(key) && {
                given.push(key.clone());
                true
            }
        });
        self.set(command, all)
    }

    pub fn label(&self, command: Command) -> Option<String> {
        self.label_on(command, OFF_THE_MAC)
    }

    fn label_on(&self, command: Command, off_the_mac: bool) -> Option<String> {
        (self.first_key_on(command, off_the_mac)).map(|key| keystroke_label_on(key, off_the_mac))
    }

    fn first_key_on(&self, command: Command, off_the_mac: bool) -> Option<&str> {
        self.keys_on(command, off_the_mac).into_iter().next()
    }

    fn keys_on(&self, command: Command, off_the_mac: bool) -> Vec<&str> {
        let set = self.is_set(command);
        (self.keys(command).into_iter())
            .filter(|key| set || applies(key, off_the_mac))
            .collect()
    }

    pub fn chips(&self, command: Command) -> Vec<String> {
        self.chips_on(command, OFF_THE_MAC)
    }

    fn chips_on(&self, command: Command, off_the_mac: bool) -> Vec<String> {
        self.first_key_on(command, off_the_mac)
            .map(keystroke_keys)
            .unwrap_or_default()
    }

    fn bindings(&self) -> Vec<(&str, Command)> {
        let mut bindings = self.bindings_on(OFF_THE_MAC);
        if cfg!(target_os = "macos") && !self.is_set(Command::CapturePortion) {
            let capture = |key| {
                bindings
                    .iter()
                    .position(|&pair| pair == (key, Command::CapturePortion))
            };
            if let (Some(digit), Some(symbol)) = (capture("shift-cmd-2"), capture("cmd-@")) {
                bindings.swap(digit, symbol);
            }
        }
        bindings
    }

    fn bindings_on(&self, off_the_mac: bool) -> Vec<(&str, Command)> {
        let defaults = SHORTCUTS
            .iter()
            .filter(|&&(key, command, _)| !self.is_set(command) && applies(key, off_the_mac));
        let user = (self.set.iter())
            .flat_map(|(command, keys)| keys.iter().map(|key| (key.as_str(), *command)));
        let renamed = (self.set.iter()).flat_map(|(command, keys)| {
            (keys.iter()).filter_map(move |key| Some((self.now_named(key)?, *command)))
        });
        (defaults.map(|&(key, command, _)| (key, command)))
            .chain(user)
            .chain(renamed)
            .collect()
    }

    pub fn set(&mut self, command: Command, keys: Vec<String>) -> Result<Vec<Command>, Refused> {
        if !rebindable(command) {
            return Err(Refused::Taken(Holder::Command(command)));
        }
        for key in &keys {
            if let Some(&(_, name)) = SYSTEM_KEYS.iter().find(|(each, _)| each == key) {
                return Err(Refused::Taken(Holder::System(name)));
            }
            if let Some(holder) = (self.holders(key).into_iter())
                .find(|&holder| holder != command && (reserved(holder) || !rebindable(holder)))
            {
                return Err(Refused::Taken(Holder::Command(holder)));
            }
        }
        let mut losers = Vec::new();
        for key in &keys {
            for holder in self.holders(key) {
                if holder == command {
                    continue;
                }
                let left = (self.keys(holder).into_iter())
                    .filter(|&each| each != key && self.now_named(each) != Some(key));
                let left = left.map(str::to_string).collect();
                self.put(holder, left);
                if !losers.contains(&holder) {
                    losers.push(holder);
                }
            }
        }
        self.put(command, keys);
        Ok(losers)
    }

    pub fn reset(&mut self, command: Command) -> Result<Vec<Command>, Refused> {
        self.set_prefers_ilo(command, false);
        self.set(command, defaults(command))
    }

    pub fn reset_all(&mut self) {
        let renamed = std::mem::take(&mut self.renamed);
        *self = UserKeys {
            renamed,
            ..UserKeys::default()
        };
    }

    pub fn favorites_numbered(&self) -> bool {
        !self.favorites_unnumbered
    }

    pub fn set_favorites_numbered(&mut self, numbered: bool) {
        self.favorites_unnumbered = !numbered;
    }

    pub fn last_tab_ninth(&self) -> bool {
        self.last_tab_ninth
    }

    pub fn set_last_tab_ninth(&mut self, ninth: bool) {
        self.last_tab_ninth = ninth;
    }

    fn put(&mut self, command: Command, keys: Vec<String>) {
        self.set.retain(|(each, _)| *each != command);
        if keys != defaults(command) {
            self.set.push((command, keys));
        }
    }

    pub fn to_text(&self) -> String {
        let lines = self.set.iter().map(|(command, keys)| {
            let name = command.key_name();
            let words = std::iter::once(name.as_str()).chain(keys.iter().map(String::as_str));
            words.collect::<Vec<_>>().join(" ") + "\n"
        });
        let unnumbered = self
            .favorites_unnumbered
            .then(|| format!("{FAVORITES_UNNUMBERED}\n"));
        let ninth = self.last_tab_ninth.then(|| format!("{LAST_TAB_NINTH}\n"));
        let ilo_first = self
            .ilo_first
            .iter()
            .map(|command| format!("{PREFER_ILO} {}\n", command.key_name()));
        lines
            .chain(unnumbered)
            .chain(ninth)
            .chain(ilo_first)
            .collect()
    }

    pub fn parse(text: &str) -> Self {
        let mut keys = UserKeys::default();
        for line in text.lines() {
            if line.trim() == FAVORITES_UNNUMBERED {
                keys.favorites_unnumbered = true;
                continue;
            }
            if line.trim() == LAST_TAB_NINTH {
                keys.last_tab_ninth = true;
                continue;
            }
            let mut words = line.split_whitespace();
            let first = words.next();
            if first == Some(PREFER_ILO) {
                if let Some(command) = words.next().and_then(named) {
                    keys.set_prefers_ilo(command, true);
                }
                continue;
            }
            let Some(command) = first.and_then(named) else {
                continue;
            };
            let set = words.filter(|key| valid(key)).map(str::to_string);
            keys.set(command, set.collect()).ok();
        }
        keys
    }
}

pub fn change_keys<R>(cx: &mut App, change: impl FnOnce(&mut UserKeys) -> R) -> R {
    let before = user_keys(cx).clone();
    let mut after = before.clone();
    let result = change(&mut after);
    let mut changed: Vec<Command> = Vec::new();
    for &(command, _) in before.set.iter().chain(&after.set) {
        if !changed.contains(&command) && before.heard_keys(command) != after.heard_keys(command) {
            changed.push(command);
        }
    }
    let old = changed.iter().flat_map(|&command| {
        let keys = before.heard_keys(command).into_iter();
        keys.map(move |key| (key, command))
    });
    let old: Vec<(&str, Command)> = old.collect();
    let unbound: Vec<KeyBinding> = (old.iter())
        .flat_map(|&(key, command)| bindings_of(key, command, Box::new(NoAction), cx))
        .collect();
    let app: &App = cx;
    let new = changed.iter().flat_map(|&command| {
        let keys = after.heard_keys(command).into_iter();
        keys.flat_map(move |key| bindings_of(key, command, Box::new(Run(command)), app))
    });
    let owned_again: Vec<(&str, Command)> = (old.iter())
        .filter_map(|&(key, _)| Some((key, after.command_with(key)?)))
        .filter(|(_, owner)| !changed.contains(owner))
        .collect();
    let owners = owned_again.iter();
    let owners =
        owners.flat_map(|&(key, owner)| bindings_of(key, owner, Box::new(Run(owner)), app));
    let new: Vec<KeyBinding> = new.chain(owners).collect();
    cx.bind_keys(unbound);
    cx.bind_keys(new);
    let stop = |&(_, owner): &(&str, Command)| owner == Command::Stop;
    if changed.contains(&Command::Stop) || owned_again.iter().any(stop) {
        cx.bind_keys([
            super::drm_note::escape_binding(),
            super::translate::escape_binding(),
            super::boost::escape_binding(),
            super::ask::escape_binding(),
        ]);
    }
    for &command in &changed {
        let keys = after.keys(command);
        match keys.is_empty() {
            true => log!("browser: shortcut {} none", command.key_name()),
            false => log!(
                "browser: shortcut {} {}",
                command.key_name(),
                keys.join(" ")
            ),
        }
    }
    cx.set_global(after);
    if let Some(shell) = super::commands::key_shell(cx) {
        shell.update(cx, |shell, cx| shell.refresh_menus(cx)).ok();
    }
    result
}

fn split_keys_renamed() -> Vec<(Keystroke, Keystroke)> {
    #[cfg(target_os = "macos")]
    return gpui_macos::split_keys_renamed();
    #[cfg(target_os = "windows")]
    return gpui_windows::split_keys_renamed();
    #[cfg(target_os = "linux")]
    return gpui_linux::split_keys_renamed();
    #[allow(unreachable_code)]
    Vec::new()
}

pub fn renamed_names(renamed: &[(Keystroke, Keystroke)]) -> Vec<(String, String)> {
    let mut names = Vec::new();
    for (before, now) in renamed {
        let (Ok(before), Some(now)) = (
            recorded(before),
            recorded(now).ok().and_then(|now| now.into_iter().next()),
        ) else {
            continue;
        };
        names.extend(before.into_iter().map(|before| (before, now.clone())));
    }
    names
}

pub fn follow_layout(cx: &mut App) {
    let renamed = renamed_names(&split_keys_renamed());
    cx.default_global::<UserKeys>().set_renamed(renamed);
    cx.on_keyboard_layout_change(|cx| {
        let renamed = renamed_names(&split_keys_renamed());
        if user_keys(cx).renamed != renamed {
            change_keys(cx, |keys| keys.set_renamed(renamed));
        }
    })
    .detach();
}

pub(super) fn key_bindings(cx: &App) -> Vec<KeyBinding> {
    (user_keys(cx).bindings().into_iter())
        .flat_map(|(key, command)| bindings_of(key, command, Box::new(Run(command)), cx))
        .collect()
}

pub fn shortcut_found(typed: &str, name: &str, keys: Option<&str>) -> bool {
    let name = name.to_lowercase();
    let starts_a_word = |typed: &str| name.split([' ', '/']).any(|word| word.starts_with(typed));
    if typed
        .split_whitespace()
        .all(|typed| starts_a_word(&typed.to_lowercase()))
    {
        return true;
    }
    let Some((held, key)) = keys_named_in(typed).filter(|&(held, _)| held != 0) else {
        return false;
    };
    (keys
        .into_iter()
        .flat_map(str::lines)
        .filter_map(keys_named_in))
    .any(|(row_held, row_key)| {
        held & row_held == held && key.as_ref().is_none_or(|key| row_key.as_ref() == Some(key))
    })
}

fn keys_named_in(text: &str) -> Option<(u8, Option<String>)> {
    let mut parts = Vec::new();
    let mut part = String::new();
    for character in text.chars() {
        let ends_part = "⌃⌥⇧⌘".contains(character)
            || character.is_whitespace()
            || (character == '+' && !part.is_empty());
        if ends_part {
            parts.extend((!part.is_empty()).then(|| std::mem::take(&mut part)));
            if "⌃⌥⇧⌘".contains(character) {
                parts.push(character.to_string());
            }
        } else {
            part.push(character);
        }
    }
    parts.extend((!part.is_empty()).then_some(part));
    for at in (1..parts.len()).rev() {
        let pair = format!("{} {}", parts[at - 1], parts[at]).to_lowercase();
        if key_called(&pair).is_some() {
            parts[at - 1] = pair;
            parts.remove(at);
        }
    }
    let (ctrl, alt, shift, cmd) = (1, 2, 4, 8);
    let (mut held, mut key) = (0, None);
    for part in parts {
        let lower = part.to_lowercase();
        let modifier = match lower.as_str() {
            "⌃" | "ctrl" | "control" => Some(ctrl),
            "⌥" | "alt" | "option" | "opt" => Some(alt),
            "⇧" | "shift" => Some(shift),
            "⌘" | "cmd" | "command" => Some(if OFF_THE_MAC { ctrl } else { cmd }),
            "super" | "win" | "meta" => Some(cmd),
            _ => None,
        };
        match modifier {
            Some(bit) => held |= bit,
            None if key.is_none() => key = Some(key_called(&lower).unwrap_or(lower)),
            None => return None,
        }
    }
    Some((held, key))
}

fn key_called(word: &str) -> Option<String> {
    let key = match word {
        "return" | "enter" | "↩" => "enter",
        "esc" | "escape" | "⎋" => "escape",
        "tab" | "⇥" => "tab",
        "backspace" | "⌫" => "backspace",
        "delete" | "del" | "⌦" => "delete",
        "up" | "up arrow" | "↑" => "up",
        "down" | "down arrow" | "↓" => "down",
        "left" | "left arrow" | "←" => "left",
        "right" | "right arrow" | "→" => "right",
        "pageup" | "page up" | "⇞" => "pageup",
        "pagedown" | "page down" | "⇟" => "pagedown",
        "home" | "↖" => "home",
        "end" | "↘" => "end",
        _ => return None,
    };
    Some(key.into())
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{
        Context, FocusHandle, Modifiers, TestAppContext, VisualTestContext, Window, div, prelude::*,
    };

    use super::{super::commands::keystroke_label, *};

    #[test]
    fn a_commands_key_shows_as_its_platform_has_it() {
        let keys = UserKeys::default();
        let library = Command::ViewLibrary;
        assert_eq!(
            keys.label_on(library, true).as_deref(),
            Some("Ctrl+Shift+L")
        );
        assert_eq!(keys.label_on(library, false).as_deref(), Some("⇧⌘L"));
        assert_eq!(keys.chips_on(library, true), ["⇧", "⌘", "L"]);
        assert_eq!(keys.chips_on(library, false), ["⇧", "⌘", "L"]);
    }

    #[test]
    fn a_recorded_key_shows_where_it_runs() {
        let mut keys = UserKeys::default();
        let library = Command::ViewLibrary;
        keys.set_key(library, 0, vec!["ctrl-alt-l".into()])
            .expect("the key was refused");
        assert_eq!(keys.command_for("ctrl-alt-l", false), Some(library));
        assert_eq!(keys.shown_keys(library), [["ctrl-alt-l"]]);
        assert_eq!(keys.chips(library), keystroke_keys("ctrl-alt-l"));
    }

    #[test]
    fn a_changed_key_takes_no_other_platforms_key() {
        let mut keys = UserKeys::default();
        let library = Command::ViewLibrary;
        keys.set_key(library, 0, vec!["ctrl-alt-k".into()])
            .expect("the key was refused");
        assert_eq!(keys.keys(library), ["ctrl-alt-k"]);
        assert_eq!(keys.command_for("shift-cmd-l", false), None);
    }

    #[test]
    fn the_other_platforms_keys_run_nothing_on_the_mac() {
        let keys = UserKeys::default();
        assert_eq!(keys.command_for("shift-escape", false), None);
        assert_eq!(keys.command_for("ctrl-shift-l", false), None);
        assert_eq!(
            keys.command_for("shift-cmd-l", false),
            Some(Command::ViewLibrary)
        );
    }

    #[gpui::test]
    fn a_page_key_asked_mid_update_goes_to_the_page(cx: &mut TestAppContext) {
        let app = cx.to_async();
        let asked = || page_key_answer(Some(&app), || app.update(|_| true));
        assert!(!cx.update(|_| asked()), "ilo kept a key asked mid-update");
        assert!(asked(), "ilo didn't keep a key it takes");
    }

    fn found(typed: &str, rows: &[(&str, &str)]) -> Vec<bool> {
        let found = |&(name, keys): &(&str, &str)| {
            shortcut_found(
                typed,
                name,
                (!keys.is_empty()).then(|| keystroke_label(keys)).as_deref(),
            )
        };
        rows.iter().map(found).collect()
    }

    const ROWS: &[(&str, &str)] = &[
        ("New Tab", "cmd-t"),
        ("Restore Last Closed Tab", "shift-cmd-t"),
        ("Search Tabs", "shift-cmd-a"),
        ("Zoom Out", "cmd--"),
        ("Copy URL", "shift-cmd-c"),
        ("Open Task Manager", ""),
    ];

    #[test]
    fn shortcuts_search_finds_rows_by_their_names_words() {
        assert_eq!(found("", ROWS), [true; 6]);
        assert_eq!(found("tab", ROWS), [true, true, true, false, false, false]);
        assert_eq!(
            found("task", ROWS),
            [false, false, false, false, false, true]
        );
        assert_eq!(
            found("TAB new", ROWS),
            [true, false, false, false, false, false]
        );
        assert_eq!(
            found("clo", ROWS),
            [false, true, false, false, false, false]
        );
        assert_eq!(found("ab", ROWS), [false; 6]);
    }

    #[test]
    fn shortcuts_search_finds_rows_by_their_keys() {
        assert_eq!(
            found("cmd t", ROWS),
            [true, true, false, false, false, false]
        );
        assert_eq!(
            found("shift cmd t", ROWS),
            [false, true, false, false, false, false]
        );
        assert_eq!(
            found("⇧⌘A", ROWS),
            [false, false, true, false, false, false]
        );
        assert_eq!(
            found("Command+Shift+C", ROWS),
            [false, false, false, false, true, false]
        );
        assert_eq!(
            found("cmd -", ROWS),
            [false, false, false, true, false, false]
        );
        assert_eq!(
            found("shift", ROWS),
            [false, true, true, false, true, false]
        );
        assert_eq!(found("ctrl t", ROWS), [false; 6]);
        assert_eq!(found("cmd t a", ROWS), [false; 6]);
    }

    #[test]
    fn shortcuts_search_finds_keys_by_their_symbols_and_their_words() {
        let found = |typed, keys| shortcut_found(typed, "Row", Some(keys));
        assert!(found("shift cmd return", "⇧⌘↩"));
        assert!(found("shift ctrl enter", "Ctrl+Shift+↩"));
        assert!(found("ctrl esc", "Ctrl+Esc"));
        assert!(found("ctrl page down", "Ctrl+Page Down"));
        assert!(found("ctrl pagedown", "Ctrl+Page Down"));
        assert!(found("alt left", "Alt+←"));
        assert!(found("alt ←", "Alt+←"));
        assert!(!found("alt right", "Alt+←"));
        assert!(!found("ctrl page up", "Ctrl+Page Down"));
        let back = "Ctrl+[\nCtrl+←\nAlt+←";
        assert!(found("ctrl left", back));
        assert!(found("alt left", back));
        assert!(found("ctrl [", back));
        assert!(!found("ctrl right", back));
    }

    struct Root(FocusHandle);

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context(KEY_CONTEXT)
                .track_focus(&self.0)
                .size_full()
        }
    }

    #[gpui::test]
    fn escape_reaches_the_focused_ask_field_and_still_stops_the_page_elsewhere(
        cx: &mut TestAppContext,
    ) {
        use crate::shell::ask;
        use crate::text_input::TextInput;
        use gpui::Focusable;

        struct Panel(FocusHandle, gpui::Entity<TextInput>, usize);
        impl Render for Panel {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div()
                    .key_context(KEY_CONTEXT)
                    .track_focus(&self.0)
                    .size_full()
                    .child(
                        div()
                            .key_context(ask::KEY_CONTEXT)
                            .capture_key_down(cx.listener(|me, e: &gpui::KeyDownEvent, _, cx| {
                                if e.keystroke.key == "escape" {
                                    me.2 += 1;
                                    cx.stop_propagation();
                                }
                            }))
                            .child(self.1.clone()),
                    )
            }
        }

        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            crate::text_input::bind_keys(cx);
            cx.bind_keys(key_bindings(cx));
            cx.bind_keys([ask::escape_binding()]);
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |window, cx| {
                    cx.new(|cx| {
                        let input = cx.new(|cx| TextInput::new("", cx));
                        window.focus(&input.read(cx).focus_handle(cx), cx);
                        Panel(cx.focus_handle(), input, 0)
                    })
                })
            })
            .unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.simulate_keystrokes("escape cmd-t");
        assert_eq!(ran.take(), [Command::NewTab]);
        window
            .update(&mut cx, |panel, window, cx| {
                assert_eq!(panel.2, 1);
                window.focus(&panel.0, cx);
            })
            .unwrap();
        cx.simulate_keystrokes("escape");
        assert_eq!(ran.take(), [Command::Stop]);
    }

    #[gpui::test]
    fn window_and_new_tab_keys_reach_the_shell_from_a_focused_overlay_but_page_keys_dont(
        cx: &mut TestAppContext,
    ) {
        use crate::text_input::TextInput;
        use gpui::Focusable;

        struct Overlay(gpui::Entity<TextInput>);

        impl Render for Overlay {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .key_context(crate::shell::OVERLAY_KEY_CONTEXT)
                    .size_full()
                    .child(self.0.clone())
            }
        }

        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            crate::text_input::bind_keys(cx);
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let input = cx.new(|cx| TextInput::new("", cx));
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                    Overlay(input)
                })
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_keystrokes("shift-cmd-w");
        cx.simulate_keystrokes("cmd-n");
        cx.simulate_keystrokes("cmd-q");
        cx.simulate_keystrokes("cmd-t");
        cx.simulate_keystrokes("shift-cmd-e");
        cx.simulate_keystrokes("cmd-,");
        assert_eq!(
            ran.take(),
            [
                Command::CloseWindow,
                Command::NewWindow,
                Command::Quit,
                Command::NewTab,
                Command::NewTask,
                Command::Settings,
            ]
        );
        cx.simulate_keystrokes("shift-cmd-t");
        assert_eq!(ran.take(), [], "the page's keys stay with the field");
    }

    #[gpui::test]
    fn the_pane_keys_reach_the_shell_from_a_page_dialogs_window(cx: &mut TestAppContext) {
        struct Dialog(FocusHandle);

        impl Render for Dialog {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .key_context(crate::dialog::KEY_CONTEXT)
                    .track_focus(&self.0)
                    .size_full()
            }
        }

        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    Dialog(focus)
                })
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_keystrokes("ctrl-shift-2 ctrl-shift-[ ctrl-shift-] cmd-t cmd-l");
        assert_eq!(
            ran.take(),
            [
                Command::FocusPane(1),
                Command::PreviousPane,
                Command::NextPane
            ]
        );
        cx.simulate_keystrokes("ctrl-@ ctrl-} ctrl-!");
        assert_eq!(
            ran.take(),
            [
                Command::FocusPane(1),
                Command::NextPane,
                Command::FocusPane(0)
            ]
        );
        cx.update(|_, cx| {
            change_keys(cx, |user| {
                user.set(Command::NextPane, keys(&["ctrl-shift-k"]))
            })
        })
        .unwrap();
        cx.simulate_keystrokes("ctrl-shift-] ctrl-shift-k");
        assert_eq!(ran.take(), [Command::NextPane]);
    }

    #[gpui::test]
    fn off_the_mac_ctrl_alt_n_opens_little_ilo(cx: &mut TestAppContext) {
        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        let little = pressed_off_the_mac("alt-cmd-n");
        assert_eq!(little, pressed_off_the_mac("ctrl-cmd-n"));
        cx.update(|cx| {
            let context = KeyBindingContextPredicate::parse(KEY_CONTEXT)
                .ok()
                .map(Rc::new);
            let mut bindings = Vec::new();
            for (key, command) in UserKeys::default().bindings_on(true) {
                assert_ne!(
                    command,
                    Command::NewBlankWindow,
                    "{key} is bound off the Mac"
                );
                for key in pressed_off_the_mac(key) {
                    let run = Box::new(Run(command));
                    bindings
                        .extend(KeyBinding::load(&key, run, context.clone(), false, None, cx).ok());
                }
            }
            cx.bind_keys(bindings);
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    Root(focus)
                })
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_keystrokes(&little[0]);
        assert_eq!(ran.take(), [Command::NewLittleWindow]);
    }

    #[gpui::test]
    fn gpui_follows_a_change(cx: &mut TestAppContext) {
        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    Root(focus)
                })
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_keystrokes("cmd-l");
        assert_eq!(ran.take(), [Command::EditUrl]);
        cx.update(|_, cx| change_keys(cx, |user| user.set(Command::EditUrl, keys(&["cmd-k"]))))
            .unwrap();
        cx.simulate_keystrokes("cmd-l cmd-k");
        assert_eq!(ran.take(), [Command::EditUrl]);
        let shown = cx.update(|_, cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let binding = keymap.bindings_for_action(&Run(Command::EditUrl)).next();
            binding.map(|binding| {
                binding.keystrokes()[0]
                    .inner()
                    .unparse(OperatingSystem::Mac)
            })
        });
        assert_eq!(shown.as_deref(), Some("cmd-k"));
        cx.update(|_, cx| change_keys(cx, UserKeys::reset_all));
        cx.simulate_keystrokes("cmd-k cmd-l");
        assert_eq!(ran.take(), [Command::EditUrl]);
    }

    #[gpui::test]
    fn the_ui_follows_the_numbered_tabs_keys(cx: &mut TestAppContext) {
        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    Root(focus)
                })
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_keystrokes("cmd-1");
        assert_eq!(ran.take(), [Command::SelectTab(0)]);
        cx.update(|_, cx| {
            change_keys(cx, |user| {
                let space = user.set(Command::SelectSpace(0), keys(&["ctrl-1", "cmd-1"]));
                space.and(user.set(Command::SelectTab(1), vec![]))
            })
        })
        .unwrap();
        cx.simulate_keystrokes("cmd-1 cmd-2 ctrl-1");
        assert_eq!(
            ran.take(),
            [Command::SelectSpace(0), Command::SelectSpace(0)]
        );
        cx.update(|_, cx| change_keys(cx, UserKeys::reset_all));
        cx.simulate_keystrokes("cmd-1 cmd-2");
        assert_eq!(ran.take(), [Command::SelectTab(0), Command::SelectTab(1)]);
    }

    #[gpui::test]
    fn shifted_symbol_keys_from_the_ui_run_as_the_platform_hears_them(cx: &mut TestAppContext) {
        use crate::shell::drag::detents::shell_with;

        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let (shell, _) = shell_with(cx, &[], &[1, 2], Default::default());
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                let focus = shell.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                shell.clone()
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
        cx.run_until_parked();
        cx.simulate_keystrokes(
            "ctrl-shift-2 ctrl-@ ctrl-! ctrl-} ctrl-{ ctrl-+ ctrl-_ cmd-} cmd-{",
        );
        assert_eq!(
            ran.take(),
            [
                Command::FocusPane(1),
                Command::FocusPane(1),
                Command::FocusPane(0),
                Command::NextPane,
                Command::PreviousPane,
                Command::AddSplit,
                Command::CloseSplitPane,
                Command::NextTab,
                Command::PreviousTab,
            ]
        );
        let shown = cx.update(|_, cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let binding = keymap
                .bindings_for_action(&Run(Command::FocusPane(1)))
                .next();
            binding.map(|binding| {
                binding.keystrokes()[0]
                    .inner()
                    .unparse(OperatingSystem::Mac)
            })
        });
        assert_eq!(shown.as_deref(), Some("ctrl-shift-2"));

        let heard = |key: &gpui::Keystroke| (key.key.clone(), key.modifiers);
        let clashes = cx.update(|_, cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let bindings: Vec<_> = keymap.bindings().collect();
            let mut clashes = Vec::new();
            for (at, first) in bindings.iter().enumerate() {
                for second in &bindings[at + 1..] {
                    let same_keys = first.keystrokes().len() == second.keystrokes().len()
                        && (first.keystrokes().iter().zip(second.keystrokes()))
                            .all(|(a, b)| heard(a.inner()) == heard(b.inner()));
                    if same_keys
                        && first.predicate() == second.predicate()
                        && !first.action().partial_eq(second.action())
                    {
                        let key = first.keystrokes()[0].inner().unparse(OperatingSystem::Mac);
                        let named =
                            |action: &dyn gpui::Action| match action.as_any().downcast_ref::<Run>()
                            {
                                Some(run) => format!("{:?}", run.0),
                                None => action.name().to_string(),
                            };
                        let (first, second) = (named(first.action()), named(second.action()));
                        clashes.push(format!("{key}: {first} and {second}"));
                    }
                }
            }
            clashes
        });
        assert_eq!(clashes, Vec::<String>::new());
        let mut pressed: Vec<(gpui::Keystroke, Command)> = Vec::new();
        for &(key, command, _) in SHORTCUTS {
            if !applies(key, true) {
                continue;
            }
            let keys = pressed_off_the_mac(key);
            let unshifted: Vec<String> = keys.iter().filter_map(|key| without_shift(key)).collect();
            for key in keys.into_iter().chain(unshifted) {
                let key = gpui::Keystroke::parse_with_os(&key, OperatingSystem::Linux).unwrap();
                pressed.push((key, command));
            }
        }
        for (at, (key, command)) in pressed.iter().enumerate() {
            for (other, other_command) in &pressed[at + 1..] {
                assert!(
                    heard(key) != heard(other) || command == other_command,
                    "off the Mac, {} runs both {command:?} and {other_command:?}",
                    key.unparse(OperatingSystem::Linux)
                );
            }
        }
    }

    #[gpui::test]
    fn ctrl_d_deletes_forward_in_a_field_and_toggles_developer_mode_elsewhere(
        cx: &mut TestAppContext,
    ) {
        use gpui::Focusable;

        use crate::text_input::TextInput;

        struct Field(FocusHandle, gpui::Entity<TextInput>);

        impl Render for Field {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .key_context(KEY_CONTEXT)
                    .track_focus(&self.0)
                    .size_full()
                    .child(self.1.clone())
            }
        }

        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            crate::text_input::bind_keys(cx);
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let input = cx.new(|cx| TextInput::new("", cx));
                    input.update(cx, |input, cx| input.set_text("ab".into(), 1, window, cx));
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                    Field(cx.focus_handle(), input)
                })
            })
        });
        let window = window.unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.simulate_keystrokes("ctrl-d");
        let field = window
            .update(&mut cx, |field, _, _| field.1.clone())
            .unwrap();
        assert_eq!(
            field.read_with(&cx, |input, _| input.text().to_string()),
            "a"
        );
        assert_eq!(ran.take(), []);

        window
            .update(&mut cx, |field, window, cx| window.focus(&field.0, cx))
            .unwrap();
        cx.simulate_keystrokes("ctrl-d");
        assert_eq!(ran.take(), [Command::ToggleDeveloperMode]);
    }

    fn keys(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|key| key.to_string()).collect()
    }

    #[test]
    fn command_keys_on_a_layout_that_isnt_latin_are_the_latin_layouts() {
        use crate::bc::{BC_MODIFIER_CONTROL, BC_MODIFIER_META, BC_MODIFIER_SHIFT};
        let ran = |key, latin, reserved| {
            DEFAULTS.command_for(&page_keystroke(key, latin, BC_MODIFIER_META), reserved)
        };
        assert_eq!(ran("א", "t", true), Some(Command::NewTab));
        assert_eq!(ran("'", "w", true), Some(Command::CloseTab));
        assert_eq!(ran("/", "q", true), Some(Command::Quit));
        assert_eq!(ran("ل", "l", false), Some(Command::EditUrl));
        assert_eq!(ran("ֆ", "f", false), Some(Command::Find));
        let shifted = BC_MODIFIER_META | BC_MODIFIER_SHIFT;
        assert_eq!(
            page_keystroke("ט", "T", shifted),
            page_keystroke("T", "", shifted)
        );
        assert_eq!(page_keystroke("a", "", BC_MODIFIER_META), "cmd-a");
        assert_eq!(
            page_keystroke("ArrowLeft", "", BC_MODIFIER_META),
            "cmd-left"
        );
        assert_eq!(page_keystroke("א", "t", BC_MODIFIER_CONTROL), "ctrl-א");
    }

    #[test]
    fn zoom_keys_reach_their_commands_from_the_page_and_the_window() {
        use crate::bc::{BC_MODIFIER_META, BC_MODIFIER_SHIFT};
        let shifted = BC_MODIFIER_META | BC_MODIFIER_SHIFT;
        let page = |key, latin, modifiers| {
            DEFAULTS.command_for(&page_keystroke(key, latin, modifiers), false)
        };
        assert_eq!(page("=", "=", BC_MODIFIER_META), Some(Command::ZoomIn));
        assert_eq!(page("+", "+", shifted), Some(Command::ZoomIn));
        assert_eq!(page("+", "=", shifted), Some(Command::ZoomIn));
        assert_eq!(page("-", "-", BC_MODIFIER_META), Some(Command::ZoomOut));
        assert_eq!(page("0", "0", BC_MODIFIER_META), Some(Command::ActualSize));
        let window = |key: &str| {
            let keystroke = Keystroke::parse_with_os(key, OperatingSystem::Mac).unwrap();
            let mut keys = (DEFAULTS.bindings().into_iter())
                .filter(|&(each, _)| {
                    Keystroke::parse_with_os(each, OperatingSystem::Mac).is_ok_and(|each| {
                        each.key == keystroke.key && each.modifiers == keystroke.modifiers
                    })
                })
                .map(|(_, command)| command)
                .collect::<Vec<_>>();
            keys.dedup();
            keys
        };
        assert_eq!(window("cmd-="), [Command::ZoomIn]);
        assert_eq!(window("cmd-+"), [Command::ZoomIn]);
        assert_eq!(window("cmd--"), [Command::ZoomOut]);
        assert_eq!(window("cmd-0"), [Command::ActualSize]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_menu_uses_the_shifted_symbol_for_capture_and_leaves_command_two_for_tabs() {
        let bindings = DEFAULTS.bindings();
        let first = bindings
            .iter()
            .find(|(_, command)| *command == Command::CapturePortion);
        assert_eq!(first.unwrap().0, "cmd-@");
        assert_eq!(
            DEFAULTS.command_for("cmd-2", false),
            Some(Command::SelectTab(1))
        );
        assert_eq!(
            DEFAULTS.command_for("shift-cmd-2", false),
            Some(Command::CapturePortion)
        );
        assert_eq!(DEFAULTS.keys(Command::CapturePortion)[0], "shift-cmd-2");
    }

    #[test]
    fn next_and_previous_tab_keys_run_before_the_page_however_the_shift_arrives() {
        use crate::bc::{BC_MODIFIER_META, BC_MODIFIER_SHIFT};
        let shifted = BC_MODIFIER_META | BC_MODIFIER_SHIFT;
        let page = |key, latin| DEFAULTS.command_for(&page_keystroke(key, latin, shifted), true);
        for (key, latin) in [("]", "]"), ("}", "}"), ("}", "]"), ("]", ""), ("}", "")] {
            assert_eq!(page(key, latin), Some(Command::NextTab), "{key} {latin}");
        }
        for (key, latin) in [("[", "["), ("{", "{"), ("{", "["), ("[", ""), ("{", "")] {
            assert_eq!(
                page(key, latin),
                Some(Command::PreviousTab),
                "{key} {latin}"
            );
        }
        assert_eq!(DEFAULTS.command_for("shift-cmd-]", false), None);
    }

    #[test]
    fn ctrl_keys_on_a_layout_that_isnt_latin_are_the_us_layouts_off_the_mac() {
        use crate::bc::{BC_MODIFIER_ALT, BC_MODIFIER_CONTROL, BC_MODIFIER_SHIFT};
        let pressed = |key, latin, modifiers| {
            written_off_the_mac(&pressed_in_page(key, latin, modifiers, true))
        };
        let ran = |key, latin, reserved| {
            DEFAULTS.command_for(&pressed(key, latin, BC_MODIFIER_CONTROL), reserved)
        };
        assert_eq!(ran("е", "t", true), Some(Command::NewTab));
        assert_eq!(ran("'", "w", true), Some(Command::CloseTab));
        assert_eq!(ran("ل", "l", false), Some(Command::EditUrl));
        assert_eq!(ran("ֆ", "f", false), Some(Command::Find));
        assert_eq!(ran("ת", ",", false), ran(",", "", false));
        let shifted = BC_MODIFIER_CONTROL | BC_MODIFIER_SHIFT;
        assert_eq!(pressed("Е", "T", shifted), pressed("T", "", shifted));
        assert_eq!(pressed("е", "t", BC_MODIFIER_ALT), "ctrl-е");
        assert_eq!(
            pressed_in_page("е", "t", crate::bc::BC_MODIFIER_META, true),
            "cmd-е"
        );
    }

    #[test]
    fn ctrl_is_cmd_and_alt_is_ctrl_off_the_mac() {
        let pressed = |key| pressed_off_the_mac(key);
        assert_eq!(pressed("cmd-t"), ["ctrl-t"]);
        assert_eq!(pressed("ctrl-2"), ["alt-2"]);
        assert_eq!(pressed("ctrl-shift-="), ["alt-shift-="]);
        assert_eq!(pressed("alt-cmd-down"), ["ctrl-alt-down"]);
        assert_eq!(pressed("ctrl-tab"), ["ctrl-tab"]);
        assert_eq!(pressed("cmd-left"), ["ctrl-left", "alt-left"]);
        assert!(pressed("ctrl-left").is_empty() && pressed("ctrl-alt-k").is_empty());
        assert_eq!(written_off_the_mac("ctrl-t"), "cmd-t");
        assert_eq!(written_off_the_mac("alt-2"), "ctrl-2");
        assert_eq!(written_off_the_mac("ctrl-alt-shift-c"), "alt-shift-cmd-c");
        assert_eq!(written_off_the_mac("ctrl-alt-f"), "alt-cmd-f");
        assert_eq!(pressed("alt-cmd-f"), ["ctrl-alt-f"]);
        assert_eq!(written_off_the_mac("ctrl-shift-tab"), "ctrl-shift-tab");
        assert_eq!(written_off_the_mac("alt-left"), "cmd-left");
        assert_eq!(written_off_the_mac("cmd-t"), "super-t");
    }

    #[test]
    fn the_shortcuts_keep_their_keys_off_the_mac() {
        let mut taken: Vec<(String, Command)> = Vec::new();
        for &(key, command, _) in SHORTCUTS {
            if MAC_ONLY.contains(&key) {
                continue;
            }
            let pressed = pressed_off_the_mac(key);
            let alt = key.replacen("ctrl-", "alt-", 1);
            if !key.contains("cmd-") && CHROME_KEYS.iter().any(|&(chrome, _)| chrome == alt) {
                assert!(pressed.is_empty(), "{key} takes Chrome's key");
                continue;
            }
            assert_eq!(
                pressed
                    .first()
                    .map(|first| written_off_the_mac(first))
                    .as_deref(),
                Some(key)
            );
            for each in pressed {
                match taken.iter().find(|(other, _)| *other == each) {
                    Some(&(_, other)) => assert_eq!(other, command, "{each}"),
                    None => taken.push((each, command)),
                }
            }
        }
    }

    #[test]
    fn a_rebound_key_runs_its_command_and_the_old_one_nothing() {
        let mut user = UserKeys::default();
        assert_eq!(user.set(Command::EditUrl, keys(&["cmd-k"])), Ok(vec![]));
        assert_eq!(user.command_for("cmd-k", false), Some(Command::EditUrl));
        assert_eq!(user.command_for("cmd-l", false), None);
        assert_eq!(user.label(Command::EditUrl).as_deref(), Some("⌘K"));
        assert_eq!(user.set(Command::EditUrl, vec![]), Ok(vec![]));
        assert_eq!(user.command_for("cmd-k", false), None);
        assert_eq!(user.label(Command::EditUrl), None);
    }

    #[test]
    fn each_of_a_commands_keys_is_shown_and_changed_alone() {
        let mut user = UserKeys::default();
        assert_eq!(user.shown_keys(Command::Back), [["cmd-["], ["cmd-left"]]);
        assert_eq!(user.command_for("ctrl-cmd-j", false), None);
        assert_eq!(
            user.set_key(Command::Back, 0, keys(&["ctrl-cmd-j"])),
            Ok(vec![])
        );
        assert_eq!(
            user.shown_keys(Command::Back),
            [["ctrl-cmd-j"], ["cmd-left"]]
        );
        assert_eq!(user.command_for("cmd-left", false), Some(Command::Back));
        assert_eq!(user.command_for("cmd-[", false), None);
        assert_eq!(user.set_key(Command::Back, 1, vec![]), Ok(vec![]));
        assert_eq!(user.shown_keys(Command::Back), [["ctrl-cmd-j"]]);
        assert_eq!(user.command_for("cmd-left", false), None);
        user.set(Command::EditUrl, vec![]).unwrap();
        assert!(user.shown_keys(Command::EditUrl).is_empty());
        assert_eq!(
            user.set_key(Command::EditUrl, 0, keys(&["cmd-k"])),
            Ok(vec![])
        );
        assert_eq!(user.shown_keys(Command::EditUrl), [["cmd-k"]]);
        assert_eq!(
            user.set_key(Command::Back, 1, keys(&["cmd-k"])),
            Ok(vec![Command::EditUrl])
        );
        assert_eq!(user.shown_keys(Command::Back), [["ctrl-cmd-j"], ["cmd-k"]]);
        assert!(user.shown_keys(Command::EditUrl).is_empty());
    }

    #[test]
    fn a_removed_key_comes_back_with_the_commands_defaults() {
        let mut user = UserKeys::default();
        assert!(!user.changed(Command::Back));
        assert_eq!(user.set_key(Command::Back, 1, vec![]), Ok(vec![]));
        assert_eq!(user.shown_keys(Command::Back), [["cmd-["]]);
        assert!(user.changed(Command::Back));
        assert_eq!(user.reset(Command::Back), Ok(vec![]));
        assert_eq!(user.shown_keys(Command::Back), [["cmd-["], ["cmd-left"]]);
        assert!(!user.changed(Command::Back));
        user.set_key(Command::Back, 1, vec![]).unwrap();
        user.reset_all();
        assert_eq!(user.shown_keys(Command::Back), [["cmd-["], ["cmd-left"]]);
    }

    #[test]
    fn one_press_written_two_ways_is_one_chip() {
        let mut user = UserKeys::default();
        assert_eq!(user.command_for("ctrl-alt-#", false), None);
        let pair = keys(&["ctrl-alt-shift-#", "ctrl-alt-#"]);
        assert_eq!(user.set(Command::EditUrl, pair), Ok(vec![]));
        assert_eq!(
            user.shown_keys(Command::EditUrl),
            [["ctrl-alt-shift-#", "ctrl-alt-#"]]
        );
        assert_eq!(
            user.set_key(Command::EditUrl, 0, keys(&["cmd-k"])),
            Ok(vec![])
        );
        assert_eq!(user.shown_keys(Command::EditUrl), [["cmd-k"]]);
        assert_eq!(
            user.shown_keys(Command::FocusPane(1)),
            [["ctrl-shift-2", "ctrl-shift-@"]]
        );
        assert_eq!(
            user.shown_keys(Command::NextPane),
            [["ctrl-shift-]", "ctrl-shift-}"]]
        );
        assert_eq!(
            user.shown_keys(Command::ZoomIn),
            [vec!["cmd-+", "shift-cmd-=", "shift-cmd-+"], vec!["cmd-="]]
        );
        assert_eq!(
            user.shown_keys(Command::CloseSplitPane),
            [["ctrl-shift--", "ctrl-shift-_"]]
        );
        assert!(
            !one_press("cmd-2", "cmd-@"),
            "a digit's symbol needs its shift"
        );
        assert!(!one_press("ctrl-shift-2", "shift-cmd-@"));
    }

    #[test]
    fn f10_focuses_the_menu_off_the_mac_alone() {
        let keys = UserKeys::default();
        assert!(
            keys.bindings_on(true)
                .contains(&("f10", Command::FocusMenu))
        );
        let on_the_mac = keys.bindings_on(false);
        let f10 = (on_the_mac.iter())
            .filter(|&&(key, command)| key == "f10" || command == Command::FocusMenu);
        assert_eq!(f10.count(), 0);
        assert!(!reserved(Command::FocusMenu));
    }

    #[test]
    fn ctrl_f4_closes_the_tab_before_the_page_off_the_mac() {
        let keys = UserKeys::default();
        assert!(reserved(Command::CloseTab));
        assert_eq!(keys.command_for("cmd-w", true), Some(Command::CloseTab));
        assert!(pressed_off_the_mac("cmd-w").contains(&"ctrl-f4".to_string()));
        assert!(chrome_twins_on("cmd-w", false).is_empty());
    }

    #[test]
    fn f6_focuses_the_sidebar_and_shift_f10_is_left_to_the_context_menu() {
        let keys = UserKeys::default();
        for off_the_mac in [true, false] {
            let bound = keys.bindings_on(off_the_mac);
            assert!(bound.contains(&("f6", Command::FocusSidebar)));
            assert!(bound.iter().all(|&(key, _)| key != "shift-f10"));
            assert!(bound.iter().all(|&(key, _)| key != "shift-f6"));
        }
        assert_eq!(
            keys.bindings_on(true)
                .iter()
                .filter(|&&(key, _)| key == "f10")
                .count(),
            1
        );
    }

    #[test]
    fn chromes_alt_keys_follow_ours_off_the_mac() {
        assert_eq!(chrome_twins_on("cmd-left", true), ["alt-left"]);
        assert_eq!(chrome_twins_on("cmd-right", true), ["alt-right"]);
        assert!(chrome_twins_on("cmd-[", true).is_empty());
        assert!(chrome_twins_on("cmd-left", false).is_empty());
        assert_eq!(chrome_twins_on("cmd-w", true), ["ctrl-f4"]);
        assert_eq!(pressed_off_the_mac("cmd-w"), ["ctrl-w", "ctrl-f4"]);
        assert!(chrome_twins_on("cmd-w", false).is_empty());
        assert_eq!(
            super::super::commands::pressed_label_on("alt-left", true),
            "Alt+←"
        );
    }

    #[test]
    fn a_shortcut_is_a_chip_for_each_key() {
        let mut user = UserKeys::default();
        assert_eq!(user.chips(Command::ViewLibrary), ["⇧", "⌘", "L"]);
        assert_eq!(user.chips(Command::Back), ["⌘", "["]);
        assert_eq!(user.chips(Command::Stop), ["⌘", "."]);
        user.set(Command::ViewLibrary, keys(&["ctrl-alt-space"]))
            .unwrap();
        assert_eq!(user.chips(Command::ViewLibrary), ["⌃", "⌥", "Space"]);
        user.set(Command::ViewLibrary, vec![]).unwrap();
        assert!(user.chips(Command::ViewLibrary).is_empty());
    }

    #[test]
    fn keys_after_a_shortcut_that_opens_a_field_wait_for_it() {
        let mut user = UserKeys::default();
        assert!(user.holds_keys("cmd-l") && user.holds_keys("cmd-f") && user.holds_keys("ctrl-+"));
        assert!(!user.holds_keys("cmd-t") && !user.holds_keys("cmd-r") && !user.holds_keys("a"));
        user.set(Command::Find, keys(&["cmd-k"])).unwrap();
        assert!(user.holds_keys("cmd-k") && !user.holds_keys("cmd-f"));
    }

    #[test]
    fn sidebar_toggles_before_the_page_even_when_rebound() {
        let mut user = UserKeys::default();
        assert_eq!(
            user.command_for("cmd-s", true),
            Some(Command::ToggleSidebar)
        );
        assert_eq!(user.command_for("cmd-s", false), None);
        assert_eq!(
            user.command_for("shift-cmd-s", false),
            Some(Command::SavePage)
        );

        user.set(Command::ToggleSidebar, keys(&["cmd-k"])).unwrap();
        assert_eq!(user.command_for("cmd-s", true), None);
        assert_eq!(
            user.command_for("cmd-k", true),
            Some(Command::ToggleSidebar)
        );
        assert_eq!(user.command_for("cmd-k", false), None);
    }

    #[test]
    fn reserved_stays_reserved_on_its_new_key() {
        let mut user = UserKeys::default();
        user.set(Command::NewTab, keys(&["ctrl-cmd-t"])).unwrap();
        assert_eq!(user.command_for("ctrl-cmd-t", true), Some(Command::NewTab));
        assert_eq!(user.command_for("ctrl-cmd-t", false), None);
        assert_eq!(user.command_for("cmd-t", true), None);
        assert_eq!(user.command_for("cmd-t", false), None);
    }

    #[test]
    fn a_spaces_keys_change_by_its_number() {
        let mut user = UserKeys::default();
        assert_eq!(
            user.set(Command::SelectSpace(1), keys(&["alt-cmd-2"])),
            Ok(vec![])
        );
        assert_eq!(
            user.command_for("alt-cmd-2", false),
            Some(Command::SelectSpace(1))
        );
        assert_eq!(user.command_for("ctrl-2", false), None);
        assert_eq!(user.keys(Command::SelectSpace(0)), ["ctrl-1"]);
        assert_eq!(
            user.set(Command::SelectSpace(0), keys(&["ctrl-3"])),
            Ok(vec![Command::SelectSpace(2)])
        );
        assert!(user.keys(Command::SelectSpace(2)).is_empty());
        let saved = user.to_text();
        assert!(saved.contains("select-space-2 alt-cmd-2\n"), "{saved}");
        assert_eq!(UserKeys::parse(&saved), user);
    }

    #[test]
    fn a_taken_key_moves_unless_it_is_reserved() {
        let mut user = UserKeys::default();
        assert_eq!(
            user.set(Command::EditUrl, keys(&["shift-cmd-k"])),
            Ok(vec![Command::Clear])
        );
        assert_eq!(
            user.command_for("shift-cmd-k", false),
            Some(Command::EditUrl)
        );
        assert!(user.keys(Command::Clear).is_empty());
        user.set(Command::Find, keys(&["cmd-["])).unwrap();
        assert_eq!(user.keys(Command::Back), ["cmd-left"]);
        let before = user.clone();
        let taken = |command| Err(Refused::Taken(Holder::Command(command)));
        assert_eq!(
            user.set(Command::EditUrl, keys(&["cmd-t"])),
            taken(Command::NewTab)
        );
        assert_eq!(
            user.set(Command::EditUrl, keys(&["cmd-q"])),
            taken(Command::Quit)
        );
        let system = Err(Refused::Taken(Holder::System("Copy")));
        assert_eq!(user.set(Command::EditUrl, keys(&["cmd-c"])), system);
        assert_eq!(
            user.set(Command::Quit, keys(&["cmd-k"])),
            taken(Command::Quit)
        );
        assert_eq!(user, before);
    }

    #[test]
    fn a_numbered_tab_can_lose_its_key_or_take_another() {
        let mut user = UserKeys::default();
        assert_eq!(user.set(Command::SelectTab(1), vec![]), Ok(vec![]));
        assert!(user.keys(Command::SelectTab(1)).is_empty());
        assert_eq!(user.command_for("cmd-2", false), None);
        assert_eq!(
            user.command_for("cmd-3", false),
            Some(Command::SelectTab(2))
        );
        let alt = keys(&["alt-cmd-3"]);
        assert_eq!(user.set(Command::SelectTab(2), alt), Ok(vec![]));
        assert_eq!(user.command_for("cmd-3", false), None);
        assert_eq!(
            user.command_for("alt-cmd-3", false),
            Some(Command::SelectTab(2))
        );
        let bindings = user.bindings();
        assert!(!(bindings.iter()).any(|&(key, _)| key == "cmd-2" || key == "cmd-3"));
        assert!(bindings.contains(&("alt-cmd-3", Command::SelectTab(2))));
        let saved = user.to_text();
        assert!(saved.contains("select-tab-2\n"), "{saved}");
        assert!(saved.contains("select-tab-3 alt-cmd-3\n"), "{saved}");
        assert_eq!(UserKeys::parse(&saved), user);
        assert_eq!(user.reset(Command::SelectTab(1)), Ok(vec![]));
        assert_eq!(
            user.command_for("cmd-2", false),
            Some(Command::SelectTab(1))
        );
    }

    #[test]
    fn cmd_numbers_can_go_to_the_spaces() {
        let mut user = UserKeys::default();
        for space in 0..9 {
            let number = space + 1;
            let given = keys(&[&format!("ctrl-{number}"), &format!("cmd-{number}")]);
            let lost = match space {
                8 => Command::SelectLastTab,
                tab => Command::SelectTab(tab),
            };
            assert_eq!(user.set(Command::SelectSpace(space), given), Ok(vec![lost]));
            assert!(user.keys(lost).is_empty());
        }
        for (key, space) in [("cmd-1", 0), ("ctrl-1", 0), ("cmd-8", 7), ("cmd-9", 8)] {
            assert_eq!(
                user.command_for(key, false),
                Some(Command::SelectSpace(space))
            );
        }
        assert_eq!(UserKeys::parse(&user.to_text()), user);
        assert_eq!(
            user.reset(Command::SelectTab(0)),
            Ok(vec![Command::SelectSpace(0)])
        );
        assert_eq!(user.keys(Command::SelectSpace(0)), ["ctrl-1"]);
        assert_eq!(
            user.command_for("cmd-1", false),
            Some(Command::SelectTab(0))
        );
    }

    #[test]
    fn reset_restores_the_defaults() {
        let mut user = UserKeys::default();
        user.set(Command::EditUrl, keys(&["shift-cmd-k"])).unwrap();
        assert_eq!(user.reset(Command::Clear), Ok(vec![Command::EditUrl]));
        assert_eq!(user.command_for("shift-cmd-k", false), Some(Command::Clear));
        assert!(user.is_set(Command::EditUrl) && !user.is_set(Command::Clear));
        user.set(Command::NewTab, keys(&["ctrl-cmd-t"])).unwrap();
        user.reset_all();
        assert_eq!(user, UserKeys::default());
        assert_eq!(user.command_for("cmd-t", true), Some(Command::NewTab));
    }

    #[test]
    fn saved_keys_read_back() {
        let mut user = UserKeys::default();
        user.set(Command::EditUrl, keys(&["cmd-k"])).unwrap();
        user.set(Command::ToggleSidebar, vec![]).unwrap();
        user.set(Command::NewFolder, keys(&["alt-cmd-o"])).unwrap();
        assert_eq!(UserKeys::parse(&user.to_text()), user);
        user.set_favorites_numbered(false);
        assert_eq!(UserKeys::parse(&user.to_text()), user);
        user.set_last_tab_ninth(true);
        assert_eq!(UserKeys::parse(&user.to_text()), user);
        assert_eq!(
            UserKeys::parse("quit cmd-k\nnothing cmd-j\n"),
            UserKeys::default()
        );
    }

    #[test]
    fn prefer_ilo_runs_a_shortcut_before_the_page() {
        let mut user = UserKeys::default();
        assert_eq!(user.command_for("cmd-f", false), Some(Command::Find));
        user.set_prefers_ilo(Command::Find, true);
        assert_eq!(user.command_for("cmd-f", true), Some(Command::Find));
        assert_eq!(user.command_for("cmd-f", false), None);
        assert!(user.prefers_ilo(Command::Find) && user.changed(Command::Find));
        assert_eq!(UserKeys::parse(&user.to_text()), user);
        assert_eq!(user.to_text(), "prefer-ilo find\n");
        user.set(Command::Find, keys(&["ctrl-cmd-y"])).unwrap();
        assert_eq!(user.command_for("ctrl-cmd-y", true), Some(Command::Find));
        assert_eq!(UserKeys::parse(&user.to_text()), user);
        user.reset(Command::Find).unwrap();
        assert_eq!(user.command_for("cmd-f", false), Some(Command::Find));
        assert!(!user.changed(Command::Find));
        user.set_prefers_ilo(Command::Find, true);
        user.reset_all();
        assert!(!user.prefers_ilo(Command::Find));

        assert!(!UserKeys::can_prefer(Command::NewTab) && !UserKeys::can_prefer(Command::Quit));
        user.set_prefers_ilo(Command::NewTab, true);
        assert!(!user.prefers_ilo(Command::NewTab) && user.before_page(Command::NewTab));
        assert_eq!(
            UserKeys::parse("prefer-ilo new-tab\nprefer-ilo quit\n"),
            UserKeys::default()
        );
    }

    #[test]
    fn a_second_press_of_a_kept_shortcut_runs_ilos() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut second = SecondPress::default();
        assert!(!second.press(1, "cmd-f", true, false, at(0)));
        assert!(
            !second.press(1, "cmd-f", true, true, at(200)),
            "a repeat was a press"
        );
        assert!(second.press(1, "cmd-f", true, false, at(400)));
        assert!(
            !second.press(1, "cmd-f", true, false, at(600)),
            "a third press ran it again"
        );
        assert!(
            !second.press(1, "cmd-f", true, false, at(1700)),
            "1.1 s apart ran it"
        );
        assert!(
            !second.press(2, "cmd-f", true, false, at(1800)),
            "another tab's ran it"
        );
        assert!(!second.press(2, "a", false, false, at(1900)));
        assert!(
            !second.press(2, "cmd-f", true, false, at(2000)),
            "a key between didn't count"
        );
        second.declined("cmd-f");
        assert!(
            !second.press(2, "cmd-f", true, false, at(2100)),
            "a declined press counted"
        );
        assert!(second.press(2, "cmd-f", true, false, at(2200)));
    }

    #[test]
    fn favorites_are_numbered_by_default() {
        let mut user = UserKeys::default();
        assert!(user.favorites_numbered() && !user.last_tab_ninth());
        assert_eq!(user.to_text(), "");
        user.set_favorites_numbered(false);
        user.set_last_tab_ninth(true);
        assert!(!user.favorites_numbered() && user.last_tab_ninth());
        user.reset_all();
        assert!(user.favorites_numbered() && !user.last_tab_ninth());
    }

    #[test]
    fn recorded_keys_are_written_as_the_shortcuts_are() {
        let keystroke = |control, shift, platform, key: &str| Keystroke {
            modifiers: Modifiers {
                control,
                shift,
                platform,
                ..Default::default()
            },
            key: key.into(),
            key_char: None,
        };
        assert_eq!(
            recorded(&keystroke(true, false, true, "t")),
            Ok(keys(&["ctrl-cmd-t"]))
        );
        assert_eq!(
            recorded(&keystroke(false, true, true, "k")),
            Ok(keys(&["shift-cmd-k"]))
        );
        let plus = recorded(&keystroke(false, false, true, "+"));
        assert_eq!(plus, Ok(keys(&["cmd-+", "shift-cmd-+"])));
        assert_eq!(
            recorded(&keystroke(false, false, false, "f5")),
            Ok(keys(&["f5"]))
        );
        assert_eq!(
            recorded(&keystroke(false, true, false, "k")),
            Err(Refused::Plain)
        );
    }

    fn run_by(heard: &Keystroke, off_the_mac: bool) -> Vec<Command> {
        let os = match off_the_mac {
            true => OperatingSystem::Linux,
            false => OperatingSystem::Mac,
        };
        let same = |key: &str| {
            Keystroke::parse_with_os(key, os)
                .is_ok_and(|key| (&key.key, key.modifiers) == (&heard.key, heard.modifiers))
        };
        (SHORTCUTS.iter())
            .filter(|&&(key, _, _)| applies(key, off_the_mac))
            .filter(|&&(key, _, _)| match off_the_mac {
                true => pressed_off_the_mac(key).iter().any(|key| same(key)),
                false => same(key),
            })
            .map(|&(_, command, _)| command)
            .collect()
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_digit_keys_with_control_and_shift_are_heard_by_their_place() {
        const TWO: u16 = 0x13;
        const A: u16 = 0x00;
        let heard = |code, control, shift, unshifted: &str, shifted: &str| {
            let (key, shift) = gpui_macos::layout_key(
                code,
                control,
                shift,
                unshifted.into(),
                shifted.into(),
                Some(&[]),
            );
            let modifiers = Modifiers {
                control,
                shift,
                ..Default::default()
            };
            Keystroke {
                modifiers,
                key,
                key_char: None,
            }
        };
        for (layout, shifted) in [("US", "@"), ("Danish", "\""), ("German", "\"")] {
            let pane_2 = heard(TWO, true, true, "2", shifted);
            assert_eq!(
                pane_2.unparse(OperatingSystem::Mac),
                "ctrl-shift-2",
                "{layout}"
            );
            assert_eq!(run_by(&pane_2, false), [Command::FocusPane(1)], "{layout}");
            let typed = heard(TWO, false, true, "2", shifted);
            assert_eq!(
                (typed.key.as_str(), typed.modifiers.shift),
                (shifted, false)
            );
            assert_eq!(heard(TWO, true, false, "2", shifted).key, "2");
        }
        assert_eq!(
            heard(A, true, true, "a", "A").unparse(OperatingSystem::Mac),
            "ctrl-shift-a"
        );
        assert_eq!(
            heard(A, false, true, "a", "A").unparse(OperatingSystem::Mac),
            "shift-a"
        );
        assert_eq!(heard(A, false, false, "a", "A").key, "a");
        assert_eq!(heard(TWO, false, true, "2", "\"").key, "\"");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_digit_keys_with_alt_or_ctrl_and_shift_are_heard_by_their_place() {
        use xkbcommon::xkb;
        const SHIFT: u32 = 50;
        const CTRL: u32 = 37;
        const ALT: u32 = 64;
        const TWO: u32 = 11;
        const A: u32 = 38;
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let heard = |layout: &str, held: &[u32], key: u32| {
            let keymap = xkb::Keymap::new_from_names(
                &context,
                "evdev",
                "pc105",
                layout,
                "",
                None,
                xkb::COMPILE_NO_FLAGS,
            )
            .unwrap_or_else(|| panic!("xkb has no {layout} layout"));
            let mut state = xkb::State::new(&keymap);
            for &code in held {
                state.update_key(xkb::Keycode::new(code), xkb::KeyDirection::Down);
            }
            let modifiers = Modifiers {
                shift: held.contains(&SHIFT),
                control: held.contains(&CTRL),
                alt: held.contains(&ALT),
                ..Default::default()
            };
            gpui_linux::keystroke_from_xkb(&state, modifiers, xkb::Keycode::new(key))
        };
        let unparse = |key: Keystroke| key.unparse(OperatingSystem::Linux);
        for (layout, shifted) in [("us", "@"), ("dk", "\""), ("de", "\""), ("jp", "\"")] {
            let pane_2 = heard(layout, &[ALT, SHIFT], TWO);
            assert_eq!(run_by(&pane_2, true), [Command::FocusPane(1)], "{layout}");
            assert_eq!(unparse(pane_2), "alt-shift-2", "{layout}");
            let with_ctrl = heard(layout, &[CTRL, SHIFT], TWO);
            assert_eq!(unparse(with_ctrl), "ctrl-shift-2", "{layout}");
            let typed = heard(layout, &[SHIFT], TWO);
            assert_eq!(
                (typed.key.as_str(), typed.modifiers.shift),
                (shifted, false)
            );
            assert_eq!(unparse(heard(layout, &[ALT], TWO)), "alt-2", "{layout}");
            assert_eq!(unparse(heard(layout, &[ALT, SHIFT], A)), "alt-shift-a");
            assert_eq!(unparse(heard(layout, &[SHIFT], A)), "shift-a", "{layout}");
            assert_eq!(unparse(heard(layout, &[], A)), "a", "{layout}");
        }
    }

    struct SplitLayout {
        name: &'static str,
        base: Vec<(char, char)>,
        runs_on: [Option<char>; 3],
    }

    fn split_layouts() -> Vec<SplitLayout> {
        let text = include_str!("../../../core/split_keys_layouts.txt");
        let lines = text
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty());
        lines
            .map(|line| {
                let words: Vec<&'static str> = line.split_whitespace().collect();
                let (base, runs_on) = words[1..].split_at(words.len() - 4);
                let base = base.iter().map(|pair| {
                    let mut chars = pair.chars();
                    let place = chars.next().unwrap();
                    assert_eq!(chars.next(), Some('='), "{line}");
                    (place, chars.next().unwrap())
                });
                let runs_on = runs_on.iter().map(|&place| match place {
                    "none" => None,
                    place => place.chars().next(),
                });
                SplitLayout {
                    name: words[0],
                    base: base.collect(),
                    runs_on: runs_on.collect::<Vec<_>>().try_into().unwrap(),
                }
            })
            .collect()
    }

    const SPLIT_COMMANDS: [Command; 3] = [
        Command::PreviousPane,
        Command::NextPane,
        Command::CloseSplitPane,
    ];

    fn split_commands_run_by(heard: &Keystroke, off_the_mac: bool) -> Vec<Command> {
        let os = match off_the_mac {
            true => OperatingSystem::Linux,
            false => OperatingSystem::Mac,
        };
        let same = |key: &str| {
            Keystroke::parse_with_os(key, os)
                .is_ok_and(|key| (&key.key, key.modifiers) == (&heard.key, heard.modifiers))
        };
        let mut run = Vec::new();
        for &(key, command, _) in SHORTCUTS {
            let pressed = match off_the_mac {
                true => pressed_off_the_mac(key),
                false => vec![key.to_string()],
            };
            let runs = pressed
                .iter()
                .any(|key| same(key) || without_shift(key).is_some_and(|key| same(&key)));
            if runs && SPLIT_COMMANDS.contains(&command) && !run.contains(&command) {
                run.push(command);
            }
        }
        run
    }

    #[test]
    fn split_keys_run_on_the_keys_the_layouts_table_says() {
        for layout in split_layouts() {
            let base = |place: char| {
                layout
                    .base
                    .iter()
                    .find(|&&(at, _)| at == place)
                    .map(|&(_, c)| c)
            };
            let own = |key: char| layout.base.iter().any(|&(_, c)| c == key);
            let by_place = gpui::split_keys_by_place(own, base);
            for (index, key) in gpui::SPLIT_KEYS.into_iter().enumerate() {
                let runs_on = match by_place.contains(&key) {
                    true => Some(key),
                    false => layout
                        .base
                        .iter()
                        .find(|&&(_, c)| c == key)
                        .map(|&(at, _)| at),
                };
                assert_eq!(runs_on, layout.runs_on[index], "{} {key}", layout.name);
            }
        }
    }

    #[test]
    fn the_page_and_the_ui_run_the_same_split_command_on_every_layout() {
        use crate::bc::{BC_MODIFIER_ALT, BC_MODIFIER_CONTROL, BC_MODIFIER_SHIFT};
        let (held, ui_held) = match OFF_THE_MAC {
            true => (
                BC_MODIFIER_ALT | BC_MODIFIER_SHIFT,
                Modifiers {
                    alt: true,
                    shift: true,
                    ..Modifiers::default()
                },
            ),
            false => (
                BC_MODIFIER_CONTROL | BC_MODIFIER_SHIFT,
                Modifiers::control_shift(),
            ),
        };
        for layout in split_layouts() {
            for (index, key) in gpui::SPLIT_KEYS.into_iter().enumerate() {
                if layout.runs_on[index].is_none() {
                    continue;
                }
                let page = DEFAULTS.command_for(&page_keystroke(&key.to_string(), "", held), false);
                let ui = Keystroke {
                    modifiers: ui_held,
                    key: key.to_string(),
                    key_char: None,
                };
                let command = SPLIT_COMMANDS[index];
                assert_eq!(page, Some(command), "{} {key}", layout.name);
                assert_eq!(
                    split_commands_run_by(&ui, OFF_THE_MAC),
                    [command],
                    "{} {key}",
                    layout.name
                );
            }
        }
        if OFF_THE_MAC {
            let tab = |latin| {
                let held = BC_MODIFIER_CONTROL | BC_MODIFIER_SHIFT;
                DEFAULTS.command_for(&page_keystroke("[", latin, held), true)
            };
            assert_eq!(tab(""), Some(Command::PreviousTab));
            assert_eq!(tab("}"), Some(Command::NextTab));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_split_keys_run_on_the_keys_the_layouts_table_says() {
        use xkbcommon::xkb;
        const SHIFT: u32 = 50;
        const CTRL: u32 = 37;
        const ALT: u32 = 64;
        const ALT_GR: u32 = 108;
        let code = |place| match place {
            '[' => 34,
            ']' => 35,
            '-' => 20,
            '\\' => 51,
            '/' => 61,
            '6' => 15,
            place => panic!("no keycode for the US {place} place"),
        };
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        for layout in split_layouts()
            .into_iter()
            .filter(|layout| layout.name != "x")
        {
            let keymap = xkb::Keymap::new_from_names(
                &context,
                "evdev",
                "pc105",
                layout.name,
                "",
                None,
                xkb::COMPILE_NO_FLAGS,
            )
            .unwrap_or_else(|| panic!("xkb has no {} layout", layout.name));
            let heard = |held: &[u32], key: u32| {
                let mut state = xkb::State::new(&keymap);
                for &code in held {
                    state.update_key(xkb::Keycode::new(code), xkb::KeyDirection::Down);
                }
                let modifiers = Modifiers {
                    shift: held.contains(&SHIFT),
                    control: held.contains(&CTRL),
                    alt: held.contains(&ALT),
                    ..Default::default()
                };
                gpui_linux::keystroke_from_xkb(&state, modifiers, xkb::Keycode::new(key))
            };
            let places = (layout.base.iter().map(|&(place, _)| place)).chain(gpui::SPLIT_KEYS);
            for place in places {
                let runs: Vec<Command> = (SPLIT_COMMANDS.into_iter().zip(layout.runs_on))
                    .filter(|&(_, on)| on == Some(place))
                    .map(|(command, _)| command)
                    .collect();
                let key = heard(&[ALT, SHIFT], code(place));
                assert_eq!(
                    split_commands_run_by(&key, true),
                    runs,
                    "{} at the US {place} place heard as {}",
                    layout.name,
                    key.unparse(OperatingSystem::Linux)
                );
                if let Some(index) = layout.runs_on.iter().position(|&on| on == Some(place)) {
                    let split = gpui::SPLIT_KEYS[index].to_string();
                    assert_eq!(
                        (&key.key, key.modifiers.shift),
                        (&split, true),
                        "{}",
                        layout.name
                    );
                }
                let with_ctrl = heard(&[CTRL, SHIFT], code(place));
                assert_eq!(
                    (&with_ctrl.key, with_ctrl.modifiers.shift),
                    (&key.key, key.modifiers.shift),
                    "{} at the US {place} place",
                    layout.name
                );
            }
        }
        let keymap = xkb::Keymap::new_from_names(&context, "evdev", "pc105", "dk", "", None, 0)
            .expect("xkb has dk");
        let mut state = xkb::State::new(&keymap);
        for code in [ALT_GR, SHIFT] {
            state.update_key(xkb::Keycode::new(code), xkb::KeyDirection::Down);
        }
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let alt_gr = gpui_linux::keystroke_from_xkb(&state, shift, xkb::Keycode::new(34));
        assert_ne!(alt_gr.key, "[");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_split_keys_run_on_the_keys_the_layouts_table_says() {
        let code = |place| match place {
            '[' => 0x21,
            ']' => 0x1E,
            '-' => 0x1B,
            '\\' => 0x2A,
            '/' => 0x2C,
            '6' => 0x16,
            place => panic!("no key code for the US {place} place"),
        };
        for layout in split_layouts() {
            let base = |key_code: u16| {
                (layout.base.iter())
                    .find(|&&(place, _)| code(place) == key_code)
                    .map(|&(_, c)| c)
            };
            let by_place = gpui_macos::split_keys_on(base);
            let places = (layout.base.iter().map(|&(place, _)| place)).chain(gpui::SPLIT_KEYS);
            for place in places {
                let runs: Vec<Command> = (SPLIT_COMMANDS.into_iter().zip(layout.runs_on))
                    .filter(|&(_, on)| on == Some(place))
                    .map(|(command, _)| command)
                    .collect();
                let typed = base(code(place)).map(String::from).unwrap_or_default();
                let (key, shift) = gpui_macos::layout_key(
                    code(place),
                    true,
                    true,
                    typed,
                    String::new(),
                    Some(&by_place),
                );
                let heard = Keystroke {
                    modifiers: Modifiers {
                        control: true,
                        shift,
                        ..Default::default()
                    },
                    key,
                    key_char: None,
                };
                assert_eq!(
                    split_commands_run_by(&heard, false),
                    runs,
                    "{} at the US {place} place",
                    layout.name
                );
            }
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_split_keys_are_named_by_place_on_danish_and_german() {
        let danish: &[(u32, char)] = &[(0x1A, 'å'), (0x1B, '¨'), (0x0C, '+'), (0x35, '-')];
        let german: &[(u32, char)] = &[(0x1A, 'ü'), (0x1B, '+'), (0x0C, 'ß'), (0x35, '-')];
        let control_shift = Modifiers::control_shift();
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        let alt_gr = Modifiers {
            control: true,
            alt: true,
            shift: true,
            ..Default::default()
        };
        for (name, layout) in [("Danish", danish), ("German", german)] {
            let base = |scan: u32| {
                (layout.iter())
                    .find(|&&(at, _)| at == scan)
                    .map(|&(_, c)| c)
            };
            for held in [control_shift, alt_shift] {
                let named = |scan| gpui_windows::split_key_on(scan, &held, base);
                assert_eq!(named(0x1A).as_deref(), Some("["), "{name}");
                assert_eq!(named(0x1B).as_deref(), Some("]"), "{name}");
                assert_eq!(named(0x35), None, "{name}");
                assert_eq!(named(0x0C), None, "{name}");
            }
            assert_eq!(
                gpui_windows::split_key_on(0x1A, &alt_gr, base),
                None,
                "{name}"
            );
            assert_eq!(
                gpui_windows::split_key_on(0x1A, &Modifiers::shift(), base),
                None
            );
        }
        let us = |scan: u32| match scan {
            0x1A => Some('['),
            0x1B => Some(']'),
            0x0C => Some('-'),
            0x35 => Some('/'),
            _ => None,
        };
        for scan in [0x1A, 0x1B, 0x0C, 0x35] {
            assert_eq!(gpui_windows::split_key_on(scan, &control_shift, us), None);
        }
    }

    #[test]
    fn a_key_recorded_by_its_name_before_runs_its_command_by_its_name_now() {
        let mut user = UserKeys::default();
        user.set(Command::NewNote, keys(&["ctrl-{", "ctrl-shift-{"]))
            .unwrap();
        let written = user.to_text();
        assert!(written.contains("ctrl-{"), "{written}");
        let renamed = |before: &str, now: &str| {
            let parse = |key| Keystroke::parse_with_os(key, OperatingSystem::Mac).unwrap();
            renamed_names(&[(parse(before), parse(now))])
        };
        let mut user = UserKeys::parse(&written);
        assert_eq!(
            user.command_with("ctrl-shift-["),
            Some(Command::PreviousPane)
        );
        user.set_renamed(renamed("ctrl-{", "ctrl-shift-["));
        assert_eq!(user.command_with("ctrl-shift-["), Some(Command::NewNote));
        assert_eq!(user.command_with("ctrl-{"), Some(Command::NewNote));
        assert!(user.heard_keys(Command::NewNote).contains(&"ctrl-shift-["));
        assert!(
            user.bindings()
                .iter()
                .rev()
                .find(|&&(key, _)| key == "ctrl-shift-[")
                .is_some_and(|&(_, command)| command == Command::NewNote)
        );
        assert_eq!(user.to_text(), written);
        user.set(Command::NewBoard, keys(&["ctrl-shift-["]))
            .unwrap();
        assert_eq!(user.command_with("ctrl-shift-["), Some(Command::NewBoard));
        assert!(!user.keys(Command::NewNote).contains(&"ctrl-{"));
        assert!(!user.keys(Command::PreviousPane).contains(&"ctrl-shift-["));
        let mut user = UserKeys::parse(&written);
        user.set_renamed(Vec::new());
        assert_eq!(
            user.command_with("ctrl-shift-["),
            Some(Command::PreviousPane)
        );
    }

    const TAB_COMMANDS: [Command; 2] = [Command::PreviousTab, Command::NextTab];

    struct TabLayout {
        name: &'static str,
        keys: Vec<(char, [char; 3])>,
        runs_on: [Vec<char>; 2],
        by_place: Vec<char>,
    }

    fn tab_layouts() -> Vec<TabLayout> {
        let text = include_str!("../../../core/tab_keys_layouts.txt");
        let lines = text
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty());
        lines
            .map(|line| {
                let words: Vec<&'static str> = line.split_whitespace().collect();
                let (keys, rest) = words[1..].split_at(words.len() - 4);
                let keys = keys.iter().map(|key| {
                    let chars: Vec<char> = key.chars().collect();
                    assert_eq!((chars.len(), chars.get(1)), (5, Some(&'=')), "{line}");
                    (chars[0], [chars[2], chars[3], chars[4]])
                });
                let places = |word: &str| match word {
                    "none" => Vec::new(),
                    places => places.split(',').flat_map(str::chars).collect(),
                };
                TabLayout {
                    name: words[0],
                    keys: keys.collect(),
                    runs_on: [places(rest[0]), places(rest[1])],
                    by_place: match rest[2] {
                        "none" => Vec::new(),
                        places => places.chars().collect(),
                    },
                }
            })
            .collect()
    }

    fn bound_on_the_mac(heard: &Keystroke) -> Vec<Command> {
        let same = |key: &str| {
            Keystroke::parse_with_os(key, OperatingSystem::Mac)
                .is_ok_and(|key| (&key.key, key.modifiers) == (&heard.key, heard.modifiers))
        };
        let mut bound = Vec::new();
        for &(key, command, _) in SHORTCUTS {
            let runs = same(key) || without_shift(key).is_some_and(|key| same(&key));
            if runs && applies(key, false) && !bound.contains(&command) {
                bound.push(command);
            }
        }
        bound
    }

    #[test]
    fn tab_keys_run_on_the_keys_the_tab_table_says() {
        use crate::bc::{BC_MODIFIER_META, BC_MODIFIER_SHIFT};
        let layouts = tab_layouts();
        assert!(layouts.len() >= 19);
        for layout in layouts {
            let typed = |place: char| {
                (layout.keys.iter())
                    .find(|&&(at, _)| at == place)
                    .map(|&(_, typed)| typed)
            };
            let named = |place| {
                let [shifted, command, both] = typed(place)?;
                if command.is_ascii_lowercase() {
                    None
                } else if both != command {
                    Some(both)
                } else {
                    Some(shifted)
                }
            };
            let with_command = |place| typed(place).map(|[_, command, _]| command);
            let places = layout.keys.iter().map(|&(place, _)| place);
            let by_place = gpui::tab_keys_by_place(places.clone(), named, with_command, |key| key);
            let expected =
                gpui::TAB_KEYS.map(|(key, _)| layout.by_place.contains(&key).then_some(key));
            assert_eq!(by_place, expected, "{}", layout.name);
            for (index, (key, shifted)) in gpui::TAB_KEYS.into_iter().enumerate() {
                let by_character = places
                    .clone()
                    .filter(|&place| named(place) == Some(shifted));
                let runs_on: Vec<char> = by_character.chain(by_place[index]).collect();
                assert_eq!(runs_on, layout.runs_on[index], "{} {key}", layout.name);
                let command = TAB_COMMANDS[index];
                let held = BC_MODIFIER_META | BC_MODIFIER_SHIFT;
                for (name, shift) in [(key, true), (shifted, false)] {
                    let ui = Keystroke {
                        modifiers: Modifiers {
                            platform: true,
                            shift,
                            ..Default::default()
                        },
                        key: name.to_string(),
                        key_char: None,
                    };
                    assert_eq!(bound_on_the_mac(&ui), [command], "{} {name}", layout.name);
                    let page = pressed_in_page(&name.to_string(), "", held, false);
                    assert_eq!(DEFAULTS.command_for(&page, true), Some(command));
                }
            }
        }
    }

    #[test]
    fn a_key_a_renamed_user_key_holds_is_refused_while_a_reserved_command_has_it() {
        let renamed = vec![("cmd-Å".to_string(), "shift-cmd-[".to_string())];
        let mut user = UserKeys::default();
        user.set(Command::NewNote, keys(&["cmd-Å"])).unwrap();
        user.set_renamed(renamed.clone());
        assert_eq!(
            user.command_for("shift-cmd-[", false),
            Some(Command::NewNote)
        );
        assert_eq!(
            user.set(Command::NewBoard, keys(&["shift-cmd-["])),
            Err(Refused::Taken(Holder::Command(Command::PreviousTab)))
        );
        assert_eq!(user.keys(Command::NewNote), ["cmd-Å"]);
        assert!(user.keys(Command::PreviousTab).contains(&"shift-cmd-["));
        user.set_renamed(Vec::new());
        assert_eq!(
            user.command_for("shift-cmd-[", true),
            Some(Command::PreviousTab)
        );
        user.set_renamed(renamed);
        user.set(Command::NewNote, keys(&["ctrl-shift-n"])).unwrap();
        assert_eq!(
            user.command_for("shift-cmd-[", true),
            Some(Command::PreviousTab)
        );
    }

    #[gpui::test]
    fn a_key_a_renamed_user_key_leaves_with_the_layout_runs_its_own_command_again(
        cx: &mut TestAppContext,
    ) {
        let ran: Rc<RefCell<Vec<Command>>> = Rc::default();
        let runs = ran.clone();
        cx.update(|cx| {
            let mut user = UserKeys::default();
            user.set(Command::NewNote, keys(&["cmd-Å"])).unwrap();
            user.set_renamed(vec![("cmd-Å".to_string(), "shift-cmd-[".to_string())]);
            cx.set_global(user);
            cx.bind_keys(key_bindings(cx));
            cx.on_action(move |run: &Run, _| runs.borrow_mut().push(run.0));
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    Root(focus)
                })
            })
        });
        let mut cx = VisualTestContext::from_window(window.unwrap().into(), cx);
        cx.simulate_keystrokes("shift-cmd-[");
        assert_eq!(ran.take(), [Command::NewNote]);
        cx.update(|_, cx| change_keys(cx, |user| user.set_renamed(Vec::new())));
        cx.simulate_keystrokes("shift-cmd-[");
        assert_eq!(ran.take(), [Command::PreviousTab]);
        cx.update(|_, cx| {
            change_keys(cx, |user| {
                user.set_renamed(vec![("cmd-Å".to_string(), "shift-cmd-[".to_string())])
            })
        });
        cx.simulate_keystrokes("shift-cmd-[");
        assert_eq!(ran.take(), [Command::NewNote]);
    }

    #[cfg(target_os = "macos")]
    fn mac_code(place: char) -> u16 {
        match place {
            '[' => 0x21,
            ']' => 0x1E,
            '-' => 0x1B,
            '=' => 0x18,
            '\\' => 0x2A,
            '/' => 0x2C,
            '`' => 0x32,
            '§' => 0x0A,
            place => panic!("no key code for the US {place} place"),
        }
    }

    #[cfg(target_os = "macos")]
    fn mac_typed(layout: &TabLayout) -> impl Fn(u16, u32) -> String + '_ {
        move |code, held| {
            let layer = match held {
                2 => 0,
                1 => 1,
                3 => 2,
                _ => return String::new(),
            };
            (layout.keys.iter())
                .find(|&&(place, _)| mac_code(place) == code)
                .map(|(_, typed)| typed[layer].to_string())
                .unwrap_or_default()
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_tab_keys_run_where_the_tab_table_says_and_take_no_other_shortcut() {
        for layout in tab_layouts() {
            let typed = mac_typed(&layout);
            let tabs = gpui_macos::tab_keys_on(&typed);
            let by_place = gpui::TAB_KEYS
                .map(|(key, _)| (layout.by_place.contains(&key)).then(|| mac_code(key)));
            assert_eq!(tabs, by_place, "{}", layout.name);
            for &(place, _) in &layout.keys {
                let code = mac_code(place);
                let heard = |(key, shift)| Keystroke {
                    modifiers: Modifiers {
                        platform: true,
                        shift,
                        ..Default::default()
                    },
                    key,
                    key_char: None,
                };
                let no_tabs = Default::default();
                let now =
                    gpui_macos::key_named_on(&typed, code, false, true, true, Some(&[]), &tabs);
                let before =
                    gpui_macos::key_named_on(&typed, code, false, true, true, None, &no_tabs);
                let (now, before) = (heard(now), heard(before));
                let runs: Vec<Command> = (TAB_COMMANDS.into_iter().zip(&layout.runs_on))
                    .filter(|(_, on)| on.contains(&place))
                    .map(|(command, _)| command)
                    .collect();
                let tab_commands: Vec<Command> = (bound_on_the_mac(&now).into_iter())
                    .filter(|command| TAB_COMMANDS.contains(command))
                    .collect();
                let name = now.unparse(OperatingSystem::Mac);
                assert_eq!(
                    tab_commands, runs,
                    "{} at the US {place} place heard as {name}",
                    layout.name
                );
                if now != before {
                    assert!(!runs.is_empty(), "{} {place}", layout.name);
                    let taken: Vec<Command> = (bound_on_the_mac(&before).into_iter())
                        .filter(|command| !runs.contains(command))
                        .collect();
                    assert_eq!(
                        taken,
                        [],
                        "{} at the US {place} place took {} from its command",
                        layout.name,
                        before.unparse(OperatingSystem::Mac)
                    );
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_keys_the_tab_keys_rename_keep_the_commands_users_gave_them() {
        let renamed_on = |name: &str| {
            let layout = (tab_layouts().into_iter())
                .find(|layout| layout.name == name)
                .unwrap();
            let renamed = gpui_macos::keys_renamed_on(&mac_typed(&layout));
            let renamed = renamed_names(&renamed).into_iter();
            renamed
                .filter(|(_, now)| now.contains("cmd-"))
                .collect::<Vec<_>>()
        };
        let pair = |before: &str, now: &str| (before.to_string(), now.to_string());
        for name in [
            "us",
            "jp-kana",
            "dvorak-qwerty",
            "yi-qwerty",
            "ru",
            "y",
            "z",
        ] {
            assert_eq!(renamed_on(name), [], "{name}");
        }
        let danish = renamed_on("da");
        assert!(danish.contains(&pair("cmd-Å", "shift-cmd-[")), "{danish:?}");
        assert!(
            danish.contains(&pair("alt-cmd-Å", "alt-shift-cmd-[")),
            "{danish:?}"
        );
        assert!(danish.contains(&pair("cmd-^", "shift-cmd-]")), "{danish:?}");
        let german = renamed_on("de");
        assert!(german.contains(&pair("cmd-*", "shift-cmd-]")), "{german:?}");
        let polish = renamed_on("pl");
        assert!(
            polish.iter().all(|(before, _)| before != "cmd-]"),
            "{polish:?}"
        );
        let czech = renamed_on("cs");
        assert!(czech.contains(&pair("cmd-/", "shift-cmd-[")), "{czech:?}");
        assert!(czech.contains(&pair("cmd-(", "shift-cmd-]")), "{czech:?}");
        let mut user = UserKeys::default();
        user.set(Command::NewNote, keys(&["cmd-Å"])).unwrap();
        user.set_renamed(danish);
        assert_eq!(
            user.command_for("shift-cmd-[", false),
            Some(Command::NewNote)
        );
        assert_eq!(
            user.command_for("shift-cmd-]", true),
            Some(Command::NextTab)
        );
    }
}
