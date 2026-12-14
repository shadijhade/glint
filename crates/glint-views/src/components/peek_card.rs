//! The peek card: what a folder holds, shown beside a tab or a breadcrumb the pointer rests on.
//!
//! It shows the folder's name and path, what is in it in the head's words, and its make-up band, only from what is
//! already known: the listing of a tab that shows the folder, or the one the explorer read ahead. Nothing waits for
//! it and nothing is drawn for what is not known.
//!
//! It opens after [`DWELL`] of the pointer resting on its element, never takes the focus or the pointer, and goes
//! with the pointer leaving, a press, Escape, or a drag starting.
//!
//! A view keeps one [`PeekHost`] and draws each element that has a card through [`hover`].

use crate::components::pane_head::{holds, shares};
use crate::components::status_bar::summary::spectrum_sized;
use crate::explorer::{Explorer, KnownId, Listed};
use crate::kit::prelude::*;
use crate::{i18n, state, theme};
use glint_model::entries::{FileEntry, is_hidden};
use glint_model::location::Location;
use std::time::Duration;

/// How long the pointer rests on a tab or a crumb before its card opens.
pub const DWELL: Duration = Duration::from_millis(400);

/// How long a card stays after the pointer left, so that moving to the next element asking for the same card
/// (a crumb to its arrow) doesn't close and reopen it.
const GRACE: Duration = Duration::from_millis(90);

/// What an element asks the card to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Which card this is: two elements with one key (a crumb and its arrow) share the card.
    pub key: SharedString,
    /// The element the pointer is on (told apart from the other elements of the card, for `PeekHost::leave`).
    pub element: SharedString,
    /// The folder.
    pub location: Location,
    /// Its name as the element shows it.
    pub name: SharedString,
    /// A line under the rest (what pressing the element does), if any.
    pub hint: Option<SharedString>,
    /// Ask the explorer to read the folder ahead when nothing is known of it (a folder on disk; not a remote or
    /// an archive, which cost a connection or a copy).
    pub read_ahead: bool,
}

/// What the card says of the folder's contents.
#[derive(Clone, Debug, PartialEq)]
struct Facts {
    /// "6 folders · 15 files · 12.6 MB".
    words: SharedString,
    /// Its make-up: each kind's color and share, commonest first.
    band: Vec<(Hsla, f32)>,
    /// Where the listing's entries are, to tell a listing from another.
    at: usize,
    /// Whether hidden entries were included when computing these facts.
    show_hidden: bool,
}

impl Facts {
    /// What `listed` holds, in the head's words and colors (as a folder's row says it: `file_list::Peek`).
    fn of(listed: &Listed, show_hidden: bool) -> Facts {
        let visible: Vec<FileEntry>;
        let entries: &[FileEntry] = if show_hidden {
            &listed.entries
        } else {
            visible = listed.entries.iter().filter(|e| !is_hidden(e)).cloned().collect();
            &visible
        };
        let kinds = spectrum_sized(entries, None);
        let band = kinds
            .iter()
            .zip(shares(&kinds))
            .map(|(kind, share)| {
                let color = theme::hsl(
                    glint_model::num::nearest_f32(kind.group.hue),
                    glint_model::num::nearest_f32(kind.group.sat),
                    54.,
                )
                .opacity(0.85);
                (color, share)
            })
            .collect();
        Facts {
            words: holds(entries.len(), &kinds),
            band,
            at: listed.entries.as_ptr() as usize,
            show_hidden,
        }
    }
}

/// What is known of the folder at `location`: a tab that shows it, else what was read ahead, and its known folder id.
fn known(explorer: &Explorer, location: &Location, show_hidden: bool) -> (Option<Facts>, Option<KnownId>) {
    let known_id = explorer
        .known_folders()
        .iter()
        .find(|k| location.same(&Location::from_path(&k.path)))
        .map(|k| k.id);
    let shown = explorer
        .panes()
        .iter()
        .flat_map(|pane| pane.tabs.iter())
        .filter_map(|id| explorer.tab(*id))
        .filter(|tab| tab.find.is_none())
        .filter_map(|tab| tab.listing.as_ref())
        .find(|listed| listed.path.same(location));
    let listed = shown.or_else(|| {
        explorer
            .peeks()
            .into_iter()
            .find(|(peeked, _)| peeked.same(location))
            .map(|(_, listed)| listed)
    });
    (listed.map(|l| Facts::of(l, show_hidden)), known_id)
}

/// Keeps deep paths legible inside the compact card by eliding middle segments.
fn elide_middle(path: &str, max_chars: usize) -> String {
    let total = path.chars().count();
    if total <= max_chars || max_chars < 12 {
        return path.to_string();
    }
    let head = 16usize.min(max_chars / 2);
    let tail = max_chars.saturating_sub(head + 1);
    let start: String = path.chars().take(head).collect();
    let end: String = path.chars().skip(total - tail).collect();
    format!("{start}…{end}")
}

