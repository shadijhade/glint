//! The guide's topic about what is more than one choice: a picture behind the window that lives, what things are made of,
//! what falls, other places and hours, and what is done to the whole picture.

use crate::making::agent::told::said_of;
use crate::making::wholes::{Object, Takes, what};
use glint_model::style::{BackdropPreset, OpCode};

const TEXT: &str = r##"# What lives, what shines, and what things are made of

All of this goes into `changes` beside `light` and `dark`. In `material`, `materials`, `postFx` and `moods` each name is
changed by itself, and null takes that one away. `backdropFx`, `emitters` and `cycle` are said whole every time. Each
example here can be given as it stands.

One of these is what people show to others. Three at once are switched off after a day. Take the one that your idea
can't do without. Some people have switched Windows' animations off, and nothing moves for them: the still picture has
to be right too.

## backdropFx: a picture behind the window that lives
One of these by its name: {backdrops}.
They are made of `window`, `accent`, what that goes to, and `glow`, so choose those first. How plain, how fast and how
large it is, each 0 to 100 and 50 by itself:
{ "backdropFx": { "kind": "caustics", "strength": 40, "speed": 30, "scale": 60 } }
It is seen in the title bar and the sidebar, round a `sheet` that is "islands" or "card", and through glass. A scene and
a pattern lie on it: take only one of the three.
Or make your own of up to 32 steps, which are worked out for every dot. This is a moon that mist goes before:
{ "backdropFx": { "kind": "custom", "strength": 60, "ops": [
  ["circle", "r1", "p", [0.9, -0.5], 0.3], ["smoothstep", "r1", 0.01, -0.01, "r1"],
  ["mul", "r7", "time", 0.03], ["vec", "r6", "r7", 0, 0], ["add", "r2", "p", "r6"],
  ["fbm", "r3", "r2", 1.4, 4], ["smoothstep", "r3", 0.4, 0.8, "r3"], ["mul", "r3", "r3", 0.7],
  ["mix", "r0", "@window", "@second", "r1"], ["mix", "r0", "r0", "@glow", "r3"]] } }
- A step is [what it does, where the outcome goes, what it is done with]. There are eight places, "r0" to "r7", each
  with up to four numbers. What is in "r0" at the end is the color.
- It is done with places, with "uv" (0 at the start and the top to 1), "p" (0 in the middle, -1 at the top, 1 at the
  foot, and wider across), "time" in seconds, "scroll", "pointer", colors ("@window", "@accent", "@second", "@glow",
  "@folder", "#rrggbb"), a number, or a list of one to four.
- What there is, with how many it takes: {codes}.
  smoothstep and clamp have their limits first and last: smoothstep from, to, of what; clamp of what, least, most. mix
  is from, to, how far. noise, worley and fbm take a point and how fine they are, fbm also of how many sizes. warp is a
  point and how far noise moves it. circle, box, ring and line say how far a point is from that, less than 0 inside:
  smoothstep 0.01, -0.01 makes a shape of it, 0.3, -0.3 a soft light. pick is of what, and which number of it from 0.
- Begin and end with "@window", so that words can be read on it: where they couldn't, Glint makes it paler. "time" times
  0.02 to 0.3 is slow enough to forget it.

## material, materials: what glass is made of
It needs `glass` to be "floats", "panels" or "all", and something behind it: a scene, a backdrop, colors that go over
into each other. `glassKind` is where it begins, and these say it closer, as numbers in brackets:
{material}
`materials` has the same for one part alone, over what `material` says: {parts}. floating is menus and dialogs.
- Water: { "glass": "all", "material": { "blur": 2, "refraction": 26, "bevelDepth": 28, "bevelProfile": "squircle",
  "dispersion": 12, "saturation": 140, "rimIntensity": 130, "causticShadow": 40 } }
- Ice: { "material": { "blur": 18, "refraction": 10, "bevelDepth": 14, "bevelProfile": "chamferFlat",
  "finish": "frostedCrystal", "rimIntensity": 150, "rimWidth": 10 } }
