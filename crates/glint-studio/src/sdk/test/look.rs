//! The look of Glint's window in a test: what it is now, the themes there are, and what the studio has done with them.
//! Nothing is drawn, and the colors that a theme says nothing of are those that Glint comes with.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use crate::making::theme::{Theme, plain, theme_of};
use crate::making::times::at_time;
use crate::sdk::test::Looks;
use crate::sdk::wire::Failure;
use serde_json::{Map, Value as Json, json};

const SIGNS: [(&str, &str); 9] = [
    ("folder", "#f4b429"),
    ("red", "#dc2626"),
    ("orange", "#d9730d"),
    ("yellow", "#b98900"),
    ("green", "#16a34a"),
    ("teal", "#0d9488"),
    ("blue", "#2563eb"),
    ("purple", "#7c3aed"),
    ("pink", "#db2777"),
];

/// The colors that all other grounds, lines and texts of a side follow.
const LIGHT: [(&str, &str); 6] = [
    ("window", "#f1eef4"),
    ("sheet", "#ffffff"),
    ("text", "#1f1b24"),
    ("quiet", "#6b6573"),
    ("line", "#ddd8e3"),
    ("accent", "#db2777"),
];
const DARK: [(&str, &str); 6] = [
    ("window", "#1a181d"),
    ("sheet", "#232127"),
    ("text", "#f3f1f5"),
    ("quiet", "#a39dab"),
    ("line", "#38343e"),
    ("accent", "#f472b6"),
];

/// What the colors follow that a theme can have by themselves, by their names.
const FOLLOW: [(&str, &str); 11] = [
    ("title", "window"),
    ("sidebar", "window"),
    ("head", "sheet"),
    ("toolbar", "sheet"),
    ("preview", "sheet"),
    ("panel", "sheet"),
    ("card", "sheet"),
    ("selection", "line"),
    ("glow", "accent"),
    ("patternColor", "text"),
    ("weatherColor", "text"),
];

/// The minute after midnight that it is: Glint says of a theme that goes with the day what its colors are now.
const NOW: u16 = 2 * 60;

/// What Glint looks like now, and the themes that are there.
pub struct Look {
    /// The look that the window has.
    pub theme: Theme,
    /// Whether its dark side is seen.
    pub is_dark: bool,
    /// Whether Windows is dark, if not as the window is at first. A look can go with that.
    pub is_windows_dark: Option<bool>,
    /// The themes that the person has saved.
    pub saved: Vec<Theme>,
    /// Those that people share.
    pub shared: Vec<Theme>,
    /// The colors of what is behind the window.
    pub wallpaper: Vec<&'static str>,
    /// What can be chosen about the look, as Glint says it.
    pub options: Vec<Json>,
    /// The parts of the window that the person presses, one after another: `{ label, options }`, or null.
    pub points: Vec<Json>,
    /// The themes that the studio has had written to a file.
    pub exported: Vec<Theme>,
    /// Those that it has offered to everyone.
    pub offered: Vec<Theme>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: plain(""),
            is_dark: false,
            is_windows_dark: None,
            saved: Vec::new(),
            shared: Vec::new(),
            wallpaper: Vec::new(),
            options: Vec::new(),
            points: Vec::new(),
            exported: Vec::new(),
            offered: Vec::new(),
        }
    }
}

impl Look {
    /// One of a window that has this `theme`.
    pub fn of(theme: Theme) -> Self {
        Self {
            theme,
            ..Self::default()
        }
    }

    /// Saves `theme`, over the one with its name if that is asked for. Its name.
    fn saves(&mut self, mut theme: Theme, over: bool) -> String {
        let name = theme.get("name").and_then(Json::as_str).unwrap_or_default();
        let first = if name.is_empty() { "My look" } else { name }.to_owned();
        let mut name = first.clone();
        let mut number = 2;
        while !over && self.saved.iter().any(|saved| saved["name"] == name) {
            name = format!("{first} {number}");
            number += 1;
        }
        self.saved.retain(|saved| saved["name"] != name);
        theme.insert("name".into(), json!(name));
        self.saved.push(theme);
        name
    }
}

impl Looks for Look {
    fn theme(&self) -> Theme {
        self.theme.clone()
    }

