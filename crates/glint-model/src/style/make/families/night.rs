//! What glows: a wet city, the sky after sunset, polar lights, space, an arcade and a terminal.

use super::super::super::{
    Address, BarAlign, BarEdge, BarFill, BarShape, BarWords, Buttons, Corners, Density, Depth, Film, GlassKind,
    GlassOn, GlowFrom, GlowShape, HeadAlign, HeadCase, HeadCover, HeadSize, HeadWeight, Icons, Lines, Marks, Motion,
    Names, Pattern, Role, Rounds, Rows, Scene, SheetShape, Spot, StickOn, Strokes, TabsAt, Tiles, Tones, Weather,
};
use super::super::cuts::{ALL_ALIKE, Own, Scenery, Shapes, files, header, shapes, toolbar};
use super::super::stickers::stuck;
use super::super::story::{Day, Night, Story, story, tint};
use super::{Body, Family, Kin, body};

/// A city by night through a wet window: deep blues, one warm light, glass icons and rain.
pub(super) const GLASS: Family = Family {
    kin: Kin::Glass,
    often: 11,
    dark: 100,
    stuck: 11,
    marked: 60,
    tags: &["night", "city"],
    bodies: &[Body::USUAL, body("Corbel", ""), body("Candara", "")],
    stories: &[
        // Midnight blue and lit windows.
        Story {
            noon: Some(tint(255, 130)),
            nights: &[Night::Deep, Night::Blend],
            ..story(
                tint(262, 48),
                tint(250, 18),
                tint(74, 145),
                tint(238, 120),
                tint(72, 125),
            )
        },
        // Violet and a pink sign.
        Story {
            nights: &[Night::Deep, Night::Blend],
            ..story(
                tint(294, 52),
                tint(305, 20),
                tint(350, 170),
                tint(278, 150),
                tint(325, 130),
            )
        },
        // Teal and street lamps.
        Story {
            noon: Some(tint(215, 95)),
            nights: &[Night::Deep, Night::Rich],
            ..story(
                tint(218, 42),
                tint(210, 16),
                tint(62, 160),
                tint(196, 115),
                tint(66, 140),
            )
        },
        // Indigo and ice.
        Story {
            nights: &[Night::Deep, Night::Inset],
            ..story(
                tint(276, 52),
                tint(262, 16),
                tint(222, 115),
                tint(298, 130),
                tint(240, 90),
            )
        },
        // Plum and old gold.
        Story {
            noon: Some(tint(338, 120)),
            nights: &[Night::Blend, Night::Deep],
            ..story(
                tint(328, 42),
                tint(335, 18),
                tint(84, 135),
                tint(352, 130),
                tint(76, 120),
            )
        },
        // Bottle green and a taxi.
        Story {
            noon: Some(tint(165, 95)),
            nights: &[Night::Deep, Night::Inset],
            ..story(
                tint(172, 38),
                tint(165, 16),
                tint(92, 150),
                tint(178, 100),
                tint(150, 95),
            )
        },
    ],
    shapes: &[
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Deep,
            Marks::Fill,
        )
        .of_glass(GlassOn::All, GlassKind::Soft),
        shapes(Corners::Round, SheetShape::Card, Lines::None, Depth::Deep, Marks::Fill)
            .of_glass(GlassOn::All, GlassKind::Thick),
        shapes(Corners::Soft, SheetShape::Open, Lines::Soft, Depth::Deep, Marks::Fill)
            .of_glass(GlassOn::Floats, GlassKind::Soft),
        Shapes {
            round: Rounds {
                controls: Some(Corners::Full),
                tabs: Some(Corners::Full),
                bar: Some(Corners::Full),
                ..ALL_ALIKE
            },
            ..shapes(
                Corners::Round,
                SheetShape::Joined,
                Lines::Soft,
                Depth::Soft,
                Marks::Fill,
            )
        },
        shapes(
            Corners::Soft,
            SheetShape::Islands,
            Lines::None,
            Depth::Soft,
            Marks::Outline,
        ),
    ],
    files: &[
        files(Icons::Glass, Tones::Kinds, Strokes::Regular),
        files(Icons::Glass, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Line, Tones::Two, Strokes::Thin),
        files(Icons::Glint, Tones::Kinds, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
        files(Icons::Neon, Tones::Two, Strokes::Thin),
    ],
    headers: &[
        header("", HeadSize::Large, HeadAlign::Start, HeadCover::None).topped(Address::Pill, Buttons::Windows),
        header("Corbel", HeadSize::Large, HeadAlign::Center, HeadCover::Wash).topped(Address::Pill, Buttons::Dots),
        header("Candara", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, true, false),
        header("Bahnschrift", HeadSize::Regular, HeadAlign::Start, HeadCover::Scene)
            .topped(Address::Pill, Buttons::Windows),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::End, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Horizon, 75),
            through: 88,
            scene: (Scene::City, 90),
            weather: (Weather::Rain, 45),
            by_day: Own::scene(Scene::Rooftops),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 70),
            through: 88,
            scene: (Scene::Rooftops, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 80),
            through: 85,
            scene: (Scene::City, 90),
            ..Scenery::BARE
        },
        // Nothing but the glass and what runs down on it.
        Scenery {
            light: (GlowShape::Whole, 70),
            through: 85,
            weather: (Weather::Rain, 55),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 85),
            through: 80,
            ..Scenery::BARE
        },
    ],
    emblems: &["moon", "moon-star", "umbrella", "cloud-rain", "lamp", "cat", "martini"],
    stickers: &[
        &[stuck("moon-star", Spot::TopEnd, (-30, 58), 240)
            .turned(-10)
            .inked(Role::Accent, 20)],
        &[stuck("umbrella", Spot::BottomEnd, (-26, -20), 280)
            .turned(16)
            .inked(Role::Second, 22)],
        &[stuck("cat", Spot::BottomEnd, (20, 84), 120).inked(Role::Accent, 40)],
    ],
};