- A steel cabinet with a glass front: { "materials": { "sidebar": { "blur": 40, "finish": "brushedMetal",
  "saturation": 30, "refraction": 0 }, "sheet": { "blur": 4, "refraction": 14 } } }

## emitters: what falls, rises and drifts
A list of up to eight kinds, 900 specks in all. `weather` is the easy way to snow and rain: this is for what is yours.
Only `draw` has to be there:
{emitter}
`size` is the smallest and the largest in pixels, `velocity` is pixels in a second across and down (less than 0: back
and up), `sway` how far to the sides and how quickly, `planes` at how many distances from the eye they are.
- Embers: { "emitters": [{ "draw": "disk", "on": "window", "from": "bottom", "amount": 25, "size": [2, 5],
  "velocity": [4, -46], "sway": [14, 40], "life": "emberRise", "halo": true, "colors": ["#ffb15c", "#ff6a3c"],
  "mode": "dark" }] }
- Blossom that turns over as it falls: { "emitters": [{ "draw": "🌸", "from": "corners", "amount": 12, "size": [10, 22],
  "planes": 3, "velocity": [18, 34], "spread": 60, "sway": [40, 30], "tumble": true, "spin": 40 }] }
Behind words an `amount` of 10 to 30 is enough. On "top" there is room for five or six small ones.

## moods: a place that is otherwise
What is other in one kind of place, wherever that is: {places}.
Each can have {mood}. A color can be a blend, `headDrawing` is one of your drawings, and what you don't name stays:
{ "moods": { "music": { "accent": "#d9467a", "glow": "#d9467a to #6a3cc8" }, "recycle": { "weather": "leaves" } } }
Take it where it tells something: the music room is lit otherwise, the bin lies out in the rain. Two or three places are
a story, and all of them are a mess. `see_theme` with `place` "music" shows you the window there.

## cycle: a window that knows the hour
Two to six times of day, each with only what is other then. In between, one goes over into the next, for `light` and for
`dark` each:
{ "cycle": { "stops": [
  { "hour": 6.5, "light": { "window": "#ecdcd6", "glow": "#f2a68c" }, "glowStrength": 45 },
  { "hour": 12, "light": { "window": "#dfe8ea", "glow": "#bfe0ea" }, "glowStrength": 25 },
  { "hour": 20, "light": { "window": "#e3d6e6", "glow": "#b98ad0" }, "dark": { "window": "#1a1526" }, "glowStrength": 50 }
] } }
6.5 is half past six. A time can have {stop}. The light is seen as you say it with
`glowFrom` "own". Words have to be read at each hour: move the grounds only a little, and the light and the accent as
far as you like. `see_theme` with `at` "20:00" shows you an hour, and `check_theme` reads the words at all of them.

## postFx: what is done to the whole picture
It lies over everything, words too, and people read there all day. true is each as it comes, and in brackets is what it
can have:
{post}
- An old screen that one can still work at: { "postFx": { "crt": { "scanlines": 30, "mask": 15, "curvature": 10,
  "bloom": 30 } } }
- Film: { "postFx": { "grain": { "strength": 18 }, "vignette": { "strength": 25 } } }
print and dither are for posters: they cost the most, and small words the most of all.

What moves stands still in the pictures that you get, and what is done to the whole picture isn't in them: what a picture
leaves out is said beside it."##;

/// What each picture behind the window is, by its name.
const BACKDROPS: [(BackdropPreset, &str); 7] = [
    (BackdropPreset::Aurora, "curtains of light that hang from the top"),
    (BackdropPreset::FluidMesh, "colors that flow through each other"),
    (BackdropPreset::Caustics, "light on the floor of a pool"),
    (BackdropPreset::Nebula, "dust of two colors, with stars"),
    (
        BackdropPreset::SynthGrid,
        "a floor of lines that comes toward one under a low sun",
    ),
    (BackdropPreset::Isolines, "the lines of a map of hills"),
    (BackdropPreset::SilkWaves, "ribbons of silk"),
];

