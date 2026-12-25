//! What people have and love: sweets, blue china, records, a holiday, stationery and an old computer.

use super::super::super::{
    Address, BarAlign, BarEdge, BarFill, BarShape, BarWords, Buttons, Corners, Density, Depth, Film, GlowFrom,
    GlowShape, HeadAlign, HeadCase, HeadCover, HeadSize, HeadWeight, Icons, Lines, Marks, Motion, Names, Pattern, Role,
    Rounds, Rows, Scene, SheetShape, Spot, StickOn, Strokes, TabsAt, Tiles, Tones, Weather,
};
use super::super::cuts::{ALL_ALIKE, Scenery, Shapes, files, header, shapes, toolbar};
use super::super::stickers::stuck;
use super::super::story::{Cloth, Day, Night, Parts, Story, story, tint};
use super::{Body, Family, Kin, body};
use crate::store::TextWeight;

/// A sweet shop: everything round, pastel, on springs.
pub(super) const CANDY: Family = Family {
    kin: Kin::Candy,
    often: 9,
    dark: 20,
    stuck: 30,
    marked: 75,
    tags: &["sweet", "playful"],
    bodies: &[
        Body::USUAL,
        body("Trebuchet MS", ""),
        body("Candara", ""),
        Body::USUAL.heavy(TextWeight::Semibold),
    ],
    stories: &[
        // Strawberry and mint.
        Story {
            vivid: 105,
            days: &[Day::Tinted, Day::Paper],
            nights: &[Night::Rich],
            parts: Parts {
                toolbar: Cloth::Pale,
                ..Parts::PLAIN
            },
            ..story(tint(350, 44), tint(6, 30), tint(8, 200), tint(168, 115), tint(12, 140))
        },
        // Bubble gum and sky.
        Story {
            vivid: 105,
            flows: true,
            days: &[Day::Blend, Day::Tinted],
            nights: &[Night::Rich, Night::Blend],
            ..story(
                tint(330, 50),
                tint(345, 32),
                tint(350, 195),
                tint(300, 160),
                tint(345, 145),
            )
        },
        // Lemon and coral.
        Story {
            vivid: 105,
            days: &[Day::Tinted, Day::Bold],
            bold: Some(tint(98, 135)),
            nights: &[Night::Rich],
            ..story(tint(30, 34), tint(98, 44), tint(24, 175), tint(170, 105), tint(90, 140))
        },
        // Grape and lime.
        Story {
            vivid: 105,
            days: &[Day::Tinted, Day::Paper],
            nights: &[Night::Rich, Night::Deep],
            ..story(
                tint(302, 56),
                tint(305, 32),
                tint(302, 185),
                tint(125, 160),
                tint(300, 130),
            )
        },
        // Peach and lavender.
        Story {
            vivid: 95,
            days: &[Day::Blend, Day::Tinted],
            nights: &[Night::Rich],
            parts: Parts {
                toolbar: Cloth::Pale,
                ..Parts::PLAIN
            },
            ..story(tint(20, 40), tint(48, 36), tint(32, 165), tint(305, 120), tint(45, 130))
        },
        // Cotton candy.
        Story {
            vivid: 95,
            flows: true,
            days: &[Day::Blend],
            nights: &[Night::Blend, Night::Rich],
            ..story(
                tint(310, 48),
                tint(338, 36),
                tint(328, 175),
                tint(262, 150),
                tint(230, 105),
            )
        },
        // Pistachio and raspberry.
        Story {
            vivid: 95,
            days: &[Day::Tinted, Day::Paper],
            nights: &[Night::Rich],
            ..story(
                tint(140, 34),
                tint(135, 34),
                tint(2, 180),
                tint(140, 120),
                tint(136, 110),
            )
        },
    ],
    shapes: &[
        Shapes {
            motion: Motion::Springy,
            ..shapes(Corners::Full, SheetShape::Card, Lines::None, Depth::Soft, Marks::Fill)
        },
        Shapes {
            motion: Motion::Springy,
            ..shapes(
                Corners::Full,
                SheetShape::Islands,
                Lines::None,
                Depth::Soft,
                Marks::Solid,
            )
        },
        shapes(
            Corners::Round,
            SheetShape::Joined,
            Lines::None,
            Depth::Soft,
            Marks::Fill,
        ),
        Shapes {
            density: Density::Roomy,
            motion: Motion::Springy,
            ..shapes(
                Corners::Full,
                SheetShape::Islands,
                Lines::Soft,
                Depth::None,
                Marks::Outline,
            )
        },
        // A sticker sheet: soft colors with a hard edge.
        Shapes {
            motion: Motion::Springy,
            ..shapes(Corners::Full, SheetShape::Card, Lines::Bold, Depth::Hard, Marks::Solid)
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Pastel, Strokes::Thick),
        files(Icons::Glint, Tones::Pastel, Strokes::Regular),
        files(Icons::Glass, Tones::Pastel, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
        files(Icons::Flat, Tones::Kinds, Strokes::Thick).laid(Rows::Cards, Tiles::Card),
        files(Icons::Sketch, Tones::Pastel, Strokes::Thick).named(Names::Folders),
    ],
    headers: &[
        header("Trebuchet MS", HeadSize::Large, HeadAlign::Center, HeadCover::Card)
            .topped(Address::Pill, Buttons::Dots)
            .with(true, false, false),
        header("Segoe Print", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Dots)
            .with(true, true, false),
        header("MV Boli", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .topped(Address::Pill, Buttons::Dots)
            .with(false, true, true),
        header("Trebuchet MS", HeadSize::Huge, HeadAlign::Start, HeadCover::Wash)
            .weighed(HeadWeight::Heavy)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Windows)
            .with(false, true, false),
        header("Comic Sans MS", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Dots)
            .with(true, true, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corners, 70),
            through: 75,
            pattern: (Pattern::Dots, 75),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 60),
            through: 85,
            scene: (Scene::Clouds, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 75),
            through: 75,
            pattern: (Pattern::Confetti, 70),
            ..Scenery::BARE
        },
        // A gingham cloth.
        Scenery {
            light: (GlowShape::Corner, 40),
            through: 45,
            pattern: (Pattern::Checks, 85),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Whole, 60),
            through: 80,
            weather: (Weather::Bubbles, 40),
            ..Scenery::BARE
        },
        // Honey.
        Scenery {
            light: (GlowShape::Lamp, 60),
            through: 75,
            pattern: (Pattern::Honeycomb, 80),
            thread: Some(Role::Folder),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "candy",
        "lollipop",
        "ice-cream-cone",
        "cake-slice",
        "cherry",
        "heart",
        "popsicle",
        "donut",
        "cookie",
    ],
    stickers: &[
        &[stuck("lollipop", Spot::BottomEnd, (-24, -20), 240)
            .turned(18)
            .inked(Role::Accent, 32)],
        &[
            stuck("heart", Spot::BottomEnd, (-24, 62), 170)
                .turned(-12)
                .inked(Role::Accent, 45),
            stuck("heart", Spot::BottomEnd, (130, 64), 90)
                .turned(14)
                .inked(Role::Second, 60),
        ],
        &[stuck("ice-cream-cone", Spot::BottomEnd, (24, 72), 180)
            .turned(12)
            .inked(Role::Accent, 55)],
        &[stuck("cherry", Spot::BottomEnd, (-20, 10), 210)
            .turned(-10)
            .inked(Role::Accent, 36)],
        &[stuck("🍓", Spot::BottomEnd, (30, 84), 110)
            .turned(-14)
            .inked(Role::Accent, 100)],
        &[stuck("🍭", Spot::BottomEnd, (-34, -30), 120)
            .turned(16)
            .inked(Role::Accent, 100)
            .on(StickOn::Top)],
    ],
};

