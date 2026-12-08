use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, Bounds, Context, Pixels, Task, Window};

use super::{Shell, Space, TILE_RADIUS};
use crate::tokens::shell::media::motion::{DRAWER, FOLD, OPEN};
use crate::tokens::shell::{MEDIA_GAP, MEDIA_OPEN_GAP, MEDIA_PEEK, MEDIA_REST};
use crate::woven2_settings::Ui2Prefs;

const MOST: usize = 3;

#[derive(Default)]
pub(super) struct MediaStack {
    order: RefCell<Vec<u64>>,
    hovered: bool,
    open: bool,
    turned: Option<Instant>,
    wait: Option<Task<()>>,
    leaving: Option<(u64, usize, Instant)>,
    logged: Option<bool>,
    video_drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    video_shown: Option<(u64, Bounds<Pixels>)>,
    drawer: Option<u64>,
    drawer_open: bool,
    drawer_turned: Option<Instant>,
    slid: Option<f32>,
    sliding: bool,
    drawer_logged: Option<u64>,
}

impl Shell {
    pub(super) fn media_players(&self) -> Vec<u64> {
        let mut playing: Vec<u64> = (self.tabs.iter())
            .filter(|(tab, each)| each.page.media && !self.on_screen(**tab) && self.lists(**tab))
            .map(|(tab, _)| *tab)
            .collect();
        playing.sort_unstable();
        let mut order = self.media_stack.order.borrow_mut();
        order.retain(|tab| playing.contains(tab));
        for tab in playing {
            if !order.contains(&tab) {
                order.push(tab);
            }
        }
        order.iter().rev().take(MOST).copied().collect()
    }

    pub(super) fn lists(&self, tab: u64) -> bool {
        let in_space = |space: &Space| space.pinned.contains(&tab) || space.today.contains(&tab);
        self.all_favorites.contains(&tab) || self.spaces.iter().any(in_space)
    }

    pub(super) fn list_bottom(&self) -> f32 {
        self.over_safe_start() + self.update_banner_room() + self.media_room()
    }

    pub(super) fn media_room(&self) -> f32 {
        match self.media_players().len() {
            0 => 0.,
            n => MEDIA_REST + (n - 1) as f32 * MEDIA_PEEK + MEDIA_GAP,
        }
    }

    fn media_video(&self, cx: &App) -> Option<u64> {
        let preview = cx
            .try_global::<Ui2Prefs>()
            .is_none_or(|p| p.hover_video_preview);
        if self.sidebar_hidden || !preview {
            return None;
        }
        (self.media_players().into_iter()).find(|tab| self.page(*tab).media_video)
    }

