//! The box a row shows while it is being renamed, and how a rename box (the list's or the grid's) ends.
//!
//! It holds the name with everything but the extension selected, as File Explorer does, and F2 selects another part of
//! it ([`next_part`]). Enter (or leaving the box) asks to rename, Escape cancels, and a character no Windows name can
//! hold is refused with the hint when it is typed, and changed or left out when it is pasted ([`pasted`]). Committing is
//! the explorer's rename part: the box only says what was typed ([`finish_in`], [`step_in`]).

use super::FileList;
use super::rename_ideas::{NameIdeas, NextIdea, PreviousIdea, Taken};
use crate::explorer::{Explorer, TabId};
use crate::kit::prelude::*;
use crate::kit::{Paste, RedoTyping, take_focus_back};
use crate::{actions, t};
use glint_model::better_names::fitting;
use std::ops::Range;
use std::path::{Path, PathBuf};

actions!(
    glint_rename,
    [
        /// Tab in the rename box: rename, and go on to the next item.
        RenameNext,
        /// Shift+Tab in the rename box: rename, and go on to the previous item.
        RenamePrevious,
    ]
);

/// The key context of a rename box (the list's and the grid's).
pub const BOX_CONTEXT: &str = "RenameBox";

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds Tab and Shift+Tab in the rename box, and the arrows to the better names beside it, once per app. They are bound
/// here, not in `actions::BINDINGS`: they mean something only inside the box, and the shortcut sheet lists commands. The
/// box's own context comes first (`RenameBox > Input`), which is deeper than the root's Tab (the next control) and so
/// wins over it.
///
/// The list's own keys that are typing in the box are switched off there the same way (`NoAction` outranks the
/// list's binding): Space is a space in a name, not Quick Look (it opened Quick Look instead, as the list binds it
/// and the box is inside the list), and while a name is being typed Shift+Delete deletes no file, Ctrl+Shift+A
/// selects none and F7 moves none. Ctrl+Shift+Z is the box's own Redo there, as its Ctrl+Y is.
pub fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("tab", RenameNext, Some("RenameBox > Input")),
        KeyBinding::new("shift-tab", RenamePrevious, Some("RenameBox > Input")),
        KeyBinding::new("down", NextIdea, Some("RenameBox > Input")),
        KeyBinding::new("up", PreviousIdea, Some("RenameBox > Input")),
        KeyBinding::new("space", NoAction, Some("RenameBox > Input")),
        KeyBinding::new("shift-delete", NoAction, Some("RenameBox > Input")),
        KeyBinding::new("ctrl-shift-z", RedoTyping, Some("RenameBox > Input")),
        KeyBinding::new("f7", NoAction, Some("RenameBox > Input")),
        KeyBinding::new("ctrl-shift-a", NoAction, Some("RenameBox > Input")),
    ]);
}

/// The characters no Windows file name can contain.
pub const INVALID_NAME_CHARS: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Where the selection ends in a name being renamed: before the extension of a file ("report" in "report.pdf", "backup"
/// in "backup.tar.gz"), the whole name for a folder or a name that starts with its only dot (".gitignore"). A UTF-8
/// byte offset, which is what the input takes.
#[must_use]
pub fn selection_end(name: &str, dir: bool) -> usize {
    glint_model::paths::extension_start(name, dir).unwrap_or(name.len())
}

/// What F2 in the box selects after `selected`, as in File Explorer: the name without its extension, all of it, and then
/// the extension alone.
#[must_use]
pub fn next_part(name: &str, dir: bool, selected: &Range<usize>) -> Range<usize> {
    let (end, all) = (selection_end(name, dir), 0..name.len());
    if *selected == (0..end) {
        all
    } else if *selected == all && end + 1 < all.end {
        end + 1..all.end
    } else {
        0..end
    }
}

/// Whether no name can have `sign`. In the box of a new folder (`folders`, [`Explorer::is_new_folder`]) `\` stands between
/// the folders to make.
fn is_refused(sign: char, folders: bool) -> bool {
    INVALID_NAME_CHARS.contains(&sign) && !(folders && sign == '\\')
}

/// Whether the box refuses this key: a sign that no name can have ([`is_refused`]). With Ctrl it is a shortcut, but with
/// Ctrl and Alt together, which the right Alt key is on many keyboards, a sign.
pub(crate) fn refuses(keystroke: &Keystroke, folders: bool) -> bool {
    let mut signs = keystroke.key_char.as_deref().unwrap_or("").chars();
    let shortcut = keystroke.modifiers.control && !keystroke.modifiers.alt;
    matches!((signs.next(), signs.next()), (Some(sign), None) if !shortcut && is_refused(sign, folders))
}

/// The clipboard's text made to fit in a name, or `None` when it does already and the box can paste it as it is
/// (`folders` as in [`is_refused`]). It is empty when it holds only signs that no name can have.
pub(crate) fn pasted(folders: bool, cx: &App) -> Option<String> {
    let text = cx.read_from_clipboard()?.text()?;
    let refused = |c: char| c.is_control() || is_refused(c, folders);
    text.contains(refused).then(|| fitting(text.trim_end()))
}

/// Says which signs no name can have. A second refusal replaces the first.
pub(crate) fn refuse_sign(window: &mut Window, cx: &mut App) {
    struct InvalidName;
    let words = t!("A name can't contain any of these characters: \\ / : * ? \" < > |");
    window.push_notification(Notification::error(words).id::<InvalidName>(), cx);
}

/// The rename box of the row being renamed.
pub(super) struct RenameBox {
    /// The item being renamed.
    pub path: PathBuf,
    /// What is typed.
    pub state: Entity<InputState>,
    /// Better names for the item.
    ideas: Entity<NameIdeas>,
    dir: bool,
    /// Set once the box is over, so that closing it, which takes the keyboard from it, renames nothing.
    pub done: bool,
    _subscriptions: [Subscription; 2],
}

/// How a rename box ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Finish {
    /// Enter: the item takes the name typed. When it can't, the box stays.
    Commit,
    /// The person went elsewhere: the item takes the name typed, if it can.
    Leave,
    /// Escape: the name stays as it was.
    Cancel,
}

