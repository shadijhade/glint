//! The gallery of themes: the community's, those that Glint thinks up itself, and the ones that are kept here. It has
//! all of the window, over the files, and all round the themes it is plain: whatever is on, they hang on the same quiet
//! wall.
//!
//! Opening it asks for the community's list, and that is all that is ever asked for or said about the person. The list
//! that was there the last time is shown meanwhile, and without a connection.

mod changes;
mod door;
mod foot;
mod ideas;
mod menu;
mod mix;
mod plain;
mod poster;
mod presses;
mod proof;
mod room;
mod stage;
mod tells;
#[cfg(test)]
mod tests;
mod title;
mod trial;
mod wall;
mod whole;
mod words;
mod works;
mod yours;

use crate::components::menus::Dropdown;
use crate::components::preview::Cover;
use crate::components::settings::{Backend, app_backend};
use crate::components::style::keep::Kept;
use crate::components::tab_strip::menu::Popup;
use crate::dialogs::hand_over;
use crate::kit::prelude::*;
use crate::theme;
use crate::{actions, i18n, persistence, state, t};
use glint_model::format;
use glint_model::style::{Found, Listed, Offers, Order, Shelf, Sought, Toward};
use ideas::Ideas;
use plain::Plain;
use poster::Why;
use room::Room;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use wall::Wall;
use whole::Waits;
use works::{Looks, Work};
use yours::Kind;

pub use door::{Door, way_back};
pub(crate) use poster::{ROUND, halves};
pub use presses::Presses;
pub use trial::{Trial, TrialEvent};

actions!(
    glint_theme_gallery,
    [
        /// Escape: one step back.
        Back,
        /// Ctrl+F and F3: the box that finds a theme.
        Find,
        /// The arrow keys: the next theme that way.
        ToStart,
        /// The next one toward the end of the line.
        ToEnd,
        /// The one above.
        Up,
        /// The one below.
        Down,
        /// Enter: the theme's own room.
        Open,
        /// Space: the theme on the window itself.
        TryOn,
        /// F5: asks for the list again.
        Again,
    ]
);

/// The gallery's key context, and what it is in too while the keyboard is on the wall: in the box and on a button the
/// arrows, Space and Enter are theirs.
const CONTEXT: &str = "ThemeGallery";
const WALL: &str = "ThemeGalleryWall";
/// How high the bar over it is: the window's own.
const TITLE_HIGH: Pixels = px(48.);
/// The room round what hangs.
const PAD: f32 = 16.;

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("escape", Back, Some(CONTEXT)),
        KeyBinding::new("alt-left", Back, Some(CONTEXT)),
        KeyBinding::new("ctrl-f", Find, Some(CONTEXT)),
        KeyBinding::new("f3", Find, Some(CONTEXT)),
        KeyBinding::new("f5", Again, Some(CONTEXT)),
        KeyBinding::new("left", ToStart, Some(WALL)),
        KeyBinding::new("right", ToEnd, Some(WALL)),
        KeyBinding::new("up", Up, Some(WALL)),
        KeyBinding::new("down", Down, Some(WALL)),
        KeyBinding::new("enter", Open, Some(WALL)),
        KeyBinding::new("space", TryOn, Some(WALL)),
    ]);
}

/// The theme in whose room the gallery that is opened just now begins, and the wall that hangs on.
#[derive(Default)]
struct Begins(Option<(Section, SharedString)>);

impl Global for Begins {}

/// Whether somebody is on the way to a theme in the gallery: one that is there already is opened anew, at that theme.
pub fn is_asked_for(cx: &App) -> bool {
    cx.try_global::<Begins>().is_some_and(|begins| begins.0.is_some())
}

/// Opens the gallery in the room of the theme that is known by `key`, on the wall of `section`, for a dialog over the
/// window.
fn opens_at(section: Section, key: SharedString, window: &mut Window, cx: &mut App) {
    cx.default_global::<Begins>().0 = Some((section, key));
    hand_over(Box::new(actions::OpenThemes), window, cx);
    // A window that has no gallery leaves it.
    cx.defer(|cx| cx.default_global::<Begins>().0 = None);
}

