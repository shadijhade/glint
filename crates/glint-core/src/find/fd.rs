//! fd's part of a search: the arguments a query becomes, and fd run over the folders the index doesn't cover.

use super::{Error, FindOptions, Out};
use crate::fsx::{Entry, entry_for_path, shares_at};
use crate::proc::{self, Slot};
use glint_index::query::NameMatcher;
use glint_model::marks::Wanted;
use glint_model::paths::into_text;
use glint_query::{Item, Kind, Query, fold, parse, without_marks};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// fd arguments for a query: every term must match the file name (like Everything), case-insensitively.
/// Terms with * or ? are globs over the whole name; the rest match anywhere in it. `None` when no item can pass
/// the query's filters, as with `folder: size:>1kb`: fd can't be told so, since its --size keeps files.
///
/// # Errors
///
/// When the query is empty ([`Error::NoQuery`]) or can't be parsed.
pub(crate) fn fd_args(query: &str, roots: &[String], options: &FindOptions) -> Result<Option<Vec<String>>, Error> {
    let Query { names: terms, filters } = parse(query)?;
    if terms.is_empty() && filters.is_empty() {
        return Err(Error::NoQuery);
    }
    if !filters.keeps(Kind::File) && !filters.keeps(Kind::Folder) {
        return Ok(None);
    }
    // fd's --size counts files only, so a size filter with folder: finds nothing.
    let (size, age) = (filters.size(), filters.age());
    if (size.min.is_some() || size.max.is_some()) && !filters.keeps(Kind::File) {
        return Ok(None);
    }
    let full_path = terms.iter().any(|t| glint_query::is_path_term(t));
    // Not fd's --extension, which takes only i and I as one letter and no name that is all extension, as .gitignore is.
    let exts = (!filters.exts().is_empty()).then(|| exts_regex(filters.exts()));
    // Filters alone search every name.
    let fixed = !full_path
        && !terms.is_empty()
        && exts.is_none()
        && !terms.iter().any(|t| t.contains(['*', '?']) || t.contains(AN_I));
    let patterns = terms.into_iter().map(|t| {
        if full_path {
            full_path_regex(&t)
        } else if fixed {
            t
        } else {
            name_regex(&t)
        }
    });

    let mut args: Vec<String> = ["--color=never", "--absolute-path", "--ignore-case"]
        .map(String::from)
        .into();
    // Wildcards go to fd as regular expressions, which its patterns are unless it's told otherwise. Its globs are of
    // bytes: letters beyond ASCII match only in the case they are typed in and `?` never matches one. `[` and `{` mean
    // something in them too, and over full paths they don't reach across `\`.
    if full_path {
        args.push("--full-path".into());
    } else if fixed {
        args.push("--fixed-strings".into());
    }
    if options.hidden {
        args.push("--hidden".into());
    }
    if !options.respect_ignore {
        args.push("--no-ignore".into());
    }
    for exclude in options.exclude.iter().filter(|e| !e.trim().is_empty()) {
        args.push(format!("--exclude={}", exclude.trim()));
    }
    if let Some(max) = options.max_results.filter(|&n| n > 0) {
        args.push(format!("--max-results={max}"));
    }
    // The index's filters as fd's flags: its --size counts files only, as the index does.
    args.extend(size.min.map(|min| format!("--size=+{min}b")));
    args.extend(size.max.map(|max| format!("--size=-{max}b")));
    // fd's bounds leave their edge out and count to the nanosecond; an age here is whole seconds, edges in.
    args.extend(
        age.max
            .map(|max| format!("--changed-within={}s", max.saturating_add(1))),
    );
    args.extend(
        age.min
            .map(|min| format!("--changed-before={}s", min.saturating_sub(1))),
    );
    // fd's --size keeps files, so a size filter searches files only.
    if !filters.keeps(Kind::Folder) || size.min.is_some() || size.max.is_some() {
        args.push("--type=file".into());
    } else if !filters.keeps(Kind::File) {
        args.push("--type=directory".into());
    }
    let mut patterns = patterns.chain(exts);
    let first = patterns.next().unwrap_or_else(|| ".".into());
    args.extend(patterns.map(|p| format!("--and={p}")));
    args.push("--".into());
    args.push(first);
    args.extend(roots.iter().cloned());
    Ok(Some(args))
}

