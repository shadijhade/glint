//! The folders used most, above Recent, as File Explorer's Home has them.
//!
//! [`MOST`] and [`frequent`] rank the visits (pure, tested). [`FrequentFolders`] is the view, one per pane, placed
//! above the list or grid where [`shown_for`] says so. A click opens the folder in the pane's tab, a middle click in
//! a new tab, and each tile takes dropped files (copied, moved or linked, as the drop says). A right-click or the menu
//! key emits [`FrequentFoldersEvent::ContextMenu`] for the shared place menu.
//!
//! The visits come from the explorer's memory, and the view rebuilds whenever the explorer changes. The tiles are tab
//! stops; the arrows, Home and End move between them and Enter or Space opens.

#[cfg(test)]
mod tests;

use crate::components::cursor::{asks_for_menu, menu_under};
use crate::components::tab_strip::glyph_at;
use crate::explorer::{Explorer, NavOptions, Tab, droppable, explorer};
use crate::kit::prelude::*;
use crate::platform::dragdrop::Answer;
use crate::{drops, theme};
use crate::{i18n, t};
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::paths::{base_name, parent_path};
use glint_model::rank::{Visit, frecency};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The most folders shown.
pub const MOST: usize = 8;

/// What the view asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrequentFoldersEvent {
    /// A right click or the menu key on a folder: the window's place menu for `path`, at `position` in the window.
    ContextMenu { path: Location, position: Point<Pixels> },
}

impl EventEmitter<FrequentFoldersEvent> for FrequentFolders {}

/// Whether a tab gets the frequent folders above its files: it shows Recent, and no search runs
/// there.
pub fn shown_for(tab: &Tab) -> bool {
    tab.location.is_recent() && tab.find.is_none()
}

/// The folders opened most, and most lately: the folders among `visits`, best frecency first (ties keep the order the
/// visits are kept in: the sort is stable), at most [`MOST`]. `now` is Unix milliseconds.
#[must_use]
pub fn frequent<'a>(visits: impl IntoIterator<Item = (Location, &'a Visit)>, now: i64) -> Vec<Location> {
    let mut ranked: Vec<(Location, f64)> = visits
        .into_iter()
        .filter(|(folder, _)| folder.is_folder_path())
        .map(|(folder, visit)| (folder, frecency(visit, now)))
        .collect();
    // `sort_by` is stable. A NaN can't come out of frecency (a count times a constant), so `Equal` is only a
    // fallback that keeps the sort total.
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
    ranked.into_iter().take(MOST).map(|(folder, _)| folder).collect()
}

/// A tile's text, made when the visits change and not per frame.
struct Tile {
    path: Location,
    /// The folder's name, or the whole path for a root ("C:\").
    name: SharedString,
    /// The folder it is in, or the path again for a root.
    parent: SharedString,
    focus: FocusHandle,
}

/// The folders used most, in a grid of tiles. One per pane.
pub struct FrequentFolders {
    pane: usize,
    tiles: Vec<Tile>,
    /// The tile (by index) files dragged over would drop into, while the drop is taken; the tiles light from it.
    drop_over: drops::Lit,
    /// Where each tile was drawn last.
    places: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// The visits ranked last ([`crate::explorer::Memory::visits_version`]): the explorer changes on every key
    /// press, its visits once per folder opened.
    ranked: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

impl FrequentFolders {
    /// The frequent folders for `pane`: a click opens a folder in that pane's tab.
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        // Observing (not only `MemoryChanged`): `set_memory` hands over the saved visits without an event.
        let subscriptions = vec![cx.observe(&explorer, |this, _, cx| this.rebuild(cx))];
        let mut this = FrequentFolders {
            pane,
            tiles: Vec::new(),
            drop_over: drops::Lit::default(),
            places: Rc::default(),
            ranked: None,
            _subscriptions: subscriptions,
        };
        this.rebuild(cx);
        this
    }

    /// There are no folders to show (the view then draws nothing).
    #[cfg(test)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// The paths of the folders shown, best first.
    #[must_use]
    pub fn paths(&self) -> Vec<Location> {
        self.tiles.iter().map(|tile| tile.path.clone()).collect()
    }

