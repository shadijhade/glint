//! A window of colored glass, with thin gaps between its pieces. The colors are strong where the light comes from.

use super::cells::{Break, Cell, cells_of, cut};
use super::maker::{HEAD, How, Maker, SCENE, Use, repeated, slider, tiled};
use super::noise::{FAR, along, field};
use super::svg::{Pen, Point, drawing, path, pen};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::making::record::Record;
use crate::{english, says};

/// Draws a window of colored glass.
pub static GLASS: Maker = Maker {
    id: "glass",
    label: english!("Colored glass"),
    detail: english!("Pieces of glass with a light behind them"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Size of the pieces"), 0.0, 100.0, 45.0),
        slider("loose", english!("Unevenness"), 0.0, 100.0, 80.0),
        slider("gap", english!("Gaps"), 0.0, 100.0, 35.0),
        slider("light", english!("Lighting"), 0.0, 100.0, 60.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    if how.what == Use::Pattern { tile(how) } else { pane(how) }
}

/// The pieces of one color, and how much of it there is.
struct Tone {
    fill: &'static str,
    much: f64,
    lines: Pen,
}

fn pane(how: &How) -> String {
    let is_head = how.what == Use::Head;
    let (wide, high) = if is_head {
        (HEAD.wide, HEAD.high)
    } else {
        (SCENE.wide, SCENE.high)
    };
    let size = if is_head {
        26.0 + how.value("size") * 0.4
    } else {
        70.0 + how.value("size") * 1.5
    };
    let seed = js::text(how.seed);
    let mut throws = dice_of(&format!("{seed} glass"));
    let pieces = pieces_of(&mut throws, wide + 2.0 * size, high + 2.0 * size, size, how);
    let sun_x = if is_head {
        throws.between(1780.0, 1920.0)
    } else {
        throws.between(1120.0, 1380.0)
    };
    let sun_y = if is_head { 50.0 } else { throws.between(620.0, 820.0) };
    let reach = (if is_head { 700.0 } else { 900.0 }) * (0.5 + how.value("light") / 100.0);
    let clouds = field(&mut dice_of(&format!("{seed} clouds")), FAR, FAR);
    let mut tones = dice_of(&format!("{seed} tones"));
    let mut shines = pen();
    let mut all: Record<Tone> = Record::new();
    for piece in &pieces {
        let (x, y) = (piece.x - size, piece.y - size);
        let (tone, chance) = (tones.next(), tones.next());
        // The light reaches farther to the sides than up, for a window is wide.
        let straight = math::hypot2((x - sun_x) * if is_head { 1.0 } else { 0.72 }, y - sun_y) / reach;
        let away = straight + clouds(x / size / 4.0, y / size / 4.0) * 0.25;
        let much = js::round((1.0 - along(away, 0.0, 1.15)) * (0.55 + tone * 0.45) * 20.0) / 20.0;
        let shine = shine_of(piece, size, &mut tones);
        if much <= 0.0 {
            continue;
        }
        let fill = if away < 0.22 + chance * 0.2 {
            "@second"
        } else if chance > 0.93 {
            "@folder"
        } else {
            "@accent"
        };
        let key = format!("{fill} {}", js::text(much));
        if !all.has(&key) {
            let lines = pen();
            all.set(key.as_str(), Tone { fill, much, lines });
        }
        if let Some(tone) = all.get_mut(&key) {
            lay(&mut tone.lines, &piece.corners, x, y);
        }
        if much > 0.2 {
            lay(&mut shines, &shine, x, y);
        }
    }
    let mut colors: Vec<String> = all
        .values()
        .map(|tone| path(&tone.lines, &says!["fill": tone.fill, "fill-opacity": tone.much]))
        .collect();
    colors.push(shone(&shines));
    drawing(wide, high, &colors)
}

/// Which of the pens of a tile draws the pieces without a color, and those of the one color and of the other.
const PLAIN: usize = 0;
const ACCENT: usize = 1;
const SECOND: usize = 2;

fn tile(how: &How) -> String {
    let edge = 480.0;
    let size = 40.0 + how.value("size") * 1.1;
    let light = how.value("light");
    let seed = js::text(how.seed);
    let mut tones = dice_of(&format!("{seed} tones"));
    let mut colors = [pen(), pen(), pen()];
    let mut shines = pen();
    for piece in pieces_of(&mut dice_of(&format!("{seed} glass")), edge, edge, size, how) {
        let chance = tones.next() * 100.0;
        let color = if chance < light * 0.45 {
            ACCENT
        } else if chance < light * 0.6 {
            SECOND
        } else {
            PLAIN
        };
        let shine = shine_of(&piece, size, &mut tones);
        for [x, y] in repeated(piece.x, piece.y, size * 1.5, edge, edge) {
            lay(&mut colors[color], &piece.corners, x, y);
            if color != PLAIN {
                lay(&mut shines, &shine, x, y);
            }
        }
    }
    let [plain, accent, second] = colors;
    tiled(
        edge,
        edge,
        0.6,
        "",
        &[
            path(&plain, &says!["fill": "@text", "fill-opacity": 0.12]),
            path(&accent, &says!["fill": "@accent", "fill-opacity": 0.55]),
            path(&second, &says!["fill": "@second", "fill-opacity": 0.55]),
            shone(&shines),
        ],
    )
}

/// The ground of a window, broken into pieces that are about so large.
fn pieces_of(throws: &mut Dice, wide: f64, high: f64, size: f64, how: &How) -> Vec<Cell> {
    let ground = Break {
        wide,
        high,
        across: 2.0_f64.max(js::round(wide / size)),
        down: 2.0 * 1.0_f64.max(js::round(high / size / 1.732)),
        loose: how.value("loose") / 100.0,
        gap: 0.5 + how.value("gap") * size * 0.0005,
    };
    cells_of(throws, &ground)
}

/// The bright stripes on the pieces of glass, as a drawing.
fn shone(shines: &Pen) -> String {
    path(shines, &says!["fill": "#ffffff", "fill-opacity": 0.13])
}

/// The bright stripe on a piece of glass.
fn shine_of(piece: &Cell, size: f64, throws: &mut Dice) -> Vec<Point> {
    let (from, wide) = (throws.between(-0.4, 0.2) * size, throws.between(0.08, 0.26) * size);
    cut(&cut(&piece.corners, 0.8, 0.6, from + wide), -0.8, -0.6, -from)
}

/// Draws what has these corners round a place, if anything is left of it.
fn lay(lines: &mut Pen, corners: &[Point], x: f64, y: f64) {
    let placed: Vec<Point> = corners.iter().map(|[to_x, to_y]| [x + to_x, y + to_y]).collect();
    if corners.len() > 2 {
        lines.straight(&placed, true);
    }
}
