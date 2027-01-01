//! What the window does for the menus' commands, and the smaller things they start.

use super::{pin_state, toggle_sizes, unblock_failure};
use crate::components::menus::MenuEvent;
use crate::components::{disk_usage, preview, time_machine};
use crate::dialogs::batch_rename::quick;
use crate::explorer::{DropAction, Explorer, JobKind, Tab};
use crate::kit::prelude::*;
use crate::platform::haptics::HapticCue;
use crate::platform::{haptics, pickers};
use crate::workspace::Workspace;
use crate::{clipboard, core_bridge, dialogs, explorer, notices, state, t};
use glint_model::custom::Target;
use glint_model::location::Location;
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Workspace {
    /// Opens the Time Machine on `folder` in the active tab.
    fn open_time_machine(target: &str, cx: &mut Context<Self>) {
        let target = Location::parse(target);
        let current_tab = explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .map(|t| (t.id, t.location.same(&target)));
        if let Some((tab, here)) = current_tab {
            disk_usage::set(cx, tab, false);
            if !here {
                Self::explorer(cx, |e, cx| e.navigate(target, explorer::NavOptions::default(), cx));
            }
            time_machine::set(cx, tab, true);
        }
    }

    /// Opens `folder` in the active tab, as the map of what fills it. The map comes up once the folder is open, so nothing
    /// is measured of the folder that the tab leaves, and one that can't be opened leaves the tab as it is.
    fn open_disk_usage(folder: &Location, cx: &mut Context<Self>) {
        let (tab, opening) = explorer::explorer(cx).update(cx, |e, cx| {
            let tab = e.active_tab_id();
            if !e.current_location().same(folder) {
                let options = explorer::NavOptions::in_tab(tab);
                return (tab, e.navigate_task(folder.clone(), options, cx));
            }
            // A search's results are in the folder's place.
            if e.active_tab().is_some_and(|tab| tab.find.is_some()) {
                e.clear_find_in(tab, cx);
            }
            (tab, Task::ready(true))
        });
        cx.spawn(async move |_, cx| {
            if !opening.await {
                return;
            }
            cx.update(|cx| {
                // One that Windows keeps closed says so in the map's place, unless the index knows what is in it.
                let is_listed = |tab: &Tab| tab.shows_a_folder() && tab.listing.is_some();
                if explorer::explorer(cx).read(cx).tab(tab).is_some_and(is_listed) {
                    time_machine::set(cx, tab, false);
                    disk_usage::set(cx, tab, true);
                }
            });
        })
        .detach();
    }

    /// Restores the items at `paths` from the Recycle Bin shown in the active tab.
    fn restore_paths(e: &mut Explorer, paths: &[PathBuf], cx: &mut Context<Explorer>) {
        let entries = e
            .active_tab()
            .map(|tab| super::recycled_rows(tab, paths))
            .unwrap_or_default();
        Explorer::restore_recycled(&entries, cx).detach();
    }

    /// Zips the basket's items.
    fn zip_basket(window: &mut Window, cx: &mut Context<Self>) {
        // What was moved or deleted since is dropped first, then what is left is zipped.
        let pruning = explorer::explorer(cx).update(cx, Explorer::prune_basket);
        cx.spawn_in(window, async move |this, cx| {
            pruning.await;
            this.update_in(cx, |_, _, cx| {
                let paths = explorer::explorer(cx).read(cx).basket().to_vec();
                if !paths.is_empty() {
                    Self::compress(paths, explorer::CompressFormat::Zip, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks before the Recycle Bin is emptied for good.
    fn confirm_empty_recycle_bin(window: &mut Window, cx: &mut Context<Self>) {
        dialogs::confirm(
            window,
            cx,
            t!("Empty the Recycle Bin"),
            t!("Delete everything in the Recycle Bin for good? It can't be restored afterwards."),
            // For translators: the button that empties the Recycle Bin. One word will do: the verb of "Empty the Recycle Bin".
            t!("Empty the bin"),
            dialogs::Question::Danger,
            |_, cx| Self::explorer(cx, |e, cx| e.empty_recycle_bin(cx).detach()),
        );
    }

    /// Opens `path`, a file on disk, the way `how` says.
    fn open_on_disk(path: &Path, how: &explorer::OpenHow, cx: &mut Context<Self>) {
        Self::explorer(cx, |e, cx| {
            e.open_on_disk(path, how, cx).detach();
        });
    }

    /// Opens `path` the way `how` says, a copy of it when `extract_first` (it is inside an archive or on a phone).
    fn open_item(path: &Path, extract_first: bool, how: explorer::OpenHow, cx: &mut Context<Self>) {
        if extract_first {
            Self::open_archived(path, how, cx);
        } else {
            Self::open_on_disk(path, &how, cx);
        }
    }

    /// Opens `path` with the app the person picks: a copy of it from an archive or a phone.
    fn open_with_picker(path: &Path, cx: &mut Context<Self>) {
        if Self::opens_copies(cx) {
            Self::open_archived(path, explorer::OpenHow::Picker, cx);
        } else {
            Self::open_on_disk(path, &explorer::OpenHow::Picker, cx);
        }
    }

    /// Puts `paths` in the basket, with a snap under the finger.
    fn add_to_basket(paths: &[String], cx: &mut Context<Self>) {
        haptics::trigger(
            HapticCue::BasketSnap,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        Self::explorer(cx, |e, cx| e.add_to_basket(paths.to_vec(), cx));
    }

    /// Copies or moves `paths` to the other pane.
    fn to_other_pane(paths: Vec<PathBuf>, kind: JobKind, cx: &mut Context<Self>) {
        Self::explorer(cx, |e, cx| e.copy_to_other_pane(kind, Some(paths), cx).detach());
    }

    /// Runs what the menus' host tells the window, from its menus and from
    /// [`menus::run`](crate::components::menus::run) (the Ctrl+K palette, the preview's Unblock).
    pub(crate) fn menu_command(event: &MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // The Recycle Bin.
            MenuEvent::Restore { paths } => Self::explorer(cx, |e, cx| Self::restore_paths(e, paths, cx)),
            MenuEvent::EmptyRecycleBin => Self::confirm_empty_recycle_bin(window, cx),
            // Pasting, the basket, and sending items to another folder.
            MenuEvent::PasteInto { folder } => Self::explorer(cx, |e, cx| e.paste(Some(folder), cx).detach()),
            MenuEvent::PasteIntoEach { folders } => Self::explorer(cx, |e, cx| e.paste_into_each(folders, cx).detach()),
            MenuEvent::PasteQueued { folder } => Self::explorer(cx, |e, cx| e.paste_queued(Some(folder), cx).detach()),
            MenuEvent::PasteAsLink { folder } => {
                Self::explorer(cx, |e, cx| e.paste_as_links(Some(folder), cx).detach());
            }
            MenuEvent::BasketAdd { paths } => Self::add_to_basket(paths, cx),
            MenuEvent::BasketMove => Self::explorer(cx, |e, cx| e.basket_to_here(JobKind::Move, cx).detach()),
            MenuEvent::BasketCopy => Self::explorer(cx, |e, cx| e.basket_to_here(JobKind::Copy, cx).detach()),
            MenuEvent::BasketRename => Self::explorer(cx, |e, cx| e.basket_batch_rename(cx).detach()),
            MenuEvent::BasketEmpty => Self::explorer(cx, Explorer::empty_basket),
            MenuEvent::BasketRemove { path } => Self::explorer(cx, |e, cx| e.remove_from_basket(path, cx)),
            MenuEvent::BasketZip => Self::zip_basket(window, cx),
            MenuEvent::CopyToOtherPane { paths, kind } => Self::to_other_pane(paths.to_vec(), *kind, cx),
            MenuEvent::ChooseSendTo { paths, kind } => Self::choose_send_to(paths.to_vec(), *kind, window, cx),
            // New items and renames.
            MenuEvent::NewTextDocument => Self::new_of_kind(".txt", cx),
            MenuEvent::NewOfKind { ext } => Self::new_of_kind(ext, cx),
            MenuEvent::NewFolderNamed { name } => Self::explorer(cx, |e, cx| e.new_folder_named(name, cx).detach()),
            MenuEvent::PutInNewFolder { items } => {
                Self::explorer(cx, |e, cx| e.put_in_new_folder(Some(items), cx).detach());
            }
            MenuEvent::TakeOut { folder } => Self::explorer(cx, |e, cx| e.take_out(folder, cx).detach()),
            MenuEvent::RenameAs { items, pattern, now } => quick::rename_as(window, cx, items.to_vec(), pattern, *now),
            MenuEvent::BatchRenameFolder => Self::explorer(cx, Explorer::batch_rename_folder),
            MenuEvent::EditQuickNames => Self::open_settings_at(Some("quick-names"), window, cx),
            MenuEvent::EditMenuRows => Self::open_settings_at(Some("menu-rows"), window, cx),
            // Marks.
            MenuEvent::SetLabel { paths, label } => {
                crate::marking::set_label(paths.to_vec(), label.clone(), window, cx);
            }
            MenuEvent::EditTags { paths } => dialogs::tags::open(window, cx, paths.to_vec()),
            MenuEvent::EditComment { paths } => dialogs::comment::open(window, cx, paths.to_vec()),
            MenuEvent::CopyMarks { path } => crate::marking::copy_marks(path, window, cx),
            MenuEvent::PasteMarks { paths } => crate::marking::paste_marks(paths.to_vec(), window, cx),
            MenuEvent::ClearMarks { paths } => crate::marking::clear_marks(paths.to_vec(), window, cx),
            MenuEvent::ImportMarks { source } => dialogs::marks_import::open(window, cx, source.clone()),
            MenuEvent::ExportMarks { folder } => dialogs::marks_export::open(window, cx, folder.clone()),
            // Archives and disk images.
            MenuEvent::ExtractHere { path } => Self::explorer(cx, |e, cx| e.extract_here(path, cx).detach()),
            MenuEvent::Mount { path } => Self::explorer(cx, |e, cx| e.mount_image(path, None, cx).detach()),
            MenuEvent::Compress { paths, format } => Self::compress(paths.to_vec(), *format, cx),
            MenuEvent::CompressWithPassword { paths } => Self::compress_with_password(paths.to_vec(), window, cx),
            // Opening, showing, searching, Recent.
            MenuEvent::OpenWithItsApp { path, extract_first } => {
                Self::open_item(path, *extract_first, explorer::OpenHow::Default, cx);
            }
            MenuEvent::OpenWithEditor {
                path,
                editor,
                extract_first,
            } => Self::open_item(path, *extract_first, explorer::OpenHow::Editor(editor.clone()), cx),
            MenuEvent::OpenWithPicker { path } => Self::open_with_picker(path, cx),
            MenuEvent::OpenInNewWindow { folder } => Self::explorer(cx, |e, cx| e.open_in_new_window(Some(folder), cx)),
            MenuEvent::OpenFileLocation { path } => Self::explorer(cx, |e, cx| e.reveal_in_app(path, cx).detach()),
            MenuEvent::ForgetRecent { paths } => {
                Self::explorer(cx, |e, cx| e.forget_recent(paths.to_vec(), cx).detach());
            }
            MenuEvent::RevealInFileExplorer { paths } => {
                Self::explorer(cx, |e, cx| e.reveal_in_file_explorer(paths.to_vec(), cx).detach());
            }
            MenuEvent::RevealArchive { archive } => Self::explorer(cx, |e, cx| {
                e.reveal_in_file_explorer(vec![archive.clone()], cx).detach();
            }),
            MenuEvent::SearchText { folder } => Self::search_in(folder, window, cx),
            // Looking into files and folders: their history, what they hold, their checksums, two side by side.
            MenuEvent::Timeline { folder } => dialogs::timeline::open(window, cx, folder.clone()),
            MenuEvent::OpenTimeMachine { folder } => Self::open_time_machine(folder, cx),
            MenuEvent::History { folder } => dialogs::history::open(window, cx, folder),
            MenuEvent::PreviousVersions { path } => Self::previous_versions(path.clone(), window, cx),
            MenuEvent::Cleanup { folder } => dialogs::cleanup::open(window, cx, &Location::parse(folder)),
            MenuEvent::XRay { path } => dialogs::xray::open(window, cx, path.clone()),
            MenuEvent::CheckSums { path } => dialogs::check_sums::open(window, cx, path.clone()),
            MenuEvent::Compare { left, right } => dialogs::compare_files::open(window, cx, left.clone(), right.clone()),
            // Doing things to files and folders.
            MenuEvent::FolderIcon { folder } => dialogs::folder_icon::open(folder.clone(), window, cx, |_, _| {}),
            MenuEvent::FolderSizes => Self::explorer(cx, toggle_sizes),
            MenuEvent::DiskUsage { folder } => Self::open_disk_usage(folder, cx),
            MenuEvent::Share { paths } => Self::windows_share(paths.to_vec(), window, cx),
            MenuEvent::Unblock { paths } => Self::unblock(paths.to_vec(), window, cx),
            MenuEvent::CopyPicture { path } => preview::picture::copy_picture(path, window, cx).detach(),
            MenuEvent::CopyTextIn { path } => Self::copy_text_in(path, window, cx),
            MenuEvent::SetWallpaper { path } => Self::explorer(cx, |e, cx| e.set_wallpaper(path, cx).detach()),
            MenuEvent::SetOwnWallpaper { paths } => crate::components::wallpaper::set(paths.to_vec(), window, cx),
            MenuEvent::Rotate { paths, turn } => {
                Self::explorer(cx, |e, cx| e.rotate_pictures(paths.to_vec(), *turn, cx).detach());
            }
            MenuEvent::CloudPin { paths, state } => {
                Self::explorer(cx, |e, cx| e.cloud_pin(paths.to_vec(), pin_state(*state), cx).detach());
            }
            // Connections to other machines.
            MenuEvent::EditConnection { id } => dialogs::remote::open_edit(window, cx, id),
            MenuEvent::RemoveConnection { id } => dialogs::remote::remove_remote(window, cx, id),
            // The person's own commands.
            MenuEvent::CustomCommand { id, targets } => Self::run_custom_command(id, targets, window, cx),
            MenuEvent::PluginCommand {
                plugin,
                label,
                title,
                targets,
            } => {
                let (plugin, label, title) = (plugin.clone(), label.clone(), title.clone());
                dialogs::plugin::run(plugin, label, title, targets.clone(), window, cx);
            }
        }
    }

    /// Runs the command `id` of Settings on `targets`. A menu that was open while it was removed there can still name
    /// it.
    fn run_custom_command(id: &str, targets: &Arc<[Target]>, window: &mut Window, cx: &mut Context<Self>) {
        let commands = &state::settings(cx).custom_commands;
        let Some(command) = commands.iter().find(|command| command.id == id).cloned() else {
            window.push_notification(Notification::error(t!("That command is no longer in Settings")), cx);
            return;
        };
        notices::report(
            t!("Couldn't run “{name}”", name = command.label),
            glint_core::shell::run_custom_command(command, targets.clone()),
            window,
            cx,
        );
    }

    /// "Unblock": takes Windows' "downloaded" mark off the files, forgets what was known about them and the copies
    /// that were extracted with the mark, and has the previews Windows refused for the mark asked for again.
    fn unblock(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            // The files are paths; the notice and the facts kept about them are named as text.
            let texts: Vec<String> = paths.iter().map(into_text).collect();
            let mut failed = Vec::new();
            for (path, text) in paths.iter().zip(&texts) {
                let work = glint_core::xray::remove_ntfs_stream(path.clone(), "Zone.Identifier".to_string());
                if let Err(reason) = core_bridge::call(work).await {
                    failed.push((text.as_str(), reason.to_string()));
                }
            }
            // The marks are off whatever became of this window, so what was known of them goes too: only the
            // words need the window.
            AsyncApp::update(cx, |cx| {
                if let Some(aware) = crate::aware::try_shared(cx) {
                    aware.update(cx, |aware, _| texts.iter().for_each(|text| aware.forget(text)));
                }
                preview::unblocked(&paths, cx);
                Self::explorer(cx, |explorer, _| explorer.forget_ready_drag());
            });
            let notice = match unblock_failure(&failed) {
                Some((title, reason)) => Notification::error(reason).title(title),
                None => Notification::success(t!("Unblocked")),
            };
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
        })
        .detach();
    }

    /// Windows' own Share flyout for `paths` (files), or a notice that says why it didn't open.
    fn windows_share(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let owner = core_bridge::main_window(cx);
        cx.spawn_in(window, async move |_, cx| {
            let shared = match owner {
                // glint-core runs the flyout on the UI thread's message pump, not in a GPUI callback.
                Some(owner) => core_bridge::call(glint_core::shell::windows_share(
                    owner,
                    paths.into_iter().map(PathBuf::from).collect(),
                ))
                .await
                .map_err(|e| e.to_string()),
                None => Err(t!("Windows didn't answer").to_string()),
            };
            if let Err(reason) = shared {
                cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(reason).title(t!("Couldn't open Windows' Share")),
                        cx,
                    );
                })
                .ok();
            }
        })
        .detach();
    }

    /// "Copy the text in it": what Windows reads in the picture, through the preview's OCR, on the clipboard. The
    /// text goes there even if this window closed to the tray meanwhile, as only the words need the window.
    fn copy_text_in(path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let reading = (preview::sources::sources(cx).ocr)(Path::new(path));
        cx.spawn_in(window, async move |_, cx| {
            let text = reading.await;
            let notice = AsyncApp::update(cx, |cx| match text {
                Ok(text) if !text.is_empty() => match clipboard::copy_text(cx, text.as_str().replace('\n', "\r\n")) {
                    Ok(()) => Notification::success(t!("Copied the text in the picture")),
                    Err(clipboard::NotCopied) => clipboard::not_copied(t!("Couldn't copy the text in the picture")),
                },
                Ok(_) => Notification::info(t!("Windows found no text in the picture")),
                Err(reason) => Notification::error(reason.to_string()).title(t!("Couldn't read the picture")),
            });
            // A window closed meanwhile has no one to tell.
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
        })
        .detach();
    }

    /// "Move or copy to": the items go to `folder` (the explorer counts the place, as for every copy and move).
    fn send_to(paths: Vec<PathBuf>, folder: &Path, kind: JobKind, cx: &mut Context<Self>) {
        let action = match kind {
            JobKind::Copy => DropAction::Copy,
            JobKind::Move => DropAction::Move,
        };
        Self::explorer(cx, |_, cx| Explorer::drop_files(paths, folder, action, cx).detach());
    }

    /// "Choose a folder…": asks where, then moves or copies there.
    fn choose_send_to(paths: Vec<PathBuf>, kind: JobKind, window: &mut Window, cx: &mut Context<Self>) {
        let title = match kind {
            JobKind::Move => t!("Move to"),
            JobKind::Copy => t!("Copy to"),
        };
        let options = pickers::Options::new()
            .title(title.to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_folder(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(folder) = pickers::chosen(picked, cx).await {
                // The folder picker names its folder as text.
                this.update(cx, |_, cx| Self::send_to(paths, Path::new(&folder), kind, cx))
                    .ok();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
