//! The hex view's rows as text. A row is made once and kept while it is drawn, as the same rows are on screen at every
//! frame of a moving selection or a hover.

use glint_model::hex::{ByteClass, byte_char, byte_class, hex};
use gpui_kit::SharedString;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// The most rows kept: several screens of them.
const KEPT_ROWS: usize = 512;

/// A part of a text (a UTF-8 byte range) and the class its color is of.
pub(super) type Run = (Range<usize>, ByteClass);

/// A row of bytes as the text drawn, and which parts of it are which class: neighbours of one class are one run.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct RowText {
    /// The offset: eight hex digits.
    pub(super) offset: SharedString,
    /// The bytes in hex, a space after each, and one more after the eighth; missing bytes as blanks.
    pub(super) hex: SharedString,
    pub(super) hex_runs: Vec<Run>,
    /// The bytes as characters, one each (`byte_char`).
    pub(super) chars: SharedString,
    pub(super) char_runs: Vec<Run>,
    /// What the row is called: its offset and its bytes in hex.
    pub(super) label: SharedString,
}

impl RowText {
    /// The text of the row starting at `offset`: `cols` bytes wide, `bytes` holding the ones there are.
    pub(super) fn new(offset: u64, bytes: &[u8], cols: usize) -> RowText {
        let bytes = &bytes[..bytes.len().min(cols)];
        let offset = hex(offset, 8);
        let mut label = format!("{offset}:");
        let (mut hex_text, mut chars) = (String::with_capacity(cols * 3), String::with_capacity(cols * 3));
        let (mut hex_runs, mut char_runs) = (Vec::new(), Vec::new());
        for (k, &byte) in bytes.iter().enumerate() {
            let (digits, class) = (digits(byte), byte_class(byte));
            label.push(' ');
            label.extend(digits);
            pad_to(&mut hex_text, hex_at(k).start);
            hex_text.extend(digits);
            run_to(&mut hex_runs, hex_text.len(), class);
            chars.push(byte_char(byte));
            run_to(&mut char_runs, chars.len(), class);
        }
        if let Some(last) = cols.checked_sub(1) {
            pad_to(&mut hex_text, hex_at(last).end);
        }
        RowText {
            offset: offset.into(),
            hex: hex_text.into(),
            hex_runs,
            chars: chars.into(),
            char_runs,
            label: label.into(),
        }
    }

    /// Where byte `k`'s character is in `chars`.
    pub(super) fn char_at(&self, k: usize) -> Range<usize> {
        self.chars
            .char_indices()
            .nth(k)
            .map_or(0..0, |(at, c)| at..at + c.len_utf8())
    }
}

/// Where byte `k`'s two digits are in a row's hex text.
pub(super) fn hex_at(k: usize) -> Range<usize> {
    let start = k * 3 + usize::from(k >= 8);
    start..start + 2
}

/// Which byte of a row a character of its hex text belongs to (the gap before the ninth goes to the eighth).
pub(super) fn byte_of_hex_char(index: usize) -> usize {
    let index = if index >= 24 { index.saturating_sub(1) } else { index };
    index / 3
}

/// A byte as two hex digits.
fn digits(byte: u8) -> [char; 2] {
    [byte >> 4, byte & 0xF].map(|half| char::from(b"0123456789ABCDEF"[usize::from(half)]))
}

fn pad_to(text: &mut String, len: usize) {
    while text.len() < len {
        text.push(' ');
    }
}

/// Takes the last run on to `end` when it is of this class, or begins the next one after it. What is between two bytes
/// goes with the later one; it is blank, so its color isn't seen.
fn run_to(runs: &mut Vec<Run>, end: usize, class: ByteClass) {
    match runs.last_mut() {
        Some((range, last)) if *last == class => range.end = end,
        last => {
            let start = last.map_or(0, |(range, _)| range.end);
            runs.push((start..end, class));
        }
    }
}

/// The rows drawn lately, by their offset.
#[derive(Default)]
pub(super) struct Rows {
    /// How many bytes wide they are.
    cols: usize,
    made: HashMap<u64, Rc<RowText>>,
}

impl Rows {
    /// The row of `bytes` that starts at `offset`, `cols` bytes wide.
    pub(super) fn row(&mut self, offset: u64, bytes: &[u8], cols: usize) -> Rc<RowText> {
        if self.cols != cols {
            self.forget();
            self.cols = cols;
        }
        if let Some(row) = self.made.get(&offset) {
            return row.clone();
        }
        if self.made.len() == KEPT_ROWS {
            self.forget();
        }
        let row = Rc::new(RowText::new(offset, bytes, cols));
        self.made.insert(offset, row.clone());
        row
    }

