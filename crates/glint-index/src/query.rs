//! Name matching with the same meaning as the app's fd search, so either engine answers a query the same way.
//! Every term must match the name, ignoring case. A term with `*` or `?` is a glob over the whole name, any other
//! term matches anywhere in it, and "double quotes" keep spaces inside one term.
//!
//! Names are matched as UTF-8 bytes. ASCII names, the vast majority, are compared without folding. The index
//! keeps a lowercase copy of every other name, so matching never allocates.
//!
//! The filters that narrow matches (`ext:`, `size:`, `dm:`, `file:`, `folder:`) are parsed by `glint_query`.
//! The index applies them itself, and the app turns them into fd's flags.

#![forbid(unsafe_code)]

use crate::wtf8;
use glint_query::{MAX_NEAR, clean_term, edits, fold, is_path_term, split_drive_term, terms};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token<T> {
    /// `*`: any run of characters, none included.
    Star,
    /// `?`: exactly one character.
    One,
    Lit(T),
}

/// A whole-name glob (`*` and `?`; every other character is literal), case-insensitive.
#[derive(Debug, Clone)]
pub struct Glob(Pattern);

/// What a glob asks of a name, in lowercase. Most exclusions and many typed patterns only compare text, which costs
/// far less than a walk over the name's characters.
#[derive(Debug, Clone)]
enum Pattern {
    /// `node_modules`: the whole name.
    Name(String),
    /// `*.pdf`: the end of the name.
    Ending(String),
    /// `*draft*`: any part of the name.
    Holding(String),
    /// Any other, for `glob`, and the fewest characters it can match.
    Other { tokens: Vec<Token<char>>, fewest: usize },
    /// It asks for more than the longest text it is matched against holds, so it never matches.
    Never,
}

impl Glob {
    /// Compiles `pattern`, matching case-insensitively.
    #[must_use]
    pub fn new(pattern: &str) -> Self {
        Self::bounded(fold(pattern), usize::MAX)
    }

    /// [`Glob::new`] for a pattern matched against a name, which is at most [`MAX_NAME`] characters, folded to at
    /// most four times as many: one asking for more can never match, and is not walked for every name.
    fn for_name(pattern: &str) -> Self {
        Self::bounded(fold(pattern), 4 * MAX_NAME)
    }

    /// Compiles `pattern`, in the form names are given to it in, matched against text of at most `most` characters.
    fn bounded(pattern: String, most: usize) -> Self {
        let plain = |text: &&str| !text.contains(['*', '?']);
        let after_star = pattern.strip_prefix('*');
        let between_stars = after_star.and_then(|rest| rest.strip_suffix('*'));
        Glob(if plain(&pattern.as_str()) {
            Pattern::Name(pattern)
        } else if let Some(text) = after_star.filter(plain) {
            Pattern::Ending(text.into())
        } else if let Some(text) = between_stars.filter(plain) {
            Pattern::Holding(text.into())
        } else {
            let fewest = pattern.chars().filter(|&c| c != '*').count();
            if fewest > most {
                Pattern::Never
            } else {
                Pattern::Other {
                    tokens: tokens(&pattern),
                    fewest,
                }
            }
        })
    }

    /// `name` is the name as stored; `folded` its lowercase form, given when the name isn't ASCII.
    #[must_use]
    pub fn matches(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        let lower = folded.unwrap_or(name);
        match &self.0 {
            Pattern::Name(text) => lower.eq_ignore_ascii_case(text.as_bytes()),
            Pattern::Ending(text) => lower
                .len()
                .checked_sub(text.len())
                .is_some_and(|start| lower[start..].eq_ignore_ascii_case(text.as_bytes())),
            Pattern::Holding(text) => contains_ascii(lower, text.as_bytes()),
            Pattern::Other { tokens, fewest } => lower.len() >= *fewest && glob(tokens, lower),
            Pattern::Never => false,
        }
    }
}

