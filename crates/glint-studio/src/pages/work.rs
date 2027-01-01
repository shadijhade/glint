//! The look that is being made. All pages change it through this, so each change is seen at once, stands in the history
//! and can be taken back, whoever made it.

use super::parts::name_of_part;
use super::shelf::{Shelf, Told};
use crate::making::agent::desk::{Hands, Make};
use crate::making::along::{code_in, whole_key};
use crate::making::color::{colors_of, middle, mixed};
use crate::making::history::{
    self, Change, History, Moment, Otherwise, added, anew, begun, first_in, here_in, keeping, went_to, with_here,
};
pub use crate::making::theme::Sides;
use crate::making::theme::{
    PAPERS, Seen, Theme, differs, drawings_of, is_same, most_drawings, palette_of, side_of, style_of, with_style,
};
use crate::sdk::fault::{Done, Fault};
use crate::sdk::looks;
use crate::sdk::run::{self, Turns, both};
use crate::sdk::talk::Going;
use crate::t;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// What there is to say of a theme beside its look.
const WORDS: [&str; 4] = ["name", "author", "about", "tags"];

/// What there is to say about a change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct How {
    /// The side that is seen then. It is the one that is seen now unless this says something else, or the theme does.
    pub is_dark: Option<bool>,
    /// What kind of change it is, for one that goes on, as with a slider: those that follow soon are one with it.
    pub joins: Option<String>,
}

impl How {
    /// A change after which this side is seen.
    #[must_use]
    pub fn on(is_dark: bool) -> Self {
        Self {
            is_dark: Some(is_dark),
            joins: None,
        }
    }

    /// A change of a kind that goes on.
    #[must_use]
    pub fn joins(kind: impl Into<String>) -> Self {
        Self {
            is_dark: None,
            joins: Some(kind.into()),
        }
    }
}

/// All colors of one side of `theme`, with those that Glint works out. A paper that goes from one color to another is
/// told by the one in the middle, and by all of them as "sheetFill" and the like.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn seen_of(theme: &Theme, is_dark: bool) -> Done<Seen> {
    // No color comes from a drawing, and those are large. And Glint says what the colors are now, where they go with the
    // day: the look's own are wanted.
    let small = with_style(
        theme,
        [("drawings", None), ("stickers", None), ("cycle", None), ("moods", None)],
    );
    let mut seen = Seen::of_texts(&looks::colors(&small, is_dark).await?);
    for (key, whole) in PAPERS.into_iter().filter_map(|key| Some((key, whole_key(key)?))) {
        let paper = seen.get(key).filter(|paper| colors_of(paper).len() > 1).cloned();
        if let Some(paper) = paper {
            seen.set(key, middle(&paper));
            seen.set(whole, paper);
        }
    }
    // Glint says no color of code. Those that the look names are seen all the same.
    for (key, color) in code_in(side_of(theme, is_dark)) {
        seen.set(key, color);
    }
    Ok(seen)
}

/// The same of both sides.
///
/// # Errors
///
/// As [`seen_of`].
pub async fn sides_of(theme: &Theme) -> Done<Sides> {
    let (light, dark) = both(seen_of(theme, false), seen_of(theme, true)).await;
    Ok(Sides {
        light: ruled(theme, false, light?),
        dark: ruled(theme, true, dark?),
    })
}

/// `seen` with such a line as it looks: Glint says its color in full, and draws it so faint that little of it is seen.
fn ruled(theme: &Theme, is_dark: bool, seen: Seen) -> Seen {
    if palette_of(theme, is_dark)
        .get("line")
        .is_some_and(|line| !line.is_empty())
    {
        return seen;
    }
    // How much of the text's color a line has that the look names no color for, by its option "lines".
    let far = match style_of(theme).get("lines").and_then(Json::as_str) {
        Some("none") => 0.0,
        Some("clear") => 0.24,
        Some("bold") => 0.88,
        _ => 0.09,
    };
    let of = |key: &str| seen.get(key).map_or("", String::as_str);
    let line = mixed(of("sheet"), of("text"), far);
    seen.with("line", line)
}

/// What the kind of a change begins with that was made with Glint's own options, or anywhere else in Glint.
const OWN: &str = "own";

