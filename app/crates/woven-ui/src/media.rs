use gpui::{Context, Div, SharedString, div, prelude::*, px, rgba};
use woven_primitives::prelude::Primitive;

use crate::button::{icon_button, keys_only};
use crate::icon::Icon;
use crate::model::Media;
use crate::tokens::{Theme, radius, size, space, text};
use crate::view::{MediaOperation as Op, SheetAction, WovenShell};

fn row(theme: &'static Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(size::CELL - 4.))
        .px(px(space::PILL_PAD))
        .gap(px(4.))
        .rounded(px(radius::CELL))
        .text_size(px(text::LABEL))
        .text_color(rgba(theme.ink))
}

pub(super) struct Hover {
    pub(super) tab: u64,
    intent: woven_primitives::foundation::hover_intent::Intent,
    _wait: gpui::Task<()>,
    frame: Option<gpui::Bounds<gpui::Pixels>>,
}

impl WovenShell {
    pub(super) fn clear_media_hover(&mut self, cx: &mut Context<Self>) {
        if let Some(hover) = self.media_hover.take()
            && hover.intent.is_open()
        {
            if hover.frame.is_some() {
                self.host.preview_media(hover.tab, None, cx);
            }
            cx.notify();
        }
    }

    fn media_hovered(&mut self, tab: u64, over: bool, cx: &mut Context<Self>) {
        use woven_primitives::foundation::hover_intent::{Intent, Next};
        if !over {
            if self
                .media_hover
                .as_ref()
                .is_some_and(|hover| hover.tab == tab)
            {
                self.clear_media_hover(cx);
            }
            return;
        }
        if !self
            .snapshot()
            .media
            .iter()
            .any(|source| source.tab == tab && source.video)
        {
            return;
        }
        self.clear_media_hover(cx);
        let mut intent = Intent::new(crate::tokens::motion::CORRIDOR);
        let Next::Wait(delay) = intent.enter(cx.background_executor().now()) else {
            return;
        };
        let wait = cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(delay).await;
            _ = shell.update(cx, |shell, cx| {
                if let Some(hover) = shell.media_hover.as_mut()
                    && hover.tab == tab
                    && hover.intent.due(cx.background_executor().now())
                {
                    cx.notify();
                }
            });
        });
        self.media_hover = Some(Hover {
            tab,
            intent,
            _wait: wait,
            frame: None,
        });
    }

    pub(super) fn media_preview(&self, cx: &Context<Self>) -> Option<Div> {
        let hover = self
            .media_hover
            .as_ref()
            .filter(|hover| hover.intent.is_open())?;
        let tab = hover.tab;
        let old = hover.frame;
        let owner = cx.weak_entity();
        let card = gpui::canvas(
            move |frame, _, cx| {
                if old == Some(frame) {
                    return;
                }
                cx.defer(move |cx| {
                    _ = owner.update(cx, |shell, cx| {
                        let Some(hover) = shell.media_hover.as_mut() else {
                            return;
                        };
                        if hover.tab == tab && hover.intent.is_open() && hover.frame != Some(frame)
                        {
                            hover.frame = Some(frame);
                            shell.host.preview_media(tab, Some(frame), cx);
                        }
                    });
                });
            },
            |_, _, _, _| {},
        );
        Some(
            div()
                .flex_none()
                .relative()
                .w_full()
                .h(px(106.))
                .children(crate::probe::track("woven-media-preview", "Video preview"))
                .child(card.size_full()),
        )
    }

    pub(super) fn media_notice_card(
        &self,
        notice: crate::model::MediaNotice,
        theme: &'static Theme,
        cx: &Context<Self>,
    ) -> Div {
        let button = |id: &'static str, text: &'static str, accept: bool| {
            let press = woven_primitives::controls::Button::new(id)
                .unstyled()
                .aria_label(text)
                .render(move |_, _, _| {
                    div()
                        .relative()
                        .w_full()
                        .px(px(6.))
                        .py(px(5.))
                        .rounded(px(radius::CELL))
                        .text_center()
                        .text_size(px(text::CUE))
                        .text_color(rgba(if accept { theme.ink } else { theme.ink2 }))
                        .when(accept, |el| el.bg(rgba(theme.fill2)))
                        .hover(|el| el.bg(rgba(theme.fill)))
                        .children(crate::probe::track(id, text))
                        .child(text)
                })
                .on_press(cx.listener(move |shell, _, _, cx| {
                    shell.act(SheetAction::MediaNotice(notice, accept), cx);
                }));
            keys_only(press)
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(3.))
            .px(px(5.))
            .pt(px(6.))
            .text_size(px(text::LABEL))
            .text_color(rgba(theme.ink))
            .child(div().px(px(4.)).pb(px(5.)).child(notice.message))
            .children(notice.offer.map(|(id, text)| button(id, text, true)))
            .child(button("drm-note-close", notice.close, false))
    }

    pub(super) fn media_card(
        &self,
        media: &Media,
        theme: &'static Theme,
        cx: &Context<Self>,
    ) -> Div {
        let tab = media.tab;
        let id = |part: &str| SharedString::from(format!("woven-now-{part}-{tab}"));
        let control = |part: &str, icon, label, action: Op| {
            icon_button(id(part), theme, icon, label).on_press(
                cx.listener(move |shell, _, _, cx| shell.act(SheetAction::Media(tab, action), cx)),
            )
        };
        let open = self.media_controls == Some(tab);
        let (shape, label) = if media.playing {
            (Icon::Pause, "Pause")
        } else {
            (Icon::Play, "Play")
        };
        let title = SharedString::from(media.title.clone());
        let mark = id("show");
        let show =
            woven_primitives::controls::Button::new(mark.clone())
                .unstyled()
                .aria_label(SharedString::from(format!("Go to {title}")))
                .style_root(move |el, _, _, _| el.flex_1().min_w_0().rounded(px(radius::CELL)))
                .render(move |_, _, _| {
                    div()
                        .relative()
                        .w_full()
                        .py(px(5.))
                        .px(px(4.))
                        .truncate()
                        .rounded(px(radius::CELL))
                        .hover(|look| look.bg(rgba(theme.fill)))
                        .children(crate::probe::track(mark.clone(), title.clone()))
                        .child(title.clone())
                })
                .on_press(cx.listener(move |shell, _, _, cx| {
                    shell.act(SheetAction::Media(tab, Op::Show), cx)
                }));
        let primary = if media.controllable {
            control("play", shape, label, Op::Play(!media.playing))
        } else {
            control("unmute", Icon::VolumeOff, "Unmute tab", Op::Mute(false))
        };
        let line = row(theme)
            .child(primary)
            .child(
                div()
                    .id(id("hover"))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .on_hover(cx.listener(move |shell, over: &bool, _, cx| {
                        shell.media_hovered(tab, *over, cx)
                    }))
                    .child(keys_only(show)),
            )
            .when(media.float, |line| {
                line.child(control(
                    "pip",
                    Icon::PictureInPicture,
                    "Picture in Picture",
                    Op::Float,
                ))
            })
            .child(
                icon_button(
                    id("more"),
                    theme,
                    if open { Icon::ChevronUp } else { Icon::More },
                    if open {
                        "Hide media controls"
                    } else {
                        "Show media controls"
                    },
                )
                .on_press(cx.listener(move |shell, _, _, cx| {
                    shell.media_controls = (!open).then_some(tab);
                    cx.notify();
                })),
            );
        div()
            .flex()
            .flex_none()
            .flex_col()
            .child(line)
            .when(open, |card| {
                let mute = if media.muted {
                    (Icon::VolumeOff, "Unmute tab")
                } else {
                    (Icon::Volume, "Mute tab")
                };
                let transport = row(theme)
                    .when(media.previous, |line| {
                        line.child(control(
                            "previous",
                            Icon::Previous,
                            "Previous track",
                            Op::Previous,
                        ))
                    })
                    .when(media.next, |line| {
                        line.child(control("next", Icon::Next, "Next track", Op::Next))
                    })
                    .child(control("mute", mute.0, mute.1, Op::Mute(!media.muted)))
                    .child(div().flex_1())
                    .child(control(
                        "dismiss",
                        Icon::Close,
                        if media.playing {
                            "Pause and dismiss"
                        } else {
                            "Dismiss"
                        },
                        Op::Dismiss,
                    ));
                card.child(transport)
                    .when_some(media.volume, |card, level| {
                        let label = format!("Volume {level}%");
                        card.child(
                            row(theme)
                                .child(control(
                                    "lower",
                                    Icon::Minus,
                                    "Lower volume",
                                    Op::Volume(level.saturating_sub(10)),
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_center()
                                        .text_color(rgba(theme.ink2))
                                        .text_size(px(text::CUE))
                                        .relative()
                                        .children(crate::probe::track(id("volume"), label.clone()))
                                        .child(label),
                                )
                                .child(control(
                                    "raise",
                                    Icon::Plus,
                                    "Raise volume",
                                    Op::Volume((level + 10).min(100)),
                                )),
                        )
                    })
            })
    }
}
