//! Who wrote each line of a file: its lines, under the commits that they come from.

use super::history::{Followed, Traced};
use super::one_commit::show_commit;
use super::{Back, Shows, back_button};
use crate::git::{Came, ask};
use crate::lines::lines_of;
use crate::log::{Commit, date_of, has_commit, short};
use crate::repository::{Repository, chosen_files};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::format::Clock;
use glint_plugin::page::{self, Leaf, ui};
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use glint_plugin::{does, format, js, run, say};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// A state of the file that Git keeps: the hash of a commit, and the path that the file had in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    hash: String,
    path: String,
}

/// A line of the file.
#[derive(Debug, Clone)]
struct Line {
    number: usize,
    text: String,
    /// The commit that it comes from. It isn't there for a line that no commit has yet.
    origin: Option<Rc<Origin>>,
}

/// A commit that lines come from.
#[derive(Debug, Clone, PartialEq, Default)]
struct Origin {
    commit: Commit,
    /// The file before that commit. There was none before the one that began it.
    before: Option<Kept>,
}

/// A page with the lines of the file as it is now, or as it was before a commit.
struct Blame {
    stay: Stay,
    repository: Repository,
    item: Item,
    path: String,
    /// The state that is looked at, and the commit that it was before. Without one it is the file as it is now.
    before: Option<(Kept, Rc<Origin>)>,
    back: Option<Back>,
    /// The number of the first line that is shown, the lines, and whether there are more after them.
    first: Cell<usize>,
    lines: RefCell<Vec<Line>>,
    is_more: Cell<bool>,
}

/// As many lines as a table shows.
const MOST_LINES: usize = 5_000;

/// Of longer ones, such as those of a script that was made smaller for the web, only the beginning is shown.
const MOST_LETTERS: usize = 500;

/// Shows who wrote the lines of the file that the person chose.
pub async fn blame(stay: Stay) -> Done {
    let item = stay.item()?;
    let found = chosen_files(std::slice::from_ref(&item)).await?;
    let (repository, path) = (found.repository, found.paths.into_iter().next().unwrap_or_default());
    let start = item.bytes_from(0, Some(8000)).await?;
    if start.is_empty() {
        return Err(Fault::said(say!("It is empty")));
    }
    // Git takes a file for a text on the same terms.
    if start.contains(&0) {
        return Err(Fault::said(say!("It isn't a text that Git can read line by line")));
    }
    let kept = ask(&repository.root, ["ls-files", "-z", "--", &path]);
    let (kept, is_begun) = run::both(kept.text(), has_commit(&repository)).await;
    if kept?.is_empty() || !is_begun? {
        return Err(Fault::said(say!("No commit has it yet")));
    }
    show_lines(stay, repository, item, path, None, None).await
}

fn show_lines(
    stay: Stay,
    repository: Repository,
    item: Item,
    path: String,
    before: Option<(Kept, Rc<Origin>)>,
    back: Option<Back>,
) -> Going<Done> {
    let page = Rc::new(Blame {
        stay,
        repository,
        item,
        path,
        before,
        back,
        first: Cell::new(1),
        lines: RefCell::default(),
        is_more: Cell::new(false),
    });
    Box::pin(async move {
        page.go_to(1).await?;
        page.show()
    })
}