/// `theme` without the side that it asks for: the studio says itself which one is seen.
#[must_use]
pub fn for_both(theme: &Theme) -> Theme {
    let mut both = theme.clone();
    both.shift_remove("mode");
    both
}

/// `theme` for both sides, with its name and all else that there is to say of it as `other` has that.
fn called(theme: &Theme, other: &Theme) -> Theme {
    let mut called = for_both(theme);
    for key in WORDS {
        match other.get(key) {
            Some(value) => called.insert(key.into(), value.clone()),
            None => called.shift_remove(key),
        };
    }
    called
}

/// The side that `theme` asks for.
fn mode_of(theme: &Theme) -> Option<&str> {
    theme.get("mode").and_then(Json::as_str)
}

/// What `theme` is called. It is nothing for one that has no name.
#[must_use]
pub fn name_of(theme: &Theme) -> &str {
    theme.get("name").and_then(Json::as_str).unwrap_or_default()
}

/// The look that is being made. Whoever clones it has the same one.
#[derive(Clone)]
pub struct Work(Rc<Held>);

struct Held {
    /// The look that the window has.
    theme: RefCell<Rc<Theme>>,
    is_dark: Cell<bool>,
    /// All colors of it.
    sides: RefCell<Rc<Sides>>,
    turns: Cell<usize>,
    /// The look as Glint says it.
    told: Told,
    /// The side that Windows has, as long as Glint goes with it.
    windows: Cell<Option<bool>>,
    history: RefCell<Rc<History>>,
    /// The moment that was seen when the studio was opened.
    begun: Rc<Moment>,
    shelf: Shelf,
    /// Tells the person something in a corner of the window.
    tells: Box<dyn Fn(&str)>,
    /// What changes the look now. What comes meanwhile waits for it: the person and an agent can both do so.
    last: Turns,
    /// The numbers that looks are known by: see [`Work::look`].
    numbers: RefCell<Vec<(Weak<Theme>, u64)>>,
    count: Cell<u64>,
}

impl Work {
    /// Begins with the look that there is. If it is still the one of the last time, that goes on.
    pub async fn begin(shelf: Shelf, tells: impl Fn(&str) + 'static) -> Done<Self> {
        let looks::Now { theme, is_dark } = looks::now().await?;
        let (sides, last) = both(sides_of(&theme), shelf.last(&theme)).await;
        let (sides, last) = (sides?, last?);
        let before = last.as_ref().filter(|last| last.is_on && name_of(&theme).is_empty());
        // Glint knows what a look is called, and who made it, only as long as it is a theme just as it is.
        let named = before.and_then(|last| here_in(&last.history)).map(|here| &here.theme);
        let own = Rc::new(called(&theme, named.map_or(&theme, |named| named)));
        let now = Change {
            theme: Rc::clone(&own),
            is_dark,
            label: t!("As it was"),
            at: run::date(),
            joins: None,
        };
        let history = match last {
            None => begun(now),
            Some(last) if last.is_on => {
                let otherwise = Otherwise {
                    theme: Some(Rc::clone(&own)),
                    is_dark: Some(is_dark),
                    ..Otherwise::default()
                };
                with_here(&last.history, &otherwise)
            }
            Some(last) => anew(&last.history, now),
        };
        let Some(begun) = here_in(&history).cloned() else {
            return Err(Fault::broken("There is no look to begin with"));
        };
        Ok(Self(Rc::new(Held {
            theme: RefCell::new(own),
            is_dark: Cell::new(is_dark),
            sides: RefCell::new(Rc::new(sides)),
            turns: Cell::new(0),
            windows: Cell::new((mode_of(&theme) == Some("system")).then_some(is_dark)),
            told: Rc::new(RefCell::new(Rc::new(theme))),
            history: RefCell::new(Rc::new(history)),
            begun,
            shelf,
            tells: Box::new(tells),
            last: Turns::default(),
            numbers: RefCell::default(),
            count: Cell::new(0),
        })))
    }

    /// The look that the window has.
    #[must_use]
    pub fn theme(&self) -> Rc<Theme> {
        Rc::clone(&self.0.theme.borrow())
    }

    /// Whether its dark side is seen.
    #[must_use]
    pub fn is_dark(&self) -> bool {
        self.0.is_dark.get()
    }

