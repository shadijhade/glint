//! Stickers: what is stuck on the window, moved, sized and turned where it is.
//!
//! The panel ([`Stick`]) lists them and has what there is to choose about the chosen one, or what is done with a few that
//! are chosen together. While it shows, each of them can be taken hold of in the window itself ([`Stick::handles`]).

use super::choose::{Chooser, Chosen};
use crate::components::settings::level::Level;
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets::{self, setting_row, stacked_row};
use crate::kit::prelude::*;
use crate::{art, i18n, state, t, theme};
use glint_model::num::{saturating_i16, saturating_u8, saturating_u16};
use glint_model::store::Settings;
use glint_model::style::{Ink, Motif, Role as Tint, Spot, StickOn, Sticker, Stickers};
use glint_model::wallpaper::Percent;
use std::cell::Cell;
use std::rc::Rc;

mod more;
mod window;

use more::MoreLevels;
use window::Held;

/// Half way: not turned at all.
const HALF: Percent = Percent::new(50);
/// How far a new one is from the one before it, so that it isn't on it.
const APART: i16 = 28;
/// How far an arrow moves one with Shift. Without it, a pixel.
const STRIDE: f32 = 10.;

/// What a picture is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    /// A new sticker.
    New,
    /// The chosen one, in the place of its own.
    Picture,
    /// The chosen one, which shows it after the others.
    Frame,
}

/// The stickers there are, and what there is to choose about one.
pub(crate) struct Stick {
    /// What a sticker that is taken hold of in the window has the keyboard in: the page of whoever shows this.
    focus: FocusHandle,
    /// The one that is being changed, by its place among them.
    chosen: Option<usize>,
    /// Others that go along with it.
    along: Vec<usize>,
    /// What a picture is chosen in, while it is open.
    choosing: Option<(For, Entity<Chooser>, Subscription)>,
    /// How large, how far turned and how plain the chosen one is.
    levels: Option<([Entity<Level>; 3], MoreLevels)>,
    mixing: Option<(Entity<Mixer>, Subscription)>,
    held: Option<Held>,
    /// Where the handles' layer begins in the window.
    from: Rc<Cell<Point<Pixels>>>,
    _settings: Subscription,
}

/// The stickers there are.
fn all(cx: &App) -> &Stickers {
    &state::settings(cx).style.stickers
}

/// Makes `change` to sticker `nth` of `s`.
fn change(s: &mut Settings, nth: usize, change: impl FnOnce(&mut Sticker)) {
    s.style.stickers = s.style.stickers.with(|all| {
        if let Some(sticker) = all.get_mut(nth) {
            change(sticker);
        }
    });
}

/// How large a sticker is at `percent` of the way from the smallest to the largest: each step is as much larger.
fn size_at(percent: Percent) -> u16 {
    let (least, most) = (f64::from(*Sticker::SIZES.start()), f64::from(*Sticker::SIZES.end()));
    saturating_u16((least * (most / least).powf(f64::from(percent.share()))).round())
}

/// How far along that way `size` is.
fn size_of(size: u16) -> Percent {
    let (least, most) = (f64::from(*Sticker::SIZES.start()), f64::from(*Sticker::SIZES.end()));
    Percent::new(saturating_u8(
        (100. * (f64::from(size.max(1)) / least).ln() / (most / least).ln()).round(),
    ))
}

/// How far one is turned at `percent`: half of it is not at all.
fn turn_at(percent: Percent) -> i16 {
    saturating_i16(((f64::from(percent.get()) - 50.) * 3.6).round())
}

/// Which percent of it `turn` is.
fn turn_of(turn: i16) -> Percent {
    let turn = (turn + 180).rem_euclid(360) - 180;
    Percent::new(saturating_u8((f64::from(turn) / 3.6 + 50.).round()))
}

