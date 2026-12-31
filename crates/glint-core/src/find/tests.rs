#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::fd::{fd_args, matching, openable};
use super::index::{Answered, Ask, add_hits, any_service_reads, index_request, reads_all_of, search_index};
use super::*;
use glint_index::client::{self, PathEvent};
use glint_index::proto::{HitOf, SearchRequest};
use glint_model::marks::{Line, Marks};
use glint_model::paths::{into_text, path_key};
use std::path::{Path, PathBuf};
use std::thread;

fn options() -> FindOptions {
    FindOptions {
        hidden: false,
        respect_ignore: false,
        exclude: vec!["node_modules".into(), " ".into()],
        max_results: Some(100),
        index: IndexOptions::default(),
    }
}

#[test]
fn builds_fixed_string_and_wildcard_queries() {
    let roots = vec![r"C:\Users".to_string()];
    let args = fd_args("budget 2026", &roots, &options()).unwrap().unwrap();
    assert!(args.contains(&"--fixed-strings".into()));
    assert!(args.contains(&"--no-ignore".into()));
    assert!(args.contains(&"--exclude=node_modules".into()));
    assert!(args.contains(&"--max-results=100".into()));
    assert!(args.ends_with(&["--and=2026".into(), "--".into(), "budget".into(), r"C:\Users".into()]));

    let args = fd_args("*.pdf -draft", &roots, &options()).unwrap().unwrap();
    assert!(!args.contains(&"--glob".into()) && !args.contains(&"--fixed-strings".into()));
    assert!(args.ends_with(&[
        r"--and=(?:\-draft)".into(),
        "--".into(),
        r"^.*\.pdf$".into(),
        r"C:\Users".into()
    ]));
    assert!(matches!(fd_args("  ", &roots, &options()), Err(Error::NoQuery)));

    let args = fd_args("ext:pdf size:>1kb dm:7d", &roots, &options()).unwrap().unwrap();
    for flag in ["--size=+1025b", "--changed-within=604800s", "--type=file"] {
        assert!(args.contains(&flag.into()), "{flag}");
    }
    assert!(!args.contains(&"--glob".into()) && !args.contains(&"--fixed-strings".into()));
    assert!(args.ends_with(&["--".into(), r"\.(?:pdf)$".into(), r"C:\Users".into()]));
    assert!(
        fd_args("report folder: dm:>1y", &roots, &options())
            .unwrap()
            .unwrap()
            .contains(&"--type=directory".into())
    );
    assert!(matches!(
        fd_args("size:huge", &roots, &options()),
        Err(Error::Query(QueryError::Size(_)))
    ));
    // fd would find files for these, as its --size keeps files.
    for nothing in ["folder: size:>1kb", "report folder: size:<1mb"] {
        assert!(matches!(fd_args(nothing, &roots, &options()), Ok(None)), "{nothing}");
    }

    // A path term matches the full path, and the names in its last part, by regular expressions.
    let args = fd_args("src/lib util *.ts", &roots, &options()).unwrap().unwrap();
    assert!(
        args.contains(&"--full-path".into())
            && !args.contains(&"--glob".into())
            && !args.contains(&"--fixed-strings".into())
    );
    assert!(args.ends_with(&[
        r"--and=ut[iıİ]\x{307}*l[^\\/]*$".into(),
        r"--and=(?:^|[\\/])[^\\/]*\.ts$".into(),
        "--".into(),
        r"src\\l[iıİ]\x{307}*b".into(),
        r"C:\Users".into()
    ]));
    assert!(
        fd_args(r"path:docs\*.md", &roots, &options())
            .unwrap()
            .unwrap()
            .ends_with(&["--".into(), r"docs\\.*\.md".into(), r"C:\Users".into()])
    );
}

/// A folder that a server shares, as the server's list gives it to a search.
fn share(name: &str) -> Entry {
    Entry {
        name: name.into(),
        path: Some(Path::new(r"\\nas").join(name)),
        dir: true,
        ..Entry::default()
    }
}

