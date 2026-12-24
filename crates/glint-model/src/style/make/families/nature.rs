//! What grows, falls or washes ashore: fog, sand, the sea, leaves, autumn and cherry trees.

use super::super::super::{
    Address, BarAlign, BarEdge, BarFill, BarShape, BarWords, Buttons, Corners, Density, Depth, Film, GlassKind,
    GlassOn, GlowShape, HeadAlign, HeadCase, HeadCover, HeadSize, HeadWeight, Icons, Lines, Marks, Motion, Names,
    Pattern, Role, Rounds, Rows, Scene, SheetShape, Spot, StickOn, Strokes, TabsAt, Tiles, Tones, Weather,
};
use super::super::cuts::{ALL_ALIKE, Own, Scenery, Shapes, files, header, shapes, toolbar};
use super::super::stickers::stuck;
use super::super::story::{Day, Night, Story, story, tint};
use super::{Body, Family, Kin, body};

/// Pines in the fog: gray greens with little contrast between the grounds, soft lines, and muted files.
pub(super) const FOG: Family = Family {
    kin: Kin::Fog,
    often: 10,
    dark: 58,
    stuck: 13,
    marked: 60,
    tags: &["forest", "calm"],
    bodies: &[Body::USUAL, body("Candara", ""), body("Calibri", "")],
    stories: &[
        // Spruce and moss.
        Story {
            vivid: 72,
            nights: &[Night::Deep, Night::Rich],
            ..story(
                tint(168, 30),
                tint(150, 14),
                tint(142, 105),
                tint(98, 100),
                tint(115, 75),
            )
        },
        // Slate, and a lantern somewhere.
        Story {
            vivid: 72,
            noon: Some(tint(55, 105)),
            nights: &[Night::Deep, Night::Inset],
            days: &[Day::Tinted, Day::Paper],
            ..story(
                tint(222, 22),
                tint(210, 11),
                tint(74, 125),
                tint(205, 60),
                tint(75, 100),
            )
        },
        // Mist over a lake in the morning.
        Story {
            vivid: 72,
            days: &[Day::Tinted, Day::Inset],
            nights: &[Night::Rich],
            ..story(tint(180, 24), tint(178, 16), tint(172, 80), tint(62, 90), tint(158, 55))
        },
        // Cold water and copper.
        Story {
            vivid: 75,
            nights: &[Night::Deep, Night::Rich],
            ..story(
                tint(200, 32),
                tint(195, 14),
                tint(46, 120),
                tint(185, 75),
                tint(52, 100),
            )
        },
        // Olive and cream.
        Story {
            vivid: 72,
            nights: &[Night::Rich, Night::Deep],
            ..story(
                tint(116, 26),
                tint(102, 22),
                tint(122, 105),
                tint(52, 110),
                tint(100, 85),
            )
        },
        // Lichen and one red berry.
        Story {
            vivid: 72,
            nights: &[Night::Inset, Night::Rich],
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(140, 12), tint(130, 9), tint(12, 135), tint(135, 75), tint(110, 50))
        },
    ],
    shapes: &[
        shapes(Corners::Soft, SheetShape::Joined, Lines::Soft, Depth::Soft, Marks::Fill),
        shapes(Corners::Slight, SheetShape::Open, Lines::Soft, Depth::None, Marks::Line),
        shapes(Corners::Round, SheetShape::Card, Lines::None, Depth::Soft, Marks::Fill),
        Shapes {
            motion: Motion::Slow,
            ..shapes(
                Corners::Soft,
                SheetShape::Islands,
                Lines::Soft,
                Depth::Soft,
                Marks::Line,
            )
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Muted, Strokes::Thin),
        files(Icons::Glint, Tones::Muted, Strokes::Regular),
        files(Icons::Line, Tones::Muted, Strokes::Thin).laid(Rows::Ruled, Tiles::Plain),
        files(Icons::Flat, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Sketch, Tones::Muted, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
    ],
    headers: &[
        header("Constantia", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .with(true, false, false),
        header("Candara", HeadSize::Large, HeadAlign::Start, HeadCover::Wash).topped(Address::Pill, Buttons::Windows),
        header("Corbel", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .cased(HeadCase::Lower)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
        header("Sitka Text", HeadSize::Large, HeadAlign::Center, HeadCover::Scene)
            .topped(Address::Pill, Buttons::Windows)
            .with(false, true, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Lamp, 55),
            through: 88,
            scene: (Scene::Forest, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 45),
            through: 88,
            scene: (Scene::Forest, 90),
            weather: (Weather::Rain, 38),
            ..Scenery::BARE
        },
        // The map of the same forest.
        Scenery {
            light: (GlowShape::Corner, 35),
            through: 82,
            pattern: (Pattern::Hills, 75),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 55),
            through: 88,
            scene: (Scene::Forest, 85),
            weather: (Weather::Fireflies, 40),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 50),
            through: 88,
            scene: (Scene::Peaks, 85),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "tree-pine",
        "trees",
        "tent-tree",
        "bird",
        "mountain",
        "squirrel",
        "leaf",
    ],
    stickers: &[
        &[stuck("tree-pine", Spot::BottomEnd, (-40, -40), 320).inked(Role::Text, 15)],
        &[stuck("bird", Spot::BottomEnd, (40, 96), 96).inked(Role::Accent, 45)],
        &[stuck("trees", Spot::BottomEnd, (-30, -34), 280).inked(Role::Second, 18)],
        &[stuck("tree-pine", Spot::BottomEnd, (24, -34), 150)
            .inked(Role::Accent, 26)
            .on(StickOn::Head)],
    ],
};

