//! What the shapes of a drawing are painted in: colors as SVG and CSS write them, and the names of the window's own.

use super::numbers::{Scan, degrees_in};
use crate::cut::after_prefix;
use crate::num::saturating_u8;
use crate::style::{Color, Hsv, Role};

/// How far the lighter and the darker of a color are on their way to white and to black.
const SHADE: f64 = 0.35;

/// One of the colors that a drawing has by a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// One of the window's.
    Role(Role),
    /// The color of what the drawing is for: a kind of file or a folder, or the ink of a sticker.
    Own,
    /// That one, lighter.
    Light,
    /// That one, darker.
    Dark,
}

/// A color by its name in a drawing: `@accent`, or `@accent-30` for that much of it on the window's own color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named {
    /// Which one it is.
    source: Source,
    /// How many hundredths of it there are. The rest is the window's color.
    much: u8,
}

impl Named {
    /// The color of what the drawing is for.
    pub(super) const OWN: Self = Self::all_of(Source::Own);
    /// That one, lighter.
    pub(super) const LIGHT: Self = Self::all_of(Source::Light);
    /// That one, darker.
    pub(super) const DARK: Self = Self::all_of(Source::Dark);

    /// The color itself.
    const fn all_of(source: Source) -> Self {
        Self { source, much: 100 }
    }

    /// The one of the window that `role` is.
    pub(super) const fn of(role: Role) -> Self {
        Self::all_of(Source::Role(role))
    }

    /// The color `text` names in any case, which is written without its `@`.
    pub(super) fn read(text: &str) -> Option<Self> {
        let text = text.to_ascii_lowercase();
        let (name, much) = match text.split_once('-') {
            Some((name, much)) if matches!(much.as_bytes(), [b'0'..=b'9'] | [b'0'..=b'9', b'0'..=b'9']) => {
                (name, much.parse().ok().filter(|much| *much > 0)?)
            }
            Some(_) => return None,
            None => (&*text, 100),
        };
        let source = match name {
            "color" => Source::Own,
            "light" => Source::Light,
            "dark" => Source::Dark,
            _ => Source::Role(Role::named(name)?),
        };
        Some(Self { source, much })
    }

    /// It as it is written in a drawing.
    pub(super) fn text(self) -> String {
        let name = match self.source {
            Source::Role(role) => role.slot(),
            Source::Own => "color",
            Source::Light => "light",
            Source::Dark => "dark",
        };
        match self.much {
            100 => format!("@{name}"),
            much => format!("@{name}-{much}"),
        }
    }

    /// The color it is where `own` is that of what the drawing is for, and `of` gives the window's.
    pub(super) fn color(self, own: Color, of: &impl Fn(Role) -> Color) -> Color {
        let color = match self.source {
            Source::Role(role) => of(role),
            Source::Own => own,
            Source::Light => own.toward(Color::WHITE, SHADE),
            Source::Dark => own.toward(Color::BLACK, SHADE),
        };
        match self.much {
            100 => color,
            much => of(Role::Window).toward(color, f64::from(much) / 100.),
        }
    }
}

/// A paint that is the same all over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Flat {
    /// None at all.
    Nothing,
    /// A color that stays what it is, and how much of it there is, from 0 to 1.
    Fixed(Color, f64),
    /// A color by its name.
    Named(Named),
}

impl Flat {
    /// It as it is written. How much of a color there is goes beside it.
    pub(super) fn text(self) -> String {
        match self {
            Self::Nothing => "none".to_owned(),
            Self::Fixed(color, _) => color.hex(),
            Self::Named(named) => named.text(),
        }
    }

    /// How much of it there is.
    pub(super) const fn share(self) -> f64 {
        match self {
            Self::Fixed(_, share) => share,
            Self::Nothing | Self::Named(_) => 1.,
        }
    }

