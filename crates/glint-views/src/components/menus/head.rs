//! What a menu's head says: the item's name, a line of facts, and its badges.
//!
//! Pure: everything is read from the entries, the answers and `Extras`, so a head is built without a window.
//! A fact is said only when it is known: unknown is nothing at all.

use super::event::MenuEvent;
use super::spec::{Badge, Head, HeadPicture, Run, Task, Tone};
use crate::i18n;
use crate::kit::prelude::*;
use crate::t;
use glint_model::aware::{Inside, Probed, Signer, Verdict};
use glint_model::disguise::disguise;
use glint_model::entries::{CloudState, FileEntry, attr, cloud_state, is_hidden};
use glint_model::file_types::{kind_of, type_label};
use glint_model::format::{Dated, dated, format_dimensions, format_size, plural};
use glint_model::location::Location;
use glint_model::num::usize_from_u64;
use glint_model::paths::{base_name, into_text};
use std::path::{Path, PathBuf};

/// What the head needs that isn't in the entries or the answers.
#[derive(Clone, Debug, Default)]
pub struct Extras {
    /// Now, in Unix milliseconds (for "Changed …").
    pub now: i64,
    /// Whether the one file agrees with the checksum on the clipboard, when it has been checked.
    pub checksum: Option<Verdict>,
    /// The Gallery lists the item: its date is when it was taken, not when it changed.
    pub in_gallery: bool,
}

/// How many identical copies' paths a badge's tooltip lists.
const TWINS_IN_TIP: usize = 5;

/// The least developer junk shown in a folder's head. What counts is the space that recycling it would free, and
/// less than this is not worth a place in the line. A share of the folder is not the test, because a small
/// project's few megabytes of caches can be most of it.
const JUNK_WORTH_SAYING: u64 = 100 * 1024 * 1024;

/// The head of the menu for `targets`. `probed` is the one target's answers (used only with exactly one).
#[must_use]
pub fn head_of(targets: &[FileEntry], probed: Option<&Probed>, extras: &Extras) -> Head {
    match targets {
        [] => folder_head(SharedString::default(), None),
        [only] => one(only, probed, extras),
        several => many(several),
    }
}

/// The head of a folder's own menu: its name, and how many items it shows.
#[must_use]
pub fn folder_head(name: SharedString, items: Option<usize>) -> Head {
    folder_head_with(name, items, None)
}

/// [`folder_head`] with what Aware found out about the folder: its whole size, once it is counted, after how many
/// items it shows, then how much of it is developer junk.
#[must_use]
pub fn folder_head_with(name: SharedString, items: Option<usize>, probed: Option<&Probed>) -> Head {
    let mut parts: Vec<String> = items.map(|n| plural(n, "item")).into_iter().collect();
    if let Some(inside) = probed
        .and_then(|probed| probed.inside)
        .filter(|inside| inside.done && inside.bytes > 0)
    {
        parts.push(format_size(inside.bytes));
        parts.extend(junk_part(inside));
    }
    Head {
        title: name,
        picture: HeadPicture::Folder(None),
        facts: parts,
        badges: Vec::new(),
        changed: None,
    }
}

/// "Changed yesterday 9:52 PM": none when the date isn't known, or is the day a photo was taken.
fn changed(entry: &FileEntry, extras: &Extras) -> Option<SharedString> {
    if extras.in_gallery {
        return None;
    }
    // The day is a word of the sentence, which each language says its own way ("Geändert heute").
    Some(match dated(entry.modified, extras.now)? {
        // For translators: when a file last changed, in the head of its menu, as "Changed today 9:52 PM".
        Dated::Today(time) => t!("Changed today {time}", time = time),
        // For translators: when a file last changed, in the head of its menu, as "Changed yesterday 9:52 PM".
        Dated::Yesterday(time) => t!("Changed yesterday {time}", time = time),
        // For translators: when a file last changed, in the head of its menu, as "Changed Oct 3, 2026 4:15 PM".
        Dated::Other(when) => t!("Changed {when}", when = when),
    })
}

fn one(entry: &FileEntry, probed: Option<&Probed>, extras: &Extras) -> Head {
    Head {
        title: entry.name.clone().into(),
        picture: if entry.dir {
            HeadPicture::Folder(None)
        } else {
            HeadPicture::Kind(kind_of(entry))
        },
        facts: if entry.dir {
            folder_facts(probed)
        } else {
            file_facts(entry, probed)
        },
        badges: badges(entry, probed, extras),
        changed: changed(entry, extras),
    }
}