    fn is_dark(&self) -> bool {
        self.is_dark
    }

    fn wears(&mut self, theme: &Theme, is_dark: Option<bool>) {
        self.theme = theme.clone();
        self.is_dark = is_dark.unwrap_or(self.is_dark);
    }

    /// What Glint says to `look.<what>`.
    fn says(&mut self, what: &str, params: &Json) -> Result<Json, Failure> {
        let theme = || theme_of(&params["theme"]).unwrap_or_else(|| panic!("`look.{what}` without a theme"));
        let name = || params["name"].as_str().unwrap_or_default();
        Ok(match what {
            "now" => json!({ "theme": self.theme, "isDark": self.is_dark }),
            "wear" => {
                let (theme, is_windows_dark) = (theme(), *self.is_windows_dark.get_or_insert(self.is_dark));
                let side = match theme.get("mode").and_then(Json::as_str) {
                    Some("light") => Some(false),
                    Some("dark") => Some(true),
                    Some("system") => Some(is_windows_dark),
                    _ => None,
                };
                self.is_dark = params["dark"].as_bool().or(side).unwrap_or(self.is_dark);
                self.theme = theme;
                Json::Null
            }
            "colors" => {
                let is_dark = params["dark"] == true;
                Json::Object(colors_of(&at_time(&theme(), is_dark, NOW), is_dark))
            }
            "options" => json!(self.options),
            "saved" => json!(self.saved),
            "save" => json!(self.saves(theme(), params["over"] == true)),
            "forget" => {
                self.saved.retain(|saved| saved["name"] != name());
                Json::Null
            }
            "shared" => json!(self.shared),
            "ideas" => ideas_for(params),
            "read" => read(params["text"].as_str().unwrap_or_default())?,
            "write" => json!(serde_json::to_string_pretty(&theme()).expect("a theme can be written")),
            "export" => {
                self.exported.push(theme());
                Json::Null
            }
            "share" => {
                self.offered.push(theme());
                Json::Null
            }
            "wallpaper" => json!(self.wallpaper),
            "point" => {
                assert!(!self.points.is_empty(), "the studio asks for a part of the window");
                self.points.remove(0)
            }
            _ => panic!("there is no `look.{what}`"),
        })
    }
}

/// All colors of one side of `theme`.
fn colors_of(theme: &Theme, is_dark: bool) -> Map<String, Json> {
    let side = if is_dark { "dark" } else { "light" };
    let own = theme.get("style").and_then(|style| style.get(side)?.as_object());
    let mut all: Map<String, Json> = if is_dark { DARK } else { LIGHT }
        .into_iter()
        .chain(SIGNS)
        .map(|(name, color)| (name.to_owned(), json!(color)))
        .collect();
    all.extend(
        own.into_iter()
            .flatten()
            .map(|(name, color)| (name.clone(), color.clone())),
    );
    for (name, other) in FOLLOW {
        if !all.contains_key(name) {
            let color = all[other].clone();
            all.insert(name.into(), color);
        }
    }
    all
}

/// Themes that Glint thinks up: each has an accent of its own, and nothing else.
fn ideas_for(params: &Json) -> Json {
    let seed = params["seed"].as_u64().unwrap_or(1);
    let is_dark = params["dark"].as_bool().unwrap_or(seed % 2 == 0);
    let side = if is_dark { "dark" } else { "light" };
    let ideas = (0..params["count"].as_u64().unwrap_or(6).min(24)).map(|at| {
        let accent = format!("#{:06x}", ((seed + at) * 0x35_a7c1) % 0xff_ffff);
        json!({
            "glint": "theme", "version": 1, "name": format!("Idea {}", seed + at), "mode": side,
            "style": { side: { "accent": accent } },
        })
    });
    ideas.collect()
}

/// The theme that `text` is.
fn read(text: &str) -> Result<Json, Failure> {
    let refused = |why: &str| Failure::Said(why.into());
    let read: Json = serde_json::from_str(text).map_err(|_| refused("That is no JSON"))?;
    if read["glint"] != "theme" {
        return Err(refused("That is no theme"));
    }
    if read["name"].as_str().is_none_or(str::is_empty) {
        return Err(refused("The theme has no name"));
    }
    Ok(read)
}
