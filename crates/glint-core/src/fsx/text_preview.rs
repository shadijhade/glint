//! The start of a file read as text for the preview pane, in its own encoding.

use super::Error;
use crate::archive;
use crate::host::async_runtime::spawn_blocking;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The most of a file that is read as text for a preview, in bytes.
pub const MOST_TEXT: usize = 4 << 20;

/// The start of a file, read as text.
#[derive(Clone)]
pub struct TextPreview {
    /// The decoded text. Empty when `binary` is set.
    pub text: String,
    /// Whether the file goes on past `text`.
    pub truncated: bool,
    /// Whether the file isn't text, and wasn't decoded.
    pub binary: bool,
    /// What the text was read as, when it isn't plain UTF-8 ("windows-1256", "UTF-16LE"…).
    pub encoding: Option<String>,
    /// Whether that was a guess (an older encoding, without a mark to say so).
    pub guessed: bool,
}

impl std::fmt::Debug for TextPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextPreview")
            .field("text_len", &self.text.len())
            .field("truncated", &self.truncated)
            .field("binary", &self.binary)
            .field("encoding", &self.encoding)
            .field("guessed", &self.guessed)
            .finish()
    }
}

/// The start of a file as text for the preview pane, `max_bytes` of it and no more than [`MOST_TEXT`]: in its own
/// encoding (detected, or `encoding` when one's chosen), and binary files are detected, not decoded.
///
/// # Errors
///
/// When `path` can't be opened or read, or from the task that reads it.
pub async fn read_text_preview(path: String, max_bytes: usize, encoding: Option<String>) -> Result<TextPreview, Error> {
    spawn_blocking(move || text_start(Path::new(&path), max_bytes, encoding.as_deref())).await?
}

/// [`read_text_preview`], on the calling thread.
///
/// # Errors
///
/// When `path` can't be opened or read.
pub(crate) fn text_start(path: &Path, max_bytes: usize, encoding: Option<&str>) -> Result<TextPreview, Error> {
    let limit = max_bytes.clamp(1024, MOST_TEXT);
    let archived = path.to_str().and_then(|path| archive::read_prefix(path, limit));
    let (bytes, truncated) = match archived {
        Some(read) => read?,
        None => file_start(path, limit)?,
    };
    Ok(decode_text_as(&bytes, truncated, encoding))
}

/// The first `limit` bytes of a file on disk, and whether there's more.
///
/// # Errors
///
/// When it can't be opened or read.
fn file_start(path: &Path, limit: usize) -> Result<(Vec<u8>, bool), Error> {
    let file = File::open(path).map_err(Error::File)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::File)?;
    let goes_on = bytes.len() > limit;
    bytes.truncate(limit);
    Ok((bytes, goes_on))
}

#[must_use]
#[cfg(test)]
pub(super) fn decode_text(bytes: &[u8], truncated: bool) -> TextPreview {
    decode_text_as(bytes, truncated, None)
}

/// `decode_text`, read as `encoding` when one's given (and known).
fn decode_text_as(bytes: &[u8], truncated: bool, encoding: Option<&str>) -> TextPreview {
    if let Some(label) = encoding
        && let Some(text) = crate::textenc::decode_as(bytes, label, truncated)
    {
        return TextPreview {
            text,
            truncated,
            binary: false,
            encoding: Some(label.to_string()),
            guessed: false,
        };
    }
    let decoded = crate::textenc::decode(bytes, truncated);
    let shown = (decoded.encoding != "UTF-8" && !decoded.binary).then(|| decoded.encoding.to_string());
    TextPreview {
        text: decoded.text,
        truncated,
        binary: decoded.binary,
        encoding: shown,
        guessed: decoded.guessed,
    }
}
