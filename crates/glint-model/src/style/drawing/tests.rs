//! What a drawing takes in, what it leaves out, and what it refuses.

mod attacks;
mod colors;
mod exports;
mod frames;
mod limits;
mod mutations;
mod references;
mod samples;
mod shapes;
mod signs;

use super::*;
use std::collections::BTreeSet;

/// How every drawing of these tests starts that isn't a sample.
const START: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24""#;
/// A line that can be seen, for beside what may not be there.
const DOT: &str = r##"<path d="M1 1h1" fill="none" stroke="#123456"/>"##;
/// The elements a drawing can have.
const ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "symbol",
    "use",
];
/// What can be said of them, but for paints and for what refers to another.
const PLAIN: &[&str] = &[
    "viewBox",
    "preserveAspectRatio",
    "d",
    "points",
    "x",
    "y",
    "width",
    "height",
    "rx",
    "ry",
    "cx",
    "cy",
    "r",
    "x1",
    "y1",
    "x2",
    "y2",
    "fx",
    "fy",
    "fr",
    "offset",
    "transform",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
    "stop-opacity",
    "fill-rule",
    "clip-rule",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "shape-rendering",
    "gradientUnits",
    "gradientTransform",
    "spreadMethod",
    "clipPathUnits",
    "maskUnits",
    "maskContentUnits",
    "mask-type",
];

/// The drawing `svg` is.
fn read(svg: &str) -> Drawing {
    match Drawing::read(svg) {
        Ok(drawing) => drawing,
        Err(error) => panic!("{error:?} for {svg}"),
    }
}

/// The text of the drawing `svg` is, cleaned, and looked through for what can't be in one.
fn cleaned(svg: &str) -> String {
    let drawing = read(svg);
    check(drawing.text());
    drawing.text().to_string()
}

/// A drawing of 24 units with `inside` in it.
fn framed(inside: &str) -> String {
    format!("{START}>{inside}</svg>")
}

/// What is left of `inside` in a drawing of 24 units. What the outermost element says for all of it comes first.
fn kept(inside: &str) -> String {
    let text = cleaned(&framed(inside));
    let text = text.strip_prefix(START).unwrap().strip_suffix("</svg>").unwrap();
    text.strip_prefix('>').unwrap_or(text).to_owned()
}

/// Why `inside` can't be in a drawing.
fn refused(inside: &str) -> DrawingError {
    match Drawing::read(&framed(inside)) {
        Ok(drawing) => panic!("{inside} became {}", drawing.text()),
        Err(error) => error,
    }
}

/// The color `text` says.
fn color(text: &str) -> Color {
    Color::parse(text).unwrap()
}

/// Goes through the text of a drawing by rules of its own, and stops at all that has no place in one: words between the
/// tags, an element or an attribute that isn't known, a character that no value needs, or anything but a name in the
/// drawing itself where one refers to something.
fn check(text: &str) {
    let mut open = Vec::new();
    let mut names = Vec::new();
    let mut referred = BTreeSet::new();
    let mut rest = text;
    while let Some((tag, after)) = rest.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
        rest = after;
        if let Some(name) = tag.strip_prefix('/') {
            assert_eq!(open.pop(), Some(name), "an end without a start in {text}");
            continue;
        }
        let is_whole = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let (name, mut said) = tag.split_once(' ').unwrap_or((tag, ""));
        assert!(ELEMENTS.contains(&name), "an element called {name:?} in {text}");
        assert_eq!(name == "svg", open.is_empty(), "a drawing in a drawing in {text}");
        let mut known = BTreeSet::new();
        while let Some((attribute, value)) = said.split_once("=\"") {
            let (value, after) = value.split_once('"').unwrap();
            assert!(known.insert(attribute), "{attribute:?} twice in {text}");
            check_value(attribute, value, text);
            if attribute == "id" && value != "mark" && value != "slice" {
                names.push(value);
            } else if let Some((_, name)) = value
                .split_once('#')
                .filter(|_| !value.starts_with('#') || attribute == "href")
            {
                referred.insert(name.trim_end_matches(')'));
            }
            assert!(
                after.is_empty() || after.starts_with(' '),
                "no space after {attribute:?} in {text}"
            );
            said = after.trim_start_matches(' ');
        }
        assert!(said.is_empty(), "{said:?} in a tag in {text}");
        if !is_whole {
            open.push(name);
        }
    }
    assert!(rest.is_empty() && open.is_empty(), "{rest:?} at the end of {text}");
    // Each name is there once, and something refers to it.
    assert_eq!(names.len(), referred.len(), "names in {text}");
    assert_eq!(names.into_iter().collect::<BTreeSet<_>>(), referred, "names in {text}");
}

