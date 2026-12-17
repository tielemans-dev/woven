use std::time::{Duration, Instant};

use woven_primitives::foundation::settling::Settling;

use crate::capsule::SpaceStep;
use crate::layout::{Pt, Rect};

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

pub fn label_alpha(t: f32) -> f32 {
    ((t - 0.25) / 0.45).clamp(0., 1.)
}

pub fn rest_alpha(t: f32) -> f32 {
    (1. - t * 3.).clamp(0., 1.)
}

pub fn wide(t: f32) -> bool {
    t >= 0.5
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

pub const OS: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(target_os = "windows") {
    Os::Windows
} else {
    Os::Linux
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButton {
    Close,
    Minimize,
    Zoom,
}

impl WindowButton {
    pub fn order(os: Os) -> [WindowButton; 3] {
        match os {
            Os::Mac => [Self::Close, Self::Minimize, Self::Zoom],
            Os::Windows | Os::Linux => [Self::Minimize, Self::Zoom, Self::Close],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Close => "Close Window",
            Self::Minimize => "Minimize",
            Self::Zoom => "Zoom",
        }
    }
}

pub fn head(os: Os, buttons: bool) -> f32 {
    match (os, buttons) {
        (_, false) => 10.,
        (Os::Mac, true) => 46.,
        (Os::Windows, true) => 40.,
        (Os::Linux, true) => 44.,
    }
}

pub const TOGGLE: f32 = 28.;
pub const TOGGLE_X: f32 = 10.;
pub const HEADER_X: f32 = 9.;
pub const ROW_X: f32 = 7.;
pub const ROW_GAP: f32 = 2.;
pub const FOOT_PAD: f32 = 10.;
pub const UTIL_W: f32 = 28.;
pub const UTIL_H: f32 = 28.;
pub const UTIL_PITCH: f32 = 30.;
pub const SCRUB_W: f32 = 64.;
pub const GRIP: f32 = 6.;
pub const POP_X: f32 = 56.;
pub const POP_W: f32 = 252.;

pub fn space_block(t: f32) -> f32 {
    lerp(50., 14., t)
}

pub fn row_width(width: f32) -> f32 {
    (width - 2. * ROW_X).max(0.)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SpaceSwipe {
    start: Instant,
    x: f32,
    y: f32,
    across: Option<bool>,
}

impl SpaceSwipe {
    pub fn new(now: Instant) -> Self {
        Self {
            start: now,
            x: 0.,
            y: 0.,
            across: None,
        }
    }

    pub fn moved(&mut self, x: f32, y: f32) {
        self.x += x;
        self.y += y;
        if self.across.is_none() && self.x.abs().max(self.y.abs()) >= 8. {
            self.across = Some(self.x.abs() > self.y.abs() * 1.25);
        }
    }

    pub fn distance(self) -> Option<f32> {
        (self.across == Some(true)).then_some(self.x)
    }

    pub fn release(self, now: Instant) -> Option<SpaceStep> {
        let flick = now.duration_since(self.start) <= Duration::from_millis(120);
        let threshold = if flick { 40. } else { 112. };
        if self.across != Some(true) || self.x.abs() < threshold {
            return None;
        }
        Some(if self.x < 0. {
            SpaceStep::Next
        } else {
            SpaceStep::Previous
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

const TRIAD: [(f32, f32); 3] = [(13., 14.), (25., 14.), (19., 24.4)];
const ROW_LIGHTS: [(f32, f32); 3] = [(14., 14.), (34., 14.), (54., 14.)];
pub const TRIAD_LIGHT: f32 = 10.;
pub const LIGHT: f32 = 12.;
pub const LIGHT_RED: u32 = 0xFF5F57FF;
pub const LIGHT_YELLOW: u32 = 0xFEBC2EFF;
pub const LIGHT_GREEN: u32 = 0x28C840FF;
pub const WINDOWS_RED: u32 = 0xC42B1CFF;

pub fn lights(t: f32) -> [Light; 3] {
    std::array::from_fn(|at| Light {
        x: lerp(TRIAD[at].0, ROW_LIGHTS[at].0, t),
        y: lerp(TRIAD[at].1, ROW_LIGHTS[at].1, t),
        size: lerp(TRIAD_LIGHT, LIGHT, t),
    })
}

pub fn seed(os: Os) -> Rect {
    match os {
        Os::Mac => Rect {
            x: 13.,
            y: 14.,
            width: 22.,
            height: 21.,
        },
        Os::Windows => Rect {
            x: 8.,
            y: 8.,
            width: 32.,
            height: 16.,
        },
        Os::Linux => Rect {
            x: 8.,
            y: 16.,
            width: 32.,
            height: 16.,
        },
    }
}

pub fn bloom(os: Os) -> Rect {
    match os {
        Os::Mac => Rect {
            x: 10.,
            y: 9.,
            width: 76.,
            height: 30.,
        },
        Os::Windows => Rect {
            x: 0.,
            y: 0.,
            width: 114.,
            height: 32.,
        },
        Os::Linux => Rect {
            x: 8.,
            y: 9.,
            width: 96.,
            height: 30.,
        },
    }
}

pub const ARMING: Duration = Duration::from_millis(120);

#[derive(Clone, Debug)]
pub struct Bloom {
    settling: Settling,
}

impl Bloom {
    pub fn open(now: Instant) -> Self {
        let mut settling = Settling::new(ARMING);
        settling.start_at(now);
        Self { settling }
    }

    pub fn armed(&self, now: Instant) -> bool {
        self.settling.settled_at(now)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub x: f32,
    pub solo_x: f32,
    pub cell: f32,
    pub height: f32,
    pub gap: f32,
    pub icon: f32,
    pub columns: usize,
}

pub const QUADRANT: f32 = 22.;

pub fn grid(width: f32, t: f32) -> Grid {
    let columns = if wide(t) { 3 } else { 2 };
    let x = lerp(2., 9., t);
    let gap = lerp(0., 5., t);
    Grid {
        x,
        solo_x: lerp(13., 9., t),
        cell: ((width - 2. * x + gap) / columns as f32 - gap).max(0.),
        height: lerp(QUADRANT, 38., t),
        gap,
        icon: lerp(16., 18., t),
        columns,
    }
}

impl Grid {
    pub fn total(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns) as f32;
        (rows * self.height + (rows - 1.).max(0.) * self.gap).max(0.)
    }

    pub fn cell_rect(&self, at: usize) -> Rect {
        self.cell_rect_in(at, self.columns)
    }

    pub fn cell_rect_in(&self, at: usize, count: usize) -> Rect {
        let (row, col) = ((at / self.columns) as f32, (at % self.columns) as f32);
        let base = if count == 1 { self.solo_x } else { self.x };
        Rect {
            x: base + col * (self.cell + self.gap),
            y: row * (self.height + self.gap),
            width: self.cell,
            height: self.height,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Util {
    Downloads,
    History,
    Settings,
}

impl Util {
    pub const ALL: [Util; 3] = [Util::Downloads, Util::History, Util::Settings];

    pub fn id(self) -> &'static str {
        match self {
            Util::Downloads => "woven-foot-downloads",
            Util::History => "woven-foot-history",
            Util::Settings => "woven-foot-settings",
        }
    }
}

pub fn utilities(t: f32) -> f32 {
    lerp(2. * UTIL_PITCH + UTIL_H, UTIL_H, t)
}

pub fn utility(util: Util, width: f32, t: f32) -> Pt {
    let (stack, open_x) = match util {
        Util::Settings => (0., TOGGLE_X),
        Util::History => (1., width - TOGGLE_X - 60.),
        Util::Downloads => (2., width - TOGGLE_X - 28.),
    };
    let above = lerp(stack * UTIL_PITCH, 0., t);
    Pt::new(lerp(TOGGLE_X, open_x, t), utilities(t) - UTIL_H - above)
}

pub fn utility_rect(util: Util, width: f32, height: f32, t: f32) -> Rect {
    let block = height - FOOT_PAD - utilities(t);
    let at = utility(util, width, t);
    Rect {
        x: at.x,
        y: block + at.y,
        width: UTIL_W,
        height: UTIL_H,
    }
}

pub fn popover(icon: Rect, height: f32) -> Rect {
    Rect {
        x: POP_X,
        y: icon.bottom() - height,
        width: POP_W,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::COLLAPSED;
    use crate::chrome::EXPANDED;

    #[test]
    fn the_triad_arcs_into_the_horizontal_row_of_lights() {
        let rest = lights(0.);
        assert_eq!(
            rest.map(|light| (light.x, light.y, light.size)),
            [(13., 14., 10.), (25., 14., 10.), (19., 24.4, 10.)]
        );
        let open = lights(1.);
        assert_eq!(
            open.map(|light| (light.x, light.y, light.size)),
            [(14., 14., 12.), (34., 14., 12.), (54., 14., 12.)]
        );
        let mid = lights(0.5);
        assert!(
            mid[2].y < 24.4 && mid[2].y > 14.,
            "the green light glides, never jumps"
        );
        let seed = seed(Os::Mac);
        for light in rest {
            assert!(seed.holds(Rect {
                x: light.x,
                y: light.y,
                width: light.size,
                height: light.size
            }));
        }
    }

    #[test]
    fn labels_wait_for_room_and_collapsed_marks_leave_fast() {
        assert_eq!(label_alpha(0.), 0.);
        assert_eq!(label_alpha(0.25), 0.);
        assert!(label_alpha(0.5) > 0.);
        assert_eq!(label_alpha(1.), 1.);
        assert_eq!(rest_alpha(0.), 1.);
        assert_eq!(rest_alpha(0.34), 0.);
        assert!(!wide(0.49) && wide(0.5));
    }

    #[test]
    fn favorites_fit_two_in_the_narrow_rail_and_three_in_the_wide_rail() {
        let rest = grid(COLLAPSED, 0.);
        let cells: Vec<Rect> = (0..4).map(|at| rest.cell_rect(at)).collect();
        assert_eq!(
            cells[0],
            Rect {
                x: 2.,
                y: 0.,
                width: 22.,
                height: 22.
            }
        );
        assert_eq!(
            cells[3],
            Rect {
                x: 24.,
                y: 22.,
                width: 22.,
                height: 22.
            }
        );
        assert!(cells.iter().all(|cell| cell.right() <= COLLAPSED));
        assert_eq!((rest.icon, rest.total(4), rest.total(5)), (16., 44., 66.));
        let open = grid(EXPANDED, 1.);
        assert!((open.cell_rect(2).right() - (EXPANDED - 9.)).abs() < 0.01);
        assert_eq!((open.icon, open.height, open.total(4)), (18., 38., 81.));
        assert_eq!(open.cell_rect(3).x, open.x);
        assert_eq!(open.cell_rect(6).bottom(), open.total(7));
        assert_eq!(rest.total(0), 0.);
        assert_eq!(
            rest.cell_rect_in(0, 1).x,
            13.,
            "one favorite centers in 48 px"
        );
        assert_eq!(open.cell_rect_in(0, 1).x, 9.);
    }

    #[test]
    fn the_utilities_unfold_around_settings_into_one_footer_row() {
        let at = |util, t| utility_rect(util, EXPANDED, 900., t);
        let rest: Vec<f32> = Util::ALL.iter().map(|&util| at(util, 0.).y).collect();
        assert_eq!(rest, [802., 832., 862.], "stacked top to bottom");
        assert!(Util::ALL.iter().all(|&util| at(util, 0.).x == TOGGLE_X));
        for t in [0., 0.5, 1.] {
            assert_eq!(at(Util::Settings, t).x, TOGGLE_X, "settings stays anchored");
            assert_eq!(at(Util::Settings, t).bottom(), 900. - FOOT_PAD);
        }
        let open: Vec<(f32, f32)> = (Util::ALL.iter())
            .map(|&util| (at(util, 1.).x, at(util, 1.).y))
            .collect();
        assert_eq!(open, [(222., 862.), (190., 862.), (10., 862.)]);
    }

    #[test]
    fn the_collapsed_popover_sits_beside_its_icon_past_the_hairline() {
        let icon = utility_rect(Util::Downloads, COLLAPSED, 900., 0.);
        let pop = popover(icon, 140.);
        assert_eq!((pop.x, pop.width, pop.bottom()), (56., 252., icon.bottom()));
        assert!(pop.x > COLLAPSED);
    }

    #[test]
    fn rows_are_34_px_squares_collapsed_and_stretch_with_the_column() {
        assert_eq!(row_width(COLLAPSED), 34.);
        assert_eq!(row_width(EXPANDED), 246.);
        assert_eq!(head(Os::Mac, true), 46.);
        assert_eq!(
            head(Os::Linux, false),
            10.,
            "a tiling window manager keeps no room"
        );
        assert_eq!(space_block(0.) - space_block(1.), 36.);
    }

    #[test]
    fn a_bloom_arms_its_buttons_only_after_the_settling_window() {
        let now = Instant::now();
        let bloom = Bloom::open(now);
        assert!(!bloom.armed(now));
        assert!(!bloom.armed(now + ARMING - Duration::from_millis(1)));
        assert!(bloom.armed(now + ARMING));
        assert_eq!(
            WindowButton::order(Os::Windows),
            [
                WindowButton::Minimize,
                WindowButton::Zoom,
                WindowButton::Close
            ]
        );
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            assert!(
                super::bloom(os).holds(seed(os)),
                "every OS bloom covers its seed: {os:?}"
            );
        }
    }
}