/// Blue painted on white: one deep color, thin lines, names in the middle and much air.
pub(super) const PORCELAIN: Family = Family {
    kin: Kin::Porcelain,
    often: 9,
    dark: 14,
    stuck: 16,
    marked: 65,
    tags: &["elegant", "calm"],
    bodies: &[
        Body::USUAL,
        body("Candara", ""),
        body("Palatino Linotype", ""),
        body("Calibri", ""),
    ],
    stories: &[
        // Cobalt.
        Story {
            vivid: 72,
            ink: Some(tint(266, 70)),
            line: Some(tint(256, 70)),
            days: &[Day::White, Day::Paper],
            nights: &[Night::Rich, Night::Deep],
            ..story(
                tint(264, 72),
                tint(248, 10),
                tint(263, 190),
                tint(238, 115),
                tint(255, 120),
            )
        },
        // Cobalt, and cracks filled with gold.
        Story {
            vivid: 75,
            ink: Some(tint(266, 60)),
            days: &[Day::White, Day::Paper],
            nights: &[Night::Rich, Night::Deep],
            ..story(tint(264, 62), tint(80, 8), tint(263, 165), tint(82, 115), tint(82, 105))
        },
        // Celadon and iron.
        Story {
            vivid: 70,
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(185, 28), tint(168, 22), tint(182, 75), tint(45, 95), tint(168, 60))
        },
        // Blush, with a blue rim.
        Story {
            vivid: 78,
            line: Some(tint(15, 50)),
            days: &[Day::Paper, Day::White],
            ..story(tint(350, 28), tint(18, 16), tint(262, 140), tint(8, 115), tint(12, 100))
        },
        // White, ink, and a red seal.
        Story {
            vivid: 66,
            days: &[Day::White, Day::Paper],
            nights: &[Night::Black, Night::Deep],
            marker: Some(tint(28, 150)),
            ..story(tint(250, 14), tint(85, 10), tint(28, 185), tint(250, 45), tint(80, 30))
        },
        // The blue is all round.
        Story {
            vivid: 72,
            ink: Some(tint(266, 50)),
            days: &[Day::Turned],
            nights: &[Night::Rich],
            bold: Some(tint(264, 150)),
            ..story(
                tint(264, 80),
                tint(245, 8),
                tint(262, 185),
                tint(230, 100),
                tint(250, 110),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Round, SheetShape::Card, Lines::Soft, Depth::Soft, Marks::Fill),
        Shapes {
            density: Density::Roomy,
            ..shapes(Corners::Soft, SheetShape::Joined, Lines::Soft, Depth::None, Marks::Line)
        },
        shapes(
            Corners::Full,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Soft,
            Marks::Fill,
        ),
        shapes(
            Corners::Round,
            SheetShape::Open,
            Lines::Soft,
            Depth::None,
            Marks::Outline,
        ),
        Shapes {
            motion: Motion::Slow,
            ..shapes(
                Corners::Slight,
                SheetShape::Card,
                Lines::Clear,
                Depth::None,
                Marks::Outline,
            )
        },
    ],
    files: &[
        files(Icons::Line, Tones::Two, Strokes::Thin).named(Names::Folders),
        files(Icons::Flat, Tones::One, Strokes::Thin),
        files(Icons::Flat, Tones::Two, Strokes::Windows).laid(Rows::Ruled, Tiles::Shelf),
        files(Icons::Sketch, Tones::One, Strokes::Thin).laid(Rows::Plain, Tiles::Card),
        files(Icons::Glass, Tones::One, Strokes::Thin),
    ],
    headers: &[
        header("Georgia", HeadSize::Large, HeadAlign::Center, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, false, false),
        header(
            "Palatino Linotype",
            HeadSize::Large,
            HeadAlign::Center,
            HeadCover::Scene,
        )
        .topped(Address::Pill, Buttons::Windows)
        .with(false, true, false),
        header("Constantia", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Windows)
            .with(false, false, true),
        header("Sitka Text", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Lower)
            .topped(Address::Line, Buttons::Windows)
            .with(false, true, false),
        header("Gabriola", HeadSize::Huge, HeadAlign::Center, HeadCover::None)
            .topped(Address::Plain, Buttons::Dots)
            .with(false, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 35),
            through: 85,
            scene: (Scene::Blossom, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 25),
            through: 75,
            pattern: (Pattern::Waves, 85),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 40),
            through: 85,
            scene: (Scene::Ribbons, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 40),
            through: 85,
            scene: (Scene::Sea, 85),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 25),
            through: 78,
            pattern: (Pattern::Leaves, 80),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 35),
            ..Scenery::BARE
        },
    ],
    emblems: &["amphora", "flower", "fish", "bird", "flower-2", "feather"],
    stickers: &[
        &[stuck("amphora", Spot::BottomEnd, (-26, -20), 280).inked(Role::Accent, 18)],
        &[
            stuck("fish", Spot::BottomEnd, (26, 60), 140)
                .turned(-12)
                .inked(Role::Accent, 34),
            stuck("fish", Spot::BottomEnd, (170, 110), 90)
                .turned(-4)
                .inked(Role::Second, 40),
        ],
        &[stuck("flower-2", Spot::BottomEnd, (-20, -20), 270)
            .turned(-8)
            .inked(Role::Accent, 20)],
    ],
};

