//! The dialog view and the functions that open it.

use super::model::{Cleanup, CleanupEvent, Outcome, remember_kind};
use super::rules::{
    Grouping, Helper, Ignored, Kind, Line, Options, Ready, Sort, SortKey, Source, core_source, entry_of, grouping_at,
    grouping_titles, size_at, size_titles, sort_at, sort_titles,
};
use super::{Item, LANE};
use crate::components::cursor::asks_for_menu;
use crate::components::file_grid::thumbnail::{self, Thumbnails, Want};
use crate::components::menus::{Entry, MenuViewEvent, Node, OpenMenu, Opens, visible_items};
use crate::components::shown::show_files;
use crate::core_bridge;
use crate::explorer::{self, LaunchTarget};
use crate::kit::prelude::*;
use crate::platform::pickers;
use crate::{i18n, state, t, theme};
use glint_model::file_types::is_picture_or_video;
use glint_model::format::now_ms;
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
/// The share of the window's height the dialog takes, how tall it is at most, and what is round the results, in rems.
const OF_WINDOW: f32 = 0.88;
const TALLEST: f32 = 48.;
const OTHER_REMS: f32 = 17.;

/// The width the dialog reads well at, the share of the window's width it may take, and the narrowest it goes:
/// under that the kinds and the results can't sit beside each other.
const WIDTH: f32 = 960.;
const OF_WINDOW_WIDTH: f32 = 0.92;
const MIN_WIDTH: f32 = 520.;

/// Identifies the notice that says what was recycled, so a second one replaces the first.
struct RecycledToast;

/// The answer as the results show it: narrowed by the search box, grouped, in the sort's order, and with the
/// folded groups' rows left out. Made again only when the answer, the text, the order or a fold changes, never per
/// frame.
struct Shown {
    /// What it was made from, to know when it is out of date.
    source: Rc<Ready>,
    query: String,
    sort: Sort,
    grouping: Grouping,
    /// The folded groups it was made with.
    folded: HashSet<SharedString>,
    /// The lines and groups drawn: groups hold only the rows shown.
    ready: Rc<Ready>,
}

/// What a row of the results' menu does (the menu hands it back as its choice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinePick {
    /// Show it in its folder.
    Reveal,
    /// Put its path on the clipboard.
    CopyPath,
    /// Never look for it again.
    Ignore,
    /// Choose it, or unchoose it.
    Toggle,
}

/// How many rows a results viewport `height` tall holds: a page for Page Up and Page Down.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a viewport's height is a positive, bounded number of pixels; a page is its whole rows"
)]
pub(super) fn page_rows(height: Pixels, rem: Pixels) -> usize {
    ((height / ROW.to_pixels(rem)).floor().max(1.)) as usize
}

/// The dialog's width in a window `viewport` wide: most of it, but no wider than it reads well at, and never so
/// narrow that the kinds and the results can't sit beside each other.
pub(super) fn dialog_width(viewport: Pixels) -> Pixels {
    (viewport * OF_WINDOW_WIDTH).clamp(px(MIN_WIDTH), px(WIDTH))
}

/// The names a folder's breadcrumb shows: its drive (or server), then each folder below it. A drive's root is
/// "C:\", and the crumb shows the drive itself, "C:".
pub(super) fn crumb_names(root: &str) -> Vec<String> {
    Location::parse(root)
        .crumbs()
        .into_iter()
        .map(|crumb| {
            let trimmed = crumb.name.trim_end_matches(['\\', '/']);
            if trimmed.is_empty() {
                crumb.name
            } else {
                trimmed.to_string()
            }
        })
        .collect()
}

mod chrome;
mod frame;
mod lines;
mod notices;

