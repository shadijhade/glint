//! Themes that are there already, to begin with: those that the person has saved, and those that others have shared. How
//! the pages of the beginning show looks to choose from is here too.

use super::alone::alone;
use super::studio::{Side, Studio};
use super::work::{How, Work, for_both, name_of};
use crate::does;
use crate::making::letters::{is_space, unmarked};
use crate::making::theme::{Theme, text_of_look};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, TilesOf, ui};
use crate::sdk::run::both;
use crate::sdk::talk::Going;
use crate::t;
use serde_json::Value as Json;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

/// A look that can be put on, as it is seen on one of its sides.
#[derive(Clone)]
pub struct Choice {
    /// The look.
    pub theme: Rc<Theme>,
    /// Whether it is seen in the dark.
    pub is_dark: bool,
    /// What it is called here, and in the history once it was put on.
    pub title: String,
    /// What else there is to say of it.
    pub detail: Option<String>,
    /// What it is like. Some have large drawings, and none ever changes.
    text: Rc<OnceCell<String>>,
}

impl Choice {
    /// This look on this side, by this name.
    #[must_use]
    pub fn new(theme: impl Into<Rc<Theme>>, is_dark: bool, title: impl Into<String>) -> Self {
        Self {
            theme: theme.into(),
            is_dark,
            title: title.into(),
            detail: None,
            text: Rc::default(),
        }
    }

    /// The same look, seen in the dark or in the light.
    #[must_use]
    pub fn on(&self, is_dark: bool) -> Self {
        Self {
            is_dark,
            ..self.clone()
        }
    }

    fn text(&self) -> &str {
        self.text.get_or_init(|| text_of(&self.theme))
    }
}

impl AsRef<Self> for Choice {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// What a look is like, whatever side it is for and is behind it.
fn text_of(theme: &Theme) -> String {
    let mut bare = for_both(theme);
    bare.shift_remove("backdrop");
    text_of_look(&bare)
}

/// Looks as small windows. The one that is on is marked, and a press puts another one on. A right click takes one part
/// of a look alone.
#[must_use]
pub fn windows<One: AsRef<Choice> + Clone + 'static>(work: &Work, id: &str, choices: Vec<One>) -> TilesOf<One> {
    let puts = does!([work] |one: One| {
        let Choice { theme, is_dark, title, .. } = one.as_ref().clone();
        work.change(title, |_| (*theme).clone(), How::on(is_dark)).await
    });
    alone(
        windows_for(work, id, choices, puts),
        work,
        |one: &One| &*one.as_ref().theme,
        || (),
    )
}

/// The same where a press does what `wear` says.
pub fn windows_for<One, F>(
    work: &Work,
    id: &str,
    choices: Vec<One>,
    wear: impl Fn(One) -> F + Clone + 'static,
) -> TilesOf<One>
where
    One: AsRef<Choice> + Clone + 'static,
    F: Future<Output = Done> + 'static,
{
    let now = work.theme();
    let (text, backdrop) = (text_of(&now), now.get("backdrop"));
    // One that says nothing of what is behind the window leaves that as it is.
    let is_on = |choice: &&Choice| {
        choice.theme.get("backdrop").is_none_or(|own| Some(own) == backdrop) && choice.text() == text
    };
    let same = || choices.iter().map(AsRef::as_ref).filter(is_on);
    let on = same()
        .find(|choice| choice.is_dark == work.is_dark())
        .or_else(|| same().next())
        .cloned();
    let is_that = |one: &One| {
        let one = one.as_ref();
        on.as_ref()
            .is_some_and(|on| Rc::ptr_eq(&on.theme, &one.theme) && on.is_dark == one.is_dark)
    };
    ui::tiles(choices)
        .id(id)
        .size("medium")
        .pick(Pick::One)
        .picked(is_that)
        .picture(|one| looks::picture(&one.as_ref().theme, one.as_ref().is_dark, Shows::default()))
        .title(|one| one.as_ref().title.clone())
        .detail(|one| one.as_ref().detail.clone().unwrap_or_default())
        .on_change(move |picked: Vec<One>| {
            let wear = wear.clone();
            async move {
                match picked.into_iter().next() {
                    Some(one) => wear(one).await,
                    None => Ok(()),
                }
            }
        })
}

