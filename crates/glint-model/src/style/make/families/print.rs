//! What is printed, drawn or built: paper, a newspaper, blueprints, loud prints, concrete, and one color alone.

use super::super::super::{
    Address, BarAlign, BarEdge, BarFill, BarShape, BarWords, Buttons, Corners, Density, Depth, Film, GlassKind,
    GlassOn, GlowFrom, GlowShape, HeadAlign, HeadCase, HeadCover, HeadSize, HeadWeight, Icons, Lines, Marks, Motion,
    Names, Pattern, Role, Rounds, Rows, Scene, SheetShape, Spot, StickOn, Strokes, TabsAt, Tiles, Tones, Weather,
};
use super::super::cuts::{ALL_ALIKE, Own, Scenery, Shapes, files, header, shapes, toolbar};
use super::super::stickers::stuck;
use super::super::story::{Cloth, Day, Night, Parts, Story, story, tint};
use super::{Body, Family, Kin, body};
use crate::store::TextWeight;

/// Ink on good paper: warm grounds, thin lines, a serif for the names, and one ink besides black.
pub(super) const PAPER: Family = Family {
    kin: Kin::Paper,
    often: 11,
    dark: 18,
    stuck: 18,
    marked: 70,
    tags: &["paper", "calm"],
    bodies: &[
        Body::USUAL,
        body("Cambria", ""),
        body("Palatino Linotype", ""),
        body("Sitka Text", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Cream, oxblood and a blue pencil.
        Story {
            vivid: 72,
            ..story(tint(60, 12), tint(85, 24), tint(24, 135), tint(250, 90), tint(72, 90))
        },
        // Ivory and blue-black ink.
        Story {
            vivid: 72,
            ink: Some(tint(265, 45)),
            ..story(tint(258, 26), tint(95, 16), tint(262, 125), tint(30, 120), tint(85, 95))
        },
        // Brown wrapping paper and a black pen, with one red stamp.
        Story {
            vivid: 60,
            days: &[Day::Tinted, Day::Paper],
            marker: Some(tint(28, 160)),
            ..story(tint(62, 22), tint(75, 32), tint(45, 70), tint(28, 160), tint(62, 85))
        },
        // Cool white and a red pen.
        Story {
            vivid: 85,
            days: &[Day::White, Day::Inset],
            ..story(
                tint(250, 10),
                tint(240, 7),
                tint(26, 200),
                tint(255, 120),
                tint(250, 45),
            )
        },
        // A page that was in the sun.
        Story {
            vivid: 60,
            ..story(tint(55, 26), tint(82, 28), tint(48, 95), tint(155, 55), tint(68, 95))
        },
        // Pale green ledger paper and green ink.
        Story {
            vivid: 68,
            ..story(
                tint(155, 20),
                tint(118, 22),
                tint(155, 90),
                tint(38, 120),
                tint(120, 65),
            )
        },
        // Rose paper and plum ink.
        Story {
            vivid: 72,
            ..story(tint(340, 20), tint(18, 20), tint(345, 115), tint(210, 70), tint(25, 85))
        },
    ],
    shapes: &[
        shapes(
            Corners::Slight,
            SheetShape::Joined,
            Lines::Soft,
            Depth::Soft,
            Marks::Line,
        ),
        shapes(Corners::Square, SheetShape::Card, Lines::Soft, Depth::Soft, Marks::Fill),
        Shapes {
            motion: Motion::Slow,
            ..shapes(Corners::Soft, SheetShape::Open, Lines::Soft, Depth::Soft, Marks::Line)
        },
        shapes(
            Corners::Slight,
            SheetShape::Joined,
            Lines::Clear,
            Depth::None,
            Marks::Outline,
        ),
        // One sheet on another, on a desk.
        shapes(Corners::Slight, SheetShape::Card, Lines::None, Depth::Deep, Marks::Fill),
    ],
    files: &[
        files(Icons::Line, Tones::Muted, Strokes::Thin).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Sketch, Tones::Muted, Strokes::Regular).laid(Rows::Ruled, Tiles::Card),
        files(Icons::Flat, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Sketch, Tones::Ink, Strokes::Thin).laid(Rows::Plain, Tiles::Polaroid),
        files(Icons::Glint, Tones::Muted, Strokes::Thin),
    ],
    headers: &[
        header("Georgia", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .with(true, false, false),
        header("Palatino Linotype", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, true, true),
        header("Constantia", HeadSize::Regular, HeadAlign::Start, HeadCover::Wash)
            .topped(Address::Line, Buttons::Windows),
        header("Sitka Text", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Lower)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
        header("Segoe Print", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .tabbed(TabsAt::Folder),
        header("Segoe Script", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Ink).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Lamp, 40),
            ..Scenery::BARE
        },
        // Ruled paper.
        Scenery {
            light: (GlowShape::Corner, 25),
            through: 75,
            pattern: (Pattern::Lines, 45),
            thread: Some(Role::Second),
            ..Scenery::BARE
        },
        // The dots of a journal.
        Scenery {
            light: (GlowShape::Lamp, 30),
            through: 78,
            pattern: (Pattern::Dots, 42),
            ..Scenery::BARE
        },
        // Squared paper.
        Scenery {
            light: (GlowShape::Corner, 20),
            through: 75,
            pattern: (Pattern::Grid, 40),
            thread: Some(Role::Second),
            ..Scenery::BARE
        },
        // An ink drawing in a margin.
        Scenery {
            light: (GlowShape::Lamp, 35),
            through: 70,
            scene: (Scene::Blossom, 55),
            film: Film::Grain,
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "feather",
        "pen-tool",
        "book-open",
        "quote",
        "bookmark",
        "scroll-text",
        "pencil",
    ],
    stickers: &[
        &[stuck("feather", Spot::BottomEnd, (-24, 40), 300)
            .turned(-8)
            .inked(Role::Accent, 18)],
        &[stuck("words:&", Spot::BottomEnd, (-10, -30), 320).inked(Role::Text, 15)],
        &[stuck("feather", Spot::BottomEnd, (24, -36), 160)
            .inked(Role::Accent, 28)
            .on(StickOn::Head)],
        &[stuck("stamp", Spot::BottomEnd, (28, 70), 120)
            .turned(-14)
            .inked(Role::Accent, 55)],
        &[stuck("quote", Spot::BottomEnd, (-20, 30), 240).inked(Role::Second, 20)],
    ],
};

/// The front page of a newspaper: a masthead in the middle, ruled columns, black, white and one color for the news.
pub(super) const NEWSROOM: Family = Family {
    kin: Kin::Newsroom,
    often: 9,
    dark: 20,
    stuck: 18,
    marked: 60,
    tags: &["print", "sharp"],
    bodies: &[
        Body::USUAL,
        body("Cambria", "Consolas"),
        body("Calibri", ""),
        body("Georgia", "Consolas"),
    ],
    stories: &[
        // Newsprint and the red of a special edition.
        Story {
            vivid: 78,
            days: &[Day::Paper, Day::White],
            nights: &[Night::Black, Night::Deep],
            parts: Parts {
                head: Cloth::Ink,
                ..Parts::PLAIN
            },
            ..story(tint(70, 8), tint(90, 11), tint(27, 205), tint(250, 60), tint(70, 25))
        },
        // The pink pages.
        Story {
            vivid: 70,
            days: &[Day::Tinted, Day::Paper],
            nights: &[Night::Deep],
            ..story(tint(25, 16), tint(48, 36), tint(12, 125), tint(200, 75), tint(40, 95))
        },
        // The evening paper: blue news on cream.
        Story {
            vivid: 75,
            nights: &[Night::Black, Night::Deep],
            ..story(tint(255, 14), tint(95, 18), tint(259, 165), tint(28, 160), tint(85, 70))
        },
        // The weekend: gray and orange.
        Story {
            vivid: 75,
            days: &[Day::White, Day::Inset],
            nights: &[Night::Black],
            ..story(tint(250, 5), tint(250, 5), tint(44, 180), tint(250, 70), tint(250, 18))
        },
        // A green gazette.
        Story {
            vivid: 70,
            ..story(
                tint(150, 12),
                tint(125, 14),
                tint(157, 95),
                tint(28, 140),
                tint(120, 50),
            )
        },
        // A black window round a white page.
        Story {
            vivid: 78,
            days: &[Day::Turned],
            nights: &[Night::Inset, Night::Black],
            bold: Some(tint(60, 6)),
            ..story(tint(70, 5), tint(90, 8), tint(27, 205), tint(90, 60), tint(80, 40))
        },
    ],
    shapes: &[
        shapes(
            Corners::Square,
            SheetShape::Joined,
            Lines::Clear,
            Depth::None,
            Marks::Line,
        ),
        shapes(
            Corners::Square,
            SheetShape::Open,
            Lines::Clear,
            Depth::None,
            Marks::Line,
        ),
        shapes(
            Corners::Square,
            SheetShape::Card,
            Lines::Clear,
            Depth::None,
            Marks::Fill,
        ),
        shapes(
            Corners::Square,
            SheetShape::Joined,
            Lines::Bold,
            Depth::None,
            Marks::Outline,
        ),
        Shapes {
            density: Density::Compact,
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Joined,
                Lines::Bold,
                Depth::None,
                Marks::Solid,
            )
        },
    ],
    files: &[
        files(Icons::Line, Tones::Ink, Strokes::Regular).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Flat, Tones::Ink, Strokes::Sharp).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Flat, Tones::Muted, Strokes::Thin).striped(),
        files(Icons::Line, Tones::Two, Strokes::Thin).laid(Rows::Ruled, Tiles::Card),
    ],
    headers: &[
        // The masthead.
        header("Georgia", HeadSize::Poster, HeadAlign::Center, HeadCover::None)
            .weighed(HeadWeight::Heavy)
            .topped(Address::Line, Buttons::Windows)
            .with(false, true, true),
        header(
            "Franklin Gothic Medium",
            HeadSize::Large,
            HeadAlign::Start,
            HeadCover::None,
        )
        .topped(Address::Line, Buttons::Windows)
        .with(false, true, true),
        header("Palatino Linotype", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, true),
        header("Cambria", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .tabbed(TabsAt::Title)
            .with(true, false, true),
        header(
            "Franklin Gothic Medium",
            HeadSize::Large,
            HeadAlign::Start,
            HeadCover::Block,
        )
        .cased(HeadCase::Upper)
        .topped(Address::Line, Buttons::Windows)
        .with(false, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Ink),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).turned(),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Ink).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 30,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 20),
            film: Film::Grain,
            ..Scenery::BARE
        },
        // The dots a picture is printed with.
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 78,
            pattern: (Pattern::Dots, 55),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 60,
            pattern: (Pattern::Hatch, 40),
            ..Scenery::BARE
        },
    ],
    emblems: &["newspaper", "quote", "megaphone", "pen-tool", "radio", "book-open-text"],
    stickers: &[
        &[stuck("words:&", Spot::BottomEnd, (-16, -40), 320).inked(Role::Text, 15)],
        &[stuck("quote", Spot::BottomEnd, (-26, 30), 260).inked(Role::Accent, 20)],
        &[stuck("newspaper", Spot::BottomEnd, (-30, -20), 280)
            .turned(-10)
            .inked(Role::Text, 15)],
    ],
};

