//! Starts what plugins have Glint start. None of it gets more rights than an ordinary program has, also where all that the
//! person starts are administrators.

use glint_win::process::is_always_admin;
use glint_win::process::launch::{Launch, Started};
use glint_win::security::{owner_sid, user_sid};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

/// The administrators of a PC. Windows has what one of their programs makes belong to all of them.
const ADMINISTRATORS: &str = "S-1-5-32-544";

/// How many settings Git finds in the environment. Each has a name and a value there, by its number.
const SETTINGS: &str = "GIT_CONFIG_COUNT";

/// How much is read of a file that says where a repository is.
const LONGEST_FILE: u64 = 4 << 10;

/// Starts what `launch` says, with no more rights than an ordinary program has.
///
/// # Errors
///
/// When Windows can't start it.
pub(crate) fn start(mut launch: Launch) -> io::Result<Started> {
    if is_always_admin()
        && let Some(folder) = &launch.folder
        && let Ok(user) = user_sid()
        && let Some(repository) = repository(folder, &user, |path| owner_sid(path).ok())
    {
        let repository = repository.as_os_str().into();
        trust(&mut launch, repository);
    }
    launch.start_ordinary()
}

/// The repository of Git that has `folder` in it, if Git takes it for the user's own only where that runs as administrator:
/// some of it belongs to the administrators, and all of it to them or to `user`. `owner` says whose something is.
fn repository<'a>(folder: &'a Path, user: &str, owner: impl Fn(&Path) -> Option<String>) -> Option<&'a Path> {
    let root = folder.ancestors().find(|folder| folder.join(".git").exists())?;
    let git = root.join(".git");
    // In a further work tree or a submodule that is a file.
    let elsewhere = told(&git).map(|path| root.join(path));
    let mut is_administrators = false;
    for path in [root].into_iter().chain([git.as_path()]).chain(elsewhere.as_deref()) {
        match owner(path)? {
            owner if owner == ADMINISTRATORS => is_administrators = true,
            owner if owner == user => {}
            _ => return None,
        }
    }
    is_administrators.then_some(root)
}

/// Where the file at `path` says that a repository is.
fn told(path: &Path) -> Option<PathBuf> {
    let mut text = String::new();
    let file = File::open(path).ok()?;
    file.take(LONGEST_FILE).read_to_string(&mut text).ok()?;
    text.strip_prefix("gitdir: ").map(|path| path.trim_end().into())
}

/// Has Git take `repository` for the user's own, whichever program runs it.
fn trust(launch: &mut Launch, repository: OsString) {
    let given = launch
        .env
        .iter()
        .rev()
        .find(|(name, _)| name.eq_ignore_ascii_case(SETTINGS));
    let count = match given {
        Some((_, count)) => count.clone(),
        None if launch.is_env_bare => None,
        None => std::env::var_os(SETTINGS),
    };
    let count = count.filter(|count| !count.is_empty());
    let count = count.map_or(Some(0), |count| count.to_str()?.parse::<u16>().ok());
    // Git says what is wrong with any other.
    let Some(count) = count.map(u32::from) else { return };
    launch.env.extend([
        (SETTINGS.into(), Some((count + 1).to_string().into())),
        (format!("GIT_CONFIG_KEY_{count}").into(), Some("safe.directory".into())),
        (format!("GIT_CONFIG_VALUE_{count}").into(), Some(repository)),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::fs;

    const USER: &str = "S-1-5-21-1-2-3-1001";
    const STRANGER: &str = "S-1-5-21-1-2-3-1002";

    #[test]
    fn a_repository_of_the_administrators_is_trusted_and_a_strangers_is_not() {
        let scratch = Scratch::new("ordinary");
        let root = scratch.path().join("my work");
        let inside = root.join("src");
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir(&inside).unwrap();
        // Whose the folder is, and whose what is in it.
        let found = |of_root: &str, of_git: &str| {
            let owner = |path: &Path| Some(if path.ends_with(".git") { of_git } else { of_root }.to_owned());
            repository(&inside, USER, owner)
        };
        assert_eq!(found(ADMINISTRATORS, ADMINISTRATORS), Some(root.as_path()));
        assert_eq!(found(USER, ADMINISTRATORS), Some(root.as_path()));
        assert_eq!(found(ADMINISTRATORS, USER), Some(root.as_path()));
        // Git takes that for the user's own by itself.
        assert_eq!(found(USER, USER), None);
        assert_eq!(found(ADMINISTRATORS, STRANGER), None);
        assert_eq!(found(STRANGER, ADMINISTRATORS), None);
        assert_eq!(repository(&inside, USER, |_| None), None);
    }

    #[test]
    fn a_further_work_tree_is_trusted_with_where_the_rest_of_it_is() {
        let scratch = Scratch::new("ordinary tree");
        let tree = scratch.path().join("tree");
        fs::create_dir(&tree).unwrap();
        let rest = scratch.path().join("rest").display().to_string();
        for said in ["../rest/.git/worktrees/tree", &rest] {
            fs::write(tree.join(".git"), format!("gitdir: {said}\n")).unwrap();
            let found = |of_rest: &str| {
                let owner = |path: &Path| {
                    let is_rest = path.components().any(|part| part.as_os_str() == "rest");
                    Some(if is_rest { of_rest } else { ADMINISTRATORS }.to_owned())
                };
                repository(&tree, USER, owner)
            };
            assert_eq!(found(USER), Some(tree.as_path()), "{said}");
            assert_eq!(found(STRANGER), None, "{said}");
        }
    }

    #[test]
    fn git_gets_one_more_setting_after_those_there_are() {
        let settings = |given: &[(&str, Option<&str>)], is_env_bare: bool| {
            let env = given.iter().map(|(name, value)| (name.into(), value.map(Into::into)));
            let mut launch = Launch {
                env: env.collect(),
                is_env_bare,
                ..Launch::default()
            };
            trust(&mut launch, r"C:\my work".into());
            let added = launch.env.split_off(given.len()).into_iter();
            added
                .map(|(name, value)| format!("{}={}", name.display(), value.unwrap().display()))
                .collect::<Vec<_>>()
        };
        let first = [
            "GIT_CONFIG_COUNT=1",
            "GIT_CONFIG_KEY_0=safe.directory",
            r"GIT_CONFIG_VALUE_0=C:\my work",
        ];
        assert_eq!(settings(&[], true), first);
        assert_eq!(settings(&[("GIT_CONFIG_COUNT", None)], false), first);
        assert_eq!(settings(&[("GIT_CONFIG_COUNT", Some(""))], false), first);
        let third = [
            "GIT_CONFIG_COUNT=3",
            "GIT_CONFIG_KEY_2=safe.directory",
            r"GIT_CONFIG_VALUE_2=C:\my work",
        ];
        assert_eq!(
            settings(
                &[("GIT_CONFIG_COUNT", Some("1")), ("git_config_count", Some("2"))],
                false
            ),
            third
        );
        let none: [String; 0] = [];
        assert_eq!(settings(&[("GIT_CONFIG_COUNT", Some("some"))], false), none);
    }
}
