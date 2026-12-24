//! What a plugin's code may do beside showing something: the `may` of its manifest.
//!
//! The code reaches nothing by itself. All it does goes through Glint, which lets through what stands here and the person
//! agreed to. `glint_core::plugins` is the wall; here is what can be asked for, and which of it is new to the person.

use super::{Plugin, Problem};
use crate::custom::hidden_in;
use crate::store::clean_name;
use crate::text::shortened;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// The most entries `may` has, and the most hosts, files or programs one of them names.
pub const MOST_PERMISSIONS: usize = 20;

/// The most characters of the reason a plugin gives.
pub const LONGEST_REASON: usize = 100;

/// The most characters of a file, a host or a program in `may`.
const LONGEST_NAME: usize = 200;

/// Where a file that a plugin names can be: the folders whose place depends on the PC and on who uses it.
const PLACES: [&str; 5] = ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "PROGRAMDATA", "PROGRAMFILES"];

/// What a person agreed to when they allowed a plugin to run.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Agreed {
    /// What the plugin's files were, by their fingerprint (`glint_core::plugins`), if it starts programs. Whatever
    /// changes in them can change what it starts, and nothing holds that back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<String>,
    /// What its code may do: each [`Grant`] as it is written.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub may: BTreeSet<String>,
    /// Whether the person makes the plugin: what changes in its files is what they write then, and nobody is asked about
    /// that. It still asks for whatever else it is to do, and once before it starts programs.
    #[serde(default, rename = "inMaking", skip_serializing_if = "std::ops::Not::not")]
    pub in_making: bool,
}

impl Agreed {
    /// What is agreed to with a plugin that asks for `may` and has these `files`, if it starts programs.
    #[must_use]
    pub fn to(may: &[Permission], files: Option<String>) -> Self {
        let grants = may.iter().flat_map(|permission| &permission.grants);
        Self {
            files,
            may: grants.map(ToString::to_string).collect(),
            in_making: false,
        }
    }

    /// Whether all of `permission` was agreed to.
    #[must_use]
    pub fn has(&self, permission: &Permission) -> bool {
        let mut grants = permission.grants.iter();
        grants.all(|grant| self.may.contains(&grant.to_string()))
    }

    /// Whether these files were agreed to. A plugin that starts no programs has none to agree to, and one that the person
    /// makes can have others since they agreed to any.
    #[must_use]
    pub fn has_files(&self, files: Option<&str>) -> bool {
        files.is_none() || files == self.files.as_deref() || self.in_making && self.files.is_some()
    }

    /// Whether a plugin that needs all of `now` can go on with this, and nobody is asked again.
    #[must_use]
    pub fn covers(&self, now: &Self) -> bool {
        self.has_files(now.files.as_deref()) && now.may.is_subset(&self.may)
    }

    /// Whether `plugin` can be installed or updated with one press, and nobody is asked: it wants nothing more than this,
    /// and starts programs only if that was agreed to as well.
    #[must_use]
    pub fn is_enough_for(&self, plugin: &Plugin) -> bool {
        let wanted = Self::to(&plugin.may, None);
        wanted.may.is_subset(&self.may) && (self.files.is_some() || !plugin.starts_programs())
    }
}

/// An entry of `may`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    /// What the plugin may do. It is more than one thing where the entry names several files, hosts or programs.
    pub grants: Vec<Grant>,
    /// What it needs that for, in its own words.
    pub reason: String,
}

/// One thing that a plugin may do.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grant {
    /// Read files.
    Read(Read),
    /// Write files.
    Write(Write),
    /// Suggest what to move, rename or recycle. Glint shows it, asks and does it.
    Plan,
    /// Reach another computer.
    Reach(Reach),
    /// Start the program of this name, which isn't held back by anything here.
    Run(String),
    /// Change what Glint looks like, and keep themes.
    Looks,
    /// Have the person's own agent work on its pages.
    Agents,
}

/// Which files a plugin may read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Read {
    /// What the person chose one of its commands for, or looks at with one of its previews, and what is in those folders.
    Chosen,
    /// What lies beside that: in the same folder, or in a folder there. A drawing has its colors there, and a film its
    /// subtitles.
    Beside,
    /// What is listed in the folders that the person opens.
    Shown,
    /// What is in the folders that the person picked in the plugin's settings.
    Picked,
    /// The files at this place: `%APPDATA%/Code/storage.json`, or `%APPDATA%/JetBrains/*/recent.xml` for several.
    At(String),
}

