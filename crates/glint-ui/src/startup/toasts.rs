//! What the explorer says in the main window as notifications: its notices, installing a tool, and reading an archive.

#[cfg(test)]
use super::Global;
use super::{
    App, Arc, Button, CallError, CoreBackend, Explorer, Fetch, Notification, PathBuf, ProgressState, Rc, SettingsFut,
    Window, WindowExt as _, copying, core_bridge, describe_progress, explorer, main_window, name_of, t, window_state,
};
use crate::components::settings::Backend as _;
use crate::explorer::ReadingNote;
use crate::i18n::Separator;
use crate::kit::NotificationType;
use crate::kit::prelude::SharedString;
use crate::notices::{self, corner};
use glint_core::index::Elsewhere;
use glint_model::location::Location;
use glint_model::paths::{Keeper, into_text, same_path};
use std::path::Path;

/// Says what the explorer has to say in the main window: a notification, or for an archive whose list of files
/// is encrypted the password question, then the folder again.
pub(super) fn show_notice(cx: &mut App, notice: &explorer::Notice) {
    let Some(main) = main_window(cx) else {
        return;
    };
    main.update(cx, |_, window, cx| match notice {
        explorer::Notice::ArchivePassword { path, tab, select, .. } => {
            crate::dialogs::password::ask_for_notice(window, cx, path.clone(), *tab, select.clone());
        }
        other => {
            if let Some(note) = notice_for(other) {
                window.push_notification(note, cx);
            }
        }
    })
    .ok();
}

/// "It is no longer available", keyed by the folder, and in its place where that is now.
struct GoneToast;
/// "Windows keeps it closed": one at a time.
struct ClosedToast;
/// "It opens with 7-Zip": the offer to install it.
struct SevenZipToast;
/// 7-Zip being installed: how far it has come.
struct InstallToast;
/// An archive being read whole, keyed by the folder asked for.
struct ReadingToast;

/// The explorer's notices in words, with their buttons (Get access, Install 7-Zip). `None` for the one that is a
/// question, not a notice: an archive's password is asked in a dialog ([`show_notice`]).
pub(super) fn notice_for(notice: &explorer::Notice) -> Option<Notification> {
    use explorer::Notice;
    Some(match notice {
        Notice::CannotOpen { path, message } => Notification::error(message.clone())
            .title(t!("Can't open “{name}”", name = name_of(path)))
            .id1::<GoneToast>(SharedString::from(path)),
        Notice::ArchivePassword { .. } => return None,
        Notice::NeedsSevenZip { path, tab, select } => {
            let (path, tab, select) = (path.clone(), *tab, select.clone());
            Notification::info(t!(
                "7-Zip reads disc and disk images, installers and packages. Glint installs it in a few seconds."
            ))
            .title(t!("“{name}” opens with 7-Zip", name = name_of(path.os_text())))
            .id::<SevenZipToast>()
            .action(move |_, _, _| {
                let (path, select) = (path.clone(), select.clone());
                Button::new("install-7zip")
                    .label(t!("Install 7-Zip"))
                    .on_click(move |_, window, cx| {
                        window.remove_notification::<SevenZipToast>(cx);
                        install_seven_zip(window, cx, path.clone(), tab, select.clone());
                    })
            })
        }
        Notice::NoLongerAvailable { path } => {
            Notification::info(t!("“{name}” is no longer available", name = name_of(path)))
                .id1::<GoneToast>(SharedString::from(path))
        }
        Notice::Elsewhere { path, tab, elsewhere } => found_again(path, *tab, elsewhere),
        Notice::Closed {
            path,
            tab,
            from_index,
            can_get_access,
        } => {
            let note = Notification::info(closed_words(*from_index, *can_get_access))
                .title(t!("Windows keeps “{name}” closed", name = name_of(path)))
                .id::<ClosedToast>();
            if !*can_get_access {
                return Some(note);
            }
            let tab = *tab;
            note.action(move |_, _, _| {
                Button::new("get-access")
                    .label(t!("Get access"))
                    .on_click(move |_, window, cx| {
                        window.remove_notification::<ClosedToast>(cx);
                        if let Some(explorer) = explorer::try_explorer(cx) {
                            explorer.update(cx, |e, cx| e.get_access(Some(tab), cx).detach());
                        }
                    })
            })
        }
        Notice::InRecycleBin => Notification::info(t!(
            "Restore an item to use it again: it goes back to the folder it was deleted from."
        ))
        .title(t!("In the Recycle Bin")),
        Notice::ReadOnly => Notification::info(t!(
            "Glint opens archives to look inside and copy out. To change what's in one, copy it out first."
        ))
        .title(t!("Archives are read-only")),
        Notice::SharedBy { server } => only_there(Keeper::Server(server)),
        Notice::StoragesOf { device } => only_there(Keeper::Device(device)),
        // For translators: the items are on a phone, a camera or a player that is plugged in.
        Notice::NotOnDevice { device } => {
            Notification::info(t!("Copy the items to this PC first.")).title(notices::not_on(device))
        }
        Notice::CouldNotOpenFile { path, message } => {
            Notification::error(message.clone()).title(t!("Couldn't open “{name}”", name = name_of(path)))
        }
        Notice::CouldNotGetAccess { path, message } => {
            Notification::error(message.clone()).title(t!("Couldn't get access to “{name}”", name = name_of(path)))
        }
        Notice::Message(text) => Notification::info(text.clone()),
    })
}

