//! What Windows' structs need filled in: their sizes.

/// The size of `T`, for the size field Windows reads first in many structs.
pub(crate) fn size_u32<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize, "a Windows structure size is a u32") };
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}
