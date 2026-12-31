//! Colors of code that are ready to be put on a look: made of its accent, of hues that go together, or as the palettes have
//! them that people know from their editors.

use super::{grounds_of, said, with_code};
use crate::english;
use crate::making::color::{
    Lch, READ, color_of, grounds_in, is_dark as is_dark_color, lch_of, middle, mixed, readable, strongest, turned,
};
use crate::making::famous::{FAMOUS, Famous};
use crate::making::modes::of;
use crate::making::theme::{Seen, Sides, Theme};
use crate::sdk::words::say;
use glint_model::style::{Color, SyntaxColors};

/// What code is made of, in the order that ready colors are said in here: the words of the language, texts, numbers,
/// functions, types, comments, operators, tags, what a tag is given, and macros.
pub(super) const PARTS: usize = 10;

/// How far a color is from another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Way {
    /// The accent, turned so far round the wheel, and so far on its way to the color of the text.
    Accent(f64, f64),
    /// The color of the text, so far on its way to the ground.
    Text(f64),
}

/// Where ready colors come from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum From {
    /// The look's own hues. It says nothing.
    Hues,
    /// The look's accent and its text.
    Look([Way; PARTS]),
    /// Places on the wheel, each with how strong the color is there. The first is how light they are in the dark.
    Wheel(f64, [(f64, f64); PARTS]),
    /// The palette of this name that people know, and which of its colors each has. After the parts come what is added,
    /// changed and removed.
    Known(&'static str),
}

/// Colors of code that are ready to be put on a look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheme {
    /// What it is called: in English, or as people know it everywhere.
    name: &'static str,
    pub(super) from: From,
}

/// Those that aren't of a palette that people know.
const OWN: [Scheme; 10] = [
    Scheme {
        // For translators: colors of code: none of its own. It is written in the red, green and blue that the theme has.
        name: english!("As the rest of the look"),
        from: From::Hues,
    },
    Scheme {
        name: english!("Shades of the accent"),
        from: From::Look([
            Way::Accent(0.0, 0.0),
            Way::Accent(18.0, 0.5),
            Way::Accent(-24.0, 0.3),
            Way::Accent(0.0, 0.72),
            Way::Accent(-14.0, 0.2),
            Way::Text(0.45),
            Way::Text(0.3),
            Way::Accent(0.0, 0.0),
            Way::Accent(18.0, 0.5),
            Way::Accent(-24.0, 0.3),
        ]),
    },
    Scheme {
        // For translators: colors of code: that of the text alone, more or less pale, as in a printed book.
        name: english!("Ink on paper"),
        from: From::Look([
            Way::Text(0.0),
            Way::Text(0.32),
            Way::Text(0.32),
            Way::Text(0.0),
            Way::Text(0.16),
            Way::Text(0.5),
            Way::Text(0.4),
            Way::Text(0.0),
            Way::Text(0.32),
            Way::Text(0.16),
        ]),
    },
    Scheme {
        name: english!("Neon"),
        from: From::Wheel(
            0.8,
            [
                (345.0, 0.3),
                (142.0, 0.3),
                (88.0, 0.3),
                (205.0, 0.3),
                (305.0, 0.3),
                (285.0, 0.05),
                (345.0, 0.14),
                (30.0, 0.3),
                (112.0, 0.3),
                (180.0, 0.3),
            ],
        ),
    },
    Scheme {
        name: english!("Pastel"),
        from: From::Wheel(
            0.85,
            [
                (310.0, 0.07),
                (150.0, 0.07),
                (65.0, 0.07),
                (245.0, 0.07),
                (195.0, 0.06),
                (280.0, 0.02),
                (20.0, 0.05),
                (10.0, 0.08),
                (100.0, 0.07),
                (280.0, 0.08),
            ],
        ),
    },
    Scheme {
        // For translators: colors of code: brown, ochre and olive.
        name: english!("Earth"),
        from: From::Wheel(
            0.77,
            [
                (38.0, 0.13),
                (118.0, 0.1),
                (75.0, 0.13),
                (58.0, 0.09),
                (152.0, 0.07),
                (75.0, 0.02),
                (50.0, 0.05),
                (28.0, 0.14),
                (95.0, 0.1),
                (18.0, 0.12),
            ],
        ),
    },
    Scheme {
        // For translators: colors of code: blue and green as the sea, with corals.
        name: english!("Sea"),
        from: From::Wheel(
            0.8,
            [
                (238.0, 0.13),
                (170.0, 0.12),
                (45.0, 0.12),
                (210.0, 0.11),
                (190.0, 0.09),
                (230.0, 0.03),
                (215.0, 0.05),
                (255.0, 0.13),
                (155.0, 0.11),
                (25.0, 0.14),
            ],
        ),
    },
    Scheme {
        // For translators: colors of code: those of the sky when the sun goes down.
        name: english!("Sunset"),
        from: From::Wheel(
            0.79,
            [
                (8.0, 0.17),
                (82.0, 0.14),
                (55.0, 0.16),
                (335.0, 0.14),
                (300.0, 0.13),
                (320.0, 0.03),
                (25.0, 0.08),
                (38.0, 0.17),
                (95.0, 0.13),
                (350.0, 0.16),
            ],
        ),
    },
    Scheme {
        // For translators: colors of code: greens, with moss, bark and berries.
        name: english!("Forest"),
        from: From::Wheel(
            0.79,
            [
                (148.0, 0.14),
                (108.0, 0.12),
                (62.0, 0.12),
                (168.0, 0.1),
                (90.0, 0.11),
                (140.0, 0.03),
                (130.0, 0.05),
                (22.0, 0.13),
                (122.0, 0.13),
                (78.0, 0.12),
            ],
        ),
    },
    Scheme {
        // For translators: colors of code: pink, blue and yellow, as sweets have them.
        name: english!("Sweets"),
        from: From::Wheel(
            0.82,
            [
                (355.0, 0.15),
                (200.0, 0.11),
                (300.0, 0.13),
                (95.0, 0.14),
                (155.0, 0.13),
                (330.0, 0.03),
                (320.0, 0.07),
                (10.0, 0.16),
                (75.0, 0.13),
                (250.0, 0.13),
            ],
        ),
    },
];

