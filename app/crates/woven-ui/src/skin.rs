use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, BoxShadow, Div, ElementId, FontWeight, InteractiveElement, IntoElement, KeyBinding,
    NoAction, ParentElement, Pixels, SharedString, Stateful, Styled, Window, div, point,
    prelude::*, px, rgba,
};
use woven_primitives as wp;
use woven_primitives::collections::select::SelectPart;
use woven_primitives::foundation::theme::RING_ALPHA;
use woven_primitives::overlays::context_menu::ContextMenu;
use woven_primitives::overlays::menu::{Menu, MenuPart};
use woven_primitives::prelude::{ItemKind, ItemMeta, Key, Primitive};

use crate::cell::line;
use crate::glass;
use crate::icon::{Icon, icon};
use crate::model::SurfaceStyle;
use crate::sheet::{HAIR, MENU_PAD, MENU_ROW, MENU_WIDTH, SEP};
use crate::tokens::Theme;

pub const RING: f32 = 2.;

thread_local! {
    static WORN: (Rc<wp::foundation::theme::Theme>, Rc<wp::foundation::theme::Theme>) =
        (Rc::new(theme(false)), Rc::new(theme(true)));
}

pub fn init(cx: &mut App) {
    wp::init(cx);
    cx.bind_keys([KeyBinding::new("f8", NoAction, None)]);
}

fn color(value: u32) -> gpui::Hsla {
    rgba(value).into()
}

pub fn theme(dark: bool) -> wp::foundation::theme::Theme {
    let t = Theme::of(dark);
    let mut theme = match dark {
        true => wp::foundation::theme::Theme::dark(),
        false => wp::foundation::theme::Theme::light(),
    };
    let ink = color(t.ink);
    theme.color = wp::foundation::theme::ThemeColors {
        background: color(t.glass_solid),
        surface: color(t.fill),
        surface_raised: color(t.lift),
        overlay: color(t.glass_solid),
        text: ink,
        text_muted: color(t.ink3),
        text_disabled: color(t.ink4),
        border: color(t.hair),
        border_strong: color(t.glass_line),
        accent: ink,
        on_accent: color(t.button_ink),
        accent_soft: color(t.fill2),
        ring: gpui::Hsla {
            a: RING_ALPHA,
            ..ink
        },
        danger: color(t.alert),
        on_danger: color(0xFFFFFFFF),
        success: color(t.ok),
        warning: color(t.signal),
        selection: color(t.fill2),
        hover: color(t.fill),
        pressed: color(t.fill2),
        ..theme.color
    };
    theme.radius.sm = px(7.);
    theme.radius.md = px(9.);
    theme.radius.lg = px(15.);
    theme.size.control = px(30.);
    theme.size.control_sm = px(24.);
    theme.size.control_lg = px(34.);
    theme.size.item = px(34.);
    theme.size.switch_width = px(36.);
    theme.size.switch_height = px(21.);
    theme.size.thumb = px(16.);
    theme.size.hairline = px(0.5);
    theme.size.ring = px(RING);
    theme.size.popup_min_width = px(128.);
    theme.shadow.popup = glass::pill_shadows(t);
    theme.shadow.modal = glass::shadows(t);
    theme
}

pub fn wear(dark: bool, window: &mut Window, cx: &mut App) {
    let next = WORN.with(|(light, deep)| match dark {
        true => deep.clone(),
        false => light.clone(),
    });
    let ui = wp::prelude::WindowUi::of(window, cx);
    if (ui.read(cx).theme()).is_some_and(|now| Rc::ptr_eq(&now, &next)) {
        return;
    }
    ui.update(cx, |ui, _| ui.set_theme(Some(next)));
    window.refresh();
}

pub fn overlay_open(window: &Window, cx: &mut App) -> bool {
    match wp::prelude::WindowUi::try_of(window, cx) {
        Some(ui) => ui.update(cx, |ui, _| !ui.layers().is_empty()),
        None => false,
    }
}