/// White lines on blue: squared paper, sharp signs, no shadows, and names in capitals.
pub(super) const BLUEPRINT: Family = Family {
    kin: Kin::Blueprint,
    often: 9,
    dark: 74,
    stuck: 26,
    marked: 75,
    tags: &["blueprint", "technical"],
    bodies: &[
        Body::USUAL,
        body("Bahnschrift", "Consolas"),
        body("Bahnschrift", "Cascadia Mono"),
        body("Consolas", "Consolas"),
    ],
    stories: &[
        // Prussian blue, white lines and a yellow pencil.
        Story {
            vivid: 72,
            noon: Some(tint(257, 165)),
            ink: Some(tint(245, 30)),
            line: Some(tint(240, 70)),
            nights: &[Night::Rich],
            days: &[Day::Paper, Day::Inset],
            ..story(
                tint(256, 88),
                tint(248, 14),
                tint(95, 120),
                tint(220, 90),
                tint(230, 70),
            )
        },
        // Cyanotype: sunlight on blue.
        Story {
            vivid: 62,
            ink: Some(tint(225, 24)),
            line: Some(tint(230, 60)),
            nights: &[Night::Rich, Night::Inset],
            days: &[Day::Tinted, Day::Paper],
            ..story(
                tint(246, 78),
                tint(230, 20),
                tint(212, 90),
                tint(250, 110),
                tint(212, 55),
            )
        },
        // Green drafting film.
        Story {
            vivid: 66,
            ink: Some(tint(155, 30)),
            line: Some(tint(160, 50)),
            nights: &[Night::Rich],
            ..story(
                tint(168, 42),
                tint(150, 18),
                tint(128, 130),
                tint(85, 125),
                tint(150, 60),
            )
        },
        // A brown print, as they were before the blue ones.
        Story {
            vivid: 60,
            ink: Some(tint(75, 28)),
            line: Some(tint(60, 45)),
            nights: &[Night::Rich],
            ..story(tint(48, 44), tint(72, 28), tint(72, 110), tint(35, 120), tint(60, 70))
        },
        // Violet copies out of a school's machine.
        Story {
            vivid: 70,
            ink: Some(tint(290, 40)),
            line: Some(tint(295, 60)),
            nights: &[Night::Rich],
            ..story(
                tint(288, 70),
                tint(300, 14),
                tint(318, 125),
                tint(250, 110),
                tint(290, 80),
            )
        },
        // Graphite and a cyan screen.
        Story {
            vivid: 78,
            noon: Some(tint(222, 110)),
            line: Some(tint(210, 40)),
            nights: &[Night::Deep, Night::Inset],
            days: &[Day::White, Day::Inset],
            ..story(
                tint(240, 16),
                tint(230, 10),
                tint(207, 125),
                tint(62, 140),
                tint(210, 50),
            )
        },
    ],
    shapes: &[
        shapes(
            Corners::Square,
            SheetShape::Joined,
            Lines::Clear,
            Depth::None,
            Marks::Outline,
        ),
        shapes(
            Corners::Square,
            SheetShape::Open,
            Lines::Clear,
            Depth::None,
            Marks::Line,
        ),
        shapes(
            Corners::Square,
            SheetShape::Islands,
            Lines::Clear,
            Depth::None,
            Marks::Outline,
        ),
        shapes(
            Corners::Slight,
            SheetShape::Card,
            Lines::Clear,
            Depth::None,
            Marks::Outline,
        ),
        Shapes {
            density: Density::Compact,
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Joined,
                Lines::Bold,
                Depth::None,
                Marks::Outline,
            )
        },
    ],
    files: &[
        files(Icons::Line, Tones::Ink, Strokes::Sharp),
        files(Icons::Line, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Line, Tones::One, Strokes::Sharp).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Line, Tones::Kinds, Strokes::Sharp).laid(Rows::Ruled, Tiles::Card),
    ],
    headers: &[
        header("Bahnschrift", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Line, Buttons::Windows)
            .with(true, false, true),
        header("Consolas", HeadSize::Regular, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Box, Buttons::Windows),
        header("Bahnschrift", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Line, Buttons::Windows)
            .with(false, false, false),
        header("Bahnschrift", HeadSize::Regular, HeadAlign::Start, HeadCover::Block)
            .cased(HeadCase::Upper)
            .topped(Address::Box, Buttons::Windows)
            .tabbed(TabsAt::Title),
    ],
    toolbars: &[
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).turned(),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).turned(),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 30),
            through: 92,
            pattern: (Pattern::Grid, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 40),
            through: 88,
            pattern: (Pattern::Crosses, 80),
            ..Scenery::BARE
        },
        // The survey of a hill.
        Scenery {
            light: (GlowShape::Corner, 30),
            through: 90,
            pattern: (Pattern::Hills, 80),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 20),
            through: 90,
            pattern: (Pattern::Grid, 60),
            scene: (Scene::Circuit, 75),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 20),
            through: 80,
            pattern: (Pattern::Hatch, 55),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "drafting-compass",
        "ruler",
        "compass",
        "pencil-ruler",
        "triangle-right",
        "building",
    ],
    stickers: &[
        &[stuck("drafting-compass", Spot::BottomEnd, (-36, -10), 320).inked(Role::Text, 16)],
        &[
            stuck("words:1:1", Spot::BottomEnd, (28, 64), 90).inked(Role::Accent, 60),
            stuck("ruler", Spot::BottomEnd, (-60, 130), 240).inked(Role::Text, 15),
        ],
        &[stuck("compass", Spot::BottomEnd, (-70, -60), 320).inked(Role::Text, 16)],
    ],
};

