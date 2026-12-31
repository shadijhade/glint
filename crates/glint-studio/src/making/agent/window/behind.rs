//! What is behind a window: its color, its light, the scene and the pattern. Where there are words over a drawing it
//! gives way to them, as far as it has to, just as in Glint.

use super::frame::{Frame, look_in};
use super::tones::{BLACK, READS, Tone, WHITE};
use crate::making::color::{contrast, light};
use crate::making::drawn::maker::Use as For;
use crate::making::drawn::{MAKERS, usual};
use crate::making::js;
use crate::making::math;
use crate::making::poster::drawings::{Use, box_of, drawing_for, placed};
use crate::making::poster::look::{Room, lined, n, painted, path, rect};

/// In how many steps of light it is said how much of a veil there is.
const LIGHTS: u32 = 48;
/// How much of a head gives way to its words at the most, from its start.
pub const FROM_START: f64 = 0.66;
/// How much of it does where they are in the middle, from there to each side.
pub const FROM_CENTER: f64 = 0.36;
/// How soft that ends.
const SOFT: f64 = 0.027;

/// The room of a head, and how much of its width gives way to its words: from its start, or from its middle to each
/// side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Worded {
    /// The room.
    pub room: Room,
    /// How much of its width.
    pub far: f64,
}

/// How much of a head gives way to words that go over such a share of it. Glint tells that in sixteenths.
#[must_use]
pub fn far_for(is_middle: bool, share: f64) -> f64 {
    let beyond = 0.06;
    let most = if is_middle { FROM_CENTER } else { FROM_START };
    most.min((share * 16.0).ceil() / 16.0 + beyond)
}

/// A line of words on a head, which what is stuck there gives way to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line<'color> {
    /// The room of the words.
    pub room: Room,
    /// Their color.
    pub color: &'color str,
}

/// How well a line has to be read where something is stuck behind it.
const LEAST: f64 = 3.5;
/// How soft that ends beside it, as a share of the head, and over it.
const ACROSS: f64 = 0.08;
const DOWN: f64 = 12.0;
/// How much of the air between a line and the edge of its head may be soft.
const OF_AIR: f64 = 0.66;

/// The gray that gives so much light, from 0 to 1.
fn gray_of(much: f64) -> f64 {
    if much <= 0.003_130_8 {
        much * 12.92
    } else {
        1.055 * math::pow(much, 1.0 / 2.4) - 0.055
    }
}

/// The color of words, and the contrast that they need.
type Said<'color> = (&'color str, f64);

/// How much of a veil there is over what is so light, from the darkest to the lightest, for words to be read on it, and
/// whether the ground is light. The further something is from the ground, the more it gives way. So a red stays red, and
/// what is plainer than the rest stays so.
fn shares_over(ground: &str, said: &[Said]) -> (bool, Vec<f64>) {
    let seen = light(ground);
    let is_light = said.first().is_none_or(|(color, _)| light(color) <= seen);
    let room_for = |(color, least): &Said| {
        let much = light(color) + 0.05;
        if is_light {
            seen + 0.05 - much * least
        } else {
            much / least - 0.05
        }
    };
    let space = said.iter().map(room_for).fold(f64::INFINITY, f64::min).max(0.001);
    let most = if is_light { space } else { space.max(seen) };
    let free = if is_light {
        0.45 * most
    } else {
        (0.45 * most).max(seen.min(0.85 * most))
    };
    let rest = (most - free).max(1e-6);
    let all = (if is_light { seen } else { 1.0 } - free).max(rest);
    let bend = rest / (all - rest).max(1e-6);
    let shares = (0..=LIGHTS).map(|step| {
        let much = f64::from(step) / f64::from(LIGHTS);
        let far = if is_light { seen - much } else { much };
        if far <= free {
            return 0.0;
        }
        let along = (far - free) / all;
        let left = ((rest * along * (1.0 + bend)) / (along + bend) + free) / far;
        1.0 - if is_light {
            left
        } else {
            gray_of(much * left) / gray_of(much)
        }
    });
    (is_light, shares.collect())
}

/// Where something gives way: all of a room, or a part of it, and how soft that ends at its sides and over it.
struct Veil<'said> {
    ground: &'said str,
    said: &'said [Said<'said>],
    room: Room,
    part: Option<(Room, [f64; 2])>,
}

