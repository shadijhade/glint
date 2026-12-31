//! What is behind everything on a poster: the scene or the pattern that a theme has drawn itself, or large shapes in its
//! colors.

use super::cut::boxed;
use super::drawings::{Use, box_of, drawing_for, placed};
use super::look::{DOWN, Look, Room, STANDS, edge_of, lined, n, painted, path, rect, round_of, shaded, shadow};
use super::tunes::{Stage, shapes_of};
use crate::making::color::middle;
use crate::making::drawn::maker::Size;
use crate::making::js;

/// The scene that a theme has drawn itself, if it shows one.
#[must_use]
pub fn scene_of(look: &Look) -> Option<&str> {
    if look.chosen("scene") == "own" {
        drawing_for(look, "scene")
    } else {
        None
    }
}

/// The ground of a poster, all over it.
#[must_use]
pub fn ground_of(look: &Look, stage: &Stage) -> String {
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide: stage.wide,
        high: stage.high,
    };
    let under = rect(
        0.0,
        0.0,
        all.wide,
        all.high,
        0.0,
        &painted(look, look.color("window"), 1.0),
    );
    let own = if look.chosen("pattern") == "own" {
        drawing_for(look, "pattern")
    } else {
        None
    };
    let pattern = own.filter(|pattern| !pattern.is_empty());
    let over = match pattern {
        Some(pattern) => tiled(look, pattern, stage),
        None => ruled(look, stage),
    };
    if let Some(scene) = scene_of(look).filter(|scene| !scene.is_empty()) {
        let used = Use {
            name: "scene",
            color: &look.accent(),
            fit: "xMidYMax slice",
            ..Use::default()
        };
        let drawn = faint(placed(look, scene, all, used), look.level("sceneStrength"));
        return [under, drawn, over, veil(look, stage)].concat();
    }
    if pattern.is_some() {
        [under, over, panel(look, stage)].concat()
    } else {
        [under, shapes_of(look, stage), over].concat()
    }
}

/// Something as plain as the theme says, from 0 to 100.
fn faint(drawn: String, much: f64) -> String {
    if !drawn.is_empty() && much < 100.0 {
        format!(r#"<g opacity="{}">{drawn}</g>"#, js::text(much / 100.0))
    } else {
        drawn
    }
}

/// Some of the window's color over a scene: where the name is, and more of it round the small words.
fn veil(look: &Look, stage: &Stage) -> String {
    let Stage { wide, top, said, .. } = *stage;
    let color = middle(look.color("window"));
    let thin = shaded(
        look,
        &[(0.0, &color, 0.3), (0.7, &color, 0.2), (1.0, &color, 0.0)],
        DOWN,
    );
    let stops = [("0", "0.62"), ("0.5", "0.5"), ("1", "0")]
        .map(|(at, much)| format!(r#"<stop offset="{at}" stop-color="{color}" stop-opacity="{much}"/>"#));
    look.defs.set(
        "calm",
        format!(r#"<radialGradient id="calm">{}</radialGradient>"#, stops.concat()),
    );
    let (aside, over) = (said.wide * 0.35, said.high * 0.6);
    let calm = if said.high > 0.0 {
        rect(
            said.x - aside,
            said.y - over,
            said.wide + aside * 2.0,
            said.high + over * 2.0,
            0.0,
            r#"fill="url(#calm)""#,
        )
    } else {
        String::new()
    };
    [rect(0.0, 0.0, wide, top, 0.0, &thin), calm].concat()
}

// ---------------------------------------------------------------------------------------------- Patterns

/// The theme's own tile, as large as it is worth looking at.
fn tiled(look: &Look, pattern: &str, stage: &Stage) -> String {
    let (across, down) = box_of(pattern);
    let least = 128.0 / across;
    let scale = if across > 200.0 {
        1.5
    } else if least < 2.0 {
        2.0
    } else {
        least
    };
    let room = Room {
        x: 0.0,
        y: 0.0,
        wide: across * scale,
        high: down * scale,
    };
    let used = Use {
        name: "tile",
        color: look.color("patternColor"),
        ..Use::default()
    };
    let tile = placed(look, pattern, room, used);
    let size = Size {
        wide: room.wide,
        high: room.high,
    };
    faint(repeated(look, stage, size, &tile), look.level("patternStrength"))
}

/// Glint's patterns that a few strokes are enough for: how large a tile is, its strokes, how thick, and how plain.
fn pattern_of(name: &str) -> Option<(f64, &'static str, f64, f64)> {
    match name {
        "checks" => Some((48.0, "M12 0V24M36 24V48", 24.0, 0.035)),
        "crosses" => Some((40.0, "M6 10h8M10 6v8M26 30h8M30 26v8", 1.0, 0.16)),
        "dots" => Some((20.0, "M10 10h.01", 2.2, 0.16)),
        "grid" => Some((24.0, "M0 .5H24M.5 0V24", 1.0, 0.09)),
        "hatch" => Some((10.0, "M-1 11L11 -1M-1 1L1 -1M9 11L11 9", 1.0, 0.07)),
        "lines" => Some((4.0, "M0 .5H4", 1.0, 0.07)),
        _ => None,
    }
}

/// One of Glint's own patterns, twice as large as on a window.
fn ruled(look: &Look, stage: &Stage) -> String {
    let Some((size, strokes, wide, much)) = pattern_of(look.chosen("pattern")) else {
        return String::new();
    };
    let much = (much * look.level("patternStrength")) / 50.0;
    let paint = lined(look.color("patternColor"), wide, much);
    let ends = if wide > 3.0 { "butt" } else { "round" };
    let tile = path(
        strokes,
        &format!(r#"transform="scale(2)" {paint} stroke-linecap="{ends}""#),
    );
    let size = Size {
        wide: size * 2.0,
        high: size * 2.0,
    };
    repeated(look, stage, size, &tile)
}

/// `tile`, which is as large as this, again and again all over the poster.
fn repeated(look: &Look, stage: &Stage, tile_size: Size, tile: &str) -> String {
    let size = format!(
        r#"width="{}" height="{}" patternUnits="userSpaceOnUse""#,
        n(tile_size.wide),
        n(tile_size.high)
    );
    look.defs
        .set("tiles", format!(r#"<pattern id="tiles" {size}>{tile}</pattern>"#));
    rect(0.0, 0.0, stage.wide, stage.high, 0.0, r#"fill="url(#tiles)""#)
}

/// A plain ground for the words on a pattern, in the upper left of the poster.
fn panel(look: &Look, stage: &Stage) -> String {
    let Stage {
        wide,
        words_right,
        words_foot,
        ..
    } = *stage;
    // Where little of the pattern would be left beside it, it goes all the way.
    let right = if wide - words_right < 140.0 {
        wide + 60.0
    } else {
        words_right
    };
    let round = round_of(look, "Sheet", 24.0, 48.0);
    let room = Room {
        x: -60.0,
        y: -60.0,
        wide: right + 60.0,
        high: words_foot + 60.0,
    };
    let edge = edge_of(look, 2.0);
    let boxed = |paint: &str| boxed(look, "Sheet", room, round, paint);
    let dark = shadow(look, room, round, &STANDS);
    let ground = boxed(&painted(look, look.color("window"), 1.0));
    let line = if edge.is_empty() {
        String::new()
    } else {
        boxed(&format!(r#"fill="none" {edge}"#))
    };
    [dark, ground, line].concat()
}
