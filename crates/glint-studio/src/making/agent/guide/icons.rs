//! The guide's topic about small drawings: folders, files and places.

use crate::making::agent::names::Use;
use crate::making::options::is_before;

const TEXT: &str = r#"# Folders, files and places

People see these all day, and smile at them on the first. Ask what a folder is in the place that your idea comes from: a
wagon with its load, a specimen envelope, a crate, a porthole, a drawer. Then what a file is there: a ticket, a label, a
shell. Draw all of them with the same few shapes, so that they are a family.

## How they are seen
- viewBox 0 0 48 48. In a list a folder or a file is 18 pixels high, in the sidebar a place is 16, in tiles they are 96.
- So the outline alone has to say what it is: one clear shape that fills the box from about 3 to 45, all of them on the
  same ground line. Lines are 2.5 wide or more. Details may be lost at 18 pixels, but must not make dirt there.
- They lie on the sheet (places: on the window) in the light and in the dark, and on a selected row in the accent. A
  folder has a color of its own that stands out from all three.
- Colors: @folder is the theme's color of folders. In files and places @color is the color of the kind (pictures red,
  music orange, tables green …), so that one drawing does for all. @light and @dark are a lighter and a darker one of
  the same. White at fill-opacity .3 for the lit edge, black at .2 for the shade.
- <rect id='mark' x='15' y='15' width='18' height='18' fill='#fff'/> isn't drawn: it is the place where Glint puts the
  sign of the kind, a note or a picture, in that color. Give "file" and "place" one, or else all kinds look the same.
  For places it should be large: 24 by 24.

## Which there are
- "folder" is all folders. For one alone: {folders}. Draw these seven too: the same folder with something
  else in it.
- "file" is all files. For one kind: {files}. One "file" with a mark is enough; draw image, video, audio,
  archive if you have a good thought for them.
- "place" is all signs in the sidebar. For one: {places}.

## How to give them
Together, with one `change_theme` and see "icons", so that you judge them side by side:
{ "step": "Wagons, tickets and signs", "see": "icons",
  "changes": { "drawings": { "folder": "<svg …>", "folder-music": "<svg …>", "file": "<svg …>", "place": "<svg …>" } } }
The picture has them large and in all small sizes. Look at the small ones first. Then `see_theme` with what "tiles".

## Three to learn from
A folder that is a wagon. The load is behind it, and is all that is other in "folder-music" and the rest:
<svg viewBox='0 0 48 48'><path d='M10 8l13-2 2 14-13 2z' fill='#fffdf6'/>
<path d='M25 5l12 2-2 15-12-2z' fill='#f0dfb8'/><path d='M4 18h40l-3 17H7z' fill='@folder'/>
<path d='M4 18h40l-.9 5H4.9z' fill='#fff' fill-opacity='.32'/>
<path d='M15 25v7M24 25v7M33 25v7' stroke='#000' stroke-opacity='.22' stroke-width='2.6' stroke-linecap='round'/>
<rect x='1' y='33' width='46' height='3.6' rx='1.8' fill='@text'/>
<circle cx='14' cy='38.5' r='6.5' fill='@text'/><circle cx='34' cy='38.5' r='6.5' fill='@text'/>
<circle cx='14' cy='38.5' r='2.4' fill='#e8b23a'/><circle cx='34' cy='38.5' r='2.4' fill='#e8b23a'/></svg>
A file that is a ticket, in the color of its kind and with its sign:
<svg viewBox='0 0 48 48'><path fill='@color'
d='M12 3h24a3 3 0 0 1 3 3v13a5 5 0 0 0 0 10v13a3 3 0 0 1-3 3H12a3 3 0 0 1-3-3V29a5 5 0 0 0 0-10V6a3 3 0 0 1 3-3z'/>
<path d='M12 3h24a3 3 0 0 1 3 3v6H9V6a3 3 0 0 1 3-3z' fill='#fff' fill-opacity='.25'/>
<rect id='mark' x='14.5' y='14.5' width='19' height='19' fill='#fff'/></svg>
A place that is an enamel sign:
<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='22' fill='@color'/>
<circle cx='24' cy='24' r='18.8' fill='none' stroke='#fff' stroke-opacity='.5' stroke-width='1.6'/>
<rect id='mark' x='11.5' y='11.5' width='25' height='25' fill='#fff'/></svg>

## Without drawing them
`icons` has nine ways in which Glint draws all of them itself, and `tones` says how colorful they are: "line" and
"ink" for paper, "neon" for the night, "block" for toys. Use that for an idea that is about grounds and light, and say
what a folder looks like only if you can make it better."#;

/// What there is beside that by now.
const MORE: &str = r#"

## A folder that stands open
In large tiles a folder with pictures in it shows two of them. A folder of yours does that once you have drawn its two
halves, "folder-back" and "folder-front", in the same box and the same place as "folder": the back is the wall behind the
pictures with the tab on it, the front is the pocket before them, from about 23 down to 41. The pictures stand between
the two, from 7 to 41 across and from 5 down, so the back is no higher than 8 there. One half alone does nothing. A
wagon is good for it: the pictures are its load. "folder-music-back" and "folder-music-front" are for that folder alone.

## Files by how their names end
"ext-rs" is all files that end in .rs, over what "file" and "file-code" say: a crab for rs, a snake for py, a coffee cup
for java. They have a `mark` as "file" does, or are a picture of their own. Up to 16 small letters and digits after
"ext-". Draw the three or four that the person has the most of, if they told you."#;

/// What stands behind a use for one kind alone, with what that is where its name doesn't say so.
fn kinds_of(used: Use) -> String {
    let name = used.name();
    let all = used.kinds().iter().map(|(kind, what)| {
        if what.to_lowercase().contains(kind) {
            format!("{name}-{kind}")
        } else {
            format!("{name}-{kind} ({what})")
        }
    });
    all.collect::<Vec<_>>().join(", ")
}

/// What the topic says.
#[must_use]
pub fn icons() -> String {
    let holes = [
        ("{folders}", Use::Folder),
        ("{files}", Use::File),
        ("{places}", Use::Place),
    ];
    let more = if is_before() { "" } else { MORE };
    holes.into_iter().fold([TEXT, more].concat(), |text, (hole, used)| {
        text.replace(hole, &kinds_of(used))
    })
}