/// Stops when `attribute` can't be said with `value` in a drawing.
fn check_value(attribute: &str, value: &str, text: &str) {
    let is_name = |name: &str| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_lowercase());
    let is_place = |value: &str| {
        let name = value.strip_prefix("url(#").and_then(|value| value.strip_suffix(')'));
        name.is_some_and(is_name)
    };
    let is_color = |value: &str| match (value.strip_prefix('#'), value.strip_prefix('@')) {
        (Some(digits), _) => digits.len() == 6 && Color::parse(value).is_some_and(|color| color.hex() == value),
        (_, Some(name)) => Named::read(name).is_some_and(|named| named.text() == value),
        _ => false,
    };
    let is_right = match attribute {
        "xmlns" => value == "http://www.w3.org/2000/svg",
        "id" => is_name(value),
        "data-repeat" => value == "tile",
        "href" => value.strip_prefix('#').is_some_and(is_name),
        "clip-path" | "mask" => is_place(value),
        "stop-color" => is_color(value),
        "fill" | "stroke" => value == "none" || is_place(value) || is_color(value),
        "transform" | "gradientTransform" => is_plain(value, " .-()"),
        "stroke-dasharray" => is_plain(value, " ."),
        _ if PLAIN.contains(&attribute) => is_plain(value, " .-%"),
        _ => false,
    };
    assert!(is_right, "{attribute}={value:?} in {text}");
}

/// Whether `value` has nothing in it but letters, digits and those of `signs`, and no space at either end.
fn is_plain(value: &str, signs: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || signs.contains(c);
    !value.is_empty() && value.trim() == value && value.chars().all(fits)
}

#[test]
fn every_sample_is_a_drawing_that_reads_again_as_the_same() {
    for (name, svg) in samples::ALL {
        let drawing = read(svg);
        check(drawing.text());
        assert_eq!(read(svg), drawing, "{name}, twice");
        assert_eq!(read(drawing.text()), drawing, "{name}, from its own text");
    }
}

#[test]
fn drawings_are_told_from_each_other_by_what_they_show() {
    let ids: BTreeSet<u64> = samples::ALL.iter().map(|(_, svg)| read(svg).id()).collect();
    assert_eq!(ids.len(), samples::ALL.len());
    // What makes no difference to see makes none here.
    let one = framed(r#"<rect id="x" width="4" height="4" fill="red"/>"#);
    let other = framed("<!-- a note -->\n  <rect fill='#F00' width='4px' height='4.0'></rect>\n");
    assert_eq!(read(&one).id(), read(&other).id());
    assert_eq!(read(&one), read(&other));
}

#[test]
fn a_drawing_says_how_large_it_is() {
    let dot = r#"<path d="M0 0h1v1z"/>"#;
    for (size, sides) in [
        (r#"viewBox="0 0 24 24""#, (24, 24)),
        (r#"viewBox="-10,-10 , 20 40""#, (20, 40)),
        (r#"viewBox=" 0 0 24.2 9.99 ""#, (25, 10)),
        (r#"viewBox="0 0 .5 .25""#, (1, 1)),
        // Too large a one is made smaller, and stays as wide for how high it is.
        (r#"viewBox="0 0 8192 4096""#, (4096, 2048)),
        (r#"viewBox="0 0 4096 4096""#, (4096, 4096)),
        (r#"viewBox="0 0 300 900000""#, (2, 4096)),
        (r#"viewBox="0 0 1000000 1""#, (4096, 1)),
        // Without a box its sides say it, in any unit but one that goes by something else.
        (r#"width="40" height="30""#, (40, 30)),
        (r#"width="1in" height="1cm""#, (96, 38)),
        (r#"width="100%" height="100%" viewBox="0 0 7 8""#, (7, 8)),
        (r#"width="32" height="32" viewBox="nonsense""#, (32, 32)),
        (r#"width="32" height="32" viewBox="0 0 0 0""#, (32, 32)),
        (r#"style="width: 40px; height: 3pc""#, (40, 48)),
    ] {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}>{dot}</svg>"#);
        assert_eq!(read(&svg).sides(), sides, "{size}");
    }
    for size in [
        "",
        r#"width="24""#,
        r#"width="100%" height="100%""#,
        r#"width="2em" height="2em""#,
        r#"width="0" height="24""#,
        r#"width="-24" height="24""#,
        r#"viewBox="0 0 24""#,
        r#"viewBox="0 0 24 -24""#,
        r#"viewBox="0 0 24 24 24""#,
        r#"viewBox="0 0 NaN 24""#,
        r#"viewBox="0 0 inf 24""#,
        r#"viewBox="0 0 1e7 1e7""#,
        r#"viewBox="0 0 1e-9 1e-9""#,
    ] {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}>{dot}</svg>"#);
        assert_eq!(Drawing::read(&svg), Err(DrawingError::NotSvg), "{size}");
    }
}

#[test]
fn a_mistake_is_told_in_a_way_that_helps() {
    let told = |svg: &str| Drawing::read(svg).unwrap_err().to_string();
    assert!(told(&framed("<text>Glint</text>")).contains("text into outlines"));
    assert!(told("a cat").contains("plain SVG"));
    assert!(told(&framed("")).contains("nothing to see"));
    assert!(told(&" ".repeat(Drawing::MOST_BYTES + 1)).contains("too large"));
}
