use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::{
    Background, Bounds, BoxShadow, Div, Hsla, IntoElement, ParentElement, Pixels, Rgba, Size,
    Styled, Window, WindowId, canvas, div, linear_color_stop, linear_gradient, point, prelude::*,
    px, rgb, rgba,
};

use crate::cell::line;
use crate::tokens::{SurfaceStyle, Theme};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pub bounds: Bounds<Pixels>,
    pub radius: f32,
    pub dark: bool,
}

pub type Tell = fn(&Window, Plate) -> bool;

thread_local! {
    static HOST: Cell<Option<Tell>> = const { Cell::new(None) };
    static TOLD: RefCell<HashMap<WindowId, (Plate, Size<Pixels>)>> = RefCell::default();
}

pub fn set_host(tell: Tell) {
    HOST.set(Some(tell));
}

pub fn live() -> bool {
    HOST.get().is_some()
}

pub fn clear(window: &Window) {
    TOLD.with_borrow_mut(|told| told.remove(&window.window_handle().window_id()));
}

pub fn plate(radius: f32, dark: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let Some(tell) = HOST.get() else {
                return;
            };
            let plate = Plate {
                bounds,
                radius,
                dark,
            };
            let window_id = window.window_handle().window_id();
            let shape = (plate, window.viewport_size());
            let moved = TOLD.with_borrow(|told| told.get(&window_id) != Some(&shape));
            if moved && tell(window, plate) {
                TOLD.with_borrow_mut(|told| told.insert(window_id, shape));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn translucent(style: SurfaceStyle) -> bool {
    style.translucent(live())
}

pub fn fill(theme: &Theme, style: SurfaceStyle) -> Background {
    match translucent(style) {
        true => tint(theme),
        false => rgba(theme.glass_solid).into(),
    }
}

pub fn tint(theme: &Theme) -> Background {
    tinted_glass(theme, None)
}

fn tab_color(base: u32, page: Option<u32>) -> u32 {
    let Some(rgb) = page else { return base };
    let channel = |shift: u32| {
        let surface = (base >> (shift + 8)) & 255;
        let page = (rgb >> shift) & 255;
        ((7 * surface + page + 4) / 8) << (shift + 8)
    };
    channel(16) | channel(8) | channel(0) | (base & 255)
}

fn tinted_glass(theme: &Theme, page: Option<u32>) -> Background {
    linear_gradient(
        155.,
        linear_color_stop(rgba(tab_color(theme.glass_top, page)), 0.),
        linear_color_stop(rgba(tab_color(theme.glass_bottom, page)), 1.),
    )
}

const SPACE_KEPT: (f32, f32) = (0.75, 0.5);
const SPACE_STEP: (f32, f32) = (-0.08, 0.05);

fn space_color(base: u32, space: u32, dark: bool) -> u32 {
    let (kept, step) = match dark {
        false => (SPACE_KEPT.0, SPACE_STEP.0),
        true => (SPACE_KEPT.1, SPACE_STEP.1),
    };
    let (surface, space) = (Hsla::from(rgba(base)), Hsla::from(rgb(space)));
    let color = Rgba::from(Hsla {
        h: space.h,
        s: space.s * kept,
        l: surface.l + step,
        a: 1.,
    });
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    channel(color.r) << 24 | channel(color.g) << 16 | channel(color.b) << 8 | 255
}

pub fn body(theme: &Theme, space: Option<u32>, page: Option<u32>) -> u32 {
    let base = theme.glass_solid | 255;
    let ground = match space {
        Some(space) => space_color(base, space, dark(theme)),
        None => base,
    };
    tab_color(ground, page)
}

pub fn rims(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        inset(theme.glass_rim, 0., 1.),
        inset(theme.glass_side, 1., 0.),
        line(theme.glass_line),
    ]
}

pub fn inset(color: u32, x: f32, y: f32) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(x), px(y)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    }
}

pub const DEEP_DROP: f32 = 22.;
pub const DEEP_BLUR: f32 = 54.;
pub const PILL_DROP: f32 = 6.;
pub const PILL_BLUR: f32 = 16.;