    /// The paint `text` says, which isn't a gradient.
    pub(super) fn read(text: &str) -> Option<Self> {
        let text = without_names(text)?;
        if text.eq_ignore_ascii_case("none") {
            return Some(Self::Nothing);
        }
        if text.eq_ignore_ascii_case("currentcolor") {
            return Some(Self::Named(Named::OWN));
        }
        if let Some(name) = text.strip_prefix('@') {
            return Named::read(name).map(Self::Named);
        }
        // An old way to give a printer's color too, after the one of the screen.
        let text = text.split_once(" icc-color(").map_or(text, |(color, _)| color);
        color(text.trim_end()).map(|(color, share)| Self::Fixed(color, share))
    }
}

/// The paint `text` says for a shape: the id of a gradient, which is empty for one that can't be in this file, and the
/// paint that goes in its place where it isn't there. That one is all there is of a paint without a gradient.
pub(super) fn paint(text: &str) -> Option<(Option<String>, Flat)> {
    let text = without_names(text)?;
    let (id, flat) = match link(text) {
        Some((id, rest)) => (Some(id), Flat::read(rest).unwrap_or(Flat::Nothing)),
        None => (None, Flat::read(text)?),
    };
    // A color that nothing is there of paints nothing.
    let flat = if flat.share() > 0. { flat } else { Flat::Nothing };
    Some((id, flat))
}

/// `text` as it is where nothing has a name: a page can call a value `--ink` and say `var(--ink, black)`, and a drawing
/// alone has only what goes where there is no such name.
fn without_names(text: &str) -> Option<&str> {
    let mut text = text.trim();
    while let Some(named) = after_prefix(text, "var(") {
        text = named.strip_suffix(')')?.split_once(',')?.1.trim();
    }
    Some(text)
}

/// The id that a text starting with `url(#id)` refers to, and what is after it. The id is empty for whatever isn't in
/// this file.
pub(super) fn link(text: &str) -> Option<(String, &str)> {
    let text = after_prefix(text.trim_start(), "url(")?.trim_start();
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''));
    let (place, rest) = match quote {
        Some(quote) => {
            let (place, rest) = text.strip_prefix(quote)?.split_once(quote)?;
            (place, rest.trim_start().strip_prefix(')')?)
        }
        None => text.split_once(')')?,
    };
    Some((place_in_file(place), rest))
}

/// The id of the element of this file that `place` is. Empty for whatever is anywhere else.
pub(super) fn place_in_file(place: &str) -> String {
    place.trim().strip_prefix('#').unwrap_or_default().to_owned()
}

/// The color `text` says, and how much of it there is.
fn color(text: &str) -> Option<(Color, f64)> {
    if let Some(digits) = text.strip_prefix('#') {
        return hex(digits);
    }
    if let Some((name, numbers)) = text.strip_suffix(')').and_then(|text| text.split_once('(')) {
        return function(&name.to_ascii_lowercase(), numbers);
    }
    let name = text.to_ascii_lowercase();
    if name == "transparent" {
        return Some((Color::BLACK, 0.));
    }
    let known = COLORS.binary_search_by_key(&&*name, |(name, _)| name).ok()?;
    let (_, digits) = COLORS.get(known)?;
    Some((Color::parse(digits)?, 1.))
}

/// The color with these digits: `#rgb` or `#rrggbb`, and how much of it there is after them or not.
fn hex(digits: &str) -> Option<(Color, f64)> {
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let (color, share) = match digits.len() {
        4 => digits.split_at_checked(3)?,
        8 => digits.split_at_checked(6)?,
        _ => (digits, ""),
    };
    let share = match (share.len(), u8::from_str_radix(share, 16)) {
        (1, Ok(share)) => f64::from(share) / 15.,
        (2, Ok(share)) => f64::from(share) / 255.,
        _ => 1.,
    };
    Some((Color::parse(color)?, share))
}

