//! The guide's topic about all options beside colors. What there is and what each can be comes from the Studio itself,
//! and here is what to say of it.

use crate::making::agent::told::{keys_of, values_by};
use crate::making::options::is_before;
use crate::making::theme::Part;

/// What each option does, for somebody who can't try it.
const DOES: [(&str, &str); 67] = [
    (
        "glowFrom",
        "where the light behind the window has its color from: another one for each folder, the accent, or `glow`",
    ),
    (
        "glowShape",
        "where that light is: over the sidebar, from the middle of the top, from the foot, from two corners, \
         everywhere",
    ),
    ("glowStrength", "how strong it is. 0 for paper, cloth and print"),
    (
        "seeThrough",
        "how much of what is behind the window is seen through the sheet: at 0 nothing, at 50 a tenth, at 100 two \
         thirds. Over 60 only with a calm scene",
    ),
    (
        "desktop",
        "how much of the desktop's color shows through your `window`, with `backdrop` \"mica\": at 100 the title bar \
         is as in Windows 11. `sidebar`, `sheet` and `toolbar` cover it",
    ),
    (
        "pattern",
        "a tile all over the window: your own, or one of Glint's in `patternColor`. Can stand in `light` or `dark` \
         alone",
    ),
    (
        "patternStrength",
        "how plain it is. 15 to 40 for Glint's own, up to 100 for a quiet one of yours",
    ),
    (
        "scene",
        "a picture behind the window: your own, or one of Glint's in the theme's colors. Can stand in `light` or \
         `dark` alone",
    ),
    (
        "sceneStrength",
        "how plain it is. 100 for one of yours that is quiet by itself",
    ),
    (
        "weather",
        "what moves behind the window, softly. 5 to 20 of `weatherStrength` is enough. Can stand in `light` or `dark` \
         alone",
    ),
    (
        "weatherStrength",
        "how much of it there is. It has the accent's color, if you name no `weatherColor` in `light` and `dark`",
    ),
    (
        "film",
        "what lies over everything: lines of an old screen, grain of paper or film, darker edges",
    ),
    (
        "mirrors",
        "what is turned round for languages that are read from the right. \"none\" if `scene` or `head` has letters \
         or a clock in it. A sticker with letters says so for itself",
    ),
    (
        "corners",
        "how round everything is. The six below it are for one kind of thing alone, where it is to be otherwise",
    ),
    ("cornerRows", "the selected row and tiles"),
    ("cornerTabs", "tabs"),
    ("cornerControls", "buttons and fields"),
    ("cornerPanels", "menus, dialogs, cards"),
    ("cornerSheet", "the sheet"),
    ("cornerBar", "the toolbar"),
    (
        "lines",
        "lines between the parts: none, faint, plain to see, or in the text's color as in a comic or a print",
    ),
    (
        "depth",
        "shadows: none for flat and print, soft, wide, or hard with an edge as of cut paper",
    ),
    (
        "glass",
        "what is of glass, which shows what is behind it, blurred and bent at its edges: menus and a floating \
         toolbar, the panels too, or the sheet under the files as well. It needs something to show: a scene, a \
         pattern, a light or a window in two colors",
    ),
    (
        "glassKind",
        "clear as water, frosted, milky, or flat and very blurred as in the menus of Windows 11",
    ),
    ("glassTint", "how much of the part's own color is in the glass"),
    (
        "sheet",
        "what the files lie on: a sheet up to the window's edges, a card with the window round it, one island each \
         for sidebar and files, or right on the window",
    ),
    ("motion", "how things come and go"),
    (
        "cornerShape",
        "how those corners are cut, as large as `corners` says: round, squircle as on a phone, chamfer cut off straight \
         for machines and gems, notch scooped out as of a ticket, step for pixels",
    ),
    (
        "lineStyle",
        "what those lines are: the bevels as on old machines, ridge as cut into wood, glow as a neon tube",
    ),
    (
        "lineWidth",
        "1, 1.5, 2 or 3 pixels. double, bevels and ridge need thick or bold",
    ),
    ("cardGap", "how far a sheet that is a card, and islands, are apart"),
    (
        "meterStyle",
        "bars of full drives and of copying: even, blocks as the lights of a machine, slanted stripes, or thin",
    ),
    (
        "buttons",
        "minimize, maximize and close as Windows has them, or as three dots",
    ),
    (
        "marks",
        "how the selected row and the open tab are marked: a soft fill, the whole color, an outline, a line at the \
         edge (the field one types in then has one at its foot)",
    ),
    (
        "rows",
        "rows of the list: plain, with a line under each, or each a card",
    ),
    (
        "tiles",
        "large tiles: plain, on cards, as prints with a white edge, or standing on shelves",
    ),
    (
        "icons",
        "how Glint draws folders, files and places as long as you haven't drawn them: neon glows, block has thick \
         lines and hard shadows, sketch is drawn by hand",
    ),
    (
        "tones",
        "colors of files and places: each kind its own, lighter, grayer, only folder and accent, all as folders, all \
         as text",
    ),
    ("names", "whether names in the list are colored too"),
    (
        "strokes",
        "lines of the small signs on buttons: thin for fine looks, thick for toys and posters, sharp for pixels and \
         machines, or the signs that Windows itself has there",
    ),
    (
        "folderSign",
        "a small sign on every folder that has none, where folders are drawn large",
    ),
    (
        "head",
        "how large the header is: a line, 66, 80, 108 or 138 pixels high, with the folder's name from 17 to 72",
    ),
    ("headAlign", "whether the name stands at the left or in the middle"),
    ("headCase", "the name as it is, IN CAPITALS or in small letters"),
    ("headWeight", "how heavy the name is"),
    ("headTracking", "how far apart its letters are. wide goes with capitals"),
    (
        "headEffect",
        "two colors of the accent, a shadow, light round it, or only its outline, which needs a large and heavy name",
    ),
    (
        "headCover",
        "what is behind the header: nothing, a wash of color, a block or a card in the color `head`, or your drawing \
         \"head\" (`draw` sets that)",
    ),
    ("headPicture", "whether the folder's picture is beside its name"),
    (
        "headChips",
        "small counts of each kind of file. They lie over a drawing behind the header, so mostly false",
    ),
    (
        "headBand",
        "a colored band under the header with the share of each kind. Mostly false",
    ),
    (
        "tabs",
        "open tabs: a list in the sidebar, a row over the files, a row whose open tab is a part of the sheet, as with \
         paper folders, or a row in the title bar, as in Windows 11: the address is in a row under them then, \
         from one side of the window to the other, and with it a toolbar at the top that doesn't float",
    ),
    (
        "tabMarks",
        "how the open tab is marked, where that is to be otherwise than the selected row",
    ),
    ("sidebar", "which side the sidebar is on"),
    (
        "railStyle",
        "a part of the window, a card that floats, or a column with lines as in a newspaper",
    ),
    ("treeGuides", "lines that show how deep a folder is"),
    (
        "tabShape",
        "a pill, slanted as on paper folders, a ribbon that hangs from the top, or words with their number as in a \
         magazine",
    ),
    ("bar", "the toolbar under the files or over them"),
    ("barAlign", "where the toolbar is along that edge"),
    ("barWords", "words and signs, or signs alone"),
    (
        "barShape",
        "the toolbar floats, is a part of the window, or is a strip from side to side",
    ),
    (
        "barFill",
        "the toolbar in the color of menus, dark as ink, or in the accent",
    ),
    ("barHides", "parts that the toolbar is without, for a quieter one"),
    (
        "address",
        "the address field: a box, a pill, words over a line, or only words",
    ),
    (
        "crumbStyle",
        "what is between its folders: arrows, slashes, or each is a pill or a pointed tag",
    ),
    ("density", "how high rows are"),
    (
        "emblem",
        "the small sign at the left of the title bar, where Glint's own mark is",
    ),
];

