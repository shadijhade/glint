//! A drawing as it is made by hand: a [`Board`] of shapes that are drawn, moved and painted, of which a [`Drawing`] is
//! written that goes into the theme. The one that is there already is taken apart into its shapes ([`Drawing::apart`]),
//! so that any drawing can be gone on with.
//!
//! - `hand` has what each tool does to a board,
//! - `figures` what is drawn with them: smooth lines, paths from corner to corner, rectangles, ovals, stars,
//! - `cells` the pixels,
//! - `symmetry` what is there several times,
//! - `steps` what was done, to take it back.

mod cells;
mod figures;
mod hand;
mod steps;
mod symmetry;

pub use super::super::drawing::{Area, Board, Dye, Ends, Loop, Mark, Middle, Paint, Shape, Spot, Way};
pub use cells::{Cell, Grid, count_in};
pub use figures::{Corner, Figure, path, smooth};
pub use hand::{Hand, Tool};
pub use steps::Steps;
pub use symmetry::{Copied, Symmetry};

use super::super::drawing::short;
use super::super::{
    Address, Apart, BarShape, Buttons, Color, Drawing, DrawingError, Drawings, HeadCover, Marks, Pattern, Scene,
    SheetShape, Style, Tiles,
};

/// How finely numbers are written: a step is no more than this part of the longer side.
const FINE: f64 = 2000.;

impl Board {
    /// An empty one that shows `wide` by `high`.
    #[must_use]
    pub const fn sized(wide: f64, high: f64) -> Self {
        Self {
            view: Area {
                left: 0.,
                top: 0.,
                wide,
                high,
            },
            under: None,
            shapes: Vec::new(),
            mark: None,
            middle: None,
        }
    }

    /// An empty one for a drawing called `name`, as large as what it is for.
    #[must_use]
    pub fn named(name: &str) -> Self {
        let name = Drawings::of_both(name);
        let (wide, high) = match name {
            Drawings::SCENE => (1600., 1000.),
            Drawings::HEAD => (2000., 100.),
            Drawings::PATTERN => (64., 64.),
            _ if Drawings::is_frame(name) => (96., 96.),
            _ if Drawings::uses().contains(&name) || Drawings::is_of_ending(name) => (48., 48.),
            _ => (120., 120.),
        };
        let mut board = Self::sized(wide, high);
        board.middle = Drawings::is_frame(name).then(|| board.usual_middle());
        board
    }

    /// Where the middle of a frame is to begin with: a third is round it on each side.
    #[must_use]
    pub fn usual_middle(&self) -> Middle {
        let edge = self.view.wide.min(self.view.high) / 3.;
        Middle {
            area: self.view.wider(-edge),
            tiles: false,
        }
    }

    /// Where the sign of a folder or of a kind of files goes to begin with: in the middle, half as large as all of it.
    #[must_use]
    pub fn usual_mark(&self) -> Mark {
        let side = self.view.wide.min(self.view.high) / 2.;
        let middle = self.view.middle();
        Mark {
            area: Area {
                left: middle.0 - side / 2.,
                top: middle.1 - side / 2.,
                wide: side,
                high: side,
            },
            paint: None,
            over: self.shapes.len(),
        }
    }

