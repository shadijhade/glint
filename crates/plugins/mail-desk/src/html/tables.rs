//! The tables in HTML. Most of those in mail only put things beside one another, and few have data in them.

use super::read::Around;
use super::seen::{Seen, parts_of};
use super::tree::Node;
use crate::text::blocks::{Block, Span, spans_in, words_of};
use glint_num::saturating_usize;
use glint_plugin::js;

struct Cell {
    blocks: Vec<Block>,
    is_head: bool,
    /// Over how many columns and rows it goes.
    columns: usize,
    rows: usize,
}

/// What a table with this in it says.
pub(super) fn table_in(children: &[Node], around: &Around<'_>) -> Vec<Block> {
    let mut found = Vec::new();
    add_rows(children, &mut found);
    let rows = found.into_iter().map(|row| {
        let cells = parts_of(row.children, &["td", "th"]).map(|cell| Cell {
            blocks: around.blocks_of_part(cell),
            is_head: cell.name == "th",
            columns: count_in(cell, "colspan"),
            rows: count_in(cell, "rowspan"),
        });
        cells.collect::<Vec<Cell>>()
    });
    let rows: Vec<Vec<Cell>> = rows.collect();
    // What stands alone above all columns is a title.
    let begin = rows.iter().position(|cells| cells.len() > 1);
    let (titles, data) = rows.split_at(begin.unwrap_or(rows.len()));
    let mut blocks: Vec<Block> = titles.iter().flat_map(|cells| beside_one_another(cells)).collect();
    if begin.is_some() && is_data(data) {
        blocks.push(data_in(data));
    } else {
        blocks.extend(data.iter().flat_map(|cells| beside_one_another(cells)));
    }
    blocks
}

fn add_rows<'a>(children: &'a [Node], rows: &mut Vec<Seen<'a>>) {
    for row in parts_of(children, &["tr", "thead", "tbody", "tfoot", "form"]) {
        if row.name == "tr" {
            rows.push(row);
        } else {
            add_rows(row.children, rows);
        }
    }
}

/// A table with data hardly ever has more, and a page has no room for them.
const MOST_COLUMNS: usize = 12;

fn count_in(cell: Seen<'_>, name: &str) -> usize {
    let count = cell.attributes.get(name).map_or(1.0, js::number);
    // What is no number counts as one, as does none.
    let count = if count.is_nan() { 1 } else { saturating_usize(count) };
    count.clamp(1, MOST_COLUMNS)
}

/// How many letters a cell with data has at most.
const LONGEST: usize = 200;

/// Whether the rows have short texts in columns.
fn is_data(rows: &[Vec<Cell>]) -> bool {
    let is_short = |cell: &Cell| {
        let is_text = match cell.blocks.as_slice() {
            [] => true,
            [Block::Paragraph(spans)] => js::length(&words_of(spans)) <= LONGEST,
            _ => false,
        };
        cell.rows == 1 && is_text
    };
    let is_full = |cells: &&Vec<Cell>| cells.iter().filter(|cell| !cell.blocks.is_empty()).count() > 1;
    rows.iter().filter(is_full).count() > 1
        && rows
            .iter()
            .all(|cells| cells.len() <= MOST_COLUMNS && cells.iter().all(is_short))
}

fn data_in(rows: &[Vec<Cell>]) -> Block {
    let full: Vec<Vec<Vec<Span>>> = rows
        .iter()
        .map(|cells| {
            let with_room = |cell: &Cell| {
                let nothing = std::iter::repeat_n(Vec::new(), cell.columns - 1);
                std::iter::once(spans_in(&cell.blocks)).chain(nothing)
            };
            cells.iter().flat_map(with_room).collect()
        })
        .collect();
    let width = full.iter().map(Vec::len).max().unwrap_or(0);
    // A column in which there is never anything only makes room.
    let is_used = |at: &usize| {
        full.iter()
            .any(|cells| cells.get(*at).is_some_and(|cell| !cell.is_empty()))
    };
    let used: Vec<usize> = (0..width).filter(is_used).collect();
    let cell_at = |cells: &[Vec<Span>], at: usize| cells.get(at).cloned().unwrap_or_default();
    let table = full
        .iter()
        .map(|cells| used.iter().map(|at| cell_at(cells, *at)).collect());
    let table: Vec<Vec<Vec<Span>>> = table.collect();
    // Two columns without a head have what something is in the first one, and its value beside it.
    if used.len() > 2 || rows.first().is_some_and(|cells| cells.iter().any(|cell| cell.is_head)) {
        return Block::Table(table);
    }
    let mut spans = Vec::new();
    for (number, cells) in table.iter().enumerate() {
        if number > 0 {
            spans.push(Span::plain("\n"));
        }
        spans.extend(cell_at(cells, 0));
        spans.push(Span::plain(" "));
        spans.extend(cell_at(cells, 1));
    }
    Block::Paragraph(spans)
}

/// The longest row that stays in one line.
const SHORT: usize = 80;

/// What is in a row that has no data. Short texts in it, as the links above a newsletter, stay beside one another.
fn beside_one_another(cells: &[Cell]) -> Vec<Block> {
    let full: Vec<&[Block]> = cells
        .iter()
        .map(|cell| cell.blocks.as_slice())
        .filter(|blocks| !blocks.is_empty())
        .collect();
    let spans = full.iter().map(|blocks| match blocks {
        [Block::Paragraph(spans)] if !spans.is_empty() && !words_of(spans).contains('\n') => Some(spans),
        _ => None,
    });
    let spans: Option<Vec<&Vec<Span>>> = spans.collect();
    let is_short =
        |spans: &Vec<&Vec<Span>>| spans.iter().map(|spans| js::length(&words_of(spans))).sum::<usize>() <= SHORT;
    let Some(spans) = spans.filter(is_short).filter(|spans| spans.len() > 1) else {
        return full.concat();
    };
    let mut line = Vec::new();
    for (number, spans) in spans.into_iter().enumerate() {
        if number > 0 {
            line.push(Span::plain("\u{2003}"));
        }
        line.extend_from_slice(spans);
    }
    vec![Block::Paragraph(line)]
}
