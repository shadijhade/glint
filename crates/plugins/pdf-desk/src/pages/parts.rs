//! How a PDF is split: which pages come into which file, and what the files are called.

use super::files::plain_name;
use super::ranges::Range;
use crate::pdf::file::Pdf;
use crate::pdf::leads::Lead;
use crate::pdf::outline::Bookmark;
use crate::pdf::pages::Page;
use glint_plugin::letters::trimmed;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation as _;

/// A new file with pages of an old one.
#[derive(Clone)]
pub struct Part {
    /// The old one.
    pub pdf: Arc<Pdf>,
    /// What it is called.
    pub name: String,
    /// The pages.
    pub pages: Vec<Arc<Page>>,
}

/// The longest title that is taken into the name of a file.
const MOST_TITLE: usize = 80;

/// Ranges of so many pages each.
#[must_use]
pub fn ranges_of_each(pdf: &Pdf, count: usize) -> Vec<Range> {
    if count == 0 {
        return Vec::new();
    }
    let last = pdf.pages().len();
    let firsts = (0..last).step_by(count);
    firsts
        .map(|before| Range {
            first: before + 1,
            last: before.saturating_add(count).min(last),
        })
        .collect()
}

fn pages_in(pdf: &Pdf, first: usize, last: usize) -> Vec<Arc<Page>> {
    let pages = pdf.pages().get(first - 1..last);
    pages.unwrap_or_default().to_vec()
}

/// A file for each range, with its pages in the name.
#[must_use]
pub fn parts_by_ranges(pdf: &Arc<Pdf>, ranges: &[Range]) -> Vec<Part> {
    let digits = pdf.pages().len().to_string().len();
    let stem = pdf.item.stem();
    let parts = ranges.iter().map(|range| {
        let Range { first, last } = *range;
        // With zeros before them, the files stand in the order of the pages.
        let name = if first == last {
            format!("{stem} {first:0digits$}.pdf")
        } else {
            format!("{stem} {first:0digits$}-{last:0digits$}.pdf")
        };
        Part {
            pdf: Arc::clone(pdf),
            name,
            pages: pages_in(pdf, first, last),
        }
    });
    parts.collect()
}

/// A bookmark of a file without those below it.
#[derive(Clone, Debug)]
pub struct Mark {
    /// On which level it is, from 1 on.
    level: usize,
    title: String,
    /// The number of the page that it leads to.
    page: Option<usize>,
}

/// All bookmarks of a file, one after another as they stand there.
#[must_use]
pub fn marks_of(pdf: &Pdf, bookmarks: &[Bookmark]) -> Vec<Mark> {
    let pages = pdf.pages().iter().map(|page| (page.reference.number, page.number));
    let mut marks = Vec::new();
    add_marks(bookmarks, 1, &pages.collect(), &mut marks);
    marks
}

fn add_marks(bookmarks: &[Bookmark], level: usize, pages: &HashMap<u64, usize>, marks: &mut Vec<Mark>) {
    for bookmark in bookmarks {
        marks.push(Mark {
            level,
            title: bookmark.title.clone(),
            page: match &bookmark.lead {
                Lead::To(to) => pages.get(&to.page.number).copied(),
                Lead::Outside | Lead::Nowhere => None,
            },
        });
        add_marks(&bookmark.kids, level + 1, pages, marks);
    }
}

/// A file for each bookmark, down to so many levels, with its title as the name.
#[must_use]
pub fn parts_by_bookmarks(pdf: &Arc<Pdf>, marks: &[Mark], levels: usize) -> Vec<Part> {
    let mut titles = titles_of(marks, levels);
    // What stands before the first bookmark, such as a title page, is a part too.
    titles.entry(1).or_insert_with(|| pdf.item.stem());
    let digits = titles.len().to_string().len();
    let ends = titles.keys().skip(1).map(|next| next - 1).chain([pdf.pages().len()]);
    let parts = titles.iter().zip(ends).enumerate().map(|(at, ((first, title), last))| {
        let number = at + 1;
        let name = format!("{number:0digits$} {}", beginning_of(&plain_name(title)));
        Part {
            pdf: Arc::clone(pdf),
            name: format!("{}.pdf", trimmed(&name)),
            pages: pages_in(pdf, *first, last),
        }
    });
    parts.collect()
}

/// As much of a title as fits. No emoji and no letter is cut in half: many of them are made of several signs.
fn beginning_of(title: &str) -> &str {
    let (mut end, mut length) = (0, 0);
    for letter in title.graphemes(true) {
        length += letter.encode_utf16().count();
        if length > MOST_TITLE {
            break;
        }
        end += letter.len();
    }
    trimmed(title.get(..end).unwrap_or(title))
}

/// The least number of levels with which the bookmarks split a file: often the first has only one, for the whole.
#[must_use]
pub fn levels_needed(marks: &[Mark]) -> usize {
    let all = depth_of(marks);
    (1..all)
        .find(|levels| titles_of(marks, *levels).len() > 1)
        .unwrap_or(all)
}

/// How many levels of bookmarks there are.
#[must_use]
pub fn depth_of(marks: &[Mark]) -> usize {
    marks.iter().map(|mark| mark.level).max().unwrap_or(0)
}

/// The pages that a bookmark leads to, with its title. Of several for one page the first counts.
fn titles_of(marks: &[Mark], levels: usize) -> BTreeMap<usize, &str> {
    let mut titles = BTreeMap::new();
    for mark in marks.iter().filter(|mark| mark.level <= levels) {
        if let Some(page) = mark.page {
            titles.entry(page).or_insert(&*mark.title);
        }
    }
    titles
}
