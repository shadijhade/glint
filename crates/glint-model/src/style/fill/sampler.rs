//! A fill's color at a point. A fill of one color or of two is drawn by the screen itself; one of the others is asked
//! for each dot of a small picture, which is then drawn as large as what it fills.

use super::super::Color;
use super::super::space::ColorSpace;
use super::{Fill, RadialShape, Spread, Stops};
use crate::wallpaper::Percent;
use std::f64::consts::TAU;

/// The colors of a fill along its way, as the numbers that are mixed.
#[derive(Debug, Clone)]
pub(super) struct Ramp {
    /// What the colors between two of them are.
    space: ColorSpace,
    /// How far along each is, from 0 to 1, and its numbers.
    stops: Vec<(f64, [f64; 3])>,
}

impl Ramp {
    /// `stops`, mixed in `space`.
    pub(super) fn new(stops: &Stops, space: ColorSpace) -> Self {
        let place = |stop: &super::ColorStop| (f64::from(stop.at.get()) / 100., space.parts(stop.color));
        Self {
            space,
            stops: stops.iter().map(place).collect(),
        }
    }

    /// The color `share` (0 to 1) of the way along.
    pub(super) fn color(&self, share: f64) -> Color {
        let share = if share.is_nan() { 0. } else { share.clamp(0., 1.) };
        let after = self.stops.iter().position(|(at, _)| *at > share);
        let before = match after {
            Some(after) => after.checked_sub(1),
            None => self.stops.len().checked_sub(1),
        };
        let parts = match (
            before.and_then(|nth| self.stops.get(nth)),
            after.and_then(|nth| self.stops.get(nth)),
        ) {
            // What is past `share` is further along than what is before it, so there is a way between them.
            (Some((from_at, from)), Some((to_at, to))) => {
                self.space.between(*from, *to, (share - from_at) / (to_at - from_at))
            }
            (Some((_, only)), None) | (None, Some((_, only))) => *only,
            (None, None) => [0.; 3],
        };
        self.space.color(parts)
    }
}

/// What `all` come to together, each a color's numbers with how much it counts. Black where nothing counts.
pub(super) fn weighed(all: impl Iterator<Item = ([f64; 3], f64)>) -> [f64; 3] {
    let (mut sum, mut whole) = ([0.; 3], 0.);
    for (parts, counts) in all {
        for (sum, part) in sum.iter_mut().zip(parts) {
            *sum += part * counts;
        }
        whole += counts;
    }
    if whole > 0. { sum.map(|sum| sum / whole) } else { sum }
}

/// The way a fill goes across what it fills, made ready for one shape of that.
#[derive(Debug, Clone)]
enum Way {
    /// One color.
    Plain(Color),
    /// Along a line: how much further along a step across and a step down are.
    Line { ramp: Ramp, across: f64, down: f64 },
    /// Out of `center`, where `wide` is how many times as far a step across is as one down, and `far` the farthest
    /// corner.
    Out {
        ramp: Ramp,
        center: (f64, f64),
        wide: f64,
        far: f64,
    },
    /// Round `center`, beginning at the angle `from`, in radians.
    Round {
        ramp: Ramp,
        center: (f64, f64),
        wide: f64,
        from: f64,
    },
    /// Toward each of `points` the nearer it is.
    Grid {
        space: ColorSpace,
        wide: f64,
        points: Vec<(f64, f64, [f64; 3])>,
    },
}

/// A fill made ready to be asked for its color at many points of what it fills.
#[derive(Debug, Clone)]
pub struct Sampler(Way);

