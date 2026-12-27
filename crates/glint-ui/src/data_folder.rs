//! Glint's data folder in the window: its rows in Settings → About ([`Row`]), the question where it goes ([`dialog`]),
//! and what a start says about it ([`tell`]): that it has changed, that it couldn't, or that it isn't there. The work
//! is [`glint_core::data_folder`]'s.

use crate::components::settings::widgets::{bad, good};
use crate::dialogs::action_run::{CoreError, Fut, prompted};
use crate::dialogs::{self, Choice, Question};
use crate::kit::breaks_at_folders;
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Options};
use crate::startup::start_again;
use crate::{core_bridge, persistence, t};
use glint_core::data_folder::{Error, Finished, Moves, Place, Plan, folder_of};
use glint_core::host::ipc::Channel;
use glint_core::remote::KeepError;
use glint_model::paths::into_text;
use glint_win::window::Hwnd;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

mod dialog;
mod row;

pub(crate) use row::Row;

/// What is asked of glint-core and of Windows, so tests give it a fake.
trait Source: Send + Sync {
    /// What is still to come of a move.
    fn moves(&self) -> Fut<Moves, Error>;
    /// A folder that the person picks, or None. `owner` is the window that asks for it.
    fn pick(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError>;
    /// What it is to have the data in the place `picked`.
    fn plan(&self, picked: Place) -> Fut<Plan, Error>;
    /// Copies the data to the place of `plan`, for the next start to use. `progress` hears the bytes, and `stop` ends
    /// it.
    fn copy(&self, plan: Plan, stop: Arc<AtomicBool>, progress: Channel<u64>) -> Fut<(), Error>;
    /// Has the next start use the data that is at `place`.
    fn use_data_at(&self, place: Place) -> Fut<(), Error>;
    /// Leaves the data where it is after all.
    fn call_off(&self) -> Fut<(), Error>;
    /// Takes the data away where it was before the last move.
    fn delete_left(&self) -> Fut<(), Error>;
    /// Has a portable copy's passwords stay on this PC, or not.
    fn keep_passwords(&self, keep: bool) -> Fut<(), KeepError>;
}

/// glint-core's functions and Windows' picker.
struct Core;

impl Source for Core {
    fn moves(&self) -> Fut<Moves, Error> {
        core_bridge::call(glint_core::data_folder::moves())
    }

    fn pick(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        let options = Options::new().title(t!("A folder for Glint's data")).owner(owner);
        prompted(pickers::open_folder(options))
    }

    fn plan(&self, picked: Place) -> Fut<Plan, Error> {
        core_bridge::call(glint_core::data_folder::plan(picked))
    }

    fn copy(&self, plan: Plan, stop: Arc<AtomicBool>, progress: Channel<u64>) -> Fut<(), Error> {
        core_bridge::call(glint_core::data_folder::copy(plan, stop, progress))
    }

    fn use_data_at(&self, place: Place) -> Fut<(), Error> {
        core_bridge::call(glint_core::data_folder::use_data_at(place))
    }

    fn call_off(&self) -> Fut<(), Error> {
        core_bridge::call(glint_core::data_folder::call_off())
    }

    fn delete_left(&self) -> Fut<(), Error> {
        core_bridge::call(glint_core::data_folder::delete_left())
    }

    fn keep_passwords(&self, keep: bool) -> Fut<(), KeepError> {
        core_bridge::call(glint_core::remote::keep_passwords(keep))
    }
}

/// A [`Source`] of the tests' own.
#[cfg(test)]
struct Shared(Arc<dyn Source>);

#[cfg(test)]
impl Global for Shared {}

#[cfg_attr(
    not(test),
    expect(unused_variables, reason = "only the tests put one of their own there")
)]
fn source(cx: &App) -> Arc<dyn Source> {
    #[cfg(test)]
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    Arc::new(Core)
}

/// The path of `place`, to be read.
fn path_of(place: &Place) -> String {
    folder_of(place).map(into_text).unwrap_or_default()
}

/// How long the notice stays that the data has another folder: there is something to read in it, and to decide.
const CHANGED_FOR: Duration = Duration::from_secs(20);

/// The notice that the data has another folder.
struct ChangedToast;

