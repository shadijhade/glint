//! The lists of programs that winget and Scoop write, and that both can read on another PC.

use crate::program::{Came, Manager, Program};
use crate::scoop::{exported, is_name};
use crate::winget::export_to;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes};
use glint_plugin::letters::{is_space, is_word};
use glint_plugin::{js, say};
use serde_json::Value as Json;
use std::rc::Rc;

/// A list larger than this is something else.
const LARGEST: f64 = 8_388_608.0;

/// What the lists in a folder have.
#[derive(Debug, Default)]
pub struct Listed {
    /// The programs, each once.
    pub programs: Vec<Rc<Program>>,
    /// The names of Scoop's buckets, and where they are from.
    pub buckets: Vec<(String, String)>,
}

/// Writes what winget and Scoop have on this PC into `folder`, each in its own way.
pub async fn save_lists(folder: &Item, managers: &[Manager]) -> Came<Vec<Item>> {
    let mut saved = Vec::new();
    for manager in managers {
        saved.push(match manager {
            Manager::Winget => {
                let place = folder.inside(&say!("Programs of winget.json"));
                let writes = |path: String| async move { Ok(export_to(&path).await?) };
                place.write_by(writes, Writes::default()).await?
            }
            Manager::Scoop => {
                let list = js::stringify_pretty(&exported().await?, 4);
                let place = folder.inside(&say!("Programs of Scoop.json"));
                place.write(format!("{list}\n").as_bytes(), false).await?
            }
        });
    }
    Ok(saved)
}

/// Reads the lists in `folder`, whatever they are called.
pub async fn read_lists(folder: &Item) -> Done<Listed> {
    let mut listed = Listed::default();
    for item in folder.list().await? {
        if item.kind() != "json" || item.size > LARGEST {
            continue;
        }
        let list: Json = serde_json::from_str(&item.text().await?).unwrap_or_default();
        for program in from_winget(&list).into_iter().chain(from_scoop(&list)) {
            listed.add(program);
        }
        for bucket in list_at(&list, "buckets") {
            listed.add_bucket(text_at(bucket, "Name"), text_at(bucket, "Source"));
        }
    }
    Ok(listed)
}

impl Listed {
    /// A folder can have more than one list, and most programs are in all of them. Each stays where it came first.
    fn add(&mut self, program: Program) {
        let program = Rc::new(program);
        match self.programs.iter_mut().find(|other| other.is(&program)) {
            Some(before) => *before = program,
            None => self.programs.push(program),
        }
    }

    fn add_bucket(&mut self, name: &str, address: &str) {
        if !is_name(name) || !is_address(address) {
            return;
        }
        match self.buckets.iter_mut().find(|(other, _)| other == name) {
            Some((_, before)) => address.clone_into(before),
            None => self.buckets.push((name.to_owned(), address.to_owned())),
        }
    }

    /// Where the bucket called `name` is from.
    #[must_use]
    pub fn address_of(&self, name: &str) -> Option<&str> {
        let bucket = self.buckets.iter().find(|(own, _)| own == name);
        bucket.map(|(_, address)| address.as_str())
    }
}

/// Whether it is an address without anything that Scoop or Git could take for something else.
fn is_address(text: &str) -> bool {
    let is_plain = |letter: char| is_word(letter) || matches!(letter, '.' | '/' | '~' | '+' | '-');
    text.strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(is_plain))
}

/// `{ "Sources": [{ "Packages": [{ "PackageIdentifier": "7zip.7zip" }], "SourceDetails": { "Name": "winget" } }] }`.
fn from_winget(list: &Json) -> Vec<Program> {
    let from = |from: &Json| {
        let source = from.get("SourceDetails").map_or("", |details| text_at(details, "Name"));
        let source = if is_name(source) { source } else { "" };
        let ids = list_at(from, "Packages")
            .iter()
            .map(|program| text_at(program, "PackageIdentifier"));
        // What begins with a dash would tell winget something else.
        let ids = ids.filter(|id| !id.is_empty() && !id.starts_with('-') && !id.contains(is_space));
        ids.map(|id| Program::new(Manager::Winget, id, id, "", source))
            .collect::<Vec<_>>()
    };
    list_at(list, "Sources").iter().flat_map(from).collect()
}

/// `{ "apps": [{ "Name": "7zip", "Source": "main" }], "buckets": […] }`. Without a bucket, nobody knows where it is from.
fn from_scoop(list: &Json) -> Vec<Program> {
    let apps = list_at(list, "apps")
        .iter()
        .map(|app| (text_at(app, "Name"), text_at(app, "Source")));
    let apps = apps.filter(|(id, source)| is_name(id) && is_name(source));
    apps.map(|(id, source)| Program::new(Manager::Scoop, id, id, "", source))
        .collect()
}

// A file from elsewhere can say anything, so each value is looked at before it is used.

fn list_at<'a>(from: &'a Json, key: &str) -> &'a [Json] {
    from.get(key).and_then(Json::as_array).map_or(&[], Vec::as_slice)
}

fn text_at<'a>(from: &'a Json, key: &str) -> &'a str {
    from.get(key).and_then(Json::as_str).unwrap_or_default()
}

/// Says that no list is in `folder`.
#[must_use]
pub fn none_in(folder: &Item) -> Fault {
    Fault::Said(say!(
        "There is no list of programs in “{folder}”",
        folder = &folder.name
    ))
}
