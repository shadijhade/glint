//! Choosing something small to draw ([`Motif`]): one of Glint's illustrated stickers, one of its signs, an emoji, a few words
//! or a drawing of one's own.

use super::own;
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::{art, state, t, theme};
use glint_model::style::{Drawings, Ink, Motif};
use std::collections::BTreeSet;

/// The person chose this.
pub(crate) struct Chosen(pub(crate) Motif);

/// What is offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shelf {
    #[default]
    Art,
    Signs,
    Emoji,
    Words,
    Own,
}

impl Shelf {
    const ALL: [Self; 5] = [Self::Art, Self::Signs, Self::Emoji, Self::Words, Self::Own];

    fn name(self) -> SharedString {
        match self {
            Self::Art => t!("Pictures"),
            Self::Signs => t!("Signs"),
            Self::Emoji => t!("Emoji"),
            Self::Words => t!("Words"),
            Self::Own => t!("Yours"),
        }
    }
}

/// How large the square is that a picture is offered in: five are side by side in a page beside the files.
const PICTURE: f32 = 13.5;
/// How many signs are drawn at once: there are more than a thousand.
const MOST_SIGNS: usize = 72;

/// The signs that are offered while nothing is looked for.
const SIGNS: &[&str] = &[
    "cat",
    "dog",
    "bird",
    "fish",
    "rabbit",
    "turtle",
    "squirrel",
    "snail",
    "bug",
    "paw-print",
    "feather",
    "egg",
    "flower",
    "flower-2",
    "leaf",
    "clover",
    "sprout",
    "trees",
    "tree-palm",
    "tree-pine",
    "mountain",
    "mountain-snow",
    "sun",
    "moon",
    "star",
    "sparkles",
    "cloud",
    "rainbow",
    "snowflake",
    "umbrella",
    "waves-horizontal",
    "wind",
    "flame",
    "zap",
    "anchor",
    "sailboat",
    "ship",
    "rocket",
    "plane",
    "car",
    "bike",
    "train-front",
    "tent",
    "compass",
    "map",
    "globe",
    "coffee",
    "pizza",
    "cake",
    "cherry",
    "apple",
    "citrus",
    "croissant",
    "ice-cream-cone",
    "wine",
    "music",
    "guitar",
    "headphones",
    "camera",
    "clapperboard",
    "gamepad-2",
    "dices",
    "puzzle",
    "ghost",
    "skull",
    "crown",
    "gem",
    "heart",
    "key",
    "lightbulb",
    "book-open",
    "palette",
];

/// The emoji that are offered. Any other can be typed.
const EMOJI: &[&str] = &[
    "🦊", "🐱", "🐶", "🐼", "🦉", "🐧", "🦋", "🐝", "🐙", "🦀", "🐳", "🐢", "🦖", "🦄", "🌵", "🌴", "🌸", "🌻", "🍁",
    "🍄", "🌙", "⭐", "🌈", "☁️", "❄️", "🔥", "🌊", "🪐", "🚀", "🛸", "🎈", "🎨", "🎸", "🎧", "🎮", "🎬", "📷", "📚",
    "☕", "🍕", "🍩", "🍉", "🍋", "🍓", "🥑", "🧁", "💎", "👑", "💡", "🔮", "🧸", "🪩", "👾", "👻", "🤖", "❤️",
];

/// The chooser.
pub(crate) struct Chooser {
    shelf: Shelf,
    /// Whether it is for what folders have on their front, where a sign has lines of its own.
    is_for_folders: bool,
    /// What is looked for among the pictures and the signs.
    looked_for: Entity<InputState>,
    /// The words, or an emoji.
    typed: Entity<InputState>,
    _heard: [Subscription; 2],
}

impl EventEmitter<Chosen> for Chooser {}

impl Chooser {
    pub(crate) fn new(is_for_folders: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let looked_for = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Cat, moon, rocket…")));
        let typed = cx.new(|cx| InputState::new(window, cx));
        let heard = [
            cx.subscribe(&looked_for, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&typed, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.take_typed(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        Self {
            shelf: Shelf::default(),
            is_for_folders,
            looked_for,
            typed,
            _heard: heard,
        }
    }

    /// What is typed, as something to draw.
    fn typed(&self, cx: &App) -> Option<Motif> {
        let text = self.typed.read(cx).value();
        match self.shelf {
            Shelf::Words => Motif::parse(&format!("words:{text}")),
            _ => Motif::parse(&text).filter(|motif| matches!(motif, Motif::Emoji(_))),
        }
    }

    fn take_typed(&mut self, cx: &mut Context<Self>) {
        if let Some(motif) = self.typed(cx) {
            cx.emit(Chosen(motif));
        }
    }

    /// One that can be chosen, in a square `side` large.
    fn option(
        &self,
        motif: Motif,
        name: SharedString,
        side: f32,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let high = space(side * 0.68).to_pixels(theme::rem_size(cx));
        // Wider than it is high, it is as small as makes it fit.
        let wide = art::wide(&motif, high, cx);
        let high = if wide > high { high * (high / wide) } else { high };
        // A picture is as it will be on the window, and a sign as plain as words.
        let color = if matches!(motif, Motif::Art(_)) {
            theme::ink(Ink::default(), cx)
        } else {
            t.foreground
        };
        let (drawn, _) = if self.is_for_folders {
            art::motif_on_folders(&motif, high, color, cx)?
        } else {
            art::motif(&motif, high, art::Pose::UPRIGHT, color, cx)?
        };
        let (over, ring) = (t.accent, t.ring);
        let tip = name.clone();
        Some(
            div()
                .id(widgets::id(&["look-motif", &motif.text()]))
                .role(Role::Button)
                .aria_label(name)
                .test_support()
                .tab_index(0)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(space(side))
                .rounded(theme::size::RADIUS)
                .border_1()
                .border_color(transparent_black())
                .cursor_pointer()
                .hover(move |style| style.bg(over))
                .focus_visible(move |style| style.border_color(ring))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Chosen(motif.clone()))))
                .child(drawn)
                .into_any_element(),
        )
    }