    /// All colors of it.
    #[must_use]
    pub fn sides(&self) -> Rc<Sides> {
        Rc::clone(&self.0.sides.borrow())
    }

    /// The colors of the side that is seen.
    #[must_use]
    pub fn seen(&self) -> Seen {
        self.0.sides.borrow().of(self.is_dark()).clone()
    }

    /// How often the look has changed by something else than [`Self::change`]: by an option of Glint's, or "Undo".
    #[must_use]
    pub fn turns(&self) -> usize {
        self.0.turns.get()
    }

    /// All looks that there were, also those of the times before.
    #[must_use]
    pub fn history(&self) -> Rc<History> {
        Rc::clone(&self.0.history.borrow())
    }

    fn set_history(&self, history: History) {
        let history = Rc::new(history);
        *self.0.history.borrow_mut() = Rc::clone(&history);
        self.0.shelf.keep(history, &self.0.told);
    }

    /// The moment that is seen.
    #[must_use]
    pub fn here(&self) -> Rc<Moment> {
        // A history always has one.
        here_in(&self.history()).map_or_else(|| Rc::clone(&self.0.begun), Rc::clone)
    }

    /// The look that all began with that led to the one that is seen.
    #[must_use]
    pub fn first(&self) -> Rc<Moment> {
        first_in(&self.history()).map_or_else(|| Rc::clone(&self.0.begun), Rc::clone)
    }

