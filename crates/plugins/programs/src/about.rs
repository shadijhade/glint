//! What winget and Scoop say of a program, as a person wants to know it.

use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::sentence;
use glint_plugin::url::Url;
use glint_plugin::words::say;

/// What is known of a program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    /// What it is for.
    pub description: String,
    /// What there is to say of it, each with its name.
    pub facts: Vec<(String, String)>,
    /// The addresses that it has, each with its name.
    pub links: Vec<(String, String)>,
    /// What is new in it, in its publisher's words.
    pub news: String,
    /// The folder that it is in on this PC.
    pub folder: String,
    /// What Scoop says that is to be done once it is installed.
    pub notes: String,
}

/// What a person wants to know, by how winget and Scoop call it in English, and how it is called here.
const NAMES: [(&str, &str); 10] = [
    ("Version", sentence!("Newest version")),
    ("Publisher", sentence!("Publisher")),
    ("License", sentence!("License")),
    ("Release Date", sentence!("Released")),
    ("Homepage", sentence!("Home page")),
    ("Website", sentence!("Home page")),
    ("Release Notes Url", sentence!("What is new")),
    ("Publisher Support Url", sentence!("Help")),
    ("License Url", sentence!("License")),
    ("Privacy Url", sentence!("Privacy")),
];

fn name_here(name: &str) -> Option<&'static str> {
    NAMES.iter().find(|(own, _)| *own == name).map(|(_, here)| *here)
}

/// What winget or Scoop have for a program: each thing with its name, in the order in which they say them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fields(Vec<(String, String)>);

impl Fields {
    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(own, _)| own == name)
            .map(|(_, value)| value.as_str())
    }

    fn set(&mut self, name: &str, value: String) {
        match self.0.iter_mut().find(|(own, _)| own == name) {
            Some((_, old)) => *old = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }

    /// Writes another line below what there is under this name.
    fn add_line(&mut self, name: &str, line: &str) {
        if let Some((_, value)) = self.0.iter_mut().find(|(own, _)| own == name) {
            value.push('\n');
            value.push_str(line);
        }
    }

    /// Leaves out what has this name.
    #[must_use]
    pub fn without(mut self, name: &str) -> Self {
        self.0.retain(|(own, _)| own != name);
        self
    }

    /// With all that others have, too.
    #[must_use]
    pub fn and(mut self, others: Self) -> Self {
        for (name, value) in others.0 {
            self.set(&name, value);
        }
        self
    }
}

/// Makes this of the `fields` that winget or Scoop have for a program.
#[must_use]
pub fn about_from(fields: &Fields) -> About {
    // winget calls them as Windows' language does. Then all that has one line is shown as it comes.
    let is_english = fields.0.iter().any(|(name, _)| name_here(name).is_some());
    let mut about = About::default();
    for (name, value) in &fields.0 {
        let here = name_here(name);
        if if is_english {
            here.is_none()
        } else {
            value.contains('\n')
        } {
            continue;
        }
        let name = here.map_or_else(|| name.clone(), say);
        match address_in(value) {
            Some(address) => about.links.push((name, address)),
            None => about.facts.push((name, value.clone())),
        }
    }
    let text = |name| fields.get(name).unwrap_or_default().to_owned();
    About {
        description: text("Description"),
        news: text("Release Notes"),
        folder: text("Installed Location"),
        notes: text("Notes"),
        ..about
    }
}

/// The web address that `value` is, if it is one.
fn address_in(value: &str) -> Option<String> {
    let is_web = value.starts_with("http://") || value.starts_with("https://");
    let is_one = is_web && !value.contains(is_space);
    Url::parse(value).filter(|_| is_one).map(|address| address.to_string())
}

/// What `winget show` says: `Name: value`, or more lines below the name, each with two spaces before it.
#[must_use]
pub fn winget_fields(lines: &[String]) -> Fields {
    let mut fields = Fields::default();
    let mut last = String::new();
    for line in lines {
        // What is said of the installer has names of its own.
        let is_installer = last == "Installer";
        let line = line.strip_prefix("  ").filter(|_| is_installer).unwrap_or(line);
        if let Some((name, value)) = named(line) {
            fields.set(name, value.to_owned());
            if !is_installer {
                name.clone_into(&mut last);
            }
        } else if !last.is_empty() && (line.is_empty() || line.starts_with("  ")) {
            // An empty line stands between two paragraphs.
            fields.add_line(&last, line.strip_prefix("  ").unwrap_or_default());
        }
    }
    for (_, value) in &mut fields.0 {
        *value = trimmed(value).to_owned();
    }
    fields
}

/// The name and the value in `Name: value`.
fn named(line: &str) -> Option<(&str, &str)> {
    let first = line.chars().next().filter(|letter| !is_space(*letter))?;
    let rest = line.strip_prefix(first)?;
    let colon = rest.find([':', '：'])?;
    let name = line.get(..first.len_utf8() + colon)?;
    let value = rest.get(colon..)?.strip_prefix([':', '：'])?;
    Some((name, value.strip_prefix(is_space).unwrap_or(value)))
}

