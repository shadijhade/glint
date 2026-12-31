//! What a maker of drawings is, and how large the drawings are.

use super::noise::within;
use super::svg::{Point, Stop, drawing, graded, tag};
use crate::making::chance::Dice;
use crate::making::js;
use crate::making::record::Record;
use crate::says;

/// What a drawing is for: behind the window, a tile that is laid all over it, or behind the folder's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Use {
    /// Behind the window.
    Scene,
    /// A tile that is laid all over the window.
    Pattern,
    /// Behind the folder's name.
    Head,
}

impl Use {
    /// As a theme and Glint name it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Pattern => "pattern",
            Self::Head => "head",
        }
    }

    /// The use by this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        [Self::Scene, Self::Pattern, Self::Head]
            .into_iter()
            .find(|one| one.name() == name)
    }
}

/// Something about a drawing that can be more or less.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slider {
    /// What its value is called among those of a drawing.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// The least that it can be.
    pub least: f64,
    /// The most that it can be.
    pub most: f64,
    /// What it is unless somebody says otherwise.
    pub usual: f64,
    /// How far one value is from the next.
    pub step: f64,
}

/// What a drawing is made with. The same gives the same drawing.
#[derive(Clone, Debug)]
pub struct How {
    /// What the drawing is for.
    pub what: Use,
    /// What its chance begins with.
    pub seed: f64,
    /// The value of each slider, by its name.
    pub values: Record<f64>,
}

impl How {
    /// The value of the slider called `id`.
    #[must_use]
    pub fn value(&self, id: &str) -> f64 {
        self.values.get(id).copied().unwrap_or(f64::NAN)
    }
}

/// Makes one kind of drawing, as an SVG in the colors of whatever theme it is in.
#[derive(Clone, Copy, Debug)]
pub struct Maker {
    /// What a theme and an agent call it.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// What it draws, in English.
    pub detail: &'static str,
    /// What its drawings can be for.
    pub uses: &'static [Use],
    /// What can be more or less about its drawings.
    pub sliders: &'static [Slider],
    /// Draws with values that are all there, each on a step between its ends: [`Maker::draw`] sees to that.
    pub drawn: fn(&How) -> String,
}

impl Maker {
    /// The drawing for `what`, from `seed` and these `values`. What isn't said of a slider is as usual, and what is
    /// beyond its ends is at the end.
    #[must_use]
    pub fn draw(&self, what: Use, seed: f64, values: &Record<f64>) -> String {
        let value_of = |slider: &Slider| {
            let value = values.get(slider.id).copied().unwrap_or(slider.usual);
            let steps = js::round((within(value, slider.least, slider.most) - slider.least) / slider.step);
            slider.least + steps * slider.step
        };
        let values = self
            .sliders
            .iter()
            .map(|slider| (slider.id, value_of(slider)))
            .collect();
        (self.drawn)(&How { what, seed, values })
    }
}

/// How wide and how high something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// How wide.
    pub wide: f64,
    /// How high.
    pub high: f64,
}

/// How large a scene is. It stands at the foot of the window, and is cut at its sides or its top.
pub const SCENE: Size = Size {
    wide: 1600.0,
    high: 1000.0,
};

/// How large a head is, and where it begins to show something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    /// Before this there is nothing, as that would be behind the folder's name.
    pub from: f64,
    /// How wide.
    pub wide: f64,
    /// How high.
    pub high: f64,
}

/// How large a head is. Its end is always seen, and how much is seen before it depends on how wide the window is.
/// Before `from` there is nothing, as that would be behind the folder's name.
pub const HEAD: Head = Head {
    from: 1000.0,
    wide: 2000.0,
    high: 100.0,
};

/// `parts` behind the head, softly gone toward the folder's name, and all of them there at its end.
#[must_use]
pub fn behind_name<Part: AsRef<str>>(defs: &str, parts: &[Part]) -> String {
    let fade = Fade {
        from: [HEAD.from, 0.0],
        to: [1700.0, 0.0],
        halfway: 0.2,
    };
    fading(
        Size {
            wide: HEAD.wide,
            high: HEAD.high,
        },
        &fade,
        defs,
        parts,
    )
}

