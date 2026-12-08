use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Context, Rgba, SharedString,
    accesskit::{HasPopup, Role, Toggled},
    canvas, div,
    prelude::*,
    px, rgb, svg,
};

use crate::agents::request::{self, Sent};
pub use crate::keyboard_ring::{ring, ring_round};
use crate::palette::{FIELD_PLATE, INK, OVERLAY_DARK, PAPER, TEXT_SECONDARY, darker, ink_states};
use crate::text_input::Colors;
use crate::tokens::palette::{ACCENT_HOVERED, ACCENT_PRESSED, DIALOG_LIGHT, LIGHT_TEXT_SECONDARY};
use crate::tokens::radius;
use crate::tokens::settings::{
    BUTTON_GLYPH, CHECK_BOX, CHECK_GAP, CHECK_GLYPH, CHECK_RADIUS, CHEVRONS, CHEVRONS_ALPHA,
    CHEVRONS_END, CHEVRONS_GAP, CHIP, CHIP_FIXED, CHIP_FIXED_TEXT, CHIP_HEIGHT, CHIP_NONE_TEXT,
    CHIP_PADDING, CHIP_RADIUS, CHIP_TEXT, CHIP_WIDTH, CONTROL_GAP, CONTROL_HEIGHT, CONTROL_HOVERED,
    CONTROL_HOVERED_LIGHT, CONTROL_PADDING, CONTROL_PRESSED, CONTROL_PRESSED_LIGHT, CONTROL_RADIUS,
    DETAIL_LINE, DETAIL_SIZE, DETAIL_TOP, END_GAP, GLYPH, GLYPH_OFF, GLYPH_ON, GLYPH_PLATE,
    GLYPH_PLATE_FILL, GLYPH_PLATE_GAP, GROUND_KNOB, KNOB, KNOB_INSET, LINE_ROW_HEIGHT, NAME,
    NAME_OFF, ON_CONTROL, ON_DETAIL, ON_HOVERED, ON_LINE, ON_PRESSED, ON_SWITCH_OFF, PADDING,
    POPUP_PADDING, RESTORE_RADIUS, ROW_HEIGHT, ROW_X, SIDE_ROOM, STACKED_GAP, SWITCH_HEIGHT,
    SWITCH_OFF, SWITCH_OFF_LIGHT, SWITCH_WIDTH,
};
use crate::tokens::settings::{
    FOLDER_GLYPH, FOLDER_LEFT, FOLDER_RIGHT, MARK, MARK_GAP, MARK_ROW, POPUP_WIDTH, PRIMARY,
    SCOPE_CHEVRON, SCOPE_GAP, SCOPE_HEIGHT, SCOPE_LEFT, SCOPE_LINE, SCOPE_RIGHT, SCOPE_TEXT,
    SEGMENT_HEIGHT, SEGMENT_INSET, SEGMENT_LINE, SEGMENT_RADIUS, SEGMENT_TEXT, SEGMENT_X, WORKING,
};
use crate::tokens::settings::{SENT_CHEVRON, SENT_GAP, SENT_INDENT, SENT_LABEL, SENT_LINES};
use crate::tokens::shell::ICON_INK;
use crate::tokens::text::SMALL;
use crate::tokens::{button, group};

mod assistant;
pub use assistant::{
    Act, SIGN_IN, SIGN_INS_STAY, another_agent_name_row, another_agent_row, assistant_name,
    assistant_name_alone, assistant_row, first_run_row, installed_row,
};

pub type Drawn = Rc<RefCell<DrawnLog>>;

#[derive(Default)]
pub struct DrawnLog {
    logged: Vec<String>,
    this_frame: Vec<String>,
}

impl DrawnLog {
    pub fn frame(&mut self) {
        self.logged = std::mem::take(&mut self.this_frame);
    }

    pub fn clear(&mut self) {
        self.logged.clear();
        self.this_frame.clear();
    }

    pub fn lines(&self) -> &[String] {
        &self.logged
    }

    fn draw(&mut self, what: &str, line: String) -> bool {
        let at = line.find(&format!(" {what} at "));
        let at = line[..at.map_or(line.len(), |at| at + what.len() + 5)].to_owned();
        self.this_frame.retain(|each| !each.starts_with(&at));
        self.this_frame.push(line.clone());
        let new = !self.logged.contains(&line);
        if new {
            crate::log!("{line}");
            self.logged.retain(|each| !each.starts_with(&at));
            self.logged.push(line);
        }
        new
    }
}

pub fn drawn(what: String, logged: Drawn) -> gpui::Canvas<()> {
    drawn_of("settings", what, logged)
}

pub fn drawn_of(of: &'static str, what: String, logged: Drawn) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, _, _| {
            let (x, y) = (f32::from(bounds.center().x), f32::from(bounds.center().y));
            let line = format!("browser: {of} {what} at {x:.0} {y:.0}");
            logged.borrow_mut().draw(&what, line);
        },
    )
    .absolute()
    .inset_0()
}

pub fn named_button<E: StatefulInteractiveElement>(control: E, name: impl Into<SharedString>) -> E {
    control.role(Role::Button).aria_label(name)
}

pub fn named_switch<E: StatefulInteractiveElement>(
    control: E,
    name: impl Into<SharedString>,
    on: bool,
) -> E {
    let toggled = if on { Toggled::True } else { Toggled::False };
    control
        .role(Role::Switch)
        .aria_label(name)
        .aria_toggled(toggled)
}

pub fn named_check<E: StatefulInteractiveElement>(
    control: E,
    name: impl Into<SharedString>,
    on: bool,
) -> E {
    let toggled = if on { Toggled::True } else { Toggled::False };
    control
        .role(Role::CheckBox)
        .aria_label(name)
        .aria_toggled(toggled)
}

pub fn named_dimmed<E: StatefulInteractiveElement>(
    control: E,
    name: impl Into<SharedString>,
    enabled: bool,
) -> E {
    let control = named_button(control, name);
    match enabled {
        true => control,
        false => control.a11y_synthetic_children(|builder| builder.parent_node().set_disabled()),
    }
}