#[test]
fn a_servers_shares_are_found_by_name_as_the_folders_they_are() {
    let found = |query: &str| -> Vec<String> {
        let shares = ["films", "Music", "Photos 2026", "Übungen"].map(share).into();
        let found = matching(shares, query).unwrap();
        found.into_iter().map(|share| into_text(share.name)).collect()
    };
    assert_eq!(found("film"), ["films"]);
    assert_eq!(found("*s"), ["films"]);
    assert_eq!(found("photos 26"), ["Photos 2026"]);
    assert_eq!(found("übung"), ["Übungen"]);
    assert_eq!(found(r"nas\mus"), ["Music"], "by its path");
    assert_eq!(found("folder: u"), ["Music", "Übungen"]);
    // A share is no file, and its server tells neither how big it is nor when it changed.
    for query in [
        "file: films",
        "ext:mkv films",
        "size:>1kb",
        "dm:7d films",
        "dm:>1y films",
    ] {
        assert!(found(query).is_empty(), "{query}: {:?}", found(query));
    }
}

#[test]
fn a_search_in_a_server_goes_through_what_it_shares() {
    let mut options = options();
    let folder = r"C:\Work".to_string();
    let (roots, found) = openable(vec![folder.clone()], "c$", &options).unwrap();
    assert_eq!((roots, found.len()), (vec![folder.clone()], 0));
    let missing = openable(vec![r"\\no such server.invalid".into()], "c$", &options);
    assert!(matches!(missing, Err(Error::Shares(_))), "{missing:?}");
    // This PC's own shares (where its Server service runs): the administrative ones, which are hidden.
    let local = || vec![r"\\localhost".to_string(), folder.clone()];
    options.hidden = true;
    let Ok((roots, found)) = openable(local(), "c$", &options) else {
        return;
    };
    let drive = r"\\localhost\C$";
    assert!(roots.iter().any(|root| root == drive), "{roots:?}");
    assert_eq!(roots.last(), Some(&folder));
    assert!(
        found
            .iter()
            .any(|share| share.path.as_deref() == Some(Path::new(drive))),
        "{found:?}"
    );
    options.exclude = vec!["c$".into()];
    let (roots, found) = openable(local(), "c$", &options).unwrap();
    assert!(!roots.iter().any(|root| root == drive), "excluded: {roots:?}");
    assert!(found.is_empty(), "{found:?}");
    (options.hidden, options.exclude) = (false, Vec::new());
    let (roots, _) = openable(local(), "c$", &options).unwrap();
    assert!(!roots.iter().any(|root| root == drive), "hidden: {roots:?}");
}

#[test]
fn an_age_becomes_fds_bounds_which_leave_their_edge_out() {
    let roots = vec![r"C:\Users".to_string()];
    let has = |query: &str, flag: &str| {
        fd_args(query, &roots, &options())
            .unwrap()
            .unwrap()
            .contains(&flag.into())
    };
    assert!(has("dm:7d", "--changed-within=604800s") && has("dm:<=7d", "--changed-within=604801s"));
    assert!(has("dm:>7d", "--changed-before=604800s") && has("dm:>=7d", "--changed-before=604799s"));
    assert!(has("dm:>=0h", "--changed-before=0s"));
}

#[test]
fn an_older_service_is_asked_only_for_names() {
    let reads = |query: &str| {
        let Query { names: terms, filters } = parse(query).unwrap();
        any_service_reads(&terms, &filters)
    };
    assert!(reads("budget 2026") && reads("*.pdf -draft"));
    for query in [
        "ext:pdf",
        "report folder:",
        r"src\lib main",
        "src/lib",
        "path:docs",
        r"D:\photos",
    ] {
        assert!(!reads(query), "{query}");
    }
}

#[test]
fn a_service_of_this_version_or_a_newer_one_is_asked_for_everything() {
    assert!(reads_all_of("0.27.0", "0.27.0") && reads_all_of("0.30.0", "0.27.0"));
    // A build from the repository beside a service of its own version.
    assert!(reads_all_of("0.27.0-dev", "0.27.0-dev"));
    assert!(!reads_all_of("0.26.0", "0.27.0") && !reads_all_of("", "0.27.0"));
}

