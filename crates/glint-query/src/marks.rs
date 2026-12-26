//! The marks filter: `label:`, `tag:`, `comment:` and `has:`, and the same after `!`.

use crate::parse::QueryError;
use crate::terms::fold;
use crate::typos::{MAX_NEAR, edits};

/// Whether `text` can be a label, a tag or a comment: some character of it is seen. White space isn't, nor is a control
/// character, as in a stream of zeros.
#[must_use]
pub fn is_mark(text: &str) -> bool {
    text.chars()
        .any(|c| !c.is_whitespace() && !c.is_control() && !is_unseen(c))
}

/// Whether `c` is drawn as nothing: Unicode's `Default_Ignorable_Code_Point`, and the braille sign without a dot.
const fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{AD}'
            | '\u{34F}'
            | '\u{61C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

/// The kinds of mark `has:` can test for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    /// `has:label`.
    Label,
    /// `has:tag`.
    Tag,
    /// `has:comment`.
    Comment,
    /// `has:mark`, any of the three.
    Mark,
}

/// One side of a marks filter: every term of it must hold. Its names are in lowercase, as labels and tags are
/// told apart, and its words and phrases are folded ([`fold`]), so it is read through its getters and made only by
/// [`MarksFilter::add_term`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkTerms {
    /// `label:`: groups of names. Any one matches.
    pub(crate) labels: Vec<Vec<String>>,
    /// `tag:`: groups of names, as for `label:`. A label matches too.
    pub(crate) tags: Vec<Vec<String>>,
    /// `comment:`: words or phrases that must all appear in the comment.
    pub(crate) words: Vec<String>,
    /// `has:`: the kinds of mark an item must have.
    pub(crate) has: Vec<Has>,
}

impl MarkTerms {
    fn is_empty(&self) -> bool {
        self.labels.is_empty() && self.tags.is_empty() && self.words.is_empty() && self.has.is_empty()
    }

    /// `label:`: groups of lowercase names. Any one of a group matches.
    #[must_use]
    pub fn labels(&self) -> &[Vec<String>] {
        &self.labels
    }

    /// `tag:`: groups of lowercase names, as for `label:`. A label matches too.
    #[must_use]
    pub fn tags(&self) -> &[Vec<String>] {
        &self.tags
    }

    /// `comment:`: folded words or phrases that must all appear in the comment.
    #[must_use]
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// `has:`: the kinds of mark an item must have.
    #[must_use]
    pub fn has(&self) -> &[Has] {
        &self.has
    }
}

/// The `label:`, `tag:`, `comment:` and `has:` terms (`yes`), and the same after `!` (`no`). Names are stored
/// in lowercase and words and phrases folded, so `accepts` does that only to the item's side; the filter is made only by
/// `add_term`, which does it to them.
///
/// ```
/// let mut filter = glint_query::MarksFilter::default();
/// filter.add_term("label:Red")?;
/// assert_eq!(filter.yes().labels(), [["red"]]);
/// assert!(filter.accepts_tags("RED", "".lines(), ""));
/// # Ok::<(), glint_query::QueryError>(())
/// ```
///
/// A name put in another way, which might not be folded, is refused:
///
/// ```compile_fail,E0616
/// let mut filter = glint_query::MarksFilter::default();
/// filter.yes.labels.push(vec!["Red".to_string()]);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarksFilter {
    /// The terms without `!`, which an item must match.
    pub(crate) yes: MarkTerms,
    /// The terms after `!`. An item that matches any of them fails.
    pub(crate) no: MarkTerms,
}

impl MarksFilter {
    /// Whether the query has no marks term.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.yes.is_empty() && self.no.is_empty()
    }

    /// The terms without `!`, which an item must match.
    #[must_use]
    pub fn yes(&self) -> &MarkTerms {
        &self.yes
    }

    /// The terms after `!`. An item that matches any of them fails.
    #[must_use]
    pub fn no(&self) -> &MarkTerms {
        &self.no
    }

    /// Whether an item with these marks passes. `label` and `comment` are "" when absent, and `tags` has one tag
    /// per item.
    #[must_use]
    pub fn accepts_tags<'a>(&self, label: &str, tags: impl Iterator<Item = &'a str> + Clone, comment: &str) -> bool {
        if self.is_empty() {
            return true;
        }
        let (yes, no) = (&self.yes, &self.no);
        let raw_label = label.trim();
        let has_label = !raw_label.is_empty();
        let has_tag = tags.clone().any(|t| !t.trim().is_empty());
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
            raw_label.to_lowercase()
        } else {
            String::new()
        };
        let label_in = |group: &Vec<String>| !folded_label.is_empty() && group.contains(&folded_label);
        if !yes.labels.iter().all(label_in) || no.labels.iter().any(label_in) {
            return false;
        }
        if !yes.tags.is_empty() || !no.tags.is_empty() {
            let folded_tags: Vec<String> = tags
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_lowercase)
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

    /// This filter with each name that nothing has replaced by the nearest name that something has. `None` if
    /// no name changed.
    #[must_use]
    pub fn nearest(&self, labels: &[&str], tags: &[&str]) -> Option<MarksFilter> {
        let labels: Vec<String> = labels.iter().map(|l| l.to_lowercase()).collect();
        // A tag term also matches a label.
        let tags: Vec<String> = tags
            .iter()
            .map(|t| t.to_lowercase())
            .chain(labels.iter().cloned())
            .collect();
        let mut out = self.clone();
        let a = near_groups(&mut out.yes.labels, &labels);
        let b = near_groups(&mut out.yes.tags, &tags);
        (a || b).then_some(out)
    }
}

