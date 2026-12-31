//! The five handles of the wheel, and what a look becomes by them: where they are when it is opened, where they are once
//! one is dragged or another rule is chosen, and which colors the window has then.

use super::own::{Own, carried, own_of};
use crate::making::chance::dice;
use crate::making::harmony::{
    Five, HARMONIES, Harmony, arranged, moved, nearest, standing, strength_of, with_strength,
};
use crate::making::modes::repainted;
use crate::making::palette::{Kind, USUAL, Wish, five_of, palette_from, wish_of};
use crate::making::theme::{Seen, Theme, side_of, style_of, with_style};
use crate::making::wheel::color_at;
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// Where the handles are, and what is made of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Handles {
    /// The five colors.
    pub five: Five,
    /// What is wished for beside them.
    pub wish: Wish,
    /// Where they were when the one that was moved last was taken. How the others go with it is reckoned from there.
    pub from: Five,
    /// The one that was moved last.
    pub held: usize,
    /// How the others go with that.
    pub harmony: &'static Harmony,
    /// The colors that the look has of its own, which go along with the five. Where all is made of the five, there are
    /// none.
    pub own: Option<Rc<Own>>,
}

/// The numbers of some of the five.
const GROUND: usize = 0;
const ACCENT: usize = 1;
const SECOND: usize = 3;
const THIRD: usize = 4;

/// With less of its color than this, nothing is seen of what becomes of the ground.
const FAINT: f64 = 25.0;

/// The handles for a look that is `seen` so on this side of it: each is where something in it has its color.
#[must_use]
pub fn handles_of(theme: &Theme, is_dark: bool, seen: &Seen) -> Handles {
    let five = five_of(seen);
    Handles {
        five,
        wish: wish_of(seen, is_dark),
        from: five,
        held: ACCENT,
        harmony: nearest(&five),
        own: None,
    }
    .with_own(theme)
}

impl Handles {
    /// The same handles, with the colors that `theme` has of its own.
    #[must_use]
    pub fn with_own(mut self, theme: &Theme) -> Self {
        self.own = Some(Rc::new(own_of(theme, &self.five, self.wish)));
        self
    }

    /// `theme` in the colors that the handles say. Where nothing else in it goes with the second or the third color,
    /// those are in the light behind the window as soon as they are moved.
    #[must_use]
    pub fn painted(&self, theme: &Theme) -> Theme {
        let Self { five, wish, .. } = self;
        let made = palette_from(five, *wish);
        let mut style = style_of(theme).clone();
        style.extend(side_of(theme, wish.is_dark).clone());
        let is_idle = |which: usize| {
            let Some(own) = &self.own else { return true };
            let goes_along = |key: &str| own.goes_with(key, which) && is_shown(key, &style);
            five[which] != own.five[which] && !own.named.keys().any(goes_along)
        };
        let has_idle = [SECOND, THIRD].into_iter().any(is_idle);
        let mut colors = match &self.own {
            Some(own) => carried(own, five, *wish),
            None => made.clone(),
        };
        if !has_idle {
            return repainted(theme, wish.is_dark, &colors);
        }
        if let Some(glow) = made.get("glow") {
            colors.set("glow", glow.clone());
        }
        let is_off = style.get("glowStrength").and_then(Json::as_f64) == Some(0.0) && self.held >= SECOND;
        let strength = is_off.then(|| ("glowStrength", Some(json!(30))));
        let light = std::iter::once(("glowFrom", Some(json!("own")))).chain(strength);
        with_style(&repainted(theme, wish.is_dark, &colors), light)
    }

    /// The handles once the one at `which` is dragged to this place on the wheel.
    #[must_use]
    pub fn dragged(&self, which: usize, across: f64, down: f64) -> Self {
        let mut from = if which == self.held { self.from } else { self.five };
        let l = from[which].l.clamp(0.05, 0.97);
        from[which].l = l;
        Self {
            five: moved(&from, which, color_at(across, down, l), self.harmony),
            wish: if which == GROUND { tinted(self.wish) } else { self.wish },
            from,
            held: which,
            ..self.clone()
        }
    }

    /// The handles where the one that was moved last is so light, from 0 to 1. It stays where it is on the wheel.
    #[must_use]
    pub fn relit(&self, l: f64) -> Self {
        let mut five = self.five;
        let held = five[self.held];
        five[self.held] = with_strength(l, held.h, strength_of(held));
        self.with_five(five)
    }

    /// The handles by another rule. The one that was moved last stays where it is.
    #[must_use]
    pub fn ruled(&self, harmony: &'static Harmony) -> Self {
        Self {
            harmony,
            ..self.with_five(standing(&self.five, self.held, harmony))
        }
    }

    /// The handles where chance has them, by the rule that is chosen. Where each moves by itself, chance has the rule
    /// too.
    #[must_use]
    pub fn thrown(&self, seed: f64) -> Self {
        let mut throws = dice(seed);
        if self.harmony.id == "together" {
            let by = throws.between(30.0, 330.0);
            return self.with_five(
                self.five
                    .map(|color| with_strength(color.l, color.h + by, strength_of(color))),
            );
        }
        let rule = if self.harmony.turns.is_empty() {
            // The rules by which some handle goes with another.
            let rules: Vec<&Harmony> = HARMONIES.iter().filter(|rule| !rule.turns.is_empty()).collect();
            throws.one_of(&rules).copied().unwrap_or(self.harmony)
        } else {
            self.harmony
        };
        let (l, h) = (throws.between(0.5, 0.8), throws.between(0.0, 360.0));
        let next = self.with_five(arranged(with_strength(l, h, throws.between(0.5, 1.0)), rule));
        let names = |own: &Rc<Own>| {
            ["window", "sheet"]
                .iter()
                .any(|key| own.named.get(key).is_some_and(|fill| !fill.is_empty()))
        };
        if self.own.as_ref().is_some_and(names) {
            return next;
        }
        // Where the look has no grounds of its own, there would be little to see of the new ones.
        Self {
            own: None,
            wish: tinted(next.wish),
            ..next
        }
    }

    /// The handles as they are, with all of the window made of them in the manner of a kind.
    #[must_use]
    pub fn in_kind(&self, kind: &Kind) -> Self {
        Self {
            wish: self.wish.with(kind.wish),
            own: None,
            ..self.clone()
        }
    }

    fn with_five(&self, five: Five) -> Self {
        Self {
            five,
            from: five,
            ..self.clone()
        }
    }
}

/// Whether something in a look of this `style` has the color `key`: that of the weather is only seen where there is
/// some.
fn is_shown(key: &str, style: &Theme) -> bool {
    let says = |option: &str| style.get(option).and_then(Json::as_str);
    match key {
        "glow" => says("glowFrom") == Some("own"),
        "patternColor" => says("pattern").unwrap_or("none") != "none",
        "weatherColor" => says("weather").unwrap_or("none") != "none",
        _ => true,
    }
}

/// `wish` with so much of the ground's color that it is seen.
fn tinted(wish: Wish) -> Wish {
    if wish.tint < FAINT {
        Wish {
            tint: USUAL.tint,
            ..wish
        }
    } else {
        wish
    }
}
