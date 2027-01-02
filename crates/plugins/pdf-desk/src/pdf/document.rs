//! A document to be written: pages of one or more files in any order, with what belongs to them.

use super::draft::Draft;
use super::fields::signed_fields;
use super::file::Pdf;
use super::filters::unpacked;
use super::labels::{Label, label_at, label_tree, labels_of};
use super::outline::{add_bookmarks, are_numbered, bookmarks_of};
use super::pages::{Placed, dict_of_page};
use super::parts::{catalog_of_parts, pin_links};
use super::stream::Stream;
use super::text::xml_of;
use super::value::{Dict, Ref, Value, dict_in, list, list_in, name, number_in, stream_in};
use super::xmp::without_claims;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// All pages of a file as they are.
#[must_use]
pub fn all_of(pdf: &Arc<Pdf>) -> Vec<Placed> {
    let each = pdf.pages().iter().map(|page| Placed {
        pdf: Arc::clone(pdf),
        page: Arc::clone(page),
        turn: 0,
    });
    each.collect()
}

/// A document with these pages in this order. Each can be there once.
pub fn document_of(placed: &[Placed]) -> Done<Draft> {
    let mut pdfs: Vec<Arc<Pdf>> = Vec::new();
    for one in placed {
        if !pdfs.iter().any(|pdf| Arc::ptr_eq(pdf, &one.pdf)) {
            pdfs.push(Arc::clone(&one.pdf));
        }
    }
    let mut draft = Draft::new(pdfs.clone())?;
    let pages = place_pages(placed, &pdfs, &draft)?;
    for signed in &pdfs {
        for field in signed_fields(signed)?.iter() {
            draft.edit(field, &Dict::with([("V", Value::Null)]))?;
        }
    }
    let only = if let [pdf] = &*pdfs { Some(pdf) } else { None };
    let whole = only.filter(|pdf| placed.len() == pdf.pages().len());
    let catalog = match whole {
        Some(pdf) => catalog_of(pdf, placed, &draft)?,
        None => catalog_of_parts(placed, &draft)?,
    };
    let labels = labels_left(placed)?;
    let mut root = Dict::with([
        ("Type", name("Catalog")),
        ("Pages", Value::Ref(pages)),
        (
            "PageLabels",
            labels.map_or(Value::Null, |labels| Value::Dict(label_tree(&labels))),
        ),
    ]);
    if let Some(pdf) = only {
        root.set("Metadata", metadata_of(pdf, &draft)?);
        let info = pdf.trailer().value("Info");
        let info = if info.is_null() || info.as_ref().is_some() {
            info
        } else {
            draft.added(info)
        };
        draft.trailer.set("Info", info);
    }
    if let Some(pdf) = whole
        && let Some(Value::Text(id)) = list_in(Some(&pdf.trailer()), "ID")?.first()
    {
        draft.id = Arc::clone(id);
    }
    let root = draft.added(Value::Dict(catalog.and(&root)));
    draft.trailer.set("Root", root);
    Ok(draft)
}

/// Puts the pages on a new tree, and takes all others of their files out.
fn place_pages(placed: &[Placed], pdfs: &[Arc<Pdf>], draft: &Draft) -> Done<Ref> {
    for pdf in pdfs {
        for page in pdf.pages() {
            draft.set(&page.reference, Value::Null);
        }
        for number in &pdf.opened().branches {
            draft.set(&pdf.reference(*number), Value::Null);
        }
    }
    // What each page needs, for one that lacks it. Only a broken file has a page without a size. It gets a sheet of Letter.
    let sheet = [0.0, 0.0, 612.0, 792.0].map(Value::Number);
    let needed = Dict::with([
        ("MediaBox", list(sheet.to_vec())),
        ("Resources", Value::Dict(Dict::default())),
    ]);
    let tree = draft.add(Value::Null);
    for one in placed {
        let dict = dict_of_page(&one.page)?;
        let turned = number_in(Some(&dict), "Rotate")?.unwrap_or(0.0) + f64::from(one.turn);
        let place = Dict::with([
            ("Type", name("Page")),
            ("Parent", Value::Ref(tree.clone())),
            ("Rotate", Value::Number(((turned % 360.0) + 360.0) % 360.0)),
        ]);
        draft.set(&one.page.reference, Value::Dict(needed.and(&dict).and(&place)));
    }
    let kids: Vec<Value> = placed
        .iter()
        .map(|one| Value::Ref(one.page.reference.clone()))
        .collect();
    let count = Value::Number(nearest_f64(kids.len()));
    let pages = Dict::with([("Type", name("Pages")), ("Kids", list(kids)), ("Count", count)]);
    draft.set(&tree, Value::Dict(pages));
    Ok(tree)
}

/// The catalog of a whole file. It keeps all that it has but the proof of its signatures.
fn catalog_of(pdf: &Pdf, placed: &[Placed], draft: &Draft) -> Done<Dict> {
    let form = dict_in(Some(pdf.catalog()), "AcroForm")?;
    let is_arranged = placed
        .iter()
        .enumerate()
        .any(|(at, one)| one.turn != 0 || one.page.number != at + 1);
    let mut left = Dict::with([("Perms", Value::Null), ("DSS", Value::Null)]);
    if let Some(form) = form {
        let mut form = form.and(&Dict::with([("SigFlags", Value::Null)]));
        if is_arranged {
            // Such a template says itself which page comes when, and a reader that knows it would go by that.
            form.set("XFA", Value::Null);
        }
        left.set("AcroForm", draft.added(Value::Dict(form)));
    }
    if is_arranged {
        for one in placed {
            pin_links(one, draft)?;
        }
        let bookmarks = bookmarks_of(pdf)?;
        if are_numbered(&bookmarks) {
            left.set("Outlines", Value::Ref(add_bookmarks(draft, &bookmarks)));
        }
    }
    Ok(pdf.catalog().and(&left))
}

/// What the pages are called, if one of the files says something of it. The others count by their new place then.
fn labels_left(placed: &[Placed]) -> Done<Option<Vec<Label>>> {
    let (mut labels, mut is_named) = (Vec::new(), false);
    for (at, one) in placed.iter().enumerate() {
        let own = labels_of(&one.pdf)?;
        is_named |= own.is_some();
        let own = own.and_then(|own| own.get(one.page.number - 1).cloned());
        labels.push(own.unwrap_or_else(|| label_at(nearest_f64(at + 1))));
    }
    Ok(is_named.then_some(labels))
}

/// What a file says of itself in XMP. It can't claim any more to follow a standard, as nobody has checked the new file.
fn metadata_of(pdf: &Pdf, draft: &Draft) -> Done<Value> {
    let stream = stream_in(Some(pdf.catalog()), "Metadata")?;
    let bytes = stream.map_or(Ok(None), |stream| unpacked(&stream))?;
    Ok(bytes.map_or(Value::Null, |bytes| {
        let dict = Dict::with([("Type", name("Metadata")), ("Subtype", name("XML"))]);
        let xml = without_claims(&xml_of(&bytes));
        draft.added(Value::Stream(Stream::of(dict, xml.into_bytes())))
    }))
}
