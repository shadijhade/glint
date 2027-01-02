//! What draws a page: its content, and the fonts, pictures and the like that this calls by names.

use super::filters::unpacked;
use super::parse::plain_name;
use super::value::{Dict, Name, Value, is_named, value_in};
use crate::bytes::rest;
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// The content of a page, which can be cut into several streams between two words.
pub fn content_of(page: &Dict) -> Done<Vec<u8>> {
    let contents = value_in(Some(page), "Contents")?;
    let one = [contents.clone()];
    let all: &[Value] = match &contents {
        Value::List(all) => all,
        _ => &one,
    };
    let mut content = Vec::new();
    for value in all {
        if let Value::Stream(stream) = value.resolved()? {
            content.extend(unpacked(&stream)?.unwrap_or_default());
            content.push(b'\n');
        }
    }
    Ok(content)
}

/// What the plain colors of a page are exactly. Where a page has this, it counts without being called.
const UNCALLED: [&[u8]; 3] = [b"DefaultGray", b"DefaultRGB", b"DefaultCMYK"];

/// The resources of a page without those that it doesn't use. Many a program has one list of them for all pages, and with that a
/// single page would take the pictures of the whole document along.
pub fn resources_used(page: &Dict) -> Done<Dict> {
    let all = page.value("Resources").dict()?.unwrap_or_default();
    let needed = names_in(&content_of(page)?);
    let mut used = Dict::default();
    for (kind, value) in all.iter() {
        let things = value.dict()?.map(|things| {
            let is_needed = |name: &[u8]| UNCALLED.contains(&name) || needed.contains(name);
            Value::Dict(things.only(is_needed))
        });
        used.set_by(Arc::clone(kind), things.unwrap_or_else(|| value.clone()));
    }
    Ok(if needs_more(&used)? { all } else { used })
}

/// All names in a content. In the bytes of a picture there may be more that look like one, which does no harm.
fn names_in(content: &[u8]) -> HashSet<Name> {
    let names = memchr::memchr_iter(b'/', content).map(|at| {
        let behind = rest(content, at + 1);
        let is_in = |byte: &&u8| !super::parse::is_space(**byte) && !b"()<>[]{}/%".contains(byte);
        let length = behind.iter().take_while(is_in).count();
        plain_name(crate::bytes::part(behind, 0, length))
    });
    names.collect()
}

/// Whether something in `resources` draws with those of the page, as it has none of its own. Old files have such things.
fn needs_more(resources: &Dict) -> Done<bool> {
    for kind in ["XObject", "Font"] {
        let things = resources.value(kind).dict()?.unwrap_or_default();
        for (_, value) in things.iter() {
            let thing = value.dict()?;
            let draws = is_named(thing.as_ref(), "Subtype", "Form")? || is_named(thing.as_ref(), "Subtype", "Type3")?;
            if draws && !thing.is_some_and(|thing| thing.has("Resources")) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
