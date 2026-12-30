//! The text of a drawing, written from its parts and from nothing else.

use super::kinds::Kind;
use super::links::Stay;
use super::numbers::written;
use super::parts::{Coat, Link, Part, SVG};
use super::place::View;
use crate::num::saturating_u8;
use std::borrow::Cow;

/// How the element begins that says where a sign goes. No other has a name this long.
pub(super) const MARK: &str = "<rect id=\"mark\"";
/// How the element begins that says which part of a frame is its middle.
pub(super) const SLICE: &str = "<rect id=\"slice\"";

/// What is so where nothing is said of it. What a drawing says of these is of use only when it says something else
/// somewhere.
const USUAL: &[(&str, &str)] = &[
    ("fill-rule", "nonzero"),
    ("clip-rule", "nonzero"),
    ("stroke-width", "1"),
    ("stroke-linecap", "butt"),
    ("stroke-linejoin", "miter"),
    ("stroke-miterlimit", "4"),
    ("stroke-dasharray", "none"),
    ("stroke-dashoffset", "0"),
    ("shape-rendering", "auto"),
];

/// An element whose end isn't written yet.
#[derive(Debug)]
struct Open {
    /// Which part it is.
    part: usize,
    /// Its name. Empty for one that isn't written itself: only what is in it is.
    tag: &'static str,
    /// Whether anything is written in it.
    holds: bool,
}

/// The text of the drawing that shows `view` and has the `parts` that `stay` says.
pub(super) fn text(parts: &[Part], stay: &[Stay], view: View) -> String {
    let names = names(parts, stay);
    let kept = || {
        let all = parts.iter().zip(stay);
        all.filter(|(_, stay)| **stay == Stay::Whole).map(|(part, _)| part)
    };
    let idle = |(name, usual): &(&'static str, &str)| {
        let mut said = kept().map(|part| part.said(name));
        said.all(|said| said.is_empty() || said == *usual).then_some(*name)
    };
    let idle: Vec<&str> = USUAL.iter().filter_map(idle).collect();
    let mut out = String::new();
    let mut open: Vec<Open> = Vec::new();
    for (index, (part, stay)) in parts.iter().zip(stay).enumerate() {
        while let Some(last) = open.pop_if(|last| *stay != Stay::Gone && Some(last.part) != part.within) {
            close(&mut out, &last);
        }
        let mut attributes = String::new();
        let around = open.iter_mut().rev().find(|open| !open.tag.is_empty());
        let tag = match stay {
            Stay::Gone => continue,
            Stay::Shell if around.as_ref().is_some_and(|around| around.tag == "defs") => "",
            Stay::Shell => "defs",
            Stay::Whole => {
                for (name, value) in said(part, names[index].as_deref(), &names, view) {
                    if !value.is_empty() && !idle.contains(&name) {
                        attributes.extend([" ", name, "=\"", &value, "\""]);
                    }
                }
                let bare = part.kind == Kind::Group && attributes.is_empty();
                if bare { "" } else { part.kind.tag() }
            }
        };
        if !tag.is_empty() {
            if let Some(around) = around
                && !std::mem::replace(&mut around.holds, true)
            {
                out.push('>');
            }
            out.extend(["<", tag, &attributes]);
        }
        open.push(Open {
            part: index,
            tag,
            holds: false,
        });
    }
    while let Some(last) = open.pop() {
        close(&mut out, &last);
    }
    out
}

/// Writes the end of an element.
fn close(out: &mut String, last: &Open) {
    if last.holds {
        out.extend(["</", last.tag, ">"]);
    } else if !last.tag.is_empty() {
        out.push_str("/>");
    }
}

/// The names of the parts that something refers to: `a`, `b` and so on, as they come.
fn names(parts: &[Part], stay: &[Stay]) -> Vec<Option<String>> {
    let mut named = vec![false; parts.len()];
    for (part, _) in parts.iter().zip(stay).filter(|(_, stay)| **stay == Stay::Whole) {
        for to in part.links().iter().filter_map(|link| link.to) {
            named[to] = true;
        }
    }
    let mut place = 0;
    let next = |named: bool| {
        let name = named.then(|| spelled(place));
        place += usize::from(named);
        name
    };
    named.into_iter().map(next).collect()
}

/// The name at `place` in the row of all names, from 0 on: `a` to `z`, and then `aa`.
fn spelled(mut place: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'a' + saturating_u8(crate::num::nearest_f64(place % 26))));
        match (place / 26).checked_sub(1) {
            Some(before) => place = before,
            None => return letters.into_iter().rev().collect(),
        }
    }
}

/// All that `part` says, in the order it is written. What it doesn't say is empty. It is called `name`, and `names` are
/// those of all the parts. What it says as it is written is lent: the lines of a path are long.
fn said<'a>(
    part: &'a Part,
    name: Option<&'a str>,
    names: &'a [Option<String>],
    view: View,
) -> Vec<(&'static str, Cow<'a, str>)> {
    let link = |link: &Link| link.to.and_then(|to| names[to].as_deref());
    let place = |to: &Link| link(to).map_or(Cow::Borrowed(""), |name| format!("url(#{name})").into());
    let paint = |coat: &Coat| match coat.flat {
        _ if coat.gradient.to.is_some() => place(&coat.gradient),
        Some(flat) => flat.text().into(),
        None => Cow::Borrowed(""),
    };
    let share = |coat: &Coat| coat.share.map_or(Cow::Borrowed(""), |share| written(share).into());
    let (first, id) = match part.kind {
        Kind::Svg => ([("xmlns", SVG.into()), ("viewBox", view.text().into())], None),
        Kind::Mark => (<[(&str, Cow<str>); 2]>::default(), Some("mark")),
        Kind::Slice => (<[(&str, Cow<str>); 2]>::default(), Some("slice")),
        _ => (<[(&str, Cow<str>); 2]>::default(), name),
    };
    let mut all = Vec::from(first);
    all.push(("id", id.unwrap_or_default().into()));
    all.push((
        "href",
        link(&part.href).map_or(Cow::Borrowed(""), |name| format!("#{name}").into()),
    ));
    all.extend(part.kind.says().map(|(name, _)| (name, part.said(name).into())));
    if part.kind == Kind::Stop {
        all.push(("stop-color", paint(&part.fill)));
        all.push(("stop-opacity", share(&part.fill)));
    } else {
        all.push(("fill", paint(&part.fill)));
        all.push(("fill-opacity", share(&part.fill)));
        all.push(("stroke", paint(&part.stroke)));
        all.push(("stroke-opacity", share(&part.stroke)));
    }
    all.push(("clip-path", place(&part.clip)));
    all.push(("mask", place(&part.mask)));
    all
}
