//! What words or a picture ask of a theme beside its colors, and how the tables of a family are bent to that: what is
//! wished is taken from the family where it has it, and is put on what it has where it doesn't.

use super::super::{
    Film, GlassKind, GlassOn, Head, HeadCase, HeadSize, Icons, Motif, Pattern, Role, Scene, Spot, StickOn, Sticker,
    Stickers, Weather,
};
use super::cuts::{Cut, Files, Header, Own, Parted, Scenery, Shapes, cut};
use super::dice::Dice;
use super::families::{Family, Kin};
use super::stickers::{Stuck, stuck};
use super::story::{Story, Tints};

/// The fonts that look written by hand. Capitals of them can't be read.
const BY_HAND: [&str; 5] = ["Gabriola", "Segoe Script", "Segoe Print", "Ink Free", "MV Boli"];

/// The families that set a word in type as large as a poster.
const POSTERS: [Kin; 6] = [
    Kin::Brutal,
    Kin::Newsroom,
    Kin::Concrete,
    Kin::Arcade,
    Kin::Vinyl,
    Kin::Paper,
];

/// The families that have nothing on their windows that isn't needed.
const BARE: [Kin; 3] = [Kin::Mono, Kin::Blueprint, Kin::Terminal];

/// What is asked of a theme before its dice are thrown. Nothing, for a surprise.
#[derive(Debug, Clone, Default)]
pub(super) struct Wish {
    /// Whether it is to be dark.
    pub dark: Option<bool>,
    /// The story of its family that it tells.
    pub story: Option<&'static Story>,
    /// The colors it is to have in the place of that story's.
    pub tints: Option<Tints>,
    /// What is painted behind its window.
    pub scene: Option<Scene>,
    /// What falls or rises behind it.
    pub weather: Option<Weather>,
    /// What its window is papered with.
    pub pattern: Option<Pattern>,
    /// What lies over it.
    pub film: Option<Film>,
    /// How it draws files.
    pub icons: Option<Icons>,
    /// The glass that its window is made of.
    pub glass: Option<GlassKind>,
    /// The font of its folder names.
    pub font: Option<&'static str>,
    /// Signs for what is asked, the plainest first.
    pub signs: Vec<&'static str>,
    /// A word short enough to be set as large as a poster.
    pub word: Option<String>,
    /// An emoji that was typed, for the place of Glint's own mark.
    pub emoji: Option<Motif>,
    /// What it is called. A name of its own is found for it, where nothing is said.
    pub name: Option<String>,
    /// What it is found by, before the tags of its family.
    pub tags: Vec<String>,
    /// Whether nothing is painted behind its window and nothing falls there: its colors are what there is to see.
    pub bare: bool,
    /// Whether something is to fall or rise there all the same, whatever it is.
    pub moves: bool,
}

impl Wish {
    /// What is behind a window of `family`: one of its own that has the most of what is wished, and the rest put on it.
    pub(super) fn scenery(&self, family: &Family, dice: &mut Dice) -> Scenery {
        // A scene or a pattern, and never one over the other.
        let is_painted = self.scene.is_some() && (self.pattern.is_none() || dice.chance(65));
        let scene = self.scene.filter(|_| is_painted);
        let pattern = self.pattern.filter(|_| !is_painted);
        let merit = |own: &Scenery| {
            let has = [
                (scene.is_some_and(|scene| own.shows(scene)), 4),
                (self.weather.is_some_and(|weather| own.weather.0 == weather), 2),
                (pattern.is_some_and(|pattern| own.pattern.0 == pattern), 1),
                (self.bare && own.is_bare(), 1),
                (self.moves && own.moves(self.dark), 1),
            ];
            has.iter().filter(|(has, _)| *has).map(|(_, counts)| counts).sum()
        };
        let own = dice.best(family.sceneries, merit).copied().unwrap_or(Scenery::BARE);
        if self.bare {
            return self.moving(own.cleared(), dice);
        }
        let own = match scene {
            Some(scene) if !own.shows(scene) => own.before(scene),
            _ => own,
        };
        let own = match pattern {
            Some(pattern) if own.pattern.0 != pattern => {
                let thread = dice
                    .pick(&[Some(Role::Accent), Some(Role::Second), None])
                    .copied()
                    .flatten();
                own.papered(pattern, thread)
            }
            _ => own,
        };
        let own = match self.weather {
            Some(weather) if own.weather.0 != weather => own.under(weather),
            _ => own,
        };
        let own = self.moving(own, dice);
        match self.film {
            Some(film) if dice.chance(70) => Scenery { film, ..own },
            _ => own,
        }
    }