/// Cards must stay suppressed during drags, open menus, or Hop mode.
fn suppressed(cx: &App) -> bool {
    cx.has_active_drag()
        || crate::components::menus::showing(cx)
        || crate::components::tab_strip::menu::is_open(cx)
        || crate::components::hop::active()
}

/// A card on screen.
struct Shown {
    target: Target,
    known: Option<KnownId>,
    /// Where the pointer was when it opened: the card hangs by it.
    at: Point<Pixels>,
    facts: Option<Facts>,
    /// How many cards have opened, so that each one's arrival plays once.
    arrival: u64,
    /// Incremented when async prefetch facts arrive so lines fade in cleanly.
    facts_arrival: u64,
    /// Escape, taken while it is open ([`PeekHost::take_escape`]).
    _escape: Subscription,
}

/// The card, and the wait before it. One for a view; it draws nothing while no card is open.
pub struct PeekHost {
    explorer: Entity<Explorer>,
    /// The elements the pointer is on (of one card: another card starts over) ...
    hovering: Vec<SharedString>,
    /// ... and the wait before the card opens (or, for a card that is open, before it closes after the pointer left).
    wait: Option<Task<()>>,
    /// The card waiting to open.
    pending: Option<SharedString>,
    shown: Option<Shown>,
    arrivals: u64,
    /// The elements [`hover`] drew this frame (the view draws them before it draws the host).
    drawn: Vec<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Gives `element` the card of `target` while the pointer rests on it.
pub fn hover<E: StatefulInteractiveElement>(element: E, host: &Entity<PeekHost>, target: Target, cx: &mut App) -> E {
    host.update(cx, |host, _| host.drawn.push(target.element.clone()));
    let host = host.downgrade();
    element.on_hover(move |hovered, window, cx| {
        host.update(cx, |host, cx| {
            if *hovered {
                host.enter(target.clone(), window, cx);
            } else {
                host.leave(&target.element, cx);
            }
        })
        .ok();
    })
}

impl PeekHost {
    /// A host reading `explorer`.
    pub fn new(explorer: Entity<Explorer>, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            // What was read ahead arrives: an open card fills in. (Nothing is worked out while no card is open.) A
            // folder read ahead is said as an event of its own, a folder opened as a change of the explorer.
            cx.observe(&explorer, |this, _, cx| this.refresh(cx)),
            cx.subscribe(&explorer, |this, _, event: &crate::explorer::ExplorerEvent, cx| {
                if matches!(event, crate::explorer::ExplorerEvent::PrefetchReady) {
                    this.refresh(cx);
                }
            }),
            cx.observe_global::<state::UiState>(PeekHost::refresh),
        ];
        PeekHost {
            explorer,
            hovering: Vec::new(),
            wait: None,
            pending: None,
            shown: None,
            arrivals: 0,
            drawn: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The pointer came onto an element that has a card: it opens after [`DWELL`] (at once when the card for this
    /// key is already open).
    fn enter(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        // A drag, open menu, or Hop mode suppresses peek cards.
        if suppressed(cx) {
            self.hide(cx);
            return;
        }
        let same_card = self
            .shown
            .as_ref()
            .map(|shown| &shown.target.key)
            .or(self.pending.as_ref())
            == Some(&target.key);
        if !same_card {
            self.hovering.clear();
        }
        if !self.hovering.contains(&target.element) {
            self.hovering.push(target.element.clone());
        }
        if self.shown.as_ref().is_some_and(|shown| shown.target.key == target.key) {
            // The same card, from another element of it: it stays, and the pending close is dropped.
            self.wait = None;
            return;
        }
        if self.shown.is_none() && self.pending.as_ref() == Some(&target.key) {
            // The same card, still waiting to open: its dwell goes on.
            return;
        }
        // Another card: the old one goes now, the new one comes after its dwell.
        if self.shown.take().is_some() {
            cx.notify();
        }
        self.pending = Some(target.key.clone());
        self.wait = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DWELL).await;
            this.update_in(cx, |this, window, cx| this.open(target, window, cx))
                .ok();
        }));
    }

    /// The pointer left `element`. Its card goes a moment later, unless the pointer is on another element of the
    /// card by then (a crumb's arrow, say).
    fn leave(&mut self, element: &str, cx: &mut Context<Self>) {
        let Some(at) = self.hovering.iter().position(|e| e == element) else {
            return;
        };
        self.hovering.remove(at);
        if !self.hovering.is_empty() {
            return;
        }
        if self.shown.is_none() {
            self.pending = None;
            // Not open yet: the wait is over.
            self.wait = None;
            return;
        }
        self.wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GRACE).await;
            this.update(cx, PeekHost::hide).ok();
        }));
    }

    /// Closes the card and forgets the wait: a press, Escape, a drag, the view moving on.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.hovering.clear();
        self.pending = None;
        self.wait = None;
        if self.shown.take().is_some() {
            cx.notify();
        }
    }

    /// Whether a card is on screen.
    #[cfg(test)]
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    fn open(&mut self, target: Target, window: &Window, cx: &mut Context<Self>) {
        self.wait = None;
        self.pending = None;
        if suppressed(cx) {
            return;
        }
        let show_hidden = state::settings(cx).show_hidden;
        let (facts, known_id) = known(self.explorer.read(cx), &target.location, show_hidden);
        // Nothing known of it: have it read ahead, and the card fills in when it arrives.
        if facts.is_none()
            && target.read_ahead
            && let Location::Disk(folder) = &target.location
        {
            self.explorer
                .update(cx, |explorer, cx| explorer.prefetch_folder(folder, cx));
        }
        self.arrivals += 1;
        let facts_arrival = u64::from(facts.is_some());
        self.shown = Some(Shown {
            target,
            known: known_id,
            at: window.mouse_position(),
            facts,
            arrival: self.arrivals,
            facts_arrival,
            _escape: Self::take_escape(window, cx),
        });
        cx.notify();
    }

    /// While a card is open in `window`, Escape closes it and does nothing else, wherever the keyboard is. It is taken
    /// before the key bindings and the views, as the window is minimized by an Escape that none of them uses.
    fn take_escape(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let (this, ours) = (cx.weak_entity(), window.window_handle().window_id());
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && window.window_handle().window_id() == ours {
                // What has opened over the card since is closed first, by the same key.
                if !suppressed(cx) && !window.has_active_dialog(cx) {
                    cx.stop_propagation();
                }
                this.update(cx, PeekHost::hide).ok();
            }
        })
    }

    /// What is known of the folder changed (a listing arrived): the open card says it, if it is new.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref() else {
            return;
        };
        let show_hidden = state::settings(cx).show_hidden;
        let (facts, known_id) = known(self.explorer.read(cx), &shown.target.location, show_hidden);
        if facts != shown.facts || known_id != shown.known {
            if let Some(shown) = self.shown.as_mut() {
                if facts.is_some() && shown.facts != facts {
                    shown.facts_arrival = shown.facts_arrival.saturating_add(1);
                }
                shown.facts = facts;
                shown.known = known_id;
            }
            cx.notify();
        }
    }

    /// The card's words for a screen reader: name, path, what it holds.
    fn describe(shown: &Shown) -> String {
        // The path is said as text.
        let mut parts = vec![shown.target.name.to_string(), shown.target.location.text().into_owned()];
        parts.extend(shown.facts.iter().map(|facts| facts.words.to_string()));
        parts.extend(shown.target.hint.iter().map(ToString::to_string));
        i18n::join(&parts, i18n::Separator::Comma)
    }
}

