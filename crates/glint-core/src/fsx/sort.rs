//! Entries sorted as File Explorer sorts them, folders first and names in natural order.

use super::Entry;
use glint_model::natural::{head, natural_key_into};
use glint_model::paths::into_text;
#[cfg(test)]
use std::cmp::Ordering;

/// Folders first, then names in natural order ("file2" before "file10"), ignoring case like Explorer.
///
/// Every name's key goes into a buffer of its block of names, and the sort moves small records (the key's
/// first 32 bytes as four numbers, which settle nearly every comparison even among names that share a long
/// start, such as WinSxS's, and where the rest of it is), not whole entries. A big folder's keys are made
/// and sorted on several threads (WinSxS's names are full of hex digits, each run a step of the key).
/// Then each entry moves once, into its place.
///
/// # Panics
///
/// If a folder has 2^32 or more entries, or a block's keys pass 4 GB, which no folder does.
pub fn sort_entries(entries: &mut Vec<Entry>) {
    use rayon::prelude::*;
    struct Item {
        head: [u64; 4],
        block: u32,
        start: u32,
        end: u32,
        index: u32,
        dir: bool,
    }
    const BLOCK: usize = 4096;
    const BIG: usize = 20_000;
    let keyed = |block: usize, names: &[Entry]| -> (Vec<u8>, Vec<Item>) {
        let mut keys: Vec<u8> = Vec::with_capacity(names.iter().map(|e| e.name.len() + 4).sum());
        let mut items: Vec<Item> = Vec::with_capacity(names.len());
        for (i, e) in names.iter().enumerate() {
            let start = keys.len();
            // natural_key lowercases ASCII itself: only other names need a lowercase copy first. A name that isn't
            // valid Unicode sorts by its text.
            match e.name.to_str() {
                Some(name) if name.is_ascii() => natural_key_into(name, &mut keys),
                Some(name) => natural_key_into(&name.to_lowercase(), &mut keys),
                None => natural_key_into(&into_text(&e.name).to_lowercase(), &mut keys),
            }
            let key = &keys[start..];
            let index = u32::try_from(block * BLOCK + i).expect("a folder has fewer than 2^32 entries");
            items.push(Item {
                head: head(key),
                block: u32::try_from(block).expect("a folder has fewer than 2^32 entries"),
                start: u32::try_from(start).expect("a block's keys are far under 4 GB"),
                end: u32::try_from(keys.len()).expect("a block's keys are far under 4 GB"),
                index,
                dir: e.dir,
            });
        }
        (keys, items)
    };
    let blocks: Vec<(Vec<u8>, Vec<Item>)> = if entries.len() >= BIG {
        entries
            .par_chunks(BLOCK)
            .enumerate()
            .map(|(n, names)| keyed(n, names))
            .collect()
    } else {
        entries
            .chunks(BLOCK)
            .enumerate()
            .map(|(n, names)| keyed(n, names))
            .collect()
    };
    let mut items: Vec<Item> = Vec::with_capacity(entries.len());
    let mut keys: Vec<Vec<u8>> = Vec::with_capacity(blocks.len());
    for (block_keys, block_items) in blocks {
        keys.push(block_keys);
        items.extend(block_items);
    }
    {
        let key = |item: &Item| &keys[item.block as usize][item.start as usize..item.end as usize];
        let order = |a: &Item, b: &Item| {
            b.dir
                .cmp(&a.dir)
                .then(a.head.cmp(&b.head))
                .then_with(|| key(a).cmp(key(b)))
                .then_with(|| entries[a.index as usize].name.cmp(&entries[b.index as usize].name))
        };
        if items.len() >= BIG {
            items.par_sort_unstable_by(order);
        } else {
            items.sort_unstable_by(order);
        }
    }
    let mut slots: Vec<Option<Entry>> = entries.drain(..).map(Some).collect();
    entries.extend(items.iter().filter_map(|item| slots[item.index as usize].take()));
}

/// Compares strings with digit runs compared as numbers. Byte order elsewhere is code point order.
#[cfg(test)]
pub(super) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let (na, nb) = (trim_zeros(&a[si..i]), trim_zeros(&b[sj..j]));
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            if a[i] != b[j] {
                return a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

#[cfg(test)]
fn trim_zeros(digits: &[u8]) -> &[u8] {
    let start = digits.iter().position(|&d| d != b'0').unwrap_or(digits.len());
    &digits[start..]
}
