//! The guide's topic about the edges of things: frames that one draws, the window's own buttons, and the lines and cuts
//! that Glint has for them.

use crate::making::agent::names::{BUTTONS, FRAMES};

const TEXT: &str = r#"# Frames, buttons and edges

A frame is a drawing that goes round a part of the window in the place of its line: brass corners, stitches, a border of
pixels, torn paper. It is one drawing for all sizes of that part. Nothing makes a window look more like a thing that
somebody built, and nothing is sooner too much: one or two parts have one, and the rest is plain.

## Which there are
{frames}.
The name is "frame-" and the word before the bracket: "frame-card". `draw` sets what shows it: `marks` "frame" for
"frame-selected", and `tiles` "card" for "frame-card".

## How it is cut
viewBox 0 0 96 96, and one unit is one pixel on the screen. A rectangle that isn't drawn says where the middle is:
<rect id='slice' x='28' y='28' width='40' height='40'/>
- The four corners outside of it keep their size, whatever size the part has. All that is an ornament belongs there.
- The four edges between them are drawn out along the part, so there is only what is the same all the way: a line, two
  lines, a ribbon. With data-repeat='tile' on that rectangle they are repeated in place of that, for stitches, rivets and
  meanders. What is on them has to go on without a seam then.
- The middle is drawn out over the part. Leave it empty, so that one sees what is there. Only "frame-selected" needs one:
  nothing else shows what is selected, so lay @color at fill-opacity .12 to .2 into it.
- Nothing is wider at the edge than about 10: words begin 12 to 16 pixels from it.
- A row that is selected, a field and a button are 28 to 34 high. Corners of 28 don't fit into that, and are made
  smaller. For these take viewBox 0 0 48 48 and a slice that begins at 8 to 12.
@color is the accent, and so is all that the frame is for: @text or @folder make it quieter. The corners of the part
itself are cut by `corners`: "square" goes with a frame with square corners, or something looks out behind it.

## Three to learn from
Brass corners on a thin line, for a card, a sheet or the header:
<svg viewBox='0 0 96 96'><rect id='slice' x='28' y='28' width='40' height='40'/>
<path d='M28 2.5h40M93.5 28v40M68 93.5H28M2.5 68V28' fill='none' stroke='@color' stroke-opacity='.45'/>
<path d='M3 28V3h25M68 3h25v25M93 68v25H68M28 93H3V68' fill='none' stroke='@color' stroke-width='3'/>
<path d='M7 7h7l-7 7zM89 7v7l-7-7zM89 89h-7l7-7zM7 89v-7l7 7z' fill='@color'/></svg>
Stitches, which are repeated:
<svg viewBox='0 0 96 96'><rect id='slice' x='16' y='16' width='64' height='64' data-repeat='tile'/>
<path d='M20 5h8m8 0h8m8 0h8m8 0h8M20 91h8m8 0h8m8 0h8m8 0h8M5 20v8m0 8v8m0 8v8m0 8v8M91 20v8m0 8v8m0 8v8m0 8v8
M5 11v-1a5 5 0 0 1 5-5h1M85 5h1a5 5 0 0 1 5 5v1M91 85v1a5 5 0 0 1-5 5h-1M11 91h-1a5 5 0 0 1-5-5v-1' fill='none'
stroke='@color' stroke-width='1.8' stroke-linecap='round'/></svg>
What is selected in an old game, small enough for a row:
<svg viewBox='0 0 48 48'><rect id='slice' x='8' y='8' width='32' height='32'/>
<path d='M6 3h36v3h3v36h-3v3H6v-3H3V6h3z' fill='@color' fill-opacity='.16'/>
<path d='M6 0h36v3h3v3h3v36h-3v3h-3v3H6v-3H3v-3H0V6h3V3h3zM6 3v3H3v36h3v3h36v-3h3V6h-3V3z' fill='@color'
fill-rule='evenodd'/></svg>

## The buttons of the window
{buttons}, each in viewBox 0 0 14 14 and seen 14 pixels high. @color is the color of words there. One has to
know them at once: something low, something open, something that ends. One that you don't draw is Windows' own. Together
with `change_theme`:
{ "buttons": "own", "drawings": {
"btn-min": "<svg viewBox='0 0 14 14'><path d='M2 11h10' stroke='@color' stroke-width='2' stroke-linecap='round'/></svg>",
"btn-max": "<svg viewBox='0 0 14 14'><path d='M7 2l5 9H2z' fill='none' stroke='@color' stroke-width='1.8' stroke-linejoin='round'/></svg>",
"btn-close": "<svg viewBox='0 0 14 14'><path d='M3 3l8 8M11 3l-8 8' stroke='@color' stroke-width='2' stroke-linecap='round'/></svg>" } }

## Edges without a drawing
`cornerShape`, `lineStyle` and `lineWidth` cut and line every part, and `lines` says how plain that is. `marks` has
"brackets", ticks as in a viewfinder, and "glow". Sets that go together:
- Machine: { "cornerShape": "chamfer", "corners": "round", "lineStyle": "bevelRaised", "lineWidth": "thick",
  "meterStyle": "segmented", "crumbStyle": "slashes", "strokes": "sharp", "marks": "brackets" }
- Magazine: { "tabs": "top", "tabShape": "editorial", "railStyle": "ruled", "headCase": "upper",
  "headTracking": "editorial", "lines": "clear", "corners": "square", "depth": "none" }
- Neon, with a dark window: { "lineStyle": "glow", "lineWidth": "medium", "headEffect": "glow", "marks": "glow",
  "cornerShape": "squircle", "icons": "neon" }
- Carved wood: { "lineStyle": "ridge", "lineWidth": "bold", "corners": "slight", "depth": "deep", "crumbStyle": "pills" }"#;

/// Names with what each of them is.
fn told(all: &[(&str, &str)]) -> String {
    let all = all.iter().map(|(name, what)| format!("{name} ({what})"));
    all.collect::<Vec<_>>().join(", ")
}

/// What the topic says.
#[must_use]
pub fn frames() -> String {
    let buttons = BUTTONS.map(|(name, what)| format!("\"btn-{name}\" ({what})"));
    TEXT.replace("{frames}", &told(&FRAMES))
        .replace("{buttons}", &buttons.join(", "))
}
