//! The list of plugins: a line for each, all equally high.

use super::ask;
use super::icons::{Of, icon_of};
use super::model::{Coming, Known, Market, Work};
use super::view::{MarketView, Place, is_narrow};
use crate::components::settings::widgets;
use crate::dialogs::plugin::faults;
use crate::kit::prelude::*;
use crate::kit::{one_line, spoken};
use crate::{i18n, t, theme};
use glint_core::plugins::Found;
use glint_model::format::{format_count, plural_sentence};
use glint_model::plugins::market::{Offer, Origin, Standing};
use glint_model::plugins::{Added, Plugin};
use std::ops::Range;

/// How high a line is.
const LINE: Rems = rems(3.875);

/// How wide the end of a line is, which has what can be done with the plugin. In a narrow window it is as wide as that.
const CONTROL: f32 = 28.;

/// Who a plugin is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    Glint,
    Community,
    /// The person, or another program, put it among the plugins.
    Person,
}

impl By {
    /// Who made `known`. `None` when it came from the marketplace and isn't listed there anymore.
    pub(super) fn maker_of(known: &Known) -> Option<Self> {
        let is_own = |found: &Found| found.origin == Origin::Folder;
        match (known.offer, known.found) {
            (
                Some(Offer {
                    is_from_glint: true, ..
                }),
                _,
            ) => Some(Self::Glint),
            (Some(_), _) => Some(Self::Community),
            (None, Some(found)) if is_own(found) => Some(Self::Person),
            (None, _) => None,
        }
    }

    pub(super) fn words(self) -> SharedString {
        match self {
            Self::Glint => "Glint".into(),
            Self::Community => t!("Community"),
            Self::Person => t!("Your own"),
        }
    }

    /// The small label beside a plugin's name.
    pub(super) fn badge(self, t: &theme::Tokens) -> Div {
        let (color, fill) = match self {
            Self::Glint => (t.primary, t.primary.opacity(0.12)),
            // Seen over the shade of a line that the pointer is on, too.
            Self::Community | Self::Person => (t.muted_foreground, t.muted_foreground.opacity(0.14)),
        };
        row_start()
            .flex_none()
            .gap(space(1.))
            .px(space(1.5))
            .rounded_full()
            .bg(fill)
            .text_size(theme::size::XXS)
            .text_color(color)
            .when(self == Self::Glint, |badge| {
                badge.child(icon(IconName::Check).size_3().text_color(color))
            })
            .child(self.words())
    }
}

/// What there is to say of a plugin in its line.
struct Line {
    name: SharedString,
    by: Option<By>,
    /// What is under its name.
    words: SharedString,
    /// Whether that is what is wrong with it.
    is_fault: bool,
    /// Whether its update waits for a question.
    wants_more: bool,
    /// Whether it is on this PC and switched off.
    is_off: bool,
    /// How often it was installed, where that is of interest.
    count: Option<usize>,
}

impl Line {
    /// That of `known` in the list of `place`.
    fn of(place: Place, known: &Known, market: &Market, cx: &App) -> Self {
        let (words, is_fault) = says(known, place);
        let is_offered = !matches!(place, Place::Installed | Place::Updates);
        let count = known.offer.filter(|_| is_offered).and_then(|offer| {
            let count = market.list()?.counts.of(&offer.id);
            usize::try_from(count).ok().filter(|count| *count > 0)
        });
        let is_question = |offer| market.is_question(offer, cx);
        Self {
            name: known.name(),
            by: By::maker_of(known),
            words,
            is_fault,
            wants_more: place == Place::Updates && known.offer.is_some_and(is_question),
            is_off: place == Place::Installed && known.found.is_some_and(|found| !found.is_on),
            count,
        }
    }

    /// All of it but the name, as a screen reader is told it.
    fn said(&self) -> Vec<SharedString> {
        let count = self.count;
        let count = count.map(|count| plural_sentence(count, "{n} download", "{n} downloads", &[]).into());
        let more = self.wants_more.then(|| t!("It wants more than you allowed before."));
        let said = [Some(self.words.clone()), self.by.map(By::words), count, more];
        said.into_iter().flatten().filter(|words| !words.is_empty()).collect()
    }

    /// The name, who made it, and that its update waits.
    fn title(&self, t: &theme::Tokens) -> Div {
        let name = div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(self.name.clone());
        let waits = self.wants_more.then(|| {
            div()
                .flex_none()
                .text_size(theme::size::XXS)
                .text_color(t.warning)
                .child(t!("Wants more"))
        });
        align_row(2.)
            .min_w_0()
            .child(name)
            .children(self.by.map(|by| by.badge(t)))
            .children(waits)
    }
}

/// How often a plugin was installed.
fn installed(count: usize, t: &theme::Tokens) -> Div {
    align_row(1.)
        .flex_none()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(icon(IconName::Download).size_3())
        .child(format_count(count))
}

