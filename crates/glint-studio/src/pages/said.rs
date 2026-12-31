//! What the look says of itself once it is a theme: its name, who made it, a line about it, its tags, and the side that
//! it is made for. All pages that save it or give it to others have it from here.

use super::names::names_for;
use super::work::{Work, for_both, name_of};
use crate::making::fits::made_for;
use crate::making::js;
use crate::making::letters::trimmed;
use crate::making::theme::{Seen, Theme, is_same, text_of_look};
use crate::sdk::fault::Done;
use crate::sdk::run::both;
use crate::sdk::{looks, store};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashMap;

/// The key under which the name of the person is kept for their next theme.
const AUTHOR: &str = "author";

/// How many letters a name can have that gets a number behind it: Glint takes 40 in all.
const STEM: usize = 36;

/// The side that a theme is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MadeFor {
    /// The light one.
    Light,
    /// The dark one.
    Dark,
    /// It says nothing of that.
    #[default]
    Both,
}

impl MadeFor {
    /// All of them, in the order that they are chosen from.
    pub const ALL: [Self; 3] = [Self::Both, Self::Light, Self::Dark];

    /// What it is known by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Both => "both",
        }
    }

    /// The one that is known by this `name`. All else is for both.
    #[must_use]
    pub fn of(name: Option<&str>) -> Self {
        match name {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::Both,
        }
    }

    /// The side that `theme` says it is made for.
    #[must_use]
    pub fn by(theme: &Theme) -> Self {
        Self::of(theme.get("mode").and_then(Json::as_str))
    }
}

/// What there is to say of a theme beside its look.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Words {
    /// Its name.
    pub name: String,
    /// Who made it.
    pub author: String,
    /// A line about it.
    pub about: String,
    /// What it is found by.
    pub tags: Vec<String>,
    /// The side that it is made for.
    pub side: MadeFor,
}

/// What the person says of it: some of its [`Words`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Own {
    /// Its name.
    pub name: Option<String>,
    /// Who made it.
    pub author: Option<String>,
    /// A line about it.
    pub about: Option<String>,
    /// What it is found by.
    pub tags: Option<Vec<String>>,
    /// The side that it is made for.
    pub side: Option<MadeFor>,
}

/// A theme of somebody else that the look began as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// What it is called.
    pub name: String,
    /// Who made it.
    pub author: String,
}

/// The side that is shown where there is room for one only.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    /// Whether it is the dark one.
    pub is_dark: bool,
    /// The colors of it.
    pub seen: Seen,
    /// Those of the other one.
    pub other: Seen,
}

