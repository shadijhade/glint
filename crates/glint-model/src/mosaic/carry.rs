//! A pane carried over the mosaic it is in.

use super::{Mosaic, Rect, Room, Spot, spot_under};

/// A pane of a mosaic that is being carried over it, to be put down somewhere else in it.
///
/// While it is carried the other panes have its room ([`Carry::rest`]), as in a tiling window manager, and that is
/// what the view shows: a spot is found in what is seen, so the pane lands where it is held. The view lights that
/// place ([`Carry::landing`]). Nothing the pointer does changes what is shown, so nothing flickers between two spots.
/// Until the pointer first leaves the pane's old place, that place is still the pane's.
#[derive(Debug, Clone, PartialEq)]
pub struct Carry<T> {
    /// The mosaic as it was when the pane was taken hold of.
    from: Mosaic<T>,
    /// The same without the pane.
    rest: Mosaic<T>,
    pane: T,
    /// Where the pane would go now, and the mosaic with it there. None for back where it was.
    would: Option<(Spot<T>, Mosaic<T>)>,
    /// The pointer has not left the pane's old place yet. Until it does, that place is the pane's: a pane that is
    /// taken hold of and let go of again has not moved.
    at_home: bool,
}

impl<T: Copy + PartialEq> Carry<T> {
    /// Takes hold of `pane`. None for the only pane of a mosaic, which has nowhere else to go, and for one that isn't
    /// in it.
    #[must_use]
    pub fn of(mosaic: &Mosaic<T>, pane: T) -> Option<Self> {
        let mut rest = mosaic.clone();
        rest.take_out(pane).then(|| {
            let mut from = mosaic.clone();
            from.zoomed = None;
            Self {
                from,
                rest,
                pane,
                would: None,
                at_home: true,
            }
        })
    }

    /// Something from outside is held over `mosaic`, to be tiled in it as `pane`, which it has none of yet. The panes keep
    /// their places meanwhile.
    #[must_use]
    pub fn new_to(mosaic: &Mosaic<T>, pane: T) -> Self {
        let mut from = mosaic.clone();
        from.zoomed = None;
        Self {
            rest: from.clone(),
            from,
            pane,
            would: None,
            at_home: false,
        }
    }

    /// The pane that is carried.
    #[must_use]
    pub fn pane(&self) -> T {
        self.pane
    }

    /// The other panes, with the room of the one that is carried: what is shown meanwhile.
    #[must_use]
    pub fn rest(&self) -> &Mosaic<T> {
        &self.rest
    }

    /// The pane is held at this point of `room`. True when that changes where it would go.
    pub fn over(&mut self, x: f32, y: f32, room: &Room) -> bool {
        let home = self.from.laid(room).rect_of(self.pane);
        self.at_home &= home.is_some_and(|home| home.has(x, y));
        let spot = if self.at_home {
            None
        } else {
            spot_under(&self.rest.laid(room), room, x, y)
        };
        self.put(spot)
    }

    /// The pane would go to `spot` now, or nowhere. True when that is a change.
    pub fn put(&mut self, spot: Option<Spot<T>>) -> bool {
        if spot.as_ref() == self.spot() {
            return false;
        }
        let before = self.would.take();
        self.would = spot.and_then(|spot| {
            let mut with = self.rest.clone();
            // A spot that puts the pane back between the panes it was between is its old place, to the pixel.
            (with.place(self.pane, &spot) && !with.same_shape(&self.from)).then_some((spot, with))
        });
        self.would.as_ref().map(|(_, with)| with) != before.as_ref().map(|(_, with)| with)
    }

    /// Where the pane would go if it were let go of now: none for back where it was.
    #[must_use]
    pub fn spot(&self) -> Option<&Spot<T>> {
        self.would.as_ref().map(|(spot, _)| spot)
    }

    /// The mosaic as it would be if the pane were let go of now.
    #[must_use]
    pub fn would(&self) -> &Mosaic<T> {
        self.would.as_ref().map_or(&self.from, |(_, with)| with)
    }

    /// Where the pane would be in `room` if it were let go of now: the place to light.
    #[must_use]
    pub fn landing(&self, room: &Room) -> Option<Rect> {
        self.would().laid(room).rect_of(self.pane)
    }

    /// The mosaic as it was when the pane was taken hold of, which it is again when the pane is let go of nowhere.
    #[must_use]
    pub fn from(&self) -> &Mosaic<T> {
        &self.from
    }
}
