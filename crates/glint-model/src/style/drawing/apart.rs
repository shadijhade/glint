//! A drawing taken apart into its shapes, to go on with it by hand, and how much of it each of its colors is.

use super::Drawing;
use super::kinds::Kind;
use super::links::{Stay, inside, settle};
use super::measure::put;
use super::numbers::share;
use super::outline::loops;
use super::paint::Flat;
use super::parts::{self, Coat, Part};
use super::place::{Matrix, View};
use super::shape::{Area, Dye, Ends, Loop, Paint, Shape, room_in};
use super::writer;
use crate::num::{nearest_f64, saturating_u8};
use crate::style::Color;
use crate::wallpaper::Percent;

/// A drawing in its shapes, to go on with by hand ([`crate::style::craft::pad`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// What it shows.
    pub view: Area,
    /// What is behind the shapes and stays as it is: all that no [`Shape`] can be, such as what is painted in a gradient,
    /// and what is behind that.
    pub under: Option<Drawing>,
    /// Its shapes, from the back to the front.
    pub shapes: Vec<Shape>,
    /// Where the sign of a folder or of a kind of files goes.
    pub mark: Option<Mark>,
    /// What of a frame is its middle.
    pub middle: Option<Middle>,
}

/// Where the sign of a folder or of a kind of files goes in a drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// The box that it is in.
    pub area: Area,
    /// What it is drawn in, where the drawing says so.
    pub paint: Option<Paint>,
    /// How many of the shapes it is in front of.
    pub over: usize,
}

/// What of a frame is its middle: what is round it keeps its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Middle {
    /// The box that it is.
    pub area: Area,
    /// Whether the sides are repeated, and not drawn out.
    pub tiles: bool,
}

/// A paint that a part has, by itself or from what it is in.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coated {
    /// Its color. `None` for no paint.
    dye: Option<Dye>,
    /// How much of it there is.
    share: f64,
}

/// How a part looks, with what it has from those it is in.
#[derive(Debug, Clone, Copy)]
struct Look<'a> {
    matrix: Matrix,
    fill: Coated,
    line: Coated,
    thick: f64,
    cap: &'a str,
    join: &'a str,
    rule: &'a str,
    edges: &'a str,
}

/// `share` in hundredths.
fn percent(share: f64) -> Percent {
    Percent::new(saturating_u8((share * 100.).round()))
}

impl Coated {
    /// It on a part that says `coat` itself.
    fn under(self, coat: &Coat) -> Self {
        let dye = match coat.flat {
            Some(Flat::Nothing) => None,
            Some(Flat::Fixed(color, _)) => Some(Dye::Is(color)),
            Some(Flat::Named(named)) => Some(Dye::Named(named)),
            None => self.dye,
        };
        Self {
            dye,
            share: coat.share.unwrap_or(self.share),
        }
    }

    /// The paint that it is.
    fn paint(self) -> Option<Paint> {
        let much = percent(self.share);
        self.dye.map(|dye| Paint { dye, much })
    }
}

impl<'a> Look<'a> {
    /// The one that everything begins with.
    const FIRST: Self = Self {
        matrix: Matrix::STILL,
        fill: Coated {
            dye: Some(Dye::Is(Color::BLACK)),
            share: 1.,
        },
        line: Coated { dye: None, share: 1. },
        thick: 1.,
        cap: "butt",
        join: "miter",
        rule: "nonzero",
        edges: "auto",
    };

