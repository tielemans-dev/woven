use super::SESSIONS;
use crate::{bc_safe, front, ns_view, toast, window_with_view, with_overlays};
use gpui::{App, Subscription};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) const WARNING: Duration = Duration::from_secs(60);

pub(super) struct Activity {
    last: Instant,
    _keys: Subscription,
}

impl Activity {
    pub(super) fn new(id: u64, cx: &mut App) -> Self {
        Self {
            last: Instant::now(),
            _keys: cx.observe_keystrokes(move |_, window, _| {
                if window_with_view(ns_view(window)) == id {
                    input(id);
                }
            }),
        }
    }

    pub(super) fn elapsed(&self) -> Duration {
        self.last.elapsed()
    }
}

pub(crate) fn page_input(tab: u64) {
    if !SESSIONS.with_borrow(|sessions| sessions.is_empty()) {
        input(bc_safe::tab_window(tab));
    }
}

pub(crate) fn input(id: u64) {
    SESSIONS.with_borrow_mut(|sessions| {
        if let Some(session) = sessions.get_mut(&id) {
            session.activity.last = Instant::now();
        }
    });
}

pub(super) fn delay(left: Duration) -> Duration {
    if left > WARNING { left - WARNING } else { left }
}

pub(super) fn warn(id: u64, left: Duration, cx: &mut App) {
    if front().0 != id {
        return;
    }
    with_overlays(
        move |cx| {
            if !super::active(id) || front().0 != id {
                return;
            }
            let keep = toast::Button {
                label: toast::Label::Text("Keep open".into()),
                name: "keep-temporary",
                run: Rc::new(move |_, _| input(id)),
            };
            toast::show_with_buttons("Temporary sign-in ends in a minute.", vec![keep], left, cx);
        },
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_has_one_warning_before_the_deadline() {
        assert_eq!(delay(Duration::from_secs(3600)), Duration::from_secs(3540));
        assert_eq!(delay(WARNING), WARNING);
        assert_eq!(delay(Duration::from_secs(20)), Duration::from_secs(20));
        assert_eq!(delay(Duration::ZERO), Duration::ZERO);
    }
}
