//! What Settings shows of the gallery: the look there is now, the themes that are saved here, and some of the
//! community's. A press of any of them opens the gallery right there.

use super::poster::{Opening, ROUND, open_words};
use super::works::{Looks, WORN, Work};
use super::yours::look_now;
use super::{Section, opens_at};
use crate::actions;
use crate::components::miniature::{Files, Miniature, SHAPE};
use crate::components::settings::{Backend, widgets};
use crate::components::style::keep::{self, Kept, title};
use crate::dialogs::hand_over;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{i18n, state, t};
use glint_model::format;
use glint_model::style::{Listed, Shelf};
use std::rc::Rc;
use std::sync::Arc;

/// How many posters stand beside each other, and how many on a page that is less wide than that, in rem.
const SEEN: usize = 5;
const FEW: usize = 3;
const WIDE: f32 = 31.;
/// How high a poster is, and how wide what it is a picture of.
const HIGH: Pixels = px(148.);
const POSTER: f32 = 230.;
/// How wide the window is that the look there is now is shown in, and how much of the row that has.
const WINDOW: f32 = 900.;
const PICTURE: f32 = 0.56;

/// The way from Settings into the gallery.
pub struct Door {
    looks: Looks,
    /// The community's themes, once they are known here, and those of them that are shown.
    themes: Rc<[Listed]>,
    shown: Vec<Work>,
    /// Who has the list that was there the last time, until it is asked for.
    unasked: Option<Arc<dyn Backend>>,
    /// That list is being read.
    reading: bool,
    _heard: Subscription,
}

impl Door {
    /// The way in, with the list of the community's that was there the last time: `backend` isn't asked for another,
    /// and for that one only when the page of themes is drawn.
    pub fn new(backend: &Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let mut door = Self {
            looks: Looks::default(),
            themes: Rc::default(),
            shown: Vec::new(),
            unasked: Some(backend.clone()),
            reading: false,
            _heard: cx.observe_global::<state::UiState>(|door, cx| {
                door.looks.forget_here();
                cx.notify();
            }),
        };
        if let Some(themes) = cx.try_global::<Kept>().and_then(|kept| kept.community.clone()) {
            door.unasked = None;
            door.show(themes);
        }
        door
    }

