//! The parts of a drawing: its elements as they are read, each with what is said of it.

use super::DrawingError;
use super::kinds::{Fate, Kind, is_of_paint};
use super::markup::{Markup, Piece};
use super::numbers::{Length, rounded, share, written};
use super::outline::{Step, steps};
use super::paint::{Flat, link, paint, place_in_file};
use super::place::{Matrix, View, fit, origin, transform, turned_round};
use super::sheet::{Declaration, Sheet, declarations, without_comments};
use crate::style::Color;
use std::borrow::Cow;
use std::collections::HashSet;

/// The most elements a drawing has.
const MOST_ELEMENTS: usize = 6000;
/// How deep they can be in each other, the outermost counted too.
const DEEPEST: usize = 40;
/// The most that is said of all of them together. What a sheet says counts once for each element it is said of.
const MOST_SAID: usize = 200_000;
/// How many bytes of a value count for one thing more that is said: a path that a sheet says is read again for each element.
const BYTES_FOR_A_WORD: usize = 16;
/// The name of SVG among the kinds of XML.
pub(super) const SVG: &str = "http://www.w3.org/2000/svg";

/// Something that is said: what it is about, and what it says.
type Said<'a> = (&'a str, &'a str);

/// What a part refers to.
#[derive(Debug, Clone, Default)]
pub(super) struct Link {
    /// The id of it, where something is said. Empty for nothing, and for what isn't in this file.
    pub(super) id: Option<String>,
    /// Which part has that id, once they are all known.
    pub(super) to: Option<usize>,
}

/// What a part is painted in: its fill, its line, or for a stop its color.
#[derive(Debug, Clone, Default)]
pub(super) struct Coat {
    /// The gradient.
    pub(super) gradient: Link,
    /// The paint without a gradient, which goes in the place of one that isn't there too. `None` where the part says no
    /// paint: it has that of what it is in.
    pub(super) flat: Option<Flat>,
    /// How much of the paint there is, from 0 to 1, where the part says so.
    pub(super) share: Option<f64>,
}

/// A part of a drawing.
#[derive(Debug, Clone)]
pub(super) struct Part {
    /// What it is.
    pub(super) kind: Kind,
    /// Which part it is in. `None` for the outermost.
    pub(super) within: Option<usize>,
    /// What it is called in the file.
    pub(super) id: Option<String>,
    /// Its fill, or the color of a stop.
    pub(super) fill: Coat,
    /// Its line.
    pub(super) stroke: Coat,
    /// What a `use` draws, or the gradient that one goes on from.
    pub(super) href: Link,
    /// What it is cut to.
    pub(super) clip: Link,
    /// What says how much of it shows.
    pub(super) mask: Link,
    /// What is said of the point that its transform turns round, where that is one of what it draws itself. It isn't
    /// known before all that is in it is.
    pub(super) around: Option<String>,
    /// All else that is said of it, as it is written.
    plain: Vec<(&'static str, String)>,
}

impl Link {
    /// Takes in what `id` it says, unless something was said that counts more.
    fn say(&mut self, id: Option<String>) {
        if self.id.is_none() {
            self.id = id;
        }
    }
}

impl Coat {
    /// Takes in the paint of a shape, unless one was said that counts more.
    fn paint(&mut self, value: &str) {
        if self.flat.is_none()
            && let Some((gradient, flat)) = paint(value)
        {
            self.gradient.id = gradient;
            self.flat = Some(flat);
        }
    }

    /// Takes in the color of a stop, unless one was said that counts more.
    fn tint(&mut self, value: &str) {
        if self.flat.is_none() {
            self.flat = Flat::read(value).filter(|flat| *flat != Flat::Nothing);
        }
    }

    /// Takes in how much of the paint there is, unless it was said by something that counts more.
    fn fade(&mut self, value: &str) {
        if self.share.is_none() {
            self.share = share(value);
        }
    }