    /// Ranks the visits again. Tiles keep their focus handles by position, so the keyboard stays put.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let version = explorer(cx).read(cx).memory().visits_version();
        if self.ranked == Some(version) {
            return;
        }
        self.ranked = Some(version);
        let now = now_ms();
        let folders = explorer(cx).read_with(cx, |explorer, _| frequent(explorer.memory().visits(), now));
        if folders == self.paths() {
            return;
        }
        let old: Vec<FocusHandle> = self.tiles.iter().map(|tile| tile.focus.clone()).collect();
        self.tiles = folders
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                // A tile shows the folder's name and the folder it is in by their text.
                let text = path.text().into_owned();
                let name = match base_name(&text) {
                    "" => text.clone(),
                    name => name.to_string(),
                };
                let parent = match parent_path(&text) {
                    parent if parent.is_empty() => text,
                    parent => parent,
                };
                Tile {
                    name: name.into(),
                    parent: parent.into(),
                    path,
                    focus: old.get(i).cloned().unwrap_or_else(|| cx.focus_handle().tab_stop(true)),
                }
            })
            .collect();
        self.drop_over.clear();
        cx.notify();
    }

    /// Opens a folder in this pane's tab (`navigate(path)`).
    fn open(&self, path: &Location, cx: &mut Context<Self>) {
        let pane = self.pane;
        explorer(cx).update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            let tab = explorer.pane_tab_id(pane);
            explorer.navigate(path.clone(), NavOptions::in_tab(tab), cx);
        });
    }

    /// A middle click: the folder opens in a new tab beside this pane's.
    fn open_in_new_tab(&self, path: &Location, cx: &mut Context<Self>) {
        let pane = self.pane;
        explorer(cx).update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            explorer.open_in_new_tab(path.clone(), cx);
        });
    }

    /// Whether a drop of `paths` on the folder is taken: not into an archive (read-only), and not where every file
    /// already is.
    fn drop_accepted(paths: &[PathBuf], dest: &Location) -> bool {
        !dest.in_archive_path() && paths.iter().any(|path| droppable(path, Path::new(&*dest.os_text())))
    }

    /// Files dragged over tile `index`: says what a drop would do, and lights the tile while it is taken.
    fn drag_over_tile(&mut self, index: usize, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let Some(tile) = self.tiles.get(index) else {
            return;
        };
        if !drops::are_over(event, cx) {
            self.drop_over.leave(index, cx);
            return;
        }
        if Self::drop_accepted(drops::dragged(event), &tile.path) {
            let dest = tile.path.to_path_buf();
            drops::answer(cx, Answer::Accept(drops::into_folder(tile.name.to_string(), &dest)));
            self.drop_over.enter(index, cx);
        } else {
            drops::answer(cx, Answer::Refuse);
            self.drop_over.leave(index, cx);
        }
    }

    /// Files dropped on a tile go into its folder: copied, moved or linked, as the drop says.
    fn drop_on_tile(&mut self, index: usize, dropped: &ExternalPaths, cx: &mut Context<Self>) {
        self.drop_over.clear();
        cx.notify();
        let Some(dest) = self.tiles.get(index).map(|tile| tile.path.clone()) else {
            return;
        };
        if !Self::drop_accepted(dropped.paths(), &dest) {
            return;
        }
        let (dest, paths) = (dest.to_path_buf(), dropped.paths().to_vec());
        let Some(action) = drops::action(&paths, &dest, cx) else {
            return;
        };
        explorer(cx).update(cx, |_, cx| Explorer::drop_files(paths, &dest, action, cx).detach());
    }

    /// The tile in the next row `below` tile `at`, or above it, that is most in line with it. `at` when there is no row.
    fn across(&self, at: usize, below: bool) -> usize {
        let places = self.places.borrow();
        let Some(here) = places.get(at) else {
            return at;
        };
        let away = |place: &Bounds<Pixels>| {
            let down = place.top() - here.top();
            if below { down } else { -down }
        };
        let aside = |place: &Bounds<Pixels>| (place.center().x - here.center().x).abs();
        let rows = places.iter().enumerate().filter(|(_, place)| away(place) > px(1.));
        let near = |place| (f32::from(away(place)), f32::from(aside(place)));
        rows.min_by(|(_, a), (_, b)| near(a).partial_cmp(&near(b)).unwrap_or(Ordering::Equal))
            .map_or(at, |(index, _)| index)
    }

    /// Keys on the tiles: the arrows move (left and right along the reading direction, up and down by a row), Home and
    /// End jump, Enter and Space open, and the menu key opens the folder's menu. Other keys with a modifier are the
    /// shortcuts' and pass by.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.tiles.iter().position(|tile| tile.focus.is_focused(window)) else {
            return;
        };
        if asks_for_menu(&event.keystroke) {
            let place = self.places.borrow().get(current).copied();
            if let (Some(tile), Some(place)) = (self.tiles.get(current), place) {
                cx.emit(FrequentFoldersEvent::ContextMenu {
                    path: tile.path.clone(),
                    position: menu_under(place),
                });
            }
            cx.stop_propagation();
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let last = self.tiles.len().saturating_sub(1);
        let rtl = i18n::is_rtl();
        let target = match event.keystroke.key.as_str() {
            "right" if rtl => current.saturating_sub(1),
            "left" if rtl => (current + 1).min(last),
            "right" => (current + 1).min(last),
            "left" => current.saturating_sub(1),
            "down" => self.across(current, true),
            "up" => self.across(current, false),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                if let Some(path) = self.tiles.get(current).map(|tile| tile.path.clone()) {
                    self.open(&path, cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        if let Some(tile) = self.tiles.get(target) {
            tile.focus.focus(window, cx);
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn tile(&self, index: usize, tile: &Tile, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let glyph = glyph_at(explorer(cx).read(cx), &tile.path);
        let picture = glyph.picture(Some(&tile.path), theme::rem_size(cx) * 1.5, true, cx);
        let (open_path, middle_path, menu_path, tip) = (
            tile.path.clone(),
            tile.path.clone(),
            tile.path.clone(),
            // The tooltip shows the folder's text.
            SharedString::from(tile.path.text().into_owned()),
        );
        div()
            .id(("frequent-folder", index))
            .role(Role::Button)
            .aria_label(tile.name.clone())
            .aria_description(tip.clone())
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .test_support()
            .track_focus(&tile.focus)
            .focus(|style| style.border_color(t.ring))
            .flex()
            .items_center()
            .gap(space(2.))
            .min_w(rems(11.))
            .flex_basis(rems(11.))
            .flex_grow(1.)
            .flex_shrink(1.)
            .px(space(2.))
            .py(space(1.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(|style| style.bg(t.accent))
            .drag_over::<ExternalPaths>(self.drop_over.style(index, t.primary))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                this.drag_over_tile(index, event, cx);
            }))
            .on_drop(cx.listener(move |this, dropped: &ExternalPaths, _, cx| this.drop_on_tile(index, dropped, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(&open_path, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| this.open_in_new_tab(&middle_path, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.emit(FrequentFoldersEvent::ContextMenu {
                        path: menu_path.clone(),
                        position: event.position,
                    });
                }),
            )
            .child(picture)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(theme::size::SM)
                            .child(isolate(tile.name.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(isolate(tile.parent.clone())),
                    ),
            )
    }
}

impl Render for FrequentFolders {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tiles.is_empty() {
            // Nothing at all.
            return div().into_any_element();
        }
        let t = theme::tokens(cx).clone();
        let places = Rc::clone(&self.places);
        let tiles: Vec<AnyElement> = self
            .tiles
            .iter()
            .enumerate()
            .map(|(i, tile)| self.tile(i, tile, cx).into_any_element())
            .collect();
        div()
            .id("frequent-folders")
            .role(Role::Group)
            .aria_label(t!("Frequent folders"))
            .test_support()
            .flex_none()
            .w_full()
            .border_b_1()
            .border_color(t.border)
            .px(space(3.))
            .py(space(2.5))
            .text_start()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)))
            .child(
                div()
                    .mb(space(1.5))
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted_foreground)
                    .child(t!("Frequent folders")),
            )
            .child(
                row_start()
                    .on_children_prepainted(move |drawn, _, _| *places.borrow_mut() = drawn)
                    .flex_wrap()
                    .gap(space(1.))
                    .children(tiles),
            )
            .into_any_element()
    }
}