    /// The pictures that go with what is looked for.
    fn pictures(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let looked_for = self.looked_for.read(cx).value().trim().to_lowercase();
        art::sticker_names()
            .filter(|name| name.contains(&looked_for))
            .filter_map(|name| self.option(Motif::Art(name.into()), spoken(name), PICTURE, t, cx))
            .collect()
    }

    /// The signs that go with what is looked for.
    fn signs(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let looked_for = self.looked_for.read(cx).value();
        let names: Vec<SharedString> = if looked_for.trim().is_empty() {
            SIGNS.iter().map(|name| SharedString::new_static(name)).collect()
        } else {
            let found = art::signs_like(&looked_for, MOST_SIGNS);
            found.into_iter().map(|(name, _)| name).collect()
        };
        names
            .into_iter()
            .filter_map(|name| self.option(Motif::parse(&name)?, spoken(&name), 9., t, cx))
            .collect()
    }

    fn emoji(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        EMOJI
            .iter()
            .filter_map(|emoji| self.option(Motif::parse(emoji)?, SharedString::new_static(emoji), 9., t, cx))
            .collect()
    }

    /// The theme's own drawings that aren't there for a use of their own. One that has a version for the light and another for
    /// the dark is one of them.
    fn drawings(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let uses = Drawings::uses();
        let drawings = &state::settings(cx).style.drawings;
        let names: BTreeSet<SharedString> = drawings
            .iter()
            .map(|(name, _)| Drawings::of_both(name))
            .filter(|name| !uses.contains(name))
            .map(|name| SharedString::from(name.to_owned()))
            .collect();
        names
            .into_iter()
            .filter_map(|name| self.option(Motif::parse(&format!("own:{name}"))?, spoken(&name), PICTURE, t, cx))
            .collect()
    }

    /// Asks for a drawing, keeps it in the theme and chooses it.
    fn add_drawing(window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = own::free_name(&state::settings(cx).style.drawings) else {
            return;
        };
        let (this, motif) = (cx.weak_entity(), Motif::Own(name.as_str().into()));
        own::ask_and(
            name,
            window,
            cx,
            |_| {},
            move |cx| {
                this.update(cx, |_, cx| cx.emit(Chosen(motif))).ok();
            },
        );
    }

    /// The box in which words, or an emoji, are typed.
    fn typing(&self, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let there = self.typed(cx).is_some();
        row_start()
            .gap(space(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.typed).small().aria_label(name)),
            )
            .child(
                widgets::primary_button("motif-typed", t!("Add"), None)
                    .disabled(!there)
                    .on_click(cx.listener(|this, _, _, cx| this.take_typed(cx))),
            )
            .into_any_element()
    }
}

/// A name of several words, as it is read: `cat-sleeping` is "cat sleeping".
fn spoken(name: &str) -> SharedString {
    SharedString::from(name.replace('-', " "))
}

impl Render for Chooser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let this = cx.weak_entity();
        let shelves = widgets::segmented(
            "motif-shelf",
            t!("What to choose from"),
            &self.shelf,
            Shelf::ALL.map(|shelf| (shelf, shelf.name())).to_vec(),
            move |shelf, _, cx| {
                this.update(cx, |this, cx| {
                    this.shelf = shelf;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        let options = match self.shelf {
            Shelf::Art => self.pictures(&t, cx),
            Shelf::Signs => self.signs(&t, cx),
            Shelf::Emoji => self.emoji(&t, cx),
            Shelf::Words => Vec::new(),
            Shelf::Own => self.drawings(&t, cx),
        };
        let over = match self.shelf {
            Shelf::Art | Shelf::Signs => Some(
                Input::new(&self.looked_for)
                    .small()
                    .aria_label(t!("Find one by its name"))
                    .into_any_element(),
            ),
            Shelf::Emoji => Some(self.typing(t!("An emoji"), cx)),
            Shelf::Words => Some(self.typing(t!("Words"), cx)),
            Shelf::Own => Some(
                widgets::button("motif-file", t!("Add an SVG drawing"), Some(IconName::Upload))
                    .on_click(cx.listener(|_, _, window, cx| Self::add_drawing(window, cx)))
                    .into_any_element(),
            ),
        };
        let nothing = (options.is_empty() && matches!(self.shelf, Shelf::Art | Shelf::Signs)).then(|| {
            div()
                .py(space(3.))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(t!("Nothing is called that"))
        });
        col()
            .id("look-chooser")
            .role(Role::Group)
            .aria_label(t!("What to choose from"))
            .test_support()
            .w_full()
            .gap(space(2.5))
            .child(shelves)
            .children(over)
            .child(
                div()
                    .id("look-motifs")
                    .max_h(space(62.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(2.))
                    .children(options),
            )
            .children(nothing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_that_is_offered_can_be_drawn() {
        for name in SIGNS {
            assert!(art::sign_named(name).is_some(), "there is no sign {name}");
        }
        for emoji in EMOJI {
            assert!(matches!(Motif::parse(emoji), Some(Motif::Emoji(_))), "{emoji}");
        }
    }
}
