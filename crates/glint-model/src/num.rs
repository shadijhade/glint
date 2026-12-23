//! Number conversions that `From` can't make: glint-num's, which the window's crates reach through this crate.

pub use glint_num::{
    Nearest, nearest_f32, nearest_f64, saturating_i16, saturating_i32, saturating_i64, saturating_u8, saturating_u16,
    saturating_u32, saturating_u64, saturating_usize, size_u32, usize_from_u64,
};
