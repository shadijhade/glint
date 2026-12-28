//! What Glint finds out about the items a menu or the dock is about. Pure: no window, no disk, no clock.
//!
//! - [`clip`]: what is on the clipboard ([`Clip`], [`ClipboardMode`]).
//! - [`probed`]: what the engine finds out, a part at a time ([`Probed`], [`Part`], [`Want`]).
//! - [`want`]: what is worth finding out about an item ([`want_for`]).
//! - [`hash`]: a checksum copied from a download page, and whether a file matches it ([`copied_hash`]).
//! - [`path`]: a path copied as text ([`copied_path`]).

mod bits;
pub mod clip;
pub mod hash;
pub mod path;
pub mod probed;
pub mod want;

pub use clip::{Clip, ClipboardMode};
pub use hash::{Algo, CopiedHash, HASH_CAP, Sums, SumsWant, Verdict, copied_hash, verdict};
pub use path::{below_this_pc, copied_path, this_pc_name};
pub use probed::{Inside, Kind, Media, Origin, Part, Probed, Signer, Text, Want};
pub use want::want_for;