    /// Whether nothing is drawn on it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty() && self.under.is_none()
    }

    /// What is on it, as a drawing. `None` where there is nothing to see.
    ///
    /// # Errors
    ///
    /// When there is more on it than a drawing can have.
    pub fn drawing(&self) -> Result<Option<Drawing>, DrawingError> {
        if self.shapes.is_empty() && self.mark.is_none() && self.middle.is_none() {
            return Ok(self.under.clone());
        }
        if self.is_empty() {
            return Ok(None);
        }
        match Drawing::read(&self.text()) {
            Ok(drawing) => Ok(Some(drawing)),
            Err(DrawingError::Empty) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// What is on it as an SVG, which [`Drawing::read`] cleans.
    fn text(&self) -> String {
        let round = 10_f64.powf((FINE / self.view.wide.max(self.view.high)).log10().ceil().max(0.));
        let of = |numbers: [f64; 4], whole: bool| {
            let round = if whole { 1e4 } else { round };
            numbers.map(|number| short((number * round).round() / round))
        };
        let Area { left, top, wide, high } = self.view;
        let view = of([left, top, wide, high], true).join(" ");
        let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{view}\">");
        let place = |area: Area| {
            let [x, y, wide, high] = of([area.left, area.top, area.wide, area.high], false);
            format!("x=\"{x}\" y=\"{y}\" width=\"{wide}\" height=\"{high}\"")
        };
        if let Some(under) = &self.under {
            out.push_str(&inside(under.text()));
        }
        let mark = self.mark.map(|mark| {
            let paint = mark.paint.map_or_else(String::new, |paint| {
                let share = short(f64::from(paint.much.get()) / 100.);
                format!(" fill=\"{}\" fill-opacity=\"{share}\"", paint.dye.text())
            });
            (mark.over, format!("<rect id=\"mark\" {}{paint}/>", place(mark.area)))
        });
        let sign = |out: &mut String, nth: usize, is_last: bool| {
            if let Some((_, mark)) = mark.as_ref().filter(|(over, _)| *over == nth || is_last && *over > nth) {
                out.push_str(mark);
            }
        };
        for (nth, shape) in self.shapes.iter().enumerate() {
            sign(&mut out, nth, false);
            shape.write(&mut out, round);
        }
        sign(&mut out, self.shapes.len(), true);
        if let Some(Middle { area, tiles }) = self.middle {
            let tiles = if tiles { " data-repeat=\"tile\"" } else { "" };
            out.extend(["<rect id=\"slice\" ", &place(area), tiles, "/>"]);
        }
        out.push_str("</svg>");
        out
    }

    /// The shape at `spot`, or so `near` to it: of several the one in front.
    #[must_use]
    pub fn at(&self, spot: Spot, near: f64) -> Option<usize> {
        self.shapes.iter().rposition(|shape| shape.is_at(spot, near))
    }

    /// Puts `shape` in front of the others, and says which it is then. A sign that is in front of all of them stays there.
    pub fn put(&mut self, shape: Shape) -> usize {
        let nth = self.shapes.len();
        self.shapes.push(shape);
        if let Some(mark) = self.mark.as_mut().filter(|mark| mark.over >= nth) {
            mark.over = nth + 1;
        }
        nth
    }

    /// Takes the shape `nth` off it.
    pub fn take(&mut self, nth: usize) -> Option<Shape> {
        let shape = (nth < self.shapes.len()).then(|| self.shapes.remove(nth))?;
        if let Some(mark) = self.mark.as_mut().filter(|mark| mark.over > nth) {
            mark.over -= 1;
        }
        Some(shape)
    }

    /// Has the shape `nth` change places with the one in front of it, or with the one behind. Which it is then.
    pub fn bring(&mut self, nth: usize, forward: bool) -> usize {
        let other = if forward {
            nth.checked_add(1)
        } else {
            nth.checked_sub(1)
        };
        match other.filter(|other| (*other).max(nth) < self.shapes.len()) {
            Some(other) => {
                self.shapes.swap(nth, other);
                other
            }
            None => nth,
        }
    }

    /// It with `dye` wherever it has the color `from`.
    #[must_use]
    pub fn dyed(&self, from: Color, dye: Dye) -> Self {
        let mut board = self.clone();
        board.under = self.under.as_ref().map(|under| under.dyed(from, dye));
        let shapes = board
            .shapes
            .iter_mut()
            .flat_map(|shape| [&mut shape.fill, &mut shape.line]);
        let mark = board.mark.as_mut().map(|mark| &mut mark.paint);
        for paint in shapes.chain(mark).flatten() {
            if paint.dye == Dye::Is(from) {
                paint.dye = dye;
            }
        }
        board
    }
}

impl Shape {
    /// It in a box of another size, or elsewhere.
    #[must_use]
    pub fn sized(&self, to: Area) -> Self {
        self.area()
            .map_or_else(|| self.clone(), |area| self.brought(&|spot| area.drawn_out(to, spot)))
    }

    /// It so much further.
    #[must_use]
    pub fn moved(&self, (across, down): Spot) -> Self {
        self.brought(&|(x, y)| (x + across, y + down))
    }

    /// It turned round its middle by so many degrees, round the clock.
    #[must_use]
    pub fn turned(&self, degrees: f64) -> Self {
        let Some(area) = self.area() else {
            return self.clone();
        };
        let ((sin, cos), middle) = (degrees.to_radians().sin_cos(), area.middle());
        self.brought(&|(x, y)| {
            let (x, y) = (x - middle.0, y - middle.1);
            (middle.0 + cos * x - sin * y, middle.1 + sin * x + cos * y)
        })
    }

    /// It the other way round: what was at its left is at its right.
    #[must_use]
    pub fn mirrored(&self) -> Self {
        let Some(area) = self.area() else {
            return self.clone();
        };
        let twice = 2. * area.middle().0;
        self.brought(&|(x, y)| (twice - x, y))
    }
}

