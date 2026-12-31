//! What an agent wants to have otherwise about a theme, taken apart: what can be done, and what Glint would refuse, with
//! the nearest that it takes.

use super::drawing::checked;
use super::names::{Use, is_name, named_by};
use super::stickers::sticker_in;
use super::values::{COLORS, Reading, all_beside, beside, nearest, of_sides, read, read_fill};
use super::wholes::{Whole, otherwise, read_whole};
use crate::making::along::color_of_whole;
use crate::making::check::text_of;
use crate::making::js;
use crate::making::options::{Setting, Usual, option, options, place_of, wholes};
use crate::making::record::Record;
use crate::making::theme::{
    Theme, drawings_of, most_stickers, side_key, side_of, style_of, with_colors, with_side, with_style,
};
use crate::making::wholes::{self, Takes};
use serde_json::{Map, Value as Json};

/// Gives a theme with one thing otherwise.
type Make = Box<dyn Fn(&Theme) -> Theme>;

/// What becomes of what an agent wants.
#[derive(Default)]
pub struct Taken {
    makes: Vec<Make>,
    /// What can be done, by the names of the options: "dark.window".
    pub done: Vec<String>,
    /// What can't be done, and why.
    pub refused: Vec<String>,
    /// What is a little otherwise than it was said.
    pub notes: Vec<String>,
}

impl Taken {
    /// A theme with all that can be done of it.
    #[must_use]
    pub fn on(&self, theme: &Theme) -> Theme {
        self.makes.iter().fold(theme.clone(), |theme, make| make(&theme))
    }
}

/// What the name of a drawing can be.
pub const NAMED: &str =
    "a drawing's name has small letters, digits and -, begins with a letter, and is 40 long at the most";

/// What to say of a drawing with which nothing is wrong here, and which Glint can't draw all the same.
pub const UNDRAWN: &str = "Glint can't draw it, or there is nothing in it that one could see. Make it of plain shapes, and of fewer. What is to be there on one side alone has \"-light\" or \"-dark\" behind its name, and null for the name without that";

/// What isn't changed here, and who does it.
fn elsewhere(key: &str) -> Option<&'static str> {
    match key {
        "name" => Some("give the theme its name with `finish`"),
        "about" => Some("say that with `finish`"),
        "tags" => Some("say them with `finish`"),
        "author" => Some("only the person says who made it"),
        "mode" => Some("the person decides that when they save it. For what they see now there is `show`"),
        _ => None,
    }
}

/// `theme` with a drawing, or without it.
#[must_use]
pub fn with_drawing(theme: &Theme, name: &str, svg: Option<&str>) -> Theme {
    let mut drawings = drawings_of(theme).clone();
    drawings.shift_remove(name);
    if let Some(svg) = svg {
        drawings.insert(name.to_owned(), svg.into());
    }
    let drawings = (!drawings.is_empty()).then_some(Json::Object(drawings));
    with_style(theme, [("drawings", drawings)])
}

/// What stands in what a theme says as one of the names that are more than one choice: "blur" in "material".
fn whole_with(key: &str) -> Option<&'static str> {
    let has = |whole: &str| match wholes::what(whole) {
        Some(Takes::Object(object)) => object.at(key).is_some(),
        _ => false,
    };
    wholes().iter().map(|(whole, ..)| *whole).find(|whole| has(whole))
}

/// Whether `key` is said for the light or the dark and never for both, as a color is.
fn is_of_a_side(key: &str) -> bool {
    COLORS.contains(&key) || (option(key).is_none() && wholes::color(key).is_some())
}

