//! What a person draws on a pad with: the tools, and the mirrors that draw along in other places.

use super::pad::{Pad, besides, ink_at, pad_of};
use crate::english;
use crate::making::js::{self, larger, smaller};
use crate::making::math;
use glint_model::num::{nearest_f64, saturating_i64, saturating_usize};
use std::collections::HashSet;

/// Which other cells are drawn along with one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mirror {
    /// None: only the cell itself is drawn.
    None,
    /// The one as far from the other side.
    Sideways,
    /// Those as far from the other side, from the foot, and from both.
    Both,
    /// Those that a quarter turn, two and three of them lead to.
    Four,
    /// Those of the quarter turns, and what a mirror shows of them.
    Eight,
}

impl Mirror {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sideways => "sideways",
            Self::Both => "both",
            Self::Four => "four",
            Self::Eight => "eight",
        }
    }

    /// The mirror that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        MIRRORS.iter().map(|mirror| mirror.id).find(|id| id.name() == name)
    }
}

/// A mirror to choose: which one it is, and what it is called in English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MirrorChoice {
    /// Which one it is.
    pub id: Mirror,
    /// What it is called, in English.
    pub label: &'static str,
}

/// The mirrors to choose from, the plainest first.
pub static MIRRORS: [MirrorChoice; 5] = [
    MirrorChoice {
        id: Mirror::None,
        label: english!("No mirror"),
    },
    MirrorChoice {
        id: Mirror::Sideways,
        label: english!("Two halves"),
    },
    MirrorChoice {
        id: Mirror::Both,
        label: english!("Four quarters"),
    },
    MirrorChoice {
        id: Mirror::Four,
        label: english!("Pinwheel"),
    },
    MirrorChoice {
        id: Mirror::Eight,
        label: english!("Snowflake"),
    },
];

/// What a drag over the pad does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    /// It paints every cell on its way.
    Pen,
    /// It takes the ink off every cell on its way.
    Eraser,
    /// It paints the cells of one ink that hang together with the one where it begins.
    Fill,
    /// It draws a straight line from where it begins to where it ends.
    Line,
    /// It draws the edge of a rectangle between where it begins and where it ends.
    Rectangle,
    /// It draws the edge of a circle between where it begins and where it ends.
    Circle,
}

impl Tool {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pen => "pen",
            Self::Eraser => "eraser",
            Self::Fill => "fill",
            Self::Line => "line",
            Self::Rectangle => "rectangle",
            Self::Circle => "circle",
        }
    }

    /// The tool that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        TOOLS.iter().map(|tool| tool.id).find(|id| id.name() == name)
    }
}

/// A tool to choose: which one it is, what it is called in English, and the name of its sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolChoice {
    /// Which one it is.
    pub id: Tool,
    /// What it is called, in English.
    pub label: &'static str,
    /// The name of its sign.
    pub icon: &'static str,
}

/// The tools to choose from, each with the name of its sign.
pub static TOOLS: [ToolChoice; 6] = [
    ToolChoice {
        id: Tool::Pen,
        label: english!("Pen"),
        icon: "pencil",
    },
    ToolChoice {
        id: Tool::Eraser,
        label: english!("Eraser"),
        icon: "eraser",
    },
    ToolChoice {
        id: Tool::Fill,
        label: english!("Fill"),
        icon: "paint-bucket",
    },
    ToolChoice {
        id: Tool::Line,
        label: english!("Straight line"),
        icon: "slash",
    },
    ToolChoice {
        id: Tool::Rectangle,
        label: english!("Rectangle"),
        icon: "square",
    },
    ToolChoice {
        id: Tool::Circle,
        label: english!("Circle"),
        icon: "circle",
    },
];

/// A place on the pad from 0 to 1, from the left and from the top.
type Place = [f64; 2];

type Cell = [f64; 2];

/// The cell at a place. One beyond the edge is drawn at the edge.
fn cell_at([across, down]: Place, size: f64) -> Cell {
    let within = |part: f64| smaller(size - 1.0, larger(0.0, (part * size).floor()));
    [within(across), within(down)]
}

/// The cells that are drawn along with one, itself with them.
fn mirrored([x, y]: Cell, size: f64, mirror: Mirror) -> Vec<Cell> {
    let last = size - 1.0;
    let turns = |x: f64, y: f64| [[x, y], [last - y, x], [last - x, last - y], [y, last - x]];
    match mirror {
        Mirror::None => vec![[x, y]],
        Mirror::Sideways => vec![[x, y], [last - x, y]],
        Mirror::Both => vec![[x, y], [last - x, y], [x, last - y], [last - x, last - y]],
        Mirror::Four => turns(x, y).to_vec(),
        Mirror::Eight => [turns(x, y), turns(last - x, y)].concat(),
    }
}

