//! Do the rest: after a few names in a list were changed by hand, the names that the same change gives the items like
//! them.
//!
//! The renames done by hand are the examples, and the rule is the one the synthesizer finds for them
//! ([`synthesize_with_doubt`]). It is only offered for the names that look as the examples looked before
//! (`Shape`): `IMG_0412.jpg` and `IMG_0413.jpg` renamed by hand speak for `IMG_0420.jpg`, and not for `notes.txt`
//! beside them. Nothing here reads a disk or changes a name.

use super::parse::ParsedName;
use super::{Example, synthesize_with_doubt};
use crate::cut::Cut as _;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

/// The most names the rule is chosen among: the synthesizer tries every rule it finds on each of them. The rule
/// chosen names all the others.
const MOST_WEIGHED: usize = 400;

/// The most UTF-16 units a name has in Windows.
const MOST_UNITS: usize = 255;

/// A name that was changed by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The name it had.
    pub from: String,
    /// The name it was given.
    pub to: String,
    /// How many items the list showed before it when it was renamed, those renamed by hand before it left out.
    pub before: usize,
}

/// An item the list shows that wasn't renamed by hand.
#[derive(Clone, Copy, Debug)]
pub struct Other<'a> {
    /// Its name.
    pub name: &'a str,
    /// Whether the change could be meant for it too: it is a file as the examples are, or a folder as they are.
    pub alike: bool,
}

/// What doing the rest would rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rest {
    /// The items to rename, each by its place among the others, with its new name: in the list's order.
    pub names: Vec<(usize, String)>,
    /// The rule, as the synthesizer words it.
    pub rule: String,
}

