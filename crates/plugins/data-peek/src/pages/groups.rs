//! Reads wide tables some columns after the others, so that not all of them need memory at the same time.

use crate::data::memory::is_shortage;
use glint_plugin::fault::Done;
use std::ops::Range;

/// How many columns are read at once, if the others can be read later.
const TOGETHER: usize = 16;

/// Calls `read` with the numbers of the first columns of a table, some after the others if the file has each column by
/// itself. If the memory is too short for so many, `read` is called for fewer of them, beginning with the same one.
pub fn in_groups(is_by_columns: bool, count: usize, mut read: impl FnMut(Range<usize>) -> Done) -> Done {
    let mut from = 0;
    let mut size = if is_by_columns { TOGETHER } else { count };
    loop {
        let columns = from..count.min(from + size);
        match read(columns.clone()) {
            Ok(()) => from = columns.end,
            Err(fault) if is_by_columns && columns.len() > 1 && is_shortage(&fault) => size = columns.len().div_ceil(2),
            Err(fault) => return Err(fault),
        }
        if from >= count {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::memory::shortage;
    use glint_plugin::fault::Fault;

    /// The groups of columns that are read, where the memory is too short for more than `most` at once.
    fn read(is_by_columns: bool, count: usize, most: usize) -> (Vec<(usize, usize)>, Done) {
        let mut groups = Vec::new();
        let end = in_groups(is_by_columns, count, |columns| {
            groups.push((columns.start, columns.end));
            if columns.len() > most { Err(shortage()) } else { Ok(()) }
        });
        (groups, end)
    }

    #[test]
    fn columns_that_stand_by_themselves_are_read_some_after_the_others() {
        assert_eq!(read(true, 40, 99), (vec![(0, 16), (16, 32), (32, 40)], Ok(())));
        assert_eq!(read(false, 40, 99), (vec![(0, 40)], Ok(())));
        assert_eq!(read(true, 0, 99), (vec![(0, 0)], Ok(())));
    }

    #[test]
    fn fewer_are_read_at_once_where_the_memory_is_short() {
        assert_eq!(
            read(true, 12, 5),
            (vec![(0, 12), (0, 6), (0, 3), (3, 6), (6, 9), (9, 12)], Ok(()))
        );
        // Without room for one of them there is none for any.
        assert_eq!(read(true, 3, 0), (vec![(0, 3), (0, 2), (0, 1)], Err(shortage())));
        assert_eq!(read(false, 3, 2), (vec![(0, 3)], Err(shortage())));
        assert_eq!(in_groups(true, 3, |_| Err(Fault::Stopped)), Err(Fault::Stopped));
    }
}
