//! The search box at the end of the bar, and its hints.
//!
//! Typing in it filters the folder shown (`Explorer::set_filter`). Searching the subfolders is the find part's: the box
//! tells it with [`AddressBarEvent`]s.

use super::keys::{self, ListCancel, ListComplete, ListDown, ListRemove, ListUp};
use super::look::tip;
use super::search::{FILTERS, Offer, PROP_FILTERS, starts_with_drive};
use super::{AddressBar, AddressBarEvent};
use crate::components::command_bar::{Word, word};
use crate::components::keyed::keyed;
use crate::components::shortened::width_at;
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::theme::{self, Region};
use crate::{actions, i18n, t};
use glint_model::entries::ready_query;
use glint_model::location::Location;
use glint_model::plain::plain_query_with;
use glint_model::store::{SavedSearch, SearchOptionKey, SearchOptions};
use glint_model::text::trim;
use std::time::Duration;

/// How many of the last searches the empty box offers.
const RECENT_SHOWN: usize = 5;

/// A line of what a filter means, in spacing units.
const OFFER_LINE: f32 = 5.;

/// What stands between a text box's words and the signs before and after them.
const BESIDE_WORDS: Pixels = px(6.);

/// The room at the edge of the hints' panel, in spacing units.
const HINTS_ROOM: f32 = 2.5;

/// The empty search box's hints, the recent searches and then the filters, which show while its words have the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hints {
    /// With the one the arrow keys have stepped to, as its place in that list. Enter takes it.
    Open(Option<usize>),
    /// Escape shut them. They open again when the box is typed in, clicked, asked for with Ctrl+F, or left.
    Shut,
}

/// How long typing rests before a search as you type starts. Only the index is asked as you type, and it
/// answers in milliseconds, so the pause is not there to spare the search: it spares the list, which a letter or
/// two would fill with half the drive only for the next letter to throw it away. From three letters on the
/// results follow the keys.
pub(super) fn as_typed_after(query: &str) -> Duration {
    Duration::from_millis(match query.chars().count() {
        0 | 1 => 100,
        2 => 60,
        _ => 20,
    })
}

/// What `text` means whatever keyboard typed it (`glint_model::keyboard`): a Chinese keyboard's full-width `：`
/// and `；` in a filter are the syntax's own, and a label is found by its color's name in either language. The
/// box keeps what was typed; the folder's filter and every search get this. Nearly always the text itself.
pub(super) fn as_meant(text: &str, cx: &App) -> String {
    let names: Vec<&str> = crate::state::try_settings(cx)
        .map(|s| s.labels.iter().map(|l| l.name.as_str()).collect())
        .unwrap_or_default();
    glint_model::keyboard::as_meant(text, &names).into_owned()
}

/// `plain_query_with` knowing the settings' labels by name.
fn plain_for(text: &str, cx: &App) -> Option<glint_model::plain::Plain> {
    let names: Vec<&str> = crate::state::try_settings(cx)
        .map(|s| s.labels.iter().map(|l| l.name.as_str()).collect())
        .unwrap_or_default();
    plain_query_with(text, &names)
}

/// The search field's width. It takes more of the field while it is used; in a narrow window it is just its magnifier
/// until then.
fn field_width(viewport_width: Pixels, rem: Pixels, open: bool) -> Pixels {
    if viewport_width >= rem * 40. {
        if open {
            (viewport_width * 0.3).max(rem * 12.).min(rem * 26.)
        } else {
            (viewport_width * 0.2).max(rem * 9.).min(rem * 16.)
        }
    } else if open {
        (rem * 16.).min(viewport_width * 0.5)
    } else {
        rem * 2. + px(2.)
    }
}

/// The room for words in the search field when it is `width` wide: its magnifier stands before them, and after them the
/// switches while it is used, and the clear button while it `clears` something.
pub(super) fn words_room(width: Pixels, rem: Pixels, open: bool, clears: bool) -> Pixels {
    let switches = if open { rem * 3.75 + px(2.) } else { px(0.) };
    let clear = if clears { rem * 1.25 + px(1.) } else { px(0.) };
    width - (component::Size::Medium.input_px() + BESIDE_WORDS) * 2. - rem - switches - clear
}

