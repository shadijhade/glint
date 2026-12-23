//! What can be seen in a theme, and the names that were thought up for it.

use super::super::super::{Scene, Weather};
use super::super::families::Kin;

/// What a theme shows, and what it can be called for it: names with a comma between two.
pub(super) struct Sight {
    /// Whole names, for a dark one.
    pub(super) night: &'static str,
    /// Whole names, for a light one.
    pub(super) day: &'static str,
    /// What comes after a color or a time of day.
    pub(super) nouns: &'static str,
}

/// The names of a theme in the colors of a picture, which says itself what it shows.
pub(super) const PICTURE: Sight = Sight {
    night: "Late Exposure, Last Frame, Night Album, Slow Shutter",
    day: "Found Postcard, Open Shutter, Soft Focus, Contact Sheet",
    nouns: "Postcard, Memory, Album, Daydream, Souvenir, Snapshot, Keepsake, Filmstrip, Slideshow",
};

/// The names of paper and ink, and of a family that has none.
const PAPER: Sight = Sight {
    night: "Night Reading, Old Letter, Ink Well, Paper Lantern, Second Chapter, Reading Lamp",
    day: "Paper Lantern, Margin Notes, Dear Diary, Blank Page, Second Chapter, Fountain Pen",
    nouns: "Letter, Paper, Journal, Folio, Manuscript, Chapter",
};

/// The names of what falls from the sky.
const WEATHERS: &[(Weather, Sight)] = &[
    (
        Weather::Snow,
        Sight {
            night: "First Snow, Quiet Snow, Cold Lantern, Winter Window, Frozen Lake, Snow Lantern",
            day: "First Snow, Snow Day, Fresh Powder, White Morning, Wool Mittens, Sled Hill",
            nouns: "Snowfall, Winter, Frost, Flurry, Snowdrift",
        },
    ),
    (
        Weather::Rain,
        Sight {
            night: "Soft Rain, Rain Delay, Wet Asphalt, Rainy Window, Storm Lantern, Late Drizzle",
            day: "Soft Rain, April Rain, Wet Leaves, Rain Garden, Rain Boots, Borrowed Umbrella",
            nouns: "Rain, Thunder, Monsoon, Cloudburst",
        },
    ),
    (
        Weather::Petals,
        Sight {
            night: "Petal Rain, Falling Petals, Night Blossom, Loose Petals",
            day: "Petal Rain, Falling Petals, Spring Wind, Petal Drift",
            nouns: "Petals, Blossom, Orchard",
        },
    ),
    (
        Weather::Fireflies,
        Sight {
            night: "Firefly Field, Late Summer, Jar Light, Slow Sparks, Warm Dark",
            day: "Late Summer, Long Grass, August Evening",
            nouns: "Fireflies, Lantern, Clearing",
        },
    ),
    (
        Weather::Embers,
        Sight {
            night: "Slow Embers, Glowing Coals, Last Ember, Wood Smoke, Banked Fire",
            day: "Warm Ash, Wood Smoke, Cold Hearth",
            nouns: "Embers, Hearth, Campfire",
        },
    ),
    (
        Weather::Stars,
        Sight {
            night: "Clear Night, Star Map, No Moon, Distant Light, Night Compass",
            day: "Star Map, Day Moon, Faint Stars",
            nouns: "Stars, Sky, Starlight",
        },
    ),
    (
        Weather::Code,
        Sight {
            night: "Falling Code, Night Build, Deep Stack, Open Port",
            day: "Printed Code, Clean Build, Warm Cache",
            nouns: "Cipher, Signal, Terminal",
        },
    ),
];

