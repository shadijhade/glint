//! Settings → About's rows about the data folder: where it is, what a move waits for, and what the last one left. A
//! portable copy has one more, for the passwords that aren't in it.

use super::dialog;
use super::{Moves, Place, Source, delete_left, path_of, source};
use crate::components::settings::widgets::{self, bad};
use crate::kit::prelude::*;
use crate::startup::start_again;
use crate::{explorer, persistence, t, theme};
use glint_core::data_folder::{can_change, chosen, is_missing};
use glint_core::portable;
use glint_core::remote::forgets_passwords;
use glint_model::location::Location;
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The rows. They say what [`glint_core::data_folder`] said when they were made, or after the last change here.
pub(crate) struct Row {
    source: Arc<dyn Source>,
    moves: Moves,
}

impl Row {
    /// The rows of this copy. None for the Microsoft Store's, whose folder is one that only it can see.
    pub(crate) fn of_this_copy(cx: &mut App) -> Option<Entity<Self>> {
        if glint_core::packaged() {
            return None;
        }
        let source = source(cx);
        Some(cx.new(|cx| {
            let mut row = Self {
                source,
                moves: Moves::default(),
            };
            row.look_again(cx);
            row
        }))
    }

    /// Asks what is still to come of a move.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        if !can_change() {
            return;
        }
        let asked = self.source.moves();
        cx.spawn(async move |this, cx| {
            // Without an answer there is nothing to say of it.
            let moves = asked.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.moves = moves;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks where the data goes.
    fn change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = dialog::open(self.source.clone(), window, cx);
        // It can have begun a move that waits for Glint to start again.
        cx.observe_release(&question, |this, _, cx| this.look_again(cx))
            .detach();
    }

    /// Leaves the data where it is after all.
    fn call_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let done = self.source.call_off();
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            this.update_in(cx, |this, window, cx| {
                if let Err(error) = done {
                    bad(window, cx, t!("Couldn't change the data folder"), error.to_string());
                }
                this.look_again(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The row that says where the data is, opens the folder and changes it.
    fn folder_row(t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let folder = match chosen() {
            Some(folder) => folder.to_path_buf(),
            None => glint_core::host::PathResolver.app_data_dir().ok()?,
        };
        let is_read_only = persistence::unsaved(cx).contains(&persistence::Unsaved::ReadOnly);
        // The path has a line of its own: it reads left to right in every language.
        let path = into_text(folder.clone());
        let hint = match Self::note(is_read_only) {
            Some(note) => format!("{path}\n{note}").into(),
            None => path.into(),
        };
        let change = can_change().then(|| {
            // For translators: a button beside the folder that Glint keeps its data in: chooses another folder for it.
            widgets::button("about-folder-change", t!("Change…"), None)
                .accessibility_label(t!("Change the data folder"))
                .on_click(cx.listener(|this, _, window, cx| this.change(window, cx)))
                .into_any_element()
        });
        // Where nothing can be written the folder may never have been made, so the one it would be in is opened.
        let shown = portable::folder()
            .filter(|_| is_read_only)
            .map_or(folder, Path::to_path_buf);
        let open = (!is_missing()).then(|| open_button("about-folder", t!("Open the data folder"), shown));
        let controls = change.into_iter().chain(open).collect();
        Some(widgets::setting_row(t!("Data folder"), Some(hint), controls, t))
    }

    /// What there is to know about the folder.
    fn note(is_read_only: bool) -> Option<SharedString> {
        if is_missing() {
            Some(t!("Glint didn't find it when it started, so nothing is saved now"))
        } else if is_read_only {
            Some(t!("Changes won't be saved"))
        } else if portable::is_portable() {
            Some(t!(
                "A portable Glint keeps everything here. To back it up or take it along, copy the folder Glint is in"
            ))
        } else if portable::mark_ignored() {
            Some(t!(
                "The .portable file beside Glint doesn't count, as an installer looks after this copy. The portable one is Glint-portable.zip, on GitHub"
            ))
        } else {
            None
        }
    }

    /// The switch of a portable copy that has its passwords stay on this PC.
    fn passwords_row(t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = || {
            widgets::switch_row(
                "keep-passwords",
                t!("Keep passwords on this PC"),
                // For translators: a switch of a portable Glint, whose folder can be on a USB stick. The passwords are
                // those of servers and plugins.
                Some(t!(
                    "They are in Windows Credential Manager, never in Glint's folder. With this off, Windows forgets them when you sign out"
                )),
                !forgets_passwords(),
                false,
                widgets::toggler(cx, Self::keep_passwords),
                t,
            )
        };
        portable::is_portable().then(row)
    }

    /// Has the passwords stay on this PC, or not.
    fn keep_passwords(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let done = self.source.keep_passwords(keep);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            this.update_in(cx, |_, window, cx| {
                if let Err(error) = done {
                    let title = t!("Couldn't change how long passwords are kept");
                    bad(window, cx, title, error.to_string());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The row of a move that the next start finishes.
    fn next_row(next: &Place, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let keep = widgets::quiet_button("about-folder-keep", t!("Keep the old one"))
            .on_click(cx.listener(|this, _, window, cx| this.call_off(window, cx)));
        let start = widgets::primary_button("about-folder-start", t!("Start again"), None)
            .on_click(|_, window, cx| start_again(window, cx));
        widgets::setting_row(
            t!("Glint has another data folder once it starts again"),
            Some(path_of(next).into()),
            vec![keep.into_any_element(), start.into_any_element()],
            t,
        )
    }

    /// The row of the folder that the last move left behind.
    fn left_row(left: &Place, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let place = left.clone();
        let delete = widgets::button("about-folder-delete", t!("Delete"), Some(IconName::Trash))
            .accessibility_label(t!("Delete the old data"))
            .on_click(move |_, window, cx| {
                let this = this.clone();
                let gone = move |_: &mut Window, cx: &mut App| {
                    // Settings can be closed by then.
                    this.update(cx, Self::look_again).ok();
                };
                delete_left(&place, gone, window, cx);
            });
        let path = path_of(left);
        let open = open_button("about-folder-old", t!("Open the old data folder"), PathBuf::from(&path));
        widgets::setting_row(
            t!("Old data folder"),
            Some(format!("{path}\n{}", t!("Glint doesn't use it any more")).into()),
            vec![delete.into_any_element(), open],
            t,
        )
    }
}

/// The button that closes Settings and shows `folder` in a tab of its own.
fn open_button(slot: &str, name: SharedString, folder: PathBuf) -> AnyElement {
    widgets::button(slot, t!("Open"), Some(IconName::FolderOpen))
        .accessibility_label(name)
        .on_click(move |_, window, cx| {
            window.close_dialog(cx);
            if let Some(tabs) = explorer::try_explorer(cx) {
                let folder = Location::from_path(&folder);
                tabs.update(cx, |tabs, cx| tabs.new_tab(Some(folder), cx));
            }
        })
        .into_any_element()
}

impl Render for Row {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mut rows: Vec<AnyElement> = Self::folder_row(&t, cx).into_iter().collect();
        rows.extend(self.moves.next.clone().map(|next| Self::next_row(&next, &t, cx)));
        rows.extend(self.moves.left.clone().map(|left| Self::left_row(&left, &t, cx)));
        rows.extend(Self::passwords_row(&t, cx));
        col().children(widgets::divided(rows, &t))
    }
}
