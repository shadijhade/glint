//! The basket's drawer: what the basket holds, small pictures and names, and what to do with it all at once.
//!
//! The basket (`explorer/basket.rs`) is a plain list of paths gathered from any folder; its pill in the dock (or
//! Alt+B) opens this drawer over it. Nothing here does a job itself: each button emits the [`MenuEvent`] the basket's
//! menu already sends (`BasketRename`, `BasketZip`, `BasketMove`, `BasketCopy`, `Compare`), which the window handles,
//! so the menu, the palette and the drawer can never drift apart. Dragging a row drags the whole basket out of the
//! window as a group, through the same drag-out the file list uses.

use crate::components::file_grid::thumbnail::{self, Face, Look, Thumbnails, Want};
use crate::components::file_grid::{SmallFolders, labeled_folder};
use crate::components::file_list::pointer::start_drag;
use crate::components::menus::MenuEvent;
use crate::components::panel_header::tool_button;
use crate::components::preview::Cover;
use crate::components::row_facts;
use crate::explorer::{self, Explorer};
use crate::kit::one_line;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{self, Offer};
use crate::{i18n, t, theme};
use glint_model::entries::{FileEntry, older_first};
use glint_model::file_types::has_row_picture;
use glint_model::format::{format_count, format_size, plural};
use glint_model::location::Location;
use glint_model::num::nearest_f32;
use glint_model::paths::{base_name, into_text, parent_path};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

actions!(
    glint_basket,
    [
        /// Up: the item above.
        PreviousItem,
        /// Down: the item below.
        NextItem,
        /// Home: the first item.
        FirstItem,
        /// End: the last item.
        LastItem,
        /// Enter: show the item the keyboard is on in its folder.
        ShowItem,
        /// Delete: take the item the keyboard is on out of the basket.
        TakeOut,
        /// Escape: close the drawer.
        CloseDrawer,
    ]
);

/// The drawer's key context.
const CONTEXT: &str = "BasketDrawer";
/// A row's height, in rems of spacing (`space`).
const ROW: f32 = 11.;
/// How many rows the drawer shows before it scrolls.
const MOST_ROWS: f32 = 6.5;
/// The size of a row's picture, in logical pixels. Small on purpose: thumbnails the service makes for it are tiny.
const PICTURE: f32 = 32.;
/// The pointer moving this far (squared, in pixels) with the button down starts a drag out.
const DRAG_SQUARED: f32 = 36.;

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds the drawer's keys, once per app (they are not commands: the shortcut sheet has no use for them). While the
/// drawer has the keyboard, Up, Down, Home and End move through the items, Enter shows the one the keyboard is on in its
/// folder, Delete or Backspace takes it out, and Escape closes the drawer and gives the keyboard back.
fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("up", PreviousItem, Some(CONTEXT)),
        KeyBinding::new("down", NextItem, Some(CONTEXT)),
        KeyBinding::new("home", FirstItem, Some(CONTEXT)),
        KeyBinding::new("end", LastItem, Some(CONTEXT)),
        KeyBinding::new("enter", ShowItem, Some(CONTEXT)),
        KeyBinding::new("delete", TakeOut, Some(CONTEXT)),
        KeyBinding::new("backspace", TakeOut, Some(CONTEXT)),
        KeyBinding::new("escape", CloseDrawer, Some(CONTEXT)),
    ]);
}

/// What the drawer tells the dock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasketDrawerEvent {
    /// A job was chosen: the window does it (`Workspace::menu_command`).
    Menu(MenuEvent),
    /// The drawer closed itself (Escape, its close button, the last item leaving): give the keyboard back.
    Closed,
    /// A press outside the drawer closed it: a press on the pill is the same press and must not open it again.
    Dismissed,
}

