//! The text with its look as Outlook keeps it: RTF, packed in a way of its own (MS-OXRTFCP).

use crate::bytes::{long_at, part};

/// The packed text can refer to these words from its start on, as nearly each text has them.
const KNOWN: &[u8] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor \
    MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";

const PACKED: u32 = 0x7546_5a4c;
const PLAIN: u32 = 0x414c_454d;

/// How far back the packed text can refer.
const WINDOW: usize = 4_096;

/// The most bytes that are unpacked. It is a text, and nobody writes one of 64 MB.
const MOST: usize = 1 << 26;

/// The RTF in the bytes, or nothing if they are no such text.
#[must_use]
pub fn unpack_rtf(packed: &[u8]) -> Option<Vec<u8>> {
    let (size, kind) = (long_at(packed, 4)? as usize, long_at(packed, 8)?);
    let content = packed.get(16..)?;
    let size = size.min(MOST);
    match kind {
        PLAIN => return Some(part(content, 0, size).to_vec()),
        PACKED => {}
        _ => return None,
    }
    // Eight references take 17 bytes and stand for 17 letters each. So more than this can't come out.
    let most = KNOWN.len() + size.min(content.len() * 8);
    let mut text = Vec::with_capacity(most.min(content.len() * 4 + KNOWN.len()));
    text.extend_from_slice(KNOWN);
    let mut left = content.iter().copied();
    'all: while text.len() < most {
        // Each bit of the first byte says what one of the next eight things is: a letter, or a reference.
        let Some(kinds) = left.next() else { break };
        for bit in 0..8 {
            let Some(first) = left.next() else { break 'all };
            if kinds & (1 << bit) == 0 {
                text.push(first);
                continue;
            }
            let reference = (usize::from(first) << 8) | usize::from(left.next().unwrap_or(0));
            let place = reference >> 4;
            let end = text.len();
            // A reference to where the next letter will be is the end.
            if place == end % WINDOW {
                break 'all;
            }
            let back = (end + WINDOW - place) % WINDOW;
            for at in end..end + (reference & 15) + 2 {
                let letter = at.checked_sub(back).and_then(|from| text.get(from)).copied();
                text.push(letter.unwrap_or(0));
            }
        }
    }
    text.truncate(most);
    text.drain(..KNOWN.len());
    Some(text)
}
