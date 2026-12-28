//! A theme's own room: the stage ([`super::stage`]), and beside it in the plain what there is to know of the theme
//! ([`super::tells`]) and to do with it. Each of its parts can stay as it is now, or be another theme's.

use super::changes::Told;
use super::mix::Mix;
use super::stage::{Choice, Line, Seen, seconds};
use super::works::Work;
use super::yours::look_now;
use super::{Gallery, GalleryEvent, TITLE_HIGH};
use crate::art::Clock;
use crate::components::miniature::Files;
use crate::components::settings::widgets;
use crate::components::style::has_studio;
use crate::components::style::keep::{self, called};
use crate::components::style::saving::Saving;
use crate::i18n::{self, Separator};
use crate::kit::page_scroll;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{persistence, state, t};
use glint_model::format::format_day_text;
use glint_model::style::{Part, Shelf, ThemeFile};
use gpui_kit::accesskit::Live;
use std::rc::Rc;
use std::time::Instant;

/// How wide the panel is, and how wide the window that has room for it beside the stage, in rems.
const PANEL: f32 = 21.;
const WIDE: f32 = 56.;
/// The room at the panel's sides, in units of [`space`].
pub(super) const PAD: f32 = 5.;
/// How many themes are shown that are like it.
const LIKE: usize = 6;

/// A theme's own room.
pub(super) struct Room {
    /// What hung beside it, in the order it is read, and which of them one is at.
    works: Vec<Work>,
    at: usize,
    /// What is taken of it, and the theme it is with that, where it isn't all of it.
    pub(super) mix: Mix,
    mixed: Option<Work>,
    /// The part whose words and others are seen.
    pub(super) opened: Option<Part>,
    pub(super) files: Files,
    pub(super) seen: Seen,
    /// The window as it is now stands beside the one with the theme.
    pub(super) beside: bool,
    pub(super) line: Line,
    /// The side one came from: 1 from what is before it, -1 from what is after it, and 0 from the wall.
    pub(super) came: f32,
    /// Since when its weather moves.
    began: Instant,
    pub(super) scroll: ScrollHandle,
    /// What it says of its parts, in the mode that is seen.
    pub(super) told: Option<(bool, Rc<[Told]>)>,
    /// The themes that are like it.
    pub(super) alike: Vec<Work>,
    /// What the look there is now is saved with.
    pub(super) saving: Option<Entity<Saving>>,
}

impl Room {
    fn new(works: Vec<Work>, at: usize, now: Instant) -> Self {
        Self {
            works,
            at,
            mix: Mix::default(),
            mixed: None,
            opened: None,
            files: Files::List,
            seen: Seen::default(),
            beside: false,
            line: Line::default(),
            came: 0.,
            began: now,
            scroll: ScrollHandle::new(),
            told: None,
            alike: Vec::new(),
            saving: None,
        }
    }

    /// Has each theme as it is now: the community's as they are `there`, and those saved here as they are among the
    /// `saved`. The look there is now is `look`, where that is given. One that is saved here no more isn't beside the
    /// theme any more. Where that is the theme itself nothing is changed, and this says so.
    fn renew(&mut self, there: &Shelf, saved: &[ThemeFile], look: Option<&Work>) -> bool {
        let now = |work: &Work| {
            if work.is_worn() {
                Some(look.unwrap_or(work).clone())
            } else if let Some(name) = work.saved_name() {
                let called = saved.iter().find(|theme| theme.is_named(name));
                // It has another name by now where it was sent under that.
                let renamed = || saved.iter().find(|theme| theme.looks_like(work.theme()));
                called.or_else(renamed).map(Work::saved)
            } else {
                let nth = there.place(work.file());
                Some(nth.map_or_else(|| work.clone(), |nth| Work::listed(there.themes(), nth)))
            }
        };
        if self.own().and_then(now).is_none() {
            return false;
        }
        let before = &self.works[..self.at];
        self.at = before.iter().filter_map(now).count();
        self.works = self.works.iter().filter_map(now).collect();
        self.alike = self.alike.iter().filter_map(now).collect();
        for other in self.mix.others_mut() {
            if let Some(now) = now(other) {
                *other = now;
            }
        }
        true
    }

    /// The theme as it was made.
    pub(super) fn own(&self) -> Option<&Work> {
        self.works.get(self.at)
    }

