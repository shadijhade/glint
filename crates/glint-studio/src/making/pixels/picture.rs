//! The picture of a pad that a person draws on: its cells large, with a fine grid, and quiet lines where the mirror
//! is.

use super::pad::{Pad, ink_at, is_drawn};
use super::tools::Mirror;
use crate::making::color::{is_dark, middle, mixed, rgb_of};
use crate::making::js;
use crate::making::photo::Pixels;
use glint_model::num::{nearest_f64, saturating_u8, saturating_usize};
use std::collections::HashMap;

/// The grounds of the checkers that say that nothing is there.
struct Checkers {
    dark: [&'static str; 2],
    light: [&'static str; 2],
}

const CHECKERS: Checkers = Checkers {
    dark: ["#34343a", "#3d3d44"],
    light: ["#f3f3f6", "#e4e4ea"],
};

/// Cells of fewer pixels have no grid, as it would be all that is seen.
const LEAST_FOR_GRID: usize = 7;

/// A color as it is, under a line of the grid, and under one of the mirror. Each has red, green and blue.
#[derive(Clone, Copy)]
struct Shades {
    plain: [u8; 3],
    grid: [u8; 3],
    mirror: [u8; 3],
}

/// Which of its shades a pixel has.
#[derive(Clone, Copy)]
enum Shade {
    Plain,
    Grid,
    Mirror,
}

fn shades_of(color: &str) -> Shades {
    let line = if is_dark(color) { "#ffffff" } else { "#000000" };
    let bytes = |color: &str| rgb_of(color).map(|part| saturating_u8(js::round(part * 255.0)));
    Shades {
        plain: bytes(color),
        grid: bytes(&mixed(color, line, 0.09)),
        mirror: bytes(&mixed(color, line, 0.4)),
    }
}

/// The pixels that the lines of a mirror go through.
fn lines_of(mirror: Mirror, side: usize) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    if mirror == Mirror::None {
        return lines;
    }
    let last = side.saturating_sub(1);
    let halves = [last / 2, last.div_ceil(2)];
    for at in 0..side {
        lines.extend(halves.map(|half| (half, at)));
        if mirror == Mirror::Sideways {
            continue;
        }
        lines.extend(halves.map(|half| (at, half)));
        if mirror != Mirror::Eight {
            continue;
        }
        let around = [at.checked_sub(1), Some(at), Some(at + 1)];
        for x in around.into_iter().flatten().filter(|x| *x < side) {
            lines.push((x, at));
            lines.push((last - x, at));
        }
    }
    lines
}

/// What there is to say about the picture of a pad: how many pixels stay free on the right of it, too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Whether it is for the dark.
    pub is_dark: bool,
    /// Which cells are drawn along with one.
    pub mirror: Mirror,
    /// How many pixels stay free on the right of the pad: none, unless it says so.
    pub free: Option<usize>,
}

/// The pad to draw on, `side` pixels wide and high. `colors` says how an ink is seen in the window.
pub fn picture_of(pad: &Pad, side: usize, mut colors: impl FnMut(&str) -> String, look: Look) -> Pixels {
    let Look { is_dark, mirror, free } = look;
    let width = side.saturating_add(free.unwrap_or(0));
    let row = width.saturating_mul(4);
    let mut data = vec![0_u8; row.saturating_mul(side)];
    let mut known: HashMap<String, Shades> = HashMap::new();
    let ground = if is_dark { CHECKERS.dark } else { CHECKERS.light };
    let shades = (0..pad.size.saturating_mul(pad.size)).map(|at| {
        let (x, y) = (at % pad.size, at / pad.size);
        let ink = ink_at(pad, nearest_f64(x), nearest_f64(y));
        let color = match ink {
            Some(ink) if is_drawn(Some(ink)) => middle(&colors(ink)),
            _ => ground[(x + y) % 2].to_owned(),
        };
        *known.entry(color).or_insert_with_key(|color| shades_of(color))
    });
    let cells: Vec<Shades> = shades.collect();
    let cell_at =
        |at: usize| saturating_usize((((nearest_f64(at) + 0.5) * nearest_f64(pad.size)) / nearest_f64(side)).floor());
    let cell_of: Vec<usize> = (0..side).map(cell_at).collect();
    let is_edge = |at: usize| at > 0 && cell_of.get(at - 1) != cell_of.get(at);
    let has_grid = side >= pad.size.saturating_mul(LEAST_FOR_GRID);
    let paint = |data: &mut [u8], x: usize, y: usize, shade: Shade| {
        let cell = cell_of.get(y).zip(cell_of.get(x));
        let cell = cell.and_then(|(down, across)| cells.get(down * pad.size + across));
        let at = (y * width + x) * 4;
        if let (Some(cell), Some(pixel)) = (cell, data.get_mut(at..at + 4)) {
            let [red, green, blue] = match shade {
                Shade::Plain => cell.plain,
                Shade::Grid => cell.grid,
                Shade::Mirror => cell.mirror,
            };
            pixel.copy_from_slice(&[red, green, blue, 255]);
        }
    };
    for y in 0..side {
        let is_as_above = y > 0 && !is_edge(y) && !(has_grid && is_edge(y - 1));
        if is_as_above {
            data.copy_within((y - 1) * row..y * row, y * row);
        } else {
            for x in 0..side {
                let shade = if has_grid && (is_edge(x) || is_edge(y)) {
                    Shade::Grid
                } else {
                    Shade::Plain
                };
                paint(&mut data, x, y, shade);
            }
        }
    }
    for (x, y) in lines_of(mirror, side) {
        paint(&mut data, x, y, Shade::Mirror);
    }
    Pixels {
        data: data.into(),
        width,
        height: side,
    }
}
