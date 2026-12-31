//! Build output and package caches that a project's tools make again, told apart from folders that only share their
//! name by the project files beside them, and dated by when their project last changed.

use super::programs::{self, Programs};
use super::search::{fd_paths, index_search, sizes};
use super::{
    Engines, Error, Extras, Found, Phase, Report, Reporter, Run, ScanOptions, ms_of, now_ms, off_limits_lower, report,
};
use glint_model::paths::into_text;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::time::Instant;

/// What tells a folder of build output or cache from any folder of that name.
#[derive(Debug, Clone, Copy)]
pub(super) enum Marker {
    /// One of these files is beside it, in the project's folder.
    Beside(&'static [&'static str]),
    /// A file with one of these extensions is beside it.
    BesideExt(&'static [&'static str]),
    /// These folders are all beside it.
    BesideDirs(&'static [&'static str]),
    /// One of these files is in it.
    Inside(&'static [&'static str]),
    /// Its name alone: a cache nothing else is called.
    Anywhere,
}

/// A kind of developer junk: the folders' names, what proves them so, and what to call them.
pub(super) struct Rule {
    pub(super) names: &'static [&'static str],
    pub(super) marker: Marker,
    pub(super) what: &'static str,
}

pub(super) const RULES: &[Rule] = &[
    Rule {
        names: &[
            "node_modules",
            ".next",
            ".nuxt",
            ".svelte-kit",
            ".turbo",
            ".parcel-cache",
            ".angular",
            ".expo",
            "dist",
            "out",
            ".output",
            "coverage",
            ".vite",
            ".cache",
            "storybook-static",
            "bower_components",
        ],
        marker: Marker::Beside(&["package.json"]),
        what: "Node.js packages and builds",
    },
    Rule {
        names: &["target"],
        marker: Marker::Beside(&["Cargo.toml"]),
        what: "Rust builds",
    },
    Rule {
        names: &["target"],
        marker: Marker::Beside(&["pom.xml", "build.sbt"]),
        what: "Maven and sbt builds",
    },
    Rule {
        names: &[".gradle", "build"],
        marker: Marker::Beside(&[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ]),
        what: "Gradle builds",
    },
    Rule {
        names: &[".cxx", ".externalNativeBuild"],
        marker: Marker::Beside(&["build.gradle", "build.gradle.kts"]),
        what: "Android native builds",
    },
    // Before .NET's: a Unity project has .csproj files beside its Obj too.
    Rule {
        names: &["Library", "Temp", "Obj", "Logs", "MemoryCaptures"],
        marker: Marker::BesideDirs(&["Assets", "ProjectSettings"]),
        what: "Unity caches",
    },
    Rule {
        names: &["bin", "obj"],
        marker: Marker::BesideExt(&["csproj", "fsproj", "vbproj"]),
        what: ".NET builds",
    },
    Rule {
        names: &["TestResults", "publish", "packages", ".vs", "ipch"],
        marker: Marker::BesideExt(&["csproj", "fsproj", "vbproj", "sln", "slnx"]),
        what: ".NET builds",
    },
    // Only beside a solution, never without: "Debug", "Release" and "x64" are folders many things have.
    Rule {
        names: &["Debug", "Release", "x64"],
        marker: Marker::BesideExt(&["sln", "slnx"]),
        what: "MSVC builds",
    },
    Rule {
        names: &[".venv", "venv"],
        marker: Marker::Inside(&["pyvenv.cfg"]),
        what: "Python virtual environments",
    },
    Rule {
        names: &[
            "__pycache__",
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
            ".hypothesis",
            ".nox",
            ".ipynb_checkpoints",
        ],
        marker: Marker::Anywhere,
        what: "Python and Jupyter caches",
    },
    Rule {
        names: &[".tox"],
        marker: Marker::Beside(&["tox.ini", "pyproject.toml", "setup.cfg"]),
        what: "Python and Jupyter caches",
    },
    Rule {
        names: &["htmlcov", ".coverage"],
        marker: Marker::Anywhere,
        what: "Python coverage reports",
    },
    Rule {
        names: &["__pypackages__"],
        marker: Marker::Beside(&["pyproject.toml"]),
        what: "Python packages",
    },
    Rule {
        names: &["Binaries", "Intermediate", "Saved", "DerivedDataCache"],
        marker: Marker::BesideExt(&["uproject"]),
        what: "Unreal Engine caches",
    },
    Rule {
        names: &["build", "out", "cmake-build-debug", "cmake-build-release"],
        marker: Marker::Inside(&["CMakeCache.txt"]),
        what: "CMake builds",
    },
    Rule {
        names: &[".terraform"],
        marker: Marker::BesideExt(&["tf"]),
        what: "Terraform providers",
    },
    Rule {
        names: &[".dart_tool", "build"],
        marker: Marker::Beside(&["pubspec.yaml"]),
        what: "Dart and Flutter builds",
    },
    Rule {
        names: &[".build", ".swiftpm"],
        marker: Marker::Beside(&["Package.swift"]),
        what: "Swift builds",
    },
    Rule {
        names: &["Pods"],
        marker: Marker::Beside(&["Podfile"]),
        what: "CocoaPods packages",
    },
    Rule {
        names: &["_build", ".elixir_ls"],
        marker: Marker::Beside(&["mix.exs"]),
        what: "Elixir builds",
    },
    Rule {
        names: &["vendor"],
        marker: Marker::Beside(&["composer.json"]),
        what: "Composer packages",
    },
    Rule {
        names: &["vendor"],
        marker: Marker::Beside(&["Gemfile"]),
        what: "Ruby gems",
    },
    Rule {
        names: &[".stack-work"],
        marker: Marker::Beside(&["stack.yaml"]),
        what: "Haskell Stack builds",
    },
    Rule {
        names: &["dist-newstyle"],
        marker: Marker::BesideExt(&["cabal"]),
        what: "Cabal builds",
    },
    Rule {
        names: &[".zig-cache", "zig-cache", "zig-out"],
        marker: Marker::Beside(&["build.zig"]),
        what: "Zig caches and builds",
    },
    Rule {
        names: &[".godot"],
        marker: Marker::Beside(&["project.godot"]),
        what: "Godot caches",
    },
    Rule {
        names: &["elm-stuff"],
        marker: Marker::Beside(&["elm.json"]),
        what: "Elm packages",
    },
];

