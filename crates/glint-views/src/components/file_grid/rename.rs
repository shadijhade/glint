//! The box a tile shows, in place of its name, while it is being renamed.
//!
//! It holds the name with everything but the extension selected, as File Explorer does, and F2 selects another part of
//! it. Enter (or leaving the box: a click elsewhere) renames, Tab and Shift+Tab rename and go on to the next or previous
//! tile, Escape cancels, and a character no Windows name can hold is refused with the hint. Committing is the explorer's
//! rename part (`Explorer::commit_rename_in`): this only says what was typed. The box is a small multi-line editor, so a
//! long name wraps over the tile's two lines as its label does; Enter still commits, and Shift+Enter adds nothing (a
//! name has no line breaks).
//!
//! The box lives in the grid, not in the tile: tiles are drawn again every frame (and move to other places as
//! the grid reflows), but the box and its text stay, and each frame's tile for the item draws the same box.

use super::FileGrid;
use super::tile::Handler;
use crate::actions::{BackOrUp, OpenInNewTab, OpenItem, Properties, Rename};
use crate::components::file_list::{
    Finish, NameIdeas, NextIdea, PreviousIdea, RENAME_CONTEXT, RenameNext, RenamePrevious, Step, Taken,
    ensure_rename_keys_bound, finish_rename_in, next_name_part, pasted_name, refuse_sign, refuses_in_name,
    selection_end, step_rename_in, without_line_breaks,
};
use crate::kit::prelude::*;
use crate::kit::{Paste, Textarea, TextareaState, take_focus_back};
use crate::{t, theme};
use std::path::{Path, PathBuf};

/// The rename box of the tile being renamed.
pub(super) struct RenameBox {
    /// The item being renamed.
    pub path: PathBuf,
    /// What is typed.
    pub state: Entity<TextareaState>,
    /// Better names for the item.
    ideas: Entity<NameIdeas>,
    dir: bool,
    /// Set once the box is over, so that closing it, which takes the keyboard from it, renames nothing.
    done: bool,
    _subscriptions: [Subscription; 2],
}

/// What a frame's tile needs to draw the box: which item it is for, its text, and where to report to.
#[derive(Clone)]
pub(super) struct RenameView {
    pub path: PathBuf,
    /// It is a new folder, which takes the names of folders in it too.
    folders: bool,
    pub state: Entity<TextareaState>,
    ideas: Entity<NameIdeas>,
    /// Escape cancels.
    pub on_finish: Handler<Finish>,
    /// Tab goes on to the next tile, Shift+Tab to the one before.
    pub on_step: Handler<Step>,
    /// Down and Up put a better name in the box.
    on_idea: Handler<Step>,
    /// F2 selects the next part of the name.
    on_part: Handler<()>,
    /// Ctrl+V pastes what was copied, made to fit in a name.
    on_paste: Handler<()>,
}

