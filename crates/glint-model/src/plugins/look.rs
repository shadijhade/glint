//! What a plugin has to do with the look of Glint: what its code asks for (`"looks": true` in its `may`), and what of it
//! stands on a page. The look itself is a [`ThemeFile`], and what can be chosen about it is for the window to say.

use super::picture::Source;
use crate::num::nearest_f32;
use crate::store::Theme;
use crate::style::{Color, Fill, Motif, ThemeFile, make};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The most themes that are thought up at once, and how many are where that isn't said.
pub const MOST_IDEAS: usize = 24;
const IDEAS: usize = 6;

/// What the code asks for of the look. All of it is for a page, which its number says: that page's window answers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum LookAsk {
    /// The look there is: a [`Now`].
    #[serde(rename = "look.now")]
    Now {
        /// The page.
        page: u64,
    },
    /// Glint is to look like this from now on.
    #[serde(rename = "look.wear")]
    Wear {
        /// The page.
        page: u64,
        /// The look.
        theme: Box<ThemeFile>,
        /// Which of its sides is to be seen, if that is to change.
        dark: Option<bool>,
    },
    /// All colors of a side of a look, as they are seen: [`Colors`].
    #[serde(rename = "look.colors")]
    Colors {
        /// The page.
        page: u64,
        /// The look.
        theme: Box<ThemeFile>,
        /// Which side.
        dark: bool,
    },
    /// All that can be chosen: [`Choice`]s.
    #[serde(rename = "look.options")]
    Options {
        /// The page.
        page: u64,
    },
    /// The themes that the person has saved.
    #[serde(rename = "look.saved")]
    Saved {
        /// The page.
        page: u64,
    },
    /// Saves a theme. The answer is what it is called.
    #[serde(rename = "look.save")]
    Save {
        /// The page.
        page: u64,
        /// The theme.
        theme: Box<ThemeFile>,
        /// Whether it takes the place of the one that is called so.
        #[serde(default)]
        over: bool,
    },
    /// Takes away a theme that is saved.
    #[serde(rename = "look.forget")]
    Forget {
        /// The page.
        page: u64,
        /// What it is called.
        name: String,
    },
    /// The themes that others have shared, as far as Glint has them.
    #[serde(rename = "look.shared")]
    Shared {
        /// The page.
        page: u64,
    },
    /// Themes that Glint thinks up.
    #[serde(rename = "look.ideas")]
    Ideas {
        /// The page.
        page: u64,
        /// What they are to be like.
        #[serde(flatten)]
        wanted: Wanted,
    },
    /// The theme that a text is.
    #[serde(rename = "look.read")]
    Read {
        /// The page.
        page: u64,
        /// The text of its file.
        text: String,
        /// What it is called where that doesn't say.
        #[serde(default)]
        name: String,
    },
    /// The text of a theme's file.
    #[serde(rename = "look.write")]
    Write {
        /// The page.
        page: u64,
        /// The theme.
        theme: Box<ThemeFile>,
    },
    /// Writes a theme's file where the person says.
    #[serde(rename = "look.export")]
    Export {
        /// The page.
        page: u64,
        /// The theme.
        theme: Box<ThemeFile>,
    },
    /// Copies a theme, and opens the page where it is offered to everyone.
    #[serde(rename = "look.share")]
    Share {
        /// The page.
        page: u64,
        /// The theme.
        theme: Box<ThemeFile>,
    },
    /// The strongest colors of the picture behind the desktop.
    #[serde(rename = "look.wallpaper")]
    Wallpaper {
        /// The page.
        page: u64,
    },
    /// The part of the window that the person presses: a [`Pointed`], or null.
    #[serde(rename = "look.point")]
    Point {
        /// The page.
        page: u64,
    },
}

impl LookAsk {
    /// The page that it is for.
    #[must_use]
    pub const fn page(&self) -> u64 {
        match self {
            Self::Now { page }
            | Self::Wear { page, .. }
            | Self::Colors { page, .. }
            | Self::Options { page }
            | Self::Saved { page }
            | Self::Save { page, .. }
            | Self::Forget { page, .. }
            | Self::Shared { page }
            | Self::Ideas { page, .. }
            | Self::Read { page, .. }
            | Self::Write { page, .. }
            | Self::Export { page, .. }
            | Self::Share { page, .. }
            | Self::Wallpaper { page }
            | Self::Point { page } => *page,
        }
    }

    /// Whether the look, or the themes that are saved, are others after it.
    #[must_use]
    pub const fn changes(&self) -> bool {
        matches!(self, Self::Wear { .. } | Self::Save { .. } | Self::Forget { .. })
    }

