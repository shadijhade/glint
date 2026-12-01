//! The two files being compared and where the answers come from.

use crate::kit::prelude::*;
use glint_core::filediff::{self, CompareOptions, TextCompare};
use glint_model::file_types::{PreviewKind, kind_of};
use glint_model::paths::base_name;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

// ---- The two files ----------------------------------------------------------------------------------------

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
    pub fn name(&self) -> String {
        base_name(&self.path).to_string()
    }
}

/// Whether `path` is a picture: by its name, as the file kinds say.
pub(super) fn is_picture(path: &str) -> bool {
    let entry = glint_model::entries::with_details(
        glint_model::entries::RawEntry {
            name: base_name(path).to_string(),
            path: Some(path.to_string()),
            ..Default::default()
        },
        "",
    );
    kind_of(&entry).preview == Some(PreviewKind::Image)
}

// ---- Where the answers come from ---------------------------------------------------------------------------

/// A boxed answer from glint-core (or a fake).
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// A window of both files' bytes: their sizes and the bytes from the same offset.
pub use glint_core::filediff::BytesWindow;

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

/// glint-core's answer, with its error as text.
pub(super) fn answer<T: 'static>(answer: impl Future<Output = Result<T, filediff::Error>> + Send + 'static) -> Fut<T> {
    Box::pin(async move { answer.await.map_err(|e| e.to_string()) })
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
