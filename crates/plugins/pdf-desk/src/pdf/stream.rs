//! The bytes behind a dictionary: those of a file, those in memory, or those that are made when they are needed.

use super::value::Dict;
use crate::bytes::part;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::fmt;
use std::sync::Arc;

/// A dictionary with bytes behind it.
#[derive(Clone)]
pub struct Stream {
    /// What is said of them.
    pub dict: Dict,
    body: Arc<dyn Body>,
}

/// The bytes of a stream, packed as the filters in its dictionary say.
pub trait Body: Send + Sync {
    /// How many there are.
    fn size(&self) -> Done<u64>;

    /// Gives them to `each`, one part after another.
    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done;
}

/// Bytes that are in memory.
struct Held(Vec<u8>);

impl Body for Held {
    fn size(&self) -> Done<u64> {
        Ok(self.0.len() as u64)
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        each(&self.0)
    }
}

/// Bytes that aren't kept: `make` makes them again whenever they are needed.
struct Made {
    size: u64,
    make: Box<Makes>,
}

/// What makes the bytes of a stream.
pub type Makes = dyn Fn() -> Done<Vec<u8>> + Send + Sync;

impl Body for Made {
    fn size(&self) -> Done<u64> {
        Ok(self.size)
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        each(&(self.make)()?)
    }
}

impl Stream {
    /// One with these bytes.
    #[must_use]
    pub fn of(dict: Dict, bytes: Vec<u8>) -> Self {
        Self::with(dict, Held(bytes))
    }

    /// One whose `size` bytes are made by `make` whenever they are needed.
    #[must_use]
    pub fn made(dict: Dict, size: u64, make: Box<Makes>) -> Self {
        Self::with(dict, Made { size, make })
    }

    /// One whose bytes are these.
    #[must_use]
    pub fn with(dict: Dict, body: impl Body + 'static) -> Self {
        Self {
            dict,
            body: Arc::new(body),
        }
    }

    /// The same bytes behind another dictionary.
    #[must_use]
    pub fn behind(&self, dict: Dict) -> Self {
        Self {
            dict,
            body: Arc::clone(&self.body),
        }
    }

    /// How many bytes there are, packed as the filters in the dictionary say.
    pub fn size(&self) -> Done<u64> {
        self.body.size()
    }

    /// Gives these bytes to `each`, one part after another.
    pub fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        self.body.parts(each)
    }

    /// All of these bytes.
    pub fn bytes(&self) -> Done<Vec<u8>> {
        let mut all = Vec::new();
        self.parts(&mut |part| {
            all.extend_from_slice(part);
            Ok(())
        })?;
        Ok(all)
    }
}

impl fmt::Debug for Stream {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:?} stream", self.dict)
    }
}

/// Gives no more than `left` bytes of a part, and says how many are left then.
#[must_use]
pub fn within(bytes: &[u8], left: u64) -> (&[u8], u64) {
    let own = part(bytes, 0, usize_from_u64(left));
    (own, left - own.len() as u64)
}