/// The color of `rgb(numbers)` or `hsl(numbers)`, and how much of it there is.
fn function(name: &str, numbers: &str) -> Option<(Color, f64)> {
    let mut scan = Scan::new(numbers);
    let mut part = || Some((scan.number()?, scan.unit()));
    let parts = [part()?, part()?, part()?];
    // After a comma, or after a slash.
    let before = scan.pass('/') || !scan.is_over();
    let much = if before {
        match (scan.number()?, scan.unit()) {
            (much, "") => much.clamp(0., 1.),
            (much, "%") => (much / 100.).clamp(0., 1.),
            _ => return None,
        }
    } else {
        1.
    };
    if !scan.is_over() {
        return None;
    }
    let color = match name {
        "rgb" | "rgba" => {
            let [r, g, b] = parts.map(|(number, unit)| match unit {
                "" => Some(number),
                "%" => Some(number / 100. * 255.),
                _ => None,
            });
            Color([r?, g?, b?].map(|channel| saturating_u8(channel.round())))
        }
        "hsl" | "hsla" => {
            let [(hue, unit), full, light] = parts;
            let [full, light] = [full, light].map(|(number, _)| (number / 100.).clamp(0., 1.));
            from_hsl(hue * degrees_in(unit)?, full, light)
        }
        _ => return None,
    };
    Some((color, much))
}

/// The color by its hue in degrees, how full it is and how light it is, both from 0 to 1.
fn from_hsl(hue: f64, full: f64, light: f64) -> Color {
    let value = light + full * light.min(1. - light);
    let saturation = if value > 0. { 2. * (1. - light / value) } else { 0. };
    let hue = hue.rem_euclid(360.);
    Hsv { hue, saturation, value }.color()
}