impl Stick {
    /// Those of a page that has `focus`.
    pub(crate) fn new(focus: FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus,
            chosen: None,
            along: Vec::new(),
            choosing: None,
            levels: None,
            mixing: None,
            held: None,
            from: Rc::default(),
            _settings: cx.observe_global_in::<state::UiState>(window, |this, _, cx| {
                let many = all(cx).len();
                this.along.retain(|nth| *nth < many);
                if this.chosen.is_some_and(|nth| nth >= many) {
                    this.choose(None, cx);
                }
                cx.notify();
            }),
        }
    }

    /// Shows what there is to choose about sticker `nth`, which is the only one that is chosen then.
    fn choose(&mut self, nth: Option<usize>, cx: &mut Context<Self>) {
        self.along.clear();
        self.shows(nth, cx);
    }

    /// Shows what there is to choose about sticker `nth`, whatever goes along with it.
    fn shows(&mut self, nth: Option<usize>, cx: &mut Context<Self>) {
        if self.chosen != nth {
            self.mixing = None;
            self.choosing = None;
            self.levels = nth.map(|nth| (Self::levels_of(nth, cx), MoreLevels::of(nth, cx)));
            self.chosen = nth;
        }
        cx.notify();
    }

    /// Has sticker `nth` go along with the chosen one, or no longer where it does.
    fn choose_too(&mut self, nth: usize, cx: &mut Context<Self>) {
        if self.chosen.is_none() {
            self.shows(Some(nth), cx);
        } else if self.chosen == Some(nth) {
            // The last one that came along is what is changed then, if there is one.
            let next = self.along.pop();
            self.shows(next, cx);
        } else if let Some(at) = self.along.iter().position(|along| *along == nth) {
            self.along.remove(at);
        } else {
            self.along.push(nth);
        }
        cx.notify();
    }

    /// Has sticker `nth` be the chosen one: with the others that are chosen where it is one of them, or else alone.
    fn lead(&mut self, nth: usize, cx: &mut Context<Self>) {
        let at = self.along.iter().position(|along| *along == nth);
        if let (Some(place), Some(chosen)) = (at.and_then(|at| self.along.get_mut(at)), self.chosen) {
            *place = chosen;
            self.shows(Some(nth), cx);
        } else if self.chosen != Some(nth) {
            self.choose(Some(nth), cx);
        }
    }

    /// The chosen one, and those that go along with it.
    fn held_ones(&self) -> impl Iterator<Item = usize> + '_ {
        self.chosen.into_iter().chain(self.along.iter().copied())
    }

    /// Lets go of the chosen one, and closes what one is chosen in. Whether there was either.
    pub(crate) fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        // Without a sticker, what one is chosen in is always open.
        let chosen = self.chosen.is_some() || (self.choosing.is_some() && !all(cx).is_empty());
        self.choosing = None;
        self.choose(None, cx);
        chosen
    }

    fn levels_of(nth: usize, cx: &mut Context<Self>) -> [Entity<Level>; 3] {
        let of = move |s: &Settings| s.style.stickers.get(nth).cloned();
        let size = cx.new(|cx| {
            Level::new(
                "sticker-size",
                || t!("Size"),
                move |s| of(s).map_or(Percent::NONE, |sticker| size_of(sticker.size)),
                move |s, to| change(s, nth, |sticker| sticker.size = size_at(to)),
                cx,
            )
            .saying(|percent| t!("{n} px", n = size_at(percent)))
        });
        let turn = cx.new(|cx| {
            Level::new(
                "sticker-turn",
                || t!("Turn"),
                move |s| of(s).map_or(HALF, |sticker| turn_of(sticker.turn)),
                move |s, to| change(s, nth, |sticker| sticker.turn = turn_at(to)),
                cx,
            )
            .saying(|percent| t!("{n}°", n = turn_at(percent)))
        });
        let strength = cx.new(|cx| {
            Level::new(
                "sticker-strength",
                || t!("Strength"),
                move |s| of(s).map_or(Percent::NONE, |sticker| sticker.strength),
                move |s, to| change(s, nth, |sticker| sticker.strength = to),
                cx,
            )
        });
        [size, turn, strength]
    }

    /// Opens what a picture is chosen in for `what`. Closes it when it is open for that.
    fn open_chooser(&mut self, what: For, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing.take().is_none_or(|(open, ..)| open != what) {
            self.choosing = Some(Self::chooser(what, window, cx));
        }
        cx.notify();
    }

    fn chooser(what: For, window: &mut Window, cx: &mut Context<Self>) -> (For, Entity<Chooser>, Subscription) {
        let chooser = cx.new(|cx| Chooser::new(false, window, cx));
        let heard = cx.subscribe(&chooser, move |this, _, Chosen(motif): &Chosen, cx| {
            this.take(what, motif.clone(), cx);
        });
        (what, chooser, heard)
    }

    /// Whether a picture is chosen for `what` now.
    fn is_choosing(&self, what: For) -> bool {
        self.choosing.as_ref().is_some_and(|(open, ..)| *open == what)
    }

    /// What a picture is chosen in for `what`, while it is open.
    fn chooser_for(&self, what: For) -> Option<AnyElement> {
        let (_, chooser, _) = self.choosing.as_ref().filter(|(open, ..)| *open == what)?;
        Some(div().p(space(4.)).child(chooser.clone()).into_any_element())
    }

    /// Does with `motif` what it was chosen for.
    fn take(&mut self, what: For, motif: Motif, cx: &mut Context<Self>) {
        match (what, self.chosen) {
            (For::Picture, Some(nth)) => {
                state::update(cx, |s| change(s, nth, |sticker| sticker.draw = motif));
            }
            (For::Frame, Some(nth)) => {
                state::update(cx, |s| change(s, nth, |sticker| more::add_frame(sticker, motif)));
            }
            _ => self.stick(motif, cx),
        }
    }

    /// Sticks `motif` on the window.
    fn stick(&mut self, motif: Motif, cx: &mut Context<Self>) {
        let count = all(cx).len();
        if count >= Stickers::MOST {
            return;
        }
        let mut sticker = Sticker::new(motif);
        let off = i16::try_from(count % 5).unwrap_or_default() * APART;
        (sticker.x, sticker.y) = (sticker.x + off, sticker.y + off);
        state::update(cx, |s| {
            s.style.stickers = s.style.stickers.with(|all| all.push(sticker));
        });
        self.choosing = None;
        self.choose(Some(count), cx);
    }

    /// Sticks another like each of the chosen ones on, and those are the chosen ones then.
    fn duplicate(&mut self, cx: &mut Context<Self>) {
        let before = all(cx).len();
        let twins = self.held_ones().filter_map(|nth| all(cx).get(nth).cloned());
        let twins: Vec<Sticker> = twins
            .take(Stickers::MOST.saturating_sub(before))
            .map(|twin| Sticker {
                x: twin.x.saturating_add(APART),
                y: twin.y.saturating_add(APART),
                ..twin
            })
            .collect();
        if twins.is_empty() {
            return;
        }
        let along = before + 1..before + twins.len();
        state::update(cx, |s| {
            s.style.stickers = s.style.stickers.with(|all| all.extend(twins));
        });
        self.choose(Some(before), cx);
        self.along = along.collect();
    }

    /// Puts it over the others that are where it is.
    fn raise(&mut self, nth: usize, cx: &mut Context<Self>) {
        let last = all(cx).len().saturating_sub(1);
        state::update(cx, |s| {
            s.style.stickers = s.style.stickers.with(|all| {
                if nth < all.len() {
                    let sticker = all.remove(nth);
                    all.push(sticker);
                }
            });
        });
        self.choose(Some(last), cx);
    }

    /// What a key does to the chosen ones: the arrows move them, Delete takes them off, Ctrl+D sticks others like them on and
    /// Ctrl+A chooses all there are. Whether it was one of those.
    pub(crate) fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(chosen) = self.chosen else {
            return false;
        };
        let keys = event.keystroke.modifiers;
        let far = if keys.shift { STRIDE } else { 1. };
        let by = match event.keystroke.key.as_str() {
            "d" if keys.control && !keys.alt && !keys.shift => {
                self.duplicate(cx);
                return true;
            }
            "a" if keys.control && !keys.alt && !keys.shift => {
                self.along = (0..all(cx).len()).filter(|nth| *nth != chosen).collect();
                cx.notify();
                return true;
            }
            _ if keys.control || keys.alt || keys.platform => return false,
            "delete" | "backspace" => {
                self.remove(cx);
                return true;
            }
            "left" => (-far, 0.),
            "right" => (far, 0.),
            "up" => (0., -far),
            "down" => (0., far),
            _ => return false,
        };
        let way = point(px(by.0), px(by.1));
        let places = self.held_ones().filter_map(|nth| {
            let place = art::sticker_box(all(cx).get(nth)?, cx)?;
            Some((nth, place.origin + way))
        });
        Self::put(&places.collect::<Vec<_>>(), cx);
        true
    }

    /// Puts each of these stickers where its box begins there in the window.
    fn put(places: &[(usize, Point<Pixels>)], cx: &mut Context<Self>) {
        let put = places.iter().filter_map(|(nth, at)| {
            let mut sticker = all(cx).get(*nth)?.clone();
            art::put_sticker(&mut sticker, *at, cx);
            Some((*nth, sticker))
        });
        let put: Vec<(usize, Sticker)> = put.collect();
        state::update(cx, |s| {
            for (nth, sticker) in put {
                change(s, nth, |held| *held = sticker);
            }
        });
    }

    /// Takes the chosen ones off.
    fn remove(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<usize> = self.held_ones().collect();
        self.choose(None, cx);
        state::update(cx, |s| {
            s.style.stickers = s.style.stickers.with(|all| {
                let mut nth = 0..;
                all.retain(|_| nth.next().is_none_or(|nth: usize| !gone.contains(&nth)));
            });
        });
    }

    fn mix(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.mixing.take().is_none() {
            let ink = all(cx).get(nth).map(|sticker| sticker.ink).unwrap_or_default();
            let color = theme::as_color(theme::ink(ink, cx));
            let mixer = cx.new(|cx| Mixer::new(t!("Color of the sticker"), color, window, cx));
            let heard = cx.subscribe(&mixer, move |_, _, Mixed(color): &Mixed, cx| {
                let color = *color;
                state::update(cx, |s| change(s, nth, |sticker| sticker.ink = Ink::Is(color)));
            });
            self.mixing = Some((mixer, heard));
        }
        cx.notify();
    }
}

