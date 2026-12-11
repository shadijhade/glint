//! USN change journal records as `FSCTL_READ_USN_JOURNAL` returns them, and the file records a batch touched.
//! The index doesn't replay the changes the records describe. It rereads each touched record as it is now,
//! which gives the same result however often or late a change is seen.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]
#![cfg_attr(
    not(test),
    deny(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)
)]

use crate::le::{i64_at, u16_at, u32_at, u64_at};
use crate::tree::{FIRST_USER_RECORD, ROOT, split_ref};

/// The file or folder was created (`USN_REASON_FILE_CREATE`).
pub const REASON_FILE_CREATE: u32 = 0x0000_0100;
/// The file or folder was deleted (`USN_REASON_FILE_DELETE`).
pub const REASON_FILE_DELETE: u32 = 0x0000_0200;
/// The record carries the name before a rename (`USN_REASON_RENAME_OLD_NAME`).
pub const REASON_RENAME_OLD_NAME: u32 = 0x0000_1000;
/// The record carries the name after a rename (`USN_REASON_RENAME_NEW_NAME`).
pub const REASON_RENAME_NEW_NAME: u32 = 0x0000_2000;
/// A hard link was added or removed (`USN_REASON_HARD_LINK_CHANGE`).
pub const REASON_HARD_LINK_CHANGE: u32 = 0x0001_0000;
/// The last handle to the file was closed, which ends a series of changes (`USN_REASON_CLOSE`).
pub const REASON_CLOSE: u32 = 0x8000_0000;

/// Changes that add or remove a name in a folder, and so change the folder too.
const NAME_CHANGES: u32 =
    REASON_FILE_CREATE | REASON_FILE_DELETE | REASON_RENAME_OLD_NAME | REASON_RENAME_NEW_NAME | REASON_HARD_LINK_CHANGE;

/// One change journal record, from a `USN_RECORD_V2` or `USN_RECORD_V3`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsnRecord {
    /// The record's update sequence number, its position in the journal.
    pub usn: i64,
    /// File reference of the file that changed.
    pub file: u64,
    /// File reference of the folder it was in at the time.
    pub parent: u64,
    /// When the change was recorded (FILETIME).
    pub time: i64,
    /// `USN_REASON_*` bits, which accumulate until the file is closed.
    pub reason: u32,
    /// `FILE_ATTRIBUTE_*` bits then (`FILE_ATTRIBUTE_DIRECTORY` tells folders).
    pub attrs: u32,
    /// The file's name at the time, without its folder.
    pub name: String,
}

/// One `USN_RECORD_V2`, or a V3 (128-bit file IDs, of which NTFS uses the low 64 bits).
#[expect(
    clippy::disallowed_methods,
    reason = "only the history reads the name, and it answers with paths as text"
)]
fn parse_record(r: &[u8]) -> Option<UsnRecord> {
    let (file, parent, rest) = match u16_at(r, 4)? {
        2 => (u64_at(r, 8)?, u64_at(r, 16)?, 24),
        3 => (u64_at(r, 8)?, u64_at(r, 24)?, 40),
        _ => return None,
    };
    let (len, offset) = (usize::from(u16_at(r, rest + 32)?), usize::from(u16_at(r, rest + 34)?));
    let units: Vec<u16> = r
        .get(offset..offset + len)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(UsnRecord {
        usn: i64_at(r, rest)?,
        time: i64_at(r, rest + 8)?,
        reason: u32_at(r, rest + 16)?,
        attrs: u32_at(r, rest + 28)?,
        file,
        parent,
        // The index reads each changed file's name whole from its record.
        name: String::from_utf16_lossy(&units),
    })
}

/// A page of journal output: the USN to continue from, then the records.
#[must_use]
pub fn parse_page(page: &[u8]) -> Option<(i64, Vec<UsnRecord>)> {
    parse_page_counted(page).map(|(next, records, _)| (next, records))
}

/// [`parse_page`] with how many records in the page couldn't be read: one whose length runs past the page
/// (which ends it), or one whose fields don't parse (which is skipped and the rest read).
#[must_use]
pub fn parse_page_counted(page: &[u8]) -> Option<(i64, Vec<UsnRecord>, usize)> {
    let next = i64_at(page, 0)?;
    let mut records = Vec::new();
    let mut lost = 0;
    let mut at = 8;
    while let Some(len) = u32_at(page, at) {
        let len = len as usize;
        let Some(record) = page.get(at..at + len).filter(|_| len >= 8) else {
            lost += 1;
            break;
        };
        match parse_record(record) {
            Some(record) => records.push(record),
            None => lost += 1,
        }
        at += len;
    }
    Some((next, records, lost))
}

