//! The commands that do things to files, and the tools: what the palette offers for the selection and the folder shown.

use super::groups::{Place, menu};
use super::{ActionMaker, Command, Inputs, Kind, Run, shortcut_of};
use crate::actions;
use crate::components::menus::kinds::{is_marks_file, on_disk};
use crate::components::menus::{CompressFormat, MenuEvent, custom, key_text, plugins, why_not_clean_up};
use crate::explorer::JobKind;
use crate::kit::prelude::*;
use crate::t;
use glint_model::custom::{Menu, Target};
use glint_model::entries::{FileEntry, is_archive_file, is_archived};
use glint_model::file_types::PreviewKind;
use glint_model::paths::into_text;
use glint_model::plugins::{Plugin, PluginCommand, Search};
use std::cell::LazyCell;
use std::path::PathBuf;
use std::sync::Arc;

/// Whether "Convert the selected text files to UTF-8" is offered. It is for a selection of text files on disk, none a
/// folder, nor in an archive, the Recycle Bin or a closed folder, which can't be rewritten where they are.
pub(super) fn converts_to_utf8(entries: &[FileEntry]) -> bool {
    !entries.is_empty()
        && entries
            .iter()
            .all(|e| !e.dir && on_disk(e) && glint_model::file_types::kind_of(e).preview == Some(PreviewKind::Text))
}

/// The paths of `entries` as text, which the commands' events carry.
fn paths_of(entries: &[FileEntry]) -> Vec<String> {
    entries.iter().map(|e| into_text(e.path.clone())).collect()
}

/// "Share", what the selection can be turned into (compressed, extracted, converted), and what puts it in a new folder
/// or takes everything out of the folder selected.
pub(super) fn share_and_files(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let entries = inputs.chosen_entries.as_slice();
    let all = paths_of(entries);
    let shared: Arc<[String]> = all.as_slice().into();
    let on_disk_only = !inputs.listing.in_archive && !place.closed_items && !place.bin;
    let mut out: Vec<Command> = Vec::new();
    let mut add = |condition: bool, command: Command| {
        if condition {
            out.push(command);
        }
    };
    // Windows' Share takes files, not folders.
    add(
        on_disk_only && !entries.is_empty() && entries.iter().all(|e| !e.dir),
        menu(
            "share",
            t!("Share the selection…"),
            I::Share2,
            MenuEvent::Share { paths: shared.clone() },
        ),
    );
    // The zip file goes beside what is in it, where a server's shares have no room for one.
    add(
        on_disk_only && !entries.is_empty() && !place.shares.chosen,
        menu(
            "compress",
            t!("Compress the selection to a zip file"),
            I::FileArchive,
            MenuEvent::Compress {
                paths: shared,
                format: CompressFormat::Zip,
            },
        ),
    );
    if let [one] = entries {
        add(
            is_archive_file(one) && !inputs.listing.in_archive && !place.closed_items,
            menu(
                "extract",
                t!("Extract “{name}” here", name = one.name),
                I::ArchiveRestore,
                MenuEvent::ExtractHere { path: one.path.clone() },
            ),
        );
    }
    // Where New folder is offered too.
    let movable = place.writable() && !inputs.listing.finding && !place.shut();
    add(
        movable && inputs.selection.chosen,
        Command::action(
            "put-in-new-folder",
            t!("Put the selection in a new folder"),
            I::FolderPlus,
            || Box::new(actions::PutInNewFolder),
        ),
    );
    if let Some(folder) = &inputs.comes_apart {
        add(
            movable,
            menu(
                "take-out",
                t!("Take everything out of “{name}”", name = folder.name),
                I::FolderUp,
                MenuEvent::TakeOut { folder: folder.clone() },
            ),
        );
    }
    add(
        on_disk_only && entries.len() > 1 && entries.iter().all(|e| e.dir),
        menu(
            "paste-into-each",
            t!("Paste into each selected folder"),
            I::ClipboardPaste,
            MenuEvent::PasteIntoEach {
                folders: entries.iter().map(|e| e.path.clone()).collect(),
            },
        ),
    );
    add(
        converts_to_utf8(entries),
        Command::new(
            "to-utf8",
            t!("Convert the selected text files to UTF-8 (old Arabic, Cyrillic and other encodings)"),
            I::FileCheck,
            Kind::Action,
            Run::ToUtf8(all),
        ),
    );
    out
}

