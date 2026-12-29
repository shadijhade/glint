//! A cover as the player draws it, a song's or a video's: smooth however small it is there.

use crate::components::preview::picture::{halved, retire};
use gpui_kit::{DevicePixels, RenderImage, Size};
use std::sync::Arc;

/// The longer side of the smallest picture that is made of a cover is less than this, in pixels. None is drawn that
/// small.
const LEAST: DevicePixels = DevicePixels(64);

/// A cover at its own size, at half of that, at half of that again and so on. The GPU draws a large picture small by
/// looking at a few of its pixels, which breaks fine lines: it gets the one with the fewest pixels that has enough.
pub struct Cover {
    whole: Arc<RenderImage>,
    /// The largest first.
    smaller: Vec<Arc<RenderImage>>,
}

impl Cover {
    /// Makes the smaller ones of `whole`, which takes a moment for a large one: not for the UI thread.
    #[must_use]
    pub fn new(whole: Arc<RenderImage>) -> Self {
        let half = |larger: &Arc<RenderImage>| {
            let size = larger.size(0);
            let is_large = size.width.max(size.height) >= LEAST;
            is_large.then(|| halved(larger)).flatten().map(Arc::new)
        };
        Self {
            smaller: std::iter::successors(half(&whole), half).collect(),
            whole,
        }
    }

    /// How large it is by itself.
    pub(super) fn size(&self) -> Size<DevicePixels> {
        self.whole.size(0)
    }

    /// The one for a place of `drawn` pixels of the screen.
    pub(super) fn drawn_at(&self, drawn: Size<DevicePixels>) -> Arc<RenderImage> {
        let has_enough = |image: &&Arc<RenderImage>| {
            let size = image.size(0);
            size.width >= drawn.width && size.height >= drawn.height
        };
        self.smaller.iter().rfind(has_enough).unwrap_or(&self.whole).clone()
    }

    /// It is shown no more: its pictures go back from the GPU.
    pub(super) fn retire(self) {
        self.smaller.into_iter().chain([self.whole]).for_each(retire);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::picture;
    use super::*;
    use gpui_kit::size;

    #[test]
    fn a_cover_is_drawn_from_the_smallest_of_its_pictures_that_has_enough_pixels() {
        let pixels = |(width, height): (i32, i32)| size(DevicePixels(width), DevicePixels(height));
        let cover = Cover::new(picture(200, 301, [1, 2, 3, 255]));
        let made = Vec::from_iter(cover.smaller.iter().map(|image| image.size(0)));
        assert_eq!(made, [(100, 151), (50, 76), (25, 38)].map(pixels));
        for (drawn, from) in [
            ((400, 602), (200, 301)),
            ((101, 152), (200, 301)),
            ((100, 151), (100, 151)),
            ((60, 60), (100, 151)),
            ((10, 15), (25, 38)),
        ] {
            assert_eq!(cover.drawn_at(pixels(drawn)).size(0), pixels(from), "{drawn:?}");
        }
        let icon = Cover::new(picture(32, 32, [1, 2, 3, 255]));
        assert_eq!(icon.drawn_at(pixels((8, 8))).size(0), pixels((32, 32)));
    }
}