impl Sampler {
    /// `fill` across something `aspect` times as wide as it is high.
    pub(super) fn new(fill: &Fill, aspect: f64) -> Self {
        let aspect = if aspect.is_finite() && aspect > 0. { aspect } else { 1. };
        let share = |center: (Percent, Percent)| (f64::from(center.0.get()) / 100., f64::from(center.1.get()) / 100.);
        Self(match fill.spread {
            None if fill.second.is_none() => Way::Plain(fill.first),
            None => {
                let (first, second) = fill.ends();
                let stops = Stops::even(&[first, second]);
                stops.map_or(Way::Plain(first), |stops| {
                    line(Ramp::new(&stops, ColorSpace::Srgb), fill.angle, aspect)
                })
            }
            Some(Spread::Linear { stops, space }) => line(Ramp::new(&stops, space), fill.angle, aspect),
            Some(Spread::Radial {
                stops,
                center,
                shape,
                space,
            }) => {
                let center = share(center);
                let wide = if shape == RadialShape::Circle { aspect } else { 1. };
                let corners = [(0., 0.), (1., 0.), (0., 1.), (1., 1.)];
                let reach = corners.map(|(x, y): (f64, f64)| ((x - center.0) * wide).hypot(y - center.1));
                Way::Out {
                    ramp: Ramp::new(&stops, space),
                    center,
                    wide,
                    far: reach.into_iter().fold(f64::MIN_POSITIVE, f64::max),
                }
            }
            Some(Spread::Conic {
                stops,
                center,
                from,
                space,
            }) => Way::Round {
                ramp: Ramp::new(&stops, space),
                center: share(center),
                wide: aspect,
                from: f64::from(from % 360) / 360. * TAU,
            },
            Some(Spread::Mesh(mesh)) => {
                let space = mesh.space().for_many();
                Way::Grid {
                    space,
                    wide: aspect,
                    points: mesh.points().map(|(x, y, color)| (x, y, space.parts(color))).collect(),
                }
            }
        })
    }

    /// The color at the point that is `x` of the way across what is filled and `y` of the way down, each from 0 to 1.
    #[must_use]
    pub fn at(&self, x: f64, y: f64) -> Color {
        match &self.0 {
            Way::Plain(color) => *color,
            Way::Line { ramp, across, down } => ramp.color((x - 0.5) * across + (y - 0.5) * down + 0.5),
            Way::Out {
                ramp,
                center,
                wide,
                far,
            } => ramp.color(((x - center.0) * wide).hypot(y - center.1) / far),
            Way::Round {
                ramp,
                center,
                wide,
                from,
            } => {
                // Up is nothing, and the way round is the clock's.
                let angle = ((x - center.0) * wide).atan2(center.1 - y);
                ramp.color((angle - from).rem_euclid(TAU) / TAU)
            }
            Way::Grid { space, wide, points } => {
                let near = |(px, py, parts): &(f64, f64, [f64; 3])| {
                    let apart = ((x - px) * wide).hypot(y - py);
                    // At a point it is that point's color alone, and far from all of them it is all of theirs.
                    (*parts, 1. / (apart * apart * apart + 1e-9))
                };
                space.color(weighed(points.iter().map(near)))
            }
        }
    }

    /// A picture of it, `wide` dots across and `high` down: four bytes for each dot, blue, green, red and 255, row by
    /// row. `mirrored`: as a window that is read from the right has it, the other way across.
    #[must_use]
    pub fn bgra(&self, wide: u32, high: u32, mirrored: bool) -> Vec<u8> {
        let along = |nth: u32, of: u32| (f64::from(nth) + 0.5) / f64::from(of.max(1));
        let mut dots = Vec::with_capacity(usize::try_from(u64::from(wide) * u64::from(high) * 4).unwrap_or(0));
        for row in 0..high {
            for column in 0..wide {
                let x = along(column, wide);
                let Color([red, green, blue]) = self.at(if mirrored { 1. - x } else { x }, along(row, high));
                dots.extend([blue, green, red, 255]);
            }
        }
        dots
    }
}

/// A way along a line that goes as `angle` says, in degrees round the clock, across something `aspect` times as wide
/// as it is high: it begins and ends at the corners, as a screen's own does.
fn line(ramp: Ramp, angle: u16, aspect: f64) -> Way {
    let turn = f64::from(angle % 360) / 360. * TAU;
    let (right, up) = (turn.sin(), turn.cos());
    let long = (aspect * right).abs() + up.abs();
    Way::Line {
        ramp,
        across: aspect * right / long,
        down: -up / long,
    }
}

/// How many dots a picture of a fill has across and down: so few are enough, because nothing in a fill is sharp, and
/// what draws it stretches them smoothly.
pub const DOTS: (u32, u32) = (160, 100);

impl Fill {
    /// The color at a point of something `aspect` times as wide as it is high ([`Sampler::at`]). To ask for many,
    /// keep its [`Self::sampler`].
    #[must_use]
    pub fn at(self, x: f64, y: f64, aspect: f64) -> Color {
        self.sampler(aspect).at(x, y)
    }
}
