//! Finding by name with Everything. It is asked for the words and the folder alone; what comes is held against the whole
//! query here, by the rules that Glint's own index has.

use super::pipe::{Door, Line};
use super::wire::{Hit, Property};
use super::{Failure, is_loaded, is_wanted, real_path};
use crate::fsx::{Entry, stat};
use crate::host::async_runtime::block_on;
use glint_index::query::{Excludes, NameMatcher, is_hidden};
use glint_model::paths::into_text;
use glint_query::{Filters, Item, Kind, Query, TimeUnit, age_secs, fold, is_path_term, parse};
use glint_win::time;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::timeout;

/// How often a search looks whether anybody still waits for it.
const TICK: Duration = Duration::from_millis(30);

/// How many times the wanted number of results are kept while the best are looked for. Some turn out to be hidden, which
/// is only looked up at the end.
const SPARE: usize = 4;

/// What Everything answered: the folders that it doesn't know, which others search, and whether it found more than were
/// wanted.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answered {
    pub(crate) skipped: Vec<String>,
    pub(crate) limited: bool,
}

/// What is wanted of a search besides the query.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wanted<'a> {
    /// Hidden items too.
    pub(crate) hidden: bool,
    /// Names or paths to leave out, with all that is in them.
    pub(crate) exclude: &'a [String],
    /// The most results. `None` for all.
    pub(crate) most: Option<usize>,
    /// The best ones, best first, instead of the first ones.
    pub(crate) best: bool,
}

/// How a search asks Everything: [`search`], or what a test puts in its place.
pub(crate) type Search = fn(
    &[String],
    &str,
    Wanted<'_>,
    &AtomicBool,
    &mut dyn FnMut(&[String]),
    &mut dyn FnMut(Entry),
) -> Result<Option<Answered>, Failure>;

/// Searches those of `roots` that Everything knows, while Settings wants it asked. `begin` is told which it doesn't know
/// before the first `push`. `None` when it knows none of them, can't be asked, or can't answer such a query: then nothing
/// was begun.
///
/// # Errors
///
/// When it stops in the middle: what was found until then isn't all there is.
pub(crate) fn search(
    roots: &[String],
    query: &str,
    wanted: Wanted<'_>,
    stop: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<Answered>, Failure> {
    if !is_wanted() {
        return Ok(None);
    }
    search_behind(&Door::of_this_session(), roots, query, wanted, stop, begin, push)
}

/// [`search`], with the Everything behind `door`.
///
/// # Errors
///
/// As [`search`].
pub(super) fn search_behind(
    door: &Door,
    roots: &[String],
    query: &str,
    wanted: Wanted<'_>,
    stop: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<Answered>, Failure> {
    // Tags and comments are Glint's own.
    let Some(query) = parse(query).ok().filter(|query| query.filters.marks().is_empty()) else {
        return Ok(None);
    };
    let running = async {
        // Whatever fails before it begins leaves all of it to others.
        let Ok(Some((line, known, skipped))) = plan(door, roots).await else {
            return Ok(None);
        };
        begin(&skipped);
        let mut sieve = Sieve::new(&known, &query, wanted);
        let text = asked(&known, &query);
        let limited = sieve.fill(line, &text, push).await?;
        Ok(Some(Answered { skipped, limited }))
    };
    // Whoever stopped it doesn't wait for how it ends.
    block_on(unless(stop, running)).unwrap_or(Ok(None))
}

/// What comes of `work`, or `None` once `stop` is set, which drops it with its line.
async fn unless<A>(stop: &AtomicBool, work: impl Future<Output = A>) -> Option<A> {
    let mut work = pin!(work);
    while !stop.load(Ordering::SeqCst) {
        if let Ok(done) = timeout(TICK, work.as_mut()).await {
            return Some(done);
        }
    }
    None
}

/// A folder to search.
#[derive(Debug)]
struct Root {
    /// As it was given, without a separator behind it.
    given: String,
    /// The path that it really has, which the results begin with, without a separator too.
    real: String,
}

/// A line to Everything, the folders it knows and the ones it doesn't. `None` when it knows none, or still reads its index.
///
/// # Errors
///
/// When it can't be asked.
async fn plan(door: &Door, roots: &[String]) -> Result<Option<(Line, Vec<Root>, Vec<String>)>, Failure> {
    let mut line = door.open().await?;
    if !is_loaded(&mut line).await? {
        return Ok(None);
    }
    let (mut known, mut skipped) = (Vec::new(), Vec::new());
    for root in roots {
        let bare = |path: &str| path.trim_end_matches(['\\', '/']).to_owned();
        match real_path(root) {
            Some(real) if line.attributes_of(&real).await?.is_some() => known.push(Root {
                given: bare(root),
                real: bare(&real),
            }),
            _ => skipped.push(root.clone()),
        }
    }
    Ok((!known.is_empty()).then_some((line, known, skipped)))
}

/// The search as Everything reads one: below one of `roots`, and with the letters of each word in it. It finds more than
/// the query wants, never less.
fn asked(roots: &[Root], query: &Query) -> String {
    let quoted = |text: &str| format!("\"{text}\"");
    let below: Vec<String> = roots
        .iter()
        .map(|root| format!("path:{}", quoted(&format!("{}\\", root.real))))
        .collect();
    let mut asked = vec![match below.as_slice() {
        [one] => one.clone(),
        several => format!("<{}>", several.join("|")),
    }];
    match (query.filters.keeps(Kind::File), query.filters.keeps(Kind::Folder)) {
        (true, false) => asked.push("file:".into()),
        (false, true) => asked.push("folder:".into()),
        _ => {}
    }
    let exts = query.filters.exts();
    if !exts.is_empty() && exts.iter().all(|ext| ext.chars().all(|c| c.is_ascii_alphanumeric())) {
        asked.push(format!("ext:{}", exts.join(";")));
    }
    for term in &query.names {
        let key = if is_path_term(term) { "path:" } else { "" };
        // `path:` itself and a drive's letter aren't pieces of a path.
        let words = term.rsplit(':').next().unwrap_or(term);
        // Whatever could mean something else to Everything only parts the letters around it.
        for piece in words.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))) {
            if piece.chars().any(char::is_alphanumeric) && !has_odd_i(piece) {
                asked.push(format!("{key}{}", quoted(piece)));
            }
        }
    }
    asked.join(" ")
}

