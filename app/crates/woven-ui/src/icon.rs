use gpui::{IntoElement, PathBuilder, Styled, canvas, point, px, rgba};

pub const GRID: f32 = 16.;
pub const STROKE: f32 = 1.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Line([f32; 2], [f32; 2]),
    Poly(&'static [[f32; 2]], bool),
    Ring([f32; 2], f32),
    Dot([f32; 2], f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Search,
    Ask,
    Tune,
    Shield,
    Lock,
    Globe,
    Download,
    History,
    Settings,
    Mic,
    MicOff,
    Camera,
    Zoom,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Compose,
    Reload,
    ArrowUp,
    ArrowDown,
    Close,
    Expand,
    Split,
    Sidebar,
    Copy,
    Pin,
    Bookmark,
    Folder,
    Play,
    Pause,
    Previous,
    Next,
    PictureInPicture,
    Volume,
    VolumeOff,
    Minus,
    Plus,
    More,
    Agent,
    Puzzle,
    Keyboard,
    Link,
    Sync,
    Info,
    Log,
    ChevronUp,
    ExternalLink,
    EyeOff,
    Check,
    Bell,
}

const C: [f32; 2] = [8., 8.];

impl Icon {
    pub const ALL: [Icon; 50] = [
        Icon::Search,
        Icon::Ask,
        Icon::Tune,
        Icon::Shield,
        Icon::Lock,
        Icon::Globe,
        Icon::Download,
        Icon::History,
        Icon::Settings,
        Icon::Mic,
        Icon::MicOff,
        Icon::Camera,
        Icon::Zoom,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::ChevronLeft,
        Icon::Compose,
        Icon::Reload,
        Icon::ArrowUp,
        Icon::ArrowDown,
        Icon::Close,
        Icon::Expand,
        Icon::Split,
        Icon::Sidebar,
        Icon::Copy,
        Icon::Pin,
        Icon::Bookmark,
        Icon::Folder,
        Icon::Play,
        Icon::Pause,
        Icon::Previous,
        Icon::Next,
        Icon::PictureInPicture,
        Icon::Volume,
        Icon::VolumeOff,
        Icon::Minus,
        Icon::Plus,
        Icon::More,
        Icon::Agent,
        Icon::Puzzle,
        Icon::Keyboard,
        Icon::Link,
        Icon::Sync,
        Icon::Info,
        Icon::Log,
        Icon::ChevronUp,
        Icon::ExternalLink,
        Icon::EyeOff,
        Icon::Check,
        Icon::Bell,
    ];

    pub fn strokes(self) -> &'static [Stroke] {
        use Stroke::*;
        match self {
            Icon::Search => &[Ring([7., 7.], 4.5), Line([10.3, 10.3], [13.5, 13.5])],
            Icon::Ask => &[Poly(
                &[
                    [8., 2.],
                    [9.4, 6.6],
                    [14., 8.],
                    [9.4, 9.4],
                    [8., 14.],
                    [6.6, 9.4],
                    [2., 8.],
                    [6.6, 6.6],
                ],
                true,
            )],
            Icon::Tune => &[
                Line([2.5, 5.], [13.5, 5.]),
                Line([2.5, 11.], [13.5, 11.]),
                Ring([6., 5.], 1.8),
                Ring([10., 11.], 1.8),
            ],
            Icon::Shield => &[Poly(
                &[
                    [8., 2.],
                    [13., 4.],
                    [12.5, 9.],
                    [8., 14.],
                    [3.5, 9.],
                    [3., 4.],
                ],
                true,
            )],
            Icon::Lock => &[
                Poly(&[[3.5, 7.5], [12.5, 7.5], [12.5, 13.5], [3.5, 13.5]], true),
                Poly(
                    &[[5.5, 7.5], [5.5, 5.], [8., 2.8], [10.5, 5.], [10.5, 7.5]],
                    false,
                ),
            ],
            Icon::Globe => &[
                Ring(C, 6.),
                Line([2., 8.], [14., 8.]),
                Poly(&[[8., 2.], [5.6, 8.], [8., 14.]], false),
                Poly(&[[8., 2.], [10.4, 8.], [8., 14.]], false),
            ],
            Icon::Download => &[
                Line([8., 2.5], [8., 10.]),
                Poly(&[[4.8, 7.], [8., 10.2], [11.2, 7.]], false),
                Poly(&[[2.5, 11.], [2.5, 13.5], [13.5, 13.5], [13.5, 11.]], false),
            ],
            Icon::History => &[
                Ring(C, 6.),
                Poly(&[[8., 4.5], [8., 8.], [10.6, 9.6]], false),
            ],
            Icon::Settings => &[
                Ring(C, 2.3),
                Ring(C, 5.3),
                Line([8., 1.5], [8., 2.7]),
                Line([8., 13.3], [8., 14.5]),
                Line([1.5, 8.], [2.7, 8.]),
                Line([13.3, 8.], [14.5, 8.]),
            ],
            Icon::Mic => &[
                Poly(&[[6., 3.], [10., 3.], [10., 9.], [6., 9.]], true),
                Poly(
                    &[
                        [3.8, 7.5],
                        [4.5, 10.5],
                        [8., 12.],
                        [11.5, 10.5],
                        [12.2, 7.5],
                    ],
                    false,
                ),
                Line([8., 12.], [8., 14.]),
            ],
            Icon::MicOff => &[
                Poly(&[[6., 3.], [10., 3.], [10., 9.], [6., 9.]], true),
                Line([8., 12.], [8., 14.]),
                Line([2.5, 2.5], [13.5, 13.5]),
            ],
            Icon::Camera => &[
                Poly(&[[2., 4.5], [10.5, 4.5], [10.5, 11.5], [2., 11.5]], true),
                Poly(&[[10.5, 7.], [14., 5.], [14., 11.], [10.5, 9.]], true),
            ],
            Icon::Zoom => &[
                Ring([7., 7.], 4.5),
                Line([10.3, 10.3], [13.5, 13.5]),
                Line([5., 7.], [9., 7.]),
                Line([7., 5.], [7., 9.]),
            ],
            Icon::ChevronDown => &[Poly(&[[4., 6.], [8., 10.], [12., 6.]], false)],
            Icon::ChevronLeft => &[Poly(&[[10., 4.], [6., 8.], [10., 12.]], false)],
            Icon::Compose => &[
                Poly(
                    &[
                        [8., 2.5],
                        [3.5, 2.5],
                        [2., 4.],
                        [2., 12.5],
                        [3.5, 14.],
                        [12., 14.],
                        [13.5, 12.5],
                        [13.5, 8.],
                    ],
                    false,
                ),
                Poly(
                    &[[6., 10.], [6.6, 7.7], [12.4, 1.9], [14.1, 3.6], [8.3, 9.4]],
                    true,
                ),
            ],
            Icon::Reload => &[
                Poly(
                    &[
                        [13., 7.],
                        [12., 4.7],
                        [10., 3.3],
                        [7.6, 3.],
                        [5., 3.7],
                        [3.3, 5.3],
                        [2.6, 7.6],
                        [3., 10.],
                        [4.6, 12.1],
                        [6.8, 13.],
                        [9.3, 13.],
                        [11.6, 11.6],
                    ],
                    false,
                ),
                Poly(&[[9.5, 7.], [13., 7.], [13., 3.5]], false),
            ],
            Icon::ChevronRight => &[Poly(&[[6., 4.], [10., 8.], [6., 12.]], false)],
            Icon::ChevronUp => &[Poly(&[[4., 10.], [8., 6.], [12., 10.]], false)],
            Icon::ExternalLink => &[
                Poly(
                    &[[7., 3.], [3., 3.], [3., 13.], [13., 13.], [13., 9.]],
                    false,
                ),
                Line([8., 8.], [13.5, 2.5]),
                Poly(&[[9.5, 2.5], [13.5, 2.5], [13.5, 6.5]], false),
            ],
            Icon::EyeOff => &[
                Poly(
                    &[
                        [1.5, 8.],
                        [4., 4.8],
                        [8., 3.5],
                        [12., 4.8],
                        [14.5, 8.],
                        [12., 11.2],
                        [8., 12.5],
                        [4., 11.2],
                    ],
                    true,
                ),
                Ring(C, 2.2),
                Line([2.5, 2.5], [13.5, 13.5]),
            ],
            Icon::ArrowUp => &[
                Line([8., 13.], [8., 3.]),
                Poly(&[[4., 7.], [8., 3.], [12., 7.]], false),
            ],
            Icon::ArrowDown => &[
                Line([8., 3.], [8., 13.]),
                Poly(&[[4., 9.], [8., 13.], [12., 9.]], false),
            ],
            Icon::Close => &[Line([4., 4.], [12., 12.]), Line([12., 4.], [4., 12.])],
            Icon::Expand => &[
                Poly(&[[9.5, 2.5], [13.5, 2.5], [13.5, 6.5]], false),
                Line([13.5, 2.5], [9., 7.]),
                Poly(&[[6.5, 13.5], [2.5, 13.5], [2.5, 9.5]], false),
                Line([2.5, 13.5], [7., 9.]),
            ],
            Icon::Split => &[
                Poly(&[[2., 3.], [14., 3.], [14., 13.], [2., 13.]], true),
                Line([8., 3.], [8., 13.]),
            ],
            Icon::Sidebar => &[
                Poly(&[[2., 3.], [14., 3.], [14., 13.], [2., 13.]], true),
                Line([6., 3.], [6., 13.]),
            ],
            Icon::Copy => &[
                Poly(&[[5.5, 5.5], [13.5, 5.5], [13.5, 13.5], [5.5, 13.5]], true),
                Poly(&[[2.5, 10.5], [2.5, 2.5], [10.5, 2.5]], false),
            ],
            Icon::Pin => &[
                Poly(
                    &[
                        [6., 2.5],
                        [10., 2.5],
                        [10., 7.],
                        [12., 9.5],
                        [4., 9.5],
                        [6., 7.],
                    ],
                    true,
                ),
                Line([8., 9.5], [8., 14.]),
            ],
            Icon::Bookmark => &[Poly(
                &[[3.5, 2.], [12.5, 2.], [12.5, 14.], [8., 11.], [3.5, 14.]],
                true,
            )],
            Icon::Folder => &[Poly(
                &[
                    [2., 4.],
                    [6., 4.],
                    [7.5, 5.5],
                    [14., 5.5],
                    [14., 12.5],
                    [2., 12.5],
                ],
                true,
            )],
            Icon::Play => &[Poly(&[[5., 3.], [13., 8.], [5., 13.]], true)],
            Icon::Pause => &[
                Line([5.5, 3.5], [5.5, 12.5]),
                Line([10.5, 3.5], [10.5, 12.5]),
            ],
            Icon::Previous => &[
                Poly(&[[12., 3.5], [5., 8.], [12., 12.5]], true),
                Line([3., 3.5], [3., 12.5]),
            ],
            Icon::Next => &[
                Poly(&[[4., 3.5], [11., 8.], [4., 12.5]], true),
                Line([13., 3.5], [13., 12.5]),
            ],
            Icon::PictureInPicture => &[
                Poly(&[[1.5, 3.], [14.5, 3.], [14.5, 13.], [1.5, 13.]], true),
                Poly(&[[7., 7.5], [12., 7.5], [12., 10.5], [7., 10.5]], true),
            ],
            Icon::Volume => &[
                Poly(
                    &[
                        [2., 6.],
                        [4., 6.],
                        [8., 2.8],
                        [8., 13.2],
                        [4., 10.],
                        [2., 10.],
                    ],
                    true,
                ),
                Poly(&[[10.6, 6.], [11.4, 8.], [10.6, 10.]], false),
                Poly(
                    &[[12.7, 4.], [14., 6.], [14.3, 8.], [14., 10.], [12.7, 12.]],
                    false,
                ),
            ],
            Icon::VolumeOff => &[
                Poly(
                    &[
                        [2., 6.],
                        [4., 6.],
                        [8., 2.8],
                        [8., 13.2],
                        [4., 10.],
                        [2., 10.],
                    ],
                    true,
                ),
                Line([10.6, 6.2], [14.2, 9.8]),
                Line([10.6, 9.8], [14.2, 6.2]),
            ],
            Icon::Minus => &[Line([3., 8.], [13., 8.])],
            Icon::Check => &[Poly(&[[3.5, 8.5], [6.5, 11.5], [12.5, 4.5]], false)],
            Icon::Plus => &[Line([8., 3.], [8., 13.]), Line([3., 8.], [13., 8.])],
            Icon::More => &[Dot([3.5, 8.], 1.2), Dot(C, 1.2), Dot([12.5, 8.], 1.2)],
            Icon::Agent => &[Ring(C, 2.2), Ring(C, 5.8)],
            Icon::Puzzle => &[
                Poly(&[[3., 5.], [11., 5.], [11., 13.], [3., 13.]], true),
                Ring([7., 3.6], 1.4),
                Ring([12.4, 9.], 1.4),
            ],
            Icon::Keyboard => &[
                Poly(&[[1.5, 4.], [14.5, 4.], [14.5, 12.], [1.5, 12.]], true),
                Line([4.5, 9.5], [11.5, 9.5]),
                Dot([4.5, 6.6], 0.7),
                Dot([8., 6.6], 0.7),
                Dot([11.5, 6.6], 0.7),
            ],
            Icon::Link => &[
                Poly(&[[7., 5.], [9.5, 2.5], [13.5, 6.5], [11., 9.]], false),
                Poly(&[[9., 11.], [6.5, 13.5], [2.5, 9.5], [5., 7.]], false),
                Line([6., 10.], [10., 6.]),
            ],
            Icon::Sync => &[
                Poly(&[[13., 6.], [11., 3.], [6., 2.6], [3., 6.]], false),
                Poly(&[[3., 10.], [5., 13.], [10., 13.4], [13., 10.]], false),
                Poly(&[[13., 2.5], [13., 6.], [9.5, 6.]], false),
                Poly(&[[3., 13.5], [3., 10.], [6.5, 10.]], false),
            ],
            Icon::Info => &[Ring(C, 6.), Line([8., 7.], [8., 11.5]), Dot([8., 4.8], 0.8)],
            Icon::Bell => &[
                Poly(
                    &[
                        [3.5, 11.5],
                        [4.5, 10.],
                        [4.5, 7.],
                        [6., 4.5],
                        [8., 4.],
                        [10., 4.5],
                        [11.5, 7.],
                        [11.5, 10.],
                        [12.5, 11.5],
                    ],
                    true,
                ),
                Line([6.8, 13.5], [9.2, 13.5]),
                Dot([8., 3.], 0.8),
            ],
            Icon::Log => &[
                Line([5.5, 4.], [13.5, 4.]),
                Line([5.5, 8.], [13.5, 8.]),
                Line([5.5, 12.], [13.5, 12.]),
                Dot([2.8, 4.], 0.8),
                Dot([2.8, 8.], 0.8),
                Dot([2.8, 12.], 0.8),
            ],
        }
    }
}

