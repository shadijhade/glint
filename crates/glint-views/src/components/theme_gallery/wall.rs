//! The wall: the themes' posters, as large as there is room for, round one that hangs open. What isn't asked for
//! leaves, and those that stay grow into its room.

use super::poster::{OPENED, Opening, ROUND, Why};
use super::works::Work;
use super::yours::Kind;
use super::{Gallery, PAD, Section, TITLE_HIGH};
use crate::components::miniature::Held;
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{i18n, t};
use glint_model::style::{Hung, Place, Toward, Wall as Room};
use gpui_kit::accesskit::Live;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// The room over the first row and under the last, in which the keyboard's ring is seen.
const RING: f32 = 4.;
/// The room between two posters.
const GAP: f32 = 8.;
/// How far beyond what is seen posters are drawn, so that none is missing while it scrolls.
const BEYOND: f32 = 240.;
/// How many places there are for the themes that are on their way.
const PLACES: usize = 17;
/// How many posters are drawn for the first time in one frame.
const AT_ONCE: usize = 3;
/// How much smaller than it is a poster comes.
const COMES_FROM: f32 = 0.92;

/// Where each of what hangs is, by what it is known by.
type Places = HashMap<SharedString, Place>;

/// What the wall remembers from one frame to the next.
#[derive(Default)]
pub(super) struct Wall {
    pub(super) scroll: ScrollHandle,
    /// What it goes to once it is drawn.
    wanted: Option<SharedString>,
    /// What hung when it was drawn last, in the order it is read, and where.
    hung: Vec<(Work, Why, Place)>,
    places: Places,
    /// Where they hung before, and since when they are on their way.
    from: Option<(Places, Instant)>,
    /// How large the wall was.
    room: Option<Size<Pixels>>,
    /// Where the line is in the open one between the day and the night, as a part of its width.
    pub(super) line: Option<f32>,
    /// What the posters in sight are made of, by what they are known by and whether they are in the dark. It is all
    /// there when one comes back to the wall from a room.
    held: HashMap<(SharedString, bool), Held>,
}

/// What hangs on the wall.
#[derive(Default)]
pub(super) struct Hanging {
    pub(super) open: Option<(Work, Opening)>,
    pub(super) others: Vec<(Work, Why)>,
}

/// One of what hangs in sight, in the frame that is drawn.
struct Seen<'a> {
    work: &'a Work,
    why: Why,
    /// What the one that hangs open says of itself.
    opening: Option<Opening>,
    /// Where it is now on its way to its place, and how much of it is there already.
    place: Place,
    part: f32,
}

impl Wall {
    /// Something else is asked for: what is found is seen from its first on.
    pub(super) fn again(&mut self) {
        self.wanted = None;
        self.scroll.set_offset(Point::default());
    }

    /// Scrolls to what is called `key` once the wall is there again. By then the window may be larger, and other things
    /// hang there.
    pub(super) fn goes_to(&mut self, key: SharedString) {
        self.wanted = Some(key);
    }

    /// What the poster called `key` is made of.
    pub(super) fn held(&mut self, key: SharedString, dark: bool) -> Held {
        self.held.entry((key, dark)).or_default().clone()
    }

    /// Whether the poster called `key` was drawn before.
    fn has_drawn(&self, key: &SharedString) -> bool {
        [false, true]
            .iter()
            .any(|dark| self.held.contains_key(&(key.clone(), *dark)))
    }

    /// How many posters are kept drawn.
    #[cfg(test)]
    pub(super) fn drawn(&self) -> usize {
        self.held.len()
    }

