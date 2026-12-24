//! Where a picture is in the space it has: how large it is drawn, and how far it was moved. Arithmetic only.

use gpui_kit::{Bounds, Pixels, Point, Size, point, px};

/// The most a picture is enlarged. One so small that it doesn't cover its space at this is enlarged until it does.
const MAX_ZOOM: f32 = 8.;
/// The zooms the keys and the buttons go through, 1 being a picture's own size.
const STEPS: [f32; 25] = [
    1. / 64.,
    1. / 48.,
    1. / 32.,
    1. / 24.,
    1. / 16.,
    1. / 12.,
    1. / 8.,
    1. / 6.,
    1. / 4.,
    1. / 3.,
    1. / 2.,
    2. / 3.,
    1.,
    1.5,
    2.,
    3.,
    4.,
    6.,
    8.,
    12.,
    16.,
    24.,
    32.,
    48.,
    64.,
];
/// A step this close to the zoom there is now is the one it is at.
const SAME: f32 = 1.01;

/// How large a picture is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Zoom {
    /// All of it, as large as its space has room for and no larger than its own size.
    #[default]
    Fit,
    /// It covers its space, which hides what is past two of its sides.
    Fill,
    /// This many times its own size.
    Times(f32),
}

/// Which way a step of the zoom goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    In,
    Out,
}

/// The space a picture has, and the picture's own size in the same pixels (more than nothing either way).
#[derive(Clone, Copy, Debug)]
pub(super) struct Viewport {
    space: Size<Pixels>,
    own: Size<Pixels>,
    /// How many of the screen's own pixels there are to each of these.
    density: f32,
}

impl Viewport {
    pub(super) fn new(space: Size<Pixels>, own: Size<Pixels>, density: f32) -> Self {
        Self { space, own, density }
    }

    /// The zoom at which all of the picture is seen.
    fn fitted(self) -> f32 {
        (self.space.width / self.own.width)
            .min(self.space.height / self.own.height)
            .min(1.)
    }

    /// The zoom at which the picture covers its space.
    fn covering(self) -> f32 {
        (self.space.width / self.own.width).max(self.space.height / self.own.height)
    }

    /// The most the picture is zoomed.
    fn largest(self) -> f32 {
        MAX_ZOOM.max(self.covering())
    }

    /// How many times its own size the picture is drawn at `zoom`.
    pub(super) fn times(self, zoom: Zoom) -> f32 {
        match zoom {
            Zoom::Fit => self.fitted(),
            Zoom::Fill => self.covering(),
            Zoom::Times(times) => times.clamp(self.fitted(), self.largest()),
        }
    }

    /// `times` within the limits. At the zoom that shows all of the picture it is the fit, which follows the space.
    fn zoom_at(self, times: f32) -> Zoom {
        if times <= self.fitted() {
            Zoom::Fit
        } else {
            Zoom::Times(times.min(self.largest()))
        }
    }

    /// `zoom` made `factor` times larger. It stops at the picture's own size on the way past it: there each of its
    /// pixels is one of the screen's.
    pub(super) fn scaled(self, zoom: Zoom, factor: f32) -> Zoom {
        let from = self.times(zoom);
        let to = from * factor;
        let passes = from.min(to) < 1. && from.max(to) > 1.;
        self.zoom_at(if passes { 1. } else { to })
    }

    /// The next of the [`STEPS`] from `zoom`.
    pub(super) fn stepped(self, zoom: Zoom, step: Step) -> Zoom {
        let from = self.times(zoom);
        let next = match step {
            Step::In => STEPS.into_iter().find(|&at| at > from * SAME).unwrap_or(f32::MAX),
            Step::Out => STEPS.into_iter().rfind(|&at| at < from / SAME).unwrap_or(0.),
        };
        self.zoom_at(next)
    }

    /// The picture's own size.
    pub(super) fn actual(self) -> Zoom {
        self.zoom_at(1.)
    }

    /// What a double-click makes of `zoom`: from the fit the picture's own size, or twice that when it fits at its own
    /// size, and the fit from anything else.
    pub(super) fn toggled(self, zoom: Zoom) -> Zoom {
        match zoom {
            Zoom::Fit if self.fitted() < 1. => Zoom::Times(1.),
            Zoom::Fit => Zoom::Times(2.),
            Zoom::Fill | Zoom::Times(_) => Zoom::Fit,
        }
    }

