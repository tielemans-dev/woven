use std::collections::HashSet;
use std::time::Instant;

use gpui::{AnyElement, App, Context, Window, div, img, prelude::*, px, svg};

use super::{
    Download, DownloadState, FOOTER_HEIGHT, SECONDARY, Shell, library::LIBRARY_BACK_INSET,
};
use crate::tokens::shell::LIBRARY_BUTTON;
use crate::tokens::shell::library::{BIN_RIGHT, BIN_UP};

const FLIGHT: f32 = 1.1;
const FLIGHT_APEX: f32 = 90.;
const FLIGHT_FROM: f32 = 32.;
const FLIGHT_TOP: f32 = 48.;
const FLIGHT_TO: f32 = 10.;

pub(super) struct Flight {
    pub(super) id: u64,
    from: (f32, f32),
    start: Option<Instant>,
}

#[derive(Debug, PartialEq)]
struct Place {
    x: f32,
    y: f32,
    size: f32,
    opacity: f32,
}

impl Shell {
    pub(super) fn fly_new_download(&mut self, downloads: &[Download], cx: &mut Context<Self>) {
        let first = !std::mem::replace(&mut self.downloads_read, true);
        let new = new_download(&self.downloads_seen, first, downloads);
        self.downloads_seen
            .extend(downloads.iter().map(|each| each.id));
        let Some(id) = new else {
            return;
        };
        if !self.flight_shown() {
            self.toast_download(cx);
            return;
        }
        let from = self.flight_launch(cx);
        self.flight = Some(Flight {
            id,
            from,
            start: None,
        });
        if !self.download_icons.contains_key(&id) {
            self.download_icons.insert(id, None);
            self.browser.download_icon(id, cx);
        }
    }

    fn flight_shown(&self) -> bool {
        !self.sidebar_hidden && self.library.is_none() && !self.page_fullscreen
    }

    fn flight_launch(&self, cx: &mut App) -> (f32, f32) {
        let (width, height) = (
            f32::from(self.viewport.width),
            f32::from(self.viewport.height),
        );
        let edge = FLIGHT_FROM / 2.;
        let inside = |at: f32, length: f32| at.clamp(edge, (length - edge).max(edge));
        match self.browser.pointer(cx) {
            Some(at) => (
                inside(f32::from(at.x), width),
                inside(f32::from(at.y), height),
            ),
            None => {
                let middle = self.page_frame(self.viewport).0.center();
                (f32::from(middle.x), f32::from(middle.y))
            }
        }
    }

    fn bin_center(&self) -> (f32, f32) {
        let height = f32::from(self.viewport.height);
        (
            self.column_x() + LIBRARY_BACK_INSET + LIBRARY_BUTTON / 2. + BIN_RIGHT,
            height - FOOTER_HEIGHT / 2. - BIN_UP,
        )
    }

    pub(super) fn download_flying(&self, cx: &App) -> bool {
        let start = self.flight.as_ref().and_then(|flight| flight.start);
        start.is_some_and(|start| (cx.background_executor().now() - start).as_secs_f32() < FLIGHT)
    }

    pub(super) fn download_flight_drawn(
        &self,
        window: &mut Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let flight = self.flight.as_ref()?;
        let t = (cx.background_executor().now() - flight.start?).as_secs_f32();
        let place = flight_place(t, flight.from, self.bin_center())?;
        window.request_animation_frame();
        Some(
            div()
                .absolute()
                .left(px(place.x - place.size / 2.))
                .top(px(place.y - place.size / 2.))
                .size(px(place.size))
                .opacity(place.opacity)
                .child(self.file_icon(flight.id))
                .into_any_element(),
        )
    }

    fn file_icon(&self, id: u64) -> AnyElement {
        match self.download_icons.get(&id).cloned().flatten() {
            Some(icon) => img(icon).size_full().into_any_element(),
            None => svg()
                .path("icons/file.svg")
                .size_full()
                .text_color(self.palette.text(SECONDARY))
                .into_any_element(),
        }
    }
}

fn new_download(seen: &HashSet<u64>, first: bool, downloads: &[Download]) -> Option<u64> {
    if first {
        return None;
    }
    let new = |each: &&Download| each.state == DownloadState::Running && !seen.contains(&each.id);
    downloads.iter().find(new).map(|each| each.id)
}

