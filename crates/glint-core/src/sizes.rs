//! Folder sizes, which Explorer never shows: from the instant search index when it has the folder
//! (instant, and kept current), otherwise measured with pdu's engine (the parallel-disk-usage crate) in a
//! worker copy of Glint: [`worker`].

use crate::AppState;
use crate::archive::Failure;
use crate::fsx::ms_since;
use crate::host::State;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use glint_model::english;
use glint_model::num::nearest_f32;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Instant;

/// Why a folder couldn't be measured.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Stop, or a newer measurement in the same tab.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// Only the index was asked, and it couldn't answer.
    #[error("not indexed")]
    NotIndexed,
    /// Glint's own exe, which runs the measuring worker, couldn't be found.
    #[error(
        "{}",
        said(english!("Glint can't find its own program to measure with: {error}"), &[("error", &.0.to_string())])
    )]
    NoProgram(io::Error),
    /// The measuring worker couldn't be started.
    #[error("{}", said(english!("Couldn't start measuring: {error}"), &[("error", &.0.to_string())]))]
    Start(io::Error),
    /// The worker started without a stdout pipe to read.
    #[error("{}", said(english!("Couldn't read the sizes."), &[]))]
    NoOutput,
    /// The worker's output isn't the tree it should write.
    #[error("{}", said(english!("The sizes measured couldn't be read: {error}"), &[("error", &.0.to_string())]))]
    Unexpected(serde_json::Error),
    /// A folder in an archive.
    #[error(transparent)]
    Archive(#[from] Failure),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A folder's size, and the sizes of what is directly in it.
#[derive(Debug)]
pub struct FolderSizes {
    /// The folder that was measured.
    pub path: String,
    /// Everything in the folder, files included, in bytes.
    pub total: u64,
    /// Subfolder name → bytes.
    pub sizes: Vec<(String, u64)>,
    /// How long the measuring took, in milliseconds.
    pub elapsed: f64,
    /// "index" or "pdu", or the archive's format ("zip", "7z") for a folder in one.
    pub engine: &'static str,
}

/// The sizing worker prints what pdu's `--json-output` does, {"unit":"bytes","tree":{"name":"C:\\dir",
/// "size":123,"children":[…]}}: the tree's top named as it was asked for (several at once: "(total)", with
/// each under it by its path), what's in a folder by its own name.
#[derive(Deserialize, Serialize, Debug, PartialEq)]
pub(crate) struct Node {
    pub size: u64,
    pub name: String,
    #[serde(default)]
    pub children: Vec<Node>,
}

#[derive(Deserialize, Serialize)]
struct Output {
    #[serde(default)]
    unit: String,
    tree: Node,
}

/// The worker's whole tree.
///
/// # Errors
///
/// When `json` isn't the tree pdu's worker writes ([`Error::Unexpected`]).
pub(crate) fn parse_tree(json: &str) -> Result<Node, Error> {
    serde_json::from_str::<Output>(json.trim())
        .map(|o| o.tree)
        .map_err(Error::Unexpected)
}

const WORKER_ARG: &str = "--sizes-worker";

/// Glint started as the sizing worker, `Glint.exe --sizes-worker <max depth> <min ratio> -- <path>…`:
/// measures each path with pdu's own engine, apparent sizes (what Explorer's Properties calls "Size"), and
/// prints the tree as pdu's `--json-output --quantity apparent-size --silent-errors` did, before anything of
/// the app starts (main.rs). A process rather than a thread because the crate's walk can't be stopped part
/// way, and a process can: a run no longer wanted (another folder, Stop, a closed tab) ends with it
/// (`proc::Slot`), however big the drive, and all of them end with Glint (`proc::spawn_tool`). Its author's suggestion
/// (KSXGitHub/parallel-disk-usage#461).
#[must_use]
pub fn worker() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(WORKER_ARG)) {
        return None;
    }
    let Some((max_depth, min_ratio, paths)) = worker_args(args) else {
        eprint!("usage: Glint.exe {WORKER_ARG} <max depth> <min ratio> -- <path>...");
        return Some(2);
    };
    let tree = measure_tree(paths, max_depth, min_ratio);
    let mut out = io::BufWriter::new(io::stdout().lock());
    let output = Output {
        unit: "bytes".into(),
        tree,
    };
    let written = serde_json::to_writer(&mut out, &output).is_ok() && io::Write::flush(&mut out).is_ok();
    Some(i32::from(!written))
}

