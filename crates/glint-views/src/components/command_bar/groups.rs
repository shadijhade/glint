//! The bar's groups of buttons, and the menu and the drawer that open from it.

use super::facts::MOST;
use super::menus::{self, Pick, keyed, keyed_with, keys_of};
use super::{
    CommandBar, CommandBarEvent, Width, Word, anchor_probe, arrow, divider, fade, menu_word, paste, tool, width_probe,
    word,
};
use crate::components::basket_drawer::BasketDrawer;
use crate::components::menus::MenuEvent;
use crate::components::viz;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{actions, i18n, t};
use glint_model::format::plural;
use glint_model::store::ViewMode;
use gpui_kit::{Anchor, Stateful, anchored, deferred};

impl CommandBar {
    /// The open menu, outside the island: it must not be cut at its edge.
    pub(super) fn menu_popup(&self) -> Option<impl IntoElement + use<>> {
        self.menu.as_ref().map(|(_, open)| open.layer())
    }

    /// The basket's drawer, when open: it opens upward from its pill, at the pill's start edge.
    pub(super) fn drawer_popup(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        self.drawer.read(cx).is_open().then(|| {
            let rtl = i18n::is_rtl();
            let at = match self.anchors.borrow().get("basket").copied() {
                Some(bounds) => point(if rtl { bounds.right() } else { bounds.left() }, bounds.top() - px(6.)),
                None => point(px(8.), window.viewport_size().height - px(56.)),
            };
            deferred(
                anchored()
                    .position(at)
                    .anchor(if rtl { Anchor::BottomRight } else { Anchor::BottomLeft })
                    .snap_to_window_with_margin(px(4.))
                    .child(self.drawer.clone()),
            )
            .with_priority(base::POPUP_PRIORITY)
        })
    }

    /// A button that opens a menu, with the probe that tells the menu where it is.
    fn anchored(&self, name: &'static str, button: impl IntoElement) -> Div {
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(anchor_probe(&self.anchors, name))
    }

