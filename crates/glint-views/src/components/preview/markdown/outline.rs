//! The headings of a document, and the outline they make.

use super::links::LinkAction;
use crate::components::menus::{Entry, Node};
use crate::kit::RenderedText;
use crate::kit::prelude::*;
use glint_model::cut::Cut;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// The most headings an outline shows.
const MOST_OUTLINED: usize = 200;

/// A heading of the document: its anchor, and where its text is in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Heading {
    /// 1 for the document's title, to 6.
    pub level: usize,
    /// The anchor GitHub gives it (`#my-title`, with `-1`, `-2` for repeats).
    pub slug: String,
    /// Its text's UTF-8 byte range in the Markdown source.
    pub range: Range<usize>,
}

/// Whether `c` stays in a GitHub anchor: a letter, a digit, a combining mark, `-` or `_`.
fn anchor_char(c: char) -> bool {
    c.is_alphanumeric()
        || c == '-'
        || c == '_'
        || matches!(c as u32, 0x0300..=0x036F | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED | 0x0E31 | 0x0E34..=0x0E3A)
}

/// A heading's anchor as GitHub writes it: lower case, spaces as hyphens, punctuation gone (the repeats get their
/// number from [`headings`]).
fn slug_of(text: &str, names: &HashSet<String>) -> String {
    let mut out = String::new();
    for c in plain_heading(text, names).trim().chars().flat_map(char::to_lowercase) {
        if c == ' ' {
            out.push('-');
        } else if anchor_char(c) {
            out.push(c);
        }
    }
    out
}

/// The words of a heading without the Markdown around them: a link as its text, no emphasis or code marks. `names` are
/// those a link by reference can have.
fn plain_heading(text: &str, names: &HashSet<String>) -> String {
    let mut out: Vec<Option<char>> = Vec::new();
    // Where the brackets are in `out` that aren't closed yet.
    let mut open = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        rest = rest.cut(c.len_utf8()..);
        match c {
            '[' => {
                open.push(out.len());
                out.push(Some(c));
            }
            ']' => {
                // [text](url), [text][name] and the same of pictures, with a ! before them: the text.
                match open.pop().zip(after_address(rest, names)) {
                    Some((bracket, after)) => {
                        out[bracket] = None;
                        if let Some(mark) = bracket.checked_sub(1).filter(|&mark| out[mark] == Some('!')) {
                            out[mark] = None;
                        }
                        rest = after;
                    }
                    None => out.push(Some(c)),
                }
            }
            '*' | '`' | '~' => {}
            _ => out.push(Some(c)),
        }
    }
    out.into_iter().flatten().collect()
}

/// What comes after the address of a link, `(url)` or `[name]`, that `rest` begins with. A name that isn't one of
/// `names` makes no link.
fn after_address<'a>(rest: &'a str, names: &HashSet<String>) -> Option<&'a str> {
    if let Some(url) = rest.strip_prefix('(') {
        return url.split_once(')').map(|(_, after)| after);
    }
    let (name, after) = rest.strip_prefix('[')?.split_once(']')?;
    (name.is_empty() || names.contains(&reference_name(name))).then_some(after)
}

/// The names that links by reference can have in `source`: those of its lines `[name]: address`, also in a quote.
fn reference_names(source: &str) -> HashSet<String> {
    // Only what is between two pairs of brackets is looked up.
    if !source.contains("][") {
        return HashSet::new();
    }
    let lines = source.lines().filter_map(|line| {
        let line = line.trim_start_matches(['>', ' ', '\t']).strip_prefix('[')?;
        line.split_once("]:").map(|(name, _)| reference_name(name))
    });
    lines.collect()
}

