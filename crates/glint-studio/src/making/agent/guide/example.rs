//! The guide's topics with whole themes, call by call.

use super::railway::RAILWAY;
use super::station::STATION;
use super::steps::written;

const DAY: &str = "# A whole theme, call by call

This is how “Branch Line” was made, with what was thought before each call. Learn from the way it is done: what is
decided first, how much stands in a header, how light and shade are laid on plain shapes. Don't make another train:
yours comes from another place.

{steps}";

const NIGHT: &str = "# A whole theme of the night, call by call

This is how “Forty Fathoms” was made: how one draws with light, and a header that is a picture from edge to edge. Take
the way it is done and not the sea: yours is another place.

{steps}";

/// What the topic with a theme by day says.
#[must_use]
pub fn example() -> String {
    DAY.replace("{steps}", &written(&RAILWAY))
}

/// What the topic with a theme of the night says.
#[must_use]
pub fn night() -> String {
    NIGHT.replace("{steps}", &written(&STATION))
}
