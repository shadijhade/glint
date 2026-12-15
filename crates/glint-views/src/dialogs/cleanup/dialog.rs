//! The dialog view and the functions that open it.

use super::LANE;
use super::model::{Cleanup, CleanupEvent, Outcome, remember_kind};
use super::rules::{Helper, Ignored, Kind, Line, Options, Ready, Source, core_source, entry_of, size_at, size_titles};
use crate::components::file_grid::thumbnail::{self, Thumbnails, Want};
use crate::explorer::{self, LaunchTarget};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::file_types::is_picture_or_video;
use glint_model::format::{format_size, now_ms};
use glint_model::location::Location;
use glint_model::paths::base_name;
use gpui_kit::UniformListScrollHandle;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

/// A line of the results is this tall (a picture's thumbnail fits). Every line is, so the list is virtualized: it can
/// hold 5,000.
const ROW: Rems = rems(3.);
/// A thumbnail's square, in logical pixels.
const THUMB: f32 = 40.;
/// Lines past the ones on screen whose thumbnails are asked for early.
const OVERSCAN: usize = 8;
/// The share of the window's height the dialog may take, and what the rest of it needs, in rems.
const OF_WINDOW: f32 = 0.88;
const OTHER_REMS: f32 = 17.;

/// Identifies the notice that says what was recycled, so a second one replaces the first.
struct RecycledToast;

/// How many rows a results viewport `height` tall holds: a page for Page Up and Page Down.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a viewport's height is a positive, bounded number of pixels; a page is its whole rows"
)]
pub(super) fn page_rows(height: Pixels, rem: Pixels) -> usize {
    ((height / ROW.to_pixels(rem)).floor().max(1.)) as usize
}

mod chrome;
mod frame;
mod lines;
mod notices;

use frame::Snap;

/// The dialog: kinds at the start, the results beside them, the helpers and the big button under them.
pub struct CleanupDialog {
    model: Entity<Cleanup>,
    thumbs: Entity<Thumbnails>,
    viewer: EntityId,
    focus: FocusHandle,
    /// The dialog's content as a whole: where focus goes when the control that had it goes away.
    root_focus: FocusHandle,
    /// One for each kind in the list, in `Kind::ALL` order (the arrow keys move between them).
    pub(super) tab_focus: Rc<Vec<FocusHandle>>,
    /// The "At least" box (Big files).
    pub(super) at_least: Entity<SelectState<Vec<SharedString>>>,
    scroll: UniformListScrollHandle,
    /// The line the keyboard is on.
    cursor: usize,
    /// Each line's reveal and ignore buttons' focus handles, by line, made when it is first drawn. Only
    /// the cursor line's are tab stops, so the ring holds one pair however many rows are on screen.
    pub(super) row_focus: RefCell<HashMap<usize, [FocusHandle; 2]>>,
    /// How many rows the results' viewport holds: a page for Page Up and Page Down (set as it lays out).
    page: usize,
    /// What the thumbnail service was last told is on screen.
    shown: u64,
    _subscriptions: Vec<Subscription>,
}