/// The sky after the sun is gone: windows that go from one color to another, thin signs and large calm names.
pub(super) const DUSK: Family = Family {
    kin: Kin::Dusk,
    often: 11,
    dark: 72,
    stuck: 11,
    marked: 55,
    tags: &["gradient", "evening"],
    bodies: &[
        Body::USUAL,
        body("Corbel", ""),
        body("Candara", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Violet into rose.
        Story {
            flows: true,
            nights: &[Night::Blend, Night::Rich],
            days: &[Day::Blend],
            ..story(
                tint(296, 66),
                tint(310, 26),
                tint(352, 165),
                tint(38, 160),
                tint(22, 130),
            )
        },
        // Navy into magenta.
        Story {
            flows: true,
            nights: &[Night::Blend, Night::Deep],
            days: &[Day::Blend, Day::Tinted],
            ..story(
                tint(268, 62),
                tint(255, 22),
                tint(335, 185),
                tint(300, 175),
                tint(340, 130),
            )
        },
        // Plum into orange.
        Story {
            flows: true,
            noon: Some(tint(28, 165)),
            nights: &[Night::Blend],
            days: &[Day::Blend],
            ..story(tint(332, 56), tint(35, 28), tint(48, 160), tint(12, 170), tint(55, 135))
        },
        // Teal into peach.
        Story {
            nights: &[Night::Blend, Night::Rich],
            days: &[Day::Blend],
            noon: Some(tint(205, 95)),
            ..story(
                tint(212, 48),
                tint(200, 22),
                tint(46, 130),
                tint(24, 120),
                tint(52, 125),
            )
        },
        // Indigo into lilac.
        Story {
            flows: true,
            nights: &[Night::Blend, Night::Rich],
            days: &[Day::Blend, Day::Tinted],
            ..story(
                tint(278, 66),
                tint(285, 26),
                tint(306, 140),
                tint(255, 140),
                tint(300, 105),
            )
        },
        // Burgundy into amber.
        Story {
            flows: true,
            noon: Some(tint(15, 150)),
            nights: &[Night::Blend, Night::Deep],
            days: &[Day::Blend],
            ..story(tint(8, 54), tint(40, 26), tint(70, 145), tint(28, 170), tint(64, 130))
        },
        // The last blue, with one star in it.
        Story {
            noon: Some(tint(250, 130)),
            nights: &[Night::Blend, Night::Rich],
            days: &[Day::Blend],
            ..story(
                tint(250, 62),
                tint(235, 24),
                tint(82, 120),
                tint(218, 105),
                tint(235, 85),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Round, SheetShape::Open, Lines::None, Depth::Soft, Marks::Fill),
        shapes(Corners::Round, SheetShape::Card, Lines::None, Depth::Deep, Marks::Fill),
        shapes(
            Corners::Full,
            SheetShape::Islands,
            Lines::None,
            Depth::Deep,
            Marks::Fill,
        )
        .of_glass(GlassOn::Panels, GlassKind::Soft),
        Shapes {
            motion: Motion::Slow,
            ..shapes(Corners::Soft, SheetShape::Open, Lines::Soft, Depth::Soft, Marks::Line)
        },
        Shapes {
            density: Density::Roomy,
            ..shapes(Corners::Full, SheetShape::Card, Lines::None, Depth::Soft, Marks::Solid)
        },
    ],
    files: &[
        files(Icons::Glass, Tones::Two, Strokes::Thin),
        files(Icons::Flat, Tones::Pastel, Strokes::Thin),
        files(Icons::Line, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Glint, Tones::Kinds, Strokes::Thin),
        files(Icons::Glass, Tones::One, Strokes::Thin).laid(Rows::Plain, Tiles::Card),
    ],
    headers: &[
        header("Corbel", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(false, true, false),
        header("Candara", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Dots)
            .with(true, false, false),
        header("", HeadSize::Large, HeadAlign::Start, HeadCover::Card).topped(Address::Pill, Buttons::Dots),
        header("Constantia", HeadSize::Large, HeadAlign::Start, HeadCover::Scene)
            .topped(Address::Pill, Buttons::Windows),
        header("Gabriola", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Horizon, 90),
            through: 90,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 85),
            through: 90,
            scene: (Scene::Peaks, 80),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 70),
            through: 88,
            scene: (Scene::Clouds, 80),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Whole, 75),
            through: 88,
            scene: (Scene::Sea, 85),
            by_day: Own::scene(Scene::Clouds),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 90),
            through: 85,
            pattern: (Pattern::Stars, 55),
            by_day: Own {
                pattern: Some(Pattern::None),
                ..Own::NOTHING
            },
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 85),
            through: 76,
            scene: (Scene::Ribbons, 60),
            ..Scenery::BARE
        },
    ],
    emblems: &["sunset", "sun", "sunrise", "haze", "cloud-sun", "moon-star", "bird"],
    stickers: &[
        &[stuck("sunset", Spot::BottomEnd, (-40, -60), 300).inked(Role::Second, 26)],
        &[stuck("moon", Spot::TopEnd, (-40, 56), 260)
            .turned(-16)
            .inked(Role::Accent, 18)],
        &[stuck("sparkles", Spot::BottomEnd, (30, 90), 110).inked(Role::Accent, 40)],
        &[stuck("moon-star", Spot::TopEnd, (24, -30), 150)
            .inked(Role::Second, 34)
            .on(StickOn::Breakout)],
    ],
};

