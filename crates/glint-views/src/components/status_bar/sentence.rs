//! What the selection weighs and holds, said in the dock's words.
//!
//! The counts the bar says today (`counts`) gain what was found out about the selection: a folder's inside
//! ("3.2 GB · 1,204 files inside"), and what fits the files ("1,230 lines", "12 min 31 s", "1920 × 1080",
//! "48 pages"). Nothing is said that isn't known: an unknown part is left out, never a placeholder.
//! Nothing here touches GPUI's windows, so the words are tested on their own.

use super::summary::{self, Summary, count_parts, counts, format_size};
use crate::i18n::{self, Separator};
use crate::kit::isolate_name;
use crate::kit::prelude::*;
use crate::t;
use glint_model::aware::{CopiedHash, Media, Probed, Verdict, verdict};
use glint_model::entries::{FileEntry, is_link, is_recycled};
use glint_model::format::{format_dimensions, plural};
use glint_model::num::{nearest_f64, usize_from_u64};
use glint_model::text::shortened;
use std::borrow::Borrow;

/// What is known about the selection beyond its count and its files' bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deep {
    /// Everything selected, folders' insides included; None when no folder is selected or one isn't known yet.
    pub bytes: Option<u64>,
    /// The files inside the selected folders; None when not known.
    pub inside: Option<u64>,
    /// "1,230 lines", "12 min 31 s", "1920 × 1080", "48 pages", and how two files differ.
    pub detail: Option<SharedString>,
    /// Every folder's inside is finished (the numbers have stopped growing).
    pub done: bool,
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
    let detail = detail_of(&answers);
    let said = match (selected, answers.as_slice(), copied) {
        ([only], [Some(probed)], Some(copied)) if !only.dir => checksum_words(probed, copied),
        ([one, other], ..) => difference(one, other),
        _ => None,
    };
    let detail = match (detail, said) {
        (Some(detail), Some(said)) => Some(i18n::join(&[detail, said], Separator::Dot).into()),
        (detail, said) => detail.or(said),
    };
    Deep {
        detail,
        ..Deep::default()
    }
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
fn checksum_words(probed: &Probed, copied: &CopiedHash) -> Option<SharedString> {
    match verdict(probed.sums.as_ref()?, copied)? {
        Verdict::Match(algo) => Some(t!("Matches copied {algo}", algo = algo.name())),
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
        detail: None,
        done,
    }
}

/// What fits the selected files, from the first of the four rules that holds for every one of them.
fn detail_of(answers: &[Option<&Probed>]) -> Option<SharedString> {
    let all: Vec<&Probed> = answers.iter().copied().collect::<Option<_>>()?;
    if let [only] = all.as_slice()
        && let Some(media) = only.media.filter(|media| media.width > 0 && media.height > 0)
    {
        return Some(size_of_picture(&media));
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
        return Some(length(seconds));
    }
    if all.iter().all(|probed| probed.text.is_some_and(|text| !text.binary)) {
        let lines = all
            .iter()
            .filter_map(|probed| probed.text)
            .fold(0u64, |sum, text| sum.saturating_add(text.lines));
        return Some(lines_words(lines));
    }
    if all.iter().all(|probed| probed.pages.is_some()) {
        let pages = all.iter().filter_map(|probed| probed.pages).map(u64::from).sum();
        return Some(pages_words(pages));
    }
    None
}

fn has_length(media: &Media) -> bool {
    media.seconds.is_finite() && media.seconds > 0.
}

/// "1920 × 1080", and its length after it when it has one: "1920 × 1080 · 2 min 31 s".
fn size_of_picture(media: &Media) -> SharedString {
    let across = format_dimensions(media.width, media.height);
    if has_length(media) {
        i18n::join(&[across, length(media.seconds).to_string()], Separator::Dot).into()
    } else {
        across.into()
    }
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
    let head = if brief && s.selected > 0 {
        summary::selected(s.selected)
    } else {
        i18n::join(&count_parts(s), Separator::Dot).into()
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
    if let Some(detail) = &deep.detail {
        out.push(Piece::Text(detail.clone()));
    }
    out
}

/// The pieces as one line, set apart as the language sets apart facts on one line.
#[must_use]
pub fn words(pieces: &[Piece]) -> SharedString {
    i18n::join(&said(pieces), Separator::Dot).into()
}

/// What each of the pieces says.
pub(super) fn said(pieces: &[Piece]) -> Vec<String> {
    let said = pieces.iter().map(|piece| match piece {
        Piece::Text(text) => text.to_string(),
        Piece::Size(bytes) => format_size(*bytes),
        Piece::Inside(files) => inside_words(*files).to_string(),
    });
    said.collect()
}

/// The facts of [`counts_deep`], one by one.
pub(super) fn facts(s: &Summary, deep: &Deep) -> Vec<String> {
    let known = said(pieces(s, deep).get(1..).unwrap_or(&[]));
    count_parts(s).into_iter().chain(known).collect()
}

/// The dock's start words: `counts`, with what `deep` knows.
#[must_use]
pub fn counts_deep(s: &Summary, deep: &Deep) -> SharedString {
    if *deep == Deep::default() {
        return counts(s);
    }
    words(&pieces(s, deep))
}
