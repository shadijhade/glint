//! XMP: what a file says of itself, as XML. Only what is asked for is changed in it, and all else stays as it was.

use glint_plugin::letters::{is_space, trimmed};
use std::cell::Cell;
use std::fmt::Write as _;

/// The names that XMP has for whose words it speaks.
pub const DUBLIN_CORE: &str = "http://purl.org/dc/elements/1.1/";
/// See [`DUBLIN_CORE`].
pub const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
/// See [`DUBLIN_CORE`].
pub const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const PDF_A: &str = "http://www.aiim.org/pdfa/ns/id/";
const PDF_UA: &str = "http://www.aiim.org/pdfua/ns/id/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// A property: whose word it is, and the word.
#[derive(Clone, Copy, Debug)]
pub struct Property {
    /// Whose word it is.
    pub space: &'static str,
    /// The word. Without one it is any.
    pub name: Option<&'static str>,
}

/// `xml` without the claim to follow a standard, which the file does no longer when it is written anew.
#[must_use]
pub fn without_claims(xml: &str) -> String {
    [PDF_A, PDF_UA].iter().fold(xml.to_owned(), |xml, space| {
        without(&xml, Property { space, name: None })
    })
}

/// The texts of a property: one, or those of a list. There are none when `xml` doesn't have it.
#[must_use]
pub fn texts_in(xml: &str, property: Property) -> Vec<String> {
    for prefix in prefixes_of(xml, property.space) {
        let word = Word::of(&prefix, property);
        if let Some(found) = word.places_in(xml).find_map(|at| word.attribute_at(xml, at)) {
            return vec![plain(found.inside.unwrap_or_default())];
        }
        let element = word.places_in(xml).find_map(|at| word.element_at(xml, at));
        let Some(element) = element.and_then(|element| element.inside) else {
            continue;
        };
        let is_endless = Cell::new(false);
        let opens = memchr::memchr_iter(b'<', element.as_bytes());
        let items = all(opens, |at| item_at(element, at, &is_endless));
        if items.is_empty() {
            return vec![plain(element)];
        }
        return items
            .iter()
            .map(|item| plain(item.inside.unwrap_or_default()))
            .collect();
    }
    Vec::new()
}

/// `xml` with what `element` writes as what it says of `property`, or without the property when there is nothing.
#[must_use]
pub fn with_property(xml: &str, property: Property, element: Option<&dyn Fn(&str) -> String>) -> String {
    let left = without(xml, property);
    let (Some(element), Some(rdf)) = (element, prefixes_of(&left, RDF).into_iter().next()) else {
        return left;
    };
    let word = |name| Word {
        prefix: &rdf,
        name: Some(name),
        is_endless: Cell::new(false),
    };
    let (about, end) = (word("about"), word("RDF"));
    // All that is said here is of the same thing, and in most files that has an empty name.
    let about = about.places_in(&left).find_map(|at| about.value_at(&left, at));
    let about = about.and_then(|found| found.inside);
    let end = end.places_in(&left).find_map(|at| end.end_at(&left, at));
    let Some(end) = end else { return left.clone() };
    let (before, behind) = left.split_at(end.from);
    let mut whole = before.to_owned();
    let _ = write!(
        whole,
        "<{rdf}:Description {rdf}:about=\"{}\" xmlns:own=\"{}\">{}</{rdf}:Description>\n{behind}",
        about.unwrap_or_default(),
        property.space,
        element(&rdf),
    );
    whole
}

/// `text` as it stands in XML.
#[must_use]
pub fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' | '<' | '>' | '"' => {
                let _ = write!(escaped, "&#{};", u32::from(sign));
            }
            '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'.. => escaped.push(sign),
            _ => {}
        }
    }
    escaped
}

/// Something that was found in a text.
#[derive(Clone, Copy, Debug)]
struct Found<'a> {
    from: usize,
    to: usize,
    /// What is in it, when it can have something.
    inside: Option<&'a str>,
}

/// All of what `finds` finds at these places of a text, one behind the other.
fn all<'a>(places: impl Iterator<Item = usize>, finds: impl Fn(usize) -> Option<Found<'a>>) -> Vec<Found<'a>> {
    let (mut found, mut next) = (Vec::new(), 0);
    for at in places {
        if at >= next
            && let Some(one) = finds(at)
        {
            next = one.to;
            found.push(one);
        }
    }
    found
}

