//! The lists of a Word document. What is before an item is in none of its text: a part of its own says how each list is
//! numbered, and the items are to be counted.

use super::markdown::Marker;
use super::numbers::Signs;
use super::xml::{Element, Xml};
use std::collections::HashMap;

/// How deep in one another lists can be.
const DEPTHS: usize = 9;

/// How the items of a list are marked that are as deep as one another.
struct Level {
    /// The number of the first one.
    first: usize,
    /// What the numbers are written in. None for a bullet.
    signs: Option<Signs>,
    /// What is before an item: `%1` in it stands for the number of the outermost list, `%2` for that of the one in it,
    /// and so on.
    label: String,
    /// The numbers of the outer lists are in digits here, whatever they are written in there.
    has_digits: bool,
}

/// A kind of list. Lists of the same kind are counted together.
#[derive(Default)]
struct Kind {
    levels: HashMap<usize, Level>,
    /// The style for lists that this is the kind of, and the one that says how this kind is numbered in its place.
    style: Option<String>,
    of_style: Option<String>,
    /// The numbers of the last items, from the outermost list on.
    last: [Option<usize>; DEPTHS],
}

/// A list, by its kind and what it has of its own.
#[derive(Default)]
struct List {
    kind: String,
    levels: HashMap<usize, Level>,
    /// The numbers that it begins anew with, by how deep. Each is taken by the first item there.
    anew: HashMap<usize, usize>,
}

#[derive(Default)]
pub(super) struct Lists {
    kinds: HashMap<String, Kind>,
    lists: HashMap<String, List>,
}

impl Level {
    /// Reads the one that was opened last.
    fn read(xml: &mut Xml<'_>) -> Self {
        let mut level = Self {
            first: 0,
            signs: Some(Signs::Digits),
            label: String::new(),
            has_digits: false,
        };
        xml.each(|element| match element.name() {
            "start" => level.first = number(element, "val").unwrap_or_default(),
            "numFmt" => level.signs = signs(&element.get("val").unwrap_or_default()),
            "lvlText" => level.label = element.get("val").unwrap_or_default(),
            "isLgl" => level.has_digits = element.is_on(),
            _ => {}
        });
        level
    }
}

/// A number that the attribute `name` of `element` says.
fn number(element: &Element<'_>, name: &str) -> Option<usize> {
    element.get(name)?.parse().ok()
}

/// The signs that Word calls `format`. None for a bullet.
fn signs(format: &str) -> Option<Signs> {
    Some(match format {
        "bullet" => return None,
        "none" => Signs::Nothing,
        "decimalZero" => Signs::TwoDigits,
        "lowerLetter" => Signs::SMALL_LETTERS,
        "upperLetter" => Signs::LETTERS,
        "lowerRoman" => Signs::SMALL_ROMAN,
        "upperRoman" => Signs::ROMAN,
        "russianLower" => Signs::SMALL_RUSSIAN,
        "russianUpper" => Signs::RUSSIAN,
        "chineseCounting"
        | "chineseCountingThousand"
        | "taiwaneseCounting"
        | "taiwaneseCountingThousand"
        | "japaneseCounting" => Signs::Chinese,
        _ => Signs::Digits,
    })
}

impl Lists {
    /// Reads them from the part of a document that has them.
    pub(super) fn read(text: &str) -> Self {
        let mut all = Self::default();
        let mut xml = Xml::new(text);
        if xml.enter("numbering").is_none() {
            return all;
        }
        while let Some(element) = xml.element() {
            match (element.name(), element.get("abstractNumId"), element.get("numId")) {
                ("abstractNum", Some(id), _) => {
                    let kind = Kind::read(&mut xml);
                    all.kinds.insert(id, kind);
                }
                ("num", _, Some(id)) => {
                    let list = List::read(&mut xml);
                    all.lists.insert(id, list);
                }
                _ => xml.skip(),
            }
        }
        for list in all.lists.values_mut() {
            let style = all.kinds.get(&list.kind).and_then(|kind| kind.of_style.as_ref());
            let of_style =
                style.and_then(|style| all.kinds.iter().find(|(_, kind)| kind.style.as_ref() == Some(style)));
            if let Some((id, _)) = of_style {
                list.kind.clone_from(id);
            }
        }
        all
    }

    /// Counts an item of the list `id`, which is in `depth` others, and gives what is before it. None, where there is
    /// nothing.
    pub(super) fn next(&mut self, id: &str, depth: usize) -> Option<Marker> {
        let depth = depth.min(DEPTHS - 1);
        let list = self.lists.get_mut(id)?;
        let kind = self.kinds.get_mut(&list.kind)?;
        let anew = list.anew.remove(&depth);
        let level_at = |depth: usize| list.levels.get(&depth).or_else(|| kind.levels.get(&depth));
        let level = level_at(depth)?;
        let after = kind.last[depth].map(|last| last.saturating_add(1));
        let number = anew.or(after).unwrap_or(level.first);
        kind.last[depth] = Some(number);
        // The lists in it begin anew.
        kind.last[depth + 1..].fill(None);
        let Some(signs) = level.signs else {
            return Some(Marker::Bullet);
        };
        let mut label = String::new();
        let mut rest = level.label.chars();
        while let Some(c) = rest.next() {
            let after = rest.as_str().chars().next().and_then(|c| c.to_digit(10));
            let of = after
                .filter(|_| c == '%')
                .and_then(|digit| usize::try_from(digit).ok()?.checked_sub(1));
            let Some(of) = of else {
                label.push(c);
                continue;
            };
            rest.next();
            if let Some(outer) = level_at(of) {
                let number = kind.last[of].unwrap_or(outer.first);
                let signs = outer.signs.filter(|_| !level.has_digits).unwrap_or_default();
                label.push_str(&signs.write(number));
            }
        }
        let is_number = signs == Signs::Digits
            && [".", ")"]
                .iter()
                .any(|end| level.label == format!("%{}{end}", depth + 1));
        if label.trim().is_empty() {
            None
        } else if is_number {
            Some(Marker::Number(number, label))
        } else {
            Some(Marker::Label(label))
        }
    }
}

impl Kind {
    /// Reads the one that was opened last.
    fn read(xml: &mut Xml<'_>) -> Self {
        let mut kind = Self::default();
        while let Some(element) = xml.element() {
            match (element.name(), number(&element, "ilvl")) {
                ("lvl", Some(depth)) => {
                    kind.levels.insert(depth, Level::read(xml));
                    continue;
                }
                ("styleLink", _) => kind.style = element.get("val"),
                ("numStyleLink", _) => kind.of_style = element.get("val"),
                _ => {}
            }
            xml.skip();
        }
        kind
    }
}

impl List {
    /// Reads the one that was opened last.
    fn read(xml: &mut Xml<'_>) -> Self {
        let mut list = Self::default();
        while let Some(element) = xml.element() {
            match (element.name(), number(&element, "ilvl")) {
                ("abstractNumId", _) => list.kind = element.get("val").unwrap_or_default(),
                ("lvlOverride", Some(depth)) => {
                    while let Some(element) = xml.element() {
                        match element.name() {
                            "lvl" => {
                                list.levels.insert(depth, Level::read(xml));
                                continue;
                            }
                            "startOverride" => {
                                list.anew.extend(number(&element, "val").map(|first| (depth, first)));
                            }
                            _ => {}
                        }
                        xml.skip();
                    }
                    continue;
                }
                _ => {}
            }
            xml.skip();
        }
        list
    }
}