/// Chooses `one` for the modes that the drawing `name` is for: in what the `style` says for both, and in what it says for a
/// mode alone where the drawing is for that one, or where that would go before what is said for both.
fn choose<Of: Copy + PartialEq>(
    style: &mut Style,
    name: &str,
    one: Of,
    both: fn(&mut Style) -> &mut Of,
    alone: fn(&mut Apart) -> &mut Option<Of>,
) {
    let (common, is_for_both) = (*both(style), Drawings::of_both(name) == name);
    for dark in [false, true] {
        let own = alone(style.apart.of_mut(dark));
        let is_for_it = Drawings::is_of_mode(name, dark);
        if is_for_both && own.is_some() || is_for_it && own.unwrap_or(common) != one {
            *own = Some(one);
        }
    }
    if is_for_both {
        *both(style) = one;
    }
}

/// Has `style` show its drawing `name`, where one of that name isn't seen before it is chosen: a scene, a pattern, what is
/// behind the head, the window's own buttons, and the frames of what is selected and of cards. A toolbar that is flat and
/// an address without a box have no edge for a frame, so they get one.
pub fn show(style: &mut Style, name: &str) {
    let both = Drawings::of_both(name);
    match both {
        Drawings::HEAD => choose(
            style,
            name,
            HeadCover::Scene,
            |style| &mut style.head.cover,
            |apart| &mut apart.head_cover,
        ),
        Drawings::SCENE | Drawings::PATTERN => {
            let is_scene = both == Drawings::SCENE;
            for dark in [false, true] {
                let is_for_it = Drawings::is_of_mode(name, dark);
                let palette = style.palette_mut(dark);
                // What a mode has for itself goes before what is there for both.
                if is_scene && (is_for_it || name == both && palette.scene.is_some()) {
                    palette.scene = Some(Scene::Own);
                } else if !is_scene && (is_for_it || name == both && palette.pattern.is_some()) {
                    palette.pattern = Some(Pattern::Own);
                }
            }
            if name == both && is_scene {
                style.scene.scene = Scene::Own;
            } else if name == both {
                style.texture.pattern = Pattern::Own;
            }
        }
        Drawings::FRAME_SELECTED => choose(
            style,
            name,
            Marks::Frame,
            |style| &mut style.marks,
            |apart| &mut apart.marks,
        ),
        // Islands are cards as well.
        Drawings::FRAME_CARD if style.sheet != SheetShape::Islands => choose(
            style,
            name,
            Tiles::Card,
            |style| &mut style.tiles,
            |apart| &mut apart.tiles,
        ),
        Drawings::FRAME_BAR if style.bar.shape == BarShape::Flat => style.bar.shape = BarShape::default(),
        Drawings::FRAME_FIELD if matches!(style.address, Address::Line | Address::Plain) => {
            style.address = Address::default();
        }
        _ if Drawings::buttons().contains(&both) => style.buttons = Buttons::Own,
        _ => {}
    }
}