    /// The size the picture is drawn at, in the screen's own pixels. It is a whole number of them, so a picture made
    /// for it is drawn pixel for pixel, and one at least, or a line far longer than its space would vanish.
    pub(super) fn pixels(self, times: f32) -> Size<f32> {
        let drawn = if times <= self.fitted() && self.has_its_shape() {
            self.space
        } else {
            self.own.map(|side| side * times)
        };
        drawn.map(|side| (f32::from(side) * self.density).round().max(1.))
    }

    /// Whether the space has the picture's shape, as nearly as whole pixels come to it: the picture fills it then, and no
    /// line of what is behind it shows at an edge.
    fn has_its_shape(self) -> bool {
        let across = self.space.width / self.own.width;
        let down = self.space.height / self.own.height;
        let off = (across - down).abs() * self.density;
        let shorter = f32::from(self.own.width.min(self.own.height));
        across.min(down) <= 1. && off * shorter < 1.
    }

    /// The size the picture is drawn at.
    pub(super) fn drawn(self, times: f32) -> Size<Pixels> {
        self.pixels(times).map(|side| px(side / self.density))
    }

    /// Where the picture is in its space, its middle `pan` from the space's.
    pub(super) fn placed(self, times: f32, pan: Point<Pixels>) -> Bounds<Pixels> {
        let size = self.drawn(times);
        Bounds {
            origin: point(
                (self.space.width - size.width) / 2. + pan.x,
                (self.space.height - size.height) / 2. + pan.y,
            ),
            size,
        }
    }

    /// The size of what the picture is seen through, in the middle of its space: as large as it is drawn, or as there
    /// is room for.
    pub(super) fn frame(self, times: f32) -> Size<Pixels> {
        self.drawn(times).min(&self.space)
    }

    /// How far the picture can be moved each way before its edge comes into the frame.
    fn spare(self, times: f32) -> Size<Pixels> {
        let (drawn, frame) = (self.drawn(times), self.frame(times));
        Size {
            width: (drawn.width - frame.width) / 2.,
            height: (drawn.height - frame.height) / 2.,
        }
    }

    /// Whether there is more of the picture than its frame shows.
    pub(super) fn can_pan(self, times: f32) -> bool {
        let spare = self.spare(times);
        spare.width > px(0.) || spare.height > px(0.)
    }

    /// `pan`, how far the picture's middle is from its space's, held where the picture fills its frame.
    pub(super) fn held(self, pan: Point<Pixels>, times: f32) -> Point<Pixels> {
        let spare = self.spare(times);
        point(
            pan.x.clamp(-spare.width, spare.width),
            pan.y.clamp(-spare.height, spare.height),
        )
    }