/// What the empty search field says in this much `room`: "Search {folder}". Where that is too long the folder's name is
/// cut, and not the words around it: in some languages they come after it.
fn says(folder: &str, room: Pixels, window: &Window) -> SharedString {
    let whole = t!("Search {folder}", folder = folder);
    let width = |text: &str| width_at(theme::size::SM, text, window);
    let over = width(&whole) - room;
    if over <= px(0.) {
        return whole;
    }
    let size = theme::size::SM.to_pixels(window.rem_size());
    let left = width(folder) - over;
    if left < size * 2. {
        return t!("Search");
    }
    let runs = [window.text_style().to_run(folder.len())];
    let (name, _) = window
        .text_system()
        .truncate_text(SharedString::new(folder), size, &runs, left, "…");
    t!("Search {folder}", folder = name)
}

/// A panel under the search field, over everything: it grows in, and fades out where it was when it goes.
fn hint_overlay(id: &'static str, content: AnyElement, rtl: bool) -> impl IntoElement {
    let content = leaves(id, arrives(id, div().child(content), Arrival::pop()));
    deferred(
        div()
            .absolute()
            .top_full()
            .mt(space(1.))
            .when(rtl, Styled::left_0)
            .when(!rtl, Styled::right_0)
            .w_full()
            .min_w(rems(19.))
            .child(content),
    )
    .with_priority(Z_HINTS)
}

/// Over the hint the arrows have just come to: scrolls the panel to it, with the room at the panel's edge.
fn scrolled_to(scroll: &ScrollHandle, cx: &Context<AddressBar>) -> impl IntoElement + use<> {
    let past = space(-HINTS_ROOM);
    bring_into_view(scroll.clone(), cx.entity_id()).top(past).bottom(past)
}

