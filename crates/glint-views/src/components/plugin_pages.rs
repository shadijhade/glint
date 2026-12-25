//! The pages that plugins have for tabs of their own, such as all the projects on this PC or the programs installed.
//!
//! A page is its tab's ([`PluginPages`]) and not the pane's that draws it: a tab goes from pane to pane, and what runs in its
//! page goes on while another tab is in front. When the tab goes elsewhere the page stays for a while, so that Back returns
//! to it as it was.

use crate::components::menus::plugins::icon_named;
use crate::components::preview::states::{Middle, middle, sentence};
use crate::components::preview::trouble::{Told, Trouble};
use crate::components::shown::{Shown, shown_in};
use crate::dialogs::plugin::market;
use crate::explorer::{Explorer, ExplorerEvent, TabId, explorer};
use crate::kit::prelude::*;
use crate::platform::file_dialog;
use crate::plugins::making::Fault;
use crate::plugins::page::Room;
use crate::plugins::showing::{Closed, Showing, State, allow_button, waits_for_engine};
use crate::plugins::{self, Known};
use crate::{t, theme};
use glint_core::plugins::{Question, Shows};
use glint_model::location::{Location, Place};
use glint_model::plugins::{self as model, OfPlugin, Plugin};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
mod tests;

/// How long a page in which nothing runs stays once its tab has gone elsewhere, or it was closed beside the files.
pub(crate) const STAYS: Duration = Duration::from_mins(5);

/// The pages of the tabs that are at one, and of those that were until a short while ago.
pub struct PluginPages {
    kept: HashMap<TabId, Kept>,
    _subscriptions: [Subscription; 3],
}

struct Kept {
    page: Entity<PluginTab>,
    /// Lets go of the page, whose tab is elsewhere.
    leaves: Option<Task<()>>,
}

impl PluginPages {
    /// The pages in `window`, whose tabs are the explorer's.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (explorer, known) = (explorer(cx), plugins::known(cx));
        let subscriptions = [
            cx.observe_in(&explorer, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe_in(&explorer, window, |this, _, event, window, cx| {
                if let ExplorerEvent::PageRefreshed(tab) = event
                    && let Some(kept) = this.kept.get(tab)
                {
                    kept.page.update(cx, |page, cx| page.refresh(window, cx));
                }
            }),
            cx.observe(&known, |_, known, cx| Self::tell_explorer(&known, cx)),
        ];
        Self::tell_explorer(&known, cx);
        let mut pages = Self {
            kept: HashMap::new(),
            _subscriptions: subscriptions,
        };
        pages.follow(window, cx);
        pages
    }

    /// Tells the explorer which plugins there are: the tabs, the path and the sidebar take from there what a page is called.
    /// In a window that answers a program's dialog there is no way to one.
    fn tell_explorer(known: &Entity<Known>, cx: &mut App) {
        if !file_dialog::is_one(cx) {
            let plugins = known.read(cx).plugins().clone();
            explorer(cx).update(cx, |explorer, cx| explorer.set_plugins(&plugins, cx));
        }
    }

    /// The page that is all there is to see in `pane`, if it shows a plugin's.
    #[must_use]
    pub fn in_pane(&self, pane: usize, cx: &App) -> Option<&Entity<PluginTab>> {
        let (tab, _) = Self::shown_in(pane, cx)?;
        self.kept.get(&tab).map(|kept| &kept.page)
    }

    /// The tab in `pane` and the plugin's page that it is at, if the pane is on screen and shows that.
    fn shown_in(pane: usize, cx: &App) -> Option<(TabId, OfPlugin)> {
        let tab = explorer(cx).read(cx).pane_tab(pane)?;
        let place = tab.plugin_place()?;
        (shown_in(pane, cx) == Some(Shown::Plugin)).then_some((tab.id, place))
    }