/// A text without what was found in it.
fn cut(text: &str, found: &[Found<'_>]) -> String {
    let (mut left, mut next) = (String::with_capacity(text.len()), 0);
    for one in found {
        left.push_str(text.get(next..one.from).unwrap_or_default());
        next = one.to;
    }
    left.push_str(text.get(next..).unwrap_or_default());
    left
}

fn without(xml: &str, property: Property) -> String {
    prefixes_of(xml, property.space)
        .iter()
        .fold(xml.to_owned(), |xml, prefix| {
            let word = Word::of(prefix, property);
            let left = cut(&xml, &all(word.places_in(&xml), |at| word.attribute_at(&xml, at)));
            cut(&left, &all(word.places_in(&left), |at| word.element_at(&left, at)))
        })
}

const fn is_in_name(sign: char) -> bool {
    sign.is_ascii_alphanumeric() || matches!(sign, '_' | '.' | '-')
}

/// Where the sign is that stands before each of these words, and for an end that is before that.
fn places_before<'a>(text: &'a str, word: &str) -> impl Iterator<Item = usize> + use<'a> {
    let words: Vec<usize> = memchr::memmem::find_iter(text.as_bytes(), word).collect();
    words.into_iter().filter_map(move |at| {
        let before = text.get(..at)?;
        let before = before.strip_suffix('/').unwrap_or(before);
        before.char_indices().next_back().map(|(at, _)| at)
    })
}

/// What stands from a place on.
fn from(text: &str, at: usize) -> &str {
    text.get(at..).unwrap_or_default()
}

/// Goes past a name, which has a sign at least.
fn past_name(text: &str) -> Option<&str> {
    let left = text.trim_start_matches(is_in_name);
    (left.len() < text.len()).then_some(left)
}

/// What the words of `space` begin with in `xml`. Each file can choose that itself, and more than once.
fn prefixes_of(xml: &str, space: &str) -> Vec<String> {
    let mut prefixes: Vec<String> = Vec::new();
    let found = all(places_before(xml, "xmlns:"), |at| {
        let behind = from(xml, at).strip_prefix(is_space)?.strip_prefix("xmlns:")?;
        let left = past_name(behind)?;
        let prefix = behind.strip_suffix(left)?;
        let (address, left) = quoted(left, |_| |sign| matches!(sign, '"' | '\''))?;
        Some(Found {
            from: at,
            to: xml.len() - left.len(),
            inside: (address == space).then_some(prefix),
        })
    });
    for prefix in found.iter().filter_map(|one| one.inside) {
        if !prefixes.iter().any(|own| own == prefix) {
            prefixes.push(prefix.to_owned());
        }
    }
    prefixes
}

/// What stands in quotes behind an equals sign, up to the sign that `ends` it, and what comes behind that.
fn quoted<Ends: Fn(char) -> bool>(text: &str, ends: impl Fn(char) -> Ends) -> Option<(&str, &str)> {
    let text = text
        .trim_start_matches(is_space)
        .strip_prefix('=')?
        .trim_start_matches(is_space);
    let quote = text.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    let inside = text.strip_prefix(quote)?;
    let end = inside.find(ends(quote))?;
    let (inside, behind) = inside.split_at(end);
    let mut behind = behind.chars();
    behind.next();
    Some((inside, behind.as_str()))
}

/// A word of a file: with what it begins there, and the word itself, or any.
struct Word<'a> {
    prefix: &'a str,
    name: Option<&'a str>,
    /// Whether no element with this name ends any more behind where it was looked for. Without that, a file with very many
    /// that don't end would be gone through for each of them.
    is_endless: Cell<bool>,
}

impl<'a> Word<'a> {
    const fn of(prefix: &'a str, property: Property) -> Self {
        Self {
            prefix,
            name: property.name,
            is_endless: Cell::new(false),
        }
    }

    /// Where the word can begin, with what stands before it: a blank, or what opens an element.
    fn places_in<'t>(&self, text: &'t str) -> impl Iterator<Item = usize> + use<'t> {
        places_before(text, &format!("{}:", self.prefix))
    }

    /// Goes past the word.
    fn past<'t>(&self, text: &'t str) -> Option<&'t str> {
        let name = text.strip_prefix(self.prefix)?.strip_prefix(':')?;
        match self.name {
            Some(own) => name.strip_prefix(own),
            None => past_name(name),
        }
    }

    /// The word as an attribute: ` dc:title="…"`. The blank before it belongs to it.
    fn attribute_at<'t>(&self, text: &'t str, at: usize) -> Option<Found<'t>> {
        let left = self.past(from(text, at).strip_prefix(is_space)?)?;
        let (inside, behind) = quoted(left, |quote| move |sign| sign == quote)?;
        Some(Found {
            from: at,
            to: text.len() - behind.len(),
            inside: Some(inside),
        })
    }

    /// The same, up to a quote of either kind, or to the end.
    fn value_at<'t>(&self, text: &'t str, at: usize) -> Option<Found<'t>> {
        let left = self.past(from(text, at).strip_prefix(is_space)?)?;
        let left = left
            .trim_start_matches(is_space)
            .strip_prefix('=')?
            .trim_start_matches(is_space);
        let inside = left.strip_prefix(['"', '\''])?;
        let end = inside.find(['"', '\'']).unwrap_or(inside.len());
        Some(Found {
            from: at,
            to: text.len(),
            inside: inside.get(..end),
        })
    }

    /// The word as the end of an element: `</dc:title>`.
    fn end_at<'t>(&self, text: &'t str, at: usize) -> Option<Found<'t>> {
        let left = self.past(from(text, at).strip_prefix("</")?)?;
        let behind = left.trim_start_matches(is_space).strip_prefix('>')?;
        Some(Found {
            from: at,
            to: text.len() - behind.len(),
            inside: None,
        })
    }

    /// The word as an element with all that is in it: `<dc:title>…</dc:title>`. One that is closed at once has nothing in it.
    fn element_at<'t>(&self, text: &'t str, at: usize) -> Option<Found<'t>> {
        let left = self.past(from(text, at).strip_prefix('<')?)?;
        if !left.starts_with(['/', '>']) && !left.starts_with(is_space) {
            return None;
        }
        element_in(text, at, left, &self.is_endless, |at| self.end_at(text, at))
    }
}