/// What `scoop info` says: `Name : value`, with more lines of a value below it.
#[must_use]
pub fn scoop_fields(lines: &[String]) -> Fields {
    let mut fields = Fields::default();
    let mut last = String::new();
    for line in lines {
        let named = line.split_once(" : ").filter(|_| !line.starts_with(is_space));
        if let Some((name, value)) = named {
            name.trim_end_matches(' ').clone_into(&mut last);
            fields.set(&last, trimmed(value).to_owned());
        } else if !trimmed(line).is_empty() {
            fields.add_line(&last, trimmed(line));
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    fn pairs(some: &[(String, String)]) -> Vec<(&str, &str)> {
        some.iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }

    /// The beginning, the middle and the end of what `winget show --exact --id 7zip.7zip` of winget 1.30 wrote.
    const SHOWN: &str = "\
Found 7-Zip [7zip.7zip]
Version: 26.06
Publisher: Igor Pavlov
Publisher Url: https://7-zip.org/
Publisher Support Url: https://7-zip.org/support.html
Description: A file archiver with a high compression ratio.
Homepage: https://7-zip.org/download.html
License: LGPL-2.1
License Url: https://7-zip.org/license.txt
Release Notes:
  - Improved support for split files created by \"split\" utility in Linux.
  - Some bugs and vulnerabilities were fixed.
Release Notes Url: https://github.com/ip7z/7zip/releases/tag/26.06
Documentation:
  FAQ: https://7-zip.org/faq.html
Tags:
  7zfiles
  archive
Installer:
  Installer Type: wix
  Installer Url: https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.msi
  Release Date: 2026-11-07
  Offline Distribution Supported: true";

    #[test]
    fn of_all_that_winget_says_a_person_gets_what_helps_to_choose() {
        let about = about_from(&winget_fields(&lines(SHOWN)));
        assert_eq!(about.description, "A file archiver with a high compression ratio.");
        assert_eq!(
            pairs(&about.facts),
            [
                ("Newest version", "26.06"),
                ("Publisher", "Igor Pavlov"),
                ("License", "LGPL-2.1"),
                ("Released", "2026-11-07"),
            ]
        );
        assert_eq!(
            pairs(&about.links),
            [
                ("Help", "https://7-zip.org/support.html"),
                ("Home page", "https://7-zip.org/download.html"),
                ("License", "https://7-zip.org/license.txt"),
                ("What is new", "https://github.com/ip7z/7zip/releases/tag/26.06"),
            ]
        );
        assert!(
            about.news.starts_with("- Improved support")
                && about.news.ends_with("\n- Some bugs and vulnerabilities were fixed.")
        );
    }

    #[test]
    fn a_text_keeps_its_paragraphs() {
        let about = about_from(&winget_fields(&lines(
            "Description:\n  One.\n\n  Two.\nRelease Notes:\n  - A\n\n  And more.\n\nLicense: MIT\n\nThis belongs to nothing.",
        )));
        assert_eq!(
            (about.description.as_str(), about.news.as_str()),
            ("One.\n\nTwo.", "- A\n\nAnd more.")
        );
        assert_eq!(pairs(&about.facts), [("License", "MIT")]);
    }

    #[test]
    fn where_winget_speaks_another_language_what_has_one_line_is_shown_as_it_comes() {
        let about = about_from(&winget_fields(&lines(
            "已找到 7-Zip [7zip.7zip]\n版本： 26.06\n主页： https://7-zip.org/download.html\n发行说明：\n  一\n  二",
        )));
        assert_eq!(pairs(&about.facts), [("版本", "26.06")]);
        assert_eq!(pairs(&about.links), [("主页", "https://7-zip.org/download.html")]);
        assert_eq!(about.news, "");
    }

    #[test]
    fn an_address_that_is_none_is_a_fact_and_none_ends_a_link_early() {
        let about = about_from(&winget_fields(&lines(
            "Homepage: javascript:alert(1)\nLicense Url: https://example.com/a>b\nPrivacy Url: http://a b",
        )));
        assert_eq!(
            pairs(&about.facts),
            [("Home page", "javascript:alert(1)"), ("Privacy", "http://a b")]
        );
        assert_eq!(pairs(&about.links), [("License", "https://example.com/a%3Eb")]);
    }

    #[test]
    fn what_scoop_says_is_read_with_notes_of_more_than_one_line() {
        // Written by `scoop info 7zip`, but for the notes' second half.
        let fields = scoop_fields(&lines(
            "\nName        : 7zip\nDescription : A multi-format file archiver.\nVersion     : 26.06\n\
             Website     : https://www.7-zip.org\nLicense     : BSD-2-Clause, LGPL-2.1-or-later\n\
             Notes       : To register the entry : execute this:\n              reg import \"<root>\\install-context.reg\"\n",
        ));
        let about = about_from(&fields);
        assert_eq!(about.description, "A multi-format file archiver.");
        assert_eq!(
            pairs(&about.facts),
            [
                ("Newest version", "26.06"),
                ("License", "BSD-2-Clause, LGPL-2.1-or-later")
            ]
        );
        assert_eq!(pairs(&about.links), [("Home page", "https://www.7-zip.org/")]);
        assert_eq!(
            about.notes,
            "To register the entry : execute this:\nreg import \"<root>\\install-context.reg\""
        );
        let nothing = scoop_fields(&lines("\nCould not find manifest for 'x' in local buckets."));
        assert_eq!(about_from(&nothing), About::default());
    }
}
