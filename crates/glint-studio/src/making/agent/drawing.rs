//! What is wrong with a drawing before Glint gets it. Glint takes nothing but shapes and leaves out the rest without a
//! word, so here an agent hears what it has to write instead.

use super::values::nearest;
use crate::making::color::is_color;
use crate::making::js;
use crate::making::letters::{is_space, is_word, trimmed};
use crate::making::poster::words::parted;
use glint_model::cut::Cut as _;

/// What is said of a drawing: what has to be another way before Glint takes it, and what is only good to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// The drawing itself, without what stood round it.
    pub svg: String,
    /// What has to be another way.
    pub wrong: Vec<String>,
    /// What is good to know.
    pub notes: Vec<String>,
}

/// The most bytes of one drawing.
pub const MOST_BYTES: usize = 64 * 1024;
/// The most of all in a theme, whose file can have 512 KB.
pub const MOST_IN_ALL: usize = 440 * 1024;

/// The names of the window's colors in a drawing: `@accent`.
pub const INKS: [&str; 19] = [
    "accent", "second", "text", "quiet", "folder", "window", "sheet", "panel", "red", "orange", "yellow", "green",
    "teal", "blue", "purple", "pink", "color", "light", "dark",
];

/// What Glint reads.
const TAKEN: [&str; 17] = [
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

/// The shapes among these, and what calls one.
const SHAPES: [&str; 8] = [
    "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "use",
];

/// What Glint leaves out, and what does the same.
fn left_out(name: &str) -> Option<&'static str> {
    match name {
        "filter" => Some(
            "there are no filters: for a soft shadow or a glow, use a gradient whose stops fade out (stop-opacity)",
        ),
        "marker" => Some("there are no markers: draw the ends of lines as shapes"),
        "style" => Some("write colors at the shapes themselves (fill, stroke), so that nothing of them is lost"),
        _ => None,
    }
}

/// What Glint takes no drawing with, and what to do instead.
fn refused(name: &str) -> Option<&'static str> {
    match name {
        "text" => Some(
            "there can be no text in it. Draw the letters as paths, or put a sticker with \"words:…\" on the window",
        ),
        "tspan" => Some("there can be no text in it"),
        "image" => Some("there can be no picture in it: draw it in shapes"),
        "pattern" => {
            Some("there can be no <pattern> in it: repeat the shape with <use>, or draw the tile alone as \"pattern\"")
        }
        "animate" | "animateTransform" => Some("nothing in it can move: weather does that"),
        "foreignObject" | "script" => Some("there can be nothing in it but shapes"),
        _ => None,
    }
}

/// Things that are told once each, in the order in which they came.
#[derive(Default)]
struct Told(Vec<String>);

impl Told {
    fn add(&mut self, what: impl Into<String>) {
        let what = what.into();
        if !self.0.contains(&what) {
            self.0.push(what);
        }
    }

    fn has(&self, what: &str) -> bool {
        self.0.iter().any(|one| one == what)
    }
}

/// Whether a name can begin with this sign, and go on with it.
fn begins(sign: char) -> bool {
    sign.is_ascii_alphabetic() || sign == '_'
}

fn goes_on(sign: char) -> bool {
    is_word(sign) || matches!(sign, '.' | ':' | '-')
}

/// How long the name at the beginning of `text` is.
fn name_in(text: &str) -> usize {
    if text.starts_with(begins) {
        text.find(|sign| !goes_on(sign)).unwrap_or(text.len())
    } else {
        0
    }
}

/// A tag of a drawing.
struct Tag<'svg> {
    /// Where it begins and where it has ended.
    from: usize,
    to: usize,
    is_end: bool,
    name: &'svg str,
    /// All that stands in it after its name.
    says: &'svg str,
    is_empty: bool,
}

/// The whole tag that begins at the "<" at `from`, if it is one: a ">" between quotes doesn't end it.
fn tag_at(svg: &str, from: usize) -> Option<Tag<'_>> {
    let rest = svg.cut(from + 1..);
    let is_end = rest.starts_with('/');
    let rest = if is_end { rest.cut(1..) } else { rest };
    let (name, says) = rest.split_at(name_in(rest));
    if name.is_empty() {
        return None;
    }
    let mut quote = None;
    let end = says.char_indices().find(|(_, sign)| {
        match quote {
            Some(open) if open == *sign => quote = None,
            Some(_) => {}
            None if matches!(sign, '"' | '\'') => quote = Some(*sign),
            None => return *sign == '>',
        }
        false
    });
    let (end, _) = end?;
    let to = svg.len() - says.len() + end + 1;
    let says = says.cut(..end);
    let inside = says.strip_suffix('/');
    Some(Tag {
        from,
        to,
        is_end,
        name,
        says: inside.unwrap_or(says),
        is_empty: inside.is_some(),
    })
}