/// The folder's picture: a known folder's own, or a plain one.
fn folder_art(known: Option<KnownId>, cx: &App) -> Div {
    if let Some(id) = known {
        crate::art::known_folder(id, px(20.), cx)
    } else {
        use glint_model::entries::{RawEntry, with_details};
        use glint_model::file_types::kind_of;
        let entry = with_details(
            RawEntry {
                dir: true,
                ..Default::default()
            },
            "",
        );
        let color = theme::kind_tone(kind_of(&entry), cx).color;
        crate::art::folder(px(20.), color, None, cx)
    }
}

/// The folder's make-up as a band of its kinds' colors over the words that count them.
fn facts_block(facts: &Facts, arrival: u64, reduce: bool, t: &theme::Tokens) -> AnyElement {
    let band = row_start()
        .id("peek-card-band")
        .w_full()
        .h(px(4.))
        .gap(px(1.))
        .children(facts.band.iter().map(|(color, share)| {
            div()
                .h_full()
                .flex_shrink(1.)
                .w(relative(*share))
                .rounded_full()
                .bg(*color)
        }));
    let words = div()
        .id("peek-card-words")
        .max_w_full()
        .truncate()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(crate::kit::rtl_line(facts.words.clone()));
    let inner = col().w_full().gap(space(1.)).child(band).child(words);
    if reduce || arrival <= 1 {
        inner.into_any_element()
    } else {
        inner
            .with_animation(
                ("peek-card-facts-in", arrival),
                Animation::new(theme::motion::FAST).with_easing(theme::motion::enter),
                |el, delta| el.opacity(0.35 + 0.65 * delta),
            )
            .into_any_element()
    }
}

