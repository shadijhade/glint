//! Six ways to have one part of the look, as small windows. Each differs from the look that is on only in that part, and
//! a press puts it on.

use super::background::calm::Calm;
use super::background::views::Pictures;
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::chance::{Dice, dice, new_seed};
use crate::making::options::{option, place_of};
use crate::making::record::Record;
use crate::making::theme::{Theme, is_same, with_colors, with_style};
use crate::sdk::fault::Done;
use crate::sdk::looks;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::run;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many are seen at once.
const MANY: usize = 6;

/// What a theme says beside its style.
const BESIDE: [&str; 6] = ["font", "headFont", "codeFont", "textWeight", "numberFont", "stripes"];

/// What is said for some options of a theme. One that is `None` is as Glint comes.
pub type Says = Record<Option<Json>>;

/// The ways that there are for one part of the look.
pub struct Kind {
    /// What the list of them is called on its page.
    pub id: &'static str,
    /// The options of the part. What a way doesn't speak of is as Glint comes, so that nothing is left of another.
    pub of: &'static [&'static str],
    /// All of them: what each is called, in English, and what it says for those options. Of a list one is thrown. Six
    /// that stand after one another are seen together.
    pub ways: Vec<(&'static str, Json)>,
    /// What is seen of a look that has one of them.
    pub picture: Pictures,
    /// What stands under its name.
    pub detail: Option<fn(&Theme) -> String>,
}

/// `theme` with these keys, which can be beside its style or in it. One that is `None` is as Glint comes. What only the
/// light or only the dark has for them goes, as it would hide them.
#[must_use]
pub fn with_keys(theme: &Theme, keys: &Says) -> Theme {
    let (beside, style): (Vec<_>, Vec<_>) = keys.iter().partition(|(key, _)| BESIDE.contains(key));
    let styled = with_style(theme, style.iter().map(|(key, value)| (*key, (*value).clone())));
    let of_sides: Vec<&str> = style
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| place_of(key).is_some_and(|(_, has_sides)| has_sides))
        .collect();
    let mut theme = [false, true].into_iter().fold(styled, |theme, is_dark| {
        with_colors(&theme, is_dark, of_sides.iter().map(|key| (*key, None)))
    });
    for (key, value) in beside {
        match value {
            Some(value) => theme.insert(key.into(), value.clone()),
            None => theme.shift_remove(key),
        };
    }
    theme
}

/// One way to have a part: what it is called, and what it says for the options of that part.
struct Way {
    label: &'static str,
    says: Says,
}

/// A way as it is shown: with the look that it makes of the one that is on.
#[derive(Clone)]
struct Shown {
    way: Rc<Way>,
    look: Theme,
    is_dark: bool,
    picture: Picture,
}

/// Six ways of a kind, and a button for six others.
pub struct Ways {
    studio: Studio,
    kind: Kind,
    throws: RefCell<Dice>,
    /// Where the six begin among all.
    first: Cell<usize>,
    six: RefCell<Vec<Rc<Way>>>,
    shown: RefCell<Vec<Shown>>,
    calm: Calm,
}

/// Six ways of a `kind`, and a button for six others.
#[must_use]
pub fn ways(studio: &Studio, kind: Kind) -> Rc<Ways> {
    let mut throws = dice(new_seed());
    let last = nearest_f64(kind.ways.len().div_ceil(MANY)) - 1.0;
    let ways = Ways {
        first: Cell::new(saturating_usize(throws.whole(0.0, last)) * MANY),
        throws: RefCell::new(throws),
        six: RefCell::default(),
        shown: RefCell::default(),
        calm: Calm::new(studio.given()),
        studio: studio.clone(),
        kind,
    };
    ways.deals();
    Rc::new(ways)
}

impl Ways {
    /// Has the six be those that begin where it says now.
    fn deals(&self) {
        let mut throws = self.throws.borrow_mut();
        let six = self.kind.ways.iter().skip(self.first.get()).take(MANY);
        let six = six.map(|(label, says)| {
            let mut all: Says = self.kind.of.iter().map(|key| (*key, None)).collect();
            for (key, value) in says.as_object().into_iter().flatten() {
                let one = value.as_array().map_or(Some(value), |list| throws.one_of(list));
                // What is as Glint comes isn't said, as Glint doesn't say it either.
                let usual = option(key).map(|option| option.usual.said());
                all.set(key, one.filter(|one| usual.as_ref() != Some(*one)).cloned());
            }
            Rc::new(Way { label, says: all })
        });
        *self.six.borrow_mut() = six.collect();
    }

