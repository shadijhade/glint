//! What a plugin's code wants done with files: whether it may have that, before the person is asked, and doing it once they
//! agreed.

use super::files::{Files, is_for_agents, is_loaded, is_run};
use super::wish::{Deed, Step};
use glint_model::file_dialog::can_name_a_file;
use glint_model::plugins::ask::Step as Asked;
use glint_model::plugins::line_of;
use glint_model::plugins::wire::Failure;
use std::collections::HashMap;
use std::path::PathBuf;

mod doing;
mod places;

pub use doing::{Carried, Change, carry_out, remove_made};

/// The most steps of a plan.
const MOST_STEPS: usize = 10_000;

/// The most characters of what a plugin says that it is all for.
const LONGEST_TITLE: usize = 200;

/// `title`, which the person reads above what they agree to, as one line.
///
/// # Errors
///
/// When there is nothing in it, or something that can't be seen.
pub(super) fn title(title: &str) -> Result<String, Failure> {
    let line = line_of(title, LONGEST_TITLE);
    line.ok_or_else(|| Failure::Broken("a title is a line that shows all it says".into()))
}

/// The steps that are `asked` for, with where each item is.
///
/// # Errors
///
/// When the plugin may not have anything done, or not with one of these items, one of them isn't there or can't have the
/// name it is to get, or there are too many.
pub(super) fn steps(files: &Files, asked: &[Asked]) -> Result<Vec<Step>, Failure> {
    if !files.may_plan() {
        return Err(Failure::Refused(
            "nothing in \"may\" lets the plugin have a \"plan\"".into(),
        ));
    }
    if asked.len() > MOST_STEPS {
        return Err(Failure::Broken(format!("a plan can have {MOST_STEPS} steps")));
    }
    let mut folders = HashMap::new();
    asked.iter().map(|asked| step(files, asked, &mut folders)).collect()
}

/// One of these steps. `folders` are those that others go to, as the code calls each.
///
/// # Errors
///
/// As [`steps`].
fn step<'a>(files: &Files, asked: &'a Asked, folders: &mut HashMap<&'a str, PathBuf>) -> Result<Step, Failure> {
    let (Asked::Recycle { path } | Asked::Rename { path, .. } | Asked::Move { path, .. } | Asked::Copy { path, .. }) =
        asked;
    let (path, item) = files.there(path)?;
    if path.file_name().is_none() {
        let why = "a whole drive can't be part of a plan";
        return Err(Failure::Broken(format!("{}: {why}", path.display())));
    }
    let mut folder = |to: &'a String| match folders.get(to.as_str()) {
        Some(folder) => Ok(folder.clone()),
        None => files.folder(to).inspect(|folder| {
            folders.insert(to, folder.clone());
        }),
    };
    let what = match asked {
        Asked::Recycle { .. } => Deed::Recycle,
        Asked::Rename { to, .. } => {
            if !can_name_a_file(to) || to.ends_with(['.', ' ']) {
                return Err(Failure::Broken(format!("{to}: nothing can have this name")));
            }
            if !item.is_folder && becomes_a_program(&item.name, to) {
                let why = "no plugin makes a program of something else";
                return Err(Failure::Refused(format!("{to}: {why}")));
            }
            if is_for_agents(to) && !is_for_agents(&item.name) {
                let why = "no plugin makes something of it that agents read by themselves";
                return Err(Failure::Refused(format!("{to}: {why}")));
            }
            Deed::Rename(to.clone())
        }
        Asked::Move { to, .. } => Deed::Move(folder(to)?),
        Asked::Copy { to, .. } => Deed::Copy(folder(to)?),
    };
    Ok(Step {
        path,
        is_folder: item.is_folder,
        what,
    })
}

/// Whether Windows runs or loads a file called `new`, as it didn't when that was called `old`.
fn becomes_a_program(old: &str, new: &str) -> bool {
    let end = |name: &str| name.rsplit_once('.').map(|(_, end)| end.to_lowercase());
    let is_one = |name| is_loaded(name) || is_run(name);
    is_one(new) && !(is_one(old) && end(new) == end(old))
}

#[cfg(test)]
mod tests {
    use super::super::files::How;
    use super::*;
    use crate::testing::Scratch;
    use glint_model::custom::Target;
    use glint_model::paths::into_text;
    use glint_model::plugins::{Grant, Permission, Read};
    use std::fs;