use chrome::Foot;
use frame::Snap;
use notices::recycled_message;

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
    /// The search box: what of the results is listed.
    pub(super) query: Entity<InputState>,
    /// What the search box holds, kept as it changes (the projection is keyed by it).
    query_text: String,
    /// The order the results are in (kept for the dialog's life: Settings has no field for it).
    sort: Sort,
    /// The sort box.
    pub(super) sort_key: Entity<SelectState<Vec<SharedString>>>,
    /// How the results are grouped (kept for the dialog's life too).
    grouping: Grouping,
    /// The "Group by" box (shown for developer junk only).
    pub(super) group_by: Entity<SelectState<Vec<SharedString>>>,
    /// The groups folded, by their key: they keep their rows out of the list across sorts and searches.
    folded: HashSet<SharedString>,
    /// The results as shown (search, grouping, folds and sort applied).
    shown: Option<Shown>,
    /// The footer's last line: kept, greyed, while a fresh look runs.
    last_footer: Option<Foot>,
    /// The row menu that is open, if any, and the line it is for.
    menu: Option<OpenMenu>,
    menu_line: usize,
    /// The line chosen or unchosen last and which of the two it was, which Shift and a click on another go on from.
    turned: Option<(usize, bool)>,
    scroll: UniformListScrollHandle,
    /// The line the keyboard is on.
    cursor: usize,
    /// Each line's reveal and ignore buttons' focus handles, by line, made when it is first drawn. Only
    /// the cursor line's are tab stops, so the ring holds one pair however many rows are on screen.
    pub(super) row_focus: RefCell<HashMap<usize, [FocusHandle; 2]>>,
    /// How many rows the results' viewport holds: a page for Page Up and Page Down (set as it lays out).
    page: usize,
    /// What the thumbnail service was last told is on screen.
    thumb_shown: u64,
    _subscriptions: Vec<Subscription>,
}

