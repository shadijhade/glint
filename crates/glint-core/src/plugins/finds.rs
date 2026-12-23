//! What a plugin's code looks for below a folder.

use super::files::{Files, folder_at, listed, matches};
use super::talk::Answer;
use super::walk::walk;
use crate::fsx::file_error;
use crate::named_thread;
use glint_model::entries::attr::{HIDDEN, SYSTEM};
use glint_model::plugins::ask::Item;
use glint_model::plugins::wire::Failure;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::sync::mpsc::error::SendError;
use tokio::sync::mpsc::{Receiver, channel};

/// How many items come with one answer at most.
const MOST_GIVEN: usize = 500;

/// How many wait to be asked for. The search stands still while there are so many.
const MOST_WAITING: usize = 4 * MOST_GIVEN;

/// A search below a folder, which goes on for as long as somebody has this.
#[derive(Debug)]
pub(super) struct Find {
    found: Mutex<Receiver<Found>>,
}

/// Something on the way.
#[derive(Debug)]
enum Found {
    /// What was looked for.
    Item(Item),
    /// A folder that can't be read, and why.
    Missed(Item, String),
}

/// What is looked for. All names are like those of a manifest's places: a `*` stands for any text.
#[derive(Debug, Default)]
pub(super) struct Wanted {
    /// The names of what is found.
    names: Vec<String>,
    /// Its extensions. What has one of the names or of these is found.
    types: Vec<String>,
    /// Whether all is, as neither was given.
    is_all: bool,
    /// The names of the folders that nothing is looked for in.
    skip: Vec<String>,
}

impl Wanted {
    pub(super) fn new(names: Option<Vec<String>>, types: Option<Vec<String>>, skip: &[String]) -> Self {
        let lower = |names: &[String]| names.iter().map(|name| name.to_lowercase()).collect();
        Self {
            is_all: names.is_none() && types.is_none(),
            names: lower(&names.unwrap_or_default()),
            types: lower(&types.unwrap_or_default()),
            skip: lower(skip),
        }
    }

    /// Whether what has the name `lower`, in lower case, is what is looked for.
    fn is_it(&self, lower: &str, is_folder: bool) -> bool {
        let is_type = |(stem, end): (&str, &str)| !stem.is_empty() && self.types.iter().any(|one| one == end);
        self.is_all
            || self.names.iter().any(|like| matches(lower, like))
            || !is_folder && lower.rsplit_once('.').is_some_and(is_type)
    }

    /// Whether nothing is looked for in the folder with the name `lower`.
    fn skips(&self, lower: &str) -> bool {
        self.skip.iter().any(|like| matches(lower, like))
    }
}

impl Find {
    /// Begins to look for what is `wanted` below the folder at `path`.
    ///
    /// # Errors
    ///
    /// When the code may not read that folder, or Windows can't.
    pub(super) fn begin(files: &Files, path: &str, wanted: Wanted) -> Result<Self, Failure> {
        let (root, own) = files.to_search(path)?;
        let (sends, found) = channel(MOST_WAITING);
        named_thread("plugin-find", move || {
            walk(root, |folder, entries| {
                let mut inside = Vec::new();
                let entries = entries.or_else(|error| {
                    // One that is gone since it was listed is nothing to tell of.
                    if let Some(item) = folder_at(folder) {
                        sends.blocking_send(Found::Missed(item, file_error(&error)))?;
                    }
                    Ok::<_, SendError<Found>>(Vec::new())
                });
                for entry in entries.ok()? {
                    // What Windows hides as its own is no business of anybody's: the recycle bin of a drive.
                    let is_open = entry.attrs & (HIDDEN | SYSTEM) != HIDDEN | SYSTEM;
                    // A name that isn't text can't be passed on.
                    let Some(item) = listed(folder, entry) else {
                        continue;
                    };
                    let lower = item.name.to_lowercase();
                    if item.is_folder && !item.is_link && is_open && !wanted.skips(&lower) {
                        let place = folder.join(&item.name);
                        if !own.is_one(&place) {
                            inside.push(place);
                        }
                    }
                    if wanted.is_it(&lower, item.is_folder) {
                        sends.blocking_send(Found::Item(item)).ok()?;
                    }
                }
                // It may be long before there is something to send.
                (!sends.is_closed()).then_some(inside)
            });
        });
        Ok(Self {
            found: Mutex::new(found),
        })
    }

    /// What was found since this was last asked, once there is something. Whether that was all comes with it.
    pub(super) async fn next(&self) -> (Answer, bool) {
        let mut found = Vec::new();
        let is_done = self.found.lock().await.recv_many(&mut found, MOST_GIVEN).await == 0;
        let (mut items, mut missed) = (Vec::with_capacity(found.len()), Vec::new());
        for one in found {
            match one {
                Found::Item(item) => items.push(item),
                Found::Missed(item, why) => missed.push(json!({ "item": item, "why": why })),
            }
        }
        let answer = json!({ "items": items, "missed": missed, "isDone": is_done });
        ((answer, Arc::from([])), is_done)
    }
}

#[cfg(test)]
mod tests {
    use super::super::files::How;
    use super::*;
    use crate::host::async_runtime::block_on;
    use crate::testing::{Scratch, icacls};
    use glint_model::custom::Target;
    use glint_model::paths::into_text;
    use glint_model::plugins::{Grant, Permission, Read};
    use glint_win::files::make_junction;
    use std::fs;