    /// Reads the list that was there the last time, the first time the page that shows it is drawn. Settings makes
    /// the door with all its pages, and reading the list is cleaning every drawing in it, on every processor: with
    /// 92 themes, opening Settings on another page took 750 ms of processor time and 31 MB, of which 20 stayed.
    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.unasked.take() else {
            return;
        };
        // The gallery was open meanwhile, and knows them.
        if let Some(themes) = cx.try_global::<Kept>().and_then(|kept| kept.community.clone()) {
            self.show(themes);
            return;
        }
        self.reading = true;
        let list = backend.kept_themes();
        cx.spawn(async move |this, cx| {
            let kept = list.await;
            this.update(cx, |door, cx| {
                door.reading = false;
                if let Ok(kept) = kept {
                    let themes: Rc<[Listed]> = kept.themes.into();
                    // The gallery knows them from the start then, and so what the look is called that is on.
                    let known = &mut cx.default_global::<Kept>().community;
                    if known.is_none() && !themes.is_empty() {
                        *known = Some(themes.clone());
                    }
                    door.show(themes);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether the list that was there the last time is still being read: what it has isn't known yet.
    #[must_use]
    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// As much room as the posters take, for while they aren't known: nothing under them moves when they come.
    #[must_use]
    pub fn room() -> AnyElement {
        row_start()
            .w_full()
            .p(space(3.))
            .child(div().h(HIGH))
            .into_any_element()
    }

    /// Shows some of `themes`: the theme of the day, and others of other colors.
    fn show(&mut self, themes: Rc<[Listed]>) {
        // The look there is now is known by the name of one of them, maybe.
        self.looks.forget_here();
        let known = Shelf::of(themes.clone(), |word| i18n::translate(word).to_string());
        let some = known.of_the_day(format::today(), SEEN);
        self.shown = some.into_iter().map(|nth| Work::listed(&themes, nth)).collect();
        self.themes = themes;
    }

    /// Opens the gallery where the look there is now is saved and shared. One that is only tried on is kept with that.
    pub fn saves(window: &mut Window, cx: &mut App) {
        keep::settle(cx);
        opens_at(Section::Yours, WORN.into(), window, cx);
    }

    /// Opens the gallery where the person's own hang.
    pub fn shows_own(window: &mut Window, cx: &mut App) {
        opens_at(Section::Yours, SharedString::default(), window, cx);
    }

    /// The window as it looks now, over all of what it is put in.
    pub fn small(&mut self, cx: &mut Context<Self>) -> Miniature {
        self.looks.begin(cx);
        let work = Work::worn(look_now(&self.themes, cx));
        let look = self.looks.of(&work, theme::is_dark(cx), cx);
        let look = look.hiding(state::settings(cx));
        Miniature::new(&look).of_width(WINDOW).round(ROUND)
    }

    /// The look there is now, with the ways on from it, on a page with so much `room` from side to side.
    pub fn now(&mut self, t: &Tokens, room: Pixels, cx: &mut Context<Self>) -> AnyElement {
        self.read(cx);
        let theme = look_now(&self.themes, cx);
        let name = if theme.name.is_empty() {
            t!("A look of your own")
        } else {
            title(&theme)
        };
        let is_wide = is_wide(room, cx);
        let picture = framed("settings-look", t.ring, t)
            .aria_label(crate::kit::spoken(format!("{}, {name}", t!("On now"))))
            .flex_none()
            .w(if is_wide { relative(PICTURE) } else { relative(1.) })
            .aspect_ratio(1. / SHAPE)
            .on_click(|_, window, cx| Self::saves(window, cx))
            .child(self.small(cx));
        let open = widgets::primary_button("themes-open", t!("Open the gallery"), Some(IconName::Palette))
            .on_click(|_, window, cx| hand_over(Box::new(actions::OpenThemes), window, cx));
        let change = widgets::button(
            "theme-change",
            t!("Change it in the Studio"),
            Some(IconName::Paintbrush),
        )
        .on_click(|_, window, cx| hand_over(Box::new(actions::OpenStudio), window, cx));
        let ways = row_start().flex_wrap().gap(space(2.)).child(open).child(change);
        let words = col()
            .flex_1()
            .min_w_0()
            .gap(space(4.))
            .child(open_words(&theme, name, Opening::Now(None).words(), true, t))
            .child(ways);
        let row = if is_wide { row_start().items_center() } else { col() };
        row.w_full()
            .gap(space(5.))
            .p(space(4.))
            .child(picture)
            .child(words)
            .into_any_element()
    }

    /// Some of the community's themes, and how many there are. Nothing where none are known here yet.
    pub fn community(&mut self, t: &Tokens, room: Pixels, cx: &mut Context<Self>) -> Option<(AnyElement, usize)> {
        self.read(cx);
        let shown = self.shown.clone();
        let many = self.themes.len();
        (!shown.is_empty()).then(|| (self.posters(&shown, Section::Community, t, room, cx), many))
    }

    /// The themes that are saved here, the last one first, as far as there is room for them, and how many there are
    /// where that is more. Nothing where none is.
    pub fn saved(&mut self, t: &Tokens, room: Pixels, cx: &mut Context<Self>) -> Option<(AnyElement, Option<usize>)> {
        let themes = &state::settings(cx).themes;
        let many = themes.len();
        let saved: Vec<Work> = themes.iter().rev().take(SEEN).map(Work::saved).collect();
        let more = (many > most_seen(room, cx)).then_some(many);
        (!saved.is_empty()).then(|| (self.posters(&saved, Section::Yours, t, room, cx), more))
    }

    /// `works` beside each other, which hang on the wall of `section`.
    fn posters(
        &mut self,
        works: &[Work],
        section: Section,
        t: &Tokens,
        room: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let most = most_seen(room, cx);
        let ring = t.ring;
        let posters = works.iter().take(most).map(|work| {
            let look = self.looks.of(work, work.modes().dark(theme::is_dark(cx)), cx);
            let (key, name) = (work.key(), title(work.theme()));
            framed(&format!("settings-poster-{key}"), ring, t)
                .aria_label(name.clone())
                .flex_1()
                .min_w_0()
                .h(HIGH)
                .tooltip(move |window, cx| tooltip(name.clone(), window, cx))
                .on_click(move |_, window, cx| opens_at(section, key.clone(), window, cx))
                .child(Miniature::new(&look).files(Files::Cover).of_width(POSTER).round(ROUND))
        });
        let posters: Vec<_> = posters.collect();
        // As wide as they would be where there were as many as there is room for.
        let bare = (posters.len()..most).map(|_| div().flex_1().min_w_0());
        row_start()
            .w_full()
            .gap(space(1.))
            .p(space(3.))
            .children(posters)
            .children(bare)
            .into_any_element()
    }
}

/// Whether a page with so much `room` has things beside each other that are over each other on a narrow one.
fn is_wide(room: Pixels, cx: &App) -> bool {
    room >= theme::rem_size(cx) * WIDE
}

/// How many posters stand beside each other on a page with so much `room`.
fn most_seen(room: Pixels, cx: &App) -> usize {
    if is_wide(room, cx) { SEEN } else { FEW }
}

/// A picture called `slot` that is pressed: with a frame while it is pointed at, and the `ring` where the keyboard is
/// on it.
fn framed(
    slot: &str,
    ring: Hsla,
    t: &Tokens,
) -> impl StatefulInteractiveElement + ParentElement + Styled + IntoElement + use<> {
    let hover = t.stroke;
    div()
        .id(SharedString::from(slot.to_owned()))
        .role(Role::Button)
        .test_support()
        .tab_index(0)
        .p(px(2.))
        .rounded(ROUND + px(4.))
        .border_2()
        .border_color(transparent_black())
        .cursor_pointer()
        .hover(move |frame| frame.border_color(hover))
        .focus_visible(move |frame| frame.border_color(ring))
}

/// What brings back the look from before others were tried, where it is kept.
pub fn way_back(t: &Tokens, cx: &App) -> Option<AnyElement> {
    let before = cx.try_global::<Kept>()?.before.as_ref()?;
    if before.is_on(state::settings(cx)) {
        return None;
    }
    let back = widgets::button("theme-back", t!("Bring it back"), Some(IconName::Undo2))
        .on_click(move |_, _, cx| keep::go_back(cx));
    Some(widgets::setting_row(
        t!("Your look from before"),
        Some(t!("It isn't saved as a theme. It's kept until Glint closes.")),
        vec![back.into_any_element()],
        t,
    ))
}