    /// The color it is, where that isn't one with a name.
    pub(super) const fn color(&self) -> Option<Color> {
        match self.flat {
            Some(Flat::Fixed(color, _)) => Some(color),
            _ => None,
        }
    }
}

impl Part {
    /// One that nothing is said of yet.
    fn new(kind: Kind, within: Option<usize>) -> Self {
        Self {
            kind,
            within,
            id: None,
            fill: Coat::default(),
            stroke: Coat::default(),
            href: Link::default(),
            clip: Link::default(),
            mask: Link::default(),
            around: None,
            plain: Vec::new(),
        }
    }

    /// Takes in what `said` says, of which the last counts most.
    fn take(&mut self, said: &[Said]) {
        let paints = self.kind.is_painted();
        let fills = paints || self.kind == Kind::Mark;
        let stops = self.kind == Kind::Stop;
        let refers = self.kind == Kind::Use || self.kind.is_gradient();
        let one_of = |value: &str| match link(value) {
            Some((id, _)) => Some(id),
            None => (value.trim() == "none").then(String::new),
        };
        for (name, value) in said.iter().rev() {
            match *name {
                "fill" if fills => self.fill.paint(value),
                "fill-opacity" if fills => self.fill.fade(value),
                "stroke" if paints => self.stroke.paint(value),
                "stroke-opacity" if paints => self.stroke.fade(value),
                "stop-color" if stops => self.fill.tint(value),
                "stop-opacity" if stops => self.fill.fade(value),
                "clip-path" if paints || self.kind == Kind::Clip => self.clip.say(one_of(value)),
                "mask" if paints => self.mask.say(one_of(value)),
                _ => self.take_plain(name, value),
            }
        }
        if refers {
            // The one with a prefix is the old way to say it, and the prefix is another one in some files.
            let old = || said.iter().rfind(|(name, _)| name.ends_with(":href"));
            let place = said.iter().rfind(|(name, _)| *name == "href").or_else(old);
            self.href.id = place.map(|(_, value)| place_in_file(value));
        }
    }

    /// Takes in what `value` says of `name`, where that is an attribute a part of this kind can have.
    fn take_plain(&mut self, name: &str, value: &str) {
        let known = self.kind.says().find(|(known, _)| known.eq_ignore_ascii_case(name));
        if let Some((name, read)) = known
            && !self.plain.iter().any(|(said, _)| *said == name)
            && let Some(value) = read(value)
        {
            self.plain.push((name, value));
        }
    }

    /// Leaves of what it says only where it is and what its outline is.
    pub(super) fn keep_outline(&mut self) {
        self.fill = Coat::default();
        self.stroke = Coat::default();
        self.mask = Link::default();
        self.plain.retain(|(name, _)| !is_of_paint(name));
    }

    /// What it says of `name`, as it is written. Empty where it says nothing.
    pub(super) fn said(&self, name: &str) -> &str {
        let said = self.plain.iter().find(|(said, _)| *said == name);
        said.map_or("", |(_, value)| value)
    }

    /// Lets it say `value` of `name`. Nothing where that is empty.
    pub(super) fn say(&mut self, name: &'static str, value: String) {
        self.plain.retain(|(said, _)| *said != name);
        self.plain.push((name, value));
    }

    /// Whether it says that one of its `sides` is nothing, which leaves nothing of it to be seen.
    pub(super) fn is_flat(&self, sides: [&str; 2]) -> bool {
        sides.iter().any(|side| self.long(side, 1.) == Some(0.))
    }

    /// How long it says `name` is, where a hundredth of something goes by a `whole` so long.
    pub(super) fn long(&self, name: &str, whole: f64) -> Option<f64> {
        Length::read(self.said(name)).map(|length| length.within(whole))
    }

    /// Where its transform brings each point of it.
    pub(super) fn matrix(&self) -> Matrix {
        Matrix::read(self.said("transform"))
    }

    /// The part that it draws again.
    pub(super) fn again(&self) -> Option<usize> {
        self.href.to.filter(|_| self.kind == Kind::Use)
    }

    /// What it refers to, the gradients that it is painted in last.
    pub(super) fn links(&self) -> [&Link; 5] {
        let Self {
            fill,
            stroke,
            href,
            clip,
            mask,
            ..
        } = self;
        [href, clip, mask, &fill.gradient, &stroke.gradient]
    }