/// The names that the change made by hand in `done`, the oldest first, gives the `others` that look like what was
/// renamed. `taken` holds every name in the folder, in lower case. A name that another item has and keeps is left
/// out, and so are names that two items would get. `None` when the renames follow no rule, or nothing is left to
/// rename by it.
///
/// With more than two renames that follow no one rule, the last two alone are the examples: somebody began
/// another change.
#[must_use]
pub fn rest<S: BuildHasher>(done: &[Done], others: &[Other<'_>], taken: &HashSet<String, S>) -> Option<Rest> {
    if done.len() < 2 {
        return None;
    }
    let all = by_examples(done, 0, others, taken);
    all.or_else(|| {
        by_examples(
            done,
            done.len().checked_sub(2).filter(|&first| first > 0)?,
            others,
            taken,
        )
    })
}

/// An item's place in the list as it was before anything was renamed.
#[derive(Clone, Copy)]
enum Slot {
    /// One of the others, by its place among them.
    Other(usize),
    /// One that was renamed by hand, by its place in `done`.
    Done(usize),
}

/// [`rest`] with the renames from `first` on as the examples. Those before it only take their places in the list.
fn by_examples<S: BuildHasher>(
    done: &[Done],
    first: usize,
    others: &[Other<'_>],
    taken: &HashSet<String, S>,
) -> Option<Rest> {
    let given = done.get(first..)?;
    let mut shape = Shape::of(&given.first()?.from);
    for example in given.iter().skip(1) {
        shape = shape.with(&example.from);
    }
    // The list as it was: each rename by hand goes back to where it stood, the last one first, as each counted the
    // later ones that were still in their places.
    let mut order: Vec<Slot> = (0..others.len()).map(Slot::Other).collect();
    for (nth, renamed) in done.iter().enumerate().rev() {
        order.insert(renamed.before.min(order.len()), Slot::Done(nth));
    }
    // The examples and the names like them, numbered in that order: a counter in the rule goes by these numbers.
    let batch: Vec<(Slot, &str)> = order
        .into_iter()
        .filter_map(|slot| match slot {
            Slot::Done(nth) if nth >= first => Some((slot, done.get(nth)?.from.as_str())),
            Slot::Done(_) => None,
            Slot::Other(at) => {
                let other = others.get(at)?;
                (other.alike && shape.takes(other.name)).then_some((slot, other.name))
            }
        })
        .collect();
    let examples: Vec<Example> = batch
        .iter()
        .enumerate()
        .filter_map(|(index, (slot, _))| match slot {
            Slot::Done(nth) => done.get(*nth).map(|renamed| Example {
                index,
                from: renamed.from.clone(),
                to: renamed.to.clone(),
            }),
            Slot::Other(_) => None,
        })
        .collect();
    if examples.len() == batch.len() {
        return None;
    }
    let weighed: Vec<String> = batch
        .iter()
        .take(MOST_WEIGHED)
        .map(|(_, name)| (*name).to_owned())
        .collect();
    let (rule, _) = synthesize_with_doubt(&examples, &weighed)?;
    let offered = batch.iter().enumerate().filter_map(|(index, (slot, name))| {
        let Slot::Other(at) = slot else {
            return None;
        };
        let new = rule.apply(name, index);
        // Nothing but an extension is left of a name whose words the rule didn't find.
        let whole = !new.starts_with('.') || name.starts_with('.');
        (new != *name && whole && can_be_a_name(&new)).then_some((*at, *name, new))
    });
    let names = free(offered.collect(), taken);
    (!names.is_empty()).then_some(Rest {
        names,
        rule: rule.description,
    })
}

/// Whether Windows takes `name` for a file or a folder.
fn can_be_a_name(name: &str) -> bool {
    let refused = |c: char| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || u32::from(c) < 0x20;
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.chars().any(refused)
        && name.encode_utf16().count() <= MOST_UNITS
}

/// Those of `named`, each an item's place, its name and its new name, whose new name is free: no item that keeps its
/// name has it, and no other item gets it. An item that is left out keeps its name, which can take another's new
/// one, so this goes on until nothing more is left out.
fn free<S: BuildHasher>(mut named: Vec<(usize, &str, String)>, taken: &HashSet<String, S>) -> Vec<(usize, String)> {
    loop {
        let leaving: HashSet<String> = named.iter().map(|(_, name, _)| name.to_lowercase()).collect();
        let mut wanted: HashMap<String, usize> = HashMap::new();
        for (_, _, new) in &named {
            *wanted.entry(new.to_lowercase()).or_default() += 1;
        }
        let before = named.len();
        named.retain(|(_, name, new)| {
            let (lower, own) = (new.to_lowercase(), name.to_lowercase());
            // Another case of its own name is no other name to Windows.
            let kept_by_another = lower != own && taken.contains(&lower) && !leaving.contains(&lower);
            !kept_by_another && wanted.get(&lower) == Some(&1)
        });
        if named.len() == before {
            return named.into_iter().map(|(at, _, new)| (at, new)).collect();
        }
    }
}

/// One word or number of a name, as the examples have it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    /// This word, in lower case: every example has it here.
    Word(String),
    /// A number.
    Digits,
    /// A word, another one in each example.
    Letters,
    /// A word or a number.
    Any,
}

impl Part {
    /// What one example's `token` stands for: a word for itself, a number for any number, as numbers are what
    /// differs from one name of a series to the next.
    fn of(token: &str) -> Part {
        if is_number(token) {
            Part::Digits
        } else {
            Part::Word(lowered(token).collect())
        }
    }

    /// Whether `token` is one of these.
    fn takes(&self, token: &str) -> bool {
        match self {
            Part::Word(word) => lowered(token).eq(word.chars()),
            Part::Digits => is_number(token),
            Part::Letters => !is_number(token),
            Part::Any => true,
        }
    }

    /// This, made wide enough to take `token` too.
    fn with(&self, token: &str) -> Part {
        if self.takes(token) {
            return self.clone();
        }
        match self {
            Part::Word(_) | Part::Letters if !is_number(token) => Part::Letters,
            _ => Part::Any,
        }
    }
}

/// `token` in lower case, each letter by itself: the same letters whatever stands around them.
fn lowered(token: &str) -> impl Iterator<Item = char> + '_ {
    token.chars().flat_map(char::to_lowercase)
}

/// Whether `token`, a run of letters or of digits, is one of digits.
fn is_number(token: &str) -> bool {
    token.starts_with(|c: char| c.is_ascii_digit())
}

/// What stands between two parts, or around them: this text, or anything where the examples differ.
type Between = Option<String>;

/// Whether `text` is what `between` asks for.
fn fits(between: &Between, text: &str) -> bool {
    between.as_deref().is_none_or(|asked| asked == text)
}

