//! Name matching with the meaning the app's fd search has, so either engine answers a query the same
//! way: every term must match the name, case-insensitively; a term with `*` or `?` is a glob over the
//! whole name, any other term matches anywhere in it; "double quotes" keep spaces inside one term.
//!
//! Names are matched as UTF-8 bytes. ASCII names (the vast majority) are compared without folding;
//! the index keeps a lowercase copy of every other name, so matching never allocates.
//!
//! Filters narrow the matches Everything-style ([`parse`]): `ext:`, `size:`, `dm:`, `file:` and
//! `folder:`. The index applies them itself, and the app turns them into fd's flags.

use crate::num;

/// Splits a query into terms; "double quotes" keep spaces in one term.
#[must_use]
pub fn terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in query.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    terms.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

/// The lowercase form names and terms are compared in.
#[must_use]
pub fn fold(text: &str) -> String {
    text.to_lowercase()
}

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
pub struct Glob {
    tokens: Vec<Token<char>>,
}

impl Glob {
    #[must_use]
    pub fn new(pattern: &str) -> Self {
        let tokens = fold(pattern)
            .chars()
            .map(|c| match c {
                '*' => Token::Star,
                '?' => Token::One,
                c => Token::Lit(c),
            })
            .collect();
        Glob { tokens }
    }