/// The letters that [`fold`] makes an i. Ignoring case, fd takes only i and I as one.
const AN_I: [char; 4] = ['i', 'I', 'ı', 'İ'];

/// The dot of an İ written as two characters. After an i it is no letter of its own (`fold`).
const DOT: char = '\u{307}';

/// What a `?` takes: any one character, or one of a name in a full path. A regular expression can't tell a [`DOT`]
/// after an i from one after another letter, so it takes both, and [`counts_letters`] has the last word on such a name.
const ONE: &str = r"(?:[iıİ]\x{307}*|.)";
const ONE_IN_NAME: &str = r"(?:[iıİ]\x{307}*|[^\\/])";

/// `text` as a regular expression, with `any` for each `*` and `one` for each `?`. An i is any of [`AN_I`], and every
/// other character is itself.
fn wildcard_regex(text: &str, any: &str, one: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => out.push_str(any),
            '?' => out.push_str(one),
            c if AN_I.contains(&c) => {
                while chars.next_if_eq(&DOT).is_some() {}
                out.push_str(r"[iıİ]\x{307}*");
            }
            c => out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
        }
    }
    out
}

/// The extensions `exts` as one regular expression over names and paths. They have no wildcards.
fn exts_regex(exts: &[String]) -> String {
    let exts: Vec<String> = exts.iter().map(|ext| wildcard_regex(ext, r"\*", r"\?")).collect();
    format!(r"\.(?:{})$", exts.join("|"))
}

/// Whether `path`, which fd found, has as many letters as the query's `?` ask for: a [`DOT`] after an i isn't one, and the
/// index's `matcher` knows it.
fn counts_letters(matcher: &NameMatcher, path: &str) -> bool {
    if !path.contains(DOT) {
        return true;
    }
    let name = Path::new(path).file_name().and_then(OsStr::to_str).unwrap_or(path);
    matcher.matches_in(name.as_bytes(), Some(fold(name).as_bytes()), fold(path).as_bytes())
}

/// A term as a regular expression over names, as the index matches it: one with `*` or `?` is the whole name, any other
/// is anywhere in it. That one is in a group, as fd refuses a pattern with a `\` that is also a folder's path:
/// `\$SysReset` is one on many PCs.
fn name_regex(term: &str) -> String {
    let body = wildcard_regex(term, ".*", ONE);
    if term.contains(['*', '?']) {
        format!("^{body}$")
    } else {
        format!("(?:{body})")
    }
}

/// A term as a regular expression over the full paths fd matches with --full-path, as the index
/// matches it: a path term anywhere in the path, a name term in its last part. `*` is any run of
/// characters (within the name, for a name term), `?` one.
fn full_path_regex(term: &str) -> String {
    let path = glint_query::is_path_term(term);
    let (any, one) = if path { (".*", ONE) } else { (r"[^\\/]*", ONE_IN_NAME) };
    let body = wildcard_regex(&glint_query::clean_term(term), any, one);
    match (path, term.contains(['*', '?'])) {
        (true, _) => body,
        (false, true) => format!(r"(?:^|[\\/]){body}$"),
        (false, false) => format!(r"{body}[^\\/]*$"),
    }
}

/// What a query asks of fd, and of the marks: the query without its marks terms (fd reads names; "*" when
/// nothing else is left), and the filter its marks terms make (glint-model's, which agrees with the index's).
pub(super) fn fd_side(query: &str) -> (String, Wanted) {
    // Each term folds on its own, as the index folds it.
    let (wanted, _) = Wanted::parse(&glint_model::entries::terms(query));
    if wanted.is_empty() {
        return (query.to_string(), wanted);
    }
    let rest = without_marks(query);
    (if rest.trim().is_empty() { "*".to_string() } else { rest }, wanted)
}

