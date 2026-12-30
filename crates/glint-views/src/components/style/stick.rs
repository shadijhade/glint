//! Stickers: what is stuck on the window, moved, sized and turned where it is.
//!
//! The panel ([`Stick`]) lists them and has what there is to choose about the chosen one. While it shows, each of them can be
//! taken hold of in the window itself ([`Stick::handles`]).

use super::choose::{Chooser, Chosen};
use super::point::begins_at;
use crate::components::settings::level::Level;
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets::{self, setting_row, stacked_row};
use crate::kit::prelude::*;
use crate::{art, i18n, state, t, theme};
use glint_model::num::{nearest_f64, saturating_i16, saturating_u8, saturating_u16};
use glint_model::store::Settings;
use glint_model::style::{Ink, Motif, Moves, Role as Tint, Spot, StickOn, Sticker, Stickers};
use glint_model::wallpaper::Percent;
use std::cell::Cell;
use std::rc::Rc;

/// Half way: not turned at all.
const HALF: Percent = Percent::new(50);
/// How large the dot is that a sticker is sized or turned by.
const DOT: f32 = 14.;
/// How far over its outline the dot is that a sticker is turned by.
const TURN_AT: f32 = 26.;
/// How far a new one is from the one before it, so that it isn't on it.
const APART: i16 = 28;
/// How far an arrow moves one with Shift. Without it, a pixel.
const STRIDE: f32 = 10.;

/// What the pointer holds a sticker by.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// Itself: how far from its corner.
    Whole(Point<Pixels>),
    /// The dot that sizes it: how far that was from its middle, and how large it was.
    Size(f32, u16),
    /// The dot that turns it: at which angle that was, and how far it was turned.
    Turn(f32, i16),
}