    /// `name` is the name as stored; `folded` its lowercase form, given when the name isn't ASCII.
    #[must_use]
    pub fn matches(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        glob(&self.tokens, folded.unwrap_or(name))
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

/// Classic wildcard matching over UTF-8 that backtracks to the last star only: linear for one star,
/// never worse than the product of the lengths. ASCII letters in `text` compare case-insensitively
/// (the pattern is lowercase), so ASCII names need no folded copy.
fn glob(pattern: &[Token<char>], text: &[u8]) -> bool {
    // Bytes `c` takes at the start of `rest`, if it's there.
    let literal = |c: char, rest: &[u8]| -> Option<usize> {
        if c.is_ascii() {
            (rest.first()?.to_ascii_lowercase() == c as u8).then_some(1)
        } else {
            let mut buf = [0; 4];
            let encoded = c.encode_utf8(&mut buf).as_bytes();
            rest.starts_with(encoded).then_some(encoded.len())
        }
    };
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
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

/// Whether `hay` contains `needle` (lowercase ASCII), ignoring ASCII case.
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

/// How many edits a word of a search for close matches may be from a name's: one from 4 letters, two
/// from 8 (as search engines allow typos); a shorter word must be there as typed.
#[must_use]
pub fn edits(letters: usize) -> u8 {
    match letters {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Words longer than this aren't matched with typos.
const MAX_NEAR: usize = 32;
/// Names are at most 255 UTF-16 units: no more characters than this.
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

/// A word of a search for close matches: found within `k` edits of the start of one of a name's
/// words (prefix, so "reprot" finds "Reports"). A typo in the first letter isn't looked for, only a
/// swap of the first two.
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
        self.starts[usize::from(previous) << 5 | usize::from(class)]
    }
}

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
            table.starts[usize::from(p) << 5 | usize::from(class)] = p & ALNUM == 0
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

/// Whether a query term matches against the item's path rather than its base name alone: any term
/// containing a path separator (`\` or `/`) or starting with `path:`.
#[must_use]
pub fn is_path_term(term: &str) -> bool {
    term.contains(['\\', '/']) || after_path_key(term).is_some()
}

/// What follows `path:` (in any case), in a term that starts with it.
fn after_path_key(term: &str) -> Option<&str> {
    let (key, rest) = term.split_at_checked(5)?;
    key.eq_ignore_ascii_case("path:").then_some(rest)
}

/// Normalizes a path term (`/` to `\`, strips `path:` and `\\?\`, collapses duplicate slashes, and
/// trims a trailing backslash below the root); leaves plain name terms unchanged.
#[must_use]
pub fn clean_term(term: &str) -> String {
    if !is_path_term(term) {
        return term.to_string();
    }
    let rest = after_path_key(term).unwrap_or(term);
    let rest = rest.strip_prefix(r"\\?\").unwrap_or(rest);
    let mut out = String::with_capacity(rest.len());
    let mut prev_slash = false;
    for (i, c) in rest.chars().enumerate() {
        let c = if c == '/' { '\\' } else { c };
        if c == '\\' {
            if prev_slash && i > 1 {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        out.push(c);
    }
    while out.len() > 1 && out.ends_with('\\') && !(out.len() == 3 && out.as_bytes()[1] == b':') {
        out.pop();
    }
    out
}

/// Splits a drive prefix (`C:` or `C:\Users\me`) into the uppercase drive letter and the path below the root.
pub fn split_drive_term(term: &str) -> Option<(char, &str)> {
    let (drive, rest) = term.split_once(':')?;
    let letter = drive.parse::<char>().ok().filter(char::is_ascii_alphabetic)?;
    if !(rest.is_empty() || rest.starts_with(['\\', '/'])) {
        return None;
    }
    Some((letter.to_ascii_uppercase(), rest.trim_start_matches(['\\', '/'])))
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
                terms.push(Term::Glob(Glob::new(&raw)));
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

    /// `name` is the name as stored; `folded` its lowercase form, given when the name isn't ASCII.
    #[must_use]
    pub fn matches(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        self.distance(name, folded).is_some() && (self.paths.is_empty() || self.matches_path(folded.unwrap_or(name)))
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

/// What a query asks of items besides their names: `ext:pdf` (or `ext:jpg;png`), `size:>10mb`
/// (`>`, `>=`, `<`, `<=` or exactly; b, kb, mb, gb, tb in 1024s, as Explorer counts), `dm:7d` (modified
/// in the last 7 days; h, d, w, y) or `dm:>1y` (before that), and `file:` or `folder:`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filters {
    /// Lowercase extensions without the dot; a name needs one of them.
    pub exts: Vec<String>,
    /// Files only, of at least and at most this many bytes.
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Modified less than, or more than, this many seconds ago.
    pub newer_than: Option<u64>,
    pub older_than: Option<u64>,
    pub kind: Option<Kind>,
    /// What photos, videos and songs say of themselves (`Prop`), which the app reads: the index and fd
    /// are given the query `without_props`.
    pub props: Vec<Prop>,
    /// Glint's tags (`tag:work`, `tag:red;blue`): each group needs one of its tags (any case).
    pub tags: Vec<Vec<String>>,
    /// `label:`, `tag:`, `comment:` and `has:`, and their `!` forms: asked of the record's marks.
    pub marks: MarksFilter,
}

/// What `has:` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    Label,
    Tag,
    Comment,
    Mark,
}

/// One side of a marks filter: every term of it must hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MarkTerms {
    /// `label:`: groups of names, any one of which will do.
    pub labels: Vec<Vec<String>>,
    /// `tag:`: groups the same way; a label answers too.
    pub tags: Vec<Vec<String>>,
    /// `comment:`: words or phrases, every one in the comment.
    pub words: Vec<String>,
    pub has: Vec<Has>,
}

impl MarkTerms {
    fn is_empty(&self) -> bool {
        self.labels.is_empty() && self.tags.is_empty() && self.words.is_empty() && self.has.is_empty()
    }
}

/// `label:`, `tag:`, `comment:` and `has:` (`yes`), and the same after `!` (`no`). Every name, word and phrase is
/// kept folded, so `accepts` folds only the item's side.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MarksFilter {
    pub yes: MarkTerms,
    pub no: MarkTerms,
}

impl MarksFilter {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.yes.is_empty() && self.no.is_empty()
    }

    /// Whether an item with these marks is wanted: `label` and `comment` are "" for none, `tags` one a line.
    pub fn accepts(&self, label: &str, tags: &str, comment: &str) -> bool {
        if self.is_empty() {
            return true;
        }
        let (yes, no) = (&self.yes, &self.no);
        let raw_label = label.trim();
        let has_label = !raw_label.is_empty();
        let has_tag = tags.lines().any(|t| !t.trim().is_empty());
        let has_comment = !comment.is_empty();
        let has = |h: &Has| match h {
            Has::Label => has_label,
            Has::Tag => has_tag,
            Has::Comment => has_comment,
            Has::Mark => has_label || has_tag || has_comment,
        };
        if !yes.has.iter().all(has) || no.has.iter().any(has) {
            return false;
        }
        let need_label = !yes.labels.is_empty() || !no.labels.is_empty() || !yes.tags.is_empty() || !no.tags.is_empty();
        let folded_label = if need_label && has_label {
            fold(raw_label)
        } else {
            String::new()
        };
        let label_in = |group: &Vec<String>| !folded_label.is_empty() && group.contains(&folded_label);
        if !yes.labels.iter().all(label_in) || no.labels.iter().any(label_in) {
            return false;
        }
        if !yes.tags.is_empty() || !no.tags.is_empty() {
            let folded_tags: Vec<String> = tags
                .lines()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(fold)
                .collect();
            let tag_in = |group: &Vec<String>| label_in(group) || folded_tags.iter().any(|t| group.contains(t));
            if !yes.tags.iter().all(tag_in) || no.tags.iter().any(tag_in) {
                return false;
            }
        }
        if !yes.words.is_empty() || !no.words.is_empty() {
            let folded_comment = if has_comment { fold(comment) } else { String::new() };
            let word = |w: &String| folded_comment.contains(w.as_str());
            if !yes.words.iter().all(word) || no.words.iter().any(word) {
                return false;
            }
        }
        true
    }

    /// This filter with the names nothing has replaced by the nearest that something has; None when none is.
    #[must_use]
    pub fn nearest(&self, labels: &[&str], tags: &[&str]) -> Option<MarksFilter> {
        let labels: Vec<String> = labels.iter().map(|l| fold(l)).collect();
        // A tag: also answers to a label.
        let tags: Vec<String> = tags.iter().map(|t| fold(t)).chain(labels.iter().cloned()).collect();
        let mut out = self.clone();
        let a = near_groups(&mut out.yes.labels, &labels);
        let b = near_groups(&mut out.yes.tags, &tags);
        (a || b).then_some(out)
    }
}

/// Replaces each group none of whose names is known by the known names nearest to its names; whether any changed.
fn near_groups(groups: &mut [Vec<String>], known: &[String]) -> bool {
    let mut changed = false;
    for group in groups {
        if group.iter().any(|n| known.contains(n)) {
            continue;
        }
        let mut next: Vec<String> = Vec::new();
        for name in group.iter() {
            let near = nearest_names(name, known);
            if near.is_empty() {
                next.push(name.clone());
            } else {
                changed = true;
                next.extend(near);
            }
        }
        next.dedup();
        *group = next;
    }
    changed
}

/// The known names within the allowance of `name`, those at the smallest distance only.
fn nearest_names(name: &str, known: &[String]) -> Vec<String> {
    let a: Vec<char> = name.chars().collect();
    let allowed = usize::from(edits(a.len()));
    let mut best = usize::MAX;
    let mut found: Vec<String> = Vec::new();
    for k in known {
        let b: Vec<char> = k.chars().collect();
        if allowed == 0 || a.len().abs_diff(b.len()) > allowed || a.len() > MAX_NEAR || b.len() > MAX_NEAR {
            continue;
        }
        let Some(d) = name_distance(&a, &b).filter(|&d| d <= allowed) else {
            continue;
        };
        if d < best {
            best = d;
            found.clear();
        }
        if d == best && !found.contains(k) {
            found.push(k.clone());
        }
    }
    found
}

/// The fewest of inserting a letter, dropping one, changing one or swapping two neighbours that turn `a` into
/// `b`; None when their first letters differ (unless the first two are swapped).
fn name_distance(a: &[char], b: &[char]) -> Option<usize> {
    let (a0, a1, b0, b1) = (a.first(), a.get(1), b.first(), b.get(1));
    if a0 != b0 && !(a0 == b1 && a1 == b0 && a0.is_some()) {
        return None;
    }
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    Some(d[a.len()][b.len()])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Files,
    Folders,
}

/// What a photo, video or song says of itself: `width:>1920` and `height:` in pixels, `duration:>5m`
/// (seconds, or s, m, h, or 1:30), `taken:2024` (2024-06, 2024-06-15, after `>` or `<` too, or 7d and
/// >1y as dm: goes), and `camera:`, `artist:` and `album:` with some of their text (any case).
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Width(Range),
    Height(Range),
    /// In seconds.
    Duration(Range),
    Taken(Taken),
    Camera(String),
    Artist(String),
    Album(String),
}

/// At least and at most, both included.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Range {
    pub min: Option<u64>,
    pub max: Option<u64>,
}

impl Range {
    #[must_use]
    pub fn holds(&self, n: u64) -> bool {
        self.min.is_none_or(|min| n >= min) && self.max.is_none_or(|max| n <= max)
    }
}

/// A day (year, month, day), at midnight where the app is.
pub type Day = (i32, u32, u32);

/// When something was taken: from one day (included) to another (not), or more or less than so many
/// seconds ago.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Taken {
    Days { from: Option<Day>, to: Option<Day> },
    Within(u64),
    Before(u64),
}