/// The names of what is behind the files.
const SCENES: &[(Scene, Sight)] = &[
    (
        Scene::Peaks,
        Sight {
            night: "High Camp, Last Ridge, Cold Summit, Night Ascent, Rope Bridge, Long Shadow",
            day: "Thin Air, Snow Line, First Ascent, High Meadow, Clear Ridge, Slow Climb",
            nouns: "Summit, Ridge, Valley, Camp, Foothills, Trail",
        },
    ),
    (
        Scene::Dunes,
        Sight {
            night: "Night Caravan, Cool Sand, Far Oasis, Camel Road, Desert Moon, Salt Road",
            day: "Long Noon, Dry Wind, Slow Caravan, Warm Sand, Salt Flat, Far Oasis",
            nouns: "Dunes, Mesa, Oasis, Caravan, Sands, Canyon",
        },
    ),
    (
        Scene::Forest,
        Sight {
            night: "Quiet Pines, Deep Woods, Owl Light, Deer Path, Hollow Tree, Wolf Hour",
            day: "Deer Path, Pine Morning, Morning Mist, Soft Woods, Forest Floor, Fallen Log",
            nouns: "Forest, Pines, Hollow, Glade, Thicket, Timber, Grove",
        },
    ),
    (
        Scene::Meadow,
        Sight {
            night: "Cricket Song, Late Hay, Tall Grass, Slow Summer, Barn Light, Warm Field",
            day: "Long Grass, Open Field, Slow Summer, Dandelion Wind, Wild Barley, Picnic Blanket",
            nouns: "Meadow, Field, Pasture, Hayfield, Prairie",
        },
    ),
    (
        Scene::Sea,
        Sight {
            night: "Low Tide, Night Swim, Harbor Light, Far Lighthouse, Fog Horn, Ferry Lights",
            day: "Salt Air, Slow Water, Sea Glass, First Sail, High Tide, Striped Sail",
            nouns: "Harbor, Tide, Cove, Shore, Lighthouse, Marina, Breakwater",
        },
    ),
    (
        Scene::Reef,
        Sight {
            night: "Night Dive, Deep Current, Lantern Fish, Slow Whale, Sunken Garden, Held Breath",
            day: "Coral Garden, Shallow Water, Clear Lagoon, Slow Whale, Tide Pool, Sunken Garden",
            nouns: "Reef, Lagoon, Current, Grotto, Shoal",
        },
    ),
    (
        Scene::Clouds,
        Sight {
            night: "Night Flight, Soft Thunder, High Cloud, Sleeping Sky, Window Seat",
            day: "Open Sky, Kite Weather, Soft Landing, High Cloud, Window Seat, Slow Weather",
            nouns: "Sky, Clouds, Horizon, Drift, Breeze",
        },
    ),
    (
        Scene::Blossom,
        Sight {
            night: "Night Blossom, Lantern Garden, Petal Pond, Bare Branch, Koi Pond, Late Bloom",
            day: "First Blossom, Spring Pond, Petal Pond, Quiet Garden, Rice Paper, Slow Spring",
            nouns: "Blossom, Orchard, Garden, Branch, Pond, Courtyard",
        },
    ),
    (
        Scene::City,
        Sight {
            night: "Last Train, Late Shift, Night Bus, Corner Window, Rooftop Bar, Lit Windows",
            day: "Early Shift, First Train, Paper Skyline, Slow Monday, Corner Cafe, Open Crosswalk",
            nouns: "Skyline, Avenue, Boulevard, Harborside, Overpass, Station",
        },
    ),
    (
        Scene::Rooftops,
        Sight {
            night: "Alley Cat, Chimney Smoke, Warm Window, Late Supper, Back Stairs, Attic Light",
            day: "Open Window, Tin Roof, Attic Room, Old Town, Clothes Line, Flower Box",
            nouns: "Rooftop, Attic, Terrace, Alley, Skylight, Balcony",
        },
    ),
    (
        Scene::Planets,
        Sight {
            night: "Second Moon, Far Orbit, Dust Ring, Long Voyage, Gravity Well, Distant Sun",
            day: "Day Moon, Soft Landing, White Orbit, Paper Planet, Launch Window, Open Airlock",
            nouns: "Orbit, Moon, Comet, Voyage, Planet, Eclipse, Satellite",
        },
    ),
    (
        Scene::Sunset,
        Sight {
            night: "Night Drive, Last Highway, Warm Asphalt, Palm Shadows, Coast Road",
            day: "Long Weekend, Warm Asphalt, Open Road, Palm Shade, Coast Road",
            nouns: "Sunset, Highway, Horizon, Coastline, Motel, Pier",
        },
    ),
    (
        Scene::Rays,
        Sight {
            night: "Late Matinee, Last Dance, Night Market, Slow Sunrise, Ticket Booth",
            day: "Summer Fair, Market Day, Sunday Drive, Good Morning, Ticket Booth, Brass Band",
            nouns: "Sunrise, Parade, Matinee, Carnival, Festival",
        },
    ),
    (
        Scene::Shapes,
        Sight {
            night: "Night School, Quiet Geometry, Late Studio, Soft Angle, Balancing Act",
            day: "Cut Paper, Open Studio, Loose Geometry, Building Blocks, Balancing Act",
            nouns: "Geometry, Studio, Mosaic, Collage, Workshop, Tangram",
        },
    ),
    (
        Scene::Ribbons,
        Sight {
            night: "Slow Dance, Loose Thread, Satin Night, Long Ribbon, Stage Curtain",
            day: "Soft Fold, Loose Ribbon, Gift Wrap, Silk Morning, Slow Curve",
            nouns: "Ribbon, Thread, Waltz, Tapestry, Streamer",
        },
    ),
    (
        Scene::Circuit,
        Sight {
            night: "Idle Machine, Warm Solder, Night Shift, Closed Circuit, Standby Light",
            day: "Test Bench, Open Circuit, Clean Room, Spare Parts, Patch Cable",
            nouns: "Circuit, Signal, Relay, Machine, Antenna",
        },
    ),
];