/// The worker's command line after `--sizes-worker`: pdu's `--max-depth` (a whole number, 1 or more) and
/// `--min-ratio` (0 to under 1), then `--` and the paths.
fn worker_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<(u64, f32, Vec<PathBuf>)> {
    let max_depth = args.next()?.to_str()?.parse::<u64>().ok().filter(|&d| d >= 1)?;
    let min_ratio = args
        .next()?
        .to_str()?
        .parse::<f32>()
        .ok()
        .filter(|r| (0.0..1.0).contains(r))?;
    if args.next().as_deref() != Some(OsStr::new("--")) {
        return None;
    }
    let paths: Vec<PathBuf> = args.map(PathBuf::from).collect();
    (!paths.is_empty()).then_some((max_depth, min_ratio, paths))
}

/// What pdu's command line does with these options, as its `app/sub.rs` does it: each path's tree built in
/// parallel, several under one "(total)", what's under `min_ratio` of the whole left out, biggest first.
/// Unreadable entries count as nothing (`--silent-errors`); hard links and other drives count in full, as
/// pdu counts them by default.
fn measure_tree(paths: Vec<PathBuf>, max_depth: u64, min_ratio: f32) -> Node {
    use parallel_disk_usage::{
        data_tree::DataTree,
        device::DeviceBoundary,
        fs_tree_builder::FsTreeBuilder,
        get_size::GetApparentSize,
        hardlink::HardlinkIgnorant,
        os_string_display::OsStringDisplay,
        reporter::{ErrorOnlyReporter, ErrorReport},
        size::Bytes,
    };
    fn node(tree: &DataTree<OsStringDisplay, Bytes>) -> Node {
        Node {
            size: tree.size().into(),
            name: tree.name().to_string(),
            children: tree.children().iter().map(node).collect(),
        }
    }
    let reporter = ErrorOnlyReporter::new(ErrorReport::SILENT);
    let mut trees: Vec<DataTree<OsStringDisplay, Bytes>> = paths
        .into_iter()
        .map(|root| {
            FsTreeBuilder {
                reporter: &reporter,
                root,
                size_getter: GetApparentSize,
                hardlinks_recorder: &HardlinkIgnorant,
                device_boundary: DeviceBoundary::Cross,
                max_depth,
            }
            .into()
        })
        .collect();
    let several = trees.len() > 1;
    let mut tree = match trees.pop() {
        Some(only) if !several => only,
        last => {
            trees.extend(last);
            // The "(total)" on top is one of the `max_depth` levels, as in pdu's output.
            DataTree::dir(OsStringDisplay::os_string_from(""), Bytes::default(), trees)
                .into_par_retained(|_, depth| depth + 1 < max_depth)
        }
    };
    // pdu's `par_cull_insignificant_data`, which the crate builds only with its command line.
    if min_ratio > 0.0 {
        let minimal = nearest_f32(u64::from(tree.size())) * min_ratio;
        tree.par_retain(|descendant, _| nearest_f32(u64::from(descendant.size())) >= minimal);
    }
    tree.par_sort_by(|left, right| left.size().cmp(&right.size()).reverse());
    let mut top = node(&tree);
    if several {
        top.name = "(total)".into();
    }
    top
}

