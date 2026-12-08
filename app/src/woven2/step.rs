use gpui::App;

use browser::bc_safe;

pub(super) trait Front {
    fn selected(&self, cx: &App) -> u64;
    fn close_overlay(&self, cx: &mut App);
    fn select(&self, tab: u64, cx: &mut App);
    fn focus_page(&self, cx: &mut App);
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stepped {
    window: bc_safe::Id,
    tab: u64,
    was: u64,
}

#[derive(Debug, Default)]
pub(super) struct Steps(Vec<Stepped>);

impl Steps {
    pub(super) fn step_in(
        &mut self,
        window: bc_safe::Id,
        tab: u64,
        front: &dyn Front,
        cx: &mut App,
    ) {
        let was = front.selected(cx);
        if was != tab {
            self.0
                .retain(|step| (step.window, step.tab) != (window, tab));
            if was != 0 {
                self.0.push(Stepped { window, tab, was });
            }
        }
        front.close_overlay(cx);
        front.select(tab, cx);
        front.focus_page(cx);
    }

    pub(super) fn hand_back(
        &mut self,
        window: bc_safe::Id,
        tab: u64,
        front: &dyn Front,
        cx: &mut App,
    ) -> Option<u64> {
        let at = (self.0.iter()).position(|step| (step.window, step.tab) == (window, tab))?;
        let Stepped { was, .. } = self.0.remove(at);
        if front.selected(cx) != tab {
            return None;
        }
        front.select(was, cx);
        Some(was)
    }

    pub(super) fn closed(&mut self, window: bc_safe::Id) {
        self.0.retain(|step| step.window != window);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::TestAppContext;

    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Did {
        Close,
        Select(u64),
        Focus,
    }

    struct Window {
        selected: Cell<u64>,
        did: RefCell<Vec<Did>>,
    }

    impl Window {
        fn showing(tab: u64) -> Self {
            Self {
                selected: Cell::new(tab),
                did: RefCell::new(Vec::new()),
            }
        }

        fn did(&self) -> Vec<Did> {
            self.did.take()
        }
    }

    impl Front for Window {
        fn selected(&self, _: &App) -> u64 {
            self.selected.get()
        }

        fn close_overlay(&self, _: &mut App) {
            self.did.borrow_mut().push(Did::Close);
        }

        fn select(&self, tab: u64, _: &mut App) {
            self.selected.set(tab);
            self.did.borrow_mut().push(Did::Select(tab));
        }

        fn focus_page(&self, _: &mut App) {
            self.did.borrow_mut().push(Did::Focus);
        }
    }

    const STEPPED_IN: [Did; 3] = [Did::Close, Did::Select(9), Did::Focus];

    fn stepped_in_and_back(was: u64, cx: &mut TestAppContext) {
        let window = Window::showing(was);
        let mut steps = Steps::default();
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        assert_eq!(
            window.did(),
            STEPPED_IN,
            "the handed page comes in front with the keyboard"
        );
        assert_eq!(window.selected.get(), 9);
        let back = cx.update(|cx| steps.hand_back(1, 9, &window, cx));
        assert_eq!(back, Some(was), "handing back returns to where you were");
        assert_eq!(window.did(), [Did::Select(was)]);
        assert_eq!(
            window.did(),
            [],
            "the restored view takes no keyboard on its own"
        );
    }

    #[gpui::test]
    fn a_handed_tab_comes_in_front_ready_to_type_and_goes_back(cx: &mut TestAppContext) {
        stepped_in_and_back(3, cx);
    }

    #[gpui::test]
    fn from_another_space_handing_back_returns_to_that_space(cx: &mut TestAppContext) {
        let window = Window::showing(30);
        let mut steps = Steps::default();
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        assert_eq!(window.did(), STEPPED_IN);
        cx.update(|cx| steps.step_in(2, 9, &Window::showing(40), cx));
        let back = cx.update(|cx| steps.hand_back(1, 9, &window, cx));
        assert_eq!(
            back,
            Some(30),
            "another window's step in keeps this one's way back"
        );
    }

    #[gpui::test]
    fn stepping_in_again_keeps_the_first_way_back(cx: &mut TestAppContext) {
        let window = Window::showing(3);
        let mut steps = Steps::default();
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        assert_eq!(window.did(), [STEPPED_IN, STEPPED_IN].concat());
        assert_eq!(cx.update(|cx| steps.hand_back(1, 9, &window, cx)), Some(3));
    }

    #[gpui::test]
    fn handing_back_after_leaving_the_page_moves_nothing(cx: &mut TestAppContext) {
        let window = Window::showing(3);
        let mut steps = Steps::default();
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        window.selected.set(7);
        window.did();
        assert_eq!(cx.update(|cx| steps.hand_back(1, 9, &window, cx)), None);
        assert_eq!(window.did(), []);
        assert_eq!(cx.update(|cx| steps.hand_back(1, 9, &window, cx)), None);
    }

    #[gpui::test]
    fn a_hand_back_never_stepped_into_or_in_a_closed_window_moves_nothing(cx: &mut TestAppContext) {
        let window = Window::showing(9);
        let mut steps = Steps::default();
        assert_eq!(cx.update(|cx| steps.hand_back(1, 9, &window, cx)), None);
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        assert_eq!(
            window.did(),
            STEPPED_IN,
            "already showing still gets the keyboard"
        );
        assert_eq!(cx.update(|cx| steps.hand_back(1, 9, &window, cx)), None);
        let window = Window::showing(3);
        cx.update(|cx| steps.step_in(1, 9, &window, cx));
        steps.closed(1);
        assert_eq!(cx.update(|cx| steps.hand_back(1, 9, &window, cx)), None);
    }
}