impl FileGrid {
    /// Opens the rename box for `path`, with its name typed in and selected without the extension.
    fn start_rename(&mut self, path: &Path, name: &str, dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        ensure_rename_keys_bound(cx);
        let text = name.to_string();
        // Two lines at most, like the label it replaces: a longer name scrolls inside the box.
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 2)
                .submit_on_enter(true)
                .default_value(text)
        });
        let tab = self.explorer.read(cx).pane_tab_id(self.pane);
        let ideas = cx.new(|cx| NameIdeas::new(&self.explorer, tab, path, (name, dir), cx));
        let typing = cx.subscribe_in(
            &state,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                // Shift+Enter has added a line break, which no name has: it comes out again, and the box stays.
                InputEvent::PressEnter { shift: true, .. } => drop_line_breaks(input, window, cx),
                InputEvent::PressEnter { .. } => this.finish_rename(Finish::Commit, window, cx),
                InputEvent::Blur => this.finish_rename(Finish::Leave, window, cx),
                InputEvent::Change => {
                    let typed = input.read(cx).value();
                    if let Some(rename) = &this.rename {
                        rename.ideas.update(cx, |ideas, cx| ideas.heard(&typed, cx));
                    }
                }
                InputEvent::Focus => {}
            },
        );
        let taking = cx.subscribe_in(&ideas, window, |this, _, Taken(name, end), window, cx| {
            this.put_name(name.clone(), *end, window, cx);
            this.finish_rename(Finish::Commit, window, cx);
        });
        self.rename = Some(RenameBox {
            path: path.to_path_buf(),
            state: state.clone(),
            ideas,
            dir,
            done: false,
            _subscriptions: [typing, taking],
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

    /// Drops the rename box, and gives the keyboard back to the grid if the box held it: the input that had the
    /// focus is gone with the box, and with nothing focused Ctrl+L, F5 and the buttons that dispatch an action
    /// would do nothing until a click. A box closed because the person went to another control (the address
    /// bar, a dialog) leaves the focus where they put it.
    fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        take_focus_back(&self.focus, &rename.state, window, cx);
    }

    /// Enter or leaving the box renames to what is typed; Escape cancels. Says it once, to the explorer's
    /// rename part ([`finish_rename_in`]), as the list's box does.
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
        finish_rename_in(&self.explorer, tab, finish, &typed, window, cx);
    }

    /// Ctrl+V: what was copied is often a title, which has things in it that no name can have.
    fn paste_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        let folders = self.explorer.read(cx).is_new_folder(&rename.path);
        let Some(name) = pasted_name(folders, cx) else {
            return;
        };
        cx.stop_propagation();
        if name.is_empty() {
            refuse_sign(window, cx);
        } else {
            rename.state.update(cx, |input, cx| input.replace(name, window, cx));
        }
    }

    /// F2: selects the next part of the name.
    fn select_next_part(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        rename.state.update(cx, |input, cx| {
            let part = next_name_part(&input.value(), rename.dir, &input.selected_range());
            input.set_selected_range(part, cx);
        });
    }

    /// Down or Up: puts a better name in the box. Without one the caret goes a line down or up.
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

    /// Tab or Shift+Tab: renames to what is typed and opens the box on the next or previous tile, in the order the
    /// grid shows. When the rename fails the box stays, with its error (the explorer's rename part).
    pub(super) fn step_rename(&mut self, step: Step, window: &Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.as_ref().filter(|rename| !rename.done) else {
            return;
        };
        let typed = rename.state.read(cx).value().to_string();
        let tab = self.explorer.read(cx).pane_tab_id(self.pane);
        step_rename_in(&self.explorer, tab, step, &typed, window, cx);
    }

    /// The box follows `Tab::renaming`: opened on the item it names (once the grid has its tile), closed when the
    /// tab stops renaming.
    pub(super) fn follow_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = self.explorer.read(cx);
        let Some(tab) = explorer.pane_tab(self.pane) else {
            return;
        };
        let current = self.rename.as_ref().map(|rename| rename.path.as_path());
        match tab.renaming.as_deref() {
            Some(path) if current != Some(path) => {
                // Another item than the box is for: that box is over (it had its say when it lost the keyboard).
                let Some(entry) = tab.rows.iter().find(|entry| entry.path == path) else {
                    return;
                };
                let (path, name, dir) = (entry.path.clone(), entry.name.clone(), entry.dir);
                self.start_rename(&path, &name, dir, window, cx);
            }
            None if current.is_some() => self.end_rename(window, cx),
            _ => {}
        }
    }

    /// The box, for the frame's tiles to draw on the item it is for.
    pub(super) fn rename_view(&self, cx: &mut Context<Self>) -> Option<RenameView> {
        let rename = self.rename.as_ref()?;
        Some(RenameView {
            path: rename.path.clone(),
            folders: self.explorer.read(cx).is_new_folder(&rename.path),
            state: rename.state.clone(),
            ideas: rename.ideas.clone(),
            on_finish: super::handler(cx, |this, finish: &Finish, window, cx| {
                this.finish_rename(*finish, window, cx);
            }),
            on_step: super::handler(cx, |this, step: &Step, window, cx| this.step_rename(*step, window, cx)),
            on_idea: super::handler(cx, |this, step: &Step, window, cx| this.step_idea(*step, window, cx)),
            on_part: super::handler(cx, |this, &(), _, cx| this.select_next_part(cx)),
            on_paste: super::handler(cx, |this, &(), window, cx| this.paste_name(window, cx)),
        })
    }

    /// Whether a rename box is open (it has its keys: the grid's own stay out of its way).
    pub(super) fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }
}

