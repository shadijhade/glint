//! The elements a drawing can have, and what can be said of each. What isn't here doesn't get into a drawing.

use super::numbers::{Length, Scan, listed, rounded, share, written};
use super::outline::{corners, path};
use super::place::{View, fit, transform};

/// The most lengths in a row of dashes. Each line in the drawing carries all of them.
const MOST_DASHES_IN_A_ROW: usize = 32;
/// The word for numbers that are measured in the units of the drawing.
const USER_SPACE: &str = "userSpaceOnUse";
/// The word for numbers that are parts of the box round what they are for.
const BOX: &str = "objectBoundingBox";

/// What an element of a drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// All of the drawing.
    Svg,
    /// Some parts of it that go together.
    Group,
    /// Lines of any shape.
    Path,
    /// A rectangle.
    Rect,
    /// A circle.
    Circle,
    /// An ellipse.
    Ellipse,
    /// A straight line.
    Line,
    /// Straight lines, one after another.
    Polyline,
    /// Those with a last one back to where they start.
    Polygon,
    /// What is only drawn where something refers to it.
    Defs,
    /// Some parts that go together and are hidden. Others can refer to them all the same: a layer that is hidden can
    /// hold the gradients of one that isn't.
    Hidden,
    /// A gradient along a line.
    Linear,
    /// A gradient from a point outward.
    Radial,
    /// A color on the way through a gradient.
    Stop,
    /// The outline that something is cut to.
    Clip,
    /// How much of something shows, by how light this is there.
    Mask,
    /// Something to be drawn again and again, in a box of its own.
    Symbol,
    /// Another part of the drawing, drawn here too.
    Use,
    /// A paint that repeats a drawing, which a drawing can't have. It is only known here so that what is painted in it
    /// is found.
    Pattern,
    /// The rectangle that says where the sign of a kind of file goes. It isn't drawn.
    Mark,
    /// The rectangle that says which part of a frame is its middle: what is round it keeps its size while the middle is
    /// drawn out. It isn't drawn.
    Slice,
}

/// What becomes of an element by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    /// It is a part of the drawing.
    Kept(Kind),
    /// It is nothing that shows by itself: it is left out, with all that is in it.
    LeftOut,
    /// It could show, and isn't a shape.
    Refused,
}

impl Fate {
    /// That of an element called `name`, which is empty for one that isn't SVG's.
    pub(super) fn of(name: &str) -> Self {
        match name {
            "" | "title" | "desc" | "metadata" | "style" | "filter" | "marker" | "view" | "cursor" | "font"
            | "font-face" | "color-profile" => Self::LeftOut,
            _ => Kind::named(name).map_or(Self::Refused, Self::Kept),
        }
    }
}

/// How the value of an attribute is read and written anew. `None` is for one that doesn't read, which counts as if it
/// weren't there, and an empty text for one that says only what is so without it.
type Reads = fn(&str) -> Option<String>;

/// Attributes by their names, in the order they are written.
type Table = &'static [(&'static str, Reads)];

/// Where something is put.
const MOVED: Table = &[("transform", transform)];
/// How much of it shows.
const FADED: Table = &[("opacity", opacity)];
/// How the outlines of what cuts something to its shape go together.
const CLIPPING: Table = &[("clip-rule", rule)];
/// How it is painted, which holds for all that is in it. The paints themselves are read apart from this.
const PAINTED: Table = &[
    ("fill-rule", rule),
    ("clip-rule", rule),
    ("stroke-width", thickness),
    ("stroke-linecap", |text| word(text, &["butt", "round", "square"])),
    ("stroke-linejoin", |text| word(text, &["miter", "round", "bevel"])),
    ("stroke-miterlimit", |text| {
        number(text).filter(|number| *number >= 1.).map(written)
    }),
    ("stroke-dasharray", dashes),
    ("stroke-dashoffset", length),
    ("shape-rendering", |text| {
        word(text, &["auto", "crispEdges", "optimizeSpeed", "geometricPrecision"])
    }),
];
/// What a gradient has, of either kind.
const GRADED: Table = &[
    ("gradientUnits", units),
    ("gradientTransform", transform),
    ("spreadMethod", |text| word(text, &["pad", "reflect", "repeat"])),
];