/// The keys of `Prop`s.
const PROPS: &[&str] = &["width", "height", "duration", "taken", "camera", "artist", "album"];

impl Filters {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.exts.is_empty()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && self.newer_than.is_none()
            && self.older_than.is_none()
            && self.kind.is_none()
            && self.props.is_empty()
            && self.tags.is_empty()
            && self.marks.is_empty()
    }

    /// `file:`, or a size or a `Prop`, which only files have.
    #[must_use]
    pub fn files_only(&self) -> bool {
        self.kind == Some(Kind::Files) || self.min_size.is_some() || self.max_size.is_some() || !self.props.is_empty()
    }

    /// Whether an item passes by name, size and date. Marks are asked of `marks`, with the record's.
    /// `folded` is its name's lowercase form when the name isn't ASCII, and
    /// `age` how many seconds ago it was modified.
    #[must_use]
    pub fn accepts(&self, name: &[u8], folded: Option<&[u8]>, dir: bool, size: u64, age: i64) -> bool {
        if (dir && self.files_only()) || (!dir && self.kind == Some(Kind::Folders)) {
            return false;
        }
        let name = folded.unwrap_or(name);
        let ext = |ext: &String| {
            name.len() > ext.len()
                && name[name.len() - ext.len() - 1] == b'.'
                && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
        };
        (self.exts.is_empty() || self.exts.iter().any(ext))
            && self.min_size.is_none_or(|min| size >= min)
            && self.max_size.is_none_or(|max| size <= max)
            && self
                .newer_than
                .is_none_or(|secs| age < i64::try_from(secs).unwrap_or(i64::MAX))
            && self
                .older_than
                .is_none_or(|secs| age > i64::try_from(secs).unwrap_or(i64::MAX))
    }
}

/// A filter that doesn't read right. Its text is for whoever typed it: the term, and how the filter goes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryError {
    #[error("“label:”: give a label, like label:important or label:red;orange")]
    NoLabel,
    #[error("“tag:”: give a tag, like tag:work or tag:red;blue")]
    NoTag,
    #[error("“comment:”: give a word, like comment:invoice or comment:\"second draft\"")]
    NoComment,
    #[error("“path:”: give part of a folder or file path, like path:Users\\me")]
    NoPath,
    #[error("“{0}”: has: takes label, tag, comment or mark")]
    Has(String),
    #[error("“{0}”: a size goes like size:>10mb or size:<=1gb")]
    Size(String),
    #[error("“{0}”: a time goes like dm:7d (the last 7 days) or dm:>1y (before that)")]
    Modified(String),
    #[error("“{0}”: pixels go like width:>1920 or height:<=1080")]
    Pixels(String),
    #[error("“{0}”: a length goes like duration:>5m, duration:<30s or duration:>1:30")]
    Duration(String),
    #[error("“{0}”: a date goes like taken:2024, taken:2024-06-15, taken:>2023-06 or taken:7d")]
    Date(String),
}