    /// Has the pictures be of the look that is on now. One that would be the same as before stays.
    async fn draws(self: Rc<Self>) -> Done {
        let work = self.studio.work();
        let (theme, is_dark) = (work.theme(), work.is_dark());
        let (six, shown) = (self.six.borrow().clone(), self.shown.borrow().clone());
        let made = six.into_iter().map(|way| {
            let look = with_keys(&theme, &way.says);
            let before = shown.iter().find(|one| Rc::ptr_eq(&one.way, &way));
            let before = before.filter(|one| one.is_dark == is_dark && is_same(&one.look, &look));
            let (before, pictures) = (before.cloned(), Rc::clone(&self.kind.picture));
            Box::pin(async move {
                if let Some(before) = before {
                    return Ok(before);
                }
                let picture = pictures(look.clone(), is_dark).await?;
                Ok(Shown {
                    way,
                    look,
                    is_dark,
                    picture,
                })
            }) as Going<Done<Shown>>
        });
        let made: Done<Vec<Shown>> = run::all(made.collect()).await.into_iter().collect();
        *self.shown.borrow_mut() = made?;
        Ok(())
    }

    async fn puts(self: Rc<Self>, way: Rc<Way>) -> Done {
        let make = |theme: &Theme| with_keys(theme, &way.says);
        let work = self.studio.work();
        work.change(say(way.label), make, How::default()).await?;
        self.draws().await
    }

    async fn others(self: Rc<Self>) -> Done {
        let next = self.first.get() + MANY;
        self.first.set(if next < self.kind.ways.len() { next } else { 0 });
        self.deals();
        self.draws().await
    }
}

impl Side for Ways {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            let draws = Rc::clone(&self).draws();
            self.calm.does(draws).await
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, theme) = (&self, self.studio.work().theme());
        let mut tiles = ui::tiles(self.shown.borrow().clone())
            .id(self.kind.id)
            .size("medium")
            .pick(Pick::One)
            .picked(|one| is_same(&one.look, &theme))
            .picture(|one| one.picture.clone())
            .title(|one| say(one.way.label))
            .on_change(does!([me] |ticked: Vec<Shown>| {
                match ticked.into_iter().next() {
                    Some(one) => me.puts(one.way).await,
                    None => Ok(()),
                }
            }));
        if let Some(detail) = self.kind.detail {
            tiles = tiles.detail(|one| detail(&one.look));
        }
        let others = || ui::button(t!("Six others"), does!([me] || { me.others().await })).icon("dices");
        vec![tiles.into(), (self.kind.ways.len() > MANY).then(others).into()]
    }
}

/// A tab within a page.
pub struct Within {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// What it shows.
    pub side: Rc<dyn Side>,
}

/// One with the ways of a part, and under them what Glint itself has for it.
pub struct Shelf {
    /// The ways.
    pub kind: Kind,
    /// What it is called, in English.
    pub label: &'static str,
    /// What stands between the two, if there is something to say.
    pub below: Option<fn(&Studio) -> Vec<Block>>,
    /// The parts of Glint's own settings.
    pub sections: &'static [&'static str],
}

/// What the tab of a shelf shows.
struct Shelved {
    studio: Studio,
    six: Rc<Ways>,
    below: Option<fn(&Studio) -> Vec<Block>>,
    sections: &'static [&'static str],
}

impl Side for Shelved {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Rc::clone(&self.six).opens()
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let sections: Vec<Block> = self.sections.iter().map(|section| looks::section(section)).collect();
        vec![
            Rc::clone(&self.six).blocks().into(),
            self.below.map(|below| below(&self.studio)).into(),
            sections.into(),
        ]
    }
}

/// A page with tabs of its own.
struct Tabbed {
    all: Vec<Within>,
    open: Cell<usize>,
}

