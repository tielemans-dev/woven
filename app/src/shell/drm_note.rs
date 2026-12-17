use gpui::{
    App, Context, FontWeight, KeyBinding, MouseButton, SharedString, actions, div, prelude::*, px,
};

use super::{
    KEY_CONTEXT, Shell, TITLE,
    permission::{BESIDE_CLOSE, BUTTONS_TOP, card_button_wrapping, card_close, card_listener},
};
use crate::default_browser::Os;
use crate::tooltip::{Anchor, Tip};
use crate::widevine::Widevine;

const SWITCH_WORDS: &str = "This site's video needs Safari's engine. Play it in this tab.";
const SWITCH: &str = "Play in This Tab";
const WORDS: &str = concat!(
    "This site's video needs a module ",
    env!("PRODUCT_NAME"),
    " doesn't have yet."
);
const PLAYREADY_WINDOWS_11: &str = concat!(
    "This site's video needs Windows 11, where ",
    env!("PRODUCT_NAME"),
    " plays it."
);
const PLAYREADY_X64: &str = concat!(
    "This site's video needs an Intel or AMD PC. ",
    env!("PRODUCT_NAME"),
    " can't play it on ARM."
);
const PLAYREADY_HARDWARE: &str =
    "This site's video needs hardware DRM, which this PC's graphics don't offer.";
const PLAYREADY_PRIVATE: &str = "This site's video doesn't play in a private window.";
const OPEN_SAFARI: &str = "Open in Safari";
const OPEN_SAFARI_PRIVATE: &str = "Open in Safari, not private";
const OPEN_DEFAULT: &str = "Open in Default Browser";
const OPEN_DEFAULT_PRIVATE: &str = "Open in Default Browser, not private";
const WIDEVINE: &str = "com.widevine.alpha";
const WIDEVINE_WORDS: &str = concat!(
    "This site's video needs Google's Widevine module, which ",
    env!("PRODUCT_NAME"),
    " can download from Google."
);
const WIDEVINE_DOWNLOAD: &str = "Download from Google";
const WIDEVINE_FAILED_WORDS: &str = "Google's Widevine module didn't download.";
const WIDEVINE_RETRY: &str = "Try Again";
const WIDEVINE_DOWNLOADING_WORDS: &str = "Downloading Google's Widevine module…";
const WIDEVINE_RESTART_WORDS: &str = concat!(
    "Google's Widevine module is ready. Restart ",
    env!("PRODUCT_NAME"),
    " to play this video."
);
const WIDEVINE_RESTART: &str = crate::widevine::RESTART;
const CLOSE_TIP: &str = "Don't Show for This Site";
const OUTPUT_RESTRICTED: &str = "output-restricted";
const OUTPUT_WORDS: &str =
    "This video needs a protected display connection. A dock or adapter may be limiting it.";
const OUTPUT_CLOSE_TIP: &str = "Close";
const MOVED: &str = "moved";
const MOVED_AD_BLOCKING: &str = "moved-ad-blocking";
const MOVED_WORDS: &str =
    "This tab moved to Safari's engine to play its video. Extensions don't run there.";
const MOVED_AD_BLOCKING_WORDS: &str = "This tab moved to Safari's engine to play its video. Extensions and ad blocking don't run there.";
const MOVE_BACK: &str = "Move Back";
const TYPED: &str = "typed";
const CAPTURING: &str = "capturing";
const TYPED_WORDS: &str = "This site's video needs Safari's engine. Moving there reloads the page, without what you typed.";
const CAPTURING_WORDS: &str = "This site's video needs Safari's engine. Moving there reloads the page and stops its camera, microphone or screen.";
const CLOSE_KEY: &str = "drm-note-close";

actions!(drm_note, [CloseNote]);

