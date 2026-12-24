//! What goes from one picture to the next in Quick Look: the next one itself, read while the one before it is looked at,
//! so that going on to it shows it at once, and the part of it that was looked at.
//!
//! There is one at a time, made for the most space that Quick Look has for them. The view that comes to show it finds it
//! here, or waits for it where it is still being read.

use super::decode::{MAX_BYTES, OwnSize, Whole, while_waited_for};
use super::viewport::{Viewport, Zoom};
use super::{KEPT, Kept, KeptKey, whole_of};
use crate::components::menus::kinds::readable;
use crate::components::preview::sources::sources;
use crate::components::preview::trouble::Trouble;
use crate::kit::prelude::*;
use async_channel::Receiver;
use glint_model::entries::FileEntry;
use glint_model::file_types::{is_codec_picture, is_postscript};
use gpui_kit::{BackgroundExecutor, Size, Task};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

/// The pictures that Glint decodes itself, of kinds that don't move.
const EXTS: [&str; 8] = ["jpg", "jpeg", "jfif", "png", "webp", "bmp", "tif", "tiff"];

thread_local! {
    static AHEAD: RefCell<Option<Ahead>> = const { RefCell::new(None) };
    /// The most space that Quick Look had for a picture when it was drawn last.
    static SPACE: Cell<Option<Size<Pixels>>> = const { Cell::new(None) };
    static LOOKED_INTO: RefCell<Option<LookedInto>> = const { RefCell::new(None) };
}

/// The picture that Quick Look shows, while it is zoomed in.
struct LookedInto {
    path: PathBuf,
    own: OwnSize,
    zoom: Zoom,
    pan: Point<Pixels>,
}

/// The picture read ahead.
struct Ahead {
    key: KeptKey,
    picture: Coming,
}

enum Coming {
    /// It is being read. The channel closes when that ends, however it does.
    Reading {
        _reading: Task<()>,
        ended: Receiver<()>,
    },
    Here(Kept),
}

/// Whether `entry` is a picture to read ahead: its file is right here, and Glint or Windows' codecs show it as a picture
/// that doesn't move.
#[must_use]
pub(in crate::components::preview) fn is_wanted(entry: &FileEntry) -> bool {
    let is_photo = EXTS.contains(&entry.ext()) || (is_codec_picture(entry) && !is_postscript(entry));
    readable(entry) && entry.size <= MAX_BYTES && is_photo
}

/// Reads the picture `next`, unless it is kept from before.
pub(in crate::components::preview) fn read(next: &FileEntry, window: &Window, cx: &mut App) {
    let key = KeptKey::of(next);
    let is_kept = KEPT.with_borrow(|kept| kept.pictures.get(&key).is_some());
    if is_kept || AHEAD.with_borrow(|ahead| ahead.as_ref().is_some_and(|ahead| ahead.key == key)) {
        return;
    }
    let space = SPACE.get().unwrap_or_else(|| window.viewport_size());
    let whole = whole_of(next, &sources(cx), false, cx);
    let (reads, ended) = async_channel::bounded::<()>(1);
    let (density, found) = (window.scale_factor(), key.clone());
    let reading = cx.spawn(async move |cx| {
        let made = drawn_first(whole, space, density, cx.background_executor()).await;
        AHEAD.set(made.map(|kept| Ahead {
            key: found,
            picture: Coming::Here(kept),
        }));
        drop(reads);
    });
    AHEAD.set(Some(Ahead {
        key,
        picture: Coming::Reading {
            _reading: reading,
            ended,
        },
    }));
}

/// The picture as a view with `space` for it draws it first. None when it can't be shown, or moves.
async fn drawn_first(
    whole: impl Future<Output = Result<Whole, Trouble>>,
    space: Size<Pixels>,
    density: f32,
    background: &BackgroundExecutor,
) -> Option<Kept> {
    let whole = whole.await.ok()?;
    let own = whole.own_size();
    let viewport = Viewport::new(space, own.on_screen(density), density);
    let drawn = viewport.pixels(viewport.times(Zoom::Fit));
    let made = while_waited_for(background, move |waited_for| whole.preview(drawn, waited_for)).await;
    let (decoded, movie) = made.ok()?;
    movie.is_none().then(|| Kept::of(own, &decoded))
}

/// What to wait for before the picture of `key` can be shown, while it is being read here. One that was read goes to those
/// kept.
pub(super) fn coming(key: &KeptKey) -> Option<Receiver<()>> {
    AHEAD.with_borrow_mut(|slot| {
        let ahead = slot.take_if(|ahead| ahead.key == *key)?;
        match ahead.picture {
            Coming::Here(picture) => {
                // The view that asks takes it next. Held here too, it isn't one of those the budget lets go of.
                let _wanted = picture.image.clone();
                KEPT.with_borrow_mut(|kept| kept.remember(ahead.key, picture));
                None
            }
            Coming::Reading { ref ended, .. } => {
                let ended = ended.clone();
                *slot = Some(ahead);
                Some(ended)
            }
        }
    })
}

/// Lets go of the picture read ahead and of the part looked at: Quick Look closed.
pub(in crate::components::preview) fn let_go() {
    AHEAD.set(None);
    LOOKED_INTO.set(None);
}

/// The zoom and the pan of the picture at `path`, `own` large, which has `zoom` and `pan` in Quick Look: those of the one
/// before it when that was as large. So the same face is seen in one photo of a group after another.
pub(super) fn looked_into(path: &Path, own: OwnSize, zoom: Zoom, pan: Point<Pixels>) -> (Zoom, Point<Pixels>) {
    LOOKED_INTO.with_borrow_mut(|last| {
        let before = last.take().filter(|before| before.path != path && before.own == own);
        let (zoom, pan) = before.map_or((zoom, pan), |before| (before.zoom, before.pan));
        *last = (zoom != Zoom::Fit).then(|| LookedInto {
            path: path.to_path_buf(),
            own,
            zoom,
            pan,
        });
        (zoom, pan)
    })
}

/// Quick Look has at most this much space for a picture.
pub(in crate::components::preview) fn measured(space: Size<Pixels>) {
    SPACE.set(Some(space));
}

/// `picture` was read ahead for `key`.
#[cfg(test)]
pub(super) fn set(key: KeptKey, picture: Kept) {
    AHEAD.set(Some(Ahead {
        key,
        picture: Coming::Here(picture),
    }));
}

/// The name of the picture read ahead, and whether it is here.
#[cfg(test)]
pub(in crate::components::preview) fn now() -> Option<(String, bool)> {
    AHEAD.with_borrow(|ahead| {
        let ahead = ahead.as_ref()?;
        let name = ahead.key.path.file_name()?.to_str()?.to_owned();
        Some((name, matches!(ahead.picture, Coming::Here(_))))
    })
}
