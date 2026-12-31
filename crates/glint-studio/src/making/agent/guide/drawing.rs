//! The guide's topic about large drawings: what Glint takes, where one is seen, and how to make it good.

/// What the topic says.
pub const DRAWING: &str = r#"# Drawings

A drawing of your own is what makes a theme one that nobody has seen before. You write SVG, and see it at once in the
answer of `draw`. Decide what stands where, in numbers, before you write.

## What Glint takes
- <svg viewBox='…'> with path, rect, circle, ellipse, line, polyline, polygon, g, defs, use, symbol, linearGradient,
  radialGradient, stop, clipPath, mask. No text (draw letters as paths), image, filter, pattern, marker, style sheet or
  animation.
- Colors stand at the shapes: fill='#c9352c', or a color of the theme by its name: @accent @second @text @quiet @folder
  @window @sheet @panel @red @orange @yellow @green @teal @blue @purple @pink. @green-40 is 40 of 100 parts of it on the
  window's color: pale by day and dim by night without a word more. Use names for all that has to fit both sides, and #
  for what has a color of its own, such as a red engine.
- Write attributes with ' and one digit behind the point. A good drawing has 2 to 10 KB, and a large scene with a figure
  in it 20 to 50. More than 64 is refused.
- Nothing has an outline by itself, and what has no fill is black.

## "head": behind the header, where your theme shows its face
viewBox 0 0 2000 100. It is as high as the header and ends where that ends, at the right. What there is no room for at
the left isn't seen:

| `head` | the header's height | seen in a small window | in full, beside the name | seen beside a preview |
| --- | --- | --- | --- | --- |
| "poster" | 138 pixels | x 1420-2000 | x 1800-2000 | x 1650-2000 |
| "huge" | 108 | 1260-2000 | 1750-2000 | 1560-2000 |
| "large" | 80 | 1000-2000 | 1660-2000 | 1400-2000 |
| "regular" | 66 | 790-2000 | 1590-2000 | 1270-2000 |

- So the main thing stands at the right end, about x 1800 to 1980, and may be 40 to 95 high. A large window shows twice
  as much: what belongs to it goes on to the left as far as x 800, in smaller and quieter things.
- The words begin where the seen part begins, wherever that is just now: the name from y 30 to 68, and a line of small
  text from y 70 to 88. They are 150 to 300 long. Everything behind them is made paler, as far as it takes to read
  them. Ground, hills, water, wagons, a fence are good there.
- What makes words hard to read all the same is a line that runs through them, and small bright spots between the
  letters. So a horizon, a rail or the edge of a quay lies at y 90 or lower, or over y 28, or it ends before x 1880.
  Lit windows and stars that count stand right of x 1850, and to the left of that there are only few and dim ones.
- With `headAlign` "center" the name is in the middle, and both ends are in full: x 1420-1500 and 1920-2000 for
  "poster". Where the left end is depends on the window's width. So draw something that goes on evenly from x 0 to 2000,
  such as a row of plants, a fence, a skyline.
- What you draw may also have a ground of its own that fills all of the viewBox, such as a night sky or the deep sea.
  Then it is a wide picture over the files. It ends at the files with a plain edge, so let it end in something there: a
  shore, a wall, a line.
- y 100 is the header's foot, and right under it the list begins. Things stand on a ground there, or hang from y 0.
  Nothing floats in the middle but what flies.
- The gallery shows a theme as a card with a close-up of this drawing: about 100 units of it, where there is most to see
  between x 1600 and 2000. So let the main thing be whole in a part of that size.
- Have the ground fade out at its left end, or else a very wide window shows an edge there:
<defs><linearGradient id='f' x1='900' x2='1400' y1='0' y2='0' gradientUnits='userSpaceOnUse'>
<stop offset='0' stop-color='#fff' stop-opacity='0'/><stop offset='1' stop-color='#fff'/></linearGradient>
<mask id='m' maskUnits='userSpaceOnUse' x='0' y='0' width='2000' height='100'>
<rect width='2000' height='100' fill='url(#f)'/></mask></defs>
<g mask='url(#m)'>… the ground and all that goes on to the left …</g> … the main thing …

## "scene": behind the whole window
viewBox 0 0 1600 1000. It fills the window: its foot is always seen, and at the top and the sides something is cut off.
- With a sheet that hides it (`seeThrough` 0 to 50) one sees it in the sidebar and in a strip at the top: the lower
  left corner is its stage, x 0 to 200 and y 700 to 1000 in every window, up to x 370 in a small one. With `sidebar`
  "end" that is the right corner. The last words of the sidebar, its tags, come down to there in a small window: to
  y 830 with `tabs` "sidebar", else to y 690. What is strong stands lower than they do, and only pale things behind
  them. The very last row, Settings, is at the foot itself, y 950 to 990: keep that strip quiet, x 0 to 200, or have a
  sticker with "keepsClear" stand there instead, which lifts Settings over it.
- With `sheet` "open", or `seeThrough` over 60, it is behind the files too. Then keep x 380 to 1600 calm: large
  quiet shapes, no small bright ones, everything that counts under y 750.
- Where there are words over it, it is made paler in the light and darker in the dark. So it may be a little stronger
  than you want to see it.
- Its ground is the window's color, so draw no rectangle all over it, or one that goes softly from @window to something
  else.

## "pattern": a tile all over the window
Its viewBox is its size in pixels, such as 0 0 64 64. What leaves it at one edge comes in at the opposite one. Few thin
shapes in @text-20 or @accent-20, and `patternStrength` 30 to 100. It is behind the sheet, and seen through it a
little.

## One side alone
"head-light" and "head-dark", "scene-dark", "folder-dark" and so on are for one side, as with any name: the sticker
"own:lamp" is "lamp-dark" in the dark, or "lamp" where there is none. Draw the night as the same place: the same shapes in
the same spots with lit windows, a moon, a beam of light, darker grounds. Give `draw` the first one as "head", and then
"head-dark". What has "lamp-dark" alone and no "lamp" isn't there at all in the light.

## How it gets to be good
1. Write down the boxes first: "ground y 74-100; engine x 1880-1976, y 17-72; four wagons to its left, each 80 wide, 6
   apart".
2. Build each thing of a few large shapes in the right proportions. Then a lit part (white at fill-opacity .25, always
   from the same side), a part in the shade (black at .15), and two to four details that say what it is: a window, a
   handle, a wheel.
3. What is far is pale and simple (@green-30), what is near is strong (@green-70) and overlaps it. Three such layers
   make a landscape.
4. Draw a thing once in <defs> and use it often, in other sizes and places, never in even steps for what grew by itself.
   transform='translate(400 0) scale(-1 1)' turns it round.
5. Smooth lines: C and S for hills, water and backs, with few points. Straight ones for what people built.
6. The same hand everywhere: one kind of corner, one width of line, the same six colors in the head, the folders and the
   stickers.
7. Look at the picture and be strict. Does each thing look like what it is? Is it large enough? Wrong proportions are
   what one sees first: change the numbers and draw it again under the same name."#;
