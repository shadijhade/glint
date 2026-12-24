//! What a plugin adds to Glint beside its commands: previews and thumbnails of files, columns of the file list, marks on
//! files, answers in the palette, and places of its own. Each of them calls a function of the plugin's code.

use super::value::{Kind, Tone};
use super::{Plugin, Problem, check_call, extensions, line_of};
use crate::custom::{LONGEST_LABEL, hidden_in, label_beside};
use crate::text::shortened;
use serde::Deserialize;

/// The most characters of a [`Search`]'s keyword.
pub const LONGEST_KEYWORD: usize = 20;

/// The most characters of a [`Mark`] on an item, and of one on the folder that the items are in.
const LONGEST_MARK: usize = 12;
const LONGEST_ABOVE: usize = 40;

/// The most lines of what is said of a [`Mark`], and the most characters of one.
const MOST_LINES: usize = 10;
const LONGEST_TIP: usize = 200;

/// What the plugin shows of a file, beside the list and in a tab of the file's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// What it is called. No other preview of the plugin is.
    pub label: String,
    /// The function that shows a file.
    pub call: String,
    /// The extensions of the files it is for, in lower case and without the dot. There is at least one.
    pub types: Vec<String>,
}

/// The thumbnails that the plugin draws, where Windows has none or a poorer one. It has the first word on the files that
/// they are for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnails {
    /// The function that draws a file.
    pub call: String,
    /// The extensions of the files they are for, in lower case and without the dot. There is at least one.
    pub types: Vec<String>,
}

/// A column of the file list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// What stands above it. No other column of the plugin has it.
    pub label: String,
    /// The function that says what an item has in it.
    pub call: String,
    /// What its values are.
    pub kind: Kind,
    /// The extensions of the files that have something in it. Without any, all items can.
    pub types: Vec<String>,
}

/// Answers to what is typed in the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// What stands above the answers. No other search of the plugin has it.
    pub label: String,
    /// The function that answers.
    pub call: String,
    /// The word to type before a text that is for this search alone. Without one, it answers to every text that isn't for
    /// another, and its plugin reaches no servers.
    pub keyword: Option<String>,
}

/// A page of the plugin's own, which the sidebar leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What it is called. No other place of the plugin is.
    pub label: String,
    /// The function that shows it.
    pub call: String,
    /// The sign before its label, by its name.
    pub icon: Option<String>,
    /// Whether it is shown beside the files that are open, and not in a tab of its own.
    pub is_beside: bool,
}

/// Whether what has `types` is for a file with this extension, which is in lower case.
fn are_for(types: &[String], extension: &str) -> bool {
    types.iter().any(|of| of == extension)
}

impl Preview {
    /// Whether it is for a file with this extension, which is in lower case.
    #[must_use]
    pub fn is_for(&self, extension: &str) -> bool {
        are_for(&self.types, extension)
    }
}

impl Thumbnails {
    /// Whether they are for a file with this extension, which is in lower case.
    #[must_use]
    pub fn are_for(&self, extension: &str) -> bool {
        are_for(&self.types, extension)
    }
}

impl Column {
    /// Whether an item with this extension can have something in it. A folder has none, and the extension is in lower
    /// case.
    #[must_use]
    pub fn is_for(&self, extension: &str) -> bool {
        self.types.is_empty() || are_for(&self.types, extension)
    }
}

impl Search {
    /// The words of `typed` that this answers to, if it does.
    fn words_in<'a>(&self, typed: &'a str) -> Option<&'a str> {
        let typed = typed.trim_start();
        let Some(keyword) = &self.keyword else {
            return Some(typed.trim_end()).filter(|words| !words.is_empty());
        };
        let (first, words) = typed.split_once(char::is_whitespace)?;
        first.eq_ignore_ascii_case(keyword).then(|| words.trim())
    }
}

