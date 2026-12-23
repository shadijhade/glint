//! A theme's poster on the wall, and the one that hangs open: a window in the theme, with words under it.

use super::works::{Modes, Work};
use super::yours::date;
use super::{Gallery, GalleryEvent};
use crate::components::miniature::{Files, Miniature, SHAPE};
use crate::components::settings::widgets;
use crate::components::studio::keep::title;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::theme::{self, Tailwind, Tokens};
use crate::{state, t};
use glint_model::style::{Opened, Place, Shade, ThemeFile};
use gpui_kit::accesskit::Live;

/// How round the corners of what hangs are.
pub(super) const ROUND: Pixels = px(10.);
/// How large what is on a poster is: how many of its pixels one of the window's own is.
const POSTER: f32 = 0.72;
/// How wide what a poster is a picture of is at the least. The smaller ones have everything smaller that is on them.
const LEAST: f32 = 230.;
/// How wide the window is that hangs open.
const WINDOW: f32 = 960.;
/// It on the wall: a window, and words under it that are so high.
pub(super) const OPENED: Opened = Opened {
    shape: SHAPE,
    words: 96.,
};
/// How much larger a poster is while it is pointed at.
const LIFTED: f32 = 1.025;
/// What is over a poster while it is pointed at: how high that is, and how far from its edges.
const TOOLS: Pixels = px(30.);
const EDGE: Pixels = px(8.);
/// The narrowest one that has room for more than one thing to do with it.
const HAS_ROOM: f32 = 116.;

/// Why a theme hangs on the wall, where that isn't seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// It is one of them.
    OneOfThem,
    /// Nothing in it says the word that was typed, but it is of that color.
    Looks(Shade),
    /// It is saved here.
    Saved,
    /// It is one of the favorites.
    Favorite,
    /// It was worn, and from that day on.
    Worn(i64),
    /// It was thought of to show that anybody can make one.
    Invites,
}

/// What hangs open says of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opening {
    /// It is the theme of the day.
    OfTheDay,
    /// It was thought of just now.
    Thought,
    /// It is the look there is now, since that day where it is known.
    Now(Option<i64>),
    /// No theme is what was sought, and it was thought of in place of one.
    Invites,
}

impl Opening {
    /// Why what hangs open does, where it is one of the others.
    pub(super) const fn why(self) -> Why {
        match self {
            Self::Invites => Why::Invites,
            Self::OfTheDay | Self::Thought | Self::Now(_) => Why::OneOfThem,
        }
    }

    pub(super) fn words(self) -> SharedString {
        match self {
            // For translators: over the theme that the gallery shows large, another one every day.
            Self::OfTheDay => t!("Theme of the day"),
            // For translators: over a theme that Glint has made up this moment.
            Self::Thought => t!("Thought of just now"),
            Self::Now(Some(since)) => t!("On since {date}", date = date(since)),
            Self::Now(None) => t!("On now"),
            Self::Invites => t!("No theme is like that"),
        }
    }
}