pub fn named_popup<E: StatefulInteractiveElement>(
    control: E,
    name: impl Into<SharedString>,
    item: impl Into<SharedString>,
) -> E {
    control
        .role(Role::Button)
        .aria_label(name)
        .aria_value(item)
        .a11y_synthetic_children(|builder| builder.parent_node().set_has_popup(HasPopup::Menu))
}

pub fn stop_button(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    a11y: bool,
) -> gpui::Stateful<gpui::Div> {
    let title = title.into();
    button(look, id, title.clone()).when(a11y, |button| named_button(button, title))
}

pub fn stop_switch(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    on: bool,
    slid: f32,
    accent: Rgba,
    a11y: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .when(a11y, |control| named_switch(control, name, on))
        .tab_index(0)
        .focus_from_keys_only()
        .rounded_full()
        .focus_visible(ring_round(look.ink))
        .relative()
        .child(switch(look, on, slid, accent))
}

pub fn stop_popup(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    item: SharedString,
    width: f32,
    open: bool,
    a11y: bool,
) -> gpui::Stateful<gpui::Div> {
    popup(look, item.clone(), width, open)
        .relative()
        .id(id)
        .when(a11y, |control| named_popup(control, name, item))
        .tab_index(0)
        .focus_from_keys_only()
        .focus_visible(ring(look.ink))
}

#[derive(Clone, Copy)]
pub enum Chip {
    Keys,
    Fixed,
    None,
}

pub fn chip(base: Rgba, keys: SharedString, kind: Chip) -> gpui::Div {
    let (fill, text) = match kind {
        Chip::Keys => (CHIP, CHIP_TEXT),
        Chip::Fixed => (CHIP_FIXED, CHIP_FIXED_TEXT),
        Chip::None => (CHIP, CHIP_NONE_TEXT),
    };
    div()
        .flex_none()
        .h(px(CHIP_HEIGHT))
        .min_w(px(CHIP_WIDTH))
        .px(px(CHIP_PADDING))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CHIP_RADIUS))
        .bg(base.opacity(fill))
        .text_size(px(SMALL))
        .text_color(base.opacity(text))
        .child(keys)
}

pub fn stop_chip(
    look: &Look,
    base: Rgba,
    id: impl Into<gpui::ElementId>,
    name: &str,
    keys: SharedString,
    kind: Chip,
    a11y: bool,
) -> gpui::Stateful<gpui::Div> {
    let (hovered, pressed) = (look.hovered, look.pressed);
    let said = format!("{name}, {keys}");
    chip(base, keys, kind)
        .id(id)
        .when(a11y, |chip| named_button(chip, said))
        .tab_index(0)
        .focus_from_keys_only()
        .focus_visible(ring(look.ink))
        .hover(move |chip| chip.bg(hovered))
        .active(move |chip| chip.bg(pressed))
}

pub fn stop_restore(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    name: &str,
    a11y: bool,
) -> gpui::Stateful<gpui::Div> {
    let (hovered, pressed) = (look.hovered, look.pressed);
    let said = format!("Restore Defaults for {name}");
    div()
        .id(id)
        .when(a11y, |restore| named_button(restore, said))
        .tab_index(0)
        .focus_from_keys_only()
        .focus_visible(ring(look.ink))
        .size(px(CHIP_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RESTORE_RADIUS))
        .hover(move |restore| restore.bg(hovered))
        .active(move |restore| restore.bg(pressed))
        .relative()
        .child(
            svg()
                .path("icons/rotate-ccw.svg")
                .size(px(BUTTON_GLYPH))
                .text_color(look.ink),
        )
}

pub const SLIDE: f32 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub surface: Rgba,
    pub ink: Rgba,
    pub line: Rgba,
    pub detail: Rgba,
    pub control: Rgba,
    pub field: Rgba,
    pub hovered: Rgba,
    pub pressed: Rgba,
    pub switch_off: Rgba,
    pub knob: Rgba,
    pub on: Rgba,
    pub knob_on: Rgba,
    pub glyph_plate: Rgba,
    pub glyph: Rgba,
    pub heading: Rgba,
    pub edge: Option<Rgba>,
    pub primary: Rgba,
    pub on_primary: Rgba,
    pub primary_hovered: Rgba,
    pub primary_pressed: Rgba,
}

impl Look {
    pub fn settings(dark: bool) -> Look {
        let (card, base, other) = match dark {
            true => (rgb(OVERLAY_DARK), rgb(PAPER), rgb(INK)),
            false => (rgb(DIALOG_LIGHT), rgb(INK), rgb(PAPER)),
        };
        let pick = |dark_alpha: f32, light_alpha: f32| if dark { dark_alpha } else { light_alpha };
        let surface = card.blend(base.opacity(group::FILL));
        let mix = |amount: f32| surface.blend(base.opacity(amount));
        let ink = mix(NAME);
        let (primary_hovered, primary_pressed) = ink_states(mix(PRIMARY), other);
        Look {
            surface,
            ink,
            line: mix(group::LINE),
            detail: mix(pick(TEXT_SECONDARY, LIGHT_TEXT_SECONDARY)),
            control: mix(button::SECONDARY),
            field: mix(FIELD_PLATE),
            hovered: mix(pick(CONTROL_HOVERED, CONTROL_HOVERED_LIGHT)),
            pressed: mix(pick(CONTROL_PRESSED, CONTROL_PRESSED_LIGHT)),
            switch_off: mix(pick(SWITCH_OFF, SWITCH_OFF_LIGHT)),
            knob: ink,
            on: base,
            knob_on: other,
            glyph_plate: mix(GLYPH_PLATE_FILL),
            glyph: mix(GLYPH_ON),
            heading: ink,
            edge: None,
            primary: mix(PRIMARY),
            on_primary: other,
            primary_hovered,
            primary_pressed,
        }
    }

