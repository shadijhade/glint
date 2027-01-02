//! Signed and encrypted messages as S/MIME has them (RFC 5652 and 8551). In a signed one, the message is there to be read.

use super::message::Seal;
use crate::bytes::encodings::from_base64;
use crate::bytes::{Shared, part, stands_at};

/// Something in ASN.1, by which each value is in another.
#[derive(Clone, Copy)]
struct Element {
    tag: u8,
    /// Where what is in it begins and ends, and where the next one begins.
    begin: usize,
    end: usize,
    next: usize,
}

const DEEPEST: usize = 10;

/// The names of what is signed, 1.2.840.113549.1.7.2, and of what is locked with a key, 1.2.840.113549.1.7.3.
const SIGNED: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 2];
const LOCKED: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 3];
/// The same with a check that nobody changed it: 1.2.840.113549.1.9.16.1.23.
const LOCKED_AND_CHECKED: [u8; 11] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x01, 0x17];

/// What the file of a sealed message is, and the message in it where that can be read. It is nothing for another file.
#[must_use]
pub fn opened(file: &Shared) -> Option<(Seal, Option<Shared>)> {
    let bytes = if file.first() == Some(&0x30) {
        file.clone()
    } else {
        without_borders(file)
    };
    let whole = children_of(&bytes, element_at(&bytes, 0, 0)?);
    let (kind, content) = (*whole.first()?, *whole.get(1)?);
    if stands_at(&bytes, &LOCKED, kind.begin) || stands_at(&bytes, &LOCKED_AND_CHECKED, kind.begin) {
        return Some((Seal::Encrypted, None));
    }
    if !stands_at(&bytes, &SIGNED, kind.begin) {
        return None;
    }
    let child = |parent: Option<Element>, number: usize| children_of(&bytes, parent?).get(number).copied();
    // A version, the ways to calculate the sum that is signed, and then what is signed: its kind, and the message.
    let inside = child(child(Some(content), 0), 2);
    let octets = child(child(inside, 1), 0);
    Some((Seal::Signed, octets.map(|octets| text_of(&bytes, octets, 0))))
}

/// The bytes of a file that is text, as PEM has it: in Base64, between two lines that begin with dashes.
fn without_borders(file: &[u8]) -> Shared {
    let lines = file
        .split(|byte| matches!(byte, b'\n' | b'\r'))
        .filter(|line| !line.starts_with(b"--"));
    from_base64(&lines.collect::<Vec<_>>().concat()).into()
}

fn element_at(bytes: &[u8], at: usize, depth: usize) -> Option<Element> {
    let (tag, first) = (*bytes.get(at)?, *bytes.get(at + 1)?);
    if depth > DEEPEST {
        return None;
    }
    if first == 0x80 {
        // Its length isn't said: it goes on until two zeros.
        let mut end = at + 2;
        while end < bytes.len() && !stands_at(bytes, &[0, 0], end) {
            end = element_at(bytes, end, depth + 1)?.next;
        }
        return Some(Element {
            tag,
            begin: at + 2,
            end,
            next: end + 2,
        });
    }
    // Up to 127 it is the length, and from there on how many bytes the length has.
    let count = if first < 0x80 { 0 } else { usize::from(first & 0x7f) };
    if count > 4 {
        return None;
    }
    let begin = at + 2 + count;
    let length = part(bytes, at + 2, begin)
        .iter()
        .fold(0, |sum, byte| sum * 256 + usize::from(*byte));
    let next = begin + if count == 0 { usize::from(first) } else { length };
    Some(Element {
        tag,
        begin,
        end: next.min(bytes.len()),
        next,
    })
}

fn children_of(bytes: &[u8], parent: Element) -> Vec<Element> {
    let (mut children, mut at) = (Vec::new(), parent.begin);
    while at < parent.end {
        let Some(child) = element_at(bytes, at, 0) else { break };
        children.push(child);
        at = child.next;
    }
    children
}

/// The bytes of a text, which can stand there in pieces.
fn text_of(bytes: &Shared, element: Element, depth: usize) -> Shared {
    /// In a list or in a text in pieces, there are other elements.
    const HAS_OTHERS: u8 = 0x20;
    if element.tag & HAS_OTHERS == 0 || depth > DEEPEST {
        return bytes.part(element.begin, element.end);
    }
    let pieces = children_of(bytes, element)
        .into_iter()
        .map(|piece| text_of(bytes, piece, depth + 1));
    let mut all = Vec::new();
    pieces.for_each(|piece| all.extend_from_slice(&piece));
    all.into()
}