#[test]
fn a_new_search_stops_only_the_last_one_in_its_tab() {
    let finds = Finds::default();
    let stopped = |run: &Run| run.stop.load(Ordering::SeqCst);
    let first = finds.start("left");
    let other = finds.start("right");
    let second = finds.start("left");
    assert!(stopped(&first) && !stopped(&second) && !stopped(&other));

    // A search that ended by itself is forgotten, but never one that replaced it.
    finds.finished("left", &first);
    finds.stop("left");
    assert!(stopped(&second) && !stopped(&other));
    finds.finished("right", &other);
    assert!(finds.lock().is_empty());
    finds.stop("right");
    assert!(!stopped(&other));
}

fn line(path: &str, label: &str) -> Line {
    Line {
        name: path.into(),
        marks: Marks {
            label: Some(label.into()),
            ..Marks::default()
        },
        ..Line::default()
    }
}

#[test]
fn a_querys_marks_terms_are_taken_out_of_what_fd_is_asked_and_kept_as_the_filter() {
    let (fd, wanted) = fd_side("report label:red !tag:old");
    assert_eq!(fd, "report");
    let (expected, _) = Wanted::parse(&glint_model::entries::terms("label:red !tag:old"));
    assert_eq!(wanted, expected);
    assert!(!wanted.is_empty());
    // Marks terms alone leave fd every name; a query without any is as typed.
    assert_eq!(fd_side("has:comment").0, "*");
    let (plain, none) = fd_side("report 2026");
    assert_eq!((plain.as_str(), none.is_empty()), ("report 2026", true));
    assert!(fd_args(&fd, &["C:\\".to_string()], &options()).is_ok());
}

#[test]
fn a_marks_term_folds_as_the_index_folds_it() {
    // Folded with the rest of the query, the Σ before the quote would become a final sigma (ς).
    let (_, wanted) = fd_side("label:ΑΣ\"Β\"");
    let labeled = |label: &str| Marks {
        label: Some(label.into()),
        ..Marks::default()
    };
    assert!(wanted.accepts(&labeled("ΑΣΒ")) && wanted.accepts(&labeled("ασβ")));
}

