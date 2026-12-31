//! The glass that parts of a window can be made of: what is behind them, blurred and in stronger colors, with some of
//! the part's own in it and a rim of light. The numbers are Glint's. How its edges bend what is behind them isn't drawn.

use super::frame::{Frame, Pane};
use super::tones::{BLACK, WHITE, toward};
use crate::making::js;
use crate::making::poster::cut::way_round;
use crate::making::poster::look::{Corners, DOWN, Look, Over, Room, clipped, filled, path, shaded, shadow};

/// What of a window can be of glass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The toolbar.
    Bar,
    /// What lies in the title bar.
    Field,
    /// A card beside the files.
    Panel,
    /// The files' own.
    Sheet,
}

impl Part {
    /// What its corners are cut as.
    const fn cut(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Field => "Controls",
            Self::Panel => "Island",
            Self::Sheet => "Sheet",
        }
    }
}

/// What a kind of glass does.
struct Kind {
    /// How far it blurs.
    soft: f64,
    /// How much stronger colors are in it.
    strong: f64,
    /// How bright its rim is at the head.
    rim: f64,
    /// How much light gathers at its foot.
    glow: f64,
    /// What it makes of black and of white behind it, so that everything is read on it.
    light: [f64; 2],
    dark: [f64; 2],
}

fn kind_of(look: &Look) -> Kind {
    match look.chosen("glassKind") {
        "clear" => Kind {
            soft: 1.3,
            strong: 1.4,
            rim: 0.65,
            glow: 0.1,
            light: [0.44, 1.0],
            dark: [0.03, 0.5],
        },
        "thick" => Kind {
            soft: 7.0,
            strong: 2.0,
            rim: 0.58,
            glow: 0.09,
            light: [0.72, 1.0],
            dark: [0.07, 0.36],
        },
        "acrylic" => Kind {
            soft: 15.0,
            strong: 1.4,
            rim: 0.1,
            glow: 0.0,
            light: [0.8, 1.0],
            dark: [0.09, 0.3],
        },
        _ => Kind {
            soft: 3.0,
            strong: 1.95,
            rim: 0.58,
            glow: 0.14,
            light: [0.6, 1.0],
            dark: [0.05, 0.4],
        },
    }
}

/// How much red, green and blue there is in how light a color is.
const LIGHT: [f64; 3] = [0.299, 0.587, 0.114];

/// How high the light at the foot of glass goes.
const GLOWS: f64 = 34.0;

/// Whether a part of the window is made of glass.
#[must_use]
pub fn is_glass(look: &Look, part: Part) -> bool {
    match look.chosen("glass") {
        "floats" => part == Part::Bar,
        "panels" => part != Part::Sheet,
        "all" => true,
        _ => false,
    }
}

/// Whether any part of it is.
#[must_use]
pub fn has_glass(look: &Look) -> bool {
    is_glass(look, Part::Bar)
}

/// How little is seen through what lies on glass: a card, or a bar from side to side.
pub const ON_GLASS: f64 = 0.55;

/// What a card with a file is filled with, which lets the glass be seen that it lies on.
#[must_use]
pub fn card_fill(look: &Look, color: &str) -> String {
    filled(color, if has_glass(look) { ON_GLASS } else { 1.0 })
}

/// A part that is of glass, with some of its `own` color. What the window has behind it is drawn by [`behind_glass`]. If
/// something else is there, so that it isn't `is_on_window`, it is covered here as far as this glass does that.
#[must_use]
pub fn glass_in(frame: &Frame, part: Part, room: Room, corners: Corners, own: &str, is_on_window: bool) -> String {
    let look = &frame.look;
    frame.hint("the edges of glass, which bend what is behind them");
    let Kind { light, dark, glow, .. } = kind_of(look);
    let [darkest, lightest] = if look.is_dark { dark } else { light };
    let covers = 1.0 - lightest + darkest;
    let way = way_round(look, part.cut(), room, corners);
    let shade = shadow_of(look, part, room, corners[0]);
    let mut drawn = String::new();
    if is_on_window {
        let pane = Pane {
            way: way.clone(),
            shade: shade.clone(),
        };
        frame.panes.borrow_mut().push(pane);
    }
    let deep = GLOWS.min(room.high / 2.0) / room.high;
    let stops = [
        (1.0 - deep, WHITE, 0.0),
        (1.0 - deep / 2.0, WHITE, glow / 4.0),
        (1.0, WHITE, glow),
    ];
    let foot = shaded(look, &stops, DOWN);
    if !is_on_window {
        drawn += &shade;
        drawn += &path(&way, &filled(&toward(BLACK, WHITE, darkest / covers), covers));
    }
    let tint = look.style.get("glassTint").filter(|tint| !tint.is_null());
    let tint = tint.map_or(30.0, |_| look.level("glassTint"));
    drawn += &path(&way, &filled(own, tint / 100.0));
    if glow > 0.0 {
        drawn += &path(&way, &foot);
    }
    drawn += &rim_of(look, part, room, corners);
    drawn
}

