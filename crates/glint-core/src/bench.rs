//! `Glint.exe bench`: times the work behind the README's benchmark table on this PC, stage by stage, so a change made
//! for speed can say what it did (and where the time goes before one is made). It runs inside Glint's own binary, so it
//! measures the very code the app runs: listing a folder (Windows' enumeration, the sort, and the two together), name
//! search, typo search and folder sizes through the instant search service when it's running, with `--make`, the same
//! listing and the window's filters on generated files (the same names on every PC), and, with `--copy`, copying many
//! small files one at a time, several at once and with Windows' copy engine, from one folder and from many, copying a
//! big file, and moving files on their drive by Glint's renames against Windows' engine.
//!
//! `npm run bench` (scripts/bench.mjs) runs it and compares the run with the one before. Each measure
//! is run `--runs` times (after one warm-up run), and its median, its 95th percentile and its best are reported, in ms.
//! What the window keeps of a measured run (`GLINT_FRAME_STATS`, glint-kit's perf.rs) is written as the same [`Report`].

use crate::fsx::{Unreported, unreported};
use crate::shell::{FileOp, Mover, transfer};
use glint_model::paths::into_text;
use serde::Serialize;
use std::collections::BTreeSet;
use std::error::Error;
use std::io::Write;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// One thing that was timed, and what its times come to, in ms.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Measure {
    name: String,
    median_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    best_ms: f64,
    /// What it worked on: a folder's items, a search's results, files copied. Of the window's numbers, how many there
    /// were.
    items: u64,
}

impl Measure {
    /// What `times`, in ms, come to. `None` without any.
    #[must_use]
    pub fn of(name: String, mut times: Vec<f64>, items: u64) -> Option<Self> {
        times.sort_by(f64::total_cmp);
        let (best_ms, max_ms) = (*times.first()?, *times.last()?);
        // The least of them that at least `percent` in a hundred are no longer than.
        let within = |percent: usize| times[(times.len() * percent).div_ceil(100) - 1];
        Some(Self {
            name,
            median_ms: times[times.len() / 2],
            p95_ms: within(95),
            p99_ms: within(99),
            max_ms,
            best_ms,
            items,
        })
    }
}

/// The memory this process used at a step of a measured run, in MB.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryUse {
    after: String,
    working_set_mb: f64,
    private_mb: f64,
    peak_working_set_mb: f64,
}

impl MemoryUse {
    /// What it uses now, after the step `after`. `None` when Windows won't say.
    #[must_use]
    pub fn now(after: &str) -> Option<Self> {
        let used = glint_win::process::memory()?;
        // A process of 2^53 bytes, where an f64 starts to round, is far off.
        #[expect(
            clippy::cast_precision_loss,
            reason = "a process's bytes are counted exactly in an f64"
        )]
        let mb = |bytes: usize| bytes as f64 / f64::from(1 << 20);
        Some(Self {
            after: after.to_string(),
            working_set_mb: mb(used.working_set),
            private_mb: mb(used.private),
            peak_working_set_mb: mb(used.peak_working_set),
        })
    }
}

/// A run's numbers, as scripts/bench.mjs reads them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    version: &'static str,
    /// Unix ms.
    when: i64,
    cpu: String,
    threads: usize,
    runs: usize,
    measures: Vec<Measure>,
    /// The window's, step by step: `Glint.exe bench` has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    memory: Vec<MemoryUse>,
}

impl Report {
    /// `measures` and `memory` as this version's numbers on this PC now, each measure timed `runs` times.
    #[must_use]
    pub fn new(runs: usize, measures: Vec<Measure>, memory: Vec<MemoryUse>) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION"),
            when: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
            cpu: std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
            threads: std::thread::available_parallelism().map_or(1, NonZero::get),
            runs,
            measures,
            memory,
        }
    }

    /// Writes it to `out` as JSON, in a folder made for it when there is none.
    ///
    /// # Errors
    ///
    /// When the file can't be written.
    pub fn write(&self, out: &Path) -> std::io::Result<()> {
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(out, serde_json::to_string_pretty(self)?)
    }
}

