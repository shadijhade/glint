//! Reads what videos and sound say of themselves. Only the parts of a file that say something are read, so one of many
//! gigabytes takes no longer than a small one.

pub mod audio;
pub mod codecs;
pub mod ebml;
pub mod inspect;
pub mod iso;
pub mod languages;
pub mod notes;
pub mod other;
pub mod reader;
pub mod riff;
pub mod sidecars;
pub mod types;

use types::{Attachment, AudioTrack, Chapter, Container, Cover, Place, SubtitleTrack, Tag, VideoTrack};

/// What a container says.
#[derive(Debug, Default)]
pub struct Parsed {
    /// Of itself.
    pub container: Container,
    /// Of its pictures.
    pub video: Vec<VideoTrack>,
    /// Of its sound.
    pub audio: Vec<AudioTrack>,
    /// Of its subtitles.
    pub subtitles: Vec<SubtitleTrack>,
    /// Where its chapters begin.
    pub chapters: Vec<Chapter>,
    /// What files there are in it.
    pub attachments: Vec<Attachment>,
    /// What else it says.
    pub tags: Vec<Tag>,
    /// The picture on its outside.
    pub cover: Option<Cover>,
    /// Where it was filmed.
    pub place: Option<Place>,
}

/// A text that says something.
#[must_use]
pub fn unless_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// A number that says something.
#[must_use]
pub fn unless_zero(number: f64) -> Option<f64> {
    (number != 0.0 && !number.is_nan()).then_some(number)
}

/// Whether one of these words, which are in small letters, stands in `text` by itself.
#[must_use]
pub fn has_word(text: &str, words: &[&str]) -> bool {
    let text = text.to_ascii_lowercase();
    let is_part = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    words.iter().any(|word| {
        text.match_indices(word).any(|(at, _)| {
            let bytes = text.as_bytes();
            let before = at.checked_sub(1).and_then(|at| bytes.get(at));
            !is_part(before) && !is_part(bytes.get(at + word.len()))
        })
    })
}
