//! Writes a text as Markdown for a page. What a stranger wrote is escaped, so that it means only itself.

use super::blocks::{Block, Look, Shown, Span};
use super::lines::indented;
use crate::bytes::names::revealed;
use glint_plugin::letters::{is_sign, is_space, trimmed};

/// Markdown has no pictures on a page, so they stand between the texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Some of the text.
    Text(String),
    /// A picture.
    Picture(Shown),
}

/// The most bytes that are put into one text. Glint lets one of more than 16 KB scroll by itself, apart from the page.
const MOST: usize = 14_000;

/// The texts and pictures of the blocks, in their order.
#[must_use]
pub fn pieces_of(blocks: &[Block]) -> Vec<Piece> {
    let (mut pieces, mut text) = (Vec::new(), String::new());
    // A text can be there that says nothing.
    let (mut size, mut is_begun) = (0, false);
    let finish = |pieces: &mut Vec<Piece>, text: &mut String, is_begun: &mut bool| {
        if std::mem::take(is_begun) {
            pieces.push(Piece::Text(std::mem::take(text)));
        }
    };
    for piece in blocks.iter().flat_map(pieces_in) {
        match piece {
            Piece::Text(more) => {
                let added = more.len() + 2;
                if size + added > MOST {
                    finish(&mut pieces, &mut text, &mut is_begun);
                    size = 0;
                }
                if is_begun {
                    text.push_str("\n\n");
                }
                (is_begun, size) = (true, size + added);
                text.push_str(&more);
            }
            Piece::Picture(_) => {
                finish(&mut pieces, &mut text, &mut is_begun);
                size = 0;
                pieces.push(piece);
            }
        }
    }
    finish(&mut pieces, &mut text, &mut is_begun);
    pieces
}

fn pieces_in(block: &Block) -> Vec<Piece> {
    let text = match block {
        Block::Picture(shown) => return vec![Piece::Picture(shown.clone())],
        Block::Quote(blocks) => {
            let pieces = pieces_of(blocks).into_iter().map(|piece| match piece {
                Piece::Text(text) => Piece::Text(indented(&text, "> ", "> ")),
                picture @ Piece::Picture(_) => picture,
            });
            return pieces.collect();
        }
        Block::List { first, items } => return list_of(items, *first),
        Block::Paragraph(spans) => inline(spans),
        // The page has a title already, and what is in the text stands below it.
        Block::Heading { level, spans } => format!("{} {}", "#".repeat((level + 2).min(6)), in_one_line(spans)),
        Block::Table(rows) => table_of(rows),
        Block::Code(text) => fenced(&revealed(text)),
        Block::Line => "---".to_owned(),
    };
    vec![Piece::Text(text)]
}

fn list_of(items: &[Vec<Block>], first: Option<u32>) -> Vec<Piece> {
    let (mut points, mut pictures) = (Vec::new(), Vec::new());
    for (number, item) in items.iter().enumerate() {
        let mark = first.map_or_else(|| "- ".to_owned(), |first| format!("{}. ", first as usize + number));
        let mut texts = Vec::new();
        for piece in pieces_of(item) {
            match piece {
                Piece::Text(text) => texts.push(text),
                picture @ Piece::Picture(_) => pictures.push(picture),
            }
        }
        points.push(indented(&texts.join("\n\n"), &mark, &" ".repeat(mark.len())));
    }
    std::iter::once(Piece::Text(points.join("\n")))
        .chain(pictures)
        .collect()
}

fn table_of(rows: &[Vec<Vec<Span>>]) -> String {
    let mut lines = rows.iter().map(|cells| {
        let cells: Vec<String> = cells.iter().map(|spans| in_one_line(spans)).collect();
        format!("| {} |", cells.join(" | "))
    });
    let head = lines.next().unwrap_or_default();
    let border = format!("|{}", " --- |".repeat(rows.first().map_or(0, Vec::len)));
    [head, border].into_iter().chain(lines).collect::<Vec<_>>().join("\n")
}

fn in_one_line(spans: &[Span]) -> String {
    let spans: Vec<Span> = spans
        .iter()
        .map(|span| Span {
            text: span.text.replace('\n', " "),
            look: span.look.clone(),
        })
        .collect();
    inline(&spans)
}

fn inline(spans: &[Span]) -> String {
    let (mut all, mut last) = (String::new(), None);
    for (number, Span { text, look }) in spans.iter().enumerate() {
        let words = trimmed(text);
        let begin = if words.is_empty() {
            0
        } else {
            text.len() - text.trim_start_matches(is_space).len()
        };
        let before = text.get(..begin).unwrap_or_default();
        let after = text.get(begin + words.len()..).unwrap_or_default();
        let next = if after.is_empty() {
            spans.get(number + 1).map_or("", |span| &span.text)
        } else {
            after
        };
        let link = look.link.as_deref().filter(|link| !link.is_empty());
        let marks = if link.is_some() || can_mark(before.chars().next_back().or(last), words, next) {
            marks_of(look)
        } else {
            String::new()
        };
        let inside = if look.is_code {
            in_ticks(&revealed(words))
        } else {
            escaped(words)
        };
        let inside = format!("{marks}{inside}{}", marks.chars().rev().collect::<String>());
        let part = match link {
            Some(link) if !words.is_empty() => format!("[{inside}](<{link}>)"),
            _ => inside,
        };
        all.push_str(&escaped(before));
        let own = if words.is_empty() {
            None
        } else {
            part.chars().next_back()
        };
        if !words.is_empty() {
            all.push_str(&part);
        }
        all.push_str(&escaped(after));
        last = after
            .chars()
            .next_back()
            .or(own)
            .or_else(|| before.chars().next_back())
            .or(last);
    }
    all.replace('\n', "\\\n")
}

fn marks_of(look: &Look) -> String {
    let marks = [(look.is_struck, "~~"), (look.is_bold, "**"), (look.is_italic, "*")];
    marks.iter().filter(|(is, _)| *is).map(|(_, mark)| *mark).collect()
}

/// Whether Markdown takes stars around the `words` for marks and not for stars, with this before and behind them.
fn can_mark(before: Option<char>, words: &str, after: &str) -> bool {
    // Of a picture as 😀 only the whole is a sign, and here stands the last half of it.
    let ends_in_sign = |sign: char| sign.len_utf16() == 1 && is_sign(sign);
    let opens = before.is_none_or(|before| {
        let is_before = ends_in_sign(before) || !words.starts_with(is_sign);
        is_space(before) || (!matches!(before, '*' | '~') && is_before)
    });
    let closes = after.is_empty() || after.starts_with(is_space) || after.starts_with(is_sign);
    opens && (closes || !words.ends_with(ends_in_sign))
}

/// All signs are escaped, whether Markdown has a meaning for them or not.
fn escaped(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for sign in revealed(text).chars() {
        if sign.is_ascii_punctuation() {
            written.push('\\');
        }
        written.push(sign);
    }
    written
}

fn in_ticks(text: &str) -> String {
    let ticks = "`".repeat(longest_run(text) + 1);
    format!("{ticks} {} {ticks}", text.replace('\n', " "))
}

/// A text as it is, between fences that are longer than any in it.
fn fenced(text: &str) -> String {
    let fence = "`".repeat((longest_run(text) + 1).max(3));
    format!("{fence}\n{text}\n{fence}")
}

/// How many backticks there are in the longest run of them.
fn longest_run(text: &str) -> usize {
    text.split(|sign| sign != '`').map(str::len).max().unwrap_or(0)
}