/// The stickers there are, and what there is to choose about one.
pub(crate) struct Stick {
    /// What a sticker that is taken hold of in the window has the keyboard in: the page of whoever shows this.
    focus: FocusHandle,
    /// The one that is being changed, by its place among them.
    chosen: Option<usize>,
    /// What a new one is chosen in, while it is open, or another picture for the chosen one.
    choosing: Option<(bool, Entity<Chooser>, Subscription)>,
    /// How large, how far turned and how plain the chosen one is.
    levels: Option<[Entity<Level>; 3]>,
    mixing: Option<(Entity<Mixer>, Subscription)>,
    held: Option<Hold>,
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
            choosing: None,
            levels: None,
            mixing: None,
            held: None,
            from: Rc::default(),
            _settings: cx.observe_global_in::<state::UiState>(window, |this, _, cx| {
                if this.chosen.is_some_and(|nth| nth >= all(cx).len()) {
                    this.choose(None, cx);
                }
                cx.notify();
            }),
        }
    }

    /// Shows what there is to choose about sticker `nth`.
    fn choose(&mut self, nth: Option<usize>, cx: &mut Context<Self>) {
        if self.chosen != nth {
            self.mixing = None;
            self.choosing = None;
            self.levels = nth.map(|nth| Self::levels_of(nth, cx));
            self.chosen = nth;
        }
        cx.notify();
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

    /// Opens what a sticker is chosen in: a new one, or (`anew`) another picture for the chosen one. Closes it when it is
    /// open.
    fn open_chooser(&mut self, anew: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing.take().is_none_or(|(open, ..)| open != anew) {
            self.choosing = Some(Self::chooser(anew, window, cx));
        }
        cx.notify();
    }

    fn chooser(anew: bool, window: &mut Window, cx: &mut Context<Self>) -> (bool, Entity<Chooser>, Subscription) {
        let chooser = cx.new(|cx| Chooser::new(false, window, cx));
        let heard = cx.subscribe(&chooser, move |this, _, Chosen(motif): &Chosen, cx| {
            this.take(anew, motif.clone(), cx);
        });
        (anew, chooser, heard)
    }

    /// Sticks `motif` on the window, or puts it in the place of the chosen one's.
    fn take(&mut self, anew: bool, motif: Motif, cx: &mut Context<Self>) {
        if let Some(nth) = self.chosen.filter(|_| anew) {
            state::update(cx, |s| change(s, nth, |sticker| sticker.draw = motif));
            return;
        }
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

    fn duplicate(&mut self, nth: usize, cx: &mut Context<Self>) {
        let Some(mut twin) = all(cx).get(nth).cloned().filter(|_| all(cx).len() < Stickers::MOST) else {
            return;
        };
        (twin.x, twin.y) = (twin.x.saturating_add(APART), twin.y.saturating_add(APART));
        state::update(cx, |s| s.style.stickers = s.style.stickers.with(|all| all.push(twin)));
        self.choose(Some(all(cx).len().saturating_sub(1)), cx);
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

    /// What a key does to the chosen one: the arrows move it, Delete takes it off and Ctrl+D sticks another like it on. Whether
    /// it was one of those.
    pub(crate) fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(nth) = self.chosen else {
            return false;
        };
        let keys = event.keystroke.modifiers;
        let far = if keys.shift { STRIDE } else { 1. };
        let by = match event.keystroke.key.as_str() {
            "d" if keys.control && !keys.alt && !keys.shift => {
                self.duplicate(nth, cx);
                return true;
            }
            _ if keys.control || keys.alt || keys.platform => return false,
            "delete" | "backspace" => {
                self.remove(nth, cx);
                return true;
            }
            "left" => (-far, 0.),
            "right" => (far, 0.),
            "up" => (0., -far),
            "down" => (0., far),
            _ => return false,
        };
        let Some(mut sticker) = all(cx).get(nth).cloned() else {
            return false;
        };
        if let Some(place) = art::sticker_box(&sticker, cx) {
            art::put_sticker(&mut sticker, place.origin + point(px(by.0), px(by.1)), cx);
            state::update(cx, |s| change(s, nth, |held| *held = sticker));
        }
        true
    }

    fn remove(&mut self, nth: usize, cx: &mut Context<Self>) {
        self.choose(None, cx);
        state::update(cx, |s| {
            s.style.stickers = s.style.stickers.with(|all| {
                if nth < all.len() {
                    all.remove(nth);
                }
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
        let chooser = self
            .choosing
            .as_ref()
            .filter(|(anew, ..)| !anew)
            .map(|(_, chooser, _)| chooser.clone());
        if let Some(chooser) = chooser.clone().filter(|_| stickers.is_empty()) {
            let hint =
                t!("A cat on the sidebar, a rocket behind the files, your name in the corner: put anything anywhere.");
            let first = stacked_row(t!("Add a sticker"), Some(hint), chooser.into_any_element(), t);
            return widgets::section("stickers", t!("Stickers"), None, vec![first], t);
        }
        let add = widgets::button("sticker-add", t!("Add a sticker"), Some(IconName::Plus))
            .selected(self.choosing.as_ref().is_some_and(|(anew, ..)| !anew))
            .disabled(full)
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(false, window, cx)))
            .into_any_element();
        let hint =
            t!("Drag them in the window. The dots size them and turn them, and the arrow keys move the chosen one.");
        let mut rows = vec![stacked_row(t!("On your window"), Some(hint), add, t)];
        if let Some(chooser) = chooser {
            rows.push(div().p(space(4.)).child(chooser).into_any_element());
        }
        if !tiles.is_empty() {
            let tiles = row_start()
                .id("stickers-shelf")
                .role(Role::RadioGroup)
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
        let high = space(SIDE * 0.7).to_pixels(theme::rem_size(cx));
        let wide = art::wide(&sticker.draw, high, cx);
        let high = if wide > high { high * (high / wide) } else { high };
        let pose = art::Pose {
            flip: sticker.flip,
            turn: 0,
        };
        let (drawn, _) = art::motif(&sticker.draw, high, pose, theme::ink(sticker.ink, cx), cx)?;
        let on = self.chosen == Some(nth);
        let (over, ring) = (t.accent, t.ring);
        Some(
            div()
                .id(("sticker", nth))
                .role(Role::RadioButton)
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    let nth = (this.chosen != Some(nth)).then_some(nth);
                    this.choose(nth, cx);
                }))
                .child(drawn)
                .into_any_element(),
        )
    }

    /// What there is to choose about the chosen one.
    fn chosen(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let nth = self.chosen?;
        let sticker = all(cx).get(nth)?.clone();
        let [size, turn, strength] = self.levels.clone()?;
        let level = |level: Entity<Level>, cx: &App| {
            let name = level.read(cx).name();
            setting_row(name, None, vec![level.into_any_element()], t)
        };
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
        let other = widgets::button("sticker-other", t!("Another picture"), None)
            .selected(self.choosing.as_ref().is_some_and(|(anew, ..)| *anew))
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(true, window, cx)))
            .into_any_element();
        let copy = widgets::icon_button("sticker-copy", IconName::Copy, t!("Duplicate"))
            .on_click(cx.listener(move |this, _, _, cx| this.duplicate(nth, cx)))
            .into_any_element();
        let delete = widgets::icon_button("sticker-delete", IconName::Trash, t!("Remove the sticker"))
            .on_click(cx.listener(move |this, _, _, cx| this.remove(nth, cx)))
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
            .children([copy, delete])
            .into_any_element();
        let mut rows = vec![div().px(space(4.)).py(space(3.)).child(actions).into_any_element()];
        if let Some((_, chooser, _)) = self.choosing.as_ref().filter(|(anew, ..)| *anew) {
            rows.push(div().p(space(4.)).child(chooser.clone()).into_any_element());
        }
        rows.push(stacked_row(t!("Where in the window"), None, layers, t));
        rows.push(setting_row(
            t!("Keeps to"),
            Some(t!("The place it stays at when the window gets another size")),
            vec![Self::spots(nth, sticker.at, t)],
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
        rows.push(level(size, cx));
        if art::turns(&sticker.draw) {
            rows.push(level(turn, cx));
        }
        rows.push(level(strength, cx));
        rows.push(Self::moves(nth, sticker.moves, t, cx));
        if !matches!(sticker.draw, Motif::Emoji(_)) {
            rows.push(stacked_row(
                t!("Color of the sticker"),
                None,
                self.inks(nth, sticker.ink, t, cx),
                t,
            ));
        }
        Some(widgets::section("sticker", t!("This sticker"), None, rows, t))
    }

    /// How a sticker moves.
    fn moves(nth: usize, now: Moves, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let all = Moves::ALL.iter().map(|moves| (*moves, i18n::translate(moves.name())));
        let moves = widgets::segmented(
            "sticker-moves",
            t!("Motion"),
            &now,
            all.collect(),
            move |moves, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.moves = moves)),
            cx,
        );
        stacked_row(t!("Motion"), None, moves, t)
    }

    /// The nine places a sticker can keep to, as they are in the window.
    fn spots(nth: usize, now: Spot, t: &theme::Tokens) -> AnyElement {
        let (ring, over) = (t.ring, t.accent);
        let lines = (0..3_u8).map(|down| {
            row_start().gap(px(2.)).children((0..3_u8).map(move |across| {
                let spot = Spot::of((across, down));
                let on = spot == now;
                // Read from the right, what keeps to the start of the window is at its right.
                let seen = if i18n::is_rtl() { 2 - across } else { across };
                let name = i18n::translate(Spot::of((seen, down)).name());
                let tip = name.clone();
                div()
                    .id(widgets::id(&["sticker-at", spot.slot()]))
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
                    .on_click(move |_, _, cx| state::update(cx, |s| change(s, nth, |sticker| keep_to(sticker, spot))))
                    .child(
                        div()
                            .size(if on { space(2.5) } else { space(1.5) })
                            .rounded_full()
                            .bg(if on { t.primary } else { t.muted_foreground.opacity(0.6) }),
                    )
            }))
        });
        col()
            .id("sticker-at")
            .role(Role::RadioGroup)
            .aria_label(t!("Keeps to"))
            .test_support()
            .p(px(2.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .gap(px(2.))
            .children(lines)
            .into_any_element()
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

impl Drop for Stick {
    fn drop(&mut self) {
        if self.held.is_some() {
            art::hold_stickers(false);
        }
    }
}

/// Has `sticker` keep to `spot`, a little into the window from there.
fn keep_to(sticker: &mut Sticker, spot: Spot) {
    let usual = Sticker::new(sticker.draw.clone());
    let (across, down) = spot.at();
    sticker.at = spot;
    sticker.x = if across == 1 { 0 } else { usual.x };
    sticker.y = if down == 1 { 0 } else { usual.y };
}

/// What there is to take hold of in the window.
impl Stick {
    /// The stickers' outlines over the window, to be dragged, sized and turned.
    pub(crate) fn handles(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let from = self.from.get();
        let boxes: Vec<_> = all(cx)
            .iter()
            .enumerate()
            .filter_map(|(nth, sticker)| Some((nth, art::sticker_box(sticker, cx)?, art::turns(&sticker.draw))))
            .collect();
        let handles: Vec<AnyElement> = boxes
            .into_iter()
            .map(|(nth, place, turns)| {
                let place = Bounds::new(place.origin - from, place.size);
                self.handle(nth, place, turns, t, cx)
            })
            .collect();
        div()
            .absolute()
            .inset_0()
            .child(begins_at(&self.from))
            .child(self.follows(cx))
            .children(handles)
            .into_any_element()
    }

    /// The outline of sticker `nth`, which is at `place`.
    fn handle(
        &self,
        nth: usize,
        place: Bounds<Pixels>,
        turns: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = self.chosen == Some(nth);
        let over = t.primary;
        let grab = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            this.focus.focus(window, cx);
            this.choose(Some(nth), cx);
            let place = all(cx).get(nth).and_then(|sticker| art::sticker_box(sticker, cx));
            if let Some(place) = place {
                this.hold(Some(Hold::Whole(event.position - place.origin)));
            }
            cx.stop_propagation();
        });
        let outline = div()
            .id(("sticker-handle", nth))
            .role(Role::Group)
            .aria_label(t!("Drag the sticker"))
            .test_support()
            .absolute()
            .left(place.left())
            .top(place.top())
            .w(place.size.width.max(px(DOT)))
            .h(place.size.height.max(px(DOT)))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_dashed()
            .border_color(if on { over } else { transparent_black() })
            .hover(move |style| style.border_color(over))
            .occlude()
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(MouseButton::Left, grab);
        if !on {
            return outline.into_any_element();
        }
        let dot = |id: &'static str, name: SharedString, cursor: CursorStyle| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .test_support()
                .absolute()
                .size(px(DOT))
                .rounded_full()
                .bg(t.background)
                .border_2()
                .border_color(over)
                .shadow(theme::elevation::raised(cx))
                .occlude()
                .cursor(cursor)
        };
        let sizes = dot("sticker-sizes", t!("Size"), CursorStyle::ResizeUpLeftDownRight)
            .right(px(-DOT / 2.))
            .bottom(px(-DOT / 2.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some((sticker, middle)) = Self::seen(nth, cx) {
                        this.hold(Some(Hold::Size(far(event.position - middle), sticker.size)));
                    }
                    cx.stop_propagation();
                }),
            );
        let turning = turns.then(|| {
            dot("sticker-turns", t!("Turn"), CursorStyle::ClosedHand)
                .left(place.size.width / 2. - px(DOT / 2.))
                .top(px(-TURN_AT))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        if let Some((sticker, middle)) = Self::seen(nth, cx) {
                            this.hold(Some(Hold::Turn(angle(event.position - middle), sticker.turn)));
                        }
                        cx.stop_propagation();
                    }),
                )
        });
        outline.child(sizes).children(turning).into_any_element()
    }

    /// Notes what the pointer holds a sticker by. Meanwhile none of them moves.
    fn hold(&mut self, hold: Option<Hold>) {
        art::hold_stickers(hold.is_some());
        self.held = hold;
    }

    /// Sticker `nth` and where its middle is in the window.
    fn seen(nth: usize, cx: &App) -> Option<(Sticker, Point<Pixels>)> {
        let sticker = all(cx).get(nth)?.clone();
        let place = art::sticker_box(&sticker, cx)?;
        Some((sticker, place.center()))
    }

    /// Follows the pointer wherever it is while it holds a sticker.
    fn follows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (held, this) = (self.held.is_some(), cx.weak_entity());
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                if !held {
                    return;
                }
                let up = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        this.update(cx, |this, cx| this.dragged(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        up.update(cx, |this, cx| {
                            this.hold(None);
                            cx.notify();
                        })
                        .ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((nth, hold)) = self.chosen.zip(self.held) else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            // A button let go outside the window never said so.
            self.hold(None);
            cx.notify();
            return;
        }
        let Some((mut sticker, middle)) = Self::seen(nth, cx) else {
            return;
        };
        match hold {
            Hold::Whole(at) => art::put_sticker(&mut sticker, event.position - at, cx),
            Hold::Size(from, size) => {
                let by = far(event.position - middle) / from.max(1.);
                sticker.size = sized(size, by);
                // It grows about its middle.
                keep_middle(&mut sticker, middle, cx);
            }
            Hold::Turn(from, turn) => {
                let by = (angle(event.position - middle) - from).to_degrees();
                sticker.turn = turned(turn, by, event.modifiers.shift);
                keep_middle(&mut sticker, middle, cx);
            }
        }
        state::update(cx, |s| change(s, nth, |held| *held = sticker));
    }
}