/// Every folder name a rule looks for, each once.
pub(super) fn names() -> Vec<&'static str> {
    let mut seen = HashSet::new();
    RULES
        .iter()
        .flat_map(|r| r.names.iter().copied())
        .filter(|n| seen.insert(n.to_ascii_lowercase()))
        .collect()
}

/// Whether `marker` holds for the folder `dir` (named for a rule): the files beside or in it.
fn holds(marker: Marker, dir: &Path) -> bool {
    let parent = dir.parent();
    match marker {
        Marker::Anywhere => true,
        Marker::Beside(files) => parent.is_some_and(|p| files.iter().any(|f| p.join(f).is_file())),
        Marker::Inside(files) => files.iter().any(|f| dir.join(f).is_file()),
        Marker::BesideDirs(dirs) => parent.is_some_and(|p| dirs.iter().all(|d| p.join(d).is_dir())),
        Marker::BesideExt(exts) => parent.and_then(|p| std::fs::read_dir(p).ok()).is_some_and(|entries| {
            entries.flatten().any(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| exts.iter().any(|ext| x.eq_ignore_ascii_case(ext)))
                    && e.file_type().is_ok_and(|t| t.is_file())
            })
        }),
    }
}

/// The rule a folder at `path` falls under, if any: its name, then what's beside it.
fn rule_for(path: &Path) -> Option<&'static Rule> {
    let name = path.file_name()?;
    RULES
        .iter()
        .find(|r| r.names.iter().any(|n| name.eq_ignore_ascii_case(n)) && holds(r.marker, path))
}

/// Whether the folder at `path` is developer junk by the rules above, and not part of an installed program. Aware
/// counts a folder's junk with it, so a folder's menu and Clean up agree on which folders are junk.
pub(crate) fn is_junk_folder(path: &Path) -> bool {
    rule_for(path).is_some() && !programs::own(&into_text(path).to_lowercase()) && !Programs::default().hold(path)
}

/// A folder found by name, with its size when what found it knows it.
pub(super) struct Candidate {
    pub(super) path: String,
    pub(super) size: Option<u64>,
}

