//! Reeds by a lake in the evening: blades in the wind, some with brown heads, the light on the water, and fireflies.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider};
use super::noise::{FAR, along, field};
use super::svg::{Pen, Point, both, drawing, glow, path, pen, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use std::sync::LazyLock;

/// Reeds in three rows by a lake under the moon, with bulrushes among them and fireflies over them.
pub static REEDS: Maker = Maker {
    id: "reeds",
    label: english!("Reeds"),
    detail: english!("Tall grass by a lake, with fireflies"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("blades", english!("Blades"), 10.0, 100.0, 55.0),
        slider("height", english!("Height"), 10.0, 100.0, 55.0),
        slider("wind", english!("Wind"), -100.0, 100.0, 35.0),
        slider("heads", english!("Bulrushes"), 0.0, 20.0, 7.0),
        slider("lights", english!("Fireflies"), 0.0, 40.0, 14.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    if how.what == Use::Head { head(how) } else { scene(how) }
}

/// A row of blades: how high they are, how broad, in which colors, and how many of all blades are in it.
struct Row {
    tall: f64,
    broad: f64,
    colors: &'static [&'static str],
    many: f64,
}

/// The rows of blades from the farthest to the nearest: how high they are, how broad, and in which colors.
const ROWS: [Row; 3] = [
    Row {
        tall: 1.0,
        broad: 0.55,
        colors: &["@accent-14", "@accent-18"],
        many: 0.9,
    },
    Row {
        tall: 0.86,
        broad: 0.8,
        colors: &["@accent-26", "@second-24"],
        many: 0.75,
    },
    Row {
        tall: 0.66,
        broad: 1.15,
        colors: &["@accent-44", "@accent-36", "@second-42"],
        many: 0.6,
    },
];

/// Where the blades grow, and what they are like.
#[derive(Clone, Copy)]
struct Shore<'rise> {
    /// Where they begin, and where they end.
    from: f64,
    wide: f64,
    foot: f64,
    /// How high the highest are, and how broad.
    tall: f64,
    broad: f64,
    many: f64,
    /// How high they are at a place, from 0 to 1.
    rise: &'rise dyn Fn(f64) -> f64,
}

fn scene(how: &How) -> String {
    let seed = js::text(how.seed);
    let clumps = field(&mut dice_of(&format!("{seed} clumps")), FAR, FAR);
    let shore = Shore {
        from: 0.0,
        wide: SCENE.wide,
        foot: SCENE.high + 20.0,
        tall: 260.0 + how.value("height") * 6.6,
        broad: 15.0,
        many: how.value("blades") * 1.6,
        rise: &|x| 0.36 + 0.64 * along(x, 500.0, 1500.0) + clumps(x / 210.0, 0.5) * 0.3,
    };
    let mut throws = dice_of(&format!("{seed} evening"));
    let (moon_x, moon_y) = (throws.between(980.0, 1240.0), throws.between(330.0, 420.0));
    let moon = says!["cx": moon_x, "cy": moon_y, "r": 120.0, "fill": "@second-46"];
    let places = |_: &mut Dice| [throws.between(120.0, 1580.0), throws.between(330.0, 900.0)];
    let mut parts = vec![
        tag("defs", &[], &GLOW),
        tag("circle", &moon, ""),
        lake(&mut dice_of(&format!("{seed} water")), moon_x),
    ];
    parts.extend(rows_of(how, &shore));
    parts.push(fireflies(
        &mut dice_of(&format!("{seed} lights")),
        how.value("lights"),
        1.0,
        places,
    ));
    drawing(SCENE.wide, SCENE.high, &parts)
}

fn head(how: &How) -> String {
    let seed = js::text(how.seed);
    let clumps = field(&mut dice_of(&format!("{seed} clumps")), FAR, FAR);
    let shore = Shore {
        from: HEAD.from,
        wide: HEAD.wide,
        foot: HEAD.high + 4.0,
        tall: 50.0 + how.value("height") * 0.75,
        broad: 5.0,
        many: how.value("blades") * 1.25,
        rise: &|x| 0.3 + 0.7 * along(x, 900.0, 1900.0) + clumps(x / 90.0, 0.5) * 0.35,
    };
    let mut throws = dice_of(&format!("{seed} lights"));
    let places = |throws: &mut Dice| [throws.between(1100.0, 1980.0), throws.between(12.0, 80.0)];
    let mut parts = rows_of(how, &shore);
    parts.push(fireflies(&mut throws, how.value("lights"), 0.42, places));
    behind_name(&GLOW, &parts)
}

/// The light round a firefly.
static GLOW: LazyLock<String> = LazyLock::new(|| glow("g", "@second", 0.65));

/// All rows, with bulrushes in the middle one.
fn rows_of(how: &How, shore: &Shore) -> Vec<String> {
    let seed = js::text(how.seed);
    let gust = field(&mut dice_of(&format!("{seed} wind")), FAR, FAR);
    let Shore {
        from,
        wide,
        foot,
        tall,
        broad,
        many,
        rise,
    } = *shore;
    let wind = how.value("wind");
    let row_of = |(row, nth): (&Row, u32)| {
        let mut throws = dice_of(&format!("{seed} blades {nth}"));
        let mut colors: Vec<Pen> = row.colors.iter().map(|_| pen()).collect();
        let mut blade = 0.0;
        while blade < many * row.many {
            // Each blade has its place whatever the slider says: more of them stand between those that are there.
            let x = throws.between(from - 40.0, wide + 40.0);
            let (size, aside, color) = (throws.between(0.55, 1.05), throws.bell(), throws.place(colors.len()));
            let high = tall * row.tall * rise(x) * size;
            let lean = high * (wind * 0.0042 * (1.0 + gust((x / wide) * 5.0, f64::from(nth)) * 0.6) + aside * 0.09);
            if let Some(lines) = colors.get_mut(color) {
                blade_of(lines, [x, foot], lean, high, broad * row.broad * (0.6 + size * 0.5));
            }
            blade += 1.0;
        }
        let blades: String = colors
            .iter()
            .zip(row.colors)
            .map(|(lines, color)| path(lines, &says!["fill": *color]))
            .collect();
        if nth == 1 {
            let throws = &mut dice_of(&format!("{seed} bulrushes"));
            [bulrushes(throws, how, shore), blades].concat()
        } else {
            blades
        }
    };
    ROWS.iter().zip(0..).map(row_of).collect()
}

/// A blade from its foot to its tip, which the wind has taken to the side.
fn blade_of(lines: &mut Pen, [x, y]: Point, lean: f64, high: f64, broad: f64) {
    let (tip_x, tip_y) = (x + lean, y - high);
    let (bend_x, bend_y) = (x + lean * 0.12, y - high * 0.62);
    lines
        .move_to(x - broad / 2.0, y)
        .bend([bend_x - broad * 0.62, bend_y], tip_x, tip_y)
        .bend([bend_x + broad * 0.62, bend_y + broad * 0.4], x + broad / 2.0, y)
        .close();
}

/// Stalks with a thick brown head, and a thin end over it.
fn bulrushes(throws: &mut Dice, how: &How, shore: &Shore) -> String {
    let (wind, heads) = (how.value("wind"), how.value("heads"));
    let Shore {
        from,
        wide,
        foot,
        tall,
        broad,
        rise,
        ..
    } = *shore;
    let (mut stalks, mut tops) = (pen(), pen());
    let mut nth = 0.0;
    while nth < heads {
        let x = from + (0.12 + math::pow(throws.next(), 0.6) * 0.88) * (wide - from);
        let high = tall * throws.between(0.86, 1.12) * rise(x).max(0.5);
        let lean = high * (wind * 0.0016 + throws.between(-0.05, 0.05));
        let (top_x, top_y) = (x + lean, foot - high);
        let (bend_x, bend_y) = (x + lean * 0.2, foot - high * 0.6);
        stalks.move_to(x, foot).bend([bend_x, bend_y], top_x, top_y);
        // The head lies on the stalk, a little under its end.
        let long = math::hypot2(top_x - bend_x, top_y - bend_y);
        let (way_x, way_y) = ((top_x - bend_x) / long, (top_y - bend_y) / long);
        let (low, end) = (broad * 6.5, broad * 1.9);
        tops.move_to(top_x - way_x * low, top_y - way_y * low)
            .line(top_x - way_x * end, top_y - way_y * end);
        nth += 1.0;
    }
    let look = says!["fill": "none", "stroke-linecap": "round"];
    let thin = says!["stroke": "@accent-32", "stroke-width": broad * 0.28];
    let thick = says!["stroke": "@folder-62", "stroke-width": broad * 1.35];
    [path(&stalks, &both(&look, &thin)), path(&tops, &both(&look, &thick))].concat()
}

/// Where the lake ends and the hills behind it begin.
const HORIZON: f64 = 600.0;

/// Low hills behind the lake, and the light of the moon on the water.
fn lake(throws: &mut Dice, moon_x: f64) -> String {
    let land = field(throws, 32.0, 1.0);
    let hill = |at: f64| {
        let x = at * 60.0;
        [
            x,
            HORIZON - (18.0 + land(at / 5.0, 0.5) * 34.0) * along(x, 250.0, 900.0),
        ]
    };
    let hills: Vec<Point> = (0..28).map(f64::from).map(hill).collect();
    let mut land_behind = pen();
    land_behind
        .soft(&hills, false)
        .line(1620.0, HORIZON)
        .line(0.0, HORIZON)
        .close();
    [
        path(&land_behind, &says!["fill": "@accent-11"]),
        path(&shimmer(throws, moon_x), &says!["fill": "@second-36"]),
    ]
    .concat()
}

/// The light of the moon on small waves: slim at both ends, and larger and farther apart the nearer they are.
fn shimmer(throws: &mut Dice, moon_x: f64) -> Pen {
    let mut waves = pen();
    let mut y = HORIZON + 14.0;
    while y < 880.0 {
        let near = (y - HORIZON) / 280.0;
        let high = 4.0 + near * 9.0;
        let mut count = throws.whole(1.0, 2.0);
        while count > 0.0 {
            let x = moon_x + throws.bell() * (40.0 + near * 110.0);
            let half = throws.between(26.0, 74.0) * (0.6 + near * 0.7);
            waves
                .move_to(x - half, y)
                .bend([x, y - high], x + half, y)
                .bend([x, y + high], x - half, y)
                .close();
            count -= 1.0;
        }
        y += 8.0 + near * 13.0;
    }
    waves
}

/// So `many` fireflies, each where `place_of` says: that throws with the dice it is given, or with its own.
fn fireflies(throws: &mut Dice, many: f64, scale: f64, mut place_of: impl FnMut(&mut Dice) -> Point) -> String {
    let (mut glows, mut dots) = (String::new(), pen());
    let mut nth = 0.0;
    while nth < many {
        let ([x, y], size) = (place_of(throws), throws.between(0.6, 1.3) * scale);
        let says = says![
            "cx": js::round(x),
            "cy": js::round(y),
            "r": js::round(38.0 * size),
            "fill": "url(#g)",
        ];
        glows.push_str(&tag("circle", &says, ""));
        dots.circle(js::round(x), js::round(y), 4.5 * size);
        nth += 1.0;
    }
    [glows, path(&dots, &says!["fill": "@second"])].concat()
}
