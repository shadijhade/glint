//! Woven cloth: threads that go over and under those across them, with stripes in both directions as a tartan has.

use super::maker::{HEAD, How, Maker, Use, behind_name, behind_window, slider, tiled};
use super::noise::in_round;
use super::svg::{path, pen, short, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::{english, says};
use glint_model::num::saturating_usize;
use std::fmt::Write as _;

/// Draws woven cloth.
pub static WEAVE: Maker = Maker {
    id: "weave",
    label: english!("Woven cloth"),
    detail: english!("Colored threads, over and under each other"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Width of the threads"), 0.0, 100.0, 35.0),
        slider("over", english!("Threads that each one crosses"), 1.0, 3.0, 2.0),
        slider("gap", english!("Gaps"), 0.0, 100.0, 35.0),
        slider("stripes", english!("Colored stripes"), 0.0, 5.0, 3.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let asked = how.value("size");
    if how.what == Use::Pattern {
        let wide = 6.0 + js::round(asked * 0.16);
        return tiled(THREADS * wide, THREADS * wide, 0.44, "", &[cloth(how, wide)]);
    }
    let is_head = how.what == Use::Head;
    let wide = if is_head {
        5.0 + asked * 0.12
    } else {
        26.0 + asked * 0.7
    };
    let side = wide * THREADS;
    let (far, down) = if is_head {
        (HEAD.wide, HEAD.high)
    } else {
        (1880.0, 1610.0)
    };
    let mut places = String::new();
    // What goes over the edge of one piece lies on the next, so there is one before the first that is seen.
    let mut x = -side;
    while x < far {
        let mut y = -side;
        while y < down {
            let _ = write!(places, "<use href='#c' x='{}' y='{}'/>", short(x, 1), short(y, 1));
            y += side;
        }
        x += side;
    }
    let turned = (!is_head).then_some("translate(-390 130) rotate(-24)");
    let cloths = tag("g", &says!["transform": turned], &places);
    let piece = tag("g", &says!["id": "c"], &cloth(how, wide));
    if is_head {
        behind_name(&piece, &[cloths])
    } else {
        behind_window(&piece, &[cloths])
    }
}

/// How many threads there are until all begins anew. It can be divided by each way to weave.
const THREADS: f64 = 24.0;

/// The colors of the threads: that of each line, and how much of it there is.
const COLORS: [(&str, f64); 4] = [("@accent", 0.35), ("@accent", 0.8), ("@second", 0.8), ("@folder", 0.75)];

/// A piece of cloth that goes on without a seam.
#[expect(clippy::float_cmp, reason = "a whole number: how many threads each one crosses")]
fn cloth(how: &How, wide: f64) -> String {
    let colors = stripes_of(
        &mut dice_of(&format!("{} stripes", js::text(how.seed))),
        how.value("stripes"),
    );
    let mut all = COLORS.map(|_| pen());
    let gap = wide * (0.04 + how.value("gap") * 0.0035);
    let over = how.value("over");
    // A thread that goes over only one other is thinner, or no more than a dot of it would be seen.
    let thick = (wide - gap) * if over == 1.0 { 0.6 } else { 1.0 };
    // The round ends of a thread are a part of its length.
    let long = over * wide - gap - thick;
    let ends = gap + thick;
    let mut thread = 0.0;
    for color in colors {
        let (lines, middle) = (&mut all[color], (thread + 0.5) * wide);
        let mut at = 0.0;
        while at < THREADS {
            // Where the thread that goes down is not on top, the one that goes to the side is.
            for from in places_of(thread + at, over, how.what) {
                let start = from * wide + ends / 2.0;
                lines.move_to(middle, start).line(middle, start + long);
            }
            for from in places_of(thread + at + 1.0, over, how.what) {
                let start = from * wide + ends / 2.0;
                lines.move_to(start, middle).line(start + long, middle);
            }
            at += over * 2.0;
        }
        thread += 1.0;
    }
    let looks = says!["fill": "none", "stroke-width": thick, "stroke-linecap": "round"];
    let threads: String = all
        .iter()
        .zip(COLORS)
        .map(|(lines, (stroke, much))| path(lines, &says!["stroke": stroke, "stroke-opacity": much]))
        .collect();
    tag("g", &looks, &threads)
}

/// Where a thread comes up. If it goes over the edge of a tile, it is there again before the first one.
fn places_of(at: f64, over: f64, what: Use) -> Vec<f64> {
    let from = in_round(at, THREADS);
    if what == Use::Pattern && from + over > THREADS {
        vec![from, from - THREADS]
    } else {
        vec![from]
    }
}

/// The color of each thread: a few stripes, and then the same ones back again.
fn stripes_of(throws: &mut Dice, many: f64) -> Vec<usize> {
    let mut half = vec![0; saturating_usize(THREADS / 2.0)];
    for stripe in 0..saturating_usize(many) {
        let (at, wide, color) = (
            throws.place(half.len()),
            saturating_usize(throws.whole(1.0, 3.0)),
            1 + (stripe % 3),
        );
        for thread in half.iter_mut().skip(at).take(wide) {
            *thread = color;
        }
    }
    half.iter().chain(half.iter().rev()).copied().collect()
}