/// Whether `piece` has an i that is the same letter to Glint as another one, which Everything may tell apart: i and ı,
/// I and İ.
fn has_odd_i(piece: &str) -> bool {
    piece.contains(['ı', 'İ', '\u{307}'])
}

/// Holds what comes against the query.
struct Sieve<'a> {
    roots: &'a [Root],
    filters: &'a Filters,
    matcher: NameMatcher,
    /// The word that names are ranked by ([`rank`]).
    word: String,
    excludes: Excludes,
    wanted: Wanted<'a>,
    /// Now, in milliseconds since 1970.
    now: i64,
    /// Whether what is in a folder is left out: the ones asked about so far, by their real paths.
    left_out: HashMap<String, bool>,
}

/// A result that passed, with its place among the others when the best are wanted.
struct Passed {
    rank: (u32, usize),
    entry: Entry,
    /// Whether it is still to be looked up if it is hidden.
    unsure: bool,
}

impl<'a> Sieve<'a> {
    fn new(roots: &'a [Root], query: &'a Query, wanted: Wanted<'a>) -> Self {
        let word = query.names.first().map(|word| {
            let last = word.rsplit(['\\', '/', ':']).find(|part| !part.is_empty());
            fold(last.unwrap_or(word)).replace(['*', '?', '"'], "")
        });
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            roots,
            filters: &query.filters,
            matcher: NameMatcher::from_terms(query.names.clone()),
            word: word.unwrap_or_default(),
            excludes: Excludes::new(wanted.exclude),
            wanted,
            now: i64::try_from(now.as_millis()).unwrap_or(i64::MAX),
            left_out: HashMap::new(),
        }
    }

    /// Searches for `text` and pushes what passes. Whether there was more than is wanted.
    ///
    /// # Errors
    ///
    /// When Everything stops in the middle.
    async fn fill(&mut self, mut line: Line, text: &str, push: &mut dyn FnMut(Entry)) -> Result<bool, Failure> {
        let mut properties = vec![Property::Path];
        // What it hasn't in its index it would read from the disk, one file after another, before it answers.
        for property in [Property::Size, Property::Modified, Property::Attributes] {
            if line.has(property).await? {
                properties.push(property);
            }
        }
        let most = self.wanted.most.filter(|&most| most > 0).unwrap_or(usize::MAX);
        let mut results = line.search(text, properties).await?;
        if self.wanted.best {
            let keep = most.saturating_mul(SPARE);
            let (mut best, mut limited) = (Vec::new(), false);
            while let Some(hits) = results.next().await? {
                best.extend(hits.iter().filter_map(|hit| self.pass(hit)));
                if best.len() / 2 >= keep {
                    best.select_nth_unstable_by_key(keep, |passed: &Passed| passed.rank);
                    best.truncate(keep);
                    limited = true;
                }
            }
            best.sort_by_key(|passed| passed.rank);
            let mut shown = best.into_iter().filter_map(|passed| self.settle(passed));
            shown.by_ref().take(most).for_each(&mut *push);
            return Ok(limited || shown.next().is_some());
        }
        let mut count = 0;
        while let Some(hits) = results.next().await? {
            for hit in hits {
                let Some(entry) = self.pass(&hit).and_then(|passed| self.settle(passed)) else {
                    continue;
                };
                if count == most {
                    return Ok(true);
                }
                count += 1;
                push(entry);
            }
        }
        Ok(false)
    }

    /// `hit` as an entry, if it is one: a path below one of the folders, with a name and in a place that the query wants.
    fn pass(&mut self, hit: &Hit) -> Option<Passed> {
        let path = hit.path.to_str().map_or_else(|| into_text(&hit.path), str::to_owned);
        let (root, below) = self
            .roots
            .iter()
            .find_map(|root| Some((root, below(&root.real, &path)?)))?;
        let name = below.rsplit('\\').next()?;
        let folded = (!name.is_ascii()).then(|| fold(name));
        let folded = folded.as_deref().map(str::as_bytes);
        let given = format!("{}\\{below}", root.given);
        let whole = (self.matcher.has_paths() && !given.is_ascii()).then(|| fold(&given));
        let modified = hit.modified.and_then(time::unix_ms);
        let mut entry = Entry {
            name: Path::new(&hit.path).file_name()?.to_owned(),
            path: Some(match hit.path.to_str() {
                Some(_) => PathBuf::from(&given),
                // It can't be written as text, so its bytes stay as they are.
                None => PathBuf::from(hit.path.clone()),
            }),
            dir: hit.dir,
            size: hit.size.filter(|_| !hit.dir).unwrap_or_default(),
            modified: modified.unwrap_or_default(),
            attrs: hit.attrs.unwrap_or_default(),
            ..Entry::default()
        };
        if !self
            .matcher
            .matches_in(name.as_bytes(), folded, whole.as_deref().unwrap_or(&given).as_bytes())
        {
            return None;
        }
        let is_untold = (hit.size.is_none() && !hit.dir) || modified.is_none();
        let unsure = hit.attrs.is_none() && !is_untold;
        if is_untold {
            // What Everything doesn't know of it, the disk does.
            let there = stat(entry.path.as_deref()?)?;
            (entry.dir, entry.size, entry.modified, entry.attrs) = (there.dir, there.size, there.modified, there.attrs);
        }
        let fits = self.filters.accepts(Item {
            name: name.as_bytes(),
            folded,
            kind: Kind::of_dir(entry.dir),
            size: if entry.dir { hit.size } else { Some(entry.size) },
            age_secs: age_secs(self.now, entry.modified, TimeUnit::Millis),
        });
        let is_out = self.excludes.name(name.as_bytes(), folded)
            || (self.excludes.has_paths() && self.excludes.path(below))
            || (!self.wanted.hidden && is_hidden(entry.attrs, name.as_bytes()))
            || !fits;
        let before = below.len() - name.len();
        if is_out || self.is_left_out(&root.real, below.get(..before)?.trim_end_matches('\\')) {
            return None;
        }
        let rank = (rank(name, &self.word), given.len());
        Some(Passed { rank, entry, unsure })
    }

    /// The entry, unless it turns out to be hidden.
    fn settle(&self, passed: Passed) -> Option<Entry> {
        let Passed { mut entry, unsure, .. } = passed;
        if unsure {
            let there = stat(entry.path.as_deref()?)?;
            entry.attrs = there.attrs;
            if !self.wanted.hidden && is_hidden(there.attrs, entry.name.as_encoded_bytes()) {
                return None;
            }
        }
        Some(entry)
    }

    /// Whether what is in the folder `below` the folder at `real` is left out: it is excluded, or hidden where hidden items
    /// aren't wanted, or it is in one that is. The folder that is searched isn't asked about, whatever it is.
    fn is_left_out(&mut self, real: &str, below: &str) -> bool {
        if below.is_empty() {
            return false;
        }
        let path = format!("{real}\\{below}");
        if let Some(&known) = self.left_out.get(&path) {
            return known;
        }
        let (above, name) = below.rsplit_once('\\').unwrap_or(("", below));
        let folded = (!name.is_ascii()).then(|| fold(name));
        let is_out = self.is_left_out(real, above)
            || self
                .excludes
                .name(name.as_bytes(), folded.as_deref().map(str::as_bytes))
            || (self.excludes.has_paths() && self.excludes.path(below))
            || (!self.wanted.hidden
                && (is_hidden(0, name.as_bytes())
                    || stat(Path::new(&path)).is_none_or(|there| is_hidden(there.attrs, name.as_bytes()))));
        self.left_out.insert(path, is_out);
        is_out
    }
}