/// Which item Tab or Shift+Tab goes on to rename, in the order shown.
pub(crate) use crate::explorer::RenameStep as Step;

/// Ends `tab`'s rename box as `finish` says, with `typed` as the new name: the explorer's rename part renames (or
/// tells why it can't) and closes the box (`Tab::renaming`). The list's and the grid's boxes both end here.
pub(crate) fn finish_in(
    explorer: &Entity<Explorer>,
    tab: TabId,
    finish: Finish,
    typed: &str,
    window: &Window,
    cx: &mut App,
) {
    let name = without_line_breaks(typed);
    match finish {
        Finish::Commit => {
            let closed = explorer.update(cx, |explorer, cx| explorer.commit_rename_in(tab, &name, cx));
            close_if_left(explorer, tab, closed, window, cx);
        }
        Finish::Leave => explorer.update(cx, |explorer, cx| explorer.leave_rename_in(tab, &name, cx).detach()),
        Finish::Cancel => explorer.update(cx, |explorer, cx| explorer.cancel_rename_in(tab, cx)),
    }
}

/// Tab or Shift+Tab in `tab`'s rename box: renames to `typed` and opens the box on the next or previous item, as
/// `step` says. When the rename fails the box stays, with its error (the explorer's rename part). The list's and the
/// grid's boxes both step here.
pub(crate) fn step_in(explorer: &Entity<Explorer>, tab: TabId, step: Step, typed: &str, window: &Window, cx: &mut App) {
    let name = without_line_breaks(typed);
    let moved = explorer.update(cx, |explorer, cx| explorer.step_rename_in(tab, &name, step, cx));
    close_if_left(explorer, tab, moved, window, cx);
}

/// Closes `tab`'s rename box, which has the keyboard now, when its rename fails (`done` answers false) and the person has
/// gone elsewhere in the window meanwhile, as they can while a slow drive is asked.
fn close_if_left(explorer: &Entity<Explorer>, tab: TabId, done: Task<bool>, window: &Window, cx: &mut App) {
    let renaming = move |explorer: &Explorer| explorer.tab(tab).and_then(|tab| tab.renaming.clone());
    let (explorer, focus) = (explorer.clone(), window.focused(cx));
    let item = renaming(explorer.read(cx));
    window
        .spawn(cx, async move |cx| {
            if done.await {
                return;
            }
            cx.update(|window, cx| {
                if window.focused(cx) != focus && renaming(explorer.read(cx)) == item {
                    explorer.update(cx, |explorer, cx| explorer.cancel_rename_in(tab, cx));
                }
            })
            .ok();
        })
        .detach();
}

/// `text` less its line breaks: pasted text can hold them, and no name does.
pub(crate) fn without_line_breaks(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '\n' | '\r')).collect()
}

