//! Unpacks what was packed with Brotli, as all of a WOFF2 is.

use brotli_decompressor::Decompressor;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::io::Read as _;

/// How much of it is looked at at once.
const PIECE: usize = 1 << 14;

/// The bytes that `packed` is, which are `most` at the most: a small file can hold more than there is memory for.
///
/// # Errors
///
/// With words for the person, when it is broken or too much.
pub(super) fn unpack_brotli(packed: &[u8], most: usize) -> Done<Vec<u8>> {
    let mut bytes = Vec::new();
    let one_more = most as u64 + 1;
    let read = Decompressor::new(packed, PIECE).take(one_more).read_to_end(&mut bytes);
    match read {
        Ok(_) if bytes.len() <= most => Ok(bytes),
        Ok(_) => Err(Fault::said(say!("The compressed font is larger than allowed"))),
        Err(_) => Err(Fault::said(say!("Could not unpack the WOFF2 font data"))),
    }
}
