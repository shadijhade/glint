//! What lives in the window: a picture behind it that is worked out, what drifts through the air, and a look that is
//! another at each time of the day and in each kind of place.

use super::background::small::bare;
use super::background::views::small;
use super::days::days;
use super::studio::{Side, Studio};
use super::ways::{Kind, Says, Shelf, Within, shelved};
use crate::making::drawn::maker::Use;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, ui};
use crate::{english, t};
use glint_model::style::craft::blocks::Start as Blocks;
use glint_model::style::craft::specks::Start as Specks;
use glint_model::style::{
    BackdropFx, BackdropPreset, BackdropSource, Emitter, FadeCurve, Ink, Mote, Motif, Role, SpawnEdge, Speck,
};
use glint_model::wallpaper::Percent;
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// The inner tab with the times of the day.
pub const DAY: &str = "day";

/// The inner tab with the kinds of places.
pub const PLACES: &str = "places";

/// A look with one of these, as large as a small window has it, and nothing before it.
fn seen_bare() -> super::background::views::Pictures {
    // A pattern would lie over it, and is much coarser in a tile than in a window.
    let cover = small(Shows::Cover, Says::new().with("pattern", Some(json!("none"))));
    Rc::new(move |look, is_dark| cover(bare(&look, Use::Scene), is_dark))
}

// ------------------------------------------------------------------------------------------------ Behind the window

/// What a look says for a picture behind its window.
fn behind(what: &BackdropFx) -> Json {
    json!({ "backdropFx": what })
}

/// One of Glint's own, so plain, so fast and so large.
fn tuned(preset: BackdropPreset, strength: u8, speed: u8, scale: u8) -> Json {
    behind(&BackdropFx {
        strength: Percent::new(strength),
        speed: Percent::new(speed),
        scale: Percent::new(scale),
        ..BackdropFx::new(BackdropSource::Preset(preset))
    })
}

/// The ways to have a picture there that moves.
fn backdrops() -> Kind {
    use BackdropPreset as P;
    let ready = |preset: P| (preset.name(), behind(&BackdropFx::new(BackdropSource::Preset(preset))));
    let made = |start: Blocks| {
        let steps = BackdropSource::Custom(start.chain().program());
        (start.name(), behind(&BackdropFx::new(steps)))
    };
    Kind {
        id: "backdrop-ways",
        of: &["backdropFx"],
        ways: vec![
            ready(P::Aurora),
            made(Blocks::Sunset),
            ready(P::SilkWaves),
            made(Blocks::Kaleidoscope),
            ready(P::Caustics),
            ready(P::Isolines),
            ready(P::FluidMesh),
            made(Blocks::Clouds),
            ready(P::SynthGrid),
            // For translators: a moving picture behind the window: northern lights that are faint and slow.
            (english!("Faint northern lights"), tuned(P::Aurora, 28, 25, 80)),
            ready(P::Nebula),
            made(Blocks::Beams),
            made(Blocks::Curtains),
            // For translators: a moving picture behind the window: the light deep down in the sea.
            (english!("Deep sea"), tuned(P::Caustics, 75, 25, 90)),
            made(Blocks::Hills),
            // For translators: a moving picture behind the window: thin lines close to each other.
            (english!("Fine lines"), tuned(P::Isolines, 35, 20, 18)),
            // For translators: a moving picture behind the window: silk that a storm moves.
            (english!("Silk in a storm"), tuned(P::SilkWaves, 80, 90, 35)),
            (english!("Nothing behind the window"), json!({})),
        ],
        picture: seen_bare(),
        detail: None,
    }
}

/// How plain, how fast and how large the picture is, and what it is made of.
fn put_together(_: &Studio) -> Vec<Block> {
    vec![
        looks::rows(&["backdrop-kind", "backdrop-strength", "backdrop-speed", "backdrop-scale"]),
        // For translators: a heading over blocks that a moving picture behind the window is put together from.
        ui::text(format!("### {}", t!("Put it together yourself"))),
        looks::blocks(),
    ]
}

// ------------------------------------------------------------------------------------------------------- In the air

/// What a look says for all that is in its air. It stands alone in a list, as one of a list is thrown.
fn in_air(all: &[Emitter]) -> Json {
    json!({ "emitters": [all] })
}

/// Specks of `draw`, `many` of a hundred, so large, which go so far across and down in a second.
fn drifting(draw: Mote, many: u8, size: (u16, u16), velocity: (i16, i16)) -> Emitter {
    Emitter {
        amount: Percent::new(many),
        size,
        velocity,
        ..Emitter::new(draw)
    }
}

fn emoji(text: &str) -> Mote {
    Mote::Motif(Motif::Emoji(text.into()))
}