/// What the panel shows.
impl Stick {
    /// The stickers side by side, and what adds one.
    fn shelf(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let stickers = all(cx).clone();
        let full = stickers.len() >= Stickers::MOST;
        let tiles: Vec<AnyElement> = stickers
            .iter()
            .enumerate()
            .filter_map(|(nth, sticker)| self.tile(nth, sticker, t, cx))
            .collect();
        let chooser = self.choosing.as_ref().filter(|(what, ..)| *what == For::New);
        if let Some((_, chooser, _)) = chooser.filter(|_| stickers.is_empty()) {
            let hint =
                t!("A cat on the sidebar, a rocket behind the files, your name in the corner: put anything anywhere.");
            let first = stacked_row(t!("Add a sticker"), Some(hint), chooser.clone().into_any_element(), t);
            return widgets::section("stickers", t!("Stickers"), None, vec![first], t);
        }
        let add = widgets::button("sticker-add", t!("Add a sticker"), Some(IconName::Plus))
            .selected(self.is_choosing(For::New))
            .disabled(full)
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(For::New, window, cx)))
            .into_any_element();
        let hint = t!(
            "Drag them in the window. The dots size them and turn them, and the arrow keys move the chosen one. With Ctrl you choose several, and with Alt they keep to no line."
        );
        let mut rows = vec![stacked_row(t!("On your window"), Some(hint), add, t)];
        rows.extend(self.chooser_for(For::New));
        if !tiles.is_empty() {
            let tiles = row_start()
                .id("stickers-shelf")
                .role(Role::Group)
                .aria_label(t!("On your window"))
                .test_support()
                .flex_wrap()
                .gap(space(1.))
                .p(space(3.))
                .children(tiles);
            rows.push(tiles.into_any_element());
        }
        widgets::section("stickers", t!("Stickers"), None, rows, t)
    }

    /// Sticker `nth` on the shelf.
    fn tile(&self, nth: usize, sticker: &Sticker, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        const SIDE: f32 = 12.;
        let drawn = picture(&sticker.draw, sticker, SIDE, cx)?;
        let on = self.held_ones().any(|held| held == nth);
        let (over, ring) = (t.accent, t.ring);
        Some(
            div()
                .id(("sticker", nth))
                .role(Role::CheckBox)
                .aria_label(SharedString::from(sticker.draw.text()))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(space(SIDE))
                .overflow_hidden()
                .rounded(theme::size::RADIUS)
                .border_1()
                .border_color(if on { t.primary } else { transparent_black() })
                .when(on, |tile| tile.bg(t.selected))
                .cursor_pointer()
                .hover(move |style| style.bg(over))
                .focus_visible(move |style| style.border_color(ring))
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.modifiers().control || event.modifiers().shift {
                        this.choose_too(nth, cx);
                    } else {
                        let is_alone = this.chosen == Some(nth) && this.along.is_empty();
                        this.choose((!is_alone).then_some(nth), cx);
                    }
                }))
                .child(drawn)
                .into_any_element(),
        )
    }

    /// What there is to choose about the chosen one.
    fn chosen(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let nth = self.chosen?;
        if !self.along.is_empty() {
            return Some(self.several(t, cx));
        }
        let sticker = all(cx).get(nth)?.clone();
        let ([size, turn, strength], more) = self.levels.clone()?;
        let mut rows = vec![self.actions(nth, &sticker, cx)];
        rows.extend(self.chooser_for(For::Picture));
        let layers = widgets::segmented(
            "sticker-on",
            t!("Where in the window"),
            &sticker.on,
            StickOn::ALL
                .iter()
                .map(|on| (*on, i18n::translate(on.name())))
                .collect(),
            move |on, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.on = on)),
            cx,
        );
        rows.push(stacked_row(t!("Where in the window"), None, layers, t));
        rows.push(setting_row(
            t!("Keeps to"),
            Some(t!("The place it stays at when the window gets another size")),
            vec![spots("sticker-at", t!("Keeps to"), sticker.at, t, move |spot, cx| {
                state::update(cx, |s| change(s, nth, |sticker| keep_to(sticker, spot)));
            })],
            t,
        ));
        if sticker.can_keep_clear() {
            let clear = widgets::switch_row(
                "sticker-clear",
                t!("Nothing lies over it"),
                Some(t!("The rows of the sidebar end over it, or begin under it")),
                sticker.keeps_clear,
                false,
                move |on, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.keeps_clear = on)),
                t,
            );
            rows.push(clear.into_any_element());
        }
        rows.push(more::mode(nth, sticker.mode, t, cx));
        rows.push(level_row(&size, t, cx));
        if art::turns(&sticker.draw) {
            rows.push(level_row(&turn, t, cx));
        }
        rows.push(level_row(&strength, t, cx));
        rows.extend(more.moves(nth, &sticker, t, cx));
        if !matches!(sticker.draw, Motif::Emoji(_)) {
            rows.push(stacked_row(
                t!("Color of the sticker"),
                None,
                self.inks(nth, sticker.ink, t, cx),
                t,
            ));
        }
        let this = widgets::section("sticker", t!("This sticker"), None, rows, t);
        let more = self.more(nth, &sticker, &more, t, cx);
        Some(col().w_full().gap(space(5.)).children([this, more]).into_any_element())
    }

    /// What is done with sticker `nth` as a whole.
    fn actions(&self, nth: usize, sticker: &Sticker, cx: &mut Context<Self>) -> AnyElement {
        let other = widgets::button("sticker-other", t!("Another picture"), None)
            .selected(self.is_choosing(For::Picture))
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(For::Picture, window, cx)))
            .into_any_element();
        let copy = widgets::icon_button("sticker-copy", IconName::Copy, t!("Duplicate"))
            .on_click(cx.listener(|this, _, _, cx| this.duplicate(cx)))
            .into_any_element();
        let delete = widgets::icon_button("sticker-delete", IconName::Trash, t!("Remove the sticker"))
            .on_click(cx.listener(|this, _, _, cx| this.remove(cx)))
            .into_any_element();
        let over = art::turns(&sticker.draw).then(|| {
            widgets::icon_button(
                "sticker-flip",
                IconName::FlipHorizontal2,
                t!("Have it look the other way"),
            )
            .selected(sticker.flip)
            .on_click(move |_, _, cx| {
                state::update(cx, |s| change(s, nth, |sticker| sticker.flip = !sticker.flip));
            })
            .into_any_element()
        });
        let front = (nth + 1 < all(cx).len()).then(|| {
            widgets::icon_button("sticker-front", IconName::BringToFront, t!("Bring it to the front"))
                .on_click(cx.listener(move |this, _, _, cx| this.raise(nth, cx)))
                .into_any_element()
        });
        let actions = row_start()
            .gap(space(1.))
            .child(other)
            .child(div().flex_1())
            .children(over)
            .children(front)
            .children([copy, delete]);
        div().px(space(4.)).py(space(3.)).child(actions).into_any_element()
    }

    /// The theme's colors for the sticker, and one of its own.
    fn inks(&self, nth: usize, now: Ink, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let ring = t.ring;
        let dot = |id: SharedString, name: SharedString, color: Hsla, on: bool| {
            let tip = name.clone();
            div()
                .id(id)
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .p(px(2.))
                .rounded_full()
                .border_2()
                .border_color(if on { t.primary } else { transparent_black() })
                .cursor_pointer()
                .hover(move |style| style.border_color(ring))
                .focus_visible(move |style| style.border_color(ring))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .child(
                    div()
                        .size(space(4.5))
                        .rounded_full()
                        .bg(color)
                        .border_1()
                        .border_color(t.foreground.opacity(0.2)),
                )
        };
        let roles = Tint::ALL.iter().map(|&role| {
            let ink = Ink::Of(role);
            dot(
                widgets::id(&["sticker-ink", role.slot()]),
                i18n::translate(role.name()),
                theme::ink(ink, cx),
                now == ink,
            )
            .on_click(move |_, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.ink = ink)))
        });
        let roles: Vec<_> = roles.collect();
        let own = widgets::button("sticker-mix", t!("Another color"), Some(IconName::Palette))
            .selected(self.mixing.is_some())
            .on_click(cx.listener(move |this, _, window, cx| this.mix(nth, window, cx)));
        col()
            .gap(space(2.5))
            .align_start()
            .child(row_start().flex_wrap().children(roles))
            .child(own)
            .children(self.mixing.as_ref().map(|(mixer, _)| mixer.clone()))
            .into_any_element()
    }
}

