//! The pages that plugins add, as places a tab can be at ([`OfPlugin`]).
//!
//! Such a tab lists nothing. The page in it is the views' own (`components::plugin_pages`), and so are the plugins: the
//! views read them, and hand them in here for what their pages are called.

use super::actions_types::{PageBeside, Request};
use super::model::Explorer;
use super::tab::Tab;
use super::types::{ExplorerEvent, NavOptions, TabId};
use glint_core::plugins::Shows;
use glint_model::location::Location;
use glint_model::plugins::{OfPlugin, Place, Plugin};
use gpui_kit::Context;
use std::sync::Arc;

impl Tab {
    /// The plugin's page that the tab shows, if it shows one and no search's results.
    #[must_use]
    pub fn plugin_place(&self) -> Option<OfPlugin> {
        self.location.plugin_place().filter(|_| self.find.is_none())
    }

    /// Whether a page stands in the tab and no list of items: This PC or a plugin's, with no search.
    #[must_use]
    pub fn shows_a_page(&self) -> bool {
        self.location.is_page() && self.find.is_none()
    }
}

impl Explorer {
    /// The plugins, as they were last handed in ([`Explorer::set_plugins`]).
    #[must_use]
    pub fn plugins(&self) -> &Arc<[Plugin]> {
        &self.plugins
    }

    /// Takes in which plugins there are. Tabs, the path over them and the sidebar call a plugin's page what it does.
    pub fn set_plugins(&mut self, plugins: &Arc<[Plugin]>, cx: &mut Context<Self>) {
        if self.plugins != *plugins {
            self.plugins = plugins.clone();
            cx.notify();
        }
    }

    /// The page at `place` and the plugin that adds it. `None` when there is no such page (any more).
    #[must_use]
    pub fn page_at(&self, place: OfPlugin) -> Option<(&Plugin, &Place)> {
        let plugin = self.plugins.iter().find(|plugin| plugin.id == place.plugin())?;
        let page = plugin.places.iter().find(|page| page.label == place.label())?;
        Some((plugin, page))
    }

    /// Leaves the plugin's page that tab `id` shows, as its code has closed it: Back to where the tab was before, or to
    /// This PC where it was nowhere else.
    pub fn leave_page(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id).filter(|tab| tab.plugin_place().is_some()) else {
            return;
        };
        let goes = if tab.back.is_empty() {
            self.navigate_task(Location::default(), NavOptions::in_tab(id), cx)
        } else {
            self.go_through_history_of(id, true, 1, cx)
        };
        goes.detach();
    }

    /// Has the window show the plugin's page at `location` beside the files, if that is where it belongs. Whether it does:
    /// no tab goes there then.
    pub(super) fn shows_beside(&self, location: &Location, cx: &mut Context<Self>) -> bool {
        let page = location.plugin_place().filter(|&place| {
            let page = self.page_at(place);
            page.is_some_and(|(_, page)| page.is_beside)
        });
        if let Some(place) = page {
            cx.emit(ExplorerEvent::Request(Request::PageBeside(PageBeside {
                plugin: place.plugin().to_owned(),
                shows: (Shows::Place, place.label().to_owned()),
                targets: Arc::default(),
            })));
        }
        page.is_some()
    }

    /// What the page at `place` is called, in the interface's language where the plugin says so.
    pub(super) fn page_name(&self, place: OfPlugin) -> String {
        self.page_at(place)
            .map_or_else(|| place.label(), |(plugin, page)| plugin.say(&page.label))
            .to_string()
    }
}