    /// `scenery` with something that falls or rises in it, where that is wished and nothing does in the mode it is for.
    fn moving(&self, scenery: Scenery, dice: &mut Dice) -> Scenery {
        /// What goes with any window, by day and by night.
        const GENTLE: [Weather; 4] = [Weather::Snow, Weather::Petals, Weather::Leaves, Weather::Bubbles];
        if !self.moves || scenery.moves(self.dark) {
            return scenery;
        }
        dice.pick(&GENTLE).map_or(scenery, |weather| scenery.under(*weather))
    }

    /// How the parts of a window of `family` are cut: one of its own ways, of glass where that is wished.
    pub(super) fn shapes(&self, family: &Family, dice: &mut Dice) -> Shapes {
        let own: Shapes = cut(family, dice);
        let Some(kind) = self.glass else {
            return own;
        };
        let on = if dice.chance(75) { GlassOn::All } else { GlassOn::Panels };
        own.of_glass(on, kind)
    }

    /// How a theme of `family` shows files: one of its own ways, drawn as is wished.
    pub(super) fn files(&self, family: &Family, dice: &mut Dice) -> Files {
        let own = dice
            .best(family.files, |own| usize::from(self.icons == Some(own.drawn.icons)))
            .copied()
            .unwrap_or(Files::USUAL)
            .crossed(family, dice);
        match self.icons {
            Some(icons) => own.drawn_as(icons),
            None => own,
        }
    }

    /// The top of a window of `family`: one of its own, with the font that is wished and a sign of what is.
    pub(super) fn header(&self, family: &Family, dice: &mut Dice) -> Header {
        let is_marked = dice.chance(if self.signs.is_empty() { family.marked } else { 88 });
        let signs = if self.signs.is_empty() {
            family.emblems
        } else {
            &*self.signs
        };
        let emblem = if self.signs.is_empty() {
            dice.pick(signs)
        } else {
            dice.early(signs)
        };
        let own: Header = cut(family, dice);
        let own = match self.font {
            Some(font) if dice.chance(80) => in_font(own, font),
            _ => own,
        };
        Header {
            emblem: emblem.copied().filter(|_| is_marked && !self.bare),
            ..own
        }
    }

    /// What is stuck on a window of `family`. A sign of what is asked or its name in large type, where something is.
    pub(super) fn stickers(&self, family: &Family, dice: &mut Dice) -> Stickers {
        if self.signs.is_empty() || dice.chance(20) {
            if self.bare || !dice.chance(family.stuck) {
                return Stickers::default();
            }
            let own = dice.early(family.stickers).copied().unwrap_or_default();
            return own.iter().filter_map(|one| one.sticker()).collect();
        }
        if let Some(word) = self.word.as_deref().filter(|_| POSTERS.contains(&family.kin))
            && dice.chance(45)
        {
            return [poster(word, dice)].into_iter().collect();
        }
        if BARE.contains(&family.kin) || !dice.chance(55) {
            return Stickers::default();
        }
        let sign = dice.early(&self.signs).copied().unwrap_or_default();
        large(sign, dice).sticker().into_iter().collect()
    }
}

/// `header` with the folder's name in `font`, in letters and a size that suit it.
fn in_font(header: Header, font: &'static str) -> Header {
    let is_by_hand = BY_HAND.contains(&font);
    let own = Header { font, ..header };
    if !is_by_hand {
        return own;
    }
    let head = own.head;
    Header {
        head: Head {
            case: HeadCase::Plain,
            // Letters by hand are small for their size.
            size: if head.size == HeadSize::Small {
                HeadSize::Regular
            } else {
                head.size
            },
            ..head
        },
        ..own
    }
}

