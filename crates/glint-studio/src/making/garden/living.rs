//! The genes that came with what a look can have since: how corners are cut and lines are drawn, what glass is ground as,
//! what drifts through the air, the picture behind the window that is worked out, and the shapes of tabs and of what
//! stands beside them. They are thrown with dice of their own, after all others.

use super::options::value_of;
use crate::making::chance::Dice;
use crate::making::js;
use crate::making::options::option;
use crate::making::theme::{Part, Theme, style_of, with_side, with_style};
use glint_model::num::{saturating_i16, saturating_u8, saturating_u16};
use glint_model::style::craft::specks::Start;
use glint_model::style::{BackdropFx, BackdropPreset, BackdropSource, Emitter, ShaderProgram, Style};
use glint_model::wallpaper::Percent;
use serde_json::{Map, Value as Json, json};

/// What a gene has a look say. What is `None` is as Glint comes.
type Says = Vec<(&'static str, Option<Json>)>;

/// Something that moves together.
struct Gene {
    /// The part of the look that it is in.
    part: Part,
    /// How wild children have to be at the least for one to get it that has nothing of it, from 0 to 1.
    from: f64,
    /// What there has to be for a tame child to have it changed a little.
    keys: &'static [&'static str],
    moves: fn(&Theme, &mut Dice) -> Says,
}

/// All of them.
const GENES: [Gene; 8] = [
    Gene {
        part: Part::Shapes,
        from: 0.25,
        keys: &["cornerShape"],
        moves: cuts,
    },
    Gene {
        part: Part::Shapes,
        from: 0.35,
        keys: &["lineStyle", "lineWidth"],
        moves: lines,
    },
    Gene {
        part: Part::Shapes,
        from: 0.4,
        keys: &["material"],
        moves: glass,
    },
    Gene {
        part: Part::Background,
        from: 0.45,
        keys: &["emitters"],
        moves: air,
    },
    Gene {
        part: Part::Background,
        from: 0.5,
        keys: &["backdropFx"],
        moves: shader,
    },
    Gene {
        part: Part::Bars,
        from: 0.3,
        keys: &["tabShape", "crumbStyle", "railStyle"],
        moves: tabs,
    },
    Gene {
        part: Part::Bars,
        from: 0.35,
        keys: &["headEffect", "headTracking"],
        moves: letters,
    },
    Gene {
        part: Part::Files,
        from: 0.4,
        keys: &["marks"],
        moves: marks,
    },
];

/// The words that can be chosen for `key`.
fn words_of(key: &str) -> &'static [&'static str] {
    option(key).and_then(|option| option.of.as_deref()).unwrap_or_default()
}

/// One of the words for `key` that the look doesn't have.
fn other_word(theme: &Theme, key: &str, throws: &mut Dice) -> Option<Json> {
    let now = value_of(theme, key);
    let others: Vec<&str> = words_of(key).iter().copied().filter(|word| now != *word).collect();
    throws.one_of(&others).map(|word| json!(word))
}

fn is_word(theme: &Theme, key: &str, words: &[&str]) -> bool {
    value_of(theme, key).as_str().is_some_and(|word| words.contains(&word))
}

// ------------------------------------------------------------------------------------------------------- Shapes

/// Corners in another cut, all of them or for tabs and buttons a cut of their own.
fn cuts(theme: &Theme, throws: &mut Dice) -> Says {
    let mut says: Says = vec![("cornerShape", other_word(theme, "cornerShape", throws))];
    // A corner that is hardly round has no room for a cut.
    if is_word(theme, "corners", &["square", "slight"]) {
        says.push(("corners", Some(json!(throws.one(&["soft", "round"])))));
    }
    for key in ["cornerShapeTabs", "cornerShapeControls"] {
        let own = throws
            .does(0.2)
            .then(|| other_word(theme, "cornerShape", throws))
            .flatten();
        says.push((key, own));
    }
    says
}

/// Lines in another style, as wide as that needs.
fn lines(theme: &Theme, throws: &mut Dice) -> Says {
    let style = other_word(theme, "lineStyle", throws);
    let width = match style.as_ref().and_then(Json::as_str) {
        Some("double" | "ridge") => "bold",
        Some("glow") => throws.one(&["medium", "thick"]),
        Some("solid") => throws.one(&["hairline", "medium", "thick"]),
        _ => throws.one(&["thick", "bold"]),
    };
    let mut says: Says = vec![("lineStyle", style), ("lineWidth", Some(json!(width)))];
    if is_word(theme, "lines", &["none"]) {
        says.push(("lines", Some(json!("soft"))));
    }
    says
}

/// A whole number from `least` to `most`.
fn whole(throws: &mut Dice, least: f64, most: f64) -> Json {
    js::num(throws.whole(least, most))
}

