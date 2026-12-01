//! The comparison as the view needs it: change blocks, visible rows, find, drawn lines and byte rows.

use super::{BYTES_ROW, CONTEXT_LINES, MAX_SHOWN_CHARS};
use glint_core::filediff::TextCompare;
use glint_model::hex::{byte_char, hex};
use std::collections::HashSet;
use std::ops::Range;

// ---- The comparison as the view needs it -----------------------------------------------------------------

/// A contiguous run of changed rows, with the lines each side holds in it (`ChangeBlock`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeBlock {
    /// Rows `[start_row, end_row)` of the comparison.
    pub start_row: usize,
    pub end_row: usize,
    /// Lines `[start, end)` of the left file the block covers, or where it would go in (an empty range).
    pub left_range: (usize, usize),
    /// The same for the right file.
    pub right_range: (usize, usize),
}

/// A comparison with what is worked out from it once, in the background: the change blocks and which block
/// each row is in.
#[derive(Debug)]
pub struct Analysis {
    pub compare: TextCompare,
    pub blocks: Vec<ChangeBlock>,
    /// The block of each row, `u32::MAX` for an unchanged row.
    row_block: Vec<u32>,
    /// Changed lines on the left and on the right.
    pub removed: usize,
    pub added: usize,
}

impl Analysis {
    /// Works out the blocks of `compare`.
    pub fn of(compare: TextCompare) -> Self {
        let blocks = change_blocks(&compare);
        let mut row_block = vec![u32::MAX; compare.rows.len()];
        for (index, block) in blocks.iter().enumerate() {
            let index = u32::try_from(index).unwrap_or(u32::MAX - 1);
            if let Some(rows) = row_block.get_mut(block.start_row..block.end_row) {
                rows.fill(index);
            }
        }
        Self {
            removed: compare.left_changes.len(),
            added: compare.right_changes.len(),
            compare,
            blocks,
            row_block,
        }
    }

    /// The block row `row` is in, if it is a changed row.
    pub fn block_of(&self, row: usize) -> Option<usize> {
        self.row_block
            .get(row)
            .copied()
            .filter(|&b| b != u32::MAX)
            .and_then(|b| usize::try_from(b).ok())
    }

    /// The lines of one side (0 left, 1 right).
    pub fn lines(&self, side: usize) -> &[String] {
        if side == 0 {
            &self.compare.left
        } else {
            &self.compare.right
        }
    }

    /// What changed in line `line` of `side`, as UTF-16 ranges; `None` when the line is unchanged and an empty
    /// list when the whole line is.
    pub fn changes(&self, side: usize, line: usize) -> Option<&Vec<[u32; 2]>> {
        let line = u32::try_from(line).ok()?;
        if side == 0 {
            self.compare.left_changes.get(&line)
        } else {
            self.compare.right_changes.get(&line)
        }
    }
}

fn row_is_changed(compare: &TextCompare, [l, r]: [Option<u32>; 2]) -> bool {
    l.is_some_and(|l| compare.left_changes.contains_key(&l))
        || r.is_some_and(|r| compare.right_changes.contains_key(&r))
}

/// Where lines of `side` would go in at row `start_row`: after the last line that side has before
/// it.
fn insertion_point(rows: &[[Option<u32>; 2]], start_row: usize, side: usize) -> usize {
    rows.get(..start_row)
        .unwrap_or(rows)
        .iter()
        .rev()
        .find_map(|row| row[side])
        .map_or(0, |n| n as usize + 1)
}

/// The contiguous changed blocks with their line ranges on each side (`blocks`).
pub fn change_blocks(compare: &TextCompare) -> Vec<ChangeBlock> {
    let rows = &compare.rows;
    let mut list = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if !row_is_changed(compare, rows[i]) {
            i += 1;
            continue;
        }
        let start_row = i;
        let mut spans: [Option<(usize, usize)>; 2] = [None, None];
        while i < rows.len() && row_is_changed(compare, rows[i]) {
            for (side, span) in spans.iter_mut().enumerate() {
                if let Some(line) = rows[i][side] {
                    let (min, max) = (line as usize, line as usize + 1);
                    *span = Some(span.map_or((min, max), |(lo, hi)| (lo.min(min), hi.max(max))));
                }
            }
            i += 1;
        }
        let range = |side: usize| {
            spans[side].unwrap_or_else(|| {
                let at = insertion_point(rows, start_row, side);
                (at, at)
            })
        };
        list.push(ChangeBlock {
            start_row,
            end_row: i,
            left_range: range(0),
            right_range: range(1),
        });
    }
    list
}

/// Which rows are shown (`RowFilter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowFilter {
    All,
    /// The changes with three lines around each.
    Context,
    /// The changes alone.
    Diffs,
}

