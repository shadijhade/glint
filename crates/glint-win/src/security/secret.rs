//! A password in memory: encrypted by Windows for as long as it is kept, and plain only while it is used.
//!
//! What a program has in memory can get to the disk without it: Windows writes memory to the pagefile when it needs
//! room, all of it to the hibernation file, and that of a program that crashed to a report. A [`Secret`] is of no use
//! there. The key it is encrypted with is Windows' own, and lasts until the PC is turned off.

use crate::error::{CallError, Named};
use crate::memory::Pages;
use std::fmt;
use std::ops::Deref;
use windows::Win32::Foundation::{E_INVALIDARG, ERROR_INVALID_DATA};
use windows::Win32::Security::Cryptography::{
    CRYPTPROTECTMEMORY_BLOCK_SIZE, CRYPTPROTECTMEMORY_SAME_LOGON, CRYPTPROTECTMEMORY_SAME_PROCESS, CryptProtectMemory,
    CryptUnprotectMemory,
};

/// The bytes that say how long the text of a secret is, before the text.
const LENGTH: usize = size_of::<u64>();

/// Whom Windows decrypts a secret for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    /// This process alone.
    ThisProcess,
    /// Every program of the person's, until they sign out.
    ThisSignIn,
}

impl For {
    /// What it is to `CryptProtectMemory` and to `CryptUnprotectMemory`, which both have to be told the same.
    const fn flag(self) -> u32 {
        match self {
            Self::ThisProcess => CRYPTPROTECTMEMORY_SAME_PROCESS,
            Self::ThisSignIn => CRYPTPROTECTMEMORY_SAME_LOGON,
        }
    }
}

/// A text that is encrypted in memory, such as a password.
#[derive(Clone)]
pub struct Secret {
    /// How long the text is, the text, and zeros up to a whole block, all of it encrypted.
    sealed: Vec<u8>,
    whom: For,
}

impl Secret {
    /// Encrypts `text` for this process. The text it is given stays as it is where that is: wiping it is up to whoever
    /// has it ([`Wiping`](crate::memory::Wiping)).
    ///
    /// # Errors
    ///
    /// When Windows can't encrypt it.
    pub fn new(text: &str) -> Result<Self, CallError> {
        Self::seal(text, For::ThisProcess)
    }

    /// Encrypts `text` for `whom`.
    ///
    /// # Errors
    ///
    /// When Windows can't encrypt it.
    fn seal(text: &str, whom: For) -> Result<Self, CallError> {
        let size = (LENGTH + text.len()).next_multiple_of(CRYPTPROTECTMEMORY_BLOCK_SIZE as usize);
        // Encrypted where it is wiped if that fails, and only then copied out.
        let mut plain = Pages::new(size)?;
        let (length, rest) = plain.split_at_mut(LENGTH);
        length.copy_from_slice(&(text.len() as u64).to_le_bytes());
        for (to, from) in rest.iter_mut().zip(text.bytes()) {
            *to = from;
        }
        let bytes = size_for("CryptProtectMemory", &plain)?;
        // SAFETY: the pages are `bytes` long, a whole number of blocks, and this function's alone.
        unsafe { CryptProtectMemory(plain.as_mut_ptr().cast(), bytes, whom.flag()) }.named("CryptProtectMemory")?;
        Ok(Self {
            sealed: plain.to_vec(),
            whom,
        })
    }

    /// The text, for as long as it is used.
    ///
    /// # Errors
    ///
    /// When Windows can't decrypt it, as when what was handed over ([`Secret::received`]) is no secret.
    pub fn reveal(&self) -> Result<Plain, CallError> {
        const CALL: &str = "CryptUnprotectMemory";
        let mut pages = Pages::new(self.sealed.len())?;
        pages.copy_from_slice(&self.sealed);
        let bytes = size_for(CALL, &pages)?;
        // SAFETY: the pages are `bytes` long and this function's alone. Windows refuses a length that isn't a whole
        // number of blocks.
        unsafe { CryptUnprotectMemory(pages.as_mut_ptr().cast(), bytes, self.whom.flag()) }.named(CALL)?;
        Plain::of(pages)
            .ok_or_else(|| windows::core::Error::from(ERROR_INVALID_DATA))
            .named(CALL)
    }

    /// The secret as another process of the person's takes it ([`Secret::received`]), such as one that this process
    /// starts: encrypted on the way too.
    ///
    /// # Errors
    ///
    /// When Windows can't encrypt it.
    pub fn to_hand_over(&self) -> Result<Vec<u8>, CallError> {
        Ok(Self::seal(&self.reveal()?, For::ThisSignIn)?.sealed)
    }

