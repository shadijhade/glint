//! Why the media engine couldn't open or play a file.

use crate::error::CallError;
use windows::Win32::Media::MediaFoundation::{
    MF_E_AUDIO_PLAYBACK_DEVICE_IN_USE, MF_E_AUDIO_PLAYBACK_DEVICE_INVALIDATED, MF_E_AUDIO_SERVICE_NOT_RUNNING,
    MF_E_CANNOT_CREATE_SINK, MF_E_NO_AUDIO_PLAYBACK_DEVICE, MF_MEDIA_ENGINE_ERR, MF_MEDIA_ENGINE_ERR_ABORTED,
    MF_MEDIA_ENGINE_ERR_DECODE, MF_MEDIA_ENGINE_ERR_ENCRYPTED, MF_MEDIA_ENGINE_ERR_NETWORK,
    MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED,
};
use windows::core::HRESULT;

/// Why the media engine couldn't open or play a file.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// Media Foundation didn't start, or the engine or its source couldn't be set up.
    #[error(transparent)]
    Call(#[from] CallError),
    /// The engine stopped with an error (`MF_MEDIA_ENGINE_EVENT_ERROR`).
    #[error("the media engine stopped: {error}")]
    Stopped {
        /// What the engine says went wrong.
        error: MediaError,
        /// Windows' error code, when the engine gave one.
        #[source]
        code: Option<windows::core::Error>,
    },
    /// The [`Decoder`](super::Decoder) of a sound gave nothing.
    #[error("the sound couldn't be decoded")]
    Decoder(#[source] std::io::Error),
    /// The engine lost a resource it plays with (`MF_MEDIA_ENGINE_EVENT_RESOURCELOST`).
    #[error("the media engine lost a resource it plays with")]
    ResourceLost,
}

impl EngineError {
    /// The error an `MF_MEDIA_ENGINE_EVENT_ERROR` event's parameters describe: an `MF_MEDIA_ENGINE_ERR` code, and an
    /// `HRESULT` or 0.
    pub(super) fn stopped(code: usize, hresult: u32) -> Self {
        Self::Stopped {
            error: MediaError::from_code(code),
            code: windows_error(hresult),
        }
    }

    /// The error of a video whose pictures can't be decoded, which the engine would go on with as sound alone
    /// (`MF_MEDIA_ENGINE_EVENT_STREAMRENDERINGERROR`).
    pub(super) fn no_picture(hresult: u32) -> Self {
        Self::Stopped {
            error: MediaError::NotSupported,
            code: windows_error(hresult),
        }
    }

    /// Whether a file of sound alone couldn't be played for want of a device to play it on.
    #[must_use]
    pub fn is_no_device(&self) -> bool {
        match self {
            Self::Stopped { code: Some(code), .. } => is_no_device(code.code()),
            _ => false,
        }
    }
}

/// Whether a sound failed with `code` for want of a device to play it on: there is none, another program has it for
/// itself, or Windows' service for them doesn't run.
pub(super) fn is_no_device(code: HRESULT) -> bool {
    [
        MF_E_NO_AUDIO_PLAYBACK_DEVICE,
        MF_E_AUDIO_PLAYBACK_DEVICE_IN_USE,
        MF_E_AUDIO_PLAYBACK_DEVICE_INVALIDATED,
        MF_E_AUDIO_SERVICE_NOT_RUNNING,
        // What the engine says of any of them when there is nothing but the sound.
        MF_E_CANNOT_CREATE_SINK,
    ]
    .contains(&code)
}

/// Windows' error of an event's `HRESULT`, which is 0 when the engine gave none.
fn windows_error(hresult: u32) -> Option<windows::core::Error> {
    (hresult != 0).then(|| windows::core::Error::from_hresult(HRESULT(hresult.cast_signed())))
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
    /// The error an `MF_MEDIA_ENGINE_ERR` code names.
    fn from_code(code: usize) -> Self {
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
    use windows::Win32::Media::MediaFoundation::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;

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

    #[test]
    fn a_stop_keeps_windows_code_when_the_engine_gives_one() {
        let unsupported = MF_E_UNSUPPORTED_BYTESTREAM_TYPE;
        let EngineError::Stopped { error, code } = EngineError::stopped(4, unsupported.0.cast_unsigned()) else {
            panic!("an error event is a stop");
        };
        assert_eq!(error, MediaError::NotSupported);
        assert_eq!(code.map(|code| code.code()), Some(unsupported));
        let EngineError::Stopped { error, code } = EngineError::stopped(3, 0) else {
            panic!("an error event is a stop");
        };
        assert_eq!(error, MediaError::Decode);
        assert!(code.is_none(), "0 is no code");
    }

    #[test]
    fn a_missing_sound_device_is_told_from_a_missing_codec() {
        let stopped = |code: HRESULT| EngineError::stopped(4, code.0.cast_unsigned());
        assert!(stopped(MF_E_CANNOT_CREATE_SINK).is_no_device());
        assert!(!stopped(MF_E_UNSUPPORTED_BYTESTREAM_TYPE).is_no_device());
        assert!(!EngineError::stopped(4, 0).is_no_device());
    }
}
