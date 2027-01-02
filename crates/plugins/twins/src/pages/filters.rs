//! Which files the person wants to have looked at.

use crate::finding::files::Filter;
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::page::{Block, ui};
use glint_plugin::{does, format, js, say};
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// What is skipped the first time. Programs have the same file in many places, and need each of them.
const SKIPPED: &str = "Windows, Program Files, Program Files (x86), ProgramData, AppData, $Recycle.Bin, System Volume Information, node_modules, .git";

const KB: f64 = 1_024.0;
const MB: f64 = 1_024.0 * KB;

/// The least sizes to choose from. A file with nothing in it has no copies.
const LEAST: [f64; 6] = [1.0, 100.0 * KB, MB, 10.0 * MB, 100.0 * MB, 1_000.0 * MB];

/// A kind of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Any files.
    All,
    /// Pictures, with those of cameras.
    Pictures,
    /// Videos.
    Videos,
    /// Sound.
    Sound,
    /// Documents.
    Documents,
    /// Files with the types that the person types.
    Other,
}

impl Kind {
    const ALL: [Self; 6] = [
        Self::All,
        Self::Pictures,
        Self::Videos,
        Self::Sound,
        Self::Documents,
        Self::Other,
    ];

    /// What it is called where it is kept.
    const fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Pictures => "pictures",
            Self::Videos => "videos",
            Self::Sound => "sound",
            Self::Documents => "documents",
            Self::Other => "other",
        }
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    fn label(self) -> String {
        match self {
            Self::All => say!("All files"),
            Self::Pictures => say!("Pictures"),
            Self::Videos => say!("Videos"),
            Self::Sound => say!("Sound"),
            Self::Documents => say!("Documents"),
            Self::Other => say!("Other types"),
        }
    }

    /// The types of its files, with a space between them. All files have any, and the person types the others.
    const fn types(self) -> &'static str {
        match self {
            Self::All | Self::Other => "",
            Self::Pictures => {
                "jpg jpeg png gif webp bmp tif tiff heic heif avif svg psd dng cr2 cr3 nef arw orf rw2 raf"
            }
            Self::Videos => "mp4 m4v mov mkv avi wmv webm mpg mpeg 3gp mts m2ts",
            Self::Sound => "mp3 m4a flac wav ogg opus aac wma aif aiff",
            Self::Documents => "pdf doc docx xls xlsx ppt pptx odt ods odp rtf txt md csv epub",
        }
    }
}

/// What the person has set.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    /// The kind of files.
    pub kind: Kind,
    /// The types for [`Kind::Other`], as they were typed.
    pub types: String,
    /// The least bytes that a file has.
    pub least: f64,
    /// The names of folders to skip, as they were typed.
    pub skip: String,
}

/// Changes something of what is wanted.
pub type Sets = Rc<dyn Fn(&dyn Fn(&mut Wanted))>;

impl Wanted {
    /// What was `kept` of it. What is missing there is as it is the first time.
    #[must_use]
    pub fn read(kept: &Json) -> Self {
        let text = |key: &str| kept.get(key).and_then(Json::as_str);
        Self {
            kind: text("kind").and_then(Kind::of).unwrap_or(Kind::All),
            types: text("types").unwrap_or_default().to_owned(),
            least: kept.get("least").and_then(Json::as_f64).unwrap_or(1.0),
            skip: text("skip").unwrap_or(SKIPPED).to_owned(),
        }
    }

    /// The same, to keep it.
    #[must_use]
    pub fn written(&self) -> Json {
        json!({ "kind": self.kind.id(), "types": self.types, "least": js::num(self.least), "skip": self.skip })
    }

    /// Which files are looked at for it.
    #[must_use]
    pub fn filter(&self) -> Filter {
        let listed = match self.kind {
            Kind::Other => self.types.to_lowercase(),
            kind => kind.types().to_owned(),
        };
        let types = listed.split(|sign: char| is_space(sign) || ",;.*".contains(sign));
        let skip = self.skip.split(',').map(trimmed);
        let given = |text: &&str| !text.is_empty();
        Filter {
            types: types.filter(given).map(str::to_owned).collect(),
            least: self.least,
            skip: skip.filter(given).map(str::to_owned).collect(),
        }
    }

    /// The fields for the kind of files.
    #[must_use]
    pub fn kind_fields(&self, sets: &Sets) -> Vec<Block> {
        let kinds = Kind::ALL.map(|kind| (kind.id().to_owned(), kind.label()));
        let kind = ui::choice(say!("Look for"), self.kind.id(), kinds.into());
        let kind = kind.on_text(does!([sets] | id: String | {
            sets(&|wanted| wanted.kind = Kind::of(&id).unwrap_or(wanted.kind));
            Ok(())
        }));
        let mut fields = vec![kind.into()];
        if self.kind == Kind::Other {
            let types = ui::input(say!("Types"), &self.types).more("placeholder", "iso, zip, 7z");
            let types = types.on_text(does!([sets] | types: String | {
                sets(&|wanted| wanted.types.clone_from(&types));
                Ok(())
            }));
            fields.push(types.into());
        }
        fields
    }

    /// The fields for the size of files, and for where they are.
    #[must_use]
    pub fn place_fields(&self, sets: &Sets) -> Vec<Block> {
        let name = |size: f64| {
            if size > 1.0 {
                format::size(size)
            } else {
                say!("Any size")
            }
        };
        let least = ui::choices(say!("At least"), &self.least, LEAST.map(|size| (size, name(size))));
        let least = least.on_change(does!([sets] | least: f64 | {
            sets(&|wanted| wanted.least = least);
            Ok(())
        }));
        let skip = ui::input(say!("Folders to skip"), &self.skip).more("lines", 2);
        let skip = skip.on_text(does!([sets] | skip: String | {
            sets(&|wanted| wanted.skip.clone_from(&skip));
            Ok(())
        }));
        vec![least.into(), skip.into()]
    }
}