struct Options {
    out: Option<PathBuf>,
    runs: usize,
    copy: usize,
    make: usize,
    fill: Option<PathBuf>,
    folders: Vec<String>,
}

/// `Glint.exe bench [--runs N] [--out file.json] [--copy N] [--make N] [folder…]`, or `Glint.exe bench --fill <folder>
/// [--make N]`, which only makes the generated files there, for a window to open: None when that isn't what was asked.
pub fn cli() -> Option<i32> {
    let mut args = crate::proc::args();
    if args.next().as_deref() != Some("bench") {
        return None;
    }
    let mut options = Options {
        out: None,
        runs: 7,
        copy: 0,
        make: 0,
        fill: None,
        folders: Vec::new(),
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => options.out = args.next().map(PathBuf::from),
            "--runs" => options.runs = args.next().and_then(|n| n.parse().ok()).unwrap_or(7).clamp(1, 1000),
            "--copy" => options.copy = args.next().and_then(|n| n.parse().ok()).unwrap_or(5000).min(1_000_000),
            "--make" => options.make = args.next().and_then(|n| n.parse().ok()).unwrap_or(10_000).min(1 << 20),
            "--fill" => options.fill = args.next().map(PathBuf::from),
            _ => options.folders.push(arg),
        }
    }
    if let Some(folder) = &options.fill {
        return Some(fill(folder, options.make));
    }
    if options.folders.is_empty() {
        options.folders.push(
            std::env::var("SystemRoot").map_or_else(|_| r"C:\Windows\System32".into(), |r| format!(r"{r}\System32")),
        );
    }
    let report = run(&options);
    for m in &report.measures {
        say(&format!(
            "{:<44} {:>10.2} ms  (p95 {:>9.2}, best {:>9.2})  {:>9} items",
            m.name, m.median_ms, m.p95_ms, m.best_ms, m.items
        ));
    }
    match &options.out {
        Some(out) => {
            if let Err(e) = report.write(out) {
                say(&format!("Couldn't write {}: {e}", out.display()));
                return Some(1);
            }
        }
        None => say(&serde_json::to_string_pretty(&report).unwrap_or_default()),
    }
    Some(0)
}

/// Makes `count` generated files in `folder` (10,000 when no number was given): the exit code.
fn fill(folder: &Path, count: usize) -> i32 {
    let count = if count == 0 { 10_000 } else { count };
    match make_files(folder, count) {
        Ok(()) => 0,
        Err(e) => {
            say(&format!("Couldn't make the files in {}: {e}", folder.display()));
            1
        }
    }
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    unreported(
        writeln!(out, "{line}").and_then(|()| out.flush()),
        Unreported::NowhereToReport,
    );
}

/// How long each run of a measure took, in ms, and what the last one counted.
type Timed = (Vec<f64>, u64);

