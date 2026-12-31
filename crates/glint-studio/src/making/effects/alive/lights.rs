//! Lights that come and go: fireflies, the glow of a fire, lanterns that rise, and the northern lights.

use crate::making::chance::dice_of;
use crate::making::drawn::svg::{drawing, glow, graded, path, pen, radiant, short, tag};
use crate::making::effects::living::Layer::{Files, Head, Window};
use crate::making::effects::living::Moves::{Drifts, Floats, Glows};
use crate::making::effects::living::{Alive, Living};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// One round light in a box of 100.
fn spot(heart: &str, color: &str, much: f64) -> String {
    let light = radiant(
        "a",
        &[
            (0.0, heart, Some(0.95)),
            (0.1, heart, Some(0.8)),
            (0.22, color, Some(much * 0.55)),
            (0.5, color, Some(much * 0.16)),
            (1.0, color, Some(0.0)),
        ],
        None,
        None,
    );
    drawing(
        100.0,
        100.0,
        &[
            tag("defs", &[], &light),
            tag(
                "circle",
                &says!["cx": 50.0, "cy": 50.0, "r": 50.0, "fill": "url(#a)"],
                "",
            ),
        ],
    )
}

/// Small lights near the edges of the window, which glow each in its own time.
pub static FIREFLIES: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "fireflies",
    label: english!("Fireflies"),
    detail: english!("Small lights that come and go, each in its own time"),
    drawings: [
        ("firefly-light", spot("#ffffff", "@accent", 0.9)),
        ("firefly-dark", spot("#fffbe0", "#ffd84a", 1.0)),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("firefly", Window, "bottom-start", 34.0, 74.0, 46.0, Glows),
        Living::new("firefly", Files, "bottom-end", 96.0, 120.0, 52.0, Glows).strength(85.0),
        Living::new("firefly", Window, "bottom-start", 150.0, 168.0, 34.0, Glows),
        Living::new("firefly", Files, "bottom-end", 238.0, 74.0, 36.0, Glows).strength(80.0),
        Living::new("firefly", Head, "top-end", 64.0, 18.0, 40.0, Glows).strength(90.0),
        Living::new("firefly", Files, "bottom-end", 170.0, 236.0, 28.0, Glows).strength(80.0),
        Living::new("firefly", Window, "start", 88.0, 60.0, 26.0, Glows),
        Living::new("firefly", Files, "end", 60.0, -40.0, 32.0, Glows).strength(70.0),
        Living::new("firefly", Files, "bottom", -60.0, 90.0, 42.0, Glows)
            .strength(60.0)
            .room(700.0),
    ],
});

/// One light of a fire: where its middle is, how far it reaches to the sides and up, and how much of it there is.
struct Light {
    x: f64,
    wide: f64,
    high: f64,
    id: &'static str,
    color: &'static str,
    much: f64,
}

/// The light of a fire that burns under the window's lower edge.
fn hearth() -> String {
    let lights = [
        Light {
            x: 800.0,
            wide: 820.0,
            high: 330.0,
            id: "a",
            color: "#ff6a1f",
            much: 0.5,
        },
        Light {
            x: 620.0,
            wide: 420.0,
            high: 230.0,
            id: "b",
            color: "#ff9a2e",
            much: 0.5,
        },
        Light {
            x: 1010.0,
            wide: 360.0,
            high: 190.0,
            id: "c",
            color: "#ffc24a",
            much: 0.42,
        },
    ];
    let glows: String = lights
        .iter()
        .map(|light| glow(light.id, light.color, light.much))
        .collect();
    let spots = lights.iter().map(|light| {
        let says = says![
            "cx": light.x,
            "cy": 340.0,
            "rx": light.wide,
            "ry": light.high,
            "fill": format!("url(#{})", light.id),
        ];
        tag("ellipse", &says, "")
    });
    let parts: Vec<String> = [tag("defs", &[], &glows)].into_iter().chain(spots).collect();
    drawing(1600.0, 340.0, &parts)
}

/// Sparks that are carried up.
fn embers() -> String {
    let mut throws = dice_of("embers");
    let (mut small, mut large) = (pen(), pen());
    for _ in 0..26 {
        // The higher they are, the fewer there are.
        let (x, y) = (
            throws.between(10.0, 590.0),
            300.0 - math::pow(throws.next(), 1.7) * 290.0,
        );
        if throws.does(0.3) {
            large.circle(x, y, throws.between(2.2, 3.4));
        } else {
            small.circle(x, y, throws.between(0.9, 1.9));
        }
    }
    drawing(
        600.0,
        300.0,
        &[
            path(&small, &says!["fill": "#ff8a2e", "fill-opacity": 0.85]),
            path(&large, &says!["fill": "#ffc861"]),
        ],
    )
}

/// The glow of a fire under the window, and the sparks over it.
pub static FIRELIGHT: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "firelight",
    label: english!("Firelight"),
    detail: english!("The glow of a fire under the window, and sparks over it"),
    drawings: [("hearth", hearth()), ("embers", embers())].into_iter().collect(),
    things: vec![
        Living::new("hearth", Window, "bottom", 0.0, -30.0, 300.0, Glows),
        Living::new("embers", Window, "bottom-start", -40.0, 10.0, 210.0, Floats),
        Living::new("hearth", Files, "bottom", 60.0, -40.0, 260.0, Glows).strength(60.0),
        Living::new("embers", Files, "bottom-end", 10.0, 20.0, 240.0, Floats).strength(70.0),
        Living::new("hearth", Window, "bottom-start", -500.0, -40.0, 236.0, Glows).strength(80.0),
    ],
});

