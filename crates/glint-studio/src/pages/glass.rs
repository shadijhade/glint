//! Ways to have parts of the window made of glass, which shows what is behind it. Glint's own small windows show them,
//! as nobody else can bend a picture as it does.

use super::studio::Studio;
use super::ways::Kind;
use super::work::How;
use crate::does;
use crate::english;
use crate::making::chance::new_seed;
use crate::making::drawn::dressed::dressed;
use crate::making::drawn::lights::LIGHTS;
use crate::making::drawn::maker::Use;
use crate::making::record::Record;
use crate::making::theme::{Theme, drawings_of, side_of, style_of};
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, ui};
use crate::sdk::words::say;
use crate::t;
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// The ways to have it.
#[must_use]
pub fn glass() -> Kind {
    Kind {
        id: "glass-ways",
        of: &["glass", "glassKind", "glassTint"],
        ways: vec![
            (
                english!("Drops of water"),
                json!({ "glass": "floats", "glassKind": "clear", "glassTint": 5 }),
            ),
            (
                english!("Window panes"),
                json!({ "glass": "panels", "glassKind": "clear", "glassTint": 20 }),
            ),
            (
                english!("Frosted glass"),
                json!({ "glass": "panels", "glassKind": "soft", "glassTint": 30 }),
            ),
            (
                english!("Milk glass"),
                json!({ "glass": "panels", "glassKind": "thick", "glassTint": 45 }),
            ),
            (
                english!("Like Windows' menus"),
                json!({ "glass": "floats", "glassKind": "acrylic", "glassTint": 55 }),
            ),
            (
                english!("All of glass"),
                json!({ "glass": "all", "glassKind": "soft", "glassTint": 25 }),
            ),
            (english!("No glass"), json!({})),
            (
                english!("Ice"),
                json!({ "glass": "all", "glassKind": "clear", "glassTint": 15 }),
            ),
            (
                english!("Fog"),
                json!({ "glass": "all", "glassKind": "acrylic", "glassTint": 35 }),
            ),
            (
                english!("Bottle glass"),
                json!({ "glass": "panels", "glassKind": "soft", "glassTint": 75 }),
            ),
            (
                english!("A thick pane"),
                json!({ "glass": "all", "glassKind": "thick", "glassTint": 40 }),
            ),
            (
                english!("Barely there"),
                json!({ "glass": "floats", "glassKind": "soft", "glassTint": 10 }),
            ),
        ],
        picture: Rc::new(|look, is_dark| {
            let picture = looks::picture(&look, is_dark, Shows::List);
            Box::pin(async move { Ok(picture) })
        }),
        detail: None,
    }
}

/// A light for behind the glass, as long as there is nothing to see through it.
#[must_use]
pub fn behind_glass(studio: &Studio) -> Vec<Block> {
    let work = studio.work();
    let theme = work.theme();
    let glass = style_of(&theme).get("glass").and_then(Json::as_str).unwrap_or("none");
    if glass == "none" || has_scene(&theme, work.is_dark()) {
        return Vec::new();
    }
    let lights = does!(
        [work] || {
            let light = LIGHTS.draw(Use::Scene, new_seed(), &Record::new());
            let lit = |theme: &Theme| dressed(theme, Use::Scene, &light, None);
            work.change(say(LIGHTS.label), lit, How::default()).await
        }
    );
    vec![
        ui::text(t!("Glass shows what is behind it, and there is little to see yet")),
        ui::button(t!("Put soft lights behind it"), lights)
            .icon("sun-dim")
            .into(),
    ]
}

/// Whether `theme` has a picture behind its window, and not in the head alone.
fn has_scene(theme: &Theme, is_dark: bool) -> bool {
    let style = style_of(theme);
    let is_nothing = style.get("sceneStrength").and_then(Json::as_f64) == Some(0.0);
    let is_for_head = style.get("headCover").and_then(Json::as_str) == Some("scene");
    let is_in_head = is_for_head && !drawings_of(theme).keys().any(|name| name.starts_with("head"));
    let scene = side_of(theme, is_dark).get("scene").or_else(|| style.get("scene"));
    let scene = scene.and_then(Json::as_str).unwrap_or("none");
    scene != "none" && !is_nothing && !is_in_head
}
