//! A theme as a poster to show around: its name, a window in its look and its colors, on a ground of its own art. Or
//! only that window.

pub mod blend;
pub mod buttons;
pub mod carved;
pub mod cut;
pub mod drawings;
pub mod files;
pub mod folders;
pub mod frames;
pub mod ground;
pub mod head;
pub mod icons;
pub mod look;
pub mod parts;
pub mod sidebar;
pub mod signs;
pub mod stickers;
pub mod still;
pub mod strip;
#[cfg(test)]
pub(crate) mod tests;
pub mod tunes;
pub mod window;
pub mod words;

use crate::making::drawn::maker::Size;
use crate::making::js;
use crate::making::letters::{is_space, trimmed};
use crate::making::theme::{Seen, Theme};
use folders::full_folder;
use glint_model::num::nearest_f64;
use ground::{ground_of, scene_of};
use head::{cased, font_of, weight_of};
use look::{Look, Room, STANDS, clipped, ink_of, look_of, moved, n, name_fill, painted, rect, shadow};
use parts::window_round;
use strip::strip_of;
use tunes::Stage;
use window::{View, window_of};
use words::{At, Fitted, Frame, REGULAR, Words, air_before, fitted, is_from_right, say, wide_of, wrapped};

/// How a poster stands: 1600 by 900, or 1080 by 1350.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    /// 1600 by 900.
    Wide,
    /// 1080 by 1350.
    Tall,
}

impl Shape {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Wide => "wide",
            Self::Tall => "tall",
        }
    }

    /// The shape that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        [Self::Wide, Self::Tall].into_iter().find(|shape| shape.name() == name)
    }
}

/// How large a poster is and where its parts are.
struct Plan {
    wide: f64,
    high: f64,
    /// How far words are from its edges.
    edge: f64,
    /// How much of its height the name can have, how large it is at most, and on how many lines.
    name_high: f64,
    name_most: f64,
    name_lines: usize,
    /// What is said under the name: how large who made it is and the line about the theme, and how wide that can be.
    by: f64,
    about: f64,
    said_wide: f64,
    about_lines: usize,
    /// Where the window begins, how high the colors at the foot are, and how large the folder is.
    left: f64,
    strip: f64,
    folder: f64,
}

const WIDE: Plan = Plan {
    wide: 1600.0,
    high: 900.0,
    edge: 64.0,
    name_high: 246.0,
    name_most: 320.0,
    name_lines: 2,
    by: 27.0,
    about: 20.0,
    said_wide: 332.0,
    about_lines: 6,
    left: 430.0,
    strip: 88.0,
    folder: 330.0,
};
const TALL: Plan = Plan {
    wide: 1080.0,
    high: 1350.0,
    edge: 60.0,
    name_high: 430.0,
    name_most: 330.0,
    name_lines: 3,
    by: 33.0,
    about: 25.0,
    said_wide: 960.0,
    about_lines: 3,
    left: 176.0,
    strip: 140.0,
    folder: 330.0,
};

/// What is `drawn`, as a picture of this size.
fn written(look: &Look, size: Size, drawn: &str) -> String {
    let [wide, high] = [size.wide, size.high].map(js::text);
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}">"#,
            "<defs>{}</defs>{}</svg>"
        ),
        wide,
        high,
        wide,
        high,
        look.defs.all(),
        drawn
    )
}

/// The words on a poster that aren't the theme's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Credits<'words> {
    /// Who made the theme. It can be empty.
    pub by: &'words str,
    /// A small line at the foot.
    pub made: &'words str,
}

