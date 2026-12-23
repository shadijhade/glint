//! The marketplace: the plugins that people made for everybody, as its list has them.
//!
//! The repository of the plugins writes that list, `index.json`, anew with everything that is merged there, and once a day
//! how often each plugin was installed, `counts.json`. What is in them that this Glint can't read is left out: a list for
//! all versions of Glint always has something that only a later one knows. `glint_core::plugins::market` fetches them, and
//! installs from them.

use super::{Added, Category, Fault, Plugin, Version};
use crate::collate::compare_base_numeric;
use crate::file_dialog::can_name_a_file;
use crate::i18n;
use crate::store::clean_name;
use chrono::DateTime;
use serde::Deserialize;
use serde_json::Value as Json;
use std::cmp::Reverse;
use std::collections::HashMap;

/// How the list is written that is read here. One with a higher number can't be read without knowing how.
pub const FORMAT: u32 = 1;

/// The repository that the marketplace is made of: each plugin in it is a folder there.
pub const REPOSITORY: &str = "https://github.com/shadijhade/glint-plugins";

/// The most characters of a plugin's id, and the least.
pub(super) const LONGEST_ID: usize = 40;
const SHORTEST_ID: usize = 2;

/// The most pictures of a plugin that are shown.
const MOST_PICTURES: usize = 6;

/// The most characters of what is new in a release, and of the reason why one was taken back.
const LONGEST_NEWS: usize = 500;

/// The marketplace's list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Index {
    /// The plugins that this Glint can use.
    pub offers: Vec<Offer>,
    /// How many there are beside those, which need a later version of Glint.
    pub later: usize,
    /// What was taken back.
    revoked: Vec<Revoked>,
}

/// A plugin in the marketplace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Its id, which is what its folder is called and which no other plugin was ever given.
    pub id: String,
    /// Whether it is made by who makes Glint. The others are the community's.
    pub is_from_glint: bool,
    /// When it came to the marketplace, in milliseconds since 1970.
    pub since: i64,
    /// Where its code can be read.
    pub source: Option<String>,
    /// Its icon: an SVG or a PNG.
    pub icon: Option<Hosted>,
    /// What there is to say about it, in Markdown.
    pub page: Option<Hosted>,
    /// What it looks like at work.
    pub pictures: Vec<Hosted>,
    /// The newest release of it that this Glint can use.
    pub release: Release,
}

/// A version of a plugin that is out. It never changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// What its manifest says.
    pub plugin: Plugin,
    /// Which version it is.
    pub version: Version,
    /// When it came out, in milliseconds since 1970.
    pub date: i64,
    /// What is new in it.
    pub news: Option<String>,
    /// Its files, as a zip.
    pub file: Hosted,
    /// Where the same zip is for who has an earlier version already. Only who gets the other is counted.
    pub update: String,
}

/// A file of the marketplace's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hosted {
    /// Where it is: an address, or one from where the list is.
    pub at: String,
    /// How many bytes it has.
    pub size: u64,
    /// The SHA-256 of these, in lower case.
    pub sha256: String,
}

/// What the marketplace took back, so that it stops wherever it is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Revoked {
    id: String,
    /// Which versions, or all when there are none here.
    versions: Vec<Version>,
    /// Why, in a sentence.
    why: String,
}

/// How often each plugin was installed, by its id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Counts(HashMap<String, u64>);

/// Why there is no list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoIndex {
    /// It isn't one: what and where, as the parser says it.
    Json(String),
    /// It is written in a way that only a later version of Glint knows.
    Later,
}

/// What somebody looks for in the marketplace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sought {
    /// All of these words have to be said of a plugin.
    pub words: String,
    /// What it is about.
    pub category: Option<Category>,
    /// Which come first.
    pub order: Order,
}

/// Which plugins come first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    /// Those that were installed most often.
    #[default]
    Popular,
    /// Those that came last.
    New,
    /// By name.
    Name,
}

/// What a plugin of the marketplace is on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It isn't there.
    Absent,
    /// It is there, and nothing later.
    Installed,
    /// It is there, and there is a later release of it.
    Outdated,
    /// Its folder is there, and didn't come from the marketplace.
    Own,
}

