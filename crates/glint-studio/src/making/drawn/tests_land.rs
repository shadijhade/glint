use super::maker::Slider;
use super::noise::in_round;
use super::rounds::{heights_of, highest_of, range_of, rounds_at};
use super::{MAKERS, Maker};
use crate::making::chance::{dice, hash_of};
use crate::making::js;
use crate::making::record::Record;
use glint_model::num::saturating_usize;

/// The makers of light, landscapes and the sky.
const LAND: [&str; 11] = [
    "lights",
    "mountains",
    "hills",
    "dunes",
    "waves",
    "reeds",
    "leaves",
    "rain",
    "sand",
    "stars",
    "orbits",
];

const SEEDS: [f64; 4] = [1.0, 7.0, 42.0, 12345.0];

/// The value of each slider of `maker`, as `of` says.
fn values_of(maker: &Maker, mut of: impl FnMut(&Slider) -> f64) -> Record<f64> {
    maker.sliders.iter().map(|slider| (slider.id, of(slider))).collect()
}

/// A line for each drawing of the makers of landscapes, with its length and its hash: in each use, from four seeds,
/// with all sliders as usual, at their least and at their most, and twice with values that are thrown, on no step
/// between their ends.
fn drawings() -> Vec<String> {
    let mut all = Vec::new();
    for id in LAND {
        let maker = MAKERS.iter().find(|maker| maker.id == id).expect(id);
        for what in maker.uses {
            for seed in SEEDS {
                let mut throws = dice(seed + 1000.0);
                let settings = [
                    ("usual", values_of(maker, |slider| slider.usual)),
                    ("least", values_of(maker, |slider| slider.least)),
                    ("most", values_of(maker, |slider| slider.most)),
                    (
                        "thrown1",
                        values_of(maker, |slider| throws.between(slider.least, slider.most)),
                    ),
                    (
                        "thrown2",
                        values_of(maker, |slider| throws.between(slider.least, slider.most)),
                    ),
                ];
                for (setting, values) in settings {
                    let svg = maker.draw(*what, seed, &values);
                    all.push(format!(
                        "{id} {} {} {setting}: {} {}",
                        what.name(),
                        js::text(seed),
                        js::length(&svg),
                        hash_of(&svg)
                    ));
                }
            }
        }
    }
    all
}

/// The lines of `made` that are not what the script wrote in `gold`, each with what the script wrote there.
fn differing(made: &[String], gold: &str) -> Vec<String> {
    let gold: Vec<&str> = gold
        .trim_end()
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    assert_eq!(made.len(), gold.len(), "as many lines as the script wrote");
    made.iter()
        .zip(gold)
        .filter(|(made, gold)| made != gold)
        .map(|(made, gold)| format!("{made} (the script: {gold})"))
        .collect()
}

/// What the script draws for the same: `scratchpad/gold/drawn1_makers.ts` under Deno.
#[test]
fn light_landscapes_and_the_sky_are_drawn_as_the_script_draws_them() {
    let differing = differing(&drawings(), include_str!("../gold/drawn_land.txt"));
    assert!(differing.is_empty(), "{}", differing.join("\n"));
}

/// How many corners of thrown heights a land has each way, before it begins anew.
const CORNERS: f64 = 16.0;

/// Land of thrown heights at the corners of squares so `wide`, and soft between them. It is made of sums and products
/// only, which every language reckons the same to the last digit; a sine is not.
fn land_of(seed: f64, wide: f64) -> impl Fn(f64, f64) -> f64 {
    let mut throws = dice(seed);
    let corners: Vec<f64> = (0..saturating_usize(CORNERS * CORNERS))
        .map(|_| throws.between(-1.0, 1.0))
        .collect();
    let at = move |column: f64, row: f64| {
        corners[saturating_usize(in_round(row, CORNERS) * CORNERS + in_round(column, CORNERS))]
    };
    move |x, y| {
        let (column, row) = ((x / wide).floor(), (y / wide).floor());
        let (right, below) = (x / wide - column, y / wide - row);
        let (far, down) = (right * right * (3.0 - 2.0 * right), below * below * (3.0 - 2.0 * below));
        let over = at(column, row) + (at(column + 1.0, row) - at(column, row)) * far;
        let under = at(column, row + 1.0) + (at(column + 1.0, row + 1.0) - at(column, row + 1.0)) * far;
        over + (under - over) * down
    }
}

/// The places of a line, each with all the digits of its numbers.
fn places_of(round: &[[f64; 2]]) -> String {
    let places: Vec<String> = round
        .iter()
        .map(|[x, y]| format!("{} {}", js::text(*x), js::text(*y)))
        .collect();
    places.join(" ")
}

/// The heights of a few lands, how low and how high they get, where they are highest, and the lines round them at
/// seven levels, with all the digits of each number.
fn lines_round_heights() -> Vec<String> {
    let mut all = Vec::new();
    for (seed, wide, high, step, square) in [
        (1.0, 1600.0, 1000.0, 30.4, 140.0),
        (7.0, 1000.0, 100.0, 11.0, 60.0),
        (42.0, 480.0, 480.0, 16.0, 75.0),
        (12345.0, 640.0, 360.0, 8.0, 50.0),
    ] {
        let name = js::text(seed);
        let heights = heights_of(&land_of(seed, square), wide, high, step);
        let (least, most) = range_of(&heights);
        let places: Vec<String> = heights.high.iter().map(|one| js::text(*one)).collect();
        all.push(format!(
            "{name} heights: {} {} {} {}",
            heights.across,
            heights.down,
            js::text(heights.step),
            hash_of(&places.join(" "))
        ));
        all.push(format!("{name} range: {} {}", js::text(least), js::text(most)));
        let [x, y] = highest_of(&heights, |_, _| true);
        all.push(format!("{name} highest: {} {}", js::text(x), js::text(y)));
        let [x, y] = highest_of(&heights, |x, _| x > wide / 2.0);
        all.push(format!("{name} highest at the right: {} {}", js::text(x), js::text(y)));
        for nth in [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0] {
            let level = least + ((most - least) * nth) / 8.0;
            let rounds = rounds_at(&heights, level);
            let places: Vec<String> = rounds.iter().map(|round| places_of(round)).collect();
            let counts: Vec<String> = rounds.iter().map(|round| round.len().to_string()).collect();
            all.push(format!(
                "{name} rounds at {}: {} of {}: {}",
                js::text(level),
                rounds.len(),
                counts.join(" "),
                hash_of(&places.join("\n"))
            ));
        }
    }
    all
}

/// What the script finds for the same: `scratchpad/gold/drawn1_rounds.ts` under Deno.
#[test]
fn the_lines_round_the_heights_of_a_land_are_where_the_script_has_them() {
    let differing = differing(&lines_round_heights(), include_str!("../gold/drawn_rounds.txt"));
    assert!(differing.is_empty(), "{}", differing.join("\n"));
}
