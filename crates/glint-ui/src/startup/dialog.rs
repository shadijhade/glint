//! The start and the end of a Glint that stands in for another program's file dialog (`--file-dialog`, see
//! `platform::file_dialog`). Its one window opens over the program, in the size the last one was left in, hidden until
//! its first folder is in. It ends with the dialog: when the dialog has its answer, is cancelled or left to Windows, or
//! goes on its own. What the window has of its own is the workspace's (`workspace::dialog`).
//!
//! The dialog stays invisible behind the window, and when this Glint ends without telling it anything, the main Glint
//! shows it again. So each way to end tells the dialog first, off the window's thread, as each call waits for the
//! program that asks. A copy or move that was started in the window and still runs keeps the window until it is done.

use super::{ask_before_quitting, copying, main_hwnd, main_window, main_workspace};
use crate::components::answer_bar::{AnswerBar, AnswerBarEvent, Done};
use crate::kit::prelude::*;
use crate::platform::{file_dialog, launch};
use crate::{core_bridge, explorer, persistence, state, theme};
use glint_core::file_dialog::{Asked, Dialog, Heard, Said, follow};
use glint_model::location::Location;
use glint_win::window::{Hwnd, Show, foreground};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// How long the dialog is left to take the keys that were typed into it before the window was up: they wait in its
/// queue behind what it is asked, which it answers first.
const TYPED_SETTLE: Duration = Duration::from_millis(60);

/// How far the end has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The window answers the dialog.
    Up,
    /// The dialog is done with, and the window stays until what was started in it is done.
    Waits,
    /// This Glint ends, once the dialog was told how it ends.
    Over,
}

/// The window that answers the dialog, as far as it has come.
struct Standing {
    stage: Stage,
    /// Whether the window was shown.
    shown: bool,
    /// Whether the dialog was told how it ends.
    told: bool,
    /// While it waits: what tells it that a copy or move ended.
    waits: Vec<Subscription>,
    /// The window of the program that the dialog belongs to.
    program: Option<Hwnd>,
}

impl Global for Standing {}

/// Starts the window that answers the dialog of `asked`, in place of the main window that [`super::start`] opens. Each
/// Glint answers one dialog, so this has nothing of the main window's services: the tray, the Jump List, later
/// launches.
pub(super) fn start(cx: &mut App, asked: Asked) {
    let dialog = asked.window;
    file_dialog::answer(cx, asked);
    cx.set_global(Standing {
        stage: Stage::Up,
        shown: false,
        told: false,
        waits: Vec::new(),
        program: dialog.owner(),
    });
    // The strip stands at the window's foot, where the notices stand in every other window.
    theme::set_notices_at(cx, theme::NoticesAt::Head);
    let (size, preview) =
        persistence::app(cx).map_or((None, false), |app| (app.file_dialogs.size, app.file_dialogs.preview));
    // As in the last one. This Glint writes no settings, and the main one keeps what it is told at the end.
    state::update(cx, |settings| settings.preview.show_preview_pane = preview);
    super::start_shared_services(cx, false, false);
    glint_core::startup::mark("services");
    if !super::open_main(cx, close_with_dialog) {
        return;
    }
    core_bridge::post_to_ui(move || {
        if let Some(window) = main_hwnd() {
            file_dialog::place(window, dialog, size);
        }
    });
    glint_core::startup::mark("window placed");
    if let Some(strip) = strip(cx) {
        cx.subscribe(&strip, |_, event: &AnswerBarEvent, cx| {
            if let AnswerBarEvent::Done(done) = event {
                finish(done.clone(), cx);
            }
        })
        .detach();
    }
    follow_dialog(cx, dialog);
    let first = file_dialog::first_folder(cx).map(|path| explorer::LaunchTarget { path, select: None });
    let first = explorer::explorer(cx).update(cx, |explorer, cx| {
        explorer.init_explorer(first.into_iter().collect(), cx)
    });
    glint_core::startup::mark("first folders asked for");
    // As the main window: once its first folder is in, or after a moment whatever is in it.
    cx.spawn(async move |cx| {
        first.await;
        cx.update(show);
    })
    .detach();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(super::SHOWN_EMPTY_AFTER).await;
        cx.update(show);
    })
    .detach();
}

/// The strip of the window.
fn strip(cx: &App) -> Option<Entity<AnswerBar>> {
    main_workspace(cx).and_then(|workspace| workspace.read(cx).answer_bar())
}