    /// Forgets them all: the file was read again, and may have changed.
    pub(super) fn forget(&mut self) {
        self.made.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::cut::Cut;

    #[test]
    fn a_row_is_offset_hex_and_characters_in_hexyls_classes() {
        let row = RowText::new(0x1F00, b"Hi\0\x01 \xFF", 16);
        assert_eq!(row.offset, "00001F00");
        assert_eq!(row.label, "00001F00: 48 69 00 01 20 FF");
        // Three characters a byte, one more between the eighth and ninth, none after the last.
        assert_eq!(row.hex.len(), 48);
        assert!(row.hex.starts_with("48 69 00 01 20 FF "));
        assert_eq!(row.chars, "Hi⋄• ×");
        let pieces = |text: &str, runs: &[Run]| -> Vec<(String, ByteClass)> {
            runs.iter()
                .map(|(range, class)| (text.cut(range.clone()).trim_start().to_string(), *class))
                .collect()
        };
        let classes = [
            ByteClass::Text,
            ByteClass::Null,
            ByteClass::Control,
            ByteClass::Space,
            ByteClass::High,
        ];
        let runs = |pieces: [&str; 5]| -> Vec<(String, ByteClass)> {
            pieces.into_iter().map(str::to_string).zip(classes).collect()
        };
        assert_eq!(
            pieces(&row.hex, &row.hex_runs),
            runs(["48 69", "00", "01", "20", "FF"]),
            "the two letters are one run"
        );
        assert_eq!(pieces(&row.chars, &row.char_runs), runs(["Hi", "⋄", "•", "", "×"]));
        // ⋄ and • are three bytes of the text each, so the space is at 8.
        assert_eq!([2, 4, 5].map(|k| row.char_at(k)), [2..5, 8..9, 9..11]);
        assert_eq!(row.char_at(6), 0..0, "no such byte");
        // Eight to a row, when the pane is narrow: no gap in the middle.
        let narrow = RowText::new(0, &[1, 2, 3, 4, 5, 6, 7, 8], 8);
        assert_eq!(narrow.hex, "01 02 03 04 05 06 07 08");
        assert_eq!(narrow.hex_runs, [(0..23, ByteClass::Control)]);
        // A whitespace byte other than the space shows as an underscore, as hexyl draws it.
        assert_eq!(RowText::new(0, b"\n", 8).chars, "_");
    }

    #[test]
    fn a_row_of_every_byte_has_it_in_hex_where_it_is_looked_for() {
        for start in (0..=u8::MAX).step_by(16) {
            let bytes: Vec<u8> = (start..=start + 15).collect();
            let row = RowText::new(u64::from(start), &bytes, 16);
            for (k, &byte) in bytes.iter().enumerate() {
                assert_eq!(row.hex.cut(hex_at(k)), hex(u64::from(byte), 2));
                assert_eq!(row.chars.cut(row.char_at(k)), byte_char(byte).to_string());
            }
        }
    }

    #[test]
    fn a_click_on_the_hex_text_finds_its_byte() {
        for (character, byte) in [
            (0, 0),
            (1, 0),
            (2, 0),
            (3, 1),
            (23, 7),
            (24, 7),
            (25, 8),
            (26, 8),
            (28, 9),
            (46, 15),
        ] {
            assert_eq!(byte_of_hex_char(character), byte, "character {character}");
        }
        for k in 0..16 {
            assert!(hex_at(k).all(|character| byte_of_hex_char(character) == k), "byte {k}");
        }
    }

    #[test]
    fn rows_are_made_once_for_a_width_and_no_more_are_kept_than_a_few_screens() {
        let mut rows = Rows::default();
        let first = rows.row(0, &[1; 16], 16);
        assert!(Rc::ptr_eq(&first, &rows.row(0, &[1; 16], 16)));
        assert_eq!(rows.row(0, &[1; 8], 8).hex.len(), 23, "a narrower row is another one");
        rows.forget();
        assert_eq!(rows.row(0, &[2; 8], 8).chars, "••••••••");
        for offset in 0..10_000 {
            rows.row(offset * 8, &[0; 8], 8);
            assert!(rows.made.len() <= KEPT_ROWS);
        }
        assert!(Rc::ptr_eq(&rows.row(79_992, &[0; 8], 8), &rows.row(79_992, &[0; 8], 8)));
    }
}
