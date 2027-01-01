//! What is said when a model is too large for the memory that Glint gives a plugin, and lists that find it out.

use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;

/// The most objects that are kept while a file is read. Each takes some hundred bytes of memory.
pub const MOST_OBJECTS: usize = 1_000_000;

/// How many things a long list has room for at first.
const FIRST: usize = 1 << 10;

/// Why something can't be read, though it isn't broken.
#[must_use]
pub fn too_large() -> Fault {
    Fault::said(say!("It is too large for the memory that a plugin has"))
}

/// Puts `value` at the end of a `list` that can become as long as the memory is large.
pub fn push<T>(list: &mut Vec<T>, value: T) -> Done {
    if list.len() == list.capacity() {
        make_room(list, 1)?;
    }
    list.push(value);
    Ok(())
}

/// The same with all that `values` has.
pub fn extend<T: Copy>(list: &mut Vec<T>, values: &[T]) -> Done {
    if list.capacity() - list.len() < values.len() {
        make_room(list, values.len())?;
    }
    list.extend_from_slice(values);
    Ok(())
}

/// Makes a `list` as long as this, with `value` in every place that is new.
pub fn resize<T: Clone>(list: &mut Vec<T>, length: usize, value: T) -> Done {
    if let Some(more) = length.checked_sub(list.capacity()).filter(|more| *more > 0) {
        make_room(list, more + list.capacity() - list.len())?;
    }
    list.resize(length, value);
    Ok(())
}

/// So many times `value`.
pub fn filled<T: Clone>(length: usize, value: T) -> Done<Vec<T>> {
    let mut list = Vec::new();
    list.try_reserve_exact(length).map_err(|_| too_large())?;
    list.resize(length, value);
    Ok(list)
}

/// Makes room for so many `more`, and for half of what there is, if there is memory for that.
#[cold]
fn make_room<T>(list: &mut Vec<T>, more: usize) -> Done {
    let much = more.max(list.len() / 2).max(FIRST);
    if list.try_reserve_exact(much).is_err() && list.try_reserve_exact(more).is_err() {
        return Err(too_large());
    }
    Ok(())
}
