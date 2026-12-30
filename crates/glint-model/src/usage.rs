//! The disk usage map: a folder's biggest files and folders a few levels down, as the index service, pdu or
//! an archive's own list of entries drew it. This module makes the map of the items `disk_usage` measured, lays
//! it out as a squarified treemap, finds what is under a point, works out what grew, and prunes or narrows a map.
//!
//! Pixels are `f32` in the layout while the geometry math itself runs in `f64`.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::hash::BuildHasher;
use std::ops::Range;
use std::path::PathBuf;

use crate::entries::{FileEntry, OnDisk, RawEntry, attr, with_details};
use crate::num::{nearest_f32, nearest_f64};
use crate::paths::join_path;

/// The folder mapped has no parent.
pub const NO_PARENT: u32 = 0xffff_ffff;

/// Who drew a map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageEngine {
    /// The instant search index.
    Index,
    /// pdu, reading the disk.
    Pdu,
    /// Glint's own walk, reading the disk: it says what is taken up there, which pdu doesn't on Windows.
    Glint,
    /// A folder in an archive: the archive's own list of entries, by its format ("zip", "7z"…).
    Archive(&'static str),
}

impl UsageEngine {
    /// Whether it reads the folders one by one, which takes its time and can be stopped, and says how it was then.
    #[must_use]
    pub const fn reads_the_disk(self) -> bool {
        matches!(self, UsageEngine::Pdu | UsageEngine::Glint)
    }

    /// Who measures a folder for a map by these sizes where the index can't tell them.
    #[must_use]
    pub const fn without_index(sized_by: SizedBy) -> Self {
        match sized_by {
            SizedBy::Length => UsageEngine::Pdu,
            SizedBy::Disk => UsageEngine::Glint,
        }
    }
}

/// Its name as a status line writes it: "index", "pdu", "Glint" or the archive's format, never translated.
impl fmt::Display for UsageEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            UsageEngine::Index => "index",
            UsageEngine::Pdu => "pdu",
            UsageEngine::Glint => "Glint",
            UsageEngine::Archive(format) => format,
        })
    }
}

/// What the items of a map are sized by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SizedBy {
    /// Their own sizes.
    #[default]
    Length,
    /// What they take up on the disk, a file with several names once.
    Disk,
}

/// One item of a map as it was measured.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsageItem {
    /// Where the folder it's in is in the map; [`NO_PARENT`] for the folder mapped, always first.
    pub parent: u32,
    /// The item's name, without its folder.
    pub name: String,
    /// Files: their size, or what they take up on the disk. Folders: everything below them.
    pub size: u64,
    /// Last write time, Unix ms (0 when unknown).
    pub modified: i64,
    /// `FILE_ATTRIBUTE_*` bits; folders have the directory bit.
    pub attrs: u32,
}

/// A disk-usage map of a folder: its biggest files and folders a few levels down. Node 0 is the folder
/// itself; every folder's items are stored together, biggest first, after the folder.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageMap {
    /// The path of the folder mapped.
    pub path: String,
    /// The index, pdu, Glint's own walk, or (a folder in an archive) the archive's own list of entries.
    pub engine: UsageEngine,
    /// What `size` is.
    pub sized_by: SizedBy,
    /// Milliseconds Rust spent: the index's answer, or pdu's whole run.
    pub elapsed: f64,
    /// Smaller items were left out; they still count in their folders' sizes.
    pub limited: bool,
    /// pdu drew it because the instant search service runs, but is a version from before maps.
    pub service_too_old: bool,
    /// What grew was asked for, but the instant search service running is a version from before it.
    pub growth_too_old: bool,
    /// What each item held at the index's daily mark closest to the time asked (index maps only).
    pub growth: Option<UsageGrowth>,
    /// The number of nodes, the folder mapped included.
    pub count: usize,
    /// Each node's size in bytes, or what it takes up on the disk (`sized_by`).
    pub size: Vec<f64>,
    /// Each node's last write time, in milliseconds since the Unix epoch.
    pub modified: Vec<f64>,
    /// `FILE_ATTRIBUTE_*` bits; folders have the directory bit.
    pub attrs: Vec<u32>,
    /// The index of each node's parent folder; [`NO_PARENT`] for the folder mapped.
    pub parent: Vec<u32>,
    /// Each node's name, without its folder.
    pub names: Vec<String>,
    /// Each node's full path.
    pub paths: Vec<String>,
    /// A folder's items are `first[i]` up to (not including) `end[i]`.
    pub first: Vec<u32>,
    /// One past the index of the last item of each folder.
    pub end: Vec<u32>,
}

