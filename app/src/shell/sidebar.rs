use std::time::Instant;
use std::{rc::Rc, time::Duration};

use gpui::{App, Bounds, Context, Hsla, Pixels, Point, Rgba, point};

use super::{
    EDGE_STRIP, PRIVATE_SHADE, REVEAL_BACK, REVEAL_HOLD, REVEAL_IN_DAMPING, REVEAL_IN_RESPONSE,
    REVEAL_INSET, REVEAL_MOVE, REVEAL_OUT_DAMPING, REVEAL_OUT_RESPONSE, REVEAL_OVERSHOOT,
    REVEAL_WAIT, SIDEBAR_HIDE, SIDEBAR_MAX, SIDEBAR_MIN, SIDEBAR_SHOW, Settle, Shell, Space,
    settle_progress, spring,
};

pub(super) const OPENED: &str = "New Tab Created";
pub(super) const DOWNLOADING: &str = "Download Started";
const OPENED_TIME: Duration = Duration::from_millis(4800);

#[derive(Clone, Copy)]
pub struct SidebarEdge(pub bool);

impl gpui::Global for SidebarEdge {}

pub fn edge_reveals(cx: &gpui::App) -> bool {
    cx.try_global::<SidebarEdge>().is_none_or(|edge| edge.0)
}

#[derive(Clone, Copy)]
pub struct SidebarRight(pub bool);

impl gpui::Global for SidebarRight {}

pub fn sidebar_right(cx: &gpui::App) -> bool {
    cx.try_global::<SidebarRight>().is_some_and(|right| right.0)
}

pub(super) fn from_side(right: bool, width: f32, x: f32) -> f32 {
    match right {
        true => width - x,
        false => x,
    }
}

pub(super) fn at_edge(right: bool, width: f32, x: f32) -> bool {
    match right {
        true => (width - EDGE_STRIP..width).contains(&x),
        false => (0. ..EDGE_STRIP).contains(&x),
    }
}

pub(super) fn mirrored(right: bool, width: Pixels, frame: Bounds<Pixels>) -> Bounds<Pixels> {
    match right {
        true => Bounds::new(
            point(width - frame.origin.x - frame.size.width, frame.origin.y),
            frame.size,
        ),
        false => frame,
    }
}

impl Shell {
    pub(super) fn right(&self) -> bool {
        self.right
    }

    pub(super) fn from_side(&self, x: f32) -> f32 {
        from_side(self.right, f32::from(self.viewport.width), x)
    }

    pub(super) fn at_edge(&self, x: f32) -> bool {
        at_edge(self.right, f32::from(self.viewport.width), x)
    }

    pub(super) fn column_x(&self) -> f32 {
        match self.right {
            true => f32::from(self.viewport.width) - self.width(),
            false => 0.,
        }
    }

    pub(super) fn page_edge_x(&self) -> f32 {
        self.column_x() + if self.right { 0. } else { self.width() }
    }

    pub fn set_sidebar_right(&mut self, right: bool, cx: &mut Context<Self>) {
        let right = right && self.little.is_none() && !self.desktop.active;
        if right == self.right {
            return;
        }
        self.right = right;
        self.conceal_now(cx);
        self.browser.set_sidebar_right(right, cx);
        log!(
            "browser: sidebar on the {}",
            if right { "right" } else { "left" }
        );
        self.update_menus(cx);
        cx.notify();
    }

    pub(super) fn width(&self) -> f32 {
        if let Some((_, way)) = self.resize {
            return way.clamp(SIDEBAR_MIN, SIDEBAR_MAX).round();
        }
        let Some((from, start)) = self.width_motion else {
            return self.sidebar_width;
        };
        settle_progress(start).map_or(self.sidebar_width, |progress| {
            from + (self.sidebar_width - from) * progress
        })
    }

    pub(super) fn sidebar_progress(&self, start: Instant) -> Option<f32> {
        let t = start.elapsed().as_secs_f32();
        let time = if self.sidebar_hidden {
            SIDEBAR_HIDE
        } else {
            SIDEBAR_SHOW
        };
        (t < time).then(|| 1. - (1. - t / time).powi(3))
    }