    /// [`Self::links`], to be changed.
    pub(super) fn links_mut(&mut self) -> [&mut Link; 5] {
        let Self {
            fill,
            stroke,
            href,
            clip,
            mask,
            ..
        } = self;
        [href, clip, mask, &mut fill.gradient, &mut stroke.gradient]
    }

    /// Whether it says all that it takes to draw it.
    fn is_whole(&self) -> bool {
        let says = |name| !self.said(name).is_empty();
        match self.kind {
            Kind::Path => says("d"),
            Kind::Rect | Kind::Mark | Kind::Slice => says("width") && says("height"),
            Kind::Circle => says("r"),
            Kind::Ellipse => (says("rx") || says("ry")) && !self.is_flat(["rx", "ry"]),
            Kind::Polyline | Kind::Polygon => says("points"),
            _ => true,
        }
    }

    /// The way along the lines of a shape, in a drawing that shows `view`. The steps of a path are read as they are
    /// asked for: it can have thousands, and who looks for one that bends has it after a few.
    pub(super) fn steps(&self, view: View) -> impl Iterator<Item = Step> {
        let across = |name: &str| self.long(name, view.size.0).unwrap_or_default();
        let down = |name: &str| self.long(name, view.size.1).unwrap_or_default();
        let step = |letter: char, first: f64, second: f64| (letter, [first, second, 0., 0., 0., 0., 0.]);
        let path = (self.kind == Kind::Path).then(|| steps(self.said("d")));
        let other = match self.kind {
            Kind::Polyline => steps(&format!("M{}", self.said("points"))).collect(),
            Kind::Polygon => steps(&format!("M{}z", self.said("points"))).collect(),
            Kind::Line => vec![step('M', across("x1"), down("y1")), step('L', across("x2"), down("y2"))],
            Kind::Rect => vec![
                step('M', across("x"), down("y")),
                step('h', across("width"), 0.),
                step('v', down("height"), 0.),
                step('h', -across("width"), 0.),
                step('z', 0., 0.),
            ],
            Kind::Circle | Kind::Ellipse => {
                let radius = self.long("r", view.diagonal());
                let wide = radius.or_else(|| self.long("rx", view.size.0));
                let high = radius.or_else(|| self.long("ry", view.size.1));
                let (wide, high) = (wide.or(high).unwrap_or_default(), high.or(wide).unwrap_or_default());
                let half = |way: f64| ('a', [wide, high, 0., 1., 0., way, 0.]);
                vec![
                    step('M', across("cx") - wide, down("cy")),
                    half(2. * wide),
                    half(-2. * wide),
                ]
            }
            _ => Vec::new(),
        };
        path.into_iter().flatten().chain(other)
    }
}

/// An element as the file has it.
#[derive(Debug)]
struct Element<'a> {
    /// Its name. Empty for one that isn't SVG's.
    name: &'a str,
    /// Its attributes.
    attributes: Vec<(&'a str, Cow<'a, str>)>,
    /// Which element it is in.
    within: Option<usize>,
    /// Whether it has an id that none before it has. Of two with the same one, others refer to the first.
    is_first: bool,
}

impl Element<'_> {
    /// What its attribute `name` says.
    fn attribute(&self, name: &str) -> Option<&str> {
        let said = self.attributes.iter().find(|(said, _)| *said == name);
        said.map(|(_, value)| &**value)
    }

    /// All that is said of it, what counts most last: its attributes, then the rules of the sheet, then its own
    /// `style`, and at the end what either of those calls important.
    fn said<'b>(&'b self, sheet: &Sheet<'b>, style: &'b str) -> Vec<Said<'b>> {
        let classes: Vec<&str> = self.attribute("class").unwrap_or_default().split_whitespace().collect();
        let rules = sheet.said_of(self.name, self.attribute("id"), &classes);
        let declared: Vec<Declaration> = rules.chain(declarations(style)).collect();
        let mut said: Vec<Said> = self.attributes.iter().map(|(name, value)| (*name, &**value)).collect();
        for important in [false, true] {
            let counted = declared.iter().filter(|one| one.important == important);
            said.extend(counted.map(|one| (one.name, one.value)));
        }
        said
    }
}

