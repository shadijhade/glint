//! Making a plugin: what a new one begins with, what its folder is called, and how its icon looks. `glint_core::plugins`
//! has the files that it begins with, and writes them.

use super::market::{LONGEST_ID, is_id};
use super::{Version, line_of};
use crate::custom::LONGEST_LABEL;
use crate::english;
use serde_json::Value as Json;

/// What a new plugin begins with: one of the things that a plugin can add to Glint. It is small, and it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Begins {
    /// A command of the right-click menus, with a page.
    Command,
    /// What it shows of files of a type.
    Preview,
    /// A column of the file list.
    Column,
    /// Marks on files and folders.
    Marks,
    /// A page of its own in the sidebar.
    Place,
    /// Answers in the palette.
    Search,
}

impl Begins {
    /// All of them, in the order that people look for them.
    pub const ALL: [Self; 6] = [
        Self::Command,
        Self::Preview,
        Self::Column,
        Self::Marks,
        Self::Place,
        Self::Search,
    ];

    /// What the folder is called that has its files.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Preview => "preview",
            Self::Column => "column",
            Self::Marks => "marks",
            Self::Place => "place",
            Self::Search => "search",
        }
    }

    /// What it is, in English.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Command => english!("A command"),
            Self::Preview => english!("A preview"),
            Self::Column => english!("A column"),
            Self::Marks => english!("Marks"),
            Self::Place => english!("A page"),
            Self::Search => english!("Answers"),
        }
    }

    /// Where people come upon it, in English.
    #[must_use]
    pub const fn whereabouts(self) -> &'static str {
        match self {
            Self::Command => english!("In the right-click menu"),
            Self::Preview => english!("In the pane beside the files"),
            Self::Column => english!("In the list of files"),
            Self::Marks => english!("On files and folders"),
            Self::Place => english!("In the sidebar"),
            Self::Search => english!("In the command palette"),
        }
    }
}

/// Why a folder's name can't be that of a plugin which others are to have too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadId {
    /// It isn't 2 to 40 small letters and digits with single dashes, or Windows has it for a device.
    NoId,
    /// It would be taken for something of Glint's own.
    Reserved,
}

/// The names that would be taken for Glint's own.
const RESERVED: [&str; 7] = [
    "glint",
    "official",
    "plugin",
    "plugins",
    "windows",
    "microsoft",
    "store",
];

/// Looks whether a plugin's folder can be called `id`.
///
/// # Errors
///
/// When it can't.
pub fn check_id(id: &str) -> Result<(), BadId> {
    if !is_id(id) {
        Err(BadId::NoId)
    } else if RESERVED.contains(&id) {
        Err(BadId::Reserved)
    } else {
        Ok(())
    }
}

/// What the folder of the plugin called `name` is to be called: `word-count` for "Word Count". One that `is_taken` gets a
/// number, and a name with none of the letters that an id has leads to `my-plugin`.
#[must_use]
pub fn id_for(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut id = String::new();
    for letter in glint_win::locale::without_marks(name).chars() {
        match plain(letter) {
            Some(plain) => id.push_str(&plain),
            // "Ada's" is one word.
            None if matches!(letter, '\'' | '’') => {}
            None if id.is_empty() || id.ends_with('-') => {}
            None => id.push('-'),
        }
    }
    if check_id(cut(&id, LONGEST_ID)).is_err() {
        "my-plugin".clone_into(&mut id);
    }
    let first = cut(&id, LONGEST_ID);
    if !is_taken(first) {
        return first.to_owned();
    }
    let mut numbered = (2..).map(|number| {
        let end = format!("-{number}");
        format!("{}{end}", cut(&id, LONGEST_ID - end.len()))
    });
    numbered.find(|id| !is_taken(id)).unwrap_or_default()
}

/// The first `longest` letters of `id`, or all of it.
fn cut(id: &str, longest: usize) -> &str {
    id.get(..longest).unwrap_or(id).trim_end_matches('-')
}