    /// Files as a plugin has them that was given `chosen`.
    fn files_of(chosen: &[&std::path::Path], own: &[std::path::PathBuf]) -> Files {
        let permission = Permission {
            grants: vec![Grant::Read(Read::Chosen)],
            reason: "To test".into(),
        };
        let files = Files::new(&[permission], own, Vec::new());
        let target = |path: &&std::path::Path| Target {
            path: path.to_path_buf(),
            is_folder: true,
        };
        let targets: Vec<Target> = chosen.iter().map(target).collect();
        files.give(1, How::Chosen, &targets).expect("they are named in text");
        files
    }

    /// The names of all that `find` finds.
    fn all(find: &Find) -> Vec<String> {
        let mut names = Vec::new();
        loop {
            let ((answer, _), is_done) = block_on(find.next());
            let items = answer["items"].as_array().expect("items");
            names.extend(
                items
                    .iter()
                    .map(|item| item["name"].as_str().expect("a name").to_owned()),
            );
            assert_eq!(answer["isDone"], is_done);
            if is_done {
                names.sort();
                return names;
            }
        }
    }

    fn texts(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn what_has_the_name_or_the_type_is_found() {
        let scratch = Scratch::new("find-names");
        for file in [
            "a/package.json",
            "a/src/main.ts",
            "a/node_modules/b/package.json",
            "a/.git/config",
            "b/Photo.JPG",
            "b/.jpg",
        ] {
            let path = scratch.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        make_junction(&scratch.path().join("b/way"), &scratch.path().join("a")).unwrap();
        let files = files_of(&[scratch.path()], &[scratch.path().join("a/src")]);
        let root = into_text(scratch.path());
        let find = |names, types, skip: &[&str]| {
            let wanted = Wanted::new(names, types, &texts(skip));
            all(&Find::begin(&files, &root, wanted).expect("it is a folder"))
        };
        assert_eq!(
            find(Some(texts(&["PACKAGE.json"])), None, &[]),
            ["package.json", "package.json"]
        );
        assert_eq!(
            find(Some(texts(&["package.json", ".git"])), None, &["node_*"]),
            [".git", "package.json"]
        );
        assert_eq!(find(None, Some(texts(&["jpg"])), &[]), ["Photo.JPG"]);
        assert_eq!(
            find(Some(texts(&["*.git"])), Some(texts(&["json"])), &["a"]),
            Vec::<String>::new()
        );
        // What is behind a link isn't below, and Glint's own folders are nobody's.
        assert_eq!(
            find(None, None, &["node_modules"]),
            [
                ".git",
                ".jpg",
                "Photo.JPG",
                "a",
                "b",
                "config",
                "node_modules",
                "package.json",
                "src",
                "way"
            ]
        );
        assert!(matches!(
            Find::begin(&files, r"C:\Windows", Wanted::default()),
            Err(Failure::Refused(_))
        ));
        let gone = format!(r"{root}\none");
        assert!(matches!(
            Find::begin(&files, &gone, Wanted::default()),
            Err(Failure::Said(_))
        ));
    }

    #[test]
    fn a_search_that_nobody_wants_ends() {
        let scratch = Scratch::new("find-over");
        // More than are given at once and wait together, so it hasn't found all of them yet.
        for number in 0..=MOST_GIVEN + MOST_WAITING {
            fs::write(scratch.path().join(format!("{number}.txt")), "").unwrap();
        }
        let files = files_of(&[scratch.path()], &[]);
        let find = Find::begin(&files, &into_text(scratch.path()), Wanted::new(None, None, &[]));
        let find = find.expect("it is a folder");
        let ((first, _), is_done) = block_on(find.next());
        assert!(!is_done && !first["items"].as_array().expect("items").is_empty());
        let found = find.found.into_inner();
        assert!(!found.is_closed());
        // The folder can be deleted, so nothing goes on in it.
        drop(found);
    }

    #[test]
    fn a_folder_that_cant_be_read_is_told_of() {
        let scratch = Scratch::new("find-missed");
        for folder in ["closed", "open"] {
            fs::create_dir(scratch.path().join(folder)).unwrap();
            fs::write(scratch.path().join(folder).join("a.txt"), "").unwrap();
        }
        let closed = scratch.path().join("closed");
        icacls(&closed, &["/deny", "*S-1-1-0:(RD)"]);
        let files = files_of(&[scratch.path()], &[]);
        let find = Find::begin(&files, &into_text(scratch.path()), Wanted::new(None, None, &[]));
        let find = find.expect("it is a folder");
        let (mut items, mut missed) = (Vec::new(), Vec::new());
        loop {
            let ((answer, _), is_done) = block_on(find.next());
            let name = |item: &serde_json::Value| item["name"].as_str().expect("a name").to_owned();
            items.extend(answer["items"].as_array().expect("items").iter().map(name));
            for one in answer["missed"].as_array().expect("a list") {
                missed.push((name(&one["item"]), one["why"].as_str().expect("a reason").is_empty()));
            }
            if is_done {
                break;
            }
        }
        icacls(&closed, &["/remove:d", "*S-1-1-0"]);
        items.sort();
        assert_eq!(items, ["a.txt", "closed", "open"]);
        assert_eq!(missed, [("closed".to_owned(), false)]);
    }
}