fn flight_place(t: f32, from: (f32, f32), to: (f32, f32)) -> Option<Place> {
    if t >= FLIGHT {
        return None;
    }
    let s = (t / FLIGHT).max(0.);
    let rise = (to.1 - from.1).max(-FLIGHT_APEX);
    let root = (4. * FLIGHT_APEX).sqrt();
    let u = (root + (root * root + 4. * rise).sqrt()) / 2.;
    let (a, b) = (u * u, root * u);
    let top = (root / (2. * u)).min(1.);
    let size = match s <= top {
        true => FLIGHT_FROM + (FLIGHT_TOP - FLIGHT_FROM) * s / top,
        false => FLIGHT_TOP + (FLIGHT_TO - FLIGHT_TOP) * (s - top) / (1. - top),
    };
    Some(Place {
        x: from.0 + (to.0 - from.0) * s,
        y: from.1 + a * s * s - b * s + (to.1 - from.1 - rise) * s,
        size,
        opacity: (s / top).min(1.),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{FLIGHT, FLIGHT_APEX, Place, flight_place, new_download};
    use crate::shell::{Download, DownloadState};

    fn path(from: (f32, f32), to: (f32, f32)) -> Vec<Place> {
        (0..110)
            .map(|step| flight_place(step as f32 / 100., from, to).unwrap())
            .collect()
    }

    fn download(id: u64, state: DownloadState) -> Download {
        Download {
            id,
            name: "file.zip".into(),
            url: "https://example.com/file.zip".into(),
            path: "/Users/someone/Downloads/file.zip".into(),
            received: 0,
            total: 0,
            state,
            open_when_done: false,
            held: false,
            started: 0.,
            profile: 0,
            private: false,
            removed: false,
        }
    }

    #[test]
    fn only_a_new_running_download_flies() {
        use DownloadState::{Done, Paused, Running};
        let none = HashSet::new();
        assert_eq!(new_download(&none, true, &[download(1, Running)]), None);
        assert_eq!(new_download(&none, false, &[download(1, Running)]), Some(1));
        let seen = HashSet::from([1, 2]);
        let report = [download(2, Running), download(1, Done)];
        assert_eq!(new_download(&seen, false, &report), None);
        assert_eq!(
            new_download(&seen, false, &[download(3, Done), download(2, Paused)]),
            None
        );
        let report = [
            download(5, Running),
            download(4, Running),
            download(2, Running),
        ];
        assert_eq!(new_download(&seen, false, &report), Some(5));
    }

    #[test]
    fn the_icon_arcs_from_the_pointer_into_the_bin() {
        let (from, to) = ((640., 250.), (33., 763.));
        let start = flight_place(0., from, to).unwrap();
        assert_eq!(
            (start.x, start.y, start.size, start.opacity),
            (640., 250., 32., 0.)
        );
        let places = path(from, to);
        let apex = places.iter().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        assert!((apex.y - (250. - FLIGHT_APEX)).abs() < 0.5, "{apex:?}");
        assert!(
            (apex.size - 48.).abs() < 1.5 && apex.opacity > 0.95,
            "{apex:?}"
        );
        for pair in places.windows(2) {
            assert!(
                (pair[0].x - pair[1].x - (640. - 33.) / 110.).abs() < 0.01,
                "steady across"
            );
        }
        let landing = flight_place(FLIGHT - 1e-4, from, to).unwrap();
        assert!(
            (landing.x - 33.).abs() < 0.5 && (landing.y - 763.).abs() < 0.5,
            "{landing:?}"
        );
        assert!((landing.size - 10.).abs() < 0.1 && landing.opacity == 1.);
        assert_eq!(flight_place(FLIGHT, from, to), None);
    }

    #[test]
    fn the_icon_lands_from_under_the_bin_too() {
        let (from, to) = ((300., 790.), (33., 763.));
        let apex = path(from, to)
            .iter()
            .map(|place| place.y)
            .fold(f32::MAX, f32::min);
        assert!((apex - 700.).abs() < 0.5, "{apex}");
        let landing = flight_place(FLIGHT - 1e-4, from, to).unwrap();
        assert!(
            (landing.x - 33.).abs() < 0.5 && (landing.y - 763.).abs() < 0.5,
            "{landing:?}"
        );
    }
}