/// What is in the text of a drawing, with what it says of all of it.
fn inside(text: &str) -> String {
    let after = text
        .split_once("viewBox=\"")
        .and_then(|(_, after)| after.split_once('"'));
    let said = after.and_then(|(_, after)| after.split_once('>'));
    let Some((said, rest)) = said.filter(|(said, _)| !said.ends_with('/')) else {
        return String::new();
    };
    let rest = rest.strip_suffix("</svg>").unwrap_or(rest);
    ["<g", said, ">", rest, "</g>"].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Role;
    use crate::wallpaper::Percent;
    use serde_json::json;

    /// A shape for a test: an oval in a box.
    fn oval(from: Spot, to: Spot, dye: Dye) -> Shape {
        let drawn = Figure::Oval.drawn_out(from, to, false).expect("an oval");
        let mut shape = Shape::new(vec![drawn]);
        shape.fill = Some(dye.into());
        shape
    }

    #[test]
    fn a_drawing_is_as_large_as_what_it_is_for() {
        let sides = |name: &str| {
            let view = Board::named(name).view;
            (view.wide, view.high)
        };
        assert_eq!(
            (sides("scene-dark"), sides("head"), sides("pattern-light")),
            ((1600., 1000.), (2000., 100.), (64., 64.))
        );
        assert_eq!(
            (sides("folder-music"), sides("ext-rs"), sides("moon")),
            ((48., 48.), (48., 48.), (120., 120.))
        );
        let frame = Board::named("frame-card");
        assert_eq!(
            frame.middle.map(|middle| middle.area),
            Some(Area::between((32., 32.), (64., 64.)))
        );
        assert_eq!(Board::named("folder").middle, None);
    }

    #[test]
    fn a_drawing_is_seen_once_it_is_there() {
        let shown = |name: &str, dark: Option<Scene>| {
            let mut style = Style::default();
            style.dark.scene = dark;
            show(&mut style, name);
            (style.scene.scene, style.light.scene, style.dark.scene)
        };
        let own = Some(Scene::Own);
        assert_eq!(shown("scene", None), (Scene::Own, None, None));
        // One mode has a scene for itself, which would go before it.
        assert_eq!(shown("scene", Some(Scene::Sea)), (Scene::Own, None, own));
        assert_eq!(shown("scene-dark", None), (Scene::None, None, own));
        assert_eq!(
            shown("scene-light", Some(Scene::Sea)),
            (Scene::None, own, Some(Scene::Sea))
        );
        let mut style = Style::default();
        for name in ["pattern", "head", Drawings::buttons()[0], "folder", "moon"] {
            show(&mut style, name);
        }
        assert_eq!(
            (style.texture.pattern, style.head.cover, style.buttons),
            (Pattern::Own, HeadCover::Scene, Buttons::Own)
        );
    }

    #[test]
    fn what_is_drawn_for_a_part_of_the_window_is_seen_there() {
        let shown = |name: &str, said: serde_json::Value| {
            let mut style: Style = serde_json::from_value(said).expect("a style");
            show(&mut style, name);
            serde_json::to_value(&style).expect("a text")
        };
        assert_eq!(shown("frame-selected", json!({})), json!({ "marks": "frame" }));
        assert_eq!(
            shown("frame-selected-dark", json!({ "marks": "line" })),
            json!({ "marks": "line", "dark": { "marks": "frame" } })
        );
        // What a mode has for itself would go before it.
        assert_eq!(
            shown("frame-selected", json!({ "light": { "marks": "solid" } })),
            json!({ "marks": "frame", "light": { "marks": "frame" } })
        );
        assert_eq!(
            shown("frame-selected-light", json!({ "marks": "frame" })),
            json!({ "marks": "frame" })
        );
        assert_eq!(shown("frame-card", json!({})), json!({ "tiles": "card" }));
        assert_eq!(shown("frame-bar", json!({ "barShape": "flat" })), json!({}));
        assert_eq!(
            shown("frame-bar", json!({ "barShape": "strip" })),
            json!({ "barShape": "strip" })
        );
        assert_eq!(shown("frame-field-dark", json!({ "address": "plain" })), json!({}));
        assert_eq!(
            shown("frame-field", json!({ "address": "pill" })),
            json!({ "address": "pill" })
        );
        assert_eq!(
            shown("frame-card-dark", json!({ "tiles": "shelf" })),
            json!({ "tiles": "shelf", "dark": { "tiles": "card" } })
        );
        assert_eq!(
            shown("frame-card", json!({ "sheet": "islands" })),
            json!({ "sheet": "islands" })
        );
        assert_eq!(shown("frame-head", json!({})), json!({}));
        assert_eq!(
            shown("head-dark", json!({ "headCover": "wash" })),
            json!({ "headCover": "wash", "dark": { "headCover": "scene" } })
        );
    }

    #[test]
    fn what_is_drawn_is_written_and_taken_apart_again() {
        let mut board = Board::sized(48., 48.);
        assert_eq!((board.is_empty(), board.drawing()), (true, Ok(None)));
        board.put(oval((4., 4.), (44., 40.), Dye::OWN));
        let mut line = Shape::new(vec![smooth(&[(8., 8.), (20., 30.), (40., 12.)], 0.2).expect("a line")]);
        line.line = Some(Paint {
            dye: Dye::of(Role::Second),
            much: Percent::new(60),
        });
        line.thick = 2.5;
        board.put(line);
        board.mark = Some(board.usual_mark());
        board.put(oval((1., 1.), (9., 9.), Dye::Is(Color([1, 2, 3]))));
        let drawing = board.drawing().expect("it is written").expect("it shows something");
        assert_eq!((drawing.sides(), drawing.colors()), ((48, 48), vec![Color([1, 2, 3])]));
        let again = drawing.apart();
        assert_eq!(
            (again.shapes.len(), again.under.as_ref(), again.view),
            (3, None, board.view)
        );
        let mark = again.mark.expect("it has one");
        assert_eq!((mark.area, mark.over), (Area::between((12., 12.), (36., 36.)), 3));
        assert!(
            board
                .shapes
                .iter()
                .zip(&again.shapes)
                .all(|(one, other)| one.looks_like(other))
        );
        // What was written once stays as it is.
        assert_eq!(again.drawing().expect("it is written").as_ref(), Some(&drawing));
    }

    #[test]
    fn every_place_of_a_shape_is_written_and_no_two_cut_a_hole_in_each_other() {
        let mut board = Board::sized(100., 100.);
        let drawn = Figure::Box(Percent::NONE)
            .drawn_out((20., 20.), (60., 40.), false)
            .expect("a box");
        let mut shape = Shape::new(vec![drawn]);
        shape.places = Symmetry::Mirror.places(board.view, 2, &shape.places[0], 0.);
        shape.fill = Some(Dye::of(Role::Accent).into());
        board.put(shape);
        let drawing = board.drawing().expect("it is written").expect("it shows something");
        let again = drawing.apart();
        assert_eq!(
            again.shapes.iter().map(|shape| shape.places.len()).collect::<Vec<_>>(),
            [2]
        );
        assert!(again.shapes[0].is_at((50., 30.), 0.));
        assert_eq!(
            (
                drawing.text().matches("<path").count(),
                drawing.text().matches("<g").count()
            ),
            (2, 1)
        );
    }

    #[test]
    fn what_cant_be_taken_apart_stays_under_what_is_drawn_on_it() {
        let drawing = Drawing::read(
            r##"<svg viewBox="0 0 100 50" fill="none" stroke="#123456"><path d="M0 0h9v9"/><rect width="50" height="50"
            fill="url(#g)"/><defs><linearGradient id="g"><stop stop-color="#fff"/><stop offset="1" stop-color="@accent"/>
            </linearGradient></defs></svg>"##,
        )
        .expect("a drawing");
        let mut board = drawing.apart();
        assert_eq!((board.shapes.len(), board.under.is_some()), (0, true));
        assert_eq!(board.drawing().expect("it is written").as_ref(), Some(&drawing));
        board.put(oval((60., 10.), (90., 40.), Dye::of(Role::Pink)));
        let on = board.drawing().expect("it is written").expect("it shows something");
        assert_eq!(on.colors(), drawing.colors());
        let again = on.apart();
        assert_eq!((again.shapes.len(), again.shapes[0].line), (1, None));
        assert_eq!(again.drawing().expect("it is written"), Some(on));
        // A color of it can be given to the theme, whether it is in a shape or not.
        let dyed = board.dyed(Color([0x12, 0x34, 0x56]), Dye::of(Role::Text));
        let dyed = dyed.drawing().expect("it is written").expect("it shows something");
        assert!(dyed.text().contains("@text") && !dyed.colors().contains(&Color([0x12, 0x34, 0x56])));
    }

    #[test]
    fn shapes_are_found_moved_sized_turned_and_put_before_each_other() {
        let mut board = Board::sized(100., 100.);
        let first = board.put(oval((0., 0.), (40., 40.), Dye::OWN));
        let second = board.put(oval((20., 20.), (60., 60.), Dye::DARK));
        assert_eq!(
            (
                board.at((30., 30.), 0.),
                board.at((5., 20.), 0.),
                board.at((90., 90.), 1.)
            ),
            (Some(second), Some(first), None)
        );
        board.mark = Some(Mark {
            over: 1,
            ..board.usual_mark()
        });
        assert_eq!(
            (
                board.bring(second, true),
                board.bring(second, false),
                board.bring(first, false)
            ),
            (1, 0, 0)
        );
        assert_eq!(board.at((30., 30.), 0.), Some(1));
        let taken = board.take(0).expect("it is there");
        assert_eq!(
            (taken.fill, board.mark.map(|mark| mark.over), board.take(5)),
            (Some(Dye::DARK.into()), Some(0), None)
        );
        // A shape goes over the sign that has shapes over it, and under the one that is over them all.
        board.put(taken.clone());
        assert_eq!(board.mark.map(|mark| mark.over), Some(0));
        board.mark = Some(board.usual_mark());
        board.put(taken.clone());
        assert_eq!(board.mark.map(|mark| mark.over), Some(3));

        let near = |area: Option<Area>, wanted: Area| {
            let area = area.expect("it is somewhere");
            let (one, other) = (
                [area.left, area.top, area.wide, area.high],
                [wanted.left, wanted.top, wanted.wide, wanted.high],
            );
            assert!(
                one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.05),
                "{one:?} {other:?}"
            );
        };
        near(taken.moved((5., -5.)).area(), Area::between((25., 15.), (65., 55.)));
        near(
            taken.sized(Area::between((0., 0.), (10., 80.))).area(),
            Area::between((0., 0.), (10., 80.)),
        );
        let long = taken.sized(Area::between((10., 40.), (90., 60.)));
        near(long.turned(90.).area(), Area::between((40., 10.), (60., 90.)));
        near(long.mirrored().area(), Area::between((10., 40.), (90., 60.)));
    }
}