    /// Whether it does something that the person sees outside of the page, so that they have to have asked for it.
    #[must_use]
    pub const fn acts(&self) -> bool {
        matches!(self, Self::Export { .. } | Self::Share { .. } | Self::Point { .. })
    }
}

/// What thought up themes are to be like.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Wanted {
    /// How many there are to be.
    #[serde(default)]
    pub count: Option<usize>,
    /// What chance begins with. The same gives the same.
    #[serde(default)]
    pub seed: Option<u64>,
    /// What the person typed.
    #[serde(default)]
    pub words: String,
    /// Colors that they are made from.
    #[serde(default)]
    pub colors: Vec<Color>,
    /// Which side they are for, if not for any.
    #[serde(default)]
    pub dark: Option<bool>,
}

impl Wanted {
    /// The themes that are thought up for it, by chance as `seed` has it where it says nothing of that.
    #[must_use]
    pub fn themes(&self, seed: u64) -> Vec<ThemeFile> {
        let seed = self.seed.unwrap_or(seed);
        let many = self.count.unwrap_or(IDEAS).clamp(1, MOST_IDEAS);
        let mut themes = if self.colors.is_empty() {
            let asked = make::Asked {
                words: &self.words,
                dark: self.dark,
                moves: true,
            };
            asked.several(seed, many, |_| true)
        } else {
            self.in_its_colors(seed, many)
        };
        make::call_apart(&mut themes, seed);
        themes
    }

    /// So `many` themes in its colors, of which the first is the one there is most of.
    fn in_its_colors(&self, seed: u64, many: usize) -> Vec<ThemeFile> {
        let share = |nth: usize| 1. / (nearest_f32(nth) + 1.);
        let all: f32 = (0..self.colors.len()).map(share).sum();
        let colors = self.colors.iter().enumerate();
        let colors: Vec<(Color, f32)> = colors.map(|(nth, &color)| (color, share(nth) / all)).collect();
        let mode = self.dark.map(|dark| if dark { Theme::Dark } else { Theme::Light });
        let theme = |seed: u64| {
            let theme = make::from_colors(&colors, seed);
            ThemeFile {
                mode: mode.or(theme.mode),
                ..theme
            }
        };
        (seed..=u64::MAX).take(many).map(theme).collect()
    }
}

/// What there is to say to a [`LookAsk`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum LookAnswer {
    /// Nothing: it is done, or there is none.
    Nothing,
    /// The look there is.
    Now(Box<Now>),
    /// The colors of one.
    Colors(Colors),
    /// What can be chosen.
    Options(Vec<Choice>),
    /// Themes.
    Themes(Vec<ThemeFile>),
    /// A theme.
    Theme(Box<ThemeFile>),
    /// A text, or a name.
    Text(String),
    /// Colors that nothing is said of.
    Shades(Vec<Color>),
    /// A part of the window.
    Pointed(Pointed),
}

/// The look there is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    /// All of it.
    pub theme: ThemeFile,
    /// Whether its dark side is seen.
    pub is_dark: bool,
}

/// The colors of a side of a look, by the names that a theme has for them.
pub type Colors = BTreeMap<&'static str, Fill>;

/// Something that can be chosen about the look, with its words in the person's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    /// What it is known by.
    pub id: String,
    /// What it is called.
    pub label: String,
    /// What there is to say of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The section it is in.
    pub section: String,
    /// What that is called.
    pub section_label: String,
    /// What can be chosen, for one of a few.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub of: Vec<String>,
}

/// A part of the window that the person pointed at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pointed {
    /// What it is called.
    pub label: String,
    /// The ids of what can be chosen about it.
    pub options: Vec<String>,
}

/// Glint's window in a look, as a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The look.
    pub theme: Arc<ThemeFile>,
    /// Which side of it, if not the one that Glint has.
    pub is_dark: Option<bool>,
    /// What is in the window.
    pub shows: Shows,
}

/// What is in the window of a [`Look`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shows {
    /// Files, one to a line.
    #[default]
    List,
    /// Files as tiles.
    Tiles,
    /// Only what there is over the files: the name in large letters.
    Cover,
}

/// Something that can be stuck on the window, as a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Sign {
    /// What it is.
    pub motif: Motif,
    /// Its color, where it has one of its own.
    pub color: Option<Color>,
    /// The theme whose drawings it can be one of, and whose colors it has.
    pub theme: Option<Arc<ThemeFile>>,
}