/// The marks of the selection: a label, tags, a comment, copied, pasted or cleared. They are
/// the menus' own events, which the workspace hands to `marking`.
pub(super) fn marks(inputs: &Inputs, place: &Place, labels: &[String]) -> Vec<Command> {
    use IconName as I;
    if !inputs.selection.chosen || inputs.listing.in_archive || place.bin || place.shares.chosen {
        return Vec::new();
    }
    // These commands' events carry paths as text.
    let paths: Arc<[String]> = inputs.selected.iter().map(into_text).collect();
    let with_key = |mut command: Command, key: Option<SharedString>| {
        command.shortcut = key;
        command
    };
    let mut out: Vec<Command> = Vec::new();
    for (index, name) in labels.iter().enumerate() {
        let key = actions::BINDINGS
            .iter()
            .find(|b| {
                (b.action)()
                    .as_any()
                    .downcast_ref::<actions::LabelSelection>()
                    .is_some_and(|l| l.index == index)
            })
            .map(|b| SharedString::from(key_text(b.keys)));
        out.push(with_key(
            menu(
                &format!("label-{index}"),
                t!("Label: {name}", name = name),
                I::Bookmark,
                MenuEvent::SetLabel {
                    paths: paths.clone(),
                    label: Some(name.clone()),
                },
            ),
            key,
        ));
    }
    let key_of = |maker: ActionMaker| shortcut_of(maker);
    out.push(with_key(
        menu(
            "label-none",
            t!("No label"),
            I::X,
            MenuEvent::SetLabel {
                paths: paths.clone(),
                label: None,
            },
        ),
        key_of(|| Box::new(actions::ClearLabel)),
    ));
    out.push(with_key(
        menu(
            "edit-tags",
            t!("Edit tags…"),
            I::Tag,
            MenuEvent::EditTags { paths: paths.clone() },
        ),
        key_of(|| Box::new(actions::EditTags)),
    ));
    out.push(with_key(
        menu(
            "edit-comment",
            t!("Edit comment…"),
            I::PenLine,
            MenuEvent::EditComment { paths: paths.clone() },
        ),
        key_of(|| Box::new(actions::EditComment)),
    ));
    // The item the keyboard is on, else the first selected.
    if let Some(path) = inputs.focus_path.clone().or_else(|| paths.first().cloned()) {
        out.push(menu(
            "copy-marks",
            t!("Copy marks"),
            I::Copy,
            MenuEvent::CopyMarks { path },
        ));
    }
    out.push(menu(
        "paste-marks",
        t!("Paste marks"),
        I::ClipboardPaste,
        MenuEvent::PasteMarks { paths: paths.clone() },
    ));
    out.push(menu(
        "clear-marks",
        t!("Clear marks"),
        I::BrushCleaning,
        MenuEvent::ClearMarks { paths },
    ));
    out
}

/// Import marks… and Export marks…. Import is always offered, with the file when exactly one
/// marks file on disk is selected (named like one: nothing is read); Export is for a folder on this PC, the selected
/// one else the one the tab shows.
pub(super) fn marks_files(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let on_disk = !inputs.listing.in_archive && !place.bin && !place.closed_items;
    // Marks are read by the path as text, so a file whose path isn't Unicode isn't offered.
    let source = match inputs.chosen_entries.as_slice() {
        [only] if on_disk && !only.dir && !is_archived(only) && is_marks_file(&only.name) => {
            only.path.to_str().map(str::to_owned)
        }
        _ => None,
    };
    let mut import = menu(
        "import-marks",
        t!("Import marks…"),
        I::FileUp,
        MenuEvent::ImportMarks { source },
    );
    import.detail = Some(t!("From XYplorer's tag.dat or a Glint marks file"));
    let mut out = vec![import];
    if place.writable() && !place.bin && !inputs.listing.finding {
        // Marks are kept by the path as text.
        let folder = match inputs.chosen_entries.as_slice() {
            [only] if only.dir && !is_archived(only) => into_text(only.path.clone()),
            _ => inputs.path.text().into_owned(),
        };
        let mut export = menu(
            "export-marks",
            t!("Export marks…"),
            I::FileDown,
            MenuEvent::ExportMarks { folder },
        );
        export.detail = Some(t!("Labels, tags and comments into one file, for XYplorer too"));
        out.push(export);
    }
    out
}

