//! The drawings that were made since the studio was opened: what each was made with, so that it can be made otherwise.

use crate::making::chance::hash_of;
use crate::making::drawn::dressed::dressed;
use crate::making::drawn::maker::{Maker, Use};
use crate::making::record::Record;
use crate::making::theme::{Theme, drawings_of, side_key, side_of, style_of};
use crate::pages::work::Work;
use crate::sdk::fault::Done;
use crate::sdk::looks;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::HashMap;

/// What a drawing is made with.
#[derive(Debug, Clone)]
pub struct Made {
    /// What makes it.
    pub maker: &'static Maker,
    /// What it is for.
    pub what: Use,
    /// What its chance begins with.
    pub seed: f64,
    /// What its sliders say.
    pub values: Record<f64>,
}

impl Made {
    /// Whether it is by this `maker`.
    #[must_use]
    pub fn is_by(&self, maker: &Maker) -> bool {
        self.maker.id == maker.id
    }
}

/// Knows all drawings that it has made.
#[derive(Default)]
pub struct Easel(RefCell<HashMap<u32, Made>>);

impl Easel {
    /// `theme` with the drawing that is made so.
    #[must_use]
    pub fn put(&self, theme: &Theme, made: &Made) -> Theme {
        let drawing = made.maker.draw(made.what, made.seed, &made.values);
        self.0.borrow_mut().insert(hash_of(&drawing), made.clone());
        dressed(theme, made.what, &drawing, None)
    }

    /// What the drawing for `what` in `theme` was made with, if it is one of these and is seen.
    #[must_use]
    pub fn found(&self, theme: &Theme, what: Use, is_dark: bool) -> Option<Made> {
        let drawing = drawing_in(theme, what, is_dark).filter(|_| is_shown(theme, what, is_dark))?;
        self.0.borrow().get(&hash_of(drawing)).cloned()
    }

    /// Learns how Glint writes the drawing for `what` that the window has now. Glint writes each drawing anew, and the
    /// look comes back with those once one of its own options was changed.
    pub async fn learns(&self, work: &Work, what: Use) -> Done {
        let made = self.found(&work.theme(), what, work.is_dark());
        let looks::Now { theme, is_dark } = looks::now().await?;
        if let (Some(made), Some(drawing)) = (made, drawing_in(&theme, what, is_dark)) {
            self.0.borrow_mut().insert(hash_of(drawing), made);
        }
        Ok(())
    }
}

/// The drawing of its own that `theme` has for `what` on this side.
fn drawing_in(theme: &Theme, what: Use, is_dark: bool) -> Option<&str> {
    let drawings = drawings_of(theme);
    let own = format!("{}-{}", what.name(), side_key(is_dark));
    let drawing = drawings.get(&own).or_else(|| drawings.get(what.name()))?;
    drawing.as_str().filter(|drawing| !drawing.is_empty())
}

/// Whether a drawing of the theme's own is what `theme` has for `what`.
fn is_shown(theme: &Theme, what: Use, is_dark: bool) -> bool {
    let style = style_of(theme);
    let is = |value: Option<&Json>, one: &str| value.and_then(Json::as_str) == Some(one);
    if what == Use::Head {
        return is(style.get("headCover"), "scene") && !is(style.get("head"), "hidden");
    }
    let own = side_of(theme, is_dark).get(what.name());
    is(own.or_else(|| style.get(what.name())), "own")
}