impl CleanupDialog {
    /// The dialog over `model`.
    pub fn new(model: Entity<Cleanup>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        crate::dialogs::refresh_on_f5(window, cx, |this, window, cx| {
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
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search by path…")));
        let sort_key = cx.new(|cx| SelectState::new(sort_titles(), sort_at(Sort::default().key), window, cx));
        let group_by = cx.new(|cx| SelectState::new(grouping_titles(), grouping_at(Grouping::default()), window, cx));
        let subscriptions = vec![
            cx.subscribe(&at_least, |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(title)) = event {
                    this.pick_size(title, cx);
                }
            }),
            escape_clears(&query, cx),
            // Typing narrows the list as it comes: the projection is made here, once, not in the frame.
            cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query_text = this.query.read(cx).value().to_string();
                    this.refilter(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sort_key, |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(title)) = event {
                    this.pick_sort(title, cx);
                }
            }),
            cx.subscribe(&group_by, |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(title)) = event {
                    this.pick_grouping(title, cx);
                }
            }),
            cx.observe(&model, |this, _, cx| {
                this.refilter(cx);
                cx.notify();
            }),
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
            query,
            query_text: String::new(),
            sort: Sort::default(),
            sort_key,
            grouping: Grouping::default(),
            group_by,
            folded: HashSet::new(),
            shown: None,
            last_footer: None,
            menu: None,
            turned: None,
            menu_line: 0,
            scroll: UniformListScrollHandle::new(),
            cursor: 0,
            row_focus: RefCell::new(HashMap::new()),
            page: 1,
            thumb_shown: 0,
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
            CleanupEvent::RecycleFailed {
                folders,
                for_good,
                reason,
            } => window.push_notification(
                Notification::error(reason.clone()).title(if *for_good {
                    t!("Couldn't delete")
                } else if *folders {
                    t!("Couldn't recycle the folders")
                } else {
                    t!("Couldn't recycle the files")
                }),
                cx,
            ),
            CleanupEvent::MissingFailed { for_good, reason } => window.push_notification(
                Notification::error(reason.clone()).title(if *for_good {
                    t!("Couldn't check the files")
                } else {
                    t!("Couldn't check what was recycled")
                }),
                cx,
            ),
            // The explorer's own notice offers Undo, with the step to take back; this one says what Clean up
            // recycled and how much space that freed, and what stayed when Windows' question was cancelled partway.
            CleanupEvent::Recycled {
                kind,
                count,
                size,
                stayed,
                for_good,
            } => {
                let message = recycled_message(*kind, *count, *size, *stayed, *for_good);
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
            going: model.going(),
            stopping: model.stopping(),
            empties_hint: model.empties_hint(),
            outcome: model.outcome(kind).cloned(),
            shown: self.shown.as_ref().map(|shown| shown.ready.clone()),
            query: self.query_text.clone(),
            chosen: model.chosen(),
            progress: model.progress(),
            elapsed: model.elapsed_ms(),
        }
    }

    /// Shows the item at line `ix` in its folder, in a tab, leaving the dialog open.
    fn reveal(&mut self, ix: usize, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.line_path(ix) else {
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
            show_files(cx);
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

    /// How many lines the list shows now (after the search and the sort).
    fn line_count(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.ready.lines.len())
    }

    /// Makes the list shown again if the answer, the search or the sort changed: the projection is done here, once,
    /// and never in a frame. What the search hides is unchoosen, so the big button never takes what isn't shown.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        let ready = {
            let model = self.model.read(cx);
            match model.outcome(model.kind()) {
                Some(Outcome::Ready(ready)) => Some(ready.clone()),
                _ => None,
            }
        };
        let unchanged = match (&ready, &self.shown) {
            (Some(source), Some(shown)) => {
                Rc::ptr_eq(source, &shown.source)
                    && shown.query == self.query_text
                    && shown.sort == self.sort
                    && shown.grouping == self.grouping
                    && shown.folded == self.folded
            }
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            return;
        }
        // What a menu was opened on may be gone from the list now, and the lines have moved.
        self.menu = None;
        self.turned = None;
        let Some(source) = ready else {
            self.shown = None;
            self.cursor = 0;
            return;
        };
        let ready = Rc::new(source.projected(&self.query_text, self.sort, self.grouping, &self.folded));
        // Every row the list holds, a folded group's too: folding must not unchoose what it hides.
        let listed: HashSet<String> = ready
            .groups
            .iter()
            .flat_map(|group| group.items.iter())
            .filter_map(|&item| ready.scan.items.get(item))
            .map(|item| item.path.clone())
            .collect();
        self.shown = Some(Shown {
            source,
            query: self.query_text.clone(),
            sort: self.sort,
            grouping: self.grouping,
            folded: self.folded.clone(),
            ready,
        });
        let lines = self.line_count();
        self.cursor = self.cursor.min(lines.saturating_sub(1));
        self.model.update(cx, |model, cx| model.retain_chosen(&listed, cx));
    }

    /// The sort box picked a key: the list is ordered by it (a new key starts the way it reads best, the same one
    /// keeps its direction).
    fn pick_sort(&mut self, title: &SharedString, cx: &mut Context<Self>) {
        let Some(key) = SortKey::from_title(title) else {
            return;
        };
        let sort = self.sort.with_key(key);
        if sort != self.sort {
            self.sort = sort;
            self.refilter(cx);
            cx.notify();
        }
    }

    /// The grouping box picked one: the list is grouped that way. Project grouping is only offered for developer
    /// junk, and the other kinds group as they did whatever it says.
    fn pick_grouping(&mut self, title: &SharedString, cx: &mut Context<Self>) {
        let Some(grouping) = Grouping::from_title(title) else {
            return;
        };
        if grouping != self.grouping {
            self.grouping = grouping;
            self.refilter(cx);
            cx.notify();
        }
    }

    /// Folds or unfolds the group whose heading is line `ix`, keeping the keyboard on its line: one inside the
    /// group goes to its heading, one after it moves with the group's rows.
    fn toggle_fold(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some((key, rows)) = self.shown.as_ref().and_then(|shown| match shown.ready.lines.get(ix) {
            Some(Line::Group(g)) => shown
                .ready
                .groups
                .get(*g)
                .map(|group| (group.key.clone(), group.items.len())),
            _ => None,
        }) else {
            return;
        };
        if self.folded.remove(&key) {
            // Unfolded: its rows come back after the heading.
            if self.cursor > ix {
                self.cursor += rows;
            }
        } else {
            self.folded.insert(key);
            let after = ix + rows + 1;
            if self.cursor > ix && self.cursor < after {
                self.cursor = ix;
            } else if self.cursor >= after {
                self.cursor -= rows;
            }
        }
        self.refilter(cx);
        cx.notify();
    }

    /// Folds or unfolds the heading the keyboard is on: the key toward the end of the line opens it, toward the
    /// start folds it (swapped in the mirrored interface, as in any mirrored tree). Whether the line was a heading.
    fn fold_at_cursor(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let at = self.cursor;
        let Some(shown) = self.shown.as_ref() else {
            return false;
        };
        let Some(Line::Group(g)) = shown.ready.lines.get(at).copied() else {
            return false;
        };
        let Some(group) = shown.ready.groups.get(g) else {
            return false;
        };
        let folded = self.folded.contains(&group.key);
        let toward_end = (key == "right") != i18n::is_rtl();
        if folded == toward_end {
            self.toggle_fold(at, cx);
        }
        true
    }

    /// Chooses or unchooses line `ix` of what is shown: a row on its own, a heading all of its rows (or none when all
    /// of them are chosen).
    fn toggle_shown(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref().map(|shown| shown.ready.clone()) else {
            return;
        };
        let chosen = self.model.read(cx).chosen();
        match shown.lines.get(ix).copied() {
            Some(Line::Row { item, .. }) => {
                if let Some(found) = shown.scan.items.get(item) {
                    let on = !chosen.contains(&found.path);
                    self.turned = Some((ix, on));
                    self.model
                        .update(cx, |model, cx| model.toggle(std::slice::from_ref(&found.path), on, cx));
                }
            }
            Some(Line::Group(g)) => {
                let paths: Vec<String> = shown
                    .groups
                    .get(g)
                    .map(|group| {
                        group
                            .items
                            .iter()
                            .filter_map(|&item| shown.scan.items.get(item))
                            .map(|item| item.path.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let all = !paths.is_empty() && paths.iter().all(|path| chosen.contains(path));
                self.turned = Some((ix, !all));
                self.model.update(cx, |model, cx| model.toggle(&paths, !all, cx));
            }
            None => {}
        }
    }

    /// Shift and a click, or Shift+Space: every row from the line turned last to line `ix` is chosen, or unchosen, as that
    /// one was.
    fn toggle_to(&mut self, ix: usize, cx: &mut Context<Self>) {
        let (Some((from, on)), Some(shown)) = (self.turned, &self.shown) else {
            self.toggle_shown(ix, cx);
            return;
        };
        let lines = shown.ready.lines.get(from.min(ix)..=from.max(ix)).unwrap_or_default();
        let paths: Vec<String> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Row { item, .. } => shown.ready.scan.items.get(*item),
                Line::Group(_) => None,
            })
            .map(|item| item.path.clone())
            .collect();
        self.model.update(cx, |model, cx| model.toggle(&paths, on, cx));
    }

    /// Chooses what a helper picks of what is shown, instead of what was chosen (`helper.pick`): Ctrl+A and the
    /// helpers never choose what a search hides.
    fn apply_shown_helper(&mut self, helper: Helper, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref().map(|shown| shown.ready.clone()) else {
            return;
        };
        let items: Vec<Item> = shown
            .groups
            .iter()
            .flat_map(|group| group.items.iter().filter_map(|&ix| shown.scan.items.get(ix)))
            .cloned()
            .collect();
        let paths: Vec<String> = helper
            .pick(&items, now_ms())
            .into_iter()
            .filter_map(|ix| items.get(ix))
            .map(|item| item.path.clone())
            .collect();
        self.model.update(cx, |model, cx| model.choose(paths, cx));
    }

    /// Empties the search box, and the list with it.
    fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        self.query_text.clear();
        self.refilter(cx);
        cx.notify();
    }

    /// Asks for another folder to clean and shows it. The picker runs on the window's message pump, and its
    /// answer comes back to this view.
    pub(super) fn change_folder(&self, window: &Window, cx: &mut Context<Self>) {
        let start = self.model.read(cx).root().to_string();
        let picked = pickers::open_folder(
            pickers::Options::new()
                .title(t!("Change folder…").to_string())
                .start(start)
                .owner(core_bridge::hwnd_of(window)),
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = pickers::chosen(picked, cx).await else {
                return;
            };
            cx.update(|window, cx| {
                let Some(this) = this.upgrade() else {
                    return;
                };
                this.update(cx, |this, cx| this.show_folder(&folder, window, cx));
            })
            .ok();
        })
        .detach();
    }

    /// Looks in `folder` from now on. Only a folder on a disk is taken (a picked name may read as an archive), and
    /// nothing changes while a recycle runs. The dialog is shown again on it, because its title names the folder.
    fn show_folder(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .model
            .update(cx, |model, cx| model.change_root(folder.to_string(), cx))
        {
            window.push_notification(
                Notification::warning(t!("Clean up can only look in a folder on a disk")),
                cx,
            );
            return;
        }
        let name = base_name(folder).to_string();
        let name = if name.is_empty() { folder.to_string() } else { name };
        let width = dialog_width(window.viewport_size().width);
        let view = cx.entity();
        crate::dialogs::close(view.entity_id(), window, cx);
        crate::dialogs::show(
            window,
            cx,
            t!("Clean up “{folder}”", folder = isolate(name)),
            width,
            view,
        );
    }

    /// The path of line `ix`, when it is a row.
    fn line_path(&self, ix: usize) -> Option<String> {
        let shown = self.shown.as_ref()?;
        match shown.ready.lines.get(ix)? {
            Line::Row { item, .. } => shown.ready.scan.items.get(*item).map(|found| found.path.clone()),
            Line::Group(_) => None,
        }
    }

    /// The menu a right-click on line `ix` opens, made of what that line can do.
    fn line_menu_nodes(&self, ix: usize, cx: &App) -> Vec<Node> {
        let Some(shown) = self.shown.as_ref() else {
            return Vec::new();
        };
        let model = self.model.read(cx);
        let busy = model.busy();
        let chosen = model.chosen();
        match shown.ready.lines.get(ix).copied() {
            Some(Line::Row { item, .. }) => {
                let Some(found) = shown.ready.scan.items.get(item) else {
                    return Vec::new();
                };
                let on = chosen.contains(&found.path);
                let ignore = if model.kind().folders() {
                    t!("Ignore this folder")
                } else {
                    t!("Ignore this file")
                };
                vec![
                    Entry::pick(t!("Show it in its folder"), IconName::FolderInput, LinePick::Reveal)
                        .disabled(busy)
                        .node(),
                    Entry::pick(t!("Copy path"), IconName::Copy, LinePick::CopyPath).node(),
                    Entry::pick(ignore, IconName::EyeOff, LinePick::Ignore)
                        .disabled(busy)
                        .node(),
                    Entry::pick(
                        if on { t!("Deselect") } else { t!("Select") },
                        IconName::Check,
                        LinePick::Toggle,
                    )
                    .disabled(busy)
                    .node(),
                ]
            }
            Some(Line::Group(g)) => {
                let all = shown.ready.groups.get(g).is_some_and(|group| {
                    !group.items.is_empty()
                        && group
                            .items
                            .iter()
                            .filter_map(|&item| shown.ready.scan.items.get(item))
                            .all(|item| chosen.contains(&item.path))
                });
                vec![
                    Entry::pick(
                        if all { t!("Deselect") } else { t!("Select") },
                        IconName::Check,
                        LinePick::Toggle,
                    )
                    .disabled(busy)
                    .node(),
                ]
            }
            None => Vec::new(),
        }
    }

    /// Opens the menu of line `ix` at `at` (a right click), taking the keyboard. A press that dismisses an open one
    /// only dismisses it.
    fn open_line_menu(&mut self, ix: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            self.menu = None;
            cx.notify();
            return;
        }
        let nodes = visible_items(self.line_menu_nodes(ix, cx));
        if nodes.is_empty() {
            return;
        }
        self.menu_line = ix;
        self.menu = Some(OpenMenu::open(
            nodes,
            t!("Actions"),
            at,
            Opens::Down,
            window,
            cx,
            Self::on_line_menu,
        ));
        cx.notify();
    }

    /// What the row menu does with what was chosen.
    fn on_line_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.menu.take();
        cx.notify();
        let MenuViewEvent::Chose(run) = event else {
            return;
        };
        let Some(&pick) = run.picked::<LinePick>() else {
            return;
        };
        let ix = self.menu_line;
        match pick {
            LinePick::Reveal => self.reveal(ix, window, cx),
            LinePick::CopyPath => {
                if let Some(path) = self.line_path(ix) {
                    crate::clipboard::copy_paths(&[path], window, cx);
                }
            }
            LinePick::Ignore => {
                if let Some(path) = self.line_path(ix) {
                    self.model.update(cx, |model, cx| model.ignore(&path, cx));
                }
            }
            LinePick::Toggle => self.toggle_shown(ix, cx),
        }
    }

    /// The row menu, in a layer over the dialog at its point.
    fn line_menu_layer(&self) -> Option<AnyElement> {
        self.menu.as_ref().map(|menu| menu.layer().into_any_element())
    }

    /// What the row menu lists, for tests.
    #[cfg(test)]
    pub fn menu_rows(&self, cx: &App) -> Option<Vec<(String, Option<bool>)>> {
        self.menu.as_ref().map(|menu| menu.rows(cx))
    }

    /// The results are one tab stop: Up and Down move, Page Up and Page Down jump a page (the rows the viewport
    /// holds), Home and End go to the ends, Ctrl+A chooses everything listed, Space chooses the line as Enter does
    /// (`Confirm`), or a whole group on its heading, Shift+Space the rows up to the line, and the menu key (or Shift+F10)
    /// opens the line's menu.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.line_count();
        if lines == 0 {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        // The menu key and Shift+F10 open the cursor line's menu, as a right click does.
        if asks_for_menu(&event.keystroke) {
            self.open_cursor_menu(window, cx);
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "a" && modifiers.control && !modifiers.alt && !modifiers.shift {
            self.apply_shown_helper(Helper::All, cx);
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "space" && modifiers == Modifiers::shift() {
            self.toggle_to(self.cursor.min(lines - 1), cx);
            cx.stop_propagation();
            return;
        }
        if modifiers.modified() {
            return;
        }
        // Left and Right on a heading fold and unfold it.
        if matches!(event.keystroke.key.as_str(), "left" | "right") {
            if self.fold_at_cursor(&event.keystroke.key, cx) {
                cx.stop_propagation();
            }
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
                self.toggle_shown(at, cx);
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
        if self.thumb_shown != fingerprint {
            self.thumb_shown = fingerprint;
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
        let snap = self.snapshot(cx);
        let rem = window.rem_size();
        let height = (window.viewport_size().height * OF_WINDOW).min(rem * TALLEST);
        // About what is left for the results: how far Page Down goes.
        let page = (height - rem * OTHER_REMS).max(rem * 8.);
        let folder = base_name(&snap.root).to_string();
        let folder = if folder.is_empty() { snap.root.clone() } else { folder };

        let header = Self::header(&snap, &t, cx);
        let nav = self.nav(&snap, &t, cx);
        self.sync_selects(snap.options, window, cx);
        let options = self.options_bar(&snap, &t, cx);
        let ignored = self.ignored_bar(&snap, &t, cx);
        let results = self.results(&snap, page, &t, window, cx);
        let footer = self.footer(&snap, &t, cx);

        row_start()
            .id("cleanup")
            .role(Role::Group)
            .aria_label(t!("Clean up {folder}", folder = folder))
            .track_focus(&self.root_focus)
            .test_support()
            // Enter belongs to the dialog's own boxes and buttons: on the results it chooses the line.
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.focus.is_focused(window) {
                    let at = this.cursor;
                    this.toggle_shown(at, cx);
                } else {
                    cx.propagate();
                }
            }))
            .h(height)
            .w_full()
            .items_stretch()
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .child(nav)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(header)
                    .child(options)
                    .children(ignored)
                    .child(results)
                    .children(footer),
            )
            // The row menu draws over everything, at its point.
            .children(self.line_menu_layer())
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
    let model = cx.new(|cx| Cleanup::new(root, kind, source, ignored, cx));
    let view = cx.new(|cx| CleanupDialog::new(model, window, cx));
    let width = dialog_width(window.viewport_size().width);
    crate::dialogs::show_whole(window, cx, width, view.clone());
    Some(view)
}
