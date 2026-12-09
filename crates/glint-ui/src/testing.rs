//! Helpers for the headless window tests (compiled for tests only). The ones that need only the kit and GPUI, the
//! lock among them, are `glint_kit::testing`'s and are re-exported here.

pub(crate) use glint_kit::testing::{
    Host, bounds_of, click, click_label, element, frames, has, has_id, lock, open_window, press, role_of, set_rtl,
    settle, settle_notifications, type_into,
};

use crate::components::status_bar::index::{Index, IndexState, Volume};
use crate::kit::prelude::Role;
use crate::platform::dragdrop::{Answer as DropAnswer, Under};
use crate::{core_bridge, state};
use glint_core::aware::Answer;
use glint_model::aware::Part;
use glint_model::marks::Marks;
use glint_model::paths::into_text;
use glint_model::store::{Backdrop, RemoteConnection};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, AppContext as _, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::Path;

/// The start-up sequence of `run`, minus what needs the real PC: the kit's part (`glint_kit::testing::init`), the
/// settings without Mica, no housekeeping threads. After this a test can open windows.
pub(crate) fn init(cx: &mut App) {
    glint_kit::testing::init(cx);
    state::init(cx);
    state::update(cx, |settings| settings.backdrop = Backdrop::Solid);
    // Hop mode's switch is the process's too: a test that ended with it on would hide the next one's cards.
    crate::components::hop::off_for_tests();
    core_bridge::init_with(cx, false);
    crate::about::init(cx);
}

/// An app with the skeleton's globals and a window with an empty [`Host`] view.
pub(crate) fn window(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(init);
    open_window(cx, |_, cx| cx.new(|_| Host)).0
}

/// A text preview answer holding `text`, whole and in the default encoding.
pub(crate) fn read_of(text: &str) -> glint_core::fsx::TextPreview {
    glint_core::fsx::TextPreview {
        text: text.to_string(),
        truncated: false,
        binary: false,
        encoding: None,
        guessed: false,
    }
}

/// An index status with no version or error.
pub(crate) fn index(state: IndexState, volumes: Vec<Volume>) -> Index {
    Index {
        state,
        version: None,
        volumes,
        error: None,
    }
}

/// Renders a frame, then gives the role and label of the peek card, if it is up.
pub(crate) fn card(cx: &mut VisualTestContext) -> Option<(Option<Role>, String)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find("peek-card")
            .map(|card| (card.role(), card.label().unwrap_or_default().to_string()))
    })
}

/// Answers the `call`th probe a fake aware source was asked, as its worker would.
pub(crate) fn send_answer(senders: &RefCell<Vec<async_channel::Sender<Answer>>>, call: usize, path: &str, part: Part) {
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
pub(crate) fn under(name: &str) -> DropAnswer {
    DropAnswer::Accept(Under {
        name: name.into(),
        copy: "Copy to %1".into(),
        moves: "Move to %1".into(),
        always_move: false,
    })
}

/// A remote connection with only an id, a name and an endpoint.
pub(crate) fn share(id: &str, name: &str, endpoint: &str) -> RemoteConnection {
    RemoteConnection {
        id: id.into(),
        name: name.into(),
        endpoint: endpoint.into(),
        ..Default::default()
    }
}

/// Some marks: a label, tags and a comment.
pub(crate) fn marks(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
    Marks {
        label: label.map(str::to_string),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: comment.map(str::to_string),
    }
}

/// The last part of `path` as text, which is how the tests name items.
pub(crate) fn name_of(path: &Path) -> String {
    into_text(path.file_name().unwrap_or(path.as_os_str()))
}