    pub fn on(surface: Rgba, ink: Rgba, accent: Rgba) -> Look {
        let mix = |amount: f32| surface.blend(ink.opacity(amount));
        let line = mix(ON_LINE);
        Look {
            surface,
            ink,
            line,
            detail: mix(ON_DETAIL),
            control: mix(ON_CONTROL),
            field: mix(FIELD_PLATE),
            hovered: mix(ON_HOVERED),
            pressed: mix(ON_PRESSED),
            switch_off: mix(ON_SWITCH_OFF),
            knob: ink,
            on: accent,
            knob_on: rgb(GROUND_KNOB),
            glyph_plate: mix(GLYPH_PLATE_FILL),
            glyph: mix(GLYPH_ON),
            heading: ink,
            edge: Some(line),
            primary: accent,
            on_primary: rgb(GROUND_KNOB),
            primary_hovered: darker(accent, ACCENT_HOVERED),
            primary_pressed: darker(accent, ACCENT_PRESSED),
        }
    }

    pub fn off(&self) -> Rgba {
        self.surface.blend(self.ink.opacity(NAME_OFF / NAME))
    }

    pub fn light(&self) -> bool {
        let lum = |c: Rgba| c.r + c.g + c.b;
        lum(self.ink) < lum(self.surface)
    }

    pub fn field(&self) -> Colors {
        Colors {
            placeholder: self.detail.into(),
            caret: Some(self.ink.into()),
            ..Colors::default()
        }
    }
}

pub fn field_colors<V: 'static>(
    owner: &Context<V>,
    look: fn(&V) -> Look,
) -> impl Fn(&App) -> Colors + 'static + use<V> {
    let owner = owner.weak_entity();
    move |cx| {
        owner
            .upgrade()
            .map_or_else(Colors::default, |owner| look(owner.read(cx)).field())
    }
}

pub fn group(look: &Look, rows: impl IntoIterator<Item = gpui::Div>) -> gpui::Div {
    group_lined(look, rows.into_iter().map(|row| (row, 0.)))
}

pub fn group_lined(look: &Look, rows: impl IntoIterator<Item = (gpui::Div, f32)>) -> gpui::Div {
    let rows = rows.into_iter().enumerate().map(|(index, (row, x))| {
        let line = div()
            .absolute()
            .top_0()
            .left(px(x))
            .right(px(if x > 0. { ROW_X } else { 0. }))
            .h(px(1.))
            .bg(look.line);
        div()
            .relative()
            .child(row)
            .when(index > 0, |below| below.child(line))
    });
    div()
        .flex()
        .flex_col()
        .rounded(px(radius::ROW))
        .bg(look.surface)
        .when_some(look.edge, |group, edge| group.border_1().border_color(edge))
        .children(rows)
}

pub fn frame() -> gpui::Div {
    div()
        .min_h(px(ROW_HEIGHT))
        .px(px(ROW_X))
        .py(px(PADDING))
        .flex()
        .items_center()
}

pub fn detail_type() -> gpui::Div {
    div()
        .text_size(px(DETAIL_SIZE))
        .line_height(px(DETAIL_LINE))
}

pub fn text(look: &Look, name: impl Into<SharedString>, line: Option<SharedString>) -> gpui::Div {
    let lined = line.is_some();
    let line = line.map(|line| {
        detail_type()
            .mt(px(DETAIL_TOP))
            .text_color(look.detail)
            .child(line)
    });
    div()
        .flex_1()
        .min_w_0()
        .when(lined, |text| {
            text.min_h(px(LINE_ROW_HEIGHT - 2. * PADDING))
                .flex()
                .flex_col()
                .justify_center()
        })
        .child(name_of(name))
        .children(line)
}

fn name_of(name: impl Into<SharedString>) -> gpui::Div {
    div()
        .truncate()
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(name.into())
}

pub fn command_text(
    look: &Look,
    name: impl Into<SharedString>,
    detail: &crate::agents::cli::Detail,
    mono: &'static str,
) -> gpui::Div {
    let run = |len: usize, family: &'static str| gpui::TextRun {
        len,
        font: gpui::font(family),
        color: look.detail.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = &detail.line;
    let runs = match &detail.mono {
        Some(command) => vec![
            run(command.start, crate::face::UI),
            run(command.len(), mono),
            run(line.len() - command.end, crate::face::UI),
        ],
        None => vec![run(line.len(), crate::face::UI)],
    };
    let runs: Vec<_> = runs.into_iter().filter(|run| run.len > 0).collect();
    let small = || detail_type().mt(px(DETAIL_TOP)).text_color(look.detail);
    div()
        .flex_1()
        .min_w_0()
        .child(name_of(name))
        .child(small().child(gpui::StyledText::new(line.clone()).with_runs(runs)))
}

pub fn command_export(
    look: &Look,
    export: impl Into<SharedString>,
    mono: &'static str,
) -> gpui::Div {
    div()
        .w_full()
        .mt(px(DETAIL_TOP))
        .pl(px(GLYPH_PLATE + GLYPH_PLATE_GAP))
        .font_family(mono)
        .text_size(px(SMALL))
        .line_height(px(DETAIL_LINE))
        .text_color(look.detail)
        .child(export.into())
}

pub fn end(controls: impl IntoIterator<Item = gpui::AnyElement>) -> gpui::Div {
    div()
        .flex_none()
        .ml(px(END_GAP))
        .flex()
        .items_center()
        .gap(px(CONTROL_GAP))
        .children(controls)
}

pub fn row(name: impl Into<SharedString>, control: gpui::AnyElement) -> gpui::Div {
    frame()
        .child(name_of(name).flex_1().min_w_0())
        .child(end([control]))
}

pub fn detailed_row(
    look: &Look,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    control: Option<gpui::AnyElement>,
) -> gpui::Div {
    frame()
        .child(text(look, name, Some(detail.into())))
        .children(control.map(|c| end([c])))
}

pub fn pictured(
    look: &Look,
    name: impl Into<SharedString>,
    line: SharedString,
    pictures: impl IntoElement,
) -> gpui::Div {
    frame().child(text(look, name, Some(line))).child(
        div()
            .flex_none()
            .ml(px(END_GAP - SIDE_ROOM))
            .my(px(-SIDE_ROOM))
            .mr(px(-SIDE_ROOM))
            .child(pictures),
    )
}

