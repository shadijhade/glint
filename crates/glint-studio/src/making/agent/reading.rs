//! Which words of a window are hard to read because something is drawn behind them. The colors alone don't tell that: it is
//! measured in a picture of the window without its words, where each of them stands.

use super::desk::Desk;
use super::said::quoted_all;
use super::window::{Said, Unsaid, Written, unsaid_in};
use crate::making::drawn::dressed::{SIDES, Side};
use crate::making::poster::drawings::{box_of, drawing_for};
use crate::making::poster::look::{Room, look_of};
use crate::making::theme::{Sides, Theme};
use crate::making::{js, math};
use crate::sdk::fault::Done;
use crate::sdk::picture::Pixels;
use crate::sdk::run;
use crate::sdk::talk::Going;
use glint_model::num::{nearest_f64, saturating_usize};
use std::sync::LazyLock;

/// Words that something lies behind.
#[derive(Debug, Clone, PartialEq)]
pub struct Weak {
    /// The part of the window that they are in.
    pub part: String,
    /// The words.
    pub text: String,
    /// The contrast where it is worst.
    pub ratio: f64,
    /// What it should be.
    pub least: f64,
    /// From where in the window it is so.
    pub from: f64,
    /// And up to where.
    pub to: f64,
}

/// How bright each amount of red, green or blue is.
static LIGHT: LazyLock<Vec<f64>> = LazyLock::new(|| {
    let each = (0_u8..=255).map(|much| {
        let share = f64::from(much) / 255.0;
        if share <= 0.04045 {
            share / 12.92
        } else {
            math::pow((share + 0.055) / 1.055, 2.4)
        }
    });
    each.collect()
});

fn light_of([red, green, blue]: [u8; 3]) -> f64 {
    let light = |much: u8| LIGHT.get(usize::from(much)).copied().unwrap_or(f64::NAN);
    light(red) * 0.2126 + light(green) * 0.7152 + light(blue) * 0.0722
}

fn ratio_of(one: f64, other: f64) -> f64 {
    (js::larger(one, other) + 0.05) / (js::smaller(one, other) + 0.05)
}

/// The contrast that words need. It is less where they are large, and where they stand back: Glint itself leaves no more
/// to those where a drawing is behind them.
fn least_for(Said { written, is_quiet }: &Said) -> f64 {
    let Written { size, weight, .. } = written;
    if *is_quiet || *size >= 24.0 || (*size >= 18.5 && *weight >= 700.0) {
        3.0
    } else {
        4.5
    }
}

/// So much less than they need is told: a little less is seen by nobody, and in Glint a window is never quite as here.
const MUCH_LESS: f64 = 0.87;
/// And so much less than most of the word has: where it is the same all over, the colors are too much alike.
const THAN_THE_REST: f64 = 0.8;

/// What a `share` of `all` is less than.
fn under(all: &mut [f64], share: f64) -> f64 {
    all.sort_by(f64::total_cmp);
    let at = saturating_usize((nearest_f64(all.len()) * share).floor());
    let at = at.min(all.len().saturating_sub(1));
    all.get(at).copied().unwrap_or(f64::NAN)
}

