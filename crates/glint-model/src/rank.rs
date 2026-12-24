//! Ranking for Ctrl+K and search: fuzzy matching of typed letters, close matches for typos, and
//! frecency (how often and how recently a folder was opened).
//!
//! Strings are walked as `char`s, never by UTF-16 indices. The highlight positions `fuzzy_indices`
//! returns are UTF-8 byte offsets into the text, ready for GPUI text runs.

use crate::num::nearest_f64;
use crate::text::{is_rtl_letter, is_space, is_wide_letter};

/// How often and how recently a folder was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    /// How many times it was opened.
    pub count: u64,
    /// When it was last open, in Unix milliseconds: as it was left, or as it was opened while it still is.
    pub last: i64,
}

/// Reads a saved visit field by field. A field of the wrong type, or a missing one, keeps its default and
/// doesn't affect the others.
impl<'de> serde::Deserialize<'de> for Visit {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let mut out = Visit::default();
        if let serde_json::Value::Object(mut map) = value {
            if let Some(parsed) = map.remove("count").and_then(|v| serde_json::from_value(v).ok()) {
                out.count = parsed;
            }
            if let Some(parsed) = map.remove("last").and_then(|v| serde_json::from_value(v).ok()) {
                out.last = parsed;
            }
        }
        Ok(out)
    }
}

const HOUR: i64 = 3_600_000;

/// zoxide-style rank: the number of visits, weighted by how recent the last one was.
/// `now` is the current time in Unix milliseconds.
#[must_use]
pub fn frecency(visit: &Visit, now: i64) -> f64 {
    let age = now.saturating_sub(visit.last);
    let weight = if age < HOUR {
        4.0
    } else if age < 24 * HOUR {
        2.0
    } else if age < 7 * 24 * HOUR {
        0.5
    } else {
        0.25
    };
    nearest_f64(visit.count) * weight
}

/// The query as it is matched: lowercase, with every space removed.
fn clean_query(query: &str) -> Vec<char> {
    query.to_lowercase().chars().filter(|c| !is_space(*c)).collect()
}

/// A text prepared for matching: its characters, the lowercase form to search in, and the original position of
/// each lowercase character.
struct Folded {
    orig: Vec<char>,
    lower: Vec<char>,
    /// For each `lower` position, the index in `orig` it came from.
    from: Vec<usize>,
    /// For each `orig` index, its UTF-8 byte offset in the text.
    bytes: Vec<usize>,
}

impl Folded {
    fn new(text: &str, with_bytes: bool) -> Folded {
        let orig: Vec<char> = text.chars().collect();
        let bytes: Vec<usize> = if with_bytes {
            text.char_indices().map(|(b, _)| b).collect()
        } else {
            Vec::new()
        };
        // Lowercasing the whole text gets context rules right (a final sigma). When that keeps one
        // character per character, positions line up. Otherwise (a capital whose lowercase is two
        // characters, such as a dotted I) lowercase each character and remember where it came from.
        let whole: Vec<char> = text.to_lowercase().chars().collect();
        let (lower, from) = if whole.len() == orig.len() {
            (whole, (0..orig.len()).collect())
        } else {
            let mut lower = Vec::new();
            let mut from = Vec::new();
            for (i, c) in orig.iter().enumerate() {
                for l in c.to_lowercase() {
                    lower.push(l);
                    from.push(i);
                }
            }
            (lower, from)
        };
        Folded {
            orig,
            lower,
            from,
            bytes,
        }
    }

    /// Where `c` is in the lowercase text at or after `at`, as `indexOf` does.
    fn index_of(&self, c: char, at: usize) -> Option<usize> {
        self.lower.get(at..)?.iter().position(|x| *x == c).map(|p| p + at)
    }

    /// A word start: the text's start, after a separator, or a capital after a small letter.
    fn is_boundary(&self, i: usize) -> bool {
        if i == 0 {
            return true;
        }
        let Some(&o) = self.from.get(i) else { return false };
        if o == 0 {
            return false;
        }
        let (Some(&c), Some(&prev)) = (self.orig.get(o), self.orig.get(o - 1)) else {
            return false;
        };
        matches!(prev, '\\' | '/' | '.' | '_' | '-' | '(' | ')' | '[' | ']')
            || is_space(prev)
            || (!is_same_lower(c) && is_same_lower(prev))
    }
}