/// Keeps the candidates that are junk, outermost only: sorted, a path comes after every folder it's
/// in, so what's inside a folder already taken is passed over without looking.
pub(super) fn keep_junk(mut candidates: Vec<Candidate>) -> Vec<(Candidate, &'static str)> {
    candidates.sort_by_cached_key(|c| c.path.to_lowercase());
    candidates.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path));
    let mut programs = Programs::default();
    let mut taken: HashSet<String> = HashSet::new();
    let mut kept = Vec::new();
    for candidate in candidates {
        let lower = candidate.path.to_lowercase();
        let inside = Path::new(&lower)
            .ancestors()
            .skip(1)
            .any(|a| a.to_str().is_some_and(|a| taken.contains(a)));
        // Where Clean up never looks (Windows, the Recycle Bin, where programs are: the index or a root
        // inside one can still name it), a link (a worktree's node_modules, a junction to the main
        // checkout's) frees nothing, and what it points at is found on its own.
        if inside
            || off_limits_lower(&lower)
            || programs::own(&lower)
            || std::fs::symlink_metadata(&candidate.path).is_ok_and(|m| m.file_type().is_symlink())
        {
            continue;
        }
        let path = Path::new(&candidate.path);
        if let Some(rule) = rule_for(path)
            && !programs.hold(path)
        {
            taken.insert(lower);
            kept.push((candidate, rule.what));
        }
    }
    kept
}

/// How many entries a project is looked through for its date before giving up on it.
const WALK_LIMIT: usize = 50_000;

/// When the project folder `project` last changed: the newest date of what's in it, leaving out its
/// junk (`skip`, lowercase paths) and `.git` (a fetch isn't work on it), and not following links. A
/// change in the last hour ends the look. 0 when it holds more than [`WALK_LIMIT`] entries or can't
/// be read, so a big project is never taken for one left alone.
pub(super) fn last_changed(project: &Path, skip: &HashSet<String>, stop: &AtomicBool) -> i64 {
    let Ok(top) = std::fs::metadata(project) else { return 0 };
    let now = now_ms();
    let mut newest = ms_of(&top);
    let mut pending = vec![project.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > WALK_LIMIT || stop.load(Ordering::Relaxed) {
                return 0;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                let path = entry.path();
                // The folders kept are text, as the index and fd name them.
                if entry.file_name().eq_ignore_ascii_case(".git") || skip.contains(&into_text(&path).to_lowercase()) {
                    continue;
                }
                pending.push(path);
            }
            if let Ok(meta) = entry.metadata() {
                newest = newest.max(ms_of(&meta));
            }
            if newest > now - 3_600_000 {
                return newest;
            }
        }
    }
    newest
}

/// [`last_changed`] for each of `projects`, a few at a time.
fn projects_changed(projects: &[PathBuf], skip: &HashSet<String>, stop: &AtomicBool) -> Vec<i64> {
    let next = AtomicUsize::new(0);
    let dates: Vec<AtomicI64> = projects.iter().map(|_| AtomicI64::new(0)).collect();
    let workers = std::thread::available_parallelism()
        .map_or(4, NonZero::get)
        .clamp(2, 8)
        .min(projects.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(project) = projects.get(at) else { break };
                    dates[at].store(last_changed(project, skip, stop), Ordering::Relaxed);
                }
            });
        }
    });
    dates.into_iter().map(AtomicI64::into_inner).collect()
}

/// The sizes of `paths`, asking `measure` once more for what it left out (a folder locked or
/// unreadable for a moment can be lost the first time). What is still missing is kept in the report
/// as unsized: its path is worth cleaning even when its size is unknown.
///
/// # Errors
///
/// When `measure` fails the first time, or the run is stopped (the retry is dropped with its paths
/// kept, but a stopped run still stops).
pub(super) fn resolve_sizes(
    paths: &[String],
    mut measure: impl FnMut(&[String]) -> Result<HashMap<String, u64>, Error>,
) -> Result<(HashMap<String, u64>, Vec<String>), Error> {
    let mut measured = if paths.is_empty() {
        HashMap::new()
    } else {
        measure(paths)?
    };
    let missing: Vec<String> = paths
        .iter()
        .filter(|path| !measured.contains_key(&path.to_lowercase()))
        .cloned()
        .collect();
    if !missing.is_empty() {
        match measure(&missing) {
            Ok(again) => measured.extend(again),
            Err(error @ Error::Cancelled) => return Err(error),
            // The rest stay unknown, listed with size 0 and named as unsized.
            Err(_) => {}
        }
    }
    let mut unsized_paths: Vec<String> = paths
        .iter()
        .filter(|path| !measured.contains_key(&path.to_lowercase()))
        .cloned()
        .collect();
    unsized_paths.sort();
    Ok((measured, unsized_paths))
}

/// [`resolve_sizes`] for `paths`, reporting each batch sized to `progress` (with `found_bytes` already
/// known from the search).
///
/// # Errors
///
/// As [`resolve_sizes`]: when a batch can't be measured, or the run is stopped.
fn measure_with_progress(
    paths: &[String],
    run: &Run,
    progress: &Reporter,
    found_bytes: u64,
) -> Result<(HashMap<String, u64>, Vec<String>), Error> {
    let mut folders = 0usize;
    let mut bytes = 0u64;
    resolve_sizes(paths, |chunk| {
        let chunk_sizes = sizes(chunk, run)?;
        folders = folders.saturating_add(chunk_sizes.len());
        bytes = chunk_sizes.values().fold(bytes, |sum, size| sum.saturating_add(*size));
        progress.update(Phase::Sizing, 0, folders, found_bytes.saturating_add(bytes));
        Ok(chunk_sizes)
    })
}