/// Which searches of these `plugins` answer when this is `typed`, each with the words it is asked for: those whose keyword
/// it begins with, and else those without one.
#[must_use]
pub fn searches_for<'a>(
    plugins: impl IntoIterator<Item = &'a Plugin>,
    typed: &'a str,
) -> Vec<(&'a Plugin, &'a Search, &'a str)> {
    let searches = plugins
        .into_iter()
        .flat_map(|plugin| plugin.searches.iter().map(move |search| (plugin, search)));
    let mut wanted: Vec<_> = searches
        .filter_map(|(plugin, search)| Some((plugin, search, search.words_in(typed)?)))
        .collect();
    if wanted.iter().any(|(_, search, _)| search.keyword.is_some()) {
        wanted.retain(|(_, search, _)| search.keyword.is_some());
    }
    wanted
}

/// What a plugin says of an item in a few letters, such as "M" for a file that was modified. It stands behind the item's
/// name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Mark {
    /// The letters.
    pub text: String,
    /// What they mean for the person, which is what gives them a color.
    pub tone: Option<Tone>,
    /// What there is to say of it, for who asks. It can have several lines.
    pub tip: Option<String>,
}

impl Mark {
    /// The mark as it can stand behind the name of an item: a short line that shows all it says. There is none when there
    /// is nothing in it.
    #[must_use]
    pub fn on_an_item(self) -> Option<Self> {
        self.of_at_most(LONGEST_MARK)
    }

    /// The mark as it can stand beside the name of the folder that the items are in, where there is more room.
    #[must_use]
    pub fn on_the_folder(self) -> Option<Self> {
        self.of_at_most(LONGEST_ABOVE)
    }

    fn of_at_most(self, longest: usize) -> Option<Self> {
        let is_clear = |text: &String| !text.trim().is_empty() && hidden_in(text).is_none();
        let lines = |tip: String| {
            let lines = tip.lines().filter_map(|line| line_of(line, LONGEST_TIP));
            lines.take(MOST_LINES).collect::<Vec<_>>().join("\n")
        };
        Some(Self {
            text: Some(self.text)
                .filter(is_clear)
                .map(|text| shortened(text.trim(), longest).into_owned())?,
            tone: self.tone,
            tip: self.tip.map(lines).filter(|tip| !tip.is_empty()),
        })
    }
}

/// A preview as it is written.
#[derive(Deserialize)]
pub(super) struct WrittenPreview {
    label: String,
    call: String,
    #[serde(default)]
    types: Vec<String>,
}

/// Thumbnails as they are written.
#[derive(Deserialize)]
pub(super) struct WrittenThumbnails {
    call: String,
    #[serde(default)]
    types: Vec<String>,
}

/// A column as it is written.
#[derive(Deserialize)]
pub(super) struct WrittenColumn {
    label: String,
    call: String,
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    types: Vec<String>,
}

/// The marks as they are written.
#[derive(Deserialize)]
pub(super) struct WrittenMarks {
    call: String,
}

/// A search as it is written.
#[derive(Deserialize)]
pub(super) struct WrittenSearch {
    label: String,
    call: String,
    keyword: Option<String>,
}

/// A place as it is written.
#[derive(Deserialize)]
pub(super) struct WrittenPlace {
    label: String,
    call: String,
    icon: Option<String>,
    #[serde(default)]
    beside: bool,
}

/// `label` as a part of a plugin can have it, beside those of its kind that are called `others`.
///
/// # Errors
///
/// When it is empty or too long, or one of the others has it.
fn label_of<'a>(others: impl Iterator<Item = &'a str>, label: &str) -> Result<String, Problem> {
    label_beside(others, label).map_err(Problem::Command)
}

/// The extensions that `written` stands for, where there has to be one.
///
/// # Errors
///
/// When there is none, or no file's name can end like one of them.
fn some_extensions(written: &[String]) -> Result<Vec<String>, Problem> {
    let types = extensions(written)?;
    if types.is_empty() {
        return Err(Problem::NoTypes);
    }
    Ok(types)
}

impl WrittenPreview {
    /// The preview it is, after those `before` it in its plugin. `has_code` is whether that has any.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub(super) fn read(self, before: &[Preview], has_code: bool) -> Result<Preview, Problem> {
        let label = label_of(before.iter().map(|other| other.label.as_str()), &self.label)?;
        check_call(&self.call, has_code)?;
        Ok(Preview {
            label,
            call: self.call,
            types: some_extensions(&self.types)?,
        })
    }
}