/// What to say of an option that there isn't, or not there.
fn unknown(key: &str, side: Option<&str>) -> String {
    let is_option = place_of(key).is_some() || beside(key).is_some();
    let what = match side {
        None if is_of_a_side(key) => {
            return format!(
                "{key}: a color belongs to a side, {{ \"light\": {{ \"{key}\": … }}, \"dark\": {{ \"{key}\": … }} }}"
            );
        }
        Some(side) if is_option => {
            return format!(
                "{side}.{key}: that is the same on both sides, so it stands beside \"{side}\" and not in it"
            );
        }
        None => "option",
        Some(_) => "color",
    };
    let sided = wholes().iter().filter(|(.., has_sides)| *has_sides || side.is_none());
    let sided = sided.map(|(key, ..)| *key);
    let all: Vec<&str> = if side.is_some() {
        COLORS.iter().copied().chain(of_sides()).chain(sided).collect()
    } else {
        let options = options().iter().map(|(key, _)| *key);
        let beside = all_beside().iter().map(|(key, _)| *key);
        let all = options.chain(beside).chain(["stickers", "drawings"]);
        all.chain(sided.filter(|key| !is_of_a_side(key))).collect()
    };
    let instead = if named_by(key).used != Use::Sticker {
        ". Make that with `draw`".to_owned()
    } else if let Some(whole) = whole_with(key) {
        format!(". It is a part of `{whole}`: {{ \"{whole}\": {{ \"{key}\": … }} }}")
    } else {
        nearest(key, &all).map_or_else(String::new, |near| format!(". The nearest is \"{near}\""))
    };
    let side = side.map(|side| format!("{side}.")).unwrap_or_default();
    format!("{side}{key}: Glint has no such {what}{instead}")
}

/// What is said under `key`. In a theme's file most of it is under `style`, and nobody has to think of that here.
fn said_in<'changes>(changes: &'changes Map<String, Json>, key: &str) -> Option<&'changes Json> {
    let styled = changes.get("style").and_then(|style| style.get(key));
    styled.filter(|said| !said.is_null()).or_else(|| changes.get(key))
}

/// The new drawings in `changes`, as far as there is nothing wrong with them, to be read by Glint before they are taken.
#[must_use]
pub fn drawings_in(changes: &Map<String, Json>) -> Record<String> {
    let Some(all) = said_in(changes, "drawings").and_then(Json::as_object) else {
        return Record::new();
    };
    let read = all
        .iter()
        .map(|(name, given)| (name.as_str(), checked(&text_of(given))));
    read.filter(|(name, one)| is_name(name) && one.wrong.is_empty())
        .map(|(name, one)| (name, one.svg))
        .collect()
}

/// Whether a value of an option is how Glint comes, which no theme has to say.
fn is_usual(setting: &Setting, value: &Json) -> bool {
    match setting.usual {
        Usual::Text(text) => value.as_str() == Some(text),
        Usual::Level(level) => js::same(value, &js::num(level)),
        Usual::Flag(flag) => value.as_bool() == Some(flag),
    }
}

/// Goes through what an agent wants.
struct Taking<'theme> {
    taken: Taken,
    theme: &'theme Theme,
    /// The names of the drawings that there are then. Stickers and signs can have those.
    drawings: Vec<String>,
    /// The new drawings as Glint has them once it has read them.
    read: &'theme Record<String>,
}