/// Lights over the snow: deep polar blues, green and violet curtains, glass and very little else.
pub(super) const AURORA: Family = Family {
    kin: Kin::Aurora,
    often: 9,
    dark: 88,
    stuck: 11,
    marked: 60,
    tags: &["winter", "night"],
    bodies: &[Body::USUAL, body("Corbel", ""), body("Bahnschrift", "")],
    stories: &[
        // Green and violet.
        Story {
            flows: false,
            nights: &[Night::Deep, Night::Blend],
            days: &[Day::Blend, Day::Paper],
            ..story(
                tint(245, 42),
                tint(225, 18),
                tint(162, 150),
                tint(300, 170),
                tint(172, 110),
            )
        },
        // Teal and magenta.
        Story {
            nights: &[Night::Blend, Night::Deep],
            days: &[Day::Blend],
            ..story(
                tint(262, 46),
                tint(205, 16),
                tint(188, 120),
                tint(330, 175),
                tint(196, 95),
            )
        },
        // Ice and green.
        Story {
            nights: &[Night::Deep, Night::Rich],
            days: &[Day::White, Day::Paper],
            noon: Some(tint(225, 115)),
            ..story(
                tint(236, 38),
                tint(222, 14),
                tint(208, 95),
                tint(158, 145),
                tint(212, 65),
            )
        },
        // Violet and pink over a green line.
        Story {
            flows: true,
            nights: &[Night::Deep, Night::Blend],
            days: &[Day::Blend],
            ..story(
                tint(280, 48),
                tint(290, 20),
                tint(312, 150),
                tint(350, 150),
                tint(168, 105),
            )
        },
        // A glacier by day.
        Story {
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted, Day::White],
            noon: Some(tint(243, 130)),
            ..story(
                tint(240, 46),
                tint(222, 24),
                tint(228, 110),
                tint(290, 120),
                tint(224, 75),
            )
        },
        // A lamp in a cabin.
        Story {
            nights: &[Night::Deep],
            days: &[Day::Paper],
            noon: Some(tint(170, 90)),
            ..story(
                tint(250, 38),
                tint(215, 14),
                tint(88, 120),
                tint(168, 130),
                tint(80, 100),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Round, SheetShape::Open, Lines::None, Depth::Deep, Marks::Fill),
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::None,
            Depth::Deep,
            Marks::Fill,
        )
        .of_glass(GlassOn::All, GlassKind::Clear),
        Shapes {
            motion: Motion::Slow,
            ..shapes(Corners::Soft, SheetShape::Card, Lines::Soft, Depth::Soft, Marks::Line)
        },
        shapes(
            Corners::Full,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Deep,
            Marks::Outline,
        ),
    ],
    files: &[
        files(Icons::Glass, Tones::Kinds, Strokes::Thin),
        files(Icons::Line, Tones::Two, Strokes::Thin),
        files(Icons::Glass, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Flat, Tones::Pastel, Strokes::Thin).laid(Rows::Plain, Tiles::Card),
    ],
    headers: &[
        header("Corbel", HeadSize::Large, HeadAlign::Start, HeadCover::None).topped(Address::Pill, Buttons::Windows),
        header("Bahnschrift", HeadSize::Large, HeadAlign::Center, HeadCover::Wash).topped(Address::Pill, Buttons::Dots),
        header("", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .cased(HeadCase::Lower)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, true, false),
        header("Corbel", HeadSize::Large, HeadAlign::Start, HeadCover::Scene).topped(Address::Pill, Buttons::Windows),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Whole, 90),
            through: 76,
            scene: (Scene::Ribbons, 60),
            weather: (Weather::Stars, 45),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 95),
            through: 90,
            scene: (Scene::Peaks, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Whole, 100),
            through: 88,
            pattern: (Pattern::Stars, 70),
            by_day: Own {
                pattern: Some(Pattern::None),
                weather: Some(Weather::Snow),
                ..Own::NOTHING
            },
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 90),
            through: 90,
            scene: (Scene::Forest, 85),
            weather: (Weather::Snow, 45),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 100),
            through: 85,
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "snowflake",
        "mountain-snow",
        "sparkles",
        "moon-star",
        "star",
        "tent",
        "wind",
    ],
    stickers: &[
        &[stuck("snowflake", Spot::TopEnd, (-80, 0), 300)
            .turned(15)
            .inked(Role::Accent, 20)],
        &[stuck("mountain-snow", Spot::BottomEnd, (-30, -30), 280).inked(Role::Second, 20)],
        &[
            stuck("star", Spot::BottomEnd, (-30, 70), 190)
                .turned(-10)
                .inked(Role::Accent, 26),
            stuck("star", Spot::BottomEnd, (150, 60), 90)
                .turned(12)
                .inked(Role::Second, 40),
        ],
    ],
};