    pub fn hide_sidebar_now(&mut self, cx: &mut Context<Self>) {
        self.sidebar_hidden = true;
        self.sidebar_motion = None;
        self.sidebar_hover(false, cx);
        self.update_menus(cx);
        cx.notify();
    }

    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.page_fullscreen {
            return;
        }
        if self.browser.toggle_woven_sidebar(cx) {
            return;
        }
        if self.dock(cx) {
            return;
        }
        if !self.sidebar_hidden {
            self.set_library(false, cx);
        }
        let from = self.card_left();
        self.sidebar_hidden = !self.sidebar_hidden;
        self.sidebar_motion = Some((from, crate::motion::start(cx)));
        self.sidebar_hover(false, cx);
        self.update_menus(cx);
        cx.notify();
    }

    pub(super) fn reveal_tab(&mut self, cx: &mut Context<Self>) {
        self.reveal_row(self.selected, cx);
    }

    fn reveal_row(&mut self, tab: u64, cx: &mut Context<Self>) {
        let listed = |space: &&Space| space.pinned.contains(&tab) || space.today.contains(&tab);
        let Some(space) = self.shown_space().filter(listed) else {
            return;
        };
        let row = self.row_of(tab);
        let shut: Vec<u64> = space
            .holders(row)
            .filter(|&folder| !space.is_open(folder))
            .collect();
        for &folder in &shut {
            self.browser.set_folder_open(folder, true, cx);
        }
        if self.browser.woven_active() {
            return self.browser.reveal_woven_tab(tab, cx);
        }
        if self.sidebar_hidden && !self.reveal_shown() {
            self.toggle_sidebar(cx);
        }
        self.revealing = (!shut.is_empty()).then_some(tab);
        self.scroll_to_row(tab);
    }

    pub(super) fn toast_opened(&mut self, tabs: &[u64], cx: &mut Context<Self>) {
        if tabs.is_empty() {
            return;
        }
        if self.browser.woven_active() {
            let tabs = tabs.to_vec();
            cx.spawn(async move |shell, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                _ = shell.update(cx, |shell, cx| shell.toast_opened_now(&tabs, cx));
            })
            .detach();
            return;
        }
        self.toast_opened_now(tabs, cx);
    }

    fn toast_opened_now(&mut self, tabs: &[u64], cx: &mut Context<Self>) {
        let behind = |tabs: &[u64]| !tabs.contains(&self.selected);
        let Some(&tab) = tabs
            .first()
            .filter(|_| self.unseen_sidebar(cx) && behind(tabs))
        else {
            return;
        };
        let text = match tabs.len() {
            1 => OPENED.to_owned(),
            count => format!("{count} New Tabs Created"),
        };
        let shell = cx.entity().downgrade();
        let show = Rc::new(move |cx: &mut App| {
            shell.update(cx, |shell, cx| shell.reveal_row(tab, cx)).ok();
        });
        self.browser
            .toast_button(&text, ("Show", "show"), show, OPENED_TIME, cx);
    }

    pub(super) fn toast_download(&mut self, cx: &mut Context<Self>) {
        if !self.unseen_sidebar(cx) {
            return;
        }
        let shell = cx.entity().downgrade();
        let show = Rc::new(move |cx: &mut App| {
            shell.update(cx, |shell, cx| shell.show_downloads(cx)).ok();
        });
        self.browser
            .toast_button(DOWNLOADING, ("Show", "show"), show, OPENED_TIME, cx);
    }

    fn unseen_sidebar(&self, cx: &App) -> bool {
        self.sidebar_hidden
            && !self.reveal_shown()
            && !self.browser.woven_sidebar_visible(cx)
            && self.browser.in_front()
    }

    pub(super) fn toast_spaces(&mut self, made: Vec<u64>, cx: &mut Context<Self>) {
        let going = match self.switching {
            Some((super::Switch::Space(space), _)) => Some(space),
            _ => None,
        };
        let made: Vec<u64> = made
            .into_iter()
            .filter(|&space| Some(space) != going && space != self.space)
            .collect();
        if made.is_empty() || !self.unseen_sidebar(cx) {
            return;
        }
        let (told, at) = &mut self.spaces_toasted;
        if at.is_none_or(|at| at.elapsed() >= OPENED_TIME) {
            told.clear();
        }
        told.extend(made);
        *at = Some(Instant::now());
        let first = told[0];
        let text = match told.len() {
            1 => {
                let name = self.spaces.iter().find(|space| space.id == first);
                format!(
                    "Added the Space “{}”",
                    name.map_or("", |space| space.name.as_ref())
                )
            }
            count => format!("Added {count} Spaces"),
        };
        let shell = cx.entity().downgrade();
        let show = Rc::new(move |cx: &mut App| {
            shell
                .update(cx, |shell, cx| shell.show_made_space(first, cx))
                .ok();
        });
        self.browser
            .toast_button(&text, ("Show", "show"), show, OPENED_TIME, cx);
    }

    fn show_made_space(&mut self, space: u64, cx: &mut Context<Self>) {
        if !self.spaces.iter().any(|each| each.id == space) {
            return;
        }
        if self.sidebar_hidden && !self.reveal_shown() {
            self.toggle_sidebar(cx);
        }
        self.show_space(space, cx);
    }

    pub(super) fn window_buttons_shown(&self) -> bool {
        self.rail_width.is_none() && self.window_buttons_drawn().window
    }

    fn window_buttons_drawn(&self) -> WindowButtons {
        if self.little.is_some() {
            return WindowButtons {
                window: true,
                library: false,
                sidebar: false,
            };
        }
        window_buttons_at(
            self.library_open,
            self.library_moving(),
            self.library_at_rest(),
            !self.sidebar_hidden && self.sidebar_motion.is_none(),
        )
    }

    pub(super) fn dock(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.reveal_shown() {
            return false;
        }
        self.conceal_now(cx);
        self.sidebar_hidden = false;
        self.sidebar_motion = None;
        self.sidebar_hover(true, cx);
        self.update_menus(cx);
        log!("browser: sidebar shown");
        cx.notify();
        true
    }

    pub fn reveal_shown(&self) -> bool {
        self.revealed || self.reveal_motion.is_some()
    }

    pub(super) fn reveal_step(&self) -> Option<f32> {
        let (from, start) = self.reveal_motion?;
        let t = start.elapsed().as_secs_f32();
        if self.revealed {
            spring(t, REVEAL_IN_RESPONSE, REVEAL_IN_DAMPING).map(|eased| from + (1. - from) * eased)
        } else {
            spring(t, REVEAL_OUT_RESPONSE, REVEAL_OUT_DAMPING).map(|eased| from * (1. - eased))
        }
    }

    pub(super) fn reveal_out(&self) -> f32 {
        self.reveal_step()
            .unwrap_or(if self.revealed { 1. } else { 0. })
    }

    pub(super) fn colored_pages(&self) -> (u64, Option<(u64, f32)>) {
        let pages = self.pages();
        let (space, x) = pages[0];
        let Some(&(beside, _)) = pages.get(1) else {
            return (space, None);
        };
        let settle = self.settle.as_ref().filter(|settle| {
            self.swipe.is_none() && settle.space == space && settle.beside == Some(beside)
        });
        let t = match settle.and_then(Settle::color_left) {
            Some(left) => left,
            None => (x.abs() / self.width()).min(1.),
        };
        (space, Some((beside, t)))
    }

    pub(super) fn space_color(&self) -> Hsla {
        let (space, beside) = self.colored_pages();
        let from = self.space_color_of(space);
        let Some((beside, t)) = beside else {
            return from.into();
        };
        let to = self.space_color_of(beside);
        let mix = |from: f32, to: f32| from + (to - from) * t;
        let (r, g, b) = (mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b));
        Rgba {
            r,
            g,
            b,
            a: mix(from.a, to.a),
        }
        .into()
    }

    pub(super) fn space_color_of(&self, space: u64) -> Rgba {
        if self.private {
            return Rgba {
                r: 0.,
                g: 0.,
                b: 0.,
                a: PRIVATE_SHADE,
            };
        }
        self.palette_of(space).space_tint
    }

    pub fn window_fill(&self) -> Hsla {
        Hsla::from(self.palette.underlay).blend(self.space_color())
    }

    pub fn palette(&self) -> crate::palette::Palette {
        self.palette
    }

    pub(super) fn pointer_over(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        let side = self.from_side(x);
        let mut back = false;
        if y < 0. {
            self.left_by_last_move(cx);
        } else {
            let toward = self.reveal_heard.is_some_and(|(from, _)| side <= from);
            self.reveal_heard = Some((side, toward));
            let left = self.reveal_left.take();
            let now = cx.background_executor().now();
            back = left.is_some_and(|left| now.duration_since(left) <= REVEAL_BACK);
        }
        let in_strip = self.at_edge(x) && y >= 0.;
        self.reveal_strip = in_strip.then(|| match self.reveal_strip {
            Some((from, moved)) => (from, moved || (y - from).abs() >= REVEAL_MOVE),
            None => (y, back),
        });
        self.pointer_at(x, cx);
    }

    pub(super) fn pointer_left(&mut self, cx: &mut Context<Self>) {
        self.left_by_last_move(cx);
        if !self.revealed {
            self.reveal_wait = None;
            self.reveal_strip = None;
        }
    }

    fn left_by_last_move(&mut self, cx: &mut Context<Self>) {
        if self.reveal_heard.take().is_some_and(|(_, toward)| toward) {
            self.left_across_edge(cx);
        }
    }

    fn left_across_edge(&mut self, cx: &mut Context<Self>) {
        if self.can_reveal() && !self.revealed && self.reveal_strip.is_some() {
            log!("browser: reveal left across the edge");
            self.reveal_left = Some(cx.background_executor().now());
        }
    }

    pub fn from_reveal(&self, x: f32, width: f32) -> f32 {
        match self.right {
            true => f32::from(self.viewport.width) - width + x,
            false => x,
        }
    }

    pub fn pointer_at(&mut self, x: f32, cx: &mut Context<Self>) {
        if !self.can_reveal() {
            return;
        }
        let at_edge = self.at_edge(x);
        let x = match x < f32::MAX {
            true => self.from_side(x),
            false => x,
        };
        let held = REVEAL_INSET + self.width() + REVEAL_HOLD;
        if self.revealed_by_option {
            if x > held {
                return;
            }
            self.revealed_by_option = false;
        }
        if !at_edge {
            self.reveal_wait = None;
            self.reveal_strip = None;
            if x > held
                && self.revealed
                && self.resize.is_none()
                && !self.page_asks()
                && self.cast.is_none()
                && !self.menu_open
            {
                self.set_revealed(false, cx);
            }
        } else if !self.revealed
            && self.reveal_wait.is_none()
            && self.reveal_strip.is_some_and(|(_, moved)| moved)
            && edge_reveals(cx)
            && self.is_key_window(cx)
        {
            log!("browser: reveal waits");
            self.reveal_wait = Some(cx.spawn(async move |shell, cx| {
                cx.background_executor().timer(REVEAL_WAIT).await;
                shell
                    .update(cx, |shell, cx| {
                        shell.reveal_wait = None;
                        if shell.can_reveal() && shell.is_key_window(cx) {
                            shell.set_revealed(true, cx);
                        }
                    })
                    .ok();
            }));
        }
    }

    pub fn option_tapped(&mut self, cx: &mut Context<Self>) {
        if self.alt_keys_menu {
            return self.alt_tapped(cx);
        }
        if !self.browser.option_reveals_sidebar() {
            return;
        }
        if self.revealed_by_option {
            log!("browser: reveal away by option");
            self.set_revealed(false, cx);
        } else if !self.revealed && self.can_reveal() {
            log!("browser: reveal by option");
            self.reveal_wait = None;
            self.set_revealed(true, cx);
            self.revealed_by_option = true;
        }
    }

    fn is_key_window(&self, cx: &Context<Self>) -> bool {
        super::commands::key_shell(cx).is_none_or(|key| key == cx.weak_entity())
    }

    pub(super) fn can_reveal(&self) -> bool {
        let still = self.sidebar_motion.is_none() && self.library.is_none();
        self.sidebar_hidden && still && !self.page_fullscreen
    }

    pub(super) fn set_revealed(&mut self, revealed: bool, cx: &mut Context<Self>) {
        if revealed == self.revealed || (revealed && self.little.is_some()) {
            return;
        }
        self.reveal_motion = Some((self.reveal_out(), crate::motion::start(cx)));
        self.revealed = revealed;
        self.revealed_by_option = false;
        if revealed {
            self.reveal_window = REVEAL_INSET + self.width() + REVEAL_OVERSHOOT;
            self.browser.show_reveal(self.reveal_window, cx);
        }
        cx.notify();
    }

    pub(super) fn conceal_now(&mut self, cx: &mut Context<Self>) {
        if self.reveal_shown() {
            self.revealed = false;
            self.revealed_by_option = false;
            self.reveal_motion = None;
            self.browser.hide_reveal(cx);
        }
    }

    pub(super) fn sidebar_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let hovered = hovered && !self.sidebar_hidden;
        if hovered != self.sidebar_hovered {
            self.sidebar_hovered = hovered;
            cx.notify();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WindowButtons {
    pub window: bool,
    pub library: bool,
    pub sidebar: bool,
}

pub(super) fn window_buttons_at(
    open: bool,
    moving: bool,
    at_rest: bool,
    docked: bool,
) -> WindowButtons {
    let window = if moving {
        at_rest && (open || docked)
    } else {
        open || docked
    };
    WindowButtons {
        window,
        library: (open || moving) && !window,
        sidebar: moving && !window,
    }
}

#[cfg(test)]
mod tests {
    use std::{rc::Rc, time::Duration};

    #[cfg(target_os = "linux")]
    use gpui::MouseButton;
    use gpui::{Context, Entity, Modifiers, TestAppContext, point, px};

    use super::super::{Folders, Shell, drag::detents::shell_with, recorder::Recorder};

    #[gpui::test]
    fn a_space_made_with_the_sidebar_hidden_is_toasted(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[1], Folders::default());
        let spaces = |ids: &'static [u64]| {
            move |shell: &mut Shell, cx: &mut Context<Shell>| {
                let entry = |&id: &u64| {
                    (
                        id,
                        format!("Space {id}").into(),
                        None,
                        0,
                        "".into(),
                        "".into(),
                        "".into(),
                    )
                };
                shell.set_spaces(ids.iter().map(entry).collect(), cx)
            }
        };
        shell.update(cx, spaces(&[1, 2]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast with the sidebar shown"
        );
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        shell.update(cx, spaces(&[1]));
        shell.update(cx, spaces(&[1, 2]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast for a Space brought back"
        );
        host.behind.set(true);
        shell.update(cx, spaces(&[1, 2, 3]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast from a window behind"
        );
        host.behind.set(false);
        shell.update(cx, spaces(&[1, 2, 3, 4]));
        assert_eq!(*host.toasts.borrow(), ["Added the Space “Space 4”"]);
        shell.update(cx, spaces(&[1, 2, 3, 4, 5]));
        assert_eq!(host.toasts.borrow().last().unwrap(), "Added 2 Spaces");
        let (label, show) = host.toast_run.borrow_mut().take().expect("no Show");
        assert_eq!(label, "Show");
        cx.update(|cx| show(cx));
        assert!(
            !shell.read_with(cx, |shell, _| shell.sidebar_hidden),
            "Show left it hidden"
        );
        assert_eq!(
            host.shown.borrow().last(),
            Some(&4),
            "Show didn't show the first Space"
        );
    }

    #[gpui::test]
    fn a_new_tab_the_user_is_looking_at_is_not_toasted(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[1], Folders::default());
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        shell.update(cx, |shell, cx| {
            shell.set_selected(2, cx);
            shell.set_tabs(
                1,
                Vec::new(),
                vec![2, 1],
                Vec::new(),
                Folders::default(),
                cx,
            )
        });
        assert!(
            host.toasts.borrow().is_empty(),
            "{:?}",
            host.toasts.borrow()
        );
    }

    #[gpui::test]
    fn a_tab_opened_with_the_sidebar_hidden_is_toasted(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[1], Folders::default());
        let tabs = |today: Vec<u64>| {
            move |shell: &mut Shell, cx: &mut Context<Shell>| {
                shell.set_tabs(1, Vec::new(), today, Vec::new(), Folders::default(), cx)
            }
        };
        shell.update(cx, tabs(vec![2, 1]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast with the sidebar shown"
        );
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        shell.update(cx, tabs(vec![1, 2]));
        assert!(host.toasts.borrow().is_empty(), "a toast for tabs moved");
        shell.update(cx, tabs(vec![3, 4, 1, 2]));
        assert_eq!(*host.toasts.borrow(), ["2 New Tabs Created"]);
        shell.update(cx, tabs(vec![5, 3, 4, 1, 2]));
        assert_eq!(host.toasts.borrow().last().unwrap(), super::OPENED);
        let (label, show) = host
            .toast_run
            .borrow_mut()
            .take()
            .expect("the toast has no Show");
        assert_eq!(label, "Show");
        cx.update(|cx| show(cx));
        assert!(
            !shell.read_with(cx, |shell, _| shell.sidebar_hidden),
            "Show left it hidden"
        );
    }

    #[gpui::test]
    fn a_download_started_with_the_sidebar_hidden_is_toasted(cx: &mut TestAppContext) {
        use crate::shell::{Download, DownloadState, library::Section};
        let download = |id: u64, state: DownloadState| Download {
            id,
            name: "file.zip".into(),
            url: "https://example.com/file.zip".into(),
            path: "/tmp/file.zip".into(),
            received: 0,
            total: 0,
            state,
            open_when_done: false,
            held: false,
            started: 0.,
            profile: 0,
            private: false,
            removed: false,
        };
        let report = |downloads: Vec<Download>| {
            move |shell: &mut Shell, cx: &mut Context<Shell>| shell.set_downloads(downloads, cx)
        };
        let (shell, host) = shell_with(cx, &[], &[1], Folders::default());
        shell.update(cx, report(vec![download(1, DownloadState::Done)]));
        shell.update(cx, report(vec![download(2, DownloadState::Running)]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast with the sidebar shown"
        );
        shell.update(cx, |shell, cx| shell.toggle_sidebar(cx));
        shell.update(cx, report(vec![download(2, DownloadState::Done)]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast for a download already seen"
        );
        host.behind.set(true);
        shell.update(cx, report(vec![download(3, DownloadState::Running)]));
        assert!(
            host.toasts.borrow().is_empty(),
            "a toast from a window behind"
        );
        host.behind.set(false);
        shell.update(cx, report(vec![download(4, DownloadState::Running)]));
        assert_eq!(*host.toasts.borrow(), [super::DOWNLOADING]);
        let (label, show) = host.toast_run.borrow_mut().take().expect("no Show");
        assert_eq!(label, "Show");
        cx.update(|cx| show(cx));
        shell.read_with(cx, |shell, _| {
            assert!(shell.library_open, "Show didn't open the downloads");
            assert!(
                shell.section == Section::Downloads,
                "Show opened another section"
            );
        });
    }

    #[gpui::test]
    fn option_tapped_brings_the_hidden_sidebar_out(cx: &mut TestAppContext) {
        use crate::shell::drag::detents::shell_with;
        let (shell, host) = shell_with(cx, &[], &[1], Default::default());
        let revealed = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.revealed);
        shell.update(cx, |shell, _| shell.alt_keys_menu = false);
        shell.update(cx, |shell, cx| shell.option_tapped(cx));
        assert!(!revealed(cx), "the docked sidebar came out");
        shell.update(cx, |shell, cx| {
            shell.sidebar_hidden = true;
            shell.option_tapped(cx);
        });
        assert!(revealed(cx), "⌥ didn't bring the hidden sidebar out");
        shell.update(cx, |shell, cx| shell.pointer_at(600., cx));
        assert!(revealed(cx), "the pointer over the page sent it away");
        shell.update(cx, |shell, cx| shell.option_tapped(cx));
        assert!(!revealed(cx), "a second ⌥ didn't send it away");
        shell.update(cx, |shell, cx| {
            shell.reveal_motion = None;
            shell.option_tapped(cx);
            shell.pointer_at(100., cx);
            shell.pointer_at(600., cx);
        });
        assert!(!revealed(cx), "the pointer leaving the panel left it out");
        host.option_off.set(true);
        shell.update(cx, |shell, cx| {
            shell.reveal_motion = None;
            shell.option_tapped(cx);
        });
        assert!(!revealed(cx), "⌥ brought it out with the switch off");
    }

    #[gpui::test]
    fn only_the_key_windows_edge_reveals(cx: &mut TestAppContext) {
        let (behind, _) = shell_with(cx, &[], &[1], Default::default());
        let (key, _) = shell_with(cx, &[], &[2], Default::default());
        for shell in [&behind, &key] {
            shell.update(cx, |shell, cx| {
                shell.sidebar_hidden = true;
                shell.pointer_over(point(px(1.), px(300.)), cx);
                shell.pointer_over(point(px(1.), px(304.)), cx);
            });
        }
        cx.executor().advance_clock(super::REVEAL_WAIT * 2);
        let revealed = |shell: &Entity<Shell>, cx: &mut TestAppContext| {
            shell.read_with(cx, |shell, _| shell.revealed)
        };
        assert!(
            !revealed(&behind, cx),
            "the window behind brought its sidebar out"
        );
        assert!(
            revealed(&key, cx),
            "the key window's edge didn't bring its sidebar out"
        );
    }

    #[gpui::test]
    fn off_the_edge_brings_nothing_out(cx: &mut TestAppContext) {
        let (shell, _) = shell_with(cx, &[], &[1], Default::default());
        cx.update(|cx| cx.set_global(super::SidebarEdge(false)));
        shell.update(cx, |shell, cx| {
            shell.sidebar_hidden = true;
            shell.pointer_over(point(px(1.), px(300.)), cx);
            shell.pointer_over(point(px(1.), px(304.)), cx);
        });
        cx.executor().advance_clock(super::REVEAL_WAIT * 2);
        cx.run_until_parked();
        shell.read_with(cx, |shell, _| {
            assert!(
                !shell.revealed,
                "the edge brought the sidebar out while off"
            );
            assert!(shell.reveal_wait.is_none());
        });
        shell.update(cx, |shell, cx| {
            shell.run(crate::shell::Command::ToggleSidebar, "key", cx)
        });
        assert!(
            shell.read_with(cx, |shell, _| !shell.sidebar_hidden),
            "⌘S didn't show it"
        );
    }

    #[gpui::test]
    fn the_pointer_has_to_move_in_the_edge_to_reveal(cx: &mut TestAppContext) {
        let (shell, _) = shell_with(cx, &[], &[1], Default::default());
        let to = |shell: &Entity<Shell>, x: f32, y: f32, cx: &mut TestAppContext| {
            shell.update(cx, |shell, cx| shell.pointer_over(point(px(x), px(y)), cx));
            cx.executor().advance_clock(super::REVEAL_WAIT * 2);
            shell.read_with(cx, |shell, _| shell.revealed)
        };
        shell.update(cx, |shell, _| shell.sidebar_hidden = true);
        assert!(
            !to(&shell, 400., 300., cx),
            "the pointer over the page brought it out"
        );
        assert!(
            !to(&shell, 2., 300., cx),
            "a jump into the edge brought it out"
        );
        assert!(
            !to(&shell, 1., 301., cx),
            "a move across the edge brought it out"
        );
        assert!(
            to(&shell, 1., 304., cx),
            "a few points down the edge didn't bring it out"
        );
        shell.update(cx, |shell, cx| {
            shell.set_revealed(false, cx);
            shell.reveal_motion = None;
        });
        assert!(
            !to(&shell, 400., 304., cx),
            "the pointer over the page brought it out"
        );
        assert!(
            !to(&shell, 2., 200., cx),
            "a jump back into the edge brought it out"
        );
        assert!(
            to(&shell, 2., 196., cx),
            "a few points up the edge didn't bring it out"
        );
    }

    #[gpui::test]
    fn the_hidden_sidebars_window_hears_the_pointer_leave_for_the_page(cx: &mut TestAppContext) {
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(Rc::new(Recorder::default()), cx));
        shell.update(cx, |shell, cx| {
            shell.sidebar_hidden = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
        cx.simulate_mouse_move(point(px(1.), px(306.)), None, Modifiers::none());
        assert!(
            shell.read_with(cx, |shell, _| shell.reveal_wait.is_some()),
            "the pointer moving down the edge didn't start the wait"
        );
        cx.simulate_event(gpui::MouseExitEvent {
            position: point(px(-1.), px(-1.)),
            pressed_button: None,
            modifiers: Modifiers::none(),
        });
        cx.executor().advance_clock(super::REVEAL_WAIT * 2);
        cx.run_until_parked();
        assert!(
            !shell.read_with(cx, |shell, _| shell.revealed),
            "the pointer gone onto the page brought the sidebar out"
        );
    }

    #[gpui::test]
    fn a_pointer_leaving_the_edge_for_the_page_leaves_the_sidebar_hidden(cx: &mut TestAppContext) {
        let (shell, _) = shell_with(cx, &[], &[1], Default::default());
        shell.update(cx, |shell, cx| {
            shell.sidebar_hidden = true;
            shell.pointer_over(point(px(1.), px(300.)), cx);
            shell.pointer_over(point(px(1.), px(306.)), cx);
            shell.pointer_left(cx);
        });
        cx.executor().advance_clock(super::REVEAL_WAIT * 2);
        assert!(
            !shell.read_with(cx, |shell, _| shell.revealed),
            "the pointer gone onto the page brought the sidebar out"
        );
    }

    fn move_to(shell: &Entity<Shell>, wait: u64, x: f32, y: f32, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(wait));
        shell.update(cx, |shell, cx| shell.pointer_over(point(px(x), px(y)), cx));
    }

    fn leave(shell: &Entity<Shell>, wait: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(wait));
        shell.update(cx, |shell, cx| {
            shell.pointer_over(point(px(-1.), px(-1.)), cx);
            shell.pointer_left(cx);
        });
    }

    fn out_after_the_wait(shell: &Entity<Shell>, cx: &mut TestAppContext) -> bool {
        cx.executor().advance_clock(super::REVEAL_WAIT * 2);
        cx.run_until_parked();
        shell.read_with(cx, |shell, _| shell.revealed)
    }

    fn hidden_sidebar(cx: &mut TestAppContext) -> Entity<Shell> {
        let (shell, _) = shell_with(cx, &[], &[1], Default::default());
        shell.update(cx, |shell, _| shell.sidebar_hidden = true);
        shell
    }

    fn put_away(shell: &Entity<Shell>, cx: &mut TestAppContext) {
        shell.update(cx, |shell, cx| {
            shell.set_revealed(false, cx);
            shell.reveal_motion = None;
        });
        move_to(shell, 0, 400., 300., cx);
    }

    #[gpui::test]
    fn a_pointer_back_at_the_edge_after_an_overshoot_reveals(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        move_to(&shell, 0, 400., 300., cx);
        move_to(&shell, 16, 2., 300., cx);
        leave(&shell, 16, cx);
        move_to(&shell, 200, 1., 300., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "back at the edge after an overshoot, the pointer didn't bring the sidebar out"
        );
        put_away(&shell, cx);
        move_to(&shell, 16, 2., 300., cx);
        cx.executor().advance_clock(Duration::from_millis(16));
        shell.update(cx, |shell, cx| shell.pointer_left(cx));
        move_to(&shell, 200, 1., 300., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "back at the edge after a leave alone, the pointer didn't bring the sidebar out"
        );
    }

    #[gpui::test]
    fn a_pointer_heard_only_at_the_edge_reveals_after_an_overshoot(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        leave(&shell, 0, cx);
        move_to(&shell, 1500, 8., 300., cx);
        move_to(&shell, 8, 2., 300., cx);
        leave(&shell, 8, cx);
        move_to(&shell, 200, 1., 300., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "back at the edge after an overshoot from the page, the pointer didn't bring the \
             sidebar out"
        );
    }

    #[gpui::test]
    fn a_pointer_heard_once_at_the_edge_has_to_move_along_it_after_leaving(
        cx: &mut TestAppContext,
    ) {
        let shell = hidden_sidebar(cx);
        leave(&shell, 0, cx);
        move_to(&shell, 1500, 1., 300., cx);
        leave(&shell, 300, cx);
        move_to(&shell, 200, 0., 300., cx);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a pointer jumping back to the edge from the page brought the sidebar out"
        );
    }

    #[gpui::test]
    fn a_pointer_stopped_at_the_edge_reveals_as_it_drifts(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        for x in [30., 9., 4., 1.] {
            move_to(&shell, 50, x, 300., cx);
        }
        assert!(
            !out_after_the_wait(&shell, cx),
            "a pointer coming straight in brought the sidebar out"
        );
        move_to(&shell, 300, 1., 304., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "a drift along the edge didn't bring the sidebar out"
        );
        put_away(&shell, cx);
        for x in [30., 9., 4., 1.] {
            move_to(&shell, 50, x, 300., cx);
        }
        move_to(&shell, 300, 1., 300., cx);
        leave(&shell, 100, cx);
        move_to(&shell, 400, 2., 300., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "a drift out across the edge and back didn't bring the sidebar out"
        );
    }

    #[gpui::test]
    fn a_pointer_passing_out_across_the_edge_brings_nothing_out(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        move_to(&shell, 0, 400., 300., cx);
        move_to(&shell, 16, 2., 300., cx);
        leave(&shell, 16, cx);
        cx.executor().advance_clock(super::REVEAL_BACK);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a pointer gone out across the edge brought the sidebar out"
        );
        assert!(shell.read_with(cx, |shell, _| shell.reveal_wait.is_none()));
    }

    #[gpui::test]
    fn a_late_return_has_to_move_along_the_edge(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        move_to(&shell, 0, 400., 300., cx);
        move_to(&shell, 16, 2., 300., cx);
        leave(&shell, 16, cx);
        move_to(&shell, 1100, 1., 300., cx);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a return 1.1 s after leaving brought the sidebar out"
        );
        move_to(&shell, 16, 1., 304., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "a move along the edge after a late return didn't bring the sidebar out"
        );
    }

    #[gpui::test]
    fn a_pointer_back_from_the_page_has_to_move_along_the_edge(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        move_to(&shell, 0, 2., 300., cx);
        move_to(&shell, 16, 8., 300., cx);
        leave(&shell, 16, cx);
        move_to(&shell, 50, 2., 300., cx);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a pointer back from the page brought the sidebar out"
        );
    }

    #[gpui::test]
    fn a_return_passing_on_in_brings_nothing_out(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        move_to(&shell, 0, 400., 300., cx);
        move_to(&shell, 16, 2., 300., cx);
        leave(&shell, 16, cx);
        move_to(&shell, 200, 1., 300., cx);
        move_to(&shell, 50, 30., 300., cx);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a pointer passing on in through the edge brought the sidebar out"
        );
    }

    #[gpui::test]
    fn a_leave_with_the_sidebar_out_leaves_nothing_behind(cx: &mut TestAppContext) {
        let shell = hidden_sidebar(cx);
        shell.update(cx, |shell, _| shell.sidebar_hidden = false);
        move_to(&shell, 0, 400., 300., cx);
        move_to(&shell, 16, 2., 300., cx);
        leave(&shell, 16, cx);
        shell.update(cx, |shell, _| shell.sidebar_hidden = true);
        move_to(&shell, 200, 1., 300., cx);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a leave while the sidebar was docked counted after it hid"
        );
        move_to(&shell, 16, 1., 304., cx);
        assert!(out_after_the_wait(&shell, cx), "the edge didn't reveal");
        move_to(&shell, 16, 2., 310., cx);
        leave(&shell, 16, cx);
        move_to(&shell, 200, 1., 310., cx);
        assert!(
            out_after_the_wait(&shell, cx),
            "the revealed sidebar went away"
        );
        put_away(&shell, cx);
        move_to(&shell, 16, 1., 310., cx);
        assert!(
            !out_after_the_wait(&shell, cx),
            "a leave while the sidebar was out counted after it went away"
        );
    }

    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn a_pointer_back_from_a_band_drag_leaves_the_sidebar_hidden(cx: &mut TestAppContext) {
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(Rc::new(Recorder::default()), cx));
        shell.update(cx, |shell, cx| {
            shell.sidebar_hidden = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
        cx.simulate_mouse_down(
            point(px(1.), px(300.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_event(gpui::MouseExitEvent {
            position: point(px(1.), px(300.)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        });
        cx.simulate_mouse_up(
            point(px(1.), px(300.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.simulate_mouse_move(point(px(2.), px(300.)), None, Modifiers::none());
        cx.executor().advance_clock(super::REVEAL_WAIT * 2);
        cx.run_until_parked();
        assert!(
            !shell.read_with(cx, |shell, _| shell.revealed),
            "the pointer back from a drag of the window's edge brought the sidebar out"
        );
    }
}