/// Replaces each group with no known name by the known names nearest to its own. Returns whether any changed.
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

/// The known names within the typo allowance of `name`, keeping only those at the smallest distance.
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

/// The fewest edits that turn `a` into `b`, where an edit inserts, drops or changes a letter or swaps two
/// neighbours. `None` if the first letters differ, unless the first two are swapped.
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

/// The keys of the marks filter (each also after `!`).
pub const MARK_KEYS: [&str; 7] = ["label", "lbl", "tag", "tags", "comment", "cmt", "has"];

/// Whether `term` is a marks term (`label:`, `tag:`, `comment:` or `has:`, each also after `!`), even one whose
/// value is malformed. `without_marks` drops these terms.
#[must_use]
pub fn is_marks_term(term: &str) -> bool {
    marks_parts(term).is_some()
}

/// Whether a marks term has `!`, its key in lower case, and its value, or `None` for any other term.
fn marks_parts(term: &str) -> Option<(bool, String, &str)> {
    let (key, value) = term.split_once(':')?;
    let (not, key) = match key.strip_prefix('!') {
        Some(key) => (true, key),
        None => (false, key),
    };
    let key = key.to_ascii_lowercase();
    MARK_KEYS.contains(&key.as_str()).then_some((not, key, value))
}

impl MarksFilter {
    /// Reads `term` into the filter if it is a marks term (`label:`, `tag:`, `comment:` or `has:`, each also
    /// after `!`) and returns whether it was one. Any other term leaves the filter unchanged.
    ///
    /// # Errors
    ///
    /// A `QueryError` for a marks term that is empty or malformed.
    pub fn add_term(&mut self, term: &str) -> Result<bool, QueryError> {
        let Some((not, key, value)) = marks_parts(term) else {
            return Ok(false);
        };
        let side = if not { &mut self.no } else { &mut self.yes };
        side.add(&key, value, term)?;
        Ok(true)
    }
}

impl MarkTerms {
    /// Adds the term `key:value`, where `key` is lowercase and in `MARK_KEYS`. `term` is the whole term, for the
    /// error message.
    ///
    /// # Errors
    ///
    /// A `QueryError` for a term that is empty or malformed.
    fn add(&mut self, key: &str, value: &str, term: &str) -> Result<(), QueryError> {
        match key {
            "label" | "lbl" => {
                let any = names(value, &[';']);
                if any.is_empty() {
                    return Err(QueryError::NoLabel);
                }
                self.labels.push(any);
            }
            "tag" | "tags" => {
                let any = names(value, &[';', ',']);
                if any.is_empty() {
                    return Err(QueryError::NoTag);
                }
                self.tags.push(any);
            }
            "comment" | "cmt" => {
                let word = fold(value.trim());
                if word.is_empty() {
                    return Err(QueryError::NoComment);
                }
                self.words.push(word);
            }
            _ => self.has.push(match fold(value.trim()).as_str() {
                "label" => Has::Label,
                "tag" | "tags" => Has::Tag,
                "comment" => Has::Comment,
                "mark" | "marks" => Has::Mark,
                _ => return Err(QueryError::Has(term.to_string())),
            }),
        }
        Ok(())
    }
}

/// The folded names in `value`, split at `separators`, without empty ones.
fn names(value: &str, separators: &[char]) -> Vec<String> {
    value
        .split(separators)
        .map(fold_name)
        .filter(|name| !name.is_empty())
        .collect()
}

/// A name as written in a filter, in lowercase and stripped of surrounding spaces and quotes.
fn fold_name(name: &str) -> String {
    name.trim().trim_matches('"').trim().to_lowercase()
}
