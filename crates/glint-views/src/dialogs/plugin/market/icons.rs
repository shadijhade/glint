//! The icons of plugins. Each is made as large as it is drawn, once it is, and stays for as long as the dialog is open.

use super::Backend;
use crate::components::preview::picture::{Permits, Whole, while_waited_for};
use crate::kit::prelude::*;
use crate::theme;
use glint_core::plugins::Found;
use glint_model::num::{nearest_f32, saturating_u32};
use glint_model::plugins::market::{Hosted, Offer};
use gpui_kit::{ObjectFit, img};
use std::collections::HashMap;
use std::sync::Arc;

/// Whose icon it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

/// The icons that were drawn so far, each by whose it is and how many of the screen's pixels it is wide.
pub(super) struct Icons {
    backend: Arc<dyn Backend>,
    permits: Permits,
    made: HashMap<(Of, u32), Made>,
}

impl Icons {
    pub(super) fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            permits: Permits::default(),
            made: HashMap::new(),
        }
    }

    /// The icon `of` a plugin, as `side` of the screen's pixels are wide. It is made now if it isn't there.
    fn get(&mut self, of: Of, side: u32, cx: &mut Context<Self>) -> &Made {
        let (backend, permits) = (&self.backend, &self.permits);
        self.made.entry((of, side)).or_insert_with_key(|key| {
            let bytes: super::Fut<Option<Vec<u8>>> = match &key.0 {
                Of::Listed(hosted) => {
                    let file = backend.file(hosted.clone());
                    Box::pin(async move { file.await.ok() })
                }
                Of::Here(id) => backend.icon(id.clone()),
            };
            let (key, permits, renderer) = (key.clone(), permits.clone(), cx.svg_renderer());
            let background = cx.background_executor().clone();
            let making = cx.spawn(async move |this, cx| {
                let icon = match bytes.await {
                    Some(bytes) => {
                        let permit = permits.take().await;
                        let drawing = while_waited_for(&background, move |waited_for| {
                            let whole = Whole::of(bytes, "", renderer, permit)?;
                            let own = whole.own_size().size;
                            let part = nearest_f32(side) / own.width.max(own.height);
                            let drawn = own.map(|side| side * part);
                            Some(whole.at(drawn, waited_for).ok()?.image)
                        });
                        drawing.await
                    }
                    None => None,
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
        })
    }
}

/// The icon `of` a plugin, `side` wide: a tile with a sign where there is none, and only the tile until it is made.
pub(super) fn icon_of(icons: &Entity<Icons>, of: Option<Of>, side: Rems, window: &Window, cx: &mut App) -> Div {
    let pixels = side.to_pixels(window.rem_size()) * window.scale_factor();
    let (drawn, is_coming) = match of {
        Some(of) => icons.update(cx, |icons, cx| {
            let made = icons.get(of, saturating_u32(f32::from(pixels).round()), cx);
            (made.icon.get().cloned(), made.making.is_some())
        }),
        None => (None, false),
    };
    let around = div().flex_none().size(side);
    if let Some(drawn) = drawn {
        return around.child(img(drawn).object_fit(ObjectFit::Contain).size_full());
    }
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