/// Runs `work` once to warm up, then `runs` times.
fn time(runs: usize, mut work: impl FnMut() -> u64) -> Timed {
    let mut items = work();
    let times = (0..runs)
        .map(|_| {
            let started = Instant::now();
            items = work();
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    (times, items)
}

fn run(options: &Options) -> Report {
    let mut measures = Vec::new();
    let mut add = |name: String, (times, items): Timed| measures.extend(Measure::of(name, times, items));
    for folder in &options.folders {
        listing(options.runs, Path::new(folder), &short(folder), &mut add);
    }
    index(options.runs, &mut add);
    // After the index's measures: removing the files puts thousands of changes in the journal, which the service then
    // works through.
    if options.make > 0 {
        generated(options.runs, options.make, &mut add);
    }
    if options.copy > 0 {
        copies(options.copy, &mut add);
    }
    Report::new(options.runs, measures, Vec::new())
}

/// Lists, sorts, and lists and sorts `path`, as the app opens a folder: false when it can't be listed.
fn listing(runs: usize, path: &Path, label: &str, add: &mut impl FnMut(String, Timed)) -> bool {
    let Ok(entries) = crate::fsx::read_dir(path) else {
        say(&format!("Couldn't list {}", path.display()));
        return false;
    };
    add(
        format!("list {label}: enumerate"),
        time(runs, || crate::fsx::read_dir(path).map_or(0, |e| e.len() as u64)),
    );
    add(
        format!("list {label}: sort"),
        time(runs, || {
            let mut copy = entries.clone();
            crate::fsx::sort_entries(&mut copy);
            copy.len() as u64
        }),
    );
    add(
        format!("list {label}: all"),
        time(runs, || {
            let Ok(mut entries) = crate::fsx::read_dir(path) else {
                return 0;
            };
            crate::fsx::sort_entries(&mut entries);
            entries.len() as u64
        }),
    );
    true
}

/// A folder's name for a measure: its last two parts.
fn short(folder: &str) -> String {
    let parts: Vec<&str> = folder.trim_end_matches('\\').rsplit('\\').take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("\\")
}

/// Name search (as typed and with a typo) over every fixed drive, and a folder's size, through the
/// instant search service, end to end as the app asks (the pipe included). Skipped when it isn't running.
fn index(runs: usize, add: &mut impl FnMut(String, Timed)) {
    use glint_index::client::{self, PathEvent};
    if client::status().is_err() {
        say("The instant search service isn't running: its measures are skipped.");
        return;
    }
    let roots = fixed_drives();
    let search = |query: &str, fuzzy: bool| {
        let request = glint_index::proto::SearchRequest {
            query: query.into(),
            roots: roots.clone(),
            hidden: false,
            exclude: Vec::new(),
            max_results: Some(1000),
            matching: glint_index::proto::SearchMatching { fuzzy, rank: true },
            answer: glint_index::proto::SearchAnswer::default(),
        };
        let mut count = 0;
        let _ = client::search_paths(&request, |event| {
            if let PathEvent::Hits(hits) = event {
                count += hits.len() as u64;
            }
            true
        });
        count
    };
    add(
        format!("index search kernel32.dll ({} drives)", roots.len()),
        time(runs, || search("kernel32.dll", false)),
    );
    add(
        format!("index typo search kernal32 ({} drives)", roots.len()),
        time(runs, || search("kernal32", true)),
    );
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    add(
        format!("index sizes {}", short(&windows)),
        time(runs, || {
            client::sizes_of(Path::new(&windows), false).map_or(0, |s| s.sizes.len() as u64)
        }),
    );
}

/// A folder made for a run, removed when this is dropped: on every return and panic, not when the process is killed.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        unreported(std::fs::remove_dir_all(&self.0), Unreported::Scratch);
    }
}

/// The quick filters the app runs over a listed folder, tried on the generated files: a name word, an extension,
/// a size, and two together.
const FILTERS: [&str; 4] = ["img", "ext:pdf", "size:>1kb", "ext:txt size:>100"];

/// Lists the generated folder as the named ones are, then times the window's own filter (`matcher`, as the rows
/// are built with it) over its entries.
fn generated(runs: usize, count: usize, add: &mut impl FnMut(String, Timed)) {
    use glint_model::entries::matcher;
    let scratch = Scratch(std::env::temp_dir().join(format!("glint-bench-make-{}", std::process::id())));
    let folder = scratch.0.join("flat");
    if let Err(e) = make_files(&folder, count) {
        say(&format!("Couldn't make the files to list: {e}"));
        return;
    }
    let label = format!("generated {count}");
    if !listing(runs, &folder, &label, add) {
        return;
    }
    let Ok(listed) = crate::fsx::read_dir(&folder) else {
        return;
    };
    // A listing holds its folder as text.
    let entries = file_entries(listed, &into_text(&folder));
    for query in FILTERS {
        add(
            format!("filter {label}: {query}"),
            time(runs, || {
                let test = matcher(query, None);
                let kept = entries.iter().filter(|e| test.as_ref().is_none_or(|t| t(e))).count();
                kept as u64
            }),
        );
    }
}