impl Shows for Blame {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let (page, name, first) = (Rc::clone(self), &self.item.name, self.first.get());
        let title = match &self.before {
            Some((_, origin)) => say!(
                "Who wrote “{name}” before {commit}",
                name = name,
                commit = short(&origin.commit.hash)
            ),
            None => say!("Who wrote “{name}”", name = name),
        };
        let table = ui::table(self.lines.borrow().clone())
            .column_of("number", say!("Line"), |line| line.number)
            .column_of("code", say!("Text"), |line| page::Cell::from(&line.text))
            .group(|line| head_of(line.origin.as_deref()))
            .on_open(does!([page] | line: Line | { page.open(&line).await }))
            .entry(
                say!("Show the commit"),
                Some("git-commit-horizontal"),
                |line| line.origin.is_some(),
                does!([page] | line: Line | { page.open(&line).await }),
            )
            .entry(
                say!("Show the file before this commit"),
                Some("rotate-ccw-clock"),
                |line| line.origin.as_ref().is_some_and(|origin| origin.before.is_some()),
                does!([page] | line: Line | { page.go_before(&line).await }),
            )
            .entry(
                say!("Copy the commit's ID"),
                Some("copy"),
                |line| line.origin.is_some(),
                does!([page] | line: Line | {
                    let hash = line.origin.as_ref().map_or("", |origin| &origin.commit.hash);
                    page.stay.copy(hash).await
                }),
            );
        let before = (first > 1).then(|| {
            let number = first.saturating_sub(MOST_LINES).max(1);
            ui::button(
                say!("Show the lines before"),
                does!([page] || { page.go_to(number).await }),
            )
        });
        let after = self.is_more.get().then(|| {
            ui::button(
                say!("Show the lines after"),
                does!([page] || { page.go_to(first + MOST_LINES).await }),
            )
        });
        ui::page(
            title,
            vec![
                table.into(),
                before.into(),
                after.into(),
                back_button(self.back.as_ref()),
            ],
        )
    }
}

impl Blame {
    async fn go_to(&self, number: usize) -> Done {
        // One more than is shown tells whether there are others after it.
        let mut found = self.lines_from(number, MOST_LINES + 1).await?;
        self.is_more.set(found.len() > MOST_LINES);
        found.truncate(MOST_LINES);
        self.lines.replace(found);
        self.first.set(number);
        Ok(())
    }

    async fn open(self: &Rc<Self>, line: &Line) -> Done {
        let Some(origin) = &line.origin else {
            self.stay.notify(&say!("This line isn't in a commit yet"));
            return Ok(());
        };
        let file = Traced {
            file: Followed {
                now: self.path.clone(),
                is_gone: false,
                item: Some(self.item.clone()),
            },
            then: origin.commit.path.as_ref().unwrap_or(&self.path).clone(),
        };
        show_commit(
            &self.stay,
            &self.repository,
            &origin.commit.hash,
            Some(file),
            self.again(),
        )
        .await
    }

    /// Shows the lines as they were before the commit that a line comes from.
    async fn go_before(self: &Rc<Self>, line: &Line) -> Done {
        let Some(origin) = &line.origin else { return Ok(()) };
        let Some(before) = &origin.before else { return Ok(()) };
        let kept = format!("{}:{}", before.hash, before.path);
        let size = ask(&self.repository.root, ["cat-file", "-s", &kept]).text().await?;
        if size.trim() == "0" {
            return Err(Fault::said(say!("It was empty before that")));
        }
        let (repository, item, path) = (self.repository.clone(), self.item.clone(), self.path.clone());
        let before = Some((before.clone(), Rc::clone(origin)));
        show_lines(self.stay.clone(), repository, item, path, before, Some(self.again())).await
    }

    /// So many lines from the one with a `number` on, or as many as there are.
    async fn lines_from(&self, number: usize, most: usize) -> Came<Vec<Line>> {
        let range = format!("{number},+{most}");
        let asked = ask(&self.repository.root, ["blame", "--porcelain", "-L", &range]);
        let asked = match &self.before {
            Some((kept, _)) => asked.and([&*kept.hash, "--", &*kept.path]),
            None => asked.and(["--", &self.path]),
        };
        Ok(read_lines(&lines_of(asked, None).await?, number))
    }
}

/// What stands above the lines that come from the same commit.
fn head_of(origin: Option<&Origin>) -> String {
    let Some(Origin { commit, .. }) = origin else {
        return say!("Not in a commit yet");
    };
    say!(
        "{title}, by {who} on {date}",
        title = commit.title(),
        who = &commit.who,
        date = format::date(commit.when, Clock::Minutes)
    )
}