/// A record player and a brown sofa: mustard, orange and avocado, wide bands, and everything as round as it gets.
pub(super) const VINYL: Family = Family {
    kin: Kin::Vinyl,
    often: 9,
    dark: 52,
    stuck: 29,
    marked: 75,
    tags: &["seventies", "warm"],
    bodies: &[
        Body::USUAL,
        body("Trebuchet MS", ""),
        body("Candara", ""),
        body("Corbel", ""),
    ],
    stories: &[
        // Chocolate, mustard and orange.
        Story {
            vivid: 88,
            noon: Some(tint(42, 145)),
            nights: &[Night::Deep, Night::Rich],
            days: &[Day::Tinted, Day::Paper],
            ..story(tint(50, 34), tint(82, 40), tint(82, 145), tint(42, 165), tint(74, 135))
        },
        // Cream, burnt orange and teal.
        Story {
            vivid: 88,
            days: &[Day::Tinted, Day::Paper],
            nights: &[Night::Rich, Night::Deep],
            parts: Parts {
                toolbar: Cloth::Warm,
                ..Parts::PLAIN
            },
            ..story(tint(42, 32), tint(86, 38), tint(43, 165), tint(192, 85), tint(68, 135))
        },
        // Avocado and gold.
        Story {
            vivid: 80,
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted],
            ..story(
                tint(118, 36),
                tint(108, 40),
                tint(112, 125),
                tint(78, 140),
                tint(86, 135),
            )
        },
        // Plum and tangerine.
        Story {
            vivid: 90,
            noon: Some(tint(35, 160)),
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted, Day::Blend],
            ..story(
                tint(342, 44),
                tint(45, 34),
                tint(52, 165),
                tint(355, 140),
                tint(60, 145),
            )
        },
        // Teal and mustard.
        Story {
            vivid: 88,
            noon: Some(tint(198, 90)),
            nights: &[Night::Rich, Night::Deep],
            days: &[Day::Tinted],
            ..story(tint(204, 42), tint(88, 36), tint(86, 145), tint(42, 155), tint(84, 135))
        },
        // A mustard wall.
        Story {
            vivid: 88,
            days: &[Day::Bold],
            nights: &[Night::Rich],
            bold: Some(tint(80, 135)),
            ink: Some(tint(45, 45)),
            ..story(tint(45, 34), tint(82, 28), tint(30, 160), tint(195, 90), tint(70, 135))
        },
        // Dark wood round a cream label.
        Story {
            vivid: 85,
            days: &[Day::Turned],
            nights: &[Night::Inset],
            bold: Some(tint(48, 60)),
            ..story(tint(48, 34), tint(82, 28), tint(42, 160), tint(82, 135), tint(72, 135))
        },
    ],
    shapes: &[
        shapes(Corners::Full, SheetShape::Card, Lines::None, Depth::Soft, Marks::Solid),
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::None,
            Depth::Soft,
            Marks::Fill,
        ),
        shapes(
            Corners::Round,
            SheetShape::Joined,
            Lines::Soft,
            Depth::None,
            Marks::Solid,
        ),
        shapes(Corners::Full, SheetShape::Open, Lines::None, Depth::Soft, Marks::Fill),
        Shapes {
            round: Rounds {
                sheet: Some(Corners::Slight),
                panels: Some(Corners::Soft),
                ..ALL_ALIKE
            },
            ..shapes(Corners::Full, SheetShape::Card, Lines::None, Depth::Deep, Marks::Fill)
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Kinds, Strokes::Thick),
        files(Icons::Flat, Tones::Two, Strokes::Thick),
        files(Icons::Flat, Tones::Muted, Strokes::Regular).laid(Rows::Plain, Tiles::Shelf),
        files(Icons::Glint, Tones::Two, Strokes::Regular).laid(Rows::Plain, Tiles::Card),
        files(Icons::Flat, Tones::Two, Strokes::Regular).laid(Rows::Cards, Tiles::Card),
    ],
    headers: &[
        header("Trebuchet MS", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Dots)
            .with(false, true, false),
        header("Candara", HeadSize::Large, HeadAlign::Center, HeadCover::Block)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, false, false),
        header("Corbel", HeadSize::Huge, HeadAlign::Start, HeadCover::Card)
            .cased(HeadCase::Lower)
            .topped(Address::Pill, Buttons::Dots)
            .with(false, true, false),
        header("Georgia", HeadSize::Large, HeadAlign::Start, HeadCover::Scene).topped(Address::Pill, Buttons::Windows),
        header("Trebuchet MS", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .tabbed(TabsAt::Top)
            .with(true, false, true),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Ink),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 45),
            through: 85,
            scene: (Scene::Ribbons, 95),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Horizon, 55),
            through: 82,
            scene: (Scene::Rays, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corners, 55),
            through: 75,
            scene: (Scene::Shapes, 90),
            film: Film::Grain,
            ..Scenery::BARE
        },
        // The wallpaper of the hall.
        Scenery {
            light: (GlowShape::Lamp, 60),
            through: 70,
            pattern: (Pattern::Honeycomb, 85),
            thread: Some(Role::Accent),
            film: Film::Vignette,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 70),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "disc-3",
        "turntable",
        "music",
        "boom-box",
        "headphones",
        "guitar",
        "mic-vocal",
        "disc-album",
        "martini",
    ],
    stickers: &[
        // A record half out of its sleeve.
        &[stuck("disc-3", Spot::BottomEnd, (-140, -100), 320).inked(Role::Accent, 34)],
        &[stuck("disc-3", Spot::TopEnd, (-40, -60), 220)
            .inked(Role::Accent, 34)
            .on(StickOn::Breakout)],
        &[stuck("cassette-tape", Spot::BottomEnd, (26, 78), 150)
            .turned(-10)
            .inked(Role::Accent, 60)],
        &[stuck("guitar", Spot::BottomEnd, (-10, 10), 260)
            .turned(8)
            .inked(Role::Second, 34)],
        &[stuck("headphones", Spot::BottomEnd, (28, 82), 140)
            .turned(10)
            .inked(Role::Second, 55)],
    ],
};

