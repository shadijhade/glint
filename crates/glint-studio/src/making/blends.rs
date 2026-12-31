//! Ready ways for a color of a look to go over into others. They are made of the colors that the look has, and what is
//! read on such a ground is read everywhere on it.

use super::along::whole_key;
use super::check::ink_on;
use super::color::{
    Lch, READ, color_of, colors_of, contrast, distance, is_blend, lch_of, light, middle, readable, turned,
};
use super::modes::of;
use super::theme::{SIGNS, Seen, Sides, Theme, palette_of, side_of, with_colors};
use crate::english;
use glint_model::style::{Color, ColorSpace, ColorStop, Fill, Mesh, RadialShape, Stops};
use glint_model::wallpaper::Percent;

/// A color of a look that can go over into others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paint {
    /// What a theme calls it.
    pub of: &'static str,
    /// What the person calls it, in English.
    pub label: &'static str,
    /// Whether nothing is written on it, or only in a color that Glint finds for it.
    pub is_vivid: bool,
}

const fn ground(of: &'static str, label: &'static str) -> Paint {
    Paint {
        of,
        label,
        is_vivid: false,
    }
}

const fn vivid(of: &'static str, label: &'static str) -> Paint {
    Paint {
        of,
        label,
        is_vivid: true,
    }
}

/// All of them, as Glint's own settings call them.
pub const PAINTS: [Paint; 10] = [
    ground("window", english!("Window color")),
    ground("title", english!("Title bar color")),
    ground("sidebar", english!("Sidebar color")),
    ground("sheet", english!("File list color")),
    ground("head", english!("Header color")),
    ground("toolbar", english!("Toolbar color")),
    ground("preview", english!("Preview color")),
    vivid("accent", english!("Highlight color")),
    vivid("selection", english!("Selection color")),
    vivid("glow", english!("The light's own color")),
];

/// The color at a place of a blend: how far it is from the one that the blend is made of, from 0 to 1, and how far round
/// the wheel the color that it goes to is from the accent.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tone(f64, f64);

/// What a blend is made of.
const BASE: Tone = Tone(0.0, 0.0);
/// The accent.
const FULL: Tone = Tone(1.0, 0.0);

/// Tones along a way, each with how far along it is, in percent.
type Along = &'static [(u8, Tone)];

/// How colors go over into each other.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// They don't.
    Plain,
    /// Along a line that goes this way: 180 is down, and 90 to the end of the line.
    Line(u16, Along),
    /// Out of a point, so far across and so far down.
    Out([u8; 2], Along),
    /// Round a point, from there on.
    Round([u8; 2], u16, Along),
    /// Between the points of a grid with rows of three, each moved so far across and down.
    Grid(&'static [(Tone, (i8, i8))]),
}

/// A way that is ready.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blend {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called in English.
    pub label: &'static str,
    way: Way,
}

const fn blend(id: &'static str, label: &'static str, way: Way) -> Blend {
    Blend { id, label, way }
}