/// All whole tags of a drawing, in their order.
fn tags_in(svg: &str) -> Vec<Tag<'_>> {
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some(at) = svg.cut(from..).find('<').map(|at| from + at) {
        let tag = tag_at(svg, at);
        from = tag.as_ref().map_or(at + 1, |tag| tag.to);
        tags.extend(tag);
    }
    tags
}

/// The attributes of a tag, each with what it says, and all that is there beside them.
fn attributes_in(says: &str) -> (Vec<(&str, &str)>, String) {
    let (mut said, mut rest) = (Vec::new(), String::new());
    let mut left = says;
    while let Some(sign) = left.chars().next() {
        let long = name_in(left);
        if long == 0 {
            rest.push(sign);
            left = left.cut(sign.len_utf8()..);
            continue;
        }
        let (name, after) = left.split_at(long);
        if let Some((value, after)) = value_in(after) {
            said.push((name, value));
            left = after;
        } else {
            rest.push_str(name);
            left = after;
        }
    }
    (said, rest)
}

/// What stands between quotes after a "=", and what comes after that.
fn value_in(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start_matches(is_space).strip_prefix('=')?;
    let text = text.trim_start_matches(is_space);
    let quote = text.chars().next().filter(|sign| matches!(sign, '"' | '\''))?;
    text.cut(1..).split_once(quote)
}

/// What says a color, as an attribute or in a style: each that is there, as it stands.
fn paints_in(text: &str) -> Vec<&str> {
    let mut paints = Vec::new();
    let mut from = 0;
    while let Some(rest) = text.get(from..) {
        let is_after = |at: usize| {
            let before = text.cut(..from + at).chars().next_back();
            before.is_none_or(|sign| is_space(sign) || matches!(sign, ';' | '"' | '\''))
        };
        let found = ["fill", "stroke", "stop-color"].iter().filter_map(|key| {
            let mut all = rest.match_indices(key).filter(|(at, _)| is_after(*at));
            all.find_map(|(at, _)| Some((at, paint_at(rest.cut(at + key.len()..))?)))
        });
        let Some((_, paint)) = found.min_by_key(|(at, _)| *at) else {
            break;
        };
        paints.push(paint);
        // The next one begins after this at the earliest.
        from = paint.as_ptr().addr() - text.as_ptr().addr() + paint.len();
    }
    paints
}

/// The color that is said after the name of what has it: `="…"`, or `: …` in a style.
fn paint_at(after: &str) -> Option<&str> {
    let after = after.trim_start_matches(is_space);
    let said = if let Some(said) = after.strip_prefix('=') {
        said.trim_start_matches(is_space).strip_prefix(['"', '\''])?
    } else {
        after.strip_prefix(':')?
    };
    let said = said.trim_start_matches(is_space);
    let end = said.find(['"', '\'', ';']).unwrap_or(said.len());
    (end > 0).then(|| said.cut(..end))
}

/// What is wrong with a color in a drawing.
fn wrong_in(paint: &str) -> Option<String> {
    let color = trimmed(paint);
    let Some(ink) = color.strip_prefix('@') else {
        let digits = color.strip_prefix('#')?;
        let is_read = matches!(digits.len(), 3 | 4 | 6 | 8) && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        return (!is_read).then(|| format!("\"{color}\" is no color: write \"#rrggbb\""));
    };
    let (name, much) = ink
        .split_once('-')
        .map_or((ink, None), |(name, much)| (name, Some(much)));
    let is_name = !name.is_empty() && name.bytes().all(|letter| letter.is_ascii_alphabetic());
    let is_much =
        much.is_none_or(|much| matches!(much.len(), 1 | 2) && much.bytes().all(|digit| digit.is_ascii_digit()));
    let said = (is_name && is_much).then_some(name);
    let is_there = said.is_some_and(|name| INKS.contains(&name.to_ascii_lowercase().as_str()));
    if is_there && much.is_none_or(|much| js::number(much) > 0.0) {
        return None;
    }
    let near = nearest(said.unwrap_or(color), &INKS).map(|near| format!(", the nearest is \"@{near}\""));
    Some(format!(
        "there is no color \"{color}\"{}. There are @{}",
        near.unwrap_or_default(),
        INKS.join(" @")
    ))
}