/// `roots` as fd can open them, and what is found on the way. A server on its own (`\\nas`) is no folder on a disk, so
/// what it shares is searched in its place; the shares that `query` matches are found themselves, as any root's folders are.
///
/// # Errors
///
/// When Windows doesn't sign in to a server or can't list what it shares, or the query can't be parsed.
pub(super) fn openable(
    roots: Vec<String>,
    query: &str,
    options: &FindOptions,
) -> Result<(Vec<String>, Vec<Entry>), Error> {
    let (mut opened, mut found) = (Vec::with_capacity(roots.len()), Vec::new());
    for root in roots {
        let Some(shared) = shares_at(&root, options.hidden, &options.exclude) else {
            opened.push(root);
            continue;
        };
        let shared = shared.map_err(Error::Shares)?;
        opened.extend(shared.iter().filter_map(|share| share.path.as_ref()).map(into_text));
        found.extend(matching(shared, query)?);
    }
    Ok((opened, found))
}

/// The shares that `query` finds by their own names. A server doesn't say when it last changed a share, so none is found
/// by its date.
///
/// # Errors
///
/// When the query can't be parsed.
pub(super) fn matching(mut shares: Vec<Entry>, query: &str) -> Result<Vec<Entry>, Error> {
    let Query { names, filters } = parse(query)?;
    let (matcher, age) = (NameMatcher::from_terms(names), filters.age());
    if age.min.is_some() || age.max.is_some() {
        return Ok(Vec::new());
    }
    shares.retain(|share| {
        let (name, path) = (into_text(&share.name), share.path.as_ref().map(into_text));
        let (folded, path) = (fold(&name), fold(&path.unwrap_or_default()));
        let folded = Some(folded.as_bytes());
        matcher.matches_in(name.as_bytes(), folded, path.as_bytes())
            && filters.accepts(Item {
                name: name.as_bytes(),
                folded,
                kind: Kind::Folder,
                size: None,
                age_secs: 0,
            })
    });
    Ok(shares)
}

/// Searches `roots` with fd, streaming what it finds. Returns whether it hit `options.max_results`. fd isn't
/// started when no item can pass the query's filters.
///
/// # Errors
///
/// When fd can't be started or its output can't be read, or the query has no terms.
pub(super) fn search_fd(
    slot: &Slot,
    roots: &[String],
    query: &str,
    options: &FindOptions,
    stop: &AtomicBool,
    out: &mut Out<'_>,
) -> Result<bool, Error> {
    let Some(args) = fd_args(query, roots, options)? else {
        return Ok(false);
    };
    let names = parse(query)?.names;
    let matcher = names
        .iter()
        .any(|t| t.contains('?'))
        .then(|| NameMatcher::from_terms(names));
    let mut command = proc::tool("fd")?;
    command
        .args(&args)
        // fd prints "/" separators when it thinks it runs under MSYS (e.g. a dev build started from Git Bash).
        .env_remove("MSYSTEM")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = proc::spawn_tool(&mut command).map_err(Error::StartFd)?;
    read_fd(slot, child, matcher.as_ref(), stop, options, out)
}

