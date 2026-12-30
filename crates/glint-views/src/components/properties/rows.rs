//! What a Properties window says, from what is known by now. What isn't known has no row.

use super::Known;
use crate::components::preview::details::{Link, Row, media_rows, size_and_bytes};
use crate::{i18n, t};
use glint_core::media::PLACE;
use glint_core::properties::Contents;
use glint_model::aware::Signer;
use glint_model::english;
use glint_model::file_types::type_label;
use glint_model::format::{format_full_date, format_size, plural, plural_sentence};
use glint_model::num::usize_from_u64;
use glint_model::paths::{into_text, parent_path};
use glint_win::security::Extent;
use gpui_kit::SharedString;

/// Rows with a heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Section {
    pub title: SharedString,
    pub rows: Vec<Row>,
}

/// What the items are called together: the name of the only one, or how many there are.
pub(super) fn name(known: &Known) -> String {
    match known.basics.only() {
        Some(only) => only.entry.name.clone(),
        None => plural(known.basics.items.len(), "item"),
    }
}

/// The line under the name: what the items are, how large, and what is in them.
pub(super) fn line(known: &Known) -> String {
    let mut facts = Vec::from_iter(one_type(known));
    if let Some((contents, _)) = &known.contents {
        facts.push(format_size(contents.size));
        if known.basics.has_folder() {
            facts.push(counts(contents));
        }
    }
    i18n::join(&facts, i18n::Separator::Dot)
}

/// What the items are, when all of them are the same.
fn one_type(known: &Known) -> Option<String> {
    let first = known.basics.items.first().filter(|_| known.basics.is_one_type)?;
    Some(type_label(&first.entry))
}

/// "4,178 files and 480 folders".
fn counts(contents: &Contents) -> String {
    let (files, folders) = (usize_from_u64(contents.files), usize_from_u64(contents.folders));
    let mut counts = Vec::new();
    if files > 0 || folders == 0 {
        counts.push(plural(files, "file"));
    }
    if folders > 0 {
        counts.push(plural(folders, "folder"));
    }
    i18n::list(&counts)
}

/// Where the items are, how large they are and since when.
pub(super) fn general(known: &Known) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut say = |key: &'static str, value: Option<String>, link: Option<Link>| {
        let value = value.filter(|value| !value.is_empty());
        rows.extend(value.map(|value| Row::new(key, value, link)));
    };
    // For translators: a row of a file's properties: the app that opens such files, as "Photos".
    say(english!("Opens with"), known.basics.opens_with.clone(), None);
    // For translators: a row of a file's properties: where a symbolic link leads.
    say(english!("Points to"), known.basics.target.clone(), None);
    match one_folder(known) {
        Some(folder) => say(english!("Location"), Some(folder), Some(Link::Folder)),
        // For translators: said in place of the folder that several items are in.
        None => say(english!("Location"), Some(t!("Different folders").to_string()), None),
    }
    if let Some((contents, is_whole)) = &known.contents {
        let size = if *is_whole {
            size_and_bytes(contents.size)
        } else {
            // For translators: how large a folder is as far as it was counted, as "3.9 GB so far…".
            t!("{size} so far…", size = format_size(contents.size))
        };
        say(english!("Size"), Some(size.to_string()), None);
        let on_disk = is_whole.then(|| size_and_bytes(contents.on_disk).to_string());
        // For translators: a row of a file's properties: how much of the drive it takes, which can be more or less than its
        // size.
        say(english!("Size on disk"), on_disk, None);
        if known.basics.has_folder() {
            // For translators: a row of a folder's properties, as "Contains: 4,178 files and 480 folders".
            say(english!("Contains"), Some(counts(contents)), None);
        }
        let unread = (contents.unread > 0).then(|| {
            let count = usize_from_u64(contents.unread);
            plural_sentence(
                count,
                "{n} folder that can't be opened",
                "{n} folders that can't be opened",
                &[],
            )
        });
        // For translators: a row of a folder's properties, as "Not counted: 3 folders that can't be opened".
        say(english!("Not counted"), unread, None);
    }
    if let Some(only) = known.basics.only() {
        let dates = [
            // For translators: when a file was made.
            (english!("Created"), only.created),
            (english!("Modified"), only.entry.modified),
            // For translators: when a file was last opened.
            (english!("Accessed"), only.accessed),
        ];
        for (key, date) in dates {
            say(key, (date != 0).then(|| format_full_date(date)), None);
        }
    }
    let signature = known.signer.as_ref().map(|signer| match signer {
        Signer::Signed(name) => name.clone(),
        Signer::Unsigned => t!("Not signed").to_string(),
        Signer::Broken => t!("Signature is broken").to_string(),
        Signer::Revoked => t!("Signature was revoked").to_string(),
    });
    // For translators: a row of a program's properties: who signed it, as "Microsoft Corporation".
    say(english!("Signature"), signature, None);
    rows
}