/// The file records a batch touched, each once, in the order first seen. Every changed file and every folder
/// that gained or lost a name is included. A new folder is mostly indexed before its contents, and
/// `tree::parents_first` handles the rest. `since`, when given, skips records stamped before it (a FILETIME).
#[must_use]
pub fn touched(records: &[UsnRecord], since: Option<i64>) -> Vec<u32> {
    let mut seen = std::collections::HashSet::new();
    let mut touched = Vec::new();
    let mut touch = |reference: u64| {
        let (number, _) = split_ref(reference);
        if let Ok(number) = u32::try_from(number)
            && number != u32::MAX
            && (number >= FIRST_USER_RECORD || number == ROOT)
            && seen.insert(number)
        {
            touched.push(number);
        }
    };
    for record in records.iter().filter(|r| since.is_none_or(|t| r.time >= t)) {
        touch(record.file);
        if record.reason & NAME_CHANGES != 0 {
            touch(record.parent);
        }
    }
    touched
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn record(usn: i64, file: u64, parent: u64, reason: u32, name: &str) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let len = (60 + 2 * units.len() + 7) & !7;
        let mut r = vec![0u8; len];
        r[0..4].copy_from_slice(&u32::try_from(len).unwrap().to_le_bytes());
        r[4..6].copy_from_slice(&2u16.to_le_bytes());
        r[8..16].copy_from_slice(&file.to_le_bytes());
        r[16..24].copy_from_slice(&parent.to_le_bytes());
        r[24..32].copy_from_slice(&usn.to_le_bytes());
        r[32..40].copy_from_slice(&(usn * 10).to_le_bytes());
        r[40..44].copy_from_slice(&reason.to_le_bytes());
        r[52..56].copy_from_slice(&(if name.contains('.') { 0x20u32 } else { 0x10 }).to_le_bytes());
        r[56..58].copy_from_slice(&u16::try_from(2 * units.len()).unwrap().to_le_bytes());
        r[58..60].copy_from_slice(&60u16.to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            r[60 + 2 * i..62 + 2 * i].copy_from_slice(&u.to_le_bytes());
        }
        r
    }

    #[test]
    fn parses_a_page_and_lists_touched_records() {
        let mut page = 9000i64.to_le_bytes().to_vec();
        page.extend(record(
            100,
            0xc8 | (1 << 48),
            0x1e | (1 << 48),
            REASON_FILE_CREATE,
            "new folder",
        ));
        page.extend(record(
            110,
            0xc9 | (1 << 48),
            0xc8 | (1 << 48),
            REASON_FILE_CREATE | REASON_CLOSE,
            "notes.txt",
        ));
        page.extend(record(120, 0xc9 | (1 << 48), 0xc8 | (1 << 48), 0x2, "notes.txt")); // data extended
        page.extend(record(130, 7, 5, 0x2, "$Bitmap")); // NTFS metadata
        page.extend(record(140, 0xca | (3 << 48), 31, REASON_RENAME_OLD_NAME, "été.txt"));
        page.extend([0u8; 4]); // trailing garbage shorter than a record
        let (next, records) = parse_page(&page).unwrap();
        assert_eq!(next, 9000);
        assert_eq!(records.len(), 5);
        assert_eq!(
            (records[1].usn, records[1].file, records[1].name.as_str()),
            (110, 0xc9 | (1 << 48), "notes.txt")
        );
        assert_eq!((records[0].attrs, records[1].attrs), (0x10, 0x20));
        assert_eq!(records[4].name, "été.txt");
        assert_eq!(touched(&records, None), [200, 30, 201, 202, 31]);
        assert_eq!(touched(&records, Some(1150)), [201, 202, 31]);
        assert!(parse_page(&[1, 2, 3]).is_none());
    }

    #[test]
    fn a_page_says_how_many_records_in_it_could_not_be_read() {
        let mut page = 9000i64.to_le_bytes().to_vec();
        page.extend(record(
            100,
            0xc8 | (1 << 48),
            0x1e | (1 << 48),
            REASON_FILE_CREATE,
            "a.txt",
        ));
        // A length that runs past the page ends it: the record and everything after it are lost.
        let mut torn = record(110, 0xc9 | (1 << 48), 0xc8 | (1 << 48), REASON_FILE_DELETE, "b.txt");
        torn[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        page.extend(torn);
        page.extend(record(
            120,
            0xca | (1 << 48),
            0xc8 | (1 << 48),
            REASON_FILE_CREATE,
            "c.txt",
        ));
        let (next, records, lost) = parse_page_counted(&page).unwrap();
        assert_eq!((next, records.len(), lost), (9000, 1, 1));
        // A record whose fields don't read is counted, and the rest of the page is read.
        let mut bad = record(130, 0, 0, 0, "x");
        bad[4..6].copy_from_slice(&9u16.to_le_bytes());
        let mut page = 9000i64.to_le_bytes().to_vec();
        page.extend(bad);
        page.extend(record(140, 5, 5, 0, "ok.txt"));
        let (_, records, lost) = parse_page_counted(&page).unwrap();
        assert_eq!((records.len(), lost), (1, 1));
    }
}
