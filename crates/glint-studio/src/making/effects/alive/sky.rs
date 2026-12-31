//! What there is in the sky: clouds that pass by, birds, balloons, and small worlds.

use crate::making::chance::dice_of;
use crate::making::drawn::svg::{Point, drawing, glow, graded, path, pen, radiant, short, tag};
use crate::making::effects::living::Layer::{Files, Head, Window};
use crate::making::effects::living::Moves::{Floats, Glows, Passes};
use crate::making::effects::living::{Alive, Living};
use crate::making::js;
use crate::{english, says};
use std::sync::LazyLock;

/// The round tops of a cloud over its flat foot, from its start to its end: where each is, and how large.
const NEAR: [[f64; 3]; 6] = [
    [42.0, 96.0, 24.0],
    [78.0, 74.0, 34.0],
    [124.0, 52.0, 44.0],
    [172.0, 66.0, 36.0],
    [212.0, 84.0, 28.0],
    [246.0, 100.0, 18.0],
];
const FAR: [[f64; 3]; 5] = [
    [30.0, 40.0, 14.0],
    [62.0, 30.0, 20.0],
    [102.0, 34.0, 17.0],
    [136.0, 24.0, 23.0],
    [172.0, 38.0, 15.0],
];

/// All `tops` as one shape that is closed at its foot, `lower` and to the side by so much.
fn heap(tops: &[[f64; 3]], foot: f64, lower: f64, aside: f64, share: f64) -> String {
    let mut drawn = pen();
    for &[x, y, size] in tops {
        drawn.circle(x + aside, y + lower, size * share);
    }
    let (Some(first), Some(last)) = (tops.first(), tops.last()) else {
        return drawn.text().to_owned();
    };
    // The foot has round ends, and fills what the balls leave open.
    let (from, to, high) = (
        first[0] - first[2] * 0.9,
        last[0] + last[2] * 0.9,
        foot - first[1].max(last[1]),
    );
    drawn
        .move_to(from + high, foot)
        .arc(high, from + high, foot - high * 2.0, true, false)
        .line(to - high, foot - high * 2.0)
        .arc(high, to - high, foot, true, false)
        .close();
    for &[x, y, size] in tops.get(1..tops.len() - 1).unwrap_or_default() {
        drawn
            .move_to(x - size * 0.8, y)
            .line(x + size * 0.8, y)
            .line(x + size * 0.6, foot - 1.0)
            .line(x - size * 0.6, foot - 1.0)
            .close();
    }
    drawn.text().to_owned()
}

/// A cloud with the light on its tops.
fn cloud(tops: &[[f64; 3]], wide: f64, foot: f64, [top, base, shade]: [&str; 3]) -> String {
    let whole = heap(tops, foot, 0.0, 0.0, 1.0);
    let mut bright = pen();
    for &[x, y, size] in tops {
        bright.circle(x + size * 0.12, y - size * 0.16, size * 0.74);
    }
    let lights = [
        graded(
            "a",
            &[(0.0, top, None), (0.55, base, None), (1.0, shade, Some(0.25))],
            Some(([0.0, 6.0], [0.0, foot])),
        ),
        graded(
            "b",
            &[(0.0, top, Some(0.95)), (1.0, top, Some(0.0))],
            Some(([0.0, 0.0], [0.0, foot * 0.78])),
        ),
    ];
    drawing(
        wide,
        foot + 4.0,
        &[
            tag("defs", &[], &lights.concat()),
            tag("path", &says!["d": whole, "fill": "url(#a)"], ""),
            path(&bright, &says!["fill": "url(#b)"]),
        ],
    )
}

const DAY: [&str; 3] = ["#ffffff", "#eaf1fb", "#c3d4ea"];
const NIGHT: [&str; 3] = ["#6f82b8", "#3f4f82", "#28345e"];

/// Clouds that pass by, the near ones faster than the far ones.
pub static CLOUDS: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "clouds",
    label: english!("Clouds"),
    detail: english!("Clouds that pass by, the near ones faster than the far ones"),
    drawings: [
        ("cumulus-light", cloud(&NEAR, 276.0, 118.0, DAY)),
        ("cumulus-dark", cloud(&NEAR, 276.0, 118.0, NIGHT)),
        ("cloudlet-light", cloud(&FAR, 200.0, 54.0, DAY)),
        ("cloudlet-dark", cloud(&FAR, 200.0, 54.0, NIGHT)),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("cumulus", Window, "top-start", 90.0, 14.0, 96.0, Passes).strength(95.0),
        Living::new("cloudlet", Files, "bottom-end", 60.0, 130.0, 58.0, Passes).strength(80.0),
        Living::new("cumulus", Files, "bottom-start", 160.0, 36.0, 120.0, Passes).strength(70.0),
        Living::new("cloudlet", Window, "top-end", 240.0, 4.0, 44.0, Passes).strength(90.0),
        Living::new("cloudlet", Head, "top-end", 90.0, 14.0, 46.0, Passes).strength(90.0),
        Living::new("cumulus", Files, "end", 180.0, -70.0, 74.0, Passes).strength(55.0),
        Living::new("cloudlet", Window, "start", 30.0, 60.0, 38.0, Passes).strength(80.0),
    ],
});