/// The drawer: a row for each item (a small picture, its name, where it is, its size, a button that takes it out),
/// Clear, and the jobs the basket does: Batch rename, Compare (with exactly two files), Zip, Move here and Copy here
/// (into the folder the active pane shows).
pub struct BasketDrawer {
    explorer: Entity<Explorer>,
    thumbs: Entity<Thumbnails>,
    focus: FocusHandle,
    /// While it is open.
    open: Option<Cover>,
    /// What the basket holds, as last seen (its order).
    paths: Vec<String>,
    /// What is known of each item: its size, date and kind.
    entries: HashMap<String, FileEntry>,
    /// The colors of the folders in it that have a label.
    folders: SmallFolders,
    /// Items being read now, so none is asked for twice.
    reading: HashSet<String>,
    /// Whether the folder shown can take Move here and Copy here.
    here: bool,
    /// The item the keyboard is on.
    cursor: usize,
    scroll: UniformListScrollHandle,
    /// The row pressed, and where: it becomes a drag of the whole basket once the pointer has moved.
    press: Option<Point<Pixels>>,
    /// What the thumbnails shown were asked for, so they are asked again only when it changes.
    asked: u64,
    /// When a press outside the drawer last closed it: a press on the pill is that same press.
    dismissed_at: Option<std::time::Instant>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<BasketDrawerEvent> for BasketDrawer {}

impl BasketDrawer {
    /// The drawer for the explorer's basket.
    pub fn new(cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        let explorer = explorer::explorer(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let facts = row_facts::shared(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |this: &mut Self, _, cx| this.sync(cx)),
            cx.observe(&facts, |this: &mut Self, _, cx| {
                if this.is_open() && this.folders.changed(cx) {
                    cx.notify();
                }
            }),
            cx.observe(&thumbs, |this: &mut Self, _, cx| {
                if this.is_open() {
                    cx.notify();
                }
            }),
        ];
        let mut drawer = BasketDrawer {
            explorer,
            thumbs,
            focus: cx.focus_handle(),
            open: None,
            paths: Vec::new(),
            entries: HashMap::new(),
            folders: SmallFolders::default(),
            reading: HashSet::new(),
            here: false,
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
            press: None,
            asked: 0,
            dismissed_at: None,
            _subscriptions: subscriptions,
        };
        drawer.sync(cx);
        drawer
    }

    /// Whether a press outside the drawer closed it a moment ago (taken: it answers once).
    pub fn take_just_dismissed(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        self.dismissed_at
            .take()
            .is_some_and(|at| now.saturating_duration_since(at) < std::time::Duration::from_millis(300))
    }

    /// Whether the drawer is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The item the keyboard is on.
    #[cfg(test)]
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// What the files in the basket add up to, when every item's size is known. Folders count for nothing (their
    /// contents aren't measured): [`BasketDrawer::folders`] says whether there are any.
    #[must_use]
    pub fn total_size(&self) -> Option<u64> {
        if self.paths.is_empty() || self.paths.iter().any(|path| !self.entries.contains_key(path)) {
            return None;
        }
        Some(self.entries.values().filter(|e| !e.dir).map(|e| e.size).sum())
    }

    /// How many of the items are folders.
    #[must_use]
    pub fn folders(&self) -> usize {
        self.entries.values().filter(|e| e.dir).count()
    }

    /// What the pill says besides how many: "12.4 MB", or nothing until every size is known.
    pub fn size_words(&self) -> Option<String> {
        self.total_size().map(format_size)
    }

    /// The folder shown can (not) take Move here and Copy here; the dock says so as its facts change.
    pub fn set_here(&mut self, here: bool, cx: &mut Context<Self>) {
        if self.here != here {
            self.here = here;
            if self.is_open() {
                cx.notify();
            }
        }
    }

    /// The two files Compare would take, the older one first: exactly two items, neither a folder.
    #[must_use]
    pub fn compare_pair(&self) -> Option<(String, String)> {
        let [one, other] = self.paths.as_slice() else {
            return None;
        };
        let file = |path: &String| self.entries.get(path).filter(|entry| !entry.dir);
        let (older, newer) = older_first(file(one)?, file(other)?);
        Some((into_text(&older.path), into_text(&newer.path)))
    }

    /// Opens the drawer.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(cx);
        if self.paths.is_empty() || self.is_open() {
            return;
        }
        self.open = Some(Cover::new(cx));
        self.cursor = self.cursor.min(self.paths.len() - 1);
        self.asked = 0;
        self.focus.focus(window, cx);
        // What was moved or deleted since it was added is dropped, and what was written to has another size and date, so
        // the drawer says what is true.
        self.explorer.update(cx, Explorer::prune_basket).detach();
        self.read(true, cx);
        cx.notify();
    }

