//! Takes entries out of directories while everything else stays where it is.

use super::bytes::{number_at, number_bytes};
use super::directories::{Block, Directory, Entry, HEAD};
use super::edit::{Edit, blank};
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;

/// Zeros in place of a directory and of all that it says. Nothing may lead there any more.
#[must_use]
pub fn erased(directory: Option<&Directory>) -> Vec<Edit> {
    let Some(directory) = directory else { return Vec::new() };
    let own = blank(directory.block.source.start + directory.at, directory.length);
    let values = directory.entries.values().filter_map(|entry| value(directory, entry));
    std::iter::once(own).chain(values).collect()
}

/// Takes the entries out of a directory for which `is_out` is true, and zeros what they said. The others move up.
pub fn without(directory: &Directory, is_out: impl Fn(u16) -> bool) -> Done<Vec<Edit>> {
    const ROW: usize = 12;
    let Directory {
        block,
        at,
        length,
        entries,
        next,
    } = directory;
    let Block { source, is_little, .. } = block;
    let out = entries.iter().filter(|(tag, _)| is_out(**tag));
    let values: Vec<Edit> = out.clone().filter_map(|(_, entry)| value(directory, entry)).collect();
    if out.count() == 0 {
        return Ok(Vec::new());
    }
    let table = source.read(*at, *length)?;
    let mut rows = vec![0; 2];
    let mut count = 0;
    for row in table.get(2..).unwrap_or_default().as_chunks::<ROW>().0 {
        let tag = u16::try_from(number_at(row, 0, 2, *is_little)).unwrap_or(0);
        if !is_out(tag) {
            rows.extend(row);
            count += 1;
        }
    }
    rows.splice(..2, number_bytes(count, 2, *is_little));
    // Behind the last entry stands where the next directory is. Now there is room for that before the end of this one. What is
    // behind it stays, as that can be a value.
    rows.extend(number_bytes(*next, 4, *is_little));
    rows.resize(usize_from_u64(*length), 0);
    let mut edits = vec![Edit::new(source.start + at, *length, rows)];
    edits.extend(values);
    Ok(edits)
}

/// Zeros in place of a value. One of up to four bytes stands in the directory itself. A longer one that is said to be there, or
/// where all of it begins, isn't one: with zeros in these places, everything else would be lost, too.
fn value(directory: &Directory, entry: &Entry) -> Option<Edit> {
    let (start, end) = (directory.at, directory.at + directory.length);
    let is_apart = entry.at >= HEAD && (entry.at + entry.length <= start || entry.at >= end);
    is_apart.then(|| blank(directory.block.source.start + entry.at, entry.length))
}
