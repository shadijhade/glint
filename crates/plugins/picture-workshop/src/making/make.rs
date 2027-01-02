//! Makes one picture by the settings of "Resize and convert".

use super::Size;
use super::formats::{Format, can_be_seen_through, format_for};
use super::recipe::{Followed, Recipe, SAME, follow};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::picture::Picture;
use glint_plugin::say;
use std::sync::Arc;

/// The most pixels that a picture can have in Glint.
const MOST_PIXELS: f64 = 209_715_200.0;

/// The most bytes of a new file that are sent to Glint only to be looked at.
const MOST_SHOWN: usize = 24 << 20;

/// A picture that was made.
#[derive(Debug, Clone)]
pub struct Made {
    /// It and how it was before.
    pub followed: Followed,
    /// How large the picture was.
    pub was: Size,
    /// How many there are in its file.
    pub pages: f64,
    /// What it was written as.
    pub format: &'static Format,
    /// The new file.
    pub bytes: Arc<[u8]>,
}

/// Makes the picture in `item` anew by a `recipe`.
pub async fn make(item: &Item, recipe: &Recipe) -> Done<Made> {
    let picture = item.picture();
    let (was, pages) = picture.size_with_pages().await?;
    let was = Size::from(was);
    let kind = item.kind();
    let format = format_for(
        &kind,
        Some(&recipe.format)
            .filter(|format| *format != SAME)
            .map(String::as_str),
    );
    let followed = follow(&picture, was, recipe, format.is_solid && can_be_seen_through(&kind));
    if followed.size.width * followed.size.height > MOST_PIXELS {
        return Err(Fault::said(say!("It can't be that large")));
    }
    let bytes = followed.after.encode(format.written_as, recipe.quality).await?;
    Ok(Made {
        followed,
        was,
        pages,
        format,
        bytes: bytes.into(),
    })
}

impl Made {
    /// What shows the new picture: its file, with all that the quality did to it, where Glint can show that.
    #[must_use]
    pub fn seen(&self) -> Picture {
        if self.format.is_shown && self.bytes.len() <= MOST_SHOWN {
            Picture::of_bytes(Arc::clone(&self.bytes))
        } else {
            self.followed.after.clone()
        }
    }
}