/// Whether a character is its own lowercase form.
fn is_same_lower(c: char) -> bool {
    let mut lower = c.to_lowercase();
    lower.next() == Some(c) && lower.next().is_none()
}

/// What the letters of a match are worth, counted in the order they are found.
struct Worth {
    score: f64,
    /// One past the last letter counted.
    end: usize,
    /// How many letters stand in a row there. A row in the middle of a word counts from its second letter on.
    row: u32,
}

impl Worth {
    /// Of a match that begins at `start`. In a name (not `tight`) it counts less the later that is.
    fn new(start: usize, is_boundary: bool, tight: bool) -> Self {
        let first = if start == 0 { 2.0 } else { 0.0 };
        let late = if tight { 0.0 } else { 0.05 * nearest_f64(start) };
        Self {
            score: 1.0 + if is_boundary { 3.0 } else { 0.0 } + first - late,
            end: start + 1,
            row: u32::from(is_boundary),
        }
    }

    /// Counts the next letter, `found` where a word begins or not.
    fn add(&mut self, found: usize, is_boundary: bool) {
        self.row = if found == self.end { self.row + 1 } else { 0 };
        let boundary = if is_boundary { 3.0 } else { 0.0 };
        self.score += 1.0 + boundary + 2.0 * f64::from(self.row) - 0.05 * nearest_f64(found - self.end);
        self.end = found + 1;
    }
}

/// How many characters a match may span. In a path letters can turn up anywhere, so there they are close together.
const fn reach(letters: usize, tight: bool) -> usize {
    if tight { 3 * letters + 2 } else { usize::MAX }
}

/// Matches the letters of `q` in order, the first at `start` and each of the others as early as possible. `each` is given
/// where they are (in lowercase characters).
fn run_from(folded: &Folded, q: &[char], start: usize, tight: bool, mut each: impl FnMut(usize)) -> Option<Worth> {
    let mut worth = Worth::new(start, folded.is_boundary(start), tight);
    each(start);
    for &c in q.iter().skip(1) {
        let found = folded.index_of(c, worth.end)?;
        worth.add(found, folded.is_boundary(found));
        each(found);
    }
    Some(worth)
}

#[inline]
fn is_ascii_boundary(orig: &[u8], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let c = orig[i];
    let prev = orig[i - 1];
    matches!(
        prev,
        b'\\' | b'/' | b'.' | b'_' | b'-' | b'(' | b')' | b'[' | b']' | b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c
    ) || (c.is_ascii_uppercase() && !prev.is_ascii_uppercase())
}

/// [`run_from`] in ASCII text.
fn run_from_ascii(orig: &[u8], q: &[u8], start: usize, tight: bool) -> Option<Worth> {
    let mut worth = Worth::new(start, is_ascii_boundary(orig, start), tight);
    for &c in q.iter().skip(1) {
        let rest = orig.get(worth.end..)?;
        let found = worth.end + rest.iter().position(|b| b.to_ascii_lowercase() == c)?;
        worth.add(found, is_ascii_boundary(orig, found));
    }
    Some(worth)
}

