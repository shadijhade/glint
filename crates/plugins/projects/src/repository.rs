//! Asks Git about projects. Nothing here changes anything, and Git runs no program that a repository names in its settings.

use glint_num::{nearest_f64, saturating_u32};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use glint_plugin::programs::program;
use std::collections::HashSet;

/// What Git says of a project.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    /// There is none while an older commit is checked out.
    pub branch: Option<String>,
    /// How many files are different from the last commit.
    pub changes: u64,
    /// How many stashes there are.
    pub stashes: u64,
    /// Whether it knows a server at all.
    pub has_server: bool,
    /// How many commits are on no server.
    pub to_push: u64,
    /// How many the server had at the last fetch that aren't here.
    pub to_pull: u64,
    /// Whether Git can't read one of its submodules, so that there can be more of all this.
    pub is_partial: bool,
}

const ENVIRONMENT: [(&str, &str); 4] = [
    // Nobody could answer, and nothing is fetched only to see what has changed.
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_NO_LAZY_FETCH", "1"),
    // Whoever only looks doesn't hinder a Git that the person runs at the same time.
    ("GIT_OPTIONAL_LOCKS", "0"),
    // In English it can be told why something failed.
    ("LC_ALL", "C"),
];

const STATUS: [&str; 7] = [
    "status",
    "--porcelain=v2",
    "-z",
    "--branch",
    "--show-stash",
    "--untracked-files=normal",
    "--ignore-submodules=dirty",
];

/// Whether Git is on this PC.
pub async fn is_git_there() -> Done<bool> {
    match program("git", ["--version"]).run().await {
        Ok(_) => Ok(true),
        // The person stopped it, which says nothing about Git.
        Err(Fault::Stopped) => Err(Fault::Stopped),
        Err(_) => Ok(false),
    }
}

/// What Git says of the repository in a `folder`. There is nothing when Git can't read it. A worktree has the branches and
/// stashes of the repository that it belongs to, and they count only there.
pub async fn state_of(folder: &str, is_worktree: bool) -> Done<Option<State>> {
    match state_in(folder, is_worktree).await {
        Err(Fault::Exited(_)) => Ok(None),
        said => said,
    }
}

async fn state_in(folder: &str, is_worktree: bool) -> Done<Option<State>> {
    let settings = settings_of(folder).await?;
    let Some(mut asks) = settings.off else {
        return Ok(None);
    };
    asks.extend(STATUS.map(str::to_owned));
    let Status { has_commit, mut state } = Status::read(&ask(folder, &asks, &[0]).await?);
    state.has_server = settings.has_server;
    if is_worktree {
        state.stashes = 0;
    }
    if state.has_server {
        let mut counts = vec!["rev-list", "--count"];
        // On a new branch there is no HEAD before its first commit, but others can have commits.
        counts.extend(has_commit.then_some("HEAD"));
        counts.extend((!is_worktree).then_some("--branches"));
        counts.extend(["--not", "--remotes"]);
        state.to_push = count_in(&ask(folder, &counts, &[0]).await?);
    }
    Ok(Some(state))
}

/// Whether a folder is in a repository, which can begin above it.
pub async fn is_in_repository(folder: &str) -> Done<bool> {
    let said = ask(folder, &["rev-parse", "--is-inside-work-tree"], &[0, 128]).await?;
    Ok(trimmed(&said) == "true")
}

/// What Git keeps of what is in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kept {
    /// How long the path of the folder is.
    long: usize,
    /// The files and the folders around them, by their paths from the folder on, in small letters: the names on the disk can
    /// have got other capitals since Git heard of them.
    paths: HashSet<String>,
}

impl Kept {
    /// Whether Git keeps anything of what is at a path, which is that of the folder or below it.
    #[must_use]
    pub fn has(&self, path: &str) -> bool {
        let below = path.get(self.long..).unwrap_or_default();
        let below = below.to_lowercase().replace('\\', "/");
        self.paths.contains(below.strip_prefix('/').unwrap_or(&below))
    }

    fn of(folder: &str, files: &str) -> Self {
        let (files, mut paths) = (files.to_lowercase(), HashSet::new());
        for file in files.split('\0').filter(|file| !file.is_empty()) {
            // The file and the folders around it, up to one that is known already.
            let mut path = file;
            while !paths.contains(path) {
                paths.insert(path.to_owned());
                path = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            }
        }
        Self {
            long: folder.len(),
            paths,
        }
    }
}

/// What Git keeps of what is in a `folder`, in which a repository begins when `is_repository` says so: what Git doesn't know
/// as one is broken then. There is no answer when Git can't read the repository.
pub async fn kept_in(folder: &str, is_repository: bool) -> Done<Option<Kept>> {
    match ask(folder, &["ls-files", "-z"], &[0]).await {
        Ok(files) => Ok(Some(Kept::of(folder, &files))),
        Err(Fault::Exited(exited)) => {
            let is_none = !is_repository && exited.errors.contains("not a git repository");
            Ok(is_none.then(|| Kept::of(folder, "")))
        }
        Err(fault) => Err(fault),
    }
}

async fn ask<A: AsRef<str>>(folder: &str, args: &[A], codes: &[i64]) -> Done<String> {
    let settings = ["--no-pager", "-c", "core.fsmonitor=false"];
    let args = settings.into_iter().chain(args.iter().map(AsRef::as_ref));
    let mut git = program("git", args).within(folder).codes(codes);
    for (key, value) in ENVIRONMENT {
        git = git.env(key, value);
    }
    Ok(git.run().await?.text)
}

