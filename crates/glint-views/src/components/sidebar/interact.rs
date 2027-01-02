//! What the sidebar does for a row: activate it, its menus, and files dropped on it.

use super::order::Movable;
use super::rows::{Line, Row, label_search, tag_search};
use super::tag_dialogs::{open_rename_tag, open_take_off_tag};
use super::{Sidebar, SidebarEvent, SidebarRequest, drop, foot, hidden, pins, row_name};
use crate::actions;
use crate::components::dragged_mark;
use crate::components::file_list::lego;
use crate::components::held_files::SPRING_DELAY;
use crate::components::menus::{Entry, Node, SidebarSeat};
use crate::components::preview;
use crate::components::slim::Slim;
use crate::components::tab_strip::menu as tab_menu;
use crate::explorer::{DropAction, Explorer, NavOptions};
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::platform::dragdrop::Answer;
use crate::{core_bridge, drops, state, t};
use glint_model::location::Location;
use glint_model::paths::RECYCLE_BIN;
use glint_model::sidebar::{SidebarFoot, SidebarPart, SidebarSection};
use glint_model::store::{PinKind, SavedSearch};
use std::path::{Path, PathBuf};

/// Names the notice that says why finding what has a tag failed: one per tag, so a second failure replaces it.
pub(super) struct TagSearchFailed;

/// A row of a tag's menu, for the tag it names.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TagAction {
    /// Renames the tag on every file that has it.
    Rename(String),
    /// Takes the tag off every file that has it.
    TakeOff(String),
}

/// A row of the sidebar's own menu: of a section's title, or of the empty part.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SidebarChoice {
    /// Puts the first where the second stands: the section, up or down.
    Move(Movable, Movable),
    /// Reorders a foot button in `Settings::sidebar_foot_order`.
    MoveFoot(SidebarFoot, SidebarFoot),
    Hide(SidebarPart),
    /// Toggles compact icon-only footer buttons.
    ToggleCompactFooter,
    /// Makes the sidebar a strip that opens on hover, or whole at any time.
    OpenOnHover,
    /// Edits the sidebar.
    Edit,
    /// Puts the preview pane at the sidebar's foot, or back beside the files.
    MovePreview,
    /// Pins what is pinned in File Explorer.
    ExplorersPins,
    AddConnection,
    /// Takes a saved search out of the sidebar.
    RemoveSearch(SavedSearch),
}

impl TagAction {
    /// The tag the row is for.
    fn tag(&self) -> &str {
        match self {
            TagAction::Rename(tag) | TagAction::TakeOff(tag) => tag,
        }
    }
}