/// Planets and instruments: black that is nearly blue, thin orbits, and names as they stand on a hull.
pub(super) const SPACE: Family = Family {
    kin: Kin::Space,
    often: 10,
    dark: 94,
    stuck: 21,
    marked: 75,
    tags: &["space", "night"],
    bodies: &[Body::USUAL, body("Bahnschrift", "Consolas"), body("", "Cascadia Mono")],
    stories: &[
        // Black and ice.
        Story {
            nights: &[Night::Black, Night::Deep],
            days: &[Day::White, Day::Inset],
            noon: Some(tint(250, 130)),
            ..story(tint(262, 24), tint(250, 8), tint(224, 95), tint(66, 120), tint(232, 65))
        },
        // Indigo and gold.
        Story {
            nights: &[Night::Deep, Night::Blend],
            noon: Some(tint(285, 150)),
            ..story(
                tint(281, 54),
                tint(290, 16),
                tint(86, 135),
                tint(292, 150),
                tint(80, 115),
            )
        },
        // Red dust and a pale blue dot.
        Story {
            nights: &[Night::Deep, Night::Rich],
            ..story(tint(32, 34), tint(45, 24), tint(42, 160), tint(200, 85), tint(48, 130))
        },
        // A nebula.
        Story {
            flows: true,
            nights: &[Night::Deep, Night::Blend],
            days: &[Day::Blend],
            ..story(
                tint(300, 54),
                tint(305, 20),
                tint(322, 175),
                tint(262, 160),
                tint(312, 125),
            )
        },
        // Rings of sand and a navy sky.
        Story {
            nights: &[Night::Deep, Night::Inset],
            noon: Some(tint(256, 120)),
            ..story(tint(256, 44), tint(80, 16), tint(76, 95), tint(248, 120), tint(74, 85))
        },
        // Mission control: white panels, blue and red.
        Story {
            nights: &[Night::Inset, Night::Deep],
            days: &[Day::Inset, Day::White],
            ..story(
                tint(245, 22),
                tint(240, 8),
                tint(260, 185),
                tint(28, 200),
                tint(240, 65),
            )
        },
        // Green instruments in the dark.
        Story {
            nights: &[Night::Black, Night::Deep],
            ..story(
                tint(185, 22),
                tint(180, 10),
                tint(158, 140),
                tint(210, 100),
                tint(172, 70),
            )
        },
    ],
    shapes: &[
        Shapes {
            motion: Motion::Slow,
            ..shapes(
                Corners::Soft,
                SheetShape::Joined,
                Lines::Soft,
                Depth::Soft,
                Marks::Outline,
            )
        },
        shapes(Corners::Round, SheetShape::Open, Lines::None, Depth::Soft, Marks::Fill),
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Deep,
            Marks::Fill,
        ),
        shapes(
            Corners::Slight,
            SheetShape::Islands,
            Lines::Clear,
            Depth::None,
            Marks::Line,
        ),
        Shapes {
            density: Density::Compact,
            ..shapes(
                Corners::Square,
                SheetShape::Joined,
                Lines::Clear,
                Depth::None,
                Marks::Outline,
            )
        },
    ],
    files: &[
        files(Icons::Line, Tones::Two, Strokes::Thin),
        files(Icons::Glass, Tones::Kinds, Strokes::Thin),
        files(Icons::Flat, Tones::Two, Strokes::Regular).named(Names::Folders),
        files(Icons::Glint, Tones::Kinds, Strokes::Thin).laid(Rows::Cards, Tiles::Card),
        files(Icons::Line, Tones::Ink, Strokes::Thin),
    ],
    headers: &[
        header("Bahnschrift", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Line, Buttons::Windows)
            .with(true, true, false),
        header("Bahnschrift", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .cased(HeadCase::Upper)
            .topped(Address::Pill, Buttons::Windows)
            .with(false, false, true),
        header("", HeadSize::Large, HeadAlign::Start, HeadCover::Scene).topped(Address::Pill, Buttons::Dots),
        header("Corbel", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .weighed(HeadWeight::Thin)
            .cased(HeadCase::Lower)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, true, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corners, 70),
            through: 92,
            scene: (Scene::Planets, 95),
            weather: (Weather::Stars, 50),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Whole, 90),
            through: 88,
            pattern: (Pattern::Stars, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 65),
            through: 90,
            scene: (Scene::Planets, 90),
            film: Film::Vignette,
            ..Scenery::BARE
        },
        // The ground of another planet.
        Scenery {
            light: (GlowShape::Horizon, 85),
            through: 90,
            scene: (Scene::Dunes, 85),
            pattern: (Pattern::Stars, 60),
            ..Scenery::BARE
        },
        // A chart of the sky.
        Scenery {
            light: (GlowShape::Corner, 45),
            through: 85,
            pattern: (Pattern::Crosses, 70),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "rocket",
        "orbit",
        "satellite",
        "telescope",
        "earth",
        "moon-star",
        "satellite-dish",
        "radar",
    ],
    stickers: &[
        &[stuck("rocket", Spot::BottomEnd, (30, 90), 150).inked(Role::Second, 55)],
        &[stuck("orbit", Spot::TopEnd, (-30, -60), 200)
            .inked(Role::Accent, 36)
            .on(StickOn::Head)],
        &[stuck("orbit", Spot::BottomEnd, (-80, -70), 320)
            .inked(Role::Accent, 30)
            .on(StickOn::Window)],
        &[stuck("satellite", Spot::TopEnd, (26, 60), 140)
            .turned(-12)
            .inked(Role::Accent, 42)],
        &[
            stuck("words:T-10", Spot::BottomEnd, (28, 66), 90).inked(Role::Accent, 45),
            stuck("rocket", Spot::BottomEnd, (50, 170), 130).inked(Role::Text, 22),
        ],
    ],
};

