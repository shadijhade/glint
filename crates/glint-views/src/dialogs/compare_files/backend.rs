//! The two files being compared and where the answers come from.

use crate::core_bridge;
use crate::kit::prelude::*;
use glint_core::filediff::{self, CompareOptions, TextCompare};
use glint_core::host::async_runtime::JoinError;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_types::{PreviewKind, is_photoshop, is_postscript, kind_of};
use glint_model::paths::base_name;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

/// One of the two files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub path: String,
}

impl Side {
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }

    /// Its file name.
    #[must_use]
    pub fn name(&self) -> String {
        base_name(&self.path).to_string()
    }
}

/// The file at `path` as the file kinds ask about it: by its name alone.
pub(super) fn entry_of(path: &str) -> FileEntry {
    let named = RawEntry {
        name: base_name(path).into(),
        path: Some(path.into()),
        ..Default::default()
    };
    with_details(named, "")
}

/// Whether `path` is a picture whose pixels are read here or by Windows' codecs: by its name, as the file kinds say. An
/// EPS drawing and a document of Photoshop's are compared as any other file.
pub(super) fn is_picture(path: &str) -> bool {
    let entry = entry_of(path);
    kind_of(&entry).preview == Some(PreviewKind::Image) && !is_postscript(&entry) && !is_photoshop(&entry)
}

/// Why two files weren't compared, or their bytes weren't read.
#[derive(Debug, thiserror::Error)]
pub enum CompareError {
    #[error(transparent)]
    Read(#[from] filediff::Error),
    /// The call on core's runtime panicked or was stopped.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A boxed answer from glint-core (or a fake).
pub(super) type Fut<T> = Pin<Box<dyn Future<Output = Result<T, CompareError>> + Send>>;

/// Runs `call` on core's runtime, so the window's thread doesn't wait.
///
/// # Errors
///
/// When the call fails, or the task that runs it panics or is cancelled.
pub(super) async fn run<T: Send + 'static>(call: Fut<T>) -> Result<T, CompareError> {
    core_bridge::call(call).await
}

/// A window of both files' bytes: their sizes and the bytes from the same offset.
pub(super) use glint_core::filediff::BytesWindow;

/// What the dialog asks of glint-core: glint-core in the app ([`CoreBackend`]), a fake in tests.
pub trait Backend: Send + Sync + 'static {
    /// `compare_text_files`: the two files as text.
    fn compare_text(&self, left: &str, right: &str, options: CompareOptions) -> Fut<TextCompare>;
    /// `compare_bytes`: up to `len` bytes of each file from `offset`.
    fn bytes(&self, left: &str, right: &str, offset: u64, len: u32) -> Fut<BytesWindow>;
    /// `next_byte_difference`.
    fn next_difference(&self, left: &str, right: &str, from: u64) -> Fut<Option<u64>>;
    /// `prev_byte_difference`.
    fn prev_difference(&self, left: &str, right: &str, before: u64) -> Fut<Option<u64>>;
}

/// glint-core.
pub struct CoreBackend;

/// glint-core's answer.
pub(super) fn answer<T: 'static>(answer: impl Future<Output = Result<T, filediff::Error>> + Send + 'static) -> Fut<T> {
    Box::pin(async move { Ok(answer.await?) })
}

impl Backend for CoreBackend {
    fn compare_text(&self, left: &str, right: &str, options: CompareOptions) -> Fut<TextCompare> {
        let (left, right) = (PathBuf::from(left), PathBuf::from(right));
        answer(filediff::compare_text_files(left, right, Some(options)))
    }

    fn bytes(&self, left: &str, right: &str, offset: u64, len: u32) -> Fut<BytesWindow> {
        let (left, right) = (PathBuf::from(left), PathBuf::from(right));
        answer(filediff::compare_bytes(left, right, offset, len))
    }

    fn next_difference(&self, left: &str, right: &str, from: u64) -> Fut<Option<u64>> {
        let (left, right) = (PathBuf::from(left), PathBuf::from(right));
        answer(filediff::next_byte_difference(left, right, from))
    }

    fn prev_difference(&self, left: &str, right: &str, before: u64) -> Fut<Option<u64>> {
        let (left, right) = (PathBuf::from(left), PathBuf::from(right));
        answer(filediff::prev_byte_difference(left, right, before))
    }
}