#[test]
fn the_request_says_marks_only_when_asked_to() {
    let roots = vec![r"C:\".to_string()];
    let plain = index_request(&roots, "lacp", &options(), false);
    assert!(!plain.answer.marks);
    assert_eq!(
        (
            plain.query.as_str(),
            plain.matching.fuzzy,
            plain.matching.rank,
            plain.max_results
        ),
        ("lacp", false, false, Some(100))
    );
    assert!(index_request(&roots, "lacp", &options(), true).answer.marks);
}

/// A channel, and what it was sent since the last time it was asked.
fn listener() -> (Channel<FindEvent>, impl Fn() -> Vec<FindEvent>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let channel = Channel::new(move |event| {
        seen.lock().unwrap_or_else(PoisonError::into_inner).push(event);
        Ok(())
    });
    (channel, move || {
        std::mem::take(&mut *events.lock().unwrap_or_else(PoisonError::into_inner))
    })
}

fn sent(hits: Vec<HitOf<PathBuf>>) -> Vec<FindEvent> {
    let (channel, events) = listener();
    let mut out = Out::new(&channel, None);
    add_hits(hits, &mut out);
    out.flush();
    events()
}

#[test]
fn a_search_that_panics_is_stopped_and_says_it_failed() {
    let (channel, events) = listener();
    let run = Run::default();
    run_search(&run, &channel, || panic!("on purpose"));
    let events = events();
    assert!(
        matches!(events.as_slice(), [FindEvent::Error(Error::Panicked)]),
        "{events:?}"
    );
    assert!(run.stop.load(Ordering::SeqCst));

    // One that ends by itself is left alone.
    let (channel, events) = listener();
    let run = Run::default();
    run_search(&run, &channel, || {});
    assert!(events().is_empty() && !run.stop.load(Ordering::SeqCst));
}

/// What a search sent, once it has sent `Finished` (it runs on a thread of its own).
fn when_finished(events: &impl Fn() -> Vec<FindEvent>) -> Vec<FindEvent> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut sent = Vec::new();
    loop {
        sent.extend(events());
        if matches!(sent.last(), Some(FindEvent::Finished { .. })) {
            return sent;
        }
        assert!(Instant::now() < deadline, "the search didn't finish: {sent:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_search_in_an_archive_sends_what_matches_and_how_it_ended() {
    use crate::host::Manager;
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("glint-find-archive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("files.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    for name in ["docs/report.txt", "docs/notes.md", "old/report-2019.txt"] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"x").unwrap();
    }
    zip.finish().unwrap();
    let app = crate::host::AppHandle::new(|_| {}, |task| task(), |_| {});
    app.manage(AppState::default());
    let root = archive.to_string_lossy().into_owned();
    let search = |query: &str, max_results| {
        let (channel, events) = listener();
        let options = FindOptions {
            max_results,
            ..options()
        };
        find_files(
            &app.state(),
            vec![root.clone()],
            query.into(),
            options,
            channel,
            "archive".into(),
        )
        .map(|()| when_finished(&events))
    };

    let events = search("report", Some(100)).unwrap();
    let mut found: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            FindEvent::Found(batch) => Some(batch),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| Some(entry.path.as_ref()?.to_string_lossy().into_owned()))
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            format!("{root}\\docs\\report.txt"),
            format!("{root}\\old\\report-2019.txt")
        ]
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            FindEvent::Started {
                engine: Engine::Archive("zip")
            }
        )),
        "{events:?}"
    );
    assert!(
        matches!(
            events.last(),
            Some(FindEvent::Finished {
                count: 2,
                limited: false,
                fuzzy: false,
                ..
            })
        ),
        "{events:?}"
    );
    // The limit stops the search, which says so.
    let events = search("report", Some(1)).unwrap();
    assert!(
        matches!(
            events.last(),
            Some(FindEvent::Finished {
                count: 1,
                limited: true,
                ..
            })
        ),
        "{events:?}"
    );
    // A query with nothing to look for is refused before a search starts.
    assert!(matches!(search("  ", Some(100)), Err(Error::NoQuery)));
    // Photo filters read files on disk, so the search fails, and nothing follows.
    let (channel, events) = listener();
    let mut photos = Search::new(vec![root.clone()], "report width:>100".into(), options()).unwrap();
    photos.reads = |_, _| true;
    photos.run(&Run::default(), &channel);
    let events = events();
    assert!(
        matches!(events.as_slice(), [FindEvent::Error(Error::PropsInArchive)]),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn four_checkers_that_panic_stop_the_search_and_leave_nothing_waiting() {
    let (to_check, checks) = mpsc::sync_channel::<(Entry, bool)>(1024);
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        let checks = Mutex::new(checks);
        let (held, seen, marked) = (AtomicUsize::new(0), Mutex::new(HashSet::new()), None);
        let no_filters = PropFilters::new(Vec::new());
        let run = Run::default();
        // Whatever a checker sends panics, so each of the four is gone with its first batch: after 10,000 entries
        // at the latest, and more than four times that are found.
        let channel = Channel::new(|_| panic!("on purpose"));
        let searched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            thread::scope(|scope| {
                for _ in 0..4 {
                    let checker = Checker {
                        checks: &checks,
                        held: &held,
                        props: &no_filters,
                        marked: &marked,
                        seen: &seen,
                        stop: &run.stop,
                        slot: &run.fd,
                        index_cancel: &run.index,
                        wanted: None,
                        marks_only: false,
                    };
                    let channel = channel.clone();
                    scope.spawn(move || checker.run(&channel));
                }
                let mut out = Out::new(&channel, Some(to_check));
                for _ in 0..50_000 {
                    out.push(Entry {
                        name: "b.txt".into(),
                        path: Some(r"C:\a\b.txt".into()),
                        size: 1,
                        ..Entry::default()
                    });
                }
            });
        }));
        let _ = done.send((searched.is_err(), run.stop.load(Ordering::SeqCst)));
    });
    let (panicked, stopped) = ended
        .recv_timeout(Duration::from_secs(30))
        .expect("what finds isn't left waiting for the checkers");
    assert!(panicked, "the panic reaches the search's thread");
    assert!(stopped, "and the search is stopped");
}

