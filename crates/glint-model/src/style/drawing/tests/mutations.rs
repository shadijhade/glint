//! Drawings broken in thousands of ways, always the same ones: whatever a file is, it reads as a drawing that has
//! nothing in it but what a drawing can have, or it doesn't read.

use super::*;

/// How many drawings are broken.
const ROUNDS: usize = 6000;

/// What is put into them: the start and the end of everything, and what must not get through.
const PIECES: &[&str] = &[
    "<",
    ">",
    "/>",
    "</",
    "\"",
    "'",
    "=",
    "&",
    ";",
    "#",
    "@",
    "(",
    ")",
    "{",
    "}",
    "/*",
    "*/",
    ",",
    ":",
    "\\",
    " ",
    "\n",
    "\0",
    "\u{feff}",
    "\u{fffd}",
    "\u{202e}",
    "%",
    "-",
    "--",
    ".",
    "e",
    "1e9",
    "1e999",
    "NaN",
    "inf",
    "-0",
    "0",
    "99999999",
    ".0000001",
    "<!--",
    "-->",
    "<![CDATA[",
    "]]>",
    "<?",
    "?>",
    "<!DOCTYPE svg [<!ENTITY a \"b\">]>",
    "&a;",
    "&#0;",
    "&#x3c;",
    "&quot;",
    "<script>alert(1)</script>",
    "<script href=\"http://a.b/c\"/>",
    "<image href=\"file:///c:/a.png\"/>",
    "<style>",
    "</style>",
    "<style>*{fill:url(http://a.b/c)}</style>",
    "<style>@import url(http://a.b/c);",
    " onload=\"alert(1)\"",
    " href=\"http://a.b/c\"",
    " xlink:href=\"file:///c:/a\"",
    " href=\"#a\"",
    " id=\"a\"",
    " id=\"mark\"",
    " fill=\"url(http://a.b/c#a)\"",
    " fill=\"url(#a) url(#b)\"",
    " style=\"fill:url('x.svg#a')\"",
    " mask=\"url(#a)\"",
    " clip-path=\"url(#a)\"",
    " display=\"none\"",
    " opacity=\"0\"",
    " opacity=\".5\"",
    " transform=\"scale(1e6)\"",
    " transform=\"rotate(1",
    " viewBox=\"0 0 1 1\"",
    " stroke-dasharray=\"0.0001\"",
    " stroke=\"red\"",
    " fill=\"@accent-5\"",
    " fill=\"@accent-500\"",
    " fill=\"#12345678\"",
    " width=\"50%\"",
    "<g>",
    "</g>",
    "<use href=\"#a\"/>",
    "<defs>",
    "</defs>",
    "<mask id=\"a\">",
    "</mask>",
    "<clipPath id=\"a\">",
    "</clipPath>",
    "<symbol id=\"a\" viewBox=\"0 0 .1 .1\">",
    "</symbol>",
    "<svg x=\"1\" viewBox=\"0 0 2 2\">",
    "</svg>",
    "<pattern id=\"a\">",
    "</pattern>",
    "<linearGradient id=\"a\" href=\"#a\">",
    "</linearGradient>",
    "<path d=\"M0 0h9v9z\"/>",
    "<rect width=\"4\" height=\"4\"/>",
    "M",
    "z",
    "a1 1 0 011 1",
    "!important",
];

/// A row of numbers that look as if by chance, the same in every run.
struct Chance(u64);

impl Chance {
    /// The next one, less than `end`. 0 where that is 0.
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % end.max(1)
    }

    /// Two places in something `long`, one after the other and most often near to it.
    fn range(&mut self, long: usize) -> std::ops::Range<usize> {
        let start = self.below(long);
        let most = [2, 12, 80, long][self.below(4)];
        start..(start + self.below(most)).min(long)
    }
}

/// Breaks `svg` in one place.
fn broken(svg: &mut Vec<u8>, chance: &mut Chance) {
    let range = chance.range(svg.len());
    match chance.below(8) {
        // Something is gone.
        0 => drop(svg.drain(range)),
        // Something is there twice, or somewhere else.
        1 | 2 => {
            let copy = svg[range].to_vec();
            let at = chance.below(svg.len());
            svg.splice(at..at, copy);
        }
        // Another character, which may not be one.
        3 => {
            if let Some(byte) = svg.get_mut(range.start) {
                *byte = u8::try_from(chance.below(256)).unwrap();
            }
        }
        // A piece of another drawing.
        4 => {
            let (_, other) = samples::ALL[chance.below(samples::ALL.len())];
            let copy = other.as_bytes()[chance.range(other.len())].to_vec();
            svg.splice(range, copy);
        }
        // Something that doesn't belong there.
        _ => {
            let piece = PIECES[chance.below(PIECES.len())];
            let at = range.start;
            svg.splice(at..at, piece.bytes());
        }
    }
}