fn drop(theme: &Theme, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color: rgba(theme.glass_shadow).into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

pub fn shadows(theme: &Theme) -> Vec<BoxShadow> {
    let mut shadows = rims(theme);
    shadows.push(drop(theme, DEEP_DROP, DEEP_BLUR));
    shadows
}

pub fn pill_shadows(theme: &Theme) -> Vec<BoxShadow> {
    let mut shadows = rims(theme);
    shadows.push(drop(theme, PILL_DROP, PILL_BLUR));
    shadows
}

pub fn lifted(theme: &Theme) -> Vec<BoxShadow> {
    vec![
        inset(theme.lift_rim, 0., 1.),
        line(theme.lift_line),
        BoxShadow {
            color: rgba(theme.lift_shadow).into(),
            offset: point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

const SELECTED: u32 = 0x0F172A1F;
const SELECTED_ON_COLOR: u32 = 0xFFFFFFA8;
const SELECTED_DARK: u32 = 0xFFFFFF2B;

pub fn selected(theme: &Theme, colored: bool) -> u32 {
    match (dark(theme), colored) {
        (true, _) => SELECTED_DARK,
        (false, true) => SELECTED_ON_COLOR,
        (false, false) => SELECTED,
    }
}

pub fn recessed(theme: &Theme) -> Vec<BoxShadow> {
    vec![inset(theme.well_rim, 0., 1.), line(theme.well_line)]
}

pub fn dark(theme: &Theme) -> bool {
    theme.ink == Theme::of(true).ink
}

pub fn pane(theme: &'static Theme, style: SurfaceStyle, radius: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .bg(fill(theme, style))
        .shadow(shadows(theme))
        .when(translucent(style), |pane| {
            pane.child(plate(radius, dark(theme)))
        })
}

pub fn pill_pane(theme: &'static Theme, style: SurfaceStyle, radius: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .bg(fill(theme, style))
        .shadow(pill_shadows(theme))
        .when(translucent(style), |pane| {
            pane.child(plate(radius, dark(theme)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{DARK, LIGHT};

    #[test]
    fn appearance_survives_copying_theme_tokens() {
        let themes = [LIGHT, DARK];
        assert!(!dark(&themes[0]));
        assert!(dark(&themes[1]));
    }

    fn overlay(top: u32, bottom: u32) -> f64 {
        let alpha = (top & 255) as f64 / 255.;
        let linear = |shift: u32| {
            let at = |color: u32| ((color >> shift) & 255) as f64 / 255.;
            let c = at(top) * alpha + at(bottom) * (1. - alpha);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(24) + 0.7152 * linear(16) + 0.0722 * linear(8)
    }

    #[test]
    fn tab_tint_keeps_the_material_and_text_contrast() {
        assert_eq!(tab_color(0x00112233, None), 0x00112233);
        assert_eq!(tab_color(0x00000055, Some(0xff8000)), 0x20100055);
        for theme in [&LIGHT, &DARK] {
            for color in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff] {
                for base in [theme.glass_solid, theme.glass_top, theme.glass_bottom] {
                    let tinted = tab_color(base, Some(color));
                    assert_eq!(base & 255, tinted & 255);
                    let surface = overlay(tinted | 255, 0) + 0.05;
                    for ink in [theme.ink, theme.ink2] {
                        let glyph = overlay(ink, tinted) + 0.05;
                        assert!(surface.max(glyph) / surface.min(glyph) >= 4.5);
                    }
                }
            }
        }
    }

    #[test]
    fn the_body_takes_a_spaces_hue_and_keeps_the_text_readable() {
        for theme in [&LIGHT, &DARK] {
            assert_eq!(body(theme, None, None), theme.glass_solid | 255);
            for space in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x34c77b] {
                for page in [None, Some(0xff8000)] {
                    let ground = body(theme, Some(space), page);
                    assert_eq!(ground & 255, 255, "the body is opaque");
                    let surface = overlay(ground, 0) + 0.05;
                    for ink in [theme.ink, theme.ink2] {
                        let glyph = overlay(ink, ground) + 0.05;
                        assert!(surface.max(glyph) / surface.min(glyph) >= 4.5);
                    }
                }
            }
            let [r, g, b, _] = body(theme, Some(0x00ff00), None).to_be_bytes();
            assert!(g > r && g > b, "a green Space gives a green body");
            let [r, g, b, _] = body(theme, Some(0x808080), None).to_be_bytes();
            assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "grey stays grey");
        }
    }
}