/// The window's stage. `None` in a Glint that answers no dialog.
fn stage(cx: &App) -> Option<Stage> {
    cx.try_global::<Standing>().map(|standing| standing.stage)
}

/// Shows the window over the program, with the keyboard, once. The dialog is told, and what was typed into it before
/// the window was up goes in the name box.
fn show(cx: &mut App) {
    if stage(cx) != Some(Stage::Up) || cx.global::<Standing>().shown {
        return;
    }
    cx.global_mut::<Standing>().shown = true;
    glint_core::startup::mark("window shown");
    core_bridge::post_to_ui(|| {
        if let Some(window) = main_hwnd() {
            launch::bring_forward(window);
        }
    });
    let Some(dialog) = file_dialog::asked(cx).map(|asked| asked.dialog.clone()) else {
        return;
    };
    cx.spawn(async move |cx| {
        let told = dialog.clone();
        cx.background_spawn(async move { told.say(&Said::Shown) }).await;
        cx.background_executor().timer(TYPED_SETTLE).await;
        let Some(stands) = cx.background_spawn(async move { dialog.stands() }).await else {
            return;
        };
        cx.update(|cx| {
            let (Some(window), Some(strip)) = (main_window(cx), strip(cx)) else {
                return;
            };
            window
                .update(cx, |_, window, cx| {
                    strip.update(cx, |strip, cx| strip.typed_before(&stands.name, window, cx));
                })
                .ok();
        });
    })
    .detach();
}

/// Hears what becomes of `dialog`: it ends the window when it has gone, and has the window come forward when the dialog
/// or its program is brought to the front, from the taskbar or by a click on the program.
fn follow_dialog(cx: &mut App, dialog: Hwnd) {
    let (tell, heard) = async_channel::unbounded();
    follow(dialog, move |heard| {
        // It fails only once the window has ended.
        let _ = tell.try_send(heard);
    });
    cx.spawn(async move |cx| {
        while let Ok(heard) = heard.recv().await {
            cx.update(|cx| match heard {
                Heard::InFront => {
                    if stage(cx) == Some(Stage::Up) && cx.global::<Standing>().shown {
                        core_bridge::post_to_ui(|| {
                            if let Some(window) = main_hwnd() {
                                launch::bring_forward(window);
                            }
                        });
                    }
                }
                Heard::Gone => {
                    let done = strip(cx).map_or(Done::Cancelled, |strip| strip.read(cx).ended());
                    finish(done, cx);
                }
            });
        }
    })
    .detach();
}

/// Ends the dialog as `done` says, once, and then this Glint. The window goes out of sight at once, unless a copy or
/// move that was started in it still runs: then it stays until that is done, and says so.
fn finish(done: Done, cx: &mut App) {
    if stage(cx) != Some(Stage::Up) {
        return;
    }
    let Some((window, dialog)) = file_dialog::asked(cx).map(|asked| (asked.window, asked.dialog.clone())) else {
        return;
    };
    let handed = match done {
        Done::Cancelled | Done::Answered { .. } => main_hwnd().map(|ours| {
            let program = cx.global::<Standing>().program;
            hand_front(ours, window, program)
        }),
        // It is seen again, and comes to the front itself.
        Done::Left { .. } => None,
    };
    let size = main_hwnd().and_then(file_dialog::size);
    let preview = state::settings(cx).preview.show_preview_pane;
    let files = match done {
        Done::Answered { .. } => strip(cx).map_or_else(Vec::new, |strip| strip.read(cx).given_files()),
        Done::Cancelled | Done::Left { .. } => Vec::new(),
    };
    cx.spawn(async move |cx| {
        if let Some(handed) = handed {
            // It fails only when the window's thread takes no more work, and then nothing was handed over.
            let _ = handed.recv().await;
        }
        cx.background_spawn(async move { tell(&*dialog, &done, &files, size, preview) })
            .await;
        cx.update(told);
    })
    .detach();
    if !copying(cx) {
        return over(cx);
    }
    cx.global_mut::<Standing>().stage = Stage::Waits;
    let mut waits = Vec::new();
    if let Some(explorer) = explorer::try_explorer(cx) {
        waits.push(cx.subscribe(&explorer, |_, _: &explorer::ExplorerEvent, cx| copies_ended(cx)));
    }
    if let Some(workspace) = main_workspace(cx) {
        let queue = workspace.read(cx).copy_queue().clone();
        waits.push(cx.observe(&queue, |_, cx| copies_ended(cx)));
    }
    cx.global_mut::<Standing>().waits = waits;
    if let Some(strip) = strip(cx) {
        strip.update(cx, AnswerBar::wait_to_close);
    }
}