/// The elements of the drawing `svg`, each after the one it is in, and the text of its style sheets.
///
/// # Errors
///
/// [`DrawingError::NotSvg`] when it isn't one, and [`DrawingError::TooBig`] for one of too many elements.
fn elements(svg: &str) -> Result<(Vec<Element<'_>>, String), DrawingError> {
    if svg.contains(|c: char| c.is_ascii_control() && !c.is_ascii_whitespace()) {
        return Err(DrawingError::NotSvg);
    }
    let mut markup = Markup::new(svg);
    let mut elements: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut prefixes: Vec<&str> = Vec::new();
    let mut names: HashSet<String> = HashSet::new();
    let mut sheet = String::new();
    while let Some(piece) = markup.step()? {
        match piece {
            Piece::Open(tag) => {
                if elements.len() == MOST_ELEMENTS || open.len() == DEEPEST {
                    return Err(DrawingError::TooBig);
                }
                if elements.is_empty() {
                    let ours = tag.attributes.iter().filter(|(_, value)| value.trim() == SVG);
                    prefixes = ours.filter_map(|(name, _)| name.strip_prefix("xmlns:")).collect();
                }
                let name = match tag.name.split_once(':') {
                    Some((prefix, name)) if prefixes.contains(&prefix) => name,
                    Some(_) => "",
                    None => tag.name,
                };
                let within = open.last().copied();
                let id = tag.attributes.iter().find(|(name, _)| *name == "id");
                let is_first = id.is_some_and(|(_, id)| names.insert(id.to_string()));
                open.push(elements.len());
                elements.push(Element {
                    name,
                    attributes: tag.attributes,
                    within,
                    is_first,
                });
            }
            Piece::Close => {
                open.pop();
                // What was left open in one sheet doesn't take in the next.
                sheet.push('\n');
            }
            Piece::Words(words) => match open.last().map(|last| &mut elements[*last]) {
                Some(last) if last.name == "style" => sheet.push_str(words),
                // A page that has words on it is as good as text.
                Some(last) if matches!(last.name, "foreignObject" | "div") && !words.trim().is_empty() => {
                    last.name = "text";
                }
                _ => {}
            },
        }
    }
    match elements.first() {
        Some(outermost) if outermost.name == "svg" => Ok((elements, sheet)),
        _ => Err(DrawingError::NotSvg),
    }
}

/// Whether the element at `index` is a page with nothing on it, that only blurs what is behind it. Figma writes one for
/// a shape made of glass, and it goes as any other filter does. One that says more than that could be seen.
fn is_glass(elements: &[Element], index: usize) -> bool {
    const SAYS: [&str; 5] = [
        "backdrop-filter",
        "-webkit-backdrop-filter",
        "clip-path",
        "height",
        "width",
    ];
    let blurs = |element: &Element| {
        let style = element.attribute("style").unwrap_or_default();
        let only_blurs = declarations(style).all(|one| SAYS.contains(&one.name));
        element.name == "div" && style.contains("backdrop-filter") && only_blurs
    };
    let after = elements.iter().skip(index + 1);
    let mut inside = after.take_while(|element| element.within >= Some(index));
    elements[index].name == "foreignObject" && inside.next().is_some_and(blurs) && inside.next().is_none()
}

/// What the drawing `svg` shows, and its parts, each after the one it is in.
///
/// # Errors
///
/// When it isn't an SVG, is too large, has anything to be seen in it but shapes, or is hidden.
pub(super) fn read(svg: &str) -> Result<(View, Vec<Part>), DrawingError> {
    let (elements, sheet) = elements(svg)?;
    let sheet = without_comments(&sheet);
    let sheet = Sheet::read(&sheet)?;
    let mut reader = Reader::default();
    // Which part each element is. `None` for one that is left out.
    let mut places: Vec<Option<usize>> = Vec::with_capacity(elements.len());
    let mut much = 0;
    for (index, element) in elements.iter().enumerate() {
        let within = element.within.map(|within| places[within]);
        if within == Some(None) || is_glass(&elements, index) {
            places.push(None);
            continue;
        }
        let style = without_comments(element.attribute("style").unwrap_or_default());
        let said = element.said(&sheet, &style);
        much += said
            .iter()
            .map(|(_, value)| 1 + value.len() / BYTES_FOR_A_WORD)
            .sum::<usize>();
        if much > MOST_SAID {
            return Err(DrawingError::TooBig);
        }
        places.push(match within.flatten() {
            Some(within) => reader.part(element, &said, within)?,
            None => reader.outermost(&said)?,
        });
    }
    match reader.view {
        Some(view) if !reader.parts.is_empty() => Ok((view, reader.parts)),
        _ => Err(DrawingError::Empty),
    }
}