/// `theme` as a picture to show around.
#[must_use]
pub fn poster(theme: &Theme, seen: &Seen, shape: Shape, words: Credits) -> String {
    let look = look_of(theme, seen);
    let (is_beside, plan) = match shape {
        Shape::Wide => (true, WIDE),
        Shape::Tall => (false, TALL),
    };
    let Plan {
        wide,
        high,
        edge,
        strip,
        ..
    } = plan;
    let foot = high - strip;
    let name = name_of(&look, &plan);
    let least = if is_beside { 72.0_f64 } else { 64.0 };
    let said = said_of(&look, &plan, words.by, name.foot + least.max(name.tail + 46.0));
    let top = if is_beside { name.foot + 34.0 } else { said.foot + 44.0 };
    let (words_right, words_foot) = if is_beside {
        (name.right + 56.0, said.foot + 32.0)
    } else {
        (wide, top + 64.0)
    };
    let stage = Stage {
        wide,
        high,
        top,
        foot,
        words_right,
        words_foot,
        said: said.room,
    };
    // The folder of a tall poster is over the sidebar, which can be at either side.
    let is_end = !is_beside && look.chosen("sidebar") == "end";
    let size = if is_beside {
        plan.folder.min(foot + 12.0 - said.foot)
    } else {
        plan.folder
    };
    let free = edge - 14.0 + (plan.folder - size) / 3.0;
    let y = foot + 40.0 - size;
    let left = if is_end { edge } else { plan.left };
    let strip_room = Room {
        x: 0.0,
        y: foot,
        wide,
        high: strip,
    };
    let drawn = [
        ground_of(&look, &stage),
        framed(
            &look,
            &stage,
            left,
            if is_beside { foot } else { y + 14.0 },
            &name.drawn,
        ),
        said.drawn,
        full_folder(&look, if is_end { wide - free - size } else { free }, y, size),
        strip_of(&look, strip_room, words.made),
    ];
    written(&look, Size { wide, high }, &drawn.concat())
}

/// How large a window is that is drawn alone.
pub const ALONE: Size = Size {
    wide: 800.0,
    high: 500.0,
};

/// Only the window, for what can be done with a drawing and not with a window that Glint draws.
#[must_use]
pub fn drawn_window(theme: &Theme, seen: &Seen) -> String {
    let look = look_of(theme, seen);
    let Size { wide, high } = ALONE;
    let is_clear = scene_of(&look).is_some();
    let behind = if is_clear {
        let stage = Stage {
            wide,
            high,
            top: 0.0,
            foot: high,
            words_right: 0.0,
            words_foot: 0.0,
            said: Room {
                x: 0.0,
                y: 0.0,
                wide: 0.0,
                high: 0.0,
            },
        };
        ground_of(&look, &stage)
    } else {
        rect(0.0, 0.0, wide, high, 0.0, &painted(&look, look.color("window"), 1.0))
    };
    let view = View {
        wide,
        high,
        free: high,
        is_clear,
    };
    let window = window_of(&look, view);
    written(&look, ALONE, &[behind, window].concat())
}

/// The `name`, and before it the window, from `left` on and over the edge of the poster at its right. Its sidebar is
/// empty from `free` on, where the folder is.
fn framed(look: &Look, stage: &Stage, left: f64, free: f64, name: &str) -> String {
    let Stage {
        wide, high, top, foot, ..
    } = *stage;
    let (across, down) = (wide - left, foot - top);
    let scale = 1.5_f64.min(down / 430.0).min(across / 690.0).max(1.14);
    let round = window_round(look) * scale;
    let is_clear = scene_of(look).is_some();
    let room = Room {
        x: left,
        y: top,
        wide: across + 90.0,
        high: down + 90.0,
    };
    let behind = [name, &shadow(look, room, round, &STANDS)].concat();
    let view = View {
        wide: across / scale,
        high: down / scale,
        free: (free - top) / scale,
        is_clear,
    };
    let behind = if is_clear {
        // What is seen through a window is neither the name nor the window's own shadow.
        let r = n(round);
        let beside = format!(
            "M0 0H{}V{}H{}a{r} {r} 0 0 0 -{r} {r}V{}H0z",
            js::text(wide),
            n(top),
            n(left + round),
            js::text(high)
        );
        clipped(look, "beside", &beside, &behind)
    } else {
        behind
    };
    let window = window_of(look, view);
    [behind, moved(left, top, scale, &window, 0.0)].concat()
}

/// The name at the top of a poster.
struct Name {
    drawn: String,
    /// Where it ends.
    foot: f64,
    right: f64,
    /// How far down it goes over what is said under it.
    tail: f64,
}

