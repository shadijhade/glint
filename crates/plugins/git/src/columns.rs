//! The columns "Last commit" and "Changed by". One `git log` of a folder has them for all that is in it.

use crate::git::{Came, ask};
use crate::log::date_of;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::now::{self, Together};
use glint_plugin::run::Shared;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The last commit of something: who made it, and when.
#[derive(Debug, Clone, PartialEq)]
pub struct Last {
    /// The name of who made it.
    pub who: String,
    /// When, in milliseconds since 1970.
    pub when: f64,
}

/// The last commit of each file and folder, by their names.
type Names = Rc<HashMap<String, Rc<Last>>>;

/// The commit at which a folder's history is read, and what that says.
type Reading = (String, Shared<Came<Names>>);

/// For how many milliseconds the history is looked through. Glint leaves out all that takes over ten seconds.
const LONGEST: f64 = 7_000.0;

/// Nobody asked for this in so many words, so nothing is fetched from a server for it.
const NO_FETCH: (&str, &str) = ("GIT_NO_LAZY_FETCH", "1");

/// What is known of folders, by their paths.
#[derive(Default)]
pub struct Known {
    /// The last question for the last commit of each.
    heads: RefCell<HashMap<String, Asked>>,
    /// What the history of each says, and at which commit that is.
    read: RefCell<HashMap<String, Reading>>,
}

/// A question for the last commit of a repository.
struct Asked {
    /// The lists of Glint's that it is for. All their values are of the same commit.
    of: Vec<Together>,
    head: Shared<Came<String>>,
}

impl Known {
    /// The last commit of an item, if one has it.
    pub async fn last_of(&self, item: &Item) -> Done<Option<Rc<Last>>> {
        Ok(self.names_in(item.parent()).await?.get(&item.name).cloned())
    }

    async fn names_in(&self, folder: &str) -> Came<Names> {
        let head = self.head_for(now::together(), folder).await?;
        if head.is_empty() {
            return Ok(Names::default());
        }
        let names = {
            let mut read = self.read.borrow_mut();
            let is_same = |(at, names): &&Reading| *at == head && (names.goes_on() || names.has_ended());
            let known = read.get(folder).filter(is_same).map(|(_, names)| names.clone());
            let names = known.unwrap_or_else(|| Shared::begin(read_names(folder.to_owned())));
            read.insert(folder.to_owned(), (head, names.clone()));
            names.seen()
        };
        let names = names.await;
        if names.is_err() {
            // Whoever asks again has Git look again.
            self.read.borrow_mut().remove(folder);
        }
        names
    }

    /// The last commit of the repository that a folder is in, for one of a list's values.
    fn head_for(&self, list: Option<Together>, folder: &str) -> impl Future<Output = Came<String>> + use<> {
        let mut heads = self.heads.borrow_mut();
        // Who comes while Git hasn't answered yet gets the same answer, and so does all else for a list that has it.
        let known = heads.get_mut(folder).filter(|asked| {
            let is_for_list = list.as_ref().is_some_and(|list| asked.of.contains(list));
            asked.head.goes_on() || (is_for_list && asked.head.has_ended())
        });
        if let Some(asked) = known {
            asked.of.extend(list.filter(|list| !asked.of.contains(list)));
            return asked.head.seen();
        }
        let head = Shared::begin(head_of(folder.to_owned()));
        let seen = head.seen();
        let of = list.into_iter().collect();
        heads.insert(folder.to_owned(), Asked { of, head });
        seen
    }
}

/// The last commit of the repository that a folder is in. There is none where the code is 1, and no repository where it is
/// 128.
async fn head_of(folder: String) -> Came<String> {
    let asked = ask(&folder, ["rev-parse", "--verify", "--quiet", "HEAD"]).codes(&[0, 1, 128]);
    Ok(asked.text().await?.trim().to_owned())
}

