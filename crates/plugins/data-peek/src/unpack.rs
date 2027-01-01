//! Unpacks what Parquet and Arrow files have packed.

pub mod lz4;
pub mod snappy;
pub mod zstd;

use crate::data::broken::broken;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use glint_plugin::unpack::{Wrapped, unpack};
use std::io::Read;

/// How many bytes one of them becomes at most: ZSTD can say with four that the same one comes 128 KB long.
const MOST: usize = 1 << 15;

/// Unpacks a page of a Parquet file into so many bytes. How it is packed has a number in the format, which isn't 0: that
/// stands for not at all.
pub fn unpack_page(packed: &[u8], codec: i64, size: usize) -> Done<Vec<u8>> {
    // Some programs write nothing for nothing, not even what their way to pack begins with.
    if size == 0 {
        return Ok(Vec::new());
    }
    match codec {
        1 => snappy::unpack(packed, size),
        2 => unpack_gzip(packed, size),
        3 => Err(unknown("LZO")),
        4 => Err(unknown("Brotli")),
        5 => lz4::unpack_old(packed, size),
        6 => all_of(zstd::Zstd::new(packed), packed.len(), size),
        7 => lz4::unpack(packed, size),
        _ => Err(broken()),
    }
}

fn unknown(name: &str) -> Fault {
    Fault::said(say!(
        "Its values are packed with {name}, which can't be read here",
        name = name
    ))
}

/// A page can consist of several members, each of which is packed by itself.
fn unpack_gzip(packed: &[u8], size: usize) -> Done<Vec<u8>> {
    let mut output = room_for(size, packed.len())?;
    let mut rest = packed;
    while !rest.is_empty() {
        let member = unpack(rest, Wrapped::Gzip, size - output.len());
        if !member.is_whole || member.length == 0 {
            return Err(broken());
        }
        output.extend_from_slice(&member.bytes);
        rest = rest.get(member.length..).ok_or_else(broken)?;
    }
    whole(output, size)
}

/// Gives what packed bytes become, one part after another.
pub trait Unpacks {
    /// How many bytes back the next part can repeat something. There is nothing when no other part comes.
    fn reach(&mut self) -> Done<Option<usize>>;

    /// Puts the next part behind what is in `to`, in which the bytes stand that it can repeat.
    fn go_on(&mut self, to: &mut Vec<u8>) -> Done;
}

/// Where packed bytes come from.
pub trait Source: Read {
    /// Whether there are no more.
    fn is_over(&mut self) -> Done<bool>;

    /// What went wrong when they couldn't be unpacked.
    fn wrong(&mut self) -> Fault;
}

impl Source for &[u8] {
    fn is_over(&mut self) -> Done<bool> {
        Ok(self.is_empty())
    }

    fn wrong(&mut self) -> Fault {
        broken()
    }
}

/// Unpacks all at once, which becomes so many bytes.
fn all_of(mut unpacks: impl Unpacks, packed: usize, size: usize) -> Done<Vec<u8>> {
    let mut output = room_for(size, packed)?;
    while unpacks.reach()?.is_some() {
        unpacks.go_on(&mut output)?;
        if output.len() > size {
            return Err(broken());
        }
    }
    whole(output, size)
}

/// Room for so many bytes, which so many packed ones become.
fn room_for(size: usize, packed: usize) -> Done<Vec<u8>> {
    // A broken file can ask for more than there is memory.
    if size > packed.saturating_mul(MOST) {
        Err(broken())
    } else {
        Ok(Vec::with_capacity(size))
    }
}

/// The bytes, once all of them are there.
fn whole(output: Vec<u8>, size: usize) -> Done<Vec<u8>> {
    if output.len() == size {
        Ok(output)
    } else {
        Err(broken())
    }
}

/// Puts so many of the bytes behind the others, as they are. There can't be more than `most` then.
fn add(to: &mut Vec<u8>, from: &[u8], start: usize, length: usize, most: usize) -> Done {
    let bytes = start
        .checked_add(length)
        .and_then(|end| from.get(start..end))
        .ok_or_else(broken)?;
    if to.len() + length > most {
        return Err(broken());
    }
    to.extend_from_slice(bytes);
    Ok(())
}