/// Which files a plugin may write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Write {
    /// New ones beside those that were chosen. None that is there is written over.
    Beside,
    /// Those that were chosen.
    Chosen,
    /// What is in the folders that the person picked in the plugin's settings.
    Picked,
}

/// Which computers a plugin may reach.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reach {
    /// The one of this name, by HTTPS.
    Host(String),
    /// Those that the person adds in the plugin's settings.
    Added,
    /// Those in the person's own network.
    Nearby,
}

/// An entry as it is written: one of the first seven, and why.
#[derive(Deserialize)]
pub(super) struct Written {
    read: Option<Names>,
    write: Option<String>,
    plan: Option<bool>,
    reach: Option<Names>,
    run: Option<Names>,
    looks: Option<bool>,
    agents: Option<bool>,
    #[serde(default)]
    why: String,
}

/// A word that stands for some files or hosts, or the names of them.
#[derive(Deserialize)]
#[serde(untagged)]
enum Names {
    Word(String),
    List(Vec<String>),
}

impl Written {
    /// The entry it is.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub(super) fn read(self) -> Result<Permission, Problem> {
        let is_asked = |asked: Option<bool>, grant: Grant| asked.filter(|asked| *asked).map(|_| Ok(vec![grant]));
        let asked = [
            self.read.map(Names::for_read),
            self.write.map(|word| for_write(&word)),
            is_asked(self.plan, Grant::Plan),
            is_asked(self.looks, Grant::Looks),
            is_asked(self.agents, Grant::Agents),
            self.reach.map(Names::for_reach),
            self.run.map(Names::for_run),
        ];
        let mut asked = asked.into_iter().flatten();
        let (Some(grants), None) = (asked.next(), asked.next()) else {
            return Err(Problem::NotOnePermission);
        };
        let grants = grants?;
        if let Some(hidden) = hidden_in(&self.why) {
            return Err(Problem::Hidden(hidden));
        }
        let reason = clean_name(&self.why, usize::MAX);
        match reason.chars().count() {
            0 => Err(Problem::NoReason),
            1..=LONGEST_REASON => Ok(Permission { grants, reason }),
            _ => Err(Problem::LongReason),
        }
    }
}

/// The grants of an entry with a list of `names`, each as `grant` makes it.
///
/// # Errors
///
/// When there are none, too many, or one of them is no such name.
fn each(names: &[String], grant: impl Fn(&str) -> Option<Grant>) -> Result<Vec<Grant>, Problem> {
    if names.is_empty() || names.len() > MOST_PERMISSIONS {
        return Err(Problem::NotOnePermission);
    }
    let read = |name: &String| grant(name).ok_or_else(|| unknown(name));
    names.iter().map(read).collect()
}

/// `word` isn't what stands there.
fn unknown(word: &str) -> Problem {
    Problem::UnknownPermission(shortened(word, LONGEST_REASON).into_owned())
}

impl Names {
    /// What an entry's `read` asks for.
    ///
    /// # Errors
    ///
    /// When it is no word for files that can be read, or none of the places a file can be named at.
    fn for_read(self) -> Result<Vec<Grant>, Problem> {
        match self {
            Self::Word(word) => {
                let read = match &*word {
                    "chosen" => Read::Chosen,
                    "beside" => Read::Beside,
                    "shown" => Read::Shown,
                    "picked" => Read::Picked,
                    _ => return Err(unknown(&word)),
                };
                Ok(vec![Grant::Read(read)])
            }
            Self::List(places) => each(&places, |place| Some(Grant::Read(Read::At(place_of(place)?)))),
        }
    }

    /// What an entry's `reach` asks for.
    ///
    /// # Errors
    ///
    /// When it is no word for other computers, or a name that none on the internet has.
    fn for_reach(self) -> Result<Vec<Grant>, Problem> {
        match self {
            Self::Word(word) => {
                let reach = match &*word {
                    "added" => Reach::Added,
                    "nearby" => Reach::Nearby,
                    _ => return Err(unknown(&word)),
                };
                Ok(vec![Grant::Reach(reach)])
            }
            Self::List(hosts) => each(&hosts, |host| {
                is_host(host).then(|| Grant::Reach(Reach::Host(host.to_owned())))
            }),
        }
    }

    /// What an entry's `run` asks for.
    ///
    /// # Errors
    ///
    /// When it is no list of programs' names.
    fn for_run(self) -> Result<Vec<Grant>, Problem> {
        match self {
            Self::Word(word) => Err(unknown(&word)),
            Self::List(programs) => each(&programs, |program| {
                is_program(program).then(|| Grant::Run(program.to_owned()))
            }),
        }
    }
}

