//! "Set as Glint's wallpaper", as an item's menu asks for it.

use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::{state, t};
use glint_model::wallpaper::MOST_CHOSEN;
use std::path::PathBuf;

/// Makes `pictures`, and no others, the ones that show behind Glint's window, and shows them. Says so in `window`,
/// with an Undo that puts back what was chosen before. Nothing changes for no pictures.
pub fn set(mut pictures: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    pictures.truncate(MOST_CHOSEN);
    if pictures.is_empty() {
        return;
    }
    let wallpaper = &state::settings(cx).wallpaper;
    let before = (wallpaper.pictures.clone(), wallpaper.on);
    let said = if pictures.len() > 1 {
        t!("These pictures take turns as Glint's wallpaper now")
    } else {
        t!("This picture is Glint's wallpaper now")
    };
    state::update(cx, |settings| {
        settings.wallpaper.pictures = pictures;
        settings.wallpaper.on = true;
    });
    window.push_notification(
        Notification::success(said)
            .action(move |_, _, cx| {
                let before = before.clone();
                Button::new("wallpaper-undo")
                    .label(t!("Undo"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let (pictures, on) = before.clone();
                        state::update(cx, |settings| {
                            settings.wallpaper.pictures = pictures;
                            settings.wallpaper.on = on;
                        });
                        this.dismiss(window, cx);
                    }))
            })
            .hide_after(OFFER_FOR),
        cx,
    );
}
