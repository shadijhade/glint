//! The studio itself: its tabs, the buttons below them, and what takes the place of a tab for a while.

use super::agent::session::Session;
use super::background::background;
use super::bars::bars;
use super::colors::colors;
use super::effects::effects;
use super::files::files;
use super::find::find;
use super::finish::finish;
use super::garden::garden;
use super::living::living;
use super::of_paste::takes_themes;
use super::of_picture::takes_pictures;
use super::pointed::pointed;
use super::shapes::shapes;
use super::shelf::Shelf;
use super::start::start;
use super::steps::steps;
use super::stickers::stickers;
use super::work::Work;
use crate::does;
use crate::making::options::is_before;
use crate::sdk::fault::Done;
use crate::sdk::looks;
use crate::sdk::now;
use crate::sdk::page::{Block, Button, Leaf, View, ui};
use crate::sdk::run::both;
use crate::sdk::serve::Stay;
use crate::sdk::store;
use crate::sdk::talk::Going;
use crate::t;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// One side of the studio: what a tab shows, or what is shown in the place of one.
pub trait Side {
    /// Gets ready what it shows: when it is opened, and when the look has changed without it.
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async { Ok(()) })
    }

    /// What stands on it now.
    fn blocks(self: Rc<Self>) -> Vec<Block>;

    /// Shows what is called so there, after somebody has found it by a word: an effect goes on the look then.
    fn shows(self: Rc<Self>, id: String) -> Going<Done> {
        drop(id);
        Box::pin(async { Ok(()) })
    }
}

/// What takes the place of a tab, with its title.
#[derive(Clone)]
pub struct Over {
    /// What the page is called then.
    pub title: String,
    /// What it shows.
    pub side: Rc<dyn Side>,
}

/// What is shown in the place of the first tab.
pub type Covers = Box<dyn FnOnce(Studio) -> Going<Done<Over>>>;

/// The tabs of the studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Where somebody begins who doesn't know yet what they want.
    Start,
    /// The colors.
    Colors,
    /// What is done to a whole look.
    Effects,
    /// What is behind the window and in it.
    Background,
    /// What moves there, and what goes with the day and the place.
    Living,
    /// Its shapes and its letters.
    Shapes,
    /// Folders and files.
    Files,
    /// The header, the tabs and the bars.
    Bars,
    /// Pictures on the window.
    Stickers,
    /// Looks that are bred from others.
    Garden,
    /// Where it is checked, saved and given to others.
    Finish,
}

/// The tabs, in their order.
const TABS: [Tab; 11] = [
    Tab::Start,
    Tab::Colors,
    Tab::Effects,
    Tab::Background,
    Tab::Living,
    Tab::Shapes,
    Tab::Files,
    Tab::Bars,
    Tab::Stickers,
    Tab::Garden,
    Tab::Finish,
];

/// The tabs, in their order.
#[must_use]
pub fn tabs() -> Vec<Tab> {
    let is_there = |tab: &Tab| *tab != Tab::Living || !is_before();
    TABS.into_iter().filter(is_there).collect()
}