pub fn stacked(
    look: &Look,
    name: impl Into<SharedString>,
    line: SharedString,
    inset: f32,
    control: impl IntoElement,
) -> gpui::Div {
    frame()
        .flex_col()
        .items_stretch()
        .child(text(look, name, Some(line)))
        .child(div().mt(px(STACKED_GAP)).mx(px(-inset)).child(control))
}

pub fn glyph_plate(look: &Look, glyph: &'static str, on: bool) -> gpui::Div {
    let color = if on {
        look.glyph
    } else {
        look.surface.blend(look.ink.opacity(GLYPH_OFF))
    };
    div()
        .flex_none()
        .size(px(GLYPH_PLATE))
        .mr(px(GLYPH_PLATE_GAP))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS))
        .bg(look.glyph_plate)
        .child(svg().path(glyph).size(px(GLYPH)).text_color(color))
}

pub fn button(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    lit(look, div().id(id).px(px(CONTROL_PADDING)))
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(title.into())
}

pub fn icon_button(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    glyph: &'static str,
) -> gpui::Stateful<gpui::Div> {
    let (hovered, pressed) = (look.ink.opacity(button::ICON_HOVERED), look.pressed);
    lit(look, div().id(id).w(px(button::HEIGHT)).justify_center())
        .bg(gpui::transparent_black())
        .hover(move |button| button.bg(hovered))
        .active(move |button| button.bg(pressed))
        .child(
            svg()
                .path(glyph)
                .size(px(BUTTON_GLYPH))
                .text_color(look.ink),
        )
}

pub fn primary(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    let (hovered, pressed) = (look.primary_hovered, look.primary_pressed);
    div()
        .id(id)
        .px(px(CONTROL_PADDING))
        .flex_none()
        .h(px(button::HEIGHT))
        .flex()
        .items_center()
        .rounded(px(button::RADIUS))
        .bg(look.primary)
        .text_color(look.on_primary)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .hover(move |button| button.bg(hovered))
        .active(move |button| button.bg(pressed))
        .child(title.into())
}

fn lit(look: &Look, control: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    let (hovered, pressed) = (look.hovered, look.pressed);
    control
        .tab_index(0)
        .focus_from_keys_only()
        .focus_visible(ring(look.ink))
        .flex_none()
        .h(px(button::HEIGHT))
        .flex()
        .items_center()
        .rounded(px(button::RADIUS))
        .bg(look.control)
        .hover(move |button| button.bg(hovered))
        .active(move |button| button.bg(pressed))
}

pub fn popup(look: &Look, label: impl Into<SharedString>, width: f32, open: bool) -> gpui::Div {
    let chevrons = svg()
        .flex_none()
        .path("icons/chevrons-up-down.svg")
        .size(px(CHEVRONS))
        .text_color(look.ink.opacity(CHEVRONS_ALPHA));
    div()
        .flex_none()
        .w(px(width))
        .h(px(CONTROL_HEIGHT))
        .pl(px(POPUP_PADDING))
        .pr(px(CHEVRONS_END))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(CHEVRONS_GAP))
        .rounded(px(CONTROL_RADIUS))
        .bg(if open { look.pressed } else { look.control })
        .when(!open, |popup| {
            let hovered = look.hovered;
            popup.hover(move |popup| popup.bg(hovered))
        })
        .child(div().min_w_0().truncate().child(label.into()))
        .child(chevrons)
}

pub fn folder_popup(
    look: &Look,
    id: impl Into<gpui::ElementId>,
    spoken: impl Into<SharedString>,
    name: impl Into<SharedString>,
    a11y: bool,
) -> gpui::Stateful<gpui::Div> {
    let name: SharedString = name.into();
    let folder = svg()
        .flex_none()
        .path("icons/folder.svg")
        .size(px(FOLDER_GLYPH))
        .text_color(look.ink.opacity(ICON_INK));
    let control = div()
        .id(id)
        .max_w(px(POPUP_WIDTH))
        .pl(px(FOLDER_LEFT))
        .pr(px(FOLDER_RIGHT))
        .gap(px(CHEVRONS_GAP));
    lit(look, control)
        .when(a11y, |control| {
            control
                .role(Role::Button)
                .aria_label(spoken)
                .aria_value(name.clone())
        })
        .child(folder)
        .child(div().min_w_0().truncate().child(name))
}

pub fn segmented(
    look: &Look,
    id: impl Into<SharedString>,
    choices: &[SharedString],
    chosen: Option<usize>,
    a11y: bool,
    mut each: impl FnMut(usize, gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div>,
) -> gpui::Div {
    let id: SharedString = id.into();
    let (hovered, plate) = (look.control, look.pressed);
    let segments = choices.iter().enumerate().map(|(index, words)| {
        let on = chosen == Some(index);
        let segment = div()
            .id((id.clone(), index))
            .when(a11y, |segment| {
                let toggled = if on { Toggled::True } else { Toggled::False };
                segment
                    .role(Role::RadioButton)
                    .aria_label(words.clone())
                    .aria_toggled(toggled)
            })
            .tab_index(0)
            .focus_from_keys_only()
            .focus_visible(ring(look.ink))
            .relative()
            .flex_none()
            .h(px(SEGMENT_HEIGHT))
            .px(px(SEGMENT_X))
            .flex()
            .items_center()
            .rounded(px(CONTROL_RADIUS))
            .when(on, |segment| {
                segment
                    .bg(plate)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(look.ink)
            })
            .when(!on, |segment| {
                segment
                    .text_color(look.detail)
                    .hover(move |segment| segment.bg(hovered))
            })
            .child(words.clone());
        each(index, segment)
    });
    let segments: Vec<_> = segments.collect();
    div()
        .flex_none()
        .flex()
        .items_center()
        .p(px(SEGMENT_INSET))
        .gap(px(SEGMENT_INSET))
        .rounded(px(SEGMENT_RADIUS))
        .bg(look.field)
        .text_size(px(SEGMENT_TEXT))
        .line_height(px(SEGMENT_LINE))
        .children(segments)
}

pub fn scope(look: &Look, name: impl Into<SharedString>, open: bool) -> gpui::Div {
    let chevron = svg()
        .flex_none()
        .path("icons/chevron-down.svg")
        .size(px(SCOPE_CHEVRON))
        .text_color(look.ink.opacity(CHEVRONS_ALPHA));
    let hovered = look.hovered;
    div()
        .flex_none()
        .h(px(SCOPE_HEIGHT))
        .pl(px(SCOPE_LEFT))
        .pr(px(SCOPE_RIGHT))
        .flex()
        .items_center()
        .gap(px(SCOPE_GAP))
        .rounded_full()
        .text_size(px(SCOPE_TEXT))
        .line_height(px(SCOPE_LINE))
        .font_weight(gpui::FontWeight::NORMAL)
        .bg(if open { look.pressed } else { look.control })
        .when(!open, |chip| chip.hover(move |chip| chip.bg(hovered)))
        .child(div().text_color(look.detail).child("For"))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(look.ink)
                .child(name.into()),
        )
        .child(chevron)
}