    /// It on `part`, which is in what it is the look of. `None` where the part has something that no shape has.
    fn on(self, part: &'a Part, view: View) -> Option<Self> {
        let is_cut = part.clip.to.is_some() || part.mask.to.is_some();
        let is_graded = part.fill.gradient.to.is_some() || part.stroke.gradient.to.is_some();
        let is_dashed = !matches!(part.said("stroke-dasharray"), "" | "none");
        if is_cut || is_graded || is_dashed || !matches!(part.said("stroke-miterlimit"), "" | "4") {
            return None;
        }
        let said = |name: &str, above: &'a str| match part.said(name) {
            "" => above,
            said => said,
        };
        Some(Self {
            matrix: self.matrix.after(part.matrix()),
            fill: self.fill.under(&part.fill),
            line: self.line.under(&part.stroke),
            thick: part.long("stroke-width", view.diagonal()).unwrap_or(self.thick),
            cap: said("stroke-linecap", self.cap),
            join: said("stroke-linejoin", self.join),
            rule: said("fill-rule", self.rule),
            edges: said("shape-rendering", self.edges),
        })
    }

    /// The shape that `part` is, which looks like this. `None` where it is one that no [`Shape`] can be.
    fn shape(self, part: &Part, view: View) -> Option<Shape> {
        let fill = self.fill.paint().filter(|_| part.kind != Kind::Line);
        let line = self.line.paint();
        let is_faint = |paint: Option<Paint>| paint.is_some_and(|paint| paint.much.is_none());
        if is_faint(fill) || is_faint(line) {
            return None;
        }
        let mut shape = Shape {
            fill,
            line,
            has_holes: self.rule == "evenodd",
            is_crisp: self.edges == "crispEdges",
            ..Shape::new(outline(part, view))
        };
        if line.is_some() {
            // A line that is drawn out to one side more than to the other is thicker there.
            shape.thick = self.thick * self.matrix.scale()?;
            shape.ends = match (self.cap, self.join) {
                ("round", "round") => Ends::Round,
                ("butt", "miter") => Ends::Flat,
                _ => return None,
            };
        }
        if self.matrix != Matrix::STILL {
            for one in shape.places.iter_mut().flatten() {
                *one = one.brought(&|spot| self.matrix.bring(spot));
            }
        }
        Some(shape)
    }
}

/// The lines of a shape, each loop by itself.
fn outline(part: &Part, view: View) -> Vec<Loop> {
    let across = |name: &str| part.long(name, view.size.0);
    let down = |name: &str| part.long(name, view.size.1);
    let round = across("rx")
        .or_else(|| down("ry"))
        .zip(down("ry").or_else(|| across("rx")));
    match (part.kind, round) {
        (Kind::Rect, Some(round)) if round.0 > 0. && round.1 > 0. => {
            let long = |said: Option<f64>| said.unwrap_or_default();
            let area = Area {
                left: long(across("x")),
                top: long(down("y")),
                wide: long(across("width")),
                high: long(down("height")),
            };
            vec![area.outline(round)]
        }
        _ => loops(part.steps(view)),
    }
}

/// The parts of a drawing, to be gone through.
struct Parts<'a> {
    all: &'a [Part],
    inside: &'a [Vec<usize>],
    view: View,
}

impl<'a> Parts<'a> {
    /// The shapes that part `index` is, in what looks like `look`. `None` where any of it is something else.
    fn shapes(&self, index: usize, look: Look<'a>) -> Option<Vec<Shape>> {
        let part = &self.all[index];
        let look = look.on(part, self.view)?;
        let mut shapes = match part.kind {
            Kind::Group => {
                let each = self.inside[index].iter().map(|child| self.shapes(*child, look));
                each.collect::<Option<Vec<_>>>()?.concat()
            }
            kind if kind.is_shape() => vec![look.shape(part, self.view)?],
            _ => return None,
        };
        if let Some(faded) = share(part.said("opacity")).filter(|faded| *faded < 1.) {
            // What lets something through as a whole isn't what each paint in it lets through.
            let [shape] = &mut *shapes else {
                return None;
            };
            let (Shape {
                fill: Some(paint),
                line: None,
                ..
            }
            | Shape {
                fill: None,
                line: Some(paint),
                ..
            }) = shape
            else {
                return None;
            };
            paint.much = percent(f64::from(paint.much.get()) / 100. * faded);
        }
        let says = part.fill.flat.is_some() || part.stroke.flat.is_some();
        if part.kind == Kind::Group && says && shapes.is_sorted_by(Shape::looks_like) {
            // It is one shape in several places.
            let places = shapes.iter().flat_map(|shape| shape.places.iter().cloned()).collect();
            shapes.truncate(1);
            if let Some(shape) = shapes.first_mut() {
                shape.places = places;
            }
        }
        Some(shapes)
    }

    /// The box that part `index` says it is, where nothing turns it.
    fn area(&self, index: usize) -> Option<Area> {
        let part = &self.all[index];
        let (wide, high) = self.view.size;
        let long = |name: &str, whole: f64| part.long(name, whole).unwrap_or_default();
        part.said("transform").is_empty().then(|| Area {
            left: long("x", wide),
            top: long("y", high),
            wide: long("width", wide),
            high: long("height", high),
        })
    }
}

/// What `view` is, as a box.
fn area_of(view: View) -> Area {
    Area {
        left: view.corner.0,
        top: view.corner.1,
        wide: view.size.0,
        high: view.size.1,
    }
}