/// The names of what a family is about, where no scene shows it.
const FAMILIES: &[(Kin, Sight)] = &[
    (
        Kin::Newsroom,
        Sight {
            night: "Late Edition, Stop Press, Night Desk, Wet Ink, Last Proof",
            day: "Front Page, First Edition, Sunday Paper, Fine Print, Letters Page, Wide Column",
            nouns: "Gazette, Column, Edition, Headline, Byline",
        },
    ),
    (
        Kin::Blueprint,
        Sight {
            night: "Night Draft, White Pencil, Deep Survey, Drawing Board, Plotted Course",
            day: "First Draft, Drawing Board, Site Plan, Squared Paper, Ruling Pen, Scale Model",
            nouns: "Draft, Blueprint, Atlas, Elevation, Schematic",
        },
    ),
    (
        Kin::Brutal,
        Sight {
            night: "Hard Edge, Loud Print, Wet Paint, Block Party, Thick Marker",
            day: "Wet Paint, Big Type, Loud Print, Hard Edge, Block Letters, Thick Marker",
            nouns: "Poster, Billboard, Stencil, Print, Silkscreen",
        },
    ),
    (
        Kin::Concrete,
        Sight {
            night: "Steel Door, Empty Garage, Cold Concrete, Freight Lift",
            day: "Bare Wall, Wide Stairs, Poured Concrete, Raw Plaster, Loading Dock",
            nouns: "Stairwell, Mezzanine, Underpass, Rotunda, Colonnade, Plaza",
        },
    ),
    (
        Kin::Mono,
        Sight {
            night: "Lights Out, One Color, Quiet Room, Less Noise, Low Light",
            day: "Blank Wall, One Color, White Noise, Plain Speech, Empty Shelf, Clean Slate",
            nouns: "Study, Silence, Room, Shade, Pause",
        },
    ),
    (
        Kin::Glass,
        Sight {
            night: "Night Window, After Hours, Late Lounge, Quiet Glass, Smoked Glass, Last Round",
            day: "Frosted Window, Morning Glass, Clear Water, Cold Glass, Glass House, Thin Ice",
            nouns: "Glass, Window, Lounge, Lantern, Atrium",
        },
    ),
    (
        Kin::Dusk,
        Sight {
            night: "Golden Hour, Last Light, Slow Evening, Warm Dusk, Porch Light",
            day: "First Light, Slow Morning, Early Glow, Golden Hour, Long Shadows",
            nouns: "Dusk, Evening, Afterglow, Twilight, Sundown",
        },
    ),
    (
        Kin::Aurora,
        Sight {
            night: "Northern Lights, Polar Night, Solar Wind, Sky Curtain, Ice Road",
            day: "Polar Day, Clear Frost, Fresh Snow, Cold Breath, Thin Ice",
            nouns: "Aurora, Tundra, Glacier, Fjord, Solstice",
        },
    ),
    (
        Kin::Arcade,
        Sight {
            night: "Extra Life, High Score, Insert Coin, Second Player, Last Quarter",
            day: "Bonus Stage, Prize Counter, Day Pass, Extra Life, Paper Tickets",
            nouns: "Arcade, Neon, Cabinet, Marquee, Pinball",
        },
    ),
    (
        Kin::Terminal,
        Sight {
            night: "Cold Boot, Blinking Cursor, Night Build, Late Commit, Open Socket, Long Uptime",
            day: "Printed Log, Blinking Cursor, Cold Boot, Line Printer, Dry Run",
            nouns: "Terminal, Console, Prompt, Phosphor, Mainframe",
        },
    ),
    (
        Kin::Botanical,
        Sight {
            night: "Night Garden, Greenhouse Rain, Damp Moss, Ivy Wall, Moon Garden, Wet Fern",
            day: "Pressed Flowers, Kitchen Garden, Potting Shed, Herb Shelf, Seed Packet, Clay Pots",
            nouns: "Garden, Greenhouse, Herbarium, Orchard, Trellis, Terrarium",
        },
    ),
    (
        Kin::Autumn,
        Sight {
            night: "Wood Smoke, Late October, Slow Embers, Chestnut Fire, Orange Moon, Wool Blanket",
            day: "Fallen Leaves, Warm Scarf, Late October, Apple Crate, Cider Press, Wool Blanket",
            nouns: "Harvest, Orchard, Hearth, Bonfire, Quilt",
        },
    ),
    (
        Kin::Candy,
        Sight {
            night: "Midnight Snack, Sugar Rush, Cherry Soda, Jelly Jar, Late Sundae",
            day: "Sugar Cloud, Sweet Shop, Cherry Soda, Bubble Bath, Paper Straw, Candy Jar",
            nouns: "Confetti, Carousel, Pinwheel, Balloon, Marble, Lollipop",
        },
    ),
    (
        Kin::Porcelain,
        Sight {
            night: "Night Kiln, Painted Plate, Deep Glaze, Moon Jar",
            day: "Tea Service, Thin Saucer, Painted Plate, White Kiln, Moon Jar",
            nouns: "Porcelain, Kiln, Teacup, Vase, Saucer",
        },
    ),
    (
        Kin::Vinyl,
        Sight {
            night: "Slow Groove, Late Session, Second Side, Corner Booth, Needle Drop, Warm Static",
            day: "Sunday Record, Wood Paneling, First Pressing, Slow Groove, Liner Notes, Needle Drop",
            nouns: "Groove, Lounge, Record, Refrain, Jukebox, Encore",
        },
    ),
    (
        Kin::Riviera,
        Sight {
            night: "Night Regatta, Warm Terrace, Last Ferry, Harbor Lights, Evening Swim",
            day: "Long Lunch, Folded Linen, Slow Ferry, Beach Towel, Striped Awning, Sea Breeze",
            nouns: "Terrace, Regatta, Veranda, Cabana, Promenade",
        },
    ),
    (
        Kin::Desk,
        Sight {
            night: "Lamp Light, Late Notes, Tidy Drawer, Night Study",
            day: "Sharp Pencils, Fresh Notebook, Tidy Drawer, Monday Plans, Paper Clip, Clean Desk",
            nouns: "Notebook, Stationery, Drawer, Pencil, Planner",
        },
    ),
    (
        Kin::Old,
        Sight {
            night: "Dial Tone, Boot Disk, Screen Saver, Warm Monitor",
            day: "Dial Tone, Floppy Disk, Beige Box, Boot Disk, Tape Drive, Serial Port",
            nouns: "Desktop, Diskette, Modem, Monitor, Keyboard",
        },
    ),
];

