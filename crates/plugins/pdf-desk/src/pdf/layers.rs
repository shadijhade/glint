//! The layers of a document, which readers can show and hide. A plan has them, and many a map.

use super::file::Pdf;
use super::value::{Dict, Key, Value, dict_in, is_named, list, list_in};
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// The lists that say how the layers are shown at first, and by whom they can be changed.
const LISTS: [&str; 5] = ["Order", "ON", "AS", "RBGroups", "Locked"];

/// The layers of all `pdfs`. There is nothing when none has any.
pub fn joined_layers(pdfs: &[Arc<Pdf>]) -> Done<Option<Dict>> {
    let (mut layers, mut hidden) = (Vec::new(), Vec::new());
    let mut lists = LISTS.map(|key| (key, Vec::new()));
    for pdf in pdfs {
        let about = dict_in(Some(pdf.catalog()), "OCProperties")?;
        let looks = dict_in(about.as_ref(), "D")?;
        let own = list_in(about.as_ref(), "OCGs")?;
        layers.extend(own.iter().cloned());
        for (key, list) in &mut lists {
            list.extend(list_in(looks.as_ref(), key)?.iter().cloned());
        }
        // Where all are hidden from the beginning, the file has only a list of those that are shown.
        if is_named(looks.as_ref(), "BaseState", "OFF")? {
            let shown: HashSet<Key> = list_in(looks.as_ref(), "ON")?
                .iter()
                .filter_map(|layer| Some(layer.as_ref()?.key()))
                .collect();
            let is_hidden = |layer: &&Value| !layer.as_ref().is_some_and(|layer| shown.contains(&layer.key()));
            hidden.extend(own.iter().filter(is_hidden).cloned());
        } else {
            hidden.extend(list_in(looks.as_ref(), "OFF")?.iter().cloned());
        }
    }
    if layers.is_empty() {
        return Ok(None);
    }
    let mut looks = Dict::default();
    for (key, values) in lists {
        looks.set(key, list(values));
    }
    looks.set("OFF", list(hidden));
    Ok(Some(Dict::with([("OCGs", list(layers)), ("D", Value::Dict(looks))])))
}
