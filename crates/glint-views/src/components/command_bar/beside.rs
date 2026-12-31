//! The toolbar beside the address, in one low row with it (Settings → Layout). It is there as symbols, in every layout,
//! while the window is wide enough for both: the address keeps the room for a folder's name and for the search. In a
//! narrower window the toolbar is where it is without the setting.
//!
//! What decides it is the window's width and nothing that comes and goes with the files, so the toolbar never changes its
//! place while somebody looks through folders or selects in them. The workspace works it out before each frame ([`set`]),
//! and all that asks where the toolbar is asks [`bar_at`].

use crate::kit::prelude::*;
use crate::state;
use glint_model::style::BarAt;

/// The room, in rems, that the address has before anything else in its row has more than its least: enough for the folder
/// shown with a name of some length and one or two above it, beside the search box.
pub const ADDRESS_FIRST: f32 = 40.;
/// How much wider than it has to be, in rems, the row is before a toolbar that went is back in it: at the limit itself it
/// would come and go with every pixel the window is dragged.
const BACK: f32 = 2.;

/// How wide the toolbar is beside the address, in pixels: with its edits as buttons, and with all it has.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Need {
    pub least: f32,
    pub open: f32,
}

/// Whether a row that is `width` at the most has room for the toolbar beside the address. `was` says whether it was there a
/// frame ago, once that is known.
#[must_use]
pub fn fits(width: f32, need: Need, rem: f32, was: Option<bool>) -> bool {
    let from = if was == Some(false) { BACK * rem } else { 0. };
    width - ADDRESS_FIRST * rem - need.least >= from
}

/// How wide the toolbar's place is in a row of `width`, which has room for it: what there is more than both need they share,
/// until the toolbar has all its buttons.
#[must_use]
pub fn place(width: f32, need: Need, rem: f32) -> f32 {
    let spare = (width - ADDRESS_FIRST * rem - need.least).max(0.);
    (need.least + spare / 2.).min(need.open.max(need.least))
}

/// The toolbar's place beside the address, while it has one.
#[derive(Default)]
struct Place(Option<Pixels>);

impl Global for Place {}

/// How wide the toolbar's place beside the address is, while it is there.
#[must_use]
pub fn room(cx: &App) -> Option<Pixels> {
    cx.try_global::<Place>().and_then(|place| place.0)
}

/// Says how wide it is, or that it isn't there.
pub fn set(room: Option<Pixels>, cx: &mut App) {
    if self::room(cx) != room {
        cx.set_global(Place(room));
    }
}

/// Where the toolbar is in the window now, or `None` while it is hidden.
#[must_use]
pub fn bar_at(cx: &App) -> Option<BarAt> {
    let own = state::settings(cx).bar_at()?;
    Some(room(cx).map_or(own, |_| BarAt::BesideAddress))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEED: Need = Need {
        least: 340.,
        open: 640.,
    };

    #[test]
    fn the_address_has_its_room_first_and_both_share_the_rest() {
        assert!(!fits(979., NEED, 16., None));
        assert!(fits(980., NEED, 16., None));
        // Larger letters take more.
        assert!(!fits(980., NEED, 20., None));
        let places = [980., 1180., 3000.].map(|width| place(width, NEED, 16.).round());
        assert_eq!(places, [340., 440., 640.]);
    }

    #[test]
    fn at_the_limit_it_does_not_come_and_go() {
        assert!(!fits(979., NEED, 16., Some(true)));
        assert!(fits(985., NEED, 16., Some(true)));
        assert!(!fits(1011., NEED, 16., Some(false)));
        assert!(fits(1012., NEED, 16., Some(false)));
    }
}