    /// Whether the keyboard is in one of the pages.
    #[must_use]
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        let mut pages = self.kept.values();
        pages.any(|kept| kept.page.read(cx).focus.contains_focused(window, cx))
    }

    /// Has a page begin for each tab that came to one and is in sight, and lets go of those that nobody comes back to.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = explorer(cx).read(cx);
        let in_sight: HashMap<TabId, OfPlugin> = explorer
            .on_screen()
            .into_iter()
            .filter_map(|pane| Self::shown_in(pane, cx))
            .collect();
        // Under a search's results the tab is still at its page.
        let place_of = |tab: TabId| Some(explorer.tab(tab)?.location.plugin_place());
        let places: HashMap<TabId, Option<OfPlugin>> = self
            .kept
            .keys()
            .filter_map(|&tab| Some((tab, place_of(tab)?)))
            .collect();
        self.kept.retain(|tab, kept| {
            let page = kept.page.read(cx);
            match places.get(tab) {
                Some(Some(place)) => page.place == *place,
                Some(None) => page.showing.read(cx).is_worth_keeping(cx),
                None => false,
            }
        });
        for (&tab, &place) in &in_sight {
            self.kept.entry(tab).or_insert_with(|| Kept {
                page: cx.new(|cx| PluginTab::new(tab, place, window, cx)),
                leaves: None,
            });
        }
        for (&tab, kept) in &mut self.kept {
            let is_elsewhere = places.get(&tab).is_some_and(Option::is_none);
            if !is_elsewhere {
                kept.leaves = None;
            } else if kept.leaves.is_none() {
                kept.leaves = Some(Self::leaves(tab, cx));
            }
            let is_in_sight = in_sight.contains_key(&tab);
            let showing = kept.page.read(cx).showing.clone();
            showing.update(cx, |showing, cx| showing.comes_into_sight(is_in_sight, window, cx));
        }
    }

    /// Lets go of the page of `tab` after a while, once nothing runs in it.
    fn leaves(tab: TabId, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STAYS).await;
                let is_gone = this.update(cx, |pages, cx| {
                    let is_busy = |kept: &Kept| kept.page.read(cx).showing.read(cx).is_under_way(cx);
                    let is_busy = pages.kept.get(&tab).is_some_and(is_busy);
                    if !is_busy {
                        pages.kept.remove(&tab);
                    }
                    !is_busy
                });
                if is_gone.unwrap_or(true) {
                    break;
                }
            }
        })
    }
}

/// A plugin's page, all that a tab shows.
pub struct PluginTab {
    tab: TabId,
    place: OfPlugin,
    showing: Entity<Showing>,
    /// The keyboard, where nothing on the page has it.
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl PluginTab {
    fn new(tab: TabId, place: OfPlugin, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let showing = cx.new(|cx| {
            let shows = (Shows::Place, place.label().to_owned());
            let targets = Arc::default();
            Showing::new(place.plugin().to_owned(), shows, targets, Room::Tab(tab), window, cx)
        });
        let subscriptions = [
            cx.observe_in(&showing, window, |this, _, window, cx| {
                // The page is there now, and has the keyboard that waited for it.
                if this.focus.is_focused(window) {
                    this.focus_page(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe(&showing, |this, _, _: &Closed, cx| {
                let tab = this.tab;
                explorer(cx).update(cx, |explorer, cx| explorer.leave_page(tab, cx));
            }),
        ];
        Self {
            tab,
            place,
            showing,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Gives the page the keyboard, unless it is there already.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
            self.focus_page(window, cx);
        }
    }

    /// Gives the keyboard to what is there for it on the page, once there is one.
    fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.showing.read(cx).page(cx).cloned() {
            page.update(cx, |page, cx| page.takes_keyboard(window, cx));
        }
    }

    /// Has it all begin anew.
    fn refresh(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.showing.update(cx, |showing, cx| showing.refresh(window, cx));
    }

    /// What the tab is called, and the page's picture.
    fn named(&self, cx: &App) -> Named {
        let place = Location::Place(Place::Plugin(self.place));
        let explorer = explorer(cx).read(cx);
        Named {
            name: explorer.tab_name(&place).into(),
            icon: icon_at(explorer, self.place),
        }
    }
}

impl Render for PluginTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_page = self.showing.read(cx).page(cx).is_some();
        let inside = inside(&self.showing, self.place.plugin(), &self.named(cx), cx);
        div()
            .id("plugin-tab")
            .size_full()
            .track_focus(&self.focus)
            // A press anywhere on it makes its pane the active one, and brings the keyboard there.
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                let tab = this.tab;
                explorer(cx).update(cx, |explorer, cx| {
                    if let Some(pane) = explorer.pane_of(tab) {
                        explorer.focus_pane(pane, cx);
                    }
                });
                this.focus(window, cx);
            }))
            .when(has_page, |tab| tab.p(space(4.)))
            .child(inside)
    }
}

/// What a page is called, and its picture: for what is there before it.
pub(crate) struct Named {
    pub name: SharedString,
    pub icon: IconName,
}

/// What there is to see of `showing` where the page of the plugin called `plugin` belongs: that page, or why there is none.
pub(crate) fn inside(showing: &Entity<Showing>, plugin: &str, of: &Named, cx: &mut App) -> AnyElement {
    let is_here = plugins::known(cx).read(cx).has(plugin);
    let shown = showing.read(cx);
    match (shown.page(cx), shown.state()) {
        (Some(page), _) => page.clone().into_any_element(),
        (None, State::Opens { .. } | State::Runs { .. }) => of.waiting(shown.is_late(), cx).into_any_element(),
        (None, State::Asks(question)) => of.card(question, cx).into_any_element(),
        (None, State::Failed(fault)) => of.trouble((plugin, is_here), fault, showing, cx).into_any_element(),
    }
}