/// The folder that all the items are in.
fn one_folder(known: &Known) -> Option<String> {
    let first = known.basics.items.first().filter(|_| known.basics.is_one_folder)?;
    Some(parent_path(&into_text(&first.entry.path)))
}

/// What a file says of itself: as Windows tells it in its own language, or as Glint reads it.
pub(super) fn details(known: &Known) -> Vec<Section> {
    let told = || known.details.iter().flat_map(|group| &group.details);
    let is_told = |names: &[&str]| told().any(|one| names.contains(&one.name.as_str()));
    // Windows says of some kinds of video only how long they are.
    let windows_knows = is_told(&[
        "System.Image.Dimensions",
        "System.Video.FrameWidth",
        "System.Audio.EncodingBitrate",
    ]);
    let mut own = Vec::new();
    if let Some(media) = &known.media {
        // The place leads to a map.
        own.extend(media_rows(&media.rows, media.place).filter(|row| !windows_knows || row.key == PLACE));
    }
    let has_place = own.iter().any(|row| row.key == PLACE);
    let groups = known.details.iter().filter(|group| match group.name.as_str() {
        "System.PropGroup.Video" => windows_knows || own.is_empty(),
        "System.PropGroup.GPS" => !has_place,
        _ => true,
    });
    let groups = groups.map(|group| Section {
        title: group.label.clone().into(),
        rows: Vec::from_iter(group.details.iter().map(|one| Row {
            key: "",
            label: one.label.clone().into(),
            value: one.value.clone(),
            link: None,
        })),
    });
    let mut sections = Vec::from_iter(groups);
    if !own.is_empty() {
        sections.insert(
            0,
            Section {
                title: t!("Details"),
                rows: own,
            },
        );
    }
    sections
}

/// Whose the item is, and who may do what with it: the accounts that may do the same share a row.
pub(super) fn permissions(known: &Known) -> Option<Section> {
    let rights = known.rights.as_ref()?;
    // For translators: a row of a file's properties: the account whose file it is.
    let mut rows = vec![Row::new(english!("Owner"), rights.owner.clone(), None)];
    let mut row = |is_allowed: bool, extent: Extent, who: String| {
        let what = words(extent);
        rows.push(Row {
            key: "",
            label: if is_allowed {
                what
            } else {
                // For translators: what an account may not do with a file, as "Denied: Write".
                t!("Denied: {what}", what = what)
            },
            value: who,
            link: None,
        });
    };
    match &rights.list {
        // For translators: said of a file that has no permissions, with which everyone may do everything.
        None => row(true, Extent::Full, t!("Everyone").to_string()),
        Some(list) => {
            let mut kinds: Vec<(bool, Extent)> = list.iter().map(|right| (right.is_allowed, right.extent)).collect();
            // What is denied counts before what is allowed.
            kinds.sort_unstable();
            kinds.dedup();
            for kind in kinds {
                let same = list.iter().filter(|right| (right.is_allowed, right.extent) == kind);
                let who: Vec<&str> = same.map(|right| right.who.as_str()).collect();
                row(kind.0, kind.1, i18n::list(&who));
            }
        }
    }
    Some(Section {
        title: t!("Permissions"),
        rows,
    })
}

/// What an account may do, as Windows' Security tab calls it.
fn words(extent: Extent) -> SharedString {
    match extent {
        // For translators: what an account may do with a file, as Windows' Security tab calls it.
        Extent::Full => t!("Full control"),
        // For translators: what an account may do with a file, as Windows' Security tab calls it: change and delete it.
        Extent::Modify => t!("Modify"),
        // For translators: what an account may do with a file, as Windows' Security tab calls it.
        Extent::ReadAndRun => t!("Read & execute"),
        // For translators: what an account may do with a file.
        Extent::ReadAndWrite => t!("Read & write"),
        // For translators: what an account may do with a file.
        Extent::Read => t!("Read"),
        // For translators: what an account may do with a file.
        Extent::Write => t!("Write"),
        // For translators: what an account may do with a file, as Windows' Security tab calls it: something that has no
        // name of its own.
        Extent::Special => t!("Special permissions"),
    }
}

/// What is kept beside the file's own contents, and how large each is.
pub(super) fn streams(known: &Known) -> Option<Section> {
    let streams = &known.basics.streams;
    let rows = streams.iter().map(|(name, size)| Row {
        key: "",
        label: name.clone().into(),
        value: format_size(*size),
        link: None,
    });
    (!streams.is_empty()).then(|| Section {
        // For translators: a heading over the data that programs keep beside a file's own, which NTFS calls streams.
        title: t!("NTFS streams"),
        rows: rows.collect(),
    })
}