impl Drawing {
    /// It taken apart into its shapes. What can't be taken apart is behind them as a whole.
    #[must_use]
    pub fn apart(&self) -> Board {
        self.taken_apart().unwrap_or_else(|| {
            let (wide, high) = self.sides;
            let view = parts::read(&self.text).map(|(view, _)| view);
            Board {
                view: area_of(view.unwrap_or_else(|_| View::sized(wide.into(), high.into()))),
                under: Some(self.clone()),
                shapes: Vec::new(),
                mark: None,
                middle: None,
            }
        })
    }

    /// [`Self::apart`], or `None` where nothing in it can be taken off.
    fn taken_apart(&self) -> Option<Board> {
        let (view, mut all) = parts::read(&self.text).ok()?;
        let mut stay = settle(&mut all, view).ok()?;
        let inside = inside(&all);
        let parts = Parts {
            all: &all,
            inside: &inside,
            view,
        };
        let outermost = all.first().filter(|part| part.said("opacity").is_empty())?;
        let look = Look::FIRST.on(outermost, view)?;
        let tops = inside.first()?;
        let mut apart = Board {
            view: area_of(view),
            under: None,
            shapes: Vec::new(),
            mark: None,
            middle: None,
        };
        // How many of the outermost parts stay as they are.
        let mut behind = 0;
        for (nth, top) in tops.iter().enumerate() {
            let part = &all[*top];
            let taken = match part.kind {
                // Nothing of it is drawn where it is.
                Kind::Defs => continue,
                Kind::Mark if part.said("opacity").is_empty() => parts.area(*top).map(|area| {
                    let paint = Coated { dye: None, share: 1. }.under(&part.fill).paint();
                    let over = apart.shapes.len();
                    apart.mark = Some(Mark { area, paint, over });
                }),
                Kind::Slice => parts.area(*top).map(|area| {
                    let tiles = part.said("data-repeat") == "tile";
                    apart.middle = Some(Middle { area, tiles });
                }),
                _ => parts.shapes(*top, look).map(|shapes| apart.shapes.extend(shapes)),
            };
            if taken.is_none() {
                behind = nth + 1;
                apart.shapes.clear();
                (apart.mark, apart.middle) = (None, None);
            }
        }
        if behind > 0 {
            for index in 1..all.len() {
                let is_taken = tops.iter().skip(behind).any(|top| *top == index) && all[index].kind != Kind::Defs;
                let is_in_one = all[index].within.is_some_and(|within| stay[within] == Stay::Gone);
                if is_taken || is_in_one {
                    stay[index] = Stay::Gone;
                }
            }
            let mut left = all.iter().zip(&stay).filter(|(_, stay)| **stay != Stay::Gone);
            let lost = |part: &Part| {
                part.links()
                    .iter()
                    .any(|link| link.to.is_some_and(|to| stay[to] == Stay::Gone))
            };
            if left.any(|(part, _)| lost(part)) {
                return None;
            }
            apart.under = Some(Self::read(&writer::text(&all, &stay, view)).ok()?);
        }
        Some(apart)
    }

    /// The colors in it that stay what they are, each with how much of the drawing is painted in it: 1 is as much as all
    /// of it. The one that there is most of is the first. What is painted over counts too.
    #[must_use]
    pub fn shares(&self) -> Vec<(Color, f64)> {
        let mut shares: Vec<(Color, f64)> = self.colors.iter().map(|color| (*color, 0.)).collect();
        let read = parts::read(&self.text).ok();
        if let Some((view, mut all)) = read
            && settle(&mut all, view).is_ok()
        {
            let inside = inside(&all);
            let mut painted = Painted {
                parts: Parts {
                    all: &all,
                    inside: &inside,
                    view,
                },
                shares: &mut shares,
            };
            let look = Worn {
                matrix: Matrix::STILL,
                fill: Of::One(Color::BLACK),
                line: Of::Nothing,
                thick: 1.,
            };
            painted.add(0, look);
        }
        shares.sort_by(|(_, one), (_, other)| other.total_cmp(one));
        shares
    }
}

/// What a part is painted in, as far as colors go that stay what they are.
#[derive(Debug, Clone, Copy)]
enum Of {
    /// None of those.
    Nothing,
    /// This one.
    One(Color),
    /// Those of the gradient that is this part.
    Gradient(usize),
}

/// How a part is painted.
#[derive(Debug, Clone, Copy)]
struct Worn {
    matrix: Matrix,
    fill: Of,
    line: Of,
    thick: f64,
}