impl Gallery {
    /// The poster of `work` at its `place`: its cover, and over that what there is to do with it while it is pointed at.
    pub(super) fn poster(
        &mut self,
        work: &Work,
        why: Why,
        place: Place,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (theme, key) = (work.theme(), work.key());
        let on = why != Why::Invites && work.is_on(state::settings(cx));
        let liked = self.is_favorite(work);
        let by_keys = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let marked = by_keys && self.at.as_ref() == Some(&key);
        let over = self.over.as_ref() == Some(&key) && !cx.has_active_drag();
        let new = self.marks_new && work.entry().is_some_and(|listed| listed.added > self.seen);
        let said = [
            Some(if theme.author.is_empty() {
                theme.name.clone()
            } else {
                t!("{name} by {author}", name = theme.name, author = theme.author).to_string()
            }),
            on.then(|| t!("On now").to_string()),
            // For translators: of a theme that has come to the community's list since the gallery was open last.
            new.then(|| t!("Just added").to_string()),
            liked.then(|| t!("One of your favorites").to_string()),
        ];
        let said: Vec<String> = said.into_iter().flatten().collect();
        let tools = over.then(|| self.tools(work, why, place, t, cx));
        let chip = (!over).then(|| chip_of(why, Signs { on, new, liked }, t, cx)).flatten();
        let (hovered, opened) = (key.clone(), work.clone());
        let ring = marked.then(|| {
            // Round it, so that no poster hides it.
            div()
                .absolute()
                .inset(px(-3.))
                .rounded(ROUND + px(3.))
                .border_2()
                .border_color(t.ring)
        });
        let card = div()
            .id(widgets::id(&["gallery-poster", &key]))
            .role(Role::ListItem)
            .aria_label(crate::kit::spoken(said.join(", ")))
            .when(!theme.about.is_empty(), |poster| {
                poster.aria_description(theme.about.clone())
            })
            .when(marked, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .relative()
            .size_full()
            .rounded(ROUND)
            .cursor_pointer()
            .when(over, |poster| poster.shadow(theme::elevation::floating(cx)))
            .on_hover(cx.listener(move |this, over, _, cx| {
                if *over {
                    this.over = Some(hovered.clone());
                } else if this.over.as_ref() == Some(&hovered) {
                    this.over = None;
                }
                cx.notify();
            }))
            // The box that finds a theme keeps the keyboard until it is let go of: the words under the box go with that,
            // and the poster would be elsewhere by then.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, window, cx| this.press(&opened, why, window, cx)))
            // There is nothing to do yet with what nobody has made.
            .when(why != Why::Invites, |poster| Self::has_menu(poster, work, cx))
            .child(self.cover(work, place.wide, window, cx))
            .children(ring)
            .children(chip)
            .children(tools);
        card.with_spring(
            widgets::id(&["gallery-lift", &key]),
            SpringAnimation::new(theme::motion::DEPTH_SPRING)
                .to(if over { LIFTED } else { 1. })
                .with_epsilon(0.0005),
            |card, scale: f32| card.paint_scale(scale),
        )
        .into_any_element()
    }

    /// What there is to do with `work` right on its poster: to try it on, and to like it.
    fn tools(&self, work: &Work, why: Why, place: Place, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let row = div()
            .id("gallery-tools")
            .absolute()
            .bottom(EDGE)
            .left(EDGE)
            .right(EDGE)
            .flex()
            .flex_row()
            .gap(px(6.))
            // They are not presses of the poster.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let shadow = theme::elevation::raised(cx);
        let tool = |id: &'static str, hover: Hsla| {
            div()
                .id(id)
                .test_support()
                .role(Role::Button)
                .h(TOOLS)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .bg(t.popover)
                .text_color(t.foreground)
                .text_size(theme::size::SM)
                .font_weight(FontWeight::MEDIUM)
                .shadow(shadow.clone())
                .cursor_pointer()
                .hover(move |tool| tool.bg(hover))
        };
        let hover = t.popover.blend(t.foreground.opacity(0.08));
        let does = match why {
            Why::Invites => see_ideas(),
            _ => t!("Try it on"),
        };
        let (tried, liked) = (work.clone(), work.clone());
        let try_on = tool("gallery-try", hover)
            .flex_1()
            .min_w_0()
            .px(px(6.))
            .aria_label(does.clone())
            .child(div().truncate().child(does))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if why == Why::Invites {
                    this.press(&tried, why, window, cx);
                } else {
                    this.try_on(&tried, window, cx);
                }
            }));
        let like = (!work.file().is_empty() && place.wide >= HAS_ROOM).then(|| {
            tool("gallery-like", hover)
                .flex_none()
                .w(TOOLS)
                .aria_label(self.like_words(work))
                .child(self.heart(work, t))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.like(&liked, cx);
                }))
        });
        let row = row.child(try_on).children(like);
        arrives("gallery-tools-in", row, Arrival::from(0., 6.).over(theme::motion::FAST))
    }

    /// The heart of `work`.
    pub(super) fn heart(&self, work: &Work, t: &Tokens) -> AnyElement {
        heart(self.is_favorite(work), t)
    }

    /// What there is to do with the theme that hangs open, at the end of the words under it.
    fn open_tools(&self, work: &Work, opening: Opening, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut tools = Vec::new();
        if opening == Opening::Invites {
            let invites = work.clone();
            let ideas = widgets::primary_button("gallery-ideas", see_ideas(), Some(IconName::Sparkles))
                .on_click(cx.listener(move |this, _, window, cx| this.press(&invites, Why::Invites, window, cx)));
            return vec![ideas.into_any_element()];
        }
        if let Opening::Now(_) = opening {
            let saved = !work.theme().name.is_empty();
            if !saved {
                let save = widgets::button("gallery-save", t!("Save this look"), Some(IconName::Bookmark))
                    .on_click(cx.listener(|this, _, _, cx| this.save_look(cx)));
                tools.push(save.into_any_element());
            }
            let studio = widgets::button("gallery-change", t!("Change it in the Studio"), Some(IconName::Palette))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(GalleryEvent::Studio)));
            tools.push(studio.into_any_element());
            return tools;
        }
        if !work.file().is_empty() {
            let (liked, name) = (work.clone(), self.like_words(work));
            let like = Button::new("gallery-open-like")
                .ghost()
                .small()
                .tooltip(name.clone())
                .accessibility_label(name)
                .child(self.heart(work, t))
                .on_click(cx.listener(move |this, _, _, cx| this.like(&liked, cx)));
            tools.push(like.into_any_element());
        }
        let on = work.is_on(state::settings(cx));
        let tried = work.clone();
        let try_on = if on {
            widgets::button("gallery-open-try", t!("On now"), Some(IconName::Check)).disabled(true)
        } else {
            widgets::primary_button("gallery-open-try", t!("Try it on"), Some(IconName::Shirt))
        };
        let try_on = try_on.on_click(cx.listener(move |this, _, window, cx| this.try_on(&tried, window, cx)));
        tools.push(try_on.into_any_element());
        tools
    }

    /// The cover of `work` over all of what it is in, which is so `wide`. That of a theme for the light and the dark is
    /// half of each, unless only one of them is asked for.
    pub(super) fn cover(&mut self, work: &Work, wide: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (of_width, in_room) = ((wide / POSTER).max(LEAST), self.room.is_some());
        let asked = self.asked_mode();
        self.make_whole(work, window, cx);
        let mut picture = |dark: bool, cx: &mut Context<Self>| {
            let look = self.looks.of(work, dark, cx);
            let picture = Miniature::new(&look)
                .files(Files::Cover)
                .of_width(of_width)
                .round(ROUND);
            // Those in a room are smaller ones, and don't take the place of the wall's.
            if in_room {
                picture
            } else {
                picture.held(&self.wall.held(work.key(), dark))
            }
        };
        match (work.modes(), asked) {
            (Modes::Both, None) => {
                let (day, night) = (picture(false, cx), picture(true, cx));
                halves(px(wide), 0.5, day.into_any_element(), night.into_any_element())
            }
            (modes, asked) => {
                let dark = modes.dark(asked.unwrap_or_else(|| theme::is_dark(cx)));
                picture(dark, cx).into_any_element()
            }
        }
    }

    /// The theme that hangs open: Glint's window in it, and what there is to say of it.
    pub(super) fn open_one(
        &mut self,
        work: &Work,
        opening: Opening,
        place: Place,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (theme, line) = (work.theme(), self.wall.line.unwrap_or(0.5));
        self.make_whole(work, window, cx);
        let mut picture = |dark: bool, cx: &mut Context<Self>| {
            let look = self.looks.of(work, dark, cx);
            let held = self.wall.held(work.key(), dark);
            Miniature::new(&look)
                .of_width(WINDOW)
                .round(ROUND)
                .held(&held)
                .into_any_element()
        };
        let seen = match work.modes() {
            Modes::Both => {
                let (day, night) = (picture(false, cx), picture(true, cx));
                halves(px(place.wide), line, day, night)
            }
            modes => picture(modes.dark(theme::is_dark(cx)), cx),
        };
        let key = work.key();
        let by_keys = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let marked = by_keys && self.at.as_ref() == Some(&key);
        let name = match opening {
            Opening::Now(_) if theme.name.is_empty() => t!("A look of your own"),
            _ => title(theme),
        };
        // Where it is too low for words under it they are beside it.
        let is_wide = OPENED.is_wide(place);
        let opened = work.clone();
        let picture = div()
            .id("gallery-open-picture")
            .relative()
            .flex_none()
            .map(|picture| {
                if is_wide {
                    picture.h_full().w(px(place.high / SHAPE))
                } else {
                    picture.w_full().h(px((place.high - OPENED.words).max(0.)))
                }
            })
            .cursor_pointer()
            .rounded(ROUND)
            .when(marked, |picture| {
                let ring = div().absolute().inset(px(-3.)).rounded(ROUND + px(3.));
                picture.child(ring.border_2().border_color(t.ring))
            })
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, window, cx| this.press(&opened, opening.why(), window, cx)))
            .when(opening != Opening::Invites, |picture| Self::has_menu(picture, work, cx))
            .child(seen);
        let first: Vec<SharedString> = Some(opening.words()).into_iter().chain(work.downloads()).collect();
        let first = i18n::join(&first, Separator::Dot).into();
        let words = open_words(theme, name.clone(), first, is_wide, t).id("gallery-open-words");
        let words = if opening == Opening::Invites {
            // It comes while one types.
            words
                .role(Role::Status)
                .aria_live(Live::Polite)
                .aria_label(opening.words())
        } else {
            words
        };
        let words = words.test_support();
        let tools = self.open_tools(work, opening, t, cx);
        let said = if is_wide {
            // Its tools in as many lines as they take, under the words.
            let tools = row_start().flex_wrap().gap(space(2.)).children(tools);
            col()
                .flex_1()
                .min_w_0()
                .h_full()
                .justify_center()
                .gap(space(3.))
                .child(words)
                .child(tools)
        } else {
            let row = row_start()
                .flex_1()
                .min_h_0()
                .w_full()
                .gap(space(3.))
                .ps(1.)
                .child(words.flex_1());
            if let Opening::Now(_) = opening {
                // Side by side they would leave no room for the name.
                row.child(col().flex_none().gap(space(1.5)).children(tools))
            } else {
                row.children(tools)
            }
        };
        let all = if is_wide { row_start().gap(space(4.)) } else { col() };
        all.id("gallery-open")
            .role(Role::ListItem)
            .aria_label(crate::kit::spoken(format!("{}, {}", opening.words(), name)))
            .when(marked, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .size_full()
            .child(picture)
            .child(said)
            .into_any_element()
    }
}

