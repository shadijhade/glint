//! The guide's topic for who is given all the time that they need: how a theme becomes the most that it can be.

use crate::making::theme::{most_drawings, most_stickers};

const TEXT: &str = r#"# The most that a theme can be

The person gives you the time that it takes and wants to be amazed. All that the other topics say holds. This comes on
top of it: forty calls and more, and nothing in the window that you haven't decided. They watch you, so say every few
steps what comes next.

## On paper first
Before the first call, decide in words and numbers:
- The place, and an hour of it for each side: noon and midnight, before the rain and after it, the shop open and closed.
  What is other in the second one? Never only the colors: the lamps are lit, somebody has gone home, the tide is in.
- The light of each hour: where it comes from, and its color. Everything that you draw has its lit side there, its
  shade away from it, and what is near a lamp has a little of the lamp's color.
- The star: the one thing that is looked at first. And something small that one finds on the third day: a cat behind a
  window, a second moon in the water, a ticket on the floor.
- Eight colors by the names of things in that place, for each side. Every drawing is made of these.
- A list of all that you will draw, with where each stands, what it is made of and what moves.

## Two paintings for the header
"poster" or "huge", with "head-light" and "head-dark" as two paintings of the same place from the same spot: the same
outlines, another hour. Each has 60 to 200 shapes and 10 to 40 KB. Paint each in three goes, under the same name, and
look at it after every one:
1. Planes: the sky or the wall, what is far, the middle, what is near. Far is pale, bluish and simple, near is dark or
   strong and is cut off by the edge. Three groups of values, and one could tell the place from them alone.
2. Light: the lit side and the shade of each thing with a hard edge, a rim toward the light, light that falls on the
   ground, haze between the planes as wide soft gradients, what is mirrored in water or glass.
3. Life: the figure or the thing that it is all about, larger than you think; then small things in three sizes, close
   together in two or three places and nowhere else: windows, leaves, birds, sparks, signs without letters.
Clouds, leaves, waves and stones never stand in even steps or in one size. What is round has a hard bright edge toward
the light and a soft shade below.

## The window is the same place
- "scene-light" and "scene-dark" go on behind the sidebar and the title bar with what the header began: the same hill, the
  same wall, the same sky, quieter and larger. With a clear stage at the lower left.
- `sheet` "islands" or "card" lets one see more of it, and glass still more, if there is glass in the topic "options".
- Weather belongs to the hour: name `weather` and `weatherColor` in `light` and in `dark`, each with its own.
  `weatherStrength` is one for both. `pattern` and `scene` can be others in the dark too.
- Light falls out of the header onto the files, and wet ground mirrors it: a faint sticker under the header does that.

## All that one touches
- "folder" and all seven kinds of it, each with another thing in it that belongs to the place, and not another sign.
  Where a folder is open, lit or closed at night, draw "folder-dark" and the seven for the dark too.
- "file", and image, video, audio, archive, code and text as things of their own.
- "place", and home, desktop, downloads, bin, drive and cloud as things of their own, simple enough for 16 pixels.
- The emblem, and options for all parts: corners, lines, marks, tabs, address, toolbar, rows, tiles, strokes, fonts. None
  is left as it comes unless that is right for the place.

## What lives
Three to six stickers that belong together, taken from the paintings: what glows over the lamps, one thing that floats
or drifts, one that passes far away, a figure at the foot of the sidebar with "keepsClear". A light that glows is a
drawing of its own: a circle that fades out, right over its lamp, and there only on the side that has the lamp on. Name
such a drawing with "-dark" alone, and it isn't there by day. If something stands in the header and moves, take it out of
the painting. Nothing that moves is over words, and no more than one thing moves fast enough to be noticed.

## Look at it as somebody who pays for it
At least four rounds of the whole window: `see_theme` "window" and "tiles" with side "both", "head", "icons". Each
time write down for yourself the three weakest things, and mend these before you add anything:
- Does one see the star first, and at a third of the size too? Is anything beside it as loud?
- Are both hours as good as each other? Mostly the second one was made in a hurry.
- Is a thing stiff, flat, cut off, crowded, or from another hand than the rest?
- Can the names of files be read for a whole day? What is behind them is calm.
- What would one take away? Take it away.
Then `check_theme`, both sides once more, and `finish`. In your last words tell them the thing that one finds on the
third day only by a hint.

## How much there can be
64 KB for one drawing, 440 KB for all, {drawings} drawings, {most} stickers. One digit behind the point, <use> for what
repeats. A painting of 30 KB takes you a few minutes to write: that is what the time is for."#;

/// What the topic says.
#[must_use]
pub fn masterpiece() -> String {
    TEXT.replace("{drawings}", &most_drawings().to_string())
        .replace("{most}", &most_stickers().to_string())
}