/// Sand, clay and one turquoise stone: warm light from below, wide dunes, and earth for every color.
pub(super) const DESERT: Family = Family {
    kin: Kin::Desert,
    often: 10,
    dark: 45,
    stuck: 14,
    marked: 60,
    tags: &["desert", "warm"],
    bodies: &[
        Body::USUAL,
        body("Candara", ""),
        body("Cambria", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Sand, terracotta and turquoise.
        Story {
            vivid: 88,
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(45, 34), tint(76, 34), tint(38, 145), tint(195, 90), tint(62, 115))
        },
        // Red rock and sage.
        Story {
            vivid: 82,
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(26, 42), tint(45, 30), tint(32, 150), tint(150, 65), tint(50, 120))
        },
        // A night with the fire still warm.
        Story {
            vivid: 85,
            noon: Some(tint(30, 135)),
            nights: &[Night::Blend, Night::Deep],
            ..story(tint(276, 46), tint(65, 26), tint(64, 145), tint(32, 140), tint(70, 115))
        },
        // Ocher and plum.
        Story {
            vivid: 85,
            days: &[Day::Tinted, Day::Bold],
            bold: Some(tint(82, 110)),
            ..story(
                tint(350, 34),
                tint(84, 44),
                tint(352, 115),
                tint(72, 140),
                tint(76, 130),
            )
        },
        // Pale dunes and rust.
        Story {
            vivid: 80,
            days: &[Day::Paper, Day::Blend],
            ..story(tint(55, 24), tint(72, 22), tint(42, 135), tint(35, 120), tint(66, 90))
        },
        // A rose city cut out of the rock.
        Story {
            vivid: 85,
            days: &[Day::Blend, Day::Tinted],
            nights: &[Night::Rich],
            ..story(tint(20, 38), tint(28, 30), tint(18, 125), tint(50, 120), tint(186, 70))
        },
    ],
    shapes: &[
        shapes(Corners::Soft, SheetShape::Joined, Lines::Soft, Depth::Soft, Marks::Fill),
        shapes(Corners::Round, SheetShape::Card, Lines::None, Depth::Soft, Marks::Fill),
        shapes(Corners::Slight, SheetShape::Open, Lines::Soft, Depth::None, Marks::Line),
        shapes(
            Corners::Soft,
            SheetShape::Islands,
            Lines::None,
            Depth::Soft,
            Marks::Solid,
        ),
        Shapes {
            density: Density::Roomy,
            motion: Motion::Slow,
            ..shapes(Corners::Full, SheetShape::Card, Lines::None, Depth::Deep, Marks::Fill)
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Kinds, Strokes::Regular),
        files(Icons::Flat, Tones::Muted, Strokes::Thin).named(Names::Folders),
        files(Icons::Glint, Tones::Kinds, Strokes::Regular),
        files(Icons::Sketch, Tones::Muted, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
        files(Icons::Flat, Tones::Two, Strokes::Regular),
    ],
    headers: &[
        header("Georgia", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, true, false),
        header("Candara", HeadSize::Large, HeadAlign::Center, HeadCover::Wash).topped(Address::Pill, Buttons::Windows),
        header("Palatino Linotype", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .with(false, false, false),
        header("Candara", HeadSize::Large, HeadAlign::Start, HeadCover::Scene).topped(Address::Pill, Buttons::Windows),
        header("Gabriola", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, true, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Horizon, 75),
            through: 88,
            scene: (Scene::Dunes, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 60),
            through: 88,
            scene: (Scene::Dunes, 90),
            ..Scenery::BARE
        },
        // The marks the wind leaves.
        Scenery {
            light: (GlowShape::Corner, 50),
            through: 80,
            pattern: (Pattern::Hills, 80),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 65),
            through: 85,
            scene: (Scene::Rays, 80),
            film: Film::Grain,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 80),
            through: 88,
            scene: (Scene::Dunes, 85),
            weather: (Weather::Stars, 40),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "sun",
        "sunset",
        "tent",
        "flame-kindling",
        "mountain",
        "compass",
        "tree-palm",
    ],
    stickers: &[
        &[stuck("sun", Spot::TopEnd, (-70, 40), 300)
            .inked(Role::Accent, 34)
            .on(StickOn::Window)],
        &[stuck("flame-kindling", Spot::BottomEnd, (30, 86), 130).inked(Role::Accent, 48)],
        &[stuck("sun", Spot::TopEnd, (-30, -40), 160)
            .inked(Role::Accent, 30)
            .on(StickOn::Breakout)],
        &[stuck("tent", Spot::BottomEnd, (-30, -50), 280).inked(Role::Text, 15)],
    ],
};