pub fn mark_row(
    look: &Look,
    name: impl Into<SharedString>,
    line: Option<SharedString>,
    controls: Vec<gpui::AnyElement>,
) -> gpui::Div {
    let mark = svg()
        .flex_none()
        .path(crate::product::mark_path(MARK))
        .size(px(MARK))
        .mr(px(MARK_GAP))
        .text_color(look.ink);
    frame()
        .min_h(px(MARK_ROW))
        .child(mark)
        .child(text(look, name, line))
        .when(!controls.is_empty(), |row| row.child(end(controls)))
}

pub fn switch(look: &Look, on: bool, slid: f32, accent: Rgba) -> impl IntoElement {
    let travel = SWITCH_WIDTH - KNOB - 2. * KNOB_INSET;
    let way = if on { slid } else { 1. - slid };
    div()
        .flex_none()
        .relative()
        .w(px(SWITCH_WIDTH))
        .h(px(SWITCH_HEIGHT))
        .rounded_full()
        .bg(if on { accent } else { look.switch_off })
        .child(
            div()
                .absolute()
                .top(px(KNOB_INSET))
                .left(px(KNOB_INSET + travel * way))
                .size(px(KNOB))
                .rounded_full()
                .bg(if on { look.knob_on } else { look.knob }),
        )
}

pub fn checkbox(look: &Look, on: bool, accent: Rgba, tick: Rgba) -> gpui::Div {
    let tick = svg()
        .path("icons/check.svg")
        .size(px(CHECK_GLYPH))
        .text_color(tick);
    div()
        .flex_none()
        .size(px(CHECK_BOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CHECK_RADIUS))
        .when(on, |ticked| ticked.bg(accent).child(tick))
        .when(!on, |empty| {
            empty.border_1().border_color(look.line).bg(look.switch_off)
        })
}

pub fn mark(look: &Look, on: bool, accent: Rgba, tick: Rgba) -> gpui::Div {
    checkbox(look, on, accent, tick).rounded_full()
}

pub fn checked_row(
    look: &Look,
    on: bool,
    name: impl Into<SharedString>,
    accent: Rgba,
    tick: Rgba,
) -> gpui::Div {
    frame()
        .gap(px(CHECK_GAP))
        .child(checkbox(look, on, accent, tick))
        .child(div().flex_1().min_w_0().truncate().child(name.into()))
}

pub fn sent_shown(count: usize, all: bool) -> (usize, bool) {
    let most = SENT_LINES as usize;
    match all || count <= most {
        true => (count, false),
        false => (most - 1, true),
    }
}

pub fn chevron_slot(opened: Option<bool>, color: gpui::Hsla) -> gpui::Div {
    let chevron = opened.map(|opened| chevron(opened, color));
    div()
        .w(px(SENT_CHEVRON))
        .flex_none()
        .flex()
        .items_center()
        .children(chevron)
}

fn chevron(up: bool, color: gpui::Hsla) -> gpui::Svg {
    svg()
        .path(match up {
            true => "icons/chevron-up.svg",
            false => "icons/chevron-down.svg",
        })
        .size(px(SENT_CHEVRON))
        .flex_none()
        .text_color(color)
}

#[allow(clippy::too_many_arguments)]
pub fn sent_part(
    id: impl Into<gpui::ElementId>,
    said: Option<String>,
    url: &str,
    sent: &[Sent],
    refused: bool,
    all: bool,
    (ink, detail): (gpui::Hsla, gpui::Hsla),
    a11y: bool,
    show_all: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Div {
    let small = |text: SharedString| {
        div()
            .text_size(px(SMALL))
            .line_height(px(DETAIL_LINE))
            .child(text)
    };
    let labelled = |label: &'static str, lines: Vec<gpui::AnyElement>| {
        div()
            .flex()
            .child(
                small(label.into())
                    .w(px(SENT_LABEL))
                    .flex_none()
                    .text_color(detail),
            )
            .child(div().flex_1().min_w_0().flex().flex_col().children(lines))
    };
    let cut = |line: gpui::Div| match all {
        true => line,
        false => line.truncate(),
    };
    let written = |text: &str| -> SharedString { request::escaped(text, false).0.into() };
    let to = cut(small(written(url)).min_w_0().text_color(ink));
    let (shown, more) = sent_shown(sent.len(), all);
    let mut lines: Vec<gpui::AnyElement> = (sent.iter().take(shown))
        .map(|line| {
            let row = div()
                .flex()
                .min_w_0()
                .pl(px(SENT_INDENT * f32::from(line.depth)));
            let row = match (line.name.is_empty(), line.value.is_empty()) {
                (false, true) => row.child(small(written(&line.name)).text_color(detail)),
                (true, _) => row.child(cut(small(written(&line.value)).min_w_0()).text_color(ink)),
                (false, false) => {
                    let value = match line.hidden() {
                        true => detail,
                        false => ink,
                    };
                    row.child(
                        small(format!("{}: ", written(&line.name)).into())
                            .flex_none()
                            .text_color(detail),
                    )
                    .child(cut(small(written(&line.value)).min_w_0()).text_color(value))
                }
            };
            row.into_any_element()
        })
        .collect();
    if more {
        let count = sent.len();
        let name = format!("Show all {count} lines");
        lines.push(
            div()
                .id(id)
                .tab_index(0)
                .focus_from_keys_only()
                .focus_visible(ring(ink.into()))
                .when(a11y, |more| named_button(more, name.clone()))
                .flex()
                .items_center()
                .gap(px(SENT_GAP))
                .text_color(detail)
                .child(small(name.into()))
                .child(chevron(false, detail))
                .on_click(move |_, window, cx| show_all(window, cx))
                .into_any_element(),
        );
    }
    let label = if refused { "Not sent" } else { "Sent" };
    div()
        .flex()
        .flex_col()
        .gap(px(SENT_GAP))
        .children(said.map(|said| {
            let line = small(said.clone().into()).text_color(ink);
            match a11y {
                true => line
                    .id("sent-said")
                    .role(gpui::accesskit::Role::Label)
                    .aria_label(said)
                    .into_any_element(),
                false => line.into_any_element(),
            }
        }))
        .child(labelled("To", vec![to.into_any_element()]))
        .when(!lines.is_empty(), |part| part.child(labelled(label, lines)))
}