/// One of the two as a page has it.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub(super) struct WrittenDrawn {
    look: Option<Box<ThemeFile>>,
    dark: Option<bool>,
    #[serde(default)]
    shows: Shows,
    sign: Option<String>,
    color: Option<Color>,
}

impl WrittenDrawn {
    /// What it is a picture of, if it is of one of them.
    ///
    /// # Errors
    ///
    /// When there is no such sign.
    pub(super) fn read(self) -> Result<Option<Source>, String> {
        let theme = self.look.map(Arc::from);
        if let Some(sign) = &self.sign {
            let motif = Motif::parse(sign).ok_or_else(|| format!("`{sign}` is no sign"))?;
            return Ok(Some(Source::Sign(Sign {
                motif,
                color: self.color,
                theme,
            })));
        }
        Ok(theme.map(|theme| {
            Source::Look(Look {
                theme,
                is_dark: self.dark,
                shows: self.shows,
            })
        }))
    }
}

/// What can be chosen about the look, as Glint's settings have it, on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Options {
    /// These, one under another, by their ids.
    Rows(Vec<String>),
    /// A whole section with its title.
    Section(String),
}

#[cfg(test)]
mod tests {
    use super::super::ask::Ask;
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_asked_of_the_look_has_its_page_and_what_it_needs() {
        let theme = json!({"glint": "theme", "version": 1, "name": "Dusk", "style": {}});
        let read = |method: &str, params| match Ask::read(method, params) {
            Ok(Ask::Look(ask)) => ask,
            other => panic!("{method}: {other:?}"),
        };
        let worn = read("look.wear", json!({"page": 3, "theme": theme, "dark": true}));
        assert_eq!((worn.page(), worn.acts()), (3, false));
        let LookAsk::Wear { theme: worn, dark, .. } = worn else {
            panic!("{worn:?}")
        };
        assert_eq!((worn.name.as_str(), dark), ("Dusk", Some(true)));
        let ideas = read(
            "look.ideas",
            json!({"page": 4, "count": 6, "words": "sea", "colors": ["#1d4ed8"], "dark": null}),
        );
        let LookAsk::Ideas { page: 4, wanted } = ideas else {
            panic!("{ideas:?}")
        };
        let blue = Color::parse("#1d4ed8").expect("a color");
        assert_eq!(
            (wanted.count, wanted.seed, &*wanted.words, wanted.colors),
            (Some(6), None, "sea", vec![blue])
        );
        assert!(read("look.point", json!({"page": 1})).acts());
        for (method, params) in [
            ("look.wear", json!({"page": 1})),
            ("look.now", json!({})),
            ("look.steal", json!({"page": 1})),
        ] {
            assert!(Ask::read(method, params).is_err(), "{method}");
        }
    }

    #[test]
    fn as_many_themes_are_thought_up_as_are_wanted() {
        let wanted = |wanted| serde_json::from_value::<Wanted>(wanted).expect("it is wanted");
        let names = |themes: &[ThemeFile]| themes.iter().map(|theme| theme.name.clone()).collect::<Vec<_>>();
        let by_chance = wanted(json!({})).themes(7);
        assert_eq!(by_chance.len(), IDEAS);
        assert_eq!(names(&by_chance), names(&wanted(json!({"seed": 7})).themes(8)));
        assert_eq!(wanted(json!({"count": 400})).themes(7).len(), MOST_IDEAS);
        let dark = wanted(json!({"count": 4, "colors": ["#1d4ed8", "#f59e0b"], "dark": true})).themes(7);
        assert_eq!(dark.len(), 4);
        assert!(dark.iter().all(|theme| theme.only_mode() == Some(Theme::Dark)));
    }

    #[test]
    fn what_is_told_of_the_look_is_as_the_module_glint_has_it() {
        let option = Choice {
            id: "glow".into(),
            label: "Glow".into(),
            hint: None,
            section: "glow".into(),
            section_label: "Light".into(),
            of: vec![],
        };
        let written = json!({"id": "glow", "label": "Glow", "section": "glow", "sectionLabel": "Light"});
        let options = LookAnswer::Options(vec![option]);
        assert_eq!(serde_json::to_value(options).expect("JSON"), json!([written]));
        assert_eq!(serde_json::to_value(LookAnswer::Nothing).expect("JSON"), json!(null));
        let now = Now {
            theme: ThemeFile::default(),
            is_dark: true,
        };
        let now = serde_json::to_value(now).expect("JSON");
        assert_eq!(
            (&now["isDark"], &now["theme"]["glint"]),
            (&json!(true), &json!("theme"))
        );
    }
}