/// All of them. The first is one color alone.
pub static BLENDS: [Blend; 12] = [
    blend("plain", english!("One color"), Way::Plain),
    // For translators: a gradient: the color goes over into another one from the top down.
    blend(
        "down",
        english!("From the top down"),
        Way::Line(180, &[(0, BASE), (100, FULL)]),
    ),
    blend(
        "across",
        english!("From side to side"),
        Way::Line(90, &[(0, BASE), (100, Tone(1.0, 30.0))]),
    ),
    blend(
        "corners",
        // For translators: a gradient of three colors, along a slanting line.
        english!("From corner to corner"),
        Way::Line(135, &[(0, Tone(0.8, -45.0)), (50, BASE), (100, Tone(0.9, 45.0))]),
    ),
    blend(
        "band",
        // For translators: a gradient with a bright strip in its middle.
        english!("Bright band"),
        Way::Line(110, &[(0, BASE), (30, BASE), (55, FULL), (80, BASE), (100, BASE)]),
    ),
    blend(
        "sunset",
        english!("Sunset"),
        Way::Line(180, &[(0, BASE), (45, Tone(0.45, -60.0)), (100, Tone(1.0, 50.0))]),
    ),
    blend(
        "halves",
        // For translators: a color that changes to another at a sharp slanting edge.
        english!("Cut in two"),
        Way::Line(
            120,
            &[(0, BASE), (58, BASE), (58, Tone(0.75, 0.0)), (100, Tone(0.75, 0.0))],
        ),
    ),
    blend(
        "above",
        // For translators: a gradient like the light of a lamp over the window.
        english!("Light from above"),
        Way::Out([50, 0], &[(0, FULL), (85, BASE)]),
    ),
    blend(
        "corner",
        // For translators: a gradient like a light in a lower corner of the window.
        english!("Light in a corner"),
        Way::Out([100, 100], &[(0, Tone(1.0, 35.0)), (40, Tone(0.45, -15.0)), (90, BASE)]),
    ),
    blend(
        "fan",
        // For translators: a gradient whose colors go round a point, like the ribs of a fan.
        english!("Like a fan"),
        Way::Round(
            [50, 50],
            0,
            &[(0, BASE), (30, FULL), (52, BASE), (80, Tone(0.8, 60.0)), (100, BASE)],
        ),
    ),
    blend(
        "clouds",
        // For translators: a gradient of soft patches of several colors.
        english!("Clouds of color"),
        Way::Grid(&[
            (BASE, (0, 0)),
            (Tone(0.75, 20.0), (12, 0)),
            (BASE, (0, 0)),
            (Tone(0.9, 55.0), (0, -8)),
            (Tone(0.15, 0.0), (-10, 12)),
            (Tone(0.65, -50.0), (0, 14)),
            (BASE, (0, 0)),
            (FULL, (-14, 0)),
            (Tone(0.2, 30.0), (0, 0)),
        ]),
    ),
    blend(
        "silk",
        english!("Silk"),
        Way::Grid(&[
            (Tone(0.85, -35.0), (0, 0)),
            (BASE, (-22, 0)),
            (Tone(0.6, 20.0), (0, 0)),
            (BASE, (0, 0)),
            (FULL, (22, 0)),
            (BASE, (0, 0)),
        ]),
    ),
];

/// What is on the files in a color of its own beside the text, and how much it has to stand out.
const ON_FILES: [(&str, f64); 3] = [("quiet", READ), ("accent", ACCENT), ("folder", 1.5)];
const ACCENT: f64 = 3.0;
const SIGNS_ON_FILES: f64 = 1.9;
/// Two colors that are as near as this to each other are the same one, for a blend to be known again.
const SAME: f64 = 0.03;

/// How strong the colors are at the most that a ground goes to. Words are read on it.
const STRONG: f64 = 0.15;
/// How far a ground goes to be as light as the accent is, at the most.
const FAR: f64 = 0.4;
/// In so many steps it goes less far, until all is read on it.
const STEPS: u32 = 12;
/// How far round the wheel a color goes that nothing is written on, where a tone doesn't say it.
const TURN: f64 = 38.0;
/// One that is paler than this goes further round the wheel by so many times, and gets stronger by so much on the way:
/// it wouldn't be seen to change otherwise.
const PALE: f64 = 0.09;
const FURTHER: f64 = 1.5;
const STRONGER: f64 = 0.07;

/// Yellow that is darker than this is olive.
const OLIVE: f64 = 0.78;

/// The place on the wheel that is `turn` on from `h` for a color that is so light. It is as far the other way where that
/// would be olive.
fn on_from(h: f64, turn: f64, l: f64) -> f64 {
    let is_olive = |h: f64| l < OLIVE && (70.0..130.0).contains(&h);
    let (one, other) = (turned(h + turn), turned(h - turn));
    if is_olive(one) && !is_olive(other) { other } else { one }
}

/// Whether `ink` is read on all of `grounds` with this `least` contrast: also between two of them, where a blend goes
/// from one that is lighter than the ink to one that is darker.
fn is_read(ink: &str, grounds: &[String], least: f64) -> bool {
    let own = light(ink);
    let lighter = grounds.iter().filter(|ground| light(ground) > own).count();
    let is_one_side = lighter == 0 || lighter == grounds.len();
    is_one_side && grounds.iter().all(|ground| contrast(ink, ground) >= least)
}

/// What the tones of a blend are made of on one side of a look.
struct Mixed<'side> {
    paint: Paint,
    seen: &'side Seen,
    base: Lch,
    accent: Lch,
}

