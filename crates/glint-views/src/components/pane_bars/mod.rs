//! The bars over a pane's list that say what it shows: the search bar while a search's results are shown, and the bar
//! for a folder listed from instant search's index because Windows keeps it closed.
//!
//! [`bar_of`] says which [`Bar`] a pane shows and what is in it (plain data, tested without a window). The search bar
//! says when the search inside the files failed, and offers Show all when the result limit was hit, Save, Stop and
//! Close. The closed bar offers Get access where that can help.
//!
//! One [`PaneBars`] per pane, drawn above the compare bar. It draws nothing when its pane has nothing to say, and
//! emits no events: it acts on the explorer and the saved state itself.

#[cfg(test)]
mod tests;

use crate::components::pane_head::pill::pill;
use crate::components::sidebar::hidden;
use crate::explorer::{Explorer, InsideFailure, Tab, TabId, Wider, explorer};
use crate::i18n::{PART, put_part};
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::persistence::{self, Persistence};
use crate::state::UiState;
use crate::theme::Tone;
use crate::{i18n, t, theme};
use glint_model::format::format_count;
use glint_model::location::Location;
use glint_model::sidebar::SidebarSection;
use glint_model::store::SavedSearch;
use gpui_kit::{HighlightStyle, StyledText};
use std::ops::Range;

/// How a search is going.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The search is still running.
    pub running: bool,
    /// Nothing matched as typed: these are close matches.
    pub fuzzy: bool,
    /// The search stopped at the result limit.
    pub limited: bool,
}

/// What the search bar of a pane says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchInfo {
    /// The tab the search is in (the buttons act on it, whichever pane has the keyboard).
    pub tab: TabId,
    pub query: String,
    /// The folder searched (with its subfolders); This PC searches every drive.
    pub scope: Location,
    /// How the search is going.
    pub outcome: Outcome,
    /// The search is in the sidebar already.
    pub saved: bool,
    /// Settings' result limit, for "Stopped at N" (0 when there is none).
    pub max_results: u64,
    /// The files' contents weren't searched (a whole drive is only when asked): the bar offers to.
    pub inside_offered: bool,
    /// Why the search inside the files failed, in the interface's language or in the words of the tool that searched.
    pub inside_failed: Option<String>,
}

impl SearchInfo {
    /// The flat view (Ctrl+B), which lists every file below the folder: a search with no words.
    #[must_use]
    pub fn is_flat(&self) -> bool {
        self.query.is_empty()
    }

    /// The Wider that runs this search again where it ran.
    fn again(&self) -> Wider {
        Wider {
            flat: self.is_flat(),
            ..Wider::in_scope(self.scope.clone())
        }
    }

    /// What the folder is called in the bar: its name, or "all drives" for This PC.
    #[must_use]
    pub fn scope_name(&self) -> String {
        if self.scope.is_this_pc() {
            t!("all drives").to_string()
        } else {
            self.scope.base_name().into_owned()
        }
    }
}

/// What the closed bar says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedInfo {
    /// The tab Get access acts on.
    pub tab: TabId,
    /// Windows refused even administrators ("to itself").
    pub refused: bool,
    /// Get access can help: the folder isn't on another computer, and Windows didn't refuse.
    pub can_get_access: bool,
}

/// The bar over a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bar {
    /// Nothing is drawn.
    Hidden,
    /// The search bar.
    Search(SearchInfo),
    /// The folder is listed from the index because Windows keeps it closed.
    Closed(ClosedInfo),
}

