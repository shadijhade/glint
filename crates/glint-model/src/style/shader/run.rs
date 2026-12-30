//! The steps of a picture, run here for one dot. What the graphics card runs is the same steps in its language
//! (`backdrop.hlsl`): a change to one of the two is a change to both.

use super::{Color, OpCode, ShaderProgram, Source};
use crate::num::{nearest_f32, saturating_i32, saturating_u8};
use std::f32::consts::TAU;

/// A value: four numbers.
type Four = [f32; 4];

/// The least a number is divided by, and the least that is raised to a power.
const LEAST: f32 = 1e-6;
/// The farthest from nothing a step's outcome is.
const FARTHEST: f32 = 1e6;

/// What the steps of a dot are given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inputs {
    /// Where the dot is: from 0 at the start and the top of the picture to 1.
    pub uv: [f32; 2],
    /// How many times as wide as it is high the picture is.
    pub aspect: f32,
    /// How many times as large as they are written its shapes are ([`super::BackdropFx::zoom`]).
    pub zoom: f32,
    /// How long the window has been in front, in seconds, as fast as the picture goes.
    pub time: f32,
    /// How far the files are scrolled, across and down, in heights of the picture.
    pub scroll: [f32; 2],
    /// Where the pointer is, as [`Self::uv`] counts.
    pub pointer: [f32; 2],
    /// The window's color, its accent, its second color, its light and its folders: red, green and blue, each 0 to 1.
    pub colors: [[f32; 3]; 5],
}

impl Inputs {
    /// A still picture `aspect` times as wide as it is high in `colors`, with the pointer in its middle.
    #[must_use]
    pub const fn still(aspect: f32, colors: [[f32; 3]; 5]) -> Self {
        Self {
            uv: [0.5; 2],
            aspect,
            zoom: 1.,
            time: 0.,
            scroll: [0.; 2],
            pointer: [0.5; 2],
            colors,
        }
    }

    /// The red, green and blue of `color`, each 0 to 1.
    #[must_use]
    pub fn parts(color: Color) -> [f32; 3] {
        color.0.map(|part| f32::from(part) / 255.)
    }

    /// These for the dot at `uv`.
    #[must_use]
    pub const fn at(self, uv: [f32; 2]) -> Self {
        Self { uv, ..self }
    }
}

/// `part` as a number of the graphics card's.
pub(super) fn real(part: i32) -> f32 {
    nearest_f32(part)
}

/// The four numbers a color or a number of a file is, in thousandths.
pub(super) fn numbers_of(source: Source) -> Option<[i32; 4]> {
    match source {
        Source::Color(Color([red, green, blue])) => {
            let part = |part: u8| i32::from(part) * 1000 / 255;
            Some([part(red), part(green), part(blue), 1000])
        }
        Source::Num(number) => Some(number),
        _ => None,
    }
}

/// What `source` is for a dot.
fn value(source: Source, registers: &[Four; 8], with: &Inputs) -> Four {
    let point = |[across, down]: [f32; 2]| [across, down, 0., 0.];
    let color = |nth: usize| {
        let [red, green, blue] = with.colors.get(nth).copied().unwrap_or_default();
        [red, green, blue, 1.]
    };
    match source {
        Source::Reg(nth) => registers.get(usize::from(nth)).copied().unwrap_or_default(),
        Source::Uv => point(with.uv),
        Source::P => {
            let zoom = with.zoom.max(LEAST);
            let [across, down] = with.uv;
            point([(across - 0.5) * 2. * with.aspect / zoom, (down - 0.5) * 2. / zoom])
        }
        Source::Time => [with.time; 4],
        Source::Scroll => point(with.scroll),
        Source::Pointer => point(with.pointer),
        Source::Window => color(0),
        Source::Accent => color(1),
        Source::Second => color(2),
        Source::Glow => color(3),
        Source::Folder => color(4),
        Source::Color(_) | Source::Num(_) => {
            let number = numbers_of(source).unwrap_or_default();
            number.map(|part| real(part) / 1000.)
        }
    }
}

/// Each number of `one` with its fellow of `other`, as `both` makes them.
fn each(one: Four, other: Four, both: impl Fn(f32, f32) -> f32) -> Four {
    let mut made = one;
    for (made, other) in made.iter_mut().zip(other) {
        *made = both(*made, other);
    }
    made
}

/// Each number of three values, as `all` makes them.
fn each_of_three(first: Four, second: Four, third: Four, all: impl Fn(f32, f32, f32) -> f32) -> Four {
    let mut out = [0.; 4];
    for (nth, slot) in out.iter_mut().enumerate() {
        *slot = all(first[nth], second[nth], third[nth]);
    }
    out
}