impl<'side> Mixed<'side> {
    fn new(paint: Paint, seen: &'side Seen, base: Color) -> Self {
        Self {
            paint,
            seen,
            base: lch_of(&base.hex()),
            accent: lch_of(&middle(of(seen, "accent"))),
        }
    }

    /// This tone, where a ground goes `far` of the way that it can at the most.
    fn tone(&self, Tone(share, turn): Tone, far: f64) -> String {
        let (base, accent) = (self.base, self.accent);
        if self.paint.is_vivid {
            let turn = if turn.abs() < 1.0 { TURN } else { turn };
            let (further, stronger) = if base.c < PALE { (FURTHER, STRONGER) } else { (1.0, 0.0) };
            return color_of(Lch {
                h: on_from(base.h, share * turn * further, base.l),
                c: base.c + share * stronger,
                ..base
            });
        }
        let share = share * far;
        let between = |from: f64, to: f64| from + (to - from) * share;
        // Rather plain colors stay what they are on the wheel, and strong ones go over to the other's place.
        let strong = accent.c.min(STRONG);
        let l = base.l + (accent.l - base.l) * FAR * share;
        color_of(Lch {
            l,
            c: between(base.c, strong),
            h: if share > 0.0 {
                on_from(accent.h, turn, l)
            } else {
                base.h
            },
        })
    }

    /// Whether what is read on the color that a blend is made of is read on all of `fill` too.
    fn is_read_on(&self) -> impl Fn(&Fill) -> bool + use<'side> {
        let base = color_of(self.base);
        let (seen, is_vivid) = (self.seen, self.paint.is_vivid);
        let ink = of(seen, ink_on(seen, &base));
        let needed = READ.min(contrast(ink, &base));
        // The accent can be the one that Windows has, which stays what it is.
        let accents = if self.paint.of == "sheet" {
            colors_of(of(seen, "accent"))
        } else {
            Vec::new()
        };
        let shown = |color: &String| contrast(color, &base).min(ACCENT) * 0.95;
        let accents: Vec<(String, f64)> = accents
            .into_iter()
            .map(|color| (color.clone(), shown(&color)))
            .collect();
        move |fill| {
            let grounds: Vec<String> = fill.extremes().into_iter().map(Color::hex).collect();
            let mut accents = accents.iter();
            is_vivid
                || (is_read(ink, &grounds, needed) && accents.all(|(color, least)| is_read(color, &grounds, *least)))
        }
    }
}

/// The color that Glint reads as `text`.
fn read(text: &str) -> Color {
    Color::parse(text).unwrap_or(Color::BLACK)
}

impl Blend {
    /// It as it is made of `mixed`, where a ground goes `far` of the way that it can at the most.
    fn made(&self, mixed: &Mixed, far: f64) -> Option<Fill> {
        let color = |tone: Tone| read(&mixed.tone(tone, far));
        let stops = |along: Along| {
            Stops::new(along.iter().map(|(at, tone)| ColorStop {
                color: color(*tone),
                at: Percent::new(*at),
            }))
        };
        let spot = |[across, down]: [u8; 2]| (Percent::new(across), Percent::new(down));
        let space = ColorSpace::Oklab;
        Some(match self.way {
            Way::Plain => return None,
            Way::Line(angle, along) => Fill::linear(stops(along)?, angle, space),
            Way::Out(center, along) => Fill::radial(stops(along)?, spot(center), RadialShape::Ellipse, space),
            Way::Round(center, from, along) => Fill::conic(stops(along)?, spot(center), from, space),
            Way::Grid(points) => {
                let colors: Vec<Color> = points.iter().map(|(tone, _)| color(*tone)).collect();
                let moved: Vec<(i8, i8)> = points.iter().map(|(_, moved)| *moved).collect();
                let rows = if points.len() > 6 { 3 } else { 2 };
                Fill::mesh(Mesh::new(rows, 3, &colors, space)?.moved_by(&moved))
            }
        })
    }

    /// What it makes of the color `base` of a look, on the side whose colors are `seen`. A ground goes as far as all is
    /// still read on it.
    fn fill(&self, paint: Paint, seen: &Seen, base: Color) -> Fill {
        let mixed = Mixed::new(paint, seen, base);
        let mut steps = (0..=STEPS).rev().map(|step| f64::from(step) / f64::from(STEPS));
        let (least, is_read) = (self.made(&mixed, 0.0), mixed.is_read_on());
        let whole = steps.find_map(|far| self.made(&mixed, far).filter(&is_read));
        whole.or(least).unwrap_or_else(|| Fill::plain(base))
    }