/// Who a plugin on this PC is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The marketplace, in this version.
    Market(Version),
    /// The person put it there, or another program.
    Folder,
}

/// `index.json` as it is written.
#[derive(Deserialize)]
struct Written {
    #[serde(default)]
    plugins: Vec<Json>,
    #[serde(default)]
    revoked: Vec<Json>,
}

/// How a list is written. It is read by itself first, like the least version of Glint in a manifest.
#[derive(Deserialize)]
struct Format {
    format: u32,
}

#[derive(Deserialize)]
struct WrittenOffer {
    id: String,
    by: Option<String>,
    since: String,
    source: Option<String>,
    icon: Option<WrittenFile>,
    page: Option<WrittenFile>,
    #[serde(default)]
    pictures: Vec<WrittenFile>,
    releases: Vec<Json>,
}

#[derive(Deserialize)]
struct WrittenRelease {
    manifest: Json,
    date: String,
    news: Option<String>,
    file: WrittenFile,
    update: Option<String>,
}

#[derive(Deserialize)]
struct WrittenFile {
    at: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct WrittenRevoked {
    id: String,
    #[serde(default)]
    versions: Vec<String>,
    why: String,
}

/// Why a plugin of the list isn't offered.
enum NotOffered {
    /// All of its releases need a later version of Glint.
    Later,
    /// It can't be read.
    Unread,
}

impl Index {
    /// The list that `text` is.
    ///
    /// # Errors
    ///
    /// When it is none, or one for later versions of Glint.
    pub fn read(text: &str) -> Result<Self, NoIndex> {
        Self::read_by(Version::of_glint(), text)
    }

    /// [`Self::read`] by the version `glint` of Glint.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    fn read_by(glint: Version, text: &str) -> Result<Self, NoIndex> {
        let no_json = |error: serde_json::Error| NoIndex::Json(error.to_string());
        let Format { format } = serde_json::from_str(text).map_err(no_json)?;
        if format > FORMAT {
            return Err(NoIndex::Later);
        }
        let written: Written = serde_json::from_str(text).map_err(no_json)?;
        let mut index = Self {
            revoked: written.revoked.into_iter().filter_map(Revoked::read).collect(),
            ..Self::default()
        };
        for offer in written.plugins {
            match Offer::read(glint, offer) {
                Ok(offer) if index.offer(&offer.id).is_none() => index.offers.push(offer),
                Err(NotOffered::Later) => index.later += 1,
                Ok(_) | Err(NotOffered::Unread) => {}
            }
        }
        let taken_back = |offer: &Offer| index.why_revoked(&offer.id, offer.release.version).is_some();
        let offers = index
            .offers
            .iter()
            .filter(|offer| !taken_back(offer))
            .cloned()
            .collect();
        index.offers = offers;
        Ok(index)
    }

    /// The plugin with this id.
    #[must_use]
    pub fn offer(&self, id: &str) -> Option<&Offer> {
        self.offers.iter().find(|offer| offer.id == id)
    }

    /// Why this version of the plugin with this id was taken back, if it was.
    #[must_use]
    pub fn why_revoked(&self, id: &str, version: Version) -> Option<&str> {
        let is_it = |of: &&Revoked| of.id == id && (of.versions.is_empty() || of.versions.contains(&version));
        self.revoked.iter().find(is_it).map(|of| of.why.as_str())
    }

    /// The plugins that are `sought`, in its order. One that is called by what is looked for comes before one that only
    /// says it.
    #[must_use]
    pub fn find(&self, sought: &Sought, counts: &Counts) -> Vec<&Offer> {
        let words = words_in(&sought.words);
        let is_about = |offer: &&Offer| {
            let categories = &offer.release.plugin.about.categories;
            sought.category.is_none_or(|category| categories.contains(&category))
        };
        let mut found: Vec<(bool, &Offer)> = (self.offers.iter().filter(is_about))
            .filter(|offer| offer.release.plugin.says(&words))
            .map(|offer| (!offer.release.plugin.is_called(&words), offer))
            .collect();
        let by_name = |a: &Offer, b: &Offer| compare_base_numeric(a.name(), b.name()).then_with(|| a.id.cmp(&b.id));
        found.sort_by(|(a_says, a), (b_says, b)| {
            let in_order = match sought.order {
                Order::Popular => Reverse(counts.of(&a.id)).cmp(&Reverse(counts.of(&b.id))),
                Order::New => Reverse(a.since).cmp(&Reverse(b.since)),
                Order::Name => std::cmp::Ordering::Equal,
            };
            a_says.cmp(b_says).then(in_order).then_with(|| by_name(a, b))
        });
        found.into_iter().map(|(_, offer)| offer).collect()
    }
}

