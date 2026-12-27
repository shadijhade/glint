//! Commands as GPUI actions, and the keys that run them.
//!
//! Each command is one action, named for what it does (`NewTab`, `FocusAddress`). [`BINDINGS`] binds the keys, each
//! in the key context where it applies: `"Workspace"` anywhere in the main window, `"FileList"` while the list or
//! grid has focus (a text field's own, deeper context keeps Ctrl+A and Backspace for its text), `"AddressFind"` in
//! the search box, and `"QuickLook"` and `"Compare"` in those panes. The shortcuts sheet, the palette, the menus and
//! the tooltips read the same table, so what they show is what is bound. The views handle the actions, and an action
//! nothing handles does nothing.

use glint_model::mosaic::Side;
use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate};
use std::rc::Rc;

// One unit struct per command, made by `actions!`.
#[expect(
    missing_docs,
    reason = "each command is named for what it does, as the module's header says"
)]
mod commands {
    use gpui_kit::actions;

    actions!(
        glint,
        [
            // Tabs and panes
            NewTab,
            CloseTab,
            ReopenClosedTab,
            NextTab,
            PreviousTab,
            OpenInNewTab,
            NewWindow,
            DualPane,
            CompareFiles,
            ComparePanes,
            OtherPane,
            OtherPaneFromFiles,
            SwapPanes,
            // The next way to lay the panes out; and the pane in the whole room, or back in its place
            ArrangePanes,
            ZoomPane,
            // Navigation and search
            CommandPalette,
            // Alt+J: badges of letters on everything in sight, typed to jump there.
            HopMode,
            SearchHere,
            FocusAddress,
            // Ctrl+Shift+L: the folder or file whose path is on the clipboard.
            GoToCopied,
            Back,
            // Backspace: Back, or Up with nothing to go back to.
            BackOrUp,
            Forward,
            Up,
            // Alt+Down: back down to where Up came from, one folder at a time.
            BackDown,
            Refresh,
            // View
            ToggleHidden,
            TogglePreview,
            // The preview pane: to the sidebar's foot, or back beside the files
            MovePreview,
            GridView,
            PhotosView,
            ListView,
            FlatView,
            AddToBasket,
            ToggleBasket,
            SendToFolder,
            ColumnsView,
            GridLarger,
            GridSmaller,
            GridReset,
            DiskUsage,
            ToggleTimeMachine,
            FreezeOrder,
            CleanUp,
            // The file list
            OpenItem,
            QuickLook,
            Rename,
            BatchRename,
            Delete,
            DeletePermanently,
            Undo,
            Redo,
            SelectAll,
            Reselect,
            SelectNewest,
            Copy,
            Cut,
            Paste,
            CopyPath,
            NewFolder,
            PutInNewFolder,
            ShowItemMenu,
            Properties,
            ChooseColumns,
            // Marks: Alt+0 takes the label off, Alt+T and Alt+N edit the tags and the comment
            ClearLabel,
            EditTags,
            EditComment,
            // The sidebar, edited where it stands, and given what is pinned in File Explorer
            EditSidebar,
            AddExplorersPins,
            // Windows and dialogs
            OpenSettings,
            OpenThemes,
            OpenStudio,
            ShowShortcuts,
            OpenPlugins,
            MakePlugin,
            // The search box: how the words are matched inside files
            TextMatchCase,
            TextWholeWord,
            TextRegex,
            // Quick Look
            // Escape: out of a box or a view in it first, then closes it.
            QuickLookBack,
            // Left and Right: the item on that side, which is the next one or the one before as the language runs.
            QuickLookLeft,
            QuickLookRight,
            QuickLookNext,
            QuickLookPrevious,
            QuickLookFirst,
            QuickLookLast,
            QuickLookScrollUp,
            QuickLookScrollDown,
            QuickLookSeekLeft,
            QuickLookSeekRight,
            // A preview, in the pane or in Quick Look
            FindInPreview,
            GoToLine,
            // Compare two files
            ComparePreviousChange,
            CompareNextChange,
            CompareFind,
        ]
    );
}
pub use commands::*;

