//! The style sheet of a drawing: the simple rules that the programs people draw with write, `.cls-1 { fill: red }`. All
//! that is more than that (a font, another file, a rule for some screens only) is passed over.

use super::DrawingError;
use std::borrow::Cow;
use std::ops::Range;

/// The most rules a sheet has.
const MOST_RULES: usize = 2000;

/// Something that is said of an element: `fill: red`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Declaration<'a> {
    /// What it is about.
    pub(super) name: &'a str,
    /// What it says.
    pub(super) value: &'a str,
    /// Whether it counts before all that aren't `!important`.
    pub(super) important: bool,
}

/// Which elements something is said of: `path.cls-1`, all of whose parts have to fit.
#[derive(Debug)]
struct Rule<'a> {
    /// The element's name, where it says one.
    tag: Option<&'a str>,
    /// Its id, where it says one.
    id: Option<&'a str>,
    /// Classes it has.
    classes: Vec<&'a str>,
    /// Which of the sheet's declarations are said of them.
    says: Range<usize>,
}

/// The rules of a style sheet, those that count most last.
#[derive(Debug, Default)]
pub(super) struct Sheet<'a> {
    /// The rules.
    rules: Vec<Rule<'a>>,
    /// What they say, one rule after the other.
    says: Vec<Declaration<'a>>,
}

impl<'a> Sheet<'a> {
    /// The rules in `text`, which has no comments.
    ///
    /// # Errors
    ///
    /// [`DrawingError::TooBig`] when there are more of them than any drawing needs.
    pub(super) fn read(text: &'a str) -> Result<Self, DrawingError> {
        let mut sheet = Self::default();
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let passed_over = rest.starts_with('@');
            let stops: &[char] = if passed_over { &['{', ';'] } else { &['{'] };
            let Some(end) = outside(rest, stops) else {
                break;
            };
            let (head, after) = rest.split_at(end);
            if let Some(block) = after.strip_prefix('{') {
                let (body, after) = block.split_at(outside(block, &['}']).unwrap_or(block.len()));
                if !passed_over {
                    sheet.add(head, body)?;
                }
                rest = after;
            } else {
                rest = after;
            }
            // Past the bracket or the semicolon it ended with.
            rest = rest.strip_prefix(['}', ';']).unwrap_or(rest).trim_start();
        }
        sheet.rules.sort_by_key(Rule::weight);
        Ok(sheet)
    }

    /// Adds a rule for each of the `selectors` that is a simple one.
    ///
    /// # Errors
    ///
    /// [`DrawingError::TooBig`] when there are too many.
    fn add(&mut self, selectors: &'a str, body: &'a str) -> Result<(), DrawingError> {
        let first = self.says.len();
        self.says.extend(declarations(body));
        let says = first..self.says.len();
        if says.is_empty() {
            return Ok(());
        }
        for selector in selectors.split(',') {
            self.rules.extend(Rule::read(selector.trim(), says.clone()));
            if self.rules.len() > MOST_RULES {
                return Err(DrawingError::TooBig);
            }
        }
        Ok(())
    }

    /// What is said of an element with the name `tag`, what counts most last.
    pub(super) fn said_of(
        &self,
        tag: &str,
        id: Option<&str>,
        classes: &[&str],
    ) -> impl Iterator<Item = Declaration<'a>> {
        self.rules
            .iter()
            .filter(move |rule| rule.fits(tag, id, classes))
            .flat_map(|rule| self.says.get(rule.says.clone()).unwrap_or_default())
            .copied()
    }
}

impl<'a> Rule<'a> {
    /// The rule for what `selector` picks. `None` for one that says where an element is, or what state it is in.
    fn read(selector: &'a str, says: Range<usize>) -> Option<Self> {
        let is_name = |name: &str| {
            let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
            !name.is_empty() && name.chars().all(plain)
        };
        let split = |text: &'a str| text.split_at(text.find(['.', '#']).unwrap_or(text.len()));
        let (tag, mut rest) = split(selector);
        if selector.is_empty() || !(matches!(tag, "" | "*") || is_name(tag)) {
            return None;
        }
        let mut rule = Self {
            tag: (!matches!(tag, "" | "*")).then_some(tag),
            id: None,
            classes: Vec::new(),
            says,
        };
        while let Some(kind) = rest.chars().next() {
            let (name, after) = split(rest.strip_prefix(kind)?);
            if !is_name(name) {
                return None;
            }
            if kind == '.' {
                rule.classes.push(name);
            } else {
                rule.id = Some(name);
            }
            rest = after;
        }
        Some(rule)
    }

    /// How much it counts: a rule for one element more than one for a class, and that more than one for a name.
    fn weight(&self) -> (bool, usize, bool) {
        (self.id.is_some(), self.classes.len(), self.tag.is_some())
    }

    /// Whether it is for an element with the name `tag`.
    fn fits(&self, tag: &str, id: Option<&str>, classes: &[&str]) -> bool {
        self.tag.is_none_or(|name| name == tag)
            && (self.id.is_none() || self.id == id)
            && self.classes.iter().all(|class| classes.contains(class))
    }
}

impl<'a> Declaration<'a> {
    /// The declaration `text` is.
    fn read(text: &'a str) -> Option<Self> {
        const IMPORTANT: &str = "important";
        let (name, value) = text.split_once(':')?;
        let value = value.trim();
        let bare = value
            .len()
            .checked_sub(IMPORTANT.len())
            .and_then(|at| value.split_at_checked(at))
            .filter(|(_, end)| end.eq_ignore_ascii_case(IMPORTANT))
            .and_then(|(start, _)| start.trim_end().strip_suffix('!'));
        Some(Self {
            name: name.trim(),
            value: bare.unwrap_or(value).trim_end(),
            important: bare.is_some(),
        })
    }
}

/// What `text` says, which has no comments: what is between the brackets of a rule, or a `style` attribute.
pub(super) fn declarations(text: &str) -> impl Iterator<Item = Declaration<'_>> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let (one, after) = text.split_at(outside(text, &[';']).unwrap_or(text.len()));
        rest = after.strip_prefix(';');
        Some(one)
    })
    .filter_map(Declaration::read)
}

/// `text` with a space for each comment in it.
pub(super) fn without_comments(text: &str) -> Cow<'_, str> {
    if !text.contains("/*") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, comment)) = rest.split_once("/*") {
        out.push_str(before);
        out.push(' ');
        rest = comment.split_once("*/").map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Where the first of `stops` is in `text` that isn't in quotes or in brackets.
fn outside(text: &str, stops: &[char]) -> Option<usize> {
    let mut quote = None;
    let mut brackets = 0_usize;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match (quote, c) {
            (_, '\\') => escaped = true,
            // A line's end closes a quote that was left open.
            (Some(open), _) if c == open || c == '\n' => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, _) if brackets == 0 && stops.contains(&c) => return Some(at),
            (None, '(' | '[' | '{') => brackets += 1,
            (None, ')' | ']' | '}') => brackets = brackets.saturating_sub(1),
            _ => {}
        }
    }
    None
}