/// `drawn` on this `ground`, where it gives way to words in the colors of `tone`: all over the window, or in a head.
#[must_use]
pub fn veiled(frame: &Frame, drawn: &str, id: &str, ground: &str, tone: &Tone, head: Option<Worded>) -> String {
    let said: &[Said] = &[(&tone.text, READS), (&tone.quiet, 3.0)];
    let Some(Worded { room, far }) = head else {
        let room = Room {
            x: 0.0,
            y: 0.0,
            wide: frame.wide,
            high: frame.high,
        };
        let all = Veil {
            ground,
            said,
            room,
            part: None,
        };
        return veil(frame, drawn, id, &all);
    };
    let (from, to) = if frame.look.chosen("headAlign") == "center" {
        (0.5 - far, 0.5 + far)
    } else {
        (-1.0, far)
    };
    let part = Room {
        x: room.x + room.wide * from,
        wide: room.wide * (to - from),
        ..room
    };
    let some = Veil {
        ground,
        said,
        room,
        part: Some((part, [room.wide * SOFT, 0.0])),
    };
    veil(frame, drawn, id, &some)
}

/// `drawn` on the `room` of a head, which has the colors of `tone`: it gives way to each of these `lines`, and nowhere
/// else.
#[must_use]
pub fn under_lines(frame: &Frame, drawn: String, tone: &Tone, room: Room, lines: &[Line]) -> String {
    let air = |most: f64, before: f64, after: f64| most.min(before * OF_AIR).min(after * OF_AIR).max(0.0);
    let mut seen = drawn;
    for (nth, line) in lines.iter().enumerate() {
        let Room { x, y, wide, high } = line.room;
        let (before, after) = (x - room.x, room.x + room.wide - x - wide);
        let (over, under) = (y - room.y, room.y + room.high - y - high);
        let across = air(room.wide * ACROSS, before, after);
        let down = air(DOWN, over, under);
        let part = Room {
            x: x - across / 2.0,
            y: y - down / 2.0,
            wide: wide + across,
            high: high + down,
        };
        let one = Veil {
            ground: &tone.ground,
            said: &[(line.color, LEAST)],
            room,
            part: Some((part, [across / 4.0, down / 4.0])),
        };
        seen = veil(frame, &seen, &format!("line-{nth}"), &one);
    }
    seen
}