fn hit(path: &str, by: u8) -> HitOf<PathBuf> {
    HitOf {
        path: path.into(),
        dir: false,
        size: 1,
        modified: 0,
        attrs: 0,
        by,
    }
}

/// Stands in for a service whose pipe breaks after its plan and a first batch: it takes on the first root and leaves
/// the rest to fd.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_after_its_plan(
    request: &SearchRequest,
    _: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    let (indexed, skipped) = request.roots.split_at(1);
    on(PathEvent::Plan {
        indexed: indexed.to_vec(),
        skipped: skipped.to_vec(),
    });
    on(PathEvent::Hits(vec![hit(&format!(r"{}\report.txt", indexed[0]), 0)]));
    Err(client::Error::Io(io::ErrorKind::BrokenPipe.into()))
}

/// Stands in for a service whose pipe breaks before it answers, as an older one's does at a request it doesn't know.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_before_its_plan(
    _: &SearchRequest,
    _: &IndexCancel,
    _: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    Err(client::Error::Io(io::ErrorKind::BrokenPipe.into()))
}

/// What stops the search that [`breaks_once_stopped`] answers.
static STOPPED_AFTER_THE_PLAN: AtomicBool = AtomicBool::new(false);

/// Stands in for a service whose pipe breaks after its plan, once the search was stopped.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_once_stopped(
    request: &SearchRequest,
    cancel: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    on(PathEvent::Plan {
        indexed: request.roots.clone(),
        skipped: Vec::new(),
    });
    STOPPED_AFTER_THE_PLAN.store(true, Ordering::SeqCst);
    breaks_before_its_plan(request, cancel, on)
}

#[test]
fn an_index_that_fails_after_its_plan_fails_the_search_and_one_that_fails_before_leaves_it_to_fd() {
    let (channel, _) = listener();
    let mut out = Out::new(&channel, None);
    let roots = [r"C:\indexed".to_string(), r"D:\not-indexed".to_string()];
    let mut ask = |ask: Ask, stop: &AtomicBool| {
        search_index(
            &roots,
            "report",
            &options(),
            stop,
            ask,
            &IndexCancel::default(),
            &mut out,
        )
    };
    let going = AtomicBool::new(false);
    assert!(matches!(ask(breaks_before_its_plan, &going), Ok(None)));
    assert!(matches!(
        ask(breaks_after_its_plan, &going),
        Err(Error::IndexStopped(_))
    ));
    // A search that was stopped ends quietly, with what came.
    assert!(matches!(
        ask(breaks_once_stopped, &STOPPED_AFTER_THE_PLAN),
        Ok(Some(Answered { skipped, .. })) if skipped.is_empty()
    ));
}