/// Glass that is ground in another way. A look that has none gets some on what floats, or on its panels.
fn glass(theme: &Theme, throws: &mut Dice) -> Says {
    let mut material = Map::new();
    let mut puts = |key: &str, value: Json| material.insert(key.to_owned(), value);
    let profile = throws.one(&["quarterCircle", "squircle", "chamferFlat", "doubleRidge", "concaveLens"]);
    puts("bevelProfile", json!(profile));
    puts("bevelDepth", whole(throws, 8.0, 40.0));
    puts("refraction", whole(throws, 6.0, 36.0));
    puts("dispersion", whole(throws, 0.0, 36.0));
    puts("blur", whole(throws, 2.0, 32.0));
    puts("saturation", whole(throws, 60.0, 220.0));
    puts("rimIntensity", whole(throws, 60.0, 180.0));
    if throws.does(0.45) {
        let finish = throws.one(&["frostedCrystal", "brushedMetal", "paperFiber", "linen", "iridescent"]);
        puts("finish", json!(finish));
    }
    if throws.does(0.15) {
        puts("lightMode", json!("pointer"));
    }
    let mut says: Says = vec![("material", Some(Json::Object(material)))];
    if is_word(theme, "glass", &["none"]) {
        says.push(("glass", Some(json!(throws.one(&["floats", "panels"])))));
    }
    says
}

// ------------------------------------------------------------------------------------------------------- The air

/// `number` with up to `share` of it more or less.
fn about(number: f64, share: f64, throws: &mut Dice) -> f64 {
    number * throws.between(1.0 - share, 1.0 + share)
}

/// The specks of `emitter`, with everything that they are a little otherwise.
fn varied(emitter: &Emitter, throws: &mut Dice) -> Emitter {
    let size = |size: u16, throws: &mut Dice| {
        let made = saturating_u16(about(f64::from(size), 0.35, throws).round());
        made.clamp(*Emitter::SIZES.start(), *Emitter::SIZES.end())
    };
    let fast = |fast: i16, throws: &mut Dice| saturating_i16(about(f64::from(fast), 0.4, throws).round());
    let amount = about(f64::from(emitter.amount.get()), 0.4, throws).clamp(3.0, 70.0);
    let (least, most) = (size(emitter.size.0, throws), size(emitter.size.1, throws));
    Emitter {
        amount: Percent::new(saturating_u8(amount.round())),
        size: (least.min(most), least.max(most)),
        velocity: (fast(emitter.velocity.0, throws), fast(emitter.velocity.1, throws)),
        planes: throws.one(&[2, 3, 4]),
        spread: Percent::new(saturating_u8(throws.whole(10.0, 70.0))),
        ..emitter.clone()
    }
}

/// What the look says as `key`, as Glint reads it.
fn read(theme: &Theme, key: &str) -> Option<Style> {
    let said = style_of(theme).get(key)?.clone();
    serde_json::from_value(json!({ key: said })).ok()
}

/// Other specks in the air, or those that there are a little otherwise. They are there in the place of weather.
fn air(theme: &Theme, throws: &mut Dice) -> Says {
    let own: Vec<Emitter> = read(theme, "emitters").map_or_else(Vec::new, |style| style.emitters.to_vec());
    let made: Vec<Emitter> = if own.is_empty() || throws.does(0.3) {
        let ready: Vec<Start> = Start::ALL.to_vec();
        let first = throws.one_of(&ready).copied().unwrap_or_default();
        vec![varied(&first.emitter(), throws)]
    } else {
        own.iter().map(|emitter| varied(emitter, throws)).collect()
    };
    vec![("emitters", Some(json!(made))), ("weather", None)]
}

// ------------------------------------------------------------------------------------------------------- The shader

/// The colors that the steps of a picture can name. The window's own stays, as words are read on it.
const NAMED: [&str; 4] = ["@accent", "@second", "@glow", "@folder"];

/// The steps of a program with some of its numbers and its colors otherwise. `None` where Glint wouldn't read that.
fn bred(program: &ShaderProgram, throws: &mut Dice) -> Option<ShaderProgram> {
    let mut steps = json!(program);
    for step in steps.as_array_mut()?.iter_mut().filter_map(Json::as_array_mut) {
        // What it does, and where the outcome goes, stay.
        for value in step.iter_mut().skip(2) {
            vary(value, throws);
        }
    }
    ShaderProgram::read(&steps).ok()
}