/// What can be done with the selection in another folder: it can be moved there and copied, only copied, or neither.
pub(super) fn goes_elsewhere(inputs: &Inputs, place: &Place) -> Option<JobKind> {
    if place.bin || !inputs.selection.chosen {
        return None;
    }
    let stays = inputs.listing.in_archive || place.shut() || place.shares.chosen;
    Some(if stays { JobKind::Copy } else { JobKind::Move })
}

/// Copy or move the selection into the folder of the other pane.
pub(super) fn to_the_other_pane(inputs: &Inputs, place: &Place) -> Vec<Command> {
    let mut out = Vec::new();
    let Some(goes) = goes_elsewhere(inputs, place).filter(|_| place.other.is_some()) else {
        return out;
    };
    let selected: Arc<[PathBuf]> = inputs.selected.as_slice().into();
    out.push(menu(
        "copy-other",
        t!("Copy the selection to the other pane"),
        IconName::CopyPlus,
        MenuEvent::CopyToOtherPane {
            paths: selected.clone(),
            kind: JobKind::Copy,
        },
    ));
    if goes == JobKind::Move {
        out.push(menu(
            "move-other",
            t!("Move the selection to the other pane"),
            IconName::FolderOutput,
            MenuEvent::CopyToOtherPane {
                paths: selected,
                kind: JobKind::Move,
            },
        ));
    }
    out
}

/// Terminal, editors, File Explorer.
pub(super) fn tools(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    let folder = &inputs.path;
    let mut out: Vec<Command> = Vec::new();
    if place.writable() && !place.shut() {
        out.push(Command::new(
            "terminal",
            t!("Open in Terminal"),
            I::SquareTerminal,
            Kind::Action,
            Run::Terminal(folder.clone()),
        ));
    }
    if place.writable() && !place.shut() {
        for opener in &inputs.openers {
            out.push(Command::new(
                format!("open-in-{}", opener.id),
                t!("Open this folder in {name}", name = opener.name),
                if opener.terminal { I::SquareTerminal } else { I::Code },
                Kind::Action,
                Run::OpenIn {
                    opener: opener.id.to_string(),
                    name: opener.name.to_string(),
                    path: folder.to_path_buf(),
                },
            ));
        }
    }
    if let Some(archive) = &inputs.archive_outer {
        out.push(menu(
            "explorer-archive",
            t!("Show the archive in File Explorer"),
            I::FileArchive,
            MenuEvent::RevealArchive {
                archive: archive.clone(),
            },
        ));
    }
    // File Explorer lists a server's shares too.
    if place.writable() || place.shares.listed {
        out.push(Command::new(
            "explorer",
            t!("Open in File Explorer"),
            I::FolderSearch,
            Kind::Action,
            Run::FileExplorer(folder.clone()),
        ));
    }
    out
}