/// Takes the line breaks out of the box, keeping the caret where it was in the text.
fn drop_line_breaks(input: &Entity<TextareaState>, window: &mut Window, cx: &mut App) {
    input.update(cx, |input, cx| {
        let text = input.value().to_string();
        if !text.contains(['\n', '\r']) {
            return;
        }
        let caret = input.selected_range().end.min(text.len());
        let before = text
            .get(..caret)
            .map_or(0, |before| before.len() - without_line_breaks(before).len());
        input.set_value(without_line_breaks(&text), window, cx);
        let at = caret - before;
        input.set_selected_range(at..at, cx);
    });
}

/// The rename box as it sits in the tile, in place of the name: the input, named, with Escape and the invalid
/// characters handled. Its lines are where the name's were, and its border is around them: nothing in the tile moves for
/// it.
pub(super) fn box_element(view: &RenameView, t: &theme::Tokens) -> AnyElement {
    let (cancel, part, paste) = (view.on_finish.clone(), view.on_part.clone(), view.on_paste.clone());
    let (next, previous) = (view.on_step.clone(), view.on_step.clone());
    let (down, up, folders) = (view.on_idea.clone(), view.on_idea.clone(), view.folders);
    div()
        .key_context(RENAME_CONTEXT)
        .relative()
        .id("file-grid-rename")
        .test_support()
        .my(px(-1.))
        .w_full()
        .min_w_0()
        .flex_none()
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_color(t.ring)
        .bg(t.background)
        .text_size(theme::size::XS)
        .line_height(rems(1.))
        .text_center()
        // The tile under it takes presses and menus; the box keeps its own.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        // Enter is also passed on, and would run the grid's own Enter (open the item under the old name); so is
        // Backspace with nothing to delete, which would go back a folder. The box takes these keys and nothing
        // above it does.
        .on_action(|_: &OpenItem, _, _| {})
        .on_action(|_: &OpenInNewTab, _, _| {})
        .on_action(move |_: &Rename, window, cx| part(&(), window, cx))
        .on_action(|_: &Properties, _, _| {})
        .on_action(|_: &BackOrUp, _, _| {})
        .on_action(move |_: &RenameNext, window, cx| next(&Step::Next, window, cx))
        .on_action(move |_: &RenamePrevious, window, cx| previous(&Step::Previous, window, cx))
        .on_action(move |_: &NextIdea, window, cx| down(&Step::Next, window, cx))
        .on_action(move |_: &PreviousIdea, window, cx| up(&Step::Previous, window, cx))
        .capture_action(move |_: &Paste, window, cx| paste(&(), window, cx))
        .capture_key_down(move |event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            if keystroke.key == "escape" {
                cancel(&Finish::Cancel, window, cx);
                cx.stop_propagation();
            } else if refuses_in_name(keystroke, folders) {
                cx.stop_propagation();
                refuse_sign(window, cx);
            }
        })
        .child(
            Textarea::new(&view.state)
                .appearance(false)
                .bordered(false)
                .xsmall()
                // The name's, which is less than a text box has of its own.
                .line_height(rems(1.))
                .aria_label(t!("New name")),
        )
        .child(view.ideas.clone())
        .into_any_element()
}
