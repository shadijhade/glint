//! A mosaic: several panes of files tiled in one view, the way a tiling window manager lays out its windows.
//!
//! It is a tree. A leaf is a pane, and a split shares its room out among its parts, side by side ([`Axis::Row`]) or
//! one above the other ([`Axis::Column`]). A pane goes beside another one or along a whole side of the mosaic
//! ([`Spot`]), and the panes left take up the room of one that is taken out. The tree is kept as small as it can be:
//! a split has two parts at least, and none of them is a split the same way.
//!
//! Nothing here knows what a pane shows: `T` names one (the tab it shows, or its number in the saved state,
//! [`Saved`]). Where the panes are drawn, and the lines between them that a drag moves, is [`Mosaic::laid`]'s to say,
//! in pixels. Start and end are the reading direction's, so the same mosaic is mirrored in Arabic.

mod arrange;
mod carry;
mod place;
mod saved;
mod spot;
#[cfg(test)]
mod tests;

pub use arrange::Arrangement;
pub use carry::Carry;
pub use place::{Laid, Rect, Room, Seam, SeamAt, toward};
pub use saved::Saved;
pub use spot::{EDGE_BAND, SEAM_REACH, spot_under};

use crate::num::nearest_f32;
use serde::{Deserialize, Serialize};

/// Which way the parts of a split go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// Side by side, from the start edge to the end edge.
    Row,
    /// One above the other, from the top down.
    Column,
}

impl Axis {
    /// The other way.
    #[must_use]
    pub fn across(self) -> Axis {
        match self {
            Axis::Row => Axis::Column,
            Axis::Column => Axis::Row,
        }
    }
}

/// A side of a pane, or of the whole mosaic. Start and end are the reading direction's: left and right in English,
/// right and left in Arabic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Where a line of text begins.
    Start,
    /// Where a line of text ends.
    End,
    /// The top.
    Top,
    /// The bottom.
    Bottom,
}

impl Side {
    /// The four sides.
    pub const ALL: [Side; 4] = [Side::Start, Side::End, Side::Top, Side::Bottom];

    /// The way two panes go that have this side between them.
    #[must_use]
    pub fn axis(self) -> Axis {
        match self {
            Side::Start | Side::End => Axis::Row,
            Side::Top | Side::Bottom => Axis::Column,
        }
    }

    /// The side across from this one.
    #[must_use]
    pub fn opposite(self) -> Side {
        match self {
            Side::Start => Side::End,
            Side::End => Side::Start,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }

    /// This side seen in a mirror: the start for the end and the end for the start.
    #[must_use]
    pub fn mirrored(self) -> Side {
        match self {
            Side::Start | Side::End => self.opposite(),
            Side::Top | Side::Bottom => self,
        }
    }

    /// Whether a split begins at this side: the start edge, or the top.
    fn leads(self) -> bool {
        matches!(self, Side::Start | Side::Top)
    }
}

/// Where a pane goes in a mosaic.
#[derive(Debug, Clone, PartialEq)]
pub enum Spot<T> {
    /// At that side of a pane, in half of that pane's room.
    Beside(T, Side),
    /// Between the two parts at a seam, one more part of their split and as large as its parts are on average.
    Between(Seam),
    /// Along a whole side of the mosaic, as large as its rows or its columns are on average.
    Edge(Side),
    /// In a pane's place, which takes the place this one had. Only a pane of the same mosaic can do that.
    Swap(T),
}

/// The share of a pane that has no room yet: too little for a pixel.
const NO_ROOM: f32 = 1e-6;

/// A pane, or a split of the room among several parts.
#[derive(Debug, Clone, PartialEq)]
enum Node<T> {
    Pane(T),
    Split(Split<T>),
}

/// Parts that share a room out among them, all one way.
#[derive(Debug, Clone, PartialEq)]
struct Split<T> {
    axis: Axis,
    /// Two at least, in reading order, and none of them a split the same way.
    parts: Vec<Part<T>>,
}

/// A part of a split.
#[derive(Debug, Clone, PartialEq)]
struct Part<T> {
    /// How much of the split's room it has: the shares of a split add up to one.
    share: f32,
    node: Node<T>,
}

/// Panes tiled in one view.
#[derive(Debug, Clone, PartialEq)]
pub struct Mosaic<T> {
    root: Node<T>,
    /// The pane that has the whole room for now, while the others wait where they are.
    zoomed: Option<T>,
}

impl<T: Copy + PartialEq> Mosaic<T> {
    /// A mosaic of one pane.
    #[must_use]
    pub fn of(pane: T) -> Self {
        Self {
            root: Node::Pane(pane),
            zoomed: None,
        }
    }