impl Tab {
    /// What it is known by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Colors => "colors",
            Self::Effects => "effects",
            Self::Background => "background",
            Self::Living => "living",
            Self::Shapes => "shapes",
            Self::Files => "files",
            Self::Bars => "bars",
            Self::Stickers => "stickers",
            Self::Garden => "garden",
            Self::Finish => "finish",
        }
    }

    /// The one that is known by this `name`.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        TABS.into_iter().find(|tab| tab.name() == name)
    }

    /// The icon before its label.
    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Start => "sparkles",
            Self::Colors => "palette",
            Self::Effects => "wand-sparkles",
            Self::Background => "mountain-snow",
            Self::Living => "wind",
            Self::Shapes => "shapes",
            Self::Files => "folder-open",
            Self::Bars => "panel-top",
            Self::Stickers => "sticker",
            Self::Garden => "sprout",
            Self::Finish => "badge-check",
        }
    }

    /// What it is called.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Start => t!("Begin"),
            Self::Colors => t!("Colors"),
            Self::Effects => t!("Effects"),
            Self::Background => t!("Background"),
            // For translators: a tab with what moves in the window: pictures behind it, snow and leaves over it, and looks
            // that change with the time of day.
            Self::Living => t!("Living window"),
            Self::Shapes => t!("Shapes and text"),
            Self::Files => t!("Files"),
            Self::Bars => t!("Header and bars"),
            Self::Stickers => t!("Stickers"),
            Self::Garden => t!("Garden"),
            Self::Finish => t!("Save and share"),
        }
    }

    /// What it shows.
    fn side(self, studio: &Studio) -> Rc<dyn Side> {
        match self {
            Self::Start => start(studio),
            Self::Colors => colors(studio),
            Self::Effects => effects(studio),
            Self::Background => background(studio),
            Self::Living => living(studio),
            Self::Shapes => shapes(studio),
            Self::Files => files(studio),
            Self::Bars => bars(studio),
            Self::Stickers => stickers(studio),
            Self::Garden => garden(studio),
            Self::Finish => finish(studio),
        }
    }
}

/// The key under which the open tab is kept.
const OPEN: &str = "tab";

/// What each side has of the studio. Whoever clones it has the same one.
#[derive(Clone)]
pub struct Studio(Rc<Frame>);

struct Frame {
    work: Work,
    given: Stay,
    tab: Cell<Tab>,
    /// The tabs that were open so far.
    made: RefCell<HashMap<Tab, Rc<dyn Side>>>,
    /// What is in the place of the tab. The last of them is seen.
    overs: RefCell<Vec<Over>>,
    /// How often the look had changed by something else than a side when the one that is shown got ready.
    turns: Cell<usize>,
    /// The person's agents here.
    session: RefCell<Option<Rc<Session>>>,
}

/// The page of the studio. It opens `first`, or the tab that was open the last time. What `covers` makes is shown in the
/// place of that tab at first.
pub async fn studio(given: Stay, first: Option<Tab>, covers: Option<Covers>) -> Done<Option<View>> {
    let shelf = Shelf::default();
    given.signal.on_stop({
        let shelf = shelf.clone();
        move || shelf.write()
    });
    let tells = {
        let given = given.clone();
        move |text: &str| given.notify(text)
    };
    let open = async {
        match first {
            Some(first) => Done::Ok(Some(first)),
            None => Ok(store::get(OPEN).await?.as_str().and_then(Tab::of)),
        }
    };
    let (work, open) = both(Work::begin(shelf, tells), open).await;
    let (work, open): (Work, Option<Tab>) = (work?, open?);
    let studio = Studio(Rc::new(Frame {
        turns: Cell::new(work.turns()),
        work,
        given: given.clone(),
        tab: Cell::new(open.unwrap_or(Tab::Start)),
        made: RefCell::default(),
        overs: RefCell::default(),
        session: RefCell::default(),
    }));
    // The sides know the studio, and it knows them.
    given.signal.on_stop({
        let studio = studio.clone();
        move || studio.closes()
    });
    // Agents that the person has connected find the look, whichever tab is open. What fails is said on their page.
    let session = studio.session();
    now::goes_on(async move {
        let _ = session.offer().await;
        Ok(())
    });
    if let Some(covers) = covers {
        let cover = covers(studio.clone()).await?;
        studio.0.overs.borrow_mut().push(cover);
    }
    studio.renew().await?;
    let view: View = Rc::new(move || studio.page());
    Ok(Some(view))
}

impl Studio {
    /// The look that is being made.
    #[must_use]
    pub fn work(&self) -> &Work {
        &self.0.work
    }

    /// The page that the studio is on.
    #[must_use]
    pub fn given(&self) -> &Stay {
        &self.0.given
    }

