use std::time::{Duration, Instant};

use crate::layout::{Pt, Rect};
use crate::tokens::motion;

pub const EDGE_BAND: f32 = 96.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Hidden,
    Pending(Side, Duration),
    Shown(Side),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitDrag {
    pub tab: u64,
    sheet: Rect,
    viewport_width: f32,
    band: Option<(Side, Instant)>,
    zone: Zone,
}

impl SplitDrag {
    pub fn start(tab: u64, sheet: Rect, viewport_width: f32) -> Self {
        Self {
            tab,
            sheet,
            viewport_width,
            band: None,
            zone: Zone::Hidden,
        }
    }

    pub fn zone(&self) -> Zone {
        self.zone
    }

    fn band_at(&self, point: Pt) -> Option<Side> {
        if self.sheet.contains(point)
            || point.x < self.sheet.right()
            || point.x > self.viewport_width
            || point.y < 0.
            || point.y > self.sheet.bottom()
        {
            return None;
        }
        let left_band = self.sheet.right()..=self.sheet.right() + EDGE_BAND;
        match point.x {
            x if x >= self.viewport_width - EDGE_BAND => Some(Side::Right),
            x if left_band.contains(&x) => Some(Side::Left),
            _ if point.y < EDGE_BAND => Some(Side::Top),
            _ if point.y >= self.sheet.bottom() - EDGE_BAND => Some(Side::Bottom),
            _ => None,
        }
    }

    pub fn moved(&mut self, point: Pt, now: Instant) -> Zone {
        let side = self.band_at(point);
        self.zone = match (side, self.band) {
            (None, _) => {
                self.band = None;
                Zone::Hidden
            }
            (Some(side), Some((was, since))) if was == side => {
                let dwelt = now.duration_since(since);
                match dwelt >= motion::SPLIT_DWELL {
                    true => Zone::Shown(side),
                    false => Zone::Pending(side, motion::SPLIT_DWELL - dwelt),
                }
            }
            (Some(side), _) => {
                self.band = Some((side, now));
                Zone::Pending(side, motion::SPLIT_DWELL)
            }
        };
        self.zone
    }

    pub fn dwell_elapsed(&mut self, now: Instant) -> Zone {
        if let (Zone::Pending(..), Some((side, since))) = (self.zone, self.band)
            && now.duration_since(since) >= motion::SPLIT_DWELL
        {
            self.zone = Zone::Shown(side);
        }
        self.zone
    }

    pub fn drop(self) -> Option<(u64, Side)> {
        match self.zone {
            Zone::Shown(side) => Some((self.tab, side)),
            Zone::Hidden | Zone::Pending(..) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Rect {
        Rect {
            x: 8.,
            y: 8.,
            width: 284.,
            height: 800.,
        }
    }

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn only_dropping_inside_the_window_can_add_a_stacked_pane() {
        for (pt, side) in [
            (Pt::new(700., 54.), Some(Side::Top)),
            (Pt::new(700., 786.), Some(Side::Bottom)),
            (Pt::new(700., 899.), None),
            (Pt::new(1499., 788.), None),
        ] {
            let mut drag = SplitDrag::start(8, sheet(), 1400.);
            let start = Instant::now();
            drag.moved(pt, start);
            drag.dwell_elapsed(start + motion::SPLIT_DWELL);
            assert_eq!(drag.drop().map(|(_, edge)| edge), side);
        }
    }

    #[test]
    fn reordering_inside_the_sheet_never_shows_a_drop_zone() {
        let start = Instant::now();
        let mut drag = SplitDrag::start(4, sheet(), 1400.);
        for step in 0..40u64 {
            let point = Pt::new(20. + step as f32 * 6., 100. + step as f32 * 15.);
            assert_eq!(drag.moved(point, start + ms(step * 30)), Zone::Hidden);
        }
        assert_eq!(drag.drop(), None);
    }

    #[test]
    fn a_zone_waits_out_the_dwell_past_the_sheets_edge() {
        let start = Instant::now();
        let mut drag = SplitDrag::start(4, sheet(), 1400.);
        let edge = Pt::new(sheet().right() + 20., 300.);
        assert_eq!(
            drag.moved(edge, start),
            Zone::Pending(Side::Left, motion::SPLIT_DWELL)
        );
        assert_eq!(
            drag.moved(edge, start + ms(60)),
            Zone::Pending(Side::Left, ms(60))
        );
        assert_eq!(
            drag.drop(),
            None,
            "a quick pass over the edge drops nothing"
        );
        assert_eq!(
            drag.moved(edge, start + motion::SPLIT_DWELL + ms(1)),
            Zone::Shown(Side::Left)
        );
        assert_eq!(drag.drop(), Some((4, Side::Left)));
    }

    #[test]
    fn the_far_edge_splits_right_and_the_middle_of_the_page_shows_nothing() {
        let start = Instant::now();
        let mut drag = SplitDrag::start(4, sheet(), 1400.);
        assert_eq!(drag.moved(Pt::new(700., 300.), start), Zone::Hidden);
        drag.moved(Pt::new(1390., 300.), start + ms(10));
        assert_eq!(
            drag.dwell_elapsed(start + ms(10) + motion::SPLIT_DWELL),
            Zone::Shown(Side::Right)
        );
    }

    #[test]
    fn crossing_to_another_band_restarts_the_dwell_and_going_back_hides_it() {
        let start = Instant::now();
        let mut drag = SplitDrag::start(4, sheet(), 1400.);
        drag.moved(Pt::new(sheet().right() + 10., 300.), start);
        assert_eq!(
            drag.moved(Pt::new(1395., 300.), start + ms(200)),
            Zone::Pending(Side::Right, motion::SPLIT_DWELL)
        );
        drag.moved(Pt::new(1395., 300.), start + ms(400));
        assert_eq!(drag.zone(), Zone::Shown(Side::Right));
        assert_eq!(
            drag.moved(Pt::new(100., 300.), start + ms(500)),
            Zone::Hidden
        );
        assert_eq!(drag.drop(), None, "back in the sheet is a way out");
    }
}