impl Offer {
    /// What it is called in the interface's language.
    #[must_use]
    pub fn name(&self) -> &str {
        self.release.plugin.title()
    }

    /// Where to tell who looks after the marketplace that something is wrong with it. Whoever does it by GitHub writes
    /// what, and sees all that is told.
    #[must_use]
    pub fn report_address(&self) -> String {
        let (id, version) = (&self.id, self.release.version);
        format!("{REPOSITORY}/issues/new?template=report.yml&plugin={id}&version={version}")
    }

    /// What it is on a PC where a plugin with its id is from `origin`, if one is there.
    #[must_use]
    pub fn standing(&self, origin: Option<Origin>) -> Standing {
        match origin {
            None => Standing::Absent,
            Some(Origin::Folder) => Standing::Own,
            Some(Origin::Market(version)) if version < self.release.version => Standing::Outdated,
            Some(Origin::Market(_)) => Standing::Installed,
        }
    }

    /// The plugin that `written` is, in the newest release that the version `glint` can use.
    ///
    /// # Errors
    ///
    /// When it has none.
    fn read(glint: Version, written: Json) -> Result<Self, NotOffered> {
        let written: WrittenOffer = serde_json::from_value(written).map_err(|_| NotOffered::Unread)?;
        if !is_id(&written.id) {
            return Err(NotOffered::Unread);
        }
        let mut newest: Option<Release> = None;
        let mut is_later = false;
        for release in written.releases {
            match Release::read(glint, &written.id, release) {
                Ok(release) if newest.as_ref().is_none_or(|newest| newest.version < release.version) => {
                    newest = Some(release);
                }
                Err(NotOffered::Later) => is_later = true,
                Ok(_) | Err(NotOffered::Unread) => {}
            }
        }
        let release = newest.ok_or(if is_later {
            NotOffered::Later
        } else {
            NotOffered::Unread
        })?;
        Ok(Self {
            is_from_glint: written.by.as_deref() == Some("glint"),
            since: date(&written.since).unwrap_or(release.date),
            source: written.source.filter(|source| source.starts_with("https://")),
            icon: written.icon.and_then(WrittenFile::read),
            page: written.page.and_then(WrittenFile::read),
            pictures: (written.pictures.into_iter())
                .filter_map(WrittenFile::read)
                .take(MOST_PICTURES)
                .collect(),
            id: written.id,
            release,
        })
    }
}

/// Looking for one among them.
impl Plugin {
    /// Whether each of the words in `text` is in something that is said of it: what it is called, what it is for, what it
    /// adds.
    #[must_use]
    pub fn has_words(&self, text: &str) -> bool {
        self.says(&words_in(text))
    }

    /// Whether all of `words`, which are in lower case, are in what it is called.
    fn is_called(&self, words: &[String]) -> bool {
        has_all(&[&self.name, self.title(), &self.id], words)
    }

    /// Whether all of `words`, which are in lower case, are in something that is said of it.
    fn says(&self, words: &[String]) -> bool {
        if words.is_empty() {
            return true;
        }
        let language = i18n::current();
        let about = &self.about;
        let mut said = vec![
            self.id.as_str(),
            &self.name,
            self.title(),
            about.description.as_deref().unwrap_or_default(),
            self.purpose().unwrap_or_default(),
            about.author.as_deref().unwrap_or_default(),
        ];
        for label in self.adds().filter_map(Added::label) {
            said.extend([label, self.say(label)]);
        }
        for category in &about.categories {
            said.extend([category.title(), i18n::translate(language, category.title())]);
        }
        has_all(&said, words)
    }
}