    /// The panes in reading order: from the start edge to the end edge, and from the top down.
    #[must_use]
    pub fn panes(&self) -> Vec<T> {
        let mut panes = Vec::new();
        self.root.each(&mut |pane| panes.push(pane));
        panes
    }

    /// How many panes there are: one at least.
    #[must_use]
    pub fn count(&self) -> usize {
        let mut count = 0;
        self.root.each(&mut |_| count += 1);
        count
    }

    /// Whether `pane` is one of the panes.
    #[must_use]
    pub fn has(&self, pane: T) -> bool {
        let mut found = false;
        self.root.each(&mut |here| found |= here == pane);
        found
    }

    /// Puts a pane that isn't in the mosaic yet at `spot`. False, with nothing changed, when it is in it already or
    /// the spot isn't one of this mosaic's: beside a pane that isn't in it, or at a seam it doesn't have.
    pub fn place(&mut self, pane: T, spot: &Spot<T>) -> bool {
        if self.has(pane) {
            return false;
        }
        let placed = match spot {
            Spot::Beside(beside, side) => self.root.put_beside(*beside, *side, pane),
            Spot::Between(seam) => self.root.put_between(seam, pane),
            Spot::Edge(side) => {
                let share = 1.0 / nearest_f32(self.root.weight(side.axis()) + 1);
                let rest = std::mem::replace(&mut self.root, Node::Pane(pane));
                self.root = pair(*side, rest, Node::Pane(pane), share);
                true
            }
            Spot::Swap(_) => false,
        };
        if placed {
            self.root.tidy();
            self.zoomed = None;
        }
        placed
    }

    /// Takes a pane out: the panes beside it share its room out as they stand to each other. False, with nothing
    /// changed, for a pane that isn't in the mosaic and for the only pane there is.
    pub fn take_out(&mut self, pane: T) -> bool {
        if !self.root.take_out(pane) {
            return false;
        }
        self.root.tidy();
        self.zoomed = None;
        true
    }

    /// Moves a pane of the mosaic to `spot`, which is a spot of the mosaic without that pane. False, with nothing
    /// changed, when it can't go there: beside itself, or to a spot that isn't one of the mosaic's.
    pub fn move_to(&mut self, pane: T, spot: &Spot<T>) -> bool {
        if let Spot::Swap(other) = spot {
            return self.swap(pane, *other);
        }
        let mut moved = self.clone();
        if !(moved.take_out(pane) && moved.place(pane, spot)) {
            return false;
        }
        *self = moved;
        true
    }

    /// Puts all of `other` in the place of pane `at`, which can be one of them. False, with nothing changed, when `at`
    /// isn't in the mosaic, or another pane of `other` is in it already.
    pub fn graft(&mut self, at: T, other: &Self) -> bool {
        let twice = other.panes().into_iter().any(|pane| pane != at && self.has(pane));
        if twice || !self.root.put_in_place_of(at, &other.root) {
            return false;
        }
        self.root.tidy();
        self.zoomed = other.zoomed.or_else(|| self.zoomed.filter(|zoomed| self.has(*zoomed)));
        true
    }

    /// The mosaic of those panes that `keep` says yes to, as if the others had been taken out. None when it says yes
    /// to none.
    #[must_use]
    pub fn only(&self, keep: impl Fn(T) -> bool) -> Option<Self> {
        let mut root = self.root.only(&keep)?;
        root.tidy();
        let zoomed = self.zoomed.filter(|zoomed| keep(*zoomed));
        Some(Self { root, zoomed })
    }

    /// Has two panes change places. False when they are the same pane, or one of them isn't in the mosaic.
    pub fn swap(&mut self, a: T, b: T) -> bool {
        if a == b || !self.has(a) || !self.has(b) {
            return false;
        }
        self.root.each_mut(&mut |pane| {
            if *pane == a {
                *pane = b;
            } else if *pane == b {
                *pane = a;
            }
        });
        self.zoomed = None;
        true
    }

    /// Calls pane `old` `new` from now on, where it is. False when `old` isn't in the mosaic or `new` is.
    pub fn rename(&mut self, old: T, new: T) -> bool {
        if !self.has(old) || self.has(new) {
            return false;
        }
        self.root.each_mut(&mut |pane| {
            if *pane == old {
                *pane = new;
            }
        });
        if self.zoomed == Some(old) {
            self.zoomed = Some(new);
        }
        true
    }

    /// The pane that has the whole room for now.
    #[must_use]
    pub fn zoomed(&self) -> Option<T> {
        self.zoomed
    }