/// Says in the main window what this start did to the data folder, and asks what to do without it when it isn't there.
pub(crate) fn tell(window: &mut Window, cx: &mut App) {
    if let Some(finished) = glint_core::data_folder::finished_move() {
        window.push_notification(changed(finished), cx);
    }
    if persistence::unsaved(cx).contains(&persistence::Unsaved::Missing)
        && let Some(folder) = glint_core::data_folder::chosen()
    {
        ask_without(folder, window, cx);
    }
}

/// The notice of how a move ended. What it left behind can be deleted from there.
fn changed(finished: &Finished) -> Notification {
    if let Err(error) = &finished.result {
        return Notification::error(error.to_string())
            .title(t!("Glint's data folder is the same as before"))
            .autohide(false);
    }
    let folder = breaks_at_folders(path_of(&finished.to).into());
    let Some(left) = finished.left.clone() else {
        return Notification::success(t!("It is {folder} now.", folder = folder))
            .title(t!("Glint has another data folder"))
            .hide_after(CHANGED_FOR);
    };
    Notification::success(t!(
        "It is {folder} now. Glint doesn't use the old one any more.",
        folder = folder
    ))
    .title(t!("Glint has another data folder"))
    .id::<ChangedToast>()
    .action(move |_, _, _| {
        let left = left.clone();
        Button::new("delete-old-data")
            .label(t!("Delete the old one"))
            .on_click(move |_, window, cx| {
                window.remove_notification::<ChangedToast>(cx);
                delete_left(&left, |_, _| {}, window, cx);
            })
    })
    .hide_after(CHANGED_FOR)
}

/// Takes the data away that the last move left at `left`, and does `then` when it is gone. Asks first where Windows has
/// no Recycle Bin.
fn delete_left(left: &Place, then: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let path = path_of(left);
    let has_bin = !glint_core::recycle::has_no_bin(&path);
    let then = std::rc::Rc::new(then);
    let delete = move |window: &mut Window, cx: &mut App| {
        let (deleted, then) = (source(cx).delete_left(), then.clone());
        window
            .spawn(cx, async move |cx| {
                let deleted = deleted.await;
                cx.update(|window, cx| match deleted {
                    Ok(()) if has_bin => {
                        good(window, cx, t!("The old data is in the Recycle Bin"), None);
                        then(window, cx);
                    }
                    Ok(()) => {
                        good(window, cx, t!("The old data is deleted"), None);
                        then(window, cx);
                    }
                    Err(error) => bad(window, cx, t!("Couldn't delete the old data"), error.to_string()),
                })
                .ok();
            })
            .detach();
    };
    if has_bin {
        return delete(window, cx);
    }
    dialogs::confirm(
        window,
        cx,
        t!("Delete the old data?"),
        t!(
            "Glint's old data in {folder} is deleted for good. The data that it uses now stays.",
            folder = path
        ),
        t!("Delete"),
        Question::Danger,
        delete,
    );
}

/// The data is in `folder`, which isn't there: whether to look again, to use the usual folder, or to go on without any.
fn ask_without(folder: &Path, window: &mut Window, cx: &mut App) {
    let usual = |window: &mut Window, cx: &mut App| {
        let chosen = source(cx).use_data_at(Place::Usual);
        window
            .spawn(cx, async move |cx| {
                let chosen = chosen.await;
                cx.update(|window, cx| match chosen {
                    Ok(()) => start_again(window, cx),
                    Err(error) => bad(window, cx, t!("Couldn't change the data folder"), error.to_string()),
                })
                .ok();
            })
            .detach();
    };
    dialogs::choose(
        window,
        cx,
        t!("Glint can't find its data"),
        t!(
            "Your settings and everything else that Glint keeps are in {folder}. Connect its drive or server, then start Glint again. Without that folder, Glint has its default settings and saves nothing.",
            folder = into_text(folder)
        ),
        vec![
            Choice::leave("data-without", t!("Go on without it")),
            // For translators: a button. The usual folder is the one in the person's AppData folder, where Glint keeps
            // its data unless the person chose another one.
            Choice::new("data-usual", t!("Use the usual folder"), usual),
        ],
        Choice::new("data-again", t!("Start again"), start_again),
        Question::Plain,
    );
}

#[cfg(test)]
mod tests;
