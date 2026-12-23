//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it. The ones that need only the kit and GPUI, the lock among them, are `glint_kit::testing`'s
//! and are re-exported here, so a test process has one lock.

pub use glint_kit::testing::{lock, open_window, set_rtl};

use crate::platform::dragdrop::{Answer as DropAnswer, DropEffect, DropPlace, Under};
use crate::{aware, core_bridge, state};
use glint_core::aware::Answer;
use glint_model::aware::{Clip, Part};
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::marks::Marks;
use glint_model::paths::{base_name, into_text};
use glint_model::plugins::page::Page;
use glint_model::store::{Backdrop, RemoteConnection};
use glint_win::shell::drag::DropEffect as Effects;
use glint_win::window::Point;
use glint_win::window::drop::{Drag, Keys};
use gpui_kit::{App, Task};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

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

/// The page of a plugin that `json` is, with `bytes` for its pictures.
///
/// # Panics
///
/// When it isn't one.
#[must_use]
pub fn page_of(json: &str, bytes: &[u8]) -> Page {
    let json = serde_json::from_str(json).unwrap_or_else(|error| panic!("{error}: {json}"));
    Page::read(json, bytes.into()).unwrap_or_else(|wrong| panic!("{wrong}"))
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

/// A clipboard that the test fills, for the [`Aware`](aware::Aware) entity to read.
#[derive(Clone, Default)]
pub struct Board {
    seq: Rc<Cell<u32>>,
    clip: Rc<RefCell<Clip>>,
}

impl Board {
    /// Puts `clip` on it, as a copy in another app would. The entity reads it when it next looks.
    pub fn put(&self, clip: Clip) {
        *self.clip.borrow_mut() = clip;
        self.seq.set(self.seq.get() + 1);
    }

    /// The entity's sources: this clipboard, and a probe that answers nothing.
    #[must_use]
    pub fn sources(&self) -> aware::Sources {
        let (seq, clip) = (self.seq.clone(), self.clip.clone());
        aware::Sources {
            probe: Rc::new(|_, _, _| async_channel::unbounded().1),
            clip_seq: Rc::new(move || seq.get()),
            clip: Rc::new(move |_| Task::ready(clip.borrow().clone())),
        }
    }
}

/// A drop answer that accepts, with the copy and move words for a folder on C: called `name`.
#[must_use]
pub fn under(name: &str) -> DropAnswer {
    DropAnswer::Accept(Under {
        name: name.into(),
        copy: "Copy to %1".into(),
        moves: "Move to %1".into(),
        place: DropPlace::Folder { drive: "C:".into() },
    })
}

/// A drag as File Explorer's is, with no key held: a drop may do anything, and nothing is asked for.
#[must_use]
pub fn plain_drag() -> Drag {
    Drag {
        at: Point { x: 0, y: 0 },
        keys: Keys::default(),
        right_button: false,
        allowed: Effects::COPY | Effects::MOVE | Effects::LINK,
        preferred: Effects::NONE,
    }
}

/// [`plain_drag`] with the key held that asks for `effect`.
#[must_use]
pub fn drag_for(effect: DropEffect) -> Drag {
    Drag {
        keys: Keys {
            shift: effect == DropEffect::Move,
            control: effect == DropEffect::Copy,
            alt: effect == DropEffect::Link,
        },
        ..plain_drag()
    }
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