/// Who alone changes the folders of a list, a server's shares or a phone's storages.
fn only_there(keeper: Keeper<'_>) -> Notification {
    Notification::info(notices::kept_by(keeper)).title(notices::list_of(keeper))
}

/// Where an item is that isn't where it was, in words.
pub(super) fn where_it_is(elsewhere: &Elsewhere) -> SharedString {
    let name = name_of(&elsewhere.item);
    let Some(now) = &elsewhere.now else {
        // For translators: a folder that was opened isn't there any more, and this is where it went. The button beside it
        // says "Go there".
        return t!("“{name}” is in the Recycle Bin", name = name);
    };
    // The path that wasn't there can be spelled in other letters than the disk's.
    let folder_of = |path: &Path| path.parent().map(into_text).unwrap_or_default();
    let (folder, now) = (folder_of(now), name_of(now));
    if same_path(&folder, &folder_of(&elsewhere.item)) {
        // For translators: somebody renamed the folder: "Plans" is now "Plans 2026".
        return t!("“{name}” is now “{now}”", name = name, now = now);
    }
    let folder = name_of(folder);
    if same_path(&name, &now) {
        // For translators: somebody moved the folder: "Plans" is now in "Archive".
        return t!("“{name}” is now in “{folder}”", name = name, folder = folder);
    }
    // For translators: somebody renamed the folder and moved it: "Plans" is now "Plans 2026" in "Archive".
    t!(
        "“{name}” is now “{now}” in “{folder}”",
        name = name,
        now = now,
        folder = folder
    )
}

/// The notification that says where the folder `path`, which wasn't there in `tab`, is now, and goes there.
fn found_again(path: &str, tab: explorer::TabId, elsewhere: &Elsewhere) -> Notification {
    let (key, elsewhere) = (SharedString::from(path), elsewhere.clone());
    Notification::info(where_it_is(&elsewhere))
        .id1::<GoneToast>(key.clone())
        .action(move |_, _, _| {
            let (key, elsewhere) = (key.clone(), elsewhere.clone());
            // For translators: a button beside "“Plans” is now in “Archive”": opens the folder there.
            Button::new("go-there")
                .label(t!("Go there"))
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<GoneToast>(key.clone(), cx);
                    if let Some(explorer) = explorer::try_explorer(cx) {
                        explorer.update(cx, |e, cx| e.go_after(tab, &key, &elsewhere, cx).detach());
                    }
                })
        })
        .hide_after(notices::OFFER_FOR)
}

/// What the closed-folder notice says: why Windows keeps it shut, and, when it can help, how to open it.
pub(super) fn closed_words(from_index: bool, can_get_access: bool) -> String {
    let why = if from_index {
        t!("Glint shows what's in it from instant search, but your account may not open or change anything there.")
            .to_string()
    } else {
        t!("Your account may not open or change anything there.").to_string()
    };
    if can_get_access {
        // Two whole sentences: the language puts its own joint between them (Chinese runs them together).
        crate::i18n::join(&[why, t!("Get access to open it.").to_string()], Separator::Sentence)
    } else {
        why
    }
}

/// How a tool is installed: glint-core's in the app (Settings → Tools' own call), a fake in tests. It gets the
/// tool's id and where to tell how far it has come.
pub(super) type ToolInstaller =
    Arc<dyn Fn(String, async_channel::Sender<Fetch>) -> SettingsFut<(), CallError> + Send + Sync>;

/// A [`ToolInstaller`] of the tests' own.
#[cfg(test)]
pub(super) struct ToolInstall(pub(super) ToolInstaller);

#[cfg(test)]
impl Global for ToolInstall {}

fn tool_installer(cx: &App) -> Option<ToolInstaller> {
    #[cfg(test)]
    if let Some(fake) = cx.try_global::<ToolInstall>() {
        return Some(fake.0.clone());
    }
    let core = cx.try_global::<core_bridge::Core>()?;
    let backend = CoreBackend::new(core.app.clone());
    Some(Arc::new(move |id, progress| backend.tool_install(id, progress)))
}

/// The installing notice, with what the install is doing.
pub(super) fn installing(fetch: &Fetch) -> Notification {
    Notification::info(describe_progress(fetch))
        .title(t!("Installing {name}", name = t!("7-Zip")))
        .id::<InstallToast>()
}

