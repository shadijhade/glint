//! Small drawings of code in the colors that a look has for it, and of a map of the disk.

use crate::making::color::{READ, grounds_in, is_dark as is_dark_color, middle, mixed, readable};
use crate::making::js;
use crate::making::poster::look::{Look, Room, clipped, cornered, look_of, painted, rect, shaded};
use crate::making::poster::words::{REGULAR, Words, say as written, wide_of};
use crate::making::theme::{Seen, Theme};
use glint_model::file_types::{TYPE_GROUPS, TypeGroup};
use glint_model::num::nearest_f64;
use glint_model::style::{Color, MapTones, Rank, SyntaxColors, TreemapTone};

// ------------------------------------------------------------------------------------------------------------- Code

/// What a part of a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Plain,
    Keyword,
    Quoted,
    Number,
    Function,
    Type,
    Comment,
    Operator,
    Tag,
    Attribute,
    Macro,
    Added,
    Changed,
    Removed,
}

/// A line, part by part.
type Line = &'static [(Is, &'static str)];

/// A few words, for where there is little room.
const LITTLE: [Line; 4] = [
    &[(Is::Comment, "// glow")],
    &[
        (Is::Keyword, "fn "),
        (Is::Function, "light"),
        (Is::Plain, "(n: "),
        (Is::Type, "u8"),
        (Is::Plain, ") {"),
    ],
    &[
        (Is::Keyword, "  let "),
        (Is::Plain, "a "),
        (Is::Operator, "= "),
        (Is::Quoted, "\"sun\""),
        (Is::Plain, ";"),
    ],
    &[
        (Is::Macro, "  shine!"),
        (Is::Plain, "(a, "),
        (Is::Number, "42"),
        (Is::Plain, ");"),
    ],
];

/// Something of everything.
const ALL: [Line; 11] = [
    &[(Is::Comment, "// How much light there is at this hour")],
    &[
        (Is::Keyword, "fn "),
        (Is::Function, "light_at"),
        (Is::Plain, "(hour: "),
        (Is::Type, "u8"),
        (Is::Plain, ") "),
        (Is::Operator, "-> "),
        (Is::Type, "Glow"),
        (Is::Plain, " {"),
    ],
    &[
        (Is::Keyword, "    let "),
        (Is::Plain, "sun "),
        (Is::Operator, "= "),
        (Is::Plain, "hour."),
        (Is::Function, "min"),
        (Is::Plain, "("),
        (Is::Number, "24"),
        (Is::Plain, " "),
        (Is::Operator, "- "),
        (Is::Plain, "hour);"),
    ],
    &[
        (Is::Macro, "    println!"),
        (Is::Plain, "("),
        (Is::Quoted, "\"The sun is at {sun}\""),
        (Is::Plain, ");"),
    ],
    &[
        (Is::Type, "    Glow"),
        (Is::Plain, "::"),
        (Is::Function, "new"),
        (Is::Plain, "(sun, "),
        (Is::Quoted, "\"#ffb347\""),
        (Is::Plain, ")"),
    ],
    &[(Is::Plain, "}")],
    &[],
    &[
        (Is::Plain, "<"),
        (Is::Tag, "a "),
        (Is::Attribute, "class"),
        (Is::Plain, "="),
        (Is::Quoted, "\"glow\""),
        (Is::Attribute, " href"),
        (Is::Plain, "="),
        (Is::Quoted, "\"/sun\""),
        (Is::Plain, ">Look</"),
        (Is::Tag, "a"),
        (Is::Plain, ">"),
    ],
    &[(Is::Added, "+ lamps: 12")],
    &[(Is::Changed, "! stars: 240")],
    &[(Is::Removed, "- clouds: 3")],
];

/// The color that a part has among these, or that of the `text`.
fn color_in(colors: &SyntaxColors, is: Is, text: &str) -> String {
    let color = match is {
        Is::Plain => None,
        Is::Keyword => colors.keyword,
        Is::Quoted => colors.string,
        Is::Number => colors.number,
        Is::Function => colors.function,
        Is::Type => colors.type_name,
        Is::Comment => colors.comment,
        Is::Operator => colors.operator,
        Is::Tag => colors.tag,
        Is::Attribute => colors.attr,
        // It is called as a function is.
        Is::Macro => colors.macro_name.or(colors.function),
        Is::Added => colors.diff_add.or(colors.string),
        Is::Changed => colors.diff_mod,
        Is::Removed => colors.diff_del,
    };
    color.map_or_else(|| text.to_owned(), Color::hex)
}