/// What the gallery tells the window.
#[derive(Clone, Debug)]
pub enum GalleryEvent {
    /// It is to go, and the keyboard to go back to the files.
    Closed,
    /// It gives way to the window, on which a theme is tried. It is there again after that.
    Tries(Entity<Trial>),
    /// The Studio is to open in its place, for the look there is.
    Studio,
}

/// Which of the walls is seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    /// What the community made.
    #[default]
    Community,
    /// What Glint thinks up.
    Ideas,
    /// The person's own.
    Yours,
}

/// The gallery.
pub struct Gallery {
    focus: FocusHandle,
    backend: Arc<dyn Backend>,
    plain: Plain,
    looks: Looks,
    shelf: Rc<Shelf>,
    /// The themes that answer what is sought, and what else can be asked for.
    found: Vec<Found>,
    offers: Offers,
    /// The list is on its way.
    asking: bool,
    /// Why it couldn't be had the last time.
    failed: Option<SharedString>,
    /// The themes whose drawings are on their way, and those whose couldn't be had.
    fetching: HashSet<SharedString>,
    without: HashSet<SharedString>,
    /// What was asked for and waits for drawings. It isn't done where one goes on to something else.
    doing: Option<Waits>,
    section: Section,
    sought: Sought,
    order: Order,
    /// Which of the person's own are seen.
    kind: Kind,
    ideas: Ideas,
    /// The poster at the end of the community's wall, which is anybody's.
    invites: Option<Work>,
    /// The files of the favorites.
    liked: Vec<String>,
    /// The day the gallery was open last: what was added later is new. Whether that is said of any of them.
    seen: String,
    marks_new: bool,
    search: Entity<InputState>,
    /// The row of words under the box, which stays while the keyboard is on one of them.
    words: FocusHandle,
    wall: Wall,
    /// The theme that has a room to itself, in the place of the wall.
    room: Option<Room>,
    /// Counts the mixes that were made in a room, each of which has a look of its own.
    mixes: usize,
    /// What is pressed under the bar.
    presses: Presses,
    /// What the keyboard is on, and what is pointed at.
    at: Option<SharedString>,
    over: Option<SharedString>,
    /// The menu of a poster, and those of two buttons: the one for the order, and the one for more in a room.
    popup: Option<Popup>,
    orders: Dropdown,
    more: Dropdown,
    /// The theme to begin at, until it is there.
    begins: Option<(Section, SharedString)>,
    /// The day it was opened, counted from the first of 1970: the theme of the day hangs by it.
    day: i64,
    /// Windows' previewers would be over all of it. None while the window is there for a theme that is tried on.
    covers: Option<Cover>,
    _heard: Vec<Subscription>,
}

impl EventEmitter<GalleryEvent> for Gallery {}

impl Focusable for Gallery {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Gallery {
    /// The gallery, with the keyboard.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with(app_backend(cx), window, cx)
    }

