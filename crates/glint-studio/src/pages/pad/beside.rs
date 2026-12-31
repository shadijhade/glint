//! How large the pad and the paint box under it are, and the strip that both leave free on their right. The scroll bar
//! of the page lies there, in every language, and what is drawn or chosen with the pointer has to keep clear of it.

use crate::making::js::{round, smaller};

/// How many pixels are drawn on from side to side. In a wide panel they are no larger, so that all stays in sight.
pub const WIDE: f64 = 448.0;

/// What part of the width of a picture is free.
const FREE: f64 = 1.0 / 20.0;

/// How many pixels are free beside what is drawn, when that is so `wide`.
#[must_use]
pub fn free_beside(wide: f64) -> f64 {
    round((wide * FREE) / (1.0 - FREE))
}

/// Where on the whole picture that is which is so far `across` what is drawn, from 0 to 1.
#[must_use]
pub fn on_picture(across: f64) -> f64 {
    across * (1.0 - FREE)
}

/// Where on what is drawn that is which is so far `across` the whole picture.
#[must_use]
pub fn on_drawn(across: f64) -> f64 {
    smaller(1.0, across / (1.0 - FREE))
}