/// Flat loud colors, black lines and hard shadows: a poster somebody printed at home.
pub(super) const BRUTAL: Family = Family {
    kin: Kin::Brutal,
    often: 10,
    dark: 16,
    stuck: 30,
    marked: 70,
    tags: &["bold", "poster"],
    bodies: &[
        Body::USUAL.heavy(TextWeight::Semibold),
        Body::USUAL,
        body("Franklin Gothic Medium", "Consolas"),
        body("Trebuchet MS", "Consolas").heavy(TextWeight::Bold),
        Body::USUAL.heavy(TextWeight::Bold),
    ],
    stories: &[
        // Yellow, black and tomato.
        Story {
            vivid: 125,
            bold: Some(tint(95, 172)),
            ink: Some(tint(60, 10)),
            days: &[Day::Bold],
            nights: &[Night::Deep],
            parts: Parts {
                title: Cloth::Ink,
                ..Parts::PLAIN
            },
            ..story(tint(85, 14), tint(95, 24), tint(28, 215), tint(262, 200), tint(72, 170))
        },
        // Hot pink and cobalt, and a yellow stripe.
        Story {
            vivid: 125,
            bold: Some(tint(350, 125)),
            ink: Some(tint(330, 10)),
            days: &[Day::Bold],
            nights: &[Night::Inset, Night::Deep],
            parts: Parts {
                sidebar: Cloth::Second,
                ..Parts::PLAIN
            },
            ..story(
                tint(340, 30),
                tint(355, 20),
                tint(264, 225),
                tint(95, 170),
                tint(350, 160),
            )
        },
        // Lime and violet.
        Story {
            vivid: 125,
            bold: Some(tint(123, 185)),
            ink: Some(tint(290, 12)),
            days: &[Day::Bold],
            nights: &[Night::Deep],
            ..story(
                tint(295, 35),
                tint(120, 20),
                tint(296, 220),
                tint(20, 200),
                tint(125, 170),
            )
        },
        // Orange and royal blue.
        Story {
            vivid: 120,
            bold: Some(tint(58, 150)),
            ink: Some(tint(260, 14)),
            days: &[Day::Bold],
            nights: &[Night::Inset],
            ..story(
                tint(262, 45),
                tint(70, 22),
                tint(262, 205),
                tint(95, 160),
                tint(58, 160),
            )
        },
        // White, black and one red.
        Story {
            vivid: 115,
            ink: Some(tint(30, 6)),
            days: &[Day::White, Day::Inset],
            nights: &[Night::Black],
            ..story(tint(30, 6), tint(60, 6), tint(27, 225), tint(95, 170), tint(27, 190))
        },
        // Lilac and bottle green.
        Story {
            vivid: 115,
            bold: Some(tint(302, 88)),
            ink: Some(tint(160, 20)),
            days: &[Day::Bold, Day::Tinted],
            nights: &[Night::Deep],
            ..story(
                tint(165, 40),
                tint(305, 24),
                tint(157, 130),
                tint(42, 180),
                tint(300, 120),
            )
        },
        // Sky blue and red.
        Story {
            vivid: 120,
            bold: Some(tint(226, 100)),
            ink: Some(tint(250, 14)),
            days: &[Day::Bold],
            nights: &[Night::Deep],
            ..story(
                tint(245, 40),
                tint(225, 18),
                tint(28, 215),
                tint(95, 165),
                tint(226, 110),
            )
        },
    ],
    shapes: &[
        shapes(
            Corners::Square,
            SheetShape::Card,
            Lines::Bold,
            Depth::Hard,
            Marks::Solid,
        ),
        shapes(
            Corners::Slight,
            SheetShape::Islands,
            Lines::Bold,
            Depth::Hard,
            Marks::Solid,
        ),
        shapes(
            Corners::Square,
            SheetShape::Joined,
            Lines::Bold,
            Depth::Hard,
            Marks::Outline,
        ),
        Shapes {
            round: Rounds {
                controls: Some(Corners::Full),
                bar: Some(Corners::Full),
                ..ALL_ALIKE
            },
            motion: Motion::Springy,
            ..shapes(Corners::Round, SheetShape::Card, Lines::Bold, Depth::Hard, Marks::Solid)
        },
        Shapes {
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Islands,
                Lines::Bold,
                Depth::None,
                Marks::Line,
            )
        },
    ],
    files: &[
        files(Icons::Block, Tones::Kinds, Strokes::Thick),
        files(Icons::Block, Tones::Two, Strokes::Sharp).laid(Rows::Cards, Tiles::Card),
        files(Icons::Block, Tones::Kinds, Strokes::Sharp).laid(Rows::Ruled, Tiles::Card),
        files(Icons::Flat, Tones::Ink, Strokes::Thick).laid(Rows::Plain, Tiles::Card),
    ],
    headers: &[
        header(
            "Franklin Gothic Medium",
            HeadSize::Huge,
            HeadAlign::Start,
            HeadCover::None,
        )
        .cased(HeadCase::Upper)
        .with(false, true, false),
        header("Impact", HeadSize::Large, HeadAlign::Start, HeadCover::Block)
            .cased(HeadCase::Upper)
            .tabbed(TabsAt::Folder)
            .with(true, true, false),
        header(
            "Franklin Gothic Medium",
            HeadSize::Large,
            HeadAlign::Center,
            HeadCover::Card,
        )
        .with(true, true, false),
        header("Trebuchet MS", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Heavy)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Dots)
            .with(false, true, true),
        header("Impact", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .tabbed(TabsAt::Top)
            .with(false, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Ink).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Accent).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Ink).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 0,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 45,
            scene: (Scene::Shapes, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 0,
            pattern: (Pattern::Dots, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 0,
            pattern: (Pattern::Checks, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 50,
            scene: (Scene::Rays, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 40,
            pattern: (Pattern::Confetti, 75),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "asterisk",
        "zap",
        "shapes",
        "triangle",
        "face-grinning",
        "bomb",
        "sticker",
    ],
    stickers: &[
        // As one is put on a laptop.
        &[stuck("asterisk", Spot::BottomEnd, (-46, -42), 130)
            .turned(12)
            .inked(Role::Accent, 100)
            .on(StickOn::Top)],
        &[stuck("asterisk", Spot::BottomEnd, (-50, -30), 300)
            .turned(12)
            .inked(Role::Accent, 90)],
        &[
            stuck("face-grinning", Spot::BottomEnd, (26, 78), 130)
                .turned(-12)
                .inked(Role::Text, 95),
            stuck("asterisk", Spot::BottomEnd, (150, 60), 90)
                .turned(8)
                .inked(Role::Accent, 95),
        ],
        &[stuck("zap", Spot::BottomEnd, (-20, 40), 220)
            .turned(14)
            .inked(Role::Second, 95)],
        &[stuck("words:!", Spot::BottomEnd, (14, -20), 300)
            .turned(10)
            .inked(Role::Accent, 90)],
    ],
};

/// Raw concrete and one safety color: hard corners, large plain capitals, and nothing for show.
pub(super) const CONCRETE: Family = Family {
    kin: Kin::Concrete,
    often: 8,
    dark: 52,
    stuck: 16,
    marked: 65,
    tags: &["industrial", "sharp"],
    bodies: &[
        Body::USUAL,
        body("Bahnschrift", "Consolas"),
        body("Franklin Gothic Medium", "Consolas"),
        Body::USUAL.heavy(TextWeight::Semibold),
    ],
    stories: &[
        // Light gray and the orange of a cone.
        Story {
            vivid: 70,
            days: &[Day::Inset, Day::Tinted],
            nights: &[Night::Deep, Night::Inset],
            ..story(tint(80, 5), tint(85, 6), tint(45, 190), tint(85, 16), tint(75, 25))
        },
        // Dark gray and hazard yellow.
        Story {
            vivid: 72,
            noon: Some(tint(62, 120)),
            days: &[Day::Tinted],
            nights: &[Night::Inset, Night::Rich],
            ..story(tint(250, 7), tint(90, 8), tint(97, 172), tint(95, 25), tint(95, 120))
        },
        // Warm gray and signal red.
        Story {
            vivid: 72,
            days: &[Day::Tinted, Day::Inset],
            nights: &[Night::Deep],
            ..story(tint(50, 9), tint(65, 10), tint(28, 205), tint(65, 20), tint(60, 35))
        },
        // Blue gray and lime.
        Story {
            vivid: 72,
            noon: Some(tint(140, 130)),
            days: &[Day::Tinted],
            nights: &[Night::Rich, Night::Inset],
            ..story(
                tint(240, 14),
                tint(230, 8),
                tint(123, 195),
                tint(235, 40),
                tint(125, 90),
            )
        },
        // White concrete, cobalt, and a column of dark steel.
        Story {
            vivid: 70,
            days: &[Day::Inset, Day::White],
            nights: &[Night::Deep],
            parts: Parts {
                sidebar: Cloth::Ink,
                toolbar: Cloth::Deeper,
                ..Parts::PLAIN
            },
            ..story(tint(255, 10), tint(100, 6), tint(262, 185), tint(95, 20), tint(250, 45))
        },
        // Steel that rusts.
        Story {
            vivid: 70,
            days: &[Day::Tinted],
            nights: &[Night::Rich, Night::Deep],
            ..story(tint(40, 14), tint(55, 12), tint(42, 145), tint(205, 50), tint(45, 95))
        },
    ],
    shapes: &[
        shapes(
            Corners::Square,
            SheetShape::Joined,
            Lines::Clear,
            Depth::None,
            Marks::Solid,
        ),
        shapes(
            Corners::Square,
            SheetShape::Islands,
            Lines::Soft,
            Depth::None,
            Marks::Line,
        ),
        shapes(
            Corners::Square,
            SheetShape::Card,
            Lines::Clear,
            Depth::Hard,
            Marks::Outline,
        ),
        shapes(
            Corners::Slight,
            SheetShape::Open,
            Lines::Clear,
            Depth::None,
            Marks::Solid,
        ),
        Shapes {
            density: Density::Compact,
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Islands,
                Lines::Soft,
                Depth::None,
                Marks::Solid,
            )
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Two, Strokes::Sharp),
        files(Icons::Flat, Tones::Ink, Strokes::Sharp).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Block, Tones::Two, Strokes::Sharp).laid(Rows::Plain, Tiles::Card),
        files(Icons::Line, Tones::Muted, Strokes::Regular).laid(Rows::Ruled, Tiles::Card),
    ],
    headers: &[
        header("Bahnschrift", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Heavy)
            .cased(HeadCase::Upper)
            .with(false, false, true),
        header("Bahnschrift", HeadSize::Large, HeadAlign::Start, HeadCover::Block)
            .cased(HeadCase::Upper)
            .with(false, true, false),
        header(
            "Franklin Gothic Medium",
            HeadSize::Large,
            HeadAlign::Start,
            HeadCover::None,
        )
        .topped(Address::Line, Buttons::Windows)
        .with(true, false, false),
        header("Impact", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Ink).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).turned(),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Ink).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 40,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 25),
            from: GlowFrom::Accent,
            film: Film::Grain,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 15),
            through: 75,
            pattern: (Pattern::Hatch, 70),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 80,
            pattern: (Pattern::Crosses, 65),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 65,
            scene: (Scene::Shapes, 80),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "hard-hat",
        "traffic-cone",
        "construction",
        "brick-wall",
        "building-2",
        "hammer",
        "cuboid",
    ],
    stickers: &[
        &[stuck("traffic-cone", Spot::BottomEnd, (28, 74), 120).inked(Role::Accent, 48)],
        &[stuck("words:01", Spot::BottomEnd, (-14, -50), 300).inked(Role::Accent, 26)],
        &[stuck("words:01", Spot::BottomEnd, (16, -50), 200)
            .inked(Role::Accent, 24)
            .on(StickOn::Head)],
        &[stuck("construction", Spot::BottomEnd, (-40, 20), 260)
            .turned(-8)
            .inked(Role::Text, 15)],
    ],
};

