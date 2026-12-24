//! The icons that the plugins on this PC have in their folders, for the menus and the marketplace. Each is made as large as
//! it is drawn, once it is, and again when there is another in the folder.

use super::backend;
use crate::components::preview::picture::{Permits, Whole, while_waited_for};
use crate::kit::prelude::*;
use glint_model::num::{nearest_f32, saturating_u32};
use gpui_kit::AsyncApp;
use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// What there is to draw of an icon.
pub(crate) enum OwnIcon {
    There(Arc<RenderImage>),
    /// It is being made.
    Coming,
    /// There is none, or none that can be drawn.
    Missing,
}

/// Whose icon it is, by the plugin's id, and how many of the screen's pixels it is wide.
type Key = (String, u32);

/// The icons that were drawn so far.
#[derive(Default)]
pub(crate) struct Icons {
    permits: Permits,
    made: HashMap<Key, Made>,
}

/// An icon that was made, or is about to be.
struct Made {
    icon: Picture,
    /// The file it was made of, if the plugin has one.
    file: Option<Vec<u8>>,
    /// Whether that was read at all.
    is_read: bool,
    /// Whether there may be another one by now.
    is_late: bool,
    /// Looks at the file, and makes the icon if it is another one.
    making: Option<Task<()>>,
    /// The views that it was drawn in meanwhile.
    views: HashSet<EntityId>,
}

impl Default for Made {
    fn default() -> Self {
        Self {
            icon: Picture::default(),
            file: None,
            is_read: false,
            is_late: true,
            making: None,
            views: HashSet::new(),
        }
    }
}

impl Icons {
    /// The files may be others by now: each is looked at again once its icon is drawn.
    pub(super) fn look_again(&mut self) {
        for made in self.made.values_mut() {
            made.is_late = true;
        }
    }

    /// The icon called `key`, for the `view` that is being drawn. That is drawn again when there is another to see.
    fn get(&mut self, key: &Key, view: EntityId, cx: &mut Context<Self>) -> OwnIcon {
        if self.made.get(key).is_none_or(|made| made.is_late) {
            let making = self.make(key.clone(), cx);
            let made = self.made.entry(key.clone()).or_default();
            (made.is_late, made.making) = (false, Some(making));
        }
        let Some(made) = self.made.get_mut(key) else {
            return OwnIcon::Missing;
        };
        if made.making.is_some() {
            made.views.insert(view);
        }
        match made.icon.get() {
            Some(icon) => OwnIcon::There(icon.clone()),
            None if made.is_read => OwnIcon::Missing,
            None => OwnIcon::Coming,
        }
    }

    /// Looks at the plugin's file in the background, and makes the icon of it unless it was made of just that.
    fn make(&self, key: Key, cx: &mut Context<Self>) -> Task<()> {
        let (reading, permits) = (backend(cx).icon(key.0.clone()), self.permits.clone());
        cx.spawn(async move |this, cx| {
            let file = reading.await;
            let is_other = this.read_with(cx, |this, _| {
                let made = this.made.get(&key);
                made.is_none_or(|made| !made.is_read || made.file != file)
            });
            let is_other = is_other.unwrap_or_default();
            let icon = match &file {
                Some(file) if is_other => drawn(file.clone(), key.1, permits, cx).await,
                _ => None,
            };
            this.update(cx, |this, cx| {
                let Some(made) = this.made.get_mut(&key) else {
                    return;
                };
                made.making = None;
                let views = mem::take(&mut made.views);
                if is_other {
                    made.icon.set(icon);
                    (made.file, made.is_read) = (file, true);
                    for view in views {
                        App::notify(cx, view);
                    }
                }
            })
            .ok();
        })
    }
}

/// The icon in the folder of the plugin called `id`, `side` wide. The view that is being drawn is drawn again once it is
/// there.
pub(crate) fn own_icon(id: &str, side: Rems, window: &Window, cx: &mut App) -> OwnIcon {
    let key = (id.to_owned(), pixels(side, window));
    let view = window.current_view();
    super::icons(cx).update(cx, |icons, cx| icons.get(&key, view, cx))
}

/// How many of the screen's pixels something is wide that is `side` wide in this `window`.
pub(crate) fn pixels(side: Rems, window: &Window) -> u32 {
    let side = side.to_pixels(window.rem_size()) * window.scale_factor();
    saturating_u32(f32::from(side).round())
}

/// The icon in `file`, an SVG or a PNG, with `side` pixels along its longer side. `None` when it can't be drawn.
pub(crate) async fn drawn(file: Vec<u8>, side: u32, permits: Permits, cx: &AsyncApp) -> Option<Arc<RenderImage>> {
    let renderer = cx.update(|cx| cx.svg_renderer());
    let permit = permits.take().await;
    let drawing = while_waited_for(cx.background_executor(), move |waited_for| {
        let whole = Whole::of(file, "", renderer, permit)?;
        let own = whole.own_size().size;
        let part = nearest_f32(side) / own.width.max(own.height);
        Some(whole.at(own.map(|side| side * part), waited_for).ok()?.image)
    });
    drawing.await
}