/// How much each color paints of a drawing.
struct Painted<'a> {
    parts: Parts<'a>,
    shares: &'a mut Vec<(Color, f64)>,
}

impl Of {
    /// What a part has that says `coat`, in one that has this.
    fn under(self, coat: &Coat) -> Self {
        match (coat.gradient.to, coat.flat) {
            (Some(gradient), _) => Self::Gradient(gradient),
            (None, Some(Flat::Fixed(color, _))) => Self::One(color),
            (None, Some(_)) => Self::Nothing,
            (None, None) => self,
        }
    }
}

impl Painted<'_> {
    /// Adds what part `index` paints, which is in one that is `worn` so.
    fn add(&mut self, index: usize, worn: Worn) {
        let (all, view) = (self.parts.all, self.parts.view);
        let part = &all[index];
        let worn = Worn {
            matrix: worn.matrix.after(part.matrix()),
            fill: worn.fill.under(&part.fill),
            line: worn.line.under(&part.stroke),
            thick: part.long("stroke-width", view.diagonal()).unwrap_or(worn.thick),
        };
        if let Some(to) = part.again() {
            let matrix = worn.matrix.after(put(part, &all[to], view));
            self.add(to, Worn { matrix, ..worn });
        }
        if part.kind.is_shape() {
            self.paint(part, worn);
        }
        let inside = self.parts.inside;
        for child in inside[index].iter().filter(|child| all[**child].kind.is_drawn()) {
            self.add(*child, worn);
        }
    }

    /// Adds what the shape `part` paints.
    fn paint(&mut self, part: &Part, worn: Worn) {
        let view = area_of(self.parts.view);
        let outline = outline(part, self.parts.view);
        let loops = outline
            .iter()
            .map(|one| one.brought(&|spot| worn.matrix.bring(spot)).spots());
        let loops: Vec<Vec<_>> = loops.collect();
        let Some(round) = Area::round(loops.iter().flatten().copied()) else {
            return;
        };
        // How much of a box is in the drawing.
        let seen = |area: Area| {
            let kept = |from: f64, to: f64, first: f64, last: f64| {
                let long = to - from;
                if long < 1e-9 {
                    // A line that goes straight up or across has no room in the box round it, and is seen for all that.
                    return if from >= first && from <= last { 1. } else { 0. };
                }
                ((to.min(last) - from.max(first)) / long).clamp(0., 1.)
            };
            let ((right, bottom), (end, foot)) = (area.far(), view.far());
            kept(area.left, right, view.left, end) * kept(area.top, bottom, view.top, foot)
        };
        let whole = view.wide * view.high / seen(round);
        let room = loops.iter().map(|spots| room_in(spots)).sum::<f64>().abs();
        let long = |spots: &Vec<(f64, f64)>| -> f64 {
            let next = spots.iter().skip(1);
            spots
                .iter()
                .zip(next)
                .map(|(from, to)| (to.0 - from.0).hypot(to.1 - from.1))
                .sum()
        };
        let line = loops.iter().map(long).sum::<f64>() * worn.thick * worn.matrix.stretch();
        if whole.is_finite() {
            self.share(worn.fill, room / whole);
            self.share(worn.line, line / whole);
        }
    }

    /// Adds so much of what something is painted in.
    fn share(&mut self, of: Of, much: f64) {
        match of {
            Of::Nothing => {}
            Of::One(color) => {
                if let Some((_, share)) = self.shares.iter_mut().find(|(known, _)| *known == color) {
                    *share += much;
                }
            }
            Of::Gradient(mut gradient) => {
                let all = self.parts.all;
                // One without colors of its own has those of the one that it goes on from. There is no circle in that.
                while self.parts.inside[gradient].is_empty()
                    && let Some(from) = all[gradient].href.to
                {
                    gradient = from;
                }
                let stops = &self.parts.inside[gradient];
                let colors: Vec<Color> = stops.iter().filter_map(|stop| all[*stop].fill.color()).collect();
                let count = nearest_f64(stops.len().max(1));
                for color in colors {
                    self.share(Of::One(color), much / count);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Role;
    use crate::style::drawing::Way;

    fn read(inside: &str) -> Drawing {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50">{inside}</svg>"#);
        Drawing::read(&svg).expect(inside)
    }

    fn near(one: (f64, f64), other: (f64, f64), far: f64) -> bool {
        (one.0 - other.0).abs() < far && (one.1 - other.1).abs() < far
    }

    /// The text that `drawing` has once it was taken apart and put together again.
    fn again(drawing: &Drawing) -> String {
        let Board { view, shapes, .. } = drawing.apart();
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}">"#,
            view.left, view.top, view.wide, view.high
        );
        for shape in &shapes {
            shape.write(&mut svg, 1000.);
        }
        svg.push_str("</svg>");
        Drawing::read(&svg).expect("it is a drawing").text().to_string()
    }

    #[test]
    fn shapes_are_taken_apart_with_what_they_are_painted_in() {
        let apart = read(
            r##"<rect x="10" y="10" width="20" height="10" fill="#f00"/>
            <g fill="none" stroke="@accent" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M0 0h5v5z" stroke-opacity=".5"/><circle cx="50" cy="25" r="5" fill="@color"/></g>"##,
        )
        .apart();
        assert_eq!((apart.under, apart.shapes.len()), (None, 3));
        let [red, line, round] = &*apart.shapes else {
            panic!("three")
        };
        assert_eq!(red.area(), Some(Area::between((10., 10.), (30., 20.))));
        assert_eq!((red.fill, red.line), (Some(Dye::Is(Color([255, 0, 0])).into()), None));
        let half = Paint {
            dye: Dye::of(Role::Accent),
            much: Percent::new(50),
        };
        assert_eq!((line.fill, line.line, line.thick), (None, Some(half), 2.));
        assert_eq!((round.fill, round.ends), (Some(Dye::OWN.into()), Ends::Round));
        let around = round.area().expect("it is somewhere");
        for (one, other) in [
            (around.left, 45.),
            (around.top, 20.),
            (around.wide, 10.),
            (around.high, 10.),
        ] {
            assert!((one - other).abs() < 0.01, "{around:?}");
        }
    }

    #[test]
    fn a_shape_is_where_the_transforms_of_all_it_is_in_bring_it() {
        let apart = read(
            r##"<g transform="translate(10 5)"><g transform="scale(2)"><path d="M1 1h3v3z" stroke="#00f" fill="none"
            transform="rotate(90)"/></g></g>"##,
        )
        .apart();
        let [shape] = &*apart.shapes else { panic!("one") };
        let [place] = &*shape.places else {
            panic!("in one place")
        };
        assert!(near(place[0].from, (8., 7.), 1e-3), "{place:?}");
        assert!(near(place[0].ways[0].to(), (8., 13.), 1e-3), "{place:?}");
        assert!((shape.thick - 2.).abs() < 1e-3 && place[0].is_closed);
    }

    #[test]
    fn a_group_that_says_its_paint_is_one_shape_in_a_few_places() {
        let apart =
            read(r#"<g fill="@red"><path d="M0 0h5v5z"/><path d="M9 0h5v5z"/></g><path d="M0 9h5v5z"/>"#).apart();
        let places: Vec<usize> = apart.shapes.iter().map(|shape| shape.places.len()).collect();
        assert_eq!(places, [2, 1]);
        // One in which a part has another paint is a few shapes.
        let apart = read(r#"<g fill="@red"><path d="M0 0h5v5z"/><path d="M9 0h5v5z" fill="@blue"/></g>"#).apart();
        assert_eq!(apart.shapes.len(), 2);
    }

    #[test]
    fn what_no_shape_can_be_stays_behind_the_shapes_with_all_that_is_behind_it() {
        let drawing = read(
            r##"<path d="M0 0h5v5z" fill="#123456"/><rect width="50" height="50" fill="url(#g)"/>
            <path d="M9 9h5v5z" fill="@accent"/><rect id="mark" x="10" y="10" width="20" height="20" fill="@text"/>
            <path d="M20 9h5v5z" fill="@pink"/>
            <defs><linearGradient id="g"><stop stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient></defs>"##,
        );
        let apart = drawing.apart();
        let under = apart.under.expect("the gradient").text().to_string();
        assert!(under.contains("#123456") && under.contains("linearGradient"), "{under}");
        assert!(!under.contains("@accent") && !under.contains("mark"), "{under}");
        assert_eq!(apart.shapes.len(), 2);
        let mark = apart.mark.expect("it has one");
        assert_eq!((mark.area, mark.over), (Area::between((10., 10.), (30., 30.)), 1));
        assert_eq!(mark.paint, Some(Dye::of(Role::Text).into()));
    }

    #[test]
    fn what_is_drawn_again_by_what_stays_isnt_taken_off() {
        let drawing = read(r##"<use href="#a" x="20" opacity=".5"/><path id="a" d="M0 0h5v5z" fill="@accent"/>"##);
        let apart = drawing.apart();
        assert_eq!((apart.under.as_ref(), apart.shapes.len()), (Some(&drawing), 0));
    }

    #[test]
    fn a_frame_says_what_its_middle_is() {
        let apart = read(
            r#"<rect width="100" height="50" fill="@accent"/><rect id="slice" x="20" y="10" width="60" height="30"
            data-repeat="tile"/>"#,
        )
        .apart();
        let middle = apart.middle.expect("it has one");
        assert_eq!(
            (middle.area, middle.tiles),
            (Area::between((20., 10.), (80., 40.)), true)
        );
    }

    #[test]
    fn what_was_taken_apart_and_put_together_is_the_same_drawing() {
        for inside in [
            r#"<path d="M10 10C20 0 30 0 40 10S60 20 70 10L70 40Z" fill="@accent"/>"#,
            r##"<path d="M10 10Q20 0 30 10T50 10" fill="none" stroke="#abcdef" stroke-width="3"/>"##,
            r#"<path d="M10 25a10 10 0 1 1 20 0a10 10 0 1 1-20 0M15 25a5 5 0 1 0 10 0a5 5 0 1 0-10 0" fill="@red"/>"#,
            r#"<rect x="5" y="5" width="40" height="30" rx="6" fill="@folder" fill-opacity=".4"/>"#,
            r#"<path d="M0 0h1v1h-1zM2 0h1v1h-1z" fill="@blue" shape-rendering="crispEdges"/>"#,
        ] {
            let drawing = read(inside);
            let written = Drawing::read(&again(&drawing)).expect("it reads");
            assert_eq!(again(&written), *written.text().to_string(), "{inside}");
            let (one, other) = (drawing.apart().shapes, written.apart().shapes);
            assert_eq!((one.len(), other.len()), (1, 1));
            let (one, other) = (&one[0], &other[0]);
            assert!(one.looks_like(other), "{one:?} {other:?}");
            let spots = |shape: &Shape| shape.places.iter().flatten().flat_map(Loop::spots).collect::<Vec<_>>();
            let is_near = |(from, to): (&(f64, f64), &(f64, f64))| near(*from, *to, 0.01);
            assert!(spots(one).iter().zip(&spots(other)).all(is_near), "{one:?} {other:?}");
        }
    }

    #[test]
    fn a_line_goes_straight_where_nothing_bends_it() {
        let apart = read(r#"<polyline points="0 0 10 0 10 10" fill="none" stroke="@text"/>"#).apart();
        let ways = &apart.shapes[0].places[0][0].ways;
        assert_eq!(*ways, [Way::Straight((10., 0.)), Way::Straight((10., 10.))]);
        assert_eq!(apart.shapes[0].ends, Ends::Flat);
    }

    #[test]
    fn colors_go_by_how_much_of_the_drawing_they_paint() {
        let (red, green, blue) = (Color([255, 0, 0]), Color([0, 255, 0]), Color([0, 0, 255]));
        let drawing = read(
            r##"<path d="M0 0h1v1z" fill="#f00"/><path d="M5 0h1v1z" fill="#f00"/>
            <rect width="50" height="50" fill="#0f0"/><path d="M0 25h100" fill="none" stroke="#00f" stroke-width="10"/>"##,
        );
        let shares = drawing.shares();
        assert_eq!(
            shares.iter().map(|(color, _)| *color).collect::<Vec<_>>(),
            [green, blue, red]
        );
        assert!(
            (shares[0].1 - 0.5).abs() < 1e-6 && (shares[1].1 - 0.2).abs() < 1e-6,
            "{shares:?}"
        );
        // What is outside of it doesn't count, and a gradient is as much of each of its colors.
        let drawing = read(
            r##"<rect x="50" width="100" height="50" fill="#0f0"/><rect width="50" height="50" fill="url(#g)"/>
            <defs><linearGradient id="g"><stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>"##,
        );
        let shares = drawing.shares();
        let of = |color: Color| {
            shares
                .iter()
                .find(|(known, _)| *known == color)
                .map(|(_, share)| *share)
        };
        for (color, share) in [(green, 0.5), (red, 0.25), (blue, 0.25)] {
            assert!((of(color).unwrap_or_default() - share).abs() < 1e-6, "{shares:?}");
        }
    }
}