impl Kind {
    /// Every one that a file has a name for.
    const ALL: [Self; 18] = [
        Self::Svg,
        Self::Group,
        Self::Path,
        Self::Rect,
        Self::Circle,
        Self::Ellipse,
        Self::Line,
        Self::Polyline,
        Self::Polygon,
        Self::Defs,
        Self::Linear,
        Self::Radial,
        Self::Stop,
        Self::Clip,
        Self::Mask,
        Self::Symbol,
        Self::Use,
        Self::Pattern,
    ];

    /// Its name in a file.
    pub(super) const fn tag(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Group => "g",
            Self::Path => "path",
            Self::Rect | Self::Mark | Self::Slice => "rect",
            Self::Circle => "circle",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
            Self::Polyline => "polyline",
            Self::Polygon => "polygon",
            Self::Defs | Self::Hidden => "defs",
            Self::Linear => "linearGradient",
            Self::Radial => "radialGradient",
            Self::Stop => "stop",
            Self::Clip => "clipPath",
            Self::Mask => "mask",
            Self::Symbol => "symbol",
            Self::Use => "use",
            Self::Pattern => "pattern",
        }
    }

    /// The one with the name `name`.
    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.tag() == name)
    }

    /// Whether it is a shape.
    pub(super) const fn is_shape(self) -> bool {
        matches!(
            self,
            Self::Path | Self::Rect | Self::Circle | Self::Ellipse | Self::Line | Self::Polyline | Self::Polygon
        )
    }

    /// Whether it is a gradient.
    pub(super) const fn is_gradient(self) -> bool {
        matches!(self, Self::Linear | Self::Radial)
    }

    /// Whether it is drawn where it stands. What isn't is drawn only where something refers to it, if anywhere.
    pub(super) const fn is_drawn(self) -> bool {
        self.is_shape() || matches!(self, Self::Svg | Self::Group | Self::Use | Self::Mark | Self::Slice)
    }

    /// Whether a paint can be said for it, or for all that is in it.
    pub(super) const fn is_painted(self) -> bool {
        self.is_shape() || matches!(self, Self::Svg | Self::Group | Self::Use | Self::Symbol | Self::Mask)
    }

    /// Whether an element that is a `child` counts in it.
    pub(super) const fn holds(self, child: Self) -> bool {
        match self {
            Self::Linear | Self::Radial => matches!(child, Self::Stop),
            Self::Clip => !matches!(child, Self::Svg | Self::Group | Self::Mark | Self::Slice | Self::Stop),
            Self::Svg | Self::Group | Self::Defs | Self::Hidden | Self::Mask | Self::Symbol | Self::Pattern => {
                !matches!(child, Self::Stop)
            }
            _ => false,
        }
    }

    /// What can be said of it but for its paints and what it refers to, in the order that is written.
    pub(super) fn says(self) -> impl Iterator<Item = (&'static str, Reads)> {
        let own: Table = match self {
            Self::Path => &[("d", path)],
            Self::Rect => &[
                ("x", place),
                ("y", place),
                ("width", size),
                ("height", size),
                ("rx", thickness),
                ("ry", thickness),
            ],
            Self::Mark => &[("x", place), ("y", place), ("width", size), ("height", size)],
            Self::Slice => &[
                ("x", place),
                ("y", place),
                ("width", size),
                ("height", size),
                ("data-repeat", |text| {
                    unless(word(text, &["stretch", "tile"]), "stretch")
                }),
            ],
            Self::Use => &[("x", place), ("y", place), ("width", thickness), ("height", thickness)],
            Self::Circle => &[("cx", place), ("cy", place), ("r", size)],
            Self::Ellipse => &[("cx", place), ("cy", place), ("rx", thickness), ("ry", thickness)],
            Self::Line => &[("x1", place), ("y1", place), ("x2", place), ("y2", place)],
            Self::Polyline | Self::Polygon => &[("points", corners)],
            Self::Linear => &[("x1", length), ("y1", length), ("x2", length), ("y2", length)],
            Self::Radial => &[
                ("cx", length),
                ("cy", length),
                ("r", thickness),
                ("fx", length),
                ("fy", length),
                ("fr", thickness),
            ],
            Self::Stop => &[("offset", |text| unless(share(text).map(written), "0"))],
            Self::Clip => &[("clipPathUnits", |text| unless(units(text), USER_SPACE))],
            Self::Mask => &[
                ("x", length),
                ("y", length),
                ("width", thickness),
                ("height", thickness),
                ("maskUnits", |text| unless(units(text), BOX)),
                ("maskContentUnits", |text| unless(units(text), USER_SPACE)),
                ("mask-type", |text| {
                    unless(word(text, &["luminance", "alpha"]), "luminance")
                }),
            ],
            Self::Symbol => &[
                ("viewBox", |text| View::read(text).map(View::text)),
                ("preserveAspectRatio", fit),
                ("width", thickness),
                ("height", thickness),
            ],
            Self::Svg | Self::Group | Self::Defs | Self::Hidden | Self::Pattern => &[],
        };
        let rest: [Table; 3] = match self {
            Self::Clip => [MOVED, CLIPPING, &[]],
            Self::Mark => [MOVED, FADED, &[]],
            Self::Svg | Self::Symbol => [FADED, PAINTED, &[]],
            Self::Mask => [PAINTED, &[], &[]],
            Self::Linear | Self::Radial => [GRADED, &[], &[]],
            Self::Defs | Self::Hidden | Self::Stop | Self::Pattern | Self::Slice => [&[], &[], &[]],
            _ => [MOVED, FADED, PAINTED],
        };
        std::iter::once(own).chain(rest).flatten().copied()
    }
}

