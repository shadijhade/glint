//! The search inside files: ripgrep's arguments built from what the window asks, its JSON read into matches in
//! batches, and the Documents search beside it. One search runs at a time; starting one stops the one before.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{self, State, Window};
use crate::proc::Slot;
use crate::{AppState, doctext, fsx, proc, said, spawn_named, textenc};
use glint_model::cut::Cut;
use glint_model::english;
use glint_model::find::in_any_case;
use glint_model::num::nearest_f64;
use glint_model::paths::{into_text, server_alone};
use glint_model::store::MatchOptions;
use std::io::{self, BufRead, BufReader, Read};
use std::ops::Range;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// One line a search inside files found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextMatch {
    /// The file; empty when ripgrep gave its name as bytes.
    pub path: String,
    /// The line's text with its line end, or None when it can't be read as text.
    pub text: Option<String>,
    /// The line's number, from 1: in the file, or among the lines at the place that `label` names.
    pub line_number: Option<u64>,
    /// The hits in the line: UTF-8 byte ranges of `text`.
    pub hits: Vec<(usize, usize)>,
    /// The first hit's place in the line itself, of which `text` may be a part.
    pub first: Option<Range<usize>>,
    /// A Documents search's match: where it is in the document ("p. 3", "slide 2", "Sales, row 7"). None shows
    /// the line by its number.
    pub label: Option<String>,
}

/// What a search inside files says as it goes, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum TextSaid {
    /// Lines found.
    Matches(Vec<TextMatch>),
    /// The end-of-search summary: how long it took, in milliseconds.
    Summary {
        /// How long ripgrep ran, in milliseconds. None when its summary gave no time.
        elapsed_ms: Option<f64>,
    },
    /// The search failed, with the tool's words.
    Error(String),
    /// The search is over.
    Finished,
}

/// A search inside files' news: the search it belongs to, and what it said.
#[derive(Clone, Debug)]
pub struct SearchEvent {
    /// The id the window gave the search when it started it.
    pub id: String,
    /// What the search reported.
    pub said: TextSaid,
}

/// Text searches in the order they were asked for: one that took longer to start (its folder on a share
/// slow to answer) mustn't replace a newer one, or start after Stop. Process-wide, as the app runs one text search
/// at a time.
static TEXT_SEARCH: AtomicU64 = AtomicU64::new(0);

/// A ticket for a text search that starts now, which makes every older ticket stale. Stop takes one that no search
/// holds.
pub(crate) fn text_ticket() -> u64 {
    TEXT_SEARCH.fetch_add(1, Ordering::SeqCst) + 1
}

/// Whether text search `ticket` is still the one wanted: no newer search, and no Stop, since.
pub fn text_current(ticket: u64) -> bool {
    TEXT_SEARCH.load(Ordering::SeqCst) == ticket
}