/// The cells on the straight way from one to another, without gaps.
fn between([from_x, from_y]: Cell, [to_x, to_y]: Cell) -> Vec<Cell> {
    let steps = larger((to_x - from_x).abs(), (to_y - from_y).abs());
    // Where one of them is no cell, there is no way.
    let all = (0..saturating_usize(steps + 1.0)).map(|step| {
        let far = nearest_f64(step) / larger(1.0, steps);
        [
            js::round(from_x + (to_x - from_x) * far),
            js::round(from_y + (to_y - from_y) * far),
        ]
    });
    all.collect()
}

/// The outer cells of a shape in the box between two cells. `is_in` says what belongs to it, from -1 to 1 each way.
fn edge_of([from_x, from_y]: Cell, [to_x, to_y]: Cell, is_in: impl Fn(f64, f64) -> bool) -> Vec<Cell> {
    let (left, top) = (smaller(from_x, to_x), smaller(from_y, to_y));
    let (wide, high) = ((to_x - from_x).abs() + 1.0, (to_y - from_y).abs() + 1.0);
    let has = |[x, y]: Cell| {
        is_in(
            ((x - left + 0.5) / wide) * 2.0 - 1.0,
            ((y - top + 0.5) / high) * 2.0 - 1.0,
        )
    };
    let all = (0..saturating_usize(wide * high)).map(|at| {
        let at = nearest_f64(at);
        [left + (at % wide), top + (at / wide).floor()]
    });
    all.filter(|[x, y]| has([*x, *y]) && !besides(*x, *y).into_iter().all(has))
        .collect()
}

/// The number of a cell among all of a pad that is so many wide. One that is nowhere has none.
fn number_of([x, y]: Cell, size: f64) -> Option<i64> {
    let number = y * size + x;
    (!number.is_nan()).then(|| saturating_i64(number))
}

/// The cells of one ink that hang together with this one.
fn joined(pad: &Pad, start: Cell) -> Vec<Cell> {
    let size = nearest_f64(pad.size);
    let ink = ink_at(pad, start[0], start[1]);
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut next = vec![start];
    while let Some([x, y]) = next.pop() {
        let is_outside = x < 0.0 || y < 0.0 || x >= size || y >= size;
        if is_outside || seen.contains(&number_of([x, y], size)) || ink_at(pad, x, y) != ink {
            continue;
        }
        seen.insert(number_of([x, y], size));
        found.push([x, y]);
        next.extend(besides(x, y));
    }
    found
}

/// The cells that a tool goes over, before any mirror. A fill goes over none: it begins at one.
fn drawn(tool: Tool, cells: &[Cell]) -> Vec<Cell> {
    let (Some(from), Some(to)) = (cells.first(), cells.last()) else {
        return Vec::new();
    };
    match tool {
        Tool::Pen | Tool::Eraser => {
            let before = std::iter::once(from).chain(cells);
            before
                .zip(cells)
                .flat_map(|(last, cell)| between(*last, *cell))
                .collect()
        }
        Tool::Line => between(*from, *to),
        Tool::Rectangle => edge_of(*from, *to, |across, down| larger(across.abs(), down.abs()) <= 1.0),
        Tool::Circle => edge_of(*from, *to, |across, down| math::hypot2(across, down) <= 1.0),
        Tool::Fill => Vec::new(),
    }
}

/// `pad` with what a drag has drawn on it. `line` has the places that the pointer went over, from 0 to 1 on the pad:
/// the pen and the eraser take every cell on the way, a line, a rectangle and a circle go from the first place to the
/// last, and a fill begins at the first.
#[must_use]
pub fn drawn_on(pad: &Pad, tool: Tool, line: &[Place], ink: &str, mirror: Mirror) -> Pad {
    let size = nearest_f64(pad.size);
    let cells: Vec<Cell> = line.iter().map(|place| cell_at(*place, size)).collect();
    let Some(first) = cells.first() else {
        return pad.clone();
    };
    let along = |cell: Cell| mirrored(cell, size, mirror);
    let all: Vec<Cell> = if tool == Tool::Fill {
        let begun = along(*first).into_iter();
        begun.flat_map(|cell| joined(pad, cell)).collect()
    } else {
        drawn(tool, &cells).into_iter().flat_map(along).collect()
    };
    let painted: HashSet<Option<i64>> = all.iter().map(|cell| number_of(*cell, size)).collect();
    let wet = (tool != Tool::Eraser).then(|| ink.to_owned());
    pad_of(pad.size, |x, y| {
        if painted.contains(&number_of([x, y], size)) {
            wet.clone()
        } else {
            ink_at(pad, x, y).cloned()
        }
    })
}
