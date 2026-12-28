//! The preview's states, as every kind of preview shows them: what is in the middle of the pane.

use crate::components::file_grid::thumbnail::picture_of;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::{FileEntry, is_archived, is_on_device};
use glint_model::file_types::type_label;
use std::time::Duration;

/// A spinner shows only for what takes a moment.
const SPINNER_AFTER: Duration = Duration::from_millis(300);
/// How large a file's kind is drawn where the file itself isn't.
const ART: Pixels = px(88.);

/// A column of small muted text, in the middle of what is around it while there is room for all of it, else from the
/// top on, to be scrolled.
pub fn column(cx: &App) -> Div {
    let t = theme::tokens(cx);
    col()
        .w_full()
        .min_h_full()
        .items_center()
        .justify_center()
        .gap(space(3.))
        .p(space(6.))
        .text_center()
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
}

/// What is in the middle of the pane: a [`column()`], which scrolls where the pane is too low for it.
#[derive(IntoElement)]
pub struct Middle {
    id: &'static str,
    role: Role,
    name: SharedString,
    column: Div,
}

/// The middle of the pane, found by `id` and known to a screen reader as a `role` called `name`. The caller adds the
/// children.
pub fn middle(id: &'static str, role: Role, name: impl Into<SharedString>, cx: &App) -> Middle {
    Middle {
        id,
        role,
        name: name.into(),
        column: column(cx),
    }
}

impl ParentElement for Middle {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.column.extend(elements);
    }
}

/// Styles its column.
impl Styled for Middle {
    fn style(&mut self) -> &mut StyleRefinement {
        self.column.style()
    }
}

impl RenderOnce for Middle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window.use_keyed_state("preview-middle-scroll", cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx).clone();
        div()
            .id(self.id)
            .role(self.role)
            .aria_label(self.name)
            .test_support()
            .relative()
            .size_full()
            .min_h_0()
            .child(keeps_wheel(&scroll))
            .child(
                div()
                    .id("preview-middle")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(self.column),
            )
            .vertical_scrollbar(&scroll)
    }
}

/// "This file is empty." in the middle of the pane.
pub fn empty(cx: &App) -> Middle {
    let empty = t!("This file is empty.");
    middle("preview-empty", Role::Status, empty.clone(), cx).child(empty)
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

/// The file's kind, drawn large where the file itself isn't shown.
pub fn kind_picture(entry: &FileEntry, cx: &App) -> impl IntoElement + use<> {
    picture_of(entry, ART, cx)
}

/// The file's kind in the middle of the pane, and nothing else.
pub fn big_icon(entry: &FileEntry, cx: &App) -> Middle {
    middle("preview-icon", Role::Group, type_label(entry), cx).child(kind_picture(entry, cx))
}

/// An icon and a sentence or two, in the middle of the pane: a cloud for online-only, a lock for what is closed.
pub fn icon_and_text(id: &'static str, name: IconName, color: Hsla, text: SharedString, cx: &App) -> Middle {
    middle(id, Role::Group, text.clone(), cx)
        .child(icon(name).size(px(56.)).flex_none().text_color(color))
        .child(sentence(text))
}

/// What a [`Waiting`] shows: the kind and the name, and once it is `late` a spinner beside `what` is being done. Their
/// line has its place from the start, so nothing moves when they come.
fn loading(entry: &FileEntry, what: Option<SharedString>, late: bool, cx: &App) -> Middle {
    let color = theme::tokens(cx).primary;
    let name = SharedString::from(entry.name.clone());
    middle(
        "preview-waiting",
        Role::Status,
        t!("Loading {name}", name = name.clone()),
        cx,
    )
    .child(kind_picture(entry, cx))
    .child(sentence(isolate(name)).truncate())
    .child(
        row_start()
            .h(space(5.))
            .flex_none()
            .items_center()
            .gap(space(2.))
            .children(late.then(|| Spinner::new().color(color)))
            .children(what.filter(|_| late)),
    )
}

/// What a [`Waiting`] shows before its spinner, for a file whose turn hasn't come yet.
pub fn before_waiting(entry: &FileEntry, cx: &App) -> Middle {
    loading(entry, None, false, cx)
}

/// What is done before `entry` can be read, for one that has to be copied to this PC's disk first: from an archive or a
/// phone.
#[must_use]
pub fn copied_first(entry: &FileEntry) -> Option<SharedString> {
    if is_archived(entry) {
        Some(t!("Extracting from the archive…"))
    } else if is_on_device(entry) {
        // For translators: the device is a phone, a camera or a player that is plugged in.
        Some(t!("Copying from the device…"))
    } else {
        None
    }
}

/// A file still being read: its kind and its name at once, and a spinner once it takes a moment.
pub struct Waiting {
    entry: FileEntry,
    /// What is being done, when it is more than reading the file ([`copied_first`]).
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
            entry: entry.clone(),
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
        loading(&self.entry, self.what.clone(), self.late, cx)
    }
}