/// Where the first `<svg` of `text` is that is a tag.
fn begin_of(text: &str) -> Option<usize> {
    let mut all = text.match_indices("<svg");
    let first = all.find(|(at, _)| {
        text.cut(at + 4..)
            .starts_with(|sign: char| is_space(sign) || sign == '>')
    });
    first.map(|(at, _)| at)
}

/// The drawing in what an agent wrote, which can have words or a fence round it.
fn svg_in(text: &str) -> &str {
    match (begin_of(text), text.rfind("</svg>")) {
        (Some(from), Some(to)) if to > from => text.cut(from..to + "</svg>".len()),
        _ => trimmed(text),
    }
}

/// `svg` without what is only noted in it.
fn without_notes(svg: &str) -> String {
    let mut kept = String::new();
    let mut left = svg;
    while let Some((before, rest)) = left.split_once("<!--") {
        let Some((_, after)) = rest.split_once("-->") else {
            break;
        };
        kept.push_str(before);
        left = after;
    }
    kept.push_str(left);
    kept
}

/// Whether `key` is said in a tag, with whatever.
fn is_said(says: &str, key: &str) -> bool {
    says.match_indices(key).any(|(at, _)| {
        let after = says.cut(at + key.len()..).trim_start_matches(is_space);
        after.starts_with('=') && !says.cut(..at).ends_with(is_word)
    })
}

/// All that is seen of a drawing while one goes through it.
#[derive(Default)]
struct Look {
    wrong: Told,
    notes: Told,
    /// The names that are given in it, and those by which something is called.
    ids: Told,
    named: Told,
    open: Vec<String>,
}

impl Look {
    /// Looks at a tag that begins something: where it stands, and what it is.
    fn at_begin(&mut self, tag: &Tag) {
        let Tag { name, says, .. } = *tag;
        if self.open.is_empty() {
            let is_sized = is_said(says, "viewBox") || (is_said(says, "width") && is_said(says, "height"));
            if !is_sized {
                self.wrong
                    .add("it doesn't say how large it is: write <svg viewBox='0 0 48 48'>");
            }
        } else if name == "svg" {
            self.wrong.add("there is an <svg> in it: write <g> there");
        }
        // What is in something that is left out goes with it.
        let is_gone = self.open.iter().any(|one| left_out(one).is_some());
        if !tag.is_empty {
            self.open.push(name.to_owned());
        }
        let (said, rest) = attributes_in(says);
        let rest = trimmed(&rest);
        if !rest.is_empty() {
            self.wrong.add(format!(
                "at <{name}> there is {}: write each attribute as name='value'",
                js::first(rest, 40)
            ));
        }
        if let Some(why) = refused(name) {
            self.wrong.add(why);
        } else if let Some(why) = left_out(name) {
            self.notes.add(why);
        } else if !TAKEN.contains(&name)
            && !["title", "desc", "metadata"].contains(&name)
            && !name.contains(':')
            && !is_gone
        {
            self.wrong.add(format!("there can be no <{name}> in it"));
        }
        for (key, value) in said {
            self.at_attribute(key, value);
        }
        for paint in paints_in(says) {
            if let Some(why) = wrong_in(paint).filter(|_| !paint.contains("url(")) {
                self.wrong.add(why);
            }
        }
    }

    fn at_attribute(&mut self, key: &str, value: &str) {
        if key == "id" {
            self.ids.add(value);
        }
        if key.get(..2).is_some_and(|first| first.eq_ignore_ascii_case("on")) {
            self.wrong.add(format!("there can be no \"{key}\" in it"));
        }
        if key == "href" || key.ends_with(":href") {
            match value.strip_prefix('#') {
                Some(id) => self.named.add(id),
                None => self.wrong.add("there can be no link in it"),
            }
        }
        if let Some(why) = left_out(key).filter(|_| key == "filter") {
            self.notes.add(why);
        }
    }
}

/// The names that a drawing calls something by with `url(#…)`.
fn called_in(svg: &str) -> Vec<&str> {
    let calls = svg.split("url(").skip(1).filter_map(|call| {
        let call = call.trim_start_matches(is_space);
        let call = call.strip_prefix(['"', '\'']).unwrap_or(call).strip_prefix('#')?;
        let (id, rest) = call.split_at(call.find(['"', '\'', ')'])?);
        let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
        let is_ended = rest.trim_start_matches(is_space).starts_with(')');
        (is_ended && !id.is_empty()).then_some(id)
    });
    calls.collect()
}

