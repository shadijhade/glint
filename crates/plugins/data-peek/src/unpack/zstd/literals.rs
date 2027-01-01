//! The bytes of a ZSTD block that repeat nothing. They stand together at its beginning, mostly in a Huffman code.

use super::bits::{Back, bits_at};
use super::states::read_states;
use crate::data::broken::broken;
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::rc::Rc;

/// What the next bits mean, as many as the longest code has: a byte, and how many of the bits are its own.
pub(super) struct Code {
    longest: u32,
    entries: Vec<(u8, u8)>,
}

/// The literals of a block, the code that the next one can use once more, and where the block goes on.
pub(super) struct Literals<'a> {
    pub(super) bytes: Cow<'a, [u8]>,
    pub(super) code: Option<Rc<Code>>,
    pub(super) end: usize,
}

/// Reads them. The code of the block `before` can be used again.
pub(super) fn read_literals(block: &[u8], before: Option<Rc<Code>>) -> Done<Literals<'_>> {
    let first = *block.first().ok_or_else(broken)?;
    let (kind, format) = (first & 3, (first >> 2) & 3);
    if kind < 2 {
        return read_plain(block, kind == 1, format, before);
    }
    let (head, width) = match format {
        0 | 1 => (3, 10),
        2 => (4, 14),
        _ => (5, 18),
    };
    let size = bits_at(block, 4, width);
    let packed = bits_at(block, 4 + width as usize, width);
    let end = head + packed;
    let (code, at) = if kind == 2 {
        let (code, length) = read_code(block.get(head..end).ok_or_else(broken)?)?;
        (Rc::new(code), head + length)
    } else {
        (before.ok_or_else(broken)?, head)
    };
    let stream = block.get(at..end).ok_or_else(broken)?;
    let mut bytes = vec![0; size];
    if format == 0 {
        code.decode(stream, &mut bytes)?;
    } else {
        // There are four streams, so that a processor can read them at the same time. First come the lengths of three.
        let part = size.div_ceil(4);
        if part * 3 > size {
            return Err(broken());
        }
        let mut rest = stream.get(6..).ok_or_else(broken)?;
        let mut into = &mut bytes[..];
        for index in 0..3 {
            let (own, others) = rest
                .split_at_checked(bits_at(stream, index * 16, 16))
                .ok_or_else(broken)?;
            let (some, left) = into.split_at_mut_checked(part).ok_or_else(broken)?;
            code.decode(own, some)?;
            (rest, into) = (others, left);
        }
        code.decode(rest, into)?;
    }
    Ok(Literals {
        bytes: Cow::Owned(bytes),
        code: Some(code),
        end,
    })
}

/// Literals as they are, or a single one that comes again and again.
fn read_plain(block: &[u8], is_repeated: bool, format: u8, code: Option<Rc<Code>>) -> Done<Literals<'_>> {
    let (head, first, width) = match format {
        1 => (2, 4, 12),
        3 => (3, 4, 20),
        _ => (1, 3, 5),
    };
    let size = bits_at(block, first, width);
    let end = head + if is_repeated { 1 } else { size };
    let found = block.get(head..end).ok_or_else(broken)?;
    let bytes = match found {
        [byte] if is_repeated => Cow::Owned(vec![*byte; size]),
        _ => Cow::Borrowed(found),
    };
    Ok(Literals { bytes, code, end })
}

impl Code {
    /// Puts as many bytes as there is room for, which have to take all bits of the stream.
    fn decode(&self, stream: &[u8], into: &mut [u8]) -> Done {
        /// As many codes fit into the bits that are looked at together, as none has more than eleven.
        const TOGETHER: usize = 5;
        let mut stream = Back::new(stream)?;
        let (mut some, rest) = into.as_chunks_mut::<TOGETHER>();
        let shift = 64 - self.longest;
        while let Some(mut bits) = stream.peek().filter(|_| !some.is_empty()) {
            let Some((five, others)) = std::mem::take(&mut some).split_first_mut() else {
                break;
            };
            let mut taken = 0;
            for to in five {
                let (byte, length) = self.entry(glint_num::usize_from_u64(bits >> shift));
                *to = byte;
                bits <<= length;
                taken += usize::from(length);
            }
            stream.pass(taken);
            some = others;
        }
        for to in some.as_flattened_mut().iter_mut().chain(rest) {
            // The last codes can be shorter than the longest one. What is looked at too much isn't taken.
            let (byte, length) = self.entry(stream.look(self.longest));
            *to = byte;
            stream.next(length.into());
        }
        if stream.is_over() { Ok(()) } else { Err(broken()) }
    }

    fn entry(&self, bits: usize) -> (u8, u8) {
        self.entries.get(bits).copied().unwrap_or((0, 1))
    }

    /// The code of bytes with these weights: one more is half as long a way through the table.
    fn of(weights: &[u8]) -> Done<Self> {
        // What is left of the table belongs to the last byte. Its weight isn't written.
        let filled: u32 = weights
            .iter()
            .filter(|weight| **weight > 0)
            .map(|weight| 1_u32 << (weight - 1))
            .sum();
        let longest = 32 - filled.leading_zeros();
        if filled == 0 || longest > 11 {
            return Err(broken());
        }
        let rest = (1 << longest) - filled;
        if !rest.is_power_of_two() {
            return Err(broken());
        }
        let last = u8::try_from(rest.trailing_zeros() + 1).unwrap_or(1);
        let mut entries = Vec::with_capacity(1 << longest);
        for weight in 1..=longest {
            let length = u8::try_from(longest + 1 - weight).unwrap_or(1);
            for (byte, _) in (0_u8..=255)
                .zip(weights.iter().chain([&last]))
                .filter(|(_, own)| u32::from(**own) == weight)
            {
                entries.extend(std::iter::repeat_n((byte, length), 1 << (weight - 1)));
            }
        }
        Ok(Self { longest, entries })
    }
}

/// Reads how long the code of each byte is, as weights. It gives how many bytes they take, too.
fn read_code(bytes: &[u8]) -> Done<(Code, usize)> {
    let head = usize::from(*bytes.first().ok_or_else(broken)?);
    if head < 128 {
        let weights = unpack_weights(bytes.get(1..1 + head).ok_or_else(broken)?)?;
        return Ok((Code::of(&weights)?, 1 + head));
    }
    let count = head - 127;
    let end = 1 + count.div_ceil(2);
    let pairs = bytes.get(1..end).ok_or_else(broken)?;
    let weights: Vec<u8> = pairs
        .iter()
        .flat_map(|pair| [pair >> 4, pair & 15])
        .take(count)
        .collect();
    Ok((Code::of(&weights)?, end))
}

/// Weights that are packed themselves. Two states take turns, and the stream ends when the next one lacks bits.
fn unpack_weights(bytes: &[u8]) -> Done<Vec<u8>> {
    let (states, from) = read_states(bytes, 6, 13)?;
    let mut stream = Back::new(bytes.get(from..).ok_or_else(broken)?)?;
    let mut weights = Vec::new();
    let (mut now, mut other) = (stream.next(states.log), stream.next(states.log));
    while weights.len() < 255 {
        let state = states.at(now);
        weights.push(state.symbol);
        now = usize::from(state.base) + stream.next(state.width.into());
        (now, other) = (other, now);
        if stream.is_beyond() {
            weights.push(states.at(now).symbol);
            return Ok(weights);
        }
    }
    Err(broken())
}
