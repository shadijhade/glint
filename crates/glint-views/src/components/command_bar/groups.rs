//! The bar's groups of buttons, and the menu and the drawer that open from it.

use super::facts::Fold;
use super::menus::{self, Pick};
use super::{
    CommandBar, CommandBarEvent, Width, Word, anchor_probe, arrow, divider, fade, menu_word, paste, tool, width_probe,
    word,
};
use crate::components::basket_drawer::BasketDrawer;
use crate::components::keyed::{keyed, keyed_with, keys_of};
use crate::components::menus::MenuEvent;
use crate::components::shown::choose_view;
use crate::components::viz;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{actions, i18n, notices, t};
use glint_model::format::plural;
use glint_model::paths::Keeper;
use glint_model::store::ViewMode;
use glint_model::style::BarPart;
use gpui_kit::{Stateful, anchored, deferred};

impl CommandBar {
    /// The open menu, outside the island: it must not be cut at its edge.
    pub(super) fn menu_popup(&self) -> Option<impl IntoElement + use<>> {
        self.menu.as_ref().map(|(_, open)| open.layer())
    }

    /// The basket's drawer, when open: it opens upward from its pill, at the pill's start edge.
    pub(super) fn drawer_popup(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        self.drawer.read(cx).is_open().then(|| {
            let (at, corner) = self.opens_at(self.anchors.borrow().get("basket").copied(), window);
            deferred(
                anchored()
                    .position(at)
                    .anchor(corner)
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
    fn bin_group(&self, group: Stateful<Div>, labels: bool, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = &self.facts;
        // Long tooltips are made before the chain, as rustfmt leaves a chain unformatted when a string in it is too
        // long for the line.
        let restore_tip = t!("Restore: the selection back into the folder each was deleted from");
        let empty_tip =
            t!("Empty the Recycle Bin: everything in it, on every drive, deleted for good (Glint asks first)");
        let delete_name = keyed("Delete for good ({0})", &[&actions::Delete]);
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
                word(
                    cx,
                    t,
                    Word {
                        id: "delete-for-good",
                        icon: IconName::Trash,
                        label: t!("Delete for good"),
                        shown: labels,
                        tip: delete_name.clone(),
                        pressed: None,
                    },
                )
                .accessibility_label(delete_name)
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
            .child(width_probe(&self.measured, Width::Left, cx.entity_id()))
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
        }
        // A phone takes an empty folder, and no file that an app makes.
        if f.can_make() && !f.on_device() {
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
    fn tools_buttons(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let labels = self.has_words(fold, Fold::Words);
        let mut tools = Vec::new();
        // In an archive, a folder Windows keeps closed, or a server's or a phone's list of folders, where the tools would be
        // (they're for folders on disk you may read): why the rest is greyed out.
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
                        self.has_words(fold, Fold::Pictures),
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
    pub(super) fn left_group(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> (Stateful<Div>, bool) {
        let f = &self.facts;
        let labels = self.has_words(fold, Fold::Words);
        let group = row_start()
            .id("command-bar-start")
            .relative()
            .flex_none()
            .gap(space(0.5));
        if f.access.bin {
            return (self.bin_group(group, labels, t, cx), true);
        }
        let hides = self.style.hides;
        let mut clusters: Vec<Vec<AnyElement>> = Vec::new();
        if !hides.has(BarPart::New) {
            clusters.push(self.new_buttons(labels, t, cx));
        }
        clusters.push(self.edit_buttons(fold, t, cx));
        // Why a place is read-only is said there too, so nothing hides that.
        if !hides.has(BarPart::Tools) || f.access.read_only {
            clusters.push(self.tools_buttons(fold, t, cx));
        }
        let mut group = group;
        let mut first = true;
        for cluster in clusters.into_iter().filter(|cluster| !cluster.is_empty()) {
            if !first {
                group = group.child(divider(t));
            }
            first = false;
            group = group.children(cluster);
        }
        (
            group.child(width_probe(&self.measured, Width::Left, cx.entity_id())),
            !first,
        )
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
                if f.access.read_only && !f.access.closed && f.keeper().is_none() {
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

    /// The "…" button, with what the bar folded out of the edits in its menu.
    fn more_button(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        if fold < Fold::More || menus::edits_menu(&self.facts, fold, self.copied.path.is_some()).is_empty() {
            return None;
        }
        let button = tool(cx, t, "edits", IconName::Ellipsis, menus::edits_name(fold), None)
            .on_click(cx.listener(|this, _, window, cx| this.show_edits(window, cx)));
        Some(self.anchored("edits", button).into_any_element())
    }

    /// The other pane's two, Copy and Move: only where the other pane can take them.
    fn other_pane_buttons(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let mut parts = Vec::new();
        if f.panes.other {
            parts.push(
                word(
                    cx,
                    t,
                    Word {
                        id: "copy-other",
                        icon: IconName::CopyPlus,
                        label: t!("Copy to the other pane"),
                        shown: self.is_worded(),
                        tip: t!("Copy to the other pane"),
                        pressed: None,
                    },
                )
                .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::CopyToOther, window, cx)))
                .into_any_element(),
            );
            parts.push(
                word(
                    cx,
                    t,
                    Word {
                        id: "move-other",
                        icon: IconName::FolderOutput,
                        label: t!("Move to the other pane"),
                        shown: self.is_worded(),
                        tip: t!("Move to the other pane"),
                        pressed: None,
                    },
                )
                .disabled(f.access.read_only)
                .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::MoveToOther, window, cx)))
                .into_any_element(),
            );
        }
        parts
    }

    /// Compare: only while there is a pair to compare.
    fn compare_button(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pair = self.facts.pair.clone()?;
        let tip = keyed_with(
            "Compare “{a}” and “{b}” ({0})",
            &[&actions::CompareFiles],
            &[("a", pair.left_name.as_str()), ("b", pair.right_name.as_str())],
        );
        let button = word(
            cx,
            t,
            Word {
                id: "compare",
                icon: IconName::GitCompareArrows,
                label: t!("Compare"),
                shown: self.is_worded(),
                tip: tip.clone(),
                pressed: None,
            },
        )
        .accessibility_label(tip)
        .on_click(cx.listener(move |_, _, _, cx| {
            cx.emit(CommandBarEvent::Menu(MenuEvent::Compare {
                left: pair.left.clone(),
                right: pair.right.clone(),
            }));
        }));
        Some(button.into_any_element())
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
    /// What has no picture everybody knows has its word, or is in the menu of the "…" at the end.
    fn edit_buttons(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let more = self.more_button(fold, t, cx);
        if fold >= Fold::Edits {
            return more.into_iter().collect();
        }
        let worded = fold < Fold::More;
        let pastes = f.can_make() && !self.style.hides.has(BarPart::Paste);
        let paste = pastes.then(|| self.paste_button(fold, t, cx));
        let copied = if worded { self.copied_button(t, cx) } else { None };
        let basket = self.basket_button(fold, t, cx);
        if f.selected == 0 {
            return paste.into_iter().chain(copied).chain(basket).chain(more).collect();
        }
        let mut parts = self.cut_copy_buttons(t, cx);
        parts.extend(paste);
        parts.extend(copied);
        parts.extend(basket);
        if worded {
            parts.extend(self.other_pane_buttons(t, cx));
            parts.extend(self.compare_button(t, cx));
        }
        parts.extend(self.rename_delete_buttons(t, cx));
        parts.extend(more);
        let cluster = vec![fade(
            "selection-in",
            0,
            row_start().flex_none().gap(space(0.5)).children(parts),
        )];
        cluster
    }

    /// The basket's pill, while it holds anything: "Basket 3", which opens what can be done with it. With nothing in
    /// the basket there is no pill, and nothing of the basket is drawn, timed or watched.
    pub(super) fn basket_button(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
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
                menu_word(
                    cx,
                    t,
                    "basket",
                    IconName::Package,
                    words,
                    self.has_words(fold, Fold::Pictures),
                    tip,
                )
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
                cx.listener(|this, _, window, cx| {
                    // Not the toolbar's own menu too.
                    cx.stop_propagation();
                    this.show_basket(window, cx);
                }),
            ),
        ))
    }

    /// Paste. While files are on the clipboard and Paste can be used it says what it would paste ("Paste 3 files")
    /// and a ring of the glint's light turns once round it. With nothing selected it stands among words, without the
    /// other edits to say what its picture means: it has its word then too. Its accessible name stays what it always
    /// was, because the end-to-end checks press it by that name.
    fn paste_button(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.facts;
        let off = !f.takes_files();
        let name = keyed("Paste ({0})", &[&actions::Paste]);
        let on_click = cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::Paste), window, cx));
        let files = paste::paste_words(&self.clip).filter(|_| !off && self.has_words(fold, Fold::Pictures));
        let ring = files.is_some().then(|| {
            viz::glint_ring(
                "command-bar-paste",
                self.clip_turn,
                theme::size::RADIUS_BAR_BUTTON.now(),
                cx,
            )
        });
        let alone = (f.selected == 0 && self.has_words(fold, Fold::Words)).then(|| t!("Paste"));
        let Some(label) = files.or(alone) else {
            return tool(cx, t, "paste", IconName::ClipboardPaste, name, None)
                .disabled(off)
                .on_click(on_click)
                .into_any_element();
        };
        let tip = if off {
            name.clone()
        } else {
            paste::paste_tip(&self.clip, &keys_of(&actions::Paste).unwrap_or_default())
        };
        let button = word(
            cx,
            t,
            Word {
                id: "paste",
                icon: IconName::ClipboardPaste,
                label,
                shown: true,
                tip,
                pressed: None,
            },
        )
        .accessibility_label(name)
        .disabled(off)
        .on_click(on_click);
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(ring)
            .into_any_element()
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
        let button = word(
            cx,
            t,
            Word {
                id: "go-to-copied",
                icon: IconName::FolderInput,
                label: t!("Go to copied path"),
                shown: self.is_worded(),
                tip,
                pressed: None,
            },
        )
        .on_click(cx.listener(|this, _, window, cx| {
            this.copied.pressed = true;
            this.pick(&Pick::GoToCopied, window, cx);
        }));
        Some(fade("copied-in", 0, div().flex_none().child(button)))
    }

    /// "Read-only archive", "Files can only be added here", "No access", "Shared by nas" or "Storages of Pixel 8": why the
    /// rest is greyed out.
    fn read_only_note(&self, labels: bool, t: &Tokens, _cx: &mut Context<Self>) -> impl IntoElement {
        let warning = (t.warning, t.warning.opacity(0.1));
        let (icon_name, words, tip, (ink, fill)) = if self.facts.access.closed {
            (
                IconName::FolderLock,
                t!("No access"),
                t!(
                    "Windows keeps this folder closed to your account: nothing in it can be opened or changed here. Get access from the folder itself, or its right-click menu."
                ),
                warning,
            )
        } else if let Some(keeper) = self.facts.keeper() {
            (
                match keeper {
                    Keeper::Server(_) => IconName::Server,
                    Keeper::Device(_) => IconName::Smartphone,
                },
                notices::list_of(keeper),
                notices::kept_by(keeper),
                // That a server looks after its own shares is no warning.
                (t.muted_foreground, t.muted),
            )
        } else if self.facts.access.adds_files {
            (
                IconName::PencilOff,
                notices::only_added(),
                keyed(
                    "Paste ({0}) or drop files to add them to the archive. To rename, change or delete what's in it, copy it out first.",
                    &[&actions::Paste],
                ),
                (t.muted_foreground, t.muted),
            )
        } else {
            (
                IconName::PencilOff,
                t!("Read-only archive"),
                keyed(
                    "Glint can't change this archive. Copy ({0}), copy to the other pane or drag items to get them out; to change what's in the archive, copy it out first.",
                    &[&actions::Copy],
                ),
                warning,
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
            .bg(fill)
            .text_color(ink)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .child(icon(icon_name).small())
            // A server can have a long name, and these words can be long in other languages.
            .when(labels, |note| {
                note.child(div().max_w(space(60.)).truncate().child(words))
            })
    }

    /// List, grid, photos and columns, with the arrow for the sizes of tiles. While the tab shows its map or Time Machine,
    /// none is pressed and each goes back to the files.
    fn view_switch(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let f = &self.facts;
        let size_name = glint_model::grid::TILE_SIZES
            .iter()
            .find(|spec| spec.size == f.tile_size)
            .map_or("Medium", |spec| spec.label);
        let sizes = keyed_with(
            "Tile size: {size} (Ctrl+wheel, {0} and {1})",
            &[&actions::GridLarger, &actions::GridSmaller],
            &[("size", glint_model::i18n::translate(i18n::language(), size_name))],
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
                ViewMode::Photos,
                "view-photos",
                IconName::LayoutTemplate,
                keyed(
                    "Photos: pictures and videos side by side, each in its own shape ({0})",
                    &[&actions::PhotosView],
                ),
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
                let chosen = f.view == Some(view);
                tool(cx, t, id, glyph, name, Some(chosen))
                    .small()
                    .on_click(move |_, _, cx| choose_view(view, cx))
            }))
            // The arrow for the sizes of tiles is there while there are tiles.
            .children((fold < Fold::Sizes && f.view.is_some_and(ViewMode::is_tiles)).then(|| {
                self.anchored(
                    "sizes",
                    arrow(cx, t, "tile-sizes", sizes)
                        .on_click(cx.listener(|this, _, window, cx| this.show_sizes(window, cx))),
                )
            }))
    }

    /// The disk usage map and folder sizes, where they apply.
    fn disk_buttons(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let mut group = Vec::new();
        if f.can_map() {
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
                    shown: self.is_worded(),
                    tip,
                    pressed: Some(f.shows.mapped),
                },
            )
            .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::DiskUsage), window, cx)));
            group.push(fade("map-in", 0, div().flex_none().child(map)).into_any_element());
        }
        if f.can_size(self.sizing) {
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
                    shown: self.is_worded(),
                    tip,
                    pressed: None,
                },
            )
            .on_click(cx.listener(|this, _, window, cx| this.pick(&Pick::FolderSizes, window, cx)));
            group.push(fade("sizes-in", 0, div().flex_none().child(sizes)).into_any_element());
        }
        group
    }

    /// The command palette, by its whole name.
    fn palette_button(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let name = keyed("Command palette ({0})", &[&actions::CommandPalette]);
        word(
            cx,
            t,
            Word {
                id: "palette",
                icon: IconName::Command,
                label: t!("Command palette"),
                shown: self.is_worded(),
                tip: name.clone(),
                pressed: None,
            },
        )
        .accessibility_label(name)
        .on_click(cx.listener(|this, _, window, cx| this.dispatch(Box::new(actions::CommandPalette), window, cx)))
        .into_any_element()
    }

    /// The window's switches that have a button of their own: hidden items, the flat view, the preview pane, dual pane
    /// and compare panes, then only the two panes.
    fn switches(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let f = &self.facts;
        let hidden = Switch {
            id: "hidden",
            icon: if f.show_hidden { IconName::Eye } else { IconName::EyeOff },
            label: t!("Hidden items"),
            name: keyed("Show hidden items ({0})", &[&actions::ToggleHidden]),
            on: f.show_hidden,
            pick: Pick::Hidden,
        };
        let flat = Switch {
            id: "flat",
            icon: IconName::Layers,
            label: t!("Flat view"),
            name: keyed(
                "Flat view: every file in this folder and its subfolders as one list ({0})",
                &[&actions::FlatView],
            ),
            on: f.shows.flat,
            pick: Pick::Flat,
        };
        let preview = Switch {
            id: "preview",
            icon: IconName::PanelRight,
            label: t!("Preview pane"),
            name: keyed("Preview pane ({0})", &[&actions::TogglePreview]),
            on: f.show_preview,
            pick: Pick::Preview,
        };
        let dual = Switch {
            id: "dual",
            icon: IconName::Columns2,
            label: t!("Dual pane"),
            name: keyed("Dual pane: two folders side by side ({0})", &[&actions::DualPane]),
            on: f.panes.dual,
            pick: Pick::Dual,
        };
        let compare = Switch {
            id: "compare-panes",
            icon: IconName::GitCompareArrows,
            label: t!("Compare panes"),
            name: keyed(
                "Compare panes: highlight differences between both panes ({0})",
                &[&actions::ComparePanes],
            ),
            on: f.panes.compare,
            pick: Pick::ComparePanes,
        };
        let all = fold < Fold::Toggles;
        let mut switches = Vec::new();
        if all {
            switches.push(self.switch(hidden, t, cx).into_any_element());
        }
        if all && (f.shows.flat || f.folder.can_flat) {
            let flat = div().flex_none().child(self.switch(flat, t, cx));
            switches.push(fade("flat-in", 0, flat));
        }
        if fold < Fold::Panes {
            switches.push(self.switch(preview, t, cx).into_any_element());
            switches.push(self.switch(dual, t, cx).into_any_element());
        }
        if all {
            switches.push(self.switch(compare, t, cx).into_any_element());
        }
        switches
    }

    /// A switch's button: pressed while it is on.
    fn switch(&self, switch: Switch, t: &Tokens, cx: &mut Context<Self>) -> Button {
        let Switch {
            id,
            icon,
            label,
            name,
            on,
            pick,
        } = switch;
        word(
            cx,
            t,
            Word {
                id,
                icon,
                label,
                shown: self.is_worded(),
                tip: name.clone(),
                pressed: Some(on),
            },
        )
        .accessibility_label(name)
        .on_click(cx.listener(move |this, _, window, cx| this.pick(&pick, window, cx)))
    }

    /// The View menu's button. The menu holds every switch, and the views too once they have no buttons of their own.
    fn view_menu(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = if fold >= Fold::Views {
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
                t!("View"),
                self.has_words(fold, Fold::Pictures),
                name.clone(),
            )
            .accessibility_label(name)
            .on_click(cx.listener(|this, _, window, cx| this.show_view(window, cx))),
        )
    }

    /// The group at the end edge: the views, the map and sizes, the palette, and the window's switches, the last of them
    /// the menu that holds them all.
    pub(super) fn right_group(&self, fold: Fold, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = &self.facts;
        let mut group = row_start().id("command-bar-end").relative().flex_none().gap(space(0.5));
        let hides = self.style.hides;
        if fold < Fold::Views && f.can_view() && !hides.has(BarPart::Views) {
            group = group.child(self.view_switch(fold, t, cx));
        }
        let mut tools = Vec::new();
        if fold < Fold::Disk && !hides.has(BarPart::Disk) {
            tools.extend(self.disk_buttons(t, cx));
        }
        if fold < Fold::Panes && !hides.has(BarPart::Palette) {
            tools.push(self.palette_button(t, cx));
        }
        if !tools.is_empty() {
            group = group.children(tools).child(divider(t));
        }
        if !hides.has(BarPart::Switches) {
            group = group.children(self.switches(fold, t, cx));
        }
        // The menu has every switch, and the views while they have no buttons.
        if fold >= Fold::Toggles || hides.has(BarPart::Switches) || hides.has(BarPart::Views) {
            group = group.child(self.view_menu(self.view_fold(fold), t, cx));
        }
        group.child(width_probe(&self.measured, Width::Right, cx.entity_id()))
    }
}

/// One of the window's switches.
struct Switch {
    id: &'static str,
    icon: IconName,
    label: SharedString,
    /// What it does and its key: its tooltip, and what it is read out as.
    name: SharedString,
    on: bool,
    pick: Pick,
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