#[test]
fn a_broken_drawing_is_a_drawing_or_none() {
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15);
    let mut read = [0_usize; 5];
    for round in 0..ROUNDS {
        let (_, svg) = samples::ALL[round % samples::ALL.len()];
        let mut svg = svg.as_bytes().to_vec();
        for _ in 0..=chance.below(5) {
            broken(&mut svg, &mut chance);
        }
        // Bytes that are no text become what stands for those.
        let svg = String::from_utf8_lossy(&svg);
        let place = match Drawing::read(&svg) {
            Ok(drawing) => {
                check(drawing.text());
                assert_eq!(
                    Drawing::read(drawing.text()).as_ref(),
                    Ok(&drawing),
                    "round {round}: {svg}"
                );
                let (width, height) = drawing.sides();
                assert!(
                    (1..=4096).contains(&width) && (1..=4096).contains(&height),
                    "round {round}"
                );
                let shown = drawing.svg(Some("<path d=\"M4 4h9\"/>"), Color::WHITE, |_| Color::BLACK);
                assert!(
                    !shown.contains('@') && !shown.contains("mark"),
                    "round {round}: {shown}"
                );
                0
            }
            Err(DrawingError::TooBig) => 1,
            Err(DrawingError::NotSvg) => 2,
            Err(DrawingError::NotShapes) => 3,
            Err(DrawingError::Empty) => 4,
        };
        read[place] += 1;
    }
    // Enough of them still read, and enough don't, for this to say something.
    assert!(
        read[0] > ROUNDS / 10 && read[2] > ROUNDS / 10 && read[3] > 0 && read[4] > 0,
        "{read:?}"
    );
}

/// What is said in the drawings that are made up, by what can say it. Each is as likely as the others of its row.
const SAID: &[(&[&str], &[&str])] = &[
    (
        &["x", "y", "cx", "cy", "x1", "y1", "fx", "fy", "stroke-dashoffset"],
        &["0", "2", "-3.5", "25%", "1in", "9"],
    ),
    (
        &["width", "height", "r", "rx", "ry", "x2", "y2"],
        &["4", "8.5", "50%", "3pt", "12", "12", "0", "100%"],
    ),
    (
        &["d"],
        &[
            "M0 0h9v9z",
            "M2 2L20 4 9 20",
            "M4 4c0 9 9 9 9 0s5-5 9 0",
            "M3 9a6 6 0 119 3Q5 5 20 20t1-9z",
            "M5 5h12",
            "M1 1",
        ],
    ),
    (&["points"], &["1,1 20,4 9,18", "3 3 9 3 9 9 3 9", "4,4"]),
    (
        &["fill", "fill", "stroke", "stroke", "stop-color"],
        &[
            "none",
            "red",
            "#0a08",
            "#123456",
            "@accent",
            "@light-40",
            "currentColor",
            "url(#a)",
            "url(#b)",
            "url(#c) blue",
            "url(#d)",
            "url(#e) none",
            "transparent",
            "rgb(1 200 3 / 50%)",
        ],
    ),
    (
        &["fill-opacity", "stroke-opacity", "stop-opacity", "opacity"],
        &["0", ".5", ".25", "1", "75%", ".9"],
    ),
    (
        &["transform", "transform", "gradientTransform"],
        &[
            "translate(3 4)",
            "scale(.5)",
            "scale(-1 1)",
            "rotate(30 12 12)",
            "matrix(.5 .2 0 1 3 0)",
            "skewX(20)",
            "none",
        ],
    ),
    (
        &["href", "href", "xlink:href"],
        &["#a", "#b", "#c", "#d", "#e", "#f", "#g"],
    ),
    (
        &["clip-path", "mask"],
        &["url(#a)", "url(#b)", "url(#c)", "url(#d)", "url(#e)", "none"],
    ),
    (&["id", "id", "id"], &["a", "b", "c", "d", "e", "f", "g", "mark"]),
    (&["stroke-width"], &["0", "1", "2.5", "10%"]),
    (&["stroke-dasharray"], &["none", "3 2", "1", "0"]),
    (
        &["stroke-linecap", "stroke-linejoin"],
        &["round", "square", "bevel", "butt", "miter"],
    ),
    (&["fill-rule", "clip-rule"], &["evenodd", "nonzero"]),
    (&["offset"], &["0", ".5", "60%", "1"]),
    (
        &["clipPathUnits", "maskUnits", "maskContentUnits", "gradientUnits"],
        &["userSpaceOnUse", "objectBoundingBox"],
    ),
    (&["mask-type"], &["alpha", "luminance"]),
    (&["spreadMethod"], &["reflect", "repeat", "pad"]),
    (&["viewBox"], &["0 0 24 24", "2 2 9 12", "0 0 0 5"]),
    (&["preserveAspectRatio"], &["none", "xMinYMax meet", "xMidYMid slice"]),
    (
        &["style"],
        &[
            "fill:teal",
            "stroke:#808;stroke-width:3",
            "opacity:.8",
            "transform-origin:center;transform-box:fill-box",
            "transform-origin:50% 25%",
            "display:none",
            "fill-opacity:.5;stroke:red",
        ],
    ),
    (&["class"], &["x", "y", "x y"]),
];

