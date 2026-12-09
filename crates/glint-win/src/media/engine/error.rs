//! Why the media engine couldn't open or play a file.

use crate::error::CallError;
use windows::Win32::Media::MediaFoundation::{
    MF_MEDIA_ENGINE_ERR, MF_MEDIA_ENGINE_ERR_ABORTED, MF_MEDIA_ENGINE_ERR_DECODE, MF_MEDIA_ENGINE_ERR_ENCRYPTED,
    MF_MEDIA_ENGINE_ERR_NETWORK, MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED,
};

/// Why the media engine couldn't open or play a file.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// Media Foundation didn't start, or the engine, its device or its source couldn't be set up.
    #[error(transparent)]
    Call(#[from] CallError),
    /// The engine stopped with an error (`MF_MEDIA_ENGINE_EVENT_ERROR`).
    #[error("the media engine stopped")]
    Stopped(#[source] MediaError),
    /// The engine lost a resource it plays with, such as its audio device (`MF_MEDIA_ENGINE_EVENT_RESOURCELOST`).
    #[error("the media engine lost a resource it plays with")]
    ResourceLost,
}

/// The error the media engine stopped with (`MF_MEDIA_ENGINE_ERR`, HTML's `MediaError`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    /// Reading the file was stopped (`MF_MEDIA_ENGINE_ERR_ABORTED`).
    #[error("reading the file was stopped")]
    Aborted,
    /// The file couldn't be read (`MF_MEDIA_ENGINE_ERR_NETWORK`).
    #[error("the file couldn't be read")]
    Network,
    /// The file couldn't be decoded (`MF_MEDIA_ENGINE_ERR_DECODE`).
    #[error("the file couldn't be decoded")]
    Decode,
    /// Windows has no codec or reader for the file (`MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED`).
    #[error("Windows has no codec or reader for the file")]
    NotSupported,
    /// The file is protected (`MF_MEDIA_ENGINE_ERR_ENCRYPTED`).
    #[error("the file is protected")]
    Encrypted,
    /// A code the engine documents no meaning for.
    #[error("the media engine's error {0}")]
    Other(usize),
}

impl MediaError {
    /// The error an `MF_MEDIA_ENGINE_EVENT_ERROR` event's first parameter names.
    pub(super) fn from_code(code: usize) -> Self {
        match i32::try_from(code).map(MF_MEDIA_ENGINE_ERR) {
            Ok(MF_MEDIA_ENGINE_ERR_ABORTED) => Self::Aborted,
            Ok(MF_MEDIA_ENGINE_ERR_NETWORK) => Self::Network,
            Ok(MF_MEDIA_ENGINE_ERR_DECODE) => Self::Decode,
            Ok(MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED) => Self::NotSupported,
            Ok(MF_MEDIA_ENGINE_ERR_ENCRYPTED) => Self::Encrypted,
            _ => Self::Other(code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_documented_code_has_its_error_and_any_other_is_kept() {
        let errors = [1, 2, 3, 4, 5].map(MediaError::from_code);
        assert_eq!(
            errors,
            [
                MediaError::Aborted,
                MediaError::Network,
                MediaError::Decode,
                MediaError::NotSupported,
                MediaError::Encrypted
            ]
        );
        assert_eq!(MediaError::from_code(0), MediaError::Other(0));
        assert_eq!(MediaError::from_code(usize::MAX), MediaError::Other(usize::MAX));
    }
}