/// A query's name terms and its filters. A `word:` term that isn't a filter stays a name term (which
/// can't match: names can't hold a colon); a filter that doesn't read right is an error saying how
/// it goes.
///
/// # Errors
///
/// A `QueryError` for a filter that doesn't read right: a `size:`, `dm:`, `has:` or property term that can't be
/// understood, or an empty `label:`, `tag:`, `comment:` or `path:`.
pub fn parse(query: &str) -> Result<(Vec<String>, Filters), QueryError> {
    let mut names = Vec::new();
    let mut filters = Filters::default();
    for term in terms(query) {
        let Some((key, value)) = term.split_once(':') else {
            names.push(term);
            continue;
        };
        let (not, mark_key) = match key.strip_prefix('!') {
            Some(k) => (true, k),
            None => (false, key),
        };
        let mark_key = mark_key.to_ascii_lowercase();
        if MARK_KEYS.contains(&mark_key.as_str()) {
            add_mark_filter(&mut filters, &mark_key, not, value, &term)?;
            continue;
        }
        match key.to_ascii_lowercase().as_str() {
            "ext" => filters.exts.extend(
                value
                    .split([';', ','])
                    .map(|e| e.trim().trim_start_matches('.').to_lowercase())
                    .filter(|e| !e.is_empty()),
            ),
            "size" => {
                let (op, amount) = split_op(value);
                let bytes = size(amount).ok_or_else(|| QueryError::Size(term.clone()))?;
                match op {
                    ">" => filters.min_size = Some(bytes.saturating_add(1)),
                    ">=" => filters.min_size = Some(bytes),
                    "<" => filters.max_size = Some(bytes.saturating_sub(1)),
                    "<=" => filters.max_size = Some(bytes),
                    _ => (filters.min_size, filters.max_size) = (Some(bytes), Some(bytes)),
                }
            }
            "dm" => {
                let (op, amount) = split_op(value);
                let secs = duration(amount).ok_or_else(|| QueryError::Modified(term.clone()))?;
                if op.starts_with('>') {
                    filters.older_than = Some(secs);
                } else {
                    filters.newer_than = Some(secs);
                }
            }
            "tag" | "tags" => {
                let any: Vec<String> = value
                    .split([';', ','])
                    .map(|t| t.trim().trim_matches('"').to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                if any.is_empty() {
                    return Err(QueryError::NoTag);
                }
                filters.tags.push(any);
            }
            "file" | "files" if value.is_empty() => filters.kind = Some(Kind::Files),
            "folder" | "folders" if value.is_empty() => filters.kind = Some(Kind::Folders),
            "path" => {
                let v = value.trim();
                if v.is_empty() {
                    return Err(QueryError::NoPath);
                }
                names.push(format!("path:{v}"));
            }
            key if PROPS.contains(&key) => filters
                .props
                .push(prop(key, value).ok_or_else(|| prop_error(key, term.clone()))?),
            _ => names.push(term),
        }
    }
    Ok((names, filters))
}

/// Adds one `label:`, `tag:`, `comment:` or `has:` term (`not`: after a `!`) to the marks filter.
///
/// # Errors
///
/// The `QueryError` for a term that is empty or doesn't read right, as `parse` gives it.
fn add_mark_filter(
    filters: &mut Filters,
    mark_key: &str,
    not: bool,
    value: &str,
    term: &str,
) -> Result<(), QueryError> {
    let side = if not {
        &mut filters.marks.no
    } else {
        &mut filters.marks.yes
    };
    match mark_key {
        "label" | "lbl" => {
            let any: Vec<String> = value
                .split(';')
                .map(|l| fold(l.trim().trim_matches('"').trim()))
                .filter(|l| !l.is_empty())
                .collect();
            if any.is_empty() {
                return Err(QueryError::NoLabel);
            }
            side.labels.push(any);
        }
        "tag" | "tags" => {
            let any: Vec<String> = value
                .split([';', ','])
                .map(|t| fold(t.trim().trim_matches('"')))
                .filter(|t| !t.is_empty())
                .collect();
            if any.is_empty() {
                return Err(QueryError::NoTag);
            }
            if !not {
                filters.tags.push(
                    value
                        .split([';', ','])
                        .map(|t| t.trim().trim_matches('"').to_string())
                        .filter(|t| !t.is_empty())
                        .collect(),
                );
            }
            let side = if not {
                &mut filters.marks.no
            } else {
                &mut filters.marks.yes
            };
            side.tags.push(any);
        }
        "comment" | "cmt" => {
            let word = fold(value.trim());
            if word.is_empty() {
                return Err(QueryError::NoComment);
            }
            side.words.push(word);
        }
        _ => side.has.push(match fold(value.trim()).as_str() {
            "label" => Has::Label,
            "tag" | "tags" => Has::Tag,
            "comment" => Has::Comment,
            "mark" | "marks" => Has::Mark,
            _ => return Err(QueryError::Has(term.to_string())),
        }),
    }
    Ok(())
}

/// The keys of the marks filter (each also after `!`).
const MARK_KEYS: &[&str] = &["label", "lbl", "tag", "tags", "comment", "cmt", "has"];

/// A property filter that doesn't read right.
fn prop_error(key: &str, term: String) -> QueryError {
    match key {
        "width" | "height" => QueryError::Pixels(term),
        "duration" => QueryError::Duration(term),
        _ => QueryError::Date(term),
    }
}

fn prop(key: &str, value: &str) -> Option<Prop> {
    let text = || value.trim().to_lowercase();
    Some(match key {
        "width" => Prop::Width(range(value, |n| n.parse().ok())?),
        "height" => Prop::Height(range(value, |n| n.parse().ok())?),
        "duration" => Prop::Duration(range(value, seconds)?),
        "taken" => Prop::Taken(taken(value)?),
        "camera" => Prop::Camera(text()),
        "artist" => Prop::Artist(text()),
        _ => Prop::Album(text()),
    })
}

/// `>1920`, `<=1080` or `1080` (exactly), each number read by `number`.
fn range(value: &str, number: impl Fn(&str) -> Option<u64>) -> Option<Range> {
    let (op, amount) = split_op(value);
    let n = number(amount)?;
    Some(match op {
        ">" => Range {
            min: Some(n.saturating_add(1)),
            max: None,
        },
        ">=" => Range {
            min: Some(n),
            max: None,
        },
        "<" => Range {
            min: None,
            max: Some(n.checked_sub(1)?),
        },
        "<=" => Range {
            min: None,
            max: Some(n),
        },
        "" | "=" => Range {
            min: Some(n),
            max: Some(n),
        },
        _ => return None,
    })
}

/// "90" or "90s", "5m", "1.5h", "1:30" or "1:02:03", in seconds.
fn seconds(text: &str) -> Option<u64> {
    if text.contains(':') {
        return text.split(':').try_fold(0u64, |total, part| {
            (part.len() <= 2 || total == 0)
                .then(|| part.parse::<u64>().ok())
                .flatten()
                .map(|n| total * 60 + n)
        });
    }
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let number: f64 = number.parse().ok()?;
    let unit = match unit.to_ascii_lowercase().as_str() {
        "" | "s" | "sec" => 1.0,
        "m" | "min" => 60.0,
        "h" | "hr" => 3600.0,
        _ => return None,
    };
    Some(num::saturating_u64((number * unit).round()))
}

fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `2024`, `2024-06` or `2024-06-15`: the first day of that year, month or day, and the first day after.
fn period(text: &str) -> Option<(Day, Day)> {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |part: &str, digits: usize| {
        (part.len() == digits && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let year = i32::try_from(number(parts.first()?, 4)?).ok()?;
    Some(match parts[1..] {
        [] => ((year, 1, 1), (year + 1, 1, 1)),
        [month] => {
            let month = number(month, 2).filter(|m| (1..=12).contains(m))?;
            (
                (year, month, 1),
                if month == 12 {
                    (year + 1, 1, 1)
                } else {
                    (year, month + 1, 1)
                },
            )
        }
        [month, day] => {
            let month = number(month, 2).filter(|m| (1..=12).contains(m))?;
            let day = number(day, 2).filter(|d| (1..=days_in(year, month)).contains(d))?;
            let next = if day < days_in(year, month) {
                (year, month, day + 1)
            } else if month < 12 {
                (year, month + 1, 1)
            } else {
                (year + 1, 1, 1)
            };
            ((year, month, day), next)
        }
        _ => return None,
    })
}

/// `taken:`'s value: a period (in it, or `>` after it, `>=` from it, `<` before it, `<=` to its end),
/// or an age as dm: takes it (`7d` within it, `>1y` before it).
fn taken(value: &str) -> Option<Taken> {
    let (op, amount) = split_op(value);
    if let Some(secs) = duration(amount) {
        return Some(if op.starts_with('>') {
            Taken::Before(secs)
        } else {
            Taken::Within(secs)
        });
    }
    let (start, end) = period(amount)?;
    let (from, to) = match op {
        "" | "=" => (Some(start), Some(end)),
        ">" => (Some(end), None),
        ">=" => (Some(start), None),
        "<" => (None, Some(start)),
        "<=" => (None, Some(end)),
        _ => return None,
    };
    Some(Taken::Days { from, to })
}

/// The query without its `Prop` filters, for the index and fd, which can't read them.
#[must_use]
pub fn without_props(query: &str) -> String {
    terms(query)
        .into_iter()
        .filter(|t| {
            !t.split_once(':')
                .is_some_and(|(key, _)| PROPS.contains(&key.to_ascii_lowercase().as_str()))
        })
        .map(|t| {
            if t.contains(char::is_whitespace) {
                format!("\"{t}\"")
            } else {
                t
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The query without its `tag:` terms, for what can't read tags (fd).
#[must_use]
pub fn without_tags(query: &str) -> String {
    terms(query)
        .into_iter()
        .filter(|t| {
            !t.split_once(':')
                .is_some_and(|(key, _)| matches!(key.to_ascii_lowercase().as_str(), "tag" | "tags"))
        })
        .map(|t| {
            if t.contains(char::is_whitespace) {
                format!("\"{t}\"")
            } else {
                t
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The query without its marks terms (`label:`, `tag:`, `comment:`, `has:`, with or without `!`), for what can't
/// read marks (fd).
#[must_use]
pub fn without_marks(query: &str) -> String {
    terms(query)
        .into_iter()
        .filter(|t| {
            !t.split_once(':').is_some_and(|(key, _)| {
                MARK_KEYS.contains(&key.strip_prefix('!').unwrap_or(key).to_ascii_lowercase().as_str())
            })
        })
        .map(|t| {
            if t.contains(char::is_whitespace) {
                format!("\"{t}\"")
            } else {
                t
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `>=10mb` → (">=", "10mb").
fn split_op(value: &str) -> (&str, &str) {
    value.split_at(
        value
            .find(|c: char| !matches!(c, '<' | '>' | '='))
            .unwrap_or(value.len()),
    )
}

/// "10mb", "1.5gb" or "300" (bytes), in bytes.
fn size(text: &str) -> Option<u64> {
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let number: f64 = number.parse().ok()?;
    let unit: u64 = match unit.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    Some(num::saturating_u64(number * num::nearest_f64(unit)))
}

/// "12h", "7d", "2w" or "1y", in seconds.
fn duration(text: &str) -> Option<u64> {
    let at = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let number: u64 = number.parse().ok()?;
    let unit = match unit.to_ascii_lowercase().as_str() {
        "h" => 3600,
        "d" => 86_400,
        "w" => 7 * 86_400,
        "y" => 365 * 86_400,
        _ => return None,
    };
    number.checked_mul(unit)
}

/// What fd's `--exclude` skips: a pattern without a separator is a glob over whole names, and a
/// folder that matches is skipped with everything in it; one with a separator is a glob over the
/// path below the searched folder.
#[derive(Debug, Clone, Default)]
pub struct Excludes {
    names: Vec<Glob>,
    paths: Vec<Glob>,
}

impl Excludes {
    #[must_use]
    pub fn new(patterns: &[String]) -> Self {
        let mut excludes = Excludes::default();
        for pattern in patterns.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
            let path = pattern.replace('/', "\\");
            let path = path.trim_matches('\\');
            if path.contains('\\') {
                excludes.paths.push(Glob::new(path));
            } else if !path.is_empty() {
                excludes.names.push(Glob::new(path));
            }
        }
        excludes
    }

    #[must_use]
    pub fn name(&self, name: &[u8], folded: Option<&[u8]>) -> bool {
        self.names.iter().any(|g| g.matches(name, folded))
    }

    #[must_use]
    pub fn has_paths(&self) -> bool {
        !self.paths.is_empty()
    }

    /// `relative` is a path below the searched folder, with `\` separators.
    #[must_use]
    pub fn path(&self, relative: &str) -> bool {
        let folded = (!relative.is_ascii()).then(|| fold(relative));
        self.paths
            .iter()
            .any(|g| g.matches(relative.as_bytes(), folded.as_deref().map(str::as_bytes)))
    }
}

/// Hidden the way fd sees it: the hidden attribute, or a name starting with a dot.
#[must_use]
pub fn is_hidden(attrs: u32, name: &[u8]) -> bool {
    attrs & 0x2 != 0 || name.first() == Some(&b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, name: &str) -> bool {
        let folded = (!name.is_ascii()).then(|| fold(name));
        NameMatcher::new(query)
            .unwrap()
            .matches(name.as_bytes(), folded.as_deref().map(str::as_bytes))
    }

    #[test]
    fn reads_filters_and_applies_them() {
        let (names, f) = parse("report ext:PDF;.docx size:>10mb dm:7d").unwrap();
        assert_eq!(names, ["report"]);
        assert_eq!(f.exts, ["pdf", "docx"]);
        assert_eq!(
            (f.min_size, f.max_size, f.newer_than),
            (Some((10 << 20) + 1), None, Some(7 * 86_400))
        );
        assert!(f.accepts(b"Q3.PDF", None, false, 11 << 20, 3600));
        assert!(
            !f.accepts(b"Q3.pdf", None, false, 10 << 20, 3600),
            "not bigger than 10 MB"
        );
        assert!(!f.accepts(b"Q3.pdf", None, false, 11 << 20, 8 * 86_400), "too old");
        assert!(!f.accepts(b"Q3.pdf", None, true, 11 << 20, 3600), "a size means files");
        assert!(!f.accepts(b"Q3.pdfx", None, false, 11 << 20, 3600));
        let (names, f) = parse("folder: dm:>1y size:<=1.5gb").unwrap();
        assert_eq!(names, Vec::<String>::new());
        assert_eq!(
            (f.kind, f.older_than, f.max_size),
            (Some(Kind::Folders), Some(365 * 86_400), Some(3 << 29))
        );
        // A size makes it files only, so folder: and size: together match nothing.
        assert!(!f.accepts(b"old", None, true, 0, 400 * 86_400));
        assert_eq!(parse("C:x \"a:b\"").unwrap().0, ["C:x", "a:b"], "not filters: names");
        assert!(parse("size:big").is_err() && parse("dm:7").is_err() && parse("size:").is_err());
        assert_eq!(
            parse("ext: file:").unwrap().1,
            Filters {
                kind: Some(Kind::Files),
                ..Default::default()
            }
        );
    }

    #[test]
    fn reads_what_photos_videos_and_songs_say() {
        let props = |query: &str| parse(query).unwrap().1.props;
        let range = |min, max| Range { min, max };
        assert_eq!(
            props("width:>1920 height:<=1080"),
            [
                Prop::Width(range(Some(1921), None)),
                Prop::Height(range(None, Some(1080)))
            ]
        );
        assert_eq!(props("width:4000"), [Prop::Width(range(Some(4000), Some(4000)))]);
        assert_eq!(
            props("duration:>5m duration:<=1:30 duration:<1.5h duration:90"),
            [
                Prop::Duration(range(Some(301), None)),
                Prop::Duration(range(None, Some(90))),
                Prop::Duration(range(None, Some(5399))),
                Prop::Duration(range(Some(90), Some(90))),
            ]
        );
        let days = |from, to| Prop::Taken(Taken::Days { from, to });
        assert_eq!(props("taken:2024"), [days(Some((2024, 1, 1)), Some((2025, 1, 1)))]);
        assert_eq!(props("taken:2024-12"), [days(Some((2024, 12, 1)), Some((2025, 1, 1)))]);
        assert_eq!(
            props("taken:2024-02-29"),
            [days(Some((2024, 2, 29)), Some((2024, 3, 1)))],
            "a leap day"
        );
        assert_eq!(
            props("taken:2023-12-31"),
            [days(Some((2023, 12, 31)), Some((2024, 1, 1)))]
        );
        assert_eq!(
            props("taken:>2023-06 taken:<=2024"),
            [days(Some((2023, 7, 1)), None), days(None, Some((2025, 1, 1)))]
        );
        assert_eq!(
            props("taken:>=2024-06-15 taken:<2020"),
            [days(Some((2024, 6, 15)), None), days(None, Some((2020, 1, 1)))]
        );
        assert_eq!(
            props("taken:7d taken:>1y"),
            [
                Prop::Taken(Taken::Within(7 * 86_400)),
                Prop::Taken(Taken::Before(365 * 86_400))
            ]
        );
        assert_eq!(
            props(r#"Camera:"EOS R5" artist:Beatles album:"#),
            [
                Prop::Camera("eos r5".into()),
                Prop::Artist("beatles".into()),
                Prop::Album(String::new())
            ]
        );
        for bad in [
            "width:wide",
            "width:<0",
            "height:>",
            "duration:5x",
            "duration:1:300",
            "taken:2023-02-29",
            "taken:2024-13",
            "taken:24",
            "taken:yesterday",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let (names, filters) = parse("holiday width:>1000 ext:jpg").unwrap();
        assert_eq!(
            (names, filters.exts.clone(), filters.files_only()),
            (vec!["holiday".to_string()], vec!["jpg".to_string()], true)
        );
        assert_eq!(
            without_props(r#"holiday "q3 final" width:>1000 ext:jpg Taken:2024 "camera:eos r5""#),
            r#"holiday "q3 final" ext:jpg"#
        );
        assert_eq!(without_props("artist:x"), "");
    }

    #[test]
    fn path_terms_match_where_items_are() {
        assert!(
            is_path_term(r"src\lib")
                && is_path_term("src/lib")
                && is_path_term("PATH:docs")
                && !is_path_term("report.pdf")
        );
        assert_eq!(clean_term("path:C://Users//me/"), r"C:\Users\me");
        assert_eq!(clean_term(r"\\?\C:\"), r"C:\", "a root keeps its backslash");
        assert_eq!(clean_term("report"), "report", "names are left alone");
        assert_eq!(parse("path:src main").unwrap().0, ["path:src", "main"]);
        assert!(parse("path:").is_err());
        // An item's path as the index builds it: its folders below the root and its name, by `\`.
        let m = NameMatcher::new("src/lib main").unwrap();
        assert!(m.has_paths() && m.wants_drive('c'));
        assert!(m.matches_in(b"main.rs", None, br"Repo\SRC\lib\main.rs"));
        assert!(!m.matches_in(b"main.rs", None, br"Repo\src\main.rs"));
        // A drive keeps to that drive, and a glob is matched against the whole path.
        let m = NameMatcher::new(r"D:\photos\*.jpg").unwrap();
        assert!(m.wants_drive('d') && !m.wants_drive('C'));
        assert!(m.matches_path(br"photos\2024\beach.jpg") && !m.matches_path(br"music\beach.jpg"));
    }

    #[test]
    fn splits_terms_with_quotes() {
        assert_eq!(terms(r#"  report "q3 final"  pdf "#), ["report", "q3 final", "pdf"]);
        assert_eq!(terms("   "), Vec::<String>::new());
        assert!(NameMatcher::new(" \t ").is_none());
    }

    #[test]
    fn every_term_must_match_anywhere_ignoring_case() {
        assert!(matches("budget 2026", "Budget-2026.xlsx"));
        assert!(matches("BUDGET", "q1 budget.xlsx"));
        assert!(!matches("budget 2025", "Budget-2026.xlsx"));
        assert!(matches(r#""q3 final""#, "Report Q3 Final.pdf"));
        assert!(!matches(r#""q3 final""#, "q3-final.pdf"));
        assert!(matches("a", "A"));
        assert!(!matches("abc", "ab"));
    }

    #[test]
    fn globs_match_the_whole_name() {
        assert!(matches("*.pdf", "Report.PDF"));
        assert!(!matches("*.pdf", "report.pdf.bak"));
        assert!(matches("report*", "Report final.docx"));
        assert!(!matches("report*", "old report.docx"));
        assert!(matches("img_????.jpg", "IMG_0042.JPG"));
        assert!(!matches("img_????.jpg", "IMG_42.JPG"));
        assert!(matches("*a*b*c*", "xxAyyBzzC"));
        assert!(!matches("*a*b*c*", "xxCyyBzzA"));
        assert!(matches("*", "anything"));
        // A plain term next to a glob still matches anywhere, as fd's --glob '*term*' does.
        assert!(matches("*.pdf draft", "Draft v2.pdf"));
        assert!(!matches("*.pdf draft", "Final v2.pdf"));
        // Brackets are literal, unlike fd's glob mode.
        assert!(matches("[1080p]*", "[1080p] Movie.mkv"));
    }

    #[test]
    fn non_ascii_names_and_terms() {
        assert!(matches("résumé", "Mon RÉSUMÉ.pdf"));
        assert!(matches("ÉTÉ", "photos été 2026"));
        assert!(matches("*.PDF", "Ünïcödé.pdf"));
        assert!(matches("ü?er*", "Über alles.txt"));
        assert!(matches("مرحبا", "ملف مرحبا.txt"));
        assert!(!matches("résumé", "resume.pdf"));
        // An ASCII term still finds the ASCII part of a non-ASCII name.
        assert!(matches("pdf", "Ünïcödé.PDF"));
    }

    #[test]
    fn excludes_names_and_paths() {
        let excludes = Excludes::new(&[
            "node_modules".into(),
            " *.TMP ".into(),
            "build/cache".into(),
            "  ".into(),
        ]);
        assert!(excludes.name(b"node_modules", None));
        assert!(excludes.name(b"Node_Modules", None));
        assert!(!excludes.name(b"node_modules_old", None));
        assert!(excludes.name(b"x.tmp", None));
        assert!(excludes.has_paths());
        assert!(excludes.path(r"Build\Cache"));
        assert!(!excludes.path(r"src\build\cache"));
        assert!(!Excludes::new(&[]).has_paths());
    }

    #[test]
    fn hidden_by_attribute_or_dot() {
        assert!(is_hidden(0x2, b"AppData"));
        assert!(is_hidden(0, b".git"));
        assert!(!is_hidden(0x4, b"pagefile.sys"));
    }

    fn near(query: &str, name: &str) -> Option<u32> {
        let folded = (!name.is_ascii()).then(|| fold(name));
        NameMatcher::near(terms(query))?.distance(name.as_bytes(), folded.as_deref().map(str::as_bytes))
    }

    #[test]
    fn close_matches_allow_a_typo_or_two_at_a_word_start() {
        assert_eq!(
            near("reprot", "Q3 Report.pdf"),
            Some(1),
            "two letters swapped are one edit"
        );
        assert_eq!(near("dowloads", "Downloads"), Some(1), "a letter missing");
        assert_eq!(near("donwloads", "Downloads"), Some(1));
        assert_eq!(near("downlaods", "my-downloads-old"), Some(1));
        assert_eq!(
            near("invoise", "Invoices 2026"),
            Some(1),
            "a letter changed, and the name's word goes on"
        );
        assert_eq!(near("buget", "budget.xlsx"), Some(1));
        assert_eq!(
            near("reprot", "MyReportFinal.docx"),
            Some(1),
            "a word starting at a capital"
        );
        assert_eq!(near("reprot", "report2026.docx"), Some(1), "letters then digits");
        assert_eq!(near("photgraphs", "Photographs"), Some(1));
        assert_eq!(near("phtograhps", "Photographs"), Some(2), "two edits from 8 letters");
        assert_eq!(near("reprot", "Reports"), Some(1));
        assert_eq!(near("erport", "report"), Some(1), "the first two letters swapped");
        assert_eq!(near("rpeort", "report"), Some(1));
        assert_eq!(near("eport", "report"), None, "nor a typo in the first letter");
        assert_eq!(near("report", "the report"), Some(0), "a word as typed is no edit");
        assert_eq!(near("reprot", "freport.txt"), None, "only at a word's start");
        assert_eq!(near("reprot", "Replay.mp4"), None, "too far");
        assert_eq!(
            near("bdget 2026", "budget-2025.xlsx"),
            None,
            "a number must be there as typed"
        );
        assert_eq!(near("bdget cat", "budget dog.xlsx"), None, "and a short word");
        assert_eq!(near("bdget 2026", "budget-2026.xlsx"), Some(1));
        assert_eq!(near("résumé", "Mon résume.pdf"), Some(1), "non-ASCII names");
        assert_eq!(near("café", "CAFÉ menu"), Some(0));
        assert!(
            NameMatcher::near(terms("cat *.pdf")).is_none(),
            "no word long enough to look for typos in"
        );
        assert!(
            NameMatcher::near(terms("reprot")).unwrap().is_near() && !NameMatcher::new("reprot").unwrap().is_near()
        );
    }

    /// The edit table, filled whole: the reference `prefix_distance` is checked against.
    fn table_distance(word: &[char], text: &[char]) -> u8 {
        let (m, n) = (word.len(), text.len());
        let mut d = vec![vec![0u8; n + 1]; m + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = u8::try_from(i).unwrap();
        }
        for (j, cell) in d[0].iter_mut().enumerate() {
            *cell = u8::try_from(j).unwrap();
        }
        for i in 1..=m {
            for j in 1..=n {
                let mut v = (d[i - 1][j] + 1)
                    .min(d[i][j - 1] + 1)
                    .min(d[i - 1][j - 1] + u8::from(word[i - 1] != text[j - 1]));
                if i > 1 && j > 1 && word[i - 1] == text[j - 2] && word[i - 2] == text[j - 1] {
                    v = v.min(d[i - 2][j - 2] + 1);
                }
                d[i][j] = v;
            }
        }
        (0..=n).map(|j| d[m][j]).min().unwrap()
    }

    #[test]
    fn prefix_distance_is_the_edit_tables() {
        // Every pair of short words over a small alphabet, where edits collide most.
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..20_000 {
            let word: Vec<char> = (0..=(next() % 8))
                .map(|_| (b'a' + (next() % 3) as u8) as char)
                .collect();
            let text: Vec<char> = (0..next() % 12).map(|_| (b'a' + (next() % 3) as u8) as char).collect();
            let expected = table_distance(&word, &text);
            for k in 0..3 {
                assert_eq!(
                    prefix_distance(&word, text.len(), |j| text[j], k),
                    (expected <= k).then_some(expected),
                    "{word:?} in {text:?}"
                );
            }
        }
    }

    /// An ASCII name read where it is gives what its laid-out words give: over random words and names
    /// (small and capital letters, digits, a space and other signs, where word starts differ most).
    #[test]
    fn ascii_names_read_in_place_as_laid_out() {
        const WORD: &[u8] = b"aberp1";
        const NAME: &[u8] = b"abeRPA1 -._";
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut found = 0;
        for _ in 0..200_000 {
            let word: Vec<char> = (0..4 + next() % 6)
                .map(|_| WORD[num::usize_from_u64(next() % WORD.len() as u64)] as char)
                .collect();
            let name: Vec<u8> = (0..next() % 20)
                .map(|_| NAME[num::usize_from_u64(next() % NAME.len() as u64)])
                .collect();
            let near = Near::new(word.clone(), edits(word.len()));
            let laid_out = Words::of(&name, None).map(|words| near.distance(&words));
            assert_eq!(
                Some(near.distance_ascii(&name)),
                laid_out,
                "{word:?} in {:?}",
                String::from_utf8_lossy(&name)
            );
            found += usize::from(near.distance_ascii(&name).is_some());
        }
        assert!(found > 1000, "{found}");
    }

    /// Ruling names out by their characters never loses a close match: over random words and names
    /// (a few letters, a digit, a space, capitals and non-ASCII characters, where it's most likely to go
    /// wrong), the answer is the same with and without it.
    #[test]
    fn character_bits_never_rule_out_a_match() {
        const ALPHABET: [&str; 10] = ["a", "b", "c", "R", "e", "1", " ", "é", "Ä", "ß"];
        let mut seed = 0x51AF_D7ED_558C_CD3Fu64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut checked = 0;
        for _ in 0..200_000 {
            let word: String = (0..4 + next() % 6)
                .map(|_| ALPHABET[(next() % 8) as usize])
                .collect::<String>()
                .replace(' ', "");
            let name: String = (0..next() % 16).map(|_| ALPHABET[(next() % 10) as usize]).collect();
            let Some(matcher) = NameMatcher::near(vec![word.clone()]) else {
                continue;
            };
            let folded = fold(&name);
            let folded = (!name.is_ascii()).then_some(folded.as_bytes());
            assert_eq!(
                matcher.distance(name.as_bytes(), folded),
                matcher.distance_unfiltered(name.as_bytes(), folded),
                "{word:?} in {name:?}"
            );
            checked += 1;
        }
        assert!(checked > 100_000);
        // And it does rule out what lacks the word's characters.
        let near = NameMatcher::near(vec!["report".into()]).unwrap();
        assert_eq!(near.distance(b"zzzzzz.txt", None), None);
        assert_eq!(near.distance(b"Q3 Reprot.pdf", None), Some(1));
        assert_eq!(near.distance(b"Rport.pdf", None), Some(1), "a dropped letter lacks one");
    }

    #[test]
    fn ascii_search_finds_every_position() {
        assert!(contains_ascii(b"aaab", b"ab"));
        assert!(contains_ascii(b"xYz", b"yz"));
        assert!(contains_ascii(b"ab", b""));
        assert!(!contains_ascii(b"", b"a"));
        assert!(!contains_ascii(b"ba", b"ab"));
    }

    const MARKS_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/marks-filter.txt"
    ));

    fn marks(query: &str) -> MarksFilter {
        let (names, filters) = parse(query).unwrap();
        assert!(names.is_empty(), "{query}");
        filters.marks
    }

    #[test]
    fn the_marks_fixture_cases_all_hold() {
        let mut ran = 0;
        for (n, line) in MARKS_FIXTURE.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('|').map(str::trim).collect();
            assert_eq!(f.len(), 5, "line {}", n + 1);
            let (names, filters) = parse(f[0]).unwrap_or_else(|e| panic!("line {}: {e}", n + 1));
            assert!(names.is_empty(), "line {}", n + 1);
            let (tags, comment) = (f[2].replace(',', "\n"), f[3].replace("\\n", "\n"));
            assert_eq!(
                filters.marks.accepts(f[1], &tags, &comment),
                f[4] == "yes",
                "line {}: {line}",
                n + 1
            );
            ran += 1;
        }
        assert!(ran >= 60, "only {ran} cases ran");
    }

    #[test]
    fn parse_reads_marks_keys_and_leaves_other_bangs_alone() {
        let (names, filters) = parse("!ext:pdf").unwrap();
        assert_eq!(names, vec!["!ext:pdf".to_string()]);
        assert!(filters.is_empty());
        assert_eq!(marks("LABEL:Red"), marks("label:red"));
        assert_eq!(marks("LABEL:Red").yes.labels, vec![vec!["red".to_string()]]);
        for bad in ["label:", "!comment:", "has:size"] {
            let e = parse(bad).unwrap_err().to_string();
            assert!(e.contains(bad.trim_start_matches('!')), "{e}");
        }
        assert_eq!(parse("tag:work").unwrap().1.tags, vec![vec!["work".to_string()]]);
        assert_eq!(parse("!tag:work").unwrap().1.tags, Vec::<Vec<String>>::new());
        assert!(!parse("has:comment").unwrap().1.is_empty());
    }

    #[test]
    fn without_marks_keeps_the_rest_in_order() {
        assert_eq!(
            without_marks("report label:red !tag:old \"my file\" has:comment ext:pdf"),
            "report \"my file\" ext:pdf"
        );
        assert_eq!(without_marks("a \"b c\" ext:pdf"), "a \"b c\" ext:pdf");
    }

    #[test]
    fn nearest_swaps_typos_for_the_names_that_exist() {
        let (labels, tags) = (["Important", "Pending"], ["work", "workshop", "netplan"]);
        let near = |q: &str| marks(q).nearest(&labels, &tags);
        assert_eq!(near("tag:wrok").unwrap().yes.tags, vec![vec!["work".to_string()]]);
        assert_eq!(near("tag:netpaln").unwrap().yes.tags, vec![vec!["netplan".to_string()]]);
        assert_eq!(
            near("label:importnat").unwrap().yes.labels,
            vec![vec!["important".to_string()]]
        );
        assert_eq!(
            near("tag:importnat").unwrap().yes.tags,
            vec![vec!["important".to_string()]]
        );
        for q in ["tag:work", "tag:abc", "tag:xyzw", "!tag:wrok", "tag:wrok;netplan"] {
            assert_eq!(near(q), None, "{q}");
        }
    }

    #[test]
    fn an_empty_marks_filter_accepts_anything_and_odd_text_does_not_panic() {
        let none = MarksFilter::default();
        assert!(none.accepts("", "", ""));
        assert!(none.accepts("Red", "a\nb", "x"));
        let f = marks("label:red tag:work comment:x has:mark !tag:\u{0645}\u{0647}\u{0645}");
        assert!(!f.accepts("", "", ""));
        assert!(!f.accepts(
            "\u{0645}\u{0647}\u{0645}",
            "\u{0645}\u{0647}\u{0645}",
            &"x".repeat(4096)
        ));
        assert!(marks("comment:x").accepts("", "", &"x".repeat(4096)));
    }
}
