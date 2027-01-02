//! The pages of a PDF. They hang on a tree, and what a branch says of paper and turning is meant for all pages below it.

use super::file::{Opened, Pdf};
use super::value::{Dict, Ref, Value, dict_in, is_named, list_in, number_in};
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// A page of a file.
#[derive(Debug)]
pub struct Page {
    /// Which one of the file's pages it is, from 1 on.
    pub number: usize,
    /// Its object.
    pub reference: Ref,
    /// What the branches above it say. It counts where the page says nothing itself.
    pub inherited: Dict,
}

/// A page in a new document.
#[derive(Clone)]
pub struct Placed {
    /// The file that it is of.
    pub pdf: Arc<Pdf>,
    /// The page there.
    pub page: Arc<Page>,
    /// How far it is turned to the right, in degrees.
    pub turn: i32,
}

const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Finds the pages of a file with this `catalog`.
pub fn pages_of(pdf: &Pdf, catalog: Dict) -> Done<Opened> {
    let mut opened = Opened {
        catalog,
        ..Opened::default()
    };
    let add = |opened: &mut Opened, reference: Ref, inherited: Dict| {
        let number = opened.pages.len() + 1;
        opened.pages.push(Arc::new(Page {
            number,
            reference,
            inherited,
        }));
    };
    let mut open = vec![(Arc::new(vec![opened.catalog.value("Pages")]), 0, Dict::default())];
    while let Some((kids, next, inherited)) = open.last_mut() {
        let Some(kid) = kids.get(*next).cloned() else {
            open.pop();
            continue;
        };
        *next += 1;
        let Value::Ref(own) = &kid else { continue };
        if opened.branches.contains(&own.number) {
            continue;
        }
        let Some(node) = kid.dict()? else { continue };
        if !node.has("Kids") && !is_named(Some(&node), "Type", "Pages")? {
            add(&mut opened, own.clone(), inherited.clone());
            continue;
        }
        opened.branches.insert(own.number);
        let inherited = inherited.and(&node.only(|key| INHERITED.contains(&key)));
        open.push((list_in(Some(&node), "Kids")?, 0, inherited));
    }
    opened.are_loose = opened.pages.is_empty();
    let root = dict_in(Some(&opened.catalog), "Pages")?;
    let count = number_in(root.as_ref(), "Count")?.unwrap_or(f64::INFINITY);
    if opened.are_loose || (pdf.is_rebuilt() && glint_num::nearest_f64(opened.pages.len()) < count) {
        for reference in loose_in(pdf, &opened.pages)? {
            add(&mut opened, reference, Dict::default());
        }
    }
    Ok(opened)
}

/// The pages that hang on nothing any more, as when the end of a file is missing.
fn loose_in(pdf: &Pdf, pages: &[Arc<Page>]) -> Done<Vec<Ref>> {
    let found: HashSet<u64> = pages.iter().map(|page| page.reference.number).collect();
    let mut loose = Vec::new();
    for number in pdf.numbers() {
        let reference = pdf.reference(number);
        let dict = Value::Ref(reference.clone()).dict()?;
        // What has `Kids` is a branch, whatever it says of itself. In a new file it would hide pages of the others.
        let has_kids = dict.as_ref().is_some_and(|dict| dict.has("Kids"));
        let is_page = !has_kids && is_named(dict.as_ref(), "Type", "Page")?;
        if !is_page || found.contains(&number) || (!found.is_empty() && is_out(number, dict)?) {
            continue;
        }
        loose.push(reference);
    }
    Ok(loose)
}

/// Whether a page was taken out of the document: each branch above it is still there, and one has all its pages without it.
fn is_out(number: u64, page: Option<Dict>) -> Done<bool> {
    let (mut passed, mut at, mut dict) = (HashSet::new(), number, page);
    while passed.insert(at) {
        let parent = dict.as_ref().map(|dict| dict.value("Parent")).unwrap_or_default();
        // Above the tree of another document, whose pages were joined with those of this one, there is nothing.
        let Value::Ref(above) = &parent else {
            return Ok(passed.len() > 1);
        };
        let Some(branch) = parent.dict()? else { return Ok(false) };
        let kids = list_in(Some(&branch), "Kids")?;
        if !kids.iter().any(|kid| kid.as_ref().is_some_and(|kid| kid.number == at)) {
            return has_all(&branch, &kids);
        }
        (at, dict) = (above.number, Some(branch));
    }
    // The branches above it go round in a circle, which only happens in a file that is damaged.
    Ok(false)
}

/// Whether these are all the kids of a branch. Its end can be cut off.
fn has_all(branch: &Dict, kids: &[Value]) -> Done<bool> {
    let mut left = number_in(Some(branch), "Count")?.unwrap_or(f64::INFINITY);
    for kid in kids {
        let dict = kid.dict()?.filter(|dict| dict.has("Kids"));
        left -= number_in(dict.as_ref(), "Count")?
            .filter(|count| *count != 0.0)
            .unwrap_or(1.0);
    }
    Ok(left <= 0.0)
}

/// What a page says of itself, with what the branches above it say.
pub fn dict_of_page(page: &Page) -> Done<Dict> {
    let own = Value::Ref(page.reference.clone()).dict()?;
    Ok(own.map_or_else(|| page.inherited.clone(), |own| page.inherited.and(&own)))
}