/// A paper lantern, lit from below, in a box of 100 by 130.
fn lantern() -> String {
    let mut paper = pen();
    paper
        .move_to(33.0, 88.0)
        .curve([24.0, 66.0], [20.0, 44.0], 26.0, 30.0)
        .curve([32.0, 16.0], [68.0, 16.0], 74.0, 30.0)
        .curve([80.0, 44.0], [76.0, 66.0], 67.0, 88.0)
        .bend([50.0, 94.0], 33.0, 88.0)
        .close();
    let mut folds = pen();
    folds
        .move_to(42.0, 90.0)
        .curve([36.0, 66.0], [34.0, 42.0], 38.0, 21.0)
        .move_to(58.0, 90.0)
        .curve([64.0, 66.0], [66.0, 42.0], 62.0, 21.0);
    let lights = [
        glow("a", "#ffa040", 0.6),
        graded(
            "b",
            &[(0.0, "#e8622a", None), (0.45, "#ff9a3c", None), (1.0, "#ffe9a8", None)],
            None,
        ),
    ];
    let creases = says![
        "fill": "none",
        "stroke": "#b8431a",
        "stroke-opacity": 0.35,
        "stroke-width": 1.4,
    ];
    drawing(
        100.0,
        130.0,
        &[
            tag("defs", &[], &lights.concat()),
            tag(
                "ellipse",
                &says!["cx": 50.0, "cy": 68.0, "rx": 50.0, "ry": 62.0, "fill": "url(#a)"],
                "",
            ),
            path(&paper, &says!["fill": "url(#b)"]),
            path(&folds, &creases),
            tag(
                "ellipse",
                &says!["cx": 50.0, "cy": 89.0, "rx": 16.5, "ry": 3.2, "fill": "#fffbe6"],
                "",
            ),
        ],
    )
}

/// Paper lanterns that rise, near ones and far ones.
pub static LANTERNS: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "lanterns",
    label: english!("Sky lanterns"),
    detail: english!("Paper lanterns that rise, near ones and far ones"),
    drawings: [("lantern", lantern())].into_iter().collect(),
    things: vec![
        Living::new("lantern", Files, "bottom-end", 60.0, 90.0, 104.0, Floats).strength(85.0),
        Living::new("lantern", Window, "bottom-start", 44.0, 46.0, 72.0, Floats),
        Living::new("lantern", Files, "bottom-end", 196.0, 190.0, 62.0, Floats).strength(75.0),
        Living::new("lantern", Head, "top-end", 72.0, 8.0, 50.0, Floats),
        Living::new("lantern", Window, "bottom-start", 152.0, 128.0, 40.0, Floats).strength(90.0),
        Living::new("lantern", Files, "end", 40.0, -30.0, 36.0, Floats).strength(70.0),
        Living::new("lantern", Files, "bottom-end", 300.0, 70.0, 34.0, Floats).strength(65.0),
        Living::new("lantern", Window, "top-start", 118.0, 6.0, 24.0, Floats).strength(80.0),
        Living::new("lantern", Head, "top-end", 168.0, 26.0, 26.0, Floats).strength(80.0),
    ],
});

/// One curtain of light: rays side by side, each bright at its foot and gone at its top.
fn curtain(seed: &str, color: &str, id: &str) -> String {
    let mut throws = dice_of(seed);
    let (first, second, third) = (
        throws.between(0.0, 6.0),
        throws.between(0.0, 6.0),
        throws.between(0.0, 6.0),
    );
    let foot_at = |x: f64| 300.0 + math::sin(x / 210.0 + first) * 58.0 + math::sin(x / 83.0 + second) * 22.0;
    let ray = |nth: f64| {
        let x = nth * 20.0;
        // Each leans so that its foot ends where the next one begins.
        let lean = (math::atan2(foot_at(x + 20.0) - foot_at(x), 20.0) * 180.0) / PI;
        let long = 150.0 + math::sin(x / 57.0 + third) * 46.0 + throws.between(0.0, 70.0);
        // It is thin at both ends, and in folds between them.
        let ends = math::pow(math::sin((PI * (nth + 0.5)) / 80.0), 0.7);
        let much = ends * (0.5 + 0.34 * math::sin(x / 71.0 + second) + throws.between(-0.06, 0.06));
        let place = format!(
            "translate({} {})skewY({})",
            js::text(x),
            short(foot_at(x), 1),
            short(lean, 1)
        );
        let says = says![
            "y": short(-long, 0),
            "width": 21.0,
            "height": short(long, 0),
            "transform": place,
            "opacity": short(0.04_f64.max(much), 2),
        ];
        tag("rect", &says, "")
    };
    let rays: String = (0..80_u32).map(f64::from).map(ray).collect();
    let light = graded(
        id,
        &[
            (0.0, color, Some(0.0)),
            (0.6, color, Some(0.34)),
            (0.93, color, Some(0.9)),
            (1.0, color, Some(0.0)),
        ],
        None,
    );
    [light, tag("g", &says!["fill": format!("url(#{id})")], &rays)].concat()
}

/// The northern lights: two curtains of light that wander over the sky.
pub static AURORA: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "northern-lights",
    label: english!("Northern lights"),
    detail: english!("Curtains of light that wander over the sky"),
    drawings: [
        ("polar-near", drawing(1600.0, 400.0, &[curtain("near", "@teal", "a")])),
        ("polar-far", drawing(1600.0, 400.0, &[curtain("far", "@purple", "a")])),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("polar-near", Window, "top", 0.0, -40.0, 400.0, Drifts).strength(80.0),
        Living::new("polar-far", Window, "top", 90.0, -90.0, 440.0, Glows).strength(80.0),
        Living::new("polar-near", Files, "bottom", 0.0, -10.0, 300.0, Drifts).strength(30.0),
        Living::new("polar-far", Head, "top", 0.0, -170.0, 340.0, Glows).strength(60.0),
    ],
});