fn folder_facts(probed: Option<&Probed>) -> Vec<String> {
    let mut parts: Vec<String> = vec![t!("Folder").to_string()];
    if let Some(inside) = probed.and_then(|p| p.inside).filter(|inside| inside.done) {
        if inside.files > 0 {
            parts.push(plural(usize_from_u64(inside.files), "file"));
        }
        if inside.files > 0 || inside.bytes > 0 {
            parts.push(format_size(inside.bytes));
        }
        parts.extend(junk_part(inside));
    }
    parts
}

/// How much of a counted folder is developer junk, in the words of Clean up's header ("2.1 GB of developer
/// junk"), when there is at least [`JUNK_WORTH_SAYING`] of it.
fn junk_part(inside: Inside) -> Option<String> {
    (inside.junk >= JUNK_WORTH_SAYING)
        .then(|| t!("{size} of developer junk", size = format_size(inside.junk)).to_string())
}

fn file_facts(entry: &FileEntry, probed: Option<&Probed>) -> Vec<String> {
    let mut parts: Vec<String> = vec![type_label(entry), format_size(entry.size)];
    if let Some(probed) = probed {
        if let Some(media) = probed.media {
            if media.width > 0 && media.height > 0 {
                parts.push(format_dimensions(media.width, media.height));
            }
            if media.seconds > 0.0 {
                // As a person says it ("2 min 31 s"), in the dock's words.
                parts.push(crate::components::status_bar::sentence::length(media.seconds).to_string());
            }
        }
        if let Some(text) = probed.text.filter(|text| !text.binary) {
            parts.push(plural(usize_from_u64(text.lines), "line"));
        }
        if let Some(pages) = probed.pages {
            parts.push(plural(usize_from_u64(u64::from(pages)), "page"));
        }
    }
    parts
}

fn many(targets: &[FileEntry]) -> Head {
    let folders = targets.iter().filter(|entry| entry.dir).count();
    let files = targets.len() - folders;
    let bytes: u64 = targets.iter().filter(|entry| !entry.dir).map(|entry| entry.size).sum();
    let mut counts: Vec<String> = Vec::new();
    if files > 0 {
        counts.push(plural(files, "file"));
    }
    if folders > 0 {
        counts.push(plural(folders, "folder"));
    }
    let mut parts = vec![i18n::list(&counts)];
    if files > 0 {
        parts.push(format_size(bytes));
    }
    Head {
        title: plural(targets.len(), "item").into(),
        picture: HeadPicture::Several,
        facts: parts,
        badges: Vec::new(),
        changed: None,
    }
}

fn badge(label: SharedString, icon: IconName, tone: Tone, tip: Option<SharedString>, run: Run) -> Badge {
    Badge {
        label,
        icon,
        tone,
        tip,
        run,
    }
}

/// What a file's probe says of whether to trust it: who has it open, where it came from, who signed it, and
/// whether it is the one whose checksum was copied.
fn trust_badges(path: &Path, probed: &Probed, extras: &Extras, all: &mut Vec<Badge>) {
    if let Some(first) = probed.locked_by.as_ref().and_then(|names| names.first()) {
        let names = i18n::list(probed.locked_by.as_deref().unwrap_or_default());
        all.push(badge(
            t!("In use by {app}", app = first),
            IconName::Lock,
            Tone::Warn,
            Some(names.into()),
            Run::Nothing,
        ));
    }
    // The menus' events carry paths as text.
    let x_ray = || Run::Ask(MenuEvent::XRay { path: into_text(path) });
    if let Some(origin) = probed.origin.as_ref().filter(|origin| origin.blocked) {
        let label = if origin.host.is_empty() {
            t!("From the internet")
        } else {
            t!("From {host}", host = origin.host)
        };
        all.push(badge(
            label,
            IconName::Download,
            Tone::Warn,
            Some(t!("Windows marked it as downloaded")),
            x_ray(),
        ));
    }
    match &probed.signer {
        Some(Signer::Unsigned) => {
            all.push(badge(
                t!("Not signed"),
                IconName::ShieldAlert,
                Tone::Warn,
                None,
                x_ray(),
            ));
        }
        Some(Signer::Broken) => {
            all.push(badge(
                t!("Signature is broken"),
                IconName::ShieldAlert,
                Tone::Warn,
                None,
                x_ray(),
            ));
        }
        Some(Signer::Revoked) => {
            all.push(badge(
                t!("Signature was revoked"),
                IconName::ShieldAlert,
                Tone::Warn,
                None,
                x_ray(),
            ));
        }
        Some(Signer::Signed(name)) => {
            all.push(badge(
                t!("Signed by {name}", name = name),
                IconName::ShieldCheck,
                Tone::Good,
                None,
                x_ray(),
            ));
        }
        None => {}
    }
    match extras.checksum {
        Some(Verdict::Match(algo)) => all.push(badge(
            t!("Matches copied {algo}", algo = algo.name()),
            IconName::ShieldCheck,
            Tone::Good,
            Some(t!("Its checksum is the one on the clipboard")),
            Run::Nothing,
        )),
        // Said only here, in the menu of one file the person asked about: a checksum on the clipboard
        // doesn't flag every file passed over.
        Some(Verdict::Mismatch(algo)) => all.push(badge(
            t!("Doesn't match the copied {algo}", algo = algo.name()),
            IconName::ShieldAlert,
            Tone::Warn,
            Some(t!(
                "Its checksum is not the one on the clipboard: the file may be damaged or not the one it names"
            )),
            Run::Nothing,
        )),
        None => {}
    }
}