/// White walls by the sea at noon: azure, lemon and terracotta, prints for the tiles, and the sun in a corner.
pub(super) const RIVIERA: Family = Family {
    kin: Kin::Riviera,
    often: 9,
    dark: 12,
    stuck: 24,
    marked: 70,
    tags: &["summer", "bright"],
    bodies: &[
        Body::USUAL,
        body("Corbel", ""),
        body("Trebuchet MS", ""),
        body("Candara", ""),
    ],
    stories: &[
        // A white wall, azure and lemons.
        Story {
            vivid: 105,
            days: &[Day::White, Day::Paper],
            nights: &[Night::Rich, Night::Blend],
            ..story(
                tint(250, 54),
                tint(95, 12),
                tint(247, 165),
                tint(95, 170),
                tint(88, 150),
            )
        },
        // A lemon awning.
        Story {
            vivid: 105,
            days: &[Day::White, Day::Bold],
            nights: &[Night::Rich],
            bold: Some(tint(100, 145)),
            parts: Parts {
                title: Cloth::Bold,
                ..Parts::PLAIN
            },
            ..story(
                tint(252, 50),
                tint(100, 36),
                tint(252, 170),
                tint(30, 160),
                tint(240, 120),
            )
        },
        // Terracotta roofs over the sea.
        Story {
            vivid: 98,
            days: &[Day::Paper, Day::Tinted],
            nights: &[Night::Rich, Night::Deep],
            ..story(
                tint(230, 44),
                tint(55, 26),
                tint(38, 160),
                tint(220, 115),
                tint(62, 125),
            )
        },
        // A pink house and turquoise shutters.
        Story {
            vivid: 98,
            days: &[Day::Tinted, Day::Blend],
            nights: &[Night::Rich],
            ..story(tint(200, 42), tint(12, 34), tint(196, 100), tint(8, 140), tint(16, 120))
        },
        // Olives and a cobalt door.
        Story {
            vivid: 92,
            days: &[Day::Paper, Day::Tinted],
            nights: &[Night::Deep, Night::Rich],
            ..story(
                tint(262, 48),
                tint(108, 20),
                tint(262, 180),
                tint(118, 115),
                tint(108, 105),
            )
        },
        // The sea all round a white deck.
        Story {
            vivid: 100,
            days: &[Day::Turned, Day::Bold],
            nights: &[Night::Rich],
            bold: Some(tint(243, 125)),
            ..story(
                tint(246, 60),
                tint(230, 10),
                tint(244, 160),
                tint(95, 165),
                tint(92, 150),
            )
        },
        // Watermelon.
        Story {
            vivid: 105,
            days: &[Day::Tinted, Day::Paper],
            nights: &[Night::Rich],
            ..story(
                tint(155, 36),
                tint(150, 24),
                tint(16, 190),
                tint(152, 135),
                tint(20, 140),
            )
        },
    ],
    shapes: &[
        shapes(Corners::Round, SheetShape::Card, Lines::Soft, Depth::Soft, Marks::Fill),
        shapes(
            Corners::Soft,
            SheetShape::Joined,
            Lines::Soft,
            Depth::None,
            Marks::Solid,
        ),
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::None,
            Depth::Soft,
            Marks::Fill,
        ),
        shapes(Corners::Slight, SheetShape::Open, Lines::Soft, Depth::None, Marks::Line),
        Shapes {
            round: Rounds {
                controls: Some(Corners::Full),
                bar: Some(Corners::Full),
                tabs: Some(Corners::Full),
                ..ALL_ALIKE
            },
            ..shapes(Corners::Soft, SheetShape::Card, Lines::None, Depth::Deep, Marks::Fill)
        },
    ],
    files: &[
        files(Icons::Flat, Tones::Kinds, Strokes::Regular),
        files(Icons::Flat, Tones::Two, Strokes::Regular).laid(Rows::Plain, Tiles::Polaroid),
        files(Icons::Glint, Tones::Kinds, Strokes::Regular).laid(Rows::Plain, Tiles::Polaroid),
        files(Icons::Line, Tones::Two, Strokes::Regular).named(Names::Folders),
        files(Icons::Flat, Tones::Kinds, Strokes::Regular).laid(Rows::Cards, Tiles::Card),
    ],
    headers: &[
        header("Corbel", HeadSize::Large, HeadAlign::Start, HeadCover::None).topped(Address::Pill, Buttons::Windows),
        header("Trebuchet MS", HeadSize::Large, HeadAlign::Center, HeadCover::Block)
            .topped(Address::Pill, Buttons::Windows)
            .with(false, true, false),
        header("Candara", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .cased(HeadCase::Lower)
            .topped(Address::Line, Buttons::Windows)
            .with(false, true, false),
        header("Georgia", HeadSize::Large, HeadAlign::Start, HeadCover::Scene).topped(Address::Pill, Buttons::Windows),
        header("Segoe Script", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .with(true, false, false),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel).placed(BarAlign::Center, BarWords::Icons),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Horizon, 50),
            through: 88,
            scene: (Scene::Sea, 95),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 60),
            through: 80,
            scene: (Scene::Rays, 85),
            ..Scenery::BARE
        },
        // The tiles of a kitchen floor.
        Scenery {
            light: (GlowShape::Corner, 30),
            through: 55,
            pattern: (Pattern::Checks, 80),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 35),
            through: 78,
            pattern: (Pattern::Waves, 80),
            thread: Some(Role::Accent),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 45),
            through: 85,
            scene: (Scene::Clouds, 90),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 45),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "sun",
        "citrus",
        "sailboat",
        "umbrella",
        "tree-palm",
        "shell",
        "grape",
        "wine",
        "ice-cream-cone",
    ],
    stickers: &[
        &[stuck("sun", Spot::TopEnd, (-110, -50), 320)
            .turned(12)
            .inked(Role::Second, 55)],
        &[stuck("citrus", Spot::BottomEnd, (24, 74), 150)
            .turned(-12)
            .inked(Role::Second, 85)],
        &[stuck("sailboat", Spot::BottomEnd, (28, 76), 150).inked(Role::Accent, 45)],
        &[stuck("citrus", Spot::TopEnd, (-30, -44), 180)
            .inked(Role::Accent, 34)
            .on(StickOn::Head)],
        &[stuck("🍋", Spot::BottomEnd, (30, 84), 104)
            .turned(18)
            .inked(Role::Second, 100)],
    ],
};

