//! Finds what files have in common that lie about in a folder: those of a project often begin with its name.

use super::Folders;
use super::clean::{begun, words_of};
use super::names::folder_named;
use crate::patterns::Pattern;
use glint_plugin::files::Item;
use glint_plugin::js;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

/// Words that say what a file is, and not what it is about.
const NOISE: [&str; 107] = [
    "img",
    "image",
    "images",
    "pic",
    "pics",
    "photo",
    "photos",
    "dsc",
    "dcim",
    "pxl",
    "vid",
    "video",
    "mov",
    "clip",
    "audio",
    "rec",
    "recording",
    "voice",
    "screen",
    "screenshot",
    "screenshots",
    "capture",
    "snip",
    "scan",
    "scanned",
    "doc",
    "docs",
    "document",
    "documents",
    "file",
    "files",
    "download",
    "downloads",
    "untitled",
    "new",
    "old",
    "final",
    "draft",
    "edit",
    "edited",
    "copy",
    "backup",
    "bak",
    "temp",
    "tmp",
    "export",
    "exported",
    "output",
    "import",
    "archive",
    "latest",
    "updated",
    "fixed",
    "clean",
    "test",
    "demo",
    "sample",
    "example",
    "misc",
    "other",
    "data",
    "report",
    "notes",
    "note",
    "list",
    "sheet",
    "slides",
    "presentation",
    "meeting",
    "invoice",
    "receipt",
    "statement",
    "contract",
    "resume",
    "logo",
    "icon",
    "banner",
    "cover",
    "thumb",
    "thumbnail",
    "preview",
    "asset",
    "assets",
    "setup",
    "installer",
    "portable",
    "release",
    "build",
    "dist",
    "win",
    "win64",
    "x64",
    "x86",
    "arm64",
    "windows",
    "the",
    "and",
    "for",
    "with",
    "from",
    "this",
    "that",
    "version",
    "ver",
    "rev",
    "part",
    "page",
];

/// Numbers, versions, sizes and parts of a code.
static NUMBERS: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::known(r"^(?:\d+|v\d+(?:\.\d+)*|r\d+|p\d+|ep?\d+|\d{3,4}[x×]\d{3,4}|[0-9a-f]{8,})$"));

/// A word of a name: as it stands there, and in small letters.
struct Word {
    own: String,
    key: String,
}

/// The words of a file's name that can say what it is about.
fn topics_of(item: &Item) -> Vec<Word> {
    let words = words_of(item).into_iter().map(|own| Word {
        key: own.to_lowercase(),
        own,
    });
    words
        .filter(|word| js::length(&word.key) >= 2 && !NUMBERS.is_in(&word.key) && !NOISE.contains(&&*word.key))
        .collect()
}

/// Whether a word begins as it would with a capital.
fn has_capital(word: &str) -> bool {
    let first = word.chars().next();
    // Half a letter is its own capital.
    first.is_none_or(|first| first.len_utf16() > 1 || first.to_uppercase().eq([first]))
}

/// What a topic is called as a folder: as most would write it, going by the `names` that have it. Each of these has the same
/// words as `keys`.
fn label(keys: &[&str], names: &[Vec<&str>], folders: &Folders) -> String {
    if let Some(folder) = folders.get(&keys.join(" ")) {
        return folder.to_owned();
    }
    let words = keys.iter().enumerate().map(|(at, key)| {
        let mut seen = names.iter().filter_map(|words| words.get(at).copied());
        let short = seen
            .clone()
            .find(|word| **word == word.to_uppercase() && js::length(word) <= 5);
        let as_most = short.or_else(|| seen.find(|word| has_capital(word)));
        as_most.map_or_else(|| begun(key, str::to_owned), str::to_owned)
    });
    folder_named(&words.collect::<Vec<String>>().join(" "))
}

/// Files with the same words at their beginning, in the order in which the first of each was found.
struct Groups {
    each: Vec<(String, Vec<usize>)>,
    places: HashMap<String, usize>,
}

impl Groups {
    fn of(keys: impl Iterator<Item = (usize, String)>) -> Self {
        let mut groups = Self {
            each: Vec::new(),
            places: HashMap::new(),
        };
        for (file, key) in keys {
            let next = groups.each.len();
            let place = *groups.places.entry(key.clone()).or_insert(next);
            if place == next {
                groups.each.push((key, Vec::new()));
            }
            groups.each[place].1.push(file);
        }
        groups
    }
}

/// The folder that each of the `files` belongs into, by its number. Those that have nothing in common with others have none.
/// `folders` are there already, and a file goes into one of them by itself; for a new one, there have to be at `least` so many.
#[must_use]
pub fn clusters(files: &[Rc<Item>], folders: &Folders, least: f64) -> Vec<Option<String>> {
    let least = glint_num::saturating_usize(least.floor().max(2.0));
    let topics: Vec<Vec<Word>> = files.iter().map(|item| topics_of(item)).collect();
    let mut into: Vec<Option<String>> = topics
        .iter()
        .map(|words| {
            let [first, rest @ ..] = &words[..] else {
                return None;
            };
            let both = rest.first().map(|second| format!("{} {}", first.key, second.key));
            let own = both.and_then(|both| folders.get(&both));
            own.or_else(|| folders.get(&first.key)).map(str::to_owned)
        })
        .collect();
    // Two words say more than one.
    for count in [2, 1] {
        let keys = topics.iter().enumerate().filter_map(|(file, words)| {
            let words = words.get(..count).filter(|_| into[file].is_none())?;
            let keys: Vec<&str> = words.iter().map(|word| &*word.key).collect();
            Some((file, keys.join(" ")))
        });
        let groups = Groups::of(keys);
        for (shared, members) in groups.each {
            if members.len() < least {
                continue;
            }
            let names: Vec<Vec<&str>> = members
                .iter()
                .map(|file| topics[*file].iter().take(count).map(|word| &*word.own).collect())
                .collect();
            let folder = label(&shared.split(' ').collect::<Vec<&str>>(), &names, folders);
            if !folder.is_empty() {
                for file in members {
                    into[file] = Some(folder.clone());
                }
            }
        }
    }
    into
}
