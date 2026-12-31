//! Rain on a window in the evening: drops of all sizes, some that run down, and the lights of a street far behind them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, repeated, slider, tiled};
use super::noise::along;
use super::svg::{Pen, Point, both, drawing, graded, path, pen, short, tag};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::saturating_u32;
use std::fmt::Write as _;
use std::sync::LazyLock;

/// Drops on a window, some of them running down, and round lights far behind the glass.
pub static RAIN: Maker = Maker {
    id: "rain",
    label: english!("Rain on the window"),
    detail: english!("Drops on glass, and lights far behind them"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("drops", english!("Drops"), 5.0, 100.0, 50.0),
        slider("size", english!("Size of the drops"), 0.0, 100.0, 45.0),
        slider("running", english!("Running drops"), 0.0, 100.0, 40.0),
        slider("lights", english!("Lights behind"), 0.0, 100.0, 50.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let pane = pane_of(how.what);
    let all = [lights_of(how, &pane), drops_of(how, &pane)];
    match how.what {
        Use::Pattern => tiled(pane.wide, pane.high, 0.75, &DEFS, &all),
        Use::Head => behind_name(&DEFS, &all),
        Use::Scene => {
            let [lights, drops] = all;
            drawing(pane.wide, pane.high, &[tag("defs", &[], &DEFS), lights, drops])
        }
    }
}

/// How large a window is, and what is on it and behind it.
#[derive(Clone, Copy)]
struct Pane {
    /// How far from the left there is something on it.
    from: f64,
    wide: f64,
    high: f64,
    /// How many drops there are at most, and how large they are, where 1 is as in a scene.
    drops: f64,
    scale: f64,
    /// How many lights there are for each step of the slider, how large they are, and how strong.
    often: f64,
    large: f64,
    strong: f64,
}

/// The window that a drawing for `what` is.
const fn pane_of(what: Use) -> Pane {
    match what {
        Use::Scene => Pane {
            from: 0.0,
            wide: SCENE.wide,
            high: SCENE.high,
            drops: 260.0,
            scale: 1.0,
            often: 0.36,
            large: 1.0,
            strong: 1.0,
        },
        Use::Pattern => Pane {
            from: 0.0,
            wide: 440.0,
            high: 440.0,
            drops: 80.0,
            scale: 0.62,
            often: 0.09,
            large: 0.6,
            strong: 0.6,
        },
        Use::Head => Pane {
            from: HEAD.from,
            wide: HEAD.wide,
            high: HEAD.high,
            drops: 95.0,
            scale: 0.45,
            often: 0.36,
            large: 0.36,
            strong: 1.0,
        },
    }
}

/// A drop shows the world upside down: the ground at its top and the bright sky at its foot.
static DROP: LazyLock<Pen> = LazyLock::new(|| {
    let mut shape = pen();
    shape
        .move_to(0.0, -18.0)
        .curve([9.0, -18.0], [15.0, -8.0], 15.0, 2.0)
        .arc(15.0, -15.0, 2.0, true, false)
        .curve([-15.0, -8.0], [-9.0, -18.0], 0.0, -18.0)
        .close();
    shape
});

/// The bright line at the upper left of a drop.
static SHINE: LazyLock<String> = LazyLock::new(|| {
    let mut line = pen();
    line.move_to(-8.5, 0.0).bend([-7.5, -8.5], -1.5, -11.5);
    let says = says![
        "fill": "none",
        "stroke": "#ffffff",
        "stroke-linecap": "round",
        "stroke-opacity": 0.9,
        "stroke-width": 3.2,
    ];
    path(&line, &says)
});

/// The water in a drop, that in its trail, and the drop itself.
static DEFS: LazyLock<String> = LazyLock::new(|| {
    let water = [
        (0.0, "@accent", Some(0.5)),
        (0.45, "@accent", Some(0.2)),
        (1.0, "#ffffff", Some(0.8)),
    ];
    let wet = [(0.0, "@accent", Some(0.0)), (1.0, "@accent", Some(0.2))];
    let says = says!["fill": "url(#w)", "stroke": "@accent", "stroke-opacity": 0.4, "stroke-width": 1.4];
    let drop = [path(&DROP, &says), SHINE.clone()].concat();
    [
        graded("w", &water, None),
        graded("t", &wet, None),
        tag("g", &says!["id": "d"], &drop),
    ]
    .concat()
});

/// Where something is on a pane that reaches so far from its middle. On a tile it is beyond the edges too.
fn places_of(what: Use, pane: &Pane, x: f64, y: f64, reach: f64) -> Vec<Point> {
    if what == Use::Pattern {
        repeated(x, y, reach, pane.wide, pane.high)
    } else {
        vec![[x, y]]
    }
}

/// Where a drop is, and how far it reaches.
struct Wet {
    x: f64,
    y: f64,
    reach: f64,
}

/// The drops, none of them over another, with a mist of small ones between them.
fn drops_of(how: &How, pane: &Pane) -> String {
    let Pane { from, wide, high, .. } = *pane;
    let scale = pane.scale * (0.55 + how.value("size") * 0.01);
    let mut throws = dice_of(&format!("{} drops", js::text(how.seed)));
    let (mut fine, mut finer) = (pen(), pen());
    let mut there: Vec<Wet> = Vec::new();
    let (mut trails, mut drops) = (String::new(), String::new());
    // As many as there are whole numbers from 0 that are less than what the slider asks for.
    let count = ((pane.drops * how.value("drops")) / 100.0).ceil();
    for _ in 0..saturating_u32(count) {
        let (x, y) = (throws.between(from, wide), throws.next() * high);
        let size = (0.3 + math::pow(throws.next(), 3.0) * 1.9) * scale;
        let (runs, long, chance) = (throws.next() * 100.0, throws.between(90.0, 330.0) * size, throws.next());
        let (turn, broad) = (throws.between(-1.0, 1.0), throws.between(0.82, 1.14));
        for dot in 0..5 {
            let lines = if dot == 0 { &mut fine } else { &mut finer };
            let (dot_x, dot_y) = (throws.between(from, wide), throws.next() * high);
            for [at_x, at_y] in places_of(how.what, pane, dot_x, dot_y, 6.0) {
                lines.dot(at_x, at_y);
            }
        }
        // Where the names of places are there is less rain.
        if how.what == Use::Scene && chance > 0.45 + along(x + y * 0.8, 200.0, 1300.0) * 0.55 {
            continue;
        }
        let reach = 19.0 * size;
        if there
            .iter()
            .any(|other| math::hypot2(other.x - x, other.y - y) < (other.reach + reach) * 1.15)
        {
            continue;
        }
        there.push(Wet { x, y, reach });
        let is_running = runs < how.value("running") * 0.6 && size > scale * 0.45;
        let scales = format!("{} {}", short(size * broad, 2), short(size, 2));
        let far = if is_running { long + reach } else { reach * 1.3 };
        for [at_x, at_y] in places_of(how.what, pane, x, y, far) {
            let (left, top) = (short(at_x, 1), short(at_y, 1));
            let _ = write!(
                drops,
                "<use href='#d' transform='translate({left} {top}) scale({scales})'/>"
            );
            if is_running {
                trails.push_str(&trail(at_x, at_y, 11.0 * size * broad, long, turn));
            }
        }
    }
    let dots = says!["stroke": "@text", "stroke-linecap": "round"];
    let thin = says!["stroke-width": 3.0 * scale, "stroke-opacity": 0.3];
    let thick = says!["stroke-width": 6.0 * scale, "stroke-opacity": 0.25];
    [
        path(&finer, &both(&dots, &thin)),
        path(&fine, &both(&dots, &thick)),
        trails,
        drops,
    ]
    .concat()
}

/// The wet way that a running drop leaves above it.
fn trail(x: f64, y: f64, half: f64, long: f64, turn: f64) -> String {
    let (top_x, top_y, middle) = (x + turn * half * 1.4, y - long, y - long * 0.45);
    let mut way = pen();
    way.move_to(top_x, top_y)
        .curve([top_x + half * 0.5, middle], [x + half, middle], x + half, y)
        .line(x - half, y)
        .curve([x - half, middle], [top_x - half * 0.5, middle], top_x, top_y)
        .close();
    path(&way, &says!["fill": "url(#t)"])
}

/// Lights so far behind the glass that they are only round spots.
fn lights_of(how: &How, pane: &Pane) -> String {
    let Pane {
        from,
        wide,
        high,
        often,
        large,
        strong,
        ..
    } = *pane;
    let mut throws = dice_of(&format!("{} lights", js::text(how.seed)));
    let mut all = String::new();
    let mut nth = 0.0;
    while nth < how.value("lights") * often {
        let (mut x, mut y) = (throws.between(from, wide), throws.next() * high);
        // Most of those in a scene are at the lower right.
        if how.what == Use::Scene {
            (x, y) = (wide * (1.0 - math::pow(x / wide, 1.5)), high * 0.4 + y * 0.6);
        }
        let (size, color) = (
            throws.between(34.0, 100.0) * large,
            throws.one(&["@second", "@folder", "@accent"]),
        );
        let much = throws.between(0.12, 0.34) * strong;
        let rim = says!["stroke": color, "stroke-opacity": much * 0.7, "stroke-width": 2.0 * large];
        for [cx, cy] in places_of(how.what, pane, x, y, size + 1.0) {
            let says = says!["cx": cx, "cy": cy, "r": size, "fill": color, "fill-opacity": much];
            all.push_str(&tag("circle", &both(&says, &rim), ""));
        }
        nth += 1.0;
    }
    all
}
