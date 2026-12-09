//! What Windows' structs need filled in: their sizes.

/// The size of `T`, for the size field Windows reads first in many structs. `glint_query::num::size_u32` is the
/// same for the index and the window: glint-win depends on no other Glint crate, and the index has no glint-win.
pub(crate) fn size_u32<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize, "a Windows structure size is a u32") };
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}