/// Birds on their way south, one before all others.
fn flock() -> String {
    let mut throws = dice_of("birds");
    let mut drawn = pen();
    let sides: [f64; 8] = [0.0, -1.0, 1.0, -2.0, 2.0, -3.0, 3.0, -4.0];
    for (side, nth) in sides.into_iter().zip(0_u32..) {
        let back = side.abs() * 27.0 + throws.between(-4.0, 4.0);
        let (x, y) = (214.0 - back, 72.0 + side * 13.0 + throws.between(-3.0, 3.0));
        let (wide, up) = (13.0 + throws.between(-1.5, 1.5), 4.0 + f64::from(nth % 3) * 2.6);
        drawn
            .move_to(x - wide, y - up)
            .bend([x - wide * 0.4, y - up - 2.5], x, y)
            .bend([x + wide * 0.4, y - up - 2.5], x + wide, y - up);
    }
    let lines = says![
        "fill": "none",
        "stroke": "@text",
        "stroke-width": 2.6,
        "stroke-linecap": "round",
        "opacity": 0.7,
    ];
    drawing(240.0, 124.0, &[path(&drawn, &lines)])
}

/// A flock of birds on its way, and some that are late.
pub static BIRDS: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "birds",
    label: english!("Birds"),
    detail: english!("A flock on its way, and some that are late"),
    drawings: [("flock", flock())].into_iter().collect(),
    things: vec![
        Living::new("flock", Files, "bottom-end", 120.0, 120.0, 92.0, Passes).strength(75.0),
        Living::new("flock", Window, "top-start", 60.0, 6.0, 50.0, Passes).strength(90.0),
        Living::new("flock", Head, "top-end", 160.0, 10.0, 44.0, Passes).strength(80.0),
        Living::new("flock", Files, "bottom-start", 200.0, 40.0, 48.0, Passes).strength(60.0),
        Living::new("flock", Window, "bottom-start", 20.0, 70.0, 34.0, Passes).strength(80.0),
    ],
});

/// A hot-air balloon with stripes in two colors, in a box of 110 by 150.
fn balloon(one: &str, other: &str) -> String {
    // The cloth from its top to its mouth, so far to both sides where it is widest.
    let cloth = |far: f64| {
        let mut drawn = pen();
        drawn
            .move_to(55.0, 4.0)
            .curve(
                [55.0 + far * 1.32, 4.0],
                [55.0 + far * 1.32, 62.0],
                55.0 + far * 0.26,
                106.0,
            )
            .line(55.0 - far * 0.26, 106.0)
            .curve([55.0 - far * 1.32, 62.0], [55.0 - far * 1.32, 4.0], 55.0, 4.0)
            .close();
        drawn
    };
    let mut ropes = pen();
    ropes
        .move_to(43.0, 106.0)
        .line(47.0, 127.0)
        .move_to(67.0, 106.0)
        .line(63.0, 127.0)
        .move_to(55.0, 106.0)
        .line(55.0, 127.0);
    let shade = graded(
        "a",
        &[
            (0.0, "#ffffff", Some(0.42)),
            (0.42, "#ffffff", Some(0.0)),
            (0.6, "#000000", Some(0.0)),
            (1.0, "#000000", Some(0.3)),
        ],
        Some(([12.0, 20.0], [98.0, 74.0])),
    );
    let stripes = [51.0, 38.0, 24.0, 9.0].into_iter().zip(0_u32..).map(|(far, nth)| {
        let fill = if nth % 2 == 0 { one } else { other };
        path(&cloth(far), &says!["fill": fill])
    });
    let rim = says!["x": 40.0, "y": 104.0, "width": 30.0, "height": 4.0, "rx": 2.0, "fill": "#6b4a2f"];
    let basket = says!["d": "M45 127h20l-2 15q-.4 3-3 3h-10q-2.600-3-3z", "fill": "#a5713f"];
    let bands = says![
        "d": "M44 126h22v4h-22zM46 135h18",
        "fill": "#6b4a2f",
        "stroke": "#8a5a31",
        "stroke-width": 1.2,
    ];
    let mut parts = vec![
        tag("defs", &[], &shade),
        path(&ropes, &says!["fill": "none", "stroke": "#6b4a2f", "stroke-width": 1.2]),
    ];
    parts.extend(stripes);
    parts.extend([
        path(&cloth(51.0), &says!["fill": "url(#a)"]),
        tag("rect", &rim, ""),
        tag("path", &basket, ""),
        tag("path", &bands, ""),
    ]);
    drawing(110.0, 150.0, &parts)
}

