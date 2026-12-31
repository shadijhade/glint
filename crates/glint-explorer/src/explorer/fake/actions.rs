//! What the fake keeps for the menu actions: what it was asked, and what it answers.

use super::{Beside, FakeDisk, SizeCall, State, key};
use crate::explorer::actions_types::{Measured, PinState, QuarterTurn};
use crate::explorer::errors::SizesError;
use std::path::PathBuf;

impl FakeDisk {
    /// The next call of this kind fails with `message`: "reveal", "`forget_recent`", "`clear_recent`",
    /// "`restore_recent`", "wallpaper", "pin", "sizes", "export", "mount", "unmount".
    pub fn fail_action(&self, kind: &'static str, message: &str) {
        self.state.borrow_mut().act.fail.insert(kind, message.to_string());
    }

    /// Turning this picture fails with `message`.
    pub fn fail_rotating(&self, path: &str, message: &str) {
        self.state
            .borrow_mut()
            .act
            .fail_rotate
            .insert(key(path), message.to_string());
    }

    /// Marks a folder as one the index has: it measures as "index", instantly, and an index-only ask answers.
    pub fn set_indexed(&self, path: &str) {
        self.state.borrow_mut().act.indexed.insert(key(path));
    }

    /// What measuring this folder gives, instead of adding up the fake disk.
    pub fn set_measured(&self, path: &str, measured: Measured) {
        self.state.borrow_mut().act.measured.insert(key(path), measured);
    }

    /// Holds measuring back until the returned sender sends (or is dropped).
    #[must_use]
    pub fn hold_sizes(&self) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().act.sizes_gate = Some(wait);
        gate
    }

    /// What was shown in File Explorer.
    #[must_use]
    pub fn revealed(&self) -> Vec<Vec<PathBuf>> {
        self.state.borrow().act.revealed.clone()
    }

    /// What was taken out of Recent.
    #[must_use]
    pub fn forgotten(&self) -> Vec<Vec<String>> {
        self.state.borrow().act.forgotten.clone()
    }

    /// Each time it was told whether what is opened is noted for Recent.
    #[must_use]
    pub fn recent_kept(&self) -> Vec<bool> {
        self.state.borrow().act.recent_kept.clone()
    }

    /// Each time it was told whether listings and folder sizes say what is taken up on the disk.
    #[must_use]
    pub fn on_disk_wanted(&self) -> Vec<bool> {
        self.state.borrow().act.on_disk_wanted.clone()
    }

    /// Each time it was told whether Everything is asked for names and folder sizes.
    #[must_use]
    pub fn everything_wanted(&self) -> Vec<bool> {
        self.state.borrow().act.everything_wanted.clone()
    }

    /// What Everything answers for (`None`: it doesn't).
    pub fn set_everything(&self, answer: Option<Beside>) {
        self.state.borrow_mut().act.everything = answer;
    }

    /// How many times that was asked.
    #[must_use]
    pub fn everything_asked(&self) -> usize {
        self.state.borrow().act.everything_asked
    }

    /// What Glint's own list of recent files was to follow, each time.
    #[must_use]
    pub fn recent_followed(&self) -> Vec<glint_model::location::Moves> {
        self.state.borrow().act.recent_followed.clone()
    }

    /// Has Glint's own list of recent files hold `lines`, for it to be cleared.
    pub fn hold_recent(&self, lines: &[u8]) {
        self.state.borrow_mut().act.recent_held = lines.to_vec();
    }

    /// What Glint's own list of recent files holds: what it was given and what was put back, less what was cleared.
    #[must_use]
    pub fn recent_held(&self) -> Vec<u8> {
        self.state.borrow().act.recent_held.clone()
    }

    /// The pictures set as the desktop background.
    #[must_use]
    pub fn wallpapers(&self) -> Vec<PathBuf> {
        self.state.borrow().act.wallpapers.clone()
    }

    /// The pictures turned, each with the way it turned.
    #[must_use]
    pub fn rotated(&self) -> Vec<(PathBuf, QuarterTurn)> {
        self.state.borrow().act.rotated.clone()
    }

    /// The cloud pins set.
    #[must_use]
    pub fn pins(&self) -> Vec<(Vec<PathBuf>, PinState)> {
        self.state.borrow().act.pins.clone()
    }

    /// Every measuring asked for, in order.
    #[must_use]
    pub fn size_calls(&self) -> Vec<SizeCall> {
        self.state.borrow().act.sizing.clone()
    }

    /// The lanes asked to stop measuring.
    #[must_use]
    pub fn sizes_stopped(&self) -> Vec<String> {
        self.state.borrow().act.sizes_stopped.clone()
    }
}

/// The bytes of every file under a folder of the fake disk.
#[expect(clippy::disallowed_methods, reason = "the fake disk keys its folders by text")]
pub(super) fn tree_size(state: &State, folder: &str) -> u64 {
    let Some(found) = state.folders.get(&key(folder)) else {
        return 0;
    };
    found
        .entries
        .iter()
        .map(|e| {
            if e.dir {
                tree_size(state, &e.path.to_string_lossy())
            } else {
                e.size
            }
        })
        .sum()
}

/// A measuring failure that says `message`.
pub(super) fn sizes_failure(message: String) -> SizesError {
    let error = std::io::Error::other(message);
    SizesError::Sizes(glint_core::sizes::Error::Archive(glint_core::archive::Failure::from(
        error,
    )))
}