/// `sign` as a designer leaves it on a window: large and faint over a corner, or small and plain beside it.
fn large(sign: &'static str, dice: &mut Dice) -> Stuck {
    let ways = [
        stuck(sign, Spot::BottomEnd, (-52, -46), 260)
            .turned(-12)
            .inked(Role::Accent, 20),
        stuck(sign, Spot::BottomEnd, (34, 30), 116)
            .turned(6)
            .inked(Role::Second, 46),
        stuck(sign, Spot::TopEnd, (-34, 74), 190)
            .turned(9)
            .inked(Role::Accent, 18),
        stuck(sign, Spot::BottomStart, (-40, -38), 220)
            .turned(14)
            .inked(Role::Second, 20)
            .on(StickOn::Sidebar),
    ];
    dice.early(&ways).copied().unwrap_or(ways[0])
}

/// `word` as large as on a poster, faint and over the foot of the window.
fn poster(word: &str, dice: &mut Dice) -> Sticker {
    let is_upright = dice.chance(30);
    let own = stuck(
        "asterisk",
        Spot::BottomEnd,
        (-14, if is_upright { 60 } else { -34 }),
        150,
    );
    let own = if is_upright { own.turned(-90) } else { own };
    own.inked(if dice.chance(50) { Role::Accent } else { Role::Second }, 17)
        .showing(Motif::Words(word.into()))
}

impl Scenery {
    /// Whether `scene` is behind both modes.
    fn shows(&self, scene: Scene) -> bool {
        let there = |own: Own| own.scene.unwrap_or(self.scene.0) == scene;
        there(self.by_day) && there(self.by_night)
    }

    /// Whether no scene, no pattern that is a picture and no weather is in it.
    fn is_bare(&self) -> bool {
        let is_even = matches!(
            self.pattern.0,
            Pattern::None | Pattern::Dots | Pattern::Grid | Pattern::Lines | Pattern::Hatch | Pattern::Crosses
        );
        self.shows(Scene::None)
            && is_even
            && self.weather.0 == Weather::None
            && self.by_day.weather.is_none()
            && self.by_night.weather.is_none()
    }

    /// Whether something falls or rises in it, in the `dark` or in the light. In both, where it isn't known which.
    fn moves(&self, dark: Option<bool>) -> bool {
        let falls = |own: Own| own.weather.unwrap_or(self.weather.0) != Weather::None;
        let (by_day, by_night) = (falls(self.by_day), falls(self.by_night));
        dark.map_or(by_day && by_night, |dark| if dark { by_night } else { by_day })
    }

    /// This without all that [`Self::is_bare`] doesn't have, and with more light.
    fn cleared(self) -> Self {
        let pattern = if self.is_bare() {
            self.pattern
        } else {
            Self::BARE.pattern
        };
        Self {
            light: (self.light.0, self.light.1.max(55)),
            from: Self::BARE.from,
            through: self.through,
            pattern,
            thread: self.thread,
            ..Self::BARE
        }
    }

    /// This before `scene`, plain enough to see what it is.
    fn before(self, scene: Scene) -> Self {
        let strength = match scene {
            Scene::Rays | Scene::Shapes | Scene::Ribbons | Scene::Circuit => 62,
            _ => 85,
        };
        Self {
            scene: (scene, strength),
            through: self.through.max(70),
            pattern: Self::BARE.pattern,
            by_day: Own {
                weather: self.by_day.weather,
                ..Own::NOTHING
            },
            by_night: Own {
                weather: self.by_night.weather,
                ..Own::NOTHING
            },
            ..self
        }
    }

    /// This papered with `pattern` in `thread`, and with no scene.
    fn papered(self, pattern: Pattern, thread: Option<Role>) -> Self {
        Self {
            pattern: (pattern, 62),
            thread,
            ..self.before(Scene::None)
        }
    }

    /// This in a gentle `weather`. What is only seen by night isn't there by day.
    fn under(self, weather: Weather) -> Self {
        let strength = match weather {
            Weather::Stars | Weather::Fireflies => 52,
            Weather::Code => 34,
            _ => 42,
        };
        let is_of_the_night = matches!(weather, Weather::Stars | Weather::Fireflies | Weather::Code);
        Self {
            weather: (weather, strength),
            by_day: Own {
                weather: is_of_the_night.then_some(Weather::None),
                ..self.by_day
            },
            by_night: Own {
                weather: None,
                ..self.by_night
            },
            ..self
        }
    }
}
