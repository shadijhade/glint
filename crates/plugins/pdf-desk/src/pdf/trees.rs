//! Trees of names and of numbers: long lists of keys with their values, cut up so that a reader needs only a part of them.

use super::value::{Value, list_in};
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// The keys and values of a tree, in the order in which they stand there. `leaves` is what its lists are called: `Names` or
/// `Nums`.
pub fn entries_of(tree: Option<&Value>, leaves: &str) -> Done<Vec<(Value, Value)>> {
    let (mut entries, mut seen) = (Vec::new(), HashSet::new());
    let mut open = vec![(Arc::new(tree.cloned().into_iter().collect::<Vec<Value>>()), 0)];
    while let Some((kids, next)) = open.last_mut() {
        let Some(node) = kids.get(*next).cloned() else {
            open.pop();
            continue;
        };
        *next += 1;
        if let Value::Ref(own) = &node
            && !seen.insert(own.key())
        {
            continue;
        }
        let Some(dict) = node.dict()? else { continue };
        for pair in list_in(Some(&dict), leaves)?.as_chunks::<2>().0 {
            let [key, value] = pair;
            entries.push((key.resolved()?, value.clone()));
        }
        open.push((list_in(Some(&dict), "Kids")?, 0));
    }
    Ok(entries)
}
