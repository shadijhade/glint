//! What the sidebar does for a row: activate it, its menus, ejecting a drive, and files dropped on it.

use super::rows::{Line, Row, label_search, tag_search};
use super::tag_dialogs::{open_rename_tag, open_take_off_tag};
use super::{Sidebar, SidebarEvent, SidebarRequest, drop, hidden, row_name};
use crate::components::menus::Entry;
use crate::components::tab_strip::menu as tab_menu;
use crate::explorer::{DropAction, Explorer, NavOptions};
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::platform::dragdrop::Answer;
use crate::{core_bridge, drops, state, t};
use glint_model::paths::RECYCLE_BIN;
use glint_model::sidebar::SidebarPart;
use glint_model::store::SavedSearch;
use std::path::Path;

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

impl TagAction {
    /// The tag the row is for.
    fn tag(&self) -> &str {
        match self {
            TagAction::Rename(tag) | TagAction::TakeOff(tag) => tag,
        }
    }
}

impl Sidebar {
    /// What a click, Enter or Space on a row does.
    pub(super) fn activate(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix).cloned() else {
            return;
        };
        match row {
            Row::Place(_) | Row::Folder(_) | Row::Heading { link: Some(_), .. } => {
                if let Some(target) = row.target().cloned() {
                    self.explorer
                        .update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx));
                }
            }
            Row::Search(s) => cx.emit(SidebarEvent::RunSavedSearch(SavedSearch {
                query: s.query,
                folder: s.folder,
            })),
            Row::Label(label) => cx.emit(SidebarEvent::RunSavedSearch(label_search(&label.name))),
            Row::Tag(tag) => cx.emit(SidebarEvent::RunSavedSearch(tag_search(&tag.name))),
            Row::AddConnection => cx.emit(SidebarEvent::AddConnection),
            // A title that opens nothing folds its section, where it folds.
            Row::Heading {
                title, folded: Some(_), ..
            } => Self::toggle_fold(title, cx),
            Row::Heading { .. } | Row::Note { .. } => {}
        }
    }

    /// A click: the keyboard moves there, and the row does its thing.
    pub(super) fn click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = Some(ix);
        window.focus(&self.focus, cx);
        self.activate(ix, cx);
        cx.notify();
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
                    me.update(cx, |this, cx| this.click(ix, window, cx)).ok();
                },
            )
        })
    }

    /// Middle-click on a folder: a new tab for it, as in a browser.
    pub(super) fn open_in_new_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(target) = self
            .rows
            .get(ix)
            .filter(|r| matches!(r, Row::Place(_) | Row::Folder(_)))
            .and_then(Row::target)
            .cloned()
        {
            self.explorer.update(cx, |e, cx| e.open_in_new_tab(target, cx));
        }
    }

    /// Takes a saved search out of the sidebar. `window` says so when that wasn't done.
    pub(super) fn remove_search(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Row::Search(s)) = self.rows.get(ix) {
            let search = SavedSearch {
                query: s.query.clone(),
                folder: s.folder.clone(),
            };
            kept::make(Change::RemoveSavedSearch, window, cx, |app| {
                app.toggle_saved_search(search);
            });
        }
    }

    /// Ejects a drive (a USB drive made safe to remove, a disc) through the explorer, says how it went, and reads
    /// the drives again.
    pub(super) fn eject(&mut self, path: &str, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let ejecting = self.explorer.update(cx, |e, cx| e.eject(path, cx));
        cx.spawn_in(window, async move |this, cx| {
            let result = ejecting.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    window.push_notification(Notification::success(t!("Safely ejected {name}", name = name)), cx);
                    this.explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
                }
                Err(reason) => window.push_notification(
                    Notification::error(reason.to_string()).title(t!("Couldn't eject {name}", name = name)),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    /// Opens row `ix`'s menu at `position`: a tag's and a section title's are the sidebar's own, and for a place or a
    /// tree folder the shared folder menu is asked for.
    fn open_menu(&mut self, ix: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match self.rows.get(ix) {
            Some(Row::Tag(tag)) => {
                let name = tag.name.clone();
                self.open_tag_menu(name, position, window, cx);
            }
            Some(Row::Heading { .. }) => self.open_title_menu(position, window, cx),
            Some(row @ (Row::Place(_) | Row::Folder(_))) => {
                if let Some(path) = row.target().cloned() {
                    let part = row.part();
                    cx.emit(SidebarRequest::ContextMenu { path, part, position });
                }
            }
            _ => {}
        }
    }

    /// Opens the menu of a section's title at `at`: what the sidebar shows, each part checked while it is there. A
    /// choice hides the part, or shows it again.
    fn open_title_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (nodes, label) = (hidden::menu_rows(cx), t!("Shown in the sidebar"));
        self.workspace_menu = None;
        self.row_menu = tab_menu::Popup::show(nodes, label, at, window, cx, |this, chose, window, cx| {
            this.row_menu = None;
            window.focus(&this.focus, cx);
            let part: Option<SidebarPart> = chose;
            if let Some(part) = part {
                let hide = !part.is_hidden(&state::settings(cx).sidebar_hidden);
                hidden::set(part, hide, cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Opens the menu of the tag `name` at `at`: *Rename everywhere…* and *Take off every file…*.
    fn open_tag_menu(&mut self, name: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = vec![
            Entry::pick(t!("Rename everywhere…"), IconName::Tag, TagAction::Rename(name.clone())).node(),
            Entry::pick(t!("Take off every file…"), IconName::Eraser, TagAction::TakeOff(name)).node(),
        ];
        self.workspace_menu = None;
        self.row_menu = tab_menu::Popup::show(nodes, t!("Tag"), at, window, cx, |this, chose, window, cx| {
            this.row_menu = None;
            // The keyboard comes back to the row it was on.
            window.focus(&this.focus, cx);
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
        let (rename_view, take_off_view) = match action {
            TagAction::Rename(tag) => (Some(open_rename_tag(tag, window, cx).downgrade()), None),
            TagAction::TakeOff(tag) => (None, Some(open_take_off_tag(tag, window, cx).downgrade())),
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
                window.close_dialog(cx);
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
    pub(super) fn drag_over(&mut self, ix: usize, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else {
            return;
        };
        let key = row.key();
        if !event.bounds.contains(&event.event.position) {
            if self.drop_hover.as_deref() == Some(&key) {
                self.drop_hover = None;
                cx.notify();
            }
            return;
        }
        let name = row_name(row);
        let accepted = drop::under(row, &name, drops::dragged(event));
        let hover = accepted.is_some().then_some(key);
        if let Some(under) = accepted {
            drops::answer(cx, Answer::Accept(under));
        }
        if self.drop_hover != hover {
            self.drop_hover = hover;
            cx.notify();
        }
    }

    /// Files dropped on row `ix`: copied, moved or linked into the folder by the explorer (the Recycle Bin recycles
    /// them).
    pub(super) fn drop_on(&mut self, ix: usize, files: &ExternalPaths, cx: &mut Context<Self>) {
        self.drop_hover = None;
        cx.notify();
        let Some(target) = self.rows.get(ix).and_then(drop::target_of) else {
            return;
        };
        let paths = files.paths().to_vec();
        if paths.is_empty() {
            return;
        }
        let Some(action) = drops::action(cx) else {
            return;
        };
        match target {
            drop::Target::Folder(dest) => self.explorer.update(cx, |_, cx| {
                Explorer::drop_files(paths, &dest, action, cx).detach();
            }),
            drop::Target::Bin => self.explorer.update(cx, |_, cx| {
                Explorer::drop_files(paths, Path::new(RECYCLE_BIN), DropAction::Move, cx).detach();
            }),
        }
    }
}
