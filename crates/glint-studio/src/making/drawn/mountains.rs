//! Ranges of mountains, one behind the other, each with mist at its foot. What is far away has less color.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider};
use super::noise::{FAR, Field, field};
use super::svg::{Pen, Point, blend, drawing, glow, graded, path, pen, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::saturating_u32;

/// Ranges of mountains in mist, with firs on the nearest ones and a low sun over them.
pub static MOUNTAINS: Maker = Maker {
    id: "mountains",
    label: english!("Mountains in mist"),
    detail: english!("Ranges one behind the other, and a low sun"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("ranges", english!("Mountain ranges"), 2.0, 9.0, 6.0),
        slider("height", english!("Height"), 10.0, 100.0, 58.0),
        slider("rough", english!("Roughness"), 0.0, 100.0, 50.0),
        slider("mist", english!("Mist"), 0.0, 100.0, 60.0),
        slider("trees", english!("Trees"), 0.0, 100.0, 45.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    if how.what == Use::Head { head(how) } else { scene(how) }
}

fn scene(how: &How) -> String {
    let (wide, high) = (SCENE.wide, SCENE.high);
    let land = field(&mut dice_of(&format!("{} land", js::text(how.seed))), FAR, FAR);
    let (rough, height, mist) = (how.value("rough"), how.value("height"), how.value("mist"));
    let ranges = ranges_of(how.value("ranges"), |near, nth| {
        let lie = Lie {
            from: 0.0,
            wide,
            step: 18.0 - rough / 14.0,
            long: 420.0 - near * 160.0,
            tall: (90.0 + height * 2.9) * (1.0 - near * 0.6),
            foot: high * (0.56 + near * 0.36),
            peak: [1180.0 + if nth % 2.0 == 0.0 { 130.0 } else { -150.0 }, 430.0],
        };
        Range {
            near,
            ridge: ridge_of(&land, nth, rough, &lie),
            tree: 26.0 + near * 30.0,
            mist: 180.0 - mist,
        }
    });
    let (defs, shapes) = drawn(&ranges, high, how);
    let parts = [
        tag("defs", &[], &defs),
        sky(&ranges, [860.0, 1330.0], 74.0, how.seed),
        shapes,
    ];
    drawing(wide, high, &parts)
}

fn head(how: &How) -> String {
    let (from, wide, high) = (HEAD.from, HEAD.wide, HEAD.high);
    let land = field(&mut dice_of(&format!("{} land", js::text(how.seed))), FAR, FAR);
    let (rough, height, mist) = (how.value("rough"), how.value("height"), how.value("mist"));
    let ranges = ranges_of((how.value("ranges") / 2.0).ceil(), |near, nth| {
        let lie = Lie {
            from,
            wide,
            step: 9.0 - rough / 25.0,
            long: 230.0 - near * 70.0,
            tall: (16.0 + height * 0.53) * (1.0 - near * 0.5),
            foot: high * (0.72 + near * 0.26),
            peak: [1880.0 + if nth % 2.0 == 0.0 { 40.0 } else { -190.0 }, 150.0],
        };
        Range {
            near,
            ridge: ridge_of(&land, nth, rough, &lie),
            tree: 9.0 + near * 8.0,
            mist: 40.0 - mist * 0.2,
        }
    });
    let (defs, shapes) = drawn(&ranges, high, how);
    behind_name(&defs, &[sky(&ranges, [1640.0, 1880.0], 20.0, how.seed), shapes])
}

/// A low sun with its light and a few birds. It stands over the ridge where that leaves it the most room.
fn sky(ranges: &[Range], [from, to]: [f64; 2], size: f64, seed: f64) -> String {
    // All ridges have their places at the same distances, so the highest line of all is the highest at each of them.
    let line: Vec<Point> = ranges.first().map_or_else(Vec::new, |first| {
        let highest = |at: usize| {
            let high = |range: &Range| range.ridge.get(at).map_or(f64::NAN, |place| place[1]);
            ranges.iter().map(high).fold(f64::INFINITY, f64::min)
        };
        first
            .ridge
            .iter()
            .enumerate()
            .map(|(at, [x, _])| [*x, highest(at)])
            .collect()
    });
    let top_at = |x: f64| {
        let near = line.iter().filter(|[at, _]| (at - x).abs() < size);
        near.map(|[_, y]| *y).fold(f64::INFINITY, f64::min)
    };
    let tops = line
        .iter()
        .filter(|[x, _]| *x >= from && *x <= to)
        .map(|[x, _]| [*x, top_at(*x)]);
    let lowest = tops.reduce(|lowest, one| if one[1] > lowest[1] { one } else { lowest });
    // Every ridge has places where the sun is looked for.
    let [x, top] = lowest.unwrap_or([from, 0.0]);
    let y = (size * 1.4).max(top - size * 1.2);
    [
        tag(
            "circle",
            &says!["cx": x, "cy": y, "r": size * 5.0, "fill": "url(#sun)"],
            "",
        ),
        tag("circle", &says!["cx": x, "cy": y, "r": size, "fill": "@second"], ""),
        birds(&mut dice_of(&format!("{} birds", js::text(seed))), [x, y], size / 57.0),
    ]
    .concat()
}

/// Mountains side by side, as they are drawn.
struct Range {
    /// How near it is: 0 for the farthest and 1 for the nearest.
    near: f64,
    ridge: Vec<Point>,
    /// How high a tree on it is.
    tree: f64,
    /// How far under its foot its color has gone into the mist.
    mist: f64,
}

/// So many ranges from the farthest to the nearest, each as `one` makes it.
#[expect(clippy::float_cmp, reason = "a count is a whole number")]
fn ranges_of(count: f64, one: impl Fn(f64, f64) -> Range) -> Vec<Range> {
    let range = |nth: f64| {
        let near = if count == 1.0 { 1.0 } else { nth / (count - 1.0) };
        one(near, nth)
    };
    (0..saturating_u32(count)).map(f64::from).map(range).collect()
}

/// What a ridge is like.
struct Lie {
    /// Where it begins, and where it ends.
    from: f64,
    wide: f64,
    /// How far it is from one of its points to the next.
    step: f64,
    /// How long and how high its mountains are.
    long: f64,
    tall: f64,
    foot: f64,
    /// Where the highest ones are, and how far they reach to each side.
    peak: [f64; 2],
}

fn ridge_of(land: &Field, nth: f64, rough: f64, lie: &Lie) -> Vec<Point> {
    let Lie {
        from,
        wide,
        step,
        long,
        tall,
        foot,
        peak,
    } = *lie;
    let much = 0.25 + rough / 260.0;
    let mut ridge = Vec::new();
    let mut x = from;
    while x < wide + step {
        let (mut sum, mut share, mut times) = (0.0, 1.0, 1.0);
        for layer in [0.0, 1.0, 2.0, 3.0, 4.0] {
            // Where soft land goes through its middle there is an edge, and that is a summit.
            sum += (0.5 - land((x / long) * times + nth * 5.3, nth * 7.7 + layer * 3.1).abs()) * share;
            share *= much;
            times *= 2.1;
        }
        let from_peak = (x - peak[0]) / peak[1];
        let main = math::exp(-(from_peak * from_peak));
        ridge.push([x, foot - tall * (0.2 + sum * 1.1 + main * 0.6)]);
        x += step;
    }
    ridge
}

/// The ranges as shapes, and the mist that each goes into.
fn drawn(ranges: &[Range], high: f64, how: &How) -> (String, String) {
    let (mist, trees) = (how.value("mist"), how.value("trees"));
    let mut mists = vec![glow("sun", "@second", 0.55)];
    let mut shapes = String::new();
    for (nth, range) in ranges.iter().enumerate() {
        let Range {
            near,
            ridge,
            tree,
            mist: under,
        } = range;
        let top = ridge.iter().map(|[_, y]| *y).fold(f64::INFINITY, f64::min);
        let foot = ridge.iter().map(|[_, y]| *y).fold(f64::NEG_INFINITY, f64::max);
        let strong = js::round(14.0 + near * 38.0);
        let weak = js::round(strong * (1.0 - mist / 105.0)).max(2.0);
        let colors = (
            format!("@accent-{}", js::text(strong)),
            format!("@accent-{}", js::text(weak)),
        );
        mists.push(graded(
            &format!("r{nth}"),
            &blend(&colors.0, &colors.1),
            Some(([0.0, top], [0.0, foot + under])),
        ));
        let (Some(first), Some(last)) = (ridge.first(), ridge.last()) else {
            continue;
        };
        let corners: Vec<Point> = ridge
            .iter()
            .copied()
            .chain([[last[0], high], [first[0], high]])
            .collect();
        let mut lines = pen();
        lines.straight(&corners, true);
        if *near > 0.55 && trees > 0.0 {
            let mut throws = dice_of(&format!("{} trees {nth}", js::text(how.seed)));
            forest(&mut lines, ridge, &mut throws, trees / 100.0, *tree);
        }
        shapes.push_str(&path(&lines, &says!["fill": format!("url(#r{nth})")]));
    }
    (mists.concat(), shapes)
}

/// Firs along a ridge, in groups.
fn forest(lines: &mut Pen, ridge: &[Point], throws: &mut Dice, much: f64, tall: f64) {
    let groups = field(throws, 32.0, 1.0);
    for ([x, y], at) in ridge.iter().zip(0_u32..) {
        let (high, aside) = (tall * throws.between(0.6, 1.25), throws.between(-4.0, 4.0));
        if groups(f64::from(at) / 9.0, 0.5) * 0.65 + 0.5 < much {
            fir(lines, x + aside, y + tall * 0.2, high);
        }
    }
}

fn fir(lines: &mut Pen, x: f64, y: f64, high: f64) {
    let half = high * 0.2;
    let (waist, low) = (y - high * 0.6, y);
    lines.straight(
        &[
            [x, y - high],
            [x + half * 0.6, waist],
            [x + half * 0.3, waist],
            [x + half, low],
            [x - half, low],
            [x - half * 0.3, waist],
            [x - half * 0.6, waist],
        ],
        true,
    );
}

/// A few birds beside the sun.
fn birds(throws: &mut Dice, [sun_x, sun_y]: Point, size: f64) -> String {
    let mut lines = pen();
    let (flock_x, high) = (
        sun_x - throws.between(170.0, 280.0) * size,
        sun_y - throws.between(0.0, 110.0) * size,
    );
    let flock_y = high.max(64.0 * size);
    let mut nth = throws.whole(3.0, 6.0);
    while nth > 0.0 {
        let (x, y) = (
            flock_x + throws.between(-90.0, 90.0) * size,
            flock_y + throws.between(-40.0, 40.0) * size,
        );
        let wing = throws.between(8.0, 14.0) * size;
        lines
            .move_to(x - wing, y - wing * 0.35)
            .bend([x - wing * 0.4, y - wing * 0.6], x, y)
            .bend([x + wing * 0.4, y - wing * 0.6], x + wing, y - wing * 0.35);
        nth -= 1.0;
    }
    let says = says![
        "fill": "none",
        "stroke": "@text",
        "stroke-opacity": 0.6,
        "stroke-width": 2.0 * size,
        "stroke-linecap": "round",
    ];
    path(&lines, &says)
}
