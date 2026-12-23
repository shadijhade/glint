//! What a theme's room says beside the stage: the words the theme is found by, what it changes part by part, each to be
//! left as it is or taken from another theme, the themes that are like it, and the way to its page.

use super::changes::Told;
use super::mix::Mix;
use super::poster::ROUND;
use super::proof::{self, proof};
use super::room::PAD;
use super::works::Work;
use super::{Gallery, Section};
use crate::components::settings::widgets;
use crate::components::studio::keep::{called, title};
use crate::kit::prelude::*;
use crate::theme::{self, Ground, Tokens};
use crate::{i18n, state, t};
use glint_core::themes;
use glint_model::num::nearest_f32;
use glint_model::style::{Fill, Part, Sought};
use std::rc::Rc;

/// The most other themes that a part is offered from.
const MOST_OTHERS: usize = 23;
/// The themes that are like it: how wide a column of them is at the least, how high one is for its width, and the room
/// between two.
const NARROWEST: f32 = 88.;
const POSTER: f32 = 1.28;
const GAP: f32 = 8.;
/// How thick the ring is round the one that the keyboard is on.
const RING: f32 = 2.;

/// A part of a theme, and what that says of it.
type Of<'a> = (Part, &'a Told);

impl Gallery {
    /// All of it, in a panel that is so `wide`.
    pub(super) fn tells(
        &mut self,
        own: &Work,
        wide: Pixels,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tags = Self::tags(own, t, cx);
        let saving = self.room.as_ref().and_then(|room| room.saving.clone());
        let saving = saving.filter(|_| own.is_worn()).map(|saving| {
            col()
                .w_full()
                .gap(space(2.))
                .child(heading(t!("Save this look")))
                .child(saving)
        });
        col()
            .w_full()
            .px(space(PAD))
            .pb(space(6.))
            .gap(space(5.))
            .children(tags)
            .children(saving)
            .child(self.parts(own, t, cx))
            .children(self.alike(wide, window, cx))
            .children(page(own))
            .into_any_element()
    }