/// A listing as the window holds it (`FileEntry`), which its filters read.
fn file_entries(listed: Vec<crate::fsx::Entry>, dir: &str) -> Vec<glint_model::entries::FileEntry> {
    use glint_model::entries::{RawEntry, with_details};
    listed
        .into_iter()
        .map(|e| {
            let raw = RawEntry {
                name: e.name,
                dir: e.dir,
                size: e.size,
                modified: e.modified,
                attrs: e.attrs,
                ..RawEntry::default()
            };
            with_details(raw, dir)
        })
        .collect()
}

/// The name of file `i` of a generated set: the same on every PC. Every name holds `i`, so they are all different.
/// Numbers natural sort has to place (`file 1`, `file 10`, `IMG_0002`), mixed case, a few extensions, some names
/// out of ASCII; every 25th is a folder (`Folder i`, made by the caller).
fn generated_name(i: usize) -> String {
    match i % 10 {
        0 | 1 => format!("file {i}.txt"),
        2 => format!("IMG_{i:04}.jpg"),
        3 => format!("Report {i}.PDF"),
        4 => format!("readme {i}.md"),
        5 => match i / 10 % 3 {
            0 => format!("caf\u{e9} {i}.txt"),
            1 => format!("\u{65e5}\u{672c}\u{8a9e} {i}.txt"),
            _ => format!("\u{c4}rger {i}.doc"),
        },
        6 => format!("Data_{i}.csv"),
        7 => format!("Photo {i}.PNG"),
        8 => format!("Budget {i}.xlsx"),
        _ => format!("File {i}.bin"),
    }
}

/// How many bytes file `i` of a generated set holds: most are empty, a few hundred bytes, now and then 2 KB.
fn generated_size(i: usize) -> usize {
    match i {
        _ if i.is_multiple_of(53) => 2048 + i % 512,
        _ if i.is_multiple_of(5) => i * 37 % 500,
        _ if i % 5 == 1 => i * 13 % 300,
        _ => 0,
    }
}

/// What file `i` of a generated set holds: a line for a search inside files to find (`needle`), then filler, cut where
/// the file ends.
fn generated_text(i: usize) -> Vec<u8> {
    let mut text = b"needle\n".to_vec();
    text.resize(generated_size(i), b'x');
    text
}

/// Makes `count` entries in `folder`: files by `generated_name` and `generated_text`, every 25th a folder, and every
/// 50th file hidden.
///
/// # Errors
///
/// When a folder or file can't be made.
fn make_files(folder: &Path, count: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for i in 0..count {
        if i % 25 == 24 {
            std::fs::create_dir(folder.join(format!("Folder {i}")))?;
            continue;
        }
        let path = folder.join(generated_name(i));
        std::fs::write(&path, generated_text(i))?;
        if i % 50 == 7 {
            crate::actions::hide(&path);
        }
    }
    Ok(())
}

fn fixed_drives() -> Vec<String> {
    use glint_win::volumes::{DriveLetters, DriveType, drive_type};
    DriveLetters::now()
        .iter()
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| drive_type(Path::new(root)) == DriveType::Fixed)
        .collect()
}

/// Copies and moves in the temp folder, which are timed once each. Everything made is removed after.
fn copies(count: usize, add: &mut impl FnMut(String, Timed)) {
    let root = std::env::temp_dir().join(format!("glint-bench-{}", std::process::id()));
    if let Err(e) = time_copies(&root, count, add) {
        say(&format!("Couldn't time the copies: {e}"));
    }
    unreported(std::fs::remove_dir_all(&root), Unreported::Scratch);
}

