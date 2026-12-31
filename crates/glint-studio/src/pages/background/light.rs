//! The light behind the window, what falls through it, and what lies over all of it like a film.

use super::small::bare;
use super::views::small;
use crate::english;
use crate::making::drawn::maker::Use;
use crate::pages::ways::{Kind, Says};
use crate::sdk::looks::Shows;
use serde_json::json;
use std::rc::Rc;

/// The ways to have it.
#[must_use]
pub fn lights() -> Kind {
    // A pattern would lie over all light and all weather in a tile so small.
    let cover = small(Shows::Cover, Says::new().with("pattern", Some(json!("none"))));
    Kind {
        id: "light-ways",
        of: &[
            "glowFrom",
            "glowShape",
            "glowStrength",
            "weather",
            "weatherStrength",
            "film",
        ],
        ways: vec![
            (
                english!("Under a lamp"),
                json!({ "glowShape": "lamp", "glowStrength": 85 }),
            ),
            (
                english!("Rainy evening"),
                json!({ "glowShape": "lamp", "glowStrength": 40, "weather": "rain", "weatherStrength": 80 }),
            ),
            (
                english!("Sun on the horizon"),
                json!({ "glowShape": "horizon", "glowStrength": 90 }),
            ),
            (
                english!("Snowfall"),
                json!({ "glowShape": "horizon", "glowStrength": 35, "weather": "snow", "weatherStrength": 80 }),
            ),
            (
                english!("All aglow"),
                json!({ "glowShape": "whole", "glowStrength": 80 }),
            ),
            (
                english!("Under water"),
                json!({ "glowShape": "corners", "glowStrength": 60, "weather": "bubbles", "weatherStrength": 75 }),
            ),
            (
                english!("By the fire"),
                json!({ "glowShape": "horizon", "glowStrength": 75, "weather": "embers", "weatherStrength": 85 }),
            ),
            (
                english!("Clear night"),
                json!({ "glowStrength": 25, "weather": "stars", "weatherStrength": 80 }),
            ),
            (
                english!("From two corners"),
                json!({ "glowShape": "corners", "glowStrength": 85 }),
            ),
            (
                english!("Falling petals"),
                json!({ "glowStrength": 60, "weather": "petals", "weatherStrength": 80 }),
            ),
            (
                english!("Old screen"),
                json!({ "glowStrength": 20, "weather": "code", "weatherStrength": 70, "film": "scan" }),
            ),
            (
                english!("Dark edges"),
                json!({ "glowShape": "lamp", "glowStrength": 55, "film": "vignette" }),
            ),
            (
                english!("Fireflies"),
                json!({ "glowShape": "horizon", "glowStrength": 30, "weather": "fireflies", "weatherStrength": 90 }),
            ),
            (english!("No light"), json!({ "glowStrength": 0 })),
            (
                english!("Falling leaves"),
                json!({ "glowShape": "lamp", "glowStrength": 55, "weather": "leaves", "weatherStrength": 80 }),
            ),
            (
                english!("Old film"),
                json!({ "glowShape": "corners", "glowStrength": 45, "film": "grain" }),
            ),
            (english!("From one corner"), json!({ "glowStrength": 95 })),
            (
                english!("Silent snow"),
                json!({ "glowStrength": 0, "weather": "snow", "weatherStrength": 50, "film": "vignette" }),
            ),
        ],
        picture: Rc::new(move |look, is_dark| cover(bare(&look, Use::Scene), is_dark)),
        detail: None,
    }
}