    /// Whether there is a look that "Undo" leads to.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        history::before(&self.history()).is_some()
    }

    /// Whether there is a look that "Redo" leads to.
    #[must_use]
    pub fn can_go_on(&self) -> bool {
        history::after(&self.history()).is_some()
    }

    /// A number that the look is known by which the window has. It has the same one again after "Undo", and stays the
    /// same one when it gets another name.
    #[must_use]
    pub fn look(&self) -> u64 {
        let theme = self.theme();
        let mut numbers = self.0.numbers.borrow_mut();
        numbers.retain(|(theme, _)| theme.strong_count() > 0);
        let known = numbers.iter().find(|(known, _)| known.as_ptr() == Rc::as_ptr(&theme));
        if let Some((_, number)) = known {
            return *number;
        }
        let number = self.0.count.get() + 1;
        self.0.count.set(number);
        numbers.push((Rc::downgrade(&theme), number));
        number
    }

    /// Whether the look with this number can come back.
    fn is_known(&self, look: u64) -> bool {
        let numbers = self.0.numbers.borrow();
        numbers
            .iter()
            .any(|(theme, number)| *number == look && theme.strong_count() > 0)
    }

    /// Has the window look as `make` makes it of the look that there is. `label` says in the history what was done.
    pub async fn change(&self, label: impl Into<String>, make: impl FnOnce(&Theme) -> Theme, how: How) -> Done {
        self.tries(label, |theme| Ok(make(theme)), how).await
    }

    /// The same with a `make` that can find that it doesn't go. The look stays as it is then.
    pub async fn tries(&self, label: impl Into<String>, make: impl FnOnce(&Theme) -> Done<Theme>, how: How) -> Done {
        let _turn = self.0.last.turn().await;
        self.changes(label.into(), make, how).await
    }

    async fn changes(&self, label: String, make: impl FnOnce(&Theme) -> Done<Theme>, how: How) -> Done {
        let How { is_dark, joins } = how;
        if joins.is_none() || joins != self.here().joins {
            self.catches_up().await?;
        }
        let now = self.theme();
        let theme = make(&now)?;
        if drawings_of(&theme).len() > most_drawings() {
            // Glint would leave out the last ones by their names. It is no error: that would come again with each press.
            (self.0.tells)(&t!("There is no room for more drawings"));
            return Ok(());
        }
        let side = is_dark.unwrap_or_else(|| match mode_of(&theme) {
            Some("dark") => true,
            Some("light") => false,
            _ => self.is_dark(),
        });
        let mut worn = for_both(&theme);
        // One that says nothing of what is behind the window leaves that as it is, and "Undo" brings it back.
        if !worn.contains_key("backdrop")
            && let Some(backdrop) = now.get("backdrop")
        {
            worn.insert("backdrop".into(), backdrop.clone());
        }
        self.wear(Rc::new(worn), side).await?;
        self.steps(label, joins);
        Ok(())
    }

    /// Has the look be called so from now on. It is still the same one for the pages, with all that they know of it. A
    /// word that is `None` it says no longer.
    pub fn call(&self, words: Vec<(&'static str, Option<Json>)>) {
        let look = self.look();
        let mut theme = (*self.theme()).clone();
        for (key, value) in words {
            match value {
                Some(value) => theme.insert(key.into(), value),
                None => theme.shift_remove(key),
            };
        }
        let theme = Rc::new(theme);
        self.0.numbers.borrow_mut().push((Rc::downgrade(&theme), look));
        *self.0.theme.borrow_mut() = Rc::clone(&theme);
        let otherwise = Otherwise {
            theme: Some(theme),
            ..Otherwise::default()
        };
        self.set_history(with_here(&self.history(), &otherwise));
    }

    /// Shows the light or the dark side.
    pub async fn turn(&self, is_dark: bool) -> Done {
        let _turn = self.0.last.turn().await;
        self.catches_up().await?;
        self.wear(self.theme(), is_dark).await?;
        self.sees(is_dark);
        self.0.turns.set(self.turns() + 1);
        Ok(())
    }

    /// The moment that is seen is seen on this side.
    fn sees(&self, is_dark: bool) {
        let otherwise = Otherwise {
            is_dark: Some(is_dark),
            ..Otherwise::default()
        };
        self.set_history(with_here(&self.history(), &otherwise));
    }

    /// "Undo".
    pub async fn go_back(&self) -> Done {
        let _turn = self.0.last.turn().await;
        self.catches_up().await?;
        let before = history::before(&self.history()).map(|moment| moment.id);
        self.goes_to(before).await
    }

    /// "Redo".
    pub async fn go_on(&self) -> Done {
        let _turn = self.0.last.turn().await;
        self.catches_up().await?;
        let after = history::after(&self.history()).map(|moment| moment.id);
        self.goes_to(after).await
    }

    /// Brings back the look of the moment with this `id`.
    pub async fn go_to(&self, id: Option<u64>) -> Done {
        let _turn = self.0.last.turn().await;
        self.goes_to(id).await
    }

    async fn goes_to(&self, id: Option<u64>) -> Done {
        let Some(id) = id else { return Ok(()) };
        self.set_history(went_to(&self.history(), id));
        let here = self.here();
        self.wear(Rc::clone(&here.theme), here.is_dark).await?;
        self.0.turns.set(self.turns() + 1);
        Ok(())
    }

    /// Keeps the moment with this `id`, or no longer.
    pub fn keep(&self, id: u64, is_kept: bool) {
        self.set_history(keeping(&self.history(), id, is_kept));
    }

    /// Takes in what has changed without [`Self::change`]: with Glint's own options, or anywhere else in Glint.
    pub async fn catch_up(&self) -> Done {
        let _turn = self.0.last.turn().await;
        self.catches_up().await
    }

    async fn catches_up(&self) -> Done {
        let looks::Now { theme, is_dark } = looks::now().await?;
        let told = Rc::clone(&self.0.told.borrow());
        let parts = if is_same(&theme, &told) {
            Vec::new()
        } else {
            differs(&for_both(&told), &for_both(&theme))
        };
        // Whoever stops it here finds all as it was.
        let sides = if parts.is_empty() {
            None
        } else {
            Some(sides_of(&theme).await?)
        };
        if mode_of(&theme) == Some("system") {
            self.0.windows.set(Some(is_dark));
        } else if name_of(&theme).is_empty() && mode_of(&theme) != mode_of(&told) {
            // The side that a theme brings is no choice of the person's.
            self.0.windows.set(None);
        }
        let theme = Rc::new(theme);
        *self.0.told.borrow_mut() = Rc::clone(&theme);
        let is_turned = is_dark != self.is_dark();
        if !is_turned && parts.is_empty() {
            return Ok(());
        }
        self.0.is_dark.set(is_dark);
        self.0.turns.set(self.turns() + 1);
        // The other side alone is no step. With another look, it is the side of that one.
        let Some(sides) = sides else {
            self.sees(is_dark);
            return Ok(());
        };
        let own = {
            let now = self.theme();
            called(&theme, if name_of(&theme).is_empty() { &now } else { &theme })
        };
        *self.0.theme.borrow_mut() = Rc::new(own);
        *self.0.sides.borrow_mut() = Rc::new(sides);
        let label = match (name_of(&theme), &*parts) {
            ("", [part]) => name_of_part(*part),
            ("", _) => t!("Several changes"),
            (name, _) => name.to_owned(),
        };
        let names: Vec<&str> = parts.iter().map(|part| part.name()).collect();
        self.steps(label, Some(format!("{OWN} {}", names.join(" "))));
        Ok(())
    }

    /// Takes the look that there is into the history. What changes nothing is no step.
    fn steps(&self, label: String, joins: Option<String>) {
        let (history, here) = (self.history(), self.here());
        let moment = Change {
            theme: self.theme(),
            is_dark: self.is_dark(),
            label,
            at: run::date(),
            joins,
        };
        let is_alike = is_same(&here.theme, &moment.theme) && here.is_dark == moment.is_dark;
        let is_own = here.joins.as_deref().is_some_and(|joins| joins.starts_with(OWN));
        // A change that was stopped halfway was taken in as if somebody else had made it. Now it is known what it is.
        if is_alike && (is_own || (moment.joins.is_some() && moment.joins == here.joins)) {
            self.set_history(with_here(&history, &moment.into()));
        } else if !is_alike || name_of(&here.theme) != name_of(&moment.theme) {
            self.set_history(added(&history, moment));
        }
    }

    async fn wear(&self, theme: Rc<Theme>, is_dark: bool) -> Done {
        loop {
            // A Glint that went with Windows goes with it again on the side that Windows has.
            let follows = self.0.windows.get() == Some(is_dark);
            let mut worn = (*theme).clone();
            if follows {
                worn.insert("mode".into(), json!("system"));
            }
            let asked = (!follows && is_dark != self.is_dark()).then_some(is_dark);
            // All at once: Glint does one after another, and draws the window only then.
            let wears = both(looks::wear(&worn, asked), looks::now());
            let ((worn, now), sides) = both(wears, sides_of(&theme)).await;
            let (now, sides) = (now?, sides?);
            worn?;
            *self.0.told.borrow_mut() = Rc::new(now.theme);
            *self.0.theme.borrow_mut() = Rc::clone(&theme);
            self.0.is_dark.set(now.is_dark);
            *self.0.sides.borrow_mut() = Rc::new(sides);
            if !follows || now.is_dark == is_dark {
                return Ok(());
            }
            // Windows has turned meanwhile.
            self.0.windows.set(Some(now.is_dark));
        }
    }
}