    /// The start group in the Recycle Bin: Restore, Delete for good and Empty.
    fn bin_group(
        &self,
        group: Stateful<Div>,
        fold: usize,
        labels: bool,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let f = &self.facts;
        // Long tooltips are made before the chain, as rustfmt leaves a chain unformatted when a string in it is too
        // long for the line.
        let restore_tip = t!("Restore: the selection back into the folder each was deleted from");
        let empty_tip =
            t!("Empty the Recycle Bin: everything in it, on every drive, deleted for good (Windows asks first)");
        group
            .child(
                word(
                    cx,
                    t,
                    Word {
                        id: "restore",
                        icon: IconName::RotateCcw,
                        label: t!("Restore"),
                        shown: labels,
                        tip: restore_tip,
                        pressed: None,
                    },
                )
                .disabled(f.selected == 0)
                .on_click(cx.listener(|this, _, _, cx| this.restore(cx))),
            )
            .child(
                tool(
                    cx,
                    t,
                    "delete-for-good",
                    IconName::Trash,
                    keyed("Delete for good ({0})", &[&actions::Delete]),
                    None,
                )
                .disabled(f.selected == 0)
                .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Delete), window, cx))),
            )
            .child(divider(t))
            .child(
                word(
                    cx,
                    t,
                    Word {
                        id: "empty-bin",
                        icon: IconName::Trash,
                        label: t!("Empty the Recycle Bin"),
                        shown: labels,
                        tip: empty_tip,
                        pressed: None,
                    },
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(CommandBarEvent::Menu(MenuEvent::EmptyRecycleBin)))),
            )
            .child(width_probe(&self.measured, Width::Left, fold, 0, cx.entity_id()))
    }

    /// New folder and the New menu, where something can be made.
    fn new_buttons(&self, labels: bool, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        // New: only where something can be made (not This PC, not a search's results); a read-only place keeps
        // it greyed, and the island's note says why.
        let mut new = Vec::new();
        if f.can_make() {
            new.push(
                word(
                    cx,
                    t,
                    Word {
                        id: "new-folder",
                        icon: IconName::FolderPlus,
                        label: t!("New folder"),
                        shown: labels,
                        tip: keyed("New folder ({0})", &[&actions::NewFolder]),
                        pressed: None,
                    },
                )
                .disabled(f.access.read_only)
                .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::NewFolder), window, cx)))
                .into_any_element(),
            );
            new.push(
                self.anchored(
                    "new",
                    arrow(
                        cx,
                        t,
                        "new-menu",
                        t!(
                            "New: a folder, a text document, or a kind of file your apps make (a Word document, a zip…)"
                        ),
                    )
                    .disabled(f.access.read_only)
                    // Tucked against New folder.
                    .ms(-1.)
                    .on_click(cx.listener(|this, _, window, cx| this.show_new(window, cx))),
                )
                .into_any_element(),
            );
        }
        new
    }

    /// The tools menu; where the tools would be, why the rest is greyed out, and Extract all for an archive.
    fn tools_buttons(&self, labels: bool, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let mut tools = Vec::new();
        // In an archive, or a folder Windows keeps closed, where the tools would be (they're for folders on disk
        // you may read): why the rest is greyed out.
        if f.access.read_only {
            tools.push(self.read_only_note(labels, t, cx).into_any_element());
            if let Some(archive) = f.whole_archive.clone() {
                tools.push(
                    word(
                        cx,
                        t,
                        Word {
                            id: "extract-all",
                            icon: IconName::ArchiveRestore,
                            label: t!("Extract all"),
                            shown: labels,
                            tip: t!("Extract all: everything into a folder next to the archive"),
                            pressed: None,
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let archive = archive.clone();
                        this.explorer.update(cx, |e, cx| e.extract_here(&archive, cx).detach());
                    }))
                    .into_any_element(),
                );
            }
        } else {
            tools.push(
                self.anchored(
                    "tools",
                    menu_word(
                        cx,
                        t,
                        "tools",
                        IconName::Wrench,
                        t!("Tools"),
                        labels,
                        t!("Tools: File X-Ray, recent changes"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.show_tools(window, cx))),
                )
                .into_any_element(),
            );
        }
        tools
    }

    /// The group at the start edge: New, the edits, the tools. Each cluster is there only when something in it
    /// can act here; the dividers go between the clusters that are.
    pub(super) fn left_group(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = &self.facts;
        let labels = fold < 1;
        let group = row_start()
            .id("command-bar-start")
            .relative()
            .flex_none()
            .gap(space(0.5));
        if f.access.bin {
            return self.bin_group(group, fold, labels, t, cx);
        }
        let mut clusters: Vec<Vec<AnyElement>> = Vec::new();
        let new = self.new_buttons(labels, t, cx);
        clusters.push(new);
        if fold < MOST {
            clusters.push(self.edit_buttons(fold, t, cx));
        } else if !menus::edits_menu(f, self.copied.path.is_some()).is_empty() {
            clusters.push(vec![
                self.anchored(
                    "edits",
                    tool(
                        cx,
                        t,
                        "edits",
                        IconName::Ellipsis,
                        t!("Cut, copy, paste, rename, delete"),
                        None,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.show_edits(window, cx))),
                )
                .into_any_element(),
            ]);
        }
        let tools = self.tools_buttons(labels, t, cx);
        clusters.push(tools);
        let mut group = group;
        let mut first = true;
        for cluster in clusters.into_iter().filter(|cluster| !cluster.is_empty()) {
            if !first {
                group = group.child(divider(t));
            }
            first = false;
            group = group.children(cluster);
        }
        group.child(width_probe(&self.measured, Width::Left, fold, 0, cx.entity_id()))
    }

    /// Cut and Copy.
    fn cut_copy_buttons(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        vec![
            tool(
                cx,
                t,
                "cut",
                IconName::Scissors,
                keyed("Cut ({0})", &[&actions::Cut]),
                None,
            )
            .disabled(f.access.read_only)
            .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Cut), window, cx)))
            .into_any_element(),
            tool(
                cx,
                t,
                "copy",
                IconName::Copy,
                if f.access.read_only && !f.access.closed {
                    keyed("Copy ({0}): extracted, to paste anywhere", &[&actions::Copy])
                } else {
                    keyed("Copy ({0})", &[&actions::Copy])
                },
                None,
            )
            .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Copy), window, cx)))
            .into_any_element(),
        ]
    }

    /// The other pane's two, Copy and Move: only where the other pane can take them.
    fn other_pane_buttons(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let mut parts = Vec::new();
        if f.panes.dual && f.panes.other {
            parts.push(
                tool(
                    cx,
                    t,
                    "copy-other",
                    IconName::CopyPlus,
                    t!("Copy to the other pane"),
                    None,
                )
                .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::CopyToOther, window, cx)))
                .into_any_element(),
            );
            parts.push(
                tool(
                    cx,
                    t,
                    "move-other",
                    IconName::FolderOutput,
                    t!("Move to the other pane"),
                    None,
                )
                .disabled(f.access.read_only)
                .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::MoveToOther, window, cx)))
                .into_any_element(),
            );
        }
        parts
    }

    /// Rename and Delete.
    fn rename_delete_buttons(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let rename = tool(cx, t, "rename", IconName::PenLine, rename_tip(f.selected), None)
            .disabled(f.access.read_only)
            .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Rename), window, cx)))
            .into_any_element();
        let delete = tool(
            cx,
            t,
            "delete",
            IconName::Trash,
            keyed(
                "Delete ({0}) · {1} deletes permanently",
                &[&actions::Delete, &actions::DeletePermanently],
            ),
            None,
        )
        .disabled(f.access.read_only)
        .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Delete), window, cx)))
        .into_any_element();
        vec![rename, delete]
    }

    /// Cut, Copy, Paste, the other pane's two, Compare, Rename and Delete. What acts on a selection is there
    /// while there is one: with nothing selected the island holds Paste alone of these (and not even that where
    /// nothing can be pasted), so nothing greyed out stands between New and the tools. What arrives with a
    /// selection fades in. The copied path's button and the basket's pill follow Paste, each while there is one.
    fn edit_buttons(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let paste = f.can_make().then(|| self.paste_button(fold, t, cx));
        let copied = self.copied_button(t, cx);
        let basket = self.basket_button(fold, t, cx);
        if f.selected == 0 {
            return paste.into_iter().chain(copied).chain(basket).collect();
        }
        let mut parts = self.cut_copy_buttons(t, cx);
        parts.extend(paste);
        parts.extend(copied);
        parts.extend(basket);
        parts.extend(self.other_pane_buttons(t, cx));
        // Compare: only while there is a pair to compare.
        if let Some(pair) = f.pair.clone() {
            let tip = keyed_with(
                "Compare “{a}” and “{b}” ({0})",
                &[&actions::CompareFiles],
                &[("a", pair.left_name.as_str()), ("b", pair.right_name.as_str())],
            );
            parts.push(
                tool(cx, t, "compare", IconName::GitCompareArrows, tip, None)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(CommandBarEvent::Menu(MenuEvent::Compare {
                            left: pair.left.clone(),
                            right: pair.right.clone(),
                        }));
                    }))
                    .into_any_element(),
            );
        }
        parts.extend(self.rename_delete_buttons(t, cx));
        let cluster = vec![fade(
            "selection-in",
            0,
            row_start().flex_none().gap(space(0.5)).children(parts),
            cx,
        )];
        cluster
    }

    /// The basket's pill, while it holds anything: "Basket 3", which opens what can be done with it. With nothing in
    /// the basket there is no pill, and nothing of the basket is drawn, timed or watched.
    fn basket_button(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.basket == 0 {
            return None;
        }
        let count = glint_model::format::format_count(self.basket);
        // How big it is, once every item has been looked at.
        let words = match self.drawer.read(cx).size_words() {
            Some(size) => t!("Basket {n} · {size}", n = count, size = size),
            None => t!("Basket {n}", n = count),
        };
        let tip = keyed_with(
            "Basket: {n} gathered from any folder: open its drawer ({0}), or right-click for its menu",
            &[&actions::ToggleBasket],
            &[("n", &plural(self.basket, "item"))],
        );
        let open = self.drawer.read(cx).is_open();
        Some(fade(
            "basket-in",
            0,
            self.anchored(
                "basket",
                menu_word(cx, t, "basket", IconName::Package, words, fold < 4, tip)
                    .toggled(open)
                    .on_click(cx.listener(|this, _, window, cx| {
                        // The press that closed the drawer is this click's own: it does not open it again.
                        if this.drawer.update(cx, BasketDrawer::take_just_dismissed) {
                            return;
                        }
                        this.toggle_basket(window, cx);
                    })),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.show_basket(window, cx)),
            ),
            cx,
        ))
    }

    /// Paste. While files are on the clipboard and Paste can be used it says what it would paste ("Paste 3 files")
    /// and a ring of the glint's light turns once round it; its accessible name stays what it always was, because
    /// the end-to-end checks press it by that name.
    fn paste_button(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.facts;
        let off = !f.folder.in_folder || f.shows.find || f.access.read_only;
        let name = keyed("Paste ({0})", &[&actions::Paste]);
        let on_click = cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Paste), window, cx));
        match paste::paste_words(&self.clip) {
            Some(words) if !off && fold < 5 => {
                let keys = keys_of(&actions::Paste).unwrap_or_default();
                let button = word(
                    cx,
                    t,
                    Word {
                        id: "paste",
                        icon: IconName::ClipboardPaste,
                        label: words,
                        shown: true,
                        tip: paste::paste_tip(&self.clip, &keys),
                        pressed: None,
                    },
                )
                .accessibility_label(name)
                .on_click(on_click);
                div()
                    .relative()
                    .flex_none()
                    .child(button)
                    .child(viz::glint_ring(
                        "command-bar-paste",
                        self.clip_turn,
                        theme::size::RADIUS,
                        cx,
                    ))
                    .into_any_element()
            }
            _ => tool(cx, t, "paste", IconName::ClipboardPaste, name, None)
                .disabled(off)
                .on_click(on_click)
                .into_any_element(),
        }
    }

    /// Goes to the copied path; there only while it leads out of the folder on screen. A press reads the clipboard
    /// again, as Paste's does: what another app copied a moment ago may not have been seen yet. The Recycle Bin has no
    /// such button: one that comes while a press is on its way could put Delete for good under the pointer.
    fn copied_button(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tip = keyed_with(
            "Go to copied path ({0}): {path}",
            &[&actions::GoToCopied],
            &[("path", self.copied.path.as_deref()?)],
        );
        let button = tool(cx, t, "go-to-copied", IconName::FolderInput, tip, None)
            .accessibility_label(t!("Go to copied path"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.copied.pressed = true;
                this.pick(&Pick::GoToCopied, window, cx);
            }));
        Some(fade("copied-in", 0, div().flex_none().child(button), cx))
    }

    /// "Read-only archive" or "No access": why the rest is greyed out.
    fn read_only_note(&self, labels: bool, t: &Tokens, _cx: &mut Context<Self>) -> impl IntoElement {
        let closed = self.facts.access.closed;
        let (icon_name, words, tip) = if closed {
            (
                IconName::FolderLock,
                t!("No access"),
                t!(
                    "Windows keeps this folder closed to your account: nothing in it can be opened or changed here. Get access from the folder itself, or its right-click menu."
                ),
            )
        } else {
            (
                IconName::PencilOff,
                t!("Read-only archive"),
                t!(
                    "Glint opens archives read-only. Copy (Ctrl+C), copy to the other pane or drag items to get them out; to change what's in the archive, copy it out first."
                ),
            )
        };
        let name = words.clone();
        let description = tip.clone();
        row()
            .id("read-only-note")
            .test_support()
            .role(Role::Group)
            .aria_label(name)
            .aria_description(description)
            .flex_none()
            .h(space(7.))
            .gap(space(1.))
            .px(space(2.))
            .rounded(theme::size::RADIUS)
            .bg(t.warning.opacity(0.1))
            .text_color(t.warning)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .child(icon(icon_name).small())
            .when(labels, |note| note.child(div().whitespace_nowrap().child(words)))
    }

    /// List, grid and columns, with the arrow for the grid's tile sizes.
    fn view_switch(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let f = &self.facts;
        // While the tab shows its disk usage map, neither is pressed and each goes back to the files.
        let mapped = f.shows.mapped && !f.shows.find;
        let size_name = glint_model::grid::TILE_SIZES
            .iter()
            .find(|spec| spec.size == f.tile_size)
            .map_or("Medium", |spec| spec.label);
        let sizes = t!(
            "Tile size: {size} (Ctrl+wheel, Ctrl+= and Ctrl+- in the grid)",
            size = glint_model::i18n::translate(i18n::language(), size_name)
        );
        let views = [
            (
                ViewMode::List,
                "view-list",
                IconName::List,
                keyed("List ({0})", &[&actions::ListView]),
            ),
            (
                ViewMode::Grid,
                "view-grid",
                IconName::LayoutGrid,
                keyed("Grid, with thumbnails ({0})", &[&actions::GridView]),
            ),
            (
                ViewMode::Columns,
                "view-columns",
                IconName::Columns3,
                keyed(
                    "Columns: the folder above, this one, and what's in the focused one ({0})",
                    &[&actions::ColumnsView],
                ),
            ),
        ];
        row()
            .id("command-bar-views")
            .test_support()
            .role(Role::Group)
            .aria_label(t!("View"))
            .flex_none()
            .p(space(0.5))
            .rounded(theme::size::RADIUS)
            .bg(t.foreground.opacity(0.05))
            .children(views.into_iter().map(|(view, id, glyph, name)| {
                let chosen = !mapped && f.view == view;
                tool(cx, t, id, glyph, name, Some(chosen))
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_view(view, cx)))
            }))
            // The tile sizes are the grid's: the arrow is there while the grid is the view.
            .children((f.view == ViewMode::Grid && !mapped).then(|| {
                self.anchored(
                    "sizes",
                    arrow(cx, t, "tile-sizes", sizes)
                        .on_click(cx.listener(|this, _, window, cx| this.show_sizes(window, cx))),
                )
            }))
    }

    /// The disk usage map and folder sizes, where they apply and the bar has the room.
    fn disk_buttons(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let labels = fold < 1;
        let mut group = Vec::new();
        if fold < 4 && f.can_map() {
            // Made before the button, as rustfmt leaves an expression unformatted when a string in it is too long for
            // the line.
            let tip = if f.shows.mapped {
                t!("Back to the file list")
            } else {
                t!(
                    "Disk usage: a map of what fills this folder, from the instant search index when it has it, otherwise measured with pdu"
                )
            };
            let map = word(
                cx,
                t,
                Word {
                    id: "disk-usage",
                    icon: IconName::LayoutDashboard,
                    label: t!("Disk usage"),
                    shown: labels,
                    tip,
                    pressed: Some(f.shows.mapped),
                },
            )
            .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::DiskUsage), window, cx)));
            group.push(fade("map-in", 0, div().flex_none().child(map), cx).into_any_element());
        }
        if fold < 4 && f.can_size(self.sizing) {
            let (icon, label, tip) = if self.sizing {
                (IconName::LoaderCircle, t!("Stop"), t!("Stop calculating"))
            } else {
                (
                    IconName::HardDrive,
                    t!("Folder sizes"),
                    t!(
                        "Size every folder here: from the instant search index when it has them, otherwise measured with pdu"
                    ),
                )
            };
            let sizes = word(
                cx,
                t,
                Word {
                    id: "folder-sizes",
                    icon,
                    label,
                    shown: fold < 2,
                    tip,
                    pressed: None,
                },
            )
            .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::FolderSizes, window, cx)));
            group.push(fade("sizes-in", 0, div().flex_none().child(sizes), cx).into_any_element());
        }
        group
    }

    /// Hidden items, the flat view, the preview pane, dual pane and compare panes, as toggles.
    fn toggle_buttons(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let mut toggles = vec![
            tool(
                cx,
                t,
                "hidden",
                if f.show_hidden { IconName::Eye } else { IconName::EyeOff },
                keyed("Show hidden items ({0})", &[&actions::ToggleHidden]),
                Some(f.show_hidden),
            )
            .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::Hidden, window, cx)))
            .into_any_element(),
        ];
        if f.shows.flat || f.folder.can_flat {
            toggles.push(
                fade(
                    "flat-in",
                    0,
                    div().flex_none().child(
                        tool(
                            cx,
                            t,
                            "flat",
                            IconName::Layers,
                            keyed(
                                "Flat view: every file in this folder and its subfolders as one list ({0})",
                                &[&actions::FlatView],
                            ),
                            Some(f.shows.flat),
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::Flat, window, cx))),
                    ),
                    cx,
                )
                .into_any_element(),
            );
        }
        toggles.push(
            tool(
                cx,
                t,
                "preview",
                IconName::PanelRight,
                keyed("Preview pane ({0})", &[&actions::TogglePreview]),
                Some(f.show_preview),
            )
            .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::Preview, window, cx)))
            .into_any_element(),
        );
        toggles.push(
            tool(
                cx,
                t,
                "dual",
                IconName::Columns2,
                keyed("Dual pane: two folders side by side ({0})", &[&actions::DualPane]),
                Some(f.panes.dual),
            )
            .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::Dual, window, cx)))
            .into_any_element(),
        );
        toggles.push(
            tool(
                cx,
                t,
                "compare-panes",
                IconName::GitCompareArrows,
                keyed(
                    "Compare panes: highlight differences between both panes ({0})",
                    &[&actions::ComparePanes],
                ),
                Some(f.panes.compare),
            )
            .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::ComparePanes, window, cx)))
            .into_any_element(),
        );
        toggles
    }

    /// The View menu button, which holds the toggles when the bar has no room for them.
    fn view_menu(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = if fold >= 5 {
            t!("View: list or grid, hidden items, preview pane, dual pane, compare panes")
        } else {
            t!("View: hidden items, preview pane, dual pane, compare panes")
        };
        self.anchored(
            "view",
            menu_word(
                cx,
                t,
                "view-menu",
                IconName::SlidersHorizontal,
                name.clone(),
                false,
                name,
            )
            .on_click(cx.listener(|this, _, window, cx| this.show_view(window, cx))),
        )
    }

    /// The group at the end edge: the views, the map, sizes and text search, the palette and the toggles.
    pub(super) fn right_group(&self, fold: usize, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = &self.facts;
        let mut group = row_start().id("command-bar-end").relative().flex_none().gap(space(0.5));
        if fold < 5 && f.can_view() {
            group = group.child(self.view_switch(t, cx));
        }
        group = group.children(self.disk_buttons(fold, t, cx));
        if fold < 5 {
            group = group
                .child(
                    tool(
                        cx,
                        t,
                        "palette",
                        IconName::Command,
                        keyed("Command palette ({0})", &[&actions::CommandPalette]),
                        None,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::CommandPalette), window, cx)),
                    ),
                )
                .child(divider(t));
        }
        if fold < 3 {
            group = group.children(self.toggle_buttons(t, cx));
        } else {
            group = group.child(self.view_menu(fold, t, cx));
        }
        group.child(width_probe(&self.measured, Width::Right, fold, 0, cx.entity_id()))
    }
}

/// The Rename button's tooltip for `selected` items: how many it renames, or, for one, that Ctrl+Shift+R renames many.
pub(super) fn rename_tip(selected: usize) -> SharedString {
    if selected > 1 {
        keyed_with(
            "Rename {items} ({0})",
            &[&actions::Rename],
            &[("items", &plural(selected, "item"))],
        )
    } else {
        keyed(
            "Rename ({0}) · {1} renames many",
            &[&actions::Rename, &actions::BatchRename],
        )
    }
}
