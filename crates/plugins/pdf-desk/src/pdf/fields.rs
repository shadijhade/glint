//! The fields of a form. They hang on a tree of their own, beside the pages that they are drawn on.

use super::draft::Draft;
use super::file::{Pdf, once};
use super::text::{text_bytes, text_of};
use super::value::{Dict, Keys, Ref, Value, dict_in, is_named, list, list_in, text, text_in, value_in};
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// Fields in which somebody signed a file.
pub type Signed = Arc<Vec<Ref>>;

/// What a form says of how its fields look. It counts for those that say nothing of it themselves.
const LOOKS: [&[u8]; 2] = [b"DA", b"Q"];

/// How many fields can hang on one another. No form has more than a few.
const MOST_DEPTH: usize = 500;

/// The fields in which somebody signed the file.
pub fn signed_fields(pdf: &Pdf) -> Done<Signed> {
    once(&pdf.known.signed, || {
        let mut signed = Vec::new();
        for (field, dict) in fields_below(fields_above(pdf)?)? {
            // The kind of a field can stand in the one above it. But of all values only a signature is a dictionary.
            let is_signature = is_named(Some(&dict), "FT", "Sig")? || dict_in(Some(&dict), "V")?.is_some();
            let is_signed = dict.get("V").is_some_and(|value| !is_nothing(value));
            if is_signature && is_signed {
                signed.push(field);
            }
        }
        Ok(Arc::new(signed))
    })
}

/// Whether a value says nothing: it isn't there, is `false`, or 0.
const fn is_nothing(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Number(number) => *number == 0.0,
        _ => false,
    }
}

/// The form of several files together, with the fields that are still drawn on a page. There can be none left.
pub fn joined_form(pdfs: &[Arc<Pdf>], draft: &Draft, drawn: &Keys) -> Done<Option<Dict>> {
    let (mut form, mut fonts) = (Dict::default(), Dict::default());
    let (mut fields, mut order, mut names) = (Vec::new(), Vec::new(), HashSet::new());
    for pdf in pdfs {
        let own = dict_in(Some(pdf.catalog()), "AcroForm")?;
        let mut seen = HashSet::new();
        let left = fields_left(&fields_above(pdf)?, draft, drawn, &mut seen, 0)?;
        if left.is_empty() {
            continue;
        }
        for field in &left {
            name_apart(field, draft, &mut names)?;
        }
        for field in list_in(own.as_ref(), "CO")?.iter() {
            if field.as_ref().is_some_and(|field| draft.place_of(field).is_some()) {
                order.push(field.clone());
            }
        }
        let looks = own
            .as_ref()
            .map(|own| own.only(|key| LOOKS.contains(&key)))
            .unwrap_or_default();
        if pdfs.len() > 1 {
            // Beside those of other files, fields have to say it themselves.
            for field in &left {
                let own = draft.value_of(field)?.dict()?.unwrap_or_default();
                draft.set(field, Value::Dict(looks.and(&own)));
            }
        } else {
            form = form.and(&looks);
        }
        // One file with fields that the reader has to draw is enough.
        if matches!(value_in(own.as_ref(), "NeedAppearances")?, Value::Bool(true)) {
            form.set("NeedAppearances", Value::Bool(true));
        }
        add_resources(&mut fonts, dict_in(own.as_ref(), "DR")?)?;
        fields.extend(left.into_iter().map(Value::Ref));
    }
    if fields.is_empty() {
        return Ok(None);
    }
    Ok(Some(form.and(&Dict::with([
        ("Fields", list(fields)),
        ("CO", if order.is_empty() { Value::Null } else { list(order) }),
        ("DR", Value::Dict(fonts)),
    ]))))
}

/// The fields that have no other above them.
fn fields_above(pdf: &Pdf) -> Done<Vec<Ref>> {
    refs_in(dict_in(Some(pdf.catalog()), "AcroForm")?.as_ref(), "Fields")
}

/// The references in a list.
fn refs_in(dict: Option<&Dict>, key: &str) -> Done<Vec<Ref>> {
    let all = list_in(dict, key)?;
    Ok(all.iter().filter_map(Value::as_ref).cloned().collect())
}

/// All fields from these on down, and the places where they are drawn, which hang on the same tree.
fn fields_below(above: Vec<Ref>) -> Done<Vec<(Ref, Dict)>> {
    let (mut fields, mut seen) = (Vec::new(), HashSet::new());
    let mut open = vec![above.into_iter()];
    while let Some(kids) = open.last_mut() {
        let Some(field) = kids.next() else {
            open.pop();
            continue;
        };
        if seen.contains(&field.key()) {
            continue;
        }
        let Some(dict) = Value::Ref(field.clone()).dict()? else {
            continue;
        };
        seen.insert(field.key());
        open.push(refs_in(Some(&dict), "Kids")?.into_iter());
        fields.push((field, dict));
    }
    Ok(fields)
}

/// Those of the `fields` that are drawn somewhere, or have one below them that is. The others are taken out of the document.
fn fields_left(fields: &[Ref], draft: &Draft, drawn: &Keys, seen: &mut Keys, depth: usize) -> Done<Vec<Ref>> {
    let mut left = Vec::new();
    for field in fields {
        if !seen.insert(field.key()) {
            continue;
        }
        let dict = Value::Ref(field.clone()).dict()?;
        let below = if depth < MOST_DEPTH {
            refs_in(dict.as_ref(), "Kids")?
        } else {
            Vec::new()
        };
        let kids = fields_left(&below, draft, drawn, seen, depth + 1)?;
        if kids.is_empty() && !drawn.contains(&field.key()) {
            draft.set(field, Value::Null);
            continue;
        }
        left.push(field.clone());
        if kids.len() < below.len() && !kids.is_empty() {
            let kids = list(kids.into_iter().map(Value::Ref).collect());
            draft.edit(field, &Dict::with([("Kids", kids)]))?;
        }
    }
    Ok(left)
}

/// Gives a field another name if one of another file has the same. They would be one field otherwise, with one value.
fn name_apart(field: &Ref, draft: &Draft, names: &mut HashSet<String>) -> Done {
    let dict = Value::Ref(field.clone()).dict()?;
    let name = text_of(&text_in(dict.as_ref(), "T")?.unwrap_or_default());
    if name.is_empty() {
        return Ok(());
    }
    let (mut apart, mut number) = (name.clone(), 2);
    while names.contains(&apart) {
        apart = format!("{name} ({number})");
        number += 1;
    }
    if apart != name {
        draft.edit(field, &Dict::with([("T", text(text_bytes(&apart)))]))?;
    }
    names.insert(apart);
    Ok(())
}

/// Adds the fonts and the like that a form has for its fields. Of two with the same name the first counts.
fn add_resources(all: &mut Dict, own: Option<Dict>) -> Done {
    for (kind, value) in own.unwrap_or_default().iter() {
        let more = value.resolved()?;
        let both = match (all.get_by(kind), more) {
            (Some(Value::Dict(has)), Value::Dict(more)) => Value::Dict(more.and(has)),
            (None | Some(Value::Null), more) => more,
            _ => continue,
        };
        all.set_by(Arc::clone(kind), both);
    }
    Ok(())
}