    fn files_of(scratch: &Scratch, grants: Vec<Grant>) -> Files {
        let permission = Permission {
            grants,
            reason: "To test".into(),
        };
        let files = Files::new(&[permission], &[], Vec::new());
        let target = Target {
            path: scratch.path().join("in"),
            is_folder: true,
        };
        files.give(1, How::Chosen, &[target]).expect("its name is text");
        files
    }

    #[test]
    fn a_plan_is_for_what_the_plugin_has() {
        let scratch = Scratch::new("plans");
        fs::create_dir_all(scratch.path().join("in/new")).unwrap();
        fs::create_dir_all(scratch.path().join("out")).unwrap();
        for file in ["in/a.txt", "in/tool.exe", "out/b.txt"] {
            fs::write(scratch.path().join(file), "").unwrap();
        }
        let files = files_of(&scratch, vec![Grant::Read(Read::Chosen), Grant::Plan]);
        let at = |path: &str| into_text(scratch.path().join(path));
        let rename = |path: &str, to: &str| Asked::Rename {
            path: at(path),
            to: to.into(),
        };
        let shift = |path: &str, to: &str| Asked::Move {
            path: at(path),
            to: at(to),
        };
        let asked = [
            Asked::Recycle { path: at(r"in\a.txt") },
            rename(r"in\new", "Old.com"),
            rename(r"in\tool.exe", "Tool 2.EXE"),
            shift(r"in\a.txt", r"in\new"),
            Asked::Copy {
                path: at(r"in\a.txt"),
                to: at(r"in\2026\12"),
            },
        ];
        let deeds: Vec<(bool, Deed)> = steps(&files, &asked)
            .expect("it may have all of this")
            .into_iter()
            .map(|step| (step.is_folder, step.what))
            .collect();
        let there = |path: &str| scratch.path().join(path);
        assert_eq!(
            deeds,
            [
                (false, Deed::Recycle),
                (true, Deed::Rename("Old.com".into())),
                (false, Deed::Rename("Tool 2.EXE".into())),
                (false, Deed::Move(there(r"in\new"))),
                (false, Deed::Copy(there(r"in\2026\12"))),
            ]
        );
        let refused = |asked: Asked| matches!(steps(&files, &[asked]), Err(Failure::Refused(_)));
        assert!(refused(Asked::Recycle { path: at(r"out\b.txt") }));
        assert!(refused(shift(r"in\a.txt", "out")));
        assert!(refused(shift(r"in\a.txt", r"out\new")));
        assert!(refused(shift(r"in\a.txt", r"in\..\out")));
        assert!(refused(rename(r"in\a.txt", "a.exe")));
        assert!(refused(rename(r"in\a.txt", "opencode.json")));
        assert!(refused(rename(r"in\a.txt", "a.lnk")));
        assert!(refused(rename(r"in\a.txt", "desktop.ini")));
        for no_name in ["", "a?", r"..\b.txt", "a.", "nul"] {
            let asked = [rename(r"in\a.txt", no_name)];
            assert!(matches!(steps(&files, &asked), Err(Failure::Broken(_))), "{no_name:?}");
        }
        let gone = [shift(r"in\none.txt", r"in\new")];
        assert!(matches!(steps(&files, &gone), Err(Failure::Said(_))));
        let to_a_file = [shift(r"in\tool.exe", r"in\a.txt")];
        assert!(matches!(steps(&files, &to_a_file), Err(Failure::Broken(_))));
    }

    #[test]
    fn a_plugin_plans_only_when_it_may() {
        let scratch = Scratch::new("plans-not");
        fs::create_dir_all(scratch.path().join("in")).unwrap();
        let files = files_of(&scratch, vec![Grant::Read(Read::Chosen)]);
        let path = into_text(scratch.path().join("in"));
        let asked = [Asked::Recycle { path }];
        assert!(matches!(steps(&files, &asked), Err(Failure::Refused(_))));
    }

    #[test]
    fn a_title_shows_all_it_says() {
        assert_eq!(title("  Remove \n 3 copies "), Ok("Remove 3 copies".into()));
        assert!(title("Remove\u{202E} 3").is_err() && title(" ").is_err());
        assert_eq!(
            title(&"a".repeat(300)).map(|title| title.chars().count()),
            Ok(LONGEST_TITLE)
        );
    }
}