/// What there is to do with a poster that is nobody's yet.
fn see_ideas() -> SharedString {
    // For translators: a button. It shows themes that Glint makes up itself.
    t!("See some ideas")
}

/// What is said of the `theme` that hangs open and is called `name`, over which it says `first` why it does: in few
/// lines, or in as many as it takes where the words have the room beside it.
pub(super) fn open_words(
    theme: &ThemeFile,
    name: SharedString,
    first: SharedString,
    has_room: bool,
    t: &Tokens,
) -> Div {
    let by = (!theme.author.is_empty()).then(|| t!("by {author}", author = isolate(theme.author.clone())));
    let small = || div().text_size(theme::size::XS).text_color(t.muted_foreground);
    let over = small().child(first);
    let over = if has_room { over.line_clamp(2) } else { over.truncate() };
    // Of a long name and a long author the name has the most room.
    let most = if by.is_some() { 0.7 } else { 1. };
    let name = div()
        .flex_shrink_0()
        .max_w(relative(most))
        .text_size(rems(1.0625))
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(name);
    let named = row_start()
        .w_full()
        .gap(space(2.))
        .child(name)
        .children(by.map(|by| div().min_w_0().truncate().text_color(t.muted_foreground).child(by)));
    let about = (!theme.about.is_empty()).then(|| {
        let about = small().child(isolate(theme.about.clone()));
        if has_room {
            about.line_clamp(4)
        } else {
            about.truncate()
        }
    });
    col().min_w_0().child(over).child(named).children(about)
}