impl Release {
    /// The release that `written` is, of the plugin with this id.
    ///
    /// # Errors
    ///
    /// When it can't be read, or is for a later version than `glint`.
    fn read(glint: Version, id: &str, written: Json) -> Result<Self, NotOffered> {
        let written: WrittenRelease = serde_json::from_value(written).map_err(|_| NotOffered::Unread)?;
        let plugin = Plugin::read_by(glint, id, &written.manifest.to_string()).map_err(|fault| match fault {
            Fault::NeedsGlint(_) => NotOffered::Later,
            _ => NotOffered::Unread,
        })?;
        let file = written.file.read().ok_or(NotOffered::Unread)?;
        Ok(Self {
            version: plugin.about.version.ok_or(NotOffered::Unread)?,
            plugin,
            date: date(&written.date).ok_or(NotOffered::Unread)?,
            news: written.news.and_then(|news| line(&news)),
            update: written.update.unwrap_or_else(|| file.at.clone()),
            file,
        })
    }
}

impl WrittenFile {
    /// The file it is, when it can be told whether what comes from there is it.
    fn read(self) -> Option<Hosted> {
        let is_hash = self.sha256.len() == 64 && self.sha256.bytes().all(|b| b.is_ascii_hexdigit());
        is_hash.then(|| Hosted {
            at: self.at,
            size: self.size,
            sha256: self.sha256.to_ascii_lowercase(),
        })
    }
}

impl Revoked {
    fn read(written: Json) -> Option<Self> {
        let written: WrittenRevoked = serde_json::from_value(written).ok()?;
        let versions = written.versions.iter().map(|version| Version::read(version));
        Some(Self {
            id: written.id,
            // Nothing is taken for all versions because one couldn't be read.
            versions: versions.collect::<Option<_>>()?,
            why: line(&written.why)?,
        })
    }
}

impl Counts {
    /// The numbers that `text` has. None of them is a reason to have no list, so without any there are none.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let written: HashMap<String, Json> = serde_json::from_str(text).unwrap_or_default();
        let number = |(id, count): (String, Json)| Some((id, count.as_u64()?));
        Self(written.into_iter().filter_map(number).collect())
    }

    /// How often the plugin with this id was installed.
    #[must_use]
    pub fn of(&self, id: &str) -> u64 {
        self.0.get(id).copied().unwrap_or_default()
    }
}

/// Where to send a plugin in, for the marketplace: a form at GitHub, with a title that says which one it is. Whoever sends
/// it puts the plugin's zip there, which has all the rest, and sees what is told.
#[must_use]
pub fn send_address(id: &str, version: Version) -> String {
    format!("{REPOSITORY}/issues/new?template=submit.yml&title={id}+{version}")
}

/// Whether a plugin of the marketplace can have this id: it is the name of its folder, of its releases and a part of
/// addresses, and has to look like no other.
#[must_use]
pub fn is_id(text: &str) -> bool {
    let is_letter = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (SHORTEST_ID..=LONGEST_ID).contains(&text.len())
        && text.bytes().all(is_letter)
        && !text.starts_with('-')
        && !text.ends_with('-')
        && !text.contains("--")
        && can_name_a_file(text)
}