    /// It with what was chosen of it.
    pub(super) fn work(&self) -> Option<&Work> {
        self.mixed.as_ref().or_else(|| self.own())
    }

    /// What the theme is known by. A mix of it is the same one.
    pub(super) fn key(&self) -> SharedString {
        self.own().map(Work::key).unwrap_or_default()
    }

    /// What time it is in its weather, which stands still while the window isn't in front.
    pub(super) fn clock(&self, window: &Window, cx: &App) -> Clock {
        let since = cx.background_executor().now().saturating_duration_since(self.began);
        Clock {
            passed: seconds(since),
            runs: window.is_window_active(),
        }
    }

    /// Whether there is something in it to write in.
    pub(super) fn has_boxes(&self) -> bool {
        self.own().is_some_and(Work::is_worn)
    }

    pub(super) fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Files(files) => self.files = files,
            Choice::Seen(seen) => self.seen = seen,
        }
    }

    /// The place of the theme that is known by `key`, or that the one called so was mixed of.
    fn place(&self, key: &str) -> Option<usize> {
        let key = Work::unmixed(key);
        self.works.iter().position(|work| work.key() == key)
    }

    /// Goes to the place `at`, and says from which side one came to it.
    fn go(&mut self, at: usize, on: bool) {
        self.at = at;
        self.came = if on == i18n::is_rtl() { -1. } else { 1. };
    }
}

impl Gallery {
    /// Goes into the room of `work`, with what hangs beside it a step away.
    pub(super) fn enter(&mut self, work: &Work, window: &mut Window, cx: &mut Context<Self>) {
        let key = work.key();
        let mut works = self.works(cx);
        let at = works.iter().position(|hung| hung.key() == key).unwrap_or_else(|| {
            works.insert(0, work.clone());
            0
        });
        self.room = Some(Room::new(works, at, cx.background_executor().now()));
        (self.at, self.over, self.begins) = (Some(key), None, None);
        self.presses.begin_anew();
        self.arrive(window, cx);
        self.focus.focus(window, cx);
    }

