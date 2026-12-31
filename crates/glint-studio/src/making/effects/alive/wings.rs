//! What goes through a window on wings or on rails: butterflies, paper planes, and a train at night.

use crate::making::drawn::svg::{drawing, glow, graded, tag};
use crate::making::effects::living::Layer::{Files, Head, Window};
use crate::making::effects::living::Moves::{Drifts, Floats, Passes};
use crate::making::effects::living::{Alive, Living};
use crate::making::js;
use crate::{english, says};
use std::sync::LazyLock;

/// A butterfly from above, in a box of 120 by 100.
fn butterfly(color: &str, other: &str) -> String {
    let (upper, lower) = (
        "M60 46C50 18 26 2 10 8C-2 14 6 46 30 54C42 58 54 56 60 50Z",
        "M59 52C42 54 24 62 20 76C18 92 38 98 48 84C54 76 58 64 60 54Z",
    );
    let spots = "M22 20a6 6 0 1 0 .1 0zM36 32a4.500 4.500 0 1 0 .1 0zM36 74a5 5 0 1 0 .1 0z";
    let edges = says![
        "d": format!("{upper}{lower}"),
        "fill": "none",
        "stroke": "#1c1826",
        "stroke-width": 3.0,
        "stroke-opacity": 0.75,
    ];
    let half = [
        tag("path", &says!["d": lower, "fill": other], ""),
        tag("path", &says!["d": upper, "fill": "url(#a)"], ""),
        tag("path", &edges, ""),
        tag("path", &says!["d": spots, "fill": "#ffffff", "fill-opacity": 0.85], ""),
    ]
    .concat();
    let shade = graded(
        "a",
        &[(0.0, other, None), (0.75, color, None)],
        Some(([60.0, 50.0], [8.0, 12.0])),
    );
    let feelers = says![
        "d": "M60 40C52 22 46 16 40 14M60 40C68 22 74 16 80 14",
        "fill": "none",
        "stroke": "#1c1826",
        "stroke-width": 1.8,
    ];
    let body = says!["d": "M60 36q5 2 4 12q0 22-4 32q-4-10-4-32q-1-10 4-12z", "fill": "#1c1826"];
    drawing(
        120.0,
        100.0,
        &[
            tag("defs", &[], &shade),
            tag("g", &[], &half),
            tag("g", &says!["transform": "matrix(-1 0 0 1 120 0)"], &half),
            tag("path", &feelers, ""),
            tag("path", &body, ""),
        ],
    )
}

/// A few butterflies, in the theme's colors.
pub static BUTTERFLIES: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "butterflies",
    label: english!("Butterflies"),
    detail: english!("A few of them, in the theme's colors"),
    drawings: [
        ("wings-own", butterfly("@accent", "@second")),
        ("wings-warm", butterfly("@orange", "@yellow")),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("wings-own", Files, "bottom-end", 70.0, 96.0, 78.0, Floats)
            .strength(90.0)
            .turn(18.0),
        Living::new("wings-warm", Window, "bottom-start", 52.0, 56.0, 52.0, Floats).turn(-22.0),
        Living::new("wings-warm", Files, "bottom-end", 196.0, 172.0, 42.0, Drifts)
            .strength(85.0)
            .turn(-30.0),
        Living::new("wings-own", Head, "top-end", 72.0, 14.0, 46.0, Floats).turn(-14.0),
        Living::new("wings-own", Window, "bottom-start", 142.0, 130.0, 30.0, Drifts).turn(32.0),
        Living::new("wings-own", Files, "end", 52.0, -60.0, 28.0, Drifts)
            .strength(75.0)
            .turn(40.0),
        Living::new("wings-warm", Head, "top-end", 150.0, 22.0, 28.0, Drifts).turn(24.0),
    ],
});