    /// Lets go of what the posters are made of, but for those called `seen`.
    fn let_go_but<'a>(&mut self, seen: impl Iterator<Item = &'a SharedString>) {
        let seen: HashSet<&SharedString> = seen.collect();
        self.held.retain(|(key, _), _| seen.contains(key));
    }

    /// What hangs there, and why.
    pub(super) fn hung(&self, key: &SharedString) -> Option<(Work, Why)> {
        let (work, why, _) = self.hung.iter().find(|(work, _, _)| work.key() == *key)?;
        Some((work.clone(), *why))
    }

    /// What is next to what is called `key` on that side, or the first where nothing is.
    fn next(&self, key: Option<&SharedString>, toward: Toward) -> Option<SharedString> {
        let at = key.and_then(|key| self.hung.iter().find(|(work, _, _)| work.key() == *key));
        let Some((_, _, place)) = at else {
            return self.hung.first().map(|(work, _, _)| work.key());
        };
        let places: Vec<Place> = self.hung.iter().map(|(_, _, place)| *place).collect();
        let next = place.next(toward, &places)?;
        self.hung.get(next).map(|(work, _, _)| work.key())
    }

    /// What is about as far up or down from what is called `key` as is seen of the wall at once.
    fn a_page_on(&self, key: Option<&SharedString>, page: Page) -> Option<SharedString> {
        /// How much of what is seen that is: the row that was the last is still there after it.
        const PART: f32 = 0.85;
        let (from, room) = (self.places.get(key?)?, self.room?);
        let middle = |place: &Place| (place.x + place.wide / 2., place.y + place.high / 2.);
        let far = f32::from(room.height) * PART;
        let (x, y) = middle(from);
        let y = match page {
            Page::Up => y - far,
            Page::Down => y + far,
        };
        let from_there = |place: &Place| {
            let (to_x, to_y) = middle(place);
            (to_x - x).hypot(to_y - y)
        };
        let nearest = |one: &&(Work, Why, Place), other: &&(Work, Why, Place)| {
            from_there(&one.2).total_cmp(&from_there(&other.2))
        };
        self.hung.iter().min_by(nearest).map(|(work, _, _)| work.key())
    }

    /// Scrolls to what is called `key`.
    fn show(&self, key: &SharedString) {
        let (Some(place), Some(room)) = (self.places.get(key), self.room) else {
            return;
        };
        let at = self.scroll.offset();
        let (top, high) = (-f32::from(at.y), f32::from(room.height));
        let to = if place.y < top {
            place.y
        } else if place.y + place.high > top + high {
            place.y + place.high - high + RING
        } else {
            return;
        };
        self.scroll.set_offset(point(at.x, px(-to)));
    }

    /// Where each of the works called `keys` is now on its way to its place, and how much of it is there already. Says too
    /// whether any is still on its way. In a `room` of another size they are there at once.
    fn on_the_way(
        &mut self,
        keys: &[SharedString],
        places: &[Place],
        room: Size<Pixels>,
        now: Instant,
        still: bool,
    ) -> (Vec<(Place, f32)>, bool) {
        let over = theme::motion::MORPH.mul_f32(theme::motion::slowed()).as_secs_f32();
        let part = |began: Instant| now.saturating_duration_since(began).as_secs_f32() / over;
        let there = |from: &Option<(Places, Instant)>, key: &SharedString, to: Place| match from {
            Some((from, began)) => {
                let part = theme::motion::glide(part(*began));
                match from.get(key) {
                    Some(from) => (between(*from, to, part), 1.),
                    None => (within(to, (1. - COMES_FROM).mul_add(part, COMES_FROM)), part),
                }
            }
            None => (to, 1.),
        };
        let same = keys.len() == self.places.len()
            && keys
                .iter()
                .zip(places)
                .all(|(key, place)| self.places.get(key) == Some(place));
        if !same {
            let hung = self.room == Some(room) && !self.places.is_empty() && !still;
            self.from = hung.then(|| {
                let seen = self.places.iter();
                let seen = seen.map(|(key, place)| (key.clone(), there(&self.from, key, *place).0));
                let began = now.checked_sub(theme::motion::HEAD_START).unwrap_or(now);
                (seen.collect(), began)
            });
            self.places = keys.iter().cloned().zip(places.iter().copied()).collect();
        }
        self.room = Some(room);
        if self.from.as_ref().is_some_and(|(_, began)| still || part(*began) >= 1.) {
            self.from = None;
        }
        let all = keys
            .iter()
            .zip(places)
            .map(|(key, place)| there(&self.from, key, *place));
        (all.collect(), self.from.is_some())
    }
}