    /// [`Self::new`] over a given backend.
    pub(crate) fn with(backend: Arc<dyn Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search the themes")));
        let heard = vec![
            cx.subscribe_in(
                &search,
                window,
                |this, search, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.seek_typed(search.read(cx).value().to_string(), cx),
                    InputEvent::PressEnter { .. } => this.goes_to_the_first(window, cx),
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                },
            ),
            // The look there is now is another, or what is saved here.
            cx.observe_global_in::<state::UiState>(window, |this, window, cx| {
                this.looks.forget_here();
                this.renew_room(window, cx);
                cx.notify();
            }),
        ];
        let memory = persistence::theme_memory(cx);
        let mut this = Self {
            focus,
            backend,
            plain: Plain::default(),
            looks: Looks::default(),
            shelf: Rc::default(),
            found: Vec::new(),
            offers: Offers::default(),
            asking: false,
            failed: None,
            fetching: HashSet::new(),
            without: HashSet::new(),
            doing: None,
            section: Section::default(),
            sought: Sought::default(),
            order: Order::default(),
            kind: Kind::default(),
            ideas: Ideas::default(),
            invites: None,
            liked: memory.favorites,
            seen: memory.seen,
            marks_new: false,
            search,
            words: cx.focus_handle(),
            wall: Wall::default(),
            room: None,
            mixes: 0,
            presses: Presses::default(),
            at: None,
            over: None,
            popup: None,
            orders: Dropdown::default(),
            more: Dropdown::default(),
            begins: cx.default_global::<Begins>().0.take(),
            day: format::today(),
            covers: Some(Cover::new(cx)),
            _heard: heard,
        };
        this.invite(cx);
        if let Some(themes) = cx.try_global::<Kept>().and_then(|kept| kept.community.clone()) {
            this.hang(themes, window, cx);
        }
        this.begin(window, cx);
        this.ask(window, cx);
        this
    }

    /// Goes to the theme that was asked for before the gallery was open, once it hangs there.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((section, key)) = &self.begins else {
            return;
        };
        self.section = *section;
        if let Some(work) = self.works(cx).iter().find(|work| work.key() == *key) {
            self.enter(work, window, cx);
        }
    }

    /// Hangs `themes`, which are the community's from now on.
    fn hang(&mut self, themes: Rc<[Listed]>, window: &mut Window, cx: &mut Context<Self>) {
        cx.default_global::<Kept>().community = Some(themes.clone());
        // Where most of them are new it would say nothing of any.
        let new = themes.iter().filter(|listed| listed.added > self.seen).count();
        self.marks_new = !self.seen.is_empty() && new * 3 <= themes.len();
        // What is there now is new to nobody the next time.
        if let Some(last) = themes.iter().map(|listed| &listed.added).max().cloned() {
            persistence::change_theme_memory(cx, |memory| memory.seen = last);
        }
        self.looks.forget_changed(self.shelf.themes(), &themes);
        self.looks.forget_here();
        self.shelf = Rc::new(Shelf::of(themes, |word| i18n::translate(word).to_string()));
        if self.room.is_none() {
            // The posters are in other places then.
            self.presses.begin_anew();
        }
        self.renew_room(window, cx);
        self.look_again(cx);
        // What waits may lack the drawings of others now, or none.
        self.go_on(window, cx);
    }

    /// Asks for the community's list. Until it is here the last one hangs.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        (self.asking, self.failed) = (true, None);
        self.without.clear();
        let kept = self.shelf.themes().is_empty().then(|| self.backend.kept_themes());
        let answer = self.backend.community_themes();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(kept) = kept
                && let Ok(kept) = kept.await
                && !kept.themes.is_empty()
            {
                this.update_in(cx, |this, window, cx| {
                    this.hang(kept.themes.into(), window, cx);
                    this.begin(window, cx);
                })
                .ok();
            }
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.asking = false;
                match answer {
                    Ok(themes) if themes[..] != this.shelf.themes()[..] => this.hang(themes.into(), window, cx),
                    Ok(_) => {}
                    Err(error) => this.failed = Some(error.to_string().into()),
                }
                this.begin(window, cx);
                // It isn't in the list any more.
                this.begins = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Something else is asked for: the wall is seen from its first on, which is where the arrows go on from.
    fn starts_anew(&mut self) {
        self.at = None;
        self.wall.again();
    }

    /// Goes to the first that hangs on the wall.
    fn goes_to_the_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.starts_anew();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Looks for what is sought, which is something else than before.
    fn seek(&mut self, cx: &mut Context<Self>) {
        self.doing = None;
        self.starts_anew();
        self.look_again(cx);
    }

    /// Looks again for what is sought.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.found = self.shelf.found(&self.sought, self.order);
        self.offers = self.shelf.offers(&self.sought);
        self.invite(cx);
        self.think_if_other(cx);
        cx.notify();
    }

    /// The box that finds a theme has `typed` in it. What is found hangs on the wall.
    fn seek_typed(&mut self, typed: String, cx: &mut Context<Self>) {
        (self.room, self.begins) = (None, None);
        self.sought.typed = typed;
        self.seek(cx);
    }

    /// Shows another of the walls. In a room that is of the one it asks for, it is the way back to the theme there.
    fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.begins = None;
        if self.section == section && self.leave(window, cx) {
            return;
        }
        (self.room, self.doing) = (None, None);
        self.presses.begin_anew();
        if self.section != section {
            self.section = section;
            self.over = None;
            self.starts_anew();
            self.think_if_other(cx);
        }
        cx.notify();
    }

    /// One step back: what waits for drawings isn't done, then it is from a theme's room to the wall, then what is typed or
    /// chosen goes, and then the gallery.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_seeking = self.search.focus_handle(cx).is_focused(window) || self.words.contains_focused(window, cx);
        if self.doing.take().is_some() {
            cx.notify();
        } else if self.leave(window, cx) {
            // That was the step.
        } else if is_seeking || self.is_narrowed() {
            self.forget_sought(window, cx);
        } else {
            cx.emit(GalleryEvent::Closed);
        }
    }

    /// Whether something is typed or chosen that counts on the wall that is seen. On that of one's own it is what is
    /// typed alone, as nothing else can be chosen there.
    fn is_narrowed(&self) -> bool {
        if self.section == Section::Yours {
            !self.sought.typed.trim().is_empty()
        } else {
            !self.sought.is_nothing()
        }
    }

    /// The mode that only themes for it are seen of, on the wall there is.
    fn asked_mode(&self) -> Option<bool> {
        self.sought.dark.filter(|_| self.section != Section::Yours)
    }

    /// Nothing is typed or chosen any more, of what counts on this wall.
    fn forget_sought(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.section == Section::Yours {
            self.sought.typed.clear();
        } else {
            self.sought = Sought::default();
        }
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.focus.focus(window, cx);
        self.seek(cx);
    }

    fn find(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    /// A letter that is typed anywhere begins a search with it. The keys that go up and down go over what is seen.
    fn typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let is_on_the_wall = self.room.is_none() && self.focus.is_focused(window);
        if self.scrolls_room(key, cx) || is_on_the_wall && self.leaps(key, cx) {
            cx.stop_propagation();
            return;
        }
        let is_typing = self.search.focus_handle(cx).is_focused(window);
        if is_typing && key.key == "down" && !key.modifiers.modified() {
            self.goes_to_the_first(window, cx);
            cx.stop_propagation();
            return;
        }
        let letter = key.key_char.as_ref().filter(|letter| !letter.trim().is_empty());
        let Some(letter) = letter.filter(|_| !key.modifiers.control && !key.modifiers.alt && !key.modifiers.platform)
        else {
            return;
        };
        // What the look there is now is saved with has boxes of its own.
        let writes = self.room.as_ref().is_some_and(Room::has_boxes) && !self.focus.is_focused(window);
        if writes || is_typing {
            return;
        }
        // The box doesn't say what is put in it from outside.
        let begun = self.search.update(cx, |search, cx| {
            let begun = format!("{}{letter}", search.value());
            search.set_value(begun.clone(), window, cx);
            search.focus(window, cx);
            begun
        });
        self.seek_typed(begun, cx);
        cx.stop_propagation();
    }

    /// `work` was pressed, or Enter on it.
    fn press(&mut self, work: &Work, why: Why, window: &mut Window, cx: &mut Context<Self>) {
        self.at = Some(work.key());
        if why == Why::Invites {
            self.show(Section::Ideas, window, cx);
            self.focus.focus(window, cx);
        } else {
            self.enter(work, window, cx);
        }
    }

    /// Puts `work` on the window itself, with what hangs beside it an arrow key away.
    fn try_on(&mut self, work: &Work, window: &mut Window, cx: &mut Context<Self>) {
        let key = work.key();
        let mut works = self.works(cx);
        let at = works.iter().position(|hung| hung.key() == key).unwrap_or_else(|| {
            works.insert(0, work.clone());
            0
        });
        self.at = Some(key);
        self.tries((works, at), self.asked_mode(), window, cx);
    }

    /// Puts the one `at` that place of `works` on. What is made for both modes is in the one that `dark` says, where it
    /// does.
    fn tries(&mut self, works: (Vec<Work>, usize), dark: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        (self.covers, self.doing, self.popup) = (None, None, None);
        self.orders.close();
        self.more.close();
        let whole = self.looks.whole().clone();
        let trial = cx.new(|cx| Trial::new(self.backend.clone(), works, whole, dark, window, cx));
        cx.emit(GalleryEvent::Tries(trial));
    }

    /// The gallery has the window again, with the keyboard on the theme called `key`.
    pub fn is_back(&mut self, key: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = key {
            self.back_in_room(&key, window, cx);
            let key = SharedString::from(Work::unmixed(&key).to_owned());
            self.wall.goes_to(key.clone());
            self.at = Some(key);
        }
        self.presses.begin_anew();
        self.covers.get_or_insert_with(|| Cover::new(cx));
        self.over = None;
        self.liked = persistence::theme_memory(cx).favorites;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// An arrow key: over the wall to what is next that way, and in a room to the theme beside it, or up and down in
    /// what is said of it.
    fn arrow(&mut self, toward: Toward, window: &mut Window, cx: &mut Context<Self>) {
        match toward {
            _ if self.room.is_none() => self.step(toward, cx),
            Toward::Start => self.walk(i18n::is_rtl(), window, cx),
            Toward::End => self.walk(!i18n::is_rtl(), window, cx),
            Toward::Up => self.scroll_room(false, cx),
            Toward::Down => self.scroll_room(true, cx),
        }
    }

    /// Enter, or Space where it `tries`: on the wall the one goes into the theme's room and the other puts it on, and
    /// in the room both put it on.
    fn enter_key(&mut self, tries: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.room.is_some() {
            self.try_on_from_room(window, cx);
            return;
        }
        let Some((work, why)) = self.at.as_ref().and_then(|at| self.wall.hung(at)) else {
            return;
        };
        if tries && why != Why::Invites {
            self.try_on(&work, window, cx);
        } else {
            self.press(&work, why, window, cx);
        }
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.looks.begin(cx);
        let plain = self.plain.outfit(theme::is_dark(cx), cx);
        let popup = self.popup.as_ref().map(|popup| popup.element().into_any_element());
        let has_menu = popup.is_some() || self.orders.is_open() || self.more.is_open();
        let inside = theme::wearing(&plain, cx, |cx: &mut Context<Self>| {
            let t = theme::settled(cx).clone();
            col()
                .size_full()
                .bg(t.chrome)
                .text_color(t.foreground)
                .font_family(theme::ui_font(cx))
                .font_weight(plain.weight(FontWeight::NORMAL, cx))
                .text_size(theme::size::SM)
                .text_start()
                .child(self.title(&t, window, cx))
                .child({
                    let under = self.presses.on(col().flex_1().min_h_0().w_full());
                    if self.room.is_some() {
                        under.child(self.room(&t, window, cx))
                    } else {
                        under
                            // One on the wall itself takes the keyboard there, and the words go that were over it.
                            .on_any_mouse_down(cx.listener(|this, _, window, _| {
                                if !window.default_prevented() {
                                    this.presses.begin_anew();
                                }
                            }))
                            .children(self.words(&t, window, cx))
                            .child(self.wall(&t, window, cx))
                            .child(self.foot(&t, window, cx))
                    }
                })
        });
        div()
            .id("theme-gallery")
            .test_support()
            // A key that is bound here comes here first: a menu's own are left to it.
            .when(!has_menu, |gallery| {
                gallery.key_context(if self.focus.is_focused(window) {
                    "ThemeGallery ThemeGalleryWall"
                } else {
                    CONTEXT
                })
            })
            .track_focus(&self.focus)
            // The poster that the arrows are on is told as a part of it.
            .role(Role::Group)
            .aria_label(t!("Themes"))
            .size_full()
            .on_action(cx.listener(|this, _: &Back, window, cx| this.back(window, cx)))
            .on_action(cx.listener(|this, _: &Find, window, cx| this.find(window, cx)))
            .on_action(cx.listener(|this, _: &Again, window, cx| this.ask(window, cx)))
            .on_action(cx.listener(|this, _: &ToStart, window, cx| this.arrow(Toward::Start, window, cx)))
            .on_action(cx.listener(|this, _: &ToEnd, window, cx| this.arrow(Toward::End, window, cx)))
            .on_action(cx.listener(|this, _: &Up, window, cx| this.arrow(Toward::Up, window, cx)))
            .on_action(cx.listener(|this, _: &Down, window, cx| this.arrow(Toward::Down, window, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.enter_key(false, window, cx)))
            .on_action(cx.listener(|this, _: &TryOn, window, cx| this.enter_key(true, window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.typed(event, window, cx)))
            .child(inside)
            .children(popup)
            .children(self.orders.layer())
            .children(self.more.layer())
    }
}