/// One value of a step, a little otherwise.
fn vary(value: &mut Json, throws: &mut Dice) {
    match value {
        Json::Number(number) => {
            let now = number.as_f64().unwrap_or_default();
            // 0 and 1 are the ends of things, and whole numbers count something.
            if now.fract() != 0.0 && throws.does(0.6) {
                *value = js::num(js::round(about(now, 0.3, throws) * 1000.0) / 1000.0);
            }
        }
        Json::Array(all) => all.iter_mut().for_each(|value| vary(value, throws)),
        Json::String(name) if NAMED.contains(&name.as_str()) && throws.does(0.25) => {
            *value = json!(throws.one(&NAMED));
        }
        _ => {}
    }
}

/// Another picture behind the window, or the one that there is a little otherwise. A scene and a pattern would lie on it.
fn shader(theme: &Theme, throws: &mut Dice) -> Says {
    let own = read(theme, "backdropFx").and_then(|style| style.backdrop);
    let what = match &own {
        Some(fx) if throws.does(0.75) => {
            bred(fx.program(), throws).map_or_else(|| fx.what.clone(), BackdropSource::Custom)
        }
        _ => BackdropSource::Preset(
            throws
                .one_of(BackdropPreset::ALL)
                .copied()
                .unwrap_or(BackdropPreset::Aurora),
        ),
    };
    let mut level = |least: f64, most: f64| Percent::new(saturating_u8(throws.whole(least, most)));
    let made = BackdropFx {
        strength: level(28.0, 80.0),
        speed: level(8.0, 60.0),
        scale: level(25.0, 85.0),
        ..BackdropFx::new(what)
    };
    vec![("backdropFx", Some(json!(made))), ("scene", None), ("pattern", None)]
}

// ------------------------------------------------------------------------------------------------------- The bars

/// Another shape of tabs, and sometimes another address and another sidebar.
fn tabs(theme: &Theme, throws: &mut Dice) -> Says {
    let mut says: Says = vec![("tabShape", other_word(theme, "tabShape", throws))];
    for (key, often) in [("crumbStyle", 0.5), ("railStyle", 0.4), ("treeGuides", 0.4)] {
        if throws.does(often) {
            says.push((key, other_word(theme, key, throws)));
        }
    }
    says
}

/// Something done to the letters of the name in the head.
fn letters(theme: &Theme, throws: &mut Dice) -> Says {
    let effect = other_word(theme, "headEffect", throws);
    let tracking = throws.does(0.6).then(|| other_word(theme, "headTracking", throws));
    let mut says: Says = vec![("headEffect", effect)];
    says.extend(tracking.map(|tracking| ("headTracking", tracking)));
    says
}

/// Another mark of what is selected, but none that needs a drawing.
fn marks(theme: &Theme, throws: &mut Dice) -> Says {
    let now = value_of(theme, "marks");
    let words = words_of("marks").iter().copied();
    let others: Vec<&str> = words.filter(|word| *word != "frame" && now != *word).collect();
    vec![("marks", throws.one_of(&others).map(|word| json!(word)))]
}

// ------------------------------------------------------------------------------------------------------- The child

/// Whether something is drawn behind the window that belongs to this look alone, or there is much to be seen of a scene.
fn has_a_picture(theme: &Theme) -> bool {
    let says_own = |style: &Map<String, Json>| {
        ["scene", "pattern"]
            .iter()
            .any(|key| style.get(*key) == Some(&json!("own")))
    };
    let style = style_of(theme);
    says_own(style)
        || ["light", "dark"]
            .iter()
            .filter_map(|side| style.get(*side)?.as_object())
            .any(says_own)
}

/// `theme` with what a gene has it say, for both of its sides: what one has for itself would hide it.
fn with_all(theme: &Theme, says: &Says) -> Theme {
    // What is as Glint comes isn't said.
    let said = says.iter().map(|(key, value)| {
        let usual = option(key).map(|option| option.usual.said());
        (*key, value.clone().filter(|value| usual.as_ref() != Some(value)))
    });
    let made = with_style(theme, said);
    [false, true].into_iter().fold(made, |made, is_dark| {
        with_side(&made, is_dark, says.iter().map(|(key, _)| (*key, None)))
    })
}

/// A child with something more of what lives, how it is cut and what it is made of. How much depends on how `wild` it is,
/// from 0 to 1, and on what it has from its parents already: only parts that are `free` change.
#[must_use]
pub fn enlivened(theme: &Theme, wild: f64, free: &[Part], throws: &mut Dice) -> Theme {
    let style = style_of(theme);
    let has_some = |gene: &Gene| gene.keys.iter().any(|key| style.contains_key(*key));
    let is_able = |gene: &&Gene| free.contains(&gene.part) && (wild >= gene.from || has_some(gene));
    let able: Vec<&Gene> = GENES.iter().filter(is_able).collect();
    let mut left = saturating_u8(throws.whole(0.0, 0.6 + 2.2 * wild));
    let mut made = theme.clone();
    for gene in throws.mixed(&able) {
        if left == 0 {
            break;
        }
        // What was drawn for this look isn't thrown away for a picture that anybody has.
        if gene.keys == ["backdropFx"] && has_a_picture(&made) {
            continue;
        }
        left -= 1;
        made = with_all(&made, &(gene.moves)(&made, throws));
    }
    made
}