/// The line that says what a click does, under a rule.
fn hint_row(hint: SharedString, rtl: bool, t: &theme::Tokens) -> Stateful<Div> {
    row_start()
        .id("peek-card-hint")
        .w_full()
        .pt(space(1.))
        .mt(space(0.5))
        .border_t_1()
        .border_color(t.stroke)
        .items_center()
        .gap(space(1.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(
            icon(if rtl {
                IconName::ChevronLeft
            } else {
                IconName::ChevronRight
            })
            .size_3()
            .flex_none(),
        )
        .child(div().flex_1().min_w_0().truncate().child(hint))
}

impl PeekHost {
    /// GPUI says nothing when an element stops being drawn (a tab closed or shown, the crumbs of a folder left), so
    /// the pointer has left the elements this frame didn't draw.
    fn forget_undrawn(&mut self, cx: &mut Context<Self>) {
        let drawn = std::mem::take(&mut self.drawn);
        let before = self.hovering.len();
        self.hovering.retain(|element| drawn.contains(element));
        if self.hovering.len() < before && self.hovering.is_empty() {
            self.hide(cx);
        }
    }
}

/// Where the card sits against the point it opens at: which corner it hangs from, and how far off it is.
fn placement(rtl: bool, is_tab: bool) -> (Anchor, f32, f32) {
    match (rtl, is_tab) {
        (false, true) => (Anchor::TopLeft, 24., 6.),
        (true, true) => (Anchor::TopRight, -24., 6.),
        (false, false) => (Anchor::TopLeft, 12., 22.),
        (true, false) => (Anchor::TopRight, -12., 22.),
    }
}

/// The card: the picture and name, the path, what is known of the folder, and the hint.
fn card(shown: &Shown, rtl: bool, reduce: bool, t: &theme::Tokens, cx: &App) -> impl IntoElement + Styled + 'static {
    let folder_art = folder_art(shown.known, cx);
    let facts_block = shown
        .facts
        .as_ref()
        .map(|facts| facts_block(facts, shown.facts_arrival, reduce, t));
    col()
        .id("peek-card")
        .role(Role::Tooltip)
        .aria_label(PeekHost::describe(shown))
        .test_support()
        .align_start()
        .gap(space(1.))
        .min_w(rems(13.))
        .max_w(rems(22.))
        .px(space(3.))
        .py(space(2.5))
        .rounded(theme::size::RADIUS_LG)
        .border_1()
        .border_color(t.stroke)
        .bg(t.popover)
        .text_color(t.popover_foreground)
        .shadow(theme::elevation::floating(cx))
        .child(
            row_start()
                .w_full()
                .items_center()
                .gap(space(1.5))
                .child(folder_art.flex_none())
                .child(
                    div()
                        .id("peek-card-name")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(theme::size::SM)
                        .font_weight(FontWeight::MEDIUM)
                        .child(isolate(shown.target.name.clone())),
                ),
        )
        .child(
            div()
                .id("peek-card-path")
                .max_w_full()
                .truncate()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                // The path is shown as text.
                .child(isolate(elide_middle(&shown.target.location.text(), 48))),
        )
        .children(facts_block)
        .children(shown.target.hint.clone().map(|hint| hint_row(hint, rtl, t)))
}

/// The card arriving readable from its first frame, by GPU offset rather than layout shift.
fn arriving(card: impl IntoElement + Styled + 'static, arrival: u64, reduce: bool) -> AnyElement {
    if reduce {
        return card.into_any_element();
    }
    card.with_animation(
        ("peek-card-in", arrival),
        Animation::new(theme::motion::FAST).with_easing(theme::motion::enter),
        |card, delta| {
            card.opacity(0.35 + 0.65 * delta)
                .paint_offset(px(0.), px(4. * (1. - delta)))
        },
    )
    .into_any_element()
}

impl Render for PeekHost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.forget_undrawn(cx);
        if suppressed(cx) {
            return div().hidden().into_any_element();
        }
        let Some(shown) = self.shown.as_ref() else {
            return div().hidden().into_any_element();
        };
        let t = theme::tokens(cx).clone();
        let rtl = i18n::is_rtl();
        let (anchor, dx, dy) = placement(rtl, shown.target.element.starts_with("tab-"));
        let reduce = cx.reduce_motion();
        let card = arriving(card(shown, rtl, reduce, &t, cx), shown.arrival, reduce);
        deferred(
            anchored()
                .position(shown.at)
                .anchor(anchor)
                .offset(point(px(dx), px(dy)))
                .snap_to_window_with_margin(px(8.))
                .child(card),
        )
        .with_priority(Z_PEEK)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests;
