//! The guide's topic about what is stuck on the window, and the small signs of a theme.

use crate::making::agent::window::MARKS;
use crate::making::options::is_before;
use crate::making::theme::most_stickers;

/// The drawings that come with Glint.
const ART: &str = "astronaut bonsai bookshelf cactus cassette cat-peeking cat-sitting cat-sleeping computer crane-origami \
     dog-waiting fern fox ghost hot-air-balloon koi lantern lighthouse monstera moon mushroom octopus owl \
     paper-plane poppies record-player ringed-planet robot rocket sailboat snail teacup turtle typewriter whale \
     wheat";

const TEXT: &str = r#"# Stickers and signs

A sticker is a drawing of any size that keeps to a corner, a side or the middle. One or two that belong to the place are
enough: a lamp that hangs into the header, a cat asleep on the lower edge, a stamp. Each has to stand, hang or lie on
something. A sticker in the middle of nowhere looks like an advertisement.

## Where there is room
- The foot of the sidebar: "on": "sidebar", "at": "bottom", up to 200 wide and 150 high, and always with "keepsClear":
  true. The rows end over it then, and nothing is written on what stands there. Without it the last row, Settings, is
  written right across it, and so it is across a sticker on the "window" in that corner. It is there only while it
  needs no more than a third of the sidebar's height. A faint mark can go without it.
- The right end of the header: "on": "head", "at": "top-end" to hang from its top (y 0) or "bottom-end" to stand on its
  foot (y 0). It is behind the words, and right under them it is made paler, as far as it takes to read them. So a face
  or a hand stands where no name comes, and `room` has it go before one does. A "small" header has no room for a
  sticker. With a drawing "head" of yours you don't need any. The gallery shows one large on the theme's card that is at
  "top-end", has a `room` and comes down to the header's foot. One at "bottom-end" is small there.
- Under the header: "on": "files", "at": "top-end", with the header's height as its `y` (138 for "poster", 108 for
  "huge"). What shines or stands in the header goes on there: its light on the floor, its mirror in the wet ground. It
  is behind the names of the files, so draw it fading out downward, with `strength` 15 to 40.
- Out of the header: "on": "breakout", "at": "bottom-end". It stands in the header as with "head", and where it is
  higher than that it goes on over the tabs and the title bar: the ears of a cat, the mast of a ship, a hand that
  waves. This is what people remember of a theme. Keep it left of minimize, maximize and close (`x` 150 or more).
- The lower right corner of the files: "on": "files", "at": "bottom-end". Words are over it, so a large quiet one, with
  `strength` 20 to 50.
- Over everything: "on": "top". Only small, and only where nothing is pressed: on the upper edge of the sheet
  ("top-end", x 150, y so that it sits on the line), never over the toolbar, the tabs or minimize, maximize and close.
- x and y are pixels from there into the window; less than 0 goes over the edge. `size` is its height.
- `room` is for one that long names or a narrow window would meet: it is there only where its part of the window is
  at least so many pixels wide. A header is between 280 and 1500 wide, and about 700 with the preview beside it.

## What moves
A still theme is a picture. With one or two things that move slowly it is a place. `moves` is:
- "floats": up and down by a few pixels, for a balloon, a boat, a ghost, a figure in the air.
- "drifts": to one side and back, slower and farther, for leaves, mist, scarves, fish.
- "glows": it turns pale and comes back, for light: a lamp, embers, a hologram. Best of all is a drawing that is
  nothing but a soft light, a circle with a radial gradient from a color to nothing, right over the flame or the window
  that it comes from. That one glows and the picture under it stays.
- "passes": all the way across and in again at the other side, for clouds, birds, a train. Only on "window", or small
  ones on "head", where words are never lost in them. Never on "top".
What stands on something stays still, and so do faces, hands and words. Take what moves out of a larger drawing and make
it one of its own. Two with the same drawing and the same `size` move together, which is right for one figure that is on
two layers. Lights that shouldn't blink together get sizes that differ by a pixel or two. The person's window has to be
in front for it, and nothing moves for those who have switched Windows' animations off: the still picture has to be
right by itself.

## What one can be
- "own:lamp": your own, best made with `draw`: { "name": "lamp", "svg": …, "place": { "on": "head", "at": "top-end",
  "x": 40, "y": 0, "size": 90 } }. Its viewBox may have any shape. Leave no air round it in the box, so that it stands
  where you say.
- "words:Est. 1924": up to 40 letters in the header's font. Few themes need them.
- A drawing with letters or digits in it gets "mirrors": false on its sticker. It goes to the other side with all the rest
  where one reads from the right, but isn't turned round, as letters in a mirror can't be read.
- "art:lighthouse": one of Glint's own drawings, in the theme's colors: {art}. The pictures that you get show them only
  as a gray shape. They are good, but many themes have them: rather draw one yourself.
- An emoji, or a sign by its name from Lucide. In pictures you see these: {marks}.
In a list of your own there can be {most}, and the first is the furthest back. `stickers` in
`change_theme` takes the place of the whole list.

## The two signs
- `emblem` is in the title bar, 20 pixels high, where Glint's mark is: the one thing that stands for your idea, as
  simple as a coat of arms. draw with "for": "emblem". It is seen in every theme, so make one.
- `folderSign` is on every folder that has no drawing of its own kind, where folders are large. With a drawing
  "folder" of yours it stands at its `mark`."#;

/// What there is beside that by now.
const MORE: &str = r#"

## More that they do
- More ways to move: "swings" to and fro round its `pivot`, which is "top" for a lantern on a chain and "bottom" for
  grass; "breathes", for who is asleep; "orbits", for a moon; "bobs", for a boat: it tilts too. `speed` and `reach` (0 to
  100, 50 by itself) say how fast and how far. Under 40 is calm.
- `parallax`: { "pointerX": 12, "pointerY": 8, "scrollY": 20 }, each from -100 to 100. It goes that far with the
  pointer and with the files as they are scrolled. Three layers of a landscape with 5, 12 and 25 have depth.
- `frames`: up to eight more drawings that are shown after its own one, `fps` (0 to 24) of them in a second, and with
  `pingPong` back again: an eye that closes, a flame, a tail. All in the same viewBox. 2 to 6 are enough.
- `mode` "dark" or "light": it is there on that side alone."#;

/// What the topic says.
#[must_use]
pub fn stickers() -> String {
    let more = if is_before() { "" } else { MORE };
    let marks: Vec<&str> = MARKS.iter().map(|(name, _)| *name).collect();
    let holes = [
        ("{art}", ART),
        ("{marks}", &marks.join(", ")),
        ("{most}", &most_stickers().to_string()),
    ];
    holes
        .into_iter()
        .fold([TEXT, more].concat(), |text, (hole, said)| text.replace(hole, said))
}
