//! The way that an archive's preview goes through it: into its folders, and from one of their files to the next. The
//! tab stays where it is.
//!
//! The pane and Quick Look go it together: [`of`] gives both the same [`Walk`], so one goes on where the other is. It
//! lasts while one of them shows the archive, and begins at its top.

use super::frame::{Place, Position};
use super::look::Step;
use super::states::SPINNER_AFTER;
use super::toolbar::tool_button;
use crate::dialogs::password::unlocks;
use crate::explorer::{self, ExplorerEvent, ListError, ListKind, RowSpec, Rows, build_rows};
use crate::kit::prelude::*;
use crate::state::UiState;
use crate::{state, t, theme};
use glint_model::entries::{FileEntry, FoldersAt, is_archive_file};
use glint_model::location::Location;
use gpui_kit::accesskit::Live;
use gpui_kit::{Stateful, Subscription, Task, WeakEntity};
use std::path::{Path, PathBuf};

/// Where the preview of an archive is in it.
pub(super) struct Walk {
    archive: FileEntry,
    /// The folder on screen: the archive itself at its top.
    place: Location,
    /// What is in it, or why that can't be listed. None until it was.
    listing: Option<Result<Rows, ListError>>,
    listings: usize,
    order: Order,
    /// The rows of the files that are gone through there: all but the archives, which are gone into as the folders are.
    files: Vec<usize>,
    /// The row that the keys are on.
    at: usize,
    /// The file on screen, if it isn't the list.
    file: Option<FileEntry>,
    /// The archive on the disk that all of it is in: another one than this where archives nest.
    outer: PathBuf,
    /// The folder, and the item in it, that Quick Look was opened on from the list. The list is back when it closes.
    peeked: Option<(Location, PathBuf)>,
    going: Option<Going>,
    keys: [Keys; 2],
    _subscriptions: [Subscription; 3],
}

/// A folder on its way to be listed. What was on screen stays until then.
struct Going {
    to: Location,
    /// The item to stand on there, if not on the first.
    on: Option<PathBuf>,
    /// It takes a moment.
    is_late: bool,
    _reading: Task<()>,
    _clock: Task<()>,
}

/// Which items a folder lists, and where the folders are among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Order {
    show_hidden: bool,
    folders_at: FoldersAt,
}

impl Order {
    /// How the tab would list `place` now.
    fn of(place: &Location, cx: &App) -> Self {
        let folders_at = explorer::try_explorer(cx).map(|explorer| explorer.read(cx).folders_at(place, cx));
        Self {
            show_hidden: state::settings(cx).show_hidden,
            folders_at: folders_at.unwrap_or_default(),
        }
    }
}

/// The keyboard's places in one preview of the archive. They stay while the list, and then one file after another, is
/// on screen, so the keyboard does too.
pub(super) struct Keys {
    /// On the list, and on a file that is on screen in its place.
    pub main: FocusHandle,
    /// On the bar's buttons to the files beside the one on screen.
    pub previous: FocusHandle,
    pub next: FocusHandle,
}

impl Keys {
    fn new(cx: &App) -> Self {
        let [main, previous, next] = [(); 3].map(|()| cx.focus_handle().tab_stop(true));
        Self { main, previous, next }
    }
}

/// The walks that are gone now.
#[derive(Default)]
struct Walks(Vec<WeakEntity<Walk>>);

impl Global for Walks {}

/// The walk through the archive that `entry` is: the one that another preview of it is on, or a new one.
pub(super) fn of(entry: &FileEntry, cx: &mut App) -> Entity<Walk> {
    let walks = &cx.default_global::<Walks>().0;
    let mut walks: Vec<_> = walks.iter().filter_map(WeakEntity::upgrade).collect();
    let known = walks.iter().find(|walk| walk.read(cx).is_through(entry)).cloned();
    let walk = known.unwrap_or_else(|| {
        let walk = cx.new(|cx| Walk::new(entry.clone(), cx));
        walks.push(walk.clone());
        walk
    });
    cx.global_mut::<Walks>().0 = walks.iter().map(Entity::downgrade).collect();
    walk
}

/// Whether `item` is gone into, where a file is shown.
fn is_gone_into(item: &FileEntry) -> bool {
    item.dir || is_archive_file(item)
}