    /// The secret that another process of the person's handed over ([`Secret::to_hand_over`]).
    #[must_use]
    pub fn received(sealed: Vec<u8>) -> Self {
        Self {
            sealed,
            whom: For::ThisSignIn,
        }
    }
}

/// How long `bytes` are, as `call` takes it.
///
/// # Errors
///
/// When that is more than a `u32` counts.
fn size_for(call: &'static str, bytes: &[u8]) -> Result<u32, CallError> {
    u32::try_from(bytes.len())
        .map_err(|_| windows::core::Error::from(E_INVALIDARG))
        .named(call)
}

/// Says nothing of what is in it.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secret").finish_non_exhaustive()
    }
}

/// The text of a [`Secret`] while it is used. It is in memory of its own, which Windows keeps out of the pagefile, and
/// is wiped when it is let go.
pub struct Plain {
    pages: Pages,
    /// How long the text is, after its length.
    len: usize,
}

impl Plain {
    /// The text in `pages`, or none when they don't hold one.
    fn of(pages: Pages) -> Option<Self> {
        let (length, rest) = pages.split_first_chunk::<LENGTH>()?;
        let len = usize::try_from(u64::from_le_bytes(*length)).ok()?;
        std::str::from_utf8(rest.get(..len)?).ok()?;
        Some(Self { pages, len })
    }
}

impl Deref for Plain {
    type Target = str;

    fn deref(&self) -> &str {
        // SAFETY: `of` found these bytes there and checked that they are UTF-8, and nothing has changed them since.
        unsafe { std::str::from_utf8_unchecked(self.pages.get_unchecked(LENGTH..LENGTH + self.len)) }
    }
}

/// Says nothing of what is in it.
impl fmt::Debug for Plain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plain").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::testing::{MadeUp, Trace};
    use crate::memory::wipe_stack;

    /// Passwords of every length around a block's, in more than one script.
    const TEXTS: [&str; 6] = [
        "",
        "a",
        "sesame!!",
        "sesame!!!",
        "كلمة السر",
        "correct horse battery staple 🔑",
    ];

    #[test]
    fn a_secret_is_read_back_as_it_was_and_is_encrypted_until_then() {
        for text in TEXTS {
            let secret = Secret::new(text).unwrap();
            assert_eq!(&*secret.reveal().unwrap(), text);
            assert_eq!(&*secret.reveal().unwrap(), text, "as often as it is used");
            assert_eq!(&*secret.clone().reveal().unwrap(), text);
            assert_eq!(secret.sealed.len() % 16, 0);
            let mut plain = (text.len() as u64).to_le_bytes().to_vec();
            plain.extend_from_slice(text.as_bytes());
            assert!(!secret.sealed.starts_with(&plain), "{text}");
        }
    }

    #[test]
    fn only_while_it_is_revealed_is_a_secret_to_be_found_in_memory() {
        let typed = MadeUp::new(0);
        let [trace, _] = Trace::of_text(&typed);
        let secret = Secret::new(&typed).unwrap();
        assert_eq!(trace.count(), 1, "where it was typed");
        drop(typed);
        wipe_stack();
        assert_eq!(trace.count(), 0);
        let plain = secret.reveal().unwrap();
        assert_eq!(trace.count(), 1, "while it is used");
        drop(plain);
        drop(secret.to_hand_over().unwrap());
        assert_eq!(trace.count(), 0);
    }

    #[test]
    fn a_secret_handed_over_is_read_by_another_of_the_persons_processes() {
        for text in TEXTS {
            let sent = Secret::new(text).unwrap().to_hand_over().unwrap();
            assert_eq!(&*Secret::received(sent).reveal().unwrap(), text);
        }
    }

    #[test]
    fn what_is_no_secret_is_an_error() {
        let sent = Secret::new("sesame").unwrap().to_hand_over().unwrap();
        for broken in [Vec::new(), sent[1..].to_vec(), vec![7; 16], vec![7; 4096]] {
            assert!(Secret::received(broken).reveal().is_err());
        }
    }

    #[test]
    fn neither_says_what_is_in_it() {
        let secret = Secret::new("sesame").unwrap();
        assert_eq!(format!("{secret:?}"), "Secret { .. }");
        assert_eq!(format!("{:?}", secret.reveal().unwrap()), "Plain { .. }");
    }
}