/// A line of the list: a row, or a fold of unchanged rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Row { row: usize, block: Option<usize> },
    Fold { start: usize, end: usize, count: usize },
}

/// The list's lines for `filter`, with the folds in `expanded` (keyed by their first row) opened.
pub fn visible_items(analysis: &Analysis, filter: RowFilter, expanded: &HashSet<usize>) -> Vec<Item> {
    let total = analysis.compare.rows.len();
    let row_item = |row: usize| Item::Row {
        row,
        block: analysis.block_of(row),
    };
    match filter {
        RowFilter::All => (0..total).map(row_item).collect(),
        RowFilter::Diffs => (0..total)
            .filter(|&row| analysis.block_of(row).is_some())
            .map(row_item)
            .collect(),
        RowFilter::Context => {
            let mut keep = vec![false; total];
            for block in &analysis.blocks {
                let from = block.start_row.saturating_sub(CONTEXT_LINES);
                let to = (block.end_row + CONTEXT_LINES).min(total);
                if let Some(range) = keep.get_mut(from..to) {
                    range.fill(true);
                }
            }
            let mut out = Vec::new();
            let mut row = 0;
            while row < total {
                if keep[row] {
                    out.push(row_item(row));
                    row += 1;
                    continue;
                }
                let start = row;
                while row < total && !keep[row] {
                    row += 1;
                }
                let count = row - start;
                if count <= 1 || expanded.contains(&start) {
                    out.extend((start..row).map(|k| Item::Row { row: k, block: None }));
                } else {
                    out.push(Item::Fold { start, end: row, count });
                }
            }
            out
        }
    }
}

/// The index in `items` of the row `row`, if it is shown.
pub fn visible_index_of(items: &[Item], row: usize) -> Option<usize> {
    let first = |item: &Item| match *item {
        Item::Row { row, .. } => row,
        Item::Fold { start, .. } => start,
    };
    let at = items.partition_point(|item| first(item) < row);
    match items.get(at) {
        Some(Item::Row { row: found, .. }) if *found == row => Some(at),
        _ => None,
    }
}

/// The rows where either side has `query` in its line, ignoring case.
pub fn matching_rows(compare: &TextCompare, query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    let needle = query.to_lowercase();
    let has = |lines: &[String], line: Option<u32>| {
        line.and_then(|n| lines.get(n as usize))
            .is_some_and(|text| text.to_lowercase().contains(&needle))
    };
    compare
        .rows
        .iter()
        .enumerate()
        .filter(|(_, [l, r])| has(&compare.left, *l) || has(&compare.right, *r))
        .map(|(row, _)| row)
        .collect()
}

/// Where `query` is in `text`, ignoring case: UTF-8 byte ranges in `text`, in order and not overlapping.
pub fn find_spans_in_line(text: &str, query: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = query.to_lowercase().chars().collect();
    if needle.is_empty() {
        return Vec::new();
    }
    // Each character of the lowercased text, with where in `text` it came from.
    let mut hay: Vec<(char, usize, usize)> = Vec::new();
    for (start, ch) in text.char_indices() {
        let end = start + ch.len_utf8();
        hay.extend(ch.to_lowercase().map(|low| (low, start, end)));
    }
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    while at + needle.len() <= hay.len() {
        if hay[at..at + needle.len()]
            .iter()
            .map(|h| h.0)
            .eq(needle.iter().copied())
        {
            let range = hay[at].1..hay[at + needle.len() - 1].2;
            // A match that shares a character with the last one (a letter that lowercases to two) is one mark.
            match out.last_mut() {
                Some(last) if last.end > range.start => last.end = last.end.max(range.end),
                _ => out.push(range),
            }
            at += needle.len();
        } else {
            at += 1;
        }
    }
    out
}

// ---- A line as it is drawn -------------------------------------------------------------------------------

/// A line ready to draw: tabs spread to tab stops of four, a very long line cut, and the way from the positions the
/// comparison gives (UTF-16 units) and the ones the search gives (bytes of the original) to bytes of what is drawn,
/// which is what GPUI's text runs count.
pub struct Shaped {
    pub text: String,
    /// At every character boundary of the original: its UTF-16 offset, its byte offset, its byte offset drawn.
    bounds: Vec<(u32, usize, usize)>,
    /// Where drawing stops (before the ellipsis of a cut line).
    limit: usize,
}

