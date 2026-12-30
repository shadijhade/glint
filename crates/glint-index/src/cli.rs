//! `glint-index`: the service itself, its installer, and tools to query and measure it.

use crate::client::{self, Event};
use crate::engine::{self, Stop};
use crate::install::TurnedOnBy;
use crate::proto::{OnDisk, SearchAnswer, SearchMatching, SearchRequest, SizesOnDisk, UsageRequest};
use crate::query::{Excludes, NameMatcher};
use crate::tree::{ROOT, Rec, Search, Tree};
use crate::volume::Volume;
use crate::{Names, access, install, proto, service, snapshot, update, win};
use glint_query::Filters;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const USAGE: &str = "\
glint-index: instant file name search and folder sizes for Glint

  service                     run as the Windows service (started by Windows)
  install [--allow-sid SID] [--package FAMILY | --portable PROGRAM]
                              install and start the service (administrator), moving one under its
                              former names over; FAMILY: the Microsoft Store package it goes with;
                              PROGRAM: the portable Glint it goes with, with any others
  uninstall                   stop and remove it, with its snapshots, under either names
                              (administrator)
  grant SID PATH              give a user read access to a folder and what's in it, as File
                              Explorer's Continue button does (Glint's Get access)
  run [--volume C:]...        run in this console instead of as a service (administrator)
  status                      what the running service has indexed
  search QUERY [--in PATH]... [--max N] [--hidden] [--fuzzy] [--repeat N] [--print | --long]
  sizes PATH [--count] [--disk]
                              folder sizes from the running service; --count: with how many files
                              and folders are below it; --disk: with what they take up on the disk
  usage PATH [--depth N] [--max N] [--repeat N] [--grew DAYS] [--disk]
                              a disk-usage map from the running service, timed end to end;
                              --grew: what grew since the mark closest to DAYS ago; --disk: by
                              what the files take up on the disk
  history [QUERY] [--days N] [--max N]
                              what was renamed, moved and deleted, newest first (30 days, 100)
  bench [C:]...               read drives directly and time indexing and queries (administrator)
  verify-update FILE [SIG] [--as NAME]
                              whether FILE is this version of the service, signed with the update
                              key (SIG: FILE.sig) for NAME (glint-index.exe, or shadui-index.exe
                              for a service under the former names), as such a service checks an
                              update
  update FILE [SIG]           hand the running service a later build of itself, as the app does
                              after it updates (SIG: FILE.sig); waits for it to come back
  finish-update PID           run by the service from its new executable as it updates itself:
                              starts the service again once process PID has stopped (from
                              shadui-index.exe: moves it to the current names)
";

fn values(args: &[String], flag: &str) -> Vec<String> {
    args.windows(2).filter(|w| w[0] == flag).map(|w| w[1].clone()).collect()
}

/// The copy of Glint that `install`'s `--package` and `--portable` name.
fn turned_on_by<'a>(packages: &'a [String], programs: &'a [String]) -> TurnedOnBy<'a> {
    match (packages, programs) {
        ([family, ..], _) => TurnedOnBy::Store(family),
        ([], [program, ..]) => TurnedOnBy::Portable(program),
        ([], []) => TurnedOnBy::Installed,
    }
}