impl Walk {
    fn new(archive: FileEntry, cx: &mut Context<Self>) -> Self {
        let place = Location::from_path(&archive.path);
        let (unlocks, explorer, id) = (unlocks(cx), explorer::explorer(cx), cx.entity_id());
        cx.on_release(move |this, cx| {
            let rows = this.listing.take().and_then(Result::ok);
            explorer::let_go(rows.map(|rows| rows.shared().clone()), cx);
            explorer::explorer(cx).update(cx, |explorer, _| explorer.set_previewed(id, None));
        })
        .detach();
        let subscriptions = [
            // What a password opens is listed as locked until then.
            cx.observe(&unlocks, |this, _, cx| this.list_again(cx)),
            cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| {
                if let ExplorerEvent::Locked(archives) = event
                    && archives.iter().any(|archive| this.place.is_in(archive))
                {
                    this.list_again(cx);
                }
            }),
            cx.observe_global::<UiState>(|this, cx| {
                if this.order != Order::of(&this.place, cx) {
                    this.list_again(cx);
                }
            }),
        ];
        Walk {
            order: Order::of(&place, cx),
            place,
            outer: archive.path.clone(),
            archive,
            listing: None,
            listings: 0,
            files: Vec::new(),
            at: 0,
            file: None,
            peeked: None,
            going: None,
            keys: [Keys::new(cx), Keys::new(cx)],
            _subscriptions: subscriptions,
        }
    }

    /// Whether it is through the archive that `entry` is, as the file is now.
    fn is_through(&self, entry: &FileEntry) -> bool {
        let of = |entry: &FileEntry| (entry.size, entry.modified);
        self.archive.path == entry.path && of(&self.archive) == of(entry)
    }

    /// The folder on screen.
    pub(super) fn place(&self) -> &Location {
        &self.place
    }

    /// Whether that is the archive itself.
    pub(super) fn is_at_top(&self) -> bool {
        self.place.same(&Location::from_path(&self.archive.path))
    }

    /// What is in the folder, once that is known.
    pub(super) fn rows(&self) -> Option<&Rows> {
        self.listing.as_ref()?.as_ref().ok()
    }

    /// Why the folder isn't listed.
    pub(super) fn trouble(&self) -> Option<&ListError> {
        self.listing.as_ref()?.as_ref().err()
    }

    /// Whether the folder isn't listed for want of its archive's password.
    pub(super) fn wants_password(&self) -> bool {
        self.trouble().is_some_and(|error| error.kind == ListKind::Password)
    }

    /// How many times a folder was listed, or couldn't be: it is another number once something else is on screen.
    pub(super) fn listings(&self) -> usize {
        self.listings
    }

    /// Whether the first folder was listed, or can't be.
    pub(super) fn is_listed(&self) -> bool {
        self.listing.is_some()
    }

    /// The row that the keys are on.
    pub(super) fn at(&self) -> usize {
        self.at
    }

    /// The file on screen, if it isn't the list.
    pub(super) fn file(&self) -> Option<&FileEntry> {
        self.file.as_ref()
    }

    /// The archive on the disk that all of it is in.
    pub(super) fn outer(&self) -> &Path {
        &self.outer
    }

    /// The keyboard's places in the preview at `place`.
    pub(super) fn keys(&self, place: Place) -> &Keys {
        match place {
            Place::Pane => &self.keys[0],
            Place::QuickLook => &self.keys[1],
        }
    }

    /// Whether `item` is gone into just now, and that takes a moment.
    pub(super) fn is_waiting_for(&self, item: &FileEntry) -> bool {
        let late = self.going.as_ref().filter(|going| going.is_late);
        late.is_some_and(|going| going.to.same(&Location::from_path(&item.path)))
    }

    /// Where the file at `path` is among those that are gone through. None when it is the only one: there is nowhere to
    /// go.
    pub(super) fn position_of(&self, path: &Path) -> Option<Position> {
        let row = self.rows()?.position_of(path)?;
        let (at, of) = (self.files.binary_search(&row).ok()?, self.files.len());
        (of > 1).then_some(Position { at, of })
    }

    /// The name of what [`Walk::back`] leads to.
    fn before(&self) -> Option<String> {
        let before = match self.file {
            Some(_) => self.place.clone(),
            None if self.is_at_top() => return None,
            None => self.place.parent(),
        };
        Some(before.base_name().into_owned())
    }

    /// Lists the archive, if nothing in it was yet. One that waits for a password is listed once that is given.
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) {
        if self.rows().is_none() && !self.wants_password() && self.going.is_none() {
            self.go(self.place.clone(), None, cx);
        }
    }

    /// Goes to the folder `to`, and stands on the item at `on` there, or on the first.
    fn go(&mut self, to: Location, on: Option<PathBuf>, cx: &mut Context<Self>) {
        let listing = explorer::explorer(cx).read(cx).read_place(&to);
        let place = to.clone();
        self.going = Some(Going {
            to,
            on,
            is_late: false,
            _reading: cx.spawn(async move |this, cx| {
                let listed = listing.await;
                let Ok(order) = this.update(cx, |_, cx| Order::of(&place, cx)) else {
                    return;
                };
                // A big folder takes longer than a frame to be put in order.
                let sorted = cx.background_spawn(async move {
                    let listed = listed?;
                    let spec = RowSpec {
                        show_hidden: order.show_hidden,
                        folders_at: order.folders_at,
                        ..RowSpec::default()
                    };
                    let rows = build_rows(&listed.entries, &spec, 0);
                    Ok((rows, listed.archive.map(|archive| archive.outer)))
                });
                let listed = sorted.await;
                this.update(cx, |this, cx| this.arrive(listed, order, cx)).ok();
            }),
            _clock: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SPINNER_AFTER).await;
                this.update(cx, |this, cx| {
                    if let Some(going) = &mut this.going {
                        going.is_late = true;
                        cx.notify();
                    }
                })
                .ok();
            }),
        });
        cx.notify();
    }

    /// The folder it goes to was listed, or can't be.
    fn arrive(&mut self, listed: Result<(Rows, Option<PathBuf>), ListError>, order: Order, cx: &mut Context<Self>) {
        let Some(Going { to, on, .. }) = self.going.take() else {
            return;
        };
        let stays = to.same(&self.place);
        (self.place, self.order) = (to, order);
        self.listings += 1;
        let (id, place) = (cx.entity_id(), self.place.clone());
        explorer::explorer(cx).update(cx, |explorer, _| explorer.set_previewed(id, Some(place)));
        let listing = listed.map(|(rows, outer)| {
            if let Some(outer) = outer {
                self.outer = outer;
            }
            rows
        });
        let before = self.listing.replace(listing).and_then(Result::ok);
        explorer::let_go(before.map(|rows| rows.shared().clone()), cx);

        let rows = self.listing.as_ref().and_then(|listing| listing.as_ref().ok());
        let row_of = |path: &Path| rows.and_then(|rows| rows.position_of(path));
        let last = rows.map_or(0, |rows| rows.len().saturating_sub(1));
        let near = if stays { self.at.min(last) } else { 0 };
        let at = on.as_deref().and_then(row_of).unwrap_or(near);
        // As it is now: it may be locked, or not any more.
        let file = self.file.as_ref().and_then(|file| rows?.get(row_of(&file.path)?));
        let file = file.cloned();
        let files = rows.into_iter().flat_map(|rows| rows.iter().enumerate());
        let files = files
            .filter(|(_, item)| !is_gone_into(item))
            .map(|(row, _)| row)
            .collect();
        (self.at, self.file, self.files) = (at, file, files);
        cx.notify();
    }

    /// Lists the folder again: a password was given or forgotten, or other items are to be listed.
    pub(super) fn list_again(&mut self, cx: &mut Context<Self>) {
        let (to, on) = match self.going.take() {
            Some(going) => (going.to, going.on),
            None if self.listing.is_none() => return,
            None => {
                let row = self.rows().and_then(|rows| rows.get(self.at));
                let on = self.file.as_ref().or(row).map(|item| item.path.clone());
                (self.place.clone(), on)
            }
        };
        self.go(to, on, cx);
    }

    /// Has the keys be on the row `row`, or on the last one.
    pub(super) fn move_to(&mut self, row: usize, cx: &mut Context<Self>) {
        let last = self.rows().map_or(0, |rows| rows.len().saturating_sub(1));
        self.at = row.min(last);
        cx.notify();
    }

    /// Goes into the folder or the archive on the row `row`, or shows the file there.
    pub(super) fn enter(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(item) = self.rows().and_then(|rows| rows.get(row)).cloned() else {
            return;
        };
        self.at = row;
        if is_gone_into(&item) {
            self.go(Location::from_path(&item.path), None, cx);
        } else {
            self.going = None;
            self.file = Some(item);
            cx.notify();
        }
    }

    /// Goes a step back: from a file to the list, from a folder to the one it is in. Returns false at the archive's
    /// top.
    fn back(&mut self, cx: &mut Context<Self>) -> bool {
        let is_leaving = self.going.take_if(|going| !going.to.same(&self.place)).is_some();
        if is_leaving || self.leave_file() {
            cx.notify();
            return true;
        }
        if self.is_at_top() {
            return false;
        }
        self.go(self.place.parent(), Some(self.place.to_path_buf()), cx);
        true
    }

    /// Has the list be on screen in place of the file, on that file's row. Returns whether there was one.
    fn leave_file(&mut self) -> bool {
        let Some(file) = self.file.take() else {
            return false;
        };
        self.at = self
            .rows()
            .and_then(|rows| rows.position_of(&file.path))
            .unwrap_or(self.at);
        true
    }

    /// Goes from the file on screen to another one in its folder. There it stays where `step` leads past the ends.
    pub(super) fn step(&mut self, step: Step, cx: &mut Context<Self>) {
        let position = self.file.as_ref().and_then(|file| self.position_of(&file.path));
        let row = position.and_then(|position| self.files.get(step.from(position)?).copied());
        let next = row.and_then(|row| Some((row, self.rows()?.get(row)?.clone())));
        if let Some((row, next)) = next {
            (self.at, self.file) = (row, Some(next));
            cx.notify();
        }
    }

    /// Has Quick Look, which is about to open, show the item on the row `row` alone: the list is back when it closes.
    pub(super) fn peek(&mut self, row: usize, cx: &mut Context<Self>) {
        let item = self.rows().and_then(|rows| rows.get(row));
        self.peeked = item.map(|item| (self.place.clone(), item.path.clone()));
        self.enter(row, cx);
    }

    /// Quick Look closed. The list it was opened from is back, on the file that was looked at last.
    pub(super) fn end_peek(&mut self, cx: &mut Context<Self>) {
        let Some((place, item)) = self.peeked.take() else {
            return;
        };
        let is_there = self.going.is_none() && place.same(&self.place);
        self.leave_file();
        if is_there {
            cx.notify();
        } else {
            self.go(place, Some(item), cx);
        }
    }
}