/// Why a text or Documents search couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    /// A newer search, or Stop, came first.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The folder to search isn't there. Holds its path as resolved.
    #[error(
        "{}",
        said(english!("Can't find “{path}”. Check the folder path and try again."), &[("path", .0.as_str())])
    )]
    NotFound(String),
    /// `rg.exe` was found but Windows couldn't start it.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", "ripgrep"), ("error", &.0.to_string())]))]
    StartRipgrep(io::Error),
    /// ripgrep started without a stdout pipe to read.
    #[error("{}", said(english!("Couldn't read what {name} printed."), &[("name", "ripgrep")]))]
    NoStdout,
    /// ripgrep started without a stderr pipe to read. Said as [`SearchError::NoStdout`] is: either way, ripgrep's
    /// output can't be read.
    #[error("{}", said(english!("Couldn't read what {name} printed."), &[("name", "ripgrep")]))]
    NoStderr,
    /// The thread that reads ripgrep's output couldn't be started.
    #[error("{}", said(english!("Windows couldn't start the search's thread: {error}"), &[("error", &.0.to_string())]))]
    Thread(io::Error),
    /// The folder path couldn't be resolved.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// `rg.exe` isn't next to the app.
    #[error(transparent)]
    NoRipgrep(#[from] proc::Missing),
    /// The query of a Documents search isn't a valid pattern.
    #[error(transparent)]
    Pattern(#[from] regex::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The folder a text search runs in (absolute, with %VARS% and ~ expanded), once it's known to be
/// there. Looking can take seconds on a sleeping share, so it's never done on the UI thread.
///
/// # Errors
///
/// When `path` can't be resolved or no folder is there ([`SearchError::NotFound`]).
pub fn text_folder(path: &str) -> Result<String, SearchError> {
    let folder = fsx::normalize_exact(path)?;
    // A server on its own is no folder on a disk: whether it's there shows once it says what it shares (`text_roots`).
    if server_alone(&folder).is_none() && std::fs::metadata(glint_win::text::exact_path(folder.as_ref())).is_err() {
        return Err(SearchError::NotFound(folder));
    }
    Ok(folder)
}

/// The folders that a text search of `folder` (from [`text_folder`]) reads: itself, or what a server on its own shares, less
/// the hidden shares unless `hidden` items are searched too, and the `exclusions`, unless `everything` is searched.
///
/// # Errors
///
/// When Windows doesn't sign in to the server or can't list what it shares.
fn text_roots(folder: &str, exclusions: &[String], hidden: bool, everything: bool) -> Result<Vec<String>, SearchError> {
    let exclusions = if everything { &[] } else { exclusions };
    let mut roots = Vec::new();
    if let Some(shared) = fsx::shares_at(folder, hidden || everything, exclusions) {
        roots.extend(shared?.iter().filter_map(|share| share.path.as_ref()).map(into_text));
    }
    // With no folder, ripgrep would read the one the app runs in. In a server that shares nothing it finds nothing.
    if roots.is_empty() {
        roots.push(folder.to_string());
    }
    Ok(roots)
}

/// Stops the text search and any Documents search. A search that is still starting finds [`text_current`] false and
/// doesn't run.
pub fn cancel_search(state: &State<'_, AppState>) {
    text_ticket();
    state.search.kill();
    doctext::cancel();
}

/// A text search as the window asks for it. ripgrep's arguments are built here from these, never passed
/// through (a flag like `--pre` would run a program).
#[derive(Debug)]
pub struct TextSearch {
    /// The text to find. It is a regular expression only when `matching.regex` is set, and may span lines.
    pub query: String,
    /// The folder to search, as typed. [`text_folder`] resolves it.
    pub path: String,
    /// Case, whole-word and regular-expression switches.
    pub matching: MatchOptions,
    /// Globs of files and folders to leave out. Ignored when `everything` is set.
    pub exclusions: Vec<String>,
    /// Hidden files and folders too, less the exclusions.
    pub hidden: bool,
    /// Searching again, skipping nothing: hidden files, what .gitignore files list and the exclusions too.
    pub everything: bool,
}

/// The arguments to ripgrep for `search` in `folders` (the search's, already resolved by [`text_folder`]), without the
/// program name. The query follows `--`, so it is never read as a flag.
pub fn rg_args(search: &TextSearch, folders: &[String]) -> Vec<String> {
    // --no-messages hides per-file errors (e.g. Access Denied); pattern errors still reach stderr.
    // The total result limit is enforced while reading (--max-count is per file).
    // --crlf: $ also ends a line before CRLF, as most files on Windows have them.
    let mut args: Vec<String> = ["--json", "--no-messages", "--stats", "--crlf"]
        .map(String::from)
        .into();
    let exact = search.matching.case_sensitive;
    let (case, pattern) = if search.matching.regex {
        let case = if exact { "--case-sensitive" } else { "--smart-case" };
        (case, search.query.clone())
    } else {
        // Smart case as well: a capital means just that letter. ripgrep would take the İ in the pattern of an i for one.
        let (case, pattern) = if exact || search.query.contains(char::is_uppercase) {
            ("--case-sensitive", regex::escape(&search.query))
        } else {
            ("--ignore-case", in_any_case(&search.query))
        };
        // Textareas normalize to \n but files may use \r\n, so literal searches match both.
        (case, pattern.replace('\n', r"\r?\n"))
    };
    args.push(case.into());
    if search.matching.whole_word {
        args.push("--word-regexp".into());
    }
    if search.query.contains('\n') {
        args.extend(["--multiline".into(), "--multiline-dotall".into()]);
    }
    if search.everything {
        args.extend(["--hidden".into(), "--no-ignore".into()]);
    } else {
        if search.hidden {
            args.push("--hidden".into());
        }
        for exclusion in &search.exclusions {
            args.extend(["--glob".into(), format!("!{exclusion}")]);
        }
    }
    // "--" so queries starting with "-" aren't parsed as flags.
    args.extend(["--".into(), pattern]);
    args.extend(folders.iter().cloned());
    args
}

/// Starts a text search; its results arrive as `search-event`s. Returns the folder as searched
/// (absolute, with %VARS% and ~ expanded), which the results show their paths relative to.
///
/// # Errors
///
/// When the folder isn't there, ripgrep can't be found or started, the search is replaced by a newer one, or the task
/// fails.
pub async fn run_ripgrep_batched(
    window: Window,
    request: TextSearch,
    search_id: String,
    max_results: Option<usize>,
    state: State<'_, AppState>,
) -> Result<String, SearchError> {
    let ticket = text_ticket();
    let search = state.search.clone();
    spawn_blocking(move || {
        let folder = text_folder(&request.path)?;
        let roots = text_roots(&folder, &request.exclusions, request.hidden, request.everything)?;
        let mut command = proc::tool("rg")?;
        command
            .args(rg_args(&request, &roots))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = proc::spawn_tool(&mut command).map_err(SearchError::StartRipgrep)?;
        stream_search(window, search_id, child, max_results, search, ticket)?;
        Ok(folder)
    })
    .await?
}

/// One line of ripgrep's JSON, as far as it's read.
#[derive(serde::Deserialize)]
struct RgLine {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: RgData,
}

#[derive(Default, serde::Deserialize)]
struct RgData {
    path: Option<RgText>,
    lines: Option<RgText>,
    line_number: Option<u64>,
    #[serde(default)]
    submatches: Vec<RgHit>,
    elapsed_total: Option<RgElapsed>,
}

/// Text ripgrep gives as `{"text": …}`, or as `{"bytes": …}` in base64 when it isn't UTF-8.
#[derive(serde::Deserialize)]
struct RgText {
    text: Option<String>,
    bytes: Option<String>,
}

#[derive(serde::Deserialize)]
struct RgHit {
    start: u64,
    end: u64,
}

#[derive(serde::Deserialize)]
struct RgElapsed {
    #[serde(default)]
    secs: u64,
    #[serde(default)]
    nanos: u64,
}

/// What one line of ripgrep's JSON says: a match (a long one cut around its first hit) or the summary. None for
/// the begin, end and context lines, and for anything that isn't ripgrep's JSON.
fn rg_said(line: &str) -> Option<TextSaid> {
    // Most lines are told apart without parsing them: the JSON starts with the type field, except ripgrep 15's
    // summary, which ends with it.
    if !line.starts_with(r#"{"type":"match""#) && !is_rg_summary(line) {
        return None;
    }
    let parsed: RgLine = serde_json::from_str(line).ok()?;
    match parsed.kind.as_str() {
        "match" => {
            let data = parsed.data;
            // Offsets that don't fit are dropped, not guessed.
            let hits: Vec<_> = data
                .submatches
                .iter()
                .filter_map(|h| Some((usize::try_from(h.start).ok()?, usize::try_from(h.end).ok()?)))
                .collect();
            let (text, hits) = match data.lines {
                Some(RgText {
                    text: None,
                    bytes: Some(bytes),
                }) => match older_line(&bytes, &hits) {
                    Some((text, hits)) => (Some(text), hits),
                    None => (None, hits),
                },
                lines => (lines.and_then(|l| l.text), hits),
            };
            let mut found = TextMatch {
                path: data.path.and_then(|p| p.text).unwrap_or_default(),
                text,
                line_number: data.line_number,
                first: hits.first().map(|&(start, end)| start..end),
                hits,
                label: None,
            };
            cut_long(&mut found);
            Some(TextSaid::Matches(vec![found]))
        }
        "summary" => Some(TextSaid::Summary {
            elapsed_ms: parsed
                .data
                .elapsed_total
                .map(|e| nearest_f64(e.secs) * 1000. + nearest_f64(e.nanos) / 1e6),
        }),
        _ => None,
    }
}

/// A line of a file in an older encoding, from its `bytes` in base64: its text, and where its `hits`, which ripgrep counts
/// in those bytes, are in that. None when it isn't text.
fn older_line(bytes: &str, hits: &[(usize, usize)]) -> Option<(String, Vec<(usize, usize)>)> {
    let bytes = textenc::from_base64(bytes.as_bytes())?;
    let line = textenc::decode(&bytes, false);
    if line.binary {
        return None;
    }
    let ends = hits.iter().flat_map(|&hit| <[usize; 2]>::from(hit));
    let ends = textenc::places_in_text(&bytes, line.encoding, ends)?;
    let hits = ends.as_chunks::<2>().0.iter().map(|&hit| hit.into());
    Some((line.text, hits.collect()))
}

/// ripgrep 15 writes the summary's fields in another order than the rest (`{"data":…,"type":"summary"}`).
fn is_rg_summary(line: &str) -> bool {
    line.starts_with(r#"{"type":"summary""#) || line.ends_with(r#""type":"summary"}"#)
}

/// The longest match line sent as ripgrep wrote it. Its JSON printer ignores --max-columns, so a hit in a
/// minified file or a one-line log would carry the whole line, megabytes of it, to the window.
const LONGEST_MATCH_LINE: usize = 4096;
/// A cut line keeps this much before its first hit, and this much after where the hit starts.
const CUT_BEFORE: usize = 200;
const CUT_AFTER: usize = 1000;

/// A match whose line is longer than `LONGEST_MATCH_LINE`, cut to a window around its first hit ("…" marks each
/// cut end), with the hits' offsets moved to match and those outside dropped.
fn cut_long(found: &mut TextMatch) {
    let Some(text) = found.text.as_deref().filter(|text| text.len() > LONGEST_MATCH_LINE) else {
        return;
    };
    let first = found.hits.first().map_or(0, |&(start, _)| start).min(text.len());
    let from = text.floor_char_boundary(first.saturating_sub(CUT_BEFORE));
    let to = text.floor_char_boundary(first.saturating_add(CUT_AFTER));
    let head = if from > 0 { "…" } else { "" };
    let tail = if to < text.len() { "…" } else { "" };
    let shown = format!("{head}{}{tail}", text.cut(from..to));
    found.hits.retain_mut(|(start, end)| {
        if *start < from || *end > to {
            return false;
        }
        (*start, *end) = (*start - from + head.len(), *end - from + head.len());
        true
    });
    found.text = Some(shown);
}

/// A Documents search: PDFs', Office's, OpenDocument's and EPUBs' text, read by worker processes (doctext.rs).
/// Its matches arrive as `Event::Search`es, each with a label ("p. 3"), then a summary and the end. Returns the
/// folder as searched.
///
/// # Errors
///
/// When the folder isn't there, the query isn't a valid pattern, or the search is replaced by a newer one.
pub async fn run_doc_search(
    window: Window,
    request: doctext::DocSearch,
    search_id: String,
    max_results: Option<usize>,
    state: State<'_, AppState>,
) -> Result<String, SearchError> {
    let ticket = text_ticket();
    let search = state.search.clone();
    spawn_blocking(move || doc_search(window, request, search_id, max_results, &search, ticket)).await?
}

/// Searches the documents below the request's folder, on the calling thread; the folder as searched.
///
/// # Errors
///
/// When the folder isn't there, the query isn't a valid pattern, or the search is replaced by a newer one
/// ([`SearchError::Cancelled`]).
pub fn doc_search(
    window: Window,
    request: doctext::DocSearch,
    search_id: String,
    max_results: Option<usize>,
    search: &Slot,
    ticket: u64,
) -> Result<String, SearchError> {
    let folder = text_folder(&request.path)?;
    let roots = text_roots(&folder, &request.exclusions, request.hidden, request.everything)?;
    let pattern = doctext::pattern(&request)?;
    if !text_current(ticket) {
        return Err(SearchError::Cancelled);
    }
    search.kill();
    let run = doctext::begin();
    let max = match max_results {
        Some(0) | None => usize::MAX,
        Some(n) => n,
    };
    spawn_named("glint-documents", move || {
        let emit = |said: TextSaid| {
            window.emit(host::Event::Search(SearchEvent {
                id: search_id.clone(),
                said,
            }));
        };
        doctext::search(run, &roots, &request, &pattern, max, emit);
        emit(TextSaid::Finished);
    })
    .map_err(SearchError::Thread)?;
    Ok(folder)
}

/// Sends what ripgrep finds to the window as `Event::Search`es: its matches in batches, until it ends or
/// `max_results` matches came, then its summary, any error it gave, and the end. The search replaces the one
/// before, and Documents' run, unless a newer one (or Stop) came while it started: then it's stopped instead.
///
/// # Errors
///
/// When ripgrep's output can't be taken, or a newer search (or Stop) came while it started
/// ([`SearchError::Cancelled`]).
pub fn stream_search(
    window: Window,
    search_id: String,
    mut child: std::process::Child,
    max_results: Option<usize>,
    search: Slot,
    ticket: u64,
) -> Result<(), SearchError> {
    let stdout = child.stdout.take().ok_or(SearchError::NoStdout)?;
    let mut stderr = child.stderr.take().ok_or(SearchError::NoStderr)?;
    // Replaces (and stops) any search still running.
    let pid = search
        .replace_if(child, || text_current(ticket))
        .ok_or(SearchError::Cancelled)?;
    doctext::cancel();

    // Drain stderr on its own thread so a chatty search can never block stdout.
    let stopper = search.clone();
    let stderr_reader = spawn_named("glint-search-errors", move || {
        let mut text = String::new();
        fsx::unreported(stderr.read_to_string(&mut text), fsx::Unreported::ChildMessages);
        text
    })
    .map_err(|e| {
        stopper.kill();
        SearchError::Thread(e)
    })?;

    spawn_named("glint-search", move || {
        let emit = |said: TextSaid| {
            window.emit(host::Event::Search(SearchEvent {
                id: search_id.clone(),
                said,
            }));
        };
        let reader = BufReader::new(stdout);
        let mut batch: Vec<TextMatch> = Vec::new();
        let mut last_emit = Instant::now();
        let mut total_matches = 0;
        let limit = match max_results {
            Some(0) | None => usize::MAX,
            Some(n) => n,
        };
        for line in reader.lines() {
            let Ok(line) = line else { break };
            match rg_said(&line) {
                Some(TextSaid::Matches(mut found)) => {
                    total_matches += found.len();
                    batch.append(&mut found);
                }
                // The summary comes after every match it counts.
                Some(said) => {
                    if !batch.is_empty() {
                        emit(TextSaid::Matches(std::mem::take(&mut batch)));
                    }
                    emit(said);
                }
                None => continue,
            }
            if !batch.is_empty() && (batch.len() >= 1000 || last_emit.elapsed() >= Duration::from_millis(50)) {
                emit(TextSaid::Matches(std::mem::take(&mut batch)));
                last_emit = Instant::now();
            }
            if total_matches >= limit {
                // Limit reached: kill this search — but not a newer one that already replaced it.
                search.kill_if(pid);
                break;
            }
        }
        if !batch.is_empty() {
            emit(TextSaid::Matches(batch));
        }

        // Surface real failures (e.g. an invalid regex); per-file errors are silenced by --no-messages.
        let errors = stderr_reader.join().unwrap_or_default();
        let _ = search.finish(pid);
        if total_matches == 0 && !errors.trim().is_empty() {
            emit(TextSaid::Error(errors.trim().to_string()));
        }
        emit(TextSaid::Finished);
    })
    .map_err(|e| {
        stopper.kill();
        SearchError::Thread(e)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn match_line(text: &str, hits: &[(usize, usize)]) -> String {
        let submatches: Vec<serde_json::Value> = hits
            .iter()
            .map(|(s, e)| serde_json::json!({"match": {"text": text.cut(*s..*e)}, "start": s, "end": e}))
            .collect();
        format!(
            r#"{{"type":"match","data":{}}}"#,
            serde_json::json!({"path": {"text": "C:\\a.min.js"}, "lines": {"text": text}, "line_number": 1, "submatches": submatches})
        )
    }

    fn one_match(said: Option<TextSaid>) -> TextMatch {
        match said {
            Some(TextSaid::Matches(mut found)) if found.len() == 1 => found.remove(0),
            other => panic!("one match: {other:?}"),
        }
    }

    #[test]
    fn a_newer_ticket_makes_an_older_one_stale() {
        // Other tests may take tickets meanwhile, so only what a newer ticket guarantees is checked.
        let older = text_ticket();
        let newer = text_ticket();
        assert!(newer > older);
        assert!(!text_current(older));
    }

    const FOLDER: &str = r"C:\Work";

    /// A request with nothing but its query set: the folder it searches, the default switches, no
    /// exclusions.
    fn asked(query: &str) -> TextSearch {
        TextSearch {
            query: query.into(),
            path: FOLDER.into(),
            matching: MatchOptions::default(),
            exclusions: Vec::new(),
            hidden: false,
            everything: false,
        }
    }

    fn args(search: &TextSearch) -> Vec<String> {
        rg_args(search, &[FOLDER.into()])
    }

    /// The arguments `rg_args` makes: the fixed head, `middle`, then `--`, the pattern and the folder.
    fn expected(middle: &[&str], pattern: &str, folder: &str) -> Vec<String> {
        ["--json", "--no-messages", "--stats", "--crlf"]
            .into_iter()
            .chain(middle.iter().copied())
            .chain(["--", pattern, folder])
            .map(String::from)
            .collect()
    }

    /// Every argument is the whole vector: the flags the switches choose, the query escaped where it
    /// must be, the exclusions as globs, and the query and folder last, after `--`.
    #[test]
    fn ripgreps_arguments_follow_the_switches_and_the_query_goes_after_a_dash_dash() {
        // A query that starts with a dash would be a flag without the `--`.
        assert_eq!(args(&asked("-rf")), expected(&["--ignore-case"], r"\-rf", FOLDER));
        // Case is smart unless asked for, and a literal has its regex characters escaped.
        assert_eq!(
            args(&asked("Q3 (new)")),
            expected(&["--case-sensitive"], r"Q3 \(new\)", FOLDER)
        );
        let mut literal = asked("report");
        literal.matching.case_sensitive = true;
        assert_eq!(args(&literal), expected(&["--case-sensitive"], "report", FOLDER));
        // A regex is passed as written, and a whole word asks ripgrep for it.
        let mut regex = asked(r"^fn \w+");
        regex.matching.regex = true;
        assert_eq!(args(&regex), expected(&["--smart-case"], r"^fn \w+", FOLDER));
        let mut whole = asked("cat");
        whole.matching.whole_word = true;
        assert_eq!(
            args(&whole),
            expected(&["--ignore-case", "--word-regexp"], "cat", FOLDER)
        );
        // A query over lines is multiline, and the newline of a literal one matches either line end.
        assert_eq!(
            args(&asked("a.b*\nc")),
            expected(
                &["--ignore-case", "--multiline", "--multiline-dotall"],
                r"a\.b\*\r?\nc",
                FOLDER
            )
        );
        let mut over_lines = asked("a.*\nb");
        over_lines.matching.regex = true;
        assert_eq!(
            args(&over_lines),
            expected(&["--smart-case", "--multiline", "--multiline-dotall"], "a.*\nb", FOLDER)
        );
        // Exclusions are globs to leave out, unless everything is searched.
        let mut excluded = asked("needle");
        excluded.exclusions = vec!["*.log".into(), "build".into()];
        assert_eq!(
            args(&excluded),
            expected(
                &["--ignore-case", "--glob", "!*.log", "--glob", "!build"],
                "needle",
                FOLDER
            )
        );
        // Hidden files are read where hidden items are shown, and what is excluded still stays out.
        let mut hidden = asked("needle");
        hidden.exclusions = vec![".git".into()];
        hidden.hidden = true;
        assert_eq!(
            args(&hidden),
            expected(&["--ignore-case", "--hidden", "--glob", "!.git"], "needle", FOLDER)
        );
        let mut all = asked("needle");
        all.exclusions = vec!["*.log".into()];
        all.everything = true;
        assert_eq!(
            args(&all),
            expected(&["--ignore-case", "--hidden", "--no-ignore"], "needle", FOLDER)
        );
    }

    /// Checks what each search marks in `lines`: ripgrep in a file of them, and the search in documents.
    fn each_marks(name: &str, lines: &[&str], searches: &[(TextSearch, &[&str])]) {
        let folder = Scratch::new(name);
        std::fs::write(folder.path().join("a.txt"), lines.join("\r\n")).unwrap();
        for &(ref search, marked) in searches {
            let args = rg_args(search, &[into_text(folder.path())]);
            let output = proc::tool("rg").unwrap().args(args).output().unwrap();
            let said = String::from_utf8(output.stdout).unwrap();
            let in_files: Vec<String> = said
                .lines()
                .filter(|line| !is_rg_summary(line))
                .filter_map(rg_said)
                .flat_map(|said| {
                    let found = one_match(Some(said));
                    let text = found.text.unwrap();
                    found
                        .hits
                        .into_iter()
                        .map(move |(start, end)| text.cut(start..end).to_string())
                })
                .collect();
            assert_eq!(in_files, marked, "in files: {search:?}");
            let pattern = doctext::pattern(&doctext::DocSearch {
                query: search.query.clone(),
                path: search.path.clone(),
                matching: search.matching,
                exclusions: Vec::new(),
                hidden: false,
                everything: false,
                ocr: false,
            })
            .unwrap();
            let in_documents = lines
                .iter()
                .flat_map(|line| pattern.find_iter(line))
                .map(|hit| hit.as_str());
            assert_eq!(in_documents.collect::<Vec<_>>(), marked, "in documents: {search:?}");
        }
    }

    #[test]
    fn an_i_is_found_in_files_and_in_documents_with_or_without_its_dot() {
        let asked = |query, case_sensitive, whole_word, regex| TextSearch {
            matching: MatchOptions {
                case_sensitive,
                whole_word,
                regex,
            },
            ..asked(query)
        };
        each_marks(
            "inside-dotted-i",
            &[
                "İstanbul",
                "I\u{307}stanbul",
                "ISTANBUL",
                "ıstanbul",
                "Işık",
                "IŞIK",
                "ALI\u{307} geldi",
                "Alize",
            ],
            &[
                (
                    asked("istanbul", false, false, false),
                    &["İstanbul", "I\u{307}stanbul", "ISTANBUL", "ıstanbul"],
                ),
                (asked("ışık", false, false, false), &["Işık", "IŞIK"]),
                // A word ends after the dot of its i.
                (asked("ali", false, true, false), &["ALI\u{307}"]),
                // A letter whose case counts is just that one, and a regular expression is taken as it's written.
                (asked("İstanbul", false, false, false), &["İstanbul"]),
                (asked("istanbul", true, false, false), &[]),
                (asked("istanb.l", false, false, true), &["ISTANBUL"]),
            ],
        );
    }

    #[test]
    fn documents_ignore_the_case_of_a_regular_expression_as_ripgrep_does() {
        let regex = |query| {
            let mut search = asked(query);
            search.matching.regex = true;
            search
        };
        each_marks(
            "inside-smart-case",
            &[
                "GLINT rocks",
                "glint rocks",
                "ABC",
                "abc",
                "ABC-1",
                "abc-1",
                r"C:\Windows",
                r"c:\windows",
            ],
            &[
                (regex(r"glint\W"), &["GLINT ", "glint "]),
                (regex(r"\S+t\pZ"), &["GLINT ", "glint "]),
                (regex(r"(?<Name>gl\p{L}+)[\xA0 ]"), &["GLINT ", "glint "]),
                // The case that a class is about counts only when there is nothing else to find.
                (regex(r"^\p{Lu}{3}$"), &["ABC"]),
                (regex("^[[:upper:]]{3}$"), &["ABC"]),
                (regex(r"\p{Lu}{3}-\d"), &["ABC-1", "abc-1"]),
                // A capital to find means just that letter, also after a `\` that is one to find itself.
                (regex(r":\\Windows"), &[r":\Windows"]),
                (regex("[G]lint"), &[]),
            ],
        );
    }

    #[test]
    fn a_server_on_its_own_is_searched_through_what_it_shares() {
        assert_eq!(text_roots(FOLDER, &[], false, false).unwrap(), [FOLDER]);
        let several = [r"\\nas\films", r"\\nas\music"].map(String::from);
        assert!(rg_args(&asked("needle"), &several).ends_with(&[
            "needle".into(),
            several[0].clone(),
            several[1].clone()
        ]));
        // One that isn't there says so when it's asked what it shares.
        let missing = r"\\no such server.invalid";
        assert_eq!(text_folder(missing).unwrap(), missing);
        assert!(matches!(
            text_roots(missing, &[], false, false),
            Err(SearchError::Fsx(_))
        ));
        // This PC's own shares (where its Server service runs): the administrative ones, which are hidden.
        let local = r"\\localhost";
        let Ok(roots) = text_roots(local, &["C$".into()], false, true) else {
            return;
        };
        assert!(
            roots.iter().any(|root| root == r"\\localhost\C$"),
            "nothing is left out: {roots:?}"
        );
        let roots = text_roots(local, &[], false, false).unwrap();
        assert!(
            !roots.iter().any(|root| root.ends_with('$')) && !roots.is_empty(),
            "{roots:?}"
        );
    }

    #[test]
    fn ripgreps_matches_and_summary_are_read_and_the_rest_is_skipped() {
        assert_eq!(rg_said(r#"{"type":"begin","data":{}}"#), None);
        assert_eq!(rg_said(r#"{"type":"end","data":{}}"#), None);
        assert_eq!(rg_said(""), None);
        assert_eq!(rg_said("not json"), None);
        let found = one_match(rg_said(&match_line("    the needle is here\n", &[(8, 14)])));
        assert_eq!(
            found,
            TextMatch {
                path: "C:\\a.min.js".into(),
                text: Some("    the needle is here\n".into()),
                line_number: Some(1),
                hits: vec![(8, 14)],
                first: Some(8..14),
                label: None
            }
        );
        assert_eq!(
            rg_said(r#"{"type":"summary","data":{"elapsed_total":{"secs":1,"nanos":500000000}}}"#),
            Some(TextSaid::Summary {
                elapsed_ms: Some(1500.)
            })
        );
        // ripgrep 15 writes the summary with its type last.
        assert_eq!(
            rg_said(r#"{"data":{"elapsed_total":{"secs":2,"nanos":0}},"type":"summary"}"#),
            Some(TextSaid::Summary {
                elapsed_ms: Some(2000.)
            })
        );
        // A line that isn't text has none, and still counts.
        let bytes = one_match(rg_said(
            r#"{"type":"match","data":{"path":{"text":"C:\\b.bin"},"lines":{"bytes":"/wA="},"line_number":3,"submatches":[]}}"#,
        ));
        assert_eq!((bytes.text, bytes.line_number), (None, Some(3)));
    }

    /// Such a line was listed as its number alone.
    #[test]
    fn a_line_in_an_older_encoding_is_read_and_its_hits_are_where_they_were() {
        // "Größe und Maß der Straße, TODO: prüfen, TODO" in Windows-1252, whose letters are a byte each.
        let bytes = "R3L232UgdW5kIE1h3yBkZXIgU3RyYd9lLCBUT0RPOiBwcvxmZW4sIFRPRE8=";
        let line = format!(
            r#"{{"type":"match","data":{{"path":{{"text":"C:\\a.c"}},"lines":{{"bytes":"{bytes}"}},"line_number":7,"submatches":[{{"start":26,"end":30}},{{"start":40,"end":44}}]}}}}"#
        );
        let found = one_match(rg_said(&line));
        let text = found.text.as_deref().unwrap();
        assert!(text.starts_with("Gr") && text.ends_with("fen, TODO"), "{text}");
        assert!(!text.contains(char::REPLACEMENT_CHARACTER), "{text}");
        let hits = found.hits.iter().map(|&(start, end)| text.cut(start..end));
        assert_eq!(hits.collect::<Vec<_>>(), ["TODO", "TODO"]);
        assert_eq!(
            text.cut(found.first.expect("a hit")),
            "TODO",
            "it is in the text, not in the bytes"
        );
        assert_eq!(found.line_number, Some(7));
    }

    #[test]
    fn a_long_match_line_is_cut_around_its_first_hit() {
        let text = format!("{}needle{}é{}", "x".repeat(5000), "y".repeat(500), "z".repeat(5000));
        let at = 5000;
        let far = text.len() - 10;
        let found = one_match(rg_said(&match_line(&text, &[(at, at + 6), (far, far + 4)])));
        let shown = found.text.as_deref().unwrap();
        assert!(shown.len() < LONGEST_MATCH_LINE);
        assert!(shown.starts_with('…') && shown.ends_with('…'));
        assert_eq!(found.hits.len(), 1, "a hit outside what's kept is dropped");
        let (start, end) = found.hits[0];
        assert_eq!(shown.cut(start..end), "needle");
        assert_eq!(
            found.first,
            Some(at..at + 6),
            "where it is in the line, all of which isn't sent"
        );
        assert_eq!(found.line_number, Some(1));
    }

    /// Why a search inside files failed is said in the interface's language; the path and Windows' words go in as
    /// they are, and a stop keeps its plain word, which the window says in its own.
    #[test]
    fn why_a_search_in_files_failed_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                SearchError::NotFound(r"C:\Gone".into()),
                SearchError::StartRipgrep(io::Error::other("Access is denied.")),
                SearchError::NoStdout,
                SearchError::NoStderr,
                SearchError::Thread(io::Error::other("Not enough memory resources are available.")),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[0].contains(r"“C:\Gone”"), "{}", said[0]);
        assert_eq!(
            speaking(Language::Pseudo, || SearchError::Cancelled.to_string()),
            "cancelled"
        );
    }
}
