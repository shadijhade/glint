//! What a document has beside its pages when these are parts of a file, or come from several.

use super::attachments::joined_attachments;
use super::content::resources_used;
use super::draft::Draft;
use super::fields::joined_form;
use super::file::Pdf;
use super::layers::joined_layers;
use super::leads::{Destination, Lead, Leads, leads_in};
use super::outline::{Bookmark, add_bookmarks, bookmarks_left, bookmarks_of};
use super::pages::{Page, Placed};
use super::value::{Dict, Key, Value, dict_in, is_named, list, list_in, name};
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// What of a file's catalog holds for a part of it, too.
const FOR_PARTS: [&str; 4] = ["Lang", "ViewerPreferences", "PageLayout", "OutputIntents"];

/// The files of these pages, in the order in which they come, each with its pages.
fn by_files(placed: &[Placed]) -> Vec<(Arc<Pdf>, Vec<Arc<Page>>)> {
    let mut files: Vec<(Arc<Pdf>, Vec<Arc<Page>>)> = Vec::new();
    for one in placed {
        match files.iter_mut().find(|(pdf, _)| Arc::ptr_eq(pdf, &one.pdf)) {
            Some((_, pages)) => pages.push(Arc::clone(&one.page)),
            None => files.push((Arc::clone(&one.pdf), vec![Arc::clone(&one.page)])),
        }
    }
    files
}

/// The catalog for `placed`, whose pages are in `draft` already.
pub fn catalog_of_parts(placed: &[Placed], draft: &Draft) -> Done<Dict> {
    let files = by_files(placed);
    let (mut drawn, mut bookmarks) = (HashSet::new(), Vec::new());
    let (mut pdfs, mut whole) = (Vec::new(), Vec::new());
    for (pdf, pages) in &files {
        let is_whole = pages.len() == pdf.pages().len();
        let leads = leads_in(pdf)?;
        for page in pages {
            cut_out(page, draft, &leads, &mut drawn)?;
        }
        let kids = bookmarks_left(&bookmarks_of(pdf)?, draft, is_whole);
        // When there are several files, each has a bookmark with its name above its own.
        if files.len() == 1 {
            bookmarks.extend(kids);
        } else if let Some(first) = pages.first() {
            bookmarks.push(Bookmark {
                title: pdf.item.stem().to_owned(),
                lead: Lead::To(Destination {
                    page: first.reference.clone(),
                    view: vec![name("Fit")],
                    is_numbered: false,
                }),
                is_open: false,
                look: None,
                kids,
            });
        }
        pdfs.push(Arc::clone(pdf));
        if is_whole {
            whole.push(Arc::clone(pdf));
        }
    }
    let form = joined_form(&pdfs, draft, &drawn)?;
    // What is attached belongs to the whole of a file.
    let attachments = joined_attachments(&whole)?;
    let mut catalog = Dict::with([
        (
            "AcroForm",
            form.map_or(Value::Null, |form| draft.added(Value::Dict(form))),
        ),
        ("OCProperties", joined_layers(&pdfs)?.map_or(Value::Null, Value::Dict)),
        (
            "Names",
            attachments.map_or(Value::Null, |files| {
                Value::Dict(Dict::with([("EmbeddedFiles", Value::Dict(files))]))
            }),
        ),
    ]);
    let outlines = if bookmarks.is_empty() {
        Value::Null
    } else {
        Value::Ref(add_bookmarks(draft, &bookmarks))
    };
    catalog.set("Outlines", outlines);
    if let [pdf] = &*pdfs {
        for key in FOR_PARTS {
            catalog.set(key, pdf.catalog().value(key));
        }
    } else {
        catalog.set("PageMode", name("UseOutlines"));
    }
    Ok(catalog)
}

/// Has the links on a page of a whole file lead to other pages themselves where they only give their numbers.
pub fn pin_links(placed: &Placed, draft: &Draft) -> Done {
    let (leads, reference) = (leads_in(&placed.pdf)?, &placed.page.reference);
    let dict = draft.value_of(reference)?.dict()?;
    let mut annotations = Vec::new();
    for annotation in list_in(dict.as_ref(), "Annots")?.iter() {
        let lead = leads.lead_of(&annotation.dict()?.unwrap_or_default())?;
        annotations.push(if lead.is_numbered() {
            annotation_left(annotation, draft, &leads)?
        } else {
            annotation.clone()
        });
    }
    if annotations.is_empty() {
        return Ok(());
    }
    draft.edit(reference, &Dict::with([("Annots", list(annotations))]))
}

/// Takes from a page what leads to the rest of its file. Adds to `drawn` what lies on the page, such as fields.
fn cut_out(page: &Page, draft: &Draft, leads: &Leads, drawn: &mut HashSet<Key>) -> Done {
    let dict = draft.value_of(&page.reference)?.dict()?.unwrap_or_default();
    let mut annotations = Vec::new();
    for annotation in list_in(Some(&dict), "Annots")?.iter() {
        let left = annotation_left(annotation, draft, leads)?;
        if let Value::Ref(own) = &left {
            drawn.insert(own.key());
        }
        if !left.is_null() {
            annotations.push(left);
        }
    }
    let annotations = if annotations.is_empty() {
        Value::Null
    } else {
        list(annotations)
    };
    // The last two belong to articles and to the structure of the document, which only a whole one has.
    let mut changes = Dict::with([
        ("Annots", annotations),
        ("B", Value::Null),
        ("StructParents", Value::Null),
    ]);
    let resources = dict.value("Resources");
    let lists = resources.dict()?.unwrap_or_default();
    // Only a list that stands by itself can be the one of other pages as well.
    let is_shared = resources.as_ref().is_some() || lists.iter().any(|(_, list)| list.as_ref().is_some());
    if is_shared || page.inherited.has("Resources") {
        changes.set("Resources", Value::Dict(resources_used(&dict)?));
    }
    draft.edit(&page.reference, &changes)
}

/// A link or something else that lies on a page. A link whose page is gone goes, too, and any other one says it by itself.
fn annotation_left(annotation: &Value, draft: &Draft, leads: &Leads) -> Done<Value> {
    let Some(dict) = annotation.dict()? else {
        return Ok(Value::Null);
    };
    let target = match leads.lead_of(&dict)? {
        Lead::Outside => return Ok(annotation.clone()),
        Lead::To(to) if draft.place_of(&to.page).is_some() => Some(to.written()),
        Lead::To(_) | Lead::Nowhere => None,
    };
    if target.is_none() && is_named(Some(&dict), "Subtype", "Link")? {
        return Ok(Value::Null);
    }
    let change = if dict.has("Dest") {
        Dict::with([("Dest", target.unwrap_or_default())])
    } else {
        // Beside the page, `SD` can name a place in the structure of the document, which would bring all of that along.
        let action = dict_in(Some(&dict), "A")?.unwrap_or_default();
        let action = target.map(|target| action.and(&Dict::with([("D", target), ("SD", Value::Null)])));
        Dict::with([("A", action.map_or(Value::Null, Value::Dict))])
    };
    let Value::Ref(own) = annotation else {
        return Ok(Value::Dict(dict.and(&change)));
    };
    draft.edit(own, &change)?;
    Ok(annotation.clone())
}