/// The small letters or the digit that stand for `letter` in an id, if any do. It is one without marks above or below it.
fn plain(letter: char) -> Option<String> {
    let several = match letter {
        'ß' | 'ẞ' => "ss",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        'ø' | 'Ø' => "o",
        'ł' | 'Ł' => "l",
        'đ' | 'Đ' => "d",
        'ı' => "i",
        _ if letter.is_ascii_alphanumeric() => return Some(letter.to_ascii_lowercase().into()),
        _ => return None,
    };
    Some(several.to_owned())
}

/// What somebody typed as the name of a plugin, or as their own, as it goes into its files. `None` when there is nothing
/// in it, or something that nobody would see.
#[must_use]
pub fn name_of(typed: &str) -> Option<String> {
    line_of(typed, LONGEST_LABEL)
}

/// The [`super::MANIFEST`] that a new plugin begins with, from the one in `begins`: with the name that it gets, with who
/// makes it, and for this version of Glint and later ones.
#[must_use]
pub fn manifest(begins: &str, name: &str, author: &str) -> String {
    let glint = Version::of_glint().least();
    let filled = [
        ("name", "My Plugin", name),
        ("author", "", author),
        ("glint", "1.0", &glint),
    ];
    filled
        .into_iter()
        .fold(begins.to_owned(), |text, (key, there, wanted)| {
            let line = |value: &str| format!(r#""{key}": {}"#, Json::from(value));
            text.replacen(&line(there), &line(wanted), 1)
        })
}

/// The page about a new plugin, from the one in `begins`, with the name that it gets.
#[must_use]
pub fn page(begins: &str, name: &str) -> String {
    begins.replacen("# My Plugin", &format!("# {name}"), 1)
}

/// What the sign of an icon stands on: a color from the top down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ground {
    /// What it is called, in English.
    pub name: &'static str,
    /// Its color at the top, as `0xRRGGBB`.
    pub top: u32,
    /// Its color at the bottom.
    pub bottom: u32,
}

impl Ground {
    const fn new(name: &'static str, top: u32, bottom: u32) -> Self {
        Self { name, top, bottom }
    }

    /// All that there are.
    pub const ALL: [Self; 9] = [
        Self::new(english!("Blue"), 0x6c_c4ff, 0x1b_74dc),
        Self::new(english!("Purple"), 0xbd_a2ff, 0x6c_3fe0),
        Self::new(english!("Pink"), 0xff_93d2, 0xcf_3fe6),
        Self::new(english!("Red"), 0xff_8585, 0xd3_2b3c),
        Self::new(english!("Orange"), 0xff_9466, 0xe2_491f),
        Self::new(english!("Yellow"), 0xff_cb63, 0xe6_840f),
        Self::new(english!("Green"), 0x74_e9ad, 0x12_905a),
        Self::new(english!("Teal"), 0x56_e6cc, 0x0b_8f82),
        Self::new(english!("Gray"), 0xa9_bbd1, 0x4c_607b),
    ];
}

/// Where a plugin's manifest has its schema in the marketplace's repository.
const REPOSITORY_SCHEMA: &str = "../../sdk/plugin.schema.json";

/// Whether what is called `name` in the folder of who makes a plugin is no part of it. Glint puts most of that there. A
/// change of it doesn't change the plugin, and it doesn't go along when the plugin is sent in.
#[must_use]
pub fn is_for_maker(name: &str) -> bool {
    name.starts_with('.') || ["node_modules", "tsconfig.json", "AGENTS.md"].contains(&name)
}

/// `manifest` as it is in the marketplace's repository, where editors find its schema in another place than in the folder
/// of who makes the plugin.
#[must_use]
pub fn for_repository(manifest: &str) -> String {
    let read = serde_json::from_str::<Json>(manifest).ok();
    let there = read.as_ref().and_then(|read| read.get("$schema")?.as_str());
    there.map_or_else(
        || manifest.to_owned(),
        |there| {
            let [there, wanted] = [there, REPOSITORY_SCHEMA].map(|text| Json::from(text).to_string());
            manifest.replacen(&there, &wanted, 1)
        },
    )
}