    /// Back to the wall, with the keyboard on the theme. Says whether one was in a room.
    pub(super) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was_in_one = self.close_room(cx);
        if was_in_one {
            self.focus.focus(window, cx);
        }
        was_in_one
    }

    /// The wall is there again, at the theme whose room one was in. Says whether one was in any.
    fn close_room(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(room) = self.room.take() else {
            return false;
        };
        let key = room.key();
        self.more.close();
        self.wall.goes_to(key.clone());
        (self.at, self.doing) = (Some(key), None);
        self.presses.begin_anew();
        cx.notify();
        true
    }

    /// One is before another theme: all of it is seen, and what goes with it.
    fn arrive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doing = None;
        let Some(room) = &mut self.room else {
            return;
        };
        (room.mix, room.mixed, room.told) = (Mix::default(), None, None);
        let Some(own) = room.own().cloned() else {
            return;
        };
        if own.is_worn() && room.saving.is_none() {
            room.saving = Some(cx.new(|cx| Saving::new(window, cx)));
        }
        // The list may be another by now than the one it hung there from.
        let place = self.shelf.place(own.file());
        let alike = place.map(|nth| self.shelf.like(nth, LIKE)).unwrap_or_default();
        let themes = self.shelf.themes();
        room.alike = alike.into_iter().map(|nth| Work::listed(themes, nth)).collect();
        cx.notify();
    }

    /// One step to the theme before it, or to the one after.
    pub(super) fn walk(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = self.room.as_mut().filter(|room| room.works.len() > 1) else {
            return;
        };
        let many = room.works.len();
        let to = if on { room.at + 1 } else { room.at + many - 1 };
        room.go(to % many, on);
        self.arrive(window, cx);
    }

    /// Goes to `work`, which is put after the one there is where it didn't hang beside it.
    pub(super) fn go_to(&mut self, work: &Work, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = &mut self.room else {
            return;
        };
        let before = room.at;
        let to = room.place(&work.key()).unwrap_or_else(|| {
            room.works.insert(before + 1, work.clone());
            before + 1
        });
        room.go(to, to > before);
        room.scroll.set_offset(Point::default());
        self.presses.begin_anew();
        self.arrive(window, cx);
        self.focus.focus(window, cx);
    }

    /// The gallery has the window again after the theme called `key` was tried: one is before that theme, where one was
    /// in a room before.
    pub(super) fn back_in_room(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = &mut self.room else {
            return;
        };
        if let Some(at) = room.place(key).filter(|at| *at != room.at) {
            (room.at, room.came) = (at, 0.);
            self.arrive(window, cx);
        }
    }

    /// Moves what the panel says up or down.
    pub(super) fn scroll_room(&self, down: bool, cx: &mut Context<Self>) {
        /// How far, in units of [`space`].
        const STEP: f32 = 16.;
        if let Some(room) = &self.room {
            let (at, most) = (room.scroll.offset(), room.scroll.max_offset());
            let by = space(STEP).to_pixels(theme::rem_size(cx));
            let to = if down { at.y - by } else { at.y + by };
            room.scroll.set_offset(point(at.x, to.clamp(-most.y, px(0.))));
            cx.notify();
        }
    }

    /// Moves what the panel says for a key that goes up or down, whatever in the room has the keyboard. Says whether
    /// `key` is one.
    pub(super) fn scrolls_room(&self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(room) = self.room.as_ref().filter(|_| !key.modifiers.modified()) else {
            return false;
        };
        let to = |y: Pixels| room.scroll.set_offset(point(room.scroll.offset().x, y));
        match (key.key.as_str(), Page::of(key)) {
            ("up", _) => self.scroll_room(false, cx),
            ("down", _) => self.scroll_room(true, cx),
            ("home", _) => to(px(0.)),
            ("end", _) => to(-room.scroll.max_offset().y),
            (_, Some(page)) => {
                if !page_scroll(&room.scroll, page) {
                    return true;
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Has the room's themes as they are now, after another list came or the settings changed. A look that is only
    /// tried on isn't the one there is now, which is as it was meanwhile.
    pub(super) fn renew_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = &mut self.room else {
            return;
        };
        let is_seen = persistence::held_look(cx).is_none();
        let look = is_seen.then(|| Work::worn(look_now(self.shelf.themes(), cx)));
        let before = room.own().cloned();
        if !room.renew(&self.shelf, &state::settings(cx).themes, look.as_ref()) {
            // Somebody deleted it elsewhere. What had the keyboard in its room is gone too.
            let had_keyboard = self.focus.contains_focused(window, cx);
            self.close_room(cx);
            if had_keyboard && !self.search.focus_handle(cx).is_focused(window) {
                self.focus.focus(window, cx);
            }
            return;
        }
        // What is said of it is over all there is to press, and what a look is saved with is said of it from then on.
        if let (Some(before), Some(now)) = (before, room.own())
            && !says_the_same(before.theme(), now.theme())
        {
            self.presses.begin_anew();
        }
        self.mix_again(cx);
    }

    /// Mixes the theme again: what is chosen of it is another, or what it is mixed with.
    pub(super) fn mix_again(&mut self, cx: &mut Context<Self>) {
        let Some(room) = &mut self.room else {
            return;
        };
        room.told = None;
        let Some(own) = room.own().cloned() else {
            return;
        };
        self.mixes += 1;
        room.mixed = (!room.mix.is_all()).then(|| {
            let now = ThemeFile::of(state::settings(cx), "");
            let made = room.mix.made(&self.looks.theme(&own), &now, &self.looks);
            Work::mixed(made, self.mixes, &own)
        });
        cx.notify();
    }

    pub(super) fn change_mix(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Mix)) {
        self.doing = None;
        if let Some(room) = &mut self.room {
            change(&mut room.mix);
        }
        self.mix_again(cx);
    }

    /// Puts what is seen in the room on the window itself. The look there is now goes to the Studio.
    pub(super) fn try_on_from_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_seen = self.room.as_ref().and_then(Room::work).is_some_and(Work::is_worn);
        if is_seen {
            cx.emit(GalleryEvent::Studio);
        } else {
            self.try_on_what_is_seen(window, cx);
        }
    }

    /// [`Self::try_on_from_room`] for another look than the one there is now. A mix is saved once it is kept, so it has
    /// the drawings of the themes it is of from the start.
    pub(super) fn try_on_what_is_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.room.as_ref().and_then(|room| room.mixed.clone()) {
            Some(mixed) => self.once_whole(mixed, window, cx, Self::tries_what_is_seen),
            None => self.tries_what_is_seen(window, cx),
        }
    }

    fn tries_what_is_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = &self.room else {
            return;
        };
        let mut works = room.works.clone();
        if let (Some(place), Some(mixed)) = (works.get_mut(room.at), &room.mixed) {
            *place = mixed.clone();
        }
        // What one looks at is what is put on.
        let dark = match room.seen {
            Seen::Light => Some(false),
            Seen::Dark => Some(true),
            Seen::Both => None,
        };
        self.tries((works, room.at), dark, window, cx);
    }

    /// The room, under the bar with the way back.
    pub(super) fn room(&mut self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = &self.room else {
            return div().into_any_element();
        };
        let (Some(own), Some(work)) = (room.own().cloned(), room.work().cloned()) else {
            return div().into_any_element();
        };
        let (scroll, frame, view) = (room.scroll.clone(), frame(room), cx.entity_id());
        let others = Part::ALL.iter().filter_map(|part| room.mix.from(*part).cloned());
        let needed: Vec<Work> = others.chain([own.clone()]).collect();
        for work in &needed {
            self.make_whole(work, window, cx);
        }
        let (seen, rem) = (window.viewport_size(), window.rem_size());
        let high = (seen.height - TITLE_HIGH).max(px(0.));
        let panel = rems(PANEL).to_pixels(rem);
        let is_beside = seen.width >= rems(WIDE).to_pixels(rem);
        let label = self.label(&own, &work, t, cx);
        let across = if is_beside { panel } else { seen.width };
        let tells = self.tells(&own, across, t, window, cx);
        let list = div()
            .id("room-tells")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll);
        if !is_beside {
            let stage_high = (seen.width * 0.7).min((high * 0.6).max(high.min(px(300.))));
            let stage = self.stage(&work, size(seen.width, stage_high), t, window, cx);
            return frame
                .relative()
                .w_full()
                .h(high)
                .child(follows_keyboard(
                    &scroll,
                    view,
                    list.child(stage).child(label).child(tells),
                ))
                .vertical_scrollbar(&scroll)
                .into_any_element();
        }
        let stage = self.stage(&work, size(seen.width - panel, high), t, window, cx);
        let list = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(follows_keyboard(&scroll, view, list.child(tells)))
            .vertical_scrollbar(&scroll);
        let panel = col()
            .id("room-panel")
            .flex_none()
            .w(panel)
            .h(high)
            .bg(t.chrome)
            .child(label)
            .child(list);
        let from = if i18n::is_rtl() { -36. } else { 36. };
        let panel = arrives(
            "room-panel-in",
            panel,
            Arrival::from(from, 0.).over(theme::motion::SLOW),
        );
        let both = row_start().size_full().items_start().child(stage).child(panel);
        frame.w_full().h(high).child(both).into_any_element()
    }

    /// The way to the theme before this one and to the one after it.
    fn steps(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let room = self.room.as_ref().filter(|room| room.works.len() > 1)?;
        let step = |id: &'static str, sign: IconName, name: SharedString, on: bool| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(sign)
                .tooltip(name.clone())
                .accessibility_label(name)
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.walk(on, window, cx);
                    // By the keyboard one goes on with the same button.
                    if !event.is_keyboard() {
                        this.focus.focus(window, cx);
                    }
                }))
        };
        let steps = row_start()
            .flex_none()
            .gap(space(0.5))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(step("room-before", back_icon(), t!("The previous theme"), false))
            .child(t!("{n} of {total}", n = room.at + 1, total = room.works.len()))
            .child(step("room-after", forward_icon(), t!("The next theme"), true));
        Some(steps.into_any_element())
    }

    /// What the theme is called, who made it, and what there is to do with it. `own` is as it was made, and `work` as it is
    /// seen.
    fn label(&self, own: &Work, work: &Work, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let theme = own.theme();
        let name = called(theme);
        let by = (!theme.author.is_empty()).then(|| t!("by {author}", author = isolate(theme.author.clone())));
        let added = own
            .entry()
            .map(|listed| format_day_text(&listed.added, i18n::language()));
        let added = added
            .filter(|date| !date.is_empty())
            // For translators: when a theme came to the community's list, after who made it: "by Ada · added Oct 3, 2026".
            .map(|date| t!("added {date}", date = isolate(date)));
        let facts: Vec<SharedString> = by.into_iter().chain(added).collect();
        let said = SharedString::from(i18n::join(&facts, Separator::Dot));
        let downloads = own.downloads();
        let spoken: Vec<&str> = [name.as_ref(), said.as_ref(), downloads.as_deref().unwrap_or_default()]
            .into_iter()
            .filter(|words| !words.is_empty())
            .collect();
        let spoken = i18n::join(&spoken, Separator::Comma);
        let small = |text: SharedString| {
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(text)
        };
        let name = div()
            .id("room-name")
            .role(Role::Status)
            .aria_live(Live::Polite)
            .aria_label(crate::kit::spoken(spoken))
            .test_support()
            .flex_1()
            .min_w_0()
            .text_size(rems(1.375))
            .line_height(relative(1.2))
            .font_weight(FontWeight::SEMIBOLD)
            .child(name);
        let steps = self.steps(t, cx);
        col()
            .flex_none()
            .w_full()
            .px(space(PAD))
            .pt(space(4.))
            .pb(space(4.))
            .gap(space(1.))
            .child(
                row_start()
                    .w_full()
                    .items_start()
                    .gap(space(2.))
                    .child(name)
                    .children(steps),
            )
            .children((!facts.is_empty()).then(|| small(said)))
            .children(downloads.map(small))
            .children((!theme.about.is_empty()).then(|| div().pt(space(1.)).child(isolate(theme.about.clone()))))
            .child(self.acts(own, work, t, cx))
            .into_any_element()
    }

    /// What there is to do with it.
    fn acts(&self, own: &Work, work: &Work, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let is_mixed = self.room.as_ref().is_some_and(|room| room.mixed.is_some());
        let act = if own.is_worn() && !is_mixed {
            let label = t!("Change it in the Studio");
            widgets::primary_button("room-try", label, Some(IconName::Palette))
        } else if !self.looks.lacks(work) && self.looks.theme(work).is_on(state::settings(cx)) {
            widgets::button("room-try", t!("On now"), Some(IconName::Check)).disabled(true)
        } else {
            widgets::primary_button("room-try", t!("Try it on"), Some(IconName::Shirt))
        };
        let act = act
            .flex_1()
            .on_click(cx.listener(|this, _, window, cx| this.try_on_from_room(window, cx)));
        let like = (!own.file().is_empty()).then(|| {
            let (liked, name) = (own.clone(), self.like_words(own));
            Button::new("room-like")
                .outline()
                .small()
                .tooltip(name.clone())
                .accessibility_label(name)
                .child(self.heart(own, t))
                .on_click(cx.listener(move |this, _, _, cx| this.like(&liked, cx)))
        });
        // One that was only just mixed is saved before it is sent.
        let is_own = own.saved_name().is_some() && !is_mixed;
        let submit = (is_own && has_studio(cx)).then(|| {
            let (theme, name) = (own.theme().clone(), t!("Submit to the gallery"));
            Button::new("room-submit")
                .outline()
                .small()
                .icon(IconName::Share2)
                .tooltip(name.clone())
                .accessibility_label(name)
                .on_click(move |_, window, cx| keep::share(&theme, window, cx))
        });
        let asked = if is_mixed { work.clone() } else { own.clone() };
        let more = Button::new("room-more")
            .outline()
            .small()
            .icon(IconName::Ellipsis)
            .tooltip(t!("More"))
            .accessibility_label(t!("More"))
            .on_click(cx.listener(move |this, _, window, cx| this.show_more(&asked, window, cx)));
        let more = div().relative().flex_none().child(more).child(self.more.place());
        row_start()
            .w_full()
            .pt(space(2.5))
            .gap(space(1.5))
            .child(act)
            .children(like)
            .children(submit)
            .child(more)
            .into_any_element()
    }
}

/// Whether two themes are called the same, and say the same of themselves.
fn says_the_same(one: &ThemeFile, other: &ThemeFile) -> bool {
    (&one.name, &one.author, &one.about, &one.tags) == (&other.name, &other.author, &other.about, &other.tags)
}

/// What the `room` is in. A press in it leaves the keyboard where it is, so that the arrow keys go on to the next
/// theme, unless there is something to write in it.
fn frame(room: &Room) -> Div {
    div().when(!room.has_boxes(), |frame| {
        frame.capture_any_mouse_down(|_, window, _| window.prevent_default())
    })
}