fn sign(name: &str) -> Mote {
    Mote::Motif(Motif::parse(name).unwrap_or_else(|| Motif::Emoji("✨".into())))
}

fn in_roles<const N: usize>(roles: [Role; N]) -> glint_model::style::Inks {
    roles.into_iter().map(Ink::Of).collect()
}

/// Leaves that the wind takes along.
fn leaves(text: &str, many: u8) -> Emitter {
    Emitter {
        sway: (34, Percent::new(35)),
        tumble: true,
        spin: 60,
        spread: Percent::new(60),
        ..drifting(emoji(text), many, (14, 24), (-90, 52))
    }
}

/// Bits of paper in four colors.
fn confetti() -> Vec<Emitter> {
    let inks = in_roles([Role::Red, Role::Yellow, Role::Teal, Role::Purple]);
    let falls = |speck: Speck, many: u8, size: (u16, u16)| Emitter {
        sway: (26, Percent::new(65)),
        tumble: true,
        spin: 120,
        spread: Percent::new(60),
        inks,
        ..drifting(Mote::Speck(speck), many, size, (0, 95))
    };
    vec![falls(Speck::Disk, 14, (4, 9)), falls(Speck::Streak, 10, (8, 14))]
}

/// Snow that the wind drives before it.
fn storm() -> Vec<Emitter> {
    let driven = |many: u8, size: (u16, u16), velocity: (i16, i16)| Emitter {
        planes: 4,
        spread: Percent::new(45),
        velocity,
        amount: Percent::new(many),
        size,
        ..Specks::Snow.emitter()
    };
    vec![driven(60, (1, 4), (-300, 150)), driven(16, (5, 9), (-380, 190))]
}

/// Stars that fall now and then, among others that stay.
fn falling_stars() -> Vec<Emitter> {
    let falls = Emitter {
        planes: 1,
        spread: Percent::new(35),
        life: FadeCurve::FadeOut,
        halo: true,
        inks: in_roles([Role::Text]),
        ..drifting(Mote::Speck(Speck::Streak), 2, (40, 90), (-460, 250))
    };
    vec![Specks::Twinkles.emitter(), falls]
}

/// What rises from the foot of the window and is paler the higher it is.
fn rising(name: &str, roles: [Role; 2]) -> Emitter {
    Emitter {
        from: SpawnEdge::Bottom,
        sway: (24, Percent::new(30)),
        spread: Percent::new(55),
        life: FadeCurve::FadeOut,
        inks: in_roles(roles),
        ..drifting(sign(name), 7, (12, 24), (4, -46))
    }
}

/// The ways to have something in the air.
fn airs() -> Kind {
    let ready = |start: Specks| (start.name(), in_air(&[start.emitter()]));
    let both = |one: Specks, other: Specks| in_air(&[one.emitter(), other.emitter()]);
    Kind {
        id: "air-ways",
        of: &["emitters"],
        ways: vec![
            ready(Specks::Snow),
            ready(Specks::Fireflies),
            ready(Specks::Petals),
            // For translators: something in the air of the window: stars that fall now and then.
            (english!("Falling stars"), in_air(&falling_stars())),
            ready(Specks::Bubbles),
            // For translators: something in the air of the window: bits of colored paper, as at a party.
            (english!("Confetti"), in_air(&confetti())),
            ready(Specks::Rain),
            ready(Specks::Embers),
            // For translators: something in the air of the window: leaves that the wind takes along.
            (english!("Autumn wind"), in_air(&[leaves("🍂", 7), leaves("🍁", 5)])),
            ready(Specks::Dust),
            // For translators: something in the air of the window: notes that rise.
            (
                english!("Music in the air"),
                in_air(&[
                    rising("music", [Role::Accent, Role::Second]),
                    rising("music-2", [Role::Second, Role::Accent]),
                ]),
            ),
            ready(Specks::Twinkles),
            // For translators: something in the air of the window: snow that the wind drives before it.
            (english!("Snowstorm"), in_air(&storm())),
            // For translators: something in the air of the window: fireflies under the stars.
            (
                english!("Night in the garden"),
                both(Specks::Fireflies, Specks::Twinkles),
            ),
            // For translators: something in the air of the window: hearts that rise.
            (
                english!("Rising hearts"),
                in_air(&[rising("heart", [Role::Pink, Role::Red])]),
            ),
            // For translators: something in the air of the window: sparks over a fire that goes out, with ash.
            (english!("Sparks and ash"), both(Specks::Embers, Specks::Dust)),
            // For translators: something in the air of the window: fine rain and rings where it falls into water.
            (english!("Rain on a pond"), both(Specks::Rain, Specks::Bubbles)),
            (english!("Nothing in the air"), json!({})),
        ],
        picture: seen_bare(),
        detail: None,
    }
}