    /// The words it is found by, each a press away from the others that have it.
    fn tags(own: &Work, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut tags = Vec::new();
        for tag in &own.theme().tags {
            let (word, hover, ring) = (tag.clone(), t.accent, t.ring);
            let tag = div()
                .id(widgets::id(&["room-tag", tag]))
                .role(Role::Button)
                .aria_label(t!("Show the themes with “{word}”", word = isolate(tag.clone())))
                .test_support()
                .tab_index(0)
                .flex_none()
                .h(px(24.))
                .px(px(9.))
                .rounded_full()
                .border_1()
                .border_color(transparent_black())
                .focus_visible(move |tag| tag.border_color(ring))
                .flex()
                .items_center()
                .text_size(theme::size::XS)
                .bg(t.foreground.opacity(0.05))
                .hover(move |tag| tag.bg(hover))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| this.show_tagged(&word, window, cx)))
                .child(isolate(tag.clone()));
            tags.push(tag);
        }
        let row = row_start().w_full().flex_wrap().gap(space(1.5));
        (!tags.is_empty()).then(|| row.children(tags).into_any_element())
    }

    /// The community's wall, with those that have the `tag`.
    fn show_tagged(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        self.section = Section::Community;
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.sought = Sought {
            tag: Some(tag.to_owned()),
            ..Sought::default()
        };
        self.seek(cx);
    }

    /// What it says of each of its parts, in the mode that is seen.
    fn told(&mut self, own: &Work, dark: bool) -> Rc<[Told]> {
        let known = self.room.as_ref().and_then(|room| room.told.clone());
        if let Some((_, told)) = known.filter(|(of, _)| *of == dark) {
            return told;
        }
        let theme = self.looks.theme(own);
        let told: Rc<[Told]> = Part::ALL.iter().map(|part| Told::of(&theme, *part, dark)).collect();
        if let Some(room) = &mut self.room {
            room.told = Some((dark, told.clone()));
        }
        told
    }

    /// Its parts, one under the other: what each is like, and whether it is taken.
    fn parts(&mut self, own: &Work, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = &self.room else {
            return div().into_any_element();
        };
        let dark = Self::is_in_the_dark(room, own, cx);
        let (mix, opened) = (room.mix.clone(), room.opened);
        let told = self.told(own, dark);
        let mut rows = Vec::new();
        for of in Part::ALL.iter().copied().zip(told.iter()) {
            let is_open = opened == Some(of.0);
            rows.push(self.part(own, of, &mix, (is_open, dark), t, cx));
            if is_open {
                rows.push(self.inside(own, of, &mix, dark, t, cx));
            }
        }
        let all = (!mix.is_all()).then(|| {
            // For translators: a button. All parts of the theme are taken again, after some were left out or changed.
            widgets::quiet_button("room-all", t!("All of it again"))
                .on_click(cx.listener(|this, _, _, cx| this.change_mix(cx, |mix| *mix = Mix::default())))
        });
        let (name, hint) = if own.is_worn() {
            (
                t!("What it is made of"),
                t!("Any part of it can be taken from another theme."),
            )
        } else {
            (
                t!("What it changes"),
                t!("Untick what is to stay as you have it, or take a part from another theme."),
            )
        };
        let head = row_start()
            .w_full()
            .h(space(7.))
            .justify_between()
            .child(heading(name.clone()))
            .children(all);
        let hint = div()
            .pb(space(2.))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(hint);
        col()
            .id("room-parts")
            .role(Role::Group)
            .aria_label(name)
            .w_full()
            .child(head)
            .child(hint)
            .children(rows)
            .into_any_element()
    }

    /// The row of one part. A press shows all there is to say of it.
    fn part(
        &mut self,
        own: &Work,
        (part, told): Of<'_>,
        mix: &Mix,
        (is_open, dark): (bool, bool),
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (takes, from) = (mix.takes(part), mix.from(part).cloned());
        let look = match &from {
            Some(other) => self.looks.of(other, other.modes().dark(dark), cx),
            None if takes => self.looks.of(own, dark, cx),
            None => self.looks.now(theme::is_dark(cx), cx),
        };
        let name = i18n::translate(part.name());
        let words = match &from {
            // For translators: a part of the theme, such as its colors, is taken from the other one that is named.
            Some(other) => t!("From {name}", name = isolate(title(other.theme()))),
            None if !takes => t!("Stays as you have it"),
            // For translators: a part of the theme, such as its shapes, that is as Glint has it before anything is changed.
            None if told.short.is_empty() => t!("As Glint comes"),
            None => told.short.clone(),
        };
        let takes_it = (!own.is_worn()).then(|| {
            // A press a little beside the box is meant for the box, not for the row.
            let around = space(2.);
            let check = Checkbox::new(widgets::id(&["room-takes", part.slot()]))
                .p(around)
                .checked(takes)
                .accessibility_label(name.clone())
                .on_click(cx.listener(move |this, takes: &bool, _, cx| {
                    let takes = *takes;
                    this.change_mix(cx, |mix| mix.take(part, takes));
                }));
            div()
                .flex_none()
                .m(-around)
                // It is no press of the row.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(check)
        });
        let sign = if is_open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        let (hover, ring) = (t.accent, t.ring);
        let said = col()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name.clone()))
            .child(
                div()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(words.clone()),
            );
        let row = row_start()
            .id(widgets::id(&["room-part", part.slot()]))
            .role(Role::Button)
            .aria_label(crate::kit::spoken(format!("{name}, {words}")))
            .aria_expanded(is_open)
            .test_support()
            .tab_index(0)
            .w_full()
            .px(space(2.))
            .py(px(5.))
            .gap(space(2.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .focus_visible(move |row| row.border_color(ring))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(room) = &mut this.room {
                    room.opened = (room.opened != Some(part)).then_some(part);
                    // Another that was open over it closes, and it moves up.
                    this.presses.begin_anew();
                    cx.notify();
                }
            }))
            .child(framed(proof(part, &look, proof::SIZE, cx), t).when(!takes, |proof| proof.opacity(0.6)))
            .child(said)
            .child(icon(sign).size_3p5().flex_none().text_color(t.muted_foreground))
            .children(takes_it);
        // What is written in it stands under what is written over it.
        div().mx(space(-2.)).child(row).into_any_element()
    }

    /// All there is to say of one part, and what else it can be.
    fn inside(
        &mut self,
        own: &Work,
        (part, told): Of<'_>,
        mix: &Mix,
        dark: bool,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_own = mix.from(part).is_none() && mix.takes(part);
        let words = (is_own && !told.all.is_empty()).then(|| {
            let rows = told.all.iter().enumerate().map(|(nth, change)| {
                let what = div().min_w_0().truncate().text_color(t.muted_foreground);
                let how = div().flex_none().max_w(relative(0.6)).truncate();
                row_start()
                    .id(("room-change", nth))
                    .role(Role::Label)
                    .aria_label(crate::kit::label_and_value(&change.what, &change.how))
                    .test_support()
                    .w_full()
                    .gap(space(3.))
                    .justify_between()
                    .child(what.child(change.what.clone()))
                    .child(how.child(change.how.clone()))
            });
            col().w_full().gap(px(3.)).children(rows)
        });
        let colors = (is_own && !told.colors.is_empty()).then(|| {
            let color = |(nth, (name, fill)): (usize, &(SharedString, Fill))| {
                let dot = div()
                    .flex_none()
                    .size(px(16.))
                    .rounded_full()
                    .border_1()
                    .border_color(t.foreground.opacity(0.14))
                    .bg(Ground::from(*fill).paint());
                row_start()
                    .id(("room-color", nth))
                    .role(Role::Image)
                    .aria_label(name.clone())
                    .test_support()
                    .w(relative(0.5))
                    .pe(2.)
                    .gap(space(1.5))
                    .child(dot)
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            };
            let colors = told.colors.iter().enumerate().map(color);
            row_start().w_full().flex_wrap().gap_y(px(5.)).children(colors)
        });
        let inside = col()
            .w_full()
            .pt(px(4.))
            .pb(space(3.))
            .gap(space(2.5))
            .text_size(theme::size::XS)
            .children(words)
            .children(colors)
            .child(self.others(own, part, mix, dark, t, cx));
        arrives(
            widgets::id(&["room-inside", part.slot()]),
            inside,
            Arrival::from(0., -6.).over(theme::motion::BASE),
        )
    }

    /// The themes besides `own` that say anything of `part`: those that are saved here, and then the community's.
    fn with_part(&mut self, own: &Work, part: Part, cx: &App) -> Vec<Work> {
        let themes = self.shelf.themes().clone();
        let saved: Vec<Work> = state::settings(cx).themes.iter().map(Work::saved).collect();
        let listed = (0..themes.len()).map(|nth| Work::listed(&themes, nth));
        let mut others = saved.into_iter().chain(listed);
        let mut found = Vec::new();
        while found.len() < MOST_OTHERS
            && let Some(work) = others.next()
        {
            if work.key() != own.key() && self.looks.parts(&work).has(part) {
                found.push(work);
            }
        }
        found
    }

    /// One of the choices of what a part can be was pressed. What was said over them of the theme's own goes or comes with
    /// that, and they move.
    fn choose_part(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Mix)) {
        self.presses.begin_anew();
        self.change_mix(cx, change);
    }

    /// What `part` can be: the theme's own, as it is now, and as the other themes have it.
    fn others(
        &mut self,
        own: &Work,
        part: Part,
        mix: &Mix,
        dark: bool,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let from = mix.from(part).map(Work::key);
        let look = self.looks.of(own, dark, cx);
        let is_own = from.is_none() && mix.takes(part);
        let own_one = choice(
            (part, 0),
            called(own.theme()),
            is_own,
            proof(part, &look, proof::SMALL, cx),
            t,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.choose_part(cx, |mix| mix.take(part, true))));
        let mut choices = vec![own_one];
        if !own.is_worn() {
            let look = self.looks.now(theme::is_dark(cx), cx);
            let drawn = proof(part, &look, proof::SMALL, cx);
            let now = choice((part, 1), t!("As you have it"), !mix.takes(part), drawn, t);
            choices.push(
                now.on_click(cx.listener(move |this, _, _, cx| this.choose_part(cx, |mix| mix.take(part, false)))),
            );
        }
        for (nth, work) in self.with_part(own, part, cx).into_iter().enumerate() {
            let look = self.looks.of(&work, work.modes().dark(dark), cx);
            let on = from.as_ref() == Some(&work.key());
            let drawn = proof(part, &look, proof::SMALL, cx);
            let other = choice((part, nth + 2), title(work.theme()), on, drawn, t);
            choices.push(other.on_click(cx.listener(move |this, _, _, cx| {
                let other = work.clone();
                this.choose_part(cx, |mix| mix.take_from(part, other));
            })));
        }
        let name = t!("Take it from another theme");
        let choices = row_start()
            .id(widgets::id(&["room-others", part.slot()]))
            .role(Role::RadioGroup)
            .aria_label(name.clone())
            .w_full()
            .flex_wrap()
            .children(choices);
        col()
            .w_full()
            .gap(space(1.))
            .child(div().text_color(t.muted_foreground).child(name))
            // What marks the chosen one is round it.
            .child(div().mx(px(-4.)).child(choices))
            .into_any_element()
    }

    /// The themes that are like it, in a panel that is so `wide`.
    fn alike(&mut self, wide: Pixels, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let alike = self.room.as_ref()?.alike.clone();
        if alike.is_empty() {
            return None;
        }
        let room = f32::from(wide - space(PAD * 2.).to_pixels(theme::rem_size(cx)));
        let columns = ((room + GAP) / (NARROWEST + GAP))
            .floor()
            .clamp(2., nearest_f32(alike.len().max(2)));
        let across = ((room - GAP * (columns - 1.)) / columns).max(1.);
        // Round each is room for what marks the one that the keyboard is on.
        let round = px(across + RING * 2.);
        let ring = theme::settled(cx).ring;
        let mut posters = Vec::new();
        for work in alike {
            let (name, to) = (title(work.theme()), work.clone());
            let tip = name.clone();
            let poster = div()
                .id(widgets::id(&["room-like", &work.key()]))
                .role(Role::Button)
                .aria_label(name)
                .test_support()
                .tab_index(0)
                .flex_none()
                .w(round)
                .h(px(across * POSTER + RING * 2.))
                .rounded(ROUND + px(RING))
                .border_2()
                .border_color(transparent_black())
                .focus_visible(move |poster| poster.border_color(ring))
                .cursor_pointer()
                .hover(|poster| poster.opacity(0.86))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .on_click(cx.listener(move |this, _, window, cx| this.go_to(&to, window, cx)))
                .child(self.cover(&work, across, window, cx));
            posters.push(poster);
        }
        let all = col()
            .w_full()
            .gap(space(2.5))
            // For translators: over other themes that are like the one that is shown.
            .child(heading(t!("More like it")))
            .child(
                div().mx(px(-RING)).child(
                    row_start()
                        .w_full()
                        .flex_wrap()
                        .gap(px(GAP - RING * 2.))
                        .children(posters),
                ),
            );
        Some(all.into_any_element())
    }
}