/// Under water: round shapes, a light from above, glass, and bubbles now and then.
pub(super) const DEEP: Family = Family {
    kin: Kin::Deep,
    often: 10,
    dark: 70,
    stuck: 19,
    marked: 65,
    tags: &["sea", "calm"],
    bodies: &[
        Body::USUAL,
        body("Corbel", ""),
        body("Candara", ""),
        body("Trebuchet MS", ""),
    ],
    stories: &[
        // The abyss, aqua and one coral.
        Story {
            nights: &[Night::Deep, Night::Blend],
            ..story(
                tint(246, 52),
                tint(215, 22),
                tint(192, 125),
                tint(26, 150),
                tint(198, 95),
            )
        },
        // A lagoon and coral.
        Story {
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted, Day::Paper],
            ..story(
                tint(222, 46),
                tint(200, 30),
                tint(26, 160),
                tint(196, 115),
                tint(194, 90),
            )
        },
        // Kelp and gold.
        Story {
            noon: Some(tint(180, 85)),
            nights: &[Night::Deep, Night::Rich],
            ..story(
                tint(186, 40),
                tint(180, 18),
                tint(92, 135),
                tint(166, 95),
                tint(100, 115),
            )
        },
        // Ink and a pink jellyfish.
        Story {
            nights: &[Night::Deep, Night::Blend],
            ..story(
                tint(264, 50),
                tint(260, 16),
                tint(346, 150),
                tint(232, 135),
                tint(300, 95),
            )
        },
        // Arctic water.
        Story {
            nights: &[Night::Rich, Night::Inset],
            days: &[Day::White, Day::Tinted],
            noon: Some(tint(232, 120)),
            ..story(
                tint(230, 38),
                tint(222, 18),
                tint(214, 100),
                tint(182, 85),
                tint(224, 65),
            )
        },
        // A reef at noon.
        Story {
            nights: &[Night::Deep, Night::Blend],
            days: &[Day::Blend, Day::Tinted],
            noon: Some(tint(205, 100)),
            ..story(
                tint(228, 50),
                tint(205, 26),
                tint(50, 160),
                tint(180, 110),
                tint(58, 135),
            )
        },
        // A dark blue window round white sails.
        Story {
            nights: &[Night::Inset, Night::Deep],
            days: &[Day::Turned],
            bold: Some(tint(245, 100)),
            ..story(
                tint(248, 48),
                tint(225, 12),
                tint(236, 145),
                tint(25, 150),
                tint(232, 90),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Round, SheetShape::Card, Lines::None, Depth::Soft, Marks::Fill),
        shapes(
            Corners::Full,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Deep,
            Marks::Fill,
        )
        .of_glass(GlassOn::All, GlassKind::Clear),
        shapes(Corners::Round, SheetShape::Open, Lines::None, Depth::Soft, Marks::Fill),
        Shapes {
            motion: Motion::Slow,
            ..shapes(Corners::Soft, SheetShape::Joined, Lines::Soft, Depth::Soft, Marks::Line)
        },
        Shapes {
            density: Density::Roomy,
            motion: Motion::Slow,
            ..shapes(Corners::Full, SheetShape::Card, Lines::None, Depth::Soft, Marks::Solid)
        },
    ],
    files: &[
        files(Icons::Glass, Tones::Kinds, Strokes::Regular),
        files(Icons::Flat, Tones::Two, Strokes::Regular),
        files(Icons::Glass, Tones::One, Strokes::Thin),
        files(Icons::Line, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Flat, Tones::Pastel, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
    ],
    headers: &[
        header("Corbel", HeadSize::Large, HeadAlign::Start, HeadCover::None).topped(Address::Pill, Buttons::Windows),
        header("Candara", HeadSize::Large, HeadAlign::Center, HeadCover::Wash).topped(Address::Pill, Buttons::Dots),
        header("Trebuchet MS", HeadSize::Large, HeadAlign::Start, HeadCover::Scene)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Windows)
            .with(false, true, false),
        header("Corbel", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .cased(HeadCase::Lower)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Lamp, 80),
            through: 88,
            scene: (Scene::Reef, 90),
            weather: (Weather::Bubbles, 42),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 70),
            through: 88,
            scene: (Scene::Reef, 90),
            by_day: Own::scene(Scene::Sea),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 65),
            through: 88,
            scene: (Scene::Sea, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 55),
            through: 80,
            pattern: (Pattern::Waves, 80),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 85),
            through: 82,
            weather: (Weather::Bubbles, 50),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "fish",
        "shell",
        "anchor",
        "turtle",
        "waves-horizontal",
        "sailboat",
        "lighthouse",
        "ship-wheel",
    ],
    stickers: &[
        &[stuck("anchor", Spot::BottomEnd, (-40, -30), 300)
            .turned(-14)
            .inked(Role::Accent, 18)],
        &[stuck("fish", Spot::BottomEnd, (34, 92), 110)
            .turned(-8)
            .inked(Role::Second, 38)],
        &[stuck("shell", Spot::BottomEnd, (-26, -30), 240)
            .turned(18)
            .inked(Role::Second, 24)],
        &[stuck("sailboat", Spot::BottomEnd, (30, 80), 140).inked(Role::Accent, 34)],
        &[stuck("waves-horizontal", Spot::BottomEnd, (-20, -50), 180)
            .inked(Role::Accent, 26)
            .on(StickOn::Head)],
    ],
};