/// `count` files of 4 KB in one folder and as many in folders of 20, each copied one at a time with `CopyFileEx`, by a
/// pool of threads and by Windows' engine. Then a file of 512 MB, and the files of the one folder moved.
///
/// # Errors
///
/// When the files can't be made, or Windows' engine fails.
fn time_copies(root: &Path, count: usize, add: &mut impl FnMut(String, Timed)) -> Result<(), Box<dyn Error>> {
    const BIG: usize = 512;
    let threads = std::thread::available_parallelism()
        .map_or(4, NonZero::get)
        .clamp(4, 16);
    let mut round = 0;
    let mut fresh = || {
        round += 1;
        let to = root.join(format!("to-{round}"));
        std::fs::create_dir_all(&to).map(|()| to)
    };
    for (label, each) in [("in one folder", count.max(1)), ("in folders of 20", 20)] {
        let source = fresh()?;
        let files: Vec<PathBuf> = (0..count)
            .map(|i| PathBuf::from(format!(r"folder {}\file {i:06}.bin", i / each)))
            .collect();
        make_folders(&source, &files)?;
        for file in &files {
            std::fs::write(source.join(file), [0x5A; 4096])?;
        }
        for (how, threads) in [("one at a time".into(), 1), (format!("{threads} at a time"), threads)] {
            let to = fresh()?;
            let timed = once(|| {
                make_folders(&to, &files)?;
                Ok(copy_all(&files, &source, &to, threads))
            })?;
            add(format!("copy {count} small files {label}, {how}"), timed);
        }
        let folders = crate::fsx::read_dir(&source)?;
        let sources: Vec<PathBuf> = folders.into_iter().map(|found| source.join(found.name)).collect();
        for (how, mover) in [("Glint", Mover::Glint), ("Windows' engine", Mover::Windows)] {
            let (sources, dest) = (sources.clone(), fresh()?);
            let timed = once(|| {
                transfer(0, FileOp::Copy { sources, dest }, mover)?;
                Ok(count as u64)
            })?;
            add(format!("copy {count} small files {label}, {how}"), timed);
        }
    }
    let source = fresh()?;
    let big = source.join("big.bin");
    std::fs::write(&big, vec![0x5A; BIG << 20])?;
    let to = fresh()?.join("big.bin");
    let timed = once(|| Ok(u64::from(copy_file(&big, &to))))?;
    add(format!("copy a file of {BIG} MB, CopyFileEx"), timed);
    let (sources, dest) = (vec![big], fresh()?);
    let timed = once(|| Ok(transfer(0, FileOp::Copy { sources, dest }, Mover::Windows)?.items.len() as u64))?;
    add(format!("copy a file of {BIG} MB, Windows' engine"), timed);
    for (how, mover) in [("Glint", Mover::Glint), ("Windows' engine", Mover::Windows)] {
        let (source, dest) = (fresh()?, fresh()?);
        let sources: Vec<PathBuf> = (0..count).map(|i| source.join(format!("file {i:06}.bin"))).collect();
        for file in &sources {
            std::fs::write(file, [0x5A; 4096])?;
        }
        let timed = once(|| Ok(transfer(0, FileOp::Move { sources, dest }, mover)?.items.len() as u64))?;
        add(format!("move {count} small files, {how}"), timed);
    }
    Ok(())
}

/// How long `work` takes, done once.
///
/// # Errors
///
/// Any error from `work`.
fn once(work: impl FnOnce() -> Result<u64, Box<dyn Error>>) -> Result<Timed, Box<dyn Error>> {
    let started = Instant::now();
    let items = work()?;
    Ok((vec![started.elapsed().as_secs_f64() * 1000.0], items))
}

/// Makes in `to` the folders of `files`, whose paths start there.
///
/// # Errors
///
/// When a folder can't be made.
fn make_folders(to: &Path, files: &[PathBuf]) -> std::io::Result<()> {
    let folders: BTreeSet<&Path> = files.iter().filter_map(|file| file.parent()).collect();
    folders
        .into_iter()
        .try_for_each(|folder| std::fs::create_dir_all(to.join(folder)))
}