/// `parts` behind the window, softly gone toward its upper left, and all of them there at its lower right.
#[must_use]
pub fn behind_window<Part: AsRef<str>>(defs: &str, parts: &[Part]) -> String {
    fading(
        SCENE,
        &Fade {
            from: [250.0, 0.0],
            to: [1150.0, 900.0],
            halfway: 0.5,
        },
        defs,
        parts,
    )
}

/// `parts` as a tile, with so much of their colors. It is under all words: the more it covers, the weaker it has to be.
/// The color of the text is that of the pattern.
#[must_use]
pub fn tiled<Part: AsRef<str>>(wide: f64, high: f64, much: f64, defs: &str, parts: &[Part]) -> String {
    let all = [
        if defs.is_empty() {
            String::new()
        } else {
            tag("defs", &[], defs)
        },
        tag("g", &says!["opacity": much], &joined(parts)),
    ];
    drawing(wide, high, &all).replace("'@text", "'@color")
}

/// Where nothing of a drawing is there and where all of it is, and how much of it halfway between them.
struct Fade {
    from: Point,
    to: Point,
    halfway: f64,
}

fn fading<Part: AsRef<str>>(Size { wide, high }: Size, fade: &Fade, defs: &str, parts: &[Part]) -> String {
    let stops: [Stop; 3] = [
        (0.0, "#ffffff", Some(0.0)),
        (0.5, "#ffffff", Some(fade.halfway)),
        (1.0, "#ffffff", None),
    ];
    let all = tag("rect", &says!["width": wide, "height": high, "fill": "url(#gone)"], "");
    let light = format!("{}{all}", graded("gone", &stops, Some((fade.from, fade.to))));
    let says = says!["id": "fade", "maskUnits": "userSpaceOnUse", "x": 0.0, "y": 0.0, "width": wide, "height": high];
    let mask = tag("mask", &says, &light);
    let all = [
        tag("defs", &[], &format!("{defs}{mask}")),
        tag("g", &says!["mask": "url(#fade)"], &joined(parts)),
    ];
    drawing(wide, high, &all)
}

fn joined<Part: AsRef<str>>(parts: &[Part]) -> String {
    parts.iter().map(AsRef::as_ref).collect()
}

/// Where something is in a tile that reaches so far from its middle: there, and beyond each edge that it goes over.
#[must_use]
pub fn repeated(x: f64, y: f64, reach: f64, wide: f64, high: f64) -> Vec<Point> {
    let over = |place: f64, side: f64| {
        [0.0, -side, side]
            .map(|by| place + by)
            .into_iter()
            .filter(move |at| *at > -reach && *at < side + reach)
    };
    over(x, wide).flat_map(|x| over(y, high).map(move |y| [x, y])).collect()
}

/// The place in a list of what is thrown, by how `often` each of it comes: one with 8 comes twice as often as one
/// with 4. The first where there is none.
pub fn often_of(throws: &mut Dice, often: &[f64]) -> usize {
    let mut left = throws.next() * often.iter().sum::<f64>();
    let last = often.len().saturating_sub(1);
    often
        .iter()
        .enumerate()
        .position(|(at, often)| {
            left -= often;
            left < 0.0 || at == last
        })
        .unwrap_or(0)
}

/// What a slider is made of: its name, its words, and its least, its most and its usual value.
#[must_use]
pub const fn slider(id: &'static str, label: &'static str, least: f64, most: f64, usual: f64) -> Slider {
    slider_by(id, label, least, most, usual, 1.0)
}

/// A slider whose values are so far from each other.
#[must_use]
pub const fn slider_by(id: &'static str, label: &'static str, least: f64, most: f64, usual: f64, step: f64) -> Slider {
    Slider {
        id,
        label,
        least,
        most,
        usual,
        step,
    }
}