/// `drawn`, where it gives way as a veil says.
fn veil(frame: &Frame, drawn: &str, id: &str, veil: &Veil) -> String {
    let Veil {
        ground,
        said,
        room,
        part,
    } = veil;
    let (is_light, shares) = shares_over(ground, said);
    let [across, down] = part.map_or([0.0, 0.0], |(_, soft)| soft);
    // What is softened takes in what is beside it, so there has to be more before the start of the room than is seen.
    let more = across * 3.0;
    let words = part.map_or_else(String::new, |(part, _)| {
        let [wide, high] = [frame.wide, frame.high].map(n);
        [
            format!("<feFlood {}/>", said_of(part)),
            format!(
                r#"<feGaussianBlur x="0" y="0" width="{wide}" height="{high}" stdDeviation="{} {}"/>"#,
                n(across),
                n(down)
            ),
            r#"<feComposite in2="much" operator="in" result="much"/>"#.to_owned(),
        ]
        .concat()
    });
    let at = said_of(Room {
        x: room.x - more,
        wide: room.wide + more,
        ..*room
    });
    let table: Vec<String> = shares
        .into_iter()
        .map(|share| js::text(js::round(share * 1000.0) / 1000.0))
        .collect();
    let table = table.join(" ");
    let (color, mixes) = if is_light {
        (*ground, r#" color-interpolation-filters="linearRGB""#)
    } else {
        (BLACK, "")
    };
    let filter = [
        format!(r#"<filter id="{id}-veil" filterUnits="userSpaceOnUse" {at} color-interpolation-filters="sRGB">"#),
        format!(r#"<feFlood flood-color="{ground}" result="ground"/>"#),
        r#"<feComposite in="SourceGraphic" in2="ground" result="seen"/>"#.to_owned(),
        r#"<feColorMatrix values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .2126 .7152 .0722 0 0""#.to_owned(),
        r#" color-interpolation-filters="linearRGB"/>"#.to_owned(),
        r#"<feComponentTransfer result="much">"#.to_owned(),
        format!(r#"<feFuncA type="table" tableValues="{table}"/></feComponentTransfer>"#),
        words,
        format!(r#"<feFlood flood-color="{color}"/><feComposite in2="much" operator="in"/>"#),
        format!(r#"<feComposite in2="seen"{mixes} result="read"/>"#),
        r#"<feComposite in="ground" in2="SourceGraphic" operator="out" result="rest"/>"#.to_owned(),
        r#"<feComposite in="read" in2="rest" operator="arithmetic" k2="1" k3="-1"/></filter>"#.to_owned(),
    ];
    frame.look.defs.set(format!("{id}-veil"), filter.concat());
    format!(r#"<g filter="url(#{id}-veil)">{drawn}</g>"#)
}

/// A room as a part of a filter says it.
fn said_of(Room { x, y, wide, high }: Room) -> String {
    format!(r#"x="{}" y="{}" width="{}" height="{}""#, n(x), n(y), n(wide), n(high))
}

// ---------------------------------------------------------------------------------------------------------- Scene

/// The Studio's drawing that is most like each of Glint's own scenes, which a plugin has no files of.
const LIKE: [(&str, &str); 16] = [
    ("peaks", "mountains"),
    ("dunes", "dunes"),
    ("forest", "mountains"),
    ("meadow", "hills"),
    ("sea", "waves"),
    ("reef", "waves"),
    ("clouds", "hills"),
    ("blossom", "leaves"),
    ("city", "city"),
    ("rooftops", "city"),
    ("planets", "orbits"),
    ("sunset", "dunes"),
    ("rays", "bauhaus"),
    ("shapes", "bauhaus"),
    ("ribbons", "flow"),
    ("circuit", "metro"),
];

/// The scene of the theme: its own drawing, or one that is like Glint's.
fn scene_of(frame: &Frame) -> Option<String> {
    let look = &frame.look;
    let scene = look.chosen("scene");
    if scene == "none" || look.level("sceneStrength") == 0.0 {
        return None;
    }
    if scene == "own" {
        let own = drawing_for(look, "scene").filter(|own| !own.is_empty());
        return own.map(str::to_owned);
    }
    let (_, like) = LIKE.iter().find(|(name, _)| *name == scene)?;
    let maker = MAKERS.iter().find(|maker| maker.id == *like)?;
    frame.hint(format!(
        r#"Glint's own scene "{scene}" (another drawing stands in its place)"#
    ));
    Some(maker.draw(For::Scene, 7.0, &usual(maker)))
}

/// The scene over all of a room, and the part `above` of what there is no room for is cut off at its top.
#[must_use]
pub fn scene_in(frame: &Frame, tone: &Tone, room: Room, above: f64, head: Option<Worded>) -> String {
    let Some(scene) = scene_of(frame) else {
        return String::new();
    };
    let (wide, high) = box_of(&scene);
    let scale = (room.wide / wide).max(room.high / high);
    let (across, down) = (wide * scale, high * scale);
    let place = Room {
        x: room.x + (room.wide - across) / 2.0,
        y: room.y - (down - room.high) * above,
        wide: across,
        high: down,
    };
    let ground = if head.is_some() { &tone.ground } else { &tone.round };
    let id = format!("scene-{}", tone.id);
    let used = Use {
        name: &id,
        color: &tone.accent,
        ..Use::default()
    };
    let drawn = placed(&look_in(frame, tone), &scene, place, used);
    let much = frame.look.level("sceneStrength") / 100.0;
    let veiled = veiled(frame, &drawn, &id, ground, tone, head);
    format!(r#"<g opacity="{}">{veiled}</g>"#, js::text(much))
}

// -------------------------------------------------------------------------------------------------------- Pattern

/// One of Glint's own patterns: how large a tile is, its strokes, how thick they are, and how plain.
struct Tile {
    wide: f64,
    high: f64,
    way: &'static str,
    thick: f64,
    much: f64,
}

const fn tile(wide: f64, high: f64, way: &'static str, thick: f64, much: f64) -> Tile {
    Tile {
        wide,
        high,
        way,
        thick,
        much,
    }
}

const WAVES: &str = "M0 24a24 24 0 0 1 48 0M7 24a17 17 0 0 1 34 0M14 24a10 10 0 0 1 20 0\
                     M-24 8a24 24 0 0 1 48 0M-17 8a17 17 0 0 1 34 0M24 8a24 24 0 0 1 48 0M31 8a17 17 0 0 1 34 0";
const HILLS: &str =
    "M0 30Q40 0 80 30T160 30M0 54Q40 24 80 54T160 54M0 78Q40 48 80 78T160 78M0 102Q40 72 80 102T160 102";
const STARS: &str = "M12 20h.01M40 8h.01M70 34h.01M28 62h.01M58 78h.01M82 66h.01M8 84h.01M50 46h.01";
const LEAVES: &str =
    "M12 34C22 14 40 14 52 26C40 42 22 44 12 34ZM8 36L52 26M54 76C64 62 78 62 86 70C78 82 64 84 54 76Z";
const CONFETTI: &str = "M10 12l7 4M40 8l-3 7M52 34l7-3M20 40l2 7M34 52h7M6 56h.01M30 26h.01";

/// Glint's own patterns. One that isn't known has dots.
fn tile_of(pattern: &str) -> Tile {
    match pattern {
        "grid" => tile(24.0, 24.0, "M0 .5H24M.5 0V24", 1.0, 0.2),
        "lines" => tile(4.0, 4.0, "M0 .5H4", 1.0, 0.14),
        "hatch" => tile(10.0, 10.0, "M-1 11L11 -1M-1 1L1 -1M9 11L11 9", 1.0, 0.14),
        "crosses" => tile(40.0, 40.0, "M6 10h8M10 6v8M26 30h8M30 26v8", 1.0, 0.32),
        "checks" => tile(48.0, 48.0, "M12 0V24M36 24V48", 24.0, 0.07),
        "waves" => tile(48.0, 32.0, WAVES, 1.0, 0.16),
        "honeycomb" => tile(
            34.0,
            60.0,
            "M0 10L17 0L34 10M0 10V30L17 40L34 30V10M17 40V60",
            1.0,
            0.18,
        ),
        "hills" => tile(160.0, 120.0, HILLS, 1.0, 0.2),
        "stars" => tile(90.0, 90.0, STARS, 1.8, 0.7),
        "leaves" => tile(90.0, 90.0, LEAVES, 1.0, 0.24),
        "confetti" => tile(60.0, 60.0, CONFETTI, 3.0, 0.6),
        _ => tile(20.0, 20.0, "M10 10h.01", 2.2, 0.32),
    }
}
/// The patterns that are drawn here with so few strokes that they aren't quite Glint's.
const ROUGH: [&str; 4] = ["hills", "stars", "leaves", "confetti"];
/// No tile of a pattern is larger.
const LARGEST: f64 = 1600.0;

/// The pattern all over a part of the window in the colors of `tone`, with `share` of its strength.
#[must_use]
pub fn pattern_in(frame: &Frame, tone: &Tone, share: f64) -> String {
    let look = &frame.look;
    let pattern = look.chosen("pattern");
    let much = (look.level("patternStrength") / 100.0) * share;
    if pattern == "none" || much <= 0.0 {
        return String::new();
    }
    let id = format!("tile-{}", tone.id);
    let all = rect(0.0, 0.0, frame.wide, frame.high, 0.0, &format!(r#"fill="url(#{id})""#));
    let tiled = |across: f64, down: f64, drawn: &str| {
        let size = format!(r#"width="{}" height="{}""#, n(across), n(down));
        let tile = format!(r#"<pattern id="{id}" {size} patternUnits="userSpaceOnUse">{drawn}</pattern>"#);
        look.defs.set(id.as_str(), tile);
    };
    let color = look.color("patternColor");
    let much = n(much);
    if pattern == "own" {
        let Some(own) = drawing_for(look, "pattern").filter(|own| !own.is_empty()) else {
            return String::new();
        };
        let (across, down) = box_of(own);
        let room = Room {
            x: 0.0,
            y: 0.0,
            wide: across.min(LARGEST),
            high: down.min(LARGEST),
        };
        let used = Use {
            name: &id,
            color,
            ..Use::default()
        };
        let drawn = placed(&look_in(frame, tone), own, room, used);
        tiled(room.wide, room.high, &drawn);
        let ground = if tone.id == "window" { &tone.round } else { &tone.ground };
        return format!(
            r#"<g opacity="{much}">{}</g>"#,
            veiled(frame, &all, &id, ground, tone, None)
        );
    }
    if ROUGH.contains(&pattern) {
        frame.hint(format!(r#"the pattern "{pattern}" (here it is only like Glint's)"#));
    }
    let tile = tile_of(pattern);
    let ends = if tile.thick > 3.0 { "butt" } else { "round" };
    let line = lined(color, tile.thick, tile.much.min(1.0));
    tiled(
        tile.wide,
        tile.high,
        &path(tile.way, &format!(r#"{line} stroke-linecap="{ends}""#)),
    );
    format!(r#"<g opacity="{much}">{all}</g>"#)
}

/// What is behind all of the window: its color.
#[must_use]
pub fn ground_in(frame: &Frame) -> String {
    let paint = painted(&frame.look, &frame.tones.window.fill, 1.0);
    rect(0.0, 0.0, frame.wide, frame.high, 0.0, &paint)
}

/// The line that Windows draws round a window: its own, or one as plain as the theme's lines are.
#[must_use]
pub fn edge_in(frame: &Frame, round: f64) -> String {
    let window = &frame.tones.window;
    let paint = match frame.look.chosen("lines") {
        "none" => return String::new(),
        "soft" if contrast(&window.round, WHITE) > 3.0 => lined(WHITE, 1.0, 0.14),
        "soft" => lined(BLACK, 1.0, 0.16),
        _ => lined(&window.line.0, 1.0, window.line.1),
    };
    let (wide, high) = (frame.wide - 1.0, frame.high - 1.0);
    rect(0.5, 0.5, wide, high, (round - 0.5).max(0.0), &paint)
}
