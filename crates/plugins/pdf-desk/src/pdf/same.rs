//! Finds what is in a document more than once, such as a picture that each page has for itself.

use super::draft::Draft;
use super::stream::Stream;
use super::value::{Dict, Key, Ref, RefMap, Value};
use super::walk::each_of;
use super::write::serialize;
use glint_plugin::fault::Done;
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;

/// The hash of the bytes of a stream.
type Hash = [u8; 32];

/// Has only one written of several streams or lists that are the same.
pub fn merge_same(draft: &Draft) -> Done {
    let mut hashes = RefMap::new();
    // Two pictures only say the same once what they lead to is one, such as what their colors mean.
    while merges_some(draft, &mut hashes)? {}
    Ok(())
}

fn hash_of(reference: &Ref, stream: &Stream, hashes: &mut RefMap<Hash>) -> Done<Hash> {
    if let Some(known) = hashes.get(&reference.key()) {
        return Ok(*known);
    }
    let mut all = Sha256::new();
    stream.parts(&mut |part| {
        all.update(part);
        Ok(())
    })?;
    let hash = all.finalize().into();
    hashes.insert(reference.key(), hash);
    Ok(hash)
}

fn merges_some(draft: &Draft, hashes: &mut RefMap<Hash>) -> Done<bool> {
    let (mut candidates, mut sizes) = (Vec::new(), HashMap::<u64, usize>::new());
    each_of(draft, |reference, value| {
        // Of other objects there can be two that are meant to be two, such as fields and layers. So can empty lists, which
        // somebody may add to later, as with notes to a page.
        match value {
            Value::Stream(stream) => *sizes.entry(stream.size()?).or_default() += 1,
            Value::List(list) if !list.is_empty() => {}
            _ => return Ok(()),
        }
        candidates.push((reference.clone(), value.clone()));
        Ok(())
    })?;
    // Each object gets a number, so that the values that lead to it can be compared as texts.
    let mut numbers: HashMap<Key, u64> = HashMap::new();
    let mut number_of = |reference: &Ref| {
        let place = draft.place_of(reference)?;
        let next = numbers.len() as u64 + 1;
        Some(*numbers.entry(place.key()).or_insert(next))
    };
    let (mut kept, mut is_merged) = (HashMap::<Vec<u8>, Ref>::new(), false);
    for (reference, value) in candidates {
        let mut text = Vec::new();
        if let Value::Stream(stream) = &value {
            // The bytes of a stream are only looked at when there is another one with so many.
            if sizes.get(&stream.size()?) == Some(&1) {
                continue;
            }
            let dict = stream.dict.and(&Dict::with([("Length", Value::Null)]));
            serialize(&Value::Dict(dict), &mut number_of, &mut text)?;
            text.push(b' ');
            text.extend(hash_of(&reference, stream, hashes)?);
        } else {
            serialize(&value, &mut number_of, &mut text)?;
        }
        match kept.get(&text) {
            Some(same) => {
                draft.set(&reference, Value::Ref(same.clone()));
                is_merged = true;
            }
            None => {
                kept.insert(text, reference);
            }
        }
    }
    Ok(is_merged)
}