/// Puts `sticker` where its middle is at `middle` in the window.
fn keep_middle(sticker: &mut Sticker, middle: Point<Pixels>, cx: &App) {
    if let Some(place) = art::sticker_box(sticker, cx) {
        let corner = point(middle.x - place.size.width / 2., middle.y - place.size.height / 2.);
        art::put_sticker(sticker, corner, cx);
    }
}

/// How far `way` goes.
fn far(way: Point<Pixels>) -> f32 {
    f32::from(way.x).hypot(f32::from(way.y))
}

/// The angle `way` goes at.
fn angle(way: Point<Pixels>) -> f32 {
    f32::from(way.y).atan2(f32::from(way.x))
}

/// `size` made `by` times as large, as far as stickers go.
fn sized(size: u16, by: f32) -> u16 {
    saturating_u16((nearest_f64(size) * f64::from(by)).round()).clamp(*Sticker::SIZES.start(), *Sticker::SIZES.end())
}

/// `turn` and `by` degrees more, from half a turn back to half a turn on. Near a quarter turn it is one, and `stepped` it goes
/// by fifteen degrees.
fn turned(turn: i16, by: f32, stepped: bool) -> i16 {
    /// How near.
    const NEAR: i16 = 4;
    let turned = saturating_i16((f64::from(turn) + f64::from(by)).round());
    let turned = (turned + 180).rem_euclid(360) - 180;
    let nearest = |step: i16| saturating_i16((f64::from(turned) / f64::from(step)).round() * f64::from(step));
    if stepped {
        nearest(15)
    } else if (turned - nearest(90)).abs() <= NEAR {
        nearest(90)
    } else {
        turned
    }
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
        if all(cx).is_empty() && self.choosing.as_ref().is_none_or(|(anew, ..)| *anew) {
            self.choosing = Some(Self::chooser(false, window, cx));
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
    fn half_of_the_turn_is_none_and_a_quarter_holds() {
        assert_eq!(turn_at(HALF), 0);
        assert_eq!((turn_at(Percent::NONE), turn_at(Percent::ALL)), (-180, 180));
        assert_eq!(turn_of(-90).get(), 25);
        assert_eq!(turned(0, 87., false), 90);
        assert_eq!(turned(0, 80., false), 80);
        assert_eq!(turned(0, 80., true), 75);
        assert_eq!(turned(170, 30., false), -160);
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
