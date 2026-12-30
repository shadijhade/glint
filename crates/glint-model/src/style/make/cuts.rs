//! What a family cuts for each facet that isn't color: a few options that somebody chose to go together, and how they
//! are put on a theme.

use super::super::{
    Address, Backcloth, Bar, BarAlign, BarEdge, BarFill, BarShape, BarWords, Buttons, Corners, Density, Depth, Drawn,
    Film, Glass, GlassKind, GlassOn, Glow, GlowFrom, GlowShape, Head, HeadAlign, HeadCase, HeadCover, HeadEffect,
    HeadSize, HeadTracking, HeadWeight, Icons, Lines, Marks, Motif, Motion, Names, Pattern, Role, Rounds, Rows, Scene,
    SheetShape, SidebarAt, Sky, Strokes, Style, TabsAt, Texture, ThemeFile, Tiles, Tones, Weather,
};
use super::dice::Dice;
use super::families::Family;
use crate::wallpaper::Percent;

/// The options a family has for one facet, as one thing.
pub(super) trait Cut: Copy + 'static {
    /// What Glint has where a theme says nothing.
    const USUAL: Self;

    /// The ones `family` has, the likeliest first.
    fn all(family: &Family) -> &'static [Self];

    /// Puts it on `theme` and changes nothing else of it.
    fn put_on(self, theme: &mut ThemeFile);

    /// How much of it `theme` has already, from 0 to 1.
    fn likeness(self, theme: &ThemeFile) -> f64;
}

/// A cut that can have a part of another: the two are of one family, so what is in one goes with what is in the other.
pub(super) trait Parted: Cut {
    /// Its parts that can be another's. Each makes the first of two cuts have that part of the second.
    const PARTS: &'static [fn(Self, Self) -> Self];

    /// This, which is a cut of `family`, with a part of another one of them now and then.
    fn crossed(self, family: &Family, dice: &mut Dice) -> Self {
        let other = dice.pick(Self::all(family)).filter(|_| dice.chance(CROSSED));
        let part = dice.pick(Self::PARTS);
        match (other, part) {
            (Some(other), Some(part)) => part(self, *other),
            _ => self,
        }
    }
}

/// How many of a hundred cuts have a part of another.
const CROSSED: u8 = 45;

/// One of the cuts of `family`, the first of them the likeliest, with a part of another now and then.
pub(super) fn cut<C: Parted>(family: &Family, dice: &mut Dice) -> C {
    let own = dice.early(C::all(family)).copied().unwrap_or(C::USUAL);
    own.crossed(family, dice)
}

/// How much of what is `alike` there is, where each counts as much as its number says.
fn share_of(alike: &[(bool, f64)]) -> f64 {
    let all: f64 = alike.iter().map(|(_, counts)| counts).sum();
    let same: f64 = alike.iter().filter(|(same, _)| *same).map(|(_, counts)| counts).sum();
    same / all.max(1.)
}

/// How the window's parts are cut: their corners, their lines, and what lies on what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shapes {
    /// How round corners are.
    pub corners: Corners,
    /// How round some of them are instead.
    pub round: Rounds,
    /// How much air rows have.
    pub density: Density,
    /// How plain lines are.
    pub lines: Lines,
    /// How far what floats stands off the window.
    pub depth: Depth,
    /// What is made of glass.
    pub glass: Glass,
    /// What the files are on.
    pub sheet: SheetShape,
    /// What marks what is selected.
    pub marks: Marks,
    /// How things move.
    pub motion: Motion,
}

/// No corner that is rounder or sharper than the others.
pub(super) const ALL_ALIKE: Rounds = Rounds {
    rows: None,
    tabs: None,
    controls: None,
    panels: None,
    sheet: None,
    bar: None,
};

/// The shapes that these five say, with all else as Glint has it.
pub(super) const fn shapes(corners: Corners, sheet: SheetShape, lines: Lines, depth: Depth, marks: Marks) -> Shapes {
    Shapes {
        corners,
        round: ALL_ALIKE,
        density: Density::Regular,
        lines,
        depth,
        glass: Glass {
            on: GlassOn::None,
            kind: GlassKind::Soft,
            tint: Glass::USUAL,
        },
        sheet,
        marks,
        motion: Motion::Usual,
    }
}

impl Shapes {
    /// These with the parts of the window that `on` says made of this `kind` of glass, with little color of its own.
    pub(super) const fn of_glass(self, on: GlassOn, kind: GlassKind) -> Self {
        let glass = Glass {
            on,
            kind,
            tint: Percent::new(16),
        };
        Self { glass, ..self }
    }
}

impl Cut for Shapes {
    const USUAL: Self = shapes(Corners::Soft, SheetShape::Joined, Lines::Soft, Depth::Soft, Marks::Fill);