/// Go to the tab at `index` (0-based; Ctrl+1…9). Not a unit action, so not in the macro above.
#[derive(Clone, PartialEq, Eq, Debug, Action)]
#[action(namespace = glint, no_json)]
pub struct GoToTab {
    /// The tab's position, counting from 0.
    pub index: usize,
}

/// Go to the pane next to the active one, on the side an arrow key points to (Ctrl+Alt+arrows).
#[derive(Clone, PartialEq, Eq, Debug, Action)]
#[action(namespace = glint, no_json)]
pub struct GoToPane {
    /// The side of the window as it is seen: [`Side::Start`] is the left one, whichever way the language is read.
    pub side: Side,
}

/// Move the active pane to the side that an arrow key points to (Ctrl+Alt+Shift+arrows).
#[derive(Clone, PartialEq, Eq, Debug, Action)]
#[action(namespace = glint, no_json)]
pub struct MovePane {
    /// The side of the window as it is seen: [`Side::Start`] is the left one, whichever way the language is read.
    pub side: Side,
}

/// Give the selection the label at `index` (0-based; Alt+1…9), or take it off when every selected item has it.
/// Not a unit action, so not in the macro above.
#[derive(Clone, PartialEq, Eq, Debug, Action)]
#[action(namespace = glint, no_json)]
pub struct LabelSelection {
    /// The label's place in Settings → Labels, counting from 0.
    pub index: usize,
}

/// "Moved and deleted here": the history dialog for `query` (a folder's path, or empty for everywhere). Not a unit
/// action, so not in the macro above; menus and the palette dispatch it.
#[derive(Clone, PartialEq, Eq, Debug, Action)]
#[action(namespace = glint, no_json)]
pub struct ShowHistory {
    /// The folder to show the history of, or "" for every drive.
    pub query: String,
}

/// One key binding: the keystroke, the context it applies in, the action it runs and what it means to a person.
pub struct Binding {
    /// GPUI keystroke syntax: `ctrl-shift-r`, `alt-left`, `f2`.
    pub keys: &'static str,
    /// The key context, or `""` for everywhere.
    pub context: &'static str,
    /// Makes the action.
    pub action: fn() -> Box<dyn Action>,
    /// What it does, as the shortcut sheet words it (English text, the `t!` key).
    pub what: &'static str,
}

/// A binding that runs a unit action or a `GoToTab`.
macro_rules! bind {
    ($keys:literal, $context:literal, $action:expr, $what:literal) => {
        Binding {
            keys: $keys,
            context: $context,
            action: || Box::new($action),
            what: $what,
        }
    };
}

