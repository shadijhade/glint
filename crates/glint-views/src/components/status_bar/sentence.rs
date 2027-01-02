//! What the selection weighs and holds, said in the dock's words.
//!
//! The counts the bar says today (`counts`) gain what was found out about the selection: a folder's inside
//! ("3.2 GB · 1,204 files inside"), and what fits the files ("1,230 lines", "12 min 31 s", "1920 × 1080",
//! "48 pages"). Nothing is said that isn't known: an unknown part is left out, never a placeholder. Where there is no room
//! for all of it, what matters least goes first ([`Worth`]).
//! Nothing here touches GPUI's windows, so the words are tested on their own.

use super::summary::{self, Summary, count_facts, count_words, counts, format_size};
use crate::i18n::{self, Separator};
use crate::kit::isolate_name;
use crate::kit::prelude::*;
use crate::t;
use glint_model::aware::{CopiedHash, Media, Probed, Verdict, verdict};
use glint_model::entries::{FileEntry, is_link, is_recycled};
use glint_model::format::{format_date, format_dimensions, format_frame_rate, plural};
use glint_model::num::{nearest_f64, usize_from_u64};
use glint_model::store::{StatusCounts, StatusDates};
use glint_model::text::shortened;
use std::borrow::Borrow;

/// What is known about the selection beyond its count and its files' bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deep {
    /// Everything selected, folders' insides included; None when no folder is selected or one isn't known yet.
    pub bytes: Option<u64>,
    /// The files inside the selected folders; None when not known.
    pub inside: Option<u64>,
    /// "1,230 lines", "12 min 31 s", "1920 × 1080", "48 pages", how two files differ, and when one was made and changed.
    pub facts: Vec<Fact>,
    /// Every folder's inside is finished (the numbers have stopped growing).
    pub done: bool,
}

/// How much one of the bar's facts matters, from least to most. The least goes first where there isn't room for all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Worth {
    /// When the selected item was made and changed: only whoever chose so in Settings is told.
    Date,
    /// How much the whole folder weighs, which its header says as well.
    Folder,
    /// How many pictures a second a video shows.
    FrameRate,
    /// Every other.
    Full,
}

/// Something known of what is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub said: SharedString,
    pub worth: Worth,
}

impl Fact {
    /// One that matters as much as any.
    fn full(said: impl Into<SharedString>) -> Fact {
        Fact {
            said: said.into(),
            worth: Worth::Full,
        }
    }
}

/// The most selected items looked into.
pub const MOST: usize = 64;

/// [`deep_with`] without a copied checksum.
#[cfg(test)]
pub fn deep(selected: &[FileEntry], probed: &dyn Fn(&FileEntry) -> Option<Probed>) -> Deep {
    deep_with(selected, probed, None)
}

/// What is known about `selected`, given what was found out about each, and for one selected file whether it agrees
/// with the checksum `copied` from the clipboard, once that has been checked: "Matches copied SHA-256" after what
/// else is known (a mismatch is not said here). Of two files, it is how they differ that is said there. The answers may
/// be borrowed, as the bar's are from Aware on each frame.
pub fn deep_with<P: Borrow<Probed>>(
    selected: &[FileEntry],
    probed: &dyn Fn(&FileEntry) -> Option<P>,
    copied: Option<&CopiedHash>,
) -> Deep {
    if selected.is_empty() || selected.len() > MOST {
        return Deep::default();
    }
    let held: Vec<Option<P>> = selected.iter().map(probed).collect();
    let answers: Vec<Option<&Probed>> = held.iter().map(|answer| answer.as_ref().map(Borrow::borrow)).collect();
    if selected.iter().any(|entry| entry.dir) {
        return folders_deep(selected, &answers);
    }
    let mut facts = facts_of(&answers);
    facts.extend(match (selected, answers.as_slice(), copied) {
        ([only], [Some(probed)], Some(copied)) if !only.dir => checksum_words(probed, copied),
        ([one, other], ..) => difference(one, other).map(Fact::full),
        _ => None,
    });
    Deep {
        facts,
        ..Deep::default()
    }
}