/// What the items of a map held at a daily mark of the index's.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageGrowth {
    /// When the mark was taken (ms).
    pub since: f64,
    /// The oldest mark there is: how far back growth goes.
    pub oldest: f64,
    /// The whole drive's total then and now.
    pub drive_then: f64,
    /// The whole drive's total now, in bytes.
    pub drive_now: f64,
    /// Each item's size at the mark, or [`WAS_NOT_THERE`], or [`WRITTEN_SINCE`] (a file; what it held isn't kept).
    pub previous: Vec<f64>,
}

/// An item's size at the mark when it was not there.
pub const WAS_NOT_THERE: f64 = -1.0;
/// An item's size at the mark when it is a file written since (what it held isn't kept).
pub const WRITTEN_SINCE: f64 = -2.0;

/// Why the items measured make no map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UsageError {
    /// A node's parent does not come before it.
    #[error("a node's parent does not come before it in the usage map")]
    BadParent,
}

/// The number of node `i` as a map stores it. A map's count comes from a `u32`, so no node is past it.
fn node_number(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

impl UsageMap {
    /// The map of `path` made of its items as measured: the folder first, each item after the folder it's in.
    /// Who drew it and how (`engine`, `sized_by`, `elapsed`, the flags, `growth`) are the caller's to set: it's drawn by
    /// pdu, at once, until then. An item whose parent doesn't come before it makes no map.
    ///
    /// # Errors
    ///
    /// When an item's parent doesn't come before it.
    pub fn of_items(path: String, items: Vec<UsageItem>) -> Result<UsageMap, UsageError> {
        let count = items.len();
        let (mut size, mut modified) = (Vec::with_capacity(count), Vec::with_capacity(count));
        let (mut attrs, mut parent) = (Vec::with_capacity(count), Vec::with_capacity(count));
        let (mut names, mut paths) = (Vec::with_capacity(count), Vec::<String>::with_capacity(count));
        let (mut first, mut end) = (vec![0u32; count], vec![0u32; count]);
        for (i, item) in items.into_iter().enumerate() {
            size.push(nearest_f64(item.size));
            modified.push(nearest_f64(item.modified));
            attrs.push(item.attrs);
            parent.push(item.parent);
            if i == 0 {
                paths.push(path.clone());
                names.push(item.name);
                continue;
            }
            let p = item.parent as usize;
            if p >= i {
                return Err(UsageError::BadParent);
            }
            // `p < i`, so `paths`, `first` and `end` all have it.
            paths.push(join_path(&paths[p], &item.name));
            names.push(item.name);
            if end[p] == 0 {
                first[p] = node_number(i);
            }
            end[p] = node_number(i).saturating_add(1);
        }
        Ok(UsageMap {
            path,
            engine: UsageEngine::Pdu,
            sized_by: SizedBy::Length,
            elapsed: 0.0,
            limited: false,
            service_too_old: false,
            growth_too_old: false,
            growth: None,
            count,
            size,
            modified,
            attrs,
            parent,
            names,
            paths,
            first,
            end,
        })
    }
}

/// Whether node `i` is a folder (it has the directory bit).
#[must_use]
pub fn is_folder(map: &UsageMap, i: usize) -> bool {
    map.attrs.get(i).is_some_and(|a| a & attr::DIRECTORY != 0)
}

fn size_at(map: &UsageMap, i: usize) -> f64 {
    map.size.get(i).copied().unwrap_or(0.0)
}

fn parent_at(map: &UsageMap, i: usize) -> u32 {
    map.parent.get(i).copied().unwrap_or(NO_PARENT)
}

/// The nodes in folder `i`, as the indices `first[i]..end[i]`. They always come after the folder; a
/// range that does not (a broken map) or runs past the nodes is cut to what exists.
fn children(map: &UsageMap, i: usize) -> Range<usize> {
    let first = map.first.get(i).map_or(0, |&v| v as usize);
    let end = map.end.get(i).map_or(0, |&v| v as usize);
    first.max(i + 1)..end.min(map.count)
}

/// The folders above node `i`, nearest first, up to the folder mapped. Stops at a broken parent link
/// (and after at most `count` steps, so a cycle cannot loop).
fn ancestors(map: &UsageMap, i: usize) -> impl Iterator<Item = usize> + '_ {
    let mut p = parent_at(map, i);
    let mut steps = 0;
    std::iter::from_fn(move || {
        if p == NO_PARENT || steps > map.count {
            return None;
        }
        let at = p as usize;
        if at >= map.count {
            return None;
        }
        steps += 1;
        p = parent_at(map, at);
        Some(at)
    })
}