/// Reads what “git blame --porcelain” says of the lines from the one with a `number` on.
fn read_lines(said: &[String], number: usize) -> Vec<Line> {
    let mut origins: Vec<Origin> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut lines: Vec<(String, Option<usize>)> = Vec::new();
    let mut at: Option<usize> = None;
    for said in said {
        if let Some(text) = said.strip_prefix('\t') {
            let short = js::first(said, MOST_LETTERS);
            let text = match short.strip_prefix('\t').filter(|_| short.len() < said.len()) {
                Some(short) => format!("{short}…"),
                None => text.to_owned(),
            };
            lines.push((text, at));
            continue;
        }
        // Before each line there is the hash of its commit, and the first time also what is known of that.
        let (key, value) = said.split_once(' ').unwrap_or((said, ""));
        if key.len() >= 40 && key.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            at = Some(*places.entry(key).or_insert_with(|| {
                origins.push(Origin {
                    commit: Commit {
                        hash: key.to_owned(),
                        ..Commit::default()
                    },
                    before: None,
                });
                origins.len() - 1
            }));
        } else if let Some(origin) = at.and_then(|at| origins.get_mut(at)) {
            match key {
                "author" => value.clone_into(&mut origin.commit.who),
                "author-time" => origin.commit.when = date_of(value),
                "summary" => value.clone_into(&mut origin.commit.message),
                "filename" => origin.commit.path = Some(value.to_owned()),
                "previous" => origin.before = Some(kept_as(value)),
                _ => {}
            }
        }
    }
    let origins: Vec<Rc<Origin>> = origins.into_iter().map(Rc::new).collect();
    // The hash of what no commit has yet is only zeros.
    let is_commit = |origin: &&Rc<Origin>| origin.commit.hash.bytes().any(|digit| digit != b'0');
    let lines = lines.into_iter().enumerate().map(|(place, (text, at))| Line {
        number: number + place,
        text,
        origin: at.and_then(|at| origins.get(at)).filter(is_commit).cloned(),
    });
    lines.collect()
}

/// "0f2e9a0f4dbad9d9d94d35887209562f909c4f10 docs/a file.txt"
fn kept_as(value: &str) -> Kept {
    let (hash, path) = value.split_once(' ').unwrap_or((value, ""));
    Kept {
        hash: hash.to_owned(),
        path: path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_has_the_commit_that_it_comes_from() {
        let (one, none) = ("0f2e9a0f4dbad9d9d94d35887209562f909c4f10", "0".repeat(40));
        let said = [
            &format!("{one} 1 3 1"),
            "author Anna Berg",
            "author-time 60",
            "summary Title, and more",
            "previous 1f2e9a0f4dbad9d9d94d35887209562f909c4f10 docs/a file.txt",
            "filename docs/b file.txt",
            "\tone",
            &format!("{none} 4 4 1"),
            "author Not Committed Yet",
            "\t",
            &format!("{one} 2 5 1"),
            &format!("\t{}", "x".repeat(600)),
        ];
        let said: Vec<String> = said.iter().map(|line| (*line).to_owned()).collect();
        let lines = read_lines(&said, 3);
        let all = lines
            .iter()
            .map(|line| (line.number, &*line.text, line.origin.is_some()));
        let long = format!("{}…", "x".repeat(499));
        assert_eq!(
            all.collect::<Vec<_>>(),
            [(3, "one", true), (4, "", false), (5, &*long, true)]
        );
        let origin = lines[2].origin.clone().expect("a commit");
        assert_eq!((&*origin.commit.who, origin.commit.when), ("Anna Berg", 60_000.0));
        assert_eq!(origin.commit.path.as_deref(), Some("docs/b file.txt"));
        assert_eq!(
            origin.before.clone().map(|kept| kept.path).as_deref(),
            Some("docs/a file.txt")
        );
    }
}