fn letters(items: impl IntoIterator<Item = String>) -> Vec<char> {
    items
        .into_iter()
        .filter_map(|v| v.chars().next())
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// The time `days` before `now` (Unix ms), or None when the arithmetic goes out of range.
fn days_before(now: i64, days: i64) -> Option<i64> {
    days.checked_mul(86_400_000).and_then(|ms| now.checked_sub(ms))
}

/// Runs the command line; returns the process exit code.
pub fn main() -> i32 {
    let raw: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(arg) = refused_argument(&raw) {
        return fail(&format!(
            "{}: not valid Unicode, which this command can't take",
            arg.display()
        ));
    }
    // After `refused_argument`, every argument is valid Unicode except the paths that `grant` and the update commands
    // take from `raw`.
    #[expect(clippy::disallowed_methods, reason = "commands and flags are matched as text")]
    let args: Vec<String> = raw.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
    let rest = args.get(1..).unwrap_or_default();
    let raw_rest = raw.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("service") => match service::dispatch() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Not started by Windows: {e}. Use `run` to try it in a console.");
                1
            }
        },
        Some("install") => match install::install(
            &values(rest, "--allow-sid"),
            turned_on_by(&values(rest, "--package"), &values(rest, "--portable")),
        ) {
            Ok(()) => {
                println!("Installed and started {}.", Names::CURRENT.service);
                0
            }
            Err(failure) => {
                eprintln!("{failure}");
                failure.exit_code()
            }
        },
        Some("uninstall") => match install::uninstall() {
            Ok(()) => {
                println!("Removed {}.", Names::CURRENT.service);
                0
            }
            Err(failure) => {
                eprintln!("{failure}");
                failure.exit_code()
            }
        },
        Some("grant") if rest.len() == 2 => match access::grant(Path::new(&raw_rest[1]), &rest[0]) {
            Ok(()) => 0,
            Err(failure) => {
                eprintln!("{failure}");
                failure.exit_code()
            }
        },
        Some("run") => run(rest),
        Some("status") => match client::status() {
            Ok(status) => {
                println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default());
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        Some("search") if rest.first().is_some_and(|q| !q.starts_with("--")) => search(rest),
        Some("sizes") if !rest.is_empty() => sizes(rest),
        Some("usage") if rest.first().is_some_and(|p| !p.starts_with("--")) => usage(rest),
        Some("history") => history(rest),
        Some("bench") => bench(rest),
        Some("verify-update") if !rest.is_empty() => verify_update(raw_rest),
        Some("update") if !rest.is_empty() => send_update(raw_rest),
        Some("finish-update") if rest.len() == 1 => match rest[0].parse() {
            Ok(pid) => update::finish(pid),
            Err(_) => 1,
        },
        _ => {
            eprint!("{USAGE}");
            1
        }
    }
}

/// The first argument that isn't valid Unicode, when the command takes its arguments as text. `grant` and the
/// update commands don't: they open their paths as given, so a name that isn't valid Unicode stays whole.
fn refused_argument(raw: &[OsString]) -> Option<&OsStr> {
    let keeps_paths = matches!(
        raw.first().and_then(|command| command.to_str()),
        Some("grant" | "verify-update" | "update")
    );
    if keeps_paths {
        return None;
    }
    raw.iter().find(|arg| arg.to_str().is_none()).map(OsString::as_os_str)
}

/// A file `read_signed` couldn't read, the update or its signature.
#[derive(Debug, thiserror::Error)]
#[error("{}: {source}", .path.display())]
struct Unreadable {
    path: PathBuf,
    source: std::io::Error,
}

/// Reads FILE and its signature for the arguments `FILE [SIG]`. Without SIG, the signature is FILE's path with
/// `.sig` added.
///
/// # Errors
///
/// When either can't be read, naming the one that can't.
fn read_signed(args: &[OsString]) -> Result<(Vec<u8>, String), Unreadable> {
    let file = Path::new(&args[0]);
    let signature_path = args.get(1).map_or_else(
        || {
            let mut path = args[0].clone();
            path.push(".sig");
            PathBuf::from(path)
        },
        PathBuf::from,
    );
    let exe = std::fs::read(file).map_err(|source| Unreadable {
        path: file.to_owned(),
        source,
    })?;
    let signature = std::fs::read_to_string(&signature_path).map_err(|source| Unreadable {
        path: signature_path.clone(),
        source,
    })?;
    Ok((exe, signature))
}

/// The arguments without `--as NAME`, and NAME (by default the service's current executable name).
fn signed_as(args: &[OsString]) -> (Vec<OsString>, Option<OsString>) {
    let (mut rest, mut name) = (Vec::new(), Some(OsString::from(Names::CURRENT.exe)));
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--as" {
            name = args.next().cloned();
        } else {
            rest.push(arg.clone());
        }
    }
    (rest, name)
}

