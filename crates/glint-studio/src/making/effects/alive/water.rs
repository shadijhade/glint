//! What lives under water: fish that swim by over their plants, and jellyfish.

use crate::making::chance::dice_of;
use crate::making::drawn::svg::{drawing, glow, graded, path, pen, radiant, tag};
use crate::making::effects::living::Layer::{Files, Head, Sidebar, Window};
use crate::making::effects::living::Moves::{Floats, Glows, Passes, Still};
use crate::making::effects::living::{Alive, Living};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::saturating_u32;
use std::sync::LazyLock;

/// One fish with stripes, which looks to the right, in a box of 140 by 90.
fn striped() -> String {
    let body = "M14 45C34 12 82 8 112 30Q124 38 128 46Q122 56 110 62C80 82 34 78 14 45Z";
    let defs = [
        graded("a", &[(0.0, "@orange", None), (1.0, "@red", None)], None),
        tag("clipPath", &says!["id": "c"], &tag("path", &says!["d": body], "")),
    ];
    let stripes = says![
        "d": "M34 4h11q-8 40 0 84h-11q-8-44 0-84zM72 4h13q8 42 0 84h-13q8-42 0-84z",
        "fill": "#ffffff",
    ];
    let belly = says!["d": "M10 60q50 26 120-6v40H10z", "fill": "#000000", "fill-opacity": 0.12];
    let mouth = says![
        "d": "M118 53q4 .5 7-2",
        "fill": "none",
        "stroke": "#1b1f2b",
        "stroke-opacity": 0.5,
        "stroke-width": 1.6,
    ];
    drawing(
        140.0,
        90.0,
        &[
            tag("defs", &[], &defs.concat()),
            // The fins, and the tail behind them.
            tag("path", &says!["d": "M24 45L2 22Q10 45 2 70Z", "fill": "@orange"], ""),
            tag(
                "path",
                &says!["d": "M48 20Q62-2 92 10L88 24ZM56 72Q64 90 84 84L82 70Z", "fill": "@red"],
                "",
            ),
            tag("path", &says!["d": body, "fill": "url(#a)"], ""),
            tag(
                "g",
                &says!["clip-path": "url(#c)"],
                &[tag("path", &stripes, ""), tag("path", &belly, "")].concat(),
            ),
            tag(
                "path",
                &says!["d": "M62 48q14-3 18 8q-10 9-20 2z", "fill": "@orange"],
                "",
            ),
            tag(
                "circle",
                &says!["cx": 106.0, "cy": 38.0, "r": 6.5, "fill": "#ffffff"],
                "",
            ),
            tag(
                "circle",
                &says!["cx": 107.5, "cy": 38.0, "r": 3.6, "fill": "#1b1f2b"],
                "",
            ),
            tag(
                "circle",
                &says!["cx": 109.0, "cy": 36.5, "r": 1.2, "fill": "#ffffff"],
                "",
            ),
            tag("path", &mouth, ""),
        ],
    )
}

/// Some small ones that stay together.
fn shoal() -> String {
    let mut throws = dice_of("shoal");
    let (mut bodies, mut eyes) = (pen(), pen());
    let places = [
        [150.0, 40.0],
        [122.0, 20.0],
        [116.0, 58.0],
        [84.0, 38.0],
        [78.0, 74.0],
        [52.0, 18.0],
        [40.0, 54.0],
    ];
    for [x, y] in places {
        let size = throws.between(0.85, 1.1);
        let (across, down) = (|far: f64| x + far * size, |far: f64| y + far * size);
        bodies
            .move_to(across(16.0), down(0.0))
            .bend([across(4.0), down(-9.0)], across(-10.0), down(-1.0))
            .line(across(-19.0), down(-7.0))
            .bend([across(-15.0), down(0.0)], across(-19.0), down(7.0))
            .line(across(-10.0), down(1.0))
            .bend([across(4.0), down(9.0)], across(16.0), down(0.0))
            .close();
        eyes.circle(across(9.0), down(-1.0), 1.3);
    }
    drawing(
        180.0,
        92.0,
        &[
            path(&bodies, &says!["fill": "@teal"]),
            path(&eyes, &says!["fill": "#10131c"]),
        ],
    )
}

