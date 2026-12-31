//! What lives in a window, as it is while it stands still: the picture behind it that is worked out step by step, and the
//! specks in its air.

use super::blend::woven;
use super::drawings::{Use, box_of, drawing_for, placed};
use super::look::{Look, Room, clear, clipped, cornered, disc, filled, lined, n, path};
use super::words::{At, Words, say};
use crate::making::agent::window::signs::strokes_of;
use crate::making::chance::{Dice, dice_of, hash_of};
use crate::making::color::{fill_of, middle, mixed};
use crate::making::letters::is_space;
use crate::making::math;
use crate::making::modes::of;
use crate::making::theme::side_of;
use glint_model::num::{nearest_f32, nearest_f64, saturating_usize};
use glint_model::style::{
    BackdropFx, Color, Emitter, FadeCurve, Ink, Inputs, Mote, Motif, Role, SpawnEdge, Speck, StickOn, Style,
};
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

/// What the look says as `key`, as Glint reads it.
fn read(look: &Look, key: &str) -> Option<Style> {
    let said = look.style.get(key).filter(|said| !said.is_null())?;
    serde_json::from_value(json!({ key: said })).ok()
}

/// The color that a role has in a look.
fn color_of(look: &Look, role: Role) -> String {
    if role == Role::Second {
        let second = ["accent", "glow"].iter().find_map(|key| fill_of(look.color(key)).to);
        return second.unwrap_or_else(|| look.color("folder").to_owned());
    }
    middle(look.color(role.slot()))
}

// ---------------------------------------------------------------------------------------------- The backdrop

/// How well text has to be read over a backdrop, and what stands back.
const READS: f64 = 4.5;
const READS_QUIETLY: f64 = 3.0;

/// How many rows a still picture is woven of, and how many steps each of them has.
const FINE: (u32, u32) = (30, 30);

/// How much of a backdrop there can be, of `most`, for all that is written on the window to be read, whatever its steps
/// make of it.
fn as_much(look: &Look, most: f64) -> f64 {
    let color = |key: &str| Color::parse(&middle(look.color(key))).unwrap_or(Color::BLACK);
    let ground = color("window");
    let worst = if ground.is_dark() { Color::WHITE } else { Color::BLACK };
    let least = [("text", READS), ("quiet", READS_QUIETLY)]
        .map(|(key, reads)| ground.most_light(worst, color(key), reads, most));
    least[0].min(least[1]).min(most)
}

