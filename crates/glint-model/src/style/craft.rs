//! What a look is made with by hand: the wheel that its colors are chosen on, the ways that one of them goes over to
//! others, the eyes that it is looked at with, the blocks that a picture behind the window is made of, what drifts over
//! it, the times of the day and the kinds of places that it is another at, the pad that its drawings are drawn on, and the
//! handles that its light and what is stuck on it have in the window itself. Glint's window draws these and lets the person
//! drag what is on them, so that the look changes as fast as the screen is drawn; whoever made the page hears where the
//! handles are then.

pub mod blend;
pub mod blocks;
pub mod day;
pub mod light;
pub mod pad;
pub mod places;
pub mod read;
mod sight;
pub mod snap;
pub mod specks;
pub mod wheel;

pub use sight::Sight;