/// `between` as it is where `text` fits it, and anything where it doesn't.
fn widened(between: &Between, text: &str) -> Between {
    between.clone().filter(|asked| asked == text)
}

/// A name read for its shape: its words and numbers, what stands around each, and its extension.
struct Read<'a> {
    tokens: Vec<&'a str>,
    /// What stands before each token, and after the last one: one more than there are tokens.
    between: Vec<&'a str>,
    /// In lower case, without its dot.
    extension: String,
}

impl<'a> Read<'a> {
    fn of(name: &'a str) -> Self {
        let parsed = ParsedName::parse(name);
        let stem = parsed.stem;
        let (mut tokens, mut between, mut at) = (Vec::new(), Vec::new(), 0);
        for token in &parsed.tokens {
            between.push(stem.cut(at..token.byte_start));
            tokens.push(stem.cut(token.byte_start..token.byte_end));
            at = token.byte_end;
        }
        between.push(stem.cut(at..));
        Read {
            tokens,
            between,
            extension: parsed.ext.to_lowercase(),
        }
    }

    /// The token at `at`, with what stands before it.
    fn ahead(&self, at: usize) -> Option<(&'a str, &'a str)> {
        Some((*self.between.get(at)?, *self.tokens.get(at)?))
    }

    /// The token `back` places before the last one, with what stands after it.
    fn behind(&self, back: usize) -> Option<(&'a str, &'a str)> {
        let at = self.tokens.len().checked_sub(back + 1)?;
        Some((*self.tokens.get(at)?, *self.between.get(at + 1)?))
    }
}

/// How the names that were renamed by hand looked before: a name of the same look is one the change is offered for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shape {
    /// The extension they all have, in lower case, or `None` where they differ.
    extension: Option<String>,
    parts: Parts,
}

/// The words and numbers of a [`Shape`].
#[derive(Clone, Debug, PartialEq, Eq)]
enum Parts {
    /// As many as each example has: every part, and what stands before each and after the last.
    All { parts: Vec<Part>, between: Vec<Between> },
    /// The examples have more or fewer: what they begin with, each part after what stands before it, and what they
    /// end with, each part before what stands after it, the last one first. Anything can be in the middle.
    Ends {
        head: Vec<(Between, Part)>,
        tail: Vec<(Part, Between)>,
    },
}

impl Shape {
    /// The shape of one name.
    fn of(name: &str) -> Shape {
        let read = Read::of(name);
        Shape {
            parts: Parts::All {
                parts: read.tokens.iter().map(|token| Part::of(token)).collect(),
                between: read.between.iter().map(|text| Some((*text).to_owned())).collect(),
            },
            extension: Some(read.extension),
        }
    }

    /// This shape, made wide enough for `name` too.
    fn with(self, name: &str) -> Shape {
        let read = Read::of(name);
        let extension = self.extension.filter(|extension| *extension == read.extension);
        let parts = match self.parts {
            Parts::All { parts, between } if parts.len() == read.tokens.len() => Parts::All {
                parts: parts
                    .iter()
                    .zip(&read.tokens)
                    .map(|(part, token)| part.with(token))
                    .collect(),
                between: between
                    .iter()
                    .zip(&read.between)
                    .map(|(asked, text)| widened(asked, text))
                    .collect(),
            },
            Parts::All { parts, between } => {
                let head = parts.iter().cloned().enumerate();
                let head = head.filter_map(|(at, part)| Some((between.get(at)?.clone(), part)));
                let tail = parts.iter().cloned().enumerate().rev();
                let tail = tail.filter_map(|(at, part)| Some((part, between.get(at + 1)?.clone())));
                Parts::ends(head.collect(), tail.collect(), parts.len(), &read)
            }
            Parts::Ends { head, tail } => {
                let most = head.len() + tail.len();
                Parts::ends(head, tail, most, &read)
            }
        };
        Shape { extension, parts }
    }

    /// Whether `name` looks as the examples did.
    fn takes(&self, name: &str) -> bool {
        let read = Read::of(name);
        if self
            .extension
            .as_ref()
            .is_some_and(|extension| *extension != read.extension)
        {
            return false;
        }
        match &self.parts {
            Parts::All { parts, between } => {
                parts.len() == read.tokens.len()
                    && parts.iter().zip(&read.tokens).all(|(part, token)| part.takes(token))
                    && between.iter().zip(&read.between).all(|(asked, text)| fits(asked, text))
            }
            Parts::Ends { head, tail } => {
                read.tokens.len() >= head.len() + tail.len()
                    && Parts::begins(head, &read) == head.len()
                    && Parts::ends_in(tail, &read) == tail.len()
            }
        }
    }
}