/// `day` and `night`, each a picture `wide` of one and the same, with a line between them so far along: before it is day.
pub(super) fn halves(wide: Pixels, line: f32, day: AnyElement, night: AnyElement) -> AnyElement {
    let before = wide * line.clamp(0., 1.);
    let rtl = i18n::is_rtl();
    let part = |picture: AnyElement, across: Pixels, at_left: bool| {
        let whole = div().absolute().top_0().h_full().w(wide).child(picture);
        let part = div().absolute().top_0().h_full().w(across).overflow_hidden();
        if at_left {
            part.left_0().child(whole.left_0())
        } else {
            part.right_0().child(whole.right_0())
        }
    };
    div()
        .relative()
        .size_full()
        .child(part(day, before, !rtl))
        .child(part(night, wide - before, rtl))
        .into_any_element()
}

/// The heart on a button: full where the theme is one of the favorites.
pub(super) fn heart(liked: bool, t: &Tokens) -> AnyElement {
    if liked {
        full_heart(px(15.), Tailwind::Pink500.hsla())
    } else {
        icon(IconName::Heart)
            .size_4()
            .text_color(t.foreground)
            .into_any_element()
    }
}

/// What a press of the heart does.
pub(super) fn like_words(liked: bool) -> SharedString {
    if liked {
        t!("Remove from your favorites")
    } else {
        t!("Add to your favorites")
    }
}