/// Copies `files`, whose paths start in `from`, to the same places in `to` with `threads` workers: how many it copied.
fn copy_all(files: &[PathBuf], from: &Path, to: &Path, threads: usize) -> u64 {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let copied = std::sync::atomic::AtomicU64::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(file) = files.get(i) else { break };
                    if copy_file(&from.join(file), &to.join(file)) {
                        copied.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    copied.into_inner()
}

fn copy_file(from: &Path, to: &Path) -> bool {
    glint_win::files::copy(from, to).is_ok()
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;

    #[test]
    fn names_folders_by_their_last_parts() {
        assert_eq!(short(r"C:\Windows\System32"), r"Windows\System32");
        assert_eq!(short(r"D:\test\100k\"), r"test\100k");
        assert_eq!(short(r"C:\"), "C:");
    }

    #[test]
    fn times_come_to_their_percentiles() {
        let hundred = (1..=100).rev().map(f64::from).collect();
        assert_eq!(
            Measure::of("draw".into(), hundred, 100),
            Some(Measure {
                name: "draw".into(),
                median_ms: 51.0,
                p95_ms: 95.0,
                p99_ms: 99.0,
                max_ms: 100.0,
                best_ms: 1.0,
                items: 100,
            })
        );
        // Of a few, the slowest is the 95th percentile and the 99th.
        let few = Measure::of("list".into(), vec![3.0, 1.0, 2.0], 9).unwrap();
        assert_eq!((few.median_ms, few.p95_ms, few.p99_ms), (2.0, 3.0, 3.0));
        let one = Measure::of("copy".into(), vec![4.0], 1).unwrap();
        assert_eq!((one.best_ms, one.median_ms, one.max_ms), (4.0, 4.0, 4.0));
        assert_eq!(Measure::of("none".into(), Vec::new(), 0), None);
    }

    #[test]
    fn a_report_reads_as_the_bench_script_expects() {
        let measures = Measure::of("draw".into(), vec![1.5], 1).into_iter().collect();
        let memory = MemoryUse::now("start").into_iter().collect();
        let json = serde_json::to_value(Report::new(1, measures, memory)).unwrap();
        assert_eq!(json["measures"][0]["medianMs"], 1.5);
        assert_eq!(json["measures"][0]["p95Ms"], 1.5);
        assert_eq!(json["memory"][0]["after"], "start");
        assert!(json["memory"][0]["privateMb"].as_f64().unwrap() > 1.0);
        let engine = serde_json::to_value(Report::new(1, Vec::new(), Vec::new())).unwrap();
        assert_eq!(engine.get("memory"), None);
    }

    #[test]
    fn makes_the_same_files_every_time() {
        use std::collections::BTreeSet;
        let scratch = Scratch(std::env::temp_dir().join(format!("glint-bench-make-test-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&scratch.0);
        let (a, b) = (scratch.0.join("a"), scratch.0.join("b"));
        make_files(&a, 200).unwrap();
        make_files(&b, 200).unwrap();
        let names = |dir: &Path| -> BTreeSet<String> {
            std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        };
        let made = names(&a);
        assert_eq!(made.len(), 200);
        assert_eq!(made, names(&b));
        assert!(made.contains("file 10.txt") && made.contains("IMG_0002.jpg") && made.contains("Folder 24"));
        assert!(made.contains("Report 3.PDF") && made.contains("caf\u{e9} 5.txt"));
        assert_eq!(made.iter().filter(|n| !n.is_ascii()).count(), 20);
        let hidden = crate::fsx::read_dir(&a)
            .unwrap()
            .iter()
            .filter(|e| e.attrs & 0x2 != 0)
            .count();
        assert_eq!(hidden, 4);
        let bytes: u64 = crate::fsx::read_dir(&a).unwrap().iter().map(|e| e.size).sum();
        assert!(bytes > 0 && bytes < 200 * 3000);
        let entries = file_entries(crate::fsx::read_dir(&a).unwrap(), "x");
        for query in FILTERS {
            let test = glint_model::entries::matcher(query, None).unwrap();
            let kept = entries.iter().filter(|e| test(e)).count();
            assert!(kept > 0 && kept < entries.len(), "{query}: {kept}");
        }
        let root = scratch.0.clone();
        drop(scratch);
        assert!(!root.exists());
    }

    #[test]
    fn copies_with_a_pool() {
        let dir = std::env::temp_dir().join(format!("glint-bench-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        let files: Vec<PathBuf> = (0..20).map(|i| PathBuf::from(format!("{i}.txt"))).collect();
        for f in &files {
            std::fs::write(dir.join("a").join(f), "x").unwrap();
        }
        assert_eq!(copy_all(&files, &dir.join("a"), &dir.join("b"), 4), 20);
        assert_eq!(std::fs::read_dir(dir.join("b")).unwrap().count(), 20);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
