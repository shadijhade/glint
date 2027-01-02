//! The packets of SFTP, version 3, which all servers speak:
//! <https://datatracker.ietf.org/doc/html/draft-ietf-secsh-filexfer-02>. Numbers begin with their highest byte, and before a
//! text stands how long it is.

use crate::reasons::{Came, Wrong};
use glint_plugin::js::from_utf8;
use glint_plugin::letters::trimmed;
use glint_plugin::say;

/// The kinds of packets.
pub mod kind {
    #![expect(missing_docs, reason = "each is what the draft calls it")]
    pub const INIT: u8 = 1;
    pub const VERSION: u8 = 2;
    pub const OPEN: u8 = 3;
    pub const CLOSE: u8 = 4;
    pub const READ: u8 = 5;
    pub const WRITE: u8 = 6;
    pub const SET_ATTRIBUTES: u8 = 9;
    pub const OPEN_FOLDER: u8 = 11;
    pub const READ_FOLDER: u8 = 12;
    pub const REMOVE: u8 = 13;
    pub const MAKE_FOLDER: u8 = 14;
    pub const REMOVE_FOLDER: u8 = 15;
    pub const REAL_PATH: u8 = 16;
    pub const ATTRIBUTES: u8 = 17;
    pub const RENAME: u8 = 18;
    pub const STATUS: u8 = 101;
    pub const EXTENDED: u8 = 200;
}

/// No packet is longer. Where the length says more, it isn't one: the server writes a text there.
const LONGEST: usize = 1 << 20;

/// What is known of a file, as far as the server says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Attributes {
    /// How many bytes it has.
    pub size: Option<u64>,
    /// Its type and who may do what with it, as in Unix.
    pub mode: Option<u32>,
    /// When it was changed, in seconds since 1970.
    pub modified: Option<u32>,
}

/// A packet that is put together.
#[derive(Debug, Clone, Default)]
pub struct Packet(Vec<u8>);

impl Packet {
    /// One with nothing in it yet, or a part of one.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// With a number of four bytes.
    #[must_use]
    pub fn number(mut self, number: u32) -> Self {
        self.0.extend_from_slice(&number.to_be_bytes());
        self
    }

    /// With a number of eight bytes.
    #[must_use]
    pub fn long(mut self, number: u64) -> Self {
        self.0.extend_from_slice(&number.to_be_bytes());
        self
    }

    /// With bytes, and their length before them.
    #[must_use]
    pub fn bytes(self, bytes: &[u8]) -> Self {
        let mut this = self.number(u32::try_from(bytes.len()).unwrap_or(u32::MAX));
        this.0.extend_from_slice(bytes);
        this
    }

    /// With the letters of a path.
    #[must_use]
    pub fn path(self, path: &str) -> Self {
        self.bytes(&bytes_of(path))
    }

    /// With what is to be set of a file, or nothing. When it was read last is set with when it was changed.
    #[must_use]
    pub fn attributes(self, attributes: Attributes) -> Self {
        let Attributes { mode, modified, .. } = attributes;
        let flags = mode.map_or(0, |_| 4) | modified.map_or(0, |_| 8);
        let this = self.number(flags);
        let this = match mode {
            Some(mode) => this.number(mode),
            None => this,
        };
        match modified {
            Some(modified) => this.number(modified).number(modified),
            None => this,
        }
    }

    /// With all that is in another one.
    #[cfg(test)]
    pub(crate) fn and(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }

    /// The whole packet of this `kind`, with its length before it. All but the first has the number `id`.
    #[must_use]
    pub fn written(self, kind: u8, id: Option<u32>) -> Vec<u8> {
        let length = 1 + id.map_or(0, |_| 4) + self.0.len();
        let mut all = Vec::with_capacity(4 + length);
        all.extend_from_slice(&u32::try_from(length).unwrap_or(u32::MAX).to_be_bytes());
        all.push(kind);
        if let Some(id) = id {
            all.extend_from_slice(&id.to_be_bytes());
        }
        all.extend_from_slice(&self.0);
        all
    }
}

// A server has names in any encoding, though nearly all have UTF-8. So a path is held with a letter for each byte, and goes
// back as it came.

