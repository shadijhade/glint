//! The files that are attached to a document.

use super::file::Pdf;
use super::trees::entries_of;
use super::value::{Dict, Value, dict_in, list, text};
use glint_plugin::fault::Done;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The attachments of all `pdfs`, by the names that they have in their lists. There is nothing when none has any.
pub fn joined_attachments(pdfs: &[Arc<Pdf>]) -> Done<Option<Dict>> {
    // Readers look for a name by halves, so the list has to be in order.
    let mut files: BTreeMap<Vec<u8>, Value> = BTreeMap::new();
    for pdf in pdfs {
        let names = dict_in(Some(pdf.catalog()), "Names")?;
        let tree = names.as_ref().and_then(|names| names.get("EmbeddedFiles"));
        for (key, value) in entries_of(tree, "Names")? {
            let Value::Text(key) = key else { continue };
            // What the person sees is another name, which stands with the file itself.
            let mut name = key.to_vec();
            while files.contains_key(&name) {
                name.push(b'+');
            }
            files.insert(name, value);
        }
    }
    if files.is_empty() {
        return Ok(None);
    }
    let names = files.into_iter().flat_map(|(name, value)| [text(name), value]);
    Ok(Some(Dict::with([("Names", list(names.collect()))])))
}