pub fn kept_row(kept: usize) -> (String, bool) {
    let name = match kept {
        0 => "No threads on this computer".to_string(),
        1 => "1 thread on this computer".to_string(),
        kept => format!("{kept} threads on this computer"),
    };
    (name, kept > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "browser: settings profile 2 at 484 210";

    #[test]
    fn a_control_back_after_a_frame_without_it_logs_its_place_again() {
        let mut log = DrawnLog::default();
        log.frame();
        assert!(log.draw("profile 2", NAME.into()));
        log.frame();
        assert!(
            !log.draw("profile 2", NAME.into()),
            "drawn again where it was"
        );
        log.frame();
        log.frame();
        assert!(
            log.lines().is_empty(),
            "a frame without it forgot its place"
        );
        assert!(log.draw("profile 2", NAME.into()), "back where it was");
    }

    #[test]
    fn a_cleared_log_logs_a_control_again_where_it_was() {
        let mut log = DrawnLog::default();
        log.frame();
        assert!(log.draw("profile 2", NAME.into()));
        log.frame();
        assert!(!log.draw("profile 2", NAME.into()));
        log.clear();
        log.frame();
        assert!(
            log.draw("profile 2", NAME.into()),
            "the clear came back with the frame"
        );
    }

    #[test]
    fn the_log_after_a_drew_frame_holds_that_frames_places() {
        let mut log = DrawnLog::default();
        log.frame();
        assert!(
            log.draw("profile 2", NAME.into()),
            "a frame before the window was on screen"
        );
        log.frame();
        log.clear();
        assert!(
            log.draw("profile 2", NAME.into()),
            "logged again after the drew line"
        );
        assert_eq!(log.lines(), [NAME]);
        log.frame();
        assert!(!log.draw("profile 2", NAME.into()), "once a place");
        assert_eq!(log.lines(), [NAME]);
    }

    #[test]
    fn without_frames_a_control_logs_only_where_it_moves() {
        let mut log = DrawnLog::default();
        assert!(log.draw("profile 2", NAME.into()));
        assert!(!log.draw("profile 2", NAME.into()));
        assert!(log.draw("profile 2", "browser: settings profile 2 at 484 260".into()));
        assert_eq!(log.lines(), ["browser: settings profile 2 at 484 260"]);
    }

    #[test]
    fn what_was_sent_shows_in_eight_lines_until_all() {
        assert_eq!(sent_shown(0, false), (0, false));
        assert_eq!(sent_shown(8, false), (8, false));
        assert_eq!(sent_shown(9, false), (7, true));
        assert_eq!(sent_shown(200, false), (7, true));
        assert_eq!(sent_shown(200, true), (200, false));
    }

    struct Named;

    impl Render for Named {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let look = Look::settings(true);
            let a11y = window.is_a11y_active();
            let switch = div()
                .id("switch")
                .child(switch(&look, true, 1., rgb(0x2ea44f)));
            let pop_up = popup(&look, "12 hours", 155., false).id("archive");
            div()
                .child(
                    button(&look, "make-default", "Make Default")
                        .when(a11y, |button| named_button(button, "Make Default")),
                )
                .child(switch.when(a11y, |switch| {
                    named_switch(switch, "Ask before quitting", true)
                }))
                .child(pop_up.when(a11y, |pop_up| {
                    named_popup(pop_up, "Archive Today tabs after", "12 hours")
                }))
        }
    }

    #[gpui::test]
    fn voiceover_reads_the_controls_by_their_rows(cx: &mut gpui::TestAppContext) {
        use gpui::accesskit::{HasPopup, Role, Toggled};
        let (_, cx) = cx.add_window_view(|_, _| Named);
        cx.run_until_parked();
        assert!(cx.a11y_tree().is_none(), "a tree with nothing asking");
        cx.simulate_a11y_activation();
        cx.run_until_parked();
        let tree = cx.a11y_tree().expect("GPUI built a tree");
        let find = |role: Role, label: &str| {
            let found = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == role && node.label() == Some(label));
            found
                .unwrap_or_else(|| panic!("no {role:?} called {label}"))
                .1
                .clone()
        };
        find(Role::Button, "Make Default");
        let switch = find(Role::Switch, "Ask before quitting");
        assert_eq!(switch.toggled(), Some(Toggled::True));
        let pop_up = find(Role::Button, "Archive Today tabs after");
        assert_eq!(pop_up.value(), Some("12 hours"));
        assert_eq!(pop_up.has_popup(), Some(HasPopup::Menu));
    }

    fn contrast(look: &Look, color: Rgba) -> f32 {
        let lum = |c: Rgba| c.r + c.g + c.b;
        (lum(color) - lum(look.surface)).abs()
    }

    #[test]
    fn each_step_stands_further_off_the_group() {
        for dark in [true, false] {
            let look = Look::settings(dark);
            let steps = [
                look.line,
                look.control,
                look.hovered,
                look.pressed,
                look.detail,
                look.ink,
            ];
            assert!(contrast(&look, look.line) <= contrast(&look, look.control));
            for pair in steps[1..].windows(2) {
                assert!(
                    contrast(&look, pair[0]) < contrast(&look, pair[1]),
                    "{dark} {pair:?}"
                );
            }
            assert!(contrast(&look, look.off()) < contrast(&look, look.ink));
        }
    }

    #[test]
    fn the_quiet_text_reads_in_dark_and_light() {
        use crate::palette::contrast;
        use crate::tokens::palette::{LIGHT_STAND_IN, STAND_IN};
        use crate::tokens::settings::{SEARCH_HINT, SEARCH_PLACEHOLDER, SECTION_TEXT};
        use crate::tokens::shell::library::LIBRARY_PLATE;
        for dark in [true, false] {
            let look = Look::settings(dark);
            let (card, base, ground) = match dark {
                true => (rgb(OVERLAY_DARK), rgb(PAPER), rgb(STAND_IN)),
                false => (rgb(DIALOG_LIGHT), rgb(INK), rgb(LIGHT_STAND_IN)),
            };
            let on = |under: Rgba, alpha: f32| (under.blend(base.opacity(alpha)), under);
            let chip = |fill: f32, text: f32| on(look.surface.blend(base.opacity(fill)), text);
            let field = ground.blend(base.opacity(LIBRARY_PLATE));
            let quiet = [
                ("a row's line", (look.detail, look.surface)),
                ("an off feature's name", (look.off(), look.surface)),
                ("the page's sentence", (look.detail, card)),
                ("a heading", (look.heading, card)),
                ("keys that can't change", chip(CHIP_FIXED, CHIP_FIXED_TEXT)),
                ("None", chip(CHIP, CHIP_NONE_TEXT)),
                ("a section", on(ground, SECTION_TEXT)),
                ("Search", on(field, SEARCH_PLACEHOLDER)),
                ("⌘F", on(field, SEARCH_HINT)),
            ];
            for (what, (text, under)) in quiet {
                let ratio = contrast(text, under);
                assert!(ratio >= 4.5, "{what} reads at {ratio:.2}:1, dark {dark}");
            }
        }
    }

    #[test]
    fn dark_is_light_on_dark() {
        let lum = |c: Rgba| c.r + c.g + c.b;
        let (dark, light) = (Look::settings(true), Look::settings(false));
        assert!(lum(dark.ink) > lum(dark.surface) && lum(light.ink) < lum(light.surface));
        assert!(!dark.light() && light.light());
        let on = Look::on(dark.surface, dark.ink, dark.primary);
        assert!(on.edge.is_some());
    }

    #[test]
    fn whats_on_is_the_text_colour_not_the_green() {
        for dark in [true, false] {
            let look = Look::settings(dark);
            assert!(
                contrast(&look, look.on) >= contrast(&look, look.ink) * 0.95,
                "{dark}: on is quieter than a name"
            );
            let knob = crate::palette::contrast(look.knob_on, look.on);
            assert!(knob >= 3., "{dark}: the knob reads at {knob}");
        }
        let settings = Look::settings(true);
        let signal = gpui::rgb(crate::tokens::shell::onboarding::SIGNAL);
        let elsewhere = Look::on(settings.surface, settings.ink, signal);
        assert_eq!(elsewhere.on, signal);
    }

    #[test]
    fn the_main_button_is_the_text_colour_and_its_label_reads() {
        for dark in [true, false] {
            let look = Look::settings(dark);
            assert_eq!(look.primary, look.on, "{dark}");
            let label = crate::palette::contrast(look.on_primary, look.primary);
            assert!(label >= 4.5, "{dark}: the label reads at {label}");
        }
        let settings = Look::settings(true);
        let signal = gpui::rgb(crate::tokens::shell::onboarding::SIGNAL);
        let elsewhere = Look::on(settings.surface, settings.ink, signal);
        assert_eq!(elsewhere.primary, signal);
    }

    #[test]
    fn the_main_button_tells_under_the_pointer_in_both_looks() {
        use crate::palette::{TELLS, TEXT, contrast};
        for dark in [true, false] {
            let look = Look::settings(dark);
            let (hovered, pressed) = (look.primary_hovered, look.primary_pressed);
            assert_eq!(
                (hovered, pressed),
                ink_states(look.primary, look.on_primary),
                "{dark}"
            );
            let (rest, further) = (contrast(hovered, look.primary), contrast(pressed, hovered));
            assert!(rest >= TELLS, "{dark}: under the pointer tells at {rest}");
            assert!(further > 1., "{dark}: pressed is no further at {further}");
            for (name, fill) in [("hovered", hovered), ("pressed", pressed)] {
                let label = contrast(look.on_primary, fill);
                assert!(
                    label >= TEXT,
                    "{dark}: the label on {name} reads at {label}"
                );
            }
        }
        let settings = Look::settings(true);
        let signal = gpui::rgb(crate::tokens::shell::onboarding::SIGNAL);
        let elsewhere = Look::on(settings.surface, settings.ink, signal);
        assert_eq!(
            (elsewhere.primary_hovered, elsewhere.primary_pressed),
            (
                darker(signal, ACCENT_HOVERED),
                darker(signal, ACCENT_PRESSED)
            )
        );
    }

    #[test]
    fn the_kept_row_is_named_by_its_count_and_removes_only_what_there_is() {
        let (none, one, two, many) = (kept_row(0), kept_row(1), kept_row(2), kept_row(12));
        assert!(!none.1, "Remove All… with nothing kept");
        assert!(one.1 && two.1 && many.1);
        assert!(!none.0.contains(|c: char| c.is_ascii_digit()), "{}", none.0);
        assert!(one.0.starts_with("1 thread ") && !one.0.contains("threads"));
        assert!(two.0.starts_with("2 threads ") && many.0.starts_with("12 threads "));
        let (_, place) = one.0.split_once("thread").unwrap();
        for name in [&none.0, &two.0, &many.0] {
            assert!(name.ends_with(place), "{name}");
        }
    }

    struct NotifyRow;

    impl Render for NotifyRow {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            use crate::needs_you::{Notify, WHEN_TO_NOTIFY};
            use crate::tokens::settings::form::SIDEBAR;
            use crate::tokens::settings::{MIN_WIDTH, PAGE_X};
            use crate::tokens::shell::CARD_INSET;
            let look = Look::settings(true);
            let choices = Notify::ALL.map(|notify| SharedString::from(notify.title()));
            let a11y = window.is_a11y_active();
            let track = segmented(&look, "notify", &choices, Some(0), a11y, |_, each| each);
            let page = MIN_WIDTH - SIDEBAR - CARD_INSET - 2. * PAGE_X;
            div().w(px(page)).child(
                frame()
                    .child(text(&look, WHEN_TO_NOTIFY, None))
                    .child(end([track.into_any_element()])),
            )
        }
    }

    #[gpui::test]
    fn every_notify_value_is_whole_at_the_least_width(cx: &mut gpui::TestAppContext) {
        use crate::needs_you::Notify;
        use crate::tokens::settings::form::SIDEBAR;
        use crate::tokens::settings::{MIN_HEIGHT, MIN_WIDTH, PAGE_X};
        use crate::tokens::shell::CARD_INSET;
        use gpui::accesskit::Role;
        let (_, cx) = cx.add_window_view(|_, _| NotifyRow);
        cx.simulate_resize(gpui::size(px(MIN_WIDTH), px(MIN_HEIGHT)));
        cx.simulate_a11y_activation();
        cx.run_until_parked();
        let page = MIN_WIDTH - SIDEBAR - CARD_INSET - 2. * PAGE_X;
        let scale = cx.update(|window, _| f64::from(window.scale_factor()));
        let tree = cx.a11y_tree().expect("GPUI built a tree");
        let segments: Vec<(String, f32, f32)> = (tree.nodes.iter())
            .filter(|(_, node)| node.role() == Role::RadioButton)
            .map(|(_, node)| {
                let at = node.bounds().expect("a segment with no bounds");
                let name = node.label().unwrap_or_default().to_string();
                (
                    name,
                    ((at.x1 - at.x0) / scale) as f32,
                    (at.x1 / scale) as f32,
                )
            })
            .collect();
        let said: Vec<&str> = segments.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(said, Notify::ALL.map(Notify::title));
        for (words, width, right) in &segments {
            let wide = cx.update(|window, _| {
                let run = window.text_style().to_run(words.len());
                let line = window.text_system().shape_line(
                    words.clone().into(),
                    px(SEGMENT_TEXT),
                    &[run],
                    None,
                );
                f32::from(line.width)
            });
            assert!(
                *width + 0.5 >= wide + 2. * SEGMENT_X,
                "{words} needs {wide} and has {width}"
            );
            assert!(
                *right <= page - ROW_X + 0.5,
                "{words} runs past its row, to {right}"
            );
        }
    }
}