/// Whether the attribute `name` says how a part looks that is painted, and nothing of its outline.
pub(super) fn is_of_paint(name: &str) -> bool {
    let is_in = |table: Table| table.iter().any(|(known, _)| *known == name);
    (is_in(FADED) || is_in(PAINTED)) && !is_in(CLIPPING)
}

/// One of `words`, in any case.
fn word(text: &str, words: &[&str]) -> Option<String> {
    let text = text.trim();
    let known = words.iter().find(|word| word.eq_ignore_ascii_case(text));
    known.map(|word| (*word).to_owned())
}

/// Which side of lines that cross is inside.
fn rule(text: &str) -> Option<String> {
    word(text, &["nonzero", "evenodd"])
}

/// What the numbers of something are measured in.
fn units(text: &str) -> Option<String> {
    word(text, &[USER_SPACE, BOX])
}

/// `said`, or nothing where that is what is so without a word.
fn unless(said: Option<String>, usual: &str) -> Option<String> {
    said.map(|said| if said == usual { String::new() } else { said })
}

/// A number and nothing else.
fn number(text: &str) -> Option<f64> {
    let mut scan = Scan::new(text);
    scan.number().filter(|_| scan.is_over())
}

/// A length, to either side.
fn length(text: &str) -> Option<String> {
    Length::read(text).map(Length::text)
}

/// How far something is from the start of the plane, where it is when nothing is said.
fn place(text: &str) -> Option<String> {
    let length = Length::read(text)?;
    let far = rounded(length.within(100.)).abs() > 0.;
    Some(if far { length.text() } else { String::new() })
}

/// A length that can't be less than nothing.
fn thickness(text: &str) -> Option<String> {
    length_from(text, |length| length >= 0.)
}

/// A length that has to be more than nothing for there to be anything.
fn size(text: &str) -> Option<String> {
    length_from(text, |length| length > 0.)
}

/// A length that `fits` once it is rounded.
fn length_from(text: &str, fits: fn(f64) -> bool) -> Option<String> {
    let length = Length::read(text)?;
    fits(rounded(length.within(100.))).then(|| length.text())
}

/// How much of something shows, which is all of it where nothing is said.
fn opacity(text: &str) -> Option<String> {
    unless(share(text).map(written), "1")
}

/// The lengths of the dashes a line is drawn in and of the gaps between them.
fn dashes(text: &str) -> Option<String> {
    if text.trim().eq_ignore_ascii_case("none") {
        return Some("none".to_owned());
    }
    let mut scan = Scan::new(text);
    let mut all = Vec::new();
    while !scan.is_over() {
        let dash = scan.number().filter(|dash| *dash >= 0.)?;
        // Only pixels: a part of a whole would go by how large the window is.
        if !matches!(scan.unit(), "" | "px") || all.len() == MOST_DASHES_IN_A_ROW {
            return None;
        }
        all.push(rounded(dash));
    }
    // Dashes and gaps of no length are a line without gaps.
    let any = all.iter().any(|dash| *dash > 0.);
    Some(if any { listed(&all) } else { "none".to_owned() })
}