/// Paper clips, folder tabs and pastel paper: a desk where everything has a place and a color.
pub(super) const DESK: Family = Family {
    kin: Kin::Desk,
    often: 10,
    dark: 8,
    stuck: 44,
    marked: 80,
    tags: &["pastel", "stationery"],
    bodies: &[
        Body::USUAL,
        body("Trebuchet MS", ""),
        body("Calibri", ""),
        body("Candara", ""),
        body("Verdana", "Consolas"),
    ],
    stories: &[
        // Butter and sky.
        Story {
            vivid: 95,
            days: &[Day::Paper, Day::Tinted],
            parts: Parts {
                sidebar: Cloth::Pale,
                ..Parts::PLAIN
            },
            ..story(
                tint(245, 34),
                tint(96, 38),
                tint(243, 140),
                tint(236, 110),
                tint(90, 135),
            )
        },
        // Blush and sage.
        Story {
            vivid: 88,
            days: &[Day::Paper, Day::Tinted],
            parts: Parts {
                sidebar: Cloth::Pale,
                preview: Cloth::Warm,
                toolbar: Cloth::Warm,
                ..Parts::PLAIN
            },
            ..story(tint(165, 26), tint(20, 28), tint(162, 85), tint(158, 85), tint(14, 115))
        },
        // Lilac and mint.
        Story {
            vivid: 90,
            days: &[Day::Paper, Day::Blend],
            parts: Parts {
                preview: Cloth::Pale,
                toolbar: Cloth::Pale,
                ..Parts::PLAIN
            },
            ..story(
                tint(300, 36),
                tint(302, 28),
                tint(298, 145),
                tint(168, 95),
                tint(300, 110),
            )
        },
        // Peach and teal.
        Story {
            vivid: 92,
            days: &[Day::Tinted, Day::Paper],
            parts: Parts {
                sidebar: Cloth::Warm,
                ..Parts::PLAIN
            },
            ..story(tint(200, 32), tint(58, 34), tint(196, 90), tint(194, 80), tint(50, 125))
        },
        // Baby blue and coral.
        Story {
            vivid: 95,
            days: &[Day::Paper, Day::Tinted],
            parts: Parts {
                sidebar: Cloth::Warm,
                preview: Cloth::Pale,
                ..Parts::PLAIN
            },
            ..story(
                tint(240, 36),
                tint(232, 26),
                tint(25, 165),
                tint(28, 130),
                tint(236, 105),
            )
        },
        // Mint and tangerine.
        Story {
            vivid: 95,
            days: &[Day::Tinted, Day::Paper],
            ..story(
                tint(170, 30),
                tint(166, 28),
                tint(45, 160),
                tint(168, 95),
                tint(60, 135),
            )
        },
        // A lined yellow pad.
        Story {
            vivid: 90,
            days: &[Day::Tinted],
            line: Some(tint(240, 70)),
            ..story(
                tint(260, 30),
                tint(98, 48),
                tint(258, 160),
                tint(25, 150),
                tint(92, 130),
            )
        },
    ],
    shapes: &[
        shapes(
            Corners::Round,
            SheetShape::Islands,
            Lines::None,
            Depth::Soft,
            Marks::Fill,
        ),
        shapes(Corners::Soft, SheetShape::Joined, Lines::Soft, Depth::Soft, Marks::Fill),
        Shapes {
            motion: Motion::Springy,
            ..shapes(Corners::Soft, SheetShape::Card, Lines::Clear, Depth::Hard, Marks::Fill)
        },
        shapes(
            Corners::Soft,
            SheetShape::Islands,
            Lines::Soft,
            Depth::Soft,
            Marks::Outline,
        ),
        shapes(Corners::Slight, SheetShape::Card, Lines::Soft, Depth::Deep, Marks::Fill),
    ],
    files: &[
        files(Icons::Flat, Tones::Pastel, Strokes::Regular).laid(Rows::Plain, Tiles::Polaroid),
        files(Icons::Sketch, Tones::Kinds, Strokes::Regular).laid(Rows::Plain, Tiles::Polaroid),
        files(Icons::Glint, Tones::Pastel, Strokes::Regular).laid(Rows::Cards, Tiles::Card),
        files(Icons::Sketch, Tones::Pastel, Strokes::Regular).laid(Rows::Ruled, Tiles::Polaroid),
        files(Icons::Flat, Tones::Kinds, Strokes::Thick)
            .named(Names::Folders)
            .laid(Rows::Plain, Tiles::Card),
    ],
    headers: &[
        header("Segoe Print", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Pill, Buttons::Windows)
            .tabbed(TabsAt::Folder)
            .with(true, true, false),
        header("Trebuchet MS", HeadSize::Regular, HeadAlign::Start, HeadCover::None)
            .topped(Address::Box, Buttons::Windows)
            .tabbed(TabsAt::Folder),
        header("Ink Free", HeadSize::Huge, HeadAlign::Start, HeadCover::None)
            .topped(Address::Line, Buttons::Dots)
            .tabbed(TabsAt::Folder)
            .with(false, true, false),
        header("Segoe Print", HeadSize::Large, HeadAlign::Center, HeadCover::Card)
            .topped(Address::Pill, Buttons::Dots)
            .with(true, false, false),
        header("Comic Sans MS", HeadSize::Regular, HeadAlign::Start, HeadCover::Wash)
            .topped(Address::Pill, Buttons::Windows)
            .tabbed(TabsAt::Top),
    ],
    toolbars: &[
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Accent).placed(BarAlign::Center, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Floating, BarFill::Panel).placed(BarAlign::End, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Flat, BarFill::Panel),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 30),
            through: 72,
            pattern: (Pattern::Dots, 70),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 25),
            through: 78,
            pattern: (Pattern::Grid, 75),
            thread: Some(Role::Second),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Lamp, 45),
            from: GlowFrom::Place,
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 30),
            through: 72,
            pattern: (Pattern::Confetti, 60),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 20),
            through: 40,
            pattern: (Pattern::Checks, 80),
            thread: Some(Role::Second),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "paperclip",
        "pencil",
        "stamp",
        "pin",
        "scissors",
        "notebook-pen",
        "palette",
        "star",
        "origami",
    ],
    stickers: &[
        &[
            stuck("star", Spot::BottomEnd, (-20, 60), 160)
                .turned(-14)
                .inked(Role::Accent, 45),
            stuck("star", Spot::BottomEnd, (130, 60), 90)
                .turned(16)
                .inked(Role::Folder, 80),
        ],
        &[stuck("paperclip", Spot::TopEnd, (36, 44), 110)
            .turned(-10)
            .inked(Role::Accent, 60)],
        &[stuck("pencil", Spot::BottomEnd, (-20, 30), 210)
            .turned(6)
            .inked(Role::Accent, 34)],
        &[stuck("🌷", Spot::BottomEnd, (28, 80), 110)
            .turned(10)
            .inked(Role::Accent, 100)],
        &[
            stuck("heart", Spot::BottomEnd, (30, 80), 96)
                .turned(12)
                .inked(Role::Accent, 60),
            stuck("paperclip", Spot::BottomEnd, (120, 110), 100)
                .turned(-20)
                .inked(Role::Text, 34),
        ],
    ],
};