/// How much item `i` grew since the mark (all of it, if it wasn't there); 0 for a file written since.
#[must_use]
pub fn grew_by(map: &UsageMap, i: usize) -> f64 {
    let now = size_at(map, i);
    let then = map
        .growth
        .as_ref()
        .and_then(|g| g.previous.get(i).copied())
        .unwrap_or(now);
    if then == WAS_NOT_THERE {
        now
    } else if then == WRITTEN_SINCE {
        0.0
    } else {
        now - then
    }
}

/// Where most of the growth went: the deepest folders that grew by at least 5% of what the folder mapped grew and that
/// no folder in them holds 70% of. Biggest first, at most `max`.
#[must_use]
pub fn growth_leaders(map: &UsageMap, max: usize) -> Vec<usize> {
    let total = grew_by(map, 0);
    if map.growth.is_none() || total <= 0.0 {
        return Vec::new();
    }
    // A set that keeps the order things went in.
    let mut leaders: Vec<usize> = Vec::new();
    for i in 1..map.count {
        let grew = grew_by(map, i);
        if !is_folder(map, i) || grew < total * 0.05 {
            continue;
        }
        let concentrated = children(map, i).any(|c| is_folder(map, c) && grew_by(map, c) >= grew * 0.7);
        if !concentrated {
            leaders.push(i);
        }
    }
    // A folder with one of them inside is told by that one.
    let snapshot = leaders.clone();
    for &i in &snapshot {
        for p in ancestors(map, i) {
            leaders.retain(|&l| l != p);
        }
    }
    // A stable sort, biggest growth first.
    leaders.sort_by(|&a, &b| {
        grew_by(map, b)
            .partial_cmp(&grew_by(map, a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    leaders.truncate(max);
    leaders
}

/// Every node as a file-list entry (the folder mapped first), for selection, menus and Quick Look. A map by what is
/// taken up on the disk doesn't know the items' own sizes: they are 0 there.
#[must_use]
pub fn usage_entries(map: &UsageMap) -> Vec<FileEntry> {
    (0..map.count)
        .map(|i| {
            let bytes = crate::num::saturating_u64(size_at(map, i));
            let (size, on_disk) = match map.sized_by {
                SizedBy::Length => (bytes, OnDisk::UNKNOWN),
                SizedBy::Disk => (0, OnDisk::of(bytes)),
            };
            with_details(
                RawEntry {
                    name: map.names.get(i).cloned().unwrap_or_default().into(),
                    path: map.paths.get(i).cloned().map(PathBuf::from),
                    dir: is_folder(map, i),
                    size,
                    on_disk,
                    modified: crate::num::saturating_i64(map.modified.get(i).copied().unwrap_or(0.0)),
                    attrs: map.attrs.get(i).copied().unwrap_or(0),
                    ..RawEntry::default()
                },
                "",
            )
        })
        .collect()
}

/// How a node is drawn: not at all.
pub const HIDDEN: u8 = 0;
/// A file, or a folder drawn whole (nothing to show inside, or too small to).
pub const BLOCK: u8 = 1;
/// A folder drawn as a frame (with a header when there's room) around its items.
pub const FRAME: u8 = 2;

/// A frame's header height, in logical pixels.
pub const HEADER: f64 = 17.0;
const PAD: f64 = 2.0;
const MIN_FRAME: f64 = 22.0;
const MIN_HEADER_W: f64 = 60.0;
const MIN_HEADER_H: f64 = 42.0;

/// Where every node of a map is drawn. All the arrays have one entry per node, except `order`.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageLayout {
    /// The layout's width, in pixels.
    pub width: f64,
    /// The layout's height, in pixels.
    pub height: f64,
    /// [`HIDDEN`], [`BLOCK`] or [`FRAME`].
    pub kind: Vec<u8>,
    /// Each node's left edge, in pixels.
    pub x: Vec<f32>,
    /// Each node's top edge, in pixels.
    pub y: Vec<f32>,
    /// Each node's width, in pixels.
    pub w: Vec<f32>,
    /// Each node's height, in pixels.
    pub h: Vec<f32>,
    /// A frame's header height, 0 when it has none.
    pub header: Vec<f32>,
    /// Each frame's room for everything too small to list ("smaller items"); width 0 when none.
    pub rest_x: Vec<f32>,
    /// The top edge of each frame's room for smaller items.
    pub rest_y: Vec<f32>,
    /// The width of each frame's room for smaller items.
    pub rest_w: Vec<f32>,
    /// The height of each frame's room for smaller items.
    pub rest_h: Vec<f32>,
    /// Frame depth: 0 for the folder mapped (wraps at 256).
    pub depth: Vec<u8>,
    /// Nodes in drawing order, every frame before what's inside it.
    pub order: Vec<u32>,
}

/// Lays `values` (largest first) out in the box as a squarified treemap (Bruls, Huizing and van Wijk):
/// rows along the shorter side, each grown while that keeps its rectangles closer to square.
/// `place(k, x, y, width, height)` is told where value `k` goes.
pub fn squarify(
    values: &[f64],
    mut x: f64,
    mut y: f64,
    mut width: f64,
    mut height: f64,
    mut place: impl FnMut(usize, f64, f64, f64, f64),
) {
    let total: f64 = values.iter().sum();
    if total <= 0.0 || width <= 0.0 || height <= 0.0 {
        return;
    }
    let scale = (width * height) / total;
    let mut first = 0;
    while first < values.len() {
        let wide = width >= height;
        let side = if wide { height } else { width };
        let mut sum = 0.0;
        let mut min = f64::INFINITY;
        let mut max = 0.0;
        let mut worst = f64::INFINITY;
        let mut end = first;
        while end < values.len() {
            let area = values[end] * scale;
            // A zero-sized item (an empty file) takes no room and would make the ratio NaN, which nothing
            // is ever worse than: every value after it would land in one row.
            if area <= 0.0 {
                end += 1;
                continue;
            }
            let grown = sum + area;
            let lo = area.min(min);
            let hi = area.max(max);
            let ratio = ((side * side * hi) / (grown * grown)).max((grown * grown) / (side * side * lo));
            if end > first && ratio > worst {
                break;
            }
            (sum, min, max, worst) = (grown, lo, hi, ratio);
            end += 1;
        }
        // The last row takes whatever is left, so rounding never leaves a gap.
        let room = if wide { width } else { height };
        let thick = if end == values.len() {
            room
        } else {
            (sum / side).min(room)
        };
        let mut at = 0.0;
        for (k, &value) in values.iter().enumerate().take(end).skip(first) {
            let len = if k == end - 1 {
                side - at
            } else {
                (value * scale) / thick
            };
            if wide {
                place(k, x, y + at, thick, len);
            } else {
                place(k, x + at, y, len, thick);
            }
            at += len;
        }
        if wide {
            (x, width) = (x + thick, width - thick);
        } else {
            (y, height) = (y + thick, height - thick);
        }
        first = end;
    }
}

/// Fills a [`UsageLayout`] node by node.
struct Placer<'a> {
    map: &'a UsageMap,
    layout: UsageLayout,
}

impl Placer<'_> {
    /// `node` is always below `map.count`: the root is checked, children come from [`children`].
    fn place(&mut self, node: usize, x: f64, y: f64, width: f64, height: f64, depth: usize) {
        if width < 0.5 || height < 0.5 {
            return;
        }
        let map = self.map;
        let layout = &mut self.layout;
        (
            layout.x[node],
            layout.y[node],
            layout.w[node],
            layout.h[node],
            layout.depth[node],
        ) = (
            nearest_f32(x),
            nearest_f32(y),
            nearest_f32(width),
            nearest_f32(height),
            u8::try_from(depth).unwrap_or(u8::MAX),
        );
        layout.order.push(node_number(node));
        layout.kind[node] = BLOCK;
        let items = children(map, node);
        if items.is_empty() || (node != 0 && (width < MIN_FRAME || height < MIN_FRAME)) {
            return;
        }
        // The folder mapped fills the box; others get a frame, and a header when there's room.
        let header = if node != 0 && width >= MIN_HEADER_W && height >= MIN_HEADER_H {
            HEADER
        } else {
            0.0
        };
        let pad = if node == 0 { 0.0 } else { PAD };
        let top = if header == 0.0 { pad } else { header };
        let (ix, iy, iw, ih) = (x + pad, y + top, width - 2.0 * pad, height - top - pad);
        if iw < 2.0 || ih < 2.0 {
            return;
        }
        layout.kind[node] = FRAME;
        layout.header[node] = nearest_f32(header);
        // What the listed items don't add up to is drawn as one block of smaller items, in size order.
        let mut listed = 0.0;
        for item in items.clone() {
            listed += size_at(map, item);
        }
        let own = size_at(map, node);
        let rest = if own - listed > listed * 1e-4 {
            own - listed
        } else {
            0.0
        };
        let mut values: Vec<f64> = Vec::with_capacity(items.len() + 1);
        let mut rest_at: Option<usize> = None;
        for item in items.clone() {
            if rest_at.is_none() && rest > size_at(map, item) {
                values.push(rest);
                rest_at = Some(values.len() - 1);
            }
            values.push(size_at(map, item).max(0.0));
        }
        if rest_at.is_none() && rest > 0.0 {
            values.push(rest);
            rest_at = Some(values.len() - 1);
        }
        let first = items.start;
        squarify(&values, ix, iy, iw, ih, |nth, cx, cy, cw, ch| {
            if Some(nth) == rest_at {
                let layout = &mut self.layout;
                (
                    layout.rest_x[node],
                    layout.rest_y[node],
                    layout.rest_w[node],
                    layout.rest_h[node],
                ) = (nearest_f32(cx), nearest_f32(cy), nearest_f32(cw), nearest_f32(ch));
            } else {
                let after_rest = rest_at.is_some_and(|at_rest| nth > at_rest);
                self.place(first + nth - usize::from(after_rest), cx, cy, cw, ch, depth + 1);
            }
        });
    }
}

/// Lays the map out in a `width` × `height` box (logical pixels).
#[must_use]
pub fn layout_usage(map: &UsageMap, width: f64, height: f64) -> UsageLayout {
    let n = map.count;
    let layout = UsageLayout {
        width,
        height,
        kind: vec![HIDDEN; n],
        x: vec![0.0; n],
        y: vec![0.0; n],
        w: vec![0.0; n],
        h: vec![0.0; n],
        header: vec![0.0; n],
        rest_x: vec![0.0; n],
        rest_y: vec![0.0; n],
        rest_w: vec![0.0; n],
        rest_h: vec![0.0; n],
        depth: vec![0; n],
        order: Vec::with_capacity(n),
    };
    let mut placer = Placer { map, layout };
    if n > 0 && width > 0.0 && height > 0.0 {
        placer.place(0, 0.0, 0.0, width, height, 0);
    }
    placer.layout
}

fn inside(l: &UsageLayout, i: usize, x: f64, y: f64) -> bool {
    let (lx, ly, lw, lh) = (
        f64::from(l.x[i]),
        f64::from(l.y[i]),
        f64::from(l.w[i]),
        f64::from(l.h[i]),
    );
    lw > 0.0 && x >= lx && x < lx + lw && y >= ly && y < ly + lh
}

/// What is under a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The innermost item.
    pub node: usize,
    /// The point is on its frame's smaller items.
    pub rest: bool,
}