impl Taking<'_> {
    fn does(&mut self, what: String, make: impl Fn(&Theme) -> Theme + 'static) {
        self.taken.done.push(what);
        self.taken.makes.push(Box::new(make));
    }

    fn refuse(&mut self, why: String) {
        self.taken.refused.push(why);
    }

    /// Whether `reads` is something. Then `put` makes it of a theme.
    fn says(&mut self, at: String, reads: Reading, put: impl Fn(&Theme, Json) -> Theme + 'static) {
        match reads {
            Ok(one) => {
                self.taken.notes.extend(one.note.map(|note| format!("{at}: {note}")));
                self.does(at, move |theme| put(theme, one.value.clone()));
            }
            Err(why) => self.refuse(format!("{at}: {why}")),
        }
    }

    fn take(&mut self, key: &str, value: &Json) {
        if let Some(who) = elsewhere(key) {
            return self.refuse(format!("{key}: {who}"));
        }
        match key {
            "light" | "dark" => return self.take_side(key == "dark", value),
            "stickers" => return self.take_stickers(value),
            _ => {}
        }
        let own = key.to_owned();
        if beside(key).is_some() {
            if value.is_null() {
                return self.does(own.clone(), move |theme| {
                    let mut theme = theme.clone();
                    theme.shift_remove(&own);
                    theme
                });
            }
            let reads = read(key, value, &self.names());
            return self.says(own.clone(), reads, move |theme, value| {
                let mut theme = theme.clone();
                theme.insert(own.clone(), value);
                theme
            });
        }
        // The head and the sidebar have a color, and are an option too.
        let is_painted = COLORS.contains(&key) && text_of(value).starts_with('#');
        match option(key).filter(|_| !is_painted) {
            Some(_) if value.is_null() => {
                self.does(own.clone(), move |theme| with_style(theme, [(own.as_str(), None)]));
            }
            Some(setting) => {
                let reads = read(key, value, &self.names());
                self.says(own.clone(), reads, move |theme, value| {
                    // A theme says only what isn't as Glint comes.
                    let said = (!is_usual(setting, &value)).then_some(value);
                    with_style(theme, [(own.as_str(), said)])
                });
            }
            None => match wholes::what(key).filter(|_| place_of(key).is_some() && !is_of_a_side(key)) {
                Some(takes) => self.take_whole(own, key, takes, value, None),
                None => self.refuse(unknown(key, None)),
            },
        }
    }

    /// Takes what is more than one choice, for both sides or for the one that is dark or light.
    fn take_whole(&mut self, at: String, key: &str, takes: &'static Takes, value: &Json, side: Option<bool>) {
        let own = key.to_owned();
        let put = move |theme: &Theme, said: Option<&Json>| {
            let was = side.map_or_else(|| style_of(theme), |is_dark| side_of(theme, is_dark));
            let made = said.and_then(|said| otherwise(was.get(&own), takes, said));
            let made = [(own.as_str(), made)];
            match side {
                Some(is_dark) => with_side(theme, is_dark, made),
                None => with_style(theme, made),
            }
        };
        if value.is_null() {
            return self.does(at, move |theme| put(theme, None));
        }
        let Whole { value, notes, refused } = read_whole(&at, key, takes, value, &self.names());
        self.taken.notes.extend(notes);
        self.taken.refused.extend(refused);
        if let Some(value) = value {
            self.does(at, move |theme| put(theme, Some(&value)));
        }
    }

    /// What a sticker or a sign can call the drawings: one for the dark alone also by its name without the side.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for name in self
            .drawings
            .iter()
            .flat_map(|name| [name.clone(), named_by(name).base])
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    fn take_side(&mut self, is_dark: bool, value: &Json) {
        let side = side_key(is_dark);
        if value.is_null() {
            let keys: Vec<String> = side_of(self.theme, is_dark).keys().cloned().collect();
            return self.does(side.into(), move |theme| {
                with_side(theme, is_dark, keys.iter().map(|key| (key.as_str(), None)))
            });
        }
        let Some(colors) = value.as_object() else {
            return self.refuse(format!(
                "{side}: write {{ \"window\": \"#1b2430\", \"accent\": \"#f6a878\" }}"
            ));
        };
        // A file says a blend twice, and what is said of it by its own name is more than the color beside it.
        let is_blend = |key: &str| color_of_whole(key).is_some();
        let (blends, plain): (Vec<_>, Vec<_>) = colors.iter().partition(|(key, _)| is_blend(key));
        for (key, value) in plain.into_iter().chain(blends) {
            self.take_of_side(is_dark, key, value);
        }
    }

    /// Takes what is said as `key` for the light or the dark alone.
    fn take_of_side(&mut self, is_dark: bool, key: &str, value: &Json) {
        let side = side_key(is_dark);
        let at = format!("{side}.{key}");
        let color = color_of_whole(key).unwrap_or(key);
        if COLORS.contains(&color) {
            let own = color.to_owned();
            if value.is_null() {
                return self.does(at, move |theme| with_colors(theme, is_dark, [(own.as_str(), None)]));
            }
            return self.says(at, read_fill(color, value), move |theme, value| {
                with_colors(theme, is_dark, [(own.as_str(), Some(text_of(&value)))])
            });
        }
        if of_sides().contains(&key) {
            let own = key.to_owned();
            if value.is_null() {
                return self.does(at, move |theme| with_side(theme, is_dark, [(own.as_str(), None)]));
            }
            let reads = read(key, value, &self.names());
            return self.says(at, reads, move |theme, value| {
                with_side(theme, is_dark, [(own.as_str(), Some(value))])
            });
        }
        let has_sides = place_of(key).is_some_and(|(_, has_sides)| has_sides);
        let takes = wholes::color(key).or_else(|| wholes::what(key).filter(|_| has_sides));
        match takes {
            Some(takes) => self.take_whole(at, key, takes, value, Some(is_dark)),
            None => self.refuse(unknown(key, Some(side))),
        }
    }

    fn take_stickers(&mut self, value: &Json) {
        if value.is_null() {
            return self.does("stickers".into(), |theme| with_style(theme, [("stickers", None)]));
        }
        let Some(given) = value.as_array() else {
            return self.refuse(r#"stickers: write a list, [{ "draw": "own:moon", "at": "top-end" }]"#.into());
        };
        let (names, none) = (self.names(), Map::new());
        let (mut stickers, mut wrong) = (Vec::new(), Vec::new());
        for (at, one) in given.iter().enumerate() {
            let (sticker, refused) = sticker_in(one.as_object().unwrap_or(&none), &names);
            wrong.extend(refused.into_iter().map(|why| format!("stickers[{at}].{why}")));
            stickers.extend(sticker.map(Json::Object));
        }
        // The list takes the place of all that there are, so one of which something is missing isn't taken at all.
        if !wrong.is_empty() {
            return self.taken.refused.extend(wrong);
        }
        let most = most_stickers();
        if stickers.len() > most {
            self.taken
                .notes
                .push(format!("stickers: there can be {most}, and the rest is gone"));
            stickers.truncate(most);
        }
        let stickers = (!stickers.is_empty()).then_some(Json::Array(stickers));
        self.does("stickers".into(), move |theme| {
            with_style(theme, [("stickers", stickers.clone())])
        });
    }

    fn take_drawings(&mut self, value: &Json) {
        if value.is_null() {
            self.drawings.clear();
            return self.does("drawings".into(), |theme| with_style(theme, [("drawings", None)]));
        }
        let Some(all) = value.as_object() else {
            return self.refuse(r#"drawings: write { "moon": "<svg …>" }, or null for one that is to go"#.into());
        };
        for (name, given) in all {
            let why = self.wrong_in(name, given);
            if !why.is_empty() {
                let why = why.into_iter().map(|why| format!("drawings.{name}: {why}"));
                self.taken.refused.extend(why);
                continue;
            }
            let svg = self.read.get(name).filter(|_| !given.is_null()).cloned();
            self.drawings.retain(|one| one != name || svg.is_some());
            if svg.is_some() && !self.drawings.contains(name) {
                self.drawings.push(name.clone());
            }
            let own = name.clone();
            self.does(format!("drawings.{name}"), move |theme| {
                with_drawing(theme, &own, svg.as_deref())
            });
        }
    }

    /// What is wrong with a drawing, which can be nothing for one that is to go.
    fn wrong_in(&self, name: &str, given: &Json) -> Vec<String> {
        if !is_name(name) {
            return vec![NAMED.into()];
        }
        if given.is_null() {
            return Vec::new();
        }
        let wrong = checked(&text_of(given)).wrong;
        if wrong.is_empty() && self.read.get(name).is_none_or(String::is_empty) {
            return vec![UNDRAWN.into()];
        }
        wrong
    }
}

/// Takes `changes` apart, which are for `theme`, with their drawings as Glint has `read` them.
#[must_use]
pub fn taken(changes: &Map<String, Json>, theme: &Theme, read: &Record<String>) -> Taken {
    let mut taking = Taking {
        taken: Taken::default(),
        theme,
        drawings: drawings_of(theme).keys().cloned().collect(),
        read,
    };
    // A theme's file has most of it under `style`. Nobody has to think of that here.
    let mut all = changes.clone();
    if let Some(Json::Object(style)) = all.shift_remove("style") {
        all.extend(style);
    }
    // What names a drawing comes after it.
    if let Some(drawings) = all.shift_remove("drawings") {
        taking.take_drawings(&drawings);
    }
    for (key, value) in &all {
        if key != "glint" && key != "version" {
            taking.take(key, value);
        }
    }
    taking.taken
}

#[cfg(test)]
mod tests;
