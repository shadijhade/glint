//! What the file operations tell the person: the explorer's [`OpNotice`]s as notifications (with an Undo button where
//! one is offered), the slow-work notice and the taskbar button while an operation runs ([`BusyEvent`]), the questions
//! asked before acting ([`Ask`]), and what archive work says ([`ArchiveNotice`]): its progress with a Stop button, what
//! it skipped, what it made; what the menus' other actions say ([`ActionNotice`]).
//!
//! The workspace calls these from its subscription to the explorer, with the main window at hand. The one
//! exception is [`service_update`]: start-up calls it once, after the first folders are open. [`kept`] says when a
//! change the person asked for, to what Glint keeps, wasn't made. [`undo`] words an Undo step wherever a sentence
//! names it. [`corner`] shows the notices of work that goes on, and closes others for Escape.

pub mod corner;
pub mod kept;
pub mod undo;

use crate::components::copy_queue::some_of;
use crate::components::keyed::keyed;
use crate::components::preview::quick_look;
use crate::components::settings::{Backend as _, CoreBackend, Fut as SettingsFut, IndexInfo};
use crate::components::status_bar::index::IndexError;
use crate::explorer::{
    self, ActionFailure, ActionNotice, ArchiveFailure, ArchiveNotice, Ask, BusyEvent, ClipboardMode, Doing, Explorer,
    Failing, FindNotice, JobKind, MoveItem, NewItem, OpNotice, OtherPane, PinState, Promise, RecycleAsk, SkippedVerb,
    Subject, TabId, Taken, UndoId, UndoWhat, Working,
};
use crate::kit::NotificationType;
use crate::kit::prelude::*;
use crate::platform::window_state::{self, ProgressState};
use crate::{actions, dialogs, i18n, t};
use glint_model::format::{format_count, plural, plural_sentence};
use glint_model::num::usize_from_u64;
use glint_model::paths::{Keeper, base_name, into_text};
use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The notification that offers Undo, keyed by its step. Each such offer is one, also a dialog's, so that all go once
/// Ctrl+Z has taken a step back.
pub(crate) struct UndoToast;
/// What undoing said (id "undone"): a newer one replaces it.
struct UndoneToast;
/// "Emptied the Recycle Bin" (id "emptied").
struct EmptiedToast;
/// The slow-work notice, keyed by the operation.
struct BusyToast;

/// How long a notice with a button stays, such as the Undo offer: 8 s, and longer while the pointer is on it.
pub const OFFER_FOR: Duration = Duration::from_secs(8);

/// What Do the rest offers (id "rest").
struct RestToast;

/// How long that offer is said: there are the names in the list to look at first. They stay after it.
const REST_OFFER_FOR: Duration = Duration::from_secs(15);

/// How long a notice stays that says why work failed or what it left out: there is more to read in it.
const FAILED_FOR: Duration = Duration::from_secs(10);

/// A folder's or file's name for a notice: its last part, or the whole path when it has none (a drive).
pub fn name_of(path: impl AsRef<OsStr>) -> String {
    let path = into_text(path.as_ref());
    match base_name(&path) {
        "" => path,
        name => name.to_string(),
    }
}

/// "3 items" (`plural(count, "item")`).
fn items(count: usize) -> String {
    plural(count, "item")
}

/// The notification of work that failed, which can have taken long. Whoever went to another window meanwhile finds it there
/// when they come back: then it stays until it is closed.
fn failed(note: Notification, window: &Window) -> Notification {
    if window.is_window_active() {
        note.hide_after(FAILED_FOR)
    } else {
        note.autohide(false)
    }
}

/// The notification that offers Undo for the step `undo`.
fn undo_offer(message: SharedString, undo: UndoId) -> Notification {
    Notification::success(message)
        .id1::<UndoToast>(usize_from_u64(undo.0))
        .action(move |_, _, _| {
            Button::new("undo").label(t!("Undo")).on_click(move |_, window, cx| {
                explorer::explorer(cx).update(cx, |e, cx| e.undo(Some(undo), cx).detach());
                window.remove_notification1::<UndoToast>(usize_from_u64(undo.0), cx);
            })
        })
        .hide_after(OFFER_FOR)
}

/// The notification of what was done, which offers Undo for the step `undo`. What nothing takes back is only told, as a copy
/// onto a phone.
fn done(message: SharedString, undo: Option<UndoId>) -> Notification {
    match undo {
        Some(undo) => undo_offer(message, undo),
        None => Notification::success(message).id::<UndoToast>(),
    }
}

/// The notification that the step `what` wasn't taken back. While the step can be tried `again`, a button does that.
fn undo_failed(what: &UndoWhat, message: String, again: Option<UndoId>) -> Notification {
    let failed = Notification::error(message)
        .title(undo::failed(what))
        .id::<UndoneToast>();
    let Some(step) = again else {
        return failed;
    };
    failed.action(move |_, _, _| {
        Button::new("undo-again")
            .label(t!("Try again"))
            .on_click(move |_, window, cx| {
                window.remove_notification::<UndoneToast>(cx);
                explorer::explorer(cx).update(cx, |e, cx| e.undo(Some(step), cx).detach());
            })
    })
}

/// Whose folders a list has that `keeper` alone changes: the title over [`kept_by`].
#[must_use]
pub fn list_of(keeper: Keeper<'_>) -> SharedString {
    match keeper {
        Keeper::Server(server) => t!("Shared by {server}", server = server),
        // For translators: {device} is a phone, a camera or a player that is plugged in. Its storages are the memory in it
        // and its cards.
        Keeper::Device(device) => t!("Storages of {device}", device = device),
    }
}

/// Why a folder in the list of `keeper` isn't renamed, moved or deleted here, and nothing is put beside it.
#[must_use]
pub fn kept_by(keeper: Keeper<'_>) -> SharedString {
    match keeper {
        Keeper::Server(server) => t!(
            "Shared folders are added, renamed and removed on {server} itself",
            server = server
        ),
        // For translators: {device} is a phone, a camera or a player that is plugged in.
        Keeper::Device(device) => t!(
            "Only what is inside the storages of {device} can be changed",
            device = device
        ),
    }
}

/// Why something isn't done with what is on `device`, where no program but Windows can reach it.
#[must_use]
pub fn not_on(device: &str) -> SharedString {
    // For translators: {device} is a phone, a camera or a player that is plugged in.
    t!("Not possible on {device}", device = device)
}

/// Why nothing can be made, renamed or deleted in an archive that files can be added to.
#[must_use]
pub fn only_added() -> SharedString {
    // For translators: said in a zip or a 7z that is open like a folder. Files can be put into it, and what is in it can't
    // be renamed, changed or deleted there.
    t!("Files can only be added here")
}

/// Why nothing can be copied into the other pane.
fn other_pane(why: OtherPane) -> SharedString {
    match why {
        OtherPane::ReadOnly => t!("Files can't go into the archive in the other pane: open a folder there first"),
        OtherPane::Closed => {
            t!("Windows keeps the other pane's folder closed: open another one there to copy into")
        }
        OtherPane::NoFolder => t!("Open a folder in the other pane first"),
        // For translators: after "Copy to “{folder}” in the other pane", for an item that is in that folder already.
        OtherPane::Same => t!("Already in the other pane's folder: open another one there first"),
    }
}

/// What is said of a queued copy or move of `count` items that was stopped.
fn stopped(kind: JobKind, count: usize, dest: &Path) -> SharedString {
    let (what, dest) = (items(count), name_of(dest));
    match kind {
        JobKind::Copy => t!("Stopped copying {what} to “{dest}”", what = what, dest = dest),
        JobKind::Move => t!("Stopped moving {what} to “{dest}”", what = what, dest = dest),
    }
}

/// What a paste into several folders at once made.
fn copied_into_each(count: usize) -> SharedString {
    // For translators: after "Paste into each selected folder": n counts the copies in all the folders together.
    plural_sentence(
        count,
        "Made {n} copy in the selected folders",
        "Made {n} copies in the selected folders",
        &[],
    )
    .into()
}

/// There is nothing to paste as files, and how there would be.
fn no_files_on_clipboard() -> Notification {
    let how = keyed("Copy or cut some first ({0}, {1}).", &[&actions::Copy, &actions::Cut]);
    Notification::info(how).title(t!("There are no files on the clipboard"))
}

