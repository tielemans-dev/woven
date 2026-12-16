use super::*;

pub(super) struct Grid {
    pub frames: Vec<Bounds<Pixels>>,
    pub gaps: Vec<Divider>,
}

#[derive(Clone, Copy)]
pub(super) struct Divider {
    pub start: usize,
    pub middle: usize,
    pub end: usize,
    pub area: Bounds<Pixels>,
    pub bar: Bounds<Pixels>,
    pub stacked: bool,
}

impl Divider {
    pub fn edge(&self) -> f32 {
        if self.stacked {
            self.bar.bottom()
        } else {
            self.bar.right()
        }
        .into()
    }
    pub fn resize(&self, shares: &[f64], target: f32) -> Option<Vec<f64>> {
        let start = f32::from(if self.stacked {
            self.area.top()
        } else {
            self.area.left()
        });
        let length = f32::from(if self.stacked {
            self.area.size.height
        } else {
            self.area.size.width
        });
        let span = length + SPLIT_GAP;
        let least = (length * 0.1).clamp(PANE_LEAST.0, PANE_LEAST.1).round() + SPLIT_GAP;
        if span < 2. * least {
            return None;
        }
        let mut edge = (target - start).round().clamp(least, span - least);
        let half = (span / 2.).round();
        if (edge - half).abs() < PANE_SNAP {
            edge = half;
        }
        if edge + start == self.edge() {
            return None;
        }
        let mut next = shares.to_vec();
        let ratio = f64::from(edge) / f64::from(span);
        let first = shares[self.start..self.middle].iter().sum::<f64>();
        let second = shares[self.middle..self.end].iter().sum::<f64>();
        if first <= 0. || second <= 0. {
            return None;
        }
        let total = first + second;
        for share in &mut next[self.start..self.middle] {
            *share *= ratio * total / first;
        }
        for share in &mut next[self.middle..self.end] {
            *share *= (1. - ratio) * total / second;
        }
        Some(next)
    }
}

impl Grid {
    pub fn new(layout: &str, frame: Bounds<Pixels>, shares: &[f64]) -> Option<Self> {
        let count = shares.len();
        if !(2..=MAX_PANES).contains(&count)
            || layout.len() != count * 2 - 1
            || shares.iter().any(|s| !s.is_finite() || *s <= 0.)
        {
            return None;
        }
        let mut g = Self {
            frames: Vec::with_capacity(count),
            gaps: Vec::with_capacity(count - 1),
        };
        g.place(layout.as_bytes(), frame, shares, 0)?;
        g.gaps.sort_unstable_by_key(|bar| bar.middle);
        Some(g)
    }

    fn place(
        &mut self,
        layout: &[u8],
        area: Bounds<Pixels>,
        shares: &[f64],
        start: usize,
    ) -> Option<()> {
        if layout == b"." && shares.len() == 1 {
            self.frames.push(area);
            return Some(());
        }
        let (&axis, rest) = layout.split_first()?;
        let stacked = match axis {
            b'H' => false,
            b'V' => true,
            _ => return None,
        };
        let mut waiting = 1;
        let at = rest.iter().position(|&b| {
            waiting += if b == b'.' { -1 } else { 1 };
            waiting == 0
        })? + 1;
        let count = at.div_ceil(2);
        if count >= shares.len() {
            return None;
        }
        let (before, after) = shares.split_at(count);
        let ratio = before.iter().sum::<f64>() / shares.iter().sum::<f64>();
        let length = f32::from(if stacked {
            area.size.height
        } else {
            area.size.width
        })
        .max(0.);
        let edge = ((f64::from(length + SPLIT_GAP) * ratio).round() as f32).clamp(0., length);
        let mut first = area;
        let mut second = area;
        let extent = px((edge - SPLIT_GAP).max(0.));
        let bar = if stacked {
            first.size.height = extent;
            second.origin.y += px(edge);
            second.size.height -= px(edge);
            Bounds::from_corners(first.bottom_left(), second.top_right())
        } else {
            first.size.width = extent;
            second.origin.x += px(edge);
            second.size.width -= px(edge);
            Bounds::from_corners(first.top_right(), second.bottom_left())
        };
        let middle = start + count;
        self.gaps.push(Divider {
            start,
            middle,
            end: start + shares.len(),
            area,
            bar,
            stacked,
        });
        self.place(&rest[..at], first, before, start)?;
        self.place(&rest[at..], second, after, middle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame() -> Bounds<Pixels> {
        Bounds::new(point(px(20.), px(33.)), size(px(990.), px(690.)))
    }
    #[test]
    fn nested_dividers_move_only_their_own_branch() {
        let weights = [0.3, 0.3, 0.2, 0.2];
        let g = Grid::new("HV..V..", frame(), &weights).unwrap();
        assert_eq!(g.frames[0].size.width, px(590.));
        assert_eq!(g.frames[1].top(), px(383.));
        assert_eq!(g.frames[2].left(), px(620.));
        assert_eq!(g.frames[3].size.height, px(340.));
        assert_eq!(g.gaps[1].bar.size.height, px(690.));
        assert_eq!(g.gaps[2].bar.size.width, px(390.));
        let changed = g.gaps[2].resize(&weights, 310.).unwrap();
        let after = Grid::new("HV..V..", frame(), &changed).unwrap();
        assert_eq!(g.frames[..2], after.frames[..2]);
        assert_eq!(after.frames[3].top(), px(310.));
        let changed = after.gaps[1].resize(&changed, 390.).unwrap();
        let last = Grid::new("HV..V..", frame(), &changed).unwrap();
        assert_eq!(last.frames[3].top(), px(310.));
        assert_eq!(last.frames[2].left(), px(390.));
        assert_eq!(last.frames[2].bottom(), px(300.));
        assert_eq!(last.frames[1].top(), px(383.));
    }
    #[test]
    fn invalid_or_outdated_splits_fall_back_to_straight_panes() {
        for value in ["H.V...", "V..", "...VV", "H.V.V", "H.X..", ""] {
            assert!(Grid::new(value, frame(), &[0.4, 0.3, 0.3]).is_none());
        }
        assert!(Grid::new("H.V..", frame(), &[0.4, 0.3, 0.3]).is_some());
        assert!(Grid::new("H.V..", frame(), &[0.4, 0., 0.3]).is_none());
    }
}