/// `name` as names are compared: in lower case, with one space where there are several.
fn reference_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The headings of a Markdown source whose text begins at `start`, in order: `# Title` lines and `Title` over `===` or
/// `---`, outside code fences. Repeated titles get `-1`, `-2`, as GitHub numbers them.
pub(super) fn headings(source: &str, start: usize) -> Vec<Heading> {
    let mut found: Vec<Heading> = Vec::new();
    let names = reference_names(source.cut(start..));
    let mut add = |level, text: &str, range| {
        let slug = slug_of(text, &names);
        found.push(Heading { level, slug, range });
    };
    let mut fence: Option<(char, usize)> = None;
    let mut previous: Option<(Range<usize>, &str)> = None;
    let mut at = start;
    for line in source.cut(start..).split_inclusive('\n') {
        let start = at;
        at += line.len();
        let trimmed_end = line.trim_end_matches(['\n', '\r']);
        let indent = trimmed_end.len() - trimmed_end.trim_start_matches(' ').len();
        let body = trimmed_end.cut(indent..);
        // Code fences hide what is inside them.
        let fence_char = body.chars().next().filter(|c| matches!(c, '`' | '~'));
        if let Some(fc) = fence_char {
            let run = body.chars().take_while(|&c| c == fc).count();
            if run >= 3 && indent <= 3 {
                match fence {
                    None => fence = Some((fc, run)),
                    Some((open, n)) if open == fc && run >= n && body.cut(run..).trim().is_empty() => fence = None,
                    _ => {}
                }
                previous = None;
                continue;
            }
        }
        if fence.is_some() {
            continue;
        }
        if indent <= 3 {
            // ATX: 1 to 6 #, then a space.
            let hashes = body.chars().take_while(|&c| c == '#').count();
            if (1..=6).contains(&hashes) && (body.len() == hashes || body.cut(hashes..).starts_with([' ', '\t'])) {
                let text_start = hashes + body.cut(hashes..).len() - body.cut(hashes..).trim_start().len();
                let mut text = body.cut(text_start.min(body.len())..).trim_end();
                // A closing run of #s.
                let without = text.trim_end_matches('#');
                if without.len() < text.len() && (without.is_empty() || without.ends_with([' ', '\t'])) {
                    text = without.trim_end();
                }
                if !text.is_empty() {
                    let from = start + indent + (body.len() - body.cut(text_start.min(body.len())..).len());
                    add(hashes, text, from..from + text.len());
                }
                previous = None;
                continue;
            }
            // Setext: a line of = or - under a line of text.
            let underline = !body.is_empty()
                && (body.chars().all(|c| c == '=') || body.chars().all(|c| c == '-'))
                && trimmed_end.trim_end() == trimmed_end.trim_end_matches([' ', '\t']);
            if underline && let Some((range, text)) = previous.take() {
                add(if body.starts_with('=') { 1 } else { 2 }, text, range);
                continue;
            }
        }
        previous = if body.is_empty() || indent > 3 || body.starts_with(['>', '-', '*', '+', '|']) {
            None
        } else {
            let from = start + indent;
            Some((from..from + body.trim_end().len(), body.trim_end()))
        };
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for heading in &mut found {
        let count = seen.entry(heading.slug.clone()).or_insert(0);
        if *count > 0 {
            heading.slug = format!("{}-{count}", heading.slug);
        }
        *count += 1;
    }
    found
}

/// The headings an outline shows: all of them, or when those are too many, the levels from the top down that aren't. Of
/// a document whose top level alone is too many, the first ones.
fn outlined(headings: &[Heading]) -> impl Iterator<Item = &Heading> {
    let down_to = |level: usize| headings.iter().filter(move |heading| heading.level <= level);
    let fits = |level: &usize| (2..=MOST_OUTLINED).contains(&down_to(*level).count());
    let deepest = (1..=6).rev().find(fits).unwrap_or(6);
    down_to(deepest).take(MOST_OUTLINED)
}

/// The outline's rows: the headings as the document `text` shows them, each indented by the ones it is under.
pub(super) fn rows(headings: &[Heading], text: &RenderedText) -> Vec<Node> {
    let mut above: Vec<usize> = Vec::new();
    let names = reference_names(text.source());
    let row = |heading: &Heading| {
        let shown = text.range_for_source(heading.range.clone());
        let shown = shown.map(|range| text.as_str().cut(range).trim());
        // One that is a picture goes by its words.
        let title = match shown {
            Some(title) if !title.is_empty() => title.replace('\n', " "),
            _ => plain_heading(text.source().cut(heading.range.clone()), &names),
        };
        above.retain(|&level| level < heading.level);
        let action = LinkAction::Heading(heading.range.clone());
        let mut row = Entry::pick(title.into(), IconName::ListTree, action).at_level(above.len());
        row.icon = None;
        above.push(heading.level);
        Node::Item(row)
    };
    outlined(headings).map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_are_made_the_way_github_makes_them() {
        let slug_of = |text| slug_of(text, &HashSet::new());
        assert_eq!(slug_of("Getting Started"), "getting-started");
        assert_eq!(slug_of("What's new? (v2.0)"), "whats-new-v20");
        assert_eq!(slug_of("The `fd` tool"), "the-fd-tool");
        assert_eq!(slug_of("**Bold** and [a link](https://example.com)"), "bold-and-a-link");
        assert_eq!(slug_of("snake_case stays"), "snake_case-stays");
        assert_eq!(slug_of("تقرير الربع الأول"), "تقرير-الربع-الأول");
        assert_eq!(slug_of("Ünïcode Ñame"), "ünïcode-ñame");
    }

    #[test]
    fn a_link_by_reference_in_a_heading_is_its_text() {
        let source = "## [Install][docs]\n\n## [Use][The  Guide] and [more](x.md)\n\n## [One][1] or [two][2]\n\n\
                      ## [Array][0]\n\n## [1.0.0] - 2026\n\n## [Same][]\n\n## [![Logo][pic]][docs]\n\n\
                      [docs]: x.md\n> [the guide]: y.md\n[1]: z.md\n[2]: z.md\n[pic]: logo.png\n[1.0.0]: z.md\n[same]: z.md\n";
        let slugs: Vec<_> = headings(source, 0).into_iter().map(|heading| heading.slug).collect();
        let expected = [
            "install",
            "use-and-more",
            "one-or-two",
            // Nothing is called 0: it is no link.
            "array0",
            "100---2026",
            "same",
            "logo",
        ];
        assert_eq!(slugs, expected);
        let plain = |text| plain_heading(text, &reference_names(source));
        assert_eq!(plain("[![The *logo*][pic]][docs] [![x](y)](z)!"), "The logo x!");
        assert_eq!(plain("a [b] ![c] ] [d][0"), "a [b] ![c] ] [d][0");
    }

    #[test]
    fn headings_are_found_outside_code_with_their_places() {
        let source = "# Title\n\nText\n\n## Setup ##\n\n```sh\n# not a heading\n```\n\nSetext one\n==========\n\n### Setup\n\n#hashtag\n";
        let found = headings(source, 0);
        let slugs: Vec<_> = found.iter().map(|h| h.slug.as_str()).collect();
        assert_eq!(slugs, ["title", "setup", "setext-one", "setup-1"]);
        let levels: Vec<_> = found.iter().map(|h| h.level).collect();
        assert_eq!(levels, [1, 2, 1, 3]);
        assert_eq!(source.cut(found[0].range.clone()), "Title");
        assert_eq!(source.cut(found[1].range.clone()), "Setup");
        assert_eq!(source.cut(found[2].range.clone()), "Setext one");
        assert_eq!(source.cut(found[3].range.clone()), "Setup");
        assert_eq!(headings("Over dashes\n---\n", 0)[0].level, 2);
        // Arabic headings keep their text and their place (a byte range, not a character one).
        let arabic = "مقدمة\n\n# عنوان رئيسي\n";
        let found = headings(arabic, 0);
        assert_eq!(found.len(), 1);
        assert_eq!(arabic.cut(found[0].range.clone()), "عنوان رئيسي");
        assert_eq!(found[0].slug, "عنوان-رئيسي");
        // What is before the text has none.
        let source = "---\ntitle: A\n---\n# B\n";
        let found = headings(source, "---\ntitle: A\n---\n".len());
        assert_eq!(found.len(), 1);
        assert_eq!(source.cut(found[0].range.clone()), "B");
    }

    /// `count` headings of each of these levels, one after the other.
    fn of_levels(levels: &[(usize, usize)]) -> Vec<Heading> {
        let each = levels
            .iter()
            .flat_map(|&(level, count)| std::iter::repeat_n(level, count));
        let heading = |level| Heading {
            level,
            slug: String::new(),
            range: 0..0,
        };
        each.map(heading).collect()
    }

    #[test]
    fn an_outline_leaves_out_the_lowest_levels_of_a_document_with_too_many_headings() {
        let counts = |levels: &[(usize, usize)]| {
            let headings = of_levels(levels);
            let shown: Vec<_> = outlined(&headings).map(|heading| heading.level).collect();
            (1..=6)
                .map(|level| shown.iter().filter(|&&l| l == level).count())
                .collect::<Vec<_>>()
        };
        assert_eq!(counts(&[(1, 1), (2, 9), (3, 190)]), [1, 9, 190, 0, 0, 0], "all of them");
        assert_eq!(counts(&[(1, 1), (2, 9), (3, 191)]), [1, 9, 0, 0, 0, 0]);
        assert_eq!(counts(&[(2, 150), (4, 20), (6, 90)]), [0, 150, 0, 20, 0, 0]);
        // Only the title is at a level that isn't too many: as many as there is room for.
        assert_eq!(counts(&[(1, 1), (2, 500), (3, 9)]), [1, 199, 0, 0, 0, 0]);
        assert_eq!(counts(&[]), [0; 6]);
    }
}