/// A number that is as good as any other, and the same for the same place.
const fn hash(across: i32, down: i32) -> u32 {
    let (across, down) = (across.cast_unsigned(), down.cast_unsigned());
    let mut mixed = across.wrapping_mul(0x9E37_79B1) ^ down.wrapping_mul(0x85EB_CA77).wrapping_add(0xC2B2_AE3D);
    mixed ^= mixed >> 15;
    mixed = mixed.wrapping_mul(0x2C1B_3C6D);
    mixed ^= mixed >> 12;
    mixed = mixed.wrapping_mul(0x297A_2D39);
    mixed ^ (mixed >> 15)
}

/// `hash` as a number from 0 to 1, without the 1.
fn unit(hash: u32) -> f32 {
    nearest_f32(hash >> 8) / 16_777_216.
}

/// The square that `along` is in, and how far into it.
fn square(along: f32) -> (i32, f32) {
    let floor = along.floor();
    (saturating_i32(floor), along - floor)
}

/// Soft noise at a point: 0 to 1, and the same for the same point.
fn noise(across: f32, down: f32) -> f32 {
    let ((column, in_x), (row, in_y)) = (square(across), square(down));
    let eased = |share: f32| share * share * (3. - 2. * share);
    // Each corner of the square pulls its own way.
    let corner = |right: bool, low: bool| {
        let (dx, dy) = (i32::from(right), i32::from(low));
        let turn = unit(hash(column.wrapping_add(dx), row.wrapping_add(dy))) * TAU;
        turn.cos() * (in_x - f32::from(u8::from(right))) + turn.sin() * (in_y - f32::from(u8::from(low)))
    };
    let (share_x, share_y) = (eased(in_x), eased(in_y));
    let top = corner(false, false) + (corner(true, false) - corner(false, false)) * share_x;
    let foot = corner(false, true) + (corner(true, true) - corner(false, true)) * share_x;
    ((top + (foot - top) * share_y) * std::f32::consts::FRAC_1_SQRT_2 + 0.5).clamp(0., 1.)
}

/// How far a point is from the nearest of the points that are strewn about, one to a square: 0 to 1.
fn worley(across: f32, down: f32) -> f32 {
    let ((column, in_x), (row, in_y)) = (square(across), square(down));
    let mut nearest = 1_f32;
    for dy in -1_i8..=1 {
        for dx in -1_i8..=1 {
            let own = hash(column.wrapping_add(i32::from(dx)), row.wrapping_add(i32::from(dy)));
            let other = own.rotate_left(16).wrapping_mul(0x9E37_79B1);
            let (to_x, to_y) = (f32::from(dx) + unit(own) - in_x, f32::from(dy) + unit(other) - in_y);
            nearest = nearest.min(to_x.hypot(to_y));
        }
    }
    nearest
}

/// Noise of `sizes` sizes at once, each half as strong and twice as fine as the one before: 0 to 1.
fn fbm(across: f32, down: f32, sizes: u8) -> f32 {
    let (mut sum, mut whole, mut fine, mut strong) = (0., 0., 1., 0.5);
    for nth in 0..sizes.clamp(1, 5) {
        // Each a little aside, or all of them would meet at the squares' corners.
        let aside = 19.1 * f32::from(nth);
        sum += strong * noise(across * fine + aside, down * fine + aside);
        whole += strong;
        fine *= 2.;
        strong *= 0.5;
    }
    sum / whole
}