/// What's under a point: the innermost item, and whether the point is on its frame's smaller items.
/// `layout` must be the layout of `map`.
#[must_use]
pub fn hit_test(map: &UsageMap, layout: &UsageLayout, x: f64, y: f64) -> Option<Hit> {
    if map.count == 0 || layout.kind.len() < map.count || !inside(layout, 0, x, y) {
        return None;
    }
    let mut node = 0;
    while layout.kind[node] == FRAME {
        match children(map, node).find(|&c| inside(layout, c, x, y)) {
            Some(c) => node = c,
            None => break,
        }
    }
    let (rx, ry, rw, rh) = (
        f64::from(layout.rest_x[node]),
        f64::from(layout.rest_y[node]),
        f64::from(layout.rest_w[node]),
        f64::from(layout.rest_h[node]),
    );
    let rest = rw > 0.0 && x >= rx && x < rx + rw && y >= ry && y < ry + rh;
    Some(Hit { node, rest })
}

/// The nodes of `map` that `place` gives a new place (-1 for the others), in their order, which keeps
/// a map's: a kept node's folder must be kept, and come first. `size` replaces the sizes.
fn pick(map: &UsageMap, place: &[i32], kept: usize, size: &[f64]) -> UsageMap {
    let index: Vec<usize> = (0..map.count)
        .filter(|&i| place.get(i).is_some_and(|&p| p >= 0))
        .collect();
    let take_floats =
        |from: &[f64]| -> Vec<f64> { index.iter().map(|&i| from.get(i).copied().unwrap_or(0.0)).collect() };
    let take_ints = |from: &[u32]| -> Vec<u32> { index.iter().map(|&i| from.get(i).copied().unwrap_or(0)).collect() };
    let parent: Vec<u32> = index
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            if k == 0 {
                NO_PARENT
            } else {
                // A parent that was not kept reads as -1, which a Uint32Array turned into NO_PARENT too.
                let p = map
                    .parent
                    .get(i)
                    .and_then(|&p| place.get(p as usize))
                    .copied()
                    .unwrap_or(-1);
                u32::try_from(p).unwrap_or(NO_PARENT)
            }
        })
        .collect();
    let mut first = vec![0u32; kept];
    let mut end = vec![0u32; kept];
    for k in 1..kept {
        let Some(&p) = parent.get(k) else { break };
        if let (Some(f), Some(e)) = (first.get_mut(p as usize), end.get_mut(p as usize)) {
            if *e == 0 {
                *f = node_number(k);
            }
            *e = node_number(k).saturating_add(1);
        }
    }
    UsageMap {
        count: kept,
        size: take_floats(size),
        modified: take_floats(&map.modified),
        growth: map.growth.as_ref().map(|g| UsageGrowth {
            previous: take_floats(&g.previous),
            ..g.clone()
        }),
        attrs: take_ints(&map.attrs),
        parent,
        names: index
            .iter()
            .map(|&i| map.names.get(i).cloned().unwrap_or_default())
            .collect(),
        paths: index
            .iter()
            .map(|&i| map.paths.get(i).cloned().unwrap_or_default())
            .collect(),
        first,
        end,
        ..map.clone()
    }
}