/// The side that `theme` is for, if it is for one alone, or else the one that is seen.
#[must_use]
pub fn side_for(theme: &Theme, work: &Work) -> bool {
    match theme.get("mode").and_then(Json::as_str) {
        Some("dark") => true,
        Some("light") => false,
        _ => work.is_dark(),
    }
}

/// `text` as it is compared: without capitals, and without marks on its letters.
#[must_use]
pub fn folded(text: &str) -> String {
    unmarked(text).to_lowercase()
}

/// Whether each word of `text` is in what `theme` says of itself.
fn is_found(theme: &Theme, text: &str) -> bool {
    let words = ["name", "author", "about"].map(|key| theme.get(key).and_then(Json::as_str).unwrap_or_default());
    let tags = theme.get("tags").and_then(Json::as_array).into_iter().flatten();
    let said: Vec<&str> = words.into_iter().chain(tags.filter_map(Json::as_str)).collect();
    let said = folded(&said.join(" "));
    folded(text).split(is_space).all(|word| said.contains(word))
}

/// The page.
struct OfTheme {
    studio: Studio,
    own: RefCell<Vec<Choice>>,
    shared: RefCell<Vec<Choice>>,
    text: RefCell<String>,
}

/// All themes that are there, and a line to find one by a word.
#[must_use]
pub fn of_theme(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(OfTheme {
        studio: studio.clone(),
        own: RefCell::default(),
        shared: RefCell::default(),
        text: RefCell::default(),
    })
}

impl OfTheme {
    fn choice_of(&self, theme: Theme) -> Choice {
        let (is_dark, title) = (side_for(&theme, self.studio.work()), name_of(&theme).to_owned());
        let author = theme
            .get("author")
            .and_then(Json::as_str)
            .filter(|author| !author.is_empty());
        let detail = author.map(|author| t!("by {author}", author = author));
        Choice {
            detail,
            ..Choice::new(theme, is_dark, title)
        }
    }

    async fn reads(self: Rc<Self>) -> Done {
        let (own, shared) = both(looks::saved(), looks::shared()).await;
        let (own, shared) = (own?, shared?);
        let choices = |themes: Vec<Theme>| themes.into_iter().map(|theme| self.choice_of(theme)).collect();
        *self.own.borrow_mut() = choices(own);
        *self.shared.borrow_mut() = choices(shared);
        Ok(())
    }
}

impl Side for OfTheme {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(self.reads())
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, work, text) = (&self, self.studio.work(), self.text.borrow().clone());
        let (own, shared) = (self.own.borrow(), self.shared.borrow());
        let found = |all: &[Choice]| -> Vec<Choice> {
            let found = all.iter().filter(|choice| is_found(&choice.theme, &text));
            found.cloned().collect()
        };
        let (mine, theirs) = (found(&own), found(&shared));
        let has = !own.is_empty() || !shared.is_empty();
        let has_none = mine.is_empty() && theirs.is_empty();
        let list = |title: String, id: &str, choices: Vec<Choice>| -> Block {
            if choices.is_empty() {
                return Block::Nothing;
            }
            vec![ui::text(format!("### {title}")), windows(work, id, choices).into()].into()
        };
        let finds = ui::input(t!("Find a theme"), text.as_str())
            .more("placeholder", t!("A name, a color, a word…"))
            .on_text(does!([me] |typed: String| {
                *me.text.borrow_mut() = typed;
                Ok(())
            }));
        let none_saved = || ui::text(t!("You haven't saved a theme yet"));
        let no_match = || ui::text(t!("Nothing matches that"));
        let gallery = || {
            ui::text(t!(
                "Open the theme gallery once, and the themes that others have shared are here too"
            ))
        };
        vec![
            has.then_some(finds).into(),
            list(t!("Yours"), "own", mine),
            list(t!("From others"), "shared", theirs),
            (!has).then(none_saved).into(),
            (has && has_none).then(no_match).into(),
            shared.is_empty().then(gallery).into(),
        ]
    }
}