/// When the only item that is selected was made and when it was changed, whichever of them `say` has and is known. In the
/// Recycle Bin an item's date is when it was deleted.
#[must_use]
pub fn dates(selected: &[FileEntry], probed: Option<&Probed>, say: StatusDates) -> Vec<Fact> {
    let [only] = selected else { return Vec::new() };
    if is_recycled(only) {
        return Vec::new();
    }
    let when = |at: i64| (at > 0).then(|| format_date(at, None, i18n::language()));
    let created = probed.and_then(|probed| probed.created).filter(|_| say.created);
    let created = created.and_then(when);
    let modified = when(only.modified).filter(|_| say.modified);
    let said = [
        created.map(|when| t!("Created {when}", when = when)),
        modified.map(|when| t!("Modified {when}", when = when)),
    ];
    let fact = |said| Fact {
        said,
        worth: Worth::Date,
    };
    said.into_iter().flatten().map(fact).collect()
}

/// How two files differ in date and size, said of the newer one, or of the bigger one when their dates don't tell.
/// `None` when they differ in neither: they may still differ inside. In the Recycle Bin the date is when an item was
/// deleted, which says nothing of the file.
#[must_use]
pub fn difference(one: &FileEntry, other: &FileEntry) -> Option<SharedString> {
    if is_recycled(one) {
        return None;
    }
    let (newer, older) = if one.modified >= other.modified {
        (one, other)
    } else {
        (other, one)
    };
    let named = |entry: &FileEntry| isolate_name(shortened(&entry.name, LONGEST_NAME).into_owned());
    let (bigger, size) = (newer.size > older.size, format_size(newer.size.abs_diff(older.size)));
    // A date of 0 isn't known.
    let known = older.modified > 0;
    let apart = u64::try_from(newer.modified.saturating_sub(older.modified)).unwrap_or(0);
    if !known || apart <= DATES_ROUNDED_TO {
        let bigger = if bigger { newer } else { older };
        return (newer.size != older.size).then(|| t!("“{name}” is {size} bigger", name = named(bigger), size = size));
    }
    let (name, time) = (named(newer), time_apart(apart));
    // For translators: {time} is how much newer, such as "3 days" or "1 h 30 min", and {size} how much bigger, "14 KB".
    Some(if newer.size == older.size {
        t!("“{name}” is {time} newer and the same size", name = name, time = time)
    } else if bigger {
        t!(
            "“{name}” is {time} newer and {size} bigger",
            name = name,
            time = time,
            size = size
        )
    } else {
        t!(
            "“{name}” is {time} newer and {size} smaller",
            name = name,
            time = time,
            size = size
        )
    })
}

/// The most characters of a name in the bar's line.
const LONGEST_NAME: usize = 28;

/// A FAT drive keeps a file's date to 2 seconds, so that a copy there can seem that much newer or older. In ms.
const DATES_ROUNDED_TO: u64 = 2_000;

/// "3 days", or a shorter time as [`length`] says it. `ms` is more than 0.
fn time_apart(ms: u64) -> SharedString {
    const DAY: u64 = 24 * 60 * 60 * 1_000;
    if ms < DAY {
        length(nearest_f64(ms) / 1_000.)
    } else {
        plural(usize_from_u64((ms + DAY / 2) / DAY), "day").into()
    }
}

/// What a file's checksums say about the one copied: None until they have been compared.
fn checksum_words(probed: &Probed, copied: &CopiedHash) -> Option<Fact> {
    match verdict(probed.sums.as_ref()?, copied)? {
        Verdict::Match(algo) => Some(Fact::full(t!("Matches copied {algo}", algo = algo.name()))),
        // A mismatch is said in the right-click menu only; here a checksum copied for something else would flag
        // every file selected.
        Verdict::Mismatch(_) => None,
    }
}