/// The bright line round glass: the light comes from above, a little from the left, and gathers where it leaves.
fn rim_of(look: &Look, part: Part, room: Room, corners: Corners) -> String {
    let Room { x, y, wide, high } = room;
    let rim = kind_of(look).rim;
    let much = if look.is_dark { rim * 0.78 } else { rim };
    let stops = [
        (0.0, WHITE, much),
        (0.3, WHITE, much * 0.65),
        (0.7, WHITE, much * 0.7),
        (1.0, WHITE, (much * 1.5).min(1.0)),
    ];
    let line = shaded(look, &stops, 168.0);
    let inner = Room {
        x: x + 0.5,
        y: y + 0.5,
        wide: wide - 1.0,
        high: high - 1.0,
    };
    let round = corners.map(|corner| (corner - 0.5).max(0.0));
    let line = format!(r#"fill="none" {}"#, line.replacen("fill", "stroke", 1));
    path(&way_round(look, part.cut(), inner, round), &line)
}

/// The shadow of glass. It is never a hard one, which would be seen through it.
fn shadow_of(look: &Look, part: Part, room: Room, round: f64) -> String {
    // How black it is in the light, how far down it falls, and how soft it is.
    let [much, down, soft] = match part {
        Part::Bar => [0.18, 6.0, 11.0],
        Part::Field => [0.08, 2.0, 5.0],
        Part::Panel | Part::Sheet => [0.14, 4.0, 9.7],
    };
    let over = Over {
        soft: [much, much * 2.0, down, soft],
        deep: [much * 1.7, (much * 3.4).min(0.8), down * 1.6, soft * 1.6],
        hard: 0.0,
    };
    if look.chosen("depth") == "hard" {
        shadow(&look.with("depth", "soft"), room, round, &over)
    } else {
        shadow(look, room, round, &over)
    }
}

/// What is `behind` everything, and once more as it is seen through all parts of glass that lie on it. That takes a
/// while to be drawn, so it is done for all of them at once.
#[must_use]
pub fn behind_glass(frame: &Frame, behind: String) -> String {
    let look = &frame.look;
    let panes = frame.panes.borrow();
    if panes.is_empty() {
        return behind;
    }
    let Kind {
        soft,
        strong,
        light,
        dark,
        ..
    } = kind_of(look);
    let [darkest, lightest] = if look.is_dark { dark } else { light };
    let range = lightest - darkest;
    let mut values = Vec::new();
    for at in 0..LIGHT.len() {
        let parts = LIGHT
            .iter()
            .enumerate()
            .map(|(of, much)| range * (much * (1.0 - strong) + if of == at { strong } else { 0.0 }));
        values.extend(parts);
        values.extend([0.0, darkest]);
    }
    values.extend([0.0, 0.0, 0.0, 0.0, 1.0]);
    let values: Vec<String> = values
        .into_iter()
        .map(|value| js::text(js::round(value * 1e4) / 1e4))
        .collect();
    look.defs.set("behind", format!(r#"<g id="behind">{behind}</g>"#));
    let filter = [
        format!(
            r#"<filter id="glass" filterUnits="userSpaceOnUse" x="0" y="0" width="{}" height="{}""#,
            js::text(frame.wide),
            js::text(frame.high)
        ),
        format!(
            r#" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="{}"/>"#,
            js::text(soft)
        ),
        format!(r#"<feColorMatrix values="{}"/></filter>"#, values.join(" ")),
    ];
    look.defs.set("glass", filter.concat());
    let shades: String = panes.iter().map(|pane| pane.shade.as_str()).collect();
    let ways: String = panes.iter().map(|pane| pane.way.as_str()).collect();
    let seen = r##"<g filter="url(#glass)"><use href="#behind"/></g>"##;
    let clear = clipped(look, "panes", &ways, seen);
    format!(r##"<use href="#behind"/>{shades}{clear}"##)
}