/// UTF-8 width of the character starting with `lead`.
fn char_width(lead: u8) -> usize {
    match lead {
        0xF0..=0xF7 => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

/// The tokens of `pattern`, a folded glob, with each run of stars as one: a star takes as many characters as the
/// text has left, so a second one after it asks for nothing more.
fn tokens(pattern: &str) -> Vec<Token<char>> {
    let mut tokens = Vec::new();
    for c in pattern.chars() {
        match c {
            '*' if matches!(tokens.last(), Some(Token::Star)) => {}
            '*' => tokens.push(Token::Star),
            '?' => tokens.push(Token::One),
            c => tokens.push(Token::Lit(c)),
        }
    }
    tokens
}

/// Counts one comparison of the glob matchers, for the tests that hold them to a bound.
fn step() {
    #[cfg(test)]
    STEPS.with(|steps| steps.set(steps.get() + 1));
}

#[cfg(test)]
thread_local! {
    /// The comparisons the glob matchers made.
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Bytes `c` takes at the start of `rest`, if it's there.
fn literal(c: char, rest: &[u8]) -> Option<usize> {
    step();
    if c.is_ascii() {
        (rest.first()?.to_ascii_lowercase() == c as u8).then_some(1)
    } else {
        let mut buf = [0; 4];
        let encoded = c.encode_utf8(&mut buf).as_bytes();
        rest.starts_with(encoded).then_some(encoded.len())
    }
}

/// Bytes `c` takes at the end of `text`, if it's there.
fn literal_back(c: char, text: &[u8]) -> Option<usize> {
    step();
    if c.is_ascii() {
        (text.last()?.to_ascii_lowercase() == c as u8).then_some(1)
    } else {
        let mut buf = [0; 4];
        let encoded = c.encode_utf8(&mut buf).as_bytes();
        text.ends_with(encoded).then_some(encoded.len())
    }
}

/// Bytes the last character of `text` takes, if there is one.
fn last_char_len(text: &[u8]) -> Option<usize> {
    let mut start = text.len().checked_sub(1)?;
    while start > 0 && text[start] & 0xC0 == 0x80 {
        start -= 1;
    }
    Some(text.len() - start)
}

/// Bytes the segment `tokens` takes at the start of `text`, if it's there.
fn segment_at(tokens: &[Token<char>], text: &[u8]) -> Option<usize> {
    let mut at = 0;
    for token in tokens {
        at += match token {
            Token::Lit(c) => literal(*c, text.get(at..)?)?,
            Token::One => char_width(*text.get(at)?),
            Token::Star => return None,
        };
    }
    Some(at)
}

/// Where the segment `tokens` starts when it ends at the end of `text`, if it's there.
fn segment_ending(tokens: &[Token<char>], text: &[u8]) -> Option<usize> {
    let mut end = text.len();
    for token in tokens.iter().rev() {
        end -= match token {
            Token::Lit(c) => literal_back(*c, &text[..end])?,
            Token::One => last_char_len(&text[..end])?,
            Token::Star => return None,
        };
    }
    Some(end)
}

/// The end of the earliest match of the segment `tokens` in `text[from..to]`. The earliest leaves the most room
/// for the segments after it, so it is the one to take.
fn find_segment(tokens: &[Token<char>], text: &[u8], from: usize, to: usize) -> Option<usize> {
    let mut at = from;
    while at < to {
        if let Some(taken) = segment_at(tokens, &text[at..to]) {
            return Some(at + taken);
        }
        at += char_width(text[at]);
    }
    None
}

/// Matches `pattern`, a folded glob whose runs of stars are one token, against `text`.
///
/// The stars split it into segments, matched in order: the first at the start when the pattern starts with a
/// literal, the last at the end when it ends with one, and the rest each as early as it can be. However long the
/// name and the pattern, no byte is walked back over, where backtracking to the last star compares them again and
/// again, up to the product of the two lengths. ASCII letters in `text` compare case-insensitively, because the
/// pattern is lowercase, so ASCII names need no folded copy.
fn glob(pattern: &[Token<char>], text: &[u8]) -> bool {
    let star = |token: &Token<char>| matches!(token, Token::Star);
    let Some(first) = pattern.iter().position(star) else {
        return segment_at(pattern, text) == Some(text.len());
    };
    let last = pattern.iter().rposition(star).unwrap_or(first);
    let (mut from, mut to) = (0, text.len());
    if first > 0 {
        let Some(taken) = segment_at(&pattern[..first], text) else {
            return false;
        };
        from = taken;
    }
    if last + 1 < pattern.len() {
        let Some(start) = segment_ending(&pattern[last + 1..], &text[from..]) else {
            return false;
        };
        to = from + start;
    }
    // The first and the last segments must not share text: what is between them is the stars' to match.
    if from > to {
        return false;
    }
    let mut at = from;
    for segment in pattern[first..=last].split(star) {
        if segment.is_empty() {
            continue;
        }
        let Some(end) = find_segment(segment, text, at, to) else {
            return false;
        };
        at = end;
    }
    true
}

/// The classic wildcard walk, kept as what [`glob`] is checked against: it backtracks only to the last star, and
/// is never worse than the product of the lengths.
#[cfg(test)]
fn glob_walk(pattern: &[Token<char>], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        step();
        match pattern.get(p) {
            Some(Token::Star) => {
                star = Some((p, t));
                p += 1;
                continue;
            }
            Some(Token::One) => {
                p += 1;
                t += char_width(text[t]);
                continue;
            }
            Some(&Token::Lit(c)) => {
                if let Some(n) = literal(c, &text[t..]) {
                    p += 1;
                    t += n;
                    continue;
                }
            }
            None => {}
        }
        match star {
            // Let the last star swallow one more character and try again from there.
            Some((sp, st)) => {
                let st = st + char_width(text[st]);
                star = Some((sp, st));
                p = sp + 1;
                t = st;
            }
            None => return false,
        }
    }
    pattern[p..].iter().all(|t| matches!(t, Token::Star))
}

/// Whether `text` holds `folded` (already lowercase), ignoring case: ASCII is compared where it is, and anything
/// else is folded first.
pub(crate) fn contains_folded(text: &str, folded: &str) -> bool {
    if text.is_ascii() && folded.is_ascii() {
        contains_ascii(text.as_bytes(), folded.as_bytes())
    } else {
        fold(text).contains(folded)
    }
}

/// Whether `hay` contains `needle` (lowercase), ignoring ASCII case.
fn contains_ascii(hay: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    if needle.len() > hay.len() {
        return false;
    }
    let upper = first.to_ascii_uppercase();
    let last = hay.len() - needle.len();
    let mut from = 0;
    while from <= last {
        let window = &hay[from..=last];
        let found = if upper == first {
            memchr::memchr(first, window)
        } else {
            memchr::memchr2(first, upper, window)
        };
        let Some(at) = found.map(|i| from + i) else {
            return false;
        };
        if hay[at + 1..at + needle.len()].eq_ignore_ascii_case(rest) {
            return true;
        }
        from = at + 1;
    }
    false
}

/// Names are at most 255 UTF-16 units, so they have no more characters than this.
const MAX_NAME: usize = 256;

/// A name's lowercase characters, and where its words start: at its start, after anything but a
/// letter or digit, between letters and digits, and (ASCII names) at a capital after a small letter.
/// Laid out for names with a folded copy; an ASCII name is read where it is (`Near::distance_ascii`),
/// as the tests check against this.
struct Words {
    chars: [char; MAX_NAME],
    starts: [bool; MAX_NAME],
    len: usize,
}

impl Words {
    /// None for a name that isn't UTF-8 (the index's names are).
    fn of(name: &[u8], folded: Option<&[u8]>) -> Option<Self> {
        let mut words = Words {
            chars: ['\0'; MAX_NAME],
            starts: [false; MAX_NAME],
            len: 0,
        };
        let mut previous: Option<char> = None;
        let mut push = |words: &mut Words, original: char, lower: char| {
            if words.len == MAX_NAME {
                return;
            }
            let start = match previous {
                None => true,
                Some(p) => {
                    !p.is_alphanumeric()
                        || (p.is_alphabetic() && original.is_numeric())
                        || (p.is_numeric() && original.is_alphabetic())
                        || (p.is_lowercase() && original.is_uppercase())
                }
            };
            words.chars[words.len] = lower;
            words.starts[words.len] = start;
            words.len += 1;
            previous = Some(original);
        };
        match folded {
            None => name
                .iter()
                .for_each(|&b| push(&mut words, b as char, b.to_ascii_lowercase() as char)),
            // A name with other characters: its lowercase copy, so no capitals to start words at.
            Some(folded) => std::str::from_utf8(folded)
                .ok()?
                .chars()
                .for_each(|c| push(&mut words, c, c)),
        }
        Some(words)
    }
}

/// A word in a close-match search. It matches within `k` edits of the start of one of a name's words, as a
/// prefix, so "reprot" finds "Reports". A typo in the first letter isn't searched for, only a swap of the first
/// two.
#[derive(Debug, Clone)]
struct Near {
    word: Vec<char>,
    k: u8,
    /// The word's characters, as `char_bit` has them.
    bits: u64,
    /// Its first two characters' bits: a name's word must start with one of them (`distance`).
    first: u64,
}

/// Bits for the characters names are matched in (lowercase): a letter or a digit has one of its own,
/// other ASCII shares one of 12 and every other character one of 16 by its value.
fn char_bit(c: char) -> u64 {
    let n = c as u32;
    1 << match c {
        'a'..='z' => n - 'a' as u32,
        '0'..='9' => 26 + n - '0' as u32,
        _ if c.is_ascii() => 36 + n % 12,
        _ => 48 + n % 16,
    }
}

/// Every bit a name's non-ASCII characters could have (they aren't decoded to tell which).
const OTHER_CHARACTERS: u64 = 0xFFFF << 48;

/// What `name_bits` and `Near::distance_ascii` need of each byte, taken as the character it is when a name
/// has no folded copy (as `Words::of` takes it): its bit, its class as Words tells word starts by, and
/// whether a class starts a word after another.
struct ByteTable {
    bit: [u64; 256],
    class: [u8; 256],
    /// By `previous << 5 | class` (a class is five flags).
    starts: [bool; 32 * 32],
}

const ALNUM: u8 = 1;
const ALPHA: u8 = 2;
const NUMERIC: u8 = 4;
const LOWER: u8 = 8;
const UPPER: u8 = 16;

impl ByteTable {
    /// Whether a character of `class` starts a word after one of `previous`, as `Words::of` tells: after
    /// anything but a letter or digit, between letters and digits, and at a capital after a small letter.
    /// Before a name's first character, `previous` is 0 (as after a space): the first starts one.
    fn starts_word(&self, previous: u8, class: u8) -> bool {
        self.starts[(usize::from(previous) << 5) | usize::from(class)]
    }
}

/// Process-wide, because it is built on first use and never changes, so every search on every thread reads one copy.
static BYTES: std::sync::LazyLock<ByteTable> = std::sync::LazyLock::new(|| {
    let mut table = ByteTable {
        bit: [0; 256],
        class: [0; 256],
        starts: [false; 32 * 32],
    };
    for b in 0..=255u8 {
        let c = b as char;
        table.bit[b as usize] = if b.is_ascii() {
            char_bit(b.to_ascii_lowercase() as char)
        } else {
            OTHER_CHARACTERS
        };
        let flag = |yes: bool, flag: u8| if yes { flag } else { 0 };
        table.class[b as usize] = flag(c.is_alphanumeric(), ALNUM)
            | flag(c.is_alphabetic(), ALPHA)
            | flag(c.is_numeric(), NUMERIC)
            | flag(c.is_lowercase(), LOWER)
            | flag(c.is_uppercase(), UPPER);
    }
    for p in 0..32u8 {
        for class in 0..32u8 {
            table.starts[(usize::from(p) << 5) | usize::from(class)] = p & ALNUM == 0
                || (p & ALPHA != 0 && class & NUMERIC != 0)
                || (p & NUMERIC != 0 && class & ALPHA != 0)
                || (p & LOWER != 0 && class & UPPER != 0);
        }
    }
    table
});

/// The characters a name has, and the characters its words start with, as bits (by `char_bit`, case
/// ignored), in one pass without branches: it's done for every name a search for close matches looks at.
/// A byte past ASCII sets every one of `OTHER_CHARACTERS`, so a bit can be wrongly set but never wrongly
/// clear. Words start as `Words::of` tells their starts, each byte taken as the character it is there; a
/// name with a folded copy (Words lays out its characters, not its bytes) counts every character as a
/// start.
fn name_bits(name: &[u8], folded: Option<&[u8]>) -> (u64, u64) {
    let table = &*BYTES;
    if let Some(folded) = folded {
        return (folded.iter().fold(0, |bits, &b| bits | table.bit[b as usize]), !0);
    }
    let (mut bits, mut starts) = (0u64, 0u64);
    let mut previous = 0;
    for &b in name {
        let (bit, class) = (table.bit[b as usize], table.class[b as usize]);
        bits |= bit;
        // The bit when a word starts here, else nothing.
        starts |= bit & 0u64.wrapping_sub(u64::from(table.starts_word(previous, class)));
        previous = class;
    }
    (bits, starts)
}

impl Near {
    fn new(word: Vec<char>, k: u8) -> Self {
        let bits = word.iter().fold(0, |bits, &c| bits | char_bit(c));
        let first = char_bit(word[0]) | word.get(1).map_or(0, |&c| char_bit(c));
        Near { word, k, bits, first }
    }

    /// Whether a name with these characters (`name_bits`) can't be within `k` edits: each of the word's
    /// characters a name lacks takes an edit at least (a change or a drop; added letters and swaps take
    /// none away), so lacking more than `k` of them rules it out before any table is filled.
    fn lacks(&self, bits: u64) -> bool {
        (self.bits & !bits).count_ones() > u32::from(self.k)
    }

    /// Whether no word of a name with these word starts (`name_bits`) starts with the word's first or
    /// second character, the only words `distance` looks at.
    fn no_start(&self, starts: u64) -> bool {
        starts & self.first == 0
    }
}

impl Near {
    /// The fewest edits from the word to the start of a word of the name `words` lays out, if at most `k`.
    fn distance(&self, words: &Words) -> Option<u8> {
        self.distance_in(words.len, |i| words.chars[i], |i| words.starts[i])
    }

    /// `distance` for an ASCII name (one without a folded copy), read where it is: its bytes are the
    /// characters `Words::of` would lay out, and where its words start comes from the byte before.
    fn distance_ascii(&self, name: &[u8]) -> Option<u8> {
        let table = &*BYTES;
        let class = |i: usize| table.class[name[i] as usize];
        let starts = |i: usize| i == 0 || table.starts_word(class(i - 1), class(i));
        self.distance_in(
            name.len().min(MAX_NAME),
            |i| name[i].to_ascii_lowercase() as char,
            starts,
        )
    }

    /// The fewest edits from the word to the start of one of a name's words, if at most `k`: the name's
    /// `len` characters, `at(i)` the i-th (lowercase), and `starts(i)` whether a word starts there. Only
    /// the words starting with the word's first or second character are looked at.
    fn distance_in(&self, len: usize, at: impl Fn(usize) -> char, starts: impl Fn(usize) -> bool) -> Option<u8> {
        let (first, second) = (self.word[0], self.word.get(1).copied());
        let mut best: Option<u8> = None;
        for start in 0..len {
            let c = at(start);
            if (c != first && Some(c) != second) || !starts(start) {
                continue;
            }
            // A prefix more than k letters longer than the word is more than k edits away.
            let end = (start + self.word.len() + self.k as usize).min(len);
            if let Some(d) = prefix_distance(&self.word, end - start, |j| at(start + j), self.k) {
                best = Some(best.map_or(d, |b| b.min(d)));
                // None is closer than the word as typed.
                if d == 0 {
                    break;
                }
            }
        }
        best
    }
}

/// The fewest edits (a letter added, dropped or changed, or two neighbours swapped) that make `word`
/// a prefix of the `len` characters `at` gives, if that's at most `k`. The edit table, a column at a
/// time (the last two kept for swaps), given up at the first column with every cell past `k`: no
/// column after it can come back under (each cell is at most one less than the one beside it in the
/// column before, and a swap reaches back only one column more).
fn prefix_distance(word: &[char], len: usize, at: impl Fn(usize) -> char, k: u8) -> Option<u8> {
    let m = word.len();
    let (mut before, mut last, mut column) = ([0u8; MAX_NEAR + 1], [0u8; MAX_NEAR + 1], [0u8; MAX_NEAR + 1]);
    for (i, cell) in last.iter_mut().enumerate().take(m + 1) {
        *cell = u8::try_from(i).unwrap_or(u8::MAX);
    }
    let mut best = last[m];
    // The character before this column's, for swaps.
    let mut previous = '\0';
    for j in 1..=len {
        let c = at(j - 1);
        column[0] = u8::try_from(j).unwrap_or(u8::MAX);
        let mut lowest = column[0];
        for i in 1..=m {
            let changed = u8::from(word[i - 1] != c);
            let mut d = (last[i] + 1).min(column[i - 1] + 1).min(last[i - 1] + changed);
            if i > 1 && j > 1 && word[i - 1] == previous && word[i - 2] == c {
                d = d.min(before[i - 2] + 1);
            }
            column[i] = d;
            lowest = lowest.min(d);
        }
        best = best.min(column[m]);
        if lowest > k {
            break;
        }
        (before, last) = (last, column);
        previous = c;
    }
    (best <= k).then_some(best)
}

#[derive(Debug, Clone)]
enum Term {
    /// Anywhere in the name; lowercase.
    Contains {
        folded: String,
        ascii: bool,
    },
    Glob(Glob),
    /// Close to the start of a word of the name, with a typo or two.
    Near(Near),
}

#[derive(Debug, Clone)]
struct PathTerm {
    drive: Option<char>,
    term: Term,
}

/// A parsed query: every term must match.
#[derive(Debug, Clone)]
pub struct NameMatcher {
    terms: Vec<Term>,
    paths: Vec<PathTerm>,
    near: bool,
}

impl NameMatcher {
    /// None when the query has no terms.
    #[must_use]
    pub fn new(query: &str) -> Option<Self> {
        let matcher = NameMatcher::from_terms(terms(query));
        (!matcher.terms.is_empty() || !matcher.paths.is_empty()).then_some(matcher)
    }

    /// Every term must match; with none, every name does (a query of filters only).
    #[must_use]
    pub fn from_terms(raw_terms: Vec<String>) -> Self {
        let mut terms = Vec::new();
        let mut paths = Vec::new();
        for raw in raw_terms {
            if is_path_term(&raw) {
                let cleaned = clean_term(&raw);
                let (drive, rest) = match split_drive_term(&cleaned) {
                    Some((d, r)) => (Some(d), r),
                    None => (None, cleaned.trim_start_matches('\\')),
                };
                let term = if rest.is_empty() {
                    Term::Glob(Glob::new("*"))
                } else if rest.contains(['*', '?']) {
                    let pat = if rest.starts_with('*') {
                        rest.to_string()
                    } else {
                        format!("*{rest}")
                    };
                    let pat = if pat.ends_with('*') { pat } else { format!("{pat}*") };
                    Term::Glob(Glob::new(&pat))
                } else {
                    let folded = fold(rest);
                    Term::Contains {
                        ascii: folded.is_ascii(),
                        folded,
                    }
                };
                paths.push(PathTerm { drive, term });
            } else if raw.contains(['*', '?']) {
                terms.push(Term::Glob(Glob::for_name(&raw)));
            } else {
                let folded = fold(&raw);
                terms.push(Term::Contains {
                    ascii: folded.is_ascii(),
                    folded,
                });
            }
        }
        NameMatcher {
            terms,
            paths,
            near: false,
        }
    }

    /// The same terms with typos allowed: each word of 4 letters or more may be an edit or two from
    /// the start of a word of the name (see `edits`); globs, numbers and shorter words match as typed.
    /// None when no word is long enough to have typos looked for.
    #[must_use]
    pub fn near(raw_terms: Vec<String>) -> Option<Self> {
        let mut near = false;
        let mut terms = Vec::new();
        let mut paths = Vec::new();
        for t in raw_terms {
            if is_path_term(&t) {
                paths.extend(NameMatcher::from_terms(vec![t]).paths);
                continue;
            }
            let word: Vec<char> = fold(&t).chars().collect();
            let k = edits(word.len());
            if t.contains(['*', '?']) || k == 0 || word.len() > MAX_NEAR || word.iter().all(|c| c.is_numeric()) {
                terms.extend(NameMatcher::from_terms(vec![t]).terms);
                continue;
            }
            near = true;
            terms.push(Term::Near(Near::new(word, k)));
        }
        near.then_some(NameMatcher {
            terms,
            paths,
            near: true,
        })
    }

    /// Whether this looks for close matches rather than the terms as typed.
    #[must_use]
    pub fn is_near(&self) -> bool {
        self.near
    }

    /// Whether the query includes any path terms (`\` / `/` or `path:`).
    #[must_use]
    pub fn has_paths(&self) -> bool {
        !self.paths.is_empty()
    }

    /// Whether drive `letter` satisfies any drive prefixes in the query's path terms.
    #[must_use]
    pub fn wants_drive(&self, letter: char) -> bool {
        let upper = letter.to_ascii_uppercase();
        self.paths.iter().all(|p| p.drive.is_none_or(|d| d == upper))
    }

    /// Whether `path` (with non-ASCII characters folded to lowercase and `\` separators) matches all
    /// path terms in the query.
    #[must_use]
    pub fn matches_path(&self, path: &[u8]) -> bool {
        self.paths.iter().all(|p| match &p.term {
            Term::Contains { folded: needle, .. } => contains_ascii(path, needle.as_bytes()),
            Term::Glob(glob) => glob.matches(path, None),
            Term::Near(_) => true,
        })
    }

    /// Whether `name` matches the query's name terms. `name` is the name as stored; `folded` its lowercase form,
    /// given when the name isn't ASCII. Path terms are not checked, because a name alone has no path: use
    /// [`NameMatcher::matches_in`] when the path is known.
    #[must_use]
    pub fn matches(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        self.distance(name, folded).is_some()
    }

    /// Matches both name terms against `(name, folded)` and path terms against `path`.
    #[must_use]
    pub fn matches_in(&self, name: &[u8], folded: Option<&[u8]>, path: &[u8]) -> bool {
        self.distance(name, folded).is_some() && self.matches_path(path)
    }

    /// How many edits away the name is, when it matches (0 for terms matched as typed).
    #[must_use]
    pub fn distance(&self, name: &[u8], folded: Option<&[u8]>) -> Option<u32> {
        // Close matches: a name lacking too many of a word's characters, or with no word starting as the word
        // does, is ruled out from a pass over its bytes, before any edit table is filled (most names, on a
        // real drive).
        if self.is_near() && !self.passes_checks(name, folded) {
            return None;
        }
        self.distance_unfiltered(name, folded)
    }

    /// Whether a name gets past the cheap checks `distance` makes for close matches before filling any edit
    /// table: its characters, and the characters its words start with (one pass without branches).
    pub(crate) fn passes_checks(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        let (bits, starts) = name_bits(name, folded);
        self.terms.iter().all(|t| match t {
            Term::Near(near) => !near.lacks(bits) && !near.no_start(starts),
            _ => true,
        })
    }

    /// `distance` without ruling names out by their characters first: what it must always agree with.
    pub(crate) fn distance_unfiltered(&self, name: &[u8], folded: Option<&[u8]>) -> Option<u32> {
        let mut words: Option<Words> = None;
        let mut total = 0;
        for term in &self.terms {
            match term {
                Term::Contains { folded: needle, ascii } => {
                    let found = match folded {
                        None => *ascii && contains_ascii(name, needle.as_bytes()),
                        Some(folded) => memchr::memmem::find(folded, needle.as_bytes()).is_some(),
                    };
                    if !found {
                        return None;
                    }
                }
                Term::Glob(glob) => {
                    if !glob.matches(name, folded) {
                        return None;
                    }
                }
                Term::Near(near) => {
                    let edits = if folded.is_none() {
                        // ASCII names, nearly all of them, are read where they are.
                        near.distance_ascii(name)
                    } else {
                        let words = match &words {
                            Some(words) => words,
                            None => words.insert(Words::of(name, folded)?),
                        };
                        near.distance(words)
                    };
                    total += u32::from(edits?);
                }
            }
        }
        Some(total)
    }
}

/// What fd's `--exclude` skips: a pattern without a separator is a glob over whole names, and a
/// folder that matches is skipped with everything in it; one with a separator is a glob over the
/// path below the searched folder. İ, ı and i are three letters here, as to fd: a search may find more than was
/// typed, but only what is named is left out.
#[derive(Debug, Clone, Default)]
pub struct Excludes {
    names: Vec<Glob>,
    paths: Vec<Glob>,
}

impl Excludes {
    /// Sorts `patterns` into name and path globs, skipping blank ones.
    #[must_use]
    pub fn new(patterns: &[String]) -> Self {
        let mut excludes = Excludes::default();
        for pattern in patterns.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
            let path = pattern.replace('/', "\\");
            let path = path.trim_matches('\\');
            if path.contains('\\') {
                excludes.paths.push(Glob::bounded(path.to_lowercase(), usize::MAX));
            } else if !path.is_empty() {
                excludes.names.push(Glob::bounded(path.to_lowercase(), 4 * MAX_NAME));
            }
        }
        excludes
    }

    /// Whether `name` matches a name pattern, so it is skipped. `folded` is as for `Glob::matches`.
    #[must_use]
    pub fn name(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        if self.names.is_empty() {
            return false;
        }
        let lower = folded.map(|folded| lowercase(name, folded));
        self.names.iter().any(|g| g.matches(name, lower.as_deref()))
    }

    /// Whether any pattern has a separator, so `path` is worth calling.
    #[must_use]
    pub fn has_paths(&self) -> bool {
        !self.paths.is_empty()
    }

    /// `relative` is a path below the searched folder, with `\` separators.
    #[must_use]
    pub fn path(&self, relative: &str) -> bool {
        let lower = (!relative.is_ascii()).then(|| relative.to_lowercase());
        self.paths
            .iter()
            .any(|g| g.matches(relative.as_bytes(), lower.as_deref().map(str::as_bytes)))
    }
}

/// `name` in lowercase. Its `folded` form is that already, unless one of the letters that [`fold`] makes an i is in it.
fn lowercase<'f>(name: &[u8], folded: &'f [u8]) -> Cow<'f, [u8]> {
    // İ, ı and the combining dot, two bytes each in UTF-8.
    let changed = |pair: &[u8]| matches!(pair, [0xC4, 0xB0 | 0xB1] | [0xCC, 0x87]);
    if name.windows(2).any(changed) {
        Cow::Owned(wtf8::lossy(name).to_lowercase().into_bytes())
    } else {
        Cow::Borrowed(folded)
    }
}

/// Hidden the way fd sees it: the hidden attribute, or a name starting with a dot.
#[must_use]
pub fn is_hidden(attrs: u32, name: &[u8]) -> bool {
    attrs & 0x2 != 0 || name.first() == Some(&b'.')
}

#[cfg(test)]
mod tests;