/// The place `part` of the way from one to the other.
fn between(from: Place, to: Place, part: f32) -> Place {
    let mix = |from: f32, to: f32| (to - from).mul_add(part, from);
    Place {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        wide: mix(from.wide, to.wide),
        high: mix(from.high, to.high),
    }
}

/// The middle of `place`, so much of it.
fn within(place: Place, part: f32) -> Place {
    let (wide, high) = (place.wide * part, place.high * part);
    Place {
        x: place.x + (place.wide - wide) / 2.,
        y: place.y + (place.high - high) / 2.,
        wide,
        high,
    }
}

/// A box at `place` on the wall, which is read from the right in Arabic.
fn put(place: Place) -> Div {
    let at = div().absolute().top(px(place.y)).w(px(place.wide)).h(px(place.high));
    if i18n::is_rtl() {
        at.right(px(place.x))
    } else {
        at.left(px(place.x))
    }
}

/// The `place` of a theme that is on its way.
fn blank(place: Place, t: &Tokens) -> Div {
    put(place).rounded(ROUND).bg(t.foreground.opacity(0.04))
}

impl Gallery {
    /// What hangs on the wall now.
    fn hanging(&self, cx: &App) -> Hanging {
        match self.section {
            Section::Community => self.community(),
            Section::Ideas => {
                let mut works = self.ideas.works.iter().cloned();
                Hanging {
                    open: works.next().map(|work| (work, Opening::Thought)),
                    others: works.map(|work| (work, Why::OneOfThem)).collect(),
                }
            }
            Section::Yours => self.yours(cx),
        }
    }

    /// The themes that hang on the wall now, in the order they are read in.
    pub(super) fn works(&self, cx: &App) -> Vec<Work> {
        let Hanging { open, others } = self.hanging(cx);
        let open = open.into_iter().map(|(work, opening)| (work, opening.why()));
        let themes = open.chain(others).filter(|(_, why)| *why != Why::Invites);
        themes.map(|(work, _)| work).collect()
    }

    /// The community's themes that were found, or all of them round the theme of the day. The last place is anybody's,
    /// and all of the wall where none was found. Nothing before there is a list.
    fn community(&self) -> Hanging {
        let themes = self.shelf.themes();
        if themes.is_empty() {
            return Hanging::default();
        }
        let open = self.sought.is_nothing().then(|| self.shelf.of_the_day(self.day, 1));
        let open = open.and_then(|open| open.first().copied());
        let others = self.found.iter().filter(|found| Some(found.nth) != open);
        let others = others.map(|found| {
            let why = found.looks.map_or(Why::OneOfThem, Why::Looks);
            (Work::listed(themes, found.nth), why)
        });
        let invites = self.invites.iter().cloned();
        if self.found.is_empty() {
            return Hanging {
                open: invites.map(|work| (work, Opening::Invites)).next(),
                others: Vec::new(),
            };
        }
        let last = invites.map(|work| (work, Why::Invites));
        Hanging {
            open: open.map(|nth| (Work::listed(themes, nth), Opening::OfTheDay)),
            others: others.chain(last).collect(),
        }
    }

    /// One step over the wall for an arrow key that points to that side.
    pub(super) fn step(&mut self, toward: Toward, cx: &mut Context<Self>) {
        // What is read first is at the right in Arabic.
        let toward = match toward {
            Toward::Start if i18n::is_rtl() => Toward::End,
            Toward::End if i18n::is_rtl() => Toward::Start,
            toward => toward,
        };
        if let Some(next) = self.wall.next(self.at.as_ref(), toward) {
            self.wall.show(&next);
            self.at = Some(next);
        }
        cx.notify();
    }

    /// Goes to the first or the last of what hangs for Home or End, and as far as is seen at once for Page Up or Page
    /// Down. Says whether `key` is one of them.
    pub(super) fn leaps(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let hung = &self.wall.hung;
        let to = match (key.key.as_str(), Page::of(key)) {
            _ if key.modifiers.modified() => return false,
            (_, Some(page)) => self.wall.a_page_on(self.at.as_ref(), page),
            ("home", None) => hung.first().map(|(work, _, _)| work.key()),
            ("end", None) => hung.last().map(|(work, _, _)| work.key()),
            _ => return false,
        };
        if let Some(to) = to {
            self.wall.show(&to);
            self.at = Some(to);
            cx.notify();
        }
        true
    }