/// Glint itself as the sizing worker ([`worker`]), measuring `paths` `max_depth` levels down and leaving out
/// what's under `min_ratio` of the whole (pdu's options of the same names); its tree comes on stdout.
///
/// # Errors
///
/// When this program can't be found ([`Error::NoProgram`]).
fn worker_command<P: AsRef<OsStr>>(max_depth: u32, min_ratio: f32, paths: &[P]) -> Result<Command, Error> {
    let exe = std::env::current_exe().map_err(Error::NoProgram)?;
    let mut command = Command::new(exe);
    crate::proc::no_window(&mut command);
    command
        .arg(WORKER_ARG)
        .arg(max_depth.max(1).to_string())
        .arg(min_ratio.clamp(0.0, 0.99).to_string())
        .arg("--")
        .args(paths)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(command)
}

/// Starts the sizing worker ([`worker_command`]), which ends with Glint. Its tree comes on the pipe.
///
/// # Errors
///
/// When the worker can't be started or its output can't be taken.
pub(crate) fn start_worker<P: AsRef<OsStr>>(
    max_depth: u32,
    min_ratio: f32,
    paths: &[P],
) -> Result<(Child, ChildStdout), Error> {
    start(&mut worker_command(max_depth, min_ratio, paths)?)
}

/// Starts `command` so that it ends with Glint ([`crate::proc::spawn_tool`]), and takes its output.
///
/// # Errors
///
/// When it can't be started or its output can't be taken.
fn start(command: &mut Command) -> Result<(Child, ChildStdout), Error> {
    let mut child = crate::proc::spawn_tool(command).map_err(Error::Start)?;
    let stdout = child.stdout.take().ok_or(Error::NoOutput)?;
    Ok((child, stdout))
}

/// The total and the sizes of the first level of a tree pdu's worker wrote.
///
/// # Errors
///
/// When `json` isn't the tree pdu's worker writes.
fn parse(json: &str) -> Result<(u64, Vec<(String, u64)>), Error> {
    let root = parse_tree(json)?;
    let sizes = root.children.iter().map(|c| (c.name.clone(), c.size)).collect();
    Ok((root.size, sizes))
}

/// The index's answer for `path`, if its service runs and has the folder. Junctions and links are
/// resolved first: the index knows each folder by its real path.
fn index_sizes(path: &str) -> Option<(u64, Vec<(String, u64)>)> {
    let real = std::fs::canonicalize(path).ok()?;
    let sizes = glint_index::client::sizes_of(&real, false).ok()?;
    Some((sizes.total, sizes.sizes))
}

/// The worker measuring what's in `path`, one level deep (files come too: the list takes folders' sizes
/// only), in bytes, nothing left out.
///
/// # Errors
///
/// When the worker can't be started.
fn pdu_sizes(path: &str) -> Result<(Child, ChildStdout), Error> {
    start_worker(2, 0.0, &[path])
}

/// Sizes of every subfolder of `path`. With `index_only`, fails instead of running pdu when the
/// index can't answer (for sizing every folder as it opens, which only makes sense when it's instant).
/// Each tab asks in its own `lane`, so sizing a folder in one pane doesn't stop the other's.
///
/// # Errors
///
/// When the index can't answer with `index_only` ([`Error::NotIndexed`]), the worker fails, the answer isn't a tree,
/// or a newer run in the lane stops it ([`Error::Cancelled`]).
pub async fn folder_sizes(
    state: State<'_, AppState>,
    path: String,
    index_only: Option<bool>,
    lane: String,
) -> Result<FolderSizes, Error> {
    let started = Instant::now();
    let slot = state.sizes.slot(&lane);
    let asked = path.clone();
    // A folder in an archive: the archive's own list of entries has every size.
    if let Some(found) = spawn_blocking(move || crate::archive::folder_sizes(&asked)).await? {
        slot.kill();
        let (total, sizes, engine) = found?;
        return Ok(FolderSizes {
            path,
            total,
            sizes,
            elapsed: ms_since(started),
            engine,
        });
    }
    let asked = path.clone();
    if let Some((total, sizes)) = spawn_blocking(move || index_sizes(&asked)).await? {
        // A pdu run still going in this tab is for a folder no longer wanted.
        slot.kill();
        return Ok(FolderSizes {
            path,
            total,
            sizes,
            elapsed: ms_since(started),
            engine: "index",
        });
    }
    if index_only == Some(true) {
        return Err(Error::NotIndexed);
    }
    // Started on a blocking thread too: Windows takes its time to start a program, and the runtime has few threads.
    spawn_blocking(move || {
        let (child, mut stdout) = pdu_sizes(&path)?;
        let pid = slot.replace(child);
        let mut json = String::new();
        // What couldn't be read leaves the JSON incomplete, and parsing it reports that.
        crate::fsx::unreported(
            stdout.read_to_string(&mut json),
            crate::fsx::Unreported::NextStepReports,
        );
        if slot.finish(pid).is_none() {
            return Err(Error::Cancelled);
        }
        let (total, sizes) = parse(&json)?;
        Ok(FolderSizes {
            path,
            total,
            sizes,
            elapsed: ms_since(started),
            engine: "pdu",
        })
    })
    .await?
}