/// Looks at a drawing as Glint does.
#[must_use]
pub fn checked(text: &str) -> Checked {
    let svg = without_notes(svg_in(text));
    let mut look = Look::default();
    if svg.len() > MOST_BYTES {
        let much = svg.len().div_ceil(1024);
        look.wrong.add(format!(
            "it has {much} KB, and there can be 64: fewer points and shapes"
        ));
    }
    if !svg.starts_with("<svg") || !svg.ends_with("</svg>") {
        look.wrong
            .add("it isn't a whole SVG: it begins with <svg viewBox='…'> and ends with </svg>");
    }
    let tags = tags_in(&svg);
    let mut between = String::new();
    let mut from = 0;
    for tag in &tags {
        between.push_str(svg.cut(from..tag.from));
        from = tag.to;
    }
    between.push_str(svg.cut(from..));
    if let Some((_, stray)) = between.split_once('<') {
        look.wrong.add(format!(
            "there is a \"<\" that begins no whole tag, at \"<{}\": look at the quotes there",
            js::first(stray, 40)
        ));
    }
    for tag in &tags {
        if !tag.is_end {
            look.at_begin(tag);
        } else if look.open.pop().as_deref() != Some(tag.name) {
            look.wrong
                .add(format!("</{}> ends something that wasn't begun there", tag.name));
        }
    }
    if let Some(last) = look.open.last().filter(|_| look.wrong.0.is_empty()) {
        look.wrong.add(format!("<{last}> is never ended"));
    }
    for id in called_in(&svg) {
        look.named.add(id);
    }
    for id in look.named.0.iter().filter(|id| !look.ids.has(id)) {
        look.wrong
            .add(format!("it names \"#{id}\", and nothing in it has that id"));
    }
    if shapes_in(&svg) == 0 {
        look.wrong.add("there is no shape in it");
    }
    let (wrong, notes) = (look.wrong.0, look.notes.0);
    Checked { svg, wrong, notes }
}

/// What stands between quotes after `key` and a "=", at the first place where that is said. `is_apart` is whether a
/// blank has to be before it.
fn first_said<'svg>(svg: &'svg str, key: &str, is_apart: bool) -> Option<&'svg str> {
    svg.match_indices(key).find_map(|(at, _)| {
        if is_apart && !svg.cut(..at).ends_with(is_space) {
            return None;
        }
        let after = svg
            .cut(at + key.len()..)
            .trim_start_matches(is_space)
            .strip_prefix('=')?;
        let said = after.trim_start_matches(is_space).strip_prefix(['"', '\''])?;
        let end = said.find(['"', '\'']).unwrap_or(said.len());
        (end > 0 && end < said.len()).then(|| said.cut(..end))
    })
}

/// The number at the beginning of `text`, whatever comes after it.
fn number_before(text: &str) -> Option<f64> {
    let text = trimmed(text);
    let ends = text.char_indices().map(|(at, sign)| at + sign.len_utf8());
    let written = ends.map(|end| text.cut(..end)).take_while(|part| {
        part.chars()
            .all(|sign| sign.is_ascii_digit() || matches!(sign, '.' | 'e' | 'E' | '+' | '-'))
    });
    let numbers = written.map(js::number).filter(|number| !number.is_nan());
    numbers.last()
}

/// The size that a drawing says it has: how wide and how high.
#[must_use]
pub fn size_of(svg: &str) -> [f64; 2] {
    let said = trimmed(first_said(svg, "viewBox", false).unwrap_or_default());
    let parts = parted(said, |sign| sign == ',' || is_space(sign));
    let numbers: Vec<f64> = parts.into_iter().map(js::number).collect();
    if let [_, _, wide, high, ..] = numbers[..]
        && wide > 0.0
        && high > 0.0
    {
        return [wide, high];
    }
    ["width", "height"].map(|name| {
        let said = first_said(svg, name, true).and_then(number_before);
        said.filter(|size| size.abs() > 0.0).unwrap_or(1.0)
    })
}

/// How many shapes there are in a drawing.
#[must_use]
pub fn shapes_in(svg: &str) -> usize {
    let begun = svg.split('<').skip(1);
    let shapes = begun.filter(|tag| {
        let name = tag.split(|sign| !is_word(sign)).next();
        name.is_some_and(|name| SHAPES.contains(&name))
    });
    shapes.count()
}

/// Whether all colors of a drawing are its own: those stay as they are when the theme goes to its other side.
#[must_use]
pub fn is_fixed(svg: &str) -> bool {
    let is_inked = svg
        .split('@')
        .skip(1)
        .any(|rest| rest.starts_with(|letter: char| letter.is_ascii_alphabetic()));
    !is_inked && paints_in(svg).iter().any(|paint| is_color(trimmed(paint)))
}

#[cfg(test)]
mod tests;