/// What a line says under the plugin's name, and whether that is a fault.
fn says(known: &Known, place: Place) -> (SharedString, bool) {
    if let Some(trouble) = known.found.filter(|_| place == Place::Installed).and_then(trouble) {
        return (trouble, true);
    }
    if let Some(offer) = known.offer.filter(|_| place == Place::Updates) {
        let version = offer.release.version;
        let words = match &offer.release.news {
            Some(news) => t!(
                "Version {version}: {news}",
                version = version,
                news = isolate(news.clone())
            ),
            None => t!("Version {version}", version = version),
        };
        return (words, false);
    }
    let words = known.plugin().map(|plugin| {
        let purpose = plugin.purpose().map(|text| isolate(text.to_owned()));
        purpose.unwrap_or_else(|| names_of(plugin))
    });
    (words.unwrap_or_default(), false)
}

/// Why the plugin `found` on this PC isn't used, if something is wrong with it.
pub(super) fn trouble(found: &Found) -> Option<SharedString> {
    if let Some(why) = &found.taken_back {
        return Some(t!("Taken out of the marketplace: {why}", why = isolate(why.clone())));
    }
    found.plugin.as_ref().err().map(faults::words)
}

/// What all that `plugin` adds is called.
pub(super) fn names_of(plugin: &Plugin) -> SharedString {
    if plugin.adds_nothing() {
        return t!("It adds nothing that this version of Glint knows.");
    }
    let names = plugin.adds().map(|added| name_of(plugin, added));
    i18n::join(&names.collect::<Vec<_>>(), i18n::Separator::Comma).into()
}

/// What something that `plugin` adds is called.
pub(super) fn name_of(plugin: &Plugin, added: Added<'_>) -> SharedString {
    match (added.label(), added) {
        (Some(label), _) => isolate(plugin.say(label).to_owned()),
        (None, Added::Thumbnails(_)) => t!("Thumbnails"),
        (None, _) => t!("Marks on files"),
    }
}

/// How far the plugin called `name` has come: a bar that is there for as long as it is installed. It sweeps while the
/// plugin is unpacked, which nobody can say the length of.
pub(super) fn bar(id: &str, name: &str, coming: &Coming, cx: &App) -> AnyElement {
    let Some(part) = coming.part() else {
        return loading_sweep(widgets::id(&["market-unpacks", id]), cx);
    };
    let t = theme::tokens(cx);
    row_start()
        .id(widgets::id(&["market-comes", id]))
        .role(Role::ProgressIndicator)
        .aria_label(spoken(t!("Installing {name}", name = name)))
        .aria_numeric_value(f64::from(part * 100.).round())
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .test_support()
        .h(px(3.))
        .w_full()
        .overflow_hidden()
        .rounded_full()
        .bg(t.primary.opacity(0.16))
        .child(
            div()
                .h_full()
                .w(relative(part))
                .rounded_full()
                .bg(theme::glint_fill(cx)),
        )
        .into_any_element()
}

/// What stands where a button would, for a plugin that is here already.
pub(super) fn ticked(words: SharedString, t: &theme::Tokens) -> Div {
    row_start()
        .gap(space(1.5))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(icon(IconName::Check).size_3p5().flex_none().text_color(t.success))
        .child(words)
}

impl MarketView {
    /// The lines in `range`.
    pub(super) fn lines(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        range
            .map(|ix| match self.ids.get(ix).cloned() {
                Some(id) => self.line(ix, &id, window, cx),
                None => div().h(LINE).into_any_element(),
            })
            .collect()
    }