/// Which of its colors each palette that people know has for what: [`PARTS`] of them, and those for what is added, changed
/// and removed, as its makers give them out, or nearly.
pub(super) const GIVEN: [(&str, &str); 12] = [
    (
        "Nord",
        "blue green purple accent teal quiet blue blue teal accent green yellow red",
    ),
    (
        "Dracula",
        "pink yellow purple green teal quiet pink pink green green green orange red",
    ),
    (
        "Catppuccin",
        "purple green orange blue yellow quiet teal blue yellow pink green blue red",
    ),
    (
        "Gruvbox",
        "red green purple teal yellow quiet orange blue yellow teal green blue red",
    ),
    (
        "Tokyo Night",
        "purple green orange blue teal quiet teal red purple teal green blue red",
    ),
    (
        "Solarized",
        "green teal pink blue yellow quiet green blue quiet orange green yellow red",
    ),
    (
        "Rosé Pine",
        "green yellow yellow pink teal quiet quiet teal purple purple teal pink red",
    ),
    (
        "Everforest",
        "red green purple green yellow quiet orange orange green teal green blue red",
    ),
    (
        "One Dark",
        "purple green orange blue yellow quiet teal red orange teal green yellow red",
    ),
    (
        "Kanagawa",
        "purple green pink blue teal quiet yellow blue yellow red green yellow red",
    ),
    (
        "Night Owl",
        "purple yellow orange blue green quiet teal teal green blue green yellow red",
    ),
    (
        "Ayu",
        "orange green purple yellow blue quiet pink blue yellow red green blue red",
    ),
];

/// How light the colors on the wheel are in the light. Each is made as dark as it takes to be read there.
const BY_DAY: f64 = 0.52;

/// How far a comment is from the quiet text of a palette to its ground.
const FAINT: f64 = 0.2;

/// All that are ready: the look's own hues, some to begin with, and those of the palettes that people know.
#[must_use]
pub fn schemes() -> Vec<Scheme> {
    let known = FAMOUS.iter().map(|one| Scheme {
        name: one.name,
        from: From::Known(one.name),
    });
    OWN.into_iter().chain(known).collect()
}