/// What reads the elements one by one.
#[derive(Debug, Default)]
struct Reader {
    /// The parts read so far.
    parts: Vec<Part>,
    /// What the drawing shows.
    view: Option<View>,
}

impl Reader {
    /// Reads the outermost element. It is told in which part to put what is in it, or `None` when it is hidden.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotSvg`] when it doesn't say how large it is.
    fn outermost(&mut self, said: &[Said]) -> Result<Option<usize>, DrawingError> {
        let mut part = Part::new(Kind::Svg, None);
        part.take(said);
        let mut boxes = said
            .iter()
            .rev()
            .filter(|(name, _)| name.eq_ignore_ascii_case("viewBox"));
        let side = |name: &str| match Length::read(last(said, name)?)? {
            Length::Pixels(side) => Some(rounded(side)).filter(|side| *side > 0.),
            Length::Percent(_) => None,
        };
        let view = boxes
            .find_map(|(_, value)| View::read(value))
            .or_else(|| Some(View::sized(side("width")?, side("height")?)))
            .ok_or(DrawingError::NotSvg)?;
        self.view = Some(view);
        if is_hidden(said) {
            return Ok(None);
        }
        self.parts.push(part);
        // The outermost one turns round its middle. A group in it does so in the same way everywhere.
        let moved = last(said, "transform")
            .and_then(transform)
            .filter(|text| !text.is_empty());
        if let Some(text) = moved
            && let Some(middle) = origin(
                last(said, "transform-origin").unwrap_or("center"),
                view.corner,
                view.size,
            )
            && let Some(text) = turned_round(&text, middle)
        {
            let mut group = Part::new(Kind::Group, Some(0));
            group.say("transform", text);
            self.parts.push(group);
        }
        Ok(Some(self.parts.len() - 1))
    }

    /// Reads an element that is in the part `within`. It is told which part it is, or `None` when it is left out.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotShapes`] when it could be seen and isn't a shape.
    fn part(&mut self, element: &Element, said: &[Said], within: usize) -> Result<Option<usize>, DrawingError> {
        let is_hidden = is_hidden(said);
        let mut around = std::iter::successors(Some(within), |at| self.parts[*at].within);
        let kind = match Fate::of(element.name) {
            Fate::LeftOut => return Ok(None),
            Fate::Kept(Kind::Group | Kind::Svg) if is_hidden => Kind::Hidden,
            Fate::Kept(kind) if !kind.is_drawn() => kind,
            _ if is_hidden => return Ok(None),
            Fate::Kept(kind) => kind,
            Fate::Refused if around.any(|at| self.parts[at].kind == Kind::Hidden) => return Ok(None),
            Fate::Refused => return Err(DrawingError::NotShapes),
        };
        let above = self.parts[within].kind;
        if !above.holds(kind) {
            return Ok(None);
        }
        let id = element.attribute("id");
        // Inkscape writes the name a person gives a shape apart from its id.
        let names = [id, element.attribute("inkscape:label")];
        let is_named = |sought: &str| {
            let mut names = names.iter().flatten();
            names.any(|name| name.trim().eq_ignore_ascii_case(sought))
        };
        let is_mark = kind == Kind::Rect && above != Kind::Clip && is_named("mark");
        // The middle of a frame is told in the drawing's own measure: it counts where nothing moves it.
        let is_slice = kind == Kind::Rect && above == Kind::Svg && is_named("slice");
        let own = match (is_mark, is_slice) {
            (true, _) => Kind::Mark,
            (false, true) => Kind::Slice,
            (false, false) => kind,
        };
        let mut part = Part::new(own, Some(within));
        part.take(said);
        match own {
            Kind::Mark => self.settle_mark(&mut part),
            Kind::Slice => self.settle_lengths(&mut part),
            _ => part.id = id.filter(|_| element.is_first).map(str::to_owned),
        }
        let has_room = kind != Kind::Svg || self.settle_inner(&mut part, said);
        if !has_room || !part.is_whole() {
            return Ok(None);
        }
        if !part.said("transform").is_empty() && part.kind.is_drawn() {
            self.settle_turn(&mut part, said);
        }
        self.parts.push(part);
        Ok(Some(self.parts.len() - 1))
    }