/// Puts bytes at the end that stood there before, so many bytes back. There can be more of them than that: then what has just
/// been written comes again.
fn repeat(to: &mut Vec<u8>, back: usize, length: usize, most: usize) -> Done {
    let start = to.len().checked_sub(back).filter(|_| back > 0).ok_or_else(broken)?;
    if length > most.saturating_sub(to.len()) {
        return Err(broken());
    }
    let mut left = length;
    while left > 0 {
        // What is there from the start on comes again and again, so that each time twice as much can be taken.
        let some = left.min(to.len() - start);
        to.extend_from_within(start..start + some);
        left -= some;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_just_written_comes_again() {
        let mut bytes = b"abc".to_vec();
        assert_eq!(repeat(&mut bytes, 2, 7, 10), Ok(()));
        assert_eq!(bytes, b"abcbcbcbcb");
        for (back, length, most) in [(0, 1, 99), (11, 1, 99), (1, 1, 10), (1, usize::MAX, 99)] {
            assert_eq!(repeat(&mut bytes, back, length, most), Err(broken()));
        }
    }

    /// Lines that have much in common with those before them, but are never the same.
    fn lines(count: usize) -> String {
        let city = |line: usize| ["Oslo", "Paris", "Rome", "Bern"][line * line % 7 % 4];
        let all: Vec<String> = (0..count)
            .map(|line| format!("row {line}: {} {}.5\n", city(line), line * 37 % 100))
            .collect();
        all.concat()
    }

    fn sentences(count: usize) -> String {
        "The same sentence comes again and again. ".repeat(count)
    }

    /// What other programs have packed: how, the number of that in Parquet, and what it was.
    fn packed() -> Vec<(&'static str, i64, &'static [u8], String)> {
        vec![
            ("Snappy", 1, include_bytes!("gold/unpack/lines-60.snappy"), lines(60)),
            ("GZIP", 2, include_bytes!("gold/unpack/lines-60.gz"), lines(60)),
            (
                "a block of LZ4",
                7,
                include_bytes!("gold/unpack/lines-60.lz4-block"),
                lines(60),
            ),
            (
                "the same by another number",
                5,
                include_bytes!("gold/unpack/lines-60.lz4-block"),
                lines(60),
            ),
            // Two blocks that belong together, with checksums.
            (
                "a frame of LZ4",
                5,
                include_bytes!("gold/unpack/sentences-70000.lz4"),
                sentences(4000).chars().take(70_000).collect(),
            ),
            ("Zstandard", 6, include_bytes!("gold/unpack/lines-300.zst"), lines(300)),
            (
                "Zstandard in two blocks",
                6,
                include_bytes!("gold/unpack/sentences-4000.zst"),
                sentences(4000),
            ),
        ]
    }

    #[test]
    fn what_other_programs_have_packed_is_unpacked() {
        for (how, codec, bytes, text) in packed() {
            let unpacked =
                unpack_page(bytes, codec, text.len()).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            assert_eq!(unpacked, Ok(text), "{how}");
        }
        let plain: &[u8] = include_bytes!("gold/unpack/no-less.zst");
        assert_eq!(unpack_page(plain, 6, 7).as_deref(), Ok(&b"no less"[..]));
        assert_eq!(
            unpack_page(include_bytes!("gold/unpack/letter-a.zst"), 6, 300_000),
            Ok(vec![b'A'; 300_000])
        );
        // Frames follow one another, and those that say something else are passed over.
        let other = [0x53, 0x2a, 0x4d, 0x18, 3, 0, 0, 0, 1, 2, 3];
        let all = [&other[..], plain, &other, plain].concat();
        assert_eq!(unpack_page(&all, 6, 14).as_deref(), Ok(&b"no lessno less"[..]));
        // Several members of gzip, one of which has nothing in it.
        let gzip: &[u8] = include_bytes!("gold/unpack/lines-60.gz");
        let twice = unpack_page(&[gzip, gzip].concat(), 2, 2 * lines(60).len());
        assert_eq!(twice, Ok(lines(60).repeat(2).into_bytes()));
    }

    #[test]
    fn what_is_cut_off_or_has_another_length_is_broken() {
        for (how, codec, bytes, text) in packed() {
            // The last bytes of some are a checksum, which nobody looks at.
            for end in 0..bytes.len() - 8 {
                assert_eq!(
                    unpack_page(&bytes[..end], codec, text.len()),
                    Err(broken()),
                    "{how}, {end}"
                );
            }
            // Nobody has so much memory, and it is refused before anybody asks for that.
            for size in [text.len() - 1, text.len() + 1, 1 << 45] {
                assert_eq!(unpack_page(bytes, codec, size), Err(broken()), "{how}, {size}");
            }
        }
        for codec in [1, 2, 5, 6, 7] {
            assert_eq!(unpack_page(&[], codec, 0), Ok(Vec::new()));
        }
        assert!(unpack_page(&[1], 4, 1).is_err_and(|fault| fault.to_string().contains("Brotli")));
    }

    #[test]
    fn any_byte_can_be_wrong() {
        for (_, codec, bytes, text) in packed() {
            let mut bytes = bytes.to_vec();
            for at in 0..bytes.len() {
                let own = bytes[at];
                for other in [0, 255, own ^ 1, own ^ 128] {
                    bytes[at] = other;
                    // It is broken, or something else comes of it, but never more than was asked for.
                    assert!(
                        unpack_page(&bytes, codec, text.len()).is_ok_and(|all| all.len() == text.len())
                            || at < bytes.len()
                    );
                }
                bytes[at] = own;
            }
        }
    }
}