    /// The person's agents here.
    #[must_use]
    pub fn session(&self) -> Rc<Session> {
        let known = self.0.session.borrow().clone();
        known.unwrap_or_else(|| {
            let session = Session::new(self);
            // Once the page is closed, nothing is to hold the studio any more.
            if !self.given().signal.is_stopped() {
                *self.0.session.borrow_mut() = Some(Rc::clone(&session));
            }
            session
        })
    }

    /// Opens a tab. With an `id` it shows what is called so there, see [`Side::shows`].
    pub async fn go(&self, to: Tab, id: Option<&str>) -> Done {
        self.0.tab.set(to);
        self.0.overs.borrow_mut().clear();
        self.renew().await?;
        if let Some(id) = id {
            self.shown().shows(id.to_owned()).await?;
        }
        store::set(OPEN, &json!(self.0.tab.get().name())).await
    }

    /// Shows `side` in the place of the tab, or of the side that is there already, until the person goes back.
    pub async fn over(&self, title: impl Into<String>, side: Rc<dyn Side>) -> Done {
        let title = title.into();
        self.0.overs.borrow_mut().push(Over { title, side });
        self.renew().await
    }

    /// Goes back to what was shown before that.
    pub async fn back(&self) -> Done {
        self.0.overs.borrow_mut().pop();
        self.renew().await
    }

    /// Has what is shown get ready anew, after an agent has changed the look.
    pub async fn renew(&self) -> Done {
        self.0.turns.set(self.work().turns());
        self.shown().opens().await
    }

    /// Has the person point at a part of the window, whose options are shown then.
    async fn points(&self) -> Done {
        match looks::point().await? {
            Some(part) => self.over(part.label, pointed(self, part.options)).await,
            None => Ok(()),
        }
    }

    /// What is in the place of the tab, if there is something.
    fn seen_over(&self) -> Option<Over> {
        self.0.overs.borrow().last().cloned()
    }

    fn shown(&self) -> Rc<dyn Side> {
        if let Some(over) = self.seen_over() {
            return over.side;
        }
        let tab = self.0.tab.get();
        let known = self.0.made.borrow().get(&tab).cloned();
        known.unwrap_or_else(|| {
            let side = tab.side(self);
            // Once the page is closed, nothing is to hold the studio any more.
            if !self.given().signal.is_stopped() {
                self.0.made.borrow_mut().insert(tab, Rc::clone(&side));
            }
            side
        })
    }

    fn closes(&self) {
        let made = self.0.made.take();
        let overs = self.0.overs.take();
        let session = self.0.session.take();
        drop((made, overs, session));
    }

    /// Does `work`, which changes the look for the side that is shown. That one gets ready anew then.
    async fn and(&self, work: impl Future<Output = Done>) -> Done {
        work.await?;
        if self.0.turns.get() == self.work().turns() {
            Ok(())
        } else {
            self.renew().await
        }
    }

    fn page(&self) -> Leaf {
        let (me, over) = (self, self.seen_over());
        let is_over = over.is_some();
        ui::page(
            over.map_or_else(|| t!("Theme Studio"), |over| over.title),
            vec![
                (!is_over).then(|| self.tabs()).into(),
                ui::changed(does!([me] || { me.and(me.work().catch_up()).await })),
                self.shown().blocks().into(),
                // A tab that takes files itself comes first.
                (!is_over)
                    .then(|| vec![takes_pictures(self), takes_themes(self)])
                    .into(),
                self.buttons(is_over).into(),
            ],
        )
    }

    fn tabs(&self) -> Block {
        let (me, tab, all) = (self, self.0.tab.get(), tabs());
        let at = all.iter().position(|one| *one == tab).unwrap_or(0);
        let each = all.iter().map(|tab| (tab.label(), Some(tab.icon().to_owned())));
        ui::tabs(
            at,
            each.collect(),
            does!([me, all] |at: usize| { me.go(all.get(at).copied().unwrap_or(Tab::Start), None).await }),
        )
    }

