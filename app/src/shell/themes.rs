use std::cell::Cell;

use crate::tokens::shell::FORM_PLACEHOLDER;
use gpui::{App, Context, Rgba, canvas, div, point, prelude::*, px, size};

use super::Shell;
use crate::{
    palette::{self, Palette, Tone},
    text_input::Colors,
    theme::{Appearance, GRAIN_TILE, INACTIVE_TEXTURE, Texture, Theme},
};

type Reckoned = (Rgba, Rgba, f32, f32);

thread_local! {
    static RECKONED: Cell<Option<Reckoned>> = const { Cell::new(None) };
}

pub use woven_ui::appearance::{AppAppearance, app_appearance};

const PALETTES: usize = 64;

pub(super) type PaletteKey = (Option<Theme>, Tone, u16);

impl Shell {
    pub(super) fn theme_of(&self, space: u64) -> Option<Theme> {
        let kept = self.spaces.iter().find(|each| each.id == space);
        kept.and_then(|each| each.theme)
    }

    pub(super) fn space_theme(&self, space: u64) -> Option<Theme> {
        if self.private {
            return None;
        }
        let dark = self.tone_of(space) == Tone::Dark;
        self.theme_of(space)
            .map(|theme| theme.shown(dark))
            .or_else(|| {
                let entry = self.spaces.iter().find(|each| each.id == space)?;
                entry.color.map(Theme::of_color)
            })
    }

    pub(super) fn tone_of(&self, space: u64) -> Tone {
        self.tone_with(self.theme_of(space).as_ref())
    }

    pub(super) fn tone_with(&self, theme: Option<&Theme>) -> Tone {
        if self.private {
            return Tone::Dark;
        }
        match theme.map(|theme| theme.appearance) {
            Some(Appearance::Light) => Tone::Light,
            Some(Appearance::Dark) => Tone::Dark,
            Some(Appearance::Automatic) | None => self.system_tone,
        }
    }

    pub(super) fn watch_appearance(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.app_appearance = app_appearance(cx);
        let dark = self.app_appearance.is_dark(window.appearance());
        self.system_tone = self
            .forced_tone
            .unwrap_or(if dark { Tone::Dark } else { Tone::Light });
        let active = window.is_window_active();
        if active && !self.window_active {
            cx.defer_in(window, |shell, _, cx| shell.live_window_active(cx));
        }
        self.window_active = active;
        if self.window_watches.is_empty() {
            self.window_watches = vec![
                cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
                cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            ];
        }
    }

