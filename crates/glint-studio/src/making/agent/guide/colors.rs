//! The guide's topic about colors: what each is for, and how a palette holds together.

use crate::making::agent::told::said_of;
use crate::making::agent::values::of_sides;
use crate::making::options::is_before;
use crate::making::wholes::{Takes, what};

const TEXT: &str = r##"# Colors

Each side is an object with colors by what they are for: { "light": { "window": "#e8dcc4", … }, "dark": { … } }. Glint
works out all that you don't name.

## The seven that you always name
- window: the title bar and the sidebar, the frame round everything.
- sheet: what the files lie on, the largest part of the picture. One calm color.
- panel: menus and the toolbar. In the light a little lighter than the sheet or white, in the dark a step lighter than
  the sheet.
- text: names, and everything else that is read.
- quiet: dates, sizes, headings in the sidebar.
- accent: what is selected or on. One strong color. As "#ff8f70 to #f2c14e" it goes to a second one, which drawings know
  as @second.
- folder: all folders, and with that the second color that one sees most.

## The others, when the idea needs them
title, sidebar, toolbar, preview (each part apart from the window or the sheet), card (rows and tiles where they are
cards, the boards of shelves), head (behind the header, with headCover "block" or "card"), selection (the ground of the
selected row), line, glow (the light behind the window, with glowFrom "own"), patternColor, weatherColor.

The eight that tell files and places apart: red (pictures), orange (music, archives), yellow (shortcuts), green (tables,
downloads), teal (programs' files), blue (documents), purple (videos, code), pink (gallery). Name all eight as inks of
one box: as strong and as light as each other, and each with a little of your ground's hue. Without that, Glint's own
bright ones stand in your theme like strangers. Or make them softer with `tones`: "muted", "pastel", "two", "one",
"ink". Glint's own pictures of files make these colors fuller and brighter than you write them; a "file" that you draw
with @color has them just as they are.

window, title, sidebar, head, toolbar, preview, accent, selection and glow can go from one color to another: "#0b2a3c to
#030a14 at 180". The number is where it goes to: 180 down (as without a number), 90 to the right, 0 up. Keep the two
near each other in a ground: a sky, not a rainbow.

## What Glint changes by itself
What can't be read isn't shown as you wrote it, and the answers say so. Stay within this, and nothing is changed:
- window, sheet and panel are plainly light or plainly dark: in the light no darker than about #aaaaaa, in the dark no
  lighter than about #494949. Middle tones are for what is small.
- text, quiet and accent are read on the window, the sheet and the panel alike, and the hardest of the three counts: a
  contrast of 4.5 or more. Good is 9 or more for text and 5 to 6 for quiet.
- So a light window has to be bright, about as bright as #cfe3ea or #e4dcc8. On a darker or more colorful one your
  accent and your quiet text turn dark and brown. If you want that window, take a darker accent yourself.
- folder has 1.5 on the sheet, the eight signs 1.9.
One exception makes strong themes: a dark window round a light sheet (a page on a desk), or a light one round a dark
sheet. Name a dark `window` in `light`, and Glint turns the words in the sidebar and the title bar light.

## How to choose them
1. The grounds have one hue, the idea's, and little of it. In the light, the window is a little darker and more colorful
   than the sheet: "#e4dcc8" round "#fbf7ec". In the dark, the window is darker than the sheet or the other way round,
   but two clear steps apart: "#141b26" round "#1c2533", panel "#263143".
2. The text is the same hue, very dark or very light: "#2d2a22", "#ece6d6". Never #000000 or #ffffff.
3. The accent is what the eye goes to. Take it from across the wheel, or from beside the ground's hue but much stronger.
   It appears in small places only.
4. Folders have a third color of middle strength that is neither the accent's hue nor the ground's.
5. The dark side keeps the hues of the light one: accent and folders a little lighter and softer there, grounds deep,
   and one thing that shines.
Say the colors in words before you write them ("oat linen, indigo thread, a red button"). If the words don't belong
together, the colors won't.

## The light behind the window
`glowFrom` "own" takes `glow` from each side, and `glowShape` says where it is: "corner" over the sidebar, "lamp"
from the middle of the top, "horizon" from the foot, "corners" from two, "whole" everywhere. `glowStrength` 20 to 60
is enough. For paper, cloth, print and flat things there is none: `glowStrength` 0."##;

/// What there is beside that by now.
const MORE: &str = r##"

## More ways from one color to another
`sheet` can go from one color to another too, and all ten in more ways than along a line between two:
- "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135": two to eight colors, and where one is reached if not evenly. oklch goes
  round the wheel, oklab as the eye mixes them, srgb as screens do, which is often gray half way.
- "radial(#ff4d8d, #1b1030 at 25% 20%)": out of a point that is so far across and down.
- "conic(#ff4d8d, #40c9ff, #ff4d8d at 50% 40% from 45)": round a point. Let it end as it begins.
- "mesh(2x2: #1b1030, #402060, #0b2a3c, #30506a)": two or three rows and columns of colors that flow into each other,
  row by row: a sky. "#402060 +10 -5" moves one by so many percent.
A ground is still a ground: the more ways it goes, the nearer to each other are its colors.

## What code and disks look like
These three stand in `light` and in `dark`, as the colors do:
- syntax: the colors of code in the preview, and of lines that were added, changed and removed: { "dark": { "syntax": {
  "keyword": "#c678dd", "string": "#98c379" } } }. There are {syntax}.
- treemap ({treemap}): the map of a disk's sizes.
- driveBar: the bar of a drive in the sidebar and in This PC. One color.

## What else a side can have for itself
These can stand in `light` or in `dark` too, for that side alone: {sides}. And material, backdropFx and postFx, which the topic "living" has: glass by night and paper by day are one theme."##;

/// What the topic says.
#[must_use]
pub fn colors() -> String {
    if is_before() {
        return TEXT.to_owned();
    }
    let syntax = match what("syntax") {
        Some(Takes::Object(syntax)) => syntax
            .fields
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    };
    let treemap = what("treemap").map(said_of).unwrap_or_default();
    let more = MORE.replace("{syntax}", &syntax).replace("{treemap}", &treemap);
    let more = more.replace("{sides}", &of_sides().join(", "));
    [TEXT, &more].concat()
}