    fn all(family: &Family) -> &'static [Self] {
        family.shapes
    }

    fn put_on(self, theme: &mut ThemeFile) {
        let style = &mut theme.style;
        style.corners = self.corners;
        style.round = self.round;
        style.density = self.density;
        style.lines = self.lines;
        style.depth = self.depth;
        style.glass = self.glass;
        style.sheet = self.sheet;
        style.marks = self.marks;
        style.motion = self.motion;
    }

    fn likeness(self, theme: &ThemeFile) -> f64 {
        let style = &theme.style;
        share_of(&[
            (self.corners == style.corners, 2.),
            (self.round == style.round, 1.),
            (self.density == style.density, 0.5),
            (self.lines == style.lines, 1.5),
            (self.depth == style.depth, 1.5),
            (self.glass.on == style.glass.on, 1.),
            (self.sheet == style.sheet, 1.),
            (self.marks == style.marks, 1.),
            (self.motion == style.motion, 0.5),
        ])
    }
}

impl Parted for Shapes {
    const PARTS: &'static [fn(Self, Self) -> Self] = &[
        |own, other| Self {
            corners: other.corners,
            round: other.round,
            ..own
        },
        // Lines and shadows tell things apart together.
        |own, other| Self {
            lines: other.lines,
            depth: other.depth,
            ..own
        },
        |own, other| Self {
            sheet: other.sheet,
            glass: other.glass,
            ..own
        },
        |own, other| Self {
            marks: other.marks,
            motion: other.motion,
            ..own
        },
    ];
}

/// How files are shown: their pictures, their names, and the rows and tiles they are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Files {
    /// How pictures and signs are drawn.
    pub drawn: Drawn,
    /// What rows are.
    pub rows: Rows,
    /// What tiles are.
    pub tiles: Tiles,
    /// Whether every other row has a ground.
    pub stripes: bool,
}

/// The files that these three say, with all else as Glint has it.
pub(super) const fn files(icons: Icons, tones: Tones, strokes: Strokes) -> Files {
    Files {
        drawn: Drawn {
            icons,
            tones,
            names: Names::Plain,
            strokes,
        },
        rows: Rows::Plain,
        tiles: Tiles::Plain,
        stripes: false,
    }
}

impl Files {
    /// These with the names of files in color as `names` says.
    pub(super) const fn named(self, names: Names) -> Self {
        Self {
            drawn: Drawn { names, ..self.drawn },
            ..self
        }
    }

    /// These with files drawn as `icons` says.
    pub(super) const fn drawn_as(self, icons: Icons) -> Self {
        Self {
            drawn: Drawn { icons, ..self.drawn },
            ..self
        }
    }

    /// These in `rows` and `tiles`.
    pub(super) const fn laid(self, rows: Rows, tiles: Tiles) -> Self {
        Self { rows, tiles, ..self }
    }

    /// These with a ground under every other row.
    pub(super) const fn striped(self) -> Self {
        Self { stripes: true, ..self }
    }
}

impl Cut for Files {
    const USUAL: Self = files(Icons::Glint, Tones::Kinds, Strokes::Regular);

    fn all(family: &Family) -> &'static [Self] {
        family.files
    }

    fn put_on(self, theme: &mut ThemeFile) {
        theme.style.drawn = self.drawn;
        theme.style.rows = self.rows;
        theme.style.tiles = self.tiles;
        theme.stripes = self.stripes;
    }

    fn likeness(self, theme: &ThemeFile) -> f64 {
        let (drawn, style) = (theme.style.drawn, &theme.style);
        share_of(&[
            (self.drawn.icons == drawn.icons, 3.),
            (self.drawn.tones == drawn.tones, 1.5),
            (self.drawn.names == drawn.names, 0.5),
            (self.drawn.strokes == drawn.strokes, 1.),
            (self.rows == style.rows, 0.5),
            (self.tiles == style.tiles, 0.5),
            (self.stripes == theme.stripes, 0.5),
        ])
    }
}

impl Parted for Files {
    const PARTS: &'static [fn(Self, Self) -> Self] = &[
        |own, other| {
            let drawn = Drawn {
                tones: other.drawn.tones,
                names: other.drawn.names,
                ..own.drawn
            };
            Self { drawn, ..own }
        },
        |own, other| {
            let drawn = Drawn {
                strokes: other.drawn.strokes,
                ..own.drawn
            };
            Self { drawn, ..own }
        },
        |own, other| Self {
            drawn: own.drawn,
            ..other
        },
    ];
}

/// The top of the window: the head over the files, the address, the tabs and the window's own buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Header {
    /// The head.
    pub head: Head,
    /// The font of the folder's name. Empty for the one everything has.
    pub font: &'static str,
    /// The address field.
    pub address: Address,
    /// The window's own buttons.
    pub buttons: Buttons,
    /// Where the open tabs are.
    pub tabs: TabsAt,
    /// What is in the place of Glint's own mark, thrown from the family's emblems.
    pub emblem: Option<&'static str>,
}