/// Hot-air balloons that float, in the theme's colors.
pub static BALLOONS: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "balloons",
    label: english!("Hot-air balloons"),
    detail: english!("They float, in the theme's colors"),
    drawings: [
        ("balloon-warm", balloon("@red", "@yellow")),
        ("balloon-cool", balloon("@teal", "#ffffff")),
        ("balloon-own", balloon("@accent", "@orange")),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("balloon-warm", Files, "bottom-end", 60.0, 84.0, 148.0, Floats).strength(85.0),
        Living::new("balloon-cool", Files, "bottom-end", 210.0, 190.0, 78.0, Floats).strength(75.0),
        Living::new("balloon-own", Window, "bottom-start", 46.0, 40.0, 96.0, Floats),
        Living::new("balloon-own", Head, "top-end", 60.0, 6.0, 62.0, Floats),
        Living::new("balloon-warm", Files, "end", 44.0, -90.0, 50.0, Floats).strength(65.0),
        Living::new("balloon-cool", Head, "top-end", 140.0, 14.0, 36.0, Floats).strength(90.0),
        Living::new("balloon-warm", Window, "bottom-start", 140.0, 150.0, 44.0, Floats).strength(90.0),
    ],
});

/// A round world of `color` with the light from the upper left, in the middle of a box so `wide`.
fn ball(id: &str, color: &str, middle: Point, size: f64) -> (String, String) {
    let [x, y] = middle;
    let (lit, dark) = (format!("{id}l"), format!("{id}d"));
    let light: Point = [x - size * 0.4, y - size * 0.45];
    let defs = [
        radiant(
            &lit,
            &[(0.0, "#ffffff", Some(0.55)), (0.5, "#ffffff", Some(0.0))],
            Some(light),
            Some(size * 1.3),
        ),
        radiant(
            &dark,
            &[(0.55, "#0b0820", Some(0.0)), (1.0, "#0b0820", Some(0.62))],
            Some(light),
            Some(size * 1.75),
        ),
    ];
    let drawn = [
        tag("circle", &says!["cx": x, "cy": y, "r": size, "fill": color], ""),
        tag(
            "circle",
            &says!["cx": x, "cy": y, "r": size, "fill": format!("url(#{lit})")],
            "",
        ),
        tag(
            "circle",
            &says!["cx": x, "cy": y, "r": size, "fill": format!("url(#{dark})")],
            "",
        ),
    ];
    (defs.concat(), drawn.concat())
}

/// A world with a ring, which goes behind it and before it.
fn ringed() -> String {
    let (defs, drawn) = ball("a", "@orange", [100.0, 60.0], 38.0);
    let half = |sweep: u8, radius: Point, much: f64, wide: f64| {
        let way = format!(
            "M{} 60A{} {} 0 0 {sweep} {} 60",
            short(100.0 - radius[0], 1),
            js::text(radius[0]),
            js::text(radius[1]),
            short(100.0 + radius[0], 1)
        );
        let says = says![
            "d": way,
            "fill": "none",
            "stroke": "@yellow",
            "stroke-width": wide,
            "stroke-opacity": much,
        ];
        tag("path", &says, "")
    };
    let rings = |sweep: u8| {
        [
            half(sweep, [76.0, 17.0], 0.95, 5.0),
            half(sweep, [64.0, 13.0], 0.6, 6.0),
        ]
        .concat()
    };
    drawing(
        200.0,
        120.0,
        &[
            tag("defs", &[], &defs),
            tag(
                "g",
                &says!["transform": "rotate(-14 100 60)"],
                &[rings(1), drawn, rings(0)].concat(),
            ),
        ],
    )
}

