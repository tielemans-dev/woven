use std::cell::Cell;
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
    order: Vec<u64>,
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

impl MediaStack {
    pub(super) fn forget(&mut self, tab: u64) {
        self.order.retain(|id| *id != tab);
    }

    pub(super) fn retain(&mut self, open: impl Fn(&u64) -> bool) {
        self.order.retain(open);
    }

    pub(super) fn update(&mut self, tab: u64, old: &super::Page, page: &super::Page) {
        if page.unloaded || (!page.media && (!page.muted || old.url != page.url)) {
            self.forget(tab);
        } else if (!old.media || old.unloaded || (!old.media_playing && page.media_playing))
            && !self.order.contains(&tab)
        {
            self.order.push(tab);
        }
    }
}

impl Shell {
    pub fn user_media_tab(&self, tab: u64) -> bool {
        let Some(front) = self.shown_space() else {
            return false;
        };
        if tab == 0 || !front.agent.is_empty() || self.is_sign_in() {
            return false;
        }
        let lead = self.favorite_split(tab).map_or(tab, |split| split.tabs[0]);
        let holder = self.favorite_holders.get(&lead);
        self.spaces.iter().any(|space| {
            (space.id == front.id
                || (!self.private && front.profile != 0 && space.profile == front.profile))
                && space.agent.is_empty()
                && (super::commands::space_tabs(space).any(|id| id == tab)
                    || holder.is_some_and(|id| [space.id, space.profile].contains(id)))
        })
    }