impl Hands for Work {
    fn theme(&self) -> Rc<Theme> {
        self.theme()
    }

    fn is_dark(&self) -> bool {
        self.is_dark()
    }

    fn sides(&self) -> Rc<Sides> {
        self.sides()
    }

    fn history(&self) -> Rc<History> {
        self.history()
    }

    fn catch_up(&self) -> Going<Done> {
        let work = self.clone();
        Box::pin(async move { work.catch_up().await })
    }

    fn change(&self, label: &str, make: Make, is_dark: Option<bool>) -> Going<Done> {
        let (work, label) = (self.clone(), label.to_owned());
        let how = How { is_dark, joins: None };
        Box::pin(async move { work.change(label, make, how).await })
    }

    fn call(&self, words: Vec<(&'static str, Option<Json>)>) {
        self.call(words);
    }

    fn go_to(&self, id: u64) -> Going<Done> {
        let work = self.clone();
        Box::pin(async move { work.go_to(Some(id)).await })
    }
}

/// What a page knows of looks beside what they look like, such as what they were made from. A look that comes back with
/// "Undo" finds it again.
pub struct Known<Of>(RefCell<HashMap<u64, Rc<Of>>>);

impl<Of> Default for Known<Of> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<Of> Known<Of> {
    /// What is known of the look that the window has.
    #[must_use]
    pub fn get(&self, work: &Work) -> Option<Rc<Of>> {
        self.0.borrow().get(&work.look()).cloned()
    }

    /// From now on this is known of the look that the window has.
    pub fn set(&self, work: &Work, of: Of) {
        let look = work.look();
        let mut known = self.0.borrow_mut();
        known.retain(|look, _| work.is_known(*look));
        known.insert(look, Rc::new(of));
    }
}