/// Which bar `tab` shows, given the saved searches and Settings' result limit. A search wins: the closed bar is for the
/// folder itself.
pub fn bar_of_tab(tab: &Tab, saved: &[SavedSearch], max_results: Option<u64>) -> Bar {
    if let Some(find) = &tab.find {
        // In lower case with closing separators kept, as `toggle_saved_search` compares folders.
        let folder = find.scope.lower_key();
        return Bar::Search(SearchInfo {
            tab: tab.id,
            query: find.query.clone(),
            scope: find.scope.clone(),
            outcome: Outcome {
                // By name or inside the files: Stop ends both.
                running: find.running || find.inside.running,
                // "Close matches" is about names: not said when the only results are files found by their contents.
                fuzzy: find.caveats.fuzzy && find.entries.len() > find.inside.only.len(),
                limited: find.caveats.limited,
            },
            saved: saved
                .iter()
                .any(|s| s.query == find.query && s.folder.lower_key() == folder),
            max_results: max_results.unwrap_or(0),
            inside_offered: find.inside.offered && !find.inside.running,
            inside_failed: find.inside.error.as_ref().map(why_inside_failed),
        });
    }
    if tab.listing.as_ref().is_some_and(|l| l.from_index) {
        // Get access is offered where it can help: not for a folder on another computer, nor one Windows refused.
        let info = tab.no_access();
        return Bar::Closed(ClosedInfo {
            tab: tab.id,
            refused: info.is_some_and(|n| n.refused),
            can_get_access: info.is_some_and(|n| !n.remote && !n.refused),
        });
    }
    Bar::Hidden
}

/// Why a search inside the files failed, in the interface's language when the reason is core's, or as the tool that
/// searched said it, which has no other words.
fn why_inside_failed(failure: &InsideFailure) -> String {
    match failure {
        InsideFailure::Start(error) => error.to_string(),
        InsideFailure::Said(said) => said.clone(),
    }
}

/// Which bar `pane` shows now.
#[must_use]
pub fn bar_of(explorer: &Explorer, pane: usize, saved: &[SavedSearch], max_results: Option<u64>) -> Bar {
    if pane >= explorer.shown_panes().len() {
        return Bar::Hidden;
    }
    match explorer.pane_tab(pane) {
        Some(tab) => bar_of_tab(tab, saved, max_results),
        None => Bar::Hidden,
    }
}

/// The search bar's sentence, and the byte range of the query in it (the part drawn in bold). With `display` the
/// query and the folder's name are isolated so an Arabic name keeps its own direction inside the sentence; without
/// it (the accessible name) they are plain.
#[must_use]
pub fn search_words(info: &SearchInfo, display: bool) -> (String, Range<usize>) {
    if info.is_flat() {
        // The folder's name is what's in bold, where the words of a search are.
        let name = info.scope_name();
        let name = if display { isolate(name).to_string() } else { name };
        return put_part(&t!("Every file in {scope} and its subfolders", scope = PART), &name);
    }
    let quoted = format!("“{}”", info.query);
    let scope = info.scope_name();
    let scope = if display { isolate(scope).to_string() } else { scope };
    let all = info.scope.is_this_pc();
    let template = match (info.outcome.fuzzy, all) {
        (false, true) => t!("Results for {query} in {scope}", query = PART, scope = scope),
        (false, false) => t!(
            "Results for {query} in {scope} and its subfolders",
            query = PART,
            scope = scope
        ),
        (true, true) => t!("Close matches for {query} in {scope}", query = PART, scope = scope),
        (true, false) => t!(
            "Close matches for {query} in {scope} and its subfolders",
            query = PART,
            scope = scope
        ),
    };
    let quoted = if display { isolate(quoted).to_string() } else { quoted };
    put_part(&template, &quoted)
}

/// The bars over one pane. Draws nothing unless the pane needs one ([`bar_of`]).
pub struct PaneBars {
    pane: usize,
    explorer: Entity<Explorer>,
    /// Get access has been asked and Windows hasn't answered yet.
    working: bool,
    /// A bar to draw whatever the explorer says (tests: the fake disk can't list a folder from the index).
    #[cfg(test)]
    forced: Option<Bar>,
    _subscriptions: Vec<Subscription>,
}