/// Shows what an operation says. Call with the main window.
pub fn show(notice: &OpNotice, window: &mut Window, cx: &mut App) {
    let note = match notice {
        OpNotice::DismissUndo => {
            window.remove_notification::<UndoToast>(cx);
            return;
        }
        OpNotice::Copied { count, dest, undo } => {
            let message = t!("Copied {what} to “{dest}”", what = items(*count), dest = name_of(dest));
            done(message, *undo)
        }
        OpNotice::Stopped {
            kind,
            count,
            dest,
            undo,
        } => undo_offer(stopped(*kind, *count, dest), *undo).with_type(NotificationType::Info),
        OpNotice::Partly { did, of, dest, undo } => {
            undo_offer(some_of(*did, *of, &name_of(dest)), *undo).with_type(NotificationType::Info)
        }
        OpNotice::Synced { count, undo } => undo_offer(t!("Synced {what}", what = items(*count)), *undo),
        OpNotice::CopiedIntoEach { count, undo } => done(copied_into_each(*count), *undo),
        OpNotice::Moved { count, dest, undo } => {
            let message = t!("Moved {what} to “{dest}”", what = items(*count), dest = name_of(dest));
            done(message, *undo)
        }
        OpNotice::Renamed { to, undo } => {
            let message = t!("Renamed to “{name}”", name = name_of(to));
            undo_offer(message, *undo)
        }
        OpNotice::Recycled { count, undo } => {
            let message = t!("Moved {what} to the Recycle Bin", what = items(*count));
            let offer = undo_offer(message, *undo);
            // File after file is deleted in Quick Look, where Ctrl+Z takes back the ones before: a newer offer takes the
            // older one's place.
            if quick_look::is_open(window, cx) {
                offer.id::<UndoToast>()
            } else {
                offer
            }
        }
        OpNotice::Restored { count, undo } => undo_offer(t!("Restored {what}", what = items(*count)), *undo),
        OpNotice::Undid { what } => Notification::success(undo::undid(what)).id::<UndoneToast>(),
        OpNotice::UndoFailed { what, message, again } => undo_failed(what, message.clone(), *again),
        OpNotice::NothingToUndo => Notification::info(t!("Nothing to undo")).id::<UndoneToast>(),
        OpNotice::Redid { what, undo } => {
            // It may still say that the step was undone.
            window.remove_notification::<UndoneToast>(cx);
            // For translators: the title of a notice, once Redo (Ctrl+Y) has done again what Undo had taken back. The
            // line under it says what that was, as in "Moved 3 items".
            undo_offer(undo::done(what), *undo).title(t!("Done again"))
        }
        OpNotice::RedoFailed { message } => Notification::error(message.clone())
            // For translators: the title of an error, when Redo (Ctrl+Y) can't do again what Undo had taken back.
            .title(t!("Couldn't redo"))
            .id::<UndoneToast>(),
        // For translators: Redo (Ctrl+Y) was pressed, and Undo has taken nothing back that it could do again.
        OpNotice::NothingToRedo => Notification::info(t!("Nothing to redo")).id::<UndoneToast>(),
        OpNotice::OnClipboard { count, mode } => {
            let message = match mode {
                ClipboardMode::Cut => t!("Cut {what}", what = items(*count)),
                ClipboardMode::Copy => t!("Copied {what}", what = items(*count)),
            };
            // A 1.5 s notice: the kit's own autohide is short enough for it.
            Notification::success(message)
        }
        OpNotice::EmptiedBin => Notification::success(t!("Emptied the Recycle Bin")).id::<EmptiedToast>(),
        OpNotice::NoFilesOnClipboard => no_files_on_clipboard(),
        OpNotice::NothingToPaste => {
            Notification::info(t!("Copy files, a picture or text first, here or in another app."))
                .title(t!("Nothing to paste"))
        }
        OpNotice::PastedInto { made, dest } => Notification::success(t!(
            "Pasted “{made}” into “{dest}”",
            made = name_of(made),
            dest = name_of(dest)
        )),
        OpNotice::Linked { count, dest, undo } => {
            let message = t!(
                "Linked {what} into “{dest}”",
                what = items(*count),
                dest = name_of(dest)
            );
            match undo {
                Some(undo) => undo_offer(message, *undo),
                None => Notification::success(message),
            }
        }
        OpNotice::Basketed { added: 0, .. } => Notification::info(t!("Nothing new to add to the basket")),
        OpNotice::Basketed { added, total } => Notification::success(t!(
            "Added {what} to the basket ({total} in it)",
            what = items(*added),
            total = format_count(*total)
        )),
        OpNotice::AppIsMakingIt { kind } => Notification::info(t!("It shows here once it's made."))
            .title(t!("Your {kind} app is making it", kind = kind.clone())),
        OpNotice::InvalidName => {
            Notification::error(t!("A name can't contain any of these characters: \\ / : * ? \" < > |"))
        }
        OpNotice::OtherPane(why) => Notification::info(other_pane(*why)),
        OpNotice::QueueErrors {
            kind,
            not_done,
            marks_left,
            detail,
        } => failed(queue_errors(*kind, *not_done, *marks_left, detail), window),
        OpNotice::Failed { what, message } => failed(Notification::error(message.clone()).title(failing(what)), window),
    };
    window.push_notification(note, cx);
}

/// What a queued job couldn't do: an error when items didn't go, a warning when every item went and only marks stayed
/// behind.
fn queue_errors(kind: JobKind, not_done: usize, marks_left: usize, detail: &str) -> Notification {
    let title = queue_failures(kind, not_done, marks_left);
    if not_done == 0 {
        Notification::warning(detail.to_owned()).title(title)
    } else {
        Notification::error(detail.to_owned()).title(title)
    }
}

/// The title of what a queued job couldn't do: the items that didn't go, or when every item went, those whose marks
/// stayed behind.
fn queue_failures(kind: JobKind, not_done: usize, marks_left: usize) -> SharedString {
    match (kind, not_done) {
        (_, 0) => plural_sentence(
            marks_left,
            "The marks of {n} item didn't come along",
            "The marks of {n} items didn't come along",
            &[],
        )
        .into(),
        (JobKind::Move, _) => plural_sentence(not_done, "{n} item didn't move", "{n} items didn't move", &[]).into(),
        (JobKind::Copy, _) => plural_sentence(not_done, "{n} item didn't copy", "{n} items didn't copy", &[]).into(),
    }
}

/// The error toasts' titles.
fn failing(what: &Failing) -> SharedString {
    match what {
        Failing::CopyOrMove { kind, count } => match kind {
            JobKind::Copy => t!("Couldn't copy {what}", what = items(*count)),
            JobKind::Move => t!("Couldn't move {what}", what = items(*count)),
        },
        Failing::Delete => t!("Couldn't delete"),
        Failing::DeleteItems { count } => t!("Couldn't delete {what}", what = items(*count)),
        Failing::Restore => t!("Couldn't restore"),
        Failing::Rename { name } => t!("Couldn't rename “{name}”", name = name.clone()),
        Failing::Create(NewItem::Folder) => t!("Couldn't create a folder"),
        Failing::Create(NewItem::File) => t!("Couldn't create a file"),
        Failing::MakeNew { kind } => t!("Couldn't make a new {kind}", kind = kind.clone()),
        Failing::EmptyBin => t!("Couldn't empty the Recycle Bin"),
        Failing::Queue(JobKind::Move) => t!("Couldn't queue the move"),
        Failing::Queue(JobKind::Copy) => t!("Couldn't queue the copy"),
        Failing::Clipboard => t!("Couldn't use the clipboard"),
        Failing::ReadClipboard => t!("Couldn't read the clipboard"),
        Failing::Paste => t!("Couldn't paste"),
        Failing::Link => t!("Couldn't paste as a link"),
        Failing::LinkItems { count } => t!("Couldn't link {what}", what = items(*count)),
    }
}

/// The slow-work notice comes and goes, and the taskbar button with it.
pub fn busy(event: &BusyEvent, window: &mut Window, cx: &mut App) {
    match event {
        BusyEvent::Shown { id, what } => {
            let message = match what {
                Working::Copying(count) => t!("Copying {what}…", what = items(*count)),
                Working::Moving(count) => t!("Moving {what}…", what = items(*count)),
                Working::Deleting(count) => t!("Deleting {what}…", what = items(*count)),
                Working::Restoring(count) => t!("Restoring {what}…", what = items(*count)),
                Working::Undoing(Some(what)) => undo::undoing(what),
                // For translators: shown when Undo (Ctrl+Z) was pressed again and waits for the one before it to end.
                Working::Undoing(None) => t!("Undoing…"),
                // For translators: shown while Redo (Ctrl+Y) does again what Undo had taken back, when that takes a
                // while.
                Working::Redoing => t!("Redoing…"),
            };
            let note = Notification::info(message).id1::<BusyToast>(usize_from_u64(*id));
            corner::show_under_way(note, window, cx);
            window_state::taskbar_progress(window, ProgressState::Indeterminate, None, None);
        }
        BusyEvent::Ended { id, was_shown, idle } => {
            if *was_shown {
                window.remove_notification1::<BusyToast>(usize_from_u64(*id), cx);
            }
            if *idle {
                window_state::taskbar_progress(window, ProgressState::None, None, None);
            }
        }
    }
}

/// Asks before acting, and acts on the answer.
pub fn ask(question: &Ask, window: &mut Window, cx: &mut App) {
    let (title, purge) = match question {
        Ask::Purge(purge) => (t!("Delete for good"), purge),
        Ask::TooBig(purge) => (t!("Too big for the Recycle Bin"), purge),
        Ask::Taken(items) => return ask_taken(items, window, cx),
        Ask::Recycle(going) => return ask_recycle(going, window, cx),
    };
    let one = match purge.names.as_slice() {
        [one] => Some(one.as_str()),
        _ => None,
    };
    let message = for_good_question(one, &items(purge.paths.len()));
    let purge = purge.clone();
    dialogs::confirm(
        window,
        cx,
        title,
        message,
        t!("Delete"),
        dialogs::Question::Danger,
        move |_, cx| {
            let purge = purge.clone();
            explorer::explorer(cx).update(cx, |explorer, cx| explorer.confirm_purge(purge, cx).detach());
        },
    );
}

