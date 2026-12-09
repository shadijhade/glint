//! Hashes by Windows' CNG (`bcrypt.dll`).

use crate::error::{CallError, Named};
use windows::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_MD5_ALGORITHM, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS,
    BCRYPT_SHA1_ALGORITHM, BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptHashData, BCryptOpenAlgorithmProvider,
};
use windows::core::PCWSTR;

/// A hash that CNG makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    /// MD5.
    Md5,
    /// SHA-1.
    Sha1,
}

impl Algorithm {
    /// CNG's name for the algorithm, and how many bytes its hash has.
    fn name_and_len(self) -> (PCWSTR, usize) {
        match self {
            Self::Md5 => (BCRYPT_MD5_ALGORITHM, 16),
            Self::Sha1 => (BCRYPT_SHA1_ALGORITHM, 20),
        }
    }
}

/// An algorithm's provider, closed when dropped.
struct Provider(BCRYPT_ALG_HANDLE);

impl Drop for Provider {
    fn drop(&mut self) {
        // SAFETY: the provider was opened by `Hasher::new` and is closed once, here.
        let _ = unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

/// One hash being made, a piece at a time. It is destroyed, and then its provider closed, when dropped.
pub struct Hasher {
    hash: BCRYPT_HASH_HANDLE,
    /// How many bytes the finished hash has.
    len: usize,
    /// Dropped after `drop` destroys the hash.
    _provider: Provider,
}

impl std::fmt::Debug for Hasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hasher").field("len", &self.len).finish_non_exhaustive()
    }
}

impl Hasher {
    /// Starts a hash by `algorithm`.
    ///
    /// # Errors
    ///
    /// When CNG can't open the algorithm's provider or make a hash.
    pub fn new(algorithm: Algorithm) -> Result<Self, CallError> {
        let (name, len) = algorithm.name_and_len();
        let mut provider = BCRYPT_ALG_HANDLE::default();
        // SAFETY: `provider` is a live local the call fills in, `name` is one of CNG's static algorithm names, and a
        // null implementation asks for the default one.
        unsafe {
            BCryptOpenAlgorithmProvider(
                &raw mut provider,
                name,
                PCWSTR::null(),
                BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
            )
        }
        .ok()
        .named("BCryptOpenAlgorithmProvider")?;
        let provider = Provider(provider);
        let mut hash = BCRYPT_HASH_HANDLE::default();
        // SAFETY: the provider is open, and CNG allocates the hash object itself when no buffer is given.
        unsafe { BCryptCreateHash(provider.0, &raw mut hash, None, None, 0) }
            .ok()
            .named("BCryptCreateHash")?;
        Ok(Self {
            hash,
            len,
            _provider: provider,
        })
    }

    /// Adds `piece` to what is hashed.
    ///
    /// # Errors
    ///
    /// When CNG refuses the piece.
    pub fn update(&mut self, piece: &[u8]) -> Result<(), CallError> {
        // SAFETY: the hash is live, and `piece` is a valid slice for the call.
        unsafe { BCryptHashData(self.hash, piece, 0) }
            .ok()
            .named("BCryptHashData")
    }

    /// The hash of everything added.
    ///
    /// # Errors
    ///
    /// When CNG can't finish the hash.
    pub fn finish(self) -> Result<Vec<u8>, CallError> {
        let mut out = vec![0u8; self.len];
        // SAFETY: the hash is live, and `out` is exactly the hash's length.
        unsafe { BCryptFinishHash(self.hash, &mut out, 0) }
            .ok()
            .named("BCryptFinishHash")?;
        Ok(out)
    }
}

impl Drop for Hasher {
    fn drop(&mut self) {
        // SAFETY: the hash was made by `new` and is destroyed once, here, before its provider is closed.
        let _ = unsafe { BCryptDestroyHash(self.hash) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
    }

    #[test]
    fn a_hash_fed_in_pieces_is_the_known_hash_of_the_whole() {
        let hash = |algorithm| {
            let mut hasher = Hasher::new(algorithm).unwrap();
            hasher.update(b"a").unwrap();
            hasher.update(b"bc").unwrap();
            hex(&hasher.finish().unwrap())
        };
        assert_eq!(hash(Algorithm::Md5), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hash(Algorithm::Sha1), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn a_hash_dropped_unfinished_leaves_the_next_one_its_own() {
        let mut dropped = Hasher::new(Algorithm::Md5).unwrap();
        dropped.update(b"abc").unwrap();
        drop(dropped);
        let nothing = Hasher::new(Algorithm::Md5).unwrap().finish().unwrap();
        assert_eq!(hex(&nothing), "d41d8cd98f00b204e9800998ecf8427e");
    }
}