/// Scores `text` for `query` typed as an in-order subsequence ("dl" finds "Downloads"), or `None` when
/// it doesn't match. Letters at word starts and runs of consecutive letters score higher, so the best
/// match comes first; of the places in a text where one can begin, the best counts ("zip" in "Compress to a zip
/// file"). Typed with a typo ("stetings"), it's a close match (`typo_distance`), below them all.
/// `tight` is for paths, where typed letters can occur anywhere. Only letters close together match, as zf
/// matches a path.
// Gaps are counted in characters, so two emoji in a row count as a run.
#[must_use]
pub fn fuzzy_score(query: &str, text: &str, tight: bool) -> Option<f64> {
    // Zero-allocation ASCII fast path (covers almost all filenames and commands).
    if query.is_ascii() && text.is_ascii() {
        let mut q_stack = [0u8; 64];
        let mut q_heap = Vec::new();
        let mut q_len = 0usize;
        for &b in query.as_bytes() {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
                continue;
            }
            let lb = b.to_ascii_lowercase();
            if q_heap.is_empty() && q_len < q_stack.len() {
                q_stack[q_len] = lb;
                q_len += 1;
            } else {
                if q_heap.is_empty() {
                    q_heap.extend_from_slice(&q_stack[..q_len]);
                }
                q_heap.push(lb);
            }
        }
        let q: &[u8] = if q_heap.is_empty() { &q_stack[..q_len] } else { &q_heap };
        let Some(&head) = q.first() else { return Some(0.0) };
        let orig = text.as_bytes();
        let mut best: Option<f64> = None;
        let reach = reach(q.len(), tight);
        let mut pos = 0;
        while let Some(rel) = orig
            .get(pos..)
            .and_then(|s| s.iter().position(|b| b.to_ascii_lowercase() == head))
        {
            let start = pos + rel;
            let Some(worth) = run_from_ascii(orig, q, start, tight) else {
                break;
            };
            if worth.end - start <= reach && best.is_none_or(|b| worth.score > b) {
                best = Some(worth.score);
            }
            pos = start + 1;
        }
        let Some(best) = best else {
            let edits = typo_distance(query, text)?;
            return Some(-1.0 - nearest_f64(edits));
        };
        return Some(best - 0.01 * nearest_f64(orig.len()));
    }

    let q = clean_query(query);
    let Some(&head) = q.first() else { return Some(0.0) };
    let folded = Folded::new(text, false);
    let mut best: Option<f64> = None;
    let reach = reach(q.iter().map(|c| c.len_utf16()).sum(), tight);
    let mut next = folded.index_of(head, 0);
    while let Some(start) = next {
        let Some(worth) = run_from(&folded, &q, start, tight, |_| ()) else {
            break;
        };
        if worth.end - start <= reach && best.is_none_or(|b| worth.score > b) {
            best = Some(worth.score);
        }
        next = folded.index_of(head, start + 1);
    }
    let Some(best) = best else {
        let edits = typo_distance(query, text)?;
        return Some(-1.0 - nearest_f64(edits));
    };
    // Among equal matches, the shorter text wins.
    Some(best - 0.01 * nearest_f64(text.encode_utf16().count()))
}

/// Where the words typed in `query` begin words of the text, in their order: "copy to" in "Copy the selection to the
/// other pane".
fn words_begun(folded: &Folded, query: &str) -> Option<Vec<usize>> {
    let (mut found, mut from) = (Vec::new(), 0);
    for word in query.to_lowercase().split(is_space).filter(|word| !word.is_empty()) {
        let word: Vec<char> = word.chars().collect();
        let begins = |at: &usize| {
            let rest = folded.lower.get(*at..);
            folded.is_boundary(*at) && rest.is_some_and(|rest| rest.starts_with(&word))
        };
        let at = (from..folded.lower.len()).find(begins)?;
        from = at + word.len();
        found.extend(at..from);
    }
    Some(found)
}

/// The letters of `q` that [`fuzzy_score`] counts.
fn letters_counted(folded: &Folded, q: &[char], tight: bool) -> Option<Vec<usize>> {
    let head = *q.first()?;
    let reach = reach(q.iter().map(|c| c.len_utf16()).sum(), tight);
    let mut best: Option<(f64, Vec<usize>)> = None;
    let mut next = folded.index_of(head, 0);
    while let Some(start) = next {
        let mut found = Vec::with_capacity(q.len());
        let Some(worth) = run_from(folded, q, start, tight, |at| found.push(at)) else {
            break;
        };
        if worth.end - start <= reach && best.as_ref().is_none_or(|(b, _)| worth.score > *b) {
            best = Some((worth.score, found));
        }
        next = folded.index_of(head, start + 1);
    }
    best.map(|(_, found)| found)
}

/// Character positions in `text` that match `query`'s letters in order, or `None`: in a name the words that were typed,
/// where each begins one, else the letters that [`fuzzy_score`] counts. The positions are UTF-8 byte offsets of the
/// matched characters in `text`, each on a character boundary, ready for highlighting.
#[must_use]
pub fn fuzzy_indices(query: &str, text: &str, tight: bool) -> Option<Vec<usize>> {
    let q = clean_query(query);
    if q.is_empty() {
        return None;
    }
    let folded = Folded::new(text, true);
    let words = if tight { None } else { words_begun(&folded, query) };
    let found = words.or_else(|| letters_counted(&folded, &q, tight))?;
    // A lowercase form of two characters (İ is i and a combining dot) maps both back to the one
    // character they came from: the highlight is that character once.
    let mut out = Vec::with_capacity(found.len());
    for i in found {
        if let Some(&byte) = folded.from.get(i).and_then(|&o| folded.bytes.get(o))
            && out.last() != Some(&byte)
        {
            out.push(byte);
        }
    }
    Some(out)
}