impl Named {
    /// The page's picture, where there is no page.
    fn picture(&self, cx: &App) -> impl IntoElement + use<> {
        icon(self.icon)
            .size(rems(3.))
            .flex_none()
            .text_color(theme::tokens(cx).muted_foreground)
    }

    /// Nothing at first, and after a while that something comes.
    fn waiting(&self, is_late: bool, cx: &App) -> Middle {
        let words = t!("Loading {name}", name = self.name);
        let spinner = is_late.then(|| {
            align_row(2.)
                .child(Spinner::new().small())
                .child(isolate(words.clone()))
        });
        middle("plugin-tab-waiting", Role::Status, words, cx)
            .children(is_late.then(|| self.picture(cx)))
            .children(spinner)
    }

    /// What there is while the person hasn't agreed to what the plugin does.
    fn card(&self, question: &Question, cx: &App) -> Middle {
        let why = if question.is_agreed() {
            waits_for_engine(question.plugin.title())
        } else {
            t!(
                "“{name}” opens here once you allow it.",
                name = isolate(self.name.clone())
            )
        };
        let purpose = question.plugin.purpose().map(|purpose| isolate(purpose.to_owned()));
        middle("plugin-tab-asks", Role::Group, self.name.clone(), cx)
            .child(self.picture(cx))
            .child(
                sentence(why.clone())
                    .id("plugin-tab-why")
                    .role(Role::Status)
                    .aria_label(why)
                    .test_support()
                    .text_color(theme::tokens(cx).foreground),
            )
            .children(purpose.map(sentence))
            .child(allow_button("plugin-tab-allow", question))
    }

    /// Why there is nothing to see of a plugin, whose name comes with whether it is there. Where it is gone or switched off,
    /// the marketplace has it.
    fn trouble(&self, (plugin, is_here): (&str, bool), fault: &Fault, showing: &Entity<Showing>, cx: &App) -> Middle {
        let edit = fault.button("plugin-tab-edit", plugin, cx);
        let trouble = Trouble::new(fault.why.clone());
        let trouble = trouble.passing().headed(t!("Can't show this page"));
        let showing = showing.clone();
        let again = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            showing.update(cx, |showing, cx| showing.begin(window, cx));
        };
        let market = Button::new("plugin-tab-market")
            .outline()
            .small()
            .icon(IconName::Blocks)
            .label(t!("Plugin marketplace"))
            .on_click(|_, window, cx| market::open(market::Place::Browse, window, cx));
        let told = Told::new(&trouble)
            .or_again(again)
            .children(edit)
            .children((!is_here).then_some(market));
        middle("plugin-tab-failed", Role::Group, self.name.clone(), cx)
            .child(self.picture(cx))
            .child(told)
    }
}

/// The icon of the plugin's page at `place`.
pub(crate) fn icon_at(explorer: &Explorer, place: OfPlugin) -> IconName {
    let page = explorer.page_at(place).map(|(_, page)| page);
    page.map_or(IconName::Puzzle, icon_of)
}

/// The icon that its plugin gives `page`.
pub(crate) fn icon_of(page: &model::Place) -> IconName {
    page.icon.as_deref().and_then(icon_named).unwrap_or(IconName::Puzzle)
}

/// What the plugin's page at `place` is for, in the plugin's own words, or whose it is where it doesn't say. `None` for the
/// page of a plugin that isn't there.
pub(crate) fn about(explorer: &Explorer, place: OfPlugin) -> Option<SharedString> {
    let (plugin, _) = explorer.page_at(place)?;
    Some(SharedString::new(plugin.purpose().unwrap_or_else(|| plugin.title())))
}

/// A page that a plugin has for a tab, where there is a way to it: in the sidebar and in the lists of places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Way {
    pub place: OfPlugin,
    pub icon: IconName,
    pub name: SharedString,
    /// What it is for ([`about`]).
    pub about: SharedString,
}

impl Way {
    /// Where it leads.
    pub(crate) const fn to(&self) -> Location {
        Location::Place(Place::Plugin(self.place))
    }
}

/// The pages of `plugins`, plugin by plugin, each as its `plugin.json` has them.
pub(crate) fn ways(plugins: &[Plugin]) -> Vec<Way> {
    let pages = plugins
        .iter()
        .flat_map(|plugin| plugin.places.iter().map(move |page| (plugin, page)));
    pages
        .filter_map(|(plugin, page)| {
            Some(Way {
                place: OfPlugin::new(&plugin.id, &page.label)?,
                icon: icon_of(page),
                name: SharedString::new(plugin.say(&page.label)),
                about: SharedString::new(plugin.purpose().unwrap_or_else(|| plugin.title())),
            })
        })
        .collect()
}