/// Every key Glint binds, each with the words the shortcuts sheet shows for it.
pub static BINDINGS: &[Binding] = &[
    // Files
    bind!("enter", "FileList", OpenItem, "Open"),
    bind!("space", "FileList", QuickLook, "Quick Look"),
    bind!(
        "ctrl-k",
        "Workspace",
        CommandPalette,
        "Command palette: folders and commands"
    ),
    // Ctrl+P opens the palette too.
    bind!(
        "ctrl-p",
        "Workspace",
        CommandPalette,
        "Command palette: folders and commands"
    ),
    bind!(
        "ctrl-f",
        "Workspace",
        SearchHere,
        "Search this folder and its subfolders: names, and inside the files"
    ),
    // Ctrl+E and F3 go to the search box too (File Explorer's keys), and Alt+D and F4 to the address bar. They are
    // bound after the listed key, which the menus show.
    bind!(
        "ctrl-e",
        "Workspace",
        SearchHere,
        "Search this folder and its subfolders: names, and inside the files"
    ),
    bind!(
        "f3",
        "Workspace",
        SearchHere,
        "Search this folder and its subfolders: names, and inside the files"
    ),
    // The key the text search had: it is the same search now.
    bind!(
        "ctrl-shift-f",
        "Workspace",
        SearchHere,
        "Search this folder and its subfolders: names, and inside the files"
    ),
    bind!("ctrl-l", "Workspace", FocusAddress, "Type a path"),
    bind!("alt-d", "Workspace", FocusAddress, "Type a path"),
    bind!("f4", "Workspace", FocusAddress, "Type a path"),
    // Edge's key for Paste and go.
    bind!("ctrl-shift-l", "Workspace", GoToCopied, "Go to copied path"),
    bind!("alt-left", "Workspace", Back, "Back"),
    bind!("alt-right", "Workspace", Forward, "Forward"),
    bind!("alt-up", "Workspace", Up, "Up"),
    bind!(
        "alt-down",
        "Workspace",
        BackDown,
        "Back down, toward the folder you came out of"
    ),
    bind!(
        "backspace",
        "FileList",
        BackOrUp,
        "Back (with nothing to go back to: up)"
    ),
    // In a text box it deletes a word, so only the list and the grid take it.
    bind!("ctrl-backspace", "FileList", Up, "Up"),
    bind!("f2", "FileList", Rename, "Rename (several selected: all at once)"),
    bind!(
        "ctrl-shift-r",
        "FileList",
        BatchRename,
        "Rename several, with find and replace"
    ),
    bind!("delete", "FileList", Delete, "To the Recycle Bin (Shift: for good)"),
    bind!("shift-delete", "FileList", DeletePermanently, "Delete for good"),
    bind!("ctrl-z", "FileList", Undo, "Undo"),
    bind!("ctrl-y", "FileList", Redo, "Redo"),
    bind!("ctrl-shift-z", "FileList", Redo, "Redo"),
    bind!("ctrl-a", "FileList", SelectAll, "Select all"),
    bind!("ctrl-shift-a", "FileList", Reselect, "Select what was selected before"),
    bind!(
        "ctrl-j",
        "FileList",
        SelectNewest,
        "The newest item (again: the one before it)"
    ),
    bind!("ctrl-c", "FileList", Copy, "Copy"),
    bind!("ctrl-x", "FileList", Cut, "Cut"),
    bind!("ctrl-v", "FileList", Paste, "Paste"),
    bind!("ctrl-shift-c", "FileList", CopyPath, "Copy the path"),
    bind!("ctrl-shift-n", "Workspace", NewFolder, "New folder"),
    bind!("f7", "FileList", PutInNewFolder, "Put the selection in a new folder"),
    bind!(
        "shift-f10",
        "FileList",
        ShowItemMenu,
        "The menu of what's selected (or the menu key)"
    ),
    // The menu key itself.
    bind!(
        "menu",
        "FileList",
        ShowItemMenu,
        "The menu of what's selected (or the menu key)"
    ),
    bind!("alt-enter", "FileList", Properties, "Properties"),
    // Marks: one key labels what is selected, and nothing opens.
    bind!(
        "alt-1",
        "FileList",
        LabelSelection { index: 0 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-2",
        "FileList",
        LabelSelection { index: 1 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-3",
        "FileList",
        LabelSelection { index: 2 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-4",
        "FileList",
        LabelSelection { index: 3 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-5",
        "FileList",
        LabelSelection { index: 4 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-6",
        "FileList",
        LabelSelection { index: 5 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-7",
        "FileList",
        LabelSelection { index: 6 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-8",
        "FileList",
        LabelSelection { index: 7 },
        "Label what's selected (again: take it off)"
    ),
    bind!(
        "alt-9",
        "FileList",
        LabelSelection { index: 8 },
        "Label what's selected (again: take it off)"
    ),
    bind!("alt-0", "FileList", ClearLabel, "Take the label off what's selected"),
    bind!("alt-t", "FileList", EditTags, "Edit the tags of what's selected"),
    bind!("alt-n", "FileList", EditComment, "Edit the comment of what's selected"),
    bind!("ctrl-h", "Workspace", ToggleHidden, "Hidden items"),
    bind!("alt-p", "Workspace", TogglePreview, "Preview pane"),
    bind!(
        "alt-j",
        "Workspace",
        HopMode,
        "Hop: letters on everything in sight, type them to jump there"
    ),
    bind!(
        "ctrl-b",
        "Workspace",
        FlatView,
        "Flat view: every file in this folder and its subfolders as one list (again: back)"
    ),
    bind!(
        "ctrl-shift-b",
        "Workspace",
        AddToBasket,
        "Add the selection to the basket, to move, copy, zip or rename together from any folder"
    ),
    bind!("ctrl-shift-s", "Workspace", SendToFolder, "Move or copy to a folder"),
    bind!(
        "alt-b",
        "Workspace",
        ToggleBasket,
        "Open or close the basket's drawer: what it holds, and what to do with it"
    ),
    bind!(
        "ctrl-shift-h",
        "Workspace",
        ToggleTimeMachine,
        "Time Machine: scrub this folder back through shadow copies and the change journal"
    ),
    bind!(
        "ctrl-shift-k",
        "Workspace",
        CleanUp,
        "Clean up: what can go to free space below this folder"
    ),
    // Not Ctrl+Alt+F: that is Quick search's shortcut, taken from every app, so it never reached the window.
    bind!(
        "alt-f",
        "Workspace",
        FreezeOrder,
        "Freeze order: keep this folder's list where it is while files change (again: sort once)"
    ),
    // Ctrl+Shift+1 is File Explorer's extra large icons.
    bind!("ctrl-shift-1", "Workspace", PhotosView, "Photos"),
    bind!("ctrl-shift-2", "Workspace", GridView, "Grid"),
    bind!("ctrl-shift-6", "Workspace", ListView, "List"),
    // Ctrl+Shift+9 for columns (unused in File Explorer), as the command bar's tooltip says.
    bind!("ctrl-shift-9", "Workspace", ColumnsView, "Columns"),
    bind!("ctrl-=", "Workspace", GridLarger, "Grid: larger tiles"),
    // The other ways to zoom that browsers have: Ctrl++ (also on the number pad) and Ctrl+_.
    bind!("ctrl-shift-=", "Workspace", GridLarger, "Grid: larger tiles"),
    bind!("ctrl-+", "Workspace", GridLarger, "Grid: larger tiles"),
    bind!("ctrl--", "Workspace", GridSmaller, "Grid: smaller tiles"),
    bind!("ctrl-shift--", "Workspace", GridSmaller, "Grid: smaller tiles"),
    bind!("ctrl-0", "Workspace", GridReset, "Grid: the usual size"),
    bind!("f5", "Workspace", Refresh, "Refresh"),
    // Ctrl+R refreshes too.
    bind!("ctrl-r", "Workspace", Refresh, "Refresh"),
    // Tabs and panes
    bind!("ctrl-t", "Workspace", NewTab, "New tab"),
    bind!("ctrl-w", "Workspace", CloseTab, "Close the tab"),
    bind!("ctrl-n", "Workspace", NewWindow, "New window on the folder shown"),
    bind!(
        "ctrl-shift-t",
        "Workspace",
        ReopenClosedTab,
        "Reopen the last closed tab"
    ),
    bind!("ctrl-tab", "Workspace", NextTab, "Next tab (Shift: previous)"),
    bind!("ctrl-shift-tab", "Workspace", PreviousTab, "Previous tab"),
    bind!("ctrl-1", "Workspace", GoToTab { index: 0 }, "Go to a tab"),
    bind!("ctrl-2", "Workspace", GoToTab { index: 1 }, "Go to a tab"),
    bind!("ctrl-3", "Workspace", GoToTab { index: 2 }, "Go to a tab"),
    bind!("ctrl-4", "Workspace", GoToTab { index: 3 }, "Go to a tab"),
    bind!("ctrl-5", "Workspace", GoToTab { index: 4 }, "Go to a tab"),
    bind!("ctrl-6", "Workspace", GoToTab { index: 5 }, "Go to a tab"),
    bind!("ctrl-7", "Workspace", GoToTab { index: 6 }, "Go to a tab"),
    bind!("ctrl-8", "Workspace", GoToTab { index: 7 }, "Go to a tab"),
    bind!("ctrl-9", "Workspace", GoToTab { index: 8 }, "Go to a tab"),
    bind!("ctrl-enter", "FileList", OpenInNewTab, "Open in a new tab"),
    bind!("ctrl-shift-d", "Workspace", DualPane, "Two panes"),
    bind!(
        "ctrl-m",
        "Workspace",
        CompareFiles,
        "Compare two selected files (or one in each pane)"
    ),
    bind!("ctrl-shift-m", "Workspace", ComparePanes, "Compare the panes"),
    bind!("f6", "Workspace", OtherPane, "The other pane"),
    // Tab too, from the files. With one pane, and from anything else, it goes on to the next control as everywhere.
    bind!("tab", "FileList", OtherPaneFromFiles, "The other pane"),
    bind!("ctrl-shift-u", "Workspace", SwapPanes, "Swap the panes"),
    bind!(
        "ctrl-alt-left",
        "Workspace",
        GoToPane { side: Side::Start },
        "The pane on that side"
    ),
    bind!(
        "ctrl-alt-right",
        "Workspace",
        GoToPane { side: Side::End },
        "The pane on that side"
    ),
    bind!(
        "ctrl-alt-up",
        "Workspace",
        GoToPane { side: Side::Top },
        "The pane on that side"
    ),
    bind!(
        "ctrl-alt-down",
        "Workspace",
        GoToPane { side: Side::Bottom },
        "The pane on that side"
    ),
    bind!(
        "ctrl-alt-shift-left",
        "Workspace",
        MovePane { side: Side::Start },
        "Move the pane to that side"
    ),
    bind!(
        "ctrl-alt-shift-right",
        "Workspace",
        MovePane { side: Side::End },
        "Move the pane to that side"
    ),
    bind!(
        "ctrl-alt-shift-up",
        "Workspace",
        MovePane { side: Side::Top },
        "Move the pane to that side"
    ),
    bind!(
        "ctrl-alt-shift-down",
        "Workspace",
        MovePane { side: Side::Bottom },
        "Move the pane to that side"
    ),
    bind!(
        "ctrl-shift-enter",
        "Workspace",
        ZoomPane,
        "Give the pane the whole room (again: put it back)"
    ),
    bind!(
        "ctrl-shift-g",
        "Workspace",
        ArrangePanes,
        "Arrange the panes another way"
    ),
    // The search box: how its words are matched inside files
    bind!("alt-c", "AddressFind", TextMatchCase, "Match case, inside files"),
    bind!("alt-w", "AddressFind", TextWholeWord, "Whole words, inside files"),
    bind!("alt-r", "AddressFind", TextRegex, "Regular expression, inside files"),
    // Anywhere
    bind!("ctrl-,", "Workspace", OpenSettings, "Settings"),
    bind!("f1", "Workspace", ShowShortcuts, "This sheet"),
    bind!("ctrl-/", "Workspace", ShowShortcuts, "This sheet"),
    // Quick Look
    bind!(
        "escape",
        "QuickLook",
        QuickLookBack,
        "Leave a box or a view in it, then close it"
    ),
    bind!("enter", "QuickLook", OpenItem, "Open it"),
    bind!("left", "QuickLook", QuickLookLeft, "The item before or after it"),
    bind!("right", "QuickLook", QuickLookRight, "The item before or after it"),
    bind!("up", "QuickLook", QuickLookPrevious, "The item before or after it"),
    bind!("down", "QuickLook", QuickLookNext, "The item before or after it"),
    bind!("home", "QuickLook", QuickLookFirst, "The first or the last item"),
    bind!("end", "QuickLook", QuickLookLast, "The first or the last item"),
    bind!("pageup", "QuickLook", QuickLookScrollUp, "Scroll it up"),
    bind!("pagedown", "QuickLook", QuickLookScrollDown, "Scroll it down"),
    bind!(
        "ctrl-left",
        "QuickLook",
        QuickLookSeekLeft,
        "Go back or on in a video or a song"
    ),
    bind!(
        "ctrl-right",
        "QuickLook",
        QuickLookSeekRight,
        "Go back or on in a video or a song"
    ),
    // A preview, in the pane or in Quick Look
    bind!(
        "shift-f10",
        "Preview",
        ShowItemMenu,
        "The menu of what's previewed (or the menu key)"
    ),
    bind!(
        "menu",
        "Preview",
        ShowItemMenu,
        "The menu of what's previewed (or the menu key)"
    ),
    bind!("ctrl-f", "Preview", FindInPreview, "Find in what's previewed"),
    bind!("ctrl-g", "Preview", GoToLine, "Go to a line, a page or an offset"),
    // Compare two files
    bind!("alt-up", "Compare", ComparePreviousChange, "The previous change"),
    bind!("alt-down", "Compare", CompareNextChange, "The next change"),
    bind!("ctrl-f", "Compare", CompareFind, "Find text in both"),
];

/// GPUI's key bindings for [`BINDINGS`], and the text of each one it refused (none today; the test below
/// keeps it so). Nothing here panics on a bad entry.
fn load(cx: &App) -> (Vec<KeyBinding>, Vec<String>) {
    let (mut bindings, mut refused) = (Vec::new(), Vec::new());
    for binding in BINDINGS {
        let context = if binding.context.is_empty() {
            Ok(None)
        } else {
            KeyBindingContextPredicate::parse(binding.context).map(|predicate| Some(Rc::new(predicate)))
        };
        let loaded = context.map_err(|e| e.to_string()).and_then(|context| {
            KeyBinding::load(binding.keys, (binding.action)(), context, false, None, cx).map_err(|e| e.to_string())
        });
        match loaded {
            Ok(loaded) => bindings.push(loaded),
            Err(error) => refused.push(format!("{:?} in {:?}: {error}", binding.keys, binding.context)),
        }
    }
    (bindings, refused)
}

/// Start-up step 4: binds every key in [`BINDINGS`]. One GPUI can't parse is skipped and reported, never a panic.
pub fn init(cx: &mut App) {
    let (bindings, refused) = load(cx);
    for problem in refused {
        glint_core::crash::note(format_args!("skipping a key binding GPUI can't parse: {problem}"));
    }
    cx.bind_keys(bindings);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[gpui_kit::test]
    fn every_binding_is_a_keystroke_gpui_can_parse(cx: &mut gpui_kit::TestAppContext) {
        let (bindings, refused) = cx.update(|cx| load(cx));
        assert!(refused.is_empty(), "{refused:?}");
        assert_eq!(bindings.len(), BINDINGS.len());
    }

    #[test]
    fn no_key_is_bound_twice_in_one_context() {
        let mut seen = HashSet::new();
        for binding in BINDINGS {
            assert!(
                seen.insert((binding.keys, binding.context)),
                "{:?} twice in {:?}",
                binding.keys,
                binding.context
            );
        }
    }

    #[test]
    fn bindings_make_their_actions_and_every_context_is_a_known_one() {
        for binding in BINDINGS {
            let action = (binding.action)();
            assert!(action.name().starts_with("glint::"), "{}", action.name());
            assert!(
                [
                    "Workspace",
                    "FileList",
                    "AddressFind",
                    "QuickLook",
                    "Preview",
                    "Compare"
                ]
                .contains(&binding.context),
                "unknown context {:?}",
                binding.context
            );
        }
    }

    #[test]
    fn ctrl_digits_go_to_tabs_one_to_nine() {
        let tabs: Vec<_> = BINDINGS.iter().filter(|b| b.what == "Go to a tab").collect();
        assert_eq!(tabs.len(), 9);
        for (i, binding) in tabs.iter().enumerate() {
            assert_eq!(binding.keys, format!("ctrl-{}", i + 1));
            let action = (binding.action)();
            let go = action.as_any().downcast_ref::<GoToTab>().map(|go| go.index);
            assert_eq!(go, Some(i));
        }
    }

    #[test]
    fn alt_digits_label_the_selection_with_the_first_nine_labels() {
        let labels: Vec<_> = BINDINGS
            .iter()
            .filter(|b| b.what == "Label what's selected (again: take it off)")
            .collect();
        assert_eq!(labels.len(), 9);
        for (i, binding) in labels.iter().enumerate() {
            assert_eq!(binding.keys, format!("alt-{}", i + 1));
            assert_eq!(binding.context, "FileList");
            let action = (binding.action)();
            let label = action.as_any().downcast_ref::<LabelSelection>().map(|l| l.index);
            assert_eq!(label, Some(i));
        }
    }

    #[test]
    fn the_keys_beyond_the_shortcut_sheet_are_bound_in_their_contexts() {
        // Keys beyond what the shortcut sheet lists.
        let wanted = [
            ("ctrl-e", "Workspace", "glint::SearchHere"),
            ("f3", "Workspace", "glint::SearchHere"),
            ("alt-d", "Workspace", "glint::FocusAddress"),
            ("f4", "Workspace", "glint::FocusAddress"),
            ("ctrl-r", "Workspace", "glint::Refresh"),
            ("ctrl-shift-1", "Workspace", "glint::PhotosView"),
            ("ctrl-shift-9", "Workspace", "glint::ColumnsView"),
            ("ctrl-shift-=", "Workspace", "glint::GridLarger"),
            ("ctrl-+", "Workspace", "glint::GridLarger"),
            ("ctrl-shift--", "Workspace", "glint::GridSmaller"),
            ("menu", "FileList", "glint::ShowItemMenu"),
            ("menu", "Preview", "glint::ShowItemMenu"),
            ("ctrl-f", "Preview", "glint::FindInPreview"),
            ("ctrl-g", "Preview", "glint::GoToLine"),
            ("ctrl-backspace", "FileList", "glint::Up"),
            ("ctrl-shift-z", "FileList", "glint::Redo"),
            // What was bound before stays.
            ("backspace", "FileList", "glint::BackOrUp"),
            ("ctrl-p", "Workspace", "glint::CommandPalette"),
            ("ctrl-b", "Workspace", "glint::FlatView"),
            ("ctrl-shift-b", "Workspace", "glint::AddToBasket"),
            ("ctrl-=", "Workspace", "glint::GridLarger"),
            ("ctrl--", "Workspace", "glint::GridSmaller"),
        ];
        for (keys, context, action) in wanted {
            let bound = BINDINGS
                .iter()
                .find(|b| b.keys == keys && b.context == context)
                .map(|b| (b.action)().name().to_string());
            assert_eq!(bound.as_deref(), Some(action), "{keys} in {context}");
        }
    }

    #[test]
    fn the_listed_key_of_an_action_comes_before_its_other_keys() {
        // Menus and tooltips show the first key an action has.
        for (action, first) in [
            ("glint::SearchHere", "ctrl-f"),
            ("glint::FocusAddress", "ctrl-l"),
            ("glint::Refresh", "f5"),
            ("glint::GridLarger", "ctrl-="),
            ("glint::GridSmaller", "ctrl--"),
            ("glint::ShowItemMenu", "shift-f10"),
            ("glint::CommandPalette", "ctrl-k"),
            ("glint::Up", "alt-up"),
            ("glint::Redo", "ctrl-y"),
        ] {
            let found = BINDINGS.iter().find(|b| (b.action)().name() == action).map(|b| b.keys);
            assert_eq!(found, Some(first), "{action}");
        }
    }

    #[test]
    fn keys_with_text_editing_meaning_are_never_bound_outside_the_file_list() {
        // Typing in an address bar or a rename box must keep its Ctrl+A/C/X/V/Z/Y, Ctrl+Shift+Z, Backspace,
        // Ctrl+Backspace and Delete.
        let editing = [
            "ctrl-a",
            "ctrl-c",
            "ctrl-x",
            "ctrl-v",
            "ctrl-z",
            "ctrl-y",
            "ctrl-shift-z",
            "backspace",
            "ctrl-backspace",
            "delete",
        ];
        for binding in BINDINGS.iter().filter(|b| editing.contains(&b.keys)) {
            assert_eq!(binding.context, "FileList", "{:?}", binding.keys);
        }
    }
}