/// A page with a tab for each of `shelves`, and `others` after those.
#[must_use]
pub fn shelved(studio: &Studio, shelves: Vec<Shelf>, others: Vec<Within>) -> Rc<dyn Side> {
    let first = shelves.into_iter().map(|shelf| Within {
        id: shelf.kind.id,
        label: shelf.label,
        side: Rc::new(Shelved {
            studio: studio.clone(),
            six: ways(studio, shelf.kind),
            below: shelf.below,
            sections: shelf.sections,
        }),
    });
    Rc::new(Tabbed {
        all: first.chain(others).collect(),
        open: Cell::new(0),
    })
}

impl Tabbed {
    fn shown(&self) -> Option<Rc<dyn Side>> {
        self.all.get(self.open.get()).map(|one| Rc::clone(&one.side))
    }

    async fn goes(self: Rc<Self>, to: usize) -> Done {
        self.open.set(to);
        match self.shown() {
            Some(side) => side.opens().await,
            None => Ok(()),
        }
    }
}

impl Side for Tabbed {
    fn opens(self: Rc<Self>) -> Going<Done> {
        let open = self.open.get();
        Box::pin(self.goes(open))
    }

    fn shows(self: Rc<Self>, id: String) -> Going<Done> {
        let found = self.all.iter().position(|one| one.id == id);
        let to = found.unwrap_or_else(|| self.open.get());
        Box::pin(self.goes(to))
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let each = self.all.iter().map(|one| (say(one.label), None));
        let tabs = ui::tabs(
            self.open.get(),
            each.collect(),
            does!([me] |to: usize| { me.goes(to).await }),
        );
        vec![tabs, self.shown().map(Side::blocks).into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::check::unknown;
    use crate::making::theme::{is_same, plain, style_of, with_style};
    use crate::pages::bars::{headers, layouts, toolbars};
    use crate::pages::begun::begun;
    use crate::pages::files::{icons, rows};
    use crate::pages::glass::glass;
    use crate::pages::shapes::{outlines, texts};
    use crate::pages::studio::Tab;
    use crate::sdk::test::Look;
    use glint_model::style::Style;
    use serde_json::json;

    /// Has each list of the tab put one on, and takes it back again.
    fn has_six_of_each(tab: Tab, lists: &[(&str, &str)]) {
        let (window, page) = begun(Look::default(), Some(tab));
        for (label, list) in lists {
            page.tab(label);
            let before = window.theme();
            assert_eq!(page.list(list).tiles().len(), 6, "{label}");
            page.list(list).tick(2);
            assert!(!is_same(&window.theme(), &before), "{label}");
            assert_eq!(page.list(list).ticked(), [2], "{label}");
            page.press("Undo");
            assert!(is_same(&window.theme(), &before), "{label}");
        }
    }

    #[test]
    fn there_are_six_ways_for_each_part_of_the_shapes_and_a_press_puts_one_on() {
        has_six_of_each(
            Tab::Shapes,
            &[("Shapes", "shape-ways"), ("Text", "text-ways"), ("Glass", "glass-ways")],
        );
    }

    #[test]
    fn there_are_six_ways_for_each_part_of_the_files_and_a_press_puts_one_on() {
        has_six_of_each(Tab::Files, &[("Rows and tiles", "file-ways"), ("Icons", "icon-ways")]);
    }

    #[test]
    fn there_are_six_ways_for_each_part_of_the_bars_and_a_press_puts_one_on() {
        has_six_of_each(
            Tab::Bars,
            &[
                ("Header", "header-ways"),
                ("Toolbar", "toolbar-ways"),
                ("Layout", "layout-ways"),
            ],
        );
    }

    /// All that each way can say for an option, one at a time.
    fn each_said(says: &Json) -> Vec<(String, Json)> {
        let all = says.as_object().expect("options").iter();
        let each = all.flat_map(|(key, value)| {
            let one = value.as_array().cloned().unwrap_or_else(|| vec![value.clone()]);
            one.into_iter().map(|one| (key.clone(), one))
        });
        each.collect()
    }

    #[test]
    fn each_way_says_what_glint_reads_and_is_another_than_the_rest() {
        for kind in [
            outlines(),
            texts(),
            glass(),
            rows(),
            icons(),
            headers(),
            toolbars(),
            layouts(),
        ] {
            assert_eq!(kind.ways.len() % MANY, 0, "{}", kind.id);
            let mut names: Vec<&str> = kind.ways.iter().map(|(label, _)| *label).collect();
            let mut all: Vec<Json> = Vec::new();
            for (label, says) in &kind.ways {
                for (key, value) in each_said(says) {
                    assert!(kind.of.contains(&key.as_str()), "{label}: {key}");
                    let theme = with_keys(&plain("Mine"), &Says::new().with(&*key, Some(value.clone())));
                    assert_eq!(unknown(&theme), [""; 0], "{label}: {key}");
                    if BESIDE.contains(&key.as_str()) {
                        continue;
                    }
                    let read: Style = serde_json::from_value(json!({ &*key: value })).expect("a style");
                    let written = serde_json::to_value(&read).expect("a style");
                    let usual = option(&key).map(|option| option.usual.said());
                    assert!(written[&key] == value || usual == Some(value), "{label}: {key}");
                }
                assert!(!all.contains(says), "{label} is another");
                all.push(says.clone());
            }
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), all.len(), "{}", kind.id);
        }
    }