impl FileList {
    /// Opens the rename box on the row of `path`, with its name typed in and selected.
    pub(super) fn start_rename(
        &mut self,
        path: &Path,
        name: &str,
        dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        ensure_bound(cx);
        let text = name.to_string();
        let state = cx.new(|cx| InputState::new(window, cx).default_value(text));
        let tab = self.explorer.read(cx).pane_tab_id(self.pane);
        let ideas = cx.new(|cx| NameIdeas::new(&self.explorer, tab, path, (name, dir), cx));
        let subscriptions = [
            cx.subscribe_in(
                &state,
                window,
                |this, state, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.finish_rename(Finish::Commit, window, cx),
                    InputEvent::Blur => this.finish_rename(Finish::Leave, window, cx),
                    InputEvent::Change => {
                        let typed = state.read(cx).value();
                        if let Some(rename) = &this.rename {
                            rename.ideas.update(cx, |ideas, cx| ideas.heard(&typed, cx));
                        }
                    }
                    InputEvent::Focus => {}
                },
            ),
            cx.subscribe_in(&ideas, window, |this, _, Taken(name, end), window, cx| {
                this.put_name(name.clone(), *end, window, cx);
                this.finish_rename(Finish::Commit, window, cx);
            }),
        ];
        self.rename = Some(RenameBox {
            path: path.to_path_buf(),
            state: state.clone(),
            ideas,
            dir,
            done: false,
            _subscriptions: subscriptions,
        });
        let end = selection_end(name, dir);
        // Focus and selection after this frame: both change the window's focus, which isn't done mid-render.
        cx.defer_in(window, move |_, window, cx| {
            state.update(cx, |input, cx| {
                input.focus(window, cx);
                input.set_selected_range(0..end, cx);
            });
        });
    }

    /// Drops the rename box, and gives the keyboard back to the list if the box held it: the input that had
    /// the focus is gone with the box, and with nothing focused Ctrl+L, F5 and the buttons that dispatch an
    /// action would do nothing until a click. A box closed because the person went to another control (the
    /// address bar, a dialog) leaves the focus where they put it.
    pub(super) fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        take_focus_back(&self.focus, &rename.state, window, cx);
    }

    /// Enter or leaving the box renames to what is typed; Escape cancels ([`finish_in`]).
    pub(super) fn finish_rename(&mut self, finish: Finish, window: &Window, cx: &mut Context<Self>) {
        let tab = self.explorer.read(cx).pane_tab_id(self.pane);
        // Escape closes a box whose rename is still running too: a slow drive isn't waited for.
        let busy = finish != Finish::Cancel && self.explorer.read(cx).rename_busy(tab);
        let Some(rename) = self.rename.as_mut() else { return };
        if rename.done || busy {
            return;
        }
        rename.done = finish != Finish::Commit;
        let typed = rename.state.read(cx).value();
        finish_in(&self.explorer, tab, finish, &typed, window, cx);
    }

    /// Whether the box is open on a new folder, which takes the names of folders in it too.
    fn names_folders(&self, cx: &App) -> bool {
        let rename = self.rename.as_ref();
        rename.is_some_and(|rename| self.explorer.read(cx).is_new_folder(&rename.path))
    }

    /// Ctrl+V: what was copied is often a title, which has things in it that no name can have ([`pasted`]).
    fn paste_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(rename), Some(name)) = (&self.rename, pasted(self.names_folders(cx), cx)) else {
            return;
        };
        cx.stop_propagation();
        if name.is_empty() {
            refuse_sign(window, cx);
        } else {
            rename.state.update(cx, |input, cx| input.replace(name, window, cx));
        }
    }

    /// F2: selects the next part of the name ([`next_part`]).
    fn select_next_part(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        rename.state.update(cx, |input, cx| {
            let part = next_part(&input.value(), rename.dir, &input.selected_range());
            input.set_selected_range(part, cx);
        });
    }

    /// Down or Up: puts a better name in the box.
    fn step_idea(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        let typed = rename.state.read(cx).value();
        match rename.ideas.update(cx, |ideas, cx| ideas.step(step, &typed, cx)) {
            Some((name, end)) => self.put_name(name, end, window, cx),
            None => cx.propagate(),
        }
    }

    /// Puts `name` in the box, selected up to `end`.
    fn put_name(&self, name: String, end: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        rename.state.update(cx, |input, cx| {
            input.set_value(name, window, cx);
            input.set_selected_range(0..end, cx);
        });
    }

    /// Tab or Shift+Tab: renames to what is typed and opens the box on the next or previous row, in the order the
    /// list shows. When the rename fails the box stays, with its error (the explorer's rename part).
    pub(super) fn step_rename(&mut self, step: Step, window: &Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.as_ref().filter(|rename| !rename.done) else {
            return;
        };
        let typed = rename.state.read(cx).value().to_string();
        let tab = self.explorer.read(cx).pane_tab_id(self.pane);
        step_in(&self.explorer, tab, step, &typed, window, cx);
    }

    /// The rename box as it sits in the row: the input, named, with Escape and the invalid characters handled.
    pub(super) fn rename_input(rename: &RenameBox, cx: &mut Context<Self>) -> AnyElement {
        div()
            .key_context(BOX_CONTEXT)
            .relative()
            .flex_1()
            .min_w_0()
            // As high as the input, which so sits in the middle of the row.
            .h(rems(2.))
            // The row under it takes presses and double-clicks; the box keeps its own.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Enter in a single-line input is also passed on, and would run the list's own Enter (open the
            // item under the old name); so is Backspace with nothing to delete, which would go back a folder.
            // The box takes these keys and nothing above it does.
            .on_action(cx.listener(|_, _: &actions::OpenItem, _, _| {}))
            .on_action(cx.listener(|_, _: &actions::OpenInNewTab, _, _| {}))
            .on_action(cx.listener(|this, _: &actions::Rename, _, cx| this.select_next_part(cx)))
            .on_action(cx.listener(|_, _: &actions::Properties, _, _| {}))
            .on_action(cx.listener(|_, _: &actions::BackOrUp, _, _| {}))
            .on_action(cx.listener(|this, _: &RenameNext, window, cx| this.step_rename(Step::Next, window, cx)))
            .on_action(cx.listener(|this, _: &RenamePrevious, window, cx| this.step_rename(Step::Previous, window, cx)))
            .on_action(cx.listener(|this, _: &NextIdea, window, cx| this.step_idea(Step::Next, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousIdea, window, cx| this.step_idea(Step::Previous, window, cx)))
            .capture_action(cx.listener(|this, _: &Paste, window, cx| this.paste_name(window, cx)))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.finish_rename(Finish::Cancel, window, cx);
                    cx.stop_propagation();
                } else if refuses(&event.keystroke, this.names_folders(cx)) {
                    cx.stop_propagation();
                    refuse_sign(window, cx);
                }
            }))
            .child(
                Input::new(&rename.state)
                    .aria_label(t!("New name"))
                    .h_full()
                    .into_any_element(),
            )
            .child(rename.ideas.clone())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::cut::Cut;

    #[test]
    fn the_name_is_selected_without_its_extension() {
        assert_eq!(selection_end("report.pdf", false), 6);
        assert_eq!(selection_end("archive.tar.gz", false), 7);
        assert_eq!(selection_end("notes.v2.gz", false), 8);
        // A folder, a name without a dot and a name that is only an extension are selected whole.
        assert_eq!(selection_end("v1.2 folder", true), "v1.2 folder".len());
        assert_eq!(selection_end("Makefile", false), 8);
        assert_eq!(selection_end(".gitignore", false), 10);
    }

    #[test]
    fn f2_goes_from_the_name_to_all_of_it_to_its_extension() {
        let steps = |name: &str, dir: bool| {
            let mut part = 0..selection_end(name, dir);
            [(); 4].map(|()| {
                let selected = name.cut(part.clone()).to_owned();
                part = next_part(name, dir, &part);
                selected
            })
        };
        assert_eq!(steps("report.pdf", false), ["report", "report.pdf", "pdf", "report"]);
        assert_eq!(steps("Makefile", false), ["Makefile"; 4]);
        assert_eq!(steps("v1.2 folder", true), ["v1.2 folder"; 4]);
        assert_eq!(steps(".gitignore", false), [".gitignore"; 4]);
        // From a selection of the person's own.
        assert_eq!(next_part("report.pdf", false, &(2..4)), 0..6);
    }

    #[test]
    fn the_box_refuses_what_no_name_can_have() {
        let key = |text: &'static str| Keystroke::parse(text).expect("a keystroke written in the tests");
        let typing = |keys: &'static str, sign: &str| Keystroke {
            key_char: Some(sign.to_owned()),
            ..key(keys)
        };
        for sign in INVALID_NAME_CHARS.map(String::from) {
            assert!(refuses(&typing("a", &sign), false), "{sign}");
            // The key of a German keyboard with AltGr. With Ctrl alone it is a shortcut.
            assert!(refuses(&typing("ctrl-alt-a", &sign), false), "{sign}");
            assert!(!refuses(&typing("ctrl-a", &sign), false), "{sign}");
            assert_eq!(refuses(&typing("a", &sign), true), sign != "\\", "{sign}");
        }
        for allowed in ["a", "enter", "escape", "left", "ctrl-a", "shift-a"] {
            assert!(!refuses(&key(allowed), false), "{allowed}");
        }
    }

    #[test]
    fn the_selection_end_is_a_byte_offset_on_a_character_boundary() {
        let name = "تقرير.pdf";
        let end = selection_end(name, false);
        assert_eq!(name.cut(..end), "تقرير");
        assert!(name.is_char_boundary(end));
    }
}