/// The header that these four say, with all else as Glint has it.
pub(super) const fn header(font: &'static str, size: HeadSize, align: HeadAlign, cover: HeadCover) -> Header {
    Header {
        head: Head {
            size,
            align,
            case: HeadCase::Plain,
            weight: HeadWeight::Semibold,
            cover,
            picture: true,
            chips: true,
            band: true,
            tracking: HeadTracking::Normal,
            effect: HeadEffect::None,
        },
        font,
        address: Address::Box,
        buttons: Buttons::Windows,
        tabs: TabsAt::Sidebar,
        emblem: None,
    }
}

impl Header {
    /// This with the folder's name in capitals or in small letters, as `case` says.
    pub(super) const fn cased(self, case: HeadCase) -> Self {
        Self {
            head: Head { case, ..self.head },
            ..self
        }
    }

    /// This with the folder's name in `weight`.
    pub(super) const fn weighed(self, weight: HeadWeight) -> Self {
        Self {
            head: Head { weight, ..self.head },
            ..self
        }
    }

    /// This with `address` for the address field, and the window's own buttons as `buttons` says.
    pub(super) const fn topped(self, address: Address, buttons: Buttons) -> Self {
        Self {
            address,
            buttons,
            ..self
        }
    }

    /// This with the open tabs where `tabs` says.
    pub(super) const fn tabbed(self, tabs: TabsAt) -> Self {
        Self { tabs, ..self }
    }

    /// This with the folder's picture, the chips and the band only where they are asked for.
    pub(super) const fn with(self, picture: bool, chips: bool, band: bool) -> Self {
        Self {
            head: Head {
                picture,
                chips,
                band,
                ..self.head
            },
            ..self
        }
    }
}

impl Cut for Header {
    const USUAL: Self = header("", HeadSize::Regular, HeadAlign::Start, HeadCover::None);

    fn all(family: &Family) -> &'static [Self] {
        family.headers
    }

    fn put_on(self, theme: &mut ThemeFile) {
        self.font.clone_into(&mut theme.head_font);
        let style = &mut theme.style;
        style.head = self.head;
        style.address = self.address;
        style.buttons = self.buttons;
        style.tabs = self.tabs;
        style.emblem = self.emblem.map(|sign| Motif::Sign(sign.into()));
    }

    fn likeness(self, theme: &ThemeFile) -> f64 {
        let (head, style) = (theme.style.head, &theme.style);
        share_of(&[
            (self.font == theme.head_font, 3.),
            (self.head.size == head.size, 1.),
            (self.head.align == head.align, 0.5),
            (self.head.case == head.case, 1.),
            (self.head.weight == head.weight, 0.5),
            (self.head.cover == head.cover, 1.),
            (self.address == style.address, 1.),
            (self.buttons == style.buttons, 0.5),
            (self.tabs == style.tabs, 0.5),
        ])
    }
}

impl Parted for Header {
    const PARTS: &'static [fn(Self, Self) -> Self] = &[
        |own, other| own.topped(other.address, other.buttons),
        |own, other| own.tabbed(other.tabs),
        |own, other| own.with(other.head.picture, other.head.chips, other.head.band),
    ];
}

/// The toolbar, and the side the sidebar is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Toolbar {
    /// The edge of the files it is at.
    pub edge: BarEdge,
    /// Where along that edge.
    pub align: BarAlign,
    /// What its buttons say.
    pub words: BarWords,
    /// What it is drawn as.
    pub shape: BarShape,
    /// What it is filled with.
    pub fill: BarFill,
    /// The side of the sidebar.
    pub sidebar: SidebarAt,
}

/// The toolbar that these three say, with all else as Glint has it.
pub(super) const fn toolbar(edge: BarEdge, shape: BarShape, fill: BarFill) -> Toolbar {
    Toolbar {
        edge,
        align: BarAlign::Center,
        words: BarWords::Auto,
        shape,
        fill,
        sidebar: SidebarAt::Start,
    }
}

impl Toolbar {
    /// This at `align` of its edge, with `words` on its buttons.
    pub(super) const fn placed(self, align: BarAlign, words: BarWords) -> Self {
        Self { align, words, ..self }
    }

    /// This, with the sidebar where reading ends.
    pub(super) const fn turned(self) -> Self {
        Self {
            sidebar: SidebarAt::End,
            ..self
        }
    }
}