/// For a release (scripts/sign-service.mjs): FILE must be this very version of the service, signed with
/// the update key this build trusts for NAME (`--as`, by default its current name), as a service under that name
/// checks it before taking it.
fn verify_update(args: &[OsString]) -> i32 {
    let (args, name) = signed_as(args);
    let Some(names) = Names::ALL
        .into_iter()
        .find(|names| name.as_deref() == Some(OsStr::new(names.exe)))
    else {
        return fail(&format!("--as takes {} or {}", Names::CURRENT.exe, Names::FORMER.exe));
    };
    if args.is_empty() {
        return fail("verify-update takes the file to check");
    }
    let (exe, signature) = match read_signed(&args) {
        Ok(read) => read,
        Err(unreadable) => return fail(&unreadable.to_string()),
    };
    let Some(key) = update::update_key() else {
        return fail("This build has no update key (update-pubkey.txt)");
    };
    match update::check(&exe, &signature, &key) {
        Ok(signed) if signed.file == names.exe && signed.version.as_deref() == Some(crate::VERSION) => {
            let taker = if *names == Names::CURRENT {
                "an older installed service takes it as its update"
            } else {
                "a service under the former names takes it as its update, and moves to the current ones"
            };
            println!(
                "{} {} is signed with the update key: {taker}.",
                signed.file,
                crate::VERSION
            );
            0
        }
        Ok(signed) => fail(&format!(
            "It's signed for \"{}\", version {}, not {} {}",
            signed.file,
            signed.version.as_deref().unwrap_or("(none)"),
            names.exe,
            crate::VERSION
        )),
        Err(e) => fail(&format!("Not signed with the update key: {e}")),
    }
}

/// Hands the running service FILE and its signature, as the app does once it has updated, and waits for
/// the service to come back as the version the signature names.
fn send_update(args: &[OsString]) -> i32 {
    let (exe, signature) = match read_signed(args) {
        Ok(read) => read,
        Err(unreadable) => return fail(&unreadable.to_string()),
    };
    let started = Instant::now();
    match client::update(&exe, &signature) {
        Ok(Some(version)) => {
            eprintln!(
                "The service took it ({:.0} ms); waiting for it to come back as {version}…",
                ms(started)
            );
            match client::wait_for_version(&version, std::time::Duration::from_secs(120)) {
                Ok(status) => {
                    println!(
                        "Updated: the service runs {} ({:.1} s after it was handed the update).",
                        status.version,
                        started.elapsed().as_secs_f64()
                    );
                    0
                }
                Err(e) => fail(&e.to_string()),
            }
        }
        Ok(None) => fail("This service is from before it could update itself: install the new one (administrator)."),
        Err(e) => fail(&e.to_string()),
    }
}

fn fail(message: &str) -> i32 {
    eprintln!("{message}");
    1
}

/// Runs the service in a console for trying it out and debugging. Ctrl+C stops it and saves snapshots.
fn run(args: &[String]) -> i32 {
    if !win::is_elevated() {
        eprintln!("Reading drives directly needs an administrator terminal.");
        return 1;
    }
    let mut allowed = values(args, "--allow-sid");
    if let Ok(me) = win::current_user_sid() {
        allowed.push(me);
    }
    let only = Some(letters(values(args, "--volume"))).filter(|v| !v.is_empty());
    let stop = Arc::new(Stop::default());
    let stopping = stop.clone();
    if let Err(e) = win::on_console_control(move || stopping.set()) {
        eprintln!("Ctrl+C would end the service without saving its snapshots: {e}");
    }
    match service::run(&stop, &service::Allowed::users(allowed), only, true, None, || {
        eprintln!("Listening on {}; Ctrl+C stops.", Names::CURRENT.pipes[0]);
    }) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn median_p95(mut times: Vec<f64>) -> (f64, f64) {
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], times[(times.len() * 95).div_ceil(100) - 1])
}