    /// The line of the plugin `id`, the one at `ix`: its icon and name, who made it, what it is for, how often it was
    /// installed, and at the end what can be done with it.
    fn line(&self, ix: usize, id: &str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let is_here = self.place == Place::Installed;
        let of = {
            let known = self.market.read(cx).known(id, is_here);
            Of::plugin(known.offer, known.found)
        };
        let picture = icon_of(&self.icons, of, rems(2.75), window, cx);
        let t = theme::tokens(cx).clone();
        let market = self.market.read(cx);
        let known = market.known(id, is_here);
        let work = market.work(id);
        let line = Line::of(self.place, &known, market, cx);
        let (on_cursor, focused) = (ix == self.cursor, self.focus.is_focused(window));
        let is_marked = on_cursor && focused && window.last_input_was_keyboard();
        let (over, ring) = (t.accent, t.ring);
        let is_narrow = is_narrow(window, cx);
        let to_open = id.to_owned();
        let words = one_line(("market-says", ix), line.words.clone());
        let words = div()
            .w_full()
            .min_w_0()
            .text_size(theme::size::XS)
            .text_color(if line.is_fault {
                t.destructive
            } else {
                t.muted_foreground
            })
            .child(words);
        row_start()
            .id(("market-line", ix))
            .role(Role::ListItem)
            .aria_label(spoken(line.name.clone()))
            .aria_description(spoken(line.said().join("\n")))
            .aria_selected(on_cursor)
            .when(focused && on_cursor, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .relative()
            .w_full()
            .h(LINE)
            .gap(space(3.5))
            .px(space(3.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(if is_marked { ring } else { transparent_black() })
            .cursor_pointer()
            .hover(move |line| line.bg(over))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.cursor = ix;
                this.open(&to_open, window, cx);
            }))
            .child(picture.when(line.is_off, |picture| picture.opacity(0.5)))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(space(0.5))
                    .when(line.is_off, |words| words.opacity(0.6))
                    .child(line.title(&t))
                    .child(words),
            )
            .children(line.count.filter(|_| !is_narrow).map(|count| installed(count, &t)))
            .child(
                align_row(2.)
                    .flex_none()
                    .when(!is_narrow, |end| end.min_w(space(CONTROL)))
                    .pack_end()
                    .child(self.control(id, &line.name, &known, work, &t, cx)),
            )
            .when_some(work, |row, work| match work {
                Work::Installing(coming) => row.child(
                    div()
                        .absolute()
                        .bottom(px(1.))
                        .left(space(3.))
                        .right(space(3.))
                        .child(bar(id, &line.name, coming, cx)),
                ),
                Work::Removing => row,
            })
            .into_any_element()
    }

    /// What can be done with a plugin in its line. None of it is a stop of the Tab key, which would go through all of the
    /// list: Enter opens the plugin's page, which has the same.
    fn control(
        &self,
        id: &str,
        name: &str,
        known: &Known,
        work: Option<&Work>,
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_here = self.place == Place::Installed;
        let button = |slot: &str| Button::new(widgets::id(&[slot, id])).small().tab_stop(false);
        let (to_get, to_stop, to_switch) = (id.to_owned(), id.to_owned(), id.to_owned());
        match (work, known.standing) {
            (Some(Work::Installing(_)), _) => button("market-stop")
                .ghost()
                .label(t!("Stop"))
                .accessibility_label(spoken(t!("Stop installing {name}", name = name)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.market.read(cx).stop(&to_stop);
                }))
                .into_any_element(),
            (Some(Work::Removing), _) => div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(t!("Removing"))
                .into_any_element(),
            (None, standing) => {
                let get = matches!(standing, Standing::Absent | Standing::Outdated).then(|| {
                    let (label, full) = if standing == Standing::Outdated {
                        (t!("Update"), t!("Update {name}", name = name))
                    } else {
                        (t!("Install"), t!("Install {name}", name = name))
                    };
                    button("market-get")
                        .outline()
                        .label(label)
                        .accessibility_label(spoken(full))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            ask::get(&this.market, &to_get, window, cx);
                        }))
                });
                let is_usable = known.found.filter(|found| is_here && trouble(found).is_none());
                let switch = is_usable.map(|found| {
                    Switch::new(widgets::id(&["market-switch", id]))
                        .checked(found.is_on)
                        .tab_stop(false)
                        .accessibility_label(spoken(t!("Use {name}", name = name)))
                        .on_click(cx.listener(move |this, on: &bool, window, cx| {
                            cx.stop_propagation();
                            let on = *on;
                            this.market
                                .update(cx, |market, cx| market.switch(&to_switch, on, window, cx));
                        }))
                });
                let words = match standing {
                    Standing::Installed if !is_here => Some(ticked(t!("Installed"), t)),
                    Standing::Own if !is_here => Some(ticked(t!("Your own"), t)),
                    _ => None,
                };
                align_row(3.)
                    .children(get)
                    .children(switch)
                    .children(words)
                    .into_any_element()
            }
        }
    }

    /// The keys of the list. Whether it was one of them.
    pub(super) fn list_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let last = self.ids.len().saturating_sub(1);
        let shown = {
            let state = self.list_scroll.0.borrow();
            let height = state.base_handle.bounds().size.height / LINE.to_pixels(window.rem_size());
            glint_model::num::saturating_usize(height.floor()).max(1)
        };
        let cursor = match key {
            "up" if self.cursor == 0 => {
                // Out of the list again, the way it was come into.
                self.search.update(cx, |search, cx| search.focus(window, cx));
                return true;
            }
            "up" => self.cursor - 1,
            "down" => (self.cursor + 1).min(last),
            "home" => 0,
            "end" => last,
            "pageup" => self.cursor.saturating_sub(shown),
            "pagedown" => (self.cursor + shown).min(last),
            "enter" => {
                if let Some(id) = self.ids.get(self.cursor).cloned() {
                    self.open(&id, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.cursor = cursor;
        self.list_scroll.scroll_to_item(cursor, ScrollStrategy::Nearest);
        cx.notify();
        true
    }
}

/// `what` a dialog shows above its buttons, which take this many rems with all else that is `beside` it. Where the window
/// has no room for all of it, it scrolls by itself, and the buttons stay in sight.
pub(super) fn above_buttons(
    what: AnyElement,
    beside: f32,
    scrolled: &ScrollHandle,
    window: &Window,
) -> impl IntoElement + use<> {
    let rem = window.rem_size();
    let tallest = (window.viewport_size().height * 0.88 - rem * beside).max(rem * 8.);
    // Room for the ring around a box at the edge.
    let ring = px(3.);
    let what = div().p(ring).child(what);
    let around = div().id("above-buttons").min_h_0().overflow_y_scroll();
    col()
        .relative()
        .max_h(tallest)
        .m(-ring)
        .child(keeps_wheel(scrolled))
        .child(around.track_scroll(scrolled).child(what))
        .vertical_scrollbar(scrolled)
}