#[cfg(test)]
pub mod spoken {
    use gpui::accesskit::{Action, Role};
    use gpui::{InputEvent, VisualTestContext};

    pub type Said = (Role, String, Option<String>);

    fn said(node: &gpui::accesskit::Node) -> Said {
        let name = node.label().unwrap_or_default().to_string();
        (node.role(), name, node.value().map(str::to_string))
    }

    pub fn pressable(cx: &mut VisualTestContext) -> Vec<Said> {
        cx.simulate_a11y_activation();
        cx.run_until_parked();
        let tree = cx.a11y_tree().expect("GPUI built a tree");
        (tree.nodes.iter())
            .filter(|(_, node)| node.supports_action(Action::Click))
            .map(|(_, node)| said(node))
            .collect()
    }

    pub fn stops(cx: &mut VisualTestContext) -> Vec<Said> {
        cx.simulate_a11y_activation();
        cx.update(|window, cx| {
            window.activate_window();
            window.focus_next(cx);
        });
        cx.run_until_parked();
        let mut stops = Vec::new();
        let mut first = None;
        for _ in 0..40 {
            let tree = cx.a11y_tree().expect("GPUI built a tree");
            let Some((id, node)) = (tree.nodes.iter()).find(|(id, _)| *id == tree.focus) else {
                break;
            };
            if first == Some(*id) {
                break;
            }
            first.get_or_insert(*id);
            stops.push(said(node));
            cx.update(|window, cx| window.focus_next(cx));
            cx.run_until_parked();
        }
        stops
    }