/// What each part of a material does.
const MATERIAL: [(&str, &str); 11] = [
    (
        "blur",
        "pixels: 0 to 4 is water, 12 to 24 frost, and over 40 only a haze is left",
    ),
    ("refraction", "how far its edge bends what is behind it"),
    ("bevelDepth", "how wide the cut of its edge is"),
    (
        "bevelProfile",
        "what that is cut as: a gem is chamferFlat, a lens concaveLens",
    ),
    ("dispersion", "a rainbow at the edge, as of a prism. 15 is much"),
    (
        "saturation",
        "the colors behind it: 100 as they are, 0 gray, 160 as of sweets",
    ),
    ("rimIntensity", "the light on its rim, 100 as Glint has it"),
    ("rimWidth", "how wide that is, in tenths of a pixel"),
    (
        "causticShadow",
        "the light that it gathers into its shadow, as a glass on a table",
    ),
    ("finish", "its surface"),
    ("lightMode", "pointer has the rim lit from where the pointer is"),
];

/// What each thing does that is done to the whole picture.
const POST: [(&str, &str); 6] = [
    ("crt", "the glass of an old screen"),
    ("print", "the dots of a newspaper, or two inks of a copier"),
    ("dither", "a few colors in place of many"),
    ("bloom", "light round what is bright"),
    ("grain", "the grain of film or paper"),
    ("vignette", "darker corners"),
];

/// What is said by names as `key`.
fn object_of(key: &str) -> Option<&'static Object> {
    match what(key)? {
        Takes::Object(object) => Some(object),
        Takes::List(each, ..) => match &**each {
            Takes::Object(object) => Some(object),
            _ => None,
        },
        _ => None,
    }
}

/// All names of an object, each with what can stand there.
fn fields_of(object: &Object, between: &str) -> String {
    let all = object
        .fields
        .iter()
        .map(|(name, takes)| format!("{name} ({})", said_of(takes)));
    all.collect::<Vec<_>>().join(between)
}

/// The names of an object alone.
fn names_of(object: &Object) -> Vec<&'static str> {
    object.fields.iter().map(|(name, _)| *name).collect()
}

/// One line for each name of an object, with what can stand there and what it does.
fn lines_of(object: &Object, does: &[(&str, &str)]) -> String {
    let lines = object.fields.iter().map(|(name, takes)| {
        let does = does.iter().find(|(one, _)| one == name).map_or("", |(_, does)| does);
        let can = match takes {
            Takes::Effect(object) => fields_of(object, ", "),
            takes => said_of(takes),
        };
        format!("- {name} ({can}): {does}")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// What the topic says.
#[must_use]
pub fn living() -> String {
    let object = |key: &str| object_of(key).cloned().unwrap_or_default();
    let backdrops = BACKDROPS.map(|(preset, is)| format!("{} ({is})", preset.slot()));
    let codes = OpCode::ALL
        .iter()
        .map(|code| format!("{} {}", code.slot(), code.takes()));
    let [materials, moods] = ["materials", "moods"].map(object);
    let mood = match moods.fields.first() {
        Some((_, Takes::Object(mood))) => names_of(mood).join(", "),
        _ => String::new(),
    };
    let stop = match object("cycle").at("stops") {
        Some(Takes::List(each, ..)) => match &**each {
            Takes::Object(stop) => names_of(stop).join(", "),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let holes = [
        ("{backdrops}", backdrops.join(", ")),
        ("{codes}", codes.collect::<Vec<_>>().join(", ")),
        ("{material}", lines_of(&object("material"), &MATERIAL)),
        ("{parts}", names_of(&materials).join(", ")),
        ("{emitter}", fields_of(&object("emitters"), ", ")),
        ("{places}", names_of(&moods).join(", ")),
        ("{mood}", mood),
        ("{stop}", stop),
        ("{post}", lines_of(&object("postFx"), &POST)),
    ];
    holes
        .into_iter()
        .fold(TEXT.to_owned(), |text, (hole, said)| text.replace(hole, &said))
}