    pub(super) fn step_media_stack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.media_players().is_empty() && self.media_stack.leaving.is_none() {
            let stack = &mut self.media_stack;
            (stack.hovered, stack.open, stack.turned) = (false, false, None);
            (stack.wait, stack.logged) = (None, None);
            (stack.drawer, stack.drawer_open, stack.drawer_turned) = (None, false, None);
            (stack.slid, stack.sliding, stack.drawer_logged) = (None, false, None);
            self.place_media_video(false, cx);
            return;
        }
        let stack = &mut self.media_stack;
        let moving = stack
            .turned
            .is_some_and(|turned| now.saturating_duration_since(turned).as_secs_f32() < OPEN);
        if !moving {
            stack.turned = None;
        }
        let drawing = (stack.drawer_turned)
            .is_some_and(|turned| now.saturating_duration_since(turned).as_secs_f32() < DRAWER);
        if !drawing {
            stack.drawer_turned = None;
            if !stack.drawer_open {
                stack.drawer = None;
            }
        }
        let shown = stack.drawer.filter(|_| stack.drawer_open);
        if !drawing && stack.drawer_logged != shown {
            stack.drawer_logged = shown;
            match shown {
                Some(tab) => log!("browser: media volume drawer {tab} open"),
                None => log!("browser: media volume drawer closed"),
            }
        }
        let moving = moving || drawing;
        let folding = stack
            .leaving
            .is_some_and(|(_, _, at)| now.saturating_duration_since(at).as_secs_f32() < FOLD);
        if !folding {
            stack.leaving = None;
        }
        let open = stack.open;
        self.place_media_video(open && !moving && !folding, cx);
        if moving || folding {
            window.request_animation_frame();
            return;
        }
        let stack = &mut self.media_stack;
        if stack.logged != Some(open) {
            stack.logged = Some(open);
            log!(
                "browser: media stack {}",
                if open { "open" } else { "rest" }
            );
        }
    }

    fn place_media_video(&mut self, settled: bool, cx: &mut Context<Self>) {
        let drawn = self.media_stack.video_drawn.get();
        let want = (settled.then(|| self.media_video(cx)).flatten()).zip(drawn);
        let shown = self.media_stack.video_shown;
        if want == shown {
            return;
        }
        if let Some((tab, _)) = shown.filter(|(tab, _)| want.is_none_or(|(to, _)| to != *tab)) {
            log!("browser: card video {tab} none");
            self.browser.show_video(tab, None, 0., cx);
        }
        if let Some((tab, at)) = want {
            let (x, y) = (f32::from(at.origin.x), f32::from(at.origin.y));
            let (w, h) = (f32::from(at.size.width), f32::from(at.size.height));
            log!("browser: card video {tab} at {x} {y} {w} {h}");
            self.browser
                .show_video(tab, Some(at), TILE_RADIUS - MEDIA_OPEN_GAP, cx);
        }
        self.media_stack.video_shown = want;
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{AppContext, Entity, TestAppContext};

    use crate::shell::{Folders, Page, Shell, recorder::Recorder};
    use crate::woven2_settings::Ui2Prefs;

    fn space(shell: &mut Shell, tabs: Vec<u64>, cx: &mut gpui::Context<Shell>) {
        let space = (1, "Home".into(), None, 1, "".into(), "".into(), "".into());
        shell.set_spaces(vec![space], cx);
        shell.set_space(1, cx);
        shell.set_tabs(1, Vec::new(), tabs, Vec::new(), Folders::default(), cx);
        shell.set_selected(1, cx);
    }

    fn shell(cx: &mut TestAppContext) -> (Entity<Shell>, Rc<Recorder>) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| space(shell, vec![1, 2, 3, 4, 5], cx));
        (shell, host)
    }

    fn playing(shell: &mut Shell, tab: u64, media_playing: bool, cx: &mut gpui::Context<Shell>) {
        let page = Page {
            media: true,
            media_playing,
            media_picture_in_picture: true,
            media_video: true,
            ..shell.page(tab).clone()
        };
        shell.set_page(tab, page, cx);
    }

    #[gpui::test]
    fn hover_video_preview_off_hides_the_video_but_keeps_the_player(cx: &mut TestAppContext) {
        let (shell, _host) = shell(cx);
        shell.update(cx, |shell, cx| playing(shell, 2, true, cx));
        shell.read_with(cx, |shell, cx| {
            assert_eq!(shell.media_video(cx), Some(2));
        });
        cx.update(|cx| {
            cx.set_global(Ui2Prefs {
                hover_video_preview: false,
                ..Ui2Prefs::default()
            })
        });
        shell.read_with(cx, |shell, cx| {
            assert_eq!(shell.media_video(cx), None);
            assert_eq!(shell.media_players(), [2]);
        });
    }

    #[gpui::test]
    fn a_player_is_for_the_tabs_its_window_lists(cx: &mut TestAppContext) {
        let (shell, host) = shell(cx);
        let private = cx.new(|cx| Shell::private_window(host, 9, "Private".into(), 1, cx));
        let tabs = |shell: &mut Shell, cx: &mut gpui::Context<Shell>| {
            let other = (5, "Work".into(), None, 1, "".into(), "".into(), "".into());
            let home = (1, "Home".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![home, other], cx);
            shell.set_tabs(
                1,
                Vec::new(),
                vec![1, 2, 3],
                Vec::new(),
                Folders::default(),
                cx,
            );
            shell.set_tabs(5, vec![6], Vec::new(), Vec::new(), Folders::default(), cx);
            shell.set_tabs(9, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_favorites(vec![(7, 1)], cx);
            for tab in [6, 7, 10] {
                playing(shell, tab, true, cx);
            }
        };
        shell.update(cx, |shell, cx| {
            tabs(shell, cx);
            assert_eq!(shell.media_players(), [7, 6]);
        });
        private.update(cx, |shell, cx| {
            tabs(shell, cx);
            shell.set_selected(1, cx);
            assert_eq!(shell.media_players(), [10]);
        });
    }
}
