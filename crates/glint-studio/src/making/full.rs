//! Looks that say nearly all that a theme can, thrown by chance: whatever the studio makes of one, Glint reads the whole
//! of it.

use super::chance::dice;
use super::check::{mended, ready, unknown};
use super::color::{fill_of, is_blend, text_of};
use super::effects::{EFFECTS, Sides};
use super::eyes::{EYES, seen_through};
use super::garden::{How, children};
use super::mix::{Mix, blended};
use super::modes::{other_side, swapped};
use super::seen::seen_of;
use super::theme::{FILLS, PARTS, Theme, side_of, style_of};
use super::wholes::thrown::look;
use serde_json::{Map, Value as Json};

/// Some looks. Each two of them have a drawing by the same name.
fn looks(seed: f64, many: usize) -> Vec<Theme> {
    let mut throws = dice(seed);
    let own = [["moon", "leaf"], ["leaf", "wave"], ["wave", "moon"]];
    let one = |nth: usize| look(&format!("Look {nth}"), &mut throws, &own[nth % own.len()]);
    (0..many).map(one).collect()
}

fn sides(theme: &Theme) -> Sides {
    Sides {
        light: seen_of(theme, false),
        dark: seen_of(theme, true),
    }
}

/// Each ground that some colors say as a blend has what is nearest to that beside it.
fn assert_twins(colors: &Map<String, Json>, what: &str) {
    for key in FILLS {
        let Some(blend) = colors.get(&format!("{key}Fill")).and_then(Json::as_str) else {
            continue;
        };
        assert!(is_blend(blend), "{what}: {key}Fill is {blend}");
        let nearest = text_of(&fill_of(blend));
        assert_eq!(
            colors.get(key).and_then(Json::as_str),
            Some(nearest.as_str()),
            "{what}: {key}"
        );
    }
}

/// Glint reads all of `theme`, and draws the same in it as an older one.
fn assert_whole(theme: &Theme, what: &str) {
    let at = |key: &String| match key.split_once('.') {
        Some((side, key)) => style_of(theme)[side].get(key),
        None => style_of(theme).get(key),
    };
    let unknown = unknown(theme);
    let said: Vec<Option<&Json>> = unknown.iter().map(at).collect();
    assert_eq!(unknown, [""; 0], "{what}: {said:?}");
    let Sides { light, dark } = sides(theme);
    let points = ready(theme, &light, &dark, &[]);
    assert!(
        points.iter().all(|point| point.is_done || point.id != "shapes"),
        "{what}"
    );
    for is_dark in [false, true] {
        assert_twins(side_of(theme, is_dark), what);
    }
    let stops = style_of(theme).get("cycle").and_then(|cycle| cycle["stops"].as_array());
    for stop in stops.into_iter().flatten() {
        for side in ["light", "dark"] {
            if let Some(side) = stop[side].as_object() {
                assert_twins(side, &format!("{what} at {}", stop["hour"]));
            }
        }
    }
}

#[test]
fn a_look_that_says_everything_is_known() {
    for theme in looks(1.0, 30) {
        assert_whole(&theme, "as it is");
    }
}

#[test]
fn each_effect_leaves_a_look_that_glint_reads_whole() {
    for theme in looks(2.0, 3) {
        for effect in EFFECTS.iter() {
            for strength in [0.2, 0.7, 1.0] {
                let made = effect.make(&theme, strength, &sides(&theme));
                assert_whole(&made, &format!("{} at {strength}", effect.id));
            }
        }
    }
}

#[test]
fn what_is_mixed_or_grown_of_two_looks_is_one_that_glint_reads_whole() {
    let all = looks(3.0, 6);
    for pair in all.windows(2) {
        for colors in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let mix = Mix {
                colors,
                ..Mix::default()
            };
            assert_whole(
                &blended(&pair[0], &pair[1], &mix, &seen_of),
                &format!("mixed at {colors}"),
            );
        }
        for (nth, locked) in [&[][..], &PARTS[..2]].into_iter().enumerate() {
            let how = How {
                count: 6,
                seed: 40.0,
                wild: 0.8,
                locked,
                seen: &seen_of,
            };
            for child in children(pair, &how) {
                assert_whole(&child, &format!("grown {nth}"));
            }
        }
    }
}

#[test]
fn a_look_can_be_mended_turned_and_seen_through_other_eyes() {
    for theme in looks(4.0, 8) {
        let Sides { light, dark } = sides(&theme);
        assert_whole(&swapped(&theme), "swapped");
        for (is_dark, seen) in [(false, &light), (true, &dark)] {
            assert_whole(&mended(&theme, is_dark, seen), "mended");
            assert_whole(&other_side(&theme, is_dark, seen), "with another side");
        }
        for eye in EYES {
            assert_whole(&seen_through(&theme, eye.id, &light, &dark), eye.id);
        }
    }
}