impl PaneBars {
    /// The bars over pane `pane`.
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            // "Stopped at N" follows Settings' limit.
            cx.observe_global::<UiState>(|_, cx| cx.notify()),
            // Save and Saved follow the sidebar's searches, wherever they change.
            cx.observe_global::<Persistence>(|_, cx| cx.notify()),
        ];
        PaneBars {
            pane,
            explorer,
            working: false,
            #[cfg(test)]
            forced: None,
            _subscriptions: subscriptions,
        }
    }

    /// Which bar the pane shows now.
    pub fn bar(&self, cx: &App) -> Bar {
        #[cfg(test)]
        if let Some(bar) = &self.forced {
            return bar.clone();
        }
        let saved = persistence::app(cx).map_or(&[][..], |app| app.saved_searches.as_slice());
        let max_results = cx.try_global::<UiState>().and_then(|ui| ui.settings.find_max_results);
        bar_of(self.explorer.read(cx), self.pane, saved, max_results)
    }

    /// Get access is waiting for Windows.
    #[cfg(test)]
    #[must_use]
    pub fn working(&self) -> bool {
        self.working
    }

    /// Stop: the search ends, keeping what it found. The pane takes the keyboard first, as a press inside a pane
    /// does, because the explorer stops the active tab's search.
    fn stop(&self, cx: &mut Context<Self>) {
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            explorer.stop_find();
            let tab = explorer.active_tab_id();
            explorer.stop_inside(tab, cx);
        });
    }

    /// Inside files too: the same search again, in the same place, reading what the files hold as well (a whole
    /// drive isn't read unasked).
    fn search_inside(&self, info: &SearchInfo, cx: &mut Context<Self>) {
        let (tab, query) = (info.tab, info.query.clone());
        let wider = info.again().inside_too();
        self.explorer.update(cx, |explorer, cx| {
            explorer.run_find_in(tab, &query, &wider, cx).detach();
        });
    }

    /// Close: back to the folder.
    fn close(&self, tab: TabId, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| explorer.clear_find_in(tab, cx));
    }

    /// Show all: the same search again, in the same folder, without the result limit.
    fn show_all(&self, info: &SearchInfo, cx: &mut Context<Self>) {
        let (tab, query) = (info.tab, info.query.clone());
        let wider = info.again().without_limit();
        self.explorer.update(cx, |explorer, cx| {
            explorer.run_find_in(tab, &query, &wider, cx).detach();
        });
    }

    /// Save: keeps the search in the sidebar, or takes it out if it is there. `window` says so when that wasn't done.
    fn save(info: &SearchInfo, window: &mut Window, cx: &mut Context<Self>) {
        let search = SavedSearch {
            query: info.query.clone(),
            folder: info.scope.clone(),
        };
        let change = if info.saved {
            Change::RemoveSavedSearch
        } else {
            Change::SaveSearch
        };
        if kept::make(change, window, cx, |app| app.toggle_saved_search(search)) && !info.saved {
            hidden::show_section(SidebarSection::Searches, cx);
        }
    }

    /// Get access: Windows asks for administrator approval; the button shows a spinner meanwhile.
    fn get_access(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        cx.notify();
        let asking = self
            .explorer
            .update(cx, |explorer, cx| explorer.get_access(Some(tab), cx));
        cx.spawn(async move |this, cx| {
            asking.await;
            this.update(cx, |this, cx| {
                this.working = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The group at the end of the bar (`ms-auto`).
pub(crate) fn end_group() -> Div {
    let group = row_start().flex_none().gap(space(1.));
    if i18n::is_rtl() {
        group.mr_auto()
    } else {
        group.ml_auto()
    }
}

/// A button of the bar: the head's pill (`lit` for what is on, as a saved search is).
fn ghost(id: &'static str, pane: usize, lit: bool, cx: &App) -> Button {
    pill((id, pane), lit, cx)
}

/// What comes and goes in the bar fades in (at once with reduce motion) instead of appearing in a frame.
fn fade_in(id: impl Into<ElementId>, element: impl IntoElement + Styled + 'static, cx: &App) -> AnyElement {
    use gpui_kit::{Animation, AnimationExt as _};
    if cx.reduce_motion() {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(theme::motion::FAST), |element, delta| {
            element.opacity(delta)
        })
        .into_any_element()
}

impl PaneBars {
    fn search_bar(&self, info: &SearchInfo, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let lead = self.search_lead(info, &t);
        let words = self.search_text(info);
        let inside_failed = self.inside_failed_chip(info, &t, cx);
        let limit = self.limit_chip(info, &t, cx);
        let actions = self.search_actions(info, &t, cx);
        row_start()
            .id(("pane-search-bar", self.pane))
            .role(Role::Group)
            .aria_label(t!("Search results"))
            .test_support()
            .flex_none()
            .w_full()
            .h(space(9.))
            .gap(space(2.))
            .px(space(3.))
            .border_b_1()
            .border_color(t.border)
            .bg(t.primary.opacity(0.05))
            .text_size(theme::size::SM)
            .text_start()
            .child(lead)
            .child(words)
            .children(inside_failed)
            .children(limit)
            .child(actions)
            .into_any_element()
    }

    /// The spinner while it runs, the magnifier after, in one box of one size.
    fn search_lead(&self, info: &SearchInfo, t: &theme::Tokens) -> Div {
        let pane = self.pane;
        let lead = if info.outcome.running {
            div()
                .id(("pane-search-spinner", pane))
                .role(Role::Group)
                .aria_label(t!("Searching"))
                .test_support()
                .child(Spinner::new().small().color(t.primary))
                .into_any_element()
        } else {
            div()
                .child(icon(IconName::Search).size_4().text_color(t.primary))
                .into_any_element()
        };
        div()
            .flex_none()
            .size_4()
            .flex()
            .items_center()
            .justify_center()
            .child(lead)
    }

    /// “Results for” + the query in bold + the folder.
    fn search_text(&self, info: &SearchInfo) -> impl IntoElement {
        let (plain, _) = search_words(info, false);
        let (text, bold) = search_words(info, true);
        let styled = StyledText::new(SharedString::from(text)).with_highlights(vec![(
            bold,
            HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        )]);
        let mut words = div()
            .id(("pane-search-text", self.pane))
            .role(Role::Group)
            .aria_label(SharedString::from(plain))
            .test_support()
            .min_w_0()
            .truncate()
            .child(styled);
        if info.outcome.fuzzy {
            let tip = t!("Nothing is named as typed: these names are a letter or two off");
            words = words.tooltip(move |window, cx| tooltip(tip.clone(), window, cx));
        }

        words
    }

    /// "Couldn't search inside the files", with why in its tooltip, when the search of the files' contents failed.
    /// What the names found still shows.
    fn inside_failed_chip(&self, info: &SearchInfo, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
        let pane = self.pane;
        let why = SharedString::from(info.inside_failed.clone()?);
        let said = t!("Couldn't search inside the files");
        let ink = Tone::Amber.bar_text(t.dark);
        let tip = why.clone();
        let chip = row_start()
            .id(("pane-search-inside-failed", pane))
            .role(Role::Alert)
            .aria_label(said.clone())
            .aria_description(why)
            .test_support()
            .flex_none()
            .gap(space(1.5))
            .py(px(2.))
            .px(space(2.))
            .rounded(theme::size::RADIUS)
            .bg(Tone::Amber.tint(0.10))
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .child(icon(IconName::TriangleAlert).size_3().flex_none())
            .child(said)
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx));
        Some(fade_in(("pane-search-inside-failed-in", pane), chip, cx))
    }

    /// "Stopped at N" with Show all, when the result limit was hit.
    fn limit_chip(&self, info: &SearchInfo, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.pane;
        info.outcome.limited.then(|| {
            let n = usize::try_from(info.max_results).unwrap_or(usize::MAX);
            let said = t!("Stopped at {n}", n = format_count(n));
            let ink = Tone::Amber.bar_text(t.dark);
            let chosen = info.clone();
            let chip = row_start()
                .id(("pane-search-limit", pane))
                .role(Role::Group)
                .aria_label(said.clone())
                .test_support()
                .flex_none()
                .gap(space(1.5))
                .py(px(2.))
                .ps(2.)
                .pe(0.5)
                .rounded(theme::size::RADIUS)
                .bg(Tone::Amber.tint(0.10))
                .text_size(theme::size::XS)
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .child(said)
                .child(
                    Button::new(("pane-search-show-all", pane))
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .color(hsla(0., 0., 0., 0.))
                                .foreground(ink)
                                .hover(Tone::Amber.tint(0.15))
                                .active(Tone::Amber.tint(0.2)),
                        )
                        .xsmall()
                        .label(t!("Show all"))
                        .tooltip(t!("Search again without the limit (Settings → Find files)"))
                        .on_click(cx.listener(move |this, _, _, cx| this.show_all(&chosen, cx))),
                );
            fade_in(("pane-search-limit-in", pane), chip, cx)
        })
    }

    /// What comes and goes sits first, so Save and Close stay where they are when it does.
    fn search_actions(&self, info: &SearchInfo, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let pane = self.pane;
        // "Inside files too", where the files' contents weren't searched unasked.
        let inside = info.inside_offered.then(|| {
            let chosen = info.clone();
            let button = ghost("pane-search-inside", pane, false, cx)
                .icon(IconName::TextSearch)
                .label(t!("Inside files too"))
                .tooltip(t!(
                    "Read what the files here hold as well. A whole drive takes a while, so it waits to be asked"
                ))
                .on_click(cx.listener(move |this, _, _, cx| this.search_inside(&chosen, cx)));
            fade_in(("pane-search-inside-in", pane), button, cx)
        });

        // Save (Saved once it is in the sidebar), Stop while it runs, Close.
        let chosen = info.clone();
        // A flat view has no words to keep.
        let save = (!info.is_flat()).then(|| {
            ghost("pane-search-save", pane, info.saved, cx)
                .icon(if info.saved {
                    icon(IconName::BookmarkCheck).text_color(t.primary)
                } else {
                    icon(IconName::Bookmark)
                })
                .label(if info.saved { t!("Saved") } else { t!("Save") })
                .tooltip(if info.saved {
                    t!("Take this search out of the sidebar")
                } else {
                    t!("Keep this search in the sidebar, to run it again with one click")
                })
                .on_click(cx.listener(move |_, _, window, cx| Self::save(&chosen, window, cx)))
        });
        let stop = info.outcome.running.then(|| {
            let button = ghost("pane-search-stop", pane, false, cx)
                .icon(icon(IconName::Square).size_3())
                .label(t!("Stop"))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)));
            fade_in(("pane-search-stop-in", pane), button, cx)
        });
        let tab = info.tab;
        let close = ghost("pane-search-close", pane, false, cx)
            .icon(IconName::X)
            .label(t!("Close"))
            .tooltip(t!("Back to the folder (Esc)"))
            .on_click(cx.listener(move |this, _, _, cx| this.close(tab, cx)));

        end_group().children(inside).children(stop).children(save).child(close)
    }

    /// The bar over a folder listed from instant search's index.
    fn closed_bar(&self, info: ClosedInfo, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let pane = self.pane;
        let ink = Tone::Amber.bar_text(t.dark);
        let said = if info.refused {
            t!("Windows keeps this folder to itself: shown read-only from instant search.")
        } else {
            t!("Windows keeps this folder closed to you: shown read-only from instant search.")
        };
        let why = t!(
            "Instant search reads each drive's file table as the system, so it knows what's here; your account still may not open or change any of it."
        );
        let words = div()
            .id(("pane-closed-text", pane))
            .role(Role::Group)
            .aria_label(said.clone())
            .test_support()
            .min_w_0()
            .flex_1()
            .truncate()
            .tooltip(move |window, cx| tooltip(why.clone(), window, cx))
            .child(said);
        let tab = info.tab;
        let get = info.can_get_access.then(|| {
            ghost("pane-closed-get-access", pane, false, cx)
                .icon(IconName::ShieldCheck)
                .label(t!("Get access"))
                .loading(self.working)
                .disabled(self.working)
                .tooltip(t!("Windows asks for administrator approval"))
                .on_click(cx.listener(move |this, _, _, cx| this.get_access(tab, cx)))
        });
        row_start()
            .id(("pane-closed-bar", pane))
            .role(Role::Group)
            .aria_label(t!("Closed folder"))
            .test_support()
            .flex_none()
            .w_full()
            .min_h(space(9.))
            .gap(space(2.))
            .px(space(3.))
            .py(space(1.))
            .border_b_1()
            .border_color(t.border)
            .bg(Tone::Amber.tint(0.10))
            .text_size(theme::size::SM)
            .text_start()
            .child(icon(IconName::FolderLock).size_4().flex_none().text_color(ink))
            .child(words)
            .children(get)
            .into_any_element()
    }
}

impl Render for PaneBars {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("pane bars");
        match self.bar(cx) {
            Bar::Hidden => div().into_any_element(),
            Bar::Search(info) => self.search_bar(&info, cx),
            Bar::Closed(info) => self.closed_bar(info, cx),
        }
    }
}