    pub fn media_sources(&self) -> impl Iterator<Item = u64> + '_ {
        self.media_stack.order.iter().rev().copied().filter(|&tab| {
            let page = self.page(tab);
            (page.media || page.muted) && !page.unloaded && self.user_media_tab(tab)
        })
    }

    pub fn can_preview_media(&self, tab: u64, cx: &App) -> bool {
        let page = self.page(tab);
        self.desktop.active
            && !self.page_fullscreen
            && page.media
            && page.media_video
            && page.media_playing
            && page.media_picture_in_picture
            && !page.system_engine
            && !self.on_screen(tab)
            && !self.drm_notes.contains_key(&tab)
            && !page.camera
            && !page.microphone
            && !page.sharing
            && !page.shared
            && cx
                .try_global::<Ui2Prefs>()
                .is_some_and(|p| p.hover_video_preview)
    }

    pub fn preview_media(&mut self, tab: u64, at: Option<Bounds<Pixels>>, cx: &mut App) {
        if at.is_none() && self.media_stack.video_shown.is_none_or(|(id, _)| id != tab) {
            return;
        }
        let want = at.filter(|_| {
            self.can_preview_media(tab, cx) && self.media_sources().any(|id| id == tab)
        });
        self.place_video(want.map(|rect| (tab, rect)), cx);
    }

    pub fn control_media(
        &mut self,
        tab: u64,
        action: woven_ui::view::MediaOperation,
        cx: &mut Context<Self>,
    ) {
        use super::MediaAction;
        use woven_ui::view::MediaOperation as Op;
        if !self.media_sources().any(|id| id == tab) {
            return;
        }
        let page = self.page(tab);
        let step = match action {
            Op::Show => {
                self.set_new_tab(false, cx);
                if self.script_select(tab, cx) {
                    self.browser.reveal_woven_tab(tab, cx);
                }
                return;
            }
            Op::Play(true) if page.media && !page.media_playing => MediaAction::Play,
            Op::Play(false) if page.media_playing => MediaAction::Pause,
            Op::Previous if page.media_previous => MediaAction::Previous,
            Op::Next if page.media_next => MediaAction::Next,
            Op::Float
                if page.media_picture_in_picture && page.media_playing && !page.system_engine =>
            {
                MediaAction::PictureInPicture
            }
            Op::Mute(on) if on != page.muted => {
                self.browser.set_muted(tab, on, cx);
                return;
            }
            Op::Volume(level) if level <= 100 && page.media && !page.system_engine => {
                self.browser.set_volume(tab, f32::from(level) / 100., cx);
                return;
            }
            Op::Dismiss => {
                let playing = page.media_playing;
                self.media_stack.forget(tab);
                cx.notify();
                if !playing {
                    return;
                }
                MediaAction::Pause
            }
            _ => return,
        };
        self.browser.media(tab, step, cx);
    }

    pub(super) fn media_players(&self) -> Vec<u64> {
        self.media_sources()
            .filter(|&tab| !self.on_screen(tab))
            .take(MOST)
            .collect()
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
        if self.desktop.active {
            if let Some((tab, _)) = self.media_stack.video_shown
                && (!self.can_preview_media(tab, cx) || !self.user_media_tab(tab))
            {
                self.place_video(None, cx);
            }
            return;
        }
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
        self.place_video(want, cx);
    }

    fn place_video(&mut self, want: Option<(u64, Bounds<Pixels>)>, cx: &mut App) {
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
    fn media_controls_stay_with_the_source_and_respect_its_current_capabilities(
        cx: &mut TestAppContext,
    ) {
        use woven_ui::view::MediaOperation as Op;
        let (shell, host) = shell(cx);
        shell.update(cx, |shell, cx| {
            playing(shell, 2, true, cx);
            playing(shell, 3, false, cx);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [3, 2]);
            host.take();
            for action in [Op::Play(true), Op::Next, Op::Previous, Op::Volume(101)] {
                shell.control_media(2, action, cx);
            }
            shell.control_media(3, Op::Float, cx);
            shell.control_media(1, Op::Mute(true), cx);
            assert!(host.take().is_empty());
            assert!(host.muted.borrow().is_empty());
            shell.control_media(2, Op::Mute(true), cx);
            shell.control_media(2, Op::Volume(80), cx);
            shell.control_media(2, Op::Float, cx);
            shell.control_media(3, Op::Play(true), cx);
            assert_eq!(*host.muted.borrow(), [(2, true)]);
            assert_eq!(
                host.take(),
                ["volume 2 0.80", "media 2 PictureInPicture", "media 3 Play"]
            );
            shell.control_media(2, Op::Dismiss, cx);
            assert_eq!(host.take(), ["media 2 Pause"]);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [3]);
            playing(shell, 2, false, cx);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [3]);
            playing(shell, 2, true, cx);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [2, 3]);
            space(shell, vec![1, 3], cx);
            host.take();
            shell.control_media(2, Op::Play(false), cx);
            shell.control_media(2, Op::Show, cx);
            assert!(host.take().is_empty());
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [3]);
        });
    }

    #[gpui::test]
    fn media_can_return_to_a_sibling_space_but_cannot_cross_profiles_or_agent_spaces(
        cx: &mut TestAppContext,
    ) {
        use woven_ui::view::MediaOperation as Op;
        let (shell, host) = shell(cx);
        shell.update(cx, |shell, cx| {
            let room = |id, profile, agent: &str| {
                (
                    id,
                    format!("Space {id}").into(),
                    None,
                    profile,
                    "".into(),
                    agent.to_string().into(),
                    "".into(),
                )
            };
            shell.set_spaces(
                vec![
                    room(1, 10, ""),
                    room(2, 10, ""),
                    room(3, 20, ""),
                    room(4, 10, "agent"),
                ],
                cx,
            );
            for id in 1..=4 {
                shell.set_tabs(id, vec![], vec![id * 11], vec![], Folders::default(), cx);
                playing(shell, id * 11, true, cx);
            }
            shell.set_selected(11, cx);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [22, 11]);
            host.take();
            for tab in [33, 44] {
                shell.control_media(tab, Op::Show, cx);
                shell.control_media(tab, Op::Play(false), cx);
            }
            assert!(host.take().is_empty());
            shell.control_media(22, Op::Show, cx);
            assert!(host.take().contains(&"select 22".into()));
            assert_eq!(host.shown.borrow().last(), Some(&2));
            shell.set_space(3, cx);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [33]);
            host.take();
            shell.control_media(22, Op::Volume(50), cx);
            assert!(host.take().is_empty());
        });
    }

    #[gpui::test]
    fn muting_can_drop_the_session_but_the_tab_keeps_its_unmute_control(cx: &mut TestAppContext) {
        use woven_ui::view::{MediaOperation as Op, TabOperation};
        let (shell, host) = shell(cx);
        shell.update(cx, |shell, cx| {
            playing(shell, 2, true, cx);
            let muted = Page {
                muted: true,
                ..Default::default()
            };
            shell.set_page(2, muted.clone(), cx);
            assert_eq!(shell.media_sources().collect::<Vec<_>>(), [2]);
            host.take();
            shell.control_media(2, Op::Play(true), cx);
            shell.control_media(2, Op::Volume(30), cx);
            shell.control_media(2, Op::Mute(false), cx);
            assert_eq!(*host.muted.borrow(), [(2, false)]);
            assert!(host.take().is_empty());
            shell.control_media(2, Op::Dismiss, cx);
            assert!(shell.media_sources().next().is_none());
            shell.tab_operation(2, TabOperation::Mute(false), cx);
            assert_eq!(*host.muted.borrow(), [(2, false), (2, false)]);
            shell.set_page(2, Page::default(), cx);
            playing(shell, 2, true, cx);
            shell.set_page(2, muted.clone(), cx);
            shell.set_page(
                2,
                Page {
                    url: "https://new.test/".into(),
                    ..muted
                },
                cx,
            );
            assert!(shell.media_sources().next().is_none());
        });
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
