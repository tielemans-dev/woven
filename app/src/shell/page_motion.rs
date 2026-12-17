use gpui::Context;

use super::Shell;

impl Shell {
    fn page_moving(&self) -> bool {
        self.rail_moving
            || self.sidebar_motion.is_some()
            || (!self.sidebar_hidden && (self.width_motion.is_some() || self.resize.is_some()))
            || self.pane_resize.is_some()
            || self.side_panel_resize.is_some()
    }

    pub(super) fn start_page_motion(&mut self, cx: &mut Context<Self>) {
        if self.page_moving() && !self.page_moving_told {
            self.page_moving_told = true;
            self.browser.page_moving(true, cx);
            log!("browser: page moving 1");
        }
    }

    pub(super) fn stop_page_motion(&mut self, cx: &mut Context<Self>) {
        if !self.page_moving() && self.page_moving_told {
            self.page_moving_told = false;
            self.browser.page_moving(false, cx);
            log!("browser: page moving 0");
        }
    }

    pub(super) fn lay_out_moving_page(&mut self, cx: &mut Context<Self>) {
        self.start_page_motion(cx);
        self.lay_out_page(cx);
        self.stop_page_motion(cx);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        rc::Rc,
        time::{Duration, Instant},
    };

    use gpui::{Entity, MouseButton, MouseDownEvent, TestAppContext, VisualTestContext, point, px};

    use super::super::{Folders, Shell, Split, recorder::Recorder};

    fn drawn(
        cx: &mut TestAppContext,
        split: bool,
    ) -> (Entity<Shell>, Rc<Recorder>, &mut VisualTestContext) {
        let host = Rc::new(Recorder::default());
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            let space = (1, "Work".into(), None, 0, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_space(1, cx);
            let splits = match split {
                true => vec![Split {
                    tabs: vec![1, 2],
                    stacked: false,
                    ..Split::default()
                }],
                false => Vec::new(),
            };
            shell.set_tabs(1, Vec::new(), vec![1, 2], splits, Folders::default(), cx);
            shell.set_selected(1, cx);
        });
        cx.run_until_parked();
        host.page_events.borrow_mut().clear();
        (shell, host, cx)
    }

    fn draw(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
        shell.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    fn age_sidebar_motion(shell: &Entity<Shell>, cx: &mut VisualTestContext, ago: Duration) {
        shell.update(cx, |shell, _| {
            let (from, _) = shell.sidebar_motion.expect("the sidebar moves");
            shell.sidebar_motion = Some((from, Instant::now() - ago));
        });
    }

    fn told(host: &Recorder) -> Vec<&'static str> {
        let events = host.page_events.borrow();
        events
            .iter()
            .copied()
            .filter(|&event| event != "layout")
            .collect()
    }

    fn press_at(x: f32) -> MouseDownEvent {
        MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(x), px(300.)),
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        }
    }

    #[gpui::test]
    fn rail_frames_move_the_page_once_even_when_the_rail_turns_around(cx: &mut TestAppContext) {
        let (shell, host, cx) = drawn(cx, false);
        shell.update(cx, |shell, cx| shell.set_rail_width(48., false, cx));
        draw(&shell, cx);
        host.page_events.borrow_mut().clear();
        for width in [72., 120., 120., 95., 48.] {
            shell.update(cx, |shell, cx| shell.set_rail_width(width, true, cx));
            assert_eq!(
                shell.read_with(cx, |shell, _| shell.page_laid().unwrap().0.left()),
                px(width)
            );
        }
        assert_eq!(
            *host.page_events.borrow(),
            ["moving", "layout", "layout", "layout", "layout"]
        );
        shell.update(cx, |shell, cx| shell.set_rail_width(48., false, cx));
        draw(&shell, cx);
        assert_eq!(told(&host), ["moving", "still"]);
        assert_eq!(host.page_events.borrow().last(), Some(&"still"));
    }

    #[gpui::test]
    fn hiding_the_sidebar_moves_the_page_from_its_first_step_to_its_last(cx: &mut TestAppContext) {
        let (shell, host, cx) = drawn(cx, false);
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        age_sidebar_motion(&shell, cx, Duration::from_millis(40));
        draw(&shell, cx);
        assert_eq!(host.page_events.borrow().first(), Some(&"moving"));
        assert_eq!(told(&host), ["moving"]);
        age_sidebar_motion(&shell, cx, Duration::from_secs(1));
        draw(&shell, cx);
        assert_eq!(told(&host), ["moving", "still"]);
        let events = host.page_events.borrow().clone();
        assert_eq!(
            &events[events.len() - 2..],
            ["layout", "still"],
            "{events:?}"
        );
        host.page_events.borrow_mut().clear();
        draw(&shell, cx);
        assert!(host.page_events.borrow().is_empty());
    }

    #[gpui::test]
    fn turning_the_sidebar_around_midway_does_not_stop_the_page(cx: &mut TestAppContext) {
        let (shell, host, cx) = drawn(cx, false);
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        age_sidebar_motion(&shell, cx, Duration::from_millis(40));
        draw(&shell, cx);
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        age_sidebar_motion(&shell, cx, Duration::from_millis(30));
        draw(&shell, cx);
        assert_eq!(told(&host), ["moving"]);
        age_sidebar_motion(&shell, cx, Duration::from_secs(1));
        draw(&shell, cx);
        assert_eq!(told(&host), ["moving", "still"]);
    }

    #[gpui::test]
    fn dragging_a_splits_gap_moves_its_pages_until_it_is_let_go(cx: &mut TestAppContext) {
        let (shell, host, cx) = drawn(cx, true);
        shell.update(cx, |shell, cx| {
            let gap = shell.shown_pane_edges()[1];
            shell.press_gap(1, &press_at(gap - 3.), cx);
            shell.drag_gap(point(px(gap + 60.), px(300.)), cx);
        });
        assert_eq!(told(&host), ["moving", "shares"]);
        shell.update(cx, |shell, cx| shell.let_go_gap(cx));
        assert_eq!(told(&host), ["moving", "shares", "still"]);
    }
}