/// Colors in the order of [`PARTS`], with those for what is added, changed and removed.
fn in_order(parts: [Option<String>; PARTS], changes: [Option<String>; 3]) -> SyntaxColors {
    let color = |text: Option<String>| text.and_then(|text| Color::parse(&text));
    let [
        keyword,
        string,
        number,
        function,
        type_name,
        comment,
        operator,
        tag,
        attr,
        macro_name,
    ] = parts.map(color);
    let [diff_add, diff_mod, diff_del] = changes.map(color);
    SyntaxColors {
        keyword,
        string,
        number,
        function,
        type_name,
        comment,
        operator,
        tag,
        attr,
        macro_name,
        diff_add,
        diff_mod,
        diff_del,
    }
}

/// The colors that a palette that people know has for code.
pub(super) fn in_famous(known: &Famous, is_dark: bool) -> SyntaxColors {
    let side = if is_dark { &known.dark } else { &known.light };
    let given = GIVEN.iter().find(|(name, _)| *name == known.name);
    let mut keys = given.map_or("", |(_, keys)| *keys).split(' ');
    let mut next = || Some(of(side, keys.next()?).to_owned());
    let mut parts: [Option<String>; PARTS] = std::array::from_fn(|_| next());
    parts[5] = Some(mixed(of(side, "quiet"), of(side, "sheet"), FAINT));
    in_order(parts, std::array::from_fn(|_| next()))
}

impl Scheme {
    /// What it is called.
    #[must_use]
    pub fn label(&self) -> String {
        match self.from {
            From::Known(name) => name.to_owned(),
            _ => say(self.name),
        }
    }

    /// Its name in English, which it is known by.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        self.name
    }

    /// Its colors for a look whose colors are `seen` that way, each as it can be read where code is.
    #[must_use]
    pub fn colors(&self, seen: &Seen) -> SyntaxColors {
        let ground = middle(of(seen, "preview"));
        let grounds = grounds_in(of(seen, "preview"));
        let is_dark = is_dark_color(&ground);
        let colors = match self.from {
            From::Hues => return SyntaxColors::default(),
            From::Look(ways) => {
                let text = readable(of(seen, "text"), &grounds, READ);
                let accent = readable(&middle(of(seen, "accent")), &grounds, READ);
                let made = ways.map(|way| {
                    Some(match way {
                        Way::Accent(turn, far) => {
                            let Lch { l, c, h } = lch_of(&accent);
                            let h = turned(h + turn);
                            let around = color_of(Lch {
                                l,
                                c: strongest(l, h, c),
                                h,
                            });
                            mixed(&around, &text, far)
                        }
                        Way::Text(far) => mixed(&text, &ground, far),
                    })
                });
                in_order(made, [None, None, None])
            }
            From::Wheel(by_night, places) => {
                let l = if is_dark { by_night } else { BY_DAY };
                let at = |(h, most): (f64, f64)| {
                    Some(color_of(Lch {
                        l,
                        c: strongest(l, h, most),
                        h,
                    }))
                };
                // What is added is green everywhere, and what is gone red.
                let most = places.iter().map(|(_, c)| *c).fold(0.0, f64::max).min(0.17);
                in_order(places.map(at), [(150.0, most), (90.0, most), (25.0, most)].map(at))
            }
            From::Known(name) => {
                let known = FAMOUS.iter().find(|one| one.name == name);
                known.map(|known| in_famous(known, is_dark)).unwrap_or_default()
            }
        };
        colors.readable_on(&grounds_of(seen))
    }

    /// `theme`, whose colors are these on its `sides`, with code in this.
    #[must_use]
    pub fn on(&self, theme: &Theme, sides: &Sides) -> Theme {
        let by_day = with_code(theme, false, &self.colors(sides.of(false)));
        with_code(&by_day, true, &self.colors(sides.of(true)))
    }

    /// Whether code is in this already in `theme`.
    #[must_use]
    pub fn is_on(&self, theme: &Theme, sides: &Sides) -> bool {
        let mut both = [false, true].into_iter();
        both.all(|is_dark| said(theme, is_dark) == self.colors(sides.of(is_dark)))
    }
}