/// The colors CSS has names for, by the names.
const COLORS: &[(&str, &str)] = &[
    ("aliceblue", "#f0f8ff"),
    ("antiquewhite", "#faebd7"),
    ("aqua", "#00ffff"),
    ("aquamarine", "#7fffd4"),
    ("azure", "#f0ffff"),
    ("beige", "#f5f5dc"),
    ("bisque", "#ffe4c4"),
    ("black", "#000000"),
    ("blanchedalmond", "#ffebcd"),
    ("blue", "#0000ff"),
    ("blueviolet", "#8a2be2"),
    ("brown", "#a52a2a"),
    ("burlywood", "#deb887"),
    ("cadetblue", "#5f9ea0"),
    ("chartreuse", "#7fff00"),
    ("chocolate", "#d2691e"),
    ("coral", "#ff7f50"),
    ("cornflowerblue", "#6495ed"),
    ("cornsilk", "#fff8dc"),
    ("crimson", "#dc143c"),
    ("cyan", "#00ffff"),
    ("darkblue", "#00008b"),
    ("darkcyan", "#008b8b"),
    ("darkgoldenrod", "#b8860b"),
    ("darkgray", "#a9a9a9"),
    ("darkgreen", "#006400"),
    ("darkgrey", "#a9a9a9"),
    ("darkkhaki", "#bdb76b"),
    ("darkmagenta", "#8b008b"),
    ("darkolivegreen", "#556b2f"),
    ("darkorange", "#ff8c00"),
    ("darkorchid", "#9932cc"),
    ("darkred", "#8b0000"),
    ("darksalmon", "#e9967a"),
    ("darkseagreen", "#8fbc8f"),
    ("darkslateblue", "#483d8b"),
    ("darkslategray", "#2f4f4f"),
    ("darkslategrey", "#2f4f4f"),
    ("darkturquoise", "#00ced1"),
    ("darkviolet", "#9400d3"),
    ("deeppink", "#ff1493"),
    ("deepskyblue", "#00bfff"),
    ("dimgray", "#696969"),
    ("dimgrey", "#696969"),
    ("dodgerblue", "#1e90ff"),
    ("firebrick", "#b22222"),
    ("floralwhite", "#fffaf0"),
    ("forestgreen", "#228b22"),
    ("fuchsia", "#ff00ff"),
    ("gainsboro", "#dcdcdc"),
    ("ghostwhite", "#f8f8ff"),
    ("gold", "#ffd700"),
    ("goldenrod", "#daa520"),
    ("gray", "#808080"),
    ("green", "#008000"),
    ("greenyellow", "#adff2f"),
    ("grey", "#808080"),
    ("honeydew", "#f0fff0"),
    ("hotpink", "#ff69b4"),
    ("indianred", "#cd5c5c"),
    ("indigo", "#4b0082"),
    ("ivory", "#fffff0"),
    ("khaki", "#f0e68c"),
    ("lavender", "#e6e6fa"),
    ("lavenderblush", "#fff0f5"),
    ("lawngreen", "#7cfc00"),
    ("lemonchiffon", "#fffacd"),
    ("lightblue", "#add8e6"),
    ("lightcoral", "#f08080"),
    ("lightcyan", "#e0ffff"),
    ("lightgoldenrodyellow", "#fafad2"),
    ("lightgray", "#d3d3d3"),
    ("lightgreen", "#90ee90"),
    ("lightgrey", "#d3d3d3"),
    ("lightpink", "#ffb6c1"),
    ("lightsalmon", "#ffa07a"),
    ("lightseagreen", "#20b2aa"),
    ("lightskyblue", "#87cefa"),
    ("lightslategray", "#778899"),
    ("lightslategrey", "#778899"),
    ("lightsteelblue", "#b0c4de"),
    ("lightyellow", "#ffffe0"),
    ("lime", "#00ff00"),
    ("limegreen", "#32cd32"),
    ("linen", "#faf0e6"),
    ("magenta", "#ff00ff"),
    ("maroon", "#800000"),
    ("mediumaquamarine", "#66cdaa"),
    ("mediumblue", "#0000cd"),
    ("mediumorchid", "#ba55d3"),
    ("mediumpurple", "#9370db"),
    ("mediumseagreen", "#3cb371"),
    ("mediumslateblue", "#7b68ee"),
    ("mediumspringgreen", "#00fa9a"),
    ("mediumturquoise", "#48d1cc"),
    ("mediumvioletred", "#c71585"),
    ("midnightblue", "#191970"),
    ("mintcream", "#f5fffa"),
    ("mistyrose", "#ffe4e1"),
    ("moccasin", "#ffe4b5"),
    ("navajowhite", "#ffdead"),
    ("navy", "#000080"),
    ("oldlace", "#fdf5e6"),
    ("olive", "#808000"),
    ("olivedrab", "#6b8e23"),
    ("orange", "#ffa500"),
    ("orangered", "#ff4500"),
    ("orchid", "#da70d6"),
    ("palegoldenrod", "#eee8aa"),
    ("palegreen", "#98fb98"),
    ("paleturquoise", "#afeeee"),
    ("palevioletred", "#db7093"),
    ("papayawhip", "#ffefd5"),
    ("peachpuff", "#ffdab9"),
    ("peru", "#cd853f"),
    ("pink", "#ffc0cb"),
    ("plum", "#dda0dd"),
    ("powderblue", "#b0e0e6"),
    ("purple", "#800080"),
    ("rebeccapurple", "#663399"),
    ("red", "#ff0000"),
    ("rosybrown", "#bc8f8f"),
    ("royalblue", "#4169e1"),
    ("saddlebrown", "#8b4513"),
    ("salmon", "#fa8072"),
    ("sandybrown", "#f4a460"),
    ("seagreen", "#2e8b57"),
    ("seashell", "#fff5ee"),
    ("sienna", "#a0522d"),
    ("silver", "#c0c0c0"),
    ("skyblue", "#87ceeb"),
    ("slateblue", "#6a5acd"),
    ("slategray", "#708090"),
    ("slategrey", "#708090"),
    ("snow", "#fffafa"),
    ("springgreen", "#00ff7f"),
    ("steelblue", "#4682b4"),
    ("tan", "#d2b48c"),
    ("teal", "#008080"),
    ("thistle", "#d8bfd8"),
    ("tomato", "#ff6347"),
    ("turquoise", "#40e0d0"),
    ("violet", "#ee82ee"),
    ("wheat", "#f5deb3"),
    ("white", "#ffffff"),
    ("whitesmoke", "#f5f5f5"),
    ("yellow", "#ffff00"),
    ("yellowgreen", "#9acd32"),
];
