//! A window while it is drawn: how large it is, and the colors of its parts.

use super::layout::Noted;
use super::tones::{Tone, Tones, tones_of};
use crate::making::poster::carved::joins_tabs;
use crate::making::poster::look::{Look, look_of};
use crate::making::theme::{Seen, Theme};
use std::cell::RefCell;
use std::rc::Rc;

/// How wide the window is that is drawn: as small as many have it, so that nothing is counted on that they don't see.
pub const WIDE: f64 = 1040.0;
/// How high it is.
pub const HIGH: f64 = 660.0;

/// What is of glass and lies right on the window.
#[derive(Debug, Clone)]
pub struct Pane {
    /// The way round it.
    pub way: String,
    /// Its shadow.
    pub shade: String,
}

/// A window while it is drawn. All that are made from one have the same notes.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The theme as it is drawn from.
    pub look: Look,
    /// The colors of its parts.
    pub tones: Rc<Tones>,
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// What is in Glint's own window and only hinted at here, in words for who looks at the picture.
    hinted: Rc<RefCell<Vec<String>>>,
    /// What is of glass and lies right on the window.
    pub panes: Rc<RefCell<Vec<Pane>>>,
    /// Where words are noted that are left out of the picture, if they are.
    pub noted: Option<Rc<RefCell<Noted>>>,
}

impl Frame {
    /// The same window in another size.
    #[must_use]
    pub fn sized(&self, wide: f64, high: f64) -> Self {
        Self {
            wide,
            high,
            ..self.clone()
        }
    }

    /// Notes what is in Glint's own window and only hinted at here.
    pub fn hint(&self, what: impl Into<String>) {
        let what = what.into();
        let mut hinted = self.hinted.borrow_mut();
        if !hinted.contains(&what) {
            hinted.push(what);
        }
    }

    /// All that was noted so, in its order.
    #[must_use]
    pub fn hinted(&self) -> Vec<String> {
        self.hinted.borrow().clone()
    }
}

/// What there is to know to draw one side of `theme`, whose colors Glint has `seen`.
#[must_use]
pub fn frame_of(theme: &Theme, is_dark: bool, seen: &Seen, wide: f64, high: f64) -> Frame {
    let own = look_of(theme, seen);
    // Glass has an edge all round it, so no tab goes on into a sheet of it: they are over it then.
    // One with a shape of its own is no part of anything either.
    let is_loose = (own.chosen("glass") == "all" && own.chosen("sheet") != "open") || !joins_tabs(&own);
    let is_over = is_loose && own.chosen("tabs") == "folder";
    let own = if is_over { own.with("tabs", "top") } else { own };
    let look = Look { is_dark, ..own };
    Frame {
        tones: Rc::new(tones_of(&look)),
        look,
        wide,
        high,
        hinted: Rc::default(),
        panes: Rc::default(),
        noted: None,
    }
}

/// The look of `frame` with the colors of one part of the window, for what is drawn on it.
#[must_use]
pub fn look_in(frame: &Frame, tone: &Tone) -> Look {
    look_on(&frame.look, tone)
}

/// `look` with the colors of one part of the window.
#[must_use]
pub fn look_on(look: &Look, tone: &Tone) -> Look {
    let second = look
        .color("accent")
        .split(" to ")
        .nth(1)
        .filter(|second| !second.is_empty());
    let accent = match second {
        Some(second) => format!("{} to {second}", tone.accent),
        None => tone.accent.clone(),
    };
    let mut seen = (*look.seen).clone();
    for (key, color) in [
        ("text", &tone.text),
        ("quiet", &tone.quiet),
        ("folder", &tone.folder),
        ("panel", &tone.panel),
        ("window", &tone.round),
        ("sheet", &tone.ground),
        ("accent", &accent),
    ] {
        seen.set(key, color.clone());
    }
    Look {
        seen: Rc::new(seen),
        ..look.clone()
    }
}
