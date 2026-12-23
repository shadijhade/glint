//! What is under the wall: what narrows it down, with how much each choice would leave, in what order it hangs, and the
//! way to a theme of one's own.

use super::yours::Kind;
use super::{Gallery, GalleryEvent, PAD, Section};
use crate::components::segments::{self, Segment};
use crate::components::settings::widgets;
use crate::components::studio::keep;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{i18n, t};
use glint_model::format::format_count;
use glint_model::style::Shade;

/// How high it is.
pub(super) const HIGH: Pixels = px(52.);
/// How wide the window is, in rems, that has room for words beside the signs, and for all of the colors.
const WORDS: f32 = 66.;
const COLORS: f32 = 48.;
/// How large a color's dot is, and what is pressed of it.
const DOT: Pixels = px(14.);
const PRESSED: Pixels = px(26.);

impl Gallery {
    /// The foot of the wall.
    pub(super) fn foot(&mut self, t: &Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let across = window.viewport_size().width / window.rem_size();
        let has_words = across >= WORDS;
        let row = row_start()
            .id("gallery-foot")
            .role(Role::Toolbar)
            .aria_label(t!("Which themes are shown"))
            .flex_none()
            .w_full()
            .h(HIGH)
            .px(px(PAD))
            .gap(space(1.))
            .text_color(t.foreground);
        let row = match self.section {
            Section::Yours => row
                .child(self.kinds(cx))
                .child(div().flex_1())
                .children([widgets::button("gallery-import", t!("Import"), Some(IconName::Upload))
                    .on_click(|_, window, cx| keep::import(window, cx))]),
            Section::Community | Section::Ideas => row
                .children(self.modes(has_words, cx))
                .when(across >= COLORS, |row| {
                    row.child(div().flex_none().mx(space(2.)).w(px(1.)).h(space(5.)).bg(t.border))
                        .children(self.colors(t, cx))
                })
                .child(div().flex_1())
                .child(self.order_button(cx)),
        };
        row.child(
            widgets::button("gallery-make", t!("Make a theme"), Some(IconName::Palette))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(GalleryEvent::Studio))),
        )
        .into_any_element()
    }

    /// Only those for the light, for the dark, or with something that moves.
    fn modes(&self, has_words: bool, cx: &mut Context<Self>) -> Vec<Button> {
        let counted = self.section == Section::Community;
        let choice = |id: &'static str, label: SharedString, sign: IconName, on: bool, many: usize| {
            let said = if counted {
                SharedString::from(format!("{label} ({})", format_count(many)))
            } else {
                label.clone()
            };
            let words = if has_words { label } else { SharedString::default() };
            let words = match (counted && has_words, words.is_empty()) {
                (true, _) => SharedString::from(format!("{words}  {}", format_count(many))),
                (false, _) => words,
            };
            Button::new(id)
                .ghost()
                .small()
                .icon(sign)
                .when(!words.is_empty(), |button| button.label(words))
                .when(!has_words, |button| button.tooltip(said.clone()))
                .accessibility_label(said)
                .selected(on)
                .toggled(on)
                .disabled(counted && many == 0 && !on)
        };
        let (sought, offers) = (&self.sought, &self.offers);
        let (dark, moves) = (sought.dark, sought.moves);
        let light = choice(
            "gallery-light",
            t!("Light"),
            IconName::Sun,
            dark == Some(false),
            offers.light,
        );
        let night = choice(
            "gallery-dark",
            t!("Dark"),
            IconName::Moon,
            dark == Some(true),
            offers.dark,
        );
        let mode = |this: &mut Self, asks: bool, cx: &mut Context<Self>| {
            this.sought.dark = (this.sought.dark != Some(asks)).then_some(asks);
            this.seek(cx);
        };
        vec![
            light.on_click(cx.listener(move |this, _, _, cx| mode(this, false, cx))),
            night.on_click(cx.listener(move |this, _, _, cx| mode(this, true, cx))),
            // For translators: only the themes in which something moves, such as snow or rain.
            choice("gallery-moves", t!("Moving"), IconName::Wind, moves, offers.moves).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.sought.moves = !moves;
                    this.seek(cx);
                },
            )),
        ]
    }

    /// The colors that themes are of.
    fn colors(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let counted = self.section == Section::Community;
        let dark = theme::is_dark(cx);
        let color = |(shade, many): &(Shade, usize), cx: &mut Context<Self>| {
            let (shade, many) = (*shade, *many);
            let on = self.sought.shade == Some(shade);
            let none = counted && many == 0 && !on;
            let name = i18n::translate(shade.name());
            let said = if counted {
                SharedString::from(format!("{name} ({})", format_count(many)))
            } else {
                name
            };
            let tip = said.clone();
            let (chosen, ring, hover) = (t.foreground, t.ring, t.accent);
            let dot = if shade == Shade::Plain {
                // Half of it is white and half of it is black.
                let half = |color: Hsla| div().flex_1().h_full().bg(color);
                div()
                    .size(DOT)
                    .rounded_full()
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.muted_foreground)
                    .flex()
                    .flex_row()
                    .child(half(white()))
                    .child(half(black()))
            } else {
                div()
                    .size(DOT)
                    .rounded_full()
                    .bg(shade.color(dark).map_or(t.muted_foreground, theme::of_color))
            };
            div()
                .id(widgets::id(&["gallery-color", shade.slot()]))
                .role(Role::Button)
                .aria_label(said)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .test_support()
                .flex_none()
                .size(PRESSED)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(if on { chosen } else { transparent_black() })
                .when(none, |color| color.opacity(0.3))
                .when(!none, |color| {
                    color
                        .tab_index(0)
                        .focus_visible(move |color| color.border_color(ring))
                        .cursor_pointer()
                        .when(!on, |color| color.hover(move |color| color.bg(hover)))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sought.shade = (!on).then_some(shade);
                            this.seek(cx);
                        }))
                })
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .child(dot)
                .into_any_element()
        };
        let all: Vec<(Shade, usize)> = Shade::ALL
            .iter()
            .map(|shade| {
                let many = self.offers.shades.iter().find(|(offered, _)| offered == shade);
                (*shade, many.map_or(0, |(_, many)| *many))
            })
            .collect();
        all.iter().map(|one| color(one, cx)).collect()
    }

    /// In what order the community's themes hang, or other ideas in the place of those there.
    fn order_button(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.section == Section::Ideas {
            // For translators: a button that makes up other themes in the place of those that are shown.
            return widgets::button("gallery-others", t!("Others"), Some(IconName::Dices))
                .loading(self.ideas.thinking.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.think_again(cx)))
                .into_any_element();
        }
        let name = i18n::translate(self.order.name());
        let said = SharedString::from(format!("{}: {name}", t!("Order of the themes")));
        let button = Button::new("gallery-order")
            .ghost()
            .small()
            .icon(IconName::ArrowDownUp)
            .label(name)
            .tooltip(t!("Order of the themes"))
            .accessibility_label(said)
            .on_click(cx.listener(|this, _, window, cx| this.choose_order(window, cx)));
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(self.orders.place())
            .into_any_element()
    }

    /// Which of the person's own are seen.
    fn kinds(&self, cx: &mut Context<Self>) -> AnyElement {
        let own = self.own(cx);
        let some = |many: usize| (many > 0).then_some(many);
        let kinds = vec![
            Segment::new(Kind::All, t!("All")),
            Segment::new(Kind::Saved, t!("Saved themes")).counted(some(own.saved.len())),
            Segment::new(Kind::Favorites, t!("Favorites")).counted(some(own.favorites.len())),
            // For translators: the themes that were on in the last weeks.
            Segment::new(Kind::Worn, t!("Worn lately")).counted(some(own.worn.len())),
        ];
        let this = cx.weak_entity();
        segments::segmented(
            "gallery-kind",
            t!("Your themes"),
            &self.kind,
            kinds,
            move |kind, _, cx| {
                this.update(cx, |this, cx| {
                    (this.kind, this.doing) = (kind, None);
                    this.starts_anew();
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }

    /// How many themes are the person's: saved here, or favorites.
    pub(super) fn own_count(&self, cx: &App) -> usize {
        let own = self.own(cx);
        own.saved.len() + own.favorites.len()
    }
}
