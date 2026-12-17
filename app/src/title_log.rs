use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::agents::sign_in::logged;

pub const A_BOARD: &str = "(a Board)";

#[derive(Default)]
struct Tab {
    protect: bool,
    pending: bool,
    opened: bool,
    board: Option<bool>,
    held: Option<String>,
    as_board: HashSet<String>,
}

impl Tab {
    fn said(&mut self, title: &str) -> Option<String> {
        if self.protect || self.pending {
            return Some("(private step)".to_owned());
        }
        match self.board? {
            true => {
                self.as_board.insert(title.to_string());
                Some(A_BOARD.to_string())
            }
            false if self.as_board.contains(title) => Some(A_BOARD.to_string()),
            false => Some(title.to_string()),
        }
    }
}

thread_local! {
    static TABS: RefCell<HashMap<u64, Tab>> = RefCell::default();
    #[cfg(test)]
    static WRITTEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn write(line: String) {
    #[cfg(test)]
    WRITTEN.with_borrow_mut(|written| written.push(line.clone()));
    crate::log!("{line}");
}

pub fn await_opener(tab: u64) {
    TABS.with_borrow_mut(|tabs| {
        let entry = tabs.entry(tab).or_default();
        entry.pending = !entry.opened;
        if entry.pending {
            entry.held = None;
        }
    });
}

pub fn opened(tab: u64) {
    TABS.with_borrow_mut(|tabs| {
        let entry = tabs.entry(tab).or_default();
        entry.opened = true;
        entry.pending = false;
    });
}

pub fn protect(tab: u64) {
    TABS.with_borrow_mut(|tabs| {
        let entry = tabs.entry(tab).or_default();
        entry.protect = true;
        entry.held = None;
    });
}

pub fn protected(tab: u64) -> bool {
    TABS.with_borrow(|tabs| {
        tabs.get(&tab)
            .is_some_and(|entry| entry.protect || entry.pending)
    })
}

pub fn page(tab: u64, url: &str) {
    if url.is_empty() {
        return;
    }
    let said = TABS.with_borrow_mut(|tabs| {
        let each = tabs.entry(tab).or_default();
        each.board = Some(crate::boards::id_in(url).is_some());
        let held = each.held.take()?;
        each.said(&held)
    });
    if let Some(title) = said {
        write(format!("browser: title {tab} {}", logged(tab, &title)));
    }
}

pub fn title(tab: u64, title: &str) {
    let said = TABS.with_borrow_mut(|tabs| {
        let each = tabs.entry(tab).or_default();
        if each.board.is_none() && !each.protect && !each.pending {
            each.held = Some(title.to_string());
            return None;
        }
        each.said(title)
    });
    if let Some(title) = said {
        write(format!("browser: title {tab} {}", logged(tab, &title)));
    }
}

pub fn window(tab: u64, title: &str) {
    let said = match tab {
        0 => Some(title.to_string()),
        tab => TABS.with_borrow_mut(|tabs| tabs.entry(tab).or_default().said(title)),
    };
    if let Some(title) = said {
        write(format!("browser: window title {}", logged(tab, &title)));
    }
}

pub fn closed(tab: u64) {
    TABS.with_borrow_mut(|tabs| tabs.remove(&tab));
}

#[cfg(test)]
pub fn take_written() -> Vec<String> {
    WRITTEN.with_borrow_mut(std::mem::take)
}