/// The red, the green and the blue of a color that is written as "#rrggbb".
fn parts_of(color: &str) -> Option<[u8; 3]> {
    let digits = color.strip_prefix('#')?;
    let part = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// Which of its words something in this picture of a window makes hard to read.
#[must_use]
pub fn weak_in(unsaid: &Unsaid, pixels: &Pixels) -> Vec<Weak> {
    let scale = nearest_f64(pixels.width) / unsaid.wide;
    unsaid
        .words
        .iter()
        .filter_map(|said| weak_of(said, pixels, scale))
        .collect()
}

/// What makes these words hard to read, if something does, in a picture that is so many times as large as the window.
fn weak_of(said: &Said, pixels: &Pixels, scale: f64) -> Option<Weak> {
    let Pixels { width, height, data } = pixels;
    let Written {
        text,
        part,
        room,
        color,
        ..
    } = &said.written;
    let within = |at: f64, most: usize| {
        let at = js::round(js::smaller(nearest_f64(most), js::larger(0.0, at * scale)));
        saturating_usize(at)
    };
    let own = light_of(parts_of(color)?);
    let (top, foot) = (within(room.y, *height), within(room.y + room.high, *height));
    let (left, right) = (within(room.x, *width), within(room.x + room.wide, *width));
    let least = least_for(said);
    let ratio_at = |across: usize, down: usize| {
        let at = (down * width + across) * 4;
        match data.get(at..at + 3) {
            Some([red, green, blue]) => ratio_of(own, light_of([*red, *green, *blue])),
            _ => f64::NAN,
        }
    };
    let column = |across: usize| (top..foot).map(|down| ratio_at(across, down)).collect::<Vec<f64>>();
    let mut columns: Vec<Vec<f64>> = (left..right).map(column).collect();
    let mut all = columns.concat();
    if all.is_empty() {
        return None;
    }
    let (ratio, usual) = (under(&mut all, 0.05), under(&mut all, 0.9));
    if ratio >= least * MUCH_LESS || ratio > usual * THAN_THE_REST {
        return None;
    }
    let end = columns.len() - 1;
    let low: Vec<usize> = columns
        .iter_mut()
        .enumerate()
        .filter_map(|(across, column)| (under(column, 0.2) < least * MUCH_LESS).then_some(across))
        .collect();
    let at = |across: usize| nearest_f64(left + across) / scale;
    Some(Weak {
        part: (*part).to_owned(),
        text: text.clone(),
        ratio,
        least,
        from: at(low.first().copied().unwrap_or(0)),
        to: at(low.last().copied().unwrap_or(end) + 1),
    })
}

/// How a header's drawing lies in the window: it is as high as the header, and kept at its end.
struct InHead {
    across: f64,
    down: f64,
    head: Room,
}

impl InHead {
    /// How the drawing of this side's header lies there, if it has one of its own.
    fn of(theme: &Theme, sides: &Sides, side: Side, head: Room) -> Option<Self> {
        let look = look_of(theme, sides.of(side.is_dark()));
        let covers = look.style.get("headCover").and_then(serde_json::Value::as_str);
        let own = drawing_for(&look, "head").filter(|own| !own.is_empty() && covers == Some("scene"))?;
        let (across, down) = box_of(own);
        (head.high != 0.0).then_some(Self { across, down, head })
    }

    /// Where the drawing has what is at `x` in the window.
    fn at(&self, x: f64) -> f64 {
        let Self { across, down, head } = self;
        across - ((head.x + head.wide - x) * down) / head.high
    }
}

/// The words of one part of the window, in a line that says where something lies behind them.
fn line_of(place: &str, mut all: Vec<&Weak>, inside: Option<&InHead>) -> String {
    all.sort_by(|one, other| (one.ratio / one.least).total_cmp(&(other.ratio / other.least)));
    let Some(worst) = all.first() else {
        return String::new();
    };
    let names: Vec<&str> = all.iter().take(3).map(|weak| weak.text.as_str()).collect();
    let more = match all.len().saturating_sub(3) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let [from, to] = [worst.from, worst.to].map(|x| js::text(js::round(inside.map_or(x, |inside| inside.at(x)))));
    let whole = if inside.is_some() {
        "the drawing “head”"
    } else {
        "the window"
    };
    format!(
        "{place}: {}{more}: {}, and needs {}, at x {from} to {to} of {whole}",
        quoted_all(&names),
        js::fixed(worst.ratio, 1),
        js::text(worst.least)
    )
}

/// Which words are hard to read because something is drawn behind them, on both sides of a theme. The header is also
/// looked at where there is little room for it, as names run farther into its drawing there.
///
/// # Errors
///
/// When there are no pixels of a picture.
pub async fn covered(
    theme: &Theme,
    sides: &Sides,
    pixels_of: impl Fn(&str) -> Going<Done<Pixels>>,
) -> Done<Vec<String>> {
    let sights = SIDES.into_iter().flat_map(|side| [(side, false), (side, true)]);
    let pictures: Vec<_> = sights
        .map(|(side, is_narrow)| {
            let is_dark = side.is_dark();
            (side, is_narrow, unsaid_in(theme, is_dark, sides.of(is_dark), is_narrow))
        })
        .collect();
    let works = pictures.iter().map(|(.., picture)| pixels_of(&picture.svg)).collect();
    let all = run::all(works).await.into_iter().collect::<Done<Vec<Pixels>>>()?;
    let mut lines = Vec::new();
    for ((side, is_narrow, picture), pixels) in pictures.iter().zip(&all) {
        let weak = weak_in(picture, pixels);
        let mut parts: Vec<&str> = Vec::new();
        for one in &weak {
            if !parts.contains(&one.part.as_str()) {
                parts.push(&one.part);
            }
        }
        for part in parts {
            let is_head = part == "the header";
            if *is_narrow && !is_head {
                continue;
            }
            let small = if *is_narrow { " of a small window" } else { "" };
            let place = format!("{}, {part}{small}", side.name());
            let inside = is_head.then(|| InHead::of(theme, sides, *side, picture.head)).flatten();
            let those = weak.iter().filter(|one| one.part == part).collect();
            lines.push(line_of(&place, those, inside.as_ref()));
        }
    }
    Ok(lines)
}

/// The same of the look that is being made. Nothing is told where Glint can't make the pictures for it.
pub async fn lost(desk: &dyn Desk) -> Vec<String> {
    let work = desk.work();
    let (theme, sides) = (work.theme(), work.sides());
    let covered = covered(&theme, &sides, |svg| desk.pixels(svg)).await;
    covered.unwrap_or_default()
}
