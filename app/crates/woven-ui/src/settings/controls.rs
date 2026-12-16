use super::*;
use crate::button::{Weight, keys_only};
use wp::controls::{Button, SegmentedControl};

pub fn list_surface(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .min_w_0()
        .w_full()
        .text_color(rgba(theme.ink))
        .text_size(px(ROW_TITLE))
        .line_height(px(18.))
}

pub fn group_surface(theme: &Theme) -> gpui::Div {
    list_surface(theme).pt(px(SECTION_TOP))
}

pub fn callout_surface(theme: &Theme) -> gpui::Div {
    list_surface(theme)
        .rounded(px(CARD_RADIUS))
        .bg(rgba(theme.fill))
        .border(px(HAIR))
        .border_color(rgba(theme.hair))
}

pub fn heading(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(HEADING))
        .line_height(px(HEADING_LINE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label.into())
}

pub fn action(
    id: impl Into<ElementId>,
    theme: &'static Theme,
    label: impl Into<SharedString>,
    weight: Weight,
) -> Button {
    toolbar_button(id.into(), theme, label.into(), Some(weight), None)
}

pub fn primary_action(
    id: impl Into<ElementId>,
    theme: &'static Theme,
    label: impl Into<SharedString>,
    glyph: Option<Icon>,
) -> Button {
    toolbar_button(id.into(), theme, label.into(), None, glyph)
}

fn toolbar_button(
    id: ElementId,
    theme: &'static Theme,
    label: SharedString,
    weight: Option<Weight>,
    glyph: Option<Icon>,
) -> Button {
    built(&label);
    let (background, foreground) = match weight {
        None => (theme.button, theme.button_ink),
        Some(Weight::Quiet) => (theme.fill2, theme.ink),
        Some(Weight::Plain) => (0, theme.ink2),
    };
    let caption = label.clone();
    let face = crate::skin::button(id.clone(), theme.ink, px(7.), move |state| {
        div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(28.))
            .px(px(10.))
            .rounded(px(7.))
            .bg(rgba(background))
            .text_color(rgba(foreground))
            .text_size(px(12.5))
            .line_height(px(17.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .when(state.disabled, |face| face.opacity(0.5))
            .when(!state.disabled, |face| {
                face.hover(|style| match weight {
                    None => style.opacity(0.87),
                    Some(Weight::Quiet) => style.bg(rgba(theme.lift_line)),
                    Some(Weight::Plain) => style.bg(rgba(theme.fill)).text_color(rgba(theme.ink)),
                })
            })
            .children(glyph.map(|shape| icon(shape, 13., foreground)))
            .child(caption.clone())
            .children(crate::probe::track_id(&id, caption.clone()))
    });
    keys_only(face.aria_label(label))
}

pub fn choice_bar(
    theme: &'static Theme,
    id: &'static str,
    name: &'static str,
    options: impl IntoIterator<Item = (&'static str, &'static str)>,
    selected: &'static str,
) -> SegmentedControl {
    crate::skin::segmented(
        id,
        options,
        Some(Key::from(selected)),
        theme.ink,
        px(6.),
        move |pill| pill.bg(rgba(theme.lift)).shadow(lifted(theme)),
        move |label, item| {
            segment(theme, label, item).children(crate::probe::track_with(|| {
                (item.key.to_string(), item.label.clone())
            }))
        },
    )
    .label(name)
    .style_root(move |root, _, _, _| {
        root.h(px(CONTROL))
            .p(px(3.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(rgba(theme.fill2))
    })
}

pub fn disclosure(
    theme: &'static Theme,
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    caption: Option<String>,
    expanded: Option<bool>,
) -> Button {
    let id = id.into();
    let title = title.into();
    let label = title.clone();
    let arrow = if expanded == Some(true) {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let face = crate::skin::button(id.clone(), theme.ink, px(6.), move |_| {
        div()
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .min_h(px(ROW))
            .gap(px(10.))
            .rounded(px(6.))
            .text_color(rgba(theme.ink))
            .hover(|style| style.bg(rgba(theme.fill)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(ROW_TITLE))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label.clone()),
            )
            .children(caption.as_ref().map(|text| {
                div()
                    .min_w_0()
                    .max_w(relative(0.55))
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(rgba(theme.ink2))
                    .child(text.clone())
            }))
            .child(icon(arrow, 13., theme.ink3))
            .children(crate::probe::track_id(&id, label.clone()))
    });
    keys_only(face.aria_label(title)).style_root(|root, _, _, _| root.w_full().min_w_0())
}