/// Developer junk below `root`, biggest first, with `options`.
///
/// # Errors
///
/// When the run is stopped, or the sizes of what was found can't be measured (see [`sizes`]).
pub(super) fn find_junk(
    root: &str,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
) -> Result<Report, Error> {
    let started = Instant::now();
    let mut engines = Engines::default();
    let names = names();
    let mut candidates = Vec::new();
    let mut bytes = 0u64;
    progress.phase(Phase::Searching, 0, 0, 0);
    let queries: Vec<String> = names.iter().map(|name| format!("folder: \"{name}*\"")).collect();
    // A whole-name glob finds "build*" too: the exact name is kept.
    let exact = |hit: &glint_index::proto::Hit| {
        hit.dir
            && hit
                .path
                .rsplit('\\')
                .next()
                .is_some_and(|n| names.iter().any(|name| n.eq_ignore_ascii_case(name)))
    };
    let indexed = if use_index {
        index_search(root, &queries, true, programs::PLACES, &run.stop, |hit| {
            if exact(&hit) {
                bytes = bytes.saturating_add(hit.size);
                candidates.push(Candidate {
                    path: hit.path,
                    size: Some(hit.size),
                });
                progress.update(Phase::Searching, 0, candidates.len(), bytes);
            }
        })
    } else {
        None
    };
    run.stopped()?;
    engines.index = indexed.is_some();
    let mut roots = indexed.unwrap_or_else(|| vec![root.to_string()]);
    engines.fd = !roots.is_empty();
    let pattern = format!("{{{}}}", names.join(","));
    while !roots.is_empty() {
        // Not going into what it finds: what's inside junk is junk too.
        let found = fd_paths(
            &["--hidden", "--ignore-case", "--type=directory", "--prune", "--glob"],
            Some(&pattern),
            &roots,
            programs::PLACES,
            run,
        )?;
        // A folder that only has junk's name (a "build" of one's own) is looked into next.
        roots = found
            .iter()
            .filter(|path| rule_for(Path::new(path)).is_none())
            .cloned()
            .collect();
        candidates.extend(found.into_iter().map(|path| Candidate { path, size: None }));
        progress.update(Phase::Searching, 0, candidates.len(), bytes);
    }
    let kept = keep_junk(candidates);
    let to_measure: Vec<String> = kept
        .iter()
        .filter(|(c, _)| c.size.is_none())
        .map(|(c, _)| c.path.clone())
        .collect();
    engines.pdu = !to_measure.is_empty();
    progress.phase(Phase::Sizing, 0, kept.len(), bytes);
    let (measured, unsized_paths) = measure_with_progress(&to_measure, run, progress, bytes)?;
    // Each project once (its node_modules and .next share one), dated by what's in it.
    let skip: HashSet<String> = kept.iter().map(|(c, _)| c.path.to_lowercase()).collect();
    let project_of = |path: &str| Path::new(path).parent().map(Path::to_path_buf);
    let mut projects: Vec<PathBuf> = kept.iter().filter_map(|(c, _)| project_of(&c.path)).collect();
    projects.sort_by_cached_key(|p| crate::fsx::lowercase(p.as_os_str()));
    projects.dedup_by(|a, b| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()));
    let dates = projects_changed(&projects, &skip, &run.stop);
    run.stopped()?;
    let changed: HashMap<OsString, i64> = projects
        .iter()
        .map(|p| crate::fsx::lowercase(p.as_os_str()))
        .zip(dates)
        .collect();
    let items = kept
        .into_iter()
        .map(|(c, kind)| {
            let size = c
                .size
                .or_else(|| measured.get(&c.path.to_lowercase()).copied())
                .unwrap_or(0);
            let date = project_of(&c.path)
                .and_then(|p| changed.get(&crate::fsx::lowercase(p.as_os_str())).copied())
                .unwrap_or(0);
            Found::new(c.path, size, date, kind)
        })
        .collect();
    let report = report(
        items,
        false,
        &engines,
        Extras {
            unsized_paths,
            ..Default::default()
        },
        options,
        started,
    );
    progress.phase(Phase::Done, 0, report.items.len(), report.total);
    Ok(report)
}