/// The Install 7-Zip button: installs it, with its progress in a notice, and opens `path` again in `tab` once it is
/// there. Failing says why (stopping it says nothing).
fn install_seven_zip(
    window: &mut Window,
    cx: &mut App,
    path: Location,
    tab: explorer::TabId,
    select: Option<Vec<PathBuf>>,
) {
    let Some(installer) = tool_installer(cx) else {
        return;
    };
    let (progress, heard) = async_channel::unbounded();
    let install = installer("7zip".to_string(), progress);
    let starting = installing(&Fetch {
        stage: t!("Starting").to_string(),
        done: 0,
        total: 0,
    });
    corner::show_under_way(starting, window, cx);
    // The install's own words arrive until it ends; the ending takes the notice down for good.
    let over = Rc::new(std::cell::Cell::new(false));
    let ended = over.clone();
    window
        .spawn(cx, async move |cx| {
            while let Ok(fetch) = heard.recv().await {
                if over.get() {
                    return;
                }
                if cx
                    .update(|window, cx| corner::show_under_way(installing(&fetch), window, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    window
        .spawn(cx, async move |cx| {
            let result = install.await;
            ended.set(true);
            cx.update(|window, cx| {
                window.remove_notification::<InstallToast>(cx);
                match result {
                    Ok(()) => {
                        window.push_notification(
                            Notification::new()
                                .with_type(NotificationType::Success)
                                .title(t!("{name} is installed", name = t!("7-Zip"))),
                            cx,
                        );
                        if let Some(explorer) = explorer::try_explorer(cx) {
                            let options = explorer::NavOptions {
                                select,
                                tab: Some(tab),
                                ..Default::default()
                            };
                            explorer.update(cx, |e, cx| e.navigate(path, options, cx));
                        }
                    }
                    Err(CallError::Cancelled) => {}
                    Err(CallError::Failed(reason)) => window.push_notification(
                        Notification::error(reason).title(t!("Couldn't install {name}", name = t!("7-Zip"))),
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
}

/// Where the notice's percent stands: whole percent of the file read, at most 99 until it ends, and 0 while the
/// size isn't known.
pub(super) fn reading_percent(done: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let percent = u128::from(done) * 100 / u128::from(total);
    u8::try_from(percent.min(99)).unwrap_or(99)
}

/// The notice's identity: the folder asked for, in any case.
pub(super) fn reading_key(target: &str) -> usize {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    target.to_lowercase().hash(&mut hasher);
    // Only the notice's key: the hash's low bits are as good as the rest.
    glint_model::num::usize_from_u64(hasher.finish())
}

/// "Reading name… 40%", with what it means and Stop.
fn reading_notice(target: &str, archive: &str, done: u64, total: u64) -> Notification {
    let key = reading_key(target);
    let target = target.to_string();
    Notification::info(t!(
        "It keeps no list of what's in it, so it's read from start to end once."
    ))
    .title(t!(
        "Reading {name}… {percent}%",
        name = name_of(archive),
        percent = reading_percent(done, total)
    ))
    .id1::<ReadingToast>(key)
    .action(move |_, _, _| {
        let target = target.clone();
        Button::new(("stop-reading", key))
            .label(t!("Stop"))
            .on_click(move |_, window, cx| stop_reading(window, cx, &target))
    })
}

/// Stop on the archive-reading notice: the read is stopped, and the notice goes. Called from the button, so inside an
/// update of the window.
fn stop_reading(window: &mut Window, cx: &mut App, target: &str) {
    if let Some(explorer) = explorer::try_explorer(cx) {
        explorer.update(cx, |_, cx| Explorer::stop_archive_reading(target, cx));
    }
    let idle = !copying(cx);
    end_reading(window, cx, target, idle);
}

/// Takes the notice for `target` down, and the taskbar button with it when nothing else is running.
fn end_reading(window: &mut Window, cx: &mut App, target: &str, idle: bool) {
    window.remove_notification1::<ReadingToast>(reading_key(target), cx);
    if idle {
        window_state::taskbar_progress(window, ProgressState::None, None, None);
    }
}

/// Shows how far a big archive's first read has come, with Stop, and the taskbar button with it; takes them away
/// when it ends. Never from inside an update of the explorer or of the window.
pub(super) fn archive_reading(cx: &mut App, note: ReadingNote) {
    let Some(main) = main_window(cx) else {
        return;
    };
    // Nothing else running: the taskbar button goes with the notice.
    let idle = !copying(cx);
    main.update(cx, move |_, window, cx| match note {
        ReadingNote::Progress {
            target,
            archive,
            done,
            total,
        } => {
            corner::show_under_way(reading_notice(&target, &archive, done, total), window, cx);
            if total > 0 {
                window_state::taskbar_progress(window, ProgressState::Normal, Some(done), Some(total));
            } else {
                window_state::taskbar_progress(window, ProgressState::Indeterminate, None, None);
            }
        }
        ReadingNote::Ended { target, shown } => {
            if shown {
                end_reading(window, cx, &target, idle);
            }
        }
    })
    .ok();
}