/// A plane folded from paper, on its way to the right, with the line that it leaves.
fn plane() -> String {
    let line = says![
        "d": "M6 78C40 92 66 60 50 44S14 50 40 66S120 74 176 58",
        "fill": "none",
        "stroke": "@accent",
        "stroke-width": 2.6,
        "stroke-dasharray": "1 9",
        "stroke-linecap": "round",
        "stroke-opacity": 0.75,
    ];
    let folds = says![
        "d": "M292 18L188 44L218 58L222 86L238 66L262 76Z",
        "fill": "none",
        "stroke": "#5b6780",
        "stroke-width": 1.4,
        "stroke-linejoin": "round",
        "stroke-opacity": 0.55,
    ];
    drawing(
        300.0,
        100.0,
        &[
            tag("path", &line, ""),
            tag("path", &says!["d": "M292 18L188 44L218 58Z", "fill": "#ffffff"], ""),
            tag("path", &says!["d": "M292 18L218 58L222 86Z", "fill": "#b9c4d8"], ""),
            tag("path", &says!["d": "M292 18L222 86L238 66Z", "fill": "#8e9bb4"], ""),
            tag("path", &says!["d": "M292 18L238 66L262 76Z", "fill": "#e6ecf6"], ""),
            tag("path", &folds, ""),
        ],
    )
}

/// Planes folded from paper, on their way across the window.
pub static PLANES: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "paper-planes",
    label: english!("Paper planes"),
    detail: english!("Folded from paper, and on their way across the window"),
    drawings: [("paper-plane", plane())].into_iter().collect(),
    things: vec![
        Living::new("paper-plane", Files, "bottom-end", 70.0, 110.0, 74.0, Passes).strength(90.0),
        Living::new("paper-plane", Window, "top-start", 30.0, 6.0, 38.0, Passes),
        Living::new("paper-plane", Files, "bottom-start", 240.0, 190.0, 46.0, Passes)
            .strength(75.0)
            .flip(true),
        Living::new("paper-plane", Head, "top-end", 110.0, 14.0, 40.0, Passes),
        Living::new("paper-plane", Window, "bottom-start", 10.0, 80.0, 34.0, Passes).flip(true),
    ],
});

/// The wheels of the train, each so far along it.
fn wheels(all: &[f64], size: f64) -> String {
    all.iter()
        .map(|x| {
            [
                tag(
                    "circle",
                    &says!["cx": *x, "cy": 92.0 - size, "r": size, "fill": "#2b2f3d"],
                    "",
                ),
                tag(
                    "circle",
                    &says!["cx": *x, "cy": 92.0 - size, "r": size * 0.45, "fill": "#8d94a8"],
                    "",
                ),
            ]
            .concat()
        })
        .collect()
}

/// One wagon of the train, which begins so far along it.
fn wagon(x: f64, color: &str) -> String {
    let windows = [0.0, 1.0, 2.0, 3.0].map(|nth| {
        let says = says![
            "x": x + 14.0 + nth * 29.0,
            "y": 42.0,
            "width": 20.0,
            "height": 18.0,
            "rx": 3.0,
            "fill": "url(#w)",
        ];
        tag("rect", &says, "")
    });
    let coupling = says!["d": format!("M{} 78h14", js::text(x - 12.0)), "stroke": "#2b2f3d", "stroke-width": 4.0];
    let roof = says!["d": format!("M{} 32q0-8 8-8h110q8 0 8 8z", js::text(x + 2.0)), "fill": "#3a3f52"];
    let line = says![
        "x": x,
        "y": 66.0,
        "width": 130.0,
        "height": 4.0,
        "fill": "#ffffff",
        "fill-opacity": 0.55,
    ];
    [
        tag("path", &coupling, ""),
        tag("path", &roof, ""),
        tag(
            "rect",
            &says!["x": x, "y": 32.0, "width": 130.0, "height": 50.0, "rx": 4.0, "fill": color],
            "",
        ),
        tag("rect", &line, ""),
        windows.concat(),
        wheels(&[x + 24.0, x + 46.0, x + 86.0, x + 108.0], 9.0),
    ]
    .concat()
}

