use super::maker::Slider;
use super::{MAKERS, Maker};
use crate::making::chance::{dice, hash_of};
use crate::making::js;
use crate::making::record::Record;

/// The makers whose drawings are compared here, in the order of the script.
const MADE: [&str; 12] = [
    "city", "metro", "tiles", "glass", "stitches", "weave", "terrazzo", "paper", "bauhaus", "flow", "paths", "halftone",
];

/// The value of each slider of `maker`, as `of` says.
fn values_of(maker: &Maker, mut of: impl FnMut(&Slider) -> f64) -> Record<f64> {
    maker.sliders.iter().map(|slider| (slider.id, of(slider))).collect()
}

/// One line for each drawing of a maker: what it is for, its seed, how its sliders are set, how long it is and
/// what stands for it.
fn made_by(maker: &Maker, made: &mut Vec<String>) {
    for what in maker.uses {
        for seed in [1.0, 7.0, 42.0, 12345.0] {
            // The sliders as usual, at their ends, and twice wherever chance puts them, also between two steps.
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
            for (name, values) in settings {
                let svg = maker.draw(*what, seed, &values);
                made.push(format!(
                    "{} {} {} {name}: {} {}",
                    maker.id,
                    what.name(),
                    js::text(seed),
                    js::length(&svg),
                    hash_of(&svg)
                ));
            }
        }
    }
}

#[test]
fn each_maker_draws_what_the_script_draws_with_the_same_seed_and_the_same_values() {
    let mut made = Vec::new();
    for id in MADE {
        let maker = MAKERS.iter().find(|maker| maker.id == id).expect(id);
        made_by(maker, &mut made);
    }
    let gold = include_str!("../gold/drawn_made.txt").trim_end().replace("\r\n", "\n");
    for (nth, (made, gold)) in made.iter().zip(gold.lines()).enumerate() {
        assert_eq!(made, gold, "line {}", nth + 1);
    }
    assert_eq!(made.len(), gold.lines().count());
}