/// Whether `query`'s letters stand in `text` as somebody types them who means it: close together, or each at the start of
/// a word ("rb" for "Recycle Bin"). A long text has them all somewhere by chance.
#[must_use]
pub fn is_meant(query: &str, text: &str) -> bool {
    fuzzy_indices(query, text, true).is_some() || are_initials(query, text)
}

/// Whether `query`'s letters are those that words of `text` begin with, in their order.
#[must_use]
pub fn are_initials(query: &str, text: &str) -> bool {
    let folded = Folded::new(text, false);
    let mut starts = (0..folded.lower.len()).filter(|at| folded.is_boundary(*at));
    clean_query(query)
        .iter()
        .all(|letter| starts.any(|at| folded.lower.get(at) == Some(letter)))
}

/// Whether a word of `text` begins as `typed` does. One also begins after a hyphen or a dot, and with a capital after a
/// small letter (`my-weather`, `MyWeather`). Chinese has no spaces between its words, and Arabic and Hebrew write small
/// ones and the next as one: there it may begin at any letter.
#[must_use]
pub fn begins_word(typed: &str, text: &str) -> bool {
    let typed = clean_query(typed);
    let folded = Folded::new(text, false);
    let anywhere = |letter: &char| is_wide_letter(*letter) || is_rtl_letter(*letter);
    let mut starts =
        (0..folded.lower.len()).filter(|at| folded.is_boundary(*at) || folded.lower.get(*at).is_some_and(anywhere));
    starts.any(|at| folded.lower.get(at..).is_some_and(|rest| rest.starts_with(&typed)))
}

/// How many edits a word may differ by in a close match. One edit from 4 letters and two from 8. A shorter word,
/// or a number, must match as typed.
pub fn edits_allowed(word: &str) -> usize {
    let letters = word.chars().count();
    if letters < 4 || word.chars().all(char::is_numeric) {
        0
    } else if letters < 8 {
        1
    } else {
        2
    }
}

/// u: a capital, l: another letter, d: a digit, o: anything else.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Upper,
    Letter,
    Digit,
    Other,
}

fn char_kind(c: char) -> Kind {
    if c.is_ascii() {
        return match c {
            'A'..='Z' => Kind::Upper,
            'a'..='z' => Kind::Letter,
            '0'..='9' => Kind::Digit,
            _ => Kind::Other,
        };
    }
    if c.is_uppercase() {
        Kind::Upper
    } else if c.is_alphabetic() {
        Kind::Letter
    } else if c.is_numeric() {
        Kind::Digit
    } else {
        Kind::Other
    }
}

/// Where a name's words start: its start, after anything but a letter or digit, between letters and
/// digits, and at a capital after a small letter.
fn word_starts(chars: &[char]) -> Vec<usize> {
    let letter = |k: Kind| k == Kind::Upper || k == Kind::Letter;
    let mut starts = Vec::new();
    let mut previous = Kind::Other;
    for (i, &c) in chars.iter().enumerate() {
        let kind = char_kind(c);
        if i == 0
            || previous == Kind::Other
            || (letter(previous) && kind == Kind::Digit)
            || (previous == Kind::Digit && letter(kind))
            || (previous == Kind::Letter && kind == Kind::Upper)
        {
            starts.push(i);
        }
        previous = kind;
    }
    starts
}