/// Registers fd in the run's slot and reads what it finds, less what [`counts_letters`] drops by `matcher`. A run stopped
/// before fd starts, or while it prints, reads nothing more.
///
/// # Errors
///
/// When fd's output or errors can't be taken, or fd failed and said why.
fn read_fd(
    slot: &Slot,
    mut child: Child,
    matcher: Option<&NameMatcher>,
    stop: &AtomicBool,
    options: &FindOptions,
    out: &mut Out<'_>,
) -> Result<bool, Error> {
    let stdout = child.stdout.take().ok_or(Error::NoOutput)?;
    let mut stderr = child.stderr.take().ok_or(Error::NoErrors)?;
    // The stop may have come between the check before this and now: then the child is stopped instead of kept.
    let Some(pid) = slot.replace_if(child, || !stop.load(Ordering::SeqCst)) else {
        return Ok(false);
    };
    let stderr_reader = crate::named_thread("fd-stderr", move || {
        let mut text = String::new();
        crate::fsx::unreported(stderr.read_to_string(&mut text), crate::fsx::Unreported::ChildMessages);
        text
    });
    let mut found = 0;
    for line in BufReader::new(stdout).lines() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(line) = line else { break };
        // fd marks folders with a trailing separator.
        let dir = line.ends_with(['\\', '/']);
        let path = line.trim_end_matches(['\\', '/']);
        if !path.is_empty() {
            found += 1;
            if matcher.is_none_or(|matcher| counts_letters(matcher, path)) {
                out.push(entry_for_path(Path::new(path), dir));
            }
        }
    }
    let errors = stderr_reader.join().unwrap_or_default();
    // A stopped search ends quietly, and so do warnings about folders fd can't open (it still exits
    // 0); only a run that failed (a missing folder, a bad pattern) reports what fd said.
    if slot.finish(pid).is_some_and(|status| !status.success()) && found == 0 && !errors.trim().is_empty() {
        return Err(Error::Fd(errors.trim().to_string()));
    }
    Ok(options.max_results.is_some_and(|max| max > 0 && found >= max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::find::FindEvent;
    use crate::host::ipc::Channel;
    use std::process::Command;
    use std::sync::{Arc, Mutex};

    fn options() -> FindOptions {
        FindOptions {
            hidden: false,
            respect_ignore: false,
            exclude: Vec::new(),
            max_results: None,
            index: crate::find::IndexOptions::default(),
        }
    }

    #[test]
    fn a_run_stopped_before_fd_starts_starts_nothing() {
        let channel: Channel<FindEvent> = Channel::new(|_| Ok(()));
        let mut out = Out::new(&channel, None);
        let slot = Slot::default();
        let stop = AtomicBool::new(true);
        let child = Command::new("ping")
            .args(["-n", "10", "127.0.0.1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        read_fd(&slot, child, None, &stop, &options(), &mut out).unwrap();
        assert_eq!(out.count, 0, "a stopped run reads nothing");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "a stopped run waits for nothing: took {:?}",
            started.elapsed()
        );
    }

    /// The names of the files right inside `folder` that fd finds by `query`, sorted.
    fn found_by_fd(folder: &Path, query: &str) -> Vec<String> {
        let found = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::clone(&found);
        let channel: Channel<FindEvent> = Channel::new(move |event| {
            if let FindEvent::Found(entries) = event {
                sent.lock()
                    .unwrap()
                    .extend(entries.into_iter().map(|e| into_text(e.name)));
            }
            Ok(())
        });
        let mut out = Out::new(&channel, None);
        let stop = AtomicBool::new(false);
        // To fd a name that begins with a dot is hidden.
        let options = FindOptions {
            hidden: true,
            ..options()
        };
        search_fd(&Slot::default(), &[into_text(folder)], query, &options, &stop, &mut out).unwrap();
        out.flush();
        let mut names = std::mem::take(&mut *found.lock().unwrap());
        names.sort_unstable();
        names
    }

    #[test]
    fn a_wildcard_means_to_fd_what_it_means_to_the_index() {
        // fd comes with the app; a checkout that hasn't been built (or a CI runner without it) skips.
        if proc::locate("fd").is_none() {
            eprintln!("fd isn't here: skipped");
            return;
        }
        let dir = Scratch::new("fd-wildcards");
        let mut names = [
            "Über uns.txt",
            "über alt.txt",
            "résumé.pdf",
            "Отчёт.docx",
            "报告1.docx",
            "é.txt",
            "e.txt",
            "😀.txt",
            "photo[1].jpg",
            "photo1.jpg",
            "a{b,c}.txt",
            "ab.txt",
            "notes",
        ];
        names.sort_unstable();
        for name in names {
            std::fs::write(dir.join(name), "").unwrap();
        }
        for (query, expected) in [
            // Letters beyond ASCII match in either case, and are one character each.
            ("*ÜBER*", &["Über uns.txt", "über alt.txt"][..]),
            ("отчёт*", &["Отчёт.docx"]),
            ("r?sum?.pdf", &["résumé.pdf"]),
            ("报告?.docx", &["报告1.docx"]),
            ("?.txt", &["e.txt", "é.txt", "😀.txt"]),
            // Only `*` and `?` stand for something else.
            ("photo[1]*", &["photo[1].jpg"]),
            ("photo[*", &["photo[1].jpg"]),
            ("a{b*", &["a{b,c}.txt"]),
            ("a{b,c}.*", &["a{b,c}.txt"]),
            // A term with a wildcard is the whole name, and a word beside it is anywhere in the name.
            ("photo?.jpg", &["photo1.jpg"]),
            ("photo?", &[]),
            ("*.jpg [1]", &["photo[1].jpg"]),
            // Escaped, this word is `\.`, which is also the drive's root folder: fd refuses a pattern that is a folder.
            (". photo*", &["photo1.jpg", "photo[1].jpg"]),
            ("*", &names),
        ] {
            assert_eq!(found_by_fd(&dir, query), expected, "fd: {query}");
            let index = NameMatcher::new(query).unwrap();
            let by_index = names.into_iter().filter(|name| {
                let folded = fold(name);
                index.matches(name.as_bytes(), Some(folded.as_bytes()))
            });
            assert_eq!(by_index.collect::<Vec<_>>(), expected, "the index: {query}");
        }
        // Filters alone search every name.
        assert_eq!(found_by_fd(&dir, "ext:jpg"), ["photo1.jpg", "photo[1].jpg"]);
    }

    #[test]
    fn an_i_means_to_fd_what_it_means_to_the_index() {
        if proc::locate("fd").is_none() {
            eprintln!("fd isn't here: skipped");
            return;
        }
        let dir = Scratch::new("fd-dotted-i");
        let names = [
            "IŞIK.txt",
            "I\u{307}zmir.txt",
            "Istanbul.md",
            "ılık.txt",
            "İstanbul.txt",
            "Ístanbul.txt",
            "İ.txt",
            "ayar.ını",
            "win.INI",
            ".gitignore",
            // As a Mac writes ż: a dot after any other letter is a character.
            "caz\u{307}.md",
        ];
        for name in names {
            std::fs::write(dir.join(name), "").unwrap();
        }
        for (query, expected) in [
            ("istanbul", &["Istanbul.md", "İstanbul.txt"][..]),
            ("İSTANBUL", &["Istanbul.md", "İstanbul.txt"]),
            ("ıstanbul txt", &["İstanbul.txt"]),
            ("?stanbul.txt", &["Ístanbul.txt", "İstanbul.txt"]),
            // An İ is one letter.
            ("?.txt", &["İ.txt"]),
            ("??.txt", &[]),
            ("?zmir.txt", &["I\u{307}zmir.txt"]),
            ("?zmir.* ext:txt", &["I\u{307}zmir.txt"]),
            ("??zmir.txt", &[]),
            ("??zmir.* ext:txt", &[]),
            ("ca?.md", &[]),
            ("ca??.md", &["caz\u{307}.md"]),
            ("ext:ini", &["ayar.ını", "win.INI"]),
            ("ext:md;ını", &["Istanbul.md", "ayar.ını", "caz\u{307}.md", "win.INI"]),
            ("ext:ini win", &["win.INI"]),
            // An extension has no wildcards, and can be all of a name.
            ("ext:in?", &[]),
            ("ext:gitignore", &[".gitignore"]),
            ("path:ignore ext:gitignore", &[".gitignore"]),
            ("ışık", &["IŞIK.txt"]),
            ("ILIK", &["ılık.txt"]),
            ("izm", &["I\u{307}zmir.txt"]),
            ("İzmir.*", &["I\u{307}zmir.txt"]),
            ("path:istanbul.t", &["İstanbul.txt"]),
        ] {
            assert_eq!(found_by_fd(&dir, query), expected, "fd, by {query}");
            let Query { names: terms, filters } = parse(query).unwrap();
            let matcher = NameMatcher::from_terms(terms);
            let mut by_index: Vec<&str> = names
                .into_iter()
                .filter(|name| {
                    let folded = fold(name);
                    matcher.matches_in(name.as_bytes(), Some(folded.as_bytes()), folded.as_bytes())
                        && filters.accepts(Item {
                            name: name.as_bytes(),
                            folded: Some(folded.as_bytes()),
                            kind: Kind::File,
                            size: None,
                            age_secs: 0,
                        })
                })
                .collect();
            by_index.sort_unstable();
            assert_eq!(by_index, expected, "the index, by {query}");
        }
    }
}