/// What to paint the window with over its own color, where the look has a backdrop. It fills any shape as it fills the
/// window.
#[must_use]
pub fn backdrop_paint(look: &Look, wide: f64, high: f64) -> Option<String> {
    let fx: BackdropFx = read(look, "backdropFx")?.backdrop?;
    let much = as_much(look, f64::from(fx.strength.share()));
    if much <= 0.0 {
        return None;
    }
    let glow = middle(look.color("glow"));
    let colors = [
        color_of(look, Role::Window),
        color_of(look, Role::Accent),
        color_of(look, Role::Second),
        if glow.is_empty() {
            color_of(look, Role::Accent)
        } else {
            glow
        },
        color_of(look, Role::Folder),
    ];
    let said = look.style.get("backdropFx").map(Json::to_string).unwrap_or_default();
    let id = format!("backdrop-{}", hash_of(&[colors.join(" "), said].concat()));
    if !look.defs.has(&id) {
        let parts = colors.map(|color| Inputs::parts(Color::parse(&color).unwrap_or(Color::BLACK)));
        let inputs = Inputs {
            zoom: fx.zoom(),
            ..Inputs::still(nearest_f32(wide / high), parts)
        };
        let program = fx.program();
        let color_at = |x: f64, y: f64| {
            let color = program.at(&inputs.at([x, y].map(nearest_f32)));
            Color(color.map(|part| glint_model::num::saturating_u8((f64::from(part) * 255.0).round()))).hex()
        };
        let drawn = woven(look, &id, FINE, color_at);
        look.defs.set(id.as_str(), drawn);
    }
    Some(format!(r#"fill="url(#{id})"{}"#, clear("fill", much)))
}

// ---------------------------------------------------------------------------------------------- The specks

/// The size of a room that has as many specks as they say, in pixels.
const WHOLE: f64 = 1_000_000.0;
/// How far down the specks of a header are born, at the most: as a share of the room and in pixels.
const HEADER: (f64, f64) = (0.125, 140.0);
/// A star, on a ground of 24 by 24.
const STAR: &str = "M12 1.5L13.7 10.3L22.5 12L13.7 13.7L12 22.5L10.3 13.7L1.5 12L10.3 10.3Z";

/// One of them as it is at the moment that is drawn.
struct Fleck {
    x: f64,
    y: f64,
    size: f64,
    much: f64,
    /// How far it is turned, and how much of its width is seen.
    turn: f64,
    narrow: f64,
    /// The way it goes, a pixel long.
    way: [f64; 2],
    /// Which of the colors it has, and which of some letters it is, each from 0 to 1.
    tint: f64,
    letter: f64,
}

/// Which of `many` the one is that `pick` falls on, from 0 to 1.
fn picked(pick: f64, many: usize) -> usize {
    saturating_usize((pick * nearest_f64(many)).floor()).min(many.saturating_sub(1))
}

/// One of the specks of an emitter, somewhere on its way through a room.
fn fleck(emitter: &Emitter, nth: usize, room: Room, throws: &mut Dice) -> Fleck {
    let mut some = || throws.next();
    let behind = nth % usize::from(emitter.planes.clamp(1, Emitter::PLANES));
    let far = f64::from(emitter.far(u8::try_from(behind).unwrap_or(0)));
    let [least, most] = <[u16; 2]>::from(emitter.size).map(f64::from);
    let size = (least + (most - least) * some()).max(1.0) * far;
    let spread = f64::from(emitter.spread.share()) * (some() - 0.5);
    let [across, down] = <[i16; 2]>::from(emitter.velocity).map(f64::from);
    let (sin, cos) = (math::sin(spread), math::cos(spread));
    let [across, down] = [across * cos - down * sin, across * sin + down * cos];
    let [across, down] = match emitter.from {
        SpawnEdge::Top => [across, down.abs()],
        SpawnEdge::Bottom => [across, -down.abs()],
        SpawnEdge::Start => [across.abs(), down],
        SpawnEdge::End => [-across.abs(), down],
        _ => [across, down],
    };
    let speed = math::hypot2(across, down);
    let way = if speed > 1.0 {
        [across / speed, down / speed]
    } else {
        [0.0, 0.0]
    };
    let (place, other, age) = (some(), some(), some());
    let (at_start, at_top) = (some() < 0.5, some() < 0.5);
    let band = (room.high * HEADER.0).max(HEADER.1.min(room.high));
    let half = math::hypot2(room.wide, room.high) / 2.0;
    let gone = |long: f64, at: f64| (at - (at / long).floor() * long).min(long);
    let [x, y] = match emitter.from {
        SpawnEdge::Top => [place * room.wide, age * room.high],
        SpawnEdge::Bottom => [place * room.wide, (1.0 - age) * room.high],
        SpawnEdge::Start => [age * room.wide, other * room.high],
        SpawnEdge::End => [(1.0 - age) * room.wide, other * room.high],
        SpawnEdge::Corners => {
            let long = age * room.wide.min(room.high);
            let [across, down] = way.map(|way| way.abs() * long);
            [
                if at_start { across } else { room.wide - across },
                if at_top { down } else { room.high - down },
            ]
        }
        SpawnEdge::Anywhere | SpawnEdge::Header => {
            let deep = if emitter.from == SpawnEdge::Header {
                band
            } else {
                room.high
            };
            [
                gone(room.wide, place * room.wide + way[0] * age * half),
                gone(room.high, other * deep + way[1] * age * half),
            ]
        }
    };
    // To either side of its way, and across where it has none.
    let swing = f64::from(emitter.sway.0) * math::sin(some() * PI * 2.0);
    let aside = if speed > 1.0 { [-way[1], way[0]] } else { [1.0, 0.0] };
    let beat = math::sin(some() * PI * 2.0);
    let curve = match emitter.life {
        FadeCurve::Endless => 1.0,
        FadeCurve::FadeOut => 1.0 - age,
        FadeCurve::Twinkle => 0.5 + 0.5 * beat,
        FadeCurve::Pulse => 0.35 + 0.65 * beat * beat,
        FadeCurve::EmberRise => (1.0 - age) * (0.6 + 0.4 * beat),
    };
    Fleck {
        x: room.x + x + aside[0] * swing,
        y: room.y + y + aside[1] * swing,
        size,
        much: (curve * far).clamp(0.0, 1.0),
        turn: if emitter.spin == 0 { 0.0 } else { some() * 360.0 },
        narrow: if emitter.tumble {
            0.2 + 0.8 * math::sin(some() * PI).abs()
        } else {
            1.0
        },
        way,
        tint: some(),
        letter: some(),
    }
}

/// What a speck of an emitter is drawn as, in this color. `None` for what can't be drawn here.
fn drawn(look: &Look, draw: &Mote, one: &Fleck, color: &str) -> Option<String> {
    let Fleck {
        x, y, size, much, way, ..
    } = *one;
    let paint = || filled(color, much);
    // Something on a ground of its own, turned and as narrow as it is seen.
    let turned = |drawn: &str, scale: f64| {
        let narrow = scale * one.narrow;
        format!(
            r#"<g transform="translate({} {}) rotate({}) scale({} {}) translate(-12 -12)">{drawn}</g>"#,
            n(x),
            n(y),
            n(one.turn),
            n(narrow),
            n(scale)
        )
    };
    Some(match draw {
        Mote::Speck(Speck::Disk) => disc(x, y, size / 2.0, &paint()),
        Mote::Speck(Speck::Ring) => {
            let line = (size * 0.14).max(1.0);
            disc(x, y, (size - line) / 2.0, &lined(color, line, much))
        }
        Mote::Speck(Speck::Streak) => {
            let [across, down] = if way == [0.0, 0.0] { [0.0, 1.0] } else { way };
            let half = size / 2.0;
            let line = format!(
                "M{} {}l{} {}",
                n(x - across * half),
                n(y - down * half),
                n(across * size),
                n(down * size)
            );
            path(&line, &lined(color, (size * 0.05).clamp(0.8, 3.0), much))
        }
        Mote::Speck(Speck::Spark) => turned(&path(STAR, &paint()), size / 24.0),
        Mote::Motif(Motif::Sign(name)) => {
            let line = lined(color, 2.0, much);
            let paint = format!(r#"{line} stroke-linecap="round" stroke-linejoin="round""#);
            turned(&path(strokes_of(name)?, &paint), size / 24.0)
        }
        Mote::Motif(Motif::Emoji(text)) => {
            let words = Words {
                color,
                at: At::Middle,
                ..Words::sized(size * 0.8)
            };
            faded(&say(text, x, y + size * 0.3, words), much)
        }
        Mote::Motif(Motif::Words(text)) => {
            let letters = text.chars().filter(|letter| !is_space(*letter));
            let letters: Vec<String> = letters.map(String::from).collect();
            let words = Words {
                color,
                at: At::Middle,
                font: look.word("headFont").or_else(|| look.word("font")),
                ..Words::sized(size * 0.8)
            };
            let letter = letters.get(picked(one.letter, letters.len()))?;
            faded(&say(letter, x, y + size * 0.3, words), much)
        }
        Mote::Motif(Motif::Own(name)) => {
            let own = drawing_for(look, name).filter(|own| !own.is_empty())?;
            let (wide, high) = box_of(own);
            let across = 24.0 * wide / high;
            let used = Use {
                name: &format!("speck-{name}"),
                color,
                ..Use::default()
            };
            let room = Room {
                x: 12.0 - across / 2.0,
                y: 0.0,
                wide: across,
                high: 24.0,
            };
            faded(&turned(&placed(look, own, room, used), size / 24.0), much)
        }
        // What comes with Glint is not known here.
        Mote::Motif(Motif::Art(_)) => return None,
    })
}

fn faded(drawn: &str, much: f64) -> String {
    if much < 1.0 {
        format!(r#"<g opacity="{}">{drawn}</g>"#, n(much))
    } else {
        drawn.to_owned()
    }
}

/// The colors that the specks of an emitter have: its own, or white in the dark and a shade of the window in the light.
fn tints(look: &Look, emitter: &Emitter) -> Vec<String> {
    let named = |ink: &Ink| match ink {
        Ink::Of(role) => color_of(look, *role),
        Ink::Is(color) => color.hex(),
    };
    let own: Vec<String> = emitter.inks.iter().map(|ink| named(&ink)).collect();
    if !own.is_empty() {
        return own;
    }
    let weather = side_of(&look.theme, look.is_dark).get("weatherColor");
    if let Some(weather) = weather.and_then(Json::as_str) {
        return vec![weather.to_owned()];
    }
    vec![if look.is_dark {
        of(&look.seen, "text").to_owned()
    } else {
        mixed(&middle(look.color("window")), &middle(look.color("accent")), 0.62)
    }]
}

/// The specks that the look has on a `layer` of the window, which is in this room, as they are at one moment. `scale` is
/// how large the layer is beside the real one.
#[must_use]
pub fn specks_on(look: &Look, layer: &str, room: Room, scale: f64) -> String {
    let Some(style) = read(look, "emitters") else {
        return String::new();
    };
    let id = format!("specks-{layer}");
    if !look.defs.has(&id) {
        let counts = style.emitters.counts(look.is_dark);
        let mut all = String::new();
        for (nth, (emitter, count)) in style.emitters.iter().zip(counts).enumerate() {
            let is_here = emitter.on.slot() == layer || (layer == "head" && emitter.on == StickOn::Breakout);
            if !is_here || count == 0 {
                continue;
            }
            let share = (room.wide * room.high / (scale * scale) / WHOLE).min(1.0);
            let many = saturating_usize((f64::from(count) * share).ceil());
            let colors = tints(look, emitter);
            for one in 0..many {
                let mut throws = dice_of(&format!("speck {nth} {one}"));
                let mut fleck = fleck(emitter, one, room, &mut throws);
                fleck.size *= scale;
                if fleck.much < 0.02 {
                    continue;
                }
                let color = colors.get(picked(fleck.tint, colors.len())).map_or("", String::as_str);
                if emitter.halo {
                    for (times, much) in [(5.0, 0.1), (2.6, 0.2)] {
                        let paint = filled(color, fleck.much * much);
                        all += &disc(fleck.x, fleck.y, fleck.size * times / 2.0, &paint);
                    }
                }
                all += &drawn(look, &emitter.draw, &fleck, color).unwrap_or_default();
            }
        }
        // Another look drawn on the same picture may have others.
        let seen = if all.is_empty() {
            String::new()
        } else {
            clipped(look, &format!("{id}-room"), &cornered(room, [0.0; 4]), &all)
        };
        look.defs.set(id.as_str(), format!(r#"<g id="{id}">{seen}</g>"#));
        if seen.is_empty() {
            return String::new();
        }
    }
    format!(r##"<use href="#{id}"/>"##)
}

#[cfg(test)]
mod tests {
    use super::super::look::look_of;
    use super::*;
    use crate::making::seen::seen_of;
    use crate::making::theme::{plain, with_style};
    use glint_model::style::BackdropPreset;
    use glint_model::style::craft::specks::Start;

    const ROOM: Room = Room {
        x: 0.0,
        y: 0.0,
        wide: 1000.0,
        high: 600.0,
    };

    fn look(key: &str, value: Json) -> Look {
        let theme = with_style(&plain("Still"), [(key, Some(value))]);
        look_of(&theme, &seen_of(&theme, true))
    }

    #[test]
    fn a_backdrop_is_a_picture_that_leaves_the_text_readable() {
        for preset in BackdropPreset::ALL {
            let look = look("backdropFx", json!({ "kind": preset.slot(), "strength": 100 }));
            let paint = backdrop_paint(&look, 1000.0, 600.0).expect("a backdrop");
            assert!(
                paint.contains("url(#backdrop-") && paint.contains("fill-opacity"),
                "{paint}"
            );
            assert!(look.defs.all().matches("<stop").count() > 500, "{}", preset.slot());
        }
        let none = look("backdropFx", json!({ "kind": "aurora", "strength": 0 }));
        assert_eq!(backdrop_paint(&none, 1000.0, 600.0), None);
        assert_eq!(backdrop_paint(&look("corners", json!("round")), 1000.0, 600.0), None);
    }

    #[test]
    fn specks_are_on_their_own_layer_as_many_as_there_is_room_for() {
        for start in Start::ALL {
            let look = look("emitters", json!([start.emitter()]));
            assert!(!specks_on(&look, "window", ROOM, 1.0).is_empty(), "{}", start.name());
            assert_eq!(specks_on(&look, "files", ROOM, 1.0), "");
        }
        let count = |wide: f64| {
            let look = look("emitters", json!([{ "draw": "disk", "amount": 50 }]));
            let _ = specks_on(&look, "window", Room { wide, ..ROOM }, 1.0);
            look.defs.all().matches("<circle").count()
        };
        assert_eq!([count(1000.0), count(500.0)], [90, 45]);
    }

    #[test]
    fn what_is_for_the_light_alone_is_not_there_in_the_dark() {
        let look = look("emitters", json!([{ "draw": "🍁", "amount": 50, "mode": "light" }]));
        assert_eq!(specks_on(&look, "window", ROOM, 1.0), "");
    }
}