/// Pressed leaves: cream and greens, a serif, cards for the tiles, and leaves in the paper.
pub(super) const BOTANICAL: Family = Family {
    kin: Kin::Botanical,
    often: 11,
    dark: 34,
    stuck: 22,
    marked: 70,
    tags: &["garden", "plants"],
    bodies: &[
        Body::USUAL,
        body("Candara", ""),
        body("Cambria", ""),
        body("Palatino Linotype", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Cream, fern and clay.
        Story {
            vivid: 82,
            nights: &[Night::Deep, Night::Rich],
            ..story(
                tint(152, 30),
                tint(96, 24),
                tint(147, 115),
                tint(42, 125),
                tint(112, 85),
            )
        },
        // A herbarium.
        Story {
            vivid: 68,
            days: &[Day::Paper, Day::Tinted],
            ..story(tint(110, 22), tint(82, 34), tint(125, 90), tint(32, 95), tint(85, 85))
        },
        // Mint and rose.
        Story {
            vivid: 85,
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(170, 32), tint(162, 24), tint(165, 95), tint(6, 125), tint(156, 75))
        },
        // Deep green and the lightest leaf.
        Story {
            vivid: 85,
            noon: Some(tint(150, 120)),
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Paper],
            ..story(
                tint(162, 38),
                tint(120, 20),
                tint(122, 165),
                tint(352, 110),
                tint(132, 115),
            )
        },
        // Olives and plums.
        Story {
            vivid: 78,
            days: &[Day::Paper, Day::Tinted],
            ..story(
                tint(335, 26),
                tint(110, 24),
                tint(342, 115),
                tint(118, 105),
                tint(112, 90),
            )
        },
        // Eucalyptus and apricot.
        Story {
            vivid: 80,
            days: &[Day::Tinted, Day::Blend],
            ..story(
                tint(188, 26),
                tint(176, 20),
                tint(188, 70),
                tint(62, 120),
                tint(64, 110),
            )
        },
        // A green house: dark walls round a light table.
        Story {
            vivid: 80,
            days: &[Day::Turned],
            nights: &[Night::Inset, Night::Deep],
            bold: Some(tint(158, 80)),
            ..story(
                tint(158, 32),
                tint(100, 18),
                tint(152, 110),
                tint(35, 130),
                tint(110, 90),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Soft, SheetShape::Card, Lines::Soft, Depth::Soft, Marks::Fill),
        shapes(
            Corners::Round,
            SheetShape::Joined,
            Lines::None,
            Depth::Soft,
            Marks::Fill,
        ),
        shapes(Corners::Slight, SheetShape::Open, Lines::Soft, Depth::None, Marks::Line),
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Soft,
            Marks::Fill,
        ),
        Shapes {
            density: Density::Roomy,
            ..shapes(
                Corners::Soft,
                SheetShape::Islands,
                Lines::None,
                Depth::Soft,
                Marks::Outline,
            )
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Muted, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
        files(Icons::Sketch, Tones::Kinds, Strokes::Regular).laid(Rows::Plain, Tiles::Polaroid),
        files(Icons::Glint, Tones::Kinds, Strokes::Regular).laid(Rows::Plain, Tiles::Shelf),
        files(Icons::Flat, Tones::Two, Strokes::Regular).named(Names::Folders),
        files(Icons::Line, Tones::Muted, Strokes::Thin).laid(Rows::Ruled, Tiles::Card),
    ],
    headers: &[
        header("Constantia", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, false, false),
        header("Palatino Linotype", HeadSize::Large, HeadAlign::Center, HeadCover::Wash)
            .topped(Address::Pill, Buttons::Windows),
        header("Segoe Script", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .with(false, true, false),
        header("Sitka Text", HeadSize::Large, HeadAlign::Start, HeadCover::Scene)
            .topped(Address::Pill, Buttons::Windows),
        header("Gabriola", HeadSize::Poster, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 45),
            through: 82,
            pattern: (Pattern::Leaves, 75),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 60),
            through: 88,
            scene: (Scene::Meadow, 90),
            weather: (Weather::Fireflies, 42),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 45),
            through: 85,
            scene: (Scene::Blossom, 85),
            ..Scenery::BARE
        },
        // The panes of a greenhouse.
        Scenery {
            light: (GlowShape::Lamp, 50),
            through: 80,
            pattern: (Pattern::Grid, 45),
            thread: Some(Role::Second),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 40),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "leaf",
        "sprout",
        "flower-2",
        "clover",
        "flower",
        "wheat",
        "rose",
        "tree-deciduous",
    ],
    stickers: &[
        &[stuck("leaf", Spot::BottomEnd, (-50, -40), 300)
            .turned(-24)
            .inked(Role::Accent, 20)],
        &[stuck("sprout", Spot::BottomEnd, (28, 72), 150).inked(Role::Accent, 40)],
        &[
            stuck("flower-2", Spot::BottomEnd, (24, 70), 180)
                .turned(6)
                .inked(Role::Second, 45),
            stuck("flower-2", Spot::BottomEnd, (150, 66), 110)
                .turned(-8)
                .inked(Role::Accent, 34),
        ],
        &[stuck("clover", Spot::BottomEnd, (-44, -36), 260)
            .turned(18)
            .inked(Role::Accent, 20)],
    ],
};