/// Stops the tab's sizing (Stop, or nobody sees the folder any more).
pub fn cancel_folder_sizes(state: &State<'_, AppState>, lane: &str) {
    state.sizes.close(lane);
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;

    #[test]
    fn parses_pdu_json() {
        let json = r#" {"schema-version":"2026-04-02","pdu":"0.24.0","unit":"bytes","tree":{"name":"C:\\repo","size":12076482,"children":[{"name":".git","size":5778575,"children":[]},{"name":"src","size":92090,"children":[]}]}}"#;
        let (total, sizes) = parse(json).unwrap();
        assert_eq!(total, 12_076_482);
        assert_eq!(sizes, [(".git".to_string(), 5_778_575), ("src".to_string(), 92_090)]);
        assert!(matches!(parse(""), Err(Error::Unexpected(_))));
    }

    #[test]
    fn a_sizing_worker_ends_with_glint() {
        // Stands in for the worker, which this test program can't run as: cmd waits for a line that never comes.
        let mut command = Command::new("cmd.exe");
        command
            .args(["/d", "/c", "set /p line="])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let (mut child, _) = start(&mut command).unwrap();
        let inside = crate::proc::helpers().expect("the helpers' job").holds(&child);
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            inside.unwrap(),
            "the worker isn't in the job that ends it with Glint: it would read the disk on without it"
        );
    }

    /// A folder of known sizes: big\ (a 3000-byte file and deep\, 500 more), small\ (10), and a 100-byte file.
    fn sample(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-sizes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("big").join("deep")).unwrap();
        std::fs::create_dir_all(dir.join("small")).unwrap();
        std::fs::write(dir.join("big").join("a.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(dir.join("big").join("deep").join("b.bin"), vec![0u8; 500]).unwrap();
        std::fs::write(dir.join("small").join("c.bin"), vec![0u8; 10]).unwrap();
        std::fs::write(dir.join("top.txt"), vec![0u8; 100]).unwrap();
        dir
    }

    fn sizes_of(node: &Node) -> Vec<(&str, u64)> {
        node.children.iter().map(|c| (c.name.as_str(), c.size)).collect()
    }

    #[test]
    fn the_worker_measures_a_folder_as_pdu_did() {
        let dir = sample("one");
        // Glint's folder sizes: two levels (the folder and what's in it), nothing left out, biggest first.
        let tree = measure_tree(vec![dir.clone()], 2, 0.0);
        assert_eq!(tree.name, dir.to_string_lossy());
        assert_eq!(tree.size, 3610);
        assert_eq!(sizes_of(&tree), [("big", 3500), ("top.txt", 100), ("small", 10)]);
        assert!(
            tree.children.iter().all(|c| c.children.is_empty()),
            "deeper levels count but aren't listed"
        );
        // Three levels, and what's under a tenth of the whole left out (small\ and top.txt).
        let tree = measure_tree(vec![dir.clone()], 3, 0.1);
        assert_eq!(sizes_of(&tree), [("big", 3500)]);
        assert_eq!(sizes_of(&tree.children[0]), [("a.bin", 3000), ("deep", 500)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_folders_come_under_a_total_each_by_its_path() {
        let dir = sample("several");
        let (big, small) = (dir.join("big"), dir.join("small"));
        let tree = measure_tree(vec![small.clone(), big.clone()], 2, 0.0);
        assert_eq!(tree.name, "(total)");
        assert_eq!(tree.size, 3510);
        let big_name = big.to_string_lossy();
        let small_name = small.to_string_lossy();
        assert_eq!(sizes_of(&tree), [(big_name.as_ref(), 3500), (small_name.as_ref(), 10)]);
        // The total is one of the two levels (Clean up asks for just each path's size), as pdu had it.
        assert!(tree.children.iter().all(|c| c.children.is_empty()));
        let tree = measure_tree(vec![small, big], 3, 0.0);
        assert_eq!(sizes_of(&tree.children[0]), [("a.bin", 3000), ("deep", 500)]);
        assert_eq!(tree.children[0].children[1].children, Vec::<Node>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_worker_prints_reads_back() {
        let dir = sample("json");
        let tree = measure_tree(vec![dir.clone()], 2, 0.0);
        let json = serde_json::to_string(&Output {
            unit: "bytes".into(),
            tree,
        })
        .unwrap();
        assert!(
            json.starts_with(r#"{"unit":"bytes","tree":{"size":3610,"name":"#),
            "{json}"
        );
        let (total, sizes) = parse(&json).unwrap();
        assert_eq!(total, 3610);
        assert_eq!(
            sizes,
            [
                ("big".to_string(), 3500),
                ("top.txt".to_string(), 100),
                ("small".to_string(), 10)
            ]
        );
        // A path that isn't there counts as nothing, as pdu's --silent-errors had it.
        let gone = measure_tree(vec![dir.join("gone")], 2, 0.0);
        assert_eq!((gone.size, gone.children.len()), (0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_workers_command_line_is_checked() {
        let args = |list: &[&str]| worker_args(list.iter().map(std::ffi::OsString::from));
        assert_eq!(
            args(&["2", "0", "--", r"C:\a", r"C:\b c"]),
            Some((2, 0.0, vec![PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b c")]))
        );
        assert_eq!(
            args(&["4", "0.0001", "--", r"C:\a"]).map(|(d, r, _)| (d, r)),
            Some((4, 0.0001))
        );
        assert_eq!(args(&["0", "0", "--", r"C:\a"]), None, "a depth of 0");
        assert_eq!(args(&["2", "1", "--", r"C:\a"]), None, "a ratio of 1");
        assert_eq!(args(&["2", "0", r"C:\a"]), None, "no --");
        assert_eq!(args(&["2", "0", "--"]), None, "no path");
        assert_eq!(args(&["two", "0", "--", r"C:\a"]), None);
        // What Glint asks for: the depth and ratio it means, then the paths after "--".
        let command = worker_command(2, 0.0, &[r"C:\a b"]).unwrap();
        let given: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(given, [WORKER_ARG, "2", "0", "--", r"C:\a b"]);
    }

    /// Why folder sizes couldn't be measured is said in the interface's language; Windows' words go in as Windows
    /// gives them, and a stop keeps its plain word, which the window says in its own.
    #[test]
    fn why_sizes_were_not_measured_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let bad = || serde_json::from_str::<u8>("x").unwrap_err();
        let said = speaking(Language::Pseudo, || {
            [
                Error::NoProgram(io::Error::other("Access is denied.")),
                Error::Start(io::Error::other("Access is denied.")),
                Error::NoOutput,
                Error::Unexpected(bad()),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[0].contains("Access is denied."), "{}", said[0]);
        assert_eq!(speaking(Language::Pseudo, || Error::Cancelled.to_string()), "cancelled");
    }
}
