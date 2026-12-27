//! Scroll-ahead: the thumbnails one screenful beyond the tiles on screen, in the direction the grid is scrolling,
//! asked for as prefetches (the thumbnail service's lowest lane) so that a tile that scrolls in already has its
//! picture on its first frame instead of its icon.
//!
//! It costs nothing at rest: nothing is asked until the grid has moved, a grid that stops asks nothing more, and
//! a frame that draws the same tiles as the last one asks nothing again. The direction reversing, the folder or
//! the tile size changing drops what was asked for ahead (real asks are never touched), and a prefetch is only
//! ever made when no real thumbnail waits.

use super::photos::square_of;
use super::thumbnail::{Thumbnails, Want, is_eligible};
use crate::explorer::Rows;
use crate::kit::prelude::*;
use glint_model::grid::GridRoom;
use glint_model::tiling::Tiling;
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// The most thumbnails asked for ahead at once: a screenful of the biggest windows, not a whole folder.
const MAX_AHEAD: usize = 160;

/// A scroll smaller than this (pixels) is no movement: layout rounding, not a wheel.
const MOVED: f32 = 0.5;

/// Where the grid is scrolled to this frame, and what it shows there.
#[derive(Clone, Copy)]
pub(super) struct Scrolled<'a> {
    /// The tab the thumbnails are asked in.
    pub lane: &'a str,
    /// What the grid shows, as a number (`context_of`).
    pub context: u64,
    pub rows: &'a Rows,
    pub tiling: &'a Tiling,
    /// How often photos were laid out anew: where that moves the scroll, nobody scrolled.
    pub laid: u64,
    /// The scroll position.
    pub top: f32,
    pub body_height: f32,
    /// The square a thumbnail fits in, in logical pixels, where the tiles are all alike.
    pub square: f32,
    pub room: GridRoom,
}

/// Which way the grid scrolls, and what was asked for ahead of it.
#[derive(Default)]
pub(super) struct ScrollAhead {
    /// The scroll position of the last frame, and how often photos were laid out by then.
    top: f32,
    laid: u64,
    /// 1 scrolling down (toward the end), -1 up, 0 not yet moved since the folder or the size changed.
    dir: i8,
    /// A fingerprint of what the grid shows (folder, number of items, tile size, scale): another one starts over.
    context: u64,
    /// The items last asked for ahead and the direction, so the same ones are not asked again.
    asked: Option<(Range<usize>, i8)>,
    /// The tab the prefetches were asked in.
    lane: String,
}

impl ScrollAhead {
    /// Called once a frame with the grid's place: asks for the next screenful in the direction of travel when the
    /// grid has moved, and drops what was asked for when the direction reverses or `context` changed.
    pub(super) fn follow(&mut self, thumbs: &Entity<Thumbnails>, at: Scrolled, cx: &mut App) {
        let Scrolled {
            lane,
            context,
            rows,
            tiling,
            laid,
            top,
            body_height,
            square,
            room,
        } = at;
        let moved = if laid == self.laid { top - self.top } else { 0.0 };
        (self.top, self.laid) = (top, laid);
        if context != self.context {
            self.context = context;
            self.forget(thumbs, cx);
            self.dir = 0;
            self.lane = lane.to_string();
            return;
        }
        let dir = if moved > MOVED {
            1
        } else if moved < -MOVED {
            -1
        } else {
            self.dir
        };
        if dir != self.dir {
            self.dir = dir;
            self.forget(thumbs, cx);
        }
        if dir == 0 || body_height <= 0.0 || rows.is_empty() {
            return;
        }
        let lines = tiling.lines_in(top, body_height);
        let screen = lines.len().max(1);
        let ahead = tiling.items_in(if dir > 0 {
            lines.end..lines.end.saturating_add(screen)
        } else {
            lines.start.saturating_sub(screen)..lines.start
        });
        if self.asked.as_ref() == Some(&(ahead.clone(), dir)) {
            return;
        }
        self.asked = Some((ahead.clone(), dir));
        // Nothing on screen has a thumbnail (folders, plain documents): the folder is not one to prefetch for.
        let mut on_screen = tiling.items_in(lines);
        if ahead.is_empty() || !on_screen.any(|i| rows.get(i).is_some_and(is_eligible)) {
            return;
        }
        let nearest_first: Box<dyn Iterator<Item = usize>> = if dir > 0 {
            Box::new(ahead)
        } else {
            Box::new(ahead.rev())
        };
        let wants: Vec<Want> = nearest_first
            .filter_map(|i| Some((i, rows.get(i)?)))
            .filter_map(|(i, entry)| Want::for_entry(entry, square_of(tiling, &room, square, i, entry), room.scale))
            .take(MAX_AHEAD)
            .collect();
        if !wants.is_empty() {
            thumbs.update(cx, |thumbs, cx| thumbs.prefetch(lane, wants, cx));
        }
    }

    /// Drops what was asked for ahead, if anything was.
    fn forget(&mut self, thumbs: &Entity<Thumbnails>, cx: &mut App) {
        if self.asked.take().is_some() {
            let lane = std::mem::take(&mut self.lane);
            thumbs.update(cx, |thumbs, _| thumbs.cancel_prefetches(&lane));
            self.lane = lane;
        }
    }

    /// The grid is swapped out: nothing asked ahead stays, and the direction is forgotten.
    pub(super) fn release(&mut self, thumbs: &Entity<Thumbnails>, cx: &mut App) {
        self.forget(thumbs, cx);
        self.dir = 0;
        self.context = 0;
    }
}

/// What the grid shows, as a number: another one means the scroll position says nothing about direction.
pub(super) fn context_of(lane: &str, view_key: &str, items: usize, cols: usize, square: f32, scale: f32) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (lane, view_key, items, cols, square.to_bits(), scale.to_bits()).hash(&mut hasher);
    hasher.finish()
}