/// The commands the person added to the right-click menus and those of plugins, each once: for what is selected when that
/// menu has it, else for the folder shown.
pub(super) fn custom_commands(inputs: &Inputs, place: &Place) -> Vec<Command> {
    if inputs.custom.is_empty() && inputs.plugins.is_empty() {
        return Vec::new();
    }
    let chosen = inputs.chosen_entries.as_slice();
    let on_chosen = (!chosen.is_empty() && chosen.iter().all(on_disk)).then(|| custom::menu_of(chosen));
    let on_folder = (place.writable() && !place.shut()).then_some(Menu::Folder);
    // Made for the first command that runs on them: a hundred thousand files can be selected.
    let items = LazyCell::new(|| custom::items(chosen));
    let folder = LazyCell::new(|| custom::folder(inputs.path.to_path_buf()));
    let targets = |is_for_chosen: bool, is_for_folder: bool| -> Option<&Arc<[Target]>> {
        if is_for_chosen {
            Some(&items)
        } else {
            is_for_folder.then(|| &*folder)
        }
    };
    let added = inputs.custom.iter().filter_map(|command| {
        let is_in = |menu| command.is_in(menu);
        let targets = targets(on_chosen.is_some_and(is_in), on_folder.is_some_and(is_in))?;
        Some(menu(
            &format!("custom-{}", command.id),
            command.label.clone(),
            custom::icon_of(command).icon,
            custom::event(command, targets),
        ))
    });
    let around = &inputs.around;
    let in_chosen = on_chosen.map(|menu| plugins::in_menu_of(menu, chosen, &around.chosen));
    let in_folder = on_folder.map(|_| plugins::in_folder_menu(&around.folder));
    let of_plugins = inputs.plugins.iter().flat_map(|plugin| {
        let listed = |command: &PluginCommand| {
            let is_for_chosen = in_chosen.as_ref().is_some_and(|is_in| is_in(command));
            let is_for_folder = in_folder.as_ref().is_some_and(|is_in| is_in(command));
            let targets = targets(is_for_chosen, is_for_folder)?;
            let label = &command.command.label;
            let mut row = menu(
                &format!("plugin:{}:{label}", plugin.id),
                plugins::title_of(plugin, command),
                plugins::icon_of(command),
                plugins::event(plugin, command, targets),
            );
            row.detail = Some(plugin.title().to_owned().into());
            Some(row)
        };
        plugin.commands.iter().filter_map(listed).collect::<Vec<_>>()
    });
    added.chain(of_plugins).collect()
}

/// The searches of plugins that a keyword begins, for who doesn't know it.
pub(super) fn keywords(plugins: &[Plugin]) -> Vec<Command> {
    let of_one = |plugin: &Plugin| {
        let line = |search: &Search| {
            let keyword = search.keyword.clone()?;
            let mut line = Command::new(
                format!("plugin:{}:search:{}", plugin.id, search.label),
                plugin.say(&search.label).to_owned(),
                IconName::Search,
                Kind::Action,
                Run::Keyword {
                    plugin: plugin.id.clone(),
                    title: plugin.title().to_owned().into(),
                    keyword: keyword.clone(),
                },
            );
            line.shortcut = Some(keyword.into());
            line.detail = Some(plugin.title().to_owned().into());
            Some(line)
        };
        plugin.searches.iter().filter_map(line).collect::<Vec<_>>()
    };
    plugins.iter().flat_map(of_one).collect()
}

/// X-Ray, comparing, the folder's history and cleaning up.
pub(super) fn inspect_and_clean(inputs: &Inputs, place: &Place) -> Vec<Command> {
    use IconName as I;
    // The dialogs are handed the folder as text.
    let folder = inputs.path.text().into_owned();
    let on_disk_only = !inputs.listing.in_archive;
    let here = place.writable() && !place.shut();
    let mut out: Vec<Command> = Vec::new();
    let mut add = |condition: bool, command: Command| {
        if condition {
            out.push(command);
        }
    };
    let xray = inputs
        .focus_path
        .clone()
        .or_else(|| inputs.selected.first().map(into_text));
    add(
        on_disk_only && !place.closed_items && xray.is_some(),
        menu(
            "file-xray",
            t!("File X-Ray"),
            I::FingerprintPattern,
            MenuEvent::XRay {
                path: xray.unwrap_or_default(),
            },
        ),
    );
    if let Some(((_, left), (_, right))) = &inputs.pair {
        add(
            true,
            Command::action(
                "compare-files",
                t!("Compare “{left}” and “{right}”", left = left, right = right),
                I::GitCompareArrows,
                || Box::new(actions::CompareFiles),
            ),
        );
    }
    add(
        here,
        menu(
            "timeline",
            t!("Recent changes in this folder"),
            I::FileClock,
            MenuEvent::Timeline { folder: folder.clone() },
        ),
    );
    add(
        true,
        Command::action(
            "history",
            t!("Moved and deleted: where did a file go?"),
            I::ClockArrowLeft,
            || Box::new(actions::ShowHistory { query: String::new() }),
        ),
    );
    add(
        why_not_clean_up(&inputs.path, inputs.listing.in_archive, place.shut(), !place.writable()).is_none(),
        menu(
            "cleanup",
            t!("Clean up this folder: build output and package caches"),
            I::BrushCleaning,
            MenuEvent::Cleanup { folder },
        ),
    );
    out
}