impl Cut for Toolbar {
    const USUAL: Self = toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel);

    fn all(family: &Family) -> &'static [Self] {
        family.toolbars
    }

    fn put_on(self, theme: &mut ThemeFile) {
        let style = &mut theme.style;
        style.bar = Bar {
            edge: self.edge,
            align: self.align,
            words: self.words,
            shape: self.shape,
            fill: self.fill,
            // What a person took out of their toolbar stays out.
            hides: style.bar.hides,
        };
        style.sidebar = self.sidebar;
    }

    fn likeness(self, theme: &ThemeFile) -> f64 {
        let (bar, style) = (theme.style.bar, &theme.style);
        share_of(&[
            (self.edge == bar.edge, 1.),
            (self.align == bar.align, 0.5),
            (self.words == bar.words, 0.5),
            (self.shape == bar.shape, 1.),
            (self.fill == bar.fill, 1.),
            (self.sidebar == style.sidebar, 0.5),
        ])
    }
}

impl Parted for Toolbar {
    const PARTS: &'static [fn(Self, Self) -> Self] = &[
        |own, other| own.placed(other.align, other.words),
        |own, other| Self {
            fill: other.fill,
            ..own
        },
        |own, other| Self {
            sidebar: other.sidebar,
            ..own
        },
    ];
}

/// What is behind everything: the light, the pattern, the scene, the weather, and the film over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Scenery {
    /// The light: where it comes from and how strong it is.
    pub light: (GlowShape, u8),
    /// What the light takes its color from.
    pub from: GlowFrom,
    /// How much of all this is seen through the sheet.
    pub through: u8,
    /// The scene and how plain it is.
    pub scene: (Scene, u8),
    /// The pattern and how plain it is.
    pub pattern: (Pattern, u8),
    /// What the pattern is drawn in. The color of text where it says nothing.
    pub thread: Option<Role>,
    /// The weather and how much of it there is.
    pub weather: (Weather, u8),
    /// What lies over it all.
    pub film: Film,
    /// The scene, the pattern and the weather of the light alone.
    pub by_day: Own,
    /// Those of the dark alone.
    pub by_night: Own,
}

/// A scene, a pattern and a weather of one mode alone, each where it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Own {
    /// The scene.
    pub scene: Option<Scene>,
    /// The pattern.
    pub pattern: Option<Pattern>,
    /// The weather.
    pub weather: Option<Weather>,
}

impl Own {
    /// Nothing that the other mode hasn't.
    pub(super) const NOTHING: Self = Self {
        scene: None,
        pattern: None,
        weather: None,
    };

    /// `scene` alone.
    pub(super) const fn scene(scene: Scene) -> Self {
        Self {
            scene: Some(scene),
            ..Self::NOTHING
        }
    }

    /// `weather` alone.
    pub(super) const fn weather(weather: Weather) -> Self {
        Self {
            weather: Some(weather),
            ..Self::NOTHING
        }
    }
}

impl Scenery {
    /// A quiet light in the window's own colors, and nothing else.
    pub(super) const BARE: Self = Self {
        light: (GlowShape::Corner, 45),
        from: GlowFrom::Own,
        through: 50,
        scene: (Scene::None, 70),
        pattern: (Pattern::None, 50),
        thread: None,
        weather: (Weather::None, 50),
        film: Film::None,
        by_day: Own::NOTHING,
        by_night: Own::NOTHING,
    };
}

impl Cut for Scenery {
    const USUAL: Self = Self::BARE;

    fn all(family: &Family) -> &'static [Self] {
        family.sceneries
    }

    fn put_on(self, theme: &mut ThemeFile) {
        let style = &mut theme.style;
        style.glow = Glow {
            from: self.from,
            strength: Percent::new(self.light.1),
            shape: self.light.0,
            through: Percent::new(self.through),
            desktop: Glow::DESKTOP,
        };
        style.scene = Backcloth {
            scene: self.scene.0,
            strength: Percent::new(self.scene.1),
        };
        style.texture = Texture {
            pattern: self.pattern.0,
            strength: Percent::new(self.pattern.1),
        };
        style.sky = Sky {
            weather: self.weather.0,
            strength: Percent::new(self.weather.1),
        };
        style.film = self.film;
        for (dark, own) in [(false, self.by_day), (true, self.by_night)] {
            let palette = style.palette_mut(dark);
            palette.scene = own.scene;
            palette.pattern = own.pattern;
            palette.weather = own.weather;
        }
    }

    fn likeness(self, theme: &ThemeFile) -> f64 {
        let style: &Style = &theme.style;
        let has = |own: Option<Scene>| own.unwrap_or(self.scene.0);
        share_of(&[
            (has(self.by_day.scene) == style.scene_in(false).scene, 1.5),
            (has(self.by_night.scene) == style.scene_in(true).scene, 1.5),
            (self.pattern.0 == style.texture.pattern, 1.5),
            (self.weather.0 == style.sky.weather, 1.),
            (self.light.0 == style.glow.shape, 1.),
            (self.film == style.film, 1.),
        ])
    }
}