    pub fn press(key: &'static str, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes(key);
        let keystroke = gpui::Keystroke::parse(key).unwrap();
        cx.update(|window, cx| {
            window.dispatch_event(gpui::KeyUpEvent { keystroke }.to_platform_input(), cx);
        });
        cx.run_until_parked();
    }

    pub fn unnamed(said: &[Said]) -> Vec<Said> {
        (said.iter())
            .filter(|(role, name, _)| {
                name.is_empty()
                    || matches!(role, Role::Window | Role::GenericContainer | Role::Unknown)
            })
            .cloned()
            .collect()
    }
}

pub fn site_note_row(
    look: &Look,
    note: &'static crate::agents::notes::Note,
    opened: bool,
    a11y: bool,
    logged: Drawn,
    toggle: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Div {
    use crate::agents::notes::{CLOSE, READ};
    let name = note.name;
    let title = if opened { CLOSE } else { READ };
    let id = gpui::ElementId::Name(format!("agent-note-read-{name}").into());
    let read = stop_button(look, id, title, a11y)
        .relative()
        .child(drawn(format!("note {name}"), logged))
        .on_click(toggle);
    let head = frame()
        .child(text(look, name, Some(note.about().into())))
        .child(end([read.into_any_element()]));
    let words = opened.then(|| {
        let lines = note.text().trim_end().lines().map(|line| {
            let ink = match crate::agents::notes::PARTS.contains(&line) {
                true => look.ink,
                false => look.detail,
            };
            div().min_h(px(DETAIL_LINE)).text_color(ink).child(line)
        });
        div()
            .px(px(ROW_X))
            .pb(px(PADDING))
            .text_size(px(SMALL))
            .line_height(px(DETAIL_LINE))
            .children(lines)
    });
    div().child(head).children(words)
}