/// Goes a step back in `walk`, whose preview at `place` has the keyboard then: what had it may be gone. Returns false
/// at the archive's top.
pub(super) fn back(walk: &Entity<Walk>, place: Place, window: &mut Window, cx: &mut App) -> bool {
    let is_back = walk.update(cx, Walk::back);
    if is_back {
        let keys = walk.read(cx).keys(place).main.clone();
        window.focus(&keys, cx);
    }
    is_back
}

/// The bar over what `walk` came to, in its preview at `place`: the way back, and the folder on screen, or the one that
/// the file on screen is in. The caller adds what is at its end.
pub(super) fn bar(walk: &Entity<Walk>, place: Place, cx: &App) -> Stateful<Div> {
    let (prefix, t) = (place.prefix(), theme::tokens(cx));
    let here = walk.read(cx);
    let back = here.before().map(|before| {
        let (label, walk) = (t!("Back to {name}", name = before), walk.clone());
        tool_button(format!("{prefix}-walk-back"), back_icon(), label.clone(), label).on_click(move |_, window, cx| {
            back(&walk, place, window, cx);
        })
    });
    let name = SharedString::from(here.place.base_name().into_owned());
    let path = SharedString::from(here.place.text().into_owned());
    // A screen reader is told what came in the other one's place.
    let name = div()
        .id(format!("{prefix}-walk-name"))
        .role(Role::Label)
        .aria_label(name.clone())
        .aria_live(Live::Polite)
        .test_support()
        .flex_1()
        .min_w_0()
        .truncate()
        .tooltip(move |window, cx| tooltip(path.clone(), window, cx))
        .child(isolate(name));
    row_start()
        .id(format!("{prefix}-walk"))
        .flex_none()
        .gap(space(1.5))
        .px(space(1.5))
        .py(space(1.))
        .border_b_1()
        .border_color(t.border)
        .text_size(theme::size::XS)
        .children(back)
        .child(name)
}