/// How a drawing of code is laid out: how wide and high it is, how large the letters are, how far one line is from the
/// next, and how round its corners are.
struct Page {
    wide: f64,
    high: f64,
    size: f64,
    step: f64,
    round: f64,
}

/// The font that Glint writes code in.
const FONT: &str = "Cascadia Mono";

/// `lines` on the ground that Glint shows files on.
fn drawn(look: &Look, colors: &SyntaxColors, lines: &[Line], page: &Page) -> String {
    let ground = look.color("preview");
    let text = readable(look.color("text"), &grounds_in(ground), READ);
    let font = look.word("codeFont").unwrap_or(FONT);
    // All of its letters are as wide as each other. One whose are not begins each part where the one before ends.
    let wide_as = |text: &str| wide_of(text, Some(font), REGULAR) * page.size;
    let longest = lines.iter().map(|line| wide_as(&words_of(line))).fold(0.0, f64::max);
    let left = ((page.wide - longest) / 2.0).clamp(8.0, page.size * 1.4);
    let tall = page.step * nearest_f64(lines.len() - 1);
    let first = (page.high - tall) / 2.0 + page.size * 0.34;
    let rows = lines.iter().enumerate().map(|(nth, line)| {
        let y = first + page.step * nearest_f64(nth);
        let mut before = String::new();
        let parts = line.iter().map(|(is, words)| {
            let begins = words.len() - words.trim_start_matches(' ').len();
            let (blank, words) = words.split_at(begins);
            before.push_str(blank);
            let x = left + wide_as(&before);
            before.push_str(words);
            let how = Words {
                color: &color_in(colors, *is, &text),
                font: Some(font),
                ..Words::sized(page.size)
            };
            written(words, x, y, how)
        });
        parts.collect::<String>()
    });
    let rows: String = rows.collect();
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide: page.wide,
        high: page.high,
    };
    let paper = rect(0.0, 0.0, page.wide, page.high, 0.0, &painted(look, ground, 1.0));
    let inside = [paper, rows].concat();
    as_svg(
        look,
        all,
        &clipped(look, "room", &cornered(all, [page.round; 4]), &inside),
    )
}

/// All the words of a line.
fn words_of(line: Line) -> String {
    line.iter().map(|(_, words)| *words).collect()
}

/// `drawn` as an SVG that is so large, and twice as sharp.
fn as_svg(look: &Look, room: Room, drawn: &str) -> String {
    let [wide, high, twice, twice_down] = [room.wide, room.high, room.wide * 2.0, room.high * 2.0].map(js::text);
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}">"#,
            "<defs>{}</defs>{}</svg>"
        ),
        wide,
        high,
        twice,
        twice_down,
        look.defs.all(),
        drawn
    )
}

/// How wide a small drawing is for its height.
pub const SHAPE: f64 = 1.6;

/// A few words of code in these `colors`, for a tile. The other colors of the look are `seen` that way.
#[must_use]
pub fn little_code(theme: &Theme, seen: &Seen, colors: &SyntaxColors) -> String {
    let page = Page {
        wide: 240.0,
        high: 240.0 / SHAPE,
        size: 19.0,
        step: 30.0,
        round: 6.0,
    };
    drawn(&look_of(theme, seen), colors, &LITTLE, &page)
}

/// Code with something of everything in these `colors`.
#[must_use]
pub fn much_code(theme: &Theme, seen: &Seen, colors: &SyntaxColors) -> String {
    let page = Page {
        wide: 400.0,
        high: 262.0,
        size: 14.0,
        step: 22.0,
        round: 10.0,
    };
    drawn(&look_of(theme, seen), colors, &ALL, &page)
}

// ---------------------------------------------------------------------------------------------------------- The map

