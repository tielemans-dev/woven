use std::cell::{Cell, RefCell};

use browser::bc_safe;
use browser::link_rules::{Host, LITTLE, Rules};
use browser::log;
use browser::menu::Look;
use browser::shell::MenuEntry;
use gpui::{App, Pixels, Point, SharedString, Window};

use crate::ns_view;

thread_local! {
    static RULES: RefCell<Rules> = RefCell::new(Rules::default());
    static WRITTEN: RefCell<String> = const { RefCell::new(String::new()) };
    static READ: Cell<bool> = const { Cell::new(false) };
}

fn path() -> String {
    format!("{}/Link rules", crate::profile_dir())
}

fn users_spaces() -> Vec<u64> {
    let users = |space: &u64| bc_safe::space_agent(*space).is_empty();
    bc_safe::spaces().into_iter().filter(users).collect()
}

pub fn read() {
    if READ.replace(true) {
        return;
    }
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let rules = Rules::parse(&text, &users_spaces());
    log!("browser: link rules read {}", rules.rules.len());
    RULES.set(rules);
    WRITTEN.set(text);
}

pub fn save() {
    if !READ.get() {
        return;
    }
    let text = RULES.with_borrow(|rules| rules.to_text(&users_spaces()));
    if WRITTEN.with_borrow(|written| *written == text) {
        return;
    }
    if let Err(error) = std::fs::write(path(), &text) {
        log!("couldn't save the link rules: {error}");
    }
    WRITTEN.set(text);
}

pub fn route(url: &str) -> u64 {
    let little = browser::user_settings::get(|it| it.little_windows);
    let (space, rule) = RULES.with_borrow(|rules| rules.route_with(url, &users_spaces(), little));
    if let Some(rule) = rule {
        let place = match space {
            LITTLE => "little ilo".to_string(),
            0 => "the space in front".to_string(),
            space => format!("space {space}"),
        };
        log!("browser: link rule {rule} sends {url} to {place}");
    }
    space
}

pub fn preview_route(url: &str, shown: u64) -> u64 {
    let routed = RULES.with_borrow(|rules| rules.preview_route(url, &users_spaces(), shown));
    if let Some((space, rule)) = routed {
        log!("browser: link rule {rule} sends {url} to space {space}");
    }
    routed.map_or(0, |(space, _)| space)
}

pub struct CoreLinkRules;

impl Host for CoreLinkRules {
    fn little_windows(&self) -> bool {
        browser::user_settings::get(|it| it.little_windows)
    }

    fn spaces(&self) -> Vec<(u64, SharedString)> {
        (users_spaces().into_iter())
            .map(|space| (space, bc_safe::space_name(space).into()))
            .collect()
    }

    fn rules(&self) -> Rules {
        RULES.with_borrow(Rules::clone)
    }

    fn set_rules(&self, rules: &Rules) {
        RULES.set(rules.clone());
        save();
    }

    fn show_menu(
        &self,
        items: Vec<MenuEntry>,
        at: Point<Pixels>,
        light: bool,
        window: &Window,
        picked: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    ) {
        let picked = browser::menu::picked(picked);
        crate::show_menu(
            ns_view(window),
            items,
            at,
            false,
            Look::plain(light),
            picked,
            cx,
        );
    }
}