/// What an entry's `write` asks for.
///
/// # Errors
///
/// When it is no word for files that can be written.
fn for_write(word: &str) -> Result<Vec<Grant>, Problem> {
    let write = match word {
        "beside" => Write::Beside,
        "chosen" => Write::Chosen,
        "picked" => Write::Picked,
        _ => return Err(unknown(word)),
    };
    Ok(vec![Grant::Write(write)])
}

/// `place` with `/` between its names, when it is one a plugin can name: in one of the [`PLACES`], and below it.
fn place_of(place: &str) -> Option<String> {
    let place = place.replace('\\', "/");
    let (root, inside) = place.strip_prefix('%')?.split_once("%/")?;
    let is_name = |name: &str| {
        !name.is_empty()
            && !name.ends_with(['.', ' '])
            && !name.contains(['%', ':', '"', '<', '>', '|', '?'])
            && hidden_in(name).is_none()
    };
    let is_place = PLACES.contains(&root) && place.chars().count() <= LONGEST_NAME && inside.split('/').all(is_name);
    is_place.then_some(place)
}

/// Whether `host` is the name of a computer on the internet, as it is looked up: in lower case, and with a dot, so none of
/// the person's own network. An address in numbers is none, as nobody can tell whose it is.
fn is_host(host: &str) -> bool {
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let Some((_, last)) = host.rsplit_once('.') else {
        return false;
    };
    host.len() <= LONGEST_NAME && host.split('.').all(is_label) && !last.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `program` is a name that is looked for on the PATH, and no place.
fn is_program(program: &str) -> bool {
    (1..=64).contains(&program.len())
        && !program.starts_with(['.', '-'])
        && !program.ends_with('.')
        && program
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// As it is kept of what a person agreed to.
impl fmt::Display for Grant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(Read::Chosen) => f.write_str("read:chosen"),
            Self::Read(Read::Beside) => f.write_str("read:beside"),
            Self::Read(Read::Shown) => f.write_str("read:shown"),
            Self::Read(Read::Picked) => f.write_str("read:picked"),
            // Begins with a `%`, which none of the words does.
            Self::Read(Read::At(place)) => write!(f, "read:{place}"),
            Self::Write(Write::Beside) => f.write_str("write:beside"),
            Self::Write(Write::Chosen) => f.write_str("write:chosen"),
            Self::Write(Write::Picked) => f.write_str("write:picked"),
            Self::Plan => f.write_str("plan"),
            // Has a dot, which neither word has.
            Self::Reach(Reach::Host(host)) => write!(f, "reach:{host}"),
            Self::Reach(Reach::Added) => f.write_str("reach:added"),
            Self::Reach(Reach::Nearby) => f.write_str("reach:nearby"),
            Self::Run(program) => write!(f, "run:{program}"),
            Self::Looks => f.write_str("looks"),
            Self::Agents => f.write_str("agents"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entry that `json` is.
    ///
    /// # Errors
    ///
    /// As [`Written::read`].
    fn read(json: &str) -> Result<Permission, Problem> {
        serde_json::from_str::<Written>(json).expect(json).read()
    }

    fn grants(json: &str) -> Vec<Grant> {
        read(json)
            .unwrap_or_else(|problem| panic!("{json}: {problem:?}"))
            .grants
    }

    #[test]
    fn an_entry_says_one_thing_and_why() {
        assert_eq!(
            read(r#"{"read": "chosen", "why": " To  measure them "}"#),
            Ok(Permission {
                grants: vec![Grant::Read(Read::Chosen)],
                reason: "To measure them".into()
            })
        );
        for (entry, grant) in [
            (r#""read": "beside""#, Grant::Read(Read::Beside)),
            (r#""read": "shown""#, Grant::Read(Read::Shown)),
            (r#""read": "picked""#, Grant::Read(Read::Picked)),
            (r#""write": "beside""#, Grant::Write(Write::Beside)),
            (r#""write": "chosen""#, Grant::Write(Write::Chosen)),
            (r#""write": "picked""#, Grant::Write(Write::Picked)),
            (r#""plan": true"#, Grant::Plan),
            (r#""looks": true"#, Grant::Looks),
            (r#""agents": true"#, Grant::Agents),
            (r#""reach": "added""#, Grant::Reach(Reach::Added)),
            (r#""reach": "nearby""#, Grant::Reach(Reach::Nearby)),
        ] {
            assert_eq!(grants(&format!(r#"{{{entry}, "why": "a"}}"#)), [grant], "{entry}");
        }
        for none_or_two in [
            "",
            r#""plan": false,"#,
            r#""plan": true, "looks": true,"#,
            r#""looks": true, "agents": true,"#,
            r#""read": "chosen", "write": "chosen","#,
            r#""read": [],"#,
            r#""later": true,"#,
        ] {
            assert_eq!(
                read(&format!(r#"{{{none_or_two} "why": "a"}}"#)),
                Err(Problem::NotOnePermission),
                "{none_or_two}"
            );
        }
        let many = vec![r#""a.com""#; MOST_PERMISSIONS + 1].join(",");
        assert_eq!(
            read(&format!(r#"{{"reach": [{many}], "why": "a"}}"#)),
            Err(Problem::NotOnePermission)
        );
    }

    #[test]
    fn the_reason_is_a_short_line_that_shows_all_it_says() {
        let why = |why: &str| read(&format!(r#"{{"plan": true, "why": "{why}"}}"#));
        assert_eq!(read(r#"{"plan": true}"#), Err(Problem::NoReason));
        assert_eq!(why("  "), Err(Problem::NoReason));
        assert!(why(&"ä".repeat(LONGEST_REASON)).is_ok());
        assert_eq!(why(&"ä".repeat(LONGEST_REASON + 1)), Err(Problem::LongReason));
        assert_eq!(why("a\\u202Eb"), Err(Problem::Hidden('\u{202E}')));
        assert_eq!(why("a\\nb"), Err(Problem::Hidden('\n')));
    }

    #[test]
    fn a_file_is_named_from_a_place_that_every_pc_has() {
        assert_eq!(
            grants(r#"{"read": ["%APPDATA%/Code/a b.json", "%LOCALAPPDATA%\\JetBrains\\*\\recent.xml"], "why": "a"}"#),
            [
                Grant::Read(Read::At("%APPDATA%/Code/a b.json".into())),
                Grant::Read(Read::At("%LOCALAPPDATA%/JetBrains/*/recent.xml".into())),
            ]
        );
        for no_place in [
            "C:/a.txt",
            "%APPDATA%",
            "%APPDATA%/",
            "%APPDATA%/../a",
            "%APPDATA%/a//b",
            "%APPDATA%/a.",
            "%APPDATA%/a:b",
            "%PATH%/a",
            "%appdata%/a",
            "%APPDATA%/%TEMP%/a",
            "a/%APPDATA%/b",
            "%APPDATA%/a?",
            "chosen",
        ] {
            assert_eq!(
                read(&format!(r#"{{"read": ["{no_place}"], "why": "a"}}"#)),
                Err(Problem::UnknownPermission(no_place.into())),
                "{no_place}"
            );
        }
        assert_eq!(
            read(r#"{"read": "everything", "why": "a"}"#),
            Err(Problem::UnknownPermission("everything".into()))
        );
    }

    #[test]
    fn a_host_is_a_name_on_the_internet() {
        assert_eq!(
            grants(r#"{"reach": ["api.github.com", "a-1.example"], "why": "a"}"#),
            [
                Grant::Reach(Reach::Host("api.github.com".into())),
                Grant::Reach(Reach::Host("a-1.example".into())),
            ]
        );
        for no_host in [
            "localhost",
            "router",
            "API.github.com",
            "https://a.com",
            "a.com/x",
            "a.com:80",
            "*.a.com",
            "192.168.0.1",
            ".a.com",
            "a..com",
            "a.com.",
            "-a.com",
            "a@b.com",
            "ä.com",
            "added",
        ] {
            assert!(!is_host(no_host), "{no_host}");
        }
    }

    #[test]
    fn a_program_is_a_name_and_no_place() {
        assert_eq!(
            grants(r#"{"run": ["git", "7z.exe", "notepad++"], "why": "a"}"#),
            [
                Grant::Run("git".into()),
                Grant::Run("7z.exe".into()),
                Grant::Run("notepad++".into())
            ]
        );
        for no_program in ["", "a/b", "a\\b", "C:git", "..", "git ", "-x", "{plugin}", "git."] {
            assert!(!is_program(no_program), "{no_program}");
        }
        assert_eq!(
            read(r#"{"run": "git", "why": "a"}"#),
            Err(Problem::UnknownPermission("git".into()))
        );
    }

    /// What is kept is compared, so two things that a plugin may do must never be kept as the same text.
    #[test]
    fn whoever_agreed_to_as_much_before_is_asked_nothing_new() {
        let read = |json: &str| read(json).expect(json);
        let asked = [
            read(r#"{"read": "chosen", "why": "a"}"#),
            read(r#"{"reach": ["a.com", "b.com"], "why": "a"}"#),
        ];
        let agreed = Agreed::to(&asked, None);
        assert_eq!(
            agreed.may.iter().map(String::as_str).collect::<Vec<_>>(),
            ["reach:a.com", "reach:b.com", "read:chosen"]
        );
        assert!(asked.iter().all(|permission| agreed.has(permission)));
        assert!(agreed.covers(&Agreed::to(&asked[..1], None)));
        // Another reason for the same is no other thing.
        assert!(agreed.has(&read(r#"{"reach": ["b.com"], "why": "b"}"#)));
        for new in [
            r#"{"reach": ["a.com", "c.com"], "why": "a"}"#,
            r#"{"reach": "added", "why": "a"}"#,
            r#"{"write": "chosen", "why": "a"}"#,
        ] {
            let new = read(new);
            assert!(!agreed.has(&new) && !agreed.covers(&Agreed::to(&[new], None)));
        }
        assert!(!Agreed::default().has(&asked[0]));
    }

    #[test]
    fn whatever_changes_in_the_files_of_what_starts_programs_is_asked_about() {
        let files = |files: Option<&str>| Agreed::to(&[], files.map(str::to_owned));
        assert!(files(Some("a1")).covers(&files(Some("a1"))));
        assert!(!files(Some("a1")).covers(&files(Some("b2"))));
        // It starts some only now, or no more.
        assert!(!files(None).covers(&files(Some("a1"))));
        assert!(files(Some("a1")).covers(&files(None)));
    }

    #[test]
    fn a_plugin_that_wants_no_more_is_installed_without_a_question() {
        let plugin = |rest: &str| {
            let manifest = format!(r#"{{"name": "Desk", "main": "main.js", {rest}}}"#);
            Plugin::read("desk", &manifest).expect("a manifest")
        };
        let shows = plugin(r#""commands": [{"label": "Show", "call": "show"}]"#);
        let reads = plugin(r#""may": [{"read": "chosen", "why": "To show it"}]"#);
        let starts = plugin(r#""commands": [{"label": "Run", "run": "run.exe {paths}"}]"#);
        let nothing = Agreed::default();
        assert!(nothing.is_enough_for(&shows));
        assert!(!nothing.is_enough_for(&reads) && !nothing.is_enough_for(&starts));
        assert!(Agreed::to(&reads.may, None).is_enough_for(&reads));
        assert!(!Agreed::to(&reads.may, None).is_enough_for(&starts));
        // Its files are others with each version.
        assert!(Agreed::to(&[], Some("a1".to_owned())).is_enough_for(&starts));
    }

    #[test]
    fn who_makes_a_plugin_is_asked_only_what_more_it_is_to_do() {
        let reads = read(r#"{"read": "chosen", "why": "a"}"#).expect("a permission");
        let plans = read(r#"{"plan": true, "why": "a"}"#).expect("a permission");
        let made = |files: Option<&str>| Agreed {
            in_making: true,
            ..Agreed::to(std::slice::from_ref(&reads), files.map(str::to_owned))
        };
        let now = |may: &[Permission]| Agreed::to(may, Some("changed".to_owned()));
        let agreed = made(Some("before"));
        assert!(agreed.covers(&now(std::slice::from_ref(&reads))) && agreed.covers(&now(&[])));
        assert!(!agreed.covers(&now(&[reads.clone(), plans])));
        // Nobody has agreed yet that it starts programs.
        assert!(!made(None).covers(&now(&[])));
        assert!(made(None).covers(&Agreed::to(std::slice::from_ref(&reads), None)));
    }

    #[test]
    fn what_was_agreed_to_is_kept_as_short_as_it_is() {
        let agreed = Agreed::to(&[read(r#"{"plan": true, "why": "a"}"#).expect("a permission")], None);
        let kept = serde_json::to_string(&agreed).expect("json");
        assert_eq!(kept, r#"{"may":["plan"]}"#);
        assert_eq!(serde_json::from_str::<Agreed>(&kept).expect("kept"), agreed);
        assert_eq!(
            serde_json::from_str::<Agreed>("{}").expect("nothing"),
            Agreed::default()
        );
    }
}