impl WrittenThumbnails {
    /// The thumbnails they are. `has_code` is whether their plugin has any.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in them.
    pub(super) fn read(self, has_code: bool) -> Result<Thumbnails, Problem> {
        check_call(&self.call, has_code)?;
        Ok(Thumbnails {
            call: self.call,
            types: some_extensions(&self.types)?,
        })
    }
}

impl WrittenColumn {
    /// The column it is, after those `before` it in its plugin. `has_code` is whether that has any.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub(super) fn read(self, before: &[Column], has_code: bool) -> Result<Column, Problem> {
        let label = label_of(before.iter().map(|other| other.label.as_str()), &self.label)?;
        check_call(&self.call, has_code)?;
        Ok(Column {
            label,
            call: self.call,
            kind: self.kind,
            types: extensions(&self.types)?,
        })
    }
}

impl WrittenMarks {
    /// The function that says what the marks are. `has_code` is whether the plugin has any.
    ///
    /// # Errors
    ///
    /// When there can't be such a function.
    pub(super) fn read(self, has_code: bool) -> Result<String, Problem> {
        check_call(&self.call, has_code)?;
        Ok(self.call)
    }
}

impl WrittenSearch {
    /// The search it is, after those `before` it in its plugin. `has_code` is whether that has any, and `reaches` whether
    /// it may reach other computers.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub(super) fn read(self, before: &[Search], has_code: bool, reaches: bool) -> Result<Search, Problem> {
        let label = label_of(before.iter().map(|other| other.label.as_str()), &self.label)?;
        check_call(&self.call, has_code)?;
        if self.keyword.is_none() && reaches {
            return Err(Problem::NoKeyword);
        }
        if let Some(keyword) = self.keyword.as_ref().filter(|keyword| !is_keyword(keyword)) {
            return Err(Problem::NotAKeyword(shortened(keyword, LONGEST_LABEL).into_owned()));
        }
        Ok(Search {
            label,
            call: self.call,
            keyword: self.keyword,
        })
    }
}

impl WrittenPlace {
    /// The place it is, after those `before` it in its plugin. `has_code` is whether that has any.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub(super) fn read(self, before: &[Place], has_code: bool) -> Result<Place, Problem> {
        let label = label_of(before.iter().map(|other| other.label.as_str()), &self.label)?;
        check_call(&self.call, has_code)?;
        Ok(Place {
            label,
            call: self.call,
            icon: self.icon,
            is_beside: self.beside,
        })
    }
}

