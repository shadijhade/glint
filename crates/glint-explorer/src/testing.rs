//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it. The ones that need only the kit and GPUI, the lock among them, are `glint_kit::testing`'s
//! and are re-exported here, so a test process has one lock.

pub use glint_kit::testing::{lock, open_window, set_rtl};

use crate::platform::dragdrop::{Answer as DropAnswer, Under};
use crate::{core_bridge, state};
use glint_core::aware::Answer;
use glint_model::aware::Part;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::marks::Marks;
use glint_model::paths::{base_name, into_text};
use glint_model::store::{Backdrop, RemoteConnection};
use gpui_kit::App;
use std::cell::RefCell;
use std::path::Path;

/// The explorer's part of the app's start, minus what needs the real PC: the kit's part
/// (`glint_kit::testing::init`), the settings without Mica, and core without its housekeeping threads. After this a
/// test can open windows.
pub fn init(cx: &mut App) {
    glint_kit::testing::init(cx);
    state::init(cx);
    state::update(cx, |settings| settings.backdrop = Backdrop::Solid);
    core_bridge::init_with(cx, false);
}

/// A text preview answer holding `text`, whole and in the default encoding.
#[must_use]
pub fn read_of(text: &str) -> glint_core::fsx::TextPreview {
    glint_core::fsx::TextPreview {
        text: text.to_string(),
        truncated: false,
        binary: false,
        encoding: None,
        guessed: false,
    }
}

/// The listing's entry for the file at `path`, of which nothing more is known.
#[must_use]
pub fn entry_of(path: &str) -> FileEntry {
    let raw = RawEntry {
        name: base_name(path).into(),
        path: Some(path.into()),
        ..Default::default()
    };
    with_details(raw, "")
}

/// Answers the `call`th probe a fake aware source was asked, as its worker would.
///
/// # Panics
///
/// When there is no `call`th probe, or its channel is closed.
pub fn send_answer(senders: &RefCell<Vec<async_channel::Sender<Answer>>>, call: usize, path: &str, part: Part) {
    let sender = senders.borrow()[call].clone();
    assert!(
        sender
            .try_send(Answer {
                path: path.into(),
                part
            })
            .is_ok()
    );
}

/// A drop answer that accepts, with the copy and move words for a target called `name`.
#[must_use]
pub fn under(name: &str) -> DropAnswer {
    DropAnswer::Accept(Under {
        name: name.into(),
        copy: "Copy to %1".into(),
        moves: "Move to %1".into(),
        always_move: false,
    })
}

/// A remote connection with only an id, a name and an endpoint.
#[must_use]
pub fn share(id: &str, name: &str, endpoint: &str) -> RemoteConnection {
    RemoteConnection {
        id: id.into(),
        name: name.into(),
        endpoint: endpoint.into(),
        ..Default::default()
    }
}

/// Some marks: a label, tags and a comment.
#[must_use]
pub fn marks(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
    Marks {
        label: label.map(str::to_string),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: comment.map(str::to_string),
    }
}

/// The last part of `path` as text, which is how the tests name items.
#[must_use]
pub fn name_of(path: &Path) -> String {
    into_text(path.file_name().unwrap_or(path.as_os_str()))
}