/// What a file's probe says of its copies: where it was extracted to, and where identical files are.
fn copy_badges(probed: &Probed, all: &mut Vec<Badge>) {
    if let Some(folder) = probed.extracted.as_ref().and_then(Option::as_ref) {
        all.push(badge(
            t!("Already extracted"),
            IconName::FolderOpen,
            Tone::Good,
            Some(folder.clone().into()),
            // The probe names the folder it was extracted to as text.
            Run::Do(Task::OpenExtracted(Location::parse(folder))),
        ));
    }
    if let Some(first) = probed.twins.as_ref().and_then(|twins| twins.first()) {
        let count = probed.twins.as_ref().map_or(0, Vec::len);
        let tip = probed
            .twins
            .iter()
            .flatten()
            .take(TWINS_IN_TIP)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        all.push(badge(
            plural(count, "identical file").into(),
            IconName::Files,
            Tone::Plain,
            Some(tip.into()),
            Run::Ask(MenuEvent::OpenFileLocation {
                path: PathBuf::from(first),
            }),
        ));
    }
}

/// What is worth pointing out about one target, most important first.
fn badges(entry: &FileEntry, probed: Option<&Probed>, extras: &Extras) -> Vec<Badge> {
    let mut all: Vec<Badge> = Vec::new();
    if !entry.dir
        && let Some(hidden) = disguise(&entry.name)
    {
        all.push(badge(
            // For translators: about a file such as "invoice.pdf.exe", which runs a program though its name looks like a
            // document's or a picture's. "{ending}" is "PDF" or "JPG".
            t!("A program, not {ending}", ending = hidden.looks.to_uppercase()),
            IconName::ShieldAlert,
            Tone::Warn,
            // For translators: "{ending}" is ".exe".
            Some(t!(
                "Its name ends in {ending}: opening it runs it",
                ending = format!(".{}", hidden.ending)
            )),
            Run::Nothing,
        ));
    }
    if !entry.dir
        && let Some(probed) = probed
    {
        trust_badges(&entry.path, probed, extras, &mut all);
        copy_badges(probed, &mut all);
    }
    match cloud_state(entry) {
        Some(CloudState::Online) => {
            all.push(badge(
                t!("Online only"),
                IconName::CloudOff,
                Tone::Plain,
                None,
                Run::Nothing,
            ));
        }
        Some(CloudState::Kept) => {
            all.push(badge(
                t!("Always on this PC"),
                IconName::CloudDownload,
                Tone::Plain,
                None,
                Run::Nothing,
            ));
        }
        _ => {}
    }
    if !entry.dir && entry.attrs & attr::READONLY != 0 {
        all.push(badge(
            t!("Read-only"),
            IconName::PencilOff,
            Tone::Plain,
            None,
            Run::Nothing,
        ));
    }
    if is_hidden(entry) {
        all.push(badge(t!("Hidden"), IconName::EyeOff, Tone::Plain, None, Run::Nothing));
    }
    if let Some(target) = probed.and_then(|probed| probed.target.as_ref()) {
        all.push(badge(
            t!("Points to {name}", name = base_name(target)),
            IconName::ExternalLink,
            Tone::Plain,
            Some(target.clone().into()),
            Run::Ask(MenuEvent::OpenFileLocation {
                path: PathBuf::from(target),
            }),
        ));
    }
    all
}