/// What is to be known of a repository's settings before Git is asked anything else.
#[derive(Debug, PartialEq, Eq)]
struct Settings {
    /// Whether it knows a server.
    has_server: bool,
    /// The arguments that turn off the filters which the settings name: they are programs that Git runs for a status. There
    /// are none when one has a name that Git would misread there.
    off: Option<Vec<String>>,
}

async fn settings_of(folder: &str) -> Done<Settings> {
    let wanted = r"^(remote\..*\.url|filter\..*\.(clean|process))$";
    let asks = [
        "config",
        "-z",
        "--includes",
        "--show-scope",
        "--name-only",
        "--get-regexp",
        wanted,
    ];
    // The code is 1 where there are none.
    Ok(Settings::read(&ask(folder, &asks, &[0, 1]).await?))
}

impl Settings {
    /// Reads the names of settings. Before each stands whose it is.
    fn read(said: &str) -> Self {
        let words: Vec<&str> = said.split('\0').collect();
        let own = words.windows(2).filter(|pair| ["local", "worktree"].contains(&pair[0]));
        let own: Vec<&str> = own.map(|pair| pair[1]).collect();
        let filters: Vec<&&str> = own.iter().filter(|name| name.starts_with("filter.")).collect();
        let turned_off = |name: &&&str| {
            let filter = name.rsplit_once('.').map_or(**name, |(filter, _)| filter);
            [
                "-c".to_owned(),
                format!("{name}="),
                "-c".to_owned(),
                format!("{filter}.required=false"),
            ]
        };
        let is_misread = filters.iter().any(|name| name.contains('='));
        Self {
            has_server: own.iter().any(|name| name.starts_with("remote.")),
            off: (!is_misread).then(|| filters.iter().flat_map(turned_off).collect()),
        }
    }
}

/// What a status says.
struct Status {
    /// Whether the branch has any commit.
    has_commit: bool,
    state: State,
}

impl Status {
    /// Reads the status in Git's format for programs, version 2, in which a NUL ends each entry.
    fn read(text: &str) -> Self {
        let (mut has_commit, mut state) = (false, State::default());
        let mut entries = text.split('\0');
        while let Some(entry) = entries.next() {
            let mut words = entry.split(' ');
            let mut word = || words.next().unwrap_or_default();
            match word() {
                "" => {}
                "#" => match (word(), word(), word()) {
                    ("branch.oid", commit, _) => has_commit = commit != "(initial)",
                    ("branch.head", branch, _) if branch != "(detached)" => state.branch = Some(branch.to_owned()),
                    // "+2 -1": how many are here alone, and how many there.
                    ("branch.ab", _, behind) => state.to_pull = count_in(behind.trim_start_matches('-')),
                    ("stash", count, _) => state.stashes = count_in(count),
                    _ => {}
                },
                kind => {
                    state.changes += 1;
                    // What it was called before is an entry of its own.
                    if kind == "2" {
                        entries.next();
                    }
                }
            }
        }
        Self { has_commit, state }
    }
}

/// The count that Git has written. It is 0 for anything else.
fn count_in(text: &str) -> u64 {
    count_of(js::number(text))
}

/// A number as a count. No repository has billions of anything, and so those of several can be added up.
#[must_use]
pub fn count_of(number: f64) -> u64 {
    saturating_u32(number).into()
}

/// A count as Glint and a table have it.
#[must_use]
pub fn number_of(count: u64) -> f64 {
    nearest_f64(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_read_with_what_a_file_was_called_before() {
        let text = "# branch.oid 096eb9ea\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\0# stash 4\0\
                    1 .M N... 100644 100644 100644 a b src/a b.ts\x002 R. N... 100644 100644 100644 a b R100 new.ts\0old.ts\0? x\0";
        let Status { has_commit, state } = Status::read(text);
        assert!(has_commit);
        assert_eq!(state.branch.as_deref(), Some("main"));
        assert_eq!((state.changes, state.stashes, state.to_pull), (3, 4, 3));
        let Status { has_commit, state } = Status::read("# branch.oid (initial)\0# branch.head (detached)\0");
        assert!(!has_commit);
        assert_eq!(state, State::default());
    }

    #[test]
    fn only_what_the_repository_sets_itself_counts() {
        let said = "system\0filter.lfs.clean\0global\0remote.all.url\0local\0filter.own.process\0worktree\0remote.origin.url\0";
        let Settings { has_server, off } = Settings::read(said);
        assert!(has_server);
        let off = off.unwrap_or_default();
        assert_eq!(off, ["-c", "filter.own.process=", "-c", "filter.own.required=false"]);
        assert_eq!(Settings::read("local\0filter.a=b.clean\0").off, None);
        assert_eq!(
            Settings::read(""),
            Settings {
                has_server: false,
                off: Some(Vec::new())
            }
        );
    }

    #[test]
    fn a_folder_is_kept_when_anything_in_it_is() {
        let kept = Kept::of(r"D:\Code\shop", "src/Main.ts\0dist/index.js\0");
        for path in ["", r"\src", r"\SRC\main.ts", r"\dist"] {
            assert!(kept.has(&format!(r"D:\Code\shop{path}")), "{path}");
        }
        assert!(!kept.has(r"D:\Code\shop\dis") && !kept.has(r"D:\Code\shop\src\other"));
        assert!(!Kept::of(r"D:\Code\shop", "").has(r"D:\Code\shop"));
        assert!(Kept::of(r"D:\", "a/b\0").has(r"D:\A"));
    }
}