    /// Settles what the rectangle for a sign says: where it is in pixels, and a color where it has one. One that can't
    /// be seen is there to show where the sign goes and says nothing of how.
    fn settle_mark(&self, mark: &mut Part) {
        self.settle_lengths(mark);
        if mark.said("opacity") == "0" {
            mark.say("opacity", String::new());
        }
        let colored = matches!(mark.fill.flat, Some(Flat::Fixed(..) | Flat::Named(_)));
        if !colored || mark.fill.gradient.id.is_some() || mark.fill.share == Some(0.) {
            mark.fill = Coat::default();
        }
    }

    /// Says where a rectangle is in the drawing's own measure, where it says so in hundredths of the drawing.
    fn settle_lengths(&self, part: &mut Part) {
        let (width, height) = self.view.map_or((0., 0.), |view| view.size);
        for (name, whole) in [("x", width), ("y", height), ("width", width), ("height", height)] {
            if let Some(length @ Length::Percent(_)) = Length::read(part.said(name)) {
                part.say(name, written(length.within(whole)));
            }
        }
    }

    /// Makes a drawing in the drawing a group that is where it says. What is past its edges isn't cut off. Whether
    /// there is any room for it.
    fn settle_inner(&self, inner: &mut Part, said: &[Said]) -> bool {
        inner.kind = Kind::Group;
        let size = self.view.map_or((0., 0.), |view| view.size);
        let long = |name: &str, whole: f64| Some(Length::read(last(said, name)?)?.within(whole));
        let corner = (
            long("x", size.0).unwrap_or_default(),
            long("y", size.1).unwrap_or_default(),
        );
        let size = (
            long("width", size.0).filter(|width| *width >= 0.).unwrap_or(size.0),
            long("height", size.1).filter(|height| *height >= 0.).unwrap_or(size.1),
        );
        let shown = last(said, "viewBox").and_then(View::read);
        let shown = shown.unwrap_or_else(|| View::sized(size.0, size.1));
        let fit = last(said, "preserveAspectRatio").and_then(fit).unwrap_or_default();
        let has_room = size.0 > 0. && size.1 > 0.;
        let put = shown.into_box(corner, size, &fit).text().filter(|_| has_room);
        put.map(|text| inner.say("transform", text)).is_some()
    }

    /// Settles what point the transform of a part turns round, which is the start of the plane unless a style says
    /// another.
    fn settle_turn(&self, part: &mut Part, said: &[Said]) {
        const OWN: [&str; 4] = ["fill-box", "stroke-box", "content-box", "border-box"];
        let around = last(said, "transform-origin");
        if last(said, "transform-box").is_some_and(|name| OWN.contains(&name)) {
            part.around = Some(around.unwrap_or("0 0").to_owned());
        } else if let Some(around) = around
            && let Some(view) = self.view
            && let Some(point) = origin(around, (0., 0.), view.size)
            && let Some(text) = turned_round(part.said("transform"), point)
        {
            part.say("transform", text);
        }
    }
}

/// What is said last of `name`, which is what counts most.
fn last<'a>(said: &[Said<'a>], name: &str) -> Option<&'a str> {
    let said = said.iter().rev().find(|(said, _)| *said == name);
    said.map(|(_, value)| value.trim())
}

/// Whether what is said of an element hides it, and with it all that is in it.
fn is_hidden(said: &[Said]) -> bool {
    let is = |name: &str, hidden: &str| last(said, name).is_some_and(|value| value.eq_ignore_ascii_case(hidden));
    is("display", "none") || is("visibility", "hidden") || is("visibility", "collapse")
}