/// The row of `level`.
fn level_row(level: &Entity<Level>, t: &theme::Tokens, cx: &App) -> AnyElement {
    let name = level.read(cx).name();
    setting_row(name, None, vec![level.clone().into_any_element()], t)
}

/// `motif` as `sticker` has it, for a square that is so large on its `side`. `None` where there is nothing to draw.
fn picture(motif: &Motif, sticker: &Sticker, side: f32, cx: &App) -> Option<AnyElement> {
    let high = space(side * 0.7).to_pixels(theme::rem_size(cx));
    let wide = art::wide(motif, high, cx);
    let high = if wide > high { high * (high / wide) } else { high };
    let pose = art::Pose {
        flip: sticker.flip,
        turn: 0,
    };
    let (drawn, _) = art::motif(motif, high, pose, theme::ink(sticker.ink, cx), cx)?;
    Some(drawn)
}

/// The nine places of something that is called `name`, as they are on it, of which `now` is the one that is chosen.
fn spots(
    id: &'static str,
    name: SharedString,
    now: Spot,
    t: &theme::Tokens,
    choose: impl Fn(Spot, &mut App) + 'static,
) -> AnyElement {
    let (ring, over) = (t.ring, t.accent);
    let choose = Rc::new(choose);
    let place = |across: u8, down: u8| {
        let (spot, choose) = (Spot::of((across, down)), choose.clone());
        let on = spot == now;
        // Read from the right, what keeps to the start of the window is at its right.
        let seen = if i18n::is_rtl() { 2 - across } else { across };
        let name = i18n::translate(Spot::of((seen, down)).name());
        let tip = name.clone();
        let dot = div()
            .size(if on { space(2.5) } else { space(1.5) })
            .rounded_full()
            .bg(if on { t.primary } else { t.muted_foreground.opacity(0.6) });
        div()
            .id(widgets::id(&[id, spot.slot()]))
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .size(space(5.5))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .focus_visible(move |style| style.border_color(ring))
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(move |_, _, cx| choose(spot, cx))
            .child(dot)
    };
    let lines = (0..3_u8).map(|down| {
        row_start()
            .gap(px(2.))
            .children((0..3_u8).map(|across| place(across, down)))
    });
    let lines: Vec<Div> = lines.collect();
    col()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(name)
        .test_support()
        .p(px(2.))
        .rounded(theme::size::RADIUS)
        .border_1()
        .border_color(t.border)
        .gap(px(2.))
        .children(lines)
        .into_any_element()
}