#[test]
fn a_search_whose_index_breaks_after_its_plan_says_so_after_what_came_and_nothing_follows() {
    // fd would find the file here, were it asked for the root the index left to it.
    let dir = std::env::temp_dir().join(format!("glint-find-broken-index-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("report.txt"), b"x").unwrap();
    let roots = vec![r"C:\indexed".to_string(), dir.to_string_lossy().into_owned()];
    let (channel, events) = listener();
    let mut search = Search::new(roots, "report".into(), options()).unwrap();
    search.ask = breaks_after_its_plan;
    search.run(&Run::default(), &channel);
    let events = events();
    let [
        FindEvent::Started {
            engine: Engine::IndexAndFd,
        },
        FindEvent::Found(found),
        FindEvent::Error(Error::IndexStopped(client::Error::Io(broken))),
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(found[0].path.as_deref(), Some(Path::new(r"C:\indexed\report.txt")));
    assert_eq!(broken.kind(), io::ErrorKind::BrokenPipe);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Stands in for a service that takes on the first root, finds a file there, and leaves the rest to fd.
///
/// # Errors
///
/// Never.
#[expect(clippy::unnecessary_wraps, reason = "it answers as the service does, through `Ask`")]
fn leaves_the_rest(
    request: &SearchRequest,
    _: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    let (indexed, skipped) = request.roots.split_at(1);
    on(PathEvent::Plan {
        indexed: indexed.to_vec(),
        skipped: skipped.to_vec(),
    });
    on(PathEvent::Hits(vec![hit(&format!(r"{}\report.txt", indexed[0]), 0)]));
    on(PathEvent::Done {
        count: 1,
        limited: false,
        elapsed: 1.0,
        fuzzy: false,
    });
    Ok(())
}

/// Stands in for an Everything that knows the first folder alone, and has a file there.
///
/// # Errors
///
/// Never.
#[expect(
    clippy::unnecessary_wraps,
    reason = "it answers as Everything does, through `everything::Search`"
)]
fn knows_the_first(
    roots: &[String],
    _: &str,
    _: everything::Wanted<'_>,
    _: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    let (known, skipped) = roots.split_at(1);
    begin(skipped);
    push(entry(&format!(r"{}\report.txt", known[0])));
    Ok(Some(everything::Answered {
        skipped: skipped.to_vec(),
        limited: false,
    }))
}

/// Stands in for an Everything that is closed once it has begun.
///
/// # Errors
///
/// Always: it is gone.
fn stops_after_it_began(
    _: &[String],
    _: &str,
    _: everything::Wanted<'_>,
    _: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    begin(&[]);
    push(entry(r"C:\known\report.txt"));
    Err(everything::Failure::Silent)
}

/// A file as Everything gives one.
fn entry(path: &str) -> Entry {
    Entry {
        name: Path::new(path).file_name().unwrap().to_owned(),
        path: Some(path.into()),
        ..Entry::default()
    }
}

#[test]
fn the_index_is_asked_only_for_what_everything_does_not_know() {
    let roots = vec![r"C:\known".to_string(), r"D:\indexed".to_string()];
    let (channel, events) = listener();
    let mut search = Search::new(roots, "report".into(), options()).unwrap();
    search.everything = knows_the_first;
    search.ask = leaves_the_rest;
    search.run(&Run::default(), &channel);
    let events = events();
    assert!(
        matches!(
            events.first(),
            Some(FindEvent::Started {
                engine: Engine::EverythingAndOthers
            })
        ),
        "{events:?}"
    );
    let found = events.iter().filter_map(|event| match event {
        FindEvent::Found(found) => Some(found),
        _ => None,
    });
    let paths: Vec<_> = found.flatten().filter_map(|entry| entry.path.as_deref()).collect();
    assert_eq!(
        paths,
        [Path::new(r"C:\known\report.txt"), Path::new(r"D:\indexed\report.txt")]
    );
    assert!(matches!(events.last(), Some(FindEvent::Finished { .. })), "{events:?}");
}

#[test]
fn a_search_whose_everything_is_closed_says_so_and_nobody_else_is_asked() {
    let (channel, events) = listener();
    let mut search = Search::new(vec![r"C:\known".into()], "report".into(), options()).unwrap();
    search.everything = stops_after_it_began;
    search.ask = leaves_the_rest;
    search.run(&Run::default(), &channel);
    let events = events();
    let [
        FindEvent::Started {
            engine: Engine::Everything,
        },
        FindEvent::Found(found),
        FindEvent::Error(Error::EverythingStopped(everything::Failure::Silent)),
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(found.len(), 1);
}

/// The threads that check what the index found hold it until they are done. fd's failure comes after it, and nothing
/// follows.
#[test]
fn a_search_whose_fd_fails_says_so_after_every_batch_and_nothing_follows() {
    let missing = std::env::temp_dir().join(format!("glint-find-no-such-folder-{}", std::process::id()));
    let roots = vec![r"C:\indexed".to_string(), missing.to_string_lossy().into_owned()];
    let (channel, events) = listener();
    // A marks term has what is found checked by the threads.
    let mut search = Search::new(roots, "report tag:work".into(), options()).unwrap();
    search.ask = leaves_the_rest;
    search.reads = |_, _| true;
    search.run(&Run::default(), &channel);
    let events = events();
    let [
        FindEvent::Started {
            engine: Engine::IndexAndFd,
        },
        FindEvent::Found(found),
        FindEvent::Error(_),
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(found[0].path.as_deref(), Some(Path::new(r"C:\indexed\report.txt")));
}

#[test]
fn a_batch_with_a_hit_by_comment_says_so_before_it_is_found_and_one_without_only_found() {
    use glint_index::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
    let events = sent(vec![
        hit(r"C:\a\notes.txt", 0),
        hit(r"C:\a\bond0.conf", HIT_BY_COMMENT),
        hit(r"C:\a\x.md", HIT_BY_COMMENT | HIT_BY_TAG),
    ]);
    let [FindEvent::Marked(marked), FindEvent::Found(found)] = events.as_slice() else {
        panic!("{events:?}")
    };
    assert_eq!(
        marked,
        &[
            (r"C:\a\bond0.conf".to_string(), HIT_BY_COMMENT),
            (r"C:\a\x.md".to_string(), HIT_BY_COMMENT | HIT_BY_TAG)
        ]
    );
    assert_eq!(found.len(), 3);

    let events = sent(vec![hit(r"C:\a\notes.txt", 0)]);
    assert!(
        matches!(events.as_slice(), [FindEvent::Found(found)] if found.len() == 1),
        "{events:?}"
    );
}

#[test]
fn a_hit_whose_name_is_not_unicode_is_found_with_every_unit() {
    let path = crate::index::odd_path();
    let events = sent(crate::index::answered(&[(path.clone(), false)]));
    let [FindEvent::Found(found)] = events.as_slice() else {
        panic!("{events:?}")
    };
    let found: Vec<_> = found.iter().map(|e| (e.name.as_os_str(), e.path.as_deref())).collect();
    assert_eq!(found, [(path.file_name().unwrap(), Some(path.as_path()))]);
}

#[test]
fn two_hundred_items_of_one_folder_read_its_sidecar_once() {
    let dir = std::env::temp_dir().join(format!("glint-find-marks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    crate::marks::beside::change(
        &dir,
        &[(
            "f7.txt".to_string(),
            Marks {
                label: Some("Red".into()),
                ..Marks::default()
            },
        )],
        1,
    )
    .unwrap_or_default();
    let marked = MarkedBy::with(wanted, Vec::new());
    let paths: Vec<String> = (0..200)
        .map(|i| dir.join(format!("f{i}.txt")).to_string_lossy().into_owned())
        .collect();
    thread::scope(|scope| {
        for chunk in paths.chunks(50) {
            let marked = &marked;
            scope.spawn(move || {
                for p in chunk {
                    let _ = marked.accepts(p);
                }
            });
        }
    });
    assert_eq!(marked.sidecar_reads.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ledgers_lines_under_a_searched_folder_that_pass_are_added_once_and_one_outside_is_not() {
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    let lines = vec![
        line(r"Z:\gone\inside.zip\report.txt", "Red"),
        line(r"Z:\gone\inside.zip\other.txt", "Red"),
        line(r"Z:\gone\inside.zip\blue.txt", "Blue"),
        line(r"Z:\gone\seen.txt", "Red"),
        line(r"Z:\elsewhere\report.txt", "Red"),
        line(r"Z:\gone-too\report.txt", "Red"),
    ];
    let marked = MarkedBy::with(wanted, lines);
    let reach = || LedgerReach::new(&[r"Z:\gone".to_string()], true, &[]);
    let seen: HashSet<String> = [path_key(r"Z:\gone\seen.txt")].into();
    let paths = |found: Vec<Entry>| {
        found
            .into_iter()
            .filter_map(|e| e.path?.into_os_string().into_string().ok())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        paths(marked.ledger_adds(&mut reach(), &[], &seen)),
        [r"Z:\gone\inside.zip\other.txt", r"Z:\gone\inside.zip\report.txt"]
    );
    // With name terms the name must hold them.
    assert_eq!(
        paths(marked.ledger_adds(&mut reach(), &["report".to_string()], &seen)),
        [r"Z:\gone\inside.zip\report.txt"]
    );
    let mut nowhere = LedgerReach::new(&[r"Z:\nowhere".to_string()], true, &[]);
    assert!(marked.ledger_adds(&mut nowhere, &[], &seen).is_empty());
}

/// An i in the ledger's names and folders is found with or without its dot, as the index finds one.
#[test]
fn the_ledgers_lines_are_found_by_an_i_with_or_without_its_dot() {
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    let marked = MarkedBy::with(wanted, vec![line(r"Z:\İzmir.zip\IŞIK.txt", "Red")]);
    for query in ["ışık", "IŞIK", r"izmir.zip\ışık", r"İZMİR.zip\", "path:ızmir"] {
        let mut reach = LedgerReach::new(&[r"Z:\".to_string()], true, &[]);
        let found = marked.ledger_adds(&mut reach, &[query.to_string()], &HashSet::new());
        assert_eq!(found.len(), 1, "{query}");
    }
}

/// A search adds the ledger's items as fd and the index find theirs: one in a hidden or excluded folder stays out
/// unless the search shows it.
#[test]
fn the_ledgers_items_in_hidden_or_excluded_folders_are_added_only_when_the_search_shows_them() {
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    let lines = vec![
        line(r"Z:\gone\inside.zip\report.txt", "Red"),
        line(r"Z:\gone\.cache\inside.zip\report.txt", "Red"),
        line(r"Z:\gone\build\inside.zip\report.txt", "Red"),
    ];
    let marked = MarkedBy::with(wanted, lines);
    let roots = [r"Z:\gone".to_string()];
    let seen = HashSet::new();
    let found = |hidden: bool, exclude: &[String]| {
        let mut reach = LedgerReach::new(&roots, hidden, exclude);
        marked.ledger_adds(&mut reach, &[], &seen).len()
    };
    assert_eq!(found(true, &[]), 3);
    assert_eq!(found(false, &[]), 2);
    assert_eq!(found(false, &["build".to_string()]), 1);
    assert_eq!(found(true, &["inside.zip".to_string()]), 0);
}

/// Why fd didn't start, or why the index stopped, is the failed search's source, so the error chain goes on past
/// Glint's sentence to Windows' error. The chain stopped at the sentence.
#[test]
fn a_failed_search_keeps_what_it_failed_on() {
    use std::error::Error as _;
    let start = Error::StartFd(io::Error::from_raw_os_error(2));
    let cause = start.source().and_then(|e| e.downcast_ref::<io::Error>());
    assert_eq!(cause.and_then(io::Error::raw_os_error), Some(2), "{start:?}");
    let stopped = Error::IndexStopped(client::Error::Service("the volume went away".into()));
    let cause = stopped.source().and_then(|e| e.downcast_ref::<client::Error>());
    assert!(matches!(cause, Some(client::Error::Service(_))), "{stopped:?}");
}

/// Glint's words for a search that failed are in the interface's language when they are shown, a malformed filter's
/// with its term. What fd and Windows said goes in as they said it.
#[test]
fn what_a_failed_search_says_is_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let broken = || client::Error::Io(io::ErrorKind::BrokenPipe.into());
    let said = speaking(Language::Pseudo, || {
        [
            Error::NoQuery,
            Error::NoSuchFiles,
            Error::Query(QueryError::NoLabel),
            Error::StartFd(io::Error::other("The file is gone.")),
            Error::NoOutput,
            Error::NoErrors,
            Error::PropsInArchive,
            Error::IndexStopped(broken()),
            Error::Panicked,
        ]
        .map(|error| error.to_string())
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let size = speaking(Language::Pseudo, || {
        Error::Query(QueryError::Size("size:big".into())).to_string()
    });
    assert!(size.starts_with("[“size:big”: ") && size.ends_with(']'), "{size}");
    let start = speaking(Language::Pseudo, || {
        Error::StartFd(io::Error::other("The file is gone.")).to_string()
    });
    assert!(start.contains(": The file is gone. "), "{start}");
    assert_eq!(
        speaking(Language::Pseudo, || Error::Fd("[fd error]: bad glob".into())
            .to_string()),
        "[fd error]: bad glob"
    );
}
