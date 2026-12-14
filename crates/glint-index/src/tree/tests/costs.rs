use super::*;

/// 1.8 million files in 22,200 folders three deep, named from common words.
fn common_words_tree() -> Tree {
    const WORDS: &[&str] = &[
        "report", "invoice", "budget", "photo", "download", "setup", "backup", "notes", "draft", "final", "project",
        "meeting", "summary", "scan", "image", "video", "music", "readme", "config", "data", "cache", "temp", "log",
        "build",
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        num::usize_from_u64(seed % n)
    };
    let mut builder = Builder::new(1_900_000);
    builder.record(ROOT, 5, true, 0, 0);
    let mut n = 20u32;
    let mut leaves = Vec::new();
    for top in 0..200 {
        let t = n;
        n += 1;
        builder.record(t, 1, true, 0x10, 0);
        builder.name(t, make_ref(ROOT, 5), &format!("{} {top}", WORDS[next(24)]).into());
        for mid in 0..10 {
            let m = n;
            n += 1;
            builder.record(m, 1, true, 0x10, 0);
            builder.name(m, make_ref(t, 1), &format!("{}{mid}", WORDS[next(24)]).into());
            for low in 0..10 {
                let l = n;
                n += 1;
                builder.record(l, 1, true, 0x10, 0);
                builder.name(l, make_ref(m, 1), &format!("{} {low}", WORDS[next(24)]).into());
                leaves.push(l);
            }
        }
    }
    for leaf in leaves {
        for _ in 0..90 {
            let f = n;
            n += 1;
            builder.record(f, 1, false, 0x20, 0);
            let name = format!(
                "{}_{} {}.{}",
                WORDS[next(24)],
                WORDS[next(24)],
                next(10_000),
                ["txt", "pdf", "jpg", "dll"][next(4)]
            );
            builder.name(f, make_ref(leaf, 1), &name.into());
        }
    }
    builder.finish()
}

/// The forty name exclusions of a Quick Search.
fn forty_exclusions() -> Vec<String> {
    [
        "node_modules",
        ".git",
        ".svn",
        ".hg",
        "target",
        "obj",
        "bin",
        ".vs",
        ".idea",
        ".vscode",
        "__pycache__",
        "*.pyc",
        ".cache",
        ".gradle",
        ".m2",
        ".nuget",
        "packages",
        "vendor",
        "dist",
        "out",
        "*.tmp",
        "~$*",
        "*.bak",
        "*.swp",
        "*.log",
        "Thumbs.db",
        "desktop.ini",
        "$RECYCLE.BIN",
        "System Volume Information",
        "Windows",
        "WinSxS",
        "Program Files",
        "ProgramData",
        "AppData",
        "Temp",
        "*.etl",
        "*.dmp",
        "pagefile.sys",
        "hiberfil.sys",
        "*.cab",
    ]
    .map(String::from)
    .into()
}

/// 1.8 million files in 22,200 folders three deep, searched for common words with forty name exclusions, as
/// Quick Search asks: what each match's walk up to the scope, checking every folder on the way, costs. Run
/// with --ignored --nocapture, in release.
#[test]
#[ignore = "a timing measurement, not a check"]
fn common_words_under_many_exclusions_cost_little() {
    let tree = common_words_tree();
    let globs = forty_exclusions();
    let excludes = Excludes::new(&globs);
    for query in ["report", "photo 12", "notes.txt", "zzzz"] {
        let matcher = NameMatcher::from_terms(glint_query::terms(query));
        let search = Search {
            matcher: &matcher,
            filters: &Filters::default(),
            now: 0,
            scopes: &[ROOT],
            hidden: false,
            excludes: &excludes,
        };
        let mut best = f64::MAX;
        let mut found = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            found = tree.search(&search).len();
            best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        println!("{query:>10}: {found} found in {best:.1} ms (best of 5)");
    }
}

/// 2.2 million files in 24,200 folders three deep: what counting what is below a folder costs (a hover
/// asks it), against the search for its files that a hover made before. Run with --ignored --nocapture,
/// in release.
#[test]
#[ignore = "a timing measurement, not a check"]
fn counting_below_a_folder_costs_little() {
    let mut builder = Builder::new(2_300_000);
    builder.record(ROOT, 5, true, 0, 0);
    let mut n = 20u32;
    let mut tops = Vec::new();
    for top in 0..220 {
        let t = n;
        n += 1;
        tops.push(t);
        builder.record(t, 1, true, 0x10, 0);
        builder.name(t, make_ref(ROOT, 5), &format!("top {top}").into());
        for mid in 0..10 {
            let m = n;
            n += 1;
            builder.record(m, 1, true, 0x10, 0);
            builder.name(m, make_ref(t, 1), &format!("mid {mid}").into());
            for file in 0..1000 {
                builder.record(n, 1, false, 0x20, 0);
                builder.name(n, make_ref(m, 1), &format!("file {file}.txt").into());
                n += 1;
            }
        }
    }
    let tree = builder.finish();
    let glint_query::Query { names, filters } = glint_query::parse("file:").unwrap();
    let matcher = NameMatcher::from_terms(names);
    let best = |f: &dyn Fn() -> u64| {
        let mut ms = f64::MAX;
        let mut answer = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            answer = f();
            ms = ms.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        (answer, ms)
    };
    for (what, dir) in [("a folder of 10,000 files", tops[7]), ("the drive", ROOT)] {
        let (counted, count_ms) = best(&|| tree.count_below(dir).0);
        let search = Search {
            matcher: &matcher,
            filters: &filters,
            now: 0,
            scopes: &[dir],
            hidden: true,
            excludes: &Excludes::default(),
        };
        let (found, search_ms) = best(&|| tree.search(&search).len() as u64);
        assert_eq!(counted, found);
        println!("{what}: {counted} files counted in {count_ms:.1} ms; the search for them took {search_ms:.1} ms");
    }
}