/// Bubbles on their way up, the largest at the top.
fn bubbles() -> String {
    let all = [
        [24.0, 14.0, 11.0],
        [42.0, 40.0, 7.5],
        [20.0, 58.0, 5.0],
        [37.0, 78.0, 6.0],
        [25.0, 98.0, 3.5],
        [36.0, 114.0, 2.5],
    ];
    let (mut rounds, mut lights) = (pen(), pen());
    for [x, y, size] in all {
        rounds.circle(x, y + 2.0, size);
        lights.circle(x - size * 0.35, y + 2.0 - size * 0.35, size * 0.22);
    }
    let skins = says![
        "fill": "@blue",
        "fill-opacity": 0.14,
        "stroke": "@blue",
        "stroke-opacity": 0.75,
        "stroke-width": 1.5,
    ];
    drawing(
        60.0,
        122.0,
        &[
            path(&rounds, &skins),
            path(&lights, &says!["fill": "#ffffff", "fill-opacity": 0.9]),
        ],
    )
}

/// One plant: where it stands, how high it is, how far it leans, and its color.
struct Stem {
    x: f64,
    high: f64,
    lean: f64,
    color: &'static str,
}

/// Plants on the ground, with their leaves to both sides.
fn plants() -> String {
    let stems = [
        Stem {
            x: 40.0,
            high: 150.0,
            lean: 16.0,
            color: "@green",
        },
        Stem {
            x: 74.0,
            high: 108.0,
            lean: -12.0,
            color: "@teal",
        },
        Stem {
            x: 20.0,
            high: 84.0,
            lean: -10.0,
            color: "@teal",
        },
        Stem {
            x: 104.0,
            high: 74.0,
            lean: 10.0,
            color: "@green",
        },
        Stem {
            x: 128.0,
            high: 44.0,
            lean: 6.0,
            color: "@teal",
        },
    ];
    let drawn = stems.map(|Stem { x, high, lean, color }| {
        let mut leaf = pen();
        let count = saturating_u32(js::round(high / 13.0));
        for nth in 0..=count {
            let far = f64::from(nth) / f64::from(count);
            // It bends one way and back, and its leaves are shorter toward its top.
            let (stem_x, stem_y) = (x + math::sin(far * 4.4) * lean, 168.0 - far * high);
            let long = 21.0 * (1.0 - far * 0.55);
            let sides: &[f64] = if nth == count { &[0.0] } else { &[-1.0, 1.0] };
            for &side in sides {
                let (tip_x, tip_y) = (stem_x + side * long, stem_y - if side == 0.0 { 16.0 } else { 11.0 });
                leaf.move_to(stem_x - 1.6, stem_y)
                    .bend([stem_x + side * long * 0.35 - 3.0, stem_y - 11.0], tip_x, tip_y)
                    .bend(
                        [stem_x + side * long * 0.6 + 3.0, stem_y + 1.0],
                        stem_x + 1.6,
                        stem_y + 3.0,
                    )
                    .close();
            }
        }
        path(&leaf, &says!["fill": color])
    });
    drawing(150.0, 170.0, &drawn)
}

/// Fish that swim by, both ways, over their plants and among bubbles.
pub static AQUARIUM: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "aquarium",
    label: english!("Aquarium"),
    detail: english!("Fish that swim by, both ways, with plants and bubbles"),
    drawings: [
        ("fish-striped", striped()),
        ("fish-shoal", shoal()),
        ("fish-bubbles", bubbles()),
        ("fish-plants", plants()),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("fish-striped", Files, "bottom-end", 150.0, 96.0, 58.0, Passes).strength(90.0),
        Living::new("fish-plants", Files, "bottom-end", 6.0, -4.0, 176.0, Still).strength(75.0),
        Living::new("fish-shoal", Files, "bottom-start", 260.0, 168.0, 66.0, Passes)
            .flip(true)
            .strength(75.0),
        Living::new("fish-bubbles", Files, "bottom-end", 124.0, 40.0, 96.0, Floats).strength(80.0),
        Living::new("fish-plants", Sidebar, "bottom-start", 4.0, -4.0, 128.0, Still)
            .strength(85.0)
            .keeps_clear(true),
        Living::new("fish-striped", Window, "bottom-start", 90.0, 72.0, 32.0, Passes).flip(true),
        Living::new("fish-shoal", Head, "top-end", 120.0, 16.0, 36.0, Passes).strength(85.0),
        Living::new("fish-bubbles", Window, "bottom-start", 130.0, 60.0, 68.0, Floats).strength(85.0),
        Living::new("fish-striped", Files, "end", 80.0, -80.0, 34.0, Passes)
            .flip(true)
            .strength(65.0),
    ],
});