/// The way to its page on the web. None for one that isn't in the community's list.
fn page(own: &Work) -> Option<AnyElement> {
    let file = Some(own.file()).filter(|file| !file.is_empty())?;
    let address = themes::page_address(file);
    let page = widgets::quiet_button("room-page", t!("Show its page on the web"))
        .icon(IconName::ExternalLink)
        .on_click(move |_, _, cx| cx.open_url(&address));
    Some(row_start().w_full().child(page).into_any_element())
}

/// What stands over some of what the panel says.
fn heading(words: SharedString) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(words)
}

/// A small picture with a line round it, by which it is told apart from a panel of its color.
fn framed(proof: AnyElement, t: &Tokens) -> Div {
    div()
        .flex_none()
        .rounded(proof::ROUND + px(1.))
        .border_1()
        .border_color(t.foreground.opacity(0.1))
        .child(proof)
}

/// One of what a part can be, the `nth`: `proof` shows it, and `name` is whose it is.
fn choice(
    (part, nth): (Part, usize),
    name: SharedString,
    on: bool,
    proof: AnyElement,
    t: &Tokens,
) -> impl StatefulInteractiveElement + IntoElement + use<> {
    let (tip, ring) = (name.clone(), t.ring);
    div()
        .id((SharedString::from(format!("room-other-{}", part.slot())), nth))
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .test_support()
        .tab_index(0)
        .flex_none()
        .p(px(2.))
        .rounded(px(10.))
        .border_2()
        .border_color(if on { t.primary } else { transparent_black() })
        .cursor_pointer()
        .focus_visible(move |choice| choice.border_color(ring))
        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        .child(framed(proof, t))
}
