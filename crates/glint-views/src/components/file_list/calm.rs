//! The look every view's message shares (the list, the grid and the columns): one picture, one line, one action,
//! centred. The words differ by state; the shape does not.

use crate::actions;
use crate::components::keyed::keyed;
use crate::explorer::{Choosing, Explorer, Selection, Tab, TabId};
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Tokens};
use glint_model::paths::{Keeper, is_shadow_path};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A centred message: the frame the picture, the line, the note and the action go in.
pub(crate) fn centered(t: &Tokens, id: &'static str) -> Stateful<Div> {
    col()
        .id(id)
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(2.))
        .p(space(6.))
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
        .text_center()
}

/// The big faded icon over an empty place.
pub(crate) fn faded(t: &Tokens, name: IconName) -> Icon {
    icon(name).size(rems(2.)).text_color(t.muted_foreground.opacity(0.6))
}

/// The one line: what is the matter, in the strong ink.
pub(crate) fn title(t: &Tokens, text: SharedString) -> Div {
    div()
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.foreground)
        .max_w(rems(28.))
        .child(isolate(text))
}

/// Why a window that answers a program's dialog lists nothing where there is something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftOut {
    /// The files here are of other kinds than the one chosen.
    OtherKinds,
    /// There are only files here, and a folder is to be chosen.
    Files,
}

impl LeftOut {
    /// What `tab` lists nothing for. `None` when it lists something, or nothing for a reason that isn't the dialog's.
    pub(crate) fn of(explorer: &Explorer, tab: &Tab) -> Option<Self> {
        if !tab.rows.is_empty() || tab.rows.other_kinds == 0 {
            return None;
        }
        match explorer.choosing()? {
            Choosing::Files(_) => Some(Self::OtherKinds),
            // Words that no folder matches say so themselves.
            Choosing::Folder => (tab.filter.is_empty() && tab.find.is_none()).then_some(Self::Files),
        }
    }

    /// The message, in the view's own `centered` frame. Files of other kinds are a press away.
    pub(crate) fn message(self, centered: Stateful<Div>, t: &Tokens) -> AnyElement {
        let (picture, words) = match self {
            Self::OtherKinds => (IconName::File, t!("No files of this kind")),
            Self::Files => (IconName::Folder, t!("No folders here")),
        };
        let every = (self == Self::OtherKinds).then(|| {
            Button::new("show-every-file")
                .outline()
                .small()
                .label(t!("Show every file"))
                .on_click(|_, _, cx| {
                    crate::explorer::explorer(cx).update(cx, Explorer::ask_for_every_kind);
                })
        });
        centered
            .role(Role::Status)
            .aria_label(words.clone())
            .child(faded(t, picture))
            .child(title(t, words))
            .children(every)
            .test_support()
            .into_any_element()
    }
}

/// A folder with nothing in it, as far as its message has other words for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bare {
    /// An archive.
    Archive,
    /// One that takes no files: in an archive, of a previous version, or a server's list of shares.
    ReadOnly,
    /// A phone that lists no storage: it is locked, or shares its files with no PC yet.
    Device,
    /// Any other folder.
    Plain,
}

impl Bare {
    /// What the folder that `tab` shows is.
    pub(crate) fn of(tab: &Tab) -> Self {
        if matches!(tab.keeper(), Some(Keeper::Device(_))) {
            return Self::Device;
        }
        match tab.archive() {
            Some(archive) if archive.path.same(&tab.location) => Self::Archive,
            None if tab.shows_a_folder() && !is_shadow_path(&tab.location.text()) => Self::Plain,
            _ => Self::ReadOnly,
        }
    }

    /// The message, in the view's own `centered` frame.
    pub(crate) fn message(self, centered: Stateful<Div>, t: &Tokens, cx: &App) -> AnyElement {
        let words = match self {
            Self::Archive => t!("This archive is empty"),
            Self::Device => t!("Nothing to show yet"),
            Self::ReadOnly | Self::Plain => t!("This folder is empty"),
        };
        let advice = match self {
            Self::Archive | Self::ReadOnly => None,
            // For translators: “File transfer” is a choice that Android offers for the USB connection, and “Allow” is the
            // button of an iPhone that asks whether the PC may see its photos.
            Self::Device => Some(t!(
                "If this is a phone, unlock it and choose “File transfer” or “Allow” on it. What is on it then shows here by itself."
            )),
            Self::Plain => Some(keyed("Drop files here, or paste them with {0}.", &[&actions::Paste])),
        };
        let advice = advice.map(|advice| div().text_size(theme::size::XS).max_w(rems(28.)).child(advice));
        let picture = if self == Self::Device {
            faded(t, IconName::Smartphone).into_any_element()
        } else {
            let folder = crate::art::folder(px(72.), theme::folder_tone(cx), None, cx);
            div().opacity(0.9).child(folder).into_any_element()
        };
        centered
            .role(Role::Status)
            .aria_label(words.clone())
            .child(picture)
            .child(title(t, words))
            .children(advice)
            .test_support()
            .into_any_element()
    }
}