/// A heart, `high` pixels high, all in `color`.
fn full_heart(high: Pixels, color: Hsla) -> AnyElement {
    /// The box the heart is drawn in.
    const BOX: f32 = 24.;
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let unit = bounds.size.width / BOX;
        let at = |x: f32, y: f32| bounds.origin + point(unit * x, unit * y);
        let mut path = PathBuilder::fill();
        path.move_to(at(12., 21.5));
        path.line_to(at(4., 13.5));
        path.cubic_bezier_to(at(7.5, 3.), at(-0.5, 9.), at(2., 3.));
        path.cubic_bezier_to(at(12., 5.5), at(9.6, 3.), at(11., 4.2));
        path.cubic_bezier_to(at(16.5, 3.), at(13., 4.2), at(14.4, 3.));
        path.cubic_bezier_to(at(20., 13.5), at(22., 3.), at(24.5, 9.));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), paint).size(high).into_any_element()
}

/// What a poster says of its theme.
#[derive(Clone, Copy, Debug, Default)]
struct Signs {
    /// It is on.
    on: bool,
    /// It was not in the list yet when the gallery was open last.
    new: bool,
    /// It is one of the favorites.
    liked: bool,
}

/// What is said of a theme at the foot of its poster: that it is on, and else why it hangs there.
fn chip_of(why: Why, signs: Signs, t: &Tokens, cx: &App) -> Option<AnyElement> {
    let Signs { on, new, liked } = signs;
    let sign = |name: IconName| icon(name).size_3().into_any_element();
    let (mark, words) = match why {
        _ if on => (Some(sign(IconName::Check)), Some(t!("On now"))),
        Why::Looks(shade) => {
            let dot = div().size(px(8.)).rounded_full().bg(shade
                .color(theme::is_dark(cx))
                .map_or(t.muted_foreground, theme::of_color));
            (Some(dot.into_any_element()), Some(i18n::translate(shade.name())))
        }
        Why::Worn(since) => (Some(sign(IconName::Clock)), Some(date(since))),
        Why::Invites => (Some(sign(IconName::Sparkles)), Some(see_ideas())),
        Why::OneOfThem if new => (Some(sign(IconName::Sparkles)), Some(t!("Just added"))),
        Why::OneOfThem | Why::Saved | Why::Favorite => {
            (liked.then(|| full_heart(px(12.), Tailwind::Pink500.hsla())), None)
        }
    };
    if mark.is_none() && words.is_none() {
        return None;
    }
    let chip = row_start()
        .h(px(22.))
        .gap(space(1.))
        .px(px(if words.is_some() { 8. } else { 5. }))
        .rounded_full()
        .bg(t.popover)
        .text_color(t.foreground)
        .text_size(theme::size::XS)
        .font_weight(FontWeight::MEDIUM)
        .shadow(theme::elevation::raised(cx))
        .children(mark)
        .children(words);
    // Beginning at the side where reading starts.
    let place = div().absolute().bottom(EDGE).left(EDGE).right(EDGE).flex().flex_row();
    let place = if i18n::is_rtl() { place.justify_end() } else { place };
    Some(place.child(chip).into_any_element())
}
