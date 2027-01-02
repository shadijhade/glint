//! Finds the repository that something is in, and how Git calls it there.

use crate::git::{Came, ask, git};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::say;
use std::collections::HashSet;

/// A repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// The folder that all its files are in.
    pub root: String,
    /// Whether it has files. A bare one is only what Git keeps, and so is the folder ".git".
    pub has_files: bool,
}

/// What the person chose in a repository.
#[derive(Debug, Clone)]
pub struct Chosen {
    /// The repository.
    pub repository: Repository,
    /// The paths in the repository, with `/` between the names. That of its own folder is "".
    pub paths: Vec<String>,
}

/// The repository that the person chose something in.
pub async fn chosen(items: &[Item]) -> Done<Chosen> {
    // A folder can be a repository of its own. That of several items is the one that they are in.
    if let [item] = items
        && item.is_folder
    {
        let (repository, prefix) = look_up(&item.path).await?;
        let path = prefix.strip_suffix('/').unwrap_or(&prefix).to_owned();
        return Ok(Chosen {
            repository,
            paths: vec![path],
        });
    }
    let mut found: Vec<(&str, Repository, String)> = Vec::new();
    for item in items {
        let parent = item.parent();
        if !found.iter().any(|(folder, ..)| *folder == parent) {
            let (repository, prefix) = look_up(parent).await?;
            found.push((parent, repository, prefix));
        }
    }
    let Some((_, repository, _)) = found.first() else {
        return Err(Fault::broken("Nothing was chosen"));
    };
    if found.iter().any(|(_, other, _)| other.root != repository.root) {
        return Err(Fault::said(say!("Choose files of one repository")));
    }
    let path_of = |item: &Item| {
        let folder = found.iter().find(|(folder, ..)| *folder == item.parent());
        format!("{}{}", folder.map_or("", |(.., prefix)| prefix), item.name)
    };
    Ok(Chosen {
        paths: items.iter().map(path_of).collect(),
        repository: repository.clone(),
    })
}

/// The same, for what is done with files.
pub async fn chosen_files(items: &[Item]) -> Done<Chosen> {
    let found = chosen(items).await?;
    if !found.repository.has_files {
        return Err(Fault::said(say!(
            "Here is only what Git itself keeps, and no files to work on"
        )));
    }
    Ok(found)
}

/// The paths of all files that Git keeps in the repository.
pub async fn kept_in(repository: &Repository) -> Came<HashSet<String>> {
    if !repository.has_files {
        return Ok(HashSet::new());
    }
    let words = ask(&repository.root, ["ls-files", "-z"]).words().await?;
    Ok(words.into_iter().collect())
}

/// Where on the PC a `path` of the repository is.
#[must_use]
pub fn on_disk(repository: &Repository, path: &str) -> String {
    let root = &repository.root;
    format!("{}\\{}", root.strip_suffix('\\').unwrap_or(root), written(path))
}

/// A `path` of a repository as Windows writes it.
#[must_use]
pub fn written(path: &str) -> String {
    path.replace('/', "\\")
}

/// The last name in a `path` of a repository.
#[must_use]
pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The repository that a folder is in, and what the folder's files have before their names there.
async fn look_up(folder: &str) -> Came<(Repository, String)> {
    let asked = git(folder, ["rev-parse", "--is-inside-work-tree", "--show-prefix"]);
    // In English it can be told from other failures that there is no repository.
    let text = asked.env("LC_ALL", "C").text().await?;
    let mut lines = text.split('\n');
    let (is_inside, prefix) = (lines.next() == Some("true"), lines.next().unwrap_or_default());
    let repository = Repository {
        root: above(folder, prefix.split('/').count() - 1),
        has_files: is_inside,
    };
    Ok((repository, prefix.to_owned()))
}

/// The folder that is so many `steps` above another one.
fn above(folder: &str, steps: usize) -> String {
    let names: Vec<&str> = folder.strip_suffix('\\').unwrap_or(folder).split('\\').collect();
    let path = names
        .get(..names.len().saturating_sub(steps))
        .unwrap_or_default()
        .join("\\");
    if path.contains('\\') { path } else { format!("{path}\\") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_for_git_and_for_windows() {
        let repository = |root: &str| Repository {
            root: root.into(),
            has_files: true,
        };
        assert_eq!(
            on_disk(&repository("D:\\Site"), "src/größe.ts"),
            "D:\\Site\\src\\größe.ts"
        );
        assert_eq!(on_disk(&repository("D:\\"), "a.txt"), "D:\\a.txt");
        assert_eq!(
            (name_of("src/a.ts"), name_of("a.ts"), name_of("new/")),
            ("a.ts", "a.ts", "")
        );
    }

    #[test]
    fn a_repository_is_some_steps_above_a_folder() {
        assert_eq!(above("D:\\Site\\src\\deep", 2), "D:\\Site");
        assert_eq!(above("D:\\Site", 0), "D:\\Site");
        assert_eq!(above("D:\\Site", 1), "D:\\");
        assert_eq!(above("\\\\server\\share\\a", 1), "\\\\server\\share");
    }
}