impl Shaped {
    /// Shapes `text`.
    pub fn new(text: &str) -> Self {
        let mut out = String::with_capacity(text.len());
        let mut bounds = Vec::with_capacity(text.len() + 1);
        let (mut utf16, mut column) = (0u32, 0usize);
        let mut limit = None;
        for (n, (byte, ch)) in text.char_indices().enumerate() {
            if n >= MAX_SHOWN_CHARS {
                limit = Some(out.len());
                out.push('…');
                break;
            }
            bounds.push((utf16, byte, out.len()));
            if ch == '\t' {
                let spaces = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            } else {
                out.push(ch);
                column += 1;
            }
            utf16 += u32::try_from(ch.len_utf16()).unwrap_or(1);
        }
        let limit = match limit {
            Some(limit) => limit,
            None => {
                bounds.push((utf16, text.len(), out.len()));
                out.len()
            }
        };
        Self {
            text: out,
            bounds,
            limit,
        }
    }

    /// The drawn byte of the first character boundary at or after UTF-16 offset `at`.
    pub fn offset_from_utf16(&self, at: u32) -> usize {
        let i = self.bounds.partition_point(|b| b.0 < at);
        self.bounds.get(i).map_or(self.limit, |b| b.2.min(self.limit))
    }

    /// The drawn byte of the first character boundary at or after byte `at` of the original.
    pub fn offset_from_byte(&self, at: usize) -> usize {
        let i = self.bounds.partition_point(|b| b.1 < at);
        self.bounds.get(i).map_or(self.limit, |b| b.2.min(self.limit))
    }
}

/// How a run of a line is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// What changed in the line.
    Change,
    /// A hit of the find box (drawn over a change).
    Find,
}

/// The marked runs of a drawn line, in order and not overlapping: `changes` (UTF-16 ranges from the comparison; an end
/// before its start or past the line is cut to it) and `finds` (byte ranges of the original), where a find wins over a
/// change.
pub fn marks(shaped: &Shaped, changes: &[[u32; 2]], finds: &[Range<usize>]) -> Vec<(Range<usize>, Mark)> {
    let change_ranges: Vec<Range<usize>> = changes
        .iter()
        .map(|[s, e]| shaped.offset_from_utf16(*s)..shaped.offset_from_utf16(*e))
        .filter(|r| r.start < r.end)
        .collect();
    let find_ranges: Vec<Range<usize>> = finds
        .iter()
        .map(|r| shaped.offset_from_byte(r.start)..shaped.offset_from_byte(r.end))
        .filter(|r| r.start < r.end)
        .collect();
    let mut edges: Vec<usize> = change_ranges
        .iter()
        .chain(&find_ranges)
        .flat_map(|r| [r.start, r.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let covers = |ranges: &[Range<usize>], at: usize| ranges.iter().any(|r| r.start <= at && at < r.end);
    let mut out: Vec<(Range<usize>, Mark)> = Vec::new();
    for pair in edges.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let mark = if covers(&find_ranges, from) {
            Mark::Find
        } else if covers(&change_ranges, from) {
            Mark::Change
        } else {
            continue;
        };
        match out.last_mut() {
            Some((last, kind)) if last.end == from && *kind == mark => last.end = to,
            _ => out.push((from..to, mark)),
        }
    }
    out
}

// ---- How the text is cut up for the bytes view -----------------------------------------------------------------

/// One side of a row of bytes: the hex cells (a space between, and one more after the eighth) and the
/// characters, each with its byte's range in them, and whether it differs from the other side.
pub struct ByteRow {
    pub cells: String,
    pub cell_ranges: Vec<Range<usize>>,
    pub chars: String,
    pub char_ranges: Vec<Range<usize>>,
}

/// The text of `row` (the bytes there are, up to 16) for one side; missing bytes are blanks.
pub fn byte_row(row: &[u8]) -> ByteRow {
    let mut cells = String::new();
    let mut cell_ranges = Vec::new();
    let mut chars = String::new();
    let mut char_ranges = Vec::new();
    for k in 0..BYTES_ROW as usize {
        if k == 8 {
            cells.push(' ');
        }
        match row.get(k) {
            Some(&byte) => {
                let start = cells.len();
                cells.push_str(&hex(u64::from(byte), 2));
                cell_ranges.push(start..cells.len());
                let start = chars.len();
                chars.push(byte_char(byte));
                char_ranges.push(start..chars.len());
            }
            None => {
                cells.push_str("  ");
                chars.push(' ');
            }
        }
        if k + 1 < BYTES_ROW as usize {
            cells.push(' ');
        }
    }
    ByteRow {
        cells,
        cell_ranges,
        chars,
        char_ranges,
    }
}

/// Which bytes of `mine` differ from `other` at the same place (`differs`): all of them where the other side
/// has none.
pub fn differing(mine: &[u8], other: &[u8]) -> Vec<bool> {
    mine.iter()
        .enumerate()
        .map(|(k, byte)| other.get(k).is_none_or(|o| o != byte))
        .collect()
}