/// An element that begins at `at`, and of which `left` is behind its name. `ends` finds its end.
fn element_in<'t>(
    text: &'t str,
    at: usize,
    left: &str,
    is_endless: &Cell<bool>,
    ends: impl Fn(usize) -> Option<Found<'t>>,
) -> Option<Found<'t>> {
    if is_endless.get() {
        return None;
    }
    let Some((head, behind)) = left.split_once('>') else {
        is_endless.set(true);
        return None;
    };
    let begins = text.len() - behind.len();
    if let Some(head) = head.strip_suffix('/') {
        let is_it = head.is_empty() || head.starts_with(is_space);
        return is_it.then_some(Found {
            from: at,
            to: begins,
            inside: None,
        });
    }
    let mut places = memchr::memmem::find_iter(behind.as_bytes(), "</").map(|found| begins + found);
    let end = places.find_map(ends);
    is_endless.set(end.is_none());
    end.map(|end| Found {
        from: at,
        to: end.to,
        inside: text.get(begins..end.from),
    })
}

/// An item of a list: `<rdf:li>…</rdf:li>`, whatever its words begin with.
fn item_at<'t>(text: &'t str, at: usize, is_endless: &Cell<bool>) -> Option<Found<'t>> {
    let past = |text: &str| -> Option<usize> { Some(past_name(text)?.strip_prefix(":li")?.len()) };
    let left = from(text, at).strip_prefix('<')?;
    let left = left.get(left.len() - past(left)?..)?;
    let is_word = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    if left.starts_with(is_word) {
        return None;
    }
    let ends = |at: usize| {
        let left = from(text, at).strip_prefix("</")?;
        let left = left.get(left.len() - past(left)?..)?;
        let behind = left.trim_start_matches(is_space).strip_prefix('>')?;
        Some(Found {
            from: at,
            to: text.len() - behind.len(),
            inside: None,
        })
    };
    let found = element_in(text, at, left, is_endless, ends);
    // Any sign can stand behind its name here, as long as that has ended.
    found.or_else(|| {
        let (head, behind) = left.split_once('>').filter(|_| !is_endless.get())?;
        head.ends_with('/').then(|| Found {
            from: at,
            to: text.len() - behind.len(),
            inside: None,
        })
    })
}

/// The text in a piece of XML.
fn plain(xml: &str) -> String {
    let (mut untagged, mut left) = (String::with_capacity(xml.len()), xml);
    while let Some((before, behind)) = left.split_once('<')
        && let Some((_, next)) = behind.split_once('>')
    {
        untagged.push_str(before);
        left = next;
    }
    untagged.push_str(left);
    let (mut text, mut left) = (String::with_capacity(untagged.len()), &*untagged);
    while let Some((before, behind)) = left.split_once('&') {
        text.push_str(before);
        if let Some((sign, next)) = entity_in(behind) {
            text.push(sign);
            left = next;
        } else {
            text.push('&');
            left = behind;
        }
    }
    text.push_str(left);
    trimmed(&text).to_owned()
}

/// The sign that stands behind a `&`, and what comes after it.
fn entity_in(text: &str) -> Option<(char, &str)> {
    /// Longer than any of them.
    const LONGEST: usize = 9;
    let end = text.bytes().take(LONGEST).position(|byte| byte == b';')?;
    let (name, behind) = (text.get(..end)?, text.get(end + 1..)?);
    let code = if let Some(digits) = name.strip_prefix("#x") {
        let is_right = matches!(digits.len(), 1..=6) && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        u32::from_str_radix(digits, 16).ok().filter(|_| is_right)?
    } else if let Some(digits) = name.strip_prefix('#') {
        let is_right = matches!(digits.len(), 1..=7) && digits.bytes().all(|digit| digit.is_ascii_digit());
        digits.parse().ok().filter(|_| is_right)?
    } else {
        let sign = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => return None,
        };
        return Some((sign, behind));
    };
    // Half a sign is none, and says so.
    let is_half = (0xd800..0xe000).contains(&code);
    let sign = if is_half {
        char::REPLACEMENT_CHARACTER
    } else {
        char::from_u32(code)?
    };
    Some((sign, behind))
}
