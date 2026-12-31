//! What an effect makes of the colors has to be read. In the end it is read well, and on the way there at least as
//! well as before: what could hardly be read gets better step by step, so that nothing jumps when a slider is moved a
//! little.

use super::brought::HALF;
use super::filter::color_in;
use crate::making::color::{colors_of, contrast, each_of, grounds_in, is_dark, middle, readable};
use crate::making::theme::{Palette, SIGNS, Seen};
use std::sync::LazyLock;

/// The grounds that every effect writes.
const MAIN: [&str; 3] = ["window", "sheet", "panel"];

/// What is read, on which grounds, and how well in the end.
static READ: LazyLock<Vec<(&'static str, Vec<&'static str>, f64)>> = LazyLock::new(|| {
    let wide = || MAIN.into_iter().chain(["sidebar", "preview"]).collect();
    let mut read = vec![
        ("text", wide(), 7.0),
        ("quiet", wide(), 4.5),
        ("accent", MAIN.to_vec(), 4.5),
        ("folder", vec!["sheet"], 1.6),
    ];
    read.extend(SIGNS.map(|key| (key, vec!["sheet"], 3.0)));
    read
});

/// The grounds that can be dark beside light files. Names on them are as the text is, or as the sheet.
const BESIDE: [&str; 7] = ["title", "sidebar", "preview", "head", "toolbar", "card", "selection"];

/// How much better names must be read in the other of the two to change to it, which they do at half of the way.
const CLEARLY: f64 = 1.3;

/// `colors` as they can be read on one another, so far on the way from what is `seen` to these `goals`. In the end
/// `far` is 1, and the goals are the colors themselves.
#[must_use]
pub fn legible(colors: &Palette, seen: &Seen, far: f64, goals: &Palette) -> Palette {
    let mut all = colors.clone();
    let enough = |before: f64, least: f64| least - (least - before).max(0.0) * (1.0 - far);
    for key in MAIN {
        let fill = color_in(colors, key);
        let most = if is_dark(&middle(fill)) { "#ffffff" } else { "#000000" };
        let least = enough(worst(most, &grounds_in(color_in(seen, key))), 9.0);
        all.set(key, each_of(fill, |part| readable(part, &[most], least)));
    }
    // Beside dark files, a light sidebar has a text of its own.
    let alike = |key: &str| {
        colors
            .get(key)
            .is_some_and(|fill| is_dark(&middle(fill)) == is_dark(color_in(colors, "sheet")))
    };
    for (key, on, least) in READ.iter() {
        let grounds = |from: &Palette| -> Vec<String> {
            let like = on.iter().filter(|ground| alike(ground));
            like.flat_map(|ground| grounds_in(color_in(from, ground))).collect()
        };
        let (before, now) = (grounds(seen), grounds(&all));
        let need = enough(worst(color_in(seen, key), &before), *least);
        all.set(*key, each_of(color_in(colors, key), |part| readable(part, &now, need)));
    }
    for key in BESIDE.into_iter().filter(|key| colors.has(key)) {
        let read = |from: &Palette, ink: &str| worst(color_in(from, ink), &grounds_in(color_in(from, key)));
        let (ink, other) = if read(seen, "text") >= read(seen, "sheet") {
            ("text", "sheet")
        } else {
            ("sheet", "text")
        };
        let is_other = far >= HALF && read(goals, other) > read(goals, ink) * CLEARLY;
        let need = enough(read(seen, ink), 4.5);
        let on = color_in(&all, if is_other { other } else { ink }).to_owned();
        all.set(
            key,
            each_of(color_in(colors, key), |part| readable(part, &[on.as_str()], need)),
        );
    }
    all
}

/// How well `fill` is read on `grounds` where that is hardest.
fn worst<Ground: AsRef<str>>(fill: &str, grounds: &[Ground]) -> f64 {
    let colors = colors_of(fill);
    let each = colors
        .iter()
        .flat_map(|color| grounds.iter().map(move |ground| contrast(color, ground.as_ref())));
    each.fold(f64::INFINITY, f64::min)
}