    /// Whether `fill` goes the way that this one does, whatever its colors are.
    fn has_the_way_of(&self, fill: Fill, mixed: &Mixed) -> bool {
        let bare = |fill: Fill| fill.map(|_| Color::BLACK);
        self.made(mixed, 0.0).is_some_and(|own| bare(own) == bare(fill))
    }

    /// `theme` with `paint` made so on both sides of it, each of what it has there. `sides` are the colors that are seen.
    #[must_use]
    pub fn on(&self, theme: &Theme, sides: &Sides, paint: Paint) -> Theme {
        [false, true].into_iter().fold(theme.clone(), |theme, is_dark| {
            let Known { base, .. } = known(&theme, sides, is_dark, paint);
            // One that says nothing goes on being what Glint makes of the others.
            if self.way == Way::Plain && !palette_of(&theme, is_dark).has(paint.of) {
                return theme;
            }
            let (seen, fill) = (sides.of(is_dark), self.fill(paint, sides.of(is_dark), base));
            // A paper that is told another color takes its blend along, so that one goes first.
            let bare = with_colors(&theme, is_dark, [(paint.of, None)]);
            let inks = inks_on(&theme, seen, is_dark, paint, base, fill);
            let own = std::iter::once((paint.of, Some(fill.text())));
            with_colors(&bare, is_dark, own.chain(inks))
        })
    }
}

/// The colors of a look that are read on `base` and wouldn't be on all of `fill`, as they are read there too.
fn inks_on(
    theme: &Theme,
    seen: &Seen,
    is_dark: bool,
    paint: Paint,
    base: Color,
    fill: Fill,
) -> Vec<(&'static str, Option<String>)> {
    let own = palette_of(theme, is_dark);
    let has_sidebar = paint.of == "window" && !own.has("sidebar");
    let inks: Vec<(&'static str, f64)> = match paint.of {
        "sheet" => {
            let signs = SIGNS.map(|sign| (sign, SIGNS_ON_FILES));
            ON_FILES.into_iter().chain(signs).collect()
        }
        "sidebar" => vec![("quiet", READ)],
        _ if has_sidebar => vec![("quiet", READ)],
        _ => Vec::new(),
    };
    let base = base.hex();
    let grounds: Vec<String> = fill.extremes().into_iter().map(Color::hex).collect();
    let changed = inks.into_iter().filter_map(|(key, least)| {
        let ink = of(seen, key);
        // The accent can be the one that Windows has, and a blend has no nearest color.
        if ink.is_empty() || is_blend(ink) || (key == "accent" && !own.has(key)) {
            return None;
        }
        if contrast(ink, &base) < least || is_read(ink, &grounds, least) {
            return None;
        }
        Some((key, Some(readable(ink, &grounds, least))))
    });
    changed.collect()
}

/// How far the colors of two blends that go the same way are from each other, if nobody tells them apart.
fn apart(one: Fill, other: Fill) -> Option<f64> {
    let (colors, others) = (one.colors(), other.colors());
    let each = colors.iter().zip(&others);
    let far = each.map(|(one, other)| distance(&one.hex(), &other.hex()));
    Some(far.fold(0.0, f64::max)).filter(|far| *far < SAME)
}

/// What a color of a look is made of on one side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Known {
    /// The color that it would be without going over into others.
    pub base: Color,
    /// The one of [`BLENDS`] that it is, if it is one of them.
    pub blend: Option<&'static Blend>,
}

/// What `paint` is on this side of `theme`, as Glint draws it: with all colors that it goes over into. Its other colors
/// are `seen`.
#[must_use]
pub fn whole_of(theme: &Theme, seen: &Seen, is_dark: bool, paint: Paint) -> Fill {
    let own = side_of(theme, is_dark);
    let names = [whole_key(paint.of), Some(paint.of)];
    let own = names.into_iter().flatten().find_map(|name| own.get(name)?.as_str());
    let shown = || {
        let mut names = names.into_iter().flatten();
        names.find_map(|name| Fill::parse(seen.get(name)?))
    };
    let whole = own.and_then(Fill::parse).or_else(shown);
    whole.unwrap_or_else(|| Fill::plain(Color::BLACK))
}

