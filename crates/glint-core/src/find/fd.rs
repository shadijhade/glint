//! fd's part of a search: the arguments a query becomes, and fd run over the folders the index doesn't cover.

use super::{Error, FindOptions, Out};
use crate::fsx::entry_for_path;
use crate::proc::{self, Slot};
use glint_model::marks::Wanted;
use glint_query::{Kind, Query, parse, without_marks};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;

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
    let full_path = terms.iter().any(|t| glint_query::is_path_term(t));
    // Filters alone search every name.
    let glob = !full_path && (terms.is_empty() || terms.iter().any(|t| t.contains(['*', '?'])));
    let mut patterns = terms.into_iter().map(|t| {
        if full_path {
            full_path_regex(&t)
        } else if glob && !t.contains(['*', '?']) {
            format!("*{t}*")
        } else {
            t
        }
    });

    let mut args: Vec<String> = ["--color=never", "--absolute-path", "--ignore-case"]
        .map(String::from)
        .into();
    // Over full paths, fd's globs don't reach across `\`: its patterns are regular expressions there.
    if full_path {
        args.push("--full-path".into());
    } else {
        args.push(if glob { "--glob" } else { "--fixed-strings" }.into());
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
    args.extend(filters.exts().iter().map(|ext| format!("--extension={ext}")));
    let (size, age) = (filters.size(), filters.age());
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
    if !filters.keeps(Kind::Folder) {
        args.push("--type=file".into());
    } else if !filters.keeps(Kind::File) {
        args.push("--type=directory".into());
    }
    let first = patterns.next().unwrap_or_else(|| "*".into());
    args.extend(patterns.map(|p| format!("--and={p}")));
    args.push("--".into());
    args.push(first);
    args.extend(roots.iter().cloned());
    Ok(Some(args))
}

/// A term as a regular expression over the full paths fd matches with --full-path, as the index
/// matches it: a path term anywhere in the path, a name term in its last part. `*` is any run of
/// characters (within the name, for a name term), `?` one.
fn full_path_regex(term: &str) -> String {
    let path = glint_query::is_path_term(term);
    let (any, one) = if path { (".*", ".") } else { (r"[^\\/]*", r"[^\\/]") };
    let body: String = glint_query::clean_term(term)
        .chars()
        .map(|c| match c {
            '*' => any.into(),
            '?' => one.into(),
            c => regex::escape(c.encode_utf8(&mut [0; 4])),
        })
        .collect();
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
    out: &mut Out<'_>,
) -> Result<bool, Error> {
    let Some(args) = fd_args(query, roots, options)? else {
        return Ok(false);
    };
    let mut command = proc::tool("fd")?;
    command
        .args(&args)
        // fd prints "/" separators when it thinks it runs under MSYS (e.g. a dev build started from Git Bash).
        .env_remove("MSYSTEM")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_tool(&mut command).map_err(Error::StartFd)?;
    let stdout = child.stdout.take().ok_or(Error::NoOutput)?;
    let mut stderr = child.stderr.take().ok_or(Error::NoErrors)?;
    let pid = slot.replace(child);

    let stderr_reader = crate::named_thread("fd-stderr", move || {
        let mut text = String::new();
        crate::fsx::unreported(stderr.read_to_string(&mut text), crate::fsx::Unreported::ChildMessages);
        text
    });
    let before = out.count;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        // fd marks folders with a trailing separator.
        let dir = line.ends_with(['\\', '/']);
        let path = line.trim_end_matches(['\\', '/']);
        if !path.is_empty() {
            out.push(entry_for_path(Path::new(path), dir));
        }
    }
    let found = out.count - before;
    let errors = stderr_reader.join().unwrap_or_default();
    // A stopped search ends quietly, and so do warnings about folders fd can't open (it still exits
    // 0); only a run that failed (a missing folder, a bad pattern) reports what fd said.
    if slot.finish(pid).is_some_and(|status| !status.success()) && found == 0 && !errors.trim().is_empty() {
        return Err(Error::Fd(errors.trim().to_string()));
    }
    Ok(options.max_results.is_some_and(|max| max > 0 && found >= max))
}