impl Sidebar {
    /// What Enter or Space on a row does, and a click on any but a folder of the tree ([`Sidebar::press`]).
    pub(super) fn activate(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix).cloned() else {
            return;
        };
        match row {
            Row::Place(file) if file.is_file() => self.show_file(&file.location, cx),
            Row::Place(_) | Row::Folder(_) | Row::Heading { link: Some(_), .. } => {
                if let Some(target) = row.target().cloned() {
                    self.explorer
                        .update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx));
                }
            }
            Row::Group(group) => self.explorer.update(cx, |e, cx| e.open_pinned(&group.id, cx)),
            Row::Search(s) => cx.emit(SidebarEvent::RunSavedSearch(s.saved())),
            Row::Label(label) => cx.emit(SidebarEvent::RunSavedSearch(label_search(&label.name))),
            Row::Tag(tag) => cx.emit(SidebarEvent::RunSavedSearch(tag_search(&tag.name))),
            Row::AddConnection => cx.emit(SidebarEvent::AddConnection),
            Row::Edit(edit) => Self::toggle_shown(&edit, cx),
            Row::Reset => Self::reset(cx),
            // A title that opens nothing folds its section, where it folds.
            Row::Heading {
                section,
                folded: Some(_),
                ..
            } => self.toggle_fold(section, cx),
            Row::Heading { .. } | Row::Offer { .. } | Row::Note { .. } | Row::Workspaces | Row::Foot(_) => {}
        }
    }

    /// What a click on a row does. A folder of the tree opens in the tree with it, or closes: the tab stays on the folder
    /// it shows while someone looks through the tree, and a middle-click opens one of its own. A click goes to the folder
    /// where Settings say so, and in a window that answers a program's dialog, which has one tab.
    fn press(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.rows.get(ix) {
            Some(Row::Folder(folder)) if self.offer.is_none() && !state::settings(cx).tree.click_opens => {
                if folder.has != Some(false) {
                    let folder = folder.location.clone();
                    self.fold(&folder, window, cx);
                }
            }
            _ => self.activate(ix, cx),
        }
    }

    /// A click: the keyboard moves there, and the row does its thing.
    pub(super) fn click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = Some(ix);
        window.focus(&self.focus, cx);
        self.press(ix, window, cx);
        cx.notify();
    }

    /// A click or Enter with Shift held: a pinned program starts once more, though it has a window, as from the taskbar.
    /// Any other row does what it does without Shift.
    pub(super) fn click_with_shift(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.rows.get(ix) {
            Some(Row::Place(file)) if file.is_file() => {
                let file = file.location.clone();
                self.cursor = Some(ix);
                window.focus(&self.focus, cx);
                self.open_file(&file, cx);
                cx.notify();
            }
            _ => self.click(ix, window, cx),
        }
    }

    /// A press opens `folder` in the tree, or closes it.
    pub(super) fn fold(&mut self, folder: &Location, window: &mut Window, cx: &mut Context<Self>) {
        // The row's tooltip would cover the folders that come in under it.
        window.dismiss_tooltips();
        self.toggle_folder(folder, None, cx);
    }

    /// Hop mode (Alt+J): row `ix` is a target on show, and a hint on it is a click on it.
    pub(super) fn hop<E: ParentElement>(el: E, ix: usize, name: impl Into<SharedString>, cx: &mut Context<Self>) -> E {
        crate::components::hop::mark(el, || {
            let me = cx.entity().downgrade();
            crate::components::hop::Mark::new(
                crate::components::hop::Kind::Place,
                cx.entity_id().as_u64(),
                name,
                move |window, cx| {
                    me.update(cx, |this, cx| {
                        // The keyboard would open a sidebar that is a strip now, and hold it open.
                        if this.slim.get().is_some_and(Slim::is_strip) {
                            this.press(ix, window, cx);
                        } else {
                            this.click(ix, window, cx);
                        }
                    })
                    .ok();
                },
            )
        })
    }

    /// Middle-click or Ctrl+Enter on a place, a folder or the title of This PC: a new tab for it, as in a browser. The one
    /// for a folder of the tree is shown, as a click on that need not open it. A file has none.
    pub(super) fn open_in_new_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else {
            return;
        };
        if let Some(target) = row.target().cloned() {
            // The new tab's row pushes this one from under the pointer, and its tooltip was on the way.
            window.dismiss_tooltips();
            let in_tree = matches!(row, Row::Folder(_));
            self.explorer.update(cx, |e, cx| {
                if in_tree {
                    e.show_in_new_tab(target, cx);
                } else {
                    e.open_in_new_tab(target, cx);
                }
            });
        }
    }

    /// Takes a saved search out of the sidebar. `window` says so when that wasn't done.
    pub(super) fn remove_search(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Row::Search(s)) = self.rows.get(ix) {
            Self::forget_search(s.saved(), window, cx);
        }
    }

    fn forget_search(search: SavedSearch, window: &mut Window, cx: &mut Context<Self>) {
        kept::make(Change::RemoveSavedSearch, window, cx, |app| {
            app.toggle_saved_search(search);
        });
    }

    /// Opens row `ix`'s menu at `position`: a tag's, a saved search's, and a section title's (which a label has too, as the
    /// keyboard doesn't land on the labels' title) are the sidebar's own, and for a place or a tree folder the shared folder
    /// menu is asked for. While the sidebar is edited, what nobody put there has no menu: a press hides it or shows it.
    fn open_menu(&mut self, ix: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else {
            return;
        };
        match row.plain() {
            Row::Tag(tag) => {
                let name = tag.name.clone();
                self.open_tag_menu(name, position, window, cx);
            }
            Row::Heading { .. } => self.open_title_menu(ix, position, window, cx),
            Row::Group(group) => {
                let group = group.clone();
                self.open_group_menu(&group, position, window, cx);
            }
            Row::Place(file) if file.is_file() => {
                let (file, name) = (file.location.clone(), row_name(row));
                self.open_file_menu(file, name, self.beside(ix), position, window, cx);
            }
            Row::Label(_) => {
                if let Some(title) = self.rows[..ix].iter().rposition(Row::is_title) {
                    self.open_title_menu(title, position, window, cx);
                }
            }
            place @ (Row::Place(_) | Row::Folder(_)) if !self.editing || place.part().is_none() => {
                if let Some(path) = place.target().cloned() {
                    let pin = |beside| match beside {
                        Some(Movable::Pin(place)) => Some(place),
                        Some(Movable::Section(_) | Movable::File(_) | Movable::Foot(_)) | None => None,
                    };
                    let (above, below) = self.beside(ix);
                    let part = place.part();
                    let seat = SidebarSeat {
                        // What is there by itself stays there, also when it is pinned as well.
                        elsewhere: pins::elsewhere(&path, cx).filter(|_| part.is_none()),
                        part,
                        above: pin(above),
                        below: pin(below),
                    };
                    cx.emit(SidebarRequest::ContextMenu { path, seat, position });
                }
            }
            Row::Search(s) => {
                let (label, remove) = (s.query.clone().into(), SidebarChoice::RemoveSearch(s.saved()));
                let remove = Entry::pick(t!("Remove from the sidebar"), IconName::X, remove).node();
                self.show_own_menu(vec![remove], label, position, window, cx);
            }
            Row::AddConnection if !self.editing && self.offer.is_none() => {
                let nodes = vec![
                    Entry::pick(
                        t!("Hide from sidebar"),
                        IconName::EyeOff,
                        SidebarChoice::Hide(SidebarPart::AddConnection),
                    )
                    .node(),
                    Node::Separator,
                    Self::edit_row(),
                ];
                self.show_own_menu(nodes, t!("Add a connection"), position, window, cx);
            }
            Row::AddConnection => self.open_empty_menu(position, window, cx),
            _ => {}
        }
    }

    /// Opens the menu of the section title in row `ix` at `at`: the section goes up, down or away, and the rest of the
    /// sidebar is a press further.
    fn open_title_menu(&mut self, ix: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix).filter(|_| self.offer.is_none()) else {
            return;
        };
        let (Some(section), label) = (Movable::of(row), row_name(row)) else {
            return;
        };
        let hide = row
            .part()
            .filter(|_| !self.editing)
            .map(|part| Entry::pick(t!("Hide from sidebar"), IconName::EyeOff, SidebarChoice::Hide(part)).node());
        let (above, below) = self.beside(ix);
        let put = |label, icon, target: Option<Movable>| {
            target.map(|target| Entry::pick(label, icon, SidebarChoice::Move(section.clone(), target)).node())
        };
        let mut nodes: Vec<Node> = [
            put(t!("Move up"), IconName::ArrowUp, above),
            put(t!("Move down"), IconName::ArrowDown, below),
            hide,
        ]
        .into_iter()
        .flatten()
        .collect();
        if !self.editing {
            nodes.extend([Node::Separator, Self::edit_row()]);
            // Where pins are is where they are looked for.
            if let Movable::Section(SidebarSection::QuickAccess | SidebarSection::Pinned) = section {
                nodes.push(Self::explorers_pins_row());
            }
        }
        self.show_own_menu(nodes, label.into(), at, window, cx);
    }

    /// Opens the context menu of a foot button (`Plugins`, `Themes`, `Settings`).
    pub(super) fn open_foot_menu(
        &mut self,
        foot: SidebarFoot,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing || self.offer.is_some() {
            return;
        }
        let ordered = foot::shown(cx);
        let opens_on_hover = state::settings(cx).rail.opens_on_hover;
        let compact = foot::is_compact(self, cx);
        let pos = ordered.iter().position(|item| *item == foot);
        let above = pos
            .and_then(|ix| ix.checked_sub(1))
            .and_then(|ix| ordered.get(ix))
            .copied();
        let below = pos.and_then(|ix| ordered.get(ix + 1)).copied();
        let put = |(label, icon): (SharedString, IconName), target: Option<SidebarFoot>| {
            target.map(|target| Entry::pick(label, icon, SidebarChoice::MoveFoot(foot, target)).node())
        };
        // Side by side, the one before is at the side that reading starts from.
        let (back, on) = match (compact, crate::i18n::is_rtl()) {
            (false, _) => (
                (t!("Move up"), IconName::ArrowUp),
                (t!("Move down"), IconName::ArrowDown),
            ),
            (true, false) => (
                (t!("Move left"), IconName::ArrowLeft),
                (t!("Move right"), IconName::ArrowRight),
            ),
            (true, true) => (
                (t!("Move right"), IconName::ArrowRight),
                (t!("Move left"), IconName::ArrowLeft),
            ),
        };
        let mut nodes: Vec<Node> = [
            put(back, above),
            put(on, below),
            Some(
                Entry::pick(
                    t!("Hide from sidebar"),
                    IconName::EyeOff,
                    SidebarChoice::Hide(SidebarPart::Foot(foot)),
                )
                .node(),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        nodes.push(Node::Separator);
        if !opens_on_hover {
            nodes.push(
                Entry::pick(
                    t!("Compact sidebar footer"),
                    IconName::LayoutGrid,
                    SidebarChoice::ToggleCompactFooter,
                )
                .checked(compact)
                .node(),
            );
        }
        nodes.push(Self::edit_row());
        self.show_own_menu(nodes, t!(foot.title()), at, window, cx);
    }

    /// Opens the right-click menu on the Workspaces button.
    pub(super) fn open_workspaces_context_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing || self.offer.is_some() {
            return;
        }
        let nodes = vec![
            Entry::pick(
                t!("Hide from sidebar"),
                IconName::EyeOff,
                SidebarChoice::Hide(SidebarPart::Workspaces),
            )
            .node(),
            Node::Separator,
            Self::edit_row(),
        ];
        self.show_own_menu(nodes, t!("Workspaces"), at, window, cx);
    }

    /// Opens the sidebar's own menu at `at`: that of its empty part, and of the head of the tabs over the places.
    pub fn open_empty_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // What it does is for Glint's own window to keep, not for one that answers a program's dialog.
        if self.editing || self.offer.is_some() {
            return;
        }
        let (words, glyph) = if preview::is_in_sidebar(cx) {
            (t!("Move the preview beside the files"), IconName::PanelRight)
        } else {
            (t!("Move the preview to the sidebar"), IconName::PanelLeft)
        };
        let mut rows = vec![Self::edit_row()];
        if preview::can_move(cx) {
            rows.push(Entry::pick(words, glyph, SidebarChoice::MovePreview).node());
        }
        let opens_on_hover = state::settings(cx).rail.opens_on_hover;
        rows.extend([
            Entry::pick(
                t!("Expand the sidebar on hover"),
                IconName::PanelLeftOpen,
                SidebarChoice::OpenOnHover,
            )
            .checked(opens_on_hover)
            .key_of(&actions::ToggleSidebar)
            .node(),
            Node::Separator,
            Self::explorers_pins_row(),
            Entry::pick(t!("Add a connection"), IconName::Plus, SidebarChoice::AddConnection).node(),
        ]);
        self.show_own_menu(rows, t!("Places"), at, window, cx);
    }

    fn explorers_pins_row() -> Node {
        Entry::pick(
            t!("Add File Explorer's pins"),
            IconName::Pin,
            SidebarChoice::ExplorersPins,
        )
        .node()
    }

    fn edit_row() -> Node {
        Entry::pick(t!("Edit sidebar"), IconName::SlidersHorizontal, SidebarChoice::Edit).node()
    }

    fn show_own_menu(
        &mut self,
        nodes: Vec<Node>,
        label: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace_menu = None;
        self.row_menu = tab_menu::Popup::show(nodes, label, at, window, cx, |this, chose, window, cx| {
            let menu = this.row_menu.take();
            this.menu_closed(menu, window, cx);
            match chose {
                Some(SidebarChoice::Move(section, target)) => section.take_place_of(&target, window, cx),
                Some(SidebarChoice::MoveFoot(foot, target)) => {
                    state::update(cx, |s| foot.take_place_of(target, &mut s.sidebar_foot_order));
                }
                Some(SidebarChoice::Hide(part)) => hidden::hide(part, window, cx),
                Some(SidebarChoice::ToggleCompactFooter) => {
                    state::update(cx, |s| s.rail.compact_footer = !s.rail.compact_footer);
                }
                Some(SidebarChoice::OpenOnHover) => window.dispatch_action(actions::ToggleSidebar.boxed_clone(), cx),
                Some(SidebarChoice::Edit) => this.edit(window, cx),
                Some(SidebarChoice::MovePreview) => window.dispatch_action(actions::MovePreview.boxed_clone(), cx),
                Some(SidebarChoice::ExplorersPins) => this.add_explorers_pins(window, cx),
                Some(SidebarChoice::AddConnection) => cx.emit(SidebarEvent::AddConnection),
                Some(SidebarChoice::RemoveSearch(search)) => Self::forget_search(search, window, cx),
                None => {}
            }
            cx.notify();
        });
        cx.notify();
    }

    /// `menu` of the sidebar's has closed: the keyboard comes back to the row it was on, unless a press beside the menu gave
    /// it to something else.
    pub(super) fn menu_closed(&self, menu: Option<tab_menu::Popup>, window: &mut Window, cx: &mut Context<Self>) {
        if menu.is_some_and(|menu| menu.has_keyboard(window, cx)) {
            window.focus(&self.focus, cx);
        }
    }

    /// Opens the menu of the tag `name` at `at`: *Rename everywhere…* and *Take off every file…*.
    fn open_tag_menu(&mut self, name: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = vec![
            Entry::pick(t!("Rename everywhere…"), IconName::Tag, TagAction::Rename(name.clone())).node(),
            Entry::pick(t!("Take off every file…"), IconName::Eraser, TagAction::TakeOff(name)).node(),
        ];
        self.workspace_menu = None;
        self.row_menu = tab_menu::Popup::show(nodes, t!("Tag"), at, window, cx, |this, chose, window, cx| {
            let menu = this.row_menu.take();
            this.menu_closed(menu, window, cx);
            if let Some(action) = chose {
                this.tag_chose(action, window, cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    /// A row of a tag's menu was chosen: finds what has the tag (off the UI thread), and asks, or says that nothing
    /// is found or why the search failed.
    fn tag_chose(&mut self, action: TagAction, window: &mut Window, cx: &mut Context<Self>) {
        let tag = action.tag().to_owned();
        let finding = (self.sources.tagged)(tag.clone());
        // The dialog opens at once and says it is finding what has the tag (long where the index doesn't cover a
        // drive); what is found fills it in, or closes it with a notice when nothing is or the search failed.
        let (dialog, rename_view, take_off_view) = match action {
            TagAction::Rename(tag) => {
                let view = open_rename_tag(tag, window, cx);
                (view.entity_id(), Some(view.downgrade()), None)
            }
            TagAction::TakeOff(tag) => {
                let view = open_take_off_tag(tag, window, cx);
                (view.entity_id(), None, Some(view.downgrade()))
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = core_bridge::call(finding).await;
            this.update_in(cx, |_, window, cx| {
                // A dialog the person already closed is left alone, and so is whatever opened since.
                let alive = rename_view.as_ref().is_some_and(|v| v.upgrade().is_some())
                    || take_off_view.as_ref().is_some_and(|v| v.upgrade().is_some());
                if !alive {
                    return;
                }
                let notice = match found {
                    Ok(paths) if !paths.is_empty() => {
                        if let Some(view) = rename_view.and_then(|v| v.upgrade()) {
                            view.update(cx, |view, cx| view.found(paths, cx));
                        } else if let Some(view) = take_off_view.and_then(|v| v.upgrade()) {
                            view.update(cx, |view, cx| view.found(paths, cx));
                        }
                        return;
                    }
                    Ok(_) => Notification::info(t!("Nothing has the tag “{tag}” where Glint can search", tag = tag)),
                    Err(error) => Notification::error(error.to_string())
                        .title(t!("Couldn't find what has the tag “{tag}”", tag = isolate(tag.clone())))
                        .id1::<TagSearchFailed>(tag),
                };
                crate::dialogs::close(dialog, window, cx);
                window.push_notification(notice, cx);
            })
            .ok();
        })
        .detach();
    }

    /// A right-click on row `ix`: the keyboard moves there, where it can, and the menu is asked for at the pointer.
    pub(super) fn right_click(
        &mut self,
        ix: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The empty part's menu is for a press that no row took.
        cx.stop_propagation();
        if self.rows.get(ix).is_some_and(Row::focusable) {
            self.cursor = Some(ix);
        }
        window.focus(&self.focus, cx);
        self.open_menu(ix, position, window, cx);
        cx.notify();
    }

    /// The menu key or Shift+F10 on the row the keyboard is on: the menu opens at the row's bottom-start corner.
    pub(super) fn keyboard_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.cursor else {
            return false;
        };
        let at = self.line_of(ix);
        let bounds = self
            .list
            .bounds_for_item(at)
            .unwrap_or_else(|| self.list.viewport_bounds());
        // The second tile of a line starts at the line's middle.
        let second = matches!(self.lines.get(at), Some(Line::Pair(_, Some(second))) if *second == ix);
        let x = if second {
            bounds.center().x
        } else if crate::i18n::is_rtl() {
            bounds.right()
        } else {
            bounds.left()
        };
        self.open_menu(ix, point(x, bounds.bottom()), window, cx);
        true
    }

    /// A drag of files moved over row `ix`: when the pointer is on it, says what a drop here would do (or that it would
    /// do nothing), and lights the row when it would take them.
    pub(super) fn drag_over(
        &mut self,
        ix: usize,
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = event.event.position;
        self.over.moved_to(at, cx);
        let Some(key) = self.rows.get(ix).map(Row::key) else {
            return;
        };
        let is_under = drops::are_over(event);
        let is_here = self.over.is_on(&key, at, is_under);
        if is_here {
            self.over.stand_on(&key, at);
        } else if is_under && self.over.asks_later() {
            drops::again_once_seen(window, cx);
        }
        self.hold_over(ix, is_here, cx);
        let Some(row) = self.rows.get(ix) else {
            return;
        };
        if !is_here {
            if self.drop_hover.as_deref() == Some(&key) {
                self.drop_hover = None;
                cx.notify();
            }
            return;
        }
        let name = row_name(row);
        let files = drops::dragged(event);
        let pins = matches!(drop::target_of(row), Some(drop::Target::Pins(_)));
        let row = row.clone();
        let accepted = if let Some(file) = row.opener() {
            let opens = self.opens_in(&file.location, files, cx);
            if let Some(opens) = &opens {
                lego::accept(name, opens, cx);
            }
            opens.is_some()
        } else {
            let pins = pins && self.has_pins(files, cx);
            let accepted = drop::under(&row, &name, files, pins, cx);
            if let Some(under) = &accepted {
                drops::answer(cx, Answer::Accept(under.clone()));
            }
            accepted.is_some()
        };
        let hover = accepted.then_some(key);
        if self.drop_hover != hover {
            self.drop_hover = hover;
            cx.notify();
        }
    }

    /// The files dragged are over row `ix`, or aren't: when they rest there for [`SPRING_DELAY`], its closed folder opens
    /// in the tree, so that they can go further in. Also where it doesn't take them, as they are in it already.
    fn hold_over(&mut self, ix: usize, is_here: bool, cx: &mut Context<Self>) {
        let settled = if is_here {
            self.is_held_over(ix)
        } else {
            self.held_over.as_ref().is_none_or(|(held, ..)| *held != ix)
        };
        if settled {
            return;
        }
        let row = self
            .rows
            .get(ix)
            .filter(|row| is_here && !row.is_open() && !row.is_leaf());
        let folder = row.and_then(Row::tree_path).cloned();
        if folder.is_some() || self.held_over.is_some() {
            cx.notify();
        }
        self.held_over = folder.map(|folder| {
            let opens = folder.clone();
            let opening = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SPRING_DELAY).await;
                this.update(cx, |this, cx| {
                    let is_under = this.is_held_over(ix);
                    this.held_over = None;
                    // The drag may have ended elsewhere while it waited.
                    if is_under && cx.has_active_drag() {
                        this.toggle_folder(&opens, Some(true), cx);
                    }
                    cx.notify();
                })
                .ok();
            });
            (ix, folder, opening)
        });
    }

    /// Whether row `ix` is the closed folder that files are held over. Folders that are read meanwhile put rows in above
    /// it, and then another one is in its place.
    pub(super) fn is_held_over(&self, ix: usize) -> bool {
        let row = self.rows.get(ix).and_then(Row::tree_path);
        self.held_over
            .as_ref()
            .is_some_and(|(held, folder, _)| *held == ix && row == Some(folder))
    }

    /// Whether there is something among the `files` being dragged that can be pinned: what is on a disk, unless they are
    /// too many. What each is is found out once a drag, off the UI thread, and until then there is none.
    fn has_pins(&mut self, files: &[PathBuf], cx: &mut Context<Self>) -> bool {
        if files.len() > pins::MOST_AT_ONCE {
            return false;
        }
        if let Some((of, pins)) = &self.dragged_pins
            && of == files
        {
            return !pins.is_empty();
        }
        let files = files.to_vec();
        self.dragged_pins = Some((files.clone(), Vec::new()));
        let looking = cx.background_spawn(async move {
            let there = |path: &PathBuf| {
                let kind = if path.metadata().ok()?.is_dir() {
                    PinKind::Folder
                } else {
                    PinKind::File
                };
                Some((Location::from_path(path), kind))
            };
            let pins = files.iter().filter_map(there).collect();
            (files, pins)
        });
        cx.spawn(async move |this, cx| {
            let found: (Vec<PathBuf>, Vec<(Location, PinKind)>) = looking.await;
            this.update(cx, |this, _| {
                if this.dragged_pins.as_ref().is_some_and(|(of, _)| *of == found.0) {
                    this.dragged_pins = Some(found);
                }
            })
            .ok();
        })
        .detach();
        false
    }

    /// Pins the `files` that were dropped in `section`, or puts them there: the ones that aren't there yet.
    fn pin_dropped(&mut self, files: &[PathBuf], section: SidebarSection, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, pins)) = self.dragged_pins.take().filter(|(of, _)| of == files) else {
            return;
        };
        for (place, kind) in pins {
            // A share dropped on Pinned is in Network.
            let there = match section {
                SidebarSection::QuickAccess => section,
                _ => SidebarSection::home_of_pin(&place),
            };
            if pins::section_of(&place, cx) != Some(there) {
                pins::put_in(&place, kind, there, None, window, cx);
            }
        }
    }

    /// Files dropped where row `ix` is: copied, moved or linked into the folder by the explorer (the Recycle Bin recycles
    /// them, a section's title pins them, a label or a tag marks them, and a pinned program opens them). They go to the row
    /// they were `Over`.
    pub(super) fn drop_on(&mut self, ix: usize, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_hover = None;
        self.held_over = None;
        cx.notify();
        let at = window.mouse_position();
        self.over.moved_to(at, cx);
        let over = std::mem::take(&mut self.over);
        let Some(ix) = (0..self.rows.len()).find(|&row| over.is_on(&self.rows[row].key(), at, row == ix)) else {
            return;
        };
        if let Some(file) = self.rows.get(ix).and_then(Row::opener) {
            let program = file.location.clone();
            self.open_dropped(&program, files.paths(), window, cx);
            return;
        }
        let Some(target) = self.rows.get(ix).and_then(drop::target_of) else {
            return;
        };
        let paths = files.paths().to_vec();
        if paths.is_empty() {
            return;
        }
        match target {
            drop::Target::Pins(section) => self.pin_dropped(&paths, section, window, cx),
            drop::Target::Mark(mark) => dragged_mark::give_files(&mark, &paths, window, cx),
            drop::Target::Folder(dest) => {
                let Some(action) = drops::action(&paths, &dest, cx) else {
                    return;
                };
                self.explorer
                    .update(cx, |_, cx| Explorer::drop_files(paths, &dest, action, cx).detach());
            }
            drop::Target::Bin => self.explorer.update(cx, |_, cx| {
                Explorer::drop_files(paths, Path::new(RECYCLE_BIN), DropAction::Move, cx).detach();
            }),
        }
    }
}