/// An icon, as SVG: the sign called `name` in white, on a tile with this `ground`. The sign is one of Lucide's, and `sign`
/// is its file. `None` when that is none.
#[must_use]
pub fn icon(name: &str, sign: &str, ground: &Ground) -> Option<String> {
    let (_, sign) = sign.split_once("<svg")?.1.split_once('>')?;
    let (shapes, _) = sign.rsplit_once("</svg>")?;
    let shapes = shapes.lines().map(str::trim).filter(|line| !line.is_empty());
    let shapes = shapes.collect::<Vec<_>>().join("\n    ");
    let Ground { top, bottom, .. } = ground;
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <!-- The sign is "{name}" by Lucide (https://lucide.dev), under the ISC License. -->
  <defs>
    <linearGradient id="ground" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#{top:06x}"/>
      <stop offset="1" stop-color="#{bottom:06x}"/>
    </linearGradient>
    <linearGradient id="edge" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.45"/>
      <stop offset="0.6" stop-color="#ffffff" stop-opacity="0.04"/>
    </linearGradient>
  </defs>
  <rect x="8" y="8" width="240" height="240" rx="56" fill="url(#ground)"/>
  <rect x="10" y="10" width="236" height="236" rx="54" fill="none" stroke="url(#edge)" stroke-width="4"/>
  <g transform="translate(62 62) scale(5.5)" color="#ffffff" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    {shapes}
  </g>
</svg>
"##
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::Plugin;
    use serde::Deserialize;
    use std::path::PathBuf;

    /// What Glint takes for the name of a plugin's folder, and what the check of the marketplace does.
    #[derive(Deserialize)]
    struct Ids {
        fine: Vec<String>,
        refused: Vec<String>,
    }

    #[test]
    fn an_id_is_one_for_the_marketplace_too() {
        let ids: Ids = serde_json::from_str(include_str!("../../../glint-core/plugin-sdk/test/ids.json")).unwrap();
        for id in &ids.fine {
            assert_eq!(check_id(id), Ok(()), "{id}");
        }
        for id in &ids.refused {
            assert!(check_id(id).is_err(), "{id}");
        }
        assert_eq!(check_id("glint"), Err(BadId::Reserved));
        assert_eq!(check_id("con"), Err(BadId::NoId));
    }

    #[test]
    fn what_stays_with_the_maker_is_what_the_check_passes_over() {
        #[derive(Deserialize)]
        struct Home {
            stays: Vec<String>,
            goes: Vec<String>,
        }
        let home: Home = serde_json::from_str(include_str!("../../../glint-core/plugin-sdk/test/home.json")).unwrap();
        let is_home = |path: &String| is_for_maker(path.split('/').next().unwrap_or_default());
        assert!(home.stays.iter().all(is_home), "{:?}", home.stays);
        assert!(!home.goes.iter().any(is_home), "{:?}", home.goes);
    }

    #[test]
    fn a_manifest_goes_with_the_schema_of_the_repository() {
        let manifest = "{\n  \"$schema\": \"./.glint/plugin.schema.json\",\n  \"name\": \"A\"\n}\n";
        let wanted = "{\n  \"$schema\": \"../../sdk/plugin.schema.json\",\n  \"name\": \"A\"\n}\n";
        assert_eq!(for_repository(manifest), wanted);
        assert_eq!(for_repository(wanted), wanted);
        assert_eq!(for_repository(r#"{"name": "A"}"#), r#"{"name": "A"}"#);
        assert_eq!(for_repository("{"), "{");
    }

    #[test]
    fn a_folder_is_called_as_the_plugin_is() {
        let id = |name: &str| id_for(name, |_| false);
        for (name, wanted) in [
            ("Word Count", "word-count"),
            ("  Ada's   list! ", "adas-list"),
            ("PDF → Text (new)", "pdf-text-new"),
            ("3D Models", "3d-models"),
            ("Médiathèque", "mediatheque"),
            ("Größe & Łódź", "grosse-lodz"),
            ("Klasör adı", "klasor-adi"),
        ] {
            assert_eq!(id(name), wanted, "{name}");
        }
        // Nothing of these is left, or nothing that a folder can be called.
        for name in ["", "نسخ الملفات", "文件", "X", "Glint", "Plugins", "Con", "--"] {
            assert_eq!(id(name), "my-plugin", "{name}");
        }
        let long = "abcdefghi ".repeat(6);
        assert_eq!(id(&long), "abcdefghi-abcdefghi-abcdefghi-abcdefghi");
        assert_eq!(id(&"a".repeat(60)), "a".repeat(40));
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let taken = |ids: &'static [&'static str]| move |id: &str| ids.contains(&id);
        assert_eq!(id_for("Notes", taken(&["note"])), "notes");
        assert_eq!(id_for("Notes", taken(&["notes"])), "notes-2");
        assert_eq!(id_for("Notes", taken(&["notes", "notes-2"])), "notes-3");
        assert_eq!(id_for("文件", taken(&["my-plugin"])), "my-plugin-2");
        // There is room for the number.
        let long = "a".repeat(40);
        let numbered = id_for(&long, |id| id == long);
        assert_eq!(numbered, format!("{}-2", "a".repeat(38)));
        assert_eq!(check_id(&numbered), Ok(()));
    }

    #[test]
    fn what_a_plugin_begins_with_gets_the_names() {
        let begins = include_str!("../../../glint-core/plugin-sdk/begin/command/plugin.json");
        let name = r#"Ada's "best" \ list"#;
        let plugin = Plugin::read("list", &manifest(begins, name, "Ada \"A\" L.")).expect("a plugin");
        assert_eq!(plugin.name, name);
        assert_eq!(plugin.about.author.as_deref(), Some("Ada \"A\" L."));
        for begins in Begins::ALL {
            let begins = PathBuf::from("../glint-core/plugin-sdk/begin").join(begins.id());
            let begins = std::fs::read_to_string(begins.join("plugin.json")).expect("it is there");
            let filled: Json = serde_json::from_str(&manifest(&begins, "A", "B")).expect("JSON");
            let glint = Version::of_glint().least();
            assert_eq!(
                (&filled["name"], &filled["author"], &filled["glint"]),
                (&"A".into(), &"B".into(), &glint.into())
            );
        }
        let read_me = page("# My Plugin\n\nMy Plugin does it.\n", name);
        assert_eq!(read_me, format!("# {name}\n\nMy Plugin does it.\n"));
    }

    #[test]
    fn a_name_has_to_be_seen() {
        assert_eq!(name_of("  Word \t Count "), Some("Word Count".to_owned()));
        assert_eq!(name_of(" \n "), None);
        assert_eq!(name_of("a\u{202E}b"), None);
    }

    #[test]
    fn an_icon_is_a_sign_on_a_tile() {
        let sign = "<svg\n  width=\"24\"\n  stroke=\"currentColor\"\n>\n  <path d=\"M4 6h16\" />\n\n  <circle r=\"3\" />\n</svg>\n";
        let drawn = icon("tag", sign, &Ground::ALL[0]).expect("an icon");
        assert!(
            drawn.contains("\n    <path d=\"M4 6h16\" />\n    <circle r=\"3\" />\n  </g>\n</svg>\n"),
            "{drawn}"
        );
        assert!(
            drawn.contains("stop-color=\"#6cc4ff\"") && drawn.contains("stop-color=\"#1b74dc\""),
            "{drawn}"
        );
        assert!(drawn.contains("\"tag\" by Lucide"), "{drawn}");
        assert_eq!(icon("tag", "no picture", &Ground::ALL[0]), None);
    }
}