/// What of `path` is below the folder at `real`, if it is: names that Windows allows, one after another.
fn below<'p>(real: &str, path: &'p str) -> Option<&'p str> {
    let (start, rest) = path.split_at_checked(real.len())?;
    let below = rest.strip_prefix('\\').filter(|_| fold(start) == fold(real))?;
    let is_name = |name: &str| {
        !matches!(name, "" | "." | "..")
            && !name.contains(['/', ':', '"', '<', '>', '|', '?', '*'])
            && !name.contains('\0')
    };
    below.split('\\').all(is_name).then_some(below)
}

/// How well `name` fits the typed `word`, as Glint's index has it: 0 when it is the name, or all of it before the last dot,
/// 1 when the name begins with it, 2 when a part of the name does, else 3.
fn rank(name: &str, word: &str) -> u32 {
    let name = fold(name);
    if word.is_empty() || name == word || name.rsplit_once('.').is_some_and(|(stem, _)| stem == word) {
        return 0;
    }
    if name.starts_with(word) {
        return 1;
    }
    let is_part = |(at, _): (usize, &str)| {
        name.get(..at)
            .is_some_and(|before| before.ends_with([' ', '.', '_', '-']))
    };
    if name.match_indices(word).any(is_part) { 2 } else { 3 }
}

#[cfg(test)]
mod tests;