/// A drive's worth of names (3 million, made of real-looking words), searched as typed and then
/// for close matches: what a search with a typo costs the service. Run with --ignored --nocapture,
/// in release.
#[test]
#[ignore = "a timing measurement, not a check"]
fn close_matches_cost_little_more() {
    const WORDS: &[&str] = &[
        "report", "invoice", "budget", "photo", "download", "setup", "backup", "notes", "draft", "final", "project",
        "meeting", "summary", "scan", "image", "video", "music", "readme", "config", "data", "cache", "temp", "log",
        "build",
    ];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let count = 3_000_000u32;
    let mut builder = Builder::new(count as usize + 32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for n in 21..count {
        builder.record(n, 1, false, 0x20, 0);
        let name = format!(
            "{}_{} {}.{}",
            WORDS[num::usize_from_u64(next(24))],
            WORDS[num::usize_from_u64(next(24))],
            next(10_000),
            ["txt", "pdf", "jpg", "dll"][num::usize_from_u64(next(4))]
        );
        builder.name(n, make_ref(20, 1), &name.into());
    }
    let tree = builder.finish();
    let time = |matcher: &NameMatcher| {
        let started = std::time::Instant::now();
        let found = tree
            .search(&Search {
                matcher,
                filters: &Filters::default(),
                now: 0,
                scopes: &[ROOT],
                hidden: false,
                excludes: &Excludes::default(),
            })
            .len();
        (found, started.elapsed().as_secs_f64() * 1000.0)
    };
    for query in ["reprot", "invoise", "downlaod", "summray meeting", "zzzzzz"] {
        let terms = glint_query::terms(query);
        let (exact, exact_ms) = time(&NameMatcher::from_terms(terms.clone()));
        let (close, close_ms) = time(&NameMatcher::near(terms).unwrap());
        println!("{query:>16}: as typed {exact} in {exact_ms:.0} ms, close {close} in {close_ms:.0} ms");
    }
}

/// Real names (NAMES: a file of one name a line, such as fd's `--format {/}` over C:\), searched as
/// typed and for close matches, timed (best of 5); and every name's answer checked against the
/// matcher without its character bits. Run with --ignored --nocapture, in release.
#[test]
#[ignore = "a timing measurement that reads the file named by NAMES"]
fn real_names_close_matches() {
    let Ok(file) = std::env::var("NAMES") else { return };
    let text = std::fs::read_to_string(file).unwrap();
    let names: Vec<&str> = text.lines().filter(|l| !l.is_empty() && l.len() < 250).collect();
    let mut builder = Builder::new(names.len() + 32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for (i, name) in names.iter().enumerate() {
        let n = 21 + u32::try_from(i).unwrap();
        builder.record(n, 1, false, 0x20, 0);
        builder.name(n, make_ref(20, 1), &Wtf8Buf::from(*name));
    }
    let tree = builder.finish();
    println!("{} names", names.len());
    let best = |matcher: &NameMatcher| {
        let mut ms = f64::MAX;
        let mut found = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            found = tree
                .search(&Search {
                    matcher,
                    filters: &Filters::default(),
                    now: 0,
                    scopes: &[ROOT],
                    hidden: true,
                    excludes: &Excludes::default(),
                })
                .len();
            ms = ms.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        (found, ms)
    };
    for query in [
        "reprot",
        "downlaod",
        "kernal32",
        "invoise",
        "documnets",
        "screenshto",
        "photgraphs",
        "summray meeting",
        "zzzzzz",
    ] {
        let terms = glint_query::terms(query);
        let (exact, exact_ms) = best(&NameMatcher::from_terms(terms.clone()));
        let near = NameMatcher::near(terms).unwrap();
        let (close, close_ms) = best(&near);
        // The same answer for every name, with and without the bits.
        let (mut kept, mut differ, mut past) = (0usize, 0usize, 0usize);
        for name in &names {
            let folded = fold(name);
            let folded = (!name.is_ascii()).then_some(folded.as_bytes());
            let (with, without) = (
                near.distance(name.as_bytes(), folded),
                near.distance_unfiltered(name.as_bytes(), folded),
            );
            kept += usize::from(with.is_some());
            differ += usize::from(with != without);
            past += usize::from(near.passes_checks(name.as_bytes(), folded));
        }
        println!(
            "{query:>16}: as typed {exact} in {exact_ms:.1} ms, close {close} in {close_ms:.1} ms ({kept} kept, {differ} differ, {past} past the checks)"
        );
        assert_eq!(differ, 0);
    }
}

/// A set environment variable that isn't empty.
#[cfg(windows)]
fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// Applies the `QOS` and `MASK` conditions of `plain_search_conditions` to this process.
#[cfg(windows)]
fn apply_process_conditions() {
    if let Some(qos) = env_var("QOS") {
        crate::win::set_process_eco(qos == "eco").unwrap();
    }
    if let Some(mask) = env_var("MASK") {
        crate::win::set_process_affinity(usize::from_str_radix(mask.trim_start_matches("0x"), 16).unwrap()).unwrap();
    }
}

/// Appends a report to the file `path`.
#[cfg(windows)]
fn append_report(path: &str, report: &str) {
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap()
        .write_all(report.as_bytes())
        .unwrap();
}

/// Real names (NAMES, as for `real_names_close_matches`) searched as typed under the conditions the
/// service may run in: QOS=high|eco tags the process (`SetProcessInformation`'s power throttling),
/// `THREAD_QOS=high` tags the pool's threads as the service does (`win::high_qos`), MASK=<hex> keeps
/// the process to some processors, THREADS sizes the pool, `GAP_MS` idles before each search, OUT
/// appends the numbers to a file (for a run with no console, such as one started as a service).
/// Prints each query's times and the processor time a search took. Run with --ignored --nocapture,
/// in release.
#[test]
#[ignore = "a timing measurement, not a check"]
#[cfg(windows)]
fn plain_search_conditions() {
    use std::fmt::Write as _;
    let Ok(file) = std::env::var("NAMES") else { return };
    apply_process_conditions();
    let text = std::fs::read_to_string(file).unwrap();
    let names: Vec<&str> = text.lines().filter(|l| !l.is_empty() && l.len() < 250).collect();
    let mut builder = Builder::new(names.len() + 32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for (i, name) in names.iter().enumerate() {
        let n = 21 + u32::try_from(i).unwrap();
        builder.record(n, 1, false, 0x20, 0);
        builder.name(n, make_ref(20, 1), &Wtf8Buf::from(*name));
    }
    let tree = builder.finish();
    let mut pool =
        rayon::ThreadPoolBuilder::new().num_threads(env_var("THREADS").and_then(|t| t.parse().ok()).unwrap_or(0));
    if env_var("THREAD_QOS").is_some() {
        pool = pool.start_handler(|_| crate::win::high_qos());
    }
    let pool = pool.build().unwrap();
    let runs: usize = env_var("RUNS").and_then(|r| r.parse().ok()).unwrap_or(30);
    let gap = std::time::Duration::from_millis(env_var("GAP_MS").and_then(|g| g.parse().ok()).unwrap_or(0));
    let cpu_ms = || num::nearest_f64(crate::win::process_cpu_time().unwrap()) / 10_000.0;
    let mut report = format!(
        "{} names; QOS={} THREAD_QOS={} MASK={} THREADS={} GAP_MS={} RUNS={runs}\n",
        names.len(),
        env_var("QOS").unwrap_or_else(|| "-".into()),
        env_var("THREAD_QOS").unwrap_or_else(|| "-".into()),
        env_var("MASK").unwrap_or_else(|| "-".into()),
        pool.current_num_threads(),
        gap.as_millis()
    );
    for (query, near) in [
        ("reprot", false),
        ("downlaod", false),
        ("kernal32", false),
        ("kernal32", true),
    ] {
        let terms = glint_query::terms(query);
        let matcher = if near {
            NameMatcher::near(terms).unwrap()
        } else {
            NameMatcher::from_terms(terms)
        };
        let mut times = Vec::with_capacity(runs);
        let mut found = 0;
        let before = cpu_ms();
        for _ in 0..runs {
            std::thread::sleep(gap);
            let started = std::time::Instant::now();
            found = pool.install(|| {
                tree.search(&Search {
                    matcher: &matcher,
                    filters: &Filters::default(),
                    now: 0,
                    scopes: &[ROOT],
                    hidden: true,
                    excludes: &Excludes::default(),
                })
                .len()
            });
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let cpu = (cpu_ms() - before) / num::nearest_f64(runs);
        times.sort_by(f64::total_cmp);
        let pass = if near { "close" } else { "plain" };
        writeln!(
            report,
            "{query:>10} {pass}: {found} found, min {:.2} median {:.2} p90 {:.2} ms, {cpu:.1} ms of processor a search",
            times[0],
            times[runs / 2],
            times[runs * 9 / 10]
        )
        .unwrap();
    }
    print!("{report}");
    if let Some(out) = env_var("OUT") {
        append_report(&out, &report);
    }
}