/// Leaves that fall and a fire inside: rust, ocher and brown, a serif, and warm light from below.
pub(super) const AUTUMN: Family = Family {
    kin: Kin::Autumn,
    often: 10,
    dark: 56,
    stuck: 18,
    marked: 65,
    tags: &["autumn", "warm"],
    bodies: &[
        Body::USUAL,
        body("Cambria", ""),
        body("Candara", ""),
        body("Palatino Linotype", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Rust and cream.
        Story {
            vivid: 85,
            days: &[Day::Paper, Day::Tinted],
            nights: &[Night::Deep, Night::Rich],
            ..story(tint(42, 32), tint(76, 30), tint(42, 155), tint(112, 90), tint(66, 125))
        },
        // Burgundy and ocher.
        Story {
            vivid: 82,
            noon: Some(tint(18, 140)),
            nights: &[Night::Deep, Night::Inset],
            ..story(tint(14, 38), tint(62, 28), tint(76, 145), tint(26, 145), tint(72, 130))
        },
        // Dark wood, amber and a teal door.
        Story {
            vivid: 82,
            noon: Some(tint(200, 85)),
            nights: &[Night::Deep, Night::Inset],
            ..story(tint(54, 30), tint(80, 26), tint(68, 150), tint(192, 80), tint(72, 130))
        },
        // Olive and pumpkin.
        Story {
            vivid: 82,
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted, Day::Paper],
            ..story(
                tint(108, 28),
                tint(104, 28),
                tint(50, 165),
                tint(118, 95),
                tint(62, 130),
            )
        },
        // A gray morning and one red maple.
        Story {
            vivid: 80,
            nights: &[Night::Inset, Night::Deep],
            days: &[Day::Tinted, Day::Inset],
            ..story(tint(50, 10), tint(65, 9), tint(28, 190), tint(52, 130), tint(48, 115))
        },
        // Embers in a cabin.
        Story {
            vivid: 85,
            nights: &[Night::Blend, Night::Deep],
            days: &[Day::Paper],
            noon: Some(tint(35, 140)),
            ..story(tint(48, 26), tint(70, 24), tint(55, 165), tint(32, 170), tint(62, 130))
        },
        // Coffee with much milk.
        Story {
            vivid: 66,
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(50, 30), tint(70, 36), tint(52, 90), tint(35, 120), tint(62, 85))
        },
    ],
    shapes: &[
        shapes(Corners::Soft, SheetShape::Card, Lines::Soft, Depth::Soft, Marks::Fill),
        shapes(
            Corners::Round,
            SheetShape::Joined,
            Lines::None,
            Depth::Soft,
            Marks::Fill,
        ),
        shapes(Corners::Slight, SheetShape::Open, Lines::Soft, Depth::Soft, Marks::Line),
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Deep,
            Marks::Fill,
        ),
        shapes(
            Corners::Soft,
            SheetShape::Joined,
            Lines::Soft,
            Depth::Soft,
            Marks::Solid,
        ),
    ],
    files: &[
        files(Icons::Flat, Tones::Kinds, Strokes::Regular),
        files(Icons::Flat, Tones::Muted, Strokes::Regular).named(Names::Folders),
        files(Icons::Glint, Tones::Kinds, Strokes::Regular).laid(Rows::Plain, Tiles::Shelf),
        files(Icons::Sketch, Tones::Muted, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
        files(Icons::Flat, Tones::Two, Strokes::Regular).laid(Rows::Ruled, Tiles::Card),
    ],
    headers: &[
        header("Georgia", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, true, false),
        header("Constantia", HeadSize::Large, HeadAlign::Center, HeadCover::Wash)
            .topped(Address::Pill, Buttons::Windows),
        header("Palatino Linotype", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .with(false, false, true),
        header("Cambria", HeadSize::Large, HeadAlign::Start, HeadCover::Card)
            .topped(Address::Box, Buttons::Windows)
            .with(true, true, false),
        header("Constantia", HeadSize::Large, HeadAlign::Start, HeadCover::Scene)
            .topped(Address::Pill, Buttons::Windows),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Ink).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Lamp, 60),
            through: 88,
            scene: (Scene::Forest, 85),
            weather: (Weather::Leaves, 45),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 50),
            through: 82,
            pattern: (Pattern::Leaves, 75),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        // The fire inside.
        Scenery {
            light: (GlowShape::Horizon, 95),
            through: 85,
            weather: (Weather::Embers, 42),
            by_day: Own::weather(Weather::Leaves),
            film: Film::Vignette,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 65),
            through: 88,
            scene: (Scene::Peaks, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 65),
            through: 88,
            scene: (Scene::Meadow, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 55),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "leaf",
        "wheat",
        "squirrel",
        "flame",
        "coffee",
        "umbrella",
        "trees",
        "croissant",
    ],
    stickers: &[
        &[
            stuck("leaf", Spot::BottomEnd, (-20, 20), 190)
                .turned(-30)
                .inked(Role::Accent, 34),
            stuck("leaf", Spot::BottomEnd, (160, 60), 92)
                .turned(40)
                .inked(Role::Second, 38),
        ],
        &[stuck("squirrel", Spot::BottomEnd, (28, 74), 130).inked(Role::Accent, 45)],
        &[stuck("coffee", Spot::BottomEnd, (-30, -40), 280)
            .turned(-6)
            .inked(Role::Accent, 18)],
        &[stuck("leaf", Spot::BottomStart, (-60, -50), 280)
            .turned(24)
            .inked(Role::Second, 20)
            .on(StickOn::Sidebar)],
    ],
};

