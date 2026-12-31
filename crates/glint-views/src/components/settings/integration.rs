//! Settings → Windows: one switch that has Glint wherever Windows would show File Explorer, and the switches it stands
//! for: "Open in Glint" on File Explorer's right-click menu, opening folders here when they are double-clicked, and
//! Win+E. What other programs open has a switch of its own, which the one leaves alone. Core does the registry work
//! (verbs.rs). A portable copy has all of it only while it runs, on the PCs where it is turned on.

use super::SettingsView;
use super::backend::Backend;
use super::widgets::{self, bad};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_core::verbs::{Entries, Integration};
use glint_core::win_e::needs_glint_running;
use glint_model::store::Settings;
use std::sync::Arc;

/// The switches, divided like rows of the card they sit in.
pub struct FileExplorerRows {
    backend: Arc<dyn Backend>,
    state: Option<Integration>,
    working: bool,
}

impl FileExplorerRows {
    /// Reads how File Explorer is set up.
    pub fn new(backend: Arc<dyn Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let asked = backend.explorer_integration();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if let Ok(state) = answer {
                    this.state = Some(state);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        Self {
            backend,
            state: None,
            working: false,
        }
    }

    /// Whether this copy can change them, and which are on, as last read.
    #[must_use]
    pub fn flags(&self) -> (bool, Entries) {
        self.state
            .as_ref()
            .map_or_else(|| (false, Entries::default()), |s| (s.available, s.on))
    }

    /// Has them as `on` says, all together.
    pub fn change(&mut self, on: Entries, window: &mut Window, cx: &mut Context<Self>) {
        self.working = true;
        cx.notify();
        let asked = self.backend.set_explorer_integration(on);
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                match answer {
                    Ok(state) => this.state = Some(state),
                    Err(error) => bad(
                        window,
                        cx,
                        t!("Couldn't change File Explorer's settings"),
                        error.to_string(),
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl FileExplorerRows {
    /// Why this copy of Glint can't change File Explorer's settings.
    fn unavailable(&self) -> SharedString {
        if self.state.as_ref().is_some_and(|s| s.store) {
            t!(
                "Windows doesn't let apps from the Microsoft Store change File Explorer's settings. Glint's setup program, from glint.rafd.tech, can"
            )
        } else {
            t!("Needs Glint installed with its setup program or Scoop")
        }
    }
}

/// `hint` with `more` on a line of its own. It is there whether the switch is on or off: a row that grew as its switch is
/// pressed would move the switch away from under the pointer.
fn with_line(hint: &SharedString, more: &SharedString) -> SharedString {
    format!("{hint}\n{more}").into()
}

impl SettingsView {
    /// Whether Glint is wherever Windows and other programs would show File Explorer, and there from sign-in on, as the
    /// one switch leaves it.
    pub(super) fn is_main_explorer(&self, s: &Settings, cx: &App) -> bool {
        let (available, on) = self.integration.read(cx).flags();
        let there = s.startup.keep_in_tray && s.startup.start_with_windows;
        available && on.by_default && on.win_e && s.file_dialogs.on && there
    }

    /// The one switch.
    pub(super) fn main_explorer(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.integration.read(cx);
        let available = rows.flags().0;
        let hint = if available {
            let both = with_line(
                &t!(
                    "Folders and Win+E open here, other programs' Open and Save dialogs show Glint, and Glint waits in the tray from when you sign in"
                ),
                // For translators: “Quick search” is the page of Settings with the switches “Keep running in the tray” and
                // “Start with Windows”, which stay on.
                &t!(
                    "Turning it off leaves Glint in the tray and starting with Windows: Quick search has the switches for that."
                ),
            );
            if glint_core::portable::is_portable() {
                // For translators: about all that the page changes. A portable Glint goes from one PC to the next.
                with_line(
                    &both,
                    &t!(
                        "A portable Glint changes this PC only while it runs: File Explorer has everything back when it quits. Other PCs keep what you chose there."
                    ),
                )
            } else {
                both
            }
        } else {
            rows.unavailable()
        };
        let disabled = !available || rows.working;
        let row = widgets::switch_row(
            "main-explorer",
            t!("Use Glint as the main file explorer"),
            Some(hint),
            self.is_main_explorer(s, cx),
            disabled,
            widgets::toggler(cx, Self::take_over),
            t,
        );
        widgets::section("main-explorer", t!("In place of File Explorer"), None, vec![row], t)
    }

    /// Everything the switch stands for, on or off. Turned off, Glint stays in the tray as it was, and on File Explorer's
    /// menu if it is there.
    fn take_over(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.integration.update(cx, |rows, cx| {
            let was = rows.flags().1;
            let now = Entries {
                menu: on || was.menu,
                by_default: on,
                open: on && was.open,
                win_e: on,
            };
            rows.change(now, window, cx);
        });
        state::update(cx, |s| {
            s.file_dialogs.on = on;
            if on {
                s.startup.keep_in_tray = true;
                s.startup.start_with_windows = true;
            }
        });
    }
}

impl Render for FileExplorerRows {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let (available, was) = self.flags();
        let disabled = !available || self.working;
        let win_e_hint = if needs_glint_running() {
            t!(
                "While Glint is running, Win+E opens This PC here instead of File Explorer. To have it at any time, turn on Keep running in the tray and Start with Windows."
            )
        } else {
            t!(
                "Win+E opens This PC here instead of File Explorer. Turning it off, or uninstalling Glint, gives Win+E back to File Explorer."
            )
        };
        // Why they can't be changed is said once, by the switch for all of them.
        let hint = |text: SharedString| available.then_some(text);
        let rows = vec![
            widgets::switch_row(
                "file-explorer-menu",
                t!("Open in Glint from File Explorer"),
                hint(with_line(
                    &t!(
                        "On the right-click menu of folders, drives and empty space in a folder (Show more options on Windows 11)"
                    ),
                    // For translators: under “Open in Glint from File Explorer”, about the switches below it, such as “Open
                    // folders in Glint by default” and “Win+E opens Glint”.
                    &t!("Those below need it, and go off with it."),
                )),
                was.menu,
                disabled,
                widgets::toggler(cx, move |this, menu, window, cx| {
                    let on = if menu {
                        Entries { menu, ..was }
                    } else {
                        Entries::default()
                    };
                    this.change(on, window, cx);
                }),
                &t,
            ),
            widgets::switch_row(
                "file-explorer-default",
                t!("Open folders in Glint by default"),
                hint(t!(
                    "Double-clicking a folder in File Explorer or on the desktop opens it here. Drives, This PC, the Recycle Bin and libraries stay in File Explorer."
                )),
                was.by_default,
                disabled,
                widgets::toggler(cx, move |this, by_default, window, cx| {
                    let on = Entries {
                        menu: was.menu || by_default,
                        by_default,
                        open: was.open && by_default,
                        ..was
                    };
                    this.change(on, window, cx);
                }),
                &t,
            ),
            widgets::switch_row(
                "file-explorer-open",
                t!("Folders that programs open too"),
                hint(t!(
                    // For translators: “Open” is the entry on Windows' menu of a folder.
                    "Some programs ask Windows for a folder in a way that goes to File Explorer all the same. This brings those here. “Open” on a folder's own menu stays File Explorer's."
                )),
                was.open,
                disabled,
                widgets::toggler(cx, move |this, open, window, cx| {
                    let on = Entries {
                        menu: was.menu || open,
                        by_default: was.by_default || open,
                        open,
                        ..was
                    };
                    this.change(on, window, cx);
                }),
                &t,
            ),
            widgets::switch_row(
                "file-explorer-win-e",
                t!("Win+E opens Glint"),
                hint(win_e_hint),
                was.win_e,
                disabled,
                widgets::toggler(cx, move |this, win_e, window, cx| {
                    let on = Entries {
                        menu: was.menu || win_e,
                        win_e,
                        ..was
                    };
                    this.change(on, window, cx);
                }),
                &t,
            ),
        ];
        col().children(widgets::divided(rows, &t))
    }
}