/// What a step makes of the values it takes.
fn done(code: OpCode, first: Four, second: Four, third: Four) -> Four {
    let [x, y, z, w] = first;
    let far = |to_x: f32, to_y: f32| (x - to_x).hypot(y - to_y);
    match code {
        OpCode::Set => first,
        OpCode::Add => each(first, second, |one, other| one + other),
        OpCode::Sub => each(first, second, |one, other| one - other),
        OpCode::Mul => each(first, second, |one, other| one * other),
        OpCode::Div => each(first, second, |one, by| if by.abs() < LEAST { 0. } else { one / by }),
        OpCode::Pow => each(first, second, |one, power| {
            one.abs().max(LEAST).powf(power.clamp(-8., 8.))
        }),
        OpCode::Abs => first.map(f32::abs),
        OpCode::Fract => first.map(|one| one - one.floor()),
        OpCode::Min => each(first, second, f32::min),
        OpCode::Max => each(first, second, f32::max),
        OpCode::Sin => first.map(f32::sin),
        OpCode::SinCos => [x.sin(), x.cos(), y.sin(), y.cos()],
        OpCode::Length => [x.hypot(y).hypot(z).hypot(w); 4],
        OpCode::Dot => {
            let products = each(first, second, |one, other| one * other);
            [products.iter().sum(); 4]
        }
        OpCode::Rotate => {
            let (sine, cosine) = second[0].sin_cos();
            [x * cosine - y * sine, x * sine + y * cosine, z, w]
        }
        OpCode::Polar => [x.hypot(y), y.atan2(x) / TAU + 0.5, 0., 0.],
        OpCode::Fold => {
            let slice = TAU / second[0].round().clamp(1., 64.);
            let turn = (y.atan2(x).rem_euclid(slice) - slice / 2.).abs();
            let long = x.hypot(y);
            [long * turn.cos(), long * turn.sin(), z, w]
        }
        OpCode::Smoothstep => each_of_three(first, second, third, |from, to, at| {
            let way = to - from;
            let share = if way.abs() < LEAST {
                f32::from(u8::from(at >= from))
            } else {
                ((at - from) / way).clamp(0., 1.)
            };
            share * share * (3. - 2. * share)
        }),
        OpCode::Mix => each_of_three(first, second, third, |from, to, share| from + (to - from) * share),
        OpCode::Noise => [noise(x * second[0], y * second[0]); 4],
        OpCode::Worley => [worley(x * second[0], y * second[0]); 4],
        OpCode::Fbm => [fbm(x * second[0], y * second[0], saturating_u8(third[0].round())); 4],
        OpCode::Warp => {
            let pull = |aside_x: f32, aside_y: f32| fbm(x + aside_x, y + aside_y, 3) * 2. - 1.;
            [x + second[0] * pull(1.7, 9.2), y + second[0] * pull(8.3, 2.8), z, w]
        }
        OpCode::Circle => [far(second[0], second[1]) - third[0]; 4],
        OpCode::Box => {
            let (out_x, out_y) = ((x - second[0]).abs() - third[0], (y - second[1]).abs() - third[1]);
            [out_x.max(0.).hypot(out_y.max(0.)) + out_x.max(out_y).min(0.); 4]
        }
        OpCode::Ring => [(far(second[0], second[1]) - third[0]).abs() - third[1]; 4],
        OpCode::Line => {
            let [from_x, from_y, to_x, to_y] = second;
            let (way_x, way_y) = (to_x - from_x, to_y - from_y);
            let long = (way_x * way_x + way_y * way_y).max(LEAST);
            let share = (((x - from_x) * way_x + (y - from_y) * way_y) / long).clamp(0., 1.);
            [far(from_x + way_x * share, from_y + way_y * share) - third[0]; 4]
        }
        OpCode::Palette => {
            let wave = |begins: f32, often: f32| 0.5 + 0.5 * (TAU * (often * x + begins)).cos();
            [
                wave(second[0], third[0]),
                wave(second[1], third[1]),
                wave(second[2], third[2]),
                1.,
            ]
        }
        OpCode::Step => each(first, second, |edge, at| f32::from(u8::from(at >= edge))),
        OpCode::Clamp => each_of_three(first, second, third, |one, least, most| one.max(least).min(most)),
        OpCode::Pick => {
            let nth = usize::from(saturating_u8(second[0].round()).min(3));
            [first[nth]; 4]
        }
        OpCode::Vec => [x, second[0], third[0], 1.],
    }
}

impl ShaderProgram {
    /// The color of a dot: red, green and blue, each 0 to 1.
    #[must_use]
    pub fn at(&self, with: &Inputs) -> [f32; 3] {
        let mut registers = [[0_f32; 4]; 8];
        for step in self.steps() {
            let [first, second, third] = step.takes.map(|source| value(source, &registers, with));
            let out = done(step.code, first, second, third);
            if let Some(register) = registers.get_mut(usize::from(step.out)) {
                // Never a number that the next step can make nothing of.
                *register = out.map(|part| {
                    if part.is_finite() {
                        part.clamp(-FARTHEST, FARTHEST)
                    } else {
                        0.
                    }
                });
            }
        }
        let [red, green, blue, _] = registers[0];
        [red, green, blue].map(|part| part.clamp(0., 1.))
    }

    /// A picture of it, `wide` dots across and `high` down: four bytes for each dot, blue, green, red and 255, row by
    /// row. `with` says all but where a dot is.
    #[must_use]
    pub fn picture(&self, wide: u32, high: u32, with: &Inputs) -> Vec<u8> {
        let along = |nth: u32, of: u32| (nearest_f32(nth) + 0.5) / nearest_f32(of.max(1));
        let mut dots = Vec::with_capacity(usize::try_from(u64::from(wide) * u64::from(high) * 4).unwrap_or(0));
        for row in 0..high {
            for column in 0..wide {
                let color = self.at(&with.at([along(column, wide), along(row, high)]));
                let [red, green, blue] = color.map(|part| saturating_u8((part * 255.).round()));
                dots.extend([blue, green, red, 255]);
            }
        }
        dots
    }
}