/// An arcade with its lights on: tubes of light, a violet dark, an old screen, and letters that shout.
pub(super) const ARCADE: Family = Family {
    kin: Kin::Arcade,
    often: 9,
    dark: 94,
    stuck: 26,
    marked: 80,
    tags: &["neon", "retro"],
    bodies: &[
        Body::USUAL,
        body("Bahnschrift", "Consolas"),
        body("", "Cascadia Code"),
        body("Trebuchet MS", "Consolas"),
    ],
    stories: &[
        // Magenta and cyan.
        Story {
            vivid: 130,
            flows: false,
            ink: Some(tint(310, 26)),
            nights: &[Night::Deep, Night::Blend],
            days: &[Day::Blend, Day::Tinted],
            ..story(
                tint(298, 62),
                tint(312, 30),
                tint(343, 230),
                tint(200, 140),
                tint(202, 130),
            )
        },
        // Lime and purple.
        Story {
            vivid: 130,
            nights: &[Night::Deep, Night::Black],
            days: &[Day::Tinted],
            noon: Some(tint(305, 200)),
            ..story(
                tint(292, 58),
                tint(300, 26),
                tint(130, 220),
                tint(312, 220),
                tint(312, 170),
            )
        },
        // Orange and violet.
        Story {
            vivid: 125,
            flows: true,
            nights: &[Night::Blend, Night::Deep],
            days: &[Day::Blend],
            noon: Some(tint(330, 200)),
            ..story(
                tint(302, 56),
                tint(330, 26),
                tint(50, 185),
                tint(350, 220),
                tint(55, 170),
            )
        },
        // Electric blue and hot pink.
        Story {
            vivid: 130,
            nights: &[Night::Deep, Night::Black],
            days: &[Day::Tinted, Day::Blend],
            ..story(
                tint(272, 62),
                tint(270, 24),
                tint(228, 150),
                tint(350, 220),
                tint(350, 185),
            )
        },
        // Red and yellow.
        Story {
            vivid: 130,
            nights: &[Night::Black, Night::Deep],
            days: &[Day::Tinted],
            ..story(tint(12, 40), tint(40, 26), tint(24, 215), tint(95, 170), tint(88, 160))
        },
        // Cyan on black, and one pink light.
        Story {
            vivid: 125,
            line: Some(tint(200, 80)),
            nights: &[Night::Black],
            days: &[Day::Tinted],
            ..story(
                tint(225, 34),
                tint(215, 22),
                tint(196, 145),
                tint(335, 215),
                tint(200, 125),
            )
        },
    ],
    shapes: &[
        shapes(
            Corners::Slight,
            SheetShape::Joined,
            Lines::Soft,
            Depth::Soft,
            Marks::Outline,
        ),
        shapes(
            Corners::Square,
            SheetShape::Islands,
            Lines::Clear,
            Depth::None,
            Marks::Outline,
        ),
        shapes(
            Corners::Round,
            SheetShape::Open,
            Lines::None,
            Depth::Soft,
            Marks::Outline,
        ),
        Shapes {
            motion: Motion::Quick,
            ..shapes(
                Corners::Slight,
                SheetShape::Card,
                Lines::Soft,
                Depth::Deep,
                Marks::Solid,
            )
        },
        Shapes {
            motion: Motion::Springy,
            ..shapes(
                Corners::Full,
                SheetShape::Islands,
                Lines::Clear,
                Depth::Soft,
                Marks::Outline,
            )
        },
    ],
    files: &[
        files(Icons::Neon, Tones::Kinds, Strokes::Regular),
        files(Icons::Neon, Tones::Two, Strokes::Regular).named(Names::Folders),
        files(Icons::Neon, Tones::Kinds, Strokes::Sharp).named(Names::Kinds),
        files(Icons::Pixel, Tones::Kinds, Strokes::Sharp),
        files(Icons::Glass, Tones::Kinds, Strokes::Regular).laid(Rows::Cards, Tiles::Card),
    ],
    headers: &[
        header("Bahnschrift", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Pill, Buttons::Windows),
        header("Impact", HeadSize::Poster, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Box, Buttons::Dots)
            .with(false, true, true),
        header("Bahnschrift", HeadSize::Large, HeadAlign::Center, HeadCover::Scene)
            .cased(HeadCase::Upper)
            .topped(Address::Pill, Buttons::Dots)
            .with(false, true, false),
        header("Bahnschrift", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .weighed(HeadWeight::Heavy)
            .cased(HeadCase::Upper)
            .tabbed(TabsAt::Top)
            .topped(Address::Line, Buttons::Windows)
            .with(false, false, true),
        header("Impact", HeadSize::Large, HeadAlign::Start, HeadCover::Card)
            .cased(HeadCase::Upper)
            .with(true, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Horizon, 100),
            through: 92,
            scene: (Scene::Sunset, 95),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 100),
            through: 85,
            pattern: (Pattern::Grid, 75),
            thread: Some(Role::Second),
            film: Film::Scan,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 95),
            through: 88,
            scene: (Scene::City, 95),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 100),
            through: 90,
            scene: (Scene::Sunset, 90),
            weather: (Weather::Stars, 40),
            film: Film::Scan,
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 90),
            through: 85,
            scene: (Scene::Circuit, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Whole, 85),
            through: 80,
            pattern: (Pattern::Honeycomb, 75),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "gamepad-2",
        "joystick",
        "ghost",
        "zap",
        "headphones",
        "cassette-tape",
        "trophy",
    ],
    stickers: &[
        &[stuck("ghost", Spot::BottomEnd, (30, 90), 130)
            .turned(8)
            .inked(Role::Second, 70)],
        &[stuck("gamepad-2", Spot::BottomEnd, (-30, 30), 230)
            .turned(-14)
            .inked(Role::Accent, 30)],
        &[stuck("words:1UP", Spot::BottomEnd, (28, 80), 90)
            .turned(-8)
            .inked(Role::Second, 75)],
        &[stuck("zap", Spot::BottomEnd, (-20, 20), 240)
            .turned(10)
            .inked(Role::Second, 26)],
    ],
};