/// The names of a `weather`.
pub(super) fn of_weather(weather: Weather) -> Option<&'static Sight> {
    find(WEATHERS, weather)
}

/// The names of a `scene`.
pub(super) fn of_scene(scene: Scene) -> Option<&'static Sight> {
    find(SCENES, scene)
}

/// The names of what a family is about.
pub(super) fn of_kin(kin: Kin) -> &'static Sight {
    let seen = match kin {
        Kin::Fog => of_scene(Scene::Forest),
        Kin::Desert => of_scene(Scene::Dunes),
        Kin::Deep => of_scene(Scene::Reef),
        Kin::Sakura => of_scene(Scene::Blossom),
        Kin::Space => of_scene(Scene::Planets),
        _ => find(FAMILIES, kin),
    };
    seen.unwrap_or(const { &PAPER })
}

/// Whether a `scene` is somewhere that one could go, and nothing that can be held.
pub(super) const fn is_a_view(scene: Scene) -> bool {
    !matches!(scene, Scene::Rays | Scene::Shapes | Scene::Ribbons | Scene::Circuit)
}

/// Whether what a family is about is somewhere, and nothing that can be held.
pub(super) const fn is_a_place(kin: Kin) -> bool {
    match kin {
        Kin::Paper
        | Kin::Newsroom
        | Kin::Blueprint
        | Kin::Brutal
        | Kin::Mono
        | Kin::Arcade
        | Kin::Terminal
        | Kin::Autumn
        | Kin::Candy
        | Kin::Porcelain
        | Kin::Vinyl
        | Kin::Desk
        | Kin::Old => false,
        Kin::Concrete
        | Kin::Glass
        | Kin::Dusk
        | Kin::Aurora
        | Kin::Space
        | Kin::Fog
        | Kin::Desert
        | Kin::Deep
        | Kin::Botanical
        | Kin::Sakura
        | Kin::Riviera => true,
    }
}

/// What `table` has for `wanted`.
fn find<T: Copy + PartialEq>(table: &'static [(T, Sight)], wanted: T) -> Option<&'static Sight> {
    table.iter().find(|(shown, _)| *shown == wanted).map(|(_, sight)| sight)
}
