//! An import's journal read back for taking it back, a part at a time: one take back reads at most [`MAX`] bytes of
//! it, and the lines past that stay in the journal for the next.

#![deny(clippy::indexing_slicing)]

use glint_model::marks::lines::LEDGER_MAX_BYTES;
use glint_model::marks::{LedgerRead, Line, ledger_key, read_ledger};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The most of a journal one take back reads.
pub(super) const MAX: usize = LEDGER_MAX_BYTES;

/// A journal as one take back reads it.
pub(super) struct Part {
    /// The journal's own first line, which says what the import was. None when its first line is an item's.
    pub(super) head: Option<String>,
    /// The items read, but for those a later line of the journal names, as the later of two lines for an item stands.
    pub(super) lines: Vec<Line>,
    /// Where the lines not read start in the file, when the journal goes on past what was read.
    pub(super) rest: Option<u64>,
}

/// Reads the journal at `path` as far as its first `max` bytes go.
///
/// # Errors
///
/// When the file can't be opened or read, or no line of it ends within `max` bytes.
pub(super) fn read(path: &Path, max: usize) -> io::Result<Part> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take((max as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    let (lines, read) = match read_ledger(&bytes, max) {
        LedgerRead::Whole(lines) => {
            return Ok(Part {
                head: head_of(&bytes),
                lines,
                rest: None,
            });
        }
        LedgerRead::Cut { lines, read } => (lines, read),
    };
    let Some(head) = bytes.get(..read).filter(|head| !head.is_empty()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "no line of the journal ends within what is read of it",
        ));
    };
    let head = head_of(head);
    let rest = read as u64;
    let later = named_later(&mut file, rest, &lines, max)?;
    let lines = lines.into_iter().filter(|line| !later.contains(&line.key())).collect();
    Ok(Part {
        head,
        lines,
        rest: Some(rest),
    })
}

/// The first line of a journal's `bytes` that isn't empty, when it is the journal's own: `{"glint-import":1,…}`.
fn head_of(bytes: &[u8]) -> Option<String> {
    let first = bytes
        .split(|b| *b == b'\n')
        .find(|line| !line.trim_ascii().is_empty())?;
    let first = String::from_utf8_lossy(first.trim_ascii_end());
    let fields = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&first).ok()?;
    fields.contains_key("glint-import").then(|| first.into_owned())
}

/// The keys of `lines` that a line of the journal names from `at` on. A line that with its line end is longer than
/// `max` bytes names no item, as no take back reads it.
///
/// # Errors
///
/// When the journal can't be read from `at` on.
fn named_later(file: &mut File, at: u64, lines: &[Line], max: usize) -> io::Result<HashSet<String>> {
    let wanted: HashSet<String> = lines.iter().map(Line::key).collect();
    file.seek(SeekFrom::Start(at))?;
    let mut reader = BufReader::new(file);
    let limit = (max as u64).saturating_add(1);
    let mut named = HashSet::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = (&mut reader).take(limit).read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(named);
        }
        if n as u64 == limit {
            if line.last() != Some(&b'\n') {
                reader.skip_until(b'\n')?;
            }
            continue;
        }
        if let Some(key) = ledger_key(&String::from_utf8_lossy(&line)).filter(|key| wanted.contains(key)) {
            named.insert(key);
        }
    }
}

/// Writes the journal at `path` again: its first line `head`, then `left`'s lines, then its own lines from `rest`
/// on, which weren't read.
///
/// # Errors
///
/// When the journal can't be read from `rest` on, or written.
pub(super) fn rewrite(path: &Path, head: Option<&str>, left: &[Line], rest: Option<u64>) -> io::Result<()> {
    crate::through_temp(
        path,
        |out: &mut File| -> io::Result<()> {
            if let Some(head) = head {
                writeln!(out, "{head}")?;
            }
            out.write_all(super::journal_text(left).as_bytes())?;
            if let Some(at) = rest {
                let mut journal = File::open(path)?;
                journal.seek(SeekFrom::Start(at))?;
                io::copy(&mut journal, out)?;
            }
            Ok(())
        },
        |temp| std::fs::rename(temp, path),
    )
}
