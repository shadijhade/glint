//! The actions the window answers itself, in groups, and Properties.

use super::{
    AddressBar, App, Context, Div, Explorer, InteractiveElement, MouseButton, NavigationDirection, Notification,
    Stateful, Tab, ViewMode, Window, WindowExt, Workspace, actions, dialogs, explorer, hop, palette, preview, state, t,
};
use crate::components::answer_bar::FocusName;
use crate::components::keyed::keyed;
use crate::components::menus;
use crate::components::shown::{Shown, choose_view, shown_in};
use crate::dialogs::plugin::market::{self, Place};
use crate::explorer::{ClipboardMode, NewItem};
use crate::i18n;
use crate::workspace::commands::Deleting;
use glint_model::mosaic::Side;
use glint_model::paths::into_text;
use std::path::PathBuf;

/// The side that is meant by one as it is seen, where [`Side::Start`] is the left one: the end of a line that is read from
/// the right is there.
fn read_side(seen: Side) -> Side {
    if i18n::is_rtl() { seen.mirrored() } else { seen }
}

/// The notice that an archived item has no Properties.
struct ArchivePropertiesToast;

impl Workspace {
    /// The actions of the window itself: dialogs, the palette and new windows.
    pub(super) fn window_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|_, _: &actions::ShowShortcuts, window, cx| dialogs::shortcuts::open(window, cx)))
            .on_action(cx.listener(|_, action: &actions::ShowHistory, window, cx| {
                dialogs::history::open(window, cx, &action.query);
            }))
            .on_action(cx.listener(|_, _: &actions::OpenSettings, window, cx| Self::open_settings(window, cx)))
            .on_action(cx.listener(|this, _: &actions::OpenThemes, window, cx| this.toggle_gallery(window, cx)))
            .on_action(cx.listener(|this, _: &actions::OpenStudio, window, cx| this.toggle_studio(window, cx)))
            // Ctrl+N: another window on the folder shown.
            .on_action(cx.listener(|_, _: &actions::NewWindow, _, cx| {
                Self::explorer(cx, |e, cx| e.open_in_new_window(None, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::CommandPalette, window, cx| palette::toggle(window, cx)))
            .on_action(cx.listener(|this, _: &actions::HopMode, window, cx| hop::toggle(&this.hop, window, cx)))
    }

    /// The mouse's side buttons, and the actions on tabs and panes.
    pub(super) fn tab_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // The mouse's side buttons anywhere outside a pane (the panes answer for themselves).
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), |_, _, cx| {
                Self::side_button(None, NavigationDirection::Back, cx);
            })
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), |_, _, cx| {
                Self::side_button(None, NavigationDirection::Forward, cx);
            })
            // Tabs and panes.
            .on_action(cx.listener(|_, _: &actions::NewTab, _, cx| Self::explorer(cx, |e, cx| e.new_tab(None, cx))))
            // A window that answers a dialog has one tab, and closing it closes the dialog.
            .on_action(cx.listener(|this, _: &actions::CloseTab, _, cx| {
                if !this.cancel_dialog(cx) {
                    Self::explorer(cx, |e, cx| e.close_tab(None, cx));
                }
            }))
            .on_action(
                cx.listener(|_, _: &actions::ReopenClosedTab, _, cx| Self::explorer(cx, Explorer::reopen_closed_tab)),
            )
            .on_action(cx.listener(|_, _: &actions::NextTab, _, cx| Self::explorer(cx, |e, cx| e.cycle_tab(1, cx))))
            .on_action(
                cx.listener(|_, _: &actions::PreviousTab, _, cx| Self::explorer(cx, |e, cx| e.cycle_tab(-1, cx))),
            )
            .on_action(cx.listener(|_, action: &actions::GoToTab, _, cx| {
                let index = action.index;
                Self::explorer(cx, |e, cx| e.select_tab(index + 1, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::DualPane, _, cx| Self::explorer(cx, Explorer::toggle_dual)))
            .on_action(cx.listener(|_, _: &actions::OtherPane, _, cx| Self::explorer(cx, Explorer::switch_pane)))
            .on_action(cx.listener(|this, _: &actions::OtherPaneFromFiles, window, cx| {
                if this.has_files_beside_others(window, cx) {
                    Self::explorer(cx, Explorer::switch_pane);
                } else {
                    // Tab does what it does everywhere.
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|_, _: &actions::SwapPanes, _, cx| Self::explorer(cx, Explorer::swap_panes)))
            .on_action(cx.listener(|_, _: &actions::ShowInOtherPane, _, cx| {
                Self::explorer(cx, |e, cx| e.show_in_other_pane(cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::OtherPaneHere, _, cx| {
                Self::explorer(cx, |e, cx| e.show_the_others_in(e.active_pane(), cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::ArrangePanes, _, cx| Self::explorer(cx, Explorer::arrange_next)))
            .on_action(cx.listener(|_, _: &actions::ZoomPane, _, cx| {
                Self::explorer(cx, |e, cx| e.zoom_pane(e.active_pane(), cx));
            }))
            .on_action(cx.listener(|_, action: &actions::GoToPane, _, cx| {
                let side = read_side(action.side);
                Self::explorer(cx, |e, cx| e.focus_toward(side, cx));
            }))
            .on_action(cx.listener(|_, action: &actions::MovePane, _, cx| {
                let side = read_side(action.side);
                Self::explorer(cx, |e, cx| e.move_pane(side, cx));
            }))
    }

    /// The actions that move around: back, forward, up and down, the address and the search box.
    pub(super) fn moving_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // Moving around.
            .on_action(cx.listener(|_, _: &actions::Back, _, cx| Self::explorer(cx, |e, cx| e.go_back(cx).detach())))
            .on_action(
                cx.listener(|_, _: &actions::BackOrUp, _, cx| Self::explorer(cx, |e, cx| e.go_back_or_up(cx).detach())),
            )
            .on_action(
                cx.listener(|_, _: &actions::Forward, _, cx| Self::explorer(cx, |e, cx| e.go_forward(cx).detach())),
            )
            .on_action(cx.listener(|_, _: &actions::Up, _, cx| Self::explorer(cx, |e, cx| e.go_up(cx).detach())))
            .on_action(
                cx.listener(|_, _: &actions::BackDown, _, cx| Self::explorer(cx, |e, cx| e.go_down(cx).detach())),
            )
            .on_action(cx.listener(|this, _: &actions::Refresh, _, cx| this.address.update(cx, AddressBar::refresh)))
            .on_action(cx.listener(|this, _: &actions::FocusAddress, window, cx| {
                this.address.update(cx, |bar, cx| bar.focus(window, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::GoToCopied, _, cx| {
                Self::explorer(cx, |_, cx| Explorer::go_to_copied(cx).detach());
            }))
            .on_action(cx.listener(|this, _: &actions::SearchHere, window, cx| {
                this.address.update(cx, |bar, cx| bar.focus_search(window, cx));
            }))
    }

    /// The actions that change the view: its kind, the grid's size, hidden items and the tools.
    pub(super) fn view_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // The view.
            .on_action(cx.listener(|_, _: &actions::ListView, _, cx| choose_view(ViewMode::List, cx)))
            .on_action(cx.listener(|_, _: &actions::GridView, _, cx| choose_view(ViewMode::Grid, cx)))
            .on_action(cx.listener(|_, _: &actions::PhotosView, _, cx| choose_view(ViewMode::Photos, cx)))
            .on_action(cx.listener(|_, _: &actions::ColumnsView, _, cx| choose_view(ViewMode::Columns, cx)))
            .on_action(cx.listener(|this, _: &actions::ChooseColumns, window, cx| {
                let pane = explorer::explorer(cx).read(cx).active_pane();
                if shown_in(pane, cx) == Some(Shown::List)
                    && let Some(views) = this.views(pane)
                {
                    views.list.update(cx, |list, cx| list.choose_columns(window, cx));
                }
            }))
            .on_action(cx.listener(|_, _: &actions::FlatView, _, cx| {
                Self::explorer(cx, |e, cx| e.toggle_flat_view(cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::GridLarger, _, cx| {
                Self::explorer(cx, |e, cx| e.zoom_grid(1, None, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::GridSmaller, _, cx| {
                Self::explorer(cx, |e, cx| e.zoom_grid(-1, None, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::GridReset, _, cx| {
                Self::explorer(cx, |e, cx| e.zoom_grid(0, None, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::ToggleHidden, _, cx| {
                state::update(cx, |settings| settings.show_hidden = !settings.show_hidden);
            }))
            .on_action(
                cx.listener(|_, _: &actions::ComparePanes, _, cx| Self::explorer(cx, Explorer::toggle_compare_panes)),
            )
            .on_action(
                cx.listener(|_, _: &actions::FreezeOrder, _, cx| Self::explorer(cx, |e, cx| e.toggle_frozen(None, cx))),
            )
            .on_action(cx.listener(|_, _: &actions::FoldGroup, _, cx| {
                Self::explorer(cx, Explorer::fold_focused_group);
            }))
            .on_action(cx.listener(|_, _: &actions::FoldAllGroups, _, cx| {
                Self::explorer(cx, |e, cx| e.fold_groups(e.active_tab_id(), true, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::UnfoldAllGroups, _, cx| {
                Self::explorer(cx, |e, cx| e.fold_groups(e.active_tab_id(), false, cx));
            }))
    }

    /// File operations, on the active tab's selection.
    pub(super) fn file_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // File operations, on the active tab's selection.
            .on_action(cx.listener(|_, _: &actions::Copy, _, cx| {
                let paths = Self::selection(cx);
                Self::explorer(cx, |e, cx| e.copy_to_clipboard(paths, ClipboardMode::Copy, cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::Cut, _, cx| {
                let paths = Self::selection(cx);
                Self::explorer(cx, |e, cx| e.copy_to_clipboard(paths, ClipboardMode::Cut, cx).detach());
            }))
            .on_action(
                cx.listener(|_, _: &actions::Paste, _, cx| Self::explorer(cx, |e, cx| e.paste(None, cx).detach())),
            )
            .on_action(cx.listener(|_, _: &actions::CopyPath, window, cx| Self::copy_paths(window, cx)))
            .on_action(cx.listener(|_, _: &actions::Delete, _, cx| Self::delete_selection(Deleting::ToRecycleBin, cx)))
            .on_action(cx.listener(|_, _: &actions::DeletePermanently, _, cx| {
                Self::delete_selection(Deleting::ForGood, cx);
            }))
            .on_action(
                cx.listener(|_, _: &actions::Rename, _, cx| Self::explorer(cx, |e, cx| e.begin_rename(None, cx))),
            )
            .on_action(cx.listener(|_, _: &actions::BatchRename, _, cx| Self::explorer(cx, Explorer::batch_rename)))
            .on_action(cx.listener(|_, _: &actions::DoTheRest, window, cx| {
                let tab = explorer::explorer(cx).read(cx).active_tab_id();
                dialogs::batch_rename::do_the_rest(tab, window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::Reselect, _, cx| Self::explorer(cx, Explorer::reselect)))
            .on_action(cx.listener(|_, _: &actions::SelectNewest, _, cx| Self::explorer(cx, Explorer::select_newest)))
            .on_action(cx.listener(|_, _: &actions::Undo, _, cx| Self::explorer(cx, |e, cx| e.undo(None, cx).detach())))
            .on_action(cx.listener(|_, _: &actions::Redo, _, cx| Self::explorer(cx, |e, cx| e.redo(cx).detach())))
            .on_action(cx.listener(|_, _: &actions::NewFolder, _, cx| {
                Self::explorer(cx, |e, cx| e.new_item(NewItem::Folder, cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::PutInNewFolder, _, cx| {
                Self::explorer(cx, |e, cx| e.put_in_new_folder(None, cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::Properties, window, cx| {
                Self::properties_of_selection(window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::QuickLook, window, cx| preview::quick_look::toggle(window, cx)))
            .on_action(cx.listener(|_, _: &actions::OpenArchive, _, cx| {
                Self::explorer(cx, |e, cx| e.open_archive(false, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::OpenArchiveWithApp, _, cx| {
                Self::explorer(cx, |e, cx| e.open_archive(true, cx));
            }))
    }

    /// Marks: the keys act on the selection of the pane the keyboard is in.
    pub(super) fn mark_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // Marks: the keys act on the selection of the pane the keyboard is in.
            .on_action(cx.listener(|_, label: &actions::LabelSelection, window, cx| {
                crate::marking::label_selection(label.index, window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::ClearLabel, window, cx| crate::marking::clear_label(window, cx)))
            .on_action(cx.listener(|_, _: &actions::EditTags, window, cx| crate::marking::edit_tags(window, cx)))
            .on_action(cx.listener(|_, _: &actions::EditComment, window, cx| crate::marking::edit_comment(window, cx)))
            .on_action(cx.listener(|this, _: &actions::TogglePreview, window, cx| this.toggle_preview(window, cx)))
            .on_action(cx.listener(|this, _: &actions::MovePreview, window, cx| {
                preview::move_pane(cx);
                this.say_when_preview_waits(window, cx);
            }))
    }

    /// Alt+P: shows the preview pane or hides it.
    fn toggle_preview(&self, window: &mut Window, cx: &mut Context<Self>) {
        preview::toggle_pane(cx);
        self.say_when_preview_waits(window, cx);
    }

    /// The preview pane that somebody asked for in a window without room for it comes once there is some.
    fn say_when_preview_waits(&self, window: &mut Window, cx: &mut Context<Self>) {
        if preview::should_show(cx) && !self.has_room_for_preview(window, cx) {
            window.push_notification(
                Notification::info(t!("It shows once the window is wider."))
                    .title(t!("The window is too narrow for the preview pane")),
                cx,
            );
        }
    }

    /// The tools that a window has unless it answers a program's dialog: they open over the files or stand beside them
    /// (the map, Time Machine, Clean up, comparing two files, the basket), or change the sidebar of every window. In a
    /// dialog's window their keys do nothing.
    pub(super) fn tool_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &actions::EditSidebar, window, cx| {
            this.sidebar.update(cx, |sidebar, cx| sidebar.edit(window, cx));
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleSidebar, window, cx| this.toggle_slim(window, cx)))
        .on_action(cx.listener(|this, _: &actions::AddExplorersPins, window, cx| {
            this.sidebar
                .update(cx, |sidebar, cx| sidebar.add_explorers_pins(window, cx));
        }))
        .on_action(cx.listener(|_, _: &actions::CompareFiles, window, cx| Self::compare_selected(window, cx)))
        .on_action(cx.listener(|_, _: &actions::DiskUsage, _, cx| Self::toggle_disk_usage(cx)))
        .on_action(cx.listener(|_, _: &actions::ToggleTimeMachine, _, cx| Self::toggle_time_machine(cx)))
        .on_action(cx.listener(|_, _: &actions::CleanUp, window, cx| Self::clean_up(window, cx)))
        .on_action(cx.listener(|_, _: &actions::OpenPlugins, window, cx| market::open(Place::Browse, window, cx)))
        .on_action(cx.listener(|_, _: &actions::MakePlugin, window, cx| market::make_one(window, cx)))
        .on_action(cx.listener(|this, _: &actions::ToggleBasket, window, cx| {
            this.command_bar.update(cx, |bar, cx| bar.toggle_basket(window, cx));
        }))
        .on_action(cx.listener(|_, _: &actions::SendToFolder, window, cx| palette::send_selection(window, cx)))
        .on_action(cx.listener(|_, _: &actions::AddToBasket, _, cx| {
            // The basket keeps paths as text.
            let paths = Self::selection(cx).into_iter().map(into_text).collect();
            Self::explorer(cx, |e, cx| e.add_to_basket(paths, cx));
        }))
    }

    /// The keys of a window that answers a program's dialog: Alt+N puts the keyboard in the name box.
    pub(super) fn dialog_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &FocusName, window, cx| {
            this.focus_name(window, cx);
        }))
    }

    /// Properties of what is selected, in one dialog, or of the folder shown.
    pub(super) fn properties_of_selection(window: &mut Window, cx: &mut App) {
        // Properties are File Explorer's, for files on disk: an archived item's details are in the preview
        // pane, and the Recycle Bin says what its items can do.
        let (archived, in_bin) = {
            let explorer = explorer::explorer(cx).read(cx);
            (
                explorer.archive_of(None).is_some(),
                explorer.active_tab().is_some_and(Tab::is_recycle_bin),
            )
        };
        if archived {
            window.push_notification(
                Notification::info(keyed(
                    "For something inside an archive, the preview pane ({0}) shows its details.",
                    &[&actions::TogglePreview],
                ))
                .title(t!("Properties are for files on disk"))
                .id::<ArchivePropertiesToast>(),
                cx,
            );
        } else if in_bin {
            Self::explorer(cx, |_, cx| Explorer::recycled_notice(cx));
        } else {
            menus::show_properties(Self::with_properties(cx), window, cx);
        }
    }

    /// What Properties are of: everything selected, or else the folder shown. A place's name is no path, so only a
    /// folder has properties to show, and Windows has none for a server on its own.
    pub(in crate::workspace) fn with_properties(cx: &App) -> Vec<PathBuf> {
        let selected = Self::selection(cx);
        if !selected.is_empty() {
            return selected;
        }
        let explorer = explorer::explorer(cx).read(cx);
        let folder = explorer.active_tab().is_some_and(Tab::shows_a_folder);
        folder
            .then(|| explorer.current_location().to_path_buf())
            .into_iter()
            .collect()
    }
}