/// A beige machine with large pixels: hard edges on gray, a title bar from navy to sky, and a font made for a screen.
pub(super) const OLD: Family = Family {
    kin: Kin::Old,
    often: 9,
    dark: 20,
    stuck: 21,
    marked: 80,
    tags: &["pixel", "retro"],
    bodies: &[
        body("Verdana", "Lucida Console"),
        body("Trebuchet MS", "Courier New"),
        body("", "Courier New"),
        body("Lucida Console", "Lucida Console"),
    ],
    stories: &[
        // Beige, a navy title, and teal behind it.
        Story {
            vivid: 112,
            ink: Some(tint(260, 8)),
            days: &[Day::Chrome],
            nights: &[Night::Inset, Night::Rich],
            parts: Parts {
                title: Cloth::Flow,
                head: Cloth::Flow,
                ..Parts::PLAIN
            },
            ..story(
                tint(250, 12),
                tint(92, 16),
                tint(262, 175),
                tint(232, 115),
                tint(95, 155),
            )
        },
        // Platinum and violet.
        Story {
            vivid: 100,
            days: &[Day::Chrome],
            nights: &[Night::Inset],
            parts: Parts {
                title: Cloth::Deeper,
                toolbar: Cloth::Deeper,
                ..Parts::PLAIN
            },
            ..story(
                tint(285, 18),
                tint(285, 9),
                tint(286, 150),
                tint(262, 120),
                tint(262, 110),
            )
        },
        // A teal desktop.
        Story {
            vivid: 110,
            ink: Some(tint(250, 10)),
            days: &[Day::Bold],
            nights: &[Night::Rich],
            bold: Some(tint(195, 75)),
            parts: Parts {
                title: Cloth::Flow,
                ..Parts::PLAIN
            },
            ..story(
                tint(196, 40),
                tint(90, 8),
                tint(264, 175),
                tint(235, 120),
                tint(95, 155),
            )
        },
        // An amber screen.
        Story {
            vivid: 78,
            ink: Some(tint(76, 70)),
            noon: Some(tint(48, 120)),
            days: &[Day::Chrome],
            nights: &[Night::Black, Night::Deep],
            ..story(tint(65, 20), tint(80, 20), tint(72, 160), tint(45, 150), tint(76, 145))
        },
        // The green screen of a small console.
        Story {
            vivid: 62,
            ink: Some(tint(140, 60)),
            days: &[Day::Tinted, Day::Chrome],
            nights: &[Night::Rich],
            ..story(
                tint(135, 40),
                tint(115, 58),
                tint(145, 95),
                tint(118, 110),
                tint(126, 95),
            )
        },
        // Mauve, as a painting program had it.
        Story {
            vivid: 105,
            days: &[Day::Chrome, Day::Tinted],
            nights: &[Night::Rich],
            parts: Parts {
                title: Cloth::Flow,
                head: Cloth::Flow,
                ..Parts::PLAIN
            },
            ..story(
                tint(330, 36),
                tint(340, 14),
                tint(342, 140),
                tint(20, 130),
                tint(95, 140),
            )
        },
    ],
    shapes: &[
        shapes(
            Corners::Square,
            SheetShape::Card,
            Lines::Clear,
            Depth::Hard,
            Marks::Solid,
        ),
        Shapes {
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Joined,
                Lines::Clear,
                Depth::Hard,
                Marks::Solid,
            )
        },
        shapes(
            Corners::Square,
            SheetShape::Islands,
            Lines::Bold,
            Depth::Hard,
            Marks::Solid,
        ),
        Shapes {
            density: Density::Compact,
            motion: Motion::Quick,
            ..shapes(
                Corners::Square,
                SheetShape::Card,
                Lines::Bold,
                Depth::Hard,
                Marks::Outline,
            )
        },
    ],
    files: &[
        files(Icons::Pixel, Tones::Kinds, Strokes::Sharp),
        files(Icons::Pixel, Tones::Kinds, Strokes::Sharp).striped(),
        files(Icons::Pixel, Tones::Two, Strokes::Sharp).laid(Rows::Plain, Tiles::Card),
        files(Icons::Pixel, Tones::Muted, Strokes::Regular),
        files(Icons::Pixel, Tones::Ink, Strokes::Sharp).laid(Rows::Ruled, Tiles::Plain),
    ],
    headers: &[
        header("Verdana", HeadSize::Regular, HeadAlign::Start, HeadCover::None),
        header("Lucida Console", HeadSize::Regular, HeadAlign::Start, HeadCover::Block)
            .topped(Address::Box, Buttons::Windows)
            .with(true, true, false),
        header("Courier New", HeadSize::Large, HeadAlign::Start, HeadCover::None)
            .topped(Address::Box, Buttons::Windows)
            .tabbed(TabsAt::Top)
            .with(true, false, true),
        header("Verdana", HeadSize::Small, HeadAlign::Start, HeadCover::None)
            .topped(Address::Box, Buttons::Windows)
            .tabbed(TabsAt::Folder),
    ],
    toolbars: &[
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Top, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel).placed(BarAlign::Start, BarWords::Icons),
        toolbar(BarEdge::Bottom, BarShape::Strip, BarFill::Ink).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Top, BarShape::Flat, BarFill::Panel).placed(BarAlign::Start, BarWords::Auto),
        toolbar(BarEdge::Top, BarShape::Strip, BarFill::Panel),
    ],
    sceneries: &[
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 0,
            ..Scenery::BARE
        },
        // The dots a gray was made of.
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 0,
            pattern: (Pattern::Checks, 70),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 30,
            film: Film::Scan,
            ..Scenery::BARE
        },
        // The meadow everybody had.
        Scenery {
            light: (GlowShape::Lamp, 45),
            from: GlowFrom::Accent,
            through: 60,
            scene: (Scene::Meadow, 95),
            ..Scenery::BARE
        },
        // The clouds everybody had before it.
        Scenery {
            light: (GlowShape::Lamp, 45),
            from: GlowFrom::Accent,
            through: 60,
            scene: (Scene::Clouds, 95),
            ..Scenery::BARE
        },
        Scenery {
            light: (GlowShape::Corner, 0),
            through: 20,
            pattern: (Pattern::Lines, 60),
            ..Scenery::BARE
        },
    ],
    emblems: &[
        "mouse",
        "keyboard",
        "monitor",
        "save",
        "joystick",
        "hourglass",
        "mouse-pointer",
        "printer",
        "bomb",
    ],
    stickers: &[
        &[stuck("hourglass", Spot::BottomEnd, (28, 76), 110).inked(Role::Text, 40)],
        &[stuck("mouse-pointer", Spot::BottomEnd, (40, 90), 110).inked(Role::Text, 34)],
        &[stuck("save", Spot::BottomEnd, (-30, -30), 260)
            .turned(-8)
            .inked(Role::Accent, 18)],
        &[stuck("words::-)", Spot::BottomEnd, (28, 80), 100)
            .turned(90)
            .inked(Role::Accent, 55)],
    ],
};