/// Whether `keyword` is typed the same on every keyboard, and without a thought.
fn is_keyword(keyword: &str) -> bool {
    (1..=LONGEST_KEYWORD).contains(&keyword.len())
        && keyword.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::super::{Fault, Part, Plugin};
    use super::*;
    use crate::custom::Problem as OfACommand;

    /// A plugin that has code and these `parts`.
    ///
    /// # Errors
    ///
    /// As [`Plugin::read`].
    fn read(parts: &str) -> Result<Plugin, Fault> {
        Plugin::read("desk", &format!(r#"{{"main": "main.ts", {parts}}}"#))
    }

    fn plugin(parts: &str) -> Plugin {
        read(parts).unwrap_or_else(|fault| panic!("{parts}: {fault:?}"))
    }

    /// What is wrong in number `number` of the one kind of `parts` there is.
    fn wrong(parts: &str, number: usize) -> (Part, Problem) {
        match read(parts) {
            Err(Fault::In {
                part,
                number: at,
                problem,
            }) if at == number => (part, problem),
            other => panic!("{parts}: {other:?}"),
        }
    }

    /// What is asked for once this is `typed`: the label of each search, and its words.
    fn asked<'a>(plugins: &'a [Plugin], typed: &'a str) -> Vec<(&'a str, &'a str)> {
        let searches = searches_for(plugins, typed).into_iter();
        searches
            .map(|(_, search, words)| (search.label.as_str(), words))
            .collect()
    }

    #[test]
    fn a_keyword_leaves_a_text_to_its_search_alone() {
        let plugins = [
            r#""search": [{"label": "Projects", "call": "a"}, {"label": "Packages", "call": "b", "keyword": "npm"}]"#,
            r#""commands": [{"label": "Open", "call": "a"}]"#,
            r#""search": [{"label": "Notes", "call": "a"}]"#,
        ]
        .map(plugin);
        for typed in ["", "  ", "\u{3000}"] {
            assert_eq!(asked(&plugins, typed), []);
        }
        assert_eq!(
            asked(&plugins, " two  words "),
            [("Projects", "two  words"), ("Notes", "two  words")]
        );
        // The keyword alone can be the beginning of a word.
        assert_eq!(asked(&plugins, "npm"), [("Projects", "npm"), ("Notes", "npm")]);
        assert_eq!(
            asked(&plugins, "npmrc x"),
            [("Projects", "npmrc x"), ("Notes", "npmrc x")]
        );
        assert_eq!(asked(&plugins, " NPM  left pad "), [("Packages", "left pad")]);
        assert_eq!(asked(&plugins, "npm\u{3000}react"), [("Packages", "react")]);
        assert_eq!(asked(&plugins, "npm "), [("Packages", "")]);
    }

    #[test]
    fn what_is_typed_in_the_palette_goes_to_no_server_by_itself() {
        let search = |more: &str, may: &str| {
            format!(r#""search": [{{"label": "Packages", "call": "a"{more}}}], "may": [{{{may}, "why": "To look"}}]"#)
        };
        let host = r#""reach": ["registry.npmjs.org"]"#;
        assert_eq!(wrong(&search("", host), 1), (Part::Search, Problem::NoKeyword));
        assert_eq!(
            wrong(&search("", r#""reach": "added""#), 1),
            (Part::Search, Problem::NoKeyword)
        );
        plugin(&search(r#", "keyword": "npm""#, host));
        plugin(&search("", r#""read": "picked""#));
    }

    #[test]
    fn a_plugin_adds_more_than_commands() {
        let read = plugin(
            r#"
            "previews": [{"label": " Pages  of it", "call": "pages", "types": [".PDF"]}],
            "thumbnails": [{"call": "cover", "types": ["*.Pdf"]}],
            "columns": [
                {"label": "Pages", "call": "count", "kind": "number", "types": ["pdf"]},
                {"label": "Title", "call": "title"}
            ],
            "marks": [{"call": "marks"}],
            "search": [{"label": "PDFs", "call": "find", "keyword": "pdf"}, {"label": "Titles", "call": "titles"}],
            "places": [{"label": "All PDFs", "call": "all", "icon": "file"}]
            "#,
        );
        let types = vec!["pdf".to_owned()];
        assert_eq!(
            read.previews,
            [Preview {
                label: "Pages of it".into(),
                call: "pages".into(),
                types: types.clone()
            }]
        );
        assert!(read.previews[0].is_for("pdf") && !read.previews[0].is_for(""));
        let [cover] = &read.thumbnails[..] else {
            panic!("{:?}", read.thumbnails);
        };
        assert_eq!((cover.call.as_str(), &cover.types), ("cover", &types));
        assert!(cover.are_for("pdf") && !cover.are_for("") && !cover.are_for("PDF"));
        let column = |label: &str, call: &str, kind, types| Column {
            label: label.into(),
            call: call.into(),
            kind,
            types,
        };
        assert_eq!(
            read.columns,
            [
                column("Pages", "count", Kind::Number, types),
                column("Title", "title", Kind::Text, vec![])
            ]
        );
        assert!(!read.columns[0].is_for("") && read.columns[1].is_for(""));
        assert_eq!(read.marks, ["marks"]);
        let keywords = read.searches.iter().map(|search| search.keyword.as_deref());
        assert_eq!(keywords.collect::<Vec<_>>(), [Some("pdf"), None]);
        assert_eq!(read.places[0].icon.as_deref(), Some("file"));
        assert!(!read.adds_nothing() && read.commands.is_empty());
    }

    #[test]
    fn what_is_wrong_in_a_part_is_said_with_its_place() {
        let of = |kind: &str, inside: &str| format!(r#""{kind}": [{{"label": "A", "call": "a"{inside}}}]"#);
        assert_eq!(wrong(&of("previews", ""), 1), (Part::Preview, Problem::NoTypes));
        assert_eq!(wrong(&of("thumbnails", ""), 1), (Part::Thumbnails, Problem::NoTypes));
        assert_eq!(
            wrong(&of("columns", r#", "types": ["tar.gz"]"#), 1),
            (
                Part::Column,
                Problem::Command(OfACommand::NotAnExtension("tar.gz".into()))
            )
        );
        for no_keyword in ["", "a b", "PDF", "ä", "abcdefghijklmnopqrstu"] {
            assert_eq!(
                wrong(&of("search", &format!(r#", "keyword": "{no_keyword}""#)), 1),
                (Part::Search, Problem::NotAKeyword(no_keyword.into()))
            );
        }
        assert_eq!(
            wrong(r#""marks": [{"call": "a b"}]"#, 1),
            (Part::Marks, Problem::NotAFunction("a b".into()))
        );
        let two = r#""places": [{"label": "All", "call": "a"}, {"label": "all", "call": "b"}]"#;
        assert_eq!(
            wrong(two, 2),
            (Part::Place, Problem::Command(OfACommand::DuplicateLabel))
        );
        for (kind, part) in [
            ("previews", Part::Preview),
            ("thumbnails", Part::Thumbnails),
            ("columns", Part::Column),
            ("search", Part::Search),
            ("places", Part::Place),
        ] {
            let without_code = format!("{{{}}}", of(kind, r#", "types": ["pdf"]"#));
            let fault = Plugin::read("desk", &without_code).expect_err(kind);
            assert_eq!(
                fault,
                Fault::In {
                    part,
                    number: 1,
                    problem: Problem::NoCode
                }
            );
            let each = |number| format!(r#"{{"label": "{number}", "call": "a", "types": ["pdf"]}}"#);
            let many = Vec::from_iter((0..=part.most()).map(each)).join(",");
            assert_eq!(read(&format!(r#""{kind}": [{many}]"#)), Err(Fault::TooMany(part)));
        }
    }

    #[test]
    fn a_mark_is_a_few_letters_that_show_all_they_say() {
        let mark = |text: &str, tip: Option<&str>| Mark {
            text: text.into(),
            tone: Some(Tone::Warn),
            tip: tip.map(str::to_owned),
        };
        assert_eq!(
            mark(" M ", Some("Modified")).on_an_item(),
            Some(mark("M", Some("Modified")))
        );
        for nothing in ["", "  ", "a\u{202E}b", "a\nb"] {
            assert_eq!(mark(nothing, None).on_an_item(), None, "{nothing:?}");
            assert_eq!(mark(nothing, None).on_the_folder(), None, "{nothing:?}");
        }
        let long = mark("in the way of another", None);
        assert_eq!(long.clone().on_an_item(), Some(mark("in the…ther", None)));
        assert_eq!(long.clone().on_the_folder(), Some(long));
        let written: Mark = serde_json::from_str(r#"{"text": "M"}"#).expect("a mark");
        assert_eq!((written.tone, written.tip), (None, None));
    }

    #[test]
    fn what_is_said_of_a_mark_can_have_several_lines() {
        let tip = |tip: &str| {
            let (text, tone) = ("3".to_owned(), None);
            let tip = Some(tip.to_owned());
            Mark { text, tone, tip }.on_an_item().and_then(|mark| mark.tip)
        };
        assert_eq!(tip("2  staged\r\n\n 1 new\n").as_deref(), Some("2 staged\n1 new"));
        assert_eq!(tip("a\u{202E}b\nc").as_deref(), Some("c"));
        assert_eq!(tip(" \n"), None);
        assert_eq!(tip(&"a\n".repeat(MOST_LINES + 1)), Some(["a"; MOST_LINES].join("\n")));
    }
}