/// A small moon with craters.
fn moon() -> String {
    let (defs, drawn) = ball("a", "#c9cbdc", [50.0, 50.0], 44.0);
    let craters = [
        [34.0, 38.0, 8.0],
        [62.0, 30.0, 5.0],
        [58.0, 60.0, 10.5],
        [32.0, 66.0, 5.0],
        [76.0, 52.0, 4.0],
        [47.0, 80.0, 4.0],
    ];
    let (mut holes, mut rims) = (pen(), pen());
    for [x, y, size] in craters {
        holes.circle(x, y, size);
        rims.circle(x + 1.0, y + 1.2, size * 0.86);
    }
    drawing(
        100.0,
        100.0,
        &[
            tag("defs", &[], &defs),
            drawn,
            path(&holes, &says!["fill": "#7f83a6", "fill-opacity": 0.55]),
            path(&rims, &says!["fill": "#a9adc8", "fill-opacity": 0.7]),
        ],
    )
}

/// A world of clouds in bands.
fn banded() -> String {
    let (defs, drawn) = ball("a", "#ffffff", [50.0, 50.0], 40.0);
    let bands = [
        ("M14 32q18-6 36-2t38-2v9q-20 5-38 1t-39 3z", "@teal"),
        ("M10 46q20 6 40 1t40 2v8q-20 5-40 0t-40 2z", "@purple"),
        ("M14 66q18 5 36 0t36 0l-6 10q-14-4-28 0t-30 0z", "@blue"),
    ];
    let round = tag(
        "clipPath",
        &says!["id": "c"],
        &tag("circle", &says!["cx": 50.0, "cy": 50.0, "r": 40.0], ""),
    );
    let clouds: String = bands
        .into_iter()
        .map(|(way, fill)| tag("path", &says!["d": way, "fill": fill, "fill-opacity": 0.7], ""))
        .collect();
    let haze = says!["cx": 50.0, "cy": 50.0, "r": 40.0, "fill": "#ffffff", "fill-opacity": 0.55];
    // Its light and its shadow alone.
    let lit = drawn
        .strip_prefix("<circle")
        .and_then(|rest| rest.split_once('>'))
        .map_or(drawn.as_str(), |(_, after)| after);
    drawing(
        100.0,
        100.0,
        &[
            tag("defs", &[], &[defs, round].concat()),
            tag("circle", &says!["cx": 50.0, "cy": 50.0, "r": 40.0, "fill": "@teal"], ""),
            tag("circle", &haze, ""),
            tag("g", &says!["clip-path": "url(#c)"], &clouds),
            lit.to_owned(),
        ],
    )
}

/// A star that shines, with its four rays.
fn star() -> String {
    let rays = says!["d": "M50 4q3 43 46 46q-43 3-46 46q-3-43-46-46q43-3 46-46z", "fill": "@accent"];
    drawing(
        100.0,
        100.0,
        &[
            tag("defs", &[], &glow("a", "#ffffff", 0.9)),
            tag(
                "circle",
                &says!["cx": 50.0, "cy": 50.0, "r": 40.0, "fill": "url(#a)", "opacity": 0.7],
                "",
            ),
            tag("path", &rays, ""),
            tag(
                "circle",
                &says!["cx": 50.0, "cy": 50.0, "r": 6.0, "fill": "#ffffff"],
                "",
            ),
        ],
    )
}

/// Small worlds that float: planets, a moon with craters, and stars that twinkle.
pub static WORLDS: LazyLock<Alive> = LazyLock::new(|| Alive {
    id: "small-worlds",
    label: english!("Small worlds"),
    detail: english!("Planets that float, a moon with craters, and stars that twinkle"),
    drawings: [
        ("world-ring", ringed()),
        ("world-moon", moon()),
        ("world-bands", banded()),
        ("world-star", star()),
    ]
    .into_iter()
    .collect(),
    things: vec![
        Living::new("world-ring", Files, "bottom-end", 50.0, 92.0, 116.0, Floats).strength(80.0),
        Living::new("world-moon", Window, "bottom-start", 38.0, 44.0, 58.0, Floats),
        Living::new("world-star", Files, "bottom-end", 252.0, 196.0, 26.0, Glows).strength(90.0),
        Living::new("world-bands", Head, "top-end", 60.0, 10.0, 54.0, Floats),
        Living::new("world-star", Window, "bottom-start", 142.0, 128.0, 22.0, Glows),
        Living::new("world-bands", Files, "bottom-end", 270.0, 96.0, 44.0, Floats).strength(70.0),
        Living::new("world-star", Files, "end", 60.0, -50.0, 18.0, Glows).strength(80.0),
        Living::new("world-star", Head, "top-end", 148.0, 16.0, 20.0, Glows),
    ],
});