/// The map without the items at `gone` (and what's in them), its folders' sizes reduced to match.
/// Returns the map itself, borrowed, when nothing in it is gone.
pub fn prune_usage<'a, S: BuildHasher>(map: &'a UsageMap, gone: &HashSet<String, S>) -> Cow<'a, UsageMap> {
    let mut place = vec![-1i32; map.count];
    let mut size = map.size.clone();
    let mut kept = 0usize;
    for i in 0..map.count {
        if i > 0 {
            let parent_kept = place.get(parent_at(map, i) as usize).is_some_and(|&p| p >= 0);
            let removed = map.paths.get(i).is_some_and(|p| gone.contains(p.as_str()));
            if !parent_kept || removed {
                // Only the topmost item removed takes its size off the folders above it.
                if parent_kept {
                    let off = size_at(map, i);
                    for p in ancestors(map, i) {
                        if let Some(s) = size.get_mut(p) {
                            *s -= off;
                        }
                    }
                }
                continue;
            }
        }
        place[i] = i32::try_from(kept).unwrap_or(i32::MAX);
        kept += 1;
    }
    if kept == map.count {
        Cow::Borrowed(map)
    } else {
        Cow::Owned(pick(map, &place, kept, &size))
    }
}

/// The part of `map` below its folder `node`, as a map of that folder (one level shallower).
/// `None` when `node` is not a node of the map.
#[must_use]
pub fn sub_usage(map: &UsageMap, node: usize) -> Option<UsageMap> {
    if node >= map.count {
        return None;
    }
    let mut place = vec![-1i32; map.count];
    place[node] = 0;
    let mut kept = 1usize;
    // Everything below a node comes after it.
    for i in node + 1..map.count {
        if place.get(parent_at(map, i) as usize).is_some_and(|&p| p >= 0) {
            place[i] = i32::try_from(kept).unwrap_or(i32::MAX);
            kept += 1;
        }
    }
    Some(UsageMap {
        path: map.paths.get(node).cloned().unwrap_or_default(),
        ..pick(map, &place, kept, &map.size)
    })
}

#[cfg(test)]
mod tests;
