//! The size of the grid's tiles: Settings' in every tab, until one is zoomed and has its own.
//!
//! Zooming (Ctrl+wheel, a pinch, Ctrl+= and Ctrl+-) and the sizes in the menus act on one tab, as list and grid do,
//! so the other pane stays as it is. A tab made from another one takes its size over, and the session and the
//! workspaces keep it.

use super::model::{Explorer, Prefs};
use super::types::{ExplorerEvent, TabId};
use glint_model::grid::{TileSize, zoom_tiles};
use glint_model::store::Settings;
use gpui_kit::{App, Context};

impl Explorer {
    /// How big a tab's tiles are (the active tab's by default): the size it was zoomed to, or Settings'.
    #[must_use]
    pub fn tile_size(&self, tab: Option<TabId>, cx: &App) -> TileSize {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        Prefs::one(cx, |settings| {
            self.tabs.get(&id).map_or(settings.tile_size, |t| t.tile_size(settings))
        })
    }

    /// Gives a tab's grid (the active tab's by default) tiles of `size`. The other tabs keep theirs.
    pub fn set_tile_size(&mut self, size: TileSize, tab: Option<TabId>, cx: &mut Context<Self>) {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        if self.tile_size(Some(id), cx) == size {
            return;
        }
        // Back at Settings' size it has none of its own: it goes on following Settings.
        let own = (size != Prefs::one(cx, |settings| settings.tile_size)).then_some(size);
        if self.update_tab(id, |t| t.tiles = own) {
            cx.emit(ExplorerEvent::ViewChanged(id));
            self.tab_changed(id, cx);
        }
    }

    /// Ctrl+wheel, Ctrl+= and Ctrl+- in a grid: bigger tiles (`steps` up) or smaller ones in that tab (the active one
    /// by default); 0 for medium again.
    pub fn zoom_grid(&mut self, steps: i64, tab: Option<TabId>, cx: &mut Context<Self>) {
        let size = if steps == 0 {
            Settings::default().tile_size
        } else {
            zoom_tiles(self.tile_size(tab, cx).as_str(), steps)
        };
        self.set_tile_size(size, tab, cx);
    }

    /// Another size was chosen in Settings (or came with imported ones): every tab follows it, the zoomed ones too, so
    /// the choice is seen wherever a grid is.
    pub(super) fn follow_tile_setting(&mut self, cx: &mut Context<Self>) {
        let size = Prefs::one(cx, |settings| settings.tile_size);
        if std::mem::replace(&mut self.tile_setting, size) == size {
            return;
        }
        let mut any = false;
        for tab in self.tabs.values_mut() {
            any |= tab.tiles.take().is_some();
        }
        if any {
            self.save_session(cx);
        }
    }
}