    /// Gives a pane the whole room, or gives the room back when it has it. The others keep their places meanwhile, and
    /// anything that changes the mosaic ends it. False for the only pane, and for one that isn't in the mosaic.
    pub fn zoom(&mut self, pane: T) -> bool {
        if self.zoomed == Some(pane) {
            self.zoomed = None;
            return true;
        }
        let can = self.count() > 1 && self.has(pane);
        if can {
            self.zoomed = Some(pane);
        }
        can
    }

    /// Gives every pane as much room as the others, as far as the splits allow: among the parts of a split, one
    /// that holds three columns gets three times the width of one that holds a single pane.
    pub fn even_out(&mut self) {
        self.root.even_out();
    }

    /// The whole side of the mosaic that `pane` lies along, if it lies along one: the pane is the first or the last
    /// part of the split that is the whole mosaic.
    #[must_use]
    pub fn along(&self, pane: T) -> Option<Side> {
        let Node::Split(split) = &self.root else {
            return None;
        };
        let is = |part: Option<&Part<T>>| part.is_some_and(|part| part.node.is(pane));
        match (split.axis, is(split.parts.first()), is(split.parts.last())) {
            (Axis::Row, true, _) => Some(Side::Start),
            (Axis::Row, _, true) => Some(Side::End),
            (Axis::Column, true, _) => Some(Side::Top),
            (Axis::Column, _, true) => Some(Side::Bottom),
            _ => None,
        }
    }

    /// The side of `pane` that `other` lies wholly beyond, at the start or at the end. None where they are one above the
    /// other.
    #[must_use]
    pub fn across_from(&self, pane: T, other: T) -> Option<Side> {
        let laid = self.laid(&Room {
            rect: Rect::new(0.0, 0.0, 10_000.0, 10_000.0),
            gap: 0.0,
            least: 0.0,
            rtl: false,
        });
        let (here, there) = laid.rect_of(pane).zip(laid.rect_of(other))?;
        if here.right() <= there.x {
            Some(Side::End)
        } else if there.right() <= here.x {
            Some(Side::Start)
        } else {
            None
        }
    }

    /// How much of the room of the split it is a part of `pane` has. None for the only pane, and for one that isn't in
    /// the mosaic.
    #[must_use]
    pub fn share_of(&self, pane: T) -> Option<f32> {
        self.root.share_of(pane)
    }

    /// Gives `pane` `share` of the room of the split it is a part of, a twentieth at least and all but a twentieth at
    /// most. The other parts have the rest, as they stand to each other. False, with nothing changed, for the only
    /// pane, for one that isn't in the mosaic, and for a share that is no number.
    pub fn set_share_of(&mut self, pane: T, share: f32) -> bool {
        share.is_finite() && self.root.set_share_of(pane, share.clamp(0.05, 0.95))
    }

    /// The line that `pane` opens from as it comes into the mosaic: where it is in `room` while it has no room yet and
    /// the panes beside it still have theirs. None for the only pane, and for one that isn't in the mosaic.
    #[must_use]
    pub fn opens_from(&self, pane: T, room: &Room) -> Option<Rect> {
        let mut before = self.clone();
        before.root.squeeze(pane).then(|| before.laid(room).rect_of(pane))?
    }

    /// The mosaic with all of its room given to `pane`: each of the others is next to nothing, at the edge it is beyond.
    /// None for the only pane, and for one that isn't in the mosaic.
    #[must_use]
    pub fn alone(&self, pane: T) -> Option<Self> {
        let mut alone = self.clone();
        alone.zoomed = None;
        (alone.count() > 1 && alone.root.give_all_to(pane)).then_some(alone)
    }

    /// Whether `other` has the same panes in the same splits. How the room is shared out doesn't count.
    #[must_use]
    pub fn same_shape(&self, other: &Self) -> bool {
        self.root.same_shape(&other.root)
    }

    /// The same mosaic with each pane named by `name`.
    #[must_use]
    pub fn map<U>(&self, mut name: impl FnMut(T) -> U) -> Mosaic<U> {
        Mosaic {
            root: self.root.map(&mut name),
            zoomed: self.zoomed.map(name),
        }
    }
}

impl<T: Copy + PartialEq> Node<T> {
    /// Calls `see` with each pane, in reading order.
    fn each(&self, see: &mut impl FnMut(T)) {
        match self {
            Node::Pane(pane) => see(*pane),
            Node::Split(split) => split.parts.iter().for_each(|part| part.node.each(see)),
        }
    }

    /// Calls `change` with each pane, in reading order.
    fn each_mut(&mut self, change: &mut impl FnMut(&mut T)) {
        match self {
            Node::Pane(pane) => change(pane),
            Node::Split(split) => split.parts.iter_mut().for_each(|part| part.node.each_mut(change)),
        }
    }