    fn buttons(&self, is_over: bool) -> Vec<Block> {
        let (me, work) = (self, self.work());
        let is_dark = work.is_dark();
        let only_tab = |button: Button| if is_over { Block::Nothing } else { button.into() };
        let back = ui::button(t!("Back"), does!([me] || { me.back().await }))
            .icon("arrow-left")
            .keys("Escape");
        let undo = ui::button(t!("Undo"), does!([me] || { me.and(me.work().go_back()).await }))
            .icon("undo-2")
            .small()
            .keys("Ctrl+Z")
            .off(!work.can_go_back());
        let redo = ui::button(t!("Redo"), does!([me] || { me.and(me.work().go_on()).await }))
            .icon("redo-2")
            .small()
            .keys("Ctrl+Y")
            .off(!work.can_go_on());
        let all = ui::button(
            t!("All steps"),
            does!([me] || { me.over(t!("All steps"), steps(&me)).await }),
        );
        let (other, sign) = if is_dark {
            (t!("See it in the light"), "sun")
        } else {
            (t!("See it in the dark"), "moon")
        };
        let turn = ui::button(
            other,
            does!([me] || { me.and(me.work().turn(!me.work().is_dark())).await }),
        );
        let point = ui::button(t!("Point at a part"), does!([me] || { me.points().await }));
        let finds = ui::button(
            t!("Find anything"),
            does!([me] || { me.over(t!("Find anything"), find(&me)).await }),
        );
        let save = ui::button(t!("Save…"), does!([me] || { me.go(Tab::Finish, None).await }));
        vec![
            is_over.then_some(back).into(),
            undo.into(),
            redo.into(),
            only_tab(all.icon("clock-arrow-left").small()),
            turn.icon(sign).small().into(),
            only_tab(point.icon("mouse-pointer-click").small()),
            only_tab(finds.icon("search").small().keys("Ctrl+F")),
            if self.0.tab.get() == Tab::Finish {
                Block::Nothing
            } else {
                only_tab(save.icon("save"))
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::{is_same, plain, with_colors, with_style};
    use crate::pages::begun::{begun, called};
    use crate::sdk::test::{Look, Page};
    use serde_json::Value as Json;

    fn red() -> crate::making::theme::Theme {
        with_colors(&plain(""), false, [("accent", Some("#c81e1e".into()))])
    }

    #[test]
    fn the_studio_opens_where_it_was_left() {
        let (window, page) = begun(Look::default(), None);
        assert_eq!(page.open_tab(), "Begin");
        page.tab("Files");
        assert_eq!(page.open_tab(), "Files");
        let again = window.place("studio");
        assert_eq!(again.open_tab(), "Files");
    }

    #[test]
    fn what_is_changed_with_glints_own_options_can_be_taken_back_and_had_again() {
        let (window, page) = begun(Look::default(), Some(Tab::Shapes));
        window.wear(&with_style(&plain(""), [("corners", Some(json!("round")))]), None);
        assert_eq!(window.at("/style/corners"), "round");
        page.press("Undo");
        assert_eq!(window.at("/style/corners"), Json::Null);
        page.press("Redo");
        assert_eq!(window.at("/style/corners"), "round");
    }

    #[test]
    fn all_steps_are_there_and_each_can_be_had_again() {
        let (window, page) = begun(Look::default(), Some(Tab::Colors));
        window.wear(&red(), None);
        let harbor = called("Harbor", &with_style(&plain(""), [("corners", Some(json!("round")))]));
        window.wear(&harbor, None);
        page.press("All steps");
        assert_eq!(page.titles(), ["Harbor", "Colors", "As it was"]);
        page.list("steps").tick(1);
        assert_eq!(window.at("/style/light/accent"), "#c81e1e");
        page.press("Back");
        assert_eq!(page.open_tab(), "Colors");
    }

    #[test]
    fn the_other_side_is_seen_and_stays_when_something_is_taken_back() {
        let (window, page) = begun(Look::default(), Some(Tab::Colors));
        page.press("See it in the dark");
        assert!(window.is_dark());
        window.wear(&red(), None);
        page.press("Undo");
        assert!(window.is_dark());
        page.press("See it in the light");
        assert!(!window.is_dark());
    }

    #[test]
    fn a_glint_that_goes_with_windows_still_does_so_after_its_other_side_was_seen() {
        let mut theme = red();
        theme.insert("mode".into(), json!("system"));
        let (window, page) = begun(Look::of(theme), Some(Tab::Colors));
        page.press("See it in the dark");
        assert_eq!(window.at("/mode"), Json::Null);
        assert!(window.is_dark());
        page.press("See it in the light");
        assert_eq!(window.at("/mode"), "system");
    }

    #[test]
    fn the_look_before_a_theme_for_the_dark_comes_back_as_it_was_with_what_is_behind_the_window() {
        let mut theme = red();
        theme.insert("backdrop".into(), json!("mica"));
        let (window, page) = begun(Look::of(theme), Some(Tab::Files));
        let mut harbor = called("Harbor", &with_style(&red(), [("corners", Some(json!("round")))]));
        harbor.insert("backdrop".into(), json!("solid"));
        harbor.insert("mode".into(), json!("dark"));
        window.wear(&harbor, Some(true));
        page.press("Undo");
        assert!(!window.is_dark());
        assert_eq!(window.at("/backdrop"), "mica");
    }
    #[test]
    fn what_changes_nothing_is_no_step() {
        let (_window, page) = begun(Look::default(), Some(Tab::Colors));
        page.press("Swap their colors");
        assert!(!page.can("Undo"));
    }

    /// The names of Glint's own controls on the page.
    fn rows(page: &Page) -> Json {
        let blocks = page.blocks().into_iter();
        let mut rows = blocks.map(|block| block["rows"].clone()).filter(Json::is_array);
        rows.next().unwrap_or_default()
    }

    #[test]
    fn a_part_of_the_window_that_is_pressed_shows_its_options() {
        let look = Look {
            points: vec![
                Json::Null,
                json!({ "label": "Tabs", "options": ["corners-tabs", "tabs"] }),
            ],
            ..Look::default()
        };
        let (_window, page) = begun(look, Some(Tab::Files));
        page.press("Point at a part");
        assert_eq!(page.open_tab(), "Files");
        page.press("Point at a part");
        assert_eq!(page.title(), "Tabs");
        assert_eq!(rows(&page), json!(["corners-tabs", "tabs"]));
    }

    #[test]
    fn options_effects_drawings_and_pages_are_found_by_a_word() {
        let option = |id: &str, label: &str, section: &str| {
            json!({
                "id": id,
                "label": label,
                "hint": "",
                "section": section.to_lowercase(),
                "sectionLabel": section,
                "of": ["square", "round"],
            })
        };
        let look = Look {
            options: vec![
                option("sheet", "What the files lie on", "Surfaces"),
                option("corners", "Corners", "Corners"),
            ],
            ..Look::default()
        };
        let (window, page) = begun(look, Some(Tab::Files));
        let search = |text: &str| {
            page.press("Find anything");
            page.fill("What it is about", text);
        };
        search("corner");
        assert_eq!(rows(&page), json!(["corners"]));
        page.fill("What it is about", "nothing like it");
        assert_eq!(page.texts(), ["Nothing matches that"]);
        page.press("Back");

        search("neon");
        page.list("effects").open(0);
        assert_eq!(page.open_tab(), "Effects");
        assert!(!is_same(&window.theme(), &plain("")));

        search("fireflies");
        page.list("drawings").open(0);
        assert_eq!(window.at("/style/scene"), "own");
        page.press("Back");
        assert_eq!(page.open_tab(), "Background");

        search("stickers");
        page.press("Stickers");
        assert_eq!(page.open_tab(), "Stickers");
    }
}