fn safaris(note: &str) -> bool {
    matches!(note, OUTPUT_RESTRICTED | MOVED | MOVED_AD_BLOCKING)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elsewhere {
    Safari,
    DefaultBrowser,
}

impl Elsewhere {
    pub fn on(os: Os, is_default: impl FnOnce() -> bool) -> Option<Self> {
        match os {
            Os::Mac => Some(Self::Safari),
            Os::Windows => (!is_default()).then_some(Self::DefaultBrowser),
            Os::Linux | Os::Flatpak => None,
        }
    }

    fn label(self, private: bool) -> &'static str {
        match (self, private) {
            (Self::Safari, false) => OPEN_SAFARI,
            (Self::Safari, true) => OPEN_SAFARI_PRIVATE,
            (Self::DefaultBrowser, false) => OPEN_DEFAULT,
            (Self::DefaultBrowser, true) => OPEN_DEFAULT_PRIVATE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    Switch,
    DownloadWidevine,
    RestartForWidevine,
    Elsewhere,
    MoveBack,
}

impl Offer {
    fn id(self) -> &'static str {
        match self {
            Offer::Switch => "drm-note-switch",
            Offer::DownloadWidevine => "drm-note-widevine",
            Offer::RestartForWidevine => "drm-note-restart",
            Offer::Elsewhere => "drm-note-elsewhere",
            Offer::MoveBack => "drm-note-move-back",
        }
    }

    fn take(self, shell: &mut Shell, cx: &mut Context<Shell>) {
        match self {
            Offer::Switch => shell.use_system_engine(cx),
            Offer::DownloadWidevine => shell.download_widevine(cx),
            Offer::RestartForWidevine => shell.restart_for_widevine(cx),
            Offer::Elsewhere => shell.open_elsewhere(cx),
            Offer::MoveBack => shell.move_back(cx),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayReady {
    #[default]
    None,
    Windows11,
    X64,
    Hardware,
}

impl PlayReady {
    pub fn from_core(needs: i32) -> Self {
        match u32::try_from(needs).unwrap_or(crate::bc::BC_PLAYREADY_NONE) {
            crate::bc::BC_PLAYREADY_WINDOWS_11 => Self::Windows11,
            crate::bc::BC_PLAYREADY_X64 => Self::X64,
            crate::bc::BC_PLAYREADY_HARDWARE => Self::Hardware,
            _ => Self::None,
        }
    }
}

pub(super) fn escape_binding() -> KeyBinding {
    KeyBinding::new("escape", CloseNote, Some(KEY_CONTEXT))
}

pub(super) fn bind(cx: &mut App) {
    cx.bind_keys([escape_binding()]);
    cx.on_action(|_: &CloseNote, cx| {
        let shell = super::commands::key_shell(cx);
        let closed = shell.and_then(|shell| shell.update(cx, Shell::escape_drm_note).ok());
        if !closed.unwrap_or(false) {
            cx.propagate();
        }
    });
}

impl Shell {
    pub fn set_media_unsupported(&mut self, tab: u64, key_system: &str, cx: &mut Context<Self>) {
        let changed = match key_system.is_empty() {
            true => self.drm_notes.remove(&tab).is_some(),
            false => {
                self.drm_notes
                    .insert(tab, key_system.to_owned().into())
                    .as_deref()
                    != Some(key_system)
            }
        };
        if changed {
            cx.notify();
        }
    }

    pub(super) fn drm_note(&self) -> Option<&SharedString> {
        let playing = self.page(self.selected).system_engine;
        let asked = self.page_asks();
        self.drm_notes
            .get(&self.selected)
            .filter(|key_system| safaris(key_system) == playing && !asked)
    }

    fn safaris_note(&self) -> bool {
        self.drm_note()
            .is_some_and(|key_system| safaris(key_system))
    }

    fn moved_note(&self) -> bool {
        self.drm_note()
            .is_some_and(|key_system| matches!(key_system.as_ref(), MOVED | MOVED_AD_BLOCKING))
    }

    fn close_drm_note(&mut self, cx: &mut Context<Self>) {
        if self.drm_note().is_none() {
            return;
        }
        let tab = self.selected;
        log!("browser: drm note {tab} closed");
        if !self.safaris_note() {
            self.browser.close_media_note(tab, cx);
        }
        self.drm_notes.remove(&tab);
        cx.notify();
    }

    fn hover_drm_close(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let busy = self.dragging().is_some();
        let frame = self.button_frames.borrow().get(CLOSE_KEY).copied();
        let name = if self.safaris_note() {
            OUTPUT_CLOSE_TIP
        } else {
            CLOSE_TIP
        };
        let tip = frame
            .filter(|_| hovered && !busy)
            .map(|frame| (Tip::named(name.into()), Anchor::under(frame, self.viewport)));
        self.hover_tip(tip, cx);
    }

    fn escape_drm_note(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = !self.sidebar_hidden || self.revealed;
        let in_front = shown && self.library.is_none();
        if !in_front || self.drm_note().is_none() {
            return false;
        }
        self.close_drm_note(cx);
        true
    }

    fn can_switch(&self) -> bool {
        self.browser.can_use_system_engine()
    }

    fn use_system_engine(&mut self, cx: &mut Context<Self>) {
        if self.drm_note().is_none() || self.safaris_note() || !self.can_switch() {
            return;
        }
        self.browser.use_system_engine(self.selected, cx);
    }

    fn move_back(&mut self, cx: &mut Context<Self>) {
        if !self.moved_note() {
            return;
        }
        self.browser.leave_system_engine(self.selected, cx);
    }

    fn widevine_offer(&self) -> Option<Widevine> {
        let state = self.browser.widevine();
        let offered = state != Widevine::None;
        let widevine = |key_system: &&SharedString| offered && key_system.as_ref() == WIDEVINE;
        self.drm_note().filter(widevine).map(|_| state)
    }

    fn download_widevine(&mut self, cx: &mut Context<Self>) {
        if !self.widevine_offer().is_some_and(Widevine::downloadable) {
            return;
        }
        log!("browser: widevine download");
        self.browser.download_widevine(cx);
    }

    fn restart_for_widevine(&mut self, cx: &mut Context<Self>) {
        if self.widevine_offer() != Some(Widevine::Restart) {
            return;
        }
        log!("browser: widevine restart");
        self.browser.restart(cx);
    }

    fn widevine_note(state: Widevine) -> (&'static str, Option<(Offer, &'static str)>) {
        let download = |label| Some((Offer::DownloadWidevine, label));
        match state {
            Widevine::Absent => (WIDEVINE_WORDS, download(WIDEVINE_DOWNLOAD)),
            Widevine::Failed => (WIDEVINE_FAILED_WORDS, download(WIDEVINE_RETRY)),
            Widevine::Downloading => (WIDEVINE_DOWNLOADING_WORDS, None),
            Widevine::Restart => (
                WIDEVINE_RESTART_WORDS,
                Some((Offer::RestartForWidevine, WIDEVINE_RESTART)),
            ),
            Widevine::Ready | Widevine::None => (WORDS, None),
        }
    }

    fn unplayable_words(&self) -> &'static str {
        match self.browser.playready_needs() {
            PlayReady::None => WORDS,
            PlayReady::Windows11 => PLAYREADY_WINDOWS_11,
            PlayReady::X64 => PLAYREADY_X64,
            PlayReady::Hardware if self.private => PLAYREADY_PRIVATE,
            PlayReady::Hardware => PLAYREADY_HARDWARE,
        }
    }

    fn open_elsewhere(&mut self, cx: &mut Context<Self>) {
        if self.drm_note().is_none() || self.safaris_note() || self.browser.elsewhere().is_none() {
            return;
        }
        let url = self.page(self.selected).url.clone();
        self.browser.open_elsewhere(&url, cx);
    }

    fn note_offer(&self) -> (&'static str, Option<(Offer, &'static str)>) {
        let note = self.drm_note().map_or("", |key_system| key_system.as_ref());
        let move_back = Some((Offer::MoveBack, MOVE_BACK));
        if note == OUTPUT_RESTRICTED {
            (OUTPUT_WORDS, None)
        } else if note == MOVED {
            (MOVED_WORDS, move_back)
        } else if note == MOVED_AD_BLOCKING {
            (MOVED_AD_BLOCKING_WORDS, move_back)
        } else if let Some(state) = self.widevine_offer() {
            Self::widevine_note(state)
        } else if self.can_switch() {
            let words = match note {
                TYPED => TYPED_WORDS,
                CAPTURING => CAPTURING_WORDS,
                _ => SWITCH_WORDS,
            };
            (words, Some((Offer::Switch, SWITCH)))
        } else {
            let open = self.browser.elsewhere();
            let open = open.map(|elsewhere| (Offer::Elsewhere, elsewhere.label(self.private)));
            (self.unplayable_words(), open)
        }
    }

    pub fn media_notice(&self) -> Option<woven_ui::model::MediaNotice> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let key = self.drm_note()?;
        if self.new_tab || self.page_fullscreen || !self.user_media_tab(self.selected) {
            return None;
        }
        let mut source = DefaultHasher::new();
        (&self.page(self.selected).url, key).hash(&mut source);
        let (message, offer) = self.note_offer();
        Some(woven_ui::model::MediaNotice {
            tab: self.selected,
            source: source.finish(),
            message,
            offer: offer.map(|(offer, label)| (offer.id(), label)),
            close: if self.safaris_note() {
                OUTPUT_CLOSE_TIP
            } else {
                CLOSE_TIP
            },
        })
    }

    pub fn act_on_media_notice(
        &mut self,
        notice: woven_ui::model::MediaNotice,
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        if self.media_notice() != Some(notice) {
            return;
        }
        if !accept {
            self.close_drm_note(cx);
        } else if let Some((action, _)) = self.note_offer().1 {
            action.take(self, cx);
        }
    }

    pub(super) fn drm_note_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.drm_note().is_none() {
            if self.drm_drawn.take().is_some() {
                log!("browser: drm note hidden");
            }
            return None;
        }
        let (words, offer) = self.note_offer();
        let button = offer.map(|(offer, label)| {
            card_button_wrapping(&self.palette, offer.id(), label)
                .on_click(cx.listener(move |shell, _, _, cx| offer.take(shell, cx)))
        });
        let close = card_close(&self.palette, CLOSE_KEY)
            .when(!self.a11y, |close| {
                close
                    .opacity(0.)
                    .group_hover("drm-note", |style| style.opacity(1.))
            })
            .child(self.button_frame(CLOSE_KEY))
            .on_hover(
                cx.listener(|shell, hovered: &bool, _, cx| shell.hover_drm_close(*hovered, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| shell.browser.tooltip(None, cx)),
            )
            .on_click(cx.listener(|shell, _, _, cx| shell.close_drm_note(cx)));
        Some(
            self.plate("drm-note")
                .group("drm-note")
                .children(card_listener("drm note", &self.drm_drawn, self.selected))
                .child(
                    div()
                        .pr(px(BESIDE_CLOSE))
                        .text_color(self.palette.text(TITLE))
                        .font_weight(FontWeight::MEDIUM)
                        .child(words),
                )
                .children(button.map(|button| div().mt(px(BUTTONS_TOP)).flex().child(button)))
                .child(close),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{App, AppContext, Modifiers, TestAppContext};

    use super::{
        CAPTURING, CAPTURING_WORDS, CLOSE_KEY, MOVE_BACK, MOVED, MOVED_AD_BLOCKING,
        MOVED_AD_BLOCKING_WORDS, MOVED_WORDS, OPEN_DEFAULT, OPEN_DEFAULT_PRIVATE, OPEN_SAFARI,
        OUTPUT_RESTRICTED, Offer, PLAYREADY_PRIVATE, PLAYREADY_WINDOWS_11, PlayReady, SWITCH,
        TYPED, TYPED_WORDS, WIDEVINE_DOWNLOAD, WIDEVINE_WORDS, WORDS,
    };

    use crate::default_browser::Os;

    use crate::widevine::Widevine;

    use crate::shell::{Folders, Page, Question, Shell, bind_keys, recorder::Recorder};

    fn window_with_tabs(cx: &mut TestAppContext) -> (gpui::Entity<Shell>, Rc<Recorder>) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                0,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(
                1,
                Vec::new(),
                vec![10, 11],
                Vec::new(),
                Folders::default(),
                cx,
            );
            shell.set_space(1, cx);
            let page = |url: &str| Page {
                url: url.to_owned().into(),
                ..Page::default()
            };
            shell.set_page(10, page("https://www.netflix.com/browse"), cx);
            shell.set_page(11, page("https://example.com/"), cx);
            shell.set_selected(10, cx);
        });
        (shell, host)
    }

    #[gpui::test]
    fn rail_actions_require_the_same_tab_site_and_current_offer(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(true);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.microsoft.playready", cx);
            let notice = shell.media_notice().unwrap();
            assert_eq!(notice.offer, Some((Offer::Switch.id(), SWITCH)));
            shell.set_selected(11, cx);
            assert_eq!(shell.media_notice(), None);
            shell.act_on_media_notice(notice, false, cx);
            shell.set_selected(10, cx);
            assert_eq!(shell.media_notice(), Some(notice));
            shell.set_page(
                10,
                Page {
                    url: "https://changed.test/".into(),
                    ..Default::default()
                },
                cx,
            );
            shell.set_media_unsupported(10, "com.microsoft.playready", cx);
            assert_ne!(shell.media_notice(), Some(notice));
            shell.act_on_media_notice(notice, false, cx);
            let changed = shell.media_notice().unwrap();
            host.system_engine.set(false);
            shell.act_on_media_notice(changed, false, cx);
            let updated = shell.media_notice().unwrap();
            assert_ne!(updated.offer, changed.offer);
            shell.act_on_media_notice(updated, false, cx);
            assert_eq!(shell.media_notice(), None);
        });
    }

    #[gpui::test]
    fn the_note_shows_for_the_tab_reported_and_only_that_tab(cx: &mut TestAppContext) {
        let (shell, _) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            assert!(shell.drm_note().is_none());
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            let noted = shell.drm_note().map(|key_system| key_system.to_string());
            assert_eq!(noted.as_deref(), Some("com.widevine.alpha"));
            shell.set_selected(11, cx);
            assert!(shell.drm_note().is_none());
            shell.set_selected(10, cx);
            assert!(shell.drm_note().is_some());
        });
    }

    #[gpui::test]
    fn the_note_goes_when_the_core_clears_it(cx: &mut TestAppContext) {
        let (shell, _) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            shell.set_media_unsupported(11, "", cx);
            assert!(shell.drm_note().is_some());
            shell.set_media_unsupported(10, "", cx);
            assert!(shell.drm_note().is_none());
        });
    }

    #[gpui::test]
    fn a_page_question_takes_the_notes_place_until_answered(cx: &mut TestAppContext) {
        let (shell, _) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            let question = Question {
                site: "netflix.com".into(),
                permissions: Vec::new(),
            };
            shell.set_question(10, Some(question), cx);
            assert!(shell.drm_note().is_none());
            shell.set_question(10, None, cx);
            assert!(shell.drm_note().is_some());
        });
    }

    #[gpui::test]
    fn the_button_shows_the_tabs_page_in_safaris_engine_where_the_mac_has_it(
        cx: &mut TestAppContext,
    ) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(true);
        shell.update(cx, |shell, cx| {
            shell.use_system_engine(cx);
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.take();
            shell.use_system_engine(cx);
        });
        assert_eq!(host.take(), ["system engine 10"]);
    }

    #[gpui::test]
    fn a_tab_in_safaris_engine_has_no_note(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(true);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            let page = Page {
                system_engine: true,
                ..shell.page(10).clone()
            };
            shell.set_page(10, page, cx);
            assert!(shell.drm_note().is_none());
        });
    }

    #[gpui::test]
    fn without_safaris_engine_the_button_switches_nothing(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.take();
            shell.use_system_engine(cx);
        });
        assert!(host.take().is_empty());
    }

    fn offered(
        shell: &gpui::Entity<Shell>,
        cx: &mut TestAppContext,
    ) -> (&'static str, Option<(Offer, &'static str)>) {
        shell.read_with(cx, |shell, _| shell.note_offer())
    }

    fn take_offer(
        shell: &gpui::Entity<Shell>,
        host: &Recorder,
        cx: &mut TestAppContext,
    ) -> Vec<String> {
        host.take();
        let (_, offer) = offered(shell, cx);
        let (offer, _) = offer.expect("the card offers nothing");
        shell.update(cx, |shell, cx| offer.take(shell, cx));
        host.take()
    }

    #[gpui::test]
    fn on_the_mac_the_card_opens_the_page_in_safari(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.os.set(Some(Os::Mac));
        shell.update(cx, |shell, cx| {
            shell.open_elsewhere(cx);
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
        });
        assert_eq!(
            offered(&shell, cx),
            (WORDS, Some((Offer::Elsewhere, OPEN_SAFARI)))
        );
        assert_eq!(
            take_offer(&shell, &host, cx),
            ["open elsewhere https://www.netflix.com/browse"]
        );
        shell.update(cx, |shell, _| assert!(shell.drm_note().is_some()));
        host.system_engine.set(true);
        assert_eq!(offered(&shell, cx).1, Some((Offer::Switch, SWITCH)));
        assert_eq!(take_offer(&shell, &host, cx), ["system engine 10"]);
    }

    #[gpui::test]
    fn on_windows_the_card_opens_the_page_in_the_default_browser_unless_thats_ilo(
        cx: &mut TestAppContext,
    ) {
        let (shell, host) = window_with_tabs(cx);
        host.os.set(Some(Os::Windows));
        host.default_browser.set(false);
        host.system_engine.set(false);
        host.playready.set(PlayReady::Windows11);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.microsoft.playready", cx)
        });
        assert_eq!(
            offered(&shell, cx),
            (PLAYREADY_WINDOWS_11, Some((Offer::Elsewhere, OPEN_DEFAULT)))
        );
        assert_eq!(
            take_offer(&shell, &host, cx),
            ["open elsewhere https://www.netflix.com/browse"]
        );
        shell.update(cx, |shell, _| shell.private = true);
        assert_eq!(
            offered(&shell, cx).1,
            Some((Offer::Elsewhere, OPEN_DEFAULT_PRIVATE))
        );
        host.default_browser.set(true);
        assert_eq!(offered(&shell, cx), (PLAYREADY_WINDOWS_11, None));
        host.take();
        shell.update(cx, |shell, cx| shell.open_elsewhere(cx));
        assert!(host.take().is_empty(), "the hidden button still opened");
        let (words, _) = offered(&shell, cx);
        assert!(!words.contains("Safari"));
    }

    #[gpui::test]
    fn on_linux_the_card_offers_the_module_or_nothing(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(false);
        for os in [Os::Linux, Os::Flatpak] {
            host.os.set(Some(os));
            for default in [false, true] {
                host.default_browser.set(default);
                host.widevine.set(Widevine::Absent);
                shell.update(cx, |shell, cx| {
                    shell.set_media_unsupported(10, "com.widevine.alpha", cx)
                });
                assert_eq!(
                    offered(&shell, cx),
                    (
                        WIDEVINE_WORDS,
                        Some((Offer::DownloadWidevine, WIDEVINE_DOWNLOAD))
                    )
                );
                assert_eq!(take_offer(&shell, &host, cx), ["download widevine"]);
                shell.update(cx, |shell, cx| {
                    shell.set_media_unsupported(10, "com.microsoft.playready", cx)
                });
                assert_eq!(
                    offered(&shell, cx),
                    (WORDS, None),
                    "{os:?}, default {default}"
                );
                host.widevine.set(Widevine::None);
                shell.update(cx, |shell, cx| {
                    shell.set_media_unsupported(10, "com.widevine.alpha", cx)
                });
                assert_eq!(
                    offered(&shell, cx),
                    (WORDS, None),
                    "{os:?}, default {default}"
                );
                host.take();
                shell.update(cx, |shell, cx| shell.open_elsewhere(cx));
                assert!(host.take().is_empty(), "{os:?} opened another browser");
            }
        }
    }

    #[gpui::test]
    fn closing_the_note_hides_it_and_has_the_core_keep_the_site(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.close_drm_note(cx);
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.take();
            shell.close_drm_note(cx);
            assert!(shell.drm_note().is_none());
        });
        assert_eq!(host.take(), ["close media note 10"]);
    }

    #[gpui::test]
    fn another_sites_note_still_shows(cx: &mut TestAppContext) {
        let (shell, _) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            shell.set_media_unsupported(11, "com.widevine.alpha", cx);
            shell.close_drm_note(cx);
            shell.set_selected(11, cx);
            assert!(
                shell.drm_note().is_some(),
                "closing one site's note closed another's"
            );
        });
    }

    #[gpui::test]
    fn the_close_button_says_what_it_does_and_closes_the_note(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                0,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_space(1, cx);
            let page = Page {
                url: "https://www.netflix.com/browse".into(),
                ..Page::default()
            };
            shell.set_page(10, page, cx);
            shell.set_selected(10, cx);
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
        });
        cx.run_until_parked();
        let frame = |shell: &Shell, _: &App| shell.button_frames.borrow()[CLOSE_KEY].center();
        let close = shell.read_with(cx, frame);
        host.take();
        cx.simulate_mouse_move(close, None, Modifiers::none());
        cx.run_until_parked();
        assert!(
            host.take()
                .contains(&"tooltip Don't Show for This Site ".to_string())
        );
        cx.simulate_click(close, Modifiers::none());
        cx.run_until_parked();
        assert!(host.take().contains(&"close media note 10".to_string()));
        shell.read_with(cx, |shell, _| assert!(shell.drm_note().is_none()));
    }

    #[gpui::test]
    fn the_outputs_note_shows_in_safaris_engine_and_offers_nothing(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(true);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, OUTPUT_RESTRICTED, cx);
            assert!(shell.drm_note().is_none());
            let page = Page {
                system_engine: true,
                ..shell.page(10).clone()
            };
            shell.set_page(10, page, cx);
            assert!(shell.safaris_note());
            host.take();
            shell.use_system_engine(cx);
            shell.open_elsewhere(cx);
        });
        assert!(host.take().is_empty());
    }

    #[gpui::test]
    fn the_outputs_note_closes_for_the_tab(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                0,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_space(1, cx);
            let url = "https://www.disneyplus.com/play/1".into();
            shell.set_page(
                10,
                Page {
                    url,
                    system_engine: true,
                    ..Page::default()
                },
                cx,
            );
            shell.set_selected(10, cx);
            shell.set_media_unsupported(10, OUTPUT_RESTRICTED, cx);
        });
        cx.run_until_parked();
        let frame = |shell: &Shell, _: &App| shell.button_frames.borrow()[CLOSE_KEY].center();
        let close = shell.read_with(cx, frame);
        host.take();
        cx.simulate_mouse_move(close, None, Modifiers::none());
        cx.run_until_parked();
        assert!(host.take().contains(&"tooltip Close ".to_string()));
        cx.simulate_click(close, Modifiers::none());
        cx.run_until_parked();
        assert!(
            !host
                .take()
                .iter()
                .any(|asked| asked.starts_with("close media note"))
        );
        shell.read_with(cx, |shell, _| assert!(shell.drm_note().is_none()));
    }

    fn in_safaris_engine(shell: &gpui::Entity<Shell>, on: bool, cx: &mut TestAppContext) {
        shell.update(cx, |shell, cx| {
            let page = Page {
                system_engine: on,
                ..shell.page(10).clone()
            };
            shell.set_page(10, page, cx);
        });
    }

    #[gpui::test]
    fn the_moved_note_shows_in_safaris_engine_and_moves_back(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(true);
        in_safaris_engine(&shell, true, cx);
        shell.update(cx, |shell, cx| {
            shell.move_back(cx);
            shell.set_media_unsupported(10, MOVED, cx);
        });
        assert_eq!(
            offered(&shell, cx),
            (MOVED_WORDS, Some((Offer::MoveBack, MOVE_BACK)))
        );
        assert_eq!(take_offer(&shell, &host, cx), ["system engine 10 off"]);
        shell.update(cx, |shell, cx| {
            shell.use_system_engine(cx);
            shell.open_elsewhere(cx);
            shell.set_media_unsupported(10, MOVED_AD_BLOCKING, cx);
        });
        assert!(
            host.take().is_empty(),
            "the moved note offered another engine"
        );
        assert_eq!(
            offered(&shell, cx),
            (MOVED_AD_BLOCKING_WORDS, Some((Offer::MoveBack, MOVE_BACK)))
        );
        in_safaris_engine(&shell, false, cx);
        shell.update(cx, |shell, cx| {
            assert!(shell.drm_note().is_none());
            shell.move_back(cx);
            shell.use_system_engine(cx);
        });
        assert!(host.take().is_empty(), "the tab on its way back was moved");
    }

    #[gpui::test]
    fn the_moved_note_closes_for_the_tab(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        in_safaris_engine(&shell, true, cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, MOVED, cx);
            host.take();
            shell.close_drm_note(cx);
            assert!(shell.drm_note().is_none());
        });
        assert!(host.take().is_empty());
    }

    #[gpui::test]
    fn a_tab_that_didnt_move_says_what_moving_loses(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.system_engine.set(true);
        for (note, words) in [(TYPED, TYPED_WORDS), (CAPTURING, CAPTURING_WORDS)] {
            shell.update(cx, |shell, cx| shell.set_media_unsupported(10, note, cx));
            assert_eq!(
                offered(&shell, cx),
                (words, Some((Offer::Switch, SWITCH))),
                "{note}"
            );
            assert_eq!(take_offer(&shell, &host, cx), ["system engine 10"]);
            shell.update(cx, |shell, cx| shell.close_drm_note(cx));
            assert_eq!(host.take(), ["close media note 10"]);
        }
    }

    #[gpui::test]
    fn the_note_offers_googles_widevine_module_and_downloads_it_at_the_yes(
        cx: &mut TestAppContext,
    ) {
        let (shell, host) = window_with_tabs(cx);
        host.widevine.set(Widevine::Absent);
        shell.update(cx, |shell, cx| {
            shell.download_widevine(cx);
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            assert_eq!(shell.widevine_offer(), Some(Widevine::Absent));
            host.take();
            shell.download_widevine(cx);
        });
        assert_eq!(host.take(), ["download widevine"]);
    }

    #[gpui::test]
    fn closing_the_widevine_note_downloads_nothing(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.widevine.set(Widevine::Absent);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.take();
            shell.close_drm_note(cx);
            shell.download_widevine(cx);
        });
        assert_eq!(host.take(), ["close media note 10"]);
    }

    #[gpui::test]
    fn a_failed_download_is_offered_again(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.widevine.set(Widevine::Downloading);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.take();
            shell.download_widevine(cx);
            shell.restart_for_widevine(cx);
        });
        assert!(host.take().is_empty());
        host.widevine.set(Widevine::Failed);
        shell.update(cx, |shell, cx| shell.download_widevine(cx));
        assert_eq!(host.take(), ["download widevine"]);
    }

    #[gpui::test]
    fn once_downloaded_the_note_restarts_the_browser(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        host.widevine.set(Widevine::Restart);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.take();
            shell.download_widevine(cx);
            shell.restart_for_widevine(cx);
        });
        assert_eq!(host.take(), ["restart"]);
    }

    #[gpui::test]
    fn the_module_is_offered_for_widevine_where_the_core_has_it(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            assert_eq!(shell.widevine_offer(), None);
            host.widevine.set(Widevine::Absent);
            shell.set_media_unsupported(10, "com.microsoft.playready", cx);
            assert_eq!(shell.widevine_offer(), None);
        });
    }

    #[gpui::test]
    fn on_windows_the_note_says_what_playready_needs(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.set_media_unsupported(10, "com.microsoft.playready", cx);
            assert_eq!(
                shell.unplayable_words(),
                WORDS,
                "a Mac or Linux note named Windows"
            );
            let said = |needs| {
                host.playready.set(needs);
                shell.unplayable_words()
            };
            assert!(said(PlayReady::Windows11).contains("Windows 11"));
            assert!(said(PlayReady::X64).contains("ARM"));
            assert!(said(PlayReady::Hardware).contains("hardware DRM"));
        });
    }

    #[gpui::test]
    fn a_private_window_says_it_cant_play(cx: &mut TestAppContext) {
        let (shell, host) = window_with_tabs(cx);
        shell.update(cx, |shell, cx| {
            shell.private = true;
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
            host.playready.set(PlayReady::Hardware);
            assert_eq!(shell.unplayable_words(), PLAYREADY_PRIVATE);
            host.playready.set(PlayReady::Windows11);
            assert_eq!(shell.unplayable_words(), PLAYREADY_WINDOWS_11);
        });
    }

    #[gpui::test]
    fn escape_closes_the_note_and_otherwise_stops(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        cx.update(bind_keys);
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        shell.update(cx, |shell, cx| {
            let space = (
                1,
                "Space 1".into(),
                None,
                0,
                "".into(),
                "".into(),
                "".into(),
            );
            shell.set_spaces(vec![space], cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
            shell.set_space(1, cx);
            let page = Page {
                url: "https://www.netflix.com/browse".into(),
                ..Page::default()
            };
            shell.set_page(10, page, cx);
            shell.set_selected(10, cx);
            shell.set_full_screen(true, cx);
            shell.set_media_unsupported(10, "com.widevine.alpha", cx);
        });
        cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));
        host.take();
        cx.simulate_keystrokes("escape");
        shell.read_with(cx, |shell, _| assert!(shell.drm_note().is_none()));
        let asked = host.take();
        assert!(asked.contains(&"close media note 10".to_string()));
        assert!(
            !asked.contains(&"window button zoom".to_string()),
            "escape also stopped"
        );
        cx.simulate_keystrokes("escape");
        assert!(host.take().contains(&"window button zoom".to_string()));
    }
}