    #[test]
    fn there_are_other_ways_to_have_and_the_first_ones_come_back() {
        let (_window, page) = begun(Look::default(), Some(Tab::Files));
        let first = page.list("file-ways").titles();
        let mut seen = first.clone();
        for _ in 1..rows().ways.len() / MANY {
            page.press("Six others");
            let six = page.list("file-ways").titles();
            assert!(six.iter().all(|name| !seen.contains(name)));
            seen.extend(six);
        }
        page.press("Six others");
        assert_eq!(page.list("file-ways").titles(), first);
    }

    #[test]
    fn a_way_leaves_the_other_parts_as_they_are_and_nothing_of_the_way_before_it() {
        let own = [
            ("corners", Some(json!("round"))),
            ("rows", Some(json!("ruled"))),
            ("dark", Some(json!({ "accent": "#c81e1e" }))),
        ];
        let (window, page) = begun(Look::of(with_style(&plain(""), own)), Some(Tab::Files));
        for at in 0..6 {
            page.list("file-ways").tick(at);
            assert_eq!(window.at("/style/corners"), "round");
            assert_eq!(window.at("/style/dark"), json!({ "accent": "#c81e1e" }));
            let theme = window.theme();
            let mut keys = style_of(&theme).keys();
            assert!(keys.all(|key| ["corners", "dark", "rows", "marks", "tiles", "names"].contains(&key.as_str())));
        }
    }

    #[test]
    fn what_one_side_alone_has_does_not_hide_what_is_put_on() {
        let own = [("dark", Some(json!({ "weather": "snow", "accent": "#c81e1e" })))];
        let rain = Says::new().with("weather", Some(json!("rain")));
        let theme = with_keys(&with_style(&plain(""), own), &rain);
        assert_eq!(style_of(&theme)["weather"], "rain");
        assert_eq!(style_of(&theme)["dark"], json!({ "accent": "#c81e1e" }));
    }

    #[test]
    fn a_part_that_is_pointed_at_has_six_ways_above_its_options() {
        let options = json!(["sidebar-side", "marks", "corners-rows", "density", "tabs", "strokes"]);
        let look = Look {
            points: vec![json!({ "label": "Sidebar", "options": options })],
            ..Look::default()
        };
        let (window, page) = begun(look, Some(Tab::Files));
        page.press("Point at a part");
        page.list("sidebar-ways").tick(1);
        assert_eq!(window.at("/style/sidebar"), "end");
        let blocks = page.blocks();
        let rows = blocks.iter().map(|block| &block["rows"]).find(|rows| !rows.is_null());
        assert_eq!(rows, Some(&options));
    }

    #[test]
    fn where_there_is_nothing_behind_the_glass_yet_a_light_is_offered_for_there() {
        let (window, page) = begun(Look::default(), Some(Tab::Shapes));
        page.tab("Glass");
        let offer = "Put soft lights behind it";
        assert!(!page.has(offer), "there is no glass");
        let titles = page.list("glass-ways").titles();
        let at = titles.iter().position(|title| title != "No glass").unwrap();
        page.list("glass-ways").tick(at);
        page.press(offer);
        assert_eq!(window.at("/style/scene"), "own");
        assert!(!page.has(offer), "there is a light");
    }
}