/// The words in `text`, in lower case.
fn words_in(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

/// Whether each of `words` is in one of `texts`.
fn has_all(texts: &[&str], words: &[String]) -> bool {
    let texts: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
    let mut words = words.iter();
    words.all(|word| texts.iter().any(|text| text.contains(word.as_str())))
}

/// `text` as a line for people, if anything of it is to be seen.
fn line(text: &str) -> Option<String> {
    Some(clean_name(text, LONGEST_NEWS)).filter(|line| !line.is_empty())
}

/// The milliseconds since 1970 of the date `text`, as RFC 3339 has it.
fn date(text: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, speaking};
    use serde_json::json;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789ABCDEF0123456789abcdef";

    /// The list with these plugins, by a Glint of version 0.30.0.
    fn index(plugins: &[Json]) -> Index {
        let text = json!({"format": 1, "plugins": plugins}).to_string();
        read(&text)
    }

    fn read(text: &str) -> Index {
        Index::read_by(glint(), text).unwrap_or_else(|error| panic!("{text}: {error:?}"))
    }

    fn glint() -> Version {
        Version::read("0.30.0").expect("a version")
    }

    fn version(text: &str) -> Version {
        Version::read(text).expect(text)
    }

    /// The plugin `id` with these releases.
    fn offer(id: &str, releases: &[Json]) -> Json {
        json!({"id": id, "since": "2026-12-01T00:00:00Z", "releases": releases})
    }

    /// A release with this manifest.
    fn release(manifest: &Json) -> Json {
        json!({
            "manifest": manifest,
            "date": "2026-12-20T10:00:00Z",
            "file": {"at": "files/a.zip", "size": 10, "sha256": HASH},
        })
    }

    /// A plugin that is called `name` and says `description`.
    fn plugin(id: &str, name: &str, description: &str) -> Json {
        let manifest = json!({"name": name, "version": "1.0.0", "description": description, "commands": []});
        offer(id, &[release(&manifest)])
    }

    fn ids(found: &[&Offer]) -> Vec<String> {
        found.iter().map(|offer| offer.id.clone()).collect()
    }

    fn sought(words: &str) -> Sought {
        Sought {
            words: words.into(),
            ..Sought::default()
        }
    }

    #[test]
    fn a_plugin_is_read_with_all_that_is_said_of_it() {
        let file = |at: &str| json!({"at": at, "size": 10, "sha256": HASH});
        let index = index(&[json!({
            "id": "data-peek",
            "by": "glint",
            "since": "2026-12-01T00:00:00Z",
            "source": "https://github.com/someone/plugins/tree/main/plugins/data-peek",
            "icon": file("icons/data-peek.svg"),
            "page": file("pages/data-peek.md"),
            "pictures": [file("1.png"), {"at": "2.png", "size": 1, "sha256": "no"}],
            "releases": [{
                "manifest": {
                    "name": "Data Peek",
                    "version": "1.2.0",
                    "description": "Looks into tables",
                    "commands": [{"label": "Peek", "run": "peek.exe {path}"}],
                },
                "date": "2026-12-20T10:00:00Z",
                "news": "Reads\nParquet",
                "file": file("https://example.com/data-peek-1.2.0.zip"),
                "update": "https://example.com/update.zip",
            }],
        })]);
        let offer = index.offer("data-peek").expect("the plugin");
        assert!(offer.is_from_glint);
        assert_eq!(offer.name(), "Data Peek");
        assert_eq!(offer.release.plugin.purpose(), Some("Looks into tables"));
        let report =
            "https://github.com/shadijhade/glint-plugins/issues/new?template=report.yml&plugin=data-peek&version=1.2.0";
        assert_eq!(offer.report_address(), report);
        assert_eq!(offer.since, 1_796_083_200_000);
        assert_eq!(
            offer.icon.as_ref().map(|icon| icon.at.as_str()),
            Some("icons/data-peek.svg")
        );
        assert_eq!(offer.pictures.len(), 1);
        let release = &offer.release;
        assert_eq!(release.version, version("1.2.0"));
        assert_eq!(release.news.as_deref(), Some("Reads Parquet"));
        assert_eq!(release.file.sha256, HASH.to_lowercase());
        assert_eq!(release.update, "https://example.com/update.zip");
        assert_eq!(release.plugin.commands.len(), 1);
    }

    #[test]
    fn the_newest_release_is_offered_that_this_glint_can_use() {
        let of = |version: &str, glint: &str| release(&json!({"version": version, "glint": glint}));
        let index = index(&[
            offer(
                "both",
                &[of("1.10.0", "0.30"), of("2.0.0", "0.31"), of("1.9.0", "0.28")],
            ),
            offer("later", &[of("1.0.0", "0.31")]),
        ]);
        assert_eq!(
            index.offer("both").map(|offer| offer.release.version),
            Some(version("1.10.0"))
        );
        assert_eq!(index.offer("later"), None);
        assert_eq!(index.later, 1);
    }

    #[test]
    fn a_plugin_that_cannot_be_read_takes_no_other_with_it() {
        let no_version = release(&json!({"name": "No version"}));
        let wrong_hash = json!({
            "manifest": {"version": "1.0.0"},
            "date": "2026-12-20T10:00:00Z",
            "file": {"at": "a.zip", "size": 1, "sha256": "0123"},
        });
        let index = index(&[
            json!("no plugin"),
            offer("no-version", &[no_version]),
            offer("wrong-hash", &[wrong_hash]),
            offer("none-out", &[]),
            plugin("../up", "Up", ""),
            plugin("good", "Good", ""),
            plugin("good", "Another with its id", ""),
        ]);
        assert_eq!(ids(&index.offers.iter().collect::<Vec<_>>()), ["good"]);
        assert_eq!(index.offers[0].name(), "Good");
        assert_eq!(index.later, 0);
    }

    #[test]
    fn a_list_for_later_versions_says_so() {
        // What else is in it isn't looked at.
        let later = json!({"format": 2, "plugins": "somewhere else"}).to_string();
        assert_eq!(Index::read(&later), Err(NoIndex::Later));
        assert!(matches!(Index::read("<html>"), Err(NoIndex::Json(_))));
        assert!(matches!(Index::read("{}"), Err(NoIndex::Json(_))));
        assert_eq!(Index::read(r#"{"format": 1}"#), Ok(Index::default()));
    }

    #[test]
    fn what_was_taken_back_is_not_offered_and_says_why() {
        let text = json!({
            "format": 1,
            "plugins": [plugin("gone", "Gone", ""), plugin("fixed", "Fixed", ""), plugin("fine", "Fine", "")],
            "revoked": [
                {"id": "gone", "why": "It sent files away."},
                {"id": "fixed", "versions": ["0.9.0"], "why": "It lost files."},
                {"id": "fine", "versions": ["not one"], "why": "It can't be read."},
                {"id": "fine"},
            ],
        });
        let index = read(&text.to_string());
        assert_eq!(ids(&index.offers.iter().collect::<Vec<_>>()), ["fixed", "fine"]);
        assert_eq!(index.why_revoked("gone", version("3.0.0")), Some("It sent files away."));
        assert_eq!(index.why_revoked("fixed", version("0.9.0")), Some("It lost files."));
        assert_eq!(index.why_revoked("fixed", version("1.0.0")), None);
        assert_eq!(index.why_revoked("fine", version("1.0.0")), None);
    }

    #[test]
    fn all_words_have_to_be_said_of_a_plugin() {
        let command = json!({
            "name": "Picture Workshop",
            "version": "1.0.0",
            "description": "Shrinks pictures",
            "author": "Shado",
            "categories": ["pictures"],
            "commands": [{"label": "Convert to WebP", "run": "a.exe"}],
        });
        let index = index(&[
            offer("workshop", &[release(&command)]),
            plugin("pdf-desk", "PDF Desk", "Turns pages into pictures"),
        ]);
        let find = |words: &str| ids(&index.find(&sought(words), &Counts::default()));
        speaking(Language::En, || {
            assert_eq!(find(""), ["pdf-desk", "workshop"]);
            // The one that is called by it comes first.
            assert_eq!(find("PICTURE"), ["workshop", "pdf-desk"]);
            assert_eq!(find("webp shado"), ["workshop"]);
            assert_eq!(find("pdf webp"), [""; 0]);
        });
    }

    #[test]
    fn a_plugin_is_found_by_what_it_says_in_the_persons_language() {
        let manifest = json!({
            "name": "Twins",
            "version": "1.0.0",
            "description": "Finds duplicates",
            "words": {"de": {"Twins": "Zwillinge", "Finds duplicates": "Findet doppelte Dateien"}},
        });
        let index = index(&[offer("twins", &[release(&manifest)])]);
        let find = |words: &str| index.find(&sought(words), &Counts::default()).len();
        speaking(Language::De, || {
            assert_eq!(index.offers[0].name(), "Zwillinge");
            assert_eq!(
                index.offers[0].release.plugin.purpose(),
                Some("Findet doppelte Dateien")
            );
            assert_eq!((find("zwilling"), find("doppelte"), find("twins")), (1, 1, 1));
        });
        speaking(Language::En, || {
            assert_eq!((find("zwilling"), find("twins")), (0, 1));
        });
    }

    #[test]
    fn the_list_has_its_order() {
        let since = |id: &str, name: &str, since: &str| {
            let mut offer = plugin(id, name, "");
            offer["since"] = since.into();
            offer
        };
        let index = index(&[
            since("a", "Desk", "2026-12-01T00:00:00Z"),
            since("ab", "Bench", "2026-12-03T00:00:00Z"),
            since("ac", "Chair", "2026-12-02T00:00:00Z"),
        ]);
        assert_eq!(index.offers.len(), 2, "an id has two characters at least");
        let index = self::index(&[
            since("aa", "Desk", "2026-12-01T00:00:00Z"),
            since("ab", "Bench", "2026-12-03T00:00:00Z"),
            since("ac", "Chair", "2026-12-02T00:00:00Z"),
        ]);
        let counts = Counts::read(r#"{"aa": 5, "ac": 70, "of-another-kind": "many", "gone": 9}"#);
        let find = |order| {
            let sought = Sought {
                order,
                ..Sought::default()
            };
            ids(&index.find(&sought, &counts))
        };
        assert_eq!(find(Order::Popular), ["ac", "aa", "ab"]);
        assert_eq!(find(Order::New), ["ab", "ac", "aa"]);
        assert_eq!(find(Order::Name), ["ab", "ac", "aa"]);
        assert_eq!(counts.of("ab"), 0);
        assert_eq!(Counts::read("no numbers"), Counts::default());
    }

    #[test]
    fn only_those_of_a_kind_are_found() {
        let of = |id: &str, kinds: &[&str]| offer(id, &[release(&json!({"version": "1.0.0", "categories": kinds}))]);
        let index = index(&[
            of("both", &["media", "pictures"]),
            of("media", &["media"]),
            of("none", &["else"]),
        ]);
        let find = |category| {
            let sought = Sought {
                category,
                ..Sought::default()
            };
            ids(&index.find(&sought, &Counts::default()))
        };
        assert_eq!(find(Some(Category::Media)), ["both", "media"]);
        assert_eq!(find(Some(Category::Pictures)), ["both"]);
        assert_eq!(find(Some(Category::Order)), [""; 0]);
        assert_eq!(find(None).len(), 3);
    }

    #[test]
    fn a_plugin_stands_by_where_the_one_here_is_from() {
        let index = index(&[plugin("desk", "Desk", "")]);
        let standing = |origin| index.offers[0].standing(origin);
        assert_eq!(standing(None), Standing::Absent);
        assert_eq!(standing(Some(Origin::Folder)), Standing::Own);
        assert_eq!(standing(Some(Origin::Market(version("0.9.9")))), Standing::Outdated);
        assert_eq!(standing(Some(Origin::Market(version("1.0.0")))), Standing::Installed);
        assert_eq!(standing(Some(Origin::Market(version("1.0.1")))), Standing::Installed);
    }

    #[test]
    fn a_plugin_is_sent_in_with_its_name_and_version() {
        let wanted = "https://github.com/shadijhade/glint-plugins/issues/new\
                      ?template=submit.yml&title=word-count+1.0.0";
        assert_eq!(send_address("word-count", version("1.0.0")), wanted);
    }

    #[test]
    fn an_id_is_a_plain_name() {
        for id in ["git", "data-peek", "s3", "3d-models"] {
            assert!(is_id(id), "{id}");
        }
        let long = "a".repeat(41);
        for no_id in [
            "",
            "a",
            "Git",
            "data peek",
            "-git",
            "git-",
            "a--b",
            "com1",
            "nul",
            "a.b",
            "..",
            "a/b",
            "a\\b",
            "ä1",
            &long,
        ] {
            assert!(!is_id(no_id), "{no_id}");
        }
    }
}