impl CleanupDialog {
    /// The dialog over `model`.
    pub fn new(model: Entity<Cleanup>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        crate::dialogs::refresh_on_f5(cx, |this, window, cx| {
            {
                this.park_focus(window, cx);
                this.model.update(cx, Cleanup::refresh);
            };
        });
        let thumbs = thumbnail::thumbnails(cx);
        let viewer = cx.entity_id();
        let service = thumbs.clone();
        let options = model.read(cx).options();
        let at_least = cx.new(|cx| SelectState::new(size_titles(), size_at(options.at_least), window, cx));
        let subscriptions = vec![
            cx.subscribe(&at_least, |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(title)) = event {
                    this.pick_size(title, cx);
                }
            }),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&thumbs, |_, _, cx| cx.notify()),
            cx.subscribe_in(&model, window, |_, _, event: &CleanupEvent, window, cx| {
                Self::say(event, window, cx);
            }),
            // Closing the dialog lets go of its pictures.
            cx.on_release(move |_, cx| {
                service.update(cx, |thumbs, cx| {
                    thumbs.release(viewer, cx);
                    thumbs.forget_lane(LANE, cx);
                });
            }),
        ];
        CleanupDialog {
            model,
            thumbs,
            viewer,
            focus: cx.focus_handle().tab_stop(true),
            root_focus: cx.focus_handle(),
            tab_focus: Rc::new(Kind::ALL.iter().map(|_| cx.focus_handle()).collect()),
            at_least,
            scroll: UniformListScrollHandle::new(),
            cursor: 0,
            row_focus: RefCell::new(HashMap::new()),
            page: 1,
            shown: 0,
            _subscriptions: subscriptions,
        }
    }

    /// The model.
    #[cfg(test)]
    pub fn model(&self) -> &Entity<Cleanup> {
        &self.model
    }

    /// The results' focus handle (the keyboard's one tab stop).
    #[cfg(test)]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The line the keyboard is on.
    #[cfg(test)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// How many rows the last frame's viewport held.
    #[cfg(test)]
    pub fn page(&self) -> usize {
        self.page
    }

    /// What the notifications say.
    fn say(event: &CleanupEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            CleanupEvent::RecycleFailed { folders, reason } => window.push_notification(
                Notification::error(reason.clone()).title(if *folders {
                    t!("Couldn't recycle the folders")
                } else {
                    t!("Couldn't recycle the files")
                }),
                cx,
            ),
            CleanupEvent::MissingFailed { reason } => window.push_notification(
                Notification::error(reason.clone()).title(t!("Couldn't check what was recycled")),
                cx,
            ),
            // The explorer's own notice offers Undo, with the step to take back; this one says what Clean up
            // recycled and how much space that freed.
            CleanupEvent::Recycled { kind, count, size } => {
                let message = if *size > 0 {
                    t!(
                        "Recycled {what} · {size}",
                        what = kind.count(*count),
                        size = format_size(*size)
                    )
                } else {
                    t!("Recycled {what}", what = kind.count(*count))
                };
                window.push_notification(Notification::success(message).id::<RecycledToast>(), cx);
            }
        }
    }

    fn snapshot(&self, cx: &App) -> Snap {
        let model = self.model.read(cx);
        let kind = model.kind();
        Snap {
            kind,
            root: model.root().to_string(),
            options: model.options(),
            busy: model.busy(),
            outcome: model.outcome(kind).cloned(),
            chosen: model.chosen(),
            progress: model.progress(),
            elapsed: model.elapsed_ms(),
        }
    }

    /// Shows the item at line `ix` in its folder, in a tab, leaving the dialog open.
    fn reveal(&mut self, ix: usize, _window: &mut Window, cx: &mut Context<Self>) {
        let path = {
            let model = self.model.read(cx);
            match model.outcome(model.kind()) {
                Some(Outcome::Ready(ready)) => match ready.lines.get(ix) {
                    Some(Line::Row { item, .. }) => ready.scan.items.get(*item).map(|found| found.path.clone()),
                    _ => None,
                },
                _ => None,
            }
        };
        let Some(path) = path else {
            return;
        };
        if let Some(explorer) = explorer::try_explorer(cx) {
            explorer.update(cx, |explorer, cx| {
                // The scan gives each item's path as text.
                explorer.open_requested(
                    &[LaunchTarget {
                        path: Location::parse(&path).parent(),
                        select: Some(PathBuf::from(&path)),
                    }],
                    cx,
                );
            });
        }
    }

    /// A button that is about to go away or be disabled (Stop, Recycle, None…) hands focus to the dialog's
    /// content first: focus lost to nowhere would leave Escape without a dialog to close.
    fn park_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.root_focus, cx);
    }

    /// Moves the keyboard to line `ix` (clamped), keeping it in view.
    fn move_cursor(&mut self, to: usize, lines: usize, cx: &mut Context<Self>) {
        self.cursor = to.min(lines.saturating_sub(1));
        self.scroll.scroll_to_item(self.cursor, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn line_count(&self, cx: &App) -> usize {
        let model = self.model.read(cx);
        match model.outcome(model.kind()) {
            Some(Outcome::Ready(ready)) => ready.lines.len(),
            _ => 0,
        }
    }

    /// The results are one tab stop: Up and Down move, Page Up and Page Down jump a page (the rows the viewport
    /// holds), Home and End go to the ends, Ctrl+A chooses everything listed, and Space chooses the line as Enter
    /// does (`Confirm`), or a whole group on its heading.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lines = self.line_count(cx);
        if lines == 0 {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key == "a" && modifiers.control && !modifiers.alt && !modifiers.shift {
            self.model
                .update(cx, |model, cx| model.apply_helper(Helper::All, now_ms(), cx));
            cx.stop_propagation();
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let at = self.cursor.min(lines - 1);
        let page = self.page.max(1);
        let to = match event.keystroke.key.as_str() {
            "down" => at + 1,
            "up" => at.saturating_sub(1),
            "pagedown" => at + page,
            "pageup" => at.saturating_sub(page),
            "home" => 0,
            "end" => lines - 1,
            "space" => {
                self.model.update(cx, |model, cx| model.toggle_line(at, cx));
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.move_cursor(to, lines, cx);
        cx.stop_propagation();
    }

    /// Tells the thumbnail service which pictures the lines on screen (and a few past them) need, if that
    /// changed, and frees what it let go of from the GPU's atlas.
    fn show_thumbnails(&mut self, ready: &Ready, kind: Kind, range: &Range<usize>, window: &mut Window, cx: &mut App) {
        // The list measures one line first: telling the service about that would make it drop the real ones.
        if *range == (0..1) && ready.lines.len() > 1 {
            return;
        }
        let from = range.start.saturating_sub(OVERSCAN);
        let to = range.end.saturating_add(OVERSCAN).min(ready.lines.len());
        let scale = window.scale_factor();
        let mut wants: Vec<Want> = Vec::new();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        scale.to_bits().hash(&mut hasher);
        if !kind.folders() {
            for line in ready.lines.get(from..to).unwrap_or_default() {
                let Line::Row { item, .. } = line else {
                    continue;
                };
                let Some(found) = ready.scan.items.get(*item) else {
                    continue;
                };
                let entry = entry_of(kind, found);
                if !is_picture_or_video(&entry) {
                    continue;
                }
                (&entry.path, entry.modified, entry.size).hash(&mut hasher);
                if let Some(want) = Want::for_entry(&entry, THUMB, scale) {
                    wants.push(want);
                }
            }
        }
        let fingerprint = hasher.finish();
        if self.shown != fingerprint {
            self.shown = fingerprint;
            let viewer = self.viewer;
            self.thumbs
                .update(cx, |thumbs, cx| thumbs.show(viewer, LANE, wants, cx));
        }
        release_images(window, self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()));
    }
}

impl Render for CleanupDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mono = theme::mono_font(cx);
        let snap = self.snapshot(cx);
        // At most 88% of the window's height, the results filling what the rest of the dialog leaves.
        let rem = window.rem_size();
        let height = (window.viewport_size().height * OF_WINDOW - rem * OTHER_REMS).clamp(rem * 16., rem * 34.);
        let folder = base_name(&snap.root).to_string();
        let folder = if folder.is_empty() { snap.root.clone() } else { folder };

        let header = Self::header(&snap, &t, &mono, cx);
        let nav = self.nav(&snap, &t, cx);
        self.sync_selects(snap.options, window, cx);
        let options = self.options_bar(&snap, &t);
        let ignored = self.ignored_bar(&snap, &t, cx);
        let results = self.results(&snap, height, &t, window, cx);
        let footer = Self::footer(&snap, &t, cx);

        col()
            .id("cleanup")
            .role(Role::Group)
            .aria_label(t!("Clean up {folder}", folder = folder))
            .track_focus(&self.root_focus)
            .test_support()
            // Enter belongs to the dialog's own boxes and buttons: on the results it chooses the line.
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.focus.is_focused(window) {
                    let at = this.cursor;
                    this.model.update(cx, |model, cx| model.toggle_line(at, cx));
                } else {
                    cx.propagate();
                }
            }))
            .gap(space(2.))
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .child(header)
            .child(
                col()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(t.border)
                    .overflow_hidden()
                    .child(
                        row_start()
                            .items_stretch()
                            .child(nav)
                            .child(col().flex_1().min_w_0().child(options).children(ignored).child(results)),
                    )
                    .child(footer),
            )
    }
}