    /// The wall.
    pub(super) fn wall(&mut self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Hanging { open, others } = self.hanging(cx);
        let seen = window.viewport_size();
        let over = self.words_high(window, cx);
        let room = size(
            seen.width - px(PAD * 2.),
            seen.height - TITLE_HIGH - over - super::foot::HIGH - px(RING * 2.),
        );
        if open.is_none() && others.is_empty() {
            self.wall.hung.clear();
            return self.bare(room, t, cx);
        }
        let opened = open.as_ref().map(|_| OPENED);
        let Hung {
            open: open_at,
            posters,
            high,
        } = Room {
            wide: f32::from(room.width).max(1.),
            high: f32::from(room.height).max(1.),
            gap: GAP,
        }
        .hang(others.len(), opened);
        let opening = open.as_ref().map(|(_, opening)| *opening);
        let works: Vec<(Work, Why)> = open
            .into_iter()
            .map(|(work, opening)| (work, opening.why()))
            .chain(others)
            .collect();
        let places: Vec<Place> = open_at.into_iter().chain(posters).collect();
        let keys: Vec<SharedString> = works.iter().map(|(work, _)| work.key()).collect();
        let now = cx.background_executor().now();
        let (there, moving) = self.wall.on_the_way(&keys, &places, room, now, cx.reduce_motion());
        if moving {
            window.request_animation_frame();
        }
        if let Some(wanted) = self.wall.wanted.take() {
            self.wall.show(&wanted);
        }
        self.wall.hung = works
            .iter()
            .zip(&places)
            .map(|((work, why), place)| (work.clone(), *why, *place))
            .collect();
        if self.at.as_ref().is_none_or(|at| !keys.contains(at)) {
            self.at = keys.first().cloned();
        }
        if self.over.as_ref().is_some_and(|over| !keys.contains(over)) {
            self.over = None;
        }
        // It may be lower than it was when it was scrolled so far.
        let most = (high - f32::from(room.height)).max(0.);
        let top = (-f32::from(self.wall.scroll.offset().y)).clamp(0., most);
        let in_sight =
            |place: &Place| place.y + place.high >= top - BEYOND && place.y <= top + f32::from(room.height) + BEYOND;
        let sighted = keys.iter().zip(&there).filter(|(_, (place, _))| in_sight(place));
        self.wall.let_go_but(sighted.map(|(key, _)| key));
        let seen = works.iter().zip(there).enumerate();
        let seen = seen.filter(|(_, (_, (place, _)))| in_sight(place));
        let seen: Vec<Seen<'_>> = seen
            .map(|(nth, ((work, why), (place, part)))| Seen {
                work,
                why: *why,
                opening: opening.filter(|_| nth == 0),
                place,
                part,
            })
            .collect();
        let hanging = self.in_sight(&seen, t, window, cx);
        let name = match self.section {
            Section::Community => t!("Community themes"),
            Section::Ideas => t!("Ideas"),
            Section::Yours => t!("Your themes"),
        };
        let wall = div()
            .id("gallery-wall")
            .role(Role::List)
            .aria_label(name)
            .size_full()
            .px(px(PAD))
            .py(px(RING))
            .overflow_y_scroll()
            .track_scroll(&self.wall.scroll)
            .child(div().relative().w_full().h(px(high)).children(hanging));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(wall)
            .when(high > f32::from(room.height) + 1., |wall| {
                wall.vertical_scrollbar(&self.wall.scroll)
            })
            .into_any_element()
    }

