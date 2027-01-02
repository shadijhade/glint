//! The bookmarks of a document, which readers show beside the pages.

use super::draft::Draft;
use super::file::{Pdf, once};
use super::leads::{Lead, Leads, leads_in};
use super::text::{text_bytes, text_of};
use super::value::{Dict, Ref, Value, dict_in, number_in, text, text_in};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// A bookmark, and those below it.
#[derive(Clone, Debug)]
pub struct Bookmark {
    /// What it is called.
    pub title: String,
    /// Where it leads.
    pub lead: Lead,
    /// Whether those below it are shown from the beginning.
    pub is_open: bool,
    /// What else its file says of it, such as its color.
    pub look: Option<Dict>,
    /// Those below it.
    pub kids: Vec<Bookmark>,
}

/// How many bookmarks can stand below one another. Those that are deeper are left out: no document has so many levels.
const MOST_DEPTH: usize = 500;

/// The bookmarks of a file.
pub fn bookmarks_of(pdf: &Pdf) -> Done<Arc<Vec<Bookmark>>> {
    once(&pdf.known.bookmarks, || {
        let leads = leads_in(pdf)?;
        let root = dict_in(Some(pdf.catalog()), "Outlines")?;
        Ok(Arc::new(below(root.as_ref(), &leads, &mut HashSet::new(), 0)?))
    })
}

fn below(parent: Option<&Dict>, leads: &Leads, seen: &mut HashSet<u64>, depth: usize) -> Done<Vec<Bookmark>> {
    let mut bookmarks = Vec::new();
    let mut next = parent.map(|parent| parent.value("First")).unwrap_or_default();
    while let Value::Ref(own) = &next
        && depth < MOST_DEPTH
        && seen.insert(own.number)
    {
        let Some(dict) = next.dict()? else { break };
        bookmarks.push(Bookmark {
            title: text_of(&text_in(Some(&dict), "Title")?.unwrap_or_default()),
            lead: leads.lead_of(&dict)?,
            is_open: number_in(Some(&dict), "Count")?.unwrap_or(0.0) > 0.0,
            kids: below(Some(&dict), leads, seen, depth + 1)?,
            look: Some(dict.clone()),
        });
        next = dict.value("Next");
    }
    Ok(bookmarks)
}

/// Those of `bookmarks` whose page is still there, and those that have one of these below them. The ones that open something else,
/// or nothing, belong to the whole of a file.
#[must_use]
pub fn bookmarks_left(bookmarks: &[Bookmark], draft: &Draft, is_whole: bool) -> Vec<Bookmark> {
    let left = bookmarks.iter().filter_map(|bookmark| {
        let kids = bookmarks_left(&bookmark.kids, draft, is_whole);
        let is_there = match &bookmark.lead {
            Lead::Outside => is_whole,
            Lead::Nowhere => false,
            Lead::To(to) => draft.place_of(&to.page).is_some(),
        };
        // One whose own page is gone leads to where the first below it does.
        let lead = if is_there {
            bookmark.lead.clone()
        } else {
            kids.first()?.lead.clone()
        };
        Some(Bookmark {
            title: bookmark.title.clone(),
            lead,
            is_open: bookmark.is_open,
            look: bookmark.look.clone(),
            kids,
        })
    });
    left.collect()
}

/// Whether one of `bookmarks` only gives the number of its page.
#[must_use]
pub fn are_numbered(bookmarks: &[Bookmark]) -> bool {
    bookmarks
        .iter()
        .any(|bookmark| bookmark.lead.is_numbered() || are_numbered(&bookmark.kids))
}

/// Adds `bookmarks` to `draft`.
#[must_use]
pub fn add_bookmarks(draft: &Draft, bookmarks: &[Bookmark]) -> Ref {
    let root = draft.add(Value::Null);
    let mut dict = add_below(draft, &root, bookmarks);
    dict.set("Count", Value::Number(shown_of(bookmarks)));
    draft.set(&root, Value::Dict(dict));
    root
}

/// Adds them with `parent` above them. Gives what that one has to say of them.
fn add_below(draft: &Draft, parent: &Ref, bookmarks: &[Bookmark]) -> Dict {
    let refs: Vec<Ref> = bookmarks.iter().map(|_| draft.add(Value::Null)).collect();
    let stands = |reference: Option<&Ref>| reference.cloned().map_or(Value::Null, Value::Ref);
    for (at, (bookmark, own)) in bookmarks.iter().zip(&refs).enumerate() {
        let look = |key: &str| bookmark.look.as_ref().map(|look| look.value(key)).unwrap_or_default();
        let (target, action) = match &bookmark.lead {
            Lead::To(to) => (to.written(), Value::Null),
            Lead::Outside => (Value::Null, look("A")),
            Lead::Nowhere => (Value::Null, Value::Null),
        };
        let mut dict = Dict::with([
            ("Title", text(text_bytes(&bookmark.title))),
            ("Parent", Value::Ref(parent.clone())),
            ("Prev", stands(at.checked_sub(1).and_then(|before| refs.get(before)))),
            ("Next", stands(refs.get(at + 1))),
            ("Dest", target),
            ("A", action),
            ("C", look("C")),
            ("F", look("F")),
        ]);
        if !bookmark.kids.is_empty() {
            let shown = shown_of(&bookmark.kids);
            dict.set("Count", Value::Number(if bookmark.is_open { shown } else { -shown }));
        }
        draft.set(own, Value::Dict(dict.and(&add_below(draft, own, &bookmark.kids))));
    }
    Dict::with([("First", stands(refs.first())), ("Last", stands(refs.last()))])
}

/// How many lines a reader shows for them at first.
fn shown_of(bookmarks: &[Bookmark]) -> f64 {
    let own = bookmarks.iter().filter(|bookmark| bookmark.is_open);
    nearest_f64(bookmarks.len()) + own.map(|bookmark| shown_of(&bookmark.kids)).sum::<f64>()
}