/// The name at the top, as large as it can be.
fn name_of(look: &Look, plan: &Plan) -> Name {
    let Plan { wide, edge, .. } = *plan;
    let (font, weight) = (font_of(look), weight_of(look));
    let text = cased(look, trimmed(look.word("name").unwrap_or_default()));
    let frame = Frame {
        wide: (wide - edge * 2.0) * 0.97,
        high: plan.name_high,
        most: plan.name_most,
        lines: plan.name_lines,
        font,
        weight,
    };
    let Fitted {
        lines,
        size,
        rise,
        step,
        drop,
    } = fitted(&text, frame);
    let is_right = is_from_right(&text);
    let paint = painted(look, &name_fill(look), 1.0);
    let words = Words {
        paint: Some(&paint),
        font,
        weight,
        at: if is_right { At::Right } else { At::Left },
        ..Words::sized(size)
    };
    let drawn = lines.iter().enumerate().map(|(nth, line)| {
        let x = if is_right {
            wide - edge
        } else {
            edge - air_before(line, font) * size
        };
        say(line, x, edge + rise + nearest_f64(nth) * step, words)
    });
    let drawn = drawn.collect();
    let widest = lines.iter().map(|line| wide_of(line, font, weight));
    let longest = widest.fold(f64::NEG_INFINITY, f64::max) * size;
    let last = lines.last().map_or("", String::as_str);
    let mut before = String::new();
    let has_tail = last.chars().any(|letter| {
        let is_over = wide_of(&before, font, weight) * size < plan.said_wide;
        before.push(letter);
        is_over && matches!(letter, 'g' | 'j' | 'p' | 'q' | 'y' | 'Q')
    });
    Name {
        drawn,
        foot: edge + rise + (nearest_f64(lines.len()) - 1.0) * step + drop,
        right: if is_right { wide } else { edge + longest },
        tail: if has_tail { size * 0.22 } else { 0.0 },
    }
}

/// What is said under the name of a poster.
struct Said {
    drawn: String,
    /// Where it ends.
    foot: f64,
    room: Room,
}

/// Who made it and what the theme says about itself, where that is and where it ends.
#[expect(
    clippy::float_cmp,
    reason = "a line is as large as the plan says, and there are two of those sizes"
)]
fn said_of(look: &Look, plan: &Plan, by: &str, y: f64) -> Said {
    let Plan {
        edge,
        by: large,
        about: small,
        said_wide,
        ..
    } = *plan;
    let font = look.word("font");
    let about = look.word("about").unwrap_or_default();
    let mut lines: Vec<(String, f64, f64)> = Vec::new();
    lines.extend(
        lines_of(by, large, said_wide, 2, font)
            .into_iter()
            .map(|line| (line, large, 600.0)),
    );
    let about = lines_of(about, small, said_wide, plan.about_lines, font);
    lines.extend(about.into_iter().map(|line| (line, small, REGULAR)));
    let color = ink_of(look, look.color("window"));
    let mut last = y;
    let mut before = None;
    let mut drawn = String::new();
    for (line, size, weight) in &lines {
        // Between the two there is a little more air.
        if let Some(before) = before.replace(*size) {
            last += size * if before == *size { 1.4 } else { 1.85 };
        }
        let (x, at) = if is_from_right(line) {
            (edge + said_wide, At::Right)
        } else {
            (edge, At::Left)
        };
        let words = Words {
            color: &color,
            font,
            weight: *weight,
            at,
            ..Words::sized(*size)
        };
        drawn += &say(line, x, last, words);
    }
    let high = if lines.is_empty() { 0.0 } else { last - y + large };
    let widths = lines
        .iter()
        .map(|(line, size, weight)| wide_of(line, font, *weight) * size);
    let longest = widths.fold(0.0, f64::max);
    let is_right = lines.iter().any(|(line, ..)| is_from_right(line));
    let room = Room {
        x: if is_right { edge + said_wide - longest } else { edge },
        y: y - large,
        wide: longest,
        high,
    };
    Said {
        drawn,
        foot: last,
        room,
    }
}

/// `text` on up to so many lines, none where there is no text. What is too much is left out, and one can see that.
fn lines_of(text: &str, size: f64, wide: f64, most: usize, font: Option<&str>) -> Vec<String> {
    let text = trimmed(text);
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = wrapped(text, size, wide, font);
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            let is_end = |sign: char| is_space(sign) || matches!(sign, '.' | ',' | ':' | ';');
            *last = format!("{}…", last.trim_end_matches(is_end));
        }
    }
    lines
}