    /// All that is `seen`. No more than a few are drawn for the first time in one frame, so that no frame is late: the
    /// places of the others are bare until the next.
    fn in_sight(
        &mut self,
        seen: &[Seen<'_>],
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (mut hanging, mut last) = (Vec::new(), None);
        let (mut new, mut waits) = (0, false);
        for one in seen {
            let key = one.work.key();
            if !self.wall.has_drawn(&key) {
                if new == AT_ONCE {
                    waits = true;
                    hanging.push(blank(one.place, t).into_any_element());
                    continue;
                }
                new += 1;
            }
            let hung = match one.opening {
                Some(opening) => self.open_one(one.work, opening, one.place, t, window, cx),
                None => self.poster(one.work, one.why, one.place, t, window, cx),
            };
            let hung = arrives(
                widgets::id(&["gallery-comes", &key]),
                div().size_full().child(hung),
                Arrival::from(0., 10.).over(theme::motion::SLOW),
            );
            let at = put(one.place)
                .when(one.part < 1., |at| at.opacity(one.part))
                .child(hung)
                .into_any_element();
            // What is larger while it is pointed at lies over the others.
            if self.over.as_ref() == Some(&key) {
                last = Some(at);
            } else {
                hanging.push(at);
            }
        }
        if waits {
            window.request_animation_frame();
        }
        hanging.extend(last);
        hanging
    }

    /// What there is where nothing hangs: the places of the themes that are on their way, or why there are none.
    fn bare(&self, room: Size<Pixels>, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let comes = match self.section {
            Section::Community => self.asking,
            Section::Ideas => true,
            Section::Yours => false,
        };
        let words = match self.section {
            Section::Community if self.asking => t!("Getting the themes…"),
            Section::Community => match &self.failed {
                Some(_) => t!("The community's themes can't be reached"),
                None => t!("No themes are here yet"),
            },
            // For translators: Glint is making up themes.
            Section::Ideas => t!("Thinking of some…"),
            Section::Yours if !self.sought.typed.trim().is_empty() => t!("None of yours is called that"),
            Section::Yours => match self.kind {
                Kind::Favorites => t!("Press the heart of a theme, and it hangs here"),
                Kind::Worn => t!("Themes that you wore for a day or longer hang here"),
                Kind::All | Kind::Saved => t!("Make a look and save it, and it hangs here"),
            },
        };
        let why = self
            .failed
            .clone()
            .filter(|_| self.section == Section::Community && !comes);
        let again = why.is_some().then(|| {
            widgets::button("gallery-again", t!("Try again"), Some(IconName::RefreshCw))
                .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx)))
        });
        // What Glint thinks of needs no one else.
        let ideas = (self.section == Section::Community).then(|| {
            widgets::button("gallery-ideas", t!("See some ideas instead"), Some(IconName::Sparkles)).on_click(
                cx.listener(|this, _, window, cx| {
                    this.show(Section::Ideas, window, cx);
                    this.focus.focus(window, cx);
                }),
            )
        });
        let says = col()
            .id("gallery-bare")
            .role(Role::Status)
            .aria_live(Live::Polite)
            .aria_label(words.clone())
            .test_support()
            .items_center()
            .gap(space(3.))
            .max_w(space(100.))
            .children(comes.then(|| Spinner::new().color(t.muted_foreground)))
            .child(div().text_center().child(words))
            .children(why.map(|why| {
                div()
                    .text_center()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(why)
            }))
            .child(
                row_start()
                    .flex_wrap()
                    .justify_center()
                    .gap(space(2.))
                    .children(again)
                    .children(ideas),
            );
        let whole = div().relative().flex_1().min_h_0().w_full().overflow_hidden();
        if !comes {
            return whole
                .flex()
                .items_center()
                .justify_center()
                .px(space(8.))
                .child(says)
                .into_any_element();
        }
        let hung = Room {
            wide: f32::from(room.width).max(1.),
            high: f32::from(room.height).max(1.),
            gap: GAP,
        }
        .hang(PLACES, Some(OPENED));
        let open = hung.open.map(|place| {
            let place = blank(place, t).flex().items_center().justify_center();
            place.px(space(4.)).child(says)
        });
        let places = div()
            .relative()
            .size_full()
            .children(hung.posters.into_iter().map(|place| blank(place, t)))
            .children(open);
        whole.px(px(PAD)).py(px(RING)).child(places).into_any_element()
    }
}
