//! The preview's states, as every kind of preview shows them: what is in the middle of the pane.

use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::FileEntry;
use glint_model::file_types::{Kind, kind_of, type_label};
use std::time::Duration;

/// A spinner shows only for what takes a moment.
const SPINNER_AFTER: Duration = Duration::from_millis(300);
/// How large a file's kind is drawn where the file itself isn't.
const ART: Pixels = px(88.);

/// The middle of the pane: a column, centred, in small muted text. The caller adds the children.
pub fn centered(cx: &App) -> Div {
    let t = theme::tokens(cx);
    col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(3.))
        .p(space(6.))
        .text_center()
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
}

/// "This file is empty." in the middle of the pane.
pub fn empty(cx: &App) -> impl IntoElement {
    centered(cx)
        .id("preview-empty")
        .role(Role::Status)
        .aria_label(t!("This file is empty."))
        .test_support()
        .child(t!("This file is empty."))
}

/// A line of the pane's own words, in the middle of it, wrapped at 24 rem.
pub fn sentence(text: impl Into<SharedString>) -> Div {
    div().max_w(rems(24.)).min_w_0().child(text.into())
}

/// The line under a text that goes on past what is shown of it.
pub fn only_the_start(cx: &App) -> impl IntoElement + use<> {
    let t = theme::tokens(cx);
    let text = t!("Preview shows the beginning of the file. Open it to see the rest.");
    div()
        .id("preview-only-the-start")
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .flex_none()
        .px(space(4.))
        .pt(space(1.))
        .pb(space(3.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(text)
}

/// The file's kind, large, with why it isn't shown (or nothing to show). `extra` goes below the note (the password
/// form).
pub fn big_icon(
    entry: &FileEntry,
    note: Option<SharedString>,
    extra: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement {
    let label: SharedString = type_label(entry).into();
    let mut body = centered(cx)
        .id("preview-icon")
        .role(Role::Group)
        .aria_label(label)
        .test_support()
        .child(crate::art::kind(kind_of(entry), ART, cx));
    if let Some(note) = note {
        body = body.child(
            sentence(note.clone())
                .id("preview-note")
                .role(Role::Status)
                .aria_label(note)
                .test_support(),
        );
    }
    if let Some(extra) = extra {
        body = body.child(extra);
    }
    body
}

/// One icon and a sentence or two, in the middle of the pane: a cloud for online-only, a lock for closed.
pub fn icon_and_text(
    name: IconName,
    color: Hsla,
    id: &'static str,
    text: SharedString,
    extra: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement {
    let mut body = centered(cx)
        .id(id)
        .role(Role::Group)
        .aria_label(text.clone())
        .test_support()
        .child(icon(name).size(px(56.)).flex_none().text_color(color))
        .child(sentence(text));
    if let Some(extra) = extra {
        body = body.child(extra);
    }
    body
}

/// A file still being read: its kind and its name at once, and a spinner once it takes a moment. The spinner's line has
/// its place from the start, so nothing moves when it comes.
pub struct Waiting {
    kind: &'static Kind,
    name: SharedString,
    /// What is being done, when it is more than reading the file ("Extracting from the archive…").
    what: Option<SharedString>,
    late: bool,
    _later: Task<()>,
}

impl Waiting {
    /// Starts the clock for `entry`; `what` is said beside the spinner.
    pub fn new(entry: &FileEntry, what: Option<SharedString>, cx: &mut Context<Self>) -> Self {
        let later = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPINNER_AFTER).await;
            this.update(cx, |this, cx| {
                this.late = true;
                cx.notify();
            })
            .ok();
        });
        Waiting {
            kind: kind_of(entry),
            name: entry.name.clone().into(),
            what,
            late: false,
            _later: later,
        }
    }

    /// Whether the spinner is up.
    #[cfg(test)]
    #[must_use]
    pub fn is_late(&self) -> bool {
        self.late
    }
}

impl Render for Waiting {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let late = self.late.then(|| Spinner::new().color(t.primary));
        centered(cx)
            .id("preview-waiting")
            .role(Role::Status)
            .aria_label(t!("Loading {name}", name = self.name.clone()))
            .test_support()
            .child(crate::art::kind(self.kind, ART, cx))
            .child(sentence(isolate(self.name.clone())).truncate())
            .child(
                row_start()
                    .h(space(5.))
                    .flex_none()
                    .items_center()
                    .gap(space(2.))
                    .children(late)
                    .children(self.what.clone().filter(|_| self.late)),
            )
    }
}