/// Gives the front to the dialog at `dialog`, or to `program` once that has its answer, when `ours` has it. What it gives is
/// heard once that is done.
///
/// A dialog that goes while it is in front gives the front back to its program. When this window has it instead, Windows
/// looks for another one, and passes over a program whose window still waits for its dialog. A browser's does, as it
/// has another process show the dialog: whatever stood behind the browser came up in front of it (#224).
fn hand_front(ours: Hwnd, dialog: Hwnd, program: Option<Hwnd>) -> async_channel::Receiver<()> {
    let (tell, handed) = async_channel::bounded(1);
    core_bridge::post_to_ui(move || {
        if foreground() == Some(ours)
            && let Some(next) = next_in_front(dialog, program)
        {
            next.bring_to_front();
        }
        // It fails only once nobody waits for it.
        let _ = tell.try_send(());
    });
    handed
}

/// The window that comes to the front after the one that stands in for `dialog`, a dialog of `program`.
fn next_in_front(dialog: Hwnd, program: Option<Hwnd>) -> Option<Hwnd> {
    if dialog.is_visible() {
        return Some(dialog);
    }
    // The dialog has ended, and goes now or has gone: the front would be lost with it. The program may have opened the next
    // dialog by now.
    let program = program.filter(|program| program.is_visible())?;
    let last = program.last_in_front();
    Some(if last != dialog && last.is_visible() {
        last
    } else {
        program
    })
}

/// Tells `dialog` how it ends, and the main Glint what to remember of it: `size` is the window's at 100 %, and
/// `preview` whether it showed the preview. The `files` that its program opens or saves are noted for Recent, here and
/// not by the main Glint: every Glint writes that list.
fn tell(dialog: &dyn Dialog, done: &Done, files: &[PathBuf], size: Option<(u32, u32)>, preview: bool) {
    match done {
        Done::Answered { folder } => {
            if let Some(folder) = folder {
                dialog.say(&Said::Answered {
                    folder: Location::from_path(folder.clone()),
                });
            }
            glint_core::recent::used(files);
        }
        Done::Cancelled => dialog.cancel(),
        Done::Left { always } => {
            dialog.leave();
            if *always {
                dialog.say(&Said::LeaveProgram);
            }
        }
    }
    if let Some((width, height)) = size {
        dialog.say(&Said::Closes { width, height, preview });
    }
}

/// The dialog was told how it ends.
fn told(cx: &mut App) {
    let standing = cx.global_mut::<Standing>();
    standing.told = true;
    match standing.stage {
        Stage::Over => cx.quit(),
        Stage::Waits => {
            // The dialog it belonged to has gone. It is a window of its own now, with a button in the taskbar that shows
            // how far the copy is, behind the program that has the keyboard again.
            if let Some(window) = main_hwnd() {
                core_bridge::post_to_ui(move || {
                    window.show(Show::Hidden);
                    window.set_owner(None);
                    window.show(Show::Behind);
                });
            }
            copies_ended(cx);
        }
        Stage::Up => {}
    }
}

/// While the window waits: a copy or move may have ended.
fn copies_ended(cx: &mut App) {
    if stage(cx) == Some(Stage::Waits) && !copying(cx) {
        over(cx);
    }
}

/// This Glint ends: at once when the dialog was told how it ends, and else as soon as it was.
fn over(cx: &mut App) {
    let standing = cx.global_mut::<Standing>();
    standing.stage = Stage::Over;
    standing.waits.clear();
    let told = standing.told;
    if let Some(window) = main_hwnd() {
        core_bridge::post_to_ui(move || window.show(Show::Hidden));
    }
    if told {
        cx.quit();
    }
}

/// The window's close button and Alt+F4 cancel the dialog. Once the dialog is done with and the window waits for a
/// copy or move, closing asks first, as quitting Glint does.
fn close_with_dialog(window: &mut Window, cx: &mut App) {
    window.on_window_should_close(cx, |window, cx| {
        match stage(cx) {
            Some(Stage::Up) => finish(Done::Cancelled, cx),
            Some(Stage::Waits) => ask_before_quitting(window, cx, Rc::new(|_, cx| over(cx))),
            Some(Stage::Over) => {}
            None => return true,
        }
        false
    });
}

#[cfg(test)]
mod tests;