/// The fewest edits (a letter added, dropped or changed, or two neighbours swapped) that make `word`
/// a prefix of `text`.
fn prefix_distance(word: &[char], text: &[char]) -> usize {
    let m = word.len();
    // Reuse 3 scratch rows (stack-backed for words up to 63 chars) instead of allocating a `Vec` per char.
    if m < 64 {
        let mut before = [0usize; 64];
        let mut last = [0usize; 64];
        let mut column = [0usize; 64];
        for (i, slot) in last[..=m].iter_mut().enumerate() {
            *slot = i;
        }
        let mut best = last[m];
        for j in 1..=text.len() {
            column[0] = j;
            for i in 1..=m {
                let same = word[i - 1] == text[j - 1];
                let mut d = (last[i] + 1)
                    .min(column[i - 1] + 1)
                    .min(last[i - 1] + usize::from(!same));
                if i > 1 && j > 1 && word[i - 1] == text[j - 2] && word[i - 2] == text[j - 1] {
                    d = d.min(before[i - 2] + 1);
                }
                column[i] = d;
            }
            best = best.min(column[m]);
            std::mem::swap(&mut before, &mut last);
            std::mem::swap(&mut last, &mut column);
        }
        return best;
    }
    let mut before: Vec<usize> = vec![0; m + 1];
    let mut last: Vec<usize> = (0..=m).collect();
    let mut column: Vec<usize> = vec![0; m + 1];
    let mut best = last[m];
    for j in 1..=text.len() {
        column[0] = j;
        for i in 1..=m {
            let same = word[i - 1] == text[j - 1];
            let mut d = (last[i] + 1)
                .min(column[i - 1] + 1)
                .min(last[i - 1] + usize::from(!same));
            if i > 1 && j > 1 && word[i - 1] == text[j - 2] && word[i - 2] == text[j - 1] {
                d = d.min(before[i - 2] + 1);
            }
            column[i] = d;
        }
        best = best.min(column[m]);
        std::mem::swap(&mut before, &mut last);
        std::mem::swap(&mut last, &mut column);
    }
    best
}

