//! A video whose sound isn't decoded by Windows, for the engine to play: its file and that sound, as one source.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::decoded::Wav;
use super::session::address;
use crate::error::CallError;
use crate::media::sources;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use windows::Win32::Foundation::E_UNEXPECTED;
use windows::Win32::Media::MediaFoundation::{
    IMFAsyncCallback, IMFAsyncResult, IMFByteStream, IMFMediaEngineExtension, IMFMediaEngineExtension_Impl,
    IMFMediaSource, MF_E_UNEXPECTED, MF_MEDIA_ENGINE_CANPLAY, MF_MEDIA_ENGINE_CANPLAY_NOT_SUPPORTED,
    MF_OBJECT_MEDIASOURCE, MF_OBJECT_TYPE,
};
use windows::core::{BOOL, BSTR, Error, IUnknown, OutRef, Ref, implement};

/// The address an engine with [`Joined`] is sent to. It is of no kind that Windows knows, so the engine asks for it.
pub(super) const ADDRESS: &str = "glint-joined:";

/// Has an engine play the video at a path with a sound from elsewhere.
#[implement(IMFMediaEngineExtension)]
pub(super) struct Joined {
    video: PathBuf,
    /// The sound, until the engine has asked for it.
    sound: Mutex<Option<Wav>>,
}

impl Joined {
    pub(super) fn new(video: PathBuf, sound: Wav) -> Self {
        Self {
            video,
            sound: Mutex::new(Some(sound)),
        }
    }

    /// The two as one.
    ///
    /// # Errors
    ///
    /// When it was asked for before, or one of the two can't be opened.
    fn source(&self) -> Result<IMFMediaSource, CallError> {
        let sound = self.sound.lock().unwrap_or_else(PoisonError::into_inner).take();
        let sound = sound.ok_or_else(|| CallError::of("BeginCreateObject", Error::from_hresult(E_UNEXPECTED)))?;
        let video = sources::of_file(&self.video, &address(&self.video))?;
        let sound = sources::of_stream(&sound.into_stream(), "sound.wav")?;
        sources::joined([&video, &sound])
    }
}

impl IMFMediaEngineExtension_Impl for Joined_Impl {
    fn CanPlayType(&self, _: BOOL, _: &BSTR) -> windows::core::Result<MF_MEDIA_ENGINE_CANPLAY> {
        // It is asked of kinds of files, and this is none.
        Ok(MF_MEDIA_ENGINE_CANPLAY_NOT_SUPPORTED)
    }

    fn BeginCreateObject(
        &self,
        _: &BSTR,
        _: Ref<IMFByteStream>,
        kind: MF_OBJECT_TYPE,
        _: OutRef<IUnknown>,
        callback: Ref<IMFAsyncCallback>,
        state: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        if kind != MF_OBJECT_MEDIASOURCE {
            return Err(MF_E_UNEXPECTED.into());
        }
        // It is asked for on a thread of Media Foundation's, which may wait for it.
        sources::hand_over(&self.source()?, callback.ok()?, state.as_ref())?;
        Ok(())
    }

    fn CancelObjectCreation(&self, _: Ref<IUnknown>) -> windows::core::Result<()> {
        // It is there before `BeginCreateObject` ends.
        Ok(())
    }

    fn EndCreateObject(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<IUnknown> {
        // SAFETY: the engine passes on the live result that `hand_over` gave its callback.
        unsafe { result.ok()?.GetObject() }
    }
}