/// Asks whether to delete for good: what has the name `one` when there is a single item, and else `what`, which says how
/// many.
pub(crate) fn for_good_question(one: Option<&str>, what: &str) -> SharedString {
    match one {
        Some(name) => t!(
            "Delete “{name}” for good? It can't be restored afterwards.",
            name = name
        ),
        None => t!(
            "Delete {what} for good? They can't be restored afterwards.",
            what = what
        ),
    }
}

/// Asks whether items go to the Recycle Bin. Ctrl+Z brings them back, so Enter is yes, as in File Explorer.
fn ask_recycle(going: &RecycleAsk, window: &mut Window, cx: &mut App) {
    let what = match going.count {
        1 => i18n::quoted(&going.name),
        count => items(count),
    };
    let yes = going.yes.clone();
    dialogs::confirm(
        window,
        cx,
        t!("Move to the Recycle Bin"),
        t!("Move {what} to the Recycle Bin?", what = what),
        t!("Move"),
        dialogs::Question::Plain,
        move |_, _| yes.say(),
    );
}

/// Asks what to do with `items`, whose names are taken where they go back to from the Recycle Bin.
fn ask_taken(items: &[MoveItem], window: &mut Window, cx: &mut App) {
    /// How many are named. The others are counted.
    const NAMED: usize = 3;
    let names: Vec<String> = items.iter().take(NAMED).map(|item| into_text(&item.name)).collect();
    let (message, skip, replace) = match names.as_slice() {
        [one] => (
            t!(
                "“{name}” is there already. If you replace it, the one there goes to the Recycle Bin.",
                name = one
            ),
            t!("Skip it"),
            t!("Replace it"),
        ),
        _ => (
            t!(
                "{names} are there already. If you replace them, the ones there go to the Recycle Bin.",
                names = listed(&names, items.len() - names.len())
            ),
            t!("Skip them"),
            t!("Replace them"),
        ),
    };
    let restore = |id, label, taken| {
        let items = items.to_vec();
        dialogs::Choice::new(id, label, move |_, cx| {
            let items = items.clone();
            explorer::explorer(cx).update(cx, |_, cx| Explorer::restore_items(items, taken, cx).detach());
        })
    };
    dialogs::choose(
        window,
        cx,
        t!("Restore"),
        message,
        vec![
            dialogs::Choice::leave("taken-skip", skip),
            restore("taken-both", t!("Keep both"), Taken::KeepBoth),
        ],
        restore("taken-replace", replace, Taken::Replace),
        dialogs::Question::Plain,
    );
}

/// Says what Do the rest offers in `tab`, with a button that takes the offer; once nothing is offered there, the notice
/// goes. Call with the main window, each time the explorer says the offer changed.
pub fn rest(tab: TabId, window: &mut Window, cx: &mut App) {
    let offered = explorer::explorer(cx)
        .read(cx)
        .rest_of(tab)
        .map(|offer| offer.names.len());
    let Some(count) = offered else {
        window.remove_notification::<RestToast>(cx);
        return;
    };
    // For translators: asked once two files were renamed by hand in the same way. {n} is how many other files the same
    // change fits. The list shows the name each of them would get.
    let message = plural_sentence(
        count,
        "Rename {n} more item the same way?",
        "Rename {n} more items the same way?",
        &[],
    );
    let offer = Notification::info(message)
        .id::<RestToast>()
        .action(move |_, _, _| {
            Button::new("do-the-rest")
                .label(keyed("Rename ({0})", &[&actions::DoTheRest]))
                .on_click(move |_, window, cx| {
                    window.remove_notification::<RestToast>(cx);
                    dialogs::batch_rename::do_the_rest(tab, window, cx);
                })
        })
        .hide_after(REST_OFFER_FOR);
    window.push_notification(offer, cx);
}

/// The instant-search offer, kept up for 15 s.
struct OfferToast;

/// What searching tells the person. The instant-search offer is made once ever, remembered in the saved state.
pub fn find(notice: &FindNotice, window: &mut Window, cx: &mut App) {
    match notice {
        FindNotice::NothingBelowRecycleBin => window.push_notification(
            Notification::info(t!("What you type already narrows what's shown in it."))
                .title(t!("Nothing to search below the Recycle Bin")),
            cx,
        ),
        FindNotice::NothingBelowDevice { device } => window.push_notification(
            Notification::info(t!("What you type already narrows what's shown in it."))
                // For translators: the device is a phone, a camera or a player that is plugged in.
                .title(t!("Folders on {device} can't be searched", device = device)),
            cx,
        ),
        FindNotice::OfferInstantSearch => {
            if !crate::persistence::first_notice(cx, "offer-instant-search", "1") {
                return;
            }
            let offer = Notification::info(t!(
                "It reads each drive's file table once and keeps up with every change. \
                 Windows asks for administrator approval."
            ))
            .title(t!("Instant search finds names in milliseconds"))
            .id::<OfferToast>()
            .action(|_, _, _| {
                Button::new("turn-on-instant-search")
                    .label(t!("Turn on"))
                    .on_click(|_, window, cx| {
                        window.remove_notification::<OfferToast>(cx);
                        crate::components::status_bar::index::turn_on(window, cx).detach();
                    })
            })
            .hide_after(Duration::from_secs(15));
            window.push_notification(offer, cx);
        }
    }
}

/// "Updating instant search…", while the service takes its new build.
struct ServiceToast;
/// The offer to update the service with administrator approval.
struct ServiceOfferToast;

/// How long the update offer stays: 15 s.
const SERVICE_OFFER_FOR: Duration = Duration::from_secs(15);

/// What the service's update asks of glint-core: where it stands, the quiet update, and the update with
/// administrator approval. The app uses [`ServiceSource::core`]; tests put their own in a global
/// (`init_service_with`).
#[derive(Clone)]
pub struct ServiceSource {
    /// How the service does (`index_status`).
    pub status: Arc<dyn Fn() -> SettingsFut<IndexInfo, IndexError> + Send + Sync>,
    /// Updates it without administrator approval (`index_update`); fails with why not.
    pub update: Arc<dyn Fn() -> SettingsFut<IndexInfo, IndexError> + Send + Sync>,
    /// Updates it after Windows asks for administrator approval (`index_enable`).
    pub enable: Arc<dyn Fn() -> SettingsFut<IndexInfo, IndexError> + Send + Sync>,
}

impl ServiceSource {
    /// glint-core's, through the app's handle (Settings' own calls).
    #[must_use]
    pub fn core(app: glint_core::host::AppHandle) -> ServiceSource {
        let backend = Arc::new(CoreBackend::new(app));
        let (a, b, c) = (backend.clone(), backend.clone(), backend);
        ServiceSource {
            status: Arc::new(move || a.index_status()),
            update: Arc::new(move || b.index_update()),
            enable: Arc::new(move || c.index_enable()),
        }
    }
}

struct SharedService(ServiceSource);

impl Global for SharedService {}

/// The update has been looked at in this run.
struct ServiceChecked;

impl Global for ServiceChecked {}

/// Makes the service update read from `source` instead of glint-core (tests).
#[cfg(test)]
pub fn init_service_with(cx: &mut App, source: ServiceSource) {
    cx.set_global(SharedService(source));
}

fn service_source(cx: &App) -> Option<ServiceSource> {
    if let Some(shared) = cx.try_global::<SharedService>() {
        return Some(shared.0.clone());
    }
    let core = cx.try_global::<crate::core_bridge::Core>()?;
    Some(ServiceSource::core(core.app.clone()))
}

fn show_updating_service(window: &mut Window, cx: &mut App) {
    let note = Notification::info(t!("Updating instant search…")).id::<ServiceToast>();
    corner::show_under_way(note, window, cx);
}