    /// Closes the drawer. The dock gives the keyboard back.
    pub fn close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            self.release(cx);
            cx.emit(BasketDrawerEvent::Closed);
            cx.notify();
        }
    }

    /// Lets go of the thumbnails the drawer asked for.
    fn release(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        self.thumbs.update(cx, |thumbs, cx| thumbs.release(id, cx));
        self.asked = 0;
        self.press = None;
    }

    /// Takes in what the basket holds now: reads what the new items are, and forgets the gone ones.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let held = self.explorer.read(cx).basket();
        if held == self.paths.as_slice() {
            return;
        }
        self.paths = held.to_vec();
        self.entries.retain(|path, _| self.paths.contains(path));
        self.reading.retain(|path| self.paths.contains(path));
        self.cursor = self.cursor.min(self.paths.len().saturating_sub(1));
        self.read(false, cx);
        if self.paths.is_empty() && self.open.take().is_some() {
            self.release(cx);
            cx.emit(BasketDrawerEvent::Closed);
        }
        cx.notify();
    }

    /// Reads the items' sizes and dates in the background (`Explorer::rows_of`): of those known already only when `again`.
    fn read(&mut self, again: bool, cx: &mut Context<Self>) {
        let is_read = |path: &String| self.reading.contains(path) || (!again && self.entries.contains_key(path));
        let asked: Vec<String> = self.paths.iter().filter(|path| !is_read(path)).cloned().collect();
        if asked.is_empty() {
            return;
        }
        self.reading.extend(asked.iter().cloned());
        let paths = asked.into_iter().map(PathBuf::from).collect();
        let looking = self.explorer.read(cx).rows_of(paths);
        cx.spawn(async move |this, cx| {
            let rows = looking.await;
            this.update(cx, |this, cx| {
                for row in rows {
                    // The basket names its items by text.
                    let Some(path) = row.path.to_str().map(str::to_string) else {
                        continue;
                    };
                    this.reading.remove(&path);
                    // Without a date it couldn't be read just now, and what was known of it is more.
                    let is_news = row.modified != 0 || !this.entries.contains_key(&path);
                    if is_news && this.paths.contains(&path) {
                        this.entries.insert(path, row);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes one item out (the row's button, Delete).
    pub fn remove(&mut self, path: &str, cx: &mut Context<Self>) {
        let path = path.to_string();
        self.explorer.update(cx, |e, cx| e.remove_from_basket(&path, cx));
    }

    /// Takes everything out. The files stay where they are.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, Explorer::empty_basket);
    }

    /// Asks the window to do one of the basket's jobs.
    fn job(event: MenuEvent, cx: &mut Context<Self>) {
        cx.emit(BasketDrawerEvent::Menu(event));
    }

    /// Batch rename.
    pub fn rename(cx: &mut Context<Self>) {
        Self::job(MenuEvent::BasketRename, cx);
    }

    /// Compare, with exactly two files in the basket.
    pub fn compare(&mut self, cx: &mut Context<Self>) {
        if let Some((left, right)) = self.compare_pair() {
            Self::job(MenuEvent::Compare { left, right }, cx);
        }
    }

    /// Zip.
    pub fn zip(cx: &mut Context<Self>) {
        Self::job(MenuEvent::BasketZip, cx);
    }

    /// Move here (the folder the active pane shows).
    pub fn move_here(&mut self, cx: &mut Context<Self>) {
        if self.here {
            Self::job(MenuEvent::BasketMove, cx);
        }
    }

    /// Copy here.
    pub fn copy_here(&mut self, cx: &mut Context<Self>) {
        if self.here {
            Self::job(MenuEvent::BasketCopy, cx);
        }
    }

    /// Drags the whole basket out of the window, to a folder in File Explorer, the desktop, a mail.
    pub fn drag_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.press = None;
        if self.paths.is_empty() {
            return;
        }
        // The basket holds its items as text.
        let paths = self.paths.iter().map(PathBuf::from).collect();
        let ended = start_drag(cx, paths, Offer::Any);
        window
            .spawn(cx, async move |cx| {
                let ended = ended.await;
                cx.update(|window, cx| {
                    // The basket shows no folder to read again: it holds what was put in it.
                    dragdrop::finish_drag(ended, window, cx, |_| {});
                })
                .ok();
            })
            .detach();
    }

    fn step(&mut self, to: usize, cx: &mut Context<Self>) {
        if self.paths.is_empty() {
            return;
        }
        self.cursor = to.min(self.paths.len() - 1);
        self.scroll.scroll_to_item(self.cursor, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Shows item `ix` in its folder, selected. The drawer closes, as it would be over it.
    fn show(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.paths.get(ix).cloned() else {
            return;
        };
        self.close(window, cx);
        self.explorer
            .update(cx, |e, cx| e.reveal_in_app(Path::new(&path), cx).detach());
    }

    /// Delete: the item the keyboard is on leaves; the keyboard stays at the same place in the list.
    fn take_out_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.paths.get(self.cursor).cloned() {
            self.remove(&path, cx);
        }
    }

    /// Tells the thumbnail service which pictures the rows in `range` need, if that changed since last time: only the
    /// rows on screen, small. The service keeps what it made and cancels what scrolls away.
    fn show_thumbnails(&mut self, range: &Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        use std::hash::{Hash, Hasher};
        let scale = window.scale_factor();
        let wanted: Vec<&FileEntry> = range
            .clone()
            .filter_map(|i| self.paths.get(i))
            .filter_map(|path| self.entries.get(path))
            .filter(|entry| has_row_picture(entry))
            .collect();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (scale.to_bits(), PICTURE.to_bits()).hash(&mut hasher);
        for entry in &wanted {
            (&entry.path, entry.modified, entry.size).hash(&mut hasher);
        }
        let fingerprint = hasher.finish();
        if fingerprint == self.asked {
            return;
        }
        self.asked = fingerprint;
        let wants: Vec<Want> = wanted
            .into_iter()
            .filter_map(|entry| Want::for_entry(entry, PICTURE, scale))
            .collect();
        let id = cx.entity_id();
        self.thumbs
            .update(cx, |thumbs, cx| thumbs.show(id, "basket", wants, cx));
        release_images(window, self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()));
    }

    /// The accessible name of a row: the name, and what it is.
    fn row_name(&self, path: &str) -> SharedString {
        match self.entries.get(path) {
            Some(entry) if entry.dir => t!("{name}, folder", name = entry.name.clone()),
            Some(entry) => t!(
                "{name}, {size}",
                name = entry.name.clone(),
                size = format_size(entry.size)
            ),
            None => base_name(path).to_string().into(),
        }
    }

    /// A row's picture: the thumbnail when there is one, else the kind's own.
    fn picture(&self, path: &str, window: &Window, cx: &mut App) -> AnyElement {
        let across = px(PICTURE);
        let Some(entry) = self.entries.get(path) else {
            return div().size(across).flex_none().into_any_element();
        };
        let drawn = across * 0.9;
        let face = Face::of(entry, if entry.dir { drawn } else { across }, cx);
        if has_row_picture(entry) {
            let look = self.thumbs.read(cx).look(entry, PICTURE, window.scale_factor());
            if !matches!(look, Look::Icon) {
                return thumbnail::thumbnail_square(&look, &face, PICTURE, PICTURE * 0.8, false, cx).into_any_element();
            }
        }
        let of_label = entry.dir.then(|| self.folders.label_of(&Location::from_path(path), cx));
        let art = match of_label.flatten() {
            Some(color) if !face.is_of_windows() => labeled_folder(Some(color), &[], drawn, cx),
            _ => face.drawn(drawn, false, cx),
        };
        div()
            .size(across)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(art)
            .into_any_element()
    }

    fn rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.show_thumbnails(&range, window, cx);
        let t = theme::tokens(cx).clone();
        range
            .filter_map(|i| self.paths.get(i).cloned().map(|path| (i, path)))
            .map(|(i, path)| {
                let on_it = i == self.cursor;
                // Where the keyboard is shows once it is used: it says nothing to a mouse.
                let lit = on_it && window.last_input_was_keyboard();
                let name = self.row_name(&path);
                let shown = self
                    .entries
                    .get(&path)
                    .map_or_else(|| base_name(&path).to_string(), |e| e.name.clone());
                let size = self.entries.get(&path).filter(|e| !e.dir).map(|e| e.size);
                let facts = row_facts(size, parent_path(&path));
                let taken = path.clone();
                let remove_name = t!("Take out “{name}”", name = base_name(&path));
                row_start()
                    .id(("basket-item", i))
                    .role(Role::ListBoxOption)
                    .aria_label(name)
                    .aria_selected(on_it)
                    .aria_position_in_set(i)
                    .when(on_it, StatefulInteractiveElement::aria_active_descendant)
                    .test_support()
                    .h(space(ROW))
                    .w_full()
                    .px(space(2.))
                    .gap(space(2.))
                    .items_center()
                    .rounded(theme::size::RADIUS_ROW)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.accent))
                    .when(lit, |row| row.bg(t.selected))
                    .window_control_area(WindowControlArea::DragOut)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.cursor = i;
                        if event.click_count() == 2 {
                            this.show(i, window, cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            this.press = Some(event.position);
                        }),
                    )
                    .child(self.picture(&path, window, cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(theme::size::SM)
                                    .text_color(t.foreground)
                                    .child(one_line(("basket-name", i), isolate(shown))),
                            )
                            .child(
                                div()
                                    .text_size(theme::size::XS)
                                    .text_color(t.muted_foreground)
                                    .child(one_line(("basket-place", i), isolate(facts))),
                            ),
                    )
                    .child(
                        Button::new(("basket-take-out", i))
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .accessibility_label(remove_name.clone())
                            .tooltip(remove_name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove(&taken, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The heading, what the basket holds, and the buttons that empty it and that close the drawer.
    fn header(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let summary = summary_line(self.paths.len(), self.size_words(), self.folders());
        let heading = t!("Basket: {summary}", summary = &summary);
        row_start()
            .items_center()
            .gap(space(2.))
            .ps(3.)
            .pe(1.)
            .child(
                row_start()
                    .id("basket-summary")
                    .role(Role::Status)
                    .aria_label(heading)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap(space(2.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(theme::size::SM)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("Basket")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(isolate(summary)),
                    ),
            )
            .child(
                Button::new("basket-clear")
                    .ghost()
                    .small()
                    .label(t!("Clear"))
                    .tooltip(t!("Empty the basket: the files stay where they are"))
                    .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
            )
            .child(tool_button(
                "basket-close",
                IconName::X,
                t!("Close the basket"),
                t!("Close the basket (Esc)"),
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            ))
    }

    /// The jobs the basket does with what it holds: the two it is for in words, the others as pictures.
    fn jobs(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let here = |id, picture, label: SharedString| {
            let off = !self.here;
            let tip = if off {
                t!("Open a folder here first: it takes what the basket holds")
            } else {
                label.clone()
            };
            Button::new(id)
                .outline()
                .small()
                .icon(picture)
                .label(label)
                .tooltip(tip)
                .disabled(off)
        };
        let two = self.compare_pair().is_some();
        let compare_tip = if two {
            t!("Compare")
        } else {
            t!("Compare needs exactly two files in the basket")
        };
        let in_words = align_row(1.5)
            .flex_wrap()
            .child(
                here("basket-move", IconName::FolderInput, t!("Move here"))
                    .on_click(cx.listener(|this, _, _, cx| this.move_here(cx))),
            )
            .child(
                here("basket-copy", IconName::Copy, t!("Copy here"))
                    .on_click(cx.listener(|this, _, _, cx| this.copy_here(cx))),
            );
        let as_pictures = align_row(1.5)
            .flex_none()
            .child(tool_button(
                "basket-rename",
                IconName::PenLine,
                t!("Batch rename"),
                t!("Batch rename"),
                cx.listener(|_, _, _, cx| Self::rename(cx)),
            ))
            .child(
                tool_button(
                    "basket-compare",
                    IconName::GitCompareArrows,
                    t!("Compare"),
                    compare_tip,
                    cx.listener(|this, _, _, cx| this.compare(cx)),
                )
                .disabled(!two),
            )
            .child(tool_button(
                "basket-zip",
                IconName::Package,
                t!("Zip"),
                t!("Zip"),
                cx.listener(|_, _, _, cx| Self::zip(cx)),
            ));
        // The pictures go on a line of their own where the words are long, as in German.
        align_row(1.5)
            .flex_wrap()
            .justify_between()
            .ps(3.)
            .pe(1.)
            .pt(space(2.))
            .border_t_1()
            .border_color(t.border)
            .child(in_words)
            .child(as_pictures)
    }
}

impl Render for BasketDrawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open() || self.paths.is_empty() {
            return div().into_any_element();
        }
        self.folders.begin();
        let t = theme::tokens(cx).clone();
        let count = self.paths.len();
        // More than there is room for: half of the next one shows that the list goes on.
        let rows = nearest_f32(count).min(MOST_ROWS);

        let header = self.header(&t, cx);
        let jobs = self.jobs(&t, cx);

        let list = uniform_list(
            "basket-items",
            count,
            cx.processor(|this, range: Range<usize>, window, cx| this.rows(range, window, cx)),
        )
        .track_scroll(&self.scroll)
        .h(space(ROW) * rows)
        .min_h_0();

        let hint = div()
            .px(space(3.))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(t!("Drag any row to take all of it out of the window"));

        col()
            .id("basket-drawer")
            .role(Role::Group)
            .aria_label(t!("Basket"))
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .occlude()
            .w(space(96.))
            .max_w(relative(1.))
            // In a low window the rows give way, and scroll: its foot was under the window's.
            .max_h(menu_max_height(window))
            .gap(space(1.5))
            .py(space(2.))
            .rounded(theme::size::RADIUS_FLOAT)
            .text_start()
            .floats(cx)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.open.take().is_some() {
                    this.dismissed_at = Some(cx.background_executor().now());
                    this.release(cx);
                    cx.emit(BasketDrawerEvent::Dismissed);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousItem, _, cx| this.step(this.cursor.saturating_sub(1), cx)))
            .on_action(cx.listener(|this, _: &NextItem, _, cx| this.step(this.cursor + 1, cx)))
            .on_action(cx.listener(|this, _: &FirstItem, _, cx| this.step(0, cx)))
            .on_action(cx.listener(|this, _: &LastItem, _, cx| this.step(usize::MAX, cx)))
            .on_action(cx.listener(|this, _: &ShowItem, window, cx| {
                // On one of the drawer's buttons Enter presses it.
                if this.focus.is_focused(window) {
                    this.show(this.cursor, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &TakeOut, _, cx| this.take_out_cursor(cx)))
            .on_action(cx.listener(|this, _: &CloseDrawer, window, cx| this.close(window, cx)))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some(origin) = this.press else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.press = None;
                    return;
                }
                let (dx, dy) = (
                    f32::from(event.position.x - origin.x),
                    f32::from(event.position.y - origin.y),
                );
                if dx * dx + dy * dy >= DRAG_SQUARED {
                    this.drag_out(window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.press = None;
                }),
            )
            .child(div().flex_none().child(header))
            .child(
                col()
                    .min_h_0()
                    .id("basket-list")
                    .role(Role::ListBox)
                    .aria_label(t!("In the basket ({n})", n = format_count(count)))
                    .aria_size_of_set(count)
                    .test_support()
                    .px(space(1.))
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
            .child(hint.flex_none())
            .child(div().flex_none().child(jobs))
            .into_any_element()
    }
}

/// The line under a row's name: a file's size and the folder it is in, or a folder's place only.
fn row_facts(size: Option<u64>, place: String) -> String {
    i18n::join(
        &[size.map(format_size).unwrap_or_default(), place],
        i18n::Separator::Dot,
    )
}

/// What the heading says the basket holds: its items, their size once every item has been looked at, and that
/// folders weren't measured when it holds any.
fn summary_line(count: usize, size: Option<String>, folders: usize) -> String {
    let not_measured = if folders > 0 {
        t!("folders not measured").to_string()
    } else {
        String::new()
    };
    i18n::join(
        &[plural(count, "item"), size.unwrap_or_default(), not_measured],
        i18n::Separator::Dot,
    )
}

#[cfg(test)]
mod tests {
    use super::{row_facts, summary_line};
    use crate::i18n::{Separator, join};
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};

    /// A row's facts and the heading's are set apart by the separator the language words, not by a " · " written
    /// in the code.
    #[test]
    fn the_facts_are_set_apart_by_the_languages_separator() {
        let said = |language| {
            speaking(language, || {
                (
                    row_facts(Some(2048), "C:\\Work".into()),
                    row_facts(None, "C:\\Work".into()),
                    summary_line(3, Some("12 KB".into()), 1),
                )
            })
        };
        let english = said(Language::En);
        assert_eq!(english.0, "2.0 KB · C:\\Work");
        assert_eq!(english.1, "C:\\Work");
        assert_eq!(english.2, "3 items · 12 KB · folders not measured");
        let apart = speaking(Language::Pseudo, || {
            (
                join(&["2.0 KB", "C:\\Work"], Separator::Dot),
                join(
                    &[
                        plural(3, "item"),
                        "12 KB".into(),
                        crate::t!("folders not measured").to_string(),
                    ],
                    Separator::Dot,
                ),
            )
        });
        let pseudo = said(Language::Pseudo);
        assert_eq!((pseudo.0, pseudo.2), apart);
    }
}
