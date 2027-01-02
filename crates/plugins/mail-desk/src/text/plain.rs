//! Plain texts: what one of them is made of, and the other way round.

use super::blocks::{Block, DEEPEST, Span};
use super::lines::{SIGNATURE, indented, unwrapped, width_of};
use super::links::with_links;
use glint_plugin::letters::{is_space, trimmed};

/// The lines of a text, whatever they end with: `split(/\r\n?|\n/)`.
pub fn any_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut left = Some(text);
    std::iter::from_fn(move || {
        let text = left?;
        let end = text.find(['\r', '\n']);
        left = end.and_then(|end| {
            let rest = text.get(end..)?;
            rest.strip_prefix("\r\n").or_else(|| rest.get(1..))
        });
        text.get(..end.unwrap_or(text.len()))
    })
}

/// What a plain text is made of. Its quotes begin with ">".
#[must_use]
pub fn read_plain(text: &str) -> Vec<Block> {
    read(&any_lines(text).collect::<Vec<_>>(), 0)
}

fn read(lines: &[&str], depth: usize) -> Vec<Block> {
    if depth == DEEPEST {
        return paragraphs_in(lines);
    }
    let mut blocks = Vec::new();
    for part in lines.chunk_by(|one, other| one.starts_with('>') == other.starts_with('>')) {
        if part.first().is_some_and(|line| line.starts_with('>')) {
            let inside: Vec<&str> = part.iter().map(|line| without_mark(line)).collect();
            blocks.push(Block::Quote(read(&inside, depth + 1)));
        } else {
            blocks.extend(paragraphs_in(part));
        }
    }
    blocks
}

fn without_mark(line: &str) -> &str {
    let rest = line.strip_prefix('>').unwrap_or(line);
    rest.strip_prefix(' ').unwrap_or(rest)
}

fn paragraphs_in(lines: &[&str]) -> Vec<Block> {
    let width = width_of(lines);
    let (mut blocks, mut paragraph) = (Vec::new(), Vec::new());
    for line in lines.iter().copied().chain([""]) {
        if !trimmed(line).is_empty() && line != SIGNATURE {
            paragraph.push(line);
            continue;
        }
        if !paragraph.is_empty() {
            blocks.push(paragraph_of(&paragraph, width));
        }
        if line == SIGNATURE {
            blocks.push(Block::Line);
        }
        paragraph.clear();
    }
    blocks
}

fn paragraph_of(lines: &[&str], width: usize) -> Block {
    // Two lines with gaps in them are a table that somebody made of spaces.
    if lines.iter().filter(|line| has_gap(line)).count() > 1 {
        return Block::Code(lines.join("\n"));
    }
    Block::Paragraph(with_links(&unwrapped(lines, width).join("\n")))
}

/// Whether three spaces or more stand between two other signs.
fn has_gap(line: &str) -> bool {
    let (mut spaces, mut is_behind) = (0, false);
    for sign in line.chars() {
        if sign == ' ' {
            spaces += 1;
        } else if is_space(sign) {
            (spaces, is_behind) = (0, false);
        } else {
            if is_behind && spaces >= 3 {
                return true;
            }
            (spaces, is_behind) = (0, true);
        }
    }
    false
}

/// The blocks as a plain text, with the addresses behind what leads to them.
#[must_use]
pub fn write_plain(blocks: &[Block]) -> String {
    let texts = blocks.iter().map(plain_of).filter(|text| !text.is_empty());
    texts.collect::<Vec<_>>().join("\n\n")
}

fn plain_of(block: &Block) -> String {
    let said = |spans: &[Span]| spans.iter().map(with_address).collect::<String>();
    match block {
        Block::Paragraph(spans) | Block::Heading { spans, .. } => said(spans),
        Block::Quote(blocks) => indented(&write_plain(blocks), "> ", "> "),
        Block::Table(rows) => {
            let rows = rows.iter().map(|cells| {
                let cells = cells.iter().map(|spans| said(spans));
                cells.collect::<Vec<_>>().join("\t")
            });
            rows.collect::<Vec<_>>().join("\n")
        }
        Block::List { first, items } => {
            let points = items.iter().enumerate().map(|(number, item)| {
                let mark = first.map_or_else(|| "- ".to_owned(), |first| format!("{}. ", first as usize + number));
                indented(&write_plain(item), &mark, "  ")
            });
            points.collect::<Vec<_>>().join("\n")
        }
        Block::Code(text) => text.clone(),
        Block::Line => "-".repeat(40),
        Block::Picture(shown) if shown.alt.is_empty() => String::new(),
        Block::Picture(shown) => format!("[{}]", shown.alt),
    }
}

/// "Our offer <https://example.com/offer>", but an address that leads to itself stands there once.
fn with_address(Span { text, look }: &Span) -> String {
    let words = trimmed(text);
    match look.link.as_deref() {
        Some(link) if !link.is_empty() && !words.is_empty() && bare(words) != bare(link) => format!("{text} <{link}>"),
        _ => text.clone(),
    }
}

/// An address without what it begins with, and without a "/" at its end.
fn bare(address: &str) -> &str {
    let without = |begin: &str| {
        let own = address.get(..begin.len())?;
        own.eq_ignore_ascii_case(begin)
            .then(|| address.get(begin.len()..))
            .flatten()
    };
    let rest = ["https://", "http://", "mailto:"]
        .into_iter()
        .find_map(without)
        .unwrap_or(address);
    rest.strip_suffix('/').unwrap_or(rest)
}
