//! Finds files with the same content: first by their size, and then part by part, by the hashes of these.

use super::batch::{Unread, groups_by};
use super::files::{Below, File};
use glint_num::{nearest_f64, saturating_u64};
use glint_plugin::fault::Done;
use std::cell::RefCell;

/// The most files that are compared. Each takes a few hundred bytes of the memory that a plugin has.
pub const MOST_FILES: usize = 750_000;

/// How much of both ends is compared first. Files that only have the same size nearly always differ there.
const END: u64 = 64 << 10;

/// How much is compared at once after that. Where files differ, they aren't read any further.
const PART: u64 = 16 << 20;

/// After how many files it is said how many there are.
pub const OFTEN: usize = 500;

/// What is told while files are compared.
#[derive(Debug, Clone)]
pub enum Far {
    /// How many files there are so far.
    Files {
        /// So many.
        files: usize,
        /// How many bytes of them are to be read, once these are all.
        to_read: f64,
    },
    /// Some more of them is done with.
    Read {
        /// So many bytes.
        read: f64,
        /// One of the files.
        of: File,
    },
}

/// What a search for copies comes to, one after another.
#[derive(Debug, Clone)]
pub enum Step {
    /// How far it is.
    Far(Far),
    /// Files that all have the same content.
    Copies(Vec<File>),
}

/// Files of one size, of which each could be a copy of the others.
struct OfOneSize {
    /// Which of all files the first of them was.
    first: usize,
    waste: f64,
    files: Vec<File>,
}

/// Finds the copies among `files`, those first that waste the most, and `tells` of each step.
pub async fn copies_among(mut files: Below<'_>, unread: &RefCell<Unread>, tells: &dyn Fn(Step) -> Done) -> Done {
    let mut all: Vec<(usize, File)> = Vec::new();
    while let Some(file) = files.next().await? {
        all.push((all.len(), file));
        if all.len() == MOST_FILES {
            break;
        }
        if all.len().is_multiple_of(OFTEN) {
            let far = Far::Files {
                files: all.len(),
                to_read: 0.0,
            };
            tells(Step::Far(far))?;
        }
    }
    drop(files);
    let count = all.len();
    let groups = by_size(all);
    let to_read = groups.iter().map(|group| bytes_of(&group.files)).sum();
    tells(Step::Far(Far::Files { files: count, to_read }))?;

    for group in groups {
        let tells_far = async |far| tells(Step::Far(far));
        for same in compared(&group.files, unread, &tells_far).await? {
            let copies = each_once(&same, unread).await?;
            if copies.len() > 1 {
                tells(Step::Copies(copies))?;
            }
        }
    }
    Ok(())
}

/// Those of the files that aren't the only one of their size, in groups of one size each: those first that waste the most.
fn by_size(mut all: Vec<(usize, File)>) -> Vec<OfOneSize> {
    // Those of one size stay in their order.
    all.sort_by(|(_, one), (_, other)| one.size.total_cmp(&other.size));
    let same = all.chunk_by(|(_, one), (_, other)| one.size.total_cmp(&other.size).is_eq());
    let several = same.filter(|group| group.len() > 1).map(|group| {
        let files: Vec<File> = group.iter().map(|(_, file)| file.clone()).collect();
        OfOneSize {
            first: group.first().map_or(0, |(number, _)| *number),
            waste: waste(&files),
            files,
        }
    });
    let mut groups: Vec<OfOneSize> = several.collect();
    groups.sort_by(|one, other| other.waste.total_cmp(&one.waste).then(one.first.cmp(&other.first)));
    groups
}

/// The files without those that are another one of them: by a second name, or reached in another way, as over a drive that
/// stands for a folder. Such a file would be taken for its own copy, and lost with that.
pub async fn each_once(files: &[File], unread: &RefCell<Unread>) -> Done<Vec<File>> {
    let each = groups_by(files, unread, |file| async move { Ok(file.identity().await?.id) }).await?;
    Ok(each.into_iter().filter_map(|same| same.into_iter().next()).collect())
}

/// Compares `files` of one size, `tells` how far that is, and gives the groups in which all have the same content.
pub async fn compared(
    files: &[File],
    unread: &RefCell<Unread>,
    tells: &impl AsyncFn(Far) -> Done,
) -> Done<Vec<Vec<File>>> {
    let Some(of) = files.first() else {
        return Ok(Vec::new());
    };
    let mut left = bytes_of(files);
    let mut groups = vec![files.to_vec()];
    for (at, length) in parts_of(saturating_u64(of.size)) {
        let mut split = Vec::new();
        for group in &groups {
            split.extend(groups_by(group, unread, |file| async move { file.hash(at, Some(length)).await }).await?);
            let read = nearest_f64(group.len()) * nearest_f64(length);
            left -= read;
            tells(Far::Read { read, of: of.clone() }).await?;
        }
        split.retain(|same| same.len() > 1);
        groups = split;
        if groups.is_empty() {
            break;
        }
    }
    if left > 0.0 {
        tells(Far::Read {
            read: left,
            of: of.clone(),
        })
        .await?;
    }
    Ok(groups)
}

/// How many bytes too many there are when these files are all the same.
#[must_use]
pub fn waste(files: &[File]) -> f64 {
    bytes_of(files.get(1..).unwrap_or_default())
}

/// How many bytes the files have.
#[must_use]
pub fn bytes_of<'a>(files: impl IntoIterator<Item = &'a File>) -> f64 {
    files.into_iter().map(|file| file.size).sum()
}

/// The parts of files with this `size` in the order in which they are compared, each with where it begins and how long it is:
/// both ends, and then what is between.
fn parts_of(size: u64) -> impl Iterator<Item = (u64, u64)> {
    let (ends, mut at, end) = if size <= 2 * END {
        (vec![(0, size)], 0, 0)
    } else {
        (vec![(0, END), (size - END, END)], END, size - END)
    };
    let between = std::iter::from_fn(move || {
        let part = (at, PART.min(end.checked_sub(at)?));
        at += PART;
        (part.1 > 0).then_some(part)
    });
    ends.into_iter().chain(between)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_file_are_all_of_it_and_none_is_there_twice() {
        for size in [
            0,
            1,
            2 * END,
            2 * END + 1,
            2 * END + PART,
            2 * END + PART + 1,
            5 * PART + 7,
        ] {
            let mut parts: Vec<(u64, u64)> = parts_of(size).collect();
            if size > 2 * END {
                assert_eq!(parts.get(..2), Some(&[(0, END), (size - END, END)][..]));
            }
            parts.sort_unstable();
            let mut at = 0;
            for (begins, length) in parts {
                assert_eq!(begins, at, "{size}");
                assert!(length <= PART && (length > 0 || size == 0), "{size}");
                at += length;
            }
            assert_eq!(at, size);
        }
    }
}
