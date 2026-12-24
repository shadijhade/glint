//! The icons of plugins in the marketplace. Those in its list are made as large as they are drawn, once they are, and stay for
//! as long as the dialog is open. Those of plugins on this PC are the whole app's (`plugins::icons`).

use super::Backend;
use crate::components::preview::picture::Permits;
use crate::kit::prelude::*;
use crate::plugins::icons::{OwnIcon, drawn, own_icon, pixels};
use crate::theme;
use glint_core::plugins::Found;
use glint_model::plugins::market::{Hosted, Offer};
use gpui_kit::{ObjectFit, img};
use std::collections::HashMap;
use std::sync::Arc;

/// Whose icon it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Of {
    /// That of a plugin in the marketplace: a file in its list.
    Listed(Hosted),
    /// That of the plugin with this id on this PC, which is in its folder.
    Here(String),
}

impl Of {
    /// The icon of a plugin that is offered, or is on this PC, or both. `None` when it has none.
    pub(super) fn plugin(offer: Option<&Offer>, found: Option<&Found>) -> Option<Self> {
        match offer {
            Some(offer) => offer.icon.clone().map(Self::Listed),
            None => found.map(|found| Self::Here(found.id.clone())),
        }
    }
}

/// An icon that is made, or was.
struct Made {
    icon: Picture,
    /// Makes it, until it is there or can't be had.
    making: Option<Task<()>>,
}

/// The icons in the list that were drawn so far, each by its file and how many of the screen's pixels it is wide.
pub(super) struct Icons {
    backend: Arc<dyn Backend>,
    permits: Permits,
    made: HashMap<(Hosted, u32), Made>,
}

impl Icons {
    pub(super) fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            permits: Permits::default(),
            made: HashMap::new(),
        }
    }

    /// The icon in the file that is `hosted`, `side` of the screen's pixels wide. It is made now if it isn't there.
    fn get(&mut self, hosted: Hosted, side: u32, cx: &mut Context<Self>) -> OwnIcon {
        let (backend, permits) = (&self.backend, &self.permits);
        let made = self.made.entry((hosted, side)).or_insert_with_key(|key| {
            let (file, key, permits) = (backend.file(key.0.clone()), key.clone(), permits.clone());
            let making = cx.spawn(async move |this, cx| {
                let icon = match file.await {
                    Ok(file) => drawn(file, side, permits, cx).await,
                    Err(_) => None,
                };
                this.update(cx, |this, cx| {
                    if let Some(made) = this.made.get_mut(&key) {
                        made.icon.set(icon);
                        made.making = None;
                        cx.notify();
                    }
                })
                .ok();
            });
            Made {
                icon: Picture::default(),
                making: Some(making),
            }
        });
        match made.icon.get() {
            Some(icon) => OwnIcon::There(icon.clone()),
            None if made.making.is_some() => OwnIcon::Coming,
            None => OwnIcon::Missing,
        }
    }
}

/// The icon `of` a plugin, `side` wide: a tile with a sign where there is none, and only the tile until it is made.
pub(super) fn icon_of(icons: &Entity<Icons>, of: Option<Of>, side: Rems, window: &Window, cx: &mut App) -> Div {
    let there = match of {
        Some(Of::Listed(hosted)) => icons.update(cx, |icons, cx| icons.get(hosted, pixels(side, window), cx)),
        Some(Of::Here(id)) => own_icon(&id, side, window, cx),
        None => OwnIcon::Missing,
    };
    let around = div().flex_none().size(side);
    let is_coming = match there {
        OwnIcon::There(icon) => return around.child(img(icon).object_fit(ObjectFit::Contain).size_full()),
        OwnIcon::Coming => true,
        OwnIcon::Missing => false,
    };
    let t = theme::tokens(cx);
    around
        .flex()
        .items_center()
        .justify_center()
        .rounded(side * 0.22)
        // Seen over the shade of a line that the pointer is on, too.
        .bg(t.muted_foreground.opacity(0.14))
        .when(!is_coming, |tile| {
            let sign = icon(IconName::Puzzle).size(side * 0.5);
            tile.child(sign.text_color(t.muted_foreground))
        })
}