/// What those do that have more ways by now.
const MORE: [(&str, &str); 2] = [
    (
        "buttons",
        "minimize, maximize and close: Windows' own, dots, a line with a square and a diamond, or drawn by you (topic \
         \"frames\")",
    ),
    (
        "marks",
        "how the selected row and the open tab are marked: a soft fill, the whole color, an outline, a line at the \
         edge (the field one types in has one at its foot), ticks at the corners, light, or a frame that you draw",
    ),
];

/// The parts of a theme that have options, and what stands over each.
const TITLES: [(Part, &str); 4] = [
    (Part::Background, "Behind the window"),
    (Part::Shapes, "Shapes"),
    (Part::Files, "Files and icons"),
    (Part::Bars, "Header, sidebar and toolbar"),
];

/// What stands before them.
const INTRO: &str = r#"# Options

They all go into `changes` beside `light` and `dark`. In brackets is what each can be, and what Glint has by
itself. What you don't name stays.

## Text
- font, headFont, codeFont: the fonts of everything, of the folder's name in the header, and of code. Use fonts that
  every Windows has, by these names: Segoe UI (Glint's usual one), Segoe UI Light, Bahnschrift (signs, machines),
  Georgia, Cambria, Constantia, Sitka Text, Sitka Banner, Palatino Linotype, Times New Roman (books), Corbel, Candara,
  Trebuchet MS, Verdana, Tahoma (friendly), Franklin Gothic Medium, Impact, Arial Black (posters), Segoe Print, Segoe
  Script, Ink Free, Gabriola (by hand), Comic Sans MS, Consolas, Cascadia Mono, Lucida Console, Courier New (typewriter,
  terminal). A strong `headFont` over a plain `font` is best: people read `font` at 14 pixels all day, so no
  script, no poster font there.
- textWeight (regular|semibold|bold): how heavy all text is.
- stripes (true|false): every other row has a ground.
- backdrop (solid|mica): "solid" for your own grounds; "mica" lets the desktop shine through.
- accentFrom (own|windows): "windows" has the accent that the person has chosen in Windows take the place of yours. Only
  for a look that is to be a part of Windows."#;

/// What the studio's script didn't have among them.
const NUMBERS: &str = "\n- numberFont: the font of dates, sizes and counts, such as Bahnschrift.\n\nMore \
     than one choice each: the topic \"living\". What one side can have alone: \"colors\".";

/// And what goes with what, after them.
const SETS: &str = "## Sets that go together
- Paper and print: depth none, lines clear, marks line, rows ruled, strokes thin, film grain, glowStrength 0, corners
  square or slight.
- Toy, poster, comic: depth hard, lines bold, marks solid, strokes thick, corners round or square, motion springy, sheet
  islands.
- Night and water: sheet open or islands, seeThrough 60 to 90, depth soft, lines soft, address pill, barShape floating,
  glow of its own.
- As Windows' own apps: strokes windows, tabs title, bar top, barShape flat, barAlign start, marks line, corners slight,
  address box, backdrop mica with desktop 100, seeThrough 0, accentFrom windows, quiet grays, nothing drawn behind.
- Real glass: glass all with sheet islands, or panels for more calm. It lives from what is behind it: a scene with a few
  large, soft shapes in strong colors (sceneStrength 100), nothing small. glassTint 10 to 30, corners round or full,
  lines soft, depth soft, address pill, barShape floating, backdrop solid.
- Calm and wide: head huge, headAlign start, lines none, address plain, barShape flat, barWords icons, density roomy.";

/// The shape of all corners. What begins with its name is the same of one kind of thing alone.
const CORNERS: &str = "cornerShape";

/// Those in one line: they all take what that takes.
fn line_of_corners(keys: &[&str]) -> Option<String> {
    let alone: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|key| *key != CORNERS && key.starts_with(CORNERS))
        .collect();
    (!alone.is_empty()).then(|| {
        format!(
            "- {}: the same for one kind of thing alone. Rows are tiles too, and panels are menus and dialogs",
            alone.join(", ")
        )
    })
}

fn line_of(key: &str) -> String {
    let more = MORE.iter().filter(|_| !is_before());
    let does = more.chain(&DOES).find(|(name, _)| *name == key);
    let does = does.map(|(_, does)| format!(": {does}")).unwrap_or_default();
    format!("- {key} ({}){does}", values_by(key))
}

/// What the topic says.
#[must_use]
pub fn options() -> String {
    let parts = TITLES.map(|(part, title)| {
        let keys = keys_of(&[part]);
        let lines = keys.iter().flat_map(|key| match *key {
            CORNERS => [Some(line_of(key)), line_of_corners(&keys)],
            key if key.starts_with(CORNERS) => [None, None],
            key => [Some(line_of(key)), None],
        });
        let lines: Vec<String> = lines.flatten().collect();
        format!("## {title}\n{}", lines.join("\n"))
    });
    let numbers = if is_before() { "" } else { NUMBERS };
    format!("{INTRO}{numbers}\n\n{}\n\n{SETS}", parts.join("\n\n"))
}