    pub(super) fn set_app_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        log!("browser: appearance {}", appearance.name());
        cx.set_global(AppAppearance(appearance));
        self.app_appearance = appearance;
        self.browser.set_appearance(appearance, cx);
        self.update_menus(cx);
        cx.refresh_windows();
    }

    pub fn look_followed(&mut self, appearance: Appearance, header: bool, cx: &mut Context<Self>) {
        cx.set_global(AppAppearance(appearance));
        cx.set_global(super::LoneSpaceHeader(header));
        if self.app_appearance == appearance && self.lone_header == header {
            return;
        }
        self.app_appearance = appearance;
        self.lone_header = header;
        self.update_menus(cx);
        cx.notify();
    }

    pub fn force_tone(&mut self, tone: Option<Tone>) {
        self.forced_tone = tone;
    }

    pub(super) fn window_tint(&self) -> Rgba {
        match self.blurred {
            true => self.palette.tint,
            false => self.palette.underlay,
        }
    }

    pub(super) fn palette_of(&self, space: u64) -> Palette {
        let key = (
            self.space_theme(space),
            self.tone_of(space),
            (crate::palette::of_level(palette::transparency()) * 1000.).round() as u16,
        );
        let mut palettes = self.palettes.borrow_mut();
        if let Some(at) = palettes.iter().position(|(each, _)| *each == key) {
            let kept = palettes.remove(at);
            palettes.push(kept);
            return kept.1;
        }
        let palette = Palette::at(key.0.as_ref(), key.1, f32::from(key.2) / 1000.);
        if palettes.len() == PALETTES {
            palettes.remove(0);
        }
        palettes.push((key, palette));
        palette
    }

    pub(super) fn update_palette(&mut self, cx: &mut Context<Self>) {
        let (space, beside) = self.colored_pages();
        let mut palette = self.palette_of(space);
        if let Some((beside, t)) = beside {
            palette = palette.toward(&self.palette_of(beside), t);
        }
        self.palette = palette;
        if beside.is_none() && crate::checked() {
            self.log_window_reckoning();
        }
        let light = palette.tone == Tone::Light;
        if self.window_light != Some(light) {
            self.window_light = Some(light);
            self.browser.set_window_light(light, cx);
            log!("browser: window light {light}");
        }
        let look = self.menu_look();
        if self.capture_look != Some(look) {
            self.capture_look = Some(look);
            self.browser.capture_look(self.selected, look, cx);
        }
        if super::commands::key_shell(cx).is_some_and(|key| key == cx.weak_entity()) {
            palette::set_current(palette, cx);
        }
    }

    pub(super) fn form_colors(cx: &Context<Self>) -> impl Fn(&App) -> Colors + 'static + use<> {
        let shell = cx.weak_entity();
        move |cx| {
            let palette = shell.upgrade().map(|shell| shell.read(cx).palette);
            Colors::placeholder(palette.unwrap_or_default().gray(FORM_PLACEHOLDER))
        }
    }

    pub(super) fn transparency_picked(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    pub(super) fn paged_weights(&self) -> Vec<(u64, f32)> {
        match self.colored_pages() {
            (space, Some((beside, t))) => vec![(space, 1. - t), (beside, t)],
            (space, None) => vec![(space, 1.)],
        }
    }

    pub(super) fn log_window_reckoning(&self) {
        let (width, height) = (
            f32::from(self.viewport.width),
            f32::from(self.viewport.height),
        );
        let palette = &self.palette;
        let key = (palette.tint, palette.space_tint, width, height);
        if width <= 0. || height <= 0. || RECKONED.get() == Some(key) {
            return;
        }
        RECKONED.set(Some(key));
        let level = |at: Rgba| ((at.r + at.g + at.b) / 3. * 255.).round() as u8;
        let [black, grey, white] = palette.window_over_greys(0.).map(level);
        let [lifted, ..] = palette.window_over_greys(1.).map(level);
        log!(
            "browser: window reckons {black} {grey} {white} lifted {lifted} at 60,450 in \
             {width:.0}x{height:.0}"
        );
    }

    pub(super) fn window_background(&self) -> gpui::Div {
        let pages = self.paged_weights();
        let corner = self.window_corner();
        let background = div()
            .absolute()
            .size_full()
            .rounded(px(corner))
            .bg(self.space_color());
        let dimmed = if self.window_active {
            1.
        } else {
            INACTIVE_TEXTURE
        };
        background.children(pages.into_iter().filter_map(|(space, weight)| {
            let theme = self.space_theme(space).filter(|theme| theme.grain > 0.)?;
            Some(texture_layer(
                theme.texture,
                theme.grain_opacity() * weight * dimmed,
            ))
        }))
    }
}

pub(super) fn texture_layer(texture: Texture, opacity: f32) -> impl IntoElement + use<> {
    div().absolute().size_full().opacity(opacity).child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let image = texture.image();
                let tile = GRAIN_TILE as f32 / window.scale_factor();
                let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let (columns, rows) = ((width / tile).ceil() as i32, (height / tile).ceil() as i32);
                for row in 0..rows {
                    for column in 0..columns {
                        let origin =
                            bounds.origin + point(px(column as f32 * tile), px(row as f32 * tile));
                        let tile = gpui::Bounds::new(origin, size(px(tile), px(tile)));
                        window
                            .paint_image(tile, tile, px(0.).into(), image.clone(), 0, false)
                            .ok();
                    }
                }
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests;