/// All that there is to say of what is in the air, and its wind, which is taken hold of in the window.
fn in_the_wind(_: &Studio) -> Vec<Block> {
    vec![looks::handles_of("wind")]
}

// -------------------------------------------------------------------------------------------------------- The page

/// What Glint itself has something for, and the studio nothing beside it.
struct Only(fn() -> Vec<Block>);

impl Side for Only {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        (self.0)()
    }
}

/// What lives in the window.
#[must_use]
pub fn living(studio: &Studio) -> Rc<dyn Side> {
    let shelf = |kind: Kind, label: &'static str, below: fn(&Studio) -> Vec<Block>| Shelf {
        kind,
        label,
        below: Some(below),
        sections: &[],
    };
    let only = |id: &'static str, label: &'static str, blocks: fn() -> Vec<Block>| Within {
        id,
        label,
        side: Rc::new(Only(blocks)),
    };
    shelved(
        studio,
        vec![
            // For translators: a tab: moving pictures behind the window.
            shelf(backdrops(), english!("Behind the window"), put_together),
            // For translators: a tab: snow, leaves or sparks that drift over the window.
            shelf(airs(), english!("In the air"), in_the_wind),
        ],
        vec![
            // For translators: a tab: a look that has other colors in the morning than at night.
            Within {
                id: DAY,
                label: english!("Time of day"),
                side: days(studio),
            },
            // For translators: a tab: a look that is another among music or pictures than elsewhere.
            only(PLACES, english!("By place"), || vec![looks::places()]),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::{is_same, plain, style_of, with_style};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::Look;
    use glint_model::style::Style;

    #[test]
    fn each_way_is_said_as_glint_says_it_and_no_two_are_alike() {
        for kind in [backdrops(), airs()] {
            let mut all: Vec<Json> = Vec::new();
            for (label, says) in &kind.ways {
                // One of a list is thrown.
                let said = says.get("emitters").and_then(|all| all.get(0)).cloned();
                let said = said.map_or_else(|| says.clone(), |all| json!({ "emitters": all }));
                let read: Style = serde_json::from_value(said.clone()).expect("a style");
                let mut written = serde_json::to_value(&read).expect("a style");
                let usual = serde_json::to_value(Style::default()).expect("a style");
                if let (Some(written), Some(usual)) = (written.as_object_mut(), usual.as_object()) {
                    written.retain(|key, value| usual.get(key) != Some(value));
                }
                assert_eq!(written, said, "{label}");
                assert!(!all.contains(&said), "{label} is another");
                all.push(said);
            }
            assert_eq!(all.len(), 18, "three times six of them");
        }
    }

    #[test]
    fn what_lives_in_the_window_goes_on_with_a_press_and_off_again() {
        let (window, page) = begun(Look::default(), Some(Tab::Living));
        for (tab, list, key) in [
            ("Behind the window", "backdrop-ways", "backdropFx"),
            ("In the air", "air-ways", "emitters"),
        ] {
            page.tab(tab);
            let before = window.theme();
            assert_eq!(page.list(list).tiles().len(), 6, "{tab}");
            page.list(list).tick(1);
            assert!(!window.at(&format!("/style/{key}")).is_null(), "{tab}");
            assert_eq!(page.list(list).ticked(), [1], "{tab}");
            page.press("Undo");
            assert!(is_same(&window.theme(), &before), "{tab}");
        }
    }

    #[test]
    fn nothing_of_a_picture_that_only_one_side_had_is_left() {
        let own = [("dark", Some(json!({ "backdropFx": "nebula", "accent": "#c81e1e" })))];
        let (window, page) = begun(Look::of(with_style(&plain(""), own)), Some(Tab::Living));
        let list = page.list("backdrop-ways");
        let nth = list
            .titles()
            .iter()
            .position(|title| title != "Nothing behind the window");
        list.tick(nth.expect("a picture"));
        let theme = window.theme();
        assert_eq!(style_of(&theme)["dark"], json!({ "accent": "#c81e1e" }));
        assert!(style_of(&theme).contains_key("backdropFx"));
    }

    #[test]
    fn glints_own_surfaces_stand_on_their_tabs() {
        let (_window, page) = begun(Look::default(), Some(Tab::Living));
        let surfaces = || -> Vec<Json> {
            let blocks = page.blocks().into_iter();
            let all = blocks.map(|block| block["surface"].clone());
            all.filter(|surface| !surface.is_null()).collect()
        };
        for (tab, surface) in [
            ("Behind the window", json!({ "kind": "blocks" })),
            ("In the air", json!({ "kind": "handles", "of": "wind" })),
            ("Time of day", json!({ "kind": "day" })),
            ("By place", json!({ "kind": "places" })),
        ] {
            page.tab(tab);
            assert_eq!(surfaces(), [surface], "{tab}");
        }
    }
}