/// Letters that glow on an old screen: one font for everything, sharp signs, lines across, and no shadow anywhere.
pub(super) const TERMINAL: Family = Family {
    kin: Kin::Terminal,
    often: 9,
    dark: 90,
    stuck: 22,
    marked: 80,
    tags: &["terminal", "retro"],
    bodies: &[
        body("Cascadia Mono", "Cascadia Mono"),
        body("Consolas", "Consolas"),
        body("Cascadia Code", "Cascadia Code"),
        body("Lucida Console", "Lucida Console"),
    ],
    stories: &[
        // Green phosphor.
        Story {
            vivid: 80,
            ink: Some(tint(148, 85)),
            nights: &[Night::Black, Night::Deep],
            days: &[Day::Paper],
            ..story(
                tint(152, 22),
                tint(135, 18),
                tint(148, 210),
                tint(118, 160),
                tint(148, 170),
            )
        },
        // Amber phosphor.
        Story {
            vivid: 80,
            ink: Some(tint(78, 85)),
            noon: Some(tint(52, 120)),
            nights: &[Night::Black, Night::Deep],
            days: &[Day::Paper],
            ..story(tint(68, 20), tint(85, 22), tint(72, 160), tint(48, 165), tint(75, 150))
        },
        // The cool screens of a bank.
        Story {
            vivid: 90,
            ink: Some(tint(212, 50)),
            nights: &[Night::Black, Night::Deep],
            days: &[Day::White],
            ..story(
                tint(240, 26),
                tint(225, 10),
                tint(205, 130),
                tint(158, 150),
                tint(205, 110),
            )
        },
        // White and yellow on blue.
        Story {
            vivid: 105,
            ink: Some(tint(250, 14)),
            noon: Some(tint(264, 180)),
            nights: &[Night::Rich],
            days: &[Day::Paper],
            ..story(
                tint(266, 130),
                tint(255, 14),
                tint(102, 150),
                tint(205, 125),
                tint(102, 135),
            )
        },
        // Magenta and cyan, and no more colors than that.
        Story {
            vivid: 115,
            ink: Some(tint(320, 10)),
            nights: &[Night::Black],
            days: &[Day::White],
            ..story(
                tint(310, 14),
                tint(310, 8),
                tint(332, 220),
                tint(200, 140),
                tint(200, 135),
            )
        },
        // A ship at red alert.
        Story {
            vivid: 75,
            ink: Some(tint(35, 60)),
            nights: &[Night::Black, Night::Deep],
            days: &[Day::Paper],
            ..story(tint(22, 26), tint(40, 18), tint(28, 200), tint(62, 160), tint(35, 160))
        },
        // A gray screen and a green prompt.
        Story {
            vivid: 95,
            nights: &[Night::Deep, Night::Inset],
            days: &[Day::White, Day::Inset],
            ..story(
                tint(260, 12),
                tint(250, 7),
                tint(152, 150),
                tint(230, 130),
                tint(235, 100),
            )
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
            SheetShape::Open,
            Lines::Soft,
            Depth::None,
            Marks::Outline,
        ),
        Shapes {
            density: Density::Compact,
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Islands,
                Lines::Clear,
                Depth::None,
                Marks::Solid,
            )
        },
        Shapes {
            density: Density::Compact,
            motion: Motion::Quick,
            ..shapes(
                Corners::Slight,
                SheetShape::Joined,
                Lines::Soft,
                Depth::None,
                Marks::Line,
            )
        },
    ],
    files: &[
        files(Icons::Line, Tones::One, Strokes::Sharp),
        files(Icons::Line, Tones::Kinds, Strokes::Sharp).named(Names::Kinds),
        files(Icons::Pixel, Tones::One, Strokes::Sharp),
        files(Icons::Line, Tones::Ink, Strokes::Sharp).striped(),
        files(Icons::Line, Tones::Two, Strokes::Sharp).named(Names::Folders),
    ],
    headers: &[
        header("", HeadSize::Small, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Lower)
            .topped(Address::Plain, Buttons::Windows)
            .with(true, false, false),
        header("", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Lower)
            .topped(Address::Line, Buttons::Windows)
            .with(false, false, false),
        header("", HeadSize::Regular, HeadAlign::Start, HeadCover::Block)
            .cased(HeadCase::Upper)
            .topped(Address::Line, Buttons::Windows)
            .tabbed(TabsAt::Title)
            .with(false, true, false),
        header("Courier New", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Upper)
            .topped(Address::Plain, Buttons::Windows)
            .with(true, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Ink).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Accent).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Lamp, 45),
            film: Film::Scan,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 25),
            through: 85,
            weather: (Weather::Code, 40),
            by_day: Own::weather(Weather::None),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 40,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 40),
            through: 80,
            pattern: (Pattern::Lines, 60),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 30),
            through: 85,
            scene: (Scene::Circuit, 80),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 20),
            from: GlowFrom::Accent,
            through: 80,
            pattern: (Pattern::Dots, 60),
            film: Film::Scan,
            ..Scenery::BARE
        },
    ],
    emblems: &["terminal", "square-terminal", "binary", "cpu", "hash", "braces", "bug"],
    stickers: &[
        &[stuck("words:>_", Spot::BottomEnd, (-20, -10), 280).inked(Role::Accent, 18)],
        &[stuck("words:READY.", Spot::BottomEnd, (28, 66), 90).inked(Role::Accent, 34)],
        &[stuck("bug", Spot::BottomEnd, (40, 90), 90)
            .turned(34)
            .inked(Role::Accent, 45)],
        &[stuck("words:0101", Spot::BottomEnd, (-10, -20), 200).inked(Role::Accent, 15)],
    ],
};