/// Opens Clean up for the folder `root` on the kind picked last: what can go to free space below it
/// (for `MenuEvent::Cleanup`). It opens only on a folder on a disk, as the menus offer it: not on a place (This PC, the
/// Recycle Bin…) or in an archive.
pub fn open(window: &mut Window, cx: &mut App, root: &Location) {
    open_kind(window, cx, root, None);
}

/// [`open`] on `kind`, or the one picked last.
pub(super) fn open_kind(window: &mut Window, cx: &mut App, root: &Location, kind: Option<Kind>) {
    let ignored = ignored_in_settings(cx);
    open_in(window, cx, root, kind, core_source(ignored.clone()), ignored);
}

/// [`open`] on `kind`, or the one picked last, with a [`Source`] of your own (tests pass fakes). Returns the dialog's
/// view.
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    root: &Location,
    kind: Option<Kind>,
    source: Source,
) -> Option<Entity<CleanupDialog>> {
    let ignored = ignored_in_settings(cx);
    open_in(window, cx, root, kind, source, ignored)
}

/// What Settings keeps out of the looks.
fn ignored_in_settings(cx: &App) -> Ignored {
    Ignored::new(
        state::try_settings(cx)
            .map(|settings| settings.cleanup.keep.clone())
            .unwrap_or_default(),
    )
}

/// [`open`] on `kind`, or the one picked last, looking through `source`, with `ignored` kept out of it.
fn open_in(
    window: &mut Window,
    cx: &mut App,
    root: &Location,
    kind: Option<Kind>,
    source: Source,
    ignored: Ignored,
) -> Option<Entity<CleanupDialog>> {
    if !matches!(root, Location::Disk(_)) {
        return None;
    }
    let kind = kind.unwrap_or_else(|| {
        Kind::from_saved(state::try_settings(cx).and_then(|settings| settings.cleanup.last_kind.as_deref()))
    });
    remember_kind(kind, cx);
    let root = root.text().into_owned();
    let title_folder = base_name(&root).to_string();
    let title_folder = if title_folder.is_empty() {
        root.clone()
    } else {
        title_folder
    };
    let model = cx.new(|cx| Cleanup::new(root, kind, source, ignored, cx));
    let view = cx.new(|cx| CleanupDialog::new(model, window, cx));
    crate::dialogs::show(
        window,
        cx,
        t!("Clean up “{folder}”", folder = isolate(title_folder)),
        px(960.),
        view.clone(),
    );
    Some(view)
}