/// A jellyfish that shines from within, in a box of 120 by 190.
fn jelly(color: &str, other: &str) -> String {
    let arms = [
        "M40 72C32 98 50 112 38 138S46 170 36 186",
        "M52 76C48 104 62 118 54 146S62 172 56 188",
        "M68 76C74 102 60 122 70 146S62 170 72 184",
        "M80 72C90 96 72 114 84 136S78 164 88 178",
    ]
    .concat();
    let frills = concat!(
        "M46 74C40 92 54 104 46 122S56 144 50 156C62 142 52 128 60 112S56 88 60 74Z",
        "M74 74C80 92 66 104 74 122S64 140 70 150C60 138 68 124 60 108S64 88 60 74Z"
    );
    let lights = [
        glow("a", color, 0.55),
        graded(
            "b",
            &[
                (0.0, other, Some(0.95)),
                (0.7, color, Some(0.75)),
                (1.0, color, Some(0.45)),
            ],
            None,
        ),
        radiant(
            "c",
            &[(0.0, "#ffffff", Some(0.85)), (1.0, "#ffffff", Some(0.0))],
            None,
            None,
        ),
    ];
    let threads = says![
        "d": arms,
        "fill": "none",
        "stroke": other,
        "stroke-width": 1.8,
        "stroke-opacity": 0.75,
        "stroke-linecap": "round",
    ];
    let bell = says![
        "d": concat!(
            "M20 70C16 34 36 14 60 14S104 34 100 70",
            "Q95 78 88 71Q81 80 74 72Q67 81 60 73Q53 81 46 72Q39 80 32 71Q25 78 20 70Z"
        ),
        "fill": "url(#b)",
    ];
    let heart = says!["cx": 60.0, "cy": 48.0, "rx": 24.0, "ry": 20.0, "fill": other, "fill-opacity": 0.35];
    let shine = says![
        "cx": 47.0,
        "cy": 32.0,
        "rx": 17.0,
        "ry": 10.0,
        "fill": "url(#c)",
        "transform": "rotate(-24 47 32)",
    ];
    drawing(
        120.0,
        190.0,
        &[
            tag("defs", &[], &lights.concat()),
            tag(
                "ellipse",
                &says!["cx": 60.0, "cy": 56.0, "rx": 60.0, "ry": 56.0, "fill": "url(#a)"],
                "",
            ),
            tag("path", &threads, ""),
            tag("path", &says!["d": frills, "fill": color, "fill-opacity": 0.5], ""),
            tag("path", &bell, ""),
            tag("ellipse", &heart, ""),
            tag("ellipse", &shine, ""),
        ],
    )
}

/// Jellyfish that float, and shine from within.
pub static JELLYFISH: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "jellyfish",
    label: english!("Jellyfish"),
    detail: english!("They float, and shine from within"),
    drawings: [
        ("jelly-pink", jelly("@pink", "@purple")),
        ("jelly-blue", jelly("@blue", "@teal")),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("jelly-pink", Files, "bottom-end", 60.0, 70.0, 190.0, Floats).strength(85.0),
        Living::new("jelly-blue", Window, "bottom-start", 44.0, 30.0, 124.0, Floats),
        Living::new("jelly-blue", Files, "bottom-end", 210.0, 170.0, 96.0, Floats).strength(75.0),
        Living::new("jelly-pink", Head, "top-end", 64.0, 4.0, 74.0, Floats),
        Living::new("jelly-pink", Window, "bottom-start", 138.0, 134.0, 58.0, Glows),
        Living::new("jelly-blue", Files, "bottom-end", 300.0, 70.0, 60.0, Glows).strength(65.0),
        Living::new("jelly-blue", Head, "top-end", 134.0, 14.0, 40.0, Floats).strength(85.0),
    ],
});
