//! What a look is made with by hand: the wheel that its colors are chosen on, the ways that one of them goes over to
//! others, and the eyes that it is looked at with. Glint's window draws these and lets the person drag what is on them, so that the look changes as fast as
//! the screen is drawn; whoever made the page hears where the handles are then.

pub mod blend;
pub mod read;
mod sight;
pub mod wheel;

pub use sight::Sight;
