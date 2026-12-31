//! The guide's first topic: what a window is made of, how to find an idea, and in which order to work.

/// What the topic says.
pub const START: &str = r#"# How to make a theme that people love

## What you are changing
Glint is a file explorer for Windows. This is its window, from the back to the front:
1. The window itself: the title bar at the top (48 high) and the sidebar at the left (240 wide: open tabs, places,
   disks, and Settings at its foot). It has one color or two, and on it lie a soft light (the glow), a scene, a pattern
   and weather.
2. The sheet: what the files lie on, all the rest of the window. A little of the window is seen through it.
3. The header, at the top of the sheet: the folder's picture and name in large letters. Behind it is room for a drawing
   as wide as the sheet. This is where a theme shows its face.
4. The files: a list with small icons (18 pixels), or tiles with large ones. People read this all day.
5. The toolbar at the foot of the sheet, and menus: the panel.
6. Stickers, on any of these.
Everything has a light side and a dark side. The person sees one of them now (every answer of `see_theme` says which):
begin with that one.

`get_theme` says what is on. If the wish is about that, change it and keep the rest. If it is about something else,
send `anew` with your first `change_theme`: else what is left of the other theme shows through yours.

## First the idea
Before the first change, finish this sentence: "It is like …". A place at an hour, or a thing that somebody made: a
harbor before sunrise, a tin toy, a page of pressed flowers. Never only a color or a mood. If the person gave you only a
mood, find the place for it. Then take from the idea:
- Colors: a ground, what lies on it, one strong accent, and another for folders. Four are enough, taken from what one
  would see there.
- How things are made there: cut, stitched, printed, blown, carved. That decides `corners`, `lines`, `depth`,
  `strokes`, and how you draw everything.
- The letters that somebody would write there: `headFont`.
- What a folder is there: a crate, an envelope, a shell. This is what makes people smile. And what stands for a file,
  for Home, for the bin?
- The one thing that they remember: the drawing behind the header, or one large sticker. One thing is loud, all else is
  quiet.
Tell the person your idea in one sentence before you begin.

## Then in this order
1. `change_theme` with see "window": the colors of both sides, shapes, fonts, light, header. This is most of what one
   sees, so get it right before you draw. Read the topics "colors" and "options" for it.
2. `draw` "head". Read the topic "drawing" first, and "figures" if there is a person, an animal or a machine in it.
3. `draw` "folder", then the folders that have a place of their own (home, documents, downloads, pictures, music,
   videos), "file" and "place". Read the topic "icons" first.
4. A scene behind the window or a pattern on it, if the idea needs one. Quiet: it is a ground.
5. One or two stickers, and the `emblem` in the title bar. See the topic "stickers".
6. `see_theme` with side "both", and `check_theme`. Mend what is weak. Then `finish`.
Each call is a step that the person sees happen and can take back, so make steps that mean something. The topic
"example" has a whole theme, call by call: a painted toy by day. "example_night" has one made of light in the dark.

## What the best themes have in common
- A header with a face: `head` "huge" or "poster", the name in a font of its own, a drawing behind it, and nothing
  that counts beside it: `headChips` false, `headBand` false, and mostly `headPicture` false.
- Calm ground under the files. Every strong color has its reason.
- No light by chance: `glowStrength` 0, or `glowFrom` "own" with a `glow` of theirs on each side. As Glint comes,
  each folder throws a light of another color over your window.
- `backdrop` "solid", so that the person's desktop doesn't shine through your colors.
- A sheet that belongs to the idea: "islands" for things that lie on a table, "open" for a wide view, "card" for a page.
- Folders, files and places from the same hand as the header: the same line, the same corners, the same few colors,
  light from the same side.
- A dark side that is a place of its own: the same harbor at night, with lit windows, and not the light side turned
  over.

## How to judge a picture
Look at it as if a stranger had made it, and say to yourself what is weak. There is always something.
- Squint. What do you see first? Is it the right thing, and is it only one?
- Read the list. Is anything beside or behind the words that disturbs you after an hour?
- Are the window, the sheet and the panel three clear steps, or one gray? Do folders stand out, and is the selected row
  plain to see?
- Is a drawing cut off, too small, floating without a ground, or of another kind than the others? Does it look like clip
  art? Then draw it again: larger, simpler, with fewer shapes.
- Would you know the idea without the name?
Mend the weakest thing, look again, and stop when the next change would only be another one and not a better one.

## What goes wrong most often
- Too much: five stickers, a strong scene and a pattern at once. Take one away.
- Grounds that are too colorful. What is large has little color, what is small has much.
- Folders in the color of the accent: then all of them look selected.
- Pure white and pure black. A little of the idea's hue is in every ground and in the text.
- A header whose drawing has its main thing at the left, where the name is and nothing is seen of it.
- Only one side was looked at.
- Words of others: no brands, logos, known characters or lines from songs and the web. If somebody asks for one, take
  the feeling of it and make something that is yours and theirs."#;