/// What `paint` is made of on this side of `theme`. `sides` are the colors that are seen.
#[must_use]
pub fn known(theme: &Theme, sides: &Sides, is_dark: bool, paint: Paint) -> Known {
    let seen = sides.of(is_dark);
    let now = whole_of(theme, seen, is_dark, paint);
    let [plain, others @ ..] = &BLENDS;
    if now.is_plain() {
        return Known {
            base: now.first(),
            blend: Some(plain),
        };
    }
    let colors = now.colors();
    let mixed = Mixed::new(paint, seen, now.first());
    let same_way = others.iter().filter(|blend| blend.has_the_way_of(now, &mixed));
    let ready = same_way.flat_map(|blend| {
        colors.iter().filter_map(move |base| {
            let far = apart(blend.fill(paint, seen, *base), now)?;
            let blend = Some(blend);
            Some((far, Known { base: *base, blend }))
        })
    });
    let nearest = ready.min_by(|(one, _), (other, _)| one.total_cmp(other));
    let other = || {
        // Of others it is the color that is the farthest from the accent.
        let accent = middle(of(seen, "accent"));
        let far = |color: &Color| distance(&color.hex(), &accent);
        let farthest = colors.iter().max_by(|one, other| far(one).total_cmp(&far(other)));
        let farthest = farthest.copied().filter(|_| !paint.is_vivid);
        Known {
            base: farthest.unwrap_or_else(|| now.first()),
            blend: None,
        }
    };
    nearest.map_or_else(other, |(_, known)| known)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::check::{pairs, unknown};
    use crate::making::poster::tests::THEMES;
    use crate::making::seen::seen_of;

    fn sides_of(theme: &Theme) -> Sides {
        Sides {
            light: seen_of(theme, false),
            dark: seen_of(theme, true),
        }
    }

    #[test]
    fn each_goes_over_every_color_and_the_next_one_finds_what_it_was_made_of() {
        for theme in THEMES.iter().step_by(29) {
            let sides = sides_of(theme);
            for paint in PAINTS {
                for blend in &BLENDS {
                    let made = blend.on(theme, &sides, paint);
                    assert_eq!(unknown(&made), unknown(theme), "{} {}", paint.of, blend.id);
                    for is_dark in [false, true] {
                        let was = known(theme, &sides, is_dark, paint);
                        let now = known(&made, &sides, is_dark, paint);
                        assert_eq!(now.base, was.base, "{} {}", paint.of, blend.id);
                        assert_eq!(now.blend.map(|one| one.id), Some(blend.id), "{}", paint.of);
                    }
                }
            }
        }
    }

    #[test]
    fn what_was_read_on_a_ground_is_read_on_all_that_it_goes_to() {
        for theme in THEMES.iter().step_by(17) {
            let sides = sides_of(theme);
            for paint in PAINTS.into_iter().filter(|paint| !paint.is_vivid) {
                for blend in &BLENDS {
                    let made = blend.on(theme, &sides, paint);
                    for is_dark in [false, true] {
                        let (was, now) = (sides.of(is_dark), seen_of(&made, is_dark));
                        for (one, other) in pairs(was, "sheet").iter().zip(&pairs(&now, "sheet")) {
                            let much = if one.text == "accent" { 0.94 } else { 0.99 };
                            let is_worse = one.ratio >= one.least && other.ratio < one.least * much;
                            assert!(!is_worse || one.on != paint.of, "{} {}: {other:?}", paint.of, blend.id);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_ground_is_seen_to_change() {
        let theme = crate::making::theme::plain("Mine");
        let sides = sides_of(&theme);
        for paint in PAINTS {
            for blend in BLENDS.iter().skip(1) {
                let made = blend.on(&theme, &sides, paint);
                for is_dark in [false, true] {
                    let colors = whole_of(&made, sides.of(is_dark), is_dark, paint).colors();
                    let far = colors
                        .iter()
                        .flat_map(|one| colors.iter().map(|other| distance(&one.hex(), &other.hex())))
                        .fold(0.0, f64::max);
                    assert!(far > 0.03, "{} {} {is_dark}: {far}", paint.of, blend.id);
                }
            }
        }
    }
}