/// The number of typos separating `query` from `name`, or `None` if it isn't close. Each query word must be
/// within an edit of the start of a name word. Two edits are allowed from 8 letters, two swapped letters count as
/// one edit, and the first letter must be correct or swapped with the second. Shorter words and numbers must
/// match as typed. The instant search service finds close matches the same way (query.rs).
pub fn typo_distance(query: &str, name: &str) -> Option<usize> {
    let chars: Vec<char> = name.chars().collect();
    // One character each (a lowercase form can be longer), so positions stay the name's.
    let lower: Vec<char> = chars.iter().map(|&c| c.to_lowercase().next().unwrap_or(c)).collect();
    let flat = name.to_lowercase();
    let starts = word_starts(&chars);
    let mut total = 0;
    for term in query.to_lowercase().split(is_space).filter(|t| !t.is_empty()) {
        let k = edits_allowed(term);
        if k == 0 {
            if !flat.contains(term) {
                return None;
            }
            continue;
        }
        let word: Vec<char> = term.chars().collect();
        let mut best: Option<usize> = None;
        for &s in &starts {
            let Some(&first) = lower.get(s) else { continue };
            if Some(&first) != word.first() && Some(&first) != word.get(1) {
                continue;
            }
            let end = (s + word.len() + k).min(lower.len());
            let d = prefix_distance(&word, &lower[s..end]);
            if d <= k && best.is_none_or(|b| d < b) {
                best = Some(d);
            }
        }
        total += best?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::Cut as _;

    /// The options that match `query`, best first (as the Ctrl+K palette orders them).
    fn best(query: &str, options: &[&str]) -> Vec<String> {
        let mut scored: Vec<(&str, f64)> = options
            .iter()
            .filter_map(|o| fuzzy_score(query, o, false).map(|s| (*o, s)))
            .collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().map(|(o, _)| o.to_string()).collect()
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn fuzzy_score_basics() {
        assert_eq!(fuzzy_score("xyz", "Downloads", false), None);
        assert_eq!(fuzzy_score("", "anything", false), Some(0.0));
    }

    #[test]
    fn palette_ranking_puts_word_starts_and_runs_first() {
        assert_eq!(best("dl", &["Desktop", "Downloads", "Videos"]), strs(&["Downloads"]));
        assert_eq!(
            best("doc", &["Dropbox config", "Documents", "src\\docs-old"]),
            strs(&["Documents", "src\\docs-old", "Dropbox config"])
        );
        assert_eq!(
            best("nf", &["New folder", "Info notes"]),
            strs(&["New folder", "Info notes"])
        );
        assert_eq!(
            best("sh", &["Refresh", "Search here", "Show hidden items"]),
            strs(&["Show hidden items", "Search here", "Refresh"])
        );
    }

    /// A word counts where it stands as it is typed, not where its first letter is first found.
    #[test]
    fn a_word_counts_wherever_it_stands_in_a_name() {
        for (query, scattered, whole) in [
            (
                "zip",
                "Zoom this pane, or put it back",
                "Compress the selection to a zip file",
            ),
            ("path", "Paste with the copy queue", "Copy path"),
            ("имя", "Изменить время", "Копировать имя"),
        ] {
            assert_eq!(best(query, &[scattered, whole]), strs(&[whole, scattered]));
        }
        // It counts most at the beginning of the name, and least in the middle of a word.
        assert_eq!(
            best("pin", &["Unpin", "Group: pin it", "Pin group"]),
            strs(&["Pin group", "Group: pin it", "Unpin"])
        );
        // The first letters of two words far apart are less than those of one.
        let group = "Group by Date modified: headers in the list";
        assert_eq!(best("dl", &[group, "Downloads"]), strs(&["Downloads", group]));
    }

    #[test]
    fn letters_are_meant_that_stand_close_together_or_start_the_words() {
        let queue = "Paste with the copy queue: pause, resume, and each copy checked";
        assert!(fuzzy_score("many", queue, false).is_some() && !is_meant("many", queue));
        assert!(!is_meant("undo", "Duplicate the selection and move it over there"));
        for (query, text) in [
            ("copy", queue),
            ("dl", "Downloads"),
            ("dwnl", "Downloads"),
            ("rb", "Recycle Bin"),
            ("nptd", "New plain text document"),
            ("سم", "سلة المحذوفات"),
        ] {
            assert!(is_meant(query, text), "{query} in {text}");
        }
        // Typed with a mistake it is a guess.
        assert!(fuzzy_score("stetings", "Settings", false).is_some() && !is_meant("stetings", "Settings"));
    }

    #[test]
    fn a_typo_is_a_close_match_below_every_in_order_one() {
        assert_eq!(
            best("stetings", &["Settings", "Set as wallpaper", "Stop"]),
            strs(&["Settings"])
        );
        // A letter left out is still in order: no typo needed.
        assert_eq!(best("setings", &["Reset tiles", "Settings"]), strs(&["Settings"]));
        assert!(fuzzy_score("setings", "Settings", false).is_some_and(|s| s > 0.0));
        let typo = fuzzy_score("stetings", "Settings", false);
        let in_order = fuzzy_score("sett", "Reset tiles", false);
        assert!(typo.is_some_and(|t| in_order.is_some_and(|o| t < o)));
    }

    #[test]
    fn in_a_path_letters_far_apart_are_not_a_match() {
        let long_path = "C:\\Users\\me\\AppData\\Local\\Temp\\build\\cache\\scratchpad\\kingfisher-test";
        assert!(
            fuzzy_score("stetings", long_path, false).is_some() && fuzzy_score("stetings", long_path, true).is_none()
        );
        assert!(fuzzy_score("scratch", long_path, true).is_some_and(|s| s > 0.0));
        assert!(fuzzy_score("scrpad", long_path, true).is_some_and(|s| s > 0.0));
    }

    #[test]
    fn typo_distance_counts_edits_at_word_starts() {
        let typo = typo_distance;
        // two letters swapped are one edit
        assert_eq!(typo("reprot", "Q3 Report.pdf"), Some(1));
        // a letter missing
        assert_eq!(typo("dowloads", "Downloads"), Some(1));
        assert_eq!(typo("donwloads", "Downloads"), Some(1));
        assert_eq!(typo("downlaods", "my-downloads-old"), Some(1));
        assert_eq!(typo("invoise", "Invoices 2026"), Some(1));
        assert_eq!(typo("buget", "budget.xlsx"), Some(1));
        // a word starting at a capital
        assert_eq!(typo("reprot", "MyReportFinal.docx"), Some(1));
        // letters then digits
        assert_eq!(typo("reprot", "report2026.docx"), Some(1));
        assert_eq!(typo("photgraphs", "Photographs"), Some(1));
        // two edits from 8 letters
        assert_eq!(typo("phtograhps", "Photographs"), Some(2));
        // the first two letters swapped
        assert_eq!(typo("erport", "report"), Some(1));
        // not a typo in the first letter
        assert_eq!(typo("eport", "report"), None);
        assert_eq!(typo("report", "the report"), Some(0));
        // only at a word's start
        assert_eq!(typo("reprot", "freport.txt"), None);
        assert_eq!(typo("reprot", "Replay.mp4"), None);
        // a number as typed
        assert_eq!(typo("bdget 2026", "budget-2025.xlsx"), None);
        assert_eq!(typo("bdget 2026", "budget-2026.xlsx"), Some(1));
        assert_eq!(typo("résumé", "Mon résume.pdf"), Some(1));
        assert_eq!(typo("café", "CAFÉ menu"), Some(0));
    }

    #[test]
    fn edits_allowed_by_word_length() {
        assert_eq!(
            [
                edits_allowed("cat"),
                edits_allowed("2026"),
                edits_allowed("report"),
                edits_allowed("download")
            ],
            [0, 0, 1, 2]
        );
    }

    #[test]
    fn frecency_weighs_visits_by_recency() {
        let now = 1_000_000_000_000i64;
        let recent = frecency(
            &Visit {
                count: 3,
                last: now - 60_000,
            },
            now,
        );
        let days_ago = frecency(
            &Visit {
                count: 3,
                last: now - 3 * 86_400_000,
            },
            now,
        );
        assert!(recent > days_ago);
        let often_old = frecency(
            &Visit {
                count: 10,
                last: now - 30 * 86_400_000,
            },
            now,
        );
        let once_recent = frecency(
            &Visit {
                count: 1,
                last: now - 2 * 3_600_000,
            },
            now,
        );
        assert!(often_old > once_recent);
        // The weights themselves.
        assert_eq!(recent, 12.0);
        assert_eq!(days_ago, 1.5);
    }

    #[test]
    fn fuzzy_indices_mark_the_matched_letters() {
        assert_eq!(fuzzy_indices("dk", "Disk usage", false), Some(vec![0, 3]));
        // Words are found as words: not the "t" of "the" and the "o" of "selection".
        let pane = "Copy the selection to the other pane";
        assert_eq!(fuzzy_indices("copy to", pane, false), Some(vec![0, 1, 2, 3, 19, 20]));
        assert_eq!(
            fuzzy_indices("show hid", "Show the hidden", false),
            Some(vec![0, 1, 2, 3, 9, 10, 11])
        );
        assert_eq!(fuzzy_indices("copy ot", "Copy to", false), None);
        assert_eq!(fuzzy_indices("fch", "Find duplicate files", false), None);
        assert_eq!(
            fuzzy_indices("abc", "a____________________b____________________c", true),
            None
        );
        assert_eq!(fuzzy_indices("", "anything", false), None);
    }

    #[test]
    fn fuzzy_indices_are_utf8_byte_offsets() {
        // "é" is two bytes, so "d" sits at byte 3 although it is the third character.
        let text = "Éxd";
        let indices = fuzzy_indices("xd", text, false);
        assert_eq!(indices, Some(vec![2, 3]));
        let picked: Vec<char> = indices
            .unwrap_or_default()
            .iter()
            .filter_map(|&b| text.cut(b..).chars().next())
            .collect();
        assert_eq!(picked, vec!['x', 'd']);
        // Arabic letters are two bytes each.
        assert_eq!(fuzzy_indices("من", "ملف من", false).map(|v| v.len()), Some(2));
    }

    #[test]
    fn a_letter_whose_lowercase_is_two_characters_is_marked_once() {
        // İ lowercases to i and a combining dot, both from the same character.
        assert_eq!(fuzzy_indices("i\u{307}", "İstanbul", false), Some(vec![0]));
    }

    #[test]
    fn unusual_input_does_not_panic() {
        assert_eq!(fuzzy_score("  ", "text", false), Some(0.0));
        assert_eq!(fuzzy_score("a", "", false), None);
        assert_eq!(typo_distance("", "name"), Some(0));
        assert!(fuzzy_score("i̇", "İstanbul", true).is_some());
        assert!(fuzzy_indices("\u{1F642}\u{1F642}", "a\u{1F642}\u{1F642}", true).is_some());
    }
}