/// What a selection with folders in it weighs: every folder's inside, and the files' own sizes. Unknown (all of
/// it) while any folder has no answer. What a link leads to is elsewhere, and no part of it: links alone weigh nothing
/// that is worth saying.
fn folders_deep(selected: &[FileEntry], answers: &[Option<&Probed>]) -> Deep {
    let leads_away = |entry: &FileEntry| entry.dir && is_link(entry);
    if selected.iter().all(leads_away) {
        return Deep::default();
    }
    let (mut bytes, mut files, mut done) = (0u64, 0u64, true);
    let weighed = selected.iter().zip(answers).filter(|(entry, _)| !leads_away(entry));
    for (entry, answer) in weighed {
        if entry.dir {
            let Some(inside) = answer.and_then(|probed| probed.inside) else {
                return Deep::default();
            };
            bytes = bytes.saturating_add(inside.bytes);
            files = files.saturating_add(inside.files);
            done &= inside.done;
        } else {
            bytes = bytes.saturating_add(entry.size);
        }
    }
    Deep {
        bytes: Some(bytes),
        inside: (files > 0).then_some(files),
        facts: Vec::new(),
        done,
    }
}

/// What fits the selected files, from the first of the four rules that holds for every one of them.
fn facts_of(answers: &[Option<&Probed>]) -> Vec<Fact> {
    let Some(all) = answers.iter().copied().collect::<Option<Vec<&Probed>>>() else {
        return Vec::new();
    };
    if let [only] = all.as_slice()
        && let Some(media) = only.media.filter(|media| media.width > 0 && media.height > 0)
    {
        return size_of_picture(&media);
    }
    if all
        .iter()
        .all(|probed| probed.media.is_some_and(|media| has_length(&media)))
    {
        let seconds: f64 = all
            .iter()
            .filter_map(|probed| probed.media)
            .map(|media| media.seconds)
            .sum();
        return vec![Fact::full(length(seconds))];
    }
    if all.iter().all(|probed| probed.text.is_some_and(|text| !text.binary)) {
        let lines = all
            .iter()
            .filter_map(|probed| probed.text)
            .fold(0u64, |sum, text| sum.saturating_add(text.lines));
        return vec![Fact::full(lines_words(lines))];
    }
    if all.iter().all(|probed| probed.pages.is_some()) {
        let pages = all.iter().filter_map(|probed| probed.pages).map(u64::from).sum();
        return vec![Fact::full(pages_words(pages))];
    }
    Vec::new()
}

fn has_length(media: &Media) -> bool {
    media.seconds.is_finite() && media.seconds > 0.
}

/// "1920 × 1080", and of a video its frame rate and its length as well: "1920 × 1080 · 29.97 fps · 2 min 31 s".
fn size_of_picture(media: &Media) -> Vec<Fact> {
    let mut facts = vec![Fact::full(format_dimensions(media.width, media.height))];
    if media.frame_rate > 0 {
        facts.push(Fact {
            said: format_frame_rate(media.frame_rate).into(),
            worth: Worth::FrameRate,
        });
    }
    if has_length(media) {
        facts.push(Fact::full(length(media.seconds)));
    }
    facts
}

/// A length of time as a person says it: "45 s", "12 min 31 s", "1 h 5 min".
#[must_use]
pub fn length(seconds: f64) -> SharedString {
    let total = glint_model::num::saturating_u64(seconds.round()).max(1);
    let (hours, minutes, rest) = (total / 3600, total % 3600 / 60, total % 60);
    if hours > 0 {
        if minutes == 0 {
            t!("{h} h", h = hours)
        } else {
            t!("{h} h {m} min", h = hours, m = minutes)
        }
    } else if minutes > 0 {
        if rest == 0 {
            t!("{m} min", m = minutes)
        } else {
            t!("{m} min {s} s", m = minutes, s = rest)
        }
    } else {
        t!("{s} s", s = rest)
    }
}

/// "1,230 lines", "1 line".
fn lines_words(lines: u64) -> SharedString {
    plural(usize_from_u64(lines), "line").into()
}

/// "48 pages", "1 page".
fn pages_words(pages: u64) -> SharedString {
    plural(usize_from_u64(pages), "page").into()
}

/// "1,204 files inside", "1 file inside".
#[must_use]
pub fn inside_words(files: u64) -> SharedString {
    t!("{files} inside", files = plural(usize_from_u64(files), "file"))
}

/// One piece of the dock's start words. The numbers that can still grow are apart, so the bar can roll them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Words that don't change while the selection stays: "25 items · 1 selected item", "1,230 lines".
    Text(SharedString),
    /// The selection's weight in bytes, said as `format_size` says it.
    Size(u64),
    /// The files inside the selected folders, said by [`inside_words`].
    Inside(u64),
    /// What else is known of the selection.
    Known(Fact),
}