/// The kinds of files in the small map, the one that takes up the most first.
const KINDS: [&TypeGroup; 7] = [
    &TYPE_GROUPS.video,
    &TYPE_GROUPS.images,
    &TYPE_GROUPS.archives,
    &TYPE_GROUPS.documents,
    &TYPE_GROUPS.audio,
    &TYPE_GROUPS.code,
    &TYPE_GROUPS.other,
];

/// Folders whose files are seen: where each is, and how large.
const FOLDERS: [[f64; 4]; 3] = [
    [8.0, 8.0, 134.0, 134.0],
    [146.0, 8.0, 86.0, 80.0],
    [94.0, 88.0, 44.0, 50.0],
];

/// Files: where each is, how large, and the number of its kind.
const FILES: [([f64; 4], usize); 14] = [
    ([12.0, 20.0, 78.0, 66.0], 0),
    ([92.0, 20.0, 46.0, 40.0], 1),
    ([92.0, 62.0, 46.0, 24.0], 1),
    ([12.0, 88.0, 46.0, 50.0], 2),
    ([60.0, 88.0, 32.0, 50.0], 4),
    ([97.0, 98.0, 38.0, 20.0], 3),
    ([97.0, 120.0, 18.0, 15.0], 5),
    ([117.0, 120.0, 18.0, 15.0], 6),
    ([150.0, 20.0, 42.0, 64.0], 1),
    ([194.0, 20.0, 34.0, 36.0], 0),
    ([194.0, 58.0, 34.0, 26.0], 3),
    ([190.0, 92.0, 42.0, 24.0], 2),
    ([190.0, 118.0, 22.0, 24.0], 5),
    ([214.0, 118.0, 18.0, 24.0], 4),
];

/// A folder that is drawn whole.
const WHOLE: [f64; 4] = [146.0, 92.0, 42.0, 50.0];

/// A small map of the disk in this `tone`, for a look whose colors are `seen` that way.
#[must_use]
pub fn little_map(theme: &Theme, seen: &Seen, tone: TreemapTone) -> String {
    let look = look_of(theme, seen);
    let sheet = middle(look.color("sheet"));
    let tones = MapTones {
        tone,
        accent: Color::parse(&middle(look.color("accent"))).unwrap_or(Color::BLACK),
        dark: is_dark_color(&sheet),
    };
    // As the light falls on them in the map itself.
    let (shine, shade) = if tones.are_light() { (0.35, 0.16) } else { (0.2, 0.28) };
    let cushion = [(0.0, "#ffffff", shine), (0.5, "#808080", 0.0), (1.0, "#000000", shade)];
    let light = shaded(&look, &cushion, 145.0);
    let tile = |[x, y, wide, high]: [f64; 4], color: Color| {
        let ground = rect(x, y, wide, high, 1.5, &painted(&look, &color.hex(), 1.0));
        [ground, rect(x, y, wide, high, 1.5, &light)].concat()
    };
    let folders = FOLDERS.iter().enumerate().map(|(nth, [x, y, wide, high])| {
        let much = if nth == 2 { 0.14 } else { 0.08 };
        let ground = mixed(&sheet, look.color("text"), much);
        let name = rect(
            x + 4.0,
            y + 4.0,
            wide * 0.4,
            4.0,
            2.0,
            &painted(&look, look.color("text"), 0.6),
        );
        [rect(*x, *y, *wide, *high, 3.0, &painted(&look, &ground, 1.0)), name].concat()
    });
    let of = KINDS.len();
    let files = FILES.iter().filter_map(|(room, kind)| {
        let color = tones.kind(KINDS.get(*kind)?, Rank { at: *kind, of });
        Some(tile(*room, color))
    });
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide: 240.0,
        high: 240.0 / SHAPE,
    };
    let paper = rect(
        0.0,
        0.0,
        all.wide,
        all.high,
        0.0,
        &painted(&look, look.color("sheet"), 1.0),
    );
    let inside = [
        paper,
        folders.collect::<String>(),
        files.collect::<String>(),
        tile(WHOLE, tones.folder()),
    ]
    .concat();
    as_svg(&look, all, &clipped(&look, "room", &cornered(all, [6.0; 4]), &inside))
}
