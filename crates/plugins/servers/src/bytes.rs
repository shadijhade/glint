//! Bytes, as all kinds of servers need them.

use crate::parallel::Source;
use crate::reasons::Came;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Pieces};
use glint_win::security::cryptography::{Algorithm, Hasher, random};
use std::fmt::{self, Write as _};
use std::sync::Arc;

/// Bytes as hexadecimal digits.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut digits, byte| {
            let _ = write!(digits, "{byte:02x}");
            digits
        })
}

/// So many bytes that nobody can foresee, in twice as many digits.
///
/// # Errors
///
/// When Windows has none.
pub fn chance<const COUNT: usize>() -> Done<String> {
    let bytes = random::<COUNT>().map_err(|error| Fault::broken(error.to_string()))?;
    Ok(hex(&bytes))
}

/// The hash of `bytes` by this `algorithm`.
///
/// # Errors
///
/// When Windows can't make it.
pub fn hash(algorithm: Algorithm, bytes: &[u8]) -> Done<Vec<u8>> {
    made(Hasher::new(algorithm), bytes)
}

/// The same with a secret `key`, which shows that somebody has it.
///
/// # Errors
///
/// When Windows can't make it.
pub fn keyed_hash(algorithm: Algorithm, key: &[u8], bytes: &[u8]) -> Done<Vec<u8>> {
    made(Hasher::keyed(algorithm, key), bytes)
}

fn made<E: fmt::Display>(hasher: Result<Hasher, E>, bytes: &[u8]) -> Done<Vec<u8>> {
    let broken = |error: &dyn fmt::Display| Fault::broken(error.to_string());
    let mut hasher = hasher.map_err(|error| broken(&error))?;
    hasher.update(bytes).map_err(|error| broken(&error))?;
    hasher.finish().map_err(|error| broken(&error))
}

/// What is in a file, in pieces of one length. Only the last one can be shorter.
pub struct InPieces {
    /// What is still to be read. Nothing at the end of the file.
    parts: Option<Pieces>,
    length: usize,
    at: u64,
    /// The part that was read last, and how much of it was given.
    held: Arc<[u8]>,
    given: usize,
}

/// A piece of a file, and where it begins there.
pub struct Piece {
    /// How many bytes are before it.
    pub at: u64,
    /// What is in it.
    pub bytes: Vec<u8>,
}

impl InPieces {
    /// Those of `length` bytes in `file`.
    #[must_use]
    pub fn of(file: &Item, length: usize) -> Self {
        Self {
            parts: Some(file.pieces(0)),
            length,
            at: 0,
            held: Arc::default(),
            given: 0,
        }
    }
}

impl Source for InPieces {
    type One = Piece;

    async fn next(&mut self) -> Came<Option<Piece>> {
        let mut bytes = Vec::new();
        while bytes.len() < self.length {
            let rest = self.held.get(self.given..).unwrap_or_default();
            if rest.is_empty() {
                let Some(parts) = &mut self.parts else { break };
                match parts.next().await? {
                    Some(part) => (self.held, self.given) = (part, 0),
                    None => self.parts = None,
                }
                continue;
            }
            let more = rest.get(..self.length - bytes.len()).unwrap_or(rest);
            bytes.extend_from_slice(more);
            self.given += more.len();
        }
        if bytes.is_empty() {
            return Ok(None);
        }
        let at = self.at;
        self.at += bytes.len() as u64;
        Ok(Some(Piece { at, bytes }))
    }
}

/// Compares what comes from a server with what is in a file here.
pub struct Same<'a> {
    file: &'a Item,
    at: u64,
    /// How many bytes came.
    pub count: u64,
    /// Whether all of them were the same.
    pub is_same: bool,
}

impl<'a> Same<'a> {
    /// Nothing has come yet. What comes is compared with the `file` from `at` on.
    #[must_use]
    pub const fn as_in(file: &'a Item, at: u64) -> Self {
        Self {
            file,
            at,
            count: 0,
            is_same: true,
        }
    }

    /// Takes what is `there` next. Whether all was the same so far.
    ///
    /// # Errors
    ///
    /// When the file can't be read.
    pub async fn takes(&mut self, there: &[u8]) -> Came<bool> {
        let length = there.len() as u64;
        let here = self.file.bytes_from(self.at + self.count, Some(length)).await?;
        self.is_same = here == there;
        self.count += length;
        Ok(self.is_same)
    }
}