/// Cherry trees in flower: a breath of pink, warm gray wood, thin lines and much air.
pub(super) const SAKURA: Family = Family {
    kin: Kin::Sakura,
    often: 9,
    dark: 26,
    stuck: 18,
    marked: 65,
    tags: &["spring", "soft"],
    bodies: &[
        Body::USUAL,
        body("Candara", ""),
        body("Corbel", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Petals and plum.
        Story {
            vivid: 85,
            days: &[Day::Paper, Day::Tinted],
            nights: &[Night::Rich, Night::Deep],
            ..story(tint(335, 34), tint(2, 22), tint(355, 155), tint(328, 95), tint(6, 115))
        },
        // A blue sky behind the branch.
        Story {
            vivid: 85,
            days: &[Day::Blend, Day::Tinted],
            nights: &[Night::Blend, Night::Deep],
            ..story(
                tint(262, 42),
                tint(232, 26),
                tint(356, 155),
                tint(350, 120),
                tint(2, 115),
            )
        },
        // Lanterns under the trees by night.
        Story {
            vivid: 90,
            nights: &[Night::Blend, Night::Deep],
            days: &[Day::Blend],
            ..story(
                tint(284, 46),
                tint(350, 22),
                tint(352, 145),
                tint(48, 130),
                tint(350, 115),
            )
        },
        // Moss, stone and a few petals.
        Story {
            vivid: 78,
            ..story(tint(150, 24), tint(112, 18), tint(152, 80), tint(0, 130), tint(2, 105))
        },
        // Matcha and rose.
        Story {
            vivid: 80,
            days: &[Day::Tinted, Day::Paper],
            ..story(
                tint(130, 26),
                tint(122, 32),
                tint(2, 140),
                tint(128, 105),
                tint(128, 95),
            )
        },
        // Old wood and blossom.
        Story {
            vivid: 78,
            days: &[Day::Paper, Day::Tinted],
            nights: &[Night::Inset, Night::Deep],
            ..story(tint(45, 24), tint(62, 24), tint(8, 145), tint(52, 95), tint(50, 95))
        },
    ],
    shapes: &[
        shapes(Corners::Round, SheetShape::Card, Lines::None, Depth::Soft, Marks::Fill),
        shapes(Corners::Soft, SheetShape::Open, Lines::Soft, Depth::Soft, Marks::Fill),
        Shapes {
            motion: Motion::Slow,
            ..shapes(
                Corners::Round,
                SheetShape::Joined,
                Lines::Soft,
                Depth::None,
                Marks::Line,
            )
        },
        Shapes {
            round: Rounds {
                rows: Some(Corners::Full),
                controls: Some(Corners::Full),
                bar: Some(Corners::Full),
                ..ALL_ALIKE
            },
            density: Density::Roomy,
            ..shapes(
                Corners::Round,
                SheetShape::Islands,
                Lines::None,
                Depth::Soft,
                Marks::Fill,
            )
        },
    ],
    files: &[
        files(Icons::Glint, Tones::Pastel, Strokes::Thin),
        files(Icons::Flat, Tones::Pastel, Strokes::Thin),
        files(Icons::Line, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Sketch, Tones::Pastel, Strokes::Thin).laid(Rows::Plain, Tiles::Card),
        files(Icons::Glass, Tones::Two, Strokes::Thin).laid(Rows::Plain, Tiles::Polaroid),
    ],
    headers: &[
        header("Candara", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, false, false),
        header("Sitka Text", HeadSize::Large, HeadAlign::Start, HeadCover::Scene)
            .topped(Address::Pill, Buttons::Windows),
        header("Corbel", HeadSize::Large, HeadAlign::Start, HeadCover::Wash)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Dots),
        header("Gabriola", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
        header("Ink Free", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Windows)
            .tabbed(TabsAt::Top)
            .with(true, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Lamp, 55),
            through: 88,
            scene: (Scene::Blossom, 95),
            weather: (Weather::Petals, 45),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 55),
            through: 88,
            scene: (Scene::Blossom, 95),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 60),
            through: 80,
            pattern: (Pattern::Waves, 70),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 70),
            through: 88,
            scene: (Scene::Blossom, 90),
            weather: (Weather::Petals, 40),
            by_night: Own::scene(Scene::Rooftops),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 60),
            through: 82,
            weather: (Weather::Petals, 50),
            ..Scenery::BARE
        },
    ],
    emblems: &["flower", "flower-2", "rose", "wind", "umbrella", "bird", "cherry"],
    stickers: &[
        &[stuck("flower", Spot::BottomStart, (-60, -56), 280)
            .turned(12)
            .inked(Role::Accent, 22)
            .on(StickOn::Sidebar)],
        &[
            stuck("flower", Spot::BottomEnd, (-26, 64), 170)
                .turned(-10)
                .inked(Role::Accent, 34),
            stuck("flower", Spot::BottomEnd, (130, 60), 90)
                .turned(14)
                .inked(Role::Second, 45),
        ],
        &[stuck("bird", Spot::BottomEnd, (36, 92), 100).inked(Role::Accent, 45)],
    ],
};