#[cfg(test)]
mod tests {
    use super::super::{How, children};
    use super::*;
    use crate::making::check::{faults, unknown};
    use crate::making::modes::sides_of;
    use crate::making::options::before;
    use crate::making::poster::tests::THEMES;
    use crate::making::seen::seen_of;
    use crate::making::theme::{is_alike_in, plain};
    use glint_model::num::nearest_f64;

    fn born(parents: &[Theme], wild: f64, seed: f64, locked: &[Part]) -> Vec<Theme> {
        let colors_on = |theme: &Theme, is_dark: bool| seen_of(theme, is_dark);
        let how = How {
            count: 12,
            seed,
            wild,
            locked,
            seen: &colors_on,
        };
        children(parents, &how)
    }

    #[test]
    fn wild_children_get_all_that_lives_and_glint_reads_every_one_of_them() {
        let mut found: Vec<&str> = Vec::new();
        for seed in 0..12_u8 {
            for child in born(&[plain("One")], 100.0, f64::from(seed), &[]) {
                assert_eq!(unknown(&child), [""; 0]);
                found.extend(
                    GENES
                        .iter()
                        .flat_map(|gene| gene.keys)
                        .filter(|key| style_of(&child).contains_key(**key)),
                );
            }
        }
        for gene in &GENES {
            assert!(gene.keys.iter().any(|key| found.contains(key)), "{:?}", gene.keys);
        }
    }

    #[test]
    fn tame_children_have_nothing_new_and_a_look_of_before_has_none_at_all() {
        let keys = [
            "cornerShape",
            "lineStyle",
            "material",
            "emitters",
            "backdropFx",
            "tabShape",
            "headEffect",
        ];
        let has_one = |child: &Theme| keys.iter().any(|key| style_of(child).contains_key(*key));
        assert!(!born(&[plain("One")], 10.0, 3.0, &[]).iter().any(has_one));
        let _before = before::go_back();
        assert!(!born(&[plain("One")], 100.0, 3.0, &[]).iter().any(has_one));
    }

    #[test]
    fn a_picture_that_is_worked_out_is_bred_and_two_parents_give_what_they_have() {
        let moon = json!({ "kind": "custom", "ops": [
            ["circle", "r1", "p", [0.9, -0.5], 0.3], ["smoothstep", "r1", 0.01, -0.01, "r1"],
            ["mix", "r0", "@window", "@second", "r1"],
        ] });
        let one = with_style(
            &plain("One"),
            [("backdropFx", Some(moon)), ("cornerShape", Some(json!("notch")))],
        );
        let specks = json!([Start::Embers.emitter()]);
        let other = with_style(
            &plain("Other"),
            [("emitters", Some(specks)), ("tabShape", Some(json!("ribbons")))],
        );
        let all: Vec<Theme> = (0..6_u8)
            .flat_map(|seed| born(std::slice::from_ref(&one), 90.0, f64::from(seed), &[]))
            .collect();
        let bred = |child: &&Theme| {
            let fx = read(child, "backdropFx").and_then(|style| style.backdrop);
            fx.is_some_and(|fx| matches!(fx.what, BackdropSource::Custom(_)))
                && style_of(child).get("backdropFx") != style_of(&one).get("backdropFx")
        };
        assert!(all.iter().filter(bred).count() > 2, "some have it a little otherwise");
        let both = born(&[one, other], 60.0, 1.0, &[]);
        let has = |key: &str| both.iter().any(|child| style_of(child).contains_key(key));
        assert!(has("cornerShape") && has("tabShape") && has("emitters") && has("backdropFx"));
    }

    #[test]
    fn what_is_locked_stays_as_it_is_and_words_are_read_as_before() {
        for (seed, parent) in THEMES.iter().step_by(19).enumerate() {
            let locked = [Part::Shapes, Part::Bars];
            for child in born(std::slice::from_ref(parent), 100.0, nearest_f64(seed), &locked) {
                assert!(locked.iter().all(|part| is_alike_in(*part, &child, parent)));
                let side = sides_of(&child).first().copied().unwrap_or(false);
                assert_eq!(
                    faults(&seen_of(&child, side), "sheet")
                        .iter()
                        .filter(|one| one.id == "sheet")
                        .count(),
                    0
                );
            }
        }
    }
}