impl Parts {
    /// How many parts of `head` the name begins with.
    fn begins(head: &[(Between, Part)], read: &Read<'_>) -> usize {
        let fitting = head.iter().enumerate().take_while(|(at, (asked, part))| {
            read.ahead(*at)
                .is_some_and(|(text, token)| fits(asked, text) && part.takes(token))
        });
        fitting.count()
    }

    /// How many parts of `tail` the name ends with.
    fn ends_in(tail: &[(Part, Between)], read: &Read<'_>) -> usize {
        let fitting = tail.iter().enumerate().take_while(|(back, (part, asked))| {
            read.behind(*back)
                .is_some_and(|(token, text)| part.takes(token) && fits(asked, text))
        });
        fitting.count()
    }

    /// What is left of `head` and `tail` for a name that has more or fewer parts than the examples before it: the
    /// parts it begins and ends with as well, `most` of them together, which is as many as the shortest of those
    /// examples has. No part is made wider here, as nothing says which of its parts stand for which.
    fn ends(mut head: Vec<(Between, Part)>, mut tail: Vec<(Part, Between)>, most: usize, read: &Read<'_>) -> Parts {
        head.truncate(Self::begins(&head, read));
        // A part of a short name is not both of its beginning and of its end.
        let room = most.min(read.tokens.len()).saturating_sub(head.len());
        tail.truncate(Self::ends_in(&tail, read).min(room));
        Parts::Ends { head, tail }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(from: &str, to: &str, before: usize) -> Done {
        Done {
            from: from.into(),
            to: to.into(),
            before,
        }
    }

    /// What doing the rest names `others`, which are all files as the examples are: each old name and its new one.
    fn names(renamed: &[Done], others: &[&str]) -> Vec<(String, String)> {
        let mut taken: HashSet<String> = others.iter().map(|name| name.to_lowercase()).collect();
        taken.extend(renamed.iter().map(|renamed| renamed.to.to_lowercase()));
        let listed: Vec<Other<'_>> = others.iter().map(|name| Other { name, alike: true }).collect();
        let Some(found) = rest(renamed, &listed, &taken) else {
            return Vec::new();
        };
        let named = found.names.into_iter();
        named.map(|(at, new)| (others[at].to_owned(), new)).collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        let owned = expected.iter();
        owned.map(|(from, to)| ((*from).to_owned(), (*to).to_owned())).collect()
    }

    #[test]
    fn the_names_like_the_two_renamed_get_the_same_change() {
        let renamed = [
            done("IMG_0412.jpg", "Paris 0412.jpg", 0),
            done("IMG_0413.jpg", "Paris 0413.jpg", 0),
        ];
        let others = [
            "IMG_0414.jpg",
            "IMG_0420.jpg",
            "notes.txt",
            "DSC_0001.jpg",
            "IMG_0421.png",
        ];
        assert_eq!(
            names(&renamed, &others),
            pairs(&[("IMG_0414.jpg", "Paris 0414.jpg"), ("IMG_0420.jpg", "Paris 0420.jpg")])
        );
    }

    #[test]
    fn one_rename_is_no_rule() {
        let renamed = [done("IMG_0412.jpg", "Paris 0412.jpg", 0)];
        assert_eq!(names(&renamed, &["IMG_0414.jpg"]), Vec::new());
    }

    #[test]
    fn renames_that_follow_no_rule_offer_nothing() {
        let renamed = [done("a.txt", "budget.txt", 0), done("b.txt", "plan.txt", 0)];
        assert_eq!(names(&renamed, &["c.txt", "d.txt"]), Vec::new());
    }

    #[test]
    fn a_word_that_differs_in_the_examples_can_be_any_word() {
        let same = [
            done("2024-03-01 invoice.pdf", "invoice 2024-03-01.pdf", 0),
            done("2024-04-01 invoice.pdf", "invoice 2024-04-01.pdf", 0),
        ];
        let others = ["2024-05-02 invoice.pdf", "2024-05-02 receipt.pdf"];
        assert_eq!(
            names(&same, &others),
            pairs(&[("2024-05-02 invoice.pdf", "invoice 2024-05-02.pdf")])
        );
        let differing = [
            done("2024-03-01 invoice.pdf", "invoice 2024-03-01.pdf", 0),
            done("2024-04-01 receipt.pdf", "receipt 2024-04-01.pdf", 0),
        ];
        assert_eq!(
            names(&differing, &others),
            pairs(&[
                ("2024-05-02 invoice.pdf", "invoice 2024-05-02.pdf"),
                ("2024-05-02 receipt.pdf", "receipt 2024-05-02.pdf"),
            ])
        );
    }

    #[test]
    fn examples_with_more_and_fewer_words_share_their_beginning() {
        let renamed = [
            done("Copy of budget.xlsx", "budget.xlsx", 0),
            done("Copy of Q3 report.xlsx", "Q3 report.xlsx", 0),
        ];
        let others = [
            "Copy of plan.xlsx",
            "Copy of the long list.xlsx",
            "plan B.xlsx",
            "Copy of notes.txt",
        ];
        assert_eq!(
            names(&renamed, &others),
            pairs(&[
                ("Copy of plan.xlsx", "plan.xlsx"),
                ("Copy of the long list.xlsx", "the long list.xlsx"),
            ])
        );
    }

    #[test]
    fn a_counter_goes_on_in_the_lists_order() {
        // The list had beach, castle, dunes, forest: the first two were numbered, and stand elsewhere now.
        let first_two = [
            done("beach.jpg", "Trip 01.jpg", 0),
            done("castle.jpg", "Trip 02.jpg", 0),
        ];
        assert_eq!(
            names(&first_two, &["dunes.jpg", "forest.jpg"]),
            pairs(&[("dunes.jpg", "Trip 03.jpg"), ("forest.jpg", "Trip 04.jpg")])
        );
        // The third and the fourth were numbered, the fourth first: the two before them are 01 and 02.
        let last_two = [
            done("forest.jpg", "Trip 04.jpg", 3),
            done("dunes.jpg", "Trip 03.jpg", 2),
        ];
        assert_eq!(
            names(&last_two, &["beach.jpg", "castle.jpg", "island.jpg"]),
            pairs(&[
                ("beach.jpg", "Trip 01.jpg"),
                ("castle.jpg", "Trip 02.jpg"),
                ("island.jpg", "Trip 05.jpg"),
            ])
        );
    }

    #[test]
    fn items_of_another_kind_keep_their_places_and_their_names() {
        let renamed = [done("b.jpg", "Trip 02.jpg", 2), done("c.jpg", "Trip 03.jpg", 2)];
        let others = [
            Other {
                name: "album",
                alike: false,
            },
            Other {
                name: "a.jpg",
                alike: true,
            },
            Other {
                name: "d.jpg",
                alike: true,
            },
        ];
        let taken = ["album", "a.jpg", "d.jpg", "trip 02.jpg", "trip 03.jpg"].map(str::to_owned);
        let taken: HashSet<String> = taken.into_iter().collect();
        let found = rest(&renamed, &others, &taken).expect("a rule");
        assert_eq!(
            found.names,
            [(1, "Trip 01.jpg".to_owned()), (2, "Trip 04.jpg".to_owned())]
        );
    }

    #[test]
    fn a_name_that_is_taken_is_left_out_and_so_are_names_two_would_get() {
        let renamed = [
            done("IMG_0412.jpg", "Paris 0412.jpg", 0),
            done("IMG_0413.jpg", "Paris 0413.jpg", 0),
        ];
        // "Paris 0414.jpg" is there already, and keeps its name.
        let others = ["IMG_0414.jpg", "IMG_0415.jpg", "Paris 0414.jpg"];
        assert_eq!(names(&renamed, &others), pairs(&[("IMG_0415.jpg", "Paris 0415.jpg")]));
        // Both would be "x.txt".
        let dropped = [done("a 1.txt", "a.txt", 0), done("b 2.txt", "b.txt", 0)];
        assert_eq!(
            names(&dropped, &["x 3.txt", "x 4.txt", "y 5.txt"]),
            pairs(&[("y 5.txt", "y.txt")])
        );
    }

    #[test]
    fn a_name_that_another_item_leaves_is_free() {
        // Every page goes up by one, the last ones by hand: "page 2.txt" is free for the first once it is the third.
        let renamed = [done("page 4.txt", "page 5.txt", 3), done("page 3.txt", "page 4.txt", 2)];
        assert_eq!(
            names(&renamed, &["page 1.txt", "page 2.txt"]),
            pairs(&[("page 1.txt", "page 2.txt"), ("page 2.txt", "page 3.txt")])
        );
    }

    #[test]
    fn a_third_rename_by_the_same_rule_widens_what_is_like_them() {
        let two = [
            done("IMG_0412.jpg", "Paris 0412.jpg", 0),
            done("IMG_0413.jpg", "Paris 0413.jpg", 0),
        ];
        let others = ["DSC_0001.jpg", "IMG_0414.jpg"];
        assert_eq!(names(&two, &others), pairs(&[("IMG_0414.jpg", "Paris 0414.jpg")]));
        let mut three = two.to_vec();
        three.push(done("PIC_0002.jpg", "Paris 0002.jpg", 0));
        assert_eq!(
            names(&three, &others),
            pairs(&[("DSC_0001.jpg", "Paris 0001.jpg"), ("IMG_0414.jpg", "Paris 0414.jpg")])
        );
    }

    #[test]
    fn two_renames_by_another_rule_begin_anew() {
        let renamed = [
            done("IMG_0412.jpg", "Paris 0412.jpg", 0),
            done("IMG_0413.jpg", "Paris 0413.jpg", 0),
            done("report draft.txt", "report.txt", 0),
            done("plan draft.txt", "plan.txt", 0),
        ];
        let others = ["IMG_0414.jpg", "notes draft.txt"];
        assert_eq!(names(&renamed, &others), pairs(&[("notes draft.txt", "notes.txt")]));
    }

    #[test]
    fn a_name_windows_refuses_is_not_offered() {
        assert!(can_be_a_name("Paris 0412.jpg"));
        assert!(can_be_a_name(".gitignore.txt") && can_be_a_name("تقرير 2024.pdf"));
        for refused in ["", "a.", "a ", "a?b.txt", "a\tb"] {
            assert!(!can_be_a_name(refused), "{refused:?}");
        }
        assert!(!can_be_a_name(&"x".repeat(256)));
        // The rule keeps the second word, and "notes.txt" has one: only ".txt" would be left of it.
        let renamed = [
            done("my budget.txt", "budget.txt", 0),
            done("my plan.txt", "plan.txt", 0),
        ];
        let shape = Shape::of("my budget.txt").with("my plan.txt");
        assert!(!shape.takes("notes.txt"));
        assert_eq!(
            names(&renamed, &["notes.txt", "my list.txt"]),
            pairs(&[("my list.txt", "list.txt")])
        );
    }

    #[test]
    fn the_ends_of_a_shape_never_ask_for_more_than_an_example_has() {
        // "a b a b" begins and ends as "a b" does, which has two parts and not four.
        let shape = Shape::of("a b.txt").with("a b a b.txt");
        assert!(shape.takes("a b.txt") && shape.takes("a b a b.txt") && shape.takes("a b c.txt"));
        assert!(!shape.takes("b a.txt"));
    }

    #[test]
    fn a_shape_reads_words_numbers_and_what_stands_between() {
        let shape = Shape::of("IMG_0412.JPG").with("img_0413.jpg");
        assert!(shape.takes("Img_7.jpg"));
        for other in [
            "IMG-0412.jpg",
            "IMG_0412_b.jpg",
            "IMG_x.jpg",
            "IMG_0412.png",
            "0412_IMG.jpg",
        ] {
            assert!(!shape.takes(other), "{other}");
        }
        // Another separator in the second example: any will do there.
        assert!(Shape::of("IMG_0412.jpg").with("IMG-0413.jpg").takes("IMG 0414.jpg"));
        // A word in one and a number in the other: either.
        let either = Shape::of("a 1.txt").with("a b.txt");
        assert!(either.takes("a 22.txt") && either.takes("a c.txt") && !either.takes("b c.txt"));
    }
}