pub fn marked<E: ParentElement + Styled>(
    el: E,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> E {
    el.relative().children(crate::probe::track(id, label))
}

pub fn ring_shadow(ink: u32) -> BoxShadow {
    BoxShadow {
        color: gpui::Hsla {
            a: RING_ALPHA,
            ..color(ink)
        },
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(RING),
        inset: false,
    }
}

pub fn ring<E: InteractiveElement + Styled>(mut el: E, ink: u32) -> E {
    let mut shadows = el.style().box_shadow.clone().unwrap_or_default();
    shadows.push(ring_shadow(ink));
    el.focus_visible(move |style| style.shadow(shadows))
}

pub fn switch<E: IntoElement>(
    id: impl Into<ElementId>,
    on: bool,
    ink: u32,
    look: impl Fn(bool, f32) -> E + 'static,
) -> wp::controls::Switch {
    wp::controls::Switch::new(id)
        .unstyled()
        .checked(on)
        .style_root(move |el, _, _, _| ring(el.flex_none().rounded_full(), ink))
        .render(move |snap, _, _| look(snap.checked, snap.progress))
}

pub fn button<E: IntoElement>(
    id: impl Into<ElementId>,
    ink: u32,
    radius: Pixels,
    look: impl Fn(&wp::controls::ButtonSnapshot) -> E + 'static,
) -> wp::controls::Button {
    wp::controls::Button::new(id)
        .unstyled()
        .press_scale(wp::foundation::motion::PRESS_SCALE)
        .style_root(move |el, _, _, _| ring(el.flex_none().rounded(radius), ink))
        .render(move |snap, _, _| look(snap))
}

pub fn segmented(
    id: impl Into<ElementId>,
    options: impl IntoIterator<Item = (impl Into<Key>, impl Into<SharedString>)>,
    value: Option<Key>,
    ink: u32,
    radius: Pixels,
    pill: impl Fn(Stateful<Div>) -> Stateful<Div> + 'static,
    label: impl Fn(Stateful<Div>, &wp::controls::SegmentedItem) -> Stateful<Div> + 'static,
) -> wp::controls::SegmentedControl {
    let control = options.into_iter().fold(
        wp::controls::SegmentedControl::new(id).unstyled(),
        |control, (key, label)| control.item(key, label),
    );
    control
        .gliding(true)
        .value(value)
        .style_root(|el, _, _, _| el.flex().flex_none().items_center())
        .style_part(
            wp::controls::SegmentedControlPart::Item,
            move |el, _, _, _| ring(el.flex_none().rounded(radius), ink),
        )
        .style_part(
            wp::controls::SegmentedControlPart::Indicator,
            move |el, _, _, _| pill(el.absolute().inset_0().rounded(radius)),
        )
        .style_part(
            wp::controls::SegmentedControlPart::Label,
            move |el, snap, _, _| match &snap.item {
                Some(item) => label(el.relative(), item),
                None => el,
            },
        )
}

pub fn rail(
    id: impl Into<ElementId>,
    on: Option<Key>,
    ink: u32,
    look: impl Fn(Stateful<Div>, &Key, bool) -> Stateful<Div> + 'static,
) -> wp::navigation::Tabs {
    let active = on.clone();
    wp::navigation::Tabs::new(id)
        .unstyled()
        .vertical(true)
        .maybe_value(on)
        .style_root(|el, _, _, _| el.flex().flex_col())
        .style_part(wp::navigation::TabsPart::List, |el, _, _, _| {
            el.flex().flex_col().flex_1().min_h_0()
        })
        .style_part(wp::navigation::TabsPart::Tab, move |el, snap, _, _| {
            let Some(key) = snap.key.as_ref() else {
                return el;
            };
            ring(look(el, key, active.as_ref() == Some(key)), ink)
        })
}

pub fn context_menu(
    id: impl Into<ElementId>,
    theme: &'static Theme,
    marks: Vec<(ElementId, SharedString)>,
    build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
) -> ContextMenu {
    let t = theme;
    let next = Rc::new(Cell::new(0));
    let counted = next.clone();
    ContextMenu::new(id)
        .unstyled()
        .menu(move |menu, window, cx| {
            counted.set(0);
            build(menu, window, cx)
        })
        .style_root(move |el, _, _, _| {
            el.occlude()
                .w(px(MENU_WIDTH))
                .p(px(MENU_PAD - 1.))
                .rounded(px(14.))
                .bg(glass::fill(t, SurfaceStyle::Solid))
                .shadow(glass::shadows(t))
        })
        .style_part(MenuPart::Item, move |el, snap, _, _| {
            let at = next.replace(next.get() + 1);
            let probed =
                (marks.get(at)).and_then(|(id, label)| crate::probe::track_id(id, label.clone()));
            el.relative()
                .flex_none()
                .h(px(MENU_ROW))
                .my(px(1.))
                .px(px(10.))
                .justify_between()
                .rounded(px(8.))
                .text_size(px(12.5))
                .text_color(rgba(t.ink2))
                .children(probed)
                .when(snap.highlighted, |el| {
                    el.bg(rgba(t.lift))
                        .shadow(vec![line(t.lift_line)])
                        .text_color(rgba(t.ink))
                        .font_weight(FontWeight::MEDIUM)
                })
        })
        .style_part(MenuPart::Shortcut, move |el, _, _, _| {
            el.font_family("Menlo")
                .text_size(px(11.))
                .text_color(rgba(t.ink3))
        })
        .style_part(MenuPart::Separator, move |el, _, _, _| {
            el.flex_none()
                .h(px(HAIR))
                .mx(px(SEP))
                .my(px(5.))
                .bg(rgba(t.hair))
        })
}

pub fn select(
    id: impl Into<ElementId>,
    theme: &'static Theme,
    items: impl Into<Rc<[ItemMeta]>>,
    value: Option<Key>,
) -> wp::collections::Select {
    let t = theme;
    wp::collections::Select::new(id)
        .unstyled()
        .items(items)
        .value(value)
        .max_height(px(320.))
        .icon(move |_, _, _| icon(Icon::ChevronDown, 11., t.ink3))
        .check(move |_, _, _| icon(Icon::Check, 11., t.ink))
        .style_root(move |el, _, _, _| {
            ring(
                el.flex_none()
                    .h(px(30.))
                    .min_w(px(128.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .bg(rgba(t.fill2))
                    .text_size(px(12.))
                    .text_color(rgba(t.ink))
                    .cursor_pointer(),
                t.ink,
            )
        })
        .style_part(SelectPart::Placeholder, move |el, _, _, _| {
            el.text_color(rgba(t.ink3))
        })
        .style_part(SelectPart::Icon, |el, _, _, _| el.flex_none().size(px(11.)))
        .style_part(SelectPart::Content, move |el, _, _, _| {
            el.flex()
                .flex_col()
                .min_w(px(193.))
                .p(px(4.))
                .rounded(px(12.))
                .bg(rgba(t.glass_solid))
                .shadow(glass::pill_shadows(t))
                .text_size(px(12.))
                .text_color(rgba(t.ink))
        })
        .style_part(SelectPart::Item, |el, _, _, _| {
            el.h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
        })
        .style_part(SelectPart::Check, |el, _, _, _| {
            el.flex_none().size(px(11.))
        })
        .style_part(SelectPart::Group, move |el, _, _, _| {
            el.px(px(10.))
                .pt(px(6.))
                .pb(px(2.))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(t.ink3))
        })
        .style_part(SelectPart::Separator, move |el, _, _, _| {
            el.h(px(0.5)).my(px(4.)).mx(px(6.)).bg(rgba(t.hair))
        })
        .render_item(move |item, snap, _, _| {
            let shown = item.kind == ItemKind::Item;
            div()
                .children(crate::probe::track_with(|| {
                    (item.key.clone(), item.text.clone())
                }))
                .whitespace_nowrap()
                .text_ellipsis()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .when(shown && snap.active, |row| {
                    row.child(div().absolute().inset_0().rounded(px(7.)).bg(rgba(t.fill)))
                })
                .when(snap.selected, |row| row.font_weight(FontWeight::MEDIUM))
                .when(item.disabled, |row| row.text_color(rgba(t.ink4)))
                .child(item.text.clone())
                .into_any_element()
        })
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{Context, FocusHandle, Render, TestAppContext, VisualTestContext, size};
    use woven_primitives::foundation::actions::MoveDown;
    use woven_primitives::foundation::theme::ThemeMode;
    use woven_primitives::overlays::FocusToasts;
    use woven_primitives::test_support::{harness, keys, press, shown, tap};

    use super::*;
    use crate::tokens::{DARK, LIGHT};

    #[test]
    fn both_themes_carry_the_woven_tokens() {
        for (dark, t, mode) in [
            (false, &LIGHT, ThemeMode::Light),
            (true, &DARK, ThemeMode::Dark),
        ] {
            let theme = theme(dark);
            assert_eq!(theme.mode, mode);
            assert_eq!(theme.color.text, color(t.ink));
            assert_eq!(theme.color.accent, color(t.ink));
            assert_eq!(theme.color.on_accent, color(t.button_ink));
            assert_eq!(theme.color.border, color(t.hair));
            assert_eq!(theme.color.danger, color(t.alert));
            assert_eq!(theme.color.ring.a, RING_ALPHA);
            assert_eq!(
                (theme.radius.sm, theme.radius.md, theme.radius.lg),
                (px(7.), px(9.), px(15.))
            );
            assert_eq!(
                (
                    theme.size.switch_width,
                    theme.size.switch_height,
                    theme.size.thumb
                ),
                (px(36.), px(21.), px(16.))
            );
            assert_eq!(theme.size.control, px(30.));
            assert_eq!(theme.size.item, px(34.));
            assert_eq!(theme.size.hairline, px(0.5));
            assert_eq!(theme.shadow.popup, glass::pill_shadows(t));
            assert_eq!(theme.shadow.modal, glass::shadows(t));
        }
    }

    #[test]
    fn a_ring_keeps_the_shadows_the_element_already_wears() {
        let lifted = vec![crate::cell::line(LIGHT.lift_line)];
        let mut el = ring(div().id("ringed").shadow(lifted.clone()), LIGHT.ink);
        assert_eq!(el.style().box_shadow, Some(lifted));
        assert_eq!(ring_shadow(LIGHT.ink).color.a, RING_ALPHA);
        assert_eq!(ring_shadow(LIGHT.ink).spread_radius, px(RING));
    }

    struct Worn {
        dark: Rc<Cell<bool>>,
        renders: Rc<Cell<usize>>,
        focus: FocusHandle,
    }

    impl Render for Worn {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            wear(self.dark.get(), window, cx);
            div().size_full().track_focus(&self.focus)
        }
    }

    fn worn(cx: &mut TestAppContext) -> (Rc<Cell<bool>>, Rc<Cell<usize>>, &mut VisualTestContext) {
        let (dark, renders) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let (shared, counted) = (dark.clone(), renders.clone());
        let (_, cx) = cx.add_window_view(move |_, cx| Worn {
            dark: shared,
            renders: counted,
            focus: cx.focus_handle(),
        });
        cx.run_until_parked();
        (dark, renders, cx)
    }

    fn mode(cx: &mut VisualTestContext) -> ThemeMode {
        cx.update(|window, cx| wp::prelude::Theme::of(window, cx).mode)
    }

    #[gpui::test]
    fn wearing_the_same_theme_again_draws_nothing_new(cx: &mut TestAppContext) {
        let (dark, renders, cx) = worn(cx);
        assert_eq!(mode(cx), ThemeMode::Light);
        let settled = renders.get();
        for _ in 0..3 {
            cx.update(|window, cx| wear(false, window, cx));
            cx.run_until_parked();
        }
        assert_eq!(
            renders.get(),
            settled,
            "an unchanged theme asked for a frame"
        );
        let first = cx.update(|window, cx| wp::prelude::Theme::of(window, cx));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let again = cx.update(|window, cx| wp::prelude::Theme::of(window, cx));
        assert!(
            Rc::ptr_eq(&first, &again),
            "each frame swapped in a new theme"
        );
        let settled = renders.get();
        dark.set(true);
        cx.update(|window, cx| wear(true, window, cx));
        cx.run_until_parked();
        assert_eq!(mode(cx), ThemeMode::Dark);
        assert_eq!(
            renders.get(),
            settled + 1,
            "flipping dark drew the window once"
        );
        let flipped = renders.get();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(
            renders.get(),
            flipped + 1,
            "the dark theme settled in one frame"
        );
    }

    struct Plain {
        focus: FocusHandle,
    }

    impl Render for Plain {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().track_focus(&self.focus)
        }
    }

    fn pressed_f8(cx: &mut TestAppContext, setup: fn(&mut App)) -> bool {
        cx.update(setup);
        let (view, cx) = cx.add_window_view(|_, cx| Plain {
            focus: cx.focus_handle(),
        });
        cx.update(|window, cx| {
            window.activate_window();
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        keys(cx, "f8");
        cx.update(|window, cx| wp::prelude::WindowUi::try_of(window, cx).is_some())
    }

    #[gpui::test]
    fn without_the_mask_f8_reaches_the_toaster(cx: &mut TestAppContext) {
        assert!(
            pressed_f8(cx, wp::init),
            "the control case built no WindowUi"
        );
    }

    #[gpui::test]
    fn init_binds_primitive_keys_but_f8_builds_no_toaster(cx: &mut TestAppContext) {
        assert!(
            !pressed_f8(cx, init),
            "F8 made a WindowUi in a browser window"
        );
        cx.update(|cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            assert!(keymap.bindings_for_action(&MoveDown).next().is_some());
            assert!(keymap.bindings_for_action(&FocusToasts).next().is_none());
        });
    }

    struct Marked;

    impl Render for Marked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .children(crate::probe::frame())
                .child(marked(div().w(px(40.)).h(px(20.)), "skin-marked", "Marked"))
        }
    }

    #[gpui::test]
    fn marked_elements_reach_the_woven_probe(cx: &mut TestAppContext) {
        crate::probe::enable();
        let window = cx.add_window(|_, _| Marked);
        cx.run_until_parked();
        window
            .update(cx, |_, window, _| window.resize(size(px(200.), px(100.))))
            .unwrap();
        cx.run_until_parked();
        let mark = crate::probe::find("skin-marked").expect("the marked element painted");
        assert_eq!(mark.label.as_ref(), "Marked");
        assert_eq!(mark.bounds.size, size(px(40.), px(20.)));
    }

    fn fruit() -> Rc<[ItemMeta]> {
        Rc::from(vec![
            ItemMeta::new("apple", "Apple"),
            ItemMeta::new("pear", "Pear"),
        ])
    }

    #[gpui::test]
    fn overlay_open_follows_a_select_popup(cx: &mut TestAppContext) {
        let picked: Rc<RefCell<Vec<Option<Key>>>> = Rc::default();
        let log = picked.clone();
        let cx = harness(cx, move |_, _| {
            let log = log.clone();
            select("fruit", &LIGHT, fruit(), Some("apple".into()))
                .on_change(move |value, _, _| log.borrow_mut().push(value.clone()))
        });
        cx.update(|window, _| window.activate_window());
        assert!(!cx.update(|window, cx| overlay_open(window, cx)));
        press(cx, "fruit");
        assert!(shown("fruit-popup-surface"));
        assert!(shown("fruit-icon") && shown("fruit-apple-check"));
        assert!(cx.update(|window, cx| overlay_open(window, cx)));
        press(cx, "fruit-pear");
        assert!(!cx.update(|window, cx| overlay_open(window, cx)));
        assert_eq!(*picked.borrow(), [Some(Key::from("pear"))]);
    }

    #[gpui::test]
    fn a_skinned_switch_reports_flips_and_draws_its_look(cx: &mut TestAppContext) {
        let flips: Rc<RefCell<Vec<bool>>> = Rc::default();
        let log = flips.clone();
        let cx = harness(cx, move |_, _| {
            let log = log.clone();
            switch("skin-switch", false, LIGHT.ink, |on, progress| {
                let name = match (on, progress) {
                    (false, 0.) => "knob-off",
                    _ => "knob-moved",
                };
                wp::prelude::node(name, gpui::Role::Image).size(px(20.))
            })
            .on_change(move |next, _, _| log.borrow_mut().push(*next))
        });
        assert!(shown("knob-off"));
        press(cx, "skin-switch");
        assert_eq!(*flips.borrow(), [true]);
        assert!(
            shown("knob-off"),
            "a controlled switch keeps the owner's value"
        );
    }

    #[gpui::test]
    fn a_rail_with_no_room_open_highlights_nothing_and_slots_stay_inert(cx: &mut TestAppContext) {
        let seen: Rc<RefCell<Vec<(Key, bool)>>> = Rc::default();
        let changes: Rc<RefCell<Vec<Key>>> = Rc::default();
        let (log, changed) = (seen.clone(), changes.clone());
        let on: Rc<RefCell<Option<Key>>> = Rc::default();
        let held = on.clone();
        let cx = harness(cx, move |_, _| {
            let (log, changed) = (log.clone(), changed.clone());
            rail(
                "rooms",
                held.borrow().clone(),
                LIGHT.ink,
                move |el, key, active| {
                    log.borrow_mut().push((key.clone(), active));
                    el.h(px(20.))
                },
            )
            .slot(wp::prelude::node("heading", gpui::Role::Label).h(px(12.)))
            .tab("general", "General")
            .tab("privacy", "Privacy")
            .on_change(move |key, _, _| changed.borrow_mut().push(key.clone()))
        });
        assert!(seen.borrow().iter().all(|(_, active)| !active));
        seen.borrow_mut().clear();
        *on.borrow_mut() = Some("privacy".into());
        woven_primitives::test_support::redraw(cx);
        assert!(seen.borrow().contains(&("privacy".into(), true)));
        assert!(seen.borrow().contains(&("general".into(), false)));
        press(cx, "heading");
        assert!(changes.borrow().is_empty());
        press(cx, "rooms-tab-general");
        assert_eq!(*changes.borrow(), [Key::from("general")]);
    }

    #[gpui::test]
    fn a_segmented_choice_moves_with_arrows_and_glides_its_pill(cx: &mut TestAppContext) {
        let picks: Rc<RefCell<Vec<Key>>> = Rc::default();
        let held: Rc<RefCell<Key>> = Rc::new(RefCell::new("light".into()));
        let (log, on) = (picks.clone(), held.clone());
        let cx = harness(cx, move |_, _| {
            let (log, on) = (log.clone(), on.clone());
            let now = on.borrow().clone();
            segmented(
                "look",
                [("light", "Light"), ("dark", "Dark"), ("auto", "Auto")],
                Some(now),
                LIGHT.ink,
                px(7.),
                |el| el.bg(rgba(LIGHT.lift)),
                |el, _| el.h(px(20.)).w(px(40.)),
            )
            .on_change(move |value, _, _| {
                log.borrow_mut().push(value.clone());
                *on.borrow_mut() = value.clone();
            })
        });
        assert!(!shown("look-glide"), "nothing glides at rest");
        press(cx, "look-dark");
        assert_eq!(*picks.borrow(), [Key::from("dark")]);
        woven_primitives::test_support::redraw(cx);
        assert!(shown("look-glide"), "the pill glides to the new segment");
        woven_primitives::test_support::advance(cx, 400);
        assert!(!shown("look-glide"), "the pill settles");
        tap(cx, "right");
        assert_eq!(*picks.borrow(), [Key::from("dark"), Key::from("auto")]);
    }
}