/// One color, or none at all: large type, much room, and nothing that asks to be looked at.
pub(super) const MONO: Family = Family {
    kin: Kin::Mono,
    often: 10,
    dark: 55,
    stuck: 8,
    marked: 35,
    tags: &["minimal", "calm"],
    bodies: &[
        Body::USUAL,
        body("Bahnschrift", ""),
        body("Calibri", ""),
        body("Corbel", ""),
    ],
    stories: &[
        // Black and white.
        Story {
            vivid: 45,
            nights: &[Night::Black, Night::Deep],
            days: &[Day::White, Day::Inset],
            ..story(tint(0, 0), tint(0, 0), tint(0, 0), tint(0, 0), tint(0, 0))
        },
        // Warm black and bone.
        Story {
            vivid: 50,
            nights: &[Night::Black, Night::Inset],
            ..story(tint(65, 9), tint(80, 14), tint(75, 28), tint(60, 60), tint(75, 32))
        },
        // Slate.
        Story {
            vivid: 55,
            ..story(
                tint(250, 18),
                tint(245, 11),
                tint(250, 60),
                tint(235, 60),
                tint(248, 42),
            )
        },
        // Black, white and one red.
        Story {
            vivid: 50,
            nights: &[Night::Black, Night::Deep],
            days: &[Day::White, Day::Inset],
            ..story(tint(0, 0), tint(0, 0), tint(26, 210), tint(26, 120), tint(0, 0))
        },
        // All blue.
        Story {
            vivid: 60,
            nights: &[Night::Deep, Night::Rich],
            days: &[Day::Paper, Day::Tinted],
            ..story(
                tint(262, 48),
                tint(262, 18),
                tint(262, 140),
                tint(240, 110),
                tint(262, 85),
            )
        },
        // All green.
        Story {
            vivid: 60,
            nights: &[Night::Deep, Night::Rich],
            days: &[Day::Paper, Day::Tinted],
            ..story(
                tint(162, 32),
                tint(155, 18),
                tint(160, 105),
                tint(140, 90),
                tint(158, 65),
            )
        },
        // All rose.
        Story {
            vivid: 60,
            nights: &[Night::Deep, Night::Rich],
            days: &[Day::Paper, Day::Tinted],
            ..story(tint(5, 34), tint(12, 20), tint(8, 140), tint(345, 110), tint(10, 85))
        },
        // All violet.
        Story {
            vivid: 60,
            nights: &[Night::Deep, Night::Rich],
            days: &[Day::Paper, Day::Tinted],
            ..story(
                tint(298, 46),
                tint(300, 20),
                tint(300, 150),
                tint(280, 110),
                tint(300, 90),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Soft, SheetShape::Open, Lines::None, Depth::Soft, Marks::Line),
        shapes(
            Corners::Square,
            SheetShape::Joined,
            Lines::Clear,
            Depth::None,
            Marks::Solid,
        ),
        shapes(
            Corners::Round,
            SheetShape::Card,
            Lines::Soft,
            Depth::Soft,
            Marks::Outline,
        )
        .of_glass(GlassOn::Floats, GlassKind::Acrylic),
        Shapes {
            density: Density::Roomy,
            motion: Motion::Slow,
            ..shapes(
                Corners::Slight,
                SheetShape::Joined,
                Lines::None,
                Depth::Soft,
                Marks::Solid,
            )
        },
        shapes(
            Corners::Full,
            SheetShape::Islands,
            Lines::None,
            Depth::Soft,
            Marks::Solid,
        ),
        shapes(
            Corners::Square,
            SheetShape::Islands,
            Lines::Bold,
            Depth::None,
            Marks::Outline,
        ),
    ],
    files: &[
        files(Icons::Line, Tones::Ink, Strokes::Thin),
        files(Icons::Flat, Tones::One, Strokes::Thin),
        files(Icons::Flat, Tones::Ink, Strokes::Regular).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Line, Tones::One, Strokes::Sharp).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Glass, Tones::One, Strokes::Thin),
    ],
    headers: &[
        header("", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
        header("Bahnschrift", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Line, Buttons::Windows)
            .tabbed(TabsAt::Title)
            .with(false, false, false),
        header("Georgia", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .weighed(HeadWeight::Regular)
            .topped(Address::Plain, Buttons::Dots)
            .with(false, false, false),
        header("Corbel", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Dots)
            .with(false, true, false),
        header("", HeadSize::Small, HeadAlign::Start, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(true, false, false),
        header("Impact", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Ink).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Ink).placed(BarAlign::Center, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 0),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 50),
            // Gray, until a place lights it.
            from: GlowFrom::Place,
            film: Film::Grain,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 85,
            pattern: (Pattern::Hills, 70),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 40),
            through: 85,
            scene: (Scene::Ribbons, 75),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 30),
            through: 85,
            scene: (Scene::Peaks, 75),
            weather: (Weather::Snow, 30),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 85,
            pattern: (Pattern::Dots, 60),
            ..Scenery::BARE
        },
    ],
    emblems: &["asterisk", "triangle", "moon", "hexagon", "feather", "infinity"],
    stickers: &[
        &[stuck("moon", Spot::TopEnd, (-70, 10), 320)
            .turned(-14)
            .inked(Role::Text, 15)],
        &[stuck("asterisk", Spot::BottomEnd, (-70, -70), 320).inked(Role::Accent, 16)],
    ],
};