/// The path that a server has as these `bytes`.
#[must_use]
pub fn path_of(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// A name as a path has it.
#[must_use]
pub fn path_of_name(name: &str) -> String {
    path_of(name.as_bytes())
}

/// What a person calls it that is at the end of a path, or a path.
#[must_use]
pub fn name_of_path(path: &str) -> String {
    from_utf8(&bytes_of(path))
}

fn bytes_of(path: &str) -> Vec<u8> {
    let bytes = path.chars().map(|letter| u32::from(letter).to_le_bytes());
    bytes.map(|[byte, ..]| byte).collect()
}

/// Takes the parts of a packet, one after another.
#[derive(Debug, Clone)]
pub struct Reader {
    packet: Vec<u8>,
    at: usize,
}

impl Reader {
    /// Of a packet, from the byte with this number on.
    #[must_use]
    pub const fn of(packet: Vec<u8>, at: usize) -> Self {
        Self { packet, at }
    }

    fn take(&mut self, length: usize) -> Came<&[u8]> {
        let end = self.at.saturating_add(length);
        let Some(part) = self.packet.get(self.at..end) else {
            return Err(Wrong::said(say!("The server's answer is broken")));
        };
        self.at = end;
        Ok(part)
    }

    /// A number of four bytes.
    ///
    /// # Errors
    ///
    /// When there is none any more.
    pub fn number(&mut self) -> Came<u32> {
        let mut bytes = [0; 4];
        bytes.copy_from_slice(self.take(4)?);
        Ok(u32::from_be_bytes(bytes))
    }

    /// Bytes that have their length before them.
    ///
    /// # Errors
    ///
    /// When they aren't all there.
    pub fn bytes(&mut self) -> Came<&[u8]> {
        let length = self.number()?;
        self.take(usize::try_from(length).unwrap_or(usize::MAX))
    }

    /// What the server says of a file.
    ///
    /// # Errors
    ///
    /// When it isn't all there.
    pub fn attributes(&mut self) -> Came<Attributes> {
        let flags = self.number()?;
        let size = if flags & 1 == 0 {
            None
        } else {
            Some((u64::from(self.number()?) << 32) | u64::from(self.number()?))
        };
        // Whose it is.
        if flags & 2 != 0 {
            self.take(8)?;
        }
        let mode = if flags & 4 == 0 { None } else { Some(self.number()?) };
        let modified = if flags & 8 == 0 {
            None
        } else {
            self.take(4)?;
            Some(self.number()?)
        };
        let others = if flags & 0x8000_0000 == 0 { 0 } else { self.number()? };
        for _ in 0..others {
            self.bytes()?;
            self.bytes()?;
        }
        Ok(Attributes { size, mode, modified })
    }

    /// Whether there is more.
    #[must_use]
    pub const fn has(&self) -> bool {
        self.at < self.packet.len()
    }
}

/// Takes the packets out of what a server writes, whatever parts that comes in.
#[derive(Debug, Default)]
pub struct Packets {
    rest: Vec<u8>,
    /// What of it is taken already.
    at: usize,
}

impl Packets {
    /// The next part of what the server writes.
    pub fn add(&mut self, part: &[u8]) {
        self.rest.drain(..self.at);
        self.at = 0;
        self.rest.extend_from_slice(part);
    }

    /// The next packet that is whole, without its length.
    ///
    /// # Errors
    ///
    /// When the server writes something else there.
    pub fn take(&mut self) -> Came<Option<Vec<u8>>> {
        let rest = self.rest.get(self.at..).unwrap_or_default();
        let Some((length, after)) = rest.split_first_chunk::<4>() else {
            return Ok(None);
        };
        let length = usize::try_from(u32::from_be_bytes(*length)).unwrap_or(usize::MAX);
        if length > LONGEST {
            return Err(not_sftp(rest));
        }
        let Some(packet) = after.get(..length) else {
            return Ok(None);
        };
        self.at += 4 + length;
        Ok(Some(packet.to_vec()))
    }
}

/// What a `.bashrc` with an `echo` in it does to all programs that speak through SSH.
fn not_sftp(said: &[u8]) -> Wrong {
    let text = from_utf8(said.get(..200).unwrap_or(said));
    let begin = trimmed(&text).split(['\r', '\n']).next().unwrap_or_default();
    Wrong::said(say!(
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        text = begin
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_whole_out_of_any_parts() {
        let one = Packet::new().path("/a\u{e4}").number(7).written(kind::OPEN, Some(1));
        let other = Packet::new().written(kind::CLOSE, Some(0x0102_0304));
        assert_eq!(other, [0, 0, 0, 5, 4, 1, 2, 3, 4]);
        let all = [one.as_slice(), &other, &one].concat();
        for length in 1..all.len() {
            let (mut packets, mut came) = (Packets::default(), Vec::new());
            for part in all.chunks(length) {
                packets.add(part);
                while let Some(packet) = packets.take().expect("they are in order") {
                    came.push(packet);
                }
            }
            assert_eq!(came, [&one[4..], &other[4..], &one[4..]], "{length}");
        }
    }

    #[test]
    fn what_is_known_of_a_file_is_read() {
        let about = |flags: u32| Packet::new().number(flags);
        let read = |packet: Packet| {
            let mut reader = Reader::of(packet.0, 0);
            (reader.attributes(), reader.has())
        };
        let whole = about(0x8000_000f)
            .long((5 << 32) | 6)
            .number(1)
            .number(2)
            .number(0o100_644);
        let whole = whole.number(3).number(4).number(1).bytes(b"a").bytes(b"bc");
        let known = Attributes {
            size: Some((5 << 32) | 6),
            mode: Some(0o100_644),
            modified: Some(4),
        };
        assert_eq!(read(whole), (Ok(known), false));
        assert_eq!(read(about(0).number(9)), (Ok(Attributes::default()), true));
        assert!(read(about(1).number(9)).0.is_err());
        let set = Attributes { size: None, ..known };
        assert_eq!(read(Packet::new().attributes(set)), (Ok(set), false));
    }

    #[test]
    fn a_name_goes_back_as_it_came() {
        let path = path_of(b"/a/\xe4\xff");
        assert_eq!(name_of_path(&path), "/a/\u{fffd}\u{fffd}");
        assert_eq!(bytes_of(&path), b"/a/\xe4\xff");
        assert_eq!(name_of_path(&path_of_name("ü中.txt")), "ü中.txt");
    }

    #[test]
    fn a_text_in_the_place_of_a_packet_is_said() {
        let mut packets = Packets::default();
        packets.add(b"\r\nWelcome to \xe2\x80\xa6 web01!\r\nLast login");
        let Err(Wrong::Here(why)) = packets.take() else {
            panic!("it is taken for a packet");
        };
        assert!(why.to_string().contains("“Welcome to … web01!”"), "{why}");
    }
}