fn ring(builder: &mut PathBuilder, at: gpui::Point<gpui::Pixels>, radius: f32, k: f32) {
    let r = px(radius * k);
    builder.move_to(point(at.x + r, at.y));
    builder.arc_to(point(r, r), px(0.), false, true, point(at.x - r, at.y));
    builder.arc_to(point(r, r), px(0.), false, true, point(at.x + r, at.y));
    builder.close();
}

pub fn icon(icon: Icon, side: f32, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let k = f32::from(bounds.size.width) / GRID;
            let at =
                |[x, y]: [f32; 2]| point(bounds.origin.x + px(x * k), bounds.origin.y + px(y * k));
            for stroke in icon.strokes() {
                let mut builder = match stroke {
                    Stroke::Dot(..) => PathBuilder::fill(),
                    _ => PathBuilder::stroke(px(STROKE * k)),
                };
                match *stroke {
                    Stroke::Line(from, to) => {
                        builder.move_to(at(from));
                        builder.line_to(at(to));
                    }
                    Stroke::Poly(points, closed) => {
                        let points: Vec<_> = points.iter().map(|p| at(*p)).collect();
                        builder.add_polygon(&points, closed);
                    }
                    Stroke::Ring(centre, radius) | Stroke::Dot(centre, radius) => {
                        ring(&mut builder, at(centre), radius, k)
                    }
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, rgba(color));
                }
            }
        },
    )
    .flex_none()
    .size(px(side))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(stroke: &Stroke) -> Vec<[f32; 2]> {
        match *stroke {
            Stroke::Line(a, b) => vec![a, b],
            Stroke::Poly(points, _) => points.to_vec(),
            Stroke::Ring([x, y], r) | Stroke::Dot([x, y], r) => {
                vec![[x - r, y - r], [x + r, y + r]]
            }
        }
    }

    #[test]
    fn every_icon_is_drawn_inside_its_sixteen_point_grid() {
        for icon in Icon::ALL {
            assert!(!icon.strokes().is_empty(), "{icon:?} draws nothing");
            for stroke in icon.strokes() {
                for [x, y] in points(stroke) {
                    assert!(
                        (0.5..=15.5).contains(&x) && (0.5..=15.5).contains(&y),
                        "{icon:?} leaves its grid at {x},{y}"
                    );
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        assert!(Icon::ALL.iter().all(|icon| seen.insert(*icon)));
    }

    const SOURCES: [(&str, &str); 18] = [
        ("agents_row", include_str!("agents_row.rs")),
        ("button", include_str!("button.rs")),
        ("capsule", include_str!("capsule.rs")),
        ("cell", include_str!("cell.rs")),
        ("chrome", include_str!("chrome.rs")),
        ("corridor", include_str!("corridor.rs")),
        ("drag", include_str!("drag.rs")),
        ("edge_sense", include_str!("edge_sense.rs")),
        ("field", include_str!("field.rs")),
        ("glass", include_str!("glass.rs")),
        ("handoff", include_str!("handoff.rs")),
        ("layout", include_str!("layout.rs")),
        ("model", include_str!("model.rs")),
        ("peek", include_str!("peek.rs")),
        ("settings", include_str!("settings.rs")),
        ("sheet", include_str!("sheet.rs")),
        ("thread", include_str!("thread.rs")),
        ("view", include_str!("view.rs")),
    ];

    fn pictograph(c: char) -> bool {
        matches!(u32::from(c), 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x1F000..)
            || "◐◇▦⌕☆↺✦".contains(c)
    }

    #[test]
    fn no_surface_draws_an_emoji_or_pictograph_glyph() {
        for (name, source) in SOURCES {
            let found: Vec<char> = source.chars().filter(|c| pictograph(*c)).collect();
            assert!(found.is_empty(), "{name}.rs draws {found:?}");
        }
    }
}