/// A drawing made up of whole elements that say what they can say, and refer to each other in every way.
fn made_up(chance: &mut Chance) -> String {
    let any = |chance: &mut Chance, all: &[&'static str]| all[chance.below(all.len())];
    let mut svg = format!("{START}><style>.x{{fill:#c60;stroke:none}}path.y{{stroke:@red;opacity:.7}}</style>");
    let mut open: Vec<&str> = Vec::new();
    for _ in 0..3 + chance.below(20) {
        // A color is in a gradient, and the outermost element is there once.
        let kind = match open.last() {
            Some(&("linearGradient" | "radialGradient")) => "stop",
            _ => any(chance, &ELEMENTS[1..]),
        };
        svg.extend(["<", kind]);
        let mut known = BTreeSet::new();
        for (names, values) in SAID {
            for name in names.iter().filter(|name| known.insert(**name)) {
                // What it takes to draw a shape is there most of the time, and all else now and then.
                let is_needed = matches!(
                    *name,
                    "width" | "height" | "r" | "d" | "points" | "stop-color" | "id" | "href"
                );
                if chance.below(if is_needed { 5 } else { 9 }) <= usize::from(is_needed) * 3 {
                    svg.extend([" ", name, "=\"", any(chance, values), "\""]);
                }
            }
        }
        if chance.below(3) > 0
            && matches!(
                kind,
                "g" | "defs" | "linearGradient" | "radialGradient" | "clipPath" | "mask" | "symbol"
            )
        {
            svg.push('>');
            open.push(kind);
        } else {
            svg.push_str("/>");
        }
        if chance.below(4) == 0 {
            svg.extend(open.pop().map(|kind| format!("</{kind}>")));
        }
    }
    svg.extend(open.into_iter().rev().map(|kind| format!("</{kind}>")));
    svg.push_str("</svg>");
    svg
}

#[test]
fn a_drawing_that_is_made_up_reads_again_as_the_same() {
    let mut chance = Chance(0x2545_f491_4f6c_dd1d);
    let mut count = 0;
    for round in 0..ROUNDS {
        let svg = made_up(&mut chance);
        let drawing = match Drawing::read(&svg) {
            Ok(drawing) => drawing,
            Err(DrawingError::Empty) => continue,
            Err(error) => panic!("round {round}: {error:?} for {svg}"),
        };
        check(drawing.text());
        assert_eq!(
            Drawing::read(drawing.text()).as_ref(),
            Ok(&drawing),
            "round {round}: {svg}"
        );
        // Whatever color is changed, it is gone, and all the others are there as before.
        for from in drawing.colors() {
            let mut left = drawing.with(from, Ink::Of(Role::Pink)).colors();
            let mut others = drawing.colors();
            others.retain(|color| *color != from);
            left.sort_unstable_by_key(|color| color.0);
            others.sort_unstable_by_key(|color| color.0);
            assert_eq!(left, others, "round {round}, {}: {svg}", from.hex());
        }
        count += 1;
    }
    assert!(count > ROUNDS / 2, "{count}");
}