/// The pieces of [`counts_deep`], in order; [`words`] sets them apart.
#[must_use]
pub fn pieces(s: &Summary, deep: &Deep) -> Vec<Piece> {
    pieces_in(s, deep, false)
}

/// [`pieces`], starting at the selection when `brief` and something is selected: where the dock's end is tight,
/// what is selected is said, and how much the folder holds is not.
#[must_use]
pub fn pieces_in(s: &Summary, deep: &Deep, brief: bool) -> Vec<Piece> {
    // The counts without the files' size: the size is a piece of its own, with what is known of the folders.
    let head = if brief && s.selected > 0 && s.counts == StatusCounts::Words {
        summary::selected(s.selected)
    } else {
        let counted: Vec<String> = count_facts(s).into_iter().map(|(said, _)| said).collect();
        i18n::join(&counted, Separator::Dot).into()
    };
    let mut out = vec![Piece::Text(head)];
    if let Some(bytes) = deep.bytes {
        out.push(Piece::Size(bytes));
    } else if s.selected_files > 0 {
        out.push(Piece::Size(s.selected_bytes));
    }
    if let Some(files) = deep.inside {
        out.push(Piece::Inside(files));
    }
    out.extend(deep.facts.iter().cloned().map(Piece::Known));
    out
}

/// The pieces as one line, set apart as the language sets apart facts on one line.
#[must_use]
pub fn words(pieces: &[Piece]) -> SharedString {
    let said: Vec<String> = said(pieces).into_iter().map(|(said, _)| said).collect();
    i18n::join(&said, Separator::Dot).into()
}

/// What each of the pieces says, and how much it matters.
pub(super) fn said(pieces: &[Piece]) -> Vec<(String, Worth)> {
    let said = pieces.iter().map(|piece| match piece {
        Piece::Text(text) => (text.to_string(), Worth::Full),
        Piece::Size(bytes) => (format_size(*bytes), Worth::Full),
        Piece::Inside(files) => (inside_words(*files).to_string(), Worth::Full),
        Piece::Known(fact) => (fact.said.to_string(), fact.worth),
    });
    said.collect()
}

/// The facts of [`counts_deep`], one by one, and how much each matters.
pub(super) fn facts(s: &Summary, deep: &Deep) -> Vec<(String, Worth)> {
    let known = said(pieces(s, deep).get(1..).unwrap_or(&[]));
    count_facts(s).into_iter().chain(known).collect()
}

/// The facts on two lines, where there is little room beside the toolbar: what is selected, and under it what is known of
/// it. Its dates take the first line, being as long as all the rest. With nothing selected it is how many items there are,
/// and under it how much the folder weighs.
pub(super) fn on_two_lines(s: &Summary, deep: &Deep) -> [Vec<(String, Worth)>; 2] {
    if s.selected == 0 {
        let (weight, counts) = count_facts(s)
            .into_iter()
            .partition(|(_, worth)| *worth == Worth::Folder);
        return [counts, weight];
    }
    let mut first = said(&pieces_in(s, deep, true));
    let known = first.split_off(first.len().min(1));
    let (dates, rest): (Vec<_>, Vec<_>) = known.into_iter().partition(|(_, worth)| *worth == Worth::Date);
    [if dates.is_empty() { first } else { dates }, rest]
}

/// [`counts_deep`] in words, whatever Settings say: for a screen reader, and for whoever points at the numbers.
#[must_use]
pub fn spelled(s: &Summary, deep: &Deep) -> SharedString {
    let known = said(pieces(s, deep).get(1..).unwrap_or(&[]));
    let all: Vec<String> = count_words(s).into_iter().chain(known).map(|(said, _)| said).collect();
    i18n::join(&all, Separator::Dot).into()
}

/// The dock's start words: `counts`, with what `deep` knows.
#[must_use]
pub fn counts_deep(s: &Summary, deep: &Deep) -> SharedString {
    if *deep == Deep::default() {
        return counts(s);
    }
    words(&pieces(s, deep))
}