impl AddressBar {
    /// Puts the tab's filter in the box when something else changed it (clearing a search, another tab).
    pub(super) fn sync_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filter = self.seen.filter.clone();
        // What was typed stays in the box while it means the tab's filter (`label：red` for `label:red`).
        let typed = self.search.read(cx).value();
        if typed.as_ref() != filter.as_str() && as_meant(&typed, cx) != filter {
            self.plain = self.read_plain(&filter, cx);
            self.search.update(cx, |input, cx| input.set_value(filter, window, cx));
        }
    }

    /// What plain words in the box mean as filters, while the box has the keyboard.
    /// The settings' labels are its names too ("important pdfs" is `label:important ext:pdf`): read from the
    /// settings in place, no disk and no copy of them but a list of borrowed names.
    fn read_plain(&self, text: &str, cx: &App) -> Option<glint_model::plain::Plain> {
        if self.find_focused { plain_for(text, cx) } else { None }
    }

    pub(super) fn on_search_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let value = self.search.read(cx).value().to_string();
                self.hints = Hints::Open(None);
                self.filter_changed(&value, cx);
            }
            // The hint the arrows are on is what Enter takes; with none, it searches.
            InputEvent::PressEnter { .. } => {
                if !self.take_hint(window, cx) {
                    self.run_search(cx);
                }
            }
            InputEvent::Focus => {
                self.find_focused = true;
                self.plain = self.read_plain(&self.search.read(cx).value(), cx);
                cx.notify();
            }
            InputEvent::Blur => {
                self.find_focused = false;
                // While another window is in front the box only waits: hints that Escape shut stay shut for its return.
                if self.hints != Hints::Shut || window.is_window_active() {
                    self.hints = Hints::Open(None);
                }
                self.plain = None;
                cx.notify();
            }
        }
    }

    /// The text in the box changed: it filters the folder now, and may search below it.
    pub(super) fn filter_changed(&mut self, value: &str, cx: &mut Context<Self>) {
        let value = as_meant(value, cx);
        self.find_timer = None;
        self.plain = self.read_plain(&value, cx);
        self.explorer
            .update(cx, |explorer, cx| explorer.set_filter(&value, None, cx));
        let trimmed = trim(&value);
        if trimmed.is_empty() {
            // The flat view has no words to lose: with the box empty it shows all its files again.
            if self.seen.tab_state.has_find && !self.explorer.read(cx).is_flat(self.seen.tab) {
                cx.emit(AddressBarEvent::LeaveFind);
            }
            cx.notify();
            return;
        }
        let location = &self.seen.location;
        // Where there is no folder to search below, only a drive path typed in the box does.
        if !location.is_page() && !location.is_folder_path() && !starts_with_drive(trimmed) {
            cx.notify();
            return;
        }
        let query = ready_query(trimmed);
        // Subfolders as you type only where the index answers in milliseconds: after the pause the explorer is asked,
        // and it decides (`Explorer::find_as_typed`, which also reads where instant search stands if that is not known
        // yet). An fd walk waits for Enter.
        if !query.is_empty() {
            let explorer = self.explorer.clone();
            let pause = as_typed_after(&query);
            self.find_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(pause).await;
                let running = this
                    .update(cx, |_, cx| {
                        explorer.update(cx, |explorer, cx| explorer.find_as_typed(&query, cx))
                    })
                    .ok();
                if let Some(running) = running {
                    running.await;
                }
            }));
        }
        cx.notify();
    }

    /// Enter: searches the folder's subfolders too.
    fn run_search(&mut self, cx: &mut Context<Self>) {
        self.find_timer = None;
        let filter = self.search.read(cx).value().to_string();
        let query = as_meant(&filter, cx);
        // Kept among the recent searches the empty box offers (when Settings keep them).
        if !filter.trim().is_empty() {
            // As it was typed: that is how its writer knows it.
            let (query, folder) = (filter, self.explorer.read(cx).current_location().clone());
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            crate::persistence::update_app(cx, |app| app.add_to_history(&query, &folder, now));
        }
        cx.emit(AddressBarEvent::RunFind { query });
    }

    /// The switches of the search inside files (match case, whole words, a regular expression; documents,
    /// pictures' text), as they are saved.
    fn options(cx: &App) -> SearchOptions {
        crate::persistence::app(cx).map(|app| app.options).unwrap_or_default()
    }

    /// Flips one of those switches; results on screen were found the other way, so they are searched for again.
    fn toggle_option(&mut self, key: SearchOptionKey, cx: &mut Context<Self>) {
        let o = Self::options(cx);
        let on = match key {
            SearchOptionKey::CaseSensitive => o.matching.case_sensitive,
            SearchOptionKey::WholeWord => o.matching.whole_word,
            SearchOptionKey::Regex => o.matching.regex,
            SearchOptionKey::Documents => o.documents,
            SearchOptionKey::Ocr => o.ocr,
        };
        crate::persistence::update_app(cx, |app| app.set_option(key, !on));
        let scope = self
            .explorer
            .read(cx)
            .active_tab()
            .and_then(|tab| tab.find.as_ref())
            .map(|find| find.scope.clone());
        if self.seen.tab_state.has_find
            && let Some(scope) = scope
        {
            cx.emit(AddressBarEvent::RerunFind {
                query: self.seen.filter.clone(),
                scope,
            });
        }
        cx.notify();
    }

    /// One of the recent searches was chosen: its folder opens with its words searched for.
    fn run_recent(&mut self, query: String, folder: Location, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| {
            explorer.run_saved_search(SavedSearch { query, folder }, cx).detach();
        });
    }

    /// Whether the empty box's hints are showing.
    fn hints_open(&self) -> bool {
        self.find_focused && self.hints != Hints::Shut && self.seen.filter.is_empty() && !self.seen.tab_state.has_find
    }

    /// The hint the arrows are on, while the hints are showing.
    fn current_hint(&self) -> Option<usize> {
        match self.hints {
            Hints::Open(at) if self.hints_open() => at,
            _ => None,
        }
    }

    /// The box is asked for again, by Ctrl+F or a click: hints that Escape shut open again.
    pub(super) fn reopen_hints(&mut self, cx: &mut Context<Self>) {
        if self.hints == Hints::Shut {
            self.hints = Hints::Open(None);
            cx.notify();
        }
    }

    /// The last searches the empty box offers (query and folder), newest first.
    fn recent_searches(cx: &App) -> Vec<(String, Location)> {
        crate::persistence::app(cx)
            .map(|app| {
                app.history
                    .iter()
                    .take(RECENT_SHOWN)
                    .map(|item| (item.query.clone(), item.path.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// How many hints there are to step through: the recent searches, then the filters.
    fn hint_count(cx: &App) -> usize {
        Self::recent_searches(cx).len() + FILTERS.len() + PROP_FILTERS.len()
    }

    /// Down in the empty box: to the next hint (the last stays). With no hints showing it goes to the list.
    fn hint_down(&mut self, cx: &mut Context<Self>) {
        let count = Self::hint_count(cx);
        if !self.hints_open() || count == 0 {
            cx.emit(AddressBarEvent::FocusFiles { first: true });
            return;
        }
        let next = self.current_hint().map_or(0, |at| (at + 1).min(count - 1));
        self.hints = Hints::Open(Some(next));
        cx.notify();
    }

    /// Up in the empty box: to the hint before, and from the first back to the box. Elsewhere it is the box's.
    fn hint_up(&mut self, cx: &mut Context<Self>) {
        match self.current_hint() {
            Some(at) => {
                self.hints = Hints::Open(at.checked_sub(1));
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    /// Enter on the hint the arrows are on: a recent search runs again, a filter goes into the box. False when
    /// the arrows are on none.
    fn take_hint(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.current_hint() else {
            return false;
        };
        self.hints = Hints::Open(None);
        let recent = Self::recent_searches(cx);
        if let Some((query, folder)) = recent.get(at) {
            self.run_recent(query.clone(), folder.clone(), cx);
            return true;
        }
        let mut offers = FILTERS.iter().chain(&PROP_FILTERS);
        if let Some((start, _, _)) = offers.nth(at - recent.len()) {
            self.set_search_text(start, window, cx);
        }
        true
    }

    /// Delete on a recent search the arrows are on, or its × button: forgets it (what is saved loses it too).
    /// `window` says so when that wasn't done.
    fn forget_recent(&mut self, query: &str, folder: &Location, window: &mut Window, cx: &mut Context<Self>) {
        kept::make(Change::ForgetSearch, window, cx, |app| {
            app.remove_from_history(query, folder);
        });
        // The arrows stay near where they were.
        let last = Self::hint_count(cx).saturating_sub(1);
        if let Hints::Open(Some(at)) = &mut self.hints {
            *at = last.min(*at);
        }
        cx.notify();
    }

    /// Delete with the arrows on a recent search forgets it; anywhere else it edits the box.
    fn forget_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let recent = Self::recent_searches(cx);
        match self.current_hint().and_then(|at| recent.get(at)) {
            Some((query, folder)) => self.forget_recent(query, folder, window, cx),
            None => cx.propagate(),
        }
    }

    /// Tab: the filters read from plain words go in the box.
    fn take_plain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.plain.as_ref().map(|p| p.query.clone()) {
            Some(query) => self.set_search_text(&query, window, cx),
            None => cx.propagate(),
        }
    }

    /// Puts text in the box, as typing it would (a hint was clicked, Tab took the plain words' filters).
    fn set_search_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
        self.filter_changed(text, cx);
    }

    /// Escape: lets go of the hint the arrows are on, else clears the search. The box keeps the keyboard then, and the
    /// next Escape is the window's. With nothing to clear and the hints still open the box was opened for nothing, so the
    /// files get the keyboard back. Text an input method is still composing is in the box too, and is cleared like the
    /// rest.
    fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_hint().is_some() {
            self.hints = Hints::Open(None);
            cx.notify();
            return;
        }
        let hints = self.hints;
        // Open, the hints would lie over the files, and take the Down that goes to them. With the keyboard on a switch
        // they aren't on screen, and are there again once it comes back to the words.
        if self.find_focused {
            self.hints = Hints::Shut;
        }
        if !self.search.read(cx).value().is_empty() || self.seen.tab_state.has_find {
            self.clear_search(window, cx);
        } else if hints == Hints::Shut {
            cx.propagate();
        } else {
            cx.emit(AddressBarEvent::FocusFiles { first: false });
        }
        cx.notify();
    }

    /// The clear button: the filter empties and the folder itself comes back.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_timer = None;
        self.plain = None;
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.explorer
            .update(cx, |explorer, cx| explorer.set_filter("", None, cx));
        cx.emit(AddressBarEvent::ClearFind);
        cx.notify();
    }

    /// The search box with its hints: the end of the bar's field. What is typed is looked for in names and, on
    /// Enter, inside the files too; its switches say how the words are matched there.
    pub(super) fn search_box(
        &mut self,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let rem = window.rem_size();
        let has_text = !seen.filter.is_empty() || seen.tab_state.has_find;
        // With the keyboard on one of its switches too: a box that closed would take the switch away from under it.
        let open = self.find_focused || has_text || self.find_area.contains_focused(window, cx);
        let width = field_width(self.wide(window), rem, open);
        if let Some((was_open, prev_w)) = self.find_was_open
            && was_open != open
        {
            self.find_prev_width = prev_w;
            self.find_width_turn += 1;
        }
        self.find_was_open = Some((open, width));
        let placeholder = says(&seen.folder_name, words_room(width, rem, open, has_text), window);
        if self.placeholder != placeholder {
            self.placeholder = placeholder.clone();
            self.search
                .update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
        }
        let rtl = i18n::is_rtl();
        let options = Self::options(cx);

        let input = self.search_input(t, &seen.folder_name, has_text, open, options, cx);

        let current_hint = self.current_hint();
        let room = self.room_under(window);
        let (plain, hints) = Region::Sheet.within(|| {
            let t = theme::tokens(cx).clone();
            let plain = self.plain_hint(&t, cx);
            let hints = self
                .hints_open()
                .then(|| Self::hints_panel(&t, current_hint, options, room, window, cx));
            (plain, hints)
        });

        let reduce_motion = cx.reduce_motion();
        let search_div = div()
            .id("address-search")
            .test_support()
            .track_focus(&self.find_area)
            .key_context(keys::FIND)
            .relative()
            .flex_none()
            .h_full()
            .on_action(cx.listener(|this, _: &actions::TextMatchCase, _, cx| {
                this.toggle_option(SearchOptionKey::CaseSensitive, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::TextWholeWord, _, cx| {
                this.toggle_option(SearchOptionKey::WholeWord, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::TextRegex, _, cx| {
                this.toggle_option(SearchOptionKey::Regex, cx);
            }))
            .on_action(cx.listener(|this, _: &ListComplete, window, cx| this.take_plain(window, cx)))
            .on_action(cx.listener(|this, _: &ListDown, _, cx| this.hint_down(cx)))
            .on_action(cx.listener(|this, _: &ListUp, _, cx| this.hint_up(cx)))
            .on_action(cx.listener(|this, _: &ListRemove, window, cx| this.forget_current(window, cx)))
            .on_action(cx.listener(|this, _: &ListCancel, window, cx| this.on_escape(window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.reopen_hints(cx)))
            .when(!self.find_focused, |d| {
                d.tooltip(tip(keyed(
                    "Filter this folder, or press Enter to search subfolders ({0})",
                    &[&actions::SearchHere],
                )))
            })
            .child(input)
            .children(plain.map(|p| hint_overlay("address-plain-in", p.into_any_element(), rtl)))
            .children(hints.map(|h| hint_overlay("address-hints-in", h.into_any_element(), rtl)));
        if self.find_width_turn > 0 && !reduce_motion {
            let from = self.find_prev_width;
            search_div
                .with_animation(
                    ("address-search-w", self.find_width_turn),
                    Animation::new(theme::motion::FAST).with_easing(theme::motion::enter),
                    move |el, delta| el.w(from + (width - from) * delta),
                )
                .into_any_element()
        } else {
            search_div.w(width).into_any_element()
        }
    }

    /// The box itself: the magnifier, the field, and the clear button and switches at its end.
    fn search_input(
        &self,
        t: &theme::Tokens,
        name: &str,
        has_text: bool,
        open: bool,
        options: SearchOptions,
        cx: &mut Context<Self>,
    ) -> Input {
        let clear = has_text.then(|| {
            Button::new("address-search-clear")
                .ghost()
                .xsmall()
                .icon(IconName::X)
                .accessibility_label(t!("Clear search"))
                .tooltip(t!("Clear (Esc)"))
                .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx)))
        });
        // How the words are matched inside files: shown while the box is in use, lit while on.
        let switch = |id: &'static str, glyph: IconName, key: SearchOptionKey, on: bool, tip: SharedString| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(glyph)
                .selected(on)
                .toggled(on)
                .accessibility_label(tip.clone())
                .tooltip(tip)
                // The box keeps the keyboard.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_option(key, cx)))
        };
        let switches = open.then(|| {
            row_start()
                .id("address-search-switches")
                .gap(px(1.))
                .child(switch(
                    "address-search-case",
                    IconName::CaseSensitive,
                    SearchOptionKey::CaseSensitive,
                    options.matching.case_sensitive,
                    keyed("Match case, inside files ({0})", &[&actions::TextMatchCase]),
                ))
                .child(switch(
                    "address-search-word",
                    IconName::WholeWord,
                    SearchOptionKey::WholeWord,
                    options.matching.whole_word,
                    keyed("Whole words, inside files ({0})", &[&actions::TextWholeWord]),
                ))
                .child(switch(
                    "address-search-regex",
                    IconName::Regex,
                    SearchOptionKey::Regex,
                    options.matching.regex,
                    keyed("Regular expression, inside files ({0})", &[&actions::TextRegex]),
                ))
        });
        Input::new(&self.search)
            .appearance(false)
            // As high as the field, whose middle its words are in (the kit's own `h_full` is for several lines).
            .size_full()
            .py_0()
            .aria_label(t!("Search {folder} and its subfolders.", folder = name))
            .prefix(icon(IconName::Search).size_4().text_color(t.muted_foreground))
            .suffix(
                row_start()
                    .key_context(keys::FIND_END)
                    .gap(px(1.))
                    .children(switches)
                    .children(clear),
            )
    }

    /// What plain words in the box mean, as a card under it: the filters Tab takes.
    fn plain_hint(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.plain.clone().map(|plain| {
            let query = plain.query.clone();
            col()
                .id("address-plain")
                .role(Role::Button)
                .aria_label(plain.query.clone())
                .test_support()
                .occlude()
                .gap(space(1.5))
                .p(space(1.5))
                .rounded(theme::size::RADIUS_XL)
                .text_size(theme::size::XS)
                .floats(cx)
                .cursor_pointer()
                .hover(|s| s.bg(t.accent))
                .active(|s| s.bg(t.pressed))
                // Mouse down keeps the focus in the box; a click takes the filters, as Tab does.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, window, cx| this.set_search_text(&query, window, cx)))
                .child(
                    row_start()
                        .flex_wrap()
                        .gap(space(1.))
                        .children(plain.chips.iter().map(|chip| {
                            div()
                                .px(space(1.5))
                                .py(space(0.5))
                                .rounded(theme::size::RADIUS_SM)
                                .bg(t.primary.opacity(0.12))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.primary)
                                .child(chip.clone())
                        })),
                )
                .child(
                    row_start()
                        .gap(space(1.5))
                        .min_w_0()
                        .text_color(t.muted_foreground)
                        .children(Keystroke::parse("tab").ok().map(Kbd::new))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(theme::mono_font(cx))
                                .text_size(theme::size::XXS)
                                .child(plain.query.clone()),
                        ),
                )
        })
    }

    /// The hints under the empty box: where else to look, the last searches and the filters. They are as high as there is
    /// `room` for them.
    fn hints_panel(
        t: &theme::Tokens,
        current_hint: Option<usize>,
        options: SearchOptions,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // In a short window the panel scrolls to each hint the arrows come to, and to its top when they leave the hints.
        // Between two of their steps it is the wheel's.
        let kept = window.use_keyed_state("address-hints-scroll", cx, |_, _| (ScrollHandle::new(), current_hint));
        let (scroll, stepped) = kept.update(cx, |(scroll, last), _| {
            let stepped = std::mem::replace(last, current_hint) != current_hint;
            (scroll.clone(), stepped)
        });
        if stepped && current_hint.is_none() {
            scroll.set_offset(Point::default());
        }
        let follow = stepped.then_some(&scroll);
        // `first_place`: where this group starts among all the hints the arrows step through.
        let offers =
            |title: Option<SharedString>, list: &[Offer], base: usize, first_place: usize, cx: &mut Context<Self>| {
                col()
                    .mt(space(1.5))
                    .children(title.map(|title| {
                        div()
                            .px(space(1.5))
                            .pb(space(0.5))
                            .pt(space(1.))
                            .text_color(t.muted_foreground)
                            .child(title)
                    }))
                    .children(list.iter().enumerate().map(|(i, &(start, example, meaning))| {
                        let current = current_hint == Some(first_place + i);
                        row_start()
                            .id(("address-offer", base + i))
                            .role(Role::Button)
                            .aria_label(example)
                            .aria_selected(current)
                            // The keyboard stays in the box, so a screen reader has to be told.
                            .read_out(current)
                            .test_support()
                            .items_start()
                            .gap(space(2.))
                            .px(space(1.5))
                            .py(space(1.))
                            .rounded(theme::size::RADIUS_SM)
                            .cursor_pointer()
                            .when(current, |s| s.bg(t.accent))
                            .hover(|s| s.bg(t.accent))
                            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_search_text(start, window, cx);
                            }))
                            .children(follow.filter(|_| current).map(|scroll| scrolled_to(scroll, cx)))
                            // On the first line of what it means, which goes on below itself where it is too long.
                            .child(
                                row_start()
                                    .flex_none()
                                    .h(space(OFFER_LINE))
                                    .items_end()
                                    .font_family(theme::mono_font(cx))
                                    .text_size(theme::size::XXS)
                                    .text_color(t.primary)
                                    .child(example),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .line_height(space(OFFER_LINE))
                                    .text_color(t.muted_foreground)
                                    .child(i18n::translate(meaning)),
                            )
                    }))
            };
        let base = FILTERS.len();
        let reaches = Self::also_look_inside(t, options, cx);
        let (recents, recent_count) = Self::recent_group(t, current_hint, follow, cx);
        col()
            .id("address-hints")
            .role(Role::Group)
            .aria_label(t!("Search filters"))
            .test_support()
            .occlude()
            .max_h(room)
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .p(space(HINTS_ROOM))
            .rounded(theme::size::RADIUS_FLOAT)
            .text_size(theme::size::XS)
            .text_start()
            .floats(cx)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(div().text_color(t.muted_foreground).child(t!(
                "Typing filters this folder. Enter searches its subfolders too: names, and inside the files. Names are found as you type where instant search covers them."
            )))
            .child(reaches)
            .children(recents)
            .child(offers(None, &FILTERS, 0, recent_count, cx))
            .child(offers(
                Some(t!("What photos, videos and songs say (read from the files):")),
                &PROP_FILTERS,
                base,
                recent_count + base,
                cx,
            ))
    }

    /// The switches for the other places the words are looked for inside files.
    fn also_look_inside(t: &theme::Tokens, options: SearchOptions, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // Where else the words are looked for inside files, beyond their own text. One that is on is ticked, as its color
        // alone is easily missed.
        let reach = |id: &'static str,
                     glyph: IconName,
                     key: SearchOptionKey,
                     on: bool,
                     label: SharedString,
                     tip: SharedString,
                     cx: &mut Context<Self>| {
            let spec = Word {
                id,
                icon: if on { IconName::Check } else { glyph },
                label,
                shown: true,
                tip,
                pressed: Some(on),
            };
            word(cx, t, spec)
                .xsmall()
                .border_1()
                .border_color(if on { t.primary } else { t.border })
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_option(key, cx)))
        };
        row_start()
            .id("address-search-reach")
            .role(Role::Group)
            .aria_label(t!("Also look inside"))
            .test_support()
            .flex_wrap()
            .gap(space(1.5))
            .mt(space(2.))
            .child(div().text_color(t.muted_foreground).child(t!("Also look inside")))
            .child(reach(
                "address-search-documents",
                IconName::FileText,
                SearchOptionKey::Documents,
                options.documents,
                t!("Documents"),
                t!("The text in PDF, Word, Excel, PowerPoint, OpenDocument and EPUB files"),
                cx,
            ))
            .child(
                reach(
                    "address-search-pictures",
                    IconName::ScanText,
                    SearchOptionKey::Ocr,
                    options.documents && options.ocr,
                    t!("Pictures"),
                    t!("With Documents: the text in pictures, read by Windows' OCR"),
                    cx,
                )
                .disabled(!options.documents),
            )
    }

    /// The last searches, and how many there are: one click opens a folder and runs its search again.
    fn recent_group(
        t: &theme::Tokens,
        current_hint: Option<usize>,
        follow: Option<&ScrollHandle>,
        cx: &mut Context<Self>,
    ) -> (Option<impl IntoElement + use<>>, usize) {
        // The last searches: one click opens its folder and runs it again.
        let recent = Self::recent_searches(cx);
        let recent_count = recent.len();
        let recents = (!recent.is_empty()).then(|| {
            col()
                .id("address-search-recent")
                .role(Role::Group)
                .aria_label(t!("Recent searches"))
                .test_support()
                .mt(space(2.))
                .child(
                    div()
                        .px(space(1.5))
                        .pb(space(0.5))
                        .text_color(t.muted_foreground)
                        .child(t!("Recent searches")),
                )
                .children(recent.into_iter().enumerate().map(|(i, (query, folder))| {
                    let place = folder.base_name().into_owned();
                    let (run_query, run_folder) = (query.clone(), folder.clone());
                    let (forget_query, forget_folder) = (query.clone(), folder);
                    let forget_label = t!("Remove {query} from the recent searches", query = query);
                    let current = current_hint == Some(i);
                    let recent_group = SharedString::from(format!("address-recent-group-{i}"));
                    row_start()
                        .id(("address-recent", i))
                        .group(recent_group.clone())
                        .role(Role::Button)
                        .aria_label(t!("{query} in {folder}", query = query, folder = place))
                        .aria_selected(current)
                        .read_out(current)
                        .test_support()
                        .gap(space(2.))
                        .px(space(1.5))
                        .py(space(1.))
                        .rounded(theme::size::RADIUS_SM)
                        .cursor_pointer()
                        .when(current, |s| s.bg(t.accent))
                        .hover(|s| s.bg(t.accent))
                        .active(|s| s.bg(t.pressed))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_recent(run_query.clone(), run_folder.clone(), cx);
                        }))
                        .children(follow.filter(|_| current).map(|scroll| scrolled_to(scroll, cx)))
                        .child(icon(IconName::Clock).size_3p5().text_color(t.muted_foreground))
                        .child(div().min_w_0().flex_1().truncate().child(isolate(query)))
                        .child(
                            div()
                                .flex_none()
                                .max_w(space(32.))
                                .truncate()
                                .text_color(t.muted_foreground)
                                .child(isolate(place)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .opacity(if current { 1. } else { 0. })
                                .group_hover(recent_group, |s| s.opacity(1.))
                                .child(
                                    Button::new(("address-recent-forget", i))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::X)
                                        .accessibility_label(forget_label)
                                        .tooltip(t!("Remove from the recent searches (Del)"))
                                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            // The row under the button would run the search.
                                            cx.stop_propagation();
                                            this.forget_recent(&forget_query, &forget_folder, window, cx);
                                        })),
                                ),
                        )
                }))
        });
        (recents, recent_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{state, testing};
    use gpui_kit::TestAppContext;

    fn query_of(cx: &mut TestAppContext, text: &str) -> Option<String> {
        cx.update(|cx| plain_for(text, cx).map(|p| p.query))
    }

    #[gpui_kit::test]
    fn plain_words_know_the_labels_by_name(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        // Red is the first label, as it starts.
        cx.update(|cx| state::update(cx, |s| s.labels[0].name = "Important".into()));
        assert_eq!(
            query_of(cx, "important pdfs").as_deref(),
            Some("label:important ext:pdf")
        );
        cx.update(|cx| state::update(cx, |s| s.labels.retain(|l| l.name != "Important")));
        assert_eq!(query_of(cx, "important pdfs").as_deref(), Some("important ext:pdf"));
        assert_eq!(query_of(cx, "tagged netplan").as_deref(), Some("tag:netplan"));
    }
}
