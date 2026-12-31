//! A few looks on one sheet, each as a small window with its number, to choose from.

use crate::making::js;
use crate::making::letters::is_word;
use crate::making::poster::look::{filled, n, rect};
use crate::making::poster::words::{Words, say};
use glint_model::num::nearest_f64;
use std::fmt::Write as _;

/// How many are side by side, how wide each is with the air before it, and how high its number is written.
const ACROSS: usize = 2;
const STEP: f64 = 624.0;
const AIR: f64 = 12.0;
const LINE: f64 = 26.0;

/// A window as it is drawn alone, how large it is, and what it is called.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// The window.
    pub svg: String,
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// Its name.
    pub name: String,
}

/// `drawn` with `first` before each name that is given or called in it, so that it can stand beside others that have
/// the same names.
#[must_use]
pub fn apart(drawn: &str, first: &str) -> String {
    let mut made = String::with_capacity(drawn.len() + drawn.len() / 16);
    for part in drawn.split_inclusive(['"', '#']) {
        made.push_str(part);
        let before = made.strip_suffix("id=\"");
        let is_given = before.is_some_and(|before| !before.ends_with(is_word));
        if is_given || made.ends_with("url(#") || made.ends_with("href=\"#") {
            made.push_str(first);
        }
    }
    made
}

/// All of them on one sheet, and how large that is.
#[must_use]
pub fn several_in(windows: &[Window]) -> (String, f64, f64) {
    let (wide, high) = windows.first().map_or((1.0, 1.0), |first| (first.wide, first.high));
    let across = STEP - AIR * 1.5;
    let down = (across * high) / wide;
    let rows = nearest_f64(windows.len().div_ceil(ACROSS));
    let all = (STEP * nearest_f64(ACROSS), js::round(rows * (down + LINE + AIR) + AIR));
    let mut drawn = rect(0.0, 0.0, all.0, all.1, 0.0, &filled("#55585e", 1.0));
    for (nth, Window { svg, name, .. }) in windows.iter().enumerate() {
        let x = AIR + nearest_f64(nth % ACROSS) * (STEP - AIR / 2.0);
        let y = AIR + nearest_f64(nth / ACROSS) * (down + LINE + AIR);
        let at = format!(
            r#"x="{}" y="{}" width="{}" height="{}""#,
            n(x),
            n(y + LINE),
            n(across),
            n(down)
        );
        let words = Words {
            color: "#ffffff",
            weight: 600.0,
            ..Words::sized(15.0)
        };
        drawn += &say(&format!("{}  {name}", nth + 1), x + 2.0, y + 18.0, words);
        let own = apart(svg, &format!("w{nth}-"));
        let from = own.find("viewBox").unwrap_or_default();
        let _ = write!(drawn, "<svg {at} {}", own.get(from..).unwrap_or_default());
    }
    let (wide, high) = (js::text(all.0), js::text(all.1));
    let size = format!(r#"width="{wide}" height="{high}" viewBox="0 0 {wide} {high}""#);
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}>{drawn}</svg>"#);
    (svg, all.0, all.1)
}
