pub const COLLAPSED: f32 = 48.;
pub const EXPANDED: f32 = 260.;
pub const MIN_EXPANDED: f32 = 220.;
pub const MAX_EXPANDED: f32 = 360.;
pub const SNAP: f32 = 140.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Collapsed,
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailFrame {
    pub width: f32,
    pub animation_width: Option<f32>,
}

impl RailFrame {
    pub fn at_rest(width: f32) -> Self {
        Self {
            width,
            animation_width: None,
        }
    }

    pub fn window_width(self) -> f32 {
        match cfg!(target_os = "macos") {
            true => self.animation_width.unwrap_or(self.width),
            false => self.width,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chrome {
    expanded: bool,
    saved: f32,
    dragging: Option<f32>,
}

impl Default for Chrome {
    fn default() -> Self {
        Self::new()
    }
}

pub fn snap(width: f32) -> Option<f32> {
    (width >= SNAP).then(|| width.clamp(MIN_EXPANDED, MAX_EXPANDED).round())
}

pub fn progress(width: f32, expanded: f32) -> f32 {
    let span = (expanded - COLLAPSED).max(1.);
    ((width - COLLAPSED) / span).clamp(0., 1.)
}

impl Chrome {
    pub fn new() -> Self {
        Self {
            expanded: false,
            saved: EXPANDED,
            dragging: None,
        }
    }

    pub fn mode(&self) -> Mode {
        match self.expanded {
            true => Mode::Expanded,
            false => Mode::Collapsed,
        }
    }

    pub fn expanded(&self) -> bool {
        self.expanded
    }

    pub fn saved(&self) -> f32 {
        self.saved
    }

    pub fn dragging(&self) -> bool {
        self.dragging.is_some()
    }

    pub fn width(&self) -> f32 {
        self.dragging.unwrap_or(match self.expanded {
            true => self.saved,
            false => COLLAPSED,
        })
    }

    pub fn set_saved(&mut self, width: f32) {
        self.saved = width.clamp(MIN_EXPANDED, MAX_EXPANDED).round();
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded;
        self.dragging = None;
    }

    pub fn toggle(&mut self) {
        self.set_expanded(!self.expanded);
    }

    pub fn drag(&mut self, width: f32) {
        self.dragging = Some(width.clamp(COLLAPSED, MAX_EXPANDED));
    }

    pub fn release(&mut self) -> Option<f32> {
        let width = self.dragging.take()?;
        match snap(width) {
            Some(kept) => {
                self.expanded = true;
                self.saved = kept;
                Some(kept)
            }
            None => {
                self.expanded = false;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rail_rests_collapsed_at_48_and_never_hides() {
        let chrome = Chrome::new();
        assert_eq!(chrome.mode(), Mode::Collapsed);
        assert_eq!(chrome.width(), COLLAPSED);
        assert!(chrome.width() > 0.);
    }

    #[test]
    fn toggling_widens_to_the_saved_width_and_back() {
        let mut chrome = Chrome::new();
        chrome.toggle();
        assert_eq!((chrome.mode(), chrome.width()), (Mode::Expanded, EXPANDED));
        chrome.set_saved(300.);
        assert_eq!(chrome.width(), 300.);
        chrome.toggle();
        assert_eq!(
            (chrome.mode(), chrome.width()),
            (Mode::Collapsed, COLLAPSED)
        );
        chrome.toggle();
        assert_eq!(chrome.width(), 300., "the expanded width is remembered");
    }

    #[test]
    fn a_released_drag_snaps_to_collapsed_or_a_clamped_expanded_width() {
        assert_eq!(snap(60.), None);
        assert_eq!(snap(139.9), None);
        assert_eq!(snap(140.), Some(MIN_EXPANDED));
        assert_eq!(snap(250.4), Some(250.));
        assert_eq!(snap(900.), Some(MAX_EXPANDED));
        let mut chrome = Chrome::new();
        chrome.drag(200.);
        assert!(chrome.dragging());
        assert_eq!(chrome.width(), 200., "the column follows the pointer live");
        assert_eq!(chrome.release(), Some(MIN_EXPANDED));
        assert_eq!(
            (chrome.mode(), chrome.width()),
            (Mode::Expanded, MIN_EXPANDED)
        );
        chrome.drag(120.);
        assert_eq!(chrome.release(), None);
        assert_eq!(
            (chrome.mode(), chrome.width()),
            (Mode::Collapsed, COLLAPSED)
        );
        assert_eq!(
            chrome.saved(),
            MIN_EXPANDED,
            "folding keeps the saved width"
        );
        chrome.drag(5000.);
        assert_eq!(chrome.width(), MAX_EXPANDED);
        assert_eq!(chrome.release(), Some(MAX_EXPANDED));
        assert_eq!(
            chrome.release(),
            None,
            "a release with no drag does nothing"
        );
    }

    #[test]
    fn progress_runs_from_the_collapsed_column_to_the_expanded_width() {
        assert_eq!(progress(COLLAPSED, EXPANDED), 0.);
        assert_eq!(progress(EXPANDED, EXPANDED), 1.);
        assert_eq!(progress(154., EXPANDED), 0.5);
        assert_eq!(
            progress(340., EXPANDED),
            1.,
            "a wider drag stays fully open"
        );
        assert_eq!(progress(10., EXPANDED), 0.);
    }
}