/// How long a "Loading…" waits before it shows at all, and how long it then takes to fade in: a folder that opens in
/// a blink never shows it, so there is no flash of a spinner between two folders.
const BUSY_WAIT: Duration = Duration::from_millis(220);
const BUSY_FADE: Duration = Duration::from_millis(110);

/// `element` shown after [`BUSY_WAIT`], fading in; at once under reduced motion.
pub(crate) fn after_a_beat(id: &'static str, element: impl IntoElement, reduce_motion: bool) -> AnyElement {
    let element = div().size_full().child(element);
    if reduce_motion {
        return element.into_any_element();
    }
    let total = BUSY_WAIT + BUSY_FADE;
    element
        .with_animation(id, Animation::new(total), move |element, delta| {
            let passed = total.mul_f32(delta);
            let along = passed.saturating_sub(BUSY_WAIT).as_secs_f32() / BUSY_FADE.as_secs_f32();
            element.opacity(along.clamp(0., 1.))
        })
        .into_any_element()
}

/// The most rows that ease in at once: a "select all" of a folder just lands.
const MOST_EASED: usize = 200;
/// How long the overlay of an easing row is kept: the fade, and a little more.
const EASED_FOR: Duration = Duration::from_millis(170);

/// Which rows were selected just now, so their fill eases in (`motion::FAST`) instead of switching on. A view keeps
/// one and reads it each frame: a frame whose selection is the last frame's asks one pointer comparison and
/// returns the set it has, so a row that isn't changing costs nothing.
#[derive(Default)]
pub(crate) struct Eased {
    seen: Selection,
    tab: Option<TabId>,
    fresh: Arc<HashSet<PathBuf>>,
    since: Option<Instant>,
    /// Counts the changes, so each one's animations are new ones.
    turn: usize,
    wait: Option<Task<()>>,
}

impl Eased {
    /// The rows to ease in now (empty almost always) and the turn they belong to.
    pub(crate) fn read<V: 'static>(
        &mut self,
        tab: TabId,
        selection: &Selection,
        cx: &mut Context<V>,
    ) -> (Arc<HashSet<PathBuf>>, usize) {
        let now = cx.background_executor().now();
        if self.tab == Some(tab) && self.seen.same_paths(selection) {
            // Eased in: the rows' own fill is the same colour, the overlay can go.
            if self
                .since
                .is_some_and(|since| now.saturating_duration_since(since) > EASED_FOR)
            {
                self.fresh = Arc::new(HashSet::new());
                self.since = None;
            }
            return (self.fresh.clone(), self.turn);
        }
        let same_tab = self.tab == Some(tab);
        let fresh: HashSet<PathBuf> = if same_tab && !cx.reduce_motion() && selection.len() <= MOST_EASED {
            selection
                .iter()
                .filter(|path| !self.seen.contains(path))
                .map(Path::to_path_buf)
                .collect()
        } else {
            HashSet::new()
        };
        self.tab = Some(tab);
        self.seen = selection.clone();
        if fresh.is_empty() {
            self.fresh = Arc::new(HashSet::new());
            self.since = None;
            self.wait = None;
        } else {
            self.fresh = Arc::new(fresh);
            self.since = Some(now);
            self.turn = self.turn.wrapping_add(1) & 0xFFFF;
            // A frame after it has eased in takes the overlay off.
            self.wait = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(EASED_FOR + Duration::from_millis(20))
                    .await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
        (self.fresh.clone(), self.turn)
    }
}

/// The overlay that fades a just-selected row's fill in, under the row's text. It is there to be seen from its
/// first frame: the selection stays in sight while the arrows move it down a list.
pub(crate) fn easing_fill(id: (&'static str, usize), fill: impl Into<Background>, radius: Pixels) -> impl IntoElement {
    let fill = fill.into();
    arrives(id, div().absolute().inset_0().rounded(radius).bg(fill), Arrival::fade())
}