/// Has `sticker` keep to `spot`, a little into the window from there.
fn keep_to(sticker: &mut Sticker, spot: Spot) {
    let usual = Sticker::new(sticker.draw.clone());
    let (across, down) = spot.at();
    sticker.at = spot;
    sticker.x = if across == 1 { 0 } else { usual.x };
    sticker.y = if down == 1 { 0 } else { usual.y };
}

/// The handles of the stickers, drawn over the window.
pub(crate) struct Handles {
    stick: Entity<Stick>,
    _heard: [Subscription; 2],
}

impl Handles {
    pub(crate) fn new(stick: Entity<Stick>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            _heard: [
                cx.observe(&stick, |_, _, cx| cx.notify()),
                cx.observe_global_in::<state::UiState>(window, |_, _, cx| cx.notify()),
            ],
            stick,
        }
    }
}

impl Render for Handles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.stick.update(cx, |stick, cx| stick.handles(&t, cx))
    }
}

impl Render for Stick {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if all(cx).is_empty() && !self.is_choosing(For::New) {
            self.choosing = Some(Self::chooser(For::New, window, cx));
        }
        let t = theme::tokens(cx).clone();
        col()
            .w_full()
            .gap(space(5.))
            .child(self.shelf(&t, cx))
            .children(self.chosen(&t, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_go_from_the_smallest_to_the_largest_and_back() {
        assert_eq!(size_at(Percent::NONE), *Sticker::SIZES.start());
        assert_eq!(size_at(Percent::ALL), *Sticker::SIZES.end());
        for percent in 0..=100 {
            let percent = Percent::new(percent);
            let back = size_of(size_at(percent));
            assert!(back.get().abs_diff(percent.get()) <= 1, "{percent:?}");
        }
    }

    #[test]
    fn half_of_the_turn_is_none() {
        assert_eq!(turn_at(HALF), 0);
        assert_eq!((turn_at(Percent::NONE), turn_at(Percent::ALL)), (-180, 180));
        assert_eq!(turn_of(-90).get(), 25);
    }

    #[test]
    fn a_spot_in_the_middle_is_the_middle() {
        let mut sticker = Sticker::new(Motif::parse("cat").expect("a sign"));
        keep_to(&mut sticker, Spot::Middle);
        assert_eq!((sticker.at, sticker.x, sticker.y), (Spot::Middle, 0, 0));
        keep_to(&mut sticker, Spot::Bottom);
        assert_eq!((sticker.x, sticker.y), (0, 24));
    }
}