    /// The pan that leaves what is at `at` (from the middle of the space) where it is as the picture goes from `from`
    /// times its size to `to` times.
    pub(super) fn about(self, at: Point<Pixels>, pan: Point<Pixels>, from: f32, to: f32) -> Point<Pixels> {
        let grown = if from > 0. { to / from } else { 1. };
        self.held(point(at.x - (at.x - pan.x) * grown, at.y - (at.y - pan.y) * grown), to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn viewport(space: (f32, f32), own: (f32, f32)) -> Viewport {
        Viewport::new(size(px(space.0), px(space.1)), size(px(own.0), px(own.1)), 1.)
    }

    #[test]
    fn a_picture_fits_its_space_and_is_never_enlarged_to() {
        let drawn = |space, own| {
            let viewport = viewport(space, own);
            let drawn = viewport.drawn(viewport.times(Zoom::Fit));
            (f32::from(drawn.width), f32::from(drawn.height))
        };
        assert_eq!(drawn((400., 400.), (800., 600.)), (400., 300.));
        assert_eq!(drawn((1600., 1600.), (800., 600.)), (800., 600.));
        assert_eq!(drawn((300., 200.), (100., 400.)), (50., 200.));
        assert_eq!(drawn((500., 400.), (9000., 1.)), (500., 1.), "a line doesn't vanish");
    }

    #[test]
    fn a_picture_is_drawn_on_whole_pixels_of_the_screen() {
        // 300 x 150 of its own on a screen with 1.5 to each logical pixel: 200 x 100 there.
        let viewport = Viewport::new(size(px(101.), px(400.)), size(px(200.), px(100.)), 1.5);
        assert_eq!(viewport.pixels(1.), size(300., 150.));
        assert_eq!(viewport.drawn(1.), size(px(200.), px(100.)));
        // 151.5 x 75.75 is 152 x 76.
        assert_eq!(viewport.pixels(viewport.times(Zoom::Fit)), size(152., 76.));
    }

    #[test]
    fn a_picture_fills_a_space_of_its_shape_to_the_last_pixel() {
        // Fitted to the height of 553 it is 829.5 across.
        let fitted = |space, own| {
            let viewport = viewport(space, own);
            viewport.pixels(viewport.times(Zoom::Fit))
        };
        assert_eq!(fitted((830., 553.), (6000., 4000.)), size(830., 553.));
        assert_eq!(fitted((829., 553.), (6000., 4000.)), size(829., 553.));
        assert_eq!(fitted((900., 552.), (6000., 4000.)), size(828., 552.), "another shape");
        assert_eq!(
            fitted((600., 400.), (60., 40.)),
            size(60., 40.),
            "it isn't enlarged for that"
        );
    }

    #[test]
    fn a_picture_is_in_the_middle_of_its_space_until_it_is_moved() {
        let viewport = viewport((400., 300.), (100., 50.));
        let placed = viewport.placed(1., Point::default());
        assert_eq!(placed.origin, point(px(150.), px(125.)));
        assert_eq!(placed.size, size(px(100.), px(50.)));
        // Eight times its size it is 800 x 400.
        let placed = viewport.placed(8., point(px(200.), px(-50.)));
        assert_eq!(placed.origin, point(px(0.), px(-100.)));
    }

    #[test]
    fn a_picture_that_fills_its_space_leaves_none_of_it_bare() {
        for (space, own) in [
            ((400., 300.), (800., 200.)),
            ((400., 300.), (200., 800.)),
            ((400., 300.), (16., 16.)),
        ] {
            let viewport = viewport(space, own);
            let times = viewport.times(Zoom::Fill);
            assert_eq!(viewport.frame(times), size(px(space.0), px(space.1)), "{own:?}");
            let drawn = viewport.drawn(times);
            assert!(drawn.width == px(space.0) || drawn.height == px(space.1), "{own:?}");
        }
    }

    #[test]
    fn the_keys_go_from_the_fit_through_round_numbers_to_the_most_and_back() {
        // Fits at 37%.
        let viewport = viewport((370., 1000.), (1000., 1000.));
        let walk = |step| {
            let mut zoom = if step == Step::In { Zoom::Fit } else { Zoom::Times(8.) };
            let mut percents = vec![];
            for _ in 0..12 {
                let next = viewport.stepped(zoom, step);
                if next == zoom {
                    break;
                }
                percents.push((viewport.times(next) * 100.).round());
                zoom = next;
            }
            percents
        };
        assert_eq!(walk(Step::In), [50., 67., 100., 150., 200., 300., 400., 600., 800.]);
        assert_eq!(walk(Step::Out), [600., 400., 300., 200., 150., 100., 67., 50., 37.]);
    }

    #[test]
    fn a_small_picture_can_be_enlarged_until_it_covers_its_space() {
        let icon = viewport((600., 400.), (16., 16.));
        let mut zoom = Zoom::Fit;
        for _ in 0..40 {
            zoom = icon.stepped(zoom, Step::In);
        }
        assert_eq!(zoom, Zoom::Times(600. / 16.));
        assert_eq!(icon.times(Zoom::Fill), 600. / 16.);
        // One that covers its space long before goes to eight times its size all the same.
        let photo = viewport((600., 400.), (6000., 4000.));
        assert_eq!(
            photo.scaled(Zoom::Fit, 1e6),
            Zoom::Times(1.),
            "on the way it stops at its own size"
        );
        assert_eq!(photo.scaled(Zoom::Times(1.), 1e6), Zoom::Times(8.));
    }

    #[test]
    fn a_turn_of_the_wheel_stops_at_the_pictures_own_size_and_at_the_fit() {
        let viewport = viewport((500., 500.), (1000., 1000.));
        assert_eq!(viewport.scaled(Zoom::Fit, 1.5), Zoom::Times(0.75));
        assert_eq!(viewport.scaled(Zoom::Times(0.9), 1.2), Zoom::Times(1.));
        assert_eq!(viewport.scaled(Zoom::Times(1.1), 1. / 1.2), Zoom::Times(1.));
        assert_eq!(
            viewport.scaled(Zoom::Times(1.), 1.2),
            Zoom::Times(1.2),
            "and goes on from it"
        );
        assert_eq!(viewport.scaled(Zoom::Times(0.6), 0.5), Zoom::Fit);
        assert_eq!(viewport.scaled(Zoom::Fit, 0.5), Zoom::Fit);
    }

    #[test]
    fn a_double_click_goes_to_the_pictures_own_size_and_back() {
        let large = viewport((500., 500.), (1000., 1000.));
        assert_eq!(large.toggled(Zoom::Fit), Zoom::Times(1.));
        assert_eq!(large.toggled(Zoom::Times(1.)), Zoom::Fit);
        assert_eq!(large.toggled(Zoom::Fill), Zoom::Fit);
        let small = viewport((500., 500.), (100., 100.));
        assert_eq!(small.actual(), Zoom::Fit, "it is at its own size as it is");
        assert_eq!(small.toggled(Zoom::Fit), Zoom::Times(2.));
    }

    #[test]
    fn a_zoomed_picture_never_shows_what_is_past_its_edge() {
        let viewport = viewport((400., 300.), (1000., 250.));
        // At its own size it is wider than its space and lower: it moves sideways only.
        assert!(viewport.can_pan(1.));
        assert_eq!(viewport.frame(1.), size(px(400.), px(250.)));
        assert_eq!(viewport.held(point(px(9999.), px(-50.)), 1.), point(px(300.), px(0.)));
        assert_eq!(viewport.held(point(px(-9999.), px(50.)), 1.), point(px(-300.), px(0.)));
        assert_eq!(viewport.held(point(px(-120.), px(0.)), 1.), point(px(-120.), px(0.)));
        // At the fit there is nothing to move.
        assert!(!viewport.can_pan(viewport.times(Zoom::Fit)));
        assert_eq!(viewport.held(point(px(70.), px(70.)), 0.4), Point::default());
    }

    #[test]
    fn what_is_under_the_pointer_stays_there_as_the_picture_grows_around_it() {
        let viewport = viewport((400., 300.), (2000., 1500.));
        // The point of the picture under `at`, in times of its size from its middle.
        let under = |at: Point<Pixels>, pan: Point<Pixels>, times: f32| {
            (f32::from(at.x - pan.x) / times, f32::from(at.y - pan.y) / times)
        };
        let at = point(px(150.), px(-80.));
        let (mut pan, mut from) = (Point::default(), viewport.times(Zoom::Fit));
        let (x, y) = under(at, pan, from);
        for to in [0.3, 0.5, 1., 2.5, 8., 1., 0.4] {
            pan = viewport.about(at, pan, from, to);
            let (now_x, now_y) = under(at, pan, to);
            assert!(
                (now_x - x).abs() < 0.1 && (now_y - y).abs() < 0.1,
                "at {to}: {now_x}, {now_y}"
            );
            from = to;
        }
        // Out again to all of it, it is in the middle.
        assert_eq!(
            viewport.about(at, pan, from, viewport.times(Zoom::Fit)),
            Point::default()
        );
    }

    #[test]
    fn a_space_not_measured_yet_gives_numbers_all_the_same() {
        let none = viewport((0., 0.), (100., 50.));
        for zoom in [Zoom::Fit, Zoom::Fill, Zoom::Times(3.)] {
            for factor in [0.5, 2.] {
                assert!(none.times(none.scaled(zoom, factor)).is_finite());
            }
            assert!(none.times(none.stepped(zoom, Step::In)).is_finite());
        }
        assert_eq!(
            none.about(point(px(5.), px(5.)), Point::default(), 0., 2.).x,
            px(5.) - px(5.)
        );
    }
}