    /// Whether this is pane `pane` itself.
    fn is(&self, pane: T) -> bool {
        matches!(self, Node::Pane(here) if *here == pane)
    }

    /// Puts `pane` at `side` of pane `beside`, in half of its room. False when `beside` isn't in here.
    fn put_beside(&mut self, beside: T, side: Side, pane: T) -> bool {
        match self {
            Node::Pane(_) if self.is(beside) => {
                *self = pair(side, Node::Pane(beside), Node::Pane(pane), 0.5);
                true
            }
            Node::Pane(_) => false,
            Node::Split(split) => split
                .parts
                .iter_mut()
                .any(|part| part.node.put_beside(beside, side, pane)),
        }
    }

    /// Puts `pane` between the two parts at `seam`, as large as the split's parts are on average. False when there
    /// is no such seam in here.
    fn put_between(&mut self, seam: &Seam, pane: T) -> bool {
        let Some(split) = self.split_at(&seam.split) else {
            return false;
        };
        if seam.after + 1 >= split.parts.len() {
            return false;
        }
        let share = 1.0 / nearest_f32(split.weight() + 1);
        for part in &mut split.parts {
            part.share *= 1.0 - share;
        }
        let node = Node::Pane(pane);
        split.parts.insert(seam.after + 1, Part { share, node });
        true
    }

    /// The split at the end of `path`, which says which part to go into at each split on the way from here.
    fn split_at(&mut self, path: &[usize]) -> Option<&mut Split<T>> {
        let mut node = self;
        for &index in path {
            let Node::Split(split) = node else {
                return None;
            };
            node = &mut split.parts.get_mut(index)?.node;
        }
        match node {
            Node::Split(split) => Some(split),
            Node::Pane(_) => None,
        }
    }

    /// Puts `other` where `pane` is. False when `pane` isn't in here.
    fn put_in_place_of(&mut self, pane: T, other: &Self) -> bool {
        match self {
            Node::Pane(here) if *here == pane => {
                *self = other.clone();
                true
            }
            Node::Pane(_) => false,
            Node::Split(split) => split
                .parts
                .iter_mut()
                .any(|part| part.node.put_in_place_of(pane, other)),
        }
    }

    /// This with only the panes that `keep` says yes to. A split can be left with one part, which [`Node::tidy`] puts
    /// right.
    fn only(&self, keep: &impl Fn(T) -> bool) -> Option<Self> {
        let split = match self {
            Node::Pane(pane) => return keep(*pane).then_some(Node::Pane(*pane)),
            Node::Split(split) => split,
        };
        let parts: Vec<_> = split
            .parts
            .iter()
            .filter_map(|part| {
                let share = part.share;
                part.node.only(keep).map(|node| Part { share, node })
            })
            .collect();
        (!parts.is_empty()).then_some(Node::Split(Split {
            axis: split.axis,
            parts,
        }))
    }

    /// Takes `pane` out of the splits in here. The split it was in can be left with one part, which
    /// [`Node::tidy`] puts right.
    fn take_out(&mut self, pane: T) -> bool {
        let Node::Split(split) = self else {
            return false;
        };
        if let Some(at) = split.parts.iter().position(|part| part.node.is(pane)) {
            split.parts.remove(at);
            return true;
        }
        split.parts.iter_mut().any(|part| part.node.take_out(pane))
    }

    /// Leaves `pane` next to no room in the split it is a part of, and gives the other parts what it had, as they
    /// stand to each other. False when it is not a part of a split in here.
    fn squeeze(&mut self, pane: T) -> bool {
        self.set_share_of(pane, NO_ROOM)
    }

    /// Gives `pane` all of the room in here, and the other panes next to none. False when it isn't in here.
    fn give_all_to(&mut self, pane: T) -> bool {
        let split = match self {
            Node::Pane(here) => return *here == pane,
            Node::Split(split) => split,
        };
        let Some(at) = split.parts.iter_mut().position(|part| part.node.give_all_to(pane)) else {
            return false;
        };
        let others = NO_ROOM * nearest_f32(split.parts.len() - 1);
        for (index, part) in split.parts.iter_mut().enumerate() {
            part.share = if index == at { 1.0 - others } else { NO_ROOM };
        }
        true
    }

    fn share_of(&self, pane: T) -> Option<f32> {
        let Node::Split(split) = self else {
            return None;
        };
        let part = split.parts.iter().find(|part| part.node.is(pane));
        part.map(|part| part.share)
            .or_else(|| split.parts.iter().find_map(|part| part.node.share_of(pane)))
    }

