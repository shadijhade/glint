//! What the window does for the menus' commands, and the smaller things they start.

use super::{compress_format, pin_state, toggle_sizes, unblock_failure};
use crate::components::menus::MenuEvent;
use crate::components::{disk_usage, preview, time_machine};
use crate::dialogs::batch_rename::quick;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::platform::haptics::HapticCue;
use crate::platform::{haptics, pickers};
use crate::workspace::{MAIN, Workspace};
use crate::{core_bridge, dialogs, explorer, state, t};
use glint_core::host::Manager as _;
use glint_model::paths::same_path;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

impl Workspace {
    /// Opens the Time Machine on `folder` in the active tab.
    fn open_time_machine(target: String, cx: &mut Context<Self>) {
        let current_tab = explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .map(|t| (t.id, same_path(&t.path, &target)));
        if let Some((tab, here)) = current_tab {
            disk_usage::set(cx, tab, false);
            if !here {
                Self::explorer(cx, |e, cx| e.navigate(target, explorer::NavOptions::default(), cx));
            }
            time_machine::set(cx, tab, true);
        }
    }

    /// Restores the items at `paths` from the Recycle Bin shown in the active tab.
    fn restore_paths(e: &mut Explorer, paths: &[PathBuf], cx: &mut Context<Explorer>) {
        let entries: Vec<_> = e
            .active_tab()
            .map(|tab| {
                // A set: restoring or purging thousands of a big bin's items compared every row with each.
                let wanted: HashSet<&OsStr> = paths.iter().map(|path| path.as_os_str()).collect();
                tab.rows
                    .iter()
                    .filter(|entry| wanted.contains(entry.path.as_os_str()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        Explorer::restore_recycled(&entries, cx).detach();
    }

    /// Zips the basket's items.
    fn zip_basket(window: &mut Window, cx: &mut Context<Self>) {
        // What was moved or deleted since is dropped first, then what is left is zipped.
        let pruning = explorer::explorer(cx).update(cx, Explorer::prune_basket);
        cx.spawn_in(window, async move |this, cx| {
            pruning.await;
            this.update_in(cx, |_, window, cx| {
                let paths = explorer::explorer(cx).read(cx).basket().to_vec();
                if !paths.is_empty() {
                    Self::compress(paths, explorer::CompressFormat::Zip, window, cx);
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
            t!("Empty"),
            true,
            |_, cx| Self::explorer(cx, |e, cx| e.empty_recycle_bin(cx).detach()),
        );
    }

    /// Opens `path`, a file on disk, the way `how` says.
    fn open_on_disk(path: &Path, how: &explorer::OpenHow, cx: &mut Context<Self>) {
        Self::explorer(cx, |e, cx| {
            e.open_on_disk(path, how, cx).detach();
        });
    }

    /// Opens `path` with the app the person picks, extracting it first from an archive.
    fn open_with_picker(path: &Path, cx: &mut Context<Self>) {
        if Self::in_an_archive(cx) {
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

    /// Runs what the menus' host tells the window, from its menus and from
    /// [`menus::run`](crate::components::menus::run) (the Ctrl+K palette, the preview's Unblock).
    pub fn menu_command(event: &MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // A menu covers the preview pane: Windows' previewer (a window of its own) steps aside meanwhile.
            MenuEvent::Shown => preview::cover(cx),
            MenuEvent::Closed => preview::uncover(cx),
            // The Recycle Bin.
            MenuEvent::Restore { paths } => Self::explorer(cx, |e, cx| Self::restore_paths(e, paths, cx)),
            MenuEvent::EmptyRecycleBin => Self::confirm_empty_recycle_bin(window, cx),
            // Pasting, the basket, and sending items to another folder.
            MenuEvent::PasteInto { folder } => Self::explorer(cx, |e, cx| e.paste(Some(folder), cx).detach()),
            MenuEvent::PasteQueued { folder } => Self::explorer(cx, |e, cx| e.paste_queued(Some(folder), cx).detach()),
            MenuEvent::PasteAsLink { folder } => {
                Self::explorer(cx, |e, cx| e.paste_as_links(Some(folder), cx).detach());
            }
            MenuEvent::BasketAdd { paths } => Self::add_to_basket(paths, cx),
            MenuEvent::BasketMove => {
                Self::explorer(cx, |e, cx| e.basket_to_here(explorer::JobKind::Move, cx).detach());
            }
            MenuEvent::BasketCopy => {
                Self::explorer(cx, |e, cx| e.basket_to_here(explorer::JobKind::Copy, cx).detach());
            }
            MenuEvent::BasketRename => Self::explorer(cx, |e, cx| e.basket_batch_rename(cx).detach()),
            MenuEvent::BasketEmpty => Self::explorer(cx, Explorer::empty_basket),
            MenuEvent::BasketRemove { path } => Self::explorer(cx, |e, cx| e.remove_from_basket(path, cx)),
            MenuEvent::BasketZip => Self::zip_basket(window, cx),
            MenuEvent::CopyToOtherPane { paths, moving } => Self::explorer(cx, |e, cx| {
                e.copy_to_other_pane(*moving, Some(paths.clone()), cx).detach();
            }),
            MenuEvent::ChooseSendTo { paths, moving } => Self::choose_send_to(paths.clone(), *moving, window, cx),
            // New items and renames.
            MenuEvent::NewTextDocument => Self::new_of_kind(".txt", cx),
            MenuEvent::NewOfKind { ext } => Self::new_of_kind(ext, cx),
            MenuEvent::NewFolderNamed { name } => Self::explorer(cx, |e, cx| e.new_folder_named(name, cx).detach()),
            MenuEvent::RenameAs { items, pattern, now } => quick::rename_as(window, cx, items.clone(), pattern, *now),
            MenuEvent::BatchRenameFolder => Self::explorer(cx, Explorer::batch_rename_folder),
            MenuEvent::EditQuickNames => Self::open_settings_at(Some("quick-names"), window, cx),
            // Marks.
            MenuEvent::SetLabel { paths, label } => crate::marking::set_label(paths.clone(), label.clone(), window, cx),
            MenuEvent::EditTags { paths } => dialogs::tags::open(window, cx, paths.clone()),
            MenuEvent::EditComment { paths } => dialogs::comment::open(window, cx, paths.clone()),
            MenuEvent::CopyMarks { path } => crate::marking::copy_marks(path, window, cx),
            MenuEvent::PasteMarks { paths } => crate::marking::paste_marks(paths.clone(), window, cx),
            MenuEvent::ClearMarks { paths } => crate::marking::clear_marks(paths.clone(), window, cx),
            MenuEvent::ImportMarks { source } => dialogs::marks_import::open(window, cx, source.clone()),
            MenuEvent::ExportMarks { folder } => dialogs::marks_export::open(window, cx, folder.clone()),
            // Archives and disk images.
            MenuEvent::ExtractHere { path } => Self::explorer(cx, |e, cx| e.extract_here(path, cx).detach()),
            MenuEvent::Mount { path } => Self::explorer(cx, |e, cx| e.mount_image(path, None, cx).detach()),
            MenuEvent::OpenWithItsApp {
                path,
                extract_first: true,
            } => Self::open_archived(path, explorer::OpenHow::Default, cx),
            MenuEvent::OpenWithEditor {
                path,
                editor,
                extract_first: true,
            } => Self::open_archived(path, explorer::OpenHow::Editor(editor.clone()), cx),
            MenuEvent::Compress { paths, format } => {
                Self::compress(paths.clone(), compress_format(*format), window, cx);
            }
            MenuEvent::CompressWithPassword { paths } => Self::compress_with_password(paths.clone(), window, cx),
            // Opening, showing, searching, Recent.
            MenuEvent::OpenWithItsApp {
                path,
                extract_first: false,
            } => Self::open_on_disk(path, &explorer::OpenHow::Default, cx),
            MenuEvent::OpenWithEditor {
                path,
                editor,
                extract_first: false,
            } => Self::open_on_disk(path, &explorer::OpenHow::Editor(editor.clone()), cx),
            MenuEvent::OpenWithPicker { path } => Self::open_with_picker(path, cx),
            MenuEvent::OpenInNewWindow { path } => Self::explorer(cx, |e, cx| e.open_in_new_window(Some(path), cx)),
            MenuEvent::OpenFileLocation { path } => Self::explorer(cx, |e, cx| e.reveal_in_app(path, cx).detach()),
            MenuEvent::ForgetRecent { paths } => {
                Self::explorer(cx, |e, cx| e.forget_recent(paths.clone(), cx).detach());
            }
            MenuEvent::RevealInFileExplorer { paths } => {
                Self::explorer(cx, |e, cx| e.reveal_in_file_explorer(paths.clone(), cx).detach());
            }
            MenuEvent::RevealArchive { archive } => Self::explorer(cx, |e, cx| {
                e.reveal_in_file_explorer(vec![PathBuf::from(archive)], cx).detach();
            }),
            MenuEvent::SearchText { folder } => Self::search_in(folder, window, cx),
            // Looking into files and folders: their history, what they hold, their checksums, two side by side.
            MenuEvent::Timeline { folder } => dialogs::timeline::open(window, cx, folder.clone()),
            MenuEvent::OpenTimeMachine { folder } => Self::open_time_machine(folder.clone(), cx),
            MenuEvent::History { folder } => dialogs::history::open(window, cx, folder),
            MenuEvent::PreviousVersions { path } => Self::previous_versions(path.clone(), window, cx),
            MenuEvent::Cleanup { folder } => dialogs::cleanup::open(window, cx, folder),
            MenuEvent::XRay { path } => dialogs::xray::open(window, cx, path.clone()),
            MenuEvent::CheckSums { path } => dialogs::check_sums::open(window, cx, path.clone()),
            MenuEvent::Compare { left, right } => dialogs::compare_files::open(window, cx, left.clone(), right.clone()),
            // Doing things to files and folders.
            MenuEvent::FolderSizes => Self::explorer(cx, toggle_sizes),
            MenuEvent::Share { paths } => Self::windows_share(paths.clone(), window, cx),
            MenuEvent::Unblock { paths } => Self::unblock(paths.clone(), window, cx),
            MenuEvent::CopyTextIn { path } => Self::copy_text_in(path.clone(), window, cx),
            MenuEvent::SetWallpaper { path } => Self::explorer(cx, |e, cx| e.set_wallpaper(path, cx).detach()),
            MenuEvent::Rotate { paths, clockwise } => {
                Self::explorer(cx, |e, cx| e.rotate_pictures(paths.clone(), *clockwise, cx).detach());
            }
            MenuEvent::CloudPin { paths, state } => {
                let state = pin_state(*state);
                Self::explorer(cx, |e, cx| e.cloud_pin(paths.clone(), state, cx).detach());
            }
            // Connections to other machines.
            MenuEvent::EditConnection { id } => dialogs::remote::open_edit(window, cx, id),
            MenuEvent::RemoveConnection { id } => dialogs::remote::remove_remote(window, cx, id),
        }
    }

    /// "Unblock": takes Windows' "downloaded" mark off the files, forgets what was known about them, and has the
    /// previews Windows refused for the mark asked for again.
    fn unblock(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let mut failed = Vec::new();
            for path in &paths {
                let work = glint_core::xray::remove_ntfs_stream(path.into(), "Zone.Identifier".to_string());
                if let Err(reason) = core_bridge::run(work)
                    .await
                    .and_then(|inner| inner.map_err(|e| e.to_string()))
                {
                    failed.push((path.as_str(), reason));
                }
            }
            let _ = cx.update(|window, cx| {
                if let Some(aware) = crate::aware::try_shared(cx) {
                    aware.update(cx, |aware, _| paths.iter().for_each(|path| aware.forget(path)));
                }
                preview::unblocked(&paths, cx);
                let notice = match unblock_failure(&failed) {
                    Some((title, reason)) => Notification::error(reason).title(title),
                    None => Notification::success(t!("Unblocked")),
                };
                window.push_notification(notice, cx);
            });
        })
        .detach();
    }

    /// Windows' own Share flyout for `paths` (files), or a notice that says why it didn't open.
    fn windows_share(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.try_global::<core_bridge::Core>().and_then(|core| {
            core.app
                .window(MAIN)
                .or_else(|| core.app.windows().into_values().next())
        });
        cx.spawn_in(window, async move |_, cx| {
            let shared = match owner {
                // glint-core runs the flyout on the UI thread's message pump, not in a GPUI callback.
                Some(owner) => core_bridge::run(glint_core::shell::windows_share(
                    owner,
                    paths.into_iter().map(std::path::PathBuf::from).collect(),
                ))
                .await
                .and_then(|r| r.map_err(|e| e.to_string())),
                None => Err(t!("Windows didn't answer").to_string()),
            };
            if let Err(reason) = shared {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(reason).title(t!("Couldn't open Windows' Share")),
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    /// "Copy the text in it": what Windows reads in the picture, on the clipboard.
    fn copy_text_in(path: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let lines = core_bridge::run(glint_core::ocr::ocr_text(path.into()))
                .await
                .and_then(|inner| inner.map_err(|e| e.to_string()));
            let _ = cx.update(|window, cx| {
                let notice = match lines {
                    Ok(lines) if lines.iter().any(|line| !line.trim().is_empty()) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\r\n")));
                        Notification::success(t!("Copied the text in the picture"))
                    }
                    Ok(_) => Notification::info(t!("Windows found no text in the picture")),
                    Err(reason) => Notification::error(reason).title(t!("Couldn't read the picture")),
                };
                window.push_notification(notice, cx);
            });
        })
        .detach();
    }

    /// "Move or copy to": the items go to `folder` (the explorer counts the place, as for every copy and move).
    fn send_to(paths: Vec<PathBuf>, folder: &Path, moving: bool, cx: &mut Context<Self>) {
        Self::explorer(cx, |_, cx| Explorer::drop_files(paths, folder, moving, cx).detach());
    }

    /// "Choose a folder…": asks where, then moves or copies there.
    fn choose_send_to(paths: Vec<PathBuf>, moving: bool, window: &mut Window, cx: &mut Context<Self>) {
        let title = if moving { t!("Move to") } else { t!("Copy to") };
        let options = pickers::Options::new()
            .title(title.to_string())
            .owner(pickers::owner_of(window));
        let picked = pickers::open_folder(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(folder)) = picked.await {
                // The folder picker names its folder as text.
                let _ = this.update(cx, |_, cx| Self::send_to(paths, Path::new(&folder), moving, cx));
            }
        })
        .detach();
    }
}