/// After the app updates, its service follows: once per run, if the service runs an older build than the app, it takes
/// the one that ships with the app by itself when it can (from after 0.9, and when the build has the release's
/// signature for it), with "Updating instant search…" while it does and "Instant search is updated" after. Otherwise it
/// keeps running the version it had, and a notice offers the update with administrator approval, once per app version
/// (remembered in the saved state). A portable copy leaves the service to the installed Glint that turned it on. Nothing
/// waits on the UI thread.
pub fn service_update(window: &mut Window, cx: &mut App) {
    // The main process looks after the service; a secondary window would offer the same update twice.
    if crate::platform::secondary::is_secondary() || cx.has_global::<ServiceChecked>() {
        return;
    }
    if !glint_core::index::can_change() {
        return;
    }
    let Some(source) = service_source(cx) else {
        return;
    };
    cx.set_global(ServiceChecked);
    window
        .spawn(cx, async move |cx| {
            let Ok(info) = (source.status)().await else {
                return;
            };
            if !info.outdated() {
                return;
            }
            if cx.update(show_updating_service).is_err() {
                return;
            }
            let quiet = (source.update)().await;
            cx.update(|window, cx| {
                window.remove_notification::<ServiceToast>(cx);
                match quiet {
                    Ok(now) => {
                        let version = now.version.clone().unwrap_or_else(|| now.app_version.clone());
                        window.push_notification(service_updated(&version), cx);
                    }
                    Err(_) => {
                        if crate::persistence::first_notice(cx, "service-update-notice", &info.app_version) {
                            offer_service_update(info.version.as_deref().unwrap_or_default(), window, cx);
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
}

fn service_updated(version: &str) -> Notification {
    Notification::success(t!(
        "Its service now runs version {version}.",
        version = version.to_string()
    ))
    .title(t!("Instant search is updated"))
}

/// "Instant search has an update", with the button that asks Windows for administrator approval.
fn offer_service_update(version: &str, window: &mut Window, cx: &mut App) {
    let offer = Notification::info(t!(
        "Its service is still version {version}. Updating it asks for administrator approval this time.",
        version = version.to_string()
    ))
    .title(t!("Instant search has an update"))
    .id::<ServiceOfferToast>()
    .action(|_, _, _| {
        Button::new("update-instant-search")
            .label(t!("Update"))
            .on_click(|_, window, cx| {
                window.remove_notification::<ServiceOfferToast>(cx);
                update_instant_search(window, cx);
            })
    })
    .hide_after(SERVICE_OFFER_FOR);
    window.push_notification(offer, cx);
}

/// Updates the service after Windows asks for administrator approval (the offer's Update button), and says how it went;
/// declining the prompt says nothing.
pub fn update_instant_search(window: &mut Window, cx: &mut App) {
    let Some(source) = service_source(cx) else {
        return;
    };
    show_updating_service(window, cx);
    window
        .spawn(cx, async move |cx| {
            let result = (source.enable)().await;
            cx.update(|window, cx| {
                window.remove_notification::<ServiceToast>(cx);
                match result {
                    Ok(now) => window.push_notification(service_updated(&now.app_version), cx),
                    Err(IndexError::Cancelled) => {}
                    Err(reason) => window.push_notification(
                        Notification::error(reason.to_string()).title(t!("Couldn't update instant search")),
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
}

/// Archive work's notice, keyed by the job.
struct ArchiveToast;
/// "Ready to drag" (id "drag-ready").
struct DragReadyToast;
/// What archive work skipped (one at a time: a newer one replaces it).
struct SkippedToast;

/// What archive work is doing, as its notice says it ("Extracting “photos.zip”"): one sentence for one item, the
/// quotes in it, and another for several.
fn doing(what: &Doing) -> SharedString {
    match what {
        Doing::Compressing(Subject::One(name)) => t!("Compressing “{name}”", name = name),
        Doing::Compressing(Subject::Many(count)) => t!("Compressing {what}", what = items(*count)),
        Doing::AddingTo {
            what: Subject::One(name),
            archive,
        } => t!("Adding “{name}” to “{archive}”", name = name, archive = archive),
        Doing::AddingTo {
            what: Subject::Many(count),
            archive,
        } => t!("Adding {what} to “{archive}”", what = items(*count), archive = archive),
        Doing::Extracting(Subject::One(name)) | Doing::ExtractingFile(name) => t!("Extracting “{name}”", name = name),
        Doing::Extracting(Subject::Many(count)) => t!("Extracting {what}", what = items(*count)),
        Doing::ExtractingFromArchive(Subject::One(name)) => {
            t!("Extracting “{name}” from the archive", name = name)
        }
        Doing::ExtractingFromArchive(Subject::Many(count)) => {
            t!("Extracting {what} from the archive", what = items(*count))
        }
        // For translators: files that were copied in Outlook or in a Remote Desktop window, before they are pasted.
        Doing::Fetching(Promise::Copied) => t!("Getting the copied files"),
        // For translators: a picture that was dragged out of a web page, or a mail's attachments, before they are copied.
        Doing::Fetching(Promise::Dropped) => t!("Getting the dropped files"),
        Doing::Mounting(name) => t!("Mounting “{name}”", name = name),
        Doing::CopyingOut(Subject::One(name)) => t!("Copying out “{name}”", name = name),
        Doing::CopyingOut(Subject::Many(count)) => t!("Copying out {what}", what = items(*count)),
    }
}

/// The title of failed archive work: one sentence for one item, the quotes in it, and another for several.
fn failed_title(what: &ArchiveFailure) -> SharedString {
    match what {
        ArchiveFailure::Compress(Subject::One(name)) => t!("Couldn't compress “{name}”", name = name),
        ArchiveFailure::Compress(Subject::Many(count)) => t!("Couldn't compress {what}", what = items(*count)),
        ArchiveFailure::AddTo {
            what: Subject::One(name),
            archive,
        } => t!("Couldn't add “{name}” to “{archive}”", name = name, archive = archive),
        ArchiveFailure::AddTo {
            what: Subject::Many(count),
            archive,
        } => t!(
            "Couldn't add {what} to “{archive}”",
            what = items(*count),
            archive = archive
        ),
        ArchiveFailure::Extract(Subject::One(name)) => t!("Couldn't extract “{name}”", name = name),
        ArchiveFailure::Extract(Subject::Many(count)) => t!("Couldn't extract {what}", what = items(*count)),
        ArchiveFailure::CopyOut(Subject::One(name)) => t!("Couldn't copy out “{name}”", name = name),
        ArchiveFailure::CopyOut(Subject::Many(count)) => t!("Couldn't copy out {what}", what = items(*count)),
        ArchiveFailure::Paste => t!("Couldn't paste"),
        ArchiveFailure::Drop => t!("Couldn't copy the dropped files"),
        ArchiveFailure::Drag => t!("Couldn't drag these items"),
        ArchiveFailure::Mount(name) => t!("Couldn't mount “{name}”", name = name),
    }
}

/// What a finished Compress to says.
fn compressed(what: &Subject, zip: &Path) -> SharedString {
    match what {
        Subject::One(name) => t!("Compressed “{name}” into “{zip}”", name = name, zip = name_of(zip)),
        Subject::Many(count) => t!(
            "Compressed {what} into “{zip}”",
            what = items(*count),
            zip = name_of(zip)
        ),
    }
}

/// What a finished Pack archive says where the archive isn't shown.
fn added(what: &Subject, archive: &Path) -> SharedString {
    // The archive's name is only shown.
    let archive = into_text(archive.file_name().unwrap_or_default());
    match what {
        Subject::One(name) => t!("Added “{name}” to “{archive}”", name = name, archive = archive),
        Subject::Many(count) => t!("Added {what} to “{archive}”", what = items(*count), archive = archive),
    }
}

/// What is said once the originals of what `archive` holds are gone.
fn moved_into(what: &Subject, archive: &Path) -> SharedString {
    match what {
        Subject::One(name) => t!(
            "Moved “{name}” into “{archive}”",
            name = name,
            archive = name_of(archive)
        ),
        Subject::Many(count) => t!(
            "Moved {what} into “{archive}”",
            what = items(*count),
            archive = name_of(archive)
        ),
    }
}

/// The warning that originals which were to go are still there, as `archive` doesn't hold them whole.
fn stayed(what: &Subject, archive: &Path) -> Notification {
    let title = match what {
        // For translators: the file was to be deleted, as it is in an archive now. It wasn't.
        Subject::One(name) => t!("“{name}” stays where it is", name = name),
        // For translators: {what} is such as "3 items". They were to be deleted, as they are in an archive now. They weren't.
        Subject::Many(count) => t!("{what} stay where they are", what = items(*count)),
    };
    // For translators: {archive} is the name of an archive, such as "photos.zip". "It" is the file, the folder or the items
    // that the title names.
    let why = t!(
        "“{archive}” doesn't hold all of it as it is now",
        archive = name_of(archive)
    );
    Notification::warning(why).title(title)
}

/// The work notice: "Extracting “a.zip”…" or "… 40%", with Stop where the work can stop.
fn working(id: u64, what: &Doing, percent: Option<u8>) -> Notification {
    let message = match percent {
        Some(percent) => t!("{doing}… {percent}%", doing = doing(what), percent = percent),
        None => t!("{doing}…", doing = doing(what)),
    };
    let note = Notification::info(message).id1::<ArchiveToast>(usize_from_u64(id));
    if !what.stoppable() {
        return note;
    }
    note.action(move |_, _, _| {
        Button::new(("stop-archive-work", usize_from_u64(id)))
            .label(t!("Stop"))
            .on_click(move |_, _, cx| {
                explorer::explorer(cx).update(cx, |e, _| e.stop_archive_work(id));
            })
    })
}

/// What archive work says: its progress (with the taskbar button), what it skipped, what it made, why it failed.
pub fn archive(notice: &ArchiveNotice, window: &mut Window, cx: &mut App) {
    match notice {
        ArchiveNotice::Shown { id, doing, percent } => {
            corner::show_under_way(working(*id, doing, *percent), window, cx);
            window_state::taskbar_progress(window, ProgressState::Indeterminate, None, None);
        }
        ArchiveNotice::Progress {
            id,
            doing,
            percent,
            done,
            total,
            shown,
        } => {
            if *total == 0 {
                window_state::taskbar_progress(window, ProgressState::Indeterminate, None, None);
            } else {
                window_state::taskbar_progress(window, ProgressState::Normal, Some(*done), Some(*total));
            }
            if *shown {
                corner::show_under_way(working(*id, doing, Some(*percent)), window, cx);
            }
        }
        ArchiveNotice::Ended { id, was_shown, idle } => {
            if *was_shown {
                window.remove_notification1::<ArchiveToast>(usize_from_u64(*id), cx);
            }
            if *idle {
                window_state::taskbar_progress(window, ProgressState::None, None, None);
            }
        }
        ArchiveNotice::Skipped {
            count,
            names,
            more,
            reason,
            verb,
        } => skipped(*count, names, *more, reason, *verb, window, cx),
        ArchiveNotice::Failed { what, message } => {
            let note = failed(Notification::error(message.clone()).title(failed_title(what)), window);
            window.push_notification(note, cx);
        }
        ArchiveNotice::Compressed { what, zip } => {
            window.push_notification(Notification::success(compressed(what, zip)), cx);
        }
        ArchiveNotice::Added { what, archive } => {
            window.push_notification(Notification::success(added(what, archive)), cx);
        }
        ArchiveNotice::Moved { what, archive, undo } => {
            window.push_notification(done(moved_into(what, archive), *undo), cx);
        }
        ArchiveNotice::Stayed { what, archive } => {
            window.push_notification(failed(stayed(what, archive), window), cx);
        }
        ArchiveNotice::Extracted { archive, folder, file } => extracted(archive, folder, *file, window, cx),
        ArchiveNotice::ReadyToDrag => window.push_notification(
            Notification::info(t!("They took a moment to extract: drag them again."))
                .title(t!("Ready to drag"))
                .id::<DragReadyToast>(),
            cx,
        ),
        ArchiveNotice::Mounted { name, drive } => window.push_notification(
            Notification::success(match drive {
                Some(drive) => t!(
                    "Mounted “{name}” as {drive}",
                    name = name.clone(),
                    drive = drive.clone()
                ),
                None => t!("Mounted “{name}”", name = name.clone()),
            }),
            cx,
        ),
    }
}

/// What an archive step skipped: a warning that lists the names and stays for 10 s.
fn skipped(
    count: usize,
    names: &[String],
    more: usize,
    reason: &str,
    verb: SkippedVerb,
    window: &mut Window,
    cx: &mut App,
) {
    let files = plural(count, "file");
    let title = match verb {
        SkippedVerb::Added => t!("{files} couldn't be added", files = files),
        SkippedVerb::Extracted => t!("{files} couldn't be extracted", files = files),
        SkippedVerb::Pasted => t!("{files} couldn't be pasted", files = files),
        SkippedVerb::Copied => t!("{files} couldn't be copied", files = files),
    };
    let note = Notification::warning(skipped_words(names, more, reason))
        .title(title)
        .id::<SkippedToast>()
        .hide_after(FAILED_FOR);
    window.push_notification(note, cx);
}

/// What a skipped step's warning says: the items ([`listed`]), and why they were skipped.
fn skipped_words(names: &[String], more: usize, reason: &str) -> SharedString {
    t!("{names}: {reason}", names = listed(names, more), reason = reason)
}

/// The first names and how many others there are, as one list in the interface's language.
fn listed(names: &[String], more: usize) -> String {
    let mut listed: Vec<String> = names.iter().map(|name| i18n::quoted(name)).collect();
    if more > 0 {
        listed.push(plural(more, "other"));
    }
    i18n::list(&listed)
}

/// What an extraction made: "Extracted “a.zip” into “a”", with a button that shows or opens the result.
fn extracted(archive: &Path, folder: &Path, file: bool, window: &mut Window, cx: &mut App) {
    let message = if file {
        t!(
            "Extracted “{archive}” as “{folder}”",
            archive = name_of(archive),
            folder = name_of(folder)
        )
    } else {
        t!(
            "Extracted “{archive}” into “{folder}”",
            archive = name_of(archive),
            folder = name_of(folder)
        )
    };
    let folder = folder.to_path_buf();
    let note = Notification::success(message)
        .action(move |_, _, _| {
            let folder = folder.clone();
            Button::new("show-extracted")
                .label(if file { t!("Show") } else { t!("Open") })
                .on_click(move |_, _, cx| {
                    let folder = folder.clone();
                    explorer::explorer(cx).update(cx, |e, cx| e.show_extracted(&folder, file, cx).detach());
                })
        })
        .hide_after(OFFER_FOR);
    window.push_notification(note, cx);
}

/// What changing what's kept on this device says: one sentence for one item, the quotes in it, and another for
/// several.
fn kept_words(state: PinState, paths: &[String]) -> SharedString {
    match (state, paths) {
        (PinState::Keep, [one]) => t!("Keeping “{name}” on this device", name = name_of(one)),
        (PinState::Keep, _) => t!("Keeping {items} on this device", items = items(paths.len())),
        (PinState::Free, [one]) => t!("Freeing up space from “{name}”", name = name_of(one)),
        (PinState::Free, _) => t!("Freeing up space from {items}", items = items(paths.len())),
        (PinState::Auto, [one]) => t!("“{name}” no longer always kept on this device", name = name_of(one)),
        (PinState::Auto, _) => t!(
            "{items} no longer always kept on this device",
            items = items(paths.len())
        ),
    }
}

/// "Took … out of Recent" (2.5 s).
struct RecentToast;

/// What the menus' other actions say: opening, Windows Sandbox, the desktop background, Recent, what's kept
/// on this device, File Explorer's on-demand folders.
pub fn action(notice: &ActionNotice, window: &mut Window, cx: &mut App) {
    let note = match notice {
        ActionNotice::Failed { what, message } => {
            let title = match what {
                ActionFailure::OpenFile => t!("Couldn't open the file"),
                ActionFailure::AppPicker => t!("Couldn't open the app picker"),
                ActionFailure::FileExplorer => t!("Couldn't open File Explorer"),
                ActionFailure::Recent => t!("Couldn't take it out of Recent"),
                ActionFailure::Wallpaper => t!("Couldn't set the desktop background"),
                ActionFailure::FreeUpSpace => t!("Couldn't free up space"),
                ActionFailure::CloudKept => t!("Couldn't change what's kept on this device"),
                ActionFailure::FolderSizes => t!("Couldn't calculate folder sizes"),
            };
            Notification::error(message.clone()).title(title)
        }
        ActionNotice::WallpaperSet { path } => {
            Notification::success(t!("“{name}” is now your desktop background", name = name_of(path)))
        }
        ActionNotice::RotateFailed { count, detail } => {
            Notification::error(detail.clone()).title(t!("Couldn't rotate {what}", what = plural(*count, "picture")))
        }
        ActionNotice::TookOutOfRecent { paths } => {
            let message = match paths.as_slice() {
                [one] => t!("Took “{name}” out of Recent", name = name_of(one)),
                _ => t!("Took {what} out of Recent", what = items(paths.len())),
            };
            Notification::success(message)
                .id::<RecentToast>()
                .hide_after(Duration::from_millis(2500))
        }
        ActionNotice::CloudPinned { state, paths } => Notification::success(kept_words(*state, paths)),
    };
    window.push_notification(note, cx);
}

/// Runs a core call without waiting, and tells the person `what` failed if it did.
pub fn report<E: ToString + Send + 'static>(
    what: SharedString,
    work: impl Future<Output = Result<(), E>> + Send + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            let reason = match glint_core::host::async_runtime::spawn(work).await {
                Ok(Ok(())) => return,
                Ok(Err(e)) => e.to_string(),
                Err(e) => e.to_string(),
            };
            cx.update(|window, cx| window.push_notification(Notification::error(reason).title(what), cx))
                .ok();
        })
        .detach();
}

#[cfg(test)]
mod skipped_tests {
    use super::{
        ArchiveFailure, Doing, JobKind, PinState, Subject, added, compressed, doing, failed_title, kept_words,
        queue_failures, skipped_words,
    };
    use crate::testing;
    use glint_model::i18n::{Language, speaking};
    use std::path::Path;

    /// An item that went but left its marks behind isn't counted among those that didn't go.
    #[test]
    fn a_queued_job_counts_the_items_that_didnt_go_apart_from_those_that_left_their_marks() {
        let _guard = testing::lock();
        speaking(Language::En, || {
            assert_eq!(queue_failures(JobKind::Move, 1, 2), "1 item didn't move");
            assert_eq!(queue_failures(JobKind::Copy, 3, 0), "3 items didn't copy");
            assert_eq!(
                queue_failures(JobKind::Move, 0, 2),
                "The marks of 2 items didn't come along"
            );
            assert_eq!(
                queue_failures(JobKind::Copy, 0, 1),
                "The marks of 1 item didn't come along"
            );
        });
    }

    #[test]
    fn archive_and_kept_notices_quote_one_name_and_count_several() {
        let _guard = testing::lock();
        speaking(Language::En, || {
            let one = || Subject::One("a.txt".into());
            let paths = |n: usize| vec![r"C:\x\a.txt".to_string(); n];
            assert_eq!(doing(&Doing::Compressing(one())), "Compressing “a.txt”");
            assert_eq!(doing(&Doing::Compressing(Subject::Many(3))), "Compressing 3 items");
            assert_eq!(doing(&Doing::Extracting(one())), "Extracting “a.txt”");
            assert_eq!(
                doing(&Doing::ExtractingFromArchive(one())),
                "Extracting “a.txt” from the archive"
            );
            assert_eq!(
                doing(&Doing::ExtractingFromArchive(Subject::Many(2))),
                "Extracting 2 items from the archive"
            );
            assert_eq!(
                failed_title(&ArchiveFailure::Extract(one())),
                "Couldn't extract “a.txt”"
            );
            assert_eq!(
                failed_title(&ArchiveFailure::Compress(Subject::Many(2))),
                "Couldn't compress 2 items"
            );
            assert_eq!(
                compressed(&one(), Path::new(r"C:\x\a.zip")),
                "Compressed “a.txt” into “a.zip”"
            );
            assert_eq!(
                doing(&Doing::AddingTo {
                    what: one(),
                    archive: "b.zip".into()
                }),
                "Adding “a.txt” to “b.zip”"
            );
            assert_eq!(
                failed_title(&ArchiveFailure::AddTo {
                    what: Subject::Many(2),
                    archive: "b.zip".into()
                }),
                "Couldn't add 2 items to “b.zip”"
            );
            assert_eq!(
                added(&Subject::Many(3), Path::new(r"C:\x\b.7z")),
                "Added 3 items to “b.7z”"
            );
            assert_eq!(kept_words(PinState::Keep, &paths(1)), "Keeping “a.txt” on this device");
            assert_eq!(kept_words(PinState::Free, &paths(2)), "Freeing up space from 2 items");
            assert_eq!(
                kept_words(PinState::Auto, &paths(1)),
                "“a.txt” no longer always kept on this device"
            );
        });
    }

    #[test]
    fn skipped_files_are_named_in_one_list_in_the_interfaces_language() {
        let _guard = testing::lock();
        let names = ["a.txt".to_string(), "b.txt".to_string(), "c.txt".to_string()];
        let english = |names: &[String], more| speaking(Language::En, || skipped_words(names, more, "it's locked"));
        assert_eq!(english(&names[..1], 0), "“a.txt”: it's locked");
        assert_eq!(english(&names[..2], 0), "“a.txt” and “b.txt”: it's locked");
        assert_eq!(english(&names, 1), "“a.txt”, “b.txt”, “c.txt” and 1 other: it's locked");
        assert_eq!(
            english(&names, 2),
            "“a.txt”, “b.txt”, “c.txt” and 2 others: it's locked"
        );
        // Chinese joins a list with its own comma and its own "and".
        let chinese = speaking(Language::ZhHans, || skipped_words(&names, 0, "x"));
        assert!(chinese.starts_with("“a.txt”、“b.txt” 和 “c.txt”"), "{chinese}");
    }
}

/// The questions asked before acting.
#[cfg(test)]
mod ask_tests {
    use super::{Ask, ask, explorer};
    use crate::explorer::fake::{FakeDisk, file};
    use crate::explorer::{Deleting, ExplorerEvent, MoveItem, PurgeAsk};
    use crate::testing::{by_id, click, has_id, lock, window};
    use gpui_kit::TestAppContext;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[gpui_kit::test]
    fn what_is_too_big_for_the_recycle_bin_goes_for_good_on_yes_alone(cx: &mut TestAppContext) {
        let _guard = lock();
        let disk = FakeDisk::new();
        disk.folder("C:\\a", vec![file("C:\\a", "film.mkv", 1, 0)]);
        let mut visual = window(cx);
        visual.update(|_, cx| explorer::init_with(cx, disk.source()));
        let mut asks = |answer| {
            visual.update(|window, cx| {
                let question = Ask::TooBig(PurgeAsk {
                    tab: explorer::explorer(cx).read(cx).active_tab_id(),
                    paths: vec!["C:\\a\\film.mkv".into()],
                    names: vec!["film.mkv".into()],
                    next: None,
                });
                ask(&question, window, cx);
            });
            let asked = by_id(&mut visual, "confirm");
            assert_eq!(asked.label(), Some("Too big for the Recycle Bin"));
            assert_eq!(
                asked.description(),
                Some("Delete “film.mkv” for good? It can't be restored afterwards.")
            );
            click(&mut visual, answer);
            assert!(!has_id(&mut visual, "confirm"));
        };
        asks("confirm-cancel");
        assert!(disk.exists("C:\\a\\film.mkv"));
        asks("confirm-ok");
        assert!(!disk.exists("C:\\a\\film.mkv"));
    }

    #[gpui_kit::test]
    fn a_delete_waits_for_the_answer_where_settings_ask_first(cx: &mut TestAppContext) {
        let _guard = lock();
        let disk = FakeDisk::new();
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "a.txt", 1, 0), file("C:\\a", "b.txt", 1, 0)],
        );
        let mut visual = window(cx);
        let questions = Rc::new(RefCell::new(Vec::new()));
        visual.update(|_, cx| {
            explorer::init_with(cx, disk.source());
            crate::state::update(cx, |s| s.file_ops.confirm_delete = true);
            let heard = questions.clone();
            cx.subscribe(&explorer::explorer(cx), move |_, event: &ExplorerEvent, _| {
                if let ExplorerEvent::Ask(question) = event {
                    heard.borrow_mut().push(question.clone());
                }
            })
            .detach();
        });
        let mut asks = |names: &[&str], message, answer| {
            let paths = names.iter().map(|name| format!("C:\\a\\{name}").into()).collect();
            visual.update(|_, cx| {
                explorer::explorer(cx).update(cx, |e, cx| {
                    e.delete_paths(paths, Deleting::ToRecycleBin, None, cx).detach();
                });
            });
            visual.run_until_parked();
            let question = questions.borrow_mut().pop().expect("it asks");
            visual.update(|window, cx| ask(&question, window, cx));
            drop(question);
            let asked = by_id(&mut visual, "confirm");
            assert_eq!(asked.label(), Some("Move to the Recycle Bin"));
            assert_eq!(asked.description(), Some(message));
            click(&mut visual, answer);
            visual.run_until_parked();
            assert!(!has_id(&mut visual, "confirm"));
        };
        asks(&["a.txt"], "Move “a.txt” to the Recycle Bin?", "confirm-cancel");
        assert_eq!(disk.bin_names(), Vec::<String>::new());
        asks(&["a.txt", "b.txt"], "Move 2 items to the Recycle Bin?", "confirm-ok");
        assert_eq!(disk.names("C:\\a"), Vec::<String>::new());
    }

    /// An item in a stand-in for the Recycle Bin, where its name says nothing, that was `C:\a\{name}`.
    fn recycled(name: &str) -> MoveItem {
        MoveItem {
            path: "C:\\bin\\$R1.txt".into(),
            folder: "C:\\a".into(),
            name: name.into(),
        }
    }

    #[gpui_kit::test]
    fn an_item_whose_name_is_taken_stays_in_the_bin_gets_a_number_or_replaces_the_one_there(cx: &mut TestAppContext) {
        let _guard = lock();
        let disk = FakeDisk::new();
        let mut visual = window(cx);
        visual.update(|_, cx| explorer::init_with(cx, disk.source()));
        let mut asks = |answer| {
            disk.folder("C:\\a", vec![file("C:\\a", "a.txt", 1, 0)]);
            disk.folder("C:\\bin", vec![file("C:\\bin", "$R1.txt", 2, 0)]);
            visual.update(|window, cx| ask(&Ask::Taken(vec![recycled("a.txt")]), window, cx));
            let asked = by_id(&mut visual, "confirm");
            assert_eq!(asked.label(), Some("Restore"));
            assert_eq!(
                asked.description(),
                Some("“a.txt” is there already. If you replace it, the one there goes to the Recycle Bin.")
            );
            click(&mut visual, answer);
            assert!(!has_id(&mut visual, "confirm"));
            (disk.names("C:\\a"), disk.exists("C:\\bin\\$R1.txt"))
        };
        assert_eq!(asks("taken-skip"), (vec!["a.txt".into()], true));
        assert_eq!(asks("taken-both"), (vec!["a (2).txt".into(), "a.txt".into()], false));
        assert_eq!(disk.bin_names(), Vec::<String>::new());
        assert_eq!(asks("taken-replace"), (vec!["a.txt".into()], false));
        assert_eq!(disk.bin_names(), ["a.txt"], "the one that was there");
    }

    #[gpui_kit::test]
    fn several_items_whose_names_are_taken_are_one_question(cx: &mut TestAppContext) {
        let _guard = lock();
        let mut visual = window(cx);
        let items = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"].map(recycled).to_vec();
        visual.update(|window, cx| ask(&Ask::Taken(items), window, cx));
        assert_eq!(
            by_id(&mut visual, "confirm").description(),
            Some(
                "“a.txt”, “b.txt”, “c.txt” and 2 others are there already. If you replace them, the ones there go to \
                 the Recycle Bin."
            )
        );
        for (button, label) in [
            ("taken-skip", "Skip them"),
            ("taken-both", "Keep both"),
            ("taken-replace", "Replace them"),
        ] {
            assert_eq!(by_id(&mut visual, button).label(), Some(label));
        }
    }
}

/// The service's update after the app's: when it is tried, what it says, and the offer when it can't go quietly.
#[cfg(test)]
mod service_tests {
    use super::*;
    use crate::testing;
    use glint_core::index::IndexState;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    fn info(state: IndexState, version: &str, app: &str) -> IndexInfo {
        IndexInfo {
            state,
            version: Some(version.to_string()),
            app_version: app.to_string(),
            volumes: Vec::new(),
            error: None,
        }
    }

    /// What the fake service was asked, in order: "status", "update", "enable".
    struct Rig {
        window: VisualTestContext,
        asked: Arc<Mutex<Vec<&'static str>>>,
    }

    fn rig(
        cx: &mut TestAppContext,
        status: Result<IndexInfo, IndexError>,
        update: Result<IndexInfo, IndexError>,
        enable: Result<IndexInfo, IndexError>,
    ) -> Rig {
        cx.update(testing::init);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let answer = |what: &'static str,
                      answer: Result<IndexInfo, IndexError>|
         -> Arc<dyn Fn() -> SettingsFut<IndexInfo, IndexError> + Send + Sync> {
            let asked = asked.clone();
            Arc::new(move || {
                if let Ok(mut asked) = asked.lock() {
                    asked.push(what);
                }
                let answer = answer.clone();
                Box::pin(async move { answer })
            })
        };
        let source = ServiceSource {
            status: answer("status", status),
            update: answer("update", update),
            enable: answer("enable", enable),
        };
        cx.update(|cx| init_service_with(cx, source));
        let (window, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
        Rig { window, asked }
    }

    impl Rig {
        fn start(&mut self) {
            self.window.update(service_update);
            self.settle();
        }

        fn settle(&mut self) {
            testing::settle_notifications(&mut self.window);
        }

        fn asked(&self) -> Vec<&'static str> {
            self.asked.lock().map(|asked| asked.clone()).unwrap_or_default()
        }

        fn notifications(&mut self) -> usize {
            self.window.update(|window, cx| window.notifications(cx).len())
        }

        fn has(&mut self, label: &str) -> bool {
            testing::has(&mut self.window, label)
        }

        fn press(&mut self, label: &str) {
            testing::click_label(&mut self.window, label);
            self.settle();
        }
    }

    #[gpui_kit::test]
    fn a_secondary_window_leaves_the_service_update_to_the_main_window(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.5", "0.10.0")),
            Ok(info(IndexState::On, "0.10.0", "0.10.0")),
            Err(IndexError::Failed("never asked".into())),
        );
        let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\"));
        rig.start();
        assert!(rig.asked().is_empty(), "not even its status is asked");
        assert_eq!(rig.notifications(), 0);
    }

    /// The service is the installed Glint's to update, not a portable copy's beside it.
    #[gpui_kit::test]
    fn a_portable_copy_leaves_the_service_to_the_installed_glint(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.5", "0.10.0")),
            Ok(info(IndexState::On, "0.10.0", "0.10.0")),
            Err(IndexError::Failed("never asked".into())),
        );
        rig.start();
        assert!(rig.asked().is_empty(), "not even its status is asked");
        assert_eq!(rig.notifications(), 0);
    }

    #[gpui_kit::test]
    fn an_older_service_is_updated_quietly_once_and_says_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.5", "0.10.0")),
            Ok(info(IndexState::On, "0.10.0", "0.10.0")),
            Err(IndexError::Failed("never asked".into())),
        );
        rig.start();
        assert_eq!(
            rig.asked(),
            ["status", "update"],
            "no administrator approval when it can go without"
        );
        assert_eq!(
            rig.notifications(),
            1,
            "'Instant search is updated'; the busy notice is gone"
        );
        // Once per start: a second look asks nothing.
        rig.start();
        assert_eq!(rig.asked(), ["status", "update"]);
    }

    /// A service that needs nothing: only asked how it does, and nothing said.
    fn left_alone(cx: &mut TestAppContext, status: Result<IndexInfo, IndexError>) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            status,
            Err(IndexError::Failed("never asked".into())),
            Err(IndexError::Failed("never asked".into())),
        );
        rig.start();
        assert_eq!(rig.asked(), ["status"]);
        assert_eq!(rig.notifications(), 0);
    }

    #[gpui_kit::test]
    fn a_service_that_runs_the_apps_version_is_left_alone(cx: &mut TestAppContext) {
        left_alone(cx, Ok(info(IndexState::On, "0.10.0", "0.10.0")));
    }

    #[gpui_kit::test]
    fn a_newer_service_from_another_accounts_glint_serves_this_one_as_it_is(cx: &mut TestAppContext) {
        left_alone(cx, Ok(info(IndexState::On, "0.11.0", "0.10.0")));
    }

    #[gpui_kit::test]
    fn a_service_that_is_not_running_is_left_alone(cx: &mut TestAppContext) {
        left_alone(cx, Ok(info(IndexState::Stopped, "0.9.5", "0.10.0")));
    }

    #[gpui_kit::test]
    fn a_service_that_cannot_be_asked_is_left_alone(cx: &mut TestAppContext) {
        left_alone(cx, Err(IndexError::Failed("no pipe".into())));
    }

    #[gpui_kit::test]
    fn when_it_cannot_go_quietly_a_notice_offers_the_update_with_administrator_approval(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.0", "0.10.0")),
            Err(IndexError::Failed(
                "the service (0.9.0) is from before it could update itself".into(),
            )),
            Ok(info(IndexState::On, "0.10.0", "0.10.0")),
        );
        rig.start();
        assert_eq!(rig.asked(), ["status", "update"]);
        assert_eq!(rig.notifications(), 1, "the offer");
        assert!(rig.has("Update"));
        // Its button asks Windows (the approval route); the offer goes and the result is told.
        rig.press("Update");
        assert_eq!(rig.asked(), ["status", "update", "enable"]);
        assert_eq!(rig.notifications(), 1, "'Instant search is updated'");
        assert!(!rig.has("Update"));
    }

    /// The approval route ends with `answer`, after the offer's Update is pressed; how many notifications are left.
    fn after_update_pressed(cx: &mut TestAppContext, answer: IndexError) -> usize {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.0", "0.10.0")),
            Err(IndexError::Failed("not quietly".into())),
            Err(answer),
        );
        rig.start();
        rig.press("Update");
        assert_eq!(rig.asked(), ["status", "update", "enable"]);
        rig.notifications()
    }

    #[gpui_kit::test]
    fn declining_the_approval_says_nothing(cx: &mut TestAppContext) {
        assert_eq!(after_update_pressed(cx, IndexError::Cancelled), 0);
    }

    #[gpui_kit::test]
    fn a_failure_after_the_approval_says_why(cx: &mut TestAppContext) {
        assert_eq!(
            after_update_pressed(cx, IndexError::Failed("The service didn't start".into())),
            1,
            "'Couldn't update instant search'"
        );
    }

    #[gpui_kit::test]
    fn the_offer_goes_by_itself_after_fifteen_seconds(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.0", "0.10.0")),
            Err(IndexError::Failed("not quietly".into())),
            Err(IndexError::Failed("never asked".into())),
        );
        rig.start();
        assert_eq!(rig.notifications(), 1);
        rig.window.executor().advance_clock(Duration::from_secs(16));
        rig.settle();
        assert_eq!(rig.notifications(), 0);
    }

    /// The app's next run: it starts from the saved state that the one before left, or from none the first time.
    fn restart(rig: &mut Rig) {
        rig.window.update(|_, cx| {
            let saved = crate::persistence::app(cx).cloned().unwrap_or_default();
            crate::persistence::init_with(cx, saved);
            if cx.has_global::<ServiceChecked>() {
                cx.remove_global::<ServiceChecked>();
            }
        });
        rig.window.executor().advance_clock(Duration::from_secs(16));
        rig.settle();
    }

    #[gpui_kit::test]
    fn the_service_offer_is_made_once_per_app_version_across_restarts(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.9.0", "0.10.0")),
            Err(IndexError::Failed("not quietly".into())),
            Err(IndexError::Failed("never asked".into())),
        );
        restart(&mut rig);
        rig.start();
        assert!(rig.has("Update"), "the first time for 0.10.0 it is offered");
        // The next start, same app version: the quiet update is tried again, the offer is not made again.
        restart(&mut rig);
        assert!(!rig.has("Update"));
        rig.start();
        assert_eq!(rig.asked().len(), 4, "status and update, twice");
        assert!(!rig.has("Update"), "once per version");
        assert_eq!(rig.notifications(), 0);
    }

    #[gpui_kit::test]
    fn a_declined_approval_prompt_says_nothing_when_turning_on_instant_search(cx: &mut TestAppContext) {
        use crate::components::status_bar::index::{Fut, Source, init_with, turn_on};

        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::Off, "0.10.0", "0.10.0")),
            Err(IndexError::Failed("never asked".into())),
            Err(IndexError::Failed("never asked".into())),
        );
        let declined = || -> Fut { Box::pin(async { Err(IndexError::Cancelled) }) };
        rig.window.update(|window, cx| {
            init_with(
                cx,
                Source {
                    status: Arc::new(declined),
                    enable: Arc::new(declined),
                },
            );
            turn_on(window, cx).detach();
        });
        rig.settle();
        assert_eq!(rig.notifications(), 0);
    }

    #[gpui_kit::test]
    fn the_instant_search_offer_is_made_once_ever_across_restarts(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut rig = rig(
            cx,
            Ok(info(IndexState::On, "0.10.0", "0.10.0")),
            Err(IndexError::Failed("never asked".into())),
            Err(IndexError::Failed("never asked".into())),
        );
        restart(&mut rig);
        rig.window
            .update(|window, cx| find(&FindNotice::OfferInstantSearch, window, cx));
        assert!(rig.has("Turn on"));
        restart(&mut rig);
        assert!(!rig.has("Turn on"), "the offer has gone by itself");
        rig.window
            .update(|window, cx| find(&FindNotice::OfferInstantSearch, window, cx));
        rig.settle();
        assert!(!rig.has("Turn on"), "never again");
        assert_eq!(rig.notifications(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::show;
    use crate::explorer::fake::FakeDisk;
    use crate::explorer::{self, ArchiveNotice, Doing, Failing, OpNotice, Promise, Subject, UndoAction, UndoWhat};
    use crate::kit::prelude::*;
    use crate::{testing, theme};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    /// Bug: why a copy or a zip had failed was gone after five seconds, sooner than "Copied 3 items", and whoever was at
    /// another window meanwhile never saw it.
    #[gpui_kit::test]
    fn why_work_failed_stays_long_enough_to_be_read(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        visual.update(|_, cx| explorer::init_with(cx, FakeDisk::new().source()));
        // Whether the notice is still there after so many seconds.
        let mut stays = |in_front: bool, seconds: u64| {
            if in_front {
                visual.update(|window, _| window.activate_window());
            } else {
                visual.deactivate_window();
            }
            visual.run_until_parked();
            visual.update(|window, cx| {
                let notice = OpNotice::Failed {
                    what: Failing::Delete,
                    message: "The disk is full".into(),
                };
                show(&notice, window, cx);
            });
            testing::settle_notifications(&mut visual);
            visual.executor().advance_clock(Duration::from_secs(seconds));
            testing::settle_notifications(&mut visual);
            let is_there = testing::notices(&mut visual) == 1;
            visual.update(WindowExt::clear_notifications);
            testing::settle_notifications(&mut visual);
            is_there
        };
        assert!(stays(true, 7));
        assert!(!stays(true, 12));
        assert!(stays(false, 60));
    }

    #[gpui_kit::test]
    fn originals_that_went_are_told_of_with_undo_and_those_that_stay_without(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        visual.update(|_, cx| explorer::init_with(cx, FakeDisk::new().source()));
        let undo = visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |explorer, cx| {
                explorer.remember_undo(UndoWhat::Delete(1), UndoAction::Restore(Vec::new()), cx)
            })
        });
        let (one, archive) = (Subject::One("one.txt".into()), PathBuf::from(r"C:\a\photos.zip"));
        assert_eq!(super::moved_into(&one, &archive), "Moved “one.txt” into “photos.zip”");
        let went = ArchiveNotice::Moved {
            what: one,
            archive: archive.clone(),
            undo: Some(undo),
        };
        let stayed = ArchiveNotice::Stayed {
            what: Subject::Many(3),
            archive,
        };
        for (notice, has_undo) in [(went, true), (stayed, false)] {
            visual.update(|window, cx| super::archive(&notice, window, cx));
            testing::settle_notifications(&mut visual);
            assert_eq!(testing::notices(&mut visual), 1);
            assert_eq!(testing::has(&mut visual, "Undo"), has_undo);
            visual.update(WindowExt::clear_notifications);
            testing::settle_notifications(&mut visual);
        }
    }

    /// Bug: each percent was a new notice in the place of the last one, so it slid in and faded in again, many times a
    /// second, and a press of Stop was lost when a percent came before the button was let go.
    #[gpui_kit::test]
    fn the_notice_of_work_that_goes_on_stays_the_same_one_at_every_percent(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        visual.update(|_, cx| explorer::init_with(cx, FakeDisk::new().source()));
        let at = |visual: &mut VisualTestContext, id: u64, percent: u8| {
            visual.update(|window, cx| {
                let notice = ArchiveNotice::Progress {
                    id,
                    doing: Doing::Fetching(Promise::Dropped),
                    percent,
                    done: percent.into(),
                    total: 100,
                    shown: true,
                };
                super::archive(&notice, window, cx);
                let notices = window.notifications(cx);
                notices.iter().map(Entity::entity_id).collect::<Vec<_>>()
            })
        };
        let first = at(&mut visual, 1, 60);
        assert_eq!(at(&mut visual, 1, 61), first);
        // Two at a time don't change places either.
        let both = at(&mut visual, 2, 5);
        assert_eq!(both.len(), 2);
        assert_eq!(at(&mut visual, 1, 62), both);
        // One that is on its way out would take the next percent with it, so a new one comes, and stays.
        visual.update(|window, cx| window.remove_notification1::<super::ArchiveToast>(1_usize, cx));
        let again = at(&mut visual, 1, 63);
        assert_eq!(again.len(), 2);
        assert!(!again.contains(&first[0]));
        testing::settle_notifications(&mut visual);
        assert_eq!(at(&mut visual, 1, 64), again);
    }

    /// Bug: the button that was let go was that of the next percent's notice, not the one that was pressed. And the keyboard
    /// was on none of them for longer than a percent.
    #[gpui_kit::test]
    fn a_press_of_stop_counts_also_when_the_next_percent_comes_in_the_middle_of_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        let stopped = Rc::new(Cell::new(0));
        let say = |visual: &mut VisualTestContext, percent: u8| {
            let stopped = stopped.clone();
            let note = Notification::info(format!("{percent}%"))
                .id::<super::ArchiveToast>()
                .action(move |_, _, _| {
                    let stopped = stopped.clone();
                    Button::new("stop-it")
                        .label(format!("Stop at {percent}%"))
                        .on_click(move |_, _, _| stopped.set(stopped.get() + 1))
                });
            visual.update(|window, cx| super::corner::show_under_way(note, window, cx));
            visual.run_until_parked();
        };
        say(&mut visual, 60);
        testing::settle_notifications(&mut visual);
        let stop = testing::bounds_of(&mut visual, "stop-it").center();
        visual.simulate_mouse_down(stop, MouseButton::Left, Modifiers::none());
        say(&mut visual, 61);
        assert!(testing::has(&mut visual, "Stop at 61%"), "it says the new percent");
        visual.simulate_mouse_up(stop, MouseButton::Left, Modifiers::none());
        assert_eq!(stopped.get(), 1);

        // The notices themselves have the keyboard first.
        for _ in 0..2 {
            visual.update(Window::focus_next);
        }
        assert_eq!(testing::heard(&mut visual), "Stop at 61%, Button");
        say(&mut visual, 62);
        assert_eq!(testing::heard(&mut visual), "Stop at 62%, Button");
        testing::press(&mut visual, "enter");
        assert_eq!(stopped.get(), 2);
    }

    /// There is one notice after each press, and the one of what Redo did takes it back.
    #[gpui_kit::test]
    fn what_redo_did_takes_the_place_of_what_undo_did_and_offers_undo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        let what = UndoWhat::Move(3);
        let undo = visual.update(|_, cx| {
            explorer::init_with(cx, FakeDisk::new().source());
            let back = UndoAction::MoveBack(Vec::new());
            explorer::explorer(cx).update(cx, |e, cx| e.remember_undo(what.clone(), back, cx))
        });
        let failed = OpNotice::RedoFailed {
            message: "In use".into(),
        };
        let again = OpNotice::UndoFailed {
            what: what.clone(),
            message: "In use".into(),
            again: Some(undo),
        };
        for (notice, offers) in [
            (again, true),
            (OpNotice::NothingToRedo, false),
            (failed, false),
            (OpNotice::Undid { what: what.clone() }, false),
            (OpNotice::Redid { what, undo }, true),
        ] {
            visual.update(|window, cx| show(&notice, window, cx));
            testing::settle_notifications(&mut visual);
            let offer = if matches!(notice, OpNotice::UndoFailed { .. }) {
                "Try again"
            } else {
                "Undo"
            };
            let there = (testing::notices(&mut visual), testing::has(&mut visual, offer));
            assert_eq!(there, (1, offers), "{notice:?}");
        }
        testing::click_label(&mut visual, "Undo");
        testing::settle_notifications(&mut visual);
        assert_eq!(testing::notices(&mut visual), 0);
        assert!(!visual.update(|_, cx| explorer::explorer(cx).read(cx).has_undo(undo)));
    }

    /// A notice stands at the end that the interface reads to, and what is pressed on it is at that end of it.
    #[gpui_kit::test]
    fn a_notice_is_mirrored_with_the_interface(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        for rtl in [false, true] {
            testing::set_rtl(rtl);
            visual.update(|window, cx| {
                theme::apply(cx);
                let notice = Notification::info("words").title("title");
                let notice = notice.action(|_, _, _| Button::new("notice-action").label("Do it"));
                window.push_notification(notice, cx);
            });
            visual.run_until_parked();
            let action = testing::bounds_of(&mut visual, "notice-action");
            let across = visual.update(|window, _| window.viewport_size().width);
            let from_the_end = if rtl { action.left() } else { across - action.right() };
            assert!(from_the_end < px(60.), "{rtl}: {action:?} of {across:?}");
            visual.update(Window::clear_notifications);
            testing::settle_notifications(&mut visual);
        }
        testing::set_rtl(false);
    }
}