/// The engine of the train, which looks to the right.
fn engine() -> String {
    let roof = says!["x": 442.0, "y": 19.0, "width": 60.0, "height": 7.0, "rx": 3.0, "fill": "#3a3f52"];
    let window = says!["x": 458.0, "y": 36.0, "width": 26.0, "height": 20.0, "rx": 3.0, "fill": "url(#w)"];
    let cap = says!["x": 545.0, "y": 16.0, "width": 28.0, "height": 6.0, "rx": 2.0, "fill": "@red"];
    [
        tag(
            "path",
            &says!["d": "M438 78h14", "stroke": "#2b2f3d", "stroke-width": 4.0],
            "",
        ),
        // The house of the driver, the boiler, the chimney and the dome.
        tag("path", &says!["d": "M446 24h52v8h-4v50h-44V32h-4z", "fill": "@red"], ""),
        tag("rect", &roof, ""),
        tag("rect", &window, ""),
        tag(
            "path",
            &says!["d": "M494 42h72q12 0 12 16t-12 18h-72z", "fill": "#3a3f52"],
            "",
        ),
        tag(
            "path",
            &says!["d": "M514 42h5v34h-5zM542 42h5v34h-5z", "fill": "@yellow"],
            "",
        ),
        tag(
            "path",
            &says!["d": "M520 42q0-12 10-12t10 12zM552 42l-4-22h22l-4 22z", "fill": "#3a3f52"],
            "",
        ),
        tag("rect", &cap, ""),
        tag(
            "path",
            &says!["d": "M446 74h134l12 14h-20l-6-6H446z", "fill": "@red"],
            "",
        ),
        wheels(&[466.0, 494.0, 522.0], 12.0),
        wheels(&[550.0, 570.0], 8.0),
        tag(
            "circle",
            &says!["cx": 580.0, "cy": 52.0, "r": 5.5, "fill": "#fff3c4"],
            "",
        ),
        // The light before it.
        tag("path", &says!["d": "M582 48L690 26V86L582 57Z", "fill": "url(#l)"], ""),
    ]
    .concat()
}

/// A little train with its lights on: an engine that looks to the right, and three wagons.
fn train() -> String {
    let steam = [
        [560.0, 6.0, 7.0, 0.75],
        [538.0, 0.0, 11.0, 0.55],
        [508.0, -4.0, 14.0, 0.38],
        [470.0, -4.0, 16.0, 0.22],
    ]
    .map(|[x, y, size, much]| {
        let says = says!["cx": x, "cy": y + 12.0, "r": size, "fill": "#ffffff", "fill-opacity": much];
        tag("circle", &says, "")
    });
    let lights = [
        graded("w", &[(0.0, "#fff2b8", None), (1.0, "#ffc857", None)], None),
        graded(
            "l",
            &[(0.0, "#ffe9a0", Some(0.6)), (1.0, "#ffe9a0", Some(0.0))],
            Some(([582.0, 52.0], [690.0, 52.0])),
        ),
        glow("g", "#ffd76a", 0.5),
    ];
    let shine = says![
        "cx": 230.0,
        "cy": 52.0,
        "rx": 230.0,
        "ry": 44.0,
        "fill": "url(#g)",
        "opacity": 0.35,
    ];
    let mut parts = vec![tag("defs", &[], &lights.concat())];
    parts.extend(steam);
    parts.extend([
        wagon(14.0, "@teal"),
        wagon(158.0, "@blue"),
        wagon(302.0, "@teal"),
        engine(),
        tag("ellipse", &shine, ""),
    ]);
    drawing(700.0, 96.0, &parts)
}

/// A little train at night, which goes by along the folder's header.
pub static TRAIN: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "little-train",
    label: english!("The little train"),
    detail: english!("It goes by along the folder's header, with its lights on"),
    drawings: [("night-train", train())].into_iter().collect(),
    things: vec![
        Living::new("night-train", Head, "bottom-end", 40.0, 0.0, 38.0, Passes),
        Living::new("night-train", Window, "bottom-start", -110.0, 0.0, 30.0, Passes),
        Living::new("night-train", Files, "bottom-start", 120.0, 0.0, 54.0, Passes),
    ],
});