/// Goes back through the commits that changed something in the folder, until each name has come up once.
async fn read_names(folder: String) -> Came<Names> {
    let (key, value) = NO_FETCH;
    let words = ask(&folder, ["ls-tree", "-z", "--name-only", "HEAD"])
        .env(key, value)
        .words()
        .await?;
    let mut missing: HashSet<String> = words.into_iter().filter(|name| !name.is_empty()).collect();
    let mut names = HashMap::with_capacity(missing.len());
    let format = "--format=%x01%an%x00%at";
    let log = [
        "log",
        format,
        "--name-only",
        "-z",
        "--relative",
        "--no-renames",
        "--no-show-signature",
        "--",
        ".",
    ];
    let mut parts = ask(&folder, log).env(key, value).parts(Some(LONGEST)).await?;
    let (mut last, mut who): (Option<Rc<Last>>, Option<String>) = (None, None);
    while let Some(part) = parts.next().await? {
        if missing.is_empty() {
            break;
        }
        if let Some(name) = part.strip_prefix('\u{1}') {
            who = Some(name.to_owned());
        } else if let Some(who) = who.take() {
            last = Some(Rc::new(Last {
                who,
                when: date_of(&part),
            }));
        } else if let Some(last) = &last {
            // The names of a commit begin on a line of their own, and those in folders with the folder's.
            let path = part.strip_prefix('\n').unwrap_or(&part);
            let name = path.split('/').next().unwrap_or_default();
            if let Some(name) = missing.take(name) {
                names.insert(name, Rc::clone(last));
            }
        }
    }
    Ok(Rc::new(names))
}

#[cfg(test)]
mod tests {
    use crate::made::{Made, ended};
    use glint_plugin::test::Played;
    use serde_json::{Value as Json, json};
    use std::cell::Cell;
    use std::rc::Rc;

    const NAMES: [&str; 2] = ["lastCommit", "changedBy"];

    /// What Git says of a repository with three commits.
    fn log() -> String {
        ended(&[
            "\u{1}Ada Müller",
            "300",
            "\na.txt",
            "\u{1}Bea",
            "200",
            "\ndocs/größe.txt",
            "docs/it's new.txt",
            "\u{1}Ada Müller",
            "100",
            "\na.txt",
            "docs/größe.txt",
            "old.txt",
        ])
    }

    fn git(made: &Made, head: Rc<Cell<&'static str>>) {
        made.git(move |args, _| match args[0] {
            "rev-parse" => head.get().into(),
            "ls-tree" => (&*ended(&["a.txt", "docs", "old.txt"])).into(),
            "log" => (&*log()).into(),
            other => panic!("git {other}"),
        });
    }

    #[test]
    fn a_folder_is_asked_about_once_for_a_list_and_read_once_for_a_commit() {
        let made = Made::with(&["a.txt", "docs\\x", "new.txt", "old.txt"]);
        let head = Rc::new(Cell::new("0f2e9a0f\n"));
        git(&made, Rc::clone(&head));
        let paths = ["a.txt", "docs", "new.txt", "old.txt"].map(|name| format!("D:\\Site\\{name}"));
        let paths = paths.each_ref().map(|path| &**path);
        let values = made.window.columns(&NAMES, &paths);
        let at = |seconds: u64| json!({ "date": seconds * 1000 });
        let expected = [
            [at(300), json!("Ada Müller")],
            [at(200), json!("Bea")],
            [Json::Null, Json::Null],
            [at(100), json!("Ada Müller")],
        ];
        assert_eq!(json!(values), json!(expected));
        assert_eq!(made.asked(), ["rev-parse", "ls-tree", "log"]);
        // The next list asks only whether there is another commit by now.
        made.window.columns(&NAMES, &paths);
        assert_eq!(made.asked(), ["rev-parse"]);
        head.set("59800ece\n");
        made.window.columns(&NAMES, &paths);
        assert_eq!(made.asked(), ["rev-parse", "ls-tree", "log"]);
    }

    #[test]
    fn many_lists_at_once_read_the_history_of_a_folder_once() {
        let made = Made::with(&["a.txt", "old.txt"]);
        git(&made, Rc::new(Cell::new("0f2e9a0f\n")));
        let glint = &made.window.glint;
        // Nothing of the first has gone on when the second comes.
        let calls = ["a.txt", "old.txt"].map(|name| {
            let item = json!({ "path": format!("D:\\Site\\{name}"), "name": name });
            glint.begin("columns", json!({ "names": NAMES, "items": [item] }))
        });
        glint.settle();
        let answered = calls.map(|call| glint.answered.borrow().get(&call).cloned());
        let at = |seconds: u64| Some(Ok(json!([[{ "date": seconds * 1000 }, "Ada Müller"]])));
        assert_eq!(answered, [at(300), at(100)]);
        assert_eq!(made.asked(), ["rev-parse", "ls-tree", "log"]);
    }

    #[test]
    fn where_there_is_no_commit_the_columns_are_empty() {
        for code in [1, 128] {
            let made = Made::with(&["a.txt"]);
            made.git(move |_, _| Played {
                code,
                ..Played::default()
            });
            assert_eq!(
                json!(made.window.columns(&NAMES, &["D:\\Site\\a.txt"])),
                json!([[null, null]])
            );
            assert!(made.window.glint.logged.borrow().is_empty());
        }
    }
}