    /// Gives `pane` `share` of the split it is a part of, and the other parts the rest as they stand to each other.
    /// False when it is not a part of a split in here.
    fn set_share_of(&mut self, pane: T, share: f32) -> bool {
        let Node::Split(split) = self else {
            return false;
        };
        let Some(at) = split.parts.iter().position(|part| part.node.is(pane)) else {
            return split.parts.iter_mut().any(|part| part.node.set_share_of(pane, share));
        };
        let others: f32 =
            split.parts.iter().map(|part| part.share).sum::<f32>() - split.parts.get(at).map_or(0.0, |part| part.share);
        for (index, part) in split.parts.iter_mut().enumerate() {
            part.share = if index == at {
                share
            } else {
                part.share / others * (1.0 - share)
            };
        }
        true
    }

    /// Makes the tree as small as it can be again. The parts of a split inside a split the same way become parts of
    /// the outer one, a split left with one part gives way to that part, and the shares of every split add up to one.
    fn tidy(&mut self) {
        let Node::Split(split) = self else {
            return;
        };
        let axis = split.axis;
        let mut parts = Vec::with_capacity(split.parts.len());
        for mut part in std::mem::take(&mut split.parts) {
            part.node.tidy();
            match part.node {
                Node::Split(inner) if inner.axis == axis => {
                    let outer = part.share;
                    parts.extend(inner.parts.into_iter().map(|part| Part {
                        share: part.share * outer,
                        node: part.node,
                    }));
                }
                node => parts.push(Part {
                    share: part.share,
                    node,
                }),
            }
        }
        share_out(&mut parts);
        if parts.len() == 1
            && let Some(only) = parts.pop()
        {
            *self = only.node;
        } else {
            *self = Node::Split(Split { axis, parts });
        }
    }

    /// How many panes go next to each other along `axis` in here, where there are most.
    fn weight(&self, axis: Axis) -> usize {
        match self {
            Node::Pane(_) => 1,
            Node::Split(split) => {
                let parts = split.parts.iter().map(|part| part.node.weight(axis));
                if split.axis == axis {
                    parts.sum()
                } else {
                    parts.max().unwrap_or(1)
                }
            }
        }
    }

    fn even_out(&mut self) {
        let Node::Split(split) = self else {
            return;
        };
        let all = nearest_f32(split.weight());
        for part in &mut split.parts {
            part.share = nearest_f32(part.node.weight(split.axis)) / all;
            part.node.even_out();
        }
    }

    fn same_shape(&self, other: &Self) -> bool {
        match (self, other) {
            (Node::Pane(a), Node::Pane(b)) => a == b,
            (Node::Split(a), Node::Split(b)) => {
                a.axis == b.axis
                    && a.parts.len() == b.parts.len()
                    && a.parts.iter().zip(&b.parts).all(|(a, b)| a.node.same_shape(&b.node))
            }
            _ => false,
        }
    }

    fn map<U>(&self, name: &mut impl FnMut(T) -> U) -> Node<U> {
        match self {
            Node::Pane(pane) => Node::Pane(name(*pane)),
            Node::Split(split) => Node::Split(Split {
                axis: split.axis,
                parts: split
                    .parts
                    .iter()
                    .map(|part| Part {
                        share: part.share,
                        node: part.node.map(name),
                    })
                    .collect(),
            }),
        }
    }
}

impl<T: Copy + PartialEq> Split<T> {
    /// How many panes go next to each other along the split, where there are most.
    fn weight(&self) -> usize {
        self.parts.iter().map(|part| part.node.weight(self.axis)).sum()
    }
}

/// A split of `old` and `new`, with `new` at `side` in `share` of the room.
fn pair<T>(side: Side, old: Node<T>, new: Node<T>, share: f32) -> Node<T> {
    let old = Part {
        share: 1.0 - share,
        node: old,
    };
    let new = Part { share, node: new };
    let parts = if side.leads() { vec![new, old] } else { vec![old, new] };
    Node::Split(Split {
        axis: side.axis(),
        parts,
    })
}

/// Makes the shares of `parts` add up to one, as they stand to each other. A share that is none (not a number, or
/// nothing or less) becomes an even one first.
fn share_out<T>(parts: &mut [Part<T>]) {
    let even = 1.0 / nearest_f32(parts.len().max(1));
    for part in parts.iter_mut() {
        if !(part.share.is_finite() && part.share > 0.0) {
            part.share = even;
        }
    }
    let all: f32 = parts.iter().map(|part| part.share).sum();
    for part in parts.iter_mut() {
        part.share /= all;
    }
}