/// A search through the running service, timed end to end from connecting to receiving every result.
fn search(args: &[String]) -> i32 {
    let mut roots = values(args, "--in");
    if roots.is_empty() {
        roots = crate::volume::fixed_indexed_drives()
            .iter()
            .map(|l| format!(r"{l}:\"))
            .collect();
    }
    let request = SearchRequest {
        query: args[0].clone(),
        roots,
        hidden: args.iter().any(|a| a == "--hidden"),
        exclude: vec!["node_modules".into(), ".git".into()],
        max_results: Some(
            values(args, "--max")
                .first()
                .and_then(|m| m.parse().ok())
                .unwrap_or(50_000),
        ),
        matching: SearchMatching {
            fuzzy: args.iter().any(|a| a == "--fuzzy"),
            rank: args.iter().any(|a| a == "--rank"),
        },
        answer: SearchAnswer {
            marks: args.iter().any(|a| a == "--marks"),
            count_only: args.iter().any(|a| a == "--count"),
        },
    };
    let repeat: usize = values(args, "--repeat")
        .first()
        .and_then(|r| r.parse().ok())
        .unwrap_or(1)
        .max(1);
    let print = args.iter().any(|a| a == "--print");
    let long = args.iter().any(|a| a == "--long");
    let mut times = Vec::new();
    let mut summary = String::new();
    for round in 0..repeat {
        let started = Instant::now();
        let (mut first, mut received) = (None, 0usize);
        let result = client::search(&request, |event| {
            match event {
                Event::Plan { skipped, .. } if !skipped.is_empty() && round == 0 => {
                    eprintln!("Not indexed: {}", skipped.join(", "));
                }
                Event::Hits(hits) => {
                    first.get_or_insert_with(|| ms(started));
                    received += hits.len();
                    if (print || long) && round == 0 {
                        for hit in &hits {
                            if long {
                                println!(
                                    "{:>15} {:08x} {:>14} {}{}",
                                    hit.size,
                                    hit.attrs,
                                    hit.modified,
                                    hit.path,
                                    if hit.dir { "\\" } else { "" }
                                );
                            } else {
                                println!("{}", hit.path);
                            }
                        }
                    }
                }
                Event::Done {
                    count,
                    limited,
                    elapsed,
                    fuzzy,
                } => {
                    summary = format!(
                        "{count} found{}{} · {elapsed:.1} ms in the service",
                        if fuzzy { " (close matches)" } else { "" },
                        if limited { " (limit reached)" } else { "" }
                    );
                }
                Event::Plan { .. } => {}
            }
            true
        });
        if let Err(e) = result {
            eprintln!("{e}");
            return 1;
        }
        times.push(ms(started));
        if round == 0 {
            eprintln!(
                "{summary} · {received} received · first results after {:.1} ms",
                first.unwrap_or(0.0)
            );
        }
    }
    let (median, p95) = median_p95(times);
    eprintln!("end to end: median {median:.1} ms, p95 {p95:.1} ms over {repeat} run(s)");
    0
}

/// What `ask` answers once the service isn't still reading what the files of a drive take up, which it starts to at the
/// first question.
///
/// # Errors
///
/// As `ask`.
fn once_read<T>(ask: impl Fn() -> Result<T, client::Error>, reading: impl Fn(&T) -> bool) -> Result<T, client::Error> {
    let started = Instant::now();
    let mut waited = false;
    loop {
        let answer = ask()?;
        if !reading(&answer) {
            if waited {
                eprintln!("the service read what the files take up in {:.0} ms", ms(started));
            }
            return Ok(answer);
        }
        waited = true;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Folder sizes from the running service, the biggest first.
fn sizes(args: &[String]) -> i32 {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let answer = if has("--disk") {
        once_read(
            || client::sizes_and_disk_of(Path::new(&args[0])),
            |sizes| sizes.on_disk == Some(SizesOnDisk::Reading),
        )
    } else if has("--count") {
        client::sizes_counted(&args[0])
    } else {
        client::sizes(&args[0])
    };
    let sizes = match answer {
        Ok(sizes) => sizes,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    println!(
        "{} bytes in {} ({:.2} ms in the service)",
        sizes.total, sizes.path, sizes.elapsed
    );
    if let (Some(files), Some(folders)) = (sizes.files, sizes.folders) {
        println!("{files} files and {folders} folders below it");
    }
    let mut taken = Vec::new();
    match sizes.on_disk {
        Some(SizesOnDisk::Known { total, sizes }) => {
            println!("{total} bytes on the disk");
            taken = sizes;
        }
        _ if has("--disk") => println!("this service doesn't say what files take up on the disk"),
        _ => {}
    }
    let mut folders: Vec<(u64, String, Option<u64>)> = sizes
        .sizes
        .into_iter()
        .enumerate()
        .map(|(i, (name, size))| (size, name, taken.get(i).copied()))
        .collect();
    folders.sort_by_key(|folder| std::cmp::Reverse(folder.0));
    for (size, name, taken) in folders.iter().take(20) {
        match taken {
            Some(taken) => println!("{size:>16}  {taken:>16}  {name}"),
            None => println!("{size:>16}  {name}"),
        }
    }
    0
}

/// A disk-usage map through the running service, timed end to end. Prints the biggest items at the top.
fn usage(args: &[String]) -> i32 {
    let number = |flag: &str, default: u32| {
        values(args, flag)
            .first()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let since = if let Some(days) = values(args, "--grew").first().and_then(|d| d.parse::<i64>().ok()) {
        let Some(since) = days_before(engine::now_ms(), days) else {
            eprintln!("--grew {days} is out of range");
            return 1;
        };
        Some(since)
    } else {
        None
    };
    let request = UsageRequest {
        path: args[0].clone(),
        depth: number("--depth", 4),
        max_items: number("--max", 20_000),
        since,
        on_disk: args.iter().any(|a| a == "--disk"),
    };
    let repeat = number("--repeat", 1).max(1);
    let mut times = Vec::new();
    for round in 0..repeat {
        let started = Instant::now();
        let map = once_read(
            || client::usage(&request),
            |map| map.summary.on_disk == Some(OnDisk::Reading),
        );
        let map = match map {
            Ok(map) => map,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        };
        times.push(ms(started));
        if round == 0 {
            let summary = &map.summary;
            let more = if summary.limited { ", the biggest" } else { "" };
            println!(
                "{} bytes in {}: {} items{more}, {} levels down ({:.2} ms in the service)",
                summary.total, summary.path, summary.items, request.depth, summary.elapsed
            );
            if let Some(growth) = summary.growth {
                let days = |at: i64| crate::num::nearest_f64(engine::now_ms() - at) / 86_400_000.0;
                println!(
                    "    compared with {:.1} days ago (marks go back {:.1} days); the drive: {} then, {} now",
                    days(growth.since),
                    days(growth.oldest),
                    growth.drive_then,
                    growth.drive_now
                );
            } else if since.is_some() {
                println!("    this service keeps no marks of what grew");
            }
            let previous = map.previous.as_deref();
            for (i, node) in map.nodes.iter().enumerate().filter(|(_, n)| n.parent == 0).take(20) {
                let grew = match previous.map(|p| p[i]) {
                    Some(proto::NEW) => "  new".to_string(),
                    Some(proto::WRITTEN) => "  written".to_string(),
                    Some(then) => format!("  {:+}", i128::from(node.size) - i128::from(then)),
                    None => String::new(),
                };
                println!(
                    "{:>16}  {}{}{grew}",
                    node.size,
                    node.name,
                    if node.dir { "\\" } else { "" }
                );
            }
        }
    }
    let (median, p95) = median_p95(times);
    eprintln!("end to end: median {median:.1} ms, p95 {p95:.1} ms over {repeat} run(s)");
    0
}

/// Renames, moves and deletions from the running service, newest first.
fn history(args: &[String]) -> i32 {
    let query = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or_default();
    let days: i64 = values(args, "--days")
        .first()
        .and_then(|d| d.parse().ok())
        .unwrap_or(30);
    let Some(since) = days_before(engine::now_ms(), days) else {
        eprintln!("--days {days} is out of range");
        return 1;
    };
    let max = values(args, "--max")
        .first()
        .and_then(|m| m.parse().ok())
        .unwrap_or(100);
    let request = proto::HistoryRequest { query, since, max };
    let answer = match client::history(&request) {
        Ok(answer) => answer,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let now = engine::now_ms();
    for e in &answer.events {
        let mut line = if e.burst {
            format!("{} more items in {}", e.items, e.path)
        } else {
            e.path.clone()
        };
        if let Some(to) = &e.to {
            let _ = write!(line, " → {to}");
        }
        if let Some(was) = &e.was {
            let _ = write!(line, " (was {was})");
        }
        if e.dir && e.items > 0 && !e.burst {
            let _ = write!(line, " (and {} items in it)", e.items);
        }
        if e.now.as_ref().is_some_and(|at| Some(at) != e.to.as_ref()) {
            let _ = write!(line, ", now {}", e.now.as_deref().unwrap_or_default());
        }
        let kind = format!("{:?}", e.kind).to_lowercase();
        println!(
            "{:>7.1} h ago  {kind:<9} {line}",
            crate::num::nearest_f64(now - e.time) / 3_600_000.0
        );
    }
    let since = if answer.oldest > 0 {
        format!(
            "; kept from {:.1} days ago",
            crate::num::nearest_f64(now - answer.oldest) / 86_400_000.0
        )
    } else {
        String::new()
    };
    eprintln!(
        "{} events{}{since} ({:.1} ms in the service)",
        answer.events.len(),
        if answer.limited { ", the newest of more" } else { "" },
        answer.elapsed
    );
    0
}

/// Indexes drives in this process and times everything the service does with them.
fn bench(args: &[String]) -> i32 {
    if !win::is_elevated() {
        eprintln!("Reading drives directly needs an administrator terminal.");
        return 1;
    }
    let mut drives = letters(args.iter().filter(|a| !a.starts_with("--")).cloned());
    if drives.is_empty() {
        drives.push('C');
    }
    let excludes = Excludes::new(&["node_modules".into(), ".git".into()]);
    for letter in drives {
        bench_drive(letter, &excludes);
    }
    0
}

/// Times indexing one drive, saving and loading its snapshot, its folder sizes and the queries.
fn bench_drive(letter: char, excludes: &Excludes) {
    let volume = match Volume::open(letter) {
        Ok(volume) => volume,
        Err(e) => {
            eprintln!("{letter}: {e}");
            return;
        }
    };
    let started = Instant::now();
    let mut tree = match volume.scan(&|_, _| true) {
        Ok(tree) => tree,
        Err(e) => {
            eprintln!("{letter}: {e}");
            return;
        }
    };
    let scan = ms(started);
    let stats = tree.stats();
    println!(
        "{letter}: read the MFT ({} records) in {scan:.0} ms",
        tree.record_count()
    );
    println!(
        "    {} files, {} folders, {} names, {} MB in memory",
        stats.files,
        stats.folders,
        stats.names,
        stats.memory >> 20
    );

    bench_snapshot(letter, &volume, &tree);
    bench_folder_sizes(letter, &mut tree);
    bench_queries(letter, &tree, excludes);
}

/// Times saving the snapshot of a scanned drive and loading it back.
fn bench_snapshot(letter: char, volume: &Volume, tree: &Tree) {
    let path = std::env::temp_dir().join(format!("glint-index-bench-{letter}.idx"));
    let started = Instant::now();
    let meta = snapshot::Meta {
        volume_serial: volume.serial,
        ..Default::default()
    };
    if let Err(e) = snapshot::save(&path, tree, &meta) {
        eprintln!("    snapshot: {e}");
        return;
    }
    let saved = ms(started);
    let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
    let started = Instant::now();
    let loaded = snapshot::load(&path).is_ok();
    println!(
        "    snapshot: {} MB, saved in {saved:.0} ms, loaded in {:.0} ms{}",
        bytes >> 20,
        ms(started),
        if loaded { "" } else { " (FAILED)" }
    );
    if let Err(e) = std::fs::remove_file(&path) {
        eprintln!("    couldn't remove {}: {e}", path.display());
    }
}

/// Times recounting the folder totals and building the disk-usage map at several depths.
fn bench_folder_sizes(letter: char, tree: &mut Tree) {
    let started = Instant::now();
    tree.recompute_totals();
    println!("    recounting every folder total: {:.0} ms", ms(started));
    let started = Instant::now();
    let (total, children) = (tree.rec(ROOT).map_or(0, Rec::size), tree.child_dirs(ROOT));
    println!(
        "    folder sizes of {letter}:\\ ({} folders, {} GB): {:.3} ms",
        children.len(),
        total >> 30,
        ms(started)
    );
    for depth in [2, 4, 6] {
        let mut times = Vec::new();
        let mut items = 0;
        for _ in 0..11 {
            let started = Instant::now();
            items = tree.usage(ROOT, depth, 20_000).0.len();
            times.push(ms(started));
        }
        let (median, p95) = median_p95(times);
        println!(
            "    disk-usage map of {letter}:\\, {depth} levels ({items} items): median {median:.1} ms, p95 {p95:.1} ms"
        );
    }
}

/// Times a fixed set of name searches over a scanned drive, with the app's defaults.
fn bench_queries(letter: char, tree: &Tree, excludes: &Excludes) {
    const MAX: usize = 50_000;
    println!("    query (app defaults: no hidden, skip node_modules/.git, max 50k)   matches   median    p95");
    let queries = [
        "kernel32.dll",
        "report",
        ".pdf",
        "*.dll",
        "budget 2026",
        "zzqxjv",
        "résumé",
        "e",
    ];
    for query in queries {
        let Some(matcher) = NameMatcher::new(query) else {
            eprintln!("    {query}: not a valid query");
            continue;
        };
        let search = Search {
            matcher: &matcher,
            filters: &Filters::default(),
            now: 0,
            scopes: &[ROOT],
            hidden: false,
            excludes,
        };
        let mut times = Vec::new();
        let mut found = 0;
        for round in 0..24 {
            let started = Instant::now();
            let (hits, count) = engine::collect_hits(tree, letter, &search, MAX);
            std::hint::black_box(hits);
            if round >= 3 {
                times.push(ms(started));
            }
            // A scan ends once it has more than it may send, so any number above that says only "more".
            found = count.min(MAX);
        }
        let (median, p95) = median_p95(times);
        println!("    {query:<66} {found:>9} {median:>7.1}ms {p95:>6.1}ms");
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn verify_update_checks_the_current_name_unless_told_another() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            signed_as(&args(&["a.exe", "a.sig"])),
            (args(&["a.exe", "a.sig"]), Some(OsString::from(Names::CURRENT.exe)))
        );
        assert_eq!(
            signed_as(&args(&["a.exe", "--as", "shadui-index.exe", "a.sig"])),
            (args(&["a.exe", "a.sig"]), Some(OsString::from("shadui-index.exe")))
        );
        // `--as` with nothing after it names nothing, which verify-update refuses.
        assert_eq!(signed_as(&args(&["a.exe", "--as"])), (args(&["a.exe"]), None));
        assert_eq!(verify_update(&args(&["a.exe", "--as", "other.exe"])), 1);
    }

    #[test]
    fn days_before_now_does_not_overflow() {
        let now = 1_700_000_000_000;
        assert_eq!(days_before(now, 30), Some(now - 30 * 86_400_000));
        assert_eq!(days_before(now, 0), Some(now));
        assert_eq!(days_before(now, i64::MAX), None);
        assert_eq!(days_before(now, i64::MIN), None);
    }

    #[test]
    fn only_grant_and_the_update_commands_take_arguments_that_arent_valid_unicode() {
        // "C:\\\u{D800}", with an unpaired surrogate.
        let path = OsString::from_wide(&[0x43, 0x3A, 0x5C, 0xD800]);
        let line = |args: &[&str]| -> Vec<OsString> {
            args.iter()
                .map(|arg| {
                    if *arg == "PATH" {
                        path.clone()
                    } else {
                        OsString::from(arg)
                    }
                })
                .collect()
        };
        for refused in [
            &["sizes", "PATH"][..],
            &["search", "x", "--in", "PATH"],
            &["usage", "PATH"],
        ] {
            assert_eq!(refused_argument(&line(refused)), Some(path.as_os_str()), "{refused:?}");
        }
        for taken in [
            &["grant", "S-1-5-18", "PATH"][..],
            &["update", "PATH"],
            &["verify-update", "PATH"],
            &["sizes", "C:\\"],
        ] {
            assert_eq!(refused_argument(&line(taken)), None, "{taken:?}");
        }
    }

    #[test]
    fn the_update_commands_read_files_whose_names_are_not_valid_unicode() {
        let dir = std::env::temp_dir().join(format!("glint-index-cli-{}", std::process::id()));
        crate::remove_test_files(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // "a\u{D800}.exe", with an unpaired surrogate.
        let file = dir.join(OsString::from_wide(&[0x61, 0xD800, 0x2E, 0x65, 0x78, 0x65]));
        let mut signature = file.clone().into_os_string();
        signature.push(".sig");
        std::fs::write(&file, b"MZ").unwrap();
        std::fs::write(&signature, "signed").unwrap();
        let read = (b"MZ".to_vec(), "signed".to_string());
        assert_eq!(read_signed(&[file.clone().into_os_string()]).unwrap(), read);
        assert_eq!(read_signed(&[file.into_os_string(), signature]).unwrap(), read);
        // A file that isn't there is named as before, with U+FFFD for the surrogate.
        let missing = dir.join(OsString::from_wide(&[0x62, 0xD800]));
        let message = read_signed(&[missing.clone().into_os_string()])
            .unwrap_err()
            .to_string();
        assert!(
            message.starts_with(&format!("{}: ", missing.to_string_lossy())),
            "{message}"
        );
        crate::remove_test_files(&dir);
    }
}
