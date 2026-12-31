//! Ways to have parts of the window made of glass, which shows what is behind it. Glint's own small windows show them,
//! as nobody else can bend a picture as it does.

use super::added::with_added;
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
        of: &["glass", "glassKind", "glassTint", "material", "materials"],
        ways: with_added(first_glass(), || [ground_glass(), other_materials()].concat()),
        picture: Rc::new(|look, is_dark| {
            let picture = looks::picture(&look, is_dark, Shows::List);
            Box::pin(async move { Ok(picture) })
        }),
        detail: None,
    }
}

fn first_glass() -> Vec<(&'static str, Json)> {
    vec![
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
    ]
}

/// Glass of a kind and with so much of its own color, that is ground as `material` says.
fn ground(glass: &str, kind: &str, tint: u8, material: &Json) -> Json {
    json!({ "glass": glass, "glassKind": kind, "glassTint": tint, "material": material })
}

/// Glass that is ground in a way of its own.
fn ground_glass() -> Vec<(&'static str, Json)> {
    vec![
        // For translators: a kind of glass that parts of the window are made of: cut as crystal glasses are.
        (
            english!("Cut crystal"),
            ground(
                "panels",
                "clear",
                10,
                &json!({
                    "bevelProfile": "chamferFlat", "bevelDepth": 28, "refraction": 30, "dispersion": 30,
                    "rimIntensity": 150,
                }),
            ),
        ),
        // For translators: a kind of glass that parts of the window are made of: thin and in all colors.
        (
            english!("Soap bubble"),
            ground(
                "panels",
                "clear",
                5,
                &json!({
                    "finish": "iridescent", "refraction": 25, "dispersion": 45, "rimIntensity": 160,
                }),
            ),
        ),
        // For translators: what parts of the window are made of: metal with fine scratches.
        (
            english!("Brushed steel"),
            ground(
                "panels",
                "acrylic",
                60,
                &json!({
                    "finish": "brushedMetal", "saturation": 60, "rimIntensity": 130,
                }),
            ),
        ),
        // For translators: what parts of the window are made of: thin paper with fibers in it.
        (
            english!("Rice paper"),
            ground(
                "all",
                "acrylic",
                60,
                &json!({ "finish": "paperFiber", "blur": 30, "causticShadow": 0 }),
            ),
        ),
        // For translators: a kind of glass that parts of the window are made of: hollow, so that it makes things smaller.
        (
            english!("Hollow lens"),
            ground(
                "panels",
                "clear",
                5,
                &json!({
                    "bevelProfile": "concaveLens", "bevelDepth": 48, "refraction": 40, "blur": 2,
                }),
            ),
        ),
        // For translators: a kind of glass whose edges shine where the pointer is.
        (
            english!("Light from the pointer"),
            ground(
                "panels",
                "soft",
                25,
                &json!({ "lightMode": "pointer", "rimIntensity": 190, "rimWidth": 26 }),
            ),
        ),
        // For translators: a kind of glass that parts of the window are made of: ice with frost on it.
        (
            english!("Frozen pond"),
            ground(
                "all",
                "soft",
                30,
                &json!({ "finish": "frostedCrystal", "blur": 34, "saturation": 140 }),
            ),
        ),
    ]
}

/// More of it, and what looks like another material.
fn other_materials() -> Vec<(&'static str, Json)> {
    vec![
        // For translators: what parts of the window are made of: something soft and colorful to eat.
        (
            english!("Jelly"),
            ground(
                "panels",
                "soft",
                40,
                &json!({
                    "bevelProfile": "quarterCircle", "bevelDepth": 40, "saturation": 260, "causticShadow": 80,
                }),
            ),
        ),
        // For translators: a kind of glass with two ridges at its edge that split light into its colors.
        (
            english!("Prism"),
            ground(
                "panels",
                "thick",
                15,
                &json!({
                    "bevelProfile": "doubleRidge", "bevelDepth": 36, "refraction": 34, "dispersion": 45,
                    "rimIntensity": 170,
                }),
            ),
        ),
        (
            english!("Linen"),
            ground(
                "panels",
                "acrylic",
                65,
                &json!({ "finish": "linen", "blur": 24, "rimIntensity": 40 }),
            ),
        ),
        // For translators: a kind of glass that parts of the window are made of: dark and gray.
        (
            english!("Smoked glass"),
            ground(
                "all",
                "soft",
                65,
                &json!({ "saturation": 30, "blur": 20, "rimIntensity": 70 }),
            ),
        ),
        // For translators: a kind of glass of which one sees nothing but the edges.
        (
            english!("Only its edges"),
            ground(
                "panels",
                "clear",
                0,
                &json!({
                    "refraction": 0, "blur": 0, "rimIntensity": 200, "rimWidth": 10,
                }),
            ),
        ),
    ]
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
