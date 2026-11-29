//! What Glint knows about the thing a menu or the dock is about, and what it would do next with it.
//! Pure: no window, no disk, no clock.
//!
//! - [`shape`]: what a selection is, in one word ([`Shape`]), and what is worth finding out about an item
//!   ([`want_for`]).
//! - [`facts`]: what is known at once ([`Facts`], [`Clip`]).
//! - [`probed`]: what the engine finds out, a part at a time ([`Probed`], [`Part`], [`Want`]).
//! - [`habits`]: what the person did before ([`Habits`]).
//! - [`hash`]: a checksum copied from a download page, and whether a file matches it ([`copied_hash`]).
//! - [`rank`]: what to put forward ([`suggest`]).

pub mod facts;
pub mod habits;
pub mod hash;
pub mod probed;
pub mod rank;
pub mod shape;

pub use facts::{Clip, Facts};
pub use habits::{Habits, Place, Use};
pub use hash::{Algo, CopiedHash, HASH_CAP, Sums, SumsWant, Verdict, copied_hash, verdict};
pub use probed::{Inside, Media, Origin, Part, Probed, Signer, Text, Want};
pub use rank::{Pick, Why, is_basic, suggest, usual_place};
pub use shape::{Shape, shared_ext, want_for};