fn text_in(theme: &Theme, key: &str) -> String {
    theme.get(key).and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn tags_in(theme: &Theme) -> Vec<String> {
    let tags = theme.get("tags").and_then(Json::as_array).into_iter().flatten();
    tags.filter_map(Json::as_str).map(str::to_owned).collect()
}

/// What there is to say of `theme` as it is.
fn words_in(theme: &Theme) -> Words {
    Words {
        name: name_of(theme).to_owned(),
        author: text_in(theme, "author"),
        about: text_in(theme, "about"),
        tags: tags_in(theme),
        side: MadeFor::by(theme),
    }
}

/// All that is in the file of `theme`, as one text.
fn text_of(theme: &Theme) -> String {
    let Words {
        name,
        author,
        about,
        tags,
        ..
    } = words_in(theme);
    js::stringify(&json!([name, author, about, tags, text_of_look(theme)]))
}

/// `saved` as it is on the window of `theme`: one that says nothing of what is behind it leaves that as it is.
fn on(saved: &Theme, theme: &Theme) -> Theme {
    let mut on = saved.clone();
    if !on.contains_key("backdrop")
        && let Some(backdrop) = theme.get("backdrop")
    {
        on.insert("backdrop".into(), backdrop.clone());
    }
    on
}

fn is_called(theme: &Theme, name: &str) -> bool {
    name_of(theme).to_lowercase() == trimmed(name).to_lowercase()
}

/// `name` without the number behind it, as a copy has one.
fn before_number(name: &str) -> &str {
    let before = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
    match before.strip_suffix(' ') {
        Some(stem) if before.len() < name.len() => stem,
        _ => name,
    }
}

/// What the look says of itself.
pub struct Said {
    work: Work,
    held: RefCell<Held>,
}

#[derive(Default)]
struct Held {
    origin: Option<Origin>,
    taken: Vec<String>,
    /// What the person has said, by the name that the look came with.
    own: HashMap<String, Own>,
    /// What the looks began as that were saved, by their names.
    origins: HashMap<String, Origin>,
    /// What there is to say as long as they have said nothing.
    usual: Words,
    /// The name that was thought up for a look when it was first seen here, and that look.
    named: Option<(String, String)>,
    /// Names that nobody has seen yet, and the look that they are for.
    names: Vec<String>,
    look: Option<String>,
    saved: Vec<Theme>,
    /// What was saved last.
    kept: Option<String>,
}

impl Said {
    /// Of the look that is being made.
    #[must_use]
    pub fn new(work: Work) -> Self {
        Self {
            work,
            held: RefCell::default(),
        }
    }

    /// The theme of somebody else that the look was before it was changed.
    #[must_use]
    pub fn origin(&self) -> Option<Origin> {
        self.held.borrow().origin.clone()
    }

    /// The names of the themes that the gallery has, as far as Glint knows them.
    #[must_use]
    pub fn taken(&self) -> Vec<String> {
        self.held.borrow().taken.clone()
    }

    /// What it says.
    #[must_use]
    pub fn words(&self) -> Words {
        let held = self.held.borrow();
        let usual = held.usual.clone();
        let Some(own) = held.own.get(name_of(&self.work.theme())).cloned() else {
            return usual;
        };
        Words {
            name: own.name.unwrap_or(usual.name),
            author: own.author.unwrap_or(usual.author),
            about: own.about.unwrap_or(usual.about),
            tags: own.tags.unwrap_or(usual.tags),
            side: own.side.unwrap_or(usual.side),
        }
    }

    /// The look with all that is said of it: as it is saved, and as others get it.
    #[must_use]
    pub fn theme(&self) -> Theme {
        let words = self.words();
        let mut theme = (*self.work.theme()).clone();
        for (key, text) in [
            ("name", &words.name),
            ("author", &words.author),
            ("about", &words.about),
        ] {
            theme.insert(key.into(), Json::from(trimmed(text)));
        }
        theme.insert("tags".into(), Json::from(words.tags));
        if words.side != MadeFor::Both {
            theme.insert("mode".into(), Json::from(words.side.name()));
        }
        theme
    }

    /// The side that is shown where there is room for one only, the colors of it, and those of the other one.
    #[must_use]
    pub fn shown(&self) -> Shown {
        let is_dark = match self.words().side {
            MadeFor::Both => self.work.is_dark(),
            side => side == MadeFor::Dark,
        };
        let sides = self.work.sides();
        Shown {
            is_dark,
            seen: sides.of(is_dark).clone(),
            other: sides.of(!is_dark).clone(),
        }
    }

    /// The saved theme that has its name.
    #[must_use]
    pub fn namesake(&self) -> Option<Theme> {
        let name = self.words().name;
        let held = self.held.borrow();
        held.saved.iter().find(|theme| is_called(theme, &name)).cloned()
    }

    /// Whether it is saved just as it is.
    #[must_use]
    pub fn is_saved(&self) -> bool {
        let theme = self.theme();
        let now = text_of(&theme);
        self.namesake()
            .is_some_and(|saved| self.held.borrow().kept.as_ref() == Some(&now) || now == text_of(&on(&saved, &theme)))
    }

    /// Gets ready what there is to say of the look that there is now.
    pub async fn opens(&self) -> Done {
        let asks = both(looks::shared(), store::get(AUTHOR));
        let (saved, (shared, own)) = both(looks::saved(), asks).await;
        let (saved, shared, own) = (saved?, shared?, own?);
        let own = own.as_str().map(str::to_owned);
        {
            let mut held = self.held.borrow_mut();
            held.saved.clone_from(&saved);
            held.taken = shared.iter().map(|theme| name_of(theme).to_owned()).collect();
            held.origin = None;
        }
        let theme = self.work.theme();
        let words = words_in(&theme);
        // A look can come with the name of before it was saved, as a child of the garden does that is taken again.
        let is_it = |one: &&Theme| is_same(&for_both(&on(one, &theme)), &theme);
        let same = saved
            .iter()
            .find(|one| name_of(one) == words.name && is_it(one))
            .or_else(|| saved.iter().find(is_it));
        if let Some(same) = same {
            let mut held = self.held.borrow_mut();
            held.usual = words_in(same);
            held.origin = held.origins.get(name_of(same)).cloned();
            return Ok(());
        }
        let before = saved
            .iter()
            .find(|one| !words.name.is_empty() && is_called(one, &words.name));
        let side = before.map_or_else(
            || {
                let sides = self.work.sides();
                MadeFor::of(made_for(&theme, &sides.light, &sides.dark))
            },
            MadeFor::by,
        );
        let mine = own.clone().unwrap_or_default();
        let is_of_other = !words.author.is_empty() && Some(&words.author) != own.as_ref();
        let author = if words.author.is_empty() || is_of_other {
            mine
        } else {
            words.author.clone()
        };
        let origin = is_of_other.then(|| Origin {
            name: words.name.clone(),
            author: words.author.clone(),
        });
        let mut usual = Words {
            name: words.name.clone(),
            author,
            about: if is_of_other { String::new() } else { words.about },
            tags: words.tags,
            side,
        };
        {
            let mut held = self.held.borrow_mut();
            held.usual = usual.clone();
            held.origin.clone_from(&origin);
        }
        if origin.is_some() || words.name.is_empty() {
            usual.name = self.first_name().await?;
        }
        let mut held = self.held.borrow_mut();
        held.usual = usual;
        held.origin = origin.or_else(|| held.origins.get(&words.name).cloned());
        Ok(())
    }

    /// The person says something else of it.
    pub async fn say(&self, words: Own) -> Done {
        let author = words.author.as_deref().map(|author| trimmed(author).to_owned());
        {
            let mut held = self.held.borrow_mut();
            let own = held.own.entry(name_of(&self.work.theme()).to_owned()).or_default();
            let was = std::mem::take(own);
            *own = Own {
                name: words.name.or(was.name),
                author: words.author.or(was.author),
                about: words.about.or(was.about),
                tags: words.tags.or(was.tags),
                side: words.side.or(was.side),
            };
        }
        match author {
            Some(author) => store::set(AUTHOR, &json!(author)).await,
            None => Ok(()),
        }
    }

    /// The person calls it so.
    async fn calls(&self, name: String) -> Done {
        let words = Own {
            name: Some(name),
            ..Own::default()
        };
        self.say(words).await
    }

    /// Thinks of another name.
    pub async fn rename(&self) -> Done {
        let name = self.another().await?;
        self.calls(name).await
    }

    /// Saves it. A theme of the person's that has its name is this one then.
    pub async fn save(&self) -> Done {
        let (theme, words) = (self.theme(), self.words());
        let name = looks::save(&theme, true).await?;
        {
            let mut held = self.held.borrow_mut();
            if let Some(origin) = held.origin.clone() {
                held.origins.insert(name.clone(), origin);
            }
            // The look is that theme from now on. What is begun after it has a name of its own.
            held.own.remove(name_of(&self.work.theme()));
        }
        let of_theme = |key: &'static str| (key, theme.get(key).cloned());
        self.work.call(vec![
            ("name", Some(json!(name))),
            of_theme("author"),
            of_theme("about"),
            of_theme("tags"),
        ]);
        self.held.borrow_mut().usual = Words { name, ..words };
        let saved = looks::saved().await?;
        self.held.borrow_mut().saved = saved;
        let kept = text_of(&self.theme());
        self.held.borrow_mut().kept = Some(kept);
        Ok(())
    }

    /// Saves it beside the theme that has its name already, with a number behind its own.
    pub async fn save_beside(&self) -> Done {
        let name = self.words().name;
        let name = trimmed(&name);
        let is_there = |name: &str| self.held.borrow().saved.iter().any(|theme| is_called(theme, name));
        // The number of a copy makes way for the next one. One that the person gave, as in "Route 66", stays.
        let before = before_number(name);
        let stem: String = (if is_there(before) { before } else { name })
            .chars()
            .take(STEM)
            .collect();
        let stem = trimmed(&stem);
        let mut number = 2;
        while is_there(&format!("{stem} {number}")) {
            number += 1;
        }
        self.calls(format!("{stem} {number}")).await?;
        self.save().await
    }

    /// The name that was thought up first for the look that there is. It stays the same as long as the look does.
    async fn first_name(&self) -> Done<String> {
        let look = text_of_look(&self.work.theme());
        let known = self.held.borrow().named.clone().filter(|(known, _)| *known == look);
        if let Some((_, first)) = known {
            return Ok(first);
        }
        let first = self.another().await?;
        self.held.borrow_mut().named = Some((look, first.clone()));
        Ok(first)
    }

    /// A name for the look that there is, which no saved theme has.
    async fn another(&self) -> Done<String> {
        let look = text_of_look(&self.work.theme());
        let is_empty = {
            let held = self.held.borrow();
            held.names.is_empty() || held.look.as_ref() != Some(&look)
        };
        if is_empty {
            let names = names_for(&self.work).await?;
            let mut held = self.held.borrow_mut();
            let is_free = |name: &String| !held.saved.iter().any(|theme| is_called(theme, name));
            held.names = names.into_iter().filter(is_free).collect();
            held.look = Some(look);
        }
        let name = self.held.borrow_mut().names.pop();
        Ok(name.unwrap_or_else(|| self.words().name))
    }
}
